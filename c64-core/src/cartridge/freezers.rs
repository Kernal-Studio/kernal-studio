//! Boards of the freezer cartridges other than the Action Replay 5: what
//! their registers do, and what each window shows (decision 0020). Each was
//! compared with VICE (`tests/tests/freezers.rs`).
//!
//! A board without a register for it only pulses NMI when its button is
//! pressed; the others hold the line until the freezer releases it.

use super::{BANK_SIZE, CartLines, CartType, Cartridge};

/// Cycles a freeze button holds NMI on a board that has no way to release
/// it: more than the longest instruction, stolen cycles included.
const NMI_PULSE: u16 = 256;

/// Bits of the second register of the Retro Replay ($DE01) that are kept.
/// The clock port answers at $DE02-$DE0F; the only bit that can be changed
/// again.
const RR_CLOCK_PORT: u16 = 0x01;
const RR_ALLOW_BANK: u16 = 0x02;
const RR_NO_FREEZE: u16 = 0x04;
const RR_REU: u16 = 0x40;
/// Written once: bits 1, 2 and 6 no longer change.
const RR_LOCKED: u16 = 0x100;
/// Between the button and bit 6 of $DE00.
const RR_FROZEN: u16 = 0x200;
/// The button was pressed since power-on (bit 2 of the status).
const RR_PRESSED: u16 = 0x400;
/// The button was pressed, and the register not written since.
const JUST_FROZEN: u16 = 0x800;
/// Retro Replay: where the bank of its RAM is kept.
const RR_RAM_BANK: u32 = 12;

/// What a board puts on the bus in one of its windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shown {
    /// The bank of ROML selected.
    RomL,
    /// The bank of ROMH selected.
    RomH,
    /// This bank of the RAM of the board.
    Ram(u8),
    /// The C64 RAM behind the window.
    C64,
    /// Nothing: the byte the VIC-II left there.
    Open,
    /// A ROM switched off, which reads as zeros.
    Zeros,
}

impl Cartridge {
    /// The board of a freezer of this module.
    pub(super) fn is_freezer_board(&self) -> bool {
        matches!(
            self.kind,
            CartType::AtomicPower
                | CartType::RetroReplay
                | CartType::NordicReplay
                | CartType::ActionReplay3
                | CartType::ActionReplay4
                | CartType::FinalCartridge
                | CartType::FinalCartridge3
                | CartType::KcsPower
                | CartType::SuperSnapshot5
                | CartType::FreezeFrame
        )
    }

    fn rr(&self, bit: u16) -> bool {
        self.state.extra & bit != 0
    }

    /// Lines of the Action Replay family: bit 0 GAME low, bit 1 EXROM high.
    fn replay_lines(value: u8) -> CartLines {
        CartLines {
            exrom: value & 2 != 0,
            game: value & 1 == 0,
        }
    }

    /// Lines of an Atomic Power or a Retro Replay after a write to $DE00.
    fn lines_with_ram(&self, value: u8) -> CartLines {
        if self.nordic_mode() {
            CartLines::MODE_16K
        } else if self.writes_through() {
            CartLines::MODE_8K
        } else {
            Self::replay_lines(value)
        }
    }

    /// RAM on with both lines high, on a Nordic or Atomic Power: the C64
    /// RAM is read, and a write reaches both RAMs.
    fn writes_through(&self) -> bool {
        matches!(self.kind, CartType::AtomicPower | CartType::NordicReplay)
            && self.state.control & 0x23 == 0x22
            && !self.nordic_mode()
    }

    /// $DE00 = $22 on a Nordic or Atomic Power: ROM at $8000 and RAM at
    /// $A000.
    fn nordic_mode(&self) -> bool {
        match self.kind {
            CartType::AtomicPower => self.state.control & 0xe7 == 0x22,
            CartType::NordicReplay => self.state.control & 0x67 == 0x22,
            _ => false,
        }
    }

    fn rr_ram_bank(&self) -> u8 {
        (self.state.extra >> RR_RAM_BANK) as u8 & 3
    }

    /// Bank of the RAM of a Retro Replay in the I/O window.
    fn rr_io_ram_bank(&self) -> u8 {
        if self.rr(RR_ALLOW_BANK) {
            self.rr_ram_bank()
        } else {
            0
        }
    }

