use gtr_core::{corrector::{Rule, Strength}, geometry::Rect, settings::*};
use std::{fs, path::PathBuf};

struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("gtr-settings-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Folder(path)
    }
    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
/// The shape of a real C# 2.0 settings file.
const CSHARP: &str = r#"{
  "theme": "dark", "voice": "sapi:HKEY_LOCAL_MACHINE\\SOFTWARE\\Voice", "rate": 1, "volume": 73, "reader_font_size": 16,
  "speech": { "capture_mode": "replace", "max_overlap": 2, "reader_playback_rate": 1.2 }, "auto_read": { "speed": "normal" },
  "startup": { "enabled": false }, "fixed_box": [500, 761, 1417, 916], "window": { "width": 1176, "height": 1032, "x": 372, "y": 8, "state": "maximized" },
  "capture_profiles": [
    { "id": "default", "name": "Default", "capture_area": { "box": [937, 183, 1501, 559], "monitor_device": "\\\\.\\DISPLAY1", "monitor_bounds": [0, 0, 1920, 1080], "monitor_dpi": [120, 120], "relative_box": [0.4880208333, 0.1694444444, 0.7817708333, 0.5175925926] }, "settings": {} },
    { "id": "f681", "name": "My game", "capture_area": { "box": [500, 761, 1417, 916], "monitor_device": "\\\\.\\DISPLAY1", "monitor_bounds": [0, 0, 1920, 1080], "monitor_dpi": [120, 120], "relative_box": [0.2604166667, 0.7046296296, 0.7380208333, 0.8481481481] }, "settings": { "future": [1, 2] } }
  ],
  "selected_profile_id": "f681", "hotkeys": { "fixed": "Alt+Z", "snippet": "Alt+X", "read_again": "Alt+Q", "auto_read": "" },
  "ocr": { "recognition_mode": "enhanced", "enabled": true, "strength": "conservative", "debug_logging": false, "replacements": [ { "original": "Noytibos", "replacement": "Naytibas", "enabled": true, "case_sensitive": false, "whole_word": true } ], "protected_words": ["Xion"], "unknown_option": 5 },
  "something_new": { "keep": "me" }
}"#;

