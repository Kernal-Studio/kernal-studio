//! Find and replace, search box, folding commands.

use super::*;

/// Folding command of the menu and the shortcuts.
#[derive(Clone, Copy)]
pub(super) enum FoldCommand {
    /// Block of the cursor.
    Toggle,
    FoldAll,
    UnfoldAll,
}

impl IdeApp {
    /// Folds or unfolds blocks of the active document.
    pub(super) fn fold(&mut self, command: FoldCommand) {
        let Some(a) = self.active_text() else {
            return;
        };
        let doc = &mut self.docs[a];
        doc.folding.sync(&doc.text);
        match command {
            FoldCommand::Toggle => {
                // Not `self.cursor`: a menu takes the focus of the editor.
                let line = doc.line_col(doc.folding.last_cursor()).0;
                doc.folding.toggle_around(line - 1);
            }
            FoldCommand::FoldAll => doc.folding.fold_all(),
            FoldCommand::UnfoldAll => doc.folding.unfold_all(),
        }
    }

    /// Selected characters of the active document (start, end), even without
    /// the focus.
    pub(super) fn editor_selection(&self, ctx: &egui::Context) -> (usize, usize) {
        let (start, end) = self.editor_range(ctx);
        match &self.selected_result {
            Some(r) if start == end && r.end == end => (r.start, r.end),
            _ => (start, end),
        }
    }

    /// Selection known to egui.
    pub(super) fn editor_range(&self, ctx: &egui::Context) -> (usize, usize) {
        self.active_text()
            .and_then(|a| egui::text_edit::TextEditState::load(ctx, self.text_id(a)))
            .and_then(|state| state.cursor.char_range())
            .map_or((0, 0), |range| {
                let r = range.as_sorted_char_range();
                (r.start.0, r.end.0)
            })
    }

    pub(super) fn open_find(&mut self, ctx: &egui::Context, mode: find::Mode) {
        let Some(a) = self.active_text() else {
            return;
        };
        let (start, end) = self.editor_selection(ctx);
        let text = &self.docs[a].text;
        let selected = text.get(char_to_byte(text, start)..char_to_byte(text, end));
        self.find.open(mode, selected.unwrap_or_default());
        if start < end {
            self.selected_result = Some(start..end);
        }
    }

    /// The search box: commands of the menus (listed each frame, so that
    /// their state is current; a chosen one runs through its menu code),
    /// code of the project and documentation.
    pub(super) fn finder(&mut self, ctx: &egui::Context) {
        if !self.finder.is_open() {
            return;
        }
        let mut listing = crate::menu::Listing::new();
        self.menus(ctx, &mut Menu::list(&mut listing));
        let root = self.project.as_ref().map(|p| p.root.clone());
        let outcome = self
            .finder
            .show(ctx, &listing.entries, &self.help, root.as_deref());
        match outcome {
            Some(crate::finder::Outcome::Run(index)) => {
                let mut run = crate::menu::Listing::run(index);
                self.menus(ctx, &mut Menu::list(&mut run));
                self.focus_editor = true;
            }
            Some(crate::finder::Outcome::Open(path, range)) => {
                self.actions.push(Action::Select(path, range));
            }
            Some(crate::finder::Outcome::ReplaceAll(files)) => {
                self.actions.push(Action::ReplaceInProject(files));
                self.focus_editor = true;
            }
            Some(crate::finder::Outcome::Doc(target)) => {
                // Ctrl+click: in a new tab, as for a link.
                self.show_help(target, ctx.input(|i| i.modifiers.command));
            }
            Some(crate::finder::Outcome::Close) => self.focus_editor = true,
            None => {}
        }
    }

    /// Opens the search box on `tab`; the files of the project are read for
    /// the Code tab (and All). Find and replace in project put the text
    /// selected in the editor in the field.
    pub(super) fn open_finder(
        &mut self,
        ctx: &egui::Context,
        tab: crate::finder::Tab,
        replacing: bool,
    ) {
        self.help.ensure_loaded(ctx);
        let selected = self
            .active_text()
            .map(|a| {
                let (start, end) = self.editor_selection(ctx);
                let text = &self.docs[a].text;
                text.get(char_to_byte(text, start)..char_to_byte(text, end))
                    .unwrap_or_default()
                    .to_owned()
            })
            .unwrap_or_default();
        let sources = self.sources();
        self.finder.code.load(replacing, sources);
        let query = (tab == crate::finder::Tab::Code).then_some(selected);
        self.finder.open(tab, query);
    }

