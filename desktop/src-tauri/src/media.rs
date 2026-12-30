//! Now-playing integration via the Windows System Media Transport Controls
//! (SMTC). WinRT callbacks only enqueue work. The worker owns every subscription.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Weak,
};
use std::time::{Duration, Instant};
use windows::{
    Foundation::{EventRegistrationToken, TypedEventHandler},
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
    },
};

use tauri::{AppHandle, Emitter};

use crate::state::{MediaCmd, MediaInfo};

#[cfg(windows)]
mod spectrum;

const POLL: Duration = Duration::from_millis(800);

fn enqueue_refresh(pending: &AtomicBool, tx: &Sender<MediaCmd>) {
    if !pending.swap(true, Ordering::AcqRel) {
        let _ = tx.send(MediaCmd::Refresh);
    }
}

/// Start the media worker and return a command sender.
pub fn start(app: AppHandle) -> Arc<Sender<MediaCmd>> {
    let (tx, rx) = mpsc::channel::<MediaCmd>();
    let tx = Arc::new(tx);
    let weak = Arc::downgrade(&tx);
    std::thread::Builder::new()
        .name("media-worker".into())
        .spawn(move || run(app, rx, weak))
        .expect("failed to spawn media worker");
    tx
}

#[cfg(windows)]
fn run(app: AppHandle, rx: Receiver<MediaCmd>, tx: Weak<Sender<MediaCmd>>) {
    use windows::Win32::System::Com::CoIncrementMTAUsage;

    // Join the multi-threaded apartment so WinRT async `.get()` calls work.
    unsafe {
        let _ = CoIncrementMTAUsage();
    }

    let manager = match Manager::RequestAsync().and_then(|op| op.get()) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("[island] SMTC unavailable: {e}");
            // Still drain commands so senders don't error endlessly.
            while rx.recv().is_ok() {}
            return;
        }
    };

    let mut last_track_key = String::new();
    let mut spectrum = spectrum::Analyzer::new(&app);

    let pending = Arc::new(AtomicBool::new(false));
    let events = pending.clone();
    let wake = move || {
        if let Some(tx) = tx.upgrade() {
            enqueue_refresh(&events, &tx);
        }
        Ok(())
    };
    // Some players deliver timeline events at video frame rate.
    // Ignore redundant ticks, but never throttle controls or track changes.
    macro_rules! callback {
        () => {{
            let wake = wake.clone();
            TypedEventHandler::new(move |_, _| wake())
        }};
    }
    let token = manager.CurrentSessionChanged(&callback!()).ok();
    let mut binding: Option<Binding> = None;
    let mut previous = MediaInfo::default();
    let mut command = MediaCmd::Snapshot;
    loop {
        let force = matches!(command, MediaCmd::Snapshot);
        match command {
            MediaCmd::Refresh => pending.store(false, Ordering::Release),
            MediaCmd::Snapshot => last_track_key.clear(),
            action => execute(&manager, action),
        }
        let session = manager.GetCurrentSession().ok();
        if session.as_ref() != binding.as_ref().map(|b| &b.session) {
            binding = session.map(|session| Binding {
                media: session.MediaPropertiesChanged(&callback!()).ok(),
                playback: session.PlaybackInfoChanged(&callback!()).ok(),
                timeline: {
                    let wake = wake.clone();
                    let last = std::sync::Mutex::new(None::<Instant>);
                    session
                        .TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                            let mut last = last.lock().unwrap();
                            if last.is_none_or(|t| t.elapsed() >= POLL) {
                                *last = Some(Instant::now());
                                wake()?;
                            }
                            Ok(())
                        }))
                        .ok()
                },
                session,
            });
        }
        let healthy = token.is_some() && binding.as_ref().is_none_or(Binding::complete);
        let info = read_now_playing(
            binding.as_ref().map(|b| &b.session),
            &mut last_track_key,
            &app,
        );
        let last_read = Instant::now();
        spectrum.update(&app, &info);
        if force || previous != info {
            let _ = app.emit("media:update", &info);
        }
        previous = info;
        // Keep spectrum visibility responsive without fetching metadata on every tick.
        command = loop {
            let delay = if previous.playing || !healthy {
                POLL
            } else {
                Duration::from_secs(6)
            };
            match rx.recv_timeout(delay) {
                Ok(cmd) => break cmd,
                Err(RecvTimeoutError::Timeout)
                    if healthy && last_read.elapsed() < Duration::from_secs(4) =>
                {
                    spectrum.update(&app, &previous);
                }
                Err(RecvTimeoutError::Timeout) => break MediaCmd::Refresh,
                Err(RecvTimeoutError::Disconnected) => {
                    if let Some(t) = token {
                        let _ = manager.RemoveCurrentSessionChanged(t);
                    }
                    return;
                }
            }
        };
    }
}

