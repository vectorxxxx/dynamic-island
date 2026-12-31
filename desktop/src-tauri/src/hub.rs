use serde_json::{json, Value};
use std::{
    io::Read,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
};
use tiny_http::{Header, Request, Response};

const MAX_BODY_BYTES: usize = 512 * 1024;
type Reply = Result<Value, (u16, &'static str)>;
const INVALID: (u16, &str) = (400, "参数无效");
const UNKNOWN: (u16, &str) = (404, "接口不存在");

#[derive(serde::Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct BridgeRedirect {
    id: String,
    plugin_name: String,
    label: String,
    payload: Option<String>,
    #[serde(skip)]
    expires_at: std::time::Instant,
}

pub struct HubState {
    bridge: Option<BridgeRedirect>,
    bridge_last_consumed_id: Option<String>,
    pub(crate) workflows: Vec<Value>,
    tasks: Vec<Value>,
    badges: Value,
}

fn valid(v: &Value) -> bool {
    v.as_str()
        .is_some_and(|s| !s.trim().is_empty() && !s.contains('\0'))
}

// The Hub accepts date-only and minute precision. Agent logs additionally
// require UTC, seconds and a non-negative epoch. Keep both wire dialects.
fn digits(s: &str) -> Option<u8> {
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn parse_date(s: &str) -> Option<time::Date> {
    if !s.is_ascii()
        || s.len() != 10
        || &s[4..5] != "-"
        || &s[7..8] != "-"
        || !s[..4].bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    time::Date::from_calendar_date(
        s[..4].parse().ok()?,
        time::Month::try_from(digits(&s[5..7])?).ok()?,
        digits(&s[8..])?,
    )
    .ok()
}

fn date_ok(s: &str) -> bool {
    parse_date(s).is_some()
}

fn parse_clock(clock: &str) -> Option<time::Time> {
    let (hms, fraction) = clock.split_once('.').unwrap_or((clock, ""));
    if !hms.is_ascii() || !matches!(hms.len(), 5 | 8) || hms.as_bytes()[2] != b':' {
        return None;
    }
    if hms.len() == 8 && hms.as_bytes()[5] != b':' {
        return None;
    }
    if hms.len() != clock.len()
        && (hms.len() != 8 || fraction.is_empty() || !fraction.bytes().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    // Truncate, never round sub-millisecond precision into the next second.
    let millis = fraction
        .bytes()
        .chain(std::iter::repeat(b'0'))
        .take(3)
        .fold(0u16, |v, b| v * 10 + u16::from(b - b'0'));
    time::Time::from_hms_milli(
        digits(&hms[..2])?,
        digits(&hms[3..5])?,
        if hms.len() == 8 {
            digits(&hms[6..])?
        } else {
            0
        },
        millis,
    )
    .ok()
}

fn parse_datetime(s: &str) -> Option<time::PrimitiveDateTime> {
    if !s.is_ascii() || !matches!(s.as_bytes().get(10), Some(b'T' | b't' | b' ')) {
        return None;
    }
    Some(parse_date(&s[..10])?.with_time(parse_clock(&s[11..])?))
}

pub(crate) fn time_ok(s: &str) -> bool {
    if s.len() == 10 {
        return date_ok(s);
    }
    let Some(clock) = s.get(11..) else {
        return false;
    };
    let local = if let Some(i) = clock.find(['+', '-']) {
        let zone = &clock[i + 1..];
        if zone.len() != 5 || parse_clock(zone).is_none() {
            return false;
        }
        &s[..11 + i]
    } else {
        s.strip_suffix(['Z', 'z']).unwrap_or(s)
    };
    parse_datetime(local).is_some()
}

pub(crate) fn log_timestamp_ms(s: &str) -> Option<u64> {
    let utc = s.strip_suffix('Z').or_else(|| s.strip_suffix("+00:00"))?;
    if utc.len() < 19 {
        return None;
    }
    let dt = parse_datetime(utc)?.assume_utc();
    u64::try_from(dt.unix_timestamp_nanos().div_euclid(1_000_000)).ok()
}

pub(crate) fn timestamp(ms: u64) -> String {
    let dt = time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
        .unwrap_or_else(|_| time::PrimitiveDateTime::MAX.assume_utc());
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        dt.year(),
        dt.month() as u8,
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second(),
        dt.millisecond()
    )
}

pub(crate) fn demand_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let Some((path, query)) = lower.split_once("?rowguid=") else {
        return false;
    };
    if !crate::workflow_registry::approved_demand_path(path) {
        return false;
    }
    let mut fields = query.split('&');
    let guid = |s: &str| {
        s.len() == 36
            && s.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    b == b'-'
                } else {
                    b.is_ascii_hexdigit()
                }
            })
    };
    if !guid(fields.next().unwrap_or_default()) {
        return false;
    }
    let mut optional = fields.peekable();
    for key in ["processversioninstanceguid=", "workitemguid="] {
        if let Some(value) = optional.peek().and_then(|s| s.strip_prefix(key)) {
            if !guid(value) {
                return false;
            }
            optional.next();
        }
    }
    optional.next().is_none()
}

