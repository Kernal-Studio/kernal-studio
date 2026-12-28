//! Keywords of a language (BASIC V2, assembler directives…), read from the
//! `keywords.toml` part of a documentation pack: the editor shows them in
//! its hover help and F1 opens their section.
//!
//! ```toml
//! language = "basic-v2"
//!
//! [[keyword]]
//! name = "PRINT"
//! abbrev = "?"
//! token = 0x99
//! syntax = "PRINT [expression] [; | ,] …"
//! summary = "Writes values on the screen."
//! link = "basic-v2#print"
//! ```

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Keyword {
    pub name: String,
    /// Shortened form typed on the C64 (`?` for `PRINT`, `pO` for `POKE`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub abbrev: Option<String>,
    /// Token byte in a tokenized program.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syntax: Option<String>,
    pub summary: String,
    /// Longer explanation, in Markdown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Section of a manual, `manual#anchor`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Title, without its number, of the section of the `link` manual that
    /// describes the keyword: for manuals whose anchors are not stable
    /// (converted documents), the section is found by its title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Keywords {
    /// `basic-v2`, `kickass`, `6510`…
    pub language: String,
    #[serde(default, rename = "keyword")]
    pub keywords: Vec<Keyword>,
}

impl Keyword {
    /// Anchor of its generated page: `print`, `chr` for `CHR$`, `print-file`
    /// for `PRINT#`, `byte-function` for `byte()`, `plus` for `+`.
    pub fn anchor(&self) -> String {
        let named = match self.name.as_str() {
            "+" => "plus",
            "-" => "minus",
            "*" => "times",
            "/" => "divide",
            "^" => "power",
            ">" => "greater",
            "=" => "equal",
            "<" => "less",
            _ => "",
        };
        if !named.is_empty() {
            return named.into();
        }
        let mut anchor = crate::model::slug(&self.name);
        if self.name.ends_with('#') {
            anchor.push_str("-file");
        }
        // Next to the directive of the same name (`.byte` and `byte()`).
        if self.name.ends_with("()") {
            anchor.push_str("-function");
        }
        if anchor.is_empty() {
            anchor = format!("token-{:02x}", self.token.unwrap_or(0));
        }
        anchor
    }
}

impl Keywords {
    /// Keyword written `word` (case ignored, `$` and `(` kept: `CHR$`,
    /// `TAB(`; a directive is found with or without its dot).
    pub fn lookup(&self, word: &str) -> Option<&Keyword> {
        self.keywords
            .iter()
            .find(|k| k.name.eq_ignore_ascii_case(word))
            .or_else(|| {
                let bare = word.trim_start_matches('.');
                self.keywords
                    .iter()
                    .find(|k| k.name.trim_start_matches('.').eq_ignore_ascii_case(bare))
            })
    }

    /// Problems: duplicated names or tokens.
    pub fn check(&self) -> Vec<String> {
        let mut problems = Vec::new();
        let mut names = std::collections::HashSet::new();
        let mut tokens = std::collections::HashSet::new();
        for k in &self.keywords {
            if !names.insert(k.name.to_ascii_uppercase()) {
                problems.push(format!("keyword {} is defined twice", k.name));
            }
            if let Some(t) = k.token
                && !tokens.insert(t)
            {
                problems.push(format!("token ${t:02X} is used twice"));
            }
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_ignores_case() {
        let k: Keywords = toml::from_str(
            r#"
            language = "basic-v2"
            [[keyword]]
            name = "PRINT"
            abbrev = "?"
            token = 0x99
            summary = "Writes on the screen."
            [[keyword]]
            name = "CHR$"
            token = 0xC7
            summary = "Character of a code."
            "#,
        )
        .unwrap();
        assert_eq!(k.lookup("print").unwrap().token, Some(0x99));
        assert_eq!(k.lookup("chr$").unwrap().name, "CHR$");
        assert!(k.check().is_empty());
        let kw = |name: &str| Keyword {
            name: name.into(),
            abbrev: None,
            token: Some(0xAA),
            syntax: None,
            summary: String::new(),
            description: None,
            link: None,
            section: None,
        };
        assert_eq!(kw("CHR$").anchor(), "chr");
        assert_eq!(kw("PRINT#").anchor(), "print-file");
        assert_eq!(kw("byte()").anchor(), "byte-function");
        assert_eq!(kw("TAB(").anchor(), "tab");
        assert_eq!(kw("+").anchor(), "plus");
        assert_eq!(kw("TAB(").anchor(), "tab");
    }
}
