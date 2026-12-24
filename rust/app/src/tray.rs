//! The icon beside the clock and its menu.
use crate::window::app_icon;
use windows::{core::*, Win32::{Foundation::*, UI::{Shell::*, WindowsAndMessaging::*}}};

/// Sent to the window that owns the icon.
pub const TRAY_MESSAGE: u32 = WM_APP + 2;
/// The icon was chosen with the keyboard.
pub const KEY_SELECT: u32 = WM_USER + 1;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Choice {
    Show = 1,
    Box,
    Snippet,
    Again,
    Auto,
    Stop,
    Small,
    Quit,
}
const CHOICES: [Choice; 8] = [Choice::Show, Choice::Box, Choice::Snippet, Choice::Again, Choice::Auto, Choice::Stop, Choice::Small, Choice::Quit];

fn data(window: HWND, tip: &str) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: 1, uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP, uCallbackMessage: TRAY_MESSAGE, hIcon: app_icon(unsafe { GetSystemMetrics(SM_CXSMICON) }), ..Default::default() };
    copy(tip, &mut d.szTip);
    d
}
fn copy(text: &str, to: &mut [u16]) {
    let last = to.len() - 1;
    for (place, unit) in to[..last].iter_mut().zip(text.encode_utf16()) {
        *place = unit;
    }
}
/// Adds the icon. Fails while Windows is still starting its taskbar.
pub fn add(window: HWND, tip: &str) -> bool {
    let mut d = data(window, tip);
    unsafe {
        // After a crash of the taskbar the old icon may still be known.
        let _ = Shell_NotifyIconW(NIM_DELETE, &d);
        let added = Shell_NotifyIconW(NIM_ADD, &d).as_bool();
        d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &d);
        added
    }
}
pub fn set_tip(window: HWND, tip: &str) {
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data(window, tip)) };
}
pub fn remove(window: HWND) {
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &data(window, "")) };
}
/// A message beside the clock.
pub fn tell(window: HWND, title: &str, text: &str) {
    let mut d = data(window, "Game Text Reader");
    d.uFlags = NIF_INFO;
    d.dwInfoFlags = NIIF_USER | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
    copy(title, &mut d.szInfoTitle);
    copy(text, &mut d.szInfo);
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
}

pub struct State<'a> {
    /// The shortcuts in the order of the settings.
    pub keys: &'a [String],
    pub auto: bool,
    pub small: bool,
    pub can_stop: bool,
    pub has_text: bool,
}
/// Shows the menu and waits for a choice.
pub fn menu(window: HWND, state: &State) -> Option<Choice> {
    let key = |i: usize| state.keys.get(i).filter(|k| !k.is_empty()).map_or(String::new(), |k| format!("\t{k}"));
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        let add = |choice: Choice, label: String, enabled: bool, checked: bool| {
            let flags = MF_STRING | if enabled { MF_ENABLED } else { MF_GRAYED } | if checked { MF_CHECKED } else { MF_UNCHECKED };
            let _ = AppendMenuW(menu, flags, choice as usize, &HSTRING::from(label));
        };
        let line = || { let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None); };
        add(Choice::Show, "Open Game Text Reader".into(), true, false);
        line();
        add(Choice::Box, format!("Read the box{}", key(0)), true, false);
        add(Choice::Snippet, format!("Select a snippet{}", key(1)), true, false);
        add(Choice::Again, format!("Read again{}", key(2)), state.has_text, false);
        add(Choice::Stop, format!("Stop reading{}", key(5)), state.can_stop, false);
        line();
        add(Choice::Auto, format!("Auto-Read{}", key(3)), true, state.auto);
        add(Choice::Small, "Small player on top".into(), true, state.small);
        line();
        add(Choice::Quit, "Quit".into(), true, false);
        let _ = SetMenuDefaultItem(menu, Choice::Show as u32, 0);
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // Without this the menu would stay open when the owner clicks elsewhere.
        let _ = SetForegroundWindow(window);
        let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x, at.y, None, window, None);
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        CHOICES.into_iter().find(|c| *c as i32 == picked.0)
    }
}
