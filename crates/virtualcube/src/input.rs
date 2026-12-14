//! Keys from the window to the guest.
//!
//! The guest wants physical keys (Linux evdev codes; the CUBE device and QEMU turn them into
//! scan codes), and its own layout decides what they type. The window, however, names a key by
//! what the *host's* layout types with it: Shift+2 is `@` on a US keyboard and `"` on a
//! Japanese one. So the name is mapped back to a key through the host's layout, which is
//! detected (or chosen in the preferences).

use serde::{Deserialize, Serialize};

/// The host keyboard's layout, as far as finding physical keys needs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HostLayout {
    /// Detected from the desktop's settings.
    #[default]
    Auto,
    /// US (and the many layouts that share its punctuation keys).
    Us,
    /// Japanese (JIS, 106/109 keys).
    Japanese,
}

/// A layout resolved: `Auto` is never one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Us,
    Japanese,
}

impl HostLayout {
    pub fn resolve(self) -> Layout {
        match self {
            Self::Us => Layout::Us,
            Self::Japanese => Layout::Japanese,
            Self::Auto => detect(),
        }
    }
}

/// The first layout the desktop is set to: from XKB's environment, KDE's or GNOME's
/// settings, or the system's keyboard configuration. Detected once a run: it reads files and
/// may run `gsettings`, and the preferences ask for it on every redraw.
pub fn detect() -> Layout {
    static DETECTED: std::sync::OnceLock<Layout> = std::sync::OnceLock::new();
    *DETECTED.get_or_init(detect_now)
}

fn detect_now() -> Layout {
    let first = |list: &str| list.split([',', ' ']).map(str::trim).find(|s| !s.is_empty()).map(str::to_owned);
    let candidates = [
        std::env::var("XKB_DEFAULT_LAYOUT").ok().and_then(|v| first(&v)),
        dirs::config_dir()
            .and_then(|d| std::fs::read_to_string(d.join("kxkbrc")).ok())
            .and_then(|text| text.lines().find_map(|l| l.strip_prefix("LayoutList=")).and_then(first)),
        gnome_first_source(),
        std::fs::read_to_string("/etc/X11/xorg.conf.d/00-keyboard.conf").ok().and_then(|text| {
            text.lines().find_map(|l| {
                let l = l.trim();
                l.strip_prefix("Option").map(str::trim).and_then(|o| o.strip_prefix("\"XkbLayout\"")).map(|v| v.trim().trim_matches('"').to_owned())
            })
        }),
        std::fs::read_to_string("/etc/vconsole.conf").ok().and_then(|text| {
            text.lines().find_map(|l| l.strip_prefix("XKBLAYOUT=").or_else(|| l.strip_prefix("KEYMAP="))).map(|v| v.trim_matches('"').to_owned())
        }),
    ];
    match candidates.into_iter().flatten().next() {
        Some(l) if l.starts_with("jp") => Layout::Japanese,
        _ => Layout::Us,
    }
}

/// GNOME keeps input sources as `[('xkb', 'jp'), ...]` in dconf; reading it needs gsettings,
/// which is only asked when the desktop says it is GNOME.
fn gnome_first_source() -> Option<String> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if !desktop.to_ascii_lowercase().contains("gnome") {
        return None;
    }
    let out = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.input-sources", "sources"]).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let start = text.find("('xkb', '")? + "('xkb', '".len();
    let end = text[start..].find('\'')?;
    Some(text[start..start + end].to_owned())
}

/// What a key press is for the guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuestKey {
    pub evdev: u16,
    /// The host's layout types the key's name with Shift held, though the window may not
    /// report Shift for it (symbols are named after what they type).
    pub shifted: bool,
}

/// Evdev codes the interface uses by name.
pub mod code {
    pub const LEFTCTRL: u16 = 29;
    pub const LEFTSHIFT: u16 = 42;
    pub const LEFTALT: u16 = 56;
    pub const DELETE: u16 = 111;
    pub const LEFTMETA: u16 = 125;
}

/// Letters and digits are where they are on every layout this module knows.
fn alnum(c: char) -> Option<u16> {
    const ROWS: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];
    const STARTS: [u16; 3] = [16, 30, 44];
    if let Some(d) = c.to_digit(10) {
        return Some(if d == 0 { 11 } else { 1 + d as u16 });
    }
    let c = c.to_ascii_lowercase();
    ROWS.iter().zip(STARTS).find_map(|(row, start)| row.find(c).map(|i| start + i as u16))
}

