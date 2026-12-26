//! Music editor (SID tracker): order of the patterns on the left, patterns of
//! the three voices in the middle, instruments or sound effects on the right, under one
//! row of picture buttons (decision 0047).
//!
//! Notes are typed on the keyboard, laid out like a piano by the position of
//! the keys (the same on QWERTY and AZERTY), and sound while the key is held.
//! A block of rows and voices can be copied, transposed or cleared; a file
//! holds several songs and sound effects (decision 0047).

use std::ops::RangeInclusive;
use std::path::Path;

use c64_i18n::{tr, tr_noop};
use egui::{
    Align2, Color32, DragValue, Key, Pos2, Rect, RichText, Sense, Slider, Stroke, Ui, Vec2,
};

use crate::asset_ui::{AssetContext, EditorAction, SC_UNDO, Undo, export_tools, tool_spacing};
use crate::assets::music::{
    COMMANDS, Instrument, MAX_EFFECTS, MAX_INSTRUMENTS, MAX_PATTERNS, MAX_POSITIONS, MAX_ROWS,
    MAX_SONGS, MAX_SPEED, MAX_TOTAL_POSITIONS, MAX_TOTAL_WAVE_STEPS, MAX_TRANSPOSE, MAX_WAVE_STEPS,
    MIN_SPEED, Music, NOTE_MAX, NOTE_NONE, NOTE_OFF, Row, Song, SoundEffect, StepNote, VOICES,
    WaveStep, note_text,
};
use crate::assets::sid_file::SidTune;
use crate::icons::{self, Symbol, tool_button, tool_popup};
use crate::music_playback::{Playback, Status};

/// Columns of a voice, as the position of their character in a row: note,
/// instrument (2 digits), command, parameter (2 digits).
const COLUMNS: [usize; 6] = [0, 4, 5, 7, 8, 9];
/// Characters of a voice, and from one voice to the next.
const VOICE_CHARS: usize = 10;
const VOICE_PITCH: usize = 13;
/// Characters of the row number, with the space after it.
const NUMBER_CHARS: usize = 4;
const ROW_HEIGHT: f32 = 17.0;
/// Highest octave typed with the lower row of the keyboard.
const MAX_OCTAVE: u8 = 7;

/// Attack times of the SID, in milliseconds; decay and release take three
/// times longer.
const ATTACK_MS: [u32; 16] = [
    2, 8, 16, 24, 38, 56, 68, 80, 100, 250, 500, 800, 1000, 3000, 5000, 8000,
];

const COMMAND_HELP: [&str; COMMANDS.len()] = [
    tr_noop!("1xx: slide up"),
    tr_noop!("2xx: slide down"),
    tr_noop!("3xx: glide to the note"),
    tr_noop!("5xx: attack and decay"),
    tr_noop!("6xx: sustain and release"),
    tr_noop!("Cxx: filter cutoff"),
    tr_noop!("D0x: volume"),
    tr_noop!("Fxx: speed, in frames per row (03 to 3F)"),
];

/// Semitones from the C of the current octave, by key position.
fn piano(key: Key) -> Option<u8> {
    const LOWER: [Key; 13] = [
        Key::Z,
        Key::S,
        Key::X,
        Key::D,
        Key::C,
        Key::V,
        Key::G,
        Key::B,
        Key::H,
        Key::N,
        Key::J,
        Key::M,
        Key::Comma,
    ];
    const UPPER: [Key; 17] = [
        Key::Q,
        Key::Num2,
        Key::W,
        Key::Num3,
        Key::E,
        Key::R,
        Key::Num5,
        Key::T,
        Key::Num6,
        Key::Y,
        Key::Num7,
        Key::U,
        Key::I,
        Key::Num9,
        Key::O,
        Key::Num0,
        Key::P,
    ];
    let at = |keys: &[Key]| keys.iter().position(|k| *k == key).map(|i| i as u8);
    at(&LOWER).or_else(|| at(&UPPER).map(|i| i + 12))
}

/// Hexadecimal digit: letters as printed on the keys, digits with or without
/// Shift (they need it on AZERTY).
pub(crate) fn hex_digit(key: Key, physical: Key) -> Option<u8> {
    let letters = [Key::A, Key::B, Key::C, Key::D, Key::E, Key::F];
    if let Some(i) = letters.iter().position(|k| *k == key) {
        return Some(10 + i as u8);
    }
    let digits = [
        Key::Num0,
        Key::Num1,
        Key::Num2,
        Key::Num3,
        Key::Num4,
        Key::Num5,
        Key::Num6,
        Key::Num7,
        Key::Num8,
        Key::Num9,
    ];
    let at = |key| digits.iter().position(|k| *k == key).map(|i| i as u8);
    at(key).or_else(|| at(physical))
}

/// Place of the cursor in the pattern grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Cursor {
    row: usize,
    voice: usize,
    /// Index in [`COLUMNS`].
    column: usize,
}

pub struct MusicEditor {
    pub music: Music,
    undo: Undo<Music>,
    pub version: u64,
    /// A change is in progress (drag, name being typed): one undo step, saved
    /// at its end.
    editing: bool,
    /// Song shown, and its position shown.
    song: usize,
    position: usize,
    cursor: Cursor,
    /// Other corner of the block, the cursor being the first: row and voice.
    anchor: Option<(usize, usize)>,
    /// Keys held, one per voice: physical key, logical key, and when it was
    /// pressed.
    held: [Option<(Key, Key, u64)>; VOICES],
    presses: u64,
    /// From 0.
    instrument: usize,
    effect: usize,
    /// For the status bar, after a refused change.
    message: Option<EditorAction>,
    /// The side panel shows the sound effects, not the instruments.
    show_effects: bool,
    octave: u8,
    /// Rows the cursor goes down after a note.
    skip: usize,
    only_position: bool,
    follow: bool,
    muted: [bool; VOICES],
    model: c64_core::sid::SidModel,
    /// Machine of the project, where the music is played.
    standard: c64_core::VideoStandard,
    playback: Option<Playback>,
    /// Scroll and height of the grid in the last frame.
    scroll: (f32, f32),
    /// Row to keep in view, when it changes.
    shown_row: usize,
    /// Size of the export, or why it fails; for a version of the music.
    size: Option<(u64, Result<usize, String>)>,
}

impl MusicEditor {
    pub fn new(music: Music) -> Self {
        Self {
            music,
            undo: Undo::new(),
            version: 0,
            editing: false,
            song: 0,
            position: 0,
            cursor: Cursor::default(),
            anchor: None,
            held: [None; VOICES],
            presses: 0,
            instrument: 0,
            effect: 0,
            message: None,
            show_effects: false,
            octave: 3,
            skip: 1,
            only_position: false,
            follow: true,
            muted: [false; VOICES],
            model: Default::default(),
            standard: Default::default(),
            playback: None,
            scroll: (0.0, 0.0),
            shown_row: 0,
            size: None,
        }
    }

    pub fn stop(&mut self) {
        // Nothing to do, and no message to the thread, most of the time.
        if let Some(p) = &self.playback
            && p.status().playing
        {
            p.stop();
        }
    }

    fn status(&self) -> Status {
        self.playback
            .as_ref()
            .map(Playback::status)
            .unwrap_or_default()
    }

    /// Playback thread, started the first time it is needed.
    fn player(&mut self, ui: &Ui, context: &AssetContext) -> Option<&Playback> {
        if self.playback.is_none() {
            let ctx = ui.ctx().clone();
            let playback = Playback::start(context.sound?.clone(), move || ctx.request_repaint());
            playback.set_muted(self.muted);
            playback.set_model(context.sid_model);
            self.model = context.sid_model;
            playback.set_standard(context.video);
            self.standard = context.video;
            self.playback = Some(playback);
        }
        self.playback.as_ref()
    }

    fn play(&mut self, ui: &Ui, context: &AssetContext, position: usize) {
        let (music, only, song) = (self.music.clone(), self.only_position, self.song);
        if let Some(p) = self.player(ui, context) {
            p.play(&music, song, position, only);
        }
    }

    /// Plays a note alone, unless the music is playing.
    fn try_note(&mut self, ui: &Ui, context: &AssetContext, note: u8) {
        let instrument = self.instrument as u8 + 1;
        if self.status().playing {
            return;
        }
        let music = self.music.clone();
        if let Some(p) = self.player(ui, context) {
            p.try_note(&music, instrument, note);
        }
    }

    /// A key of the piano pressed: its note sounds on a voice until it is
    /// released, unless the music is playing.
    fn hold_note(&mut self, ui: &Ui, context: &AssetContext, note: u8, keys: (Key, Key)) {
        if self.status().playing {
            return;
        }
        // A free voice, or the one held the longest.
        let voice = (0..VOICES)
            .find(|v| self.held[*v].is_none())
            .or_else(|| (0..VOICES).min_by_key(|v| self.held[*v].map_or(0, |h| h.2)))
            .unwrap_or(0);
        self.presses += 1;
        self.held[voice] = Some((keys.0, keys.1, self.presses));
        let (music, instrument) = (self.music.clone(), self.instrument as u8 + 1);
        if let Some(p) = self.player(ui, context) {
            p.note_on(&music, voice, instrument, note);
        }
    }

