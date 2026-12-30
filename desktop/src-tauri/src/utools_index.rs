use serde::Deserialize;
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::{Arc, RwLock},
    time::Duration,
};

#[derive(Deserialize)]
struct Header {
    files: Root,
}
#[derive(Deserialize)]
struct Root {
    #[serde(rename = "plugin.json")]
    plugin: Entry,
}
#[derive(Deserialize)]
struct Entry {
    size: u64,
    offset: String,
    #[serde(default)]
    unpacked: bool,
}
#[derive(Deserialize)]
struct Manifest {
    #[serde(rename = "pluginName")]
    name: String,
    features: Vec<Feature>,
}
#[derive(Deserialize)]
struct Feature {
    code: String,
    #[serde(default)]
    explain: String,
    cmds: Vec<Cmd>,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Cmd {
    Trigger(String),
    Rule(Rule),
    Other(serde::de::IgnoredAny),
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rule {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    label: String,
    min_length: Option<usize>,
    max_length: Option<usize>,
}

fn manifest(mut f: impl Read + Seek) -> Option<Manifest> {
    let mut word = || {
        let mut b = [0; 4];
        f.read_exact(&mut b).ok()?;
        Some(u32::from_le_bytes(b) as u64)
    };
    if word()? != 4 {
        return None;
    }
    let header = word()?;
    let payload = word()?;
    let len = word()?;
    if len > 4 * 1024 * 1024 || payload != 4 + len.next_multiple_of(4) || header != 4 + payload {
        return None;
    }
    let mut buf = vec![0; len as usize];
    f.read_exact(&mut buf).ok()?;
    let entry = serde_json::from_slice::<Header>(&buf).ok()?.files.plugin;
    if entry.unpacked || entry.size > 256 * 1024 {
        return None;
    }
    let start = (8 + header).checked_add(entry.offset.parse().ok()?)?;
    if start.checked_add(entry.size)? > f.seek(SeekFrom::End(0)).ok()? {
        return None;
    }
    f.seek(SeekFrom::Start(start)).ok()?;
    buf.resize(entry.size as usize, 0);
    f.read_exact(&mut buf).ok()?;
    serde_json::from_slice(&buf).ok()
}

pub(crate) struct Command {
    pub plugin: String,
    pub label: String,
    pub keyword: Option<String>,
    code: String,
    rule: Rule,
}
fn commands(m: Manifest) -> Vec<Command> {
    let mut out = vec![];
    // Bound repeated metadata when one feature declares many commands.
    if m.name.len() > 256 {
        return out;
    }
    for f in m.features {
        if f.code.len() > 512 || f.explain.len() > 1024 {
            continue;
        }
        let triggers: Vec<_> = f
            .cmds
            .iter()
            .filter_map(|c| match c {
                Cmd::Trigger(s)
                    if !s.trim().is_empty()
                        && s.chars().count() <= 120
                        && !s.contains(char::is_control) =>
                {
                    Some(s.clone())
                }
                _ => None,
            })
            .collect();
        let keyword = ["飞书邮件超链接", "json", "有道翻译", "翻译"]
            .iter()
            .find_map(|w| triggers.iter().find(|s| s.eq_ignore_ascii_case(w)))
            .or_else(|| triggers.first())
            .cloned();
        for cmd in f.cmds {
            let Cmd::Rule(rule) = cmd else { continue };
            if !matches!(rule.kind.as_str(), "regex" | "over") {
                continue;
            }
            let label = if rule.label.is_empty() {
                &f.explain
            } else {
                &rule.label
            };
            if label.len() > 1024 {
                continue;
            }
            out.push(Command {
                plugin: m.name.clone(),
                label: label.clone(),
                code: f.code.clone(),
                keyword: keyword.clone(),
                rule,
            })
        }
    }
    out
}
#[derive(Default)]
pub(crate) struct Index {
    pub commands: Vec<Command>,
    // One list per feature, including features without regex/over commands.
    aliases: Vec<Vec<String>>,
    incomplete: bool,
}
impl Index {
    fn has_feature(&self, plugin_name: &str, label: &str) -> bool {
        !plugin_name.trim().is_empty()
            && !label.trim().is_empty()
            && self
                .commands
                .iter()
                .any(|cmd| cmd.plugin == plugin_name && cmd.rule.label == label)
    }
    fn add(&mut self, manifest: Manifest) {
        for feature in &manifest.features {
            self.aliases.push(
                feature
                    .cmds
                    .iter()
                    .filter_map(|cmd| match cmd {
                        Cmd::Trigger(s) => Some(s.to_lowercase()),
                        Cmd::Rule(r) => Some(r.label.to_lowercase()),
                        Cmd::Other(_) => None,
                    })
                    .collect(),
            );
        }
        self.commands.extend(commands(manifest));
    }
    fn count(&self, keyword: &str) -> usize {
        let key = keyword.trim().to_lowercase();
        if key.is_empty() {
            return 0;
        }
        self.aliases
            .iter()
            .filter(|names| names.iter().any(|name| name.contains(&key)))
            .count()
    }
    pub(crate) fn unique(&self, keyword: Option<&str>) -> bool {
        !self.incomplete && keyword.is_some_and(|s| self.count(s) == 1)
    }
    #[cfg(test)]
    pub(crate) fn add_fixture(&mut self, value: serde_json::Value) {
        self.add(serde_json::from_value(value).unwrap());
    }
}
static CACHE: std::sync::LazyLock<RwLock<Arc<Index>>> =
    std::sync::LazyLock::new(|| RwLock::new(Arc::new(Index::default())));
pub(crate) fn current() -> Arc<Index> {
    CACHE.read().unwrap().clone()
}
pub(crate) fn has_feature(plugin_name: &str, label: &str) -> bool {
    current().has_feature(plugin_name, label)
}

fn scan(dir: &Path, previous: &mut Option<(usize, std::time::SystemTime)>) -> Option<Index> {
    let mut paths = Vec::new();
    let mut latest = std::time::UNIX_EPOCH;
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            if !p
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("asar"))
                || !e.file_type().is_ok_and(|t| t.is_file())
            {
                continue;
            }
            if let Ok(time) = e.metadata().and_then(|m| m.modified()) {
                latest = latest.max(time)
            }
            paths.push(p);
        }
    }
    let stamp = (paths.len(), latest);
    if *previous == Some(stamp) {
        return None;
    }
    *previous = Some(stamp);
    paths.sort();
    let mut index = Index::default();
    for path in paths {
        match File::open(path).ok().and_then(manifest) {
            Some(m) => index.add(m),
            None => index.incomplete = true,
        }
    }
    Some(index)
}
pub(crate) fn start() {
    let Some(root) = std::env::var_os("APPDATA") else {
        return;
    };
    let dir = Path::new(&root).join(r"uTools\plugins");
    let _ = std::thread::Builder::new()
        .name("utools-index".into())
        .spawn(move || {
            let mut stamp = None;
            loop {
                if let Some(index) = scan(&dir, &mut stamp) {
                    *CACHE.write().unwrap() = Arc::new(index)
                }
                std::thread::sleep(Duration::from_secs(30))
            }
        });
}

