use crate::state::Shared;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, Manager, State};

// Pass only validated web URLs or the fixed uTools protocol, never command lines.
pub(crate) fn open_link(link: &str) -> bool {
    if link != "utools://" && web_url(link).is_none() {
        return false;
    }
    use windows::{
        core::{w, HSTRING},
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    };
    let url = HSTRING::from(link);
    unsafe {
        ShellExecuteW(HWND::default(), w!("open"), &url, None, None, SW_SHOWNORMAL).0 as isize > 32
    }
}

type SharedState<'a> = State<'a, Arc<Shared>>;
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardWatchConfig {
    enabled: bool,
    filter_sensitive: bool,
    ttl_ms: u32,
    disabled_kinds: Vec<String>,
}
impl Default for ClipboardWatchConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            filter_sensitive: true,
            ttl_ms: 5500,
            disabled_kinds: Vec::new(),
        }
    }
}
#[derive(Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ClipboardWatchConfigInput {
    filter_sensitive: bool,
    enabled: Option<bool>,
    ttl_ms: Option<u32>,
    disabled_kinds: Option<Vec<String>>,
}
impl Default for ClipboardWatchConfigInput {
    fn default() -> Self {
        Self {
            filter_sensitive: true,
            enabled: None,
            ttl_ms: None,
            disabled_kinds: None,
        }
    }
}
impl ClipboardWatchConfig {
    fn disabled(&self, kind: &str) -> bool {
        self.disabled_kinds.iter().any(|k| k == kind)
    }
}

fn normalize_kinds(ids: Vec<String>) -> Result<Vec<String>, String> {
    let mut kinds = Vec::new();
    for raw in ids {
        let id = raw.trim().to_ascii_lowercase();
        if !(1..=32).contains(&id.len())
            || !id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err("剪贴板分类 ID 仅允许 1 至 32 个英文字母、数字或下划线".into());
        }
        if !kinds.contains(&id) {
            if kinds.len() == 64 {
                return Err("最多可禁用 64 个剪贴板分类".into());
            }
            kinds.push(id);
        }
    }
    Ok(kinds)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    id: String,
    label: String,
    primary: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    score: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    utools_keyword: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    plugin_name: Option<String>,
    // Keep the workflow bound to the displayed action, even if the registry changes.
    #[serde(skip)]
    workflow: Option<(String, bool)>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardHint {
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    anchor: Option<[i32; 2]>,
    id: String,
    kind: &'static str,
    label: &'static str,
    preview: String,
    detail: Option<String>,
    ts: u64,
    ttl_ms: u32,
    actions: Vec<Action>,
}
#[path = "clipboard_intent.rs"]
mod intent;
#[path = "clipboard_shell.rs"]
mod shell;
struct Candidate {
    path: Option<intent::LocalPath>,
    raw_text: Option<String>,
    hint: ClipboardHint,
    url: Option<String>,
    char_count: usize,
}
impl Candidate {
    fn add(
        &mut self,
        id: &str,
        label: &str,
        kind: &'static str,
        score: i32,
        cmd: Option<&crate::utools_index::Command>,
    ) {
        self.hint.actions.push(Action {
            id: id.into(),
            label: label.into(),
            primary: false,
            score: Some(score),
            kind: Some(kind),
            utools_keyword: cmd.and_then(|v| v.keyword.clone()),
            plugin_name: cmd.map(|v| v.plugin.clone()),
            workflow: None,
        })
    }
    fn add_workflows(&mut self, text: &str, workflows: &[Value]) {
        let valid_url =
            self.hint.kind == "oa_url" && self.url.as_deref().is_some_and(is_strict_hub_demand_url);
        for flow in workflows {
            if flow["enabled"] != true
                || !flow["entryPoints"]
                    .as_array()
                    .is_some_and(|entries| entries.iter().any(|entry| entry == "island"))
            {
                continue;
            }
            let (Some(id), Some(title)) = (flow["id"].as_str(), flow["title"].as_str()) else {
                continue;
            };
            let demand = flow["contextMode"] == "demand";
            let matches = if demand {
                valid_url
            } else {
                flow["clipboardKeywords"].as_array().is_some_and(|keys| {
                    keys.iter()
                        .filter_map(Value::as_str)
                        .map(str::trim)
                        .any(|key| !key.is_empty() && text.contains(key))
                })
            };
            if !matches || id.trim().is_empty() || title.trim().is_empty() {
                continue;
            }
            let action = flow["clipboardAction"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(id);
            self.hint.actions.push(Action {
                id: format!("workflow:{action}"),
                label: title.to_owned(),
                primary: false,
                score: Some(if demand { 98 } else { 95 }),
                kind: Some("skill"),
                utools_keyword: None,
                plugin_name: None,
                workflow: Some((id.to_owned(), demand)),
            });
        }
    }
}
fn sensitive(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    if lower.contains("-----begin") && lower.contains("private key-----") {
        return true;
    }
    if [
        "password", "passwd", "token", "secret", "api_key", "apikey", "api-key", "密码",
    ]
    .iter()
    .any(|key| {
        lower.match_indices(key).any(|(i, k)| {
            lower[i + k.len()..]
                .trim_start_matches(['"', '\'', ' ', '\t'])
                .starts_with([':', '='])
        })
    }) {
        return true;
    }
    for (prefix, n) in [
        ("sk-", 16),
        ("ghp_", 20),
        ("gho_", 20),
        ("ghu_", 20),
        ("ghs_", 20),
        ("ghr_", 20),
        ("AIza", 20),
        ("bearer", 20),
    ] {
        let source = if prefix == "bearer" {
            lower.as_str()
        } else {
            s
        };
        for (i, _) in source.match_indices(prefix) {
            let tail = &source[i + prefix.len()..];
            if tail
                .trim_start()
                .bytes()
                .take(n)
                .take_while(|b| b.is_ascii_alphanumeric() || b"-_.".contains(b))
                .count()
                == n
            {
                return true;
            }
        }
    }
    for word in s.split(|c: char| !c.is_ascii_alphanumeric() && !"_-.".contains(c)) {
        let mut parts = word.split('.');
        while let Some(header) = parts.next() {
            if header.find("eyJ").is_some_and(|i| header.len() > i + 3)
                && parts.clone().take(2).filter(|p| !p.is_empty()).count() == 2
            {
                return true;
            }
        }
    }
    s.split(|c: char| !c.is_ascii_alphanumeric() && !"+/_=-".contains(c))
        .any(|w| {
            if w.len() <= 96 {
                return false;
            }
            let mut seen = [false; 128];
            for b in w.bytes() {
                seen[b as usize] = true
            }
            seen.into_iter().filter(|v| *v).count() >= 16
                || (w.bytes().any(|b| b.is_ascii_digit())
                    && w.bytes().any(|b| b.is_ascii_alphabetic()))
        })
}

pub(crate) fn web_url(s: &str) -> Option<tauri::Url> {
    let (scheme, rest) = s.split_once("://")?;
    if !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
        || rest.starts_with('/')
        || s.contains('\\')
        || s.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let u = tauri::Url::parse(s).ok()?;
    (u.has_host() && u.username().is_empty() && u.password().is_none()).then_some(u)
}
fn private_text(s: &str) -> bool {
    sensitive(s)
        || s.split_whitespace().any(|w| {
            tauri::Url::parse(w).is_ok_and(|u| {
                !u.username().is_empty()
                    || u.password().is_some()
                    || u.query_pairs().any(|(k, _)| {
                        let key = k.to_ascii_lowercase();
                        [
                            "token",
                            "password",
                            "secret",
                            "apikey",
                            "api_key",
                            "signature",
                            "authorization",
                        ]
                        .iter()
                        .any(|v| key.contains(v))
                            || key == "sign"
                    })
            })
        })
}
pub(crate) fn demand_url(s: &str) -> bool {
    if s.len() > 2048 {
        return false;
    }
    let Some(u) = web_url(s) else { return false };
    let host = u.host_str().unwrap().trim_end_matches('.');
    if host == "localhost"
        || host.ends_with(".localhost")
        || host.starts_with("127.")
        || host == "[::1]"
    {
        return false;
    }
    let path = u.path().to_ascii_lowercase();
    let target = format!("{host}{path}");
    if target.contains("demand")
        || path.contains("%e9%9c%80%e6%b1%82")
        || is_strict_hub_demand_url(s)
    {
        return true;
    }
    let split = |c: char| !c.is_ascii_alphanumeric();
    target.split(split).any(|t| t == "oa")
        && path.split(split).any(|t| {
            matches!(
                t,
                "req"
                    | "request"
                    | "xuqiu"
                    | "detail"
                    | "view"
                    | "reqdetail"
                    | "reqview"
                    | "requestdetail"
                    | "requestview"
                    | "xuqiudetail"
                    | "xuqiuview"
            )
        })
}
fn demand_text(s: &str) -> bool {
    if s.contains("需求名称") {
        return true;
    }
    let upper = s.to_ascii_uppercase();
    upper
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| {
            [("XQ", 6), ("DM", 5), ("TS", 5)]
                .iter()
                .any(|(prefix, min)| {
                    word.strip_prefix(prefix).is_some_and(|tail| {
                        tail.len() >= *min && tail.bytes().all(|b| b.is_ascii_digit())
                    })
                })
        })
}

