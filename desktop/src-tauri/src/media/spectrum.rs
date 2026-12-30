//! On-demand, process-scoped visualization. Only four unsigned magnitudes
//! cross the helper boundary, never PCM or a microphone stream.
use crate::state::MediaInfo;
use std::{
    io::Read,
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Listener, Manager};

// Adapted from Islet src/audio-target.js (MIT, see public/Islet-LICENSE.txt).
fn target(source: &str) -> Option<String> {
    let id = source.trim().to_ascii_lowercase();
    let name = match id.as_str() {
        "spotify" => "spotify",
        s if s.starts_with("spotifyab.spotifymusic_") => "spotify",
        "chrome" | "msedge" | "brave" | "opera" | "firefox" | "cloudmusic" | "qqmusic"
        | "kugou" | "foobar2000" | "vlc" => &id,
        "308046b0af4a39cb" => "firefox",
        s if s.starts_with("microsoft.microsoftedge_") || s.starts_with("microsoftedge.") => {
            "msedge"
        }
        s if s.starts_with("appleinc.applemusicwin_") => "applemusic",
        s if s.starts_with("microsoft.zunemusic_") => "microsoft.media.player",
        s if s.contains("neteasecloudmusic") => "cloudmusic",
        s if s.starts_with("tencent.qqmusic") => "qqmusic",
        _ => id.rsplit(['/', '\\']).next()?.strip_suffix(".exe")?,
    };
    (!name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b)))
    .then(|| name.to_owned())
}

struct Worker {
    process: Child,
    name: String,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

pub(super) struct Analyzer {
    visible: Arc<Mutex<Option<Instant>>>,
    worker: Option<Worker>,
    retry: Option<(String, Instant)>,
}

impl Analyzer {
    pub(super) fn new(app: &AppHandle) -> Self {
        let visible = Arc::new(Mutex::new(None));
        let gate = visible.clone();
        app.listen("spectrum:visible", move |e| {
            *gate.lock().unwrap() = (e.payload() == "true").then(Instant::now);
        });
        Self {
            visible,
            worker: None,
            retry: None,
        }
    }

    pub(super) fn update(&mut self, app: &AppHandle, media: &MediaInfo) {
        let visible = self
            .visible
            .lock()
            .unwrap()
            .is_some_and(|t| t.elapsed() < Duration::from_secs(3));
        let shown = visible
            && app
                .get_webview_window("main")
                .is_some_and(|w| w.is_visible().unwrap_or(false));
        let desired = (media.playing && shown)
            .then(|| target(&media.source))
            .flatten();
        if let Some(worker) = &mut self.worker {
            if Some(&worker.name) == desired.as_ref() {
                if matches!(worker.process.try_wait(), Ok(None)) {
                    return;
                }
                self.retry = Some((worker.name.clone(), Instant::now()));
            }
            self.worker = None;
            let _ = app.emit("media:spectrum", [0u8; 4]);
        }
        let Some(name) = desired else { return };
        if self
            .retry
            .as_ref()
            .is_some_and(|(last, t)| last == &name && t.elapsed() < Duration::from_secs(15))
        {
            return;
        }
        self.retry = None;
        let Ok(dir) = app.path().resource_dir() else {
            return;
        };
        let child = Command::new(dir.join("island-spectrum.exe"))
            .arg(&name)
            .creation_flags(0x08000000) // CREATE_NO_WINDOW
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut process) = child else {
            self.retry = Some((name, Instant::now()));
            return;
        };
        let mut stream = process.stdout.take().expect("piped stdout");
        let app = app.clone();
        self.worker = Some(Worker { process, name });
        std::thread::spawn(move || {
            let mut bars = [0u8; 4];
            let mut previous = [0u8; 4];
            while stream.read_exact(&mut bars).is_ok() {
                if bars != previous {
                    let _ = app.emit("media:spectrum", bars);
                    previous = bars;
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::target;

    #[test]
    fn maps_player_ids_without_falling_back_to_the_system_mix() {
        for (id, expected) in [
            ("SpotifyAB.SpotifyMusic_x!Spotify", "spotify"),
            ("Chrome", "chrome"),
            ("MSEdge", "msedge"),
            ("308046B0AF4A39CB", "firefox"),
            ("QQMusic.exe", "qqmusic"),
            ("NeteaseCloudMusic", "cloudmusic"),
            (r"C:\Program Files\VLC\vlc.exe", "vlc"),
            ("AppleInc.AppleMusicWin_x!App", "applemusic"),
        ] {
            assert_eq!(target(id).as_deref(), Some(expected));
        }
        for id in ["", "Unknown.App!Something", "bad name.exe", "bad\nname.exe"] {
            assert_eq!(target(id), None);
        }
    }
}
