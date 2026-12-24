//! Find and replace in every text file of the project (decision 0037): the
//! files searched, the results by file and line, the replacement, and the
//! Code tab of the search box (`finder.rs`, decision 0037), which owns the
//! search field. Positions are character indexes, as in `find`.

use std::collections::HashMap;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use c64_i18n::tr;
use egui::{Id, Key, Modifiers, RichText, Ui};

use crate::find::{self, Options};
use crate::project::TreeNode;

/// Results kept at most: past it the search stops.
pub const MAX_RESULTS: usize = 2000;

/// Characters of a line shown before its first result.
const CONTEXT: usize = 40;

/// Text of a file, as the search sees it (lines ended by `\n`).
pub struct Source {
    pub path: PathBuf,
    pub text: String,
    /// Open in a tab: the text is the editor's, unsaved changes included.
    pub open: bool,
}

/// Files to search: those of the tree except the sprite, font and music files
/// and the files generated from them, with the text of the open tabs in place
/// of the file. Files that are not UTF-8 text are left out.
pub fn sources(tree: &[TreeNode], open: &[(PathBuf, String)]) -> Vec<Source> {
    fn walk(nodes: &[TreeNode], open: &HashMap<&Path, &String>, out: &mut Vec<Source>) {
        // Exports of the assets of this folder, written again on each change.
        let generated: Vec<PathBuf> = nodes
            .iter()
            .filter(|n| n.children.is_none() && crate::asset_ui::is_asset(&n.path))
            .flat_map(|n| {
                let (asm, bin) = crate::assets::export_paths(&n.path);
                [asm, bin]
            })
            .collect();
        for node in nodes {
            if let Some(children) = &node.children {
                walk(children, open, out);
            } else if !crate::asset_ui::is_asset(&node.path) && !generated.contains(&node.path) {
                if let Some(text) = open.get(node.path.as_path()) {
                    out.push(Source {
                        path: node.path.clone(),
                        text: (*text).clone(),
                        open: true,
                    });
                } else if let Some(text) = read_text(&node.path) {
                    out.push(Source {
                        path: node.path.clone(),
                        text,
                        open: false,
                    });
                }
            }
        }
    }
    let open: HashMap<&Path, &String> = open.iter().map(|(p, t)| (p.as_path(), t)).collect();
    let mut out = Vec::new();
    walk(tree, &open, &mut out);
    out
}

/// A file read as text, CRLF turned into LF like `Document::open`.
fn read_text(path: &Path) -> Option<String> {
    let text = String::from_utf8(fs::read(path).ok()?).ok()?;
    Some(if text.contains("\r\n") {
        text.replace("\r\n", "\n")
    } else {
        text
    })
}