struct Binding {
    session: Session,
    media: Option<EventRegistrationToken>,
    playback: Option<EventRegistrationToken>,
    timeline: Option<EventRegistrationToken>,
}

impl Binding {
    fn complete(&self) -> bool {
        self.media.is_some() && self.playback.is_some() && self.timeline.is_some()
    }
}

impl Drop for Binding {
    fn drop(&mut self) {
        if let Some(t) = self.media {
            let _ = self.session.RemoveMediaPropertiesChanged(t);
        }
        if let Some(t) = self.playback {
            let _ = self.session.RemovePlaybackInfoChanged(t);
        }
        if let Some(t) = self.timeline {
            let _ = self.session.RemoveTimelinePropertiesChanged(t);
        }
    }
}

/// Payload for the dedicated `media:art` event. Decoupled from the frequent
/// `media:update` so we only ship the (potentially large) base64 image when the
/// track actually changes, never on every poll.
#[derive(serde::Serialize, Clone)]
struct ArtPayload {
    key: String,
    art: Option<String>,
}

#[cfg(windows)]
fn execute(
    manager: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager,
    cmd: MediaCmd,
) {
    if let Ok(session) = manager.GetCurrentSession() {
        let _ = match cmd {
            MediaCmd::Refresh | MediaCmd::Snapshot => return,
            MediaCmd::Toggle => session.TryTogglePlayPauseAsync().and_then(|op| op.get()),
            MediaCmd::Play => session.TryPlayAsync().and_then(|op| op.get()),
            MediaCmd::Pause => session.TryPauseAsync().and_then(|op| op.get()),
            MediaCmd::Next => session.TrySkipNextAsync().and_then(|op| op.get()),
            MediaCmd::Prev => session.TrySkipPreviousAsync().and_then(|op| op.get()),
        };
    }
}

#[cfg(windows)]
fn read_now_playing(
    current: Option<&Session>,
    last_track_key: &mut String,
    app: &AppHandle,
) -> MediaInfo {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;

    let session = match current {
        Some(s) => s,
        None => {
            if !last_track_key.is_empty() {
                last_track_key.clear();
                let _ = app.emit(
                    "media:art",
                    ArtPayload {
                        key: String::new(),
                        art: None,
                    },
                );
            }
            return MediaInfo::default();
        }
    };

    let mut info = MediaInfo::default();
    info.has_media = true;

    if let Ok(props) = session.TryGetMediaPropertiesAsync().and_then(|op| op.get()) {
        info.title = props.Title().map(|h| h.to_string()).unwrap_or_default();
        info.artist = props.Artist().map(|h| h.to_string()).unwrap_or_default();
        info.album = props
            .AlbumTitle()
            .map(|h| h.to_string())
            .unwrap_or_default();

        let key = format!("{}|{}", info.title, info.artist);
        info.track_key = key.clone();
        if key != *last_track_key {
            *last_track_key = key.clone();
            // Read art only when the track changes; ship it on its own channel.
            let art = props.Thumbnail().ok().and_then(|t| read_thumbnail(&t).ok());
            let _ = app.emit("media:art", ArtPayload { key, art });
        }
    }

    if info.title.is_empty() && info.artist.is_empty() {
        // A "current session" with no metadata isn't worth showing.
        info.has_media = false;
        info.track_key.clear();
        return info;
    }

    if let Ok(playback) = session.GetPlaybackInfo() {
        info.playing = playback
            .PlaybackStatus()
            .map(|s| s == Status::Playing)
            .unwrap_or(false);
        if let Ok(controls) = playback.Controls() {
            info.can_next = controls.IsNextEnabled().unwrap_or(false);
            info.can_prev = controls.IsPreviousEnabled().unwrap_or(false);
        }
    }

    if let Ok(timeline) = session.GetTimelineProperties() {
        info.position_secs = timeline.Position().map(ticks_to_secs).unwrap_or(0.0);
        info.duration_secs = timeline.EndTime().map(ticks_to_secs).unwrap_or(0.0);
    }

    info.source = session
        .SourceAppUserModelId()
        .map(|h| h.to_string())
        .unwrap_or_default();
    info
}

