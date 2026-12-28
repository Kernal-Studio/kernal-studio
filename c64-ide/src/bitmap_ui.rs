//! Bitmap editor, hires and multicolour (decision 0046), shown in a tab like the
//! sprite and font editors: a view of the picture that zooms and scrolls, drawing
//! tools with two colours (left and right button), and a preview of the whole
//! picture.
//!
//! Points, selection and floating block are in pixels of the picture; zoom and
//! origin of the view in pixels of the screen, half as wide in multicolour.

use std::path::Path;

use c64_i18n::tr;
use egui::{Color32, Event, Key, Modifiers, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};

use crate::asset_ui::{
    EditorAction, ExportName, Imported, Step, Undo, c64_color, color_combo, color_name,
    export_tools, history_buttons, pick_import, tool_spacing,
};
use crate::assets::bitmap::{self, Bitmap, Clash, HEIGHT, WIDTH};
use crate::assets::pixels::{Block, CellRect};
use crate::assets::shapes::{self, Point};
use crate::icons::{self, Symbol, tool_button, tool_menu};
use crate::music_ui::hex_digit;

const MAX_ZOOM: f32 = 32.0;
const MAX_PEN: u32 = 16;
/// Zoom from which lines between pixels leave them readable.
const PIXEL_GRID_ZOOM: f32 = 6.0;
/// Zoom from which lines between cells do not hide the picture.
const CELL_GRID_ZOOM: f32 = 2.0;
/// Room of the preview beside the picture.
const SIDE_WIDTH: f32 = WIDTH as f32 + 16.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tool {
    Draw,
    Line,
    Rectangle,
    Ellipse,
    Fill,
    Select,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    Deny,
    Reuse,
    Replace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GridLines {
    None,
    Cells,
    Pixels,
}

/// One pixel in two, as on a chessboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dither {
    None,
    Even,
    Odd,
}

/// A button held on the picture.
struct Gesture {
    /// The picture before it: an undo step, and the start of each redrawing of
    /// a shape.
    base: Bitmap,
    /// Version of the picture then.
    version: u64,
    kind: GestureKind,
    primary: bool,
    start: Point,
    last: Point,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GestureKind {
    Paint,
    /// Ctrl: colours of the cells under the pointer.
    Recolor,
    Select,
    /// Shift: takes the colour under the pointer.
    Pick,
    /// Waits for the button to be released.
    Done,
}

struct Floating {
    block: Block,
    at: Point,
}

pub struct BitmapEditor {
    pub bitmap: Bitmap,
    pub version: u64,
    /// Colours painted by the left and right buttons.
    pens: [u8; 2],
    tool: Tool,
    filled: bool,
    pen_size: u32,
    dither: Dither,
    /// The pixels left by the dithering take the other colour.
    dither_both: bool,
    rule: Rule,
    grid: GridLines,
    /// Selection and pasted block move by whole cells.
    snap: bool,
    /// Points per pixel of the C64 screen; `None` until the first display.
    zoom: Option<f32>,
    /// The zoom fits the picture in the tab, until the user changes it.
    fitted: bool,
    /// Position of the top-left corner of the view, on the C64 screen.
    origin: Vec2,
    /// Wheel movement not yet turned into a zoom step.
    wheel: f32,
    undo: Undo<Bitmap>,
    gesture: Option<Gesture>,
    selection: Option<CellRect>,
    floating: Option<Floating>,
    texture: Option<egui::TextureHandle>,
    /// Version of the picture in the texture, `None` with a floating block.
    texture_version: Option<u64>,
    hover: Option<(usize, usize)>,
}

/// Choice between a few values: a button with the picture of the current one, and
/// a menu with their names.
fn choice<T: Copy + PartialEq>(
    ui: &mut Ui,
    value: &mut T,
    name: &str,
    hint: &str,
    choices: &[(T, Symbol, &str)],
) {
    let Some(&(_, symbol, current)) = choices.iter().find(|(v, ..)| v == value) else {
        return;
    };
    let title = tr!("{name}: {choice}", name = name, choice = current);
    tool_menu(ui, symbol, true, &title, hint, |ui| {
        for &(v, symbol, label) in choices {
            let image = icons::symbol(ui, symbol);
            ui.selectable_value(value, v, (image, label));
        }
    });
}

/// The copy kept by the IDE, shared by the bitmap tabs.
fn clipboard_id() -> egui::Id {
    egui::Id::unique("bitmap-clipboard")
}

impl BitmapEditor {
    pub fn new(bitmap: Bitmap) -> Self {
        Self {
            bitmap,
            version: 0,
            pens: [1, 0],
            tool: Tool::Draw,
            filled: false,
            pen_size: 1,
            dither: Dither::None,
            dither_both: false,
            rule: Rule::Replace,
            grid: GridLines::Pixels,
            snap: false,
            zoom: None,
            fitted: true,
            origin: Vec2::ZERO,
            wheel: 0.0,
            undo: Undo::new(),
            gesture: None,
            selection: None,
            floating: None,
            texture: None,
            texture_version: None,
            hover: None,
        }
    }

    /// The file was read again: the view and the tools stay.
    pub fn replace(&mut self, bitmap: Bitmap) {
        self.set_picture(bitmap);
        self.version += 1;
        self.undo = Undo::new();
        self.gesture = None;
        self.floating = None;
    }

    /// Another picture, as one step of the undo history.
    pub fn replace_as_step(&mut self, bitmap: Bitmap) {
        self.gesture = None;
        self.floating = None;
        self.undo.push(&self.bitmap);
        self.set_picture(bitmap);
        self.version += 1;
    }

    fn set_picture(&mut self, bitmap: Bitmap) {
        let was = self.bitmap.multicolor();
        self.bitmap = bitmap;
        self.follow_mode(was);
    }

    /// An area is lost when the pixels change size.
    fn follow_mode(&mut self, was_multicolor: bool) {
        if self.bitmap.multicolor() != was_multicolor {
            self.selection = None;
            self.floating = None;
        }
    }

    /// Pixels of the pen, which is round on the screen.
    fn pen(&self) -> (i32, i32) {
        let size = self.pen_size.max(1);
        let w = size.div_ceil(self.bitmap.pixel_width() as u32);
        (w as i32, size as i32)
    }

    /// The pixel, if it is in the picture.
    fn inside(&self, (x, y): Point) -> Option<(usize, usize)> {
        ((0..self.bitmap.width() as i32).contains(&x) && (0..HEIGHT as i32).contains(&y))
            .then_some((x as usize, y as usize))
    }

