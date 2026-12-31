use std::sync::Arc;

use serde_json::Value;
use tauri::{AppHandle, Emitter};

use crate::state::{now_ms, Session, Shared};

/// Handle a Claude Code HTTP hook payload.
///
/// Claude posts a JSON object with `hook_event_name`, `session_id`, `cwd`,
/// and (for tool events) `tool_name` / `tool_input`.
pub fn handle_claude(shared: &Arc<Shared>, app: &AppHandle, body: &Value) {
    let event = str_field(body, "hook_event_name").unwrap_or_default();
    let session_id = str_field(body, "session_id").unwrap_or_else(|| "claude".into());
    let cwd = str_field(body, "cwd");
    let tool_name = str_field(body, "tool_name");
    let tool_input = body.get("tool_input");
    let message = str_field(body, "message");

    let action = describe_action(&event, tool_name.as_deref(), tool_input, message.as_deref());
    apply(
        shared,
        app,
        Update {
            agent: "claude",
            terminal_run_id: None,
            start: event == "SessionStart",
            session_id: &session_id,
            status: status_for(&event),
            end: event == "SessionEnd",
            action,
            cwd,
            title: None,
        },
    );
}

/// Handle a Codex payload forwarded by `island-cli`.
///
/// The forwarder normalizes Codex's various shapes into
/// `{ event, session_id, cwd, tool_name, command }`.
pub fn handle_codex(shared: &Arc<Shared>, app: &AppHandle, body: &Value) {
    let event = str_field(body, "event").unwrap_or_default();
    let session_id = str_field(body, "session_id").unwrap_or_else(|| "codex".into());
    let cwd = str_field(body, "cwd");
    let tool_name = str_field(body, "tool_name");
    let command = str_field(body, "command");

    // Codex command hooks: prefer the literal command for tool events.
    let action = if let Some(cmd) = command.as_deref().filter(|c| !c.is_empty()) {
        match event.as_str() {
            "PreToolUse" | "PostToolUse" => command_label(cmd),
            _ => fallback_action(&event, tool_name.as_deref()),
        }
    } else {
        fallback_action(&event, tool_name.as_deref())
    };
    apply(
        shared,
        app,
        Update {
            agent: "codex",
            start: event == "SessionStart",
            terminal_run_id: body["terminalKey"].as_str()
                .filter(|_| crate::session_destinations::valid_thread_id(&session_id))
                .and_then(crate::session_window::linked_run),
            session_id: &session_id,
            status: status_for(&event),
            end: event == "SessionEnd",
            action,
            cwd,
            title: None,
        },
    );
}

fn agent_label(agent: &str) -> &str {
    match agent {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "antigravity" => "Antigravity",
        _ => agent,
    }
}

pub fn handle_antigravity(shared: &Arc<Shared>, app: &AppHandle, body: &Value) {
    if let Some(update) = antigravity_update(body) {
        apply(shared, app, update);
    }
}

struct Update<'a> {
    terminal_run_id: Option<String>,
    start: bool,
    agent: &'static str,
    session_id: &'a str,
    status: &'static str,
    end: bool,
    action: String,
    cwd: Option<String>,
    title: Option<String>,
}

fn nonempty(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn antigravity_update(body: &Value) -> Option<Update<'_>> {
    let field = |key: &str| nonempty(&body[key]);
    let session_id = field("conversationId").or_else(|| field("session_id"))?;
    let event = field("hookEventName")
        .or_else(|| field("hook_event_name"))
        .or_else(|| field("event"))
        .unwrap_or_default();
    let cwd = field("cwd")
        .or_else(|| body["workspacePaths"].as_array()?.iter().find_map(nonempty))
        .map(str::to_owned);
    let title = field("title")
        .or_else(|| field("lastUserInput"))
        .and_then(|s| s.lines().next())
        .map(|line| truncate(&line.split_whitespace().collect::<Vec<_>>().join(" "), 42));
    let (status, action) = match event {
        "SessionStart" => ("idle", "会话已启动".into()),
        "PreInvocation" => ("working", "思考中…".into()),
        "PreToolUse" | "PostToolUse" => {
            let tool = &body["toolCall"];
            let name = nonempty(&tool["name"]).or_else(|| field("tool_name"));
            let input = [&tool["args"], &body["tool_input"]]
                .into_iter()
                .find(|v| !v.is_null());
            let label = match input {
                None => field("command")
                    .map(command_label)
                    .unwrap_or_else(|| describe_tool(name, None)),
                Some(Value::String(cmd))
                    if matches!(
                        name,
                        Some("shell" | "Bash" | "exec_command" | "shell_command")
                    ) =>
                {
                    command_label(cmd)
                }
                _ => describe_tool(name, input),
            };
            let label = if label == "工作中…" {
                name.map(|n| truncate(n, 42)).unwrap_or(label)
            } else {
                label
            };
            if event == "PostToolUse" && field("error").is_some() {
                ("working", format!("工具失败 · {label}"))
            } else {
                ("working", label)
            }
        }
        "Stop" if body["fullyIdle"] != false => match field("terminationReason") {
            None | Some("NO_TOOL_CALL") => ("done", "已完成".into()),
            Some(
                "ERROR"
                | "MAX_INVOCATIONS"
                | "MAX_FORCED_INVOCATIONS"
                | "MAX_TOKEN_BUDGET_EXCEEDED",
            ) => ("error", "执行出错".into()),
            _ => ("idle", "已停止".into()),
        },
        _ => ("working", "工作中…".into()),
    };
    Some(Update {
        agent: "antigravity",
        terminal_run_id: None,
        start: event == "SessionStart",
        session_id,
        status,
        end: event == "SessionEnd",
        action,
        cwd,
        title,
    })
}