    /// Releases the notes of a key, or of the keys no longer down.
    fn release_keys(
        &mut self,
        released: Option<(Key, Key)>,
        down: &std::collections::HashSet<Key>,
    ) {
        for voice in 0..VOICES {
            let Some((physical, logical, _)) = self.held[voice] else {
                continue;
            };
            let up = match released {
                Some((p, l)) => p == physical || l == logical,
                None => !down.contains(&logical) && !down.contains(&physical),
            };
            if up {
                self.held[voice] = None;
                if let Some(p) = &self.playback {
                    p.note_off(voice);
                }
            }
        }
    }

    fn song(&self) -> &Song {
        &self.music.songs[self.song]
    }

    fn song_mut(&mut self) -> &mut Song {
        &mut self.music.songs[self.song]
    }

    /// Patterns of the voices at the position shown.
    fn order(&self) -> [u8; VOICES] {
        self.song().order[self.position]
    }

    pub fn ui(
        &mut self,
        ui: &mut Ui,
        context: &AssetContext,
        path: &Path,
        export_name: &str,
        undo: bool,
    ) -> EditorAction {
        let mut action = EditorAction::None;
        if let Some(p) = &self.playback
            && self.model != context.sid_model
        {
            self.model = context.sid_model;
            p.set_model(self.model);
        }
        if let Some(p) = &self.playback
            && self.standard != context.video
        {
            self.standard = context.video;
            p.set_standard(self.standard);
        }
        let status = self.status();
        // A position repeated alone stays where it is.
        if self.follow
            && status.playing
            && let Some((position, _)) = status.current
        {
            self.position = position;
        }
        // The widgets change the music directly; what changed is seen at the
        // end.
        let before = self.music.clone();
        let mut undone = undo && self.undo_last();
        self.clamp();

        let mut exported = EditorAction::None;
        ui.horizontal_wrapped(|ui| {
            tool_spacing(ui);
            self.play_buttons(ui, context, &status);
            ui.separator();
            self.song_choice(ui, &status);
            ui.separator();
            ui.add(
                DragValue::new(&mut self.octave)
                    .range(0..=MAX_OCTAVE)
                    .prefix(field_name(tr!("Octave"))),
            )
            .on_hover_text(tr!("Octave of the keyboard (Ctrl+↑ and Ctrl+↓)"));
            ui.add(
                DragValue::new(&mut self.skip)
                    .range(0..=16)
                    .prefix(field_name(tr!("Step"))),
            )
            .on_hover_text(tr!("Number of rows the cursor moves down after each note"));
            ui.separator();
            let hint = crate::menu::shortcut_text(ui.ctx(), &SC_UNDO);
            let some = !self.undo.is_empty();
            if tool_button(ui, Symbol::Undo, some, false, tr!("Undo"), &hint).clicked() {
                undone |= self.undo_last();
                self.clamp();
            }
            ui.separator();
            tool_popup(
                ui,
                Symbol::Sliders,
                tr!("Settings of the music"),
                tr!("Rows, PAL or NTSC, title and author, size"),
                |ui| self.settings(ui),
            );
            exported = export_tools(ui, &mut self.music.auto_export, export_name);
            let hint = tr!(
                "PSID file for SID players, with all the songs. It can be reopened and edited \
                 in Kernal Studio."
            );
            let name = tr!("Export .sid…");
            if tool_button(ui, Symbol::ExportSid, true, false, name, hint).clicked() {
                self.message = Some(self.export_sid(context, path));
            }
        });
        self.warnings(ui, context, &status);
        ui.separator();
        let height = ui.available_height().max(260.0);
        ui.horizontal_top(|ui| {
            self.order_panel(ui, height, &status);
            ui.separator();
            self.grid(ui, height, &status);
            ui.separator();
            self.instrument_panel(ui, context, height);
        });
        if context.keyboard && ui.memory(|m| m.focused().is_none()) {
            self.keys(ui, context, &status);
        }
        let down = ui.input(|i| i.keys_down.clone());
        self.release_keys(None, &down);
        self.clamp();

        if self.music != before {
            self.version += 1;
            if undone {
                action = EditorAction::Save;
            } else {
                if !self.editing {
                    self.undo.push(&before);
                }
                self.editing = true;
            }
            if let Some(p) = &self.playback {
                p.update(&self.music);
            }
        }
        let busy = ui.input(|i| i.pointer.any_down()) || ui.memory(|m| m.focused().is_some());
        if self.editing && !busy {
            self.editing = false;
            action = EditorAction::Save;
        }
        // The option of the exports is saved as a change of the music.
        match exported {
            EditorAction::Export => action = exported,
            EditorAction::Message(..) => self.message = Some(exported),
            _ => {}
        }
        if let Some(message) = self.message.take()
            && matches!(action, EditorAction::None)
        {
            action = message;
        }
        action
    }

    /// Another music, as one step of the undo history.
    pub fn replace_as_step(&mut self, music: Music) {
        self.editing = false;
        self.undo.push(&self.music);
        self.music = music;
        self.clamp();
        self.version += 1;
        if let Some(p) = &self.playback {
            p.update(&self.music);
        }
    }

    fn undo_last(&mut self) -> bool {
        self.editing = false;
        match self.undo.pop() {
            Some(m) => {
                self.music = m;
                true
            }
            None => false,
        }
    }

    /// Keeps the selections inside the music.
    fn clamp(&mut self) {
        self.song = self.song.min(self.music.songs.len() - 1);
        let positions = self.song().order.len();
        self.position = self.position.min(positions - 1);
        let song = self.song_mut();
        song.loop_position = song.loop_position.min(positions - 1);
        self.instrument = self.instrument.min(self.music.instruments.len() - 1);
        self.effect = self.effect.min(self.music.effects.len().saturating_sub(1));
        let last = self.music.rows - 1;
        self.cursor.row = self.cursor.row.min(last);
        if let Some(anchor) = &mut self.anchor {
            anchor.0 = anchor.0.min(last);
        }
    }

    /// Songs of the file: choice, name, speed.
    fn song_choice(&mut self, ui: &mut Ui, status: &Status) {
        let before = self.song;
        egui::ComboBox::from_id_salt("music-song")
            .width(44.0)
            .selected_text(self.song.to_string())
            .show_ui(ui, |ui| {
                for (i, s) in self.music.songs.iter().enumerate() {
                    ui.selectable_value(&mut self.song, i, format!("{i} {}", s.name));
                }
            })
            .response
            .on_hover_ui(|ui| {
                ui.strong(tr!("Song"));
                ui.label(tr!("Number to load into A before calling init"));
            });
        ui.add(egui::TextEdit::singleline(&mut self.song_mut().name).desired_width(90.0))
            .on_hover_text(tr!("Name of the song"));
        let positions = self.music.total_positions();
        let room = self.music.songs.len() < MAX_SONGS;
        let free = room && positions < MAX_TOTAL_POSITIONS;
        let hint = tr!("Adds a song of one position, with three empty patterns");
        if tool_button(ui, Symbol::Plus, free, false, tr!("New"), hint).clicked() {
            let mut patterns = Vec::new();
            for _ in 0..VOICES {
                patterns.extend(self.music.free_pattern(&patterns));
            }
            if let Ok(order) = <[u8; VOICES]>::try_from(patterns) {
                for p in order {
                    self.music.ensure_pattern(p as usize);
                }
                let name = format!("song {}", self.music.songs.len());
                self.music.songs.push(Song {
                    order: vec![order],
                    speed: self.song().speed,
                    ..Song::new(&name)
                });
                (self.song, self.position) = (self.music.songs.len() - 1, 0);
            }
        }
        let mut copy = self.song().clone();
        let free = room && positions + copy.order.len() <= MAX_TOTAL_POSITIONS;
        let hint = tr!("The copy plays the same patterns");
        if tool_button(ui, Symbol::Duplicate, free, false, tr!("Duplicate"), hint).clicked() {
            copy.name.push_str(tr!("_copy"));
            self.music.songs.push(copy);
            self.song = self.music.songs.len() - 1;
        }
        let several = self.music.songs.len() > 1;
        let hint = tr!("The patterns are not deleted");
        if tool_button(ui, Symbol::Trash, several, false, tr!("Remove"), hint).clicked() {
            if status.playing {
                self.stop();
            }
            self.music.songs.remove(self.song);
            self.position = 0;
            self.clamp();
        }
        let standard = self.music.standard;
        ui.add(
            DragValue::new(&mut self.song_mut().speed)
                .range(MIN_SPEED..=MAX_SPEED)
                .prefix(field_name(tr!("Speed"))),
        )
        .on_hover_text(tr!(
            "Frames per row ({rate} frames per second)",
            rate = match standard {
                c64_core::VideoStandard::Pal => 50,
                c64_core::VideoStandard::Ntsc => 60,
            }
        ));
        // Another song: its first position, no block.
        if self.song != before {
            self.position = 0;
            self.anchor = None;
            if status.playing {
                self.stop();
            }
        }
    }