#[test]
fn a_csharp_file_loads_completely_and_keeps_unknown_keys() {
    let s = Settings::parse(CSHARP).unwrap();
    assert_eq!((s.theme, s.rate, s.volume, s.reader_rate), (Theme::Dark, 1, 73.0, 1.2));
    assert_eq!(s.hotkeys, ["Alt+Z", "Alt+X", "Alt+Q", "", "", ""]);
    assert_eq!((s.profile().name.as_str(), s.profiles.len()), ("My game", 2));
    assert_eq!(s.profile().area.as_ref().unwrap().rect, Rect::new(500, 761, 1417, 916));
    assert_eq!((s.current_extraction(), s.rules.len(), s.protected.len()), (Extraction::Enhanced, 1, 1));
    assert!(s.window.maximized && s.window.position == Some((372, 8)));
    let before: serde_json::Value = serde_json::from_str(CSHARP).unwrap();
    let after: serde_json::Value = serde_json::from_str(&s.to_json()).unwrap();
    for key in ["capture_mode", "max_overlap", "reader_playback_rate"] {
        assert_eq!(after["speech"][key], before["speech"][key], "{key}");
    }
    for key in ["theme", "voice", "rate", "volume", "reader_font_size", "auto_read", "startup", "fixed_box", "window", "capture_profiles", "selected_profile_id", "something_new"] {
        assert_eq!(after[key], before[key], "{key}");
    }
    assert_eq!(after["ocr"], before["ocr"]);
    assert_eq!(after["settings_version"], 3);
    assert_eq!(Settings::parse(&s.to_json()).unwrap().to_json(), s.to_json());
}
#[test]
fn defaults_match_the_earlier_versions() {
    let s = Settings::default();
    assert_eq!(s.hotkeys[..4], ["Alt+Z", "Alt+S", "", ""]);
    assert_eq!((s.theme, s.volume, s.text_size, s.max_overlap, s.reader_rate, s.strength), (Theme::System, 100.0, 16.0, 2, 1.0, Strength::Conservative));
    assert_eq!((s.profiles.len(), s.profile().name.as_str()), (1, "Default"));
}
#[test]
fn bad_values_do_not_cost_the_good_ones() {
    let s = Settings::parse(r#"{"theme":" DARK ","volume":200,"rate":"fast","speech":{"capture_mode":"overlap","reader_playback_rate":"bad"},"auto_read":{"speed":"instant"},
        "window":{"width":1400,"height":900,"x":"bad","y":-120.5},"capture_profiles":[{"name":"Broken"},{"id":123},7,{"id":"one","name":"Same","capture_area":{"box":[1,2,30,40],"monitor_bounds":"broken","monitor_dpi":{},"relative_box":[0,"bad",1,1]}},{"id":"two","name":"same"},{"id":"one","name":"Copy"}],
        "ocr":{"strength":"strong","enabled":"yes","replacements":[{"original":"A","replacement":"B"},{"original":123,"replacement":"x"},{"original":"a","replacement":"C"},{"original":" ","replacement":"D"}],"protected_words":["Xion",5,"XION",""]}}"#).unwrap();
    assert_eq!((s.theme, s.volume, s.rate, s.speech_mode, s.reader_rate, s.auto_speed), (Theme::Dark, 100.0, 0, SpeechMode::Overlap, 1.0, AutoSpeed::Instant));
    assert_eq!((s.window.width, s.window.position), (1400, None));
    assert_eq!(s.profiles.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Same", "same (2)"]);
    let area = s.profile().area.as_ref().unwrap();
    assert!(area.rect == Rect::new(1, 2, 30, 40) && area.anchor.is_none());
    assert_eq!((s.strength, s.correct, s.rules.len(), s.protected.len()), (Strength::Strong, true, 1, 1));
}
#[test]
fn the_oldest_files_keep_their_box() {
    let s = Settings::parse(r#"{"fixed_box":[1,2,301,102]}"#).unwrap();
    assert_eq!(s.profile().area.as_ref().unwrap().rect, Rect::new(1, 2, 301, 102));
    let s = Settings::parse(r#"{"capture_profiles":[{"id":"x","name":"X","box":[5,6,50,60]}]}"#).unwrap();
    assert_eq!(s.profile().area.as_ref().unwrap().rect, Rect::new(5, 6, 50, 60));
}
#[test]
fn switches_and_fractions_survive_a_round_trip() {
    let mut s = Settings::default();
    (s.correct, s.volume, s.reader_rate) = (false, 73.54, 0.9);
    s.rules.push(Rule { original: "Live".into(), replacement: "Liv".into(), enabled: false, ..Default::default() });
    let s = Settings::parse(&s.to_json()).unwrap();
    assert!(!s.correct && !s.rules[0].enabled && s.volume == 73.54 && s.reader_rate == 0.9);
}
#[test]
fn profiles_carry_their_own_choices() {
    let mut s = Settings::parse(CSHARP).unwrap();
    s.profile_mut().extraction = Some(Extraction::Standard);
    s.profile_mut().auto_speed = Some(AutoSpeed::Fast);
    s.profile_mut().game = Some("game.exe".into());
    s.profile_mut().protected.push("Valdris".into());
    let mut s = Settings::parse(&s.to_json()).unwrap();
    assert_eq!((s.current_extraction(), s.current_auto_speed(), s.active_terms().len()), (Extraction::Standard, AutoSpeed::Fast, 2));
    assert!(s.to_json().contains("\"future\""));
    s.selected = "default".into();
    assert_eq!((s.current_extraction(), s.current_auto_speed()), (Extraction::Enhanced, AutoSpeed::Normal));
}
#[test]
fn one_backup_is_made_before_the_first_change_and_no_more() {
    let folder = Folder::new("backup");
    fs::write(folder.file("config.json"), CSHARP).unwrap();
    for rate in [2, 3, 4] {
        let (mut store, mut settings, problem) = Store::open(folder.file("config.json"), &[]);
        assert!(problem.is_none());
        settings.rate = rate;
        store.save(&settings).unwrap();
        settings.rate = -rate;
        store.save(&settings).unwrap();
    }
    assert_eq!(folder.names(), ["config.before-rust.json", "config.json"]);
    assert_eq!(fs::read_to_string(folder.file("config.before-rust.json")).unwrap(), CSHARP);
}
#[test]
fn merely_opening_and_closing_writes_nothing_twice() {
    let folder = Folder::new("quiet");
    let (mut store, settings, _) = Store::open(folder.file("config.json"), &[]);
    store.save(&settings).unwrap();
    let stamp = || fs::metadata(folder.file("config.json")).unwrap().modified().unwrap();
    let first = stamp();
    std::thread::sleep(std::time::Duration::from_millis(30));
    let (mut store, settings, _) = Store::open(folder.file("config.json"), &[]);
    store.save(&settings).unwrap();
    assert_eq!((stamp(), folder.names()), (first, vec!["config.json".to_string()]));
}
#[test]
fn a_damaged_file_is_never_overwritten_until_a_good_one_is_imported() {
    let folder = Folder::new("damaged");
    fs::write(folder.file("config.json"), "broken{").unwrap();
    let (mut store, settings, problem) = Store::open(folder.file("config.json"), &[]);
    assert!(problem.unwrap().contains("damaged"));
    assert!(store.save(&settings).unwrap_err().contains("untouched"));
    assert_eq!(fs::read_to_string(folder.file("config.json")).unwrap(), "broken{");
    fs::create_dir(folder.file("old")).unwrap();
    assert!(store.import(&folder.file("old")).is_err());
    fs::write(folder.file("old").join("config.json"), r#"{"unrelated":1}"#).unwrap();
    assert!(store.import(&folder.file("old")).is_err());
    fs::write(folder.file("old").join("config.json"), CSHARP).unwrap();
    let mut imported = store.import(&folder.file("old")).unwrap();
    assert_eq!(imported.rate, 1);
    assert_eq!(fs::read_to_string(folder.file("config.before-import.json")).unwrap(), "broken{");
    imported.rate = 5;
    store.save(&imported).unwrap();
    assert_eq!(Store::open(folder.file("config.json"), &[]).1.rate, 5);
}
#[test]
fn a_new_folder_takes_over_settings_kept_beside_an_old_app() {
    let folder = Folder::new("beside");
    fs::write(folder.file("portable.json"), CSHARP).unwrap();
    let (_, settings, problem) = Store::open(folder.file("new").join("config.json"), &[folder.file("missing.json"), folder.file("portable.json")]);
    assert!(problem.is_none() && settings.profiles.len() == 2);
}
#[test]
fn names_stay_unique() {
    let s = Settings::parse(CSHARP).unwrap();
    assert!(s.check_name("my GAME", None).is_err() && s.check_name(" ", None).is_err());
    assert!(s.check_name("my GAME", Some("f681")).is_ok() && s.check_name("Other", None).is_ok());
}

#[test]
fn a_new_owner_starts_with_enhanced_recognition_and_an_earlier_one_keeps_standard() {
    let folder = std::env::temp_dir().join(format!("gtr-first-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("config.json");
    assert_eq!(Store::open(file.clone(), &[]).1.current_extraction(), Extraction::Enhanced);
    let old = folder.join("old.json");
    std::fs::write(&old, "{\"volume\": 40}").unwrap();
    let (_, settings, _) = Store::open(file.clone(), std::slice::from_ref(&old));
    assert_eq!((settings.current_extraction(), settings.volume), (Extraction::Standard, 40.0));
    std::fs::rename(&old, &file).unwrap();
    assert_eq!(Store::open(file, &[]).1.current_extraction(), Extraction::Standard);
    std::fs::remove_dir_all(folder).unwrap();
}
