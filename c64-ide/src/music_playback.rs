//! Playback of a music in its editor: a 6510 and a SID of its own run the
//! exported player, so that what is heard is what the program will play. The
//! emulator is not involved.

use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use c64_core::sid::{Sid, SidModel};
use c64_core::{Bus, Cpu, Timing, VideoStandard};

use crate::assets::music::{BIN_ADDRESS, Image, Music, Song, VOICES, empty_pattern};
use crate::assets::sid_file::SidTune;
use crate::audio::AudioSink;

/// Where the routines of the player return: nothing is there.
const RETURN: u16 = 0x0400;
/// Sound prepared in advance, in seconds.
const LEAD: f32 = 0.06;
/// Frames heard after the last note played by hand is released.
const TRY_FRAMES: u32 = 150;
/// Frames a note tried on its own is held.
const TRY_HELD: u32 = 30;

struct MusicBus {
    ram: Box<[u8; 0x10000]>,
    sid: Sid,
    cycles: u64,
    /// Writes to the SID, in order.
    #[cfg(test)]
    writes: Vec<(u16, u8)>,
}

impl MusicBus {
    fn tick(&mut self) {
        self.cycles += 1;
        self.sid.clock();
    }
}

impl Bus for MusicBus {
    fn read(&mut self, addr: u16) -> u8 {
        self.tick();
        self.peek(addr)
    }

    fn write(&mut self, addr: u16, value: u8) {
        self.tick();
        if addr & 0xfc00 == 0xd400 {
            self.sid.write(addr, value);
            #[cfg(test)]
            self.writes.push((addr, value));
        } else {
            self.ram[addr as usize] = value;
        }
    }

    fn peek(&self, addr: u16) -> u8 {
        if addr & 0xfc00 == 0xd400 {
            self.sid.peek(addr)
        } else {
            self.ram[addr as usize]
        }
    }
}

/// 6510, RAM and SID playing one music, or a `.sid` file, on a PAL or NTSC
/// machine.
struct Machine {
    cpu: Cpu,
    bus: MusicBus,
    standard: VideoStandard,
    /// The music played; `None` for a `.sid` file.
    image: Option<Image>,
    /// Called on every frame.
    play: u16,
    song: usize,
    /// Position in the song and row being heard.
    current: Option<(usize, usize)>,
}

impl Machine {
    fn empty(mut sid: Sid, standard: VideoStandard) -> Self {
        sid.set_clock_hz(Timing::of(standard).clock_hz);
        let mut m = Self {
            standard,
            cpu: Cpu::new(),
            bus: MusicBus {
                ram: Box::new([0; 0x10000]),
                sid,
                cycles: 0,
                #[cfg(test)]
                writes: Vec::new(),
            },
            image: None,
            play: BIN_ADDRESS + 3,
            song: 0,
            current: None,
        };
        // What the KERNAL writes at reset.
        m.bus.ram[0x02a6] = u8::from(standard == VideoStandard::Pal);
        m
    }

    /// Starts `song` at one of its positions.
    fn new(image: Image, song: usize, position: usize, sid: Sid, standard: VideoStandard) -> Self {
        let mut m = Self::empty(sid, standard);
        let first = image.song(song).map_or(0, |s| s.0);
        let start = image.address_of("start_at");
        m.load(&image.bytes, image.address);
        m.image = Some(image);
        m.song = song;
        m.call(start, song as u8, (first + position) as u8);
        m
    }

    /// A `.sid` file, its song `song` (from 0).
    fn tune(tune: &SidTune, song: usize, sid: Sid, standard: VideoStandard) -> Self {
        let mut m = Self::empty(sid, standard);
        m.load(&tune.data, tune.load);
        m.play = tune.play;
        m.call(tune.init, song as u8, 0);
        m
    }

    fn image(&self) -> &Image {
        self.image.as_ref().expect("a music is playing")
    }

    fn load(&mut self, bytes: &[u8], address: u16) {
        let start = address as usize;
        let end = (start + bytes.len()).min(0x10000);
        self.bus.ram[start..end].copy_from_slice(&bytes[..end - start]);
    }

    /// `jsr address` with A and X; returns the cycles it took.
    fn call(&mut self, address: u16, a: u8, x: u8) -> u64 {
        let start = self.bus.cycles;
        let back = RETURN - 1;
        self.bus.ram[0x1fe] = back as u8;
        self.bus.ram[0x1ff] = (back >> 8) as u8;
        self.cpu.sp = 0xfd;
        self.cpu.a = a;
        self.cpu.x = x;
        self.cpu.pc = address;
        while self.cpu.pc != RETURN && self.bus.cycles - start < self.frame_cycles() {
            self.cpu.step(&mut self.bus);
        }
        self.bus.cycles - start
    }

    fn frame_cycles(&self) -> u64 {
        Timing::of(self.standard).cycles_per_frame()
    }

    fn var(&self, name: &str) -> u8 {
        self.bus.ram[self.image().address_of(name) as usize]
    }

    fn set_var(&mut self, name: &str, index: usize, value: u8) {
        let at = self.image().address_of(name) as usize + index;
        self.bus.ram[at] = value;
    }

    /// One frame: the play routine, then the rest of the time. Returns the
    /// cycles of the routine.
    fn frame(&mut self) -> u64 {
        if self.image.is_some() && self.var("tick") == 0 {
            // The row read two frames ago starts now.
            let first = self.image().song(self.song).map_or(0, |s| s.0);
            self.current = Some((
                (self.var("pos") as usize).wrapping_sub(first),
                (self.var("row") as usize).saturating_sub(1),
            ));
        }
        let used = self.call(self.play, 0, 0);
        for _ in used..self.frame_cycles() {
            self.bus.tick();
        }
        used
    }

