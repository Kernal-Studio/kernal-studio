//! The complete machine: 6510 CPU and memory.

use c64_i18n::tr;

use crate::bus::Bus;
use crate::cpu::{Cpu, CpuState};
use crate::memory::{Memory, Roms};
use crate::prg;

/// Start of BASIC programs on the C64 (see [`crate::machine::Rom`] for
/// the other machine).
pub const BASIC_START: u16 = 0x0801;

/// How a PRG was launched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Launch {
    /// BASIC program (loaded at $0801): `RUN` typed into the keyboard buffer.
    BasicRun,
    /// Machine code program: direct jump to its load address.
    Jump(u16),
}

pub struct C64 {
    pub cpu: Cpu,
    pub mem: Memory,
}

impl Default for C64 {
    fn default() -> Self {
        Self::new()
    }
}

impl C64 {
    /// Powered-on machine, already through reset.
    pub fn new() -> Self {
        let mut c64 = Self {
            cpu: Cpu::new(),
            mem: Memory::new(),
        };
        c64.reset();
        c64
    }

    /// Powered-on machine with its ROMs, through reset.
    pub fn with_roms(roms: Roms) -> Self {
        let mut mem = Memory::new();
        mem.set_roms(roms);
        let mut c64 = Self {
            cpu: Cpu::new(),
            mem,
        };
        c64.reset();
        c64
    }

