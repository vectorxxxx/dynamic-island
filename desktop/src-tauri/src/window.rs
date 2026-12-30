//! Window placement (top-center of the primary monitor) and the click-through
//! cursor hit-test loop.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, PhysicalPosition};

use crate::state::{HitRect, HitRegions, Shared};

/// Vertical gap (physical px at 100% scale) between the screen top and window.
const TOP_GAP: i32 = 6;

/// Place the island window centered against the top edge of the primary monitor
/// and make it initially click-through.
pub fn place(app: &AppHandle) {
    let Some(win) = app.get_webview_window("main") else {
        return;
    };

    if let Ok(Some(monitor)) = win.primary_monitor() {
        if let Ok(size) = win.outer_size() {
            let pos = Screen::from_monitor(&monitor).position(
                size.width as i32,
                monitor.scale_factor(),
                "center",
            );
            let _ = win.set_position(pos);
        }
    }

    let _ = win.set_ignore_cursor_events(true);
    // Show only after placement so it never flashes at the default position.
    let _ = win.show();
}

/// Continuously hit-test the OS cursor against the island's reported bounds.
/// Toggles click-through and emits `cursor:over` transitions so the frontend can
/// expand/collapse even while the window is click-through.
pub fn start_cursor_thread(app: AppHandle, shared: Arc<Shared>) {
    std::thread::Builder::new()
        .name("cursor-hit-test".into())
        .spawn(move || {
            let ignoring = AtomicBool::new(true);
            let mut last_over = false;

            loop {
                std::thread::sleep(Duration::from_millis(30));

                let Some(win) = app.get_webview_window("main") else {
                    continue;
                };

                let regions = *shared.hit_rect.lock().unwrap();
                let (inside, over_control) = regions
                    .and_then(|r| cursor_position(&win).map(|(x, y)| hit_test(r, x, y)))
                    .unwrap_or_default();
                let interactive =
                    inside || over_control || shared.palette.active.load(Ordering::Relaxed);
                if interactive == ignoring.load(Ordering::Relaxed) {
                    let _ = win.set_ignore_cursor_events(!interactive);
                    ignoring.store(!interactive, Ordering::Relaxed);
                }

                if inside != last_over {
                    last_over = inside;
                    let _ = app.emit("cursor:over", inside);
                }
            }
        })
        .expect("failed to spawn cursor hit-test thread");
}

// Only the main pill triggers expansion. The satellite has a circular hit
// area so the corners and the gap remain available to the window below.
fn hit_test(regions: HitRegions, x: f64, y: f64) -> (bool, bool) {
    let inside = |r: HitRect| {
        r.w > 0.0 && r.h > 0.0 && x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
    };
    let satellite = regions.satellite.is_some_and(|r| {
        let dx = x - (r.x + r.w / 2.0);
        let dy = y - (r.y + r.h / 2.0);
        let radius = r.w.min(r.h) / 2.0;
        radius > 0.0 && dx * dx + dy * dy <= radius * radius
    });
    (
        inside(regions.island),
        satellite || regions.banner.is_some_and(inside),
    )
}

#[cfg(windows)]
fn cursor_position(win: &tauri::WebviewWindow) -> Option<(f64, f64)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    let mut p = POINT::default();
    unsafe {
        GetCursorPos(&mut p).ok()?;
    }
    let pos = win.outer_position().ok()?;
    let scale = win.scale_factor().ok()?;
    Some(((p.x - pos.x) as f64 / scale, (p.y - pos.y) as f64 / scale))
}

#[cfg(not(windows))]
fn cursor_position(_win: &tauri::WebviewWindow) -> Option<(f64, f64)> {
    None
}

// Geometry is always in physical screen coordinates, including negative origins.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Screen {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Screen {
    fn from_monitor(m: &tauri::Monitor) -> Self {
        let p = m.position();
        let s = m.size();
        Self {
            x: p.x,
            y: p.y,
            w: s.width as i32,
            h: s.height as i32,
        }
    }

    fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    fn position(self, width: i32, scale: f64, align: &str) -> PhysicalPosition<i32> {
        let room = self.w - width;
        let offset = match align {
            "left" if room > 0 => 0,
            "right" if room > 0 => room,
            _ => room / 2,
        };
        PhysicalPosition::new(
            self.x + offset,
            self.y + (TOP_GAP as f64 * scale).round() as i32,
        )
    }

    fn covered_by(self, client: Screen) -> bool {
        client.x <= self.x + 1
            && client.y <= self.y + 1
            && client.x + client.w >= self.x + self.w - 1
            && client.y + client.h >= self.y + self.h - 1
    }
}

