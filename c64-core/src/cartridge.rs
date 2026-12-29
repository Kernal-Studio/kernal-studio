//! Cartridges on the expansion port, read from CRT files.
//!
//! A cartridge drives two lines of the PLA, EXROM and GAME (active low), and
//! answers in three windows: ROML ($8000-$9FFF), ROMH ($A000-$BFFF, or
//! $E000-$FFFF in Ultimax mode) and I/O 1 and 2 ($DE00-$DFFF). The lines
//! select one of four modes:
//!
//! | EXROM | GAME | Mode     | Visible                                        |
//! |-------|------|----------|------------------------------------------------|
//! | 1     | 1    | none     | the C64 alone                                  |
//! | 0     | 1    | 8K       | ROML                                           |
//! | 0     | 0    | 16K      | ROML, ROMH at $A000 (in place of BASIC)        |
//! | 1     | 0    | Ultimax  | ROML, ROMH at $E000, no RAM above $1000        |
//!
//! Hardware types emulated (numbers of the CRT format, banking checked
//! against VICE):
//!
//! - 0, generic: 8K, 16K or Ultimax depending on the EXROM and GAME bytes of
//!   the header, no banking;
//! - 5, Ocean: banks of 8K chosen by a write to $DE00 (bits 0-5), the same
//!   bank at $8000 and $A000; 16K mode, 8K mode for the 512K ones;
//! - 19, Magic Desk: banks of 8K at $8000 chosen by a write to $DE00 (bits
//!   0-6), bit 7 switches the cartridge off;
//! - 32, EasyFlash: two flash chips of 512K (ROML and ROMH) in 64 banks
//!   chosen by $DE00, mode chosen by $DE02, 256 bytes of RAM at $DF00;
//!   Ultimax at reset (boot jumper);
//! - 85, Magic Desk 16K: banks of 16K at $8000-$BFFF chosen by a write to
//!   $DE00 (bits 0-6), bit 7 switches the cartridge off;
//! - 1, Action Replay 4.2/5/6: 4 banks of 8K and 8K of RAM, a register at
//!   $DE00 (mode, bank, RAM, freeze end, off), a freeze button (NMI and
//!   Ultimax mode); decision 0020;
//! - 4, Simons' BASIC: 16K, a read of $DE00 switches to 8K mode, a write
//!   back to 16K mode;
//! - 10, Epyx FastLoad: 8K, on while ROML or $DE00 is read at least every
//!   512 cycles; its last page at $DF00;
//! - the other freezers (2, 3, 9, 13, 20, 30, 35, 36, 45): module
//!   [`freezers`].

mod freezers;

use c64_i18n::tr;
use serde::{Deserialize, Serialize};

const SIGNATURE: &[u8; 16] = b"C64 CARTRIDGE   ";
const CHIP_SIGNATURE: &[u8; 4] = b"CHIP";
/// Size of a bank of ROML or ROMH.
pub const BANK_SIZE: usize = 0x2000;
/// Size of an EasyFlash chip (AM29F040B).
const FLASH_SIZE: usize = 0x80000;
/// EasyFlash RAM at $DF00.
const EASYFLASH_RAM: usize = 0x100;
/// Action Replay RAM, at ROML and (its last page) at $DF00.
const ACTION_REPLAY_RAM: usize = 0x2000;
/// Cycles for the capacitor of the Epyx FastLoad to charge and switch the
/// ROM off.
const EPYX_CYCLES: u16 = 512;

/// RAM of the KCS Power Cartridge, at $DF00.
const KCS_RAM: usize = 0x80;
/// RAM of the Retro Replay: 4 banks.
const RETRO_REPLAY_RAM: usize = 0x8000;

/// Hardware type of a CRT file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CartType {
    Generic,
    Ocean,
    MagicDesk,
    EasyFlash,
    MagicDesk16,
    ActionReplay,
    SimonsBasic,
    EpyxFastLoad,
    /// Atomic Power and Nordic Power.
    AtomicPower,
    RetroReplay,
    /// A Retro Replay (subtype 1) with the mode $22 of the Nordic Power.
    NordicReplay,
    ActionReplay3,
    ActionReplay4,
    FinalCartridge,
    FinalCartridge3,
    KcsPower,
    SuperSnapshot5,
    FreezeFrame,
}

impl CartType {
    fn from_crt(id: u16, subtype: u8) -> Option<Self> {
        match id {
            0 => Some(Self::Generic),
            5 => Some(Self::Ocean),
            19 => Some(Self::MagicDesk),
            32 => Some(Self::EasyFlash),
            85 => Some(Self::MagicDesk16),
            1 => Some(Self::ActionReplay),
            4 => Some(Self::SimonsBasic),
            10 => Some(Self::EpyxFastLoad),
            2 => Some(Self::KcsPower),
            3 => Some(Self::FinalCartridge3),
            9 => Some(Self::AtomicPower),
            13 => Some(Self::FinalCartridge),
            20 => Some(Self::SuperSnapshot5),
            30 => Some(Self::ActionReplay4),
            35 => Some(Self::ActionReplay3),
            36 if subtype == 1 => Some(Self::NordicReplay),
            36 => Some(Self::RetroReplay),
            45 => Some(Self::FreezeFrame),
            _ => None,
        }
    }

