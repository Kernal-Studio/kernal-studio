//! Select, copy and paste on the pixel grid of the sprite and font
//! editors (decision 0045).
//!
//! The tool never changes the pixels itself: it reads them through a
//! closure and returns an [`Edit`] that the editor applies, so that the
//! editor keeps its undo history and saves.

use c64_i18n::tr;
use egui::{Event, Key, Modifiers, Rect, Stroke, Ui, Vec2};

use crate::asset_ui::GridInput;
use crate::assets::pixels::{Block, CellRect};
use crate::icons::{Symbol, tool_button};

/// A change the editor makes to the pixels.
pub enum Edit {
    /// Set to the background.
    Clear(CellRect),
    /// Paste with the top-left corner of the block at a cell (possibly
    /// outside the grid).
    Drop(Block, (i32, i32)),
}

struct Floating {
    block: Block,
    at: (i32, i32),
}

#[derive(Default)]
pub struct PixelTool {
    select: bool,
    selection: Option<CellRect>,
    floating: Option<Floating>,
}

/// The copy kept by the IDE, shared by every editor tab.
fn clipboard_id() -> egui::Id {
    egui::Id::unique("pixel-clipboard")
}

impl PixelTool {
    /// Does a stroke on the grid paint?
    pub fn painting(&self) -> bool {
        !self.select && self.floating.is_none()
    }

    /// Source shown at a cell over the pixels: the floating block.
    pub fn floating_at(&self, x: usize, y: usize) -> Option<u8> {
        let f = self.floating.as_ref()?;
        let (bx, by) = (x as i32 - f.at.0, y as i32 - f.at.1);
        (bx >= 0 && by >= 0 && (bx as usize) < f.block.w && (by as usize) < f.block.h)
            .then(|| f.block.get(bx as usize, by as usize))
    }

    /// Tool buttons and keyboard commands, added to the tool row of the grid of
    /// `size` cells whose sources `get` reads. `keyboard`: the IDE may take
    /// the keys. Returns a change to make.
    pub fn controls(
        &mut self,
        ui: &mut Ui,
        keyboard: bool,
        size: (usize, usize),
        get: impl Fn(usize, usize) -> u8,
    ) -> Option<Edit> {
        let (w, h) = size;
        self.selection = self.selection.and_then(|r| r.clamp(w, h));
        let target = self.selection.unwrap_or(CellRect::all(w, h));
        let fmt = |ui: &Ui, key: Key| {
            crate::menu::shortcut_text(
                ui.ctx(),
                &egui::KeyboardShortcut::new(Modifiers::COMMAND, key),
            )
        };
        let mut copy = false;
        let mut cut = false;
        let mut paste: Option<Block> = None;
        let mut erase = false;
        if tool_button(
            ui,
            Symbol::Pencil,
            true,
            !self.select,
            tr!("Draw"),
            tr!("Left click: painted color, right click: background"),
        )
        .clicked()
        {
            self.select = false;
        }
        if tool_button(
            ui,
            Symbol::SelectArea,
            true,
            self.select,
            tr!("Select"),
            tr!("Drag on the grid to select an area; a click clears the selection"),
        )
        .clicked()
        {
            self.select = true;
        }
        ui.separator();
        let what = if self.selection.is_some() {
            tr!("the selection")
        } else {
            tr!("the whole grid")
        };
        let hint = tr!("Copies {what} ({key})", what = what, key = fmt(ui, Key::C));
        copy |= tool_button(ui, Symbol::Copy, true, false, tr!("Copy"), &hint).clicked();
        let hint = tr!(
            "Copies then erases {what} ({key})",
            what = what,
            key = fmt(ui, Key::X)
        );
        cut |= tool_button(ui, Symbol::Cut, true, false, tr!("Cut"), &hint).clicked();
        let kept: Option<Block> = ui.data(|d| d.get_temp(clipboard_id()));
        let hint = if kept.is_some() {
            tr!(
                "Click to place the copy, right click or Escape to cancel ({key})",
                key = fmt(ui, Key::V)
            )
        } else {
            tr!("Nothing to paste").into()
        };
        if tool_button(
            ui,
            Symbol::Paste,
            kept.is_some(),
            false,
            tr!("Paste"),
            &hint,
        )
        .clicked()
        {
            paste = kept;
        }
        let hint = tr!("Sets {what} to the background (Delete)", what = what);
        erase |= tool_button(ui, Symbol::Eraser, true, false, tr!("Erase"), &hint).clicked();

        // Keyboard, unless a text field has it.
        if keyboard && !ui.ctx().egui_wants_keyboard_input() {
            let floating = self.floating.is_some();
            let mut pasted: Option<String> = None;
            ui.input_mut(|i| {
                for event in &i.events {
                    match event {
                        Event::Copy => copy = true,
                        Event::Cut => cut = true,
                        Event::Paste(text) => pasted = Some(text.clone()),
                        _ => {}
                    }
                }
                if i.consume_key(Modifiers::COMMAND, Key::A) {
                    self.select = true;
                    self.selection = Some(CellRect::all(w, h));
                }
                if !floating && i.consume_key(Modifiers::NONE, Key::Delete) {
                    erase = true;
                }
                if i.consume_key(Modifiers::NONE, Key::Escape) {
                    if floating {
                        self.floating = None;
                    } else {
                        self.selection = None;
                    }
                }
                if floating {
                    let f = self.floating.as_mut();
                    let moves = [
                        (Key::ArrowLeft, (-1, 0)),
                        (Key::ArrowRight, (1, 0)),
                        (Key::ArrowUp, (0, -1)),
                        (Key::ArrowDown, (0, 1)),
                    ];
                    if let Some(f) = f {
                        for (key, (dx, dy)) in moves {
                            if i.consume_key(Modifiers::NONE, key) {
                                f.at = (f.at.0 + dx, f.at.1 + dy);
                            }
                        }
                    }
                }
            });
            if let Some(text) = pasted {
                // Another text than a copy of pixels: the copy kept by the IDE.
                paste = Block::from_text(&text).or_else(|| ui.data(|d| d.get_temp(clipboard_id())));
            }
            if self.floating.is_some()
                && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
            {
                return self.drop_floating();
            }
        }

        let mut edit = None;
        if copy || cut {
            let block = Block::copy(target, &get);
            ui.ctx().copy_text(block.to_text());
            ui.data_mut(|d| d.insert_temp(clipboard_id(), block));
            if cut {
                edit = Some(Edit::Clear(target));
            }
        }
        if erase {
            edit = Some(Edit::Clear(target));
        }
        if let Some(block) = paste {
            let at = self
                .selection
                .map(|r| (r.x as i32, r.y as i32))
                .unwrap_or((0, 0));
            self.floating = Some(Floating { block, at });
        }
        edit
    }

