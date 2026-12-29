//! Icons of the interface, as SVG files from `assets/icons/`, embedded in the
//! executable at compile time: edit an SVG file and rebuild to change an icon.
//!
//! Monochrome icons are drawn in white and tinted when painted — the
//! interface text colour for toolbar icons, the panel colour for pane icons —
//! so they follow the theme. Icons with several colours are split in two
//! files: the neutral parts in white (tinted like the monochrome icons) and
//! the coloured parts in a `<name>-accent.svg` file, which keeps its colours.
//! Drawings must stay inside the view box, line widths included.
//! The application icon is `assets/icons/kernal-studio.svg`; the About window shows
//! `assets/icons/monitor.svg`.

use egui::emath::GuiRounding as _;
use egui::{
    Color32, ColorImage, Id, Painter, Rect, Response, TextureHandle, TextureOptions, Ui, Vec2,
};

use crate::layout::Pane;

/// Side of a toolbar button, in points.
pub const BUTTON_SIZE: f32 = 28.0;

/// Side of the icon drawn in a toolbar button.
const ICON_SIZE: f32 = 18.0;

const RED: Color32 = Color32::from_rgb(0xd8, 0x4a, 0x40);
const AMBER: Color32 = Color32::from_rgb(0xe0, 0xa8, 0x30);
const BLUE: Color32 = Color32::from_rgb(0x50, 0x98, 0xe8);

