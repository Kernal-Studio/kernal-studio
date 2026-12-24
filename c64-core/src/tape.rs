//! Datasette (1530/C2N) and tapes.
//!
//! A tape is a list of pulses: the time, in C64 cycles, between two falling
//! edges of the read signal. The datasette plays them while its PLAY key is
//! down and the C64 drives the motor (port $01 bit 5 at 0). Each pulse ends
//! with a falling edge on the FLAG pin of CIA 1. The key sense is port $01
//! bit 4 (0 = a key is down). While RECORD is down, the periods of the write
//! signal (port $01 bit 3) replace what follows on the tape.
//!
//! Formats: TAP (versions 0 and 1, C64 pulses; version 2, half-waves of the
//! C16 and Plus/4), and tapes encoded here in the KERNAL format from PRG
//! files (see [`Tape::from_programs`]), used for T64 archives.
//!
//! A [`Tape`] counts its pulses in cycles of a PAL C64. A TAP file made on
//! another clock (an NTSC machine, byte 14 of its header, or a C16, byte 13)
//! is converted when read, and the datasette of another machine converts
//! each pulse to its own cycles: the tape plays at the same speed on all.
//!
//! On the C16 and Plus/4 (1531 datasette, decision 0022) the read line is a
//! level on port bit 4 that changes at the end of each pulse; a TAP
//! version 2 holds half-waves, the time between two changes, and the write
//! line (port bit 1) is recorded the same way.

use c64_i18n::tr;

/// Length given to a TAP version 0 overflow byte (a pause of unknown length).
const OVERFLOW_CYCLES: u32 = 20_000;

/// Signature of a TAP file.
const TAP_MAGIC: &[u8; 12] = b"C64-TAPE-RAW";

/// Signature of a TAP file made for the C16 and Plus/4.
const C16_TAP_MAGIC: &[u8; 12] = b"C16-TAPE-RAW";

/// Clock of the pulses of a C16 TAP (single clock of the TED), PAL and
/// NTSC; byte 13 of the header (platform) is 2.
const C16_PAL_HZ: u64 = 886_724;
const C16_NTSC_HZ: u64 = 894_886;
const C16_PLATFORM: u8 = 2;

const PAL_HZ: u64 = crate::Timing::PAL.clock_hz as u64;
const NTSC_HZ: u64 = crate::Timing::NTSC.clock_hz as u64;

/// A length in cycles of a machine clocked at `from` Hz, in cycles of one
/// clocked at `to` Hz (rounded, at least 1).
fn convert(cycles: u32, from: u64, to: u64) -> u32 {
    ((u64::from(cycles) * to + from / 2) / from).clamp(1, u64::from(u32::MAX)) as u32
}

#[derive(Clone, Default, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Tape {
    /// Pulse lengths in cycles of a PAL machine.
    pub pulses: Vec<u32>,
    /// Changed by a recording since it was loaded or saved.
    pub modified: bool,
    /// Pulses are half-waves (TAP version 2, C16 and Plus/4). Saved apart in
    /// snapshots.
    #[serde(skip)]
    pub half_waves: bool,
}

