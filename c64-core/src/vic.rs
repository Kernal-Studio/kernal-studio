//! VIC-II (MOS 6569, PAL), emulated cycle by cycle.
//!
//! Written from Christian Bauer's public documentation ("The MOS 6567/6569
//! video controller (VIC-II) and its application in the Commodore 64").
//! Cycles are numbered here from 0 to 62; the documentation numbers them
//! from 1 to 63: [`bauer`] does the conversion.
//!
//! On each cycle:
//! - VIC memory accesses: video matrix (c), graphics (g), sprite pointers
//!   (p) and data (s), with the VC, VCBASE, RC, VMLI counters and the
//!   "display" and "idle" states;
//! - 8 pixels are produced, with the registers as they are at that moment:
//!   a change in the middle of a line is therefore visible;
//! - the border flip-flops (main and vertical) are updated at the
//!   comparison positions.
//!
//! Pixels are located by the VIC X coordinate (the sprite one): 504
//! positions per line, from $000 to $1F7; cycle 0 starts at X = $194. The
//! pixel output lags [`PIXEL_LAG`] positions behind this counter.

use crate::timing::Timing;

/// Lag of the pixel output behind the X counter: the 8 pixels produced on a
/// cycle are those of the cycle's X positions, minus this lag. A write to a
/// color register on cycle n is thus visible from the X position of cycle
/// n + 1, minus 11. Value measured on the color bars of the `raster` test
/// program compared with VICE.
pub(crate) const PIXEL_LAG: u16 = 11;
/// A byte read by the g access of a cycle can be loaded from the X position
/// of the middle of that cycle: with the lag, that is at pixel
/// `GFX_READY_PIXEL` of the next cycle.
const GFX_READY_PIXEL: u16 = 4 + PIXEL_LAG - 8;
const _: () = assert!(PIXEL_LAG >= 4 && PIXEL_LAG < 12);

/// First and last line where a badline can occur.
pub(crate) const BADLINE_FIRST: u16 = 0x30;
pub(crate) const BADLINE_LAST: u16 = 0xf7;

/// Cycle number from the documentation (1 to 63) to ours (0 to 62).
pub const fn bauer(cycle: u8) -> u8 {
    cycle - 1
}

/// Badline: BA low from cycle 12 to 54.
const BA_FIRST: u8 = bauer(12);
const BA_LAST: u8 = bauer(54);
/// Cycles between BA going low and the VIC taking the bus (AEC): the CPU can
/// still write during them, and the VIC reads nothing valid.
const BA_TO_AEC: u8 = 3;
/// DRAM refresh: 5 accesses in phi1, at $3F00 + REF.
const REFRESH_FIRST: u8 = bauer(11);
const REFRESH_LAST: u8 = bauer(15);
/// c (video matrix) and g (graphics) accesses.
const C_ACCESS_FIRST: u8 = bauer(15);
const C_ACCESS_LAST: u8 = bauer(54);
const G_ACCESS_FIRST: u8 = bauer(16);
const G_ACCESS_LAST: u8 = bauer(55);
/// Color of the invalid modes.
const BLACK: u8 = 0;
/// Color of the grey dots of the later VIC-IIs.
const LIGHT_GREY: u8 = 15;
/// Mode bits (ECM and BMM of $D011, MCM of $D016) written on a cycle reach
/// the pixels drawn on the next one later than the color registers: the
/// color decoder of the 6569/6567 sees ECM or BMM going to 1 from this pixel
/// of that cycle...
const MODE_SET_PIXEL: u16 = 3;
/// ... and going to 0 from this one: in between, it sees the old and the new
/// bits ORed (often an invalid mode, black).
const MODE_CLEAR_PIXEL: u16 = 5;
/// The later generation (8565/8562) sees ECM and BMM from this pixel both
/// ways, with no mixed pixels (measured in VICE, `mode_switch --new-vic`,
/// decision 0008).
const NEW_MODE_PIXEL: u16 = 7;
/// MCM reaches the color decoder on [`MODE_SET_PIXEL`] both ways, and the
/// pixel latch behind the shift register on this pixel (both generations).
const MCM_LATCH_PIXEL: u16 = 6;
/// XSCROLL written on a cycle is seen by the shift register from this pixel
/// of the next cycle (the one where the byte of the g access made on the
/// cycle of the write is ready)...
const XSCROLL_PIXEL: u16 = 7;
// ... except by the byte of the last g access of the line, loaded with the
// XSCROLL from before a write made on the cycle of that access (measured
// in VICE, `xscroll_switch`, decision 0008): see `Vic::last_xscroll`.
/// Mode bits of $D011 and $D016 as kept by [`Vic::shown_mode`].
const ECM: u8 = 0x40;
const BMM: u8 = 0x20;
const MCM: u8 = 0x10;

/// Mode bits seen by pixel `p` of the cycle after a change from `old` to
/// `new` on a VIC-II of generation `model`: by the color decoder, and by
/// the pixel latch.
fn mode_at(model: VicModel, old: u8, new: u8, p: u16) -> (u8, u8) {
    let set = new & !old;
    let cleared = old & !new;
    let (set_pixel, clear_pixel) = match model {
        VicModel::Old => (MODE_SET_PIXEL, MODE_CLEAR_PIXEL),
        VicModel::New => (NEW_MODE_PIXEL, NEW_MODE_PIXEL),
    };
    let mut mode = old;
    if p >= MODE_SET_PIXEL {
        mode = (mode | (set & MCM)) & !(cleared & MCM);
    }
    if p >= set_pixel {
        mode |= set & !MCM;
    }
    if p >= clear_pixel {
        mode &= !cleared;
    }
    let latch = if p >= MCM_LATCH_PIXEL { new } else { old };
    (mode, (latch & MCM) | (mode & BMM))
}

/// Memory seen by the VIC-II.
pub struct VicMemory<'a> {
    pub ram: &'a [u8; 0x10000],
    /// Character ROM, visible to the VIC at $1000-$1FFF in banks 0 and 2.
    pub chargen: Option<&'a [u8]>,
    /// C128 mode with the character ROM switched off for the VIC-II (port
    /// bit 2 at 1): $1000-$1FFF is RAM.
    pub chargen_off: bool,
    pub color_ram: &'a [u8; 0x400],
    /// Address of the 16 KB bank (selected by CIA 2).
    pub bank: u16,
    /// Ultimax cartridge: its ROMH bank (8 KB), whose upper half the VIC
    /// sees at $3000-$3FFF of every bank, in place of the RAM.
    pub ultimax: Option<&'a [u8]>,
}

impl VicMemory<'_> {
    /// Read by the VIC of a 14-bit address within its bank.
    fn read(&self, addr: u16) -> u8 {
        let addr = addr & 0x3fff;
        if let Some(romh) = self.ultimax
            && addr >= 0x3000
        {
            return romh[(addr as usize & 0x0fff) | 0x1000];
        }
        if !self.chargen_off
            && (0x1000..0x2000).contains(&addr)
            && (self.bank == 0x0000 || self.bank == 0x8000)
        {
            return self.chargen.map_or(0, |c| c[(addr - 0x1000) as usize]);
        }
        self.ram[(self.bank | addr) as usize]
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Sprite {
    /// DMA active: the s accesses take place.
    pub(crate) dma: bool,
    pub(crate) mc: u8,
    pub(crate) mcbase: u8,
    /// Vertical expansion flip-flop (at 1: MCBASE advances).
    pub(crate) exp_ff: bool,
    /// Data read for the current line and for the next one (sprites 0 to 2
    /// are read at the end of the line, for the next line).
    pub(crate) current: Option<u32>,
    pub(crate) next: Option<u32>,
    /// s access in progress (partial data).
    pub(crate) fetching: u32,
    /// Drawing in progress: data and pixels already output.
    pub(crate) drawing: Option<(u32, u8)>,
    /// DMA without display: the enable bit was cleared between the two DMA
    /// checks of the line where the DMA started.
    #[serde(skip)]
    pub(crate) hidden: bool,
}

/// Generation of the VIC-II, whatever the standard: the first ones (6569 on
/// PAL, 6567R8 on NTSC, in the C64 "breadbin") or the later HMOS-II ones
/// (8565, 8562, in the C64C), whose grey dots show where a color register
/// is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum VicModel {
    #[default]
    Old,
    New,
}

impl VicModel {
    /// Name of the chip of this generation for a standard.
    pub fn chip(self, standard: crate::VideoStandard) -> &'static str {
        match (self, standard) {
            (VicModel::Old, crate::VideoStandard::Pal) => "6569",
            (VicModel::Old, crate::VideoStandard::Ntsc) => "6567R8",
            (VicModel::New, crate::VideoStandard::Pal) => "8565",
            (VicModel::New, crate::VideoStandard::Ntsc) => "8562",
        }
    }

    /// Name in `c64.toml`.
    pub fn key(self) -> &'static str {
        match self {
            VicModel::Old => "old",
            VicModel::New => "new",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "old" => Some(VicModel::Old),
            "new" => Some(VicModel::New),
            _ => None,
        }
    }
}

/// Light pen input (LP) and its latch ($D013, $D014).
///
/// A falling edge on LP latches the beam position, once per frame, and sets
/// the ILP flag (bit 3 of $D019). The latch is armed again on line 0; if LP is
/// still low then, it is taken at once. Saved apart in snapshots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LightPen {
    /// Latched X position ($D013: bits 1-8 of the X coordinate).
    pub x: u8,
    /// Latched raster line ($D014: bits 0-7).
    pub y: u8,
    /// LP is held low (by CIA 1 PB4, joystick 1 fire or the keyboard).
    pub low: bool,
    /// Already taken in this frame.
    pub taken: bool,
}