    /// The pixels of the cell of a pixel.
    fn cell(&self, x: usize, y: usize) -> CellRect {
        let w = self.bitmap.cell_width();
        CellRect {
            x: x / w * w,
            y: y / 8 * 8,
            w,
            h: 8,
        }
    }

    fn clash(&self) -> Clash {
        match self.rule {
            Rule::Deny => Clash::Deny,
            Rule::Reuse => Clash::Reuse { pens: self.pens },
            Rule::Replace => Clash::Replace,
        }
    }

    /// Keeps `before` for undo if the picture changed since.
    fn finish(&mut self, before: Bitmap) -> EditorAction {
        if before == self.bitmap {
            return EditorAction::None;
        }
        self.undo.push(&before);
        self.version += 1;
        self.follow_mode(before.multicolor());
        EditorAction::Save
    }

    fn change(&mut self, f: impl FnOnce(&mut Self)) -> EditorAction {
        let before = self.bitmap.clone();
        f(self);
        self.finish(before)
    }

    fn step_history(&mut self, step: Step) -> EditorAction {
        let was = self.bitmap.multicolor();
        if self.gesture.is_some() || !self.undo.step(step, &mut self.bitmap) {
            return EditorAction::None;
        }
        self.follow_mode(was);
        self.version += 1;
        EditorAction::Save
    }

    /// Paints points with the colour of a button, dithered if asked.
    fn paint(&mut self, points: &[Point], primary: bool) {
        let (color, other) = if primary {
            (self.pens[0], self.pens[1])
        } else {
            (self.pens[1], self.pens[0])
        };
        let clash = self.clash();
        let dots: Vec<bitmap::Dot> = points
            .iter()
            .filter_map(|&(x, y)| {
                let odd = (x + y).rem_euclid(2) == 1;
                let on = match self.dither {
                    Dither::None => true,
                    Dither::Even => !odd,
                    Dither::Odd => odd,
                };
                match (on, self.dither_both) {
                    (true, _) => Some((x, y, color)),
                    (false, true) => Some((x, y, other)),
                    (false, false) => None,
                }
            })
            .collect();
        self.bitmap.paint(dots, clash);
    }

    fn paint_block(target: &mut Bitmap, block: &Block, at: Point, clash: Clash) {
        let width = target.width();
        target.paint(
            block
                .placed(at, width, HEIGHT)
                .map(|(x, y, c)| (x as i32, y as i32, c)),
            clash,
        );
    }

    /// The selection, or the whole picture.
    fn target(&self) -> CellRect {
        self.selection
            .unwrap_or(CellRect::all(self.bitmap.width(), HEIGHT))
    }

    fn clear(&mut self, rect: CellRect) -> EditorAction {
        let color = self.pens[1];
        self.change(|e| {
            let clash = e.clash();
            e.bitmap.paint(
                rect.cells().map(|(x, y)| (x as i32, y as i32, color)),
                clash,
            );
        })
    }

    fn mirror(&mut self, horizontal: bool) -> EditorAction {
        if let Some(f) = &mut self.floating {
            f.block = bitmap::mirrored(&f.block, horizontal);
            return EditorAction::None;
        }
        let rect = self.target();
        self.change(|e| {
            let block = Block::copy(rect, |x, y| e.bitmap.get(x, y));
            let block = bitmap::mirrored(&block, horizontal);
            let clash = e.clash();
            Self::paint_block(&mut e.bitmap, &block, (rect.x as i32, rect.y as i32), clash);
        })
    }

    fn copy(&self, ui: &Ui) {
        let block = Block::copy(self.target(), |x, y| self.bitmap.get(x, y));
        let text = bitmap::block_to_text(&block, self.bitmap.multicolor());
        ui.ctx().copy_text(text.clone());
        ui.data_mut(|d| d.insert_temp(clipboard_id(), text));
    }

    /// The area described by a text, for the mode of the picture.
    fn block(&self, text: &str) -> Option<Block> {
        bitmap::block_from_text(text, self.pens, self.bitmap.multicolor())
    }

    /// The copy kept by the IDE.
    fn kept(&self, ui: &Ui) -> Option<Block> {
        let text: Option<String> = ui.data(|d| d.get_temp(clipboard_id()));
        self.block(&text?)
    }

    fn paste(&mut self, block: Block) {
        // At the selection, else at the top left of what is seen.
        let at = match self.selection {
            Some(r) => (r.x as i32, r.y as i32),
            None => (
                (self.origin.x.max(0.0) as i32 + 7) / 8 * self.bitmap.cell_width() as i32,
                (self.origin.y.max(0.0) as i32 + 7) / 8 * 8,
            ),
        };
        self.floating = Some(Floating { block, at });
    }

    fn drop_floating(&mut self) -> EditorAction {
        let Some(f) = self.floating.take() else {
            return EditorAction::None;
        };
        self.change(|e| {
            let clash = e.clash();
            Self::paint_block(&mut e.bitmap, &f.block, f.at, clash);
        })
    }

    /// Zooms by one step, the picture position under `anchor` (from the corner
    /// of the view) staying in place.
    fn zoom_by(&mut self, steps: i32, anchor: Vec2) {
        let old = self.zoom.unwrap_or(1.0);
        let mut zoom = old;
        for _ in 0..steps.abs() {
            // Steps of about a quarter, always whole.
            let size = (zoom / 4.0).floor().max(1.0);
            zoom += if steps > 0 { size } else { -size };
        }
        let zoom = zoom.clamp(1.0, MAX_ZOOM);
        self.origin += anchor / old - anchor / zoom;
        self.zoom = Some(zoom);
        self.fitted = false;
    }

    /// Keeps the picture in a view of `size` points, centred if it is smaller.
    fn keep_in_view(&mut self, size: Vec2) {
        let zoom = self.zoom.unwrap_or(1.0);
        let axis = |origin: f32, full: usize, view: f32| {
            let room = full as f32 - view / zoom;
            let origin = if room <= 0.0 {
                room / 2.0
            } else {
                origin.clamp(0.0, room)
            };
            // Whole points, so that every pixel has the same size.
            (origin * zoom).round() / zoom
        };
        self.origin = Vec2::new(
            axis(self.origin.x, WIDTH, size.x),
            axis(self.origin.y, HEIGHT, size.y),
        );
    }

