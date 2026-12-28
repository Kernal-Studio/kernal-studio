//! Sprite, font, bitmap and music editors, shown in a tab in place of the text
//! (the last two are in `bitmap_ui.rs` and `music_ui.rs`).
//!
//! Each one edits a project file (`.sprites`, `.font`, `.bitmap` or `.music`). The file is
//! saved at the end of every change (stroke released, button); if "export on
//! save" is checked, the `.asm` and `.bin` exports are rewritten at the same
//! time, ready for the next build.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use c64_i18n::{tr, tr_noop};
use egui::{
    Color32, Key, KeyboardShortcut, Modifiers, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2,
};

use crate::assets::bitmap::{self, Bitmap};
use crate::assets::font::{CHARS, CharSet, Font};
use crate::assets::music::{self, Music};
use crate::assets::pixels::Picture;
use crate::assets::sid_file::{self, SidTune};
use crate::assets::sprites::{self, Sprite, SpriteSheet};
use crate::assets::{self, export_paths, write_generated_asm};
use crate::bitmap_ui::BitmapEditor;
use crate::document::{Stamp, stamp};
use crate::icons::{Symbol, tool_arrow, tool_button, tool_menu};
use crate::music_ui::{MusicEditor, SidViewer};
use crate::pixel_tool::{Edit, PixelTool};
use crate::project::AssemblerKind;

/// Undo steps kept per editor.
const UNDO_LIMIT: usize = 100;

/// Names of the 16 colors, to translate with [`c64_i18n::translate`].
pub const COLOR_NAMES: [&str; 16] = [
    tr_noop!("black"),
    tr_noop!("white"),
    tr_noop!("red"),
    tr_noop!("cyan"),
    tr_noop!("purple"),
    tr_noop!("green"),
    tr_noop!("blue"),
    tr_noop!("yellow"),
    tr_noop!("orange"),
    tr_noop!("brown"),
    tr_noop!("light red"),
    tr_noop!("dark grey"),
    tr_noop!("grey"),
    tr_noop!("light green"),
    tr_noop!("light blue"),
    tr_noop!("light grey"),
];

pub fn c64_color(index: u8) -> Color32 {
    let [r, g, b] = c64_debug::PALETTE[(index & 15) as usize];
    Color32::from_rgb(r, g, b)
}

/// Is the file an asset edited by one of these editors?
pub fn is_asset(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()),
        Some(
            sprites::EXTENSION
                | assets::font::EXTENSION
                | bitmap::EXTENSION
                | music::EXTENSION
                | sid_file::EXTENSION
        )
    )
}

enum Editor {
    Sprites(SpriteEditor),
    Font(FontEditor),
    Bitmap(Box<BitmapEditor>),
    Music(Box<MusicEditor>),
    /// Read only: listened to, never written.
    Sid(Box<SidViewer>),
}

/// What the IDE lends to the editors.
pub struct AssetContext<'a> {
    pub chargen: Option<&'a [u8]>,
    /// The shortcuts are for the IDE, not for the C64.
    pub keyboard: bool,
    /// Where to play music; `None` without an audio output.
    pub sound: Option<&'a crate::audio::AudioSink>,
    pub sound_error: Option<&'a str>,
    pub sid_model: c64_core::sid::SidModel,
    /// Standard of the project: the music editor plays on it.
    pub video: c64_core::VideoStandard,
}

pub struct AssetEditor {
    pub path: PathBuf,
    editor: Editor,
    dirty: bool,
    /// Grows at each save, over all editors: two editors of the same file
    /// (decision 0040) know which one wrote last.
    revision: u64,
    /// The file as this editor last read or wrote it: its date and size, and
    /// a hash of its content.
    disk: Option<(Stamp, u64)>,
    /// A file to open in a tab, asked for by the editor.
    pub open: Option<PathBuf>,
    /// Assembler of the project: syntax of the exported source.
    pub assembler: AssemblerKind,
    /// Folder of the main file of the project.
    pub main_folder: Option<PathBuf>,
}

/// State of a file, to know later whether it changed.
fn disk_state(path: &Path) -> Option<(Stamp, u64)> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    // The date first: a write in between is then seen as a change.
    let stamp = stamp(path)?;
    let mut hasher = DefaultHasher::new();
    std::fs::read(path).ok()?.hash(&mut hasher);
    Some((stamp, hasher.finish()))
}

impl AssetEditor {
    /// Opens a file; an empty one (created from the file tree) is a new
    /// asset. `chargen` initializes a new font; a new music is written for
    /// `video`, the standard of the project.
    pub fn open(
        path: &Path,
        chargen: Option<&[u8]>,
        video: c64_core::VideoStandard,
    ) -> Result<Self, String> {
        let empty = std::fs::metadata(path)
            .map(|m| m.len() == 0)
            .unwrap_or(true);
        let disk = disk_state(path);
        let extension = path.extension().and_then(|e| e.to_str());
        if extension == Some(sid_file::EXTENSION) {
            let bytes = std::fs::read(path)
                .map_err(|e| tr!("{path}: {error}", path = path.display(), error = e))?;
            let tune = SidTune::parse(&bytes)
                .map_err(|e| tr!("{path}: {error}", path = path.display(), error = e))?;
            return Ok(Self {
                path: path.to_path_buf(),
                editor: Editor::Sid(Box::new(SidViewer::new(tune))),
                dirty: false,
                revision: 0,
                disk,
                open: None,
                assembler: AssemblerKind::default(),
                main_folder: None,
            });
        }
        let editor = if extension == Some(music::EXTENSION) {
            let music = if empty {
                Music {
                    standard: video,
                    ..Music::default()
                }
            } else {
                Music::load(path)?
            };
            Editor::Music(Box::new(MusicEditor::new(music)))
        } else if extension == Some(sprites::EXTENSION) {
            let sheet = if empty {
                SpriteSheet::default()
            } else {
                SpriteSheet::load(path)?
            };
            Editor::Sprites(SpriteEditor::new(sheet))
        } else if extension == Some(bitmap::EXTENSION) {
            let picture = if empty {
                Bitmap::default()
            } else {
                Bitmap::load(path)?
            };
            Editor::Bitmap(Box::new(BitmapEditor::new(picture)))
        } else {
            let font = if empty {
                let mut f = Font::default();
                if let Some(rom) = chargen {
                    f.import_chargen(rom, CharSet::Upper)?;
                }
                f
            } else {
                Font::load(path)?
            };
            Editor::Font(FontEditor::new(font))
        };
        let mut w = Self {
            path: path.to_path_buf(),
            editor,
            dirty: false,
            revision: 0,
            disk,
            open: None,
            assembler: AssemblerKind::default(),
            main_folder: None,
        };
        if empty {
            w.save()?;
        }
        Ok(w)
    }