/// A line with one result or more.
#[derive(Debug, Clone, PartialEq)]
pub struct LineHit {
    /// From 0.
    pub line: usize,
    /// Text of the line.
    pub text: String,
    /// Results in the line (characters of the line).
    pub ranges: Vec<Range<usize>>,
    /// First result in the file (characters of the file).
    pub first: Range<usize>,
    /// Replaced by "Replace all".
    pub included: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FileHits {
    pub path: PathBuf,
    pub open: bool,
    pub lines: Vec<LineHit>,
}

impl FileHits {
    pub fn count(&self) -> usize {
        self.lines.iter().map(|l| l.ranges.len()).sum()
    }
}

/// Results of `query` in the sources; `true` when it stopped at `limit`.
pub fn search(
    sources: &[Source],
    query: &str,
    options: Options,
    limit: usize,
) -> (Vec<FileHits>, bool) {
    let mut files = Vec::new();
    let mut total = 0;
    for source in sources {
        let found = find::find_all(&source.text, query, options);
        if found.is_empty() {
            continue;
        }
        if total == limit {
            return (files, true);
        }
        let mut lines = by_line(&source.text, &found);
        let mut truncated = false;
        let mut kept = 0;
        lines.retain_mut(|l| {
            let room = limit - total - kept;
            if room == 0 {
                truncated = true;
                return false;
            }
            if l.ranges.len() > room {
                l.ranges.truncate(room);
                truncated = true;
            }
            kept += l.ranges.len();
            true
        });
        total += kept;
        if !lines.is_empty() {
            files.push(FileHits {
                path: source.path.clone(),
                open: source.open,
                lines,
            });
        }
        if truncated {
            return (files, true);
        }
    }
    (files, false)
}

/// Groups results (sorted, on one line each) by line.
fn by_line(text: &str, found: &[Range<usize>]) -> Vec<LineHit> {
    let mut lines: Vec<LineHit> = Vec::new();
    let mut found = found.iter().peekable();
    let mut start = 0;
    for (n, line) in text.split('\n').enumerate() {
        let len = line.chars().count();
        let end = start + len;
        let mut hit: Option<LineHit> = None;
        while let Some(r) = found.next_if(|r| r.start <= end) {
            let local = r.start - start..(r.end - start).min(len);
            match &mut hit {
                Some(h) => h.ranges.push(local),
                None => {
                    hit = Some(LineHit {
                        line: n,
                        text: line.to_owned(),
                        ranges: vec![local],
                        first: r.clone(),
                        included: true,
                    })
                }
            }
        }
        lines.extend(hit);
        if found.peek().is_none() {
            break;
        }
        start = end + 1;
    }
    lines
}

/// `text` with the results of `query` replaced, except in the lines of
/// `skipped` (from 0); also the number of places replaced.
pub fn replace_lines(
    text: &str,
    query: &str,
    options: Options,
    with: &str,
    skipped: &[usize],
) -> (String, usize) {
    let found = find::find_all(text, query, options);
    let mut kept = Vec::new();
    let mut line = 0;
    let mut chars = text.chars().enumerate().peekable();
    for r in found {
        // Line of `r.start`: count the line ends before it.
        while let Some((_, c)) = chars.next_if(|(i, _)| *i < r.start) {
            if c == '\n' {
                line += 1;
            }
        }
        if !skipped.contains(&line) {
            kept.push(r);
        }
    }
    let count = kept.len();
    (find::replace(text, &kept, with), count)
}

/// Part of a line to show: from a little before the first result, the
/// indentation left out. Also the ranges moved to it.
pub fn excerpt(line: &str, ranges: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
    let indent = line.chars().take_while(|c| c.is_whitespace()).count();
    let first = ranges.first().map_or(0, |r| r.start);
    let from = indent.max(first.saturating_sub(CONTEXT)).min(first);
    let mut text: String = line.chars().skip(from).collect();
    let mut moved: Vec<Range<usize>> = ranges
        .iter()
        .map(|r| r.start - from..r.end - from)
        .collect();
    if from > indent {
        text.insert(0, '…');
        for r in &mut moved {
            *r = r.start + 1..r.end + 1;
        }
    }
    (text, moved)
}

/// Line after replacement, and the places of the new text in it.
fn replaced(line: &str, ranges: &[Range<usize>], with: &str) -> (String, Vec<Range<usize>>) {
    let new = find::replace(line, ranges, with);
    let len = with.chars().count();
    let mut shift = 0isize;
    let places = ranges
        .iter()
        .map(|r| {
            let start = (r.start as isize + shift) as usize;
            shift += len as isize - (r.end - r.start) as isize;
            start..start + len
        })
        .collect();
    (new, places)
}

/// What the box asks of the IDE.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Open the file and select the result.
    Open(PathBuf, Range<usize>),
    /// Replace in these files, leaving out the lines given (from 0).
    ReplaceAll(Vec<(PathBuf, Vec<usize>)>),
}

/// Find (and replace) in the project: the Code tab of the search box.
#[derive(Default)]
pub struct ProjectSearch {
    replacing: bool,
    /// Text searched by the last run.
    query: String,
    replacement: String,
    options: Options,
    sources: Vec<Source>,
    results: Vec<FileHits>,
    truncated: bool,
    /// Selected row: file and line in `results`.
    selected: Option<(usize, usize)>,
    /// Bring the selected row into view on the next frame.
    scroll: bool,
}

const REPLACEMENT: &str = "project-search-replacement";

impl ProjectSearch {
    /// Takes these files to search; `replacing` shows the replacement.
    pub fn load(&mut self, replacing: bool, sources: Vec<Source>) {
        self.replacing = replacing;
        self.sources = sources;
        self.results.clear();
        self.query.clear();
    }

    /// Drops the texts: they are read again at the next opening.
    pub fn unload(&mut self) {
        self.sources.clear();
        self.results.clear();
    }

