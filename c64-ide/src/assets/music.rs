//! Music for the SID: instruments, patterns, the songs that play them on the
//! three voices, and sound effects (decision 0047). The export
//! contains the data and the routine that plays them (`music_player.asm`):
//! the program calls `<name>_init` with a song, then `<name>_play` on every
//! frame, and `<name>_sfx` to start an effect.

use std::path::Path;

use c64_core::VideoStandard;
use c64_i18n::tr;
use serde::{Deserialize, Serialize};

use super::{GENERATED_MARK, byte_lines, label_from};
use crate::indent::{tab_width, unit};

pub const EXTENSION: &str = "music";
pub const VOICES: usize = 3;
/// Rows kept for every pattern; the music only plays the first `rows`.
pub const MAX_ROWS: usize = 64;
pub const MAX_PATTERNS: usize = 128;
/// Positions of one song.
pub const MAX_POSITIONS: usize = 128;
/// Positions of all the songs together: the player numbers them with a byte.
pub const MAX_TOTAL_POSITIONS: usize = 255;
pub const MAX_SONGS: usize = 16;
pub const MAX_EFFECTS: usize = 32;
/// Instruments are numbered from 1.
pub const MAX_INSTRUMENTS: usize = 31;
pub const MAX_WAVE_STEPS: usize = 16;
/// The player reaches the wave steps of all the instruments with one byte.
pub const MAX_TOTAL_WAVE_STEPS: usize = 256;
/// A row is read two frames before it is played.
pub const MIN_SPEED: u8 = 3;
pub const MAX_SPEED: u8 = 63;
/// Largest transposition of a wave step, in semitones.
pub const MAX_TRANSPOSE: i8 = 24;
/// Address of the `.bin` export: init at $1000, play at $1003, sfx at
/// $1006.
pub const BIN_ADDRESS: u16 = 0x1000;

/// A♯7, the highest note the SID reaches on a PAL machine (an NTSC one
/// reaches B-7, but the notes are the same on both).
pub const NOTE_MAX: u8 = 94;
pub const NOTE_OFF: u8 = 0x60;
pub const NOTE_NONE: u8 = 0x61;

const PLAYER: &str = include_str!("music_player.asm");
const NOTE_NAMES: [&str; 12] = [
    "C-", "C#", "D-", "D#", "E-", "F-", "F#", "G-", "G#", "A-", "A#", "B-",
];

/// Commands of the player, with the meaning of their parameter.
pub const COMMANDS: [u8; 8] = [0x1, 0x2, 0x3, 0x5, 0x6, 0xc, 0xd, 0xf];

/// Notation of trackers, the same in every language: `C-4`, `A#3`.
pub fn note_text(note: u8) -> String {
    match note {
        0..=NOTE_MAX => format!("{}{}", NOTE_NAMES[note as usize % 12], note / 12),
        NOTE_OFF => "===".into(),
        _ => "...".into(),
    }
}

fn parse_note(text: &str) -> Option<u8> {
    match text {
        "..." => return Some(NOTE_NONE),
        "===" => return Some(NOTE_OFF),
        _ => {}
    }
    let name = NOTE_NAMES.iter().position(|n| text.starts_with(n))?;
    let octave: u8 = text[2..].parse().ok()?;
    let note = octave.checked_mul(12)?.checked_add(name as u8)?;
    (note <= NOTE_MAX).then_some(note)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    /// 0 to [`NOTE_MAX`], [`NOTE_OFF`] or [`NOTE_NONE`].
    pub note: u8,
    /// 0: the one already selected.
    pub instrument: u8,
    /// 0: none.
    pub command: u8,
    pub parameter: u8,
}

impl Default for Row {
    fn default() -> Self {
        Self {
            note: NOTE_NONE,
            instrument: 0,
            command: 0,
            parameter: 0,
        }
    }
}

impl Row {
    /// `C-4 01 37F`: note, instrument, command and parameter.
    pub fn text(&self) -> String {
        let instrument = match self.instrument {
            0 => "..".into(),
            i => format!("{i:02X}"),
        };
        let command = match self.command {
            0 => "...".into(),
            c => format!("{c:X}{:02X}", self.parameter),
        };
        format!("{} {instrument} {command}", note_text(self.note))
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let error = || tr!("Invalid music row: \"{text}\"", text = text);
        let parts: Vec<&str> = text.split_whitespace().collect();
        let [note, instrument, command] = parts[..] else {
            return Err(error());
        };
        let mut row = Self {
            note: parse_note(note).ok_or_else(error)?,
            ..Self::default()
        };
        if instrument != ".." {
            row.instrument = u8::from_str_radix(instrument, 16).map_err(|_| error())?;
        }
        if command != "..." {
            let value = u16::from_str_radix(command, 16).map_err(|_| error())?;
            row.command = (value >> 8) as u8;
            row.parameter = value as u8;
        }
        if row.instrument as usize > MAX_INSTRUMENTS || row.command > 15 {
            return Err(error());
        }
        Ok(row)
    }
}

