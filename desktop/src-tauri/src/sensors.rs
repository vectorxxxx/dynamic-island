use crate::{
    state::now_ms,
    system_tools::{fetch_readings, SensorReadings},
};
use std::{
    fs::OpenOptions,
    io::{self, Read},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle, process::CommandExt},
    sync::{LazyLock, Mutex},
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::PWSTR,
    Win32::{
        Foundation::{LocalFree, HANDLE, HLOCAL},
        Security::{
            Authorization::ConvertSidToStringSidW, GetTokenInformation, TokenUser, TOKEN_USER,
        },
        System::Pipes::PeekNamedPipe,
    },
};

const TTL: Duration = Duration::from_secs(6);
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "SensorStatus"))]
#[derive(Default, Clone, serde::Serialize)]
pub struct Status {
    connected: bool,
    source: Option<String>,
    is_admin: Option<bool>,
    pawnio_status: Option<String>,
    #[cfg_attr(test, ts(type = "number | null"))]
    last_sample_at: Option<u64>,
    last_error: Option<String>,
    task_registered: Option<bool>,
}
#[derive(serde::Deserialize)]
struct Frame {
    version: u32,
    cpu_temp_c: Option<f64>,
    gpu_temp_c: Option<f64>,
    #[serde(default)]
    gpu_pct: Option<f64>,
    sampled_at: u64,
    is_admin: bool,
    pawnio_status: String,
    status: String,
}
#[derive(Default)]
struct Cache {
    status: Status,
    pipe: Option<(Instant, SensorReadings)>,
    http: Option<(Instant, SensorReadings)>,
}
static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);
fn fresh(sample: Option<(Instant, SensorReadings)>, now: Instant) -> SensorReadings {
    sample
        .filter(|(at, _)| now.duration_since(*at) <= TTL)
        .map(|(_, t)| t)
        .unwrap_or_default()
}
impl Cache {
    fn merged(&self, now: Instant) -> (SensorReadings, Option<String>) {
        let p = fresh(self.pipe, now);
        let h = fresh(self.http, now);
        let source = if p.0.is_some() || p.1.is_some() {
            Some("sensors".into())
        } else if h.0.is_some() || h.1.is_some() {
            Some("lhm_http".into())
        } else {
            None
        };
        ((p.0.or(h.0), p.1.or(h.1), p.2.or(h.2)), source)
    }
    fn accept(&mut self, line: &[u8]) -> io::Result<()> {
        let f: Frame = serde_json::from_slice(line)?;
        if f.version != 1
            || !matches!(f.status.as_str(), "ok" | "partial" | "unavailable")
            || now_ms().abs_diff(f.sampled_at) > 6000
        {
            return Err(io::Error::other("invalid or stale sensor frame"));
        }
        let valid = |v: Option<f64>| {
            v.filter(|x| *x > 0. && *x <= 130.)
                .map(|x| x.round() as u32)
        };
        self.pipe = Some((
            Instant::now(),
            (
                valid(f.cpu_temp_c),
                valid(f.gpu_temp_c),
                f.gpu_pct.and_then(crate::system_tools::valid_gpu_pct),
            ),
        ));
        self.status.connected = true;
        self.status.is_admin = Some(f.is_admin);
        self.status.pawnio_status = Some(f.pawnio_status);
        self.status.last_sample_at = Some(f.sampled_at);
        self.status.last_error = None;
        Ok(())
    }
}
pub fn current() -> (SensorReadings, Option<String>) {
    CACHE.lock().unwrap().merged(Instant::now())
}
#[tauri::command]
pub fn get_sensor_status() -> Status {
    let c = CACHE.lock().unwrap();
    let mut status = c.status.clone();
    status.source = c.merged(Instant::now()).1;
    status.connected &= c.pipe.is_some_and(|(at, _)| at.elapsed() <= TTL);
    status
}

