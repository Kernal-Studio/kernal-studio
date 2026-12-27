//! Blocks of pixels copied and pasted between sprites and characters
//! (decision 0045), and reading a picture to import.
//!
//! A pixel is a colour *source* (0 background, 1 own colour, 2 multicolor 1,
//! 3 multicolor 2), so a block means the same thing in both editors.

use std::path::Path;

use c64_i18n::tr;

/// Rectangle of cells, ends excluded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellRect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

impl CellRect {
    /// The rectangle between two corner cells, both included.
    pub fn between(a: (usize, usize), b: (usize, usize)) -> Self {
        let (x, y) = (a.0.min(b.0), a.1.min(b.1));
        Self {
            x,
            y,
            w: a.0.max(b.0) - x + 1,
            h: a.1.max(b.1) - y + 1,
        }
    }

    pub fn all(w: usize, h: usize) -> Self {
        Self { x: 0, y: 0, w, h }
    }

    /// Cut to a grid of `w` × `h` cells (after a switch to a narrower mode).
    pub fn clamp(self, w: usize, h: usize) -> Option<Self> {
        let x2 = (self.x + self.w).min(w);
        let y2 = (self.y + self.h).min(h);
        (self.x < x2 && self.y < y2).then(|| Self {
            x: self.x,
            y: self.y,
            w: x2 - self.x,
            h: y2 - self.y,
        })
    }

    pub fn cells(self) -> impl Iterator<Item = (usize, usize)> {
        (self.y..self.y + self.h).flat_map(move |y| (self.x..self.x + self.w).map(move |x| (x, y)))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub w: usize,
    pub h: usize,
    /// Sources, row by row.
    pub cells: Vec<u8>,
}

/// First line of the text written to the system clipboard.
const CLIPBOARD_HEADER: &str = "C64 pixels ";

impl Block {
    pub fn copy(rect: CellRect, get: impl Fn(usize, usize) -> u8) -> Self {
        Self {
            w: rect.w,
            h: rect.h,
            cells: rect.cells().map(|(x, y)| get(x, y)).collect(),
        }
    }

    pub fn get(&self, x: usize, y: usize) -> u8 {
        self.cells[y * self.w + x]
    }

    /// Cells of the block placed with its top-left corner at `at`, inside a
    /// grid of `w` × `h`: (x, y, source).
    pub fn placed(
        &self,
        at: (i32, i32),
        w: usize,
        h: usize,
    ) -> impl Iterator<Item = (usize, usize, u8)> + '_ {
        (0..self.h).flat_map(move |by| {
            (0..self.w).filter_map(move |bx| {
                let (x, y) = (at.0 + bx as i32, at.1 + by as i32);
                (x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h)
                    .then(|| (x as usize, y as usize, self.get(bx, by)))
            })
        })
    }

    /// Text for the system clipboard: a header, then one line of digits per row.
    pub fn to_text(&self) -> String {
        let mut out = format!("{CLIPBOARD_HEADER}{}x{}\n", self.w, self.h);
        for row in self.cells.chunks(self.w) {
            out.extend(row.iter().map(|c| char::from(b'0' + c)));
            out.push('\n');
        }
        out
    }

    /// Reads [`Block::to_text`]; `None` for any other text.
    pub fn from_text(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let (w, h) = lines
            .next()?
            .trim()
            .strip_prefix(CLIPBOARD_HEADER)?
            .split_once('x')?;
        let (w, h): (usize, usize) = (w.parse().ok()?, h.parse().ok()?);
        if w == 0 || h == 0 || w > 64 || h > 64 {
            return None;
        }
        let mut cells = Vec::with_capacity(w * h);
        for _ in 0..h {
            let line = lines.next()?.trim();
            if line.len() != w {
                return None;
            }
            for c in line.bytes() {
                (b'0'..=b'3').contains(&c).then_some(())?;
                cells.push(c - b'0');
            }
        }
        Some(Self { w, h, cells })
    }
}

/// A picture read from a PNG file: RGBA, row by row.
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<[u8; 4]>,
}

impl Picture {
    pub fn read_png(path: &Path) -> Result<Self, String> {
        let fail =
            |e: &dyn std::fmt::Display| tr!("{path}: {error}", path = path.display(), error = e);
        let file = std::fs::File::open(path).map_err(|e| fail(&e))?;
        Self::decode(std::io::BufReader::new(file)).map_err(|e| fail(&e))
    }

