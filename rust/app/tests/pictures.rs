//! Draws every view for a look with human eyes. Run with `GTR_PICTURES=<folder>`; without it this only checks that
//! nothing fails.
mod stage;
use gtr::{app::*, eyes::{Capture, Report, Watching}, speech::Event};
use gtr_core::{corrector::{correct, Options, Rule, Strength}, geometry::{Area, Rect}, pixels::Frame};
use stage::Stage;

const LINE: &str = "Kaelith... you came back. I didnt think anyone would return to this p1ace after the gates fel1.\nThe old machine still hums beneath the tower, and the c1ock keeps counting down to something none of us understand.";

fn filled(name: &str) -> Stage {
    let mut s = Stage::new(name);
    let p = s.app.settings.profile_mut();
    p.name = "Honkai: Star Rail".into();
    p.game = Some("StarRail.exe".into());
    p.area = Some(Area { rect: Rect::new(300, 760, 1620, 980), anchor: None });
    p.rules.push(Rule { original: "Herta".into(), replacement: "Hertta".into(), ..Default::default() });
    s.app.settings.hotkeys = ["Alt+Z", "Alt+X", "", "Alt+Q", "", ""].map(String::from);
    for (from, to) in [("AAA", "BAA"), ("Kae1ith", "Kaelith"), ("teh", "the"), ("[Skip]", ""), ("BAA", "sheep"), ("Trailblazer", "Trailblazer Stelle")] {
        s.app.settings.rules.push(Rule { original: from.into(), replacement: to.into(), enabled: from != "teh", ..Default::default() });
    }
    s.app.settings.protected = ["Kaelith", "Xianzhou", "Stellaron", "Penacony"].map(String::from).into();
    capture(&mut s, LINE);
    s
}
fn capture(s: &mut Stage, raw: &str) {
    let correction = correct(raw, &Options { enabled: true, strength: Strength::Balanced, rules: &[], protected: &["Kaelith".to_string()] });
    s.app.snippet_chosen(Frame::default());
    let id = (1..).find(|id| { s.app.on_eyes(Report::Read(*id, Ok(Capture { correction: correction.clone(), variant: "gray", passes: 1, capture_ms: 5.8, ocr_ms: 6.4, blank: false }))); s.app.capture.is_some() });
    assert!(id.is_some_and(|i| i < 50));
}
fn read_until(s: &mut Stage, word: usize) {
    let id = s.app.reading.as_ref().unwrap().id;
    s.app.on_speech(Event::Started(id));
    s.app.on_speech(Event::Word { id, jump: 0, word });
}

#[test]
fn every_view_can_be_drawn() {
    let mut s = filled("pictures");
    read_until(&mut s, 7);
    for dark in [true, false] {
        s.dark = dark;
        let theme = if dark { "dark" } else { "light" };
        s.size(1100.0, 700.0, 1.25);
        for (page, name) in Page::ALL.into_iter().zip(["reader", "corrections", "voice", "settings"]) {
            s.app.page = page;
            s.draw();
            s.picture(&format!("{name}-{theme}"));
        }
        s.app.page = Page::Reader;
        s.compact = true;
        s.draw();
        s.picture(&format!("compact-{theme}"));
        s.compact = false;
    }
    s.dark = true;
    for (w, h, scale) in [(560.0, 440.0, 1.0), (760.0, 520.0, 1.5), (820.0, 560.0, 1.0), (1536.0, 816.0, 1.25)] {
        s.size(w, h, scale);
        for (page, name) in Page::ALL.into_iter().zip(["reader", "corrections", "voice", "settings"]) {
            s.app.page = page;
            s.draw();
            s.picture(&format!("size-{w}x{h}-{name}"));
        }
    }
}
#[test]
fn dialogs_menus_and_states_can_be_drawn() {
    let mut s = filled("states");
    s.size(1100.0, 700.0, 1.0);
    s.click("Profile actions");
    s.picture("menu-profile");
    s.key(gtr::ui::key::ESCAPE);
    s.click("Profile actions");
    s.click("New profile…");
    s.picture("dialog-profile");
    s.click("Cancel");
    s.app.page = Page::Corrections;
    s.click("New rule");
    s.picture("dialog-rule");
    s.click("Cancel");
    s.click("Delete the rule for AAA");
    s.picture("toast");
    s.app.page = Page::Voice;
    s.click("Voice");
    s.picture("menu-voice");
    s.key(gtr::ui::key::ESCAPE);
    s.click("Shortcut for Read again");
    s.app.hotkey_problems[1] = "Alt+X is already used by another program.".into();
    s.picture("shortcuts-states");
    s.app.recording = None;
    s.app.page = Page::Reader;
    s.app.clear();
    s.app.toast = None;
    s.picture("reader-empty");
    s.app.settings.profile_mut().area = None;
    s.app.settings.profile_mut().game = None;
    s.picture("reader-first-start");
    s.app.auto = Some(AutoRead { session: 1, state: Watching::Active });
    s.app.message = ("The screen could not be read: access denied".into(), Mood::Problem);
    s.picture("reader-auto-problem");
    s.compact = true;
    s.picture("compact-watching");
}
#[test]
fn a_long_formatted_text_can_be_drawn() {
    let mut s = Stage::new("long");
    let source = include_str!("../../core/tests/fixtures/science-sample.md");
    s.app.set_text(source, true);
    s.size(1100.0, 700.0, 1.25);
    s.draw();
    s.app.read_from(40);
    read_until(&mut s, 0);
    let id = s.app.reading.as_ref().unwrap().id;
    s.app.on_speech(Event::Word { id, jump: 1, word: 40 });
    s.draw();
    s.picture("reader-preview");
    s.app.show_tab(Tab::Edit);
    s.picture("reader-source");
}
