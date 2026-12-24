//! How the app fits into Windows: starting at sign-in, running once, opening links and choosing files.
use std::{io, path::{Path, PathBuf}};
use windows::{core::*, Win32::{Foundation::*, System::{Com::*, Diagnostics::ToolHelp::*, Registry::*, Threading::*}, UI::{Shell::{Common::COMDLG_FILTERSPEC, *}, WindowsAndMessaging::*}}};

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
/// The same name the earlier versions used, so there is never more than one entry.
const RUN_NAME: PCWSTR = w!("GameTextReader");

fn startup_command(program: &Path) -> String {
    format!("\"{}\" --startup", program.display())
}
fn entry(name: PCWSTR) -> Option<String> {
    let mut buffer = [0u16; 2048];
    let mut size = size_of_val(&buffer) as u32;
    let status = unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, name, RRF_RT_REG_SZ, None, Some(buffer.as_mut_ptr().cast()), Some(&mut size)) };
    status.is_ok().then(|| String::from_utf16_lossy(&buffer[..(size as usize / 2).saturating_sub(1)]))
}
pub fn set_startup(enabled: bool) -> io::Result<()> {
    let program = std::env::current_exe()?;
    set_entry(RUN_NAME, enabled.then(|| startup_command(&program)).as_deref())
}
fn set_entry(name: PCWSTR, command: Option<&str>) -> io::Result<()> {
    let status = if let Some(command) = command {
        let command: Vec<u16> = command.encode_utf16().chain([0]).collect();
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, RUN, name, REG_SZ.0, Some(command.as_ptr().cast()), command.len() as u32 * 2) }
    } else {
        match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, name) } {
            ERROR_FILE_NOT_FOUND => ERROR_SUCCESS,
            other => other,
        }
    };
    if status.is_ok() { Ok(()) } else { Err(io::Error::from_raw_os_error(status.0 as i32)) }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Startup {
    Off,
    On,
    /// Windows starts another copy of the app.
    Other(String),
    /// Windows would start a copy that no longer exists.
    Broken,
}
pub fn startup_state() -> Startup {
    let Some(entry) = entry(RUN_NAME) else { return Startup::Off };
    if std::env::current_exe().is_ok_and(|p| entry.eq_ignore_ascii_case(&startup_command(&p))) {
        return Startup::On;
    }
    let program = entry.trim_start_matches('"').split('"').next().unwrap_or("");
    if Path::new(program).exists() { Startup::Other(program.into()) } else { Startup::Broken }
}

/// Held for as long as the app runs, so a second start can tell.
pub struct Single(#[allow(dead_code)] HANDLE);
impl Single {
    /// `None` when the app is already running.
    pub fn claim() -> Option<Single> {
        unsafe {
            let handle = CreateMutexW(None, true, w!("Local\\GameTextReader.Single")).ok()?;
            (GetLastError() != ERROR_ALREADY_EXISTS).then_some(Single(handle))
        }
    }
}
/// Whether an earlier version is running. Both would use the same shortcuts and settings file.
pub fn older_version_runs() -> bool {
    let me = std::process::id();
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        let mut more = Process32FirstW(list, &mut entry).is_ok();
        while more && !found {
            let length = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
            found = entry.th32ProcessID != me && String::from_utf16_lossy(&entry.szExeFile[..length]).eq_ignore_ascii_case("GameTextReader.exe");
            more = Process32NextW(list, &mut entry).is_ok();
        }
        let _ = CloseHandle(list);
        found
    }
}

/// Opens a web address, an e-mail address or a folder the way the owner is used to.
pub fn open(what: &str) -> bool {
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(what), None, None, SW_SHOWNORMAL).0 as usize > 32 }
}
/// Lets the owner choose a settings file.
pub fn choose_settings(owner: HWND) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let kinds = [COMDLG_FILTERSPEC { pszName: w!("Game Text Reader settings"), pszSpec: w!("*.json") }];
        let _ = dialog.SetFileTypes(&kinds);
        let _ = dialog.SetTitle(w!("Choose the config.json of an older app folder, or a backup"));
        dialog.SetOptions(dialog.GetOptions().ok()? | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM).ok()?;
        dialog.Show(Some(owner)).ok()?;
        let name = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0.cast()));
        path
    }
}
/// The one file that was dropped on the window, if it was exactly one.
pub fn dropped_file(drop: HDROP) -> Option<PathBuf> {
    unsafe {
        let count = DragQueryFileW(drop, u32::MAX, None);
        let mut buffer = vec![0u16; DragQueryFileW(drop, 0, None) as usize + 1];
        DragQueryFileW(drop, 0, Some(&mut buffer));
        DragFinish(drop);
        buffer.pop();
        (count == 1).then(|| String::from_utf16_lossy(&buffer).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_startup_entry_can_be_written_read_and_removed() {
        // Another name than the real one, so the owner's entry stays as it is.
        let name = w!("GameTextReader.Test");
        set_entry(name, Some("\"C:\\With space\\é.exe\" --startup")).unwrap();
        assert_eq!(entry(name).as_deref(), Some("\"C:\\With space\\é.exe\" --startup"));
        set_entry(name, None).unwrap();
        assert_eq!(entry(name), None);
        set_entry(name, None).unwrap(); // nothing to remove is fine
    }
    #[test]
    fn the_startup_entry_survives_spaces_in_the_path() {
        assert_eq!(super::startup_command(std::path::Path::new(r"D:\Program Files\Game Text Reader\GameTextReader.exe")), r#""D:\Program Files\Game Text Reader\GameTextReader.exe" --startup"#);
    }
}