/// Pixel of line 0 whose X coordinate is latched when LP is held low at the
/// start of a frame (measured in VICE: $D1 on PAL, $D5 on NTSC, both
/// generations).
const LIGHT_PEN_FRAME_POS: u16 = 14;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Vic {
    /// Registers as written ($D000-$D03F, repeated every 64 bytes).
    #[serde(with = "crate::snapshot::big_array")]
    pub(crate) regs: [u8; 0x40],
    pub(crate) raster_line: u16,
    /// Cycle within the line, from 0 to 62.
    pub(crate) cycle: u8,
    pub(crate) raster_compare: u16,
    /// Interrupt flags ($D019, bits 0-3).
    pub(crate) irq_flags: u8,
    /// Interrupt mask ($D01A, bits 0-3).
    pub(crate) irq_mask: u8,
    /// Sprite-sprite ($D01E) and sprite-background ($D01F) collisions.
    pub(crate) sprite_sprite: u8,
    pub(crate) sprite_background: u8,
    /// DEN seen during line $30: enables the badlines of the frame.
    pub(crate) den_latched: bool,
    /// Byte read by the VIC during the first half (phi1) of the current cycle;
    /// it stays on the data bus during the second half.
    pub(crate) phi1_byte: u8,
    /// DRAM refresh counter (REF), reset to $FF on line 0.
    pub(crate) refresh: u8,

    /// Consecutive cycles with BA low, the current one included (0: BA high;
    /// stops counting once the VIC has the bus). Saved apart in snapshots.
    #[serde(skip)]
    pub(crate) ba_low: u8,
    /// Column whose c access took place on this cycle without the bus.
    #[serde(skip)]
    pub(crate) open_c_access: Option<usize>,

    // Video sequencer.
    pub(crate) vc: u16,
    pub(crate) vcbase: u16,
    pub(crate) rc: u8,
    pub(crate) vmli: usize,
    /// "Display" state (otherwise "idle").
    pub(crate) display_state: bool,
    /// Line of 40 values read by the c accesses: color (bits 8-11) and video
    /// matrix (bits 0-7).
    #[serde(with = "crate::snapshot::big_array")]
    pub(crate) line_buffer: [u16; 40],

    // Graphics sequencer.
    /// Graphics byte read on the previous cycle.
    pub(crate) gfx_fetched: Option<(u8, u16)>,
    /// Graphics byte read, waiting to be loaded into the shift register.
    pub(crate) gfx_pending: Option<(u8, u16)>,
    pub(crate) gfx_shift: u8,
    /// Color data of the last byte loaded (0 in the idle state). A load
    /// without a g access (border) clears the graphics, not the colors, and
    /// nothing is loaded under the vertical border, in either state, except
    /// on the line where it opens, before its left comparison (measured in
    /// VICE, `xscroll_switch --ntsc` and `scroll`, decision 0008): left of
    /// the first character, when XSCROLL is not 0, the pixels have these
    /// colors.
    pub(crate) gfx_cdata: u16,
    /// Pixels output since the last load.
    pub(crate) gfx_px: u8,
    /// Pixel latch behind the shift register: in hires, the pixel's bit
    /// (as bit 1); in multicolor, the pair of bits, taken one pixel in two
    /// (when `gfx_mc_flop` is set: on the load, then every other pixel).
    /// Not saved: rebuilt within a pixel or two.
    #[serde(skip)]
    pub(crate) gfx_latch: u8,
    #[serde(skip)]
    pub(crate) gfx_mc_flop: bool,
    /// ECM, BMM and MCM as the pixels of the previous cycle saw them (`None`
    /// after a snapshot load: those of the registers). A write changes them
    /// on the next cycle, at the pixels given by [`MODE_SET_PIXEL`],
    /// [`MODE_CLEAR_PIXEL`] and [`MCM_LATCH_PIXEL`].
    #[serde(skip)]
    pub(crate) shown_mode: Option<u8>,
    /// XSCROLL the previous cycle saw (like `shown_mode`; not saved, rebuilt
    /// on the next cycle).
    #[serde(skip)]
    pub(crate) shown_xscroll: Option<u8>,
    /// Sprite priorities ($D01B) the previous cycle saw (like `shown_mode`):
    /// a write shows from [`MODE_SET_PIXEL`] of the next cycle (measured in
    /// VICE, `reg_switch --ntsc`, decision 0008).
    #[serde(skip)]
    pub(crate) shown_priority: Option<u8>,
    /// XSCROLL the byte of the last g access of the line is loaded with, and
    /// the shift register after it, until the end of the line.
    #[serde(skip)]
    pub(crate) last_xscroll: Option<u8>,

    // Borders.
    pub(crate) main_border: bool,
    pub(crate) vertical_border: bool,

    pub(crate) sprites: [Sprite; 8],

    /// Frame being drawn and last completed frame (color indexes).
    pub(crate) drawing: Vec<u8>,
    pub(crate) last_frame: Vec<u8>,
    pub(crate) frame_count: u64,
    /// Draw only one frame in this many (0 or 1: all), in warp: nothing
    /// that the C64 can see changes, only the picture shown is decimated.
    #[serde(skip)]
    pub draw_one_in: u32,
    /// The current frame is not drawn (see [`Vic::draw_one_in`]).
    #[serde(skip)]
    pub(crate) skip_frame: bool,
    /// Timing of the chip model (not saved: the snapshot stores the
    /// standard apart).
    #[serde(skip, default = "pal")]
    pub(crate) timing: &'static Timing,
    /// Generation of the chip (saved apart in snapshots).
    #[serde(skip)]
    pub(crate) model: VicModel,
    /// Light pen latch (saved apart in snapshots).
    #[serde(skip)]
    pub(crate) light_pen: LightPen,
    /// Where a light pen sees the screen, from the host: raster line and X
    /// coordinate. The beam passing there pulses LP. Not machine state.
    #[serde(skip)]
    pub(crate) pen: Option<(u16, u16)>,
    /// Last pixel drawn (index in the frame being drawn) and the color
    /// register it was taken from: where a write shows its grey dot.
    #[serde(skip)]
    pub(crate) last_pixel: Option<(usize, u8)>,
}

fn pal() -> &'static Timing {
    &Timing::PAL
}

impl Default for Vic {
    fn default() -> Self {
        Self::new()
    }
}

impl Vic {
    /// A PAL VIC-II (6569).
    pub fn new() -> Self {
        Self::with_timing(&Timing::PAL)
    }

    /// A VIC-II of the given timing.
    pub fn with_timing(timing: &'static Timing) -> Self {
        let frame = timing.frame_width * timing.frame_height;
        Self {
            regs: [0; 0x40],
            raster_line: 0,
            cycle: 0,
            raster_compare: 0,
            irq_flags: 0,
            irq_mask: 0,
            sprite_sprite: 0,
            sprite_background: 0,
            den_latched: false,
            phi1_byte: 0xff,
            refresh: 0xff,
            ba_low: 0,
            open_c_access: None,
            vc: 0,
            vcbase: 0,
            rc: 0,
            vmli: 0,
            display_state: false,
            line_buffer: [0; 40],
            gfx_fetched: None,
            gfx_pending: None,
            gfx_shift: 0,
            gfx_cdata: 0,
            gfx_px: 0,
            gfx_latch: 0,
            gfx_mc_flop: false,
            shown_mode: None,
            shown_xscroll: None,
            shown_priority: None,
            last_xscroll: None,
            main_border: true,
            vertical_border: true,
            sprites: Default::default(),
            drawing: vec![0; frame],
            last_frame: vec![0; frame],
            frame_count: 0,
            draw_one_in: 0,
            skip_frame: false,
            timing,
            model: VicModel::Old,
            light_pen: LightPen::default(),
            pen: None,
            last_pixel: None,
        }
    }

    /// Generation of the chip.
    pub fn model(&self) -> VicModel {
        self.model
    }

    pub fn set_model(&mut self, model: VicModel) {
        self.model = model;
    }

    /// Light pen latch and input.
    pub fn light_pen(&self) -> LightPen {
        self.light_pen
    }

    pub(crate) fn set_light_pen(&mut self, light_pen: LightPen) {
        self.light_pen = light_pen;
    }

    /// Level of the LP input (`true`: low). A falling edge latches the beam
    /// position of the next cycle (measured in VICE): its X counter, and
    /// its line.
    pub fn set_light_pen_line(&mut self, low: bool) {
        if low && !self.light_pen.low {
            let t = self.timing;
            let mut line = self.raster_line;
            let mut cycle = self.cycle + 1;
            if cycle == t.cycles_per_line {
                cycle = 0;
                line = (line + 1) % t.lines_per_frame;
            }
            let x = t.x_at(cycle as u16 * 8);
            self.take_light_pen((x >> 1) as u8, line);
        }
        self.light_pen.low = low;
    }

    /// A light pen held in front of the screen: frame column and row of the
    /// image ([`Vic::frame`]), or `None` when it sees nothing.
    pub fn set_pen(&mut self, at: Option<(usize, usize)>) {
        let t = self.timing;
        self.pen = at.and_then(|(col, row)| {
            if col >= t.frame_width || row >= t.frame_height {
                return None;
            }
            let line = (t.first_visible_line as usize + row) % t.lines_per_frame as usize;
            // The pixel at that column leaves the chip `PIXEL_LAG` positions
            // after its X coordinate: the counter has moved on when the
            // beam lights it.
            let x = (t.frame_x0 as usize + col + PIXEL_LAG as usize) % t.x_per_line as usize;
            Some((line as u16, x as u16))
        });
    }

    /// Latches the light pen position, once per frame, and raises ILP. The
    /// later generation latches one less in X (measured in VICE).
    fn take_light_pen(&mut self, x: u8, line: u16) {
        if self.light_pen.taken {
            return;
        }
        self.light_pen.taken = true;
        self.light_pen.x = match self.model {
            VicModel::Old => x,
            VicModel::New => x.wrapping_sub(1),
        };
        self.light_pen.y = line as u8;
        self.irq_flags |= 0x08;
    }

    /// The beam passes the pen of the host during this cycle: LP pulses.
    fn pen_pulse(&mut self) {
        let Some((line, x)) = self.pen else { return };
        if line != self.raster_line || self.light_pen.low || self.light_pen.taken {
            return;
        }
        let xs = self.timing.x_run(self.cycle as u16 * 8);
        if xs.contains(&x) {
            self.take_light_pen((x >> 1) as u8, line);
        }
    }

