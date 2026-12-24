//! The settings file, shared with the earlier versions of the app.
//!
//! The file keeps their keys, so going back to an older version still works. Keys this version does not know are kept
//! as they are. One bad value falls back to its default without losing the rest. A file that cannot be read at all is
//! never overwritten.
use crate::{corrector::{Rule, Strength}, geometry::{Anchor, Area, Rect}};
use serde_json::{json, Map, Value};
use std::{fs, io, path::{Path, PathBuf}};

/// Written as `settings_version`. Files without it come from the C# or Python versions.
pub const VERSION: u64 = 3;

macro_rules! choices {
    ($(#[$doc:meta])* $name:ident { $first:ident = $first_text:literal, $($item:ident = $text:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub enum $name { #[default] $first, $($item),+ }
        impl $name {
            pub const ALL: &'static [$name] = &[$name::$first, $($name::$item),+];
            pub fn key(self) -> &'static str { match self { $name::$first => $first_text, $($name::$item => $text),+ } }
            fn read(value: Option<&Value>) -> Option<Self> {
                let text = value?.as_str()?.trim().to_ascii_lowercase();
                Self::ALL.iter().copied().find(|v| v.key() == text)
            }
        }
    };
}
choices!(Theme { System = "system", Dark = "dark", Light = "light" });
choices!(/// What a new capture does while another line is being read.
    SpeechMode { Replace = "replace", Queue = "queue", Overlap = "overlap" });
choices!(AutoSpeed { Normal = "normal", Fast = "fast", Instant = "instant" });
choices!(Extraction { Standard = "standard", Enhanced = "enhanced" });

#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub width: i32,
    pub height: i32,
    pub position: Option<(i32, i32)>,
    pub maximized: bool,
}
/// What the owner can do with a global shortcut, in the order shown.
pub const ACTIONS: [(&str, &str, &str); 6] = [
    ("fixed", "Read the box", "Alt+Z"),
    ("snippet", "Select a snippet", "Alt+S"),
    ("read_again", "Read again", ""),
    ("auto_read", "Auto-Read on or off", ""),
    ("play_pause", "Pause or continue", ""),
    ("stop", "Stop reading", ""),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub area: Option<Area>,
    /// File name of the game this profile belongs to, for switching profiles by game.
    pub game: Option<String>,
    pub extraction: Option<Extraction>,
    pub auto_speed: Option<AutoSpeed>,
    pub rules: Vec<Rule>,
    pub protected: Vec<String>,
    other: Map<String, Value>,
}
impl Profile {
    pub fn new(id: String, name: String) -> Self {
        Profile { id, name, ..Default::default() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Theme,
    pub voice: String,
    pub rate: i32,
    pub volume: f64,
    pub text_size: f64,
    pub speech_mode: SpeechMode,
    pub max_overlap: usize,
    pub reader_rate: f64,
    /// Use the reading speed for captured game text as well.
    pub speed_for_captures: bool,
    pub auto_speed: AutoSpeed,
    pub start_with_windows: bool,
    /// Closing the window keeps the app beside the clock.
    pub close_to_tray: bool,
    /// The owner was told where the app goes when its window closes.
    pub knows_tray: bool,
    /// Short messages over the game when something needs attention.
    pub notices: bool,
    pub window: Window,
    pub compact_position: Option<(i32, i32)>,
    pub profiles: Vec<Profile>,
    pub selected: String,
    pub switch_by_game: bool,
    pub hotkeys: [String; ACTIONS.len()],
    pub extraction: Extraction,
    pub correct: bool,
    pub strength: Strength,
    pub debug_log: bool,
    pub rules: Vec<Rule>,
    pub protected: Vec<String>,
    /// The file as read, so unknown keys can be written back.
    raw: Map<String, Value>,
}
impl Default for Settings {
    fn default() -> Self {
        Settings::from_map(Map::new())
    }
}

fn number(map: &Map<String, Value>, key: &str, fallback: f64, low: f64, high: f64) -> f64 {
    map.get(key).and_then(Value::as_f64).filter(|n| n.is_finite()).unwrap_or(fallback).clamp(low, high)
}
fn flag(map: &Map<String, Value>, key: &str, fallback: bool) -> bool {
    map.get(key).and_then(Value::as_bool).unwrap_or(fallback)
}
fn section<'a>(map: &'a Map<String, Value>, key: &str) -> &'a Map<String, Value> {
    static EMPTY: std::sync::LazyLock<Map<String, Value>> = std::sync::LazyLock::new(Map::new);
    map.get(key).and_then(Value::as_object).unwrap_or(&EMPTY)
}
/// A trimmed, non-empty text of at most `limit` characters.
fn text(value: Option<&Value>, limit: usize) -> Option<String> {
    value.and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).map(|t| t.chars().take(limit).collect())
}
fn integers<const N: usize>(value: Option<&Value>) -> Option<[i32; N]> {
    let list: Vec<i32> = value?.as_array()?.iter().filter_map(Value::as_f64).map(|n| n as i32).collect();
    list.try_into().ok()
}
fn rect(value: Option<&Value>) -> Option<Rect> {
    integers::<4>(value).map(|[l, t, r, b]| Rect::new(l, t, r, b)).filter(Rect::is_valid)
}
fn position(map: &Map<String, Value>) -> Option<(i32, i32)> {
    let coordinate = |key| map.get(key).and_then(Value::as_f64).filter(|n| n.is_finite()).map(|n| n.clamp(-1e5, 1e5) as i32);
    // A place with a missing or damaged coordinate is no place; the window is then centred.
    Some((coordinate("x")?, coordinate("y")?))
}
fn read_rules(value: Option<&Value>) -> Vec<Rule> {
    let mut rules: Vec<Rule> = Vec::new();
    for map in value.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object) {
        let (Some(original), Some(replacement)) = (text(map.get("original"), 200), map.get("replacement").and_then(Value::as_str)) else { continue };
        let rule = Rule { original, replacement: replacement.chars().take(500).collect(), enabled: flag(map, "enabled", true), case_sensitive: flag(map, "case_sensitive", false), whole_word: flag(map, "whole_word", true) };
        if rules.len() < 250 && !rules.iter().any(|r| same_rule(r, &rule)) {
            rules.push(rule);
        }
    }
    rules
}
/// Two rules that look for the same text in the same way; only the first would ever apply.
pub fn same_rule(a: &Rule, b: &Rule) -> bool {
    a.case_sensitive == b.case_sensitive && a.whole_word == b.whole_word && if a.case_sensitive { a.original == b.original } else { a.original.to_uppercase() == b.original.to_uppercase() }
}
fn read_terms(value: Option<&Value>) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for term in value.and_then(Value::as_array).into_iter().flatten().filter_map(|t| text(Some(t), 200)) {
        if terms.len() < 500 && !terms.iter().any(|t| t.to_lowercase() == term.to_lowercase()) {
            terms.push(term);
        }
    }
    terms
}
fn read_area(value: Option<&Value>) -> Option<Area> {
    let map = value?.as_object()?;
    let rect_ = rect(map.get("box"))?;
    let relative: Option<[f64; 4]> = map.get("relative_box").and_then(Value::as_array).and_then(|a| a.iter().map(Value::as_f64).collect::<Option<Vec<_>>>()).and_then(|v| v.try_into().ok());
    let relative = relative.filter(|r| r.iter().all(|v| v.is_finite() && (-10.0..=10.0).contains(v)) && r[2] > r[0] && r[3] > r[1]);
    let anchor = match (relative, text(map.get("monitor_device"), 200), rect(map.get("monitor_bounds"))) {
        (Some(relative), Some(device), Some(bounds)) => Some(Anchor { device, bounds, dpi: integers::<2>(map.get("monitor_dpi")).map_or([96, 96], |d| d.map(|v| v.clamp(48, 960))), relative }),
        _ => None,
    };
    Some(Area { rect: rect_, anchor })
}
fn write_rect(r: &Rect) -> Value {
    json!([r.left, r.top, r.right, r.bottom])
}
fn write_rules(rules: &[Rule]) -> Value {
    rules.iter().map(|r| json!({ "original": r.original, "replacement": r.replacement, "enabled": r.enabled, "case_sensitive": r.case_sensitive, "whole_word": r.whole_word })).collect()
}