    /// Name shown in the interface (a product name, not translated).
    pub fn name(self) -> &'static str {
        match self {
            Self::Generic => "Generic",
            Self::Ocean => "Ocean",
            Self::MagicDesk => "Magic Desk",
            Self::EasyFlash => "EasyFlash",
            Self::MagicDesk16 => "Magic Desk 16K",
            Self::ActionReplay => "Action Replay",
            Self::SimonsBasic => "Simons' BASIC",
            Self::EpyxFastLoad => "Epyx FastLoad",
            Self::AtomicPower => "Atomic Power / Nordic Power",
            Self::RetroReplay => "Retro Replay",
            Self::NordicReplay => "Nordic Replay",
            Self::ActionReplay3 => "Action Replay 3",
            Self::ActionReplay4 => "Action Replay 4",
            Self::FinalCartridge => "The Final Cartridge",
            Self::FinalCartridge3 => "The Final Cartridge III",
            Self::KcsPower => "KCS Power Cartridge",
            Self::SuperSnapshot5 => "Super Snapshot V5",
            Self::FreezeFrame => "Freeze Frame",
        }
    }

    /// Number of the type in CRT files.
    fn crt_id(self) -> u16 {
        match self {
            Self::Generic => 0,
            Self::ActionReplay => 1,
            Self::SimonsBasic => 4,
            Self::Ocean => 5,
            Self::EpyxFastLoad => 10,
            Self::KcsPower => 2,
            Self::FinalCartridge3 => 3,
            Self::AtomicPower => 9,
            Self::FinalCartridge => 13,
            Self::SuperSnapshot5 => 20,
            Self::ActionReplay4 => 30,
            Self::ActionReplay3 => 35,
            Self::RetroReplay | Self::NordicReplay => 36,
            Self::FreezeFrame => 45,
            Self::MagicDesk => 19,
            Self::EasyFlash => 32,
            Self::MagicDesk16 => 85,
        }
    }

    /// The board has a freeze button (and a reset button).
    pub fn can_freeze(self) -> bool {
        !matches!(
            self,
            Self::Generic
                | Self::Ocean
                | Self::MagicDesk
                | Self::EasyFlash
                | Self::MagicDesk16
                | Self::SimonsBasic
                | Self::EpyxFastLoad
        )
    }

    /// Size of the RAM of the board.
    fn ram_size(self) -> usize {
        match self {
            Self::EasyFlash => EASYFLASH_RAM,
            Self::ActionReplay | Self::AtomicPower | Self::SuperSnapshot5 => ACTION_REPLAY_RAM,
            Self::RetroReplay | Self::NordicReplay => RETRO_REPLAY_RAM,
            Self::KcsPower => KCS_RAM,
            _ => 0,
        }
    }

    /// Programs can write its ROM (flash), which can then be saved.
    pub fn writable(self) -> bool {
        self == Self::EasyFlash
    }
}

/// Levels of the EXROM and GAME lines (`true`: high, line released).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CartLines {
    pub exrom: bool,
    pub game: bool,
}

impl Default for CartLines {
    /// No cartridge: both lines pulled up.
    fn default() -> Self {
        Self::NONE
    }
}

impl CartLines {
    pub const NONE: Self = Self {
        exrom: true,
        game: true,
    };
    pub const MODE_8K: Self = Self {
        exrom: false,
        game: true,
    };
    pub const MODE_16K: Self = Self {
        exrom: false,
        game: false,
    };
    pub const ULTIMAX: Self = Self {
        exrom: true,
        game: false,
    };

    pub fn ultimax(self) -> bool {
        self == Self::ULTIMAX
    }
}

/// Command state of an AM29F040B flash chip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
enum FlashMode {
    #[default]
    Read,
    Unlock1,
    Unlock2,
    Program,
    EraseUnlock1,
    EraseUnlock2,
    EraseUnlock3,
}

/// A flash chip between two commands: the mode, and whether it answers
/// its identifiers (autoselect) once the command is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
struct FlashState {
    mode: FlashMode,
    autoselect: bool,
}

/// What changes while a cartridge runs: saved in the snapshots. Its ROM is
/// not, like the C64 ROMs (nor what was written in a flash chip).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CartState {
    pub bank: u8,
    pub lines: CartLines,
    /// EasyFlash: control register $DE02. Freezers: their register.
    control: u8,
    /// RAM of the board (empty for the types that have none).
    ram: Vec<u8>,
    /// EasyFlash: command state of the ROML and ROMH chips.
    flash: [FlashState; 2],
    /// Freezers: register switched off until the next reset or freeze.
    disabled: bool,
    /// Freeze button pressed: NMI held low until the freezer releases it.
    nmi: bool,
    /// Epyx FastLoad: cycles before the ROM goes off. Some freezers: cycles
    /// before NMI is released. Retro Replay: its second register.
    extra: u16,
}

/// One chip (or the set of ROMs of one window), bank after bank.
#[derive(Clone)]
struct Chip {
    data: Vec<u8>,
}

impl Chip {
    fn put(&mut self, bank: usize, data: &[u8]) {
        let at = bank * BANK_SIZE;
        if self.data.len() < at + BANK_SIZE {
            self.data.resize(at + BANK_SIZE, 0xff);
        }
        self.data[at..at + data.len()].copy_from_slice(data);
    }

    fn banks(&self) -> usize {
        self.data.len() / BANK_SIZE
    }

    fn byte(&self, bank: u8, addr: u16) -> u8 {
        let at = bank as usize * BANK_SIZE + (addr as usize & (BANK_SIZE - 1));
        self.data.get(at).copied().unwrap_or(0xff)
    }

    fn bank(&self, bank: u8) -> Option<&[u8]> {
        let at = bank as usize * BANK_SIZE;
        self.data.get(at..at + BANK_SIZE)
    }

    /// Read of an AM29F040B (`addr`: address in the chip).
    fn flash_read(&self, state: FlashState, addr: usize) -> u8 {
        if state.autoselect {
            match addr & 0xff {
                0 => return 0x01, // AMD
                1 => return 0xa4, // 29F040B
                2 => return 0x00, // sector not protected
                _ => {}
            }
        }
        self.data.get(addr).copied().unwrap_or(0xff)
    }