impl HubState {
    // The palette serializes all uTools calls, so only one redirect can be pending.
    pub(crate) fn enqueue_bridge_redirect(&mut self, plugin_name: String, label: String, payload: Option<String>) -> String {
        let id = self.id();
        self.bridge = Some(BridgeRedirect {
            id: id.clone(), plugin_name, label, payload,
            expires_at: std::time::Instant::now() + std::time::Duration::from_secs(8),
        });
        id
    }

    pub(crate) fn take_next_bridge_redirect(&mut self) -> Option<BridgeRedirect> {
        let item = self.bridge.take().filter(|item| item.expires_at > std::time::Instant::now())?;
        self.bridge_last_consumed_id = Some(item.id.clone());
        Some(item)
    }

    pub(crate) fn was_bridge_redirect_consumed(&self, id: &str) -> bool {
        self.bridge_last_consumed_id.as_deref() == Some(id)
    }

    pub(crate) fn cancel_bridge_redirect(&mut self, id: &str) {
        if self.bridge.as_ref().is_some_and(|item| item.id == id) {
            self.bridge = None;
        }
    }

    pub fn new() -> Self {
        Self {
            workflows: Vec::new(),
            bridge: None,
            bridge_last_consumed_id: None,
            tasks: vec![],
            badges: json!({}),
        }
    }
    pub fn workflows(&self, q: &str) -> Value {
        let q = q.trim().to_lowercase();
        let matches = self
            .workflows
            .iter()
            .filter(|w| {
                w["enabled"] == true && ["id", "title", "skill", "group"]
                    .iter()
                    .map(|k| &w[*k])
                    .chain(w["aliases"].as_array().into_iter().flatten())
                    .any(|v| v.as_str().is_some_and(|s| s.to_lowercase().contains(&q)))
            })
            .cloned()
            .map(|mut w| {
                let obj = w.as_object_mut().unwrap();
                obj.remove("localPath");
                obj.remove("rawDisplayName");
                obj.remove("clipboardAction");
                obj.remove("clipboardKeywords");
                w
            })
            .collect::<Vec<_>>();
        json!({"workflows":matches})
    }
    pub fn status(&self) -> Value {
        let pending = self
            .tasks
            .iter()
            .filter(|t| t["state"] == "need_confirm")
            .collect::<Vec<_>>();
        json!({"tasks":self.tasks,"pending":pending,"badges":self.badges})
    }
    fn id(&self) -> String {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let id = format!(
                "{}-{}-{}",
                crate::state::now_ms(),
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            if !self.tasks.iter().any(|t| t["runId"] == id) {
                return id;
            }
        }
    }
    fn flow(&self, id: &Value) -> Result<&Value, (u16, &'static str)> {
        if !valid(id) {
            return Err(INVALID);
        }
        self.workflows
            .iter()
            .find(|w| w["id"] == *id && w["enabled"] == true)
            .ok_or((404, "未知工作流"))
    }
    fn launch(&self, b: &Value) -> Reply {
        let w = self.flow(&b["workflowId"])?;
        if !w["entryPoints"].as_array().unwrap().contains(&b["source"]) {
            return Err((400, "入口无效"));
        }
        let c = &b["context"];
        if b.get("date")
            .is_some_and(|d| !d.as_str().is_some_and(date_ok))
            || b.get("prompt")
                .is_some_and(|p| !valid(p) || p.as_str().unwrap().chars().count() > 4000)
            || b.get("dryRun").is_some_and(|d| !d.is_boolean())
            || !(c.is_null() || c.is_object())
        {
            return Err(INVALID);
        }
        if w["contextMode"] == "demand"
            && (c["workflow"] != w["id"]
                || !matches!(c["mode"].as_str(), Some("create" | "feedback"))
                || !c["demand"]["url"].as_str().is_some_and(demand_url))
        {
            return Err((400, "缺少有效的 OA 需求上下文"));
        }
        Ok(
            json!({"runId":self.id(),"workflowId":w["id"],"source":b["source"],"title":w["title"],"state":"queued","dryRun":true,"timestamp":timestamp(crate::state::now_ms())}),
        )
    }
    pub fn dismiss_hub_task(&mut self, id: &str) -> Result<Value, String> {
        let i = self
            .tasks
            .iter()
            .position(|t| t["runId"] == id)
            .ok_or("未知任务")?;
        if matches!(
            self.tasks[i]["state"].as_str(),
            Some("running" | "need_confirm")
        ) {
            return Err("任务正在运行或等待确认".into());
        }
        Ok(self.tasks.remove(i))
    }
    pub fn clear_dry_run_tasks(&mut self) -> Value {
        let n = self.tasks.len();
        self.tasks.retain(|t| t["dryRun"] != true);
        json!({"removed":n-self.tasks.len()})
    }
    pub(crate) fn has_terminal(&self, id: &str) -> bool {
        self.tasks.iter().any(|task| task["runId"] == id
            && task["dryRun"] == false && task["canReturnTerminal"] == true)
    }

