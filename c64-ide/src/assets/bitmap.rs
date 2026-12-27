//! Bitmap picture (decision 0046), as the VIC-II shows it: hires, 320×200 pixels
//! and two colours per cell of 8×8, or multicolour, 160×200 pixels twice as wide,
//! three colours per cell and a background common to all.
//!
//! The picture is kept in the machine's own layout, so it can always be shown
//! by a C64: a drawing that would need too many colours in a cell is settled
//! when it is painted, by a [`Clash`] rule.

use std::collections::BTreeMap;
use std::path::Path;

use c64_i18n::tr;
use serde::{Deserialize, Serialize};

use super::pixels::{Block, Picture, nearest};
use super::{GENERATED_MARK, byte_lines, hex, label_from, parse_hex_bytes};
use crate::indent::{tab_width, unit};

pub const EXTENSION: &str = "bitmap";
/// Size on the screen: a multicolour picture has half as many pixels across,
/// see [`Bitmap::width`].
pub const WIDTH: usize = 320;
pub const HEIGHT: usize = 200;
pub const COLS: usize = WIDTH / 8;
pub const ROWS: usize = HEIGHT / 8;
/// Bytes of pixels, and of colours (screen memory).
pub const PIXEL_BYTES: usize = COLS * ROWS * 8;
pub const COLOR_BYTES: usize = COLS * ROWS;

/// A pixel to paint: x, y, C64 colour.
pub type Dot = (i32, i32, u8);

/// What happens to a colour too many in a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clash {
    /// It is not painted.
    Deny,
    /// The cell keeps its two colours: colour 1 and colour 2 of the editor
    /// paint one each. In multicolour, the nearest one is painted.
    Reuse { pens: [u8; 2] },
    /// It takes the place of the less used colour of the cell.
    Replace,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    /// 8 bytes per cell, cell after cell (the layout of the VIC-II).
    pixels: Vec<u8>,
    /// One byte per cell: colour of the set pixels (high nibble) and of the
    /// clear ones (low nibble); in multicolour, of the pairs 01 and 10.
    colors: Vec<u8>,
    multicolor: bool,
    /// Colour RAM, one byte per cell: the pairs 11 of a multicolour picture.
    color_ram: Vec<u8>,
    /// Colour of the pairs 00 of a multicolour picture.
    pub background: u8,
    pub border: u8,
    pub auto_export: bool,
}

