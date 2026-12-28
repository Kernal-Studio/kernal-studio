//! Text editor: text, gutter and popups.

use super::gutter::Gutter;
use super::*;
use crate::build_marks::Mark;
use std::ops::Range;

/// Delay before the help popup shows (seconds).
pub(super) const HOVER_DELAY: f64 = 0.45;

/// Help popup when hovering a word of the editor.
pub(super) struct HoverHelp {
    pub(super) area: AreaId,
    pub(super) path: PathBuf,
    /// Errors and warnings there.
    pub(super) marks: Vec<Mark>,
    pub(super) found: Option<crate::help_topic::Found>,
    /// Rectangle of the word on screen.
    pub(super) rect: egui::Rect,
    /// Start of the hover.
    pub(super) since: f64,
    /// Rectangle of the popup on the previous frame.
    pub(super) popup: Option<egui::Rect>,
}

/// Changed block of the gutter opened by a click: branch version, and
/// revert to that version.
pub(super) struct HunkPopup {
    pub(super) path: PathBuf,
    pub(super) hunk: Hunk,
    pub(super) pos: egui::Pos2,
    /// Frame where it was opened (the click that opens it must not close it).
    pub(super) frame: u64,
}

impl IdeApp {
    /// Document shown in an area.
    pub(super) fn editor(&mut self, ui: &mut Ui, area: AreaId) {
        let focused = self.areas.focused().id == area;
        let shown = self.areas.get(area).and_then(|a| a.active());
        let Some(i) = shown.and_then(|doc| self.index_of(doc)) else {
            ui.centered_and_justified(|ui| {
                ui.label(
                    RichText::new(tr!("Select a file in the project tree."))
                        .color(ui.visuals().weak_text_color()),
                );
            });
            self.hover.take_if(|h| h.area == area);
            if focused {
                self.cursor = None;
            }
            return;
        };
        if self.docs[i].help.is_some() {
            self.help_tab(ui, i, area);
            return;
        }
        if let Err(e) = self.docs[i].use_view(area) {
            ui.colored_label(ui.visuals().error_fg_color, e);
            return;
        }
        if self.docs[i].asset.is_some() {
            self.leave_text(ui, area);
        }
        if let Some(change) = self.docs[i].disk_change {
            let doc = &self.docs[i];
            let can_save = doc.can_save();
            disk_bar(ui, change, i, (area, doc.id), can_save, &mut self.actions);
        }
        if self.docs[i].asset.is_some() {
            self.asset_tab(ui, i, focused);
        } else {
            self.text_tab(ui, i, area, focused);
        }
    }

    /// Editor of a drawing or a piece of music.
    fn asset_tab(&mut self, ui: &mut Ui, i: usize, focused: bool) {
        let video = self.project_video();
        let blocked = self.is_blocked();
        let Some(asset) = &mut self.docs[i].asset else {
            return;
        };
        let context = asset_ui::AssetContext {
            chargen: self.chargen.as_deref(),
            keyboard: focused && !blocked && !self.emu.keyboard_captured(),
            sound: self.emu.music_sink(),
            sound_error: self.emu.audio_error.as_deref(),
            sid_model: self.emu.sid_model(),
            video,
        };
        let message = asset.ui(ui, &context);
        let open = asset.open.take();
        if let Some(msg) = message {
            let wrote = !msg.1;
            self.status = Some(msg);
            if wrote {
                self.refresh_tree();
            } else {
                // Refused because the file changed: the bar asks.
                self.check_asset(i);
            }
        }
        if let Some(path) = open {
            self.refresh_tree();
            self.actions.push(Action::OpenFile(path));
        }
    }

