//! "VIC-II memory" window (decision 0032): what the VIC-II sees in its
//! 16 KB bank, decoded as sprites, character set, bitmap and text screen.
//! By default the addresses follow the registers ($DD00, $D018, sprite
//! pointers); "Follow the VIC-II" off lets the user pick them.
//!
//! The decoders are pure and return colour indexes (0-15, `CLEAR` for a
//! transparent pixel); `show` turns them into textures.

use c64_i18n::tr;
use egui::{Color32, Pos2, Rect, Sense, Stroke, TextureHandle, Ui, Vec2};

use crate::emulator::{Snapshot, VIC_REGS};

/// Transparent pixel (sprite background).
pub const CLEAR: u8 = 0xff;

pub const SPRITE_W: usize = 24;
pub const SPRITE_H: usize = 21;
/// Cell of the sprite grid: a sprite and a one-pixel gap.
const GRID_CELL_W: usize = SPRITE_W + 1;
const GRID_CELL_H: usize = SPRITE_H + 1;
const BITMAP_W: usize = 320;
const BITMAP_H: usize = 200;

/// Memory of the VIC-II: its bank of the RAM, with the character ROM at
/// $1000-$1FFF of banks 0 and 2 (as `c64_core::vic::VicMemory`; an Ultimax
/// cartridge is not shown).
pub struct VicSource<'a> {
    pub ram: &'a [u8; 0x10000],
    pub chargen: Option<&'a [u8]>,
    pub bank: u16,
}

impl VicSource<'_> {
    /// The character ROM replaces the RAM at this address of the bank.
    pub fn is_chargen(&self, addr: u16) -> bool {
        let addr = addr & 0x3fff;
        (0x1000..0x2000).contains(&addr) && (self.bank == 0x0000 || self.bank == 0x8000)
    }

    /// Byte read by the VIC-II at a 14-bit address of its bank.
    pub fn read(&self, addr: u16) -> u8 {
        let addr = addr & 0x3fff;
        if self.is_chargen(addr) {
            return self
                .chargen
                .and_then(|c| c.get((addr - 0x1000) as usize).copied())
                .unwrap_or(0);
        }
        self.ram[(self.bank | addr) as usize]
    }

    /// Where `addr` (in the bank) is for the CPU: `Some(address)` in the
    /// RAM, `None` in the character ROM (then `rom` is its CPU address).
    pub fn cpu_address(&self, addr: u16) -> Location {
        let addr = addr & 0x3fff;
        if self.is_chargen(addr) {
            Location::Chargen(0xd000 + (addr - 0x1000))
        } else {
            Location::Ram(self.bank | addr)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Location {
    Ram(u16),
    Chargen(u16),
}

impl Location {
    fn text(self) -> String {
        match self {
            Location::Ram(a) => format!("${a:04X}"),
            Location::Chargen(a) => tr!("${addr} (character ROM)", addr = format!("{a:04X}")),
        }
    }

    fn ram(self) -> Option<u16> {
        match self {
            Location::Ram(a) => Some(a),
            Location::Chargen(_) => None,
        }
    }
}

/// What the registers say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Registers {
    /// Video matrix, character set and bitmap, within the bank.
    pub matrix: u16,
    pub charset: u16,
    pub bitmap: u16,
    pub ecm: bool,
    pub bmm: bool,
    pub mcm: bool,
    /// $D021-$D024.
    pub bg: [u8; 4],
    /// Sprite multicolours $D025, $D026.
    pub sprite_mc: [u8; 2],
}

impl Registers {
    pub fn new(r: &[u8; VIC_REGS]) -> Self {
        Self {
            matrix: u16::from(r[0x18] >> 4) << 10,
            charset: u16::from(r[0x18] & 0x0e) << 10,
            bitmap: u16::from(r[0x18] & 0x08) << 10,
            ecm: r[0x11] & 0x40 != 0,
            bmm: r[0x11] & 0x20 != 0,
            mcm: r[0x16] & 0x10 != 0,
            bg: [r[0x21] & 15, r[0x22] & 15, r[0x23] & 15, r[0x24] & 15],
            sprite_mc: [r[0x25] & 15, r[0x26] & 15],
        }
    }
}

/// One of the 8 sprites, as the registers describe it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpriteInfo {
    pub enabled: bool,
    pub x: u16,
    pub y: u8,
    pub color: u8,
    pub multicolor: bool,
    pub expand_x: bool,
    pub expand_y: bool,
    pub behind: bool,
}

