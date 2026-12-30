//! Lightweight Windows system stats (RAM / CPU), working-set trim, and
//! allowlisted quick tool launchers replacing the Microsoft PC Manager toolbar.

use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::state::now_ms;

const POLL_INTERVAL: Duration = Duration::from_secs(2);
const HEARTBEAT_TICKS: u32 = 5; // emit at least every ~10s even if unchanged
const PC_MANAGER_AUMID: &str = "Microsoft.MicrosoftPCManager_8wekyb3d8bbwe!App";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickTool {
    Calculator,
    Notepad,
    TaskManager,
    PcManager,
}

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Clone, Serialize, Default, Debug)]
pub struct SystemStats {
    pub memory_pct: u32,
    #[cfg_attr(test, ts(type = "number"))]
    pub memory_used_mb: u64,
    #[cfg_attr(test, ts(type = "number"))]
    pub memory_total_mb: u64,
    pub cpu_pct: Option<u32>,
    pub cpu_temp_c: Option<u32>,
    pub gpu_temp_c: Option<u32>,
    pub gpu_pct: Option<u32>,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub net_up_bps: Option<u64>,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub net_down_bps: Option<u64>,
    pub temp_source: Option<String>,
    #[cfg_attr(test, ts(type = "number"))]
    pub updated_at: u64,
}

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Clone, Serialize, Debug)]
pub struct MemoryTrimResult {
    pub before_pct: u32,
    pub after_pct: u32,
    #[cfg_attr(test, ts(type = "number"))]
    pub freed_mb: u64,
    pub trimmed_processes: u32,
    pub skipped_processes: u32,
    #[cfg_attr(test, ts(type = "number"))]
    pub updated_at: u64,
}

fn parse_quick_tool(raw: &str) -> Result<QuickTool, String> {
    match raw.trim() {
        "calculator" => Ok(QuickTool::Calculator),
        "notepad" => Ok(QuickTool::Notepad),
        "taskmgr" => Ok(QuickTool::TaskManager),
        "pcmanager" => Ok(QuickTool::PcManager),
        other => Err(format!("不支持的快捷工具：{other}")),
    }
}

fn compute_memory_pct(used_bytes: u64, total_bytes: u64) -> u32 {
    if total_bytes == 0 {
        return 0;
    }
    let pct = ((used_bytes as f64 / total_bytes as f64) * 100.0).round() as u32;
    pct.min(100)
}

fn compute_cpu_pct(prev: (u64, u64, u64), curr: (u64, u64, u64)) -> Option<u32> {
    let idle_delta = curr.0.saturating_sub(prev.0);
    let kernel_delta = curr.1.saturating_sub(prev.1);
    let user_delta = curr.2.saturating_sub(prev.2);
    // GetSystemTimes' kernel time includes idle time.
    let total_delta = kernel_delta.saturating_add(user_delta);
    if total_delta == 0 {
        return None;
    }
    let busy = total_delta.saturating_sub(idle_delta);
    Some(
        ((busy as f64 / total_delta as f64) * 100.0)
            .round()
            .min(100.0) as u32,
    )
}

fn compute_freed_mb(before_used_mb: u64, after_used_mb: u64) -> u64 {
    before_used_mb.saturating_sub(after_used_mb)
}

pub(crate) type SensorReadings = (Option<u32>, Option<u32>, Option<u32>);

pub(crate) fn valid_gpu_pct(value: f64) -> Option<u32> {
    (0.0..=100.0).contains(&value).then(|| value.round() as u32)
}

fn parse_gpu_pct(value: &str, typed: bool) -> Option<u32> {
    let value = value.trim();
    let number = value.strip_suffix('%').or_else(|| typed.then_some(value))?;
    valid_gpu_pct(number.trim().replace(',', ".").parse().ok()?)
}