    /// Another editor of the same file, for a second area; the file must be
    /// saved.
    pub fn duplicate(&self) -> Result<Self, String> {
        // `open` would create a missing file.
        std::fs::metadata(&self.path).map_err(|e| {
            tr!(
                "Cannot open {path}: {error}",
                path = self.path.display(),
                error = e
            )
        })?;
        let mut other = Self::open(&self.path, None, c64_core::VideoStandard::Pal)?;
        other.revision = self.revision;
        Ok(other)
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Reads the file written by another editor, unless changes remain here.
    pub fn follow(&mut self, revision: u64) -> Result<(), String> {
        if self.revision < revision && !self.dirty {
            self.reload()?;
            self.revision = revision;
        }
        Ok(())
    }

    fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Did something else than this editor write the file? Only its date and
    /// size are read while they do not change. A missing file is no change.
    pub fn changed_on_disk(&mut self) -> bool {
        let (Some((known, hash)), Some(now)) = (self.disk, stamp(&self.path)) else {
            return false;
        };
        if known == now {
            return false;
        }
        match disk_state(&self.path) {
            Some(state) if state.1 == hash => {
                self.disk = Some(state);
                false
            }
            state => state.is_some(),
        }
    }

    /// A `.sid` is only read.
    pub fn is_read_only(&self) -> bool {
        matches!(self.editor, Editor::Sid(_))
    }

    /// The editor keeps its content: the next save writes over the file.
    pub fn keep_mine(&mut self) {
        self.disk = disk_state(&self.path);
    }

    /// The content is no longer that of the file.
    pub fn set_dirty(&mut self) {
        self.dirty = !self.is_read_only();
    }

    /// Takes the file changed outside the IDE, as one step of the undo
    /// history. On an error, the editor keeps its content.
    pub fn accept_disk(&mut self) -> Result<(), String> {
        if self.is_read_only() {
            return self.reload();
        }
        let disk = disk_state(&self.path);
        self.take_step(&self.path.clone())?;
        self.disk = disk;
        self.dirty = false;
        Ok(())
    }

    /// Takes the unsaved content kept in `copy` before a crash (decision 0050), as one step of
    /// the undo history. `hash`: the file it was made from.
    pub fn recover(&mut self, copy: &Path, hash: Option<u64>) -> Result<(), String> {
        self.take_step(copy)?;
        self.set_unsaved(hash);
        Ok(())
    }

    /// The same for a file that no longer exists.
    pub fn recovered(path: &Path, copy: &Path, hash: Option<u64>) -> Result<Self, String> {
        let mut asset = Self::open(copy, None, c64_core::VideoStandard::Pal)?;
        asset.path = path.to_path_buf();
        asset.set_unsaved(hash);
        Ok(asset)
    }

    fn set_unsaved(&mut self, hash: Option<u64>) {
        // No file has this date: its content is compared.
        self.disk = hash.map(|h| ((std::time::SystemTime::UNIX_EPOCH, 0), h));
        self.set_dirty();
    }

    /// Hash of the file as last read or written.
    pub fn disk_hash(&self) -> Option<u64> {
        self.disk.map(|(_, hash)| hash)
    }

    /// Grows with each change of the content.
    pub fn version(&self) -> u64 {
        match &self.editor {
            Editor::Sprites(e) => e.version,
            Editor::Font(e) => e.version,
            Editor::Bitmap(e) => e.version,
            Editor::Music(e) => e.version,
            Editor::Sid(_) => 0,
        }
    }

    /// Writes the content to a file, nothing else.
    pub fn write_content(&self, path: &Path) -> Result<(), String> {
        match &self.editor {
            Editor::Sprites(e) => e.sheet.save(path),
            Editor::Font(e) => e.font.save(path),
            Editor::Bitmap(e) => e.bitmap.save(path),
            Editor::Music(e) => e.music.save(path),
            Editor::Sid(_) => Ok(()),
        }
    }

    /// The content of another file, as one step of the undo history.
    fn take_step(&mut self, path: &Path) -> Result<(), String> {
        match &mut self.editor {
            Editor::Sprites(e) => {
                let sheet = SpriteSheet::load(path)?;
                e.change(|e| {
                    e.current = e.current.min(sheet.sprites.len() - 1);
                    e.sheet = sheet;
                });
            }
            Editor::Font(e) => {
                let font = Font::load(path)?;
                e.change(|e| e.font = font);
            }
            Editor::Bitmap(e) => e.replace_as_step(Bitmap::load(path)?),
            Editor::Music(e) => e.replace_as_step(Music::load(path)?),
            Editor::Sid(_) => {}
        }
        Ok(())
    }

    /// Saves, then exports if the option is checked. Refused if the file was
    /// changed outside the IDE since: [`Self::accept_disk`] or
    /// [`Self::keep_mine`] first.
    pub fn save(&mut self) -> Result<Option<String>, String> {
        if !self.is_read_only() && self.changed_on_disk() {
            return Err(tr!(
                "{name} changed on disk and was not saved. Reload the file or keep the \
                 version of the editor.",
                name = self.file_name()
            ));
        }
        self.write_content(&self.path)?;
        let auto = match &self.editor {
            Editor::Sprites(e) => e.sheet.auto_export,
            Editor::Font(e) => e.font.auto_export,
            Editor::Bitmap(e) => e.bitmap.auto_export,
            Editor::Music(e) => e.music.auto_export,
            Editor::Sid(_) => false,
        };
        self.disk = disk_state(&self.path);
        self.dirty = false;
        static REVISION: AtomicU64 = AtomicU64::new(0);
        self.revision = REVISION.fetch_add(1, Ordering::Relaxed) + 1;
        if auto {
            self.export().map(Some)
        } else {
            Ok(None)
        }
    }

    /// Writes `….asm` and `….bin`; returns the message for the status bar.
    pub fn export(&self) -> Result<String, String> {
        let name = self.file_name();
        let (asm_path, bin_path) = export_paths(&self.path);
        let (asm, bin) = match &self.editor {
            Editor::Sprites(e) => (e.sheet.to_asm(&name), e.sheet.to_bin()),
            Editor::Font(e) => (e.font.to_asm(&name), e.font.to_bin()),
            Editor::Bitmap(e) => (e.bitmap.to_asm(&name), e.bitmap.to_bin()),
            Editor::Music(e) => (e.music.to_asm(&name), e.music.to_bin()?),
            Editor::Sid(_) => return Ok(String::new()),
        };
        let asm = crate::assets::source_for(self.assembler, asm);
        write_generated_asm(&asm_path, &asm)?;
        crate::assets::write_file(&bin_path, &bin)?;
        Ok(tr!("Exported {name}.asm and {name}.bin", name = name))
    }

    /// Reads the file again (after a branch switch); the undo history restarts.
    pub fn reload(&mut self) -> Result<(), String> {
        let disk = disk_state(&self.path);
        match &mut self.editor {
            Editor::Sprites(e) => {
                let current = e.current;
                *e = SpriteEditor::new(SpriteSheet::load(&self.path)?);
                e.current = current.min(e.sheet.sprites.len() - 1);
            }
            Editor::Font(e) => {
                let current = e.current;
                *e = FontEditor::new(Font::load(&self.path)?);
                e.current = current;
            }
            Editor::Bitmap(e) => e.replace(Bitmap::load(&self.path)?),
            Editor::Music(e) => **e = MusicEditor::new(Music::load(&self.path)?),
            Editor::Sid(e) => {
                e.stop();
                let bytes = std::fs::read(&self.path)
                    .map_err(|e| tr!("{path}: {error}", path = self.path.display(), error = e))?;
                **e = SidViewer::new(SidTune::parse(&bytes)?);
            }
        }
        self.disk = disk;
        self.dirty = false;
        Ok(())
    }

    /// Changes not written to the file: a name being typed, a stroke in
    /// progress, or a failed save.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Kind of file, for the status bar.
    pub fn label(&self) -> &'static str {
        match self.editor {
            Editor::Sprites(_) => tr!("Sprites"),
            Editor::Font(_) => tr!("Font"),
            Editor::Bitmap(_) => tr!("Bitmap"),
            Editor::Music(_) => tr!("Music"),
            Editor::Sid(_) => tr!("SID file"),
        }
    }

    /// The tab is not shown: a music stops, since nothing there could stop it.
    pub fn hidden(&mut self) {
        match &mut self.editor {
            Editor::Music(e) => e.stop(),
            Editor::Sid(e) => e.stop(),
            _ => {}
        }
    }

