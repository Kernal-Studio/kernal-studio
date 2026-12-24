//! What a C128 adds to the C64 (decision 0021): the MMU 8722, a second
//! bank of 64 KB of RAM, a second kilobyte of colour RAM, the extended
//! keyboard lines and the VDC 8563. [`crate::memory::Memory`] holds it when
//! the machine is a C128.

/// RAM bank of the CPU and of the VIC-II, ROM configuration, shared RAM and
/// relocated pages 0 and 1.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Mmu {
    /// Configuration register ($D500, $FF00).
    pub cr: u8,
    /// Preconfiguration registers A-D ($D501-$D504): a write to $FF01-$FF04
    /// copies one of them into the configuration register.
    pub pcr: [u8; 4],
    /// Mode configuration ($D505): bit 0 8502 (1) or Z80 (0), bit 3 fast
    /// serial direction, bit 6 C64 mode. Bits 4, 5 (GAME, EXROM) and 7
    /// (40/80 key) are inputs.
    pub mcr: u8,
    /// RAM configuration ($D506): bits 0-1 shared size, bit 2 shared at the
    /// bottom, bit 3 at the top, bits 6-7 RAM bank of the VIC-II.
    pub rcr: u8,
    /// Page 0 and page 1 pointers: (page, bank) in force.
    pub p0: (u8, u8),
    pub p1: (u8, u8),
    /// High bytes written to $D508/$D50A, taken when the low byte is
    /// written.
    pub p0h_latch: u8,
    pub p1h_latch: u8,
}

/// Version register ($D50B): two 64 KB banks, MMU version 0.
pub const MMU_VERSION: u8 = 0x20;

/// What the CPU finds at an address in C128 mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    /// RAM of a bank (0 or 1), at an address of that bank.
    Ram(u8, u16),
    /// BASIC 7.0 low ($4000-$7FFF), offset in its ROM.
    BasicLo(u16),
    /// BASIC 7.0 high ($8000-$BFFF).
    BasicHi(u16),
    /// KERNAL and screen editor ($C000-$FFFF), offset in its ROM.
    Kernal(u16),
    /// Character ROM at $D000-$DFFF (I/O off, KERNAL on).
    Chargen(u16),
    /// Chips at $D000-$DFFF.
    Io,
    /// MMU registers at $FF00-$FF04.
    MmuHigh,
    /// Function ROM socket with nothing in it.
    Empty,
}

impl Default for Mmu {
    fn default() -> Self {
        Self::new()
    }
}

impl Mmu {
    /// State after reset: everything 0 (bank 0, every ROM, I/O), pages in
    /// place, 8502 selected (the Z80 is not emulated: it would start first
    /// and hand over to the 8502).
    pub fn new() -> Self {
        Self {
            cr: 0,
            pcr: [0; 4],
            mcr: 0x01,
            rcr: 0,
            p0: (0, 0),
            p1: (1, 0),
            p0h_latch: 0,
            p1h_latch: 0,
        }
    }

    /// Is the machine in C64 mode (MCR bit 6)?
    pub fn c64_mode(&self) -> bool {
        self.mcr & 0x40 != 0
    }

    /// Size of the shared RAM in bytes.
    fn shared_size(&self) -> u32 {
        [0x400, 0x1000, 0x2000, 0x4000][(self.rcr & 0x03) as usize]
    }

    /// RAM bank selected by bits 6-7 of a configuration (128 KB: bit 7 is
    /// not wired, banks 2 and 3 are banks 0 and 1).
    fn bank_of(cr: u8) -> u8 {
        (cr >> 6) & 1
    }

    /// RAM bank and address the CPU reaches for `addr` with the RAM of
    /// configuration bank `bank`: shared RAM, then the relocated pages.
    pub fn ram(&self, addr: u16, bank: u8) -> (u8, u16) {
        let page = (addr >> 8) as u8;
        let low = addr & 0x00ff;
        // Pages 0 and 1 go where their pointers say; the page they point to
        // takes their place (swapped), in the bank of the pointer.
        let relocated = match page {
            0 => Some(self.p0),
            1 => Some(self.p1),
            _ if (page, bank) == self.p0 || (page, 0) == self.p0 && self.shared(addr) => {
                Some((0, self.p0.1))
            }
            _ if (page, bank) == self.p1 || (page, 0) == self.p1 && self.shared(addr) => {
                Some((1, self.p1.1))
            }
            _ => None,
        };
        if let Some((p, b)) = relocated {
            let to = u16::from(p) << 8 | low;
            return (if self.shared(to) { 0 } else { b }, to);
        }
        (if self.shared(addr) { 0 } else { bank }, addr)
    }

