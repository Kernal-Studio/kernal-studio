//! Hires bitmap picture (decision 0046): 320×200 pixels, two colours per cell of
//! 8×8 pixels, as the VIC-II shows it in standard bitmap mode.
//!
//! The picture is kept in the machine's own layout, so it can always be shown
//! by a C64: a drawing that would need a third colour in a cell is settled when
//! it is painted, by a [`Clash`] rule.

use std::collections::BTreeMap;
use std::path::Path;

use c64_i18n::tr;
use serde::{Deserialize, Serialize};

use super::pixels::{Block, Picture, nearest};
use super::{GENERATED_MARK, byte_lines, hex, label_from, parse_hex_bytes};
use crate::indent::{tab_width, unit};

pub const EXTENSION: &str = "bitmap";
pub const WIDTH: usize = 320;
pub const HEIGHT: usize = 200;
pub const COLS: usize = WIDTH / 8;
pub const ROWS: usize = HEIGHT / 8;
/// Bytes of pixels, and of colours (screen memory).
pub const PIXEL_BYTES: usize = COLS * ROWS * 8;
pub const COLOR_BYTES: usize = COLS * ROWS;

/// A pixel to paint: x, y, C64 colour.
pub type Dot = (i32, i32, u8);

/// What happens to a third colour in a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clash {
    /// It is not painted.
    Deny,
    /// The cell keeps its two colours: colour 1 and colour 2 of the editor
    /// paint one each.
    Reuse { pens: [u8; 2] },
    /// It takes the place of the less used colour of the cell.
    Replace,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    /// 8 bytes per cell, cell after cell (the layout of the VIC-II).
    pixels: Vec<u8>,
    /// One byte per cell: colour of the set pixels (high nibble) and of the
    /// clear ones (low nibble).
    colors: Vec<u8>,
    pub border: u8,
    pub auto_export: bool,
}