/// All the icon SVGs, embedded at compile time. The file `<name>.svg` is
/// rasterised and painted under the name `name`.
static SVG_FILES: &[(&str, &[u8])] = &[
    // Toolbar.
    ("build", include_bytes!("../../assets/icons/build.svg")),
    (
        "build-run",
        include_bytes!("../../assets/icons/build-run.svg"),
    ),
    ("restart", include_bytes!("../../assets/icons/restart.svg")),
    (
        "continue",
        include_bytes!("../../assets/icons/continue.svg"),
    ),
    ("pause", include_bytes!("../../assets/icons/pause.svg")),
    ("stop", include_bytes!("../../assets/icons/stop.svg")),
    (
        "step-over",
        include_bytes!("../../assets/icons/step-over.svg"),
    ),
    (
        "step-over-accent",
        include_bytes!("../../assets/icons/step-over-accent.svg"),
    ),
    (
        "step-into",
        include_bytes!("../../assets/icons/step-into.svg"),
    ),
    (
        "step-into-accent",
        include_bytes!("../../assets/icons/step-into-accent.svg"),
    ),
    (
        "step-out",
        include_bytes!("../../assets/icons/step-out.svg"),
    ),
    (
        "step-out-accent",
        include_bytes!("../../assets/icons/step-out-accent.svg"),
    ),
    (
        "run-to-cursor",
        include_bytes!("../../assets/icons/run-to-cursor.svg"),
    ),
    (
        "run-to-cursor-accent",
        include_bytes!("../../assets/icons/run-to-cursor-accent.svg"),
    ),
    (
        "new-file",
        include_bytes!("../../assets/icons/new-file.svg"),
    ),
    (
        "new-file-accent",
        include_bytes!("../../assets/icons/new-file-accent.svg"),
    ),
    (
        "open-project",
        include_bytes!("../../assets/icons/open-project.svg"),
    ),
    ("save", include_bytes!("../../assets/icons/save.svg")),
    (
        "save-all",
        include_bytes!("../../assets/icons/save-all.svg"),
    ),
    ("help", include_bytes!("../../assets/icons/help.svg")),
    // Drive 8: a 5.25-inch disk with a function badge.
    ("disk", include_bytes!("../../assets/icons/disk.svg")),
    (
        "disk-insert-accent",
        include_bytes!("../../assets/icons/disk-insert-accent.svg"),
    ),
    (
        "disk-eject-accent",
        include_bytes!("../../assets/icons/disk-eject-accent.svg"),
    ),
    (
        "disk-save-accent",
        include_bytes!("../../assets/icons/disk-save-accent.svg"),
    ),
    (
        "disk-power-accent",
        include_bytes!("../../assets/icons/disk-power-accent.svg"),
    ),
    // Datasette: a cassette with a function badge.
    ("tape", include_bytes!("../../assets/icons/tape.svg")),
    (
        "tape-insert-accent",
        include_bytes!("../../assets/icons/tape-insert-accent.svg"),
    ),
    (
        "tape-play-accent",
        include_bytes!("../../assets/icons/tape-play-accent.svg"),
    ),
    (
        "tape-record-accent",
        include_bytes!("../../assets/icons/tape-record-accent.svg"),
    ),
    (
        "tape-stop-accent",
        include_bytes!("../../assets/icons/tape-stop-accent.svg"),
    ),
    (
        "tape-rewind-accent",
        include_bytes!("../../assets/icons/tape-rewind-accent.svg"),
    ),
    (
        "tape-forward-accent",
        include_bytes!("../../assets/icons/tape-forward-accent.svg"),
    ),
    // Cartridge: a cartridge with a function badge.
    (
        "cartridge",
        include_bytes!("../../assets/icons/cartridge.svg"),
    ),
    (
        "cartridge-insert-accent",
        include_bytes!("../../assets/icons/cartridge-insert-accent.svg"),
    ),
    (
        "cartridge-remove-accent",
        include_bytes!("../../assets/icons/cartridge-remove-accent.svg"),
    ),
    (
        "cartridge-freeze-accent",
        include_bytes!("../../assets/icons/cartridge-freeze-accent.svg"),
    ),
    (
        "cartridge-reset-accent",
        include_bytes!("../../assets/icons/cartridge-reset-accent.svg"),
    ),
    (
        "cartridge-save-accent",
        include_bytes!("../../assets/icons/cartridge-save-accent.svg"),
    ),
    // Panels.
    ("files", include_bytes!("../../assets/icons/files.svg")),
    ("git", include_bytes!("../../assets/icons/git.svg")),
    (
        "compiler",
        include_bytes!("../../assets/icons/compiler.svg"),
    ),
    ("memory", include_bytes!("../../assets/icons/memory.svg")),
    ("screen", include_bytes!("../../assets/icons/screen.svg")),
    (
        "screen80",
        include_bytes!("../../assets/icons/screen80.svg"),
    ),
    ("cpu", include_bytes!("../../assets/icons/cpu.svg")),
    ("port", include_bytes!("../../assets/icons/port.svg")),
    ("disasm", include_bytes!("../../assets/icons/disasm.svg")),
    ("stack", include_bytes!("../../assets/icons/stack.svg")),
    (
        "drive-cpu",
        include_bytes!("../../assets/icons/drive-cpu.svg"),
    ),
    (
        "drive-disasm",
        include_bytes!("../../assets/icons/drive-disasm.svg"),
    ),
    (
        "drive-memory",
        include_bytes!("../../assets/icons/drive-memory.svg"),
    ),
    ("history", include_bytes!("../../assets/icons/history.svg")),
    (
        "snapshots",
        include_bytes!("../../assets/icons/snapshots.svg"),
    ),
    (
        "keyboard",
        include_bytes!("../../assets/icons/keyboard.svg"),
    ),
    (
        "breakpoints",
        include_bytes!("../../assets/icons/breakpoints.svg"),
    ),
    ("watches", include_bytes!("../../assets/icons/watches.svg")),
    // Symbols of buttons and labels inside panels, menus and dialogs.
    ("cross", include_bytes!("../../assets/icons/cross.svg")),
    (
        "window-float",
        include_bytes!("../../assets/icons/window-float.svg"),
    ),
    ("pin", include_bytes!("../../assets/icons/pin.svg")),
    (
        "autofire",
        include_bytes!("../../assets/icons/autofire.svg"),
    ),
    (
        "second-button",
        include_bytes!("../../assets/icons/second-button.svg"),
    ),
    ("check", include_bytes!("../../assets/icons/check.svg")),
    ("warning", include_bytes!("../../assets/icons/warning.svg")),
    ("minus", include_bytes!("../../assets/icons/minus.svg")),
    ("kernal-studio", APP_SVG),
    (
        "hamburger",
        include_bytes!("../../assets/icons/hamburger.svg"),
    ),
    (
        "window-maximize",
        include_bytes!("../../assets/icons/window-maximize.svg"),
    ),
    ("plus", include_bytes!("../../assets/icons/plus.svg")),
    (
        "arrow-up",
        include_bytes!("../../assets/icons/arrow-up.svg"),
    ),
    (
        "arrow-down",
        include_bytes!("../../assets/icons/arrow-down.svg"),
    ),
    (
        "arrow-left",
        include_bytes!("../../assets/icons/arrow-left.svg"),
    ),
    (
        "arrow-right",
        include_bytes!("../../assets/icons/arrow-right.svg"),
    ),
    (
        "arrows-h",
        include_bytes!("../../assets/icons/arrows-h.svg"),
    ),
    (
        "arrows-v",
        include_bytes!("../../assets/icons/arrows-v.svg"),
    ),
    (
        "chevron-left",
        include_bytes!("../../assets/icons/chevron-left.svg"),
    ),
    (
        "chevron-right",
        include_bytes!("../../assets/icons/chevron-right.svg"),
    ),
    (
        "chevron-down",
        include_bytes!("../../assets/icons/chevron-down.svg"),
    ),
    ("undo", include_bytes!("../../assets/icons/undo.svg")),
    ("home", include_bytes!("../../assets/icons/home.svg")),
    (
        "contents",
        include_bytes!("../../assets/icons/contents.svg"),
    ),
    ("copy", include_bytes!("../../assets/icons/copy.svg")),
    (
        "backspace",
        include_bytes!("../../assets/icons/backspace.svg"),
    ),
    ("search", include_bytes!("../../assets/icons/search.svg")),
    ("dot", include_bytes!("../../assets/icons/dot.svg")),
    ("play", include_bytes!("../../assets/icons/play.svg")),
    ("rewind", include_bytes!("../../assets/icons/rewind.svg")),
    (
        "fast-forward",
        include_bytes!("../../assets/icons/fast-forward.svg"),
    ),
    (
        "new-folder",
        include_bytes!("../../assets/icons/new-folder.svg"),
    ),
    ("file", include_bytes!("../../assets/icons/file.svg")),
    (
        "file-asm",
        include_bytes!("../../assets/icons/file-asm.svg"),
    ),
    (
        "file-basic",
        include_bytes!("../../assets/icons/file-basic.svg"),
    ),
    (
        "file-sprites",
        include_bytes!("../../assets/icons/file-sprites.svg"),
    ),
    (
        "file-font",
        include_bytes!("../../assets/icons/file-font.svg"),
    ),
    (
        "file-bitmap",
        include_bytes!("../../assets/icons/file-bitmap.svg"),
    ),
    (
        "file-music",
        include_bytes!("../../assets/icons/file-music.svg"),
    ),
    (
        "keyboard",
        include_bytes!("../../assets/icons/keyboard.svg"),
    ),
    ("sid", include_bytes!("../../assets/icons/sid.svg")),
    ("vic", include_bytes!("../../assets/icons/vic.svg")),
    ("ted", include_bytes!("../../assets/icons/ted.svg")),
    (
        "joystick",
        include_bytes!("../../assets/icons/joystick.svg"),
    ),
    (
        "joystick-accent",
        include_bytes!("../../assets/icons/joystick-accent.svg"),
    ),
    // Tools of the sprite, font and bitmap editors.
    ("pencil", include_bytes!("../../assets/icons/pencil.svg")),
    ("line", include_bytes!("../../assets/icons/line.svg")),
    (
        "rectangle",
        include_bytes!("../../assets/icons/rectangle.svg"),
    ),
    ("ellipse", include_bytes!("../../assets/icons/ellipse.svg")),
    ("filled", include_bytes!("../../assets/icons/filled.svg")),
    ("bucket", include_bytes!("../../assets/icons/bucket.svg")),
    ("select", include_bytes!("../../assets/icons/select.svg")),
    ("cut", include_bytes!("../../assets/icons/cut.svg")),
    ("paste", include_bytes!("../../assets/icons/paste.svg")),
    ("eraser", include_bytes!("../../assets/icons/eraser.svg")),
    ("invert", include_bytes!("../../assets/icons/invert.svg")),
    (
        "mirror-h",
        include_bytes!("../../assets/icons/mirror-h.svg"),
    ),
    (
        "mirror-v",
        include_bytes!("../../assets/icons/mirror-v.svg"),
    ),
    ("trash", include_bytes!("../../assets/icons/trash.svg")),
    (
        "duplicate",
        include_bytes!("../../assets/icons/duplicate.svg"),
    ),
    ("import", include_bytes!("../../assets/icons/import.svg")),
    ("export", include_bytes!("../../assets/icons/export.svg")),
    (
        "export-auto",
        include_bytes!("../../assets/icons/export-auto.svg"),
    ),
    (
        "export-picture",
        include_bytes!("../../assets/icons/export-picture.svg"),
    ),
    (
        "import-line",
        include_bytes!("../../assets/icons/import-line.svg"),
    ),
    (
        "multicolor",
        include_bytes!("../../assets/icons/multicolor.svg"),
    ),
    (
        "dither-none",
        include_bytes!("../../assets/icons/dither-none.svg"),
    ),
    (
        "dither-even",
        include_bytes!("../../assets/icons/dither-even.svg"),
    ),
    (
        "dither-odd",
        include_bytes!("../../assets/icons/dither-odd.svg"),
    ),
    (
        "two-colors",
        include_bytes!("../../assets/icons/two-colors.svg"),
    ),
    (
        "grid-none",
        include_bytes!("../../assets/icons/grid-none.svg"),
    ),
    (
        "grid-cells",
        include_bytes!("../../assets/icons/grid-cells.svg"),
    ),
    (
        "grid-pixels",
        include_bytes!("../../assets/icons/grid-pixels.svg"),
    ),
    (
        "clash-deny",
        include_bytes!("../../assets/icons/clash-deny.svg"),
    ),
    (
        "clash-reuse",
        include_bytes!("../../assets/icons/clash-reuse.svg"),
    ),
    (
        "clash-replace",
        include_bytes!("../../assets/icons/clash-replace.svg"),
    ),
    ("snap", include_bytes!("../../assets/icons/snap.svg")),
    // Tools of the music editor.
    (
        "play-from",
        include_bytes!("../../assets/icons/play-from.svg"),
    ),
    ("repeat", include_bytes!("../../assets/icons/repeat.svg")),
    ("sliders", include_bytes!("../../assets/icons/sliders.svg")),
    (
        "export-sid",
        include_bytes!("../../assets/icons/export-sid.svg"),
    ),
    (
        "wave-triangle",
        include_bytes!("../../assets/icons/wave-triangle.svg"),
    ),
    (
        "wave-sawtooth",
        include_bytes!("../../assets/icons/wave-sawtooth.svg"),
    ),
    (
        "wave-pulse",
        include_bytes!("../../assets/icons/wave-pulse.svg"),
    ),
    (
        "wave-noise",
        include_bytes!("../../assets/icons/wave-noise.svg"),
    ),
    (
        "filter-low",
        include_bytes!("../../assets/icons/filter-low.svg"),
    ),
    (
        "filter-band",
        include_bytes!("../../assets/icons/filter-band.svg"),
    ),
    (
        "filter-high",
        include_bytes!("../../assets/icons/filter-high.svg"),
    ),
    // Git state of a file.
    (
        "git-clean",
        include_bytes!("../../assets/icons/git-clean.svg"),
    ),
    (
        "git-modified",
        include_bytes!("../../assets/icons/git-modified.svg"),
    ),
    (
        "git-added",
        include_bytes!("../../assets/icons/git-added.svg"),
    ),
    (
        "git-untracked",
        include_bytes!("../../assets/icons/git-untracked.svg"),
    ),
    (
        "git-deleted",
        include_bytes!("../../assets/icons/git-deleted.svg"),
    ),
    (
        "git-renamed",
        include_bytes!("../../assets/icons/git-renamed.svg"),
    ),
    (
        "git-conflict",
        include_bytes!("../../assets/icons/git-conflict.svg"),
    ),
];

