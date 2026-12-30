use crate::{
    executor, hub, server,
    state::{now_ms, Shared},
};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, State};

const SCAN: &str = "scripts/disk-scan.ps1";
const CLEAN: &str = "scripts/disk-clean.ps1";
const RULES: &str = "references/rules.json";

fn configured_root(flows: &[Value]) -> Result<PathBuf, String> {
    flows.iter()
        .find(|w| w["nativeAction"] == "disk-cleanup")
        .and_then(|w| w["localPath"].as_str())
        .and_then(|file| Path::new(file).parent())
        .filter(|p| [SCAN, CLEAN, RULES].iter().all(|f| p.join(f).is_file()))
        .map(Path::to_path_buf)
        .ok_or_else(|| "请在本机工作流配置中绑定完整的磁盘清理技能后重新扫描".into())
}

#[cfg(test)]
fn root() -> Result<PathBuf, String> {
    let state = Shared::new();
    crate::integrations::refresh(&state, None, None)?;
    let hub = state.hub.lock().unwrap();
    configured_root(&hub.workflows)
}

struct Output {
    code: i32,
    out: String,
    err: String,
}
// Only fixed switches and validated IDs / drive letters may enter params.
fn script_args(path: &Path, params: &str) -> Vec<String> {
    let script = path.display().to_string().replace('\'', "''");
    vec![
        "-Command".into(),
        format!(
            "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); \
         $OutputEncoding = [Console]::OutputEncoding; \
         & '{script}' {params}; exit $LASTEXITCODE"
        ),
    ]
}

fn invoke(args: &[String]) -> Result<Output, String> {
    invoke_with_artifacts(args, &[])
}

fn invoke_with_artifacts(args: &[String], artifacts: &[Value]) -> Result<Output, String> {
    for exe in ["pwsh.exe", "pwsh"] {
        let mut cmd = Command::new(exe);
        cmd.env("ISLAND_SELECTED_ARTIFACTS", json!(artifacts).to_string());
        cmd.env("POWERSHELL_UPDATECHECK", "Off")
            .args(["-NoProfile", "-NonInteractive"])
            .args(args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        match cmd.output() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("无法启动 PowerShell：{e}")),
            Ok(o) => {
                return Ok(Output {
                    code: o.status.code().unwrap_or(-1),
                    out: String::from_utf8_lossy(&o.stdout)
                        .trim_start_matches('\u{feff}')
                        .to_owned(),
                    err: String::from_utf8_lossy(&o.stderr)
                        .chars()
                        .take(4096)
                        .collect(),
                })
            }
        }
    }
    Err("未找到 PowerShell 7 (pwsh)".into())
}
fn parse_scan(o: Output) -> Result<Value, String> {
    let report = serde_json::from_str::<Value>(o.out.trim_start_matches('\u{feff}'))
        .ok()
        .filter(Value::is_object)
        .ok_or_else(|| {
            format!(
                "扫描未返回有效 JSON 对象（退出码 {}），标准错误：{}",
                o.code, o.err
            )
        })?;
    Ok(json!({"exitCode":o.code,"scannedAt":hub::timestamp(now_ms()),"report":report}))
}
#[tauri::command]
pub async fn disk_cleanup_scan(
    state: State<'_, Arc<Shared>>,
    include_dev_artifacts: Option<bool>,
    deep: Option<bool>,
) -> Result<Value, String> {
    let dir = configured_root(&state.hub.lock().unwrap().workflows)?;
    scan_at(dir,include_dev_artifacts,deep).await
}

async fn scan_at(dir: PathBuf, include_dev_artifacts: Option<bool>, deep: Option<bool>) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let params = if deep.unwrap_or(false) {
            "-Json -UseWizTree -TopN 80"
        } else if include_dev_artifacts.unwrap_or(false) {
            "-Json -IncludeDevArtifacts"
        } else {
            "-Json"
        };
        let mut result = parse_scan(invoke(&script_args(&dir.join(SCAN), params))?)?;
        result["report"]["agentStorage"] = json!(crate::agent_storage::register(
            crate::agent_storage::inventory(
                deep.unwrap_or(false) || include_dev_artifacts.unwrap_or(false),
            )
        )?);
        Ok(result)
    })
    .await
    .map_err(|e| format!("扫描任务异常：{e}"))?
}