impl Default for Bitmap {
    fn default() -> Self {
        Self {
            pixels: vec![0; PIXEL_BYTES],
            colors: vec![0x10; COLOR_BYTES],
            border: 0,
            auto_export: true,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct SavedBitmap {
    #[serde(default)]
    border: u8,
    #[serde(default = "yes")]
    auto_export: bool,
    /// 25 rows of 40 cells: set colour, clear colour.
    colors: Vec<String>,
    /// 200 lines of 40 bytes, from top to bottom.
    pixels: Vec<String>,
}

fn yes() -> bool {
    true
}

/// Colours used, each once.
fn distinct(colors: impl IntoIterator<Item = u8>) -> Vec<u8> {
    let mut out = Vec::new();
    for c in colors {
        if !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

impl Bitmap {
    /// Colour of a pixel.
    pub fn get(&self, x: usize, y: usize) -> u8 {
        let cell = y / 8 * COLS + x / 8;
        let set = self.pixels[cell * 8 + y % 8] & (0x80 >> (x % 8)) != 0;
        let colors = self.colors[cell];
        if set { colors >> 4 } else { colors & 15 }
    }

    /// Colours of the 64 pixels of a cell, line by line.
    fn cell(&self, cell: usize) -> [u8; 64] {
        let (left, top) = (cell % COLS * 8, cell / COLS * 8);
        std::array::from_fn(|i| self.get(left + i % 8, top + i / 8))
    }

    /// Colours the cell of a pixel shows, one or two.
    pub fn cell_colors(&self, x: usize, y: usize) -> Vec<u8> {
        distinct(self.cell(y / 8 * COLS + x / 8))
    }

    /// Writes a cell; false, and nothing written, if it has over two colours.
    fn set_cell(&mut self, cell: usize, new: &[u8; 64]) -> bool {
        let used = distinct(*new);
        let (set, clear) = (self.colors[cell] >> 4, self.colors[cell] & 15);
        // Colours stay in their nibble when possible.
        let (set, clear) = match used[..] {
            [c] if c == set || c == clear => (set, clear),
            [c] => (set, c),
            [a, b] if a == clear || b == set => (b, a),
            [a, b] if b == clear || a == set => (a, b),
            [a, b] => {
                let count = new.iter().filter(|&&c| c == a).count();
                if count >= 32 { (b, a) } else { (a, b) }
            }
            _ => return false,
        };
        self.colors[cell] = set << 4 | clear;
        for (line, row) in new.chunks(8).enumerate() {
            self.pixels[cell * 8 + line] = row
                .iter()
                .fold(0, |byte, &c| byte << 1 | u8::from(c != clear));
        }
        true
    }

    /// Paints pixels; those outside the picture are left out. All the dots of a
    /// cell are considered together, so that a change which leaves two colours
    /// or fewer in it is always made.
    pub fn paint(&mut self, dots: impl IntoIterator<Item = Dot>, clash: Clash) {
        let mut cells: BTreeMap<usize, Vec<(usize, u8)>> = BTreeMap::new();
        for (x, y, color) in dots {
            if (0..WIDTH as i32).contains(&x) && (0..HEIGHT as i32).contains(&y) {
                let (x, y) = (x as usize, y as usize);
                cells
                    .entry(y / 8 * COLS + x / 8)
                    .or_default()
                    .push((y % 8 * 8 + x % 8, color & 15));
            }
        }
        for (cell, dots) in cells {
            self.paint_cell(cell, &dots, clash);
        }
    }

    fn paint_cell(&mut self, cell: usize, dots: &[(usize, u8)], clash: Clash) {
        let before = self.cell(cell);
        let mut new = before;
        for &(i, c) in dots {
            new[i] = c;
        }
        if self.set_cell(cell, &new) {
            return;
        }

        let mut kept = distinct(before);
        let mut wanted = distinct(dots.iter().map(|d| d.1));
        // The most painted first (the sort is stable).
        wanted.sort_by_key(|c| std::cmp::Reverse(dots.iter().filter(|d| d.1 == *c).count()));
        new = before;
        let first: Vec<u8> = wanted.iter().copied().take(2).collect();
        for &c in &first {
            if kept.contains(&c) {
                continue;
            }
            if kept.len() < 2 {
                kept.push(c);
            } else if clash == Clash::Replace {
                let used = |c: u8| before.iter().filter(|&&b| b == c).count();
                let victim = (0..2)
                    .filter(|&i| !first.contains(&kept[i]))
                    .min_by_key(|&i| used(kept[i]));
                if let Some(i) = victim {
                    let old = std::mem::replace(&mut kept[i], c);
                    new.iter_mut().filter(|p| **p == old).for_each(|p| *p = c);
                }
            }
        }
        let other_than = |c: u8| if kept[0] == c { kept[1] } else { kept[0] };
        // The colour of the set pixels, then that of the clear ones.
        let mut pair = [kept[0], kept[1]];
        if pair[0] == self.colors[cell] & 15 || pair[1] == self.colors[cell] >> 4 {
            pair.swap(0, 1);
        }
        let map = |c: u8| -> Option<u8> {
            if kept.contains(&c) {
                return Some(c);
            }
            match clash {
                Clash::Deny => None,
                Clash::Reuse { pens } => Some(match pens.iter().position(|p| *p == c) {
                    Some(i) if kept.contains(&pens[1 - i]) => other_than(pens[1 - i]),
                    Some(i) => pair[i],
                    None => closest(c, &kept),
                }),
                Clash::Replace => Some(closest(c, &kept)),
            }
        };
        for &(i, c) in dots {
            if let Some(c) = map(c) {
                new[i] = c;
            }
        }
        self.set_cell(cell, &new);
    }

    /// In the cell of a pixel, gives `to` to all the pixels of its colour.
    pub fn recolor_cell(&mut self, x: usize, y: usize, to: u8) {
        let cell = y / 8 * COLS + x / 8;
        let from = self.get(x, y);
        self.recolor(cell, from, to);
    }

    /// Replaces a colour in the whole picture.
    pub fn replace_color(&mut self, from: u8, to: u8) {
        for cell in 0..COLOR_BYTES {
            self.recolor(cell, from, to);
        }
    }

    fn recolor(&mut self, cell: usize, from: u8, to: u8) {
        let old = self.cell(cell);
        self.set_cell(cell, &old.map(|c| if c == from { to } else { c }));
    }

    /// The pixels of one colour touching each other around (`x`, `y`).
    pub fn area(&self, x: usize, y: usize) -> Vec<(i32, i32)> {
        let color = self.get(x, y);
        let mut seen = vec![false; WIDTH * HEIGHT];
        let mut todo = vec![(x, y)];
        let mut out = Vec::new();
        seen[y * WIDTH + x] = true;
        while let Some((x, y)) = todo.pop() {
            out.push((x as i32, y as i32));
            let around = [
                (x.wrapping_sub(1), y),
                (x + 1, y),
                (x, y.wrapping_sub(1)),
                (x, y + 1),
            ];
            for (x, y) in around {
                if x < WIDTH && y < HEIGHT && !seen[y * WIDTH + x] && self.get(x, y) == color {
                    seen[y * WIDTH + x] = true;
                    todo.push((x, y));
                }
            }
        }
        out
    }

    /// Replaces the picture by the top-left 320×200 pixels of another one. Each
    /// cell takes the two C64 colours that fit it best; what is transparent or
    /// missing is black.
    pub fn import_picture(&mut self, picture: &Picture) {
        for cell in 0..COLOR_BYTES {
            let (left, top) = (cell % COLS * 8, cell / COLS * 8);
            let pixels: [[u8; 3]; 64] = std::array::from_fn(|i| {
                let (x, y) = (left + i % 8, top + i / 8);
                if x >= picture.width || y >= picture.height {
                    return [0; 3];
                }
                let [r, g, b, a] = picture.rgba[y * picture.width + x];
                if a < 128 { [0; 3] } else { [r, g, b] }
            });
            let distance: [[u32; 16]; 64] =
                pixels.map(|p| std::array::from_fn(|c| rgb_distance(p, c64_debug::PALETTE[c])));
            let error =
                |a: usize, b: usize| -> u32 { distance.iter().map(|d| d[a].min(d[b])).sum() };
            let (a, b) = (0..16)
                .flat_map(|a| (a + 1..16).map(move |b| (a, b)))
                .min_by_key(|&(a, b)| error(a, b))
                .unwrap_or((0, 1));
            let new = distance.map(|d| if d[a] <= d[b] { a as u8 } else { b as u8 });
            self.set_cell(cell, &new);
        }
    }

    /// Replaces the picture by the one of a file: the `.bin` of the export, Art
    /// Studio (load address $2000, pixels then colours) or Doodle (load address
    /// $5C00, colours then pixels).
    pub fn import_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        const TOTAL: usize = PIXEL_BYTES + COLOR_BYTES;
        /// Doodle keeps the whole kilobyte of screen memory.
        const DOODLE_PIXELS: usize = 1024;
        let (pixels, colors, border) = match bytes {
            [0x00, 0x5c, data @ ..] if data.len() >= DOODLE_PIXELS + PIXEL_BYTES => {
                (&data[DOODLE_PIXELS..], data, None)
            }
            _ => {
                let data = match bytes.len() {
                    TOTAL | 9001 => bytes,
                    9002..=9218 => &bytes[2..],
                    n => {
                        return Err(tr!(
                            "Not a hires picture ({size} bytes). Accepted formats: Art \
                             Studio, Doodle, .bin of an export.",
                            size = n
                        ));
                    }
                };
                (data, &data[PIXEL_BYTES..], data.get(TOTAL))
            }
        };
        self.pixels = pixels[..PIXEL_BYTES].to_vec();
        self.colors = colors[..COLOR_BYTES].to_vec();
        if let Some(border) = border {
            self.border = border & 15;
        }
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let saved: SavedBitmap = super::read_toml(path)?;
        if saved.pixels.len() != HEIGHT || saved.colors.len() != ROWS {
            return Err(tr!(
                "{path}: {height} lines of pixels and {rows} rows of colors expected",
                path = path.display(),
                height = HEIGHT,
                rows = ROWS
            ));
        }
        let mut out = Self {
            border: saved.border & 15,
            auto_export: saved.auto_export,
            ..Self::default()
        };
        for (y, line) in saved.pixels.iter().enumerate() {
            for (col, byte) in parse_hex_bytes(line, COLS)?.into_iter().enumerate() {
                out.pixels[(y / 8 * COLS + col) * 8 + y % 8] = byte;
            }
        }
        out.colors.clear();
        for row in &saved.colors {
            out.colors.extend(parse_hex_bytes(row, COLS)?);
        }
        Ok(out)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let line = |y: usize| {
            let bytes: Vec<u8> = (0..COLS)
                .map(|col| self.pixels[(y / 8 * COLS + col) * 8 + y % 8])
                .collect();
            hex(&bytes)
        };
        let saved = SavedBitmap {
            border: self.border,
            auto_export: self.auto_export,
            colors: self.colors.chunks(COLS).map(hex).collect(),
            pixels: (0..HEIGHT).map(line).collect(),
        };
        super::write_toml(path, &saved)
    }

    /// Pixels, colours, border: 9001 bytes.
    pub fn to_bin(&self) -> Vec<u8> {
        let mut out = self.pixels.clone();
        out.extend(&self.colors);
        out.push(self.border);
        out
    }

    /// Art Studio file: the same bytes after their load address, $2000.
    pub fn to_art_studio(&self) -> Vec<u8> {
        let mut out = vec![0x00, 0x20];
        out.extend(self.to_bin());
        out
    }

    pub fn to_png(&self) -> Result<Vec<u8>, png::EncodingError> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, WIDTH as u32, HEIGHT as u32);
        encoder.set_color(png::ColorType::Indexed);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_palette(c64_debug::PALETTE.concat());
        let mut writer = encoder.write_header()?;
        let pixels: Vec<u8> = (0..HEIGHT)
            .flat_map(|y| (0..WIDTH).map(move |x| self.get(x, y)))
            .collect();
        writer.write_image_data(&pixels)?;
        writer.finish()?;
        Ok(out)
    }

    pub fn to_asm(&self, source_name: &str) -> String {
        let prefix = label_from(source_name.split('.').next().unwrap_or(source_name));
        let indent = unit(tab_width());
        let mut out = vec![
            format!("{GENERATED_MARK} from {source_name}: edit the picture, not this file."),
            "// Hires bitmap, 320x200. Place at $2000 (or $6000, $A000, $E000): the VIC-II".into(),
            "// reads the pixels there; copy the colours to the screen memory, for example".into(),
            "// $0400. Then $D011 = $3B, $D016 = $08, $D018 = $18.".into(),
            format!(".label {prefix}_border = {}", self.border),
            format!("{prefix}_pixels:"),
        ];
        out.extend(byte_lines(&self.pixels, 16, &indent));
        out.push(format!(
            "// {COLOR_BYTES} colours: set pixels in the high nibble, clear ones in the low nibble."
        ));
        out.push(format!("{prefix}_colors:"));
        out.extend(byte_lines(&self.colors, COLS / 2, &indent));
        out.push(String::new());
        out.join("\n")
    }
}

fn rgb_distance(a: [u8; 3], b: [u8; 3]) -> u32 {
    (0..3).map(|i| u32::from(a[i].abs_diff(b[i])).pow(2)).sum()
}

/// The colour of `among` that looks most like `color`.
fn closest(color: u8, among: &[u8]) -> u8 {
    let pairs: Vec<(u8, u8)> = among.iter().map(|&c| (c, c)).collect();
    nearest(c64_debug::PALETTE[(color & 15) as usize], &pairs)
}

/// First line of an area copied to the system clipboard.
const CLIPBOARD_HEADER: &str = "C64 bitmap ";

/// Text of a block of C64 colours: a header, then one hexadecimal digit per
/// pixel.
pub fn block_to_text(block: &Block) -> String {
    let mut out = format!("{CLIPBOARD_HEADER}{}x{}\n", block.w, block.h);
    for row in block.cells.chunks(block.w) {
        out.extend(row.iter().map(|c| format!("{c:X}")));
        out.push('\n');
    }
    out
}

/// Reads [`block_to_text`], or the pixels of a sprite or character: their
/// background takes the second of `pens`, the others the first.
pub fn block_from_text(text: &str, pens: [u8; 2]) -> Option<Block> {
    if let Some(mut block) = Block::from_text(text) {
        for c in &mut block.cells {
            *c = if *c == 0 { pens[1] } else { pens[0] };
        }
        return Some(block);
    }
    let mut lines = text.lines();
    let size = lines.next()?.trim().strip_prefix(CLIPBOARD_HEADER)?;
    let (w, h) = size.split_once('x')?;
    let (w, h): (usize, usize) = (w.parse().ok()?, h.parse().ok()?);
    if !(1..=WIDTH).contains(&w) || !(1..=HEIGHT).contains(&h) {
        return None;
    }
    let mut cells = Vec::with_capacity(w * h);
    for _ in 0..h {
        let line = lines.next()?.trim();
        for c in line.chars() {
            cells.push(c.to_digit(16)? as u8);
        }
        if line.len() != w {
            return None;
        }
    }
    Some(Block { w, h, cells })
}

/// The block mirrored left-right or top-bottom.
pub fn mirrored(block: &Block, horizontal: bool) -> Block {
    let (w, h) = (block.w, block.h);
    let cells = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| {
            if horizontal {
                block.get(w - 1 - x, y)
            } else {
                block.get(x, h - 1 - y)
            }
        })
        .collect();
    Block { w, h, cells }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cell 0 black with a white line on top and one white pixel below.
    fn two_colors() -> Bitmap {
        let mut b = Bitmap::default();
        b.paint((0..8).map(|x| (x, 0, 1)), Clash::Deny);
        b
    }

    #[test]
    fn layout_of_the_vic() {
        let mut b = Bitmap::default();
        b.paint([(9, 10, 5), (-1, 0, 5), (320, 0, 5)], Clash::Deny);
        let bin = b.to_bin();
        assert_eq!(bin.len(), 9001);
        // Second cell of the second row, third line, second pixel.
        assert_eq!(bin[(40 + 1) * 8 + 2], 0x40);
        assert_eq!(bin[8000 + 41], 0x50);
        assert_eq!(bin.iter().filter(|&&v| v == 0x40).count(), 1);
        assert_eq!((b.get(9, 10), b.get(8, 10)), (5, 0));
    }

    #[test]
    fn third_color_in_a_cell() {
        let mut b = two_colors();
        b.paint([(3, 3, 2)], Clash::Deny);
        assert_eq!(b, two_colors(), "refused");

        // Pens red and black: black is in the cell, red paints its other colour.
        let pens = [2, 0];
        b.paint([(3, 3, 2)], Clash::Reuse { pens });
        assert_eq!(b.get(3, 3), 1);
        b.paint([(3, 3, 0)], Clash::Reuse { pens });
        assert_eq!(b, two_colors());
        // Neither pen is in the cell: set pixels, then clear ones.
        let pens = [2, 5];
        b.paint([(3, 3, 2), (0, 0, 5)], Clash::Reuse { pens });
        assert_eq!((b.get(3, 3), b.get(0, 0)), (1, 0));

        let mut b = two_colors();
        b.paint([(3, 3, 2)], Clash::Replace);
        assert_eq!((b.get(3, 3), b.get(0, 0), b.get(0, 1)), (2, 2, 0));
    }

    #[test]
    fn a_change_that_leaves_two_colors_is_always_made() {
        let mut b = two_colors();
        // The whole white line becomes red at once.
        b.paint((0..8).map(|x| (x, 0, 2)), Clash::Deny);
        assert_eq!(b.cell_colors(0, 0), [2, 0]);
        // A whole cell of two other colours.
        b.paint(
            (0..64).map(|i| (i % 8, i / 8, if i % 3 == 0 { 7 } else { 8 })),
            Clash::Deny,
        );
        assert_eq!(b.cell_colors(0, 0), [7, 8]);
    }

    #[test]
    fn every_rule_leaves_two_colors() {
        // Many colours over many cells: whatever the rule, what is read back is
        // what the C64 shows, and painted cells hold together.
        for clash in [Clash::Deny, Clash::Reuse { pens: [3, 4] }, Clash::Replace] {
            let mut b = two_colors();
            for step in 0..200i32 {
                b.paint(
                    (0..20).map(|i| {
                        (
                            step + i,
                            (step * 7 + i * i) % 40,
                            ((step + i * 5) % 16) as u8,
                        )
                    }),
                    clash,
                );
            }
            for cell in 0..COLOR_BYTES {
                assert!(distinct(b.cell(cell)).len() <= 2);
            }
        }
    }

    #[test]
    fn areas_and_colors() {
        let mut b = two_colors();
        assert_eq!(b.area(0, 0).len(), 8);
        assert_eq!(b.area(0, 1).len(), WIDTH * HEIGHT - 8);
        b.recolor_cell(0, 1, 6);
        assert_eq!((b.get(0, 7), b.get(8, 0), b.get(0, 0)), (6, 0, 1));
        b.replace_color(0, 11);
        assert_eq!((b.get(0, 7), b.get(8, 0)), (6, 11));
    }

    #[test]
    fn save_load_and_exports() {
        let tmp = crate::project::tests::TempDir::new();
        let path = tmp.0.join("title.bitmap");
        let mut b = two_colors();
        b.border = 6;
        b.auto_export = false;
        b.paint([(319, 199, 13)], Clash::Deny);
        b.save(&path).unwrap();
        assert_eq!(Bitmap::load(&path).unwrap(), b);

        let asm = b.to_asm("title.bitmap");
        assert!(asm.starts_with(GENERATED_MARK));
        assert!(asm.contains(".label title_border = 6"));
        assert!(asm.contains("title_pixels:") && asm.contains("title_colors:"));

        std::fs::write(&path, "colors = []\npixels = []\n").unwrap();
        assert!(Bitmap::load(&path).is_err());
    }

    #[test]
    fn import_of_files() {
        let mut b = two_colors();
        b.border = 3;
        for bytes in [b.to_bin(), b.to_art_studio()] {
            let mut read = Bitmap::default();
            read.import_bytes(&bytes).unwrap();
            assert_eq!(read, b);
        }
        let mut doodle = vec![0x00, 0x5c];
        doodle.extend(&b.colors);
        doodle.extend([0; 24]);
        doodle.extend(&b.pixels);
        let mut read = Bitmap::default();
        read.import_bytes(&doodle).unwrap();
        assert_eq!((&read.pixels, &read.colors), (&b.pixels, &b.colors));
        assert!(read.import_bytes(&[0; 100]).is_err());

        // A PNG export reads back as the same picture.
        let png = b.to_png().unwrap();
        let picture = Picture::decode(std::io::Cursor::new(png)).unwrap();
        let mut read = Bitmap::default();
        read.import_picture(&picture);
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                assert_eq!(read.get(x, y), b.get(x, y));
            }
        }
    }

    #[test]
    fn copied_blocks() {
        let block = Block {
            w: 2,
            h: 2,
            cells: vec![0, 15, 7, 1],
        };
        let text = block_to_text(&block);
        assert_eq!(text, "C64 bitmap 2x2\n0F\n71\n");
        assert_eq!(block_from_text(&text, [1, 0]), Some(block.clone()));
        assert_eq!(
            block_from_text("C64 pixels 2x1\n02\n", [5, 6])
                .unwrap()
                .cells,
            [6, 5]
        );
        assert_eq!(block_from_text("C64 bitmap 2x1\n0\n", [1, 0]), None);
        assert_eq!(mirrored(&block, true).cells, [15, 0, 1, 7]);
        assert_eq!(mirrored(&block, false).cells, [7, 1, 0, 15]);
    }
}
