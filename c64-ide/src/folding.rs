//! Code folding in the editor, from the indentation and the region markers.
//!
//! A line followed by more indented lines is the header of a block: a label,
//! a directive, or a comment at column 0 above indented code. The lines from
//! `//region Description` to `//endregion` are a block too, whatever their
//! indentation; regions can be nested. In a 64tass source, the markers are
//! `;region` and `;endregion`, and the directives that go in pairs
//! (`.proc`, `.pend`) delimit blocks too (decision 0056), as do the braces of an
//! ACME source. The text itself is never changed: folded lines stay in the galley of the `TextEdit`, with
//! a zero height (see [`collapse`]), so that undo, copy, line numbers and
//! breakpoints keep working on the whole file.
//!
//! Lines are numbered from 0 here.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use egui::text::{CCursor, CCursorRange};
use egui::{Galley, Pos2, Vec2};
use serde::{Deserialize, Serialize};

use crate::highlight::tass::{self, Delimiter};
use crate::highlight::{Language, TokenKind};

/// Foldable block: the header stays visible, the lines up to `last`
/// (included) are hidden when it is folded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub header: usize,
    pub last: usize,
}

impl Region {
    pub fn hidden_lines(&self) -> usize {
        self.last - self.header
    }
}

/// Folded block as saved with the project: its header, found again by its
/// text, as the file may have changed in the meantime.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fold {
    /// Line of the header, from 1.
    pub line: usize,
    /// Text of the header, without the spaces around it.
    pub text: String,
}

/// What a folded marked region shows instead of its header line: its
/// description, in a box that starts where the marker does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    pub text: String,
    /// Characters of the header line that are not shown: `//region` and the
    /// spaces after it. Empty without a description, as the marker is shown.
    pub marker: Range<usize>,
}

impl Label {
    fn new(line: &str, comment: &str) -> Self {
        let marker = line.trim();
        let start = line.chars().take_while(|c| c.is_whitespace()).count();
        let text = marker
            .strip_prefix(comment)
            .and_then(|m| m.strip_prefix("region"))
            .unwrap_or("")
            .trim_start();
        if text.is_empty() {
            return Self {
                text: marker.to_owned(),
                marker: start..start,
            };
        }
        let hidden = marker.chars().count() - text.chars().count();
        Self {
            text: text.to_owned(),
            marker: start..start + hidden,
        }
    }
}

/// Space between the box of a folded region and its description.
pub const LABEL_PADDING: f32 = 4.0;

/// Width of the indentation, or `None` for a blank line.
fn indentation(line: &str, tab_width: usize) -> Option<usize> {
    let mut col = 0;
    for c in line.chars() {
        match c {
            ' ' => col += 1,
            '\t' => col = (col / tab_width + 1) * tab_width,
            c if c.is_whitespace() => {}
            _ => return Some(col),
        }
    }
    None
}

/// What starts a marker: a comment of the language, `//` where there is none.
fn marker_comment(language: Language) -> &'static str {
    language.line_comment().unwrap_or("//")
}

/// Is `line` the comment `//<word>`, alone or followed by a description?
fn is_marker(line: &str, comment: &str, word: &str) -> bool {
    line.trim_start()
        .strip_prefix(comment)
        .and_then(|l| l.strip_prefix(word))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
}

/// Pairs of `//region` and `//endregion` lines, sorted by end. A marker
/// without its counterpart is an ordinary comment.
fn marked_regions(text: &str, comment: &str) -> Vec<Region> {
    let mut found = Vec::new();
    let mut open = Vec::new();
    for (n, line) in text.split('\n').enumerate() {
        if is_marker(line, comment, "region") {
            open.push(n);
        } else if is_marker(line, comment, "endregion")
            && let Some(header) = open.pop()
        {
            found.push(Region { header, last: n });
        }
    }
    found
}

/// Blocks of a 64tass source that a pair of lines delimits, markers or
/// directives, sorted by end. They are nested: one that ends after the block
/// around it is dropped, and a line starts and ends one block at most.
fn tass_blocks(text: &str) -> Vec<Region> {
    enum Open {
        Marker,
        Directive(tass::BlockId),
    }
    let mut found: Vec<Region> = Vec::new();
    let mut open: Vec<(usize, Open)> = Vec::new();
    let (mut line, mut at) = (0, 0);
    for t in Language::Tass.tokenize(text) {
        line += text[at..t.range.start].matches('\n').count();
        at = t.range.start;
        let word = &text[t.range.clone()];
        let closed = match t.kind {
            TokenKind::Comment if is_marker(word, ";", "region") => {
                open.push((line, Open::Marker));
                continue;
            }
            TokenKind::Comment if is_marker(word, ";", "endregion") => {
                open.iter().rposition(|(_, o)| matches!(o, Open::Marker))
            }
            TokenKind::Directive => match tass::delimiter(word) {
                Some(Delimiter::Open(id, _)) => {
                    open.push((line, Open::Directive(id)));
                    continue;
                }
                Some(Delimiter::Close) => open
                    .iter()
                    .rposition(|(_, o)| matches!(o, Open::Directive(id) if id.is_closed_by(word))),
                None => continue,
            },
            _ => continue,
        };
        let Some(n) = closed else { continue };
        let header = open[n].0;
        open.truncate(n);
        let taken = |r: &Region| r.header == header || r.last == line;
        if line > header && !found.iter().any(taken) {
            found.push(Region { header, last: line });
        }
    }
    found
}