struct Plan {
    permanent: bool,
    ids: Vec<String>,
    drives: Vec<String>,
}

struct Preview {
    token: String,
    ids: Vec<String>,
    drives: Vec<String>,
    recent: bool,
    created: Instant,
    approved: Vec<Value>,
    permanent: bool,
}

static LAST_PREVIEW: Mutex<Option<Preview>> = Mutex::new(None);
const TTL: Duration = Duration::from_secs(15 * 60);

impl Plan {
    fn sorted_ids(&self) -> Vec<String> {
        let mut ids = self.ids.clone();
        ids.sort_unstable();
        ids
    }

    fn consume(
        &self,
        cache: &Mutex<Option<Preview>>,
        token: Option<&str>,
        recent: bool,
    ) -> Result<Vec<Value>, String> {
        let Some(token) = token.filter(|t| !t.is_empty()) else {
            if self.permanent
                || !self
                    .ids
                    .iter()
                    .all(|id| matches!(id.as_str(), "user-temp" | "d3ds-cache"))
            {
                return Err("开发目录必须先预览".into());
            }
            return Ok(vec![]);
        };
        let mut last = cache.lock().map_err(|_| "预览状态不可用")?;
        let preview = last
            .as_ref()
            .filter(|p| p.token == token && p.created.elapsed() < TTL)
            .ok_or("预览已过期或失效，请重新预览")?;
        if preview.ids != self.sorted_ids()
            || preview.drives != self.drives
            || preview.recent != recent
            || preview.permanent != self.permanent
        {
            return Err("清理选项已变更，请重新预览后再执行".into());
        }
        let approved = preview.approved.clone();
        *last = None;
        Ok(approved)
    }

    fn response(
        &self,
        cache: &Mutex<Option<Preview>>,
        o: Output,
        execute: bool,
        recent: bool,
    ) -> Result<Value, String> {
        let mut v = parse_clean(o, &self.ids, execute)?;
        v["allowRecent"] = json!(recent);
        v["permanent"] = json!(self.permanent);
        if !execute && !self.permanent {
            check_quotas(&mut v);
        }
        v["recycleBinDrives"] = json!(self.drives);
        if !execute && v["exitCode"] == 0 && v["summary"]["failed"] == 0 {
            static NEXT: AtomicU64 = AtomicU64::new(1);
            let token = format!("{}-{}", now_ms(), NEXT.fetch_add(1, Ordering::Relaxed));
            v["previewToken"] = json!(token);
            *cache.lock().map_err(|_| "预览状态不可用")? = Some(Preview {
                token,
                ids: self.sorted_ids(),
                drives: self.drives.clone(),
                recent,
                created: Instant::now(),
                permanent: self.permanent,
                approved: v["records"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|r| r["status"] == "preview")
                    .cloned()
                    .collect(),
            });
        }
        Ok(v)
    }
}

fn validate(input: Vec<String>, mut drives: Vec<String>, rules: &Value) -> Result<Plan, String> {
    let rules = rules["rules"].as_array().ok_or("规则文件格式错误")?;
    let mut ids = Vec::new();
    let mut recycle = false;
    for raw in input {
        let id = raw.trim();
        if id.is_empty() {
            continue;
        }
        if !id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(format!("无效清理 ID：{id}"));
        }
        if ids.iter().any(|v| v == id) {
            continue;
        }
        let r = rules
            .iter()
            .find(|r| r["id"] == id)
            .ok_or_else(|| format!("未知清理 ID：{id}"))?;
        if r["risk"] == "high" || matches!(r["kind"].as_str(), Some("deny" | "report-only")) {
            return Err(format!(
                "禁止清理 {id}（风险 {}，类型 {}）",
                r["risk"], r["kind"]
            ));
        }
        recycle |= r["kind"] == "recycle-bin";
        ids.push(id.to_owned());
    }
    if ids.is_empty() {
        return Err("清理 ID 不能为空".into());
    }
    if recycle && (ids.len() != 1 || drives.is_empty()) {
        return Err("回收站必须单独清理并指定盘符".into());
    }
    if !recycle && !drives.is_empty() {
        return Err("仅回收站允许指定盘符".into());
    }
    for d in &mut drives {
        if d.len() != 1 || !d.as_bytes()[0].is_ascii_alphabetic() {
            return Err(format!("无效盘符：{d}"));
        }
        d.make_ascii_uppercase();
    }
    drives.sort();
    drives.dedup();
    Ok(Plan {
        ids,
        drives,
        permanent: false,
    })
}