/// Renders an SVG at `size` × `size` pixels, as straight (not premultiplied) RGBA.
fn rasterise(svg: &[u8], size: u32) -> Option<Vec<u8>> {
    let tree = resvg::usvg::Tree::from_data(
        svg,
        &resvg::usvg::Options::default(),
        &resvg::usvg::Resolvers::default(),
    )
    .ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
    let svg_size = tree.size();
    let scale = size as f32 / svg_size.width().max(svg_size.height());
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    // tiny-skia works in premultiplied alpha.
    let rgba = pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    Some(rgba)
}

/// How the colours of an icon are decided when it is painted.
enum Kind {
    /// A monochrome white SVG, tinted with the interface text colour.
    Text,
    /// A monochrome white SVG, tinted with a fixed colour.
    Fixed(Color32),
    /// The SVG keeps its own colours; faded when disabled.
    AsDrawn,
    /// White neutral parts, tinted with the text colour, plus the baked
    /// colours of an accent SVG painted on top.
    Split(&'static str),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Build,
    BuildRun,
    Restart,
    Continue,
    Pause,
    Stop,
    StepOver,
    StepInto,
    StepOut,
    RunToCursor,
    NewFile,
    OpenProject,
    Save,
    SaveAll,
    DiskInsert,
    DiskEject,
    DiskSave,
    DiskPower,
    TapeInsert,
    TapePlay,
    TapeRecord,
    TapeStop,
    TapeRewind,
    TapeForward,
    CartridgeInsert,
    CartridgeRemove,
    CartridgeFreeze,
    CartridgeReset,
    CartridgeSave,
}

/// Square button showing an icon; the tooltip is shown even when the button
/// is disabled.
pub fn button(ui: &mut Ui, icon: Icon, enabled: bool, hint: &str) -> Response {
    toggle(ui, icon, enabled, false, hint)
}

/// Same, shown pressed when `selected` (a datasette key held down).
pub fn toggle(ui: &mut Ui, icon: Icon, enabled: bool, selected: bool, hint: &str) -> Response {
    let resp = ui
        .add_enabled(
            enabled,
            egui::Button::new("")
                .min_size(Vec2::splat(BUTTON_SIZE))
                .frame_when_inactive(selected)
                .selected(selected),
        )
        .on_hover_text(hint)
        .on_disabled_hover_text(hint);
    if ui.is_rect_visible(resp.rect) {
        let rect = Rect::from_center_size(resp.rect.center(), Vec2::splat(ICON_SIZE));
        // On the accent of a pressed button, the neutral part of the icon
        // takes the text colour of the accent, for contrast.
        let text = if selected {
            ui.visuals().selection.stroke.color
        } else {
            ui.visuals().widgets.inactive.fg_stroke.color
        };
        paint(ui.painter(), rect, icon, text, enabled);
    }
    resp
}

/// SVG file and tint of a toolbar icon.
fn toolbar_icon(icon: Icon) -> (&'static str, Kind) {
    match icon {
        Icon::Build => ("build", Kind::Text),
        Icon::BuildRun => ("build-run", Kind::AsDrawn),
        Icon::Restart => ("restart", Kind::Text),
        Icon::Continue => ("continue", Kind::Fixed(BLUE)),
        Icon::Pause => ("pause", Kind::Fixed(AMBER)),
        Icon::Stop => ("stop", Kind::Fixed(RED)),
        Icon::StepOver => ("step-over", Kind::Split("step-over-accent")),
        Icon::StepInto => ("step-into", Kind::Split("step-into-accent")),
        Icon::StepOut => ("step-out", Kind::Split("step-out-accent")),
        Icon::RunToCursor => ("run-to-cursor", Kind::Split("run-to-cursor-accent")),
        Icon::NewFile => ("new-file", Kind::Split("new-file-accent")),
        Icon::OpenProject => ("open-project", Kind::Fixed(AMBER)),
        Icon::Save => ("save", Kind::Fixed(BLUE)),
        Icon::SaveAll => ("save-all", Kind::Fixed(BLUE)),
        Icon::DiskInsert => ("disk", Kind::Split("disk-insert-accent")),
        Icon::DiskEject => ("disk", Kind::Split("disk-eject-accent")),
        Icon::DiskSave => ("disk", Kind::Split("disk-save-accent")),
        Icon::DiskPower => ("disk", Kind::Split("disk-power-accent")),
        Icon::TapeInsert => ("tape", Kind::Split("tape-insert-accent")),
        Icon::TapePlay => ("tape", Kind::Split("tape-play-accent")),
        Icon::TapeRecord => ("tape", Kind::Split("tape-record-accent")),
        Icon::TapeStop => ("tape", Kind::Split("tape-stop-accent")),
        Icon::TapeRewind => ("tape", Kind::Split("tape-rewind-accent")),
        Icon::TapeForward => ("tape", Kind::Split("tape-forward-accent")),
        Icon::CartridgeInsert => ("cartridge", Kind::Split("cartridge-insert-accent")),
        Icon::CartridgeRemove => ("cartridge", Kind::Split("cartridge-remove-accent")),
        Icon::CartridgeFreeze => ("cartridge", Kind::Split("cartridge-freeze-accent")),
        Icon::CartridgeReset => ("cartridge", Kind::Split("cartridge-reset-accent")),
        Icon::CartridgeSave => ("cartridge", Kind::Split("cartridge-save-accent")),
    }
}

/// Tint of an icon, faded when it is disabled. `Color32::WHITE` leaves the
/// colours of the SVG unchanged.
fn faded(color: Color32, enabled: bool) -> Color32 {
    if enabled {
        color
    } else {
        color.gamma_multiply(0.35)
    }
}

/// Draws `icon` in `rect`; `text` is the color of neutral icons.
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, text: Color32, enabled: bool) {
    let (name, kind) = toolbar_icon(icon);
    match kind {
        Kind::Text => draw(painter, rect, name, faded(text, enabled)),
        Kind::Fixed(color) => draw(painter, rect, name, faded(color, enabled)),
        // The colours are baked in the SVG: only fade it when disabled.
        Kind::AsDrawn => draw(painter, rect, name, faded(Color32::WHITE, enabled)),
        Kind::Split(accent) => {
            draw(painter, rect, name, faded(text, enabled));
            draw(painter, rect, accent, faded(Color32::WHITE, enabled));
        }
    }
}