    /// Starts a note on voice `voice` (0 to 2) with an instrument (from 1),
    /// as a row of the music would.
    fn note_on(&mut self, voice: usize, instrument: u8, note: u8) {
        self.set_var("new_note", voice, note);
        self.set_var("selected", voice, instrument.saturating_sub(1));
        self.set_var("command", voice, 0);
        let trigger = self.image().address_of("trigger");
        self.call(trigger, 0, voice as u8);
    }

    /// Releases the note of a voice.
    fn note_off(&mut self, voice: usize) {
        self.set_var("gate", voice, 0xfe);
    }

    /// Goes on with a changed music: the variables of the player are kept,
    /// and what it reads is found again in the new data. The SID is not
    /// touched, so nothing is heard.
    fn replace(&mut self, image: Image) {
        let Some(old) = self.image.take() else { return };
        let range = |i: &Image| i.address_of("vars") as usize..i.address_of("vars_end") as usize;
        let vars = self.bus.ram[range(&old)].to_vec();
        // The position, counted in the song: the songs before it may have
        // changed.
        let (old_first, ..) = old.song(self.song).unwrap_or_default();
        let pos = self.bus.ram[old.address_of("pos") as usize];
        let in_song = (pos as usize).wrapping_sub(old_first) as u8;
        self.load(&image.bytes, image.address);
        let target = range(&image);
        self.bus.ram[target].copy_from_slice(&vars);
        let songs = (0..).take_while(|s| image.song(*s).is_some()).count();
        self.song = self.song.min(songs.saturating_sub(1));
        let (first, end, loop_at) = image.song(self.song).unwrap_or_default();
        let at = |name: &str| image.address_of(name) as usize;
        let ram = &mut self.bus.ram;
        ram[at("pos")] = (first as u8).wrapping_add(in_song);
        ram[at("end_pos")] = end as u8;
        ram[at("loop_pos")] = loop_at as u8;

        // The notes and the pace, as init sets them, in case the standard of
        // the music or its adaptation changed.
        let ntsc = self.standard == VideoStandard::Ntsc;
        let label = |name: &str| image.address_of(name) as u8;
        let notes = if ntsc { label("ntsc_notes") } else { 0 };
        let pace = label(if ntsc { "ntsc_pace" } else { "pal_pace" });
        let (n, p, c) = (at("notes"), at("pace"), at("pace_count"));
        ram[n] = notes;
        if ram[p] != pace {
            ram[p] = pace;
            ram[c] = pace;
        }

        let (position, row) = (ram[at("pos")] as usize, ram[at("row")] as usize);
        // Past the end of the song: the next row read is the loop's.
        let past = position >= end && position != 0xff;
        let count = at("ins_wave_length");
        let instruments = at("ins_wave_loop") - count;
        // The three voices and the sound effect.
        for voice in 0..VOICES + 1 {
            let (step, instrument, selected) = (
                at("step") + voice,
                at("instrument") + voice,
                at("selected") + voice,
            );
            if voice < VOICES
                && !past
                && let Some((address, left)) = image.cursor(position, voice, row)
            {
                // Past the last row, the player goes to the next position.
                [ram[at("pointer_lo") + voice], ram[at("pointer_hi") + voice]] =
                    address.to_le_bytes();
                ram[at("rest") + voice] = left;
            }
            for i in [instrument, selected] {
                if ram[i] as usize >= instruments {
                    ram[i] = 0;
                }
            }
            if ram[step] >= ram[count + ram[instrument] as usize] {
                ram[step] = 0;
            }
        }
        if past || image.cursor(position, 0, 0).is_none() || image.cursor(0, 0, row).is_none() {
            // Position removed or patterns shortened: end of the pattern.
            ram[at("row")] = label("rows");
        }
        self.image = Some(image);
    }
}

enum Command {
    Play {
        music: Music,
        song: usize,
        /// In the song.
        position: usize,
        /// Repeats this position only.
        only: bool,
    },
    /// The music was edited.
    Update(Music),
    /// A note of an instrument (from 1) on a voice, until `NoteOff` or for
    /// a number of frames.
    NoteOn {
        music: Music,
        voice: usize,
        instrument: u8,
        note: u8,
        frames: Option<u32>,
    },
    NoteOff(usize),
    /// A sound effect (from 0), started as a program would.
    Effect {
        music: Music,
        effect: usize,
    },
    /// A song (from 0) of a `.sid` file.
    Tune {
        tune: Box<SidTune>,
        song: usize,
    },
    Muted([bool; VOICES]),
    Model(SidModel),
    /// Machine of the project; a music playing stops.
    Standard(VideoStandard),
    Stop,
}

#[derive(Debug, Clone, Default)]
pub struct Status {
    pub playing: bool,
    /// Position in the song and row being heard.
    pub current: Option<(usize, usize)>,
    /// Level of the three envelopes.
    pub levels: [u8; VOICES],
    /// Player and data too large for the memory, for instance.
    pub error: Option<String>,
}

/// Handle of the playback thread, which stops with it.
pub struct Playback {
    commands: Sender<Command>,
    status: Arc<Mutex<Status>>,
}

impl Playback {
    pub fn start(sink: AudioSink, repaint: impl Fn() + Send + 'static) -> Self {
        let (commands, receiver) = channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let shared = status.clone();
        std::thread::spawn(move || Player::new(sink, shared).run(receiver, repaint));
        Self { commands, status }
    }

    fn send(&self, command: Command) {
        // The thread only ends with this handle.
        let _ = self.commands.send(command);
    }