    /// Text editor, with its find bar and its gutter.
    fn text_tab(&mut self, ui: &mut Ui, i: usize, area: AreaId, focused: bool) {
        // Before the text is shown: a replacement changes it.
        let (found, current) = if focused && self.find.is_open() {
            self.find_bar(ui, i)
        } else {
            Default::default()
        };
        let completed = focused && self.completion_keys(ui.ctx(), i);
        let font = FontId::new(self.font_size, crate::fonts::editor_family());
        let theme = self.shown_themes().1.clone();
        // Breakpoints and line being executed (machine paused).
        let bp_lines = self.bps.lines_of(&self.docs[i].path);
        let exec_line = if self.emu.is_running() {
            None
        } else {
            self.bps
                .execution_line(self.emu.snapshot())
                .filter(|(f, _)| self.bps.same_file(f, &self.docs[i].path))
                .map(|(_, l)| l)
        };
        // Blocks changed since the last commit of the branch.
        let hunks = self.docs[i].hunks();
        let marks = self.docs[i].marks();
        let (goto, centered) = if focused {
            self.take_jump(i)
        } else {
            (None, false)
        };
        let doc = &mut self.docs[i];
        let mut scroll_to_cursor = doc.folding.take_scroll() | completed;
        let editor_id = editor_id(area, &doc.path);
        if focused {
            share_undo(ui.ctx(), doc, editor_id);
        }
        // Shared by the layouter (called again on each edit) and the gutter.
        let folding = RefCell::new(&mut doc.folding);
        let language = doc.language;
        let cache = &mut doc.highlight_cache;

        let mut layouter = |ui: &Ui, buf: &dyn TextBuffer, _wrap_width: f32| {
            let text = buf.as_str();
            let mut hasher = DefaultHasher::new();
            (text, &theme, font.size.to_bits()).hash(&mut hasher);
            let hash = hasher.finish();
            let job = match cache {
                Some((h, job)) if *h == hash => job.clone(),
                _ => {
                    let job = Arc::new(highlight::layout_job(text, language, font.clone(), |k| {
                        theme.token(k)
                    }));
                    *cache = Some((hash, job.clone()));
                    job
                }
            };
            let mut job = (*job).clone();
            job.wrap.max_width = f32::INFINITY;
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            let mut folding = folding.borrow_mut();
            folding.sync(text);
            folding.apply(galley)
        };

        // The keys handled here never reach the TextEdit, which would
        // otherwise keep the cursor in view itself (Enter on the last line).
        scroll_to_cursor |= indent_keys(ui, editor_id, &mut doc.text);
        let typed = focused && super::complete::typed_word(ui.ctx());

        let line_count = doc.text.split('\n').count().max(1);
        let mut gutter = Gutter::new(ui, &theme, &font, bp_lines, exec_line, &hunks, line_count);
        gutter.marks = &marks;
        // Editor background, up to the edges of the area.
        let clip = ui.clip_rect();
        let background = egui::Rect::from_min_max(
            egui::pos2(clip.left(), ui.cursor().top()),
            clip.right_bottom(),
        );
        ui.painter()
            .rect_filled(background, 0.0, theme.editor(EditorColor::Background));
        ui.visuals_mut().selection.bg_fill = theme.editor(EditorColor::Selection);
        // egui draws the selected text in this colour.
        ui.visuals_mut().selection.stroke.color = theme.editor(EditorColor::Text);
        ui.visuals_mut().text_cursor.stroke.color = theme.editor(EditorColor::Cursor);
        // No fade-out gradient at the edges of the text.
        ui.spacing_mut().scroll.fade.strength = 0.0;

        let mut scroll_area = egui::ScrollArea::both()
            .id_salt(("editor", &doc.path))
            .auto_shrink(false);
        if std::mem::take(&mut doc.restore_scroll) && goto.is_none() {
            scroll_area = scroll_area.scroll_offset(doc.scroll);
        }
        let output = scroll_area.show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let (_, gutter_rect) = ui.allocate_space(Vec2::new(gutter.width(), 0.0));
                let output = egui::TextEdit::multiline(&mut doc.text)
                    .id(editor_id)
                    .font(font.clone())
                    .code_editor()
                    .lock_focus(true)
                    .desired_width(f32::INFINITY)
                    .desired_rows(40)
                    .frame(egui::Frame::NONE)
                    .layouter(&mut layouter)
                    .show(ui);
                let cursor_rect = |cursor| {
                    output
                        .galley
                        .pos_from_cursor(cursor)
                        .translate(output.galley_pos.to_vec2())
                };
                if let Some(range) = goto {
                    let rect = cursor_rect(range.secondary).union(cursor_rect(range.primary));
                    // A search result already in view does not move the text.
                    if centered || !ui.clip_rect().contains_rect(rect) {
                        ui.scroll_to_rect(rect.expand(40.0), Some(Align::Center));
                    }
                } else if scroll_to_cursor && let Some(range) = output.state.cursor.char_range() {
                    ui.scroll_to_rect(cursor_rect(range.primary).expand(2.0), None);
                }

                let folding = folding.borrow();
                paint_results(ui.painter(), &output, &found, current.as_ref(), &folding);
                paint_marks(ui.painter(), &output, &marks, &folding);
                let click = gutter.show(ui, gutter_rect, editor_id, &output, &folding);
                (output, click)
            })
            .inner
        });
        let scroll = output.state.clamped_offset();
        let (mut output, click) = output.inner;
        self.docs[i].scroll = scroll;
        // Cursor kept out of the folded lines. The state is read again: a
        // click moves it after `cursor_range` is computed.
        let folding = &mut self.docs[i].folding;
        if let Some(range) = output.state.cursor.char_range() {
            let had_folds = folding.has_folds();
            if let Some(range) = folding.settle(range, &output.galley) {
                output.state.cursor.set_char_range(Some(range));
                output.state.clone().store(ui.ctx(), editor_id);
                output.cursor_range = output.cursor_range.and(Some(range));
                ui.ctx().request_repaint();
            } else if had_folds != folding.has_folds() {
                ui.ctx().request_repaint();
            }
        }
        if let Some(line) = click.fold {
            folding.toggle(line);
            ui.ctx().request_repaint();
        }
        self.track_hover(ui, i, area, &output);
        self.editor_links(ui, i, &output);
        if let Some((hunk, pos)) = click.hunk {
            self.hunk_popup = Some(HunkPopup {
                path: self.docs[i].path.clone(),
                hunk,
                pos,
                frame: ui.ctx().cumulative_frame_nr(),
            });
        }
        if let Some(line) = click.line {
            let path = self.docs[i].path.clone();
            self.bps.toggle_line(&path, line);
        }

        if let Some(range) = goto {
            let mut state = output.state.clone();
            state.cursor.set_char_range(Some(range));
            state.store(ui.ctx(), output.response.response.id);
        }
        if focused {
            // Gives focus to the editor when the tab changes.
            if std::mem::take(&mut self.focus_editor) {
                output.response.response.request_focus();
            }
            self.cursor = output
                .cursor_range
                .map(|r| self.docs[i].line_col(r.primary.index.0));
            self.show_completion(ui, i, &output, typed);
        }
        self.editor_menu(ui, i, &output);
    }

    /// Shows the find bar and applies what it asks. Returns the results in the text and the
    /// selection.
    fn find_bar(
        &mut self,
        ui: &mut Ui,
        i: usize,
    ) -> (Arc<Vec<Range<usize>>>, Option<Range<usize>>) {
        let (start, end) = self.editor_selection(ui.ctx());
        let results = |app: &mut Self| {
            if app.find.is_searching() {
                app.find.matches(&app.docs[i].text)
            } else {
                Arc::default()
            }
        };
        let found = results(self);
        let position = found.iter().position(|r| *r == (start..end));
        if let Some(request) = self.find.show(ui, position, found.len()) {
            let ctx = ui.ctx().clone();
            self.find_request(&ctx, request);
            ctx.request_repaint();
        }
        (results(self), Some(start..end))
    }

    /// Requested jump (clicked build error, execution, search result), and whether it goes
    /// to the middle of the view. Its line must be visible, and the scrolling is asked
    /// inside the `ScrollArea`, which would ignore it afterwards.
    fn take_jump(&mut self, i: usize) -> (Option<egui::text::CCursorRange>, bool) {
        let doc = &mut self.docs[i];
        let goto = self.pending_goto.take().map(|(line, col)| {
            doc.folding.sync(&doc.text);
            doc.folding.reveal(line.saturating_sub(1));
            let at = doc.char_index(line, col);
            at..at
        });
        let select = self.pending_select.take();
        if let Some(range) = &select {
            self.selected_result = Some(range.clone());
            doc.folding.sync(&doc.text);
            let line = doc.line_col(range.start).0;
            doc.folding.reveal(line - 1);
        }
        let centered = goto.is_some();
        let range = goto.or(select).map(|r| {
            egui::text::CCursorRange::two(
                egui::text::CCursor::new(r.start),
                egui::text::CCursor::new(r.end),
            )
        });
        (range, centered)
    }

    /// Right-click in the editor: the cursor moves there, and a menu offers
    /// the commands that work at the cursor (decision 0029).
    pub(super) fn editor_menu(
        &mut self,
        ui: &Ui,
        i: usize,
        output: &egui::text_edit::TextEditOutput,
    ) {
        let response = &output.response.response;
        if response.secondary_clicked()
            && let Some(p) = response.interact_pointer_pos()
        {
            let at = output.galley.cursor_from_pos(p - output.galley_pos);
            let mut state = output.state.clone();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(at)));
            state.store(ui.ctx(), response.id);
            self.cursor = Some(self.docs[i].line_col(at.index.0));
        }
        let mut chosen = None;
        theme::context_menu(response, |ui| {
            let ctx = ui.ctx().clone();
            let items = [
                (tr!("Go to definition"), &SC_GO_TO_DEFINITION, 0),
                (tr!("Run to cursor"), &SC_EMU_RUN_TO_CURSOR, 1),
                (tr!("Set next statement"), &SC_EMU_SET_NEXT, 2),
            ];
            for (label, shortcut, n) in items {
                let button = egui::Button::new(label).shortcut_text(theme::shortcut(
                    ui,
                    crate::menu::shortcut_text(&ctx, shortcut),
                ));
                if ui.add(button).clicked() {
                    chosen = Some(n);
                }
            }
        });
        if chosen.is_none() {
            return;
        }
        // The click on the menu took the focus from the editor, which then
        // gives no cursor: its state still has it.
        if let Some(r) = egui::text_edit::TextEditState::load(ui.ctx(), response.id)
            .and_then(|state| state.cursor.char_range())
        {
            self.cursor = Some(self.docs[i].line_col(r.primary.index.0));
        }
        self.focus_editor = true;
        match chosen {
            Some(0) => self.definition_at_cursor(),
            Some(1) => self.run_to_cursor(),
            Some(2) => self.set_next_statement(),
            _ => {}
        }
    }

    /// Follows the hovered word in the editor for the help popup.
    pub(super) fn track_hover(
        &mut self,
        ui: &Ui,
        i: usize,
        area: AreaId,
        output: &egui::text_edit::TextEditOutput,
    ) {
        let now = ui.input(|inp| inp.time);
        let pointer = ui.input(|inp| inp.pointer.hover_pos());
        let doc = &mut self.docs[i];
        let mut hovered = None;
        if output.response.response.hovered()
            && let Some(p) = pointer
        {
            let cursor = output.galley.cursor_from_pos(p - output.galley_pos);
            let is_on = |range: &Range<usize>| char_rect(output, range).contains(p);
            let line = doc.line_col(cursor.index.0).0;
            let start = doc.char_index(line, 1);
            let marks: Vec<Mark> = doc
                .marks()
                .iter()
                .filter(|m| m.line + 1 == line && is_on(&underlined(start, m)))
                .cloned()
                .collect();
            let mut found = None;
            if doc.language.is_assembly() {
                let byte = char_to_byte(&doc.text, cursor.index.0);
                let tokens = doc.tokens();
                let data = self.help.hover_data();
                found = crate::help_topic::topic_at(doc.language, &tokens, &doc.text, byte, data)
                    .map(|found| (word_rect(output, &doc.text, &found.range), found))
                    .filter(|(rect, _)| rect.contains(p));
            }
            let rect = match (&found, marks.first()) {
                (Some((rect, _)), _) => Some(*rect),
                (None, Some(m)) => Some(char_rect(output, &underlined(start, m))),
                (None, None) => None,
            };
            hovered = rect.map(|rect| (marks, found.map(|(_, f)| f), rect));
        }
        let over_popup = |h: &HoverHelp| {
            pointer.is_some_and(|p| h.popup.is_some_and(|r| r.expand(8.0).contains(p)))
        };
        match (&mut self.hover, hovered) {
            (Some(h), Some((marks, found, rect)))
                if h.area == area
                    && h.path == doc.path
                    && h.marks == marks
                    && h.found.as_ref().map(|f| &f.range) == found.as_ref().map(|f| &f.range) =>
            {
                h.found = found;
                h.rect = rect;
            }
            (Some(h), None) if over_popup(h) => {}
            (_, Some((marks, found, rect))) => {
                self.hover = Some(HoverHelp {
                    area,
                    path: doc.path.clone(),
                    marks,
                    found,
                    rect,
                    since: now,
                    popup: None,
                });
            }
            // The word of another area is followed there.
            (Some(h), None) if h.area != area => {}
            (_, None) => self.hover = None,
        }
        if let Some(h) = &self.hover
            && h.popup.is_none()
        {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(HOVER_DELAY));
        }
    }

    /// Draws the help popup after the delay; a click on its link opens the
    /// documentation.
    pub(super) fn hover_popup(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let Some(h) = &mut self.hover else {
            return;
        };
        if now - h.since < HOVER_DELAY {
            return;
        }
        let docs = &mut self.help;
        let (marks, found) = (&h.marks, &h.found);
        let response = egui::Area::new(egui::Id::unique("hover-help"))
            .order(egui::Order::Tooltip)
            .fixed_pos(h.rect.left_bottom() + Vec2::new(0.0, 2.0))
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .show(ui, |ui| {
                        crate::build_marks::messages(ui, marks);
                        if !marks.is_empty() && found.is_some() {
                            ui.separator();
                        }
                        let found = found.as_ref()?;
                        crate::help_topic::popup(ui, found, docs)
                    })
                    .inner
            });
        h.popup = Some(response.response.rect);
        if let Some(link) = response.inner {
            self.hover = None;
            self.show_help(link.target, link.new_tab);
        }
    }

    /// Changed block opened from the gutter: branch lines, and revert to that
    /// version (the file is still to be saved).
    pub(super) fn show_hunk_popup(&mut self, ctx: &egui::Context) {
        let Some(popup) = &self.hunk_popup else {
            return;
        };
        let Some(i) = self.docs.iter().position(|d| d.path == popup.path) else {
            self.hunk_popup = None;
            return;
        };
        // The text may have changed since the click: the block must still be there.
        let doc = &mut self.docs[i];
        if !doc.hunks().contains(&popup.hunk) {
            self.hunk_popup = None;
            return;
        }
        let Some(base) = doc.git_base().map(str::to_owned) else {
            self.hunk_popup = None;
            return;
        };
        let hunk = popup.hunk.clone();
        let (first, last) = (hunk.new.start + 1, hunk.new.end);
        let title = match hunk.kind() {
            HunkKind::Added if first == last => tr!("Line {line} added", line = first),
            HunkKind::Added => tr!("Lines {first} to {last} added", first = first, last = last),
            HunkKind::Modified if first == last => tr!("Line {line} modified", line = first),
            HunkKind::Modified => {
                tr!(
                    "Lines {first} to {last} modified",
                    first = first,
                    last = last
                )
            }
            HunkKind::Deleted => match hunk.old.len() {
                1 => tr!("1 line deleted").to_owned(),
                n => tr!("{n} lines deleted", n = n),
            },
        };
        let mut revert = false;
        let mut close = false;
        let font = FontId::new(self.font_size, crate::fonts::editor_family());
        let area = egui::Area::new(egui::Id::unique("git-hunk-popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(popup.pos + Vec2::new(8.0, 0.0))
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(640.0);
                    ui.label(RichText::new(title).strong());
                    if hunk.old.is_empty() {
                        ui.label(
                            RichText::new(tr!("These lines are new since the last commit.")).weak(),
                        );
                    } else {
                        ui.label(RichText::new(tr!("Version of the last commit:")).weak());
                        egui::ScrollArea::both()
                            .id_salt("git-hunk-old")
                            .max_height(260.0)
                            .show(ui, |ui| {
                                for line in hunk.old_lines(&base) {
                                    let text = if line.trim().is_empty() {
                                        RichText::new(tr!("- (empty line)")).italics()
                                    } else {
                                        RichText::new(format!("- {line}"))
                                    };
                                    ui.label(
                                        text.font(font.clone()).color(crate::theme::error_color()),
                                    );
                                }
                            });
                    }
                    ui.horizontal(|ui| {
                        revert = ui
                            .button((
                                crate::icons::symbol(ui, crate::icons::Symbol::Undo),
                                tr!("Restore the last commit version"),
                            ))
                            .on_hover_text(tr!(
                                "Restores these lines. The file must then be saved."
                            ))
                            .clicked();
                        close = ui.button(tr!("Close")).clicked();
                    });
                });
            });
        let opened_now = ctx.cumulative_frame_nr() == popup.frame;
        if (!opened_now && area.response.clicked_elsewhere())
            || ctx.input(|i| i.key_pressed(Key::Escape))
        {
            close = true;
        }
        if revert {
            let text = &self.docs[i].text;
            let reverted = crate::diff::revert(text, &base, &hunk);
            let before = text.split_inclusive('\n').take(hunk.new.start);
            let cursor = before.map(|l| l.chars().count()).sum();
            self.replace_text(ctx, i, reverted, cursor);
            self.focus_editor = true;
            self.info(tr!("Lines restored. The file is not saved."));
        }
        if revert || close {
            self.hunk_popup = None;
        }
    }
}

