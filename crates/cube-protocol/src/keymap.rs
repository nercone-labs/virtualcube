//! Key codes: the protocol sends Linux evdev codes (`KEY_*` of `linux/input-event-codes.h`),
//! which name physical keys independently of the layout. This module maps them to PC/AT
//! scan codes (set 1, what Windows' `SendInput` takes) and from the key names of the host UI.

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
    (87, 0x57, "f11"),
    (88, 0x58, "f12"),
    (69, 0x45, "numlock"),
    (70, 0x46, "scrolllock"),
    (89, 0x73, "ro"),
    (92, 0x79, "henkan"),
    (94, 0x7B, "muhenkan"),
    (124, 0x7D, "yen"),
    (97, 0xE01D, "rightcontrol"),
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
    (119, 0xE11D, "pause"),
    (99, 0xE037, "printscreen"),
    (125, 0xE05B, "platform"),
    (126, 0xE05C, "rightplatform"),
    (127, 0xE05D, "menu"),
];

/// The evdev code of a key named as the host UI names it ("a", "enter", "f5", "shift").
pub fn evdev_from_name(name: &str) -> Option<u16> {
    let name = match name {
        "super" | "cmd" | "meta" | "win" => "platform",
        "ctrl" => "control",
        "esc" => "escape",
        "return" => "enter",
        "del" => "delete",
        other => unshifted(other),
    };
    KEYS.iter().find(|k| k.name.eq_ignore_ascii_case(name)).map(|k| k.evdev)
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
pub fn scancode_from_evdev(evdev: u16) -> Option<(u8, bool)> {
    KEYS.iter().find(|k| k.evdev == evdev).map(|k| ((k.scancode & 0xFF) as u8, k.scancode > 0xFF))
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
    }

    #[test]
    fn codes_are_unique() {
        for (i, a) in KEYS.iter().enumerate() {
            for b in &KEYS[i + 1..] {
                assert_ne!(a.evdev, b.evdev, "{} and {}", a.name, b.name);
                assert_ne!(a.name, b.name);
            }
        }
    }
}
