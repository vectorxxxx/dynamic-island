use crate::{agents, hub, state::Shared};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};

pub const PORT: u16 = 8787;

pub fn publish(app: &AppHandle, snapshot: serde_json::Value) {
    if let Err(e) = app.emit("hub:update", &snapshot) {
        eprintln!("总线快照推送失败 {e}")
    }
}

pub fn start(app: AppHandle, shared: Arc<Shared>) {
    std::thread::Builder::new()
        .name("hook-server".into())
        .spawn(move || {
            let addr = format!("127.0.0.1:{PORT}");
            let server = match tiny_http::Server::http(&addr) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("总线监听失败 {addr} {e}");
                    return;
                }
            };
            let token = std::env::var("DYNAMIC_ISLAND_TOKEN").ok();
            for request in server.incoming_requests() {
                hub::handle_request(
                    request,
                    &shared.hub,
                    token.as_deref(),
                    |path, body| match path {
                        "/hook/claude" => agents::handle_claude(&shared, &app, body),
                        "/hook/codex" => agents::handle_codex(&shared, &app, body),
                        "/hook/antigravity" => agents::handle_antigravity(&shared, &app, body),
                        _ => unreachable!(),
                    },
                    crate::executor::spawn_from_launch,
                    |snapshot| publish(&app, snapshot),
                );
            }
        })
        .expect("总线线程启动失败");
}