/// Punctuation: (what it types, key, with Shift).
const US: &[(&str, u16, bool)] = &[
    ("`", 41, false),
    ("~", 41, true),
    ("!", 2, true),
    ("@", 3, true),
    ("#", 4, true),
    ("$", 5, true),
    ("%", 6, true),
    ("^", 7, true),
    ("&", 8, true),
    ("*", 9, true),
    ("(", 10, true),
    (")", 11, true),
    ("-", 12, false),
    ("_", 12, true),
    ("=", 13, false),
    ("+", 13, true),
    ("[", 26, false),
    ("{", 26, true),
    ("]", 27, false),
    ("}", 27, true),
    ("\\", 43, false),
    ("|", 43, true),
    (";", 39, false),
    (":", 39, true),
    ("'", 40, false),
    ("\"", 40, true),
    (",", 51, false),
    ("<", 51, true),
    (".", 52, false),
    (">", 52, true),
    ("/", 53, false),
    ("?", 53, true),
];

const JIS: &[(&str, u16, bool)] = &[
    ("!", 2, true),
    ("\"", 3, true),
    ("#", 4, true),
    ("$", 5, true),
    ("%", 6, true),
    ("&", 7, true),
    ("'", 8, true),
    ("(", 9, true),
    (")", 10, true),
    ("-", 12, false),
    ("=", 12, true),
    ("^", 13, false),
    ("~", 13, true),
    ("\\", 124, false),
    ("|", 124, true),
    ("@", 26, false),
    ("`", 26, true),
    ("[", 27, false),
    ("{", 27, true),
    (";", 39, false),
    ("+", 39, true),
    (":", 40, false),
    ("*", 40, true),
    ("]", 43, false),
    ("}", 43, true),
    (",", 51, false),
    ("<", 51, true),
    (".", 52, false),
    (">", 52, true),
    ("/", 53, false),
    ("?", 53, true),
    ("_", 89, true),
];

/// Keys the window names by their function.
const NAMED: &[(&str, u16)] = &[
    ("escape", 1),
    ("backspace", 14),
    ("tab", 15),
    ("enter", 28),
    ("space", 57),
    ("capslock", 58),
    ("caps_lock", 58),
    ("eisu_toggle", 58),
    ("numlock", 69),
    ("num_lock", 69),
    ("scrolllock", 70),
    ("scroll_lock", 70),
    ("f1", 59),
    ("f2", 60),
    ("f3", 61),
    ("f4", 62),
    ("f5", 63),
    ("f6", 64),
    ("f7", 65),
    ("f8", 66),
    ("f9", 67),
    ("f10", 68),
    ("f11", 87),
    ("f12", 88),
    ("f13", 183),
    ("f14", 184),
    ("f15", 185),
    ("f16", 186),
    ("f17", 187),
    ("f18", 188),
    ("f19", 189),
    ("f20", 190),
    ("f21", 191),
    ("f22", 192),
    ("f23", 193),
    ("f24", 194),
    ("home", 102),
    ("up", 103),
    ("pageup", 104),
    ("left", 105),
    ("right", 106),
    ("end", 107),
    ("down", 108),
    ("pagedown", 109),
    ("insert", 110),
    ("delete", 111),
    ("print", 99),
    ("sys_req", 99),
    ("pause", 119),
    ("break", 119),
    ("menu", 127),
    ("multiply", 55),
    ("subtract", 74),
    ("add", 78),
    ("decimal", 83),
    ("separator", 83),
    ("divide", 98),
    ("equal", 117),
    ("begin", 76),
    ("zenkaku_hankaku", 41),
    ("zenkaku", 41),
    ("hankaku", 41),
    ("kanji", 41),
    ("henkan_mode", 92),
    ("henkan", 92),
    ("muhenkan", 94),
    ("hiragana_katakana", 93),
    ("katakana", 93),
    ("hiragana", 93),
    ("romaji", 93),
    ("hangul", 122),
    ("hangul_hanja", 123),
    ("xf86audiomute", 113),
    ("xf86audiolowervolume", 114),
    ("xf86audioraisevolume", 115),
    ("xf86audionext", 163),
    ("xf86audioplay", 164),
    ("xf86audiopause", 164),
    ("xf86audioprev", 165),
    ("xf86audiostop", 166),
    ("back", 158),
    ("forward", 159),
    ("shift", 42),
    ("control", 29),
    ("alt", 56),
    ("platform", 125),
    ("super_l", 125),
    ("super_r", 126),
];

