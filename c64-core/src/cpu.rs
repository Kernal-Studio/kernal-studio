//! MOS 6510 processor (NMOS 6502 core).
//!
//! The CPU is run one instruction at a time, but each instruction performs
//! on the bus exactly the sequence of accesses of the real processor, cycle
//! by cycle, including the dummy reads (page crossed, operand ignored) and
//! the double write of read-modify-write instructions. The cycle count
//! therefore follows from the number of accesses.
//!
//! Sources: MOS 6502 documentation, "64doc" (John West, Marko Mäkelä),
//! "NMOS 6510 Unintended Opcodes" (Codebase64 group), "Decimal Mode" by
//! Bruce Clark (6502.org). No code from another emulator is reused.

use crate::bus::Bus;

/// Bits of the status register P.
pub mod flags {
    pub const C: u8 = 0x01;
    pub const Z: u8 = 0x02;
    pub const I: u8 = 0x04;
    pub const D: u8 = 0x08;
    /// Only exists in the copy pushed by PHP/BRK.
    pub const B: u8 = 0x10;
    /// Always 1.
    pub const U: u8 = 0x20;
    pub const V: u8 = 0x40;
    pub const N: u8 = 0x80;
}

use flags::*;

pub const NMI_VECTOR: u16 = 0xfffa;
pub const RESET_VECTOR: u16 = 0xfffc;
pub const IRQ_VECTOR: u16 = 0xfffe;

/// "Magic" constant of the unstable opcodes XAA ($8B) and LAX #imm ($AB).
/// Its value depends on the chip and the temperature; $EE is the most
/// common on C64 6510s.
const UNSTABLE_MAGIC: u8 = 0xee;

/// Visible processor state, copyable for the interface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuState {
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub sp: u8,
    pub pc: u16,
    pub p: u8,
    pub cycles: u64,
    pub jammed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Imm,
    Zp,
    Zpx,
    Zpy,
    Abs,
    Abx,
    Aby,
    Izx,
    Izy,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Cpu {
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub sp: u8,
    pub pc: u16,
    /// Status register; the U bit is always 1 and the B bit always 0.
    pub p: u8,
    /// Total number of cycles since power-on.
    pub cycles: u64,
    /// The CPU executed a JAM opcode and now only responds to reset.
    pub jammed: bool,
    irq_line: bool,
    nmi_line: bool,
    nmi_pending: bool,
    /// Value of the I flag used for the IRQ poll at the start of the next
    /// instruction (CLI, SEI and PLP take effect one instruction late).
    irq_masked_for_poll: bool,
    /// The last instruction is a branch taken without a page crossing: it
    /// polled interrupts one cycle before its end, which delays by one
    /// instruction an IRQ that arrived on its last cycle (Visual6502; seen in
    /// VICE traces, decision 0007), and an NMI edge too (`C64::step`).
    pub early_irq_poll: bool,
    /// Accesses of the last instruction, for memory breakpoints; `None`:
    /// not recorded (nothing to pay). Not in snapshots.
    #[serde(skip)]
    pub accesses: Option<AccessLog>,
}

/// A memory access of the program (decision 0029).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Access {
    pub addr: u16,
    pub value: u8,
    pub write: bool,
}

/// Accesses of the last instruction (or interrupt sequence) executed.
#[derive(Clone, Debug, Default)]
pub struct AccessLog {
    /// Address of that instruction.
    pub pc: u16,
    pub list: Vec<Access>,
}

impl Default for Cpu {
    fn default() -> Self {
        Self::new()
    }
}

impl Cpu {
    /// CPU at power-on, before reset.
    pub fn new() -> Self {
        Self {
            a: 0,
            x: 0,
            y: 0,
            sp: 0,
            pc: 0,
            p: U | I,
            cycles: 0,
            jammed: false,
            irq_line: false,
            nmi_line: false,
            nmi_pending: false,
            irq_masked_for_poll: true,
            early_irq_poll: false,
            accesses: None,
        }
    }

    pub fn state(&self) -> CpuState {
        CpuState {
            a: self.a,
            x: self.x,
            y: self.y,
            sp: self.sp,
            pc: self.pc,
            p: self.p,
            cycles: self.cycles,
            jammed: self.jammed,
        }
    }

    /// IRQ line level (active as long as a source holds it).
    pub fn set_irq(&mut self, active: bool) {
        self.irq_line = active;
    }

    /// An NMI is waiting to be taken.
    pub fn nmi_pending(&self) -> bool {
        self.nmi_pending
    }

    pub fn set_nmi_pending(&mut self, pending: bool) {
        self.nmi_pending = pending;
    }

    /// NMI line: edge-triggered (transition to the active state).
    pub fn set_nmi(&mut self, active: bool) {
        if active && !self.nmi_line {
            self.nmi_pending = true;
        }
        self.nmi_line = active;
    }

    // ------------------------------------------------------------------
    // Bus accesses: one call = one cycle.

    /// A read of the program: seen by memory breakpoints.
    #[inline]
    fn read(&mut self, bus: &mut impl Bus, addr: u16) -> u8 {
        self.cycles += 1;
        let value = bus.read(addr);
        if let Some(log) = &mut self.accesses {
            log.list.push(Access {
                addr,
                value,
                write: false,
            });
        }
        value
    }