    /// Timing of the chip model.
    pub fn timing(&self) -> &'static Timing {
        self.timing
    }

    /// Sets the chip model of a VIC-II read from a snapshot (its frame
    /// buffers already have the size of that model).
    pub(crate) fn set_timing(&mut self, timing: &'static Timing) {
        debug_assert_eq!(self.drawing.len(), timing.frame_width * timing.frame_height);
        self.timing = timing;
    }

    /// Power-on in the machine: the counter starts two cycles before the end
    /// of the last line, so that after the 7 cycles of the CPU reset the first
    /// instruction is on cycle 5. On the real machine, the phase between the
    /// CPU reset and the VIC is arbitrary; this one is VICE's (our cycle 0 is
    /// its cycle 1: raster line read on cycle 1, BA low on cycle 12), chosen
    /// to compare traces (decision 0012).
    pub fn power_on(&mut self) {
        self.raster_line = self.timing.lines_per_frame - 1;
        self.cycle = self.timing.cycles_per_line - 2;
    }

    /// Hardware reset. The raster counter keeps running (the VIC has no reset
    /// pin), but the registers go back to zero.
    pub fn reset(&mut self) {
        self.regs = [0; 0x40];
        self.raster_compare = 0;
        self.irq_flags = 0;
        self.irq_mask = 0;
        self.sprite_sprite = 0;
        self.sprite_background = 0;
        self.den_latched = false;
        self.sprites = Default::default();
    }

    /// Byte left on the data bus by the phi1 access of the current cycle: it is
    /// what the CPU reads in the unconnected bits (high nybble of color RAM,
    /// I/O areas without devices) and what a write to $00/$01 puts into RAM.
    pub fn bus_value(&self) -> u8 {
        self.phi1_byte
    }

    pub fn raster_line(&self) -> u16 {
        self.raster_line
    }

    pub fn cycle_in_line(&self) -> u8 {
        self.cycle
    }

    /// Last complete frame: `frame_width` × `frame_height` color indexes
    /// (0-15) of the [`Timing`].
    pub fn frame(&self) -> &[u8] {
        &self.last_frame
    }

    /// Frame being drawn: what the beam has already drawn of the current frame
    /// (up to the cycle just executed), the previous frame beyond that.
    /// Outside the visible lines: the last frame.
    pub fn frame_in_progress(&self) -> Vec<u8> {
        let t = self.timing;
        let mut out = self.last_frame.clone();
        let line = self.raster_line;
        let Some(row) = t.frame_row(line) else {
            return out;
        };
        let start = row * t.frame_width;
        let drawn = (8 * (self.cycle as usize + 1))
            .saturating_sub(t.frame_left())
            .min(t.frame_width);
        out[..start + drawn].copy_from_slice(&self.drawing[..start + drawn]);
        out
    }

    /// Number of frames completed since power-on.
    pub fn frame_count(&self) -> u64 {
        self.frame_count
    }

    pub(crate) fn den(&self) -> bool {
        self.regs[0x11] & 0x10 != 0
    }

    fn yscroll(&self) -> u16 {
        (self.regs[0x11] & 0x07) as u16
    }

    fn ecm(&self) -> bool {
        self.regs[0x11] & 0x40 != 0
    }

    fn bmm(&self) -> bool {
        self.regs[0x11] & 0x20 != 0
    }

    fn sprite_x(&self, n: usize) -> u16 {
        self.regs[2 * n] as u16 | (((self.regs[0x10] >> n) & 1) as u16) << 8
    }

    fn sprite_bit(&self, reg: usize, n: usize) -> bool {
        self.regs[reg] & (1 << n) != 0
    }

    /// Is the current line a badline?
    pub fn is_badline(&self) -> bool {
        let line = self.raster_line;
        self.den_latched
            && (BADLINE_FIRST..=BADLINE_LAST).contains(&line)
            && (line & 7) == self.yscroll()
    }

    /// Must the CPU wait to make an access on the current cycle?
    ///
    /// A read waits as soon as BA is low; a write only once the VIC has taken
    /// the bus (AEC), three cycles later.
    pub fn blocks_cpu(&self, is_write: bool) -> bool {
        if is_write {
            self.has_bus()
        } else {
            self.ba_low > 0
        }
    }

    /// Has the VIC taken the bus for both halves of the cycle (AEC)?
    fn has_bus(&self) -> bool {
        self.ba_low > BA_TO_AEC
    }

    /// Does the VIC ask for the bus (BA low) on the current cycle?
    fn needs_bus(&self, badline: bool) -> bool {
        let c = self.cycle;
        if badline && (BA_FIRST..=BA_LAST).contains(&c) {
            return true;
        }
        // Sprites: from three cycles before the p access to the cycle after it.
        let per_line = self.timing.cycles_per_line;
        self.sprites
            .iter()
            .zip(self.timing.sprite_p_cycle)
            .filter(|(s, _)| s.dma)
            .any(|(_, p)| {
                let d = (c + per_line - p) % per_line;
                d <= 1 || d >= per_line - BA_TO_AEC
            })
    }

    /// Did a c access just take place while the CPU still had the bus? Then
    /// [`Vic::complete_open_access`] must be called.
    pub fn has_open_access(&self) -> bool {
        self.open_c_access.is_some()
    }

    /// Completes a c access made without the bus: the VIC reads $FF in the
    /// video matrix, and as color the low bits of what the CPU has on the bus.
    pub fn complete_open_access(&mut self, cpu_bus: u8) {
        if let Some(column) = self.open_c_access.take() {
            self.line_buffer[column] = ((cpu_bus & 0x0f) as u16) << 8 | 0xff;
        }
    }

    /// Advances one cycle: VIC memory access, then 8 pixels.
    pub fn tick(&mut self, mem: &VicMemory<'_>) {
        self.cycle += 1;
        if self.cycle == self.timing.cycles_per_line {
            self.cycle = 0;
            self.new_line();
        }
        let c = self.cycle;
        if self.pen.is_some() {
            self.pen_pulse();
        }
        if self.raster_line == BADLINE_FIRST && self.den() {
            self.den_latched = true;
        }
        // g access (VMLI column), in phi1: a badline that starts on this cycle
        // only changes the next one. The c access (next column) comes later.
        let fetched = (G_ACCESS_FIRST..=G_ACCESS_LAST)
            .contains(&c)
            .then(|| self.g_access(mem));
        let badline = self.is_badline();
        if badline {
            self.display_state = true;
        }

        match c {
            c if c == bauer(14) => {
                self.vc = self.vcbase;
                self.vmli = 0;
                if badline {
                    self.rc = 0;
                }
            }
            c if c == bauer(16) => {
                for s in &mut self.sprites {
                    if s.exp_ff {
                        s.mcbase = s.mc;
                    }
                    if s.mcbase == 63 {
                        s.dma = false;
                    }
                }
            }
            c if c == bauer(58) => {
                if self.rc == 7 {
                    self.vcbase = self.vc;
                    self.display_state = badline;
                }
                if self.display_state {
                    self.rc = (self.rc + 1) & 7;
                }
            }
            _ => {}
        }
        // Sprite cycles that depend on the chip model (see `Timing`): DMA
        // checks (the expansion flip-flop toggles on cycle 56, a DMA check
        // cycle on both models), then MC loaded from MCBASE.
        let t = self.timing;
        if c >= t.sprite_dma_cycles[0] && c <= t.sprite_display_cycle {
            if c == t.sprite_dma_cycles[0] || c == t.sprite_dma_cycles[1] {
                for n in 0..8 {
                    let yexp = self.sprite_bit(0x17, n);
                    let starts = self.sprite_bit(0x15, n)
                        && self.regs[2 * n + 1] == self.raster_line as u8
                        && !self.sprites[n].dma;
                    if starts {
                        let s = &mut self.sprites[n];
                        s.dma = true;
                        s.mcbase = 0;
                        s.exp_ff = true;
                        s.hidden = false;
                    } else if c == t.sprite_dma_cycles[1]
                        && self.sprites[n].dma
                        && self.sprites[n].mcbase == 0
                        && self.regs[2 * n + 1] == self.raster_line as u8
                        && !self.sprite_bit(0x15, n)
                    {
                        self.sprites[n].hidden = true;
                    }
                    if c == bauer(56) && yexp {
                        self.sprites[n].exp_ff = !self.sprites[n].exp_ff;
                    }
                }
            }
            if c == t.sprite_display_cycle {
                for s in &mut self.sprites {
                    s.mc = s.mcbase;
                }
            }
        }
        self.ba_low = if self.needs_bus(badline) {
            (self.ba_low + 1).min(BA_TO_AEC + 1)
        } else {
            0
        };
        // Without vertical expansion, the flip-flop stays at 1.
        for n in 0..8 {
            if !self.sprite_bit(0x17, n) {
                self.sprites[n].exp_ff = true;
            }
        }

        // phi1 access: g, refresh, sprites (in `sprite_accesses`), otherwise idle
        // access at $3FFF.
        self.phi1_byte = if let Some((byte, _)) = fetched {
            byte
        } else if (REFRESH_FIRST..=REFRESH_LAST).contains(&c) {
            let byte = mem.read(0x3f00 | self.refresh as u16);
            self.refresh = self.refresh.wrapping_sub(1);
            byte
        } else {
            mem.read(0x3fff)
        };
        if badline && (C_ACCESS_FIRST..=C_ACCESS_LAST).contains(&c) && self.vmli < 40 {
            if !self.has_bus() {
                self.open_c_access = Some(self.vmli);
            }
            let byte = mem.read(self.video_matrix() | self.vc) as u16;
            let color = (mem.color_ram[self.vc as usize] & 0x0f) as u16;
            self.line_buffer[self.vmli] = color << 8 | byte;
        }
        self.sprite_accesses(c, mem);

        self.draw_pixels(c);
        self.gfx_fetched = fetched;

        // Bauer's "cycle 63": the last cycle of the line, also on the
        // 6567R8 (65 cycles; measured in VICE, `reg_switch`, decision 0008).
        if c == self.timing.cycles_per_line - 1 {
            let (top, bottom) = self.vertical_limits();
            if self.raster_line == bottom {
                self.vertical_border = true;
            }
            if self.raster_line == top && self.den() {
                self.vertical_border = false;
            }
        }
    }

    fn new_line(&mut self) {
        let t = self.timing;
        if self.raster_line == t.last_visible_line() {
            // A frame not drawn is not shown: the last one drawn stays.
            if !self.skip_frame {
                std::mem::swap(&mut self.drawing, &mut self.last_frame);
            }
            self.frame_count += 1;
            self.skip_frame = self.draw_one_in > 1
                && !self.frame_count.is_multiple_of(u64::from(self.draw_one_in));
        }
        self.raster_line = (self.raster_line + 1) % t.lines_per_frame;
        if self.raster_line == 0 {
            self.den_latched = false;
            self.vcbase = 0;
            self.refresh = 0xff;
            // The light pen latch is armed again; LP still low takes it.
            self.light_pen.taken = false;
            if self.light_pen.low {
                let x = (t.x_at(LIGHT_PEN_FRAME_POS) >> 1) as u8;
                self.take_light_pen(x, 0);
                self.light_pen.x = x;
            }
        }
        if self.raster_line == self.raster_compare {
            self.irq_flags |= 0x01;
        }
        for s in &mut self.sprites {
            s.current = s.next.take();
        }
    }

    /// Address of the video matrix in the bank ($D018, bits 4-7).
    fn video_matrix(&self) -> u16 {
        ((self.regs[0x18] >> 4) as u16) << 10
    }

    /// The vertical border opens later on this line, at the left
    /// comparison after the X position `x`.
    fn border_opens_at(&self, x: u16) -> bool {
        let left = if self.regs[0x16] & 0x08 != 0 {
            0x18
        } else {
            0x1f
        };
        self.raster_line == self.vertical_limits().0 && self.den() && x < left
    }

    /// Comparison lines of the vertical border (RSEL).
    fn vertical_limits(&self) -> (u16, u16) {
        if self.regs[0x11] & 0x08 != 0 {
            (0x33, 0xfb)
        } else {
            (0x37, 0xf7)
        }
    }

    /// g access: graphics byte and associated color data.
    fn g_access(&mut self, mem: &VicMemory<'_>) -> (u8, u16) {
        // The later generation takes ECM and BMM for the address one cycle
        // late: the access right after a write still uses the old bits
        // (measured in VICE, decision 0008).
        let shown = |bit: u8, now: bool| self.shown_mode.map_or(now, |m| m & bit != 0);
        let ecm = match self.model {
            VicModel::Old => self.ecm(),
            VicModel::New => shown(ECM, self.ecm()),
        };
        let ecm_mask = if ecm { !0x0600 } else { 0xffff };
        if !self.display_state {
            return (mem.read(0x3fff & ecm_mask), 0);
        }
        let cdata = self.line_buffer[self.vmli];
        // On the 6569, BMM going to 0 changes the address one cycle later
        // than the other mode bits: the access after the write still reads
        // the bitmap.
        let bmm = match self.model {
            VicModel::Old => self.bmm() || shown(BMM, false),
            VicModel::New => shown(BMM, self.bmm()),
        };
        let addr = if bmm {
            ((self.regs[0x18] as u16 & 0x08) << 10) | (self.vc << 3) | self.rc as u16
        } else {
            ((self.regs[0x18] as u16 & 0x0e) << 10) | ((cdata & 0xff) << 3) | self.rc as u16
        };
        self.vc = (self.vc + 1) & 0x3ff;
        self.vmli += 1;
        (mem.read(addr & ecm_mask), cdata)
    }

    /// Sprite p and s accesses.
    fn sprite_accesses(&mut self, c: u8, mem: &VicMemory<'_>) {
        for n in 0..8 {
            let p = self.timing.sprite_p_cycle[n];
            let second = (p + 1) % self.timing.cycles_per_line;
            if c != p && c != second {
                continue;
            }
            let pointer = mem.read(self.video_matrix() | 0x3f8 | n as u16) as u16;
            if c == p {
                // p access in phi1 (read even without DMA).
                self.phi1_byte = pointer as u8;
            } else if !self.sprites[n].dma {
                // No s access: idle access (already read).
            } else {
                let s = &self.sprites[n];
                self.phi1_byte = mem.read(pointer << 6 | s.mc as u16);
            }
            let s = &mut self.sprites[n];
            // Sprites whose fetch ends after the graphics are drawn on the
            // next line (on the 6567R8 the fetch of sprite 3 starts on the
            // last cycle of a line and ends on the first of the next one).
            let for_next_line = second > G_ACCESS_LAST;
            let slot = if for_next_line {
                &mut s.next
            } else {
                &mut s.current
            };
            if !s.dma {
                if c == second {
                    *slot = None;
                }
                continue;
            }
            let reads = if c == p { 1 } else { 2 };
            for _ in 0..reads {
                let byte = mem.read(pointer << 6 | s.mc as u16);
                s.fetching = (s.fetching << 8) | byte as u32;
                s.mc = (s.mc + 1) & 0x3f;
            }
            if c == second {
                *slot = Some(s.fetching & 0xff_ffff);
            }
        }
    }

    /// ECM, BMM and MCM of the registers.
    fn mode(&self) -> u8 {
        (self.regs[0x11] & (ECM | BMM)) | (self.regs[0x16] & MCM)
    }

    /// XSCROLL seen by the previous cycle and by this one (a write shows
    /// from [`XSCROLL_PIXEL`]) on cycle `c`; the one kept for the last byte
    /// of the line holds until the end of the line.
    fn xscroll_change(&mut self, c: u8) -> (u8, u8) {
        if c == 0 {
            self.last_xscroll = None;
        }
        let new = self.regs[0x16] & 7;
        (self.shown_xscroll.replace(new).unwrap_or(new), new)
    }

    /// The byte of the g access made on the previous cycle is ready for the
    /// shift register (cycle `c`). That of the last g access of the line
    /// keeps the XSCROLL the previous cycle saw (`old_xscroll`), even if a
    /// write shows from this pixel.
    fn gfx_ready(&mut self, c: u8, old_xscroll: u8) {
        if let Some(f) = self.gfx_fetched.take() {
            self.gfx_pending = Some(f);
            self.last_xscroll = (c == G_ACCESS_LAST + 1).then_some(old_xscroll);
        }
    }

    /// Loads the shift register if the X position `x` is the one XSCROLL
    /// selects, then updates the pixel latch, in the mode `mode` (BMM and
    /// MCM bits) it sees.
    fn shift_pixel(&mut self, x: u16, xscroll: u8, mode: u8) {
        self.load_shifter(x, xscroll);
        let bits = if self.gfx_px < 8 {
            self.gfx_shift << self.gfx_px
        } else {
            0
        } >> 6;
        if mode & MCM == 0 {
            self.gfx_latch = bits & 2;
            self.gfx_mc_flop = false;
        } else {
            // Multicolor text only for colors 8 to 15: below, one pixel at
            // a time, held as a pair of equal bits (the decoder reads bit
            // 1), which shows if BMM is set before the next pair is taken.
            if mode & BMM == 0 && self.gfx_cdata & 0x800 == 0 {
                self.gfx_latch = if bits & 2 != 0 { 3 } else { 0 };
            } else if self.gfx_mc_flop {
                self.gfx_latch = bits;
            }
            self.gfx_mc_flop = !self.gfx_mc_flop;
        }
        self.gfx_px = self.gfx_px.saturating_add(1);
    }

    /// [`Vic::shift_pixel`] without the pixel latch, for a pixel that is
    /// not shown and is followed by at least two others of the same cycle:
    /// the latch is loaded on one of the last two (on both in hires, on
    /// every other pixel in multicolor), so it comes out the same.
    fn pass_pixel(&mut self, x: u16, xscroll: u8, mode: u8) {
        self.load_shifter(x, xscroll);
        self.gfx_mc_flop = mode & MCM != 0 && !self.gfx_mc_flop;
        self.gfx_px = self.gfx_px.saturating_add(1);
    }

    /// Loads the shift register if the X position `x` is the one XSCROLL
    /// (`xscroll`, or the one kept for the last byte of the line) selects.
    #[inline]
    fn load_shifter(&mut self, x: u16, xscroll: u8) {
        let xscroll = self.last_xscroll.unwrap_or(xscroll) as u16;
        if x.wrapping_sub(xscroll) & 7 == 0 {
            let loaded = self.gfx_pending.take();
            if self.vertical_border && !self.border_opens_at(x) {
                self.gfx_shift = 0;
            } else {
                let (g, cdata) = loaded.unwrap_or((0, self.gfx_cdata));
                self.gfx_shift = g;
                self.gfx_cdata = cdata;
            }
            self.gfx_px = 0;
            self.gfx_mc_flop = true;
        }
    }

    /// Color and foreground of the pixel in the latch, in the mode `mode`
    /// (ECM, BMM, MCM bits), and the color register it comes from (0: from
    /// the video matrix or color RAM).
    fn gfx_pixel(&self, mode: u8) -> (u8, bool, u8) {
        let (ecm, bmm, mcm) = (mode & ECM != 0, mode & BMM != 0, mode & MCM != 0);
        let v = self.gfx_latch;
        let fg = v & 2 != 0;
        let c = self.gfx_cdata;
        let color_nibble = ((c >> 8) & 0x0f) as u8;
        let bg = |i: usize| (self.regs[0x21 + i] & 0x0f, 0x21 + i as u8);
        let own = |color: u8| (color, 0);
        let (color, reg) = match (bmm, mcm) {
            // Standard text or ECM.
            (false, false) => {
                if fg {
                    own(color_nibble)
                } else if ecm {
                    bg(((c >> 6) & 3) as usize)
                } else {
                    bg(0)
                }
            }
            // Multicolor text: only if bit 3 of the color is 1.
            (false, true) => {
                if color_nibble & 0x08 == 0 {
                    if fg { own(color_nibble & 0x07) } else { bg(0) }
                } else {
                    match v {
                        0 => bg(0),
                        1 => bg(1),
                        2 => bg(2),
                        _ => own(color_nibble & 0x07),
                    }
                }
            }
            // Standard bitmap.
            (true, false) => {
                if fg {
                    own(((c >> 4) & 0x0f) as u8)
                } else {
                    own((c & 0x0f) as u8)
                }
            }
            // Multicolor bitmap.
            (true, true) => match v {
                0 => bg(0),
                1 => own(((c >> 4) & 0x0f) as u8),
                2 => own((c & 0x0f) as u8),
                _ => own(color_nibble),
            },
        };
        // ECM combined with multicolor or bitmap mode: invalid mode, black.
        if ecm && (bmm || mcm) {
            (BLACK, fg, 0)
        } else {
            (color, fg, reg)
        }
    }

    /// Sprite pixel: color and its register, sprite behind the background,
    /// and mask of the non-transparent sprites.
    fn sprite_pixel(&mut self, x: u16, priority: u8) -> Option<((u8, u8), bool, u8)> {
        let mut mask = 0u8;
        let mut top: Option<((u8, u8), bool)> = None;
        for n in 0..8 {
            if self.sprites[n].drawing.is_none()
                && self.sprites[n].current.is_some()
                && !self.sprites[n].hidden
                && self.sprite_x(n) == x
            {
                let data = self.sprites[n].current.take().unwrap_or(0);
                self.sprites[n].drawing = Some((data, 0));
            }
            let Some((data, px)) = self.sprites[n].drawing else {
                continue;
            };
            let step = if self.sprite_bit(0x1d, n) { px / 2 } else { px };
            if step >= 24 {
                self.sprites[n].drawing = None;
                continue;
            }
            self.sprites[n].drawing = Some((data, px + 1));
            let color = if self.sprite_bit(0x1c, n) {
                match (data >> (22 - (step & !1))) & 3 {
                    0 => None,
                    1 => Some(0x25),
                    2 => Some(0x27 + n),
                    _ => Some(0x26),
                }
            } else {
                (data & (0x80_0000 >> step) != 0).then_some(0x27 + n)
            };
            if let Some(reg) = color {
                mask |= 1 << n;
                if top.is_none() {
                    top = Some(((self.regs[reg] & 0x0f, reg as u8), priority & (1 << n) != 0));
                }
            }
        }
        top.map(|(color, behind)| (color, behind, mask))
    }

    /// The 8 pixels of cycle `c`.
    fn draw_pixels(&mut self, c: u8) {
        let t = self.timing;
        let line_pixels = t.line_pixels() as u16;
        // Pixel of the line shown first on this cycle (the output lags).
        let pos0 = 8 * c as u16 + line_pixels - PIXEL_LAG;
        let pos0 = if pos0 >= line_pixels {
            pos0 - line_pixels
        } else {
            pos0
        };
        let line = self.raster_line;
        let csel = self.regs[0x16] & 0x08 != 0;
        let (left, right) = if csel { (0x18, 0x158) } else { (0x1f, 0x14f) };
        let (top, bottom) = self.vertical_limits();
        let sprites_active = self
            .sprites
            .iter()
            .any(|s| s.drawing.is_some() || s.current.is_some());
        if self.skip_frame && !sprites_active {
            self.advance_pixels(c, pos0, line, (left, right), (top, bottom));
            return;
        }

        self.last_pixel = None;
        let new_mode = self.mode();
        let old_mode = self.shown_mode.replace(new_mode).unwrap_or(new_mode);
        let (old_xs, new_xs) = self.xscroll_change(c);
        let new_priority = self.regs[0x1b];
        let old_priority = self
            .shown_priority
            .replace(new_priority)
            .unwrap_or(new_priority);
        let row = t.frame_row(line).map(|r| r * t.frame_width);
        let xs = t.x_run(pos0);
        // Column of the image of the first pixel.
        let fx0 = pos0 + line_pixels - t.frame_pos();
        let fx0 = if fx0 >= line_pixels {
            fx0 - line_pixels
        } else {
            fx0
        };
        for p in 0..8 {
            let x = xs[p as usize];
            if p == GFX_READY_PIXEL {
                self.gfx_ready(c, old_xs);
            }
            self.border_pixel(x, line, (left, right), (top, bottom));
            let xscroll = if p < XSCROLL_PIXEL { old_xs } else { new_xs };
            let (mode, latch_mode) = if old_mode == new_mode {
                (new_mode, new_mode)
            } else {
                mode_at(self.model, old_mode, new_mode, p)
            };
            self.shift_pixel(x, xscroll, latch_mode);
            let (gfx_color, fg, gfx_reg) = self.gfx_pixel(mode);
            let priority = if p < MODE_SET_PIXEL {
                old_priority
            } else {
                new_priority
            };

            let (mut color, mut reg) = (gfx_color, gfx_reg);
            if sprites_active
                && let Some(((sc, sreg), behind, mask)) = self.sprite_pixel(x, priority)
            {
                if !(behind && fg) {
                    (color, reg) = (sc, sreg);
                }
                if mask & (mask - 1) != 0 {
                    if self.sprite_sprite == 0 {
                        self.irq_flags |= 0x04;
                    }
                    self.sprite_sprite |= mask;
                }
                if fg {
                    if self.sprite_background == 0 {
                        self.irq_flags |= 0x02;
                    }
                    self.sprite_background |= mask;
                }
            }

            if self.main_border {
                (color, reg) = (self.regs[0x20] & 0x0f, 0x20);
            }

            if let Some(row) = row {
                let fx = fx0 + p;
                let fx = if fx >= line_pixels {
                    fx - line_pixels
                } else {
                    fx
                } as usize;
                if fx < t.frame_width {
                    self.drawing[row + fx] = color;
                    if p == 7 {
                        self.last_pixel = Some((row + fx, reg));
                    }
                }
            }
        }
    }

    /// The 8 pixels of a cycle in a frame not drawn and without sprites:
    /// the same state changes as [`Vic::draw_pixels`] (graphics shifter,
    /// border flip-flops), without the colors.
    fn advance_pixels(&mut self, c: u8, pos0: u16, line: u16, h: (u16, u16), v: (u16, u16)) {
        let new_mode = self.mode();
        let old_mode = self.shown_mode.replace(new_mode).unwrap_or(new_mode);
        let (old_xs, new_xs) = self.xscroll_change(c);
        self.shown_priority = Some(self.regs[0x1b]);
        let xs = self.timing.x_run(pos0);
        let model = self.model;
        let latch_mode = |p| {
            if old_mode == new_mode {
                new_mode
            } else {
                mode_at(model, old_mode, new_mode, p).1
            }
        };
        for p in 0..8 {
            let x = xs[p as usize];
            if p == GFX_READY_PIXEL {
                self.gfx_ready(c, old_xs);
            }
            self.border_pixel(x, line, h, v);
            let xscroll = if p < XSCROLL_PIXEL { old_xs } else { new_xs };
            if p < 6 {
                self.pass_pixel(x, xscroll, latch_mode(p));
            } else {
                self.shift_pixel(x, xscroll, latch_mode(p));
            }
        }
    }

    /// Border flip-flops at the X position `x` of `line`, between the
    /// comparison positions `h` (left, right) and lines `v` (top, bottom).
    fn border_pixel(&mut self, x: u16, line: u16, h: (u16, u16), v: (u16, u16)) {
        if x == h.1 {
            self.main_border = true;
        }
        if x == h.0 {
            if line == v.1 {
                self.vertical_border = true;
            }
            if line == v.0 && self.den() {
                self.vertical_border = false;
            }
            if !self.vertical_border {
                self.main_border = false;
            }
        }
    }

    /// Sprites whose DMA runs without display (bit per sprite), saved apart
    /// in snapshots.
    pub(crate) fn sprites_hidden(&self) -> u8 {
        (0..8).fold(0, |m, n| m | u8::from(self.sprites[n].hidden) << n)
    }

    pub(crate) fn set_sprites_hidden(&mut self, mask: u8) {
        for (n, s) in self.sprites.iter_mut().enumerate() {
            s.hidden = mask & (1 << n) != 0;
        }
    }

    /// IRQ line to the CPU.
    pub fn irq(&self) -> bool {
        self.irq_flags & self.irq_mask & 0x0f != 0
    }

    /// Read without side effects (debugger).
    pub fn peek(&self, addr: u16) -> u8 {
        let reg = (addr & 0x3f) as usize;
        match reg {
            0x11 => (self.regs[0x11] & 0x7f) | (((self.raster_line >> 8) as u8) << 7),
            0x12 => self.raster_line as u8,
            0x13 => self.light_pen.x,
            0x14 => self.light_pen.y,
            0x16 => self.regs[0x16] | 0xc0,
            0x18 => self.regs[0x18] | 0x01,
            0x19 => self.irq_flags | 0x70 | if self.irq() { 0x80 } else { 0 },
            0x1a => self.irq_mask | 0xf0,
            0x1e => self.sprite_sprite,
            0x1f => self.sprite_background,
            // Color registers: only 4 bits exist.
            0x20..=0x2e => self.regs[reg] | 0xf0,
            // Nonexistent registers.
            0x2f..=0x3f => 0xff,
            _ => self.regs[reg],
        }
    }

    /// Read by the CPU: reading the collision registers clears them.
    pub fn read(&mut self, addr: u16) -> u8 {
        let value = self.peek(addr);
        match addr & 0x3f {
            0x1e => self.sprite_sprite = 0,
            0x1f => self.sprite_background = 0,
            _ => {}
        }
        value
    }

    /// Vertical expansion turned off: the flip-flop goes to 1 at once. On
    /// cycle 15, MC is being copied to MCBASE: both values get mixed
    /// ("sprite crunch"), and the sprite goes on from another row.
    fn clear_expansion(&mut self, value: u8) {
        let crunch = self.cycle == bauer(15);
        for (n, s) in self.sprites.iter_mut().enumerate() {
            if value & (1 << n) == 0 && !s.exp_ff {
                if crunch {
                    s.mc = (0x2a & s.mcbase & s.mc) | (0x15 & (s.mcbase | s.mc));
                }
                s.exp_ff = true;
            }
        }
    }

    pub fn write(&mut self, addr: u16, value: u8) {
        let reg = (addr & 0x3f) as usize;
        // On the later generation, a color register reads as $F for one
        // pixel while it changes: the last pixel drawn with it turns light
        // grey (the "grey dot"), whatever the value written.
        if self.model == VicModel::New
            && (0x20..=0x2e).contains(&reg)
            && let Some((i, from)) = self.last_pixel
            && from as usize == reg
        {
            self.drawing[i] = LIGHT_GREY;
        }
        let old_compare = self.raster_compare;
        match reg {
            0x11 => {
                self.regs[reg] = value;
                self.raster_compare = (self.raster_compare & 0x00ff) | (((value >> 7) as u16) << 8);
            }
            0x12 => self.raster_compare = (self.raster_compare & 0x0100) | value as u16,
            // Writing 1 clears the corresponding flag.
            0x19 => self.irq_flags &= !(value & 0x0f),
            0x1a => self.irq_mask = value & 0x0f,
            0x17 => {
                self.regs[reg] = value;
                self.clear_expansion(value);
            }
            0x1e | 0x1f | 0x2f..=0x3f => {}
            _ => self.regs[reg] = value,
        }
        // The comparison is permanent: the current line also triggers.
        if self.raster_compare != old_compare && self.raster_compare == self.raster_line {
            self.irq_flags |= 0x01;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // These tests are on the PAL chip.
    const CYCLES_PER_LINE: u8 = Timing::PAL.cycles_per_line;
    const LINES_PER_FRAME: u16 = Timing::PAL.lines_per_frame;
    const FIRST_VISIBLE_LINE: u16 = Timing::PAL.first_visible_line;
    const FRAME_WIDTH: usize = Timing::PAL.frame_width;
    const FRAME_LEFT: usize = Timing::PAL.frame_left();

    struct TestMem {
        ram: Box<[u8; 0x10000]>,
        chargen: Vec<u8>,
        color_ram: Box<[u8; 0x400]>,
    }

    impl TestMem {
        fn new() -> Self {
            Self {
                ram: Box::new([0; 0x10000]),
                chargen: vec![0; 0x1000],
                color_ram: Box::new([0; 0x400]),
            }
        }

        fn view(&self) -> VicMemory<'_> {
            VicMemory {
                ram: &self.ram,
                chargen: Some(&self.chargen),
                color_ram: &self.color_ram,
                bank: 0,
                ultimax: None,
                chargen_off: false,
            }
        }
    }

    fn run_lines(vic: &mut Vic, lines: u32) {
        let mem = TestMem::new();
        let view = mem.view();
        for _ in 0..lines * vic.timing().cycles_per_line as u32 {
            vic.tick(&view);
        }
    }

    #[test]
    fn raster_counter_wraps_after_312_lines() {
        let mut vic = Vic::new();
        run_lines(&mut vic, 0x137);
        assert_eq!(vic.raster_line(), 0x137);
        assert_eq!(vic.read(0xd012), 0x37);
        assert_eq!(vic.read(0xd011) & 0x80, 0x80);
        run_lines(&mut vic, 312 - 0x137);
        assert_eq!(vic.raster_line(), 0);
        assert_eq!(vic.read(0xd011) & 0x80, 0);
    }

    #[test]
    fn raster_irq() {
        let mut vic = Vic::new();
        vic.write(0xd012, 100);
        vic.write(0xd01a, 0x01);
        run_lines(&mut vic, 99);
        assert!(!vic.irq());
        run_lines(&mut vic, 1);
        assert!(vic.irq());
        assert_eq!(vic.read(0xd019), 0xf1);
        vic.write(0xd019, 0x01);
        assert!(!vic.irq());
        assert_eq!(vic.read(0xd019), 0x70);
    }

    #[test]
    fn writing_the_current_line_triggers_the_raster_irq() {
        let mut vic = Vic::new();
        run_lines(&mut vic, 20);
        vic.write(0xd012, 20);
        assert_eq!(vic.read(0xd019) & 0x01, 0x01);
    }

    #[test]
    fn pal_detection_like_the_kernal() {
        let mut vic = Vic::new();
        vic.write(0xd011, 0x9b);
        vic.write(0xd012, 0x37);
        vic.write(0xd019, 0x0f);
        run_lines(&mut vic, LINES_PER_FRAME as u32);
        assert_eq!(vic.read(0xd019) & 0x01, 0x01);
        assert!(!vic.irq());
    }

    #[test]
    fn registers_are_mirrored_and_masked() {
        let mut vic = Vic::new();
        vic.write(0xd020, 0x0e);
        assert_eq!(vic.read(0xd020), 0xfe);
        assert_eq!(vic.read(0xd060), 0xfe);
        assert_eq!(vic.read(0xd03f), 0xff);
    }

    #[test]
    fn badlines_follow_yscroll_and_den() {
        let mut vic = Vic::new();
        vic.write(0xd011, 0x1b); // DEN, RSEL, YSCROLL=3
        run_lines(&mut vic, 0x33);
        assert!(vic.is_badline());
        run_lines(&mut vic, 1);
        assert!(!vic.is_badline());
        run_lines(&mut vic, 7);
        assert_eq!(vic.raster_line(), 0x3b);
        assert!(vic.is_badline());
        // 25 badlines per frame.
        run_lines(&mut vic, LINES_PER_FRAME as u32 - 0x3b);
        let mut count = 0;
        for _ in 0..LINES_PER_FRAME {
            count += vic.is_badline() as u32;
            run_lines(&mut vic, 1);
        }
        assert_eq!(count, 25);
        // Without DEN on line $30: no badline.
        let mut vic = Vic::new();
        vic.write(0xd011, 0x0b);
        run_lines(&mut vic, 0x33);
        assert!(!vic.is_badline());
    }

    /// Cycles (Bauer numbering) of the next line where the CPU waits.
    fn blocked_cycles(vic: &mut Vic, is_write: bool) -> Vec<u8> {
        let mem = TestMem::new();
        let view = mem.view();
        let mut out = Vec::new();
        for _ in 0..vic.timing().cycles_per_line {
            vic.tick(&view);
            if vic.blocks_cpu(is_write) {
                out.push(vic.cycle_in_line() + 1);
            }
        }
        out
    }

    #[test]
    fn cpu_blocking_window() {
        let mut vic = Vic::new();
        vic.write(0xd011, 0x1b);
        run_lines(&mut vic, 0x33);
        // Bauer: BA low from cycle 12 to 54, i.e. 43 cycles.
        assert_eq!(
            blocked_cycles(&mut vic, false),
            (12..=54).collect::<Vec<_>>()
        );
        run_lines(&mut vic, 7);
        assert_eq!(
            blocked_cycles(&mut vic, true),
            (15..=54).collect::<Vec<_>>()
        );
    }

    #[test]
    fn sprite_dma_steals_cycles() {
        let mut vic = Vic::new();
        vic.write(0xd015, 0x01); // sprite 0
        vic.write(0xd001, 100);
        run_lines(&mut vic, 100);
        // Line 100: DMA starts on cycle 55; BA low from cycle 55 to 59 (Bauer),
        // bus taken on cycles 58 and 59.
        assert_eq!(blocked_cycles(&mut vic, false), vec![55, 56, 57, 58, 59]);
        assert_eq!(blocked_cycles(&mut vic, true), vec![58, 59]);
    }

    /// Test memory: character 1 = $FF pattern on the first line only.
    fn render_test_frame(regs: &[(u16, u8)], setup: impl FnOnce(&mut TestMem)) -> Vec<u8> {
        render_frame(&Timing::PAL, regs, setup)
    }

    /// Like [`render_test_frame`], on a VIC-II of the given timing.
    fn render_frame(
        timing: &'static Timing,
        regs: &[(u16, u8)],
        setup: impl FnOnce(&mut TestMem),
    ) -> Vec<u8> {
        let mut mem = TestMem::new();
        mem.ram[0x0400..0x0800].fill(0x20);
        mem.ram[0x0400] = 0x01; // 'A' at the top left
        mem.chargen[8] = 0xff;
        mem.color_ram[0] = 1;
        setup(&mut mem);
        let mut vic = Vic::with_timing(timing);
        for &(addr, v) in regs {
            vic.write(addr, v);
        }
        let view = mem.view();
        for _ in 0..timing.cycles_per_frame() * 2 {
            vic.tick(&view);
        }
        vic.frame().to_vec()
    }

    #[test]
    fn frame_in_progress_shows_the_beam() {
        let mem = TestMem::new();
        let view = mem.view();
        let mut vic = Vic::new();
        vic.write(0xd020, 2);
        let tick_to = |vic: &mut Vic, line: u16, cycle: u8| {
            while (vic.raster_line(), vic.cycle_in_line()) != (line, cycle) {
                vic.tick(&view);
            }
        };
        tick_to(&mut vic, 0, 0);
        tick_to(&mut vic, 0, 1); // a full frame in red...
        tick_to(&mut vic, 0, 0);
        vic.write(0xd020, 5); // ... then the next one in green, stopped at line 100
        let col = 100; // pixels produced on cycle (FRAME_LEFT + 100) / 8
        let cycle = ((FRAME_LEFT + col) / 8) as u8;
        tick_to(&mut vic, 100, cycle);
        let f = vic.frame_in_progress();
        let row = |line: usize| (line - FIRST_VISIBLE_LINE as usize) * FRAME_WIDTH;
        assert_eq!(f[row(99) + 300], 5, "already drawn");
        assert_eq!(f[row(100) + col], 5, "pixel of the current cycle");
        assert_eq!(
            f[row(100) + (cycle as usize + 1) * 8 - FRAME_LEFT],
            2,
            "not yet"
        );
        assert_eq!(f[row(101)], 2, "previous frame");
        assert!(vic.frame().iter().all(|&c| c == 2));
        assert_eq!(FRAME_LEFT, 103);
    }

    const KERNAL_REGS: [(u16, u8); 5] = [
        (0xd011, 0x1b),
        (0xd016, 0x08),
        (0xd018, 0x14),
        (0xd020, 14),
        (0xd021, 6),
    ];

    #[test]
    fn text_mode_rendering() {
        // KERNAL registers: light blue border, blue background, screen $0400,
        // character set $1000 (ROM).
        let frame = render_test_frame(&KERNAL_REGS, |_| {});
        let px = |x: usize, y: usize| frame[y * FRAME_WIDTH + x];
        // Corner: border.
        assert_eq!(px(0, 0), 14);
        assert_eq!(px(31, 100), 14);
        assert_eq!(px(352, 100), 14);
        // Line 51 = y 35: first line of the display, 'A' in white.
        assert_eq!(px(32, 34), 14);
        for x in 32..40 {
            assert_eq!(px(x, 35), 1, "x={x}");
        }
        assert_eq!(px(40, 35), 6);
        // Second line of the character: empty, so background.
        assert_eq!(px(32, 36), 6);
        // Last displayed line (250 = y 234) then the bottom border.
        assert_eq!(px(100, 234), 6);
        assert_eq!(px(100, 235), 14);
    }

    #[test]
    fn display_disabled_shows_border_only() {
        let frame = render_test_frame(&[(0xd011, 0x0b), (0xd020, 2), (0xd021, 6)], |_| {});
        assert!(frame.iter().all(|&c| c == 2));
    }

    #[test]
    fn narrow_border_in_38_columns() {
        let frame = render_test_frame(&[(0xd011, 0x1b), (0xd016, 0x00), (0xd020, 14)], |_| {});
        // Display area reduced to x = 39..=342 (7 pixels on the left, 9 on the right).
        assert_eq!(frame[100 * FRAME_WIDTH + 38], 14);
        assert_ne!(frame[100 * FRAME_WIDTH + 39], 14);
        assert_ne!(frame[100 * FRAME_WIDTH + 342], 14);
        assert_eq!(frame[100 * FRAME_WIDTH + 343], 14);
    }

    #[test]
    fn xscroll_moves_characters() {
        let mut regs = KERNAL_REGS.to_vec();
        regs.push((0xd016, 0x0b)); // XSCROLL = 3
        let frame = render_test_frame(&regs, |_| {});
        let px = |x: usize| frame[35 * FRAME_WIDTH + x];
        assert_eq!((px(34), px(35), px(42), px(43)), (6, 1, 1, 6));
    }

    #[test]
    fn sprite_is_drawn_at_its_coordinates() {
        let mut regs = KERNAL_REGS.to_vec();
        regs.extend([
            (0xd015, 0x01),
            (0xd000, 24), // aligned with the first column
            (0xd001, 50), // first displayed line = 51
            (0xd027, 2),
        ]);
        let frame = render_test_frame(&regs, |m| {
            m.ram[0x07f8] = 0x80; // data at $2000
            m.ram[0x2000] = 0x80; // pixel at the top left
            m.ram[0x2000 + 3 * 20 + 2] = 0x01; // pixel at the bottom right
        });
        let px = |x: usize, y: usize| frame[y * FRAME_WIDTH + x];
        assert_eq!(px(32, 35), 2);
        assert_eq!(px(33, 35), 1, "the rest of character A");
        assert_eq!(px(32 + 23, 35 + 20), 2);
        assert_eq!(px(32 + 23, 35 + 21), 6);
    }

    #[test]
    fn sprite_collisions_set_registers_and_irq() {
        let mut vic = Vic::new();
        let mut mem = TestMem::new();
        mem.ram[0x0400..0x0800].fill(0x20);
        mem.ram[0x0400] = 0x01;
        mem.chargen[8] = 0xff;
        mem.ram[0x07f8] = 0x80;
        mem.ram[0x07f9] = 0x80;
        mem.ram[0x2000..0x2040].fill(0xff);
        for (a, v) in KERNAL_REGS {
            vic.write(a, v);
        }
        for (a, v) in [
            (0xd015, 0x03),
            (0xd000, 24),
            (0xd001, 50),
            (0xd002, 40),
            (0xd003, 50),
            (0xd01a, 0x06),
        ] {
            vic.write(a, v);
        }
        let view = mem.view();
        for _ in 0..LINES_PER_FRAME as u32 * CYCLES_PER_LINE as u32 {
            vic.tick(&view);
        }
        assert_eq!(vic.read(0xd01e), 0x03);
        assert_eq!(vic.read(0xd01f), 0x01, "only sprite 0 touches the A");
        assert_eq!(vic.read(0xd01e), 0x00, "reading clears");
        assert_eq!(vic.read(0xd019) & 0x06, 0x06);
        assert!(vic.irq());
    }

    /// VIC in the idle state on line 58, once the first row of text is over
    /// (badline on line 48, YSCROLL = 0): VCBASE is at the second row.
    fn idle_vic(view: &VicMemory<'_>) -> Vic {
        let mut vic = Vic::new();
        vic.write(0xd011, 0x18);
        tick_to(&mut vic, view, 49, 0);
        vic.write(0xd011, 0x1f); // next badline on line 55...
        tick_to(&mut vic, view, 54, 0);
        vic.write(0xd011, 0x1d); // ... cancelled: the row ends there
        tick_to(&mut vic, view, 58, 0);
        assert!(!vic.display_state);
        assert_eq!(vic.vcbase, 40);
        vic
    }

    fn tick_to(vic: &mut Vic, view: &VicMemory<'_>, line: u16, cycle: u8) {
        while (vic.raster_line(), vic.cycle_in_line()) != (line, cycle) {
            vic.tick(view);
        }
    }

    #[test]
    fn light_pen_latches_once_per_frame() {
        let mem = TestMem::new();
        let view = mem.view();
        let mut vic = Vic::new();
        tick_to(&mut vic, &view, 100, 0);
        // The position of the next cycle: X $19C on PAL.
        vic.set_light_pen_line(true);
        assert_eq!((vic.peek(0xd013), vic.peek(0xd014)), (0xce, 100));
        assert_eq!(vic.peek(0xd019) & 0x08, 0x08, "ILP");
        vic.write(0xd01a, 0x08);
        assert!(vic.irq());
        vic.write(0xd019, 0x08);
        // Released then low again: the latch keeps the first edge.
        vic.set_light_pen_line(false);
        tick_to(&mut vic, &view, 120, 30);
        vic.set_light_pen_line(true);
        assert_eq!((vic.peek(0xd013), vic.peek(0xd014)), (0xce, 100));
        assert!(!vic.irq());
        // Still low at the start of the next frame: taken at once.
        tick_to(&mut vic, &view, 0, 5);
        assert_eq!((vic.peek(0xd013), vic.peek(0xd014)), (0xd1, 0));
        assert!(vic.irq());
        // On the last cycle of a line: the next line.
        vic.set_light_pen_line(false);
        let mut vic = Vic::new();
        vic.set_model(VicModel::New);
        tick_to(&mut vic, &view, 40, CYCLES_PER_LINE - 1);
        vic.set_light_pen_line(true);
        // X $194 on cycle 0, one less on the later generation.
        assert_eq!((vic.peek(0xd013), vic.peek(0xd014)), (0xc9, 41));
    }

    #[test]
    fn a_pen_on_the_screen_sees_the_beam() {
        let mem = TestMem::new();
        let view = mem.view();
        let mut vic = Vic::new();
        // Row 84 of the image is line 100; column 200 has X $1F0 + 200,
        // seen 11 positions later.
        vic.set_pen(Some((200, 84)));
        run_frame(&mut vic, &view);
        let x = (0x1f0 + 200 + PIXEL_LAG) % 504;
        assert_eq!(vic.peek(0xd013), (x / 2) as u8);
        assert_eq!(vic.peek(0xd014), 100);
        // Outside the image: nothing.
        vic.set_pen(Some((FRAME_WIDTH, 0)));
        assert_eq!(vic.pen, None);
    }

    fn run_frame(vic: &mut Vic, view: &VicMemory<'_>) {
        for _ in 0..LINES_PER_FRAME as u32 * CYCLES_PER_LINE as u32 {
            vic.tick(view);
        }
    }

    /// Border color written on line 100: the light grey pixels of the
    /// image row.
    fn grey_dots(model: VicModel, reg: u16) -> Vec<usize> {
        let mem = TestMem::new();
        let view = mem.view();
        let mut vic = Vic::new();
        vic.set_model(model);
        vic.write(0xd011, 0x0b); // display off: border only
        vic.write(0xd020, 0x02);
        vic.write(0xd021, 0x06);
        tick_to(&mut vic, &view, 100, 30);
        vic.write(reg, 0x02);
        tick_to(&mut vic, &view, 290, 0);
        let row = (100 - FIRST_VISIBLE_LINE) as usize * FRAME_WIDTH;
        (0..FRAME_WIDTH)
            .filter(|&x| vic.frame()[row + x] == LIGHT_GREY)
            .collect()
    }

    #[test]
    fn grey_dots_of_the_later_generation() {
        // The same value again: one grey pixel, the last one of cycle 30.
        let dots = grey_dots(VicModel::New, 0xd020);
        let x = (8 * 30 + 504 - PIXEL_LAG as usize - Timing::PAL.frame_pos() as usize + 7) % 504;
        assert_eq!(dots, vec![x]);
        assert!(grey_dots(VicModel::Old, 0xd020).is_empty());
        // The background color is not in use in the border: no dot.
        assert!(grey_dots(VicModel::New, 0xd021).is_empty());
    }

    #[test]
    fn late_badline_reads_three_columns_without_the_bus() {
        let mut mem = TestMem::new();
        mem.ram[0..0x400].fill(0x42); // video matrix at $0000
        mem.color_ram.fill(5);
        let view = mem.view();
        let mut vic = idle_vic(&view);
        // Badline from cycle 20: BA low, but the CPU can write until cycle 22.
        tick_to(&mut vic, &view, 58, bauer(19));
        vic.write(0xd011, 0x18 | (58 & 7));
        let mut writes_blocked = Vec::new();
        for c in 20..=54 {
            vic.tick(&view);
            assert!(vic.blocks_cpu(false), "cycle {c}");
            if vic.blocks_cpu(true) {
                writes_blocked.push(c);
            }
            assert_eq!(vic.has_open_access(), c < 23, "cycle {c}");
            vic.complete_open_access(0xa9);
        }
        assert_eq!(writes_blocked, (23..=54).collect::<Vec<_>>());
        assert_eq!(vic.line_buffer[..5], [0x9ff, 0x9ff, 0x9ff, 0x542, 0x542]);
        // VSP: 5 g accesses were idle (cycles 16 to 20), VC counted 35.
        tick_to(&mut vic, &view, 58, bauer(57));
        assert_eq!(vic.vc, 40 + 35);
    }

    #[test]
    fn cancelled_badline_skips_a_row() {
        let mem = TestMem::new();
        let view = mem.view();
        let mut vic = idle_vic(&view);
        // Line crunch: RC stays at 7, the row is over after one line.
        tick_to(&mut vic, &view, 58, 0);
        vic.write(0xd011, 0x18 | (59 & 7));
        tick_to(&mut vic, &view, 59, bauer(10));
        vic.write(0xd011, 0x18 | (58 & 7));
        tick_to(&mut vic, &view, 59, bauer(60));
        assert_eq!(vic.vcbase, 80);
        assert!(!vic.display_state);
    }

    #[test]
    fn sprite_crunch_mixes_mc_and_mcbase() {
        let mem = TestMem::new();
        let view = mem.view();
        let run = |cycle: u8| {
            let mut vic = Vic::new();
            vic.write(0xd015, 0x01);
            vic.write(0xd017, 0x01);
            vic.write(0xd001, 100);
            // Line 101: first of the two lines of row 0, MCBASE does not move.
            tick_to(&mut vic, &view, 101, bauer(cycle));
            assert_eq!((vic.sprites[0].mcbase, vic.sprites[0].mc), (0, 3));
            vic.write(0xd017, 0x00);
            tick_to(&mut vic, &view, 101, bauer(17));
            vic.sprites[0].mcbase
        };
        assert_eq!(run(14), 3, "normal: next row");
        assert_eq!(run(15), 1, "crunch: the sprite is out of step");
    }

    #[test]
    fn phi1_bus_follows_the_vic_accesses() {
        let mut mem = Box::new([0u8; 0x10000]);
        // Recognizable byte at each address: refresh ($3F00 + REF) and idle
        // access ($3FFF).
        for i in 0..0x100 {
            mem[0x3f00 + i] = i as u8;
        }
        let color = [0u8; 0x400];
        let view = VicMemory {
            ram: &mem,
            chargen: None,
            color_ram: &color,
            bank: 0,
            ultimax: None,
            chargen_off: false,
        };
        let mut vic = Vic::new();
        // Line 0: REF restarts from $FF; 5 refreshes, cycles 11 to 15.
        let mut seen = [0u8; CYCLES_PER_LINE as usize];
        for _ in 0..CYCLES_PER_LINE - 1 {
            vic.tick(&view);
            seen[vic.cycle_in_line() as usize] = vic.bus_value();
        }
        let refresh: Vec<u8> = (11..=15).map(|c| seen[bauer(c) as usize]).collect();
        assert_eq!(refresh, [0xff, 0xfe, 0xfd, 0xfc, 0xfb]);
        // Outside accesses: $3FFF.
        assert_eq!(seen[bauer(56) as usize], 0xff);
        // Next line: REF kept going.
        while vic.cycle_in_line() != bauer(11) {
            vic.tick(&view);
        }
        assert_eq!(vic.bus_value(), 0xfa);
    }

    // NTSC (6567R8): layout from VICE's cycle_tab_ntsc.

    #[test]
    fn ntsc_raster_counter_wraps_after_263_lines() {
        let mut vic = Vic::with_timing(&Timing::NTSC);
        run_lines(&mut vic, 262);
        assert_eq!(vic.raster_line(), 262);
        assert_eq!((vic.read(0xd011) & 0x80, vic.read(0xd012)), (0x80, 0x06));
        run_lines(&mut vic, 1);
        assert_eq!(vic.raster_line(), 0);
        assert_eq!(vic.read(0xd011) & 0x80, 0);
        // 65 cycles per line.
        let mem = TestMem::new();
        for _ in 0..64 {
            vic.tick(&mem.view());
        }
        assert_eq!((vic.raster_line(), vic.cycle_in_line()), (0, 64));
        vic.tick(&mem.view());
        assert_eq!((vic.raster_line(), vic.cycle_in_line()), (1, 0));
    }

    #[test]
    fn ntsc_detection_like_the_kernal() {
        // Line $137 does not exist: no raster interrupt flag.
        let mut vic = Vic::with_timing(&Timing::NTSC);
        vic.write(0xd011, 0x9b);
        vic.write(0xd012, 0x37);
        vic.write(0xd019, 0x0f);
        run_lines(&mut vic, 2 * 263);
        assert_eq!(vic.read(0xd019) & 0x01, 0);
    }

    #[test]
    fn ntsc_sprite_dma_cycles() {
        // Sprite 0: DMA checked on cycles 56 and 57, BA low from cycle 56 to
        // 60, bus taken on cycles 59 and 60 (one cycle later than PAL).
        let mut vic = Vic::with_timing(&Timing::NTSC);
        vic.write(0xd015, 0x01);
        vic.write(0xd001, 100);
        run_lines(&mut vic, 100);
        assert_eq!(blocked_cycles(&mut vic, false), vec![56, 57, 58, 59, 60]);
        assert_eq!(blocked_cycles(&mut vic, true), vec![59, 60]);
        // Sprite 3: pointer on the last cycle of the line, its data on the
        // first cycle of the next one.
        let mut vic = Vic::with_timing(&Timing::NTSC);
        vic.write(0xd015, 0x08);
        vic.write(0xd007, 100);
        run_lines(&mut vic, 100);
        assert_eq!(blocked_cycles(&mut vic, false), vec![62, 63, 64, 65, 1]);
        let mut vic = Vic::with_timing(&Timing::NTSC);
        vic.write(0xd015, 0x08);
        vic.write(0xd007, 100);
        run_lines(&mut vic, 100);
        assert_eq!(blocked_cycles(&mut vic, true), vec![65, 1]);
        // Sprite 7: BA from cycle 5 to 9.
        let mut vic = Vic::with_timing(&Timing::NTSC);
        vic.write(0xd015, 0x80);
        vic.write(0xd00f, 100);
        run_lines(&mut vic, 101);
        assert_eq!(blocked_cycles(&mut vic, false), vec![5, 6, 7, 8, 9]);
    }

    /// Sprite 0 at line 100 (data all set, color 2) on a display of
    /// color 6; `between` runs between the two DMA checks of line 100.
    /// Returns the colors of line 110 and the machine.
    fn sprite_line(timing: &'static Timing, between: impl FnOnce(&mut Vic)) -> (Vec<u8>, Vic) {
        let mut mem = TestMem::new();
        mem.ram[0x07f8] = 0x80;
        mem.ram[0x2000..0x2040].fill(0xff);
        let view = mem.view();
        let mut vic = Vic::with_timing(timing);
        for (r, v) in [(0xd011, 0x1b), (0xd016, 0x08), (0xd018, 0x14), (0xd021, 6)] {
            vic.write(r, v);
        }
        vic.write(0xd015, 0x01);
        vic.write(0xd000, 100);
        vic.write(0xd001, 100);
        vic.write(0xd027, 2);
        tick_to(&mut vic, &view, 100, timing.sprite_dma_cycles[0]);
        between(&mut vic);
        tick_to(&mut vic, &view, 112, 0);
        let row = timing.frame_row(110).unwrap() * timing.frame_width;
        let line = vic.frame_in_progress()[row..row + timing.frame_width].to_vec();
        (line, vic)
    }

    #[test]
    fn sprite_disabled_between_its_dma_checks_is_not_shown() {
        for timing in [&Timing::PAL, &Timing::NTSC] {
            let (line, vic) = sprite_line(timing, |_| {});
            assert!(line.contains(&2), "shown without a write");
            assert_eq!(vic.sprites_hidden(), 0);
            // Enable bit cleared after the first check: the DMA goes on
            // (VICE: the CPU loses the same cycles), nothing is shown.
            let (line, vic) = sprite_line(timing, |v| v.write(0xd015, 0));
            assert!(!line.contains(&2), "{}", timing.standard.name());
            assert!(vic.sprites[0].dma);
            assert_eq!(vic.sprites_hidden(), 1);
            // Kept by snapshots.
            let mut other = Vic::with_timing(timing);
            other.set_sprites_hidden(vic.sprites_hidden());
            assert!(other.sprites[0].hidden);
        }
    }

    #[test]
    fn ntsc_text_and_sprites_are_drawn_like_pal() {
        // The image starts on line 28: the first display line (51) is row 23.
        // Columns are those of PAL (32 pixels of left border).
        let mut regs = KERNAL_REGS.to_vec();
        regs.extend([
            (0xd015, 0x09), // sprites 0 and 3
            (0xd000, 24),
            (0xd001, 50),
            (0xd006, 24 + 48),
            (0xd007, 100),
            (0xd027, 2),
            (0xd02a, 5),
        ]);
        let frame = render_frame(&Timing::NTSC, &regs, |m| {
            m.ram[0x07f8] = 0x80; // sprite 0 data at $2000
            m.ram[0x2000] = 0x80;
            m.ram[0x07fb] = 0x81; // sprite 3 data at $2040
            m.ram[0x2040] = 0x80; // top left
            m.ram[0x2040 + 3 * 20 + 2] = 0x01; // bottom right
        });
        let width = Timing::NTSC.frame_width;
        assert_eq!(frame.len(), width * 247);
        let px = |x: usize, y: usize| frame[y * width + x];
        assert_eq!(px(0, 0), 14);
        assert_eq!(px(32, 22), 14);
        assert_eq!(px(32, 23), 2, "sprite 0 over the A");
        for x in 33..40 {
            assert_eq!(px(x, 23), 1, "x={x}");
        }
        assert_eq!(px(40, 23), 6);
        // Sprite 3, line 101 = row 73: its data arrives across two lines.
        assert_eq!(px(32 + 48, 73), 5);
        assert_eq!(px(32 + 48 + 1, 73), 6);
        assert_eq!(px(32 + 48 + 23, 73 + 20), 5);
        assert_eq!(px(32 + 48 + 23, 73 + 21), 6);
        // Last display line (250 = row 222), then the bottom border, which
        // goes on into lines 0 to 11 of the next frame.
        assert_eq!(px(100, 222), 6);
        assert_eq!(px(100, 223), 14);
        assert_eq!(px(100, 246), 14);
    }

    #[test]
    fn ntsc_frame_ends_on_line_11() {
        let mut vic = Vic::with_timing(&Timing::NTSC);
        run_lines(&mut vic, 11);
        assert_eq!(vic.frame_count(), 0);
        run_lines(&mut vic, 1);
        assert_eq!(vic.frame_count(), 1);
        run_lines(&mut vic, 263);
        assert_eq!(vic.frame_count(), 2);
    }

    /// Text screen with matrix $0400, characters and bitmap at $2000: every
    /// character and bitmap byte is `byte`, every code `code`, every color
    /// `color`. Returns the VIC on line 100 (display state, no badline),
    /// cycle `cycle`, with $D011 and $D016 set.
    fn mode_vic(view: &VicMemory<'_>, d011: u8, d016: u8, cycle: u8) -> Vic {
        let mut vic = Vic::new();
        vic.write(0xd018, 0x18);
        vic.write(0xd021, 6);
        vic.write(0xd022, 4);
        vic.write(0xd023, 5);
        vic.write(0xd011, d011);
        vic.write(0xd016, d016);
        tick_to(&mut vic, view, 100, cycle);
        vic
    }

    fn mode_mem(byte: u8, code: u8, color: u8) -> TestMem {
        let mut mem = TestMem::new();
        mem.ram[0x0400..0x0800].fill(code);
        mem.ram[0x2000..0x4000].fill(byte);
        mem.color_ram.fill(color);
        mem
    }

    /// The 8 pixels drawn on cycle `cycle` of line 100.
    fn pixels(vic: &Vic, cycle: u8) -> Vec<u8> {
        let row = (100 - FIRST_VISIBLE_LINE) as usize * FRAME_WIDTH;
        let x = row + 8 * cycle as usize - FRAME_LEFT;
        vic.frame_in_progress()[x..x + 8].to_vec()
    }

    #[test]
    fn nothing_is_loaded_under_the_vertical_border() {
        // Bitmap, YSCROLL = 2: line 50 is a badline, in the display state but
        // under the vertical border, which opens on line 51. Its bytes are
        // not loaded: left of the first column (XSCROLL = 5), line 51 keeps
        // the colors from before (0), then the first byte shows its own (7).
        let mem = mode_mem(0, 0x57, 1);
        let view = mem.view();
        let mut vic = Vic::new();
        for (r, v) in [(0xd018, 0x18), (0xd011, 0x3a), (0xd016, 0x0d)] {
            vic.write(r, v);
        }
        tick_to(&mut vic, &view, 52, 0);
        let row = (51 - FIRST_VISIBLE_LINE) as usize * FRAME_WIDTH;
        assert_eq!(
            vic.frame_in_progress()[row + 32..row + 40],
            [0, 0, 0, 0, 0, 7, 7, 7]
        );
    }

    #[test]
    fn sprite_priority_changes_from_pixel_3_of_the_next_cycle() {
        // Characters all set (color 1), sprite 0 (color 2) in front of them
        // over cycles 30 and 31 of line 100; $D01B written on cycle 29.
        let mem = mode_mem(0xff, 0x80, 1);
        let view = mem.view();
        let mut vic = Vic::new();
        let x = (8 * 30 - FRAME_LEFT - 12) as u8;
        for (r, v) in [
            (0xd018, 0x18),
            (0xd021, 6),
            (0xd011, 0x1b),
            (0xd016, 0x08),
            (0xd015, 0x01),
            (0xd000, x),
            (0xd001, 90),
            (0xd027, 2),
        ] {
            vic.write(r, v);
        }
        tick_to(&mut vic, &view, 100, 29);
        let seen = write_mid_line(&mut vic, &view, 0xd01b, 0x01);
        assert_eq!(seen, [2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1]);
    }

    /// Writes `reg` on cycle `cycle` of line 100; returns the pixels of the
    /// next cycle and of the one after.
    fn write_mid_line(vic: &mut Vic, view: &VicMemory<'_>, reg: u16, value: u8) -> Vec<u8> {
        let cycle = vic.cycle_in_line();
        vic.write(reg, value);
        tick_to(vic, view, 100, cycle + 2);
        [pixels(vic, cycle + 1), pixels(vic, cycle + 2)].concat()
    }

    #[test]
    fn ecm_and_bmm_reach_the_pixels_late() {
        // Code $27: background 0 in ECM text (6), color 7 in bitmap; no
        // pixel set. ECM -> BMM: ECM text on pixels 0-2 of the next cycle,
        // ECM + BMM (black) on 3-4, bitmap from 5.
        let mem = mode_mem(0, 0x27, 1);
        let view = mem.view();
        let mut vic = mode_vic(&view, 0x5b, 0x08, 30);
        let px = write_mid_line(&mut vic, &view, 0xd011, 0x3b);
        assert_eq!(px, [6, 6, 6, 0, 0, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7]);
        // And back: BMM goes on being seen up to pixel 4, ECM from pixel 3.
        let px = write_mid_line(&mut vic, &view, 0xd011, 0x5b);
        assert_eq!(px, [7, 7, 7, 0, 0, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6]);
    }

    #[test]
    fn mcm_reaches_the_decoder_then_the_pixel_latch() {
        // Bitmap byte %10110001, code $12 (colors 1 and 2), color RAM 3.
        // XSCROLL = 1: each cycle draws one whole character. Hires: 1 2 1 1
        // 2 2 2 1; multicolor: 2 2 3 3 6 6 1 1.
        let mem = mode_mem(0b1011_0001, 0x12, 3);
        let view = mem.view();
        let mut vic = mode_vic(&view, 0x3b, 0x09, 30);
        assert_eq!(pixels(&vic, 30), [1, 2, 1, 1, 2, 2, 2, 1]);
        // Multicolor decoder from pixel 3 (the latch still holds hires
        // bits, as bit 1), multicolor latch from pixel 6, where its flip-flop
        // starts out of phase: the pair is taken on pixel 7.
        let px = write_mid_line(&mut vic, &view, 0xd016, 0x19);
        assert_eq!(px, [1, 2, 1, 2, 6, 6, 6, 2, 2, 2, 3, 3, 6, 6, 1, 1]);
        // Back to hires: the decoder reads bit 1 of the pairs from pixel 3,
        // the latch takes single bits again from pixel 6.
        let px = write_mid_line(&mut vic, &view, 0xd016, 0x09);
        assert_eq!(px, [2, 2, 3, 1, 2, 2, 2, 1, 1, 2, 1, 1, 2, 2, 2, 1]);
    }

    #[test]
    fn frames_not_drawn_keep_the_same_pixel_latch() {
        // Mode and XSCROLL changes on every cycle of a few lines: a VIC that
        // draws nothing (warp) ends each cycle with the same latch.
        let mem = mode_mem(0b1011_0001, 0x92, 0x0b);
        let view = mem.view();
        let mut drawn = mode_vic(&view, 0x1b, 0x08, 0);
        let mut hidden = mode_vic(&view, 0x1b, 0x08, 0);
        hidden.skip_frame = true;
        let d011 = [0x1b, 0x3b, 0x5b, 0x7b];
        let mut n = 0usize;
        while drawn.raster_line() < 104 {
            n += 1;
            if n.is_multiple_of(3) {
                let v = d011[n / 3 % 4];
                drawn.write(0xd011, v);
                hidden.write(0xd011, v);
            }
            if n.is_multiple_of(5) {
                let v = 0x08 | (n / 5 % 2 * 0x10) as u8 | (n / 7 % 8) as u8;
                drawn.write(0xd016, v);
                hidden.write(0xd016, v);
            }
            drawn.tick(&view);
            hidden.tick(&view);
            let state = |v: &Vic| (v.gfx_latch, v.gfx_mc_flop, v.gfx_px, v.gfx_shift);
            assert_eq!(state(&drawn), state(&hidden), "cycle {n}");
        }
    }

    #[test]
    fn clearing_bmm_reaches_the_g_access_one_cycle_late() {
        let mut mem = mode_mem(0, 0x20, 1);
        // The bitmap of line 100 (row 6, RC 1) is %11111111, the characters
        // %00000000.
        for vc in 240..280 {
            mem.ram[0x2000 + vc * 8 + 1] = 0xff;
        }
        let view = mem.view();
        let mut vic = mode_vic(&view, 0x3b, 0x08, 30);
        vic.write(0xd011, 0x1b);
        // Next g access: still the bitmap, the one after: the character.
        vic.tick(&view);
        assert_eq!(vic.gfx_fetched.map(|f| f.0), Some(0xff));
        vic.tick(&view);
        assert_eq!(vic.gfx_fetched.map(|f| f.0), Some(0x00));
        // Setting BMM changes the next access.
        vic.write(0xd011, 0x3b);
        vic.tick(&view);
        assert_eq!(vic.gfx_fetched.map(|f| f.0), Some(0xff));
    }

    #[test]
    fn colors_left_of_the_first_character_are_kept() {
        // Bitmap, XSCROLL = 4: the 4 pixels left of column 0 take the
        // colors of the last character loaded (code $57: background 7), with
        // no graphics.
        let mut mem = mode_mem(0, 0x12, 1);
        mem.ram[0x0400 + 7 * 40 - 1] = 0x57; // row 6 (line 99), column 39
        let view = mem.view();
        let mut vic = mode_vic(&view, 0x3b, 0x0c, 20);
        let row = (100 - FIRST_VISIBLE_LINE) as usize * FRAME_WIDTH;
        let left = row + 32;
        assert_eq!(
            vic.frame_in_progress()[left..left + 8],
            [7, 7, 7, 7, 2, 2, 2, 2]
        );
        // In the idle state under the vertical border, nothing is loaded:
        // the colors of the last character drawn stay until the next frame.
        tick_to(&mut vic, &view, 50, 0);
        assert_eq!(vic.gfx_cdata, 0x112);
    }

    #[test]
    fn mode_bits_reach_the_decoder_by_generation() {
        // 6569: ECM set from pixel 3, cleared from pixel 5 (old and new ORed
        // in between); 8565: both ways from pixel 7.
        let seen = |model, old, new| -> Vec<u8> {
            (0..8).map(|p| mode_at(model, old, new, p).0).collect()
        };
        assert_eq!(
            seen(VicModel::Old, 0, ECM),
            [0, 0, 0, ECM, ECM, ECM, ECM, ECM]
        );
        assert_eq!(
            seen(VicModel::Old, ECM, BMM)[3..6],
            [ECM | BMM, ECM | BMM, BMM]
        );
        assert_eq!(seen(VicModel::New, 0, ECM), [0, 0, 0, 0, 0, 0, 0, ECM]);
        assert_eq!(
            seen(VicModel::New, ECM, BMM),
            [ECM, ECM, ECM, ECM, ECM, ECM, ECM, BMM]
        );
        // MCM is the same on both: from pixel 3, in the latch from pixel 6.
        for model in [VicModel::Old, VicModel::New] {
            assert_eq!(mode_at(model, 0, MCM, 3), (MCM, 0));
            assert_eq!(mode_at(model, 0, MCM, 6), (MCM, MCM));
        }
    }

    #[test]
    fn ntsc_vertical_border_compares_on_the_last_cycle() {
        // RSEL cleared on cycle 63 of line 247 (24 rows end there): the
        // comparison of the last cycle (64 on the 6567R8) still sees it.
        let mem = TestMem::new();
        let view = mem.view();
        let mut vic = Vic::with_timing(&Timing::NTSC);
        vic.write(0xd011, 0x1b);
        tick_to(&mut vic, &view, 247, 63);
        vic.write(0xd011, 0x13);
        assert!(!vic.vertical_border);
        vic.tick(&view);
        assert!(vic.vertical_border);
    }
}
