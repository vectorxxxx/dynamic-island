use crate::session_window;
use serde_json::Value;
use std::{
    env,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

const CONTEXT_PATH: &str = r"%TEMP%\dynamic-island-ctx-<runId>.json";

struct LaunchPlan {
    skill_path: PathBuf,
    task_text: String,
    context: Option<Value>,
    title: String,
    terminal_caption: Option<String>,
    workflow_id: String,
    source: String,
    run_id: String,
}

fn beijing_date(ms: u64) -> String {
    crate::hub::timestamp(ms + 8 * 3600000)[..10].to_owned()
}

fn build_launch_plan(
    workflow: &Value,
    date: Option<&str>,
    prompt: Option<&str>,
    context: Option<&Value>,
) -> Result<LaunchPlan, String> {
    let skill = workflow["skill"].as_str().unwrap_or_default();
    // Only the local registry supplies this path. Launch requests supply an ID.
    let skill_path = if let Some(path) = workflow["localPath"].as_str() {
        PathBuf::from(path)
    } else {
        if skill.is_empty()
            || !skill
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err("Skill 名称无效".into());
        }
        let profile = env::var_os("USERPROFILE").ok_or("缺少用户目录")?;
        PathBuf::from(profile)
            .join(".agents")
            .join("skills")
            .join(skill)
            .join("SKILL.md")
    };
    let date = date
        .map(str::to_owned)
        .unwrap_or_else(|| beijing_date(crate::state::now_ms()));
    let prompt = prompt
        .or_else(|| workflow["defaultPrompt"].as_str())
        .ok_or("缺少任务提示词")?;
    let context = context.filter(|v| !v.is_null()).cloned();
    let mut task_text = format!(
        "请使用本机 Skill：{}\n目标日期：{date}\n{prompt}",
        skill_path.display()
    );
    if context.is_some() {
        task_text.push_str("\n请读取上下文文件：");
        task_text.push_str(CONTEXT_PATH)
    }
    Ok(LaunchPlan {
        skill_path,
        task_text,
        context,
        title: workflow["title"].as_str().ok_or("缺少标题")?.into(),
        terminal_caption: None,
        workflow_id: workflow["id"].as_str().ok_or("缺少工作流编号")?.into(),
        source: String::new(),
        run_id: String::new(),
    })
}

static APP: std::sync::OnceLock<tauri::AppHandle> = std::sync::OnceLock::new();

pub(crate) fn init(app: tauri::AppHandle) {
    let _ = APP.set(app);
}

pub(crate) fn spawn_from_launch(w: &Value, b: &Value, id: &str) -> Result<u32, String> {
    let mut plan = build_launch_plan(
        w,
        b["date"].as_str(),
        b["prompt"].as_str(),
        b.get("context"),
    )?;
    plan.run_id = id.into();
    plan.source = b["source"].as_str().ok_or("缺少来源")?.into();
    use tauri::Manager;
    let app = APP.get().ok_or("执行器尚未初始化")?;
    let mut child = spawn_workflow(plan)?;
    let pid = child.id();
    let id = id.to_owned();
    std::thread::spawn(move || {
        let result = child.wait();
        session_window::forget(&id);
        let shared = app.state::<std::sync::Arc<crate::state::Shared>>();
        crate::agents::emit_state(&shared, app);
        if let Err(e) = result {
            eprintln!("等待终端退出失败 {e}");
            return;
        }
        let mut hub = shared.hub.lock().unwrap();
        if hub.terminal_closed(&id, pid) {
            crate::server::publish(app, hub.status());
        }
    });
    Ok(pid)
}

fn quote(s: &str) -> String {
    format!("'{}'", s.replace(['\'', '‘', '’', '‚', '‛'], "''"))
}