fn url_candidates(text: &str) -> Vec<&str> {
    let lower = text.to_ascii_lowercase();
    let mut out = vec![];
    let mut pos = 0;
    while let Some(i) = lower[pos..].find("http") {
        let start = pos + i;
        let rest = &lower[start..];
        pos = start + 4;
        if !rest.starts_with("http://") && !rest.starts_with("https://") {
            continue;
        }
        let raw = text[start..]
            .split(|c: char| {
                c.is_whitespace() || c.is_control() || "<>\"‘’“”，。；）】》、（【《".contains(c)
            })
            .next()
            .unwrap_or_default();
        let clean = raw.trim_end_matches([')', ']', '}', '\'', ',', ';', '.', '!', '！']);
        out.push(clean);
        pos = start + raw.len();
    }
    out
}
fn extract_urls(text: &str) -> Vec<&str> {
    url_candidates(text)
        .into_iter()
        .filter(|u| web_url(u).is_some())
        .collect()
}
fn extract_demand_url(text: &str) -> Option<&str> {
    extract_urls(text).into_iter().find(|u| demand_url(u))
}
use crate::hub::demand_url as is_strict_hub_demand_url;
fn classify(raw: &str, c: &ClipboardWatchConfig) -> Option<Candidate> {
    classify_with(raw, c, &crate::utools_index::current().commands)
}
fn classify_with(
    raw: &str,
    c: &ClipboardWatchConfig,
    index: &[crate::utools_index::Command],
) -> Option<Candidate> {
    classify_with_registry(raw, c, index, &crate::integrations::configured_workflows())
}
fn classify_with_registry(
    raw: &str,
    c: &ClipboardWatchConfig,
    index: &[crate::utools_index::Command],
    workflows: &[Value],
) -> Option<Candidate> {
    let s = raw.trim();
    let char_count = s.chars().take(4001).count();
    if !(2..=4000).contains(&char_count) || (c.filter_sensitive && private_text(s)) {
        return None;
    }
    if c.filter_sensitive && url_candidates(s).into_iter().any(private_text) {
        return None;
    }
    let intent = intent::Intent::detect(raw);
    let url = intent.url().map(|v| v.0);
    let oa = intent.url().is_some_and(|v| v.1);
    let kind = if intent.command.is_some() {
        "command"
    } else if intent.path().is_some() {
        "local_path"
    } else if oa {
        "oa_url"
    } else if url == Some(s) {
        "web_url"
    } else {
        "text"
    };
    if c.disabled(kind) {
        return None;
    }
    let (label, preview, detail) = if let Some(link) = url.filter(|_| oa) {
        let first = s
            .lines()
            .next()?
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let summary = first.split(['?', '#']).next()?.trim();
        (
            "OA 需求页",
            if s == link {
                summary.chars().take(64).collect()
            } else {
                summary.chars().take(80).collect()
            },
            None,
        )
    } else {
        let label = if kind == "web_url" {
            "网页链接"
        } else if intent.demand() {
            "需求文本"
        } else {
            "已复制文本"
        };
        let visible = if web_url(s).is_some() {
            s.split(['?', '#']).next()?
        } else {
            s
        };
        let preview = visible
            .split(|ch: char| ch.is_control() || ch.is_whitespace())
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(80)
            .collect();
        if let Some(shell_name) = intent.command {
            let risk = if shell::is_dangerous_command(raw) {
                " · 含高危操作 · 仅打开终端"
            } else {
                ""
            };
            (
                "已复制命令",
                preview,
                Some(format!("{shell_name} · {char_count} 字符{risk}")),
            )
        } else if let Some(p) = intent.path() {
            let (label, detail) = p.description();
            (label, preview, detail)
        } else {
            (label, preview, Some(format!("{char_count} 个字符")))
        }
    };
    let mut item = Candidate {
        path: None,
        raw_text: None,
        hint: ClipboardHint {
            source: Some("clipboard"),
            anchor: None,
            id: String::new(),
            kind,
            label,
            preview,
            detail,
            ts: 0,
            ttl_ms: c.ttl_ms,
            actions: vec![],
        },
        url: url.map(str::to_owned),
        char_count,
    };
    if intent.command.is_none() {
        item.add_workflows(s, workflows);
    }
    intent.recall(&mut item, raw, index);
    Some(item)
}
use windows::Win32::{
    Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND},
    System::{DataExchange::*, Memory::*},
};
const UNICODE: u32 = 13;
fn sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}
struct Open;
impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}
// Only HGLOBAL-backed formats may be passed here. Never retain a borrowed pointer.
unsafe fn bytes<T>(fmt: u32, f: impl FnOnce(&[u8]) -> Option<T>) -> Option<T> {
    let h = HGLOBAL(GetClipboardData(fmt).ok()?.0);
    let size = GlobalSize(h);
    let ptr = GlobalLock(h);
    if ptr.is_null() {
        return None;
    }
    let result = f(std::slice::from_raw_parts(ptr.cast(), size));
    let _ = GlobalUnlock(h);
    result
}
struct Formats {
    exclude: u32,
    include: [u32; 2],
}
impl Formats {
    fn permits(&self, available: impl Fn(u32) -> bool, flag: impl Fn(u32) -> Option<u32>) -> bool {
        self.exclude != 0
            && !available(self.exclude)
            && self
                .include
                .iter()
                .all(|&fmt| fmt != 0 && (!available(fmt) || flag(fmt).is_some_and(|v| v != 0)))
    }
    fn new() -> Self {
        use windows::core::w;
        unsafe {
            Self {
                exclude: RegisterClipboardFormatW(w!(
                    "ExcludeClipboardContentFromMonitorProcessing"
                )),
                include: [
                    RegisterClipboardFormatW(w!("CanIncludeInHistory")),
                    RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")),
                ],
            }
        }
    }
    // Writers can still hold the clipboard when WM_CLIPBOARDUPDATE arrives.
    // Retry only an unsuccessful open, never rejected/private content.
    fn read_update(&self, seq: u32) -> Option<String> {
        for delay in [0, 10, 30, 60, 100] {
            std::thread::sleep(Duration::from_millis(delay));
            if seq != sequence() {
                break;
            }
            unsafe {
                if OpenClipboard(HWND::default()).is_ok() {
                    let _guard = Open;
                    return self.read_open();
                }
            }
        }
        None
    }
    fn read(&self) -> Option<String> {
        unsafe {
            OpenClipboard(HWND::default()).ok()?;
            let _guard = Open;
            self.read_open()
        }
    }
    unsafe fn read_open(&self) -> Option<String> {
        unsafe {
            let available = |fmt| IsClipboardFormatAvailable(fmt).is_ok();
            if !self.permits(available, |fmt| {
                bytes(fmt, |b| {
                    Some(u32::from_le_bytes(b.get(..4)?.try_into().ok()?))
                })
            }) {
                return None;
            }

            if !available(UNICODE) {
                return None;
            }
            bytes(UNICODE, |b| {
                let words = std::slice::from_raw_parts(b.as_ptr().cast::<u16>(), b.len() / 2);
                let n = words.iter().take(400001).position(|x| *x == 0)?;
                String::from_utf16(&words[..n]).ok()
            })
        }
    }
}
pub(crate) fn context_text(shared: &Shared) -> Option<String> {
    let filter = shared.clipboard.lock().unwrap().config.filter_sensitive;
    Formats::new()
        .read()
        .filter(|s| !s.trim().is_empty() && (!filter || !private_text(s)))
}
fn write(owner: HWND, text: &str) -> Result<(), String> {
    if text.contains('\0') {
        return Err("文本含有空字符".into());
    }
    let data: Vec<_> = text.encode_utf16().chain([0]).collect();
    unsafe {
        OpenClipboard(owner).map_err(|_| "剪贴板正忙")?;
        let _guard = Open;
        write_open(&data)
    }
}
unsafe fn write_open(data: &[u16]) -> Result<(), String> {
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2).map_err(|_| "无法分配剪贴板内存")?;
        let p = GlobalLock(h);
        if !p.is_null() {
            std::ptr::copy_nonoverlapping(data.as_ptr(), p.cast(), data.len());
            let _ = GlobalUnlock(h);
            if EmptyClipboard().is_ok() && SetClipboardData(UNICODE, HANDLE(h.0)).is_ok() {
                return Ok(());
            }
        }
        let _ = GlobalFree(h);
        Err("写入剪贴板失败".into())
    }
}

