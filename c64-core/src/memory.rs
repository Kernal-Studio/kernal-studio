//! C64 memory: 64 KB of RAM, BASIC/KERNAL/CHARGEN ROMs, I/O area, and the
//! 6510 processor port ($00/$01) that selects the configuration.
//!
//! Without a cartridge (EXROM and GAME lines at 1), only the LORAM (0),
//! HIRAM (1) and CHAREN (2) bits of the port matter:
//!
//! | Area          | Visible                                             |
//! |---------------|-----------------------------------------------------|
//! | $A000-$BFFF   | BASIC if LORAM and HIRAM, otherwise RAM             |
//! | $D000-$DFFF   | RAM if LORAM=HIRAM=0, otherwise I/O if CHAREN, otherwise CHARGEN |
//! | $E000-$FFFF   | KERNAL if HIRAM, otherwise RAM                      |
//!
//! Writes always go to RAM, except in the I/O area when it is visible.
//!
//! A cartridge changes the map through its EXROM and GAME lines (see
//! [`crate::cartridge`]): ROML at $8000 when LORAM and HIRAM are set (8K and
//! 16K), ROMH at $A000 in place of BASIC when HIRAM is set (16K), and in
//! Ultimax mode a fixed map whatever the port says.

use c64_i18n::tr;

use crate::bus::Bus;
use crate::cartridge::{CartLines, Cartridge};
use crate::cia::Cia;
use crate::keyboard::Keyboard;
use crate::vic::{Vic, VicMemory};

mod ted_bus;
pub use ted_bus::TedPart;

pub const BASIC_SIZE: usize = 0x2000;
pub const KERNAL_SIZE: usize = 0x2000;
pub const CHARGEN_SIZE: usize = 0x1000;
/// C128 ROMs: KERNAL with the screen editor ($C000-$FFFF), BASIC 7.0 low
/// ($4000-$7FFF) and high ($8000-$BFFF), 16 KB each; character ROM 8 KB.
pub const C128_ROM_SIZE: usize = 0x4000;
pub const C128_CHARGEN_SIZE: usize = 0x2000;
/// Each ROM of the C16 and Plus/4: KERNAL, BASIC 3.5, 3-plus-1 halves.
pub const TED_ROM_SIZE: usize = 0x4000;

pub const LORAM: u8 = 0x01;
pub const HIRAM: u8 = 0x02;
pub const CHAREN: u8 = 0x04;

/// Value read on the port pins configured as inputs: bits 0-2 pulled up to
/// 1 by resistors, bit 4 (cassette key) at 1 when no key is pressed, bit 5
/// (motor) at 0.
const PORT_INPUT_PINS: u8 = 0x17;
/// Cassette key sense on the port.
const PORT_CASSETTE_SENSE: u8 = 0x10;

/// What the CPU sees at a given address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Region {
    Ram,
    Basic,
    Kernal,
    Chargen,
    Io,
    /// Cartridge ROM at $8000 (ROML).
    RomL,
    /// Cartridge ROM at $A000 or $E000 (ROMH).
    RomH,
    /// Nothing answers (Ultimax mode): reads give the byte left on the bus.
    Open,
}

impl Region {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ram => "RAM",
            Self::Basic => "BASIC",
            Self::Kernal => "KERNAL",
            Self::Chargen => "CHARGEN",
            Self::Io => tr!("I/O"),
            Self::RomL => "ROML",
            Self::RomH => "ROMH",
            Self::Open => tr!("Unmapped"),
        }
    }

    /// Region visible at `addr` for a port configuration (effective LORAM,
    /// HIRAM, CHAREN bits), the ROMs present and the cartridge lines.
    pub fn at(addr: u16, banking: u8, roms: RomPresence, lines: CartLines) -> Self {
        if lines.ultimax() {
            return match addr {
                0x0000..=0x0fff => Self::Ram,
                0x8000..=0x9fff => Self::RomL,
                0xd000..=0xdfff => Self::Io,
                0xe000..=0xffff => Self::RomH,
                _ => Self::Open,
            };
        }
        let lo = banking & LORAM != 0;
        let hi = banking & HIRAM != 0;
        let cart = !lines.exrom;
        let mode_16k = cart && !lines.game;
        match addr {
            0x8000..=0x9fff if cart && lo && hi => Self::RomL,
            0xa000..=0xbfff if mode_16k => {
                if hi {
                    Self::RomH
                } else {
                    Self::Ram
                }
            }
            0xa000..=0xbfff if lo && hi && roms.basic => Self::Basic,
            0xd000..=0xdfff if lo || hi => {
                if banking & CHAREN != 0 {
                    Self::Io
                // In 16K mode the PLA only shows CHARGEN with HIRAM.
                } else if roms.chargen && (hi || !mode_16k) {
                    Self::Chargen
                } else {
                    Self::Ram
                }
            }
            0xe000..=0xffff if hi && roms.kernal => Self::Kernal,
            _ => Self::Ram,
        }
    }
}

/// Loaded ROMs. A missing ROM shows the RAM underneath, which makes it
/// possible to use the emulator without the ROMs to test machine code.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct RomPresence {
    pub basic: bool,
    pub kernal: bool,
    pub chargen: bool,
    /// DOS of the 1541: without it, no disk drive on the serial bus.
    pub drive: bool,
    /// The four ROMs of the C128 mode (KERNAL, BASIC low and high,
    /// characters): without them, no C128.
    pub c128: bool,
    /// KERNAL (PAL) and BASIC 3.5 of the C16 and Plus/4.
    pub ted: bool,
    /// DOS of the 1551: without it, no parallel drive on a C16 or Plus/4.
    pub dos1551: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RomError {
    BadSize {
        name: &'static str,
        expected: usize,
        actual: usize,
    },
}

impl std::fmt::Display for RomError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadSize {
                name,
                expected,
                actual,
            } => f.write_str(&tr!(
                "{name} ROM: wrong size ({actual} bytes, {expected} expected)",
                name = name,
                actual = actual,
                expected = expected
            )),
        }
    }
}

impl std::error::Error for RomError {}

#[derive(Clone, Default)]
pub struct Roms {
    basic: Option<Box<[u8]>>,
    kernal: Option<Box<[u8]>>,
    chargen: Option<Box<[u8]>>,
    drive: Option<Box<[u8]>>,
    pub(crate) c128_kernal: Option<Box<[u8]>>,
    pub(crate) c128_basic_lo: Option<Box<[u8]>>,
    pub(crate) c128_basic_hi: Option<Box<[u8]>>,
    pub(crate) c128_chargen: Option<Box<[u8]>>,
    pub(crate) plus4_kernal: Option<Box<[u8]>>,
    pub(crate) plus4_kernal_ntsc: Option<Box<[u8]>>,
    pub(crate) plus4_basic: Option<Box<[u8]>>,
    pub(crate) plus4_function_lo: Option<Box<[u8]>>,
    pub(crate) plus4_function_hi: Option<Box<[u8]>>,
    pub(crate) dos1551: Option<Box<[u8]>>,
}

fn check(name: &'static str, data: Vec<u8>, expected: usize) -> Result<Box<[u8]>, RomError> {
    if data.len() != expected {
        return Err(RomError::BadSize {
            name,
            expected,
            actual: data.len(),
        });
    }
    Ok(data.into_boxed_slice())
}

impl Roms {
    pub fn basic(&self) -> Option<&[u8]> {
        self.basic.as_deref()
    }

    pub fn kernal(&self) -> Option<&[u8]> {
        self.kernal.as_deref()
    }

    pub fn chargen(&self) -> Option<&[u8]> {
        self.chargen.as_deref()
    }

    pub fn set_basic(&mut self, data: Vec<u8>) -> Result<(), RomError> {
        self.basic = Some(check("BASIC", data, BASIC_SIZE)?);
        Ok(())
    }

    pub fn set_kernal(&mut self, data: Vec<u8>) -> Result<(), RomError> {
        self.kernal = Some(check("KERNAL", data, KERNAL_SIZE)?);
        Ok(())
    }

    pub fn set_chargen(&mut self, data: Vec<u8>) -> Result<(), RomError> {
        self.chargen = Some(check("CHARGEN", data, CHARGEN_SIZE)?);
        Ok(())
    }

    pub fn drive(&self) -> Option<&[u8]> {
        self.drive.as_deref()
    }

    /// DOS ROM of the 1541 (16 KB).
    pub fn set_drive(&mut self, data: Vec<u8>) -> Result<(), RomError> {
        self.drive = Some(check("1541", data, crate::drive::DRIVE_ROM_SIZE)?);
        Ok(())
    }

    /// C128 KERNAL and screen editor (16 KB, $C000-$FFFF).
    pub fn set_c128_kernal(&mut self, data: Vec<u8>) -> Result<(), RomError> {
        self.c128_kernal = Some(check("C128 KERNAL", data, C128_ROM_SIZE)?);
        Ok(())
    }

    /// BASIC 7.0, low part (16 KB, $4000-$7FFF).
    pub fn set_c128_basic_lo(&mut self, data: Vec<u8>) -> Result<(), RomError> {
        self.c128_basic_lo = Some(check("C128 BASIC LO", data, C128_ROM_SIZE)?);
        Ok(())
    }

