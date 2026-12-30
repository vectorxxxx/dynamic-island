pub(crate) use crate::workflow_registry::configured_workflows;
use crate::{agents, state::Shared, workflow_registry};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{atomic::Ordering, Arc},
};
use tauri::{AppHandle, Emitter, State};

pub const NATIVE: [&str; 3] = ["codex", "claude", "antigravity"];
const DEFAULT_FALLBACK_GROUP: &str = "本地技能";
const DEFAULT_SKILL_PROMPT: &str =
    "请先说明该技能的用途，询问我本次任务的具体目标，等待我确认后再执行。";

impl Shared {
    pub fn monitors(&self, agent: &str) -> bool {
        NATIVE
            .iter()
            .position(|a| *a == agent)
            .is_some_and(|i| self.monitor_mask.load(Ordering::Acquire) & (1 << i) != 0)
    }
}

/// Configurable rule for splitting `agents/openai.yaml` `interface.display_name`
/// into a workflow group and short display title.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SkillNameRule {
    pub enabled: bool,
    pub separator: String,
    /// 1-based segment index for `group`; `0` always uses `fallback_group`.
    pub group_segment: usize,
    /// 1-based segment index for `title`; `0` keeps the full `display_name`.
    pub title_segment: usize,
    pub fallback_group: String,
}

impl Default for SkillNameRule {
    fn default() -> Self {
        Self {
            enabled: true,
            separator: "|".into(),
            group_segment: 2,
            title_segment: 3,
            fallback_group: DEFAULT_FALLBACK_GROUP.into(),
        }
    }
}

fn rule_path(choices_path: &Path) -> PathBuf {
    choices_path.with_file_name("skill-name-rule.json")
}

fn normalize_rule(mut rule: SkillNameRule) -> Result<SkillNameRule, String> {
    if rule.separator.contains(['\n', '\r', '\0']) {
        return Err("分隔符不能包含换行或空字符".into());
    }
    if rule.separator.chars().count() > 16 {
        return Err("分隔符最多 16 个字符".into());
    }
    if rule.enabled && rule.separator.is_empty() {
        return Err("启用自动拆分时分隔符不能为空".into());
    }
    if rule.group_segment > 10 || rule.title_segment > 10 {
        return Err("段号范围需为 0～10".into());
    }
    let fallback = rule.fallback_group.trim().to_owned();
    if fallback.chars().count() > 32 {
        return Err("默认分组最多 32 个字符".into());
    }
    rule.fallback_group = if fallback.is_empty() {
        DEFAULT_FALLBACK_GROUP.into()
    } else {
        fallback
    };
    Ok(rule)
}

fn load_rule(path: &Path) -> Result<SkillNameRule, String> {
    match fs::read(path) {
        Ok(bytes) => {
            let parsed: SkillNameRule =
                serde_json::from_slice(&bytes).map_err(|e| format!("无法解析技能命名规则：{e}"))?;
            normalize_rule(parsed)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(SkillNameRule::default()),
        Err(e) => Err(e.to_string()),
    }
}

fn save_rule(path: &Path, rule: &SkillNameRule) -> std::io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(rule)?)?;
    fs::rename(tmp, path)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct SkillMeta {
    display_name: Option<String>,
    default_prompt: Option<String>,
}

fn unquote_yaml_scalar(raw: &str) -> String {
    let s = raw.trim();
    if let Some(rest) = s.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = rest.chars();
        while let Some(ch) = chars.next() {
            match ch {
                '\\' => match chars.next() {
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => break,
                },
                '"' => break,
                other => out.push(other),
            }
        }
        return out;
    }
    if let Some(rest) = s.strip_prefix('\'') {
        let mut out = String::new();
        let mut chars = rest.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '\'' {
                if chars.peek() == Some(&'\'') {
                    chars.next();
                    out.push('\'');
                } else {
                    break;
                }
            } else {
                out.push(ch);
            }
        }
        return out;
    }
    // Strip trailing inline YAML comment only when preceded by whitespace.
    let mut end = s.len();
    let bytes = s.as_bytes();
    for i in 1..bytes.len() {
        if bytes[i] == b'#' && bytes[i - 1].is_ascii_whitespace() {
            end = i;
            break;
        }
    }
    s[..end].trim().to_owned()
}