#[cfg(windows)]
fn ticks_to_secs(t: windows::Foundation::TimeSpan) -> f64 {
    // TimeSpan.Duration is in 100-nanosecond units.
    t.Duration as f64 / 10_000_000.0
}

/// Detect the real image MIME type from the leading magic bytes. We trust the
/// bytes over the stream's advertised `ContentType` (some apps lie or leave it
/// blank, which is what produced broken `data:` URLs / broken-image icons).
fn sniff_image_mime(b: &[u8]) -> Option<&'static str> {
    if b.len() < 12 {
        return None;
    }
    if b[0] == 0xFF && b[1] == 0xD8 && b[2] == 0xFF {
        return Some("image/jpeg");
    }
    if b[..8] == [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A] {
        return Some("image/png");
    }
    if &b[..6] == b"GIF87a" || &b[..6] == b"GIF89a" {
        return Some("image/gif");
    }
    if &b[..2] == b"BM" {
        return Some("image/bmp");
    }
    if &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    None
}

#[cfg(windows)]
fn read_thumbnail(
    reference: &windows::Storage::Streams::IRandomAccessStreamReference,
) -> windows::core::Result<String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use windows::core::Interface;
    use windows::Storage::Streams::{DataReader, IInputStream};

    let stream = reference.OpenReadAsync()?.get()?;
    let size = stream.Size()?;
    if size == 0 || size > 8 * 1024 * 1024 {
        return Err(windows::core::Error::empty());
    }

    let input: IInputStream = stream.cast()?;
    let reader = DataReader::CreateDataReader(&input)?;
    // Read exactly what is available; some streams report a size larger than
    // the bytes they actually deliver, so honour the loaded count.
    let loaded = reader.LoadAsync(size as u32)?.get()?;
    if loaded == 0 {
        return Err(windows::core::Error::empty());
    }
    let mut buf = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut buf)?;

    // Only emit a data URL we are confident a browser can render. Otherwise the
    // frontend shows a clean placeholder instead of a broken-image icon.
    let mime = sniff_image_mime(&buf).ok_or_else(windows::core::Error::empty)?;
    Ok(format!("data:{};base64,{}", mime, STANDARD.encode(&buf)))
}

#[cfg(not(windows))]
fn run(_app: AppHandle, rx: Receiver<MediaCmd>, _tx: Weak<Sender<MediaCmd>>) {
    while rx.recv().is_ok() {}
}

#[cfg(test)]
mod event_tests {
    use super::*;
    #[test]
    fn bursts_coalesce_without_swallowing_controls() {
        let (tx, rx) = mpsc::channel();
        let pending = AtomicBool::new(false);
        for _ in 0..100 {
            enqueue_refresh(&pending, &tx);
        }
        tx.send(MediaCmd::Next).unwrap();
        assert!(matches!(rx.try_recv(), Ok(MediaCmd::Refresh)));
        pending.store(false, Ordering::Release);
        enqueue_refresh(&pending, &tx);
        assert!(matches!(rx.try_recv(), Ok(MediaCmd::Next)));
        assert!(matches!(rx.try_recv(), Ok(MediaCmd::Refresh)));
        assert!(rx.try_recv().is_err());
    }
    #[test]
    #[ignore = "requires interactive Windows media services"]
    fn subscribe_without_controlling_playback() {
        unsafe {
            windows::Win32::System::Com::CoIncrementMTAUsage().unwrap();
        }
        let manager = Manager::RequestAsync().unwrap().get().unwrap();
        let token = manager
            .CurrentSessionChanged(&TypedEventHandler::new(|_, _| Ok(())))
            .unwrap();
        if let Ok(session) = manager.GetCurrentSession() {
            let binding = Binding {
                media: session
                    .MediaPropertiesChanged(&TypedEventHandler::new(|_, _| Ok(())))
                    .ok(),
                playback: session
                    .PlaybackInfoChanged(&TypedEventHandler::new(|_, _| Ok(())))
                    .ok(),
                timeline: session
                    .TimelinePropertiesChanged(&TypedEventHandler::new(|_, _| Ok(())))
                    .ok(),
                session,
            };
            assert!(binding.complete());
            println!("session subscriptions registered");
        } else {
            println!("manager only, no active session");
        }
        manager.RemoveCurrentSessionChanged(token).unwrap();
    }
}
