//! Zero-config agent observation.
//!
//! Instead of relying solely on hooks (which require the user to edit their
//! config and restart sessions), we *watch the session transcript files* that
//! Codex, Claude Code and Antigravity already write live to disk:
//!
//!   * Codex:  ~/.codex/sessions/YYYY/MM/DD/rollout-<ts>-<uuid>.jsonl
//!   * Antigravity: ~/.gemini/antigravity*/brain/<id>/.system_generated/logs/transcript.jsonl
//!   * Claude: ~/.claude/projects/<encoded-cwd>/<session-uuid>.jsonl
//!
//! These files can grow to gigabytes, so we never read them whole — we stat for
//! size changes, read a small head (for the working dir) once, and tail the last
//! ~16 KB to figure out the most recent action. This gives an always-on
//! green/working/idle signal with no setup. Hooks remain layered on top for the
//! precise "waiting for input / error" states that logs can't reliably express
//! (see `agents.rs`, which holds those via `attention_until`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::Value;
use tauri::AppHandle;

use crate::agents;
use crate::state::{now_ms, Session, Shared};

const TURN_TIMEOUT_MS: u64 = 30 * 60 * 1000;
const MAX_CANDIDATES: usize = 4096;
const PROBE_COUNT: usize = 32;
const POLL: Duration = Duration::from_millis(1500);
/// Files touched within this window are considered "live" and get tailed.
const ACTIVE_SECS: u64 = 90;
/// Silent active Codex turns wait for a response. Other working sessions idle.
const IDLE_AFTER_SECS: u64 = 60;
const CACHE_MS: u64 = 600_000;
/// Drop log-sourced sessions that have been quiet this long.
const DROP_AFTER_MS: u64 = 5 * 60 * 1000;
const TAIL_BYTES: u64 = 16 * 1024;
const HEAD_BYTES: u64 = 1024 * 1024;

#[derive(Default, Clone)]
struct LogHead {
    cwd: Option<String>,
    title: Option<String>,
    codex_thread_verified: bool,
    incomplete: bool,
}

/// Per-file cache so we only resolve the working dir and thread identity once.
#[derive(Default, Clone)]
struct FileMeta {
    last_activity_at: u64,
    event_at: u64,
    turn_active: bool,
    last_action: Option<(&'static str, String)>,
    attempts: u8,
    len: Option<u64>,
    modified: Option<SystemTime>,
    created: Option<SystemTime>,
    head: LogHead,
    started_at: u64,
}

pub fn start(app: AppHandle, shared: Arc<Shared>) {
    std::thread::Builder::new()
        .name("agent-observer".into())
        .spawn(move || run(app, shared))
        .expect("failed to spawn agent observer");
}

fn run(app: AppHandle, shared: Arc<Shared>) {
    let home = match dirs::home_dir() {
        Some(h) => h,
        None => return,
    };
    let codex_root = home.join(".codex").join("sessions");
    let claude_root = home.join(".claude").join("projects");
    let gemini = home.join(".gemini");
    let mut cache: HashMap<PathBuf, FileMeta> = HashMap::new();

    let mut sizes = BTreeMap::new();
    let mut index = TitleIndex::default();
    let index_path = home.join(".codex/session_index.jsonl");
    let brains = ["antigravity", "antigravity-cli", "antigravity-ide"]
        .map(|product| gemini.join(product).join("brain"));
    let roots = [
        &codex_root,
        &claude_root,
        &brains[0],
        &brains[1],
        &brains[2],
    ];
    let kinds = ["codex", "claude", "antigravity", "antigravity", "antigravity"];
    let mut present = [false; 5];
    let mut changes = None;
    let mut enabled = [false; 5];
    use crate::log_changes::Batch;
    use std::time::Instant;
    const RECONCILE: Duration = Duration::from_secs(10);
    let mut batch = Batch {
        rescan: true,
        ..Default::default()
    };
    let mut next_scan = Instant::now();
    let mut next_tick = next_scan;
    loop {
        let clock = Instant::now();
        let now = now_ms();
        let tick = clock >= next_tick;
        if tick {
            let selected = kinds.map(|kind| shared.monitors(kind));
            if selected != enabled {
                enabled = selected;
                cache.retain(|path, _| roots.iter().zip(enabled).any(|(root, on)| on && path.starts_with(root)));
                if !enabled[0] {
                    index = TitleIndex::default();
                    sizes.clear();
                }
                batch.broken = true;
            }
            let current = std::array::from_fn(|i| enabled[i] && roots[i].is_dir());
            if current != present || changes.is_none() {
                present = current;
                batch.broken = true;
            }
        }
        if batch.broken {
            let watch_paths: Vec<_> = roots.iter().zip(present)
                .filter_map(|(root, exists)| exists.then_some(root.as_path())).collect();
            changes = if watch_paths.is_empty() { None } else {
                crate::log_changes::Changes::new(&watch_paths)
            };
            batch.rescan = true;
        }
        if tick || batch.rescan {
            if shared.monitors("codex") { index.refresh(&index_path); }
            next_tick = clock + POLL;
        }
        let mut changed = tick && crate::agent_inventory::poll(&shared, now);
        if batch.rescan || clock >= next_scan {
            changed |= poll_once(
                &shared,
                &mut cache,
                &mut sizes,
                &index,
                &codex_root,
                &claude_root,
                &gemini,
                now,
            );
            next_scan = clock + RECONCILE;
        } else if tick {
            // Metadata-only insurance for open files whose last-write event is delayed.
            changed |= update_sessions(
                &shared,
                &mut cache,
                &index,
                &codex_root,
                &gemini,
                now,
                HashSet::new(),
                true,
            );
        }
        for path in batch.paths {
            let Some(agent) = transcript_agent(&path, &codex_root, &claude_root, &gemini) else {
                continue;
            };
            if agent == "codex" {
                restore_baseline(&path, &mut cache, &sizes, now);
            }
            changed |= process(&shared, &mut cache, &index, &path, agent, now);
            if agent == "codex" {
                if let Some(len) = cache.get(&path).and_then(|entry| entry.len) {
                    sizes.insert(path, len);
                    if sizes.len() > MAX_CANDIDATES {
                        sizes.pop_first();
                    }
                } else {
                    sizes.remove(&path);
                }
            }
        }
        if changed {
            agents::emit_state(&shared, &app);
        }
        let remaining = next_tick
            .min(next_scan)
            .saturating_duration_since(Instant::now());
        batch = match &changes {
            Some(listener) => listener.wait(remaining),
            None => {
                std::thread::sleep(remaining);
                Batch {
                    rescan: true,
                    ..Default::default()
                }
            }
        };
    }
}

// Watchers are recursive. Only accept the same layouts as the discovery pass.
fn transcript_agent(
    path: &Path,
    codex: &Path,
    claude: &Path,
    gemini: &Path,
) -> Option<&'static str> {
    if path.extension()? != "jsonl" {
        return None;
    }
    if let Ok(rel) = path.strip_prefix(codex) {
        return (rel.components().count() == 4).then_some("codex");
    }
    if let Ok(rel) = path.strip_prefix(claude) {
        let n = rel.components().count();
        return (n == 2 || (n == 3 && rel.parent()?.ends_with("sessions"))).then_some("claude");
    }
    if let Ok(rel) = path.strip_prefix(gemini) {
        if matches!(
            rel.iter().next()?.to_str()?,
            "antigravity" | "antigravity-cli" | "antigravity-ide"
        ) && rel.components().count() == 6
            && antigravity_session_id(path).is_some()
        {
            return Some("antigravity");
        }
    }
    None
}

