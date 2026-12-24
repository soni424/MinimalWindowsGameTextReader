//! The thread that looks at the screen: single captures and Auto-Read.
use crate::{capture::Camera, desktop::{self, Target}, ocr::Engine};
use gtr_core::{
    auto_read::{Next, Reader, Say},
    corrector::{self, correct, Correction, Rule, Strength},
    geometry::{Area, Monitor, Rect},
    pixels::Frame,
    settings::AutoSpeed,
    watch::Watch,
};
use std::{sync::{mpsc, Arc}, thread, time::{Duration, Instant}};

/// How recognised text is treated.
#[derive(Clone, Debug, Default)]
pub struct Treatment {
    pub enhanced: bool,
    pub correct: bool,
    pub strength: Strength,
    pub rules: Vec<Rule>,
    pub protected: Vec<String>,
}
#[derive(Clone, Debug, Default)]
pub struct Capture {
    pub correction: Correction,
    pub variant: &'static str,
    pub passes: usize,
    pub capture_ms: f32,
    pub ocr_ms: f32,
    /// The picture had no contrast at all, as when a game blocks screen capture.
    pub blank: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Watching {
    /// Waiting for a game window that covers the box.
    Searching,
    /// The game is in front and new text will be read.
    Active,
    /// Another window is in front.
    Paused,
}
#[derive(Clone, Debug)]
pub enum Report {
    Read(u64, Result<Capture, String>),
    /// Auto-Read found something to say. The first number identifies the Auto-Read session.
    Line(u64, Capture, Say),
    State(u64, Watching),
    /// The program that Auto-Read will watch.
    Found(u64, String),
    /// Auto-Read ended by itself.
    Stopped(u64, String),
}
pub struct WatchRequest {
    pub session: u64,
    pub area: Area,
    pub speed: AutoSpeed,
    /// Only watch this program, if the profile belongs to a game.
    pub game: Option<String>,
}
enum Command {
    Treat(Arc<Treatment>),
    ReadScreen(u64, Rect),
    ReadFrame(u64, Frame),
    Watch(WatchRequest),
    Speed(AutoSpeed),
    Heard(String),
    StopWatching,
    ScreensChanged,
}

pub struct Eyes {
    commands: mpsc::Sender<Command>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Eyes {
    /// `notify` is called on the eyes thread; it should only pass the report on.
    pub fn new(notify: impl Fn(Report) + Send + 'static) -> Eyes {
        let (commands, inbox) = mpsc::channel();
        let thread = thread::Builder::new().name("eyes".into()).spawn(move || Worker::new(Box::new(notify)).run(&inbox)).ok();
        Eyes { commands, thread }
    }
    fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }
    pub fn treat(&self, treatment: Treatment) {
        self.send(Command::Treat(Arc::new(treatment)));
    }
    /// Reads part of the screen once. A newer request makes an older one that has not started yet obsolete.
    pub fn read_screen(&self, id: u64, area: Rect) {
        self.send(Command::ReadScreen(id, area));
    }
    pub fn read_frame(&self, id: u64, frame: Frame) {
        self.send(Command::ReadFrame(id, frame));
    }
    pub fn watch(&self, request: WatchRequest) {
        self.send(Command::Watch(request));
    }
    pub fn set_speed(&self, speed: AutoSpeed) {
        self.send(Command::Speed(speed));
    }
    /// Tells Auto-Read about text the owner just heard, so it is not read twice.
    pub fn heard(&self, text: &str) {
        self.send(Command::Heard(text.into()));
    }
    pub fn stop_watching(&self) {
        self.send(Command::StopWatching);
    }
    pub fn screens_changed(&self) {
        self.send(Command::ScreensChanged);
    }
}
impl Drop for Eyes {
    fn drop(&mut self) {
        let (closed, _) = mpsc::channel();
        self.commands = closed; // hanging up ends the thread
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Session {
    request: WatchRequest,
    reader: Reader,
    watch: Watch,
    target: Option<Target>,
    /// A window that may be the game, and since when it has been in front.
    candidate: Option<(Target, Instant)>,
    state: Option<Watching>,
    started: Instant,
    due: Instant,
    errors: u32,
    /// The text recognised last, for a line that is only said after a short wait.
    last: Capture,
}
struct Worker {
    notify: Box<dyn Fn(Report) + Send>,
    engine: Option<Engine>,
    treatment: Arc<Treatment>,
    camera: Camera,
    frame: Frame,
    monitors: Vec<Monitor>,
    session: Option<Session>,
    began: Instant,
    /// Commands taken out of the queue while looking for more urgent ones.
    pending: std::collections::VecDeque<Command>,
}
/// Passing over another window with Alt+Tab must not make it the game.
const DWELL: Duration = Duration::from_millis(700);
/// Without a known game, give up when no suitable window comes to the front in this time.
const SEARCH: Duration = Duration::from_secs(120);

impl Worker {
    fn new(notify: Box<dyn Fn(Report) + Send>) -> Worker {
        Worker { notify, engine: None, treatment: Arc::default(), camera: Camera::default(), frame: Frame::default(), monitors: Vec::new(), session: None, began: Instant::now(), pending: Default::default() }
    }
    fn run(mut self, inbox: &mpsc::Receiver<Command>) {
        unsafe {
            use windows::Win32::System::{Com::*, Threading::*};
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            // The game comes first.
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        }
        // Patterns and the engine are ready before the first capture asks for them.
        corrector::warm_up();
        let _ = self.engine();
        loop {
            let command = match self.pending.pop_front() {
                Some(c) => Some(c),
                None => match &self.session {
                    Some(s) => match inbox.recv_timeout(s.due.saturating_duration_since(Instant::now())) {
                        Ok(c) => Some(c),
                        Err(mpsc::RecvTimeoutError::Timeout) => None,
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    },
                    None => match inbox.recv() {
                        Ok(c) => Some(c),
                        Err(_) => return,
                    },
                },
            };
            match command {
                Some(c) => self.handle(c, inbox),
                None => self.tick(inbox),
            }
        }
    }
    fn engine(&mut self) -> Result<&Engine, String> {
        if self.engine.is_none() {
            self.engine = Some(Engine::new().map_err(|_| "Windows has no text recognition installed. Add a language with “Optical character recognition” under Settings > Time & language > Language.".to_string())?);
        }
        Ok(self.engine.as_ref().expect("just set"))
    }
    fn handle(&mut self, command: Command, inbox: &mpsc::Receiver<Command>) {
        match command {
            Command::Treat(t) => self.treatment = t,
            Command::ReadScreen(id, area) => {
                if self.newer_read_waits(inbox) {
                    return;
                }
                let clock = Instant::now();
                let grabbed = self.camera.capture(&area, &mut self.frame).map_err(|e| format!("The screen could not be read: {}", e.message()));
                let capture_ms = clock.elapsed().as_secs_f32() * 1e3;
                let frame = std::mem::take(&mut self.frame);
                self.read_once(id, grabbed.map(|()| &frame), capture_ms, inbox);
                self.frame = frame;
            }
            Command::ReadFrame(id, frame) => self.read_once(id, Ok(&frame), 0.0, inbox),
            Command::Watch(request) => {
                let now = Instant::now();
                self.monitors = desktop::monitors();
                self.session = Some(Session { reader: Reader::new(request.speed), request, watch: Watch::default(), target: None, candidate: None, state: None, started: now, due: now, errors: 0, last: Capture::default() });
            }
            Command::Speed(speed) => {
                if let Some(s) = &mut self.session {
                    s.reader.set_speed(speed);
                }
            }
            Command::Heard(text) => {
                if let Some(s) = &mut self.session {
                    s.reader.heard(&text);
                }
            }
            Command::StopWatching => {
                self.session = None;
                self.camera.release();
            }
            Command::ScreensChanged => self.monitors = desktop::monitors(),
        }
    }
    /// Whether another single capture is already waiting. Everything taken from the queue stays in order.
    fn newer_read_waits(&mut self, inbox: &mpsc::Receiver<Command>) -> bool {
        self.pending.extend(inbox.try_iter());
        self.pending.iter().any(|c| matches!(c, Command::ReadScreen(..) | Command::ReadFrame(..)))
    }
    fn read_once(&mut self, id: u64, frame: Result<&Frame, String>, capture_ms: f32, inbox: &mpsc::Receiver<Command>) {
        let result = frame.and_then(|f| self.recognize(f, inbox)).map(|(mut c, _)| {
            c.capture_ms = capture_ms;
            c
        });
        (self.notify)(Report::Read(id, result));
    }
    fn recognize(&mut self, frame: &Frame, inbox: &mpsc::Receiver<Command>) -> Result<(Capture, Vec<gtr_core::ocr_text::Line>), String> {
        let clock = Instant::now();
        let treatment = self.treatment.clone();
        self.engine()?;
        // Optional passes are skipped as soon as newer work arrives.
        let pending = std::cell::RefCell::new(std::mem::take(&mut self.pending));
        let stop = || {
            pending.borrow_mut().extend(inbox.try_iter());
            pending.borrow().iter().any(|c| matches!(c, Command::ReadScreen(..) | Command::ReadFrame(..) | Command::StopWatching))
        };
        let reading = self.engine.as_ref().expect("checked above").recognize(frame, treatment.enhanced, stop);
        self.pending = pending.into_inner();
        let reading = reading.map_err(|e| format!("Text recognition failed: {}", e.message()))?;
        let correction = correct(&reading.text, &corrector::Options { enabled: treatment.correct, strength: treatment.strength, rules: &treatment.rules, protected: &treatment.protected });
        let blank = reading.text.is_empty() && frame.luma().contrast() < 3;
        Ok((Capture { correction, variant: reading.variant, passes: reading.passes, ocr_ms: clock.elapsed().as_secs_f32() * 1e3, capture_ms: 0.0, blank }, reading.lines))
    }

    /// One step of Auto-Read.
    fn tick(&mut self, inbox: &mpsc::Receiver<Command>) {
        let Some(mut s) = self.session.take() else { return };
        match self.step(&mut s, inbox) {
            Ok(wait) => {
                s.due = Instant::now() + wait;
                self.session = Some(s);
            }
            Err(reason) => {
                self.camera.release();
                (self.notify)(Report::Stopped(s.request.session, reason));
            }
        }
    }
    fn enter(&self, s: &mut Session, state: Watching) {
        if s.state.replace(state) != Some(state) {
            (self.notify)(Report::State(s.request.session, state));
        }
    }
    /// The game window to watch if it is in front and covers the box.
    fn game_in_front(&self, s: &mut Session, area: &Rect) -> Result<bool, String> {
        let front = Target::foreground();
        if let Some(game) = &s.target {
            if !game.exists() {
                return Err("The game was closed.".into());
            }
            if game.bounds().is_some_and(|b| b.is_valid() && !b.covers(area)) && front.as_ref() == Some(game) {
                return Err("The game window no longer covers the box. Set the box again.".into());
            }
            return Ok(front.as_ref() == Some(game));
        }
        let suitable = front.filter(|t| t.bounds().is_some_and(|b| b.covers(area)) && s.request.game.as_ref().is_none_or(|g| t.program().is_some_and(|p| p.eq_ignore_ascii_case(g))));
        let known = s.request.game.is_some();
        match suitable {
            Some(t) if s.candidate.as_ref().is_none_or(|c| c.0 != t) => s.candidate = Some((t, Instant::now())),
            Some(_) => {}
            None => s.candidate = None,
        }
        s.target = s.candidate.as_ref().filter(|c| known || c.1.elapsed() >= DWELL).map(|c| c.0.clone());
        if let Some(t) = &s.target {
            (self.notify)(Report::Found(s.request.session, t.program().unwrap_or_default()));
        }
        if s.target.is_none() && s.request.game.is_none() && s.started.elapsed() > SEARCH {
            return Err("No game came to the front, so Auto-Read was switched off.".into());
        }
        Ok(s.target.is_some())
    }
    fn step(&mut self, s: &mut Session, inbox: &mpsc::Receiver<Command>) -> Result<Duration, String> {
        let area = s.request.area.resolve(&self.monitors)?;
        if !self.game_in_front(s, &area)? {
            if s.state != Some(Watching::Paused) && s.state != Some(Watching::Searching) {
                s.reader.pause();
                s.watch.reset();
            }
            self.enter(s, if s.target.is_some() { Watching::Paused } else { Watching::Searching });
            return Ok(Duration::from_millis(250));
        }
        self.enter(s, Watching::Active);
        let mut frame = std::mem::take(&mut self.frame);
        let result = self.watch_box(s, &area, &mut frame, inbox);
        self.frame = frame;
        match result {
            Ok(wait) => {
                s.errors = 0;
                Ok(Duration::from_millis(wait))
            }
            Err(problem) => {
                s.errors += 1;
                if s.errors >= 3 { Err(problem) } else { Ok(Duration::from_secs(2 * u64::from(s.errors))) }
            }
        }
    }
    fn watch_box(&mut self, s: &mut Session, area: &Rect, frame: &mut Frame, inbox: &mpsc::Receiver<Command>) -> Result<u64, String> {
        let clock = Instant::now();
        self.camera.capture(area, frame).map_err(|e| format!("The screen could not be read: {}", e.message()))?;
        let capture_ms = clock.elapsed().as_secs_f32() * 1e3;
        let gray = frame.luma();
        let look = s.watch.look(&gray);
        match s.reader.look(self.now(), look) {
            Next::Wait(ms) => Ok(ms),
            Next::Say(say) => {
                (self.notify)(Report::Line(s.request.session, std::mem::take(&mut s.last), say));
                Ok(s.reader.timing().idle)
            }
            Next::Read => {
                let (mut capture, lines) = self.recognize(frame, inbox)?;
                capture.capture_ms = capture_ms;
                // Text that was recognised while the owner switched away belongs to the past; it can be read on return.
                if Target::foreground() != s.target {
                    s.reader.pause();
                    s.watch.reset();
                    return Ok(0);
                }
                s.watch.remember(&gray, &lines);
                match s.reader.read(self.now(), &capture.correction.text) {
                    Some(say) => (self.notify)(Report::Line(s.request.session, capture, say)),
                    None => s.last = capture,
                }
                Ok(s.reader.timing().poll)
            }
        }
    }
    fn now(&self) -> u64 {
        self.began.elapsed().as_millis() as u64
    }
}