    /// What is set once for the whole music, in a box opened by the tool row.
    fn settings(&mut self, ui: &mut Ui) {
        egui::Grid::new("music-settings")
            .num_columns(2)
            .show(ui, |ui| {
                ui.label(tr!("Rows"));
                ui.add(DragValue::new(&mut self.music.rows).range(1..=MAX_ROWS))
                    .on_hover_text(tr!("Length of all the patterns"));
                ui.end_row();

                ui.label(tr!("Written for"));
                ui.horizontal(|ui| {
                    for standard in c64_core::VideoStandard::ALL {
                        ui.selectable_value(&mut self.music.standard, standard, standard.name())
                            .on_hover_text(tr!("Notes and tempo of this machine"));
                    }
                });
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut self.music.adapt, tr!("Adapt to the machine"))
                    .on_hover_text(tr!(
                        "Preserves the notes and the tempo on the other video standard (PAL \
                         or NTSC)"
                    ));
                ui.end_row();

                // What a `.sid` file says about the music.
                let info = &mut self.music.sid;
                for (label, text) in [
                    (tr!("Title"), &mut info.title),
                    (tr!("Author"), &mut info.author),
                    (tr!("Released"), &mut info.released),
                ] {
                    ui.label(label);
                    ui.add(
                        egui::TextEdit::singleline(text)
                            .desired_width(200.0)
                            .char_limit(31),
                    );
                    ui.end_row();
                }
            });
        if let Some((_, Ok(size))) = &self.size {
            ui.separator();
            ui.set_max_width(340.0);
            ui.label(
                RichText::new(tr!(
                    "{size} bytes, player included. Song: A = number, jsr …_init, then jsr \
                     …_play on every frame. Effect: A = number, jsr …_sfx. In the .bin: \
                     $1000, $1003 and $1006.",
                    size = size
                ))
                .small()
                .weak(),
            );
        }
    }

    fn export_sid(&self, context: &AssetContext, path: &Path) -> EditorAction {
        let (bytes, with_music) = match self.music.to_sid(context.sid_model) {
            Ok(r) => r,
            Err(e) => return EditorAction::Message(e, true),
        };
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned());
        let mut dialog = crate::centering::file_dialog()
            .set_title(tr!("Export as .sid"))
            .add_filter("SID", &["sid"])
            .set_file_name(format!("{}.sid", stem.unwrap_or_default()));
        if let Some(dir) = path.parent() {
            dialog = dialog.set_directory(dir);
        }
        let Some(target) = dialog.save_file() else {
            return EditorAction::None;
        };
        match crate::safe_write::write_atomic(&target, &bytes) {
            Ok(()) if with_music => {
                EditorAction::Message(tr!("Exported {path}", path = target.display()), false)
            }
            Ok(()) => EditorAction::Message(
                tr!(
                    "Exported {path}. This file is too large to be reopened and edited in \
                     Kernal Studio.",
                    path = target.display()
                ),
                false,
            ),
            Err(e) => EditorAction::Message(
                tr!("{path}: {error}", path = target.display(), error = e),
                true,
            ),
        }
    }

    /// Rows and voices of the block, or the cell of the cursor.
    fn block(&self) -> (RangeInclusive<usize>, RangeInclusive<usize>) {
        let (row, voice) = (self.cursor.row, self.cursor.voice);
        let (r, v) = self.anchor.unwrap_or((row, voice));
        (r.min(row)..=r.max(row), v.min(voice)..=v.max(voice))
    }

    /// Pattern and row of each cell of the block; a pattern played by two
    /// voices of the block counts once.
    fn block_cells(&self) -> Vec<(usize, usize)> {
        let (rows, voices) = self.block();
        let order = self.order();
        let mut patterns: Vec<usize> = voices.map(|v| order[v] as usize).collect();
        patterns.dedup();
        patterns.sort_unstable();
        patterns.dedup();
        patterns
            .into_iter()
            .flat_map(|p| rows.clone().map(move |r| (p, r)))
            .collect()
    }

    /// Moves the notes of the block; refused if one would leave the range of
    /// the notes.
    fn transpose(&mut self, semitones: i32) {
        let cells = self.block_cells();
        let notes = cells.iter().map(|&(p, r)| self.music.patterns[p][r].note);
        let out = notes
            .filter(|n| *n < NOTE_OFF)
            .any(|n| !(0..=NOTE_MAX as i32).contains(&(n as i32 + semitones)));
        if out {
            self.message = Some(EditorAction::Message(
                tr!(
                    "Transposition not possible: a note would be outside the range C-0 to \
                     A#7."
                )
                .into(),
                true,
            ));
            return;
        }
        for (p, r) in cells {
            let row = &mut self.music.patterns[p][r];
            if row.note < NOTE_OFF {
                row.note = (row.note as i32 + semitones) as u8;
            }
        }
    }

    /// The selected instrument for every note of the block.
    fn set_block_instrument(&mut self) {
        let instrument = self.instrument as u8 + 1;
        for (p, r) in self.block_cells() {
            let row = &mut self.music.patterns[p][r];
            if row.note < NOTE_OFF {
                row.instrument = instrument;
            }
        }
    }

    fn clear_block(&mut self) {
        for (p, r) in self.block_cells() {
            self.music.patterns[p][r] = Row::default();
        }
    }

    /// Text of the block (one line per row, voices separated by `|`), or of
    /// the whole pattern of the cursor's voice without a block.
    fn copy_text(&self) -> String {
        let order = self.order();
        let lines: Vec<String> = if self.anchor.is_some() {
            let (rows, voices) = self.block();
            rows.map(|r| {
                let cells: Vec<String> = voices
                    .clone()
                    .map(|v| self.music.patterns[order[v] as usize][r].text())
                    .collect();
                cells.join(" | ")
            })
            .collect()
        } else {
            let pattern = &self.music.patterns[order[self.cursor.voice] as usize];
            pattern[..self.music.rows].iter().map(Row::text).collect()
        };
        lines.join("\n")
    }

    /// Pastes rows from the cursor: its row and voice, then the voices on
    /// its right.
    fn paste(&mut self, text: &str) -> Result<(), String> {
        let lines = text
            .lines()
            .map(|l| l.split('|').map(|c| Row::parse(c.trim())).collect())
            .collect::<Result<Vec<Vec<Row>>, String>>()?;
        let order = self.order();
        for (i, cells) in lines.iter().enumerate() {
            let row = self.cursor.row + i;
            if row >= MAX_ROWS {
                break;
            }
            for (j, cell) in cells.iter().enumerate() {
                if let Some(p) = order.get(self.cursor.voice + j) {
                    self.music.patterns[*p as usize][row] = *cell;
                }
            }
        }
        Ok(())
    }

    /// Returns true if a change was undone.
    fn play_buttons(&mut self, ui: &mut Ui, context: &AssetContext, status: &Status) {
        let can_play = context.sound.is_some();
        let no_sound = tr!(
            "No sound: {error}",
            error = context.sound_error.unwrap_or_default()
        );
        let hint = |text: &'static str| if can_play { text } else { &no_sound };
        let from_start = hint(tr!("From the first position"));
        if tool_button(ui, Symbol::Play, can_play, false, tr!("Play"), from_start).clicked() {
            let start = if self.only_position { self.position } else { 0 };
            self.play(ui, context, start);
        }
        let from_here = hint(tr!("From the selected position (Space)"));
        let name = tr!("From here");
        if tool_button(ui, Symbol::PlayFrom, can_play, false, name, from_here).clicked() {
            self.play(ui, context, self.position);
        }
        let (name, key) = (tr!("Stop"), tr!("Space"));
        if tool_button(ui, Symbol::Stop, status.playing, false, name, key).clicked() {
            self.stop();
        }
        let only = self.only_position;
        let name = tr!("Repeat the position");
        let text = tr!("Plays the selected position in a loop");
        if tool_button(ui, Symbol::Repeat, true, only, name, text).clicked() {
            self.only_position = !only;
            if status.playing {
                self.play(ui, context, self.position);
            }
        }
        let text = tr!("Follows the playback position");
        if tool_button(ui, Symbol::Follow, true, self.follow, tr!("Follow"), text).clicked() {
            self.follow = !self.follow;
        }
    }

    /// Lines shown only when something is wrong: a music that cannot be
    /// exported or played, or made for another machine than the project's
    /// (decision 0047).
    fn warnings(&mut self, ui: &mut Ui, context: &AssetContext, status: &Status) {
        // Not while dragging: the music is assembled to know its size.
        if self.size.as_ref().is_none_or(|s| s.0 != self.version) && !self.editing {
            let size = self.music.to_bin().map(|b| b.len());
            self.size = Some((self.version, size));
        }
        let error = match &self.size {
            Some((_, Err(e))) => Some(e),
            _ => status.error.as_ref(),
        };
        if let Some(e) = error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        if !self.music.adapt && self.music.standard != context.video {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                tr!(
                    "The project is {project}: the pitch and speed of this music will be \
                     incorrect.",
                    project = context.video.name()
                ),
            );
        }
    }

    fn order_panel(&mut self, ui: &mut Ui, height: f32, status: &Status) {
        ui.vertical(|ui| {
            ui.set_width(168.0);
            ui.horizontal(|ui| {
                tool_spacing(ui);
                ui.label(RichText::new(tr!("Order")).strong());
                let full = self.song().order.len() >= MAX_POSITIONS
                    || self.music.total_positions() >= MAX_TOTAL_POSITIONS;
                let at = self.position + 1;
                let hint = tr!("Adds a position with three empty patterns");
                if tool_button(ui, Symbol::Plus, !full, false, tr!("New"), hint).clicked() {
                    let mut patterns = Vec::new();
                    for _ in 0..VOICES {
                        patterns.extend(self.music.free_pattern(&patterns));
                    }
                    if let Ok(patterns) = <[u8; VOICES]>::try_from(patterns) {
                        self.insert_position(at, patterns);
                    }
                }
                let hint = tr!("Adds a position that plays the same patterns");
                if tool_button(ui, Symbol::Duplicate, !full, false, tr!("Repeat"), hint).clicked() {
                    let same = self.order();
                    self.insert_position(at, same);
                }
                let several = self.song().order.len() > 1;
                let hint = tr!("The patterns are not deleted");
                if tool_button(ui, Symbol::Trash, several, false, tr!("Remove"), hint).clicked() {
                    let position = self.position;
                    let song = self.song_mut();
                    song.order.remove(position);
                    if song.loop_position > position {
                        song.loop_position -= 1;
                    }
                    self.clamp();
                }
            });
            egui::ScrollArea::vertical()
                .id_salt("music-order")
                .max_height((height - 40.0).max(80.0))
                .auto_shrink(false)
                .show(ui, |ui| {
                    let mut needed = 0;
                    let song = &mut self.music.songs[self.song];
                    for (i, patterns) in song.order.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let playing = status.current.is_some_and(|c| c.0 == i);
                            let mut text = RichText::new(format!("{i:02X}")).monospace();
                            if playing {
                                text = text.color(ui.visuals().warn_fg_color);
                            }
                            if ui.selectable_label(self.position == i, text).clicked() {
                                self.position = i;
                            }
                            for p in patterns.iter_mut() {
                                let r = ui.add(
                                    DragValue::new(p)
                                        .range(0..=MAX_PATTERNS as u8 - 1)
                                        .speed(0.1)
                                        .hexadecimal(2, false, true),
                                );
                                if r.changed() {
                                    self.position = i;
                                }
                                needed = needed.max(*p as usize);
                            }
                            if ui
                                .selectable_label(
                                    song.loop_position == i,
                                    crate::icons::symbol(ui, crate::icons::Symbol::Refresh),
                                )
                                .on_hover_text(tr!(
                                    "Loop: playback resumes here after the last position"
                                ))
                                .clicked()
                            {
                                song.loop_position = i;
                            }
                        });
                    }
                    self.music.ensure_pattern(needed);
                });
        });
    }

    fn insert_position(&mut self, at: usize, patterns: [u8; VOICES]) {
        for p in patterns {
            self.music.ensure_pattern(p as usize);
        }
        let song = self.song_mut();
        song.order.insert(at, patterns);
        if song.loop_position >= at {
            song.loop_position += 1;
        }
        self.position = at;
    }

    fn pattern(&mut self) -> &mut [Row; MAX_ROWS] {
        let p = self.order()[self.cursor.voice];
        &mut self.music.patterns[p as usize]
    }

    fn grid(&mut self, ui: &mut Ui, height: f32, status: &Status) {
        let font = egui::FontId::monospace(13.0);
        let char_width = ui
            .painter()
            .layout_no_wrap("0".repeat(20), font.clone(), Color32::WHITE)
            .size()
            .x
            / 20.0;
        let width = (NUMBER_CHARS + VOICES * VOICE_PITCH) as f32 * char_width;
        let voice_x = |v: usize| (NUMBER_CHARS + v * VOICE_PITCH) as f32 * char_width;
        let playing_row = status
            .current
            .filter(|c| status.playing && c.0 == self.position)
            .map(|c| c.1);
        let visuals = ui.visuals().clone();
        let order = self.order();
        let block = self.anchor.map(|_| self.block());

        ui.vertical(|ui| {
            ui.set_width(width);
            self.block_bar(ui);
            // Voices: number, pattern, mute and level.
            let (header, _) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::hover());
            for v in 0..VOICES {
                let min = header.min + Vec2::new(voice_x(v), 0.0);
                let size = Vec2::new(VOICE_CHARS as f32 * char_width, 20.0);
                let rect = Rect::from_min_size(min, size);
                let mut on = !self.muted[v];
                let text = tr!(
                    "Voice {number}: {pattern}",
                    number = v + 1,
                    pattern = format!("{:02X}", order[v])
                );
                // In a child: `put` would move what follows under the header.
                let r = ui
                    .new_child(egui::UiBuilder::new().max_rect(rect))
                    .add_sized(size, egui::Button::selectable(on, text).small())
                    .on_hover_text(tr!("Click: mute or unmute this voice"));
                if r.clicked() {
                    on = !on;
                    self.muted[v] = !on;
                    if let Some(p) = &self.playback {
                        p.set_muted(self.muted);
                    }
                }
                let bar = Rect::from_min_size(min + Vec2::new(0.0, 24.0), Vec2::new(size.x, 4.0));
                ui.painter().rect_filled(bar, 1.0, visuals.faint_bg_color);
                let level = status.levels[v] as f32 / 255.0;
                let filled = Rect::from_min_size(bar.min, Vec2::new(bar.width() * level, 4.0));
                ui.painter()
                    .rect_filled(filled, 1.0, visuals.selection.bg_fill);
            }

            let mut area = egui::ScrollArea::vertical()
                .id_salt("music-grid")
                .max_height((height - 80.0).max(120.0))
                .auto_shrink([true, false]);
            // Scrolled by hand: `scroll_to_rect` would also move the tab.
            let row = match playing_row {
                Some(r) if self.follow => r,
                _ => self.cursor.row,
            };
            if row != self.shown_row && self.scroll.1 > 0.0 {
                self.shown_row = row;
                let y = row as f32 * ROW_HEIGHT;
                let (top, view) = self.scroll;
                let margin = (2.0 * ROW_HEIGHT).min(view / 3.0);
                if y < top + margin || y + ROW_HEIGHT > top + view - margin {
                    let max = self.music.rows as f32 * ROW_HEIGHT - view;
                    let target = y - view / 2.0;
                    area = area.vertical_scroll_offset(target.min(max).max(0.0));
                }
            }
            let out = area.show(ui, |ui| {
                let size = Vec2::new(width, self.music.rows as f32 * ROW_HEIGHT);
                let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
                let painter = ui.painter_at(rect);
                let clip = ui.clip_rect();
                for row in 0..self.music.rows {
                    let top = rect.min.y + row as f32 * ROW_HEIGHT;
                    let line = Rect::from_min_size(
                        Pos2::new(rect.min.x, top),
                        Vec2::new(width, ROW_HEIGHT),
                    );
                    if !line.intersects(clip) {
                        continue;
                    }
                    if playing_row == Some(row) {
                        let color = visuals.warn_fg_color.gamma_multiply(0.3);
                        painter.rect_filled(line, 0.0, color);
                    } else if row == self.cursor.row {
                        painter.rect_filled(line, 0.0, visuals.widgets.hovered.weak_bg_fill);
                    } else if row % 4 == 0 {
                        painter.rect_filled(line, 0.0, visuals.faint_bg_color);
                    }
                    let text = |x: f32, text: &str, color: Color32| {
                        let pos = Pos2::new(rect.min.x + x, line.center().y);
                        painter.text(pos, Align2::LEFT_CENTER, text, font.clone(), color);
                    };
                    let weak = visuals.weak_text_color();
                    let number = if row % 4 == 0 {
                        visuals.text_color()
                    } else {
                        weak
                    };
                    text(0.0, &format!("{row:02X}"), number);
                    if let Some((rows, voices)) = &block
                        && rows.contains(&row)
                    {
                        let left = rect.min.x + voice_x(*voices.start()) - 0.5 * char_width;
                        let right = rect.min.x
                            + voice_x(*voices.end())
                            + (VOICE_CHARS as f32 + 0.5) * char_width;
                        let cells = Rect::from_x_y_ranges(left..=right, line.y_range());
                        painter.rect_filled(
                            cells,
                            0.0,
                            visuals.selection.bg_fill.gamma_multiply(0.35),
                        );
                    }
                    for v in 0..VOICES {
                        if self.cursor.row == row && self.cursor.voice == v {
                            let column = self.cursor.column;
                            let chars = if column == 0 { 3 } else { 1 };
                            let x = voice_x(v) + COLUMNS[column] as f32 * char_width;
                            let cell = Rect::from_min_size(
                                Pos2::new(rect.min.x + x, top),
                                Vec2::new(chars as f32 * char_width, ROW_HEIGHT),
                            );
                            painter.rect_filled(cell, 2.0, visuals.selection.bg_fill);
                            painter.rect_stroke(
                                cell,
                                2.0,
                                Stroke::new(1.0, visuals.strong_text_color()),
                                egui::StrokeKind::Inside,
                            );
                        }
                        let r = self.music.patterns[order[v] as usize][row];
                        let full = r.text();
                        let unknown = r.instrument as usize > self.music.instruments.len();
                        for (start, len, empty, normal) in [
                            (0, 3, r.note == NOTE_NONE, visuals.strong_text_color()),
                            (
                                4,
                                2,
                                r.instrument == 0,
                                if unknown {
                                    visuals.error_fg_color
                                } else {
                                    visuals.hyperlink_color
                                },
                            ),
                            (7, 3, r.command == 0, visuals.warn_fg_color),
                        ] {
                            let color = if empty { weak } else { normal };
                            let x = voice_x(v) + start as f32 * char_width;
                            text(x, &full[start..start + len], color);
                        }
                    }
                }
                for v in 1..VOICES {
                    let x = rect.min.x + voice_x(v) - 1.5 * char_width;
                    painter.vline(x, rect.y_range(), Stroke::new(1.0, weak_line(&visuals)));
                }
                let rows = self.music.rows;
                let cell = |pos: Pos2| {
                    let at = pos - rect.min;
                    let chars = (at.x / char_width - NUMBER_CHARS as f32).max(0.0) as usize;
                    let voice = (chars / VOICE_PITCH).min(VOICES - 1);
                    let inside = chars - voice * VOICE_PITCH;
                    Cursor {
                        row: ((at.y.max(0.0) / ROW_HEIGHT) as usize).min(rows - 1),
                        voice,
                        column: COLUMNS.iter().rposition(|c| *c <= inside).unwrap_or(0),
                    }
                };
                // A click places the cursor (Shift+click: a block from the
                // cursor), a drag selects a block.
                if let Some(pos) = response.interact_pointer_pos() {
                    let at = cell(pos);
                    if response.drag_started() {
                        ui.memory_mut(|m| m.stop_text_input());
                        // From where the button went down, not where the
                        // drag is seen.
                        let from = ui.input(|i| i.pointer.press_origin()).map_or(at, cell);
                        self.cursor = at;
                        self.anchor = Some((from.row, from.voice));
                    } else if response.dragged() {
                        (self.cursor.row, self.cursor.voice) = (at.row, at.voice);
                    } else if response.clicked() {
                        ui.memory_mut(|m| m.stop_text_input());
                        if ui.input(|i| i.modifiers.shift) {
                            self.anchor
                                .get_or_insert((self.cursor.row, self.cursor.voice));
                        } else {
                            self.anchor = None;
                        }
                        self.cursor = at;
                    }
                }
                if response.drag_stopped()
                    && self.anchor == Some((self.cursor.row, self.cursor.voice))
                {
                    self.anchor = None;
                }
            });
            self.scroll = (out.state.clamped_offset().y, out.inner_rect.height());
        });
    }

    /// What can be done with the block, or the cell of the cursor without one:
    /// transposition, instrument; then the help of the grid.
    fn block_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            tool_spacing(ui);
            for (label, semitones, hint) in [
                ("-12", -12, tr!("An octave down (Ctrl+Shift+Page Down)")),
                ("-1", -1, tr!("A semitone down (Ctrl+Shift+↓)")),
                ("+1", 1, tr!("A semitone up (Ctrl+Shift+↑)")),
                ("+12", 12, tr!("An octave up (Ctrl+Shift+Page Up)")),
            ] {
                if ui.small_button(label).on_hover_text(hint).clicked() {
                    self.transpose(semitones);
                }
            }
            // The selected instrument for the notes.
            let number = format!("{:02X}", self.instrument + 1);
            let fill = icons::symbol(ui, Symbol::Bucket);
            if ui
                .add(egui::Button::new((fill, number.clone())).small())
                .on_hover_ui(|ui| {
                    ui.strong(tr!("Instrument {number}", number = number));
                    ui.label(tr!(
                        "Applies the selected instrument to the notes of the block"
                    ));
                })
                .clicked()
            {
                self.set_block_instrument();
            }
            let help = tr!(
                "Notes: rows Z and Q. 1: note off. Del: clear. Backspace, Insert: shift the \
                 rows. Shift+arrows: select a block. Ctrl+C / Ctrl+X / Ctrl+V: copy, cut, \
                 paste the block or the pattern."
            );
            let commands: Vec<&str> = COMMAND_HELP
                .iter()
                .map(|h| c64_i18n::translate(h))
                .collect();
            let help = format!("{help}\n\n{}", commands.join("\n"));
            tool_button(
                ui,
                Symbol::Help,
                true,
                false,
                tr!("Keys and commands"),
                &help,
            );
            if self.anchor.is_some() {
                let (rows, voices) = self.block();
                let text = tr!(
                    "Block: {rows} rows, {voices} voices",
                    rows = rows.end() - rows.start() + 1,
                    voices = voices.end() - voices.start() + 1
                );
                ui.label(RichText::new(text).small().weak());
            }
        });
    }

    /// Keyboard in the grid.
    fn keys(&mut self, ui: &Ui, context: &AssetContext, status: &Status) {
        let events = ui.input(|i| i.events.clone());
        for event in events {
            match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if (modifiers.command || modifiers.ctrl) && !modifiers.alt => {
                    match (modifiers.shift, key) {
                        (true, Key::ArrowUp) => self.transpose(1),
                        (true, Key::ArrowDown) => self.transpose(-1),
                        (true, Key::PageUp) => self.transpose(12),
                        (true, Key::PageDown) => self.transpose(-12),
                        (false, Key::ArrowUp) => self.octave = (self.octave + 1).min(MAX_OCTAVE),
                        (false, Key::ArrowDown) => self.octave = self.octave.saturating_sub(1),
                        _ => {}
                    }
                }
                egui::Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    repeat,
                    modifiers,
                } if !modifiers.command && !modifiers.ctrl && !modifiers.alt => {
                    let physical = physical_key.unwrap_or(key);
                    if key == Key::Space {
                        if repeat {
                        } else if status.playing {
                            self.stop();
                        } else {
                            self.play(ui, context, self.position);
                        }
                    } else if key == Key::Escape {
                        self.anchor = None;
                    } else if key == Key::Delete && self.anchor.is_some() {
                        self.clear_block();
                    } else if !self.move_cursor(key, modifiers.shift)
                        && let Some(note) = self.type_key(key, physical, repeat)
                    {
                        self.hold_note(ui, context, note, (physical, key));
                    }
                }
                egui::Event::Key {
                    key,
                    physical_key,
                    pressed: false,
                    ..
                } => {
                    let down = Default::default();
                    self.release_keys(Some((physical_key.unwrap_or(key), key)), &down);
                }
                egui::Event::Copy | egui::Event::Cut => {
                    ui.ctx().copy_text(self.copy_text());
                    if event == egui::Event::Cut {
                        if self.anchor.is_some() {
                            self.clear_block();
                        } else {
                            self.pattern().fill(Row::default());
                        }
                    }
                }
                egui::Event::Paste(text) => {
                    if let Err(e) = self.paste(&text) {
                        self.message = Some(EditorAction::Message(e, true));
                    }
                }
                _ => {}
            }
        }
    }

    /// Returns false if the key does not move the cursor.
    /// With Shift, the move makes a block (left and right: by voice).
    fn move_cursor(&mut self, key: Key, shift: bool) -> bool {
        let rows = self.music.rows;
        let moves = matches!(
            key,
            Key::ArrowUp
                | Key::ArrowDown
                | Key::ArrowLeft
                | Key::ArrowRight
                | Key::PageUp
                | Key::PageDown
                | Key::Home
                | Key::End
        );
        if !moves {
            return false;
        }
        if shift {
            self.anchor
                .get_or_insert((self.cursor.row, self.cursor.voice));
        } else {
            self.anchor = None;
        }
        let c = &mut self.cursor;
        match key {
            Key::ArrowLeft if shift => c.voice = c.voice.saturating_sub(1),
            Key::ArrowRight if shift => c.voice = (c.voice + 1).min(VOICES - 1),
            // A block does not wrap around.
            Key::ArrowUp if shift => c.row = c.row.saturating_sub(1),
            Key::ArrowDown if shift => c.row = (c.row + 1).min(rows - 1),
            Key::ArrowUp => c.row = (c.row + rows - 1) % rows,
            Key::ArrowDown => c.row = (c.row + 1) % rows,
            Key::PageUp => c.row = c.row.saturating_sub(16),
            Key::PageDown => c.row = (c.row + 16).min(rows - 1),
            Key::Home => c.row = 0,
            Key::End => c.row = rows - 1,
            Key::ArrowLeft | Key::ArrowRight => {
                let total = VOICES * COLUMNS.len();
                let at = c.voice * COLUMNS.len() + c.column;
                let step = if key == Key::ArrowRight { 1 } else { total - 1 };
                let at = (at + step) % total;
                (c.voice, c.column) = (at / COLUMNS.len(), at % COLUMNS.len());
            }
            _ => return false,
        }
        true
    }

    /// Writes in the pattern; returns the note to play, if one was typed.
    fn type_key(&mut self, key: Key, physical: Key, repeat: bool) -> Option<u8> {
        let Cursor { row, column, .. } = self.cursor;
        let rows = self.music.rows;
        let (instrument, octave) = (self.instrument as u8 + 1, self.octave);
        let cell = &mut self.pattern()[row];
        match key {
            Key::Delete => {
                match column {
                    0 => (cell.note, cell.instrument) = (NOTE_NONE, 0),
                    1 | 2 => cell.instrument = 0,
                    _ => (cell.command, cell.parameter) = (0, 0),
                }
                self.advance();
                return None;
            }
            Key::Backspace => {
                if row > 0 {
                    let pattern = self.pattern();
                    pattern.copy_within(row..rows, row - 1);
                    pattern[rows - 1] = Row::default();
                    self.cursor.row -= 1;
                }
                return None;
            }
            Key::Insert => {
                let pattern = self.pattern();
                pattern.copy_within(row..rows - 1, row + 1);
                pattern[row] = Row::default();
                return None;
            }
            _ => {}
        }
        if repeat {
            return None;
        }
        if column == 0 {
            if physical == Key::Num1 {
                cell.note = NOTE_OFF;
                cell.instrument = 0;
                self.advance();
                return None;
            }
            let note = octave * 12 + piano(physical)?;
            if note > NOTE_MAX {
                return None;
            }
            cell.note = note;
            cell.instrument = instrument;
            self.advance();
            return Some(note);
        }
        let digit = hex_digit(key, physical)?;
        let replace = |value: u8, high: bool| {
            if high {
                digit << 4 | value & 15
            } else {
                value & 0xf0 | digit
            }
        };
        match column {
            1 | 2 => {
                let value = replace(cell.instrument, column == 1);
                if value as usize > MAX_INSTRUMENTS {
                    return None;
                }
                cell.instrument = value;
            }
            3 if digit == 0 => (cell.command, cell.parameter) = (0, 0),
            3 if COMMANDS.contains(&digit) => cell.command = digit,
            3 => return None,
            // A parameter needs its command.
            _ if cell.command == 0 => return None,
            _ => cell.parameter = replace(cell.parameter, column == 4),
        }
        // Digits are typed one after the other, then down to the next row.
        match column {
            1 | 4 => self.cursor.column += 1,
            3 if digit != 0 => self.cursor.column += 1,
            2 => {
                self.cursor.column = 1;
                self.advance();
            }
            _ => {
                self.cursor.column = 3;
                self.advance();
            }
        }
        None
    }

    fn advance(&mut self) {
        self.cursor.row = (self.cursor.row + self.skip) % self.music.rows;
    }

    fn instrument_panel(&mut self, ui: &mut Ui, context: &AssetContext, height: f32) {
        ui.vertical(|ui| {
            ui.set_width(350.0);
            ui.horizontal(|ui| {
                tool_spacing(ui);
                for (effects, name) in [(false, tr!("Instruments")), (true, tr!("Sound effects"))] {
                    let r = ui.selectable_value(&mut self.show_effects, effects, name);
                    if effects {
                        r.on_hover_text(tr!(
                            "A = number, then jsr …_sfx. The effect replaces the music of \
                             voice 3 until its next note."
                        ));
                    }
                }
                ui.separator();
                if self.show_effects {
                    self.effect_buttons(ui, context);
                } else {
                    self.instrument_buttons(ui, context);
                }
            });
            egui::ScrollArea::vertical()
                .id_salt("music-instruments")
                .max_height((height - 40.0).max(200.0))
                .auto_shrink(false)
                .show(ui, |ui| {
                    if self.show_effects {
                        self.effect_settings(ui);
                        return;
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (i, instrument) in self.music.instruments.iter().enumerate() {
                            let text = format!("{:02X} {}", i + 1, instrument.name);
                            ui.selectable_value(&mut self.instrument, i, text);
                        }
                    });
                    ui.separator();
                    let others = self.music.wave_steps()
                        - self.music.instruments[self.instrument].wave.len();
                    let room = MAX_TOTAL_WAVE_STEPS - others;
                    instrument_settings(ui, &mut self.music.instruments[self.instrument], room);
                });
        });
    }

    /// Sound effects: one note of an instrument on voice 3, started by the
    /// program with `…_sfx`.
    fn effect_buttons(&mut self, ui: &mut Ui, context: &AssetContext) {
        let count = self.music.effects.len();
        let free = count < MAX_EFFECTS;
        if tool_button(ui, Symbol::Plus, free, false, tr!("New"), "").clicked() {
            let mut effect = SoundEffect::new(&format!("effect {count}"));
            effect.instrument = self.instrument as u8 + 1;
            self.music.effects.push(effect);
            self.effect = count;
        }
        let some = count > 0;
        let hint = tr!("The following effects are renumbered");
        if tool_button(ui, Symbol::Trash, some, false, tr!("Remove"), hint).clicked() {
            self.music.effects.remove(self.effect);
            self.clamp();
        }
        let can_try = some && context.sound.is_some();
        let hint = tr!("Plays the effect");
        if tool_button(ui, Symbol::Play, can_try, false, tr!("Try"), hint).clicked()
            && !self.status().playing
        {
            let (music, effect) = (self.music.clone(), self.effect);
            if let Some(p) = self.player(ui, context) {
                p.effect(&music, effect);
            }
        }
    }

    fn effect_settings(&mut self, ui: &mut Ui) {
        if self.music.effects.is_empty() {
            ui.weak(tr!("No sound effect"));
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (i, effect) in self.music.effects.iter().enumerate() {
                let text = format!("{i} {}", effect.name);
                ui.selectable_value(&mut self.effect, i, text);
            }
        });
        ui.separator();
        let instruments = self.music.instruments.len() as u8;
        let Some(effect) = self.music.effects.get_mut(self.effect) else {
            return;
        };
        egui::Grid::new("music-effect")
            .num_columns(2)
            .show(ui, |ui| {
                ui.label(tr!("Name"));
                ui.add(egui::TextEdit::singleline(&mut effect.name).desired_width(160.0));
                ui.end_row();
                ui.label(tr!("Instrument"));
                ui.add(
                    DragValue::new(&mut effect.instrument)
                        .range(1..=instruments)
                        .speed(0.1)
                        .hexadecimal(2, false, true),
                );
                ui.end_row();
                ui.label(tr!("Note"));
                ui.add(
                    DragValue::new(&mut effect.note)
                        .range(0..=NOTE_MAX)
                        .speed(0.2)
                        .custom_formatter(|n, _| note_text(n as u8)),
                );
                ui.end_row();
                ui.label(tr!("Length"));
                ui.add(DragValue::new(&mut effect.length).range(1..=255))
                    .on_hover_text(tr!("Number of frames before the note is released"));
                ui.end_row();
            });
    }

    fn instrument_buttons(&mut self, ui: &mut Ui, context: &AssetContext) {
        let steps = self.music.wave_steps();
        let current = &self.music.instruments[self.instrument];
        let room = self.music.instruments.len() < MAX_INSTRUMENTS;
        let copy = (steps + current.wave.len() <= MAX_TOTAL_WAVE_STEPS)
            .then(|| current.clone())
            .filter(|_| room);
        let free = room && steps < MAX_TOTAL_WAVE_STEPS;
        if tool_button(ui, Symbol::Plus, free, false, tr!("New"), "").clicked() {
            let name = format!("instrument {}", self.music.instruments.len() + 1);
            self.music.instruments.push(Instrument::new(&name));
            self.instrument = self.music.instruments.len() - 1;
        }
        let (free, name) = (copy.is_some(), tr!("Duplicate"));
        if tool_button(ui, Symbol::Duplicate, free, false, name, "").clicked()
            && let Some(mut copy) = copy
        {
            copy.name.push_str(tr!("_copy"));
            self.music.instruments.push(copy);
            self.instrument = self.music.instruments.len() - 1;
        }
        let several = self.music.instruments.len() > 1;
        let hint = tr!("Its notes will use the previous instrument played");
        if tool_button(ui, Symbol::Trash, several, false, tr!("Remove"), hint).clicked() {
            self.music.remove_instrument(self.instrument);
            self.clamp();
        }
        let sound = context.sound.is_some();
        let hint = tr!("Plays a C of the current octave");
        if tool_button(ui, Symbol::Play, sound, false, tr!("Try"), hint).clicked() {
            self.try_note(ui, context, (self.octave * 12).min(NOTE_MAX));
        }
    }
}