// No plugin-supplied pattern is executed. Each slot has a fixed semantic priority.
pub(crate) fn matches_scored<'a>(
    index: &'a [Command],
    s: &str,
    has_url: bool,
    json: bool,
    english: Option<i32>,
) -> Vec<(&'a Command, i32)> {
    let n = s.encode_utf16().count();
    let mail = has_url || s.contains("邮件") || s.contains("问题链接");
    let mut slots = [None; 5];
    for cmd in index {
        let r = &cmd.rule;
        if r.min_length.is_some_and(|m| n < m) || r.max_length.is_some_and(|m| n > m) {
            continue;
        }
        let slot = match (cmd.plugin.as_str(), cmd.label.as_str()) {
            ("feishu-mail-link", "转为飞书邮件超链接") if mail => 0,
            ("Datamorph", "Json 格式化") if json => 1,
            ("有道翻译", "有道翻译") if english.is_some() => 2,
            (_, "文本悬浮中转") if r.kind == "over" && cmd.code == "pindata" => 3,
            ("Datamorph", "Datamorph 编辑") if r.kind == "over" => 4,
            _ => continue,
        };
        slots[slot] = Some(cmd);
    }
    let scores = [84, 94, english.unwrap_or_default(), 46, 46];
    slots
        .into_iter()
        .zip(scores)
        .filter_map(|(cmd, score)| Some((cmd?, score)))
        .collect()
}
#[cfg(test)]
fn matches<'a>(index: &'a [Command], s: &str, url: bool) -> Vec<&'a Command> {
    let json = s.starts_with(['{', '[']) && serde_json::from_str::<serde_json::Value>(s).is_ok();
    matches_scored(
        index,
        s,
        url,
        json,
        (!url && !json && s.is_ascii()).then_some(86),
    )
    .into_iter()
    .map(|v| v.0)
    .collect()
}

