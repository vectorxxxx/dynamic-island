use serde_json::{json, Value};
use std::{
    fs,
    path::Path,
    time::{Duration, SystemTime},
};

fn linked(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        m.is_symlink()
    }
}

#[derive(Default)]
struct Usage {
    bytes: u64,
    partial: bool,
    latest: Option<SystemTime>,
}

impl Usage {
    fn visit(&mut self, path: &Path, depth: usize) {
        if depth > 96 {
            self.partial = true;
            return;
        }
        let Ok(entries) = fs::read_dir(path) else {
            self.partial = true;
            return;
        };
        for entry in entries {
            let Ok(e) = entry else {
                self.partial = true;
                continue;
            };
            let Ok(m) = e.metadata() else {
                self.partial = true;
                continue;
            };
            if linked(&m) {
                self.partial = true;
                continue;
            }
            match m.modified() {
                Ok(t) => self.latest = self.latest.max(Some(t)),
                Err(_) => self.partial = true,
            }
            if m.is_dir() {
                self.visit(&e.path(), depth + 1);
            } else if m.is_file() {
                self.bytes = self.bytes.saturating_add(m.len());
            }
        }
    }
}

pub fn verify_candidate(
    path: &Path,
    bytes: u64,
    allow_recent: bool,
    artifact: bool,
) -> Result<(), String> {
    if path
        .ancestors()
        .any(|p| fs::symlink_metadata(p).map_or(true, |m| linked(&m)))
    {
        return Err("路径缺失或存在联接".into());
    }
    let m = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if artifact && (!m.is_dir() || path.join(".git").exists() || path.join(".svn").exists()) {
        return Err("开发目录已变化".into());
    }
    let mut usage = Usage {
        latest: Some(m.modified().map_err(|e| e.to_string())?),
        ..Default::default()
    };
    if m.is_dir() {
        usage.visit(path, 0);
    } else {
        usage.bytes = m.len();
    }
    if usage.partial || usage.bytes != bytes {
        return Err("内容大小已变或统计不完整，请重新扫描".into());
    }
    if !allow_recent
        && usage
            .latest
            .is_some_and(|t| t + Duration::from_secs(86400) > SystemTime::now())
    {
        return Err("24h 内有写入".into());
    }
    Ok(())
}

fn measure(path: &Path, category: &str, out: &mut Vec<Value>) {
    if path
        .ancestors()
        .any(|p| fs::symlink_metadata(p).map_or(true, |m| !m.is_dir() || linked(&m)))
    {
        return;
    }
    let mut usage = Usage::default();
    usage.latest = fs::symlink_metadata(path).and_then(|m| m.modified()).ok();
    usage.visit(path, 0);
    if usage.bytes == 0 && !usage.partial {
        return;
    }
    let status = match usage.latest {
        _ if usage.partial => "unknown",
        None => "unknown",
        Some(t) if t + Duration::from_secs(86400) > SystemTime::now() => "recent",
        _ => "safe",
    };
    out.push(
        json!({"path":path.to_string_lossy(),"category":category,"logicalBytes":usage.bytes,
        "partial":usage.partial,"recentStatus":status}),
    );
}