    pub fn ui(
        &mut self,
        ui: &mut Ui,
        path: &Path,
        export_name: &ExportName,
        step: Option<Step>,
        keyboard: bool,
    ) -> EditorAction {
        let mut action = EditorAction::None;
        let set = |a: EditorAction, action: &mut EditorAction| {
            if !matches!(a, EditorAction::None) {
                *action = a;
            }
        };
        if let Some(step) = step {
            set(self.step_history(step), &mut action);
        }
        if keyboard && !ui.ctx().egui_wants_keyboard_input() {
            set(self.keys(ui), &mut action);
        }
        ui.horizontal_wrapped(|ui| {
            tool_spacing(ui);
            self.tool_row(ui);
            ui.separator();
            set(self.selection_row(ui), &mut action);
            ui.separator();
            set(self.picture_row(ui, path), &mut action);
            set(
                export_tools(ui, &mut self.bitmap.auto_export, export_name),
                &mut action,
            );
        });
        ui.add_space(4.0);
        ui.horizontal_top(|ui| {
            let room = ui.available_size();
            let size = Vec2::new(
                (room.x - SIDE_WIDTH - ui.spacing().item_spacing.x).max(WIDTH as f32),
                (room.y - 4.0).max(HEIGHT as f32),
            )
            .floor();
            set(self.view(ui, size), &mut action);
            ui.vertical(|ui| {
                ui.set_width(SIDE_WIDTH);
                self.preview(ui, size);
                ui.add_space(6.0);
                set(self.palette(ui), &mut action);
                ui.add_space(6.0);
                self.information(ui);
            });
        });
        action
    }

    fn tool_row(&mut self, ui: &mut Ui) {
        let tools = [
            (Tool::Draw, Symbol::Pencil, tr!("Draw"), "P"),
            (Tool::Line, Symbol::Line, tr!("Line"), "L"),
            (Tool::Rectangle, Symbol::Rectangle, tr!("Rectangle"), "R"),
            (Tool::Ellipse, Symbol::Ellipse, tr!("Ellipse"), "O"),
            (Tool::Fill, Symbol::Bucket, tr!("Fill"), "K"),
            (Tool::Select, Symbol::SelectArea, tr!("Select"), "S"),
        ];
        for (tool, symbol, label, key) in tools {
            let hint = match tool {
                Tool::Draw | Tool::Fill => tr!("Left button: color 1, right button: color 2"),
                Tool::Select => {
                    tr!("Drag on the picture to select an area; a click clears the selection")
                }
                _ => tr!(
                    "Drag from one end to the other; Shift while dragging: straight line, \
                     square or circle"
                ),
            };
            let hint = format!("{hint} ({key})");
            if tool_button(ui, symbol, true, self.tool == tool, label, &hint).clicked() {
                self.tool = tool;
            }
        }
        ui.separator();
        let shape = matches!(self.tool, Tool::Rectangle | Tool::Ellipse);
        if tool_button(ui, Symbol::Filled, shape, self.filled, tr!("Filled"), "").clicked() {
            self.filled = !self.filled;
        }
        ui.add(egui::DragValue::new(&mut self.pen_size).range(1..=MAX_PEN))
            .on_hover_text(tr!("Diameter of the pen, in pixels"));
        choice(
            ui,
            &mut self.dither,
            tr!("Dithering"),
            tr!("Paints every other pixel, in a checkerboard pattern"),
            &[
                (Dither::None, Symbol::DitherNone, tr!("none")),
                (Dither::Even, Symbol::DitherEven, tr!("even")),
                (Dither::Odd, Symbol::DitherOdd, tr!("odd")),
            ],
        );
        let dithered = self.dither != Dither::None;
        let (name, hint) = (
            tr!("Two colors"),
            tr!("The other pixels take the second color"),
        );
        let both = self.dither_both;
        if tool_button(ui, Symbol::TwoColors, dithered, both, name, hint).clicked() {
            self.dither_both = !both;
        }
        let (name, hint) = if self.bitmap.multicolor() {
            (
                tr!("Fourth color in a cell"),
                tr!(
                    "The C64 shows the background and three colors at most in each cell of \
                     4×8 pixels (T: next rule)"
                ),
            )
        } else {
            (
                tr!("Third color in a cell"),
                tr!("The C64 shows two colors at most in each cell of 8×8 pixels (T: next rule)"),
            )
        };
        choice(
            ui,
            &mut self.rule,
            name,
            hint,
            &[
                (Rule::Deny, Symbol::ClashDeny, tr!("refused")),
                (
                    Rule::Reuse,
                    Symbol::ClashReuse,
                    tr!("uses those of the cell"),
                ),
                (
                    Rule::Replace,
                    Symbol::ClashReplace,
                    tr!("replaces the less used"),
                ),
            ],
        );
        choice(
            ui,
            &mut self.grid,
            tr!("Grid"),
            tr!("The pixel grid is shown at high zoom levels (G)"),
            &[
                (GridLines::None, Symbol::GridNone, tr!("hidden")),
                (GridLines::Cells, Symbol::GridCells, tr!("cells")),
                (
                    GridLines::Pixels,
                    Symbol::GridPixels,
                    tr!("cells and pixels"),
                ),
            ],
        );
    }

    fn picture_row(&mut self, ui: &mut Ui, path: &Path) -> EditorAction {
        let mut action = EditorAction::None;
        if let Some(step) = history_buttons(ui, &self.undo) {
            action = self.step_history(step);
        }
        ui.separator();
        let multicolor = self.bitmap.multicolor();
        let hint = tr!(
            "160×200 pixels, twice as wide; in each cell, three colors and a background \
             common to the whole picture. The drawing is converted"
        );
        let name = tr!("Multicolor");
        if tool_button(ui, Symbol::Multicolor, true, multicolor, name, hint).clicked()
            && self.gesture.is_none()
        {
            action = self.change(|e| e.bitmap.set_multicolor(!multicolor));
        }
        let hint = tr!(
            "Replaces the picture (can be undone) by an Art Studio, Doodle or Koala Painter \
             file, the .bin of an export, or the top-left 320×200 pixels of a PNG"
        );
        if tool_button(ui, Symbol::Import, true, false, tr!("Import…"), hint).clicked() {
            action = self.import();
        }
        let hint = if multicolor {
            tr!("Koala Painter file (.koa, read by most editors) or PNG")
        } else {
            tr!("Art Studio file (.prg, read by HermIRES and other editors) or PNG")
        };
        let name = tr!("Export picture…");
        if tool_button(ui, Symbol::ExportPicture, true, false, name, hint).clicked() {
            action = self.export_picture(path);
        }
        action
    }