fn restore_baseline(
    path: &Path,
    cache: &mut HashMap<PathBuf, FileMeta>,
    sizes: &BTreeMap<PathBuf, u64>,
    now: u64,
) {
    if let Some(&len) = sizes.get(path) {
        cache.entry(path.to_owned()).or_insert_with(|| FileMeta {
            len: Some(len),
            started_at: now,
            ..Default::default()
        });
    }
}

fn poll_once(
    shared: &Arc<Shared>,
    cache: &mut HashMap<PathBuf, FileMeta>,
    sizes: &mut BTreeMap<PathBuf, u64>,
    index: &TitleIndex,
    codex_root: &Path,
    claude_root: &Path,
    gemini: &Path,
    now: u64,
) -> bool {
    let mut paths = HashSet::new();
    if shared.monitors("codex") {
        discover_codex(codex_root, sizes, cache, &mut paths, now);
    }
    if shared.monitors("claude") { paths.extend(recent_claude_files(claude_root)); }
    if shared.monitors("antigravity") { paths.extend(recent_antigravity_files(gemini)); }
    update_sessions(shared, cache, index, codex_root, gemini, now, paths, false)
}

fn update_sessions(
    shared: &Arc<Shared>,
    cache: &mut HashMap<PathBuf, FileMeta>,
    index: &TitleIndex,
    codex_root: &Path,
    gemini: &Path,
    now: u64,
    mut paths: HashSet<PathBuf>,
    active_only: bool,
) -> bool {
    let mut changed = false;
    paths.extend(
        cache
            .iter()
            .filter(|(_, f)| {
                !active_only
                    || f.turn_active
                    || now.saturating_sub(f.last_activity_at) <= ACTIVE_SECS * 1000
            })
            .map(|(p, _)| p.clone()),
    );
    for path in paths {
        let agent = if path.starts_with(codex_root) {
            "codex"
        } else if path.starts_with(gemini) {
            "antigravity"
        } else {
            "claude"
        };
        changed |= process(shared, cache, index, &path, agent, now);
    }
    cache.retain(|_, f| {
        now.saturating_sub(f.last_activity_at)
            <= if f.turn_active {
                TURN_TIMEOUT_MS
            } else {
                CACHE_MS
            }
    });
    // Drop stale log-sourced sessions.
    {
        let mut map = shared.agents.lock().unwrap();
        let before = map.len();
        map.retain(|_, s| !(s.source == "log" && now.saturating_sub(s.updated_at) > DROP_AFTER_MS));
        changed |= map.len() != before;
    }

    changed
}

/// Read one live transcript file and upsert its session.
fn process(
    shared: &Arc<Shared>,
    cache: &mut HashMap<PathBuf, FileMeta>,
    index: &TitleIndex,
    path: &Path,
    agent: &str,
    now: u64,
) -> bool {
    if !shared.monitors(agent) { return false; }
    let meta = match fs::metadata(path) {
        Ok(m) if m.is_file() => m,
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return false,
        _ => {
            cache.remove(path);
            if agent == "codex" {
                let key = format!("codex:{}", codex_session_id(path));
                if let Some(session) = shared.agents.lock().unwrap().get_mut(&key) {
                    return std::mem::take(&mut session.codex_thread_verified);
                }
            }
            return false;
        }
    };
    let mtime = meta
        .modified()
        .ok()
        .and_then(|m| m.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64)
        .min(now);
    let id = match agent {
        "codex" => codex_session_id(path),
        "antigravity" => antigravity_session_id(path).unwrap_or_default().to_owned(),
        _ => path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default(),
    };
    if id.is_empty() {
        return false;
    }

    let file_meta = cache.entry(path.to_owned()).or_insert_with(|| FileMeta {
        started_at: now,
        ..Default::default()
    });
    // NTFS may defer mtime updates until the writer closes its handle.
    let modified = meta.modified().ok();
    // A rotation or equal-sized rewrite may replace the entire previous turn.
    // Preserve the session key, but do not carry the old title or terminal state.
    let created = meta.created().ok();
    let recreated = file_meta.created.is_some() && file_meta.created != created;
    let rewritten = file_meta.len.is_some_and(|n| {
        n > meta.len()
            || (n == meta.len() && file_meta.modified.is_some() && file_meta.modified != modified)
    });
    if recreated || rewritten {
        *file_meta = FileMeta {
            started_at: now,
            last_activity_at: now,
            ..Default::default()
        };
    }
    file_meta.modified = modified;
    file_meta.created = created;
    let prev = file_meta.len.replace(meta.len());
    if prev.is_some_and(|len| len != meta.len()) {
        file_meta.last_activity_at = now;
    }
    let codex = agent == "codex";
    let unchanged = prev == Some(meta.len());
    if !codex || !unchanged {
        file_meta.last_activity_at = file_meta.last_activity_at.max(mtime);
    }
    if unchanged
        && !file_meta.turn_active
        && now.saturating_sub(file_meta.last_activity_at) > ACTIVE_SECS * 1000
    {
        return false;
    }
    let mut retry_header = false;
    if !unchanged {
        let mut tail = read_tail(path, TAIL_BYTES);
        if tail.is_empty() && meta.len() != 0 {
            // Sharing violations during replacement must not poison the length cache.
            file_meta.len = None;
            file_meta.last_activity_at = now;
            return false;
        }
        if codex {
            // If Codex is still writing a large first record, don't re-read its
            // growing prefix on every filesystem event or spend all six attempts.
            retry_header = file_meta.head.incomplete
                && (tail.contains('\n') || tail.trim_end().ends_with('}'));
            let mut action = parse_codex_tail(&tail);
            // A large final record can hide the lifecycle transition preceding it.
            if action.is_none() && meta.len() > TAIL_BYTES {
                tail = read_tail(path, 4 * TAIL_BYTES);
                action = parse_codex_tail(&tail);
            }
            if let Some(a) = action {
                file_meta.turn_active = matches!(a.0, "working" | "waiting");
                file_meta.last_action = Some(a);
            }
        } else {
            file_meta.last_action = Some(if agent == "antigravity" {
                parse_antigravity_tail(&tail)
            } else {
                parse_claude_tail(&tail)
            });
        }
        let time_key = if agent == "antigravity" {
            "created_at"
        } else {
            "timestamp"
        };
        if let Some(ts) =
            last_json_lines(&tail).find_map(|v| crate::hub::log_timestamp_ms(v[time_key].as_str()?))
        {
            file_meta.event_at = file_meta.event_at.max(ts.min(now));
        }
        file_meta.last_activity_at = file_meta.last_activity_at.max(file_meta.event_at);
    }
    let elapsed = now.saturating_sub(file_meta.last_activity_at);
    let timed_out = file_meta.turn_active && elapsed > TURN_TIMEOUT_MS;
    if timed_out {
        file_meta.turn_active = false;
    }
    if elapsed > ACTIVE_SECS * 1000 && !file_meta.turn_active && !(timed_out && prev.is_some()) {
        return false;
    }
    let indexed = if agent == "codex" {
        index.names.get(&id)
    } else {
        None
    };
    let needs_head = if file_meta.head.incomplete {
        retry_header
    } else {
        file_meta.attempts < 6
            && ((agent != "antigravity" && file_meta.head.cwd.is_none())
                || (indexed.is_none() && file_meta.head.title.is_none()))
    };
    if !unchanged && needs_head {
        let mut head = read_metadata(path, agent);
        head.cwd = head.cwd.or(file_meta.head.cwd.take());
        head.title = head.title.or(file_meta.head.title.take());
        file_meta.attempts += u8::from(!head.incomplete);
        file_meta.head = head;
    }
    let mut head = file_meta.head.clone();
    if let Some(name) = indexed {
        head.title = Some(name.clone());
    }
    let started_at = file_meta.started_at;

    let (mut status, mut action) = file_meta
        .last_action
        .clone()
        .unwrap_or_else(|| ("working", "工作中…".into()));

    // Quiet-but-recent files: the agent finished its burst and is now idle.
    if timed_out {
        status = "idle";
        action = "已超时".into();
    } else if file_meta.turn_active && status == "working" && elapsed > IDLE_AFTER_SECS * 1000 {
        action = "等待响应".into();
    } else if status == "working" && elapsed > IDLE_AFTER_SECS * 1000 {
        status = "idle";
        action = "已空闲".into();
    }

    upsert(shared, agent, &id, status, action, head, started_at, now)
}

