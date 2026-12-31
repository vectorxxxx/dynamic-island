//! Monitor placement, cursor following, and click-through hit testing.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
#[cfg(windows)]
use std::time::Instant;

use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewWindow};

use crate::state::{HitRect, HitRegions, Shared};

/// Vertical gap (physical px at 100% scale) between the screen top and window.
const TOP_GAP: i32 = 6;

#[cfg(windows)]
const FOLLOW_DWELL: Duration = Duration::from_millis(120);

#[cfg(windows)]
#[derive(Default)]
pub(crate) struct MonitorDwell {
    current: Option<(usize, Instant)>,
}

#[cfg(windows)]
impl MonitorDwell {
    fn observe(&mut self, monitor: Option<usize>, now: Instant) {
        if monitor != self.current.map(|(id, _)| id) {
            self.current = monitor.map(|id| (id, now));
        }
    }

    fn settled(&self, monitor: usize, now: Instant) -> bool {
        self.current
            .is_some_and(|(id, since)| id == monitor && now - since >= FOLLOW_DWELL)
    }
}

/// Place the island window centered against the top edge of the primary monitor
/// and make it initially click-through.
pub fn place(app: &AppHandle) {
    let Some(win) = app.get_webview_window("main") else {
        return;
    };

    if let Ok(Some(monitor)) = win.primary_monitor() {
        let _ = WindowGeometry::read(&win)
            .and_then(|geometry| place_on_monitor(&win, geometry, &monitor, "center"));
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
            let mut ignoring = true;
            let mut last_over = false;

            loop {
                std::thread::sleep(Duration::from_millis(30));

                let Some(win) = app.get_webview_window("main") else {
                    continue;
                };

                let cursor = desktop_cursor();
                #[cfg(windows)]
                shared
                    .cursor_monitor
                    .lock()
                    .unwrap()
                    .observe(cursor.and_then(monitor_at_cursor), Instant::now());

                let regions = *shared.hit_rect.lock().unwrap();
                let (inside, over_control) = if let Some((r, p)) = regions.zip(cursor) {
                    let Some((x, y)) = cursor_in_window(&win, p) else {
                        // A delayed geometry read is not evidence of a pointer exit.
                        continue;
                    };
                    hit_test(r, x, y)
                } else {
                    (false, false)
                };
                if inside != last_over && app.emit("cursor:over", inside).is_ok() {
                    last_over = inside;
                }
                let interactive =
                    inside || over_control || shared.palette.active.load(Ordering::Relaxed);
                if interactive == ignoring && win.set_ignore_cursor_events(!interactive).is_ok() {
                    ignoring = !interactive;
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
fn desktop_cursor() -> Option<PhysicalPosition<i32>> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    let mut p = POINT::default();
    unsafe {
        GetCursorPos(&mut p).ok()?;
    }
    Some(PhysicalPosition::new(p.x, p.y))
}

#[cfg(not(windows))]
fn desktop_cursor() -> Option<PhysicalPosition<i32>> {
    None
}

#[cfg(windows)]
fn monitor_at_cursor(p: PhysicalPosition<i32>) -> Option<usize> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONULL};

    let monitor = unsafe { MonitorFromPoint(POINT { x: p.x, y: p.y }, MONITOR_DEFAULTTONULL) };
    (!monitor.0.is_null()).then_some(monitor.0 as usize)
}

fn cursor_in_window(win: &WebviewWindow, cursor: PhysicalPosition<i32>) -> Option<(f64, f64)> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let window = win.clone();
    // Read the origin and DPI together, outside any in-progress placement.
    win.run_on_main_thread(move || {
        let local = window
            .outer_position()
            .ok()
            .zip(window.scale_factor().ok())
            .map(|(pos, scale)| local_point(cursor, pos, scale));
        let _ = tx.send(local);
    })
    .ok()?;
    rx.recv_timeout(Duration::from_millis(150)).ok()?
}

fn local_point(
    cursor: PhysicalPosition<i32>,
    origin: PhysicalPosition<i32>,
    scale: f64,
) -> (f64, f64) {
    (
        (cursor.x - origin.x) as f64 / scale,
        (cursor.y - origin.y) as f64 / scale,
    )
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

    fn target_position(
        self,
        width: i32,
        current_scale: f64,
        target_scale: f64,
        align: &str,
    ) -> PhysicalPosition<i32> {
        let target_width = (width as f64 / current_scale * target_scale).round() as i32;
        self.position(target_width, target_scale, align)
    }

    fn covered_by(self, client: Screen) -> bool {
        client.x <= self.x + 1
            && client.y <= self.y + 1
            && client.x + client.w >= self.x + self.w - 1
            && client.y + client.h >= self.y + self.h - 1
    }
}