    fn selection_row(&mut self, ui: &mut Ui) -> EditorAction {
        let mut action = EditorAction::None;
        let what = if self.selection.is_some() {
            tr!("the selection")
        } else {
            tr!("the whole picture")
        };
        let key = |ui: &Ui, key: Key| {
            crate::menu::shortcut_text(
                ui.ctx(),
                &egui::KeyboardShortcut::new(Modifiers::COMMAND, key),
            )
        };
        let hint = tr!("Copies {what} ({key})", what = what, key = key(ui, Key::C));
        if tool_button(ui, Symbol::Copy, true, false, tr!("Copy"), &hint).clicked() {
            self.copy(ui);
        }
        let hint = tr!(
            "Copies then erases {what} ({key})",
            what = what,
            key = key(ui, Key::X)
        );
        if tool_button(ui, Symbol::Cut, true, false, tr!("Cut"), &hint).clicked() {
            self.copy(ui);
            action = self.clear(self.target());
        }
        let kept = self.kept(ui);
        let some = kept.is_some();
        let hint = if some {
            tr!(
                "Click to place the copy, right click or Escape to cancel ({key})",
                key = key(ui, Key::V)
            )
        } else {
            tr!("Nothing to paste").into()
        };
        if tool_button(ui, Symbol::Paste, some, false, tr!("Paste"), &hint).clicked()
            && let Some(block) = kept
        {
            self.paste(block);
        }
        let hint = tr!("Fills {what} with color 2", what = what);
        if tool_button(ui, Symbol::Eraser, true, false, tr!("Erase"), &hint).clicked() {
            action = self.clear(self.target());
        }
        let hint = tr!("Flips {what}, or the copy being pasted", what = what);
        for (horizontal, symbol, sides) in [
            (true, Symbol::MirrorH, tr!("Swap left and right")),
            (false, Symbol::MirrorV, tr!("Swap top and bottom")),
        ] {
            let hint = format!("{sides}\n{hint}");
            if tool_button(ui, symbol, true, false, tr!("Mirror"), &hint).clicked() {
                action = self.mirror(horizontal);
            }
        }
        let hint = tr!("Aligns selections and pasted areas on the cells, to preserve their colors");
        if tool_button(
            ui,
            Symbol::Snap,
            true,
            self.snap,
            tr!("Snap to cells"),
            hint,
        )
        .clicked()
        {
            self.snap = !self.snap;
        }
        action
    }

    /// Commands of the keyboard; digits and letters as in HermIRES.
    fn keys(&mut self, ui: &Ui) -> EditorAction {
        let mut action = EditorAction::None;
        let (mut copy, mut cut, mut erase, mut enter) = (false, false, false, false);
        let mut pasted: Option<String> = None;
        let mut zoom = 0;
        let mut pan = Vec2::ZERO;
        let cell_width = self.bitmap.cell_width() as i32;
        ui.input_mut(|i| {
            for event in &i.events {
                let (key, physical, modifiers) = match event {
                    Event::Copy => {
                        copy = true;
                        continue;
                    }
                    Event::Cut => {
                        cut = true;
                        continue;
                    }
                    Event::Paste(text) => {
                        pasted = Some(text.clone());
                        continue;
                    }
                    Event::Key {
                        key,
                        physical_key,
                        pressed: true,
                        modifiers,
                        ..
                    } if !modifiers.command && !modifiers.ctrl && !modifiers.alt => {
                        (*key, physical_key.unwrap_or(*key), modifiers)
                    }
                    _ => continue,
                };
                if let Some(color) = hex_digit(key, physical) {
                    self.pens[usize::from(modifiers.shift)] = color;
                    continue;
                }
                let mut arrow = |x: i32, y: i32| match &mut self.floating {
                    Some(f) => {
                        let (w, h) = if self.snap { (cell_width, 8) } else { (1, 1) };
                        f.at = (f.at.0 + x * w, f.at.1 + y * h);
                    }
                    None => pan += Vec2::new(x as f32, y as f32) * 8.0,
                };
                match key {
                    Key::ArrowLeft => arrow(-1, 0),
                    Key::ArrowRight => arrow(1, 0),
                    Key::ArrowUp => arrow(0, -1),
                    Key::ArrowDown => arrow(0, 1),
                    Key::P => self.tool = Tool::Draw,
                    Key::L => self.tool = Tool::Line,
                    Key::R => self.tool = Tool::Rectangle,
                    Key::O => self.tool = Tool::Ellipse,
                    Key::K => self.tool = Tool::Fill,
                    Key::S => self.tool = Tool::Select,
                    Key::X => self.pens.swap(0, 1),
                    Key::T => {
                        self.rule = match self.rule {
                            Rule::Deny => Rule::Reuse,
                            Rule::Reuse => Rule::Replace,
                            Rule::Replace => Rule::Deny,
                        }
                    }
                    Key::G => {
                        self.grid = match self.grid {
                            GridLines::None => GridLines::Cells,
                            GridLines::Cells => GridLines::Pixels,
                            GridLines::Pixels => GridLines::None,
                        }
                    }
                    Key::Plus | Key::Equals => zoom += 1,
                    Key::Minus => zoom -= 1,
                    Key::Delete | Key::Backspace => erase = true,
                    Key::Enter => enter = true,
                    Key::Escape => {
                        if let Some(g) = self.gesture.as_mut() {
                            self.bitmap = g.base.clone();
                            self.version += 1;
                            g.kind = GestureKind::Done;
                        } else if self.floating.take().is_none() {
                            self.selection = None;
                        }
                    }
                    _ => {}
                }
            }
            if i.consume_key(Modifiers::COMMAND, Key::A) {
                self.tool = Tool::Select;
                self.selection = Some(CellRect::all(self.bitmap.width(), HEIGHT));
            }
        });
        if zoom != 0 {
            // Around the pixel under the pointer, else the corner of the view.
            let anchor = self.hover.map_or(Vec2::ZERO, |(x, y)| {
                let x = x * self.bitmap.pixel_width();
                (Vec2::new(x as f32, y as f32) - self.origin) * self.zoom.unwrap_or(1.0)
            });
            self.zoom_by(zoom, anchor);
        }
        self.origin += pan;
        if self.gesture.is_some() {
            return action;
        }
        if enter {
            action = self.drop_floating();
        }
        if copy || cut {
            self.copy(ui);
        }
        if cut {
            action = self.clear(self.target());
        }
        if erase && self.floating.is_none() {
            // Without a selection: only the cell under the pointer.
            let rect = self.selection.or(self.hover.map(|(x, y)| self.cell(x, y)));
            if let Some(rect) = rect {
                action = self.clear(rect);
            }
        }
        if let Some(text) = pasted
            && let Some(block) = self.block(&text).or_else(|| self.kept(ui))
        {
            self.paste(block);
        }
        action
    }