/// SVG file of a panel icon.
fn pane_icon(pane: Pane) -> &'static str {
    match pane {
        Pane::Files => "files",
        Pane::Git => "git",
        Pane::Compiler => "compiler",
        Pane::Memory => "memory",
        Pane::Screen => "screen",
        Pane::Cpu => "cpu",
        Pane::Port => "port",
        Pane::Disasm => "disasm",
        Pane::Stack => "stack",
        Pane::History => "history",
        Pane::Keyboard => "keyboard",
        Pane::Snapshots => "snapshots",
        Pane::Breakpoints => "breakpoints",
        Pane::Watches => "watches",
        Pane::Sid => "sid",
        Pane::Vic => "vic",
        Pane::Ted => "ted",
        Pane::Joystick => "joystick",
        Pane::Screen80 => "screen80",
        Pane::DriveCpu => "drive-cpu",
        Pane::DriveDisasm => "drive-disasm",
        Pane::DriveMemory => "drive-memory",
    }
}

/// Draws the icon of a panel in `rect` (square), in color `c`. The joystick
/// fire button keeps the red of its accent SVG.
pub fn paint_pane(painter: &Painter, rect: Rect, pane: Pane, c: Color32) {
    match pane {
        Pane::Breakpoints => draw(painter, rect, "breakpoints", Color32::WHITE),
        Pane::Joystick => {
            draw(painter, rect, "joystick", c);
            draw(painter, rect, "joystick-accent", Color32::WHITE);
        }
        _ => draw(painter, rect, pane_icon(pane), c),
    }
}