    pub fn terminal_closed(&mut self, id: &str, pid: u32) -> bool {
        let Some(t) = self
            .tasks
            .iter_mut()
            .find(|t| t["runId"] == id && t["pid"] == pid)
        else {
            return false;
        };
        let was_linked = t.as_object_mut().unwrap().remove("canReturnTerminal").is_some();
        if t["state"] != "running" {
            return was_linked;
        }
        t["state"] = json!("error");
        t["error"] = json!("终端已关闭，未收到 Codex 执行结果");
        t["detail"] = t["error"].clone();
        t["timestamp"] = json!(timestamp(crate::state::now_ms()));
        true
    }
    fn event(&mut self, b: &Value, prev: Option<usize>) -> Reply {
        let inherited = prev.and_then(|i| self.tasks[i].get("workflowId"));
        if let Some(id) = b.get("workflowId").or(inherited) {
            let continuing = inherited == Some(id)
                && prev.is_some_and(|i| self.tasks[i]["source"] == b["source"]);
            if !continuing && (id != "oa-unread-today" || b["source"] != "oa-ext") {
                self.flow(id)?;
            }
        }
        if !valid(&b["source"])
            || !valid(&b["title"])
            || !matches!(
                b["state"].as_str(),
                Some("queued" | "running" | "need_confirm" | "done" | "error" | "badge")
            )
            || b.get("runId").is_some_and(|v| !valid(v))
            || b.get("timestamp")
                .is_some_and(|v| !v.as_str().is_some_and(time_ok))
            || b.get("detail").is_some_and(|v| !v.is_string())
            || b.get("error").is_some_and(|v| !v.is_string())
            || b.get("exitCode").is_some_and(|v| !v.is_i64())
            || b.get("pid")
                .is_some_and(|v| !matches!(v.as_u64(), Some(1..=4294967295)))
            || ["startedAt", "lastHeartbeat"]
                .iter()
                .any(|k| b.get(*k).is_some_and(|v| !v.as_str().is_some_and(time_ok)))
            || b.get("payload").is_some_and(|v| !v.is_object())
        {
            return Err(INVALID);
        }
        if b["state"] == "badge" {
            if !b["payload"].is_object() {
                return Err(INVALID);
            }
            self.badges = b["payload"].clone();
            return Ok(json!({"ok":true}));
        }
        let mut task = prev
            .map(|i| self.tasks[i].clone())
            .unwrap_or_else(|| json!({}));
        if let Some(id) = b.get("workflowId") {
            if !task["workflowId"].is_null() && task["workflowId"] != *id {
                return Err((409, "工作流冲突"));
            }
            task["workflowId"] = id.clone();
        }
        task["runId"] = b.get("runId").cloned().unwrap_or_else(|| json!(self.id()));
        task["timestamp"] = b
            .get("timestamp")
            .cloned()
            .unwrap_or_else(|| json!(timestamp(crate::state::now_ms())));
        for k in ["pid", "startedAt", "lastHeartbeat"] {
            // An event may report a status, but cannot reassign a launched terminal.
            if k == "pid" && task["dryRun"] == false && task.get(k).is_some() {
                continue;
            }
            if let Some(v) = b.get(k) {
                task[k] = v.clone();
            }
        }
        for k in [
            "error", "exitCode", "source", "title", "state", "detail", "payload",
        ] {
            task.as_object_mut().unwrap().remove(k);
            if let Some(v) = b.get(k) {
                task[k] = v.clone()
            }
        }
        Ok(task)
    }
    fn confirm(&self, b: &Value, prev: Option<usize>) -> Reply {
        if !valid(&b["runId"])
            || !matches!(b["decision"].as_str(), Some("approve" | "reject"))
            || b.get("note").is_some_and(|v| !v.is_string())
        {
            return Err(INVALID);
        }
        let mut task = self.tasks[prev.ok_or((404, "未知任务"))?].clone();
        if task["state"] != "need_confirm" {
            return Err((409, "任务未等待确认"));
        }
        task["decision"] = b["decision"].clone();
        task["state"] = json!(if b["decision"] == "approve" {
            "running"
        } else {
            "error"
        });
        task["timestamp"] = json!(timestamp(crate::state::now_ms()));
        task.as_object_mut().unwrap().remove("note");
        if let Some(note) = b.get("note") {
            task["note"] = note.clone()
        }
        Ok(task)
    }
    pub fn update(
        &mut self,
        path: &str,
        b: &Value,
        launcher: impl FnOnce(&Value, &Value, &str) -> Result<u32, String>,
        notify: impl FnOnce(Value),
    ) -> Reply {
        let prev = self.tasks.iter().position(|t| t["runId"] == b["runId"]);
        let mut task = match path {
            "/launch" => self.launch(b)?,
            "/event" => self.event(b, prev)?,
            "/confirm" => self.confirm(b, prev)?,
            _ => return Err(UNKNOWN),
        };
        if task.get("runId").is_some() {
            let index = if path == "/launch" { None } else { prev };
            if task["state"] == "running" && task["startedAt"].is_null() {
                task["startedAt"] = task["timestamp"].clone();
            }
            if path == "/launch" {
                task["dryRun"] = json!(b["dryRun"] != false);
                if let Some(d) = b.get("detail") {
                    if !d.is_string() {
                        return Err(INVALID);
                    }
                    task["detail"] = d.clone();
                } else if task["dryRun"] == true {
                    task["detail"] = json!("仅预演 · 未实际启动 Codex");
                }
            }
            if task["dryRun"] == true && matches!(task["state"].as_str(), Some("done" | "error")) {
                if let Some(i) = index {
                    self.tasks.remove(i);
                }
            } else if let Some(i) = index {
                self.tasks[i] = task.clone()
            } else {
                if self.tasks.len() >= 128
                    || (task["dryRun"] == true
                        && self.tasks.iter().filter(|t| t["dryRun"] == true).count() >= 20)
                {
                    let i = self
                        .tasks
                        .iter()
                        .position(|t| t["dryRun"] == true)
                        .ok_or((429, "任务队列已满"))?;
                    self.tasks.remove(i);
                }
                if path == "/launch" && task["dryRun"] == false {
                    match launcher(
                        self.flow(&b["workflowId"])?,
                        b,
                        task["runId"].as_str().unwrap(),
                    ) {
                        Ok(pid) => {
                            task["state"] = json!("running");
                            task["pid"] = json!(pid);
                            if crate::session_window::is_tracked(task["runId"].as_str().unwrap()) {
                                task["canReturnTerminal"] = json!(true);
                            }
                            task["startedAt"] = json!(timestamp(crate::state::now_ms()));
                        }
                        Err(message) => {
                            task["state"] = json!("error");
                            task["error"] = json!(message);
                            task["detail"] = task["error"].clone();
                        }
                    }
                }
                self.tasks.push(task.clone())
            }
        }
        notify(self.status());
        Ok(task)
    }
}