    /// The picture as shown, with the floating block as it would be dropped.
    fn update_texture(&mut self, ui: &Ui) -> egui::TextureId {
        let wanted = self.floating.is_none().then_some(self.version);
        if self.texture.is_none() || wanted.is_none() || self.texture_version != wanted {
            let with_block = self.floating.as_ref().map(|f| {
                let mut b = self.bitmap.clone();
                Self::paint_block(&mut b, &f.block, f.at, self.clash());
                b
            });
            let shown = with_block.as_ref().unwrap_or(&self.bitmap);
            let width = shown.width();
            let pixels = (0..HEIGHT)
                .flat_map(|y| (0..width).map(move |x| c64_color(shown.get(x, y))))
                .collect();
            let image = egui::ColorImage::new([width, HEIGHT], pixels);
            match &mut self.texture {
                Some(t) => t.set(image, egui::TextureOptions::NEAREST),
                None => {
                    self.texture = Some(ui.ctx().load_texture(
                        "bitmap",
                        image,
                        egui::TextureOptions::NEAREST,
                    ))
                }
            }
            self.texture_version = wanted;
        }
        self.texture.as_ref().unwrap().id()
    }

    /// The zoomed picture and what the pointer does on it.
    fn view(&mut self, ui: &mut Ui, size: Vec2) -> EditorAction {
        let (rect, r) = ui.allocate_exact_size(size, Sense::click_and_drag());
        if self.fitted {
            let fit = (size.x / WIDTH as f32).min(size.y / HEIGHT as f32);
            self.zoom = Some(fit.floor().clamp(1.0, MAX_ZOOM));
        }
        if let Some(p) = r.hover_pos() {
            // The wheel zooms; the tab must not scroll as well.
            let steps = ui.input_mut(|i| {
                for event in &i.events {
                    if let Event::MouseWheel { unit, delta, .. } = event {
                        self.wheel += match unit {
                            egui::MouseWheelUnit::Point => delta.y / 40.0,
                            _ => delta.y,
                        };
                    }
                }
                i.smooth_scroll_delta = Vec2::ZERO;
                let steps = self.wheel.trunc();
                self.wheel -= steps;
                steps as i32
            });
            if steps != 0 {
                self.zoom_by(steps, p - rect.min);
            }
        }
        if r.dragged_by(egui::PointerButton::Middle) {
            self.origin -= r.drag_delta() / self.zoom.unwrap_or(1.0);
        }
        self.keep_in_view(size);
        let (zoom, origin) = (self.zoom.unwrap_or(1.0), self.origin);
        let wide = self.bitmap.pixel_width();
        let pixel_at = |p: Pos2| -> Point {
            let v = (p - rect.min) / zoom + origin;
            ((v.x / wide as f32).floor() as i32, v.y.floor() as i32)
        };
        self.hover = r.hover_pos().map(pixel_at).and_then(|p| self.inside(p));

        let action = self.pointer(ui, &r, pixel_at);

        let texture = self.update_texture(ui);
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, c64_color(self.bitmap.border));
        let on_screen = |x: f32, y: f32| rect.min + (Vec2::new(x, y) - origin) * zoom;
        let picture =
            Rect::from_min_max(on_screen(0.0, 0.0), on_screen(WIDTH as f32, HEIGHT as f32));
        let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        painter.image(texture, picture, whole, Color32::WHITE);

        // Lines between the pixels in view, then between the cells.
        let lines = |(across, down): (usize, usize), stroke: Stroke| {
            let seen = picture.intersect(rect);
            for x in (0..=WIDTH).step_by(across) {
                let px = on_screen(x as f32, 0.0).x;
                if (seen.min.x..=seen.max.x).contains(&px) {
                    painter.vline(px, seen.y_range(), stroke);
                }
            }
            for y in (0..=HEIGHT).step_by(down) {
                let py = on_screen(0.0, y as f32).y;
                if (seen.min.y..=seen.max.y).contains(&py) {
                    painter.hline(seen.x_range(), py, stroke);
                }
            }
        };
        if self.grid == GridLines::Pixels && zoom >= PIXEL_GRID_ZOOM {
            lines(
                (wide, 1),
                Stroke::new(1.0, Color32::from_gray(128).gamma_multiply(0.3)),
            );
        }
        if self.grid != GridLines::None && zoom >= CELL_GRID_ZOOM {
            lines(
                (8, 8),
                Stroke::new(1.0, Color32::from_gray(128).gamma_multiply(0.75)),
            );
        }

        // Outlines: black under the accent, to be seen on any colour.
        let accent = ui.visuals().selection.bg_fill;
        let outline = |x: i32, y: i32, w: usize, h: usize| {
            let min = on_screen(x as f32 * wide as f32, y as f32);
            let size = Vec2::new((w * wide) as f32, h as f32) * zoom;
            let area = Rect::from_min_size(min, size);
            for (width, color) in [(3.0, Color32::BLACK), (1.5, accent)] {
                painter.rect_stroke(
                    area,
                    0.0,
                    Stroke::new(width, color),
                    egui::StrokeKind::Outside,
                );
            }
        };
        if let Some(s) = self.selection {
            outline(s.x as i32, s.y as i32, s.w, s.h);
        }
        if let Some(f) = &self.floating {
            outline(f.at.0, f.at.1, f.block.w, f.block.h);
        } else if let Some((x, y)) = self.hover
            && self.tool != Tool::Select
        {
            let (w, h) = if self.tool == Tool::Fill {
                (1, 1)
            } else {
                self.pen()
            };
            let (left, top) = (x as i32 - (w - 1) / 2, y as i32 - (h - 1) / 2);
            outline(left, top, w as usize, h as usize);
        }
        action
    }