/// Small pictures used inside the interface: in buttons, menus, labels,
/// window titles. Every one is an SVG of `assets/icons/`, never a glyph of a
/// font: a font may lack it, and a glyph is not centred on its ink.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Symbol {
    Cross,
    Float,
    Maximize,
    Pin,
    Check,
    Warning,
    Minus,
    Plus,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    MirrorH,
    MirrorV,
    Previous,
    Next,
    DropDown,
    Undo,
    Refresh,
    Home,
    Contents,
    Copy,
    Backspace,
    Search,
    Dot,
    Play,
    Stop,
    Rewind,
    FastForward,
    NewFolder,
    NewFile,
    Folder,
    File,
    AsmFile,
    BasicFile,
    SpritesFile,
    FontFile,
    BitmapFile,
    MusicFile,
    Keyboard,
    Branch,
    Gamepad,
    Autofire,
    SecondButton,
    Square,
    Help,
    Pencil,
    Line,
    Rectangle,
    Ellipse,
    Filled,
    Bucket,
    SelectArea,
    Cut,
    Paste,
    Eraser,
    Invert,
    Trash,
    Duplicate,
    Import,
    Export,
    ExportAuto,
    ExportPicture,
    ImportLine,
    Multicolor,
    DitherNone,
    DitherEven,
    DitherOdd,
    TwoColors,
    GridNone,
    GridCells,
    GridPixels,
    ClashDeny,
    ClashReuse,
    ClashReplace,
    Snap,
    ExpandH,
    ExpandV,
    Swap,
    Follow,
    PlayFrom,
    Repeat,
    Sliders,
    ExportSid,
    WaveTriangle,
    WaveSawtooth,
    WavePulse,
    WaveNoise,
    FilterLow,
    FilterBand,
    FilterHigh,
}

impl Symbol {
    /// SVG drawn in the tint, and SVG painted over it with its own colours.
    fn files(self) -> (&'static str, Option<&'static str>) {
        let one = |name| (name, None);
        match self {
            Symbol::Cross => one("cross"),
            Symbol::Float => one("window-float"),
            Symbol::Maximize => one("window-maximize"),
            Symbol::Pin => one("pin"),
            Symbol::Autofire => one("autofire"),
            Symbol::SecondButton => one("second-button"),
            Symbol::Check => one("check"),
            Symbol::Warning => one("warning"),
            Symbol::Minus => one("minus"),
            Symbol::Plus => one("plus"),
            Symbol::ArrowUp => one("arrow-up"),
            Symbol::ArrowDown => one("arrow-down"),
            Symbol::ArrowLeft => one("arrow-left"),
            Symbol::ArrowRight => one("arrow-right"),
            Symbol::MirrorH => one("mirror-h"),
            Symbol::MirrorV => one("mirror-v"),
            Symbol::Previous => one("chevron-left"),
            Symbol::Next => one("chevron-right"),
            Symbol::DropDown => one("chevron-down"),
            Symbol::Undo => one("undo"),
            Symbol::Refresh => one("restart"),
            Symbol::Home => one("home"),
            Symbol::Contents => one("contents"),
            Symbol::Copy => one("copy"),
            Symbol::Backspace => one("backspace"),
            Symbol::Search => one("search"),
            Symbol::Dot => one("dot"),
            Symbol::Play => one("play"),
            Symbol::Stop => one("stop"),
            Symbol::Rewind => one("rewind"),
            Symbol::FastForward => one("fast-forward"),
            Symbol::NewFolder => ("new-folder", Some("new-file-accent")),
            Symbol::NewFile => ("new-file", Some("new-file-accent")),
            Symbol::Folder => one("files"),
            Symbol::File => one("file"),
            Symbol::AsmFile => one("file-asm"),
            Symbol::BasicFile => one("file-basic"),
            Symbol::SpritesFile => one("file-sprites"),
            Symbol::FontFile => one("file-font"),
            Symbol::BitmapFile => one("file-bitmap"),
            Symbol::MusicFile => one("file-music"),
            Symbol::Keyboard => one("keyboard"),
            Symbol::Branch => one("git"),
            Symbol::Gamepad => one("joystick"),
            Symbol::Square => one("stop"),
            Symbol::Help => one("help"),
            Symbol::Pencil => one("pencil"),
            Symbol::Line => one("line"),
            Symbol::Rectangle => one("rectangle"),
            Symbol::Ellipse => one("ellipse"),
            Symbol::Filled => one("filled"),
            Symbol::Bucket => one("bucket"),
            Symbol::SelectArea => one("select"),
            Symbol::Cut => one("cut"),
            Symbol::Paste => one("paste"),
            Symbol::Eraser => one("eraser"),
            Symbol::Invert => one("invert"),
            Symbol::Trash => one("trash"),
            Symbol::Duplicate => one("duplicate"),
            Symbol::Import => one("import"),
            Symbol::Export => one("export"),
            Symbol::ExportAuto => one("export-auto"),
            Symbol::ExportPicture => one("export-picture"),
            Symbol::ImportLine => one("import-line"),
            Symbol::Multicolor => one("multicolor"),
            Symbol::DitherNone => one("dither-none"),
            Symbol::DitherEven => one("dither-even"),
            Symbol::DitherOdd => one("dither-odd"),
            Symbol::TwoColors => one("two-colors"),
            Symbol::GridNone => one("grid-none"),
            Symbol::GridCells => one("grid-cells"),
            Symbol::GridPixels => one("grid-pixels"),
            Symbol::ClashDeny => one("clash-deny"),
            Symbol::ClashReuse => one("clash-reuse"),
            Symbol::ClashReplace => one("clash-replace"),
            Symbol::Snap => one("snap"),
            Symbol::ExpandH => one("arrows-h"),
            Symbol::ExpandV => one("arrows-v"),
            Symbol::Swap => one("port"),
            Symbol::Follow => one("watches"),
            Symbol::PlayFrom => one("play-from"),
            Symbol::Repeat => one("repeat"),
            Symbol::Sliders => one("sliders"),
            Symbol::ExportSid => one("export-sid"),
            Symbol::WaveTriangle => one("wave-triangle"),
            Symbol::WaveSawtooth => one("wave-sawtooth"),
            Symbol::WavePulse => one("wave-pulse"),
            Symbol::WaveNoise => one("wave-noise"),
            Symbol::FilterLow => one("filter-low"),
            Symbol::FilterBand => one("filter-band"),
            Symbol::FilterHigh => one("filter-high"),
        }
    }
}

