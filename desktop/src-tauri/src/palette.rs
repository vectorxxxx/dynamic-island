use crate::{clipboard, state::Shared};
use serde::Serialize;
use std::sync::{
    atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering},
    mpsc, Arc, Mutex,
};
use std::{
    io::{BufReader, Read},
    path::{Path, PathBuf},
    process::Command,
    thread::sleep,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, State};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use windows::{
    core::{Owned, PWSTR},
    Win32::System::{
        Diagnostics::ToolHelp::*,
        Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
            PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
};

type SharedState<'a> = State<'a, Arc<Shared>>;
const REBIND: u32 = WM_APP + 1;
const INVALID: &str = "热键需包含至少一个修饰键和一个主键，例如 Alt+I";
const UNAVAILABLE: &str = "热键已被其他程序占用或系统保留，请先在 uTools 等工具中释放或换一个组合";
struct Shortcut {
    name: String,
    mods: HOT_KEY_MODIFIERS,
    vk: u32,
}
fn parse(raw: &str) -> Result<Shortcut, String> {
    let mut parts = raw.split('+').map(|v| v.trim().to_ascii_uppercase());
    let key = parts.next_back().ok_or(INVALID)?;
    let mut mods = MOD_NOREPEAT;
    for part in parts {
        let flag = match part.as_str() {
            "CTRL" => MOD_CONTROL,
            "ALT" => MOD_ALT,
            "SHIFT" => MOD_SHIFT,
            "WIN" => MOD_WIN,
            _ => return Err(INVALID.into()),
        };
        if mods.contains(flag) {
            return Err(INVALID.into());
        }
        mods |= flag;
    }
    let mut names = Vec::new();
    for (flag, name) in [
        (MOD_CONTROL, "Ctrl"),
        (MOD_ALT, "Alt"),
        (MOD_SHIFT, "Shift"),
        (MOD_WIN, "Win"),
    ] {
        if mods.contains(flag) {
            names.push(name)
        }
    }
    if names.is_empty() {
        return Err(INVALID.into());
    }
    let (name, vk) = match key.as_str() {
        "SPACE" => ("Space", VK_SPACE.0 as u32),
        "/" => ("/", VK_OEM_2.0 as u32),
        ";" => (";", VK_OEM_1.0 as u32),
        k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => (k, k.as_bytes()[0] as u32),
        _ => return Err(INVALID.into()),
    };
    names.push(name);
    Ok(Shortcut {
        name: names.join("+"),
        mods,
        vk,
    })
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaletteConfig {
    bridge_shortcut: Option<String>,
    enabled: bool,
    shortcut: String,
    registered: bool,
    error: Option<String>,
}
impl Default for PaletteConfig {
    fn default() -> Self {
        Self {
            bridge_shortcut: None,
            enabled: true,
            shortcut: "Alt+I".into(),
            registered: false,
            error: None,
        }
    }
}
struct Request {
    bridge_shortcut: Option<String>,
    enabled: Option<bool>,
    shortcut: Option<Shortcut>,
    reply: mpsc::Sender<Result<PaletteConfig, String>>,
}
#[derive(Default)]
pub struct PaletteState {
    utools: Mutex<()>,
    config: Mutex<PaletteConfig>,
    thread: AtomicU32,
    pending: Mutex<Option<Request>>,
    previous: AtomicIsize,
    pub active: AtomicBool,
}
impl PaletteState {
    fn post(&self, msg: u32) -> Result<(), String> {
        let tid = self.thread.load(Ordering::Acquire);
        if tid != 0 && unsafe { PostThreadMessageW(tid, msg, WPARAM(0), LPARAM(0)) }.is_ok() {
            Ok(())
        } else {
            Err("热键线程不可用".into())
        }
    }
    pub fn stop(&self) {
        let _ = self.post(WM_QUIT);
    }
}
#[tauri::command]
pub fn get_palette_config(state: SharedState<'_>) -> PaletteConfig {
    state.palette.config.lock().unwrap().clone()
}
#[tauri::command]
pub async fn set_palette_config(
    state: SharedState<'_>,
    enabled: Option<bool>,
    shortcut: Option<String>,
    bridge_shortcut: Option<String>,
) -> Result<PaletteConfig, String> {
    let shortcut = shortcut.as_deref().map(parse).transpose()?;
    let (reply, rx) = mpsc::channel();
    {
        let mut slot = state.palette.pending.lock().unwrap();
        if slot.is_some() {
            return Err("正在更新热键，请稍后重试".into());
        }
        *slot = Some(Request {
            bridge_shortcut,
            enabled,
            shortcut,
            reply,
        });
        if let Err(e) = state.palette.post(REBIND) {
            slot.take();
            return Err(e);
        }
    }
    tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(std::time::Duration::from_secs(5)))
        .await
        .map_err(|_| "热键更新失败")?
        .map_err(|_| "热键线程未响应")?
}
// Thread-bound registrations use alternating IDs so a conflict leaves the old key intact.
fn bind(
    c: &mut PaletteConfig,
    id: &mut i32,
    enabled: bool,
    key: Shortcut,
    bridge: Option<String>,
) -> Result<PaletteConfig, String> {
    let bridge_shortcut = bridge
        .or_else(|| c.bridge_shortcut.clone())
        .filter(|v| !v.trim().is_empty())
        .map(|v| parse(&v).map(|k| k.name))
        .transpose()?;
    if bridge_shortcut.as_ref() == Some(&key.name) {
        return Err("桥接热键不能与灵动岛快捷键相同".into());
    }
    let same = enabled && c.registered && key.name == c.shortcut;
    let next = 3 - *id;
    if enabled
        && !same
        && unsafe { RegisterHotKey(HWND::default(), next, key.mods, key.vk) }.is_err()
    {
        c.error = Some(UNAVAILABLE.into());
        return Err(UNAVAILABLE.into());
    }
    if c.registered && !same && unsafe { UnregisterHotKey(HWND::default(), *id) }.is_err() {
        if enabled {
            unsafe {
                let _ = UnregisterHotKey(HWND::default(), next);
            }
        }
        return Err("无法释放原热键".into());
    }
    if enabled && !same {
        *id = next
    }
    *c = PaletteConfig {
        enabled,
        shortcut: key.name,
        bridge_shortcut,
        registered: enabled,
        error: None,
    };
    Ok(c.clone())
}
pub fn start(app: AppHandle, shared: Arc<Shared>) {
    let (ready, wait) = mpsc::channel();
    std::thread::spawn(move || {
        let state = &shared.palette;
        let mut msg = MSG::default();
        let mut id = 1;
        unsafe {
            let _ = PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_NOREMOVE);
        }
        let _ = bind(
            &mut state.config.lock().unwrap(),
            &mut id,
            true,
            parse("Alt+I").unwrap(),
            None,
        );
        state
            .thread
            .store(unsafe { GetCurrentThreadId() }, Ordering::Release);
        let _ = ready.send(());
        while unsafe { GetMessageW(&mut msg, HWND::default(), 0, 0) }.0 > 0 {
            match msg.message {
                REBIND => {
                    let req = state.pending.lock().unwrap().take();
                    if let Some(req) = req {
                        let mut c = state.config.lock().unwrap();
                        let enabled = req.enabled.unwrap_or(c.enabled);
                        let key = req.shortcut.unwrap_or_else(|| parse(&c.shortcut).unwrap());
                        let _ = req.reply.send(bind(
                            &mut c,
                            &mut id,
                            enabled,
                            key,
                            req.bridge_shortcut,
                        ));
                    }
                }
                WM_HOTKEY
                    if msg.wParam.0 == id as usize && state.config.lock().unwrap().registered =>
                {
                    let context = context(clipboard::context_text(&shared).as_deref());
                    let handle = app.clone();
                    let _ = app.run_on_main_thread(move || toggle(&handle, context));
                }
                _ => {}
            }
        }
        state.thread.store(0, Ordering::Release);
        if state.config.lock().unwrap().registered {
            unsafe {
                let _ = UnregisterHotKey(HWND::default(), id);
            }
        }
    });
    let _ = wait.recv();
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct PaletteContext {
    kind: &'static str,
    label: &'static str,
    preview: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    char_count: usize,
}
fn context(text: Option<&str>) -> PaletteContext {
    let s = text.unwrap_or_default().trim();
    let oa = clipboard::demand_url(s);
    let (kind, label) = if oa {
        ("oa_url", "OA 需求页")
    } else if s.is_empty() {
        ("none", "")
    } else {
        ("text", "已复制文本")
    };
    let preview = if oa {
        s.split(['?', '#']).next().unwrap_or_default()
    } else {
        s
    };
    PaletteContext {
        kind,
        label,
        preview: preview
            .chars()
            .take(80)
            .map(|c| {
                if c.is_control() || c.is_whitespace() {
                    ' '
                } else {
                    c
                }
            })
            .collect(),
        url: oa.then(|| s.to_owned()),
        char_count: s.chars().count(),
    }
}
fn toggle(app: &AppHandle, context: PaletteContext) {
    let Some(win) = app.get_webview_window("main") else {
        return;
    };
    let Ok(hwnd) = win.hwnd() else { return };
    let shared = app.state::<Arc<Shared>>();
    let state = &shared.palette;
    let prev = unsafe { GetForegroundWindow() };
    if prev.0 != hwnd.0 {
        state.previous.store(prev.0 as isize, Ordering::Release)
    }
    state.active.store(true, Ordering::Release);
    let _ = win.set_ignore_cursor_events(false);
    if win.show().is_ok() {
        let _ = win.emit("island:visible", true);
    }
    let _ = win.set_focus();
    unsafe {
        let _ = SetForegroundWindow(HWND(hwnd.0));
    }
    let _ = app.emit("palette:toggle", serde_json::json!({"context":context}));
}
#[tauri::command]
pub fn close_palette(state: SharedState<'_>, restore_focus: Option<bool>) {
    state.palette.active.store(false, Ordering::Release);
    let prev = HWND(state.palette.previous.swap(0, Ordering::AcqRel) as _);
    if restore_focus.unwrap_or(true) && !prev.0.is_null() && unsafe { IsWindow(prev) }.as_bool() {
        unsafe {
            let _ = SetForegroundWindow(prev);
        }
    }
}
#[tauri::command]
pub fn open_url_safe(url: String) -> Result<(), String> {
    if clipboard::web_url(&url).is_none() {
        return Err("仅支持合法的 HTTP 或 HTTPS 链接".into());
    }
    if clipboard::open_link(&url) {
        Ok(())
    } else {
        Err("无法打开链接".into())
    }
}
// Deserialize just the public accelerator. Unknown values are skipped by serde.
fn settings_shortcut(reader: impl Read) -> Shortcut {
    #[derive(serde::Deserialize)]
    struct Settings {
        #[serde(rename = "showHotKey")]
        shortcut: String,
    }
    serde_json::from_reader::<_, Settings>(reader)
        .ok()
        .and_then(|v| parse(&v.shortcut).ok())
        .unwrap_or_else(|| parse("Alt+Space").unwrap())
}

fn utools_shortcut() -> Shortcut {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .and_then(|p| std::fs::File::open(p.join(r"uTools\settings")).ok())
        .map(|file| settings_shortcut(BufReader::new(file)))
        .unwrap_or_else(|| parse("Alt+Space").unwrap())
}

fn utools_running() -> Result<bool, String> {
    unsafe {
        let snapshot = Owned::new(
            CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).map_err(|_| "无法检查 uTools 进程")?,
        );
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        Process32FirstW(*snapshot, &mut entry).map_err(|_| "无法枚举进程")?;
        loop {
            let name = entry
                .szExeFile
                .split(|v| *v == 0)
                .next()
                .unwrap_or_default();
            if String::from_utf16_lossy(name).eq_ignore_ascii_case("uTools.exe") {
                return Ok(true);
            }
            if Process32NextW(*snapshot, &mut entry).is_err() {
                return Ok(false);
            }
        }
    }
}