    /// Strokes, shapes, selection and dropping of a pasted area.
    fn pointer(
        &mut self,
        ui: &Ui,
        r: &egui::Response,
        pixel_at: impl Fn(Pos2) -> Point,
    ) -> EditorAction {
        let w = self.bitmap.cell_width() as i32;
        let snapped = |(x, y): Point| (x.div_euclid(w) * w, y.div_euclid(8) * 8);
        if let Some(f) = &mut self.floating {
            let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
            if let Some(p) = r.hover_pos()
                && (moved || r.clicked())
            {
                f.at = pixel_at(p);
                if self.snap {
                    f.at = snapped(f.at);
                }
            }
            if r.secondary_clicked() {
                self.floating = None;
            } else if r.clicked() {
                return self.drop_floating();
            }
            return EditorAction::None;
        }

        // A quick click is pressed and released within the same frame.
        let (held, pressed_first, pressed_second, modifiers, origin) = ui.input(|i| {
            (
                i.pointer.primary_down() || i.pointer.secondary_down(),
                i.pointer.button_pressed(egui::PointerButton::Primary),
                i.pointer.button_pressed(egui::PointerButton::Secondary),
                i.modifiers,
                i.pointer.press_origin(),
            )
        });
        let here = r.interact_pointer_pos().map(&pixel_at);
        if self.gesture.is_none()
            && (pressed_first || pressed_second)
            && (r.is_pointer_button_down_on() || r.clicked() || r.secondary_clicked())
            && let Some(start) = origin.map(&pixel_at).or(here)
        {
            let kind = if modifiers.command {
                GestureKind::Recolor
            } else if modifiers.shift {
                GestureKind::Pick
            } else if self.tool == Tool::Select {
                self.selection = None;
                GestureKind::Select
            } else {
                GestureKind::Paint
            };
            self.gesture = Some(Gesture {
                base: self.bitmap.clone(),
                version: self.version,
                kind,
                primary: pressed_first,
                start,
                last: start,
            });
        }
        let Some(mut g) = self.gesture.take() else {
            return EditorAction::None;
        };
        if let Some(to) = here {
            self.follow(&mut g, to, modifiers.shift);
            g.last = to;
        }
        if held {
            self.gesture = Some(g);
            return EditorAction::None;
        }
        match self.finish(g.base) {
            // Shown changes that left nothing: the tab is not modified any more.
            EditorAction::None if self.version != g.version => EditorAction::Save,
            action => action,
        }
    }

    /// The pointer of a gesture is at `to`.
    fn follow(&mut self, g: &mut Gesture, to: Point, shift: bool) {
        let inside = self.inside(to);
        let width = self.bitmap.width();
        let before = self.bitmap.clone();
        match g.kind {
            GestureKind::Done => {}
            GestureKind::Pick => {
                if let Some((x, y)) = inside {
                    self.pens[usize::from(!g.primary)] = self.bitmap.get(x, y);
                }
            }
            GestureKind::Recolor => {
                // Each cell once per stroke: a second time, both of its colours
                // would become the same.
                let color = self.pens[usize::from(!g.primary)];
                for point in shapes::line(g.last, to) {
                    let Some((x, y)) = self.inside(point) else {
                        continue;
                    };
                    let untouched = self
                        .cell(x, y)
                        .cells()
                        .all(|(x, y)| self.bitmap.get(x, y) == g.base.get(x, y));
                    if untouched {
                        self.bitmap.recolor_cell(x, y, color);
                    }
                }
            }
            GestureKind::Select => {
                let clamp = |(x, y): Point| {
                    (
                        x.clamp(0, width as i32 - 1) as usize,
                        y.clamp(0, HEIGHT as i32 - 1) as usize,
                    )
                };
                if g.start != to || self.selection.is_some() {
                    let mut rect = CellRect::between(clamp(g.start), clamp(to));
                    if self.snap {
                        let (right, bottom) = (rect.x + rect.w, rect.y + rect.h);
                        let w = self.bitmap.cell_width();
                        (rect.x, rect.y) = (rect.x / w * w, rect.y / 8 * 8);
                        rect.w = right.next_multiple_of(w) - rect.x;
                        rect.h = bottom.next_multiple_of(8) - rect.y;
                    }
                    self.selection = Some(rect);
                }
            }
            GestureKind::Paint => match self.tool {
                Tool::Draw => {
                    let points = shapes::with_pen(&shapes::line(g.last, to), self.pen());
                    self.paint(&points, g.primary);
                }
                Tool::Fill => {
                    if let Some((x, y)) = inside {
                        let area = self.bitmap.area(x, y);
                        self.paint(&area, g.primary);
                    }
                    g.kind = GestureKind::Done;
                }
                tool => {
                    let is_line = tool == Tool::Line;
                    let end = if shift {
                        shapes::constrained(g.start, to, is_line, self.bitmap.pixel_width() as i32)
                    } else {
                        to
                    };
                    let points = match tool {
                        Tool::Line => shapes::line(g.start, end),
                        Tool::Rectangle => shapes::rectangle(g.start, end, self.filled),
                        _ => shapes::ellipse(g.start, end, self.filled),
                    };
                    let points = shapes::with_pen(&points, self.pen());
                    self.bitmap = g.base.clone();
                    self.paint(&points, g.primary);
                }
            },
        }
        if self.bitmap != before {
            // Shown at once; saved when the button is released.
            self.version += 1;
        }
    }

    /// The whole picture at its size; a click or a drag moves the view.
    fn preview(&mut self, ui: &mut Ui, view: Vec2) {
        ui.label(RichText::new(tr!("Preview")).strong());
        let texture = self.update_texture(ui);
        let size = Vec2::new(WIDTH as f32, HEIGHT as f32);
        let border = Vec2::splat(6.0);
        let (outer, _) = ui.allocate_exact_size(size + border * 2.0, Sense::hover());
        ui.painter()
            .rect_filled(outer, 0.0, c64_color(self.bitmap.border));
        ui.painter().rect_stroke(
            outer,
            0.0,
            Stroke::new(1.0, ui.visuals().weak_text_color()),
            egui::StrokeKind::Inside,
        );
        let rect = Rect::from_min_size(outer.min + border, size);
        let r = ui
            .interact(
                rect,
                ui.scope_id().with("bitmap-preview"),
                Sense::click_and_drag(),
            )
            .on_hover_text(tr!("Click: shows this part of the picture"));
        let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        ui.painter().image(texture, rect, whole, Color32::WHITE);
        let zoom = self.zoom.unwrap_or(1.0);
        let seen = view / zoom;
        if let Some(p) = r.interact_pointer_pos() {
            self.origin = p - rect.min - seen / 2.0;
            self.keep_in_view(view);
        }
        if seen.x < size.x || seen.y < size.y {
            let area = Rect::from_min_size(rect.min + self.origin, seen).intersect(rect);
            for (width, color) in [(3.0, Color32::BLACK), (1.0, Color32::WHITE)] {
                ui.painter().rect_stroke(
                    area,
                    0.0,
                    Stroke::new(width, color),
                    egui::StrokeKind::Middle,
                );
            }
        }
    }