    pub(super) fn freezer_reset(&mut self) {
        self.state.extra &= RR_PRESSED;
        match self.kind {
            CartType::ActionReplay3 | CartType::ActionReplay4 => self.state.bank = 1,
            CartType::FinalCartridge3 => self.state.control = 0x40,
            _ => {}
        }
    }

    /// The button. False when the board ignores it.
    pub(super) fn freezer_freeze(&mut self) -> bool {
        if self.kind == CartType::RetroReplay || self.kind == CartType::NordicReplay {
            self.state.extra |= RR_PRESSED;
            if self.rr(RR_NO_FREEZE) {
                return false;
            }
            self.state.extra &= !(3 << RR_RAM_BANK);
            self.state.extra |= RR_FROZEN;
        }
        self.state.disabled = false;
        self.state.lines = CartLines::ULTIMAX;
        match self.kind {
            CartType::FinalCartridge | CartType::KcsPower | CartType::FreezeFrame => {
                self.state.extra = NMI_PULSE;
            }
            CartType::FinalCartridge3 => self.state.extra |= JUST_FROZEN,
            CartType::AtomicPower => {
                self.state.extra |= JUST_FROZEN;
                self.state.control = 0x23;
                self.state.bank = 0;
            }
            _ => {
                self.state.extra |= JUST_FROZEN;
                self.state.control = 0;
                self.state.bank = 0;
            }
        }
        self.state.nmi = true;
        true
    }

    /// One cycle: end of the pulse of the button.
    pub(super) fn freezer_tick(&mut self) {
        if matches!(
            self.kind,
            CartType::FinalCartridge | CartType::KcsPower | CartType::FreezeFrame
        ) && self.state.extra > 0
        {
            self.state.extra -= 1;
            if self.state.extra == 0 {
                self.state.nmi = false;
            }
        }
    }

    /// The boards that react to a read of I/O 1 or 2.
    pub(super) fn freezer_read_access(&mut self, addr: u16, vic_byte: u8) {
        let io1 = (0xde00..=0xdeff).contains(&addr);
        let io2 = (0xdf00..=0xdfff).contains(&addr);
        match self.kind {
            CartType::FinalCartridge if io1 => self.state.lines = CartLines::NONE,
            CartType::FinalCartridge if io2 => self.state.lines = CartLines::MODE_16K,
            // GAME follows R/W, EXROM address line 1.
            CartType::KcsPower if io1 => {
                self.state.lines = CartLines {
                    exrom: addr & 2 != 0,
                    game: true,
                }
            }
            // Only these two addresses.
            CartType::FreezeFrame if addr == 0xde00 => self.state.lines = CartLines::MODE_16K,
            CartType::FreezeFrame if addr == 0xdf00 => self.state.lines = CartLines::NONE,
            CartType::AtomicPower if io1 => self.freezer_io_write(addr, vic_byte),
            _ => {}
        }
    }

    pub(super) fn freezer_io_write(&mut self, addr: u16, value: u8) {
        let io1 = addr < 0xdf00;
        match self.kind {
            CartType::AtomicPower if io1 && !self.state.disabled => {
                self.state.control = value;
                self.state.extra &= !JUST_FROZEN;
                self.state.bank = value >> 3 & 3;
                if value & 0x40 != 0 {
                    self.state.nmi = false;
                }
                self.state.lines = self.lines_with_ram(value);
                self.state.disabled = value & 0x04 != 0;
            }
            CartType::RetroReplay | CartType::NordicReplay
                if !self.state.disabled && matches!(addr, 0xde00 | 0xde01) =>
            {
                self.retro_replay_register(addr, value);
            }
            CartType::ActionReplay3 if io1 && !self.state.disabled => {
                self.state.bank = value & 1;
                self.state.lines = CartLines {
                    exrom: value & 8 == 0,
                    game: true,
                };
                self.end_freeze(value);
            }
            CartType::ActionReplay4 if io1 && !self.state.disabled => {
                self.state.bank = value & 1 | value >> 3 & 2;
                self.state.lines = CartLines {
                    exrom: value & 8 == 0,
                    game: value & 2 != 0,
                };
                self.end_freeze(value);
            }
            CartType::FinalCartridge => {
                self.state.lines = if io1 {
                    CartLines::NONE
                } else {
                    CartLines::MODE_16K
                }
            }
            CartType::FinalCartridge3 if addr == 0xdfff && !self.state.disabled => {
                self.state.control = value;
                self.state.extra &= !JUST_FROZEN;
                self.state.bank = value & self.bank_mask;
                self.state.lines = CartLines {
                    exrom: value & 0x10 != 0,
                    game: value & 0x20 != 0,
                };
                self.state.nmi = value & 0x40 == 0;
                self.state.disabled = value & 0x80 != 0;
            }
            CartType::KcsPower if io1 => {
                self.state.lines = CartLines {
                    exrom: addr & 2 != 0,
                    game: false,
                }
            }
            CartType::SuperSnapshot5 if io1 && !self.state.disabled => {
                self.state.control = value;
                self.state.extra &= !JUST_FROZEN;
                self.state.bank = (value >> 2 & 1 | value >> 3 & 6) & self.bank_mask;
                self.state.lines = CartLines {
                    exrom: value & 2 == 0,
                    game: value & 1 != 0,
                };
                if value & 1 != 0 {
                    self.state.nmi = false;
                }
                self.state.disabled = value & 8 != 0;
            }
            _ => {}
        }
        if !io1 {
            self.freezer_io2_ram_write(addr, value);
        } else if let Some(Shown::Ram(bank)) = self.io_shown(addr) {
            self.write_ram(bank, addr, value);
        }
    }