    /// Write to an AM29F040B: unlock cycles at $555 and $2AA, then the
    /// command. Programming and erasing complete at once: a program that
    /// polls the status reads the final data, which ends its wait.
    /// Returns whether the content changed (programmed or erased).
    fn flash_write(&mut self, state: &mut FlashState, addr: usize, value: u8) -> bool {
        let before = state.mode;
        let first = addr & 0x7ff == 0x555;
        let second = addr & 0x7ff == 0x2aa;
        let idle = FlashState {
            mode: FlashMode::Read,
            autoselect: state.autoselect,
        };
        *state = match (state.mode, value) {
            (FlashMode::Program, _) => {
                if let Some(b) = self.data.get_mut(addr) {
                    // Programming can only clear bits.
                    *b &= value;
                }
                idle
            }
            (_, 0xf0) => FlashState::default(),
            (FlashMode::Read, 0xaa) if first => FlashState {
                mode: FlashMode::Unlock1,
                ..idle
            },
            (FlashMode::Unlock1, 0x55) if second => FlashState {
                mode: FlashMode::Unlock2,
                ..idle
            },
            (FlashMode::Unlock2, 0x90) if first => FlashState {
                mode: FlashMode::Read,
                autoselect: true,
            },
            (FlashMode::Unlock2, 0xa0) if first => FlashState {
                mode: FlashMode::Program,
                ..idle
            },
            (FlashMode::Unlock2, 0x80) if first => FlashState {
                mode: FlashMode::EraseUnlock1,
                ..idle
            },
            (FlashMode::EraseUnlock1, 0xaa) if first => FlashState {
                mode: FlashMode::EraseUnlock2,
                ..idle
            },
            (FlashMode::EraseUnlock2, 0x55) if second => FlashState {
                mode: FlashMode::EraseUnlock3,
                ..idle
            },
            (FlashMode::EraseUnlock3, 0x10) if first => {
                self.data.fill(0xff);
                FlashState::default()
            }
            (FlashMode::EraseUnlock3, 0x30) => {
                // Sectors of 64K.
                let start = addr & 0x70000;
                let end = (start + 0x10000).min(self.data.len());
                if start < end {
                    self.data[start..end].fill(0xff);
                }
                FlashState::default()
            }
            _ => idle,
        };
        before == FlashMode::Program
            || before == FlashMode::EraseUnlock3 && matches!(value, 0x10 | 0x30)
    }
}

#[derive(Clone)]
pub struct Cartridge {
    kind: CartType,
    /// Name from the CRT header.
    pub name: String,
    /// Lines at power-on and after a reset.
    reset_lines: CartLines,
    roml: Chip,
    romh: Chip,
    /// Bank register bits that exist on the board.
    bank_mask: u8,
    /// EXROM and GAME bytes of the CRT header, written back by `to_crt`.
    header_lines: [u8; 2],
    /// A program wrote the flash since the cartridge was plugged in.
    pub modified: bool,
    state: CartState,
}

impl std::fmt::Debug for Cartridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cartridge")
            .field("kind", &self.kind)
            .field("name", &self.name)
            .field("banks", &self.banks())
            .field("state", &self.state)
            .finish()
    }
}

fn be16(b: &[u8]) -> u16 {
    u16::from_be_bytes([b[0], b[1]])
}

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

/// Mask that covers bank numbers 0 to `last`.
fn mask_for(last: usize) -> u8 {
    ((last + 1).next_power_of_two() - 1) as u8
}

impl Cartridge {
    /// Reads a CRT file.
    pub fn from_crt(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 0x40 || &bytes[..16] != SIGNATURE {
            return Err(tr!("not a CRT cartridge file").into());
        }
        // Some files declare $20: the CHIP packets still start at $40.
        let header_len = (be32(&bytes[0x10..]) as usize).max(0x40);
        let id = be16(&bytes[0x16..]);
        // The subtype came with version 1.1 of the format.
        let subtype = if be16(&bytes[0x14..]) >= 0x101 {
            bytes[0x1a]
        } else {
            0
        };
        let kind = CartType::from_crt(id, subtype).ok_or_else(|| {
            tr!(
                "cartridge type {id} is not supported (supported types: generic, Ocean, Magic \
                 Desk, EasyFlash, Simons' BASIC, Epyx FastLoad and the freezers Action Replay, \
                 Retro Replay, Nordic and Atomic Power, Final Cartridge I and III, KCS Power, \
                 Super Snapshot V5, Freeze Frame)",
                id = id
            )
        })?;
        let name_bytes = &bytes[0x20..0x40];
        let end = name_bytes.iter().position(|&b| b == 0).unwrap_or(32);
        let name = String::from_utf8_lossy(&name_bytes[..end])
            .trim()
            .to_string();
        let header_lines = CartLines {
            exrom: bytes[0x18] != 0,
            game: bytes[0x19] != 0,
        };

        let truncated = || -> String { tr!("truncated CRT file").into() };
        let mut roml = Chip { data: Vec::new() };
        let mut romh = Chip { data: Vec::new() };
        let mut total = 0usize;
        let mut pos = header_len;
        while pos < bytes.len() {
            let head = bytes.get(pos..pos + 16).ok_or_else(truncated)?;
            if &head[..4] != CHIP_SIGNATURE {
                return Err(tr!(
                    "CHIP packet expected at offset {offset}",
                    offset = format!("${pos:X}")
                ));
            }
            let packet = be32(&head[4..]) as usize;
            let bank = be16(&head[10..]) as usize;
            let load = be16(&head[12..]);
            let size = be16(&head[14..]) as usize;
            let data = bytes.get(pos + 16..pos + 16 + size).ok_or_else(truncated)?;
            if bank > 127 {
                return Err(tr!("cartridge bank {bank} out of range", bank = bank));
            }
            let bad_chip = || {
                tr!(
                    "unexpected chip: {size} bytes at {addr}",
                    size = size,
                    addr = format!("${load:04X}")
                )
            };
            match (load, size) {
                (0x8000, 0x4000) => {
                    // A 16K chip: ROML then ROMH.
                    roml.put(bank, &data[..BANK_SIZE]);
                    romh.put(bank, &data[BANK_SIZE..]);
                }
                (0x8000, 1..=BANK_SIZE) => roml.put(bank, data),
                (0xa000 | 0xe000, 1..=BANK_SIZE) => {
                    // Ocean keeps every chip in one row of banks, whatever its
                    // address (as VICE does).
                    if kind == CartType::Ocean {
                        roml.put(bank, data);
                    } else {
                        romh.put(bank, data);
                    }
                }
                // Ultimax images of 4K sit at the top of ROMH.
                (0xf000, 1..=0x1000) => {
                    let mut full = vec![0xff; BANK_SIZE - data.len()];
                    full.extend_from_slice(data);
                    romh.put(bank, &full);
                }
                _ => return Err(bad_chip()),
            }
            total += size;
            pos += packet.max(16 + size);
        }
        if roml.data.is_empty() && romh.data.is_empty() {
            return Err(tr!("the cartridge holds no ROM").into());
        }
        let last_bank = roml.banks().max(romh.banks()).max(1) - 1;
        let (reset_lines, bank_mask) = match kind {
            CartType::Generic => (header_lines, 0),
            CartType::Ocean => {
                let lines = if total == 0x80000 {
                    CartLines::MODE_8K
                } else {
                    CartLines::MODE_16K
                };
                (lines, mask_for(total.div_ceil(BANK_SIZE).max(1) - 1) & 0x3f)
            }
            CartType::MagicDesk => (CartLines::MODE_8K, mask_for(last_bank.max(3)) & 0x7f),
            CartType::MagicDesk16 => (CartLines::MODE_16K, mask_for(last_bank) & 0x7f),
            CartType::EasyFlash => {
                // Two full chips, erased where the file has nothing.
                roml.data.resize(FLASH_SIZE, 0xff);
                romh.data.resize(FLASH_SIZE, 0xff);
                (CartLines::ULTIMAX, 0x3f)
            }
            CartType::ActionReplay => (CartLines::MODE_8K, 0x03),
            CartType::SimonsBasic => (CartLines::MODE_16K, 0),
            CartType::EpyxFastLoad => (CartLines::MODE_8K, 0),
            CartType::AtomicPower | CartType::ActionReplay4 => (CartLines::MODE_8K, 0x03),
            CartType::ActionReplay3 => (CartLines::MODE_8K, 0x01),
            CartType::RetroReplay | CartType::NordicReplay => (CartLines::MODE_8K, 0x07),
            CartType::FreezeFrame => (CartLines::MODE_8K, 0),
            CartType::FinalCartridge | CartType::KcsPower => (CartLines::MODE_16K, 0),
            // 16 banks on the later boards of 256K.
            CartType::FinalCartridge3 => (CartLines::MODE_16K, mask_for(last_bank.max(3)) & 0x0f),
            CartType::SuperSnapshot5 => (CartLines::ULTIMAX, mask_for(last_bank.max(3)) & 0x07),
        };
        let mut cart = Self {
            kind,
            name,
            reset_lines,
            roml,
            romh,
            bank_mask,
            header_lines: [bytes[0x18], bytes[0x19]],
            modified: false,
            state: CartState::default(),
        };
        // Not cleared at reset: the RAM keeps what it held.
        cart.state.ram = vec![0; kind.ram_size()];
        cart.reset();
        Ok(cart)
    }

