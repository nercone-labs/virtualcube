//! Key codes: the protocol sends Linux evdev codes (`KEY_*` of `linux/input-event-codes.h`),
//! which name physical keys independently of the layout. This module maps them to PC/AT
//! scan codes (set 1, as QEMU's "qnum" and Windows' `SendInput` take them) and from the key
//! names of the host UI.
//!
//! The scan codes follow [keycodemapdb](https://gitlab.com/keycodemap/keycodemapdb), the
//! table QEMU, gtk-vnc and SPICE share, so a code given to QEMU means the key it means to
//! them. Where Windows reads a code differently, the Windows agent sends a virtual key
//! instead ([`windows_virtual_key`]).
//!
//! # Names
//!
//! [`evdev_from_name`] takes names case-insensitively. The names, by group (aliases in
//! parentheses):
//!
//! - Letters and digits: `a`..`z`, `0`..`9`.
//! - Symbols, by the unshifted symbol on a US layout: `-` `=` `[` `]` `\` `;` `'` `` ` ``
//!   `,` `.` `/` (and their shifted symbols, through [`unshifted`]).
//! - Editing: `escape` (`esc`), `enter` (`return`), `backspace`, `tab`, `space`, `insert`
//!   (`ins`), `delete` (`del`), `home`, `end`, `pageup` (`pgup`), `pagedown` (`pgdn`), `up`,
//!   `down`, `left`, `right`.
//! - Modifiers: `shift`, `rightshift`, `control` (`ctrl`), `rightcontrol` (`rightctrl`),
//!   `alt`, `rightalt` (`altgr`), `platform` (`super`, `cmd`, `meta`, `win`),
//!   `rightplatform`, `menu` (`contextmenu`, `apps`).
//! - Locks and system keys: `capslock`, `numlock`, `scrolllock`, `printscreen` (`print`,
//!   `sysrq`), `pause` (`break`).
//! - Function keys: `f1`..`f24`.
//! - Keypad: `kp0`..`kp9`, `kpdot` (`kpdecimal`), `kpenter`, `kpplus` (`kpadd`), `kpminus`
//!   (`kpsubtract`), `kpasterisk` (`kpmultiply`), `kpslash` (`kpdivide`), `kpequal`,
//!   `kpcomma`, `kpjpcomma`.
//! - International: `intlbackslash` (`102nd`; the key left of Z on ISO keyboards), `ro`,
//!   `yen`, `henkan`, `muhenkan`, `katakanahiragana` (`kana`), `katakana`, `hiragana`,
//!   `zenkakuhankaku`, `hangul` (`hangeul`, `lang1`), `hanja` (`lang2`).
//! - Media and volume: `mute` (`volumemute`), `volumedown`, `volumeup`, `playpause`
//!   (`mediaplaypause`), `stopcd` (`mediastop`), `nextsong` (`medianext`), `previoussong`
//!   (`mediaprevious`), `mediaselect`.
//! - Browser and launch: `browserback`, `browserforward`, `browserrefresh`, `browserstop`,
//!   `browsersearch`, `browserfavorites`, `browserhome`, `mail`, `calculator`, `computer`.
//! - Power: `power`, `sleep`, `wake`.

/// One key: its evdev code, its set-1 scan code (0xE0xx for extended keys), and the name the
/// host UI uses for it.
struct Key {
    evdev: u16,
    scancode: u16,
    name: &'static str,
}

macro_rules! keys {
    ($(($evdev:expr, $scan:expr, $name:expr)),* $(,)?) => {
        const KEYS: &[Key] = &[$(Key { evdev: $evdev, scancode: $scan, name: $name }),*];
    };
}

/// evdev `KEY_PAUSE`. Pause has no make and break code of its own in set 1 (it sends
/// `E1 1D 45 E1 9D C5` when pressed, nothing when released); like QEMU, the table gives it
/// `E0 46`, which a PC keyboard sends for Ctrl+Break. The Windows agent sends `VK_PAUSE`
/// for it instead.
pub const KEY_PAUSE: u16 = 119;