fn upsert(
    shared: &Arc<Shared>,
    agent: &str,
    id: &str,
    status: &str,
    action: String,
    head: LogHead,
    started_at: u64,
    now: u64,
) -> bool {
    let key = format!("{agent}:{id}");
    let LogHead {
        cwd,
        title,
        codex_thread_verified,
        ..
    } = head;
    let project = agents::project_from_cwd(cwd.as_deref());
    let mut map = shared.agents.lock().unwrap();
    if !shared.monitors(agent) { return false; }
    let new_session = !map.contains_key(&key);
    let entry = map.entry(key).or_insert_with(|| Session {
        id: id.to_string(),
        agent: agent.to_string(),
        status: status.to_string(),
        action: action.clone(),
        cwd: cwd.clone(),
        title: None,
        project: project.clone(),
        updated_at: now,
        started_at,
        source: "log".into(),
        codex_thread_verified,
        terminal_run_id: None,
        attention_until: 0,
    });

    // The transcript starts with the initial request; a hook may have a newer title.
    let title = title.filter(|_| agent != "antigravity" || entry.title.is_none());
    let metadata_changed = new_session
        || entry.codex_thread_verified != codex_thread_verified
        || (title.is_some() && entry.title != title)
        || (cwd.is_some() && entry.cwd != cwd);
    entry.codex_thread_verified = codex_thread_verified;
    if title.is_some() {
        entry.title = title;
    }
    if cwd.is_some() {
        entry.cwd = cwd;
        entry.project = project;
    }
    // Preserve precise hook status while publishing metadata.
    if now < entry.attention_until && matches!(status, "working" | "idle") {
        return metadata_changed;
    }
    let changed = metadata_changed || entry.status != status || entry.action != action;
    entry.status = status.into();
    entry.action = action;
    entry.source = "log".into();
    // Keep idle/unchanged sessions from floating to the top forever.
    if changed || matches!(status, "working" | "waiting" | "done") {
        entry.updated_at = now;
    }
    changed
}

// ----------------------------------------------------------------------------
// File discovery (bounded so we never stat thousands of entries per tick)
// ----------------------------------------------------------------------------

const TRANSCRIPT: &str = ".system_generated/logs/transcript.jsonl";

fn antigravity_session_id(path: &Path) -> Option<&str> {
    let dir = path.ancestors().nth(3)?;
    if !path.ends_with(TRANSCRIPT) || dir.parent()?.file_name()? != "brain" {
        return None;
    }
    dir.file_name()?.to_str()
}

fn recent_antigravity_files(gemini: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for product in ["antigravity", "antigravity-cli", "antigravity-ide"] {
        let Ok(entries) = fs::read_dir(gemini.join(product).join("brain")) else {
            continue;
        };
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let path = entry.path().join(TRANSCRIPT);
            if fs::metadata(&path).is_ok_and(|m| {
                m.is_file()
                    && m.modified()
                        .is_ok_and(|t| t.elapsed().unwrap_or_default().as_secs() <= ACTIVE_SECS)
            }) {
                files.push(path);
            }
        }
    }
    files
}

/// Codex stores by YYYY/MM/DD; names sort chronologically, so we descend into
/// the latest couple of dirs at each level instead of walking everything.
// Keep size baselines independently of the shorter-lived session cache.
fn discover_codex(
    root: &Path,
    sizes: &mut BTreeMap<PathBuf, u64>,
    cache: &mut HashMap<PathBuf, FileMeta>,
    paths: &mut HashSet<PathBuf>,
    now: u64,
) {
    let mut next = BTreeMap::new();
    for year in top_subdirs(root, 2) {
        for month in top_subdirs(&year, 2) {
            for day in top_subdirs(&month, 7) {
                let Ok(entries) = fs::read_dir(day) else {
                    continue;
                };
                for entry in entries.flatten() {
                    let path = entry.path();
                    if !path.extension().is_some_and(|e| e == "jsonl") {
                        continue;
                    }
                    let Ok(meta) = entry.metadata() else { continue };
                    if !meta.is_file() {
                        continue;
                    }
                    if meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                        .is_some_and(|d| {
                            now.saturating_sub(d.as_millis() as u64) <= ACTIVE_SECS * 1000
                        })
                    {
                        paths.insert(path.clone());
                    }
                    if let Some(&old) = sizes.get(&path) {
                        if meta.len() > old {
                            paths.insert(path.clone());
                            cache.entry(path.clone()).or_insert_with(|| FileMeta {
                                len: Some(old),
                                started_at: now,
                                ..Default::default()
                            });
                        }
                    }
                    next.insert(path, meta.len());
                    if next.len() > MAX_CANDIDATES {
                        next.pop_first();
                    }
                }
            }
        }
    }
    // Only probe newly encountered files, newest rollout names first.
    for path in next.keys().rev().take(PROBE_COUNT) {
        if !sizes.contains_key(path) {
            paths.insert(path.clone());
        }
    }
    *sizes = next;
}

fn recent_claude_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let dirs = match fs::read_dir(root) {
        Ok(d) => d,
        Err(_) => return out,
    };
    for entry in dirs.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_recent_jsonl(&p, &mut out);
            // Some Claude versions nest under <project>/sessions/.
            collect_recent_jsonl(&p.join("sessions"), &mut out);
        }
    }
    out
}

/// Immediate subdirectories of `dir`, newest by name first, capped at `n`.
fn top_subdirs(dir: &Path, n: usize) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = match fs::read_dir(dir) {
        Ok(rd) => rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect(),
        Err(_) => return Vec::new(),
    };
    dirs.sort();
    dirs.reverse();
    dirs.truncate(n);
    dirs
}

fn collect_recent_jsonl(dir: &Path, out: &mut Vec<PathBuf>) {
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(_) => return,
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension().map(|e| e == "jsonl").unwrap_or(false) {
            let recent = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|m| SystemTime::now().duration_since(m).ok())
                .map(|d| d.as_secs() <= ACTIVE_SECS)
                .unwrap_or(false);
            if recent {
                out.push(p);
            }
        }
    }
}

// ----------------------------------------------------------------------------
// Reading helpers
// ----------------------------------------------------------------------------

fn read_tail(path: &Path, max: u64) -> String {
    let mut f = match File::open(path) {
        Ok(f) => f,
        Err(_) => return String::new(),
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(max);
    if f.seek(SeekFrom::Start(start)).is_err() {
        return String::new();
    }
    let mut buf = Vec::new();
    if f.take(max).read_to_end(&mut buf).is_err() {
        return String::new();
    }
    String::from_utf8_lossy(&buf).to_string()
}

/// Iterate complete JSON lines from newest to oldest.
fn last_json_lines(text: &str) -> impl Iterator<Item = Value> + '_ {
    text.lines()
        .rev()
        .filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
}