fn update_session(shared: &Shared, update: &Update<'_>) -> Option<u64> {
    let Update {
        agent,
        session_id,
        action,
        cwd,
        title,
        ..
    } = update;
    let status = update.status;
    let key = format!("{agent}:{session_id}");
    let now = now_ms();

    if update.end {
        shared.agents.lock().unwrap().remove(&key);
        return None;
    }

    let project = project_from_cwd(cwd.as_deref());

    // Hooks are our only precise source of "waiting / error". Hold that status
    // for a while so the (coarser) log observer can't downgrade it back to
    // "working" on the next file write.
    let attention_until = match status {
        "waiting" | "error" => now + 45_000,
        "done" => now + 8_000,
        _ => 0,
    };

    {
        let mut map = shared.agents.lock().unwrap();
        if !shared.monitors(agent) {
            return None;
        }
        // Resuming the same thread may start a different terminal. Keep its
        // transcript proof, but expire old clicks even in the same millisecond.
        let resumed = map.get(&key).is_some_and(|s| {
            update.start || s.terminal_run_id != update.terminal_run_id
        });
        let entry = map.entry(key).or_insert_with(|| Session {
            id: session_id.to_string(),
            agent: agent.to_string(),
            status: status.to_string(),
            action: action.clone(),
            cwd: cwd.clone(),
            title: None,
            project: project.clone(),
            updated_at: now,
            started_at: now,
            source: "hook".into(),
            codex_thread_verified: false,
            terminal_run_id: None,
            attention_until,
        });
        if resumed {
            entry.started_at = now.max(entry.started_at.saturating_add(1));
        }
        entry.terminal_run_id.clone_from(&update.terminal_run_id);
        entry.status = status.to_string();
        entry.action = action.clone();
        entry.source = "hook".into();
        entry.attention_until = attention_until;
        if cwd.is_some() {
            entry.cwd = cwd.clone();
            entry.project = project.clone();
        }
        if title.is_some() {
            entry.title = title.clone();
        }
        entry.updated_at = now;
        let started_at = entry.started_at;

        // Prune very old, finished sessions so the table never grows unbounded.
        map.retain(|_, s| now.saturating_sub(s.updated_at) < 6 * 60 * 60 * 1000);
        Some(started_at)
    }
}

fn apply(shared: &Arc<Shared>, app: &AppHandle, update: Update<'_>) {
    if !shared.monitors(update.agent) { return; }
    let started_at = update_session(shared, &update);
    let notice = match update.status {
        "waiting" => Some(("attention", if update.action.is_empty() {
            "等待输入"
        } else {
            update.action.as_str()
        })),
        "done" => Some(("done", "已完成")),
        "error" => Some(("error", "执行出错")),
        _ => None,
    };
    if let (Some(started_at), Some((kind, text))) = (started_at, notice) {
        let agent = update.agent;
        let _ = app.emit(
            "info:toast",
            serde_json::json!({ "kind": kind, "agent": agent, "text": text }),
        );
        let _ = app.emit(
            "island:pop",
            serde_json::json!({
                "kind": kind, "title": agent_label(agent), "text": text,
                "agent": agent, "sessionId": update.session_id, "sessionStartedAt": started_at,
            }),
        );
    }

    emit_state(shared, app);
}

/// Derive a short project label (the final path segment) from a working dir.
pub fn project_from_cwd(cwd: Option<&str>) -> Option<String> {
    cwd.map(|c| c.replace('\\', "/"))
        .and_then(|c| {
            c.trim_end_matches('/')
                .rsplit('/')
                .next()
                .map(|s| s.to_string())
        })
        .filter(|s| !s.is_empty())
}