/// Tab, Shift+Tab, Enter and Backspace in the editor: tabs as spaces
/// aligned on the stops, kept indentation (see [`crate::indent`]). The
/// handled keys are removed from the events before the `TextEdit` sees
/// them, so the caller must keep the cursor in view: returns whether
/// a key was handled. Those typed after something for the `TextEdit` are kept
/// for the next frame (see [`crate::typed_keys`]).
pub(super) fn indent_keys(ui: &Ui, id: egui::Id, text: &mut String) -> bool {
    use egui::text::{CCursor, CCursorRange};
    let waiting_id = id.with("waiting-keys");
    let waiting: Option<Vec<egui::Event>> = ui.data_mut(|d| d.remove_temp(waiting_id));
    if !ui.memory(|m| m.has_focus(id)) {
        return false;
    }
    if let Some(waiting) = waiting {
        ui.input_mut(|input| drop(input.events.splice(0..0, waiting)));
    }
    let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), id) else {
        return false;
    };
    let Some(range) = state.cursor.char_range() else {
        return false;
    };
    let sorted = range.as_sorted_char_range();
    let sel = (sorted.start.0, sorted.end.0);
    let width = crate::indent::tab_width();
    let (later, sel) = ui.input_mut(|input| {
        let events = std::mem::take(&mut input.events);
        let sorted = crate::typed_keys::sort(events, text, sel, width);
        input.events = sorted.now;
        (sorted.later, sorted.selection)
    });
    if !later.is_empty() {
        ui.data_mut(|d| d.insert_temp(waiting_id, later));
        ui.ctx().request_repaint();
    }
    let Some(sel) = sel else {
        return false;
    };
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(sel.0),
        CCursor::new(sel.1),
    )));
    state.store(ui.ctx(), id);
    true
}