// Bound allocations even for malformed lines without a newline.
fn scan(
    mut reader: impl BufRead,
    lines: usize,
    mut visit: impl FnMut(Value) -> bool,
) -> std::io::Result<()> {
    const LIMIT: u64 = 512 * 1024;
    let mut buf = Vec::new();
    for _ in 0..lines {
        buf.clear();
        let n = (&mut reader).take(LIMIT + 1).read_until(b'\n', &mut buf)?;
        if n == 0 {
            break;
        }
        if n as u64 > LIMIT {
            if !buf.ends_with(b"\n") {
                reader.skip_until(b'\n')?;
            }
            continue;
        }
        if let Ok(v) = serde_json::from_slice(&buf) {
            if visit(v) {
                break;
            }
        }
    }
    Ok(())
}

#[derive(Default)]
struct TitleIndex {
    stamp: Option<(SystemTime, u64)>,
    names: HashMap<String, String>,
}
impl TitleIndex {
    fn refresh(&mut self, path: &Path) {
        let Ok(meta) = fs::metadata(path) else {
            *self = Self::default();
            return;
        };
        let Ok(time) = meta.modified() else { return };
        let stamp = Some((time, meta.len()));
        if stamp == self.stamp {
            return;
        }
        let Ok(file) = File::open(path) else { return };
        let mut names = HashMap::new();
        if scan(BufReader::new(file.take(meta.len())), usize::MAX, |v| {
            if let Some(id) = v["id"].as_str().filter(|s| s.len() <= 128) {
                if let Some(name) = ["thread_name", "title"]
                    .iter()
                    .find_map(|k| clean_title(v[*k].as_str()?))
                {
                    names.insert(id.to_owned(), name);
                }
            }
            false
        })
        .is_ok()
        {
            self.names = names;
            self.stamp = stamp;
        }
    }
}

fn clean_title(text: &str) -> Option<String> {
    let mut text = text
        .split_once("[本次具体任务]")
        .map_or(text, |(_, body)| body)
        .to_owned();
    for tag in [
        "environment_context",
        "INSTRUCTIONS",
        "system-reminder",
        "ide_opened_file",
        "ide_selection",
        "local-command-caveat",
    ] {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        while let Some(start) = text.find(&open) {
            let end = text[start..]
                .find(&close)
                .map_or(text.len(), |i| start + i + close.len());
            text.replace_range(start..end, " ");
        }
    }
    for tag in [
        "<USER_REQUEST>",
        "</USER_REQUEST>",
        "<user_request>",
        "</user_request>",
    ] {
        text = text.replace(tag, " ");
    }
    let title = text
        .lines()
        .map(str::trim)
        .filter(|l| {
            !l.starts_with("# AGENTS.md")
                && !l.starts_with("</")
                && !l.starts_with("[预设模板规范")
                && !l.starts_with("【本次回复语言")
                && *l != "[本次具体任务]"
        })
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ");
    (!title.is_empty()).then(|| trunc(&title, 42))
}

fn content_text(v: &Value) -> Option<String> {
    if let Some(s) = v.as_str() {
        return Some(s.into());
    }
    Some(
        v.as_array()?
            .iter()
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

fn antigravity_title(content: &str) -> Option<String> {
    if let Some((request, _)) = content
        .split_once("<USER_REQUEST>")
        .and_then(|(_, rest)| rest.split_once("</USER_REQUEST>"))
    {
        return clean_title(request);
    }
    let mut text = content.to_owned();
    for tag in [
        "ADDITIONAL_METADATA",
        "METADATA",
        "environment_context",
        "system-reminder",
        "INSTRUCTIONS",
    ] {
        let close = format!("</{tag}>");
        while let Some(start) = text.find(&format!("<{tag}>")) {
            let end = text[start..]
                .find(&close)
                .map_or(text.len(), |i| start + i + close.len());
            text.replace_range(start..end, " ");
        }
    }
    text.lines().find_map(clean_title)
}

fn verified_codex_thread(path: &Path, record: &Value) -> bool {
    let payload = &record["payload"];
    let Some(id) = payload["id"].as_str() else {
        return false;
    };
    record["type"] == "session_meta"
        && payload["source"] != "subagent"
        && payload["source"].get("subagent").is_none()
        && crate::session_destinations::valid_thread_id(id)
        && path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|name| {
                name.starts_with("rollout-") && name.ends_with(&format!("-{id}.jsonl"))
            })
}

fn read_metadata(path: &Path, agent: &str) -> LogHead {
    let (mut cwd, mut title) = (None, None);
    let mut head = LogHead::default();
    if let Ok(file) = File::open(path) {
        let mut visit = |v: Value| {
            if agent == "antigravity" {
                if v["type"] != "USER_INPUT" {
                    return false;
                }
                title = v["content"].as_str().and_then(antigravity_title);
                return true;
            }
            let p = &v["payload"];
            if cwd.is_none() {
                cwd = p["cwd"]
                    .as_str()
                    .or_else(|| v["cwd"].as_str())
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned);
            }
            if title.is_none() {
                let content = match (agent, v["type"].as_str(), p["type"].as_str()) {
                    ("codex", Some("event_msg"), Some("user_message")) => &p["message"],
                    ("codex", Some("response_item"), Some("message")) if p["role"] == "user" => {
                        &p["content"]
                    }
                    ("claude", Some("user"), _) if v["isMeta"] != true => &v["message"]["content"],
                    _ => &Value::Null,
                };
                title = content_text(content).and_then(|s| clean_title(&s));
            }
            cwd.is_some() && title.is_some()
        };
        let mut reader = BufReader::new(file.take(HEAD_BYTES));
        let mut remaining = 32;
        if agent == "codex" {
            // Only the first physical record can establish a thread identity.
            // A later pasted session_meta must never repair an invalid header.
            let mut line = Vec::new();
            if reader.read_until(b'\n', &mut line).is_err() {
                return head;
            }
            remaining -= 1;
            match serde_json::from_slice(&line) {
                Ok(v) => {
                    head.codex_thread_verified = verified_codex_thread(path, &v);
                    visit(v);
                }
                Err(err) => {
                    head.incomplete =
                        err.is_eof() && !line.ends_with(b"\n") && line.len() < HEAD_BYTES as usize;
                }
            }
        }
        let _ = scan(reader, remaining, visit);
    }
    head.cwd = cwd;
    head.title = title;
    head
}

/// `rollout-2026-03-31T22-18-46-<uuid>.jsonl` → the trailing uuid, which matches
/// the session id Codex reports to hooks.
fn codex_session_id(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let parts: Vec<&str> = stem.split('-').collect();
    if parts.len() >= 5 {
        parts[parts.len() - 5..].join("-")
    } else {
        stem
    }
}

// ----------------------------------------------------------------------------
// Status derivation
// ----------------------------------------------------------------------------

fn summary(label: &str, text: Option<&str>) -> String {
    let line = text.and_then(|s| {
        s.lines()
            .rev()
            .map(str::trim)
            .find(|l| l.chars().any(char::is_alphanumeric))
    });
    match line {
        Some(s) => format!("{label} · {}", trunc(s, 44)),
        None => format!("{label}…"),
    }
}

