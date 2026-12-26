//! Areas of the editor view and their tabs (decision 0040), welcome screen.

use super::*;

pub(super) struct TabResponse {
    pub(super) tab: Response,
    pub(super) close: Response,
}

/// Picture before the title of a tab.
#[derive(Clone, Copy)]
pub(super) enum TabIcon {
    None,
    /// Git state of the file (`None`: up to date).
    Git(Option<crate::git::Change>),
    Help,
}

/// Tab dragged from an area.
pub(super) struct TabDrag {
    pub(super) area: AreaId,
    pub(super) doc: DocId,
}

impl IdeApp {
    /// Active tab when it shows a file (text or asset), not the documentation.
    pub(super) fn active_file(&self) -> Option<usize> {
        self.active()
            .filter(|&a| self.docs.get(a).is_some_and(|d| d.help.is_none()))
    }

    /// Active tab when it shows text, not a sprite or font editor.
    pub(super) fn active_text(&self) -> Option<usize> {
        self.active()
            .filter(|&a| self.docs.get(a).is_some_and(Document::is_text))
    }

    /// Document shown in the area that has the focus.
    pub(super) fn active(&self) -> Option<usize> {
        self.index_of(self.areas.focused().active()?)
    }

    pub(super) fn index_of(&self, doc: DocId) -> Option<usize> {
        self.docs.iter().position(|d| d.id == doc)
    }

    /// New document, in a tab of the area that has the focus.
    pub(super) fn add_document(&mut self, mut doc: Document) -> usize {
        let area = self.areas.focused().id;
        doc.set_area(area);
        self.areas.show(area, doc.id);
        self.docs.push(doc);
        self.docs.len() - 1
    }

    /// Shows an open document, in the area where it already is.
    pub(super) fn reveal(&mut self, i: usize) {
        let doc = self.docs[i].id;
        if let Some(area) = self.areas.holder(doc) {
            self.areas.show(area, doc);
        }
    }

    /// Closes a tab, and the document with its last one.
    pub(super) fn close_tab(&mut self, area: AreaId, doc: DocId) {
        let Some(i) = self.index_of(doc) else {
            return;
        };
        self.areas.close(area, doc);
        if self.areas.count(doc) == 0 {
            self.docs.remove(i);
        } else {
            self.docs[i].drop_view(area);
        }
    }

    /// Closes a document in every area.
    pub(super) fn close_document(&mut self, i: usize) {
        let doc = self.docs.remove(i);
        self.areas.close_everywhere(doc.id);
    }

    /// Cuts an area in two and shows the document in the new half: its tab
    /// goes there, unless it is the only one, then shown in both.
    pub(super) fn split_tab(&mut self, ctx: &egui::Context, area: AreaId, doc: DocId, axis: Axis) {
        // A second asset editor reads the file.
        self.save_assets();
        let (Some(i), Some(from)) = (self.index_of(doc), self.areas.get(area)) else {
            return;
        };
        let alone = from.tabs().len() == 1;
        // Two documentation tabs: each its page.
        let copy = self.docs[i]
            .help
            .as_ref()
            .filter(|_| alone)
            .map(|help| Document::from_help(help.duplicate()));
        let copy_id = copy.as_ref().map(|d| d.id);
        let Some(new) = self.areas.split(area, doc, axis, copy_id) else {
            return;
        };
        if let Some(mut copy) = copy {
            copy.set_area(new);
            self.docs.push(copy);
        } else {
            copy_cursor(ctx, &self.docs[i], area, new);
            if !alone {
                self.docs[i].move_view(area, new);
            }
        }
        self.focus_editor = true;
    }

    pub(super) fn move_tab(
        &mut self,
        ctx: &egui::Context,
        from: AreaId,
        doc: DocId,
        to: AreaId,
        at: Option<usize>,
    ) {
        let Some(i) = self.index_of(doc) else {
            return;
        };
        // An editor given up for the one of the other area.
        self.save_assets();
        if from != to {
            if !self.areas.has(to, doc) {
                copy_cursor(ctx, &self.docs[i], from, to);
            }
            self.docs[i].move_view(from, to);
        }
        self.areas.move_tab(from, doc, to, at);
        self.focus_editor = true;
    }

