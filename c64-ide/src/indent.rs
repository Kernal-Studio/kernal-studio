//! Editor indentation: "soft" tabs (spaces up to the next tab stop),
//! unindenting, and keeping the indentation on a new line.
//!
//! The editing functions work on character indices (those of the egui
//! cursor) and return the new selection `(start, end)`.

use std::sync::atomic::{AtomicUsize, Ordering};

/// Default tab width, in spaces.
pub const DEFAULT_TAB_WIDTH: usize = 4;
/// Accepted bounds for the tab width.
pub const MIN_TAB_WIDTH: usize = 1;
pub const MAX_TAB_WIDTH: usize = 16;

static TAB_WIDTH: AtomicUsize = AtomicUsize::new(DEFAULT_TAB_WIDTH);

/// Current tab width (set by `[editor] tab_width`).
pub fn tab_width() -> usize {
    TAB_WIDTH.load(Ordering::Relaxed)
}

pub fn set_tab_width(width: usize) {
    TAB_WIDTH.store(clamp_width(width), Ordering::Relaxed);
}

pub fn clamp_width(width: usize) -> usize {
    width.clamp(MIN_TAB_WIDTH, MAX_TAB_WIDTH)
}

/// One indentation level (a tab, in spaces).
pub fn unit(width: usize) -> String {
    " ".repeat(width)
}

/// Pads `line` with spaces up to the next tab stop (at least one space), to
/// align a comment.
pub fn pad_to_stop(line: &str, width: usize) -> String {
    let col = line.chars().count();
    let target = (col / width + 1) * width;
    format!("{line}{}", " ".repeat(target - col))
}

/// Code lines indented by one tab, comments aligned on the same tab stop
/// (the first one after the longest line). Lines without indentation
/// (`label:`) start with `!`; a tab keeps the one of an indented `!byte`.
pub fn code_block(lines: &[(&str, &str)], width: usize) -> String {
    code_block_with(lines, width, "//")
}

/// [`code_block`] with another start of comment.
pub fn code_block_with(lines: &[(&str, &str)], width: usize, mark: &str) -> String {
    let code: Vec<String> = lines
        .iter()
        .map(|(c, _)| match c.strip_prefix('!') {
            Some(label) => label.to_string(),
            None if c.is_empty() => String::new(),
            None => format!("{}{}", unit(width), c.strip_prefix('\t').unwrap_or(c)),
        })
        .collect();
    let longest = code
        .iter()
        .zip(lines)
        .filter(|(_, (_, comment))| !comment.is_empty())
        .map(|(c, _)| c.chars().count())
        .max()
        .unwrap_or(0);
    let column = (longest / width + 1) * width;
    code.iter()
        .zip(lines)
        .map(|(c, (_, comment))| {
            if comment.is_empty() {
                format!("{c}\n")
            } else {
                let pad = column - c.chars().count();
                format!("{c}{}{mark} {comment}\n", " ".repeat(pad))
            }
        })
        .collect()
}

/// Byte index of character `ci`.
fn byte_of(text: &str, ci: usize) -> usize {
    text.char_indices().nth(ci).map_or(text.len(), |(b, _)| b)
}

fn char_of(text: &str, byte: usize) -> usize {
    text[..byte].chars().count()
}

/// Start (byte) of the line containing byte `b`.
fn line_start(text: &str, b: usize) -> usize {
    text[..b].rfind('\n').map_or(0, |i| i + 1)
}

/// End (byte, before the `\n`) of the line containing byte `b`.
fn line_end(text: &str, b: usize) -> usize {
    text[b..].find('\n').map_or(text.len(), |i| b + i)
}

/// Starts (bytes) of the lines touched by the selection `[a, b)`. A
/// selection ending at column 0 does not include that last line.
fn selected_lines(text: &str, a: usize, b: usize) -> Vec<usize> {
    let mut starts = vec![line_start(text, a)];
    let mut pos = starts[0];
    while let Some(i) = text[pos..].find('\n') {
        let next = pos + i + 1;
        if next >= b {
            break;
        }
        starts.push(next);
        pos = next;
    }
    starts
}