keys![
    (1, 0x01, "escape"),
    (2, 0x02, "1"),
    (3, 0x03, "2"),
    (4, 0x04, "3"),
    (5, 0x05, "4"),
    (6, 0x06, "5"),
    (7, 0x07, "6"),
    (8, 0x08, "7"),
    (9, 0x09, "8"),
    (10, 0x0A, "9"),
    (11, 0x0B, "0"),
    (12, 0x0C, "-"),
    (13, 0x0D, "="),
    (14, 0x0E, "backspace"),
    (15, 0x0F, "tab"),
    (16, 0x10, "q"),
    (17, 0x11, "w"),
    (18, 0x12, "e"),
    (19, 0x13, "r"),
    (20, 0x14, "t"),
    (21, 0x15, "y"),
    (22, 0x16, "u"),
    (23, 0x17, "i"),
    (24, 0x18, "o"),
    (25, 0x19, "p"),
    (26, 0x1A, "["),
    (27, 0x1B, "]"),
    (28, 0x1C, "enter"),
    (29, 0x1D, "control"),
    (30, 0x1E, "a"),
    (31, 0x1F, "s"),
    (32, 0x20, "d"),
    (33, 0x21, "f"),
    (34, 0x22, "g"),
    (35, 0x23, "h"),
    (36, 0x24, "j"),
    (37, 0x25, "k"),
    (38, 0x26, "l"),
    (39, 0x27, ";"),
    (40, 0x28, "'"),
    (41, 0x29, "`"),
    (42, 0x2A, "shift"),
    (43, 0x2B, "\\"),
    (44, 0x2C, "z"),
    (45, 0x2D, "x"),
    (46, 0x2E, "c"),
    (47, 0x2F, "v"),
    (48, 0x30, "b"),
    (49, 0x31, "n"),
    (50, 0x32, "m"),
    (51, 0x33, ","),
    (52, 0x34, "."),
    (53, 0x35, "/"),
    (54, 0x36, "rightshift"),
    (55, 0x37, "kpasterisk"),
    (56, 0x38, "alt"),
    (57, 0x39, "space"),
    (58, 0x3A, "capslock"),
    (59, 0x3B, "f1"),
    (60, 0x3C, "f2"),
    (61, 0x3D, "f3"),
    (62, 0x3E, "f4"),
    (63, 0x3F, "f5"),
    (64, 0x40, "f6"),
    (65, 0x41, "f7"),
    (66, 0x42, "f8"),
    (67, 0x43, "f9"),
    (68, 0x44, "f10"),
    (69, 0x45, "numlock"),
    (70, 0x46, "scrolllock"),
    (71, 0x47, "kp7"),
    (72, 0x48, "kp8"),
    (73, 0x49, "kp9"),
    (74, 0x4A, "kpminus"),
    (75, 0x4B, "kp4"),
    (76, 0x4C, "kp5"),
    (77, 0x4D, "kp6"),
    (78, 0x4E, "kpplus"),
    (79, 0x4F, "kp1"),
    (80, 0x50, "kp2"),
    (81, 0x51, "kp3"),
    (82, 0x52, "kp0"),
    (83, 0x53, "kpdot"),
    (85, 0x76, "zenkakuhankaku"),
    (86, 0x56, "intlbackslash"),
    (87, 0x57, "f11"),
    (88, 0x58, "f12"),
    (89, 0x73, "ro"),
    (90, 0x78, "katakana"),
    (91, 0x77, "hiragana"),
    (92, 0x79, "henkan"),
    (93, 0x70, "katakanahiragana"),
    (94, 0x7B, "muhenkan"),
    (95, 0x5C, "kpjpcomma"),
    (96, 0xE01C, "kpenter"),
    (97, 0xE01D, "rightcontrol"),
    (98, 0xE035, "kpslash"),
    // KEY_SYSRQ is the Print Screen key. keycodemapdb gives it 0x54 (what the key sends with
    // Alt held), which QEMU and Windows both read as Print Screen.
    (99, 0x54, "printscreen"),
    (100, 0xE038, "rightalt"),
    (102, 0xE047, "home"),
    (103, 0xE048, "up"),
    (104, 0xE049, "pageup"),
    (105, 0xE04B, "left"),
    (106, 0xE04D, "right"),
    (107, 0xE04F, "end"),
    (108, 0xE050, "down"),
    (109, 0xE051, "pagedown"),
    (110, 0xE052, "insert"),
    (111, 0xE053, "delete"),
    (113, 0xE020, "mute"),
    (114, 0xE02E, "volumedown"),
    (115, 0xE030, "volumeup"),
    (116, 0xE05E, "power"),
    (117, 0x59, "kpequal"),
    (KEY_PAUSE, 0xE046, "pause"),
    (121, 0x7E, "kpcomma"),
    // Hangul and Hanja send one byte when pressed and nothing when released.
    (122, 0xF2, "hangul"),
    (123, 0xF1, "hanja"),
    (124, 0x7D, "yen"),
    (125, 0xE05B, "platform"),
    (126, 0xE05C, "rightplatform"),
    (127, 0xE05D, "menu"),
    (128, 0xE068, "browserstop"),
    (140, 0xE021, "calculator"),
    (142, 0xE05F, "sleep"),
    (143, 0xE063, "wake"),
    (155, 0xE06C, "mail"),
    (156, 0xE066, "browserfavorites"),
    (157, 0xE06B, "computer"),
    (158, 0xE06A, "browserback"),
    (159, 0xE069, "browserforward"),
    (163, 0xE019, "nextsong"),
    (164, 0xE022, "playpause"),
    (165, 0xE010, "previoussong"),
    (166, 0xE024, "stopcd"),
    (172, 0xE032, "browserhome"),
    (173, 0xE067, "browserrefresh"),
    (183, 0x5D, "f13"),
    (184, 0x5E, "f14"),
    (185, 0x5F, "f15"),
    (186, 0x55, "f16"),
    (187, 0xE003, "f17"),
    (188, 0xE077, "f18"),
    (189, 0xE004, "f19"),
    (190, 0x5A, "f20"),
    (191, 0x74, "f21"),
    (192, 0xE079, "f22"),
    (193, 0x6D, "f23"),
    (194, 0x6F, "f24"),
    (217, 0xE065, "browsersearch"),
    (226, 0xE06D, "mediaselect"),
];

