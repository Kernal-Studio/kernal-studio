//! Timing of the machine: everything that depends on the video standard
//! (decision 0011). The CPU clock comes from the video crystal, so the
//! VIC-II model sets the clock, the line and frame lengths, the visible
//! window and the mains frequency of the TOD clocks.
//!
//! Code that needs one of these values asks the machine for its
//! [`Timing`] (`C64::timing`, `Memory::timing`, `Vic::timing`) instead of
//! using a constant, so that a second standard only adds a value here.

use crate::vic::bauer;

/// Video standard of the machine. In text formats (`c64.toml`, project
/// settings) it is `"pal"` or `"ntsc"`; snapshots store the variant number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VideoStandard {
    /// European machine: VIC-II 6569, 50 Hz.
    #[default]
    Pal,
    /// American machine: VIC-II 6567R8, 60 Hz.
    Ntsc,
}

impl VideoStandard {
    /// Both standards, PAL first.
    pub const ALL: [VideoStandard; 2] = [VideoStandard::Pal, VideoStandard::Ntsc];

    /// Name shown to the user (the same in every language).
    pub fn name(self) -> &'static str {
        match self {
            VideoStandard::Pal => "PAL",
            VideoStandard::Ntsc => "NTSC",
        }
    }

    /// Name in text files (`pal`, `ntsc`).
    pub fn key(self) -> &'static str {
        match self {
            VideoStandard::Pal => "pal",
            VideoStandard::Ntsc => "ntsc",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }

    /// The other standard.
    pub fn other(self) -> Self {
        match self {
            VideoStandard::Pal => VideoStandard::Ntsc,
            VideoStandard::Ntsc => VideoStandard::Pal,
        }
    }
}

/// Timing figures of one video standard. The values are those of the chip;
/// what is the same on every VIC-II (badline range, border lines, cycles of
/// the c, g and refresh accesses) stays in `vic.rs`.
#[derive(Debug, PartialEq, Eq)]
pub struct Timing {
    pub standard: VideoStandard,
    /// CPU clock in Hz.
    pub clock_hz: u32,
    pub cycles_per_line: u8,
    pub lines_per_frame: u16,
    /// Number of values of the VIC X counter (the sprite coordinate): it
    /// counts up to `x_per_line - 1`, then comes 0.
    pub x_per_line: u16,
    /// Pixels drawn per cycle: 8 on the VIC-II, 4 on the TED (a cycle of
    /// its double clock).
    pub pixels_per_cycle: u8,
    /// X coordinate of the first pixel of cycle 0.
    pub x_at_cycle_0: u16,
    /// First pixel of the line (as in [`Timing::x_at`]) of the cycle that
    /// repeats the 8 X coordinates of the cycle before it, when a line has
    /// more pixels than the X counter has values (6567R8: 65 cycles of 8
    /// pixels for 512 values, $184-$18B twice). `u16::MAX`: no repeat.
    pub x_repeat_pos: u16,
    /// X coordinate of column 0 of the image (before the X repeat).
    pub frame_x0: u16,
    /// Size of the image produced (normal borders, like VICE).
    pub frame_width: usize,
    pub frame_height: usize,
    /// First raster line shown in the image. The image may go on into the
    /// first lines of the next frame (NTSC).
    pub first_visible_line: u16,
    /// Cycle of the p (pointer) access of each sprite; the three s accesses
    /// take up this cycle and the next one.
    pub sprite_p_cycle: [u8; 8],
    /// Cycles where the VIC-II checks whether the DMA of a sprite starts
    /// (Y coordinate reached).
    pub sprite_dma_cycles: [u8; 2],
    /// Cycle where MC is loaded from MCBASE and the sprite display decided.
    pub sprite_display_cycle: u8,
    /// Mains frequency on the TOD pins of the CIAs.
    pub tod_hz: u32,
}

