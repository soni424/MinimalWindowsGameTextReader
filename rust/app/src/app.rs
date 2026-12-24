//! The state of the app and everything that can happen to it.
//!
//! Nothing here touches a window. What a window has to do is collected in `effects` and carried out by the shell after
//! the change is complete, so a message sent by Windows can never arrive in the middle of one.
#![forbid(unsafe_code)]
use crate::{
    audio::Output,
    desktop::{self, Target},
    log,
    eyes::{Capture, Eyes, Report, Treatment, WatchRequest, Watching},
    speech::{Event, Id as SpeechId, Purpose, Request, Speech},
    ui::{edit::Editor, rich::{Picture, Preview}, text::Font},
    voice::{self, VoiceInfo},
};
use gtr_core::{
    auto_read::Say,
    corrector::Rule,
    geometry::{Area, Monitor, Rect},
    hotkey::{self, Hotkey},
    markdown,
    pixels::Frame,
    settings::{unique_name, AutoSpeed, Extraction, Profile, Settings, SpeechMode, Store, ACTIONS},
    speech_text::{looks_like_markdown, prepare, Document},
};
use std::{ops::Range, path::{Path, PathBuf}, rc::Rc, sync::Arc, time::{Duration, Instant}};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Reader,
    Corrections,
    Voice,
    Settings,
}
impl Page {
    pub const ALL: [Page; 4] = [Page::Reader, Page::Corrections, Page::Voice, Page::Settings];
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Edit,
    Preview,
}

/// What a window has to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Let the owner draw or change the box of the current profile.
    EditArea(Option<Rect>),
    SelectSnippet,
    /// Read a part of the screen, keeping our own windows out of the picture.
    ReadScreen(u64, Rect),
    ShowMain,
    HideMain,
    SetCompact(bool),
    ApplyHotkeys,
    ApplyTheme,
    SetStartup(bool),
    OpenAddress(String),
    OpenFolder(PathBuf),
    ChooseImport,
    LoadPictures,
    /// Show a short message over the game.
    Notice(String, Mood),
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Calm,
    Good,
    Problem,
}
/// What the app is doing, in one word for the status display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    Idle,
    Capturing,
    Preparing,
    Reading,
    Paused,
    /// Auto-Read is on and waits for new text.
    Watching,
    /// Auto-Read is on but the game is not in front.
    AwaitingGame,
}

pub struct Reading {
    pub id: SpeechId,
    pub document: Arc<Document>,
    pub purpose: Purpose,
    pub started: bool,
    pub paused: bool,
    /// The word being spoken, once the voice has reported one.
    pub word: Option<usize>,
    jumps: u32,
    automatic: bool,
}
pub struct AutoRead {
    pub session: u64,
    pub state: Watching,
    /// File name of the program being watched.
    pub program: String,
}
pub struct Toast {
    pub text: String,
    pub undo: Option<Undo>,
    pub until: Instant,
}
/// How to take back a deletion.
pub enum Undo {
    Rule(Rule, usize, bool),
    Term(String, usize, bool),
    Profile(Box<Profile>, usize),
    Text(String, bool),
}

pub enum Dialog {
    /// Name a new profile, or rename the current one.
    Name { rename: bool, text: String, problem: String },
    Rule(RuleDraft),
    Pictures,
}
#[derive(Clone, Default)]
pub struct RuleDraft {
    pub rule: Rule,
    /// Only for the current profile.
    pub own: bool,
    /// The rule being changed: its position and whether it belongs to the profile.
    pub existing: Option<(usize, bool)>,
    /// Replace this part of the text as well.
    pub place: Option<Range<usize>>,
}

pub struct App {
    pub settings: Settings,
    pub store: Store,
    save_at: Option<Instant>,
    pub speech: Speech,
    pub eyes: Eyes,
    pub voices: Vec<VoiceInfo>,
    pub voices_loaded: bool,
    /// The chosen voice is in memory. Natural voices need about 70 MB, so an unused one is let go after a while.
    voice_ready: bool,
    voice_used: Instant,
    /// Started by Windows: load the voice when it is first needed.
    pub quiet_start: bool,
    /// The main window has the keyboard.
    pub active: bool,

    pub page: Page,
    pub tab: Tab,
    pub editor: Editor,
    pub preview: Preview,
    /// The word under the last right click in the preview.
    pub menu_word: Option<usize>,
    markdown: bool,
    /// The text as it would be spoken, for the current contents.
    document: Option<Arc<Document>>,
    preview_ready: bool,

    pub reading: Option<Reading>,
    pub capture: Option<Capture>,
    /// The picture that was read last, for display.
    pub captured_at: Option<Instant>,
    capturing: Option<u64>,
    numbers: u64,
    pub auto: Option<AutoRead>,
    pub message: (String, Mood),

    pub dialog: Option<Dialog>,
    pub toast: Option<Toast>,
    pub compact: bool,
    pub search: String,
    pub new_term: String,
    /// The shortcut being recorded.
    pub recording: Option<usize>,
    /// Why a shortcut does not work, per action.
    pub hotkey_problems: [String; ACTIONS.len()],
    /// The shortcut that was changed last and its previous keys, in case the new ones are refused.
    replaced_hotkey: Option<(usize, String)>,
    /// There is an icon beside the clock.
    pub tray: bool,
    /// Another copy of the app that starts with Windows instead of this one.
    pub other_startup: Option<String>,
    /// The game that was in front last.
    pub game: Option<String>,
    /// The connected screens, as of the last change.
    monitors: Vec<Monitor>,
    pub effects: Vec<Effect>,
    pub no_integrations: bool,
}