impl Default for Bitmap {
    fn default() -> Self {
        Self {
            pixels: vec![0; PIXEL_BYTES],
            colors: vec![0x10; COLOR_BYTES],
            multicolor: false,
            color_ram: vec![0; COLOR_BYTES],
            background: 0,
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    multicolor: bool,
    /// Only in multicolour, like `color_ram`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    background: Option<u8>,
    /// 25 rows of 40 cells: set colour, clear colour.
    colors: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    color_ram: Vec<String>,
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
    pub fn multicolor(&self) -> bool {
        self.multicolor
    }

    /// Pixels across: 320, or 160 in multicolour.
    pub fn width(&self) -> usize {
        WIDTH / self.pixel_width()
    }

    /// Width of a pixel on the screen, 1 or 2.
    pub fn pixel_width(&self) -> usize {
        if self.multicolor { 2 } else { 1 }
    }

    /// Pixels across a cell, 8 or 4.
    pub fn cell_width(&self) -> usize {
        8 / self.pixel_width()
    }

    /// Colours a cell may have, beside the background in multicolour.
    fn capacity(&self) -> usize {
        if self.multicolor { 3 } else { 2 }
    }

    fn cell_at(&self, x: usize, y: usize) -> usize {
        y / 8 * COLS + x / self.cell_width()
    }

    /// Colour of a pixel.
    pub fn get(&self, x: usize, y: usize) -> u8 {
        let cell = self.cell_at(x, y);
        let byte = self.pixels[cell * 8 + y % 8];
        let colors = self.colors[cell];
        if self.multicolor {
            return match byte >> (6 - x % 4 * 2) & 3 {
                0 => self.background,
                1 => colors >> 4,
                2 => colors & 15,
                _ => self.color_ram[cell],
            };
        }
        let set = byte & (0x80 >> (x % 8)) != 0;
        if set { colors >> 4 } else { colors & 15 }
    }

    /// Colours of the pixels of a cell, line by line.
    fn cell(&self, cell: usize) -> Vec<u8> {
        let w = self.cell_width();
        let (left, top) = (cell % COLS * w, cell / COLS * 8);
        (0..w * 8)
            .map(|i| self.get(left + i % w, top + i / w))
            .collect()
    }

    /// Colours the cell of a pixel shows, one to four.
    pub fn cell_colors(&self, x: usize, y: usize) -> Vec<u8> {
        distinct(self.cell(self.cell_at(x, y)))
    }

    /// The colours that take a place in the cell: all but the common background.
    fn own_colors(&self, colors: impl IntoIterator<Item = u8>) -> Vec<u8> {
        let mut out = distinct(colors);
        out.retain(|&c| !self.multicolor || c != self.background);
        out
    }

    /// Writes a cell; false, and nothing written, if it has too many colours.
    fn set_cell(&mut self, cell: usize, new: &[u8]) -> bool {
        if self.multicolor {
            return self.set_multicolor_cell(cell, new);
        }
        let used = distinct(new.iter().copied());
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

    fn set_multicolor_cell(&mut self, cell: usize, new: &[u8]) -> bool {
        let used = self.own_colors(new.iter().copied());
        if used.len() > 3 {
            return false;
        }
        // Colours of the pairs 01, 10 and 11: each stays in its place when
        // possible, the others take the places left.
        let old = [
            self.colors[cell] >> 4,
            self.colors[cell] & 15,
            self.color_ram[cell],
        ];
        let mut places: [Option<u8>; 3] = [None; 3];
        for &c in &used {
            if let Some(i) = old.iter().position(|&o| o == c) {
                places[i] = Some(c);
            }
        }
        for &c in &used {
            if !places.contains(&Some(c))
                && let Some(free) = places.iter_mut().find(|p| p.is_none())
            {
                *free = Some(c);
            }
        }
        let pair = |c: u8| {
            let place = places.iter().position(|&p| p == Some(c));
            place.map_or(0, |i| i as u8 + 1)
        };
        for (line, row) in new.chunks(4).enumerate() {
            self.pixels[cell * 8 + line] = row.iter().fold(0, |byte, &c| byte << 2 | pair(c));
        }
        let color = |i: usize| places[i].unwrap_or(old[i]);
        self.colors[cell] = color(0) << 4 | color(1);
        self.color_ram[cell] = color(2);
        true
    }

    /// Paints pixels; those outside the picture are left out. All the dots of a
    /// cell are considered together, so that a change which leaves few enough
    /// colours in it is always made.
    pub fn paint(&mut self, dots: impl IntoIterator<Item = Dot>, clash: Clash) {
        let mut cells: BTreeMap<usize, Vec<(usize, u8)>> = BTreeMap::new();
        let w = self.cell_width();
        for (x, y, color) in dots {
            if (0..self.width() as i32).contains(&x) && (0..HEIGHT as i32).contains(&y) {
                let (x, y) = (x as usize, y as usize);
                cells
                    .entry(self.cell_at(x, y))
                    .or_default()
                    .push((y % 8 * w + x % w, color & 15));
            }
        }
        for (cell, dots) in cells {
            self.paint_cell(cell, &dots, clash);
        }
    }

    fn paint_cell(&mut self, cell: usize, dots: &[(usize, u8)], clash: Clash) {
        let before = self.cell(cell);
        let mut new = before.clone();
        for &(i, c) in dots {
            new[i] = c;
        }
        if self.set_cell(cell, &new) {
            return;
        }

        let capacity = self.capacity();
        let mut kept = self.own_colors(before.iter().copied());
        let mut wanted = self.own_colors(dots.iter().map(|d| d.1));
        // The most painted first (the sort is stable).
        wanted.sort_by_key(|c| std::cmp::Reverse(dots.iter().filter(|d| d.1 == *c).count()));
        new = before.clone();
        let first: Vec<u8> = wanted.iter().copied().take(capacity).collect();
        for &c in &first {
            if kept.contains(&c) {
                continue;
            }
            if kept.len() < capacity {
                kept.push(c);
            } else if clash == Clash::Replace {
                let used = |c: u8| before.iter().filter(|&&b| b == c).count();
                let victim = (0..capacity)
                    .filter(|&i| !first.contains(&kept[i]))
                    .min_by_key(|&i| used(kept[i]));
                if let Some(i) = victim {
                    let old = std::mem::replace(&mut kept[i], c);
                    new.iter_mut().filter(|p| **p == old).for_each(|p| *p = c);
                }
            }
        }
        // The common background can be painted in every cell.
        let mut shown = kept.clone();
        if self.multicolor {
            shown.push(self.background);
        }
        let other_than = |c: u8| if kept[0] == c { kept[1] } else { kept[0] };
        // The colour of the set pixels, then that of the clear ones.
        let mut pair = [kept[0], kept[1]];
        if pair[0] == self.colors[cell] & 15 || pair[1] == self.colors[cell] >> 4 {
            pair.swap(0, 1);
        }
        let map = |c: u8| -> Option<u8> {
            if shown.contains(&c) {
                return Some(c);
            }
            match clash {
                Clash::Deny => None,
                Clash::Reuse { .. } if self.multicolor => Some(closest(c, &shown)),
                Clash::Reuse { pens } => Some(match pens.iter().position(|p| *p == c) {
                    Some(i) if kept.contains(&pens[1 - i]) => other_than(pens[1 - i]),
                    Some(i) => pair[i],
                    None => closest(c, &kept),
                }),
                Clash::Replace => Some(closest(c, &shown)),
            }
        };
        for &(i, c) in dots {
            if let Some(c) = map(c) {
                new[i] = c;
            }
        }
        self.set_cell(cell, &new);
    }

    /// In the cell of a pixel, gives `to` to all the pixels of its colour. Those
    /// of the common background are left if the cell already has three others.
    pub fn recolor_cell(&mut self, x: usize, y: usize, to: u8) {
        let cell = self.cell_at(x, y);
        let from = self.get(x, y);
        self.recolor(cell, from, to);
    }

    /// Replaces a colour in the whole picture.
    pub fn replace_color(&mut self, from: u8, to: u8) {
        let cells: Vec<Vec<u8>> = (0..COLOR_BYTES).map(|cell| self.cell(cell)).collect();
        if self.background == from {
            self.background = to;
        }
        for (cell, mut colors) in cells.into_iter().enumerate() {
            colors
                .iter_mut()
                .filter(|c| **c == from)
                .for_each(|c| *c = to);
            self.set_cell(cell, &colors);
        }
    }

    fn recolor(&mut self, cell: usize, from: u8, to: u8) {
        let mut colors = self.cell(cell);
        colors
            .iter_mut()
            .filter(|c| **c == from)
            .for_each(|c| *c = to);
        self.set_cell(cell, &colors);
    }

    /// The pixels of one colour touching each other around (`x`, `y`).
    pub fn area(&self, x: usize, y: usize) -> Vec<(i32, i32)> {
        let color = self.get(x, y);
        let width = self.width();
        let mut seen = vec![false; width * HEIGHT];
        let mut todo = vec![(x, y)];
        let mut out = Vec::new();
        seen[y * width + x] = true;
        while let Some((x, y)) = todo.pop() {
            out.push((x as i32, y as i32));
            let around = [
                (x.wrapping_sub(1), y),
                (x + 1, y),
                (x, y.wrapping_sub(1)),
                (x, y + 1),
            ];
            for (x, y) in around {
                if x < width && y < HEIGHT && !seen[y * width + x] && self.get(x, y) == color {
                    seen[y * width + x] = true;
                    todo.push((x, y));
                }
            }
        }
        out
    }

    /// Changes the mode and keeps the drawing as far as possible: two pixels
    /// become a wide one, or each cell keeps its two best colours.
    pub fn set_multicolor(&mut self, on: bool) {
        if on == self.multicolor {
            return;
        }
        let cells: Vec<Vec<Distances>> = (0..COLOR_BYTES)
            .map(|cell| {
                let colors = self.cell(cell);
                let count = |c: u8| colors.iter().filter(|&&o| o == c).count();
                let new: Vec<u8> = if on {
                    // The rarer colour of the two, for thin lines to remain.
                    let pick = |p: &[u8]| {
                        if count(p[1]) < count(p[0]) {
                            p[1]
                        } else {
                            p[0]
                        }
                    };
                    colors.chunks(2).map(pick).collect()
                } else {
                    colors.iter().flat_map(|&c| [c, c]).collect()
                };
                new.into_iter()
                    .map(|c| distances(c64_debug::PALETTE[c as usize]))
                    .collect()
            })
            .collect();
        self.multicolor = on;
        self.fit(&cells);
    }

    /// Replaces the picture by the top-left 320×200 pixels of another one, or by
    /// the whole of a narrow one (160 pixels) in multicolour. Each cell takes the
    /// C64 colours that fit it best, and a multicolour picture the best common
    /// background; what is transparent or missing is black.
    pub fn import_picture(&mut self, picture: &Picture) {
        let at = |x: usize, y: usize| {
            if x >= picture.width || y >= picture.height {
                return [0; 3];
            }
            let [r, g, b, a] = picture.rgba[y * picture.width + x];
            if a < 128 { [0; 3] } else { [r, g, b] }
        };
        let w = self.cell_width();
        let wide = self.multicolor && picture.width > WIDTH / 2;
        let cells: Vec<Vec<Distances>> = (0..COLOR_BYTES)
            .map(|cell| {
                (0..w * 8)
                    .map(|i| (cell % COLS * w + i % w, cell / COLS * 8 + i / w))
                    .map(|(x, y)| {
                        if !wide {
                            return distances(at(x, y));
                        }
                        let (a, b) = (distances(at(2 * x, y)), distances(at(2 * x + 1, y)));
                        std::array::from_fn(|c| a[c] + b[c])
                    })
                    .collect()
            })
            .collect();
        self.fit(&cells);
    }

    /// Gives each cell the colours with the least error, from the distances of
    /// its pixels to the 16 colours.
    fn fit(&mut self, cells: &[Vec<Distances>]) {
        if !self.multicolor {
            for (cell, pixels) in cells.iter().enumerate() {
                let error =
                    |a: usize, b: usize| -> u32 { pixels.iter().map(|d| d[a].min(d[b])).sum() };
                let (a, b) = (0..16)
                    .flat_map(|a| (a + 1..16).map(move |b| (a, b)))
                    .min_by_key(|&(a, b)| error(a, b))
                    .unwrap_or((0, 1));
                self.set_cell(cell, &nearest_of(pixels, &[a, b]));
            }
            return;
        }
        // The best four colours of each cell for each possible background, then
        // the background with the least error; the most used one if several do.
        let best: Vec<[(u32, [usize; 4]); 16]> = cells.iter().map(|c| best_fours(c)).collect();
        let all: Vec<usize> = (0..16).collect();
        let mut used = [0usize; 16];
        for c in cells.iter().flat_map(|pixels| nearest_of(pixels, &all)) {
            used[c as usize] += 1;
        }
        let background = (0..16)
            .min_by_key(|&c| {
                let error: u64 = best.iter().map(|b| u64::from(b[c].0)).sum();
                (error, std::cmp::Reverse(used[c]))
            })
            .unwrap_or(0);
        self.background = background as u8;
        for (cell, pixels) in cells.iter().enumerate() {
            self.set_cell(cell, &nearest_of(pixels, &best[cell][background].1));
        }
    }

    /// Replaces the picture by the one of a file, and takes its mode: the `.bin`
    /// of the export; Art Studio (load address $2000, pixels then colours) or
    /// Doodle (load address $5C00, colours then pixels); in multicolour, Koala
    /// Painter or Advanced Art Studio.
    pub fn import_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        const HIRES: usize = PIXEL_BYTES + COLOR_BYTES;
        const KOALA: usize = HIRES + COLOR_BYTES;
        /// Doodle keeps the whole kilobyte of screen memory.
        const DOODLE_PIXELS: usize = 1024;
        /// Advanced Art Studio: border, background and 14 bytes before the
        /// colour RAM.
        const ADVANCED: usize = 2 + KOALA + 16;
        // Pixels, screen memory, (colour RAM, background), border.
        type Parts<'a> = (&'a [u8], &'a [u8], Option<(&'a [u8], u8)>, Option<u8>);
        let (pixels, colors, multicolor, border): Parts = match bytes {
            [0x00, 0x5c, data @ ..]
                if (DOODLE_PIXELS + PIXEL_BYTES..KOALA).contains(&data.len()) =>
            {
                (&data[DOODLE_PIXELS..], data, None, None)
            }
            [0x00, 0x20, data @ ..] if bytes.len() == ADVANCED => (
                data,
                &data[PIXEL_BYTES..],
                Some((&data[HIRES + 16..], data[HIRES + 1])),
                Some(data[HIRES]),
            ),
            _ => {
                let data = match bytes.len() {
                    9000 | 9001 | 10001 | 10002 => bytes,
                    9002..=9218 | 10003..=10242 => &bytes[2..],
                    n => {
                        return Err(tr!(
                            "Not a picture of the C64 ({size} bytes). Accepted formats: Art \
                             Studio, Doodle, Koala Painter, .bin of an export.",
                            size = n
                        ));
                    }
                };
                let colors = &data[PIXEL_BYTES..];
                if data.len() > KOALA {
                    // Only the `.bin` of an export has a border.
                    let border = (bytes.len() == KOALA + 2).then(|| data[KOALA + 1]);
                    (data, colors, Some((&data[HIRES..], data[KOALA])), border)
                } else {
                    (data, colors, None, data.get(HIRES).copied())
                }
            }
        };
        self.pixels = pixels[..PIXEL_BYTES].to_vec();
        self.colors = colors[..COLOR_BYTES].to_vec();
        self.multicolor = multicolor.is_some();
        if let Some((color_ram, background)) = multicolor {
            // Only four bits of the colour RAM exist.
            self.color_ram = color_ram[..COLOR_BYTES].iter().map(|c| c & 15).collect();
            self.background = background & 15;
        }
        if let Some(border) = border {
            self.border = border & 15;
        }
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let saved: SavedBitmap = super::read_toml(path)?;
        if saved.pixels.len() != HEIGHT
            || saved.colors.len() != ROWS
            || (saved.multicolor && saved.color_ram.len() != ROWS)
        {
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
            multicolor: saved.multicolor,
            background: saved.background.unwrap_or(0) & 15,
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
        if out.multicolor {
            out.color_ram.clear();
            for row in &saved.color_ram {
                let row = parse_hex_bytes(row, COLS)?;
                out.color_ram.extend(row.iter().map(|c| c & 15));
            }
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
            multicolor: self.multicolor,
            background: self.multicolor.then_some(self.background),
            colors: self.colors.chunks(COLS).map(hex).collect(),
            color_ram: if self.multicolor {
                self.color_ram.chunks(COLS).map(hex).collect()
            } else {
                Vec::new()
            },
            pixels: (0..HEIGHT).map(line).collect(),
        };
        super::write_toml(path, &saved)
    }

    /// Pixels, colours, border: 9001 bytes. In multicolour, pixels, screen
    /// memory, colour RAM, background, border: 10002 bytes.
    pub fn to_bin(&self) -> Vec<u8> {
        let mut out = self.pixels.clone();
        out.extend(&self.colors);
        if self.multicolor {
            out.extend(&self.color_ram);
            out.push(self.background);
        }
        out.push(self.border);
        out
    }

    /// The file of the drawing program of the mode: Art Studio, the bytes of the
    /// `.bin` after their load address, $2000; or Koala Painter, address $6000 and
    /// no border.
    pub fn to_native(&self) -> Vec<u8> {
        let mut out = vec![0x00, if self.multicolor { 0x60 } else { 0x20 }];
        out.extend(self.to_bin());
        if self.multicolor {
            out.pop();
        }
        out
    }

    /// 320×200 pixels in both modes.
    pub fn to_png(&self) -> Result<Vec<u8>, png::EncodingError> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, WIDTH as u32, HEIGHT as u32);
        encoder.set_color(png::ColorType::Indexed);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_palette(c64_debug::PALETTE.concat());
        let mut writer = encoder.write_header()?;
        let pixels: Vec<u8> = (0..HEIGHT)
            .flat_map(|y| (0..WIDTH).map(move |x| self.get(x / self.pixel_width(), y)))
            .collect();
        writer.write_image_data(&pixels)?;
        writer.finish()?;
        Ok(out)
    }

    pub fn to_asm(&self, source_name: &str) -> String {
        let prefix = label_from(source_name.split('.').next().unwrap_or(source_name));
        let indent = unit(tab_width());
        let mut out = vec![format!(
            "{GENERATED_MARK} from {source_name}: edit the picture, not this file."
        )];
        let about: &[&str] = if self.multicolor {
            &[
                "// Multicolour bitmap, 160x200. Place at $2000 (or $6000, $A000, $E000): the",
                "// VIC-II reads the pixels there; copy the colours to the screen memory, for",
                "// example $0400, and the colour RAM bytes to $D800. Then $D021 = background,",
                "// $D011 = $3B, $D016 = $18, $D018 = $18.",
            ]
        } else {
            &[
                "// Hires bitmap, 320x200. Place at $2000 (or $6000, $A000, $E000): the VIC-II",
                "// reads the pixels there; copy the colours to the screen memory, for example",
                "// $0400. Then $D011 = $3B, $D016 = $08, $D018 = $18.",
            ]
        };
        out.extend(about.iter().map(|line| (*line).to_owned()));
        out.push(format!(".label {prefix}_border = {}", self.border));
        if self.multicolor {
            out.push(format!(".label {prefix}_background = {}", self.background));
        }
        out.push(format!("{prefix}_pixels:"));
        out.extend(byte_lines(&self.pixels, 16, &indent));
        let (high, low) = if self.multicolor {
            ("pairs 01", "pairs 10")
        } else {
            ("set pixels", "clear ones")
        };
        out.push(format!(
            "// {COLOR_BYTES} colours: {high} in the high nibble, {low} in the low nibble."
        ));
        out.push(format!("{prefix}_colors:"));
        out.extend(byte_lines(&self.colors, COLS / 2, &indent));
        if self.multicolor {
            out.push(format!("// {COLOR_BYTES} bytes of colour RAM: pairs 11."));
            out.push(format!("{prefix}_color_ram:"));
            out.extend(byte_lines(&self.color_ram, COLS / 2, &indent));
        }
        out.push(String::new());
        out.join("\n")
    }
}

