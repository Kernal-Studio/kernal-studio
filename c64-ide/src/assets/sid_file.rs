//! `.sid` files (PSID, the format of the HVSC collection): a music exported
//! for SID players, and any such file listened to in the IDE (decision 0047).
//!
//! An export of Kernal Studio carries its `.music` after the player, so that
//! it can be edited again.

use c64_core::VideoStandard;
use c64_core::sid::SidModel;
use c64_i18n::tr;

use super::music::{BIN_ADDRESS, Music};

pub const EXTENSION: &str = "sid";
/// Size of a version 2 header.
const HEADER: usize = 0x7c;
/// Before the `.music` inside a `.sid`: the mark, a version byte and the
/// length of the compressed text (two bytes, low first).
const MARK: &[u8] = b"KSMUSIC";
const MARK_VERSION: u8 = 1;
/// Where the player and its data must end: the I/O area.
const MEMORY_END: usize = 0xd000;

/// What a `.sid` file holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidTune {
    pub title: String,
    pub author: String,
    pub released: String,
    /// Where the data are loaded.
    pub load: u16,
    pub data: Vec<u8>,
    /// Called with A = song (from 0).
    pub init: u16,
    /// Called on every frame.
    pub play: u16,
    pub songs: u16,
    /// From 1.
    pub start_song: u16,
    /// The machine it is written for (PAL when the file does not say).
    pub standard: VideoStandard,
    /// Text of the `.music` it was exported from, if Kernal Studio wrote it.
    pub music: Option<String>,
}

/// Text of a header field: Latin-1, ended by a zero byte.
fn field_text(bytes: &[u8]) -> String {
    bytes
        .iter()
        .take_while(|b| **b != 0)
        .map(|b| *b as char)
        .collect()
}

/// A header field of 32 bytes; characters out of Latin-1 become `?`.
fn field_bytes(text: &str) -> [u8; 32] {
    let mut out = [0; 32];
    for (o, c) in out.iter_mut().zip(text.chars().take(31)) {
        *o = u8::try_from(u32::from(c)).unwrap_or(b'?');
    }
    out
}

impl SidTune {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let word = |at: usize| u16::from_be_bytes([bytes[at], bytes[at + 1]]);
        if bytes.len() < 0x76 + 2 {
            return Err(tr!("Invalid .sid file: too short.").into());
        }
        match &bytes[..4] {
            b"PSID" => {}
            b"RSID" => {
                return Err(tr!("RSID files are not supported.").into());
            }
            _ => return Err(tr!("Invalid .sid file: the PSID header is missing.").into()),
        }
        let version = word(4);
        let offset = word(6) as usize;
        if !(1..=4).contains(&version) || offset < 0x76 || offset > bytes.len() {
            return Err(tr!("Invalid .sid file: unknown header.").into());
        }
        let mut data = bytes[offset..].to_vec();
        let mut load = word(8);
        if load == 0 {
            if data.len() < 2 {
                return Err(tr!("Invalid .sid file: no data.").into());
            }
            load = u16::from_le_bytes([data[0], data[1]]);
            data.drain(..2);
        }
        let init = match word(0x0a) {
            0 => load,
            a => a,
        };
        let play = word(0x0c);
        if play == 0 {
            return Err(
                tr!("Playback not supported: this .sid file uses its own interrupt.").into(),
            );
        }
        let flags = if version >= 2 && bytes.len() >= HEADER {
            word(0x76)
        } else {
            0
        };
        let standard = if flags >> 2 & 3 == 2 {
            VideoStandard::Ntsc
        } else {
            VideoStandard::Pal
        };
        let songs = word(0x0e).max(1);
        let music = find_music(&data);
        Ok(Self {
            title: field_text(&bytes[0x16..0x36]),
            author: field_text(&bytes[0x36..0x56]),
            released: field_text(&bytes[0x56..0x76]),
            load,
            data,
            init,
            play,
            songs,
            start_song: word(0x10).clamp(1, songs),
            standard,
            music,
        })
    }
}

/// The `.music` text after the player, if there is one.
fn find_music(data: &[u8]) -> Option<String> {
    let at = data.windows(MARK.len()).rposition(|w| w == MARK)? + MARK.len();
    let (&version, rest) = data.get(at..)?.split_first()?;
    if version != MARK_VERSION || rest.len() < 2 {
        return None;
    }
    let length = u16::from_le_bytes([rest[0], rest[1]]) as usize;
    let packed = rest.get(2..2 + length)?;
    let text = miniz_oxide::inflate::decompress_to_vec(packed).ok()?;
    String::from_utf8(text).ok()
}

