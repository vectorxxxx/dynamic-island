//! Discovery never starts a candidate or reads its conversations. Unknown
//! transcript formats are monitored via file events and executable names.
use crate::state::{now_ms, Session, Shared};
use notify::{RecursiveMode, Watcher};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};

#[derive(Default)]
pub struct Inventory {
    entries: BTreeMap<String, Candidate>,
    watches: BTreeMap<String, Activity>,
    next_poll: u64,
    selected: HashSet<String>,
}

#[derive(Default)]
struct Candidate {
    title: String,
    source: String,
    processes: Vec<String>,
    folders: Vec<PathBuf>,
}
struct Activity {
    _watcher: notify::RecommendedWatcher,
    last: Arc<AtomicU64>,
}

// Aliases help with non-standard layouts. Folder discovery below also accepts
// tools that are absent from this list.
const PRODUCTS: &[(&str, &str, &str, &str)] = &[
    ("codex", "Codex", "codex", ".codex/sessions"),
    ("claude", "Claude Code", "claude", ".claude/projects"),
    (
        "antigravity",
        "Antigravity",
        "antigravity|agy",
        ".gemini/antigravity/brain|.gemini/antigravity-cli/brain|.gemini/antigravity-ide/brain",
    ),
    (
        "gemini",
        "Gemini CLI",
        "gemini",
        ".gemini/tmp|.gemini/settings.json|.gemini/oauth_creds.json",
    ),
    (
        "copilot",
        "GitHub Copilot",
        "copilot|copilot-runtime",
        ".copilot",
    ),
    (
        "opencode",
        "OpenCode",
        "opencode|opencode-cli",
        ".config/opencode|.local/share/opencode",
    ),
    ("cursor", "Cursor", "cursor|cursor-agent", ".cursor"),
    (
        "windsurf",
        "Windsurf",
        "windsurf",
        ".windsurf|.codeium/windsurf",
    ),
    ("kiro", "Kiro", "kiro|kiro-cli", ".kiro"),
    (
        "trae",
        "TRAE",
        "trae|trae cn|trae solo|trae solo cn",
        ".trae|.trae-cn",
    ),
    ("qwen", "Qwen Code", "qwen|qwen-code", ".qwen"),
    ("qwen-agent", "Qwen Agent", "qwen-agent", ".qwen-agent"),
    ("pi", "Pi", "pi", ".pi/agent"),
    ("workbuddy", "WorkBuddy", "workbuddy", ".workbuddy"),
    (
        "codebuddy",
        "CodeBuddy",
        "codebuddy|codebuddycn",
        ".codebuddy",
    ),
    ("atomcode", "AtomCode", "atomcode", ".atomcode"),
    ("zcode", "ZCode", "zcode", ".zcode"),
    ("codemoss", "CodeMoss", "codemoss", ".codemoss"),
    (
        "augment",
        "Augment",
        "auggie|augment-agent",
        ".augment-agent",
    ),
    ("kimi", "Kimi", "kimi|kimi-cli", ".kimi"),
    ("openclaw", "OpenClaw", "openclaw", ".openclaw"),
    ("aider", "Aider", "aider", ".aider.conf.yml|.aider"),
    (
        "goose",
        "Goose",
        "goose",
        ".config/goose|.local/share/goose",
    ),
    ("cline", "Cline", "cline", ".cline"),
    ("iflow", "iFlow", "iflow", ".iflow"),
    (
        "crush",
        "Crush",
        "crush",
        ".config/crush|.local/share/crush",
    ),
    ("droid", "Factory Droid", "droid", ".factory"),
    (
        "deepseek",
        "DeepSeek Harness",
        "deepseek harness|dsh",
        ".dsh",
    ),
    ("doubao", "豆包", "doubao", ""),
    ("chatgpt", "ChatGPT", "chatgpt", ""),
    (
        "freebuff",
        "Freebuff",
        "freebuff",
        ".config/manicode/freebuff.exe",
    ),
];

fn processes() -> HashSet<String> {
    use windows::{core::Owned, Win32::System::Diagnostics::ToolHelp::*};
    let mut names = HashSet::new();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return names;
        };
        let snapshot = Owned::new(snapshot);
        let mut e = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(*snapshot, &mut e).is_ok() {
            loop {
                let name = String::from_utf16_lossy(
                    e.szExeFile.split(|c| *c == 0).next().unwrap_or_default(),
                )
                .to_lowercase();
                names.insert(name.trim_end_matches(".exe").into());
                if Process32NextW(*snapshot, &mut e).is_err() {
                    break;
                }
            }
        }
    }
    names
}