fn parse_codex_tail(tail: &str) -> Option<(&'static str, String)> {
    last_json_lines(tail).find_map(codex_action)
}
fn codex_action(v: Value) -> Option<(&'static str, String)> {
    let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
    let payload = v.get("payload");
    let pty = payload
        .and_then(|p| p.get("type"))
        .and_then(|t| t.as_str())
        .unwrap_or("");
    let p = &v["payload"];
    match (ty, pty) {
        ("event_msg", "user_message") => return Some(("working", "思考中…".into())),
        ("event_msg", "reasoning" | "agent_reasoning" | "agent_reasoning_delta")
        | ("response_item", "reasoning") => {
            let text = content_text(&p["summary"]);
            return Some(("working", summary("思考中", text.as_deref())));
        }
        ("event_msg", "agent_message" | "agent_message_delta") => {
            return Some((
                "working",
                summary(
                    "回复中",
                    p["message"]
                        .as_str()
                        .or_else(|| p["delta"].as_str())
                        .or_else(|| p["text"].as_str()),
                ),
            ))
        }
        ("response_item", "message") if p["role"] == "assistant" => {
            return Some((
                "working",
                summary("回复中", content_text(&p["content"]).as_deref()),
            ))
        }
        ("response_item", "message") if p["role"] == "user" => {
            return Some(("working", "思考中…".into()))
        }
        ("response_item", "web_search_call") => return Some(("working", "浏览网页".into())),
        ("event_msg", "task_started") => return Some(("working", "工作中…".into())),
        ("event_msg", "task_complete") => return Some(("done", "已完成".into())),
        ("event_msg", "error") => {
            let m = payload
                .and_then(|p| p.get("message"))
                .and_then(|m| m.as_str())
                .unwrap_or("出错");
            return Some(("error", trunc(m, 60)));
        }
        ("event_msg", "turn_aborted") => return Some(("idle", "已停止".into())),
        ("event_msg", "exec_command_begin") | ("response_item", "exec_command_begin") => {
            if let Some(cmd) = exec_command(payload) {
                return Some(("working", agents::command_label(&cmd)));
            }
            return Some(("working", "运行命令".into()));
        }
        ("response_item", "function_call") | ("response_item", "custom_tool_call") => {
            let name = payload
                .and_then(|p| p.get("name"))
                .and_then(|n| n.as_str())
                .unwrap_or("Tool");
            // A blocking question is actionable even without optional CLI Hooks.
            // Asynchronous requests must not turn an active conversation into a wait.
            if name == "request_user_input" {
                return Some(("waiting", "等待输入".into()));
            }
            return Some((
                "working",
                agents::describe_tool(Some(name), payload.and_then(parse_args).as_ref()),
            ));
        }
        ("response_item", "function_call_output" | "custom_tool_call_output") => {
            return Some(("working", "处理结果中…".into()))
        }
        _ => return None,
    }
}
/// Codex tool-call arguments arrive as a JSON *string*; parse it so the shared
/// `describe_tool` can pull out file paths / commands.
fn parse_args(payload: &Value) -> Option<Value> {
    payload
        .get("arguments")
        .and_then(|a| a.as_str())
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .or_else(|| payload.get("arguments").cloned())
        .or_else(|| payload.get("input").cloned())
}

fn exec_command(payload: Option<&Value>) -> Option<String> {
    let p = payload?;
    if let Some(s) = p.get("command").and_then(|c| c.as_str()) {
        return Some(s.to_string());
    }
    if let Some(arr) = p.get("command").and_then(|c| c.as_array()) {
        let parts: Vec<String> = arr
            .iter()
            .filter_map(|x| x.as_str().map(|s| s.to_string()))
            .collect();
        if !parts.is_empty() {
            return Some(parts.join(" "));
        }
    }
    None
}

fn parse_claude_tail(tail: &str) -> (&'static str, String) {
    for v in last_json_lines(tail) {
        let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        match ty {
            "user" => return ("working", "思考中…".into()),
            "assistant" => {
                let content = v
                    .get("message")
                    .and_then(|m| m.get("content"))
                    .and_then(|c| c.as_array());
                if let Some(blocks) = content {
                    for b in blocks {
                        if b.get("type").and_then(|t| t.as_str()) == Some("tool_use") {
                            let name = b.get("name").and_then(|n| n.as_str());
                            return ("working", agents::describe_tool(name, b.get("input")));
                        }
                    }
                }
                return ("working", "回复中…".into());
            }
            // Older flat shape.
            "tool_use" => {
                let name = v
                    .get("toolName")
                    .or_else(|| v.get("name"))
                    .and_then(|n| n.as_str());
                return (
                    "working",
                    agents::describe_tool(name, v.get("toolInput").or_else(|| v.get("input"))),
                );
            }
            _ => continue,
        }
    }
    ("working", "工作中…".into())
}

fn parse_antigravity_tail(tail: &str) -> (&'static str, String) {
    let v = last_json_lines(tail).next().unwrap_or_default();
    let has_text = |key: &str| v[key].as_str().is_some_and(|s| !s.trim().is_empty());
    let action = match v["type"].as_str() {
        Some("USER_INPUT") => "思考中…".into(),
        Some("PLANNER_RESPONSE") => {
            if let Some(calls) = v["tool_calls"].as_array().filter(|a| !a.is_empty()) {
                let name = calls.iter().find_map(|call| {
                    call["name"]
                        .as_str()
                        .map(str::trim)
                        .filter(|n| !n.is_empty())
                });
                let label = agents::describe_tool(name, None);
                if label == "工作中…" {
                    name.map(|n| trunc(n, 42))
                        .unwrap_or_else(|| "调用工具…".into())
                } else {
                    label
                }
            } else if has_text("thinking") && !has_text("content") {
                "思考中…".into()
            } else {
                "回复中…".into()
            }
        }
        Some("GENERIC") if v["status"] == "INVALID" || has_text("error") => "工具失败".into(),
        Some("GENERIC") => "处理结果…".into(),
        Some("SYSTEM_MESSAGE") => "处理消息…".into(),
        _ => "工作中…".into(),
    };
    ("working", action)
}