#[cfg(test)]
pub(crate) fn fixture() -> Vec<Command> {
    [("feishu-mail-link","转为飞书邮件超链接","飞书邮件超链接"),("Datamorph","Json 格式化","json"),("有道翻译","有道翻译","翻译"),("剪贴板","文本悬浮中转",""),("Datamorph","Datamorph 编辑","")].into_iter().flat_map(|(plugin,label,trigger)|{
 let value=serde_json::json!({"pluginName":plugin,"features":[{"code":"pindata","cmds":[trigger,{"type":"over","label":label}]}]});
 commands(serde_json::from_value(value).unwrap())
 }).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    fn archive() -> Vec<u8> {
        let body=r#"{"pluginName":"Datamorph","features":[{"code":"json","cmds":["json",{"type":"regex","label":"Json 格式化","minLength":2,"maxLength":20},{"type":"over","label":"Datamorph 编辑"},{"type":"files"}]}]}"#.as_bytes();
        let header = serde_json::json!({"files":{"plugin.json":{"offset":"0","size":body.len()}}})
            .to_string();
        let len = header.len() as u32;
        let payload = 4 + len.next_multiple_of(4);
        let mut data: Vec<_> = [4, payload + 4, payload, len]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        data.extend(header.as_bytes());
        data.resize(12 + payload as usize, 0);
        data.extend(body);
        data
    }
    #[test]
    fn parses_public_commands() {
        let c = commands(manifest(Cursor::new(archive())).unwrap());
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].plugin, "Datamorph");
        assert_eq!(c[0].keyword.as_deref(), Some("json"));
        assert_eq!(
            (c[0].rule.min_length, c[0].rule.max_length),
            (Some(2), Some(20))
        );
        assert_eq!(c[1].rule.kind, "over");
    }
    #[test]
    fn bounded_archive() {
        let mut bytes = archive();
        bytes.pop();
        assert!(manifest(Cursor::new(&bytes)).is_none());
        bytes[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(manifest(Cursor::new(bytes)).is_none());
        assert!(manifest(Cursor::new([0; 8])).is_none())
    }
    #[test]
    fn exact_feature_pair() {
        let index = Index {
            commands: fixture(),
            ..Default::default()
        };
        assert!(index.has_feature("Datamorph", "Json 格式化"));
        assert!(!index.has_feature("Datamorph", "翻译"));
        assert!(!index.has_feature("Datamorph", "Json"));
        assert!(!index.has_feature("", ""));
    }
    #[test]
    fn priorities() {
        let c = fixture();
        for (s, url, label) in [
            ("https://example.com", true, "转为飞书邮件超链接"),
            ("[1]", false, "Json 格式化"),
            ("hello there", false, "有道翻译"),
            ("中文", false, "文本悬浮中转"),
        ] {
            let hits = matches(&c, s, url);
            assert_eq!(hits[0].label, label);
            assert_eq!(hits[hits.len() - 2].label, "文本悬浮中转");
            assert_eq!(hits.last().unwrap().label, "Datamorph 编辑")
        }
    }
    #[test]
    fn local_inventory() {
        if let Some(root) = std::env::var_os("APPDATA") {
            let mut stamp = None;
            let dir = Path::new(&root).join(r"uTools\plugins");
            let index = scan(&dir, &mut stamp).unwrap();
            for key in ["飞书邮件超链接", "json", "翻译"] {
                println!(
                    "{key}: features={} autoSubmit={}",
                    index.count(key),
                    index.unique(Some(key))
                );
            }
            let c = index.commands;
            for (sample, url) in [
                ("https://example.org/mail/12345", true),
                ("[1,2]", false),
                ("Hello world", false),
                ("你好", false),
            ] {
                println!(
                    "{:?}",
                    matches(&c, sample, url)
                        .iter()
                        .map(|v| (&v.label, &v.keyword))
                        .collect::<Vec<_>>()
                );
            }
            println!(
                "ASAR={} commands={} regex={} over={}",
                stamp.unwrap().0,
                c.len(),
                c.iter().filter(|v| v.rule.kind == "regex").count(),
                c.iter().filter(|v| v.rule.kind == "over").count()
            );
            assert!(scan(&dir, &mut stamp).is_none());
        }
    }
}