pub type Pattern = [Row; MAX_ROWS];

pub fn empty_pattern() -> Pattern {
    [Row::default(); MAX_ROWS]
}

/// Note of a wave step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepNote {
    /// Semitones added to the note played.
    Relative(i8),
    /// Always this note (drums).
    Fixed(u8),
}

/// What an instrument does during one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaveStep {
    /// Bits of the control register, GATE aside.
    pub control: u8,
    pub note: StepNote,
}

impl WaveStep {
    pub fn new(control: u8) -> Self {
        Self {
            control,
            note: StepNote::Relative(0),
        }
    }

    /// `40 +12` or `80 =C-5`.
    fn text(&self) -> String {
        match self.note {
            StepNote::Relative(n) => format!("{:02X} {n:+}", self.control),
            StepNote::Fixed(n) => format!("{:02X} ={}", self.control, note_text(n)),
        }
    }

    fn parse(text: &str) -> Result<Self, String> {
        let error = || tr!("Invalid wave step: \"{text}\"", text = text);
        let (control, note) = text.split_once(' ').ok_or_else(error)?;
        let control = u8::from_str_radix(control, 16).map_err(|_| error())? & 0xfe;
        let note = match note.strip_prefix('=') {
            Some(n) => StepNote::Fixed(parse_note(n).filter(|&n| n <= NOTE_MAX).ok_or_else(error)?),
            None => StepNote::Relative(
                note.parse::<i8>()
                    .ok()
                    .filter(|n| (-MAX_TRANSPOSE..=MAX_TRANSPOSE).contains(n))
                    .ok_or_else(error)?,
            ),
        };
        Ok(Self { control, note })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instrument {
    pub name: String,
    /// 0 to 15 each.
    pub attack: u8,
    pub decay: u8,
    pub sustain: u8,
    pub release: u8,
    /// 12 bits, then the change on each frame.
    pub pulse_width: u16,
    pub pulse_speed: u8,
    /// Frames before the vibrato; depth 0 (none) to 7; frames per half cycle.
    pub vibrato_delay: u8,
    pub vibrato_depth: u8,
    pub vibrato_speed: u8,
    /// Filter mode: bits 4 (low-pass), 5 (band-pass) and 6 (high-pass) of
    /// $D418; 0: the voice is not filtered.
    pub filter: u8,
    pub cutoff: u8,
    pub resonance: u8,
    /// Change of the cutoff on each frame.
    pub sweep: i8,
    /// One step per frame; after the last one, back to `wave_loop`.
    pub wave: Vec<WaveStep>,
    pub wave_loop: usize,
}

impl Instrument {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            attack: 0,
            decay: 9,
            sustain: 8,
            release: 6,
            pulse_width: 0x800,
            pulse_speed: 0,
            vibrato_delay: 0,
            vibrato_depth: 0,
            vibrato_speed: 4,
            filter: 0,
            cutoff: 0x60,
            resonance: 8,
            sweep: 0,
            wave: vec![WaveStep::new(0x40)],
            wave_loop: 0,
        }
    }
}

/// Instruments of a new music: something to start with.
fn starters() -> Vec<Instrument> {
    let fixed = |control, note| WaveStep {
        control,
        note: StepNote::Fixed(note),
    };
    let up = |control, n| WaveStep {
        control,
        note: StepNote::Relative(n),
    };
    vec![
        Instrument {
            pulse_speed: 24,
            vibrato_delay: 20,
            vibrato_depth: 4,
            ..Instrument::new("lead")
        },
        Instrument {
            sustain: 6,
            release: 4,
            filter: 0x10,
            cutoff: 0x70,
            sweep: -2,
            wave: vec![WaveStep::new(0x20)],
            ..Instrument::new("bass")
        },
        Instrument {
            sustain: 5,
            wave: vec![up(0x40, 0), up(0x40, 4), up(0x40, 7)],
            ..Instrument::new("major arpeggio")
        },
        Instrument {
            decay: 8,
            sustain: 0,
            release: 8,
            wave: vec![
                fixed(0x80, 70),
                fixed(0x40, 40),
                fixed(0x40, 33),
                fixed(0x40, 28),
                fixed(0x40, 24),
                fixed(0x10, 20),
                fixed(0x10, 16),
            ],
            wave_loop: 6,
            ..Instrument::new("kick")
        },
        Instrument {
            decay: 8,
            sustain: 0,
            release: 8,
            wave: vec![
                fixed(0x80, 78),
                fixed(0x40, 52),
                fixed(0x40, 47),
                fixed(0x80, 74),
            ],
            wave_loop: 3,
            ..Instrument::new("snare")
        },
        Instrument {
            decay: 4,
            sustain: 0,
            release: 4,
            wave: vec![fixed(0x80, 92)],
            ..Instrument::new("hi-hat")
        },
    ]
}

/// A song: the patterns each voice plays, position after position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Song {
    pub name: String,
    /// Frames per row at the start (command F changes it).
    pub speed: u8,
    /// Position where the song goes on after the last one.
    pub loop_position: usize,
    /// Pattern of each voice, for each position.
    pub order: Vec<[u8; VOICES]>,
}