/// Other names for keys, as other toolkits and habits name them.
const ALIASES: &[(&str, &str)] = &[
    ("super", "platform"),
    ("cmd", "platform"),
    ("command", "platform"),
    ("meta", "platform"),
    ("win", "platform"),
    ("windows", "platform"),
    ("ctrl", "control"),
    ("rightctrl", "rightcontrol"),
    ("altgr", "rightalt"),
    ("option", "alt"),
    ("esc", "escape"),
    ("return", "enter"),
    ("del", "delete"),
    ("ins", "insert"),
    ("pgup", "pageup"),
    ("pgdn", "pagedown"),
    ("contextmenu", "menu"),
    ("apps", "menu"),
    ("print", "printscreen"),
    ("sysrq", "printscreen"),
    ("break", "pause"),
    ("kpdecimal", "kpdot"),
    ("kpadd", "kpplus"),
    ("kpsubtract", "kpminus"),
    ("kpmultiply", "kpasterisk"),
    ("kpdivide", "kpslash"),
    ("102nd", "intlbackslash"),
    ("kana", "katakanahiragana"),
    ("hangeul", "hangul"),
    ("lang1", "hangul"),
    ("lang2", "hanja"),
    ("volumemute", "mute"),
    ("mediaplaypause", "playpause"),
    ("mediastop", "stopcd"),
    ("medianext", "nextsong"),
    ("mediaprevious", "previoussong"),
];

/// The evdev code of a key named as the host UI names it ("a", "enter", "f5", "shift",
/// "kp7", "volumeup"; see the module documentation for every name).
pub fn evdev_from_name(name: &str) -> Option<u16> {
    let name = ALIASES.iter().find(|(alias, _)| alias.eq_ignore_ascii_case(name)).map_or_else(|| unshifted(name), |(_, to)| *to);
    KEYS.iter().find(|k| k.name.eq_ignore_ascii_case(name)).map(|k| k.evdev)
}

/// The name [`evdev_from_name`] takes for an evdev code.
pub fn name_from_evdev(evdev: u16) -> Option<&'static str> {
    KEYS.iter().find(|k| k.evdev == evdev).map(|k| k.name)
}

/// The key that types `symbol` with Shift on a US layout (`:` is typed with `;`), since some
/// platforms name a key by the symbol it typed. Anything else is returned as it is.
pub fn unshifted(symbol: &str) -> &str {
    match symbol {
        "~" => "`",
        "!" => "1",
        "@" => "2",
        "#" => "3",
        "$" => "4",
        "%" => "5",
        "^" => "6",
        "&" => "7",
        "*" => "8",
        "(" => "9",
        ")" => "0",
        "_" => "-",
        "+" => "=",
        "{" => "[",
        "}" => "]",
        "|" => "\\",
        ":" => ";",
        "\"" => "'",
        "<" => ",",
        ">" => ".",
        "?" => "/",
        other => other,
    }
}