// A text-only backup cannot preserve HTML, images, file lists or private formats.
fn plain_format(fmt: u32) -> bool {
    matches!(fmt, 1 | 7 | UNICODE | 16)
}
pub(crate) fn selection_copy(
    shared: &Shared,
    owner: HWND,
    pids: [u32; 2],
    check: impl FnOnce() -> Option<()>,
    copy: impl FnOnce() -> bool,
) -> Option<String> {
    let formats = Formats::new();
    let filter = shared.clipboard.lock().unwrap().config.filter_sensitive;
    let (seq, backup) = unsafe {
        OpenClipboard(HWND::default()).ok()?;
        let _guard = Open;
        let mut fmt = 0;
        for _ in 0..CountClipboardFormats() {
            fmt = EnumClipboardFormats(fmt);
            if !plain_format(fmt) {
                return None;
            }
        }
        let text = formats.read_open()?;
        if text.is_empty() || text.len() > 65536 || (filter && private_text(&text)) {
            return None;
        }
        (
            sequence(),
            text.encode_utf16().chain([0]).collect::<Vec<_>>(),
        )
    };
    check()?;
    if sequence() != seq {
        return None;
    }
    shared
        .clipboard
        .lock()
        .unwrap()
        .suppress_for(Duration::from_millis(1200), Instant::now());
    if !copy() {
        return None;
    }
    std::thread::sleep(Duration::from_millis(90));
    for _ in 0..10 {
        unsafe {
            if sequence() == seq || OpenClipboard(owner).is_err() {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            let guard = Open;
            let mut pid = 0;
            windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
                GetClipboardOwner().ok()?,
                Some(&mut pid),
            );
            if !pids.contains(&pid) {
                return None;
            }
            let selected = formats.read_open();
            write_open(&backup).ok()?;
            drop(guard);
            shared.clipboard.lock().unwrap().seq = sequence();
            return selected;
        }
    }
    None
}
fn fingerprint(s: &str) -> u64 {
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}
#[derive(Default)]
pub struct ClipboardState {
    config: ClipboardWatchConfig,
    seq: u32,
    counter: u64,
    recent: VecDeque<(u64, Instant)>,
    suppress_until: Option<Instant>,
    own: Option<(u64, Instant)>,
    items: VecDeque<Candidate>,
}
impl ClipboardState {
    pub fn suppress_for(&mut self, duration: Duration, now: Instant) {
        let until = now + duration;
        self.suppress_until = Some(self.suppress_until.map_or(until, |cur| cur.max(until)));
    }
    fn is_suppressed(&self, now: Instant) -> bool {
        self.suppress_until.is_some_and(|until| now < until)
    }
    fn should_read(&mut self, seq: u32, now: Instant) -> bool {
        // Consume the sequence even when skipping the plugin's clipboard write.
        self.changed(seq) && !self.is_suppressed(now)
    }
    fn take_action(&mut self, hint_id: &str, action_id: &str, now: Instant) -> Option<Candidate> {
        let i = self.items.iter().position(|item| item.hint.id == hint_id)?;
        let action = self.items[i]
            .hint
            .actions
            .iter()
            .find(|a| a.id == action_id)?;
        let utools = action.kind == Some("utools");
        let item = self.items.remove(i)?;
        if utools {
            self.suppress_for(Duration::from_secs(4), now);
            if let Some(url) = &item.url {
                self.recent.push_back((fingerprint(url), now));
            }
        }
        Some(item)
    }
    fn duplicate_hint(&mut self, key: u64, item: &Candidate, now: Instant) -> bool {
        self.duplicate(key, now)
            || item.url.as_deref().is_some_and(|url| {
                let url_key = fingerprint(url);
                self.recent.iter().any(|(k, _)| *k == url_key)
            })
    }
    fn changed(&mut self, n: u32) -> bool {
        if !self.config.enabled || self.seq == n {
            return false;
        }
        self.seq = n;
        true
    }
    fn duplicate(&mut self, key: u64, now: Instant) -> bool {
        self.recent
            .retain(|(_, t)| now.duration_since(*t) < Duration::from_secs(30));
        self.recent.iter().any(|(k, _)| *k == key)
            || self
                .own
                .is_some_and(|(k, t)| k == key && now.duration_since(t) < Duration::from_secs(2))
    }
    fn insert(&mut self, mut item: Candidate) -> ClipboardHint {
        self.counter += 1;
        let h = &mut item.hint;
        h.ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        h.id = format!("cb_{}_{}", h.ts / 1000, self.counter);
        let hint = h.clone();
        if self.items.len() == 16 {
            self.items.pop_front();
        }
        self.items.push_back(item);
        hint
    }
}
pub fn start(app: AppHandle, shared: Arc<Shared>) {
    shared.clipboard.lock().unwrap().seq = sequence();
    std::thread::spawn(move || {
        let formats = Formats::new();
        let mut listener = crate::clipboard_events::Listener::new();
        // Reconcile once after registration so a copy during setup is not missed.
        let mut initial = true;
        loop {
            if initial {
                initial = false;
            } else if let Some(window) = &listener {
                // Sequence reconciliation also covers dropped notifications.
                if window.wait(5000).is_none() {
                    listener = None;
                }
            } else {
                std::thread::sleep(Duration::from_millis(300));
            }
            let (seq, config) = {
                let mut st = shared.clipboard.lock().unwrap();
                if !st.config.enabled || !st.should_read(sequence(), Instant::now()) {
                    continue;
                }
                (st.seq, st.config.clone())
            };
            let Some(text) = formats.read_update(seq) else {
                continue;
            };

            offer(&app, &shared, &text, &config, Some(seq), None);
        }
    });
}
pub fn offer_selection_text(app: &AppHandle, shared: &Arc<Shared>, raw: &str, anchor: [i32; 2]) {
    if !shared.selection.enabled() {
        return;
    }
    let config = shared.clipboard.lock().unwrap().config.clone();
    offer(app, shared, raw, &config, None, Some(anchor));
}
fn candidate(raw: &str, config: &ClipboardWatchConfig, selection: bool) -> Option<Candidate> {
    let mut item = classify(raw, config)?;
    if selection {
        item.hint.source = Some("selection")
    }
    Some(item)
}
fn offer(
    app: &AppHandle,
    shared: &Shared,
    text: &str,
    config: &ClipboardWatchConfig,
    seq: Option<u32>,
    anchor: Option<[i32; 2]>,
) {
    let Some(mut item) = candidate(text, config, anchor.is_some()) else {
        return;
    };
    item.hint.anchor = anchor;
    let key = fingerprint(text);
    let mut st = shared.clipboard.lock().unwrap();
    let now = Instant::now();
    if let Some(n) = seq {
        if !st.config.enabled || n != st.seq || n != sequence() || st.is_suppressed(now) {
            return;
        }
    } else if !shared.selection.enabled() {
        return;
    }
    if (st.config.filter_sensitive && !config.filter_sensitive)
        || st.config.disabled(item.hint.kind)
        || (anchor.is_none() && st.duplicate_hint(key, &item, now))
    {
        return;
    }
    // Explicit re-selection should reopen the toolbar. Still suppress a subsequent Ctrl+C echo.
    if !st.duplicate(key, now) {
        st.recent.push_back((key, now));
    }
    let hint = st.insert(item);
    drop(st);
    let _ = app.emit("clipboard:hint", hint);
}
#[tauri::command]
pub fn get_clipboard_watch_config(state: SharedState<'_>) -> ClipboardWatchConfig {
    state.clipboard.lock().unwrap().config.clone()
}
#[tauri::command]
pub fn set_clipboard_watch_config(
    state: SharedState<'_>,
    config: ClipboardWatchConfigInput,
) -> Result<ClipboardWatchConfig, String> {
    let mut st = state.clipboard.lock().unwrap();
    update_config(&mut st, config)
}