    /// Text widget of a document: in the area that has the focus, otherwise
    /// in the last one drawn.
    pub(super) fn text_id(&self, i: usize) -> egui::Id {
        let doc = &self.docs[i];
        let focused = self.areas.focused().id;
        let area = if self.areas.has(focused, doc.id) {
            focused
        } else {
            doc.area()
        };
        editor_id(area, &doc.path)
    }

    /// The areas of the editor view, and the lines that resize them.
    pub(super) fn areas_view(&mut self, ui: &mut Ui) {
        let (rects, dividers) = self.areas.rects(ui.max_rect());
        // Before drawing: the area pressed has the keyboard and the commands.
        let pressed = ui
            .input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()))
            .flatten()
            .filter(|&p| ui.ctx().layer_id_at(p) == Some(ui.layer_id()));
        if let Some(p) = pressed
            && let Some(&(area, _)) = rects.iter().find(|(_, r)| r.contains(p))
            && area != self.areas.focused().id
        {
            self.areas.focus(area);
            self.selected_result = None;
        }
        for doc in &mut self.docs {
            let id = doc.id;
            doc.hide_assets(|area| self.areas.shows(area, id));
        }
        for (area, rect) in rects {
            let margin = egui::Frame::central_panel(ui.style()).inner_margin;
            let mut content = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("area", area))
                    .max_rect(rect - margin)
                    .layout(Layout::top_down(Align::Min)),
            );
            content.set_clip_rect(rect.intersect(ui.clip_rect()));
            self.area(&mut content, area, rect);
        }
        for d in dividers {
            let sense = Sense::drag();
            let r = ui.interact(d.rect, ui.scope_id().with(("divider", d.cut)), sense);
            let active = r.hovered() || r.dragged();
            if active {
                ui.set_cursor_icon(match d.axis {
                    Axis::Horizontal => egui::CursorIcon::ResizeHorizontal,
                    Axis::Vertical => egui::CursorIcon::ResizeVertical,
                });
            }
            if r.dragged()
                && let Some(p) = r.interact_pointer_pos()
            {
                self.areas.drag(&d, d.axis.at(p) - GAP / 2.0);
                ui.ctx().request_repaint();
            }
            let v = &ui.visuals().widgets;
            let stroke = if r.dragged() {
                v.active.fg_stroke
            } else if active {
                v.hovered.fg_stroke
            } else {
                v.noninteractive.bg_stroke
            };
            let c = d.rect.center();
            match d.axis {
                Axis::Horizontal => ui.painter().vline(c.x, d.rect.y_range(), stroke),
                Axis::Vertical => ui.painter().hline(d.rect.x_range(), c.y, stroke),
            };
        }
        // The commands work on the view of the area that has the focus.
        let focused = self.areas.focused().id;
        if let Some(i) = self.active()
            && let Err(e) = self.docs[i].use_view(focused)
        {
            self.error(e);
        }
        if let Some(dragged) = egui::DragAndDrop::payload::<TabDrag>(ui.ctx())
            && let Some(i) = self.index_of(dragged.doc)
        {
            drag_ghost(ui.ctx(), tab_title(&self.docs[i], &self.help));
        }
    }

    /// An area: its tabs, then the document shown. A tab dropped on it goes
    /// there.
    pub(super) fn area(&mut self, ui: &mut Ui, area: AreaId, rect: Rect) {
        let Some(shown) = self.areas.get(area) else {
            return;
        };
        let (has_tabs, active) = (!shown.tabs().is_empty(), shown.active());
        if has_tabs {
            self.tabs_bar(ui, area, rect);
            ui.separator();
        }
        let body = rect.with_min_y(ui.cursor().top());
        // Without a project, only documentation tabs can be open.
        if self.project.is_none() && active.is_none() && area == self.areas.focused().id {
            self.welcome(ui);
        } else {
            self.editor(ui, area);
        }
        let ctx = ui.ctx().clone();
        let Some(dragged) = egui::DragAndDrop::payload::<TabDrag>(&ctx) else {
            return;
        };
        if dragged.area == area || !pointer_over(ui, body) {
            return;
        }
        let accent = ui.visuals().selection.bg_fill;
        ui.painter().rect(
            body.shrink(2.0),
            3.0,
            accent.gamma_multiply(0.15),
            Stroke::new(1.5, accent),
            egui::StrokeKind::Inside,
        );
        if ctx.input(|i| i.pointer.any_released()) {
            self.actions.push(Action::MoveTab {
                from: dragged.area,
                doc: dragged.doc,
                to: area,
                at: None,
            });
        }
    }

    pub(super) fn tabs_bar(&mut self, ui: &mut Ui, area: AreaId, rect: Rect) {
        let Some(shown) = self.areas.get(area) else {
            return;
        };
        let (tabs, active) = (shown.tabs().to_vec(), shown.active());
        let focused = self.areas.focused().id == area;
        let mut places: Vec<Rect> = Vec::new();
        egui::ScrollArea::horizontal()
            .id_salt("tabs")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for id in tabs {
                        let Some(i) = self.index_of(id) else {
                            continue;
                        };
                        let doc = &self.docs[i];
                        let selected = active == Some(id);
                        let label = tab_title(doc, &self.help);
                        let (icon, hint) = if let Some(help) = &doc.help {
                            (TabIcon::Help, help.manual_title(&self.help).to_owned())
                        } else {
                            let path = doc.path.display();
                            match self.git.file_change(&doc.path) {
                                _ if !self.git.has_repo() => (TabIcon::None, path.to_string()),
                                Some(c) => (
                                    TabIcon::Git(Some(c)),
                                    format!("{path}\n{}", tr!("Git: {state}", state = c.label())),
                                ),
                                None => (
                                    TabIcon::Git(None),
                                    format!("{path}\n{}", tr!("Git: up to date")),
                                ),
                            }
                        };
                        let r = tab_widget(ui, id, selected, focused, &label, doc.is_dirty(), icon);
                        places.push(r.tab.rect);
                        r.tab.dnd_set_drag_payload(TabDrag { area, doc: id });
                        let tab = r.tab.on_hover_text(hint);
                        if r.close.on_hover_text(tr!("Close")).clicked() || tab.middle_clicked() {
                            self.actions.push(Action::CloseTab(area, id));
                        } else if tab.clicked() {
                            self.actions.push(Action::Activate(area, id));
                        }
                        theme::context_menu(&tab, |ui| {
                            if doc.help.is_none() && ui.button(tr!("Save")).clicked() {
                                self.actions.push(Action::Save(i));
                            }
                            if ui.button(tr!("Close")).clicked() {
                                self.actions.push(Action::CloseTab(area, id));
                            }
                            ui.separator();
                            for (label, axis) in [
                                (tr!("Split right"), Axis::Horizontal),
                                (tr!("Split down"), Axis::Vertical),
                            ] {
                                if ui.button(label).clicked() {
                                    self.actions.push(Action::SplitTab(area, id, axis));
                                }
                            }
                        });
                    }
                });
            });
        // A tab dropped on the bar goes between two others.
        let bar = rect.with_max_y(ui.cursor().top());
        let ctx = ui.ctx().clone();
        let Some(dragged) = egui::DragAndDrop::payload::<TabDrag>(&ctx) else {
            return;
        };
        let Some(p) = ctx.pointer_interact_pos().filter(|_| pointer_over(ui, bar)) else {
            return;
        };
        let at = places.iter().filter(|r| r.center().x < p.x).count();
        let x = match places.get(at) {
            Some(next) => next.left() - 1.0,
            None => places.last().map_or(bar.left(), |r| r.right() + 1.0),
        };
        if let Some(tab) = places.first() {
            let accent = ui.visuals().selection.bg_fill;
            ui.painter()
                .vline(x, tab.y_range(), Stroke::new(2.0, accent));
        }
        if ctx.input(|i| i.pointer.any_released()) {
            self.actions.push(Action::MoveTab {
                from: dragged.area,
                doc: dragged.doc,
                to: area,
                at: Some(at),
            });
        }
    }

    /// Documentation shown in tab `i`.
    pub(super) fn help_tab(&mut self, ui: &mut Ui, i: usize, area: AreaId) {
        let focused = self.leave_text(ui, area);
        let theme = self.shown_themes().1.clone();
        let keyboard = focused && !self.is_blocked() && !self.emu.keyboard_captured();
        let Some(help) = &mut self.docs[i].help else {
            return;
        };
        match help.ui(ui, &mut self.help, &theme, keyboard) {
            Some(HelpEvent::OpenSettings) => self.settings.open_docs(self.emu.config_path()),
            Some(HelpEvent::OpenTab(tab)) => self.open_help_behind(area, *tab),
            None => {}
        }
    }

    /// Something else than text is shown in an area: no cursor nor help popup
    /// there. Returns whether the area has the focus.
    pub(super) fn leave_text(&mut self, ui: &Ui, area: AreaId) -> bool {
        self.hover.take_if(|h| h.area == area);
        let focused = self.areas.focused().id == area;
        if focused {
            self.cursor = None;
            if std::mem::take(&mut self.focus_editor) {
                // The text of the previous tab no longer has the keyboard.
                ui.memory_mut(|m| m.stop_text_input());
            }
        }
        focused
    }

    pub(super) fn welcome(&mut self, ui: &mut Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.25);
            ui.heading(RichText::new(APP_NAME).size(32.0));
            ui.label(tr!(
                "Development environment for the Commodore 64, 128, 16 and Plus/4"
            ));
            ui.add_space(24.0);
            if ui
                .add_sized([220.0, 32.0], egui::Button::new(tr!("New project…")))
                .clicked()
            {
                self.actions.push(Action::NewProjectDialog);
            }
            ui.add_space(8.0);
            if ui
                .add_sized([220.0, 32.0], egui::Button::new(tr!("Open project…")))
                .clicked()
            {
                self.actions.push(Action::OpenProjectDialog);
            }
            if !self.recent.is_empty() {
                ui.add_space(32.0);
                ui.label(RichText::new(tr!("Recent projects")).strong());
                ui.add_space(6.0);
                self.recent_list(ui);
            }
        });
    }

    /// Recent projects of the welcome screen (decision 0006): icon, name and
    /// folder; a click opens the project.
    pub(super) fn recent_list(&mut self, ui: &mut Ui) {
        const WIDTH: f32 = 480.0;
        let home = home_dir();
        let weak = ui.visuals().weak_text_color();
        for path in &self.recent {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            let shown = match home.as_ref().and_then(|h| path.strip_prefix(h).ok()) {
                Some(rest) => format!("~/{}", rest.display()),
                None => path.display().to_string(),
            };
            let exists = path.is_dir();
            let button = egui::Button::new((
                crate::icons::symbol(ui, crate::icons::Symbol::Folder),
                RichText::new(name).strong(),
                egui::Atom::grow(),
                RichText::new(shown).color(weak),
            ))
            .frame_when_inactive(false)
            .truncate()
            .min_size(egui::vec2(WIDTH, 28.0));
            let r = ui
                .add_enabled(exists, button)
                .on_hover_text(path.display().to_string())
                .on_disabled_hover_text(tr!("Not found: {path}", path = path.display()));
            if r.clicked() {
                self.actions.push(Action::OpenRecent(path.clone()));
            }
        }
    }
}