fn clean_meta_value(value: String, max_chars: usize) -> Option<String> {
    let cleaned = value.replace('\0', "").trim().to_owned();
    if cleaned.is_empty() {
        None
    } else if cleaned.chars().count() > max_chars {
        Some(cleaned.chars().take(max_chars).collect())
    } else {
        Some(cleaned)
    }
}

fn parse_openai_yaml(content: &str) -> SkillMeta {
    let text = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut meta = SkillMeta::default();
    let mut in_interface = false;
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            i += 1;
            continue;
        }
        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
        if indent == 0 {
            in_interface = trimmed == "interface:" || trimmed.starts_with("interface: ");
            i += 1;
            continue;
        }
        if !in_interface {
            i += 1;
            continue;
        }
        if let Some((key, rest)) = trimmed.split_once(':') {
            let key = key.trim();
            if key == "display_name" || key == "default_prompt" {
                let raw = rest.trim();
                let value = if matches!(raw, "|" | "|-" | "|+" | ">" | ">-" | ">+") {
                    let folded = raw.starts_with('>');
                    let mut block = Vec::new();
                    i += 1;
                    while i < lines.len() {
                        let next = lines[i];
                        let next_trimmed = next.trim();
                        let next_indent = next.len() - next.trim_start_matches([' ', '\t']).len();
                        if !next_trimmed.is_empty() && next_indent <= indent {
                            break;
                        }
                        block.push(next_trimmed);
                        i += 1;
                    }
                    let joined = if folded {
                        block.join(" ")
                    } else {
                        block.join("\n")
                    };
                    if key == "display_name" {
                        meta.display_name = clean_meta_value(joined, 128);
                    } else {
                        meta.default_prompt = clean_meta_value(joined, 4000);
                    }
                    continue;
                } else {
                    unquote_yaml_scalar(raw)
                };
                if key == "display_name" {
                    meta.display_name = clean_meta_value(value, 128);
                } else {
                    meta.default_prompt = clean_meta_value(value, 4000);
                }
            }
        }
        i += 1;
    }
    meta
}

fn read_skill_meta(skill_md: &Path) -> SkillMeta {
    let Some(dir) = skill_md.parent() else {
        return SkillMeta::default();
    };
    let yaml_path = dir.join("agents").join("openai.yaml");
    match fs::read_to_string(yaml_path) {
        Ok(content) => parse_openai_yaml(&content),
        Err(_) => SkillMeta::default(),
    }
}

fn resolve_skill_display(
    fallback_name: &str,
    meta: &SkillMeta,
    rule: &SkillNameRule,
) -> (String, String) {
    let fallback_group = if rule.fallback_group.trim().is_empty() {
        DEFAULT_FALLBACK_GROUP
    } else {
        rule.fallback_group.trim()
    };
    let Some(display_name) = meta
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return (fallback_group.to_owned(), fallback_name.to_owned());
    };
    if !rule.enabled || rule.separator.is_empty() || !display_name.contains(&rule.separator) {
        return (fallback_group.to_owned(), display_name.to_owned());
    }
    let segments: Vec<&str> = display_name
        .split(&rule.separator)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let group = if rule.group_segment > 0 {
        segments
            .get(rule.group_segment - 1)
            .copied()
            .unwrap_or(fallback_group)
    } else {
        fallback_group
    };
    let title = if rule.title_segment > 0 {
        segments
            .get(rule.title_segment - 1)
            .copied()
            .unwrap_or(display_name)
    } else {
        display_name
    };
    (group.to_owned(), title.to_owned())
}

type Choices = BTreeMap<String, bool>;
fn load(path: &Path) -> Result<Choices, String> {
    match fs::read(path) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).map_err(|e| format!("无法解析本地开关配置：{e}"))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Choices::new()),
        Err(e) => Err(e.to_string()),
    }
}
fn save(path: &Path, choices: &Choices) -> std::io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(choices)?)?;
    fs::rename(tmp, path)
}