    /// A read that memory breakpoints do not see: instruction fetch, or a
    /// dummy read made only for the timing (decision 0029).
    #[inline]
    fn read_unwatched(&mut self, bus: &mut impl Bus, addr: u16) -> u8 {
        self.cycles += 1;
        bus.read(addr)
    }

    #[inline]
    fn write(&mut self, bus: &mut impl Bus, addr: u16, value: u8) {
        self.cycles += 1;
        bus.write(addr, value);
        if let Some(log) = &mut self.accesses {
            log.list.push(Access {
                addr,
                value,
                write: true,
            });
        }
    }

    #[inline]
    fn fetch(&mut self, bus: &mut impl Bus) -> u8 {
        let v = self.read_unwatched(bus, self.pc);
        self.pc = self.pc.wrapping_add(1);
        v
    }

    #[inline]
    fn fetch_word(&mut self, bus: &mut impl Bus) -> u16 {
        let lo = self.fetch(bus) as u16;
        let hi = self.fetch(bus) as u16;
        lo | (hi << 8)
    }

    /// Dummy read of the byte after the opcode (one-byte instructions).
    #[inline]
    fn dummy_read_pc(&mut self, bus: &mut impl Bus) {
        self.read_unwatched(bus, self.pc);
    }

    #[inline]
    fn push(&mut self, bus: &mut impl Bus, value: u8) {
        self.write(bus, 0x0100 | self.sp as u16, value);
        self.sp = self.sp.wrapping_sub(1);
    }

    #[inline]
    fn pull(&mut self, bus: &mut impl Bus) -> u8 {
        self.sp = self.sp.wrapping_add(1);
        self.read(bus, 0x0100 | self.sp as u16)
    }

    #[inline]
    fn dummy_read_stack(&mut self, bus: &mut impl Bus) {
        self.read_unwatched(bus, 0x0100 | self.sp as u16);
    }

    // ------------------------------------------------------------------
    // Flags

    #[inline]
    fn set_flag(&mut self, flag: u8, on: bool) {
        if on {
            self.p |= flag;
        } else {
            self.p &= !flag;
        }
    }

    /// Sets the status register from outside the program (debugger): U stays
    /// 1, B 0, and a changed I applies to the next interrupt poll at once.
    pub fn set_status(&mut self, p: u8) {
        self.p = (p | U) & !B;
        self.irq_masked_for_poll = self.flag(I);
    }

    #[inline]
    fn flag(&self, flag: u8) -> bool {
        self.p & flag != 0
    }

    #[inline]
    fn set_nz(&mut self, v: u8) {
        self.set_flag(Z, v == 0);
        self.set_flag(N, v & 0x80 != 0);
    }

    // ------------------------------------------------------------------
    // Addressing modes

    /// Effective address for a read instruction. The extra cycle when a page
    /// is crossed only happens if needed.
    fn ea_read(&mut self, bus: &mut impl Bus, mode: Mode) -> u16 {
        self.ea(bus, mode, false)
    }

    /// Effective address for a write or a read-modify-write: the dummy read at
    /// the uncorrected address always happens.
    fn ea_write(&mut self, bus: &mut impl Bus, mode: Mode) -> u16 {
        self.ea(bus, mode, true)
    }

    fn ea(&mut self, bus: &mut impl Bus, mode: Mode, always_fix: bool) -> u16 {
        match mode {
            Mode::Imm => {
                let addr = self.pc;
                self.pc = self.pc.wrapping_add(1);
                addr
            }
            Mode::Zp => self.fetch(bus) as u16,
            Mode::Zpx | Mode::Zpy => {
                let base = self.fetch(bus);
                self.read_unwatched(bus, base as u16);
                let index = if mode == Mode::Zpx { self.x } else { self.y };
                base.wrapping_add(index) as u16
            }
            Mode::Abs => self.fetch_word(bus),
            Mode::Abx | Mode::Aby => {
                let base = self.fetch_word(bus);
                let index = if mode == Mode::Abx { self.x } else { self.y };
                self.index_with_fix(bus, base, index, always_fix)
            }
            Mode::Izx => {
                let ptr = self.fetch(bus);
                self.read_unwatched(bus, ptr as u16);
                let ptr = ptr.wrapping_add(self.x);
                let lo = self.read(bus, ptr as u16) as u16;
                let hi = self.read(bus, ptr.wrapping_add(1) as u16) as u16;
                lo | (hi << 8)
            }
            Mode::Izy => {
                let ptr = self.fetch(bus);
                let lo = self.read(bus, ptr as u16) as u16;
                let hi = self.read(bus, ptr.wrapping_add(1) as u16) as u16;
                self.index_with_fix(bus, lo | (hi << 8), self.y, always_fix)
            }
        }
    }

    /// Adds the index to the base address. The 6502 first reads at the address
    /// where only the low byte has been corrected, then repeats the access if
    /// the page changed.
    fn index_with_fix(&mut self, bus: &mut impl Bus, base: u16, index: u8, always: bool) -> u16 {
        let addr = base.wrapping_add(index as u16);
        let crossed = (addr ^ base) & 0xff00 != 0;
        if crossed || always {
            self.read_unwatched(bus, (base & 0xff00) | (addr & 0x00ff));
        }
        addr
    }

    fn load(&mut self, bus: &mut impl Bus, mode: Mode) -> u8 {
        let addr = self.ea_read(bus, mode);
        self.read(bus, addr)
    }

    fn store(&mut self, bus: &mut impl Bus, mode: Mode, value: u8) {
        let addr = self.ea_write(bus, mode);
        self.write(bus, addr, value);
    }