/// The set-1 scan code of an evdev code: the low byte, and whether it has the 0xE0 prefix.
///
/// For [`KEY_PAUSE`] this is `(0x46, true)`, QEMU's code for Pause (see there): a guest that
/// injects scan codes itself must send Pause its own way.
pub fn scancode_from_evdev(evdev: u16) -> Option<(u8, bool)> {
    KEYS.iter().find(|k| k.evdev == evdev).map(|k| ((k.scancode & 0xFF) as u8, k.scancode > 0xFF))
}

/// The Windows virtual key to inject for an evdev code, for the keys whose set-1 scan code
/// Windows reads as another key or not at all: Pause, Num Lock (whose scan code Windows
/// shares with Pause), F13 to F24 (Windows has them at 0x64..0x76), and Hangul and Hanja.
/// `None` for the rest, which are injected by scan code.
pub fn windows_virtual_key(evdev: u16) -> Option<u16> {
    Some(match evdev {
        KEY_PAUSE => 0x13,               // VK_PAUSE
        69 => 0x90,                      // VK_NUMLOCK
        183..=194 => evdev - 183 + 0x7C, // VK_F13..VK_F24
        122 => 0x15,                     // VK_HANGUL
        123 => 0x19,                     // VK_HANJA
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mappings() {
        assert_eq!(evdev_from_name("a"), Some(30));
        assert_eq!(evdev_from_name("Enter"), Some(28));
        assert_eq!(evdev_from_name("cmd"), Some(125));
        assert_eq!(scancode_from_evdev(30), Some((0x1E, false)));
        assert_eq!(scancode_from_evdev(103), Some((0x48, true)));
        assert_eq!(evdev_from_name("nonsense"), None);
        assert_eq!(evdev_from_name(":"), evdev_from_name(";"));
        assert_eq!(evdev_from_name("B"), evdev_from_name("b"));
        assert!(evdev_from_name("_").is_some());
        // The keypad, and keys that are easy to get wrong.
        assert_eq!(evdev_from_name("kp0"), Some(82));
        assert_eq!(evdev_from_name("kpenter"), Some(96));
        assert_eq!(scancode_from_evdev(96), Some((0x1C, true)));
        assert_eq!(scancode_from_evdev(98), Some((0x35, true)));
        assert_eq!(scancode_from_evdev(55), Some((0x37, false)));
        assert_eq!(scancode_from_evdev(54), Some((0x36, false)));
        assert_eq!(scancode_from_evdev(86), Some((0x56, false)));
        assert_eq!(scancode_from_evdev(93), Some((0x70, false)));
        assert_eq!(scancode_from_evdev(KEY_PAUSE), Some((0x46, true)));
        assert_eq!(scancode_from_evdev(113), Some((0x20, true)));
        assert_eq!(evdev_from_name("volumeup"), Some(115));
        assert_eq!(evdev_from_name("F24"), Some(194));
        assert_eq!(evdev_from_name("altgr"), Some(100));
        assert_eq!(name_from_evdev(82), Some("kp0"));
        assert_eq!(windows_virtual_key(183), Some(0x7C));
        assert_eq!(windows_virtual_key(194), Some(0x87));
        assert_eq!(windows_virtual_key(30), None);
    }

    #[test]
    fn codes_are_unique() {
        for (i, a) in KEYS.iter().enumerate() {
            for b in &KEYS[i + 1..] {
                assert_ne!(a.evdev, b.evdev, "{} and {}", a.name, b.name);
                assert_ne!(a.scancode, b.scancode, "{} and {}", a.name, b.name);
                assert!(!a.name.eq_ignore_ascii_case(b.name));
            }
        }
    }

    #[test]
    fn aliases_name_keys() {
        for (alias, to) in ALIASES {
            assert!(KEYS.iter().any(|k| k.name == *to), "{alias} -> {to}");
            assert!(!KEYS.iter().any(|k| k.name.eq_ignore_ascii_case(alias)), "{alias} is a key's own name");
        }
        for k in KEYS {
            assert_eq!(evdev_from_name(k.name), Some(k.evdev), "{}", k.name);
            assert_eq!(name_from_evdev(k.evdev), Some(k.name));
        }
    }
}