fn installed() -> Vec<String> {
    use winreg::{enums::*, RegKey};
    let mut names = vec![];
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for key in [
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ] {
            let Ok(root) = RegKey::predef(hive).open_subkey(key) else {
                continue;
            };
            for id in root.enum_keys().flatten() {
                if let Ok(title) = root
                    .open_subkey(id)
                    .and_then(|k| k.get_value::<String, _>("DisplayName"))
                {
                    names.push(title);
                }
            }
        }
    }
    names
}
fn entries(root: &Path) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
}
fn session_dirs(root: &Path) -> Vec<PathBuf> {
    [
        "sessions",
        "agent/sessions",
        "session-state",
        "transcripts",
        "chats",
        "conversations",
        "agent-transcripts",
        "storage/session",
        "cascade",
    ]
    .into_iter()
    .map(|p| root.join(p))
    .filter(|p| p.is_dir())
    .collect()
}
fn product(key: &str) -> Option<&'static (&'static str, &'static str, &'static str, &'static str)> {
    PRODUCTS.iter().find(|p| p.0 == key)
}

impl Inventory {
    pub fn scan(home: &Path) -> Self {
        let mut commands = HashSet::new();
        for dir in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .filter(|p| p.is_absolute() && !p.to_string_lossy().starts_with(r"\\"))
            .collect::<HashSet<_>>()
        {
            for file in entries(&dir) {
                if matches!(
                    file.extension()
                        .and_then(|s| s.to_str())
                        .map(str::to_ascii_lowercase)
                        .as_deref(),
                    Some("exe" | "cmd" | "bat" | "ps1")
                ) {
                    if let Some(stem) = file.file_stem() {
                        commands.insert(stem.to_string_lossy().to_lowercase());
                    }
                }
            }
        }
        Self::detect(home, commands, processes(), installed())
    }

    fn detect(
        home: &Path,
        commands: HashSet<String>,
        running: HashSet<String>,
        installed: Vec<String>,
    ) -> Self {
        let installed = installed
            .into_iter()
            .map(|n| n.to_lowercase())
            .collect::<Vec<_>>();
        let mut inv = Self::default();
        for &(key, title, aliases, markers) in PRODUCTS {
            let processes: Vec<_> = aliases.split('|').map(str::to_owned).collect();
            let mut folders = vec![];
            let mut source = None;
            for rel in markers.split('|').filter(|s| !s.is_empty()) {
                let path = home.join(rel);
                if path.exists() {
                    source.get_or_insert_with(|| format!("~/{rel}"));
                    folders.extend(session_dirs(&path));
                    if rel == ".gemini/tmp" {
                        folders.push(path);
                    }
                }
            }
            for alias in &processes {
                if running.contains(alias) {
                    source = Some(format!("检测到进程 · {alias}.exe"));
                    break;
                }
                if commands.contains(alias) {
                    source.get_or_insert_with(|| format!("命令行 · {alias}"));
                }
                if ["AppData/Roaming", "AppData/Local/Programs", "AppData/Local"]
                    .iter()
                    .any(|base| home.join(base).join(alias).is_dir())
                {
                    source.get_or_insert_with(|| format!("应用目录 · {alias}"));
                }
            }
            if installed.iter().any(|n| {
                std::iter::once(title.to_lowercase())
                    .chain(processes.iter().cloned())
                    .any(|s| {
                        n == &s
                            || n.strip_prefix(&s).is_some_and(|v| {
                                v.starts_with(' ')
                                    && v[1..].starts_with(|c: char| c.is_ascii_digit())
                            })
                    })
            }) {
                source.get_or_insert_with(|| "Windows 安装记录".into());
            }
            if let Some(source) = source {
                inv.entries.insert(
                    key.into(),
                    Candidate {
                        title: title.into(),
                        source,
                        processes,
                        folders,
                    },
                );
            }
        }
        for base in ["", ".config", ".local/share", "AppData/Roaming"] {
            for path in entries(&home.join(base)) {
                let Some(dir) = path.file_name().and_then(|s| s.to_str()) else {
                    continue;
                };
                if base.is_empty() && !dir.starts_with('.') {
                    continue;
                }
                let name = dir.trim_start_matches('.');
                let key = name.to_lowercase();
                if key.is_empty()
                    || key.len() > 64
                    || !key
                        .chars()
                        .all(|c| c.is_alphanumeric() || "-_.".contains(c))
                    || product(&key).is_some()
                    || matches!(
                        key.as_str(),
                        "agents" | "cc-switch" | "codeium" | "config" | "local"
                    )
                {
                    continue;
                }
                if base == "AppData/Roaming"
                    && !path.join("agent").is_dir()
                    && !path.join("skills").is_dir()
                    && !path.join("AGENTS.md").is_file()
                    && !path.join("agent-transcripts").is_dir()
                {
                    continue;
                }
                let folders = session_dirs(&path);
                if folders.is_empty() {
                    continue;
                }
                let item = inv.entries.entry(key.clone()).or_insert_with(|| Candidate {
                    title: name.into(),
                    source: format!(
                        "会话目录 · ~/{}",
                        path.strip_prefix(home).unwrap().display()
                    ),
                    processes: vec![key],
                    folders: vec![],
                });
                item.folders.extend(folders);
            }
        }
        inv
    }
}