    /// Shows the editor in the tab. Returns a message for the status bar
    /// (text, is it an error?) when files were written.
    pub fn ui(&mut self, ui: &mut Ui, context: &AssetContext) -> Option<(String, bool)> {
        let title = self.file_name();
        let (asm_path, _) = export_paths(&self.path);
        let export_name = asm_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let export_name = ExportName {
            import: crate::assets::import_line(
                self.assembler,
                &asm_path,
                self.main_folder.as_deref(),
            ),
            file: export_name,
        };
        let step = context.keyboard.then(|| step_requested(ui)).flatten();
        // One scroll position and one set of widgets per file.
        let action = egui::ScrollArea::both()
            .id_salt(("asset", &self.path))
            .auto_shrink(false)
            .show(ui, |ui| match &mut self.editor {
                Editor::Sprites(e) => {
                    let before = e.version;
                    let action = e.ui(ui, &export_name, step, context.keyboard);
                    self.dirty |= e.version != before;
                    action
                }
                Editor::Font(e) => {
                    let before = e.version;
                    let action = e.ui(ui, context.chargen, &export_name, step, context.keyboard);
                    self.dirty |= e.version != before;
                    action
                }
                Editor::Bitmap(e) => {
                    let before = e.version;
                    let action = e.ui(ui, &self.path, &export_name, step, context.keyboard);
                    self.dirty |= e.version != before;
                    action
                }
                Editor::Music(e) => {
                    let before = e.version;
                    let action = e.ui(ui, context, &self.path, &export_name, step);
                    self.dirty |= e.version != before;
                    action
                }
                Editor::Sid(e) => e.ui(ui, context, &self.path),
            })
            .inner;
        match action {
            EditorAction::None => None,
            EditorAction::Save => match self.save() {
                Ok(msg) => Some((
                    msg.unwrap_or_else(|| tr!("Saved {title}", title = title)),
                    false,
                )),
                Err(e) => Some((e, true)),
            },
            EditorAction::SaveWith(note) => match self.save() {
                Ok(_) => Some((note, false)),
                Err(e) => Some((e, true)),
            },
            EditorAction::Export => match self.save().and_then(|_| self.export()) {
                Ok(msg) => Some((msg, false)),
                Err(e) => Some((e, true)),
            },
            EditorAction::Message(m, err) => Some((m, err)),
            EditorAction::Open(path) => {
                self.open = Some(path);
                None
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn sheet_mut(&mut self) -> &mut SpriteSheet {
        match &mut self.editor {
            Editor::Sprites(e) => &mut e.sheet,
            _ => panic!("not a sprite sheet"),
        }
    }

    #[cfg(test)]
    pub(crate) fn font_mut(&mut self) -> &mut Font {
        match &mut self.editor {
            Editor::Font(e) => &mut e.font,
            _ => panic!("not a font"),
        }
    }

    #[cfg(test)]
    pub(crate) fn bitmap_mut(&mut self) -> &mut Bitmap {
        match &mut self.editor {
            Editor::Bitmap(e) => &mut e.bitmap,
            _ => panic!("not a bitmap"),
        }
    }

    #[cfg(test)]
    pub(crate) fn music_mut(&mut self) -> &mut Music {
        match &mut self.editor {
            Editor::Music(e) => &mut e.music,
            _ => panic!("not a music"),
        }
    }
}

pub enum EditorAction {
    None,
    /// A change is finished: save.
    Save,
    /// Save, then show this message instead of the saving one.
    SaveWith(String),
    /// Save and export.
    Export,
    Message(String, bool),
    /// Open a file in a tab.
    Open(PathBuf),
}

// --------------------------------------------------------------------------
// Shared elements

/// Choice of one of the 16 colors; returns true if it changed.
pub(crate) fn color_combo(ui: &mut Ui, id: &str, label: &str, value: &mut u8) -> bool {
    let before = *value;
    ui.label(label);
    egui::ComboBox::from_id_salt(id)
        .width(110.0)
        .selected_text(swatch_text(ui, *value))
        .show_ui(ui, |ui| {
            for c in 0..16u8 {
                let text = swatch_text(ui, c);
                ui.selectable_value(value, c, text);
            }
        });
    *value != before
}

/// Name of a color in the language of the interface.
pub(crate) fn color_name(c: u8) -> String {
    c64_i18n::translate(COLOR_NAMES[(c & 15) as usize]).to_string()
}

/// Swatch in the color, then number and name in the text color (readable
/// even for dark colors).
fn swatch_text(ui: &Ui, c: u8) -> (egui::Image<'static>, String) {
    let swatch = crate::icons::symbol_image(ui, crate::icons::Symbol::Square, c64_color(c));
    let text = format!("{c:>2} {}", c64_i18n::translate(COLOR_NAMES[c as usize]));
    (swatch, text)
}

/// A color source of the pixels in a tool row: a swatch to paint with it
/// (`painted`: it is the current one), and an arrow to change its color.
/// Returns (clicked, color changed).
fn color_source(
    ui: &mut Ui,
    shown: Color32,
    name: &str,
    hint: &str,
    painted: bool,
    value: &mut u8,
) -> (bool, bool) {
    let before = *value;
    // One allocation, so that a wrapped row never parts the arrow from its swatch.
    let size = Vec2::new(44.0, ui.spacing().interact_size.y);
    let (whole, r) = ui.allocate_exact_size(size, Sense::hover());
    let (left, right) = whole.split_left_right_at_x(whole.min.x + 28.0);
    let rect = Rect::from_center_size(left.center(), Vec2::new(26.0, 20.0));
    let r = ui.interact(rect, r.id.with("swatch"), Sense::click());
    ui.painter().rect_filled(rect, 3.0, shown);
    let stroke = if painted {
        Stroke::new(3.0, ui.visuals().selection.stroke.color)
    } else {
        Stroke::new(1.0, ui.visuals().weak_text_color())
    };
    ui.painter()
        .rect_stroke(rect, 3.0, stroke, egui::StrokeKind::Outside);
    let title = tr!("{name}: {color}", name = name, color = color_name(before));
    let r = r.on_hover_ui(|ui| {
        ui.strong(title);
        ui.label(tr!(
            "Click: paint with this color. Right click on the grid: background"
        ));
        if !hint.is_empty() {
            ui.label(hint);
        }
    });
    let mut place = ui.new_child(egui::UiBuilder::new().max_rect(right));
    let arrow = tool_arrow(&mut place, &tr!("Change the color: {name}", name = name));
    crate::theme::drop_down(&arrow, |ui| {
        for c in 0..16u8 {
            let text = swatch_text(ui, c);
            ui.selectable_value(value, c, text);
        }
    });
    (r.clicked(), *value != before)
}

/// Spacing of a row of picture buttons ([`tool_button`]).
pub(crate) fn tool_spacing(ui: &mut Ui) {
    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
}

/// Buttons that change the pixels in place, shared by the sprite and font
/// editors.
#[derive(Clone, Copy)]
enum Transform {
    Invert,
    MirrorH,
    MirrorV,
    Shift(i32, i32),
}

fn transform_buttons(ui: &mut Ui) -> Option<Transform> {
    let shift = tr!("Shift");
    let buttons = [
        (Symbol::Invert, tr!("Invert"), "", Transform::Invert),
        (
            Symbol::MirrorH,
            tr!("Mirror"),
            tr!("Swap left and right"),
            Transform::MirrorH,
        ),
        (
            Symbol::MirrorV,
            tr!("Mirror"),
            tr!("Swap top and bottom"),
            Transform::MirrorV,
        ),
        (Symbol::ArrowLeft, shift, "", Transform::Shift(-1, 0)),
        (Symbol::ArrowRight, shift, "", Transform::Shift(1, 0)),
        (Symbol::ArrowUp, shift, "", Transform::Shift(0, -1)),
        (Symbol::ArrowDown, shift, "", Transform::Shift(0, 1)),
    ];
    let mut chosen = None;
    for (symbol, name, hint, transform) in buttons {
        if tool_button(ui, symbol, true, false, name, hint).clicked() {
            chosen = Some(transform);
        }
    }
    chosen
}

/// Grid of pixels to edit. `color` gives the color of each cell; returns
/// the hovered cell and the pressed button (true: primary) during a stroke,
/// and whether the stroke just ended.
struct Grid {
    cols: usize,
    rows: usize,
    cell: Vec2,
    /// Stronger separator lines every `major` columns.
    major: usize,
}

pub(crate) struct GridInput {
    /// Cells to paint since the previous frame (the stroke stays continuous
    /// even when the mouse moves fast), and the button (true: primary).
    pub paint: Vec<(usize, usize)>,
    pub primary: bool,
    pub started: bool,
    pub released: bool,
    pub hover: Option<(usize, usize)>,
    /// While a button is down: the cell pressed first and the cell under
    /// the pointer, kept inside the grid.
    pub drag: Option<((usize, usize), (usize, usize))>,
    /// A click (press and release without moving), primary or secondary.
    pub clicked: bool,
    pub secondary_clicked: bool,
    /// Where the grid is drawn, and the size of a cell.
    pub rect: Rect,
    pub cell: Vec2,
}

impl Grid {
    fn show(&self, ui: &mut Ui, color: impl Fn(usize, usize) -> Color32) -> GridInput {
        let size = Vec2::new(
            self.cell.x * self.cols as f32,
            self.cell.y * self.rows as f32,
        );
        let (rect, r) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let painter = ui.painter_at(rect.expand(1.0));
        for y in 0..self.rows {
            for x in 0..self.cols {
                let min = rect.min + Vec2::new(x as f32 * self.cell.x, y as f32 * self.cell.y);
                painter.rect_filled(Rect::from_min_size(min, self.cell), 0.0, color(x, y));
            }
        }
        let thin = Stroke::new(1.0, Color32::from_white_alpha(22));
        let thick = Stroke::new(1.0, Color32::from_white_alpha(90));
        for x in 0..=self.cols {
            let px = rect.min.x + x as f32 * self.cell.x;
            let s = if x % self.major == 0 { thick } else { thin };
            painter.line_segment([Pos2::new(px, rect.min.y), Pos2::new(px, rect.max.y)], s);
        }
        for y in 0..=self.rows {
            let py = rect.min.y + y as f32 * self.cell.y;
            painter.line_segment([Pos2::new(rect.min.x, py), Pos2::new(rect.max.x, py)], thin);
        }
        let cell_at = |p: Pos2| {
            let v = p - rect.min;
            let (x, y) = ((v.x / self.cell.x) as isize, (v.y / self.cell.y) as isize);
            (x >= 0 && y >= 0 && (x as usize) < self.cols && (y as usize) < self.rows)
                .then_some((x as usize, y as usize))
        };
        let hover = r.hover_pos().and_then(cell_at);
        let (primary, secondary) =
            ui.input(|i| (i.pointer.primary_down(), i.pointer.secondary_down()));
        let down = r.is_pointer_button_down_on() && (primary || secondary);
        let started = ui.input(|i| i.pointer.any_pressed()) && r.is_pointer_button_down_on();
        let last_id = r.id.with("last-cell");
        let mut paint = Vec::new();
        if down && let Some(cell) = r.interact_pointer_pos().and_then(cell_at) {
            // First instant of the stroke: from the press point (the press and a
            // move can arrive in the same frame).
            let last: Option<(usize, usize)> = if started {
                ui.input(|i| i.pointer.press_origin()).and_then(cell_at)
            } else {
                ui.data(|d| d.get_temp(last_id))
            };
            paint = line_cells(last.unwrap_or(cell), cell);
            ui.data_mut(|d| d.insert_temp(last_id, cell));
        }
        let released = r.drag_stopped() || r.clicked() || r.secondary_clicked();
        let clamp = |p: Pos2| {
            let v = p - rect.min;
            (
                ((v.x / self.cell.x).max(0.0) as usize).min(self.cols - 1),
                ((v.y / self.cell.y).max(0.0) as usize).min(self.rows - 1),
            )
        };
        let drag = if down {
            let origin = ui.input(|i| i.pointer.press_origin()).map(clamp);
            origin.zip(r.interact_pointer_pos().map(clamp))
        } else {
            None
        };
        GridInput {
            paint,
            primary,
            started,
            released,
            hover,
            drag,
            clicked: r.clicked(),
            secondary_clicked: r.secondary_clicked(),
            rect,
            cell: self.cell,
        }
    }
}

/// Cells of a segment, ends included (Bresenham's algorithm).
fn line_cells(from: (usize, usize), to: (usize, usize)) -> Vec<(usize, usize)> {
    let (mut x, mut y) = (from.0 as i64, from.1 as i64);
    let (x1, y1) = (to.0 as i64, to.1 as i64);
    let (dx, dy) = ((x1 - x).abs(), -(y1 - y).abs());
    let (sx, sy) = ((x1 - x).signum(), (y1 - y).signum());
    let mut err = dx + dy;
    let mut out = vec![(x as usize, y as usize)];
    while (x, y) != (x1, y1) {
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
        out.push((x as usize, y as usize));
    }
    out
}

/// Undo and redo history: complete states.
pub struct Undo<T> {
    done: Vec<T>,
    /// Steps undone, the last one first to come back.
    undone: Vec<T>,
}

impl<T: Clone + PartialEq> Undo<T> {
    pub fn new() -> Self {
        Self {
            done: Vec::new(),
            undone: Vec::new(),
        }
    }

    /// Keeps the state before a change, which takes the place of what was
    /// undone.
    pub fn push(&mut self, state: &T) {
        self.undone.clear();
        self.done.push(state.clone());
        if self.done.len() > UNDO_LIMIT {
            self.done.remove(0);
        }
    }

    /// A change too small to be a step: what was undone would bring back the
    /// state without it.
    pub fn forget_undone(&mut self) {
        self.undone.clear();
    }

    pub fn can(&self, step: Step) -> bool {
        match step {
            Step::Undo => !self.done.is_empty(),
            Step::Redo => !self.undone.is_empty(),
        }
    }

    /// Replaces `current` by the state before or after it. False if there is
    /// none.
    pub fn step(&mut self, step: Step, current: &mut T) -> bool {
        let (from, to) = match step {
            Step::Undo => (&mut self.done, &mut self.undone),
            Step::Redo => (&mut self.undone, &mut self.done),
        };
        // A state that changes nothing would look like a dead key.
        while let Some(state) = from.pop() {
            if state != *current {
                to.push(std::mem::replace(current, state));
                return true;
            }
        }
        false
    }
}

/// A move in the history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Undo,
    Redo,
}

const SC_UNDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
const SC_REDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Y);
const SC_REDO_SHIFT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z);

/// Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z, unless a text field has the keyboard: it
/// has its own history.
fn step_requested(ui: &Ui) -> Option<Step> {
    if ui.ctx().egui_wants_keyboard_input() {
        return None;
    }
    ui.input_mut(|i| {
        // Before Ctrl+Z, which would take Ctrl+Shift+Z.
        if i.consume_shortcut(&SC_REDO_SHIFT) || i.consume_shortcut(&SC_REDO) {
            Some(Step::Redo)
        } else {
            i.consume_shortcut(&SC_UNDO).then_some(Step::Undo)
        }
    })
}

/// Undo and redo in the tool row of an editor.
pub fn history_buttons<T: Clone + PartialEq>(ui: &mut Ui, history: &Undo<T>) -> Option<Step> {
    let mut clicked = None;
    for (step, symbol, name, shortcut) in [
        (Step::Undo, Symbol::Undo, tr!("Undo"), &SC_UNDO),
        (Step::Redo, Symbol::Refresh, tr!("Redo"), &SC_REDO),
    ] {
        let hint = crate::menu::shortcut_text(ui.ctx(), shortcut);
        if tool_button(ui, symbol, history.can(step), false, name, &hint).clicked() {
            clicked = Some(step);
        }
    }
    clicked
}

/// Applies a change of the pixel tool through `set`, inside a grid of
/// `w` × `h` cells.
fn apply_edit(edit: Edit, w: usize, h: usize, mut set: impl FnMut(usize, usize, u8)) {
    match edit {
        Edit::Clear(rect) => rect.cells().for_each(|(x, y)| set(x, y, 0)),
        Edit::Drop(block, at) => block.placed(at, w, h).for_each(|(x, y, v)| set(x, y, v)),
    }
}

/// What an import file holds.
pub(crate) enum Imported {
    Bytes(Vec<u8>),
    Picture(Picture),
}

/// Asks for a file to import (raw bytes or PNG) and reads it.
pub(crate) fn pick_import(title: &str, binary: &[&str]) -> Option<Result<Imported, String>> {
    let mut all = binary.to_vec();
    all.push("png");
    let path = crate::centering::file_dialog()
        .set_title(title)
        .add_filter(tr!("Bytes or PNG picture"), &all)
        .pick_file()?;
    let png = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    Some(if png {
        Picture::read_png(&path).map(Imported::Picture)
    } else {
        std::fs::read(&path)
            .map(Imported::Bytes)
            .map_err(|e| tr!("{path}: {error}", path = path.display(), error = e))
    })
}

/// Name of the exported source, and the line that uses it in another.
pub(crate) struct ExportName {
    file: String,
    import: String,
}

/// End of a tool row: export on save, export now, line to import.
pub(crate) fn export_tools(ui: &mut Ui, auto: &mut bool, export_name: &ExportName) -> EditorAction {
    let mut action = EditorAction::None;
    let hint = tr!(
        "Updates {name} and the .bin file on every change",
        name = export_name.file
    );
    let name = tr!("Export on save");
    if tool_button(ui, Symbol::ExportAuto, true, *auto, name, &hint).clicked() {
        *auto = !*auto;
        action = EditorAction::Save;
    }
    let hint = tr!(
        "{name} (assembly source) and .bin (binary data)",
        name = export_name.file
    );
    let name = tr!("Export .asm and .bin");
    if tool_button(ui, Symbol::Export, true, false, name, &hint).clicked() {
        action = EditorAction::Export;
    }
    let line = &export_name.import;
    let hint = format!(
        "{line}\n{}",
        tr!("Line to add to a source file to use the export")
    );
    let name = tr!("Copy the import line");
    if tool_button(ui, Symbol::ImportLine, true, false, name, &hint).clicked() {
        action = EditorAction::Message(tr!("Copied: {line}", line = line), false);
        ui.ctx().copy_text(line.clone());
    }
    action
}

// --------------------------------------------------------------------------
// Sprite editor

/// Width of the sprites side by side, next to the grid.
const PREVIEW_WIDTH: f32 = (6 * (sprites::WIDTH + 4) * 2) as f32;

struct SpriteEditor {
    sheet: SpriteSheet,
    current: usize,
    /// Color source painted with the primary button (0 to 3).
    source: u8,
    undo: Undo<SpriteSheet>,
    /// The stroke in progress is in the history: from its first change.
    stroke_kept: bool,
    preview: Option<egui::TextureHandle>,
    preview_version: u64,
    version: u64,
    tool: PixelTool,
    /// Time the animation started, while it plays.
    playing: Option<f64>,
}

impl SpriteEditor {
    fn new(sheet: SpriteSheet) -> Self {
        Self {
            sheet,
            current: 0,
            source: 1,
            undo: Undo::new(),
            stroke_kept: false,
            preview: None,
            preview_version: u64::MAX,
            version: 0,
            tool: PixelTool::default(),
            playing: None,
        }
    }

    fn source_color(&self, sprite: &Sprite, source: u8) -> Color32 {
        c64_color(match source {
            0 => self.sheet.background,
            1 => sprite.color,
            2 => self.sheet.multicolor1,
            _ => self.sheet.multicolor2,
        })
    }

    /// One-off change: state kept for undo, then save.
    fn change(&mut self, f: impl FnOnce(&mut Self)) -> EditorAction {
        self.undo.push(&self.sheet);
        f(self);
        self.version += 1;
        EditorAction::Save
    }

    fn ui(
        &mut self,
        ui: &mut Ui,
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
        self.current = self.current.min(self.sheet.sprites.len() - 1);

        ui.horizontal_wrapped(|ui| {
            tool_spacing(ui);
            set(self.tool_row(ui, export_name, keyboard), &mut action);
        });
        ui.add_space(4.0);

        let sprite = self.sheet.sprites[self.current].clone();
        let multicolor = sprite.multicolor;
        let (w, h) = (sprite.width(), sprites::HEIGHT);

        ui.horizontal_top(|ui| {
            // The grid takes the room left by the previews and the bytes.
            let room = ui.available_size() - Vec2::new(PREVIEW_WIDTH + 16.0, 40.0);
            let high = (room.y / h as f32)
                .min(room.x / sprites::WIDTH as f32 * 8.0 / 7.0)
                .floor()
                .clamp(16.0, 40.0);
            let wide = (high * 7.0 / 8.0).round();
            let grid = Grid {
                cols: w,
                rows: h,
                cell: Vec2::new(if multicolor { wide * 2.0 } else { wide }, high),
                major: if multicolor { 4 } else { 8 },
            };
            let input = grid.show(ui, |x, y| {
                let source = self.tool.floating_at(x, y).unwrap_or(sprite.get(x, y));
                self.source_color(&sprite, source)
            });
            if self.tool.painting() {
                if input.started {
                    self.stroke_kept = false;
                }
                let value = if input.primary { self.source } else { 0 };
                for &(x, y) in &input.paint {
                    if self.sheet.sprites[self.current].get(x, y) != value {
                        if !std::mem::replace(&mut self.stroke_kept, true) {
                            self.undo.push(&self.sheet);
                        }
                        self.sheet.sprites[self.current].set(x, y, value);
                        self.version += 1;
                    }
                }
                if input.released {
                    set(EditorAction::Save, &mut action);
                }
            }
            if let Some(edit) = self.tool.grid(ui, &input) {
                let a = self.change(|e| {
                    let s = &mut e.sheet.sprites[e.current];
                    apply_edit(edit, w, h, |x, y, v| s.set(x, y, v));
                });
                set(a, &mut action);
            }

            ui.vertical(|ui| {
                set(self.preview_box(ui, input.hover), &mut action);
                ui.add_space(4.0);
                ui.label(RichText::new(tr!("All the sprites (actual size ×2)")).strong());
                if let Some(i) = self.preview_strip(ui) {
                    self.current = i;
                }
            });
        });

        egui::CollapsingHeader::new(tr!("Sprite bytes"))
            .id_salt("sprite-bytes")
            .default_open(false)
            .show(ui, |ui| {
                let text = assets::byte_lines(&sprite.bytes64(), 3, "").join("\n");
                if tool_button(ui, Symbol::Copy, true, false, tr!("Copy"), "").clicked() {
                    ui.ctx().copy_text(text.clone());
                    set(
                        EditorAction::Message(tr!("Bytes copied.").into(), false),
                        &mut action,
                    );
                }
                ui.label(RichText::new(text).monospace().small());
            });
        action
    }

