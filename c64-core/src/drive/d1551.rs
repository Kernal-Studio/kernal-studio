//! 1551 disk drive of the C16 and Plus/4 (decision 0023): a 6510T at 2 MHz,
//! 2 KB of RAM, the DOS ROM, a 6525 TPI, the same head and disks as the
//! 1541, and a parallel cable to a 6523 TPI in its interface cartridge.
//!
//! Drive memory map: processor port $00/$01, RAM $0000-$07FF (repeated up to
//! $3FFF), TPI $4000-$4007 (repeated up to $7FFF), ROM $C000-$FFFF (repeated
//! at $8000). Port $01: PB0-1 stepper phases, 2 motor, 3 LED (0 = lit), 4
//! write protect (input, 0 = protected), 5-6 speed zone, 7 byte ready
//! (input, 1 = ready). TPI port A: the cable's data lines; port B: the byte
//! under the head (or the one to write); port C: 0-1 status to the
//! computer, 3 handshake to the computer, 4 read mode (0 = write), 5 device
//! jumper (input, 0 = device 8), 6 SYNC (input, 0 = sync), 7 handshake from
//! the computer. Any access to the TPI clears byte ready. The drive's IRQ
//! comes every 20,000 cycles (10 ms, measured in VICE) and is held until the
//! processor fetches its vector.
//!
//! Computer side (the interface cartridge, device 8 at $FEF0-$FEF7): port A
//! the data lines, PB0-1 the drive's status (PC0-1), PC6 the handshake to
//! the drive (its PC7), PC7 the drive's handshake (its PC3). Lines driven by
//! both sides read as the AND of both (pulled up).
//!
//! The drive catches up with the computer when the computer touches the
//! interface and after each of its instructions; it runs whole
//! instructions, without the undo of the 1541: the transfers are fully
//! handshaken.

use super::head::Head;
use super::tpi::Tpi;
use super::{Disk, DriveView, SWAP_CYCLES};
use crate::bus::Bus;
use crate::cpu::Cpu;

/// Drive clock (the idle loop of the DOS runs as fast as in VICE).
pub const CLOCK_HZ: u64 = 2_000_000;
/// Cycles between two interrupts of the drive (10 ms).
const IRQ_PERIOD: u64 = 20_000;
/// Base of the interface for device 8 in the computer's I/O.
pub const INTERFACE: u16 = 0xfef0;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Bus1551 {
    #[serde(with = "crate::snapshot::boxed_bytes")]
    ram: Box<[u8; 0x800]>,
    #[serde(skip)]
    rom: Option<Box<[u8]>>,
    disk: Option<Disk>,
    port_ddr: u8,
    port_data: u8,
    /// TPI of the drive.
    tpi: Tpi,
    /// TPI of the interface cartridge, on the computer's side.
    host: Tpi,
    head: Head,
    /// Byte read from the head, on the TPI's port B pins.
    head_byte: u8,
    byte_ready: bool,
    /// Write protect sensor covered until this cycle (disk change).
    swap_until: u64,
    /// IRQ line held, until the vector is fetched.
    irq: bool,
    cycles: u64,
}

impl Bus1551 {
    fn tick(&mut self) {
        self.cycles += 1;
        if self.cycles.is_multiple_of(IRQ_PERIOD) {
            self.irq = true;
        }
        self.rotate();
    }

    fn port(&self) -> u8 {
        self.port_data | !self.port_ddr
    }

    fn motor_on(&self) -> bool {
        self.port() & 0x04 != 0
    }

    fn rotate(&mut self) {
        if !self.motor_on() {
            return;
        }
        let zone = (self.port() >> 5) & 3;
        let writing = self.tpi.drive(2) & 0x10 == 0;
        let next = self.tpi.drive(1);
        let Some(disk) = &mut self.disk else {
            return;
        };
        // 2 MHz: half a microsecond, two quarters, per cycle.
        if let Some(byte) = self.head.turn(disk, 2, zone, writing, next, None) {
            self.head_byte = byte;
            self.byte_ready = true;
        }
    }

