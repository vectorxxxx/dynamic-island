use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::sync::Mutex;

use serde::Serialize;

/// One agent session (a single Codex, Claude Code or Antigravity conversation).
#[derive(Clone, Serialize)]
pub struct Session {
    pub id: String,
    /// "claude" | "codex" | "antigravity"
    pub agent: String,
    /// "idle" | "working" | "waiting" | "error" | "done"
    pub status: String,
    /// Human-friendly description of what the agent is doing.
    pub action: String,
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub project: Option<String>,
    pub updated_at: u64,
    pub started_at: u64,
    /// "hook" | "log" — where the latest status came from (debug/telemetry).
    #[serde(default)]
    pub source: String,
    /// Epoch ms until which an attention status (waiting/error) set by a precise
    /// hook should not be downgraded by the (less precise) log observer.
    #[serde(skip)]
    pub attention_until: u64,
    /// Verified by the local transcript observer, never by an incoming Hook.
    #[serde(skip)]
    pub codex_thread_verified: bool,
    /// Private association resolved from the child process's Hook credential.
    #[serde(skip)]
    pub terminal_run_id: Option<String>,
}

/// The visible island bounds, reported by the frontend in CSS pixels relative
/// to the window's top-left corner. Used for cursor hit-testing / click-through.
#[derive(Clone, Copy, Default, serde::Deserialize)]
pub struct HitRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Copy)]
pub struct HitRegions {
    pub island: HitRect,
    pub banner: Option<HitRect>,
    pub satellite: Option<HitRect>,
}

/// Commands sent to the media worker thread.
#[derive(Clone, Copy, Debug)]
pub enum MediaCmd {
    Toggle,
    Play,
    Pause,
    Next,
    Prev,
    Refresh,
    Snapshot,
}

/// Now-playing snapshot pushed to the frontend.
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "MediaSnapshot"))]
#[derive(Clone, Serialize, Default, PartialEq)]
pub struct MediaInfo {
    pub has_media: bool,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub can_next: bool,
    pub can_prev: bool,
    pub source: String,
    // Stable key (title|artist) used by the frontend to pair art with track.
    pub track_key: String,
}

/// Process-wide shared state, managed by Tauri and cloned (via Arc) into worker
/// threads.
pub struct Shared {
    pub selection: crate::selection::SelectionState,
    pub palette: crate::palette::PaletteState,
    pub clipboard: Mutex<crate::clipboard::ClipboardState>,
    pub hub: Mutex<crate::hub::HubState>,
    pub inventory: Mutex<crate::agent_inventory::Inventory>,
    pub monitor_mask: std::sync::atomic::AtomicU8,
    pub agents: Mutex<HashMap<String, Session>>,
    pub hit_rect: Mutex<Option<HitRegions>>,
    #[cfg(windows)]
    pub(crate) cursor_monitor: Mutex<crate::window::MonitorDwell>,
    pub media_tx: Mutex<Option<std::sync::Arc<Sender<MediaCmd>>>>,
}

impl Shared {
    pub fn new() -> Self {
        Self {
            selection: Default::default(),
            palette: Default::default(),
            clipboard: Mutex::default(),
            hub: Mutex::new(crate::hub::HubState::new()),
            inventory: Mutex::default(),
            monitor_mask: std::sync::atomic::AtomicU8::new(7),
            agents: Mutex::new(HashMap::new()),
            hit_rect: Mutex::new(None),
            #[cfg(windows)]
            cursor_monitor: Mutex::default(),
            media_tx: Mutex::new(None),
        }
    }
}

/// Current epoch time in milliseconds.
pub fn now_ms() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