fn read_body(reader: impl Read) -> Reply {
    let mut bytes = Vec::new();
    reader
        .take((MAX_BODY_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    if bytes.len() > MAX_BODY_BYTES {
        return Err((413, "请求体过大"));
    }
    let s = std::str::from_utf8(&bytes).map_err(|_| INVALID)?;
    serde_json::from_str::<Value>(s)
        .ok()
        .filter(Value::is_object)
        .ok_or((400, "无效的 JSON 请求"))
}

pub fn handle_request(
    mut req: Request,
    hub: &Mutex<HubState>,
    token: Option<&str>,
    hook: impl FnOnce(&str, &Value),
    launcher: impl FnOnce(&Value, &Value, &str) -> Result<u32, String>,
    notify: impl FnOnce(Value),
) {
    let url = req.url().to_owned();
    let (path, query) = url.split_once('?').unwrap_or((&url, ""));
    let result = (|| -> Reply {
        let bridge = path == "/bridge/next";
        if bridge && req.headers().iter().any(|h| h.field.equiv("Origin")) {
            return Err((403, "禁止网页访问桥接"));
        }
        if bridge || req.method().as_str() == "POST" {
            if let Some(secret) = token.filter(|s| !s.is_empty()) {
                let mut headers = req
                    .headers()
                    .iter()
                    .filter(|h| h.field.equiv("Authorization"));
                if headers
                    .next()
                    .and_then(|h| h.value.as_str().strip_prefix("Bearer "))
                    != Some(secret)
                    || headers.next().is_some()
                {
                    return Err((401, "未授权"));
                }
            }
        }
        match req.method().as_str() {
            "GET" => match path {
                "/bridge/next" => {
                    let item = hub.lock().unwrap().take_next_bridge_redirect();
                    Ok(json!({"ok":true,"item":item}))
                }
                "/health" => Ok(json!({"ok":true})),
                "/status" => Ok(hub.lock().unwrap().status()),
                "/workflows" => {
                    let mut url = tauri::Url::parse("http://localhost/").unwrap();
                    url.set_query(Some(query));
                    let q = url
                        .query_pairs()
                        .find(|(k, _)| k == "q")
                        .map(|(_, v)| v.into_owned())
                        .unwrap_or_default();
                    Ok(hub.lock().unwrap().workflows(&q))
                }
                _ => Err(UNKNOWN),
            },
            "POST" => {
                if !matches!(
                    path,
                    "/hook/claude" | "/hook/codex" | "/hook/antigravity" | "/launch" | "/event" | "/confirm"
                ) {
                    return Err(UNKNOWN);
                }
                if req.body_length().is_some_and(|n| n > MAX_BODY_BYTES) {
                    return Err((413, "请求体过大"));
                }
                let body = read_body(req.as_reader())?;
                // 防止网页用无需预检的跨域表单或纯文本请求启动本机任务。
                if path == "/launch"
                    && body["dryRun"] == false
                    && req.headers().iter().any(|h| h.field.equiv("Origin"))
                    && !req.headers().iter().any(|h| {
                        h.field.equiv("Content-Type")
                            && h.value
                                .as_str()
                                .split(';')
                                .next()
                                .unwrap_or_default()
                                .trim()
                                .eq_ignore_ascii_case("application/json")
                    })
                {
                    return Err(INVALID);
                }
                if path.starts_with("/hook/") {
                    hook(path, &body);
                    // 空对象表示不向代理下发决策。
                    Ok(json!({}))
                } else {
                    hub.lock().unwrap().update(path, &body, launcher, notify)
                }
            }
            _ => Err(UNKNOWN),
        }
    })();
    let (code, value) = match result {
        Ok(v) if path == "/launch" && v.get("error").is_some() => (500, v),
        Ok(v) => (200, v),
        Err((code, msg)) => (code, json!({"error":msg})),
    };
    let response = Response::from_data(value.to_string().into_bytes())
        .with_status_code(code)
        .with_header(Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap())
        .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap());
    let _ = req.respond(response);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, net::TcpStream, time::Duration};

    #[test]
    fn clock_contract() {
        assert_eq!(timestamp(u64::MAX), "9999-12-31T23:59:59.999Z");
        for ms in [0, 1, 951782400123, 4107542400123, 253402300799999] {
            assert_eq!(log_timestamp_ms(&timestamp(ms)), Some(ms));
        }
        for text in [
            "2024-02-29",
            "2024-02-29 23:59",
            "2000-02-29t00:00:00z",
            "2025-01-01T12:30+08:00",
        ] {
            assert!(time_ok(text), "{text}");
            assert_eq!(log_timestamp_ms(text), None);
        }
        for text in [
            "2100-02-29",
            "2024-01-01T24:00",
            "2024-01-01T20:00:00+24:00",
            "2024-01-01T12:12:60Z",
            "2024-08-01T00:00:00.Z",
            "2024-01-01T1:02",
            "中文",
        ] {
            assert!(!time_ok(text), "{text}");
        }
        assert_eq!(
            log_timestamp_ms("1970-01-01T00:00:00.123987654321+00:00"),
            Some(123)
        );
        assert_eq!(log_timestamp_ms("1970-01-01 00:00:00.1Z"), Some(100));
        assert_eq!(log_timestamp_ms("1969-12-31T23:59:59Z"), None);
    }

    fn post(h: &mut HubState, path: &str, b: Value) -> Reply {
        let mut snapshot = None;
        let result = h.update(
            path,
            &b,
            |_, _, _| panic!("不应启动"),
            |v| snapshot = Some(v),
        );
        assert_eq!(snapshot, result.is_ok().then(|| h.status()));
        result
    }
    fn sample_hub() -> HubState {
        let mut h = HubState::new();
        h.workflows = vec![
            json!({"id":"sample-export","enabled":true,"title":"导出","aliases":["xyz"],"entryPoints":["utools"]}),
            json!({"id":"sample-check","enabled":true,"title":"核对","entryPoints":["island"]}),
            json!({"id":"sample-link","enabled":true,"contextMode":"demand","entryPoints":["island"]}),
        ];
        h
    }
    fn launch() -> Value {
        json!({"workflowId":"sample-export","source":"utools","date":"2024-02-29"})
    }
    fn event(id: &str, state: &str) -> Value {
        json!({"source":"quicker","title":"核对","runId":id,"state":state})
    }

    #[test]
    fn launch_validation() {
        let mut h = sample_hub();
        let task = post(&mut h, "/launch", launch()).unwrap();
        assert_eq!(task["dryRun"], true);
        assert_eq!(task["state"], "queued");
        assert!(time_ok(task["timestamp"].as_str().unwrap()));
        for (key, value, code) in [
            ("workflowId", json!("other"), 404),
            ("source", json!("other"), 400),
            ("date", json!("2026-02-30"), 400),
            ("prompt", json!("字".repeat(4001)), 400),
            ("prompt", json!("a\0"), 400),
            ("dryRun", json!(1), 400),
        ] {
            let mut b = launch();
            b[key] = value;
            assert_eq!(post(&mut h, "/launch", b).unwrap_err().0, code);
        }
        assert_eq!(h.tasks.len(), 1);
        assert_eq!(timestamp(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(timestamp(951782400000), "2000-02-29T00:00:00.000Z");
    }
    #[test]
    fn demand() {
        let mut h = sample_hub();
        let mut b = json!({"workflowId":"sample-link","source":"island"});
        assert_eq!(post(&mut h, "/launch", b.clone()).unwrap_err().0, 400);
        b["context"] = json!({"workflow":"sample-link","mode":"feedback","demand":{"url":"https://example.org"}});
        assert_eq!(post(&mut h, "/launch", b.clone()).unwrap_err().0, 400);
        let g = "12345678-1234-1234-1234-123456789abc";
        let url=format!("https://EXAMPLE.org/requests/splitdetail?RowGuid={g}&ProcessVersionInstanceGuid={g}&WorkItemGuid={g}");
        assert!(!demand_url(&format!("{url}&x=1")));
        b["context"]["demand"]["url"] = json!(url);
        assert!(post(&mut h, "/launch", b).unwrap().get("context").is_none());
    }
    #[test]
    fn events() {
        let mut h = sample_hub();
        for p in [json!({"a":1}), json!({"b":2})] {
            assert_eq!(
                post(
                    &mut h,
                    "/event",
                    json!({"source":"oa-ext","title":"消息","state":"badge","payload":p})
                )
                .unwrap(),
                json!({"ok":true})
            );
            assert_eq!(h.badges, p);
        }
        let t = post(&mut h, "/launch", launch()).unwrap();
        let id = t["runId"].as_str().unwrap();
        let mut b = event(id, "running");
        b["workflowId"] = json!("sample-check");
        assert_eq!(post(&mut h, "/event", b).unwrap_err().0, 409);
        for s in ["running", "need_confirm", "done"] {
            let t = post(&mut h, "/event", event(id, s)).unwrap();
            assert_eq!(t["workflowId"], "sample-export");
            assert_eq!(t["state"], s);
        }
        assert!(h.tasks.is_empty());
        for i in 0..128 {
            post(&mut h, "/event", event(&i.to_string(), "queued")).unwrap();
        }
        assert_eq!(post(&mut h, "/launch", launch()).unwrap_err().0, 429);
        assert_eq!(
            post(&mut h, "/event", event("new", "running"))
                .unwrap_err()
                .0,
            429
        );
        post(&mut h, "/event", event("0", "error")).unwrap();
        assert_eq!(h.tasks.len(), 128);
    }
    #[test]
    fn external_results() {
        for state in ["error", "done"] {
            let mut h = sample_hub();
            for st in ["running", state] {
                post(&mut h, "/event", event("ext", st)).unwrap();
            }
            assert_eq!(h.tasks.len(), 1);
            assert!(h.tasks[0].get("dryRun").is_none());
            assert_eq!(h.tasks[0]["state"], state);
        }
    }
    #[test]
    fn confirmations() {
        let mut h = sample_hub();
        let b = json!({"runId":"r","decision":"approve","note":"通过"});
        assert_eq!(post(&mut h, "/confirm", b.clone()).unwrap_err().0, 404);
        post(&mut h, "/event", event("r", "need_confirm")).unwrap();
        assert_eq!(h.status()["pending"][0]["runId"], "r");
        let t = post(&mut h, "/confirm", b.clone()).unwrap();
        assert_eq!(t["state"], "running");
        assert!(t["startedAt"].is_string());
        assert_eq!(t["note"], "通过");
        assert_eq!(post(&mut h, "/confirm", b).unwrap_err().0, 409);
        post(&mut h, "/event", event("r", "need_confirm")).unwrap();
        let t = post(&mut h, "/confirm", json!({"runId":"r","decision":"reject"})).unwrap();
        assert_eq!(t["state"], "error");
        assert_eq!(t["decision"], "reject");
        assert_eq!(h.tasks, vec![t]);
    }

    #[test]
    fn body_limits() {
        assert_eq!(
            read_body(&vec![32; MAX_BODY_BYTES + 1][..]).unwrap_err().0,
            413
        );
        for bytes in [b"[]".as_slice(), b"null", b"{\"k\":\"\xff\"}"] {
            assert_eq!(read_body(bytes).unwrap_err().0, 400)
        }
    }

    #[test]
    fn bridge_expiry_and_cancel() {
        let mut h = sample_hub();
        let id = h.enqueue_bridge_redirect("demo".into(), "test".into(), None);
        h.bridge.as_mut().unwrap().expires_at = std::time::Instant::now();
        assert!(h.take_next_bridge_redirect().is_none());
        assert!(!h.was_bridge_redirect_consumed(&id));
        let id = h.enqueue_bridge_redirect("demo".into(), "test".into(), None);
        h.cancel_bridge_redirect(&id);
        assert!(h.take_next_bridge_redirect().is_none());
        assert!(!h.was_bridge_redirect_consumed(&id));
    }

    #[test]
    fn loopback() {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let addr = server.server_addr().to_ip().unwrap();
        let hub = Mutex::new(sample_hub());
        let mut hooks = vec![];
        let mut send = |method: &str, path: &str, auth: &str, body: &str, code: u16| {
            let mut stream = TcpStream::connect(addr).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            write!(stream,"{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n{auth}Content-Length: {}\r\n\r\n{body}",body.len()).unwrap();
            let request = server
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            handle_request(
                request,
                &hub,
                Some("secret"),
                |p, _| hooks.push(p.to_owned()),
                |_, _, _| {
                    assert_eq!(code, 500);
                    Err("模拟启动失败".into())
                },
                |_| {},
            );
            let mut raw = String::new();
            stream.read_to_string(&mut raw).unwrap();
            let (headers, data) = raw.split_once("\r\n\r\n").unwrap();
            assert!(
                headers.starts_with(&format!("HTTP/1.1 {code} ")),
                "{headers}"
            );
            assert!(
                headers.contains("application/json; charset=utf-8") && headers.contains("no-store")
            );
            assert!(!headers.to_lowercase().contains("access-control"));
            serde_json::from_str::<Value>(data).unwrap()
        };
        assert_eq!(send("GET", "/health", "", "", 200), json!({"ok":true}));
        for (q, id) in [
            ("xyz", "sample-export"),
            ("%E6%A0%B8%E5%AF%B9", "sample-check"),
        ] {
            assert_eq!(
                send("GET", &format!("/workflows?q={q}"), "", "", 200)["workflows"][0]["id"],
                id
            );
        }
        let auth = "Authorization: Bearer secret\r\n";
        let id = hub.lock().unwrap().enqueue_bridge_redirect("demo".into(), "测试".into(), Some("样例".into()));
        let bridge = "/bridge/next";
        send("GET", bridge, &format!("{auth}Origin: null\r\n"), "", 403);
        send("GET", bridge, "", "", 401);
        send("GET", bridge, "Authorization: Bearer bad\r\n", "", 401);
        assert_eq!(send("GET", bridge, auth, "", 200), json!({"ok":true,"item":{"id":id,"pluginName":"demo","label":"测试","payload":"样例"}}));
        assert!(hub.lock().unwrap().was_bridge_redirect_consumed(&id));
        assert_eq!(send("GET", bridge, auth, "", 200), json!({"ok":true,"item":null}));
        send("POST", "/hook/claude", "", "{}", 401);
        send("POST", "/hook/codex", auth, "[]", 400);
        send("POST", "/hook/antigravity", "", "{}", 401);
        send("POST", "/hook/antigravity", auth, "{", 400);
        for p in ["/hook/claude", "/hook/codex", "/hook/antigravity"] {
            assert_eq!(send("POST", p, auth, "{}", 200), json!({}))
        }
        let mut real = launch();
        real["dryRun"] = json!(false);
        let body = real.to_string();
        send("POST", "/launch", "", &body, 401);
        send(
            "POST",
            "/launch",
            &format!("{auth}Origin: https://example.org\r\nContent-Type: text/plain\r\n"),
            &body,
            400,
        );
        let failed = send("POST", "/launch", auth, &body, 500);
        assert_eq!(failed["state"], "error");
        assert_eq!(failed["error"], "模拟启动失败");
        assert_eq!(
            send("GET", "/status", "", "", 200)["tasks"],
            json!([failed])
        );
        let task = send("POST", "/launch", auth, &launch().to_string(), 200);
        assert_eq!(send("GET", "/status", "", "", 200)["tasks"][1], task);
        assert_eq!(
            send("PUT", "/health", "", "", 404),
            json!({"error":"接口不存在"})
        );
        let mut unread = json!({"source":"oa-ext","workflowId":"oa-unread-today",
            "runId":"unread-1","title":"今日未读","state":"queued"});
        for state in ["queued", "running"] {
            unread["state"] = json!(state);
            let task = send("POST", "/event", auth, &unread.to_string(), 200);
            assert_eq!(task["state"], state);
            assert_eq!(task["workflowId"], "oa-unread-today");
        }
        send("POST", "/launch", auth, &unread.to_string(), 404);
        unread["workflowId"] = json!("unknown");
        send("POST", "/event", auth, &unread.to_string(), 404);
        unread["workflowId"] = json!("oa-unread-today");
        unread["source"] = json!("island");
        send("POST", "/event", auth, &unread.to_string(), 404);
        unread.as_object_mut().unwrap().remove("workflowId");
        send("POST", "/event", auth, &unread.to_string(), 404);
        let status = send("GET", "/status", "", "", 200);
        assert_eq!(status["tasks"][2]["state"], "running");
        assert_eq!(status["tasks"][2]["source"], "oa-ext");
        assert_eq!(hooks, ["/hook/claude", "/hook/codex", "/hook/antigravity"]);
    }

    #[test]
    fn disabling_blocks_launch_but_allows_completion() {
        let mut h = sample_hub();
        let mut b = launch();
        b["dryRun"] = json!(false);
        let mut task = h.update("/launch", &b, |_, _, _| Ok(123), |_| {}).unwrap();
        h.workflows.iter_mut().find(|w| w["id"] == b["workflowId"]).unwrap()["enabled"] = json!(false);
        assert_eq!(h.launch(&b).unwrap_err().0, 404);
        assert_eq!(h.workflows("sample-export")["workflows"], json!([]));
        task["state"] = json!("done");
        assert!(post(&mut h, "/event", task).is_ok());
    }
    #[test]
    fn interrupted_terminal() {
        let mut h = sample_hub();
        let mut b = launch();
        b["dryRun"] = json!(false);
        let t = h.update("/launch", &b, |_, _, _| Ok(123), |_| {}).unwrap();
        let id = t["runId"].as_str().unwrap();
        assert!(!h.terminal_closed(id, 321));
        assert!(h.terminal_closed(id, 123));
        assert!(!h.terminal_closed(id, 123));
        let failed = h.dismiss_hub_task(id).unwrap();
        assert_eq!(failed["state"], "error");
        assert!(valid(&failed["error"]));
    }
    #[test]
    fn dry_run_cleanup() {
        let mut h = sample_hub();
        let first = post(&mut h, "/launch", launch()).unwrap();
        assert_eq!(first["detail"], "仅预演 · 未实际启动 Codex");
        for _ in 0..20 {
            post(&mut h, "/launch", launch()).unwrap();
        }
        assert_eq!(h.tasks.len(), 20);
        assert!(!h.tasks.contains(&first));
        let oldest = h.tasks[0].clone();
        for i in 0..109 {
            post(&mut h, "/event", event(&i.to_string(), "queued")).unwrap();
        }
        assert_eq!(h.tasks.len(), 128);
        assert!(!h.tasks.contains(&oldest));
        assert_eq!(h.dismiss_hub_task("0").unwrap()["runId"], "0");
        assert_eq!(h.clear_dry_run_tasks(), json!({"removed":19}));
        assert_eq!(h.tasks.len(), 108);
    }
    #[test]
    fn terminal_return_requires_a_local_launch_and_expires_even_after_success() {
        let mut h = sample_hub();
        let mut external = event("external", "running");
        external["pid"] = json!(42);
        external["dryRun"] = json!(false);
        external["canReturnTerminal"] = json!(true);
        post(&mut h, "/event", external).unwrap();
        assert!(!h.has_terminal("external"));

        let mut body = launch();
        body["dryRun"] = json!(false);
        let launched = h.update("/launch", &body, |_, _, _| Ok(42), |_| {}).unwrap();
        let id = launched["runId"].as_str().unwrap();
        assert!(!h.has_terminal(id), "a pid by itself is not window ownership");
        // Simulate the launcher's private registration without opening a real terminal.
        h.tasks.last_mut().unwrap()["canReturnTerminal"] = json!(true);
        let mut done = event(id, "done");
        done["pid"] = json!(73);
        post(&mut h, "/event", done).unwrap();
        assert!(h.has_terminal(id));
        assert!(!h.terminal_closed(id, 73));
        assert!(h.terminal_closed(id, 42));
        assert!(!h.has_terminal(id));
        assert_eq!(h.tasks.last().unwrap()["state"], "done");
        assert!(!h.terminal_closed(id, 42));
        h.dismiss_hub_task(id).unwrap();
        post(&mut h, "/event", event(id, "running")).unwrap();
        assert!(!h.has_terminal(id));
    }
    #[test]
    fn explicit_execution() {
        let mut h = sample_hub();
        let mut b = launch();
        for dry in [None, Some(true)] {
            if let Some(v) = dry {
                b["dryRun"] = json!(v)
            }
            let t = post(&mut h, "/launch", b.clone()).unwrap();
            assert_eq!(t["dryRun"], true);
            assert_eq!(t["state"], "queued");
        }
        b["dryRun"] = json!(false);
        let mut calls = 0;
        for fail in [false, true] {
            let mut snapshot = None;
            let mut id = String::new();
            let t = h
                .update(
                    "/launch",
                    &b,
                    |w, input, run| {
                        calls += 1;
                        id = run.to_owned();
                        assert_eq!(w["id"], b["workflowId"]);
                        assert_eq!(input, &b);
                        if fail {
                            Err("启动失败".into())
                        } else {
                            Ok(42)
                        }
                    },
                    |v| snapshot = Some(v),
                )
                .unwrap();
            assert_eq!(t["runId"], id);
            assert_eq!(t["dryRun"], false);
            assert_eq!(snapshot, Some(h.status()));
            assert_eq!(h.tasks.last(), Some(&t));
            if fail {
                assert_eq!(t["state"], "error");
                assert_eq!(t["error"], "启动失败");
            } else {
                assert_eq!(t["state"], "running");
                assert_eq!(t["pid"], 42);
                let mut end = event(&id, "done");
                end["exitCode"] = json!(0);
                end["lastHeartbeat"] = t["startedAt"].clone();
                post(&mut h, "/event", end).unwrap();
                assert!(!h.terminal_closed(&id, 42));
                assert_eq!(h.dismiss_hub_task(&id).unwrap()["exitCode"], 0);
            }
        }
        assert_eq!(calls, 2);
    }
}