impl Timing {
    /// VIC-II 6569: 63 cycles × 312 lines, 985,248 Hz.
    pub const PAL: Timing = Timing {
        standard: VideoStandard::Pal,
        clock_hz: 985_248,
        cycles_per_line: 63,
        lines_per_frame: 312,
        x_per_line: 504,
        pixels_per_cycle: 8,
        x_at_cycle_0: 0x194,
        x_repeat_pos: u16::MAX,
        frame_x0: 0x1f0,
        frame_width: 384,
        frame_height: 272,
        first_visible_line: 16,
        sprite_p_cycle: [
            bauer(58),
            bauer(60),
            bauer(62),
            bauer(1),
            bauer(3),
            bauer(5),
            bauer(7),
            bauer(9),
        ],
        sprite_dma_cycles: [bauer(55), bauer(56)],
        sprite_display_cycle: bauer(58),
        tod_hz: 50,
    };

    /// VIC-II 6567R8: 65 cycles × 263 lines, 1,022,730 Hz (the value of
    /// VICE; the crystal gives 14.31818 MHz / 14 = 1,022,727 Hz). Cycle
    /// layout from VICE's `cycle_tab_ntsc` (x64sc), which matches Christian
    /// Bauer's table: the line starts at X = $19C, the X counter runs up to
    /// $1FF, and $184-$18B come twice; the sprite fetches and the sprite
    /// DMA and display checks come one cycle later than on the 6569. The
    /// image is VICE's with normal borders: 384 × 247 from line 28, ending
    /// on line 11 of the next frame.
    pub const NTSC: Timing = Timing {
        standard: VideoStandard::Ntsc,
        clock_hz: 1_022_730,
        cycles_per_line: 65,
        lines_per_frame: 263,
        x_per_line: 512,
        pixels_per_cycle: 8,
        x_at_cycle_0: 0x19c,
        x_repeat_pos: 8 * bauer(63) as u16,
        frame_x0: 0x1f8,
        frame_width: 384,
        frame_height: 247,
        first_visible_line: 28,
        sprite_p_cycle: [
            bauer(59),
            bauer(61),
            bauer(63),
            bauer(65),
            bauer(2),
            bauer(4),
            bauer(6),
            bauer(8),
        ],
        sprite_dma_cycles: [bauer(56), bauer(57)],
        sprite_display_cycle: bauer(59),
        tod_hz: 60,
    };

    /// TED 8360 (Plus/4, C16): cycles of its double clock, 17,734,475 Hz /
    /// 10 = 1,773,447 Hz, 114 per line × 312 lines, as VICE `xplus4` counts
    /// them (decision 0022). A CPU access at single clock takes two. The
    /// sprite fields do not apply. The image: 384 × 288, the display window
    /// from row 40.
    pub const TED_PAL: Timing = Timing {
        standard: VideoStandard::Pal,
        clock_hz: 1_773_447,
        cycles_per_line: 114,
        lines_per_frame: 312,
        x_per_line: 456,
        pixels_per_cycle: 4,
        x_at_cycle_0: 0,
        x_repeat_pos: u16::MAX,
        frame_x0: 0,
        frame_width: 384,
        frame_height: 288,
        first_visible_line: 275,
        sprite_p_cycle: [0; 8],
        sprite_dma_cycles: [0; 2],
        sprite_display_cycle: 0,
        tod_hz: 50,
    };

    /// TED 7360 (NTSC): 114 cycles × 262 lines, 14,318,180 Hz / 8 =
    /// 1,789,772 Hz. The image: 384 × 240, the display window from row 20.
    pub const TED_NTSC: Timing = Timing {
        standard: VideoStandard::Ntsc,
        clock_hz: 1_789_772,
        cycles_per_line: 114,
        lines_per_frame: 262,
        x_per_line: 456,
        pixels_per_cycle: 4,
        x_at_cycle_0: 0,
        x_repeat_pos: u16::MAX,
        frame_x0: 0,
        frame_width: 384,
        frame_height: 240,
        first_visible_line: 245,
        sprite_p_cycle: [0; 8],
        sprite_dma_cycles: [0; 2],
        sprite_display_cycle: 0,
        tod_hz: 60,
    };

