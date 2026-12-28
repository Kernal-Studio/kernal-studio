//! Document model shared by all the manuals. It is serialized as JSON in
//! the `manual.json` part of a documentation pack (see [`crate::pack`]).

use serde::{Deserialize, Serialize};

/// Identifier of the pack of the 6510 instructions: the first tab of the
/// documentation window, and the instruction set of the hover help when a
/// source does not choose another one.
pub const CPU_MANUAL: &str = "6510";
/// Identifier a pack of the Kick Assembler manual must have: the help of
/// the directives links to it by section title (see
/// [`Manual::find_by_title`]).
pub const KICKASS_MANUAL: &str = "kickass";

/// A manual: flat sections, in order; `level` gives the tree of the table
/// of contents (1 = chapter).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manual {
    pub id: String,
    pub title: String,
    pub sections: Vec<Section>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub title: String,
    /// Unique identifier in the manual (see [`slug`]).
    pub anchor: String,
    pub level: u8,
    pub blocks: Vec<Block>,
}

/// Languages a block of code may be written in, as named after the fence
/// of its Markdown source (` ```asm `): `asm` is KickAss/KernalKompiler
/// assembly, `asm-classic` 6510 assembly in the classic syntax, where `;`
/// starts a comment (KickAss reads it as a statement separator), `64tass`
/// assembly for 64tass, `acme` for ACME, `basic` is
/// BASIC V2, `basic-7` BASIC 7.0 of the C128, `basic-3.5` BASIC 3.5 of the C16
/// and Plus/4. Other code (program output, tables, plain text) has none.
pub const CODE_LANGUAGES: [&str; 7] = [
    "asm",
    "asm-classic",
    "64tass",
    "acme",
    "basic",
    "basic-7",
    "basic-3.5",
];

/// A block of code and the language it is written in, used to colour it.
/// Without a language it is written as a bare string, as packs had it before
/// languages existed, so that older programs still read those packs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "CodeWire", into = "CodeWire")]
pub struct Code {
    pub text: String,
    /// One of [`CODE_LANGUAGES`], or `None`.
    pub language: Option<String>,
}

impl Code {
    pub fn new(text: impl Into<String>, language: Option<&str>) -> Self {
        Self {
            text: text.into(),
            language: language.map(str::to_owned),
        }
    }
}

