mod agents;
mod agent_inventory;
mod integrations;
mod workflow_registry;
mod clipboard;
mod clipboard_events;
mod palette;
mod selection;
mod agent_storage;
mod disk_cleanup;
#[cfg(windows)]
mod recycle;
mod executor;
mod hub;
#[cfg(all(test, windows))]
mod ipc_types;
mod log_changes;
mod media;
mod notifications;
mod observer;
mod server;
mod session_destinations;
mod session_window;
mod session_return;
mod setup;
mod state;
#[cfg(windows)]
mod sensors;
mod system_tools;
mod updater;
mod utools_index;
mod window;

use std::sync::Arc;

use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_autostart::MacosLauncher;

use setup::ConnectReport;
use state::{HitRect, MediaCmd, Shared};
use serde_json::{json, Value};

#[tauri::command]
fn get_hub_workflows(state: State<Arc<Shared>>, q: Option<String>) -> Value {
    state
        .hub
        .lock()
        .unwrap()
        .workflows(q.as_deref().unwrap_or_default())
}
#[tauri::command]
fn get_hub_status(state: State<Arc<Shared>>) -> Value {
    state.hub.lock().unwrap().status()
}
#[tauri::command]
fn dismiss_hub_task(app: AppHandle, state: State<Arc<Shared>>, run_id: String) -> Result<Value, String> {
    let mut hub = state.hub.lock().map_err(|_| "任务锁异常")?;
    let task = hub.dismiss_hub_task(&run_id)?;
    server::publish(&app, hub.status());
    Ok(task)
}

#[tauri::command]
fn clear_dry_run_tasks(app: AppHandle, state: State<Arc<Shared>>) -> Result<Value, String> {
    let mut hub = state.hub.lock().map_err(|_| "任务锁异常")?;
    let result = hub.clear_dry_run_tasks();
    server::publish(&app, hub.status());
    Ok(result)
}

fn update_hub(
    app: AppHandle,
    state: State<Arc<Shared>>,
    path: &str,
    body: Value,
) -> Result<Value, String> {
    state
        .hub
        .lock()
        .unwrap()
        .update(path, &body, executor::spawn_from_launch, |snapshot| server::publish(&app, snapshot))
        .map_err(|(_, msg)| msg.to_owned())
}
#[tauri::command]
fn launch_hub_workflow(
    app: AppHandle,
    state: State<Arc<Shared>>,
    workflow_id: String,
    source: String,
    date: Option<String>,
    prompt: Option<String>,
    context: Option<Value>,
    dry_run: Option<bool>,
    detail: Option<String>,
) -> Result<Value, String> {
    let mut b = json!({"workflowId":workflow_id,"source":source,"context":context,"dryRun":dry_run.unwrap_or(true)});
    if let Some(text) = detail {
        b["detail"] = json!(text);
    }
    if let Some(d) = date {
        b["date"] = json!(d)
    }
    if let Some(p) = prompt {
        b["prompt"] = json!(p)
    }
    update_hub(app, state, "/launch", b)
}
#[tauri::command]
fn confirm_hub_task(
    app: AppHandle,
    state: State<Arc<Shared>>,
    run_id: String,
    decision: String,
    note: Option<String>,
) -> Result<Value, String> {
    let mut b = json!({"runId":run_id,"decision":decision});
    if let Some(n) = note {
        b["note"] = json!(n)
    }
    update_hub(app, state, "/confirm", b)
}


#[tauri::command]
fn set_hit_rect(
    state: State<Arc<Shared>>,
    island: HitRect,
    banner: Option<HitRect>,
    satellite: Option<HitRect>,
) {
    *state.hit_rect.lock().unwrap() = Some(state::HitRegions { island, banner, satellite });
}

#[tauri::command]
fn media_control(state: State<Arc<Shared>>, action: String) {
    let cmd = match action.as_str() {
        "toggle" => MediaCmd::Toggle,
        "play" => MediaCmd::Play,
        "pause" => MediaCmd::Pause,
        "next" => MediaCmd::Next,
        "prev" => MediaCmd::Prev,
        "snapshot" => MediaCmd::Snapshot,
        _ => return,
    };
    if let Some(tx) = state.media_tx.lock().unwrap().as_ref() {
        let _ = tx.send(cmd);
    }
}

#[tauri::command]
async fn get_state(app: AppHandle) -> Vec<session_return::SessionView> {
    session_return::views(agents::snapshot(&app.state::<Arc<Shared>>()))
}