pub fn sprite_info(r: &[u8; VIC_REGS], n: usize) -> SpriteInfo {
    let bit = |reg: usize| r[reg] & (1 << n) != 0;
    SpriteInfo {
        enabled: bit(0x15),
        x: u16::from(r[2 * n]) | if bit(0x10) { 0x100 } else { 0 },
        y: r[2 * n + 1],
        color: r[0x27 + n] & 15,
        multicolor: bit(0x1c),
        expand_x: bit(0x1d),
        expand_y: bit(0x17),
        behind: bit(0x1b),
    }
}

/// A sprite of 63 bytes, 24 × 21 pixels (not expanded). Multicolour:
/// %01 = `mc[0]`, %10 = `color`, %11 = `mc[1]`.
pub fn decode_sprite(data: &[u8], multicolor: bool, color: u8, mc: [u8; 2]) -> Vec<u8> {
    let mut out = vec![CLEAR; SPRITE_W * SPRITE_H];
    for y in 0..SPRITE_H {
        for x in 0..SPRITE_W {
            let byte = data.get(y * 3 + x / 8).copied().unwrap_or(0);
            out[y * SPRITE_W + x] = if multicolor {
                match (byte >> (6 - (x % 8) / 2 * 2)) & 3 {
                    0 => CLEAR,
                    1 => mc[0],
                    2 => color,
                    _ => mc[1],
                }
            } else if byte & (0x80 >> (x % 8)) != 0 {
                color
            } else {
                CLEAR
            };
        }
    }
    out
}

/// The 256 blocks of 64 bytes of the bank as sprites, 16 by 16, with a
/// one-pixel gap: `16 * GRID_CELL_W` × `16 * GRID_CELL_H`.
pub fn decode_sprite_grid(src: &VicSource<'_>, multicolor: bool, mc: [u8; 2]) -> Vec<u8> {
    let w = 16 * GRID_CELL_W;
    let mut out = vec![CLEAR; w * 16 * GRID_CELL_H];
    for block in 0..256u16 {
        let data: Vec<u8> = (0..63).map(|i| src.read(block * 64 + i)).collect();
        let pixels = decode_sprite(&data, multicolor, 1, mc);
        let (x0, y0) = (
            usize::from(block % 16) * GRID_CELL_W,
            usize::from(block / 16) * GRID_CELL_H,
        );
        for y in 0..SPRITE_H {
            let row = &pixels[y * SPRITE_W..(y + 1) * SPRITE_W];
            out[(y0 + y) * w + x0..(y0 + y) * w + x0 + SPRITE_W].copy_from_slice(row);
        }
    }
    out
}

/// One character cell of 8 × 8 pixels into `out` (row length `w`).
/// Hires: 1 = `colors[3]`, 0 = `colors[0]`; multicolour: the bit pair
/// indexes `colors`.
fn draw_cell(
    out: &mut [u8],
    w: usize,
    x0: usize,
    y0: usize,
    rows: [u8; 8],
    mc: bool,
    colors: [u8; 4],
) {
    for (y, bits) in rows.iter().enumerate() {
        for x in 0..8 {
            out[(y0 + y) * w + x0 + x] = if mc {
                colors[usize::from((bits >> (6 - x / 2 * 2)) & 3)]
            } else if bits & (0x80 >> x) != 0 {
                colors[3]
            } else {
                colors[0]
            };
        }
    }
}

fn glyph(src: &VicSource<'_>, base: u16, code: u16) -> [u8; 8] {
    std::array::from_fn(|r| src.read(base + code * 8 + r as u16))
}

/// The 256 characters of the set at `base`, 16 by 16 (128 × 128).
pub fn decode_charset(
    src: &VicSource<'_>,
    base: u16,
    multicolor: bool,
    colors: [u8; 4],
) -> Vec<u8> {
    let mut out = vec![0; 128 * 128];
    for code in 0..256u16 {
        let (x, y) = (usize::from(code % 16) * 8, usize::from(code / 16) * 8);
        draw_cell(
            &mut out,
            128,
            x,
            y,
            glyph(src, base, code),
            multicolor,
            colors,
        );
    }
    out
}