    /// Read, write back of the original value (dummy cycle), then write of the
    /// result.
    fn rmw(&mut self, bus: &mut impl Bus, mode: Mode, op: fn(&mut Self, u8) -> u8) -> u8 {
        let addr = self.ea_write(bus, mode);
        let v = self.read(bus, addr);
        self.write(bus, addr, v);
        let r = op(self, v);
        self.write(bus, addr, r);
        r
    }

    /// Operation on the accumulator (ASL A, ROL A...).
    fn rmw_acc(&mut self, bus: &mut impl Bus, op: fn(&mut Self, u8) -> u8) {
        self.dummy_read_pc(bus);
        self.a = op(self, self.a);
    }

    fn implied(&mut self, bus: &mut impl Bus) {
        self.dummy_read_pc(bus);
    }

    // ------------------------------------------------------------------
    // Operations

    fn op_asl(&mut self, v: u8) -> u8 {
        self.set_flag(C, v & 0x80 != 0);
        let r = v << 1;
        self.set_nz(r);
        r
    }

    fn op_lsr(&mut self, v: u8) -> u8 {
        self.set_flag(C, v & 0x01 != 0);
        let r = v >> 1;
        self.set_nz(r);
        r
    }

    fn op_rol(&mut self, v: u8) -> u8 {
        let r = (v << 1) | self.flag(C) as u8;
        self.set_flag(C, v & 0x80 != 0);
        self.set_nz(r);
        r
    }

    fn op_ror(&mut self, v: u8) -> u8 {
        let r = (v >> 1) | ((self.flag(C) as u8) << 7);
        self.set_flag(C, v & 0x01 != 0);
        self.set_nz(r);
        r
    }

    fn op_inc(&mut self, v: u8) -> u8 {
        let r = v.wrapping_add(1);
        self.set_nz(r);
        r
    }

    fn op_dec(&mut self, v: u8) -> u8 {
        let r = v.wrapping_sub(1);
        self.set_nz(r);
        r
    }

    fn op_slo(&mut self, v: u8) -> u8 {
        let r = self.op_asl(v);
        self.a |= r;
        self.set_nz(self.a);
        r
    }

    fn op_rla(&mut self, v: u8) -> u8 {
        let r = self.op_rol(v);
        self.a &= r;
        self.set_nz(self.a);
        r
    }

    fn op_sre(&mut self, v: u8) -> u8 {
        let r = self.op_lsr(v);
        self.a ^= r;
        self.set_nz(self.a);
        r
    }

    fn op_rra(&mut self, v: u8) -> u8 {
        let r = self.op_ror(v);
        self.adc(r);
        r
    }

    fn op_dcp(&mut self, v: u8) -> u8 {
        let r = v.wrapping_sub(1);
        self.compare(self.a, r);
        r
    }

    fn op_isc(&mut self, v: u8) -> u8 {
        let r = v.wrapping_add(1);
        self.sbc(r);
        r
    }

    fn compare(&mut self, reg: u8, v: u8) {
        self.set_flag(C, reg >= v);
        self.set_nz(reg.wrapping_sub(v));
    }

    fn bit(&mut self, v: u8) {
        self.set_flag(Z, self.a & v == 0);
        self.set_flag(N, v & 0x80 != 0);
        self.set_flag(V, v & 0x40 != 0);
    }

    fn adc(&mut self, v: u8) {
        let a = self.a as u16;
        let v16 = v as u16;
        let c = self.flag(C) as u16;
        let binary = a + v16 + c;
        if !self.flag(D) {
            self.set_flag(C, binary > 0xff);
            self.set_flag(V, (!(a ^ v16) & (a ^ binary) & 0x80) != 0);
            self.a = binary as u8;
            self.set_nz(self.a);
            return;
        }
        // NMOS 6502 decimal mode: Z comes from the binary calculation, N and V
        // from the intermediate result before the tens correction.
        let mut lo = (a & 0x0f) + (v16 & 0x0f) + c;
        if lo >= 0x0a {
            lo = ((lo + 0x06) & 0x0f) + 0x10;
        }
        let mut r = (a & 0xf0) + (v16 & 0xf0) + lo;
        self.set_flag(Z, binary & 0xff == 0);
        self.set_flag(N, r & 0x80 != 0);
        self.set_flag(V, (!(a ^ v16) & (a ^ r) & 0x80) != 0);
        if r >= 0xa0 {
            r += 0x60;
        }
        self.set_flag(C, r >= 0x100);
        self.a = r as u8;
    }

    fn sbc(&mut self, v: u8) {
        let a = self.a as i16;
        let v16 = v as i16;
        let borrow = 1 - self.flag(C) as i16;
        let binary = a - v16 - borrow;
        // All flags come from the binary calculation, even in decimal mode.
        self.set_flag(C, binary >= 0);
        self.set_flag(V, ((a ^ v16) & (a ^ binary) & 0x80) != 0);
        self.set_nz(binary as u8);
        if !self.flag(D) {
            self.a = binary as u8;
            return;
        }
        let mut lo = (a & 0x0f) - (v16 & 0x0f) - borrow;
        if lo < 0 {
            lo = ((lo - 0x06) & 0x0f) - 0x10;
        }
        let mut r = (a & 0xf0) - (v16 & 0xf0) + lo;
        if r < 0 {
            r -= 0x60;
        }
        self.a = r as u8;
    }

