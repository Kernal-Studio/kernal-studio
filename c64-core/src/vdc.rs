//! VDC 8563 of the C128 (decision 0021): the 80-column chip, emulated at
//! register level, not to the cycle. The CPU reaches it through two
//! addresses: $D600 selects a register (write) or gives the status (read),
//! $D601 reads or writes the selected register. The chip has its own 16 KB
//! of RAM (flat C128), read and written through registers 18, 19 (update
//! address) and 31 (data), with block fill and block copy.

/// Size of the VDC RAM on the flat C128.
pub const VDC_RAM_SIZE: usize = 0x4000;

/// Number of registers (R0-R36).
pub const REGISTERS: usize = 37;

/// Bits that read back as 1 in each register (unused bits).
const UNUSED: [u8; REGISTERS] = [
    0x00, 0x00, 0x00, 0x00, 0x00, 0xe0, 0x00, 0x00, 0xfc, 0xe0, 0x80, 0xe0, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xe0, 0x00, 0x00, 0x00, 0x00, 0x1f, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0xf0,
];

/// Chip version in the low bits of the status register (8563, flat C128).
const VERSION: u8 = 1;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Vdc {
    /// Selected register ($D600 write, bits 0-5).
    pub select: u8,
    #[serde(with = "crate::snapshot::big_array")]
    pub regs: [u8; REGISTERS],
    pub ram: Box<[u8]>,
}

impl Default for Vdc {
    fn default() -> Self {
        Self::new()
    }
}

impl Vdc {
    pub fn new() -> Self {
        Self {
            select: 0,
            regs: [0; REGISTERS],
            ram: vec![0; VDC_RAM_SIZE].into_boxed_slice(),
        }
    }

    /// Reset: the registers are not changed by the RESET line on a real
    /// chip; the KERNAL loads them all at start.
    pub fn reset(&mut self) {
        self.select = 0;
    }

    /// Status read at $D600: bit 7 ready (always: block operations end at
    /// once), bit 5 vertical blanking (given by the machine: the VDC is not
    /// emulated to the cycle), bits 0-2 the version.
    pub fn status(&self, vblank: bool) -> u8 {
        0x80 | if vblank { 0x20 } else { 0 } | VERSION
    }

    /// Update address (R18 high, R19 low).
    pub fn update_address(&self) -> u16 {
        u16::from_be_bytes([self.regs[18], self.regs[19]])
    }

    fn set_update_address(&mut self, addr: u16) {
        let [hi, lo] = addr.to_be_bytes();
        self.regs[18] = hi;
        self.regs[19] = lo;
    }

    fn ram_at(&self, addr: u16) -> u8 {
        self.ram[addr as usize % VDC_RAM_SIZE]
    }

    fn set_ram(&mut self, addr: u16, value: u8) {
        self.ram[addr as usize % VDC_RAM_SIZE] = value;
    }

    /// Read at $D600/$D601 (`addr` & 1), with the side effects of a CPU read
    /// (reading R31 advances the update address).
    pub fn read(&mut self, addr: u16, vblank: bool) -> u8 {
        let value = self.peek(addr, vblank);
        if addr & 1 == 1 && self.select == 31 {
            let at = self.update_address();
            // The data register holds the next byte once read.
            self.set_update_address(at.wrapping_add(1));
            self.regs[31] = self.ram_at(at.wrapping_add(1));
        }
        value
    }

    /// Same, without side effects.
    pub fn peek(&self, addr: u16, vblank: bool) -> u8 {
        if addr & 1 == 0 {
            return self.status(vblank);
        }
        let r = usize::from(self.select);
        match r {
            31 => self.ram_at(self.update_address()),
            _ if r < REGISTERS => self.regs[r] | UNUSED[r],
            _ => 0xff,
        }
    }

    /// Write at $D600/$D601.
    pub fn write(&mut self, addr: u16, value: u8) {
        if addr & 1 == 0 {
            self.select = value & 0x3f;
            return;
        }
        let r = usize::from(self.select);
        if r >= REGISTERS {
            return;
        }
        match r {
            31 => {
                let at = self.update_address();
                self.set_ram(at, value);
                self.regs[31] = value;
                self.set_update_address(at.wrapping_add(1));
            }
            30 => {
                self.regs[30] = value;
                self.block(value);
            }
            // Writing the update address loads the data register with the
            // byte there.
            18 | 19 => {
                self.regs[r] = value;
                self.regs[31] = self.ram_at(self.update_address());
            }
            _ => self.regs[r] = value,
        }
    }