fn update_config(
    st: &mut ClipboardState,
    config: ClipboardWatchConfigInput,
) -> Result<ClipboardWatchConfig, String> {
    let mut c = st.config.clone();
    if let Some(ids) = config.disabled_kinds {
        c.disabled_kinds = normalize_kinds(ids)?;
        st.items.retain(|item| !c.disabled(item.hint.kind));
    }
    if let Some(ms) = config.ttl_ms {
        c.ttl_ms = ms.clamp(1, 30000);
    }
    if let Some(v) = config.enabled {
        if v && !c.enabled {
            st.seq = sequence()
        }
        if !v {
            st.items.clear()
        }
        c.enabled = v;
    }
    if config.filter_sensitive && !c.filter_sensitive {
        st.items.clear();
    }
    c.filter_sensitive = config.filter_sensitive;
    st.config = c.clone();
    Ok(c)
}
#[tauri::command]
pub fn dismiss_clipboard_hint(state: SharedState<'_>, hint_id: String) {
    state
        .clipboard
        .lock()
        .unwrap()
        .items
        .retain(|i| i.hint.id != hint_id)
}
#[tauri::command]
pub fn copy_text_quietly(
    app: AppHandle,
    state: SharedState<'_>,
    text: String,
) -> Result<(), String> {
    let hwnd = app
        .get_webview_window("main")
        .and_then(|w| w.hwnd().ok())
        .ok_or("主窗口不可用")?;
    let mut st = state.clipboard.lock().unwrap();
    write(HWND(hwnd.0), &text)?;
    st.seq = sequence();
    st.own = Some((fingerprint(&text), Instant::now()));
    Ok(())
}
#[tauri::command]
pub fn preview_clipboard_hint(
    app: AppHandle,
    state: SharedState<'_>,
    kind: Option<String>,
) -> Result<ClipboardHint, String> {
    let exe;
    let sample = match kind.as_deref().unwrap_or("oa_url") {
        "oa_url" => "需求名称：示例需求 需求地址：https://example.org/demand/123",
        "local_path" => {
            exe = std::env::current_exe().map_err(|_| "无法获取程序路径")?;
            exe.to_str().ok_or("路径无效")?
        }
        "web_url" => "https://example.com/",
        "command" => r#"pwsh -NoProfile -ExecutionPolicy Bypass -Command "Get-Date""#,
        "text" => "会议资料 https://example.org/doc/123",
        _ => return Err("不支持该预览类型".into()),
    };
    let mut config = get_clipboard_watch_config(state.clone());
    config.disabled_kinds.clear();
    let item = classify(sample, &config).ok_or("生成预览失败")?;
    let hint = state.clipboard.lock().unwrap().insert(item);
    app.emit("clipboard:hint", &hint)
        .map_err(|_| "发送预览失败")?;
    Ok(hint)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardActionResult {
    ok: bool,
    kind: &'static str,
    message: &'static str,
    workflow_id: Option<String>,
    workflow_context: Option<Value>,
    workflow_query: Option<String>,
    utools_keyword: Option<String>,
    palette_context: Option<Value>,
    auto_submit: Option<bool>,
    plugin_name: Option<String>,
    feature_label: Option<String>,
    utools_payload: Option<String>,
    copied_text: Option<String>,
}
impl ClipboardActionResult {
    fn new(kind: &'static str, message: &'static str) -> Self {
        Self {
            ok: !matches!(kind, "attention" | "noop"),
            kind,
            message,
            workflow_id: None,
            workflow_context: None,
            workflow_query: None,
            utools_keyword: None,
            palette_context: None,
            auto_submit: None,
            plugin_name: None,
            feature_label: None,
            utools_payload: None,
            copied_text: None,
        }
    }
}
#[tauri::command]
pub fn execute_clipboard_action(
    app: AppHandle,
    state: SharedState<'_>,
    hint_id: String,
    action_id: String,
) -> ClipboardActionResult {
    use ClipboardActionResult as Response;
    let item = state
        .clipboard
        .lock()
        .unwrap()
        .take_action(&hint_id, &action_id, Instant::now());
    let Some(item) = item else {
        return Response::new("noop", "提示已失效或动作不可用");
    };

    if action_id == "copy_parent_dir" {
        if let Some(parent) = item.path.as_ref().and_then(|p| p.parent()) {
            if copy_text_quietly(app, state, parent.into()).is_ok() {
                return Response::new("done", "已复制目录");
            }
        }
        return Response::new("attention", "复制目录失败");
    }
    dispatch(item, &action_id)
}
fn dispatch(item: Candidate, action: &str) -> ClipboardActionResult {
    dispatch_with(item, action, &crate::utools_index::current())
}
fn dispatch_with(
    item: Candidate,
    action: &str,
    index: &crate::utools_index::Index,
) -> ClipboardActionResult {
    use ClipboardActionResult as Response;
    let Some(selected) = item.hint.actions.iter().find(|a| a.id == action) else {
        return Response::new("noop", "动作不可用");
    };
    if selected.kind == Some("shell") {
        return shell::execute(action, item.raw_text.as_deref().unwrap_or_default());
    }
    if selected.kind == Some("native") {
        return if item.path.as_ref().is_some_and(|p| p.explore(action)) {
            Response::new("done", "已打开资源管理器")
        } else {
            Response::new("attention", "无法定位文件或打开目录")
        };
    }
    if selected.kind == Some("utools") {
        let mut r = Response::new("utools", "正在唤起 uTools");
        r.utools_keyword = selected.utools_keyword.clone();
        if let Some(plugin) = &selected.plugin_name {
            r.plugin_name = Some(plugin.clone());
            r.feature_label = Some(selected.label.clone());
            r.utools_payload = item.raw_text;
        }
        r.auto_submit = Some(index.unique(r.utools_keyword.as_deref()));
        return r;
    }
    if let Some((workflow, demand)) = &selected.workflow {
        let mut r = Response::new("workflow", "请确认工作流");
        r.workflow_id = Some(workflow.clone());
        if *demand {
            let Some(url) = item
                .url
                .as_deref()
                .filter(|url| is_strict_hub_demand_url(url))
            else {
                return Response::new("noop", "链接不可用");
            };
            r.workflow_context =
                Some(json!({"workflow":workflow,"mode":"create","demand":{"url":url}}));
        }
        return r;
    }
    match (action, item.url) {
        ("open_url", Some(url)) => {
            if open_link(&url) {
                Response::new("done", "已打开链接")
            } else {
                Response::new("attention", "无法打开链接")
            }
        }
        ("open_palette", url) => {
            let mut r = Response::new("palette", "打开命令框");
            r.palette_context = Some(
                json!({"kind":item.hint.kind,"label":item.hint.label,"preview":item.hint.preview,"url":url,"charCount":item.char_count}),
            );
            r
        }
        _ => Response::new("noop", "动作不可用"),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn privacy_flags_fail_closed() {
        let f = Formats {
            exclude: 1,
            include: [2, 3],
        };
        assert!(f.permits(|_| false, |_| panic!()));
        assert!(!f.permits(|n| n == 1, |_| panic!()));
        for id in [2, 3] {
            assert!(!f.permits(|n| n == id, |_| Some(0)));
            assert!(!f.permits(|n| n == id, |_| None));
            assert!(f.permits(|n| n == id, |_| Some(1)));
        }
    }
    #[test]
    fn suppressed_sequences_are_consumed() {
        let mut st = ClipboardState::default();
        let now = Instant::now();
        st.suppress_for(Duration::from_secs(4), now);
        st.suppress_for(Duration::from_secs(1), now);
        assert!(st.is_suppressed(now + Duration::from_secs(3)));
        assert!(!st.should_read(42, now));
        assert_eq!(st.seq, 42);
        let end = now + Duration::from_secs(4);
        assert!(!st.is_suppressed(end));
        assert!(!st.should_read(42, end));
        assert!(st.should_read(43, end));
    }
    #[test]
    fn utools_rewrites_share_url_cooldown() {
        let mut st = ClipboardState::default();
        let now = Instant::now();
        let url = "https://oa.example.org/demand/123";
        let original = format!("需求名称：测试 需求地址：{url}");
        let item = classify_with(&original, &st.config, &crate::utools_index::fixture()).unwrap();
        let hint = st.insert(item);
        assert!(st.take_action(&hint.id, "invalid", now).is_none());
        assert!(!st.is_suppressed(now));
        st.take_action(&hint.id, "utools_cmd:0", now).unwrap();
        assert!(st.is_suppressed(now));
        let end = now + Duration::from_secs(4);
        assert!(st.should_read(1, end));
        assert!(st.duplicate(fingerprint(url), end));
        for s in ["新文本", "https://oa.example.org/demand/456"] {
            let item = classify(s, &st.config).unwrap();
            assert!(!st.duplicate_hint(fingerprint(s), &item, end));
        }
        let rewritten = format!("[测试]({url})");
        let item = classify(&rewritten, &st.config).unwrap();
        assert!(st.duplicate_hint(
            fingerprint(&rewritten),
            &item,
            now + Duration::from_secs(29)
        ));
        assert!(!st.duplicate_hint(
            fingerprint(&rewritten),
            &item,
            now + Duration::from_secs(30)
        ));
    }
    #[test]
    fn selection_sources() {
        let mut config = ClipboardWatchConfig {
            enabled: false,
            ttl_ms: 7000,
            ..Default::default()
        };
        let text = "示例记录";
        let hint = candidate(text, &config, true).unwrap().hint;
        assert_eq!(hint.source, Some("selection"));
        assert_eq!(hint.ttl_ms, 7000);
        assert!(hint.actions.iter().all(|a| a.kind != Some("skill")));
        assert_eq!(
            classify(text, &config).unwrap().hint.source,
            Some("clipboard")
        );
        assert!(candidate("password=secret", &config, true).is_none());
        config.disabled_kinds.push("text".into());
        assert!(candidate(text, &config, true).is_none());
        for fmt in [2, 8, 15, 0xc000] {
            assert!(!plain_format(fmt))
        }
    }
    #[test]
    fn sequence_gate() {
        let mut st = ClipboardState {
            seq: 42,
            ..Default::default()
        };
        assert!(!st.changed(42));
        assert!(st.changed(43));
        assert!(!st.changed(43));
        st.config.enabled = false;
        assert!(!st.changed(44));
    }
    #[test]
    fn cooldown_and_quiet_write() {
        let mut st = ClipboardState::default();
        let now = Instant::now();
        st.recent.push_back((1, now));
        st.own = Some((2, now));
        assert!(st.duplicate(2, now));
        assert!(!st.duplicate(3, now));
        assert!(!st.duplicate(2, now + Duration::from_secs(2)));
        assert!(st.duplicate(1, now + Duration::from_secs(29)));
        assert!(!st.duplicate(1, now + Duration::from_secs(30)));
    }

    #[test]
    fn mixed_oa() {
        let g = "11111111-2222-3333-4444-555555555555";
        for path in ["detail", "splitdetail"] {
            let link=format!("https://example.org/requests/{path}?rowguid={g}&processversioninstanceguid={g}&workitemguid={g}");
            for end in ["。", "）", "】", ")]}>\"'"] {
                let text = format!("需求名称： 示例\nhttps://example.com 需求链接：{link}{end}");
                assert_eq!(extract_demand_url(&text), Some(link.as_str()));
                let registry = [json!({"id":"review","title":"查看详情","enabled":true,
                    "entryPoints":["island"],"contextMode":"demand"})];
                let item = classify_with_registry(
                    &text,
                    &Default::default(),
                    &crate::utools_index::fixture(),
                    &registry,
                )
                .unwrap();
                assert_eq!(item.url.as_deref(), Some(link.as_str()));
                assert_eq!(item.hint.kind, "oa_url");
                assert_eq!(item.hint.preview, "需求名称： 示例");
                assert_eq!(
                    item.hint
                        .actions
                        .iter()
                        .map(|a| a.kind.unwrap())
                        .collect::<Vec<_>>(),
                    ["skill", "link", "utools", "utools", "utools", "palette", "utools"]
                );
                let result = dispatch(item, "workflow:review");
                assert_eq!(result.workflow_id.as_deref(), Some("review"));
                assert_eq!(result.workflow_context.unwrap()["demand"]["url"], link);
            }
        }
    }
    #[test]
    fn configurable_filter() {
        let input: ClipboardWatchConfigInput = serde_json::from_str("{}").unwrap();
        assert!(input.filter_sensitive);
        for param in [
            "frameUrlSecretParam=x".to_string(),
            format!("data={}", "Ab12Cd34".repeat(30)),
        ] {
            let link = format!("https://oa.example.org/demand?{param}");
            let mut c = ClipboardWatchConfig::default();
            assert!(classify(&link, &c).is_none());
            c.filter_sensitive = false;
            assert_eq!(classify(&link, &c).unwrap().hint.kind, "oa_url");
        }
    }
    #[test]
    fn ordinary_oa_and_sensitive() {
        let item = classify("https://oa.example.org/demand?x=1", &Default::default()).unwrap();
        assert_eq!(item.hint.actions[0].id, "open_url");
        assert!(!item.hint.preview.contains('?'));
        assert_eq!(dispatch(item, "workflow:review").kind, "noop");
        for key in [
            "token", "password", "secret", "api_key", "apikey", "sign", "%74oken",
        ] {
            let s = format!("需求链接：https://example.org/demand?{key}=x。");
            assert!(url_candidates(&s).into_iter().any(private_text));
            assert!(classify(&s, &Default::default()).is_none());
        }
    }
    #[test]
    fn disabled_or_incompatible_workflows_never_receive_clipboard_text() {
        let mut flow = json!({"id":"review","title":"示例","enabled":true,
            "entryPoints":["island"],"clipboardKeywords":["示例"]});
        let sample = "示例文本";
        let classify = |flow: &Value| {
            classify_with_registry(sample, &Default::default(), &[], std::slice::from_ref(flow))
                .unwrap()
        };
        assert_eq!(
            dispatch(classify(&flow), "workflow:review")
                .workflow_id
                .as_deref(),
            Some("review")
        );
        for (key, value) in [
            ("enabled", json!(false)),
            ("entryPoints", json!(["quicker"])),
            ("clipboardKeywords", json!([" "])),
            ("contextMode", json!("demand")),
        ] {
            let old = flow[key].take();
            flow[key] = value;
            assert_eq!(dispatch(classify(&flow), "workflow:review").kind, "noop");
            flow[key] = old;
        }
    }
    #[test]
    fn ranked_actions() {
        let index = crate::utools_index::fixture();
        for (action, workflow, keys) in [
            ("save", "archive", ["保存示例", "整理示例"]),
            ("open_url", "review", ["查看示例", "审核示例"]),
        ] {
            let action_id = format!("workflow:{action}");
            let id = action_id.as_str();
            let registry = [json!({"id":workflow,"title":"示例归档","enabled":true,
                "entryPoints":["island"],"clipboardAction":action, "clipboardKeywords": keys})];
            for key in keys {
                let sample = format!("{key} 问题链接：https://example.org/test");
                let item = classify_with_registry(&sample, &Default::default(), &index, &registry)
                    .unwrap();
                assert_eq!(
                    item.hint
                        .actions
                        .iter()
                        .map(|a| a.id.as_str())
                        .collect::<Vec<_>>(),
                    [
                        id,
                        "open_url",
                        "utools_cmd:0",
                        "utools_cmd:2",
                        "utools_cmd:3",
                        "open_palette",
                        "utools_cmd:1"
                    ]
                );
                assert_eq!(item.hint.actions[3].label, "文本悬浮中转");
                assert_eq!(dispatch(item, id).workflow_id.as_deref(), Some(workflow));
            }
        }
        let item = classify_with("https://example.org/test", &Default::default(), &index).unwrap();
        let r = dispatch(item, "utools_cmd:0");
        assert_eq!(r.kind, "utools");
        assert_eq!(json!(r)["utoolsKeyword"], "飞书邮件超链接");
    }
    #[test]
    fn text_hints() {
        let c = ClipboardWatchConfig::default();
        let h = classify_with(" 你好\n\t 世界 ", &c, &[]).unwrap().hint;
        assert_eq!(
            (h.kind, h.label, h.preview.as_str(), h.detail.as_deref()),
            ("text", "已复制文本", "你好 世界", Some("7 个字符"))
        );
        assert_eq!(
            h.actions
                .iter()
                .map(|a| (a.id.as_str(), a.primary))
                .collect::<Vec<_>>(),
            [("open_utools", true), ("open_palette", false)]
        );
        for text in ["需求名称：示例接口联调", "查XQ123456", "dm12345", "TS12345"] {
            assert_eq!(classify(text, &c).unwrap().hint.label, "需求文本");
        }
        assert_eq!(
            classify(&"😀".repeat(4000), &c)
                .unwrap()
                .hint
                .preview
                .chars()
                .count(),
            80
        );
        let disabled = ClipboardWatchConfig {
            disabled_kinds: vec!["text".into()],
            ..c
        };
        assert!(classify("hello", &disabled).is_none());
        assert!(classify("https://example.net/demand", &disabled).is_some());
    }
    #[test]
    fn ignored_text() {
        for s in [
            "",
            "  字 ",
            "https://user:pass@example.org/demand",
            "https://example.net/demand?token=x",
            "https://example.net/demand?%74oken=x",
            "sk-1234567890123456",
            "password: test",
            &"字".repeat(4001),
        ] {
            assert!(classify(s, &Default::default()).is_none())
        }
    }
    #[test]
    fn ttl_config() {
        let mut st = ClipboardState::default();
        assert_eq!(json!(st.config)["ttlMs"], 5500);
        for (raw, expected) in [(0, 1), (500, 500), (7000, 7000), (40000, 30000)] {
            let input = serde_json::from_value(json!({"ttlMs":raw})).unwrap();
            let c = update_config(&mut st, input).unwrap();
            for sample in ["你好", "https://example.net/demand"] {
                assert_eq!(classify(sample, &c).unwrap().hint.ttl_ms, expected)
            }
        }
    }
    #[test]
    fn concrete_bridge_payload() {
        let raw = "需求名称：示例\n需求地址：https://oa.example.org/demand/1";
        let item =
            classify_with(raw, &Default::default(), &crate::utools_index::fixture()).unwrap();
        assert!(json!(item.hint).get("utoolsPayload").is_none());
        let result = json!(dispatch(item, "utools_cmd:0"));
        assert_eq!(result["pluginName"], "feishu-mail-link");
        assert_eq!(result["featureLabel"], "转为飞书邮件超链接");
        assert_eq!(result["utoolsPayload"], raw);
        let item = classify_with(raw, &Default::default(), &[]).unwrap();
        assert!(dispatch(item, "open_utools").utools_payload.is_none());
    }
    #[test]
    fn frontend_actions() {
        let c = ClipboardWatchConfig::default();
        for s in ["你好", "https://example.net/demand"] {
            let r = dispatch(classify_with(s, &c, &[]).unwrap(), "open_utools");
            assert!(r.ok);
            assert_eq!(r.kind, "utools");
            assert_eq!(r.auto_submit, Some(false));
        }
        let r = dispatch(classify("你好\n😀", &c).unwrap(), "open_palette");
        assert!(r.ok);
        assert_eq!(r.kind, "palette");
        assert_eq!(
            json!(r)["paletteContext"],
            json!({"kind":"text","label":"已复制文本","preview":"你好 😀","url":null,"charCount":4})
        );
    }
    #[test]
    fn submit_only_for_one_feature() {
        let mut index = crate::utools_index::Index::default();
        let run = |index: &crate::utools_index::Index| {
            let item =
                classify_with("[1]", &Default::default(), &crate::utools_index::fixture()).unwrap();
            dispatch_with(item, "utools_cmd:0", index)
        };
        assert_eq!(run(&index).auto_submit, Some(false));
        index.add_fixture(json!({"pluginName":"A","features":[{"code":"a","cmds":["JSON","json tool",{"type":"regex","label":"Json 格式化"}]}]}));
        assert_eq!(json!(run(&index))["autoSubmit"], true);
        index.add_fixture(
            json!({"pluginName":"B","features":[{"code":"a","cmds":["other Json editor"]}]}),
        );
        assert_eq!(run(&index).auto_submit, Some(false));
        let mut labels = crate::utools_index::Index::default();
        labels.add_fixture(json!({"pluginName":"C","features":[{"code":"b","cmds":[{"type":"files","label":"Open JSON"}]}]}));
        assert_eq!(run(&labels).auto_submit, Some(true));
        assert!(!labels.unique(Some(" ")));
    }
    #[test]
    fn config_compat() {
        let mut st = ClipboardState::default();
        let raw = "https://example.net/demand";
        st.insert(classify(raw, &st.config).unwrap());
        let c = update_config(
            &mut st,
            serde_json::from_value(
                json!({"disabledKinds":[" OA_URL ","future_1","oa_url"],"quickerOcrActionId":123}),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(c.disabled_kinds, ["oa_url", "future_1"]);
        assert!(st.items.is_empty());
        assert!(classify(raw, &c).is_none());
        for id in ["", "a b", "a;", &"x".repeat(33)] {
            assert!(normalize_kinds(vec![id.into()]).is_err())
        }
        assert!(normalize_kinds((0..65).map(|n| n.to_string()).collect()).is_err())
    }
}