/// How long an unused voice stays in memory.
const VOICE_REST: Duration = Duration::from_secs(600);

/// Turns byte positions of a text into UTF-16 positions.
fn units(text: &str, byte: usize) -> u32 {
    text[..byte].encode_utf16().count() as u32
}

impl App {
    pub fn new(settings_file: PathBuf, older: &[PathBuf], output: Output, no_integrations: bool, on_speech: impl Fn(Event) + Send + 'static, on_eyes: impl Fn(Report) + Send + 'static) -> App {
        let (store, settings, problem) = Store::open(settings_file, older);
        let editor = Editor::new(Font::sized(settings.text_size as f32));
        let mut app = App {
            store,
            save_at: None,
            speech: Speech::new(output, on_speech),
            eyes: Eyes::new(on_eyes),
            voices: Vec::new(),
            voices_loaded: false,
            voice_ready: false,
            voice_used: Instant::now(),
            quiet_start: false,
            active: false,
            page: Page::Reader,
            tab: Tab::Edit,
            editor,
            preview: Preview::default(),
            menu_word: None,
            markdown: false,
            document: None,
            preview_ready: false,
            reading: None,
            capture: None,
            captured_at: None,
            capturing: None,
            numbers: 0,
            auto: None,
            message: problem.map_or_else(|| ("Ready".into(), Mood::Calm), |p| (p, Mood::Problem)),
            dialog: None,
            toast: None,
            compact: false,
            search: String::new(),
            new_term: String::new(),
            recording: None,
            hotkey_problems: Default::default(),
            replaced_hotkey: None,
            tray: false,
            other_startup: None,
            game: None,
            monitors: desktop::monitors(),
            effects: Vec::new(),
            no_integrations,
            settings,
        };
        app.treat();
        app
    }
    fn number(&mut self) -> u64 {
        self.numbers += 1;
        self.numbers
    }
    pub fn say_status(&mut self, text: impl Into<String>, mood: Mood) {
        self.message = (text.into(), mood);
    }
    pub fn activity(&self) -> Activity {
        match (&self.reading, &self.auto) {
            _ if self.capturing.is_some() => Activity::Capturing,
            (Some(r), _) if r.paused => Activity::Paused,
            (Some(r), _) if r.started => Activity::Reading,
            (Some(_), _) => Activity::Preparing,
            (None, Some(a)) if a.state == Watching::Active => Activity::Watching,
            (None, Some(_)) => Activity::AwaitingGame,
            (None, None) => Activity::Idle,
        }
    }

    // ---- settings ----

    /// Saves soon. Several quick changes, such as moving a slider, are saved together.
    pub fn changed(&mut self) {
        self.save_at = Some(Instant::now() + Duration::from_millis(400));
    }
    pub fn save_now(&mut self) {
        self.save_at = None;
        if let Err(problem) = self.store.save(&self.settings) {
            self.say_status(problem, Mood::Problem);
        }
    }
    /// Does what is due and returns when to call again.
    pub fn tick(&mut self) -> Option<Duration> {
        let now = Instant::now();
        if self.save_at.is_some_and(|t| t <= now) {
            self.save_now();
        }
        if self.toast.as_ref().is_some_and(|t| t.until <= now) {
            self.toast = None;
        }
        if self.reading.is_some() || self.auto.is_some() || self.active {
            self.voice_used = now;
        } else if self.voice_ready && now >= self.voice_used + VOICE_REST {
            self.voice_ready = false;
            self.speech.unload();
            log::note("The voice was unloaded");
        }
        let rest = self.voice_ready.then_some(self.voice_used + VOICE_REST);
        [self.save_at, self.toast.as_ref().map(|t| t.until), rest].into_iter().flatten().min().map(|t| t.saturating_duration_since(now))
    }
    /// Passes the current text treatment to the capture thread.
    pub fn treat(&mut self) {
        let s = &self.settings;
        self.eyes.treat(Treatment { enhanced: s.current_extraction() == Extraction::Enhanced, correct: s.correct, strength: s.strength, rules: s.active_rules(), protected: s.active_terms() });
    }
    pub fn set_extraction(&mut self, extraction: Extraction) {
        self.settings.extraction = extraction;
        self.settings.profile_mut().extraction = Some(extraction);
        self.treat();
        self.changed();
    }
    pub fn set_auto_speed(&mut self, speed: AutoSpeed) {
        self.settings.auto_speed = speed;
        self.settings.profile_mut().auto_speed = Some(speed);
        self.eyes.set_speed(speed);
        self.changed();
    }
    pub fn set_text_size(&mut self, size: f64) {
        let size = size.clamp(10.0, 36.0);
        if size != self.settings.text_size {
            self.settings.text_size = size;
            self.editor.set_font(Font::sized(size as f32));
            self.say_status(format!("Text size {size}. Ctrl+0 resets it."), Mood::Calm);
            self.changed();
        }
    }
    pub fn voices_found(&mut self, voices: Vec<VoiceInfo>) {
        self.voices = voices;
        self.voices_loaded = true;
        match voice::find(&self.voices, &self.settings.voice) {
            Some(v) => self.settings.voice = v.id.clone(),
            None if self.settings.voice.is_empty() => {
                // A natural voice in the owner's language is the best first choice.
                let best = self.voices.iter().find(|v| v.is_natural()).or(self.voices.first()).map(|v| v.id.clone());
                self.settings.voice = best.unwrap_or_default();
                self.changed();
            }
            None => self.say_status("The voice you used before is not installed any more. Pick another one under Voice.", Mood::Problem),
        }
        if !self.quiet_start {
            self.wake_voice();
        }
    }
    /// Loads the voice before it is needed, so the first words come without a wait.
    pub fn wake_voice(&mut self) {
        self.voice_used = Instant::now();
        if !self.voice_ready && !self.settings.voice.is_empty() {
            self.voice_ready = true;
            self.speech.prepare(&self.settings.voice);
        }
    }
    pub fn voice_name(&self) -> String {
        voice::find(&self.voices, &self.settings.voice).map_or_else(|| if self.voices_loaded { "Choose a voice".into() } else { "Loading voices…".into() }, |v| short_voice_name(&v.name))
    }
    pub fn set_voice(&mut self, id: String) {
        self.settings.voice = id;
        self.voice_ready = false;
        self.wake_voice();
        self.changed();
    }
    pub fn set_volume(&mut self, volume: f64) {
        self.settings.volume = volume;
        self.speech.set_volume(volume);
        self.changed();
    }
    pub fn import(&mut self, from: &Path) {
        match self.store.import(from) {
            Ok(settings) => {
                self.stop();
                self.settings = settings;
                self.editor.set_font(Font::sized(self.settings.text_size as f32));
                self.treat();
                let voices = std::mem::take(&mut self.voices);
                self.voices_found(voices);
                self.effects.extend([Effect::ApplyTheme, Effect::ApplyHotkeys]);
                self.say_status("Settings imported. The previous ones were kept as a backup.", Mood::Good);
            }
            Err(problem) => self.say_status(problem, Mood::Problem),
        }
    }

