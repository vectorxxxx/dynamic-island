//! Only run explicitly, with a local production build. No app services, tray or global hooks.
#![cfg(windows)]
use std::{
    fs,
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use tauri::{WebviewUrl, WebviewWindowBuilder};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
};
use webview_core::Interface;

fn asset(path: &str) -> tauri::http::Response<Vec<u8>> {
    let name = path.trim_start_matches('/');
    let response = tauri::http::Response::builder();
    let (mime, bytes) = if name == "probe.html" {
        ("text/html", include_bytes!("gpu_probe.html").to_vec())
    } else if matches!(name, "index.html" | "selection.html")
        || name.strip_prefix("assets/").is_some_and(|s| {
            !s.contains("..")
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })
    {
        let bytes = fs::read(Path::new("../dist").join(name)).unwrap_or_default();
        if name.ends_with(".js") {
            // Force the normal browser preview in this isolated instance.
            (
                "text/javascript",
                String::from_utf8(bytes)
                    .unwrap()
                    .replace(
                        "\"__TAURI_INTERNALS__\"in window",
                        "location.pathname.endsWith('selection.html')",
                    )
                    .replace("window.__TAURI_INTERNALS__.", "window.probeApi.")
                    .into_bytes(),
            )
        } else if name == "selection.html" {
            let adapter = r#"<script>window.probeApi={transformCallback:f=>f,invoke:async(c,a)=>{
              if(c==='plugin:event|listen' && a.event==='suggestions:state')window.deliver=payload=>a.handler({payload});
            }}</script>"#;
            (
                "text/html",
                String::from_utf8(bytes)
                    .unwrap()
                    .replace("<head>", &format!("<head>{adapter}"))
                    .into_bytes(),
            )
        } else if name.ends_with(".css") {
            ("text/css", bytes)
        } else {
            ("text/html", bytes)
        }
    } else {
        return response.status(404).body(vec![]).unwrap();
    };
    response
        .header("Content-Type", format!("{mime}; charset=utf-8"))
        .body(bytes)
        .unwrap()
}

#[test]
#[ignore = "isolated WebView2 laboratory, run scripts/measure-probe.ps1"]
fn isolated_gpu() {
    assert!(
        Path::new("../dist/index.html").exists(),
        "build desktop first"
    );
    let out = std::path::PathBuf::from(std::env::var_os("ISLAND_PROBE_DIR").unwrap());
    let events = out.join("events.csv");
    let cases = std::env::var("ISLAND_PROBE_CASES").unwrap();
    let mut ctx = tauri::generate_context!();
    ctx.config_mut().app.windows.clear();
    let (tx, rx) = mpsc::channel();
    let app = tauri::Builder::default()
        .any_thread()
        .register_uri_scheme_protocol("probe", |_, req| asset(req.uri().path()))
        .setup(move |app| {
            let win = WebviewWindowBuilder::new(
                app,
                "experiment",
                WebviewUrl::CustomProtocol("probe://localhost/probe.html".parse()?),
            )
            .inner_size(760., 688.)
            .decorations(false)
            .transparent(true)
            .visible(false)
            .focused(false)
            .data_directory(out.join("profile"))
            .on_document_title_changed(move |_, title| {
                if title.starts_with("probe-") {
                    let _ = tx.send(title);
                }
            })
            .build()?;
            win.with_webview(|v| unsafe { v.controller().SetIsVisible(true).unwrap() })?;
            let handle = app.handle().clone();
            thread::spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let log = |s: &str| {
                        use std::io::Write;
                        let mut f = fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(out.join("events.csv"))
                            .unwrap();
                        writeln!(
                            f,
                            "{},{}",
                            std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap()
                                .as_millis(),
                            s
                        )
                        .unwrap();
                    };
                    log(&format!("pid-{}", std::process::id()));
                    let ready = rx.recv_timeout(Duration::from_secs(15)).unwrap();
                    log(&ready);
                    assert!(ready.starts_with("probe-ready-visible"));
                    for spec in cases.split(',') {
                        let mut fields = spec.split(':');
                        let case = fields.next().unwrap();
                        let count: u64 = fields.next().unwrap().parse().unwrap();
                        let rest: u64 = fields.next().unwrap().parse().unwrap();
                        assert!(matches!(
                            case,
                            "blank"
                                | "static"
                                | "square"
                                | "shadow"
                                | "filter"
                                | "ticker"
                                | "hint"
                                | "eq"
                                | "snap"
                                | "morph"
                                | "resize"
                                | "soft"
                                | "open"
                                | "settings"
                                | "selection"
                                | "low"
                                | "still"
                                | "breath"
                                | "spin"
                                | "scroll"
                                | "both"
                                | "all"
                                | "balanced"
                                | "paced"
                        ));
                        let memory = |low| {
                            win.with_webview(move |v| unsafe {
                                let core = v
                                    .controller()
                                    .CoreWebView2()
                                    .unwrap()
                                    .cast::<ICoreWebView2_19>()
                                    .unwrap();
                                core.SetMemoryUsageTargetLevel(if low {
                                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                                } else {
                                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                                })
                                .unwrap()
                            })
                            .unwrap()
                        };
                        log(&format!("begin-{case}"));
                        if case == "low" {
                            memory(true);
                        }
                        if case == "resize" {
                            for _ in 0..count {
                                for h in [144., 688.] {
                                    win.set_size(tauri::LogicalSize::new(760., h)).unwrap();
                                    thread::sleep(Duration::from_millis(650));
                                }
                            }
                        } else {
                            win.eval(format!("runProbe('{case}',{count})")).unwrap();
                            let end = Instant::now() + Duration::from_secs(60 + count * 4);
                            loop {
                                let title = rx
                                    .recv_timeout(end.saturating_duration_since(Instant::now()))
                                    .unwrap();
                                log(&title);
                                assert!(!title.starts_with("probe-error"), "{title}");
                                if title.starts_with("probe-end") {
                                    break;
                                }
                            }
                        }
                        log(&format!("rest-{case}"));
                        thread::sleep(Duration::from_secs(rest));
                        if case == "low" {
                            memory(false);
                        }
                    }
                    log("complete");
                }));
                handle.exit(if result.is_ok() { 0 } else { 1 });
            });
            Ok(())
        })
        .build(ctx)
        .unwrap();
    assert_eq!(app.run_return(|_, _| {}), 0);
    assert!(fs::read_to_string(events)
        .unwrap()
        .trim_end()
        .ends_with(",complete"));
}
