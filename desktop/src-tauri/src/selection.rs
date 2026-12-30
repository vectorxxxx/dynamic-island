use crate::{clipboard, state::Shared};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    path::Path,
    sync::{
        atomic::{AtomicU32, AtomicUsize, Ordering},
        mpsc::{self, SyncSender},
        Arc, Mutex,
    },
    thread::{self, sleep},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, State};
use windows::{
    core::{Owned, PWSTR},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::{Com::*, Threading::*},
        UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

#[derive(Default, Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SelectionConfig {
    enabled: bool,
    allow_copy_fallback: bool,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionConfigInput {
    enabled: Option<bool>,
    allow_copy_fallback: Option<bool>,
}

#[derive(Default)]
pub struct SelectionState {
    flags: AtomicU32,
    toolbar: AtomicUsize,
    press_id: AtomicU32,
    hook: Mutex<Option<(u32, thread::JoinHandle<()>)>>,
}
impl SelectionState {
    fn config(&self) -> SelectionConfig {
        let f = self.flags.load(Ordering::Acquire);
        SelectionConfig {
            enabled: f & 1 != 0,
            allow_copy_fallback: f & 2 != 0,
        }
    }
    pub fn enabled(&self) -> bool {
        self.flags.load(Ordering::Relaxed) & 1 != 0
    }
    fn update(&self, input: SelectionConfigInput) -> SelectionConfig {
        let _ = self
            .flags
            .try_update(Ordering::AcqRel, Ordering::Acquire, |f| {
                let on = input.enabled.unwrap_or(f & 1 != 0);
                let copy = input.allow_copy_fallback.unwrap_or(f & 2 != 0);
                Some(on as u32 | ((copy as u32) << 1))
            });
        self.config()
    }
    pub fn stop(&self) {
        self.flags.store(0, Ordering::Release);
        if let Some((tid, handle)) = self.hook.lock().unwrap().take() {
            if unsafe { PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0)) }.is_ok() {
                let _ = handle.join();
            }
        }
    }
}
#[tauri::command]
pub fn get_selection_config(state: State<'_, Arc<Shared>>) -> SelectionConfig {
    state.selection.config()
}
#[tauri::command]
pub fn set_selection_config(
    state: State<'_, Arc<Shared>>,
    config: SelectionConfigInput,
) -> Result<SelectionConfig, String> {
    if config.enabled == Some(true) && state.selection.hook.lock().unwrap().is_none() {
        return Err("划词鼠标监听不可用".into());
    }
    Ok(state.selection.update(config))
}