impl Tape {
    /// Reads a TAP file (versions 0 to 2).
    pub fn from_tap(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 20 || (&bytes[..12] != TAP_MAGIC && &bytes[..12] != C16_TAP_MAGIC) {
            return Err(tr!("Not a TAP tape image.").into());
        }
        let version = bytes[12];
        if version > 2 {
            return Err(tr!(
                "TAP version {version} is not supported.",
                version = version
            ));
        }
        let declared = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]) as usize;
        let data = &bytes[20..];
        // The declared length is often wrong: never beyond the data present,
        // and 0 means all of it.
        let data = match declared {
            0 => data,
            n => &data[..n.min(data.len())],
        };
        // Byte 13: machine that made the tape; byte 14: its video standard.
        let ntsc = bytes[14] == 1;
        let clock = match (bytes[13] == C16_PLATFORM, ntsc) {
            (true, false) => C16_PAL_HZ,
            (true, true) => C16_NTSC_HZ,
            (false, false) => PAL_HZ,
            (false, true) => NTSC_HZ,
        };
        let mut pulses = Vec::with_capacity(data.len());
        let mut i = 0;
        while i < data.len() {
            let b = data[i];
            i += 1;
            if b != 0 {
                pulses.push(u32::from(b) * 8);
            } else if version == 0 {
                pulses.push(OVERFLOW_CYCLES);
            } else if let Some(n) = data.get(i..i + 3) {
                pulses.push(u32::from_le_bytes([n[0], n[1], n[2], 0]).max(8));
                i += 3;
            } else {
                break;
            }
        }
        if clock != PAL_HZ {
            for p in &mut pulses {
                *p = convert(*p, clock, PAL_HZ);
            }
        }
        Ok(Self {
            pulses,
            modified: false,
            half_waves: version == 2,
        })
    }

    /// TAP file, version 1, or version 2 for a tape of half-waves (C16,
    /// PAL). Pulses too long or too short for one byte are written exactly.
    pub fn to_tap(&self) -> Vec<u8> {
        let mut data = Vec::with_capacity(self.pulses.len());
        for &p in &self.pulses {
            let p = if self.half_waves {
                convert(p, PAL_HZ, C16_PAL_HZ)
            } else {
                p
            };
            let short = (p + 4) / 8;
            if (1..=255).contains(&short) {
                data.push(short as u8);
            } else {
                data.push(0);
                data.extend_from_slice(&p.min(0xff_ffff).to_le_bytes()[..3]);
            }
        }
        let mut out = if self.half_waves {
            let mut out = C16_TAP_MAGIC.to_vec();
            out.extend_from_slice(&[2, C16_PLATFORM, 0, 0]);
            out
        } else {
            let mut out = TAP_MAGIC.to_vec();
            out.extend_from_slice(&[1, 0, 0, 0]);
            out
        };
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend(data);
        out
    }

    /// Total length, in cycles.
    pub fn length(&self) -> u64 {
        self.pulses.iter().map(|&p| u64::from(p)).sum()
    }

    /// Tape written by the KERNAL SAVE: for each PRG (name as PETSCII), a
    /// header block and a data block, each recorded twice. Returns the tape
    /// and the index of the first pulse of each file.
    pub fn from_programs(programs: &[(&[u8], &[u8])]) -> (Self, Vec<usize>) {
        Self::encode(programs, &C64_ENCODING, crate::BASIC_START)
    }

    /// [`Self::from_programs`] for the KERNAL of the C16 and Plus/4: the same
    /// blocks, with other pulses, each made of two half-waves.
    pub fn from_ted_programs(programs: &[(&[u8], &[u8])]) -> (Self, Vec<usize>) {
        Self::encode(programs, &TED_ENCODING, TED_BASIC_START)
    }

    fn encode(
        programs: &[(&[u8], &[u8])],
        encoding: &'static Encoding,
        basic_start: u16,
    ) -> (Self, Vec<usize>) {
        let mut w = Writer {
            pulses: Vec::new(),
            encoding,
        };
        let mut starts = Vec::new();
        for (i, (name, prg)) in programs.iter().enumerate() {
            starts.push(w.pulses.len());
            if prg.len() < 2 {
                continue;
            }
            let start = u16::from_le_bytes([prg[0], prg[1]]);
            let end = start.wrapping_add((prg.len() - 2) as u16);
            let mut header = vec![0x20u8; 192];
            // 1: relocatable (BASIC), 3: loaded where it was saved.
            header[0] = if start == basic_start { 1 } else { 3 };
            header[1..3].copy_from_slice(&start.to_le_bytes());
            header[3..5].copy_from_slice(&end.to_le_bytes());
            let n = name.len().min(16);
            header[5..5 + n].copy_from_slice(&name[..n]);
            // On a C64, the first header has a 10-second leader, the KERNAL
            // gives the others 2 seconds.
            let leader = if i == 0 {
                encoding.first_leader
            } else {
                encoding.leader
            };
            w.block(&header, leader);
            w.block(&prg[2..], encoding.leader);
            // Tapes made here are PAL tapes (TAP header: video standard 0).
            w.silence(crate::Timing::PAL.clock_hz / 2);
        }
        (
            Self {
                pulses: w.pulses,
                modified: false,
                half_waves: encoding.half_waves,
            },
            starts,
        )
    }
}

