//! Font: 1 to 256 characters of 8×8 pixels (8 bytes each), hires or
//! multicolor, importable from the CHARGEN ROM (uppercase/graphics or
//! lowercase/uppercase set), from raw bytes or from a picture.
//!
//! Pixels are colour sources as in the sprite editor (decision 0045):
//! 0 background ($D021), 1 ink (colour RAM), 2 multicolor 1 ($D022),
//! 3 multicolor 2 ($D023). In multicolor a pixel is two pixels wide and the
//! bit pairs are 00, 11, 01, 10 for sources 0 to 3.

use std::path::Path;

use c64_i18n::tr;
use serde::{Deserialize, Serialize};

use super::pixels::{Block, Picture};
use super::{GENERATED_MARK, byte_lines, hex, label_from, parse_hex_bytes};
use crate::indent::{pad_to_stop, tab_width, unit};

pub const EXTENSION: &str = "font";
/// Most characters in a font (and those of a CHARGEN set).
pub const CHARS: usize = 256;
pub const BYTES: usize = CHARS * 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Font {
    /// 8 bytes per character; 1 to 256 characters.
    pub data: Vec<u8>,
    /// Preview colors in the editor.
    pub background: u8,
    pub foreground: u8,
    pub multicolor: bool,
    pub multicolor1: u8,
    pub multicolor2: u8,
    pub auto_export: bool,
}

impl Default for Font {
    fn default() -> Self {
        Self {
            data: vec![0; BYTES],
            background: 6,
            foreground: 14,
            multicolor: false,
            multicolor1: 2,
            multicolor2: 7,
            auto_export: true,
        }
    }
}

/// Character sets of the CHARGEN ROM.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharSet {
    /// Uppercase and graphics (at power-on).
    Upper,
    /// Lowercase and uppercase.
    Lower,
}

#[derive(Serialize, Deserialize)]
struct SavedFont {
    background: u8,
    foreground: u8,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    multicolor: bool,
    #[serde(default = "two")]
    multicolor1: u8,
    #[serde(default = "seven")]
    multicolor2: u8,
    #[serde(default = "yes")]
    auto_export: bool,
    /// One line per character (1 to 256): 8 hexadecimal bytes.
    chars: Vec<String>,
}

fn two() -> u8 {
    2
}

fn seven() -> u8 {
    7
}

fn yes() -> bool {
    true
}

impl Font {
    /// Number of characters.
    pub fn len(&self) -> usize {
        self.data.len() / 8
    }

    /// Grows with empty characters or shrinks from the end (1 to 256).
    pub fn set_len(&mut self, chars: usize) {
        self.data.resize(chars.clamp(1, CHARS) * 8, 0);
    }

    /// Pixels per line in the font's mode (8 or 4).
    pub fn width(&self) -> usize {
        if self.multicolor { 4 } else { 8 }
    }

    /// Colour source of a pixel (see the module header); 0 for a
    /// character the font does not have.
    pub fn pixel(&self, code: u8, x: usize, y: usize) -> u8 {
        let Some(&byte) = self.data.get(code as usize * 8 + y) else {
            return 0;
        };
        if self.multicolor {
            match (byte >> (6 - x * 2)) & 3 {
                0b00 => 0,
                0b11 => 1,
                0b01 => 2,
                _ => 3,
            }
        } else {
            (byte >> (7 - x)) & 1
        }
    }

    pub fn set_pixel(&mut self, code: u8, x: usize, y: usize, source: u8) {
        let multicolor = self.multicolor;
        let Some(byte) = self.data.get_mut(code as usize * 8 + y) else {
            return;
        };
        if multicolor {
            let shift = 6 - x * 2;
            let bits = [0b00, 0b11, 0b01, 0b10][source.min(3) as usize];
            *byte = (*byte & !(3 << shift)) | (bits << shift);
        } else if source != 0 {
            *byte |= 0x80 >> x;
        } else {
            *byte &= !(0x80 >> x);
        }
    }

    /// C64 colour of a source, as the editor shows it: in multicolor the
    /// ink is the colour RAM value 8 to 15, whose low three bits are seen.
    pub fn source_color(&self, source: u8) -> u8 {
        match source {
            0 => self.background,
            1 if self.multicolor => self.foreground & 7,
            1 => self.foreground,
            2 => self.multicolor1,
            _ => self.multicolor2,
        }
    }