fn status_for(event: &str) -> &'static str {
    match event {
        "SessionStart" => "idle",
        "UserPromptSubmit" | "PreToolUse" | "PostToolUse" | "PreCompact" | "PostCompact"
        | "SubagentStart" | "SubagentStop" => "working",
        "Notification" | "PermissionRequest" => "waiting",
        "Stop" => "done",
        "StopFailure" | "PostToolUseFailure" | "PermissionDenied" => "error",
        _ => "working",
    }
}

/// Emit the full session list (sorted newest-first) to the frontend.
pub fn emit_state(shared: &Arc<Shared>, app: &AppHandle) {
    let list = crate::session_return::views(snapshot(shared));
    let _ = app.emit("agents:update", &list);
}

pub fn snapshot(shared: &Arc<Shared>) -> Vec<Session> {
    let map = shared.agents.lock().unwrap();
    let mut list: Vec<Session> = map.values().cloned().collect();
    list.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    list
}

fn describe_action(
    event: &str,
    tool_name: Option<&str>,
    tool_input: Option<&Value>,
    message: Option<&str>,
) -> String {
    match event {
        "PreToolUse" | "PostToolUse" => describe_tool(tool_name, tool_input),
        "Notification" => message
            .filter(|m| !m.trim().is_empty())
            .map(|m| format!("等待输入 · {}", truncate(m, 44)))
            .unwrap_or_else(|| "等待输入".into()),
        _ => fallback_action(event, tool_name),
    }
}

fn fallback_action(event: &str, tool_name: Option<&str>) -> String {
    match event {
        "PreToolUse" | "PostToolUse" => describe_tool(tool_name, None),
        "UserPromptSubmit" => "思考中…".into(),
        "Notification" => "等待输入".into(),
        "PermissionRequest" => "需要批准".into(),
        "Stop" => "已完成".into(),
        "StopFailure" | "PostToolUseFailure" | "PermissionDenied" => "执行出错".into(),
        "SessionStart" => "会话已启动".into(),
        "SubagentStart" => "委派子代理".into(),
        "SubagentStop" => "子代理已完成".into(),
        "PreCompact" | "PostCompact" => "整理上下文…".into(),
        _ => "工作中…".into(),
    }
}

pub fn command_label(cmd: &str) -> String {
    let lower = cmd.to_ascii_lowercase();
    if [
        "token",
        "password",
        "secret",
        "api_key",
        "api-key",
        "authorization",
        "auth.json",
        "bearer ",
        "sk-",
    ]
    .iter()
    .any(|k| lower.contains(k))
        || cmd.trim().is_empty()
    {
        return "运行命令".into();
    }
    let mut words = cmd.split_whitespace();
    match words.next().unwrap().to_ascii_lowercase().as_str() {
        "rg" | "grep" | "select-string" => "搜索代码".into(),
        "cat" | "get-content" => words
            .find(|w| !w.starts_with('-'))
            .map(|f| format!("读取 {}", basename(f.trim_matches(['\'', '"']))))
            .unwrap_or_else(|| "读取文件".into()),
        _ => format!("$ {}", truncate(cmd.lines().next().unwrap_or_default(), 48)),
    }
}

pub fn describe_tool(tool_name: Option<&str>, tool_input: Option<&Value>) -> String {
    let input = tool_input.unwrap_or(&Value::Null);
    let field = |key: &str| input[key].as_str();
    let file = field("file_path")
        .or_else(|| field("path"))
        .or_else(|| field("file"))
        .or_else(|| {
            input
                .as_str()
                .or_else(|| field("patch"))
                .or_else(|| field("input"))?
                .lines()
                .find_map(|line| {
                    ["*** Update File: ", "*** Add File: ", "*** Delete File: "]
                        .iter()
                        .find_map(|prefix| line.strip_prefix(prefix))
                })
        })
        .map(basename)
        .unwrap_or_else(|| "文件".into());
    match tool_name
        .unwrap_or_default()
        .rsplit('.')
        .next()
        .unwrap_or_default()
    {
        "Bash" | "BashOutput" | "shell_command" | "exec_command" | "shell" => field("cmd")
            .or_else(|| field("command"))
            .map(command_label)
            .unwrap_or_else(|| "运行命令".into()),
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" | "apply_patch" => format!("编辑 {file}"),
        "Read" | "read_file" => format!("读取 {file}"),
        "view_image" => format!("查看图片 {file}"),
        "Grep" | "Glob" | "search_code" => "搜索代码".into(),
        "WebFetch" | "WebSearch" | "web_search" | "web_search_call" => "浏览网页".into(),
        "Task" | "Agent" | "spawn_agent" => "委派子代理".into(),
        _ => "工作中…".into(),
    }
}

