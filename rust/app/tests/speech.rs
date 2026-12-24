//! Runs the real voices through the real engine, playing to nowhere, so nothing is ever heard.
use gtr::{audio::Output, speech::*, voice};
use gtr_core::{settings::SpeechMode, speech_text::{prepare, Document}};
use std::{sync::{mpsc, Arc, Mutex, MutexGuard}, time::{Duration, Instant}};

/// Voices are shared by the whole machine, so these tests take turns.
static TURN: Mutex<()> = Mutex::new(());
fn turn() -> MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}
struct Bench {
    speech: Speech,
    events: mpsc::Receiver<Event>,
}
impl Bench {
    fn new() -> Bench {
        let (send, events) = mpsc::channel();
        Bench { speech: Speech::new(Output::Nowhere, move |e| { let _ = send.send(e); }), events }
    }
    /// Collects events until `enough` or a timeout.
    fn until(&self, seconds: f32, enough: impl Fn(&Event) -> bool) -> Vec<Event> {
        let (end, mut seen) = (Instant::now() + Duration::from_secs_f32(seconds), Vec::new());
        while let Ok(event) = self.events.recv_timeout(end.saturating_duration_since(Instant::now())) {
            let last = enough(&event);
            seen.push(event);
            if last {
                break;
            }
        }
        seen
    }
}
fn voices(kind: &str) -> String {
    voice::list().into_iter().find(|v| v.id.starts_with(kind)).unwrap_or_else(|| panic!("no {kind} voice")).id
}
fn document(text: &str) -> Arc<Document> {
    Arc::new(prepare(text, false))
}
fn request(document: &Arc<Document>, voice: &str, purpose: Purpose, mode: SpeechMode) -> Request {
    Request { document: document.clone(), words: 0..document.words.len(), voice: voice.into(), rate: 4, volume: 73.0, speed: 2.0, purpose, mode, max_overlap: 2 }
}
fn words(events: &[Event]) -> Vec<usize> {
    events.iter().filter_map(|e| if let Event::Word { word, .. } = e { Some(*word) } else { None }).collect()
}
const TEXT: &str = "First sentence is short. The live stream started at noon and kept going for a long time. The last sentence closes the passage.";

