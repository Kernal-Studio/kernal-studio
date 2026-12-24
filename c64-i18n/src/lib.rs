//! Translations of Kernal Studio.
//!
//! The source text is English and is the lookup key: `tr!("Open project")`
//! returns the text in the current language, falling back to English when a
//! catalog has no entry. Catalogs are TOML files in `locales/<lang>/*.toml`,
//! one flat table `"English text" = "translation"` per file, embedded at
//! build time (see `build.rs`).
//!
//! Placeholders are named, in braces: `tr!("Saved {path}", path = p.display())`.
//! Translations must keep the same placeholders. `{{` and `}}` give literal
//! braces. Format specs are not supported: format the value first
//! (`addr = format!("${a:04X}")`).
//!
//! In a `const` or a `static`, mark the text with [`tr_noop!`] and translate
//! it where it is shown with [`translate`].

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

include!(concat!(env!("OUT_DIR"), "/catalogs.rs"));

/// A language of the user interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lang {
    /// English, the source language.
    En,
    Fr,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::En, Lang::Fr];

    /// ISO 639-1 code, as written in `c64.toml` and in `locales/`.
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Fr => "fr",
        }
    }

    /// Name of the language in that language, for a language selector.
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Fr => "Français",
        }
    }

    /// Language from a code or a locale (`fr`, `fr-FR`, `fr_CA.UTF-8`).
    pub fn from_code(code: &str) -> Option<Lang> {
        let primary = code
            .split(['-', '_', '.', '@'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        Lang::ALL.into_iter().find(|l| l.code() == primary)
    }

    fn index(self) -> u8 {
        self as u8
    }

    fn from_index(i: u8) -> Lang {
        Lang::ALL.get(i as usize).copied().unwrap_or(Lang::En)
    }
}

/// Language of the system: the first preferred locale that Kernal Studio
/// knows, English otherwise.
pub fn system_lang() -> Lang {
    sys_locale::get_locales()
        .find_map(|l| Lang::from_code(&l))
        .unwrap_or(Lang::En)
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

/// Sets the language used by [`tr!`] from now on.
pub fn set_lang(lang: Lang) {
    CURRENT.store(lang.index(), Ordering::Relaxed);
}

/// Current language.
pub fn lang() -> Lang {
    Lang::from_index(CURRENT.load(Ordering::Relaxed))
}

type Catalog = HashMap<String, String>;

fn catalogs() -> &'static HashMap<&'static str, Catalog> {
    static CATALOGS_BY_LANG: OnceLock<HashMap<&'static str, Catalog>> = OnceLock::new();
    CATALOGS_BY_LANG.get_or_init(|| {
        let mut all: HashMap<&'static str, Catalog> = HashMap::new();
        for (lang, file, text) in CATALOGS {
            match parse_catalog(text) {
                Ok(entries) => all.entry(lang).or_default().extend(entries),
                Err(e) => eprintln!("locales/{lang}/{file}: {e}"),
            }
        }
        all
    })
}

/// Entries of one catalog file.
pub fn parse_catalog(text: &str) -> Result<Vec<(String, String)>, String> {
    let table: toml::Table = toml::from_str(text).map_err(|e| e.to_string())?;
    table
        .into_iter()
        .map(|(k, v)| match v {
            toml::Value::String(s) => Ok((k, s)),
            other => Err(format!(
                "\"{k}\": expected a string, found {}",
                other.type_str()
            )),
        })
        .collect()
}

/// Every catalog file, as `(lang, file name, content)`.
pub fn catalog_files() -> &'static [(&'static str, &'static str, &'static str)] {
    CATALOGS
}

/// Text `english` in `lang`; English if there is no translation.
pub fn translate_to(lang: Lang, english: &'static str) -> &'static str {
    if lang == Lang::En {
        return english;
    }
    catalogs()
        .get(lang.code())
        .and_then(|c| c.get(english))
        .map_or(english, String::as_str)
}

/// Text `english` in the current language.
pub fn translate(english: &'static str) -> &'static str {
    translate_to(lang(), english)
}

/// Replaces the `{name}` placeholders of `template`; `{{` and `}}` give
/// braces. An unknown placeholder is kept as is.
pub fn format(template: &str, args: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(i) = rest.find(['{', '}']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if tail.starts_with("{{") || tail.starts_with("}}") {
            out.push_str(&tail[..1]);
            rest = &tail[2..];
        } else if tail.starts_with('{')
            && let Some(end) = tail.find('}')
            && let Some((_, value)) = args.iter().find(|(n, _)| *n == &tail[1..end])
        {
            out.push_str(&value.to_string());
            rest = &tail[end + 1..];
        } else {
            out.push_str(&tail[..1]);
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out
}

/// Names of the placeholders of a template, in order of appearance.
pub fn placeholders(template: &str) -> Vec<&str> {
    let mut names = Vec::new();
    let mut rest = template;
    while let Some(i) = rest.find(['{', '}']) {
        let tail = &rest[i..];
        if tail.starts_with("{{") || tail.starts_with("}}") {
            rest = &tail[2..];
        } else if tail.starts_with('{')
            && let Some(end) = tail.find('}')
        {
            names.push(&tail[1..end]);
            rest = &tail[end + 1..];
        } else {
            rest = &tail[1..];
        }
    }
    names
}

/// Translated text. The argument must be a string literal in English:
///
/// - `tr!("Open project")` gives a `&'static str`;
/// - `tr!("Saved {path}", path = p.display())` gives a `String`.
#[macro_export]
macro_rules! tr {
    ($text:literal $(,)?) => {
        $crate::translate($text)
    };
    ($text:literal, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::format(
            $crate::translate($text),
            &[$((stringify!($name), &$value as &dyn ::std::fmt::Display)),+],
        )
    };
}

/// Marks an English text for translation without translating it, where
/// [`tr!`] cannot run (in a `const` or a `static`). The value is the literal
/// itself; translate it when it is shown, with [`translate`].
///
/// ```
/// use c64_i18n::{tr_noop, translate};
/// const LABEL: &str = tr_noop!("Open project");
/// let shown = translate(LABEL);
/// # let _ = shown;
/// ```
#[macro_export]
macro_rules! tr_noop {
    ($text:literal $(,)?) => {
        $text
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_codes() {
        assert_eq!(Lang::from_code("fr"), Some(Lang::Fr));
        assert_eq!(Lang::from_code("fr-FR"), Some(Lang::Fr));
        assert_eq!(Lang::from_code("fr_CA.UTF-8"), Some(Lang::Fr));
        assert_eq!(Lang::from_code("EN_us"), Some(Lang::En));
        assert_eq!(Lang::from_code("de-DE"), None);
        assert_eq!(Lang::from_code(""), None);
    }

    #[test]
    fn placeholders_are_replaced() {
        let n = 3;
        assert_eq!(
            format("{n} files in {dir}", &[("n", &n), ("dir", &"src")]),
            "3 files in src"
        );
        assert_eq!(format("{{x}} {y}", &[]), "{x} {y}");
        assert_eq!(format("a } b {", &[]), "a } b {");
        assert_eq!(placeholders("{a} {{b}} {c}"), ["a", "c"]);
    }

    #[test]
    fn english_is_returned_without_translation() {
        assert_eq!(translate_to(Lang::En, "Open"), "Open");
        assert_eq!(
            translate_to(Lang::Fr, "No such text in any catalog"),
            "No such text in any catalog"
        );
    }
}