#[tauri::command]
fn connect_agents(app: AppHandle) -> Result<ConnectReport, String> {
    setup::connect_agents(&app)
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

/// Launch / focus the app that raised a system notification, via its
/// AppUserModelId (`shell:AppsFolder\<aumid>`). Best-effort.
#[tauri::command]
fn activate_app(aumid: String) {
    #[cfg(windows)]
    {
        let aumid = aumid.trim();
        if aumid.is_empty() {
            return;
        }
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("shell:AppsFolder\\{aumid}"))
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = aumid;
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let shared = Arc::new(Shared::new());
    let shared_for_setup = shared.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        .manage(shared)
        .invoke_handler(tauri::generate_handler![
            updater::get_app_update_meta,
            updater::check_for_update,
            updater::install_update,
            disk_cleanup::disk_cleanup_scan,
            disk_cleanup::disk_cleanup_run,
            #[cfg(windows)]
            sensors::get_sensor_status,
            system_tools::get_system_stats,
            system_tools::trim_memory,
            system_tools::launch_quick_tool,
            integrations::integrations,
            get_hub_workflows,
            get_hub_status,
            launch_hub_workflow,
            confirm_hub_task,
            dismiss_hub_task,
            clear_dry_run_tasks,
            set_hit_rect,
            window::sync_desktop,
            media_control,
            get_state,
            session_return::return_to_session,
            session_return::return_to_task,
            selection::prepare_selection_window,
            selection::position_suggestions,
            selection::get_selection_config,
            selection::set_selection_config,
            palette::get_palette_config,
            palette::set_palette_config,
            palette::close_palette,
            palette::open_url_safe,
            palette::open_utools,
            clipboard::get_clipboard_watch_config,
            clipboard::set_clipboard_watch_config,
            clipboard::execute_clipboard_action,
            clipboard::dismiss_clipboard_hint,
            clipboard::copy_text_quietly,
            clipboard::preview_clipboard_hint,
            connect_agents,
            quit_app,
            activate_app,
            notifications::list_notify_apps,
            notifications::get_focus_session_status,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();

            if let Err(error) = integrations::refresh(&shared_for_setup, None, None) {
                eprintln!("{error}");
                shared_for_setup.monitor_mask.store(0, std::sync::atomic::Ordering::Release);
                shared_for_setup.hub.lock().unwrap().workflows.clear();
            }
            window::place(&handle);
            window::start_cursor_thread(handle.clone(), shared_for_setup.clone());
            executor::init(handle.clone());
            palette::start(handle.clone(), shared_for_setup.clone());
            utools_index::start();
            clipboard::start(handle.clone(), shared_for_setup.clone());
            selection::start(handle.clone(), shared_for_setup.clone());
            server::start(handle.clone(), shared_for_setup.clone());

            // Zero-config agent observation by tailing session transcripts; hooks
            // (via `server`) layer precise waiting/error states on top.
            observer::start(handle.clone(), shared_for_setup.clone());

            // Capture Windows system notifications and surface them as pops.
            notifications::start(handle.clone());

            // Poll RAM / CPU stats and emit `system:stats` updates.
            #[cfg(windows)]
            sensors::start();
            system_tools::start(handle.clone());

            let tx = media::start(handle.clone());
            *shared_for_setup.media_tx.lock().unwrap() = Some(tx);

            build_tray(app)?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while running Dynamic Island")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                app.state::<Arc<Shared>>().selection.stop();
                app.state::<Arc<Shared>>().palette.stop();
            }
        });
}

fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    let workflows_i = MenuItemBuilder::with_id("workflows", "打开工作流").build(app)?;
    let skills_i = MenuItemBuilder::with_id("skills", "管理技能…").build(app)?;
    let connect_i = MenuItemBuilder::with_id("connect", "AI 代理管理…").build(app)?;
    let update_i = MenuItemBuilder::with_id("update", "检查更新…").build(app)?;
    let toggle_i = MenuItemBuilder::with_id("toggle", "显示 / 隐藏灵动岛").build(app)?;
    let settings_i = MenuItemBuilder::with_id("settings", "设置…").build(app)?;
    let quit_i = MenuItemBuilder::with_id("quit", "退出灵动岛").build(app)?;
    let menu = MenuBuilder::new(app)
        .items(&[&workflows_i, &skills_i, &connect_i])
        .separator()
        .items(&[&toggle_i, &settings_i, &update_i])
        .separator()
        .items(&[&quit_i])
        .build()?;

    let _tray = TrayIconBuilder::with_id("main-tray")
        .icon(app.default_window_icon().cloned().expect("default icon"))
        .tooltip("灵动岛")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id().as_ref() {
            action @ ("workflows" | "skills" | "connect" | "settings" | "update") => {
                if let Some(win) = app.get_webview_window("main") {
                    if matches!(win.is_visible(), Ok(false)) && win.show().is_ok() {
                        let _ = win.emit("island:visible", true);
                    }
                    let _ = win.emit("ui:open", action);
                }
            }
            "toggle" => {
                if let Some(win) = app.get_webview_window("main") {
                    match win.is_visible() {
                        Ok(true) => {
                            if win.hide().is_ok() {
                                let _ = win.emit("island:visible", false);
                            }
                        }
                        _ => {
                            if win.show().is_ok() {
                                let _ = win.emit("island:visible", true);
                            }
                        }
                    }
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;

    Ok(())
}