    /// Block operation of `count` bytes (0 = 256) at the update address:
    /// copy from the block start (R32, R33) when R24 bit 7 is set, else fill
    /// with the data register.
    fn block(&mut self, count: u8) {
        let count = if count == 0 { 256 } else { u32::from(count) };
        let copy = self.regs[24] & 0x80 != 0;
        let mut to = self.update_address();
        let mut from = u16::from_be_bytes([self.regs[32], self.regs[33]]);
        let mut last = self.regs[31];
        for _ in 0..count {
            if copy {
                last = self.ram_at(from);
                from = from.wrapping_add(1);
            }
            self.set_ram(to, last);
            to = to.wrapping_add(1);
        }
        self.regs[31] = last;
        self.set_update_address(to);
        if copy {
            let [hi, lo] = from.to_be_bytes();
            self.regs[32] = hi;
            self.regs[33] = lo;
        }
        self.regs[30] = 0;
    }
}

/// Picture of the 80-column screen: colour indexes 0-15 of the RGBI
/// palette ([`RGBI`]), `width` × `height`, row by row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VdcFrame {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// RGBI colours of the VDC (as a CGA monitor shows them: colour 12 is
/// brown).
pub const RGBI: [[u8; 3]; 16] = [
    [0x00, 0x00, 0x00],
    [0x55, 0x55, 0x55],
    [0x00, 0x00, 0xaa],
    [0x55, 0x55, 0xff],
    [0x00, 0xaa, 0x00],
    [0x55, 0xff, 0x55],
    [0x00, 0xaa, 0xaa],
    [0x55, 0xff, 0xff],
    [0xaa, 0x00, 0x00],
    [0xff, 0x55, 0x55],
    [0xaa, 0x00, 0xaa],
    [0xff, 0x55, 0xff],
    [0xaa, 0x55, 0x00],
    [0xff, 0xff, 0x55],
    [0xaa, 0xaa, 0xaa],
    [0xff, 0xff, 0xff],
];

/// Border drawn around the displayed area, in pixels (left/right, top/bottom).
pub const BORDER: (usize, usize) = (16, 8);