/// Tab key. Without a selection (or on a single line): replaces the
/// selection with spaces up to the next stop. On several lines: indents each
/// non-blank line by one tab.
pub fn tab(text: &mut String, sel: (usize, usize), width: usize) -> (usize, usize) {
    let (a, b) = (byte_of(text, sel.0), byte_of(text, sel.1));
    if !text[a..b].contains('\n') {
        text.replace_range(a..b, "");
        let col = text[line_start(text, a)..a].chars().count();
        let n = width - col % width;
        text.insert_str(a, &" ".repeat(n));
        let c = sel.0 + n;
        return (c, c);
    }
    let lines = selected_lines(text, a, b);
    let pad = unit(width);
    for &start in lines.iter().rev() {
        if !text[start..line_end(text, start)].trim().is_empty() {
            text.insert_str(start, &pad);
        }
    }
    whole_lines(text, lines[0], lines.len())
}

/// Shift+Tab: moves each touched line back to the previous tab stop.
pub fn untab(text: &mut String, sel: (usize, usize), width: usize) -> (usize, usize) {
    let (a, b) = (byte_of(text, sel.0), byte_of(text, sel.1));
    let lines = selected_lines(text, a, b);
    if lines.len() == 1 {
        let start = lines[0];
        let n = removable(text, start, width);
        let line_col = char_of(text, start);
        let shift = |c: usize| c - n.min(c - line_col);
        text.replace_range(start..start + n, "");
        return (shift(sel.0), shift(sel.1));
    }
    for &start in lines.iter().rev() {
        let n = removable(text, start, width);
        text.replace_range(start..start + n, "");
    }
    whole_lines(text, lines[0], lines.len())
}

/// Comments the lines of the selection with `mark`; if they all are,
/// removes it. Blank lines do not count.
pub fn toggle_comment(text: &mut String, sel: (usize, usize), mark: &str) -> (usize, usize) {
    let (a, b) = (byte_of(text, sel.0), byte_of(text, sel.1));
    let all = selected_lines(text, a, b);
    let blanks = |text: &str, start: usize| {
        let line = &text[start..line_end(text, start)];
        line.len() - line.trim_start_matches([' ', '\t']).len()
    };
    let filled = |start: &usize| !text[*start..line_end(text, *start)].trim().is_empty();
    let lines: Vec<usize> = all.iter().copied().filter(filled).collect();
    let is_comment = |start: &usize| text[start + blanks(text, *start)..].starts_with(mark);
    let remove = lines.iter().all(is_comment);
    // The marks are aligned on the line the least indented.
    let least = lines.iter().map(|s| blanks(text, *s)).min().unwrap_or(0);
    let mut cursor = sel;
    for &start in lines.iter().rev() {
        let at = start + if remove { blanks(text, start) } else { least };
        let place = char_of(text, at);
        if remove {
            let space = usize::from(text[at + mark.len()..].starts_with(' '));
            let n = mark.len() + space;
            text.replace_range(at..at + n, "");
            let shift = |c: usize| if c > place { (c - n).max(place) } else { c };
            cursor = (shift(cursor.0), shift(cursor.1));
        } else {
            text.insert_str(at, &format!("{mark} "));
            let n = mark.len() + 1;
            let shift = |c: usize| if c >= place { c + n } else { c };
            cursor = (shift(cursor.0), shift(cursor.1));
        }
    }
    if all.len() == 1 {
        return cursor;
    }
    whole_lines(text, all[0], all.len())
}

/// Indentation bytes to remove at the start of the line to go back to the
/// previous stop (a real tab counts as one level).
fn removable(text: &str, start: usize, width: usize) -> usize {
    let rest = &text[start..];
    if rest.starts_with('\t') {
        return 1;
    }
    let spaces = rest.bytes().take_while(|&c| c == b' ').count();
    if spaces == 0 {
        0
    } else {
        spaces - (spaces - 1) / width * width
    }
}

/// Selection covering `count` whole lines from byte `start`.
fn whole_lines(text: &str, start: usize, count: usize) -> (usize, usize) {
    let mut end = start;
    for _ in 0..count {
        end = line_end(text, end);
        if end < text.len() {
            end += 1;
        }
    }
    (char_of(text, start), char_of(text, end))
}

