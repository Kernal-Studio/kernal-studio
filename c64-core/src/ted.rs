//! TED 7360 / 8360 of the C16, C116 and Plus/4 (decision 0022): video,
//! timers, raster interrupt and keyboard latch, registers at $FF00-$FF3F.
//!
//! The chip is driven one cycle of its double clock at a time (114 per
//! line, numbered as VICE `xplus4` does). When the CPU runs at single
//! clock, its accesses take two of them; two DMA lines per character row
//! hold it. Measured on `xplus4` traces (decision 0022). Each line
//! is still drawn at its start, from the registers as they are then.

use crate::timing::{Timing, VideoStandard};

/// Registers, in order from $FF00.
const CTRL1: usize = 0x06;
const CTRL2: usize = 0x07;
const KEYBOARD: usize = 0x08;
const IRQ_FLAGS: usize = 0x09;
const IRQ_MASK: usize = 0x0a;
const RASTER_CMP: usize = 0x0b;
const CURSOR_HI: usize = 0x0c;
const CURSOR_LO: usize = 0x0d;
const SOUND1: usize = 0x12;
const CHARSET: usize = 0x13;
const MATRIX: usize = 0x14;
const BACKGROUND: usize = 0x15;
const BORDER: usize = 0x19;
const RASTER_HI: usize = 0x1c;
const RASTER_LO: usize = 0x1d;
const HPOS: usize = 0x1e;
const VSUB: usize = 0x1f;

/// Interrupt sources in $FF09 / $FF0A.
const IRQ_RASTER: u8 = 0x02;
const IRQ_TIMER: [u8; 3] = [0x08, 0x10, 0x40];

/// Lines of the display window (25 rows, RSEL set; 24 rows: 4 less on each
/// side).
const WINDOW_25: (u16, u16) = (3, 202);
const WINDOW_24: (u16, u16) = (7, 198);
/// A row starts its two DMA lines only on a line before this one.
const DMA_LINES_END: u16 = 203;
/// Cycles of every line where the CPU runs at single clock (the TED
/// refreshes the DRAM).
const REFRESH_SINGLE: (u8, u8) = (91, 99);
/// Cycles of the lines 0 to [`LAST_SINGLE_LINE`] where the CPU runs at single
/// clock while the display is on (the TED reads the characters or bitmap).
const DISPLAY_SINGLE: (u8, u8) = (3, 99);
const LAST_SINGLE_LINE: u16 = 204;
/// Cycles of a DMA line where the CPU is held.
const DMA_HOLD: (u8, u8) = (3, 88);
/// Cycle where the horizontal counter ($FF1E × 2) is 0.
const HCOUNT_ZERO: u8 = 16;
/// Image: border around the 320 × 200 display.
const LEFT_BORDER: usize = 32;

/// What the TED can read: the RAM (its size mask applies) and, for the
/// character and bitmap fetches, the ROM selected at $8000-$FFFF.
pub struct TedMemory<'a> {
    pub ram: &'a [u8; 0x10000],
    pub ram_mask: u16,
    pub rom_low: Option<&'a [u8]>,
    pub rom_high: Option<&'a [u8]>,
}

impl TedMemory<'_> {
    fn ram(&self, addr: u16) -> u8 {
        self.ram[(addr & self.ram_mask) as usize]
    }

    /// Character or bitmap byte: from ROM when $FF12 bit 2 asks for it and
    /// the address is in the ROM area.
    fn graphics(&self, addr: u16, rom: bool) -> u8 {
        if rom && addr >= 0x8000 {
            let at = (addr & 0x3fff) as usize;
            let chip = if addr >= 0xc000 {
                self.rom_high
            } else {
                self.rom_low
            };
            return chip.map_or(0xff, |r| r[at]);
        }
        self.ram(addr)
    }
}