    /// Every command of the editor, as pictures: the grid keeps the room.
    fn tool_row(&mut self, ui: &mut Ui, export_name: &ExportName, keyboard: bool) -> EditorAction {
        let mut action = EditorAction::None;
        let set = |a: EditorAction, action: &mut EditorAction| {
            if !matches!(a, EditorAction::None) {
                *action = a;
            }
        };

        // Sprite choice.
        let n = self.sheet.sprites.len();
        let name = tr!("Previous sprite");
        if tool_button(ui, Symbol::Previous, self.current > 0, false, name, "").clicked() {
            self.current -= 1;
        }
        ui.label(format!("{} / {n}", self.current + 1))
            .on_hover_text(tr!(
                "Sprite {index} / {count}",
                index = self.current + 1,
                count = n
            ));
        let name = tr!("Next sprite");
        if tool_button(ui, Symbol::Next, self.current + 1 < n, false, name, "").clicked() {
            self.current += 1;
        }
        let mut name = self.sheet.sprites[self.current].name.clone();
        let r = ui
            .add(egui::TextEdit::singleline(&mut name).desired_width(100.0))
            .on_hover_text(tr!("Name"));
        if r.changed() {
            self.sheet.sprites[self.current].name = name;
            self.undo.forget_undone();
            self.version += 1;
        }
        if r.lost_focus() {
            set(EditorAction::Save, &mut action);
        }
        if tool_button(ui, Symbol::Plus, true, false, tr!("Add"), "").clicked() {
            let a = self.change(|e| {
                let name = format!("sprite{}", e.sheet.sprites.len());
                let mut s = Sprite::new(&name);
                s.multicolor = e.sheet.sprites[e.current].multicolor;
                e.sheet.sprites.insert(e.current + 1, s);
                e.current += 1;
            });
            set(a, &mut action);
        }
        if tool_button(ui, Symbol::Duplicate, true, false, tr!("Duplicate"), "").clicked() {
            let a = self.change(|e| {
                let mut s = e.sheet.sprites[e.current].clone();
                s.name.push_str(tr!("_copy"));
                e.sheet.sprites.insert(e.current + 1, s);
                e.current += 1;
            });
            set(a, &mut action);
        }
        // Not `n`: a button above may have added one.
        let several = self.sheet.sprites.len() > 1;
        if tool_button(ui, Symbol::Trash, several, false, tr!("Remove"), "").clicked() {
            let a = self.change(|e| {
                e.sheet.sprites.remove(e.current);
                e.current = e.current.min(e.sheet.sprites.len() - 1);
            });
            set(a, &mut action);
        }
        ui.separator();

        // Colors and mode.
        let mut sheet = self.sheet.clone();
        let cur = self.current;
        let mut changed = false;
        let multicolor = sheet.sprites[cur].multicolor;
        let hint = tr!("Double-width pixels, 4 colors ($D01C)");
        let name = tr!("Multicolor");
        if tool_button(ui, Symbol::Multicolor, true, multicolor, name, hint).clicked() {
            sheet.sprites[cur].multicolor = !multicolor;
            changed = true;
        }
        if !multicolor && self.source > 1 {
            self.source = 1;
        }
        let sources = [
            tr!("Background"),
            tr!("Sprite"),
            tr!("Multi 1"),
            tr!("Multi 2"),
        ];
        let shown = if multicolor { 4 } else { 2 };
        for (s, name) in (0u8..).zip(sources).take(shown) {
            let color = self.source_color(&self.sheet.sprites[cur], s);
            let value = match s {
                0 => &mut sheet.background,
                1 => &mut sheet.sprites[cur].color,
                2 => &mut sheet.multicolor1,
                _ => &mut sheet.multicolor2,
            };
            let (clicked, new) = color_source(ui, color, name, "", self.source == s, value);
            if clicked {
                self.source = s;
            }
            changed |= new;
        }
        if changed {
            let a = self.change(|e| e.sheet = sheet);
            set(a, &mut action);
        }
        ui.separator();

        let sprite = self.sheet.sprites[self.current].clone();
        let (w, h) = (sprite.width(), sprites::HEIGHT);
        if let Some(edit) = self
            .tool
            .controls(ui, keyboard, (w, h), |x, y| sprite.get(x, y))
        {
            let a = self.change(|e| {
                let s = &mut e.sheet.sprites[e.current];
                apply_edit(edit, w, h, |x, y, v| s.set(x, y, v));
            });
            set(a, &mut action);
        }
        ui.separator();
        if let Some(t) = transform_buttons(ui) {
            let a = self.change(|e| {
                let s = &mut e.sheet.sprites[e.current];
                match t {
                    Transform::Invert => s.invert(),
                    Transform::MirrorH => s.flip_horizontal(),
                    Transform::MirrorV => s.flip_vertical(),
                    Transform::Shift(x, y) => s.shift(x, y),
                }
            });
            set(a, &mut action);
        }
        ui.separator();
        if let Some(step) = history_buttons(ui, &self.undo) {
            set(self.step_history(step), &mut action);
        }
        ui.separator();
        let hint = tr!(
            "Sprites from a .bin file (64 or 63 bytes each) or a PNG picture cut \
             into 24×21 cells, added after this one"
        );
        if tool_button(ui, Symbol::Import, true, false, tr!("Import…"), hint).clicked() {
            set(self.import(), &mut action);
        }
        set(
            export_tools(ui, &mut self.sheet.auto_export, export_name),
            &mut action,
        );
        action
    }

    /// Sprites read from a file, inserted after the current one.
    fn import(&mut self) -> EditorAction {
        let Some(read) = pick_import(tr!("Import sprites"), &["bin", "raw", "spr"]) else {
            return EditorAction::None;
        };
        let like = self.sheet.sprites[self.current].clone();
        let sprites = read.and_then(|imported| match imported {
            Imported::Bytes(bytes) => SpriteSheet::sprites_from_bin(&bytes, &like),
            Imported::Picture(p) => self.sheet.sprites_from_picture(&p, &like),
        });
        match sprites {
            Ok(list) if list.is_empty() => EditorAction::Message(
                tr!("The picture has no sprite: every cell is empty.").into(),
                true,
            ),
            Ok(list) => {
                let count = list.len();
                self.change(|e| {
                    let base = e.sheet.sprites.len();
                    for (i, mut s) in list.into_iter().enumerate() {
                        s.name = format!("sprite{}", base + i);
                        e.sheet.sprites.insert(e.current + 1 + i, s);
                    }
                    e.current += 1;
                });
                EditorAction::SaveWith(tr!("Imported {count} sprite(s)", count = count))
            }
            Err(e) => EditorAction::Message(e, true),
        }
    }

    /// The current sprite, or the animation, at its proportions on the
    /// C64 (scale 2), with the expansion options and the pixel under the
    /// pointer (`hover`).
    fn preview_box(&mut self, ui: &mut Ui, hover: Option<(usize, usize)>) -> EditorAction {
        let mut action = EditorAction::None;
        let n = self.sheet.sprites.len();
        let mut changed = false;
        ui.horizontal(|ui| {
            tool_spacing(ui);
            for (on, symbol, name, hint) in [
                (
                    &mut self.sheet.expand_x,
                    Symbol::ExpandH,
                    tr!("Double width"),
                    tr!("$D01D: preview only, not exported"),
                ),
                (
                    &mut self.sheet.expand_y,
                    Symbol::ExpandV,
                    tr!("Double height"),
                    tr!("$D017: preview only, not exported"),
                ),
            ] {
                if tool_button(ui, symbol, true, *on, name, hint).clicked() {
                    *on = !*on;
                    changed = true;
                }
            }
            ui.separator();
            let playing = self.playing.is_some();
            let (symbol, label) = if playing {
                (Symbol::Stop, tr!("Stop"))
            } else {
                (Symbol::Play, tr!("Play"))
            };
            if tool_button(ui, symbol, true, playing, label, tr!("Animation")).clicked() {
                self.playing = if playing {
                    None
                } else {
                    Some(ui.input(|i| i.time))
                };
            }
            let anim = &mut self.sheet.animation;
            let mut first = anim.first.min(n - 1) + 1;
            let mut last = anim.last.min(n - 1) + 1;
            let mut frames = anim.frames.max(1);
            let r1 = ui
                .add(egui::DragValue::new(&mut first).range(1..=n).speed(0.1))
                .on_hover_text(tr!("First sprite of the animation"));
            ui.label("–");
            let r2 = ui
                .add(egui::DragValue::new(&mut last).range(1..=n).speed(0.1))
                .on_hover_text(tr!("Last sprite of the animation"));
            ui.add_space(4.0);
            let r3 = ui
                .add(egui::DragValue::new(&mut frames).range(1..=250).speed(0.2))
                .on_hover_text(tr!("Display time of each sprite, in frames (1/50 s)"));
            ui.label(tr!("frames"));
            let new = sprites::Animation {
                first: first - 1,
                last: last - 1,
                frames,
            };
            if new != *anim {
                *anim = new;
                self.undo.forget_undone();
                self.version += 1;
            }
            if [&r1, &r2, &r3]
                .iter()
                .any(|r| r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged()))
            {
                action = EditorAction::Save;
            }
        });
        if changed {
            self.undo.forget_undone();
            self.version += 1;
            action = EditorAction::Save;
        }