/// Fixed colour of a file type symbol (Files panel, New file menu), the same in the
/// dark and light palettes; `None` for symbols drawn in the text colour.
pub fn file_color(symbol: Symbol) -> Option<Color32> {
    match symbol {
        Symbol::AsmFile => Some(BLUE),
        Symbol::BasicFile => Some(Color32::from_rgb(0x4c, 0xb0, 0x5a)),
        Symbol::SpritesFile => Some(Color32::from_rgb(0xc0, 0x5c, 0xd0)),
        Symbol::FontFile => Some(AMBER),
        Symbol::BitmapFile => Some(Color32::from_rgb(0xd8, 0x5a, 0x4a)),
        Symbol::MusicFile => Some(Color32::from_rgb(0x30, 0xb0, 0xa8)),
        _ => None,
    }
}

/// Side of a symbol in a square symbol button.
const SYMBOL_SIZE: f32 = 14.0;

/// Paints `symbol` in `rect` (square): its neutral part in `tint`, its
/// accent, if any, in its own colours.
pub fn paint_symbol(painter: &Painter, rect: Rect, symbol: Symbol, tint: Color32) {
    let (name, accent) = symbol.files();
    draw(painter, rect, name, tint);
    if let Some(accent) = accent {
        draw(painter, rect, accent, Color32::WHITE);
    }
}

/// Paints the bars of the hamburger menu in `rect` (square).
pub fn paint_hamburger(painter: &Painter, rect: Rect, tint: Color32) {
    draw(painter, rect, "hamburger", tint);
}

/// Paints the application icon in `rect` (square), in its own colours.
pub fn paint_app_icon(painter: &Painter, rect: Rect) {
    draw(painter, rect, "kernal-studio", Color32::WHITE);
}

/// Square button showing `symbol`, with the same margin on every side: no
/// frame until hovered, like the toolbar buttons. Used in panel headers and
/// next to list items (remove, refresh, add).
pub fn symbol_button(ui: &mut Ui, symbol: Symbol) -> Response {
    let resp = ui.add(
        egui::Button::new("")
            .min_size(Vec2::splat(ui.spacing().interact_size.y))
            .frame_when_inactive(false),
    );
    if ui.is_rect_visible(resp.rect) {
        let rect = Rect::from_center_size(resp.rect.center(), Vec2::splat(SYMBOL_SIZE));
        let tint = ui.style().interact(&resp).fg_stroke.color;
        paint_symbol(ui.painter(), rect, symbol, tint);
    }
    resp
}

/// Square button that turns `on` on and off, in the accent colour when it is
/// on. The name of the option is shown in the tooltip, above `hint`.
pub fn symbol_toggle(
    ui: &mut Ui,
    symbol: Symbol,
    on: &mut bool,
    name: &str,
    hint: &str,
) -> Response {
    let mut resp = ui.add(
        egui::Button::new("")
            .min_size(Vec2::splat(ui.spacing().interact_size.y))
            .selected(*on),
    );
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let selected = *on;
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), selected, name)
    });
    if ui.is_rect_visible(resp.rect) {
        let rect = Rect::from_center_size(resp.rect.center(), Vec2::splat(SYMBOL_SIZE));
        let tint = if selected {
            ui.visuals().selection.stroke.color
        } else {
            ui.style().interact(&resp).fg_stroke.color
        };
        paint_symbol(ui.painter(), rect, symbol, tint);
    }
    resp.on_hover_ui(|ui| {
        ui.strong(name);
        ui.label(hint);
    })
}

/// Side of a symbol in the tool rows of the asset editors.
const TOOL_SIZE: f32 = 16.0;

/// Square button of a tool row (decision 0045): the picture only, its `name` and
/// `hint` being in the tooltip, also when it is disabled. In the accent colour
/// when `selected` (current tool, option turned on).
pub fn tool_button(
    ui: &mut Ui,
    symbol: Symbol,
    enabled: bool,
    selected: bool,
    name: &str,
    hint: &str,
) -> Response {
    tool(ui, symbol, enabled, selected, false, name, hint)
}

/// Button of a tool row that opens a menu: the picture of the current choice
/// and an arrow.
pub fn tool_menu(
    ui: &mut Ui,
    symbol: Symbol,
    enabled: bool,
    name: &str,
    hint: &str,
    add: impl FnOnce(&mut Ui),
) {
    let resp = tool(ui, symbol, enabled, false, true, name, hint);
    crate::theme::drop_down(&resp, add);
}

/// Button of a tool row that opens a box of settings: unlike a menu, it stays open
/// until a click outside.
pub fn tool_popup(ui: &mut Ui, symbol: Symbol, name: &str, hint: &str, add: impl FnOnce(&mut Ui)) {
    let resp = tool(ui, symbol, true, false, true, name, hint);
    egui::Popup::from_toggle_button_response(&resp)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(add);
}