fn utools_foreground() -> Option<HWND> {
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut pid = 0;
        if GetWindowThreadProcessId(hwnd, Some(&mut pid)) == 0 {
            return None;
        }
        let process = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        QueryFullProcessImageNameW(
            *process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .ok()?;
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        (Path::new(&path)
            .file_name()?
            .eq_ignore_ascii_case("uTools.exe")
            && GetForegroundWindow() == hwnd)
            .then_some(hwnd)
    }
}

fn wait_foreground(timeout: Duration) -> Option<HWND> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(hwnd) = utools_foreground() {
            return Some(hwnd);
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        sleep(left.min(Duration::from_millis(30)));
    }
}

fn ensure_utools() -> Result<(), String> {
    if utools_running()? {
        return Ok(());
    }
    let local = std::env::var_os("LOCALAPPDATA")
        .map(|p| PathBuf::from(p).join(r"Programs\utools\uTools.exe"));
    let exe = local
        .into_iter()
        .chain([PathBuf::from(r"C:\Program Files\utools\uTools.exe")])
        .find(|p| p.is_absolute() && p.is_file())
        .ok_or("未找到 uTools，请检查安装路径")?;
    Command::new(exe).spawn().map_err(|_| "启动 uTools 失败")?;
    if wait_foreground(Duration::from_secs(2)).is_none() && !utools_running()? {
        return Err("uTools 启动后未检测到进程".into());
    }
    Ok(())
}

