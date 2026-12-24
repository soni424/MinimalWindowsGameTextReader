//! The clipboard, tried in a window station of its own, so the owner's clipboard stays as it is.
use gtr::{clipboard, ui::{edit::Editor, text::Font}};
use windows::Win32::System::StationsAndDesktops::*;

#[test]
fn text_survives_the_clipboard() {
    unsafe {
        // Windows gives every window station its own clipboard.
        let station = CreateWindowStationW(None, 0, 0x37F, None).expect("a window station");
        SetProcessWindowStation(station).unwrap();
        let mut name = [0u16; 64];
        let current = GetProcessWindowStation().unwrap();
        GetUserObjectInformationW(windows::Win32::Foundation::HANDLE(current.0), UOI_NAME, Some(name.as_mut_ptr().cast()), 128, None).unwrap();
        let name = String::from_utf16_lossy(&name);
        // The owner works in "WinSta0". Without a separate place this test must not go on.
        assert!(!name.trim_end_matches('\0').is_empty() && !name.starts_with("WinSta0"), "{name}");
        let desktop = CreateDesktopW(windows::core::w!("gtr-test"), None, None, Default::default(), 0x1FF, None).unwrap();
        SetThreadDesktop(desktop).unwrap();
    }
    for text in ["Hello", "two\nlines", "Caf\u{e9} \u{1F331} \u{6c34}", ""] {
        assert!(clipboard::write(text));
        assert_eq!(clipboard::read().map(|t| t.replace("\r\n", "\n")).as_deref(), Some(text));
    }
    let mut e = Editor::new(Font::ui(16));
    e.set_text("cut this out");
    e.select(4..9);
    assert!(e.cut());
    assert_eq!(e.text(), "cut out");
    e.select(7..7);
    assert!(e.paste() && e.text() == "cut outthis ");
    e.undo();
    e.undo();
    assert_eq!(e.text(), "cut this out");
}