    fn arr(&mut self, v: u8) {
        let t = self.a & v;
        let carry_in = self.flag(C) as u8;
        let mut r = (t >> 1) | (carry_in << 7);
        if !self.flag(D) {
            self.set_nz(r);
            self.set_flag(C, r & 0x40 != 0);
            self.set_flag(V, ((r >> 6) ^ (r >> 5)) & 1 != 0);
            self.a = r;
            return;
        }
        // In decimal mode, ARR applies a partial BCD correction.
        self.set_flag(N, carry_in != 0);
        self.set_flag(Z, r == 0);
        self.set_flag(V, (t ^ r) & 0x40 != 0);
        if (t & 0x0f) + (t & 0x01) > 0x05 {
            r = (r & 0xf0) | (r.wrapping_add(0x06) & 0x0f);
        }
        if (t as u16 & 0xf0) + (t as u16 & 0x10) > 0x50 {
            r = r.wrapping_add(0x60);
            self.set_flag(C, true);
        } else {
            self.set_flag(C, false);
        }
        self.a = r;
    }

    fn branch(&mut self, bus: &mut impl Bus, taken: bool) {
        let offset = self.fetch(bus) as i8;
        if !taken {
            return;
        }
        self.dummy_read_pc(bus);
        let target = self.pc.wrapping_add(offset as u16);
        if (target ^ self.pc) & 0xff00 != 0 {
            // Read at the address where only the low byte is corrected.
            self.read_unwatched(bus, (self.pc & 0xff00) | (target & 0x00ff));
        } else {
            self.early_irq_poll = true;
        }
        self.pc = target;
    }

    /// SHA, SHX, SHY, TAS: the written value is ANDed with (high byte of the
    /// base address + 1). If the page is crossed, the high byte of the
    /// effective address is replaced by the written value.
    fn store_and_high(&mut self, bus: &mut impl Bus, mode: Mode, value: u8) {
        let (base, index) = match mode {
            Mode::Abx => (self.fetch_word(bus), self.x),
            Mode::Aby => (self.fetch_word(bus), self.y),
            Mode::Izy => {
                let ptr = self.fetch(bus);
                let lo = self.read(bus, ptr as u16) as u16;
                let hi = self.read(bus, ptr.wrapping_add(1) as u16) as u16;
                (lo | (hi << 8), self.y)
            }
            _ => unreachable!("mode not used by SHA/SHX/SHY/TAS"),
        };
        let addr = base.wrapping_add(index as u16);
        self.read_unwatched(bus, (base & 0xff00) | (addr & 0x00ff));
        let v = value & ((base >> 8) as u8).wrapping_add(1);
        let addr = if (addr ^ base) & 0xff00 != 0 {
            ((v as u16) << 8) | (addr & 0x00ff)
        } else {
            addr
        };
        self.write(bus, addr, v);
    }

    // ------------------------------------------------------------------
    // Reset and interrupts

    /// Reset sequence (7 cycles): three "pushes" without writing, I set to 1,
    /// PC read from the $FFFC vector.
    pub fn reset(&mut self, bus: &mut impl Bus) {
        self.jammed = false;
        self.nmi_pending = false;
        self.read_unwatched(bus, self.pc);
        self.read_unwatched(bus, self.pc);
        for _ in 0..3 {
            self.dummy_read_stack(bus);
            self.sp = self.sp.wrapping_sub(1);
        }
        self.p = (self.p | I | U) & !B;
        let lo = self.read(bus, RESET_VECTOR) as u16;
        let hi = self.read(bus, RESET_VECTOR + 1) as u16;
        self.pc = lo | (hi << 8);
        self.irq_masked_for_poll = true;
    }

    fn interrupt(&mut self, bus: &mut impl Bus, vector: u16) {
        self.read_unwatched(bus, self.pc);
        self.read_unwatched(bus, self.pc);
        self.push(bus, (self.pc >> 8) as u8);
        self.push(bus, self.pc as u8);
        self.push(bus, (self.p | U) & !B);
        self.p |= I;
        let lo = self.read(bus, vector) as u16;
        let hi = self.read(bus, vector + 1) as u16;
        self.pc = lo | (hi << 8);
    }

    // ------------------------------------------------------------------
    // Execution

    /// Executes one instruction (or an interrupt sequence) and returns the
    /// number of cycles consumed.
    pub fn step(&mut self, bus: &mut impl Bus) -> u32 {
        let start = self.cycles;
        self.early_irq_poll = false;
        if let Some(log) = &mut self.accesses {
            log.pc = self.pc;
            log.list.clear();
        }
        if self.jammed {
            // The jammed CPU keeps presenting $FFFF on the bus.
            self.read_unwatched(bus, 0xffff);
            return 1;
        }
        if self.nmi_pending {
            self.nmi_pending = false;
            self.interrupt(bus, NMI_VECTOR);
            self.irq_masked_for_poll = true;
            return (self.cycles - start) as u32;
        }
        if self.irq_line && !self.irq_masked_for_poll {
            self.interrupt(bus, IRQ_VECTOR);
            self.irq_masked_for_poll = true;
            return (self.cycles - start) as u32;
        }

        let i_before = self.flag(I);
        let opcode = self.fetch(bus);
        self.execute(bus, opcode);
        // CLI, SEI and PLP change I after the IRQ poll.
        self.irq_masked_for_poll = match opcode {
            0x58 | 0x78 | 0x28 => i_before,
            _ => self.flag(I),
        };
        (self.cycles - start) as u32
    }