/// Place on screen of a word of the editor (byte range in its text).
pub(super) fn word_rect(
    output: &egui::text_edit::TextEditOutput,
    text: &str,
    range: &std::ops::Range<usize>,
) -> egui::Rect {
    let start = text[..range.start].chars().count();
    let end = start + text[range.clone()].chars().count();
    char_rect(output, &(start..end))
}

/// Same, for a range of characters.
fn char_rect(output: &egui::text_edit::TextEditOutput, range: &Range<usize>) -> egui::Rect {
    let pos = |i| output.galley.pos_from_cursor(egui::text::CCursor::new(i));
    pos(range.start)
        .union(pos(range.end))
        .translate(output.galley_pos.to_vec2())
}

/// Bar above the text of a tab whose file changed or vanished on disk
/// (decision 0038). `tab`: its area and its document.
pub(super) fn disk_bar(
    ui: &mut Ui,
    change: DiskChange,
    i: usize,
    tab: (AreaId, DocId),
    can_save: bool,
    actions: &mut Vec<Action>,
) {
    egui::Frame::NONE
        .fill(ui.visuals().panel_fill)
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let warn = ui.visuals().warn_fg_color;
                match change {
                    DiskChange::Changed => {
                        ui.colored_label(warn, tr!("This file changed on disk."));
                        if ui
                            .button(tr!("Reload"))
                            .on_hover_text(tr!("Load the version on disk (Ctrl+Z to undo)"))
                            .clicked()
                        {
                            actions.push(Action::ReloadFromDisk(i));
                        }
                        if ui
                            .button(tr!("Keep the editor version"))
                            .on_hover_text(tr!("Saving will overwrite the version on disk"))
                            .clicked()
                        {
                            actions.push(Action::KeepMine(i));
                        }
                    }
                    DiskChange::Deleted => {
                        ui.colored_label(warn, tr!("This file was deleted on disk."));
                        if can_save && ui.button(tr!("Save")).clicked() {
                            actions.push(Action::Save(i));
                        }
                        if ui.button(tr!("Close")).clicked() {
                            actions.push(Action::CloseTab(tab.0, tab.1));
                        }
                    }
                }
            });
        });
}