fn sid() -> windows::core::Result<String> {
    unsafe {
        // GetCurrentProcessToken pseudo-handle. TOKEN_USER plus SECURITY_MAX_SID_SIZE.
        let mut buf = [0usize; 32];
        let mut size = 0;
        GetTokenInformation(
            HANDLE((-4isize) as _),
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            std::mem::size_of_val(&buf) as u32,
            &mut size,
        )?;
        let mut s = PWSTR::null();
        ConvertSidToStringSidW((*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut s)?;
        let result = s.to_string();
        LocalFree(HLOCAL(s.0.cast()));
        Ok(result?)
    }
}

fn stream(mut file: std::fs::File, once: bool) -> io::Result<()> {
    let mut last = Instant::now();
    let mut line = Vec::new();
    let mut buf = [0; 1024];
    loop {
        if last.elapsed() > TTL {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let mut available = 0;
        unsafe {
            PeekNamedPipe(
                HANDLE(file.as_raw_handle()),
                None,
                0,
                None,
                Some(&mut available),
                None,
            )
        }
        .map_err(io::Error::other)?;
        if available == 0 {
            thread::sleep(Duration::from_millis(200));
            continue;
        }
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        for &b in &buf[..n] {
            if b == b'\n' {
                CACHE.lock().unwrap().accept(&line)?;
                if once {
                    return Ok(());
                }
                last = Instant::now();
                line.clear();
            } else if line.len() < 4096 {
                line.push(b)
            } else {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
    }
}

fn task(action: &str) -> Option<bool> {
    let exe =
        std::path::PathBuf::from(std::env::var_os("SystemRoot")?).join("System32/schtasks.exe");
    std::process::Command::new(exe)
        .args([action, "/TN", r"\DynamicIsland\HardwareSensors"])
        .creation_flags(0x08000000)
        .output()
        .ok()
        .map(|o| o.status.success())
}

pub fn start() {
    thread::spawn(|| loop {
        let (cpu, gpu, load) = fresh(CACHE.lock().unwrap().pipe, Instant::now());
        if cpu.is_none() || gpu.is_none() || load.is_none() {
            let result = fetch_readings();
            CACHE.lock().unwrap().http = result.map(|t| (Instant::now(), t));
            if result.is_none() {
                thread::sleep(Duration::from_secs(8));
            }
        }
        thread::sleep(Duration::from_secs(2));
    });
    thread::spawn(|| {
        let user = match sid() {
            Ok(s) => s,
            Err(e) => {
                CACHE.lock().unwrap().status.last_error = Some(e.to_string());
                return;
            }
        };
        let path = format!(r"\\.\pipe\DynamicIsland.Sensors.v1.{user}");
        let mut attempt: Option<Instant> = None;
        loop {
            // SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS: never lend a token to a pipe server.
            let file = OpenOptions::new()
                .read(true)
                .security_qos_flags(0x100000)
                .open(&path);
            let failed = file.is_err();
            if !failed && attempt.is_none() {
                let registered = task("/Query");
                CACHE.lock().unwrap().status.task_registered = registered;
            }
            let error = file.and_then(|f| stream(f, false)).unwrap_err();
            {
                let mut c = CACHE.lock().unwrap();
                c.pipe = None;
                c.status.connected = false;
                c.status.last_error = Some(error.to_string());
            }
            if failed && attempt.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
                attempt = Some(Instant::now());
                let registered = task("/Query");
                CACHE.lock().unwrap().status.task_registered = registered;
                if registered == Some(true) && task("/Run") != Some(true) {
                    CACHE.lock().unwrap().status.last_error =
                        Some("HardwareSensors task start failed".into());
                }
            }
            thread::sleep(Duration::from_secs(2));
        }
    });
}

#[test]
fn pipe_http_priority_and_expiry() {
    let mut c = Cache::default();
    let mut frame = serde_json::json!({"version":1,"cpu_temp_c":0,"gpu_temp_c":52.5,"sampled_at":now_ms(),"is_admin":false,"pawnio_status":"running","status":"partial"});
    c.accept(frame.to_string().as_bytes()).unwrap();
    let t = Instant::now();
    c.http = Some((t, (Some(60), Some(70), Some(25))));
    assert_eq!(
        c.merged(t),
        ((Some(60), Some(53), Some(25)), Some("sensors".into()))
    );
    for (value, expected) in [
        (0., Some(0)),
        (100., Some(100)),
        (42.5, Some(43)),
        (-0.1, None),
        (100.1, None),
    ] {
        frame["gpu_pct"] = serde_json::json!(value);
        c.accept(frame.to_string().as_bytes()).unwrap();
        assert_eq!(c.pipe.unwrap().1 .2, expected);
        assert_eq!(c.merged(Instant::now()).0 .2, expected.or(Some(25)));
    }
    c.pipe = Some((t, (Some(45), None, None)));
    assert_eq!(c.merged(t).0, (Some(45), Some(70), Some(25)));
    let later = t + Duration::from_secs(7);
    assert_eq!(c.merged(later), ((None, None, None), None));
    c.http = Some((later, (Some(50), None, None)));
    assert_eq!(c.merged(later).1.as_deref(), Some("lhm_http"));
    assert!(c.accept(b"invalid").is_err());
}
#[test]
fn windows_sid() {
    assert!(sid().unwrap().starts_with("S-1-"));
}

#[test]
#[ignore = "requires a running local --pipe server"]
fn live_sensor_pipe() {
    // Test a second, isolated sampler while the installed app owns the main pipe.
    let name = std::env::var("ISLAND_TEST_PIPE")
        .unwrap_or_else(|_| format!("DynamicIsland.Sensors.v1.{}", sid().unwrap()));
    assert!(name.chars().all(|c| c.is_ascii_alphanumeric() || ".-".contains(c)));
    let path = format!(r"\\.\pipe\{name}");
    let file = OpenOptions::new()
        .read(true)
        .security_qos_flags(0x100000)
        .open(path)
        .unwrap();
    stream(file, true).unwrap();
    println!("{}", serde_json::to_string(&get_sensor_status()).unwrap());
    println!("{:?}", current());
    assert!(get_sensor_status().connected);
}