impl Activity {
    fn watch(folders: &[PathBuf]) -> Option<Self> {
        let last = Arc::new(AtomicU64::new(0));
        let stamp = last.clone();
        let mut watcher = notify::recommended_watcher(move |ev: notify::Result<notify::Event>| {
            if let Ok(ev) = ev {
                if (ev.kind.is_create() || ev.kind.is_modify())
                    && ev.paths.iter().any(|p| {
                        matches!(
                            p.extension().and_then(|v| v.to_str()),
                            Some(
                                "json"
                                    | "jsonl"
                                    | "ndjson"
                                    | "md"
                                    | "pb"
                                    | "sqlite"
                                    | "db"
                                    | "db-wal"
                                    | "sqlite-wal"
                            )
                        )
                    })
                {
                    stamp.store(now_ms(), Ordering::Relaxed);
                }
            }
        })
        .ok()?;
        let mut ok = false;
        for folder in folders {
            ok |= watcher.watch(folder, RecursiveMode::Recursive).is_ok();
        }
        ok.then_some(Self {
            _watcher: watcher,
            last,
        })
    }
}

impl Inventory {
    pub fn accepts(&self, id: &str) -> bool {
        id.strip_prefix("agent-")
            .is_some_and(|key| self.entries.contains_key(key))
    }

    pub fn configure(&mut self, shared: &Shared, choices: &BTreeMap<String, bool>) -> Vec<Value> {
        let mut rows = vec![];
        let mut mask = 0;
        let mut enabled = HashSet::new();
        let native = crate::integrations::NATIVE;
        for (i, key) in native.iter().enumerate() {
            if choices
                .get(&format!("agent-{key}"))
                .copied()
                .unwrap_or(true)
            {
                mask |= 1 << i;
            }
        }
        shared.monitor_mask.store(mask, Ordering::Release);
        for (key, c) in &self.entries {
            let id = format!("agent-{key}");
            let precise = native.contains(&key.as_str());
            let on = choices.get(&id).copied().unwrap_or(precise);
            if on && !precise {
                enabled.insert(key.clone());
                if !c.folders.is_empty() && !self.watches.contains_key(key) {
                    if let Some(w) = Activity::watch(&c.folders) {
                        self.watches.insert(key.clone(), w);
                    }
                }
            }
            let mode = if precise {
                "会话状态 + Hook"
            } else if !c.folders.is_empty() && (!on || self.watches.contains_key(key)) {
                "会话文件活动 + 进程"
            } else {
                "仅进程"
            };
            rows.push(json!({"id":id,"title":c.title,"source":c.source,"enabled":on,"detected":true,"mode":mode}));
        }
        self.watches.retain(|k, _| enabled.contains(k));
        self.selected = enabled;
        self.next_poll = 0;
        shared
            .agents
            .lock()
            .unwrap()
            .retain(|k, s| match k.strip_prefix("app:") {
                Some(key) => self.selected.contains(key),
                None => shared.monitors(&s.agent),
            });
        rows.sort_by_key(|r| {
            !native.contains(&r["id"].as_str().unwrap().trim_start_matches("agent-"))
        });
        rows
    }

