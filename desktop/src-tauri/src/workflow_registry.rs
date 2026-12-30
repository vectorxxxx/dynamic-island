//! The bundled app contains no business presets. Only trusted, per-user
//! configuration can add a preset; paths always come from local discovery.
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::RwLock,
};

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Registry {
    version: u8,
    #[serde(rename = "updatedAt")]
    updated_at: String,
    hub: String,
    pub workflows: Vec<Value>,
    #[serde(default)]
    pub demand_url_prefixes: Vec<String>,
}

static ACTIVE: RwLock<(Vec<Value>, Vec<String>)> = RwLock::new((Vec::new(), Vec::new()));

pub(crate) fn path() -> Result<PathBuf, String> {
    if let Some(p) = std::env::var_os("DYNAMIC_ISLAND_WORKFLOWS").filter(|s| !s.is_empty()) {
        return Ok(p.into());
    }
    #[cfg(windows)]
    let base = dirs::data_local_dir();
    #[cfg(not(windows))]
    let base = dirs::config_dir();
    base.map(|p| p.join("DynamicIsland/workflows.json"))
        .ok_or_else(|| "无法定位工作流配置目录".into())
}

pub(crate) fn load(p: &Path) -> Result<Registry, String> {
    let raw = match fs::read_to_string(p) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Registry::default()),
        Err(e) => return Err(format!("无法读取工作流注册表：{e}")),
    };
    let mut registry: Registry = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("工作流注册表解析失败（第 {} 行）", e.line()))?;
    if registry.version != 1
        || !registry.updated_at.contains('T')
        || !crate::hub::time_ok(&registry.updated_at)
        || registry.hub != "http://127.0.0.1:8787"
    {
        return Err("工作流注册表版本或本机地址无效".into());
    }
    for prefix in &mut registry.demand_url_prefixes {
        prefix.make_ascii_lowercase();
        let url = reqwest::Url::parse(prefix).map_err(|_| "工作流链接前缀无效")?;
        if url.scheme() != "https"
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || url.path() == "/"
            || url.as_str() != prefix
        {
            return Err("工作流链接前缀必须是指定路径的 HTTPS 地址".into());
        }
    }
    let mut seen = HashSet::new();
    let mut actions = HashSet::new();
    let text = |v: &Value| {
        v.as_str()
            .is_some_and(|s| !s.trim().is_empty() && !s.contains('\0'))
    };
    for (i, w) in registry.workflows.iter().enumerate() {
        let slug = |s: &str| {
            !s.is_empty()
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        };
        let unique_strings = |v: &Value| {
            v.as_array().is_some_and(|a| {
                let mut seen = HashSet::new();
                !a.is_empty()
                    && a.iter()
                        .all(|s| text(s) && seen.insert(s.as_str().unwrap().trim().to_lowercase()))
            })
        };
        if !w.as_object().is_some_and(|o| {
            o.keys().all(|k| {
                matches!(
                    k.as_str(),
                    "id" | "title"
                        | "group"
                        | "skill"
                        | "aliases"
                        | "contextMode"
                        | "requiresApproval"
                        | "defaultPrompt"
                        | "enabled"
                        | "entryPoints"
                        | "clipboardAction"
                        | "clipboardKeywords"
                        | "nativeAction"
                )
            })
        }) || !w["id"].as_str().is_some_and(|id| {
            id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                && id.split('-').all(|part| {
                    !part.is_empty()
                        && part
                            .bytes()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
                })
        }) || !seen.insert(w["id"].as_str())
            || !w["skill"].as_str().is_some_and(slug)
            || !["title", "group", "defaultPrompt"]
                .iter()
                .all(|k| text(&w[*k]))
            || w["defaultPrompt"]
                .as_str()
                .is_some_and(|s| s.chars().count() > 4000)
            || !w["enabled"].is_boolean()
            || !w["requiresApproval"].is_boolean()
            || !matches!(
                w["contextMode"].as_str(),
                Some("none" | "index" | "mail" | "demand")
            )
            || !unique_strings(&w["aliases"])
            || !unique_strings(&w["entryPoints"])
            || !w["entryPoints"].as_array().is_some_and(|a| {
                !a.is_empty()
                    && a.iter().all(|v| {
                        matches!(v.as_str(), Some("island" | "utools" | "quicker" | "oa-ext"))
                    })
            })
            || w.get("clipboardKeywords")
                .is_some_and(|v| !unique_strings(v))
            || w.get("nativeAction")
                .is_some_and(|v| !text(v) || !actions.insert(("native", v.as_str())))
            || w.get("clipboardAction").is_some_and(|v| !text(v))
            || (w.get("clipboardKeywords").is_some() || w["contextMode"] == "demand")
                && !actions.insert((
                    "clipboard",
                    w.get("clipboardAction").unwrap_or(&w["id"]).as_str(),
                ))
        {
            return Err(format!("工作流注册表第 {} 项无效或重复", i + 1));
        }
    }
    Ok(registry)
}

// Publish only after the whole registry and switch preferences validate.
// Clipboard hooks must never perform filesystem I/O per keystroke.
pub(crate) fn publish(flows: &[Value], prefixes: Vec<String>) {
    let actions = flows
        .iter()
        .filter(|w| {
            w["enabled"] == true
                && (w.get("clipboardKeywords").is_some() || w["contextMode"] == "demand")
        })
        .cloned()
        .collect();
    *ACTIVE.write().unwrap() = (actions, prefixes);
}

pub(crate) fn configured_workflows() -> Vec<Value> {
    ACTIVE.read().unwrap().0.clone()
}

pub(crate) fn approved_demand_path(path: &str) -> bool {
    #[cfg(test)]
    {
        matches!(
            path,
            "https://example.org/requests/detail" | "https://example.org/requests/splitdetail"
        )
    }
    #[cfg(not(test))]
    {
        ACTIVE.read().unwrap().1.iter().any(|p| p == path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rejects_untrusted_launch_paths_and_duplicate_ids() {
        let p = std::env::temp_dir().join(format!(
            "registry-{}-{}.json",
            std::process::id(),
            crate::state::now_ms()
        ));
        assert!(load(&p).unwrap().workflows.is_empty());
        let demo = json!({"id":"report","title":"示例","group":"工具","skill":"01-sample",
            "contextMode":"none","aliases":["sample"],"enabled":true,"requiresApproval":true,
            "defaultPrompt":"说明用途","entryPoints":["island"]});
        let mut r = json!({"version":1,"updatedAt":"2026-01-01T00:00:00Z",
            "hub":"http://127.0.0.1:8787","workflows":[demo],
            "demandUrlPrefixes":["https://example.org/requests/detail"]});
        let check = |v: &Value| {
            fs::write(&p, v.to_string()).unwrap();
            load(&p).is_ok()
        };
        assert!(check(&r));
        r["workflows"][0]["localPath"] = json!("unexpected");
        assert!(!check(&r));
        r["workflows"] = json!([demo, demo]);
        assert!(!check(&r));
        r["workflows"] = json!([]);
        r["demandUrlPrefixes"] = json!(["https://example.org/requests/detail?x=1"]);
        assert!(!check(&r));
        fs::remove_file(p).unwrap();
    }
}
