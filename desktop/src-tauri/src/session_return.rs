//! Resolve only native-owned destinations. The WebView supplies a session identity
//! and its explicit action, never a PID, command line, folder, or protocol URL.
use crate::{
    session_destinations as destinations,
    session_window::{self, FocusError},
    state::{Session, Shared},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Target {
    Terminal,
    Codex,
    Folder,
}

#[derive(Clone, Serialize)]
pub(crate) struct SessionView {
    #[serde(flatten)]
    session: Session,
    #[serde(skip_serializing_if = "Option::is_none")]
    return_target: Option<Target>,
    can_open_folder: bool,
    can_open_codex: bool,
}

impl SessionView {
    fn resolve(
        session: Session,
        tracked: impl FnOnce(&str) -> bool,
        codex: impl FnOnce() -> bool,
    ) -> Self {
        let can_open_folder = session
            .cwd
            .as_deref()
            .is_some_and(destinations::folder_candidate);
        let can_open_codex = session.agent == "codex"
            && session.codex_thread_verified
            && destinations::valid_thread_id(&session.id)
            && codex();
        let return_target = if session.agent == "codex"
            && session.terminal_run_id.as_deref().is_some_and(tracked)
        {
            Some(Target::Terminal)
        } else if can_open_codex {
            Some(Target::Codex)
        } else {
            can_open_folder.then_some(Target::Folder)
        };
        Self {
            session,
            return_target,
            can_open_folder,
            can_open_codex,
        }
    }

    fn new(session: Session) -> Self {
        Self::resolve(
            session,
            session_window::is_tracked,
            destinations::codex_available,
        )
    }

    fn open(self, target: Target) -> &'static str {
        // Each fallback requires a new click. A failed focus never silently
        // launches another program, even if this thread has a second route.
        let opened = match target {
            Target::Terminal if self.return_target == Some(Target::Terminal) => {
                return self
                    .session
                    .terminal_run_id
                    .as_deref()
                    .map_or("unavailable", focus)
            }
            Target::Codex if self.can_open_codex => destinations::open_codex(&self.session.id),
            Target::Folder if self.can_open_folder => self
                .session
                .cwd
                .as_deref()
                .is_some_and(destinations::open_folder),
            _ => return "unavailable",
        };
        if opened {
            "opened"
        } else {
            "unavailable"
        }
    }
}

pub(crate) fn views(sessions: Vec<Session>) -> Vec<SessionView> {
    sessions.into_iter().map(SessionView::new).collect()
}

fn lookup(shared: &Shared, agent: &str, id: &str, started_at: u64) -> Option<Session> {
    if !matches!(agent, "codex" | "claude" | "antigravity") || id.is_empty() {
        return None;
    }
    shared
        .agents
        .lock()
        .ok()?
        .get(&format!("{agent}:{id}"))
        .filter(|s| s.id == id && s.agent == agent && s.started_at == started_at)
        .cloned()
}

fn focus(run_id: &str) -> &'static str {
    match session_window::activate(run_id) {
        Ok(()) => "activated",
        Err(FocusError::Flashed) => "flashed",
        Err(FocusError::Denied) => "failed",
        Err(FocusError::Unavailable | FocusError::Ambiguous) => "unavailable",
    }
}

#[tauri::command]
pub(crate) async fn return_to_session(
    app: AppHandle,
    agent: String,
    session_id: String,
    started_at: u64,
    target: Target,
) -> &'static str {
    tauri::async_runtime::spawn_blocking(move || {
        let shared = app.state::<Arc<Shared>>();
        let Some(session) = lookup(&shared, &agent, &session_id, started_at) else {
            return "unavailable";
        };
        SessionView::new(session).open(target)
    })
    .await
    .unwrap_or("failed")
}

#[tauri::command]
pub(crate) async fn return_to_task(app: AppHandle, run_id: String) -> &'static str {
    tauri::async_runtime::spawn_blocking(move || {
        let shared = app.state::<Arc<Shared>>();
        let linked = shared.hub.lock().is_ok_and(|h| h.has_terminal(&run_id));
        if linked {
            focus(&run_id)
        } else {
            "unavailable"
        }
    })
    .await
    .unwrap_or("failed")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Session {
        Session {
            agent: "codex".into(),
            id: "018c5e44-fca1-72df-b203-78bdf3ecdcfa".into(),
            action: "waiting".into(),
            status: "waiting".into(),
            source: "hook".into(),
            title: None,
            cwd: Some("D:/work/sample".into()),
            project: Some("sample".into()),
            updated_at: 8,
            started_at: 7,
            attention_until: 0,
            codex_thread_verified: false,
            terminal_run_id: None,
        }
    }

    #[test]
    fn only_verified_evidence_can_take_a_user_to_a_chat_or_window() {
        let mut s = sample();
        let unverified = SessionView::resolve(s.clone(), |_| true, || true);
        assert_eq!(unverified.return_target, Some(Target::Folder));
        assert_eq!(unverified.open(Target::Codex), "unavailable");
        s.codex_thread_verified = true;
        assert_eq!(
            SessionView::resolve(s.clone(), |_| false, || true).return_target,
            Some(Target::Codex)
        );
        assert_eq!(
            SessionView::resolve(s.clone(), |_| false, || false).return_target,
            Some(Target::Folder)
        );
        s.terminal_run_id = Some("private-run".into());
        let linked = SessionView::resolve(s.clone(), |id| id == "private-run", || true);
        assert_eq!(linked.return_target, Some(Target::Terminal));
        let json = serde_json::to_value(linked).unwrap();
        assert_eq!(json["return_target"], "terminal");
        assert_eq!(json["can_open_codex"], true);
        assert_eq!(json["can_open_folder"], true);
        assert!(
            json.get("terminal_run_id").is_none() && json.get("codex_thread_verified").is_none()
        );
        let expired = SessionView::resolve(s.clone(), |_| false, || true);
        assert_eq!(expired.return_target, Some(Target::Codex));
        assert_eq!(expired.open(Target::Terminal), "unavailable");
        s.agent = "claude".into();
        s.cwd = Some(r"\\server\share".into());
        assert_eq!(
            SessionView::resolve(s, |_| true, || true).return_target,
            None
        );
    }

    #[test]
    fn stale_or_cross_agent_clicks_never_resolve_to_a_replacement_session() {
        let shared = Shared::new();
        let s = sample();
        let key = format!("codex:{}", s.id);
        shared.agents.lock().unwrap().insert(key.clone(), s.clone());
        assert!(lookup(&shared, "codex", &s.id, 7).is_some());
        assert!(lookup(&shared, "claude", &s.id, 7).is_none());
        assert!(lookup(&shared, "codex", &s.id, 6).is_none());
        shared.agents.lock().unwrap().remove(&key);
        assert!(lookup(&shared, "codex", &s.id, 7).is_none());
    }
}
