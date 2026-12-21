//! Languages of the interface.
//!
//! The source text is German. Every text shown goes through [`tr`], which looks it up in the table of
//! the chosen language (`assets/lang/<code>.json`, German text as the key) and falls back to the German.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Code, the language's own name, and its table. German has none.
pub const LANGS: &[(&str, &str, &str)] = &[
    ("de", "Deutsch", ""),
    ("en", "English", include_str!("../assets/lang/en.json")),
    ("zh", "中文", include_str!("../assets/lang/zh.json")),
    ("hi", "हिन्दी", include_str!("../assets/lang/hi.json")),
    ("es", "Español", include_str!("../assets/lang/es.json")),
    ("fr", "Français", include_str!("../assets/lang/fr.json")),
    ("ar", "العربية", include_str!("../assets/lang/ar.json")),
];

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static TABLES: OnceLock<Vec<HashMap<&'static str, &'static str>>> = OnceLock::new();

fn tables() -> &'static Vec<HashMap<&'static str, &'static str>> {
    TABLES.get_or_init(|| {
        LANGS
            .iter()
            .map(|(code, _, json)| {
                let parsed: HashMap<String, String> = serde_json::from_str(json).unwrap_or_default();
                // The interface is laid out from the left. A right-to-left text is kept in one piece that
                // reads from the right, inside a line that starts on the left: so it stays where the
                // layout measured it, and its punctuation stays on the correct side.
                let rtl = *code == "ar";
                parsed
                    .into_iter()
                    .filter(|(_, v)| !v.is_empty())
                    .map(|(k, v)| (&*k.leak(), &*(if rtl { format!("\u{200e}\u{2067}{v}\u{2069}") } else { v }).leak()))
                    .collect()
            })
            .collect()
    })
}

/// Index into [`LANGS`] for a code such as "en" or "en-US"; German when it is not known.
pub fn index_of(code: &str) -> usize {
    let short = code.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
    LANGS.iter().position(|(c, _, _)| *c == short).unwrap_or(0)
}

/// The language Windows shows its own interface in, as an index; English when Machdock does not have it.
pub fn system() -> usize {
    let mut buf = [0u16; 85];
    // SAFETY: the buffer is as long as the documented maximum.
    let n = unsafe { windows_sys::Win32::Globalization::GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    let name = String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize]);
    let short = name.split('-').next().unwrap_or("").to_ascii_lowercase();
    LANGS.iter().position(|(c, _, _)| *c == short).unwrap_or(1)
}

/// Chooses the language: a code from the settings, or the system's when that is empty.
pub fn set(code: &str) {
    CURRENT.store(if code.is_empty() { system() } else { index_of(code) }, Ordering::Relaxed);
}

pub fn current() -> usize {
    CURRENT.load(Ordering::Relaxed)
}

/// The text in the chosen language.
pub fn tr(s: &str) -> &str {
    let i = current();
    if i == 0 {
        return s;
    }
    tables()[i].get(s).copied().unwrap_or(s)
}

fn lookup(lang: usize, s: &str) -> &str {
    if lang == 0 { s } else { tables()[lang].get(s).copied().unwrap_or(s) }
}

/// Puts `args` into the places `{}` (in order) or `{0}`, `{1}` … of a text.
pub fn fill(template: &str, args: &[&dyn Display]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut next = 0;
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find('}') {
            Some(close) if after[..close].chars().all(|c| c.is_ascii_digit()) => {
                let i = if close == 0 {
                    next += 1;
                    next - 1
                } else {
                    after[..close].parse().unwrap_or(usize::MAX)
                };
                match args.get(i) {
                    Some(a) => out.push_str(&a.to_string()),
                    None => out.push_str(&rest[open..open + close + 2]),
                }
                rest = &after[close + 1..];
            }
            _ => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A text with places for values, in the chosen language: `tf!("{} von {}", a, b)`.
#[macro_export]
macro_rules! tf {
    ($t:literal $(, $a:expr)* $(,)?) => {
        $crate::i18n::fill($crate::i18n::tr($t), &[$(&$a as &dyn std::fmt::Display),*])
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_go_into_their_places() {
        assert_eq!(fill("{} von {}", &[&1, &"zwei"]), "1 von zwei");
        assert_eq!(fill("{1} of {0}", &[&1, &"two"]), "two of 1");
        assert_eq!(fill("{} und {} und {}", &[&1]), "1 und {} und {}");
        assert_eq!(fill("50 % {x} {", &[]), "50 % {x} {");
    }

    #[test]
    fn language_codes_are_known() {
        assert_eq!(index_of("en-US"), 1);
        assert_eq!(index_of("ar"), 6);
        assert_eq!(index_of("xx"), 0);
    }

    #[test]
    fn every_table_is_valid_and_keeps_the_places() {
        for (code, _, json) in LANGS.iter().skip(1) {
            let t: HashMap<String, String> = serde_json::from_str(json).unwrap_or_else(|e| panic!("{code}: {e}"));
            for (k, v) in &t {
                let places = |s: &str| s.matches('{').count();
                assert_eq!(places(k), places(v), "{code}: {k}");
            }
        }
        assert_eq!(lookup(0, "Öffnen"), "Öffnen");
    }
}