/// The 128 colors of the TED as RGB: luminance in bits 4-6, hue in bits
/// 0-3. Hue 0 is black whatever the luminance; hue 1 has no chroma. A YUV
/// model whose luminance levels, hue angles and saturations were fitted to
/// the colours VICE `xplus4` shows (decision 0022): all 128 within 1 of them.
pub fn palette() -> [[u8; 3]; 128] {
    /// Luminance of levels 0-7, out of 255.
    const LUMA: [f64; 8] = [32.0, 48.0, 64.0, 80.0, 120.0, 144.0, 192.0, 255.0];
    /// Hue angle in degrees and saturation of colors 2 to 15.
    const CHROMA: [(f64, f64); 14] = [
        (106.3, 0.2214),
        (286.3, 0.2214),
        (51.68, 0.236),
        (231.68, 0.236),
        (352.15, 0.2766),
        (172.15, 0.2766),
        (132.04, 0.2398),
        (153.39, 0.2628),
        (190.36, 0.2754),
        (77.89, 0.2221),
        (257.89, 0.2221),
        (333.39, 0.2628),
        (10.36, 0.2754),
        (209.52, 0.26),
    ];
    let mut colors = [[0u8; 3]; 128];
    for (i, rgb) in colors.iter_mut().enumerate() {
        let (lum, hue) = (i >> 4, i & 0x0f);
        if hue == 0 {
            continue;
        }
        let y = LUMA[lum] / 255.0;
        let (u, v) = if hue == 1 {
            (0.0, 0.0)
        } else {
            let (angle, saturation) = CHROMA[hue - 2];
            let a = angle.to_radians();
            (saturation * a.cos(), saturation * a.sin())
        };
        let r = y + v / 0.877;
        let b = y + u / 0.492;
        let g = (y - 0.299 * r - 0.114 * b) / 0.587;
        let to = |x: f64| (x * 255.0).round().clamp(0.0, 255.0) as u8;
        *rgb = [to(r), to(g), to(b)];
    }
    colors
}

/// [`palette`], computed once.
pub static PALETTE: std::sync::LazyLock<[[u8; 3]; 128]> = std::sync::LazyLock::new(palette);

/// Timing of a TED machine, in single-clock cycles (8 pixels each).
pub const fn timing(standard: VideoStandard) -> &'static Timing {
    match standard {
        VideoStandard::Pal => &Timing::TED_PAL,
        VideoStandard::Ntsc => &Timing::TED_NTSC,
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Ted {
    #[serde(skip, default = "default_timing")]
    timing: &'static Timing,
    #[serde(with = "crate::snapshot::big_array")]
    regs: [u8; 0x40],
    line: u16,
    cycle: u8,
    raster_compare: u16,
    /// Timers 1-3 (count down every cycle once started); timer 1 reloads
    /// from its latch.
    timers: [u16; 3],
    timer1_latch: u16,
    running: [bool; 3],
    irq_flags: u8,
    irq_mask: u8,
    /// Row counters as in the VIC-II: VCBASE, RC, display or idle.
    vcbase: u16,
    rc: u8,
    display: bool,
    /// This line is the first or the second DMA line of a row.
    dma_first: bool,
    dma_second: bool,
    /// Attributes and characters of the current row.
    #[serde(with = "crate::snapshot::big_array")]
    attrs: [u8; 40],
    #[serde(with = "crate::snapshot::big_array")]
    chars: [u8; 40],
    /// Frame counter of the flashing ($FF1F bits 6-3); each time it wraps,
    /// flashing characters and the cursor change state (`flash_on`): 16
    /// frames shown, 16 hidden, as on VICE `xplus4`.
    flash: u8,
    flash_on: bool,
    /// The two voices (see `ted_sound`).
    sound: crate::ted_sound::TedSound,
    #[serde(skip)]
    drawing: Vec<u8>,
    #[serde(skip)]
    frame: Vec<u8>,
    frame_count: u64,
}

fn default_timing() -> &'static Timing {
    &Timing::TED_PAL
}