static RATES: std::sync::Mutex<(Option<u64>, Option<u64>)> = std::sync::Mutex::new((None, None));
fn parse_temperature(value: &str, typed: bool) -> Option<u32> {
    let value = value.trim();
    let number = match value.strip_suffix("°C").or_else(|| value.strip_suffix('℃')) {
        Some(n) => n.trim(),
        None if typed => value,
        None => return None,
    };
    let c = number.replace(',', ".").parse::<f64>().ok()?;
    (c > 0.0 && c <= 130.0).then(|| c.round() as u32)
}

fn lhm_readings(root: &serde_json::Value) -> SensorReadings {
    // First valid reading wins within each priority.
    fn visit(node: &serde_json::Value, best: &mut [(u8, Option<u32>); 3]) {
        if let Some(id) = node["SensorId"].as_str() {
            let id = id.to_ascii_lowercase();
            let name = node["Text"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            let load = id.contains("gpu") && id.contains("/load/");
            let sensor = if load {
                Some((
                    2,
                    "/gpu-nvidia/0/load/0",
                    matches!(name.as_str(), "gpu core" | "d3d 3d" | "core" | "gpu"),
                ))
            } else if id.contains("cpu") {
                Some((
                    0,
                    "/amdcpu/0/temperature/2",
                    matches!(
                        name.as_str(),
                        "core (tctl/tdie)" | "cpu package" | "package" | "tctl/tdie" | "cpu"
                    ),
                ))
            } else if id.contains("gpu") {
                Some((
                    1,
                    "/gpu-nvidia/0/temperature/0",
                    matches!(name.as_str(), "gpu core" | "gpu temperature" | "core"),
                ))
            } else {
                None
            };
            if let Some((index, exact, named)) =
                sensor.filter(|_| load || id.contains("/temperature/"))
            {
                let rank = if id == exact {
                    3
                } else if named {
                    2
                } else {
                    1
                };
                if rank > best[index].0 {
                    if let Some(c) = node["Value"].as_str().and_then(|v| {
                        if load {
                            parse_gpu_pct(v, node["Type"] == "Load")
                        } else {
                            parse_temperature(v, node["Type"] == "Temperature")
                        }
                    }) {
                        best[index] = (rank, Some(c));
                    }
                }
            }
        }
        if let Some(children) = node["Children"].as_array() {
            for child in children {
                visit(child, best);
            }
        }
    }
    let mut best = [(0, None); 3];
    visit(root, &mut best);
    (best[0].1, best[1].1, best[2].1)
}

// Only called on the dedicated sensor thread. Reuse Tauri's runtime and
// never route loopback sensor traffic through the system proxy.
fn fetch_json(url: &str) -> Option<serde_json::Value> {
    const LIMIT: usize = 2 * 1024 * 1024;
    static CLIENT: std::sync::OnceLock<Option<reqwest::Client>> = std::sync::OnceLock::new();
    tauri::async_runtime::block_on(async {
        let client = CLIENT.get_or_init(|| {
            // The updater normally installs ring only on its first check.
            // Sensor fallback can run earlier, including offline at boot.
            let _ = rustls::crypto::ring::default_provider().install_default();
            reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_millis(250))
                .read_timeout(Duration::from_millis(400))
                .timeout(Duration::from_millis(1050))
                .build()
                .ok()
        }).as_ref()?;
        let mut response = client.get(url).send().await.ok()?;
        if response.status() != reqwest::StatusCode::OK || response.content_length().is_some_and(|n| n > LIMIT as u64) {
            return None;
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.ok()? {
            if chunk.len() > LIMIT - bytes.len() {
                return None;
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).ok()
    })
}

pub(crate) fn fetch_readings() -> Option<SensorReadings> {
    fetch_json("http://127.0.0.1:8085/data.json").as_ref().map(lhm_readings)
}

fn should_emit_stats(
    prev: Option<&SystemStats>,
    next: &SystemStats,
    ticks_since_emit: u32,
) -> bool {
    let Some(p) = prev else {
        return true;
    };
    if p.net_up_bps != next.net_up_bps
        || p.net_down_bps != next.net_down_bps
        || p.temp_source != next.temp_source
        || p.memory_pct != next.memory_pct
        || p.cpu_temp_c != next.cpu_temp_c
        || p.gpu_temp_c != next.gpu_temp_c
        || p.gpu_pct != next.gpu_pct
    {
        return true;
    }
    match (p.cpu_pct, next.cpu_pct) {
        (Some(a), Some(b)) if a.abs_diff(b) >= 2 => return true,
        (None, Some(_)) => return true,
        _ => {}
    }
    ticks_since_emit >= HEARTBEAT_TICKS
}

/// Start the dedicated background thread that pushes `system:stats` events.
pub fn start(app: AppHandle) {
    #[cfg(windows)]
    {
        std::thread::Builder::new()
            .name("system-stats".into())
            .spawn(move || {
                let mut prev_cpu = read_cpu_times();
                let mut last_emitted: Option<SystemStats> = None;
                let mut ticks_since_emit: u32 = 0;

                let mut previous = None;
                loop {
                    let current = network_snapshot();
                    *RATES.lock().unwrap() = previous
                        .as_ref()
                        .zip(current.as_ref())
                        .and_then(|(a, b)| rates(a, b))
                        .map(|(up, down)| (Some(up), Some(down)))
                        .unwrap_or_default();
                    previous = current;
                    let mut stats = sample_memory();
                    let curr_cpu = read_cpu_times();
                    stats.cpu_pct = match (prev_cpu, curr_cpu) {
                        (Some(p), Some(c)) => compute_cpu_pct(p, c),
                        _ => None,
                    };
                    prev_cpu = curr_cpu;

                    ticks_since_emit = ticks_since_emit.saturating_add(1);
                    if should_emit_stats(last_emitted.as_ref(), &stats, ticks_since_emit) {
                        let _ = app.emit("system:stats", &stats);
                        last_emitted = Some(stats);
                        ticks_since_emit = 0;
                    }

                    std::thread::sleep(POLL_INTERVAL);
                }
            })
            .expect("failed to spawn system-stats thread");
    }

    #[cfg(not(windows))]
    {
        let _ = app;
    }
}

#[tauri::command]
pub fn get_system_stats() -> SystemStats {
    sample_memory()
}

#[tauri::command]
pub async fn trim_memory(app: AppHandle) -> Result<MemoryTrimResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let result = trim_memory_impl()?;
        let fresh = sample_memory();
        let _ = app.emit("system:stats", &fresh);
        Ok(result)
    })
    .await
    .map_err(|e| format!("内存整理任务异常：{e}"))?
}