/// Widget of the text of a document in an area.
pub(super) fn editor_id(area: AreaId, path: &Path) -> egui::Id {
    egui::Id::unique(("editor-text", area, path))
}

/// The text of a document goes to another area, or is also shown there: same
/// cursor and same undo history.
pub(super) fn copy_cursor(ctx: &egui::Context, doc: &Document, from: AreaId, to: AreaId) {
    if let Some(state) = egui::text_edit::TextEditState::load(ctx, editor_id(from, &doc.path)) {
        state.store(ctx, editor_id(to, &doc.path));
    }
}

/// Before the text is edited in the widget `id`: it takes the undo history of
/// the one used before, in another area. Its cursor stays in the text, which
/// may be shorter.
pub(super) fn share_undo(ctx: &egui::Context, doc: &mut Document, id: egui::Id) {
    use egui::text::{CCursor, CCursorRange};
    use egui::text_edit::TextEditState;
    let Some(last) = doc.undo_view.replace(id).filter(|&last| last != id) else {
        return;
    };
    let Some(source) = TextEditState::load(ctx, last) else {
        return;
    };
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    // What was typed there is a step of its own.
    let mut undoer = source.undoer();
    undoer.add_undo(&(
        source.cursor.char_range().unwrap_or_default(),
        doc.text.clone(),
    ));
    state.set_undoer(undoer);
    if let Some(range) = state.cursor.char_range() {
        let end = doc.text.chars().count();
        let clamp = |c: CCursor| CCursor::new(c.index.0.min(end));
        let range = CCursorRange::two(clamp(range.secondary), clamp(range.primary));
        state.cursor.set_char_range(Some(range));
    }
    state.store(ctx, id);
}