/// Blocks of an ACME source, between braces or markers, sorted by end. They are
/// nested; several may end on one line. In `} else {`, the first block ends on
/// the line above, as the second one has this line as its header.
fn acme_blocks(text: &str) -> Vec<Region> {
    let mut found: Vec<Region> = Vec::new();
    // Line, and is it a marker?
    let mut open: Vec<(usize, bool)> = Vec::new();
    let (mut line, mut at) = (0, 0);
    for t in Language::Acme.tokenize(text) {
        line += text[at..t.range.start].matches('\n').count();
        at = t.range.start;
        let marker = match (t.kind, &text[t.range]) {
            (TokenKind::Comment, w) if is_marker(w, ";", "region") => {
                open.push((line, true));
                continue;
            }
            (TokenKind::Operator, "{") => {
                open.push((line, false));
                continue;
            }
            (TokenKind::Comment, w) if is_marker(w, ";", "endregion") => true,
            (TokenKind::Operator, "}") => false,
            _ => continue,
        };
        let Some(n) = open.iter().rposition(|(_, m)| *m == marker) else {
            continue;
        };
        let header = open[n].0;
        open.truncate(n);
        if line > header {
            // Two blocks that start on one line: the outer one.
            found.retain(|r| r.header != header);
            found.push(Region { header, last: line });
        }
    }
    let headers: BTreeSet<usize> = found.iter().map(|r| r.header).collect();
    for r in &mut found {
        r.last -= usize::from(headers.contains(&r.last));
    }
    found.retain(|r| r.last > r.header);
    found
}

/// Pairs of lines that delimit a block in `language`, sorted by end.
fn delimited(text: &str, language: Language) -> Vec<Region> {
    match language {
        Language::Tass => tass_blocks(text),
        Language::Acme => acme_blocks(text),
        _ => marked_regions(text, marker_comment(language)),
    }
}

/// Foldable blocks of a text, sorted by header. Blank lines belong to the
/// block around them, except at its end, where they stay visible. Blocks are
/// always nested: one opened in a marked region ends in it at the latest, and
/// one opened before it does not end inside.
pub fn regions(text: &str, tab_width: usize, language: Language) -> Vec<Region> {
    let marked = delimited(text, language);
    let headers: BTreeSet<usize> = marked.iter().map(|r| r.header).collect();
    let mut ends = marked.iter().peekable();
    let mut found = marked.clone();
    // Lines whose block is still open: (line, indentation), in one list for
    // each marked region around the current line, after that of the file.
    let mut open: Vec<Vec<(usize, usize)>> = vec![Vec::new()];
    let mut last = 0;
    let mut close = |open: &mut Vec<(usize, usize)>, indent: usize, last: usize| {
        while let Some((header, _)) = open.pop_if(|&mut (_, i)| i >= indent) {
            if last > header {
                found.push(Region { header, last });
            }
        }
    };
    for (n, line) in text.split('\n').enumerate() {
        let Some(indent) = indentation(line, tab_width) else {
            continue;
        };
        let mut ended = false;
        while ends.next_if(|r| r.last == n).is_some() {
            ended = true;
            if let Some(mut inner) = open.pop() {
                close(&mut inner, 0, last);
            }
        }
        if ended {
            // The end of a block starts none.
        } else if let Some(current) = open.last_mut() {
            close(current, indent, last);
            if headers.contains(&n) {
                open.push(Vec::new());
            } else {
                current.push((n, indent));
            }
        }
        last = n;
    }
    for mut blocks in open {
        close(&mut blocks, 0, last);
    }
    found.sort_unstable_by_key(|r| r.header);
    found
}

/// Folding state of a document.
#[derive(Clone)]
pub struct Folding {
    language: Language,
    /// Text the state matches, to follow the headers when it changes.
    text: String,
    tab_width: usize,
    regions: Vec<Region>,
    /// Headers of the marked regions.
    marked: BTreeSet<usize>,
    /// Headers of the folded blocks.
    folded: BTreeSet<usize>,
    /// Labels of the folded marked regions, by header.
    labels: BTreeMap<usize, Label>,
    /// For each line: hidden in a folded block?
    hidden: Vec<bool>,
    /// The text changed since the last [`Self::settle`].
    edited: bool,
    /// Blocks were folded or unfolded since the last [`Self::take_changed`].
    changed: bool,
    /// Blocks were restored since the last [`Self::settle`].
    restored: bool,
    /// The cursor must be brought into view once the lines are laid out.
    scroll_to_cursor: bool,
    /// Cursor (character index) at the last [`Self::settle`].
    last_cursor: usize,
    /// Last full galley and its folded version.
    galley: Option<(Arc<Galley>, Arc<Galley>)>,
}

