//! The search box (decision 0037): one field and four tabs, All, Commands,
//! Code and Documentation, in the box of `palette.rs`. Tab and Shift+Tab go
//! from tab to tab without leaving the field. Commands come from the menus
//! (`commands.rs`), code from the project's files (`project_search.rs`, which
//! also replaces), documentation from the packs' search indexes.

use std::ops::Range;
use std::path::{Path, PathBuf};

use c64_docs::model::Target;
use c64_i18n::tr;
use egui::{Id, Key, Modifiers, RichText, Ui};

use crate::help_ui::Docs;
use crate::menu::Entry;
use crate::project_search::ProjectSearch;

const QUERY: &str = "finder-query";

/// Rows of each kind in the All tab.
const ALL_COMMANDS: usize = 6;
const ALL_DOCS: usize = 6;
const ALL_CODE: usize = 8;
/// Documentation results listed at most.
const MAX_DOCS: usize = 200;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    All,
    Commands,
    Code,
    Docs,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::All, Tab::Commands, Tab::Code, Tab::Docs];

    fn label(self) -> &'static str {
        match self {
            Tab::All => tr!("All"),
            Tab::Commands => tr!("Commands"),
            Tab::Code => tr!("Code"),
            Tab::Docs => tr!("Documentation"),
        }
    }

    /// The next tab, or the previous one, round.
    pub fn step(self, back: bool) -> Tab {
        let at = Tab::ALL.iter().position(|&t| t == self).unwrap_or(0);
        let n = Tab::ALL.len();
        Tab::ALL[if back { (at + n - 1) % n } else { (at + 1) % n }]
    }
}

/// What the box asks of the IDE.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Run the command at this index of the menus' listing.
    Run(usize),
    /// Open the file and select the result.
    Open(PathBuf, Range<usize>),
    /// Replace in these files, leaving out the lines given (from 0).
    ReplaceAll(Vec<(PathBuf, Vec<usize>)>),
    /// Show this section of the documentation.
    Doc(Target),
    Close,
}

/// A section found in the documentation.
struct DocHit {
    title: String,
    manual: String,
    target: Target,
}

/// A row of the All, Commands or Documentation tab.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Row {
    Command(usize),
    Doc(usize),
    /// File and line in the code results.
    Code(usize, usize),
}

#[derive(Default)]
pub struct Finder {
    open: bool,
    tab: Tab,
    query: String,
    focus: bool,
    /// Select the whole text of the field when it gets the focus.
    select_all: bool,
    scroll: bool,
    /// Selected row of the tab (the Code tab keeps its own).
    selected: usize,
    pub code: ProjectSearch,
    /// Documentation results and what they were searched for.
    docs: Vec<DocHit>,
    docs_key: Option<(String, usize)>,
}

impl Finder {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens the box on `tab`; `query`, if given, is put in the field.
    pub fn open(&mut self, tab: Tab, query: Option<String>) {
        self.open = true;
        self.tab = tab;
        self.focus = true;
        self.select_all = true;
        self.selected = 0;
        if let Some(q) = query.filter(|q| !q.is_empty() && !q.contains('\n')) {
            self.query = q;
        }
    }

    pub fn close(&mut self) {
        self.open = false;
        self.code.unload();
    }

