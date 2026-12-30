use super::*;
use std::path::{Path, PathBuf};

pub(super) struct LocalPath {
    normalized: PathBuf,
    exists: bool,
    is_file: bool,
    is_dir: bool,
    existing_parent: Option<PathBuf>,
    ext: Option<String>,
}

fn normalize(raw: &str) -> Option<PathBuf> {
    if raw.chars().any(char::is_control) || raw.encode_utf16().count() > 1024 {
        return None;
    }
    let s = raw.trim();
    let s = ['"', '\'']
        .into_iter()
        .find_map(|q| s.strip_prefix(q)?.strip_suffix(q))
        .unwrap_or(s);
    let decoded;
    let s = if s
        .get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case("file:///"))
    {
        let uri = tauri::Url::parse(s).ok()?;
        if uri.has_host() || uri.query().is_some() || uri.fragment().is_some() {
            return None;
        }
        decoded = uri.to_file_path().ok()?;
        decoded.to_str()?
    } else {
        s
    };
    if !matches!(s.as_bytes(),[drive,b':',b'/'|b'\\',..] if drive.is_ascii_alphabetic())
        || s.chars().any(char::is_control)
        || s[2..].contains([':', '"', '<', '>', '|', '?', '*'])
    {
        return None;
    }
    Some(PathBuf::from(s.replace('/', "\\")))
}

impl LocalPath {
    fn detect(raw: &str) -> Option<Self> {
        let normalized = normalize(raw)?;
        let meta = std::fs::metadata(&normalized).ok();
        let existing_parent = normalized
            .ancestors()
            .skip(1)
            .take(6)
            .find(|p| p.is_dir())
            .map(Path::to_owned);
        let ext = normalized
            .extension()
            .and_then(|v| v.to_str())
            .map(str::to_owned);
        Some(Self {
            exists: meta.is_some(),
            is_file: meta.as_ref().is_some_and(|m| m.is_file()),
            is_dir: meta.is_some_and(|m| m.is_dir()),
            normalized,
            existing_parent,
            ext,
        })
    }
    pub(super) fn description(&self) -> (&'static str, Option<String>) {
        if self.is_dir {
            ("本地文件夹", Some("目录".into()))
        } else if self.is_file {
            ("本地文件", self.ext.clone())
        } else {
            ("本地路径", (!self.exists).then(|| "路径不存在".into()))
        }
    }
    pub(super) fn parent(&self) -> Option<&str> {
        self.normalized.parent()?.to_str()
    }
    pub(super) fn explore(&self, action: &str) -> bool {
        let mut cmd = std::process::Command::new("explorer.exe");
        match action {
            "reveal_in_explorer" if self.is_file && self.normalized.is_file() => {
                cmd.arg(format!("/select,{}", self.normalized.display()));
            }
            "open_folder" => {
                let dir = if self.is_dir {
                    &self.normalized
                } else if let Some(dir) = &self.existing_parent {
                    dir
                } else {
                    return false;
                };
                if !dir.is_dir() {
                    return false;
                }
                cmd.arg(dir);
            }
            _ => return false,
        }
        cmd.spawn().is_ok()
    }
}