/// The bitmap at `bitmap` with the colours of the matrix at `matrix` and of
/// the colour RAM (320 × 200).
pub fn decode_bitmap(
    src: &VicSource<'_>,
    bitmap: u16,
    matrix: u16,
    color_ram: &[u8; 0x400],
    bg: u8,
    multicolor: bool,
) -> Vec<u8> {
    let mut out = vec![0; BITMAP_W * BITMAP_H];
    for cell in 0..1000u16 {
        let screen = src.read(matrix + cell);
        let colors = if multicolor {
            [
                bg,
                screen >> 4,
                screen & 15,
                color_ram[usize::from(cell)] & 15,
            ]
        } else {
            [screen & 15, 0, 0, screen >> 4]
        };
        let rows = glyph(src, bitmap, cell);
        let (x, y) = (usize::from(cell % 40) * 8, usize::from(cell / 40) * 8);
        draw_cell(&mut out, BITMAP_W, x, y, rows, multicolor, colors);
    }
    out
}

/// The text screen of the matrix at `matrix` with the set at `charset`
/// (320 × 200), in the text mode of the registers.
pub fn decode_screen(
    src: &VicSource<'_>,
    matrix: u16,
    charset: u16,
    color_ram: &[u8; 0x400],
    regs: &Registers,
) -> Vec<u8> {
    let mut out = vec![0; BITMAP_W * BITMAP_H];
    for cell in 0..1000u16 {
        let code = src.read(matrix + cell);
        let color = color_ram[usize::from(cell)] & 15;
        let (x, y) = (usize::from(cell % 40) * 8, usize::from(cell / 40) * 8);
        let (rows, mc, colors) = if regs.ecm {
            let bg = regs.bg[usize::from(code >> 6)];
            (
                glyph(src, charset, u16::from(code & 0x3f)),
                false,
                [bg, 0, 0, color],
            )
        } else if regs.mcm && color & 8 != 0 {
            let colors = [regs.bg[0], regs.bg[1], regs.bg[2], color & 7];
            (glyph(src, charset, u16::from(code)), true, colors)
        } else {
            (
                glyph(src, charset, u16::from(code)),
                false,
                [regs.bg[0], 0, 0, color],
            )
        };
        draw_cell(&mut out, BITMAP_W, x, y, rows, mc, colors);
    }
    out
}

/// Foreground of the character set view: white, black on a white background.
fn charset_fg(bg: u8) -> u8 {
    if bg == 1 { 0 } else { 1 }
}

// ----------------------------------------------------------------------
// Window

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Sprites,
    Characters,
    Bitmap,
    Screen,
}

/// Hires or multicolour: as the registers say, or forced.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ModeChoice {
    #[default]
    Auto,
    Hires,
    Multicolor,
}

impl ModeChoice {
    fn resolve(self, registers: bool) -> bool {
        match self {
            ModeChoice::Auto => registers,
            ModeChoice::Hires => false,
            ModeChoice::Multicolor => true,
        }
    }

    fn label(self) -> &'static str {
        match self {
            ModeChoice::Auto => tr!("As the VIC-II"),
            ModeChoice::Hires => tr!("Hires"),
            ModeChoice::Multicolor => tr!("Multicolor"),
        }
    }
}

/// Addresses being shown (bank: CPU address; others: within the bank).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shown {
    bank: u16,
    matrix: u16,
    charset: u16,
    bitmap: u16,
}

/// State of the window, kept by `EmuView` (not saved).
pub struct VicUiState {
    tab: Tab,
    follow: bool,
    /// Addresses chosen by hand when not following.
    manual: Shown,
    grid_multicolor: bool,
    chars_mode: ModeChoice,
    bitmap_mode: ModeChoice,
    /// Textures by name, and what they were built from.
    textures: Vec<(&'static str, TextureHandle)>,
    built: Option<(u64, Tab, Shown, bool, bool, bool)>,
}

impl Default for VicUiState {
    fn default() -> Self {
        Self {
            tab: Tab::default(),
            follow: true,
            manual: Shown {
                bank: 0,
                matrix: 0x0400,
                charset: 0x1000,
                bitmap: 0x2000,
            },
            grid_multicolor: false,
            chars_mode: ModeChoice::Auto,
            bitmap_mode: ModeChoice::Auto,
            textures: Vec::new(),
            built: None,
        }
    }
}

impl VicUiState {
    fn texture(&self, name: &str) -> Option<&TextureHandle> {
        self.textures
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, t)| t)
    }

    fn set_texture(
        &mut self,
        ctx: &egui::Context,
        name: &'static str,
        size: [usize; 2],
        pixels: &[u8],
    ) {
        let colors = pixels
            .iter()
            .map(|&i| {
                if i == CLEAR {
                    Color32::TRANSPARENT
                } else {
                    let [r, g, b] = c64_debug::PALETTE[usize::from(i & 15)];
                    Color32::from_rgb(r, g, b)
                }
            })
            .collect();
        let image = egui::ColorImage::new(size, colors);
        match self.textures.iter_mut().find(|(n, _)| *n == name) {
            Some((_, t)) => t.set(image, egui::TextureOptions::NEAREST),
            None => {
                let t =
                    ctx.load_texture(format!("vic-{name}"), image, egui::TextureOptions::NEAREST);
                self.textures.push((name, t));
            }
        }
    }
}

