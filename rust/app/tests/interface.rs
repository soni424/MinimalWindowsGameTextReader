//! Works the interface like a person would and checks what follows from it.
mod stage;
use gtr::{app::*, ui::{key, Input, Role}, views::Caption};
use gtr_core::settings::{SpeechMode, Theme};
use stage::Stage;

#[test]
fn every_control_has_a_name_and_a_place_at_every_size() {
    let mut s = Stage::new("names");
    s.app.settings.profile_mut().game = Some("game.exe".into());
    s.app.settings.protected.push("Kaelith".into());
    s.app.settings.rules.push(Default::default());
    s.app.set_text("One. Two.", false);
    for (w, h, scale) in [(560.0, 440.0, 1.0), (560.0, 440.0, 2.0), (700.0, 500.0, 1.25), (820.0, 560.0, 1.5), (1200.0, 860.0, 1.0), (2560.0, 1400.0, 1.0)] {
        s.size(w, h, scale);
        for page in Page::ALL {
            s.app.page = page;
            s.draw();
            let window = s.window();
            let controls: Vec<_> = s.nodes.iter().filter(|n| n.focusable).collect();
            assert!(controls.len() > 10);
            for n in &controls {
                assert!(!n.name.trim().is_empty(), "{page:?}: a nameless {:?} at {:?}", n.role, n.area);
                assert!(n.area.x >= -0.5 && n.area.right() <= window.w + 0.5 && n.area.w >= 8.0, "{page:?} {w}x{h}: {} leaves the window: {:?}", n.name, n.area);
            }
            for (i, a) in controls.iter().enumerate() {
                for b in &controls[i + 1..] {
                    let shared = a.area.overlap(&b.area);
                    assert!(shared.w <= 1.0 || shared.h <= 1.0, "{page:?} {w}x{h}: {} and {} overlap", a.name, b.name);
                }
            }
        }
    }
}
#[test]
fn the_keyboard_reaches_every_control_and_always_shows_where_it_is() {
    let mut s = Stage::new("tab");
    s.app.set_text("One. Two.", false);
    for page in Page::ALL {
        s.app.page = page;
        s.memory.focus = None;
        s.draw();
        // The other choices of a group are reached with the arrow keys.
        let wanted: Vec<_> = s.nodes.iter().filter(|n| n.focusable && n.enabled && !(n.role == Role::Radio && n.on == Some(false))).map(|n| (n.id, n.name.clone())).collect();
        let mut seen = Vec::new();
        for _ in 0..wanted.len() + 5 {
            s.key(key::TAB);
            seen.push(s.memory.focus.unwrap());
        }
        for (id, name) in wanted {
            assert!(seen.contains(&id), "{page:?}: Tab never reaches {name}");
        }
        assert!(s.memory.keyboard);
    }
}
#[test]
fn a_rule_can_be_made_tested_changed_deleted_and_restored() {
    let mut s = Stage::new("rules");
    s.app.page = Page::Corrections;
    s.click("New rule");
    s.write("Kae1ith");
    s.key(key::TAB);
    s.key(key::TAB);
    s.write("Kaelith");
    s.key(key::ENTER);
    assert!(s.app.dialog.is_none());
    let rule = &s.app.settings.rules[0];
    assert_eq!((rule.original.as_str(), rule.replacement.as_str(), rule.enabled, rule.whole_word), ("Kae1ith", "Kaelith", true, true));
    s.click("New rule");
    s.write("kae1ith");
    assert!(s.shows("There is already a rule for this text."));
    s.key(key::ENTER);
    assert!(s.app.dialog.is_some(), "a rule that cannot work is not saved");
    s.key(key::ESCAPE);
    assert_eq!(s.app.settings.rules.len(), 1);
    s.click("Edit the rule for Kae1ith");
    s.write("Kaelith the Second");
    s.click("Save rule");
    assert_eq!(s.app.settings.rules[0].replacement, "Kaelith the Second");
    s.click("Delete the rule for Kae1ith");
    assert!(s.app.settings.rules.is_empty() && s.shows("was deleted"));
    s.click("Undo");
    assert_eq!(s.app.settings.rules.len(), 1);
}
#[test]
fn profiles_can_be_added_renamed_and_removed_but_names_stay_unique() {
    let mut s = Stage::new("profiles");
    s.app.settings.profile_mut().name = "First".into();
    let menu = |s: &mut Stage, item: &str| { s.click("Profile actions"); s.click(item) };
    menu(&mut s, "New profile…");
    s.write("first");
    s.key(key::ENTER);
    assert!(s.app.dialog.is_some(), "this name is taken");
    s.ctrl(b'A' as u16);
    s.write("Second");
    s.key(key::ENTER);
    assert_eq!((s.app.settings.profiles.len(), s.app.settings.profile().name.as_str()), (2, "Second"));
    assert_eq!(s.app.settings.profile().game, None, "only the owner links a profile to a game");
    menu(&mut s, "Rename…");
    s.write("Third");
    s.click("Rename");
    assert_eq!(s.app.settings.profile().name, "Third");
    menu(&mut s, "Delete");
    assert_eq!((s.app.settings.profiles.len(), s.app.settings.profile().name.as_str()), (1, "First"));
    s.click("Undo");
    assert_eq!((s.app.settings.profiles.len(), s.app.settings.profile().name.as_str()), (2, "Third"));
    s.click("Profile");
    s.click("First");
    assert_eq!(s.app.settings.profile().name, "First");
}
#[test]
fn a_profile_is_linked_to_a_game_and_waits_for_it() {
    let mut s = Stage::new("link");
    s.app.settings.profile_mut().area = Some(gtr_core::geometry::Area { rect: gtr_core::geometry::Rect::new(10, 10, 400, 120), anchor: None });
    s.app.game = Some("HollowGate.exe".into());
    s.click("Profile actions");
    s.click("Link to HollowGate.exe");
    assert_eq!(s.app.settings.profile().game.as_deref(), Some("HollowGate.exe"));
    s.click("Auto-Read");
    assert!(s.app.auto.is_some());
    s.draw();
    assert!(s.shows("Waiting for HollowGate.exe"));
    s.app.on_eyes(gtr::eyes::Report::Found(s.app.auto.as_ref().unwrap().session, "HollowGate.exe".into()));
    s.app.on_eyes(gtr::eyes::Report::State(s.app.auto.as_ref().unwrap().session, gtr::eyes::Watching::Active));
    s.draw();
    assert!(s.shows("Watching HollowGate.exe"));
    s.click("Profile actions");
    s.click("Unlink from HollowGate.exe");
    assert_eq!(s.app.settings.profile().game, None);
    s.draw();
    assert!(s.shows("Switch to your game to begin"), "Auto-Read looks for the game anew");
}
#[test]
fn choices_sliders_and_switches_change_the_settings() {
    let mut s = Stage::new("choices");
    s.app.page = Page::Voice;
    s.click("New captures: Queue");
    assert_eq!(s.app.settings.speech_mode, SpeechMode::Queue);
    s.click("New captures: Overlap");
    s.click("Most voices at once: 4");
    assert_eq!((s.app.settings.speech_mode, s.app.settings.max_overlap), (SpeechMode::Overlap, 4));
    let area = s.node("Volume").area;
    s.click_at(area.x + area.w / 2.0, area.y + area.h / 2.0);
    assert_eq!(s.app.settings.volume, 50.0);
    s.key(key::RIGHT);
    s.key(key::PAGE_DOWN);
    assert_eq!(s.app.settings.volume, 46.0);
    s.app.page = Page::Settings;
    s.click("Appearance: Light");
    assert_eq!(s.app.settings.theme, Theme::Light);
    assert!(s.app.effects.contains(&Effect::ApplyTheme));
    let on = s.app.settings.close_to_tray;
    s.click("Keep running when I close the window");
    assert_eq!(s.app.settings.close_to_tray, !on);
}
#[test]
fn a_shortcut_is_recorded_checked_and_explained() {
    let mut s = Stage::new("keys");
    s.app.page = Page::Voice;
    s.click("Shortcut for Stop reading");
    assert_eq!(s.app.recording, Some(5));
    let (alt, shift) = (gtr_core::hotkey::ALT, gtr_core::hotkey::SHIFT);
    s.app.record(0, b'K' as u32);
    s.draw();
    assert!(s.shows("Hold Ctrl, Alt, Shift or Win"));
    s.app.record(shift, b'K' as u32);
    s.draw();
    assert!(s.shows("With Shift alone"));
    s.app.record(alt, b'Z' as u32);
    s.draw();
    assert!(s.shows("Alt+Z is already used for “Read the box”."));
    s.app.record(alt, b'K' as u32);
    assert_eq!((s.app.recording, s.app.settings.hotkeys[5].as_str()), (None, "Alt+K"));
    // Another program owns the new keys: the old ones stay.
    s.app.set_hotkey(0, "Alt+J".into());
    assert!(s.app.keep_old_hotkey(0, "Alt+J is already used by another program."));
    assert_eq!((s.app.settings.hotkeys[0].as_str(), s.app.hotkey_problems[0].as_str()), ("Alt+Z", "Alt+J is already used by another program. Alt+Z was kept."));
    assert!(!s.app.keep_old_hotkey(0, "again"), "keys that were already in use before are only reported");
    s.draw();
    s.click("Remove the shortcut for Stop reading");
    assert_eq!(s.app.settings.hotkeys[5], "");
}
#[test]
fn text_is_typed_cleared_and_brought_back() {
    let mut s = Stage::new("text");
    let area = s.window();
    s.draw();
    s.click_at(area.w * 0.7, area.h * 0.4);
    s.write("Hello there");
    s.key(key::ENTER);
    s.write("General");
    assert_eq!(s.app.editor.text(), "Hello there\nGeneral");
    s.click("Clear the text");
    assert!(s.app.text_is_empty() && s.shows("Text cleared."));
    s.click("Undo");
    assert_eq!(s.app.editor.text(), "Hello there\nGeneral");
    s.click("View: Preview");
    assert_eq!(s.app.tab, Tab::Preview);
    s.app.clear();
    assert_eq!(s.app.tab, Tab::Edit);
}
#[test]
fn text_in_the_preview_can_be_selected_read_and_copied() {
    let mut s = Stage::new("select");
    s.app.set_text("# The gate\n\nIt opens **once** a year, at $x^2$ o'clock.\n\n- first\n- second", true);
    s.size(1100.0, 700.0, 1.0);
    s.draw();
    let area = s.node("Preview").area;
    s.mouse = Some((area.x + 1.0, area.y + 4.0));
    s.draw();
    s.send(Input { down: true, pressed: true, clicks: 1, ..Input::default() });
    assert!(!s.app.preview.has_selection());
    s.mouse = Some((area.x + 700.0, area.bottom() - 8.0));
    s.send(Input { down: true, ..Input::default() });
    s.send(Input { released: true, ..Input::default() });
    assert_eq!(s.app.preview.selected_text(), "The gate\nIt opens once a year, at $x^2$ o'clock.\nfirst\nsecond");
    // A plain click removes the selection.
    s.click_at(area.x + 300.0, area.bottom() - 20.0);
    assert!(!s.app.preview.has_selection());
    s.ctrl(b'A' as u16);
    assert!(s.app.preview.selected_text().starts_with("The gate\nIt opens"));
    // The menu reads from the word under the mouse.
    s.mouse = Some((area.x + 40.0, area.y + 62.0));
    s.send(Input { right_pressed: true, ..Input::default() });
    assert!(s.memory.popup_open());
    s.click("Read from here");
    let reading = s.app.reading.as_ref().expect("reading began");
    assert_eq!(reading.document.words[reading.word.unwrap()].source.start, 15, "“opens”");
}
#[test]
fn the_menu_of_the_text_turns_a_word_into_a_rule() {
    let mut s = Stage::new("menu");
    s.app.set_text("Kae1ith waits. Kae1ith sleeps.", false);
    s.draw();
    let area = s.node("Text").area;
    s.mouse = Some((area.x + 20.0, area.y + 10.0));
    s.send(Input { right_pressed: true, ..Input::default() });
    s.click("Replace this word…");
    s.write("Kaelith");
    s.key(key::ENTER);
    assert_eq!(s.app.editor.text(), "Kaelith waits. Kae1ith sleeps.", "only this one changes now");
    assert_eq!(s.app.settings.rules[0].original, "Kae1ith");
    s.mouse = Some((area.x + 20.0, area.y + 10.0));
    s.send(Input { right_pressed: true, ..Input::default() });
    s.click("Never change this word");
    assert_eq!(s.app.settings.protected, ["Kaelith"]);
}
#[test]
fn links_open_outside_and_pictures_wait_for_consent() {
    let mut s = Stage::new("links");
    s.app.set_text("[The guide](https://example.com/guide)\n\n![A map](https://example.com/map.png)\n\n[bad](javascript:alert(1))", true);
    s.draw();
    let area = s.node("Preview").area;
    s.click_at(area.x + 20.0, area.y + 10.0);
    assert_eq!(s.app.effects, [Effect::OpenAddress("https://example.com/guide".into())]);
    s.app.effects.clear();
    // Nothing is loaded before the owner agrees, not even by looking.
    assert!(s.app.has_unloaded_pictures());
    s.click("Load pictures");
    s.click("Cancel");
    assert!(s.app.effects.is_empty() && s.app.has_unloaded_pictures());
    s.click("Load pictures");
    s.click("Load");
    assert_eq!(s.app.effects, [Effect::LoadPictures]);
    assert_eq!(s.app.pictures_to_load(), ["https://example.com/map.png"]);
    s.app.picture_loaded("https://example.com/map.png", Some((vec![0xFF0000; 4], 2, 2)));
    s.draw();
    assert!(!s.app.has_unloaded_pictures());
}
#[test]
fn the_keys_of_the_reader_work() {
    let mut s = Stage::new("reader-keys");
    s.app.set_text("One two. Three four. Five six.", false);
    s.draw();
    s.ctrl(key::ENTER);
    assert_eq!(s.app.activity(), Activity::Preparing);
    let word = |s: &Stage| s.app.reading.as_ref().and_then(|r| r.word);
    s.app.reading.as_mut().unwrap().word = Some(0);
    let alt = |s: &mut Stage, code| s.send(Input { keys: vec![code], alt: true, ..Input::default() });
    alt(&mut s, key::RIGHT);
    assert_eq!(word(&s), Some(2));
    alt(&mut s, key::RIGHT);
    alt(&mut s, key::RIGHT);
    assert_eq!(word(&s), Some(4), "the last sentence is the end");
    alt(&mut s, key::LEFT);
    assert_eq!(word(&s), Some(2));
    s.ctrl(key::ENTER);
    assert_eq!(s.app.activity(), Activity::Paused);
    s.key(key::F5);
    assert_eq!(s.app.activity(), Activity::Preparing);
    s.key(key::ESCAPE);
    assert_eq!((s.app.activity(), s.app.reading.is_none()), (Activity::Idle, true));

    let size = |s: &Stage| s.app.settings.text_size;
    s.ctrl(0xBB);
    s.ctrl(0x6B);
    assert_eq!(size(&s), 18.0);
    s.ctrl(0xBD);
    assert_eq!(size(&s), 17.0);
    let area = s.node("Text").area;
    s.mouse = Some((area.x + 50.0, area.y + 50.0));
    s.send(Input { wheel: -3.0, ctrl: true, ..Input::default() });
    assert_eq!(size(&s), 18.0);
    s.ctrl(0x30);
    assert_eq!(size(&s), 16.0);
    for (code, page) in [(0x32, Page::Corrections), (0x33, Page::Voice), (0x34, Page::Settings), (0x31, Page::Reader)] {
        s.ctrl(code);
        assert_eq!(s.app.page, page);
    }
}
#[test]
fn double_clicking_a_word_reads_from_there() {
    let mut s = Stage::new("double");
    s.app.set_text("One two three four five six", false);
    s.draw();
    let area = s.node("Text").area;
    s.mouse = Some((area.x + 120.0, area.y + 12.0));
    s.draw();
    s.send(Input { down: true, pressed: true, clicks: 2, ..Input::default() });
    let reading = s.app.reading.as_ref().expect("reading began");
    let word = &reading.document.words[reading.word.unwrap()];
    assert!(word.source.start > 4 && word.source.end < 27, "{word:?}");
}
#[test]
fn hidden_parts_of_a_long_page_do_not_react() {
    let mut s = Stage::new("hidden");
    s.size(560.0, 440.0, 1.0);
    s.app.page = Page::Voice;
    s.mouse = Some((280.0, 300.0));
    s.draw();
    for _ in 0..4 {
        s.send(Input { wheel: 3.0, ..Input::default() });
    }
    // The page was scrolled, so its first controls now lie behind the title bar.
    let volume = s.node("Volume").area;
    assert!(volume.y < 60.0, "{volume:?}");
    let before = s.app.settings.volume;
    for x in [60.0, 150.0, 300.0] {
        s.click_at(x, volume.y.clamp(2.0, 40.0));
    }
    assert_eq!(s.app.settings.volume, before);
}
#[test]
fn the_window_buttons_answer() {
    let mut s = Stage::new("caption");
    s.click("Minimize");
    assert_eq!(s.caption, Some(Caption::Minimize));
    s.click("Close");
    assert_eq!(s.caption, Some(Caption::Close));
}
#[test]
fn idle_mouse_movement_needs_no_drawing() {
    let mut s = Stage::new("idle");
    s.mouse = Some((640.0, 300.0));
    s.draw();
    assert!(!s.memory.cares_about(650.0, 310.0), "still the same text field");
    let play = s.node("View: Preview").area;
    assert!(s.memory.cares_about(play.x + 5.0, play.y + 5.0));
}
#[test]
fn the_window_buttons_work_above_a_dialog_and_nothing_else_does() {
    let mut s = Stage::new("modal");
    s.app.page = Page::Corrections;
    s.click("New rule");
    assert!(s.find("Search").is_none() && s.find("Settings").is_none(), "screen readers only see the dialog");
    s.click_at(s.window().w * 0.9, s.window().h * 0.9);
    assert!(s.app.dialog.is_some());
    s.click("Minimize");
    assert_eq!(s.caption, Some(Caption::Minimize));
}
#[test]
fn a_screen_reader_can_leave_an_open_menu_and_set_values() {
    let mut s = Stage::new("reader");
    s.app.page = Page::Voice;
    s.click("Voice");
    assert!(s.memory.popup_open());
    let settings = s.node("Settings").id;
    s.send(Input { invoke: Some(settings), ..Input::default() });
    assert_eq!((s.app.page, s.memory.popup_open()), (Page::Settings, false));
    let size = s.node("Text size").id;
    s.send(Input { set: Some((size, gtr::ui::Value::Number(24.0))), ..Input::default() });
    s.send(Input { set: Some((size, gtr::ui::Value::Step(-1.0))), ..Input::default() });
    assert_eq!(s.app.settings.text_size, 23.0);
}
