//! Rewind history and quick slots of the emulator thread (decision 0014).
//!
//! While the machine runs, a snapshot is kept every [`STEP_SECONDS`] of C64
//! time for the last [`SECONDS`]. Going back loads one of them; the ones
//! after it are the future and are dropped.

use std::collections::VecDeque;

use c64_i18n::tr;
use std::time::SystemTime;

/// Length of the history, in seconds of C64 time.
pub const SECONDS: f64 = 10.0;
/// Time between two snapshots of the history, in seconds of C64 time.
pub const STEP_SECONDS: f64 = 0.2;
/// Number of quick slots (0 to 9).
pub const SLOTS: usize = 10;

/// Snapshots of the last seconds, oldest first.
#[derive(Default)]
pub struct History {
    states: VecDeque<(u64, Vec<u8>)>,
}

impl History {
    fn capacity() -> usize {
        (SECONDS / STEP_SECONDS).round() as usize
    }

    /// A snapshot should be taken at `cycles` (`step`: cycles between two).
    pub fn due(&self, cycles: u64, step: u64) -> bool {
        self.states
            .back()
            .is_none_or(|(at, _)| cycles >= at + step || cycles < *at)
    }

    pub fn push(&mut self, cycles: u64, state: Vec<u8>) {
        if self.states.len() == Self::capacity() {
            self.states.pop_front();
        }
        self.states.push_back((cycles, state));
    }

    pub fn clear(&mut self) {
        self.states.clear();
    }

    /// Cycles covered, from the oldest snapshot to `now`.
    pub fn span(&self, now: u64) -> u64 {
        self.states
            .front()
            .map_or(0, |(at, _)| now.saturating_sub(*at))
    }

    /// Goes back to the last snapshot taken at or before `target` (the
    /// oldest one if all are later). The later ones are dropped; the one
    /// returned is kept, to go back further from there.
    pub fn back_to(&mut self, target: u64) -> Option<(u64, &[u8])> {
        while self.states.len() > 1 && self.states.back().is_some_and(|(at, _)| *at > target) {
            self.states.pop_back();
        }
        self.states.back().map(|(at, s)| (*at, s.as_slice()))
    }
}

/// A quick slot.
pub struct Slot {
    pub state: Vec<u8>,
    pub info: SlotInfo,
}

/// What the interface knows about a quick slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotInfo {
    /// C64 cycle at which it was taken.
    pub cycles: u64,
    pub taken: SystemTime,
}

/// How long ago a snapshot was taken, for the interface.
pub fn age(taken: SystemTime) -> String {
    let s = taken.elapsed().map_or(0, |d| d.as_secs());
    match s {
        0..60 => tr!("{n} s ago", n = s),
        60..3600 => tr!("{n} min ago", n = s / 60),
        3600..86_400 => tr!("{n} h ago", n = s / 3600),
        _ => tr!("{n} days ago", n = s / 86_400),
    }
}

/// File name of quick slot `n` in the project's snapshot folder.
pub fn slot_file(n: usize) -> String {
    format!("slot-{n}.{}", crate::emu_ui::SNAPSHOT_EXT)
}

/// Writes a picture of the screen (C64 colour indexes, `width` pixels a
/// row) at half size as a PNG file: the thumbnail of a snapshot.
pub fn write_thumbnail(
    path: &std::path::Path,
    frame: &[u8],
    width: usize,
    palette: &[[u8; 3]],
) -> Result<(), String> {
    // 16 colours on a C64 or C128, 128 on a TED machine.
    let mask = (palette.len() - 1) as u8;
    let height = frame.len() / width.max(1);
    let (w, h) = (width / 2, height / 2);
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        let row = &frame[y * 2 * width..];
        pixels.extend((0..w).map(|x| row[x * 2] & mask));
    }
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_palette(palette.concat());
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&pixels).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_keeps_the_last_seconds() {
        let mut h = History::default();
        let n = History::capacity() as u64;
        for i in 0..n + 5 {
            assert!(h.due(i * 100, 100));
            h.push(i * 100, vec![i as u8]);
            assert!(!h.due(i * 100 + 50, 100));
        }
        assert_eq!(h.states.len(), n as usize);
        assert_eq!(h.span((n + 5) * 100), n * 100);
    }

    #[test]
    fn going_back_drops_the_future() {
        let mut h = History::default();
        for i in 0..5u64 {
            h.push(i * 100, vec![i as u8]);
        }
        // One step back from cycle 450: the snapshot of cycle 400.
        assert_eq!(h.back_to(449).map(|(c, s)| (c, s[0])), Some((400, 4)));
        // Again from there: 300, and 400 is gone.
        assert_eq!(h.back_to(399).map(|(c, s)| (c, s[0])), Some((300, 3)));
        assert_eq!(h.states.len(), 4);
        // Further than the oldest: the oldest.
        assert_eq!(h.back_to(0).map(|(c, _)| c), Some(0));
        assert_eq!(h.back_to(0).map(|(c, _)| c), Some(0));
        assert_eq!(h.states.len(), 1);
    }
}