fn keyboard(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}
fn build_hotkey_inputs(key: &Shortcut) -> Vec<INPUT> {
    let mut keys = Vec::new();
    for (flag, vk) in [
        (MOD_CONTROL, VK_CONTROL),
        (MOD_ALT, VK_MENU),
        (MOD_SHIFT, VK_SHIFT),
        (MOD_WIN, VK_LWIN),
    ] {
        if key.mods.contains(flag) {
            keys.push(vk)
        }
    }
    keys.push(VIRTUAL_KEY(key.vk as u16));
    keys.iter()
        .map(|&k| keyboard(k, 0, KEYBD_EVENT_FLAGS(0)))
        .chain(keys.iter().rev().map(|&k| keyboard(k, 0, KEYEVENTF_KEYUP)))
        .collect()
}
fn build_unicode_inputs(query: &str) -> Vec<INPUT> {
    query
        .encode_utf16()
        .flat_map(|unit| {
            [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP]
                .map(|flags| keyboard(VIRTUAL_KEY(0), unit, flags))
        })
        .collect()
}
fn build_enter_inputs() -> [INPUT; 2] {
    let scan = unsafe { MapVirtualKeyW(VK_RETURN.0 as u32, MAPVK_VK_TO_VSC) } as u16;
    let scan = if scan == 0 { 0x1c } else { scan };
    [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP].map(|flags| keyboard(VK_RETURN, scan, flags))
}
fn send(inputs: &[INPUT]) -> Result<(), String> {
    let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        return Err("Windows 未能完整发送输入，请检查程序权限".into());
    }
    Ok(())
}
fn wait_release() -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_millis(250);
    while [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN, VK_RETURN]
        .iter()
        .any(|k| unsafe { GetAsyncKeyState(k.0 as i32) < 0 })
    {
        if Instant::now() >= deadline {
            return Err("请松开修饰键和回车键后重试".into());
        }
        sleep(Duration::from_millis(10));
    }
    Ok(())
}
const BRIDGE: &str = "island-bridge";
const BRIDGE_ERROR: &str = "uTools 未响应直达桥接（可能停留在其他插件中，请先按 Esc 退出，或在设置中配置 bridge 专属热键）";