fn clean_args(path: &Path, plan: &Plan, execute: bool, recent: bool) -> Vec<String> {
    let mut params = format!("-Ids '{}'", plan.ids.join(","));
    if !plan.drives.is_empty() {
        params.push_str(&format!(
            " -RecycleBinDrives @('{}')",
            plan.drives.join("','")
        ));
    }
    if execute {
        params.push_str(" -Execute");
    }
    if recent {
        params.push_str(" -AllowRecent");
    }
    let source = path.display().to_string().replace('\'', "''");
    vec!["-Command".into(), format!(
        "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); $OutputEncoding = [Console]::OutputEncoding; & {{\n{}\n}} -SourceScript '{source}' {params}",
        include_str!("disk-clean.ps1")
    )]
}

fn parse_clean(o: Output, ids: &[String], execute: bool) -> Result<Value, String> {
    if o.code != 0 && !o.err.trim().is_empty() {
        return Err(format!("清理脚本退出码 {}：{}", o.code, o.err.trim()));
    }
    if o.out.trim().is_empty() {
        return Err(format!("清理脚本没有输出（退出码 {}）：{}", o.code, o.err));
    }
    let mut records = vec![];
    let mut messages = vec![];
    let mut summary = json!({"preview":0,"done":0,"skipped":0,"failed":0});
    for line in o.out.lines().map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(record @ Value::Object(_)) = serde_json::from_str(line) {
            if let Some(n) = record["status"].as_str().and_then(|s| summary.get_mut(s)) {
                *n = json!(n.as_u64().unwrap() + 1);
            }
            records.push(record);
        } else {
            messages.push(line)
        }
    }
    if o.code != 0 && summary["failed"] == 0 && !safe_skips(o.code, &summary, execute) {
        return Err(format!("清理脚本退出码 {}：{}", o.code, messages.join(" ")));
    }
    Ok(
        json!({"exitCode":o.code,"execute":execute,"ids":ids,"records":records,"messages":messages,"stderr":o.err,"summary":summary}),
    )
}

fn reserve(remaining: &mut u64, bytes: u64) -> Result<(), String> {
    if bytes >= *remaining {
        return Err(format!(
            "回收站余量不足（仅剩 {} MiB），已跳过",
            *remaining / 1048576
        ));
    }
    *remaining -= bytes;
    Ok(())
}

fn check_quotas(v: &mut Value) {
    let mut budgets = std::collections::HashMap::new();
    let mut blocked = 0;
    for r in v["records"].as_array_mut().unwrap() {
        if r["status"] != "preview" {
            continue;
        }
        let (Some(bytes), Some(path)) = (r["bytes"].as_u64(), r["path"].as_str()) else {
            continue;
        };
        let path = Path::new(path);
        let budget = budgets
            .entry(path.ancestors().last().unwrap().to_owned())
            .or_insert_with(|| crate::recycle::available(path));
        let result = match budget {
            Ok(left) => reserve(left, bytes),
            Err(msg) => Err(msg.clone()),
        };
        if let Err(reason) = result {
            r["status"] = json!("skipped");
            r["reason"] = json!(reason);
            blocked += 1u64;
        }
    }
    for (k, n) in [
        (
            "preview",
            v["summary"]["preview"].as_u64().unwrap() - blocked,
        ),
        (
            "skipped",
            v["summary"]["skipped"].as_u64().unwrap() + blocked,
        ),
    ] {
        v["summary"][k] = json!(n);
    }
}