impl Default for Folding {
    fn default() -> Self {
        Self {
            language: Language::KickAss,
            text: String::new(),
            tab_width: 0,
            regions: Vec::new(),
            marked: BTreeSet::new(),
            folded: BTreeSet::new(),
            labels: BTreeMap::new(),
            hidden: Vec::new(),
            edited: false,
            changed: false,
            restored: false,
            scroll_to_cursor: false,
            last_cursor: 0,
            galley: None,
        }
    }
}

impl Folding {
    /// The language of the text changed: its blocks are found again by the
    /// next [`Self::sync`].
    pub fn set_language(&mut self, language: Language) {
        self.language = language;
        // No text has this width.
        self.tab_width = 0;
    }

    /// Follows the text: folded blocks move with their header, and those
    /// whose header is gone are forgotten.
    pub fn sync(&mut self, text: &str) {
        let tab_width = crate::indent::tab_width();
        if self.text == text && self.tab_width == tab_width {
            return;
        }
        if self.text != text {
            if !self.folded.is_empty() {
                self.folded = moved_lines(&self.folded, &self.text, text);
            }
            text.clone_into(&mut self.text);
            self.edited = true;
        }
        self.tab_width = tab_width;
        self.regions = regions(text, tab_width, self.language);
        let markers = |r: &&Region| {
            let header = text.split('\n').nth(r.header).unwrap_or("");
            is_marker(header, marker_comment(self.language), "region")
        };
        self.marked = delimited(text, self.language)
            .iter()
            .filter(markers)
            .map(|r| r.header)
            .collect();
        let regions = &self.regions;
        self.folded.retain(|&h| find(regions, h).is_some());
        self.refresh();
    }

    /// Folded blocks, to save them.
    pub fn folds(&self) -> Vec<Fold> {
        if self.folded.is_empty() {
            return Vec::new();
        }
        self.text
            .split('\n')
            .enumerate()
            .filter(|(n, _)| self.folded.contains(n))
            .map(|(n, line)| Fold {
                line: n + 1,
                text: line.trim().to_owned(),
            })
            .collect()
    }

    /// Folds the saved blocks of a file just opened: for each, the block with
    /// the same header, the nearest one if there are several. Those not found
    /// are dropped, which counts as a change.
    pub fn restore(&mut self, text: &str, folds: &[Fold]) {
        if folds.is_empty() {
            return;
        }
        self.sync(text);
        let lines: Vec<&str> = text.split('\n').map(str::trim).collect();
        let mut free: BTreeSet<usize> = self.regions.iter().map(|r| r.header).collect();
        // Headers still at their place first: they are not taken by others.
        let (kept, moved): (Vec<&Fold>, Vec<&Fold>) = folds.iter().partition(|f| {
            let line = f.line.wrapping_sub(1);
            lines.get(line) == Some(&f.text.as_str()) && free.contains(&line)
        });
        for fold in kept.into_iter().chain(moved) {
            let line = fold.line.saturating_sub(1);
            let nearest = free
                .iter()
                .copied()
                .filter(|&n| lines[n] == fold.text)
                .min_by_key(|n| n.abs_diff(line));
            if let Some(n) = nearest {
                free.remove(&n);
                self.folded.insert(n);
            }
        }
        self.refresh();
        // Opening is not an edit, which would unfold the block of the cursor.
        self.edited = false;
        self.restored = true;
        self.changed = self.folds() != folds;
    }

