//! Message-only window owned and pumped by the clipboard worker.
use windows::{
    core::w,
    Win32::{
        Foundation::{HWND, WAIT_FAILED, WAIT_TIMEOUT},
        System::DataExchange::{AddClipboardFormatListener, RemoveClipboardFormatListener},
        UI::WindowsAndMessaging::*,
    },
};

pub(super) struct Listener(HWND);

impl Listener {
    pub(super) fn new() -> Option<Self> {
        unsafe {
            let hwnd = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!(""),
                Default::default(),
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                None,
                None,
                None,
            )
            .ok()?;
            let window = Self(hwnd);
            AddClipboardFormatListener(hwnd).ok()?;
            Some(window)
        }
    }

    pub(super) fn wait(&self, timeout: u32) -> Option<bool> {
        unsafe {
            match MsgWaitForMultipleObjectsEx(None, timeout, QS_ALLINPUT, MWMO_INPUTAVAILABLE) {
                WAIT_FAILED => return None,
                WAIT_TIMEOUT => return Some(false),
                _ => {}
            }
            let mut msg = MSG::default();
            let mut changed = false;
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_CLIPBOARDUPDATE {
                    changed = true;
                } else if msg.message == WM_QUIT {
                    return None;
                } else {
                    DispatchMessageW(&msg);
                }
            }
            Some(changed)
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        unsafe {
            let _ = RemoveClipboardFormatListener(self.0);
            let _ = DestroyWindow(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn receives_update_without_touching_system_clipboard() {
        let listener = Listener::new().expect("register message-only window");
        unsafe { PostMessageW(listener.0, WM_CLIPBOARDUPDATE, None, None).unwrap() };
        assert!(listener.wait(500).unwrap());
    }
}