    /// "Replace all" of the find in project box: open tabs are changed in the
    /// editor (one undo step each, unsaved), other files on disk.
    pub(super) fn replace_in_project(
        &mut self,
        ctx: &egui::Context,
        files: Vec<(PathBuf, Vec<usize>)>,
    ) {
        let query = self.finder.code.query().to_owned();
        let with = self.finder.code.replacement().to_owned();
        let options = self.finder.code.options();
        let (mut places, mut changed) = (0, 0);
        let mut errors = Vec::new();
        for (path, skipped) in files {
            let replace = |text: &str| {
                let (new, count) =
                    crate::project_search::replace_lines(text, &query, options, &with, &skipped);
                (count > 0).then_some((new, count))
            };
            match self.change_source(ctx, &path, false, replace) {
                Ok(0) => {}
                Ok(count) => {
                    places += count;
                    changed += 1;
                }
                Err(e) => errors.push(e),
            }
        }
        self.git.request_refresh();
        if errors.is_empty() {
            self.info(tr!(
                "{count} replacement(s) in {files} file(s)",
                count = places,
                files = changed
            ));
        } else {
            self.error(errors.join(" "));
        }
    }

    /// Applies a request of the find bar, or of its shortcuts.
    pub(super) fn find_request(&mut self, ctx: &egui::Context, request: find::Request) {
        use find::Request;
        let Some(a) = self.active_text() else {
            return;
        };
        let selection = self.editor_selection(ctx);
        let text = &self.docs[a].text;
        let found = self.find.matches(text);
        match request {
            Request::Close => {
                self.find.close();
                if selection.0 < selection.1 {
                    self.pending_select = Some(selection.0..selection.1);
                }
                self.focus_editor = true;
            }
            Request::GoTo(line, column) => {
                self.find.close();
                let lines = text.split('\n').count();
                self.pending_goto = Some((line.min(lines), column));
                self.focus_editor = true;
            }
            Request::Changed => {
                self.pending_select = find::first_from(&found, selection.0);
            }
            Request::Next | Request::Previous if !self.find.has_query() => {
                self.open_find(ctx, find::Mode::Find);
            }
            Request::Next => self.pending_select = find::next(&found, selection),
            Request::Previous => self.pending_select = find::previous(&found, selection),
            Request::Replace => {
                let current = found
                    .iter()
                    .find(|r| (r.start, r.end) == selection)
                    .cloned();
                let Some(current) = current else {
                    // Nothing selected yet: first show what will be replaced.
                    self.pending_select = find::first_from(&found, selection.0);
                    return;
                };
                let with = self.find.replacement().to_owned();
                let end = current.start + with.chars().count();
                let new = find::replace(text, &[current], &with);
                self.replace_text(ctx, a, new, end);
                let found = self.find.matches(&self.docs[a].text);
                self.pending_select = find::first_from(&found, end);
            }
            Request::ReplaceAll => {
                if found.is_empty() {
                    return;
                }
                let new = find::replace(text, &found, self.find.replacement());
                self.replace_text(ctx, a, new, selection.0);
                self.info(tr!("{count} replacement(s)", count = found.len()));
            }
        }
    }

    /// Comments the selected lines of the active source, or removes the
    /// comment.
    pub(super) fn toggle_comment(&mut self, ctx: &egui::Context) {
        use egui::text::{CCursor, CCursorRange};
        let Some(i) = self.active_text() else {
            return;
        };
        let Some(mark) = self.docs[i].language.line_comment() else {
            return;
        };
        let mut new = self.docs[i].text.clone();
        let selection = self.editor_range(ctx);
        let (start, end) = crate::indent::toggle_comment(&mut new, selection, mark);
        if new == self.docs[i].text {
            return;
        }
        self.replace_text(ctx, i, new, end);
        let id = self.text_id(i);
        if let Some(mut state) = egui::text_edit::TextEditState::load(ctx, id) {
            let range = CCursorRange::two(CCursor::new(start), CCursor::new(end));
            state.cursor.set_char_range(Some(range));
            state.store(ctx, id);
        }
    }

    /// Changes the text of a document in one step of its undo history.
    pub(super) fn replace_text(
        &mut self,
        ctx: &egui::Context,
        i: usize,
        new: String,
        cursor: usize,
    ) {
        use egui::text::{CCursor, CCursorRange};
        let id = self.text_id(i);
        let doc = &mut self.docs[i];
        share_undo(ctx, doc, id);
        let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
        let before = state.cursor.char_range().unwrap_or_default();
        let cursor = cursor.min(new.chars().count());
        let after = CCursorRange::one(CCursor::new(cursor));
        let mut undoer = state.undoer();
        let old = std::mem::replace(&mut doc.text, new);
        find::record_undo(&mut undoer, (before, old), (after, doc.text.clone()));
        state.set_undoer(undoer);
        state.cursor.set_char_range(Some(after));
        state.store(ctx, id);
    }
}