#[derive(Clone, Copy)]
struct Click {
    x: i32,
    y: i32,
    time: u32,
}
#[derive(Default)]
struct Gesture {
    down: Option<Click>,
    last: Option<Click>,
}
impl Gesture {
    fn release(&mut self, up: Click) -> bool {
        let Some(d) = self.down.take() else {
            return false;
        };
        let prev = self.last.take();
        if d.x.abs_diff(up.x) >= 10 || d.y.abs_diff(up.y) >= 10 {
            return true;
        }
        self.last = Some(d);
        prev.is_some_and(|p| {
            d.time.wrapping_sub(p.time) <= 500 && d.x.abs_diff(p.x) <= 4 && d.y.abs_diff(p.y) <= 4
        })
    }
}
enum GestureEvent {
    Dismiss,
    Release(Instant, Click, u32),
}
struct Hook {
    shared: Arc<Shared>,
    gesture: Gesture,
    tx: SyncSender<GestureEvent>,
}
thread_local! {static HOOK:RefCell<Option<Hook>>=const{RefCell::new(None)};}
unsafe extern "system" fn mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let event = w.0 as u32;
    if code == 0 && matches!(event, WM_LBUTTONDOWN | WM_LBUTTONUP) {
        HOOK.with(|slot| {
            let Ok(mut h) = slot.try_borrow_mut() else {
                return;
            };
            let Some(h) = h.as_mut() else { return };
            if !h.shared.selection.enabled() {
                h.gesture = Gesture::default();
                return;
            }
            let m = &*(l.0 as *const MSLLHOOKSTRUCT);
            if m.flags & LLMHF_INJECTED != 0 {
                return;
            }
            let click = Click {
                x: m.pt.x,
                y: m.pt.y,
                time: m.time,
            };
            // A new press invalidates any pending read of the previous selection.
            if event == WM_LBUTTONDOWN {
                h.shared.selection.press_id.fetch_add(1, Ordering::Relaxed);
            }
            let toolbar = HWND(h.shared.selection.toolbar.load(Ordering::Acquire) as _);
            if !toolbar.0.is_null() && IsWindowVisible(toolbar).as_bool() {
                let mut rect = windows::Win32::Foundation::RECT::default();
                if GetWindowRect(toolbar, &mut rect).is_ok()
                    && (rect.left..rect.right).contains(&click.x)
                    && (rect.top..rect.bottom).contains(&click.y)
                {
                    h.gesture = Gesture::default();
                    return;
                }
                if event == WM_LBUTTONDOWN {
                    let _ = h.tx.try_send(GestureEvent::Dismiss);
                }
            }
            if event == WM_LBUTTONDOWN {
                h.gesture.down = Some(click)
            } else if h.gesture.release(click) {
                let press = h.shared.selection.press_id.load(Ordering::Relaxed);
                let _ =
                    h.tx.try_send(GestureEvent::Release(Instant::now(), click, press));
            }
        });
    }
    CallNextHookEx(None, code, w, l)
}
pub fn start(app: AppHandle, shared: Arc<Shared>) {
    let (tx, rx) = mpsc::sync_channel(4);
    let (ready, wait) = mpsc::channel();
    let hook_shared = shared.clone();
    let handle = thread::spawn(move || unsafe {
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        HOOK.with(|slot| {
            slot.replace(Some(Hook {
                shared: hook_shared,
                gesture: Gesture::default(),
                tx,
            }))
        });
        let Ok(hook) = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), None, 0) else {
            return;
        };
        let _ = ready.send(GetCurrentThreadId());
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {}
        let _ = UnhookWindowsHookEx(hook);
        HOOK.with(|slot| slot.take());
    });
    let Ok(tid) = wait.recv() else { return };
    *shared.selection.hook.lock().unwrap() = Some((tid, handle));
    thread::spawn(move || unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return;
        }
        if let Ok(uia) =
            CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
        {
            for event in rx {
                let GestureEvent::Release(when, click, press) = event else {
                    let _ = app.emit("suggestions:dismiss", ());
                    continue;
                };
                let current = || {
                    shared.selection.enabled()
                        && shared.selection.press_id.load(Ordering::Relaxed) == press
                };
                if !current() || when.elapsed() > Duration::from_millis(300) {
                    continue;
                }
                let target = GetForegroundWindow();
                sleep(Duration::from_millis(60));
                if !current() {
                    continue;
                }
                if let Some(text) = selection(&app, &shared, &uia, target) {
                    if current() && GetForegroundWindow() == target {
                        clipboard::offer_selection_text(&app, &shared, &text, [click.x, click.y]);
                    }
                }
            }
        }
        CoUninitialize();
    });
}

