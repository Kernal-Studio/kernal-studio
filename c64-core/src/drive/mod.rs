//! 1541 disk drive: its own 6502, 2 KB of RAM, the DOS ROM, two VIA 6522
//! (serial bus, mechanics) and a disk whose bytes pass under the head.
//!
//! The drive catches up with the C64 each time the C64 touches the serial
//! bus, and after each C64 instruction (decision 0018). It runs whole
//! instructions, so it may end up to one instruction ahead; two rules keep
//! the bus exact to the cycle anyway:
//! - the C64 reads the lines as the drive drove them at its own cycle (the
//!   writes of the last instruction are dated);
//! - when the C64 changes a line at a cycle the drive has already passed,
//!   the drive undoes its last instruction and runs it again, seeing the
//!   change at the right cycle.
//!
//! Memory map: RAM $0000-$07FF (repeated up to $17FF), VIA 1 $1800 (serial
//! bus), VIA 2 $1C00 (mechanics), ROM $C000-$FFFF (repeated at $8000).
//!
//! Debugging (decision 0033): a watch tested before each instruction makes
//! the drive copy itself there ([`DriveCapture`]) and go on running, so a
//! stop on the drive never changes what the C64 sees.

pub mod d1551;
pub mod disk;
mod head;
pub mod tpi;
pub mod via;

use crate::bus::Bus;
use crate::cpu::{Cpu, flags};
pub use disk::Disk;
use head::Head;
pub use via::Via;

pub const DRIVE_ROM_SIZE: usize = 0x4000;
/// Drive clock: 1 MHz, whatever the C64's clock (985,248 Hz on PAL).
pub const DRIVE_CLOCK_HZ: u64 = 1_000_000;

/// The write protect sensor is covered for this long while a disk goes in
/// or out: that is how the DOS notices a disk change.
const SWAP_CYCLES: u64 = 500_000;

/// Serial bus lines held low by the C64 (through its 7406 inverters).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct C64Lines {
    pub atn: bool,
    pub clk: bool,
    pub data: bool,
}

/// What the interface shows of the drive.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DriveView {
    pub motor: bool,
    pub led: bool,
    /// Track under the head (x.5 between two tracks).
    pub track: f32,
    pub has_disk: bool,
    pub modified: bool,
}

/// State of the drive besides its memory and its disk, copied to undo an
/// instruction.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct State {
    via1: Via,
    via2: Via,
    c64: C64Lines,
    /// Change of the C64 lines to apply at this drive cycle.
    pending: Option<(u64, C64Lines)>,
    /// Write protect sensor covered until this cycle (disk change).
    swap_until: u64,
    /// Stepper (VIA 2 PB0-1), head and bits under it; the bytes reach VIA 2
    /// port A. Same serialized layout as the fields it replaced.
    head: Head,
    /// Byte ready asserted the SO pin: the CPU sets V after this instruction.
    overflow: bool,
    cycles: u64,
}

/// Memory changed by the instruction being recorded: (where, old value).
/// For a track: half-track, index of the byte of bits, its old value.
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(crate) enum Change {
    Ram(u16, u8),
    Track(u8, usize, u8),
}

/// What it takes to undo the last instruction. In snapshots: a machine
/// restored must be able to go back like the original.
#[derive(serde::Serialize, serde::Deserialize)]
struct Undo {
    cpu: Cpu,
    state: State,
    modified: bool,
    changes: Vec<Change>,
    /// VIA 1 port B before the instruction, then after each of its writes
    /// (with the cycle).
    port_b_before: u8,
    port_b_writes: Vec<(u64, u8)>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct DriveBus {
    #[serde(with = "crate::snapshot::boxed_bytes")]
    ram: Box<[u8; 0x800]>,
    #[serde(skip)]
    rom: Option<Box<[u8]>>,
    disk: Option<Disk>,
    st: State,
    /// Recording the changes of the current instruction.
    #[serde(skip)]
    recording: bool,
    #[serde(skip)]
    changes: Vec<Change>,
    #[serde(skip)]
    port_b_writes: Vec<(u64, u8)>,
}

impl DriveBus {
    /// One drive clock cycle.
    fn tick(&mut self) {
        self.st.cycles += 1;
        if let Some((at, lines)) = self.st.pending
            && self.st.cycles >= at
        {
            self.st.pending = None;
            self.st.c64 = lines;
            self.update_bus_inputs();
        }
        self.st.via1.tick();
        self.st.via2.tick();
        self.rotate();
    }

    fn motor_on(&self) -> bool {
        self.st.via2.port_b() & 0x04 != 0
    }