    /// Were blocks folded or unfolded since the last call? Those that only
    /// follow the text do not count.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    fn refresh(&mut self) {
        self.hidden = vec![false; self.text.split('\n').count()];
        for &header in &self.folded {
            if let Some(r) = find(&self.regions, header) {
                self.hidden[header + 1..=r.last].fill(true);
            }
        }
        self.labels.clear();
        if !self.folded.is_empty() {
            for (n, line) in self.text.split('\n').enumerate() {
                if self.marked.contains(&n) && self.folded.contains(&n) {
                    self.labels
                        .insert(n, Label::new(line, marker_comment(self.language)));
                }
            }
        }
        self.galley = None;
    }

    /// Block whose header is `line`.
    pub fn region(&self, line: usize) -> Option<Region> {
        find(&self.regions, line)
    }

    pub fn is_folded(&self, line: usize) -> bool {
        self.folded.contains(&line)
    }

    /// Label shown instead of `line`, the header of a folded marked region.
    pub fn label(&self, line: usize) -> Option<&Label> {
        self.labels.get(&line)
    }

    pub fn is_hidden(&self, line: usize) -> bool {
        self.hidden.get(line).copied().unwrap_or(false)
    }

    pub fn has_regions(&self) -> bool {
        !self.regions.is_empty()
    }

    pub fn has_folds(&self) -> bool {
        !self.folded.is_empty()
    }

    /// Folds or unfolds the block whose header is `line`.
    pub fn toggle(&mut self, line: usize) {
        if !self.folded.remove(&line) && self.region(line).is_some() {
            self.folded.insert(line);
        }
        self.changed = true;
        self.refresh();
    }

    /// Folds or unfolds the block of `line`: the one it is the header of,
    /// otherwise the smallest one around it.
    pub fn toggle_around(&mut self, line: usize) {
        let around = |r: &&Region| r.header <= line && line <= r.last;
        if let Some(r) = self.regions.iter().rev().find(around) {
            self.toggle(r.header);
        }
    }

    pub fn fold_all(&mut self) {
        self.folded = self.regions.iter().map(|r| r.header).collect();
        self.changed = true;
        self.refresh();
    }

    pub fn unfold_all(&mut self) {
        self.folded.clear();
        self.changed = true;
        self.refresh();
    }

    /// Unfolds what hides `line`.
    pub fn reveal(&mut self, line: usize) {
        if self.is_hidden(line) {
            let regions = &self.regions;
            self.folded
                .retain(|&h| find(regions, h).is_none_or(|r| !(r.header < line && line <= r.last)));
            self.changed = true;
            self.refresh();
        }
    }

    /// Galley to show: `full` without the folded lines.
    pub fn apply(&mut self, full: Arc<Galley>) -> Arc<Galley> {
        // One row per line, as the editor does not wrap.
        if self.folded.is_empty() || full.rows.len() != self.hidden.len() {
            return full;
        }
        match &self.galley {
            Some((source, folded)) if Arc::ptr_eq(source, &full) => folded.clone(),
            _ => {
                let folded = Arc::new(collapse(&full, &self.hidden, &self.labels));
                self.galley = Some((full, folded.clone()));
                folded
            }
        }
    }

    /// After the `TextEdit`: keeps the cursor out of the hidden lines. An edit
    /// in a folded block unfolds it, a move goes over it. Returns the new
    /// cursor if it must change.
    pub fn settle(&mut self, range: CCursorRange, galley: &Galley) -> Option<CCursorRange> {
        let index = range.primary.index.0;
        let previous = std::mem::replace(&mut self.last_cursor, index);
        let edited = std::mem::take(&mut self.edited);
        let restored = std::mem::take(&mut self.restored);
        let line = galley.layout_from_cursor(range.primary).row;
        if !self.is_hidden(line) {
            return self.skip_marker(range, line, index < previous, edited, galley);
        }
        // A file just opened stays at its top, wherever its cursor is.
        self.scroll_to_cursor = !restored;
        if edited {
            self.reveal(line);
            return None;
        }
        let visible = |l: &usize| !self.is_hidden(*l);
        // Going down or right: the line after the block, if there is one.
        let next = (index > previous)
            .then(|| (line..self.hidden.len()).find(visible))
            .flatten();
        if next.is_none() && index >= previous && !range.is_empty() {
            // Selection up to the end of the text (Ctrl+A).
            self.scroll_to_cursor = false;
            return None;
        }
        let target = next.or_else(|| (0..line).rev().find(visible))?;
        let start = line_start(galley, target);
        let row = &galley.rows[target];
        let column = match range.h_pos {
            // Vertical move: same horizontal position.
            Some(x) => row.char_at(x - row.pos.x).0,
            None if next.is_some() => 0,
            None => row.char_count_excluding_newline().0,
        };
        let primary = CCursor::new(start + column);
        self.last_cursor = start + column;
        Some(CCursorRange {
            primary,
            secondary: if range.is_empty() {
                primary
            } else {
                range.secondary
            },
            h_pos: range.h_pos,
        })
    }

    /// Keeps the cursor out of the characters of a marker that a label
    /// replaces: one key press goes over them.
    fn skip_marker(
        &mut self,
        range: CCursorRange,
        line: usize,
        back: bool,
        edited: bool,
        galley: &Galley,
    ) -> Option<CCursorRange> {
        let marker = self.labels.get(&line)?.marker.clone();
        let start = line_start(galley, line);
        let index = range.primary.index.0;
        if edited || index <= start + marker.start || index >= start + marker.end {
            return None;
        }
        let target = start + if back { marker.start } else { marker.end };
        self.last_cursor = target;
        let primary = CCursor::new(target);
        Some(CCursorRange {
            primary,
            secondary: if range.is_empty() {
                primary
            } else {
                range.secondary
            },
            h_pos: range.h_pos,
        })
    }

    /// Last known cursor (character index), even without the focus.
    pub fn last_cursor(&self) -> usize {
        self.last_cursor
    }

    /// Must the cursor be brought into view (once)?
    pub fn take_scroll(&mut self) -> bool {
        std::mem::take(&mut self.scroll_to_cursor)
    }
}