        let index = match self.playing {
            Some(start) => {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(20));
                let frame = ((ui.input(|i| i.time) - start) * 50.0) as u64;
                self.sheet.animation.sprite_at(frame, n)
            }
            None => self.current,
        };
        let sprite = &self.sheet.sprites[index];
        let scale = Vec2::new(
            if self.sheet.expand_x { 4.0 } else { 2.0 },
            if self.sheet.expand_y { 4.0 } else { 2.0 },
        );
        let box_size = Vec2::new(sprites::WIDTH as f32 * 4.0, sprites::HEIGHT as f32 * 4.0);
        let playing = self.playing.is_some();
        let rect = ui
            .horizontal_top(|ui| {
                let (rect, _) = ui.allocate_exact_size(box_size + Vec2::splat(8.0), Sense::hover());
                ui.vertical(|ui| {
                    if playing {
                        let text = tr!("Sprite {index}", index = index + 1);
                        ui.label(RichText::new(text).small().weak());
                    }
                    if let Some((x, y)) = hover {
                        ui.label(RichText::new(format!("x {x}, y {y}")).small().weak());
                    }
                });
                rect
            })
            .inner;
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, c64_color(self.sheet.background));
        let origin = rect.min + Vec2::splat(4.0);
        let px = if sprite.multicolor { 2.0 } else { 1.0 };
        for y in 0..sprites::HEIGHT {
            for x in 0..sprite.width() {
                let source = sprite.get(x, y);
                if source != 0 {
                    let min = origin + Vec2::new(x as f32 * px * scale.x, y as f32 * scale.y);
                    painter.rect_filled(
                        Rect::from_min_size(min, Vec2::new(px * scale.x, scale.y)),
                        0.0,
                        self.source_color(sprite, source),
                    );
                }
            }
        }
        action
    }

    fn step_history(&mut self, step: Step) -> EditorAction {
        if !self.undo.step(step, &mut self.sheet) {
            return EditorAction::None;
        }
        // The sprite shown may not exist in the other state.
        self.current = self.current.min(self.sheet.sprites.len() - 1);
        self.version += 1;
        EditorAction::Save
    }

    /// All the sprites side by side, at scale 2; returns the clicked one.
    fn preview_strip(&mut self, ui: &mut Ui) -> Option<usize> {
        const GAP: usize = 4;
        let n = self.sheet.sprites.len();
        let per_row = 6;
        let rows = n.div_ceil(per_row);
        let w = per_row * (sprites::WIDTH + GAP);
        let h = rows * (sprites::HEIGHT + GAP);
        if self.preview_version != self.version || self.preview.is_none() {
            let mut pixels = vec![ui.visuals().extreme_bg_color; w * h];
            for (i, s) in self.sheet.sprites.iter().enumerate() {
                let (ox, oy) = (
                    (i % per_row) * (sprites::WIDTH + GAP),
                    (i / per_row) * (sprites::HEIGHT + GAP),
                );
                for y in 0..sprites::HEIGHT {
                    for x in 0..sprites::WIDTH {
                        let px = if s.multicolor { x / 2 } else { x };
                        pixels[(oy + y) * w + ox + x] = self.source_color(s, s.get(px, y));
                    }
                }
            }
            let image = egui::ColorImage::new([w, h], pixels);
            match &mut self.preview {
                Some(t) => t.set(image, egui::TextureOptions::NEAREST),
                None => {
                    self.preview = Some(ui.ctx().load_texture(
                        "sprite-preview",
                        image,
                        egui::TextureOptions::NEAREST,
                    ))
                }
            }
            self.preview_version = self.version;
        }
        let tex = self.preview.as_ref()?;
        let size = Vec2::new(w as f32, h as f32) * 2.0;
        let r = ui.add(egui::Image::new((tex.id(), size)).sense(Sense::click()));
        let rect = r.rect;
        ui.painter().rect_stroke(
            Rect::from_min_size(
                rect.min
                    + Vec2::new(
                        ((self.current % per_row) * (sprites::WIDTH + GAP)) as f32,
                        ((self.current / per_row) * (sprites::HEIGHT + GAP)) as f32,
                    ) * 2.0,
                Vec2::new(sprites::WIDTH as f32, sprites::HEIGHT as f32) * 2.0,
            ),
            0.0,
            Stroke::new(1.5, ui.visuals().selection.stroke.color),
            egui::StrokeKind::Outside,
        );
        let p = r.interact_pointer_pos().filter(|_| r.clicked())?;
        let v = (p - rect.min) / 2.0;
        let i = (v.y as usize / (sprites::HEIGHT + GAP)) * per_row
            + v.x as usize / (sprites::WIDTH + GAP);
        (i < n).then_some(i)
    }
}

// --------------------------------------------------------------------------
// Font editor

struct FontEditor {
    font: Font,
    current: u8,
    /// Color source painted with the primary button (0 to 3).
    source: u8,
    tool: PixelTool,
    undo: Undo<Font>,
    /// The stroke in progress is in the history: from its first change.
    stroke_kept: bool,
    table: Option<egui::TextureHandle>,
    table_version: u64,
    version: u64,
    preview_text: String,
    /// CHARGEN import waiting for confirmation.
    confirm_import: Option<CharSet>,
}

impl FontEditor {
    fn new(font: Font) -> Self {
        Self {
            font,
            current: 1,
            source: 1,
            tool: PixelTool::default(),
            undo: Undo::new(),
            stroke_kept: false,
            table: None,
            table_version: u64::MAX,
            version: 0,
            preview_text: "HELLO WORLD 0123".into(),
            confirm_import: None,
        }
    }

    fn change(&mut self, f: impl FnOnce(&mut Self)) -> EditorAction {
        self.undo.push(&self.font);
        f(self);
        self.version += 1;
        EditorAction::Save
    }

    fn step_history(&mut self, step: Step) -> EditorAction {
        if !self.undo.step(step, &mut self.font) {
            return EditorAction::None;
        }
        self.current = self.current.min((self.font.len() - 1) as u8);
        self.version += 1;
        EditorAction::Save
    }

    fn ui(
        &mut self,
        ui: &mut Ui,
        chargen: Option<&[u8]>,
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
        let len = self.font.len();
        self.current = self.current.min((len - 1) as u8);

        ui.horizontal_wrapped(|ui| {
            tool_spacing(ui);
            let a = self.tool_row(ui, chargen.is_some(), export_name, keyboard);
            set(a, &mut action);
        });
        if let (Some(kind), Some(rom)) = (self.confirm_import, chargen) {
            ui.horizontal(|ui| {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    tr!("Replace the characters with those of the ROM?"),
                );
                if ui.button(tr!("Replace")).clicked() {
                    self.confirm_import = None;
                    self.undo.push(&self.font);
                    match self.font.import_chargen(rom, kind) {
                        Ok(()) => {
                            self.version += 1;
                            set(EditorAction::Save, &mut action);
                        }
                        Err(e) => set(EditorAction::Message(e, true), &mut action),
                    }
                }
                if ui.button(tr!("No")).clicked() {
                    self.confirm_import = None;
                }
            });
        }

        ui.add_space(4.0);