    /// One bit passes under the head every (16 - zone) / 4 cycles, the
    /// speed zone being chosen by the DOS (VIA 2 PB5-6): eight bits take 26
    /// to 32 cycles (decision 0018).
    fn rotate(&mut self) {
        if !self.motor_on() {
            return;
        }
        let Some(disk) = &mut self.disk else {
            return;
        };
        let st = &mut self.st;
        let zone = (st.via2.port_b() >> 5) & 0x03;
        let writing = !st.via2.cb2_high();
        let record = self.recording.then_some(&mut self.changes);
        let Some(byte) = st
            .head
            .turn(disk, 4, zone, writing, st.via2.port_a(), record)
        else {
            return;
        };
        st.via2.pa_input = byte;
        st.via2.ca1_edge();
        // SOE (CA2): byte ready also goes to the SO pin of the 6502.
        if st.via2.ca2_high() {
            st.overflow = true;
        }
    }

    /// Inputs of VIA 2 port B: write protect (PB4, 0 = protected) and SYNC
    /// (PB7, 0 = sync).
    fn update_mechanics_inputs(&mut self) {
        let protected = self.st.cycles < self.st.swap_until
            || self.disk.as_ref().is_some_and(|d| d.write_protected);
        let mut pins = 0xff;
        if protected {
            pins &= !0x10;
        }
        if self.st.head.sync && self.motor_on() {
            pins &= !0x80;
        }
        self.st.via2.pb_input = pins;
    }

    /// The stepper motor moves the head by half a track when its phase
    /// goes to the next or the previous one.
    fn update_stepper(&mut self) {
        let phase = self.st.via2.port_b();
        self.st.head.step_to(phase, self.disk.as_ref());
    }

    /// Serial bus levels (true = low) with VIA 1 port B at `pb`.
    fn lines_with(&self, pb: u8) -> (bool, bool, bool) {
        let atn = self.st.c64.atn;
        // PB4 (ATNA) and ATN go through an XOR: as long as they differ, DATA
        // is held low, which acknowledges ATN without the CPU.
        let atn_ack = atn != (pb & 0x10 != 0);
        let data = self.st.c64.data || pb & 0x02 != 0 || atn_ack;
        let clk = self.st.c64.clk || pb & 0x08 != 0;
        (atn, clk, data)
    }

    /// Inputs of VIA 1: PB0 DATA, PB2 CLK, PB7 ATN (1 = line low, through
    /// inverters), PB5-6 device number jumpers (0 0 = device 8); CA1 = ATN.
    fn update_bus_inputs(&mut self) {
        let (atn, clk, data) = self.lines_with(self.st.via1.port_b());
        // PB1, PB3 and PB4 are outputs; the jumpers ground PB5 and PB6.
        let mut pins = 0x1a;
        if data {
            pins |= 0x01;
        }
        if clk {
            pins |= 0x04;
        }
        if atn {
            pins |= 0x80;
        }
        self.st.via1.pb_input = pins;
        self.st.via1.set_ca1(atn);
    }
}

impl Bus for DriveBus {
    fn read(&mut self, addr: u16) -> u8 {
        self.tick();
        match addr {
            0x1800..=0x1bff => {
                self.update_bus_inputs();
                self.st.via1.read(addr)
            }
            0x1c00..=0x1fff => {
                self.update_mechanics_inputs();
                self.st.via2.read(addr)
            }
            _ => self.peek(addr),
        }
    }

    fn write(&mut self, addr: u16, value: u8) {
        self.tick();
        match addr {
            0x0000..=0x17ff => {
                let at = usize::from(addr & 0x7ff);
                if self.recording {
                    self.changes.push(Change::Ram(addr & 0x7ff, self.ram[at]));
                }
                self.ram[at] = value;
            }
            0x1800..=0x1bff => {
                self.st.via1.write(addr, value);
                if self.recording {
                    self.port_b_writes
                        .push((self.st.cycles, self.st.via1.port_b()));
                }
                self.update_bus_inputs();
            }
            0x1c00..=0x1fff => {
                self.st.via2.write(addr, value);
                self.update_stepper();
            }
            _ => {}
        }
    }