fn rgb_distance(a: [u8; 3], b: [u8; 3]) -> u32 {
    (0..3).map(|i| u32::from(a[i].abs_diff(b[i])).pow(2)).sum()
}

/// Distance of a pixel to each C64 colour.
type Distances = [u32; 16];

fn distances(rgb: [u8; 3]) -> Distances {
    let rgb = c64_debug::from_simple_palette(rgb);
    std::array::from_fn(|c| rgb_distance(rgb, c64_debug::PALETTE[c]))
}

/// The nearest colour of `among` for each pixel.
fn nearest_of(pixels: &[Distances], among: &[usize]) -> Vec<u8> {
    let nearest = |d: &Distances| among.iter().copied().min_by_key(|&c| d[c]).unwrap_or(0);
    pixels.iter().map(|d| nearest(d) as u8).collect()
}

/// For each colour, the four colours with it that leave the least error in a
/// cell, and this error.
fn best_fours(pixels: &[Distances]) -> [(u32, [usize; 4]); 16] {
    // Pixels alike are counted once, with their weight.
    let mut weighted: Vec<(Distances, u32)> = Vec::new();
    for d in pixels {
        match weighted.iter_mut().find(|(other, _)| other == d) {
            Some((_, n)) => *n += 1,
            None => weighted.push((*d, 1)),
        }
    }
    let mut best = [(u32::MAX, [0; 4]); 16];
    for a in 0..16 {
        for b in a + 1..16 {
            let pair: Vec<(u32, &Distances, u32)> = weighted
                .iter()
                .map(|(d, n)| (d[a].min(d[b]), d, *n))
                .collect();
            for c in b + 1..16 {
                for e in c + 1..16 {
                    let error = pair
                        .iter()
                        .map(|(ab, d, n)| ab.min(&d[c].min(d[e])) * n)
                        .sum();
                    for color in [a, b, c, e] {
                        if error < best[color].0 {
                            best[color] = (error, [a, b, c, e]);
                        }
                    }
                }
            }
        }
    }
    best
}

