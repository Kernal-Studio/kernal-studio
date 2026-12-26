//! The bus of a TED machine (C16, Plus/4; decision 0022), when
//! [`Memory::ted`] is set: the same RAM, keyboard and processor as the C64,
//! with the memory map, ROM banks and I/O of the TED machines. The C64's
//! chips stay in `Memory` and are not ticked.

use super::{Memory, Region};
use crate::Machine;
use crate::ted::{TedMemory, key_position};

/// What a TED machine adds to `Memory`; saved in snapshots from version
/// 14.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct TedPart {
    pub ted: crate::ted::Ted,
    pub machine: Machine,
    /// ROM visible at $8000-$FFFF (written at $FF3E), or RAM ($FF3F).
    pub rom_on: bool,
    /// ROM banks chosen by a write to $FDD0-$FDDF: bits 0-1 the one at
    /// $8000, bits 2-3 the one at $C000.
    pub banks: u8,
    /// Keyboard columns driven by the latch at $FD30 (0 = selected).
    pub key_columns: u8,
    /// Read line of the datasette (port bit 4): it changes at the end of
    /// each pulse of the tape (half-waves), high at first.
    pub tape_level: bool,
    /// RAM of a C16 with a memory expansion: 32 or 64 KB (0: the 16 KB of
    /// the machine). Saved apart in snapshots.
    #[serde(skip)]
    pub ram_kb: u8,
    /// Serial port of the Plus/4 (not on the C16). Saved apart in
    /// snapshots.
    #[serde(skip)]
    pub acia: crate::acia::Acia,
}

impl TedPart {
    pub fn new(machine: Machine, timing: &'static crate::Timing) -> Self {
        let mut part = Self {
            ted: crate::ted::Ted::with_timing(timing),
            machine,
            ..Self::default()
        };
        part.reset();
        part
    }

    pub fn reset(&mut self) {
        self.ted.reset();
        self.rom_on = true;
        self.banks = 0;
        self.key_columns = 0xff;
        self.tape_level = true;
        self.acia.reset();
    }

    /// RAM address lines: 16 KB on the C16 (mirrored), or 32 or 64 KB with
    /// an expansion; 64 KB on the Plus/4.
    pub fn ram_mask(&self) -> u16 {
        match (self.machine, self.ram_kb) {
            (Machine::C16, 32) => 0x7fff,
            (Machine::C16, 64) => 0xffff,
            (Machine::C16, _) => 0x3fff,
            _ => 0xffff,
        }
    }

    /// KB of RAM: 16, 32 or 64.
    pub fn ram_size(&self) -> u16 {
        (u32::from(self.ram_mask()) + 1).div_ceil(1024) as u16
    }
}

impl Memory {
    fn ted_part(&self) -> &TedPart {
        self.ted.as_deref().expect("TED machine")
    }

    /// KERNAL of the TED machine for the standard.
    fn ted_kernal(&self) -> Option<&[u8]> {
        match self.timing().standard {
            crate::VideoStandard::Pal => self.roms.plus4_kernal.as_deref(),
            crate::VideoStandard::Ntsc => self.roms.plus4_kernal_ntsc.as_deref(),
        }
    }

    /// ROM chip at $8000 (`high` false) or $C000 in the bank chosen.
    fn ted_rom(&self, high: bool) -> Option<&[u8]> {
        let part = self.ted_part();
        let bank = if high { part.banks >> 2 } else { part.banks } & 3;
        let plus4 = part.machine == Machine::Plus4;
        match (high, bank) {
            (false, 0) => self.roms.plus4_basic.as_deref(),
            (true, 0) => self.ted_kernal(),
            (false, 1) if plus4 => self.roms.plus4_function_lo.as_deref(),
            (true, 1) if plus4 => self.roms.plus4_function_hi.as_deref(),
            _ => None,
        }
    }

    /// The TED and the ROM map, for the debugger (`None` on a C64 or C128).
    pub fn ted_view(&self) -> Option<crate::ted::TedView> {
        let part = self.ted.as_deref()?;
        let mut view = part.ted.view(self.ted_keys());
        view.regs[0x13] = part.ted.peek_charset(part.rom_on);
        view.rom_on = part.rom_on;
        view.banks = part.banks;
        Some(view)
    }

