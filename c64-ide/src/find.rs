//! Find, replace and go to line in the editor: the search itself, and the bar
//! shown above the text. Positions are character indexes, as in egui.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use c64_i18n::tr;
use egui::text::CCursorRange;
use egui::{Id, Key, Modifiers, RichText, Ui};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Find,
    Replace,
    GoToLine,
}

/// What the bar asks of the editor.
#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    /// The search changed: go to the first result from the cursor.
    Changed,
    Next,
    Previous,
    Replace,
    ReplaceAll,
    /// Line and column, from 1.
    GoTo(usize, usize),
    Close,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Options {
    pub match_case: bool,
    pub whole_word: bool,
}

#[derive(Default)]
pub struct FindBar {
    /// Shown bar; `None`: closed.
    mode: Option<Mode>,
    query: String,
    replacement: String,
    line: String,
    options: Options,
    /// Give the focus to the first field on the next frame.
    focus: bool,
    /// Results of the last search, kept while nothing changes.
    cache: Option<(u64, Arc<Vec<Range<usize>>>)>,
}

impl FindBar {
    /// Opens the bar. `selection`: text selected in the editor, searched if it
    /// is on one line.
    pub fn open(&mut self, mode: Mode, selection: &str) {
        self.mode = Some(mode);
        self.focus = true;
        if mode == Mode::GoToLine {
            self.line.clear();
        } else if !selection.is_empty() && !selection.contains('\n') {
            self.query = selection.to_owned();
        }
    }

    pub fn close(&mut self) {
        self.mode = None;
    }

    pub fn is_open(&self) -> bool {
        self.mode.is_some()
    }

    /// Are the results shown in the text?
    pub fn is_searching(&self) -> bool {
        matches!(self.mode, Some(Mode::Find | Mode::Replace)) && self.has_query()
    }

    pub fn has_query(&self) -> bool {
        !self.query.is_empty()
    }

    pub fn replacement(&self) -> &str {
        &self.replacement
    }

    /// Results of the current search in `text`.
    pub fn matches(&mut self, text: &str) -> Arc<Vec<Range<usize>>> {
        let mut hasher = DefaultHasher::new();
        (text, &self.query, self.options).hash(&mut hasher);
        let hash = hasher.finish();
        match &self.cache {
            Some((h, found)) if *h == hash => found.clone(),
            _ => {
                let found = Arc::new(find_all(text, &self.query, self.options));
                self.cache = Some((hash, found.clone()));
                found
            }
        }
    }