/// The colour of `among` that looks most like `color`.
fn closest(color: u8, among: &[u8]) -> u8 {
    let pairs: Vec<(u8, u8)> = among.iter().map(|&c| (c, c)).collect();
    nearest(c64_debug::PALETTE[(color & 15) as usize], &pairs)
}

/// First line of an area copied to the system clipboard.
const CLIPBOARD_HEADER: &str = "C64 bitmap ";

/// End of this line when the pixels are those of a multicolour picture.
const CLIPBOARD_WIDE: &str = " multicolor";

/// Text of a block of C64 colours: a header, then one hexadecimal digit per
/// pixel. `wide`: pixels of a multicolour picture.
pub fn block_to_text(block: &Block, wide: bool) -> String {
    let end = if wide { CLIPBOARD_WIDE } else { "" };
    let mut out = format!("{CLIPBOARD_HEADER}{}x{}{end}\n", block.w, block.h);
    for row in block.cells.chunks(block.w) {
        out.extend(row.iter().map(|c| format!("{c:X}")));
        out.push('\n');
    }
    out
}

/// Reads [`block_to_text`], or the pixels of a sprite or character: their
/// background takes the second of `pens`, the others the first. An area of the
/// other mode keeps its size on the screen (`wide`: for a multicolour picture).
pub fn block_from_text(text: &str, pens: [u8; 2], wide: bool) -> Option<Block> {
    if let Some(mut block) = Block::from_text(text) {
        for c in &mut block.cells {
            *c = if *c == 0 { pens[1] } else { pens[0] };
        }
        return Some(block);
    }
    let mut lines = text.lines();
    let size = lines.next()?.trim().strip_prefix(CLIPBOARD_HEADER)?;
    let (size, from_wide) = match size.strip_suffix(CLIPBOARD_WIDE) {
        Some(size) => (size, true),
        None => (size, false),
    };
    let (w, h) = size.split_once('x')?;
    let (w, h): (usize, usize) = (w.parse().ok()?, h.parse().ok()?);
    let widest = if from_wide { WIDTH / 2 } else { WIDTH };
    if !(1..=widest).contains(&w) || !(1..=HEIGHT).contains(&h) {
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
    Some(match (from_wide, wide) {
        (true, false) => Block {
            w: w * 2,
            h,
            cells: cells.iter().flat_map(|&c| [c, c]).collect(),
        },
        (false, true) => Block {
            w: w.div_ceil(2),
            h,
            cells: cells
                .chunks(w)
                .flat_map(|row| row.iter().step_by(2).copied())
                .collect(),
        },
        _ => Block { w, h, cells },
    })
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
        for bytes in [b.to_bin(), b.to_native()] {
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
        let text = block_to_text(&block, false);
        assert_eq!(text, "C64 bitmap 2x2\n0F\n71\n");
        assert_eq!(block_from_text(&text, [1, 0], false), Some(block.clone()));
        assert_eq!(
            block_from_text("C64 pixels 2x1\n02\n", [5, 6], false)
                .unwrap()
                .cells,
            [6, 5]
        );
        assert_eq!(block_from_text("C64 bitmap 2x1\n0\n", [1, 0], false), None);
        assert_eq!(mirrored(&block, true).cells, [15, 0, 1, 7]);
        assert_eq!(mirrored(&block, false).cells, [7, 1, 0, 15]);
    }

    fn multicolor() -> Bitmap {
        let mut b = Bitmap::default();
        b.set_multicolor(true);
        b.background = 6;
        // Three colours beside the background in the first cell.
        b.paint([(0, 0, 1), (1, 0, 2), (2, 0, 3)], Clash::Deny);
        b
    }

    #[test]
    fn multicolor_layout_of_the_vic() {
        let b = multicolor();
        assert_eq!((b.width(), b.cell_width()), (160, 4));
        assert_eq!([0, 1, 2, 3].map(|x| b.get(x, 0)), [1, 2, 3, 6]);
        assert_eq!(b.cell_colors(0, 0), [1, 2, 3, 6]);
        let bin = b.to_bin();
        assert_eq!(bin.len(), 10002);
        // What the VIC-II would read is what is shown.
        let color = |pair: u8| match pair {
            0 => bin[10000],
            1 => bin[8000] >> 4,
            2 => bin[8000] & 15,
            _ => bin[9000],
        };
        let pairs = [6, 4, 2, 0].map(|shift| color(bin[0] >> shift & 3));
        assert_eq!(pairs, [1, 2, 3, 6]);
        // The background is common: its pixels follow it.
        let mut b = b;
        b.background = 11;
        assert_eq!((b.get(3, 0), b.get(159, 199)), (11, 11));
    }

    #[test]
    fn color_too_many_in_a_multicolor_cell() {
        let mut b = multicolor();
        b.paint([(0, 5, 7)], Clash::Deny);
        assert_eq!(b, multicolor(), "refused");
        b.paint([(0, 0, 6)], Clash::Deny);
        assert_eq!(b.get(0, 0), 6, "the background is always allowed");

        let mut b = multicolor();
        b.paint([(0, 5, 10)], Clash::Reuse { pens: [10, 0] });
        assert!([1, 2, 3, 6].contains(&b.get(0, 5)));
        assert_eq!(b.cell_colors(0, 0).len(), 4);

        let mut b = multicolor();
        b.paint([(0, 1, 1), (1, 1, 2)], Clash::Deny);
        b.paint([(0, 5, 7)], Clash::Replace);
        // The less used one gives its place; the background stays.
        assert_eq!([0, 1, 2, 3].map(|x| b.get(x, 0)), [1, 2, 7, 6]);
        assert_eq!(b.get(0, 5), 7);

        for clash in [Clash::Deny, Clash::Reuse { pens: [3, 4] }, Clash::Replace] {
            let mut b = multicolor();
            for step in 0..200i32 {
                b.paint(
                    (0..20).map(|i| {
                        let color = (step + i * 5) % 16;
                        (step + i, (step * 7 + i * i) % 40, color as u8)
                    }),
                    clash,
                );
            }
            for cell in 0..COLOR_BYTES {
                assert!(b.own_colors(b.cell(cell)).len() <= 3);
            }
        }
    }

    #[test]
    fn colors_of_a_multicolor_picture() {
        let mut b = multicolor();
        b.recolor_cell(3, 0, 9);
        assert_eq!(b, multicolor(), "no room for a fourth colour");
        b.recolor_cell(0, 0, 9);
        assert_eq!((b.get(0, 0), b.get(3, 0)), (9, 6));
        b.replace_color(6, 2);
        assert_eq!((b.background, b.get(3, 0), b.get(100, 100)), (2, 2, 2));
        assert_eq!((b.get(0, 0), b.get(2, 0)), (9, 3));
        assert_eq!(b.area(100, 100).len(), 160 * 200 - 2);
    }

    #[test]
    fn multicolor_files() {
        let tmp = crate::project::tests::TempDir::new();
        let path = tmp.0.join("title.bitmap");
        let mut b = multicolor();
        b.border = 5;
        b.paint([(159, 199, 13)], Clash::Deny);
        b.save(&path).unwrap();
        assert_eq!(Bitmap::load(&path).unwrap(), b);
        // A hires picture keeps the file it always had.
        two_colors().save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("multicolor") && !text.contains("background"));
        assert!(!text.contains("color_ram"));

        let asm = b.to_asm("title.bitmap");
        assert!(asm.contains(".label title_background = 6"));
        assert!(asm.contains("title_color_ram:"));

        let koala = b.to_native();
        assert_eq!((koala.len(), &koala[..2]), (10003, &[0x00, 0x60][..]));
        assert_eq!(koala[10002], 6, "the background ends the file");
        let mut advanced = vec![0x00, 0x20];
        advanced.extend(&b.pixels);
        advanced.extend(&b.colors);
        advanced.extend([5, 6]);
        advanced.extend([0; 14]);
        advanced.extend(&b.color_ram);
        for (bytes, border) in [(b.to_bin(), 5), (koala, 0), (advanced, 5)] {
            // Into a hires picture, which takes the mode of the file.
            let mut read = Bitmap::default();
            read.import_bytes(&bytes).unwrap();
            assert_eq!(
                read,
                Bitmap {
                    border,
                    ..b.clone()
                }
            );
        }
        let mut hires = b.clone();
        hires.import_bytes(&two_colors().to_native()).unwrap();
        assert!(!hires.multicolor());

        // A PNG export reads back as the same picture, background included.
        let picture = Picture::decode(std::io::Cursor::new(b.to_png().unwrap())).unwrap();
        assert_eq!(picture.width, 320);
        let mut read = Bitmap::default();
        read.set_multicolor(true);
        read.import_picture(&picture);
        assert_eq!(read.background, 6);
        for (x, y) in (0..HEIGHT).flat_map(|y| (0..160).map(move |x| (x, y))) {
            assert_eq!(read.get(x, y), b.get(x, y));
        }
    }

    #[test]
    fn change_of_mode() {
        let mut b = two_colors();
        // A thin line, on odd pixels only.
        b.paint((8..16).map(|y| (13, y, 7)), Clash::Deny);
        b.set_multicolor(true);
        assert_eq!(b.background, 0);
        assert_eq!((b.get(0, 0), b.get(0, 1)), (1, 0));
        assert_eq!((b.get(6, 9), b.get(5, 9), b.get(7, 9)), (7, 0, 0));
        b.set_multicolor(false);
        assert_eq!(
            (b.get(7, 0), b.get(12, 9), b.get(13, 9), b.get(14, 9)),
            (1, 7, 7, 0)
        );
        // Four colours in a cell: two are left.
        let mut b = multicolor();
        b.set_multicolor(false);
        assert_eq!(b.cell_colors(0, 0).len(), 2);
    }

    #[test]
    fn copy_between_the_modes() {
        let block = Block {
            w: 2,
            h: 1,
            cells: vec![5, 7],
        };
        let wide = block_to_text(&block, true);
        assert_eq!(block_from_text(&wide, [1, 0], true), Some(block.clone()));
        let hires = block_from_text(&wide, [1, 0], false).unwrap();
        assert_eq!((hires.w, &hires.cells[..]), (4, &[5, 5, 7, 7][..]));
        let text = block_to_text(&hires, false);
        assert_eq!(block_from_text(&text, [1, 0], true), Some(block));
    }
}