    /// Sources and colours a picture is matched against.
    pub fn palette(&self) -> Vec<(u8, u8)> {
        let n = if self.multicolor { 4 } else { 2 };
        (0..n).map(|s| (s, self.source_color(s))).collect()
    }

    fn remap(&mut self, code: u8, f: impl Fn(&Font, usize, usize) -> u8) {
        let old = self.clone();
        for y in 0..8 {
            for x in 0..self.width() {
                self.set_pixel(code, x, y, f(&old, x, y));
            }
        }
    }

    /// The 8 bytes of a character (zeros for one the font does not have).
    pub fn char(&self, code: u8) -> [u8; 8] {
        self.data
            .get(code as usize * 8..code as usize * 8 + 8)
            .map(|b| b.try_into().unwrap())
            .unwrap_or([0; 8])
    }

    pub fn set_char(&mut self, code: u8, bytes: [u8; 8]) {
        if let Some(c) = self.data.get_mut(code as usize * 8..code as usize * 8 + 8) {
            c.copy_from_slice(&bytes);
        }
    }

    /// Writes characters from `first` on, growing the font up to 256;
    /// returns how many were written.
    fn put_chars(&mut self, first: u8, chars: impl Iterator<Item = [u8; 8]>) -> usize {
        let mut n = 0;
        for (code, bytes) in (first as usize..CHARS).zip(chars) {
            if code >= self.len() {
                self.set_len(code + 1);
            }
            self.set_char(code as u8, bytes);
            n += 1;
        }
        n
    }

    /// Raw bytes (8 per character, after a 2-byte load address when the
    /// size is 2 more than a multiple of 8, as in `.64c` files) written from
    /// character `first` on. Returns (characters read, characters left out
    /// beyond the 256th).
    pub fn import_bin(&mut self, first: u8, bytes: &[u8]) -> Result<(usize, usize), String> {
        let bytes = match bytes.len() % 8 {
            0 if !bytes.is_empty() => bytes,
            2 if bytes.len() > 2 => &bytes[2..],
            _ => {
                return Err(tr!(
                    "{size} bytes: a font file holds 8 bytes per character",
                    size = bytes.len()
                ));
            }
        };
        let total = bytes.len() / 8;
        let n = self.put_chars(first, bytes.chunks(8).map(|c| c.try_into().unwrap()));
        Ok((n, total - n))
    }

    /// Cuts a picture into 8×8 cells (one pixel in two across in multicolor),
    /// row by row, written from character `first` on. Returns (characters
    /// read, characters left out beyond the 256th).
    pub fn import_picture(
        &mut self,
        first: u8,
        picture: &Picture,
    ) -> Result<(usize, usize), String> {
        let step = if self.multicolor { 2 } else { 1 };
        let (cols, rows) = (picture.width / 8, picture.height / 8);
        if cols == 0 || rows == 0 {
            return Err(tr!(
                "The picture is {width}×{height} pixels: at least 8×8 expected",
                width = picture.width,
                height = picture.height
            ));
        }
        let palette = self.palette();
        let cells: Vec<Block> = (0..rows)
            .flat_map(|r| (0..cols).map(move |c| (c, r)))
            .map(|(c, r)| picture.cell(c * 8, r * 8, self.width(), 8, step, &palette))
            .collect();
        let mut scratch = self.clone();
        scratch.set_len(1);
        let chars: Vec<[u8; 8]> = cells
            .iter()
            .map(|block| {
                for y in 0..8 {
                    for x in 0..block.w {
                        scratch.set_pixel(0, x, y, block.get(x, y));
                    }
                }
                scratch.char(0)
            })
            .collect();
        let n = self.put_chars(first, chars.into_iter());
        Ok((n, cells.len() - n))
    }

    /// Replaces the characters with those of a set of the CHARGEN ROM
    /// (4,096 bytes), as many as the font has.
    pub fn import_chargen(&mut self, chargen: &[u8], set: CharSet) -> Result<(), String> {
        if chargen.len() != 2 * BYTES {
            return Err(tr!(
                "CHARGEN ROM of {size} bytes: 4096 expected",
                size = chargen.len()
            ));
        }
        let start = if set == CharSet::Upper { 0 } else { BYTES };
        let n = self.data.len();
        self.data.copy_from_slice(&chargen[start..start + n]);
        Ok(())
    }