enum Entity<'a> {
    OaDemandUrl(&'a str),
    WebUrl(&'a str),
    LocalPath(LocalPath),
    Json,
    DemandText,
    NaturalEnglish,
}
use Entity::*;
pub(super) struct Intent<'a> {
    pub(super) command: Option<&'static str>,
    entities: Vec<(Entity<'a>, i32)>,
}
impl<'a> Intent<'a> {
    pub(super) fn detect(raw: &'a str) -> Self {
        let s = raw.trim();
        let mut entities = vec![];
        if let Some(command) = shell::detect(raw) {
            return Self {
                entities,
                command: Some(command),
            };
        }
        if let Some(p) = LocalPath::detect(raw) {
            entities.push((Entity::LocalPath(p), 100))
        }
        if let Some(u) = extract_demand_url(s) {
            entities.push((OaDemandUrl(u), 100))
        } else if web_url(s).is_some() {
            entities.push((WebUrl(s), 100))
        } else if let [u] = extract_urls(s).as_slice() {
            entities.push((WebUrl(u), 90))
        }
        if s.starts_with(['{', '[']) && serde_json::from_str::<Value>(s).is_ok() {
            entities.push((Json, 100))
        }
        let structured = !entities.is_empty()
            || s.matches(['/', '\\']).count() >= 2
            || ["::", "->", "=>", ":\\", ":/", "http://", "https://"]
                .iter()
                .any(|v| s.contains(v))
            || (s.split_whitespace().count() == 1
                && (s.contains(['.', '_', '/', '\\', '(', ')', '-'])
                    || s.as_bytes()
                        .windows(2)
                        .any(|w| w[0].is_ascii_lowercase() && w[1].is_ascii_uppercase())));
        if demand_text(s) {
            entities.push((DemandText, 90))
        }
        if s.bytes().filter(u8::is_ascii_alphabetic).count() * 100 >= 35 * s.chars().count()
            && s.as_bytes()
                .windows(3)
                .any(|w| w.iter().all(u8::is_ascii_alphabetic))
        {
            entities.push((NaturalEnglish, if structured { 24 } else { 86 }))
        }
        Self {
            entities,
            command: None,
        }
    }
    pub(super) fn url(&self) -> Option<(&'a str, bool)> {
        self.entities.iter().find_map(|(e, _)| match e {
            OaDemandUrl(u) => Some((*u, true)),
            WebUrl(u) => Some((*u, false)),
            _ => None,
        })
    }
    pub(super) fn path(&self) -> Option<&LocalPath> {
        self.entities.iter().find_map(|(e, _)| {
            if let Entity::LocalPath(p) = e {
                Some(p)
            } else {
                None
            }
        })
    }
    pub(super) fn demand(&self) -> bool {
        self.entities.iter().any(|(e, _)| matches!(e, DemandText))
    }
    pub(super) fn recall(
        self,
        item: &mut Candidate,
        raw: &str,
        index: &[crate::utools_index::Command],
    ) {
        if let Some(shell_name) = self.command {
            let danger = shell::is_dangerous_command(raw);
            let cmd = shell_name == "CMD";
            item.add(
                "run_powershell",
                if danger {
                    "仅打开 PowerShell"
                } else {
                    "PowerShell 执行"
                },
                "shell",
                if cmd { 92 } else { 97 },
                None,
            );
            item.add(
                "run_cmd",
                if danger {
                    "仅打开 CMD"
                } else {
                    "CMD 执行"
                },
                "shell",
                if cmd { 97 } else { 92 },
                None,
            );
        }
        let mut english = None;
        let mut json = false;
        for (entity, confidence) in self.entities {
            match entity {
                Entity::LocalPath(p) => {
                    if p.is_file {
                        item.add("reveal_in_explorer", "定位文件", "native", 96, None)
                    }
                    if p.is_dir || p.existing_parent.is_some() {
                        item.add(
                            "open_folder",
                            if p.exists {
                                "打开文件夹"
                            } else {
                                "打开上级目录"
                            },
                            "native",
                            if p.is_dir {
                                96
                            } else if p.is_file {
                                86
                            } else {
                                82
                            },
                            None,
                        )
                    }
                    if p.parent().is_some() {
                        item.add("copy_parent_dir", "复制目录", "native", 70, None)
                    }
                    item.path = Some(p);
                }
                OaDemandUrl(_) => item.add("open_url", "打开链接", "link", 88, None),
                WebUrl(_) => item.add("open_url", "打开链接", "link", 94, None),
                NaturalEnglish => english = Some(confidence),
                Json => json = true,
                DemandText => (),
            }
        }
        let s = raw.trim();
        let hits = crate::utools_index::matches_scored(
            index,
            s,
            item.url.is_some() || !extract_urls(s).is_empty(),
            json,
            english,
        );
        if hits.is_empty() {
            item.add("open_utools", "uTools 匹配", "utools", 34, None)
        }
        for (i, (cmd, score)) in hits.into_iter().enumerate() {
            item.add(
                &format!("utools_cmd:{i}"),
                &cmd.label,
                "utools",
                if self.command.is_some() {
                    score.min(90)
                } else {
                    score
                },
                Some(cmd),
            )
        }
        item.add("open_palette", "命令框", "palette", 30, None);
        let actions = &mut item.hint.actions;
        actions.sort_by_key(|a| std::cmp::Reverse(a.score));
        let mut seen = std::collections::HashSet::new();
        actions.retain(|a| seen.insert(a.id.clone()));
        while actions.len() > 8 {
            let i = actions
                .iter()
                .rposition(|a| a.id != "open_palette")
                .unwrap();
            actions.remove(i);
        }
        actions[0].primary = true;
        if actions
            .iter()
            .any(|a| a.plugin_name.is_some() || a.kind == Some("shell"))
        {
            item.raw_text = Some(raw.into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hint(s: &str) -> ClipboardHint {
        let h = classify_with(s, &Default::default(), &crate::utools_index::fixture())
            .unwrap()
            .hint;
        assert!(h.actions.len() <= 8);
        assert!(h.actions.windows(2).all(|a| a[0].score >= a[1].score));
        assert!(h
            .actions
            .iter()
            .enumerate()
            .all(|(i, a)| a.primary == (i == 0)));
        assert!(h.actions.iter().any(|a| a.id == "open_palette"));
        h
    }
    #[test]
    fn file_directory_and_missing() {
        let exe = std::env::temp_dir().join(format!("island test {}.exe", std::process::id()));
        std::fs::File::create_new(&exe).unwrap();
        let dir = exe.parent().unwrap();
        for s in [
            exe.display().to_string(),
            format!("'{}'", exe.display()),
            format!("\"{}\"", exe.display()),
            tauri::Url::from_file_path(&exe).unwrap().to_string(),
        ] {
            let h = hint(&s);
            assert_eq!((h.kind, h.label), ("local_path", "本地文件"));
            assert_eq!(
                h.actions
                    .iter()
                    .map(|a| a.label.as_str())
                    .collect::<Vec<_>>(),
                [
                    "定位文件",
                    "打开文件夹",
                    "复制目录",
                    "文本悬浮中转",
                    "Datamorph 编辑",
                    "命令框",
                    "有道翻译"
                ]
            );
        }
        let h = hint(&dir.to_str().unwrap().replace('\\', "/"));
        assert_eq!(
            (h.kind, h.label, h.actions[0].label.as_str()),
            ("local_path", "本地文件夹", "打开文件夹")
        );
        std::fs::remove_file(&exe).unwrap();
        let missing = dir.join("nonexistent-clipboard-test").join("missing.ps1");
        let h = hint(missing.to_str().unwrap());
        assert_eq!(
            (h.kind, h.label, h.actions[0].label.as_str()),
            ("local_path", "本地路径", "打开上级目录")
        );
        assert_eq!(
            LocalPath::detect(missing.to_str().unwrap())
                .unwrap()
                .existing_parent
                .as_deref(),
            Some(dir)
        );
    }
    #[test]
    fn reject_unsafe_paths() {
        for s in [
            r"\\server\share",
            r"\\?\D:\file",
            "file://server/share",
            "file:///D:/abc%00",
            "D:/test\n",
            "D:/test\0",
            "D:relative",
            &format!("D:/{}", "x".repeat(1024)),
        ] {
            assert!(normalize(s).is_none(), "{s:?}")
        }
    }
    #[test]
    fn ranking_and_categories() {
        for s in ["Hello world", "How to fix this issue"] {
            assert_eq!(hint(s).actions[0].label, "有道翻译")
        }
        for (s, label) in [
            (r#"{"hello":"world"}"#, "Json 格式化"),
            ("namespace::method()", "文本悬浮中转"),
            ("dynamic-island.exe", "文本悬浮中转"),
            ("https://example.com/test", "打开链接"),
        ] {
            let h = hint(s);
            assert_eq!(h.actions[0].label, label);
            assert_eq!(h.actions.last().unwrap().label, "有道翻译");
        }
        for (s, kind) in [
            ("https://example.com", "web_url"),
            ("D:/sample", "local_path"),
        ] {
            assert_eq!(hint(s).kind, kind);
            let c = ClipboardWatchConfig {
                disabled_kinds: vec![kind.into()],
                ..Default::default()
            };
            assert!(classify(s, &c).is_none())
        }
    }
}