/// A `.sid` file in a tab: what its header says, and its songs played on
/// the editor's 6510 and SID (decision 0047).
pub struct SidViewer {
    pub tune: SidTune,
    /// From 0.
    song: usize,
    playback: Option<Playback>,
    model: c64_core::sid::SidModel,
}

impl SidViewer {
    pub fn new(tune: SidTune) -> Self {
        let song = tune.start_song as usize - 1;
        Self {
            tune,
            song,
            playback: None,
            model: Default::default(),
        }
    }

    pub fn stop(&mut self) {
        if let Some(p) = &self.playback
            && p.status().playing
        {
            p.stop();
        }
    }

    /// Returns the `.music` to open, when the file carries one and it is
    /// asked for.
    pub fn ui(&mut self, ui: &mut Ui, context: &AssetContext, path: &Path) -> EditorAction {
        let status = self
            .playback
            .as_ref()
            .map(Playback::status)
            .unwrap_or_default();
        if let Some(p) = &self.playback
            && self.model != context.sid_model
        {
            self.model = context.sid_model;
            p.set_model(self.model);
        }
        let tune = &self.tune;
        ui.heading(if tune.title.is_empty() {
            tr!("(no title)").to_owned()
        } else {
            tune.title.clone()
        });
        egui::Grid::new("sid-file").num_columns(2).show(ui, |ui| {
            let end = tune.load as usize + tune.data.len() - 1;
            for (label, value) in [
                (tr!("Author"), tune.author.clone()),
                (tr!("Released"), tune.released.clone()),
                (tr!("Machine"), tune.standard.name().to_owned()),
                (
                    tr!("Memory"),
                    format!("${:04X}-${:04X}", tune.load, end.min(0xffff)),
                ),
                (
                    tr!("Routines"),
                    format!("init ${:04X}, play ${:04X}", tune.init, tune.play),
                ),
            ] {
                ui.label(label);
                ui.label(RichText::new(value).monospace());
                ui.end_row();
            }
        });
        ui.separator();
        let mut action = EditorAction::None;
        ui.horizontal(|ui| {
            ui.label(tr!("Song"));
            let songs = self.tune.songs as usize;
            let mut number = self.song + 1;
            ui.add(DragValue::new(&mut number).range(1..=songs))
                .on_hover_text(tr!("{count} songs in the file", count = songs));
            let changed = number - 1 != self.song;
            self.song = number - 1;
            let play = ui
                .add_enabled(
                    context.sound.is_some(),
                    egui::Button::new((
                        crate::icons::symbol(ui, crate::icons::Symbol::Play),
                        tr!("Play"),
                    )),
                )
                .on_disabled_hover_text(tr!(
                    "No sound: {error}",
                    error = context.sound_error.unwrap_or_default()
                ))
                .clicked();
            if (play || changed && status.playing)
                && let Some(sound) = context.sound
            {
                if self.playback.is_none() {
                    let ctx = ui.ctx().clone();
                    let p = Playback::start(sound.clone(), move || ctx.request_repaint());
                    p.set_model(context.sid_model);
                    self.model = context.sid_model;
                    p.set_standard(self.tune.standard);
                    self.playback = Some(p);
                }
                if let Some(p) = &self.playback {
                    p.tune(&self.tune, self.song);
                }
            }
            if ui
                .add_enabled(
                    status.playing,
                    egui::Button::new((
                        crate::icons::symbol(ui, crate::icons::Symbol::Stop),
                        tr!("Stop"),
                    )),
                )
                .clicked()
            {
                self.stop();
            }
            for level in status.levels {
                let (bar, _) = ui.allocate_exact_size(Vec2::new(60.0, 6.0), Sense::hover());
                ui.painter()
                    .rect_filled(bar, 1.0, ui.visuals().faint_bg_color);
                let filled = Rect::from_min_size(
                    bar.min,
                    Vec2::new(bar.width() * level as f32 / 255.0, bar.height()),
                );
                ui.painter()
                    .rect_filled(filled, 1.0, ui.visuals().selection.bg_fill);
            }
        });
        if let Some(e) = &status.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        ui.label(
            RichText::new(tr!(
                "Files that use the KERNAL, the CIA timers or their own interrupt may play \
                 incorrectly."
            ))
            .small()
            .weak(),
        );
        if let Some(text) = &self.tune.music {
            ui.separator();
            ui.label(tr!(
                "This file was exported by Kernal Studio and contains the original music."
            ));
            if ui
                .button(tr!("Open as a music"))
                .on_hover_text(tr!("Creates a .music file in the same folder and opens it"))
                .clicked()
            {
                action = match open_music(path, text) {
                    Ok(music) => EditorAction::Open(music),
                    Err(e) => EditorAction::Message(e, true),
                };
            }
        }
        action
    }
}