    /// Timing of a standard.
    pub const fn of(standard: VideoStandard) -> &'static Timing {
        match standard {
            VideoStandard::Pal => &Timing::PAL,
            VideoStandard::Ntsc => &Timing::NTSC,
        }
    }

    /// X coordinate at pixel `pos` of the line (0: first pixel of cycle 0,
    /// up to `line_pixels() - 1`).
    #[inline]
    pub const fn x_at(&self, pos: u16) -> u16 {
        let x = self.x_at_cycle_0 + pos - if pos >= self.x_repeat_pos { 8 } else { 0 };
        if x >= self.x_per_line {
            x - self.x_per_line
        } else {
            x
        }
    }

    /// X coordinates of the 8 pixels from `pos` (one cycle), computed at
    /// once: most cycles have neither the repeat nor the return to 0.
    #[inline]
    pub fn x_run(&self, pos: u16) -> [u16; 8] {
        let x0 = self.x_at(pos);
        let r = self.x_repeat_pos;
        if x0 + 7 < self.x_per_line && (pos >= r || pos + 8 <= r) {
            return std::array::from_fn(|p| x0 + p as u16);
        }
        let n = self.line_pixels() as u16;
        std::array::from_fn(|p| {
            let pos = pos + p as u16;
            self.x_at(if pos >= n { pos - n } else { pos })
        })
    }

    /// Pixel of the line (as in [`Timing::x_at`]) where column 0 of the
    /// image is.
    pub const fn frame_pos(&self) -> u16 {
        (self.frame_x0 + self.x_per_line - self.x_at_cycle_0) % self.x_per_line
    }

    /// Row of the image where raster line `line` is drawn, if it is shown.
    #[inline]
    pub const fn frame_row(&self, line: u16) -> Option<usize> {
        let row = if line >= self.first_visible_line {
            line - self.first_visible_line
        } else {
            line + self.lines_per_frame - self.first_visible_line
        } as usize;
        if row < self.frame_height {
            Some(row)
        } else {
            None
        }
    }

    /// Last raster line of the image: the image is complete after it.
    pub const fn last_visible_line(&self) -> u16 {
        (self.first_visible_line + self.frame_height as u16 - 1) % self.lines_per_frame
    }

    /// Cycles of a frame.
    pub const fn cycles_per_frame(&self) -> u64 {
        self.cycles_per_line as u64 * self.lines_per_frame as u64
    }

    /// Width of a full raster line in pixels, horizontal retrace included.
    pub const fn line_pixels(&self) -> usize {
        self.cycles_per_line as usize * self.pixels_per_cycle as usize
    }

    /// Position of column 0 of the image in a full line drawn with cycle 0
    /// on the left: the pixels of column `c` are produced on cycle
    /// `(frame_left() + c) / 8`.
    pub const fn frame_left(&self) -> usize {
        (self.frame_pos() + crate::vic::PIXEL_LAG) as usize
    }

    /// Width of a pixel on a television set, for a height of 1. Pixels are square there at
    /// 7.375 MHz in PAL and 6.136 MHz in NTSC (half the rates of the interlaced picture).
    pub fn pixel_aspect(&self) -> f32 {
        let square = match self.standard {
            VideoStandard::Pal => 7_375_000.0,
            VideoStandard::Ntsc => 135e6 / 22.0,
        };
        square / (self.clock_hz as f32 * f32::from(self.pixels_per_cycle))
    }

    /// Frames per second.
    pub fn frame_rate(&self) -> f64 {
        self.clock_hz as f64 / self.cycles_per_frame() as f64
    }

    /// Cycles in `seconds` seconds.
    pub const fn seconds(&self, seconds: u64) -> u64 {
        seconds * self.clock_hz as u64
    }
}