fn script(plan: &LaunchPlan, task: &Path, ctx: &Path, work: &Path) -> String {
    let path = |p: &Path| quote(&p.to_string_lossy());
    let title_option = if plan.terminal_caption.is_some() {
        // Keep the one-run caption intact without changing the user's Codex settings.
        " -c 'tui.terminal_title=[]'"
    } else {
        ""
    };
    let cleanup = if plan.context.is_some() {
        format!(
            "Remove-Item -LiteralPath {} -Force -ErrorAction SilentlyContinue",
            path(ctx)
        )
    } else {
        String::new()
    };
    format!(
        r#"﻿$ErrorActionPreference = 'Stop'
if ($env:TERM -eq 'dumb') {{ Remove-Item Env:TERM -ErrorAction SilentlyContinue }}
$limitPattern = '429|rate limit|usage limit|quota'
$eventData = @{{runId={id}; workflowId={workflow}; source={source}; title={title}; state='error'}}
try {{
    $Host.UI.RawUI.WindowTitle = {caption}
    $task = Get-Content -LiteralPath {task} -Raw -Encoding UTF8
    $workDir = {work}
    $codex = Get-Command codex -ErrorAction Stop
    # 保留交互式终端，不把原生输出重定向到管道。
    [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
    & $codex.Source{title_option} -C $workDir $task
    $eventData.exitCode = [int]$LASTEXITCODE
    if ($LASTEXITCODE -eq 0) {{
        $eventData.state = 'done'
        $eventData.detail = 'Codex 已完成'
    }} else {{
        $eventData.error = "Codex 执行失败（退出码 $LASTEXITCODE），请查看终端输出"
        # 仅读取末尾可见文本判断限流，不保存终端内容。
        try {{
            $ui = $Host.UI.RawUI
            $bottom = $ui.CursorPosition.Y
            $rect = [Management.Automation.Host.Rectangle]::new(0, [Math]::Max(0, $bottom-12), $ui.BufferSize.Width-1, $bottom)
            $cells = $ui.GetBufferContents($rect)
            if (($cells.Character -join '') -match $limitPattern) {{ $eventData.error = 'quota' }}
        }} catch {{
            Write-Verbose $_.Exception.Message
        }}
    }}
}} catch {{
    $eventData.error = "Codex 执行异常：$($_.Exception.Message)"
}} finally {{
    Remove-Item Env:DYNAMIC_ISLAND_TERMINAL_KEY -ErrorAction SilentlyContinue
    if ($eventData.state -eq 'error') {{
        if ($eventData.exitCode -eq 429 -or $eventData.error -match $limitPattern) {{
            $eventData.error = 'Codex 请求受限或额度不足，请检查用量后重试'
        }}
        $eventData.detail = $eventData.error
        Write-Host $eventData.error -ForegroundColor Red
    }}
    Remove-Item -LiteralPath {task} -Force -ErrorAction SilentlyContinue
    {cleanup}
    Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue
    $headers = @{{}}
    if ($env:DYNAMIC_ISLAND_TOKEN) {{ $headers.Authorization = 'Bearer ' + $env:DYNAMIC_ISLAND_TOKEN }}
    $payload = $eventData | ConvertTo-Json -Compress
    $bytes = [Text.Encoding]::UTF8.GetBytes($payload)
    foreach ($delay in 0,500,1000,2000) {{
        if ($delay) {{ Start-Sleep -Milliseconds $delay }}
        try {{
            Invoke-RestMethod -Uri 'http://127.0.0.1:8787/event' -Method Post -Headers $headers -ContentType 'application/json; charset=utf-8' -Body $bytes -TimeoutSec 5 -MaximumRedirection 0 -ErrorAction Stop | Out-Null
            break
        }} catch {{
            if ($delay -eq 2000) {{
                $log = Join-Path $env:TEMP "dynamic-island-report-err-$($eventData.runId).log"
                Set-Content -LiteralPath $log -Encoding UTF8 -Value @($_.Exception.Message, $payload)
                Write-Warning "结果回传失败，日志：$log"
            }}
        }}
    }}
}}
"#,
        id = quote(&plan.run_id),
        workflow = quote(&plan.workflow_id),
        source = quote(&plan.source),
        title = quote(&plan.title),
        caption = quote(&plan.terminal_caption.clone().unwrap_or_else(|| format!("Codex · {}", plan.title))),
        task = path(task),
        work = path(work)
    )
}

fn configure_terminal(cmd: &mut Command, term: Option<&str>) {
    if term.is_some_and(|value| value.eq_ignore_ascii_case("dumb")) {
        cmd.env_remove("TERM");
    }
}

// 仅回收本次独占创建的文件，启动成功后交给脚本清理。
fn spawn_workflow(mut plan: LaunchPlan) -> Result<std::process::Child, String> {
    if !plan.skill_path.is_file() {
        return Err(format!("找不到 Skill 文件：{}", plan.skill_path.display()));
    }
    let work = env::var_os("DYNAMIC_ISLAND_WORKDIR")
        .filter(|p| !p.is_empty())
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_dir())
        .ok_or("请设置有效的工作目录或用户目录")?;
    let temp = env::temp_dir();
    plan.terminal_caption = session_window::new_marker()
        .map(|marker| session_window::caption(&plan.title, &marker));
    // A second, private association travels only to this terminal's child Hooks.
    // Neither the visible title nor a public run ID can claim the session.
    let hook_key = session_window::new_marker()
        .zip(session_window::new_marker())
        .map(|(a, b)| a + &b);
    let id = &plan.run_id;
    let task = temp.join(format!("dynamic-island-task-{id}.txt"));
    let ctx = temp.join(format!("dynamic-island-ctx-{id}.json"));
    let ps = temp.join(format!("dynamic-island-run-{id}.ps1"));
    let mut created = Vec::new();
    let mut write = |p: &Path, s: &str| -> std::io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(p)?;
        created.push(p.to_owned());
        file.write_all(s.as_bytes())
    };
    let result = (|| -> std::io::Result<std::process::Child> {
        if let Some(c) = &plan.context {
            write(&ctx, &c.to_string())?;
            plan.task_text
                .truncate(plan.task_text.len() - CONTEXT_PATH.len());
            plan.task_text.push_str(&ctx.to_string_lossy());
        }
        write(&task, &plan.task_text)?;
        write(&ps, &script(&plan, &task, &ctx, &work))?;
        let mut cmd = Command::new("powershell.exe");
        cmd.env_remove("DYNAMIC_ISLAND_TERMINAL_KEY");
        if let Some(key) = &hook_key {
            cmd.env("DYNAMIC_ISLAND_TERMINAL_KEY", key);
        }
        configure_terminal(&mut cmd, env::var("TERM").ok().as_deref());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // 独立控制台，避免开发模式下复用父进程终端。
            cmd.creation_flags(0x00000010);
        }
        cmd.args([
            "-NoLogo",
            "-NoProfile",
            "-NoExit",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&ps)
        .spawn()
    })();
    if let (Ok(child), Some(caption)) = (&result, &plan.terminal_caption) {
        session_window::track(&plan.run_id, child, caption, hook_key.as_deref());
    }
    result.map_err(|e| {
        for file in created {
            let _ = fs::remove_file(file);
        }
        format!("启动 Codex 失败：{e}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_remove_dumb_term() {
        for term in [Some("dumb"), Some("DuMb"), Some("xterm-256color"), None] {
            let mut cmd = Command::new("powershell.exe");
            configure_terminal(&mut cmd, term);
            if matches!(term, Some("dumb" | "DuMb")) {
                assert_eq!(
                    cmd.get_envs().next(),
                    Some((std::ffi::OsStr::new("TERM"), None))
                );
            } else {
                assert_eq!(cmd.get_envs().count(), 0);
            }
        }
    }

    #[test]
    fn plan_and_script() {
        let mut w = json!({"id":"ops","title":"运维","skill":"ops-1","defaultPrompt":"默认任务"});
        let plan = build_launch_plan(&w, None, None, None).unwrap();
        assert!(plan
            .task_text
            .contains(&beijing_date(crate::state::now_ms())));
        assert_eq!(beijing_date(16 * 3600000), "1970-01-02");
        assert!(plan.task_text.contains("默认任务"));
        assert!(plan.skill_path.ends_with(".agents/skills/ops-1/SKILL.md"));
        let input = "'; $(不可信输入)";
        let p = build_launch_plan(
            &w,
            Some("2026-12-22"),
            Some(input),
            Some(&json!({"内容":"上下文"})),
        )
        .unwrap();
        assert!(p.task_text.contains("dynamic-island-ctx-<runId>.json"));
        assert!(p.task_text.contains(input));
        assert!(p.task_text.contains(&*p.skill_path.to_string_lossy()));
        assert_eq!(quote("a'b"), "'a''b'");
        let code = script(&p, Path::new("a'b"), Path::new("ctx"), Path::new("work"));
        assert!(code.as_bytes().starts_with(&[239, 187, 191]));
        assert!(code.contains("-LiteralPath 'a''b'"));
        assert!(!code.contains(input));
        let guard =
            "if ($env:TERM -eq 'dumb') { Remove-Item Env:TERM -ErrorAction SilentlyContinue }";
        assert!(code.find(guard).unwrap() < code.find("& $codex.Source").unwrap());
        let mut linked = p;
        linked.terminal_caption = Some("Codex · test's [ABCDEF123456]".into());
        let code = script(&linked, Path::new("task"), Path::new("ctx"), Path::new("work"));
        assert!(code.contains("WindowTitle = 'Codex · test''s [ABCDEF123456]'"));
        assert!(code.contains("& $codex.Source -c 'tui.terminal_title=[]' -C $workDir $task"));
        assert!(code.contains("Remove-Item Env:DYNAMIC_ISLAND_TERMINAL_KEY"));
        for name in ["../evil", "", "UP", "a_b"] {
            w["skill"] = json!(name);
            assert!(build_launch_plan(&w, None, None, None).is_err());
        }
    }
}