        ui.horizontal_top(|ui| {
            // The set and the character share the room left by the lines below.
            let room = ui.available_size() - Vec2::new(0.0, 60.0);
            let (columns, lines) = (16.0 * 9.0, len.div_ceil(16) as f32 * 9.0);
            let scale = (room.y / lines)
                .min(room.x * 0.45 / columns)
                .floor()
                .clamp(2.0, 4.0);
            if let Some(code) = self.char_table(ui, scale) {
                self.current = code;
            }
            ui.add_space(8.0);
            ui.vertical(|ui| {
                let code = self.current;
                let font = self.font.clone();
                let (w, h) = (font.width(), 8);
                // Square characters; pixels twice as wide in multicolor.
                let high = ((room.y - 48.0) / 8.0)
                    .min((room.x - columns * scale - 40.0) / 8.0)
                    .floor()
                    .clamp(26.0, 64.0);
                let grid = Grid {
                    cols: w,
                    rows: h,
                    cell: Vec2::new(high * (8 / w) as f32, high),
                    major: w,
                };
                let input = grid.show(ui, |x, y| {
                    let source = self
                        .tool
                        .floating_at(x, y)
                        .unwrap_or(font.pixel(code, x, y));
                    c64_color(font.source_color(source))
                });
                if self.tool.painting() {
                    if input.started {
                        self.stroke_kept = false;
                    }
                    let value = if input.primary { self.source } else { 0 };
                    for &(x, y) in &input.paint {
                        if self.font.pixel(code, x, y) != value {
                            if !std::mem::replace(&mut self.stroke_kept, true) {
                                self.undo.push(&self.font);
                            }
                            self.font.set_pixel(code, x, y, value);
                            self.version += 1;
                        }
                    }
                    if input.released {
                        set(EditorAction::Save, &mut action);
                    }
                }
                if let Some(edit) = self.tool.grid(ui, &input) {
                    let a = self.change(|e| {
                        apply_edit(edit, w, h, |x, y, v| e.font.set_pixel(code, x, y, v))
                    });
                    set(a, &mut action);
                }
                let (ch, reverse) = c64_debug::screen_code_to_char(code);
                let hex = format!("${code:02X}");
                let title = if reverse {
                    tr!(
                        "Character {hex} ({code}) {ch} reversed",
                        hex = hex,
                        code = code,
                        ch = ch
                    )
                } else {
                    tr!(
                        "Character {hex} ({code}) {ch}",
                        hex = hex,
                        code = code,
                        ch = ch
                    )
                };
                ui.label(RichText::new(title).strong());
                ui.label(
                    RichText::new(assets::byte_lines(&self.font.char(code), 8, "").join(""))
                        .monospace()
                        .small(),
                );
            });
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.preview_text).desired_width(200.0))
                .on_hover_text(tr!(
                    "Letters and digits converted to screen codes (A = $01)"
                ));
            self.text_preview(ui);
        });
        action
    }

    /// Every command of the editor, as pictures: the grids keep the room.
    fn tool_row(
        &mut self,
        ui: &mut Ui,
        has_chargen: bool,
        export_name: &ExportName,
        keyboard: bool,
    ) -> EditorAction {
        let mut action = EditorAction::None;
        let set = |a: EditorAction, action: &mut EditorAction| {
            if !matches!(a, EditorAction::None) {
                *action = a;
            }
        };

        // Size of the set.
        let len = self.font.len();
        let mut count = len;
        let r = ui
            .add(egui::DragValue::new(&mut count).range(1..=CHARS).speed(0.5))
            .on_hover_text(tr!(
                "Size of the set: characters beyond it are removed, new ones are empty"
            ));
        let mut wanted = (r.changed() && count != len).then_some(count);
        crate::theme::drop_down(&tool_arrow(ui, tr!("Characters")), |ui| {
            for quick in [64, 128, 256] {
                if ui
                    .add(egui::Button::selectable(len == quick, quick.to_string()))
                    .clicked()
                {
                    wanted = Some(quick);
                }
            }
        });
        if let Some(count) = wanted.filter(|&c| c != len) {
            let a = self.change(|e| e.font.set_len(count));
            set(a, &mut action);
            self.current = self.current.min((self.font.len() - 1) as u8);
        }
        ui.separator();

        // Colors and mode.
        let mut font = self.font.clone();
        let multicolor = font.multicolor;
        let hint = tr!("Double-width pixels, 4 colors ($D016 bit 4, color RAM 8 to 15)");
        let name = tr!("Multicolor");
        let r = tool_button(ui, Symbol::Multicolor, true, multicolor, name, hint);
        let mut changed = r.clicked();
        if changed {
            font.multicolor = !multicolor;
        }
        if !multicolor && self.source > 1 {
            self.source = 1;
        }
        let ink_hint = if multicolor {
            tr!(
                "Color RAM value: from 8 to 15 a character is shown in multicolor, its ink \
                 being the color of the low three bits"
            )
        } else {
            ""
        };
        let sources = [
            (tr!("Background"), ""),
            (tr!("Ink"), ink_hint),
            (tr!("Multi 1"), ""),
            (tr!("Multi 2"), ""),
        ];
        let shown = if multicolor { 4 } else { 2 };
        for (s, (name, hint)) in (0u8..).zip(sources).take(shown) {
            let color = c64_color(self.font.source_color(s));
            let value = match s {
                0 => &mut font.background,
                1 => &mut font.foreground,
                2 => &mut font.multicolor1,
                _ => &mut font.multicolor2,
            };
            let (clicked, new) = color_source(ui, color, name, hint, self.source == s, value);
            if clicked {
                self.source = s;
            }
            changed |= new;
        }
        if changed {
            let a = self.change(|e| e.font = font);
            set(a, &mut action);
        }
        ui.separator();

        let code = self.current;
        let font = self.font.clone();
        let (w, h) = (font.width(), 8);
        if let Some(edit) = self
            .tool
            .controls(ui, keyboard, (w, h), |x, y| font.pixel(code, x, y))
        {
            let a =
                self.change(|e| apply_edit(edit, w, h, |x, y, v| e.font.set_pixel(code, x, y, v)));
            set(a, &mut action);
        }
        ui.separator();
        if let Some(t) = transform_buttons(ui) {
            let a = self.change(|e| match t {
                Transform::Invert => e.font.invert_char(code),
                Transform::MirrorH => e.font.flip_horizontal(code),
                Transform::MirrorV => e.font.flip_vertical(code),
                Transform::Shift(x, y) => e.font.shift(code, x, y),
            });
            set(a, &mut action);
        }
        ui.separator();
        if let Some(step) = history_buttons(ui, &self.undo) {
            set(self.step_history(step), &mut action);
        }
        ui.separator();
        let hint = tr!(
            "Characters from a .bin or .64c file (8 bytes each) or a PNG picture \
             cut into 8×8 cells, written from this character on"
        );
        if tool_button(ui, Symbol::Import, true, false, tr!("Import…"), hint).clicked() {
            set(self.import(), &mut action);
        }
        let hint = if has_chargen {
            tr!("Replaces the characters with those of the ROM (can be undone)")
        } else {
            tr!("CHARGEN ROM not configured: see File ▸ Settings ▸ Emulator ▸ C64 ROMs")
        };
        let name = tr!("Import CHARGEN");
        tool_menu(ui, Symbol::FontFile, has_chargen, name, hint, |ui| {
            for (kind, label) in [
                (CharSet::Upper, tr!("uppercase")),
                (CharSet::Lower, tr!("lowercase")),
            ] {
                if ui.button(label).clicked() {
                    self.confirm_import = Some(kind);
                }
            }
        });
        set(
            export_tools(ui, &mut self.font.auto_export, export_name),
            &mut action,
        );
        action
    }

    /// Characters read from a file, written from the current one on.
    fn import(&mut self) -> EditorAction {
        let Some(read) = pick_import(tr!("Import characters"), &["bin", "raw", "64c"]) else {
            return EditorAction::None;
        };
        let mut font = self.font.clone();
        let result = read.and_then(|imported| match imported {
            Imported::Bytes(bytes) => font.import_bin(self.current, &bytes),
            Imported::Picture(p) => font.import_picture(self.current, &p),
        });
        match result {
            Ok((count, left)) => {
                self.change(|e| e.font = font);
                EditorAction::SaveWith(if left == 0 {
                    tr!("Imported {count} character(s)", count = count)
                } else {
                    tr!(
                        "Imported {count} character(s); {left} ignored (maximum: 256)",
                        count = count,
                        left = left
                    )
                })
            }
            Err(e) => EditorAction::Message(e, true),
        }
    }

    /// Table of 16 characters per row at scale 2; returns the clicked
    /// character.
    fn char_table(&mut self, ui: &mut Ui, scale: f32) -> Option<u8> {
        const WIDE: usize = 16 * 9;
        let len = self.font.len();
        let rows = len.div_ceil(16);
        let high = rows * 9;
        if self.table_version != self.version || self.table.is_none() {
            let mut pixels = vec![ui.visuals().extreme_bg_color; WIDE * high];
            let colors: Vec<Color32> = (0..4)
                .map(|s| c64_color(self.font.source_color(s)))
                .collect();
            let px = 8 / self.font.width();
            for code in 0..len {
                let (ox, oy) = ((code % 16) * 9, (code / 16) * 9);
                for y in 0..8 {
                    for x in 0..8 {
                        let source = self.font.pixel(code as u8, x / px, y);
                        pixels[(oy + y) * WIDE + ox + x] = colors[source as usize];
                    }
                }
            }
            let image = egui::ColorImage::new([WIDE, high], pixels);
            match &mut self.table {
                Some(t) => t.set(image, egui::TextureOptions::NEAREST),
                None => {
                    self.table = Some(ui.ctx().load_texture(
                        "font-table",
                        image,
                        egui::TextureOptions::NEAREST,
                    ))
                }
            }
            self.table_version = self.version;
        }
        let tex = self.table.as_ref()?;
        let size = Vec2::new(WIDE as f32, high as f32) * scale;
        let r = ui.add(egui::Image::new((tex.id(), size)).sense(Sense::click()));
        let cell = 9.0 * scale;
        let cur = self.current as usize;
        ui.painter().rect_stroke(
            Rect::from_min_size(
                r.rect.min + Vec2::new((cur % 16) as f32, (cur / 16) as f32) * cell
                    - Vec2::splat(1.0),
                Vec2::splat(8.0 * scale + 2.0),
            ),
            0.0,
            Stroke::new(1.5, ui.visuals().selection.stroke.color),
            egui::StrokeKind::Outside,
        );
        let code_at = |p: Pos2| {
            let v = (p - r.rect.min) / cell;
            let code = v.y as usize * 16 + v.x as usize;
            (v.x >= 0.0 && v.y >= 0.0 && v.x < 16.0 && code < len).then_some(code as u8)
        };
        if let Some(code) = r.hover_pos().and_then(code_at) {
            let (ch, reverse) = c64_debug::screen_code_to_char(code);
            let hex = format!("${code:02X}");
            r.clone().on_hover_text(if reverse {
                tr!("{hex} {ch} reversed", hex = hex, ch = ch)
            } else {
                format!("{hex} {ch}")
            });
        }
        r.interact_pointer_pos()
            .filter(|_| r.clicked())
            .and_then(code_at)
    }

    /// Preview text drawn with the font, at scale 2.
    fn text_preview(&self, ui: &mut Ui) {
        let codes = text_to_screen_codes(&self.preview_text);
        let scale = 2.0;
        let size = Vec2::new(codes.len().max(1) as f32 * 8.0 * scale, 8.0 * scale);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, c64_color(self.font.background));
        let px = 8 / self.font.width();
        for (i, &code) in codes.iter().enumerate() {
            for y in 0..8 {
                for x in 0..self.font.width() {
                    let source = self.font.pixel(code, x, y);
                    if source != 0 {
                        let min = rect.min + Vec2::new((i * 8 + x * px) as f32, y as f32) * scale;
                        painter.rect_filled(
                            Rect::from_min_size(min, Vec2::new(px as f32, 1.0) * scale),
                            0.0,
                            c64_color(self.font.source_color(source)),
                        );
                    }
                }
            }
        }
    }
}