struct WindowGeometry {
    position: PhysicalPosition<i32>,
    width: i32,
    scale: f64,
}

impl WindowGeometry {
    fn cursor_outside(
        &self,
        regions: Option<HitRegions>,
        cursor: Option<PhysicalPosition<i32>>,
    ) -> bool {
        regions.zip(cursor).is_some_and(|(r, p)| {
            let (x, y) = local_point(p, self.position, self.scale);
            hit_test(r, x, y) == (false, false)
        })
    }

    fn read(win: &WebviewWindow) -> tauri::Result<Self> {
        Ok(Self {
            position: win.outer_position()?,
            width: win.outer_size()?.width as i32,
            scale: win.scale_factor()?,
        })
    }
}

// Called on the window thread so the native move and any resulting DPI change
// finish before the post-move geometry is read.
fn place_on_monitor(
    win: &WebviewWindow,
    geometry: WindowGeometry,
    monitor: &tauri::Monitor,
    align: &str,
) -> tauri::Result<()> {
    let screen = Screen::from_monitor(monitor);
    let target_scale = monitor.scale_factor();
    let desired = screen.target_position(geometry.width, geometry.scale, target_scale, align);
    if desired == geometry.position {
        return Ok(());
    }

    move_window(win, desired)?;
    #[cfg(windows)]
    if geometry.scale != target_scale {
        // Windows/Tao may adjust both the position and size in WM_DPICHANGED.
        let landed = win.outer_position()?;
        let aligned = screen.position(win.outer_size()?.width as i32, target_scale, align);
        if aligned != landed {
            move_window(win, aligned)?;
        }
    }
    Ok(())
}

#[cfg(windows)]
fn move_window(win: &WebviewWindow, position: PhysicalPosition<i32>) -> tauri::Result<()> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    };

    let hwnd = HWND(win.hwnd()?.0);
    // Let the DPI handler resize from the source dimensions.
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            position.x,
            position.y,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
        )
    }
    .map_err(|err| tauri::Error::Io(std::io::Error::other(err)))
}