    /// Magic Desk cartridge holding `rom`, cut into banks of 8K.
    pub fn magic_desk(name: &str, rom: &[u8]) -> Result<Self, String> {
        let banks = rom.len().div_ceil(BANK_SIZE);
        if banks > 128 {
            return Err(tr!("cartridge bank {bank} out of range", bank = banks - 1));
        }
        if banks == 0 {
            return Err(tr!("the cartridge holds no ROM").into());
        }
        let mut roml = Chip { data: rom.to_vec() };
        roml.data.resize(banks * BANK_SIZE, 0xff);
        let mut cart = Self {
            kind: CartType::MagicDesk,
            name: name.to_owned(),
            reset_lines: CartLines::MODE_8K,
            roml,
            romh: Chip { data: Vec::new() },
            bank_mask: mask_for((banks - 1).max(3)) & 0x7f,
            // EXROM low, GAME high.
            header_lines: [0, 1],
            modified: false,
            state: CartState::default(),
        };
        cart.reset();
        Ok(cart)
    }

    pub fn kind(&self) -> CartType {
        self.kind
    }

    /// Number of banks of 8K.
    pub fn banks(&self) -> usize {
        self.roml.banks().max(self.romh.banks())
    }

    pub fn state(&self) -> CartState {
        self.state.clone()
    }

    /// Takes the state saved in a snapshot.
    pub fn set_state(&mut self, state: CartState) {
        let ram_len = self.state.ram.len();
        self.state = state;
        self.state.bank &= self.bank_mask;
        self.state.ram.resize(ram_len, 0);
    }

    pub fn lines(&self) -> CartLines {
        self.state.lines
    }

    /// Reset button or power-on: bank 0, lines of the header.
    pub fn reset(&mut self) {
        self.state.bank = 0;
        self.state.lines = self.reset_lines;
        self.state.control = 0;
        self.state.flash = Default::default();
        self.state.disabled = false;
        self.state.nmi = false;
        if self.is_freezer_board() {
            self.freezer_reset();
        } else {
            self.state.extra = EPYX_CYCLES;
        }
    }

    /// NMI line pulled low by the cartridge (freeze).
    pub fn nmi(&self) -> bool {
        self.state.nmi
    }

    /// Freeze button: NMI, and the freezer ROM in Ultimax mode (bank 0, RAM
    /// at ROML). Returns false if the board has no such button.
    pub fn freeze(&mut self) -> bool {
        if !self.kind.can_freeze() {
            return false;
        }
        if self.is_freezer_board() {
            return self.freezer_freeze();
        }
        self.state.disabled = false;
        self.state.nmi = true;
        self.state.control = 0x23;
        self.state.bank = 0;
        self.state.lines = CartLines::ULTIMAX;
        true
    }

    /// One clock cycle: the capacitor of the Epyx FastLoad charges, a freeze
    /// button is released.
    pub fn tick(&mut self) {
        if self.is_freezer_board() {
            self.freezer_tick();
        }
        if self.kind == CartType::EpyxFastLoad && self.state.extra > 0 {
            self.state.extra -= 1;
            if self.state.extra == 0 {
                self.state.lines = CartLines::NONE;
            }
        }
    }

    /// A CPU read of ROML or of $DE00-$DFFF (`vic_byte`: what the VIC-II
    /// left on the bus), for the boards that react to reads. The value read
    /// comes from [`Self::roml`] or [`Self::io_read`].
    pub fn read_access(&mut self, addr: u16, vic_byte: u8) {
        let io1 = (0xde00..=0xdeff).contains(&addr);
        match self.kind {
            CartType::EpyxFastLoad if addr < 0xdf00 => {
                // Discharges the capacitor: the ROM is on again.
                self.state.lines = CartLines::MODE_8K;
                self.state.extra = EPYX_CYCLES;
            }
            CartType::SimonsBasic if io1 => self.state.lines = CartLines::MODE_8K,
            // R/W is not decoded: a read writes the register with the
            // byte on the bus.
            CartType::ActionReplay if io1 && !self.state.disabled => {
                self.action_replay_register(vic_byte)
            }
            _ if self.is_freezer_board() => self.freezer_read_access(addr, vic_byte),
            _ => {}
        }
    }

