//! Hotkey strings such as "Alt+F10" <-> RegisterHotKey modifiers + virtual-key code.

pub const MOD_ALT: u32 = 0x1;
pub const MOD_CONTROL: u32 = 0x2;
pub const MOD_SHIFT: u32 = 0x4;
pub const MOD_WIN: u32 = 0x8;

/// Tried in order when the default is already taken by another app (e.g. NVIDIA overlay).
pub const SAVE_FALLBACKS: [&str; 3] = ["Ctrl+Alt+F10", "Ctrl+Shift+F10", "F8"];
pub const RECORD_FALLBACKS: [&str; 2] = ["Ctrl+Alt+F9", "Ctrl+Shift+F9"];
pub const SHOT_FALLBACKS: [&str; 2] = ["Ctrl+Alt+F11", "Ctrl+Shift+F11"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub modifiers: u32,
    pub vk: u32,
}

const NAMED: &[(&str, u32)] = &[
    ("Space", 0x20),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("End", 0x23),
    ("Home", 0x24),
    ("Insert", 0x2D),
    ("Delete", 0x2E),
    ("PrintScreen", 0x2C),
    ("Pause", 0x13),
    ("ScrollLock", 0x91),
];

fn key_from_name(name: &str) -> Option<u32> {
    let upper = name.to_ascii_uppercase();
    if upper.len() == 1 {
        let c = upper.as_bytes()[0];
        if c.is_ascii_uppercase() || c.is_ascii_digit() {
            return Some(c as u32);
        }
    }
    if let Some(n) = upper.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        if (1..=24).contains(&n) {
            return Some(0x70 + n - 1);
        }
    }
    if let Some(n) = upper.strip_prefix("NUM").and_then(|n| n.parse::<u32>().ok()) {
        if n <= 9 {
            return Some(0x60 + n);
        }
    }
    NAMED
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, vk)| *vk)
}

fn key_name(vk: u32) -> Option<String> {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => Some(((vk as u8) as char).to_string()),
        0x70..=0x87 => Some(format!("F{}", vk - 0x70 + 1)),
        0x60..=0x69 => Some(format!("Num{}", vk - 0x60)),
        _ => NAMED.iter().find(|(_, v)| *v == vk).map(|(n, _)| n.to_string()),
    }
}

impl Hotkey {
    pub fn parse(text: &str) -> Option<Hotkey> {
        let mut modifiers = 0;
        let mut vk = None;
        for part in text.split('+').map(str::trim) {
            if part.is_empty() {
                return None;
            }
            let m = match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => MOD_CONTROL,
                "alt" => MOD_ALT,
                "shift" => MOD_SHIFT,
                "win" | "super" | "meta" => MOD_WIN,
                _ => 0,
            };
            if m != 0 {
                if modifiers & m != 0 || vk.is_some() {
                    return None;
                }
                modifiers |= m;
                continue;
            }
            if vk.is_some() {
                return None;
            }
            vk = Some(key_from_name(part)?);
        }
        let vk = vk?;
        let is_function = (0x70..=0x87).contains(&vk) || [0x13, 0x2C, 0x91].contains(&vk);
        // A plain letter or digit without modifiers would swallow normal typing.
        if modifiers == 0 && !is_function {
            return None;
        }
        // Shift alone + letter is also ordinary typing.
        if modifiers == MOD_SHIFT && !is_function {
            return None;
        }
        Some(Hotkey { modifiers, vk })
    }

    pub fn format(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.modifiers & MOD_CONTROL != 0 {
            parts.push("Ctrl".into());
        }
        if self.modifiers & MOD_ALT != 0 {
            parts.push("Alt".into());
        }
        if self.modifiers & MOD_SHIFT != 0 {
            parts.push("Shift".into());
        }
        if self.modifiers & MOD_WIN != 0 {
            parts.push("Win".into());
        }
        parts.push(key_name(self.vk).unwrap_or_else(|| format!("0x{:02X}", self.vk)));
        parts.join("+")
    }
}

/// Canonical spelling of a hotkey string, or None when it's not usable.
pub fn normalize(text: &str) -> Option<String> {
    Hotkey::parse(text).map(|h| h.format())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_defaults() {
        assert_eq!(Hotkey::parse("Alt+F10"), Some(Hotkey { modifiers: MOD_ALT, vk: 0x79 }));
        assert_eq!(Hotkey::parse("Alt+F9"), Some(Hotkey { modifiers: MOD_ALT, vk: 0x78 }));
    }

    #[test]
    fn normalizes_order_and_case() {
        assert_eq!(normalize("shift+ctrl+s").as_deref(), Some("Ctrl+Shift+S"));
        assert_eq!(normalize(" alt + f12 ").as_deref(), Some("Alt+F12"));
        assert_eq!(normalize("Win+Alt+PrintScreen").as_deref(), Some("Alt+Win+PrintScreen"));
        assert_eq!(normalize("Ctrl+num5").as_deref(), Some("Ctrl+Num5"));
    }

    #[test]
    fn bare_function_keys_are_allowed() {
        assert_eq!(normalize("F8").as_deref(), Some("F8"));
        assert_eq!(normalize("Shift+F8").as_deref(), Some("Shift+F8"));
    }

    #[test]
    fn rejects_bad_input() {
        for bad in ["", "Alt", "Alt+", "X", "Shift+X", "Alt+Alt+X", "Alt+X+Y", "Ctrl+F25", "Ctrl+Banana", "F10+Alt"] {
            assert_eq!(Hotkey::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn fallbacks_are_valid_and_canonical() {
        for f in SAVE_FALLBACKS.iter().chain(RECORD_FALLBACKS.iter()).chain(SHOT_FALLBACKS.iter()) {
            assert_eq!(normalize(f).as_deref(), Some(*f));
        }
    }

    #[test]
    fn round_trip_all_named() {
        for (name, _) in NAMED {
            let text = format!("Ctrl+{name}");
            assert_eq!(normalize(&text).unwrap(), text);
        }
        for n in 1..=24 {
            let text = format!("Alt+F{n}");
            assert_eq!(normalize(&text).unwrap(), text);
        }
    }
}