/// Search results over the visible lines; the selected one is framed.
pub(super) fn paint_results(
    painter: &egui::Painter,
    output: &egui::text_edit::TextEditOutput,
    found: &[std::ops::Range<usize>],
    selected: Option<&std::ops::Range<usize>>,
    folding: &crate::folding::Folding,
) {
    let clip = painter.clip_rect();
    let color = Color32::from_rgb(0xe5, 0xc0, 0x40);
    let mut start = 0;
    // A result is always on one line.
    for (n, row) in output.galley.rows.iter().enumerate() {
        let end = start + row.char_count_including_newline().0;
        let y = output.galley_pos.y + row.pos.y;
        let height = row.rect().height();
        if !folding.is_hidden(n) && y <= clip.bottom() && y + height >= clip.top() {
            let first = found.partition_point(|r| r.start < start);
            for r in found[first..].iter().take_while(|r| r.start < end) {
                let x = |i: usize| {
                    let cursor = egui::text::CCursor::new(i);
                    output.galley_pos.x + output.galley.pos_from_cursor(cursor).left()
                };
                let rect =
                    Rect::from_min_max(egui::pos2(x(r.start), y), egui::pos2(x(r.end), y + height));
                painter.rect_filled(rect, 2.0, color.gamma_multiply(0.3));
                if selected == Some(r) {
                    let stroke = Stroke::new(1.5, color);
                    painter.rect_stroke(rect, 2.0, stroke, egui::StrokeKind::Outside);
                }
            }
        }
        start = end;
    }
}