fn show_utools(state: &PaletteState) -> Result<HWND, String> {
    let hotkey = utools_shortcut();
    ensure_utools()?;
    sleep(Duration::from_millis(60));
    wait_release()?;
    let target = if let Some(hwnd) = utools_foreground() {
        hwnd
    } else {
        {
            // Keep the binding stable across conflict detection and dispatch.
            let config = state.config.lock().unwrap();
            if config.registered && config.shortcut == hotkey.name {
                return Err("uTools 唤起热键与灵动岛已注册的快捷键冲突，请修改其中一个".into());
            }
            send(&build_hotkey_inputs(&hotkey))?;
        }
        wait_foreground(Duration::from_millis(600))
            .ok_or("已发送 uTools 热键，但未检测到搜索框弹出（可检查热键是否被占用）")?
    };
    Ok(target)
}

fn wait_bridge(shared: &Shared, id: &str, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        {
            let mut hub = shared.hub.lock().unwrap();
            if hub.was_bridge_redirect_consumed(id) {
                return true;
            }
            if Instant::now() >= deadline {
                hub.cancel_bridge_redirect(id);
                return false;
            }
        }
        sleep(Duration::from_millis(30).min(deadline.saturating_duration_since(Instant::now())));
    }
}

fn trigger_bridge(shared: &Shared) -> Result<(), String> {
    let state = &shared.palette;
    let shortcut = state.config.lock().unwrap().bridge_shortcut.clone();
    if let Some(raw) = shortcut {
        let key = parse(&raw)?;
        ensure_utools()?;
        wait_release()?;
        let config = state.config.lock().unwrap();
        if config.bridge_shortcut.as_ref() != Some(&raw) {
            return Err("桥接热键已变更，请重试".into());
        }
        return send(&build_hotkey_inputs(&key));
    }
    type_query(shared, show_utools(state)?, BRIDGE, true, true)
}
fn finish_bridge(
    shared: &Shared,
    id: &str,
    attempt: Result<(), String>,
    timeout: Duration,
) -> Result<(), String> {
    if wait_bridge(
        shared,
        id,
        if attempt.is_ok() {
            timeout
        } else {
            Duration::ZERO
        },
    ) {
        return Ok(());
    }
    attempt?;
    Err(BRIDGE_ERROR.into())
}
fn activate_utools(
    shared: &Shared,
    query: Option<String>,
    submit: bool,
    bridge: Option<(String, String, Option<String>)>,
) -> Result<(), String> {
    let state = &shared.palette;
    let _guard = state
        .utools
        .try_lock()
        .map_err(|_| "正在唤起 uTools，请稍后再试")?;
    let query = query.as_deref().unwrap_or_default().trim();
    if query.chars().count() > 120 || query.chars().any(char::is_control) {
        return Err("搜索词须为不超过 120 个字符的单行文本".into());
    }

    let submit = submit && crate::utools_index::current().unique(Some(query));
    let Some((plugin, label, payload)) = bridge else {
        return type_query(shared, show_utools(state)?, query, submit, false);
    };
    if !crate::utools_index::has_feature(&plugin, &label) {
        return Err("未找到本机已安装的 uTools 指令".into());
    }
    if payload.as_ref().is_some_and(|v| v.len() > 65536) {
        return Err("桥接文本过长".into());
    }
    shared
        .clipboard
        .lock()
        .unwrap()
        .suppress_for(Duration::from_secs(4), Instant::now());
    let id = shared
        .hub
        .lock()
        .unwrap()
        .enqueue_bridge_redirect(plugin, label, payload);
    finish_bridge(
        shared,
        &id,
        trigger_bridge(shared),
        Duration::from_millis(1200),
    )
}