/// Writes the `.music` carried by a `.sid` next to it, under a free name.
fn open_music(sid: &Path, text: &str) -> Result<std::path::PathBuf, String> {
    crate::assets::music::Music::parse(text, &sid.display().to_string())?;
    let stem = sid
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dir = sid.parent().unwrap_or(Path::new("."));
    let path = (1..)
        .map(|n| match n {
            1 => dir.join(format!("{stem}.music")),
            n => dir.join(format!("{stem} {n}.music")),
        })
        .find(|p| !p.exists())
        .expect("a free name");
    crate::safe_write::write_atomic(&path, text.as_bytes())
        .map_err(|e| tr!("{path}: {error}", path = path.display(), error = e))?;
    Ok(path)
}

/// Name of a number shown inside its field, so that a wrapped row keeps them together.
fn field_name(name: &str) -> String {
    format!("{name}  ")
}

fn weak_line(visuals: &egui::Visuals) -> Color32 {
    visuals.widgets.noninteractive.bg_stroke.color
}

/// Settings of an instrument; `room`: wave steps it can have.
fn instrument_settings(ui: &mut Ui, i: &mut Instrument, room: usize) {
    ui.horizontal(|ui| {
        ui.label(tr!("Name"));
        ui.add(egui::TextEdit::singleline(&mut i.name).desired_width(160.0));
    });

    let ms = |value: u8, factor: u32| {
        let ms = ATTACK_MS[value as usize] * factor;
        if ms < 1000 {
            format!("{ms} ms")
        } else {
            format!("{} s", ms as f32 / 1000.0)
        }
    };
    egui::Grid::new("music-envelope")
        .num_columns(3)
        .show(ui, |ui| {
            for (label, value, time) in [
                (tr!("Attack"), &mut i.attack, Some(1)),
                (tr!("Decay"), &mut i.decay, Some(3)),
                (tr!("Sustain"), &mut i.sustain, None),
                (tr!("Release"), &mut i.release, Some(3)),
            ] {
                ui.label(label);
                ui.add(Slider::new(value, 0..=15));
                if let Some(factor) = time {
                    ui.label(RichText::new(ms(*value, factor)).weak());
                }
                ui.end_row();
            }
        });

    ui.separator();
    let mut removed = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("Waveforms")).strong())
            .on_hover_text(tr!(
                "One line per frame (1/50 s), repeated from the loop line (circular arrow). \
                 One line: steady sound. Several lines: arpeggios, drums."
            ));
        let count = i.wave.len();
        let free = count < MAX_WAVE_STEPS.min(room);
        if tool_button(ui, Symbol::Plus, free, false, tr!("Add a line"), "").clicked() {
            i.wave.push(i.wave[count - 1]);
        }
    });
    let count = i.wave.len();
    for (n, step) in i.wave.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let hint = tr!("Loop: resumes here after the last line");
            let on = i.wave_loop == n;
            if tool_button(ui, Symbol::Refresh, true, on, tr!("Loop"), hint).clicked() {
                i.wave_loop = n;
            }
            wave_step(ui, step);
            if tool_button(ui, Symbol::Cross, count > 1, false, tr!("Remove"), "").clicked() {
                removed = Some(n);
            }
        });
    }
    if let Some(n) = removed {
        i.wave.remove(n);
        if i.wave_loop > n || i.wave_loop == i.wave.len() {
            i.wave_loop -= 1;
        }
    }
    ui.separator();
    egui::Grid::new("music-effects")
        .num_columns(2)
        .show(ui, |ui| {
            ui.label(tr!("Pulse width"));
            ui.horizontal(|ui| {
                ui.add(DragValue::new(&mut i.pulse_width).range(0..=0xfff).speed(8))
                    .on_hover_text(tr!("0 to 4095; 2048 is a square wave"));
                ui.label(tr!("change"));
                ui.add(DragValue::new(&mut i.pulse_speed).range(0..=255).speed(0.3))
                    .on_hover_text(tr!("Variation on every frame, back and forth"));
            });
            ui.end_row();

            ui.label(tr!("Vibrato"));
            ui.horizontal(|ui| {
                ui.add(
                    DragValue::new(&mut i.vibrato_depth)
                        .range(0..=7)
                        .speed(0.05),
                )
                .on_hover_text(tr!("Depth (0: none)"));
                ui.label(tr!("speed"));
                ui.add(
                    DragValue::new(&mut i.vibrato_speed)
                        .range(1..=63)
                        .speed(0.1),
                )
                .on_hover_text(tr!("Duration of the rise and of the fall, in frames"));
                ui.label(tr!("delay"));
                ui.add(
                    DragValue::new(&mut i.vibrato_delay)
                        .range(0..=255)
                        .speed(0.3),
                )
                .on_hover_text(tr!("Number of frames before the vibrato starts"));
            });
            ui.end_row();

            ui.label(tr!("Filter")).on_hover_text(tr!(
                "The filter is common to the three voices: the last note played with it sets \
                 it"
            ));
            ui.horizontal(|ui| {
                tool_spacing(ui);
                for (bit, symbol, name) in [
                    (0x10, Symbol::FilterLow, tr!("Low-pass")),
                    (0x20, Symbol::FilterBand, tr!("Band-pass")),
                    (0x40, Symbol::FilterHigh, tr!("High-pass")),
                ] {
                    if tool_button(ui, symbol, true, i.filter & bit != 0, name, "").clicked() {
                        i.filter ^= bit;
                    }
                }
            });
            ui.end_row();

            if i.filter != 0 {
                ui.label(tr!("Cutoff"));
                ui.add(Slider::new(&mut i.cutoff, 0..=255));
                ui.end_row();
                ui.label(tr!("Resonance"));
                ui.add(Slider::new(&mut i.resonance, 0..=15));
                ui.end_row();
                ui.label(tr!("Sweep"));
                ui.add(Slider::new(&mut i.sweep, -32..=32).clamping(egui::SliderClamping::Never))
                    .on_hover_text(tr!("Change of the cutoff on every frame"));
                ui.end_row();
            }
        });
}

