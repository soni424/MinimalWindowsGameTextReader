//! Draws every view for a look with human eyes. Run with `GTR_PICTURES=<folder>`; without it this only checks that
//! nothing fails.
mod stage;
use gtr::{app::*, eyes::{Capture, Report, Watching}, speech::Event};
use gtr_core::{corrector::{correct, Options, Rule, Strength}, geometry::{Area, Rect}, pixels::Frame};
use stage::Stage;

const LINE: &str = "Kaelith... you came back. I dont hove much time, and this p1ace fel1 long ago.\nThe old c1ock still hums beneath the tower. Look for the machine ports,  they were sent on Angel.";

fn filled(name: &str) -> Stage {
    let mut s = Stage::new(name);
    let p = s.app.settings.profile_mut();
    p.name = "Honkai: Star Rail".into();
    p.game = Some("StarRail.exe".into());
    p.area = Some(Area { rect: Rect::new(200, 500, 1300, 700), anchor: None });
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
    let color = gtr::ui::canvas::Color::new;
    s.size(1100.0, 700.0, 1.25);
    s.theme = Some(gtr::ui::Theme::contrast(color(0), color(0xFFFFFF), color(0x1AEBFF), color(0), color(0xFFFF00)));
    for (page, name) in Page::ALL.into_iter().zip(["reader", "corrections", "voice", "settings"]) {
        s.app.page = page;
        s.draw();
        s.picture(&format!("{name}-contrast"));
    }
    s.theme = None;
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
    s.app.auto = Some(AutoRead { session: 1, state: Watching::Active, program: "StarRail.exe".into() });
    s.app.message = ("The screen could not be read: access denied".into(), Mood::Problem);
    s.picture("reader-auto-problem");
    s.compact = true;
    s.picture("compact-watching");
}
#[test]
fn short_messages_fit_their_window() {
    use gtr::{ui::{canvas::Canvas, text::Fonts, *}, views::{notice, notice_size}};
    let fonts = Fonts::new().unwrap();
    for (n, (text, mood)) in [("Auto-Read is on.", Mood::Good), ("The picture was a single colour. If the game runs in exclusive fullscreen, switch it to borderless window.", Mood::Problem)].into_iter().enumerate() {
        let (w, h) = notice_size(&fonts, text);
        let (wide, high) = ((w * 1.25).ceil() as usize, (h * 1.25).ceil() as usize);
        let (mut pixels, mut memory) = (vec![0; wide * high], Memory::default());
        let mut ui = Ui::new(Canvas::new(&mut pixels, wide, high, 1.25), fonts.clone(), DARK, Input::default(), &mut memory, false);
        notice(&mut ui, text, mood);
        let shown = ui.finish().nodes;
        assert!(shown[0].area.bottom() <= h && shown[0].area.right() <= w + 1.0, "{:?} in {w} x {h}", shown[0].area);
        if let Ok(folder) = std::env::var("GTR_PICTURES") {
            gtr::image::save(&std::path::Path::new(&folder).join(format!("notice-{n}.png")), &pixels, wide, high).unwrap();
        }
    }
}
#[test]
fn the_box_overlay_and_notices_can_be_drawn() {
    // A made-up game scene: a sky, some hills and a dialogue box.
    let (w, h) = (1600usize, 900usize);
    let pixel = |x: usize, y: usize| if (240..1360).contains(&x) && (660..840).contains(&y) { [40, 30, 26, 255] } else if y > 520 + (x / 9 % 60) { [70, 120, 60, 255] } else { [(220 - y / 8) as u8, 150, 90, 255] };
    let mut scene = Frame { width: w, height: h, data: (0..w * h).flat_map(|i| pixel(i % w, i / w)).collect() };
    let mut pixels: Vec<u32> = scene.data.chunks_exact(4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], 0])).collect();
    let fonts = gtr::ui::text::Fonts::new().unwrap();
    let mut canvas = gtr::ui::canvas::Canvas::new(&mut pixels, w, h, 1.0);
    canvas.text(&fonts, "“The gate opens only once a year. Are you ready?”", gtr::ui::text::Font::ui(26), &gtr::ui::canvas::R::new(280.0, 690.0, 1040.0, 60.0), 0.0, gtr::ui::canvas::Color::new(0xF4F0E4));
    scene.data = pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
    for (name, area, adjustable) in [("overlay-box", Some(Rect::new(240, 660, 1360, 840)), true), ("overlay-snippet", None, false), ("overlay-top", Some(Rect::new(300, 10, 1300, 200)), true)] {
        let drawn = gtr::overlay::drawn(&scene, area, adjustable, 120);
        assert_eq!(drawn.len(), w * h);
        if let Some(a) = area {
            // Inside the box the picture is untouched, outside it is darker.
            let at = |x: i32, y: i32| y as usize * w + x as usize;
            assert_eq!(drawn[at(a.left + 30, a.top + 30)], pixels[at(a.left + 30, a.top + 30)]);
            assert_ne!(drawn[at(20, 450)], pixels[at(20, 450)]);
        }
        if let Ok(folder) = std::env::var("GTR_PICTURES") {
            gtr::image::save(&std::path::Path::new(&folder).join(format!("{name}.png")), &drawn, w, h).unwrap();
        }
    }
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