    /// BASIC 7.0, high part (16 KB, $8000-$BFFF).
    pub fn set_c128_basic_hi(&mut self, data: Vec<u8>) -> Result<(), RomError> {
        self.c128_basic_hi = Some(check("C128 BASIC HI", data, C128_ROM_SIZE)?);
        Ok(())
    }

    /// Character ROM of the C128 (8 KB).
    pub fn set_c128_chargen(&mut self, data: Vec<u8>) -> Result<(), RomError> {
        self.c128_chargen = Some(check("C128 CHARGEN", data, C128_CHARGEN_SIZE)?);
        Ok(())
    }

    /// KERNAL of the C16 and Plus/4, PAL (318004-05), 16 KB.
    pub fn set_plus4_kernal(&mut self, data: Vec<u8>) -> Result<(), RomError> {
        self.plus4_kernal = Some(check("Plus/4 KERNAL", data, TED_ROM_SIZE)?);
        Ok(())
    }

    /// KERNAL of the NTSC machines (318005-05), 16 KB.
    pub fn set_plus4_kernal_ntsc(&mut self, data: Vec<u8>) -> Result<(), RomError> {
        self.plus4_kernal_ntsc = Some(check("Plus/4 KERNAL NTSC", data, TED_ROM_SIZE)?);
        Ok(())
    }

    /// BASIC 3.5 (318006-01), 16 KB.
    pub fn set_plus4_basic(&mut self, data: Vec<u8>) -> Result<(), RomError> {
        self.plus4_basic = Some(check("Plus/4 BASIC", data, TED_ROM_SIZE)?);
        Ok(())
    }

    /// 3-plus-1 programs of the Plus/4, low half (317053-01) at $8000.
    pub fn set_plus4_function_lo(&mut self, data: Vec<u8>) -> Result<(), RomError> {
        self.plus4_function_lo = Some(check("Plus/4 3-plus-1 LO", data, TED_ROM_SIZE)?);
        Ok(())
    }

    /// 3-plus-1, high half (317054-01) at $C000.
    pub fn set_plus4_function_hi(&mut self, data: Vec<u8>) -> Result<(), RomError> {
        self.plus4_function_hi = Some(check("Plus/4 3-plus-1 HI", data, TED_ROM_SIZE)?);
        Ok(())
    }

    /// DOS of the 1551 (318008-01), 16 KB.
    pub fn set_dos1551(&mut self, data: Vec<u8>) -> Result<(), RomError> {
        self.dos1551 = Some(check("1551", data, crate::drive::DRIVE_ROM_SIZE)?);
        Ok(())
    }