/// Narrow button with an arrow, stuck to the widget it opens a menu for.
pub fn tool_arrow(ui: &mut Ui, name: &str) -> Response {
    let size = Vec2::new(14.0, ui.spacing().interact_size.y);
    let resp = ui.add(
        egui::Button::new("")
            .min_size(size)
            .frame_when_inactive(false),
    );
    if ui.is_rect_visible(resp.rect) {
        let rect = Rect::from_center_size(resp.rect.center(), Vec2::splat(ARROW_SIZE));
        let tint = ui.style().interact(&resp).fg_stroke.color;
        paint_symbol(ui.painter(), rect, Symbol::DropDown, tint);
    }
    resp.on_hover_text(name)
}

/// Side of the arrow of a button that opens a menu.
const ARROW_SIZE: f32 = 9.0;

fn tool(
    ui: &mut Ui,
    symbol: Symbol,
    enabled: bool,
    selected: bool,
    arrow: bool,
    name: &str,
    hint: &str,
) -> Response {
    let side = ui.spacing().interact_size.y + 2.0;
    let room = if arrow { ARROW_SIZE + 2.0 } else { 0.0 };
    let resp = ui.add_enabled(
        enabled,
        egui::Button::new("")
            .min_size(Vec2::new(side + room, side))
            .selected(selected)
            .frame_when_inactive(selected),
    );
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, name));
    if ui.is_rect_visible(resp.rect) {
        let tint = if selected {
            ui.visuals().selection.stroke.color
        } else {
            ui.style().interact(&resp).fg_stroke.color
        };
        let tint = faded(tint, enabled);
        let center = resp.rect.center() - Vec2::new(room / 2.0, 0.0);
        let rect = Rect::from_center_size(center, Vec2::splat(TOOL_SIZE));
        paint_symbol(ui.painter(), rect, symbol, tint);
        if arrow {
            let center = resp.rect.right_center() - Vec2::new(ARROW_SIZE / 2.0 + 3.0, 0.0);
            let rect = Rect::from_center_size(center, Vec2::splat(ARROW_SIZE));
            paint_symbol(ui.painter(), rect, Symbol::DropDown, tint);
        }
    }
    let tooltip = |ui: &mut Ui| {
        ui.strong(name);
        if !hint.is_empty() {
            ui.label(hint);
        }
    };
    resp.on_hover_ui(tooltip).on_disabled_hover_ui(tooltip)
}

/// `symbol` as an image the size of the button text, tinted by `tint`, to be
/// placed in a button, a menu item, a window title or a row of widgets
/// (`Button::new((image, text))`). Only the neutral part is shown: symbols
/// with an accent are for [`symbol_button`].
pub fn symbol_image(ui: &Ui, symbol: Symbol, tint: Color32) -> egui::Image<'static> {
    let size = egui::TextStyle::Button.resolve(ui.style()).size;
    sized_image(ui.ctx(), symbol.files().0, size, tint)
}

/// Same, tinted with the text colour of buttons.
pub fn symbol(ui: &Ui, symbol: Symbol) -> egui::Image<'static> {
    symbol_image(ui, symbol, ui.visuals().widgets.inactive.fg_stroke.color)
}

/// `symbol` as an image of `size` points, tinted by `tint`.
pub fn symbol_image_sized(
    ui: &Ui,
    symbol: Symbol,
    tint: Color32,
    size: f32,
) -> egui::Image<'static> {
    sized_image(ui.ctx(), symbol.files().0, size, tint)
}

/// A line of text after `symbol`, both in `color` (check mark of a result,
/// cross of an error). With `small`, both are of the small text size.
pub fn symbol_label(
    ui: &mut Ui,
    symbol: Symbol,
    color: Color32,
    text: impl Into<String>,
    small: bool,
) -> Response {
    let style = if small {
        egui::TextStyle::Small
    } else {
        egui::TextStyle::Body
    };
    let size = style.resolve(ui.style()).size;
    let image = symbol_image_sized(ui, symbol, color, size);
    let text = egui::RichText::new(text).text_style(style).color(color);
    ui.add(egui::WidgetAtom::new((image, text)))
}

/// Icon of a panel as an image, for menus and window titles.
pub fn pane_image(ctx: &egui::Context, pane: Pane) -> egui::Image<'static> {
    let style = ctx.global_style();
    let size = egui::TextStyle::Button.resolve(&style).size;
    let tint = match pane {
        Pane::Breakpoints => Color32::WHITE,
        _ => style.visuals.widgets.inactive.fg_stroke.color,
    };
    sized_image(ctx, pane_icon(pane), size, tint)
}

/// The SVG `name` as an image of `size` points, rendered at the exact pixel
/// size of the screen.
fn sized_image(
    ctx: &egui::Context,
    name: &'static str,
    size: f32,
    tint: Color32,
) -> egui::Image<'static> {
    let ppp = ctx.pixels_per_point();
    let px = (size * ppp).round().max(1.0);
    let texture = texture(ctx, name, px as u32);
    egui::Image::from_texture(egui::load::SizedTexture::new(
        texture.id(),
        Vec2::splat(px / ppp),
    ))
    .tint(tint)
}

/// Texture of the SVG `name` at `size` × `size` pixels. It is created on first
/// use, then kept by the egui context.
fn texture(ctx: &egui::Context, name: &'static str, size: u32) -> TextureHandle {
    let id = Id::unique(("icon", name, size));
    if let Some(texture) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return texture;
    }
    let rgba = SVG_FILES
        .iter()
        .find(|(n, _)| *n == name)
        .and_then(|(_, svg)| rasterise(svg, size))
        .unwrap_or_else(|| panic!("cannot read the icon {name}.svg"));
    let image = ColorImage::from_rgba_unmultiplied([size as usize; 2], &rgba);
    let texture = ctx.load_texture(name, image, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    texture
}