#[test]
fn every_kind_of_voice_reads_all_words_in_order_and_finishes() {
    let _turn = turn();
    for kind in ["winrt:", "sapi:"] {
        let (b, d) = (Bench::new(), document(TEXT));
        let clock = Instant::now();
        let id = b.speech.say(request(&d, &voices(kind), Purpose::Reader, SpeechMode::Replace));
        let events = b.until(30.0, |e| matches!(e, Event::Finished(_) | Event::Failed(..)));
        assert_eq!((events.first(), events.last()), (Some(&Event::Started(id)), Some(&Event::Finished(id))), "{kind} {events:?}");
        let heard = words(&events);
        assert!(heard.windows(2).all(|w| w[1] == w[0] + 1) && heard.len() >= d.words.len() - 1, "{kind} {heard:?} of {}", d.words.len());
        println!("{kind} {:.1} s", clock.elapsed().as_secs_f32());
    }
}
#[test]
fn stopping_and_replacing_leave_nothing_behind() {
    let _turn = turn();
    let (b, d) = (Bench::new(), document(TEXT));
    let voice = voices("sapi:");
    let ids: Vec<Id> = (0..12).map(|_| b.speech.say(request(&d, &voice, Purpose::Capture, SpeechMode::Replace))).collect();
    let last = *ids.last().unwrap();
    let events = b.until(20.0, |e| matches!(e, Event::Word { id, word, .. } if *id == last && *word >= 2));
    assert!(ids[..11].iter().all(|id| events.contains(&Event::Finished(*id))), "every replaced line reports its end");
    b.speech.stop_all();
    b.speech.stop(last);
    let after = b.until(1.2, |_| false);
    assert_eq!(after.iter().filter(|e| matches!(e, Event::Finished(i) if *i == last)).count(), 1);
    let end = after.iter().position(|e| *e == Event::Finished(last)).unwrap();
    assert!(after[end + 1..].is_empty(), "nothing is spoken after stopping: {after:?}");
}
#[test]
fn only_the_newest_queued_line_follows() {
    let _turn = turn();
    let (b, d) = (Bench::new(), document("One short line."));
    let voice = voices("winrt:");
    let ids: Vec<Id> = (0..4).map(|_| b.speech.say(request(&d, &voice, Purpose::Capture, SpeechMode::Queue))).collect();
    let events = b.until(20.0, |e| *e == Event::Finished(ids[3]));
    let started: Vec<Id> = events.iter().filter_map(|e| if let Event::Started(id) = e { Some(*id) } else { None }).collect();
    assert_eq!(started, [ids[0], ids[3]]);
}
#[test]
fn overlapping_lines_respect_the_limit() {
    let _turn = turn();
    let (b, d) = (Bench::new(), document(TEXT));
    let voice = voices("winrt:");
    let ids: Vec<Id> = (0..3).map(|_| b.speech.say(request(&d, &voice, Purpose::Capture, SpeechMode::Overlap))).collect();
    let events = b.until(3.0, |e| *e == Event::Started(ids[1]));
    assert!(events.contains(&Event::Started(ids[0])) && events.contains(&Event::Started(ids[1])));
    b.speech.stop(ids[0]);
    let events = b.until(6.0, |e| *e == Event::Started(ids[2]));
    assert!(events.contains(&Event::Started(ids[2])) && !events.contains(&Event::Finished(ids[1])), "{events:?}");
}
#[test]
fn jumping_pausing_and_speed_act_on_the_right_word() {
    let _turn = turn();
    for kind in ["winrt:", "sapi:"] {
        let (b, d) = (Bench::new(), document(TEXT));
        let id = b.speech.say(request(&d, &voices(kind), Purpose::Reader, SpeechMode::Replace));
        b.until(20.0, |e| matches!(e, Event::Word { word: 1, .. }));
        let last = d.words.len() - 4;
        for (n, word) in [(1, 9), (2, 0), (3, last)] {
            b.speech.jump(id, word, n, false);
        }
        let events = b.until(20.0, |e| matches!(e, Event::Word { jump: 3, word, .. } if *word > last));
        let heard: Vec<usize> = events.iter().filter_map(|e| if let Event::Word { jump: 3, word, .. } = e { Some(*word) } else { None }).collect();
        assert_eq!(heard, [last, last + 1], "{kind} {events:?}");
        b.speech.jump(id, 5, 4, true);
        assert_eq!(words(&b.until(0.7, |_| false).into_iter().filter(|e| matches!(e, Event::Word { jump: 4, .. })).collect::<Vec<_>>()), [0usize; 0], "{kind} stays paused");
        b.speech.set_speed(id, 0.5);
        b.speech.pause(id, false);
        assert_eq!(words(&b.until(20.0, |e| matches!(e, Event::Word { jump: 4, .. }))), [5], "{kind}");
    }
}
#[test]
fn a_growing_line_is_continued_without_a_break_or_repetition() {
    let _turn = turn();
    let (b, first) = (Bench::new(), document("Don't touch the lantern!"));
    let whole = document("Don't touch the lantern! It's the only thing keeping them away.");
    let voice = voices("winrt:");
    let id = b.speech.say(request(&first, &voice, Purpose::Capture, SpeechMode::Replace));
    b.until(20.0, |e| matches!(e, Event::Word { word: 1, .. }));
    assert!(b.speech.extend(id, whole.clone(), 4..whole.words.len()));
    let events = b.until(20.0, |e| matches!(e, Event::Finished(_)));
    assert_eq!(words(&events), (2..whole.words.len()).collect::<Vec<_>>());
    assert!(!b.speech.extend(id, whole.clone(), 4..whole.words.len()), "it has ended");
}
#[test]
fn a_repeated_reading_starts_from_kept_sound() {
    let _turn = turn();
    let natural = voice::list().into_iter().find(voice::VoiceInfo::is_natural).map_or_else(|| voices("sapi:"), |v| v.id);
    let (b, d) = (Bench::new(), document(TEXT));
    let mut times = Vec::new();
    for _ in 0..2 {
        let clock = Instant::now();
        b.speech.say(request(&d, &natural, Purpose::Reader, SpeechMode::Replace));
        b.until(30.0, |e| matches!(e, Event::Started(_)));
        times.push(clock.elapsed().as_millis());
        b.until(30.0, |e| matches!(e, Event::Word { word: 6, .. }));
    }
    println!("first start {} ms, again {} ms", times[0], times[1]);
    assert!(times[1] < 60, "{times:?}");
}
#[test]
fn a_missing_voice_and_empty_text_are_reported() {
    let _turn = turn();
    let b = Bench::new();
    let id = b.speech.say(request(&document(TEXT), "sapi:no such voice", Purpose::Reader, SpeechMode::Replace));
    assert!(matches!(b.until(5.0, |_| true).as_slice(), [Event::Failed(i, text)] if *i == id && text.contains("not available")));
    let id = b.speech.say(request(&document("…"), "", Purpose::Reader, SpeechMode::Replace));
    assert_eq!(b.until(5.0, |_| true), [Event::Finished(id)]);
}