impl Vdc {
    /// The displayed area as the registers describe it now (text or bitmap
    /// mode, attributes, cursor, blinking from `frame`), framed by a border
    /// of the background colour. Not cycle-exact: registers changed during a
    /// frame give one picture with their last values.
    pub fn render(&self, frame: u64) -> VdcFrame {
        let r = &self.regs;
        let columns = usize::from(r[1]).clamp(1, 100);
        let rows = usize::from(r[6]).clamp(1, 50);
        let char_lines = usize::from(r[9] & 0x1f) + 1;
        let shown_lines = (usize::from(r[23] & 0x1f) + 1).min(char_lines);
        let shown_width = usize::from(r[22] & 0x0f).clamp(1, 8);
        let bitmap = r[25] & 0x80 != 0;
        let attributes = r[25] & 0x40 != 0;
        let reverse_all = r[24] & 0x40 != 0;
        let background = r[26] & 0x0f;
        let plain_fg = r[26] >> 4;
        let word = |hi: usize| (u16::from(r[hi]) << 8) | u16::from(r[hi + 1]);
        let screen = word(12);
        let cursor = word(14);
        let attr_start = word(20);
        let charset = u16::from(r[28] & 0xe0) << 8;
        let stride = if char_lines > 16 { 32 } else { 16 };
        let row_step = columns as u16 + u16::from(r[27]);
        let blink_on = (frame / if r[24] & 0x20 != 0 { 32 } else { 16 }).is_multiple_of(2);
        let cursor_on = match (r[10] >> 5) & 3 {
            0 => true,
            1 => false,
            2 => (frame / 16).is_multiple_of(2),
            _ => (frame / 32).is_multiple_of(2),
        };
        let (cursor_first, cursor_last) = (usize::from(r[10] & 0x1f), usize::from(r[11] & 0x1f));
        let underline = usize::from(r[29] & 0x1f);

        let width = columns * 8 + 2 * BORDER.0;
        let height = rows * char_lines + 2 * BORDER.1;
        let mut pixels = vec![background; width * height];
        for row in 0..rows {
            for col in 0..columns {
                let cell = row as u16 * row_step + col as u16;
                let attr = if attributes {
                    self.ram_at(attr_start.wrapping_add(cell))
                } else {
                    plain_fg
                };
                let (mut fg, mut bg) =
                    (if attributes { attr & 0x0f } else { plain_fg }, background);
                if bitmap && attributes {
                    (fg, bg) = (attr >> 4, attr & 0x0f);
                }
                let code = self.ram_at(screen.wrapping_add(cell));
                let at_cursor = !bitmap && screen.wrapping_add(cell) == cursor;
                for line in 0..char_lines {
                    let mut bits = if bitmap {
                        let addr = screen
                            .wrapping_add((row * char_lines + line) as u16 * row_step)
                            .wrapping_add(col as u16);
                        self.ram_at(addr)
                    } else if line < shown_lines {
                        let alt = if attributes && attr & 0x80 != 0 {
                            0x1000
                        } else {
                            0
                        };
                        let glyph = charset
                            .wrapping_add(alt)
                            .wrapping_add(u16::from(code) * stride as u16);
                        self.ram_at(glyph.wrapping_add(line as u16))
                    } else {
                        0
                    };
                    if !bitmap && attributes {
                        if attr & 0x20 != 0 && line == underline {
                            bits = 0xff;
                        }
                        if attr & 0x10 != 0 && !blink_on {
                            bits = 0;
                        }
                        if attr & 0x40 != 0 {
                            bits = !bits;
                        }
                    }
                    if at_cursor && cursor_on && (cursor_first..=cursor_last).contains(&line) {
                        bits = !bits;
                    }
                    if reverse_all {
                        bits = !bits;
                    }
                    let y = BORDER.1 + row * char_lines + line;
                    let x0 = BORDER.0 + col * 8;
                    for px in 0..8 {
                        let on = px < shown_width && bits & (0x80 >> px) != 0;
                        pixels[y * width + x0 + px] = if on { fg } else { bg };
                    }
                }
            }
        }
        VdcFrame {
            width,
            height,
            pixels,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(v: &mut Vdc, r: u8, value: u8) {
        v.write(0xd600, r);
        v.write(0xd601, value);
    }

    #[test]
    fn data_register_advances_the_update_address() {
        let mut v = Vdc::new();
        assert_eq!(v.read(0xd600, false) & 0x80, 0x80, "ready");
        set(&mut v, 18, 0x10);
        set(&mut v, 19, 0x00);
        set(&mut v, 31, 0x41);
        set(&mut v, 31, 0x42);
        assert_eq!(&v.ram[0x1000..0x1002], &[0x41, 0x42]);
        assert_eq!(v.update_address(), 0x1002);
        set(&mut v, 18, 0x10);
        set(&mut v, 19, 0x00);
        v.write(0xd600, 31);
        assert_eq!(v.read(0xd601, false), 0x41);
        assert_eq!(v.read(0xd601, false), 0x42);
    }

    #[test]
    fn block_fill_and_copy() {
        let mut v = Vdc::new();
        set(&mut v, 18, 0x00);
        set(&mut v, 19, 0x00);
        set(&mut v, 24, 0x00);
        set(&mut v, 31, 0x20); // first byte, then 9 more
        set(&mut v, 30, 9);
        assert!(v.ram[..10].iter().all(|&b| b == 0x20));
        assert_eq!(v.ram[10], 0);
        assert_eq!(v.update_address(), 10);
        set(&mut v, 24, 0x80);
        set(&mut v, 32, 0x00);
        set(&mut v, 33, 0x00);
        set(&mut v, 18, 0x08);
        set(&mut v, 19, 0x00);
        set(&mut v, 30, 0); // 256 bytes
        assert!(v.ram[0x800..0x80a].iter().all(|&b| b == 0x20));
        assert_eq!(v.update_address(), 0x900);
    }

    #[test]
    fn unused_bits_read_as_1() {
        let mut v = Vdc::new();
        set(&mut v, 36, 0x05);
        v.write(0xd600, 36);
        assert_eq!(v.read(0xd601, false), 0xf5);
        v.write(0xd600, 40);
        assert_eq!(v.read(0xd601, false), 0xff);
    }

    #[test]
    fn text_with_attributes_is_drawn() {
        let mut v = Vdc::new();
        for (r, value) in [
            (1, 80),
            (6, 25),
            (9, 7),
            (10, 0x20),
            (20, 0x08),
            (21, 0),
            (22, 0x78),
            (23, 8),
            (25, 0x40),
            (26, 0x00),
            (28, 0x20),
            (29, 7),
        ] {
            v.regs[r] = value;
        }
        // "A" (code 1) in white at the top left, its glyph a full first line.
        v.ram[0] = 1;
        v.ram[0x0800] = 0x0f;
        v.ram[0x2000 + 16] = 0xff;
        // Second cell reversed: a blank glyph becomes the foreground colour.
        v.ram[1] = 0x20;
        v.ram[0x0801] = 0x40 | 0x03;
        let f = v.render(0);
        assert_eq!((f.width, f.height), (640 + 32, 200 + 16));
        let at = |x: usize, y: usize| f.pixels[(y + BORDER.1) * f.width + x + BORDER.0];
        assert_eq!(at(0, 0), 15);
        assert_eq!(at(0, 1), 0);
        assert_eq!(at(9, 3), 3);
        assert_eq!(f.pixels[0], 0, "border");
    }
}