#[cfg(windows)]
fn foreground_covers(screen: Screen) -> bool {
    use windows::Win32::{
        Foundation::{POINT, RECT},
        Graphics::Gdi::ClientToScreen,
        UI::WindowsAndMessaging::*,
    };
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null()
            || hwnd == GetShellWindow()
            || hwnd == GetDesktopWindow()
            || IsIconic(hwnd).as_bool()
            || !IsWindowVisible(hwnd).as_bool()
        {
            return false;
        }
        let mut name = [0u16; 128];
        let len = GetClassNameW(hwnd, &mut name);
        if matches!(
            String::from_utf16_lossy(&name[..len as usize]).as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return false;
        }
        // The client area excludes resize borders of normally maximized windows.
        let mut rect = RECT::default();
        let mut origin = POINT::default();
        if GetClientRect(hwnd, &mut rect).is_err() || !ClientToScreen(hwnd, &mut origin).as_bool() {
            return false;
        }
        screen.covered_by(Screen {
            x: origin.x,
            y: origin.y,
            w: rect.right,
            h: rect.bottom,
        })
    }
}

#[cfg(not(windows))]
fn foreground_covers(_: Screen) -> bool {
    false
}

#[derive(serde::Serialize)]
pub struct DesktopStatus {
    fullscreen: bool,
    candidate: Option<(i32, i32)>,
}

/// Wait for two samples on the same monitor before following. A busy island
/// remains in place unless its display was unplugged.
#[tauri::command]
pub async fn sync_desktop(
    window: tauri::WebviewWindow,
    follow: bool,
    busy: bool,
    align: String,
    previous: Option<(i32, i32)>,
) -> Result<DesktopStatus, String> {
    let monitors = window.available_monitors().map_err(|e| e.to_string())?;
    let primary = window.primary_monitor().map_err(|e| e.to_string())?;
    let fallback = primary.as_ref().or(monitors.first()).ok_or("no screen")?;
    let pos = window.outer_position().map_err(|e| e.to_string())?;
    let size = window.outer_size().map_err(|e| e.to_string())?;
    let at = |x, y| {
        monitors
            .iter()
            .find(|m| Screen::from_monitor(m).contains(x, y))
    };
    let current = at(pos.x + size.width as i32 / 2, pos.y);
    let pointer = if follow && !busy {
        window
            .cursor_position()
            .ok()
            .and_then(|p| at(p.x.floor() as i32, p.y.floor() as i32))
    } else {
        None
    };
    let candidate = pointer.map(|m| (m.position().x, m.position().y));
    let target = if busy || (follow && (candidate.is_none() || candidate != previous)) {
        current.unwrap_or(fallback)
    } else {
        pointer.unwrap_or(fallback)
    };
    let screen = Screen::from_monitor(target);
    let desired = screen.position(size.width as i32, target.scale_factor(), &align);
    if desired != pos {
        window.set_position(desired).map_err(|e| e.to_string())?;
    }
    Ok(DesktopStatus {
        fullscreen: foreground_covers(screen),
        candidate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn controls_do_not_expand_island_or_block_gap() {
        let r = HitRegions {
            island: HitRect {
                x: 0.,
                y: 0.,
                w: 180.,
                h: 40.,
            },
            satellite: Some(HitRect {
                x: 190.,
                y: 0.,
                w: 40.,
                h: 40.,
            }),
            banner: Some(HitRect {
                x: 0.,
                y: 54.,
                w: 400.,
                h: 60.,
            }),
        };
        assert_eq!(hit_test(r, 120., 20.), (true, false));
        assert_eq!(hit_test(r, 210., 20.), (false, true));
        assert_eq!(hit_test(r, 210., 70.), (false, true));
        assert_eq!(hit_test(r, 185., 20.), (false, false));
        assert_eq!(hit_test(r, 191., 1.), (false, false));
    }

    const LEFT: Screen = Screen {
        x: -1920,
        y: -100,
        w: 1920,
        h: 1080,
    };

    #[test]
    fn fullscreen_is_local_and_excludes_taskbar() {
        assert!(LEFT.covered_by(LEFT));
        assert!(!LEFT.covered_by(Screen { x: 0, ..LEFT }));
        assert!(!LEFT.covered_by(Screen { h: 1040, ..LEFT }));
    }

    #[test]
    fn placement_respects_negative_origins_dpi_and_seams() {
        assert!(LEFT.contains(-1, 0));
        assert!(!LEFT.contains(0, 0));
        assert_eq!(
            LEFT.position(760, 1.5, "center"),
            PhysicalPosition::new(-1340, -91)
        );
        assert_eq!(LEFT.position(760, 1.0, "left").x, -1920);
        assert_eq!(LEFT.position(760, 1.0, "right").x, -760);
    }
}