    /// Is `addr` in the shared RAM (always bank 0)?
    fn shared(&self, addr: u16) -> bool {
        let size = self.shared_size();
        let addr = u32::from(addr);
        self.rcr & 0x04 != 0 && addr < size || self.rcr & 0x08 != 0 && addr >= 0x10000 - size
    }

    /// What the CPU reads at `addr` (C128 mode).
    pub fn area(&self, addr: u16) -> Area {
        let cr = self.cr;
        if (0xff00..=0xff04).contains(&addr) {
            return Area::MmuHigh;
        }
        let rom = match addr {
            0x4000..=0x7fff if cr & 0x02 == 0 => Some(Area::BasicLo(addr - 0x4000)),
            0x8000..=0xbfff => match (cr >> 2) & 3 {
                0 => Some(Area::BasicHi(addr - 0x8000)),
                1 | 2 => Some(Area::Empty),
                _ => None,
            },
            0xd000..=0xdfff if cr & 0x01 == 0 => Some(Area::Io),
            0xc000..=0xffff => match (cr >> 4) & 3 {
                0 if (0xd000..=0xdfff).contains(&addr) => Some(Area::Chargen(addr - 0xd000)),
                0 => Some(Area::Kernal(addr - 0xc000)),
                1 | 2 => Some(Area::Empty),
                _ => None,
            },
            _ => None,
        };
        rom.unwrap_or_else(|| {
            let (bank, at) = self.ram(addr, Self::bank_of(cr));
            Area::Ram(bank, at)
        })
    }

    /// Where a CPU write to `addr` lands (C128 mode): RAM under a ROM,
    /// or the chips.
    pub fn write_area(&self, addr: u16) -> Area {
        match self.area(addr) {
            a @ (Area::Io | Area::MmuHigh | Area::Ram(..)) => a,
            _ => {
                let (bank, at) = self.ram(addr, Self::bank_of(self.cr));
                Area::Ram(bank, at)
            }
        }
    }

    /// Register read at $D500-$D50B (`index` 0-11); `inputs` gives the
    /// levels of MCR bits 4, 5 and 7 (GAME, EXROM, 40/80 key).
    pub fn read(&self, index: u8, inputs: u8) -> u8 {
        match index {
            0 => self.cr,
            1..=4 => self.pcr[usize::from(index - 1)],
            5 => (self.mcr & 0x49) | (inputs & 0xb0) | 0x06,
            6 => self.rcr,
            7 => self.p0.0,
            8 => self.p0.1 | 0xf0,
            9 => self.p1.0,
            10 => self.p1.1 | 0xf0,
            11 => MMU_VERSION,
            _ => 0xff,
        }
    }

    /// Register write at $D500-$D50B.
    pub fn write(&mut self, index: u8, value: u8) {
        match index {
            0 => self.cr = value,
            1..=4 => self.pcr[usize::from(index - 1)] = value,
            5 => self.mcr = value,
            6 => self.rcr = value,
            7 => self.p0 = (value, self.p0h_latch & 0x01),
            8 => self.p0h_latch = value,
            9 => self.p1 = (value, self.p1h_latch & 0x01),
            10 => self.p1h_latch = value,
            _ => {}
        }
    }

    /// Write at $FF00-$FF04: the configuration register, or a load of a
    /// preconfiguration (the value written does not matter).
    pub fn write_high(&mut self, addr: u16, value: u8) {
        match addr {
            0xff00 => self.cr = value,
            0xff01..=0xff04 => self.cr = self.pcr[usize::from(addr - 0xff01)],
            _ => {}
        }
    }

    /// Read at $FF00-$FF04: the configuration, then the preconfigurations.
    pub fn read_high(&self, addr: u16) -> u8 {
        match addr {
            0xff00 => self.cr,
            _ => self.pcr[usize::from(addr - 0xff01) & 3],
        }
    }

    /// RAM bank the VIC-II reads (RCR bit 6).
    pub fn vic_bank(&self) -> u8 {
        (self.rcr >> 6) & 1
    }
}

/// The C128 part of the machine.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct C128 {
    pub mmu: Mmu,
    /// RAM bank 1 (bank 0 is `Memory::ram`).
    #[serde(with = "crate::snapshot::boxed_bytes")]
    pub ram1: Box<[u8; 0x10000]>,
    /// Second kilobyte of colour RAM (8502 port bits 0 and 1 choose the one
    /// the CPU and the VIC-II see).
    #[serde(with = "crate::snapshot::big_array")]
    pub color_ram1: [u8; 0x400],
    /// Extended keyboard lines written at $D02F (bits 0-2).
    pub key_lines: u8,
    /// $D030: bit 0 = 2 MHz, bit 1 = test.
    pub d030: u8,
    /// In 2 MHz mode: the first half of a 1 MHz cycle is done, the next
    /// CPU access ends that cycle.
    pub half_cycle: bool,
    pub vdc: crate::vdc::Vdc,
}