// The image must fit in a line and in a frame, and the X repeat must come
// after the image.
const fn check(t: &Timing) {
    assert!(t.frame_left() + t.frame_width <= t.line_pixels());
    assert!(t.frame_height <= t.lines_per_frame as usize);
    assert!(t.x_at_cycle_0 < t.frame_x0);
    assert!(t.x_repeat_pos == u16::MAX || t.x_repeat_pos.is_multiple_of(8));
    assert!(t.frame_left() + t.frame_width <= t.x_repeat_pos as usize);
    assert!(t.x_at_cycle_0 as usize + t.line_pixels() < 2 * t.x_per_line as usize);
}
const _: () = check(&Timing::PAL);
const _: () = check(&Timing::NTSC);

#[cfg(test)]
mod tests {
    use super::*;

    /// The values of VICE, to less than 1 %.
    #[test]
    fn pixels_have_the_shape_of_a_television() {
        for (timing, expected) in [
            (&Timing::PAL, 0.9365),
            (&Timing::NTSC, 0.75),
            (&Timing::TED_PAL, 1.0374),
            (&Timing::TED_NTSC, 0.8576),
        ] {
            let aspect = timing.pixel_aspect();
            assert!((aspect / expected - 1.0).abs() < 0.01, "{aspect}");
        }
    }

    #[test]
    fn pal_figures() {
        let t = Timing::of(VideoStandard::Pal);
        assert_eq!(t.cycles_per_frame(), 19_656);
        assert_eq!(t.line_pixels(), 504);
        assert!((t.frame_rate() - 50.125).abs() < 0.001);
        assert_eq!(t.seconds(2), 1_970_496);
        assert_eq!(t.frame_left(), 103);
        assert_eq!(t.frame_row(15), None);
        assert_eq!(t.frame_row(16), Some(0));
        assert_eq!(t.last_visible_line(), 287);
        // The X counter: $194 at cycle 0, $1F7 then 0, no repeat.
        let xs: Vec<u16> = (0..504).map(|p| t.x_at(p)).collect();
        assert_eq!((xs[0], xs[99], xs[100], xs[503]), (0x194, 0x1f7, 0, 0x193));
    }

    #[test]
    fn ntsc_figures() {
        let t = Timing::of(VideoStandard::Ntsc);
        assert_eq!(t.cycles_per_frame(), 17_095);
        assert_eq!(t.line_pixels(), 520);
        assert!((t.frame_rate() - 59.826).abs() < 0.001);
        assert_eq!(t.frame_left(), 103);
        // The image runs from line 28 to line 11 of the next frame.
        assert_eq!(t.frame_row(27), None);
        assert_eq!(t.frame_row(28), Some(0));
        assert_eq!(t.frame_row(262), Some(234));
        assert_eq!(t.frame_row(0), Some(235));
        assert_eq!(t.frame_row(11), Some(246));
        assert_eq!(t.frame_row(12), None);
        assert_eq!(t.last_visible_line(), 11);
        // The X counter (VICE's cycle_tab_ntsc): cycle 1 at $19C, $1FF then
        // 0, $184 on cycles 62 and 63, $18C on cycle 64, $194 on cycle 65.
        let x = |cycle: u8| t.x_at(8 * bauer(cycle) as u16);
        assert_eq!(x(1), 0x19c);
        assert_eq!(t.x_at(99), 0x1ff);
        assert_eq!(t.x_at(100), 0);
        assert_eq!(
            (x(61), x(62), x(63), x(64), x(65)),
            (0x17c, 0x184, 0x184, 0x18c, 0x194)
        );
        assert_eq!(t.x_at(519), 0x19b);
        // x_run gives the same X as x_at, 8 pixels at a time, whatever the
        // start.
        for t in [&Timing::PAL, t] {
            let n = t.line_pixels() as u16;
            for pos in 0..n {
                let xs = t.x_run(pos);
                for p in 0..8 {
                    assert_eq!(xs[p as usize], t.x_at((pos + p) % n), "pos {pos} + {p}");
                }
            }
        }
        // Every X value appears, $184-$18B twice.
        let mut seen = [0u8; 512];
        for p in 0..520 {
            seen[t.x_at(p) as usize] += 1;
        }
        assert!((0..512).all(|x| seen[x] == if (0x184..0x18c).contains(&x) { 2 } else { 1 }));
    }
}