    pub fn invert_char(&mut self, code: u8) {
        self.set_char(code, self.char(code).map(|b| !b));
    }

    pub fn flip_horizontal(&mut self, code: u8) {
        let w = self.width();
        self.remap(code, |f, x, y| f.pixel(code, w - 1 - x, y));
    }

    pub fn flip_vertical(&mut self, code: u8) {
        let mut c = self.char(code);
        c.reverse();
        self.set_char(code, c);
    }

    /// Shifts by one pixel (two bits in multicolor), wrapping around.
    pub fn shift(&mut self, code: u8, dx: i32, dy: i32) {
        let w = self.width() as i32;
        self.remap(code, |f, x, y| {
            let sx = (x as i32 - dx).rem_euclid(w) as usize;
            let sy = (y as i32 - dy).rem_euclid(8) as usize;
            f.pixel(code, sx, sy)
        });
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let saved: SavedFont = super::read_toml(path)?;
        if saved.chars.is_empty() || saved.chars.len() > CHARS {
            return Err(tr!(
                "{path}: 1 to 256 characters expected, {found} found",
                path = path.display(),
                found = saved.chars.len()
            ));
        }
        let mut data = Vec::with_capacity(saved.chars.len() * 8);
        for c in &saved.chars {
            data.extend(parse_hex_bytes(c, 8)?);
        }
        Ok(Self {
            data,
            background: saved.background & 15,
            foreground: saved.foreground & 15,
            multicolor: saved.multicolor,
            multicolor1: saved.multicolor1 & 15,
            multicolor2: saved.multicolor2 & 15,
            auto_export: saved.auto_export,
        })
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let saved = SavedFont {
            background: self.background,
            foreground: self.foreground,
            multicolor: self.multicolor,
            multicolor1: self.multicolor1,
            multicolor2: self.multicolor2,
            auto_export: self.auto_export,
            chars: self.data.chunks(8).map(hex).collect(),
        };
        super::write_toml(path, &saved)
    }

    pub fn to_bin(&self) -> Vec<u8> {
        self.data.clone()
    }