    fn drop_floating(&mut self) -> Option<Edit> {
        let f = self.floating.take()?;
        self.selection = Some(CellRect {
            x: f.at.0.max(0) as usize,
            y: f.at.1.max(0) as usize,
            w: f.block.w,
            h: f.block.h,
        });
        self.select = true;
        Some(Edit::Drop(f.block, f.at))
    }

    /// What the pointer did on the grid (after it is drawn): select, move
    /// or drop the floating block. Paints the selection and the block's
    /// outline over the grid.
    pub fn grid(&mut self, ui: &Ui, input: &GridInput) -> Option<Edit> {
        let mut edit = None;
        if let Some(f) = &mut self.floating {
            if let Some((x, y)) = input.hover {
                f.at = (x as i32, y as i32);
            }
            if input.secondary_clicked {
                self.floating = None;
            } else if input.clicked {
                edit = self.drop_floating();
            }
        } else if self.select {
            if let Some((from, to)) = input.drag {
                self.selection = Some(CellRect::between(from, to));
            }
            if input.clicked {
                self.selection = None;
            }
        }

        let cell_rect = |x: i32, y: i32, w: usize, h: usize| {
            Rect::from_min_size(
                input.rect.min + Vec2::new(x as f32 * input.cell.x, y as f32 * input.cell.y),
                Vec2::new(w as f32 * input.cell.x, h as f32 * input.cell.y),
            )
        };
        let painter = ui.painter_at(input.rect.expand(3.0));
        let accent = ui.visuals().selection.bg_fill;
        if let Some(r) = self.selection {
            let rect = cell_rect(r.x as i32, r.y as i32, r.w, r.h);
            painter.rect_stroke(
                rect,
                0.0,
                Stroke::new(3.0, egui::Color32::BLACK),
                egui::StrokeKind::Inside,
            );
            painter.rect_stroke(
                rect,
                0.0,
                Stroke::new(1.5, accent),
                egui::StrokeKind::Inside,
            );
        }
        if let Some(f) = &self.floating {
            let rect = cell_rect(f.at.0, f.at.1, f.block.w, f.block.h);
            painter.rect_stroke(
                rect,
                0.0,
                Stroke::new(2.0, accent),
                egui::StrokeKind::Outside,
            );
        }
        edit
    }
}