/// Enter: a line break that keeps the indentation of the last non-empty
/// line. Blanks after the cursor are absorbed by the indentation, and a line
/// holding only blanks is emptied.
pub fn newline(text: &mut String, sel: (usize, usize)) -> (usize, usize) {
    let (a, b) = (byte_of(text, sel.0), byte_of(text, sel.1));
    text.replace_range(a..b, "");
    let start = line_start(text, a);
    let before = &text[start..a];
    let indent: String = if before.is_empty() {
        previous_indent(text, start)
    } else {
        before
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect()
    };
    // Blanks after the cursor: replaced by the indentation.
    let after = text[a..]
        .bytes()
        .take_while(|&c| c == b' ' || c == b'\t')
        .count();
    let mut cut = a..a + after;
    // Blank line before the cursor: empty it.
    if !before.is_empty() && before.trim().is_empty() {
        cut.start = start;
    }
    let removed = char_of(text, cut.start);
    text.replace_range(cut, &format!("\n{indent}"));
    let c = removed + 1 + indent.chars().count();
    (c, c)
}

/// Indentation of the last non-empty line before byte `start`.
fn previous_indent(text: &str, start: usize) -> String {
    text[..start]
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .map(|l| l.chars().take_while(|c| *c == ' ' || *c == '\t').collect())
        .unwrap_or_default()
}

/// Backspace in the indentation (only spaces before the cursor): goes back
/// to the previous tab stop. `None`: ordinary backspace.
pub fn backspace(text: &mut String, cursor: usize, width: usize) -> Option<usize> {
    let a = byte_of(text, cursor);
    let start = line_start(text, a);
    let before = &text[start..a];
    if before.is_empty() || !before.bytes().all(|c| c == b' ') {
        return None;
    }
    let col = before.len();
    let n = col - (col - 1) / width * width;
    text.replace_range(a - n..a, "");
    Some(cursor - n)
}