impl Song {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            speed: 6,
            loop_position: 0,
            order: vec![[0, 1, 2]],
        }
    }
}

/// A sound effect: one note of an instrument on voice 3, its gate held for
/// `length` frames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundEffect {
    pub name: String,
    /// From 1.
    pub instrument: u8,
    pub note: u8,
    pub length: u8,
}

impl SoundEffect {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            instrument: 1,
            note: 48,
            length: 10,
        }
    }
}

/// What a `.sid` file says about the music.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SidInfo {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub released: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Music {
    /// Rows played in each pattern, in every song.
    pub rows: usize,
    pub songs: Vec<Song>,
    pub patterns: Vec<Pattern>,
    pub instruments: Vec<Instrument>,
    pub effects: Vec<SoundEffect>,
    pub sid: SidInfo,
    pub auto_export: bool,
    /// Machine the music is written for: its notes and its tempo.
    pub standard: VideoStandard,
    /// The player reads `$02A6` and plays on the other standard too, with
    /// its notes and the same tempo (decision 0047).
    pub adapt: bool,
}

impl Default for Music {
    fn default() -> Self {
        Self {
            rows: 32,
            songs: vec![Song::new("main")],
            patterns: vec![empty_pattern(); VOICES],
            instruments: starters(),
            effects: Vec::new(),
            sid: SidInfo::default(),
            auto_export: true,
            standard: VideoStandard::Pal,
            adapt: false,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct SavedMusic {
    /// Files of one song, before decision 0047: its speed, loop and order at
    /// the top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    speed: Option<u8>,
    rows: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    loop_position: Option<usize>,
    #[serde(default = "yes")]
    auto_export: bool,
    /// Files written before NTSC are PAL.
    #[serde(default)]
    standard: VideoStandard,
    #[serde(default)]
    adapt: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    order: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "is_default")]
    sid: SidInfo,
    #[serde(rename = "song", default)]
    songs: Vec<SavedSong>,
    #[serde(rename = "instrument", default)]
    instruments: Vec<SavedInstrument>,
    #[serde(rename = "effect", default, skip_serializing_if = "Vec::is_empty")]
    effects: Vec<SavedEffect>,
    #[serde(rename = "pattern", default)]
    patterns: Vec<SavedPattern>,
}

fn is_default(info: &SidInfo) -> bool {
    *info == SidInfo::default()
}

#[derive(Serialize, Deserialize)]
struct SavedSong {
    name: String,
    speed: u8,
    #[serde(default)]
    loop_position: usize,
    /// `00 01 02`: hexadecimal pattern numbers of the three voices.
    order: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct SavedEffect {
    name: String,
    instrument: u8,
    /// `C-4`.
    note: String,
    length: u8,
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize)]
struct SavedPattern {
    /// Rows up to the last one that is not empty.
    rows: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct SavedInstrument {
    name: String,
    attack: u8,
    decay: u8,
    sustain: u8,
    release: u8,
    pulse_width: u16,
    #[serde(default)]
    pulse_speed: u8,
    #[serde(default)]
    vibrato_delay: u8,
    #[serde(default)]
    vibrato_depth: u8,
    #[serde(default)]
    vibrato_speed: u8,
    #[serde(default)]
    filter: u8,
    #[serde(default)]
    cutoff: u8,
    #[serde(default)]
    resonance: u8,
    #[serde(default)]
    sweep: i8,
    wave: Vec<String>,
    #[serde(default)]
    wave_loop: usize,
}

/// Bytes of a pattern, and what the player knows before reading each row:
/// the offset of the next byte and the empty rows left.
struct Encoded {
    bytes: Vec<u8>,
    cursors: Vec<(u16, u8)>,
}

/// Format read by the player: `$E0+n p` command, `$C0+n` instrument, then one
/// byte that ends the row: a note, `$60` note off, `$61` nothing, or `$80+n`
/// for an empty row followed by `n` others.
fn encode(rows: &[Row]) -> Encoded {
    let mut out = Encoded {
        bytes: Vec::new(),
        cursors: Vec::new(),
    };
    let mut i = 0;
    while i < rows.len() {
        out.cursors.push((out.bytes.len() as u16, 0));
        let row = rows[i];
        if row == Row::default() {
            let more = rows[i + 1..]
                .iter()
                .take_while(|r| **r == Row::default())
                .count();
            out.bytes.push(0x80 + more as u8);
            let next = out.bytes.len() as u16;
            out.cursors
                .extend((1..=more).rev().map(|left| (next, left as u8)));
            i += more + 1;
            continue;
        }
        if row.command != 0 {
            out.bytes.extend([0xe0 + row.command, row.parameter]);
        }
        if row.instrument != 0 {
            out.bytes.push(0xc0 + row.instrument);
        }
        out.bytes.push(row.note);
        i += 1;
    }
    out
}

/// Frequency register of a note on a machine of this standard.
fn frequency(note: u8, standard: VideoStandard) -> u16 {
    let hz = 440.0 * 2f64.powf((note as f64 - 57.0) / 12.0);
    (hz * 16_777_216.0 / f64::from(c64_core::Timing::of(standard).clock_hz))
        .round()
        .min(65535.0) as u16
}

/// Music assembled at an address, for the `.bin` and the playback.
pub struct Image {
    pub address: u16,
    pub bytes: Vec<u8>,
    symbols: std::collections::HashMap<String, u16>,
    /// Pattern of each position and voice, then the cursors of each pattern.
    cursors: Vec<Vec<(u16, u8)>>,
    /// Positions of all the songs, one after the other.
    order: Vec<[usize; VOICES]>,
    /// First position, end and loop position of each song, in `order`.
    songs: Vec<(usize, usize, usize)>,
}

impl Image {
    /// Address of a label of the player.
    pub fn address_of(&self, name: &str) -> u16 {
        self.symbols[&format!("m_{name}")]
    }