    /// Shows the bar. `current`: selected result (from 0), `count`: number of
    /// results.
    pub fn show(&mut self, ui: &mut Ui, current: Option<usize>, count: usize) -> Option<Request> {
        let mode = self.mode?;
        let focus = std::mem::take(&mut self.focus);
        let mut request = None;
        egui::Frame::NONE
            .fill(ui.visuals().panel_fill)
            .inner_margin(egui::Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    request = match mode {
                        Mode::GoToLine => self.line_row(ui, focus),
                        _ => self.find_row(ui, focus, current, count),
                    };
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::icons::symbol_button(ui, crate::icons::Symbol::Cross)
                            .on_hover_text(tr!("Close (Escape)"))
                            .clicked()
                        {
                            request = Some(Request::Close);
                        }
                    });
                });
                if mode == Mode::Replace {
                    ui.horizontal(|ui| {
                        request = self.replace_row(ui, count).or(request.take());
                    });
                }
            });
        request
    }

    fn find_row(
        &mut self,
        ui: &mut Ui,
        focus: bool,
        current: Option<usize>,
        count: usize,
    ) -> Option<Request> {
        let id = Id::unique(QUERY);
        let replacing = self.mode == Some(Mode::Replace);
        if replacing {
            tab_to(ui, id, Id::unique(REPLACEMENT));
        }
        let mut request = match enter(ui, id) {
            Some(true) => Some(Request::Previous),
            Some(false) => Some(Request::Next),
            None => None,
        };
        let r = ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .id(id)
                .hint_text(tr!("Find"))
                .lock_focus(replacing)
                .desired_width(FIELD_WIDTH),
        );
        if focus {
            select_field(ui, id, &self.query);
        }
        let mut options_changed = ui
            .toggle_value(&mut self.options.match_case, "Aa")
            .on_hover_text(tr!("Match case"))
            .changed();
        options_changed |= ui
            .toggle_value(&mut self.options.whole_word, tr!("Word"))
            .on_hover_text(tr!("Whole words only"))
            .changed();
        if options_changed {
            // Back to the field, for Enter to go on through the results.
            r.request_focus();
        }
        if options_changed || r.changed() {
            request = Some(Request::Changed);
        }
        let some = count > 0;
        use crate::icons::{Symbol, symbol_button};
        if ui
            .add_enabled_ui(some, |ui| symbol_button(ui, Symbol::ArrowUp))
            .inner
            .on_hover_text(tr!("Previous result (Shift+F3)"))
            .clicked()
        {
            request = Some(Request::Previous);
        }
        if ui
            .add_enabled_ui(some, |ui| symbol_button(ui, Symbol::ArrowDown))
            .inner
            .on_hover_text(tr!("Next result (F3)"))
            .clicked()
        {
            request = Some(Request::Next);
        }
        if self.has_query() {
            let text = match current {
                _ if !some => RichText::new(tr!("No result")).color(ui.visuals().error_fg_color),
                Some(n) => RichText::new(format!("{} / {count}", n + 1)),
                None => RichText::new(tr!("{count} result(s)", count = count)),
            };
            ui.label(text);
        }
        request
    }

    fn replace_row(&mut self, ui: &mut Ui, count: usize) -> Option<Request> {
        let id = Id::unique(REPLACEMENT);
        tab_to(ui, id, Id::unique(QUERY));
        let mut request = enter(ui, id).map(|_| Request::Replace);
        ui.add(
            egui::TextEdit::singleline(&mut self.replacement)
                .id(id)
                .hint_text(tr!("Replace with"))
                .lock_focus(true)
                .desired_width(FIELD_WIDTH),
        );
        let some = count > 0;
        if ui
            .add_enabled(some, egui::Button::new(tr!("Replace")))
            .clicked()
        {
            request = Some(Request::Replace);
        }
        if ui
            .add_enabled(some, egui::Button::new(tr!("Replace all")))
            .clicked()
        {
            request = Some(Request::ReplaceAll);
        }
        request
    }

    fn line_row(&mut self, ui: &mut Ui, focus: bool) -> Option<Request> {
        let id = Id::unique("find-line");
        let entered = enter(ui, id).is_some();
        ui.label(tr!("Go to line"));
        let target = parse_line(&self.line);
        let invalid = target.is_none() && !self.line.trim().is_empty();
        let mut field = egui::TextEdit::singleline(&mut self.line)
            .id(id)
            .hint_text(tr!("line or line:column"))
            .desired_width(140.0);
        if invalid {
            field = field.text_color(ui.visuals().error_fg_color);
        }
        ui.add(field);
        if focus {
            select_field(ui, id, &self.line);
        }
        let (line, column) = target?;
        entered.then_some(Request::GoTo(line, column))
    }
}

const FIELD_WIDTH: f32 = 260.0;
const QUERY: &str = "find-query";
const REPLACEMENT: &str = "find-replacement";

/// Tab goes from one field to the other, not through the buttons in between.
pub(crate) fn tab_to(ui: &Ui, from: Id, to: Id) {
    if ui.memory(|m| m.has_focus(from))
        && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab))
    {
        ui.memory_mut(|m| m.request_focus(to));
    }
}

/// Enter typed in the field `id`, taken before the field sees it (it would
/// lose the focus); `true` with Shift.
fn enter(ui: &Ui, id: Id) -> Option<bool> {
    if !ui.memory(|m| m.has_focus(id)) {
        return None;
    }
    ui.input_mut(|i| {
        if i.consume_key(Modifiers::SHIFT, Key::Enter) {
            Some(true)
        } else {
            i.consume_key(Modifiers::NONE, Key::Enter).then_some(false)
        }
    })
}