    /// Draws the box. `entries`: the commands of the menus; `root`: the
    /// project's folder, for the names of the files.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        entries: &[Entry],
        docs: &Docs,
        root: Option<&Path>,
    ) -> Option<Outcome> {
        if !self.open {
            return None;
        }
        let shown = crate::palette::show(ctx, Id::unique("finder"), |ui| {
            self.contents(ui, entries, docs, root)
        });
        let outcome = match shown {
            crate::palette::Shown::Closed => Some(Outcome::Close),
            crate::palette::Shown::Open(outcome) => outcome,
        };
        if outcome.is_some() {
            self.close();
        }
        outcome
    }

    fn contents(
        &mut self,
        ui: &mut Ui,
        entries: &[Entry],
        docs: &Docs,
        root: Option<&Path>,
    ) -> Option<Outcome> {
        let query_id = Id::unique(QUERY);
        // Tab goes to the next tab, unless it goes to the replacement field.
        let replacing = self.tab == Tab::Code && self.code.is_replacing();
        if !replacing && ui.memory(|m| m.has_focus(query_id)) {
            let (back, next) = ui.input_mut(|i| {
                (
                    i.count_and_consume_key(Modifiers::SHIFT, Key::Tab),
                    i.count_and_consume_key(Modifiers::NONE, Key::Tab),
                )
            });
            for back in std::iter::repeat_n(true, back).chain(std::iter::repeat_n(false, next)) {
                self.tab = self.tab.step(back);
                self.selected = 0;
                self.scroll = true;
            }
        }
        ui.horizontal(|ui| {
            for tab in Tab::ALL {
                if ui.selectable_label(self.tab == tab, tab.label()).clicked() && self.tab != tab {
                    self.tab = tab;
                    self.selected = 0;
                    self.focus = true;
                }
            }
            ui.weak(tr!("Tab: next tab"));
        });
        let hint = match self.tab {
            Tab::All => tr!("Commands, code, documentation"),
            Tab::Commands => tr!("Enter the name of a command"),
            Tab::Code => tr!("Find in project"),
            Tab::Docs => tr!("Words to search"),
        };
        // Up, Down and Enter, taken before the field: Enter would make it
        // lose the focus.
        let code_keys = (self.tab == Tab::Code).then(|| self.code.keys(ui, query_id));
        let in_query = ui.memory(|m| m.has_focus(query_id));
        let (up, down, enter) = if self.tab == Tab::Code {
            (false, false, false)
        } else {
            ui.input_mut(|i| {
                (
                    i.consume_key(Modifiers::NONE, Key::ArrowUp),
                    i.consume_key(Modifiers::NONE, Key::ArrowDown),
                    in_query && i.consume_key(Modifiers::NONE, Key::Enter),
                )
            })
        };
        let r = ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .id(query_id)
                .hint_text(hint)
                // Tab is ours: it must not move the focus out of the field.
                .lock_focus(true)
                .desired_width(f32::INFINITY),
        );
        if std::mem::take(&mut self.focus) {
            if std::mem::take(&mut self.select_all) {
                crate::find::select_field(ui, query_id, &self.query);
            } else {
                r.request_focus();
            }
        }
        if r.changed() {
            self.selected = 0;
        }
        self.code.search(&self.query);
        self.search_docs(docs);
        ui.add_space(4.0);
        if self.tab == Tab::Code {
            if root.is_none() {
                ui.weak(tr!("No project open."));
                return None;
            }
            return self
                .code
                .contents(ui, root, query_id, code_keys.flatten())
                .map(|o| match o {
                    crate::project_search::Outcome::Open(p, r) => Outcome::Open(p, r),
                    crate::project_search::Outcome::ReplaceAll(f) => Outcome::ReplaceAll(f),
                });
        }
        let rows = self.rows(entries);
        if !rows.is_empty() {
            self.selected = self.selected.min(rows.len() - 1);
            if down {
                self.selected = (self.selected + 1).min(rows.len() - 1);
                self.scroll = true;
            }
            if up {
                self.selected = self.selected.saturating_sub(1);
                self.scroll = true;
            }
        }
        let mut outcome = None;
        if enter && let Some(&row) = rows.get(self.selected) {
            outcome = self.choose(row, entries);
        }
        if rows.is_empty() {
            ui.weak(self.empty_text(docs));
            return outcome;
        }
        let scroll = std::mem::take(&mut self.scroll);
        let (least, most) = crate::palette::list_height(ui);
        egui::ScrollArea::vertical()
            .max_height(most)
            .min_scrolled_height(least)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let mut kind = None;
                for (n, &row) in rows.iter().enumerate() {
                    if self.tab == Tab::All {
                        let this = std::mem::discriminant(&row);
                        if kind != Some(this) {
                            kind = Some(this);
                            self.heading(ui, row, entries);
                        }
                    }
                    let selected = n == self.selected;
                    let r = self.row(ui, row, entries, root, selected);
                    if scroll && selected {
                        r.scroll_to_me(None);
                    }
                    if r.clicked() {
                        outcome = self.choose(row, entries);
                    }
                }
            });
        outcome
    }

    /// Rows of the All, Commands or Documentation tab.
    fn rows(&self, entries: &[Entry]) -> Vec<Row> {
        let commands = || {
            crate::commands::matches(entries, &self.query)
                .into_iter()
                .map(Row::Command)
        };
        let docs = || (0..self.docs.len()).map(Row::Doc);
        match self.tab {
            Tab::Commands => commands().collect(),
            Tab::Docs => docs().collect(),
            Tab::Code => Vec::new(),
            Tab::All => {
                let code = self
                    .code
                    .results()
                    .iter()
                    .enumerate()
                    .flat_map(|(f, file)| (0..file.lines.len()).map(move |l| Row::Code(f, l)))
                    .take(ALL_CODE);
                commands()
                    .take(ALL_COMMANDS)
                    .chain(docs().take(ALL_DOCS))
                    .chain(code)
                    .collect()
            }
        }
    }

    fn choose(&self, row: Row, entries: &[Entry]) -> Option<Outcome> {
        match row {
            Row::Command(i) => entries[i].item.enabled.then_some(Outcome::Run(i)),
            Row::Doc(i) => Some(Outcome::Doc(self.docs[i].target.clone())),
            Row::Code(f, l) => {
                let file = self.code.results().get(f)?;
                Some(Outcome::Open(
                    file.path.clone(),
                    file.lines.get(l)?.first.clone(),
                ))
            }
        }
    }

    /// Title of a group of rows in the All tab, with how many there are.
    fn heading(&self, ui: &mut Ui, row: Row, entries: &[Entry]) {
        let (title, count) = match row {
            Row::Command(_) => (
                tr!("Commands"),
                crate::commands::matches(entries, &self.query).len(),
            ),
            Row::Doc(_) => (tr!("Documentation"), self.docs.len()),
            Row::Code(..) => (
                tr!("Code"),
                self.code.results().iter().map(|f| f.lines.len()).sum(),
            ),
        };
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).strong());
            ui.weak(count.to_string());
        });
    }

    fn row(
        &self,
        ui: &mut Ui,
        row: Row,
        entries: &[Entry],
        root: Option<&Path>,
        selected: bool,
    ) -> egui::Response {
        let full = egui::vec2(ui.available_width(), 0.0);
        // On the accent, weak text cannot be read.
        let weak = if selected {
            ui.visuals().selection.stroke.color.gamma_multiply(0.8)
        } else {
            ui.visuals().weak_text_color()
        };
        match row {
            Row::Command(i) => crate::commands::row(ui, &entries[i], selected),
            Row::Doc(i) => {
                let hit = &self.docs[i];
                let mut job = egui::text::LayoutJob::default();
                let style = ui.style();
                for rich in [
                    RichText::new(&hit.title),
                    RichText::new(format!("  ·  {}", hit.manual)).color(weak),
                ] {
                    rich.append_to(
                        &mut job,
                        style,
                        egui::FontSelection::Default,
                        egui::Align::Center,
                    );
                }
                ui.add(egui::Button::selectable(selected, job).min_size(full))
            }
            Row::Code(f, l) => {
                let file = &self.code.results()[f];
                let hit = &file.lines[l];
                let name = root
                    .and_then(|r| file.path.strip_prefix(r).ok())
                    .unwrap_or(&file.path)
                    .display()
                    .to_string();
                let mono = egui::TextStyle::Monospace.resolve(ui.style());
                let text = if selected {
                    ui.visuals().selection.stroke.color
                } else {
                    ui.visuals().text_color()
                };
                let found = ui.visuals().selection.bg_fill.gamma_multiply(0.45);
                let mut job = egui::text::LayoutJob::default();
                job.append(
                    &format!("{name}:{}  ", hit.line + 1),
                    0.0,
                    egui::TextFormat::simple(mono.clone(), weak),
                );
                let (shown, ranges) = crate::project_search::excerpt(&hit.text, &hit.ranges);
                crate::project_search::append_marked(&mut job, &shown, &ranges, &mono, text, |f| {
                    f.background = found;
                });
                ui.add(
                    egui::Button::selectable(selected, (job, egui::Atom::grow()))
                        .truncate()
                        .min_size(full),
                )
            }
        }
    }

    fn empty_text(&self, docs: &Docs) -> &'static str {
        match self.tab {
            Tab::Docs if self.query.trim().is_empty() => {
                tr!("Enter the words to search for in the documentation.")
            }
            Tab::Docs if docs.loading() => tr!("Loading the documentation…"),
            Tab::Docs => tr!("No result"),
            _ => tr!("No command matches."),
        }
    }

    /// Searches the documentation when the text changes or a manual arrives.
    fn search_docs(&mut self, docs: &Docs) {
        let indexes = docs.indexes();
        let key = (self.query.clone(), indexes.len());
        if self.docs_key.as_ref() == Some(&key) {
            return;
        }
        let tabs = docs.tabs();
        self.docs = c64_docs::search::search(indexes, &self.query)
            .into_iter()
            .take(MAX_DOCS)
            .filter_map(|hit| {
                let section = docs.manual(&hit.manual)?.section(&hit.anchor)?;
                let manual = tabs
                    .iter()
                    .find(|(id, _)| *id == hit.manual)
                    .map_or(hit.manual.clone(), |(_, title)| title.clone());
                Some(DocHit {
                    title: section.title.clone(),
                    manual,
                    target: Target::new(&hit.manual, &hit.anchor),
                })
            })
            .collect();
        self.docs_key = Some(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_and_shift_tab_go_round() {
        assert_eq!(Tab::All.step(false), Tab::Commands);
        assert_eq!(Tab::Docs.step(false), Tab::All);
        assert_eq!(Tab::All.step(true), Tab::Docs);
        assert_eq!(Tab::Code.step(true), Tab::Commands);
    }
}