impl Music {
    /// The music as a PSID file, played by the SID model given. Returns the
    /// file and whether the `.music` could be put in it (it must fit below
    /// `$D000`).
    pub fn to_sid(&self, model: SidModel) -> Result<(Vec<u8>, bool), String> {
        let bin = self.to_bin()?;
        let packed = miniz_oxide::deflate::compress_to_vec(self.to_toml().as_bytes(), 9);
        let extra = MARK.len() + 3 + packed.len();
        let room = BIN_ADDRESS as usize + bin.len() + extra <= MEMORY_END;
        let with_music = room && packed.len() <= u16::MAX as usize;

        let mut out = Vec::with_capacity(HEADER + 2 + bin.len() + extra);
        out.extend_from_slice(b"PSID");
        for word in [2, HEADER as u16, 0, BIN_ADDRESS, BIN_ADDRESS + 3] {
            out.extend_from_slice(&u16::to_be_bytes(word));
        }
        out.extend_from_slice(&(self.songs.len() as u16).to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
        // Every song on the vertical blank.
        out.extend_from_slice(&0u32.to_be_bytes());
        for text in [&self.sid.title, &self.sid.author, &self.sid.released] {
            out.extend_from_slice(&field_bytes(text));
        }
        let clock: u16 = match (self.adapt, self.standard) {
            (true, _) => 3,
            (false, VideoStandard::Pal) => 1,
            (false, VideoStandard::Ntsc) => 2,
        };
        let chip: u16 = match model {
            SidModel::Mos6581 => 1,
            SidModel::Mos8580 => 2,
        };
        out.extend_from_slice(&(clock << 2 | chip << 4).to_be_bytes());
        // Start page, page length, second SID: none.
        out.extend_from_slice(&[0, 0, 0, 0]);
        debug_assert_eq!(out.len(), HEADER);
        out.extend_from_slice(&BIN_ADDRESS.to_le_bytes());
        out.extend_from_slice(&bin);
        if with_music {
            out.extend_from_slice(MARK);
            out.push(MARK_VERSION);
            out.extend_from_slice(&(packed.len() as u16).to_le_bytes());
            out.extend_from_slice(&packed);
        }
        Ok((out, with_music))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::music::{Row, SidInfo, Song};

    #[test]
    fn export_and_read_back() {
        let mut music = Music::default();
        music.patterns[0][0] = Row::parse("C-4 01 ...").unwrap();
        music.songs.push(Song::new("jingle"));
        music.sid = SidInfo {
            title: "Tune é".into(),
            author: "Someone 漢".into(),
            released: "2026 Kernal Studio".into(),
        };
        let (bytes, with_music) = music.to_sid(SidModel::Mos8580).unwrap();
        assert!(with_music);
        assert_eq!(&bytes[..8], b"PSID\x00\x02\x00\x7c");
        assert_eq!(bytes[0x77], 1 << 2 | 2 << 4, "PAL, 8580");
        let tune = SidTune::parse(&bytes).unwrap();
        assert_eq!((tune.load, tune.init, tune.play), (0x1000, 0x1000, 0x1003));
        assert_eq!((tune.songs, tune.start_song), (2, 1));
        assert_eq!(tune.title, "Tune é");
        assert_eq!(tune.author, "Someone ?");
        assert_eq!(tune.standard, VideoStandard::Pal);
        assert!(tune.data.starts_with(&music.to_bin().unwrap()));
        let text = tune.music.unwrap();
        assert_eq!(Music::parse(&text, "x").unwrap(), music);
    }

    #[test]
    fn other_files() {
        let (mut bytes, _) = Music::default().to_sid(SidModel::Mos6581).unwrap();
        // Without the music, with a load address in the header, init 0.
        bytes.truncate(HEADER + 2 + Music::default().to_bin().unwrap().len());
        bytes[8..12].copy_from_slice(&[0x10, 0x00, 0, 0]);
        bytes.drain(HEADER..HEADER + 2);
        let tune = SidTune::parse(&bytes).unwrap();
        assert_eq!((tune.load, tune.init, tune.music), (0x1000, 0x1000, None));
        bytes[3] = b'X';
        assert!(SidTune::parse(&bytes).is_err());
        bytes[..4].copy_from_slice(b"RSID");
        assert!(SidTune::parse(&bytes).unwrap_err().contains("RSID"));
        bytes[..4].copy_from_slice(b"PSID");
        bytes[0x0c..0x0e].copy_from_slice(&[0, 0]);
        assert!(SidTune::parse(&bytes).is_err(), "play address 0");
        assert!(SidTune::parse(b"PSID").is_err());
    }
}