    /// KickAss source: the preview colours as labels, then one line of
    /// 8 bytes per character, with its screen code and the matching
    /// character of the uppercase set.
    pub fn to_asm(&self, source_name: &str) -> String {
        let prefix = label_from(source_name.split('.').next().unwrap_or(source_name));
        let mut out = vec![
            format!("{GENERATED_MARK} from {source_name}: edit the font, not this file."),
            format!(
                "// {} character(s) of 8 bytes ({}). Place at a multiple of $0800 in the VIC bank;",
                self.len(),
                self.data.len()
            ),
            "// bits 1-3 of $D018: (address & $3FFF) / $0400.".into(),
            "// Multicolor characters: bit 4 of $D016, colour RAM 8 to 15, colours at $D022/$D023."
                .into(),
            format!(".label {prefix}_background = {}", self.background),
            format!(".label {prefix}_multicolor = {}", u8::from(self.multicolor)),
            format!(".label {prefix}_multicolor1 = {}", self.multicolor1),
            format!(".label {prefix}_multicolor2 = {}", self.multicolor2),
            format!("{prefix}:"),
        ];
        for code in 0..self.len() {
            let (ch, reverse) = c64_debug::screen_code_to_char(code as u8);
            let width = tab_width();
            let line = &byte_lines(&self.char(code as u8), 8, &unit(width))[0];
            let inv = if reverse { " reversed" } else { "" };
            out.push(format!(
                "{}// ${code:02x} {ch}{inv}",
                pad_to_stop(line, width)
            ));
        }
        out.push(String::new());
        out.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_import_save_export() {
        let mut font = Font::default();
        let mut rom = vec![0u8; 4096];
        rom[8] = 0x18; // "A" of the uppercase set
        rom[BYTES + 8] = 0x42;
        font.import_chargen(&rom, CharSet::Upper).unwrap();
        assert_eq!(font.char(1)[0], 0x18);
        font.import_chargen(&rom, CharSet::Lower).unwrap();
        assert_eq!(font.char(1)[0], 0x42);
        assert!(font.import_chargen(&rom[..100], CharSet::Upper).is_err());

        font.set_pixel(1, 0, 7, 1);
        assert_eq!(font.pixel(1, 0, 7), 1);
        assert_eq!(font.char(1)[7], 0x80);
        font.flip_horizontal(1);
        assert_eq!(font.char(1)[7], 0x01);
        font.shift(1, 1, 0);
        assert_eq!(font.char(1)[7], 0x80, "wraps around");
        font.shift(1, 0, 1);
        assert_eq!(font.char(1)[0], 0x80);
        font.flip_vertical(1);
        assert_eq!(font.char(1)[7], 0x80);
        font.invert_char(2);
        assert_eq!(font.char(2), [0xff; 8]);

        let tmp = crate::project::tests::TempDir::new();
        let path = tmp.0.join("title.font");
        font.save(&path).unwrap();
        assert_eq!(Font::load(&path).unwrap(), font);
        assert_eq!(font.to_bin().len(), 2048);
        let asm = font.to_asm("title.font");
        assert!(asm.starts_with(GENERATED_MARK));
        assert!(asm.contains("\ntitle:\n"));
        assert!(
            asm.contains("    .byte $ff,$ff,$ff,$ff,$ff,$ff,$ff,$ff   // $02 B\n"),
            "{asm}"
        );
        assert_eq!(asm.lines().filter(|l| l.contains(".byte")).count(), 256);
    }

    #[test]
    fn multicolor_smaller_sets_and_imports() {
        let mut font = Font::default();
        font.set_len(64);
        assert_eq!((font.len(), font.to_bin().len()), (64, 512));
        assert_eq!(font.char(200), [0; 8], "missing character");
        font.multicolor = true;
        assert_eq!(font.width(), 4);
        font.set_pixel(1, 0, 0, 1); // 11
        font.set_pixel(1, 1, 0, 2); // 01
        font.set_pixel(1, 2, 0, 3); // 10
        assert_eq!(font.char(1)[0], 0b11_01_10_00);
        font.flip_horizontal(1);
        assert_eq!(font.char(1)[0], 0b00_10_01_11, "pairs kept");
        font.shift(1, 1, 0);
        assert_eq!(font.pixel(1, 0, 0), 1, "wraps around by a pair");
        font.foreground = 13;
        assert_eq!(font.source_color(1), 5, "colour RAM 8-15");

        let tmp = crate::project::tests::TempDir::new();
        let path = tmp.0.join("small.font");
        font.save(&path).unwrap();
        assert_eq!(Font::load(&path).unwrap(), font);
        let asm = font.to_asm("small.font");
        assert_eq!(asm.lines().filter(|l| l.contains(".byte")).count(), 64);
        assert!(asm.contains(".label small_multicolor = 1"));

        // .64c: load address, then 3 characters, written from character 62.
        let mut bytes = vec![0x00, 0x38];
        bytes.extend([0x11; 24]);
        assert_eq!(font.import_bin(62, &bytes).unwrap(), (3, 0));
        assert_eq!((font.len(), font.char(64)), (65, [0x11; 8]));
        assert!(font.import_bin(0, &[1, 2, 3]).is_err());
        assert_eq!(font.import_bin(255, &[0; 16]).unwrap(), (1, 1));

        // 16×8 picture: a white cell, then a cell half blue (background).
        font.multicolor = false;
        font.background = 6;
        font.foreground = 1;
        let mut rgba = vec![[255, 255, 255, 255]; 16 * 8];
        for y in 0..8 {
            for x in 8..16 {
                rgba[y * 16 + x] = if x < 12 {
                    [255, 255, 255, 255]
                } else {
                    [0, 0, 170, 255]
                };
            }
        }
        let picture = Picture {
            width: 16,
            height: 8,
            rgba,
        };
        assert_eq!(font.import_picture(10, &picture).unwrap(), (2, 0));
        assert_eq!((font.char(10), font.char(11)), ([0xff; 8], [0xf0; 8]));
    }
}