    /// Port $01 as read: outputs, then write protect and byte ready.
    fn port_read(&self) -> u8 {
        let protected =
            self.cycles < self.swap_until || self.disk.as_ref().is_some_and(|d| d.write_protected);
        let mut pins = 0x6f;
        if !protected {
            pins |= 0x10;
        }
        if self.byte_ready {
            pins |= 0x80;
        }
        (self.port_data & self.port_ddr) | (pins & !self.port_ddr)
    }

    /// Levels on the cable's data lines.
    fn data_lines(&self) -> u8 {
        self.tpi.drive(0) & self.host.drive(0)
    }

    /// Pins of the drive's TPI.
    fn tpi_pins(&self) -> [u8; 3] {
        // PC5 low: the jumper of device 8.
        let mut c: u8 = !0x20;
        if self.head.sync && self.motor_on() {
            c &= !0x40;
        }
        if self.host.drive(2) & 0x40 == 0 {
            c &= !0x80;
        }
        [self.data_lines(), self.head_byte, c]
    }

    /// Pins of the interface's TPI.
    fn host_pins(&self) -> [u8; 3] {
        let status = self.tpi.drive(2);
        let b = 0xfc | (status & 0x03);
        let c = if status & 0x08 != 0 { 0xff } else { 0x7f };
        [self.data_lines(), b, c]
    }

    fn peek_at(&self, addr: u16) -> u8 {
        match addr {
            0x0000 => self.port_ddr,
            0x0001 => self.port_read(),
            0x0002..=0x3fff => self.ram[usize::from(addr & 0x7ff)],
            0x4000..=0x7fff => self.tpi.read(addr as u8, self.tpi_pins()),
            _ => self
                .rom
                .as_deref()
                .map_or(0, |r| r[usize::from(addr & 0x3fff)]),
        }
    }
}

impl Bus for Bus1551 {
    fn read(&mut self, addr: u16) -> u8 {
        self.tick();
        if addr >= 0xfffe {
            self.irq = false;
        }
        let value = self.peek_at(addr);
        if (0x4000..=0x7fff).contains(&addr) {
            self.byte_ready = false;
        }
        value
    }

    fn write(&mut self, addr: u16, value: u8) {
        self.tick();
        match addr {
            0x0000 => self.port_ddr = value,
            0x0001 => {
                self.port_data = value;
                let phase = self.port();
                self.head.step_to(phase, self.disk.as_ref());
            }
            0x0002..=0x3fff => self.ram[usize::from(addr & 0x7ff)] = value,
            0x4000..=0x7fff => {
                self.tpi.write(addr as u8, value);
                self.byte_ready = false;
            }
            _ => {}
        }
        // Writes to $00/$01 also reach the RAM underneath.
        if addr < 2 {
            self.ram[usize::from(addr)] = value;
        }
    }

    fn peek(&self, addr: u16) -> u8 {
        self.peek_at(addr)
    }
}

/// The 1551, device 8 on the parallel cable.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Drive1551 {
    cpu: Cpu,
    bus: Bus1551,
}

impl Drive1551 {
    pub fn new(rom: Box<[u8]>) -> Self {
        let mut drive = Self {
            cpu: Cpu::new(),
            bus: Bus1551 {
                ram: Box::new([0; 0x800]),
                rom: Some(rom),
                disk: None,
                port_ddr: 0,
                port_data: 0,
                tpi: Tpi::default(),
                host: Tpi::default(),
                head: Head::new(0x1551_1551),
                head_byte: 0,
                byte_ready: false,
                swap_until: 0,
                irq: false,
                cycles: 0,
            },
        };
        drive.reset();
        drive
    }

    /// Takes the ROM of a running drive (snapshot restore).
    pub(crate) fn set_rom(&mut self, rom: Box<[u8]>) {
        self.bus.rom = Some(rom);
    }