fn folders(root: &Path) -> Vec<PathBuf> {
    let mut paths = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && !p.file_name().unwrap().to_string_lossy().starts_with('.'))
        .collect::<Vec<_>>();
    paths.sort();
    paths
}
fn discover(home: &Path) -> BTreeMap<String, PathBuf> {
    let mut skills = BTreeMap::new();
    let mut roots = [
        ".agents/skills",
        ".codex/skills",
        ".claude/skills",
        ".gemini/skills",
        ".gemini/antigravity/skills",
        ".codex/skills/.system",
    ]
    .map(|p| home.join(p))
    .to_vec();
    for cache in [".codex/plugins/cache", ".claude/plugins/cache"] {
        for market in folders(&home.join(cache)) {
            for plugin in folders(&market) {
                if let Some(version) = folders(&plugin)
                    .into_iter()
                    .filter(|v| v.join("skills").is_dir())
                    .max_by_key(|v| v.metadata().and_then(|m| m.modified()).ok())
                {
                    roots.push(version.join("skills"));
                }
            }
        }
    }
    let mut physical = BTreeMap::new();
    for root in roots {
        for dir in folders(&root) {
            let file = dir.join("SKILL.md");
            if file.is_file() {
                if let Some(name) = dir.file_name().and_then(|n| n.to_str()) {
                    // Multiple host roots and temporary migration aliases may
                    // point at the very same file. Prefer its real directory name.
                    let target = fs::canonicalize(&file).unwrap_or_else(|_| file.clone());
                    let canonical = target.parent().and_then(Path::file_name);
                    if let Some(previous) = physical.get(&target) {
                        if previous == name || canonical != Some(std::ffi::OsStr::new(name)) {
                            continue;
                        }
                        skills.remove(previous);
                    }
                    if !skills.contains_key(name) {
                        physical.insert(target, name.to_owned());
                        skills.insert(name.to_owned(), file);
                    }
                }
            }
        }
    }
    skills
}

fn merge(
    home: &Path,
    choices: &Choices,
    rule: &SkillNameRule,
    mut flows: Vec<Value>,
) -> Vec<Value> {
    let files = discover(home);
    let preset_ids = flows
        .iter()
        .filter_map(|w| w["id"].as_str().map(String::from))
        .collect::<std::collections::HashSet<_>>();
    let mut presets = std::collections::HashSet::new();
    for w in &mut flows {
        let name = w["skill"].as_str().unwrap();
        presets.insert(name.to_owned());
        let file = files.get(name);
        w["localPath"] = json!(file);
        w["enabled"] = json!(choices
            .get(w["id"].as_str().unwrap())
            .copied()
            .unwrap_or(w["enabled"] == true));
    }
    for (name, file) in files {
        let id = format!("skill-{name}");
        if preset_ids.contains(&id) || presets.contains(&name) {
            continue;
        }
        let meta = read_skill_meta(&file);
        let (group, title) = resolve_skill_display(&name, &meta, rule);
        let prompt = meta
            .default_prompt
            .as_deref()
            .unwrap_or(DEFAULT_SKILL_PROMPT);
        let mut entry = json!({
            "id": id,
            "title": title,
            "skill": name,
            "group": group,
            "aliases": [],
            "enabled": choices.get(&id).copied().unwrap_or(false),
            "localPath": file,
            "contextMode": "none",
            "entryPoints": ["island", "utools", "quicker"],
            "requiresApproval": true,
            "defaultPrompt": prompt,
        });
        if let Some(raw) = meta.display_name {
            entry["rawDisplayName"] = json!(raw);
        }
        flows.push(entry);
    }
    flows
}

pub fn refresh(
    shared: &Shared,
    change: Option<(Vec<String>, bool)>,
    name_rule: Option<SkillNameRule>,
) -> Result<Value, String> {
    let home = dirs::home_dir().ok_or("无法定位用户目录")?;
    let path = dirs::data_local_dir()
        .ok_or("无法定位配置目录")?
        .join("DynamicIsland/integrations.json");
    refresh_at(
        shared,
        change,
        name_rule,
        &home,
        &path,
        &workflow_registry::path()?,
    )
}