    pub fn status(&self) -> Status {
        self.status.lock().expect("music status").clone()
    }

    pub fn play(&self, music: &Music, song: usize, position: usize, only: bool) {
        // Shown at once, without waiting for the thread.
        self.status.lock().expect("music status").playing = true;
        self.send(Command::Play {
            music: music.clone(),
            song,
            position,
            only,
        });
    }

    pub fn update(&self, music: &Music) {
        self.send(Command::Update(music.clone()));
    }

    /// Plays a note alone, released after a while.
    pub fn try_note(&self, music: &Music, instrument: u8, note: u8) {
        self.send(Command::NoteOn {
            music: music.clone(),
            voice: 0,
            instrument,
            note,
            frames: Some(TRY_HELD),
        });
    }

    /// A note held on a voice until [`Playback::note_off`].
    pub fn note_on(&self, music: &Music, voice: usize, instrument: u8, note: u8) {
        self.send(Command::NoteOn {
            music: music.clone(),
            voice,
            instrument,
            note,
            frames: None,
        });
    }

    pub fn note_off(&self, voice: usize) {
        self.send(Command::NoteOff(voice));
    }

    pub fn effect(&self, music: &Music, effect: usize) {
        self.send(Command::Effect {
            music: music.clone(),
            effect,
        });
    }

    pub fn tune(&self, tune: &SidTune, song: usize) {
        self.status.lock().expect("music status").playing = true;
        self.send(Command::Tune {
            tune: Box::new(tune.clone()),
            song,
        });
    }

    pub fn set_muted(&self, muted: [bool; VOICES]) {
        self.send(Command::Muted(muted));
    }

    pub fn set_model(&self, model: SidModel) {
        self.send(Command::Model(model));
    }

    pub fn set_standard(&self, standard: VideoStandard) {
        self.send(Command::Standard(standard));
    }

    pub fn stop(&self) {
        self.status.lock().expect("music status").playing = false;
        self.send(Command::Stop);
    }
}

/// One position of a song, repeated.
fn only_position(mut music: Music, song: usize, position: usize) -> Music {
    let mut s = music.songs.swap_remove(song.min(music.songs.len() - 1));
    s.order = vec![s.order[position.min(s.order.len() - 1)]];
    s.loop_position = 0;
    music.songs = vec![s];
    music
}

/// The music with one song that plays nothing: the instruments and effects
/// are there, for notes started by hand.
fn silent(music: &Music) -> Music {
    let mut music = music.clone();
    let empty = music.patterns.len() as u8;
    music.patterns.push(empty_pattern());
    music.songs = vec![Song {
        order: vec![[empty; VOICES]],
        ..Song::new("")
    }];
    music
}

/// What to show when a frame is heard.
struct Shown {
    at: Instant,
    current: Option<(usize, usize)>,
    levels: [u8; VOICES],
}

/// Notes and effects played by hand on a silent music.
#[derive(Default)]
struct Preview {
    /// Voices held, with the frames left when they are released by
    /// themselves.
    held: [Option<Option<u32>>; VOICES],
    /// Frames left once nothing is held, for the release to be heard.
    left: u32,
}

struct Player {
    sink: AudioSink,
    status: Arc<Mutex<Status>>,
    machine: Option<Machine>,
    /// Song and position repeated alone.
    only: Option<(usize, usize)>,
    preview: Option<Preview>,
    muted: [bool; VOICES],
    model: SidModel,
    standard: VideoStandard,
    /// Removes the constant part of the output, which would click at the
    /// start (the C64 has a capacitor there): last input and output.
    coupling: Option<(f32, f32)>,
    /// Frames prepared, not heard yet.
    coming: VecDeque<Shown>,
}

impl Player {
    fn new(sink: AudioSink, status: Arc<Mutex<Status>>) -> Self {
        Self {
            sink,
            status,
            machine: None,
            only: None,
            preview: None,
            muted: [false; VOICES],
            model: SidModel::default(),
            standard: VideoStandard::default(),
            coupling: None,
            coming: VecDeque::new(),
        }
    }