    #[rustfmt::skip]
    fn execute(&mut self, bus: &mut impl Bus, opcode: u8) {
        use Mode::*;
        match opcode {
            // --- Loads
            0xa9 => { let v = self.load(bus, Imm); self.a = v; self.set_nz(v) }
            0xa5 => { let v = self.load(bus, Zp); self.a = v; self.set_nz(v) }
            0xb5 => { let v = self.load(bus, Zpx); self.a = v; self.set_nz(v) }
            0xad => { let v = self.load(bus, Abs); self.a = v; self.set_nz(v) }
            0xbd => { let v = self.load(bus, Abx); self.a = v; self.set_nz(v) }
            0xb9 => { let v = self.load(bus, Aby); self.a = v; self.set_nz(v) }
            0xa1 => { let v = self.load(bus, Izx); self.a = v; self.set_nz(v) }
            0xb1 => { let v = self.load(bus, Izy); self.a = v; self.set_nz(v) }
            0xa2 => { let v = self.load(bus, Imm); self.x = v; self.set_nz(v) }
            0xa6 => { let v = self.load(bus, Zp); self.x = v; self.set_nz(v) }
            0xb6 => { let v = self.load(bus, Zpy); self.x = v; self.set_nz(v) }
            0xae => { let v = self.load(bus, Abs); self.x = v; self.set_nz(v) }
            0xbe => { let v = self.load(bus, Aby); self.x = v; self.set_nz(v) }
            0xa0 => { let v = self.load(bus, Imm); self.y = v; self.set_nz(v) }
            0xa4 => { let v = self.load(bus, Zp); self.y = v; self.set_nz(v) }
            0xb4 => { let v = self.load(bus, Zpx); self.y = v; self.set_nz(v) }
            0xac => { let v = self.load(bus, Abs); self.y = v; self.set_nz(v) }
            0xbc => { let v = self.load(bus, Abx); self.y = v; self.set_nz(v) }

            // --- Stores
            0x85 => self.store(bus, Zp, self.a),
            0x95 => self.store(bus, Zpx, self.a),
            0x8d => self.store(bus, Abs, self.a),
            0x9d => self.store(bus, Abx, self.a),
            0x99 => self.store(bus, Aby, self.a),
            0x81 => self.store(bus, Izx, self.a),
            0x91 => self.store(bus, Izy, self.a),
            0x86 => self.store(bus, Zp, self.x),
            0x96 => self.store(bus, Zpy, self.x),
            0x8e => self.store(bus, Abs, self.x),
            0x84 => self.store(bus, Zp, self.y),
            0x94 => self.store(bus, Zpx, self.y),
            0x8c => self.store(bus, Abs, self.y),

            // --- Transfers
            0xaa => { self.implied(bus); self.x = self.a; self.set_nz(self.x) }
            0xa8 => { self.implied(bus); self.y = self.a; self.set_nz(self.y) }
            0x8a => { self.implied(bus); self.a = self.x; self.set_nz(self.a) }
            0x98 => { self.implied(bus); self.a = self.y; self.set_nz(self.a) }
            0xba => { self.implied(bus); self.x = self.sp; self.set_nz(self.x) }
            0x9a => { self.implied(bus); self.sp = self.x }

            // --- Logic and arithmetic
            0x29 => { let v = self.load(bus, Imm); self.a &= v; self.set_nz(self.a) }
            0x25 => { let v = self.load(bus, Zp); self.a &= v; self.set_nz(self.a) }
            0x35 => { let v = self.load(bus, Zpx); self.a &= v; self.set_nz(self.a) }
            0x2d => { let v = self.load(bus, Abs); self.a &= v; self.set_nz(self.a) }
            0x3d => { let v = self.load(bus, Abx); self.a &= v; self.set_nz(self.a) }
            0x39 => { let v = self.load(bus, Aby); self.a &= v; self.set_nz(self.a) }
            0x21 => { let v = self.load(bus, Izx); self.a &= v; self.set_nz(self.a) }
            0x31 => { let v = self.load(bus, Izy); self.a &= v; self.set_nz(self.a) }
            0x09 => { let v = self.load(bus, Imm); self.a |= v; self.set_nz(self.a) }
            0x05 => { let v = self.load(bus, Zp); self.a |= v; self.set_nz(self.a) }
            0x15 => { let v = self.load(bus, Zpx); self.a |= v; self.set_nz(self.a) }
            0x0d => { let v = self.load(bus, Abs); self.a |= v; self.set_nz(self.a) }
            0x1d => { let v = self.load(bus, Abx); self.a |= v; self.set_nz(self.a) }
            0x19 => { let v = self.load(bus, Aby); self.a |= v; self.set_nz(self.a) }
            0x01 => { let v = self.load(bus, Izx); self.a |= v; self.set_nz(self.a) }
            0x11 => { let v = self.load(bus, Izy); self.a |= v; self.set_nz(self.a) }
            0x49 => { let v = self.load(bus, Imm); self.a ^= v; self.set_nz(self.a) }
            0x45 => { let v = self.load(bus, Zp); self.a ^= v; self.set_nz(self.a) }
            0x55 => { let v = self.load(bus, Zpx); self.a ^= v; self.set_nz(self.a) }
            0x4d => { let v = self.load(bus, Abs); self.a ^= v; self.set_nz(self.a) }
            0x5d => { let v = self.load(bus, Abx); self.a ^= v; self.set_nz(self.a) }
            0x59 => { let v = self.load(bus, Aby); self.a ^= v; self.set_nz(self.a) }
            0x41 => { let v = self.load(bus, Izx); self.a ^= v; self.set_nz(self.a) }
            0x51 => { let v = self.load(bus, Izy); self.a ^= v; self.set_nz(self.a) }
            0x69 => { let v = self.load(bus, Imm); self.adc(v) }
            0x65 => { let v = self.load(bus, Zp); self.adc(v) }
            0x75 => { let v = self.load(bus, Zpx); self.adc(v) }
            0x6d => { let v = self.load(bus, Abs); self.adc(v) }
            0x7d => { let v = self.load(bus, Abx); self.adc(v) }
            0x79 => { let v = self.load(bus, Aby); self.adc(v) }
            0x61 => { let v = self.load(bus, Izx); self.adc(v) }
            0x71 => { let v = self.load(bus, Izy); self.adc(v) }
            0xe9 | 0xeb => { let v = self.load(bus, Imm); self.sbc(v) }
            0xe5 => { let v = self.load(bus, Zp); self.sbc(v) }
            0xf5 => { let v = self.load(bus, Zpx); self.sbc(v) }
            0xed => { let v = self.load(bus, Abs); self.sbc(v) }
            0xfd => { let v = self.load(bus, Abx); self.sbc(v) }
            0xf9 => { let v = self.load(bus, Aby); self.sbc(v) }
            0xe1 => { let v = self.load(bus, Izx); self.sbc(v) }
            0xf1 => { let v = self.load(bus, Izy); self.sbc(v) }
            0xc9 => { let v = self.load(bus, Imm); self.compare(self.a, v) }
            0xc5 => { let v = self.load(bus, Zp); self.compare(self.a, v) }
            0xd5 => { let v = self.load(bus, Zpx); self.compare(self.a, v) }
            0xcd => { let v = self.load(bus, Abs); self.compare(self.a, v) }
            0xdd => { let v = self.load(bus, Abx); self.compare(self.a, v) }
            0xd9 => { let v = self.load(bus, Aby); self.compare(self.a, v) }
            0xc1 => { let v = self.load(bus, Izx); self.compare(self.a, v) }
            0xd1 => { let v = self.load(bus, Izy); self.compare(self.a, v) }
            0xe0 => { let v = self.load(bus, Imm); self.compare(self.x, v) }
            0xe4 => { let v = self.load(bus, Zp); self.compare(self.x, v) }
            0xec => { let v = self.load(bus, Abs); self.compare(self.x, v) }
            0xc0 => { let v = self.load(bus, Imm); self.compare(self.y, v) }
            0xc4 => { let v = self.load(bus, Zp); self.compare(self.y, v) }
            0xcc => { let v = self.load(bus, Abs); self.compare(self.y, v) }
            0x24 => { let v = self.load(bus, Zp); self.bit(v) }
            0x2c => { let v = self.load(bus, Abs); self.bit(v) }

            // --- Increments / decrements
            0xe6 => { self.rmw(bus, Zp, Self::op_inc); }
            0xf6 => { self.rmw(bus, Zpx, Self::op_inc); }
            0xee => { self.rmw(bus, Abs, Self::op_inc); }
            0xfe => { self.rmw(bus, Abx, Self::op_inc); }
            0xc6 => { self.rmw(bus, Zp, Self::op_dec); }
            0xd6 => { self.rmw(bus, Zpx, Self::op_dec); }
            0xce => { self.rmw(bus, Abs, Self::op_dec); }
            0xde => { self.rmw(bus, Abx, Self::op_dec); }
            0xe8 => { self.implied(bus); self.x = self.x.wrapping_add(1); self.set_nz(self.x) }
            0xc8 => { self.implied(bus); self.y = self.y.wrapping_add(1); self.set_nz(self.y) }
            0xca => { self.implied(bus); self.x = self.x.wrapping_sub(1); self.set_nz(self.x) }
            0x88 => { self.implied(bus); self.y = self.y.wrapping_sub(1); self.set_nz(self.y) }

            // --- Shifts and rotations
            0x0a => self.rmw_acc(bus, Self::op_asl),
            0x06 => { self.rmw(bus, Zp, Self::op_asl); }
            0x16 => { self.rmw(bus, Zpx, Self::op_asl); }
            0x0e => { self.rmw(bus, Abs, Self::op_asl); }
            0x1e => { self.rmw(bus, Abx, Self::op_asl); }
            0x4a => self.rmw_acc(bus, Self::op_lsr),
            0x46 => { self.rmw(bus, Zp, Self::op_lsr); }
            0x56 => { self.rmw(bus, Zpx, Self::op_lsr); }
            0x4e => { self.rmw(bus, Abs, Self::op_lsr); }
            0x5e => { self.rmw(bus, Abx, Self::op_lsr); }
            0x2a => self.rmw_acc(bus, Self::op_rol),
            0x26 => { self.rmw(bus, Zp, Self::op_rol); }
            0x36 => { self.rmw(bus, Zpx, Self::op_rol); }
            0x2e => { self.rmw(bus, Abs, Self::op_rol); }
            0x3e => { self.rmw(bus, Abx, Self::op_rol); }
            0x6a => self.rmw_acc(bus, Self::op_ror),
            0x66 => { self.rmw(bus, Zp, Self::op_ror); }
            0x76 => { self.rmw(bus, Zpx, Self::op_ror); }
            0x6e => { self.rmw(bus, Abs, Self::op_ror); }
            0x7e => { self.rmw(bus, Abx, Self::op_ror); }

            // --- Branches
            0x10 => { let t = !self.flag(N); self.branch(bus, t) }
            0x30 => { let t = self.flag(N); self.branch(bus, t) }
            0x50 => { let t = !self.flag(V); self.branch(bus, t) }
            0x70 => { let t = self.flag(V); self.branch(bus, t) }
            0x90 => { let t = !self.flag(C); self.branch(bus, t) }
            0xb0 => { let t = self.flag(C); self.branch(bus, t) }
            0xd0 => { let t = !self.flag(Z); self.branch(bus, t) }
            0xf0 => { let t = self.flag(Z); self.branch(bus, t) }

            // --- Jumps and subroutines
            0x4c => self.pc = self.fetch_word(bus),
            0x6c => {
                let ptr = self.fetch_word(bus);
                let lo = self.read(bus, ptr) as u16;
                // 6502 bug: the high byte is read from the same page.
                let hi = self.read(bus, (ptr & 0xff00) | (ptr.wrapping_add(1) & 0x00ff)) as u16;
                self.pc = lo | (hi << 8);
            }
            0x20 => {
                let lo = self.fetch(bus) as u16;
                self.dummy_read_stack(bus);
                self.push(bus, (self.pc >> 8) as u8);
                self.push(bus, self.pc as u8);
                let hi = self.read_unwatched(bus, self.pc) as u16;
                self.pc = lo | (hi << 8);
            }
            0x60 => {
                self.dummy_read_pc(bus);
                self.dummy_read_stack(bus);
                let lo = self.pull(bus) as u16;
                let hi = self.pull(bus) as u16;
                self.pc = lo | (hi << 8);
                self.fetch(bus);
            }
            0x40 => {
                self.dummy_read_pc(bus);
                self.dummy_read_stack(bus);
                let p = self.pull(bus);
                self.p = (p | U) & !B;
                let lo = self.pull(bus) as u16;
                let hi = self.pull(bus) as u16;
                self.pc = lo | (hi << 8);
            }
            0x00 => {
                self.fetch(bus);
                self.push(bus, (self.pc >> 8) as u8);
                self.push(bus, self.pc as u8);
                self.push(bus, self.p | B | U);
                self.p |= I;
                let lo = self.read(bus, IRQ_VECTOR) as u16;
                let hi = self.read(bus, IRQ_VECTOR + 1) as u16;
                self.pc = lo | (hi << 8);
            }

            // --- Stack
            0x48 => { self.dummy_read_pc(bus); self.push(bus, self.a) }
            0x08 => { self.dummy_read_pc(bus); self.push(bus, self.p | B | U) }
            0x68 => {
                self.dummy_read_pc(bus);
                self.dummy_read_stack(bus);
                self.a = self.pull(bus);
                self.set_nz(self.a);
            }
            0x28 => {
                self.dummy_read_pc(bus);
                self.dummy_read_stack(bus);
                let p = self.pull(bus);
                self.p = (p | U) & !B;
            }

            // --- Flags
            0x18 => { self.implied(bus); self.set_flag(C, false) }
            0x38 => { self.implied(bus); self.set_flag(C, true) }
            0x58 => { self.implied(bus); self.set_flag(I, false) }
            0x78 => { self.implied(bus); self.set_flag(I, true) }
            0xb8 => { self.implied(bus); self.set_flag(V, false) }
            0xd8 => { self.implied(bus); self.set_flag(D, false) }
            0xf8 => { self.implied(bus); self.set_flag(D, true) }

            // --- Official NOP and illegal NOPs
            0xea | 0x1a | 0x3a | 0x5a | 0x7a | 0xda | 0xfa => self.implied(bus),
            0x80 | 0x82 | 0x89 | 0xc2 | 0xe2 => { self.load(bus, Imm); }
            0x04 | 0x44 | 0x64 => { self.load(bus, Zp); }
            0x14 | 0x34 | 0x54 | 0x74 | 0xd4 | 0xf4 => { self.load(bus, Zpx); }
            0x0c => { self.load(bus, Abs); }
            0x1c | 0x3c | 0x5c | 0x7c | 0xdc | 0xfc => { self.load(bus, Abx); }

            // --- Combined illegal opcodes (read-modify-write)
            0x07 => { self.rmw(bus, Zp, Self::op_slo); }
            0x17 => { self.rmw(bus, Zpx, Self::op_slo); }
            0x0f => { self.rmw(bus, Abs, Self::op_slo); }
            0x1f => { self.rmw(bus, Abx, Self::op_slo); }
            0x1b => { self.rmw(bus, Aby, Self::op_slo); }
            0x03 => { self.rmw(bus, Izx, Self::op_slo); }
            0x13 => { self.rmw(bus, Izy, Self::op_slo); }
            0x27 => { self.rmw(bus, Zp, Self::op_rla); }
            0x37 => { self.rmw(bus, Zpx, Self::op_rla); }
            0x2f => { self.rmw(bus, Abs, Self::op_rla); }
            0x3f => { self.rmw(bus, Abx, Self::op_rla); }
            0x3b => { self.rmw(bus, Aby, Self::op_rla); }
            0x23 => { self.rmw(bus, Izx, Self::op_rla); }
            0x33 => { self.rmw(bus, Izy, Self::op_rla); }
            0x47 => { self.rmw(bus, Zp, Self::op_sre); }
            0x57 => { self.rmw(bus, Zpx, Self::op_sre); }
            0x4f => { self.rmw(bus, Abs, Self::op_sre); }
            0x5f => { self.rmw(bus, Abx, Self::op_sre); }
            0x5b => { self.rmw(bus, Aby, Self::op_sre); }
            0x43 => { self.rmw(bus, Izx, Self::op_sre); }
            0x53 => { self.rmw(bus, Izy, Self::op_sre); }
            0x67 => { self.rmw(bus, Zp, Self::op_rra); }
            0x77 => { self.rmw(bus, Zpx, Self::op_rra); }
            0x6f => { self.rmw(bus, Abs, Self::op_rra); }
            0x7f => { self.rmw(bus, Abx, Self::op_rra); }
            0x7b => { self.rmw(bus, Aby, Self::op_rra); }
            0x63 => { self.rmw(bus, Izx, Self::op_rra); }
            0x73 => { self.rmw(bus, Izy, Self::op_rra); }
            0xc7 => { self.rmw(bus, Zp, Self::op_dcp); }
            0xd7 => { self.rmw(bus, Zpx, Self::op_dcp); }
            0xcf => { self.rmw(bus, Abs, Self::op_dcp); }
            0xdf => { self.rmw(bus, Abx, Self::op_dcp); }
            0xdb => { self.rmw(bus, Aby, Self::op_dcp); }
            0xc3 => { self.rmw(bus, Izx, Self::op_dcp); }
            0xd3 => { self.rmw(bus, Izy, Self::op_dcp); }
            0xe7 => { self.rmw(bus, Zp, Self::op_isc); }
            0xf7 => { self.rmw(bus, Zpx, Self::op_isc); }
            0xef => { self.rmw(bus, Abs, Self::op_isc); }
            0xff => { self.rmw(bus, Abx, Self::op_isc); }
            0xfb => { self.rmw(bus, Aby, Self::op_isc); }
            0xe3 => { self.rmw(bus, Izx, Self::op_isc); }
            0xf3 => { self.rmw(bus, Izy, Self::op_isc); }

            // --- SAX / LAX
            0x87 => self.store(bus, Zp, self.a & self.x),
            0x97 => self.store(bus, Zpy, self.a & self.x),
            0x8f => self.store(bus, Abs, self.a & self.x),
            0x83 => self.store(bus, Izx, self.a & self.x),
            0xa7 => { let v = self.load(bus, Zp); self.a = v; self.x = v; self.set_nz(v) }
            0xb7 => { let v = self.load(bus, Zpy); self.a = v; self.x = v; self.set_nz(v) }
            0xaf => { let v = self.load(bus, Abs); self.a = v; self.x = v; self.set_nz(v) }
            0xbf => { let v = self.load(bus, Aby); self.a = v; self.x = v; self.set_nz(v) }
            0xa3 => { let v = self.load(bus, Izx); self.a = v; self.x = v; self.set_nz(v) }
            0xb3 => { let v = self.load(bus, Izy); self.a = v; self.x = v; self.set_nz(v) }

            // --- Illegal opcodes on immediate
            0x0b | 0x2b => {
                let v = self.load(bus, Imm);
                self.a &= v;
                self.set_nz(self.a);
                self.set_flag(C, self.a & 0x80 != 0);
            }
            0x4b => {
                let v = self.load(bus, Imm);
                self.a &= v;
                self.a = self.op_lsr(self.a);
            }
            0x6b => { let v = self.load(bus, Imm); self.arr(v) }
            0xcb => {
                let v = self.load(bus, Imm);
                let t = self.a & self.x;
                self.set_flag(C, t >= v);
                self.x = t.wrapping_sub(v);
                self.set_nz(self.x);
            }
            0x8b => {
                let v = self.load(bus, Imm);
                self.a = (self.a | UNSTABLE_MAGIC) & self.x & v;
                self.set_nz(self.a);
            }
            0xab => {
                let v = self.load(bus, Imm);
                self.a = (self.a | UNSTABLE_MAGIC) & v;
                self.x = self.a;
                self.set_nz(self.a);
            }
            0xbb => {
                let v = self.load(bus, Aby) & self.sp;
                self.a = v;
                self.x = v;
                self.sp = v;
                self.set_nz(v);
            }

            // --- Unstable stores tied to the high byte of the address
            0x93 => self.store_and_high(bus, Izy, self.a & self.x),
            0x9f => self.store_and_high(bus, Aby, self.a & self.x),
            0x9e => self.store_and_high(bus, Aby, self.x),
            0x9c => self.store_and_high(bus, Abx, self.y),
            0x9b => {
                self.sp = self.a & self.x;
                self.store_and_high(bus, Aby, self.sp);
            }

            // --- JAM: the processor locks up.
            0x02 | 0x12 | 0x22 | 0x32 | 0x42 | 0x52 | 0x62 | 0x72 | 0x92 | 0xb2 | 0xd2
            | 0xf2 => {
                self.read_unwatched(bus, self.pc);
                self.pc = self.pc.wrapping_sub(1);
                self.jammed = true;
            }
        }
    }
}

#[cfg(test)]
mod tests;