/// Paints the SVG `name` in `rect`, tinted by `tint`. The SVG is rendered at
/// the exact size shown and aligned on the pixels of the screen: scaling a
/// larger image down would give jagged edges.
fn draw(painter: &Painter, rect: Rect, name: &'static str, tint: Color32) {
    let ppp = painter.pixels_per_point();
    let size = (rect.width() * ppp).round().max(1.0);
    let rect = Rect::from_min_size(rect.min.round_to_pixels(ppp), Vec2::splat(size / ppp));
    let texture = texture(painter.ctx(), name, size as u32);
    painter.image(
        texture.id(),
        rect,
        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        tint,
    );
}

/// Git status icon of a file in `rect`: `None` is a tracked file without
/// changes (discreet check mark, tinted `clean`).
pub fn git_state(
    painter: &Painter,
    rect: Rect,
    change: Option<crate::git::Change>,
    clean: Color32,
    on_accent: Option<Color32>,
) {
    use crate::git::Change;
    let Some(change) = change else {
        draw(painter, rect, "git-clean", clean);
        return;
    };
    let name = match change {
        Change::Modified => "git-modified",
        Change::Added => "git-added",
        Change::Untracked => "git-untracked",
        Change::Deleted => "git-deleted",
        Change::Renamed => "git-renamed",
        Change::Conflict => "git-conflict",
    };
    // On the accent, the colours of the states cannot be read: the shape is enough.
    let color = on_accent.unwrap_or_else(|| crate::git_ui::change_color(change));
    draw(painter, rect, name, color);
}

/// Application icon (`assets/icons/kernal-studio.svg`), for the window and its
/// title bar.
const APP_SVG: &[u8] = include_bytes!("../../assets/icons/kernal-studio.svg");

/// Picture of the About window: a monitor, too detailed for small sizes.
const MONITOR_SVG: &[u8] = include_bytes!("../../assets/icons/monitor.svg");

/// The application icon, rendered at `size` × `size` pixels.
pub fn app_icon(size: u32) -> Option<egui::IconData> {
    picture(APP_SVG, size)
}

/// The monitor of the About window, rendered at `size` × `size` pixels.
pub fn monitor(size: u32) -> Option<egui::IconData> {
    picture(MONITOR_SVG, size)
}

fn picture(svg: &[u8], size: u32) -> Option<egui::IconData> {
    Some(egui::IconData {
        rgba: rasterise(svg, size)?,
        width: size,
        height: size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every icon is a valid SVG, draws something, and fits in its view box:
    /// what is outside would be cut off.
    #[test]
    fn icons_are_valid_and_fit_in_their_view_box() {
        for (name, svg) in SVG_FILES {
            let tree = resvg::usvg::Tree::from_data(
                svg,
                &resvg::usvg::Options::default(),
                &resvg::usvg::Resolvers::default(),
            )
            .unwrap_or_else(|err| panic!("{name}.svg: {err}"));
            let rgba = rasterise(svg, 18).unwrap();
            assert!(rgba.chunks(4).any(|p| p[3] > 0), "{name}.svg is empty");
            let b = tree.root().abs_stroke_bounding_box().expect(name);
            let (w, h) = (tree.size().width(), tree.size().height());
            let margin = 0.01;
            assert!(
                b.left() >= -margin
                    && b.top() >= -margin
                    && b.right() <= w + margin
                    && b.bottom() <= h + margin,
                "{name}.svg is cut off: {b:?} in {w} × {h}"
            );
        }
    }

    /// GTK recognises an SVG only when `<svg` starts in its first 256 bytes: with
    /// a long comment before it, desktops show no icon for the launcher.
    #[test]
    fn gtk_recognises_the_app_icon() {
        let start = APP_SVG.windows(4).position(|w| w == b"<svg");
        assert!(start.is_some_and(|at| at <= 256), "<svg at {start:?}");
    }

    /// Every SVG of `assets/icons/` is embedded (except the monitor of
    /// the About window, embedded on its own).
    #[test]
    fn every_icon_file_is_embedded() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../assets/icons");
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_stem().unwrap().to_str().unwrap();
            if path.extension().is_some_and(|e| e == "svg") && name != "monitor" {
                assert!(
                    SVG_FILES.iter().any(|(n, _)| *n == name),
                    "{name}.svg is not in SVG_FILES"
                );
            }
        }
    }

    /// Pictures come from SVG files ([`Symbol`]), never from a font glyph.
    /// Only typographic characters used inside sentences are allowed: menu
    /// paths (▸), arrow keys, note names, the minus sign, bullets, the
    /// cursor of the theme preview and the unsaved mark of the OS window
    /// title.
    #[test]
    fn no_font_glyph_is_used_as_an_icon() {
        const ALLOWED: &str = "▸←→↑↓♯−•▏●★";
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        let mut found = Vec::new();
        let mut dirs = vec![std::path::PathBuf::from(dir)];
        while let Some(d) = dirs.pop() {
            for entry in std::fs::read_dir(d).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                    continue;
                }
                if path.extension().is_none_or(|e| e != "rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                for (n, line) in text.lines().enumerate() {
                    if line.trim_start().starts_with("//") {
                        continue;
                    }
                    for c in line.chars() {
                        let pictogram = matches!(c as u32, 0x2190..=0x2BFF | 0x1F000..);
                        if pictogram && !ALLOWED.contains(c) {
                            found.push(format!("{}:{}: {c}", path.display(), n + 1));
                        }
                    }
                }
            }
        }
        assert!(
            found.is_empty(),
            "use an icons::Symbol instead of:\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn a_texture_is_created_only_once_per_size() {
        let ctx = egui::Context::default();
        let first = texture(&ctx, "build", 18);
        assert_eq!(first.id(), texture(&ctx, "build", 18).id());
        assert_ne!(first.id(), texture(&ctx, "build", 36).id());
        ctx.tex_manager().write().take_delta().clear();
    }

    #[test]
    fn a_disabled_icon_is_faded_not_blackened() {
        let c = faded(Color32::WHITE, false);
        assert_eq!((c.r(), c.g(), c.b()), (c.a(), c.a(), c.a()));
        assert!(c.a() > 0 && c.a() < 255);
    }
}
