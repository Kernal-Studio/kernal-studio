//! Errors and warnings of the last build, placed in the text of the editor (decision 0034).

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use c64_toolchain::{Diagnostic, Severity, same_file};
use egui::{Color32, RichText, Ui};

use c64_i18n::tr;

/// Error or warning on a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub severity: Severity,
    /// Line, from 0.
    pub line: usize,
    /// Characters to underline in the line.
    pub columns: Range<usize>,
    pub message: String,
}

impl Mark {
    pub fn color(&self) -> Color32 {
        match self.severity {
            Severity::Error => crate::theme::error_color(),
            Severity::Warning => crate::theme::warning_color(),
        }
    }
}

/// Marks of a file, with the text that was built.
#[derive(Debug)]
pub struct FileMarks {
    path: PathBuf,
    text: String,
    marks: Vec<Mark>,
}

impl FileMarks {
    /// Marks in `text`, the built text after some edits: they follow their line, and those
    /// of the changed lines are gone.
    pub fn in_text(&self, text: &str) -> Vec<Mark> {
        let hunks = crate::diff::hunks(&self.text, text);
        self.marks
            .iter()
            .filter(|m| !hunks.iter().any(|h| h.old.contains(&m.line)))
            .map(|m| {
                let before = hunks.iter().filter(|h| h.old.end <= m.line);
                let (removed, added) = before.fold((0, 0), |(removed, added), h| {
                    (removed + h.old.len(), added + h.new.len())
                });
                Mark {
                    line: m.line + added - removed,
                    ..m.clone()
                }
            })
            .collect()
    }
}

/// Marks of a build, by file. To call as soon as the build ends: the files are read again.
pub fn collect(diagnostics: &[Diagnostic]) -> Vec<Arc<FileMarks>> {
    let mut files: Vec<FileMarks> = Vec::new();
    for d in diagnostics {
        let Some(path) = &d.file else {
            continue;
        };
        let n = match files.iter().position(|f| f.path == *path) {
            Some(n) => n,
            None => {
                let Ok(bytes) = std::fs::read(path) else {
                    continue;
                };
                files.push(FileMarks {
                    path: path.clone(),
                    text: String::from_utf8_lossy(&bytes).replace("\r\n", "\n"),
                    marks: Vec::new(),
                });
                files.len() - 1
            }
        };
        let file = &mut files[n];
        let line = d.line.max(1) - 1;
        let Some(text) = file.text.split('\n').nth(line) else {
            continue;
        };
        let mark = Mark {
            severity: d.severity,
            line,
            columns: faulty_part(text, d.column),
            message: d.message.clone(),
        };
        // The same line can be assembled several times (macro, loop).
        if !file.marks.contains(&mark) {
            file.marks.push(mark);
        }
    }
    files.into_iter().map(Arc::new).collect()
}

/// Marks of the file `path`.
pub fn of_file(files: &[Arc<FileMarks>], path: &Path) -> Option<Arc<FileMarks>> {
    files.iter().find(|f| same_file(&f.path, path)).cloned()
}

/// Characters to underline for an error at `column` (from 1): the word there, or the only
/// character of a sign. The whole line if there is nothing at this place.
fn faulty_part(line: &str, column: usize) -> Range<usize> {
    let chars: Vec<char> = line.chars().collect();
    let start = column.wrapping_sub(1);
    let is_word = |c: &char| c.is_alphanumeric() || *c == '_';
    match chars.get(start) {
        Some(c) if !c.is_whitespace() => {
            // `.byte`, `#import`, `$d020` and `!loop` are underlined whole.
            let sign = usize::from(".#$%!@".contains(*c));
            let word = chars[start + sign..]
                .iter()
                .take_while(|c| is_word(c))
                .count();
            start..start + (sign + word).max(1)
        }
        _ => {
            let blank = |c: &&char| c.is_whitespace();
            let left = chars.iter().take_while(blank).count();
            let right = chars.iter().rev().take_while(blank).count();
            left..(chars.len() - right).max(left)
        }
    }
}

/// Messages of some marks, in a popup.
pub fn messages<'a>(ui: &mut Ui, marks: impl IntoIterator<Item = &'a Mark>) {
    ui.set_max_width(460.0);
    for mark in marks {
        let kind = match mark.severity {
            Severity::Error => tr!("Error"),
            Severity::Warning => tr!("Warning"),
        };
        ui.label(RichText::new(kind).strong().color(mark.color()));
        ui.label(&mark.message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests::TempDir;

    fn error(file: &Path, line: usize, column: usize) -> Diagnostic {
        Diagnostic {
            severity: Severity::Error,
            file: Some(file.to_owned()),
            line,
            column,
            message: format!("{line}:{column}"),
        }
    }

    #[test]
    fn the_word_at_the_column_is_underlined() {
        let part = |line: &str, column| {
            let range = faulty_part(line, column);
            line.chars()
                .skip(range.start)
                .take(range.len())
                .collect::<String>()
        };
        assert_eq!(part("    lda nowhere,x // é", 9), "nowhere");
        assert_eq!(part("  .byte 300", 3), ".byte");
        assert_eq!(part("  sta $d020", 7), "$d020");
        assert_eq!(part("é = (1", 5), "(");
        // Nothing there: end of the line, blank, unknown column.
        assert_eq!(part("  lda #  ", 20), "lda #");
        assert_eq!(part("  lda #  ", 1), "lda #");
        assert_eq!(part("  lda #  ", 0), "lda #");
        assert_eq!(part("", 1), "");
        assert_eq!(part("   ", 1), "");
    }

    #[test]
    fn marks_follow_their_line_until_it_changes() {
        let tmp = TempDir::new();
        let path = tmp.0.join("main.asm");
        std::fs::write(&path, "one\r\ntwo\r\nthree\r\nfour").unwrap();
        let unknown = Diagnostic {
            file: None,
            ..error(&path, 1, 1)
        };
        let files = collect(&[
            error(&path, 2, 1),
            error(&path, 4, 1),
            error(&path, 4, 1),
            // Beyond the end, unreadable file, no file: only in the panel.
            error(&path, 9, 1),
            error(&tmp.0.join("gone.asm"), 1, 1),
            unknown,
        ]);
        assert_eq!(files.len(), 1);
        assert!(of_file(&files, &tmp.0.join("other.asm")).is_none());
        let marks = of_file(&files, &path).unwrap();
        let lines = |text: &str| {
            let marks = marks.in_text(text);
            marks.iter().map(|m| m.line).collect::<Vec<_>>()
        };
        assert_eq!(lines("one\ntwo\nthree\nfour"), [1, 3]);
        assert_eq!(lines("zero\none\ntwo\nthree\nfour"), [2, 4]);
        assert_eq!(lines("two\nthree\nfour"), [0, 2]);
        assert_eq!(lines("one\ntwo!\nthree\nfour"), [3]);
        assert_eq!(lines("one\nthree\nmore\nfour"), [3]);
        assert_eq!(lines(""), [0; 0]);
    }
}
