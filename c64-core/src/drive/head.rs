//! Head and mechanics shared by the 1541 and the 1551: the stepper motor,
//! the disk turning under the head bit by bit, SYNC, bytes read and written
//! (decision 0018). The drives differ only in where these signals reach
//! their processor.

use super::Change;
use super::disk::{Disk, MAX_HALFTRACK, MIN_HALFTRACK};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Head {
    pub halftrack: u8,
    /// Stepper motor phase last driven.
    pub phase: u8,
    /// Bit under the head.
    pub position: usize,
    /// Quarter microseconds since that bit arrived.
    pub bit_clock: u32,
    /// Last ten bits read (or written).
    pub shift: u16,
    /// Bits since the last byte boundary (held at 0 during a sync).
    pub bit_count: u8,
    /// Byte being written, MSB first, loaded at each byte boundary (in
    /// read mode too, as the 74LS165 of the drives does).
    pub write_shift: u8,
    /// 0 bits read in a row: past three, the drive reads noise.
    pub zeros: u8,
    /// State of the noise generator (xorshift).
    pub noise: u32,
    pub sync: bool,
}

impl Head {
    pub fn new(noise: u32) -> Self {
        Self {
            halftrack: 36,
            phase: 0,
            position: 0,
            bit_clock: 0,
            shift: 0,
            bit_count: 0,
            write_shift: 0,
            zeros: 0,
            noise,
            sync: false,
        }
    }

    /// The disk turns for `quarters` quarter microseconds (at most one bit
    /// cell): one bit passes under the head every 16 - `zone` quarters, the
    /// speed zone being chosen by the DOS, so eight bits take 26 to 32 µs.
    /// While `writing`, the bits of `write_shift` go onto the disk (unless
    /// it is protected); `next_write` is the byte loaded at the next byte
    /// boundary. Returns the byte read when a byte boundary passes.
    pub fn turn(
        &mut self,
        disk: &mut Disk,
        quarters: u32,
        zone: u8,
        writing: bool,
        next_write: u8,
        record: Option<&mut Vec<Change>>,
    ) -> Option<u8> {
        let cell = 16 - u32::from(zone & 3);
        self.bit_clock += quarters;
        if self.bit_clock < cell {
            return None;
        }
        self.bit_clock -= cell;
        let protected = disk.write_protected;
        let halftrack = self.halftrack;
        let Some(track) = disk.track_mut(halftrack) else {
            // Between two tracks, or beyond the last one: no signal, but
            // the disk goes on turning.
            self.position = (self.position + 1) % disk.bits_at(halftrack);
            self.sync = false;
            return None;
        };
        self.position = (self.position + 1) % track.bits;
        let bit = if writing {
            let bit = self.write_shift & 0x80 != 0;
            self.write_shift <<= 1;
            if !protected {
                let (at, old) = track.set_bit(self.position, bit);
                if let Some(changes) = record {
                    changes.push(Change::Track(halftrack, at, old));
                }
                disk.modified = true;
            }
            bit
        } else if track.bit(self.position) {
            self.zeros = 0;
            true
        } else {
            // No flux change for too long: the amplifier turns noise into
            // random bits.
            self.zeros = self.zeros.saturating_add(1);
            if self.zeros > 3 {
                self.noise ^= self.noise << 13;
                self.noise ^= self.noise >> 17;
                self.noise ^= self.noise << 5;
                let bit = self.noise & 1 != 0;
                if bit {
                    self.zeros = 0;
                }
                bit
            } else {
                false
            }
        };
        self.shift = (self.shift << 1 | u16::from(bit)) & 0x3ff;
        // Ten 1 bits in a row: SYNC, which holds the bit counter.
        self.sync = !writing && self.shift == 0x3ff;
        if self.sync {
            self.bit_count = 0;
            return None;
        }
        self.bit_count += 1;
        if self.bit_count < 8 {
            return None;
        }
        self.bit_count = 0;
        self.write_shift = next_write;
        Some(self.shift as u8)
    }

    /// The stepper motor moves the head by half a track when its phase
    /// goes to the next or the previous one; the angle is kept.
    pub fn step_to(&mut self, phase: u8, disk: Option<&Disk>) {
        let phase = phase & 3;
        let old = self.halftrack;
        if phase == (self.phase + 1) & 3 && self.halftrack < MAX_HALFTRACK {
            self.halftrack += 1;
        } else if phase == (self.phase + 3) & 3 && self.halftrack > MIN_HALFTRACK {
            self.halftrack -= 1;
        }
        self.phase = phase;
        if old != self.halftrack
            && let Some(disk) = disk
        {
            let (from, to) = (disk.bits_at(old), disk.bits_at(self.halftrack));
            self.position = (self.position as u64 * to as u64 / from as u64) as usize;
        }
    }
}