/// Encoder of the KERNAL tape format.
struct Writer {
    pulses: Vec<u32>,
    encoding: &'static Encoding,
}

/// What differs between the tapes of two KERNALs.
struct Encoding {
    /// Short, medium and long pulses, or the halves of them.
    short: u32,
    medium: u32,
    long: u32,
    half_waves: bool,
    /// Short pulses before the first block, before the others, between the
    /// two copies of a block and after them.
    first_leader: usize,
    leader: usize,
    between: usize,
    after: usize,
}

/// Pulses written by the KERNAL of the C64 (TAP values × 8).
const C64_ENCODING: Encoding = Encoding {
    short: 0x30 * 8,
    medium: 0x42 * 8,
    long: 0x56 * 8,
    half_waves: false,
    first_leader: 0x6a00,
    leader: 0x1a00,
    between: 79,
    after: 78,
};

/// Measured on a tape saved by the KERNAL of the Plus/4 (decision 0019).
const TED_ENCODING: Encoding = Encoding {
    short: 30 * 8,
    medium: 476,
    long: 945,
    half_waves: true,
    first_leader: 0x4000,
    leader: 0x4000,
    between: 436,
    after: 194,
};

/// Start of the BASIC programs of the C16 and Plus/4.
const TED_BASIC_START: u16 = 0x1001;

impl Writer {
    fn pulse(&mut self, length: u32) {
        self.pulses.push(length);
        if self.encoding.half_waves {
            self.pulses.push(length);
        }
    }

    fn shorts(&mut self, count: usize) {
        for _ in 0..count {
            self.pulse(self.encoding.short);
        }
    }

    fn byte(&mut self, value: u8) {
        // Byte marker, 8 bits from bit 0, odd parity bit.
        self.pulse(self.encoding.long);
        self.pulse(self.encoding.medium);
        let mut parity = 1;
        for bit in 0..8 {
            let one = value >> bit & 1;
            parity ^= one;
            self.bit(one);
        }
        self.bit(parity);
    }

    fn bit(&mut self, one: u8) {
        if one == 1 {
            self.pulse(self.encoding.medium);
            self.pulse(self.encoding.short);
        } else {
            self.pulse(self.encoding.short);
            self.pulse(self.encoding.medium);
        }
    }

    /// Leader, then the data twice: countdown $89-$81 then $09-$01, data,
    /// XOR checksum, end marker; short pulses between the two copies and
    /// after.
    fn block(&mut self, data: &[u8], leader: usize) {
        self.shorts(leader);
        let checksum = data.iter().fold(0, |c, &b| c ^ b);
        for repeat in [0x80u8, 0x00] {
            for n in (1..=9u8).rev() {
                self.byte(repeat | n);
            }
            for &b in data {
                self.byte(b);
            }
            self.byte(checksum);
            self.pulse(self.encoding.long);
            self.pulse(self.encoding.short);
            self.shorts(if repeat == 0x80 {
                self.encoding.between
            } else {
                self.encoding.after
            });
        }
    }

    fn silence(&mut self, cycles: u32) {
        if self.encoding.half_waves {
            // Two halves too, to keep the polarity.
            self.pulse(cycles / 2);
        } else {
            self.pulse(cycles);
        }
    }
}

/// What the interface shows of the datasette.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct DatasetteView {
    pub has_tape: bool,
    pub playing: bool,
    pub recording: bool,
    pub motor: bool,
    /// FAST FORWARD or REWIND is down.
    pub winding: Option<Wind>,
    /// Position and length, in seconds.
    pub position: f32,
    pub length: f32,
    pub modified: bool,
}