    fn update(
        &self,
        shared: &Shared,
        now: u64,
        running: &HashSet<String>,
        selected: &[&String],
    ) -> bool {
        let mut map = shared.agents.lock().unwrap();
        let mut changed = false;
        for &key in selected {
            let c = &self.entries[key];
            let id = format!("app:{key}");
            let last = self
                .watches
                .get(key)
                .map_or(0, |w| w.last.load(Ordering::Relaxed));
            let recent = last > 0 && now.saturating_sub(last) < 45000;
            let open = c.processes.iter().any(|p| running.contains(p));
            if !recent && !open {
                changed |= map.remove(&id).is_some();
                continue;
            }
            let (status, source, action) = if recent {
                ("working", "activity", "最近 45 秒内有会话文件更新")
            } else {
                ("idle", "process", "进程运行中，任务状态未知")
            };
            if map
                .get(&id)
                .is_some_and(|s| s.source == source && (!recent || s.updated_at == last))
            {
                continue;
            }
            let started_at = map.get(&id).map_or(now, |s| s.started_at);
            map.insert(
                id.clone(),
                Session {
                    id,
                    agent: c.title.clone(),
                    status: status.into(),
                    source: source.into(),
                    action: action.into(),
                    title: None,
                    cwd: None,
                    project: None,
                    started_at,
                    updated_at: if recent { last } else { now },
                    attention_until: 0,
                    codex_thread_verified: false,
                    terminal_run_id: None,
                },
            );
            changed = true;
        }
        changed
    }
}

pub fn poll(shared: &Shared, now: u64) -> bool {
    let mut inv = shared.inventory.lock().unwrap();
    if now < inv.next_poll {
        return false;
    }
    inv.next_poll = now + 4000;
    let selected = inv.selected.iter().collect::<Vec<_>>();
    !selected.is_empty() && inv.update(shared, now, &processes(), &selected)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Read-only local agent inventory"]
    fn local_agents() {
        let now = std::time::Instant::now();
        let scan = Inventory::scan(&dirs::home_dir().unwrap());
        for (key, c) in &scan.entries {
            println!("{key}: {} session roots, {}", c.folders.len(), c.source);
        }
        println!("{} candidates in {:?}", scan.entries.len(), now.elapsed());
    }
    #[test]
    fn dynamic_discovery_and_opt_in() {
        let home =
            std::env::temp_dir().join(format!("island-agents-{}-{}", std::process::id(), now_ms()));
        let root = home.join(".new-ai/sessions");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(home.join(".gemini/antigravity-cli/brain")).unwrap();
        let mut inventory = Inventory::detect(
            &home,
            HashSet::from(["copilot".into()]),
            HashSet::from(["copilot-runtime".into()]),
            vec!["WorkBuddy 5.9.0".into()],
        );
        let shared = Shared::new();
        let mut choices = BTreeMap::new();
        let rows = inventory.configure(&shared, &choices);
        assert_eq!(rows.len(), 4);
        assert!(inventory.accepts("agent-new-ai") && !inventory.accepts("agent-gemini"));
        assert_eq!(rows.iter().filter(|r| r["enabled"] == true).count(), 1);
        assert!(inventory.selected.is_empty());
        choices.insert("agent-new-ai".into(), true);
        choices.insert("agent-copilot".into(), true);
        inventory.configure(&shared, &choices);
        let selected = inventory.selected.iter().collect::<Vec<_>>();
        let running = HashSet::from(["copilot-runtime".into()]);
        assert!(inventory.update(&shared, now_ms(), &running, &selected));
        assert_eq!(
            shared.agents.lock().unwrap()["app:copilot"].source,
            "process"
        );
        std::fs::write(root.join("sample.jsonl"), "{}").unwrap();
        for _ in 0..100 {
            if inventory.watches["new-ai"].last.load(Ordering::Relaxed) > 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(inventory.update(&shared, now_ms(), &HashSet::new(), &selected));
        assert_eq!(
            shared.agents.lock().unwrap()["app:new-ai"].source,
            "activity"
        );
        inventory.configure(&shared, &BTreeMap::new());
        assert!(inventory.watches.is_empty() && shared.agents.lock().unwrap().is_empty());
        std::fs::remove_dir_all(home).unwrap();
    }
}