/// Characters of the text underlined by a mark, whose line starts at `start`.
fn underlined(start: usize, mark: &Mark) -> Range<usize> {
    start + mark.columns.start..start + mark.columns.end
}

/// Underlines the errors and warnings of the last build with a wave.
fn paint_marks(
    painter: &egui::Painter,
    output: &egui::text_edit::TextEditOutput,
    marks: &[Mark],
    folding: &crate::folding::Folding,
) {
    const STEP: f32 = 2.5;
    if marks.is_empty() {
        return;
    }
    let clip = painter.clip_rect();
    let mut start = 0;
    for (n, row) in output.galley.rows.iter().enumerate() {
        let y = output.galley_pos.y + row.pos.y;
        let bottom = y + row.rect().height();
        if !folding.is_hidden(n) && y <= clip.bottom() && bottom >= clip.top() {
            // The errors last, over the warnings.
            let mut here: Vec<_> = marks.iter().filter(|m| m.line == n).collect();
            here.sort_by_key(|m| m.severity == c64_toolchain::Severity::Error);
            for mark in here {
                let rect = char_rect(output, &underlined(start, mark));
                // An error on an empty line shows too.
                let right = rect.right().max(rect.left() + 3.0 * STEP);
                let count = ((right.min(clip.right()) - rect.left()) / STEP).ceil();
                let wave = (0..=count.max(0.0) as usize).map(|i| {
                    let x = (rect.left() + i as f32 * STEP).min(right);
                    egui::pos2(x, bottom - if i % 2 == 0 { 0.5 } else { 2.5 })
                });
                let stroke = Stroke::new(1.2, mark.color());
                painter.add(egui::Shape::line(wave.collect(), stroke));
            }
        }
        start += row.char_count_including_newline().0;
    }
}