    pub fn is_replacing(&self) -> bool {
        self.replacing
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn replacement(&self) -> &str {
        &self.replacement
    }

    pub fn options(&self) -> Options {
        self.options
    }

    pub fn results(&self) -> &[FileHits] {
        &self.results
    }

    /// Searches `query`, unless it was the last one searched.
    pub fn search(&mut self, query: &str) {
        if query != self.query || self.results.is_empty() && !query.is_empty() {
            self.query = query.to_owned();
            self.run();
        }
    }

    fn run(&mut self) {
        let (results, truncated) = search(&self.sources, &self.query, self.options, MAX_RESULTS);
        self.results = results;
        self.truncated = truncated;
        self.selected = (!self.results.is_empty()).then_some((0, 0));
        self.scroll = true;
    }

    /// The Code tab under the search field `query_id`; `keys`: what
    /// `keys` took before the field was drawn.
    pub fn contents(
        &mut self,
        ui: &mut Ui,
        root: Option<&Path>,
        query_id: Id,
        keys: Option<Key>,
    ) -> Option<Outcome> {
        let mut outcome = None;
        if self.replacing {
            find::tab_to(ui, query_id, Id::unique(REPLACEMENT));
            find::tab_to(ui, Id::unique(REPLACEMENT), query_id);
        }
        let changed = ui
            .horizontal(|ui| {
                let options = ui
                    .toggle_value(&mut self.options.match_case, "Aa")
                    .on_hover_text(tr!("Match case"))
                    .changed()
                    | ui.toggle_value(&mut self.options.whole_word, tr!("Word"))
                        .on_hover_text(tr!("Whole words only"))
                        .changed();
                if options {
                    ui.memory_mut(|m| m.request_focus(query_id));
                }
                self.summary(ui);
                options
            })
            .inner;
        if self.replacing {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.replacement)
                        .id(Id::unique(REPLACEMENT))
                        .hint_text(tr!("Replace with"))
                        .lock_focus(true)
                        .desired_width(ui.available_width() - 110.0),
                );
                let some = self.included() > 0;
                if ui
                    .add_enabled(some, egui::Button::new(tr!("Replace all")))
                    .clicked()
                {
                    outcome = Some(self.replace_outcome());
                }
            });
        }
        if changed {
            self.run();
        }
        if !self.results.is_empty() {
            ui.separator();
            if let Some(o) = self.list(ui, root) {
                outcome = Some(o);
            }
        }
        match keys {
            Some(Key::Enter) if !self.replacing => {
                outcome = outcome.or_else(|| self.open_selected())
            }
            _ => {}
        }
        outcome
    }

    /// Up, Down and Enter, taken before the fields see them.
    pub fn keys(&mut self, ui: &Ui, query_id: Id) -> Option<Key> {
        // Read before `input_mut`: egui cannot lock its memory inside it.
        let in_query = ui.memory(|m| m.has_focus(query_id));
        let (up, down, enter) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                in_query && i.consume_key(Modifiers::NONE, Key::Enter),
            )
        });
        if up {
            self.move_selection(false);
        }
        if down {
            self.move_selection(true);
        }
        enter.then_some(Key::Enter)
    }

    fn move_selection(&mut self, down: bool) {
        let rows: Vec<(usize, usize)> = self
            .results
            .iter()
            .enumerate()
            .flat_map(|(f, file)| (0..file.lines.len()).map(move |l| (f, l)))
            .collect();
        if rows.is_empty() {
            return;
        }
        let at = self
            .selected
            .and_then(|s| rows.iter().position(|r| *r == s))
            .unwrap_or(0);
        let at = if down {
            (at + 1).min(rows.len() - 1)
        } else {
            at.saturating_sub(1)
        };
        self.selected = Some(rows[at]);
        self.scroll = true;
    }

    fn open_selected(&self) -> Option<Outcome> {
        let (f, l) = self.selected?;
        let file = self.results.get(f)?;
        Some(Outcome::Open(
            file.path.clone(),
            file.lines.get(l)?.first.clone(),
        ))
    }

    /// Places that "Replace all" changes.
    fn included(&self) -> usize {
        self.results
            .iter()
            .flat_map(|f| &f.lines)
            .filter(|l| l.included)
            .map(|l| l.ranges.len())
            .sum()
    }

    fn replace_outcome(&self) -> Outcome {
        Outcome::ReplaceAll(
            self.results
                .iter()
                .filter(|f| f.lines.iter().any(|l| l.included))
                .map(|f| {
                    let skipped = f
                        .lines
                        .iter()
                        .filter(|l| !l.included)
                        .map(|l| l.line)
                        .collect();
                    (f.path.clone(), skipped)
                })
                .collect(),
        )
    }

    fn summary(&self, ui: &mut Ui) {
        if self.query.is_empty() {
            ui.weak(tr!("Enter the text to find in the files of the project."));
            return;
        }
        if self.results.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, tr!("No result"));
            return;
        }
        let count: usize = self.results.iter().map(FileHits::count).sum();
        let mut text = tr!(
            "{count} result(s) in {files} file(s)",
            count = count,
            files = self.results.len()
        );
        if self.truncated {
            text = tr!("{text} (limit reached)", text = text);
        }
        ui.label(text);
        if !self.replacing {
            ui.weak(tr!("Enter opens the result"));
        }
    }

    fn list(&mut self, ui: &mut Ui, root: Option<&Path>) -> Option<Outcome> {
        let mut outcome = None;
        let mono = egui::TextStyle::Monospace.resolve(ui.style());
        let text_color = ui.visuals().text_color();
        let weak = ui.visuals().weak_text_color();
        let accent = ui.visuals().selection.bg_fill;
        let found_bg = accent.gamma_multiply(0.45);
        let removed = ui.visuals().error_fg_color;
        let added = crate::theme::success_color();
        let on_accent = ui.visuals().selection.stroke.color;
        let (least, most) = crate::palette::list_height(ui);
        let scroll = std::mem::take(&mut self.scroll);
        let replacing = self.replacing;
        let replacement = self.replacement.clone();
        let selected = self.selected;
        egui::ScrollArea::vertical()
            .max_height(most)
            .min_scrolled_height(least)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (f, file) in self.results.iter_mut().enumerate() {
                    let name = root
                        .and_then(|r| file.path.strip_prefix(r).ok())
                        .unwrap_or(&file.path)
                        .display()
                        .to_string();
                    ui.horizontal(|ui| {
                        if replacing {
                            let mut all = file.lines.iter().all(|l| l.included);
                            if ui.checkbox(&mut all, "").changed() {
                                for l in &mut file.lines {
                                    l.included = all;
                                }
                            }
                        }
                        let mut label = RichText::new(name).strong();
                        if file.open {
                            label = label.italics();
                        }
                        ui.label(label);
                        ui.weak(file.count().to_string());
                    });
                    for (l, hit) in file.lines.iter_mut().enumerate() {
                        let is_selected = selected == Some((f, l));
                        // On the accent, every part in its text colour.
                        let (text_color, weak) = if is_selected {
                            (on_accent, on_accent)
                        } else {
                            (text_color, weak)
                        };
                        let (shown, ranges) = excerpt(&hit.text, &hit.ranges);
                        let mut job = egui::text::LayoutJob::default();
                        let number = format!("{:>5}  ", hit.line + 1);
                        job.append(&number, 0.0, egui::TextFormat::simple(mono.clone(), weak));
                        let mark = if replacing { removed } else { text_color };
                        append_marked(&mut job, &shown, &ranges, &mono, text_color, |fmt| {
                            fmt.background = found_bg;
                            fmt.color = mark;
                            if replacing {
                                fmt.strikethrough = egui::Stroke::new(1.0, removed);
                            }
                        });
                        if replacing && hit.included {
                            let (new, places) = replaced(&hit.text, &hit.ranges, &replacement);
                            let (new, places) = excerpt(&new, &places);
                            job.append("  →  ", 0.0, egui::TextFormat::simple(mono.clone(), weak));
                            append_marked(&mut job, &new, &places, &mono, text_color, |fmt| {
                                fmt.color = added;
                            });
                        }
                        let row = ui.horizontal(|ui| {
                            if replacing {
                                ui.add_space(18.0);
                                ui.checkbox(&mut hit.included, "");
                            }
                            ui.add(
                                egui::Button::selectable(is_selected, (job, egui::Atom::grow()))
                                    .truncate()
                                    .min_size(egui::vec2(ui.available_width(), 0.0)),
                            )
                        });
                        let response = row.inner;
                        if scroll && is_selected {
                            response.scroll_to_me(None);
                        }
                        if response.clicked() {
                            outcome = Some(Outcome::Open(file.path.clone(), hit.first.clone()));
                        }
                    }
                }
            });
        outcome
    }
}