#[tauri::command]
pub fn launch_quick_tool(tool: String) -> Result<(), String> {
    let parsed = parse_quick_tool(&tool)?;
    launch_quick_tool_impl(parsed)
}

#[cfg(windows)]
fn sample_memory() -> SystemStats {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let ((cpu_temp_c, gpu_temp_c, gpu_pct), temp_source) = crate::sensors::current();
    let (net_up_bps, net_down_bps) = *RATES.lock().unwrap();
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };

    let ok = unsafe { GlobalMemoryStatusEx(&mut status) }.is_ok();
    if !ok {
        return SystemStats {
            cpu_temp_c,
            gpu_temp_c,
            gpu_pct,
            net_up_bps,
            net_down_bps,
            temp_source,
            updated_at: now_ms(),
            ..Default::default()
        };
    }

    let total_bytes = status.ullTotalPhys;
    let avail_bytes = status.ullAvailPhys;
    let used_bytes = total_bytes.saturating_sub(avail_bytes);
    let total_mb = total_bytes / (1024 * 1024);
    let used_mb = used_bytes / (1024 * 1024);
    let memory_pct = compute_memory_pct(used_bytes, total_bytes);

    SystemStats {
        memory_pct,
        memory_used_mb: used_mb,
        memory_total_mb: total_mb,
        cpu_pct: None,
        cpu_temp_c,
        gpu_temp_c,
        gpu_pct,
        net_up_bps,
        net_down_bps,
        temp_source,
        updated_at: now_ms(),
    }
}