impl Default for Ted {
    fn default() -> Self {
        Self::with_timing(&Timing::TED_PAL)
    }
}

impl Ted {
    pub fn with_timing(timing: &'static Timing) -> Self {
        let size = timing.frame_width * timing.frame_height;
        Self {
            timing,
            regs: [0; 0x40],
            line: 0,
            cycle: 0,
            raster_compare: 0x1ff,
            timers: [0xffff; 3],
            timer1_latch: 0xffff,
            running: [false; 3],
            irq_flags: 0,
            irq_mask: 0,
            vcbase: 0,
            rc: 0,
            display: false,
            dma_first: false,
            dma_second: false,
            attrs: [0; 40],
            chars: [0; 40],
            flash: 0,
            flash_on: true,
            sound: Default::default(),
            drawing: vec![0; size],
            frame: vec![0; size],
            frame_count: 0,
        }
    }

    pub fn timing(&self) -> &'static Timing {
        self.timing
    }

    /// After a snapshot load: the timing of the machine and the frame
    /// buffers, which are not saved (the picture comes back with the next
    /// frame). The sampling of the sound is set by the memory
    /// (`follow_machine_clock`).
    pub(crate) fn restore_timing(&mut self, timing: &'static Timing) {
        let size = timing.frame_width * timing.frame_height;
        self.timing = timing;
        self.drawing = vec![0; size];
        self.frame = vec![0; size];
    }

    /// Hardware reset: registers cleared, timers stopped.
    pub fn reset(&mut self) {
        let timing = self.timing;
        let frame = std::mem::take(&mut self.frame);
        let mut sound = std::mem::take(&mut self.sound);
        sound.reset();
        *self = Self::with_timing(timing);
        self.frame = frame;
        self.sound = sound;
    }

    pub fn sound(&self) -> &crate::ted_sound::TedSound {
        &self.sound
    }

    pub fn sound_mut(&mut self) -> &mut crate::ted_sound::TedSound {
        &mut self.sound
    }

    pub fn raster_line(&self) -> u16 {
        self.line
    }

    pub fn cycle_in_line(&self) -> u8 {
        self.cycle
    }

    /// Last complete image: one TED color (luminance × 16 + hue) per pixel.
    pub fn frame(&self) -> &[u8] {
        &self.frame
    }

    /// Image being drawn (the lines not drawn yet are those of the last
    /// frame).
    pub fn frame_in_progress(&self) -> &[u8] {
        &self.drawing
    }

    pub fn frame_count(&self) -> u64 {
        self.frame_count
    }

    pub fn irq(&self) -> bool {
        self.irq_flags & self.irq_mask & 0x5e != 0
    }

    /// A CPU access starting on this cycle takes two (single clock): while
    /// the TED refreshes the DRAM, reads the display, or when $FF13 bit 1
    /// forces it.
    pub fn single_clock(&self) -> bool {
        let c = self.cycle;
        self.regs[CHARSET] & 0x02 != 0
            || (REFRESH_SINGLE.0..=REFRESH_SINGLE.1).contains(&c)
            || (self.den()
                && self.line <= LAST_SINGLE_LINE
                && (DISPLAY_SINGLE.0..=DISPLAY_SINGLE.1).contains(&c))
    }

    /// The TED holds the CPU for the DMA of a row.
    pub fn blocks_cpu(&self) -> bool {
        (self.dma_first || self.dma_second) && (DMA_HOLD.0..=DMA_HOLD.1).contains(&self.cycle)
    }

    /// $FF12 bit 2: characters and bitmap read from ROM.
    fn graphics_from_rom(&self) -> bool {
        self.regs[SOUND1] & 0x04 != 0
    }

    fn den(&self) -> bool {
        self.regs[CTRL1] & 0x10 != 0
    }

    fn window(&self) -> (u16, u16) {
        if self.regs[CTRL1] & 0x08 != 0 {
            WINDOW_25
        } else {
            WINDOW_24
        }
    }

    fn in_window(&self) -> bool {
        let (top, bottom) = self.window();
        self.den() && (top..=bottom).contains(&self.line)
    }

    pub fn cursor(&self) -> u16 {
        (u16::from(self.regs[CURSOR_HI] & 0x03) << 8) | u16::from(self.regs[CURSOR_LO])
    }

    /// Moves the beam back `cycles` cycles inside the line, for the tools
    /// that compare traces with VICE (`vice_trace --catch-up`): nothing else
    /// changes. Refused (false) across a line start.
    pub fn move_beam_back(&mut self, cycles: u8) -> bool {
        if self.cycle < cycles {
            return false;
        }
        self.cycle -= cycles;
        true
    }

    /// One cycle of the double clock. The timers count at single clock.
    pub fn tick(&mut self, mem: &TedMemory<'_>) {
        self.sound.tick(&self.regs);
        for t in 0..3 {
            if self.running[t] && self.cycle & 1 == 0 {
                // The interrupt comes when the counter reaches 0; then timer
                // 1 starts again from its latch, the others from $FFFF.
                self.timers[t] = match self.timers[t] {
                    0 if t == 0 => self.timer1_latch,
                    n => n.wrapping_sub(1),
                };
                if self.timers[t] == 0 {
                    self.irq_flags |= IRQ_TIMER[t];
                }
            }
        }
        self.cycle += 1;
        if self.cycle == self.timing.cycles_per_line {
            self.end_line();
            self.cycle = 0;
            self.line += 1;
            if self.line == self.timing.lines_per_frame {
                self.line = 0;
                self.end_frame();
            }
            self.start_line(mem);
        }
    }

    fn start_line(&mut self, mem: &TedMemory<'_>) {
        if self.line == self.raster_compare {
            self.irq_flags |= IRQ_RASTER;
        }
        let yscroll = u16::from(self.regs[CTRL1] & 0x07);
        self.dma_second = self.dma_first;
        self.dma_first = self.den() && self.line < DMA_LINES_END && self.line & 7 == yscroll;
        if self.dma_first {
            self.display = true;
            self.rc = 0;
            let base = u16::from(self.regs[MATRIX] & 0xf8) << 8;
            for col in 0..40 {
                let at = (self.vcbase + col as u16) & 0x3ff;
                self.attrs[col] = mem.ram(base + at);
                self.chars[col] = mem.ram(base + 0x400 + at);
            }
        }
        if self.line == WINDOW_25.0 && !self.dma_first {
            // Rows not started yet at the top of the window draw nothing.
            self.display = false;
        }
        self.draw_line(mem);
    }

    fn end_line(&mut self) {
        if self.display {
            if self.rc == 7 {
                self.vcbase += 40;
                self.display = false;
            } else {
                self.rc += 1;
            }
        }
    }

    fn end_frame(&mut self) {
        self.vcbase = 0;
        self.display = false;
        self.flash = (self.flash + 1) & 0x0f;
        // The state changes one frame after the counter wraps (measured
        // against VICE `xplus4`).
        if self.flash == 1 {
            self.flash_on = !self.flash_on;
        }
        self.frame_count += 1;
        self.frame.copy_from_slice(&self.drawing);
    }

    /// Draws the whole line from the registers as they are at its start.
    fn draw_line(&mut self, mem: &TedMemory<'_>) {
        let t = self.timing;
        let row = match t.frame_row(self.line) {
            Some(r) => r,
            None => return,
        };
        let width = t.frame_width;
        let border = self.regs[BORDER] & 0x7f;
        let start = row * width;
        if !self.in_window() {
            self.drawing[start..start + width].fill(border);
            return;
        }
        let mut line = [0u8; 320];
        let bg0 = self.regs[BACKGROUND] & 0x7f;
        if self.display {
            self.draw_row(mem, &mut line);
        } else {
            line.fill(bg0);
        }
        let pixels = &mut self.drawing[start..start + width];
        let xscroll = usize::from(self.regs[CTRL2] & 0x07);
        let (left, right) = if self.regs[CTRL2] & 0x08 != 0 {
            (LEFT_BORDER, LEFT_BORDER + 320)
        } else {
            (LEFT_BORDER + 7, LEFT_BORDER + 311)
        };
        for (x, p) in pixels.iter_mut().enumerate() {
            *p = if x < left || x >= right {
                border
            } else {
                let at = x - LEFT_BORDER;
                if at < xscroll {
                    bg0
                } else {
                    line[at - xscroll]
                }
            };
        }
    }

    /// The 320 pixels of the current row line, in the current mode.
    fn draw_row(&self, mem: &TedMemory<'_>, out: &mut [u8; 320]) {
        let ecm = self.regs[CTRL1] & 0x40 != 0;
        let bmm = self.regs[CTRL1] & 0x20 != 0;
        let mcm = self.regs[CTRL2] & 0x10 != 0;
        let all_256 = self.regs[CTRL2] & 0x80 != 0;
        let rom = self.graphics_from_rom();
        let charset = u16::from(self.regs[CHARSET] & 0xfc) << 8;
        let bitmap = u16::from(self.regs[SOUND1] & 0x38) << 10;
        let bg = |i: usize| self.regs[BACKGROUND + i] & 0x7f;
        let flash_on = self.flash_on;
        let cursor = self.cursor();
        let rc = u16::from(self.rc);
        for col in 0..40 {
            let attr = self.attrs[col];
            let code = self.chars[col];
            let vc = (self.vcbase + col as u16) & 0x3ff;
            let px = &mut out[col * 8..col * 8 + 8];
            if bmm {
                let byte = mem.graphics(bitmap + vc * 8 + rc, rom);
                // Set pixels (hires) and pairs 01 (multicolour) take the
                // character's high hue and the attribute's low luminance; clear
                // pixels and pairs 10 the others. Measured on VICE `xplus4`.
                let one = ((attr << 4) & 0x70) | (code >> 4);
                let zero = (attr & 0x70) | (code & 0x0f);
                if mcm {
                    let colors = [bg(0), one, zero, bg(1)];
                    for i in 0..4 {
                        let c = colors[usize::from((byte >> (6 - 2 * i)) & 3)];
                        px[2 * i] = c;
                        px[2 * i + 1] = c;
                    }
                } else {
                    for (i, p) in px.iter_mut().enumerate() {
                        *p = if byte & (0x80 >> i) != 0 { one } else { zero };
                    }
                }
                continue;
            }
            let (glyph, back, mut reverse) = if ecm {
                (u16::from(code & 0x3f), bg(usize::from(code >> 6)), false)
            } else if all_256 {
                (u16::from(code), bg(0), false)
            } else {
                // No reverse characters in multicolour mode (VICE `xplus4`).
                (u16::from(code & 0x7f), bg(0), code & 0x80 != 0 && !mcm)
            };
            let mut byte = mem.graphics(charset + glyph * 8 + rc, rom);
            let fore = attr & 0x7f;
            if mcm && attr & 0x08 != 0 && !ecm {
                let colors = [bg(0), bg(1), bg(2), attr & 0x77];
                for i in 0..4 {
                    let c = colors[usize::from((byte >> (6 - 2 * i)) & 3)];
                    px[2 * i] = c;
                    px[2 * i + 1] = c;
                }
                continue;
            }
            if attr & 0x80 != 0 && !flash_on {
                byte = 0;
            }
            // No cursor in extended colour or multicolour mode.
            if vc == cursor && flash_on && !mcm && !ecm {
                reverse = !reverse;
            }
            if reverse {
                byte = !byte;
            }
            for (i, p) in px.iter_mut().enumerate() {
                *p = if byte & (0x80 >> i) != 0 { fore } else { back };
            }
        }
    }

    /// Register read without side effects. `keys` is what the keyboard and
    /// joysticks pull low on the $FF08 inputs.
    pub fn peek(&self, reg: u8, keys: u8) -> u8 {
        let reg = usize::from(reg & 0x3f);
        match reg {
            0x00..=0x05 => {
                let t = self.timers[reg / 2];
                if reg & 1 == 0 {
                    t as u8
                } else {
                    (t >> 8) as u8
                }
            }
            KEYBOARD => keys,
            IRQ_FLAGS => {
                let any = if self.irq() { 0x80 } else { 0 };
                // Bits 0, 5 and 2 (the light pen, not wired) read 1, as on
                // VICE `xplus4`.
                self.irq_flags | any | 0x25
            }
            IRQ_MASK => self.irq_mask | (self.raster_compare >> 8) as u8 | 0xa0,
            RASTER_CMP => self.raster_compare as u8,
            RASTER_HI => (self.line >> 8) as u8 | 0xfe,
            RASTER_LO => self.line as u8,
            HPOS => {
                let c = u16::from(self.cycle) + 114 - u16::from(HCOUNT_ZERO);
                ((c * 2) % 228) as u8
            }
            VSUB => (self.flash << 3) | self.rc | 0x80,
            0x3e | 0x3f => 0xff,
            0x20..=0x3d => 0xff,
            _ => self.regs[reg],
        }
    }

    /// $FF13 as read: bit 0 tells whether the ROM is on.
    pub fn peek_charset(&self, rom_on: bool) -> u8 {
        (self.regs[CHARSET] & 0xfe) | u8::from(rom_on)
    }

    pub fn write(&mut self, reg: u8, value: u8) {
        let reg = usize::from(reg & 0x3f);
        match reg {
            0x00..=0x05 => {
                let t = reg / 2;
                if reg & 1 == 0 {
                    // Low byte: the timer stops.
                    self.timers[t] = (self.timers[t] & 0xff00) | u16::from(value);
                    if t == 0 {
                        self.timer1_latch = (self.timer1_latch & 0xff00) | u16::from(value);
                    }
                    self.running[t] = false;
                } else {
                    // High byte: the timer starts.
                    self.timers[t] = (self.timers[t] & 0x00ff) | (u16::from(value) << 8);
                    if t == 0 {
                        self.timer1_latch = (self.timer1_latch & 0x00ff) | (u16::from(value) << 8);
                    }
                    self.running[t] = true;
                }
            }
            IRQ_FLAGS => self.irq_flags &= !value,
            IRQ_MASK => {
                self.irq_mask = value & 0x5e;
                self.raster_compare = (self.raster_compare & 0xff) | (u16::from(value & 1) << 8);
            }
            RASTER_CMP => self.raster_compare = (self.raster_compare & 0x100) | u16::from(value),
            RASTER_HI => self.line = (self.line & 0xff) | (u16::from(value & 1) << 8),
            RASTER_LO => self.line = (self.line & 0x100) | u16::from(value),
            VSUB => {
                self.rc = value & 0x07;
                self.flash = (value >> 3) & 0x0f;
            }
            _ => self.regs[reg] = value,
        }
    }

    /// Value latched by a write to $FF08 (joystick selection).
    pub fn keyboard_latch(&self) -> u8 {
        self.regs[KEYBOARD]
    }

    /// What the debugger shows, read without side effects. `keys` is what
    /// $FF08 reads; $FF13 bit 0 (ROM on) is set by the memory.
    pub fn view(&self, keys: u8) -> TedView {
        let (voice_high, noise) = self.sound.outputs();
        TedView {
            regs: std::array::from_fn(|r| self.peek(r as u8, keys)),
            timers_running: self.running,
            voice_high,
            noise,
            rom_on: false,
            banks: 0,
        }
    }
}