fn blocked(name: &str) -> bool {
    [
        "cmd.exe",
        "powershell.exe",
        "pwsh.exe",
        "windowsterminal.exe",
        "conhost.exe",
        "wezterm-gui.exe",
        "alacritty.exe",
        "mintty.exe",
        "keepass.exe",
        "keepassxc.exe",
        "1password.exe",
        "bitwarden.exe",
        "taskmgr.exe",
        "mstsc.exe",
    ]
    .iter()
    .any(|s| name.eq_ignore_ascii_case(s))
}
fn allowed(pid: u32) -> bool {
    if pid == 0 || pid == std::process::id() {
        return false;
    }
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let process = Owned::new(handle);
        let mut buf = [0; 1024];
        let mut len = buf.len() as u32;
        if QueryFullProcessImageNameW(
            *process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_err()
        {
            return false;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        Path::new(&path)
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|s| !blocked(s))
    }
}
fn idle() -> bool {
    [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN, VK_LBUTTON]
        .iter()
        .all(|k| unsafe { GetAsyncKeyState(k.0 as i32) >= 0 })
}
unsafe fn selection(
    app: &AppHandle,
    shared: &Arc<Shared>,
    uia: &IUIAutomation,
    target: HWND,
) -> Option<String> {
    if !shared.selection.enabled() || GetForegroundWindow() != target || !idle() {
        return None;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(target, Some(&mut pid));
    if !allowed(pid) {
        return None;
    }
    let element = uia.GetFocusedElement().ok()?;
    if element.CurrentIsPassword().ok()?.as_bool() {
        return None;
    }
    let focused_pid = element.CurrentProcessId().ok()? as u32;
    if focused_pid != pid && !allowed(focused_pid) {
        return None;
    }
    if let Ok(ranges) = element
        .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
        .and_then(|pattern| pattern.GetSelection())
    {
        for i in 0..ranges.Length().ok()? {
            let value = ranges.GetElement(i).ok()?.GetText(4001).ok()?;
            let text = String::from_utf16(value.as_wide()).ok()?;
            if !text.trim().is_empty() {
                return Some(text);
            }
        }
    }
    if !shared.selection.config().allow_copy_fallback {
        return None;
    }
    let owner = HWND(app.get_webview_window("main")?.hwnd().ok()?.0);
    clipboard::selection_copy(
        shared,
        owner,
        [pid, focused_pid],
        || {
            let current = uia.GetFocusedElement().ok()?;
            if current.CurrentIsPassword().ok()?.as_bool()
                || !uia.CompareElements(&element, &current).ok()?.as_bool()
            {
                return None;
            }
            let config = shared.selection.config();
            if !config.enabled
                || !config.allow_copy_fallback
                || GetForegroundWindow() != target
                || !idle()
                || GetAsyncKeyState(VK_C.0 as i32) < 0
            {
                return None;
            }
            Some(())
        },
        copy_keys,
    )
}

fn copy_keys() -> bool {
    let key = |vk: VIRTUAL_KEY, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: unsafe { MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_VSC) } as u16,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let send = |events: &[INPUT]| unsafe {
        SendInput(events, std::mem::size_of::<INPUT>() as i32) as usize
    };
    let n = send(&[
        key(VK_CONTROL, KEYBD_EVENT_FLAGS(0)),
        key(VK_C, KEYBD_EVENT_FLAGS(0)),
    ]);
    if n == 0 {
        return false;
    }
    sleep(Duration::from_millis(20));
    let up = [key(VK_C, KEYEVENTF_KEYUP), key(VK_CONTROL, KEYEVENTF_KEYUP)];
    let events = &up[2 - n..];
    let released = send(events);
    if released < events.len() {
        send(&events[released..]);
    }
    n == 2
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn triple_click_refreshes_selection() {
        let mut gesture = Gesture::default();
        for (time, expected) in [(0, false), (120, true), (240, true), (800, false)] {
            let down = Click { x: 20, y: 30, time };
            gesture.down = Some(down);
            assert_eq!(
                gesture.release(Click {
                    time: time + 30,
                    ..down
                }),
                expected,
                "at {time} ms"
            );
        }
    }
    #[test]
    fn gestures() {
        let click = |x, y, time| Click { x, y, time };
        for (dx, dy, expected) in [(9, 9, false), (10, 0, true), (0, -10, true)] {
            let mut g = Gesture {
                down: Some(click(0, 0, 1)),
                last: None,
            };
            assert_eq!(g.release(click(dx, dy, 10)), expected)
        }
        for (dt, x, expected) in [(500, 4, true), (501, 4, false), (300, 5, false)] {
            let mut g = Gesture::default();
            g.down = Some(click(0, 0, 1));
            assert!(!g.release(click(0, 0, 2)));
            g.down = Some(click(x, 4, 1 + dt));
            assert_eq!(g.release(click(x, 4, 2 + dt)), expected)
        }
    }
    #[test]
    fn process_filter() {
        for n in [
            "CMD.EXE",
            "PowerShell.exe",
            "WindowsTerminal.exe",
            "KeePassXC.exe",
            "Bitwarden.exe",
            "mstsc.exe",
        ] {
            assert!(blocked(n))
        }
        for n in ["msedge.exe", "Code.exe", "ExampleChat.exe"] {
            assert!(!blocked(n))
        }
    }
    #[test]
    fn config() {
        let st = SelectionState::default();
        assert_eq!(st.config(), SelectionConfig::default());
        let c = st
            .update(serde_json::from_str(r#"{"enabled":true,"allowCopyFallback":true}"#).unwrap());
        assert!(c.enabled && c.allow_copy_fallback);
        assert!(
            !st.update(SelectionConfigInput {
                enabled: Some(false),
                ..Default::default()
            })
            .enabled
        );
        assert!(st.config().allow_copy_fallback);
    }
}

// Both the hook and the monitor work area use physical desktop coordinates.
fn popup_origin([x, y]: [i32; 2], [l, t, r, b]: [i32; 4], [w, h]: [i32; 2], gap: i32) -> [i32; 2] {
    let below = y + gap;
    let top = if below + h <= b { below } else { y - gap - h };
    [
        (x - gap * 2).clamp(l, (r - w).max(l)),
        top.clamp(t, (b - h).max(t)),
    ]
}

// WebView2 creation on Windows must run outside the synchronous IPC handler.
#[tauri::command]
pub async fn prepare_selection_window(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, Arc<Shared>>,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Invalid caller".into());
    }
    let toolbar = match app.get_webview_window("selection") {
        Some(existing) => existing,
        None => {
            let config = app
                .config()
                .app
                .windows
                .iter()
                .find(|w| w.label == "selection")
                .ok_or("Missing selection config")?;
            tauri::WebviewWindowBuilder::from_config(&app, config)
                .and_then(|builder| builder.build())
                .map_err(|e| e.to_string())?
        }
    };
    let hwnd = toolbar.hwnd().map_err(|e| e.to_string())?;
    state
        .selection
        .toolbar
        .store(hwnd.0 as usize, Ordering::Release);
    Ok(())
}

// Older runtimes may lack this hint. Keep the event loop live for first use.
fn memory_target(window: &tauri::WebviewWindow, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    use webview_core::Interface;
    let _ = window.with_webview(move |view| unsafe {
        if let Ok(core) = view
            .controller()
            .CoreWebView2()
            .and_then(|v| v.cast::<ICoreWebView2_19>())
        {
            let _ = core.SetMemoryUsageTargetLevel(if low {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            });
        }
    });
}

#[tauri::command]
pub fn position_suggestions(
    window: tauri::WebviewWindow,
    anchor: Option<[i32; 2]>,
    width: f64,
    height: f64,
) -> tauri::Result<()> {
    if window.label() != "selection" {
        return Ok(());
    }
    let Some([x, y]) = anchor else {
        window.hide()?;
        memory_target(&window, true);
        return Ok(());
    };
    let Some(m) = window.monitor_from_point(x.into(), y.into())? else {
        window.hide()?;
        memory_target(&window, true);
        return Ok(());
    };
    let area = m.work_area();
    let scale = m.scale_factor();
    let px = |v: f64| (v * scale).ceil() as i32;
    let l = area.position.x;
    let t = area.position.y;
    let w = px(width).min(area.size.width as i32);
    let h = px(height).min(area.size.height as i32);
    let [left, top] = popup_origin(
        [x, y],
        [
            l,
            t,
            l + area.size.width as i32,
            t + area.size.height as i32,
        ],
        [w, h],
        px(14.0),
    );
    if !window.is_visible()? {
        memory_target(&window, false);
    }
    window.set_position(tauri::PhysicalPosition::new(left, top))?;
    window.set_size(tauri::PhysicalSize::new(w as u32, h as u32))?;
    window.show()
}

#[test]
fn suggestions_stay_in_cursor_work_area() {
    assert_eq!(
        popup_origin([500, 300], [0, 0, 1920, 1040], [320, 44], 14),
        [472, 314]
    );
    assert_eq!(
        popup_origin([-2, 990], [-1920, 0, 0, 1000], [480, 66], 21),
        [-480, 903]
    );
    assert_eq!(
        popup_origin([1, -990], [0, -1000, 1600, 0], [320, 44], 14),
        [0, -976]
    );
}