    /// First position of a song, its end and its loop position, counted
    /// among the positions of all the songs.
    pub fn song(&self, song: usize) -> Option<(usize, usize, usize)> {
        self.songs.get(song).copied()
    }

    /// Where voice `voice` reads before row `row` of a position (counted
    /// among all the songs): address, and empty rows left. `None` past the
    /// end.
    pub fn cursor(&self, position: usize, voice: usize, row: usize) -> Option<(u16, u8)> {
        let pattern = self.order.get(position)?[voice];
        let (offset, rest) = *self.cursors[pattern].get(row)?;
        Some((self.address_of(&format!("pattern{pattern}")) + offset, rest))
    }
}

impl Music {
    /// Adds the empty patterns up to number `index`.
    pub fn ensure_pattern(&mut self, index: usize) {
        if index >= self.patterns.len() {
            self.patterns.resize(index + 1, empty_pattern());
        }
    }

    /// Patterns played by all the songs, position after position.
    fn all_positions(&self) -> impl Iterator<Item = &[u8; VOICES]> {
        self.songs.iter().flat_map(|s| &s.order)
    }

    pub fn total_positions(&self) -> usize {
        self.songs.iter().map(|s| s.order.len()).sum()
    }

    /// First pattern used nowhere and empty, created if needed.
    pub fn free_pattern(&self, taken: &[u8]) -> Option<u8> {
        (0..MAX_PATTERNS as u8).find(|&p| {
            !taken.contains(&p)
                && !self.all_positions().flatten().any(|&o| o == p)
                && self
                    .patterns
                    .get(p as usize)
                    .is_none_or(|rows| *rows == empty_pattern())
        })
    }

    pub fn wave_steps(&self) -> usize {
        self.instruments.iter().map(|i| i.wave.len()).sum()
    }

    /// Removes an instrument (from 0); the patterns and the effects follow
    /// the new numbers.
    pub fn remove_instrument(&mut self, index: usize) {
        self.instruments.remove(index);
        let number = index as u8 + 1;
        for row in self.patterns.iter_mut().flatten() {
            if row.instrument == number {
                row.instrument = 0;
            } else if row.instrument > number {
                row.instrument -= 1;
            }
        }
        for e in &mut self.effects {
            if e.instrument > number {
                e.instrument -= 1;
            }
            e.instrument = e.instrument.clamp(1, self.instruments.len().max(1) as u8);
        }
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| tr!("{path}: {error}", path = path.display(), error = e))?;
        Self::parse(&text, &path.display().to_string())
    }