#[cfg(not(windows))]
fn sample_memory() -> SystemStats {
    SystemStats {
        updated_at: now_ms(),
        ..Default::default()
    }
}

#[cfg(windows)]
fn read_cpu_times() -> Option<(u64, u64, u64)> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::GetSystemTimes;

    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();

    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;

    let to_u64 = |ft: FILETIME| ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
    Some((to_u64(idle), to_u64(kernel), to_u64(user)))
}

#[cfg(windows)]
fn trim_memory_impl() -> Result<MemoryTrimResult, String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::ProcessStatus::{K32EmptyWorkingSet, K32EnumProcesses};
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA,
    };

    let before = sample_memory();
    let self_pid = std::process::id();

    let mut pids: Vec<u32> = vec![0; 1024];
    let mut bytes_returned: u32 = 0;

    loop {
        let cap_bytes = (pids.len() * std::mem::size_of::<u32>()) as u32;
        let res = unsafe { K32EnumProcesses(pids.as_mut_ptr(), cap_bytes, &mut bytes_returned) };
        if !res.as_bool() {
            return Err("无法枚举系统进程".into());
        }
        if bytes_returned < cap_bytes || pids.len() >= 8192 {
            break;
        }
        pids.resize(pids.len() * 2, 0);
    }

    let count = (bytes_returned as usize) / std::mem::size_of::<u32>();
    let mut trimmed: u32 = 0;
    let mut skipped: u32 = 0;

    for &pid in &pids[..count] {
        if pid == 0 || pid == 4 || pid == self_pid {
            skipped = skipped.saturating_add(1);
            continue;
        }

        let handle = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA,
                false,
                pid,
            )
        };
        let Ok(h) = handle else {
            skipped = skipped.saturating_add(1);
            continue;
        };

        let ok = unsafe { K32EmptyWorkingSet(h) }.as_bool();
        unsafe {
            let _ = CloseHandle(h);
        }

        if ok {
            trimmed = trimmed.saturating_add(1);
        } else {
            skipped = skipped.saturating_add(1);
        }
    }

    // Give the Windows memory manager a brief moment to reflect updated counters.
    std::thread::sleep(Duration::from_millis(120));
    let after = sample_memory();

    Ok(MemoryTrimResult {
        before_pct: before.memory_pct,
        after_pct: after.memory_pct,
        freed_mb: compute_freed_mb(before.memory_used_mb, after.memory_used_mb),
        trimmed_processes: trimmed,
        skipped_processes: skipped,
        updated_at: after.updated_at,
    })
}

#[cfg(not(windows))]
fn trim_memory_impl() -> Result<MemoryTrimResult, String> {
    Err("仅 Windows 支持释放内存".into())
}