    /// Register of the Action Replay (decision 0020).
    fn action_replay_register(&mut self, value: u8) {
        self.state.control = value;
        if value & 0x40 != 0 {
            self.state.nmi = false;
        }
        self.state.bank = (value >> 3) & self.bank_mask;
        self.state.lines = if value & 0x23 == 0x22 {
            // RAM with both lines high: the board drives ROML anyway, in
            // conflict with the C64 RAM (`roml_with_c64_ram`).
            CartLines::MODE_8K
        } else {
            match value & 3 {
                0 => CartLines::MODE_8K,
                1 => CartLines::MODE_16K,
                2 => CartLines::NONE,
                _ => CartLines::ULTIMAX,
            }
        };
        if value & 0x04 != 0 {
            self.state.disabled = true;
        }
    }

    /// Action Replay in mode $22: its RAM is at ROML but EXROM stays high,
    /// so the C64 RAM drives the bus too. Both chips fight: a bit at 1 from
    /// either one wins.
    fn roml_with_c64_ram(&self) -> bool {
        self.kind == CartType::ActionReplay && self.state.control & 0x23 == 0x22
    }

    fn action_replay_ram_on(&self) -> bool {
        self.kind == CartType::ActionReplay && self.state.control & 0x20 != 0
    }

    /// The cartridge as a CRT file: header, then every bank of ROML ($8000)
    /// and ROMH ($A000) that is not erased (decision 0020).
    pub fn to_crt(&self) -> Vec<u8> {
        let mut out = SIGNATURE.to_vec();
        out.extend(0x40u32.to_be_bytes());
        let subtype = u8::from(self.kind == CartType::NordicReplay);
        out.extend([1, subtype]);
        out.extend(self.kind.crt_id().to_be_bytes());
        out.extend(self.header_lines);
        out.extend([subtype, 0, 0, 0, 0, 0]);
        let mut name = [0u8; 32];
        let len = self.name.len().min(32);
        name[..len].copy_from_slice(&self.name.as_bytes()[..len]);
        out.extend(name);
        let chip_type: u16 = if self.kind.writable() { 2 } else { 0 };
        for bank in 0..self.banks() {
            for (chip, load) in [(&self.roml, 0x8000u16), (&self.romh, 0xa000)] {
                let Some(data) = chip.bank(bank as u8) else {
                    continue;
                };
                // A ROM keeps them: the bank count of a Magic Desk comes from
                // the file.
                if self.kind != CartType::MagicDesk && data.iter().all(|&b| b == 0xff) {
                    continue;
                }
                out.extend(CHIP_SIGNATURE);
                out.extend((0x10 + BANK_SIZE as u32).to_be_bytes());
                out.extend(chip_type.to_be_bytes());
                out.extend((bank as u16).to_be_bytes());
                out.extend(load.to_be_bytes());
                out.extend((BANK_SIZE as u16).to_be_bytes());
                out.extend(data);
            }
        }
        out
    }

    /// What the CPU reads in the ROML or ROMH window. `c64_ram`: the byte of
    /// the C64 behind it; `vic_byte`: what the VIC-II left on the bus, read
    /// where the board does not answer.
    pub fn window_read(&self, romh: bool, addr: u16, c64_ram: u8, vic_byte: u8) -> u8 {
        if self.is_freezer_board() {
            return match self.window_shown(romh) {
                freezers::Shown::C64 => c64_ram,
                shown => self.shown_byte(shown, addr).unwrap_or(vic_byte),
            };
        }
        match romh {
            true => self.romh(addr),
            false if self.roml_with_c64_ram() => self.roml(addr) | c64_ram,
            false => self.roml(addr),
        }
    }

    /// Read of ROML (`addr`: any address of the window).
    pub fn roml(&self, addr: u16) -> u8 {
        if self.action_replay_ram_on() {
            return self.state.ram[addr as usize & (ACTION_REPLAY_RAM - 1)];
        }
        match self.kind {
            CartType::EasyFlash => self
                .roml
                .flash_read(self.state.flash[0], self.flash_addr(addr)),
            _ => self.roml.byte(self.state.bank, addr),
        }
    }

    /// Read of ROMH, at $A000 or $E000.
    pub fn romh(&self, addr: u16) -> u8 {
        match self.kind {
            // One row of banks, the same bank in both windows.
            CartType::Ocean => self.roml(addr),
            // The same ROM bank in both windows.
            CartType::ActionReplay => self.roml.byte(self.state.bank, addr),
            CartType::EasyFlash => self
                .romh
                .flash_read(self.state.flash[1], self.flash_addr(addr)),
            _ => self.romh.byte(self.state.bank, addr),
        }
    }

    fn flash_addr(&self, addr: u16) -> usize {
        self.state.bank as usize * BANK_SIZE + (addr as usize & (BANK_SIZE - 1))
    }

    /// Write in the ROML or ROMH window, in any mode (`ultimax`: the C64
    /// RAM is not behind it). EasyFlash writes its flash in Ultimax mode;
    /// the Action Replay writes its RAM at ROML when it is on.
    /// Returns true if the board keeps the byte from the C64 RAM.
    pub fn rom_write(&mut self, romh: bool, ultimax: bool, addr: u16, value: u8) -> bool {
        match self.kind {
            _ if self.is_freezer_board() => return self.freezer_rom_write(romh, addr, value),
            CartType::EasyFlash if ultimax => {
                let at = self.flash_addr(addr);
                let (chip, state) = if romh {
                    (&mut self.romh, &mut self.state.flash[1])
                } else {
                    (&mut self.roml, &mut self.state.flash[0])
                };
                if chip.flash_write(state, at, value) {
                    self.modified = true;
                }
            }
            CartType::ActionReplay if !romh && self.action_replay_ram_on() => {
                self.state.ram[addr as usize & (ACTION_REPLAY_RAM - 1)] = value;
            }
            _ => {}
        }
        false
    }