/// Gives the focus to a field and selects its content.
pub(crate) fn select_field(ui: &Ui, id: Id, text: &str) {
    use egui::text::CCursor;
    ui.memory_mut(|m| m.request_focus(id));
    let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(0),
        CCursor::new(text.chars().count()),
    )));
    state.store(ui.ctx(), id);
}

/// `120` or `120:8`, from 1.
fn parse_line(text: &str) -> Option<(usize, usize)> {
    let (line, column) = text.trim().split_once(':').unwrap_or((text.trim(), "1"));
    let number = |s: &str| s.trim().parse::<usize>().ok().filter(|&n| n > 0);
    Some((number(line)?, number(column)?))
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Places of `query` in `text`, without overlap.
pub fn find_all(text: &str, query: &str, options: Options) -> Vec<Range<usize>> {
    // One character for one, so that positions stay those of the text.
    let fold = |c: char| {
        if options.match_case {
            c
        } else {
            c.to_lowercase().next().unwrap_or(c)
        }
    };
    let text: Vec<char> = text.chars().map(fold).collect();
    let query: Vec<char> = query.chars().map(fold).collect();
    let mut found = Vec::new();
    if query.is_empty() {
        return found;
    }
    let mut i = 0;
    while i + query.len() <= text.len() {
        let end = i + query.len();
        // A word starts and ends where a word character has no neighbor; a
        // query that starts with `$` or `#` has no limit on that side.
        let whole = || {
            let joined = |a: usize, b: usize| is_word(text[a]) && is_word(text[b]);
            !(i > 0 && joined(i - 1, i) || end < text.len() && joined(end - 1, end))
        };
        if text[i..end] == query[..] && (!options.whole_word || whole()) {
            found.push(i..end);
            i = end;
        } else {
            i += 1;
        }
    }
    found
}

/// Result after the selection, or the first one once past the last.
pub fn next(found: &[Range<usize>], selection: (usize, usize)) -> Option<Range<usize>> {
    found
        .iter()
        .find(|r| r.start >= selection.1 && (r.start, r.end) != selection)
        .or(found.first())
        .cloned()
}

/// Result before the selection, or the last one once past the first.
pub fn previous(found: &[Range<usize>], selection: (usize, usize)) -> Option<Range<usize>> {
    found
        .iter()
        .rev()
        .find(|r| r.end <= selection.0)
        .or(found.last())
        .cloned()
}

/// First result that starts at `from` or after, or the first one.
pub fn first_from(found: &[Range<usize>], from: usize) -> Option<Range<usize>> {
    found
        .iter()
        .find(|r| r.start >= from)
        .or(found.first())
        .cloned()
}

/// `text` with every range replaced (sorted, without overlap).
pub fn replace(text: &str, ranges: &[Range<usize>], with: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut ranges = ranges.iter().peekable();
    for (i, c) in text.chars().enumerate() {
        while ranges.peek().is_some_and(|r| r.end <= i) {
            ranges.next();
        }
        match ranges.peek() {
            Some(r) if r.start == i => out.push_str(with),
            Some(r) if r.contains(&i) => {}
            _ => out.push(c),
        }
    }
    out
}

/// Undo history of a `TextEdit`.
type TextEditUndoer = egui::util::undoer::Undoer<(CCursorRange, String)>;

/// Adds a change made outside the `TextEdit` to its undo history, as one step.
pub fn record_undo(
    undoer: &mut TextEditUndoer,
    before: (CCursorRange, String),
    after: (CCursorRange, String),
) {
    // Last point of the history: asked with a state it cannot hold, so that
    // nothing is removed from the copy. Already the same text with another
    // cursor: adding it again would make an undo that changes nothing.
    let nowhere = (CCursorRange::default(), "\0".to_owned());
    let known = undoer
        .clone()
        .undo(&nowhere)
        .is_some_and(|(_, text)| *text == before.1);
    if !known {
        undoer.add_undo(&before);
    }
    undoer.add_undo(&after);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_replacement_is_one_undo_step() {
        use egui::text::CCursor;
        let at = |i, text: &str| (CCursorRange::one(CCursor::new(i)), text.to_owned());
        let mut undoer = TextEditUndoer::default();
        record_undo(&mut undoer, at(0, "aa"), at(1, "ba"));
        // The cursor moved to the next result in between.
        record_undo(&mut undoer, at(2, "ba"), at(2, "bb"));
        let text = |s: Option<&(CCursorRange, String)>| s.map(|s| s.1.clone());
        assert_eq!(text(undoer.undo(&at(2, "bb"))).as_deref(), Some("ba"));
        assert_eq!(text(undoer.undo(&at(1, "ba"))).as_deref(), Some("aa"));
        assert!(!undoer.has_undo(&at(0, "aa")));
        assert_eq!(text(undoer.redo(&at(0, "aa"))).as_deref(), Some("ba"));
    }

    const ANY: Options = Options {
        match_case: false,
        whole_word: false,
    };

    #[test]
    fn finds_without_overlap_and_counts_characters() {
        assert_eq!(find_all("aaaa", "aa", ANY), [0..2, 2..4]);
        assert_eq!(find_all("é LDA lda", "lda", ANY), [2..5, 6..9]);
        assert!(find_all("lda", "", ANY).is_empty());
        assert!(find_all("ld", "lda", ANY).is_empty());
    }

    #[test]
    fn case_and_whole_words() {
        let case = Options {
            match_case: true,
            ..ANY
        };
        assert_eq!(find_all("LDA lda LDA lda", "lda", case), [4..7, 12..15]);
        let word = Options {
            whole_word: true,
            ..ANY
        };
        assert_eq!(
            find_all("loop loop2 my_loop loop:", "loop", word),
            [0..4, 19..23]
        );
        assert_eq!(
            find_all("$d020 $d0201 $d020", "$d020", word),
            [0..5, 13..18]
        );
    }

    #[test]
    fn moves_wrap_around() {
        let found = [2..5, 10..13];
        assert_eq!(next(&found, (0, 0)), Some(2..5));
        assert_eq!(next(&found, (2, 5)), Some(10..13));
        assert_eq!(next(&found, (10, 13)), Some(2..5));
        assert_eq!(previous(&found, (10, 13)), Some(2..5));
        assert_eq!(previous(&found, (2, 5)), Some(10..13));
        assert_eq!(first_from(&found, 2), Some(2..5));
        assert_eq!(first_from(&found, 11), Some(2..5));
        assert_eq!(next(&[], (0, 0)), None);
    }

    #[test]
    fn replaces_every_range() {
        let text = "é lda lda\n";
        let found = find_all(text, "lda", ANY);
        assert_eq!(replace(text, &found, "ldxx"), "é ldxx ldxx\n");
        assert_eq!(replace(text, &found[1..], ""), "é lda \n");
        assert_eq!(replace("aa", &[0..1, 1..2], "b"), "bb");
    }

    #[test]
    fn line_numbers() {
        assert_eq!(parse_line(" 12 "), Some((12, 1)));
        assert_eq!(parse_line("12:4"), Some((12, 4)));
        assert_eq!(parse_line("0"), None);
        assert_eq!(parse_line("12:"), None);
        assert_eq!(parse_line("x"), None);
    }

    #[test]
    fn selection_becomes_the_query() {
        let mut bar = FindBar::default();
        bar.open(Mode::Find, "loop");
        assert!(bar.is_searching());
        // Several lines, or nothing selected: the last search stays.
        bar.open(Mode::Replace, "a\nb");
        assert_eq!(bar.query, "loop");
        bar.open(Mode::GoToLine, "");
        assert!(!bar.is_searching());
    }
}
