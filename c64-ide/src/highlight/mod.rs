//! Syntax highlighting.
//!
//! The lexers (`kickass`, `tass`, `acme`, `basic`) are pure: they split a text into typed
//! segments, without any graphics dependency, to stay testable. The
//! conversion to an egui `LayoutJob` is done in `layout_job`.

pub mod acme;
pub mod basic;
pub mod kickass;
pub mod tass;

use std::ops::Range;
use std::path::Path;

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId};

use crate::project::AssemblerKind;

/// Kind of a highlighted text segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TokenKind {
    Text,
    Comment,
    Mnemonic,
    /// Illegal 6510 opcode or instruction of another CPU (65C02, DTV).
    IllegalMnemonic,
    Directive,
    Preprocessor,
    Number,
    String,
    Label,
    MultiLabel,
    Keyword,
    Constant,
    Function,
    Operator,
    /// BASIC line number.
    LineNumber,
}

/// Highlighted segment: byte range in the source text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub range: Range<usize>,
    pub kind: TokenKind,
}

/// Language of a file, deduced from its extension and its project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    /// Also the sources of KernalKompiler, a subset.
    KickAss,
    /// 64tass: an assembly file of a project built with it (decision 0056).
    /// Never given by the extension: see [`Language::for_project`].
    Tass,
    /// ACME: the same, in a project built with it (decision 0057).
    Acme,
    Basic,
    /// BASIC 7.0: a `.bas` file of a C128 project (decision 0027). Never
    /// given by the extension: see [`Language::for_project`].
    Basic7,
    /// BASIC 3.5: a `.bas` file of a C16 or Plus/4 project (decision 0027).
    Basic35,
    Plain,
}

impl Language {
    pub fn from_path(path: &Path) -> Self {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        match ext.as_deref() {
            Some("asm" | "s" | "a" | "inc" | "kick" | "ka") => Self::KickAss,
            Some("bas") => Self::Basic,
            _ => Self::Plain,
        }
    }

    /// The BASIC of `machine` for a BASIC file, the syntax of `assembler` for
    /// an assembly file; other languages unchanged.
    pub fn for_project(self, machine: c64_core::Machine, assembler: AssemblerKind) -> Self {
        match self {
            Self::KickAss | Self::Tass | Self::Acme => match assembler {
                AssemblerKind::Tass => Self::Tass,
                AssemblerKind::Acme => Self::Acme,
                AssemblerKind::KernalKompiler | AssemblerKind::KickAss => Self::KickAss,
            },
            Self::Basic | Self::Basic7 | Self::Basic35 => match machine {
                c64_core::Machine::C128 => Self::Basic7,
                m if m.has_ted() => Self::Basic35,
                _ => Self::Basic,
            },
            other => other,
        }
    }

    pub fn is_assembly(self) -> bool {
        matches!(self, Self::KickAss | Self::Tass | Self::Acme)
    }

    /// What starts a comment up to the end of the line. None in BASIC, where
    /// `REM` comes after a line number.
    pub fn line_comment(self) -> Option<&'static str> {
        match self {
            Self::KickAss => Some("//"),
            Self::Tass | Self::Acme => Some(";"),
            Self::Basic | Self::Basic7 | Self::Basic35 | Self::Plain => None,
        }
    }

    pub fn tokenize(self, text: &str) -> Vec<Token> {
        match self {
            Self::KickAss => kickass::tokenize(text),
            Self::Tass => tass::tokenize(text),
            Self::Acme => acme::tokenize(text),
            Self::Basic => basic::tokenize(text),
            Self::Basic7 => basic::tokenize_v7(text),
            Self::Basic35 => basic::tokenize_v35(text),
            Self::Plain => Vec::new(),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::KickAss => c64_i18n::tr!("Assembly"),
            Self::Tass => "64tass",
            Self::Acme => "ACME",
            Self::Basic => "BASIC",
            Self::Basic7 => "BASIC 7.0",
            Self::Basic35 => "BASIC 3.5",
            Self::Plain => c64_i18n::tr!("Text"),
        }
    }
}

/// Builds the highlighted `LayoutJob` of a whole text; `color` gives the
/// color of each segment kind (see the editor theme).
pub fn layout_job(
    text: &str,
    language: Language,
    font: FontId,
    color: impl Fn(TokenKind) -> Color32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let format = |kind| TextFormat::simple(font.clone(), color(kind));
    let mut pos = 0;
    for token in language.tokenize(text) {
        if token.range.start > pos {
            job.append(&text[pos..token.range.start], 0.0, format(TokenKind::Text));
        }
        job.append(&text[token.range.clone()], 0.0, format(token.kind));
        pos = token.range.end;
    }
    if pos < text.len() {
        job.append(&text[pos..], 0.0, format(TokenKind::Text));
    }
    job
}

#[cfg(test)]
pub(crate) fn kinds_of<'a>(text: &'a str, tokens: &[Token]) -> Vec<(&'a str, TokenKind)> {
    tokens
        .iter()
        .map(|t| (&text[t.range.clone()], t.kind))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_from_extension() {
        assert_eq!(
            Language::from_path(Path::new("main.asm")),
            Language::KickAss
        );
        assert_eq!(Language::from_path(Path::new("HELLO.BAS")), Language::Basic);
        assert_eq!(Language::from_path(Path::new("notes.txt")), Language::Plain);
        assert_eq!(Language::from_path(Path::new("Makefile")), Language::Plain);
    }

    #[test]
    fn language_of_a_project() {
        use c64_core::Machine;
        let of = |l: Language, a| l.for_project(Machine::Plus4, a);
        let tass = of(Language::KickAss, AssemblerKind::Tass);
        assert_eq!(tass, Language::Tass);
        assert_eq!(of(tass, AssemblerKind::Acme), Language::Acme);
        // The assembler of an open project changes.
        assert_eq!(of(tass, AssemblerKind::KickAss), Language::KickAss);
        assert_eq!(of(tass, AssemblerKind::KernalKompiler), Language::KickAss);
        assert_eq!(of(Language::Basic, AssemblerKind::Tass), Language::Basic35);
        assert_eq!(of(Language::Plain, AssemblerKind::Tass), Language::Plain);
    }

    #[test]
    fn layout_job_covers_whole_text() {
        let text = "start: lda #$01 // comment\n  rts";
        let job = layout_job(text, Language::KickAss, FontId::monospace(14.0), |_| {
            Color32::WHITE
        });
        assert_eq!(job.text, text);
    }
}