/// The datasette on the cassette port.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Datasette {
    tape: Option<Tape>,
    /// Next pulse to play, or to write.
    position: usize,
    /// Cycles left in the pulse being played.
    remaining: u32,
    /// Cycles from the start of the tape to the current pulse.
    elapsed: u64,
    length: u64,
    playing: bool,
    recording: bool,
    motor: bool,
    /// Write signal on the previous cycle, and cycles since its last rising
    /// edge (`None`: no edge since RECORD).
    write_level: bool,
    since_edge: Option<u32>,
    /// Clock of the machine, when it is not a PAL C64 (0): pulses are
    /// converted to its cycles (a host setting that follows the machine,
    /// not saved).
    #[serde(skip)]
    clock_hz: u64,
    /// The machine is a C16 or Plus/4: what it records are half-waves.
    #[serde(skip)]
    ted: bool,
    /// Motor asked by the C64, the change still on its way, and fast
    /// winding (saved apart in snapshots).
    #[serde(skip)]
    transport: Transport,
}

/// What moves the tape besides PLAY. The motor follows port $01 bit 5 only
/// `MOTOR_DELAY` cycles later, when it starts as when it stops (measured in
/// VICE: `tape/tape_motor.asm`, decision 0019).
#[derive(Clone, Copy, Default, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Transport {
    /// Motor asked by the port.
    pub wanted: bool,
    /// Cycles before the tape follows it (0: it does).
    pub countdown: u32,
    /// FAST FORWARD or REWIND is down.
    pub winding: Option<Wind>,
}

/// Fast winding of the tape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Wind {
    Forward,
    Back,
}

/// Fast forward and rewind move the tape this many times faster than PLAY
/// (a side of a C60 cassette, 30 minutes, in about a minute and a half; an
/// estimate of a C2N, not compared with VICE). The head reads nothing
/// meanwhile.
pub const WIND_SPEED: u32 = 20;

/// Cycles between a change of the motor line and the tape starting or
/// stopping.
pub const MOTOR_DELAY: u32 = 32_000;

/// When the tape starts again, the pulse cut by the stop is not resumed:
/// the next falling edge comes this many cycles later.
pub const RESTART_PULSE: u32 = 1;

impl Datasette {
    /// Puts a tape in (`None`: takes it out), at its start, keys up; returns
    /// the one taken out.
    pub fn insert(&mut self, tape: Option<Tape>) -> Option<Tape> {
        let old = std::mem::replace(&mut self.tape, tape);
        self.length = self.tape.as_ref().map_or(0, Tape::length);
        self.stop();
        self.rewind();
        old
    }

    /// Video standard of a C64: the tape plays at the same speed on both.
    pub fn set_video_standard(&mut self, standard: crate::VideoStandard) {
        self.set_clock_hz(match standard {
            crate::VideoStandard::Pal => PAL_HZ,
            crate::VideoStandard::Ntsc => NTSC_HZ,
        });
        self.ted = false;
    }

    /// Is the tape made of half-waves? (for snapshots)
    pub(crate) fn tape_half_waves(&self) -> bool {
        self.tape.as_ref().is_some_and(|t| t.half_waves)
    }

    pub(crate) fn set_tape_half_waves(&mut self, half_waves: bool) {
        if let Some(tape) = &mut self.tape {
            tape.half_waves = half_waves;
        }
    }

    /// After a snapshot load: the clock of `host`, the datasette of the
    /// machine as it now is. The saved counts are already in cycles of
    /// that machine: nothing is converted.
    pub(crate) fn take_clock_of(&mut self, host: &Datasette) {
        self.clock_hz = host.clock_hz;
        self.ted = host.ted;
    }

    /// The datasette of a C16 or Plus/4, whose clock (the TED's double
    /// clock) is `clock_hz`.
    pub fn set_ted_clock(&mut self, clock_hz: u64) {
        self.set_clock_hz(clock_hz);
        self.ted = true;
    }

    fn set_clock_hz(&mut self, hz: u64) {
        let hz = if hz == PAL_HZ { 0 } else { hz };
        if hz != self.clock_hz {
            let (from, to) = (self.hz(), if hz == 0 { PAL_HZ } else { hz });
            self.remaining = convert(self.remaining, from, to);
            self.clock_hz = hz;
        }
    }

    /// Clock of the machine.
    fn hz(&self) -> u64 {
        if self.clock_hz == 0 {
            PAL_HZ
        } else {
            self.clock_hz
        }
    }