/// Byte position of character number `chars` (end of the text beyond).
pub(super) fn char_to_byte(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(b, _)| b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers};

    /// An editor without a window, its cursor at the end of the text.
    struct Typist {
        ctx: egui::Context,
        text: String,
        time: f64,
    }

    impl Typist {
        fn new(text: &str) -> Self {
            use egui::text::{CCursor, CCursorRange};
            let ctx = egui::Context::default();
            let mut state = egui::text_edit::TextEditState::default();
            let end = CCursor::new(text.chars().count());
            state.cursor.set_char_range(Some(CCursorRange::one(end)));
            state.store(&ctx, Self::id());
            ctx.memory_mut(|m| m.request_focus(Self::id()));
            let mut typist = Self {
                ctx,
                text: text.to_owned(),
                time: 0.0,
            };
            typist.frame(vec![]);
            typist
        }

        fn id() -> egui::Id {
            egui::Id::unique("typist")
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.time += 0.01;
            let input = egui::RawInput {
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let text = &mut self.text;
            let mut output = self.ctx.run_ui(input, |ui| {
                indent_keys(ui, Self::id(), text);
                egui::TextEdit::multiline(text)
                    .id(Self::id())
                    .code_editor()
                    .lock_focus(true)
                    .show(ui);
            });
            output.textures_delta.clear();
        }

        /// All the events in one frame, then the frames asked for the keys that wait.
        fn type_at_once(&mut self, events: &[Event]) -> &str {
            self.frame(events.to_vec());
            for _ in events {
                self.frame(vec![]);
            }
            &self.text
        }
    }

    fn key_with(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn key(key: Key) -> Event {
        key_with(key, Modifiers::NONE)
    }

    fn text(text: &str) -> Event {
        Event::Text(text.into())
    }

    #[test]
    fn events_of_one_frame_apply_in_the_order_typed() {
        let k = || text("k");
        let cases: [(&str, &[Event], &str); 9] = [
            ("    wor", &[k(), key(Key::Enter)], "    work\n    "),
            ("    wor", &[key(Key::Enter), k()], "    wor\n    k"),
            ("    ", &[k(), key(Key::Backspace)], "    "),
            ("    ", &[key(Key::Backspace), k()], "k"),
            ("a", &[k(), key(Key::Tab)], "ak  "),
            (
                "a",
                &[Event::Paste("b\n  c".into()), key(Key::Enter)],
                "ab\n  c\n  ",
            ),
            ("ab", &[key(Key::ArrowLeft), key(Key::Enter), k()], "a\nkb"),
            (
                "a\nb",
                &[key(Key::ArrowUp), k(), key(Key::Enter), text("x")],
                "ak\nx\nb",
            ),
            ("  ab", &[Key::Backspace; 3].map(key), ""),
        ];
        for (before, events, after) in cases {
            let mut typist = Typist::new(before);
            assert_eq!(typist.type_at_once(events), after, "{before:?} {events:?}");
        }
    }

    #[test]
    fn a_key_that_waited_is_undone_and_redone() {
        let mut typist = Typist::new("  a");
        assert_eq!(
            typist.type_at_once(&[text("k"), key(Key::Enter)]),
            "  ak\n  "
        );
        // A pause: what follows is another step.
        typist.time += 2.0;
        typist.frame(vec![]);
        assert_eq!(
            typist.type_at_once(&[text("b"), key(Key::Enter)]),
            "  ak\n  b\n  "
        );
        let undo = [key_with(Key::Z, Modifiers::COMMAND)];
        assert_eq!(typist.type_at_once(&undo), "  ak\n  ");
        assert_eq!(typist.type_at_once(&undo), "  a");
        let redo = [key_with(Key::Y, Modifiers::COMMAND)];
        assert_eq!(typist.type_at_once(&redo), "  ak\n  ");
    }

    #[test]
    fn keys_that_wait_are_dropped_with_the_focus() {
        let mut typist = Typist::new("a");
        typist.frame(vec![text("k"), key(Key::Enter)]);
        typist.ctx.memory_mut(|m| m.surrender_focus(Typist::id()));
        typist.frame(vec![]);
        typist.ctx.memory_mut(|m| m.request_focus(Typist::id()));
        typist.frame(vec![]);
        assert_eq!(typist.text, "ak");
    }
}