#[cfg(not(windows))]
fn move_window(win: &WebviewWindow, position: PhysicalPosition<i32>) -> tauri::Result<()> {
    win.set_position(position)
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
#[serde(rename_all = "camelCase")]
pub struct DesktopStatus {
    fullscreen: bool,
    candidate: Option<(i32, i32)>,
    cursor_outside: bool,
}

/// Follow a settled cursor. A busy island stays put unless its display was unplugged.
#[tauri::command]
pub async fn sync_desktop(
    window: WebviewWindow,
    follow: bool,
    busy: bool,
    align: String,
    previous: Option<(i32, i32)>,
) -> Result<DesktopStatus, String> {
    let (tx, mut rx) = tauri::async_runtime::channel(1);
    let win = window.clone();
    window
        .run_on_main_thread(move || {
            let _ = tx.try_send(sync_placement(&win, follow, busy, &align, previous));
        })
        .map_err(|e| e.to_string())?;
    rx.recv()
        .await
        .ok_or_else(|| "window thread closed".to_owned())?
}

fn sync_placement(
    window: &WebviewWindow,
    follow: bool,
    busy: bool,
    align: &str,
    previous: Option<(i32, i32)>,
) -> Result<DesktopStatus, String> {
    let monitors = window.available_monitors().map_err(|e| e.to_string())?;
    let primary = window.primary_monitor().map_err(|e| e.to_string())?;
    let fallback = primary.as_ref().or(monitors.first()).ok_or("no screen")?;
    let geometry = WindowGeometry::read(window).map_err(|e| e.to_string())?;
    let at = |x, y| {
        monitors
            .iter()
            .find(|m| Screen::from_monitor(m).contains(x, y))
    };
    let current = at(
        geometry.position.x + geometry.width / 2,
        geometry.position.y,
    );
    let cursor = if follow && !busy {
        #[cfg(windows)]
        {
            desktop_cursor()
        }
        #[cfg(not(windows))]
        {
            window
                .cursor_position()
                .ok()
                .map(|p| PhysicalPosition::new(p.x.floor() as i32, p.y.floor() as i32))
        }
    } else {
        None
    };
    let pointer = cursor.and_then(|p| at(p.x, p.y));
    let candidate = pointer.map(|m| (m.position().x, m.position().y));
    let settled = cursor.is_some_and(|p| cursor_has_settled(window, p, candidate, previous));
    let target = if busy || (follow && !settled) {
        current.unwrap_or(fallback)
    } else {
        pointer.unwrap_or(fallback)
    };
    // Reconcile missed transitions while expanded or handling a notification.
    // Sample on the window thread before placement, independently of cursor:over.
    let cursor_outside = busy && current.is_some() && {
        let regions = *window.state::<Arc<Shared>>().hit_rect.lock().unwrap();
        geometry.cursor_outside(regions, desktop_cursor())
    };
    place_on_monitor(window, geometry, target, align).map_err(|e| e.to_string())?;
    Ok(DesktopStatus {
        fullscreen: foreground_covers(Screen::from_monitor(target)),
        candidate,
        cursor_outside,
    })
}

#[cfg(windows)]
fn cursor_has_settled(
    window: &WebviewWindow,
    cursor: PhysicalPosition<i32>,
    candidate: Option<(i32, i32)>,
    _previous: Option<(i32, i32)>,
) -> bool {
    candidate.is_some()
        && monitor_at_cursor(cursor).is_some_and(|id| {
            window
                .state::<Arc<Shared>>()
                .cursor_monitor
                .lock()
                .unwrap()
                .settled(id, Instant::now())
        })
}

#[cfg(not(windows))]
fn cursor_has_settled(
    _window: &WebviewWindow,
    _cursor: PhysicalPosition<i32>,
    candidate: Option<(i32, i32)>,
    previous: Option<(i32, i32)>,
) -> bool {
    candidate.is_some() && candidate == previous
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outside_sample_requires_a_known_exit_from_both_panel_and_banner() {
        let window = WindowGeometry {
            position: PhysicalPosition::new(-1500, 9),
            width: 1140,
            scale: 1.5,
        };
        let regions = Some(HitRegions {
            island: HitRect {
                x: 100.,
                y: 0.,
                w: 500.,
                h: 200.,
            },
            banner: Some(HitRect {
                x: 150.,
                y: 215.,
                w: 400.,
                h: 70.,
            }),
            satellite: None,
        });
        let at = |x, y| Some(PhysicalPosition::new(x, y));
        assert!(!window.cursor_outside(regions, at(-930, 30)));
        assert!(!window.cursor_outside(regions, at(-930, 350)));
        assert!(window.cursor_outside(regions, at(-930, 500)));
        assert!(window.cursor_outside(regions, at(930, 30)));
        assert!(!window.cursor_outside(None, at(930, 30)));
        assert!(!window.cursor_outside(regions, None));
    }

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

    const MAIN: Screen = Screen { x: 0, y: 0, ..LEFT };

    #[test]
    fn cross_dpi_first_position_centers_when_scaling_up() {
        assert_eq!(
            MAIN.target_position(760, 1.0, 1.5, "center"),
            PhysicalPosition::new(390, 9)
        );
    }

    #[test]
    fn cross_dpi_first_position_centers_when_scaling_down() {
        assert_eq!(
            MAIN.target_position(1140, 1.5, 1.0, "center"),
            PhysicalPosition::new(580, 6)
        );
    }

    #[test]
    fn cross_dpi_first_position_centers_on_negative_screen() {
        assert_eq!(
            LEFT.target_position(950, 1.25, 1.75, "center"),
            PhysicalPosition::new(-1625, -89)
        );
    }

    #[cfg(windows)]
    #[test]
    fn follow_requires_continuous_dwell_on_the_same_monitor() {
        let mut dwell = MonitorDwell::default();
        let start = Instant::now();
        let almost_settled = FOLLOW_DWELL - Duration::from_millis(1);
        dwell.observe(Some(1), start);
        assert!(!dwell.settled(1, start + almost_settled));
        assert!(!dwell.settled(2, start + FOLLOW_DWELL));

        dwell.observe(Some(2), start + almost_settled);
        let returned = start + FOLLOW_DWELL;
        dwell.observe(Some(1), returned);
        assert!(!dwell.settled(1, returned + almost_settled));
        dwell.observe(Some(1), returned + FOLLOW_DWELL);
        assert!(dwell.settled(1, returned + FOLLOW_DWELL));

        dwell.observe(None, returned + FOLLOW_DWELL);
        assert!(!dwell.settled(1, returned + FOLLOW_DWELL));
    }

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
