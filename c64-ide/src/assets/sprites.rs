//! Sprite sheet: several sprites of 24×21 pixels, hires or multicolor, with
//! the shared colors (background, multicolors 1 and 2).
//!
//! Each pixel is given by its color "source", the same in both modes:
//! 0 transparent (background), 1 sprite color ($D027+n), 2 multicolor 1
//! ($D025), 3 multicolor 2 ($D026). In multicolor, a pixel is two pixels
//! wide (12 per line) and the bit pairs are 00, 10, 01, 11 for sources 0
//! to 3.

use std::path::Path;

use c64_i18n::tr;
use serde::{Deserialize, Serialize};

use super::pixels::Picture;
use super::{GENERATED_MARK, byte_lines, hex, label_from, parse_hex_bytes};
use crate::indent::{tab_width, unit};

pub const EXTENSION: &str = "sprites";
pub const WIDTH: usize = 24;
pub const HEIGHT: usize = 21;
pub const BYTES: usize = 63;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sprite {
    pub name: String,
    pub data: [u8; BYTES],
    pub color: u8,
    pub multicolor: bool,
}

impl Sprite {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            data: [0; BYTES],
            color: 1,
            multicolor: false,
        }
    }

    /// Pixels per line in the sprite's mode (24 or 12).
    pub fn width(&self) -> usize {
        if self.multicolor { WIDTH / 2 } else { WIDTH }
    }

    /// Color source of the pixel (0 to 3, see the module header).
    pub fn get(&self, x: usize, y: usize) -> u8 {
        if self.multicolor {
            let bit = x * 2;
            let byte = self.data[y * 3 + bit / 8];
            match (byte >> (6 - bit % 8)) & 3 {
                0b00 => 0,
                0b10 => 1,
                0b01 => 2,
                _ => 3,
            }
        } else {
            (self.data[y * 3 + x / 8] >> (7 - x % 8)) & 1
        }
    }

    pub fn set(&mut self, x: usize, y: usize, source: u8) {
        if self.multicolor {
            let bit = x * 2;
            let shift = 6 - bit % 8;
            let bits = [0b00, 0b10, 0b01, 0b11][source.min(3) as usize];
            let byte = &mut self.data[y * 3 + bit / 8];
            *byte = (*byte & !(3 << shift)) | (bits << shift);
        } else {
            let mask = 0x80 >> (x % 8);
            let byte = &mut self.data[y * 3 + x / 8];
            if source != 0 {
                *byte |= mask;
            } else {
                *byte &= !mask;
            }
        }
    }

    fn remap(&mut self, f: impl Fn(&Sprite, usize, usize) -> u8) {
        let old = self.clone();
        for y in 0..HEIGHT {
            for x in 0..self.width() {
                self.set(x, y, f(&old, x, y));
            }
        }
    }

    pub fn invert(&mut self) {
        for b in &mut self.data {
            *b = !*b;
        }
    }

    pub fn flip_horizontal(&mut self) {
        let w = self.width();
        self.remap(|s, x, y| s.get(w - 1 - x, y));
    }

    pub fn flip_vertical(&mut self) {
        self.remap(|s, x, y| s.get(x, HEIGHT - 1 - y));
    }

    /// Shifts by one pixel, wrapping around.
    pub fn shift(&mut self, dx: i32, dy: i32) {
        let w = self.width() as i32;
        let h = HEIGHT as i32;
        self.remap(|s, x, y| {
            let sx = (x as i32 - dx).rem_euclid(w) as usize;
            let sy = (y as i32 - dy).rem_euclid(h) as usize;
            s.get(sx, sy)
        });
    }

    /// The 64 exported bytes: 63 of data, then color and multicolor flag
    /// (bit 7), as most sprite editors do.
    /// Sources and colours a picture is matched against, with the sheet's
    /// shared colours.
    pub fn palette(&self, sheet: &SpriteSheet) -> Vec<(u8, u8)> {
        let mut colors = vec![(0, sheet.background), (1, self.color)];
        if self.multicolor {
            colors.extend([(2, sheet.multicolor1), (3, sheet.multicolor2)]);
        }
        colors
    }

    pub fn is_empty(&self) -> bool {
        self.data.iter().all(|&b| b == 0)
    }

    pub fn bytes64(&self) -> [u8; 64] {
        let mut out = [0; 64];
        out[..BYTES].copy_from_slice(&self.data);
        out[63] = (self.color & 15) | if self.multicolor { 0x80 } else { 0 };
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpriteSheet {
    pub background: u8,
    pub multicolor1: u8,
    pub multicolor2: u8,
    pub sprites: Vec<Sprite>,
    /// Export `.asm` and `.bin` on every save.
    pub auto_export: bool,
    /// Preview only ($D01D, $D017): not in the exports.
    pub expand_x: bool,
    pub expand_y: bool,
    pub animation: Animation,
}

/// Sprites shown one after the other in the preview (indexes from 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Animation {
    pub first: usize,
    pub last: usize,
    /// Frames (1/50 s) each sprite stays.
    pub frames: u32,
}