    fn peek(&self, addr: u16) -> u8 {
        map_peek(
            &self.ram,
            &self.st.via1,
            &self.st.via2,
            self.rom.as_deref(),
            addr,
        )
    }
}

/// Byte at `addr` for the drive's processor, without side effects.
fn map_peek(ram: &[u8; 0x800], via1: &Via, via2: &Via, rom: Option<&[u8]>, addr: u16) -> u8 {
    match addr {
        0x0000..=0x17ff => ram[usize::from(addr & 0x7ff)],
        0x1800..=0x1bff => via1.peek(addr),
        0x1c00..=0x1fff => via2.peek(addr),
        0x8000..=0xffff => rom.map_or(0, |r| r[usize::from(addr & 0x3fff)]),
        // Nothing there: the high byte of the address stays on the bus.
        _ => (addr >> 8) as u8,
    }
}

/// Test called before each drive instruction with its processor and a
/// reader of its memory: `true` copies the drive there (decision 0033).
pub type DriveWatch = Box<dyn FnMut(&Cpu, &dyn Fn(u16) -> u8) -> bool + Send>;

/// The drive as it was before one of its instructions (decision 0033).
#[derive(Clone)]
pub struct DriveCapture {
    pub cpu: Cpu,
    pub ram: Box<[u8; 0x800]>,
    pub via1: Via,
    pub via2: Via,
    /// Drive cycle of the copy.
    pub cycles: u64,
    pub view: DriveView,
}

/// Copies kept after the first one: the instructions the drive ran until
/// the C64 stopped.
const MAX_TRAIL: usize = 64;

/// The drive, device 8.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Drive {
    cpu: Cpu,
    bus: DriveBus,
    /// The last instruction, if it went beyond the cycle asked for.
    undo: Option<Box<Undo>>,
    /// Record no longer needed, to be filled again instead of allocating one
    /// (what it holds means nothing).
    #[serde(skip)]
    spare: Option<Box<Undo>>,
    /// Debugger's test before each instruction (host state).
    #[serde(skip)]
    watch: Option<DriveWatch>,
    /// Copies taken since the watch first said yes: the stop, then the
    /// instructions run after it.
    #[serde(skip)]
    captures: Vec<DriveCapture>,
}

impl Drive {
    pub fn new(rom: Box<[u8]>) -> Self {
        let mut drive = Self {
            cpu: Cpu::new(),
            bus: DriveBus {
                ram: Box::new([0; 0x800]),
                rom: Some(rom),
                disk: None,
                st: State {
                    via1: Via::new(),
                    via2: Via::new(),
                    c64: C64Lines::default(),
                    pending: None,
                    swap_until: 0,
                    head: Head::new(0x1541_1541),
                    overflow: false,
                    cycles: 0,
                },
                recording: false,
                changes: Vec::new(),
                port_b_writes: Vec::new(),
            },
            undo: None,
            spare: None,
            watch: None,
            captures: Vec::new(),
        };
        drive.reset();
        drive
    }

    /// Takes the ROM of a running drive (snapshot restore).
    pub(crate) fn set_rom(&mut self, rom: Box<[u8]>) {
        self.bus.rom = Some(rom);
    }

    /// Reset line of the serial bus (the C64 reset reaches the drive). The
    /// disk stays in.
    pub fn reset(&mut self) {
        self.undo = None;
        self.captures.clear();
        self.bus.st.via1.reset();
        self.bus.st.via2.reset();
        self.bus.st.overflow = false;
        self.bus.update_bus_inputs();
        self.bus.update_mechanics_inputs();
        self.cpu.reset(&mut self.bus);
    }

    pub fn cycles(&self) -> u64 {
        self.bus.st.cycles
    }

    fn step(&mut self) {
        if self.watch.is_some() {
            self.watch_before_step();
        }
        self.cpu.step(&mut self.bus);
        if std::mem::take(&mut self.bus.st.overflow) {
            self.cpu.p |= flags::V;
        }
        self.cpu
            .set_irq(self.bus.st.via1.irq() || self.bus.st.via2.irq());
    }

    /// Asks the watch about the instruction at PC, and copies the drive if
    /// it says yes, or if a copy was taken already (the trail).
    fn watch_before_step(&mut self) {
        if self.captures.len() > MAX_TRAIL
            || self
                .captures
                .last()
                .is_some_and(|c| c.cycles == self.bus.st.cycles)
        {
            return;
        }
        let take = !self.captures.is_empty() || {
            let mut watch = self.watch.take();
            let bus = &self.bus;
            let hit = watch
                .as_mut()
                .is_some_and(|w| w(&self.cpu, &|addr| bus.peek(addr)));
            self.watch = watch;
            hit
        };
        if take {
            let capture = self.capture();
            self.captures.push(capture);
        }
    }

    fn capture(&self) -> DriveCapture {
        DriveCapture {
            cpu: self.cpu.clone(),
            ram: self.bus.ram.clone(),
            via1: self.bus.st.via1.clone(),
            via2: self.bus.st.via2.clone(),
            cycles: self.bus.st.cycles,
            view: self.view(),
        }
    }