    /// Length of a pulse of the tape in cycles of the machine.
    fn machine_cycles(&self, pulse: u32) -> u32 {
        if self.clock_hz == 0 {
            pulse
        } else {
            convert(pulse, PAL_HZ, self.clock_hz)
        }
    }

    pub fn tape(&self) -> Option<&Tape> {
        self.tape.as_ref()
    }

    pub fn tape_mut(&mut self) -> Option<&mut Tape> {
        self.tape.as_mut()
    }

    /// PLAY key (with RECORD: recording).
    pub fn play(&mut self, record: bool) {
        if self.tape.is_none() {
            return;
        }
        self.transport.winding = None;
        self.playing = true;
        self.recording = record;
        // The tape of a TED machine starts with the time before the first edge,
        // so that the polarity is kept.
        self.since_edge = (self.ted && record).then_some(0);
    }

    /// STOP key: all keys up.
    pub fn stop(&mut self) {
        self.playing = false;
        self.recording = false;
        self.transport.winding = None;
    }

    /// FAST FORWARD or REWIND key: the tape winds while the C64 runs the
    /// motor (the KERNAL does at the BASIC prompt), up to its end or its
    /// start.
    pub fn press_wind(&mut self, wind: Wind) {
        if self.tape.is_none() {
            return;
        }
        self.stop();
        self.transport.winding = Some(wind);
    }

    /// One cycle of fast winding.
    fn wind(&mut self, wind: Wind) {
        let hz = self.clock_hz;
        let Some(tape) = &self.tape else { return };
        let length = |i: usize| -> u32 {
            let p = tape.pulses[i];
            if hz == 0 { p } else { convert(p, PAL_HZ, hz) }
        };
        match wind {
            Wind::Forward => {
                let mut step = WIND_SPEED;
                while step > 0 {
                    if self.position >= tape.pulses.len() {
                        self.transport.winding = None;
                        return;
                    }
                    if self.remaining > step {
                        self.remaining -= step;
                        return;
                    }
                    step -= self.remaining;
                    self.elapsed += u64::from(tape.pulses[self.position]);
                    self.position += 1;
                    self.remaining = match self.position < tape.pulses.len() {
                        true => length(self.position).max(1),
                        false => 0,
                    };
                }
            }
            Wind::Back => {
                let mut step = WIND_SPEED;
                while step > 0 {
                    // Cycles of the current pulse already behind the head.
                    let full = match self.position < tape.pulses.len() {
                        true => length(self.position).max(1),
                        false => 0,
                    };
                    let behind = full - self.remaining.min(full);
                    if behind >= step {
                        self.remaining += step;
                        return;
                    }
                    step -= behind;
                    if self.position == 0 {
                        self.remaining = full;
                        self.transport.winding = None;
                        return;
                    }
                    self.position -= 1;
                    self.elapsed -= u64::from(tape.pulses[self.position]);
                    self.remaining = 0;
                }
            }
        }
    }

    /// Back to the start of the tape (keys up).
    pub fn rewind(&mut self) {
        self.stop();
        self.seek(0);
    }

    /// Winds the tape to this pulse.
    pub fn seek(&mut self, pulse: usize) {
        let Some(tape) = &self.tape else {
            return;
        };
        let pulse = pulse.min(tape.pulses.len());
        self.position = pulse;
        self.elapsed = tape.pulses[..pulse].iter().map(|&p| u64::from(p)).sum();
        let next = tape.pulses.get(pulse).copied().unwrap_or(0);
        self.remaining = if next == 0 {
            0
        } else {
            self.machine_cycles(next)
        };
    }

    /// Key sense, port $01 bit 4: a key is down.
    pub fn sense(&self) -> bool {
        self.playing || self.transport.winding.is_some()
    }

    pub fn view(&self) -> DatasetteView {
        // TAP pulses are counted in cycles of a PAL machine.
        let hz = crate::Timing::PAL.clock_hz as f32;
        DatasetteView {
            has_tape: self.tape.is_some(),
            playing: self.playing,
            recording: self.recording,
            motor: self.motor,
            winding: self.transport.winding,
            position: self.elapsed as f32 / hz,
            length: self.length as f32 / hz,
            modified: self.tape.as_ref().is_some_and(|t| t.modified),
        }
    }