/// The TED and the memory map of a C16 or Plus/4, for the debugger.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TedView {
    /// $FF00-$FF1F as the CPU reads them.
    pub regs: [u8; 0x20],
    /// Timers 1-3 counting.
    pub timers_running: [bool; 3],
    /// Square-wave levels of the two voices, and the noise output.
    pub voice_high: [bool; 2],
    pub noise: bool,
    /// ROM visible at $8000-$FFFF, and the ROM banks (bits 0-1 at $8000,
    /// bits 2-3 at $C000).
    pub rom_on: bool,
    pub banks: u8,
}

/// Position of a C64 key on the matrix of the Plus/4 (column = bit of the
/// $FD30 latch, row = bit read at $FF08), when it has one. The keys keep
/// their place but for the function and cursor keys, £, @, + and -.
pub fn key_position(key: crate::keyboard::C64Key) -> Option<(u8, u8)> {
    use crate::keyboard::C64Key::*;
    Some(match key {
        InstDel => (0, 0),
        Return => (0, 1),
        Pound => (0, 2),
        F7 | Help => (0, 3),
        F1 => (0, 4),
        F3 => (0, 5),
        F5 => (0, 6),
        At => (0, 7),
        CursorDown | Down => (5, 0),
        Up => (5, 3),
        Minus => (5, 6),
        Left => (6, 0),
        CursorRight | Right => (6, 3),
        Escape => (6, 4),
        Plus => (6, 6),
        ClrHome => (7, 1),
        RightShift => (1, 7),
        LeftArrow | UpArrow => return None,
        k => {
            let (col, row) = k.matrix();
            if col >= 8 {
                return None;
            }
            (col, row)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem(ram: &[u8; 0x10000]) -> TedMemory<'_> {
        TedMemory {
            ram,
            ram_mask: 0xffff,
            rom_low: None,
            rom_high: None,
        }
    }

    #[test]
    fn timers_count_down_and_interrupt() {
        let ram = Box::new([0u8; 0x10000]);
        let m = mem(&ram);
        let mut ted = Ted::default();
        ted.write(0x0a, IRQ_TIMER[0]);
        ted.write(0x00, 10);
        ted.write(0x01, 0);
        // The timers count at single clock: one count every other cycle.
        for _ in 0..18 {
            ted.tick(&m);
        }
        assert!(!ted.irq());
        ted.tick(&m);
        assert!(ted.irq());
        // Timer 1 starts again from its latch on its next count.
        ted.tick(&m);
        ted.tick(&m);
        assert_eq!(ted.peek(0x00, 0xff), 10);
        ted.write(0x09, IRQ_TIMER[0]);
        assert!(!ted.irq());
    }

    #[test]
    fn view_reads_the_registers_without_side_effects() {
        let ram = Box::new([0u8; 0x10000]);
        let m = mem(&ram);
        let mut ted = Ted::default();
        ted.write(0x15, 0x71);
        ted.write(0x0e, 0x40);
        ted.write(0x00, 10);
        ted.write(0x01, 0);
        ted.write(0x0a, IRQ_TIMER[0]);
        for _ in 0..40 {
            ted.tick(&m);
        }
        assert!(ted.irq());
        let view = ted.view(0xfe);
        assert_eq!(view.regs[0x15], 0x71);
        assert_eq!(view.regs[0x0e], 0x40);
        assert_eq!(view.regs[0x08], 0xfe);
        assert!(view.timers_running[0]);
        assert_eq!(view.regs[0x09] & IRQ_TIMER[0], IRQ_TIMER[0]);
        // Reading the view acknowledges nothing.
        assert!(ted.irq());
    }

    #[test]
    fn raster_interrupt_on_the_compared_line() {
        let ram = Box::new([0u8; 0x10000]);
        let m = mem(&ram);
        let mut ted = Ted::default();
        ted.write(0x0b, 100);
        ted.write(0x0a, IRQ_RASTER);
        while ted.raster_line() != 100 {
            assert!(!ted.irq());
            ted.tick(&m);
        }
        assert!(ted.irq());
        assert_eq!(ted.peek(0x1d, 0xff), 100);
    }

    #[test]
    fn a_frame_takes_the_lines_of_the_standard() {
        let ram = Box::new([0u8; 0x10000]);
        let m = mem(&ram);
        let mut ted = Ted::default();
        for _ in 0..Timing::TED_PAL.cycles_per_frame() {
            ted.tick(&m);
        }
        assert_eq!(ted.frame_count(), 1);
        assert_eq!((ted.raster_line(), ted.cycle_in_line()), (0, 0));
    }

    #[test]
    fn text_row_drawn_with_its_attribute_color() {
        // Video matrix at $0800 (attributes), characters at $0C00, a
        // character set in RAM at $2000 whose character 1 is all set.
        let mut ram = Box::new([0u8; 0x10000]);
        ram[0x0800] = 0x32; // luminance 3, hue 2
        ram[0x0c00] = 1;
        for r in 0..8 {
            ram[0x2008 + r] = 0xff;
        }
        let m = mem(&ram);
        let mut ted = Ted::default();
        ted.write(0x06, 0x1b);
        ted.write(0x07, 0x08);
        ted.write(0x13, 0x20);
        ted.write(0x14, 0x08);
        ted.write(0x15, 0x71);
        ted.write(0x19, 0x00);
        for _ in 0..Timing::TED_PAL.cycles_per_frame() * 2 {
            ted.tick(&m);
        }
        let t = &Timing::TED_PAL;
        let row = t.frame_row(WINDOW_25.0).unwrap();
        let at = row * t.frame_width + LEFT_BORDER;
        assert_eq!(
            &ted.frame()[at - 1..at + 9],
            &[0, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x71]
        );
        assert_eq!(row, 40);
    }

    #[test]
    fn every_c64_matrix_key_but_two_has_a_place() {
        use crate::keyboard::C64Key::*;
        let mut seen = std::collections::HashSet::new();
        for k in [
            InstDel,
            Return,
            CursorRight,
            F7,
            F1,
            F3,
            F5,
            CursorDown,
            Num3,
            W,
            A,
            Num4,
            Z,
            S,
            E,
            LeftShift,
            Num5,
            R,
            D,
            Num6,
            C,
            F,
            T,
            X,
            Num7,
            Y,
            G,
            Num8,
            B,
            H,
            U,
            V,
            Num9,
            I,
            J,
            Num0,
            M,
            K,
            O,
            N,
            Plus,
            P,
            L,
            Minus,
            Period,
            Colon,
            At,
            Comma,
            Pound,
            Asterisk,
            Semicolon,
            ClrHome,
            Equals,
            Slash,
            Num1,
            Ctrl,
            Num2,
            Space,
            Commodore,
            Q,
            RunStop,
        ] {
            let p = key_position(k).expect("placed");
            assert!(seen.insert(p), "{k:?} shares {p:?}");
        }
        assert_eq!(seen.len(), 61);
    }

    #[test]
    fn palette_has_black_and_grey_levels() {
        let p = palette();
        assert_eq!(p[0x70], [0, 0, 0]);
        let grey = p[0x71];
        assert!(grey[0] == grey[1] && grey[1] == grey[2] && grey[0] > 200);
        assert!(p[0x11][0] < p[0x71][0]);
        // Grey levels and two colours as VICE `xplus4` shows them.
        let greys: Vec<u8> = (0..8).map(|l| p[l * 16 + 1][0]).collect();
        assert_eq!(greys, [32, 48, 64, 80, 120, 144, 192, 255]);
        assert_eq!(p[0x12], [110, 23, 16]);
        assert_eq!(p[0x06], [21, 10, 174]);
    }
}