    /// Sets (or removes) the debugger's test before each instruction.
    pub fn set_watch(&mut self, watch: Option<DriveWatch>) {
        self.watch = watch;
    }

    pub fn has_watch(&self) -> bool {
        self.watch.is_some()
    }

    /// The copy of the stop and the trail after it, oldest first.
    pub fn captures(&self) -> &[DriveCapture] {
        &self.captures
    }

    /// Drops the copies (the machine runs again).
    pub fn clear_captures(&mut self) {
        self.captures.clear();
    }

    /// Moves the stop one instruction along the trail; false when the trail
    /// is used up.
    pub fn advance_capture(&mut self) -> bool {
        if self.captures.len() > 1 {
            self.captures.remove(0);
            true
        } else {
            false
        }
    }

    /// The live drive as a copy (what the panels show without a stop).
    pub fn snapshot(&self) -> DriveCapture {
        self.capture()
    }

    /// Byte of a copy at `addr`, the ROM being the drive's.
    pub fn peek_capture(&self, capture: &DriveCapture, addr: u16) -> u8 {
        map_peek(
            &capture.ram,
            &capture.via1,
            &capture.via2,
            self.bus.rom.as_deref(),
            addr,
        )
    }

    /// Writes the drive's RAM (the debugger's memory editing), and the copy
    /// of the stop if any. Other addresses are not RAM: false.
    pub fn poke_ram(&mut self, addr: u16, value: u8) -> bool {
        if addr >= 0x1800 {
            return false;
        }
        let at = usize::from(addr & 0x7ff);
        self.undo = None;
        self.bus.ram[at] = value;
        if let Some(c) = self.captures.first_mut() {
            c.ram[at] = value;
        }
        true
    }

    /// Runs until the drive clock reaches `cycle`. The last instruction may
    /// go beyond it: it is recorded to be undone if needed.
    pub fn run_until(&mut self, cycle: u64) {
        while self.bus.st.cycles < cycle {
            // An instruction takes at most 8 cycles (with an interrupt).
            let last = cycle - self.bus.st.cycles <= 8;
            if last {
                self.record_undo();
                self.bus.recording = true;
            } else {
                self.drop_undo();
            }
            self.step();
            if last {
                self.bus.recording = false;
                if self.bus.st.cycles > cycle {
                    if let Some(u) = &mut self.undo {
                        std::mem::swap(&mut u.changes, &mut self.bus.changes);
                        std::mem::swap(&mut u.port_b_writes, &mut self.bus.port_b_writes);
                    }
                } else {
                    self.drop_undo();
                }
                self.bus.changes.clear();
                self.bus.port_b_writes.clear();
            }
        }
    }

    /// Copies the drive before an instruction, without its changes.
    fn record_undo(&mut self) {
        self.drop_undo();
        let modified = self.bus.disk.as_ref().is_some_and(|d| d.modified);
        let port_b_before = self.bus.st.via1.port_b();
        self.undo = Some(match self.spare.take() {
            Some(mut u) => {
                u.cpu.clone_from(&self.cpu);
                u.state.clone_from(&self.bus.st);
                u.modified = modified;
                u.changes.clear();
                u.port_b_before = port_b_before;
                u.port_b_writes.clear();
                u
            }
            None => Box::new(Undo {
                cpu: self.cpu.clone(),
                state: self.bus.st.clone(),
                modified,
                changes: Vec::new(),
                port_b_before,
                port_b_writes: Vec::new(),
            }),
        });
    }

    /// The last instruction can no longer be undone.
    fn drop_undo(&mut self) {
        if let Some(u) = self.undo.take() {
            self.spare = Some(u);
        }
    }

    /// Puts the drive back before its last instruction, if that one went
    /// beyond `cycle`.
    fn rewind_to(&mut self, cycle: u64) {
        if self.bus.st.cycles <= cycle {
            return;
        }
        let Some(mut u) = self.undo.take() else {
            return;
        };
        for change in u.changes.iter().rev() {
            match *change {
                Change::Ram(at, old) => self.bus.ram[usize::from(at)] = old,
                Change::Track(halftrack, pos, old) => {
                    if let Some(t) = self.bus.disk.as_mut().and_then(|d| d.track_mut(halftrack)) {
                        t.data[pos] = old;
                    }
                }
            }
        }
        if let Some(d) = &mut self.bus.disk {
            d.modified = u.modified;
        }
        std::mem::swap(&mut self.cpu, &mut u.cpu);
        std::mem::swap(&mut self.bus.st, &mut u.state);
        self.spare = Some(u);
        // Copies of the undone instruction's aftermath are no longer true; the
        // copy before it stays (it is taken again with the same content).
        let back = self.bus.st.cycles;
        self.captures.retain(|c| c.cycles <= back);
    }

