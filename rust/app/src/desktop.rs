//! Screens, windows and system preferences.
use gtr_core::geometry::{Monitor, Rect};
use std::path::Path;
use windows::{core::*, Win32::{Foundation::*, Graphics::Gdi::*, System::{Registry::*, Threading::*}, UI::{HiDpi::*, WindowsAndMessaging::*}}};

pub fn rect(r: &RECT) -> Rect {
    Rect::new(r.left, r.top, r.right, r.bottom)
}
/// All connected screens, the primary one first.
pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn add(handle: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        let mut info = MONITORINFOEXW { monitorInfo: MONITORINFO { cbSize: size_of::<MONITORINFOEXW>() as u32, ..Default::default() }, ..Default::default() };
        if GetMonitorInfoW(handle, &mut info.monitorInfo).as_bool() {
            let (mut x, mut y) = (96, 96);
            let _ = GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            let name = info.szDevice.iter().position(|c| *c == 0).unwrap_or(info.szDevice.len());
            let list = &mut *(list.0 as *mut Vec<Monitor>);
            list.push(Monitor { device: String::from_utf16_lossy(&info.szDevice[..name]), bounds: rect(&info.monitorInfo.rcMonitor), work: rect(&info.monitorInfo.rcWork), dpi: x, primary: info.monitorInfo.dwFlags & 1 != 0 });
        }
        true.into()
    }
    let mut list: Vec<Monitor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut list as *mut _ as isize));
    }
    list.sort_by_key(|m| !m.primary);
    list
}

/// A top-level window of another program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub window: isize,
    pub process: u32,
}
impl Target {
    /// The window in front, unless it is ours, hidden or minimised.
    pub fn foreground() -> Option<Target> {
        unsafe {
            let window = GetForegroundWindow();
            if window.is_invalid() || !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
                return None;
            }
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&mut process));
            (process != 0 && process != GetCurrentProcessId()).then_some(Target { window: window.0 as isize, process })
        }
    }
    fn handle(&self) -> HWND {
        HWND(self.window as *mut _)
    }
    pub fn exists(&self) -> bool {
        unsafe { IsWindow(Some(self.handle())).as_bool() }
    }
    pub fn bounds(&self) -> Option<Rect> {
        let mut r = RECT::default();
        unsafe { GetWindowRect(self.handle(), &mut r) }.ok().map(|()| rect(&r))
    }
    /// File name of the program, such as `game.exe`.
    pub fn program(&self) -> Option<String> {
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, self.process).ok()?;
            let mut buffer = [0u16; 1024];
            let mut length = buffer.len() as u32;
            let result = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length);
            let _ = CloseHandle(process);
            result.ok()?;
            Path::new(&String::from_utf16_lossy(&buffer[..length as usize])).file_name().map(|n| n.to_string_lossy().into_owned())
        }
    }
}

pub fn prefers_dark() -> bool {
    let (mut value, mut size) = (1u32, 4u32);
    let status = unsafe { RegGetValueW(HKEY_CURRENT_USER, w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, Some(&mut value as *mut _ as *mut _), Some(&mut size)) };
    status.is_ok() && value == 0
}
