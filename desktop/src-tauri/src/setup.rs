//! Agent wiring. Both Codex and Claude Code are now observed automatically by
//! tailing their session transcripts (see `observer.rs`), so this module no
//! longer installs any hooks. It only *cleans up* any hook configuration the
//! app may have written in earlier versions, keeping the user's configs tidy.

use std::fs;
use std::path::Path;

use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::server::PORT;
use crate::state::now_ms;

const CODEX_MARKER: &str = "# === dynamic-island (codex hooks) — managed block ===";

#[derive(Serialize)]
pub struct ConnectReport {
    pub claude_path: Option<String>,
    pub codex_path: Option<String>,
    pub cli_path: String,
    pub server_url: String,
    pub errors: Vec<String>,
}

pub fn connect_agents(app: &AppHandle) -> Result<ConnectReport, String> {
    let server_url = format!("http://127.0.0.1:{PORT}/hook/claude");
    let cli_path = resolve_island_cli(app);

    let mut errors = Vec::new();

    let claude_path = match connect_claude(&server_url) {
        Ok(p) => Some(p),
        Err(e) => {
            errors.push(format!("Claude Code: {e}"));
            None
        }
    };

    let codex_path = match connect_codex(&cli_path) {
        Ok(p) => Some(p),
        Err(e) => {
            errors.push(format!("Codex: {e}"));
            None
        }
    };

    Ok(ConnectReport {
        claude_path,
        codex_path,
        cli_path,
        server_url,
        errors,
    })
}

/// Claude Code is observed automatically by tailing its session transcripts
/// (see `observer.rs`), so we no longer write any hook configuration. We keep
/// the local HTTP receiver alive (`/hook/claude`) purely so that any hooks a
/// user added themselves still work — but the app installs nothing.
fn connect_claude(_url: &str) -> Result<String, String> {
    Ok("automatic (session-log observation)".to_string())
}

/// Codex is observed automatically by tailing its session transcripts (see
/// `observer.rs`). Command hooks are intentionally *not* installed: they are
/// experimental and flaky on Windows (they spawn via a shell and surface as
/// "hook exited with code 1" in the Codex TUI). This routine therefore only
/// removes any managed block we previously wrote, keeping the user's config
/// clean and idempotent.
fn connect_codex(_cli_path: &str) -> Result<String, String> {
    let home = dirs::home_dir().ok_or("could not locate home directory")?;
    let dir = home.join(".codex");
    let path = dir.join("config.toml");
    if !path.exists() {
        return Ok("automatic (no config.toml yet)".to_string());
    }

    let original = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    if !original.contains(CODEX_MARKER) {
        // Nothing of ours to clean up; observer already covers Codex.
        return Ok(format!("{} (automatic observation)", path.display()));
    }

    backup(&path)?;
    let base = original
        .split_once(CODEX_MARKER)
        .map(|(before, _)| before.trim_end().to_string())
        .unwrap_or(original);
    let mut out = base;
    out.push('\n');
    fs::write(&path, out).map_err(|e| e.to_string())?;
    Ok(format!("{} (hooks removed — automatic observation)", path.display()))
}

fn resolve_island_cli(app: &AppHandle) -> String {
    // Next to the main executable (true in dev via the shared target dir, and in
    // an installed app where the sidecar/resource lands beside the exe).
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for candidate in [dir.join("island-cli.exe"), dir.join("island-cli")] {
                if candidate.exists() {
                    return candidate.display().to_string();
                }
            }
        }
    }
    // Bundled resource directory.
    if let Ok(res) = app.path().resource_dir() {
        for candidate in [
            res.join("island-cli.exe"),
            res.join("binaries").join("island-cli.exe"),
        ] {
            if candidate.exists() {
                return candidate.display().to_string();
            }
        }
    }
    "island-cli.exe".to_string()
}

fn backup(path: &Path) -> Result<(), String> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "config".into());
    let bak = path.with_file_name(format!("{name}.island-backup-{}", now_ms()));
    fs::copy(path, &bak).map_err(|e| e.to_string())?;
    Ok(())
}