    /// Where `addr` is for the CPU of a TED machine.
    pub(super) fn ted_region(&self, addr: u16) -> Region {
        let part = self.ted_part();
        match addr {
            0xfd00..=0xff3f => Region::Io,
            0x8000..=0xffff if part.rom_on => {
                if addr >= 0xc000 {
                    Region::Kernal
                } else {
                    Region::Basic
                }
            }
            _ => Region::Ram,
        }
    }

    pub(super) fn ted_peek(&self, addr: u16) -> u8 {
        match addr {
            0x0000 => return self.port_ddr,
            0x0001 => return self.ted_port_read(),
            _ => {}
        }
        let part = self.ted_part();
        match self.ted_region(addr) {
            Region::Io => self.ted_io_read(addr),
            Region::Kernal | Region::Basic => {
                // The banking code at $FC00 and the top page stay those of
                // the KERNAL whatever the bank.
                let chip = if (0xfc00..=0xfcff).contains(&addr) || addr >= 0xff40 {
                    self.ted_kernal()
                } else {
                    self.ted_rom(addr >= 0xc000)
                };
                chip.map_or(0xff, |r| r[usize::from(addr & 0x3fff)])
            }
            _ => self.ram[usize::from(addr & part.ram_mask())],
        }
    }

    fn ted_io_read(&self, addr: u16) -> u8 {
        let part = self.ted_part();
        match addr {
            // Bit 2: the datasette's key sense (0 = a key is down).
            0xfd10..=0xfd1f => !(u8::from(self.datasette.sense()) << 2),
            0xfd30..=0xfd3f => part.key_columns,
            0xfd00..=0xfd0f if part.machine == Machine::Plus4 => part.acia.read(addr as u8),
            0xfef0..=0xfeff if self.d1551.is_some() => {
                self.d1551().map_or(0xff, |d| d.host_read(addr as u8 & 7))
            }
            0xff13 => part.ted.peek_charset(part.rom_on),
            0xff08 => part.ted.peek(0x08, self.ted_keys()),
            // The other registers do not need the keys.
            0xff00..=0xff3f => part.ted.peek((addr & 0x3f) as u8, 0xff),
            // User port, 1551 and the other holes, the C16's ACIA: nothing
            // answers.
            _ => 0xff,
        }
    }

    /// Port of the 7501: outputs from the data register; inputs: bit 7
    /// DATA and bit 6 CLK of the serial bus (low while the port's own bits 0
    /// and 1 or a drive pull them; see `update_serial_bus`), bit 4 the
    /// datasette's read line (high without a tape), bit 5 not connected
    /// (low). As VICE `xplus4` reads it.
    pub(super) fn ted_port_read(&self) -> u8 {
        let out = self.port_data & self.port_ddr;
        let tape = self.ted.as_deref().is_none_or(|t| t.tape_level);
        let inputs = 0x0f | (u8::from(tape) << 4) | (self.cia2.pa_input & 0xc0);
        out | (inputs & !self.port_ddr)
    }

    /// Rows pulled low on the $FF08 inputs: keys of the columns chosen at
    /// $FD30, and the joysticks chosen by the value written to $FF08 (bit
    /// 2 low: joystick 1, fire on bit 6; bit 1 low: joystick 2, fire on
    /// bit 7).
    fn ted_keys(&self) -> u8 {
        let part = self.ted_part();
        let mut low = 0u8;
        for (col, row) in self.ted_pressed() {
            if part.key_columns & (1 << col) == 0 {
                low |= 1 << row;
            }
        }
        let latch = part.ted.keyboard_latch();
        let joy = self.keyboard.joysticks();
        for (port, select, fire) in [(0, 0x04, 0x40), (1, 0x02, 0x80)] {
            if latch & select == 0 {
                let bits = joy[port];
                low |= bits & 0x0f;
                if bits & 0x10 != 0 {
                    low |= fire;
                }
            }
        }
        !low
    }