    /// Motor line and its delay, for snapshots.
    pub fn transport(&self) -> Transport {
        self.transport
    }

    pub fn set_transport(&mut self, delay: Transport) {
        self.transport = delay;
    }

    /// The tape is moving.
    pub fn running(&self) -> bool {
        self.motor && self.playing && self.tape.is_some()
    }

    /// Level of the read line of a TED machine: high after the first
    /// half-wave of the tape, low after the second, and so on, as in VICE.
    pub fn half_wave_level(&self) -> bool {
        self.position % 2 == 1
    }

    /// One cycle. `port`: levels on the processor port pins ($01), `ddr`:
    /// its directions. Returns `true` when a pulse ends (falling edge on
    /// FLAG).
    pub fn tick(&mut self, port: u8, ddr: u8) -> bool {
        // The motor runs when bit 5, an output, is at 0.
        self.tick_lines(ddr & 0x20 != 0 && port & 0x20 == 0, port & 0x08 != 0)
    }

    /// One cycle, with the motor line (`wanted`: the machine asks it to
    /// run) and the level of the write line. The motor follows after a
    /// delay. Returns `true` when a pulse ends.
    pub fn tick_lines(&mut self, wanted: bool, write: bool) -> bool {
        if wanted != self.transport.wanted {
            self.transport.wanted = wanted;
            self.transport.countdown = self.machine_cycles(MOTOR_DELAY);
        }
        if self.transport.countdown > 0 {
            self.transport.countdown -= 1;
            if self.transport.countdown == 0 {
                if wanted && !self.motor && self.remaining > 0 {
                    self.remaining = RESTART_PULSE;
                }
                self.motor = wanted;
            }
        }
        if let Some(wind) = self.transport.winding {
            if self.motor {
                self.wind(wind);
            }
            return false;
        }
        if !self.motor || !self.playing {
            return false;
        }
        let hz = self.clock_hz;
        let ted = self.ted;
        let Some(tape) = &mut self.tape else {
            return false;
        };
        if self.recording {
            let level = write;
            // A C64 records the periods between rising edges, a TED
            // machine the half-waves between any two edges.
            let edge = if ted {
                level != self.write_level
            } else {
                level && !self.write_level
            };
            self.write_level = level;
            if let Some(n) = &mut self.since_edge {
                *n = n.saturating_add(1);
            }
            if edge {
                if let Some(period) = self.since_edge {
                    let period = if hz == 0 {
                        period
                    } else {
                        convert(period, hz, PAL_HZ)
                    };
                    tape.half_waves = ted;
                    tape.pulses.truncate(self.position);
                    tape.pulses.push(period);
                    tape.modified = true;
                    self.position += 1;
                    self.elapsed += u64::from(period);
                    self.length = self.elapsed;
                }
                self.since_edge = Some(0);
            }
            return false;
        }
        if self.position >= tape.pulses.len() {
            return false;
        }
        self.remaining = self.remaining.saturating_sub(1);
        if self.remaining > 0 {
            return false;
        }
        self.elapsed += u64::from(tape.pulses[self.position]);
        self.position += 1;
        self.remaining = match tape.pulses.get(self.position) {
            Some(&p) if hz != 0 => convert(p, PAL_HZ, hz),
            Some(&p) => p,
            None => 0,
        };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tap_round_trip() {
        let tape = Tape {
            pulses: vec![0x30 * 8, 0x56 * 8, 100_000, 4],
            modified: false,
            half_waves: false,
        };
        let tap = tape.to_tap();
        assert_eq!(&tap[..12], TAP_MAGIC);
        let back = Tape::from_tap(&tap).unwrap();
        assert_eq!(back.pulses, [0x30 * 8, 0x56 * 8, 100_000, 8]);
    }

    #[test]
    fn tap_version_0_overflow_and_wrong_length() {
        let mut tap = TAP_MAGIC.to_vec();
        tap.extend([0, 0, 0, 0, 99, 0, 0, 0, 0x30, 0, 0x42]);
        let t = Tape::from_tap(&tap).unwrap();
        assert_eq!(t.pulses, [0x180, OVERFLOW_CYCLES, 0x210]);
        assert!(Tape::from_tap(b"C64-TAPE-RAX00000000").is_err());
    }

    #[test]
    fn kernal_encoding() {
        let (tape, starts) = Tape::from_programs(&[(b"A", &[0x01, 0x08, 0xaa])]);
        assert_eq!(starts, [0]);
        let leader = tape
            .pulses
            .iter()
            .take_while(|&&p| p == C64_ENCODING.short)
            .count();
        assert_eq!(leader, 0x6a00);
        // First byte after the leader: $89, from bit 0: 1,0,0,1,0,0,0,1;
        // parity: 1 XOR the three 1 bits = 0.
        let p = &tape.pulses[leader..leader + 20];
        assert_eq!(p[..2], [C64_ENCODING.long, C64_ENCODING.medium]);
        let bits: Vec<u8> = p[2..]
            .chunks(2)
            .map(|c| u8::from(c == [C64_ENCODING.medium, C64_ENCODING.short]))
            .collect();
        assert_eq!(bits, [1, 0, 0, 1, 0, 0, 0, 1, 0]);
    }

    /// The tape starts and stops `MOTOR_DELAY` cycles after the motor
    /// line; when it starts again, the pulse cut by the stop is not resumed.
    #[test]
    fn motor_takes_effect_after_a_delay() {
        let mut d = Datasette::default();
        d.insert(Some(Tape {
            pulses: vec![100; 2000],
            modified: false,
            half_waves: false,
        }));
        d.play(false);
        let (on, off) = ((0x00, 0x20), (0x20, 0x20));
        let edges = |d: &mut Datasette, (port, ddr): (u8, u8), cycles: u32| {
            (0..cycles).filter(|_| d.tick(port, ddr)).count()
        };
        // The tape starts on the last cycle of the delay: the pulse begins
        // there and ends on the next cycle.
        assert_eq!(edges(&mut d, on, MOTOR_DELAY), 1, "the first edge");
        assert_eq!(edges(&mut d, on, 1000), 10);
        assert_eq!(edges(&mut d, off, 1050), 10, "still running");
        assert_eq!(edges(&mut d, off, MOTOR_DELAY - 1050 + 10_000), 309);
        // The motor starts again: the cut pulse is not resumed, an edge
        // comes as the tape starts.
        assert_eq!(edges(&mut d, on, MOTOR_DELAY - 1), 0);
        assert!(d.tick(on.0, on.1));
        assert_eq!(edges(&mut d, on, 100), 1);
    }

    /// Fast forward and rewind move the tape `WIND_SPEED` times faster,
    /// with the motor on, reading nothing; they stop at the end and the
    /// start, and hold the key sense down meanwhile.
    #[test]
    fn fast_forward_and_rewind() {
        let mut d = running(Tape {
            pulses: vec![1000; 10],
            modified: false,
            half_waves: false,
        });
        let on = |d: &mut Datasette, cycles: u32| (0..cycles).filter(|_| d.tick(0, 0x20)).count();
        let cycles =
            |d: &Datasette| (d.view().position * crate::Timing::PAL.clock_hz as f32).round();
        d.press_wind(Wind::Forward);
        assert!(d.sense());
        assert_eq!(on(&mut d, 2500 / WIND_SPEED), 0, "no signal while winding");
        assert_eq!(cycles(&d), 2000.0);
        on(&mut d, 10_000);
        assert_eq!(d.view().winding, None, "stopped at the end");
        assert!(!d.sense());
        assert_eq!(cycles(&d), 10_000.0);
        d.press_wind(Wind::Back);
        on(&mut d, 3500 / WIND_SPEED);
        assert_eq!(cycles(&d), 6000.0);
        on(&mut d, 10_000);
        assert_eq!(d.view().winding, None, "stopped at the start");
        assert_eq!(d.view().position, 0.0);
        // Played from there: the first pulse whole.
        d.play(false);
        let edges: Vec<u32> = (1..2500).filter(|_| d.tick(0, 0x20)).collect();
        assert_eq!(edges.len(), 2);
    }

    /// A datasette whose motor is already running at full speed.
    fn running(tape: Tape) -> Datasette {
        let mut d = Datasette::default();
        d.insert(Some(tape));
        d.motor = true;
        d.transport = Transport {
            wanted: true,
            ..Default::default()
        };
        d
    }

    #[test]
    fn plays_only_with_motor_and_play() {
        let mut d = running(Tape {
            pulses: vec![3, 2],
            modified: false,
            half_waves: false,
        });
        let motor_on = (0x00, 0x20);
        assert!(!d.tick(motor_on.0, motor_on.1), "PLAY not pressed");
        d.play(false);
        assert!(d.sense());
        let flags: Vec<bool> = (0..6).map(|_| d.tick(motor_on.0, motor_on.1)).collect();
        assert_eq!(flags, [false, false, true, false, true, false]);
        assert_eq!(
            (d.view().position * crate::Timing::PAL.clock_hz as f32).round(),
            5.0
        );
    }

    #[test]
    fn records_write_periods() {
        let mut d = running(Tape::default());
        d.play(true);
        // Square wave of period 6, motor on (bit 5 = 0), bit 3 toggling.
        for c in 0..30 {
            let level = if c % 6 < 3 { 0x08 } else { 0 };
            d.tick(level, 0x28);
        }
        let tape = d.tape().unwrap();
        assert!(tape.modified);
        assert_eq!(tape.pulses, [6, 6, 6, 6]);
    }

    /// TAP version 2 (C16): half-waves counted at 886,724 Hz, kept as
    /// such when written back.
    #[test]
    fn c16_tap_holds_half_waves() {
        let mut tap = C16_TAP_MAGIC.to_vec();
        tap.extend([2, C16_PLATFORM, 0, 0, 3, 0, 0, 0, 27, 53, 107]);
        let tape = Tape::from_tap(&tap).unwrap();
        assert!(tape.half_waves);
        // 216 cycles at 886,724 Hz = 240 cycles of a PAL C64.
        assert_eq!(tape.pulses, [240, 471, 951]);
        assert_eq!(tape.to_tap(), tap);
    }

    /// On a TED machine each change of the write line ends a half-wave,
    /// counted at the machine's clock.
    #[test]
    fn ted_machine_records_half_waves() {
        let mut d = running(Tape::default());
        d.set_ted_clock(1_773_447);
        d.play(true);
        let mut level = false;
        for c in 0..1000 {
            if c % 432 == 0 {
                level = !level;
            }
            d.tick_lines(true, level);
        }
        let tape = d.tape().unwrap();
        assert!(tape.half_waves);
        // The time before the first edge, then 432 cycles at 1,773,447 Hz =
        // 240 PAL C64 cycles.
        assert_eq!(tape.pulses, [1, 240, 240]);
        assert_eq!(tape.to_tap()[20..], [0, 1, 0, 0, 27, 27]);
    }

    #[test]
    fn ntsc_tap_is_converted_to_pal_cycles() {
        let mut tap = Tape {
            pulses: vec![0x30 * 8, 100_000],
            modified: false,
            half_waves: false,
        }
        .to_tap();
        tap[14] = 1; // made on an NTSC machine
        let tape = Tape::from_tap(&tap).unwrap();
        // 384 NTSC cycles = 370 PAL cycles (same duration).
        assert_eq!(tape.pulses, [370, 96_335]);
    }

    #[test]
    fn tape_plays_at_the_same_speed_on_ntsc() {
        // Cycles until the end of each pulse, on a machine of each standard.
        let edges = |standard| {
            let mut d = running(Tape {
                pulses: vec![985, 9_852],
                modified: false,
                half_waves: false,
            });
            d.set_video_standard(standard);
            d.play(false);
            let mut out = Vec::new();
            for cycle in 1..20_000u32 {
                if d.tick(0x00, 0x20) {
                    out.push(cycle);
                }
            }
            out
        };
        assert_eq!(edges(crate::VideoStandard::Pal), [985, 985 + 9_852]);
        // The same durations at 1,022,730 Hz: 985 PAL cycles = 1,022.47
        // NTSC cycles, 9,852 = 10,226.8.
        assert_eq!(edges(crate::VideoStandard::Ntsc), [1_022, 1_022 + 10_227]);
    }
}