fn find(regions: &[Region], header: usize) -> Option<Region> {
    regions
        .binary_search_by_key(&header, |r| r.header)
        .ok()
        .map(|i| regions[i])
}

/// Index of the first character of a line.
fn line_start(galley: &Galley, line: usize) -> usize {
    galley.rows[..line]
        .iter()
        .map(|r| r.char_count_including_newline().0)
        .sum()
}

/// New numbers of `lines` after an edit: the lines before and after the
/// changed part are followed, as are those still inside it.
fn moved_lines(lines: &BTreeSet<usize>, old: &str, new: &str) -> BTreeSet<usize> {
    let old: Vec<&str> = old.split('\n').collect();
    let new: Vec<&str> = new.split('\n').collect();
    let same = |(a, b): &(&&str, &&str)| a == b;
    let before = old.iter().zip(&new).take_while(same).count();
    let after = old[before..]
        .iter()
        .rev()
        .zip(new[before..].iter().rev())
        .take_while(same)
        .count();
    let changed: Range<usize> = before..new.len() - after;
    lines
        .iter()
        .filter_map(|&l| {
            if l >= old.len() - after {
                Some(l + new.len() - old.len())
            } else {
                (l < before || changed.contains(&l)).then_some(l)
            }
        })
        .collect()
}