    /// Bit 2 of an Action Replay 3 or 4.
    fn end_freeze(&mut self, value: u8) {
        if value & 4 != 0 {
            self.state.disabled = true;
            self.state.nmi = false;
        }
    }

    fn retro_replay_register(&mut self, addr: u16, value: u8) {
        let low = value >> 3 & 3;
        self.state.bank = value >> 5 & 4 | low;
        self.state.extra &= !(3 << RR_RAM_BANK);
        self.state.extra |= u16::from(low) << RR_RAM_BANK;
        if addr & 1 != 0 {
            self.state.extra &= !RR_CLOCK_PORT;
            self.state.extra |= u16::from(value) & RR_CLOCK_PORT;
            if !self.rr(RR_LOCKED) {
                self.state.extra |=
                    RR_LOCKED | u16::from(value) & (RR_ALLOW_BANK | RR_NO_FREEZE | RR_REU);
            }
            self.mask_retro_bank();
            return;
        }
        self.state.extra &= !JUST_FROZEN;
        self.state.control = value;
        self.state.disabled = value & 0x04 != 0;
        self.mask_retro_bank();
        if self.rr(RR_FROZEN) {
            if value & 0x40 == 0 {
                return;
            }
            self.state.extra &= !RR_FROZEN;
            self.state.nmi = false;
        }
        self.state.lines = self.lines_with_ram(value);
    }

    /// When the RAM is on, the two low bits of the bank choose the RAM only,
    /// unless bit 1 of $DE01 is set.
    fn mask_retro_bank(&mut self) {
        let ram = self.state.control & 0x20 != 0;
        if ram && !self.nordic_mode() && !self.rr(RR_ALLOW_BANK) {
            self.state.bank &= 4;
        }
    }

    fn write_ram(&mut self, bank: u8, addr: u16, value: u8) {
        let at = usize::from(bank) * BANK_SIZE + (addr as usize & (BANK_SIZE - 1));
        if let Some(byte) = self.state.ram.get_mut(at) {
            *byte = value;
        }
    }

    fn freezer_io2_ram_write(&mut self, addr: u16, value: u8) {
        if self.kind == CartType::KcsPower {
            if addr & 0x80 == 0 {
                self.state.ram[addr as usize & 0x7f] = value;
            }
        } else if let Some(Shown::Ram(bank)) = self.io_shown(addr) {
            self.write_ram(bank, addr, value);
        }
    }

