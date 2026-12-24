//! Plays whole dialogue scenes against the Auto-Read decisions with a simulated clock, screen and recogniser.
use gtr_core::{auto_read::*, settings::AutoSpeed, watch::Look};

const A: &str = "Kaelith... you came back. After all this time, you actually came back.";
const B: &str = "Don't touch the lantern! It's the only thing keeping them away.";
const C: &str = "If Valdris falls, the whole valley burns. Is that what you want?";
const NAME: &str = "The Hollow Gate";

/// What the box shows from a moment on.
struct Scene {
    steps: Vec<(u64, String)>,
    /// Scenery moves, so no two pictures are equal and single letters are misread now and then.
    moving: bool,
    end: u64,
}
impl Scene {
    fn new(end: u64) -> Scene {
        Scene { steps: vec![(0, String::new())], moving: false, end }
    }
    fn show(mut self, at: u64, text: &str) -> Scene {
        self.steps.push((at, text.into()));
        self
    }
    /// Types a line letter by letter, resting at commas and full stops.
    fn type_out(mut self, at: u64, text: &str, per_letter: u64, rest: u64) -> (Scene, u64) {
        let mut t = at;
        for (i, c) in text.char_indices() {
            self.steps.push((t, text[..i + c.len_utf8()].into()));
            t += if matches!(c, ',' | '.' | '!' | '?') { per_letter.max(rest) } else { per_letter };
        }
        (self, t)
    }
    fn at(&self, now: u64) -> &str {
        &self.steps.iter().rev().find(|s| s.0 <= now).unwrap().1
    }
    /// Runs the scene and returns when each thing was said.
    fn play(&self, speed: AutoSpeed) -> (Vec<(u64, Say)>, u32) {
        let mut reader = Reader::new(speed);
        let (mut now, mut said, mut reads) = (0, Vec::new(), 0u32);
        let (mut previous, mut remembered) = (String::new(), None::<String>);
        while now < self.end {
            let shown = self.at(now).to_string();
            // Tracking the letters works on moving scenery most of the time, not always.
            let tracked = remembered.as_deref() == Some(shown.as_str()) && !shown.is_empty() && !(self.moving && now % 7 == 0);
            let look = Look { moved: self.moving || shown != previous, empty: shown.is_empty() && !self.moving, same_text: tracked };
            previous = shown.clone();
            match reader.look(now, look) {
                Next::Wait(ms) => now += ms,
                Next::Say(say) => said.push((now, say)),
                Next::Read => {
                    reads += 1;
                    now += 12;
                    let text = if self.moving { misread(&shown, reads) } else { shown.clone() };
                    remembered = Some(shown);
                    if let Some(say) = reader.read(now, &text) {
                        said.push((now, say));
                    }
                }
            }
        }
        (said, reads)
    }
}
fn misread(text: &str, seed: u32) -> String {
    // Every third reading gets one wrong letter inside a longer word.
    let mut letters: Vec<char> = text.chars().collect();
    if seed.is_multiple_of(3) && letters.len() > 20 {
        letters[12] = 'x';
    }
    letters.into_iter().collect()
}
/// Only the words, because a pause inside "..." may split the dots.
fn words(lines: &[String]) -> Vec<Vec<String>> {
    lines.iter().map(|l| l.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()).collect()
}
/// The spoken lines, with continued parts joined to their beginning.
fn lines(said: &[(u64, Say)]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for (_, say) in said {
        let part = say.text[say.start..say.end].trim();
        match found.last_mut().filter(|_| !say.new_line) {
            Some(line) => *line = format!("{line} {part}"),
            None => found.push(part.into()),
        }
    }
    found
}
fn all_speeds(test: impl Fn(AutoSpeed)) {
    AutoSpeed::ALL.iter().for_each(|s| test(*s));
}

