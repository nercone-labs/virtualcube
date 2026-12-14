//! The interface's languages: English, in which the text is written, and Japanese.
//!
//! Text is written in English and passed through [`t`] (or [`tf`], which fills in
//! `{name}`-style places); in Japanese the English text is the key of the translation in
//! [`ja`]. A text without a translation is shown in English, and a test checks that every
//! text in the sources has one.

mod ja;

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

/// The language preference.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LangChoice {
    /// From the environment (`LC_ALL`, `LC_MESSAGES`, `LANG`, `LANGUAGE`).
    #[default]
    System,
    English,
    Japanese,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    English,
    Japanese,
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

/// The language of the environment.
pub fn detect() -> Lang {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(v) = std::env::var(var)
            && !v.is_empty()
        {
            return from_locale(&v);
        }
    }
    // LANGUAGE is a priority list, consulted by gettext only when a locale is set; use its
    // first entry as a last resort.
    std::env::var("LANGUAGE").ok().and_then(|v| v.split(':').next().map(from_locale)).unwrap_or(Lang::English)
}

fn from_locale(locale: &str) -> Lang {
    if locale.starts_with("ja") { Lang::Japanese } else { Lang::English }
}

pub fn set(choice: LangChoice) {
    let lang = match choice {
        LangChoice::System => detect(),
        LangChoice::English => Lang::English,
        LangChoice::Japanese => Lang::Japanese,
    };
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

pub fn current() -> Lang {
    if CURRENT.load(Ordering::Relaxed) == Lang::Japanese as u8 { Lang::Japanese } else { Lang::English }
}

fn japanese() -> &'static HashMap<&'static str, &'static str> {
    static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    TABLE.get_or_init(|| ja::TABLE.iter().copied().collect())
}

/// `text` in the interface's language.
pub fn t(text: &'static str) -> &'static str {
    match current() {
        Lang::English => text,
        Lang::Japanese => japanese().get(text).copied().unwrap_or(text),
    }
}

/// `template` in the interface's language, with each `{name}` replaced by its value.
pub fn tf(template: &'static str, args: &[(&str, &dyn Display)]) -> String {
    let mut out = t(template).to_owned();
    for (name, value) in args {
        out = out.replace(&format!("{{{name}}}"), &value.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every text passed to `t` or `tf` as a literal has a Japanese translation, and every
    /// translation keeps the template's places.
    #[test]
    fn every_text_is_translated() {
        let table = japanese();
        let mut missing = Vec::new();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.extension().is_none_or(|e| e != "rs") || path.ends_with("ja.rs") {
                    continue;
                }
                let source = std::fs::read_to_string(&path).unwrap();
                for literal in literals(&source) {
                    if !table.contains_key(literal.as_str()) {
                        missing.push(format!("{}: {literal:?}", path.file_name().unwrap().to_string_lossy()));
                    }
                }
            }
        }
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "untranslated texts:\n{}", missing.join("\n"));
        for (en, ja) in ja::TABLE {
            for place in places(en) {
                assert!(ja.contains(&place), "{ja:?} lacks {place} of {en:?}");
            }
        }
        let mut keys: Vec<&str> = ja::TABLE.iter().map(|(en, _)| *en).collect();
        let n = keys.len();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), n, "a text is translated twice");
    }

    /// The string literals right after `t(` and `tf(` (also on the next line, where rustfmt
    /// puts a long one), unescaped as far as the sources need.
    fn literals(source: &str) -> Vec<String> {
        let mut out = Vec::new();
        // The markers are put together so that this function's own text has none.
        for name in ["t", "tf"] {
            let marker = format!("{name}(");
            let mut rest = source;
            while let Some(at) = rest.find(marker.as_str()) {
                // `t(` only as a whole word: not `get(` or `set(`.
                let before = rest[..at].chars().next_back();
                rest = &rest[at + marker.len()..];
                if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let Some(literal) = rest.trim_start().strip_prefix('"') else { continue };
                rest = literal;
                let mut lit = String::new();
                let mut chars = rest.chars();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some('n') => lit.push('\n'),
                            Some(other) => lit.push(other),
                            None => break,
                        },
                        c => lit.push(c),
                    }
                }
                out.push(lit);
            }
        }
        out
    }

    fn places(text: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            let Some(end) = rest[start..].find('}') else { break };
            out.push(rest[start..start + end + 1].to_owned());
            rest = &rest[start + end + 1..];
        }
        out
    }

    #[test]
    fn fills_places() {
        set(LangChoice::English);
        assert_eq!(tf("Created {name}.", &[("name", &"vm")]), "Created vm.");
        assert_eq!(from_locale("ja_JP.UTF-8"), Lang::Japanese);
        assert_eq!(from_locale("C.UTF-8"), Lang::English);
    }
}
