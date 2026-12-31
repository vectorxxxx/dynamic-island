//! Best-effort local hook forwarder. Only Antigravity requires a JSON reply.
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::time::Duration;

fn route(mode: Option<&str>) -> &'static str {
    match mode {
        Some("claude") => "/hook/claude",
        Some("antigravity") => "/hook/antigravity",
        _ => "/hook/codex",
    }
}

fn bearer(token: Option<&str>) -> Option<String> {
    token
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("Bearer {s}"))
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mode = args.next();
    let event = args.next();
    let path = route(mode.as_deref());
    let mut raw = String::new();
    let _ = std::io::stdin().read_to_string(&mut raw);
    let mut body = payload(
        path,
        event.as_deref().or(mode
            .as_deref()
            .filter(|m| !matches!(*m, "codex" | "claude" | "antigravity"))),
        &raw,
    );
    attach_terminal_key(
        path,
        &mut body,
        std::env::var("DYNAMIC_ISLAND_TERMINAL_KEY").ok().as_deref(),
    );
    forward(
        "http://127.0.0.1:8787",
        path,
        body,
        std::env::var("DYNAMIC_ISLAND_TOKEN").ok().as_deref(),
        std::io::stdout(),
    );
}

// Only a child of the desktop launcher inherits this short-lived association.
// Never accept a run ID or terminal key from the hook's input JSON.
fn attach_terminal_key(path: &str, body: &mut Value, key: Option<&str>) {
    if path == "/hook/codex" {
        if let Some(key) = key.filter(|s| s.len() == 24 && s.bytes().all(|b| b.is_ascii_hexdigit())) {
            body["terminalKey"] = Value::String(key.to_owned());
        }
    }
}

fn forward(base: &str, path: &str, body: Value, token: Option<&str>, mut output: impl Write) {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_millis(250))
        .timeout(Duration::from_millis(600))
        .build();
    let mut request = agent.post(&format!("{base}{path}"));
    if let Some(header) = bearer(token) {
        request = request.set("Authorization", &header);
    }
    let _ = request.send_json(body);
    if path == "/hook/antigravity" {
        let _ = output.write_all(b"{}");
    }
}

fn payload(path: &str, event: Option<&str>, raw: &str) -> Value {
    let mut incoming = serde_json::from_str::<Value>(raw)
        .ok()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    if path != "/hook/codex" {
        let key = if path == "/hook/antigravity" {
            "hookEventName"
        } else {
            "hook_event_name"
        };
        if let Some(name) = event {
            if incoming.get(key).is_none() {
                incoming[key] = json!(name);
            }
        }
        return incoming;
    }
    let event = event
        .or_else(|| incoming["event"].as_str())
        .unwrap_or("Unknown");
    let cwd = first_string(&incoming, &["cwd", "workdir", "working_directory"]);
    let session_id = first_string(&incoming, &["session_id", "sessionId", "conversation_id"])
        .unwrap_or_else(|| "codex".to_string());
    let tool_name = first_string(&incoming, &["tool_name", "toolName", "name"]);
    let command = extract_command(&incoming);

    json!({
        "event": event,
        "session_id": session_id,
        "cwd": cwd,
        "tool_name": tool_name,
        "command": command,
    })
}

/// Returns the first present string value among the given keys.
fn first_string(value: &serde_json::Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(s) = value.get(*key).and_then(|v| v.as_str()) {
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
    }
    None
}

/// Codex nests command details in a few shapes depending on the event.
/// Try the common spots so the island can show "Bash: cargo build" style text.
fn extract_command(value: &serde_json::Value) -> Option<String> {
    // exec.command can be an array of argv or a string.
    for path in [
        &["exec", "command"][..],
        &["tool_input", "command"][..],
        &["command"][..],
    ] {
        let mut node = value;
        let mut ok = true;
        for key in path {
            match node.get(*key) {
                Some(next) => node = next,
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            continue;
        }
        if let Some(s) = node.as_str() {
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
        if let Some(arr) = node.as_array() {
            let joined = arr
                .iter()
                .filter_map(|v| v.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            if !joined.is_empty() {
                return Some(joined);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_local_codex_child_can_attach_the_terminal_link() {
        let raw = r#"{"session_id":"thread","terminalKey":"untrusted","runId":"untrusted"}"#;
        let mut body = payload("/hook/codex", Some("Stop"), raw);
        attach_terminal_key("/hook/codex", &mut body, None);
        assert!(body.get("terminalKey").is_none());
        assert!(body.get("runId").is_none());
        let key = "abcdef123456abcdef123456";
        attach_terminal_key("/hook/claude", &mut body, Some(key));
        attach_terminal_key("/hook/codex", &mut body, Some("invalid"));
        assert!(body.get("terminalKey").is_none());
        attach_terminal_key("/hook/codex", &mut body, Some(key));
        assert_eq!(body["terminalKey"], key);
    }

    #[test]
    fn routes_and_auth() {
        for mode in [None, Some("codex"), Some("Stop")] {
            assert_eq!(route(mode), "/hook/codex");
        }
        assert_eq!(route(Some("claude")), "/hook/claude");
        assert_eq!(route(Some("antigravity")), "/hook/antigravity");
        assert_eq!(bearer(None), None);
        assert_eq!(bearer(Some(" ")), None);
        assert_eq!(bearer(Some("test")).as_deref(), Some("Bearer test"));
    }

    #[test]
    fn synchronous_reply() {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut data = Vec::new();
            let mut buf = [0; 512];
            while !data.ends_with(b"{}") {
                let n = stream.read(&mut buf).unwrap();
                assert!(n > 0);
                data.extend_from_slice(&buf[..n]);
            }
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")
                .unwrap();
            let request = String::from_utf8(data).unwrap();
            assert!(request.starts_with("POST /hook/antigravity "));
            assert!(request.contains("Authorization: Bearer test"));
        });
        let send = || {
            let mut out = Vec::new();
            forward(
                &base,
                "/hook/antigravity",
                json!({}),
                Some("test"),
                &mut out,
            );
            assert_eq!(out, b"{}");
        };
        send();
        server.join().unwrap();
        send(); // Listener closed.
    }

    #[test]
    fn antigravity_payload() {
        let path = route(Some("antigravity"));
        let mut body = json!({"conversationId":"a","cwd":"dir","workspacePaths":["dir"],"transcriptPath":"log","modelName":"m","lastUserInput":"问","toolCall":{"name":"Read","args":{"path":"a"}},"error":"","terminationReason":"ERROR","fullyIdle":false,"stepIdx":2});
        let actual = payload(path, Some("Stop"), &body.to_string());
        body["hookEventName"] = json!("Stop");
        assert_eq!(actual, body);
        assert_eq!(payload(path, Some("SessionEnd"), &body.to_string()), body);
        for raw in ["", "{", "[]", "null"] {
            assert_eq!(payload(path, None, raw), json!({}));
            assert_eq!(
                payload(path, Some("Stop"), raw),
                json!({"hookEventName":"Stop"})
            );
        }
    }
}