    fn run(mut self, receiver: Receiver<Command>, repaint: impl Fn()) {
        loop {
            let first = if self.machine.is_some() || !self.coming.is_empty() {
                match receiver.recv_timeout(Duration::from_millis(5)) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            } else {
                match receiver.recv() {
                    Ok(c) => Some(c),
                    Err(_) => break,
                }
            };
            // Of several edits in a row, only the last one matters.
            let mut update = None;
            for command in first.into_iter().chain(receiver.try_iter()) {
                match command {
                    Command::Update(music) => update = Some(music),
                    Command::Play { .. } | Command::Tune { .. } => {
                        update = None;
                        self.handle(command);
                    }
                    _ => self.handle(command),
                }
            }
            if let Some(music) = update {
                self.handle(Command::Update(music));
            }
            while self.machine.is_some() && self.sink.buffered() < LEAD {
                self.frame();
            }
            if self.show(Instant::now()) {
                repaint();
            }
        }
        self.sink.clear();
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Play {
                music,
                song,
                position,
                only,
            } => {
                self.only = only.then_some((song, position));
                self.preview = None;
                if only {
                    self.begin(&only_position(music, song, position), 0, 0);
                } else {
                    self.begin(&music, song, position);
                }
            }
            Command::NoteOn {
                music,
                voice,
                instrument,
                note,
                frames,
            } => {
                if !self.previewing() {
                    return;
                }
                if !self.preview_machine(&music) {
                    return;
                }
                let preview = self.preview.get_or_insert_default();
                preview.held[voice] = Some(frames);
                preview.left = TRY_FRAMES;
                if let Some(m) = &mut self.machine {
                    m.note_on(voice, instrument, note);
                }
            }
            Command::NoteOff(voice) => self.release(voice),
            Command::Effect { music, effect } => {
                if !self.previewing() || !self.preview_machine(&music) {
                    return;
                }
                let length = music.effects.get(effect).map_or(0, |e| e.length);
                let preview = self.preview.get_or_insert_default();
                preview.left = preview.left.max(length as u32 + TRY_FRAMES);
                if let Some(m) = &mut self.machine {
                    m.call(BIN_ADDRESS + 6, effect as u8, 0);
                }
            }
            Command::Tune { tune, song } => {
                self.only = None;
                self.preview = None;
                self.start(Machine::tune(&tune, song, self.new_sid(), self.standard));
            }
            Command::Update(music) => {
                let Some(machine) = &mut self.machine else {
                    return;
                };
                if machine.image.is_none() {
                    return;
                }
                let music = match (&self.preview, self.only) {
                    (Some(_), _) => silent(&music),
                    (None, Some((s, p))) => only_position(music, s, p),
                    (None, None) => music,
                };
                match music.image(BIN_ADDRESS) {
                    Ok(image) => machine.replace(image),
                    Err(e) => self.stop(Some(e)),
                }
            }
            Command::Muted(muted) => {
                self.muted = muted;
                self.apply_settings();
            }
            Command::Model(model) => {
                self.model = model;
                self.apply_settings();
            }
            Command::Standard(standard) => {
                if standard != self.standard {
                    self.standard = standard;
                    if self.machine.is_some() {
                        self.stop(None);
                    }
                }
            }
            Command::Stop => self.stop(None),
        }
    }

    /// Notes played by hand are not heard over a music playing.
    fn previewing(&self) -> bool {
        self.machine.is_none() || self.preview.is_some()
    }

    /// The silent music of the notes played by hand, started if needed;
    /// false if it cannot be assembled.
    fn preview_machine(&mut self, music: &Music) -> bool {
        let image = match silent(music).image(BIN_ADDRESS) {
            Ok(image) => image,
            Err(e) => {
                self.stop(Some(e));
                return false;
            }
        };
        match &mut self.machine {
            Some(m) => m.replace(image),
            None => {
                self.preview = Some(Preview::default());
                let machine = Machine::new(image, 0, 0, self.new_sid(), self.standard);
                self.start(machine);
            }
        }
        true
    }

    fn release(&mut self, voice: usize) {
        if let Some(p) = &mut self.preview
            && p.held[voice].take().is_some()
            && let Some(m) = &mut self.machine
        {
            m.note_off(voice);
        }
    }

    /// Publishes what is being heard; returns true if it changed.
    fn show(&mut self, now: Instant) -> bool {
        let mut heard = None;
        while self.coming.front().is_some_and(|s| s.at <= now) {
            heard = self.coming.pop_front();
        }
        let Some(heard) = heard else { return false };
        let mut status = self.status.lock().expect("music status");
        (status.current, status.levels) = (heard.current, heard.levels);
        true
    }

    fn new_sid(&self) -> Sid {
        let mut sid = Sid::new(self.model);
        sid.set_sample_rate(self.sink.sample_rate);
        sid
    }

    fn begin(&mut self, music: &Music, song: usize, position: usize) {
        match music.image(BIN_ADDRESS) {
            Ok(image) => {
                let machine = Machine::new(image, song, position, self.new_sid(), self.standard);
                self.start(machine);
            }
            Err(e) => self.stop(Some(e)),
        }
    }

    fn start(&mut self, machine: Machine) {
        self.sink.clear();
        self.coming.clear();
        self.machine = Some(machine);
        self.coupling = None;
        self.apply_settings();
        *self.status.lock().expect("music status") = Status {
            playing: self.preview.is_none(),
            ..Status::default()
        };
    }

    fn apply_settings(&mut self) {
        if let Some(m) = &mut self.machine {
            m.bus.sid.set_model(self.model);
            // Notes played by hand are heard, muted voice or not.
            m.bus.sid.set_muted_voices(if self.preview.is_some() {
                [false; VOICES]
            } else {
                self.muted
            });
        }
    }

    fn stop(&mut self, error: Option<String>) {
        self.machine = None;
        self.preview = None;
        self.sink.clear();
        self.coming.clear();
        *self.status.lock().expect("music status") = Status {
            error,
            ..Status::default()
        };
    }

    fn frame(&mut self) {
        let Some(m) = &mut self.machine else { return };
        m.frame();
        let mut samples = m.bus.sid.take_samples();
        for s in &mut samples {
            let (input, output) = self.coupling.unwrap_or((*s, 0.0));
            let out = *s - input + 0.999 * output;
            self.coupling = Some((*s, out));
            *s = out;
        }
        let at = Instant::now() + self.sink.delay();
        self.sink.push(&samples);
        let mut shown = Shown {
            at,
            current: None,
            levels: std::array::from_fn(|v| m.bus.sid.voice_view(v).envelope),
        };
        match &mut self.preview {
            None => {
                let shift = self.only.map_or(0, |o| o.1);
                shown.current = m.current.map(|(p, r)| (p + shift, r));
            }
            Some(preview) => {
                // Notes released by themselves, then the end of the sound.
                for (voice, held) in preview.held.iter_mut().enumerate() {
                    if let Some(Some(left)) = held {
                        *left = left.saturating_sub(1);
                        if *left == 0 {
                            *held = None;
                            m.note_off(voice);
                        }
                    }
                }
                if preview.held.iter().all(Option::is_none) {
                    preview.left = preview.left.saturating_sub(1);
                    if preview.left == 0 {
                        self.preview = None;
                        self.machine = None;
                        shown.levels = [0; VOICES];
                    }
                }
            }
        }
        self.coming.push_back(shown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::music::{
        Instrument, MAX_SPEED, MIN_SPEED, Row, SoundEffect, StepNote, WaveStep,
    };

    /// Plain pulse instrument, and rows given as text on the first voice.
    fn music(rows: &[(usize, &str)]) -> Music {
        let mut m = Music {
            rows: 8,
            instruments: vec![Instrument::new("a"), Instrument::new("b")],
            ..Music::default()
        };
        m.songs[0].speed = 4;
        for (i, text) in rows {
            m.patterns[0][*i] = Row::parse(text).unwrap();
        }
        m
    }

    fn machine(m: &Music) -> Machine {
        Machine::new(
            m.image(BIN_ADDRESS).unwrap(),
            0,
            0,
            Sid::new(SidModel::Mos6581),
            VideoStandard::Pal,
        )
    }

    fn frames(m: &mut Machine, n: usize) {
        for _ in 0..n {
            m.frame();
        }
    }

    /// Two frames before the first row, then its first frame.
    const FIRST_ROW: usize = 3;
    const A4: u16 = 7493;

    /// Calls of play until row 10 is heard, and the frequency of its note.
    fn row_ten(written: VideoStandard, adapt: bool, on: VideoStandard) -> (usize, u16) {
        let mut music = music(&[(10, "A-4 01 ...")]);
        (music.rows, music.standard, music.adapt) = (16, written, adapt);
        music.songs[0].speed = 5;
        let image = music.image(BIN_ADDRESS).unwrap();
        let mut m = Machine::new(image, 0, 0, Sid::new(SidModel::Mos6581), on);
        let mut calls = 0;
        while m.current != Some((0, 10)) {
            m.frame();
            calls += 1;
        }
        (calls, m.bus.sid.voice_view(0).freq)
    }

    #[test]
    fn notes_and_tempo_of_each_standard() {
        use VideoStandard::{Ntsc, Pal};
        const A4_NTSC: u16 = 7218;
        // 50 frames for 10 rows, plus the 2 frames read in advance.
        assert_eq!(row_ten(Pal, false, Pal), (53, A4));
        assert_eq!(row_ten(Ntsc, false, Ntsc), (53, A4_NTSC));
        assert_eq!(row_ten(Pal, true, Pal), (53, A4));
        assert_eq!(row_ten(Ntsc, true, Ntsc), (53, A4_NTSC));
        // Not adapted: the notes and the frames of the other machine.
        assert_eq!(row_ten(Pal, false, Ntsc), (53, A4));
        // Adapted: one call in six skipped, or one in five with two frames,
        // so 10 rows last about as long in seconds.
        assert_eq!(row_ten(Pal, true, Ntsc), (63, A4_NTSC));
        assert_eq!(row_ten(Ntsc, true, Pal), (45, A4));
    }

    #[test]
    fn adapting_while_playing() {
        let mut music = music(&[(0, "A-4 01 ..."), (4, "A-4 01 ...")]);
        let mut m = Machine::new(
            music.image(BIN_ADDRESS).unwrap(),
            0,
            0,
            Sid::new(SidModel::Mos6581),
            VideoStandard::Ntsc,
        );
        frames(&mut m, FIRST_ROW);
        assert_eq!(m.bus.sid.voice_view(0).freq, A4);
        music.adapt = true;
        m.replace(music.image(BIN_ADDRESS).unwrap());
        assert_eq!(m.var("pace"), 6);
        frames(&mut m, 1);
        assert_eq!(m.bus.sid.voice_view(0).freq, 7218, "NTSC notes at once");
    }

    #[test]
    fn notes_are_released_before_the_next_one() {
        let mut m = machine(&music(&[
            (0, "A-4 01 ..."),
            (2, "A-5 02 ..."),
            (4, "=== .. ..."),
        ]));
        frames(&mut m, FIRST_ROW);
        assert_eq!(m.current, Some((0, 0)));
        let v = m.bus.sid.voice_view(0);
        assert_eq!((v.freq, v.control, v.pulse_width), (A4, 0x41, 0x800));
        assert_eq!((v.attack_decay, v.sustain_release), (0x09, 0x86));
        frames(&mut m, 5);
        assert_eq!(m.bus.sid.voice_view(0).control, 0x41);
        frames(&mut m, 1);
        let v = m.bus.sid.voice_view(0);
        assert_eq!((v.control, v.sustain_release), (0x40, 0), "hard restart");
        frames(&mut m, 2);
        let v = m.bus.sid.voice_view(0);
        assert_eq!((v.freq, v.control), (14985, 0x41));
        frames(&mut m, 8);
        assert_eq!(m.bus.sid.voice_view(0).control, 0x40, "note off");
        assert_eq!(m.bus.sid.voice_view(1).control, 0, "silent voice");
    }

    #[test]
    fn slides_glides_and_their_limits() {
        let freq = |m: &Machine| m.bus.sid.voice_view(0).freq;
        let mut m = machine(&music(&[(0, "A-4 01 110"), (1, "... .. 208")]));
        frames(&mut m, FIRST_ROW + 3);
        assert_eq!(freq(&m), A4 + 4 * 64);
        frames(&mut m, 4);
        assert_eq!(freq(&m), A4 + 4 * 64 - 4 * 32);

        // Up and down to a note: it stops exactly on it.
        for (target, value) in [("B-4", 8410), ("G-4", 6675)] {
            let glide = format!("{target} .. 340");
            let mut m = machine(&music(&[(0, "A-4 01 ..."), (1, &glide), (2, "... .. 340")]));
            frames(&mut m, FIRST_ROW + 4);
            let first = freq(&m);
            assert!(first != value && first.abs_diff(A4) == 256, "{first}");
            assert_eq!(m.bus.sid.voice_view(0).control, 0x41, "no new attack");
            frames(&mut m, 7);
            assert_eq!(freq(&m), value);
        }

        let mut m = machine(&music(&[(0, "C-0 01 2FF")]));
        frames(&mut m, FIRST_ROW + 2);
        assert_eq!(freq(&m), 0, "stops at the bottom");
        let mut m = machine(&music(&[(0, "A#7 01 1FF")]));
        frames(&mut m, FIRST_ROW + 2);
        assert_eq!(freq(&m), 0xffff, "stops at the top");
    }

    #[test]
    fn wave_table_pulse_vibrato_and_filter() {
        let mut tune = music(&[(0, "C-4 01 ..."), (4, "C-4 02 ...")]);
        let i = &mut tune.instruments[0];
        i.wave = vec![
            WaveStep {
                control: 0x80,
                note: StepNote::Fixed(57),
            },
            WaveStep::new(0x40),
            WaveStep {
                control: 0x10,
                note: StepNote::Relative(12),
            },
        ];
        i.wave_loop = 1;
        i.pulse_width = 0xef0;
        i.pulse_speed = 0x20;
        i.filter = 0x10;
        i.cutoff = 5;
        i.sweep = -2;
        i.resonance = 9;
        let i = &mut tune.instruments[1];
        i.vibrato_depth = 5;
        i.vibrato_speed = 4;
        let mut m = machine(&tune);
        frames(&mut m, FIRST_ROW);
        let mut seen = Vec::new();
        for _ in 0..5 {
            let (v, f) = (m.bus.sid.voice_view(0), m.bus.sid.filter_view());
            seen.push((v.control, v.freq, v.pulse_width, f.cutoff >> 3));
            assert_eq!((f.res_filt, f.mode_vol), (0x91, 0x1f));
            m.frame();
        }
        let (c4, c5) = (4455, 8910);
        assert_eq!(
            seen,
            [
                (0x81, A4, 0xf10, 5),
                (0x41, c4, 0xef0, 3),
                (0x11, c5, 0xed0, 1),
                (0x41, c4, 0xeb0, 0),
                (0x11, c5, 0xe90, 0),
            ]
        );
        // Second instrument: not filtered, pitch around the note.
        frames(&mut m, 11);
        let mut range = (u16::MAX, 0);
        for _ in 0..8 {
            assert_eq!(m.bus.sid.filter_view().res_filt & 7, 0);
            let f = m.bus.sid.voice_view(0).freq;
            range = (range.0.min(f), range.1.max(f));
            m.frame();
        }
        assert!(range.0 < c4 && range.1 > c4, "{range:?}");
        assert!((c4 - range.0).abs_diff(range.1 - c4) <= 40, "{range:?}");
    }

    #[test]
    fn order_loop_and_speed() {
        let mut tune = music(&[(0, "... .. F05"), (7, "C-4 01 D07")]);
        tune.songs[0].order = vec![[0, 1, 2], [1, 1, 1], [0, 1, 1]];
        tune.songs[0].loop_position = 1;
        let mut m = machine(&tune);
        let mut rows: Vec<(usize, usize)> = Vec::new();
        for _ in 0..2 + 8 * 5 * 5 {
            m.frame();
            if let Some(c) = m.current {
                rows.push(c);
            }
        }
        assert_eq!(rows.iter().filter(|r| **r == (0, 0)).count(), 5, "speed");
        rows.dedup();
        let positions: Vec<usize> = rows.chunks(8).map(|c| c[0].0).collect();
        assert_eq!(positions, [0, 1, 2, 1, 2]);
        assert!(rows.iter().enumerate().all(|(i, r)| r.1 == i % 8));
        assert_eq!(m.bus.sid.filter_view().mode_vol, 7);
    }

    /// What the editor lets be written does not break the player.
    #[test]
    fn unusable_rows_are_exported_safely() {
        let mut m = machine(&music(&[(0, "A-4 01 F00"), (1, "A-4 1F FFF")]));
        frames(&mut m, 4 + MIN_SPEED as usize);
        assert_eq!(m.current, Some((0, 1)));
        assert_eq!(m.var("selected"), 0);
        frames(&mut m, MAX_SPEED as usize);
        assert_eq!(m.current, Some((0, 2)));
    }

    /// The player keeps $FB-$FC and takes little time.
    #[test]
    fn the_player_is_a_good_neighbor() {
        let mut tune = Music::default();
        tune.songs[0].speed = 3;
        for (p, pattern) in tune.patterns.iter_mut().enumerate() {
            for r in 0..32 {
                let text = format!("{}-{} 0{} 310", ["C", "G", "E"][r % 3], 2 + r % 4, 1 + p);
                pattern[r] = Row::parse(&text).unwrap();
                if r % 2 == 0 {
                    pattern[r].command = 0;
                }
            }
        }
        for i in &mut tune.instruments {
            i.filter = 0x10;
            i.vibrato_depth = 1;
        }
        let mut m = machine(&tune);
        m.bus.ram[0xfb] = 0x12;
        m.bus.ram[0xfc] = 0x34;
        let before = m.bus.ram.clone();
        let worst = (0..300).map(|_| m.frame()).max().unwrap();
        assert!(worst < 2600, "{worst} cycles");
        eprintln!(
            "worst frame: {worst} cycles, {} bytes",
            m.image().bytes.len()
        );
        let vars = m.image().address_of("vars")..m.image().address_of("vars_end");
        for (a, (x, y)) in before.iter().zip(m.bus.ram.iter()).enumerate() {
            let stack = (0x100..0x200).contains(&a);
            assert!(x == y || stack || vars.contains(&(a as u16)), "${a:04x}");
        }
    }

    /// An edit while playing: from the next row read, same sound as if the
    /// music had always been so.
    #[test]
    fn edits_are_heard_without_restarting() {
        let rows = [(0, "A-4 01 ..."), (6, "C-5 02 ...")];
        let before = music(&rows);
        let mut after = before.clone();
        after.patterns[0][1] = Row::parse("... .. 101").unwrap();
        after.patterns[0][4] = Row::parse("E-5 02 ...").unwrap();
        after.patterns[1][5] = Row::parse("E-2 01 ...").unwrap();
        for at in 1..60 {
            // A change of what was already played (or read) is not caught up.
            let mut edited = after.clone();
            if at >= 5 {
                edited.patterns[0][1] = Row::default();
            }
            let mut m = machine(&before);
            frames(&mut m, at);
            m.replace(edited.image(BIN_ADDRESS).unwrap());
            frames(&mut m, 80);
            m.bus.writes.clear();
            frames(&mut m, 60);
            let mut reference = machine(&edited);
            frames(&mut reference, at + 80);
            reference.bus.writes.clear();
            frames(&mut reference, 60);
            assert_eq!(m.current, reference.current);
            assert!(m.bus.writes == reference.bus.writes, "edited at {at}");
        }

        // Position and instrument removed, patterns shortened.
        let mut long = before.clone();
        long.songs[0].order = vec![[0, 1, 2], [0, 1, 2]];
        let mut m = machine(&long);
        frames(&mut m, 2 + 8 * 4 + 6 * 4 + 2);
        assert_eq!(m.current, Some((1, 6)));
        let mut short = music(&rows);
        short.rows = 4;
        short.instruments.truncate(1);
        m.replace(short.image(BIN_ADDRESS).unwrap());
        frames(&mut m, 100);
        let (position, row) = m.current.unwrap();
        assert!(position == 0 && row < 4);
    }

    #[test]
    fn the_sound_starts_without_a_click_and_voices_are_muted() {
        let loudest = |muted| {
            let mut p = Player::new(AudioSink::silent(44_100), Default::default());
            p.handle(Command::Muted(muted));
            p.handle(Command::Play {
                music: music(&[(0, "A-4 01 ...")]),
                song: 0,
                position: 0,
                only: false,
            });
            let peak = |s: Vec<f32>| s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            p.frame();
            let start = p.sink.take();
            assert!(start[0].abs() < 0.01);
            for _ in 0..FIRST_ROW {
                p.frame();
            }
            // Away from the switching on of the volume.
            for _ in 0..4 {
                p.sink.take();
                p.frame();
            }
            peak(p.sink.take())
        };
        let (heard, silent) = (loudest([false; 3]), loudest([true, false, false]));
        assert!(heard > 0.1 && silent < heard / 10.0, "{heard} {silent}");
    }

    #[test]
    fn a_row_is_shown_when_it_is_heard() {
        let mut p = Player::new(AudioSink::silent(44_100), Default::default());
        let start = Instant::now();
        p.handle(Command::Play {
            music: music(&[(0, "A-4 01 ...")]),
            song: 0,
            position: 0,
            only: false,
        });
        // The first row is the third frame: 40 ms of sound before it.
        for _ in 0..FIRST_ROW {
            p.frame();
        }
        p.show(start + Duration::from_millis(30));
        assert_eq!(p.status.lock().unwrap().current, None);
        p.show(Instant::now() + Duration::from_millis(45));
        assert_eq!(p.status.lock().unwrap().current, Some((0, 0)));
    }

    #[test]
    fn the_thread_plays_and_stops() {
        let sink = AudioSink::silent(44_100);
        let playback = Playback::start(sink.clone(), || {});
        let wait = |f: &dyn Fn(&Status) -> bool| {
            for _ in 0..2000 {
                if f(&playback.status()) {
                    return;
                }
                // The sound card. It must not take everything: a busy computer
                // would never get ahead of it, and nothing would be shown.
                let look = Duration::from_millis(5);
                sink.play(look);
                std::thread::sleep(look);
            }
            panic!("{:?}", playback.status());
        };
        let mut tune = music(&[(0, "A-4 01 ...")]);
        tune.songs[0].order = vec![[0, 1, 2], [0, 1, 2]];
        playback.play(&tune, 0, 1, true);
        // The position is repeated. A busy computer may skip some rows.
        wait(&|s| matches!(s.current, Some((1, 4..))));
        wait(&|s| matches!(s.current, Some((1, ..4))));
        playback.stop();
        wait(&|s| !s.playing && s.current.is_none());
        // The note is short: on a busy computer it may end between two looks,
        // so it is played again.
        let looks = std::cell::Cell::new(0);
        wait(&|s| {
            if looks.replace(looks.get() + 1) % 50 == 0 {
                playback.try_note(&tune, 1, 57);
            }
            s.levels[0] > 0
        });
        assert!(!playback.status().playing);
        wait(&|s| s.levels[0] == 0);
    }

    #[test]
    fn songs_start_and_loop_on_their_own_positions() {
        let mut tune = music(&[(0, "C-4 01 ...")]);
        tune.ensure_pattern(3);
        tune.patterns[3][0] = Row::parse("E-4 02 ...").unwrap();
        let mut second = tune.songs[0].clone();
        (second.order, second.loop_position, second.speed) =
            (vec![[3, 1, 2], [3, 1, 1], [3, 2, 2]], 2, 3);
        tune.songs.push(second);
        let image = tune.image(BIN_ADDRESS).unwrap();
        assert_eq!(image.song(1), Some((1, 4, 3)));
        let mut m = Machine::new(image, 1, 0, Sid::new(SidModel::Mos6581), VideoStandard::Pal);
        frames(&mut m, FIRST_ROW);
        assert_eq!(m.current, Some((0, 0)));
        assert_eq!(m.bus.sid.voice_view(0).freq, 5613, "E-4 of song 1");
        let mut rows = Vec::new();
        for _ in 0..8 * 3 * 5 {
            m.frame();
            rows.extend(m.current);
        }
        rows.dedup();
        let starts: Vec<usize> = rows.iter().filter(|r| r.1 == 0).map(|r| r.0).collect();
        assert_eq!(
            starts[..4],
            [0, 1, 2, 2],
            "speed 3, loop on its last position"
        );
        assert!(starts[4..].iter().all(|p| *p == 2));

        // Init with A = song, as a program calls it.
        let mut m = machine(&tune);
        m.call(BIN_ADDRESS, 1, 0);
        assert_eq!(
            (m.var("pos"), m.var("end_pos"), m.var("loop_pos")),
            (0, 4, 3)
        );
        assert_eq!(m.var("row_frames"), 3);

        // A position added to the first song while the second plays.
        let mut m = Machine::new(
            tune.image(BIN_ADDRESS).unwrap(),
            1,
            1,
            Sid::new(SidModel::Mos6581),
            VideoStandard::Pal,
        );
        frames(&mut m, FIRST_ROW + 3);
        assert_eq!(m.current, Some((1, 1)));
        let mut longer = tune.clone();
        longer.songs[0].order.push([0, 1, 2]);
        m.replace(longer.image(BIN_ADDRESS).unwrap());
        assert_eq!((m.var("pos"), m.var("end_pos")), (3, 5));
        frames(&mut m, 3);
        assert_eq!(m.current, Some((1, 2)));
    }

    #[test]
    fn effects_play_on_voice_3_and_give_it_back() {
        let mut tune = music(&[]);
        for r in [0, 2, 4, 6] {
            tune.patterns[2][r] = Row::parse("C-3 01 ...").unwrap();
        }
        tune.effects.push(SoundEffect {
            name: "shot".into(),
            instrument: 2,
            note: 60,
            length: 4,
        });
        let mut m = machine(&tune);
        frames(&mut m, FIRST_ROW);
        let c3 = m.bus.sid.voice_view(2).freq;
        m.call(BIN_ADDRESS + 6, 0, 0);
        m.frame();
        let v = m.bus.sid.voice_view(2);
        assert_eq!((v.freq, v.control), (8910, 0x41), "C-5 of the effect");
        // The note of the music at row 2 is not heard.
        frames(&mut m, 3);
        assert_eq!(
            m.bus.sid.voice_view(2).control & 1,
            0,
            "released after 4 frames"
        );
        assert_ne!(m.bus.sid.voice_view(2).freq, c3);
        // At row 4, the music is heard again.
        while m.current != Some((0, 4)) {
            m.frame();
        }
        let v = m.bus.sid.voice_view(2);
        assert_eq!((v.freq, v.control), (c3, 0x41));
        let offset = m.image().address_of("offset") as usize;
        assert_eq!(m.bus.ram[offset + 2], 14, "voice 3 written again");
    }

    #[test]
    fn held_notes_on_three_voices() {
        let mut p = Player::new(AudioSink::silent(44_100), Default::default());
        let tune = music(&[(0, "C-4 01 ...")]);
        for (voice, note) in [(0, 48), (1, 52), (2, 55)] {
            p.handle(Command::NoteOn {
                music: tune.clone(),
                voice,
                instrument: 1,
                note,
                frames: None,
            });
        }
        for _ in 0..3 {
            p.frame();
        }
        let m = p.machine.as_ref().unwrap();
        let gates: Vec<u8> = (0..3)
            .map(|v| m.bus.sid.voice_view(v).control & 1)
            .collect();
        assert_eq!(gates, [1, 1, 1]);
        assert!(!p.status.lock().unwrap().playing);
        p.handle(Command::NoteOff(1));
        p.frame();
        let m = p.machine.as_ref().unwrap();
        assert_eq!(m.bus.sid.voice_view(1).control & 1, 0, "released");
        assert_eq!(m.bus.sid.voice_view(0).control & 1, 1, "still held");
        // Held, the sound goes on; released, it ends after a while.
        for _ in 0..TRY_FRAMES * 2 {
            p.frame();
        }
        assert!(p.machine.is_some());
        p.handle(Command::NoteOff(0));
        p.handle(Command::NoteOff(2));
        for _ in 0..TRY_FRAMES {
            p.frame();
        }
        assert!(p.machine.is_none());
    }

    #[test]
    fn a_sid_file_plays_its_songs() {
        let mut tune = music(&[(0, "A-4 01 ...")]);
        let mut second = tune.songs[0].clone();
        second.order = vec![[1, 0, 2]];
        tune.songs.push(second);
        let (bytes, _) = tune.to_sid(SidModel::Mos6581).unwrap();
        let file = SidTune::parse(&bytes).unwrap();
        for (song, voice) in [(0, 0), (1, 1)] {
            let mut m = Machine::tune(&file, song, Sid::new(SidModel::Mos6581), VideoStandard::Pal);
            frames(&mut m, FIRST_ROW);
            assert_eq!(m.bus.sid.voice_view(voice).freq, A4, "song {song}");
        }
    }
}