    // ---- profiles ----

    pub fn select_profile(&mut self, id: &str) {
        if self.settings.selected != id && self.settings.profiles.iter().any(|p| p.id == id) {
            self.stop_auto();
            self.settings.selected = id.into();
            self.treat();
            self.changed();
        }
    }
    pub fn finish_name(&mut self) {
        let Some(Dialog::Name { rename, text, problem }) = &mut self.dialog else { return };
        let ignore = rename.then_some(self.settings.selected.as_str());
        if let Err(p) = self.settings.check_name(text, ignore) {
            *problem = p;
            return;
        }
        let (rename, name) = (*rename, text.trim().to_string());
        self.dialog = None;
        if rename {
            self.settings.profile_mut().name = name;
        } else {
            let taken = |id: &str| self.settings.profiles.iter().any(|p| p.id == id);
            let id = (0..).map(|n| format!("p{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()) + n)).find(|id| !taken(id)).expect("some id is free");
            self.settings.profiles.push(Profile::new(id.clone(), name));
            self.select_profile(&id);
            self.say_status("Profile created. Set its box next.", Mood::Good);
        }
        self.changed();
    }
    /// Makes the profile belong to a game, or to none. A running Auto-Read starts again, because it may wait for another.
    pub fn link_game(&mut self, game: Option<String>) {
        self.settings.profile_mut().game = game;
        self.changed();
        if self.auto.is_some() {
            self.stop_auto();
            self.start_auto();
        }
    }
    pub fn delete_profile(&mut self) {
        if self.settings.profiles.len() < 2 {
            return;
        }
        self.stop_auto();
        let index = self.settings.profiles.iter().position(|p| p.id == self.settings.selected).unwrap_or(0);
        let profile = self.settings.profiles.remove(index);
        self.settings.selected = self.settings.profiles[index.min(self.settings.profiles.len() - 1)].id.clone();
        self.offer_undo(format!("“{}” was deleted.", profile.name), Undo::Profile(Box::new(profile), index));
        self.treat();
        self.changed();
    }
    fn offer_undo(&mut self, text: String, undo: Undo) {
        self.toast = Some(Toast { text, undo: Some(undo), until: Instant::now() + Duration::from_secs(9) });
    }
    pub fn undo(&mut self) {
        let Some(undo) = self.toast.take().and_then(|t| t.undo) else { return };
        match undo {
            Undo::Rule(rule, at, own) => {
                let list = self.rules_mut(own);
                list.insert(at.min(list.len()), rule);
            }
            Undo::Term(term, at, own) => {
                let list = self.terms_mut(own);
                list.insert(at.min(list.len()), term);
            }
            Undo::Profile(mut profile, at) => {
                profile.name = unique_name(&profile.name, &self.settings.profiles);
                self.settings.selected = profile.id.clone();
                self.settings.profiles.insert(at.min(self.settings.profiles.len()), *profile);
            }
            Undo::Text(text, markdown) => return self.set_text(&text, markdown),
        }
        self.treat();
        self.changed();
    }
    /// Another window came to the front.
    pub fn front_changed(&mut self) {
        let Some(target) = Target::foreground() else { return };
        let Some(program) = target.program() else { return };
        if ["explorer.exe", "searchhost.exe", "shellexperiencehost.exe", "startmenuexperiencehost.exe", "taskmgr.exe", "applicationframehost.exe", "lockapp.exe"].contains(&program.to_ascii_lowercase().as_str()) {
            return;
        }
        // A known game, or a window that fills a screen as games do.
        let known = self.settings.profiles.iter().any(|p| p.game.as_ref().is_some_and(|g| g.eq_ignore_ascii_case(&program)));
        let fills = target.bounds().is_some_and(|b| self.monitors.iter().any(|m| b.covers(&m.bounds)));
        if known || fills {
            self.wake_voice();
        }
        self.game = Some(program);
    }
    /// Uses the profile of the game in front, if there is one and Auto-Read is not busy with another.
    fn follow_game(&mut self) {
        if !self.settings.switch_by_game || self.auto.is_some() {
            return;
        }
        let Some(program) = Target::foreground().and_then(|t| t.program()) else { return };
        let same = |p: &Profile| p.game.as_ref().is_some_and(|g| g.eq_ignore_ascii_case(&program));
        if same(self.settings.profile()) {
            return;
        }
        if let Some(id) = self.settings.profiles.iter().find(|p| same(p)).map(|p| p.id.clone()) {
            self.select_profile(&id);
            let name = self.settings.profile().name.clone();
            self.say_status(format!("Switched to “{name}”."), Mood::Calm);
        }
    }

    // ---- rules and terms ----

    pub fn rules_mut(&mut self, own: bool) -> &mut Vec<Rule> {
        if own { &mut self.settings.profile_mut().rules } else { &mut self.settings.rules }
    }
    pub fn terms_mut(&mut self, own: bool) -> &mut Vec<String> {
        if own { &mut self.settings.profile_mut().protected } else { &mut self.settings.protected }
    }
    pub fn delete_rule(&mut self, at: usize, own: bool) {
        let list = self.rules_mut(own);
        if at < list.len() {
            let rule = list.remove(at);
            self.offer_undo(format!("Rule “{}” was deleted.", rule.original), Undo::Rule(rule, at, own));
            self.treat();
            self.changed();
        }
    }
    pub fn delete_term(&mut self, at: usize, own: bool) {
        let list = self.terms_mut(own);
        if at < list.len() {
            let term = list.remove(at);
            self.offer_undo(format!("“{term}” is no longer protected."), Undo::Term(term, at, own));
            self.treat();
            self.changed();
        }
    }
    pub fn add_term(&mut self) {
        let term = self.new_term.trim().to_string();
        if term.is_empty() {
            return;
        }
        if self.settings.active_terms().iter().any(|t| t.to_lowercase() == term.to_lowercase()) {
            return self.say_status(format!("“{term}” is already protected."), Mood::Calm);
        }
        self.settings.protected.push(term);
        self.new_term.clear();
        self.treat();
        self.changed();
    }
    /// What is wrong with a rule, if anything.
    pub fn rule_problem(&self, draft: &RuleDraft) -> Option<&'static str> {
        let all = |own: bool| (if own { &self.settings.profile().rules } else { &self.settings.rules }).iter().enumerate().filter(move |(i, _)| draft.existing != Some((*i, own))).map(|r| r.1);
        if draft.rule.original.trim().is_empty() {
            return Some("");
        }
        if all(false).chain(all(true)).any(|r| gtr_core::settings::same_rule(r, &draft.rule)) {
            return Some("There is already a rule for this text.");
        }
        if draft.rule.original.trim() == draft.rule.replacement {
            return Some("This would replace the text with itself.");
        }
        None
    }
    /// Notes about how a saved rule works together with others.
    pub fn rule_note(&self, rule: &Rule) -> Option<String> {
        let rules = self.settings.active_rules();
        if !rule.enabled {
            return None;
        }
        if let Some(other) = rules.iter().filter(|r| r.enabled && *r != rule).find(|r| r.original.to_lowercase() == rule.replacement.to_lowercase() && !rule.replacement.is_empty()) {
            return Some(format!("Its result is changed again to “{}” by another rule", other.replacement));
        }
        self.settings.active_terms().iter().any(|t| t.to_lowercase() == rule.original.to_lowercase()).then(|| "This term is protected; your rule still applies".into())
    }
    pub fn finish_rule(&mut self) {
        let Some(Dialog::Rule(draft)) = &self.dialog else { return };
        if self.rule_problem(draft).is_some() {
            return;
        }
        let mut draft = draft.clone();
        self.dialog = None;
        draft.rule.original = draft.rule.original.trim().into();
        if let Some((at, own)) = draft.existing {
            if own == draft.own {
                self.rules_mut(own)[at] = draft.rule.clone();
            } else {
                self.rules_mut(own).remove(at);
                self.rules_mut(draft.own).push(draft.rule.clone());
            }
        } else {
            self.rules_mut(draft.own).push(draft.rule.clone());
        }
        if let Some(place) = draft.place.filter(|p| p.end <= self.editor.len()) {
            self.editor.replace(place, &draft.rule.replacement);
            self.text_edited();
        }
        self.treat();
        self.changed();
    }
    pub fn rule_from_selection(&mut self, replace: bool) {
        let place = self.editor.selection();
        let original = self.editor.selected_text().trim().to_string();
        if original.is_empty() {
            return;
        }
        // Change the existing rule for this word instead of adding a second one.
        let find = |rules: &[Rule]| rules.iter().position(|r| r.whole_word && if r.case_sensitive { r.original == original } else { r.original.to_lowercase() == original.to_lowercase() });
        let existing = find(&self.settings.profile().rules).map(|i| (i, true)).or(find(&self.settings.rules).map(|i| (i, false)));
        let rule = existing.map_or_else(|| Rule { original: original.clone(), ..Default::default() }, |(i, own)| self.rules_mut(own)[i].clone());
        self.dialog = Some(Dialog::Rule(RuleDraft { rule, own: existing.is_some_and(|e| e.1), existing, place: replace.then_some(place) }));
    }

    // ---- text ----

    pub fn text_is_empty(&self) -> bool {
        self.editor.is_empty()
    }
    /// Shows a new text and forgets everything that belonged to the old one.
    pub fn set_text(&mut self, text: &str, markdown: bool) {
        self.end_reading();
        self.replace_text(text, markdown);
        self.capture = None;
    }
    fn replace_text(&mut self, text: &str, markdown: bool) {
        self.editor.set_text(text);
        (self.markdown, self.document, self.preview_ready) = (markdown, None, false);
        self.tab = if markdown { Tab::Preview } else { Tab::Edit };
        self.refresh_preview();
    }
    /// The owner changed the text by hand.
    pub fn text_edited(&mut self) {
        self.end_reading();
        (self.document, self.preview_ready, self.capture) = (None, false, None);
        self.markdown = false;
    }
    pub fn text_pasted(&mut self) {
        if looks_like_markdown(&self.editor.text()) {
            self.show_tab(Tab::Preview);
        }
    }
    pub fn show_tab(&mut self, tab: Tab) {
        self.tab = tab;
        if tab == Tab::Preview && !self.markdown {
            (self.markdown, self.document, self.preview_ready) = (true, None, false);
        }
        self.refresh_preview();
    }
    fn refresh_preview(&mut self) {
        if self.tab == Tab::Preview && !self.preview_ready {
            let document = self.document();
            self.preview.set(markdown::parse(&document.source, &document));
            self.preview_ready = true;
        }
        self.mark_word();
    }
    /// The prepared text; made when it is first needed.
    pub fn document(&mut self) -> Arc<Document> {
        let (editor, markdown) = (&self.editor, self.markdown);
        self.document.get_or_insert_with(|| Arc::new(prepare(&editor.text(), markdown))).clone()
    }
    pub fn known_document(&self) -> Option<&Arc<Document>> {
        self.document.as_ref()
    }
    pub fn clear(&mut self) {
        let (text, markdown) = (self.editor.text(), self.markdown);
        self.capturing = None;
        self.set_text("", false);
        if !text.trim().is_empty() {
            self.offer_undo("Text cleared.".into(), Undo::Text(text, markdown));
        }
        self.say_status("Ready", Mood::Calm);
    }
    pub fn copy_text(&mut self) {
        let text = self.editor.text();
        if crate::clipboard::write(&text) {
            self.say_status(format!("Copied {} characters.", grouped(text.chars().count())), Mood::Good);
        } else {
            self.say_status("The clipboard is in use by another program. Try again.", Mood::Problem);
        }
    }
    pub fn open_file(&mut self, path: &Path) {
        let kind = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !["txt", "text", "md", "markdown"].contains(&kind.as_str()) {
            return self.say_status("Only .txt and .md files can be opened here.", Mood::Problem);
        }
        if std::fs::metadata(path).is_ok_and(|m| m.len() > 5_000_000) {
            return self.say_status("This file is larger than 5 MB.", Mood::Problem);
        }
        match std::fs::read(path) {
            Ok(bytes) => {
                let text = decode(&bytes);
                let markdown = kind.starts_with('m') || looks_like_markdown(&text);
                self.page = Page::Reader;
                self.set_text(&text, markdown);
                self.say_status(format!("Opened “{}”.", path.file_name().unwrap_or_default().to_string_lossy()), Mood::Good);
            }
            Err(e) => self.say_status(format!("The file could not be opened: {e}"), Mood::Problem),
        }
    }
    /// Accepts or dismisses a suggested correction, or takes back a correction that was made.
    pub fn review(&mut self, change: impl FnOnce(&mut gtr_core::corrector::Correction) -> bool) {
        let Some(mut capture) = self.capture.take() else { return };
        if change(&mut capture.correction) && capture.correction.text != self.editor.text() {
            self.end_reading();
            self.replace_text(&capture.correction.text, false);
        }
        self.capture = Some(capture);
    }

    // ---- reading aloud ----

    fn request(&self, document: Arc<Document>, words: Range<usize>, purpose: Purpose) -> Request {
        let s = &self.settings;
        let speed = if purpose == Purpose::Reader || purpose == Purpose::Capture && s.speed_for_captures { s.reader_rate } else { 1.0 };
        let volume = if purpose == Purpose::Sample { s.volume.min(60.0) } else { s.volume };
        Request { document, words, voice: s.voice.clone(), rate: s.rate, volume, speed, purpose, mode: s.speech_mode, max_overlap: s.max_overlap }
    }
    fn begin(&mut self, request: Request, automatic: bool) {
        let (document, purpose) = (request.document.clone(), request.purpose);
        self.voice_ready = true;
        let id = self.speech.say(request);
        self.reading = Some(Reading { id, document, purpose, started: false, paused: false, word: None, jumps: 0, automatic });
        self.mark_word();
    }
    pub fn play_pause(&mut self) {
        match &mut self.reading {
            Some(r) => {
                r.paused = !r.paused;
                self.speech.pause(r.id, r.paused);
            }
            None => self.read_from(0),
        }
    }
    pub fn read_again(&mut self) {
        self.speech.stop_all();
        self.reading = None;
        self.read_from(0);
    }
    /// Reads the text in the window from a word on.
    pub fn read_from(&mut self, word: usize) {
        let document = self.document();
        if document.words.is_empty() {
            return self.say_status("There is nothing to read yet. Capture, type or paste some text.", Mood::Calm);
        }
        let current = self.reading.as_ref().is_some_and(|r| Arc::ptr_eq(&r.document, &document) && r.purpose == Purpose::Reader);
        if !current {
            let words = 0..document.words.len();
            let request = self.request(document.clone(), words, Purpose::Reader);
            self.begin(request, false);
        }
        if word > 0 || current {
            self.jump(word, false);
        }
        self.say_status("Reading", Mood::Calm);
    }
    fn jump(&mut self, word: usize, paused: bool) {
        if let Some(r) = &mut self.reading {
            r.jumps += 1;
            (r.word, r.paused) = (Some(word), paused);
            self.speech.jump(r.id, word, r.jumps, paused);
            self.mark_word();
        }
    }
    /// A double click at a position of the source text: read from there.
    pub fn read_at(&mut self, position: u32) {
        let document = self.document();
        let word = document.word_at(position);
        if word < document.words.len() {
            self.read_from(word);
        }
    }
    /// The sentence being read and the number of sentences.
    pub fn sentence(&self) -> Option<(usize, usize)> {
        let r = self.reading.as_ref()?;
        let word = r.document.words.get(r.word?)?;
        Some((r.document.sentence_at(word.source.start), r.document.sentences.len()))
    }
    pub fn step_sentence(&mut self, forward: bool) {
        let Some((now, count)) = self.sentence() else { return };
        let r = self.reading.as_ref().expect("a sentence is being read");
        let first_of = |s: usize| r.document.words.partition_point(|w| w.spoken.start < r.document.sentences[s].spoken.start);
        let word = r.word.unwrap_or(0);
        // Going back first returns to the beginning of this sentence, as music players do.
        let target = if forward { now + 1 } else if word > first_of(now) + 2 || now == 0 { now } else { now - 1 };
        if target < count {
            let (to, paused) = (first_of(target), r.paused);
            self.jump(to, paused);
        }
    }
    pub fn set_reader_rate(&mut self, rate: f64) {
        self.settings.reader_rate = (rate.clamp(0.5, 2.0) * 10.0).round() / 10.0;
        if let Some(r) = self.reading.as_ref().filter(|r| r.purpose == Purpose::Reader || self.settings.speed_for_captures) {
            self.speech.set_speed(r.id, self.settings.reader_rate);
        }
        self.changed();
    }
    pub fn sample(&mut self, text: &str) {
        let document = Arc::new(prepare(text, false));
        let words = 0..document.words.len();
        let request = self.request(document, words, Purpose::Sample);
        self.speech.say(request);
    }
    /// Stops the voice but leaves Auto-Read on.
    fn end_reading(&mut self) {
        if let Some(r) = self.reading.take() {
            self.speech.stop(r.id);
        }
        self.mark_word();
    }
    /// Stops everything: voice, captures and Auto-Read.
    pub fn stop(&mut self) {
        self.stop_auto();
        self.capturing = None;
        self.reading = None;
        self.speech.stop_all();
        self.mark_word();
        self.say_status("Stopped", Mood::Calm);
    }
    /// Shows the spoken word in the editor and the preview.
    fn mark_word(&mut self) {
        let span = self.reading.as_ref().and_then(|r| r.document.words.get(r.word?)).map(|w| w.source);
        self.editor.set_mark(span.map(|s| s.start..s.end));
        // A plain capture may be shown as formatted text; the same place in the source is the same word.
        let index = span.zip(self.document.as_ref()).and_then(|(s, d)| Some(d.word_at(s.start)).filter(|i| d.words.get(*i).is_some_and(|w| w.source.start < s.end)));
        self.preview.set_mark(index);
    }
    pub fn on_speech(&mut self, event: Event) {
        let current = |id: SpeechId| self.reading.as_ref().is_some_and(|r| r.id == id);
        match event {
            Event::Started(id) if current(id) => {
                log::note("The voice started");
                self.reading.as_mut().expect("checked").started = true;
                if self.message.1 != Mood::Problem {
                    self.message = ("Reading".into(), Mood::Calm);
                }
            }
            Event::Word { id, jump, word } if current(id) => {
                let r = self.reading.as_mut().expect("checked");
                if r.jumps == jump {
                    r.word = Some(word);
                    self.mark_word();
                }
            }
            Event::Finished(id) if current(id) => {
                self.reading = None;
                self.mark_word();
                self.say_status("Finished", Mood::Calm);
            }
            Event::Failed(id, problem) => {
                if current(id) {
                    self.reading = None;
                    self.mark_word();
                }
                self.say_status(problem, Mood::Problem);
            }
            Event::Problem(problem) => {
                self.reading = None;
                self.mark_word();
                self.say_status(problem, Mood::Problem);
            }
            _ => {}
        }
    }

    // ---- captures ----

    pub fn area(&self) -> Result<Rect, String> {
        self.settings.profile().area.as_ref().ok_or_else(|| "No box is set for this profile yet.".to_string()).and_then(|a| a.resolve(&self.monitors))
    }
    /// Screens were connected, removed or changed.
    pub fn screens_changed(&mut self) {
        self.monitors = desktop::monitors();
        self.eyes.screens_changed();
    }
    pub fn read_box(&mut self) {
        self.follow_game();
        match self.area() {
            Ok(area) => {
                let id = self.number();
                self.capturing = Some(id);
                self.effects.push(Effect::ReadScreen(id, area));
            }
            Err(problem) => self.say_status(problem, Mood::Problem),
        }
    }
    pub fn edit_area(&mut self) {
        self.stop_auto();
        self.effects.push(Effect::EditArea(self.area().ok()));
    }
    pub fn area_chosen(&mut self, area: Rect) {
        self.settings.profile_mut().area = Some(Area::new(area, &self.monitors));
        self.say_status("Box saved.", Mood::Good);
        self.changed();
    }
    pub fn snippet_chosen(&mut self, frame: Frame) {
        let id = self.number();
        self.capturing = Some(id);
        self.eyes.read_frame(id, frame);
    }
    pub fn toggle_auto(&mut self) {
        if self.auto.is_some() {
            self.stop_auto();
            return self.say_status("Auto-Read is off.", Mood::Good);
        }
        self.follow_game();
        if let Err(problem) = self.area() {
            return self.say_status(problem, Mood::Problem);
        }
        self.start_auto();
        let in_game = !self.active && Target::foreground().is_some();
        self.say_status(if in_game { "Auto-Read is on." } else { "Auto-Read is on. Switch to your game." }, Mood::Good);
    }
    fn start_auto(&mut self) {
        let session = self.number();
        let profile = self.settings.profile();
        self.eyes.watch(WatchRequest { session, area: profile.area.clone().expect("checked above"), speed: self.settings.current_auto_speed(), game: profile.game.clone() });
        self.auto = Some(AutoRead { session, state: Watching::Searching, program: String::new() });
    }
    pub fn stop_auto(&mut self) {
        if self.auto.take().is_some() {
            self.eyes.stop_watching();
            if self.reading.as_ref().is_some_and(|r| r.automatic) {
                self.end_reading();
            }
        }
    }
    pub fn on_eyes(&mut self, report: Report) {
        match report {
            Report::Read(id, result) => {
                if self.capturing != Some(id) {
                    return; // cancelled or replaced meanwhile
                }
                self.capturing = None;
                match result {
                    Ok(capture) => self.captured(capture),
                    Err(problem) => self.say_status(problem, Mood::Problem),
                }
            }
            Report::Line(session, capture, say) => {
                if self.auto.as_ref().is_some_and(|a| a.session == session) {
                    self.line_appeared(capture, say);
                }
            }
            Report::State(session, state) => {
                if let Some(a) = self.auto.as_mut().filter(|a| a.session == session) {
                    a.state = state;
                }
            }
            Report::Found(session, program) => {
                if let Some(a) = self.auto.as_mut().filter(|a| a.session == session) {
                    a.program = program;
                }
            }
            Report::Stopped(session, reason) => {
                if self.auto.as_ref().is_some_and(|a| a.session == session) {
                    self.auto = None;
                    self.say_status(format!("Auto-Read stopped. {reason}"), Mood::Problem);
                }
            }
        }
    }
    fn captured(&mut self, capture: Capture) {
        self.captured_at = Some(Instant::now());
        let text = capture.correction.text.clone();
        if text.trim().is_empty() {
            let hint = if capture.blank { "The picture was a single colour. If the game runs in exclusive fullscreen, switch it to borderless window." } else { "No readable text was found there." };
            return self.say_status(hint, Mood::Problem);
        }
        self.eyes.heard(&text);
        // With overlapping or queued speech the previous line keeps playing; only its display is replaced.
        self.reading = None;
        self.replace_text(&text, false);
        let took = capture.capture_ms + capture.ocr_ms;
        self.capture = Some(capture);
        let document = self.document();
        if document.words.is_empty() {
            return self.say_status("Only signs were found, nothing to read aloud.", Mood::Calm);
        }
        let words = 0..document.words.len();
        let request = self.request(document, words, Purpose::Capture);
        self.begin(request, false);
        self.say_status(format!("Text recognised in {took:.0} ms"), Mood::Calm);
    }
    /// Auto-Read found a new line or more of the current one.
    fn line_appeared(&mut self, capture: Capture, say: Say) {
        log::note(&format!("Auto-Read found {} letters of {}", say.end - say.start, if say.new_line { "a new line" } else { "the same line" }));
        let (from, to) = (units(&say.text, say.start), units(&say.text, say.end));
        let speaking = self.reading.as_ref().filter(|r| r.automatic).map(|r| r.id);
        if self.editor.text() != say.text {
            self.replace_text(&say.text, false);
            self.captured_at = Some(Instant::now());
        }
        self.capture = Some(capture).filter(|c| c.correction.text == say.text);
        let document = self.document();
        let words = document.word_at(from)..document.words.partition_point(|w| w.source.start < to);
        if words.is_empty() {
            return;
        }
        if let (false, Some(id)) = (say.new_line, speaking) {
            if self.speech.extend(id, document.clone(), words.clone()) {
                self.reading.as_mut().expect("it is speaking").document = document;
                return self.mark_word();
            }
        }
        let mut request = self.request(document, words, Purpose::Capture);
        // New dialogue always replaces the old line, or the voice would fall behind the game.
        request.mode = SpeechMode::Replace;
        self.begin(request, true);
    }

    // ---- shortcuts ----

    pub fn action(&mut self, index: usize) {
        self.wake_voice();
        match ACTIONS.get(index).map(|a| a.0) {
            Some("fixed") => self.read_box(),
            Some("snippet") => self.effects.push(Effect::SelectSnippet),
            Some("read_again") => self.read_again(),
            Some("auto_read") => self.toggle_auto(),
            Some("play_pause") => self.play_pause(),
            Some("stop") => self.stop(),
            _ => {}
        }
    }
    /// A key was pressed while a shortcut is being recorded.
    pub fn record(&mut self, modifiers: u32, key: u32) {
        let Some(index) = self.recording else { return };
        if modifiers == hotkey::SHIFT && !(0x70..=0x87).contains(&key) {
            self.hotkey_problems[index] = "With Shift alone you could no longer type this key. Add Ctrl or Alt.".into();
            return;
        }
        match Hotkey::new(modifiers, key) {
            Ok(hotkey) => {
                let text = hotkey.to_string();
                if let Some(other) = (0..ACTIONS.len()).find(|&i| i != index && self.settings.hotkeys[i] == text) {
                    self.hotkey_problems[index] = format!("{text} is already used for “{}”.", ACTIONS[other].1);
                    return;
                }
                self.recording = None;
                self.set_hotkey(index, text);
            }
            Err(problem) => self.hotkey_problems[index] = problem,
        }
    }
    pub fn set_hotkey(&mut self, index: usize, text: String) {
        self.replaced_hotkey = Some((index, std::mem::replace(&mut self.settings.hotkeys[index], text)));
        self.hotkey_problems[index].clear();
        self.effects.push(Effect::ApplyHotkeys);
        self.changed();
    }
    /// The keys the owner just chose do not work: go back to the ones before. Returns false when there are none.
    pub fn keep_old_hotkey(&mut self, index: usize, problem: &str) -> bool {
        let Some((_, old)) = self.replaced_hotkey.take_if(|r| r.0 == index) else { return false };
        self.hotkey_problems[index] = if old.is_empty() { problem.to_string() } else { format!("{problem} {old} was kept.") };
        self.settings.hotkeys[index] = old;
        self.changed();
        true
    }

    // ---- pictures in the preview ----

    pub fn picture_loaded(&mut self, address: &str, picture: Option<(Vec<u32>, usize, usize)>) {
        let picture = picture.map_or(Picture::Failed, |p| Picture::Ready(Rc::new(p)));
        for i in 0..self.preview.image_count() {
            if self.preview.image_address(i) == Some(address) {
                self.preview.set_picture(i, picture.clone());
            }
        }
    }
    /// Addresses the owner just agreed to load.
    pub fn pictures_to_load(&mut self) -> Vec<String> {
        let addresses: Vec<String> = (0..self.preview.image_count()).filter(|&i| matches!(self.preview.pictures[i], Picture::Waiting | Picture::Failed)).filter_map(|i| self.preview.image_address(i).map(String::from)).collect();
        for i in 0..self.preview.image_count() {
            if matches!(self.preview.pictures[i], Picture::Waiting | Picture::Failed) {
                self.preview.set_picture(i, Picture::Loading);
            }
        }
        addresses
    }
    pub fn has_unloaded_pictures(&self) -> bool {
        self.preview.pictures.iter().any(|p| matches!(p, Picture::Waiting))
    }
}

/// "Microsoft Ava (Natural HD) - English (United States)" as "Ava (Natural HD)".
pub fn short_voice_name(name: &str) -> String {
    let name = name.strip_prefix("Microsoft ").unwrap_or(name);
    name.split(" - ").next().unwrap_or(name).replace("(Natural", " (Natural").replace("  ", " ").trim().into()
}
/// 14946 as "14,946".
pub fn grouped(n: usize) -> String {
    let digits = n.to_string();
    digits.chars().enumerate().flat_map(|(i, c)| (i > 0 && (digits.len() - i).is_multiple_of(3)).then_some(',').into_iter().chain([c])).collect()
}
/// Reads the usual text file encodings.
fn decode(bytes: &[u8]) -> String {
    match bytes {
        [0xFF, 0xFE, rest @ ..] => String::from_utf16_lossy(&rest.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>()),
        [0xFE, 0xFF, rest @ ..] => String::from_utf16_lossy(&rest.chunks_exact(2).map(|b| u16::from_be_bytes([b[0], b[1]])).collect::<Vec<_>>()),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        // Old files without a mark: Western European letters, if they are not valid UTF-8.
        _ => String::from_utf8(bytes.to_vec()).unwrap_or_else(|_| bytes.iter().map(|b| *b as char).collect()),
    }
}
