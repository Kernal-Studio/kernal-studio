//! Compares a cartridge with VICE: a small program reads and writes the
//! expansion port as a script says, on both sides, and logs every byte read.
//! What the bytes say about the board (mode, bank, RAM) is not interpreted:
//! the two logs must be the same.

use std::path::Path;

use c64_core::Cartridge;

use crate::trace::{Session, beam, our_regs};

/// Where the program expects the script, and puts its log.
const SCRIPT: u16 = 0x0400;
const LOG: u16 = 0x0c00;
/// Most steps of a script.
pub const MAX_STEPS: usize = 0x1ff;

/// The one of [`Session::start_cartridge`].
const FREEZE_CHECKPOINT: u32 = 1;

/// NMI handler and reset address, in the vectors of the ROMs.
const NMI: u16 = 0x0f00;
const RESET: u16 = 0x0f10;

/// A step of a script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Reads this address, and logs the byte.
    Read(u16),
    Write(u16, u8),
    /// Presses the freeze button.
    Freeze,
    /// Logs the number of NMIs taken since the start.
    Nmis,
}

/// A bank of 8K that says where each of its bytes comes from, with NMI and
/// reset vectors that lead back to the program (for the Ultimax mode).
pub fn bank(number: u8) -> Vec<u8> {
    let mut data: Vec<u8> = (0..0x2000u32)
        .map(|at| {
            let x = (at + 0x2000 * u32::from(number)).wrapping_mul(0x9e37_79b1);
            (x >> 24) as u8
        })
        .collect();
    for (at, vector) in [(0x1ffa, NMI), (0x1ffc, RESET), (0x1ffe, RESET)] {
        data[at..at + 2].copy_from_slice(&vector.to_le_bytes());
    }
    data
}

/// A step where both sides read another byte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    /// Number of the step in the script.
    pub step: usize,
    pub vice: u8,
    pub ours: u8,
}

/// VICE and our emulator with the same cartridge, and the program in both.
pub struct Probe {
    session: Session,
    start: u16,
    freeze: u16,
    done: u16,
    prg: Vec<u8>,
}

impl Probe {
    /// Starts VICE with this cartridge.
    pub fn start(vice: &Path, crt: &[u8]) -> Result<Self, String> {
        let source = crate::workspace_root().join("tests/fixtures/asm/cartridge/probe.asm");
        let text = std::fs::read_to_string(&source).map_err(|e| e.to_string())?;
        let (prg, symbols) = c64_toolchain::builtin::assemble_text("probe.asm", &text)?;
        let address = |name: &str| {
            symbols
                .iter()
                .find(|s| s.name == name)
                .map(|s| s.value as u16)
                .ok_or_else(|| format!("probe.asm has no label {name}"))
        };
        let freeze = address("freeze")?;
        Ok(Self {
            session: Session::start_cartridge(vice, crt, freeze)?,
            start: address("start")?,
            freeze,
            done: address("done")?,
            prg,
        })
    }

    pub fn cartridge(&self) -> &Cartridge {
        self.session.c64.mem.cartridge().expect("plugged in")
    }

    /// Resets both machines, runs the script on them, and returns the steps
    /// that read another byte.
    pub fn run(&mut self, steps: &[Step]) -> Result<Vec<Difference>, String> {
        assert!(steps.len() <= MAX_STEPS);
        let script: Vec<u8> = steps
            .iter()
            .flat_map(|step| {
                let (action, addr, value) = match *step {
                    Step::Read(addr) => (1, addr, 0),
                    Step::Write(addr, value) => (2, addr, value),
                    Step::Freeze => (3, 0, 0),
                    Step::Nmis => (4, 0, 0),
                };
                let [low, high] = addr.to_le_bytes();
                [action, low, high, value]
            })
            .chain([0; 4])
            .collect();
        let (vice, c64) = (&mut self.session.vice, &mut self.session.c64);
        // VICE must not be where the reset will lead.
        let load = u16::from_le_bytes([self.prg[0], self.prg[1]]);
        vice.set_ram(load, &self.prg[2..])?;
        vice.set_pc(self.done)?;
        // The reset button: the RAMs keep their content on both sides.
        c64.reset();
        vice.break_at(c64.cpu.pc, true)?;
        vice.reset(false)?;
        let pc = vice.wait_stop()?;
        if pc != c64.cpu.pc {
            return Err(format!("VICE at ${pc:04X}, not ${:04X}", c64.cpu.pc));
        }
        // Enabled during a reset, it would hide the breakpoint above.
        vice.toggle_checkpoint(FREEZE_CHECKPOINT, true)?;
        vice.set_ram(load, &self.prg[2..])?;
        vice.set_ram(SCRIPT, &script)?;
        vice.set_pc(self.start)?;
        c64.cpu.pc = self.start;
        let ram = vice.ram(0, 0xffff)?;
        c64.mem.ram.copy_from_slice(&ram);
        // The same place on the screen: the open bus shows what the VIC reads.
        let theirs = vice.registers()?;
        if theirs.pc != self.start {
            return Err(format!("VICE went on to ${:04X}", theirs.pc));
        }
        let t = c64.timing();
        // VICE numbers the cycles from 1.
        let behind = beam(&theirs, t) - 1 - beam(&our_regs(c64), t);
        c64.mem
            .idle_cycles(behind.rem_euclid(t.cycles_per_frame() as i64) as u64);
        vice.run_to_loop(self.done)?;
        vice.toggle_checkpoint(FREEZE_CHECKPOINT, false)?;
        let end = c64.cpu.cycles + 2_000_000;
        while c64.cpu.pc != self.done {
            if c64.cpu.pc == self.freeze {
                c64.mem.freeze_cartridge();
            }
            c64.step();
            if c64.cpu.cycles > end {
                return Err(format!("our side is lost at ${:04X}", c64.cpu.pc));
            }
        }
        let logged: Vec<usize> = (0..steps.len())
            .filter(|&i| matches!(steps[i], Step::Read(_) | Step::Nmis))
            .collect();
        if logged.is_empty() {
            return Ok(Vec::new());
        }
        let theirs = vice.ram(LOG, LOG + logged.len() as u16 - 1)?;
        let ours = &c64.mem.ram[LOG as usize..];
        Ok(logged
            .into_iter()
            .zip(theirs.into_iter().zip(ours))
            .filter(|(_, (v, o))| v != *o)
            .map(|(step, (vice, &ours))| Difference { step, vice, ours })
            .collect())
    }
}
