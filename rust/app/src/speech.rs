//! Reads documents aloud: queueing, pausing, jumping, and telling the window which word is being spoken.
//!
//! All decisions are made on one thread that takes messages in order: requests from the app, reports from the sound
//! thread and results from the voice thread. A stopped request is forgotten at once, so nothing late can revive it.
use crate::{audio::{Audio, Output}, voice::{natural_rate, Job, Synthesizer}};
use gtr_core::{mixer::{gain, Event as Sound, Track}, settings::SpeechMode, speech_text::Document};
use std::{ops::Range, sync::{atomic::{AtomicBool, AtomicU64, Ordering}, mpsc, Arc}, thread, time::Duration};

pub type Id = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// The text in the window, with full controls.
    Reader,
    /// A capture from the screen.
    Capture,
    /// A short sample of a voice or a rule. It never interrupts reading.
    Sample,
}
#[derive(Clone, Debug)]
pub struct Request {
    pub document: Arc<Document>,
    /// The words to read.
    pub words: Range<usize>,
    pub voice: String,
    pub rate: i32,
    pub volume: f64,
    pub speed: f64,
    pub purpose: Purpose,
    pub mode: SpeechMode,
    pub max_overlap: usize,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Started(Id),
    /// `jump` is the number of the last jump that took effect.
    Word { id: Id, jump: u32, word: usize },
    Finished(Id),
    Failed(Id, String),
    /// Something went wrong that does not belong to one request.
    Problem(String),
}

enum Message {
    Say(Id, Request),
    Extend(Id, Arc<Document>, Range<usize>, mpsc::Sender<bool>),
    Pause(Id, bool),
    Jump(Id, usize, u32, bool),
    Speed(Id, f64),
    Volume(f64),
    Stop(Id),
    StopAll,
    Prepare(String),
    Unload,
    Sound(Sound),
    SoundFailed(String),
    Made(Id, u64, Result<(), String>),
    Quit,
}

