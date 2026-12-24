//! Plain text on the clipboard.
use windows::Win32::{Foundation::*, System::{DataExchange::*, Memory::*, Ole::CF_UNICODETEXT}};

/// Another program may hold the clipboard for a moment.
fn open() -> bool {
    (0..8).any(|n| {
        if n > 0 {
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
        unsafe { OpenClipboard(None).is_ok() }
    })
}
pub fn write(text: &str) -> bool {
    let units: Vec<u16> = text.replace('\n', "\r\n").encode_utf16().chain([0]).collect();
    if !open() {
        return false;
    }
    unsafe {
        let stored = EmptyClipboard().and_then(|()| GlobalAlloc(GMEM_MOVEABLE, units.len() * 2)).and_then(|memory| {
            let target = GlobalLock(memory) as *mut u16;
            std::ptr::copy_nonoverlapping(units.as_ptr(), target, units.len());
            let _ = GlobalUnlock(memory);
            SetClipboardData(CF_UNICODETEXT.0.into(), Some(HANDLE(memory.0)))
        });
        let _ = CloseClipboard();
        stored.is_ok()
    }
}
pub fn read() -> Option<String> {
    if !open() {
        return None;
    }
    unsafe {
        let text = GetClipboardData(CF_UNICODETEXT.0.into()).ok().and_then(|handle| {
            let memory = HGLOBAL(handle.0);
            let start = GlobalLock(memory) as *const u16;
            if start.is_null() {
                return None;
            }
            let units = std::slice::from_raw_parts(start, GlobalSize(memory) / 2);
            let text = String::from_utf16_lossy(&units[..units.iter().position(|u| *u == 0).unwrap_or(units.len())]);
            let _ = GlobalUnlock(memory);
            Some(text)
        });
        let _ = CloseClipboard();
        text
    }
}