impl Default for Animation {
    fn default() -> Self {
        Self {
            first: 0,
            last: 0,
            frames: 8,
        }
    }
}

impl Animation {
    /// The sprite shown `frame` frames after the start, for a sheet of
    /// `count` sprites (numbers out of range are brought back in range).
    pub fn sprite_at(&self, frame: u64, count: usize) -> usize {
        let first = self.first.min(count - 1);
        let last = self.last.clamp(first, count - 1);
        let steps = (last - first + 1) as u64;
        first + ((frame / u64::from(self.frames.max(1))) % steps) as usize
    }
}

impl Default for SpriteSheet {
    fn default() -> Self {
        Self {
            background: 6,
            multicolor1: 0,
            multicolor2: 1,
            sprites: vec![Sprite::new("sprite0")],
            auto_export: true,
            expand_x: false,
            expand_y: false,
            animation: Animation::default(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct SavedSheet {
    background: u8,
    multicolor1: u8,
    multicolor2: u8,
    #[serde(default = "yes")]
    auto_export: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    expand_x: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    expand_y: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    animation: Animation,
    #[serde(rename = "sprite", default)]
    sprites: Vec<SavedSprite>,
}

fn yes() -> bool {
    true
}

fn is_default(a: &Animation) -> bool {
    *a == Animation::default()
}

#[derive(Serialize, Deserialize)]
struct SavedSprite {
    name: String,
    color: u8,
    #[serde(default)]
    multicolor: bool,
    /// 21 lines of 3 hexadecimal bytes.
    rows: Vec<String>,
}

impl SpriteSheet {
    pub fn load(path: &Path) -> Result<Self, String> {
        let saved: SavedSheet = super::read_toml(path)?;
        let mut sprites = Vec::new();
        for s in saved.sprites {
            if s.rows.len() != HEIGHT {
                return Err(tr!(
                    "sprite \"{name}\": {height} lines expected",
                    name = s.name,
                    height = HEIGHT
                ));
            }
            let mut data = [0; BYTES];
            for (y, row) in s.rows.iter().enumerate() {
                data[y * 3..y * 3 + 3].copy_from_slice(&parse_hex_bytes(row, 3)?);
            }
            sprites.push(Sprite {
                name: s.name,
                data,
                color: s.color & 15,
                multicolor: s.multicolor,
            });
        }
        if sprites.is_empty() {
            sprites.push(Sprite::new("sprite0"));
        }
        Ok(Self {
            background: saved.background & 15,
            multicolor1: saved.multicolor1 & 15,
            multicolor2: saved.multicolor2 & 15,
            sprites,
            auto_export: saved.auto_export,
            expand_x: saved.expand_x,
            expand_y: saved.expand_y,
            animation: saved.animation,
        })
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let saved = SavedSheet {
            background: self.background,
            multicolor1: self.multicolor1,
            multicolor2: self.multicolor2,
            auto_export: self.auto_export,
            expand_x: self.expand_x,
            expand_y: self.expand_y,
            animation: self.animation,
            sprites: self
                .sprites
                .iter()
                .map(|s| SavedSprite {
                    name: s.name.clone(),
                    color: s.color,
                    multicolor: s.multicolor,
                    rows: s.data.chunks(3).map(hex).collect(),
                })
                .collect(),
        };
        super::write_toml(path, &saved)
    }

    /// Sprites read from raw bytes: 64 per sprite (the last byte gives the
    /// colour and the multicolor bit, as in the export), else 63 per sprite
    /// in the mode and colour of `like`.
    pub fn sprites_from_bin(bytes: &[u8], like: &Sprite) -> Result<Vec<Sprite>, String> {
        let size = if !bytes.is_empty() && bytes.len().is_multiple_of(64) {
            64
        } else if !bytes.is_empty() && bytes.len().is_multiple_of(BYTES) {
            BYTES
        } else {
            return Err(tr!(
                "{size} bytes: a sprite file holds 64 (or 63) bytes per sprite",
                size = bytes.len()
            ));
        };
        Ok(bytes
            .chunks(size)
            .map(|chunk| {
                let mut s = Sprite::new("");
                s.data.copy_from_slice(&chunk[..BYTES]);
                if size == 64 {
                    s.color = chunk[63] & 15;
                    s.multicolor = chunk[63] & 0x80 != 0;
                } else {
                    s.color = like.color;
                    s.multicolor = like.multicolor;
                }
                s
            })
            .collect())
    }

    /// A picture cut into 24×21 cells (one pixel in two across for a
    /// multicolor sprite), in the mode and colour of `like`; empty cells
    /// are left out.
    pub fn sprites_from_picture(
        &self,
        picture: &Picture,
        like: &Sprite,
    ) -> Result<Vec<Sprite>, String> {
        let (cols, rows) = (picture.width / WIDTH, picture.height / HEIGHT);
        if cols == 0 || rows == 0 {
            return Err(tr!(
                "The picture is {width}×{height} pixels: at least 24×21 expected",
                width = picture.width,
                height = picture.height
            ));
        }
        let palette = like.palette(self);
        let step = if like.multicolor { 2 } else { 1 };
        let mut out = Vec::new();
        for r in 0..rows {
            for c in 0..cols {
                let block =
                    picture.cell(c * WIDTH, r * HEIGHT, like.width(), HEIGHT, step, &palette);
                let mut s = Sprite::new("");
                s.color = like.color;
                s.multicolor = like.multicolor;
                for y in 0..HEIGHT {
                    for x in 0..block.w {
                        s.set(x, y, block.get(x, y));
                    }
                }
                if !s.is_empty() {
                    out.push(s);
                }
            }
        }
        Ok(out)
    }

    /// Label of each sprite in the export: `<sheet>_<name>`.
    pub fn sprite_label(&self, prefix: &str, index: usize) -> String {
        let name = self.sprites[index].name.trim();
        if name.is_empty() {
            format!("{prefix}_{index}")
        } else {
            format!("{prefix}_{}", label_from(name).trim_start_matches('_'))
        }
    }

    /// Raw bytes: 64 per sprite.
    pub fn to_bin(&self) -> Vec<u8> {
        self.sprites.iter().flat_map(|s| s.bytes64()).collect()
    }

    /// KickAss source: color constants, then each sprite labeled, aligned on
    /// 64 bytes.
    pub fn to_asm(&self, source_name: &str) -> String {
        let prefix = label_from(source_name.split('.').next().unwrap_or(source_name));
        let mut out = vec![
            format!(
                "{GENERATED_MARK} from {source_name}: edit the sprite sheet, not this file."
            ),
            format!(
                "// {} sprite(s) of 64 bytes, aligned on 64. Sprite pointer (at $07F8+n): (address & $3FFF) / 64.",
                self.sprites.len()
            ),
            "// Colors: background at $D021, multicolors at $D025/$D026, sprite at $D027+n, mode at $D01C.".into(),
            format!(".label {prefix}_background = {}", self.background),
            format!(".label {prefix}_multicolor1 = {}", self.multicolor1),
            format!(".label {prefix}_multicolor2 = {}", self.multicolor2),
            ".align 64".into(),
            format!("{prefix}:"),
        ];
        for (i, s) in self.sprites.iter().enumerate() {
            let label = self.sprite_label(&prefix, i);
            out.push(format!(".label {label}_color = {}", s.color));
            out.push(format!(
                ".label {label}_multicolor = {}",
                u8::from(s.multicolor)
            ));
            out.push(format!("{label}:"));
            out.extend(byte_lines(&s.bytes64(), 3, &unit(tab_width())));
        }
        out.push(String::new());
        out.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hires_and_multicolor_pixels() {
        let mut s = Sprite::new("a");
        s.set(0, 0, 1);
        s.set(23, 20, 1);
        assert_eq!(s.data[0], 0x80);
        assert_eq!(s.data[62], 0x01);
        assert_eq!(s.get(23, 20), 1);
        s.data = [0; BYTES];
        s.multicolor = true;
        assert_eq!(s.width(), 12);
        s.set(0, 0, 1); // 10
        s.set(1, 0, 2); // 01
        s.set(2, 0, 3); // 11
        assert_eq!(s.data[0], 0b10_01_11_00);
        assert_eq!(
            (s.get(0, 0), s.get(1, 0), s.get(2, 0), s.get(3, 0)),
            (1, 2, 3, 0)
        );
        s.flip_horizontal();
        assert_eq!(s.data[2], 0b00_11_01_10);
        s.shift(1, 0);
        assert_eq!(s.get(0, 0), 1, "wraps around");
        s.flip_vertical();
        assert_eq!(s.get(0, 20), 1);
    }

    #[test]
    fn save_load_and_exports() {
        let tmp = crate::project::tests::TempDir::new();
        let path = tmp.0.join("player.sprites");
        let mut sheet = SpriteSheet::default();
        sheet.sprites[0].name = "ship".into();
        sheet.sprites[0].set(5, 3, 1);
        sheet.sprites[0].color = 7;
        let mut mc = Sprite::new("");
        mc.multicolor = true;
        mc.set(0, 0, 3);
        sheet.sprites.push(mc);
        sheet.save(&path).unwrap();
        assert_eq!(SpriteSheet::load(&path).unwrap(), sheet);

        let bin = sheet.to_bin();
        assert_eq!(bin.len(), 128);
        assert_eq!(bin[9], 0b0000_0100);
        assert_eq!((bin[63], bin[64], bin[127]), (7, 0xc0, 0x81));

        let asm = sheet.to_asm("player.sprites");
        assert!(asm.starts_with(GENERATED_MARK));
        assert!(
            asm.contains("player_ship:\n    .byte $00,$00,$00\n"),
            "{asm}"
        );
        assert!(asm.contains(".label player_ship_color = 7"));
        assert!(asm.contains("player_1:"));
        assert!(asm.contains(".label player_1_multicolor = 1"));
        // 22 lines of 3 bytes, the last one with the color byte.
        assert!(asm.contains("    .byte $00,$00,$00\n    .byte $07\n"));
    }

    #[test]
    fn preview_options_and_imports() {
        let tmp = crate::project::tests::TempDir::new();
        let path = tmp.0.join("anim.sprites");
        let sheet = SpriteSheet {
            expand_y: true,
            animation: Animation {
                first: 1,
                last: 3,
                frames: 5,
            },
            ..SpriteSheet::default()
        };
        sheet.save(&path).unwrap();
        assert_eq!(SpriteSheet::load(&path).unwrap(), sheet);
        let a = sheet.animation;
        assert_eq!(
            (a.sprite_at(0, 4), a.sprite_at(5, 4), a.sprite_at(15, 4)),
            (1, 2, 1)
        );
        assert_eq!(a.sprite_at(7, 2), 1, "brought back in range");

        let mut bin = vec![0xaa; 64];
        bin[63] = 0x85;
        let s = SpriteSheet::sprites_from_bin(&bin, &Sprite::new("")).unwrap();
        assert_eq!(
            (s.len(), s[0].color, s[0].multicolor, s[0].data[0]),
            (1, 5, true, 0xaa)
        );
        let s = SpriteSheet::sprites_from_bin(&[0xff; 126], &Sprite::new("")).unwrap();
        assert_eq!((s.len(), s[1].color), (2, 1));
        assert!(SpriteSheet::sprites_from_bin(&[0; 10], &Sprite::new("")).is_err());

        // Two cells across: the first white on the top-left pixel, the second empty.
        let mut rgba = vec![[0, 0, 170, 255]; 48 * 21];
        rgba[0] = [255, 255, 255, 255];
        let picture = Picture {
            width: 48,
            height: 21,
            rgba,
        };
        let s = sheet
            .sprites_from_picture(&picture, &Sprite::new(""))
            .unwrap();
        assert_eq!((s.len(), s[0].data[0]), (1, 0x80));
    }
}
