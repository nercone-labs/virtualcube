//! Key names and Linux key codes (`linux/input-event-codes.h`), which the API uses for keys:
//! `ctrl+alt+delete` for people, `[29, 56, 111]` for the engine.

/// Every named key and its code. Several names may share a code.
const KEYS: &[(&str, u16)] = &[
    ("esc", 1),
    ("escape", 1),
    ("1", 2),
    ("2", 3),
    ("3", 4),
    ("4", 5),
    ("5", 6),
    ("6", 7),
    ("7", 8),
    ("8", 9),
    ("9", 10),
    ("0", 11),
    ("minus", 12),
    ("equal", 13),
    ("backspace", 14),
    ("tab", 15),
    ("q", 16),
    ("w", 17),
    ("e", 18),
    ("r", 19),
    ("t", 20),
    ("y", 21),
    ("u", 22),
    ("i", 23),
    ("o", 24),
    ("p", 25),
    ("leftbrace", 26),
    ("rightbrace", 27),
    ("enter", 28),
    ("return", 28),
    ("ctrl", 29),
    ("leftctrl", 29),
    ("control", 29),
    ("a", 30),
    ("s", 31),
    ("d", 32),
    ("f", 33),
    ("g", 34),
    ("h", 35),
    ("j", 36),
    ("k", 37),
    ("l", 38),
    ("semicolon", 39),
    ("apostrophe", 40),
    ("grave", 41),
    ("shift", 42),
    ("leftshift", 42),
    ("backslash", 43),
    ("z", 44),
    ("x", 45),
    ("c", 46),
    ("v", 47),
    ("b", 48),
    ("n", 49),
    ("m", 50),
    ("comma", 51),
    ("dot", 52),
    ("period", 52),
    ("slash", 53),
    ("rightshift", 54),
    ("kpasterisk", 55),
    ("alt", 56),
    ("leftalt", 56),
    ("space", 57),
    ("capslock", 58),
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
    ("numlock", 69),
    ("scrolllock", 70),
    ("kp7", 71),
    ("kp8", 72),
    ("kp9", 73),
    ("kpminus", 74),
    ("kp4", 75),
    ("kp5", 76),
    ("kp6", 77),
    ("kpplus", 78),
    ("kp1", 79),
    ("kp2", 80),
    ("kp3", 81),
    ("kp0", 82),
    ("kpdot", 83),
    ("f11", 87),
    ("f12", 88),
    ("kpenter", 96),
    ("rightctrl", 97),
    ("kpslash", 98),
    ("sysrq", 99),
    ("print", 99),
    ("printscreen", 99),
    ("rightalt", 100),
    ("altgr", 100),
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
    ("del", 111),
    ("pause", 119),
    ("meta", 125),
    ("super", 125),
    ("win", 125),
    ("leftmeta", 125),
    ("rightmeta", 126),
    ("menu", 127),
    ("compose", 127),
];

pub const KEY_LEFTSHIFT: u16 = 42;

/// The code of a key name (`ctrl`, `f12`, `a`…), in any case.
pub fn code(name: &str) -> Option<u16> {
    let lower = name.trim().to_ascii_lowercase();
    KEYS.iter().find(|(n, _)| *n == lower).map(|&(_, c)| c)
}

/// The name of a code.
pub fn name(code: u16) -> Option<&'static str> {
    KEYS.iter().find(|&&(_, c)| c == code).map(|&(n, _)| n)
}

/// Parses a combination, `ctrl+alt+delete`, into codes, pressed in order.
pub fn parse_combo(text: &str) -> Result<Vec<u16>, String> {
    let codes: Result<Vec<u16>, String> = text.split('+').map(|k| code(k).ok_or_else(|| format!("unknown key {k:?}"))).collect();
    let codes = codes?;
    if codes.is_empty() {
        return Err("no key".into());
    }
    Ok(codes)
}

/// The key that types `c` on a US keyboard, and whether it needs Shift; `None` for a
/// character no key types.
pub fn char_key(c: char) -> Option<(u16, bool)> {
    const SHIFTED: &[(char, char)] = &[
        ('!', '1'),
        ('@', '2'),
        ('#', '3'),
        ('$', '4'),
        ('%', '5'),
        ('^', '6'),
        ('&', '7'),
        ('*', '8'),
        ('(', '9'),
        (')', '0'),
        ('_', '-'),
        ('+', '='),
        ('{', '['),
        ('}', ']'),
        ('|', '\\'),
        (':', ';'),
        ('"', '\''),
        ('~', '`'),
        ('<', ','),
        ('>', '.'),
        ('?', '/'),
    ];
    let plain = |c: char| -> Option<u16> {
        Some(match c {
            'a'..='z' | '0'..='9' => code(&c.to_string())?,
            ' ' => 57,
            '\n' => 28,
            '\t' => 15,
            '-' => 12,
            '=' => 13,
            '[' => 26,
            ']' => 27,
            '\\' => 43,
            ';' => 39,
            '\'' => 40,
            '`' => 41,
            ',' => 51,
            '.' => 52,
            '/' => 53,
            _ => return None,
        })
    };
    if c.is_ascii_uppercase() {
        return Some((plain(c.to_ascii_lowercase())?, true));
    }
    if let Some(&(_, base)) = SHIFTED.iter().find(|(s, _)| *s == c) {
        return Some((plain(base)?, true));
    }
    Some((plain(c)?, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combos_and_chars() {
        assert_eq!(parse_combo("Ctrl+Alt+Delete").unwrap(), [29, 56, 111]);
        assert!(parse_combo("ctrl+nope").is_err());
        assert_eq!(char_key('A'), Some((30, true)));
        assert_eq!(char_key('?'), Some((53, true)));
        assert_eq!(char_key('\n'), Some((28, false)));
        assert_eq!(char_key('é'), None);
        assert_eq!(name(111), Some("delete"));
    }
}
