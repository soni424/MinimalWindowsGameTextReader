//! The clipboard, tried in a window station of its own, so the owner's clipboard stays as it is.
use gtr::{clipboard, ui::{edit::Editor, text::Font}};
use windows::Win32::System::StationsAndDesktops::*;

#[test]
fn text_survives_the_clipboard() {
    unsafe {
        // Windows gives every window station its own clipboard.
        let Ok(station) = CreateWindowStationW(None, 0, 0x37F, None) else { return println!("no window station of our own; skipped") };
        SetProcessWindowStation(station).unwrap();
        let desktop = CreateDesktopW(windows::core::w!("gtr-test"), None, None, Default::default(), 0x1FF, None).unwrap();
        SetThreadDesktop(desktop).unwrap();
    }
    assert_eq!(clipboard::read(), None, "a fresh clipboard is empty, so this is not the owner's");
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