fn wave_step(ui: &mut Ui, step: &mut WaveStep) {
    for (bit, symbol, name) in [
        (0x10, Symbol::WaveTriangle, tr!("triangle")),
        (0x20, Symbol::WaveSawtooth, tr!("sawtooth")),
        (0x40, Symbol::WavePulse, tr!("pulse")),
        (0x80, Symbol::WaveNoise, tr!("noise")),
    ] {
        if tool_button(ui, symbol, true, step.control & bit != 0, name, "").clicked() {
            step.control ^= bit;
            // Noise mixed with another waveform silences the SID.
            if step.control & bit != 0 {
                step.control &= if bit == 0x80 { 0x8f } else { 0x7f };
            }
        }
    }
    for (bit, label, hint) in [
        (0x02, "sync", tr!("Synchronized with the previous voice")),
        (
            0x04,
            "ring",
            tr!("Ring modulation by the previous voice (triangle)"),
        ),
    ] {
        if ui
            .selectable_label(step.control & bit != 0, RichText::new(label).small())
            .on_hover_text(hint)
            .clicked()
        {
            step.control ^= bit;
        }
    }
    let fixed = matches!(step.note, StepNote::Fixed(_));
    let hint = tr!("Always the same note (drums)");
    if tool_button(ui, Symbol::Pin, true, fixed, tr!("Fixed note"), hint).clicked() {
        step.note = if fixed {
            StepNote::Relative(0)
        } else {
            StepNote::Fixed(48)
        };
    }
    match &mut step.note {
        StepNote::Relative(n) => ui
            .add(
                DragValue::new(n)
                    .range(-MAX_TRANSPOSE..=MAX_TRANSPOSE)
                    .speed(0.1)
                    .custom_formatter(|n, _| format!("{n:+}")),
            )
            .on_hover_text(tr!("Semitones added to the note")),
        StepNote::Fixed(n) => ui.add(
            DragValue::new(n)
                .range(0..=NOTE_MAX)
                .speed(0.2)
                .custom_formatter(|n, _| note_text(n as u8)),
        ),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor() -> MusicEditor {
        MusicEditor::new(Music::default())
    }

    fn press(e: &mut MusicEditor, keys: &[Key]) {
        for &k in keys {
            if !e.move_cursor(k, false) {
                e.type_key(k, k, false);
            }
        }
    }

    fn rows(e: &mut MusicEditor, n: usize) -> Vec<String> {
        e.pattern()[..n].iter().map(Row::text).collect()
    }

    #[test]
    fn typing_in_the_grid() {
        let mut e = editor();
        press(&mut e, &[Key::Z, Key::Num2, Key::Num1]);
        assert_eq!(rows(&mut e, 3), ["C-3 01 ...", "C#4 01 ...", "=== .. ..."]);
        // AZERTY: the key printed W is at the place of Z.
        assert_eq!(e.type_key(Key::W, Key::Z, false), Some(36));

        // Command of the first row: the digit 1 needs no Shift on AZERTY.
        press(&mut e, &[Key::Home, Key::ArrowRight, Key::ArrowRight]);
        press(&mut e, &[Key::ArrowRight, Key::F]);
        e.type_key(Key::Exclamationmark, Key::Num1, false);
        press(&mut e, &[Key::A]);
        assert_eq!(rows(&mut e, 1), ["C-3 01 F1A"]);
        assert_eq!((e.cursor.row, e.cursor.column), (1, 3));
        press(&mut e, &[Key::Num4]);
        assert_eq!(rows(&mut e, 2)[1], "C#4 01 ...", "no command 4");
        press(&mut e, &[Key::ArrowLeft, Key::ArrowLeft, Key::Num1, Key::F]);
        assert_eq!(rows(&mut e, 2)[1], "C#4 1F ...");

        press(&mut e, &[Key::Home, Key::Insert]);
        assert_eq!(rows(&mut e, 2), ["... .. ...", "C-3 01 F1A"]);
        press(&mut e, &[Key::ArrowDown, Key::Backspace]);
        assert_eq!(rows(&mut e, 1), ["C-3 01 F1A"]);
        press(&mut e, &[Key::Delete]);
        assert_eq!(rows(&mut e, 1), ["C-3 .. F1A"]);

        // Nothing above the highest note.
        (e.octave, e.cursor) = (7, Cursor::default());
        assert_eq!(e.type_key(Key::Q, Key::Q, false), None);
    }

    #[test]
    fn positions_and_the_loop() {
        let mut e = editor();
        e.music.songs[0].loop_position = 0;
        assert_eq!(e.music.free_pattern(&[3]), Some(4));
        e.insert_position(1, [3, 4, 5]);
        assert_eq!((e.position, e.music.patterns.len()), (1, 6));
        e.music.songs[0].loop_position = 1;
        e.insert_position(1, [0, 0, 0]);
        assert_eq!(e.music.songs[0].loop_position, 2, "same position as before");
        e.position = 9;
        e.clamp();
        assert_eq!(e.position, 2);
    }

    fn cells(e: &MusicEditor, voice: usize, rows: std::ops::Range<usize>) -> Vec<String> {
        let p = e.order()[voice] as usize;
        e.music.patterns[p][rows].iter().map(Row::text).collect()
    }

    #[test]
    fn blocks_are_copied_transposed_and_cleared() {
        let mut e = editor();
        press(&mut e, &[Key::Z, Key::X, Key::Num1]);
        e.cursor = Cursor {
            row: 0,
            voice: 1,
            column: 0,
        };
        press(&mut e, &[Key::C]);
        // Shift+arrows from row 0 voice 0 to row 1 voice 1.
        e.cursor = Cursor::default();
        assert!(e.move_cursor(Key::ArrowDown, true));
        assert!(e.move_cursor(Key::ArrowRight, true));
        assert_eq!(e.block(), (0..=1, 0..=1));
        assert_eq!(
            e.copy_text(),
            "C-3 01 ... | E-3 01 ...\nD-3 01 ... | ... .. ..."
        );

        e.transpose(12);
        assert_eq!(
            cells(&e, 0, 0..3),
            ["C-4 01 ...", "D-4 01 ...", "=== .. ..."]
        );
        assert_eq!(cells(&e, 1, 0..1), ["E-4 01 ..."]);
        // Out of the notes: refused, nothing moves.
        e.transpose(12 * 7);
        assert!(matches!(
            e.message.take(),
            Some(EditorAction::Message(_, true))
        ));
        assert_eq!(cells(&e, 0, 0..1), ["C-4 01 ..."]);

        e.instrument = 1;
        e.set_block_instrument();
        assert_eq!(cells(&e, 1, 0..1), ["E-4 02 ..."]);

        // Pasted on voices 1 and 2 at row 4; the third column has no voice.
        let text = e.copy_text();
        e.anchor = None;
        e.cursor = Cursor {
            row: 4,
            voice: 1,
            column: 0,
        };
        e.paste(&text).unwrap();
        assert_eq!(cells(&e, 1, 4..6), ["C-4 02 ...", "D-4 02 ..."]);
        assert_eq!(cells(&e, 2, 4..5), ["E-4 02 ..."]);
        assert!(e.paste("C-4 01 ... | nonsense").is_err());

        // A move without Shift ends the block; Delete then clears one cell.
        assert!(e.move_cursor(Key::ArrowUp, false));
        assert_eq!(e.anchor, None);
        e.anchor = Some((5, 2));
        e.clear_block();
        assert_eq!(
            cells(&e, 1, 3..6),
            ["... .. ...", "... .. ...", "... .. ..."]
        );
        assert_eq!(cells(&e, 2, 4..5), ["... .. ..."]);
    }

    #[test]
    fn songs_have_their_own_order() {
        let mut e = editor();
        e.music.songs.push(Song {
            order: vec![[5, 6, 7]],
            ..Song::new("second")
        });
        e.music.ensure_pattern(7);
        e.song = 1;
        e.position = 3;
        e.clamp();
        assert_eq!((e.position, e.order()), (0, [5, 6, 7]));
        e.insert_position(1, [5, 5, 5]);
        assert_eq!(e.music.songs[1].order.len(), 2);
        assert_eq!(e.music.songs[0].order.len(), 1);
        e.music.songs.truncate(1);
        e.clamp();
        assert_eq!(e.song, 0);
    }
}
