//! A small log for troubleshooting, off unless the owner turns it on. It records what happened, never what was read.
use std::{fs, io::Write, path::PathBuf, sync::Mutex};

const LIMIT: u64 = 1_000_000;
static FILE: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn keep(file: Option<PathBuf>) {
    *FILE.lock().unwrap_or_else(|e| e.into_inner()) = file;
}
pub fn note(text: &str) {
    let guard = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(path) = guard.as_ref() else { return };
    if fs::metadata(path).is_ok_and(|m| m.len() > LIMIT) {
        // One older part is enough to see what led to a problem.
        let _ = fs::rename(path, path.with_extension("old.log"));
    }
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}  {text}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_log_stays_small_and_can_be_off() {
        let folder = std::env::temp_dir().join(format!("gtr-log-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("debug.log");
        super::note("before it is on");
        assert!(!file.exists());
        super::keep(Some(file.clone()));
        std::fs::write(&file, vec![b'x'; super::LIMIT as usize + 1]).unwrap();
        super::note("Auto-Read started");
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.ends_with("  Auto-Read started\n") && text.len() < 100, "{text}");
        assert!(file.with_extension("old.log").exists());
        super::keep(None);
        super::note("after");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