    fn palette(&mut self, ui: &mut Ui) -> EditorAction {
        let mut action = EditorAction::None;
        ui.horizontal(|ui| {
            for (i, name) in [tr!("Color 1"), tr!("Color 2")].into_iter().enumerate() {
                let (rect, r) = ui.allocate_exact_size(Vec2::new(30.0, 22.0), Sense::hover());
                ui.painter().rect_filled(rect, 3.0, c64_color(self.pens[i]));
                ui.painter().rect_stroke(
                    rect,
                    3.0,
                    Stroke::new(1.0, ui.visuals().weak_text_color()),
                    egui::StrokeKind::Outside,
                );
                r.on_hover_text(color_name(self.pens[i]));
                ui.label(name);
            }
            let hint = tr!("Exchanges colors 1 and 2 (X)");
            if tool_button(ui, Symbol::Swap, true, false, tr!("Swap"), hint).clicked() {
                self.pens.swap(0, 1);
            }
        });
        let hint = tr!(
            "Left click: color 1, right click: color 2 (keys 0-9 and A-F, with Shift for \
             color 2). Ctrl+click: replaces color 1 by this one in the whole picture"
        );
        egui::Grid::new("bitmap-palette")
            .spacing(Vec2::splat(4.0))
            .min_col_width(0.0)
            .show(ui, |ui| {
                for c in 0..16u8 {
                    let (rect, r) = ui.allocate_exact_size(Vec2::new(34.0, 26.0), Sense::click());
                    ui.painter().rect_filled(rect, 3.0, c64_color(c));
                    let used: Vec<&str> = [(0, "1"), (1, "2")]
                        .iter()
                        .filter(|(i, _)| self.pens[*i] == c)
                        .map(|(_, t)| *t)
                        .collect();
                    if !used.is_empty() {
                        let [red, green, blue, _] = c64_color(c).to_array();
                        let light = u32::from(red) * 3 + u32::from(green) * 6 + u32::from(blue);
                        let ink = if light > 1280 {
                            Color32::BLACK
                        } else {
                            Color32::WHITE
                        };
                        ui.painter().rect_stroke(
                            rect,
                            3.0,
                            Stroke::new(2.0, ui.visuals().selection.stroke.color),
                            egui::StrokeKind::Outside,
                        );
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            used.join(" "),
                            egui::FontId::proportional(13.0),
                            ink,
                        );
                    }
                    let r = r.on_hover_text(format!("{c:X} {}\n{hint}", color_name(c)));
                    if r.clicked() && ui.input(|i| i.modifiers.command) {
                        let from = self.pens[0];
                        let a = self.change(|e| e.bitmap.replace_color(from, c));
                        if !matches!(a, EditorAction::None) {
                            action = a;
                        }
                        self.pens[0] = c;
                    } else if r.clicked() {
                        self.pens[0] = c;
                    } else if r.secondary_clicked() {
                        self.pens[1] = c;
                    }
                    if c % 8 == 7 {
                        ui.end_row();
                    }
                }
            });
        ui.horizontal(|ui| {
            let mut border = self.bitmap.border;
            if color_combo(ui, "bitmap-border", tr!("Border"), &mut border) {
                action = self.change(|e| e.bitmap.border = border);
            }
            let mut background = self.bitmap.background;
            if self.bitmap.multicolor()
                && color_combo(ui, "bitmap-background", tr!("Background"), &mut background)
            {
                action = self.change(|e| e.bitmap.background = background);
            }
        });
        action
    }

    /// What is under the pointer, and the help of the mouse.
    fn information(&self, ui: &mut Ui) {
        let zoom = self.zoom.unwrap_or(1.0);
        let line = match self.hover {
            Some((x, y)) => {
                let names: Vec<String> = self
                    .bitmap
                    .cell_colors(x, y)
                    .into_iter()
                    .map(color_name)
                    .collect();
                tr!(
                    "Pixel {x}, {y} - cell {column}, {row}: {colors}",
                    x = x,
                    y = y,
                    column = x / self.bitmap.cell_width(),
                    row = y / 8,
                    colors = names.join(", ")
                )
            }
            None => String::new(),
        };
        ui.label(tr!("Zoom ×{zoom}", zoom = zoom));
        ui.label(line);
        ui.label(
            RichText::new(tr!(
                "Wheel: zoom. Middle button: move. Shift+click: take a color. Ctrl+click: \
                 change a color of the cell."
            ))
            .weak(),
        );
    }

    fn import(&mut self) -> EditorAction {
        let types = ["prg", "art", "ocp", "dd", "koa", "kla", "bin"];
        let mut new = self.bitmap.clone();
        let read = match pick_import(tr!("Import a picture"), &types) {
            None => return EditorAction::None,
            Some(Err(e)) => Err(e),
            Some(Ok(Imported::Bytes(bytes))) => new.import_bytes(&bytes),
            Some(Ok(Imported::Picture(picture))) => {
                new.import_picture(&picture);
                Ok(())
            }
        };
        match read {
            Ok(()) => match self.change(|e| e.bitmap = new) {
                EditorAction::None => EditorAction::None,
                _ => EditorAction::SaveWith(tr!("Picture imported").to_owned()),
            },
            Err(e) => EditorAction::Message(e, true),
        }
    }

    fn export_picture(&self, path: &Path) -> EditorAction {
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned());
        let (program, native) = if self.bitmap.multicolor() {
            ("Koala Painter", "koa")
        } else {
            ("Art Studio", "prg")
        };
        let mut dialog = crate::centering::file_dialog()
            .set_title(tr!("Export picture"))
            .add_filter(format!("{program} (.{native})"), &[native])
            .add_filter("PNG", &["png"])
            .set_file_name(format!("{}.{native}", stem.unwrap_or_default()));
        if let Some(dir) = path.parent() {
            dialog = dialog.set_directory(dir);
        }
        let Some(target) = dialog.save_file() else {
            return EditorAction::None;
        };
        let png = target
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png"));
        let bytes = if png {
            self.bitmap.to_png().map_err(|e| e.to_string())
        } else {
            Ok(self.bitmap.to_native())
        };
        match bytes
            .and_then(|b| crate::safe_write::write_atomic(&target, &b).map_err(|e| e.to_string()))
        {
            Ok(()) => EditorAction::Message(tr!("Exported {path}", path = target.display()), false),
            Err(e) => EditorAction::Message(
                tr!("{path}: {error}", path = target.display(), error = e),
                true,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gesture(e: &BitmapEditor, kind: GestureKind, start: Point) -> Gesture {
        Gesture {
            base: e.bitmap.clone(),
            version: e.version,
            kind,
            primary: true,
            start,
            last: start,
        }
    }

    #[test]
    fn a_shape_is_redrawn_from_its_start_and_undone_at_once() {
        let mut e = BitmapEditor::new(Bitmap::default());
        e.tool = Tool::Rectangle;
        let mut g = gesture(&e, GestureKind::Paint, (10, 10));
        e.follow(&mut g, (60, 60), false);
        assert_eq!(e.bitmap.get(60, 60), 1);
        e.follow(&mut g, (20, 14), true);
        assert_eq!(e.bitmap.get(60, 60), 0, "no trace of the larger one");
        assert_eq!(e.bitmap.get(20, 20), 1, "Shift: a square");

        assert!(matches!(e.finish(g.base), EditorAction::Save));
        e.step_history(Step::Undo);
        assert_eq!(e.bitmap, Bitmap::default());
        e.step_history(Step::Redo);
        assert_eq!(e.bitmap.get(20, 20), 1);
        assert!(matches!(e.step_history(Step::Redo), EditorAction::None));
        // Nothing changed: no undo step.
        let same = e.bitmap.clone();
        assert!(matches!(e.finish(same), EditorAction::None));
    }

    #[test]
    fn dithering_and_fill() {
        let mut e = BitmapEditor::new(Bitmap::default());
        e.pens = [5, 6];
        e.dither = Dither::Even;
        e.tool = Tool::Fill;
        let mut g = gesture(&e, GestureKind::Paint, (0, 0));
        e.follow(&mut g, (0, 0), false);
        assert_eq!((e.bitmap.get(0, 0), e.bitmap.get(1, 0)), (5, 0));
        assert!(g.kind == GestureKind::Done, "once per press");
        e.bitmap = Bitmap::default();
        e.dither_both = true;
        e.paint(&shapes::rectangle((0, 0), (7, 7), true), true);
        assert_eq!((e.bitmap.get(0, 0), e.bitmap.get(1, 0)), (5, 6));
    }

    #[test]
    fn recoloring_keeps_the_drawing() {
        let mut e = BitmapEditor::new(Bitmap::default());
        e.bitmap.paint([(3, 3, 1)], Clash::Deny);
        e.pens = [7, 0];
        let mut g = gesture(&e, GestureKind::Recolor, (0, 3));
        e.follow(&mut g, (6, 3), false);
        assert_eq!((e.bitmap.get(0, 3), e.bitmap.get(3, 3)), (7, 1));
    }

    #[test]
    fn snapped_selection_and_paste() {
        let mut e = BitmapEditor::new(Bitmap::default());
        e.snap = true;
        let mut g = gesture(&e, GestureKind::Select, (9, 3));
        e.follow(&mut g, (17, 5), false);
        let s = e.selection.unwrap();
        assert_eq!((s.x, s.y, s.w, s.h), (8, 0, 16, 8));

        e.paste(Block {
            w: 1,
            h: 1,
            cells: vec![9],
        });
        e.drop_floating();
        assert_eq!(e.bitmap.get(8, 0), 9);
        e.selection = Some(CellRect::all(16, 1));
        e.mirror(true);
        assert_eq!((e.bitmap.get(7, 0), e.bitmap.get(8, 0)), (9, 0));
    }

    #[test]
    fn zoom_keeps_the_pixel_under_the_pointer() {
        let mut e = BitmapEditor::new(Bitmap::default());
        e.zoom = Some(4.0);
        e.origin = Vec2::new(100.0, 50.0);
        let anchor = Vec2::new(200.0, 100.0);
        let under = |e: &BitmapEditor| e.origin + anchor / e.zoom.unwrap();
        let before = under(&e);
        e.zoom_by(3, anchor);
        assert!((under(&e) - before).length() < 0.01);
        e.zoom_by(-100, anchor);
        assert_eq!(e.zoom, Some(1.0));
        e.zoom_by(100, anchor);
        assert_eq!(e.zoom, Some(MAX_ZOOM));
    }

    #[test]
    fn tools_on_wide_pixels() {
        let mut e = BitmapEditor::new(Bitmap::default());
        e.selection = Some(CellRect::all(320, 200));
        assert!(matches!(
            e.change(|e| e.bitmap.set_multicolor(true)),
            EditorAction::Save
        ));
        assert_eq!(e.selection, None, "the pixels are no longer the same");
        assert_eq!(e.target(), CellRect::all(160, 200));

        e.tool = Tool::Ellipse;
        e.filled = true;
        let mut g = gesture(&e, GestureKind::Paint, (0, 0));
        e.follow(&mut g, (19, 10), true);
        let drawn = |e: &BitmapEditor| {
            let on: Vec<_> = CellRect::all(160, 200)
                .cells()
                .filter(|&(x, y)| e.bitmap.get(x, y) == 1)
                .collect();
            let right = on.iter().map(|p| p.0).max().unwrap();
            (right, on.iter().map(|p| p.1).max().unwrap())
        };
        assert_eq!(drawn(&e), (19, 38), "Shift: a circle on the screen");
        e.pen_size = 4;
        assert_eq!(e.pen(), (2, 4));

        e.snap = true;
        let mut g = gesture(&e, GestureKind::Select, (5, 3));
        e.follow(&mut g, (6, 5), false);
        let s = e.selection.unwrap();
        assert_eq!((s.x, s.y, s.w, s.h), (4, 0, 4, 8));
        e.step_history(Step::Undo);
        assert!(!e.bitmap.multicolor() && e.selection.is_none());
    }
}