impl Settings {
    pub fn parse(json: &str) -> Result<Settings, String> {
        match serde_json::from_str(json.trim_start_matches('\u{feff}')) {
            Ok(Value::Object(map)) => Ok(Settings::from_map(map)),
            Ok(_) => Err("The settings file does not contain settings.".into()),
            Err(e) => Err(format!("The settings file is damaged (line {}).", e.line())),
        }
    }
    fn from_map(raw: Map<String, Value>) -> Settings {
        let (speech, ocr, window, keys, desktop) = (section(&raw, "speech"), section(&raw, "ocr"), section(&raw, "window"), section(&raw, "hotkeys"), section(&raw, "desktop"));
        let mut profiles: Vec<Profile> = Vec::new();
        for map in raw.get("capture_profiles").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object).take(100) {
            let Some(id) = text(map.get("id"), 80).filter(|id| !profiles.iter().any(|p| p.id == *id)) else { continue };
            let base = text(map.get("name"), 80).unwrap_or_else(|| "Profile".into());
            let name = unique_name(&base, &profiles);
            // The oldest files stored the box directly on the profile.
            let area = read_area(map.get("capture_area")).or_else(|| map.get("capture_area").is_none().then(|| rect(map.get("box"))).flatten().map(|rect| Area { rect, anchor: None }));
            let own = section(map, "settings");
            profiles.push(Profile {
                id,
                name,
                area,
                game: text(own.get("game"), 260),
                extraction: Extraction::read(own.get("recognition_mode")),
                auto_speed: AutoSpeed::read(own.get("auto_read_speed")),
                rules: read_rules(own.get("replacements")),
                protected: read_terms(own.get("protected_words")),
                other: own.clone(),
            });
        }
        if profiles.is_empty() {
            let area = rect(raw.get("fixed_box")).map(|rect| Area { rect, anchor: None });
            profiles.push(Profile { area, ..Profile::new("default".into(), "Default".into()) });
        }
        let selected = text(raw.get("selected_profile_id"), 80).filter(|id| profiles.iter().any(|p| p.id == *id)).unwrap_or_else(|| profiles[0].id.clone());
        let hotkeys = ACTIONS.map(|(key, _, default)| match keys.get(key).and_then(Value::as_str) {
            Some("") => String::new(),
            Some(t) if !t.trim().is_empty() => t.trim().into(),
            _ => default.into(),
        });
        Settings {
            theme: Theme::read(raw.get("theme")).unwrap_or_default(),
            voice: raw.get("voice").and_then(Value::as_str).unwrap_or("").chars().take(1024).collect(),
            rate: number(&raw, "rate", 0.0, -10.0, 10.0) as i32,
            volume: number(&raw, "volume", 100.0, 0.0, 100.0),
            text_size: number(&raw, "reader_font_size", 16.0, 10.0, 36.0).round(),
            speech_mode: SpeechMode::read(speech.get("capture_mode")).unwrap_or_default(),
            max_overlap: number(speech, "max_overlap", 2.0, 2.0, 4.0) as usize,
            reader_rate: (number(speech, "reader_playback_rate", 1.0, 0.5, 2.0) * 10.0).round() / 10.0,
            speed_for_captures: flag(speech, "speed_for_captures", false),
            auto_speed: AutoSpeed::read(section(&raw, "auto_read").get("speed")).unwrap_or_default(),
            start_with_windows: flag(section(&raw, "startup"), "enabled", false),
            close_to_tray: flag(desktop, "close_to_tray", true),
            knows_tray: flag(desktop, "knows_tray", false),
            notices: flag(desktop, "notices", true),
            window: Window { width: number(window, "width", 1200.0, 480.0, 10_000.0) as i32, height: number(window, "height", 860.0, 420.0, 10_000.0) as i32, position: position(window), maximized: window.get("state").and_then(Value::as_str) == Some("maximized") },
            compact_position: position(section(&raw, "compact")),
            selected,
            switch_by_game: flag(&raw, "switch_profile_by_game", true),
            hotkeys,
            extraction: Extraction::read(ocr.get("recognition_mode")).unwrap_or_default(),
            correct: flag(ocr, "enabled", true),
            strength: match ocr.get("strength").and_then(Value::as_str).map(|s| s.trim().to_ascii_lowercase()).as_deref() {
                Some("balanced") => Strength::Balanced,
                Some("strong") => Strength::Strong,
                _ => Strength::Conservative,
            },
            debug_log: flag(ocr, "debug_logging", false),
            rules: read_rules(ocr.get("replacements")),
            protected: read_terms(ocr.get("protected_words")),
            profiles,
            raw,
        }
    }
    pub fn to_json(&self) -> String {
        let mut root = self.raw.clone();
        let mut put = |path: &str, key: &str, value: Value| {
            let target = if path.is_empty() {
                &mut root
            } else {
                let slot = root.entry(path).or_insert_with(|| json!({}));
                if !slot.is_object() {
                    *slot = json!({});
                }
                slot.as_object_mut().expect("just made an object")
            };
            target.insert(key.into(), value);
        };
        put("", "settings_version", json!(VERSION));
        put("", "theme", json!(self.theme.key()));
        put("", "voice", json!(self.voice));
        put("", "rate", json!(self.rate));
        put("", "volume", whole(self.volume));
        put("", "reader_font_size", whole(self.text_size));
        put("speech", "capture_mode", json!(self.speech_mode.key()));
        put("speech", "max_overlap", json!(self.max_overlap));
        put("speech", "reader_playback_rate", json!(self.reader_rate));
        put("speech", "speed_for_captures", json!(self.speed_for_captures));
        put("auto_read", "speed", json!(self.auto_speed.key()));
        put("startup", "enabled", json!(self.start_with_windows));
        put("", "fixed_box", self.profile().area.as_ref().map_or(Value::Null, |a| write_rect(&a.rect)));
        put("desktop", "close_to_tray", json!(self.close_to_tray));
        put("desktop", "knows_tray", json!(self.knows_tray));
        put("desktop", "notices", json!(self.notices));
        put("window", "width", json!(self.window.width));
        put("window", "height", json!(self.window.height));
        put("window", "x", json!(self.window.position.map(|p| p.0)));
        put("window", "y", json!(self.window.position.map(|p| p.1)));
        put("window", "state", json!(if self.window.maximized { "maximized" } else { "normal" }));
        if let Some((x, y)) = self.compact_position {
            put("compact", "x", json!(x));
            put("compact", "y", json!(y));
        }
        put("", "capture_profiles", self.profiles.iter().map(write_profile).collect());
        put("", "selected_profile_id", json!(self.selected));
        put("", "switch_profile_by_game", json!(self.switch_by_game));
        for ((key, _, _), value) in ACTIONS.iter().zip(&self.hotkeys) {
            put("hotkeys", key, json!(value));
        }
        put("ocr", "recognition_mode", json!(self.extraction.key()));
        put("ocr", "enabled", json!(self.correct));
        put("ocr", "strength", json!(match self.strength { Strength::Conservative => "conservative", Strength::Balanced => "balanced", Strength::Strong => "strong" }));
        put("ocr", "debug_logging", json!(self.debug_log));
        put("ocr", "replacements", write_rules(&self.rules));
        put("ocr", "protected_words", json!(self.protected));
        serde_json::to_string_pretty(&root).expect("settings are plain data")
    }
    pub fn profile(&self) -> &Profile {
        self.profiles.iter().find(|p| p.id == self.selected).unwrap_or(&self.profiles[0])
    }
    pub fn profile_mut(&mut self) -> &mut Profile {
        let index = self.profiles.iter().position(|p| p.id == self.selected).unwrap_or(0);
        &mut self.profiles[index]
    }
    pub fn current_extraction(&self) -> Extraction {
        self.profile().extraction.unwrap_or(self.extraction)
    }
    pub fn current_auto_speed(&self) -> AutoSpeed {
        self.profile().auto_speed.unwrap_or(self.auto_speed)
    }
    /// This profile's rules first, because the first match wins.
    pub fn active_rules(&self) -> Vec<Rule> {
        self.profile().rules.iter().chain(&self.rules).cloned().collect()
    }
    pub fn active_terms(&self) -> Vec<String> {
        self.profile().protected.iter().chain(&self.protected).cloned().collect()
    }
    /// Whether a new or changed profile name is usable.
    pub fn check_name(&self, name: &str, ignore: Option<&str>) -> Result<(), String> {
        if name.trim().is_empty() {
            return Err("Give the profile a name.".into());
        }
        if self.profiles.iter().any(|p| Some(p.id.as_str()) != ignore && p.name.to_lowercase() == name.trim().to_lowercase()) {
            return Err("Another profile already has this name.".into());
        }
        Ok(())
    }
}
/// Writes 73.0 as 73, as earlier versions did.
fn whole(value: f64) -> Value {
    if value.fract() == 0.0 { json!(value as i64) } else { json!(value) }
}
pub fn unique_name(base: &str, profiles: &[Profile]) -> String {
    let taken = |name: &str| profiles.iter().any(|p| p.name.to_lowercase() == name.to_lowercase());
    if !taken(base) {
        return base.into();
    }
    (2..).map(|n| format!("{base} ({n})")).find(|n| !taken(n)).expect("some number is free")
}
fn write_profile(p: &Profile) -> Value {
    let area = p.area.as_ref().map(|a| {
        let anchor = a.anchor.as_ref();
        json!({
            "box": write_rect(&a.rect), "monitor_device": anchor.map_or("", |m| &m.device), "monitor_bounds": anchor.map(|m| write_rect(&m.bounds)),
            "monitor_dpi": anchor.map(|m| m.dpi), "relative_box": anchor.map(|m| m.relative),
        })
    });
    let mut own = p.other.clone();
    let mut put = |key: &str, value: Option<Value>| {
        match value {
            Some(v) => { own.insert(key.into(), v); }
            None => { own.shift_remove(key); }
        }
    };
    put("game", p.game.as_ref().map(|g| json!(g)));
    put("recognition_mode", p.extraction.map(|e| json!(e.key())));
    put("auto_read_speed", p.auto_speed.map(|s| json!(s.key())));
    put("replacements", (!p.rules.is_empty()).then(|| write_rules(&p.rules)));
    put("protected_words", (!p.protected.is_empty()).then(|| json!(p.protected)));
    json!({ "id": p.id, "name": p.name, "capture_area": area, "settings": own })
}