    /// The ROMH bank (8 KB) the VIC-II sees in Ultimax mode; `None` when it
    /// sees the C64.
    pub fn vic_romh(&self) -> Option<&[u8]> {
        const EMPTY: [u8; BANK_SIZE] = [0xff; BANK_SIZE];
        if self.is_freezer_board() {
            return self.freezer_vic_bank();
        }
        if !self.state.lines.ultimax() {
            return None;
        }
        let chip = match self.kind {
            CartType::Ocean | CartType::ActionReplay => &self.roml,
            _ => &self.romh,
        };
        Some(chip.bank(self.state.bank).unwrap_or(&EMPTY[..]))
    }

    /// Read of I/O 1 or 2 ($DE00-$DFFF): `None` when the cartridge does not
    /// drive the bus (the C64 then reads `vic_byte`, what the VIC-II left
    /// there).
    pub fn io_read(&self, addr: u16, vic_byte: u8) -> Option<u8> {
        let page = 0x1f00 | (addr & 0xff);
        match self.kind {
            CartType::EasyFlash if addr >= 0xdf00 => {
                Some(self.state.ram[addr as usize & (EASYFLASH_RAM - 1)])
            }
            // The last page of the ROM, whether it is on or not.
            CartType::EpyxFastLoad if addr >= 0xdf00 => Some(self.roml.byte(0, page)),
            // The last page of the RAM or of the ROM bank.
            CartType::ActionReplay if addr >= 0xdf00 && !self.state.disabled => {
                Some(if self.action_replay_ram_on() {
                    self.state.ram[page as usize]
                } else {
                    self.roml.byte(self.state.bank, page)
                })
            }
            _ if self.is_freezer_board() => self.freezer_io_read(addr, vic_byte),
            // The bank and control registers are write-only.
            _ => None,
        }
    }