/// Title of a tab: file name, or page of the documentation.
pub(super) fn tab_title(doc: &Document, docs: &crate::help_ui::Docs) -> String {
    match &doc.help {
        Some(help) => help.title(docs),
        None => doc.file_name(),
    }
}

/// A tab in one piece: Git icon, name and close cross on the same
/// background. `focused`: its area has the focus, the selected tab is in the
/// accent colour.
pub(super) fn tab_widget(
    ui: &mut Ui,
    doc: DocId,
    selected: bool,
    focused: bool,
    label: &str,
    dirty: bool,
    icon: TabIcon,
) -> TabResponse {
    const PAD: f32 = 6.0;
    const GAP: f32 = 5.0;
    const DOT: f32 = 8.0;
    const CLOSE: f32 = 14.0;
    let font = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let height = ui.spacing().interact_size.y.max(galley.size().y + 4.0);
    let icon_size = match icon {
        TabIcon::None => 0.0,
        TabIcon::Git(_) => 9.0,
        TabIcon::Help => 12.0,
    };
    let icon_w = if icon_size > 0.0 {
        icon_size + GAP
    } else {
        0.0
    };
    let dot_w = if dirty { DOT + GAP } else { 0.0 };
    let width = PAD + icon_w + dot_w + galley.size().x + GAP + CLOSE + PAD * 0.5;
    let id = ui.scope_id().with(("tab", doc));
    let (_, rect) = ui.allocate_space(Vec2::new(width, height));
    // Its own identifier: a dragged tab stays the same when others move.
    let tab = ui.interact(rect, id, Sense::click_and_drag());
    let close_rect = Rect::from_center_size(
        egui::pos2(rect.right() - PAD * 0.5 - CLOSE * 0.5, rect.center().y),
        Vec2::splat(CLOSE),
    );
    // Registered after the tab: the cross has priority under the mouse.
    let close = ui.interact(close_rect, id.with("close"), Sense::click());

    if ui.is_rect_visible(rect) {
        let v = ui.visuals();
        let hovered = tab.hovered() || close.hovered();
        let (fill, text) = if selected && focused {
            (v.selection.bg_fill, v.selection.stroke.color)
        } else if selected {
            (
                v.widgets.active.weak_bg_fill,
                v.widgets.active.fg_stroke.color,
            )
        } else if hovered {
            (
                v.widgets.hovered.weak_bg_fill,
                v.widgets.hovered.fg_stroke.color,
            )
        } else {
            (Color32::TRANSPARENT, v.widgets.inactive.fg_stroke.color)
        };
        let painter = ui.painter();
        let radius = v.widgets.inactive.corner_radius;
        painter.rect_filled(rect, radius, fill);
        let mut x = rect.left() + PAD;
        let r = Rect::from_center_size(
            egui::pos2(x + icon_size * 0.5, rect.center().y),
            Vec2::splat(icon_size),
        );
        match icon {
            TabIcon::None => {}
            TabIcon::Git(change) => {
                // On the selection background, the "up to date" tick takes the text colour.
                let clean = if selected {
                    text.gamma_multiply(0.7)
                } else {
                    v.weak_text_color()
                };
                let on_accent = (selected && focused).then_some(text);
                crate::icons::git_state(painter, r, change, clean, on_accent);
            }
            TabIcon::Help => {
                crate::icons::paint_symbol(painter, r, crate::icons::Symbol::Help, text);
            }
        }
        x += icon_w;
        if dirty {
            let r = Rect::from_center_size(
                egui::pos2(x + DOT * 0.5, rect.center().y),
                Vec2::splat(DOT),
            );
            crate::icons::paint_symbol(painter, r, crate::icons::Symbol::Dot, text);
            x += DOT + GAP;
        }
        painter.galley(
            egui::pos2(x, rect.center().y - galley.size().y * 0.5),
            galley,
            text,
        );
        if close.hovered() {
            let bg = if selected {
                text.gamma_multiply(0.25)
            } else {
                v.widgets.active.weak_bg_fill
            };
            painter.rect_filled(close_rect, 3.0, bg);
        }
        let c = close_rect.shrink(4.0);
        let stroke = Stroke::new(1.4, text);
        painter.line_segment([c.left_top(), c.right_bottom()], stroke);
        painter.line_segment([c.right_top(), c.left_bottom()], stroke);
    }
    TabResponse { tab, close }
}