    /// A music from the text of a `.music` file; `path` names it in errors.
    pub fn parse(text: &str, path: &str) -> Result<Self, String> {
        let saved: SavedMusic =
            toml::from_str(text).map_err(|e| tr!("{path}: {error}", path = path, error = e))?;
        let mut music = Self {
            rows: saved.rows.clamp(1, MAX_ROWS),
            songs: Vec::new(),
            patterns: Vec::new(),
            instruments: Vec::new(),
            effects: Vec::new(),
            sid: saved.sid,
            auto_export: saved.auto_export,
            standard: saved.standard,
            adapt: saved.adapt,
        };
        let mut songs = saved.songs;
        if songs.is_empty() {
            songs.push(SavedSong {
                name: "main".into(),
                speed: saved.speed.unwrap_or(6),
                loop_position: saved.loop_position.unwrap_or(0),
                order: saved.order.unwrap_or_default(),
            });
        }
        let positions: usize = songs.iter().map(|s| s.order.len()).sum();
        if saved.patterns.len() > MAX_PATTERNS
            || songs.len() > MAX_SONGS
            || songs.iter().any(|s| s.order.len() > MAX_POSITIONS)
            || positions > MAX_TOTAL_POSITIONS
            || saved.instruments.len() > MAX_INSTRUMENTS
            || saved.effects.len() > MAX_EFFECTS
        {
            return Err(tr!(
                "{path}: too many patterns, songs, positions, instruments or effects",
                path = path
            ));
        }
        for p in &saved.patterns {
            let mut pattern = empty_pattern();
            if p.rows.len() > MAX_ROWS {
                return Err(tr!(
                    "{path}: a pattern has more than {max} rows",
                    path = path,
                    max = MAX_ROWS
                ));
            }
            for (row, text) in pattern.iter_mut().zip(&p.rows) {
                *row = Row::parse(text)?;
            }
            music.patterns.push(pattern);
        }
        for saved_song in songs {
            let mut song = Song {
                name: saved_song.name,
                speed: saved_song.speed.clamp(MIN_SPEED, MAX_SPEED),
                loop_position: saved_song.loop_position,
                order: Vec::new(),
            };
            for line in &saved_song.order {
                let numbers: Vec<u8> = line
                    .split_whitespace()
                    .filter_map(|n| u8::from_str_radix(n, 16).ok())
                    .filter(|&n| (n as usize) < MAX_PATTERNS)
                    .collect();
                let position: [u8; VOICES] = numbers.try_into().map_err(|_| {
                    tr!(
                        "Invalid position: \"{text}\" (three patterns expected)",
                        text = line
                    )
                })?;
                for n in position {
                    music.ensure_pattern(n as usize);
                }
                song.order.push(position);
            }
            if song.order.is_empty() {
                song.order.push([0, 1, 2]);
                music.ensure_pattern(2);
            }
            song.loop_position = song.loop_position.min(song.order.len() - 1);
            music.songs.push(song);
        }
        for i in saved.instruments {
            let wave = i
                .wave
                .iter()
                .take(MAX_WAVE_STEPS)
                .map(|s| WaveStep::parse(s))
                .collect::<Result<Vec<_>, _>>()?;
            let wave = if wave.is_empty() {
                vec![WaveStep::new(0x40)]
            } else {
                wave
            };
            music.instruments.push(Instrument {
                name: i.name,
                attack: i.attack & 15,
                decay: i.decay & 15,
                sustain: i.sustain & 15,
                release: i.release & 15,
                pulse_width: i.pulse_width & 0xfff,
                pulse_speed: i.pulse_speed,
                vibrato_delay: i.vibrato_delay,
                vibrato_depth: i.vibrato_depth.min(7),
                vibrato_speed: i.vibrato_speed.max(1),
                filter: i.filter & 0x70,
                cutoff: i.cutoff,
                resonance: i.resonance & 15,
                sweep: i.sweep,
                wave_loop: i.wave_loop.min(wave.len() - 1),
                wave,
            });
        }
        if music.instruments.is_empty() {
            music.instruments.push(Instrument::new("instrument"));
        }
        for e in saved.effects {
            let note = parse_note(&e.note)
                .filter(|&n| n <= NOTE_MAX)
                .ok_or_else(|| tr!("Invalid note: \"{text}\"", text = e.note))?;
            music.effects.push(SoundEffect {
                name: e.name,
                instrument: e.instrument.clamp(1, music.instruments.len() as u8),
                note,
                length: e.length.max(1),
            });
        }
        if music.wave_steps() > MAX_TOTAL_WAVE_STEPS {
            return Err(tr!(
                "{path}: more than {max} wave steps in all",
                path = path,
                max = MAX_TOTAL_WAVE_STEPS
            ));
        }
        Ok(music)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        super::write_file(path, self.to_toml().as_bytes())
    }

    /// Text of the `.music` file.
    pub fn to_toml(&self) -> String {
        let patterns = self.patterns.iter().map(|p| {
            let used = p
                .iter()
                .rposition(|r| *r != Row::default())
                .map_or(0, |i| i + 1);
            SavedPattern {
                rows: p[..used].iter().map(Row::text).collect(),
            }
        });
        let saved = SavedMusic {
            speed: None,
            rows: self.rows,
            loop_position: None,
            auto_export: self.auto_export,
            standard: self.standard,
            adapt: self.adapt,
            order: None,
            sid: self.sid.clone(),
            songs: self
                .songs
                .iter()
                .map(|s| SavedSong {
                    name: s.name.clone(),
                    speed: s.speed,
                    loop_position: s.loop_position,
                    order: s
                        .order
                        .iter()
                        .map(|[a, b, c]| format!("{a:02X} {b:02X} {c:02X}"))
                        .collect(),
                })
                .collect(),
            effects: self
                .effects
                .iter()
                .map(|e| SavedEffect {
                    name: e.name.clone(),
                    instrument: e.instrument,
                    note: note_text(e.note),
                    length: e.length,
                })
                .collect(),
            instruments: self
                .instruments
                .iter()
                .map(|i| SavedInstrument {
                    name: i.name.clone(),
                    attack: i.attack,
                    decay: i.decay,
                    sustain: i.sustain,
                    release: i.release,
                    pulse_width: i.pulse_width,
                    pulse_speed: i.pulse_speed,
                    vibrato_delay: i.vibrato_delay,
                    vibrato_depth: i.vibrato_depth,
                    vibrato_speed: i.vibrato_speed,
                    filter: i.filter,
                    cutoff: i.cutoff,
                    resonance: i.resonance,
                    sweep: i.sweep,
                    wave: i.wave.iter().map(WaveStep::text).collect(),
                    wave_loop: i.wave_loop,
                })
                .collect(),
            patterns: patterns.collect(),
        };
        toml::to_string(&saved).expect("music as TOML")
    }

