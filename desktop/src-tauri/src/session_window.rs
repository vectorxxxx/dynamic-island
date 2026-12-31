//! A launcher PID belongs to PowerShell, not to the console host. Bind the
//! child's real process handle to a single marked terminal on this desktop.

use std::{
    collections::HashMap,
    os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    process::Child,
    sync::{Arc, LazyLock, Mutex, OnceLock},
    thread,
    time::Duration,
};
use windows::{
    core::PWSTR,
    Win32::{
        Foundation::{BOOL, HANDLE, HWND, LPARAM, WAIT_TIMEOUT},
        System::{
            Com::CoCreateGuid,
            Threading::{
                OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            },
        },
        UI::WindowsAndMessaging::{
            EnumWindows, FlashWindowEx, GetClassNameW, GetForegroundWindow, GetWindowTextW,
            GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow,
            ShowWindowAsync, FLASHWINFO, FLASHW_TRAY, SW_RESTORE,
        },
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FocusError {
    Unavailable,
    Ambiguous,
    Denied,
    Flashed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Host {
    Console,
    Terminal,
}

impl Host {
    fn recognizes(self, image: &str) -> bool {
        match self {
            Self::Console => {
                image.eq_ignore_ascii_case("conhost.exe")
                    || image.eq_ignore_ascii_case("OpenConsole.exe")
            }
            Self::Terminal => image.eq_ignore_ascii_case("WindowsTerminal.exe"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WindowKey {
    hwnd: isize,
    pid: u32,
    thread: u32,
    host: Host,
}

struct Window {
    key: WindowKey,
    process: OwnedHandle,
}

struct Target {
    child: OwnedHandle,
    caption: String,
    hook_key: Option<String>,
    window: OnceLock<Window>,
}

static TARGETS: LazyLock<Mutex<HashMap<String, Arc<Target>>>> = LazyLock::new(Default::default);

pub(crate) fn new_marker() -> Option<String> {
    let id = unsafe { CoCreateGuid().ok()? };
    Some(format!("{:08X}{:04X}", id.data1, id.data2))
}

pub(crate) fn caption(title: &str, marker: &str) -> String {
    // Match executor::quote's PowerShell smart-quote normalization. Keep the
    // marker intact even if a workflow supplies a long or multiline label.
    let title: String = title
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect::<String>()
        .replace(['‘', '’', '‚', '‛'], "'");
    format!("Codex · {title} [{marker}]")
}

fn marked(title: &str) -> bool {
    title
        .strip_suffix(']')
        .and_then(|s| s.rsplit_once(" ["))
        .is_some_and(|(_, marker)| {
            marker.len() == 12 && marker.bytes().all(|b| b.is_ascii_hexdigit())
        })
}

fn alive(process: &OwnedHandle) -> bool {
    unsafe { WaitForSingleObject(HANDLE(process.as_raw_handle()), 0) == WAIT_TIMEOUT }
}

pub(crate) fn track(run_id: &str, child: &Child, caption: &str, hook_key: Option<&str>) {
    if run_id.is_empty() || !marked(caption) {
        return;
    }
    let Ok(child) = child.as_handle().try_clone_to_owned() else {
        return;
    };
    let target = Arc::new(Target {
        child,
        caption: caption.to_owned(),
        hook_key: hook_key
            .filter(|key| !key.trim().is_empty())
            .map(str::to_owned),
        window: OnceLock::new(),
    });
    TARGETS
        .lock()
        .unwrap()
        .insert(run_id.to_owned(), target.clone());
    // Bind briefly during shell startup, before a CLI can replace its console
    // title. No permanent polling, and no foreground action on this thread.
    let _ = thread::Builder::new()
        .name("terminal-id".into())
        .spawn(move || {
            for _ in 0..40 {
                if !alive(&target.child) || target.bind().is_ok() {
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
        });
}

pub(crate) fn forget(run_id: &str) {
    TARGETS.lock().unwrap().remove(run_id);
}

fn tracked(run_id: &str) -> Option<Arc<Target>> {
    let target = TARGETS.lock().unwrap().get(run_id)?.clone();
    alive(&target.child).then_some(target)
}

pub(crate) fn is_tracked(run_id: &str) -> bool {
    tracked(run_id).is_some()
}

// Never derive an association from the public run ID, a workflow name or PID.
pub(crate) fn linked_run(hook_key: &str) -> Option<String> {
    if hook_key.trim().is_empty() {
        return None;
    }
    let targets = TARGETS.lock().unwrap();
    let mut matches = targets
        .iter()
        .filter(|(_, target)| target.hook_key.as_deref() == Some(hook_key) && alive(&target.child));
    let (id, _) = matches.next()?;
    matches.next().is_none().then(|| id.clone())
}

fn identity(hwnd: HWND) -> Option<WindowKey> {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return None;
        }
        let mut class = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut class) as usize;
        let name = &class[..len];
        let host = if name == windows::core::w!("ConsoleWindowClass").as_wide() {
            Host::Console
        } else if name == windows::core::w!("CASCADIA_HOSTING_WINDOW_CLASS").as_wide() {
            Host::Terminal
        } else {
            return None;
        };
        let mut pid = 0;
        let thread = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        (thread != 0 && pid != 0).then_some(WindowKey {
            hwnd: hwnd.0 as isize,
            pid,
            thread,
            host,
        })
    }
}

fn exact_title(hwnd: HWND, expected: &str) -> bool {
    let mut text = [0u16; 256];
    let len = unsafe { GetWindowTextW(hwnd, &mut text) } as usize;
    len > 0 && len < text.len() - 1 && text[..len].iter().copied().eq(expected.encode_utf16())
}

fn unique(mut matches: impl Iterator<Item = WindowKey>) -> Result<WindowKey, FocusError> {
    let key = matches.next().ok_or(FocusError::Unavailable)?;
    if matches.next().is_some() {
        return Err(FocusError::Ambiguous);
    }
    Ok(key)
}

fn same_target(
    bound: WindowKey,
    current: Option<WindowKey>,
    title_matches: impl FnOnce() -> bool,
) -> Result<(), FocusError> {
    if current != Some(bound) {
        return Err(FocusError::Unavailable);
    }
    // A dedicated console stays attached to its original child. In Windows
    // Terminal the same HWND can now be showing a different tab or pane.
    if bound.host == Host::Terminal && !title_matches() {
        return Err(FocusError::Ambiguous);
    }
    Ok(())
}

fn find(caption: &str) -> Result<WindowKey, FocusError> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        // EnumWindows calls synchronously and never retains the borrowed Vec.
        if let Some(key) = identity(hwnd) {
            (*(data.0 as *mut Vec<WindowKey>)).push(key);
        }
        BOOL(1)
    }
    let mut windows = Vec::<WindowKey>::new();
    unsafe {
        EnumWindows(
            Some(collect),
            LPARAM(std::ptr::from_mut(&mut windows) as isize),
        )
        .map_err(|_| FocusError::Unavailable)?;
    }
    unique(
        windows
            .into_iter()
            .filter(|w| exact_title(HWND(w.hwnd as _), caption)),
    )
}

fn open_host(key: WindowKey) -> Option<OwnedHandle> {
    unsafe {
        let handle = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            false,
            key.pid,
        )
        .ok()?;
        // OpenProcess transfers one handle to us. OwnedHandle closes it even
        // if querying the image fails or this PID is not a supported host.
        let owned = OwnedHandle::from_raw_handle(handle.0);
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut len,
        )
        .ok()?;
        let path = String::from_utf16_lossy(&path[..len as usize]);
        key.host
            .recognizes(Path::new(&path).file_name()?.to_str()?)
            .then_some(owned)
    }
}

impl Target {
    fn bind(&self) -> Result<&Window, FocusError> {
        if let Some(window) = self.window.get() {
            return Ok(window);
        }
        let key = find(&self.caption)?;
        let hwnd = HWND(key.hwnd as _);
        let process = open_host(key).ok_or(FocusError::Unavailable)?;
        if !alive(&self.child)
            || !alive(&process)
            || identity(hwnd) != Some(key)
            || !exact_title(hwnd, &self.caption)
        {
            return Err(FocusError::Unavailable);
        }
        let window = self.window.get_or_init(|| Window { key, process });
        (window.key == key)
            .then_some(window)
            .ok_or(FocusError::Ambiguous)
    }

    fn verify(&self, window: &Window) -> Result<HWND, FocusError> {
        let hwnd = HWND(window.key.hwnd as _);
        if !alive(&self.child) || !alive(&window.process) {
            return Err(FocusError::Unavailable);
        }
        same_target(window.key, identity(hwnd), || {
            exact_title(hwnd, &self.caption)
        })?;
        Ok(hwnd)
    }
}

pub(crate) fn activate(run_id: &str) -> Result<(), FocusError> {
    let target = tracked(run_id).ok_or(FocusError::Unavailable)?;
    let window = target.bind()?;
    let hwnd = target.verify(window)?;
    if window.key.host == Host::Terminal && find(&target.caption)? != window.key {
        return Err(FocusError::Ambiguous);
    }
    unsafe {
        if IsIconic(hwnd).as_bool()
            && !ShowWindowAsync(target.verify(window)?, SW_RESTORE).as_bool()
        {
            return Err(FocusError::Denied);
        }
        if GetForegroundWindow() != hwnd {
            let _ = SetForegroundWindow(target.verify(window)?);
        }
        // Foreground changes across input queues can complete asynchronously.
        for _ in 0..10 {
            if GetForegroundWindow() == hwnd && !IsIconic(hwnd).as_bool() {
                return target.verify(window).map(|_| ());
            }
            thread::sleep(Duration::from_millis(10));
        }
        // FlashWindowEx reports the previous active state, not success. This
        // status means we requested attention, never that focus was granted.
        let _ = FlashWindowEx(&FLASHWINFO {
            cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
            hwnd: target.verify(window)?,
            dwFlags: FLASHW_TRAY,
            uCount: 3,
            dwTimeout: 0,
        });
    }
    Err(FocusError::Flashed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    use windows::{
        core::{w, HSTRING},
        Win32::{
            Foundation::HINSTANCE,
            System::Threading::CREATE_NO_WINDOW,
            UI::WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, HMENU, WINDOW_STYLE, WS_EX_NOACTIVATE,
            },
        },
    };

    const CONSOLE: WindowKey = WindowKey {
        hwnd: 10,
        pid: 20,
        thread: 30,
        host: Host::Console,
    };

    #[test]
    fn bind_only_one_known_console() {
        assert_eq!(unique([].into_iter()), Err(FocusError::Unavailable));
        assert_eq!(unique([CONSOLE].into_iter()), Ok(CONSOLE));
        let other = WindowKey {
            hwnd: 99,
            ..CONSOLE
        };
        assert_eq!(
            unique([CONSOLE, other].into_iter()),
            Err(FocusError::Ambiguous)
        );
        assert!(Host::Console.recognizes("conhost.exe"));
        assert!(Host::Console.recognizes("OpenConsole.exe"));
        assert!(Host::Terminal.recognizes("WindowsTerminal.exe"));
        assert!(!Host::Terminal.recognizes("otherWindowsTerminal.exe"));
        assert!(!Host::Console.recognizes("WindowsTerminal.exe"));
    }

    #[test]
    fn recheck_tab_and_reject_closed_or_reused_windows() {
        let wt = WindowKey {
            host: Host::Terminal,
            ..CONSOLE
        };
        assert_eq!(
            same_target(wt, Some(wt), || false),
            Err(FocusError::Ambiguous)
        );
        assert_eq!(same_target(wt, Some(wt), || true), Ok(()));
        // The dedicated console is still safe after the CLI changes the title.
        assert_eq!(same_target(CONSOLE, Some(CONSOLE), || false), Ok(()));
        for current in [
            None,
            Some(WindowKey { pid: 42, ..wt }),
            Some(WindowKey { thread: 42, ..wt }),
            Some(WindowKey { hwnd: 42, ..wt }),
            Some(CONSOLE),
        ] {
            assert_eq!(
                same_target(wt, current, || true),
                Err(FocusError::Unavailable)
            );
        }
    }

    #[test]
    fn real_hwnd_requires_exact_marked_caption_and_visible_terminal_class() {
        let name = "同名工作流";
        let title = caption(name, &new_marker().unwrap());
        assert!(marked(&title));
        assert_eq!(
            caption("今天\n‘日报’", "123456789ABC"),
            "Codex · 今天'日报' [123456789ABC]"
        );
        assert!(!marked("Codex · 同名工作流"));
        assert!(!marked("Codex · 同名工作流 []"));
        assert!(!marked("Codex · 同名工作流 [12345678901Z]"));
        assert!(marked(&caption(
            &"文\n".repeat(200),
            &new_marker().unwrap()
        )));
        unsafe {
            // A hidden, non-activating test-only HWND. Do not touch the user's windows.
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE,
                w!("STATIC"),
                &HSTRING::from(&title),
                WINDOW_STYLE::default(),
                0,
                0,
                1,
                1,
                HWND::default(),
                HMENU::default(),
                HINSTANCE::default(),
                None,
            )
            .unwrap();
            assert!(exact_title(hwnd, &title));
            assert!(!exact_title(hwnd, &caption(name, &new_marker().unwrap())));
            assert!(!exact_title(hwnd, "Codex · 同名工作流"));
            assert_eq!(identity(hwnd), None);
            DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]
    fn only_a_unique_live_child_can_claim_a_hook() {
        let mut child = Command::new("cmd.exe")
            .args(["/D", "/Q", "/C", "set /p held="])
            .creation_flags(CREATE_NO_WINDOW.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let key = new_marker().unwrap();
        let first = new_marker().unwrap();
        let second = new_marker().unwrap();
        track(&first, &child, "Codex · 无标记", Some(&key));
        assert!(!is_tracked(&first));
        assert_eq!(linked_run(&key), None);
        let target = Arc::new(Target {
            child: child.as_handle().try_clone_to_owned().unwrap(),
            caption: caption("test", &new_marker().unwrap()),
            hook_key: Some(key.clone()),
            window: OnceLock::new(),
        });
        TARGETS
            .lock()
            .unwrap()
            .insert(first.clone(), target.clone());
        assert!(is_tracked(&first));
        assert_eq!(linked_run(""), None);
        assert_eq!(linked_run(" "), None);
        assert_eq!(linked_run(&first), None);
        assert_eq!(linked_run(&key), Some(first.clone()));
        TARGETS.lock().unwrap().insert(second.clone(), target);
        assert_eq!(linked_run(&key), None);
        forget(&second);
        assert_eq!(linked_run(&key), Some(first.clone()));
        drop(child.stdin.take());
        child.wait().unwrap();
        assert!(!is_tracked(&first));
        assert_eq!(linked_run(&key), None);
        assert_eq!(activate(&first), Err(FocusError::Unavailable));
        forget(&first);
        assert_eq!(activate(&first), Err(FocusError::Unavailable));
    }
}