fn apply_candidates(
    v: &mut Value,
    approved: &[Value],
    artifacts: &[Value],
    shortcut: bool,
    recent: bool,
    permanent: bool,
) -> Result<(), String> {
    use std::io::Write;
    let mut halted = false;
    let rows = v["records"].as_array_mut().unwrap();
    for row in rows.iter_mut().filter(|r| r["status"] == "candidate") {
        let path = PathBuf::from(row["path"].as_str().ok_or("缺少清理路径")?);
        let bytes = row["bytes"].as_u64().ok_or("无法确定大小")?;
        let artifact = artifacts
            .iter()
            .any(|a| a["id"] == row["id"] && a["path"] == row["path"] && a["bytes"] == bytes);
        let matched = approved
            .iter()
            .any(|a| a["id"] == row["id"] && a["path"] == row["path"] && a["bytes"] == bytes);
        if halted
            || (!shortcut && !matched)
            || (permanent && (!artifact || !matched))
            || (!artifacts.is_empty() && !artifact)
        {
            row["status"] = json!("skipped");
            row["reason"] = json!("未获本次预览授权或前项失败");
            continue;
        }
        let log = dirs::data_local_dir()
            .ok_or("找不到本地数据目录")?
            .join("disk-cleanup/logs/cleanup-audit.jsonl");
        let mut writer = fs::OpenOptions::new()
            .append(true)
            .open(log)
            .map_err(|e| format!("审计不可用：{e}"))?;
        let mut record = |status: &str, reason: Option<String>| -> Result<(), String> {
            row["status"] = json!(status);
            row["permanent"] = json!(permanent);
            row["utc"] = json!(hub::timestamp(now_ms()));
            row["reason"] = json!(reason);
            writeln!(writer, "{row}").map_err(|e| e.to_string())
        };
        let check = crate::agent_storage::verify_candidate(&path, bytes, recent, artifact)
            .and_then(|_| {
                if permanent {
                    Ok(())
                } else {
                    reserve(&mut crate::recycle::available(&path)?, bytes)
                }
            });
        if let Err(msg) = check {
            record("skipped", Some(msg))?;
            continue;
        }
        record("pending", None)?;
        let outcome = if permanent {
            fs::remove_dir_all(&path).map_err(|e| e.to_string())
        } else {
            crate::recycle::send(&path)
        };
        match outcome {
            Ok(()) => record("done", None)?,
            Err(msg) => {
                halted = true;
                record("failed", Some(msg))?;
            }
        }
    }
    let count = |k: &str| rows.iter().filter(|r| r["status"] == k).count();
    let (done, skipped, failed) = (count("done"), count("skipped"), count("failed"));
    v["summary"] = json!({"done":done,"skipped":skipped,"failed":failed,"preview":0});
    v["exitCode"] = json!(if failed + skipped == 0 {
        0
    } else if done > 0 {
        3
    } else if failed > 0 {
        1
    } else {
        2
    });
    Ok(())
}

fn safe_skips(code: i32, summary: &Value, execute: bool) -> bool {
    execute
        && summary["skipped"].as_u64().unwrap_or(0) > 0
        && summary["failed"] == 0
        && matches!(
            (code, summary["done"].as_u64()),
            (2, Some(0)) | (3, Some(1..))
        )
}

fn event(
    app: &AppHandle,
    state: &Shared,
    run: Option<&str>,
    status: &str,
    detail: &str,
) -> Option<String> {
    let workflow_id = state.hub.lock().ok()?.workflows.iter()
        .find(|w| w["nativeAction"] == "disk-cleanup")?["id"].clone();
    let mut body = json!({"source":"island","workflowId":workflow_id,"title":"磁盘清理","state":status,"detail":detail});
    if let Some(id) = run {
        body["runId"] = json!(id)
    }
    let task = state
        .hub
        .lock()
        .ok()?
        .update("/event", &body, executor::spawn_from_launch, |snapshot| {
            server::publish(app, snapshot)
        })
        .ok()?;
    task["runId"].as_str().map(String::from)
}