    /// What answers in the ROML window (`romh` false) or in the ROMH one.
    pub(super) fn window_shown(&self, romh: bool) -> Shown {
        let state = &self.state;
        let ram = state.control & 0x20 != 0;
        match self.kind {
            CartType::AtomicPower if self.nordic_mode() => {
                if romh {
                    Shown::Ram(0)
                } else {
                    Shown::RomL
                }
            }
            _ if !romh && self.writes_through() && !state.lines.ultimax() => Shown::C64,
            CartType::AtomicPower if ram && !romh => Shown::Ram(0),
            CartType::RetroReplay | CartType::NordicReplay => {
                if self.nordic_mode() && romh {
                    Shown::Ram(self.rr_ram_bank())
                } else if self.rr(RR_FROZEN) && !romh {
                    Shown::Open
                } else if romh || self.nordic_mode() {
                    Shown::RomL
                } else if ram {
                    Shown::Ram(self.rr_ram_bank())
                } else if state.lines == CartLines::MODE_16K {
                    Shown::Open
                } else {
                    Shown::RomL
                }
            }
            CartType::AtomicPower
            | CartType::ActionReplay3
            | CartType::ActionReplay4
            | CartType::FreezeFrame => Shown::RomL,
            CartType::SuperSnapshot5 if !romh && state.lines.ultimax() => Shown::Ram(0),
            CartType::SuperSnapshot5 if !romh && state.disabled => Shown::Zeros,
            _ if romh => Shown::RomH,
            _ => Shown::RomL,
        }
    }

    /// The clock port of a Retro Replay, where nothing is plugged in.
    fn at_clock_port(&self, addr: u16) -> bool {
        matches!(self.kind, CartType::RetroReplay | CartType::NordicReplay)
            && self.rr(RR_CLOCK_PORT)
            && (0xde02..=0xde0f).contains(&addr)
    }

    /// What answers in the page of I/O 1 or 2 of `addr`; `None` for the
    /// boards or the addresses that are not a copy of a window.
    fn io_shown(&self, addr: u16) -> Option<Shown> {
        if self.at_clock_port(addr) {
            return None;
        }
        let io1 = addr < 0xdf00;
        let state = &self.state;
        let ram = state.control & 0x20 != 0;
        match self.kind {
            CartType::AtomicPower if !io1 && !state.disabled => {
                Some(if ram { Shown::Ram(0) } else { Shown::RomL })
            }
            CartType::RetroReplay | CartType::NordicReplay
                if !state.disabled
                    && io1 == self.rr(RR_REU)
                    && !matches!(addr, 0xde00 | 0xde01) =>
            {
                if self.rr(RR_FROZEN) {
                    None
                } else if ram {
                    Some(Shown::Ram(self.rr_io_ram_bank()))
                } else {
                    (state.control & 1 == 0).then_some(Shown::RomL)
                }
            }
            CartType::ActionReplay3 | CartType::ActionReplay4 if !io1 && !state.disabled => {
                Some(Shown::RomL)
            }
            CartType::FinalCartridge | CartType::FinalCartridge3 => Some(Shown::RomL),
            CartType::KcsPower if io1 => Some(Shown::RomL),
            CartType::SuperSnapshot5 if io1 && !state.disabled => Some(Shown::RomL),
            _ => None,
        }
    }

    /// The byte of `shown` at the offset of `addr` in 8K.
    pub(super) fn shown_byte(&self, shown: Shown, addr: u16) -> Option<u8> {
        match shown {
            Shown::RomL => Some(self.roml.byte(self.state.bank, addr)),
            Shown::RomH => Some(self.romh.byte(self.state.bank, addr)),
            Shown::Ram(bank) => {
                let at = usize::from(bank) * BANK_SIZE + (addr as usize & (BANK_SIZE - 1));
                self.state.ram.get(at).copied()
            }
            Shown::Zeros => Some(0),
            Shown::C64 | Shown::Open => None,
        }
    }

    pub(super) fn freezer_io_read(&self, addr: u16, vic_byte: u8) -> Option<u8> {
        match self.kind {
            CartType::KcsPower if addr >= 0xdf80 => Some(
                u8::from(self.state.lines.exrom) << 7
                    | u8::from(self.state.lines.game) << 6
                    | vic_byte & 0x3f,
            ),
            CartType::KcsPower if addr >= 0xdf00 => Some(self.state.ram[addr as usize & 0x7f]),
            CartType::RetroReplay | CartType::NordicReplay
                if !self.state.disabled && matches!(addr, 0xde00 | 0xde01) =>
            {
                let bank = self.state.bank & 4 | self.rr_ram_bank();
                Some(
                    (bank & 3) << 3
                        | (bank & 4) << 5
                        | (self.state.extra & (RR_ALLOW_BANK | RR_REU)) as u8
                        | u8::from(self.rr(RR_PRESSED)) << 2,
                )
            }
            _ if self.at_clock_port(addr) => Some(0),
            _ => self.shown_byte(self.io_shown(addr)?, addr),
        }
    }