fn projects(root: &Path, depth: usize, out: &mut Vec<Value>) {
    if depth == 0 || fs::symlink_metadata(root).map_or(true, |m| linked(&m)) {
        return;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for e in entries.flatten() {
        if !e.metadata().is_ok_and(|m| m.is_dir() && !linked(&m)) {
            continue;
        }
        let p = e.path();
        let name = e.file_name();
        let category = match name.to_string_lossy().as_ref() {
            ".git" | ".svn" | ".hg" | "vendor" => continue,
            "node_modules" => "Node 依赖",
            "target" if root.join("Cargo.toml").is_file() => "Rust 构建",
            "target" if root.join("pom.xml").is_file() => "Maven 构建",
            "build"
                if root.join("build.gradle").is_file()
                    || root.join("build.gradle.kts").is_file() =>
            {
                "Gradle 构建"
            }
            ".venv" | "venv" if p.join("pyvenv.cfg").is_file() => "Python 环境",
            ".next" | ".turbo" | ".vite" | ".gradle" | ".pytest_cache" | ".mypy_cache"
            | ".ruff_cache" | "__pycache__" => "项目缓存",
            ".data" => "项目数据",
            _ => {
                projects(&p, depth - 1, out);
                continue;
            }
        };
        measure(&p, category, out);
    }
}

// Only directories discovered by this process can acquire a cleanup ID.
fn eligible(row: &Value) -> bool {
    if row["partial"] != false || !matches!(row["recentStatus"].as_str(), Some("safe" | "recent")) {
        return false;
    }
    let path = Path::new(row["path"].as_str().unwrap_or_default());
    if path.join(".git").exists() || path.join(".svn").exists() {
        return false;
    }
    match row["category"].as_str() {
        Some("Rust 构建" | "Maven 构建" | "Gradle 构建" | "项目缓存") => true,
        Some("Node 依赖") => path
            .parent()
            .is_some_and(|p| p.join("package.json").is_file()),
        Some("Agent 缓存") => path.ends_with(".claude/cache"),
        Some("包管理缓存") => {
            path.ends_with(".cargo/registry")
                || path.ends_with(".nuget/packages")
                || path.ends_with(".gradle/caches")
        }
        _ => false,
    }
}

static CANDIDATES: std::sync::Mutex<Vec<Value>> = std::sync::Mutex::new(Vec::new());

pub fn register(mut rows: Vec<Value>) -> Result<Vec<Value>, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let mut candidates = vec![];
    for row in &mut rows {
        if !eligible(row) {
            continue;
        }
        let id = format!("artifact-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        row["cleanupId"] = json!(id);
        candidates.push(json!({"id":id,"kind":"artifact","risk":"medium","path":row["path"],"bytes":row["logicalBytes"],"category":row["category"]}));
    }
    *CANDIDATES.lock().map_err(|_| "扫描状态不可用")? = candidates;
    Ok(rows)
}

pub fn candidates() -> Result<Vec<Value>, String> {
    Ok(CANDIDATES.lock().map_err(|_| "扫描状态不可用")?.clone())
}

pub fn inventory(expanded: bool) -> Vec<Value> {
    let mut out = vec![];
    if let Some(home) = std::env::var_os("USERPROFILE") {
        let home = Path::new(&home);
        for (category, dirs) in [
            (
                "Agent 会话",
                &[
                    ".codex/sessions",
                    ".codex/archived_sessions",
                    ".claude/projects",
                    ".gemini/tmp",
                    ".zcode/v2/checkpoints",
                ][..],
            ),
            (
                "Agent 运行数据",
                &[
                    ".codex/worktrees",
                    ".codex/attachments",
                    ".codex/generated_images",
                    ".claude-mem",
                    ".qwen-agent",
                    ".workbuddy",
                    ".windsurf",
                    ".cursor",
                ][..],
            ),
            (
                "Agent 缓存",
                &[
                    ".codex/cache",
                    ".codex/tmp",
                    ".codex/log",
                    ".claude/cache",
                    ".cache/codex-runtimes",
                ][..],
            ),
            (
                "本地模型",
                &[
                    ".cache/huggingface",
                    ".cache/modelscope",
                    ".ollama/models",
                    ".lmstudio/models",
                ][..],
            ),
            (
                "包管理缓存",
                &[
                    ".cargo/registry",
                    ".cargo/git",
                    ".nuget/packages",
                    ".m2/repository",
                    ".gradle/caches",
                    ".cache/uv",
                    "AppData/Local/uv/cache",
                    "AppData/Local/pnpm/store",
                    "AppData/Local/ms-playwright",
                ][..],
            ),
        ] {
            for dir in dirs {
                measure(
                    &home.join(dir.replace('/', std::path::MAIN_SEPARATOR_STR)),
                    category,
                    &mut out,
                );
            }
        }
        for dir in [
            ".venvs",
            ".virtualenvs",
            ".conda/envs",
            "miniconda3/envs",
            "anaconda3/envs",
        ] {
            let base = home.join(dir);
            if base
                .ancestors()
                .any(|p| fs::symlink_metadata(p).map_or(true, |m| linked(&m)))
            {
                continue;
            }
            if let Ok(entries) = fs::read_dir(base) {
                for e in entries.flatten() {
                    measure(&e.path(), "Python 环境", &mut out);
                }
            }
        }
    }
    // Only use configured roots or standard directories in the current profile.
    let roots = std::env::var_os("DYNAMIC_ISLAND_PROJECTS")
        .map(|value| std::env::split_paths(&value).collect::<Vec<_>>())
        .unwrap_or_else(|| {
            std::env::var_os("USERPROFILE")
                .into_iter()
                .flat_map(|home| {
                    ["source/repos", "projects", "workspace"].map(|p| Path::new(&home).join(p))
                })
                .collect()
        });
    let mut seen = std::collections::HashSet::new();
    for root in roots {
        if root.is_absolute()
            && root.parent().is_some()
            && seen.insert(root.clone())
            && root
                .ancestors()
                .all(|p| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !linked(&m)))
        {
            projects(&root, if expanded { 6 } else { 3 }, &mut out);
        }
    }
    for (name, suffix) in [
        ("NPM_CONFIG_CACHE", ""),
        ("PIP_CACHE_DIR", ""),
        ("GRADLE_USER_HOME", "caches"),
        ("MAVEN_USER_HOME", "repository"),
    ] {
        if let Some(dir) = std::env::var_os(name) {
            let path = Path::new(&dir).join(suffix);
            if path.is_absolute() && path.parent().is_some() {
                measure(&path, "包管理缓存", &mut out);
            }
        }
    }
    out.sort_by_key(|v| std::cmp::Reverse(v["logicalBytes"].as_u64()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manual_selection_excludes_protected_or_incomplete_rows() {
        let mut row = json!({"path":"project/target","category":"Rust 构建","recentStatus":"recent","partial":false});
        assert!(eligible(&row));
        row["partial"] = json!(true);
        assert!(!eligible(&row));
        row["partial"] = json!(false);
        for category in [
            "Agent 会话",
            "项目数据",
            "本地模型",
            "Python 环境",
            "Agent 运行数据",
        ] {
            row["category"] = json!(category);
            assert!(!eligible(&row));
        }
    }

    #[test]
    fn inventory_reports_only_existing_artifacts() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut rows = vec![];
        measure(&root.join("src"), "test", &mut rows);
        assert_eq!(rows.len(), 1);
        assert!(rows[0]["logicalBytes"].as_u64().unwrap() > 0);
        assert!(rows[0].get("id").is_none());
        measure(&root.join("Cargo.toml"), "file", &mut rows);
        assert_eq!(rows.len(), 1);
        projects(root, 0, &mut rows);
        assert_eq!(rows.len(), 1);
    }

    #[test]
    #[ignore = "Read-only inventory of local development directories"]
    fn local_inventory_smoke() {
        let rows = inventory(false);
        assert!(rows.iter().all(|r| r.get("id").is_none()));
        println!("{} rows", rows.len());
        for r in rows.iter().take(6) {
            println!("{} {}", r["category"], r["logicalBytes"]);
        }
    }
}