/// Reads and writes the settings file.
pub struct Store {
    pub path: PathBuf,
    /// Set when the existing file could not be read, so it must not be replaced.
    unreadable: Option<String>,
    /// Whether the file on disk still comes from an earlier version and has no backup yet.
    needs_backup: bool,
    written: Option<String>,
}
impl Store {
    /// Opens the file. The second value explains a file that could not be read; defaults are used meanwhile.
    pub fn open(path: PathBuf, older_places: &[PathBuf]) -> (Store, Settings, Option<String>) {
        let mut store = Store { path, unreadable: None, needs_backup: false, written: None };
        let settings = match fs::read_to_string(&store.path) {
            Ok(json) => match Settings::parse(&json) {
                Ok(settings) => {
                    store.needs_backup = settings.raw.get("settings_version").and_then(Value::as_u64) != Some(VERSION);
                    store.written = Some(json);
                    settings
                }
                Err(e) => {
                    store.unreadable = Some(e);
                    Settings::default()
                }
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let older = older_places.iter().find_map(|p| Settings::parse(&fs::read_to_string(p).ok()?).ok());
                // Files of earlier versions without this choice mean Standard; a new owner gets the better recognition.
                older.unwrap_or_else(|| Settings { extraction: Extraction::Enhanced, ..Settings::default() })
            }
            Err(e) => {
                store.unreadable = Some(format!("The settings file could not be opened: {e}"));
                Settings::default()
            }
        };
        let problem = store.unreadable.clone();
        (store, settings, problem)
    }
    /// Saves through a temporary file, so a crash or full disk cannot damage the real one. Unchanged settings are not rewritten.
    pub fn save(&mut self, settings: &Settings) -> Result<(), String> {
        if let Some(problem) = &self.unreadable {
            return Err(format!("{problem} It was left untouched, so nothing is being saved. Import a working backup to continue."));
        }
        let json = settings.to_json();
        if self.written.as_deref() == Some(json.as_str()) {
            return Ok(());
        }
        let fail = |e: io::Error| format!("Settings could not be saved: {e}");
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder).map_err(fail)?;
        }
        if self.needs_backup {
            self.backup("before-rust").map_err(fail)?;
            self.needs_backup = false;
        }
        let temporary = self.path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&temporary, &json).and_then(|()| fs::rename(&temporary, &self.path)).map_err(|e| {
            let _ = fs::remove_file(&temporary);
            fail(e)
        })?;
        self.written = Some(json);
        Ok(())
    }
    /// Copies the current file next to itself under a free name.
    fn backup(&self, label: &str) -> io::Result<Option<PathBuf>> {
        if !self.path.exists() {
            return Ok(None);
        }
        let named = |n: usize| self.path.with_file_name(if n == 0 { format!("config.{label}.json") } else { format!("config.{label}.{n}.json") });
        let target = (0..).map(named).find(|p| !p.exists()).expect("some number is free");
        fs::copy(&self.path, &target).map(|_| Some(target))
    }
    /// Replaces the settings with those of an older app folder or a backup file, keeping a copy of the current ones.
    pub fn import(&mut self, from: &Path) -> Result<Settings, String> {
        let candidates = if from.is_dir() { vec![from.join("config.json"), from.join("_internal").join("config.json")] } else { vec![from.to_path_buf()] };
        let file = candidates.iter().find(|p| p.is_file()).ok_or("There is no config.json in that folder.")?;
        let imported = Settings::parse(&fs::read_to_string(file).map_err(|e| format!("That file could not be read: {e}"))?)?;
        if !["theme", "voice", "ocr", "capture_profiles", "fixed_box", "hotkeys", "speech"].iter().any(|k| imported.raw.contains_key(*k)) {
            return Err("That file does not contain Game Text Reader settings.".into());
        }
        self.backup("before-import").map_err(|e| format!("The current settings could not be backed up, so nothing was changed: {e}"))?;
        let (unreadable, needs_backup) = (self.unreadable.take(), std::mem::take(&mut self.needs_backup));
        self.save(&imported).inspect_err(|_| {
            self.unreadable = unreadable;
            self.needs_backup = needs_backup;
        })?;
        Ok(imported)
    }
}