    /// Write in I/O 1 or 2 ($DE00-$DFFF).
    pub fn io_write(&mut self, addr: u16, value: u8) {
        if self.is_freezer_board() {
            return self.freezer_io_write(addr, value);
        }
        if addr >= 0xdf00 {
            if self.kind == CartType::EasyFlash {
                self.state.ram[addr as usize & (EASYFLASH_RAM - 1)] = value;
            } else if self.action_replay_ram_on() && !self.state.disabled {
                self.state.ram[0x1f00 | (addr as usize & 0xff)] = value;
            }
            return;
        }
        let on_off = |on: CartLines| {
            if value & 0x80 != 0 {
                CartLines::NONE
            } else {
                on
            }
        };
        match self.kind {
            CartType::SimonsBasic => self.state.lines = CartLines::MODE_16K,
            CartType::ActionReplay => {
                if !self.state.disabled {
                    self.action_replay_register(value);
                }
            }
            // Bit 7 is always set by the programs, and ignored.
            CartType::Ocean => self.state.bank = value & self.bank_mask,
            CartType::MagicDesk => {
                self.state.bank = value & self.bank_mask;
                self.state.lines = on_off(CartLines::MODE_8K);
            }
            CartType::MagicDesk16 => {
                self.state.bank = value & self.bank_mask;
                self.state.lines = on_off(CartLines::MODE_16K);
            }
            // $DE00 and $DE01: bank; $DE02 and $DE03: control (mirrored up
            // to $DEFF).
            CartType::EasyFlash if addr & 2 == 0 => self.state.bank = value & self.bank_mask,
            CartType::EasyFlash => {
                self.state.control = value & 0x87;
                // Bit 2 (mode) at 0: GAME comes from the boot jumper (low);
                // at 1, from bit 0. Bit 1: EXROM. A bit at 1 pulls its line
                // low.
                let game_low = value & 0x04 == 0 || value & 0x01 != 0;
                self.state.lines = CartLines {
                    exrom: value & 0x02 == 0,
                    game: !game_low,
                };
            }
            _ => {}
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A CRT file: (bank, load address, data) for each chip.
    pub(crate) fn crt(kind: u16, exrom: u8, game: u8, chips: &[(u16, u16, Vec<u8>)]) -> Vec<u8> {
        let mut out = SIGNATURE.to_vec();
        out.extend_from_slice(&0x40u32.to_be_bytes());
        out.extend_from_slice(&[1, 0]);
        out.extend_from_slice(&kind.to_be_bytes());
        out.extend_from_slice(&[exrom, game, 0, 0, 0, 0, 0, 0]);
        let mut name = b"TEST".to_vec();
        name.resize(32, 0);
        out.extend_from_slice(&name);
        for (bank, load, data) in chips {
            out.extend_from_slice(CHIP_SIGNATURE);
            out.extend_from_slice(&(data.len() as u32 + 16).to_be_bytes());
            out.extend_from_slice(&[0, 0]);
            out.extend_from_slice(&bank.to_be_bytes());
            out.extend_from_slice(&load.to_be_bytes());
            out.extend_from_slice(&(data.len() as u16).to_be_bytes());
            out.extend_from_slice(data);
        }
        out
    }

    fn bank(marker: u8) -> Vec<u8> {
        vec![marker; BANK_SIZE]
    }

    #[test]
    fn generic_modes_come_from_the_header() {
        let c = Cartridge::from_crt(&crt(0, 0, 1, &[(0, 0x8000, bank(1))])).unwrap();
        assert_eq!(c.lines(), CartLines::MODE_8K);
        assert_eq!(c.name, "TEST");
        let mut chip = bank(1);
        chip.extend(bank(2));
        let c = Cartridge::from_crt(&crt(0, 0, 0, &[(0, 0x8000, chip)])).unwrap();
        assert_eq!(c.lines(), CartLines::MODE_16K);
        assert_eq!((c.roml(0x8000), c.romh(0xa000)), (1, 2));
        let c = Cartridge::from_crt(&crt(0, 1, 0, &[(0, 0xe000, bank(3))])).unwrap();
        assert!(c.lines().ultimax());
        assert_eq!(c.romh(0xfffc), 3);
    }

    #[test]
    fn ocean_banks_switch_on_de00() {
        let chips: Vec<_> = (0..64).map(|b| (b, 0x8000, bank(b as u8))).collect();
        let mut c = Cartridge::from_crt(&crt(5, 0, 1, &chips)).unwrap();
        // 512K: 8K mode, whatever the header says.
        assert_eq!(c.lines(), CartLines::MODE_8K);
        assert_eq!(c.roml(0x8000), 0);
        c.io_write(0xde00, 0x80 | 42);
        assert_eq!(c.roml(0x9fff), 42);
        c.reset();
        assert_eq!(c.roml(0x8000), 0);
    }

    #[test]
    fn small_ocean_is_16k_with_the_same_bank_in_both_windows() {
        let mut chips: Vec<_> = (0..8).map(|b| (b, 0x8000, bank(b as u8))).collect();
        chips.extend((8..16).map(|b| (b, 0xa000, bank(b as u8))));
        let mut c = Cartridge::from_crt(&crt(5, 0, 0, &chips)).unwrap();
        assert_eq!(c.lines(), CartLines::MODE_16K);
        c.io_write(0xde00, 0x80 | 12);
        assert_eq!((c.roml(0x8000), c.romh(0xa000)), (12, 12));
        // 128K: bank bits beyond 15 do not exist.
        c.io_write(0xde00, 0x80 | 0x13);
        assert_eq!(c.roml(0x8000), 3);
    }

    #[test]
    fn magic_desk_switches_off_with_bit_7() {
        let chips: Vec<_> = (0..16).map(|b| (b, 0x8000, bank(b as u8))).collect();
        let mut c = Cartridge::from_crt(&crt(19, 0, 1, &chips)).unwrap();
        c.io_write(0xde00, 5);
        assert_eq!((c.lines(), c.roml(0x8000)), (CartLines::MODE_8K, 5));
        c.io_write(0xde00, 0x80);
        assert_eq!(c.lines(), CartLines::NONE);
        c.reset();
        assert_eq!(c.lines(), CartLines::MODE_8K);
    }

    #[test]
    fn magic_desk_16k_switches_16k_banks() {
        let chips: Vec<_> = (0..128u16)
            .map(|b| {
                let mut chip = bank(b as u8);
                chip.extend(bank(0x80 | b as u8));
                (b, 0x8000, chip)
            })
            .collect();
        let mut c = Cartridge::from_crt(&crt(85, 0, 0, &chips)).unwrap();
        assert_eq!((c.lines(), c.banks()), (CartLines::MODE_16K, 128));
        c.io_write(0xde00, 100);
        assert_eq!((c.roml(0x8000), c.romh(0xa000)), (100, 0x80 | 100));
        c.io_write(0xde00, 0x80);
        assert_eq!(c.lines(), CartLines::NONE);
    }

    fn easyflash() -> Cartridge {
        let mut chips = Vec::new();
        for b in 0..4u16 {
            chips.push((b, 0x8000, bank(b as u8)));
            chips.push((b, 0xa000, bank(0x40 | b as u8)));
        }
        Cartridge::from_crt(&crt(32, 1, 0, &chips)).unwrap()
    }

    #[test]
    fn easyflash_modes_banks_and_ram() {
        let mut c = easyflash();
        // Boot jumper: Ultimax, ROMH at $E000.
        assert!(c.lines().ultimax());
        c.io_write(0xde00, 2);
        assert_eq!((c.roml(0x8000), c.romh(0xe000)), (2, 0x42));
        for (control, lines) in [
            (0x04, CartLines::NONE),
            (0x05, CartLines::ULTIMAX),
            (0x06, CartLines::MODE_8K),
            (0x07, CartLines::MODE_16K),
            (0x00, CartLines::ULTIMAX),
            (0x02, CartLines::MODE_16K),
        ] {
            c.io_write(0xde02, control);
            assert_eq!(c.lines(), lines, "$DE02 = {control:02X}");
        }
        c.io_write(0xdf42, 0x99);
        assert_eq!(c.io_read(0xdf42, 0), Some(0x99));
        assert_eq!(c.io_read(0xde00, 0), None);
        // Banks past the file: erased flash.
        c.io_write(0xde00, 63);
        assert_eq!(c.roml(0x8000), 0xff);
    }

    /// Unlock cycles then a command, at addresses of the ROML window.
    fn command(c: &mut Cartridge, cmd: u8) {
        c.rom_write(false, true, 0x8555, 0xaa);
        c.rom_write(false, true, 0x82aa, 0x55);
        c.rom_write(false, true, 0x8555, cmd);
    }

    #[test]
    fn easyflash_flash_commands() {
        let mut c = easyflash();
        c.io_write(0xde00, 1);
        // Identifiers.
        command(&mut c, 0x90);
        assert_eq!((c.roml(0x8000), c.roml(0x8001)), (0x01, 0xa4));
        c.rom_write(false, true, 0x8000, 0xf0);
        assert_eq!(c.roml(0x8000), 1);
        // Programming clears bits only.
        command(&mut c, 0xa0);
        c.rom_write(false, true, 0x8123, 0x10);
        assert_eq!(c.roml(0x8123), 0x00);
        // Without the unlock cycles, nothing is written.
        c.rom_write(false, true, 0x8124, 0x00);
        assert_eq!(c.roml(0x8124), 1);
        // Sector erase: banks 0 to 7 of this chip, not the other chip.
        command(&mut c, 0x80);
        c.rom_write(false, true, 0x8555, 0xaa);
        c.rom_write(false, true, 0x82aa, 0x55);
        c.rom_write(false, true, 0x8000, 0x30);
        assert_eq!(c.roml(0x8123), 0xff);
        assert_eq!(c.romh(0xe000), 0x41);
        c.io_write(0xde00, 3);
        assert_eq!(c.roml(0x8000), 0xff);
        // The flash keeps its content through a reset.
        c.reset();
        c.io_write(0xde00, 1);
        assert_eq!(c.roml(0x8000), 0xff);
    }

    #[test]
    fn bad_files_are_rejected() {
        assert!(Cartridge::from_crt(b"nothing").is_err());
        let ok = crt(0, 0, 1, &[(0, 0x8000, bank(1))]);
        assert!(Cartridge::from_crt(&ok[..ok.len() - 10]).is_err());
        let mut other = ok.clone();
        other[0x17] = 6; // Expert Cartridge
        assert!(Cartridge::from_crt(&other).unwrap_err().contains('6'));
        assert!(Cartridge::from_crt(&crt(0, 0, 1, &[])).is_err());
    }

    #[test]
    fn simons_basic_switches_romh_on_io1() {
        let mut chip = bank(1);
        chip.extend(bank(2));
        let mut c = Cartridge::from_crt(&crt(4, 0, 0, &[(0, 0x8000, chip)])).unwrap();
        assert_eq!(c.lines(), CartLines::MODE_16K);
        assert_eq!((c.roml(0x8000), c.romh(0xa000)), (1, 2));
        c.read_access(0xde00, 0);
        assert_eq!(c.lines(), CartLines::MODE_8K);
        assert_eq!(c.io_read(0xde00, 0), None);
        c.io_write(0xde00, 0);
        assert_eq!(c.lines(), CartLines::MODE_16K);
        c.read_access(0xde42, 0);
        c.reset();
        assert_eq!(c.lines(), CartLines::MODE_16K);
    }

    #[test]
    fn epyx_rom_goes_off_unless_read() {
        let mut rom = bank(1);
        rom[0x1f05] = 0x55;
        let mut c = Cartridge::from_crt(&crt(10, 0, 1, &[(0, 0x8000, rom)])).unwrap();
        assert_eq!(c.lines(), CartLines::MODE_8K);
        for _ in 0..EPYX_CYCLES - 1 {
            c.tick();
        }
        assert_eq!(c.lines(), CartLines::MODE_8K);
        c.read_access(0x8123, 0);
        for _ in 0..EPYX_CYCLES - 1 {
            c.tick();
        }
        assert_eq!(c.lines(), CartLines::MODE_8K);
        c.tick();
        assert_eq!(c.lines(), CartLines::NONE);
        // The last page stays visible at $DF00; a read of I/O 1 turns it on.
        assert_eq!(c.io_read(0xdf05, 0), Some(0x55));
        c.read_access(0xde00, 0);
        assert_eq!(c.lines(), CartLines::MODE_8K);
    }

    fn action_replay() -> Cartridge {
        let chips: Vec<_> = (0..4).map(|b| (b, 0x8000, bank(0x10 + b as u8))).collect();
        Cartridge::from_crt(&crt(1, 0, 1, &chips)).unwrap()
    }

    #[test]
    fn action_replay_register() {
        let mut c = action_replay();
        assert_eq!(c.lines(), CartLines::MODE_8K);
        assert_eq!(c.roml(0x8000), 0x10);
        // Bank 2, 16K: the same bank at ROMH, the last page at $DF00.
        c.io_write(0xde00, 0x11);
        assert_eq!(c.lines(), CartLines::MODE_16K);
        assert_eq!((c.roml(0x8000), c.romh(0xa000)), (0x12, 0x12));
        assert_eq!(c.io_read(0xdf00, 0), Some(0x12));
        // RAM at ROML and $DF00, written through both.
        c.io_write(0xde00, 0x20);
        c.rom_write(false, false, 0x8010, 0xab);
        c.io_write(0xdf20, 0xcd);
        assert_eq!(c.roml(0x8010), 0xab);
        assert_eq!(c.roml(0x9f20), 0xcd);
        assert_eq!(c.io_read(0xdf10, 0), Some(0));
        // Mode $22: RAM with both lines released, in conflict with the C64
        // RAM at ROML.
        assert!(!c.roml_with_c64_ram());
        c.io_write(0xde00, 0x22);
        assert_eq!(c.lines(), CartLines::MODE_8K);
        assert!(c.roml_with_c64_ram());
        c.io_write(0xde00, 0x02);
        assert_eq!(c.lines(), CartLines::NONE);
        // A read writes the register with the byte on the bus.
        c.read_access(0xde00, 0x03);
        assert!(c.lines().ultimax());
        // Off until reset: the register and $DF00 no longer answer.
        c.io_write(0xde00, 0x06);
        c.io_write(0xde00, 0x00);
        assert_eq!(c.lines(), CartLines::NONE);
        assert_eq!(c.io_read(0xdf00, 0), None);
        c.reset();
        assert_eq!(c.lines(), CartLines::MODE_8K);
        // The RAM is kept across a reset.
        c.io_write(0xde00, 0x20);
        assert_eq!(c.roml(0x8010), 0xab);
    }

    #[test]
    fn action_replay_freeze() {
        let mut c = action_replay();
        c.io_write(0xde00, 0x0a);
        assert!(!c.nmi());
        assert!(c.freeze());
        assert!(c.nmi());
        assert!(c.lines().ultimax());
        assert_eq!(c.romh(0xfffa), 0x10);
        assert_eq!(c.vic_romh().unwrap()[0], 0x10);
        // The freezer ends the freeze with bit 6.
        c.io_write(0xde00, 0x40);
        assert!(!c.nmi());
        // Other boards have no button.
        let mut other = Cartridge::from_crt(&crt(0, 0, 1, &[(0, 0x8000, bank(1))])).unwrap();
        assert!(!other.freeze());
        assert!(!other.nmi());
    }

    #[test]
    fn easyflash_saves_its_flash() {
        let chips = [
            (0, 0x8000, bank(1)),
            (0, 0xa000, bank(2)),
            (3, 0x8000, bank(4)),
        ];
        let mut c = Cartridge::from_crt(&crt(32, 1, 0, &chips)).unwrap();
        assert!(!c.modified);
        // Program a byte of bank 5 at ROMH.
        c.io_write(0xde00, 5);
        for (addr, value) in [
            (0xe555, 0xaa),
            (0xe2aa, 0x55),
            (0xe555, 0xa0),
            (0xe007, 0x42),
        ] {
            c.rom_write(true, true, addr, value);
        }
        assert!(c.modified);
        let saved = Cartridge::from_crt(&c.to_crt()).unwrap();
        assert_eq!(saved.kind(), CartType::EasyFlash);
        assert_eq!(saved.name, "TEST");
        assert_eq!(saved.roml.data, c.roml.data);
        assert_eq!(saved.romh.data, c.romh.data);
        assert_eq!(saved.romh.byte(5, 0x7), 0x42);
        // Only the banks that are not erased are written.
        assert_eq!(c.to_crt().len(), 0x40 + 4 * (0x10 + BANK_SIZE));
        // Without the unlock cycles nothing changes.
        let mut c = Cartridge::from_crt(&crt(32, 1, 0, &chips)).unwrap();
        c.rom_write(false, true, 0x8000, 0);
        c.rom_write(false, false, 0x8000, 0);
        assert!(!c.modified);
    }
}