impl Default for C128 {
    fn default() -> Self {
        Self::new()
    }
}

impl C128 {
    pub fn new() -> Self {
        let mut ram1 = Box::new([0u8; 0x10000]);
        for (i, b) in ram1.iter_mut().enumerate() {
            *b = if i & 0x40 == 0 { 0x00 } else { 0xff };
        }
        Self {
            mmu: Mmu::new(),
            ram1,
            color_ram1: [0; 0x400],
            key_lines: 0xff,
            d030: 0xfc,
            half_cycle: false,
            vdc: crate::vdc::Vdc::new(),
        }
    }

    /// Hardware reset: the MMU and the VIC-II extra registers go back to
    /// their power-on state; RAM is kept.
    pub fn reset(&mut self) {
        self.mmu = Mmu::new();
        self.half_cycle = false;
        self.key_lines = 0xff;
        self.d030 = 0xfc;
        self.vdc.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configurations_select_roms_and_banks() {
        let mut m = Mmu::new();
        assert_eq!(m.area(0x4000), Area::BasicLo(0));
        assert_eq!(m.area(0x8000), Area::BasicHi(0));
        assert_eq!(m.area(0xc000), Area::Kernal(0));
        assert_eq!(m.area(0xd020), Area::Io);
        assert_eq!(m.area(0xff00), Area::MmuHigh);
        assert_eq!(m.area(0x1c01), Area::Ram(0, 0x1c01));
        // $3F: all RAM in bank 0; $7F: in bank 1; $3E: I/O kept.
        m.cr = 0x3f;
        assert_eq!(m.area(0x4000), Area::Ram(0, 0x4000));
        assert_eq!(m.area(0xd000), Area::Ram(0, 0xd000));
        assert_eq!(m.area(0xff00), Area::MmuHigh);
        m.cr = 0x7f;
        assert_eq!(m.area(0x8000), Area::Ram(1, 0x8000));
        m.cr = 0x3e;
        assert_eq!(m.area(0xd000), Area::Io);
        // Bank 3 is bank 1 on a 128 KB machine.
        m.cr = 0xff;
        assert_eq!(m.area(0x8000), Area::Ram(1, 0x8000));
        // I/O off with the KERNAL: the character ROM at $D000.
        m.cr = 0x01;
        assert_eq!(m.area(0xd800), Area::Chargen(0x800));
        // Writes go to the RAM of the bank under the ROMs.
        m.cr = 0x40;
        assert_eq!(m.write_area(0x4000), Area::Ram(1, 0x4000));
    }

    #[test]
    fn shared_ram_is_bank_0() {
        let mut m = Mmu::new();
        m.cr = 0x7f;
        m.rcr = 0x04 | 0x01; // 4 KB at the bottom
        assert_eq!(m.area(0x0fff), Area::Ram(0, 0x0fff));
        assert_eq!(m.area(0x1000), Area::Ram(1, 0x1000));
        m.rcr = 0x08; // 1 KB at the top
        assert_eq!(m.area(0xfc00), Area::Ram(0, 0xfc00));
        assert_eq!(m.area(0xfbff), Area::Ram(1, 0xfbff));
    }

    #[test]
    fn pages_0_and_1_are_relocated_and_swapped() {
        let mut m = Mmu::new();
        m.cr = 0x3f;
        // High byte first, taken with the low byte.
        m.write(8, 0x01);
        assert_eq!(m.p0, (0, 0), "not yet");
        m.write(7, 0x20);
        assert_eq!(m.p0, (0x20, 1));
        assert_eq!(m.area(0x0012), Area::Ram(1, 0x2012));
        assert_eq!(m.read(7, 0), 0x20);
        // The target page shows page 0 in its place, in the bank of the
        // pointer.
        m.cr = 0x7f;
        assert_eq!(m.area(0x2012), Area::Ram(1, 0x0012));
        m.cr = 0x3f;
        assert_eq!(m.area(0x2012), Area::Ram(0, 0x2012));
    }

    #[test]
    fn preconfigurations_load_the_configuration() {
        let mut m = Mmu::new();
        m.write(2, 0x3f);
        m.write_high(0xff02, 0);
        assert_eq!(m.cr, 0x3f);
        assert_eq!(m.read(11, 0), MMU_VERSION);
    }
}