    /// Names of the ROMs a TED machine needs on `standard` that are not
    /// loaded (the 3-plus-1 ROMs are optional).
    pub fn missing_ted(&self, standard: crate::VideoStandard) -> Vec<&'static str> {
        let kernal = match standard {
            crate::VideoStandard::Pal => ("Plus/4 KERNAL", self.plus4_kernal.is_some()),
            crate::VideoStandard::Ntsc => ("Plus/4 KERNAL NTSC", self.plus4_kernal_ntsc.is_some()),
        };
        [kernal, ("Plus/4 BASIC", self.plus4_basic.is_some())]
            .into_iter()
            .filter(|(_, there)| !there)
            .map(|(name, _)| name)
            .collect()
    }

    /// Names of the C128 ROMs that are not loaded.
    pub fn missing_c128(&self) -> Vec<&'static str> {
        [
            ("C128 KERNAL", self.c128_kernal.is_some()),
            ("C128 BASIC LO", self.c128_basic_lo.is_some()),
            ("C128 BASIC HI", self.c128_basic_hi.is_some()),
            ("C128 CHARGEN", self.c128_chargen.is_some()),
        ]
        .into_iter()
        .filter(|(_, there)| !there)
        .map(|(name, _)| name)
        .collect()
    }

    /// Asked at each memory access: no list of names here.
    pub fn presence(&self) -> RomPresence {
        RomPresence {
            basic: self.basic.is_some(),
            kernal: self.kernal.is_some(),
            chargen: self.chargen.is_some(),
            drive: self.drive.is_some(),
            c128: self.c128_kernal.is_some()
                && self.c128_basic_lo.is_some()
                && self.c128_basic_hi.is_some()
                && self.c128_chargen.is_some(),
            ted: self.plus4_kernal.is_some() && self.plus4_basic.is_some(),
            dos1551: self.dos1551.is_some(),
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Memory {
    #[serde(with = "crate::snapshot::boxed_bytes")]
    pub ram: Box<[u8; 0x10000]>,
    /// Color RAM ($D800-$DBFF): 1024 nybbles.
    #[serde(with = "crate::snapshot::boxed_bytes")]
    pub color_ram: Box<[u8; 0x400]>,
    pub vic: Vic,
    pub cia1: Cia,
    pub cia2: Cia,
    pub sid: crate::sid::Sid,
    /// PC inputs: not in snapshots.
    #[serde(skip)]
    pub keyboard: Keyboard,
    /// Mains phase in cycles × mains frequency: one TOD pulse each time it
    /// reaches the clock frequency.
    pub(crate) tod_phase: u64,
    /// Cycles during which the CPU was stalled by the VIC-II, not yet counted.
    pub(crate) stolen_cycles: u64,
    /// CPU accesses that took only half a 1 MHz cycle (2 MHz mode of the
    /// C128), since the last [`Memory::take_stolen_cycles`].
    #[serde(skip)]
    pub(crate) fast_accesses: u64,
    /// IRQ line at the end of the cycle before the CPU's current access (for
    /// the branches that poll interrupts one cycle earlier).
    pub(crate) irq_before_last_access: bool,
    /// Same for the NMI line. Only read at the end of the instruction that
    /// set it, so never needed in a snapshot.
    #[serde(skip)]
    pub(crate) nmi_before_last_access: bool,
    /// I/O registers not emulated yet: plain read-back memory, until the
    /// chips are there.
    #[serde(with = "crate::snapshot::boxed_bytes")]
    pub(crate) io_regs: Box<[u8; 0x1000]>,
    #[serde(skip)]
    pub(crate) roms: Roms,
    /// Port data direction register ($00): 1 = output.
    pub port_ddr: u8,
    /// Port data register ($01).
    pub port_data: u8,
    /// C64 cycles matching the drive clock, to keep the drive in step. Not
    /// in snapshots: it follows the drive.
    #[serde(skip)]
    pub(crate) clock: u64,
    /// 1541 on the serial bus, if its ROM is there. Saved apart in the
    /// snapshots (it holds the disk).
    #[serde(skip)]
    pub drive: Option<Box<crate::drive::Drive>>,
    /// The drive switched off: it keeps its disk here, off the bus. A host
    /// setting, not in snapshots.
    #[serde(skip)]
    pub(crate) parked_drive: Option<Box<crate::drive::Drive>>,
    #[serde(skip)]
    pub(crate) drive_off: bool,
    /// Datasette on the cassette port, always there. Saved apart in the
    /// snapshots (it holds the tape).
    #[serde(skip)]
    pub datasette: crate::tape::Datasette,
    /// Cartridge on the expansion port. Its ROM is not in the snapshots,
    /// its bank and lines are, apart.
    #[serde(skip)]
    pub(crate) cartridge: Option<Box<Cartridge>>,
    /// Last value written to $D7FF, the "debug cart" of VICE's test
    /// programs (0 = passed, $FF = failed). Only observed by the tests; the
    /// write still reaches the SID as on a real C64. Not in snapshots.
    #[serde(skip)]
    pub debug_cart: Option<u8>,
    /// What a C128 adds (decision 0021); `None` on a C64. Saved apart in
    /// the snapshots.
    #[serde(skip)]
    pub c128: Option<Box<crate::c128::C128>>,
    /// What a C16 or Plus/4 puts in place of the C64's chips (decision
    /// 0022); `None` on a C64 or C128. Saved apart in the snapshots.
    #[serde(skip)]
    pub ted: Option<Box<TedPart>>,
    /// 1551 on the parallel cable of a C16 or Plus/4 (decision 0023), with
    /// the computer clock and the drive cycle it started from. Saved apart
    /// in the snapshots.
    #[serde(skip)]
    pub(crate) d1551: Option<D1551Slot>,
    /// The project wants a 1551 rather than a 1541 on a TED machine. A host
    /// setting, not in snapshots.
    #[serde(skip)]
    pub(crate) want_1551: bool,
}

/// The 1551 and the clocks it follows.
pub(crate) struct D1551Slot {
    pub drive: Box<crate::drive::d1551::Drive1551>,
    /// Computer clock and drive cycle at the same moment.
    pub base: (u64, u64),
}

impl Default for Memory {
    fn default() -> Self {
        Self::new()
    }
}

impl Memory {
    /// Timing of the machine: that of its VIC-II.
    pub fn timing(&self) -> &'static crate::Timing {
        match &self.ted {
            Some(t) => t.ted.timing(),
            None => self.vic.timing(),
        }
    }

    /// Changes the video standard: a new VIC-II of that model, at power-on,
    /// and the clocks that follow it (SID, TOD, drive). The rest of the
    /// machine is left as it is: [`crate::C64::set_video_standard`] resets
    /// it, as when changing computers.
    pub fn set_video_standard(&mut self, standard: crate::VideoStandard) {
        if let Some(t) = &mut self.ted {
            **t = TedPart::new(t.machine, crate::ted::timing(standard));
        }
        let timing = crate::Timing::of(standard);
        if std::ptr::eq(timing, self.vic.timing()) {
            self.follow_machine_clock();
            return;
        }
        let model = self.vic.model;
        self.vic = Vic::with_timing(timing);
        self.vic.model = model;
        self.vic.power_on();
        self.set_clocks(timing);
    }

    /// Clocks that follow the video standard.
    fn set_clocks(&mut self, timing: &'static crate::Timing) {
        self.sid.set_clock_hz(timing.clock_hz);
        self.tod_phase = 0;
        self.follow_machine_clock();
    }

    /// The datasette and the drive follow the clock of the machine (a C64
    /// of either standard, or a TED machine): call after changing it.
    pub(crate) fn follow_machine_clock(&mut self) {
        let timing = self.timing();
        if let Some(t) = &mut self.ted {
            self.datasette.set_ted_clock(u64::from(timing.clock_hz));
            // A new TED makes sound at the rate asked of the machine.
            let sound = t.ted.sound_mut();
            sound.set_sample_rate(self.sid.sample_rate, timing.clock_hz);
            sound.set_paused(self.sid.analog_paused);
        } else {
            self.datasette.set_video_standard(timing.standard);
        }
        self.drive_clock_origin();
        let clock = self.clock;
        if let Some(s) = &mut self.d1551 {
            s.base = (clock, s.drive.cycles());
        }
    }

    /// Memory at power-on. RAM is filled with the alternating pattern of
    /// 64-byte blocks at $00 and $FF seen on C64s.
    pub fn new() -> Self {
        let mut ram = Box::new([0u8; 0x10000]);
        for (i, b) in ram.iter_mut().enumerate() {
            *b = if i & 0x40 == 0 { 0x00 } else { 0xff };
        }
        Self {
            ram,
            color_ram: Box::new([0; 0x400]),
            vic: {
                let mut vic = Vic::new();
                vic.power_on();
                vic
            },
            cia1: Cia::new(),
            cia2: Cia::new(),
            sid: crate::sid::Sid::default(),
            keyboard: Keyboard::default(),
            tod_phase: 0,
            stolen_cycles: 0,
            fast_accesses: 0,
            irq_before_last_access: false,
            nmi_before_last_access: false,
            io_regs: Box::new([0; 0x1000]),
            roms: Roms::default(),
            port_ddr: 0,
            port_data: 0,
            clock: 0,
            drive: None,
            parked_drive: None,
            drive_off: false,
            datasette: crate::tape::Datasette::default(),
            cartridge: None,
            debug_cart: None,
            c128: None,
            ted: None,
            d1551: None,
            want_1551: false,
        }
    }

    pub fn cartridge(&self) -> Option<&Cartridge> {
        self.cartridge.as_deref()
    }

    pub fn cartridge_mut(&mut self) -> Option<&mut Cartridge> {
        self.cartridge.as_deref_mut()
    }

    /// Plugs a cartridge in (or takes it out) and returns the previous one.
    /// The machine must be reset afterwards, as after switching it off and
    /// on.
    pub fn set_cartridge(&mut self, cart: Option<Cartridge>) -> Option<Cartridge> {
        std::mem::replace(&mut self.cartridge, cart.map(Box::new)).map(|c| *c)
    }

    /// EXROM and GAME lines on the expansion port.
    pub fn cart_lines(&self) -> CartLines {
        self.cartridge
            .as_ref()
            .map_or(CartLines::NONE, |c| c.lines())
    }

    pub fn roms(&self) -> &Roms {
        &self.roms
    }

    /// Last complete image of the machine's video chip: VIC-II colors 0-15,
    /// or TED colors 0-127 (luminance × 16 + hue) on a C16 or Plus/4.
    pub fn frame(&self) -> &[u8] {
        match &self.ted {
            Some(t) => t.ted.frame(),
            None => self.vic.frame(),
        }
    }

    /// Image being drawn (see [`Memory::frame`]).
    pub fn frame_in_progress(&self) -> Vec<u8> {
        match &self.ted {
            Some(t) => t.ted.frame_in_progress().to_vec(),
            None => self.vic.frame_in_progress(),
        }
    }

    pub fn frame_count(&self) -> u64 {
        match &self.ted {
            Some(t) => t.ted.frame_count(),
            None => self.vic.frame_count(),
        }
    }

    /// Raster line and cycle of the beam.
    pub fn beam(&self) -> (u16, u8) {
        match &self.ted {
            Some(t) => (t.ted.raster_line(), t.ted.cycle_in_line()),
            None => (self.vic.raster_line(), self.vic.cycle_in_line()),
        }
    }

    /// The computer emulated.
    pub fn machine(&self) -> crate::Machine {
        if let Some(t) = &self.ted {
            t.machine
        } else if self.c128.is_some() {
            crate::Machine::C128
        } else {
            crate::Machine::C64
        }
    }

    /// Takes the state of a snapshot, keeping the current ROMs, keyboard and
    /// audio settings.
    pub(crate) fn restore_from(&mut self, mut saved: Memory, standard: crate::VideoStandard) {
        let roms = std::mem::take(&mut self.roms);
        let keyboard = std::mem::take(&mut self.keyboard);
        let mut sid = std::mem::take(&mut self.sid);
        sid.restore_from(std::mem::take(&mut saved.sid));
        let drive = self.drive.take();
        let parked = self.parked_drive.take();
        let drive_off = self.drive_off;
        let datasette = std::mem::take(&mut self.datasette);
        let cartridge = self.cartridge.take();
        let c128 = self.c128.take();
        let ted = self.ted.take();
        let d1551 = self.d1551.take();
        let want_1551 = self.want_1551;
        // Kept unless the snapshot says otherwise (see `load_state`).
        let vic_model = self.vic.model();
        let pen = self.vic.pen;
        *self = saved;
        self.vic.set_model(vic_model);
        self.vic.pen = pen;
        self.cartridge = cartridge;
        self.c128 = c128;
        self.ted = ted;
        self.d1551 = d1551;
        self.want_1551 = want_1551;
        self.datasette = datasette;
        self.parked_drive = parked;
        self.drive_off = drive_off;
        self.roms = roms;
        self.keyboard = keyboard;
        self.sid = sid;
        self.drive = drive;
        let timing = crate::Timing::of(standard);
        self.vic.set_timing(timing);
        self.sid.set_clock_hz(timing.clock_hz);
        self.follow_machine_clock();
        self.update_keyboard_lines();
    }

    /// The drive and the C64 clock it follows, for a snapshot.
    pub(crate) fn drive_state(&self) -> Option<(u64, &crate::drive::Drive)> {
        self.drive.as_deref().map(|d| (self.clock, d))
    }

    /// Replaces the drive by one saved in a snapshot (its ROM is the
    /// current one), with the C64 clock it follows; `None` keeps a reset
    /// drive, with its disk.
    pub(crate) fn restore_drive(&mut self, saved: Option<(u64, Box<crate::drive::Drive>)>) {
        // Switched off: its disk is the one to keep.
        if self.drive.is_none() {
            self.drive = self.parked_drive.take();
        }
        let Some(rom) = self.roms.drive.clone() else {
            self.drive = None;
            return;
        };
        match saved {
            Some((clock, mut d)) => {
                d.set_rom(rom);
                self.drive = Some(d);
                self.clock = clock;
            }
            None => {
                let disk = self.drive.as_mut().and_then(|d| d.insert(None));
                let mut d = Box::new(crate::drive::Drive::new(rom));
                d.insert(disk);
                self.drive = Some(d);
                self.drive_clock_origin();
            }
        }
        if self.drive_off {
            self.parked_drive = self.drive.take();
        }
        self.update_serial_bus();
    }

    /// Switches the drive on or off. Off, it is not on the bus (a C64
    /// without a drive, faster to emulate) and keeps its disk; switched on,
    /// it starts from its power-on state.
    pub fn set_drive_power(&mut self, on: bool) {
        if on == !self.drive_off {
            return;
        }
        self.drive_off = !on;
        if on {
            if let Some(mut d) = self.parked_drive.take() {
                d.reset();
                self.drive = Some(d);
                self.drive_clock_origin();
            }
        } else {
            self.parked_drive = self.drive.take();
        }
        self.update_serial_bus();
    }

    /// Sound samples per second of the machine's sound chip (SID, or TED);
    /// 0: none made.
    pub fn set_sample_rate(&mut self, rate: u32) {
        self.sid.set_sample_rate(rate);
        let clock = self.timing().clock_hz;
        if let Some(t) = &mut self.ted {
            t.ted.sound_mut().set_sample_rate(rate, clock);
        }
    }

    /// Samples made by the machine's sound chip since the last call.
    pub fn take_samples(&mut self) -> Vec<f32> {
        match &mut self.ted {
            Some(t) => {
                self.sid.take_samples();
                t.ted.sound_mut().take_samples()
            }
            None => self.sid.take_samples(),
        }
    }

    /// No sound computed (warp): the machine reads nothing of it.
    pub fn set_sound_paused(&mut self, paused: bool) {
        self.sid.analog_paused = paused;
        if let Some(t) = &mut self.ted {
            t.ted.sound_mut().set_paused(paused);
        }
    }

    pub fn drive_power(&self) -> bool {
        !self.drive_off
    }

    /// The drive, switched on or not (to change its disk).
    pub fn any_drive_mut(&mut self) -> Option<&mut crate::drive::Drive> {
        self.drive
            .as_deref_mut()
            .or(self.parked_drive.as_deref_mut())
    }

    pub fn any_drive(&self) -> Option<&crate::drive::Drive> {
        self.drive.as_deref().or(self.parked_drive.as_deref())
    }

    /// The drive appears or disappears with its ROM; a drive that stays
    /// keeps its disk and its state.
    pub fn set_roms(&mut self, roms: Roms) {
        match (&roms.drive, self.drive.is_some()) {
            (Some(rom), _) => {
                let disk = self.drive.as_mut().and_then(|d| d.insert(None));
                let mut d = Box::new(crate::drive::Drive::new(rom.clone()));
                d.insert(disk);
                self.drive = Some(d);
                self.drive_clock_origin();
            }
            (None, true) => self.drive = None,
            (None, false) => {}
        }
        if roms.drive.is_none() {
            self.parked_drive = None;
        }
        if self.drive_off && self.drive.is_some() {
            if let (Some(old), Some(new)) = (self.parked_drive.as_mut(), self.drive.as_mut()) {
                new.insert(old.insert(None));
            }
            self.parked_drive = self.drive.take();
        }
        self.roms = roms;
        self.update_1551();
        self.update_serial_bus();
    }

    /// Puts the 1551 on the cable or takes it off: it is there on a TED
    /// machine whose project asks for it, when its ROM is loaded. A drive
    /// that stays keeps its state; a new one gets the old one's disk.
    pub(crate) fn update_1551(&mut self) {
        let wanted = self.ted.is_some() && self.want_1551;
        match (&self.roms.dos1551, wanted, self.d1551.is_some()) {
            (Some(rom), true, false) => {
                let drive = Box::new(crate::drive::d1551::Drive1551::new(rom.clone()));
                self.d1551 = Some(D1551Slot {
                    base: (self.clock, drive.cycles()),
                    drive,
                });
            }
            (_, false, true) | (None, _, true) => self.d1551 = None,
            _ => {}
        }
    }

    /// The 1551 for a snapshot: computer cycles since its base, its base
    /// cycle, the drive.
    pub(crate) fn d1551_state(&self) -> Option<((u64, u64), &crate::drive::d1551::Drive1551)> {
        self.d1551
            .as_ref()
            .map(|s| ((self.clock.wrapping_sub(s.base.0), s.base.1), &*s.drive))
    }

    /// Puts back the 1551 of a snapshot (with the current ROM), placed on
    /// the computer clock as it is now restored; `None` takes it off.
    /// Without its ROM, there is none.
    pub(crate) fn restore_1551(
        &mut self,
        saved: Option<((u64, u64), crate::drive::d1551::Drive1551)>,
    ) {
        self.d1551 = match (saved, &self.roms.dos1551) {
            (Some(((since, d0), mut drive)), Some(rom)) => {
                drive.set_rom(rom.clone());
                Some(D1551Slot {
                    drive: Box::new(drive),
                    base: (self.clock.wrapping_sub(since), d0),
                })
            }
            _ => None,
        };
    }

    /// Chooses the 1551 for a C16 or Plus/4 (in place of the 1541 on the
    /// serial bus, which the KERNAL leaves aside when it finds the 1551).
    pub fn set_use_1551(&mut self, on: bool) {
        self.want_1551 = on;
        self.update_1551();
    }

    pub fn d1551(&self) -> Option<&crate::drive::d1551::Drive1551> {
        self.d1551.as_ref().map(|s| &*s.drive)
    }

    pub fn d1551_mut(&mut self) -> Option<&mut crate::drive::d1551::Drive1551> {
        self.d1551.as_mut().map(|s| &mut *s.drive)
    }

    /// Runs the 1551 up to the computer's clock.
    pub(crate) fn sync_1551(&mut self) {
        let hz = u128::from(self.timing().clock_hz);
        let clock = self.clock;
        if let Some(slot) = &mut self.d1551 {
            let (c0, d0) = slot.base;
            let target = d0
                + (u128::from(clock.wrapping_sub(c0)) * u128::from(crate::drive::d1551::CLOCK_HZ)
                    / hz) as u64;
            slot.drive.run_until(target);
        }
    }

    /// Drive cycle matching the C64 clock.
    fn drive_target(&self) -> u64 {
        (u128::from(self.clock) * u128::from(crate::drive::DRIVE_CLOCK_HZ)
            / u128::from(self.timing().clock_hz)) as u64
    }

    /// Makes the drive clock start from the current C64 clock.
    fn drive_clock_origin(&mut self) {
        // The drive counts its own cycles: shift the C64 clock instead.
        if let Some(d) = &self.drive {
            let drive = u128::from(d.cycles());
            self.clock = (drive * u128::from(self.timing().clock_hz)
                / u128::from(crate::drive::DRIVE_CLOCK_HZ)) as u64;
        }
    }

    /// Lets the drive catch up with the C64, and updates what the C64 reads
    /// on the bus.
    pub fn sync_drive(&mut self) {
        self.sync_1551();
        if self.drive.is_none() {
            return;
        }
        let target = self.drive_target();
        if let Some(d) = &mut self.drive {
            d.run_until(target);
        }
        self.update_serial_bus();
    }

    pub fn rom_presence(&self) -> RomPresence {
        self.roms.presence()
    }

    /// Hardware reset: the port goes back to input (configuration $37 through
    /// the pull-up resistors). RAM is not cleared.
    pub fn reset(&mut self) {
        self.port_ddr = 0;
        self.port_data = 0;
        self.vic.reset();
        self.cia1.reset();
        self.cia2.reset();
        self.sid.reset();
        if let Some(c) = &mut self.cartridge {
            c.reset();
        }
        if let Some(c) = &mut self.c128 {
            c.reset();
        }
        if let Some(t) = &mut self.ted {
            t.reset();
            // What VICE `xplus4` shows on the first instruction.
            self.port_ddr = 0x0f;
            self.port_data = 0x08;
        }
        if let Some(d) = &mut self.drive {
            d.reset();
        }
        if let Some(s) = &mut self.d1551 {
            s.drive.reset();
        }
        self.update_keyboard_lines();
        self.update_serial_bus();
    }

    /// Serial bus without devices: the CLK (bit 4) and DATA (bit 5) outputs of
    /// CIA 2 port A go through open-collector inverters (7406); an output at 1
    /// pulls the line to 0, read back on bits 6 (CLK) and 7 (DATA). The lines
    /// are pulled up to 1 by resistors.
    ///
    /// With a drive, ATN (bit 3) goes to it too, and each line is low as
    /// soon as one side holds it.
    ///
    /// On a TED machine the lines come from the 7501's port: bit 0 DATA,
    /// bit 1 CLK and bit 2 ATN, through the same inverters. What the port
    /// reads back is kept in `cia2.pa_input` (bits 6 and 7), the CIA being
    /// absent there.
    pub(crate) fn update_serial_bus(&mut self) {
        let lines = if self.ted.is_some() {
            let out = self.port_data & self.port_ddr;
            crate::drive::C64Lines {
                atn: out & 0x04 != 0,
                clk: out & 0x02 != 0,
                data: out & 0x01 != 0,
            }
        } else {
            let out = self.cia2.port_a();
            crate::drive::C64Lines {
                atn: out & 0x08 != 0,
                clk: out & 0x10 != 0,
                data: out & 0x20 != 0,
            }
        };
        let now = self.drive_target();
        // The C64 writes at the end of its cycle: the drive sees the new
        // levels from its next cycle on. Without this cycle, 2-bit fast
        // loaders read their bits one slot late (decision 0018).
        let seen = now + 1;
        let (clk, data) = match &mut self.drive {
            Some(d) => {
                d.set_c64_lines(lines, seen);
                d.bus_lines_at(now)
            }
            None => (lines.clk, lines.data),
        };
        let mut input = 0xff;
        if clk {
            input &= !0x40;
        }
        if data {
            input &= !0x80;
        }
        self.cia2.pa_input = input;
    }

    /// Recomputes what the keyboard forces on the CIA 1 ports.
    pub(crate) fn update_keyboard_lines(&mut self) {
        let k_out = self.c128.as_ref().map_or(0xff, |c| c.key_lines);
        let (pa, pb) =
            self.keyboard
                .port_inputs_with(self.cia1.port_a(), self.cia1.port_b(), k_out);
        self.cia1.pa_input = pa;
        self.cia1.pb_input = pb;
        // PB4 is also the LP input of the VIC-II (joystick 1 fire, a light
        // pen, or the port driven low by a program).
        let low = self.cia1.port_b() & pb & 0x10 == 0;
        self.vic.set_light_pen_line(low);
    }

    /// IRQ line as it was one cycle before the end of the last instruction.
    pub fn irq_one_cycle_earlier(&self) -> bool {
        self.irq_before_last_access
    }

    /// NMI line as it was one cycle before the end of the last instruction.
    pub fn nmi_one_cycle_earlier(&self) -> bool {
        self.nmi_before_last_access
    }

    /// IRQ line to the CPU (all sources combined).
    pub fn irq(&self) -> bool {
        match &self.ted {
            Some(t) => t.ted.irq(),
            None => self.vic.irq() || self.cia1.irq(),
        }
    }

    /// NMI line to the CPU: CIA 2, the RESTORE key or a cartridge (freeze).
    pub fn nmi(&self) -> bool {
        // A TED machine has no NMI source, RESTORE included.
        self.ted.is_none()
            && (self.cia2.irq()
                || self.keyboard.restore()
                || self.cartridge.as_ref().is_some_and(|c| c.nmi()))
    }

    /// Freeze button of the cartridge; false if it has none.
    pub fn freeze_cartridge(&mut self) -> bool {
        self.cartridge.as_mut().is_some_and(|c| c.freeze())
    }

    /// Returns and resets the number of cycles stolen from the CPU.
    pub fn take_stolen_cycles(&mut self) -> u64 {
        std::mem::take(&mut self.stolen_cycles)
    }

    /// 16 KB bank seen by the VIC-II: bits 0-1 of CIA 2 port A, inverted.
    pub fn vic_bank(&self) -> u16 {
        (3 - (self.cia2.port_a() & 0x03) as u16) * 0x4000
    }

    /// Advances every chip by `cycles` 1 MHz cycles without the CPU (the
    /// time another processor held the bus: the Z80 of the C128 at power
    /// on, in a comparison with VICE).
    pub fn idle_cycles(&mut self, cycles: u64) {
        for _ in 0..cycles {
            if self.ted.is_some() {
                self.ted_tick();
            } else {
                self.tick();
            }
        }
    }

    /// One clock cycle for the chips.
    fn tick(&mut self) {
        self.clock += 1;
        let ultimax = self
            .cartridge
            .as_deref()
            .filter(|c| c.lines().ultimax())
            .map(|c| c.romh_bank());
        let mem = match self.c128.as_deref().filter(|c| !c.mmu.c64_mode()) {
            Some(c) => VicMemory {
                ram: if c.mmu.vic_bank() == 1 {
                    &c.ram1
                } else {
                    &self.ram
                },
                chargen: self
                    .roms
                    .c128_chargen
                    .as_deref()
                    .map(|c| &c[CHARGEN_SIZE..]),
                chargen_off: (self.port_data | !self.port_ddr) & CHAREN != 0,
                color_ram: if (self.port_data | !self.port_ddr) & 0x02 != 0 {
                    &c.color_ram1
                } else {
                    &self.color_ram
                },
                bank: self.vic_bank(),
                ultimax,
            },
            None => VicMemory {
                ram: &self.ram,
                chargen: self.roms.chargen.as_deref(),
                chargen_off: false,
                color_ram: &self.color_ram,
                bank: self.vic_bank(),
                ultimax,
            },
        };
        self.vic.tick(&mem);
        if let Some(c) = &mut self.cartridge {
            c.tick();
        }
        if self.datasette.tick(self.port_read(), self.port_ddr) {
            self.cia1.flag();
        }
        self.cia1.tick();
        self.cia2.tick();
        self.sid.clock();
        // Mains (50 or 60 Hz) on the TOD pins of both CIAs.
        let timing = self.vic.timing();
        self.tod_phase += u64::from(timing.tod_hz);
        if self.tod_phase >= u64::from(timing.clock_hz) {
            self.tod_phase -= u64::from(timing.clock_hz);
            self.cia1.tod_pulse();
            self.cia2.tod_pulse();
        }
        self.keyboard.tick();
        self.keyboard.tick_pots(self.cia1.port_a());
        if self.keyboard.take_changed() {
            self.update_keyboard_lines();
        }
    }

    /// Advances the clock up to the cycle of a CPU access, waiting as long as
    /// the VIC-II holds the bus (badline).
    fn cpu_access_cycle(&mut self, addr: u16, write: Option<u8>) {
        self.irq_before_last_access = self.irq();
        self.nmi_before_last_access = self.nmi();
        // 2 MHz mode of the C128 (decision 0021): two CPU accesses per 1 MHz
        // cycle, except for the I/O chips, which the CPU reaches at 1 MHz.
        // The chips are ticked once per 1 MHz cycle.
        let fast = self.c128.as_ref().is_some_and(|c| c.d030 & 1 != 0);
        if fast && !self.io_at(addr) {
            let c = self.c128.as_deref_mut().expect("C128 part");
            c.half_cycle = !c.half_cycle;
            if c.half_cycle {
                self.fast_accesses += 1;
                return;
            }
        } else if let Some(c) = self.c128.as_deref_mut()
            && std::mem::take(&mut c.half_cycle)
        {
            // An I/O access waits for the end of the cycle begun.
            self.fast_accesses += 1;
        }
        self.access_tick(addr, write);
        while self.vic.blocks_cpu(write.is_some()) {
            self.access_tick(addr, write);
            self.stolen_cycles += 1;
        }
    }

    /// One clock cycle with the CPU ready to access `addr` (`write`: the value
    /// it writes): the VIC may read what the CPU has on the bus.
    fn access_tick(&mut self, addr: u16, write: Option<u8>) {
        self.tick();
        if self.vic.has_open_access() {
            let bus = write.unwrap_or_else(|| self.peek(addr));
            self.vic.complete_open_access(bus);
        }
    }

    /// Value read at $01: outputs = data register, inputs = pins.
    pub fn port_read(&self) -> u8 {
        if self.ted.is_some() {
            return self.ted_port_read();
        }
        let mut pins = PORT_INPUT_PINS;
        // 8502: bit 6 senses CAPS LOCK (1 = up).
        if self.c128.is_some() && !self.keyboard.caps_lock {
            pins |= 0x40;
        }
        if self.datasette.sense() {
            pins &= !PORT_CASSETTE_SENSE;
        }
        (self.port_data & self.port_ddr) | (pins & !self.port_ddr)
    }

    /// LORAM/HIRAM/CHAREN bits actually present on the pins (an input pin is
    /// pulled up to 1).
    pub fn banking(&self) -> u8 {
        (self.port_data | !self.port_ddr) & (LORAM | HIRAM | CHAREN)
    }

    pub fn region(&self, addr: u16) -> Region {
        if self.ted.is_some() {
            return self.ted_region(addr);
        }
        if let Some(c) = self.c128_mode() {
            use crate::c128::Area;
            return match c.mmu.area(addr) {
                Area::Ram(..) => Region::Ram,
                Area::BasicLo(_) | Area::BasicHi(_) => Region::Basic,
                Area::Kernal(_) => Region::Kernal,
                Area::Chargen(_) => Region::Chargen,
                Area::Io | Area::MmuHigh => Region::Io,
                Area::Empty => Region::Open,
            };
        }
        Region::at(
            addr,
            self.banking(),
            self.roms.presence(),
            self.cart_lines(),
        )
    }

    fn rom_byte(rom: &Option<Box<[u8]>>, offset: usize) -> u8 {
        rom.as_ref().map_or(0, |r| r[offset])
    }

    fn io_read(&self, addr: u16) -> u8 {
        if let Some(value) = self.c128_io_read(addr) {
            return value;
        }
        match addr {
            0xd000..=0xd3ff => self.vic.peek(addr),
            // Potentiometers: from the control ports, through the 4066 switch.
            0xd400..=0xd7ff if matches!(addr & 0x1f, 0x19 | 0x1a) => {
                self.keyboard.pot(usize::from(addr & 1 == 0))
            }
            0xd400..=0xd7ff => self.sid.peek(addr),
            // Color RAM is 4 bits wide: the high nybble is whatever the VIC left on
            // the bus.
            0xd800..=0xdbff => {
                (self.color_ram[(addr - 0xd800) as usize] & 0x0f) | (self.vic.bus_value() & 0xf0)
            }
            0xdc00..=0xdcff => self.cia1.peek(addr),
            0xdd00..=0xddff => self.cia2.peek(addr),
            // I/O 1 and 2: the cartridge, if it answers; otherwise the bus keeps
            // the VIC's byte.
            0xde00..=0xdfff => self
                .cartridge
                .as_ref()
                .and_then(|c| c.io_read(addr))
                .unwrap_or_else(|| self.vic.bus_value()),
            _ => self.io_regs[(addr - 0xd000) as usize],
        }
    }

    fn io_write(&mut self, addr: u16, value: u8) {
        if self.c128_io_write(addr, value) {
            return;
        }
        match addr {
            0xd000..=0xd3ff => self.vic.write(addr, value),
            0xd400..=0xd7ff => {
                if addr == 0xd7ff {
                    self.debug_cart = Some(value);
                }
                self.sid.write(addr, value);
            }
            0xd800..=0xdbff => self.color_ram[(addr - 0xd800) as usize] = value & 0x0f,
            0xdc00..=0xdcff => {
                self.cia1.write(addr, value);
                // Ports or directions changed: the keyboard responds differently.
                if addr & 0x0f < 4 {
                    self.update_keyboard_lines();
                }
            }
            0xdd00..=0xddff => {
                self.cia2.write(addr, value);
                if addr & 0x0f == 0 || addr & 0x0f == 2 {
                    self.update_serial_bus();
                }
            }
            0xde00..=0xdfff => {
                if let Some(c) = &mut self.cartridge {
                    c.io_write(addr, value);
                }
            }
            _ => self.io_regs[(addr - 0xd000) as usize] = value,
        }
    }

    /// Copy of the 64 KB as the CPU sees them (banking applied).
    pub fn cpu_view(&self) -> Box<[u8; 0x10000]> {
        let mut view = self.ram.clone();
        // On a C64 the banking is by blocks of 4 KB: those that show RAM are already there.
        let blocks = self.ted.is_none() && self.c128_mode().is_none();
        for (n, block) in view.as_chunks_mut::<0x1000>().0.iter_mut().enumerate() {
            let base = (n * 0x1000) as u16;
            if blocks && self.region(base) == Region::Ram {
                continue;
            }
            for (b, addr) in block.iter_mut().zip(base..=u16::MAX) {
                *b = self.peek(addr);
            }
        }
        // Processor port.
        view[0] = self.peek(0);
        view[1] = self.peek(1);
        view
    }
}

impl Memory {
    /// The C128 part, when the machine is in C128 mode (not in its C64
    /// mode).
    fn c128_mode(&self) -> Option<&crate::c128::C128> {
        self.c128.as_deref().filter(|c| !c.mmu.c64_mode())
    }

    /// Registers that only a C128 has in the I/O area ($D02F, $D030, MMU
    /// at $D500, VDC at $D600), and its second kilobyte of colour RAM.
    fn c128_io_read(&self, addr: u16) -> Option<u8> {
        let c = self.c128.as_deref()?;
        Some(match addr {
            0xd000..=0xd3ff if addr & 0x3f == 0x2f => c.key_lines | 0xf8,
            0xd000..=0xd3ff if addr & 0x3f == 0x30 => c.d030 | 0xfc,
            0xd500..=0xd5ff if !c.mmu.c64_mode() => {
                c.mmu.read((addr & 0xff) as u8, self.mmu_inputs())
            }
            0xd600..=0xd6ff if !c.mmu.c64_mode() => c.vdc.peek(addr, self.vdc_vblank()),
            0xd800..=0xdbff if !c.mmu.c64_mode() && self.cpu_color_bank() == 1 => {
                (c.color_ram1[(addr - 0xd800) as usize] & 0x0f) | (self.vic.bus_value() & 0xf0)
            }
            _ => return None,
        })
    }

    /// Writes to the registers of [`Memory::c128_io_read`]; false when the
    /// address is not one of them.
    fn c128_io_write(&mut self, addr: u16, value: u8) -> bool {
        let color_bank = self.cpu_color_bank();
        let Some(c) = self.c128.as_deref_mut() else {
            return false;
        };
        match addr {
            0xd000..=0xd3ff if addr & 0x3f == 0x2f => {
                c.key_lines = value & 0x07;
                self.update_keyboard_lines();
            }
            0xd000..=0xd3ff if addr & 0x3f == 0x30 => c.d030 = value & 0x03,
            0xd500..=0xd5ff if !c.mmu.c64_mode() => c.mmu.write((addr & 0xff) as u8, value),
            0xd600..=0xd6ff if !c.mmu.c64_mode() => c.vdc.write(addr, value),
            0xd800..=0xdbff if !c.mmu.c64_mode() && color_bank == 1 => {
                c.color_ram1[(addr - 0xd800) as usize] = value & 0x0f
            }
            _ => return false,
        }
        true
    }

    /// Vertical blanking of the VDC, approximated from the VIC-II raster
    /// (both draw 50 frames a second on a PAL machine).
    fn vdc_vblank(&self) -> bool {
        let line = self.vic.raster_line();
        let timing = self.vic.timing();
        line < timing.first_visible_line || line > timing.last_visible_line()
    }

    /// Levels of the MMU inputs (MCR bits 4, 5, 7): GAME, EXROM from the
    /// cartridge port, the 40/80 DISPLAY key (1 = up).
    fn mmu_inputs(&self) -> u8 {
        let lines = self.cart_lines();
        let mut inputs = if self.keyboard.display_80 { 0 } else { 0x80 };
        if lines.game {
            inputs |= 0x10;
        }
        if lines.exrom {
            inputs |= 0x20;
        }
        inputs
    }

    /// Colour RAM kilobyte the CPU sees in C128 mode (port bit 0).
    fn cpu_color_bank(&self) -> u8 {
        self.c128_mode().map_or(0, |_| self.banking() & 1)
    }

    /// Byte of C128 RAM bank `bank` at `addr`.
    fn c128_ram(&self, bank: u8, addr: u16) -> u8 {
        match (bank, self.c128.as_deref()) {
            (1, Some(c)) => c.ram1[addr as usize],
            _ => self.ram[addr as usize],
        }
    }

    /// What the CPU reads at `addr` in C128 mode, without side effects.
    fn c128_peek(&self, c: &crate::c128::C128, addr: u16) -> u8 {
        use crate::c128::Area;
        match addr {
            0x0000 => return self.port_ddr,
            0x0001 => return self.port_read(),
            _ => {}
        }
        match c.mmu.area(addr) {
            Area::Ram(bank, at) => self.c128_ram(bank, at),
            Area::BasicLo(at) => Self::rom_byte(&self.roms.c128_basic_lo, at as usize),
            Area::BasicHi(at) => Self::rom_byte(&self.roms.c128_basic_hi, at as usize),
            Area::Kernal(at) => Self::rom_byte(&self.roms.c128_kernal, at as usize),
            // The upper 4 KB; the lower ones are the C64 set, for the C64 mode.
            Area::Chargen(at) => {
                Self::rom_byte(&self.roms.c128_chargen, CHARGEN_SIZE + at as usize)
            }
            Area::Io => self.io_read(addr),
            Area::MmuHigh => c.mmu.read_high(addr),
            Area::Empty => self.vic.bus_value(),
        }
    }

    /// A CPU write in C128 mode (the cycle has already been counted).
    fn c128_write(&mut self, addr: u16, value: u8) {
        use crate::c128::Area;
        let Some(c) = self.c128.as_deref_mut() else {
            return;
        };
        match c.mmu.write_area(addr) {
            Area::MmuHigh => c.mmu.write_high(addr, value),
            Area::Io => self.io_write(addr, value),
            Area::Ram(bank, at) => {
                // As on the C64, the processor port keeps its bytes and
                // RAM gets the VIC-II's byte.
                let value = if addr < 2 {
                    self.vic.bus_value()
                } else {
                    value
                };
                if bank == 1 {
                    c.ram1[at as usize] = value;
                } else {
                    self.ram[at as usize] = value;
                }
            }
            _ => {}
        }
    }

    /// Writes the RAM byte the CPU sees at `addr` (RAM bank and relocated
    /// pages of a C128 applied), without touching any chip: the debugger's
    /// memory editing.
    pub fn poke_cpu_ram(&mut self, addr: u16, value: u8) {
        let (bank, at) = match self.c128_mode() {
            Some(c) => match c.mmu.write_area(addr) {
                crate::c128::Area::Ram(bank, at) => (bank, at),
                _ => return,
            },
            None => (0, addr),
        };
        self.poke_ram(bank, at, value);
    }

    /// Writes a byte of RAM bank `bank` (1 only on a C128).
    pub fn poke_ram(&mut self, bank: u8, addr: u16, value: u8) {
        match (bank, self.c128.as_deref_mut()) {
            (1, Some(c)) => c.ram1[addr as usize] = value,
            _ => self.ram[addr as usize] = value,
        }
    }

    /// Writes the colour RAM nybble the CPU sees at $D800-$DBFF.
    pub fn poke_color_ram(&mut self, addr: u16, value: u8) {
        let at = usize::from(addr & 0x03ff);
        match (self.cpu_color_bank(), self.c128.as_deref_mut()) {
            (1, Some(c)) => c.color_ram1[at] = value & 0x0f,
            _ => self.color_ram[at] = value & 0x0f,
        }
    }

    /// Is `addr` in the I/O area for the CPU now?
    fn io_at(&self, addr: u16) -> bool {
        match self.c128_mode() {
            Some(c) => c.mmu.area(addr) == crate::c128::Area::Io,
            None => self.region(addr) == Region::Io,
        }
    }
}

impl Bus for Memory {
    fn read(&mut self, addr: u16) -> u8 {
        if self.ted.is_some() {
            self.ted_access_cycle();
            if addr == 0x0001 {
                self.sync_drive();
            } else if (0xfef0..=0xfeff).contains(&addr) {
                self.sync_1551();
            }
            return self.ted_peek(addr);
        }
        self.cpu_access_cycle(addr, None);
        // Reads with side effects (CIA ICR, VIC collisions) go through `read`.
        if (0xd000..=0xd3ff).contains(&addr) && self.io_at(addr) {
            if let Some(value) = self.c128_io_read(addr) {
                return value;
            }
            return self.vic.read(addr);
        }
        if (0xd600..=0xd6ff).contains(&addr) && self.c128_mode().is_some() && self.io_at(addr) {
            let vblank = self.vdc_vblank();
            if let Some(c) = self.c128.as_deref_mut() {
                return c.vdc.read(addr, vblank);
            }
        }
        if (0xdc00..=0xddff).contains(&addr) && self.io_at(addr) {
            if addr >= 0xdd00 {
                self.sync_drive();
            }
            return if addr < 0xdd00 {
                self.cia1.read(addr)
            } else {
                self.cia2.read(addr)
            };
        }
        let value = self.peek(addr);
        if self.c128_mode().is_some() {
            return value;
        }
        // Some cartridges react to reads of ROML or of I/O 1 (decision 0020).
        if self.cartridge.is_some() {
            let region = self.region(addr);
            if region == Region::RomL || (0xde00..=0xdeff).contains(&addr) && region == Region::Io {
                let bus = self.vic.bus_value();
                if let Some(c) = &mut self.cartridge {
                    c.read_access(addr, bus);
                }
            }
        }
        value
    }

    fn write(&mut self, addr: u16, value: u8) {
        if self.ted.is_some() {
            self.ted_access_cycle();
            self.ted_write(addr, value);
            return;
        }
        self.cpu_access_cycle(addr, Some(value));
        match addr {
            0x0000 => self.port_ddr = value,
            0x0001 => self.port_data = value,
            _ => {}
        }
        if self.c128_mode().is_some() {
            self.c128_write(addr, value);
            return;
        }
        let region = self.region(addr);
        if region == Region::Io {
            self.io_write(addr, value);
        } else if region == Region::Open || self.cart_lines().ultimax() && region != Region::Ram {
            // Ultimax: no RAM behind the cartridge, nothing behind the holes;
            // the cartridge receives what is written in its windows (flash).
            if let (Region::RomL | Region::RomH, Some(c)) = (region, &mut self.cartridge) {
                c.rom_write(region == Region::RomH, true, addr, value);
            }
        } else if addr < 2 {
            // The 6510 keeps the value for its port and does not put it on the bus:
            // RAM receives the byte left by the VIC.
            self.ram[addr as usize] = self.vic.bus_value();
        } else {
            self.ram[addr as usize] = value;
            // In 8K and 16K modes the C64 RAM gets the byte, and the
            // cartridge too (Action Replay RAM).
            if let (Region::RomL | Region::RomH, Some(c)) = (region, &mut self.cartridge) {
                c.rom_write(region == Region::RomH, false, addr, value);
            }
        }
    }

    fn peek(&self, addr: u16) -> u8 {
        if self.ted.is_some() {
            return self.ted_peek(addr);
        }
        if let Some(c) = self.c128_mode() {
            return self.c128_peek(c, addr);
        }
        match addr {
            0x0000 => return self.port_ddr,
            0x0001 => return self.port_read(),
            _ => {}
        }
        match self.region(addr) {
            Region::Ram => self.ram[addr as usize],
            Region::Basic => Self::rom_byte(&self.roms.basic, (addr - 0xa000) as usize),
            Region::Kernal => Self::rom_byte(&self.roms.kernal, (addr - 0xe000) as usize),
            Region::Chargen => Self::rom_byte(&self.roms.chargen, (addr - 0xd000) as usize),
            Region::Io => self.io_read(addr),
            Region::RomL => self.cartridge.as_ref().map_or(0xff, |c| {
                if c.roml_with_c64_ram() {
                    c.roml(addr) | self.ram[addr as usize]
                } else {
                    c.roml(addr)
                }
            }),
            Region::RomH => self.cartridge.as_ref().map_or(0xff, |c| c.romh(addr)),
            Region::Open => self.vic.bus_value(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Recognizable test ROMs: each byte holds a marker.
    fn test_memory() -> Memory {
        let mut roms = Roms::default();
        roms.set_basic(vec![0xba; BASIC_SIZE]).unwrap();
        roms.set_kernal(vec![0xea; KERNAL_SIZE]).unwrap();
        roms.set_chargen(vec![0xc4; CHARGEN_SIZE]).unwrap();
        let mut mem = Memory::new();
        mem.set_roms(roms);
        mem.ram[0xa000] = 0x11;
        mem.ram[0xd400] = 0x22;
        mem.ram[0xe000] = 0x33;
        mem
    }

    #[test]
    fn the_cpu_view_is_what_the_cpu_reads() {
        let check = |mem: &Memory, what: &str| {
            let view = mem.cpu_view();
            for addr in 0..=u16::MAX {
                assert_eq!(
                    view[usize::from(addr)],
                    mem.peek(addr),
                    "{what} ${addr:04x}"
                );
            }
        };
        let mut mem = test_memory();
        for (addr, b) in mem.ram.iter_mut().enumerate() {
            *b = (addr ^ (addr >> 8)) as u8;
        }
        mem.write(0x0000, 0x2f);
        // Without a cartridge, then in 8K, 16K and Ultimax modes: (EXROM, GAME).
        for lines in [None, Some((0, 1)), Some((0, 0)), Some((1, 0))] {
            if let Some((exrom, game)) = lines {
                let crt = crate::cartridge::tests::crt(
                    0,
                    exrom,
                    game,
                    &[
                        (0, 0x8000, vec![0x5c; 0x2000]),
                        (0, 0xe000, vec![0x5d; 0x2000]),
                    ],
                );
                mem.set_cartridge(Some(Cartridge::from_crt(&crt).unwrap()));
            }
            for port in 0x30..=0x37 {
                mem.write(0x0001, port);
                check(&mem, &format!("{lines:?} port ${port:02x}"));
            }
        }
    }

    /// TOD clock of CIA 1 after `seconds` (× 10) of machine time: (seconds,
    /// tenths), with CRA bit 7 (50 Hz) as given.
    fn tod_after(standard: crate::VideoStandard, cra: u8, tenths: u64) -> (u8, u8) {
        let mut mem = Memory::new();
        mem.set_video_standard(standard);
        mem.write(0x0000, 0x2f);
        mem.write(0x0001, 0x37);
        mem.write(0xdc0e, cra);
        mem.write(0xdc0b, 0x01); // hours: stops the clock
        mem.write(0xdc08, 0x00); // tenths: starts it
        let cycles = u64::from(mem.timing().clock_hz) * tenths / 10;
        for _ in 0..cycles {
            mem.read(0x0002);
        }
        (mem.peek(0xdc09), mem.peek(0xdc08))
    }

    #[test]
    fn tod_follows_the_mains_of_the_standard() {
        use crate::VideoStandard::{Ntsc, Pal};
        // Right setting: one second per second.
        assert_eq!(tod_after(Pal, 0x80, 10), (0x01, 0));
        assert_eq!(tod_after(Ntsc, 0x00, 10), (0x01, 0));
        assert_eq!(tod_after(Ntsc, 0x00, 9), (0x00, 9));
        // 60 Hz mains counted as 50 Hz: the clock runs fast (1.2 s).
        assert_eq!(tod_after(Ntsc, 0x80, 10), (0x01, 2));
    }

    #[test]
    fn video_standard_sets_the_vic_and_the_clocks() {
        let mut mem = Memory::new();
        assert_eq!(mem.timing().standard, crate::VideoStandard::Pal);
        mem.set_video_standard(crate::VideoStandard::Ntsc);
        assert_eq!(mem.timing(), &crate::Timing::NTSC);
        assert_eq!(mem.vic.frame().len(), 384 * 247);
        assert_eq!(mem.sid.clock_hz(), 1_022_730);
        mem.set_video_standard(crate::VideoStandard::Pal);
        assert_eq!(mem.sid.clock_hz(), 985_248);
        assert_eq!(mem.vic.frame().len(), 384 * 272);
    }

    /// The 8 combinations of LORAM/HIRAM/CHAREN (without a cartridge).
    #[test]
    fn banking_for_every_port_value() {
        // (bits, $A000, $D000, $E000): B = BASIC, K = KERNAL, C = CHARGEN, I = I/O, R = RAM
        let table = [
            (0b000, 'R', 'R', 'R'),
            (0b001, 'R', 'C', 'R'),
            (0b010, 'R', 'C', 'K'),
            (0b011, 'B', 'C', 'K'),
            (0b100, 'R', 'R', 'R'),
            (0b101, 'R', 'I', 'R'),
            (0b110, 'R', 'I', 'K'),
            (0b111, 'B', 'I', 'K'),
        ];
        for (bits, a000, d000, e000) in table {
            let mut mem = test_memory();
            mem.write(0x0000, 0x07);
            mem.write(0x0001, bits);
            mem.sid.write(0xd400, 0x99); // read back from a write-only register
            let expect = |c: char, ram: u8, rom: u8| match c {
                'R' => ram,
                'I' => 0x99,
                _ => rom,
            };
            assert_eq!(
                mem.read(0xa000),
                expect(a000, 0x11, 0xba),
                "bits {bits:03b} $A000"
            );
            assert_eq!(
                mem.read(0xd400),
                expect(d000, 0x22, 0xc4),
                "bits {bits:03b} $D000"
            );
            assert_eq!(
                mem.read(0xe000),
                expect(e000, 0x33, 0xea),
                "bits {bits:03b} $E000"
            );
        }
    }

    /// A cartridge with ROML filled with $81 and ROMH with $A1 (at $A000 or
    /// $E000), in the mode of `exrom`/`game`.
    fn with_cartridge(exrom: u8, game: u8) -> Memory {
        let romh = if exrom == 1 { 0xe000 } else { 0xa000 };
        let crt = crate::cartridge::tests::crt(
            0,
            exrom,
            game,
            &[
                (0, 0x8000, vec![0x81; 0x2000]),
                (0, romh, vec![0xa1; 0x2000]),
            ],
        );
        let mut mem = test_memory();
        mem.set_cartridge(Some(Cartridge::from_crt(&crt).unwrap()));
        mem.reset();
        mem.ram[0x8000] = 0x44;
        mem
    }

    /// Map of the PLA with a cartridge, for each port value.
    #[test]
    fn banking_with_cartridges() {
        // (exrom, game, port bits, $8000, $A000, $D000, $E000): L = ROML,
        // H = ROMH, B = BASIC, K = KERNAL, C = CHARGEN, I = I/O, R = RAM.
        let table = [
            (0, 1, 0b111, 'L', 'B', 'I', 'K'),
            (0, 1, 0b110, 'R', 'R', 'I', 'K'),
            (0, 1, 0b101, 'R', 'R', 'I', 'R'),
            (0, 1, 0b000, 'R', 'R', 'R', 'R'),
            (0, 0, 0b111, 'L', 'H', 'I', 'K'),
            (0, 0, 0b110, 'R', 'H', 'I', 'K'),
            (0, 0, 0b011, 'L', 'H', 'C', 'K'),
            (0, 0, 0b001, 'R', 'R', 'R', 'R'),
            (0, 0, 0b101, 'R', 'R', 'I', 'R'),
            (1, 0, 0b111, 'L', 'O', 'I', 'H'),
            (1, 0, 0b000, 'L', 'O', 'I', 'H'),
        ];
        for (exrom, game, bits, m8000, ma000, md000, me000) in table {
            let mut mem = with_cartridge(exrom, game);
            mem.write(0x0000, 0x07);
            mem.write(0x0001, bits);
            mem.sid.write(0xd400, 0x99);
            let ctx = format!("EXROM {exrom} GAME {game} bits {bits:03b}");
            let expect = |c: char, ram: u8, rom: u8| match c {
                'R' => ram,
                'I' => 0x99,
                'L' => 0x81,
                'H' => 0xa1,
                'O' => mem.vic.bus_value(),
                _ => rom,
            };
            assert_eq!(mem.peek(0x8000), expect(m8000, 0x44, 0), "{ctx} $8000");
            assert_eq!(mem.peek(0xa000), expect(ma000, 0x11, 0xba), "{ctx} $A000");
            assert_eq!(mem.peek(0xd400), expect(md000, 0x22, 0xc4), "{ctx} $D000");
            assert_eq!(mem.peek(0xe000), expect(me000, 0x33, 0xea), "{ctx} $E000");
        }
    }

    #[test]
    fn writes_under_cartridge_rom() {
        // 8K: the RAM under ROML receives the writes.
        let mut mem = with_cartridge(0, 1);
        mem.write(0x0000, 0x2f);
        mem.write(0x0001, 0x37);
        mem.write(0x8000, 0x55);
        assert_eq!((mem.peek(0x8000), mem.ram[0x8000]), (0x81, 0x55));
        // Ultimax: no RAM behind the cartridge nor in the holes.
        let mut mem = with_cartridge(1, 0);
        mem.write(0x8000, 0x55);
        mem.write(0x4000, 0x66);
        mem.write(0x0800, 0x77);
        assert_eq!(mem.ram[0x8000], 0x44);
        assert_ne!(mem.ram[0x4000], 0x66);
        assert_eq!(mem.ram[0x0800], 0x77);
    }

    #[test]
    fn writes_to_io1_switch_banks() {
        let chips: Vec<_> = (0..64u16)
            .map(|b| (b, 0x8000, vec![b as u8; 0x2000]))
            .collect();
        let crt = crate::cartridge::tests::crt(5, 0, 1, &chips);
        let mut mem = test_memory();
        mem.set_cartridge(Some(Cartridge::from_crt(&crt).unwrap()));
        mem.reset();
        mem.write(0x0000, 0x2f);
        mem.write(0x0001, 0x37);
        mem.write(0xde00, 0x80 | 33);
        assert_eq!(mem.read(0x8123), 33);
        // Write-only register: the VIC's byte.
        assert_eq!(mem.peek(0xde00), mem.vic.bus_value());
        // Plugged out: RAM again.
        mem.set_cartridge(None);
        assert_eq!(mem.read(0x8000), mem.ram[0x8000]);
    }

    #[test]
    fn writes_go_to_ram_under_rom() {
        let mut mem = test_memory();
        mem.write(0x0000, 0x2f);
        mem.write(0x0001, 0x37);
        mem.write(0xa123, 0x55);
        mem.write(0xe123, 0x66);
        assert_eq!(mem.read(0xa123), 0xba);
        assert_eq!(mem.read(0xe123), 0xea);
        assert_eq!(mem.ram[0xa123], 0x55);
        assert_eq!(mem.ram[0xe123], 0x66);
        // RAM visible once the ROMs are banked out.
        mem.write(0x0001, 0x34);
        assert_eq!(mem.read(0xa123), 0x55);
        assert_eq!(mem.read(0xe123), 0x66);
    }

    #[test]
    fn io_writes_do_not_reach_ram() {
        let mut mem = test_memory();
        mem.write(0x0000, 0x2f);
        mem.write(0x0001, 0x37);
        mem.write(0xd020, 0x0e);
        assert_eq!(mem.ram[0xd020], 0x00);
        assert_eq!(mem.read(0xd020) & 0x0f, 0x0e);
        // With CHARGEN visible, the write goes to RAM.
        mem.write(0x0001, 0x33);
        mem.write(0xd020, 0x05);
        assert_eq!(mem.ram[0xd020], 0x05);
        assert_eq!(mem.read(0xd020), 0xc4);
    }

    #[test]
    fn color_ram_is_four_bits() {
        let mut mem = test_memory();
        // Everything the VIC can read here (bank 0, screen off): idle accesses
        // and refresh at $3F00-$3FFF, sprite pointers at $03F8-$03FF.
        mem.ram[0x3f00..0x4000].fill(0xa5);
        mem.ram[0x03f8..0x0400].fill(0xa5);
        mem.write(0xd800, 0xf7);
        // Low nybble stored, high nybble left on the bus by the VIC.
        assert_eq!(mem.read(0xd800), 0xa7);
        // I/O 1 and 2: the VIC's byte; write to $00/$01: same in RAM.
        assert_eq!(mem.read(0xde00), 0xa5);
        mem.write(0x0001, 0x37);
        assert_eq!(mem.ram[1], 0xa5);
        assert_eq!(mem.port_data, 0x37);
    }

    #[test]
    fn processor_port_after_reset_and_kernal_init() {
        let mut mem = test_memory();
        mem.reset();
        // All inputs: standard configuration through the resistors.
        assert_eq!(mem.banking(), 0b111);
        assert_eq!(mem.read(0x0001), PORT_INPUT_PINS);
        // KERNAL initialization: DDR=$2F, data=$37.
        mem.write(0x0000, 0x2f);
        mem.write(0x0001, 0x37);
        assert_eq!(mem.read(0x0000), 0x2f);
        assert_eq!(mem.read(0x0001), 0x37);
        // An input pin stays at 1 even if the register says 0.
        mem.write(0x0000, 0x2e);
        mem.write(0x0001, 0x30);
        assert_eq!(mem.banking() & LORAM, LORAM);
    }

    #[test]
    fn missing_rom_shows_ram() {
        let mut mem = Memory::new();
        mem.ram[0xfffc] = 0x34;
        assert_eq!(mem.read(0xfffc), 0x34);
        assert_eq!(mem.region(0xfffc), Region::Ram);
    }

    #[test]
    fn rom_size_is_checked() {
        let mut roms = Roms::default();
        assert!(roms.set_kernal(vec![0; 100]).is_err());
        assert!(roms.set_chargen(vec![0; CHARGEN_SIZE]).is_ok());
        assert!(roms.set_basic(vec![0; KERNAL_SIZE + 1]).is_err());
    }

    #[test]
    fn serial_bus_outputs_loop_back_inverted() {
        let mut mem = Memory::new();
        mem.reset();
        // Input pins (pulled up to 1): the inverters pull CLK and DATA to 0.
        assert_eq!(mem.cia2.peek(0xdd00) & 0xc0, 0x00);
        mem.write(0xdd02, 0x3f);
        mem.write(0xdd00, 0x07); // CLK OUT and DATA OUT at 0: lines free
        assert_eq!(mem.cia2.peek(0xdd00) & 0xc0, 0xc0);
        mem.write(0xdd00, 0x17); // CLK OUT at 1: CLK pulled to 0
        assert_eq!(mem.cia2.peek(0xdd00) & 0xc0, 0x80);
        mem.write(0xdd00, 0x27); // DATA OUT at 1: DATA pulled to 0
        assert_eq!(mem.cia2.peek(0xdd00) & 0xc0, 0x40);
    }
}
