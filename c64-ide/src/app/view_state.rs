//! View of a project kept from one session to the next (decision 0040) and its folded blocks.

use super::*;

impl IdeApp {
    /// Opens the view the project was left with. Returns false if there is
    /// none, or if all its files are gone.
    pub(super) fn restore_session(&mut self, ctx: &egui::Context) -> bool {
        self.session = None;
        let Some(root) = self.project.as_ref().map(|p| p.root.clone()) else {
            return false;
        };
        let saved = match Session::load(&root) {
            Ok(Some(saved)) => saved,
            Ok(None) => return false,
            Err(e) => {
                self.error(tr!("Cannot restore the open tabs: {error}", error = e));
                return false;
            }
        };
        // The documentation tabs are part of the view.
        self.docs.clear();
        let mut areas = std::mem::take(&mut self.areas);
        let mut focused = None;
        let any = areas.restore(&saved.view, |area, tabs| {
            if tabs.focused {
                focused = Some(area);
            }
            self.restore_area(ctx, &root, area, tabs)
        });
        if let Some(area) = focused {
            areas.focus(area);
        }
        self.areas = areas;
        self.focus_editor = true;
        // An asset without exports gets them when opened.
        self.refresh_tree();
        let restored = any || saved.is_empty();
        self.session = Some(saved);
        restored
    }

    /// Documents of the tabs of a saved area, and the visible one. Files that
    /// are gone are left out.
    pub(super) fn restore_area(
        &mut self,
        ctx: &egui::Context,
        root: &Path,
        area: AreaId,
        saved: &SavedArea,
    ) -> (Vec<DocId>, Option<DocId>) {
        let (mut tabs, mut shown) = (Vec::new(), None);
        for tab in &saved.tabs {
            let i = if let Some(page) = &tab.page {
                let scroll = tab.scroll.map_or(0.0, |s| s.1);
                let help = HelpTab::restored(page.clone(), tab.contents, scroll);
                let mut doc = Document::from_help(help);
                doc.set_area(area);
                self.docs.push(doc);
                self.docs.len() - 1
            } else {
                let Some(path) = &tab.path else { continue };
                let path = session::full_path(root, path);
                if !path.is_file() {
                    continue;
                }
                let i = match self.docs.iter().position(|d| d.path == path) {
                    Some(i) => i,
                    None => match self.load_document(&path) {
                        Ok(mut doc) => {
                            doc.set_area(area);
                            self.docs.push(doc);
                            self.docs.len() - 1
                        }
                        Err(e) => {
                            self.error(e);
                            continue;
                        }
                    },
                };
                self.restore_place(ctx, i, area, tab);
                i
            };
            let id = self.docs[i].id;
            tabs.push(id);
            if tab.shown {
                shown = Some(id);
            }
        }
        let shown = shown.or(tabs.first().copied());
        (tabs, shown)
    }

    /// Cursor and scroll position of a text in an area.
    pub(super) fn restore_place(
        &mut self,
        ctx: &egui::Context,
        i: usize,
        area: AreaId,
        tab: &SavedTab,
    ) {
        let doc = &mut self.docs[i];
        // An asset has its view in each area when it is drawn.
        if !doc.is_text() {
            return;
        }
        if let Err(e) = doc.use_view(area) {
            self.error(e);
            return;
        }
        let (x, y) = tab.scroll.unwrap_or_default();
        doc.scroll = Vec2::new(x, y) * self.font_size;
        doc.restore_scroll = true;
        let (line, column) = tab.cursor.unwrap_or((1, 1));
        let at = egui::text::CCursor::new(doc.char_index(line, column));
        let mut state = egui::text_edit::TextEditState::default();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(at)));
        state.store(ctx, editor_id(area, &doc.path));
    }

    /// The view as it is now.
    pub(super) fn current_session(&self, ctx: &egui::Context, root: &Path) -> Session {
        let focused = self.areas.focused().id;
        let view = self.areas.shape(|area| SavedArea {
            focused: area.id == focused,
            tabs: area
                .tabs()
                .iter()
                .filter_map(|&id| self.index_of(id))
                .map(|i| self.saved_tab(ctx, root, area.id, i, area.active()))
                .collect(),
        });
        Session { view }
    }

    pub(super) fn saved_tab(
        &self,
        ctx: &egui::Context,
        root: &Path,
        area: AreaId,
        i: usize,
        active: Option<DocId>,
    ) -> SavedTab {
        let doc = &self.docs[i];
        let mut tab = SavedTab {
            shown: active == Some(doc.id),
            ..Default::default()
        };
        if let Some(help) = &doc.help {
            let (page, contents, scroll) = help.place();
            tab.page = Some(page.clone());
            tab.contents = contents;
            tab.scroll = Some((0.0, scroll));
            return tab;
        }
        tab.path = Some(session::saved_path(root, &doc.path));
        if doc.is_text() {
            tab.cursor = egui::text_edit::TextEditState::load(ctx, editor_id(area, &doc.path))
                .and_then(|state| state.cursor.char_range())
                .map(|r| doc.line_col(r.primary.index.0));
            let scroll = doc.scroll_in(area) / self.font_size;
            tab.scroll = Some((scroll.x, scroll.y));
        }
        tab
    }

    /// Writes the view with the project if it changed.
    pub(super) fn save_session(&mut self, ctx: &egui::Context) {
        let Some(root) = self.project.as_ref().map(|p| p.root.clone()) else {
            return;
        };
        let session = self.current_session(ctx, &root);
        // A folder just looked at is left alone.
        if self.session.as_ref() == Some(&session) || self.session.is_none() && session.is_empty() {
            return;
        }
        let saved = session.save(&root);
        // Also after a failure: tried again at the next change only.
        self.session = Some(session);
        if let Err(e) = saved {
            self.error(tr!("Cannot save the open tabs: {error}", error = e));
        }
    }

    /// Every second, so that the view is not lost if the IDE is killed.
    pub(super) fn watch_session(&mut self, ctx: &egui::Context, now: f64) {
        if now - self.last_session_check >= 1.0 {
            self.last_session_check = now;
            self.save_session(ctx);
        }
    }

    /// Saves the folded blocks with the project if they changed.
    pub(super) fn sync_folds(&mut self) {
        for doc in &mut self.docs {
            if let Some(folds) = doc.take_folds() {
                self.folds.set(&doc.path, folds);
            }
        }
        if let Err(e) = self.folds.save() {
            self.error(tr!("Cannot save the folded blocks: {error}", error = e));
        }
    }
}
