//! What the app decides when captures, voices and the owner act in every order.
mod stage;
use gtr::{app::*, eyes::{Capture, Report, Watching}, speech::{Event, Purpose}};
use gtr_core::{auto_read::Say, corrector::Correction, geometry::{Area, Rect}, settings::{AutoSpeed, Extraction, Profile, SpeechMode}};
use stage::Stage;
use std::time::Duration;

fn found(text: &str) -> Capture {
    Capture { correction: Correction { raw: text.into(), text: text.into(), ..Default::default() }, ..Default::default() }
}
fn say(text: &str, start: usize, new_line: bool) -> Say {
    Say { text: text.into(), start, end: text.len(), new_line }
}
fn with_box(name: &str) -> Stage {
    let mut s = Stage::new(name);
    s.app.settings.profile_mut().area = Some(Area { rect: Rect::new(10, 10, 400, 120), anchor: None });
    s
}
/// Starts a capture and returns its number.
fn read_box(app: &mut App) -> u64 {
    app.effects.clear();
    app.read_box();
    app.effects.iter().find_map(|e| if let Effect::ReadScreen(id, _) = e { Some(*id) } else { None }).expect("a capture begins")
}
fn text(s: &Stage) -> String {
    s.app.editor.text()
}

#[test]
fn only_the_newest_capture_counts() {
    let mut s = with_box("newest");
    let first = read_box(&mut s.app);
    let second = read_box(&mut s.app);
    s.app.on_eyes(Report::Read(first, Ok(found("The old line."))));
    assert!(s.app.text_is_empty(), "the first result came too late");
    s.app.on_eyes(Report::Read(second, Ok(found("The new line."))));
    assert_eq!((text(&s).as_str(), s.app.reading.as_ref().map(|r| r.purpose)), ("The new line.", Some(Purpose::Capture)));
}
#[test]
fn a_stopped_capture_never_speaks() {
    let mut s = with_box("stopped");
    let id = read_box(&mut s.app);
    s.app.stop();
    s.app.on_eyes(Report::Read(id, Ok(found("Too late."))));
    assert!(s.app.text_is_empty() && s.app.reading.is_none());
    assert_eq!(s.app.activity(), Activity::Idle);
}
#[test]
fn an_empty_or_failed_capture_keeps_the_text_and_explains_itself() {
    let mut s = with_box("empty");
    s.app.set_text("Keep me.", false);
    for (result, words) in [(Ok(found("  ")), "No readable text"), (Ok(Capture { blank: true, ..found("") }), "borderless"), (Err("The screen could not be read: denied".to_string()), "denied")] {
        let id = read_box(&mut s.app);
        assert_eq!(s.app.activity(), Activity::Capturing);
        s.app.on_eyes(Report::Read(id, result));
        assert!(s.app.message.0.contains(words) && s.app.message.1 == Mood::Problem, "{:?}", s.app.message);
        assert_eq!((text(&s).as_str(), s.app.activity()), ("Keep me.", Activity::Idle));
    }
}
#[test]
fn without_a_box_nothing_is_captured() {
    let mut s = Stage::new("no-box");
    s.app.read_box();
    s.app.toggle_auto();
    assert!(s.app.effects.is_empty() && s.app.auto.is_none());
    assert_eq!(s.app.message.1, Mood::Problem);
}
#[test]
fn auto_read_follows_the_dialogue_and_ends_with_its_profile() {
    let mut s = with_box("auto");
    s.app.settings.speech_mode = SpeechMode::Queue;
    s.app.settings.profiles.push(Profile::new("other".into(), "Other game".into()));
    s.app.toggle_auto();
    let session = s.app.auto.as_ref().unwrap().session;
    s.app.on_eyes(Report::Found(session, "game.exe".into()));
    s.app.on_eyes(Report::State(session, Watching::Active));
    assert_eq!(s.app.activity(), Activity::Watching);

    s.app.on_eyes(Report::Line(session, found("Who goes"), say("Who goes", 0, true)));
    let first = s.app.reading.as_ref().unwrap().id;
    // The same line grows: the reading goes on instead of starting again.
    s.app.on_eyes(Report::Line(session, found("Who goes there?"), say("Who goes there?", 9, false)));
    let reading = s.app.reading.as_ref().unwrap();
    assert_eq!((reading.id, reading.document.words.len(), text(&s).as_str()), (first, 3, "Who goes there?"));
    // A new line replaces it even though manual captures would queue.
    s.app.on_eyes(Report::Line(session, found("A friend."), say("A friend.", 0, true)));
    assert_ne!(s.app.reading.as_ref().unwrap().id, first);

    s.app.select_profile("other");
    assert!(s.app.auto.is_none() && s.app.reading.is_none(), "the voice stops with the game it belongs to");
    s.app.on_eyes(Report::Line(session, found("From the old game."), say("From the old game.", 0, true)));
    s.app.on_eyes(Report::State(session, Watching::Paused));
    assert_eq!((text(&s).as_str(), s.app.auto.is_none()), ("A friend.", true));
}
#[test]
fn auto_read_that_ends_by_itself_says_why() {
    let mut s = with_box("ends");
    s.app.toggle_auto();
    let session = s.app.auto.as_ref().unwrap().session;
    s.app.on_eyes(Report::Stopped(session + 7, "something old".into()));
    assert!(s.app.auto.is_some());
    s.app.on_eyes(Report::Stopped(session, "The game was closed.".into()));
    assert!(s.app.auto.is_none() && s.app.message.0.contains("The game was closed."));
}
#[test]
fn late_words_of_an_earlier_reading_or_jump_move_nothing() {
    let mut s = Stage::new("words");
    s.app.set_text("One two. Three four. Five six.", false);
    s.app.read_from(0);
    let old = s.app.reading.as_ref().unwrap().id;
    s.app.on_speech(Event::Started(old));
    s.app.on_speech(Event::Word { id: old, jump: 0, word: 1 });
    s.app.step_sentence(true);
    assert_eq!(s.app.reading.as_ref().unwrap().word, Some(2), "the display moves at once");
    s.app.on_speech(Event::Word { id: old, jump: 0, word: 1 });
    assert_eq!(s.app.reading.as_ref().unwrap().word, Some(2), "a word from before the jump is ignored");
    s.app.on_speech(Event::Word { id: old, jump: 1, word: 3 });
    assert_eq!(s.app.sentence(), Some((1, 3)));
    s.app.step_sentence(false);
    assert_eq!(s.app.reading.as_ref().unwrap().word, Some(0), "near its start, back goes to the sentence before");
    s.app.read_again();
    s.app.on_speech(Event::Finished(old));
    assert!(s.app.reading.is_some(), "the end of the earlier reading is not the end of this one");
    let new = s.app.reading.as_ref().unwrap().id;
    s.app.on_speech(Event::Failed(new, "The voice is gone.".into()));
    assert!(s.app.reading.is_none() && s.app.message == ("The voice is gone.".into(), Mood::Problem));
}
#[test]
fn typing_ends_the_reading_of_the_old_text() {
    let mut s = Stage::new("typing");
    s.app.set_text("One two three.", false);
    s.app.read_from(1);
    s.app.editor.replace(0..0, "Zero ");
    s.app.text_edited();
    assert!(s.app.reading.is_none());
    s.app.play_pause();
    assert_eq!(s.app.reading.as_ref().unwrap().document.words.len(), 4);
    s.app.play_pause();
    assert_eq!(s.app.activity(), Activity::Paused);
}
#[test]
fn each_profile_remembers_its_own_modes() {
    let mut s = with_box("modes");
    s.app.settings.profiles.push(Profile::new("other".into(), "Other".into()));
    let first = s.app.settings.selected.clone();
    s.app.set_extraction(Extraction::Enhanced);
    s.app.set_auto_speed(AutoSpeed::Instant);
    s.app.select_profile("other");
    s.app.set_extraction(Extraction::Standard);
    s.app.set_auto_speed(AutoSpeed::Normal);
    s.app.select_profile(&first);
    assert_eq!((s.app.settings.current_extraction(), s.app.settings.current_auto_speed()), (Extraction::Enhanced, AutoSpeed::Instant));
}
#[test]
fn files_are_read_in_every_usual_encoding_and_others_refused() {
    let mut s = Stage::new("files");
    let file = |name: &str, bytes: &[u8]| { let f = s.folder().join(name); std::fs::write(&f, bytes).unwrap(); f };
    let wide = |text: &str, big: bool| text.encode_utf16().flat_map(|u| if big { u.to_be_bytes() } else { u.to_le_bytes() }).collect::<Vec<u8>>();
    let files = [
        file("a.txt", "Café ☕".as_bytes()),
        file("b.txt", &[&[0xEF, 0xBB, 0xBF][..], "Café ☕".as_bytes()].concat()),
        file("c.txt", &[&[0xFF, 0xFE][..], &wide("Café ☕", false)].concat()),
        file("d.txt", &[&[0xFE, 0xFF][..], &wide("Café ☕", true)].concat()),
    ];
    let (old, marked, program, large) = (file("e.txt", b"Caf\xE9"), file("f.md", b"# Title"), file("g.exe", b"MZ"), file("h.txt", &vec![b'a'; 5_000_001]));
    for f in &files {
        s.app.open_file(f);
        assert_eq!(text(&s), "Café ☕", "{f:?}");
    }
    s.app.open_file(&old);
    assert_eq!(text(&s), "Café");
    s.app.open_file(&marked);
    assert_eq!((text(&s).as_str(), s.app.tab), ("# Title", Tab::Preview));
    for (f, words) in [(program, "Only .txt"), (large, "5 MB"), (s.folder().join("missing.txt"), "could not be opened")] {
        s.app.open_file(&f);
        assert!(s.app.message.0.contains(words), "{:?}", s.app.message);
        assert_eq!(text(&s), "# Title");
    }
}
#[test]
fn quick_changes_are_saved_once_and_a_damaged_file_never() {
    let mut s = Stage::new("saving");
    let file = s.folder().join("config.json");
    assert!(!file.exists(), "just looking changes nothing on disk");
    for v in 0..50 {
        s.app.set_volume(f64::from(v));
    }
    assert!(s.app.tick().is_some_and(|wait| wait <= Duration::from_millis(400)) && !file.exists());
    std::thread::sleep(Duration::from_millis(450));
    s.app.tick();
    assert!(std::fs::read_to_string(&file).unwrap().contains("\"volume\": 49"));

    let folder = s.folder().join("damaged");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("config.json"), "{ \"volume\": 7, ").unwrap();
    let mut app = App::new(folder.join("config.json"), &[], gtr::audio::Output::Nowhere, true, |_| {}, |_| {});
    assert!(app.message.0.contains("damaged") && app.message.1 == Mood::Problem);
    app.set_volume(3.0);
    app.save_now();
    assert!(app.message.0.contains("left untouched"), "{:?}", app.message);
    assert_eq!(std::fs::read_to_string(folder.join("config.json")).unwrap(), "{ \"volume\": 7, ");
}
#[test]
fn a_voice_that_was_removed_is_explained_and_an_unused_one_rests() {
    let mut s = Stage::new("voices");
    s.app.settings.voice = "sapi:gone".into();
    s.app.voices_found(stage::voices());
    assert!(s.app.message.0.contains("not installed any more"));
    assert_eq!(s.app.settings.voice, "sapi:gone", "the choice returns with the voice");
    s.app.set_voice("sapi:ava".into());
    s.app.save_now();
    let rest = s.app.tick().expect("the voice will be let go some time");
    assert!(rest > Duration::from_secs(60), "but not soon: {rest:?}");
}