    /// Patterns that are played, in the order of their export.
    fn used_patterns(&self) -> Vec<u8> {
        let mut used: Vec<u8> = self.all_positions().flatten().copied().collect();
        used.sort_unstable();
        used.dedup();
        used
    }

    /// Rows of a pattern as the player can read them: no instrument that does
    /// not exist, no speed out of its limits.
    fn played_rows(&self, pattern: u8) -> Vec<Row> {
        let rows = &self.patterns[pattern as usize][..self.rows];
        rows.iter()
            .map(|&(mut row)| {
                if row.instrument as usize > self.instruments.len() {
                    row.instrument = 0;
                }
                if row.command == 0xf {
                    row.parameter = row.parameter.clamp(MIN_SPEED, MAX_SPEED);
                }
                row
            })
            .collect()
    }

    /// What the player's init sets from `$02A6` (1 PAL, 0 NTSC): the first
    /// note of the NTSC table, and on each machine every how many calls of
    /// play a frame is skipped (NTSC) or doubled (PAL), 0 for none.
    fn machine_labels(&self) -> [(&'static str, usize); 3] {
        let notes = NOTE_MAX as usize + 2;
        match (self.adapt, self.standard) {
            (false, _) => [("ntsc_notes", 0), ("pal_pace", 0), ("ntsc_pace", 0)],
            // 50 frames in 60 calls, 60 frames in 50 calls.
            (true, VideoStandard::Pal) => {
                [("ntsc_notes", notes), ("pal_pace", 0), ("ntsc_pace", 6)]
            }
            (true, VideoStandard::Ntsc) => {
                [("ntsc_notes", notes), ("pal_pace", 5), ("ntsc_pace", 0)]
            }
        }
    }

    /// Source of the player and the data; every label starts with `prefix`.
    fn source(&self, prefix: &str) -> String {
        let tab = unit(tab_width());
        let mut out: Vec<String> = [("rows", self.rows)]
            .into_iter()
            .chain(self.machine_labels())
            .map(|(name, value)| format!(".label @{name} = {value}"))
            .collect();
        out.extend(PLAYER.lines().map(|l| match l.strip_prefix("    ") {
            Some(code) => format!("{tab}{code}"),
            None => l.to_owned(),
        }));
        let table = |out: &mut Vec<String>, name: &str, bytes: Vec<u8>| {
            out.push(format!("@{name}:"));
            out.extend(byte_lines(&bytes, 16, &tab));
        };
        // One more note than NOTE_MAX, for the vibrato of the highest one.
        let standards = if self.adapt {
            vec![VideoStandard::Pal, VideoStandard::Ntsc]
        } else {
            vec![self.standard]
        };
        let names: Vec<&str> = standards.iter().map(|s| s.name()).collect();
        let freqs: Vec<u16> = standards
            .iter()
            .flat_map(|s| (0..=NOTE_MAX + 1).map(|n| frequency(n, *s)))
            .collect();
        out.push(format!(
            "\n// Frequencies of the notes ({}), from C-0.",
            names.join(", then ")
        ));
        table(
            &mut out,
            "freq_lo",
            freqs.iter().map(|f| *f as u8).collect(),
        );
        table(
            &mut out,
            "freq_hi",
            freqs.iter().map(|f| (f >> 8) as u8).collect(),
        );

        out.push("\n// Instruments.".into());
        let mut starts = Vec::new();
        let mut start = 0;
        for i in &self.instruments {
            starts.push(start as u8);
            start += i.wave.len();
        }
        type Field = fn(&Instrument) -> u8;
        let fields: [(&str, Field); 14] = [
            ("ad", |i| i.attack << 4 | i.decay),
            ("sr", |i| i.sustain << 4 | i.release),
            ("pulse_lo", |i| i.pulse_width as u8),
            ("pulse_hi", |i| (i.pulse_width >> 8) as u8),
            ("pulse_speed", |i| i.pulse_speed),
            ("vib_delay", |i| i.vibrato_delay),
            ("vib_shift", |i| match i.vibrato_depth {
                0 => 0,
                d => 8 - d,
            }),
            ("vib_speed", |i| i.vibrato_speed),
            ("filter", |i| i.filter),
            ("resonance", |i| i.resonance << 4),
            ("cutoff", |i| i.cutoff),
            ("sweep", |i| i.sweep as u8),
            ("wave_length", |i| i.wave.len() as u8),
            ("wave_loop", |i| i.wave_loop as u8),
        ];
        for (name, field) in fields {
            let bytes = self.instruments.iter().map(field).collect();
            table(&mut out, &format!("ins_{name}"), bytes);
        }
        table(&mut out, "ins_wave", starts);
        let steps = || self.instruments.iter().flat_map(|i| &i.wave);
        table(
            &mut out,
            "wave_control",
            steps().map(|s| s.control | 1).collect(),
        );
        let notes = steps().map(|s| match s.note {
            StepNote::Relative(n) => (0x40 + n) as u8,
            StepNote::Fixed(n) => 0x80 | n,
        });
        table(&mut out, "wave_note", notes.collect());

        out.push("\n// Sound effects: instrument, note, frames.".into());
        let last = self.instruments.len() as u8;
        let effects =
            |f: fn(&SoundEffect, u8) -> u8| self.effects.iter().map(|e| f(e, last)).collect();
        table(
            &mut out,
            "sfx_instrument",
            effects(|e, last| e.instrument.clamp(1, last) - 1),
        );
        table(&mut out, "sfx_note", effects(|e, _| e.note.min(NOTE_MAX)));
        table(&mut out, "sfx_length", effects(|e, _| e.length.max(1)));

        out.push("\n// Songs: first position, end, loop position and speed.".into());
        let songs = self.song_ranges();
        table(
            &mut out,
            "song_first",
            songs.iter().map(|s| s.0 as u8).collect(),
        );
        table(
            &mut out,
            "song_end",
            songs.iter().map(|s| s.1 as u8).collect(),
        );
        table(
            &mut out,
            "song_loop",
            songs.iter().map(|s| s.2 as u8).collect(),
        );
        table(
            &mut out,
            "song_speed",
            self.songs.iter().map(|s| s.speed).collect(),
        );
        out.push("\n// Pattern of each position, for each voice.".into());
        let used = self.used_patterns();
        let index = |p: u8| used.iter().position(|u| *u == p).unwrap() as u8;
        for v in 0..VOICES {
            let bytes = self.all_positions().map(|o| index(o[v])).collect();
            table(&mut out, &format!("order{}", v + 1), bytes);
        }
        out.push("\n// Patterns.".into());
        for (name, part) in [("pattern_lo", '<'), ("pattern_hi", '>')] {
            out.push(format!("@{name}:"));
            for i in 0..used.len() {
                out.push(format!("{tab}.byte {part}@pattern{i}"));
            }
        }
        for (i, p) in used.iter().enumerate() {
            let bytes = encode(&self.played_rows(*p)).bytes;
            table(&mut out, &format!("pattern{i}"), bytes);
        }
        out.push(String::new());
        out.join("\n").replace('@', &format!("{prefix}_"))
    }

    /// First position, end and loop position of each song, counted among
    /// the positions of all the songs.
    fn song_ranges(&self) -> Vec<(usize, usize, usize)> {
        let mut first = 0;
        self.songs
            .iter()
            .map(|s| {
                let range = (first, first + s.order.len(), first + s.loop_position);
                first += s.order.len();
                range
            })
            .collect()
    }

    /// KickAss source: the player, then the data.
    pub fn to_asm(&self, source_name: &str) -> String {
        let prefix = label_from(source_name.split('.').next().unwrap_or(source_name));
        let songs: Vec<String> = self
            .songs
            .iter()
            .enumerate()
            .map(|(i, s)| format!("{i} {}", s.name))
            .collect();
        let effects: Vec<String> = self
            .effects
            .iter()
            .enumerate()
            .map(|(i, e)| format!("{i} {}", e.name))
            .collect();
        format!(
            "{GENERATED_MARK} from {source_name}: edit the music, not this file.\n\
             // lda #song, jsr {prefix}_init: starts a song ({}).\n\
             // jsr {prefix}_play: to call on every frame.\n\
             // lda #effect, jsr {prefix}_sfx: plays a sound effect on voice 3 ({}).\n\
             // They change A, X and Y. Place in RAM, anywhere the CPU can read it.\n\
             // {}\n{}",
            songs.join(", "),
            if effects.is_empty() {
                "none yet".to_owned()
            } else {
                effects.join(", ")
            },
            self.standard_note(),
            self.source(&prefix)
        )
    }

    /// What the export says about the machine.
    fn standard_note(&self) -> String {
        let (written, other) = (self.standard.name(), self.standard.other().name());
        if self.adapt {
            format!(
                "Written for {written}; init reads $02A6 and plays on {other} too, \
                 with its notes and the same tempo."
            )
        } else {
            format!(
                "Written for {written}: on {other} it plays out of tune and at the wrong speed."
            )
        }
    }

    /// Assembles the player and the data at `address`.
    pub fn image(&self, address: u16) -> Result<Image, String> {
        let text = format!("* = ${address:04x}\n{}", self.source("m"));
        let (prg, symbols) = c64_toolchain::builtin::assemble_text("music", &text)?;
        let used = self.used_patterns();
        let index = |p: u8| used.iter().position(|u| *u == p).unwrap();
        Ok(Image {
            address,
            bytes: prg[2..].to_vec(),
            symbols: symbols
                .into_iter()
                .map(|s| (s.name, s.value as u16))
                .collect(),
            cursors: used
                .iter()
                .map(|p| encode(&self.played_rows(*p)).cursors)
                .collect(),
            order: self.all_positions().map(|o| o.map(index)).collect(),
            songs: self.song_ranges(),
        })
    }

    /// Player and data ready to load at [`BIN_ADDRESS`].
    pub fn to_bin(&self) -> Result<Vec<u8>, String> {
        Ok(self.image(BIN_ADDRESS)?.bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_and_steps_as_text() {
        for text in ["C-4 01 37F", "... .. ...", "=== .. F06", "A#7 1F ..."] {
            assert_eq!(Row::parse(text).unwrap().text(), text);
        }
        for text in ["", "B-7 .. ...", "H-4 .. ...", "C-4 20 ...", "C-4 é ..."] {
            assert!(Row::parse(text).is_err(), "{text}");
        }
        assert_eq!(Row::parse("A-4 .. ...").unwrap().note, 57);
        assert_eq!(frequency(57, VideoStandard::Pal), 7493, "440 Hz");
        assert_eq!(frequency(57, VideoStandard::Ntsc), 7218, "440 Hz");
        for text in ["40 +0", "14 -12", "80 =C-5"] {
            assert_eq!(WaveStep::parse(text).unwrap().text(), text);
        }
        for text in ["40", "40 +25", "80 ====", "zz +0"] {
            assert!(WaveStep::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn patterns_are_packed() {
        let mut rows = [Row::default(); 8];
        rows[0] = Row::parse("C-1 02 104").unwrap();
        rows[4] = Row::parse("=== .. ...").unwrap();
        let e = encode(&rows);
        assert_eq!(e.bytes, [0xe1, 0x04, 0xc2, 12, 0x82, 0x60, 0x82]);
        assert_eq!(
            e.cursors,
            [
                (0, 0),
                (4, 0),
                (5, 2),
                (5, 1),
                (5, 0),
                (6, 0),
                (7, 2),
                (7, 1)
            ]
        );
    }

    #[test]
    fn save_load_and_exports() {
        let tmp = crate::project::tests::TempDir::new();
        let path = tmp.0.join("tune.music");
        let mut music = Music::default();
        music.patterns[1][5] = Row::parse("E-3 02 F05").unwrap();
        music.songs[0].order.push([1, 0, 4]);
        music.ensure_pattern(4);
        music.songs[0].loop_position = 1;
        music.songs.push(Song::new("jingle"));
        music.effects.push(SoundEffect::new("jump"));
        music.sid.title = "Tune".into();
        (music.standard, music.adapt) = (VideoStandard::Ntsc, true);
        music.save(&path).unwrap();
        assert_eq!(Music::load(&path).unwrap(), music);
        // A file written before NTSC is PAL, not adapted.
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("standard = \"ntsc\"\nadapt = true\n"),
            "{text}"
        );
        let old: String = text
            .lines()
            .filter(|l| !l.starts_with("standard") && !l.starts_with("adapt"))
            .map(|l| format!("{l}\n"))
            .collect();
        std::fs::write(&path, old).unwrap();
        let loaded = Music::load(&path).unwrap();
        assert_eq!((loaded.standard, loaded.adapt), (VideoStandard::Pal, false));

        let asm = music.to_asm("tune.music");
        assert!(asm.starts_with(GENERATED_MARK));
        assert!(asm.contains(
            "\ntune_init:\n    jmp tune_start\ntune_play:\n    jmp tune_paced\ntune_sfx:\n"
        ));
        assert!(asm.contains("(0 main, 1 jingle)"), "{asm}");
        assert!(asm.contains("(0 jump)"));
        assert!(!asm.contains('@'));
        assert!(asm.contains("Written for NTSC; init reads $02A6"));
        assert!(asm.contains("Frequencies of the notes (PAL, then NTSC)"));
        let bin = music.to_bin().unwrap();
        assert_eq!(
            (bin[0], bin[3], bin[6]),
            (0x4c, 0x4c, 0x4c),
            "init, play, sfx"
        );

        music.remove_instrument(0);
        assert_eq!(music.patterns[1][5].instrument, 1);
        music.remove_instrument(0);
        assert_eq!(music.patterns[1][5].instrument, 0);

        std::fs::write(&path, "speed = 6\nrows = 32\norder = [\"00 01\"]\n").unwrap();
        assert!(Music::load(&path).is_err());
    }

    /// Files of one song, before songs existed, are read as a song "main".
    #[test]
    fn files_of_one_song() {
        let old = "speed = 5\nrows = 16\nloop_position = 1\norder = [\"00 01 02\", \"03 01 02\"]\n";
        let music = Music::parse(old, "old.music").unwrap();
        assert_eq!(music.songs.len(), 1);
        let song = &music.songs[0];
        assert_eq!(
            (song.name.as_str(), song.speed, song.loop_position),
            ("main", 5, 1)
        );
        assert_eq!(song.order, [[0, 1, 2], [3, 1, 2]]);
        let text = music.to_toml();
        assert!(
            text.contains("[[song]]") && !text.starts_with("speed"),
            "{text}"
        );
        assert_eq!(Music::parse(&text, "new.music").unwrap(), music);
    }
}