impl From<&str> for Code {
    fn from(text: &str) -> Self {
        Self::new(text, None)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum CodeWire {
    Plain(String),
    Tagged { text: String, language: String },
}

impl From<CodeWire> for Code {
    fn from(w: CodeWire) -> Self {
        match w {
            CodeWire::Plain(text) => Self {
                text,
                language: None,
            },
            CodeWire::Tagged { text, language } => Self {
                text,
                language: Some(language),
            },
        }
    }
}

impl From<Code> for CodeWire {
    fn from(c: Code) -> Self {
        match c.language {
            None => Self::Plain(c.text),
            Some(language) => Self::Tagged {
                text: c.text,
                language,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Block {
    /// Subheading in a section (title of a table, of an example…).
    Heading(String),
    Paragraph(Vec<Inline>),
    /// Code in a fixed-width font, lines and indentation kept.
    Code(Code),
    /// Rows of cells; the first one is the header if `header`.
    Table {
        header: bool,
        rows: Vec<Vec<Vec<Inline>>>,
    },
    /// Items of a bulleted list.
    List(Vec<Vec<Inline>>),
    /// A figure: name of a PNG file of the pack, and its caption.
    Image {
        file: String,
        caption: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    #[serde(skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub italic: bool,
    /// Fixed-width font.
    #[serde(skip_serializing_if = "is_false")]
    pub code: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Inline {
    pub text: String,
    #[serde(default, skip_serializing_if = "Style::is_plain")]
    pub style: Style,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<Target>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl Style {
    fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

impl Inline {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            style: Style::default(),
            link: None,
        }
    }

    pub fn bold(text: impl Into<String>) -> Self {
        Self {
            style: Style {
                bold: true,
                ..Style::default()
            },
            ..Self::text(text)
        }
    }

    pub fn code(text: impl Into<String>) -> Self {
        Self {
            style: Style {
                code: true,
                ..Style::default()
            },
            ..Self::text(text)
        }
    }

    pub fn link(text: impl Into<String>, target: Target) -> Self {
        Self {
            link: Some(target),
            ..Self::text(text)
        }
    }
}

/// Destination of a link: a section of a manual. Written `manual#anchor`
/// in the files of a pack.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Target {
    pub manual: String,
    pub anchor: String,
}

impl Target {
    pub fn new(manual: &str, anchor: &str) -> Self {
        Self {
            manual: manual.into(),
            anchor: anchor.into(),
        }
    }

    /// Reads `manual#anchor`; `#anchor` (or a bare anchor) designates a
    /// section of `current`.
    pub fn parse(text: &str, current: &str) -> Self {
        match text.split_once('#') {
            Some(("", anchor)) => Self::new(current, anchor),
            Some((manual, anchor)) => Self::new(manual, anchor),
            None => Self::new(current, text),
        }
    }
}

impl std::fmt::Display for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}#{}", self.manual, self.anchor)
    }
}

impl From<Target> for String {
    fn from(t: Target) -> Self {
        t.to_string()
    }
}

impl TryFrom<String> for Target {
    type Error = String;

    fn try_from(s: String) -> Result<Self, String> {
        match s.split_once('#') {
            Some((manual, anchor)) if !manual.is_empty() => Ok(Self::new(manual, anchor)),
            _ => Err(format!("link `{s}` is not `manual#anchor`")),
        }
    }
}

/// Title without number: "3.6. Data Directives" → "Data Directives".
fn bare_title(title: &str) -> &str {
    let mut rest = title;
    if let Some((num, after)) = title.split_once(' ')
        && num.ends_with('.')
        && num.chars().all(|c| c.is_ascii_alphanumeric() || c == '.')
    {
        rest = after;
    }
    rest.trim()
}

/// Anchor without the number of its title: `3-6-data-directives` or
/// `a-4-assembler-directives`.
fn bare_anchor(anchor: &str) -> &str {
    let mut rest = anchor;
    while let Some((group, after)) = rest.split_once('-') {
        let is_number = group.bytes().all(|b| b.is_ascii_digit());
        // The letter of an appendix is followed by a number.
        let is_appendix = group.len() == 1 && after.starts_with(|c: char| c.is_ascii_digit());
        if group.is_empty() || !(is_number || is_appendix) {
            break;
        }
        rest = after;
    }
    rest
}

impl Manual {
    pub fn section(&self, anchor: &str) -> Option<&Section> {
        self.sections.iter().find(|s| s.anchor == anchor)
    }

    /// Anchor of the section with this title, without its number and case
    /// ignored: links into a converted manual go by title, so that they stay
    /// valid when another edition renumbers its chapters.
    /// A translated manual keeps the anchors of the original, made from its
    /// titles (`3-6-data-directives`): they are tried next.
    pub fn find_by_title(&self, title: &str) -> Option<String> {
        let anchor = slug(title);
        self.sections
            .iter()
            .find(|s| bare_title(&s.title).eq_ignore_ascii_case(title))
            .or_else(|| {
                self.sections
                    .iter()
                    .find(|s| bare_anchor(&s.anchor) == anchor)
            })
            .map(|s| s.anchor.clone())
    }

    pub fn index_of(&self, anchor: &str) -> Option<usize> {
        self.sections.iter().position(|s| s.anchor == anchor)
    }

    /// Makes the anchors unique (`-1`, `-2`… on duplicates).
    pub fn dedup_anchors(&mut self) {
        let mut seen = std::collections::HashMap::<String, usize>::new();
        for s in &mut self.sections {
            let n = seen.entry(s.anchor.clone()).or_insert(0);
            if *n > 0 {
                s.anchor = format!("{}-{n}", s.anchor);
            }
            *n += 1;
        }
    }
}

/// Anchor of a title: lower case, letters and digits kept (accented ones
/// included), the rest becomes a single dash.
pub fn slug(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

/// Plain text of a list of inlines.
pub fn plain(inlines: &[Inline]) -> String {
    inlines.iter().map(|i| i.text.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slug("3.6. Data Directives"), "3-6-data-directives");
        assert_eq!(slug("LDA — Load accumulator"), "lda-load-accumulator");
        assert_eq!(slug("The C64's modes"), "the-c64-s-modes");
        // Accented letters are kept.
        assert_eq!(slug("Mode d\u{e9}cimal"), "mode-d\u{e9}cimal");
    }

    #[test]
    fn sections_of_a_translation_are_found_by_the_original_title() {
        let s = |title: &str, anchor: &str| Section {
            title: title.into(),
            anchor: anchor.into(),
            level: 2,
            blocks: vec![],
        };
        let m = Manual {
            id: "x".into(),
            title: "x".into(),
            sections: vec![
                s("3.6. Directives de données", "3-6-data-directives"),
                s(
                    "A.4. Directives de l'assembleur",
                    "a-4-assembler-directives",
                ),
                s("10. Segments", "10-segments"),
            ],
        };
        let find = |t: &str| m.find_by_title(t);
        assert_eq!(find("Data Directives").unwrap(), "3-6-data-directives");
        assert_eq!(
            find("Assembler Directives").unwrap(),
            "a-4-assembler-directives"
        );
        assert_eq!(find("Segments").unwrap(), "10-segments");
        assert_eq!(find("Directives"), None);
    }

    #[test]
    fn duplicate_anchors_are_numbered() {
        let s = |a: &str| Section {
            title: a.into(),
            anchor: a.into(),
            level: 1,
            blocks: vec![],
        };
        let mut m = Manual {
            id: "x".into(),
            title: "x".into(),
            sections: vec![s("a"), s("b"), s("a"), s("a")],
        };
        m.dedup_anchors();
        let anchors: Vec<_> = m.sections.iter().map(|s| s.anchor.as_str()).collect();
        assert_eq!(anchors, ["a", "b", "a-1", "a-2"]);
    }
}

#[cfg(test)]
mod title_tests {
    use super::*;

    #[test]
    fn bare_titles() {
        assert_eq!(bare_title("3.6. Data Directives"), "Data Directives");
        assert_eq!(
            bare_title("A.4. Assembler Directives"),
            "Assembler Directives"
        );
        assert_eq!(bare_title("10. Segments"), "Segments");
        assert_eq!(
            bare_title("Appendix A. Quick Reference"),
            "Appendix A. Quick Reference"
        );
    }
}