/// Appends `text` to `job`, the `ranges` in the format `mark` makes.
pub fn append_marked(
    job: &mut egui::text::LayoutJob,
    text: &str,
    ranges: &[Range<usize>],
    font: &egui::FontId,
    color: egui::Color32,
    mark: impl Fn(&mut egui::TextFormat),
) {
    let plain = egui::TextFormat::simple(font.clone(), color);
    let mut marked = plain.clone();
    mark(&mut marked);
    let chars: Vec<char> = text.chars().collect();
    let mut at = 0;
    for r in ranges {
        let r = r.start.min(chars.len())..r.end.min(chars.len());
        job.append(
            &chars[at..r.start].iter().collect::<String>(),
            0.0,
            plain.clone(),
        );
        job.append(
            &chars[r.clone()].iter().collect::<String>(),
            0.0,
            marked.clone(),
        );
        at = r.end;
    }
    job.append(&chars[at..].iter().collect::<String>(), 0.0, plain);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(path: &str, text: &str) -> Source {
        Source {
            path: PathBuf::from(path),
            text: text.to_owned(),
            open: false,
        }
    }

    #[test]
    fn results_are_grouped_by_file_and_line() {
        let sources = [
            source("a.asm", "lda border\nsta border ; border\nrts"),
            source("b.asm", "nothing here"),
            source("c.asm", "\n\ninc border"),
        ];
        let (files, truncated) = search(&sources, "border", Options::default(), 100);
        assert!(!truncated);
        assert_eq!(files.len(), 2);
        let a = &files[0];
        assert_eq!(a.path, PathBuf::from("a.asm"));
        assert_eq!(a.count(), 3);
        assert_eq!(a.lines[0].line, 0);
        assert_eq!(a.lines[0].ranges, vec![4..10]);
        assert_eq!(a.lines[1].line, 1);
        assert_eq!(a.lines[1].text, "sta border ; border");
        assert_eq!(a.lines[1].ranges, vec![4..10, 13..19]);
        assert_eq!(a.lines[1].first, 15..21);
        assert_eq!(files[1].lines[0].line, 2);
        assert_eq!(files[1].lines[0].first, 6..12);
    }

    #[test]
    fn the_search_stops_at_the_limit() {
        let sources = [source("a", "x x\nx"), source("b", "x")];
        let (files, truncated) = search(&sources, "x", Options::default(), 2);
        assert!(truncated);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].count(), 2);
        let (files, truncated) = search(&sources, "x", Options::default(), 4);
        assert!(!truncated);
        assert_eq!(files.iter().map(FileHits::count).sum::<usize>(), 4);
    }

    #[test]
    fn non_ascii_text_keeps_character_positions() {
        let sources = [source("a", "; été\n; café été")];
        let (files, _) = search(&sources, "été", Options::default(), 10);
        assert_eq!(files[0].lines[1].ranges, vec![7..10]);
        assert_eq!(files[0].lines[1].first, 13..16);
    }

    #[test]
    fn replacement_leaves_out_skipped_lines() {
        let text = "a b\nb a a\na";
        let (new, count) = replace_lines(text, "a", Options::default(), "xy", &[1]);
        assert_eq!(new, "xy b\nb a a\nxy");
        assert_eq!(count, 2);
        let (new, count) = replace_lines(text, "A", Options::default(), "z", &[]);
        assert_eq!(new, "z b\nb z z\nz");
        assert_eq!(count, 4);
    }

    #[test]
    fn excerpt_drops_indentation_and_far_text() {
        let (text, ranges) = excerpt("    lda #1", std::slice::from_ref(&(4..7)));
        assert_eq!(text, "lda #1");
        assert_eq!(ranges, vec![0..3]);
        let line = format!("{}target", "x".repeat(60));
        let (text, ranges) = excerpt(&line, std::slice::from_ref(&(60..66)));
        assert!(text.starts_with('…'));
        assert_eq!(
            &text.chars().skip(ranges[0].start).collect::<String>(),
            "target"
        );
    }

    #[test]
    fn preview_places_the_new_text() {
        let (line, places) = replaced("ab ab", &[0..2, 3..5], "xyz");
        assert_eq!(line, "xyz xyz");
        assert_eq!(places, vec![0..3, 4..7]);
    }

    #[test]
    fn sources_skip_assets_and_use_open_tabs() {
        let dir = std::env::temp_dir().join(format!("ks-search-{}", std::process::id()));
        fs::create_dir_all(dir.join("lib")).unwrap();
        fs::write(dir.join("main.asm"), "on disk\r\nline 2").unwrap();
        fs::write(dir.join("lib/irq.asm"), "irq").unwrap();
        fs::write(dir.join("ship.sprites"), "sprite text").unwrap();
        fs::write(dir.join("ship.sprites.asm"), "generated").unwrap();
        fs::write(dir.join("data.bin"), [0xff, 0xfe, 0x00]).unwrap();
        let tree = crate::project::scan_dir(&dir);
        let open = [(dir.join("lib/irq.asm"), "edited".to_owned())];
        let found = sources(&tree, &open);
        let mut names: Vec<_> = found
            .iter()
            .map(|s| {
                (
                    s.path.strip_prefix(&dir).unwrap().to_owned(),
                    s.text.as_str(),
                    s.open,
                )
            })
            .collect();
        names.sort();
        assert_eq!(
            names,
            vec![
                (PathBuf::from("lib/irq.asm"), "edited", true),
                (PathBuf::from("main.asm"), "on disk\nline 2", false),
            ]
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}