/// Galley whose hidden rows have no height and nothing to draw. They keep
/// their characters, so that the cursor positions stay those of the text. The
/// rows of `labels` draw nothing either (the editor paints the label), but
/// their characters are where the label shows them.
fn collapse(full: &Galley, hidden: &[bool], labels: &BTreeMap<usize, Label>) -> Galley {
    let mut galley = full.clone();
    let bottom = full.rect.bottom();
    let mut removed = 0.0;
    for (n, row) in galley.rows.iter_mut().enumerate() {
        let top = full.rows[n].pos.y;
        row.pos = Pos2::new(row.pos.x, top - removed);
        if hidden[n] {
            removed += full.rows.get(n + 1).map_or(bottom, |r| r.pos.y) - top;
            let row = Arc::make_mut(&mut row.row);
            row.size = Vec2::ZERO;
            row.visuals = Default::default();
            // The selection painting looks up the vertices of the glyphs.
            for glyph in &mut row.glyphs {
                glyph.first_vertex = 0;
            }
        } else if let Some(Label { marker, .. }) = labels.get(&n) {
            let row = Arc::make_mut(&mut row.row);
            let left = row.x_offset(marker.start.into());
            let shift = left + LABEL_PADDING - row.x_offset(marker.end.into());
            row.size.x += shift;
            row.visuals = Default::default();
            for (i, glyph) in row.glyphs.iter_mut().enumerate() {
                glyph.first_vertex = 0;
                if i >= marker.end {
                    glyph.pos.x += shift;
                } else if i >= marker.start {
                    glyph.pos.x = left;
                    glyph.advance_width = 0.0;
                }
            }
        }
    }
    galley.rect.max.y -= removed;
    galley
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::FontId;

    const SOURCE: &str = "\
// Setup
    sei

    lda #0
main:
    ldx #5
    .if (x) {
        nop
    }

    rts
end:
    rts";

    fn found(text: &str) -> Vec<(usize, usize)> {
        found_in(Language::KickAss, text)
    }

    fn found_in(language: Language, text: &str) -> Vec<(usize, usize)> {
        regions(text, 4, language)
            .iter()
            .map(|r| (r.header, r.last))
            .collect()
    }

    fn folding(text: &str) -> Folding {
        let mut f = Folding::default();
        f.sync(text);
        f.edited = false;
        f
    }

    fn galley(text: &str) -> Arc<Galley> {
        let ctx = egui::Context::default();
        let mut out = None;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            out = Some(ui.fonts_mut(|f| {
                f.layout_no_wrap(
                    text.to_owned(),
                    FontId::monospace(14.0),
                    egui::Color32::WHITE,
                )
            }));
        });
        output.textures_delta.clear();
        out.unwrap()
    }

    fn line_of(text: &str, range: CCursorRange) -> usize {
        text.chars()
            .take(range.primary.index.0)
            .filter(|&c| c == '\n')
            .count()
    }

    fn start(text: &str, line: usize) -> usize {
        text.split('\n').take(line).map(|l| l.len() + 1).sum()
    }

    fn at(index: usize) -> CCursorRange {
        CCursorRange::one(CCursor::new(index))
    }

    #[test]
    fn blocks_follow_the_indentation() {
        assert_eq!(found(SOURCE), [(0, 3), (4, 10), (6, 7), (11, 12)]);
        assert_eq!(found(""), []);
        assert_eq!(found("10 PRINT\n20 END\n"), []);
        // A comment at column 0 splits the block and opens its own.
        assert_eq!(found("a:\n  nop\n// b\n  nop"), [(0, 1), (2, 3)]);
    }

    #[test]
    fn trailing_blank_lines_stay_visible() {
        assert_eq!(found("a:\n    nop\n\n\nb:\n    nop\n"), [(0, 1), (4, 5)]);
    }

    #[test]
    fn tabs_count_up_to_the_next_stop() {
        assert_eq!(found("a:\n\tnop\n    nop\n  \tnop"), [(0, 3)]);
    }

    #[test]
    fn markers_delimit_a_region() {
        // Whatever the indentation, blank lines before the end included.
        assert_eq!(
            found("//region Init\nsei\ncld\n\n//endregion\nrts"),
            [(0, 4)]
        );
        // Indented code: one block for the header, none for the end marker.
        assert_eq!(
            found("//region Init\n    sei\n//endregion Init\n    rts"),
            [(0, 2)]
        );
        assert_eq!(
            found("//region A\n//region B\nnop\n//endregion\n//endregion"),
            [(0, 4), (1, 3)]
        );
    }

    #[test]
    fn blocks_of_a_64tass_source() {
        let found = |text| found_in(Language::Tass, text);
        // Labels at the start of the line do not split a block.
        assert_eq!(
            found("wait .macro\n    nop\nloop bne loop\n    .endm\n    rts"),
            [(0, 3)]
        );
        assert_eq!(
            found(".if a\n.proc\nnop\n.pend\n.else\nnop\n.fi\nrts"),
            [(0, 6), (1, 3)]
        );
        // Text in a comment or a string, and ends without a start.
        assert_eq!(found("; .proc\nnop\n.pend\n.text \".block\"\n.bend"), []);
        assert_eq!(found(".proc\nnop\n.bend\nnop"), []);
        assert_eq!(found(";region A\nnop\n;endregion"), [(0, 2)]);
        assert_eq!(found("//region A\nnop\n//endregion"), []);
        // Those that cross: the outer one is kept.
        assert_eq!(found(".block\n;region\n.bend\n;endregion"), [(0, 2)]);
        assert_eq!(
            found_in(Language::KickAss, ";region A\nnop\n;endregion"),
            []
        );

        let mut f = Folding::default();
        f.set_language(Language::Tass);
        f.sync(";region Init code\nnop\n;endregion\n.proc\nnop\n.pend");
        f.fold_all();
        assert_eq!(f.label(0).map(|l| l.text.as_str()), Some("Init code"));
        assert_eq!(f.label(3), None, "shown as it is");
        f.set_language(Language::KickAss);
        f.sync(";region Init code\nnop\n;endregion\n.proc\nnop\n.pend");
        assert!(!f.has_regions());
    }

    #[test]
    fn blocks_of_an_acme_source() {
        let found = |text| found_in(Language::Acme, text);
        assert_eq!(
            found("!macro m {\nnop\nloop bne loop\n}\nrts\n!if x { nop }"),
            [(0, 3)]
        );
        assert_eq!(
            found("!if a {\nnop\n} else if b {\nnop\n} else {\nnop\n}"),
            [(0, 1), (2, 3), (4, 6)]
        );
        // Several end on one line; one is empty.
        assert_eq!(
            found("!if a {\n!if b {\nnop\n}\n} else {\n!if c {\nnop\n}}\nrts"),
            [(0, 3), (1, 3), (4, 7), (5, 7)]
        );
        assert_eq!(
            found("!if a {\n} else {\nnop\n}\n!zone { !if b {\nnop\n}\nnop\n}"),
            [(1, 3), (4, 8)]
        );
        assert_eq!(found("; {\nnop\n!text \"}{\"\n}"), []);
        assert_eq!(
            found(";region A\n!if x {\nnop\n}\n;endregion"),
            [(0, 4), (1, 3)]
        );
        // Blocks and indentation.
        assert_eq!(
            found("a\n\t!if x {\nb\n\t\tnop\n\t}\n\trts\nc"),
            [(0, 5), (1, 4), (2, 3)]
        );
    }

    #[test]
    fn regions_and_indented_blocks_are_nested() {
        assert_eq!(
            found("//region A\na:\n    nop\nb:\n    nop\n//endregion\nc:\n    nop"),
            [(0, 5), (1, 2), (3, 4), (6, 7)]
        );
        // A region in a block, with less indented code in it.
        assert_eq!(
            found("a:\n    //region A\nb:\n    nop\n    //endregion\n    rts\nc:"),
            [(0, 5), (1, 4), (2, 3)]
        );
    }

    #[test]
    fn unpaired_markers_are_comments() {
        assert_eq!(found("//region A\nnop\nnop"), []);
        assert_eq!(found("nop\n//endregion\nnop"), []);
        assert_eq!(found("//region A\n    nop\nrts"), [(0, 1)]);
        // The inner one is closed, not the outer one.
        assert_eq!(found("//region A\n//region B\nnop\n//endregion"), [(1, 3)]);
        assert_eq!(found("//regional\nnop\n//endregion"), []);
    }

    #[test]
    fn region_folds_from_its_end_marker() {
        let mut f = folding("//region A\nnop\n//endregion\nrts");
        f.toggle_around(2);
        assert!(f.is_folded(0) && f.is_hidden(1) && f.is_hidden(2) && !f.is_hidden(3));
    }

    #[test]
    fn folded_region_shows_its_description() {
        let text = "a:\n    //region  My  part \n    nop\n    //endregion\n//region\n//endregion";
        let mut f = folding(text);
        assert_eq!(f.label(1), None);
        f.toggle(1);
        f.toggle(4);
        let label = f.label(1).unwrap().clone();
        assert_eq!((label.text.as_str(), label.marker), ("My  part", 4..14));
        // Nothing to show but the marker.
        let label = f.label(4).unwrap();
        assert_eq!(
            (label.text.as_str(), label.marker.clone()),
            ("//region", 0..0)
        );
        // An ordinary block has no label.
        f.toggle(0);
        assert_eq!(f.label(0), None);
    }

    #[test]
    fn label_starts_at_the_indentation_of_the_marker() {
        let text = "    //region Part\n    nop\n    //endregion\n    rts";
        let full = galley(text);
        let mut f = folding(text);
        f.toggle(0);
        let g = f.apply(full.clone());
        let x = |g: &Galley, i: usize| g.pos_from_cursor(CCursor::new(i)).left();
        assert_eq!(x(&g, 4), x(&full, 4));
        assert_eq!(x(&g, 13), x(&full, 4) + LABEL_PADDING);
        // The description keeps its width.
        let width = |g: &Galley| x(g, 17) - x(g, 13);
        assert!((width(&g) - width(&full)).abs() < 0.01);
        // One key press goes over the marker, in both directions.
        f.settle(at(4), &g);
        assert_eq!(f.settle(at(5), &g), Some(at(13)));
        assert_eq!(f.settle(at(12), &g), Some(at(4)));
        // The selection can be painted.
        let mut g = g;
        let all = CCursorRange::select_all(&g);
        egui::text_selection::visuals::paint_text_selection(
            &mut g,
            &egui::Visuals::dark(),
            &all,
            None,
        );
    }

    #[test]
    fn toggle_hides_and_shows() {
        let mut f = folding(SOURCE);
        f.toggle_around(7);
        assert!(f.is_folded(6) && f.is_hidden(7) && !f.is_hidden(8));
        f.toggle_around(5);
        assert!(f.is_folded(4) && f.is_hidden(10) && !f.is_hidden(11));
        // Unfolds both levels.
        f.reveal(7);
        assert!(!f.has_folds());
        f.fold_all();
        let visible: Vec<_> = (0..13).filter(|&l| !f.is_hidden(l)).collect();
        assert_eq!(visible, [0, 4, 11]);
        f.unfold_all();
        assert!(!(0..13).any(|l| f.is_hidden(l)));
    }

    #[test]
    fn folds_follow_their_header() {
        let mut f = folding(SOURCE);
        f.toggle(4);
        // Lines added above.
        let text = SOURCE.replace("    sei", "    sei\n    cld\n    cli");
        f.sync(&text);
        assert!(f.is_folded(6) && f.folded.len() == 1);
        // Header edited.
        let text = text.replace("main:", "start:");
        f.sync(&text);
        assert!(f.is_folded(6));
        // Header removed.
        f.sync(&text.replace("start:\n", ""));
        assert!(!f.has_folds());
    }

    #[test]
    fn saved_folds_are_found_again() {
        let mut f = folding(SOURCE);
        assert!(!f.take_changed());
        f.toggle(4);
        f.toggle(6);
        assert!(f.take_changed() && !f.take_changed());
        let saved = f.folds();
        let fold = |line, text: &str| Fold {
            line,
            text: text.into(),
        };
        assert_eq!(saved, [fold(5, "main:"), fold(7, ".if (x) {")]);

        let reopen = |text: &str, saved: &[Fold]| {
            let mut f = Folding::default();
            f.restore(text, saved);
            assert!(!f.edited);
            let folded: Vec<_> = f.folded.iter().copied().collect();
            (folded, f.take_changed())
        };
        assert_eq!(reopen(SOURCE, &saved), (vec![4, 6], false));
        // Lines added above, by another program.
        let moved = format!("nop\nnop\n{SOURCE}");
        assert_eq!(reopen(&moved, &saved), (vec![6, 8], true));
        // Header gone, or no longer that of a block: dropped.
        let renamed = SOURCE.replace("main:", "start:");
        assert_eq!(reopen(&renamed, &saved), (vec![6], true));
        assert_eq!(reopen("main:\nrts", &saved), (vec![], true));
        assert_eq!(reopen("", &saved), (vec![], true));
    }

    #[test]
    fn opening_with_folds_does_not_scroll() {
        let mut f = Folding::default();
        let last = Fold {
            line: 12,
            text: "end:".into(),
        };
        f.restore(SOURCE, &[last]);
        let g = f.apply(galley(SOURCE));
        // The cursor of a new text is at its end, here in the folded block.
        let r = f.settle(at(SOURCE.len()), &g).unwrap();
        assert_eq!(line_of(SOURCE, r), 11);
        assert!(f.has_folds() && !f.take_scroll());
    }

    #[test]
    fn saved_folds_with_the_same_header_take_the_nearest() {
        let text = "a:\n  nop\na:\n  nop\na:\n  nop";
        let restored = |lines: &[usize]| {
            let saved: Vec<Fold> = lines
                .iter()
                .map(|&line| Fold {
                    line,
                    text: "a:".into(),
                })
                .collect();
            let mut f = Folding::default();
            f.restore(text, &saved);
            f.folded.iter().copied().collect::<Vec<_>>()
        };
        assert_eq!(restored(&[3]), [2]);
        assert_eq!(restored(&[9]), [4]);
        // One already at its place is not taken by another.
        assert_eq!(restored(&[2, 3]), [0, 2]);
        assert_eq!(restored(&[0, 1, 3, 5, 7]), [0, 2, 4]);
    }

    #[test]
    fn folded_rows_take_no_room() {
        let full = galley(SOURCE);
        let mut f = folding(SOURCE);
        f.toggle(4);
        let folded = f.apply(full.clone());
        assert_eq!(folded.rows[11].pos.y, full.rows[5].pos.y);
        assert_eq!(
            folded.rect.height(),
            full.rect.height() - (full.rows[11].pos.y - full.rows[5].pos.y)
        );
        assert_eq!(folded.end().index, full.end().index);
        // A click on the row after the header reaches the next visible line.
        let click = Vec2::new(0.0, folded.rows[11].rect().center().y);
        assert_eq!(folded.cursor_from_pos(click).index.0, start(SOURCE, 11));
        // Same galley while nothing changes.
        assert!(Arc::ptr_eq(&folded, &f.apply(full)));
    }

    #[test]
    fn selecting_over_a_fold_can_be_painted() {
        let mut f = folding(SOURCE);
        f.fold_all();
        let mut g = f.apply(galley(SOURCE));
        let all = CCursorRange::select_all(&g);
        egui::text_selection::visuals::paint_text_selection(
            &mut g,
            &egui::Visuals::dark(),
            &all,
            None,
        );
        assert_eq!(f.settle(all, &g), None);
    }

    #[test]
    fn cursor_moves_over_folds() {
        let mut f = folding(SOURCE);
        f.toggle(4);
        let g = f.apply(galley(SOURCE));
        let header = start(SOURCE, 4);
        let next = start(SOURCE, 11);

        // Right at the end of the header, then left.
        assert_eq!(f.settle(at(header + 5), &g), None);
        assert_eq!(f.settle(at(header + 6), &g), Some(at(next)));
        assert_eq!(f.settle(at(next - 1), &g), Some(at(header + 5)));

        // Down, then up: the column is kept.
        f.settle(at(header + 2), &g);
        let (down, h) = g.cursor_down_one_row(&CCursor::new(header + 2), None);
        let range = CCursorRange {
            h_pos: h,
            ..CCursorRange::one(down)
        };
        let r = f.settle(range, &g).unwrap();
        assert_eq!(r.primary.index.0, next + 2);
        let (up, h) = g.cursor_up_one_row(&r.primary, h);
        let range = CCursorRange {
            h_pos: h,
            ..CCursorRange::one(up)
        };
        let r = f.settle(range, &g).unwrap();
        assert_eq!(r.primary.index.0, header + 2);
        assert!(f.has_folds());
    }

    #[test]
    fn folding_around_the_cursor_moves_it_to_the_header() {
        let mut f = folding(SOURCE);
        let full = galley(SOURCE);
        let cursor = at(start(SOURCE, 5) + 3);
        assert_eq!(f.settle(cursor, &full), None);
        f.toggle_around(5);
        let g = f.apply(full);
        let r = f.settle(cursor, &g).unwrap();
        assert_eq!(line_of(SOURCE, r), 4);
    }

    #[test]
    fn editing_a_hidden_line_unfolds_it() {
        let mut f = folding(SOURCE);
        f.toggle(4);
        // Enter at the end of the header.
        let text = SOURCE.replace("main:\n", "main:\n\n");
        f.sync(&text);
        assert!(f.is_folded(4));
        let g = f.apply(galley(&text));
        assert_eq!(f.settle(at(start(&text, 5)), &g), None);
        assert!(!f.has_folds() && f.take_scroll());
    }
}