    /// A write in the ROML or ROMH window; returns whether the board keeps
    /// it from the C64 RAM.
    pub(super) fn freezer_rom_write(&mut self, romh: bool, addr: u16, value: u8) -> bool {
        let ram = self.state.control & 0x20 != 0;
        let target = match self.kind {
            // Its RAM is written even where it cannot be read: after a
            // freeze, or switched off.
            CartType::RetroReplay | CartType::NordicReplay if !romh => {
                let reached = self.kind == CartType::NordicReplay || self.state.lines.ultimax();
                (ram && reached && !self.nordic_mode()).then(|| self.rr_ram_bank())
            }
            CartType::AtomicPower if !romh => (ram && !self.nordic_mode()).then_some(0),
            _ => match self.window_shown(romh) {
                Shown::Ram(bank) => Some(bank),
                _ => None,
            },
        };
        if let Some(bank) = target {
            self.write_ram(bank, addr, value);
        }
        romh && self.nordic_mode()
    }

    /// The bank of ROM the VIC-II sees in Ultimax mode, `None` when it sees
    /// the C64 instead: some boards change GAME only while the CPU has the
    /// bus.
    pub(super) fn freezer_vic_bank(&self) -> Option<&[u8]> {
        let just_frozen = self.rr(JUST_FROZEN);
        let seen = match self.kind {
            CartType::AtomicPower | CartType::RetroReplay | CartType::NordicReplay => just_frozen,
            CartType::FinalCartridge3 => !just_frozen,
            CartType::FreezeFrame => false,
            _ => true,
        };
        if !seen || !self.state.lines.ultimax() {
            return None;
        }
        match self.window_shown(true) {
            Shown::RomH => self.romh.bank(self.state.bank),
            _ => self.roml.bank(self.state.bank),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::crt;
    use super::*;

    /// `count` banks of 8K at $8000, full of $10, $11...
    fn board(kind: u16, count: u8) -> Cartridge {
        let chips: Vec<_> = (0..count)
            .map(|n| (u16::from(n), 0x8000, vec![0x10 + n; BANK_SIZE]))
            .collect();
        Cartridge::from_crt(&crt(kind, 0, 1, &chips)).unwrap()
    }

    /// The same with banks of 16K: $10, $11 at ROML, $20, $21 at ROMH.
    fn board_16k(kind: u16, count: u8) -> Cartridge {
        let chips: Vec<_> = (0..count)
            .map(|n| {
                let mut data = vec![0x10 + n; BANK_SIZE];
                data.extend(vec![0x20 + n; BANK_SIZE]);
                (u16::from(n), 0x8000, data)
            })
            .collect();
        Cartridge::from_crt(&crt(kind, 0, 0, &chips)).unwrap()
    }

    /// The bytes at ROML and ROMH; $C6 is the C64 RAM, $FF the open bus.
    fn windows(c: &Cartridge) -> (u8, u8) {
        let read = |romh, addr| c.window_read(romh, addr, 0xc6, 0xff);
        (read(false, 0x8000), read(true, 0xa000))
    }

    #[test]
    fn freeze_pulses_nmi_on_boards_that_cannot_release_it() {
        for mut c in [board_16k(13, 1), board(45, 1), board_16k(2, 1)] {
            assert!(c.freeze());
            assert!(c.nmi() && c.lines().ultimax());
            for _ in 0..NMI_PULSE {
                assert!(c.nmi());
                c.tick();
            }
            assert!(!c.nmi(), "{:?}", c.kind());
            assert!(c.lines().ultimax());
        }
    }

    #[test]
    fn every_freezer_comes_back_from_its_crt_file() {
        for id in [1, 2, 3, 9, 13, 20, 30, 35, 36, 45] {
            let mut c = match id {
                2 | 3 | 13 | 20 => board_16k(id, 1),
                _ => board(id, 2),
            };
            assert!(c.kind().can_freeze());
            let again = Cartridge::from_crt(&c.to_crt()).unwrap();
            assert_eq!(again.kind(), c.kind());
            assert_eq!(windows(&again), windows(&c));
            // The reset button: the state of the start, the RAM kept.
            let lines = c.lines();
            if let Some(byte) = c.state.ram.first_mut() {
                *byte = 0x5a;
            }
            assert!(c.freeze());
            c.reset();
            assert!(!c.nmi());
            assert_eq!(c.lines(), lines);
            assert!(c.state.ram.first().is_none_or(|&b| b == 0x5a));
        }
    }

    #[test]
    fn atomic_power_has_its_ram_at_a000_in_mode_22() {
        let mut c = board(9, 4);
        c.io_write(0xde00, 0x2a);
        assert_eq!(c.lines(), CartLines::MODE_16K);
        // The board keeps the byte from the C64 RAM.
        assert!(c.rom_write(true, false, 0xa000, 0x77));
        assert_eq!(windows(&c), (0x11, 0x77));
        // $62: both RAMs are written, the one of the C64 is read.
        c.io_write(0xde00, 0x62);
        assert!(!c.rom_write(false, false, 0x8000, 0x78));
        assert_eq!(windows(&c).0, 0xc6);
        c.io_write(0xde00, 0x20);
        assert_eq!(windows(&c).0, 0x78);
        // The freeze lasts until bit 6.
        assert!(c.freeze());
        assert!(c.vic_romh().is_some());
        c.io_write(0xde00, 0x03);
        assert!(c.nmi() && c.vic_romh().is_none());
        c.io_write(0xde00, 0x40);
        assert!(!c.nmi());
    }

    #[test]
    fn retro_replay_banks_and_status() {
        let mut c = board(36, 8);
        c.io_write(0xde00, 0x90);
        assert_eq!(windows(&c).0, 0x16);
        assert_eq!(c.io_read(0xde00, 0), Some(0x90));
        // Four banks of RAM; $DF00 shows the first one only.
        for (bank, value) in [(0x00, 1), (0x08, 2), (0x10, 3), (0x18, 4)] {
            c.io_write(0xde00, 0x23 | bank);
            c.rom_write(false, true, 0x9f00, value);
        }
        assert_eq!(c.window_read(false, 0x9f00, 0, 0), 4);
        assert_eq!(c.io_read(0xdf00, 0), Some(1));
        // Bit 1 of $DE01: every bank. It is written once.
        c.io_write(0xde01, 0x1a);
        assert_eq!(c.io_read(0xdf00, 0), Some(4));
        c.io_write(0xde01, 0x18);
        assert_eq!(c.io_read(0xdf00, 0), Some(4));
        // The clock port, with nothing on it.
        c.io_write(0xde01, 0x01);
        assert_eq!(c.io_read(0xde02, 0x55), Some(0));
        c.io_write(0xde01, 0x00);
        assert_eq!(c.io_read(0xde02, 0x55), None);
        // Frozen until bit 6 of $DE00; bit 2 of the status then stays.
        assert!(c.freeze());
        c.io_write(0xde00, 0x00);
        assert!(c.nmi() && c.lines().ultimax());
        c.io_write(0xde00, 0x40);
        assert!(!c.nmi());
        assert_eq!(c.lines(), CartLines::MODE_8K);
        c.reset();
        assert_eq!(c.io_read(0xde00, 0), Some(0x04));
        // Bit 2 of $DE01 disables the button.
        c.io_write(0xde01, 0x04);
        assert!(!c.freeze());
        assert!(!c.nmi());
    }

    #[test]
    fn nordic_replay_is_a_subtype() {
        let mut file = board(36, 8).to_crt();
        // Subtype 1, in version 1.1 of the format.
        (file[0x15], file[0x1a]) = (1, 1);
        let mut c = Cartridge::from_crt(&file).unwrap();
        assert_eq!(c.kind(), CartType::NordicReplay);
        assert_eq!(c.to_crt(), file);
        c.io_write(0xde00, 0x22);
        assert!(c.rom_write(true, false, 0xa000, 0x77));
        assert_eq!(windows(&c), (0x10, 0x77));
        file[0x15] = 0;
        let old = Cartridge::from_crt(&file).unwrap();
        assert_eq!(old.kind(), CartType::RetroReplay);
    }

    #[test]
    fn action_replay_3_and_4_registers() {
        let mut c = board(35, 2);
        assert_eq!((c.lines(), windows(&c).0), (CartLines::MODE_8K, 0x11));
        c.io_write(0xde00, 0x08);
        assert_eq!((c.lines(), windows(&c).0), (CartLines::MODE_8K, 0x10));
        let mut c = board(30, 4);
        c.io_write(0xde00, 0x12 | 0x08);
        assert_eq!((c.lines(), windows(&c).0), (CartLines::MODE_8K, 0x12));
        // Bit 2: end of the freeze, and off until the next reset.
        assert!(c.freeze());
        c.io_write(0xde00, 0x04);
        assert!(!c.nmi());
        c.io_write(0xde00, 0x1a);
        assert_eq!(windows(&c).0, 0x10);
        assert_eq!(c.io_read(0xdf00, 0), None);
    }

    #[test]
    fn final_cartridge_answers_to_io_accesses() {
        let mut c = board_16k(13, 1);
        assert_eq!(windows(&c), (0x10, 0x20));
        c.read_access(0xde00, 0);
        assert_eq!(c.lines(), CartLines::NONE);
        // Its ROM still shows in both pages.
        assert_eq!(c.io_read(0xde10, 0), Some(0x10));
        c.io_write(0xdf00, 0);
        assert_eq!(c.lines(), CartLines::MODE_16K);
    }

    #[test]
    fn final_cartridge_3_register() {
        let mut c = board_16k(3, 4);
        assert!(!c.nmi());
        c.io_write(0xdfff, 0x62);
        assert_eq!((c.lines(), windows(&c)), (CartLines::MODE_8K, (0x12, 0x22)));
        // Only $DFFF; bit 6 low pulls NMI.
        c.io_write(0xdffe, 0x43);
        assert_eq!(windows(&c).0, 0x12);
        c.io_write(0xdfff, 0x03);
        assert!(c.nmi());
        // Bit 7 hides the register, a freeze shows it again.
        c.io_write(0xdfff, 0xf0);
        assert_eq!(c.lines(), CartLines::NONE);
        c.io_write(0xdfff, 0x40);
        assert_eq!(c.lines(), CartLines::NONE);
        assert!(c.freeze());
        c.io_write(0xdfff, 0x40);
        assert_eq!(c.lines(), CartLines::MODE_16K);
    }

    #[test]
    fn kcs_power_modes_come_from_the_address() {
        let mut c = board_16k(2, 1);
        c.read_access(0xde00, 0);
        assert_eq!(c.lines(), CartLines::MODE_8K);
        c.read_access(0xde02, 0);
        assert_eq!(c.lines(), CartLines::NONE);
        c.io_write(0xde00, 0);
        assert_eq!(c.lines(), CartLines::MODE_16K);
        c.io_write(0xde02, 0);
        assert!(c.lines().ultimax());
        // EXROM and GAME in bits 7 and 6.
        assert_eq!(c.io_read(0xdf80, 0xff), Some(0xbf));
        c.io_write(0xdf05, 0x99);
        assert_eq!(c.io_read(0xdf05, 0), Some(0x99));
    }

    #[test]
    fn super_snapshot_register() {
        let mut c = board_16k(20, 4);
        // Starts in Ultimax mode, RAM at ROML.
        assert!(c.lines().ultimax());
        c.rom_write(false, true, 0x8000, 0x42);
        assert_eq!(windows(&c), (0x42, 0x20));
        c.io_write(0xde00, 0x07);
        assert_eq!((c.lines(), windows(&c).0), (CartLines::MODE_8K, 0x11));
        c.io_write(0xde00, 0x0b);
        assert_eq!(c.io_read(0xde00, 0), None);
        c.io_write(0xde00, 0x07);
        assert_eq!(windows(&c).0, 0);
    }

    #[test]
    fn freeze_frame_reacts_to_reads() {
        let mut c = board(45, 1);
        assert_eq!(c.lines(), CartLines::MODE_8K);
        c.read_access(0xdf00, 0);
        assert_eq!(c.lines(), CartLines::NONE);
        c.read_access(0xde01, 0);
        assert_eq!(c.lines(), CartLines::NONE);
        c.read_access(0xde00, 0);
        assert_eq!(c.lines(), CartLines::MODE_16K);
        assert_eq!(windows(&c), (0x10, 0x10));
    }
}
