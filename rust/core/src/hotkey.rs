//! Global shortcut text such as `Ctrl+Shift+T`, compatible with the settings of earlier versions.

pub const ALT: u32 = 1;
pub const CTRL: u32 = 2;
pub const SHIFT: u32 = 4;
pub const WIN: u32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub modifiers: u32,
    /// Windows virtual-key code.
    pub key: u32,
}

const NAMED: [(&str, u32); 25] = [
    ("Space", 0x20), ("Enter", 0x0D), ("Tab", 0x09), ("Esc", 0x1B), ("Insert", 0x2D), ("Delete", 0x2E), ("Home", 0x24),
    ("End", 0x23), ("PageUp", 0x21), ("PageDown", 0x22), ("Left", 0x25), ("Up", 0x26), ("Right", 0x27), ("Down", 0x28),
    (";", 0xBA), ("=", 0xBB), (",", 0xBC), ("-", 0xBD), (".", 0xBE), ("/", 0xBF), ("`", 0xC0), ("[", 0xDB), ("\\", 0xDC),
    ("]", 0xDD), ("'", 0xDE),
];
const F1: u32 = 0x70;
const F12: u32 = 0x7B;

/// The name of a key that may be used in a shortcut.
pub fn key_name(key: u32) -> Option<String> {
    match key {
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(key).map(String::from),
        F1..=0x87 => Some(format!("F{}", key - F1 + 1)),
        _ => NAMED.iter().find(|n| n.1 == key).map(|n| n.0.into()),
    }
}

impl Hotkey {
    /// Checks a pressed combination.
    pub fn new(modifiers: u32, key: u32) -> Result<Hotkey, String> {
        if key == F12 {
            return Err("F12 is reserved by Windows.".into());
        }
        if key_name(key).is_none() {
            return Err("That key cannot be used in a shortcut.".into());
        }
        if modifiers == 0 && !(F1..=0x87).contains(&key) {
            return Err("Hold Ctrl, Alt, Shift or Win as well, or use a function key.".into());
        }
        Ok(Hotkey { modifiers, key })
    }
    /// Reads saved text. Empty text means "no shortcut".
    pub fn parse(text: &str) -> Result<Option<Hotkey>, String> {
        if text.is_empty() {
            return Ok(None);
        }
        let (mut modifiers, mut key) = (0, None);
        for part in text.split('+').map(str::trim) {
            let modifier = match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => CTRL,
                "alt" => ALT,
                "shift" => SHIFT,
                "win" | "windows" => WIN,
                _ => 0,
            };
            if modifier != 0 {
                if modifiers & modifier != 0 {
                    return Err("A key can appear only once in a shortcut.".into());
                }
                modifiers |= modifier;
                continue;
            }
            if key.is_some() {
                return Err("Use only one main key in a shortcut.".into());
            }
            let wanted = if part.eq_ignore_ascii_case("escape") { "Esc" } else { part };
            key = Some((1..=0xFF).find(|&k| key_name(k).is_some_and(|n| n.eq_ignore_ascii_case(wanted))).ok_or_else(|| format!("“{part}” cannot be used in a shortcut."))?);
        }
        Hotkey::new(modifiers, key.ok_or("Add a main key to the shortcut.")?).map(Some)
    }
}
impl std::fmt::Display for Hotkey {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        for (bit, name) in [(CTRL, "Ctrl+"), (ALT, "Alt+"), (SHIFT, "Shift+"), (WIN, "Win+")] {
            if self.modifiers & bit != 0 {
                f.write_str(name)?;
            }
        }
        f.write_str(&key_name(self.key).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_shortcuts_round_trip() {
        for text in ["Alt+S", "Ctrl+Shift+T", "Alt+X", "Shift+Win+F8", "Ctrl+Shift+Space", "Alt+Z", "Alt+Q", "F5", "Ctrl+/", "Ctrl+Alt+PageUp"] {
            assert_eq!(Hotkey::parse(text).unwrap().unwrap().to_string(), text);
        }
        assert_eq!(Hotkey::parse("shift + CTRL+escape").unwrap().unwrap().to_string(), "Ctrl+Shift+Esc");
        assert_eq!(Hotkey::parse(""), Ok(None));
    }
    #[test]
    fn unusable_shortcuts_are_explained() {
        for text in ["F12", "A", "Ctrl+Ctrl+T", "Ctrl+Shift", "Ctrl+A+B", "Ctrl+Banana", "Ctrl+"] {
            assert!(Hotkey::parse(text).is_err_and(|e| e.len() > 10), "{text}");
        }
    }
}