/// Whether Backspace is an ordinary one after `before` others that were: there
/// is still a character to delete after the indentation. Only knows ASCII, where
/// each one deletes a single character.
pub fn plain_backspace(text: &str, cursor: usize, before: usize) -> bool {
    let a = byte_of(text, cursor);
    let line = &text[line_start(text, a)..a];
    line.is_ascii() && line.trim_start_matches(' ').len() > before
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(
        f: impl Fn(&mut String, (usize, usize)) -> (usize, usize),
        t: &str,
        sel: (usize, usize),
    ) -> (String, (usize, usize)) {
        let mut s = t.to_string();
        let r = f(&mut s, sel);
        (s, r)
    }

    #[test]
    fn tab_goes_to_next_stop() {
        assert_eq!(
            run(|t, s| tab(t, s, 4), "", (0, 0)),
            ("    ".into(), (4, 4))
        );
        // "sta $d020": column 13 → stop 16.
        let line = "    sta $d020";
        assert_eq!(
            run(|t, s| tab(t, s, 4), line, (13, 13)),
            (format!("{line}   "), (16, 16))
        );
        // On a stop: a whole tab.
        assert_eq!(run(|t, s| tab(t, s, 4), "abcd", (4, 4)).1, (8, 8));
        // Configurable width, second line, non-ASCII characters.
        assert_eq!(
            run(|t, s| tab(t, s, 8), "x\né", (3, 3)),
            ("x\né       ".into(), (10, 10))
        );
    }

    #[test]
    fn tab_replaces_selection_on_one_line() {
        assert_eq!(
            run(|t, s| tab(t, s, 4), "abXYZ", (2, 5)),
            ("ab  ".into(), (4, 4))
        );
    }

    #[test]
    fn tab_and_untab_indent_selected_lines() {
        let text = "a\n\n  b\nc\n";
        // Selection from "a" to the start of "c": 3 lines, the empty one stays empty.
        let (out, sel) = run(|t, s| tab(t, s, 4), text, (0, 7));
        assert_eq!(out, "    a\n\n      b\nc\n");
        assert_eq!(sel, (0, 15));
        let (back, sel) = run(|t, s| untab(t, s, 4), &out, sel);
        assert_eq!(back, "a\n\n    b\nc\n");
        assert_eq!(sel, (0, 9));
    }

    #[test]
    fn comments_of_the_selected_lines() {
        let toggle = |text: &str, sel: (usize, usize), mark: &str| {
            let mut text = text.to_owned();
            let sel = toggle_comment(&mut text, sel, mark);
            (text, sel)
        };
        // One line: the cursor stays on its character.
        let (text, sel) = toggle("  lda #1\nrts", (4, 4), ";");
        assert_eq!((text.as_str(), sel), ("  ; lda #1\nrts", (6, 6)));
        let (text, sel) = toggle(&text, sel, ";");
        assert_eq!((text.as_str(), sel), ("  lda #1\nrts", (4, 4)));
        assert_eq!(toggle("  ;x", (3, 3), ";"), ("  x".into(), (2, 2)));
        // Several: aligned, blank ones left alone.
        let source = "é:\n    nop\n\n        // a\nrts";
        let (text, sel) = toggle(source, (3, 22), "//");
        assert_eq!(text, "é:\n    // nop\n\n    //     // a\nrts");
        assert_eq!(toggle(&text, sel, "//").0, source);
        assert_eq!(toggle("\n", (0, 0), ";"), ("\n".into(), (0, 0)));
    }

    #[test]
    fn untab_returns_to_previous_stop() {
        assert_eq!(
            run(|t, s| untab(t, s, 4), "      lda", (9, 9)),
            ("    lda".into(), (7, 7))
        );
        assert_eq!(
            run(|t, s| untab(t, s, 4), "    lda", (2, 2)),
            ("lda".into(), (0, 0))
        );
        assert_eq!(
            run(|t, s| untab(t, s, 4), "\tlda", (4, 4)),
            ("lda".into(), (3, 3))
        );
        assert_eq!(
            run(|t, s| untab(t, s, 4), "lda", (1, 1)),
            ("lda".into(), (1, 1))
        );
    }

    #[test]
    fn newline_keeps_indentation() {
        assert_eq!(
            run(newline, "    lda #1", (10, 10)),
            ("    lda #1\n    ".into(), (15, 15))
        );
        assert_eq!(run(newline, "start:", (6, 6)), ("start:\n".into(), (7, 7)));
        // Splitting a line: the blanks after the cursor disappear.
        assert_eq!(
            run(newline, "    lda #1   // x", (10, 10)),
            ("    lda #1\n    // x".into(), (15, 15))
        );
        // Cursor in the indentation: blanks are not doubled
        // (the blank part before the cursor is emptied).
        assert_eq!(run(newline, "    lda", (2, 2)), ("\n  lda".into(), (3, 3)));
    }

    #[test]
    fn newline_on_empty_line_uses_last_non_empty_line() {
        let text = "    lda #1\n\n";
        assert_eq!(
            run(newline, text, (12, 12)),
            ("    lda #1\n\n\n    ".into(), (17, 17))
        );
        // Line of blanks: emptied, the indentation moves to the next line.
        let text = "    lda #1\n    ";
        assert_eq!(
            run(newline, text, (15, 15)),
            ("    lda #1\n\n    ".into(), (16, 16))
        );
    }

    #[test]
    fn backspace_in_indentation() {
        let mut t = "      lda".to_string();
        assert_eq!(backspace(&mut t, 6, 4), Some(4));
        assert_eq!(t, "    lda");
        assert_eq!(backspace(&mut t, 4, 4), Some(0));
        assert_eq!(t, "lda");
        assert_eq!(backspace(&mut t, 2, 4), None);
        assert_eq!(backspace(&mut t, 0, 4), None);
    }

    #[test]
    fn code_block_aligns_comments() {
        let block = code_block(
            &[
                ("!start:", ""),
                ("lda #1", "one"),
                ("sta $d020", "border"),
                ("rts", ""),
            ],
            4,
        );
        assert_eq!(
            block,
            "start:\n    lda #1      // one\n    sta $d020   // border\n    rts\n"
        );
    }

    #[test]
    fn pad_aligns_on_stop() {
        assert_eq!(pad_to_stop("    sta $d020", 4), "    sta $d020   ");
        assert_eq!(pad_to_stop("abcd", 4), "abcd    ");
    }
}