    /// Keys held, as positions on the Plus/4 matrix. SHIFT with a cursor
    /// key of the C64 layout (the PC's up and left arrows) becomes the
    /// Plus/4's own cursor key.
    fn ted_pressed(&self) -> Vec<(u8, u8)> {
        use crate::keyboard::C64Key;
        let mut keys = self.keyboard.held_keys();
        let shifted = keys.contains(&C64Key::LeftShift) || keys.contains(&C64Key::RightShift);
        if shifted {
            let mut turned = false;
            for k in &mut keys {
                match k {
                    C64Key::CursorDown => *k = C64Key::Up,
                    C64Key::CursorRight => *k = C64Key::Left,
                    _ => continue,
                }
                turned = true;
            }
            if turned {
                keys.retain(|k| !matches!(k, C64Key::LeftShift | C64Key::RightShift));
            }
        }
        keys.into_iter().filter_map(key_position).collect()
    }

    pub(super) fn ted_write(&mut self, addr: u16, value: u8) {
        match addr {
            0x0000 => self.port_ddr = value,
            0x0001 => self.port_data = value,
            _ => {}
        }
        if addr < 2 {
            self.update_serial_bus();
        }
        if (0xfef0..=0xfeff).contains(&addr) && self.d1551.is_some() {
            self.sync_1551();
            if let Some(d) = self.d1551_mut() {
                d.host_write(addr as u8 & 7, value);
            }
        }
        let mask = self.ted_part().ram_mask();
        let part = self.ted.as_deref_mut().expect("TED machine");
        match addr {
            0xfd30..=0xfd3f => part.key_columns = value,
            0xfd00..=0xfd0f if part.machine == Machine::Plus4 => part.acia.write(addr as u8, value),
            0xfdd0..=0xfddf => part.banks = (addr & 0x0f) as u8,
            0xff3e => part.rom_on = true,
            0xff3f => part.rom_on = false,
            0xff00..=0xff3d => part.ted.write((addr & 0x3f) as u8, value),
            0xfd00..=0xff3f => {}
            // Writes reach the RAM, under the ROM too.
            _ => self.ram[usize::from(addr & mask)] = value,
        }
    }

    /// One CPU access: one cycle of the double clock, two at single clock;
    /// a DMA line holds the CPU first.
    pub(super) fn ted_access_cycle(&mut self) {
        self.irq_before_last_access = self.irq();
        while self.ted_part().ted.blocks_cpu() {
            self.ted_tick();
            self.stolen_cycles += 1;
        }
        let single = self.ted_part().ted.single_clock();
        self.ted_tick();
        if single {
            self.ted_tick();
            self.stolen_cycles += 1;
        }
    }

    /// See [`crate::ted::Ted::move_beam_back`]; false on a C64.
    pub fn ted_move_beam_back(&mut self, cycles: u8) -> bool {
        self.ted
            .as_deref_mut()
            .is_some_and(|t| t.ted.move_beam_back(cycles))
    }

    /// One cycle of the double clock of the TED machine.
    pub(super) fn ted_tick(&mut self) {
        self.clock += 1;
        let Some(part) = self.ted.as_deref_mut() else {
            return;
        };
        let rom = |high: bool| -> Option<&[u8]> {
            let bank = if high { part.banks >> 2 } else { part.banks } & 3;
            let plus4 = part.machine == Machine::Plus4;
            let kernal = match part.ted.timing().standard {
                crate::VideoStandard::Pal => self.roms.plus4_kernal.as_deref(),
                crate::VideoStandard::Ntsc => self.roms.plus4_kernal_ntsc.as_deref(),
            };
            match (high, bank) {
                (false, 0) => self.roms.plus4_basic.as_deref(),
                (true, 0) => kernal,
                (false, 1) if plus4 => self.roms.plus4_function_lo.as_deref(),
                (true, 1) if plus4 => self.roms.plus4_function_hi.as_deref(),
                _ => None,
            }
        };
        let mem = TedMemory {
            ram: &self.ram,
            ram_mask: part.ram_mask(),
            rom_low: rom(false),
            rom_high: rom(true),
        };
        part.ted.tick(&mem);
        // Datasette: the motor runs while port bit 3, an output, is at 0;
        // the write line is port bit 1 (also the serial bus CLK).
        let out = self.port_data & self.port_ddr;
        let motor = self.port_ddr & 0x08 != 0 && out & 0x08 == 0;
        if self.datasette.tick_lines(motor, out & 0x02 != 0) {
            part.tape_level = self.datasette.half_wave_level();
        }
        self.keyboard.tick();
    }
}