    /// Timing of the machine (video standard, clock).
    pub fn timing(&self) -> &'static crate::Timing {
        self.mem.timing()
    }

    /// Changes the video standard (PAL or NTSC) and resets the machine, as
    /// when changing computers: the CPU clock, the VIC-II model and the
    /// mains frequency of the TOD clocks follow it. The KERNAL tells the two
    /// apart at reset and writes the result at $02A6 (1: PAL, 0: NTSC).
    pub fn set_video_standard(&mut self, standard: crate::VideoStandard) {
        if standard != self.timing().standard {
            self.mem.set_video_standard(standard);
            self.reset();
        }
    }

    /// Changes the computer (C64, C128, C16 or Plus/4) and resets it, as
    /// when changing computers. The C128 needs its four ROMs, the C16 and
    /// Plus/4 their KERNAL and BASIC: without them the machine stays as it
    /// is and the error names the missing ones.
    /// RAM of a C16: 16 KB, or 32 or 64 KB with a memory expansion (other
    /// sizes: 16). Restarts the machine when it changes; nothing on another
    /// machine.
    pub fn set_ted_ram(&mut self, kb: u16) {
        let kb = match kb {
            32 => 32,
            64 => 64,
            _ => 0,
        };
        if let Some(part) = self.mem.ted.as_deref_mut()
            && part.machine == crate::Machine::C16
            && part.ram_kb != kb
        {
            part.ram_kb = kb;
            self.reset();
        }
    }

    /// KB of RAM of the machine.
    pub fn ram_size(&self) -> u16 {
        self.mem.ted.as_deref().map_or(64, |t| t.ram_size())
    }

    pub fn set_machine(&mut self, machine: crate::Machine) -> Result<(), String> {
        if machine == self.mem.machine() {
            return Ok(());
        }
        if machine.has_ted() {
            let standard = self.timing().standard;
            let missing = self.mem.roms().missing_ted(standard);
            if !missing.is_empty() {
                return Err(tr!(
                    "ROMs of the {machine} missing: {roms}. They are set in File ▸ Settings ▸ \
                     Emulator ▸ C16 and Plus/4 ROMs.",
                    machine = machine.name(),
                    roms = missing.join(", ")
                ));
            }
            self.mem.c128 = None;
            self.mem.ted = Some(Box::new(crate::memory::TedPart::new(
                machine,
                crate::ted::timing(standard),
            )));
            self.mem.follow_machine_clock();
            self.mem.update_1551();
            self.reset();
            return Ok(());
        }
        // Checked before anything changes: a refusal leaves the machine as it is.
        if machine == crate::Machine::C128 {
            let missing = self.mem.roms().missing_c128();
            if !missing.is_empty() {
                return Err(tr!(
                    "ROMs of the C128 missing: {roms}. They are set in File ▸ Settings ▸ \
                     Emulator ▸ C128 ROMs.",
                    roms = missing.join(", ")
                ));
            }
        }
        self.mem.ted = None;
        self.mem.update_1551();
        self.mem.follow_machine_clock();
        self.mem.c128 = (machine == crate::Machine::C128).then(Box::default);
        self.reset();
        Ok(())
    }

    /// Puts a VIC-II of the other generation in the machine. Nothing is
    /// reset: the generations differ only by what they show and by the
    /// light pen.
    pub fn set_vic_model(&mut self, model: crate::VicModel) {
        self.mem.vic.set_model(model);
    }

    pub fn set_roms(&mut self, roms: Roms) {
        self.mem.set_roms(roms);
    }

    /// Plugs a cartridge in, or takes it out, then resets the machine (as
    /// after switching it off and on, without clearing the RAM). Returns the
    /// previous cartridge.
    pub fn set_cartridge(
        &mut self,
        cart: Option<crate::cartridge::Cartridge>,
    ) -> Option<crate::cartridge::Cartridge> {
        let old = self.mem.set_cartridge(cart);
        self.reset();
        old
    }

    pub fn reset(&mut self) {
        self.mem.reset();
        self.cpu.reset(&mut self.mem);
        self.mem.take_stolen_cycles();
        self.mem.fast_accesses = 0;
    }

    /// Executes one instruction; returns the number of cycles.
    pub fn step(&mut self) -> u32 {
        let cycles = self.cpu.step(&mut self.mem);
        self.mem.sync_drive();
        // Cycles during which the VIC-II held the CPU stalled.
        let stolen = self.mem.take_stolen_cycles();
        // `cpu.cycles` counts 1 MHz cycles: accesses made at 2 MHz count
        // for half.
        let fast = std::mem::take(&mut self.mem.fast_accesses);
        self.cpu.cycles = self.cpu.cycles + stolen - fast;
        self.cpu.set_irq(if self.cpu.early_irq_poll {
            self.mem.irq_one_cycle_earlier()
        } else {
            self.mem.irq()
        });
        // NMI is polled like IRQ: after a branch taken without a page
        // crossing, an edge that came on the last cycle is seen one
        // instruction later. The line stays active until the CIA is read, so
        // the edge is not lost.
        let nmi = self.mem.nmi();
        if !(self.cpu.early_irq_poll && nmi && !self.mem.nmi_one_cycle_earlier()) {
            self.cpu.set_nmi(nmi);
        }
        cycles + stolen as u32 - fast as u32
    }

    /// Executes instructions until at least `cycles` cycles have been
    /// consumed, or until the CPU jams. Returns the cycles consumed.
    pub fn run_for(&mut self, cycles: u64) -> u64 {
        let start = self.cpu.cycles;
        let end = start + cycles;
        while self.cpu.cycles < end && !self.cpu.jammed {
            self.step();
        }
        self.cpu.cycles - start
    }

    pub fn cpu_state(&self) -> CpuState {
        self.cpu.state()
    }

    pub fn peek(&self, addr: u16) -> u8 {
        self.mem.peek(addr)
    }

    /// Executes at most `max_cycles` cycles, stopping **before** the
    /// instruction at a breakpoint. With `skip_first`, the breakpoint at the
    /// starting PC is ignored (to resume from a stop). Returns the address
    /// of the breakpoint hit.
    pub fn run_until_break(
        &mut self,
        max_cycles: u64,
        breakpoints: &std::collections::HashSet<u16>,
        skip_first: bool,
    ) -> Option<u16> {
        self.run_until(max_cycles, skip_first, |c| breakpoints.contains(&c.cpu.pc))
            .then_some(self.cpu.pc)
    }

    /// Executes instructions as long as `stop` (called before each
    /// instruction) returns `false`, for at most `max_cycles` cycles.
    /// Returns `true` if `stop` halted execution. With `skip_first`, the
    /// first instruction runs without calling `stop` (resuming from a
    /// breakpoint).
    pub fn run_until(
        &mut self,
        max_cycles: u64,
        skip_first: bool,
        mut stop: impl FnMut(&C64) -> bool,
    ) -> bool {
        let end = self.cpu.cycles + max_cycles;
        let mut first = skip_first;
        while self.cpu.cycles < end && !self.cpu.jammed {
            if !first && stop(self) {
                return true;
            }
            first = false;
            self.step();
        }
        false
    }

    /// Runs until BASIC waits for a line at the prompt (keyboard buffer
    /// empty). Returns `false` if that did not happen within `max_cycles`.
    pub fn run_until_basic_ready(&mut self, max_cycles: u64) -> bool {
        let end = self.cpu.cycles + max_cycles;
        while self.cpu.cycles < end && !self.cpu.jammed {
            if self.at_basic_prompt() {
                return true;
            }
            self.step();
        }
        false
    }

    /// KERNAL and BASIC figures of the machine.
    pub fn rom(&self) -> &'static crate::machine::Rom {
        self.mem.machine().rom()
    }

    /// Start of BASIC programs on this machine.
    pub fn basic_start(&self) -> u16 {
        self.rom().basic_start
    }

    /// Characters waiting in the KERNAL keyboard buffer (and, on the C128,
    /// function-key text still to be typed).
    pub fn keys_pending(&self) -> usize {
        let rom = self.rom();
        let text = rom
            .key_text_count
            .map_or(0, |at| self.mem.ram[at as usize] as usize);
        self.mem.ram[rom.keyboard_count as usize] as usize + text
    }

    /// BASIC waits for a line at the prompt, nothing left to type.
    pub fn at_basic_prompt(&self) -> bool {
        let (first, last) = self.rom().wait_key;
        (first..=last).contains(&self.cpu.pc) && self.keys_pending() == 0
    }

    /// Types a text of any length, 10 characters at a time, waiting each
    /// time for the KERNAL to empty its buffer. Returns `false` if it did not
    /// within `max_cycles`.
    pub fn type_long_text(&mut self, petscii: &[u8], max_cycles: u64) -> bool {
        let end = self.cpu.cycles + max_cycles;
        for chunk in petscii.chunks(self.rom().keyboard_max) {
            while self.keys_pending() != 0 {
                if self.cpu.cycles >= end || self.cpu.jammed {
                    return false;
                }
                self.step();
            }
            if self.type_text(chunk).is_err() {
                return false;
            }
        }
        true
    }

    /// Puts text into the KERNAL keyboard buffer, as if it were typed
    /// (PETSCII; `\r` for RETURN). At most 10 characters.
    pub fn type_text(&mut self, petscii: &[u8]) -> Result<(), String> {
        let rom = self.rom();
        let count = rom.keyboard_count as usize;
        let pending = self.mem.ram[count] as usize;
        if pending + petscii.len() > rom.keyboard_max {
            return Err(tr!(
                "Keyboard buffer full: {max} characters at most",
                max = rom.keyboard_max
            ));
        }
        let at = rom.keyboard_buffer as usize + pending;
        self.mem.ram[at..at + petscii.len()].copy_from_slice(petscii);
        self.mem.ram[count] = (pending + petscii.len()) as u8;
        Ok(())
    }

    /// Loads a PRG and launches it: `RUN` for a BASIC program, a jump to
    /// the load address otherwise. To be called at the `READY.` prompt
    /// (see [`C64::run_until_basic_ready`]).
    pub fn load_and_launch(&mut self, bytes: &[u8]) -> Result<Launch, String> {
        let (addr, _, _) = self.load_prg(bytes)?;
        if addr == self.basic_start() {
            self.type_text(b"RUN\r")?;
            Ok(Launch::BasicRun)
        } else {
            self.cpu.pc = addr;
            Ok(Launch::Jump(addr))
        }
    }

    /// Copies a PRG directly into RAM (without going through LOAD) and
    /// returns (start address, exclusive end address, suggested entry
    /// point). The entry point is the SYS address of a BASIC stub if there
    /// is one, the load address otherwise.
    pub fn load_prg(&mut self, bytes: &[u8]) -> Result<(u16, u32, u16), String> {
        let (addr, data) = prg::parse(bytes)?;
        let start = addr as usize;
        self.mem.ram[start..start + data.len()].copy_from_slice(data);
        let rom = self.rom();
        if addr == rom.basic_start {
            // Like LOAD: the end of the program becomes the end of the BASIC
            // text (the start of the variables on the C64), so that RUN does
            // not overwrite it.
            let end = ((start + data.len()) as u16).to_le_bytes();
            for &ptr in rom.text_end {
                let ptr = ptr as usize;
                self.mem.ram[ptr..ptr + 2].copy_from_slice(&end);
            }
        }
        let entry = if addr == rom.basic_start {
            prg::find_sys_address(&self.mem.ram[..], rom.basic_start).unwrap_or(addr)
        } else {
            addr
        };
        Ok((addr, (start + data.len()) as u32, entry))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::{BASIC_SIZE, CHARGEN_SIZE, KERNAL_SIZE};

    #[test]
    fn reset_reads_vector_from_kernal() {
        let mut kernal = vec![0xea; KERNAL_SIZE];
        kernal[0x1ffc] = 0xe2;
        kernal[0x1ffd] = 0xfc;
        let mut roms = Roms::default();
        roms.set_kernal(kernal).unwrap();
        roms.set_basic(vec![0; BASIC_SIZE]).unwrap();
        roms.set_chargen(vec![0; CHARGEN_SIZE]).unwrap();
        let mut c64 = C64::new();
        c64.set_roms(roms);
        c64.reset();
        assert_eq!(c64.cpu.pc, 0xfce2);
    }

    /// CIA 1 IRQ arriving on the last cycle of a branch taken without a
    /// page crossing: taken after the next instruction (as in VICE).
    /// Program in RAM (no ROM): timer A (latch `latch`) with IRQ, then a
    /// "BNE *" loop. Returns the pushed return address and the cycles until
    /// the handler.
    fn irq_return_address(latch: u8) -> (u16, u64) {
        interrupt_return_address(latch, false)
    }

    /// Timer A of CIA 1 (IRQ) or CIA 2 (NMI) underflows while the CPU loops
    /// on `BNE *`: return address and cycles until the handler.
    fn interrupt_return_address(latch: u8, nmi: bool) -> (u16, u64) {
        let mut c64 = C64::new();
        let cia = if nmi { 0xdd } else { 0xdc };
        #[rustfmt::skip]
        let prg = [
            0x00, 0xc0,
            0xa9, latch, 0x8d, 0x04, cia,    // LDA #latch ; STA $Dx04
            0xa9, 0x00, 0x8d, 0x05, cia,     // LDA #0 ; STA $Dx05
            0xa9, 0x81, 0x8d, 0x0d, cia,     // LDA #$81 ; STA $Dx0D
            0x58,                            // CLI
            0xa9, 0x01,                      // LDA #1 (Z = 0)
            0x8d, 0x0e, cia,                 // STA $Dx0E: timer A running
            0xd0, 0xfe,                      // BNE *
        ];
        let (_, _, entry) = c64.load_prg(&prg).unwrap();
        let vector = if nmi { 0xfffa } else { 0xfffe };
        c64.mem.ram[vector] = 0x00;
        c64.mem.ram[vector + 1] = 0xc1;
        c64.cpu.pc = entry;
        let start = c64.cpu.cycles;
        while c64.cpu.pc != 0xc100 {
            c64.step();
            assert!(c64.cpu.cycles - start < 1000, "interrupt never taken");
        }
        let sp = c64.cpu.sp as usize;
        let ret = u16::from_le_bytes([c64.mem.ram[0x100 + sp + 2], c64.mem.ram[0x100 + sp + 3]]);
        (ret, c64.cpu.cycles - start)
    }

    /// Freeze button of an Action Replay: NMI, the freezer runs from the
    /// cartridge ROM in Ultimax mode, then releases NMI, switches the
    /// cartridge off and returns to the program.
    #[test]
    fn freeze_runs_the_freezer_and_returns() {
        let mut rom = vec![0xff; crate::cartridge::BANK_SIZE];
        // Freezer at $E100: INC $0401 ; JMP $0340.
        rom[0x100..0x106].copy_from_slice(&[0xee, 0x01, 0x04, 0x4c, 0x40, 0x03]);
        rom[0x1ffa..0x1ffc].copy_from_slice(&[0x00, 0xe1]);
        let chips: Vec<_> = (0..4).map(|b| (b, 0x8000, rom.clone())).collect();
        let crt = crate::cartridge::tests::crt(1, 0, 1, &chips);
        let mut c64 = C64::new();
        c64.mem
            .set_cartridge(Some(crate::Cartridge::from_crt(&crt).unwrap()));
        // Program in the RAM seen in Ultimax mode too: INC $0400 ; JMP $0800.
        c64.mem.ram[0x800..0x806].copy_from_slice(&[0xee, 0x00, 0x04, 0x4c, 0x00, 0x08]);
        // Way back to the program: LDA #$42 (end of freeze, both lines
        // released) ; STA $DE00 ; RTI.
        c64.mem.ram[0x340..0x346].copy_from_slice(&[0xa9, 0x42, 0x8d, 0x00, 0xde, 0x40]);
        c64.cpu.pc = 0x800;
        for _ in 0..100 {
            c64.step();
        }
        assert!(c64.mem.ram[0x400] > 0);
        assert!(c64.mem.freeze_cartridge());
        assert!(c64.mem.nmi());
        for _ in 0..10 {
            c64.step();
        }
        assert_eq!(c64.mem.ram[0x401], 1, "freezer run once");
        assert!(!c64.mem.nmi());
        assert_eq!(c64.mem.cart_lines(), crate::CartLines::NONE);
        let count = c64.mem.ram[0x400];
        for _ in 0..100 {
            c64.step();
        }
        assert!(c64.mem.ram[0x400] != count, "back in the program");
        assert_eq!(c64.mem.ram[0x401], 1);
    }

    #[test]
    fn irq_during_branch_waits_one_more_instruction() {
        for latch in 20..29 {
            assert_eq!(irq_return_address(latch).0, 0xc015, "return to the BNE");
        }
        // Cycles until the handler: the 3-cycle loop groups them by three.
        // Without the early poll, latch 20 would give 57 (IRQ arriving on
        // the last cycle of the BNE, taken immediately).
        let cycles: Vec<_> = (20..29).map(|l| irq_return_address(l).1).collect();
        assert_eq!(cycles, [60, 60, 60, 63, 63, 63, 66, 66, 66]);
    }

    /// Same rule for the NMI (measured in VICE: `cia/cia_nmi_branch.asm`).
    #[test]
    fn nmi_during_branch_waits_one_more_instruction() {
        let cycles: Vec<_> = (20..29)
            .map(|l| interrupt_return_address(l, true).1)
            .collect();
        assert_eq!(cycles, [60, 60, 60, 63, 63, 63, 66, 66, 66]);
    }

    #[test]
    fn run_program_from_prg() {
        // * = $C000: LDA #$05 ; STA $D020 ; INC $0400 ; JAM
        let prg = [
            0x00, 0xc0, 0xa9, 0x05, 0x8d, 0x20, 0xd0, 0xee, 0x00, 0x04, 0x02,
        ];
        let mut c64 = C64::new();
        let (start, end, entry) = c64.load_prg(&prg).unwrap();
        assert_eq!((start, end, entry), (0xc000, 0xc009, 0xc000));
        c64.cpu.pc = entry;
        c64.run_for(1000);
        assert!(c64.cpu.jammed);
        assert_eq!(c64.peek(0xd020) & 0x0f, 0x05);
        assert_eq!(c64.mem.ram[0x0400], 0x01);
    }

    #[test]
    fn type_text_fills_keyboard_buffer() {
        let mut c64 = C64::new();
        c64.mem.ram[0xc6] = 0;
        c64.type_text(b"RUN\r").unwrap();
        assert_eq!(&c64.mem.ram[0x0277..0x027b], b"RUN\r");
        assert_eq!(c64.mem.ram[0xc6], 4);
        c64.type_text(b"AB").unwrap();
        assert_eq!(&c64.mem.ram[0x027b..0x027d], b"AB");
        assert!(c64.type_text(b"12345").is_err());
    }

    #[test]
    fn launch_machine_code_jumps_to_load_address() {
        let mut c64 = C64::new();
        let launch = c64.load_and_launch(&[0x00, 0xc0, 0xea, 0x60]).unwrap();
        assert_eq!(launch, Launch::Jump(0xc000));
        assert_eq!(c64.cpu.pc, 0xc000);
        assert_eq!(c64.mem.ram[0xc000], 0xea);
    }

    #[test]
    fn launch_basic_types_run_and_sets_pointers() {
        let mut c64 = C64::new();
        c64.mem.ram[0xc6] = 0;
        let prg = [
            0x01, 0x08, 0x0b, 0x08, 0x0a, 0x00, 0x9e, 0x32, 0x30, 0x36, 0x31, 0, 0, 0,
        ];
        assert_eq!(c64.load_and_launch(&prg).unwrap(), Launch::BasicRun);
        assert_eq!(&c64.mem.ram[0x0277..0x027b], b"RUN\r");
        assert_eq!(
            u16::from_le_bytes([c64.mem.ram[0x2d], c64.mem.ram[0x2e]]),
            0x0801 + 12
        );
    }

    #[test]
    fn breakpoints_stop_before_instruction() {
        let mut c64 = C64::new();
        // $C000: INX ; INX ; JMP $C000
        c64.mem.ram[0xc000..0xc005].copy_from_slice(&[0xe8, 0xe8, 0x4c, 0x00, 0xc0]);
        c64.cpu.pc = 0xc000;
        c64.cpu.x = 0;
        let bps = std::collections::HashSet::from([0xc001]);
        assert_eq!(c64.run_until_break(1000, &bps, false), Some(0xc001));
        assert_eq!(c64.cpu.x, 1);
        // Without skip_first we stay put; with it, we go around once more.
        assert_eq!(c64.run_until_break(1000, &bps, false), Some(0xc001));
        assert_eq!(c64.cpu.x, 1);
        assert_eq!(c64.run_until_break(1000, &bps, true), Some(0xc001));
        assert_eq!(c64.cpu.x, 3);
        // No breakpoint: the budget runs out.
        assert_eq!(c64.run_until_break(100, &Default::default(), false), None);
    }
}