#[test]
fn a_line_that_appears_at_once_is_said_once_and_soon() {
    for (speed, limit) in [(AutoSpeed::Normal, 420), (AutoSpeed::Fast, 260), (AutoSpeed::Instant, 130)] {
        let (said, reads) = Scene::new(9000).show(500, A).show(4500, B).play(speed);
        assert_eq!(lines(&said), [A, B], "{speed:?}");
        assert!(said.iter().zip([500, 4500]).all(|(s, shown)| s.0 - shown <= limit), "{speed:?} {:?}", said.iter().map(|s| s.0).collect::<Vec<_>>());
        assert!(reads <= 3, "{speed:?} recognised {reads} times");
    }
}
#[test]
fn typed_lines_are_said_completely_without_repeating_a_word() {
    for per_letter in [15, 30, 60, 90] {
        for rest in [0, 150, 400] {
            all_speeds(|speed| {
                let (scene, done) = Scene::new(40_000).type_out(500, A, per_letter, rest);
                let (scene, end) = scene.type_out(done + 2500, B, per_letter, rest);
                let (said, _) = scene.play(speed);
                assert_eq!(words(&lines(&said)), words(&[A.into(), B.into()]), "{speed:?} {per_letter} ms per letter, rest {rest}: {said:?}");
                let last = said.last().unwrap().0;
                assert!(last <= end + 700, "{speed:?} finished {} ms late", last.saturating_sub(end));
            });
        }
    }
}
#[test]
fn faster_settings_start_while_the_line_is_still_typed() {
    let (scene, done) = Scene::new(12_000).type_out(500, B, 40, 0);
    assert!(scene.play(AutoSpeed::Normal).0[0].0 > done);
    for speed in [AutoSpeed::Fast, AutoSpeed::Instant] {
        let (said, _) = scene.play(speed);
        assert!(said[0].0 < done - 800 && said.len() == 2 && !said[1].1.new_line, "{speed:?} {said:?}");
    }
}
#[test]
fn a_line_shown_again_after_an_empty_box_is_said_again() {
    all_speeds(|speed| {
        let scene = Scene::new(9000).show(500, B).show(2500, "").show(2900, B).show(5000, "").show(6000, B);
        assert_eq!(lines(&scene.play(speed).0), [B, B, B], "{speed:?}");
    });
}
#[test]
fn a_flicker_does_not_repeat_the_line() {
    all_speeds(|speed| {
        let scene = Scene::new(6000).show(500, B).show(2500, "").show(2580, B).show(4000, "").show(4060, B);
        assert_eq!(lines(&scene.play(speed).0), [B], "{speed:?}");
    });
}
#[test]
fn quick_advancing_misses_nothing() {
    all_speeds(|speed| {
        let scene = Scene::new(5000).show(300, A).show(1000, B).show(1700, C).show(2400, "Quiet. Something's moving.").show(3100, "Run!");
        assert_eq!(lines(&scene.play(speed).0), [A, B, C, "Quiet. Something's moving.", "Run!"], "{speed:?}");
    });
}
#[test]
fn moving_scenery_neither_blocks_nor_repeats_lines() {
    all_speeds(|speed| {
        let scene = Scene { moving: true, ..Scene::new(16_000).show(600, A).show(5600, B).show(10_600, C) };
        let (said, reads) = scene.play(speed);
        assert_eq!(lines(&said).len(), 3, "{speed:?} {said:?}");
        assert!(said.iter().zip([600, 5600, 10_600]).all(|(s, shown)| s.0 - shown < 1100), "{speed:?} {:?}", said.iter().map(|s| s.0).collect::<Vec<_>>());
        assert!(reads < 90, "{speed:?} recognised {reads} times in 16 s");
    });
}
#[test]
fn a_changed_number_or_word_is_a_new_line() {
    all_speeds(|speed| {
        let scene = Scene::new(9000).show(300, "Quest updated: 3 of 5 found.").show(2500, "Quest updated: 4 of 5 found.").show(4700, "I like apples today.").show(6900, "I like red apples today.");
        assert_eq!(lines(&scene.play(speed).0).len(), 4, "{speed:?}");
    });
}
#[test]
fn short_text_without_a_full_stop_is_still_said() {
    all_speeds(|speed| {
        let (said, _) = Scene::new(3000).show(500, NAME).play(speed);
        assert!(lines(&said) == [NAME] && said[0].0 < 1000, "{speed:?} {said:?}");
    });
}
#[test]
fn a_blinking_arrow_is_ignored() {
    all_speeds(|speed| {
        let mut scene = Scene::new(8000).show(500, B);
        for k in 0..12 {
            scene = scene.show(1500 + k * 500, if k % 2 == 0 { "Don't touch the lantern! It's the only thing keeping them away. v" } else { B });
        }
        assert_eq!(lines(&scene.play(speed).0), [B], "{speed:?}");
    });
}
#[test]
fn text_heard_through_a_manual_capture_is_not_repeated() {
    let mut reader = Reader::new(AutoSpeed::Fast);
    reader.heard(A);
    let changed = Look { moved: true, ..Default::default() };
    reader.look(0, changed);
    assert_eq!(reader.look(300, Look::default()), Next::Read);
    assert_eq!(reader.read(310, A), None);
    reader.look(400, changed);
    assert_eq!(reader.look(700, Look::default()), Next::Read);
    assert_eq!(reader.read(710, B).map(|s| s.text), Some(B.into()));
}
#[test]
fn a_pause_forgets_unfinished_work_but_not_what_was_said() {
    let mut reader = Reader::new(AutoSpeed::Normal);
    reader.look(0, Look { moved: true, ..Default::default() });
    assert_eq!(reader.look(300, Look::default()), Next::Read);
    assert!(reader.read(310, A).is_some());
    reader.pause();
    assert!(matches!(reader.look(9000, Look { moved: true, ..Default::default() }), Next::Wait(_)));
    assert_eq!(reader.look(9400, Look::default()), Next::Read);
    assert_eq!(reader.read(9410, A), None, "the same line is not read again after Alt-Tab");
}
#[test]
fn a_letter_recognised_late_does_not_split_a_word() {
    let mut reader = Reader::new(AutoSpeed::Instant);
    let typing = Look { moved: true, ..Default::default() };
    let mut said = Vec::new();
    // "I can'" is still read as "I can", so two readings in a row agree although the line is growing.
    for (k, text) in ["I", "I can", "I can", "I can't promise", "I can't promise you", "I can't promise you", "I can't promise you'll be safe."].iter().enumerate() {
        let now = 1000 + k as u64 * 110;
        for t in [0, 35, 71] {
            reader.look(now + t, typing);
        }
        said.extend(reader.read(now + 80, text));
    }
    assert_eq!(said.iter().map(|s| &s.text[s.start..s.end]).collect::<Vec<_>>(), ["I can't promise you'll be safe."]);
}
#[test]
fn a_word_that_may_still_grow_waits_longer_than_a_finished_sentence() {
    for speed in [AutoSpeed::Fast, AutoSpeed::Instant] {
        let mut reader = Reader::new(speed);
        for t in [0, 35, 70, 105, 140, 175, 210] {
            reader.look(1000 + t, Look { moved: true, ..Default::default() });
        }
        assert_eq!(reader.read(1220, "I can"), None);
        // The apostrophe of "can't" is too small to be noticed, so the letters seem to stand still.
        let still = Look { moved: true, same_text: true, ..Default::default() };
        assert!(matches!(reader.look(1300, still), Next::Wait(_)) && matches!(reader.look(1380, still), Next::Wait(_)), "{speed:?}");
        let Next::Say(say) = reader.look(1500, still) else { panic!("{speed:?}: a short answer without a full stop is still said") };
        assert_eq!(&say.text[say.start..say.end], "I can");
    }
}
#[test]
fn a_repeated_word_further_on_does_not_hide_that_the_line_grew() {
    let mut reader = Reader::new(AutoSpeed::Normal);
    let mut show = |now: u64, text: &str| {
        reader.look(now, Look { moved: true, ..Default::default() });
        reader.look(now + 300, Look::default());
        reader.read(now + 310, text)
    };
    assert!(show(0, "I can't promise you").is_some());
    let more = show(1000, "I can't promise you'll be safe, but I can promise you won't be alone.").unwrap();
    assert_eq!((more.new_line, &more.text[more.start..more.end]), (false, "you'll be safe, but I can promise you won't be alone."));
}
#[test]
fn noise_is_never_said() {
    let mut reader = Reader::new(AutoSpeed::Instant);
    for (i, noise) in ["", "|", "~ .", "—", "x", "?! |"].iter().enumerate() {
        let now = i as u64 * 1000;
        reader.look(now, Look { moved: true, ..Default::default() });
        assert_eq!(reader.look(now + 300, Look::default()), Next::Read);
        assert_eq!(reader.read(now + 310, noise), None, "{noise:?}");
    }
}