/// Screen codes of the uppercase set for a text: A-Z → 1-26, a-z too,
/// digits and punctuation unchanged, `@` → 0.
pub fn text_to_screen_codes(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| match c {
            '@' => 0,
            'A'..='Z' => c as u8 - b'@',
            'a'..='z' => c as u8 - b'`',
            ' '..='?' => c as u8,
            _ => b'?',
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_files_become_new_assets_and_save_exports() {
        let tmp = crate::project::tests::TempDir::new();
        let spr = crate::project::create_file(&tmp.0, "player.sprites").unwrap();
        let mut w = AssetEditor::open(&spr, None, Default::default()).unwrap();
        assert!(SpriteSheet::load(&spr).is_ok(), "saved on open");
        assert!(tmp.0.join("player.sprites.asm").is_file());
        w.sheet_mut().sprites[0].set(0, 0, 1);
        w.save().unwrap();
        assert_eq!(SpriteSheet::load(&spr).unwrap().sprites[0].data[0], 0x80);
        assert_eq!(
            std::fs::read(tmp.0.join("player.sprites.bin")).unwrap()[0],
            0x80
        );

        let mut rom = vec![0u8; 4096];
        rom[8] = 0x3c;
        let fnt = crate::project::create_file(&tmp.0, "title.font").unwrap();
        let mut w = AssetEditor::open(&fnt, Some(&rom), Default::default()).unwrap();
        assert_eq!(w.font_mut().char(1)[0], 0x3c, "new font from CHARGEN");
        w.font_mut().auto_export = false;
        w.font_mut().set_char(1, [0; 8]);
        assert_eq!(w.save().unwrap(), None);
        assert_eq!(
            std::fs::read(tmp.0.join("title.font.bin")).unwrap()[8],
            0x3c,
            "not exported again"
        );
        let pic = crate::project::create_file(&tmp.0, "title.bitmap").unwrap();
        let mut w = AssetEditor::open(&pic, None, Default::default()).unwrap();
        w.bitmap_mut().paint([(0, 0, 7)], bitmap::Clash::Replace);
        w.save().unwrap();
        assert_eq!(Bitmap::load(&pic).unwrap().get(0, 0), 7);
        let bin = std::fs::read(tmp.0.join("title.bitmap.bin")).unwrap();
        assert_eq!((bin.len(), bin[0], bin[8000]), (9001, 0x80, 0x70));
        w.reload().unwrap();

        assert!(
            is_asset(&pic) && is_asset(&fnt) && is_asset(&spr) && !is_asset(&tmp.0.join("a.asm"))
        );
    }

    #[test]
    fn a_tab_holds_an_asset_like_a_text_file() {
        use crate::document::Document;
        let tmp = crate::project::tests::TempDir::new();
        let path = crate::project::create_file(&tmp.0, "player.sprites").unwrap();
        let mut doc =
            Document::from_asset(AssetEditor::open(&path, None, Default::default()).unwrap());
        assert!(!doc.is_dirty());

        let asset = doc.asset.as_mut().unwrap();
        asset.sheet_mut().sprites[0].set(0, 0, 1);
        asset.dirty = true;
        assert!(doc.is_dirty());
        doc.save().unwrap();
        assert!(!doc.is_dirty());
        assert_eq!(SpriteSheet::load(&path).unwrap().sprites[0].data[0], 0x80);

        // Renamed file: the next save goes to the new path.
        let moved = tmp.0.join("ship.sprites");
        std::fs::rename(&path, &moved).unwrap();
        doc.set_path(moved.clone());
        doc.save().unwrap();
        assert!(moved.is_file() && !path.exists());

        // Changed on disk by a branch switch.
        let mut other = SpriteSheet::default();
        other.sprites[0].name = "other".into();
        other.save(&moved).unwrap();
        doc.reload().unwrap();
        let asset = doc.asset.as_mut().unwrap();
        assert_eq!(asset.sheet_mut().sprites[0].name, "other");
    }

    #[test]
    fn what_was_undone_comes_back_until_another_change() {
        let (mut undo, mut n) = (Undo::new(), 0);
        for next in 1..=3 {
            undo.push(&n);
            n = next;
        }
        assert!(!undo.can(Step::Redo) && !undo.step(Step::Redo, &mut n));
        assert!(undo.step(Step::Undo, &mut n) && undo.step(Step::Undo, &mut n));
        assert_eq!(n, 1);
        assert!(undo.step(Step::Redo, &mut n));
        assert_eq!(n, 2);
        undo.push(&n);
        n = 9;
        assert!(!undo.can(Step::Redo), "another change was made");
        // A step that changed nothing is passed over.
        undo.push(&n);
        assert!(undo.step(Step::Undo, &mut n));
        assert_eq!(n, 2);

        for i in 0..2 * UNDO_LIMIT {
            undo.push(&(i + 100));
        }
        let mut steps = 0;
        while undo.step(Step::Undo, &mut n) {
            steps += 1;
        }
        assert_eq!(steps, UNDO_LIMIT);
    }

    /// The buttons act in the middle of a frame: what is shown must exist.
    #[test]
    fn undo_and_redo_keep_the_selection_inside() {
        let mut e = SpriteEditor::new(SpriteSheet::default());
        e.change(|e| {
            e.sheet.sprites.push(Sprite::new("more"));
            e.current = e.sheet.sprites.len() - 1;
        });
        let count = e.sheet.sprites.len();
        assert!(matches!(e.step_history(Step::Undo), EditorAction::Save));
        assert_eq!((e.sheet.sprites.len(), e.current), (count - 1, count - 2));
        e.step_history(Step::Redo);
        assert_eq!(e.sheet.sprites.len(), count);
        assert!(matches!(e.step_history(Step::Redo), EditorAction::None));

        let mut e = FontEditor::new(Font::default());
        e.change(|e| e.font.set_len(10));
        e.step_history(Step::Undo);
        e.current = (e.font.len() - 1) as u8;
        e.step_history(Step::Redo);
        assert_eq!((e.font.len(), e.current), (10, 9));
    }

    /// Decision 0038: a file changed outside the IDE is never written over
    /// without asking.
    #[test]
    fn an_asset_changed_outside_is_not_written_over() {
        use crate::document::{DiskChange, Document};
        let tmp = crate::project::tests::TempDir::new();
        let path = crate::project::create_file(&tmp.0, "player.sprites").unwrap();
        let mut doc =
            Document::from_asset(AssetEditor::open(&path, None, Default::default()).unwrap());
        let outside = |name: &str| {
            let mut sheet = SpriteSheet::default();
            sheet.sprites[0].name = name.into();
            sheet.save(&path).unwrap();
        };
        let name = |doc: &mut Document| {
            let sheet = doc.asset.as_mut().unwrap().sheet_mut();
            sheet.sprites[0].name.clone()
        };
        let edit = |doc: &mut Document, name: &str| {
            let asset = doc.asset.as_mut().unwrap();
            asset.sheet_mut().sprites[0].name = name.into();
            asset.dirty = true;
        };
        assert_eq!(doc.check_asset(), None);
        edit(&mut doc, "mine");
        doc.save().unwrap();
        assert_eq!(doc.check_asset(), None, "its own save");

        // Taken from the disk; the former content is an undo step.
        outside("theirs");
        assert_eq!(doc.check_asset(), Some(DiskChange::Changed));
        doc.accept_asset().unwrap();
        assert_eq!(doc.check_asset(), None);
        assert_eq!(name(&mut doc), "theirs");
        assert!(!doc.is_dirty());
        let Editor::Sprites(e) = &mut doc.asset.as_mut().unwrap().editor else {
            panic!("not sprites");
        };
        e.step_history(Step::Undo);
        assert_eq!(name(&mut doc), "mine");

        // Changed on both sides: refused until the user chooses.
        edit(&mut doc, "mine again");
        outside("theirs again");
        assert!(doc.save().is_err());
        assert_eq!(
            SpriteSheet::load(&path).unwrap().sprites[0].name,
            "theirs again"
        );
        doc.keep_mine();
        doc.save().unwrap();
        assert_eq!(
            SpriteSheet::load(&path).unwrap().sprites[0].name,
            "mine again"
        );

        // A file that cannot be read leaves the editor as it is.
        std::fs::write(&path, "not a sprite sheet").unwrap();
        assert!(doc.accept_asset().is_err());
        assert_eq!(doc.check_asset(), Some(DiskChange::Changed));
        assert_eq!(name(&mut doc), "mine again");
        doc.keep_mine();
        assert!(doc.is_dirty(), "to be written again");
        doc.save().unwrap();

        std::fs::remove_file(&path).unwrap();
        assert_eq!(doc.check_asset(), Some(DiskChange::Deleted));
        doc.save().unwrap();
        assert_eq!(doc.check_asset(), None);
    }

    #[test]
    fn continuous_strokes() {
        assert_eq!(line_cells((0, 0), (3, 1)), [(0, 0), (1, 0), (2, 1), (3, 1)]);
        assert_eq!(line_cells((2, 5), (2, 3)), [(2, 5), (2, 4), (2, 3)]);
        assert_eq!(line_cells((4, 4), (4, 4)), [(4, 4)]);
    }

    #[test]
    fn screen_codes() {
        assert_eq!(text_to_screen_codes("Ab @1"), [1, 2, 32, 0, 49]);
    }
}