fn refresh_at(
    shared: &Shared,
    change: Option<(Vec<String>, bool)>,
    name_rule: Option<SkillNameRule>,
    home: &Path,
    path: &Path,
    registry_path: &Path,
) -> Result<Value, String> {
    let rescan = change.is_none();
    let registry = workflow_registry::load(registry_path)?;
    let scan = rescan.then(|| crate::agent_inventory::Inventory::scan(home));
    let mut inventory = shared.inventory.lock().unwrap();
    let mut hub = shared.hub.lock().unwrap();
    let mut choices = load(path)?;
    let rpath = rule_path(path);
    let active_rule = if let Some(rule) = name_rule {
        let normalized = normalize_rule(rule)?;
        save_rule(&rpath, &normalized).map_err(|e| format!("无法保存命名规则：{e}"))?;
        normalized
    } else {
        load_rule(&rpath)?
    };
    let mut flows = merge(home, &choices, &active_rule, registry.workflows);
    if let Some((ids, on)) = change {
        for id in ids {
            if let Some(w) = flows.iter_mut().find(|w| w["id"] == id) {
                w["enabled"] = json!(on);
            } else if !inventory.accepts(&id) {
                return Err("列表已变化，请重新扫描".into());
            }
            choices.insert(id, on);
        }
        save(path, &choices).map_err(|e| format!("无法保存开关：{e}"))?;
    }
    if let Some(scan) = scan {
        *inventory = scan;
    }
    let agents = inventory.configure(shared, &choices);
    let skills = flows
        .iter()
        .map(|w| {
            let path = w["localPath"].as_str().map(Path::new);
            let source = path
                .and_then(|p| p.strip_prefix(home).ok())
                .and_then(Path::parent)
                .and_then(Path::parent)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            json!({
                "id": w["id"],
                "title": w["title"],
                "group": w["group"],
                "skill": w["skill"],
                "rawDisplayName": w["rawDisplayName"],
                "enabled": w["enabled"],
                "detected": path.is_some(),
                "source": source,
            })
        })
        .collect::<Vec<_>>();
    workflow_registry::publish(&flows, registry.demand_url_prefixes);
    hub.workflows = flows;
    Ok(json!({
        "agents": agents,
        "skills": skills,
        "nameRule": active_rule,
    }))
}