/// The physical key the window's key `name` is, on `layout`.
pub fn guest_key(name: &str, layout: Layout) -> Option<GuestKey> {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.clone().next()) {
        if let Some(evdev) = alnum(c) {
            return Some(GuestKey { evdev, shifted: c.is_ascii_uppercase() });
        }
        let table = match layout {
            Layout::Us => US,
            Layout::Japanese => JIS,
        };
        if let Some(&(_, evdev, shifted)) = table.iter().find(|(s, _, _)| *s == name) {
            return Some(GuestKey { evdev, shifted });
        }
    }
    let lower = name.to_ascii_lowercase();
    NAMED.iter().find(|(n, _)| *n == lower).map(|&(_, evdev)| GuestKey { evdev, shifted: false })
}

/// The X keysym the window's key `name` types, for displays that take keysyms only.
pub fn keysym(name: &str, shift: bool) -> u32 {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        let c = if c.is_ascii_alphabetic() && shift { c.to_ascii_uppercase() } else { c };
        // Latin-1 keysyms are their code points; others are 0x0100_0000 + code point.
        return if (c as u32) < 0x100 { c as u32 } else { 0x0100_0000 + c as u32 };
    }
    match name {
        "enter" => 0xff0d,
        "backspace" => 0xff08,
        "tab" => 0xff09,
        "escape" => 0xff1b,
        "delete" => 0xffff,
        "home" => 0xff50,
        "left" => 0xff51,
        "up" => 0xff52,
        "right" => 0xff53,
        "down" => 0xff54,
        "pageup" => 0xff55,
        "pagedown" => 0xff56,
        "end" => 0xff57,
        "insert" => 0xff63,
        "space" => 0x20,
        "shift" => 0xffe1,
        "control" => 0xffe3,
        "alt" => 0xffe9,
        "platform" => 0xffeb,
        "capslock" | "caps_lock" => 0xffe5,
        f if f.starts_with('f') && f.len() <= 3 => f[1..].parse::<u32>().ok().filter(|n| (1..=24).contains(n)).map(|n| 0xffbd + n).unwrap_or(0),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_digits_and_layouts() {
        assert_eq!(guest_key("a", Layout::Us), Some(GuestKey { evdev: 30, shifted: false }));
        assert_eq!(guest_key("A", Layout::Us), Some(GuestKey { evdev: 30, shifted: true }));
        assert_eq!(guest_key("1", Layout::Us).unwrap().evdev, 2);
        assert_eq!(guest_key("0", Layout::Japanese).unwrap().evdev, 11);
        assert_eq!(guest_key("m", Layout::Us).unwrap().evdev, 50);
        // Shift+2: `@` on US, `"` on JIS; `@` has a key of its own on JIS.
        assert_eq!(guest_key("@", Layout::Us), Some(GuestKey { evdev: 3, shifted: true }));
        assert_eq!(guest_key("\"", Layout::Japanese), Some(GuestKey { evdev: 3, shifted: true }));
        assert_eq!(guest_key("@", Layout::Japanese), Some(GuestKey { evdev: 26, shifted: false }));
        assert_eq!(guest_key("_", Layout::Japanese), Some(GuestKey { evdev: 89, shifted: true }));
        assert_eq!(guest_key("zenkaku_hankaku", Layout::Japanese).unwrap().evdev, 41);
        assert_eq!(guest_key("F5", Layout::Us).unwrap().evdev, 63);
        assert_eq!(guest_key("add", Layout::Us).unwrap().evdev, 78);
        assert_eq!(guest_key("nonsense", Layout::Us), None);
    }

    #[test]
    fn every_printable_ascii_has_a_key() {
        for layout in [Layout::Us, Layout::Japanese] {
            for c in '!'..='~' {
                assert!(guest_key(&c.to_string(), layout).is_some(), "{c:?} on {layout:?}");
            }
        }
    }

    #[test]
    fn keysyms() {
        assert_eq!(keysym("a", false), 'a' as u32);
        assert_eq!(keysym("a", true), 'A' as u32);
        assert_eq!(keysym("enter", false), 0xff0d);
        assert_eq!(keysym("f12", false), 0xffc9);
        assert_eq!(keysym("あ", false), 0x0100_3042);
    }
}