    pub fn decode(data: impl std::io::BufRead + std::io::Seek) -> Result<Self, png::DecodingError> {
        let mut decoder = png::Decoder::new(data);
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info()?;
        let mut buf = vec![0; reader.output_buffer_size().unwrap_or(0)];
        let info = reader.next_frame(&mut buf)?;
        let pixels = &buf[..info.buffer_size()];
        let rgba = match info.color_type {
            png::ColorType::Grayscale => pixels.iter().map(|&g| [g, g, g, 255]).collect(),
            png::ColorType::GrayscaleAlpha => {
                pixels.chunks(2).map(|p| [p[0], p[0], p[0], p[1]]).collect()
            }
            png::ColorType::Rgb => pixels.chunks(3).map(|p| [p[0], p[1], p[2], 255]).collect(),
            _ => pixels.chunks(4).map(|p| [p[0], p[1], p[2], p[3]]).collect(),
        };
        Ok(Self {
            width: info.width as usize,
            height: info.height as usize,
            rgba,
        })
    }

    /// Sources of a cell of `w` × `h` pixels at (`left`, `top`), reading
    /// one pixel out of `step` across. Each pixel takes the source whose
    /// colour (C64 colour index) is nearest; transparent is source 0.
    pub fn cell(
        &self,
        left: usize,
        top: usize,
        w: usize,
        h: usize,
        step: usize,
        colors: &[(u8, u8)],
    ) -> Block {
        let mut cells = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let [r, g, b, a] = self.rgba[(top + y) * self.width + left + x * step];
                cells.push(if a < 128 {
                    0
                } else {
                    nearest([r, g, b], colors)
                });
            }
        }
        Block { w, h, cells }
    }
}

/// The source (first of each pair) whose C64 colour (second) is nearest.
pub fn nearest(rgb: [u8; 3], colors: &[(u8, u8)]) -> u8 {
    let rgb = c64_debug::from_simple_palette(rgb);
    let distance = |c: u8| {
        let p = c64_debug::PALETTE[(c & 15) as usize];
        (0..3)
            .map(|i| (i32::from(p[i]) - i32::from(rgb[i])).pow(2))
            .sum::<i32>()
    };
    colors
        .iter()
        .min_by_key(|&&(_, c)| distance(c))
        .map(|&(s, _)| s)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_of_older_pictures_are_recognized() {
        let all: Vec<(u8, u8)> = (0..16).map(|c| (c, c)).collect();
        // Cyan and orange of the simplified table, nearer to white and light red.
        assert_eq!(nearest([0xaa, 0xff, 0xee], &all), 3);
        assert_eq!(nearest([0xdd, 0x88, 0x55], &all), 8);
        for (i, &rgb) in c64_debug::PALETTE.iter().enumerate() {
            assert_eq!(usize::from(nearest(rgb, &all)), i);
        }
    }

    #[test]
    fn copy_place_and_clipboard_text() {
        let grid = |x: usize, y: usize| ((x + y) % 4) as u8;
        let block = Block::copy(CellRect::between((3, 2), (1, 1)), grid);
        assert_eq!((block.w, block.h), (3, 2));
        assert_eq!(block.cells, [2, 3, 0, 3, 0, 1]);
        let placed: Vec<_> = block.placed((-1, 3), 8, 4).collect();
        assert_eq!(placed, [(0, 3, 3), (1, 3, 0)], "cut at the edges");

        let text = block.to_text();
        assert_eq!(text, "C64 pixels 3x2\n230\n301\n");
        assert_eq!(Block::from_text(&text), Some(block));
        assert_eq!(Block::from_text("C64 pixels 2x1\n24\n"), None);
        assert_eq!(Block::from_text("hello"), None);

        assert_eq!(
            CellRect::all(24, 21).clamp(12, 21),
            Some(CellRect::all(12, 21))
        );
        assert_eq!(CellRect::between((14, 0), (20, 3)).clamp(12, 21), None);
    }

    #[test]
    fn nearest_colors_of_a_picture() {
        // 2×1 picture: white, then transparent; and a dark red pixel.
        let picture = Picture {
            width: 3,
            height: 1,
            rgba: vec![[250, 250, 250, 255], [0, 0, 0, 0], [130, 50, 40, 255]],
        };
        let colors = [(0, 6), (1, 1), (2, 2)]; // blue, white, red
        assert_eq!(picture.cell(0, 0, 3, 1, 1, &colors).cells, [1, 0, 2]);
        assert_eq!(
            picture.cell(0, 0, 2, 1, 2, &colors).cells,
            [1, 2],
            "one pixel in two"
        );
    }
}