pub struct Speech {
    messages: mpsc::Sender<Message>,
    next: AtomicU64,
    thread: Option<thread::JoinHandle<()>>,
}
impl Speech {
    /// `notify` is called on the speech thread; it should only pass the event on.
    pub fn new(output: Output, notify: impl Fn(Event) + Send + 'static) -> Speech {
        let (messages, inbox) = mpsc::channel();
        let sender = messages.clone();
        let thread = thread::Builder::new().name("speech".into()).spawn(move || Engine::new(output, sender, Box::new(notify)).run(&inbox)).ok();
        Speech { messages, next: AtomicU64::new(1), thread }
    }
    fn send(&self, message: Message) {
        let _ = self.messages.send(message);
    }
    pub fn say(&self, request: Request) -> Id {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.send(Message::Say(id, request));
        id
    }
    /// Adds words of a longer version of the same text. Returns false when that reading has already ended.
    pub fn extend(&self, id: Id, document: Arc<Document>, words: Range<usize>) -> bool {
        let (answer, result) = mpsc::channel();
        self.send(Message::Extend(id, document, words, answer));
        result.recv_timeout(Duration::from_millis(500)).unwrap_or(false)
    }
    pub fn pause(&self, id: Id, paused: bool) {
        self.send(Message::Pause(id, paused));
    }
    /// Continues from a word. `jump` numbers the jumps of a request, so the caller can ignore older word reports.
    pub fn jump(&self, id: Id, word: usize, jump: u32, paused: bool) {
        self.send(Message::Jump(id, word, jump, paused));
    }
    pub fn set_speed(&self, id: Id, speed: f64) {
        self.send(Message::Speed(id, speed));
    }
    pub fn set_volume(&self, volume: f64) {
        self.send(Message::Volume(volume));
    }
    pub fn stop(&self, id: Id) {
        self.send(Message::Stop(id));
    }
    pub fn stop_all(&self) {
        self.send(Message::StopAll);
    }
    /// Loads a voice ahead of its first use.
    pub fn prepare(&self, voice: &str) {
        self.send(Message::Prepare(voice.into()));
    }
    /// Frees the loaded voice; the next request loads it again.
    pub fn unload(&self) {
        self.send(Message::Unload);
    }
}
impl Drop for Speech {
    fn drop(&mut self) {
        self.send(Message::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

enum Work {
    Speak(Id, u64, Job),
    Prepare(String),
    Unload,
}

/// One piece of a reading that has been, or is being, turned into sound.
#[derive(Clone)]
struct Piece {
    words: Range<usize>,
    track: Arc<Track>,
}
struct Reading {
    id: Id,
    request: Request,
    /// Neighbouring pieces in reading order. The last one may still be in the making.
    pieces: Vec<Piece>,
    /// Number of the work order whose result is awaited.
    making: Option<u64>,
    cancelled: Arc<AtomicBool>,
    paused: bool,
    jump: u32,
}
impl Reading {
    /// The first word that has no sound yet.
    fn next_word(&self) -> usize {
        self.pieces.last().map_or(self.request.words.start, |p| p.words.end)
    }
}

/// Letters in the first piece, so that long texts start as fast as short ones. Later pieces grow up to the limit.
const FIRST_PIECE: usize = 40;
const LONGEST_PIECE: usize = 500;
/// Most sound kept for jumping back, in bytes (about three minutes).
const KEPT_SOUND: usize = 8 << 20;

struct Engine {
    notify: Box<dyn Fn(Event) + Send>,
    audio: Audio,
    work: mpsc::Sender<Work>,
    worker: Option<thread::JoinHandle<()>>,
    readings: Vec<Reading>,
    waiting: Vec<(Id, Request)>,
    orders: u64,
    /// The last text read in the window, so reading it again starts at once.
    kept: Option<(Request, Vec<Piece>)>,
}
impl Engine {
    fn new(output: Output, messages: mpsc::Sender<Message>, notify: Box<dyn Fn(Event) + Send>) -> Engine {
        let sound = messages.clone();
        let audio = Audio::new(output, move |event| { let _ = sound.send(event.map_or_else(Message::SoundFailed, Message::Sound)); });
        let (work, orders) = mpsc::channel();
        let worker = thread::Builder::new().name("voice".into()).spawn(move || make_speech(&orders, &messages)).ok();
        Engine { notify, audio, work, worker, readings: Vec::new(), waiting: Vec::new(), orders: 0, kept: None }
    }
    fn run(mut self, inbox: &mpsc::Receiver<Message>) {
        while let Ok(message) = inbox.recv() {
            match message {
                Message::Quit => break,
                other => self.handle(other),
            }
        }
        self.stop_where(|_| true, false);
        let (closed, _) = mpsc::channel();
        self.work = closed;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
    fn reading(&mut self, id: Id) -> Option<&mut Reading> {
        self.readings.iter_mut().find(|r| r.id == id)
    }
    fn handle(&mut self, message: Message) {
        match message {
            Message::Say(id, request) => self.say(id, request),
            Message::Extend(id, document, words, answer) => { let _ = answer.send(self.extend(id, document, words)); }
            Message::Pause(id, paused) => {
                if let Some(r) = self.reading(id) {
                    r.paused = paused;
                    self.audio.with(|m| m.pause(id, paused));
                }
            }
            Message::Jump(id, word, jump, paused) => self.jump(id, word, jump, paused),
            Message::Speed(id, speed) => {
                if let Some(r) = self.reading(id) {
                    r.request.speed = speed;
                    self.audio.with(|m| m.set_speed(id, speed));
                }
            }
            Message::Volume(volume) => {
                for r in self.readings.iter_mut().filter(|r| r.request.purpose != Purpose::Sample) {
                    r.request.volume = volume;
                    let id = r.id;
                    self.audio.with(|m| m.set_volume(id, gain(volume)));
                }
                self.waiting.iter_mut().for_each(|w| w.1.volume = volume);
            }
            Message::Stop(id) => {
                self.stop_where(|r| r == id, true);
                self.start_waiting();
            }
            Message::StopAll => self.stop_where(|_| true, true),
            Message::Prepare(voice) => { let _ = self.work.send(Work::Prepare(voice)); }
            Message::Unload => {
                self.kept = None;
                let _ = self.work.send(Work::Unload);
            }
            Message::Made(id, order, result) => self.made(id, order, result),
            Message::Sound(Sound::Started { id }) => (self.notify)(Event::Started(id)),
            Message::Sound(Sound::Word { id, jump, word }) => {
                if self.reading(id).is_some_and(|r| r.jump == jump) {
                    (self.notify)(Event::Word { id, jump, word });
                }
            }
            Message::Sound(Sound::Low { id }) => self.make_next(id),
            Message::Sound(Sound::Finished { id }) => self.ended(id, Event::Finished(id)),
            Message::SoundFailed(problem) => {
                self.stop_where(|_| true, true);
                (self.notify)(Event::Problem(problem));
            }
            Message::Quit => {}
        }
    }

    fn say(&mut self, id: Id, request: Request) {
        let busy = |e: &Engine| e.readings.iter().filter(|r| r.request.purpose != Purpose::Sample).count();
        match (request.purpose, request.mode) {
            (Purpose::Sample, _) => self.stop_readings(|p| p == Purpose::Sample),
            (Purpose::Reader, _) | (_, SpeechMode::Replace) => {
                self.drop_waiting(0);
                self.stop_readings(|p| p != Purpose::Sample);
            }
            (_, SpeechMode::Queue) if busy(self) > 0 => {
                // Only the newest line waits; older ones are out of date by the time they could be read.
                self.drop_waiting(0);
                return self.waiting.push((id, request));
            }
            (_, SpeechMode::Overlap) if busy(self) >= request.max_overlap => {
                self.drop_waiting(request.max_overlap - 1);
                return self.waiting.push((id, request));
            }
            _ => {}
        }
        self.begin(id, request);
    }
    fn drop_waiting(&mut self, keep: usize) {
        while self.waiting.len() > keep {
            let (old, _) = self.waiting.remove(0);
            (self.notify)(Event::Finished(old));
        }
    }
    fn begin(&mut self, id: Id, request: Request) {
        if request.words.is_empty() || request.words.end > request.document.words.len() {
            return (self.notify)(Event::Finished(id));
        }
        self.audio.with(|m| m.start(id, request.speed, gain(request.volume), false));
        let pieces = self.kept.as_ref().filter(|(r, _)| request.purpose == Purpose::Reader && r.voice == request.voice && r.rate == request.rate && r.words == request.words && r.document == request.document).map_or(Vec::new(), |k| k.1.clone());
        let end = request.words.end;
        for piece in &pieces {
            self.audio.with(|m| m.add(id, piece.track.clone(), piece.words.end == end));
        }
        let made = !pieces.is_empty();
        self.readings.push(Reading { id, request, pieces, making: None, cancelled: Arc::default(), paused: false, jump: 0 });
        if !made {
            self.make_next(id);
        }
    }
    /// Orders sound for the next few sentences, if there are any left.
    fn make_next(&mut self, id: Id) {
        self.orders += 1;
        let order = self.orders;
        let Some(r) = self.reading(id) else { return };
        let from = r.next_word();
        if r.making.is_some() || from >= r.request.words.end {
            return;
        }
        let size = (FIRST_PIECE << r.pieces.len().min(8)).min(LONGEST_PIECE) as u32;
        let words = piece(&r.request.document, from, r.request.words.end, size);
        let track = Track::new(natural_rate(&r.request.voice));
        r.making = Some(order);
        r.pieces.push(Piece { words: words.clone(), track: track.clone() });
        let job = Job { document: r.request.document.clone(), words: words.clone(), voice: r.request.voice.clone(), rate: r.request.rate, track: track.clone(), cancelled: r.cancelled.clone() };
        let last = words.end == r.request.words.end;
        self.audio.with(|m| m.add(id, track, last));
        let _ = self.work.send(Work::Speak(id, order, job));
    }
    fn made(&mut self, id: Id, order: u64, result: Result<(), String>) {
        let Some(r) = self.reading(id).filter(|r| r.making == Some(order)) else { return };
        r.making = None;
        if let Err(problem) = result {
            self.audio.with(|m| m.stop(id));
            return self.ended(id, Event::Failed(id, problem));
        }
        // Forget the beginning of very long texts; jumping back there makes the sound again.
        while r.pieces.len() > 1 && r.pieces.iter().map(|p| p.track.bytes()).sum::<usize>() > KEPT_SOUND {
            r.pieces.remove(0);
        }
    }
    fn extend(&mut self, id: Id, document: Arc<Document>, words: Range<usize>) -> bool {
        let Some(r) = self.reading(id) else {
            // It may still be waiting for its turn, in which case it simply reads the longer text.
            return self.waiting.iter_mut().find(|w| w.0 == id).map(|w| { w.1.document = document; w.1.words.end = words.end }).is_some();
        };
        if r.next_word() < r.request.words.end {
            // Not all of the shorter text has been ordered yet; the rest follows from the longer one.
            r.request.document = document;
            r.request.words.end = words.end;
            return true;
        }
        if !self.audio.with(|m| m.keep_open(id)) {
            return false;
        }
        let Some(r) = self.reading(id) else { return false };
        r.request.document = document;
        r.request.words.end = words.end;
        // Skip or repeat nothing: go on exactly where the new words begin.
        if words.start > r.next_word() {
            r.pieces.last_mut().expect("something was read").words.end = words.start;
        }
        self.make_next(id);
        true
    }
    fn jump(&mut self, id: Id, word: usize, jump: u32, paused: bool) {
        let Some(r) = self.reading(id) else { return };
        let word = word.clamp(r.request.words.start, r.request.words.end - 1);
        (r.jump, r.paused) = (jump, paused);
        let end = r.request.words.end;
        // Sound that already exists is used from the exact word on.
        if let Some((index, sample)) = r.pieces.iter().enumerate().find_map(|(i, p)| p.words.contains(&word).then(|| p.track.start_of(word).map(|s| (i, s))).flatten()) {
            let tracks: Vec<_> = r.pieces[index..].iter().map(|p| (p.track.clone(), p.words.end == end)).collect();
            self.audio.with(|m| m.jump(id, jump, tracks, sample, paused));
            return;
        }
        r.cancelled.store(true, Ordering::Relaxed);
        r.cancelled = Arc::default();
        r.making = None;
        r.pieces = vec![Piece { words: word..word, track: Track::new(1) }];
        self.audio.with(|m| m.jump(id, jump, Vec::new(), 0, paused));
        self.make_next(id);
    }
    fn stop_readings(&mut self, which: impl Fn(Purpose) -> bool) {
        let ids: Vec<Id> = self.readings.iter().filter(|r| which(r.request.purpose)).map(|r| r.id).collect();
        self.stop_where(|id| ids.contains(&id), true);
    }
    /// Stops readings at once, whether they are being spoken or still waiting.
    fn stop_where(&mut self, which: impl Fn(Id) -> bool, notify: bool) {
        let mut ended: Vec<Id> = self.waiting.extract_if(.., |w| which(w.0)).map(|w| w.0).collect();
        for r in self.readings.extract_if(.., |r| which(r.id)) {
            r.cancelled.store(true, Ordering::Relaxed);
            self.audio.with(|m| m.stop(r.id));
            ended.push(r.id);
            Self::keep(&mut self.kept, r);
        }
        if notify {
            ended.into_iter().for_each(|id| (self.notify)(Event::Finished(id)));
        }
    }
    /// Remembers finished sound of a text read in the window, as long as it starts at the beginning.
    fn keep(kept: &mut Option<(Request, Vec<Piece>)>, r: Reading) {
        let mut pieces = r.pieces;
        pieces.retain(|p| p.track.is_complete() && !p.words.is_empty());
        if r.request.purpose == Purpose::Reader && pieces.first().is_some_and(|p| p.words.start == r.request.words.start) {
            *kept = Some((r.request, pieces));
        }
    }
    /// A reading ended by itself.
    fn ended(&mut self, id: Id, event: Event) {
        if let Some(index) = self.readings.iter().position(|r| r.id == id) {
            let r = self.readings.remove(index);
            Self::keep(&mut self.kept, r);
            (self.notify)(event);
        }
        self.start_waiting();
    }
    /// Starts the next waiting line if there is room for it.
    fn start_waiting(&mut self) {
        let busy = self.readings.iter().filter(|r| r.request.purpose != Purpose::Sample).count();
        if self.waiting.first().is_some_and(|(_, next)| busy == 0 || next.mode == SpeechMode::Overlap && busy < next.max_overlap) {
            let (id, request) = self.waiting.remove(0);
            self.begin(id, request);
        }
    }
}

/// Words from `from` to the end of the sentence that makes the piece at least `size` letters long.
fn piece(document: &Document, from: usize, end: usize, size: u32) -> Range<usize> {
    let start = document.words[from].spoken.start;
    let mut to = from;
    while to < end {
        to = document.sentence_words(to).end.max(to + 1);
        if to < document.words.len() && document.words[to].spoken.start - start >= size {
            break;
        }
    }
    from..to.min(end)
}

/// The voice thread: turns text into sound, one piece after the other.
fn make_speech(orders: &mpsc::Receiver<Work>, messages: &mpsc::Sender<Message>) {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    let mut synthesizer = Synthesizer::default();
    while let Ok(work) = orders.recv() {
        match work {
            Work::Speak(id, order, job) => {
                let result = if job.cancelled.load(Ordering::Relaxed) { Ok(()) } else { synthesizer.run(&job) };
                job.track.finish();
                let _ = messages.send(Message::Made(id, order, result));
            }
            Work::Prepare(voice) => {
                // Natural voices load themselves only when they speak for the first time, so one word is made in silence.
                let document = Arc::new(gtr_core::speech_text::prepare("Ready.", false));
                let _ = synthesizer.run(&Job { words: 0..1, document, rate: 0, track: Track::new(natural_rate(&voice)), voice, cancelled: Arc::default() });
            }
            Work::Unload => synthesizer.unload(),
        }
    }
}