#[cfg(windows)]
fn launch_quick_tool_impl(tool: QuickTool) -> Result<(), String> {
    use std::process::Command;

    match tool {
        QuickTool::Calculator => {
            Command::new("calc.exe")
                .spawn()
                .map_err(|e| format!("无法启动计算器：{e}"))?;
        }
        QuickTool::Notepad => {
            Command::new("notepad.exe")
                .spawn()
                .map_err(|e| format!("无法启动记事本：{e}"))?;
        }
        QuickTool::TaskManager => {
            Command::new("taskmgr.exe")
                .spawn()
                .map_err(|e| format!("无法启动任务管理器：{e}"))?;
        }
        QuickTool::PcManager => {
            Command::new("explorer.exe")
                .arg(format!("shell:AppsFolder\\{PC_MANAGER_AUMID}"))
                .spawn()
                .map_err(|e| format!("无法打开微软电脑管家：{e}"))?;
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn launch_quick_tool_impl(_tool: QuickTool) -> Result<(), String> {
    Err("仅 Windows 支持快捷工具启动".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_accepts_known_and_rejects_arbitrary() {
        assert_eq!(parse_quick_tool("calculator"), Ok(QuickTool::Calculator));
        assert_eq!(parse_quick_tool(" notepad "), Ok(QuickTool::Notepad));
        assert_eq!(parse_quick_tool("taskmgr"), Ok(QuickTool::TaskManager));
        assert_eq!(parse_quick_tool("pcmanager"), Ok(QuickTool::PcManager));

        assert!(parse_quick_tool("cmd.exe").is_err());
        assert!(parse_quick_tool("calculator && whoami").is_err());
        assert!(parse_quick_tool("").is_err());
    }

    #[test]
    fn memory_pct_handles_boundaries() {
        assert_eq!(compute_memory_pct(0, 0), 0);
        assert_eq!(compute_memory_pct(8 * 1024, 16 * 1024), 50);
        assert_eq!(compute_memory_pct(17 * 1024, 16 * 1024), 100);
    }

    #[test]
    fn cpu_pct_calculates_delta_safely() {
        assert_eq!(compute_cpu_pct((10, 20, 30), (10, 20, 30)), None);
        // total delta = 80 (kernel) + 20 (user) = 100, idle delta = 25 => busy = 75%
        assert_eq!(compute_cpu_pct((100, 200, 300), (125, 280, 320)), Some(75));
    }

    #[test]
    fn freed_mb_saturates_at_zero() {
        assert_eq!(compute_freed_mb(10_000, 8_200), 1_800);
        assert_eq!(compute_freed_mb(8_000, 8_500), 0);
    }

    #[test]
    fn temperature_formats_and_limits() {
        assert_eq!(parse_temperature("52.3 °C", false), Some(52));
        assert_eq!(parse_temperature("44,5 °C", false), Some(45));
        assert_eq!(parse_temperature("52 °C", false), Some(52));
        assert_eq!(parse_temperature("130℃", false), Some(130));
        assert_eq!(parse_temperature("41", true), Some(41));
        assert_eq!(parse_temperature("41", false), None);
        for v in ["", "NaN °C", "0 °C", "-1 °C", "130.1 °C", "55 %", "50 °F"] {
            assert_eq!(parse_temperature(v, true), None, "{v}");
        }
    }

    #[test]
    fn gpu_load_limits_and_priority() {
        use serde_json::json;
        for (value, expected) in [
            ("0 %", Some(0)),
            ("100%", Some(100)),
            ("-0.1%", None),
            ("100.1%", None),
            ("NaN%", None),
        ] {
            assert_eq!(
                lhm_readings(&json!({"SensorId":"/gpu/load/0","Value":value})).2,
                expected
            );
        }
        let mut root = json!({"Children":[
            {"SensorId":"/gpu/load/1","Value":"12%"},
            {"SensorId":"/gpu/load/2","Text":"D3D 3D","Value":"42,5 %"},
            {"SensorId":"/gpu/load/3","Text":"GPU Core","Value":"75%"},
            {"SensorId":"/gpu-nvidia/0/load/0","Type":"Load","Value":"101"}
        ]});
        assert_eq!(lhm_readings(&root).2, Some(43));
        root["Children"][3]["Value"] = json!("0");
        assert_eq!(lhm_readings(&root).2, Some(0));
    }

    #[test]
    fn sensor_priority_and_missing_fields() {
        use serde_json::json;
        let mut root = json!({"Children":[{},{"Children":[
            {"SensorId":"/amdcpu/0/temperature/2","Value":"0 °C"},
            {"SensorId":"/cpu/temperature/1"},
            {"SensorId":"/gpu/load/0","Value":"98 °C"},
            {"Value":"90 °C"}
        ]}]});
        assert_eq!(lhm_readings(&root), (None, None, None));
        let push = |r: &mut serde_json::Value, v| {
            r["Children"][1]["Children"].as_array_mut().unwrap().push(v)
        };
        push(
            &mut root,
            json!({"SensorId":"/intelcpu/0/temperature/1","Value":"39 °C"}),
        );
        push(
            &mut root,
            json!({"SensorId":"/gpu/temperature/1","Value":"42℃"}),
        );
        assert_eq!(lhm_readings(&root), (Some(39), Some(42), None));
        push(
            &mut root,
            json!({"SensorId":"/cpu/temperature/3","Text":"CPU PACKAGE","Value":"55","Type":"Temperature"}),
        );
        push(
            &mut root,
            json!({"SensorId":"/gpu/temperature/3","Text":"gpu core","Value":"47 °C"}),
        );
        assert_eq!(lhm_readings(&root), (Some(55), Some(47), None));
        push(
            &mut root,
            json!({"SensorId":"/amdcpu/0/temperature/2","Value":"60 °C"}),
        );
        push(
            &mut root,
            json!({"SensorId":"/gpu-nvidia/0/temperature/0","Value":"51 °C"}),
        );
        assert_eq!(lhm_readings(&root), (Some(60), Some(51), None));
    }

    #[test]
    fn http_status_and_framing() {
        use serde_json::json;
        fn probe(response: Vec<u8>) -> Option<serde_json::Value> {
            use std::io::{Read, Write};
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/data.json", listener.local_addr().unwrap());
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut buf = [0; 4096];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(&response);
            });
            let result = fetch_json(&url);
            server.join().unwrap();
            result
        }
        assert_eq!(probe(b"HTTP/1.0 200 OK\r\nContent-Length: 2\r\n\r\n{}".to_vec()), Some(json!({})));
        assert_eq!(probe(b"HTTP/1.1 503 Error\r\n\r\n{}".to_vec()), None);
        assert_eq!(probe(b"HTTP/1.1 302 Found\r\nLocation: /next\r\n\r\n{}".to_vec()), None);
        let header = "HTTP/1.1 200 OK\r\ntransfer-encoding: Chunked\r\n\r\n";
        assert_eq!(probe(format!("{header}1\r\n{{\r\n1;x=y\r\n}}\r\n0\r\n\r\n").into_bytes()), Some(json!({})));
        assert_eq!(probe(format!("{header}a\r\nshort").into_bytes()), None);
        assert_eq!(probe(format!("{header}200001\r\n{}{{}}\r\n0\r\n\r\n", " ".repeat(2097151)).into_bytes()), None);
    }

    #[test]
    fn temperature_changes_emit_immediately() {
        for cpu in [true, false] {
            let stats = |v| SystemStats {
                cpu_temp_c: if cpu { v } else { None },
                gpu_temp_c: if cpu { None } else { v },
                ..Default::default()
            };
            for (a, b) in [(None, Some(50)), (Some(50), Some(51)), (Some(51), None)] {
                assert!(should_emit_stats(Some(&stats(a)), &stats(b), 1));
            }
            assert!(!should_emit_stats(
                Some(&stats(Some(50))),
                &stats(Some(50)),
                1
            ));
        }
    }

    #[test]
    fn should_emit_filters_noise() {
        let base = SystemStats {
            memory_pct: 55,
            memory_used_mb: 8800,
            memory_total_mb: 16000,
            cpu_pct: Some(12),
            updated_at: 1,
            ..Default::default()
        };
        assert!(should_emit_stats(None, &base, 1));
        assert!(!should_emit_stats(Some(&base), &base, 1));
        assert!(!should_emit_stats(
            Some(&base),
            &SystemStats {
                cpu_pct: Some(13),
                ..base.clone()
            },
            2
        ));
        assert!(should_emit_stats(
            Some(&base),
            &SystemStats {
                cpu_pct: Some(14),
                ..base.clone()
            },
            2
        ));
        assert!(should_emit_stats(
            Some(&base),
            &SystemStats {
                memory_pct: 56,
                ..base.clone()
            },
            1
        ));
        assert!(should_emit_stats(Some(&base), &base, HEARTBEAT_TICKS));
    }
}

#[cfg(windows)]
struct Snapshot {
    at: std::time::Instant,
    counters: std::collections::HashMap<u64, (u64, u64)>,
}

// HardwareInterface set, FilterInterface clear. Skip software loopback and tunnels.
fn physical(kind: u32, up: bool, flags: u8, tunnel: i32) -> bool {
    up && !matches!(kind, 24 | 131) && tunnel == 0 && flags & 3 == 1
}

#[cfg(windows)]
fn network_snapshot() -> Option<Snapshot> {
    use windows::Win32::NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp};
    unsafe {
        let mut table = std::ptr::null_mut();
        GetIfTable2(&mut table).ok().ok()?;
        let rows =
            std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let counters = rows
            .iter()
            .filter(|r| {
                physical(
                    r.Type,
                    r.OperStatus == IfOperStatusUp,
                    r.InterfaceAndOperStatusFlags._bitfield,
                    r.TunnelType.0,
                )
            })
            .map(|r| (r.InterfaceLuid.Value, (r.OutOctets, r.InOctets)))
            .collect();
        FreeMibTable(table.cast());
        Some(Snapshot {
            at: std::time::Instant::now(),
            counters,
        })
    }
}

#[cfg(windows)]
fn rates(prev: &Snapshot, cur: &Snapshot) -> Option<(u64, u64)> {
    let elapsed = cur.at.checked_duration_since(prev.at)?.as_secs_f64();
    if elapsed < 0.1 {
        return None;
    }
    let (up, down) = cur
        .counters
        .iter()
        .filter_map(|(id, (u, d))| {
            let (a, b) = prev.counters.get(id)?;
            Some((u.checked_sub(*a)?, d.checked_sub(*b)?))
        })
        .reduce(|(a, b), (c, d)| (a.saturating_add(c), b.saturating_add(d)))?;
    Some(((up as f64 / elapsed) as u64, (down as f64 / elapsed) as u64))
}

#[cfg(all(test, windows))]
#[test]
fn network_filters_and_deltas() {
    assert!(physical(6, true, 1, 0));
    for (kind, up, flags, tunnel) in [
        (24, true, 1, 0),
        (131, true, 1, 0),
        (6, false, 1, 0),
        (6, true, 0, 0),
        (6, true, 3, 0),
        (6, true, 1, 2),
    ] {
        assert!(!physical(kind, up, flags, tunnel));
    }
    let at = std::time::Instant::now();
    let snap = |ms, id, u, d| Snapshot {
        at: at + Duration::from_millis(ms),
        counters: [(id, (u, d))].into(),
    };
    let a = snap(0, 1, 100, 200);
    assert_eq!(rates(&a, &snap(2000, 1, 500, 800)), Some((200, 300)));
    assert_eq!(rates(&a, &snap(20, 1, 500, 800)), None);
    assert_eq!(rates(&a, &snap(2000, 1, 1, 800)), None);
    assert_eq!(rates(&a, &snap(2000, 2, 500, 800)), None);
    let base = SystemStats::default();
    for next in [
        SystemStats {
            gpu_pct: Some(0),
            ..Default::default()
        },
        SystemStats {
            net_up_bps: Some(10),
            ..Default::default()
        },
        SystemStats {
            temp_source: Some("sensors".into()),
            ..Default::default()
        },
    ] {
        assert!(should_emit_stats(Some(&base), &next, 1));
    }
}

#[cfg(all(test, windows))]
#[test]
#[ignore = "requires an active physical adapter"]
fn live_network() {
    let a = network_snapshot().unwrap();
    std::thread::sleep(Duration::from_secs(2));
    let b = network_snapshot().unwrap();
    println!(
        "interfaces={} (up,down) B/s={:?}",
        b.counters.len(),
        rates(&a, &b).unwrap()
    );
}