    /// The computer's reset reaches the drive and its interface through the
    /// cable. The disk stays in.
    pub fn reset(&mut self) {
        let bus = &mut self.bus;
        bus.port_ddr = 0;
        bus.port_data = 0;
        bus.tpi.reset();
        bus.host.reset();
        bus.byte_ready = false;
        bus.irq = false;
        self.cpu.reset(&mut self.bus);
    }

    pub fn cycles(&self) -> u64 {
        self.bus.cycles
    }

    /// Runs until the drive clock reaches `cycle` (the last instruction may
    /// go a few cycles beyond).
    pub fn run_until(&mut self, cycle: u64) {
        while self.bus.cycles < cycle {
            self.cpu.set_irq(self.bus.irq);
            self.cpu.step(&mut self.bus);
        }
    }

    /// Interface register `reg` (0-7) read by the computer.
    pub fn host_read(&self, reg: u8) -> u8 {
        self.bus.host.read(reg, self.bus.host_pins())
    }

    pub fn host_write(&mut self, reg: u8, value: u8) {
        self.bus.host.write(reg, value);
    }

    /// Puts a disk in (or takes it out with `None`); returns the one that
    /// was there.
    pub fn insert(&mut self, disk: Option<Disk>) -> Option<Disk> {
        self.bus.swap_until = self.bus.cycles + 2 * SWAP_CYCLES;
        self.bus.head.sync = false;
        std::mem::replace(&mut self.bus.disk, disk)
    }

    pub fn disk(&self) -> Option<&Disk> {
        self.bus.disk.as_ref()
    }

    pub fn disk_mut(&mut self) -> Option<&mut Disk> {
        self.bus.disk.as_mut()
    }

    pub fn view(&self) -> DriveView {
        let port = self.bus.port();
        DriveView {
            motor: port & 0x04 != 0,
            led: port & 0x08 == 0,
            track: f32::from(self.bus.head.halftrack) / 2.0,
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

    /// A drive whose ROM sets port A as output and copies the computer's
    /// handshake (PC7) to its own (PC3) in a loop.
    fn drive() -> Drive1551 {
        let mut rom = vec![0xea; 0x4000];
        let code = [
            0xa9, 0xff, 0x8d, 0x03, 0x40, // DDRA = $FF
            0xa9, 0x0b, 0x8d, 0x05, 0x40, // DDRC: PC0, PC1, PC3 out
            0xa9, 0x42, 0x8d, 0x00, 0x40, // PA = $42
            0xad, 0x02, 0x40, // loop: LDA PC
            0x29, 0x80, 0x4a, 0x4a, 0x4a, 0x4a, // PC7 -> bit 3
            0x09, 0x01, 0x8d, 0x02, 0x40, // status 1
            0x4c, 0x0f, 0xc0,
        ];
        rom[..code.len()].copy_from_slice(&code);
        rom[0x3ffc] = 0x00;
        rom[0x3ffd] = 0xc0;
        Drive1551::new(rom.into_boxed_slice())
    }

    #[test]
    fn the_cable_joins_both_tpis() {
        let mut d = drive();
        d.host_write(5, 0x40);
        d.host_write(2, 0x00);
        d.run_until(200);
        assert_eq!(d.host_read(0), 0x42, "data from the drive");
        assert_eq!(d.host_read(1) & 3, 1, "status");
        assert_eq!(d.host_read(2) & 0x80, 0, "handshake follows PC6 = 0");
        d.host_write(2, 0x40);
        d.run_until(400);
        assert_eq!(d.host_read(2) & 0x80, 0x80);
        // Both drive the data lines: they read as the AND.
        d.host_write(3, 0xff);
        d.host_write(0, 0x0f);
        assert_eq!(d.bus.data_lines(), 0x0f & 0x42);
    }

    #[test]
    fn interrupts_come_every_ten_milliseconds() {
        let mut d = drive();
        d.run_until(IRQ_PERIOD - 10);
        assert!(!d.bus.irq);
        d.run_until(IRQ_PERIOD + 1);
        assert!(d.bus.irq, "held: the drive runs with I set");
    }
}