fn type_query(
    shared: &Shared,
    target: HWND,
    query: &str,
    submit: bool,
    bridge: bool,
) -> Result<(), String> {
    input_query(query, submit, bridge, |delay, inputs, focus_error| {
        sleep(delay);
        if let Some(message) = focus_error {
            wait_release()?;
            // Unicode input always comes in pairs. Only Enter down is a single guarded event.
            let clipboard = (inputs.len() == 1).then(|| shared.clipboard.lock().unwrap());
            if utools_foreground() != Some(target) {
                return Err(message.into());
            }
            send(inputs)?;
            if let Some(mut st) = clipboard {
                st.suppress_for(Duration::from_secs(4), Instant::now());
            }
            return Ok(());
        }
        // A headless plugin may already have hidden uTools after Enter down.
        send(inputs).or_else(|_| send(inputs))?;
        Ok(())
    })
}

fn input_query(
    query: &str,
    submit: bool,
    bridge: bool,
    mut send_focused: impl FnMut(Duration, &[INPUT], Option<&'static str>) -> Result<(), String>,
) -> Result<(), String> {
    if query.is_empty() {
        return Ok(());
    }
    send_focused(
        Duration::from_millis(180),
        &build_unicode_inputs(query),
        Some("uTools 已失去焦点，未输入搜索词"),
    )?;
    if submit {
        let enter = build_enter_inputs();
        send_focused(
            Duration::from_millis(if bridge { 260 } else { 320 }),
            &enter[..1],
            Some("uTools 已失去焦点，未触发执行"),
        )?;
        send_focused(Duration::from_millis(30), &enter[1..], None)?;
    }
    Ok(())
}
#[tauri::command]
pub async fn open_utools(
    state: SharedState<'_>,
    query: Option<String>,
    submit: Option<bool>,
    plugin_name: Option<String>,
    label: Option<String>,
    payload: Option<String>,
) -> Result<(), String> {
    let shared = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let bridge = plugin_name
            .zip(label)
            .filter(|(p, l)| !p.trim().is_empty() && !l.trim().is_empty())
            .map(|(p, l)| (p, l, payload));
        activate_utools(&shared, query, submit.unwrap_or(false), bridge)
    })
    .await
    .map_err(|_| "唤起 uTools 失败")?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enter_input_pair() {
        let inputs = build_enter_inputs();
        assert_eq!(inputs.len(), 2);
        for (input, flags) in inputs.iter().zip([KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP]) {
            assert_eq!(input.r#type, INPUT_KEYBOARD);
            let key = unsafe { input.Anonymous.ki };
            assert_eq!((key.wVk, key.dwFlags), (VK_RETURN, flags));
            assert_ne!(key.wScan, 0);
        }
    }
    #[test]
    fn bridge_config() {
        let mut c = PaletteConfig::default();
        let mut id = 1;
        let mut update = |own: &str, b: Option<&str>| {
            bind(
                &mut c,
                &mut id,
                false,
                parse(own).unwrap(),
                b.map(String::from),
            )
        };
        assert_eq!(
            update("Alt+I", Some("ctrl+alt+shift+b"))
                .unwrap()
                .bridge_shortcut
                .as_deref(),
            Some("Ctrl+Alt+Shift+B")
        );
        assert!(update("Shift+Alt+Ctrl+B", None).is_err());
        assert!(update("Alt+I", Some("alt+i")).is_err());
        assert!(update("Alt+I", Some("B")).is_err());
        assert!(update("Alt+I", Some("")).unwrap().bridge_shortcut.is_none());
    }
    #[test]
    fn bridge_timing_and_cancellation() {
        let mut delays = vec![];
        input_query(BRIDGE, true, true, |delay, _, _| {
            delays.push(delay.as_millis());
            Ok(())
        })
        .unwrap();
        assert_eq!(delays, [180, 260, 30]);
        let shared = Shared::new();
        let id =
            shared
                .hub
                .lock()
                .unwrap()
                .enqueue_bridge_redirect("test".into(), "test".into(), None);
        assert_eq!(
            finish_bridge(&shared, &id, Ok(()), Duration::ZERO).unwrap_err(),
            BRIDGE_ERROR
        );
        assert!(shared
            .hub
            .lock()
            .unwrap()
            .take_next_bridge_redirect()
            .is_none());
    }
    #[test]
    fn query_submission_guards() {
        input_query("", true, false, |_, _, _| panic!("空搜索词不应发送按键")).unwrap();
        let mut delays = Vec::new();
        input_query("json", false, false, |delay, _, _| {
            delays.push(delay.as_millis());
            Ok(())
        })
        .unwrap();
        assert_eq!(delays, [180]);
        delays.clear();
        let error = input_query("json", true, false, |delay, _, message| {
            delays.push(delay.as_millis());
            if delays.len() == 2 {
                return Err(message.unwrap().into());
            }
            Ok(())
        })
        .unwrap_err();
        assert_eq!(delays, [180, 320]);
        assert_eq!(error, "uTools 已失去焦点，未触发执行");
    }
    #[test]
    fn enter_is_held_and_released_even_on_focus_change() {
        let mut steps = Vec::new();
        let result = input_query("测试", true, false, |delay, inputs, guard| {
            steps.push(delay.as_millis());
            if steps.len() > 1 {
                assert_eq!(inputs.len(), 1);
                let key = unsafe { inputs[0].Anonymous.ki };
                assert_eq!(key.wVk, VK_RETURN);
                if steps.len() == 2 {
                    assert!(guard.is_some());
                    assert_eq!(key.dwFlags, KEYBD_EVENT_FLAGS(0));
                } else {
                    assert!(guard.is_none());
                    assert_eq!(key.dwFlags, KEYEVENTF_KEYUP);
                }
            }
            Ok(())
        });
        assert_eq!(result, Ok(()));
        assert_eq!(steps, [180, 320, 30]);
    }
    #[test]
    fn settings_hotkey() {
        for name in ["Alt+Space", "Ctrl+Space", "Alt+K"] {
            let json = format!(r#"{{"other":{{"showHotKey":"Alt+X"}},"showHotKey":"{name}"}}"#);
            assert_eq!(settings_shortcut(json.as_bytes()).name, name);
        }
        for json in [
            "{}",
            "invalid",
            r#"{"showHotKey":42}"#,
            r#"{"showHotKey":"K"}"#,
        ] {
            assert_eq!(settings_shortcut(json.as_bytes()).name, "Alt+Space");
        }
    }
    #[test]
    fn hotkey_input_order() {
        let inputs = build_hotkey_inputs(&parse("Ctrl+Alt+K").unwrap());
        let k = VIRTUAL_KEY(75);
        assert_eq!(inputs.len(), 6);
        for (i, vk) in [VK_CONTROL, VK_MENU, k, k, VK_MENU, VK_CONTROL]
            .into_iter()
            .enumerate()
        {
            assert_eq!(inputs[i].r#type, INPUT_KEYBOARD);
            let key = unsafe { inputs[i].Anonymous.ki };
            assert_eq!(key.wVk, vk);
            assert_eq!(
                key.dwFlags,
                if i < 3 {
                    KEYBD_EVENT_FLAGS(0)
                } else {
                    KEYEVENTF_KEYUP
                }
            );
        }
    }
    #[test]
    fn unicode_input_pairs() {
        let inputs = build_unicode_inputs("中A😀");
        assert_eq!(inputs.len(), 8);
        for (pair, unit) in inputs.chunks_exact(2).zip([0x4e2d, 65, 0xd83d, 0xde00]) {
            for (input, flags) in pair
                .iter()
                .zip([KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP])
            {
                let key = unsafe { input.Anonymous.ki };
                assert_eq!(
                    (key.wVk, key.wScan, key.dwFlags),
                    (VIRTUAL_KEY(0), unit, flags)
                );
            }
        }
    }
    #[test]
    fn shortcuts() {
        for s in [
            "Alt+I",
            "Ctrl+Shift+Space",
            "Alt+Space",
            "Ctrl+Alt+K",
            "Ctrl+Shift+P",
            "Win+1",
            "Alt+/",
            "Ctrl+;",
        ] {
            assert_eq!(parse(s).unwrap().name, s)
        }
        assert_eq!(parse("alt+k").unwrap().name, "Alt+K");
        assert_eq!(
            parse(" shift + ctrl + space ").unwrap().name,
            "Ctrl+Shift+Space"
        );
    }
    #[test]
    fn invalid_shortcuts() {
        for s in [
            "I",
            "",
            "Alt",
            "Alt+",
            "Ctrl++A",
            "Alt+Alt+I",
            "Alt+@",
            "Ctrl+中文",
            "I+Alt",
            "Ctrl+AB",
        ] {
            assert!(parse(s).is_err())
        }
    }
    #[test]
    fn contexts() {
        assert_eq!(context(None).kind, "none");
        let t = context(Some(&"文字\n".repeat(50)));
        assert_eq!(t.kind, "text");
        assert_eq!(t.preview.chars().count(), 80);
        assert!(!t.preview.contains('\n'));
        assert!(t.url.is_none());
        let s = "https://oa.example.org/demand?id=1";
        let t = context(Some(s));
        assert_eq!(t.url.as_deref(), Some(s));
        assert_eq!(t.kind, "oa_url");
    }
}