    /// The C64 sets its lines at drive cycle `cycle`.
    pub fn set_c64_lines(&mut self, lines: C64Lines, cycle: u64) {
        let current = self.bus.st.pending.map_or(self.bus.st.c64, |p| p.1);
        if lines == current {
            return;
        }
        self.run_until(cycle);
        self.rewind_to(cycle);
        if self.bus.st.cycles >= cycle {
            self.bus.st.c64 = lines;
            self.bus.update_bus_inputs();
        } else {
            self.bus.st.pending = Some((cycle, lines));
            self.run_until(cycle);
        }
    }

    /// Levels of CLK and DATA on the bus (true = low) at drive cycle
    /// `cycle`, which the drive has reached.
    pub fn bus_lines_at(&self, cycle: u64) -> (bool, bool) {
        let mut pb = self.bus.st.via1.port_b();
        if self.bus.st.cycles > cycle
            && let Some(u) = &self.undo
        {
            pb = u.port_b_before;
            for &(at, value) in &u.port_b_writes {
                if at <= cycle {
                    pb = value;
                }
            }
        }
        let (_, clk, data) = self.bus.lines_with(pb);
        (clk, data)
    }

    /// Puts a disk in (or takes it out with `None`); returns the one that
    /// was there.
    pub fn insert(&mut self, disk: Option<Disk>) -> Option<Disk> {
        self.undo = None;
        self.bus.st.swap_until = self.bus.st.cycles + SWAP_CYCLES;
        self.bus.st.head.sync = false;
        std::mem::replace(&mut self.bus.disk, disk)
    }

    pub fn disk(&self) -> Option<&Disk> {
        self.bus.disk.as_ref()
    }

    pub fn disk_mut(&mut self) -> Option<&mut Disk> {
        self.undo = None;
        self.bus.disk.as_mut()
    }

    pub fn view(&self) -> DriveView {
        let pb = self.bus.st.via2.port_b();
        DriveView {
            motor: pb & 0x04 != 0,
            led: pb & 0x08 != 0,
            track: f32::from(self.bus.st.head.halftrack) / 2.0,
            has_disk: self.bus.disk.is_some(),
            modified: self.bus.disk.as_ref().is_some_and(|d| d.modified),
        }
    }

    pub fn cpu(&self) -> &Cpu {
        &self.cpu
    }

    pub fn peek(&self, addr: u16) -> u8 {
        self.bus.peek(addr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drive whose ROM runs `LDX #0 / loop: INX / STX $0300 / JMP loop`
    /// from $C000.
    fn drive() -> Drive {
        let mut rom = vec![0xea; DRIVE_ROM_SIZE];
        let code = [0xa2, 0x00, 0xe8, 0x8e, 0x00, 0x03, 0x4c, 0x02, 0xc0];
        rom[..code.len()].copy_from_slice(&code);
        rom[0x3ffc] = 0x00;
        rom[0x3ffd] = 0xc0;
        Drive::new(rom.into_boxed_slice())
    }

    #[test]
    fn a_watch_copies_the_drive_without_changing_its_run() {
        let mut plain = drive();
        plain.run_until(200);
        let mut watched = drive();
        // Stop on the 5th STX.
        let mut seen = 0;
        watched.set_watch(Some(Box::new(move |cpu, _| {
            seen += usize::from(cpu.pc == 0xc003);
            seen == 5
        })));
        watched.run_until(200);
        assert_eq!(watched.cpu().pc, plain.cpu().pc);
        assert_eq!(watched.cycles(), plain.cycles());
        assert_eq!(watched.peek(0x0300), plain.peek(0x0300));
        let stop = &watched.captures()[0];
        assert_eq!((stop.cpu.pc, stop.cpu.x), (0xc003, 5));
        // Before the STX: $0300 still holds 4.
        assert_eq!(watched.peek_capture(stop, 0x0300), 4);
        assert!(watched.captures().len() > 1);
        assert_eq!(watched.captures()[1].cpu.pc, 0xc006);
        assert!(watched.advance_capture());
        assert_eq!(watched.captures()[0].cpu.pc, 0xc006);
        watched.clear_captures();
        assert!(watched.captures().is_empty());
    }

    #[test]
    fn the_debugger_writes_the_ram_only() {
        let mut d = drive();
        assert!(d.poke_ram(0x0812, 0x42));
        assert_eq!(d.peek(0x0012), 0x42);
        assert!(!d.poke_ram(0x1800, 0));
        assert!(!d.poke_ram(0xc000, 0));
    }
}