const SPRITE_NAMES: [&str; 8] = [
    "sprite0", "sprite1", "sprite2", "sprite3", "sprite4", "sprite5", "sprite6", "sprite7",
];

/// Draws the window. Returns an address of the RAM the user clicked, to show
/// in the memory view.
pub fn show(
    ui: &mut Ui,
    snap: &Snapshot,
    chargen: Option<&[u8]>,
    state: &mut VicUiState,
) -> Option<u16> {
    let regs = Registers::new(&snap.vic_regs);
    let from_vic = Shown {
        bank: snap.vic_bank,
        matrix: regs.matrix,
        charset: regs.charset,
        bitmap: regs.bitmap,
    };
    header(ui, state, from_vic, &regs);
    let shown = if state.follow { from_vic } else { state.manual };
    let src = VicSource {
        ram: &snap.ram,
        chargen,
        bank: shown.bank,
    };
    ui.horizontal(|ui| {
        for (tab, text) in [
            (Tab::Sprites, tr!("Sprites")),
            (Tab::Characters, tr!("Characters")),
            (Tab::Bitmap, tr!("Bitmap")),
            (Tab::Screen, tr!("Screen")),
        ] {
            ui.selectable_value(&mut state.tab, tab, text);
        }
    });
    ui.separator();

    let chars_mc = state.chars_mode.resolve(regs.mcm);
    let bitmap_mc = state.bitmap_mode.resolve(regs.mcm);
    let key = (
        snap.version,
        state.tab,
        shown,
        state.grid_multicolor,
        chars_mc,
        bitmap_mc,
    );
    let rebuild = state.built != Some(key);
    if rebuild {
        build_textures(
            ui.ctx(),
            state,
            snap,
            &src,
            &regs,
            shown,
            chars_mc,
            bitmap_mc,
        );
        state.built = Some(key);
    }

    match state.tab {
        Tab::Sprites => sprites_tab(ui, state, snap, &src, shown),
        Tab::Characters => {
            ui.horizontal(|ui| {
                mode_combo(ui, "vic-chars-mode", &mut state.chars_mode);
                ui.label(tr!(
                    "Set at {addr}",
                    addr = src.cpu_address(shown.charset).text()
                ));
            });
            let tex = state.texture("charset")?;
            image_with_cells(ui, tex, [128, 128], 4, [8, 8], |cx, cy, _, _| {
                let code = (cy * 16 + cx) as u16;
                let at = src.cpu_address(shown.charset + code * 8);
                (
                    tr!(
                        "Character {code} (${hex}) at {addr}",
                        code = code,
                        hex = format!("{code:02X}"),
                        addr = at.text()
                    ),
                    at.ram(),
                )
            })
        }
        Tab::Bitmap => {
            ui.horizontal(|ui| {
                mode_combo(ui, "vic-bitmap-mode", &mut state.bitmap_mode);
                ui.label(tr!(
                    "Bitmap at {bitmap}, colors at {matrix}",
                    bitmap = src.cpu_address(shown.bitmap).text(),
                    matrix = src.cpu_address(shown.matrix).text()
                ));
            });
            let tex = state.texture("bitmap")?;
            image_with_cells(ui, tex, [BITMAP_W, BITMAP_H], 3, [8, 8], |cx, cy, _, py| {
                let cell = (cy * 40 + cx) as u16;
                let at = src.cpu_address(shown.bitmap + cell * 8 + (py % 8) as u16);
                (
                    tr!(
                        "Column {col}, row {row}: byte at {addr}",
                        col = cx,
                        row = cy,
                        addr = at.text()
                    ),
                    at.ram(),
                )
            })
        }
        Tab::Screen => {
            ui.label(tr!(
                "Matrix at {matrix}, characters at {charset}",
                matrix = src.cpu_address(shown.matrix).text(),
                charset = src.cpu_address(shown.charset).text()
            ));
            let tex = state.texture("screen")?;
            image_with_cells(ui, tex, [BITMAP_W, BITMAP_H], 3, [8, 8], |cx, cy, _, _| {
                let cell = (cy * 40 + cx) as u16;
                let at = src.cpu_address(shown.matrix + cell);
                let code = src.read(shown.matrix + cell);
                (
                    tr!(
                        "Column {col}, row {row}: code ${code} at {addr}",
                        col = cx,
                        row = cy,
                        code = format!("{code:02X}"),
                        addr = at.text()
                    ),
                    at.ram(),
                )
            })
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_textures(
    ctx: &egui::Context,
    state: &mut VicUiState,
    snap: &Snapshot,
    src: &VicSource<'_>,
    regs: &Registers,
    shown: Shown,
    chars_mc: bool,
    bitmap_mc: bool,
) {
    match state.tab {
        Tab::Sprites => {
            for (n, name) in SPRITE_NAMES.iter().enumerate() {
                let info = sprite_info(&snap.vic_regs, n);
                let base = u16::from(src.read(shown.matrix + 0x3f8 + n as u16)) * 64;
                let data: Vec<u8> = (0..63).map(|i| src.read(base + i)).collect();
                let pixels = decode_sprite(&data, info.multicolor, info.color, regs.sprite_mc);
                state.set_texture(ctx, name, [SPRITE_W, SPRITE_H], &pixels);
            }
            let grid = decode_sprite_grid(src, state.grid_multicolor, regs.sprite_mc);
            state.set_texture(ctx, "grid", [16 * GRID_CELL_W, 16 * GRID_CELL_H], &grid);
        }
        Tab::Characters => {
            let colors = [regs.bg[0], regs.bg[1], regs.bg[2], charset_fg(regs.bg[0])];
            let pixels = decode_charset(src, shown.charset, chars_mc, colors);
            state.set_texture(ctx, "charset", [128, 128], &pixels);
        }
        Tab::Bitmap => {
            let pixels = decode_bitmap(
                src,
                shown.bitmap,
                shown.matrix,
                &snap.color_ram,
                regs.bg[0],
                bitmap_mc,
            );
            state.set_texture(ctx, "bitmap", [BITMAP_W, BITMAP_H], &pixels);
        }
        Tab::Screen => {
            let pixels = decode_screen(src, shown.matrix, shown.charset, &snap.color_ram, regs);
            state.set_texture(ctx, "screen", [BITMAP_W, BITMAP_H], &pixels);
        }
    }
}

fn header(ui: &mut Ui, state: &mut VicUiState, from_vic: Shown, regs: &Registers) {
    ui.horizontal_wrapped(|ui| {
        if ui
            .checkbox(&mut state.follow, tr!("Follow the VIC-II"))
            .on_hover_text(tr!("Use the bank and the addresses set in $DD00 and $D018"))
            .changed()
            && !state.follow
        {
            state.manual = from_vic;
        }
        let shown = if state.follow { from_vic } else { state.manual };
        ui.add_enabled_ui(!state.follow, |ui| {
            let m = &mut state.manual;
            address_combo(
                ui,
                "vic-bank",
                tr!("Bank"),
                &mut m.bank,
                shown.bank,
                0x4000,
                4,
                true,
            );
            address_combo(
                ui,
                "vic-matrix",
                tr!("Matrix"),
                &mut m.matrix,
                shown.matrix,
                0x0400,
                16,
                false,
            );
            address_combo(
                ui,
                "vic-charset",
                tr!("Characters"),
                &mut m.charset,
                shown.charset,
                0x0800,
                8,
                false,
            );
            address_combo(
                ui,
                "vic-bitmap",
                tr!("Bitmap"),
                &mut m.bitmap,
                shown.bitmap,
                0x2000,
                2,
                false,
            );
        });
    });
    let mode = match (regs.ecm, regs.bmm, regs.mcm) {
        (false, false, false) => tr!("standard text"),
        (false, false, true) => tr!("multicolor text"),
        (true, false, false) => tr!("extended background color text"),
        (false, true, false) => tr!("hires bitmap"),
        (false, true, true) => tr!("multicolor bitmap"),
        _ => tr!("invalid mode (black screen)"),
    };
    ui.label(tr!(
        "VIC-II: bank ${start}-${end}, {mode}",
        start = format!("{:04X}", from_vic.bank),
        end = format!("{:04X}", from_vic.bank + 0x3fff),
        mode = mode
    ));
}

/// Combo of the `count` values `n * step`. `absolute`: the value is a CPU
/// address (the bank), else an offset in the bank, shown as such.
#[allow(clippy::too_many_arguments)]
fn address_combo(
    ui: &mut Ui,
    id: &str,
    label: &str,
    value: &mut u16,
    shown: u16,
    step: u16,
    count: u16,
    absolute: bool,
) {
    let text = |v: u16| {
        if absolute {
            format!("${v:04X}")
        } else {
            format!("+${v:04X}")
        }
    };
    ui.label(label);
    egui::ComboBox::from_id_salt(id)
        .selected_text(text(shown))
        .show_ui(ui, |ui| {
            for n in 0..count {
                ui.selectable_value(value, n * step, text(n * step));
            }
        });
}

fn mode_combo(ui: &mut Ui, id: &str, value: &mut ModeChoice) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(value.label())
        .show_ui(ui, |ui| {
            for m in [ModeChoice::Auto, ModeChoice::Hires, ModeChoice::Multicolor] {
                ui.selectable_value(value, m, m.label());
            }
        });
}

/// Largest whole zoom that fits the width, between 1 and `max`.
fn zoom_for(ui: &Ui, width: usize, max: usize) -> f32 {
    ((ui.available_width() / width as f32).floor() as usize).clamp(1, max) as f32
}

/// An image cut in cells of `cell` pixels: the hover shows what `describe`
/// says of the cell (column, row, pixel x, pixel y) and a click returns its
/// RAM address.
fn image_with_cells(
    ui: &mut Ui,
    tex: &TextureHandle,
    size: [usize; 2],
    max_zoom: usize,
    cell: [usize; 2],
    describe: impl Fn(usize, usize, usize, usize) -> (String, Option<u16>),
) -> Option<u16> {
    let zoom = zoom_for(ui, size[0], max_zoom);
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(size[0] as f32, size[1] as f32) * zoom,
        Sense::click(),
    );
    paint_texture(ui, tex, rect, Color32::WHITE);
    let pos = response.hover_pos()?;
    let px = (((pos.x - rect.left()) / zoom) as usize).min(size[0] - 1);
    let py = (((pos.y - rect.top()) / zoom) as usize).min(size[1] - 1);
    let (cx, cy) = (px / cell[0], py / cell[1]);
    let frame = Rect::from_min_size(
        rect.min + Vec2::new((cx * cell[0]) as f32, (cy * cell[1]) as f32) * zoom,
        Vec2::new(cell[0] as f32, cell[1] as f32) * zoom,
    );
    ui.painter().rect_stroke(
        frame,
        0.0,
        Stroke::new(1.0, Color32::YELLOW),
        egui::StrokeKind::Outside,
    );
    let (text, addr) = describe(cx, cy, px, py);
    let clicked = response.clicked();
    response.on_hover_text_at_pointer(text);
    if clicked { addr } else { None }
}

/// `tint`: white, or a translucent white to dim the picture.
fn paint_texture(ui: &Ui, tex: &TextureHandle, rect: Rect, tint: Color32) {
    ui.painter()
        .rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
    ui.painter().image(
        tex.id(),
        rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        tint,
    );
}

fn sprites_tab(
    ui: &mut Ui,
    state: &mut VicUiState,
    snap: &Snapshot,
    src: &VicSource<'_>,
    shown: Shown,
) -> Option<u16> {
    let mut clicked = None;
    let mut pointed = Vec::new();
    ui.horizontal_wrapped(|ui| {
        for (n, name) in SPRITE_NAMES.iter().enumerate() {
            let info = sprite_info(&snap.vic_regs, n);
            let pointer = src.read(shown.matrix + 0x3f8 + n as u16);
            let at = src.cpu_address(u16::from(pointer) * 64);
            if info.enabled {
                pointed.push(pointer);
            }
            ui.group(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(2.0 * SPRITE_W as f32 + 8.0);
                    let title = tr!("Sprite {n}", n = n);
                    ui.label(if info.enabled {
                        egui::RichText::new(title).strong()
                    } else {
                        egui::RichText::new(title).weak()
                    });
                    // Shown twice as large, expanded sprites stretched.
                    let size = Vec2::new(
                        (SPRITE_W * if info.expand_x { 2 } else { 1 }) as f32,
                        (SPRITE_H * if info.expand_y { 2 } else { 1 }) as f32,
                    );
                    let box_size = Vec2::new(2.0 * SPRITE_W as f32, 2.0 * SPRITE_H as f32);
                    let (rect, response) = ui.allocate_exact_size(box_size, Sense::click());
                    if let Some(tex) = state.texture(name) {
                        let scale = (box_size.x / size.x).min(box_size.y / size.y);
                        // A disabled sprite is dimmed.
                        let tint = if info.enabled {
                            Color32::WHITE
                        } else {
                            Color32::from_white_alpha(80)
                        };
                        paint_texture(ui, tex, Rect::from_min_size(rect.min, size * scale), tint);
                    }
                    if response.clicked() {
                        clicked = at.ram();
                    }
                    response.on_hover_text(tr!("Data at {addr}", addr = at.text()));
                    ui.small(format!("${pointer:02X} → {}", at.text()));
                    ui.small(format!("X {} Y {}", info.x, info.y));
                    let mut flags = Vec::new();
                    if info.multicolor {
                        flags.push(tr!("MC"));
                    }
                    if info.expand_x {
                        flags.push("2X");
                    }
                    if info.expand_y {
                        flags.push("2Y");
                    }
                    if info.behind {
                        flags.push(tr!("behind"));
                    }
                    ui.horizontal(|ui| {
                        let [r, g, b] = c64_debug::PALETTE[usize::from(info.color)];
                        let (swatch, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                        ui.painter()
                            .rect_filled(swatch, 2.0, Color32::from_rgb(r, g, b));
                        ui.small(flags.join(" "));
                    });
                });
            });
        }
    });
    ui.separator();
    ui.checkbox(
        &mut state.grid_multicolor,
        tr!("Show the blocks in multicolor"),
    );
    ui.label(tr!(
        "The 256 blocks of 64 bytes of the bank (framed: used by an enabled sprite)"
    ));
    let tex = state.texture("grid")?.clone();
    let size = [16 * GRID_CELL_W, 16 * GRID_CELL_H];
    let zoom = zoom_for(ui, size[0], 3);
    let top_left = ui.cursor().min;
    let grid_click = image_with_cells(
        ui,
        &tex,
        size,
        3,
        [GRID_CELL_W, GRID_CELL_H],
        |cx, cy, _, _| {
            let block = (cy * 16 + cx) as u16;
            let at = src.cpu_address(block * 64);
            (
                tr!(
                    "Block ${block} at {addr}",
                    block = format!("{block:02X}"),
                    addr = at.text()
                ),
                at.ram(),
            )
        },
    );
    for p in pointed {
        let cell = Rect::from_min_size(
            top_left
                + Vec2::new(
                    f32::from(p % 16) * GRID_CELL_W as f32,
                    f32::from(p / 16) * GRID_CELL_H as f32,
                ) * zoom,
            Vec2::new(SPRITE_W as f32, SPRITE_H as f32) * zoom,
        );
        ui.painter().rect_stroke(
            cell,
            0.0,
            Stroke::new(1.0, Color32::LIGHT_GREEN),
            egui::StrokeKind::Outside,
        );
    }
    clicked.or(grid_click)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ram() -> Box<[u8; 0x10000]> {
        Box::new([0; 0x10000])
    }

    #[test]
    fn character_rom_only_in_banks_0_and_2() {
        let mut mem = ram();
        mem[0x5000] = 0x11;
        mem[0x1000] = 0x22;
        let rom: Vec<u8> = (0..4096).map(|i| (i & 0xff) as u8 ^ 0x80).collect();
        for (bank, expected) in [(0x0000, 0x80), (0x4000, 0x11), (0x8000, 0x80), (0xc000, 0)] {
            let src = VicSource {
                ram: &mem,
                chargen: Some(&rom),
                bank,
            };
            assert_eq!(src.read(0x1000), expected, "bank {bank:04X}");
        }
        let src = VicSource {
            ram: &mem,
            chargen: Some(&rom),
            bank: 0,
        };
        assert_eq!(src.cpu_address(0x1008), Location::Chargen(0xd008));
        assert_eq!(src.cpu_address(0x0400), Location::Ram(0x0400));
        let src = VicSource {
            bank: 0x4000,
            ..src
        };
        assert_eq!(src.cpu_address(0x1008), Location::Ram(0x5008));
    }

    #[test]
    fn registers_give_addresses_and_mode() {
        let mut r = [0u8; VIC_REGS];
        r[0x18] = 0x15; // matrix $0400, characters $1000
        r[0x11] = 0x1b;
        let regs = Registers::new(&r);
        assert_eq!(
            (regs.matrix, regs.charset, regs.bitmap),
            (0x0400, 0x1000, 0)
        );
        assert!(!regs.bmm && !regs.ecm && !regs.mcm);
        r[0x18] = 0x38; // matrix $0C00, bitmap $2000
        r[0x11] = 0x3b;
        r[0x16] = 0xd8;
        let regs = Registers::new(&r);
        assert_eq!((regs.matrix, regs.bitmap), (0x0c00, 0x2000));
        assert!(regs.bmm && regs.mcm);
    }

    #[test]
    fn sprite_registers() {
        let mut r = [0u8; VIC_REGS];
        r[0x15] = 0x04;
        r[0x10] = 0x04;
        r[4] = 0x20;
        r[5] = 0x80;
        r[0x29] = 0xf7;
        r[0x1c] = 0x04;
        let s = sprite_info(&r, 2);
        assert!(s.enabled && s.multicolor && !s.expand_x);
        assert_eq!((s.x, s.y, s.color), (0x120, 0x80, 7));
        assert!(!sprite_info(&r, 1).enabled);
    }

    #[test]
    fn hires_and_multicolour_sprites() {
        let mut data = [0u8; 63];
        data[0] = 0b1000_0001;
        let hires = decode_sprite(&data, false, 5, [6, 7]);
        assert_eq!(
            &hires[0..8],
            &[5, CLEAR, CLEAR, CLEAR, CLEAR, CLEAR, CLEAR, 5]
        );
        data[0] = 0b0001_1011;
        let mc = decode_sprite(&data, true, 5, [6, 7]);
        assert_eq!(&mc[0..8], &[CLEAR, CLEAR, 6, 6, 5, 5, 7, 7]);
    }

    #[test]
    fn grid_places_each_block() {
        let mut mem = ram();
        mem[0x4000 + 64 * 17] = 0x80; // block 17: column 1, row 1
        let src = VicSource {
            ram: &mem,
            chargen: None,
            bank: 0x4000,
        };
        let grid = decode_sprite_grid(&src, false, [0, 0]);
        let w = 16 * GRID_CELL_W;
        assert_eq!(grid[GRID_CELL_H * w + GRID_CELL_W], 1);
        assert_eq!(grid.iter().filter(|&&p| p != CLEAR).count(), 1);
    }

    #[test]
    fn multicolour_bitmap_colours() {
        let mut mem = ram();
        mem[0x2000] = 0b0001_1011; // first byte of cell 0
        mem[0x0400] = 0x23; // %01 = 2, %10 = 3
        let mut color = Box::new([0u8; 0x400]);
        color[0] = 0x14; // %11 = 4 (low nibble)
        let src = VicSource {
            ram: &mem,
            chargen: None,
            bank: 0,
        };
        let px = decode_bitmap(&src, 0x2000, 0x0400, &color, 9, true);
        assert_eq!(&px[0..8], &[9, 9, 2, 2, 3, 3, 4, 4]);
        let px = decode_bitmap(&src, 0x2000, 0x0400, &color, 9, false);
        assert_eq!(&px[0..4], &[3, 3, 3, 2]);
    }

    #[test]
    fn text_screen_with_rom_characters() {
        let mut mem = ram();
        mem[0x0400] = 1; // "A"
        let mut rom = vec![0u8; 4096];
        rom[8] = 0xff; // first row of character 1
        let mut color = Box::new([0u8; 0x400]);
        color[0] = 14;
        let src = VicSource {
            ram: &mem,
            chargen: Some(&rom),
            bank: 0,
        };
        let mut r = [0u8; VIC_REGS];
        r[0x18] = 0x15;
        r[0x21] = 6;
        let regs = Registers::new(&r);
        let px = decode_screen(&src, regs.matrix, regs.charset, &color, &regs);
        assert_eq!(&px[0..8], &[14; 8]);
        assert_eq!(px[BITMAP_W], 6);
        // Extended colour: code $41 = character 1 on background 1.
        mem[0x0400] = 0x41;
        r[0x11] = 0x40;
        r[0x22] = 2;
        let src = VicSource {
            ram: &mem,
            chargen: Some(&rom),
            bank: 0,
        };
        let regs = Registers::new(&r);
        let px = decode_screen(&src, regs.matrix, regs.charset, &color, &regs);
        assert_eq!((px[0], px[BITMAP_W]), (14, 2));
    }

    #[test]
    fn charset_grid() {
        let mut mem = ram();
        mem[0x3000 + 8 * 17] = 0x80; // character 17: column 1, row 1
        let src = VicSource {
            ram: &mem,
            chargen: None,
            bank: 0,
        };
        let px = decode_charset(&src, 0x3000, false, [0, 0, 0, 1]);
        assert_eq!(px[8 * 128 + 8], 1);
        assert_eq!(px.iter().filter(|&&p| p == 1).count(), 1);
    }
}