fn basename(path: &str) -> String {
    path.replace('\\', "/")
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .to_string()
}

fn truncate(s: &str, max: usize) -> String {
    let s = s.trim();
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        s.to_string()
    } else {
        let cut: String = chars.into_iter().take(max.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

fn str_field(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(|x| x.as_str())
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn resuming_a_thread_invalidates_old_terminal_and_banner_identity() {
        let shared = Shared::new();
        let mut update = Update {
            agent: "codex",
            session_id: "one",
            terminal_run_id: Some("first".into()),
            start: true,
            end: false,
            status: "idle",
            action: "started".into(),
            title: None,
            cwd: Some("D:/sample".into()),
        };
        let first = update_session(&shared, &update).unwrap();
        shared.agents.lock().unwrap().get_mut("codex:one").unwrap().codex_thread_verified = true;
        update.start = false;
        assert_eq!(update_session(&shared, &update), Some(first));
        update.start = true;
        update.terminal_run_id = None;
        let second = update_session(&shared, &update).unwrap();
        assert!(second > first);
        {
            let map = shared.agents.lock().unwrap();
            assert!(map["codex:one"].terminal_run_id.is_none());
            assert!(map["codex:one"].codex_thread_verified);
        }
        update.start = false;
        update.terminal_run_id = Some("next".into());
        assert!(update_session(&shared, &update).unwrap() > second);
        assert_eq!(shared.agents.lock().unwrap()["codex:one"].terminal_run_id.as_deref(), Some("next"));
    }

    #[test]
    fn antigravity_lifecycle() {
        assert_eq!(agent_label("antigravity"), "Antigravity");
        assert!(antigravity_update(&json!({})).is_none());
        assert!(antigravity_update(&json!({"conversationId":" "})).is_none());
        let shared = Shared::new();
        let send = |mut body: Value| {
            body["conversationId"] = json!("a");
            update_session(&shared, &antigravity_update(&body).unwrap());
            shared.agents.lock().unwrap().get("antigravity:a").cloned()
        };
        let start =
            send(json!({"hookEventName":"SessionStart","cwd":" ","workspacePaths":["","/repo"]}))
                .unwrap();
        assert_eq!(start.status, "idle");
        assert_eq!(start.cwd.as_deref(), Some("/repo"));
        let prompt = send(json!({"hookEventName":"PreInvocation","lastUserInput":format!("  修复   {}\n忽略","字".repeat(50))})).unwrap();
        assert_eq!(prompt.status, "working");
        assert_eq!(prompt.title, Some(format!("修复 {}…", "字".repeat(38))));
        for error in ["", "failed"] {
            let tool = send(json!({"hookEventName":"PostToolUse","toolCall":{"name":"Read","args":{"path":"src/a.rs"}},"error":error})).unwrap();
            assert_eq!(tool.status, "working");
            assert!(tool.action.contains("a.rs"));
            assert_eq!(tool.action.contains("失败"), !error.is_empty());
            assert_eq!(tool.title, prompt.title);
            assert_eq!(tool.attention_until, 0);
        }
        for event in ["PreToolUse", "PostInvocation", "Notification"] {
            assert_eq!(send(json!({"event":event})).unwrap().status, "working");
        }
        assert!(send(json!({"hookEventName":"SessionEnd"})).is_none());
    }

    #[test]
    fn antigravity_stop() {
        let shared = Shared::new();
        for (reason, status) in [
            ("", "done"),
            ("NO_TOOL_CALL", "done"),
            ("ERROR", "error"),
            ("MAX_INVOCATIONS", "error"),
            ("MAX_FORCED_INVOCATIONS", "error"),
            ("MAX_TOKEN_BUDGET_EXCEEDED", "error"),
            ("USER_CANCELED", "idle"),
            ("TERMINAL_CUSTOM_HOOK", "idle"),
            ("TERMINAL_STEP_TYPE", "idle"),
            ("INJECTED_RESPONSE", "idle"),
            ("other", "idle"),
        ] {
            let mut body =
                json!({"session_id":"a","hook_event_name":"Stop","terminationReason":reason});
            for expected in [status, "working"] {
                update_session(&shared, &antigravity_update(&body).unwrap());
                let map = shared.agents.lock().unwrap();
                let s = &map["antigravity:a"];
                assert_eq!(s.status, expected);
                assert_eq!(s.attention_until > 0, matches!(expected, "error" | "done"));
                body["fullyIdle"] = json!(false);
            }
        }
    }
}