fn trunc(s: &str, max: usize) -> String {
    let s = s.trim();
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        s.to_string()
    } else {
        let cut: String = chars.into_iter().take(max.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("island-{}-{name}.jsonl", std::process::id()))
    }

    #[test]
    fn antigravity_discovery_and_idle() {
        let root = temp("antigravity");
        fs::create_dir(&root).unwrap();
        let write = |id: &str| {
            let path = root.join(id).join(TRANSCRIPT);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, format!("{}\n{}\n",json!({"type":"USER_INPUT","content":"<USER_REQUEST>标题</USER_REQUEST>"}),json!({"type":"PLANNER_RESPONSE","created_at":"2026-01-01T00:00:00Z","content":"ok"}))).unwrap();
            path
        };
        let a = write("antigravity/brain/a");
        let b = write("antigravity-cli/brain/b");
        let deep = write("antigravity/brain/a/sub");
        let old = write("antigravity/brain/old");
        File::options()
            .write(true)
            .open(old)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(120))
            .unwrap();
        assert_eq!(recent_antigravity_files(&root), [a.clone(), b.clone()]);
        assert_eq!(antigravity_session_id(&a), Some("a"));
        assert_eq!(antigravity_session_id(&b), Some("b"));
        assert_eq!(antigravity_session_id(&deep), None);
        let ide = write("antigravity-ide/brain/c");
        assert!(recent_antigravity_files(&root).contains(&ide));
        let shared = Arc::new(Shared::new());
        let mut cache = HashMap::new();
        let now = now_ms();
        for (offset, status) in [(0, "working"), (61_000, "idle")] {
            assert!(process(
                &shared,
                &mut cache,
                &TitleIndex::default(),
                &a,
                "antigravity",
                now + offset
            ));
            let map = shared.agents.lock().unwrap();
            assert_eq!(map["antigravity:a"].status, status);
            assert_eq!(map["antigravity:a"].title.as_deref(), Some("标题"));
        }
        assert_eq!(cache[&a].event_at, 1767225600000);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn antigravity_titles_and_actions() {
        assert_eq!(antigravity_title("干扰\n<USER_REQUEST>  修复   监听 </USER_REQUEST>\n<ADDITIONAL_METADATA>路径</ADDITIONAL_METADATA>").as_deref(), Some("修复 监听"));
        assert_eq!(
            antigravity_title(
                "<ADDITIONAL_METADATA>\n路径\n</ADDITIONAL_METADATA>\n第一行\n第二行"
            )
            .as_deref(),
            Some("第一行")
        );
        assert_eq!(
            antigravity_title(&"字".repeat(50)),
            Some(format!("{}…", "字".repeat(41)))
        );
        for (v, label) in [
            (json!({"type":"USER_INPUT"}), "思考中…"),
            (
                json!({"type":"PLANNER_RESPONSE","tool_calls":[{"name":"run_command"}]}),
                "run_command",
            ),
            (
                json!({"type":"PLANNER_RESPONSE","thinking":"...","tool_calls":[]}),
                "思考中…",
            ),
            (json!({"type":"PLANNER_RESPONSE","content":"ok"}), "回复中…"),
            (json!({"type":"GENERIC","status":"DONE"}), "处理结果…"),
            (json!({"type":"GENERIC","status":"INVALID"}), "工具失败"),
            (
                json!({"type":"GENERIC","status":"DONE","error":"failed"}),
                "工具失败",
            ),
            (json!({"type":"SYSTEM_MESSAGE"}), "处理消息…"),
            (json!({"type":"UNKNOWN"}), "工作中…"),
        ] {
            assert_eq!(
                parse_antigravity_tail(&format!("{{}}\n{v}\n{{")),
                ("working", label.into())
            );
        }
    }

    #[test]
    fn antigravity_hook_merge() {
        for (status, until) in [("done", 8000), ("error", 45000), ("waiting", 45000)] {
            let shared = Arc::new(Shared::new());
            let key = "antigravity:a";
            upsert(
                &shared,
                "antigravity",
                "a",
                status,
                "hook action".into(),
                LogHead {
                    cwd: Some("/repo".into()),
                    ..Default::default()
                },
                0,
                0,
            );
            {
                let mut map = shared.agents.lock().unwrap();
                let s = map.get_mut(key).unwrap();
                s.source = "hook".into();
                s.attention_until = until;
            }
            for next in ["working", "idle"] {
                upsert(
                    &shared,
                    "antigravity",
                    "a",
                    next,
                    "log action".into(),
                    LogHead {
                        title: Some("标题".into()),
                        ..Default::default()
                    },
                    0,
                    until - 1,
                );
                let map = shared.agents.lock().unwrap();
                assert_eq!(map.len(), 1);
                let s = &map[key];
                assert_eq!(s.source, "hook");
                assert_eq!(s.status, status);
                assert_eq!(s.action, "hook action");
                assert_eq!(s.attention_until, until);
                assert_eq!(s.cwd.as_deref(), Some("/repo"));
                assert_eq!(s.project.as_deref(), Some("repo"));
                assert_eq!(s.title.as_deref(), Some("标题"));
            }
            upsert(
                &shared,
                "antigravity",
                "a",
                "idle",
                "已空闲".into(),
                LogHead {
                    title: Some("旧请求".into()),
                    ..Default::default()
                },
                0,
                until,
            );
            let map = shared.agents.lock().unwrap();
            assert_eq!(map[key].status, "idle");
            assert_eq!(map[key].title.as_deref(), Some("标题"));
        }
    }

    const BASE: u64 = 1_700_000_000_000;
    struct Logs {
        root: PathBuf,
        shared: Arc<Shared>,
        cache: HashMap<PathBuf, FileMeta>,
        sizes: BTreeMap<PathBuf, u64>,
    }
    impl Logs {
        fn new(name: &str) -> Self {
            let root = temp(name);
            fs::create_dir(&root).unwrap();
            fs::create_dir_all(root.join("2023/11/14")).unwrap();
            Self {
                root,
                shared: Arc::new(Shared::new()),
                cache: HashMap::new(),
                sizes: BTreeMap::new(),
            }
        }
        fn path(&self, id: u8) -> PathBuf {
            self.root.join(format!(
                "2023/11/14/rollout-2023-11-14T22-13-20-12345678-abcd-1234-abcd-{id:012}.jsonl"
            ))
        }
        fn append(&self, id: u8, kind: &str, ts: u64, padding: usize) -> PathBuf {
            use std::io::Write;
            let path = self.path(id);
            let mut f = File::options()
                .create(true)
                .append(true)
                .open(&path)
                .unwrap();
            if f.metadata().unwrap().len() == 0 {
                writeln!(
                    f,
                    "{}",
                    json!({"type":"session_meta","payload":{"cwd":"D:/same"}})
                )
                .unwrap();
            }
            writeln!(f,"{}",json!({"timestamp":crate::hub::timestamp(ts),"type":"event_msg","payload":{"type":kind,"padding":"x".repeat(padding)}})).unwrap();
            drop(f);
            File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(SystemTime::UNIX_EPOCH + Duration::from_millis(BASE - 300_000))
                .unwrap();
            path
        }
        fn poll(&mut self, delta: u64) {
            poll_once(
                &self.shared,
                &mut self.cache,
                &mut self.sizes,
                &TitleIndex::default(),
                &self.root,
                &self.root.join("claude"),
                &self.root.join("gemini"),
                BASE + delta,
            );
        }
        fn session(&self, path: &Path) -> Session {
            agents::snapshot(&self.shared)
                .into_iter()
                .find(|s| s.id == codex_session_id(path))
                .unwrap()
        }
    }
    impl Drop for Logs {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.root).unwrap();
        }
    }
    #[test]
    fn incremental_paths_match_discovery_scope() {
        let detect = |path: &str| {
            transcript_agent(
                Path::new(path),
                Path::new("cx"),
                Path::new("cl"),
                Path::new("gm"),
            )
        };
        assert_eq!(detect("cx/2026/12/25/a.jsonl"), Some("codex"));
        assert_eq!(detect("cl/project/a.jsonl"), Some("claude"));
        assert_eq!(detect("cl/project/sessions/a.jsonl"), Some("claude"));
        assert_eq!(detect("cl/project/subagents/a.jsonl"), None);
        assert_eq!(
            detect("gm/antigravity/brain/id/.system_generated/logs/transcript.jsonl"),
            Some("antigravity")
        );
        assert_eq!(detect("gm/antigravity/brain/id/other.jsonl"), None);
        assert_eq!(detect("cx/2026/12/25/a.txt"), None);
    }

    #[test]
    fn rotation_and_truncation_reset_cached_action() {
        let mut logs = Logs::new("rotation");
        let p = logs.append(1, "task_started", BASE, 1000);
        logs.poll(0);
        fs::write(&p, "").unwrap();
        logs.append(1, "turn_aborted", BASE + 500, 0);
        logs.poll(500);
        assert_eq!(logs.session(&p).status, "idle");
        fs::rename(&p, p.with_extension("old")).unwrap();
        logs.poll(1000);
        assert!(!logs.cache.contains_key(&p));
        logs.append(1, "task_started", BASE + 1500, 1);
        logs.poll(1500);
        assert_eq!(logs.session(&p).status, "working");
    }

    #[test]
    #[ignore = "manual filesystem timing"]
    fn measure_incremental_observation() {
        use std::time::Instant;
        let mut logs = Logs::new("incremental");
        for id in 1..=200 {
            logs.append(id, "task_complete", BASE, 0);
        }
        logs.poll(0);
        let start = Instant::now();
        for i in 1..=20 {
            logs.poll(i);
        }
        let full = start.elapsed();
        let changes = crate::log_changes::Changes::new(&[&logs.root]).unwrap();
        let mut timings = vec![];
        let mut processing = Duration::ZERO;
        for i in 1..=20 {
            let active = i % 2 == 1;
            let started = Instant::now();
            let p = logs.append(
                200,
                if active {
                    "task_started"
                } else {
                    "task_complete"
                },
                BASE + i,
                0,
            );
            let batch = changes.wait(Duration::from_secs(3));
            assert!(batch.paths.contains(&p));
            let start = Instant::now();
            process(
                &logs.shared,
                &mut logs.cache,
                &TitleIndex::default(),
                &p,
                "codex",
                BASE + i,
            );
            processing += start.elapsed();
            timings.push(started.elapsed());
            assert_eq!(
                logs.session(&p).status,
                if active { "working" } else { "done" }
            );
        }
        timings.sort();
        println!(
            "20 scans {full:?}, 20 updates {processing:?}, p50 {:?}, p95 {:?}, max {:?}",
            timings[9], timings[18], timings[19]
        );
    }

    #[test]
    fn equal_size_replacement_ends_active_turn() {
        let mut logs = Logs::new("replacement");
        let path = logs.append(1, "task_started", BASE, 0);
        logs.poll(0);
        let original = fs::read_to_string(&path).unwrap();
        let replaced = original.replace("task_started", "turn_aborted");
        assert_eq!(original.len(), replaced.len());
        fs::write(&path, replaced).unwrap();
        logs.poll(500);
        assert_eq!(logs.session(&path).status, "idle");
    }

    #[test]
    fn codex_jump_surfaces_a_blocking_question_until_the_user_answers() {
        use std::io::Write;
        let mut logs = Logs::new("jump-question");
        let path = logs.path(1);
        let id = codex_session_id(&path);
        let header = json!({"type":"session_meta","payload":{"id":id,"source":"vscode"}});
        let question = json!({"type":"response_item","payload":{
            "type":"function_call","name":"request_user_input","call_id":"q1",
            "arguments":r#"{"questions":[{"question":"sample"}]}"#
        }});
        fs::write(&path, format!("{header}\n{question}\n")).unwrap();
        logs.poll(0);
        logs.poll(70_000);
        let waiting = logs.session(&path);
        assert_eq!(waiting.status, "waiting");
        assert_eq!(waiting.action, "等待输入");
        assert!(waiting.codex_thread_verified);
        let mut f = File::options().append(true).open(&path).unwrap();
        let reply = json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"q1"}});
        writeln!(f, "{reply}").unwrap();
        drop(f);
        logs.poll(71_000);
        assert_eq!(logs.session(&path).status, "working");
        // An asynchronous request can continue in the background.
        assert_eq!(codex_action(json!({"type":"response_item","payload":{
            "type":"function_call","name":"request_user_input_async"
        }})).unwrap().0, "working");
    }

    #[test]
    fn codex_jump_needs_the_matching_main_thread_header() {
        let mut logs = Logs::new("jump-proof");
        for (i, matches, source, prefix, expected) in [
            (1, true, json!("vscode"), "", true),
            (2, false, json!("vscode"), "", false),
            (3, true, json!({"subagent":{"thread_spawn":{}}}), "", false),
            (4, true, json!("cli"), "malformed\n", false),
            (5, true, json!("cli"), "{}\n", false),
        ] {
            let path = logs.path(i);
            let id = if matches {
                codex_session_id(&path)
            } else {
                "12345678-abcd-1234-abcd-000000000001".into()
            };
            let header = json!({"type":"session_meta","payload":{
                "id":id,"source":source,"cwd":"D:/same","instructions":"x".repeat(24000)
            }});
            fs::write(&path, format!("{prefix}{header}\n")).unwrap();
            logs.poll(0);
            assert_eq!(
                logs.session(&path).codex_thread_verified,
                expected,
                "case {i}"
            );
        }
    }

    #[test]
    fn codex_jump_waits_for_split_metadata_and_respects_hook_status() {
        use std::io::Write;
        let mut logs = Logs::new("jump-split");
        let path = logs.path(1);
        let id = codex_session_id(&path);
        let header = json!({"type":"session_meta","payload":{
            "id":id,"cwd":"D:/same","instructions":"x".repeat(600_000)
        }});
        let text = format!("{header}\n");
        let mut file = File::create(&path).unwrap();
        for chunk in text.as_bytes()[..text.len() - 3].chunks(64 * 1024) {
            file.write_all(chunk).unwrap();
            logs.poll(0);
            assert!(!logs.session(&path).codex_thread_verified);
        }
        {
            let mut sessions = logs.shared.agents.lock().unwrap();
            let session = sessions.get_mut(&format!("codex:{id}")).unwrap();
            session.status = "waiting".into();
            session.source = "hook".into();
            session.attention_until = BASE + 5000;
        }
        file.write_all(&text.as_bytes()[text.len() - 3..]).unwrap();
        drop(file);
        logs.poll(1000);
        let session = logs.session(&path);
        assert!(session.codex_thread_verified);
        assert_eq!(session.status, "waiting");
        assert_eq!(session.source, "hook");
        assert_eq!(session.cwd.as_deref(), Some("D:/same"));
    }

    #[test]
    fn codex_jump_expires_on_rewrite_or_removal() {
        let mut logs = Logs::new("jump-expiry");
        let path = logs.path(1);
        let header = json!({"type":"session_meta","payload":{
            "id":codex_session_id(&path),"cwd":"D:/same"
        }});
        fs::write(&path, format!("{header}\n")).unwrap();
        logs.poll(0);
        assert!(logs.session(&path).codex_thread_verified);
        fs::write(&path, "{}\n").unwrap();
        logs.poll(1000);
        assert!(!logs.session(&path).codex_thread_verified);
        fs::write(&path, format!("{header}\n")).unwrap();
        logs.poll(2000);
        assert!(logs.session(&path).codex_thread_verified);
        fs::remove_file(&path).unwrap();
        logs.poll(3000);
        assert!(!logs.session(&path).codex_thread_verified);
    }

    #[test]
    fn frozen_discovery_and_growth_after_eviction() {
        let mut logs = Logs::new("rediscover");
        let p = logs.append(1, "task_started", BASE, 0);
        logs.poll(0);
        assert_eq!(logs.session(&p).status, "working");
        logs.append(1, "task_complete", BASE, 0);
        logs.poll(1000);
        logs.poll(CACHE_MS + 2000);
        assert!(logs.cache.is_empty() && agents::snapshot(&logs.shared).is_empty());
        logs.append(1, "user_message", BASE, 0);
        logs.poll(CACHE_MS + 3000);
        assert!(logs.cache[&p].turn_active);
        assert_eq!(logs.session(&p).status, "working");
        fs::remove_file(&p).unwrap();
        logs.poll(CACHE_MS + 4000);
        assert!(logs.sizes.is_empty() && logs.cache.is_empty());
    }
    #[test]
    fn silent_turn_survives_drop_then_times_out() {
        let mut logs = Logs::new("silence");
        let p = logs.append(1, "task_started", BASE, 0);
        logs.poll(0);
        for delta in [
            61_000,
            DROP_AFTER_MS + 62_000,
            CACHE_MS + 100_000,
            TURN_TIMEOUT_MS,
        ] {
            logs.poll(delta);
            assert_eq!(logs.session(&p).status, "working");
            assert_eq!(logs.session(&p).action, "等待响应");
        }
        logs.poll(TURN_TIMEOUT_MS + 1);
        assert_eq!(logs.session(&p).status, "idle");
        assert_eq!(logs.session(&p).action, "已超时");
        logs.poll(TURN_TIMEOUT_MS + DROP_AFTER_MS + 2);
        assert!(agents::snapshot(&logs.shared).is_empty());
    }
    #[test]
    fn frozen_turn_endings() {
        let mut logs = Logs::new("endings");
        for (i, (kind, status)) in [
            ("task_complete", "done"),
            ("turn_aborted", "idle"),
            ("error", "error"),
        ]
        .into_iter()
        .enumerate()
        {
            let t = i as u64 * 100_000;
            let p = logs.append(1, "task_started", BASE + t, 0);
            logs.poll(t);
            logs.poll(t + 61_000);
            assert_eq!(logs.session(&p).action, "等待响应");
            logs.append(1, kind, BASE + t + 62_000, 0);
            logs.poll(t + 62_000);
            assert!(!logs.cache[&p].turn_active);
            assert_eq!(logs.session(&p).status, status);
        }
    }
    #[test]
    fn frozen_restart_same_project_and_large_record() {
        let mut logs = Logs::new("parallel");
        let p = logs.append(1, "task_started", BASE - 180_000, 0);
        let q = logs.append(2, "token_count", BASE, 0);
        logs.poll(0);
        assert_eq!(agents::snapshot(&logs.shared).len(), 2);
        assert_eq!(logs.session(&p).cwd.as_deref(), Some("D:/same"));
        assert_eq!(logs.session(&p).cwd, logs.session(&q).cwd);
        assert_eq!(logs.session(&p).action, "等待响应");
        logs.append(1, "token_count", BASE, 100_000);
        logs.poll(1000);
        logs.poll(63_000);
        assert!(logs.cache[&p].turn_active);
        assert_eq!(logs.session(&p).action, "等待响应");
        assert_eq!(logs.session(&q).action, "已空闲");
    }

    #[test]
    fn frozen_mtime_growth_idle_and_completion() {
        use std::io::Write;
        let path = temp("frozen");
        let shared = Arc::new(Shared::new());
        let mut cache = HashMap::new();
        let base = 1_700_000_000_123;
        let mut file = File::create(&path).unwrap();
        for (delta, kind, status) in [
            (0, "reasoning", "working"),
            (100000, "custom_tool_call", "working"),
            (155000, "", "working"),
            (161000, "", "working"),
            (200000, "reasoning", "working"),
            (259000, "", "working"),
            (261000, "task_complete", "done"),
        ] {
            if !kind.is_empty() {
                let ty = if kind == "task_complete" {
                    "event_msg"
                } else {
                    "response_item"
                };
                writeln!(file,"{}",json!({"timestamp":crate::hub::timestamp(base),"type":ty,"payload":{"type":kind,"name":"apply_patch"}})).unwrap();
                file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_millis(base - 120000))
                    .unwrap();
            }
            process(
                &shared,
                &mut cache,
                &TitleIndex::default(),
                &path,
                "codex",
                base + delta,
            );
            assert_eq!(cache[&path].event_at, base);
            assert_eq!(cache[&path].len, Some(file.metadata().unwrap().len()));
            assert_eq!(agents::snapshot(&shared)[0].status, status);
        }
        drop(file);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn metadata_and_index() {
        let path = temp("head");
        let idx = temp("index");
        let meta = json!({"type":"session_meta","payload":{"cwd":r"D:\work\dynamic-island","base_instructions":"x".repeat(24000)}});
        fs::write(&path, meta.to_string()).unwrap();
        let shared = Arc::new(Shared::new());
        let mut cache = HashMap::new();
        let mut index = TitleIndex::default();
        assert!(process(&shared, &mut cache, &index, &path, "codex", 1));
        let session = agents::snapshot(&shared).remove(0);
        assert_eq!(session.cwd.as_deref(), Some(r"D:\work\dynamic-island"));
        assert_eq!(session.project.as_deref(), Some("dynamic-island"));
        assert!(session.title.is_none());
        let noise = json!({"type":"response_item","payload":{"type":"message","role":"user","content":[{"text":"# AGENTS.md instructions\n<INSTRUCTIONS>规则</INSTRUCTIONS>\n<environment_context>目录</environment_context>"}]}});
        let msg = json!({"type":"event_msg","payload":{"type":"user_message","message":"<USER_REQUEST>修复\n  灵动岛</USER_REQUEST>"}});
        fs::write(&path, format!("{meta}\n{noise}\n{msg}")).unwrap();
        assert!(process(&shared, &mut cache, &index, &path, "codex", 2));
        assert_eq!(
            agents::snapshot(&shared)[0].title.as_deref(),
            Some("修复 灵动岛")
        );
        for key in ["title", "thread_name"] {
            fs::write(&idx, json!({"id":session.id,(key):key}).to_string()).unwrap();
            index.refresh(&idx);
            assert!(process(&shared, &mut cache, &index, &path, "codex", 3));
            assert_eq!(agents::snapshot(&shared)[0].title.as_deref(), Some(key));
        }
        fs::remove_file(path).unwrap();
        fs::remove_file(idx).unwrap();
    }

    #[test]
    fn bounded_claude_head_and_hook_hold() {
        let path = temp("claude");
        let user = json!({"type":"user","cwd":"/work/example","message":{"content":[{"type":"text","text":"修复标题"}]}});
        fs::write(&path, format!("{}\n{user}", "x".repeat(530000))).unwrap();
        let head = read_metadata(&path, "claude");
        assert_eq!(head.title.as_deref(), Some("修复标题"));
        fs::write(
            &path,
            format!("{}\n{user}", "x".repeat(HEAD_BYTES as usize)),
        )
        .unwrap();
        let truncated = read_metadata(&path, "claude");
        assert!(truncated.cwd.is_none() && truncated.title.is_none());
        fs::remove_file(path).unwrap();
        let shared = Arc::new(Shared::new());
        upsert(
            &shared,
            "claude",
            "id",
            "waiting",
            "等待输入".into(),
            LogHead::default(),
            1,
            1,
        );
        shared
            .agents
            .lock()
            .unwrap()
            .get_mut("claude:id")
            .unwrap()
            .attention_until = 100;
        assert!(upsert(
            &shared,
            "claude",
            "id",
            "working",
            "工作中…".into(),
            head,
            1,
            2
        ));
        assert!(!upsert(
            &shared,
            "claude",
            "id",
            "working",
            "工作中…".into(),
            LogHead::default(),
            1,
            3
        ));
        let session = agents::snapshot(&shared).remove(0);
        assert_eq!(session.status, "waiting");
        assert_eq!(session.title.as_deref(), Some("修复标题"));
        assert_eq!(session.project.as_deref(), Some("example"));
    }

    #[test]
    fn chinese_actions() {
        let path = temp("actions");
        for (ty, payload, expected) in [
            (
                "event_msg",
                json!({"type":"agent_message","message":"第一行\n正在验证"}),
                "回复中 · 正在验证",
            ),
            (
                "event_msg",
                json!({"type":"agent_message_delta","delta":"更新"}),
                "回复中 · 更新",
            ),
            (
                "response_item",
                json!({"type":"reasoning","summary":[{"type":"summary_text","text":"检查测试"}]}),
                "思考中 · 检查测试",
            ),
            (
                "response_item",
                json!({"type":"function_call","name":"exec_command","arguments":json!({"cmd":"cargo test"}).to_string()}),
                "$ cargo test",
            ),
            (
                "response_item",
                json!({"type":"function_call","name":"shell_command","arguments":{"command":"rg test"}}),
                "搜索代码",
            ),
            (
                "response_item",
                json!({"type":"custom_tool_call","name":"apply_patch","input":"*** Begin Patch\n*** Update File: src/hub.rs"}),
                "编辑 hub.rs",
            ),
        ] {
            fs::write(&path, json!({"type":ty,"payload":payload}).to_string()).unwrap();
            assert_eq!(
                parse_codex_tail(&read_tail(&path, TAIL_BYTES)).unwrap().1,
                expected
            );
        }
        for (name, expected) in [("Read", "读取 observer.rs"), ("Edit", "编辑 observer.rs")] {
            assert_eq!(
                agents::describe_tool(Some(name), Some(&json!({"file_path":"src/observer.rs"}))),
                expected
            );
        }
        fs::remove_file(path).unwrap();
    }
}