#[tauri::command]
pub async fn integrations(
    app: AppHandle,
    state: State<'_, Arc<Shared>>,
    change: Option<(Vec<String>, bool)>,
    name_rule: Option<SkillNameRule>,
) -> Result<Value, String> {
    let result = refresh(&state, change, name_rule)?;
    agents::emit_state(&state, &app);
    let workflows = state.hub.lock().unwrap().workflows("");
    let _ = app.emit("workflows:update", &workflows["workflows"]);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Read-only local inventory"]
    fn inventory_smoke() {
        let home = dirs::home_dir().unwrap();
        let registry = workflow_registry::load(&workflow_registry::path().unwrap()).unwrap();
        let configured = registry.workflows.len();
        let choices = load(
            &dirs::data_local_dir()
                .unwrap()
                .join("DynamicIsland/integrations.json"),
        )
        .unwrap();
        let flows = merge(
            &home,
            &choices,
            &SkillNameRule::default(),
            registry.workflows,
        );
        assert!(flows.iter().all(|w| choices
            .get(w["id"].as_str().unwrap())
            .is_none_or(|&on| w["enabled"] == on)));
        assert!(flows[..configured]
            .iter()
            .all(|v| v["localPath"].is_string()));
        let unique = flows
            .iter()
            .filter_map(|v| v["localPath"].as_str())
            .map(|p| fs::canonicalize(p).unwrap())
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(
            unique.len(),
            flows.iter().filter(|w| w["localPath"].is_string()).count()
        );
        let found = flows.iter().filter(|w| w["localPath"].is_string()).count();
        println!(
            "detected={found}, total={}, configured={configured}, active={}",
            flows.len(),
            flows.iter().filter(|w| w["enabled"] == true).count()
        );
        assert!(found > 0);
    }

    #[test]
    fn parse_openai_yaml_handles_quotes_comments_blocks_and_sections() {
        let sample = concat!(
            "\u{feff}interface:\r\n",
            "  display_name: \"示例 | 运维 | 文档\\\"标准版\\\" # 示例\" # trailing\r\n",
            "  default_prompt: >-\r\n",
            "    第一行\r\n",
            "    第二行\r\n",
            "policy:\r\n",
            "  display_name: \"不应读取\"\r\n",
        );
        let meta = parse_openai_yaml(sample);
        assert_eq!(
            meta.display_name.as_deref(),
            Some("示例 | 运维 | 文档\"标准版\" # 示例")
        );
        assert_eq!(meta.default_prompt.as_deref(), Some("第一行 第二行"));

        let single = "interface:\n  display_name: '通用 | 故障 | O''Reilly'\n";
        assert_eq!(
            parse_openai_yaml(single).display_name.as_deref(),
            Some("通用 | 故障 | O'Reilly")
        );

        let unquoted = "interface:\n  display_name: 运维 | 巡检 # 注释\n";
        assert_eq!(
            parse_openai_yaml(unquoted).display_name.as_deref(),
            Some("运维 | 巡检")
        );
    }

    #[test]
    fn resolve_skill_display_respects_configurable_rule() {
        let meta = SkillMeta {
            display_name: Some("示例 | 运维 | 文件整理".into()),
            default_prompt: None,
        };
        assert_eq!(
            resolve_skill_display("sample-sort", &meta, &SkillNameRule::default()),
            ("运维".into(), "文件整理".into())
        );

        let custom = SkillNameRule {
            enabled: true,
            separator: "/".into(),
            group_segment: 1,
            title_segment: 2,
            fallback_group: "自定义".into(),
        };
        let slash = SkillMeta {
            display_name: Some("数据 / 导出工具".into()),
            default_prompt: None,
        };
        assert_eq!(
            resolve_skill_display("export-tool", &slash, &custom),
            ("数据".into(), "导出工具".into())
        );

        let disabled = SkillNameRule {
            enabled: false,
            ..custom.clone()
        };
        assert_eq!(
            resolve_skill_display("sample-sort", &meta, &disabled),
            ("自定义".into(), "示例 | 运维 | 文件整理".into())
        );

        let plain = SkillMeta {
            display_name: Some("Diagnosing Bugs".into()),
            default_prompt: None,
        };
        assert_eq!(
            resolve_skill_display("diagnosing-bugs", &plain, &SkillNameRule::default()),
            ("本地技能".into(), "Diagnosing Bugs".into())
        );

        let no_meta = SkillMeta::default();
        assert_eq!(
            resolve_skill_display("raw-skill", &no_meta, &SkillNameRule::default()),
            ("本地技能".into(), "raw-skill".into())
        );

        let zero_seg = SkillNameRule {
            enabled: true,
            separator: "|".into(),
            group_segment: 0,
            title_segment: 0,
            fallback_group: "技能组".into(),
        };
        assert_eq!(
            resolve_skill_display("sample-sort", &meta, &zero_seg),
            ("技能组".into(), "示例 | 运维 | 文件整理".into())
        );

        let out_of_range = SkillNameRule {
            enabled: true,
            separator: "|".into(),
            group_segment: 9,
            title_segment: 8,
            fallback_group: "兜底".into(),
        };
        assert_eq!(
            resolve_skill_display("sample-sort", &meta, &out_of_range),
            ("兜底".into(), "示例 | 运维 | 文件整理".into())
        );

        let spaced_dash = SkillNameRule {
            enabled: true,
            separator: " - ".into(),
            group_segment: 1,
            title_segment: 2,
            fallback_group: "本地技能".into(),
        };
        let dash_meta = SkillMeta {
            display_name: Some("demo-tools - 文档-flow".into()),
            default_prompt: None,
        };
        assert_eq!(
            resolve_skill_display("demo-tools", &dash_meta, &spaced_dash),
            ("demo-tools".into(), "文档-flow".into())
        );
    }

    #[test]
    fn normalize_rule_rejects_invalid_values() {
        assert!(normalize_rule(SkillNameRule {
            enabled: true,
            separator: "".into(),
            ..Default::default()
        })
        .is_err());
        assert!(normalize_rule(SkillNameRule {
            separator: "a\nb".into(),
            ..Default::default()
        })
        .is_err());
        assert!(normalize_rule(SkillNameRule {
            group_segment: 11,
            ..Default::default()
        })
        .is_err());
        let ok = normalize_rule(SkillNameRule {
            fallback_group: "   ".into(),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(ok.fallback_group, "本地技能");
    }

    #[test]
    fn discovery_and_preferences_survive_restart() {
        let home = std::env::temp_dir().join(format!(
            "island-skills-{}-{}",
            std::process::id(),
            crate::state::now_ms()
        ));
        let path = home.join("prefs.json");
        for dir in [
            ".codex/sessions",
            ".agents/skills/demo",
            ".codex/skills/demo",
            ".codex/skills/sample-summary",
            ".codex/plugins/cache/vendor/addon/1/skills/example",
        ] {
            fs::create_dir_all(home.join(dir)).unwrap();
            fs::write(home.join(dir).join("SKILL.md"), "").unwrap();
        }
        fs::create_dir_all(home.join(".agents/skills/demo/agents")).unwrap();
        fs::write(
            home.join(".agents/skills/demo/agents/openai.yaml"),
            "interface:\n  display_name: \"示例 | 运维 | 示例流程\"\n  default_prompt: \"执行示例流程\"\n",
        )
        .unwrap();
        let registry_path = home.join("workflows.json");
        let registry = json!({"version":1, "updatedAt":"2026-01-01T00:00:00Z",
        "hub":"http://127.0.0.1:8787", "workflows":[{
            "id":"summary","title":"汇总","group":"文档","skill":"sample-summary","aliases":["sum"],
            "contextMode":"none","enabled":false,"entryPoints":["island"],"requiresApproval":true,
            "defaultPrompt":"汇总样例"
        }]});
        fs::write(&registry_path, registry.to_string()).unwrap();
        let shared = Shared::new();
        let result = refresh_at(&shared, None, None, &home, &path, &registry_path).unwrap();
        let skills = result["skills"].as_array().unwrap();
        assert_eq!(skills.iter().filter(|w| w["skill"] == "demo").count(), 1);
        let demo = skills.iter().find(|w| w["skill"] == "demo").unwrap();
        assert_eq!(demo["enabled"], false);
        assert_eq!(demo["source"], ".agents/skills");
        assert_eq!(demo["group"], "运维");
        assert_eq!(demo["title"], "示例流程");
        assert!(skills.iter().any(|w| w["skill"] == "example"));
        assert!(skills.iter().any(|w| w["id"] == "summary"
            && w["source"] == ".codex/skills"
            && w["enabled"] == false));
        for (key, on) in [("skill-demo", true), ("agent-codex", false)] {
            refresh_at(
                &shared,
                Some((vec![key.into()], on)),
                None,
                &home,
                &path,
                &registry_path,
            )
            .unwrap();
        }
        let custom_rule = SkillNameRule {
            enabled: true,
            separator: "|".into(),
            group_segment: 1,
            title_segment: 3,
            fallback_group: "未分组".into(),
        };
        refresh_at(
            &shared,
            None,
            Some(custom_rule.clone()),
            &home,
            &path,
            &registry_path,
        )
        .unwrap();
        let restarted = Shared::new();
        let reloaded = refresh_at(&restarted, None, None, &home, &path, &registry_path).unwrap();
        assert!(!restarted.monitors("codex") && restarted.monitors("claude"));
        assert_eq!(reloaded["nameRule"]["groupSegment"], 1);
        assert_eq!(reloaded["nameRule"]["fallbackGroup"], "未分组");
        let public = restarted.hub.lock().unwrap().workflows("skill-demo");
        assert_eq!(public["workflows"][0]["skill"], "demo");
        assert_eq!(public["workflows"][0]["group"], "示例");
        assert_eq!(public["workflows"][0]["title"], "示例流程");
        assert_eq!(public["workflows"][0]["defaultPrompt"], "执行示例流程");
        assert!(!public.to_string().contains("localPath"));
        assert!(!public.to_string().contains("rawDisplayName"));
        // Verify integrations.json remains a plain boolean map for backward compatibility.
        let raw_choices: BTreeMap<String, bool> =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(raw_choices.get("skill-demo"), Some(&true));
        fs::remove_dir_all(home).unwrap();
    }
}