#[tauri::command]
pub async fn disk_cleanup_run(
    app: AppHandle,
    state: State<'_, Arc<Shared>>,
    ids: Vec<String>,
    execute: bool,
    recycle_bin_drives: Option<Vec<String>>,
    allow_recent: Option<bool>,
    preview_token: Option<String>,
    permanent: Option<bool>,
) -> Result<Value, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let dir = configured_root(&state.hub.lock().unwrap().workflows)?;
        let data = fs::read(dir.join(RULES)).map_err(|e| format!("读取清理规则失败：{e}"))?;
        let mut rules: Value =
            serde_json::from_slice(&data).map_err(|e| format!("解析清理规则失败：{e}"))?;
        let mut artifacts = crate::agent_storage::candidates()?;
        rules["rules"]
            .as_array_mut()
            .ok_or("规则格式错误")?
            .extend(artifacts.iter().cloned());
        let mut plan = validate(ids, recycle_bin_drives.unwrap_or_default(), &rules)?;
        artifacts.retain(|r| plan.ids.iter().any(|id| r["id"] == *id));
        if !artifacts.is_empty() && artifacts.len() != plan.ids.len() {
            return Err("请将开发目录与常规规则分开预览".into());
        }
        plan.permanent = permanent.unwrap_or(false);
        if plan.permanent && artifacts.is_empty() {
            return Err("永久删除仅限手动选择的开发目录".into());
        }
        let recent = allow_recent.unwrap_or(false);
        let args = clean_args(&dir.join(CLEAN), &plan, execute, recent);
        if !execute {
            return plan.response(
                &LAST_PREVIEW,
                invoke_with_artifacts(&args, &artifacts)?,
                false,
                recent,
            );
        }
        let approved = plan.consume(&LAST_PREVIEW, preview_token.as_deref(), recent)?;
        if plan.permanent {
            let targets = approved
                .iter()
                .map(|v| v["path"].as_str().ok_or("预览缺少路径"))
                .collect::<Result<Vec<_>, _>>()?;
            if targets.is_empty() || !crate::recycle::confirm(&targets.join("\n")) {
                return Err("已取消永久删除，请重新预览".into());
            }
        }
        let shortcut = preview_token.as_deref().unwrap_or("").is_empty();
        let run = event(&app, &state, None, "running", "正在清理磁盘");
        let result = invoke_with_artifacts(&args, &artifacts)
            .and_then(|o| plan.response(&LAST_PREVIEW, o, true, recent))
            .and_then(|mut v| {
                apply_candidates(
                    &mut v,
                    &approved,
                    &artifacts,
                    shortcut,
                    recent,
                    plan.permanent,
                )?;
                Ok(v)
            });
        let (status, detail) = match &result {
            Ok(v) => {
                let s = &v["summary"];
                (
                    if s["failed"] == 0 { "done" } else { "error" },
                    format!(
                        "完成 {}，跳过 {}，失败 {}",
                        s["done"], s["skipped"], s["failed"]
                    ),
                )
            }
            Err(e) => ("error", e.chars().take(200).collect()),
        };
        event(&app, &state, run.as_deref(), status, &detail);
        result
    })
    .await
    .map_err(|e| format!("清理任务异常：{e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    fn plan(ids: &[&str], drives: &[&str]) -> Result<Plan, String> {
        let strings = |a: &[&str]| a.iter().map(|s| s.to_string()).collect();
        validate(
            strings(ids),
            strings(drives),
            &json!({"rules":[{"id":"a-1","kind":"directory-contents","risk":"low"},{"id":"h","risk":"high"},{"id":"d","kind":"deny"},{"id":"r","kind":"report-only"},{"id":"recycle-bin","kind":"recycle-bin"}]}),
        )
    }
    #[test]
    fn capacity_is_cumulative_and_has_no_delete_fallback() {
        let mut budget = 16113u64 * 1024 * 1024;
        assert!(reserve(&mut budget, 17 * 1024 * 1024 * 1024).is_err());
        reserve(&mut budget, 10 * 1024 * 1024 * 1024).unwrap();
        assert!(reserve(&mut budget, 7 * 1024 * 1024 * 1024).is_err());
        assert!(reserve(&mut 0, 1).is_err());
    }

    #[test]
    fn permanent_requires_its_own_one_use_preview() {
        let cache = Mutex::new(None);
        let mut p = Plan {
            permanent: false,
            ids: vec!["artifact-1".into()],
            drives: vec![],
        };
        let record = r#"{"id":"artifact-1","status":"preview","path":"test"}"#;
        let v = p.response(&cache, output(0, record), false, false).unwrap();
        p.permanent = true;
        assert!(p.consume(&cache, None, false).is_err());
        assert!(p
            .consume(&cache, v["previewToken"].as_str(), false)
            .is_err());
        let v = p.response(&cache, output(0, record), false, false).unwrap();
        let token = v["previewToken"].as_str();
        assert!(p.consume(&cache, token, true).is_err());
        assert_eq!(p.consume(&cache, token, false).unwrap().len(), 1);
        assert!(p.consume(&cache, token, false).is_err());
    }

    #[test]
    #[ignore = "Recycles a newly created fixture only, never permanently deletes"]
    fn native_recycle_pipeline_fixture() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("target");
        let path = base.join(format!("island-recycle-test-{}", now_ms()));
        fs::create_dir(&path).unwrap();
        for n in 0..1000 {
            fs::write(path.join(n.to_string()), b"fixture").unwrap();
        }
        let items = vec![
            json!({"id":"artifact-0","kind":"artifact","risk":"medium","path":path,"bytes":7000}),
        ];
        let plan = Plan {
            permanent: false,
            ids: vec!["artifact-0".into()],
            drives: vec![],
        };
        let cache = Mutex::new(None);
        let run = |execute| {
            let args = clean_args(&root().unwrap().join(CLEAN), &plan, execute, true);
            plan.response(
                &cache,
                invoke_with_artifacts(&args, &items).unwrap(),
                execute,
                true,
            )
            .unwrap()
        };
        let start = Instant::now();
        let preview = run(false);
        println!(
            "fixture preview {:?} {}",
            start.elapsed(),
            preview["records"]
        );
        assert_eq!(preview["summary"]["preview"], 1);
        let approved = plan
            .consume(&cache, preview["previewToken"].as_str(), true)
            .unwrap();
        let begin = Instant::now();
        let mut result = run(true);
        apply_candidates(&mut result, &approved, &items, false, true, false).unwrap();
        println!(
            "fixture execution {:?} {}",
            begin.elapsed(),
            result["records"]
        );
        assert_eq!(result["summary"]["done"], 1);
        assert!(!path.exists());
    }

    #[test]
    fn artifact_confirmation_only_approves_previewed_items() {
        let cache = Mutex::new(None);
        let p = Plan {
            permanent: false,
            ids: vec!["artifact-1".into(), "artifact-2".into()],
            drives: vec![],
        };
        assert!(p.consume(&cache, None, false).is_err());
        let v = p
            .response(
                &cache,
                output(
                    0,
                    r#"{"id":"artifact-1","status":"preview"}
{"id":"artifact-2","status":"skipped","reason":"recent"}"#,
                ),
                false,
                false,
            )
            .unwrap();
        let token = v["previewToken"].as_str();
        assert!(p.consume(&cache, token, true).is_err());
        assert_eq!(
            p.consume(&cache, token, false).unwrap()[0]["id"],
            "artifact-1"
        );
        assert!(p.consume(&cache, token, false).is_err());
    }

    #[test]
    #[ignore = "Local project scan and preview only"]
    fn artifact_preview_smoke() {
        let rows = crate::agent_storage::register(crate::agent_storage::inventory(false)).unwrap();
        let items = crate::agent_storage::candidates().unwrap();
        println!("eligible {} of {}", items.len(), rows.len());
        let selected: Vec<_> = items.into_iter().take(2).collect();
        assert!(!selected.is_empty());
        let p = Plan {
            permanent: false,
            ids: selected
                .iter()
                .map(|r| r["id"].as_str().unwrap().to_owned())
                .collect(),
            drives: vec![],
        };
        for recent in [false, true] {
            let args = clean_args(&root().unwrap().join(CLEAN), &p, false, recent);
            let v = p
                .response(
                    &Mutex::new(None),
                    invoke_with_artifacts(&args, &selected).unwrap(),
                    false,
                    recent,
                )
                .unwrap();
            println!("recent={recent} {}", v["summary"]);
            assert_eq!(v["summary"]["done"], 0);
            assert_eq!(v["records"].as_array().unwrap().len(), selected.len());
            if recent {
                assert_eq!(v["summary"]["preview"], selected.len());
            }
        }
    }

    #[test]
    fn preview_binding() {
        let cache = Mutex::new(None);
        let p = plan(&["recycle-bin"], &["d", "C", "c"]).unwrap();
        let preview = || {
            p.response(&cache, output(0, r#"{"status":"preview"}"#), false, false)
                .unwrap()
        };
        let old = preview();
        let v = preview();
        assert_eq!(v["allowRecent"], false);
        assert_eq!(v["recycleBinDrives"], json!(["C", "D"]));
        let token = v["previewToken"].as_str();
        assert!(!token.unwrap().is_empty());
        assert!(p
            .consume(&cache, old["previewToken"].as_str(), false)
            .unwrap_err()
            .contains("失效"));
        let other = plan(&["recycle-bin"], &["C"]).unwrap();
        assert!(other
            .consume(&cache, token, false)
            .unwrap_err()
            .contains("变更"));
        assert!(p.consume(&cache, token, true).unwrap_err().contains("变更"));
        plan(&["recycle-bin"], &["C", "D"])
            .unwrap()
            .consume(&cache, token, false)
            .unwrap();
        assert!(p.consume(&cache, token, false).is_err());
        let expired = preview();
        cache.lock().unwrap().as_mut().unwrap().created -= TTL;
        assert!(p
            .consume(&cache, expired["previewToken"].as_str(), false)
            .unwrap_err()
            .contains("过期"));
    }

    #[test]
    fn cache_binding_and_shortcut() {
        let cache = Mutex::new(None);
        let mut p = plan_for_cache();
        p.consume(&cache, None, false).unwrap();
        p.consume(&cache, Some(""), false).unwrap();
        let v = p.response(&cache, output(0, "ok"), false, true).unwrap();
        assert_eq!(v["recycleBinDrives"], json!([]));
        assert_eq!(v["allowRecent"], true);
        let token = v["previewToken"].as_str();
        assert!(plan(&["a-1"], &[])
            .unwrap()
            .consume(&cache, token, true)
            .unwrap_err()
            .contains("变更"));
        p.ids.reverse();
        p.consume(&cache, token, true).unwrap();
        let done = p.response(&cache, output(0, "ok"), true, false).unwrap();
        assert!(done.get("previewToken").is_none());
        assert_eq!(done["allowRecent"], false);
    }

    #[test]
    fn native_messages_after_checks() {
        let script = include_str!("disk-clean.ps1");
        let (_, after_skip) = script.split_once("$skipped++").unwrap();
        assert!(after_skip.contains("系统清理配置已就绪"));
        assert!(!script.contains("Write-Output $r.command"));
        assert!(script.contains("if($status.status -ne 'configured'){"));
        assert_eq!(script.matches("$r.setupHint").count(), 2);
    }

    #[test]
    fn rules_and_ids() {
        for id in [" ", "A", "a,b", "a;1", "unknown", "h", "d", "r"] {
            assert!(plan(&[id], &[]).is_err())
        }
        let p = plan(&[" a-1 ", "a-1"], &[]).unwrap();
        assert_eq!(p.ids, ["a-1"]);
        let args = clean_args(Path::new("x"), &p, true, true);
        assert_eq!(args[0], "-Command");
        assert!(args[1].contains("[System.Text.UTF8Encoding]::new($false)"));
        assert!(args[1].contains("$OutputEncoding = [Console]::OutputEncoding"));
        assert!(args[1].ends_with("-SourceScript 'x' -Ids 'a-1' -Execute -AllowRecent"));
        assert!(!args[1].contains("-Permanent"));
    }
    #[test]
    fn drives_and_commands() {
        let bin = ["recycle-bin"];
        assert!(plan(&["recycle-bin", "a-1"], &["C"]).is_err());
        assert!(plan(&["a-1"], &["C"]).is_err());
        assert!(plan(&bin, &[]).is_err());
        for d in ["", "C:", "C,D", "1", "中", "'"] {
            assert!(plan(&bin, &[d]).is_err())
        }
        for ds in [vec!["c"], vec!["d", "C", "c"]] {
            let p = plan(&bin, &ds).unwrap();
            let args = clean_args(Path::new("a'b"), &p, true, false);
            assert!(args[1].contains(if ds.len() == 1 {
                "@('C')"
            } else {
                "@('C','D')"
            }));
            assert!(args[1].contains("'a''b'"));
            assert!(!args[1].contains("-Permanent"));
        }
    }
    fn output(code: i32, out: &str) -> Output {
        Output {
            code,
            out: out.into(),
            err: "提示".into(),
        }
    }
    #[test]
    fn scan_json() {
        assert_eq!(
            parse_scan(output(0, "\u{feff}{\"schemaVersion\":2}")).unwrap()["report"]
                ["schemaVersion"],
            2
        );
        for s in ["[]", "{}{}", ""] {
            assert!(parse_scan(output(5, s)).unwrap_err().contains("提示"))
        }
    }
    #[test]
    fn skip_vs_abort() {
        for (code, lines) in [(2, ""), (3, "{\"status\":\"done\"}\n")] {
            let mut o = output(code, &format!("{lines}{{\"status\":\"skipped\"}}"));
            o.err.clear();
            assert!(parse_clean(o, &[], true).is_ok());
        }
        for lines in ["", "missing", "{\"status\":\"skipped\"}"] {
            assert!(parse_clean(output(2, lines), &[], true)
                .unwrap_err()
                .contains("提示"));
        }
    }
    #[test]
    #[ignore = "本机缓存只读预演"]
    fn cache_preview() {
        let p = plan_for_cache();
        let o = invoke(&clean_args(&root().unwrap().join(CLEAN), &p, false, false)).unwrap();
        assert_eq!(o.code, 0, "{}", o.err);
        let v = parse_clean(o, &p.ids, false).unwrap();
        println!(
            "{} reparse={}",
            v["summary"],
            v["records"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|r| r["reason"] == "reparse")
                .count()
        );
        assert_eq!(v["summary"]["done"], 0);
    }
    fn plan_for_cache() -> Plan {
        Plan {
            permanent: false,
            ids: vec!["user-temp".into(), "d3ds-cache".into()],
            drives: vec![],
        }
    }
    #[test]
    fn mixed_lines() {
        for code in [2, 3] {
            let mut o = output(code,"提示\n\n{\"status\":\"done\"}\n{\"status\":\"failed\"}\n{\"status\":\"preview\"}\n{\"status\":\"skipped\"}\n[]");
            o.err.clear();
            let v = parse_clean(o, &[], false).unwrap();
            assert_eq!(v["exitCode"], code);
            assert_eq!(v["messages"], json!(["提示", "[]"]));
            assert_eq!(
                v["summary"],
                json!({"done":1,"failed":1,"preview":1,"skipped":1})
            );
        }
    }
    #[test]
    #[ignore = "需要本地 disk-cleanup 和 PowerShell 7，仅扫描和预览"]
    fn readonly_smoke() {
        let dir = root().unwrap();
        let v = tauri::async_runtime::block_on(scan_at(dir.clone(), None, None)).unwrap();
        assert!(v["report"]["rules"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["title"]
                .as_str()
                .is_some_and(|t| t.contains("用户临时目录"))));
        assert!(!v.to_string().contains('\u{fffd}'));
        println!(
            "scan exit={} schema={}",
            v["exitCode"], v["report"]["schemaVersion"]
        );
        assert_eq!(v["exitCode"], 0);
        assert_eq!(v["report"]["schemaVersion"], 2);
        let rules = serde_json::from_slice(&fs::read(dir.join(RULES)).unwrap()).unwrap();
        let p = validate(vec!["vscode-cached-data".into()], vec![], &rules).unwrap();
        let v = parse_clean(
            invoke(&clean_args(&dir.join(CLEAN), &p, false, false)).unwrap(),
            &p.ids,
            false,
        )
        .unwrap();
        println!(
            "preview exit={} summary={} messages={}",
            v["exitCode"],
            v["summary"],
            v["messages"].as_array().unwrap().len()
        );
        assert_eq!(v["exitCode"], 0);
        assert_eq!(v["summary"]["done"], 0);
        let text = v.to_string();
        assert!(!text.contains('\u{fffd}'));
        // Recent-only previews emit structured skips without a localized message.
        assert_eq!(v["summary"]["failed"], 0);
        let records = v["records"].as_array().unwrap();
        assert!(!records.is_empty() || !v["messages"].as_array().unwrap().is_empty());
        for record in records {
            assert_eq!(record["id"], "vscode-cached-data");
            assert!(matches!(
                record["status"].as_str(),
                Some("preview" | "skipped")
            ));
            assert_eq!(record["permanent"], false);
        }
    }

    #[test]
    #[ignore = "需要本地 disk-cleanup 和 PowerShell 7，仅验证未知 ID"]
    fn invalid_id_exit_code() {
        let o = invoke(&script_args(
            &root().unwrap().join(CLEAN),
            "-Ids 'invalid-smoke-id'",
        ))
        .unwrap();
        println!("exit={} stderr={}", o.code, o.err);
        assert_eq!(o.code, 5);
        assert!(o.err.contains("未知 ID invalid-smoke-id"));
        assert!(!o.err.contains('\u{fffd}'));
    }
}
