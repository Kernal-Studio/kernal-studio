//! CIA 6526: ports, timers A and B, interrupts, TOD clock, serial port.
//!
//! CIA 1 paces the 60 Hz interrupt that blinks the cursor and reads the
//! keyboard; port A of CIA 2 selects the VIC-II memory bank and drives the
//! serial bus. Nothing is connected to the CNT and SP pins of the user port.
//!
//! The timers and the serial port output are cycle-exact (see [`Timer`],
//! [`Cia::shift_out`]).

const ICR_TIMER_A: u8 = 0x01;
const ICR_TIMER_B: u8 = 0x02;
const ICR_FLAG: u8 = 0x10;
/// Serial port: a byte shifted out (or in).
const ICR_SERIAL: u8 = 0x08;
/// CRA bit 6: serial port as output.
const CRA_SP_OUTPUT: u8 = 0x40;
/// Slots of `Cia::other` (registers handled elsewhere, so free, and saved in
/// snapshots) that hold the serial port output state: timer A underflows
/// left to count, a byte waiting behind the one going out, cycles during
/// which an underflow is not counted yet (just after the start), cycles
/// before the "byte sent" flag (after the last underflow counted).
const SP_LEFT: usize = 0x0;
const SP_QUEUED: usize = 0x1;
const SP_GUARD: usize = 0x2;
const SP_DONE: usize = 0x3;
/// Timer A underflows counted for a byte, the flag rising
/// `SP_FLAG_DELAY` cycles after the last one. Underflows in the cycle of
/// the start and the next one are not counted. Measured against VICE with
/// the `cia_sdr` program (decision 0009).
const SP_UNDERFLOWS: u8 = 15;
const SP_FLAG_DELAY: u8 = 4;
const SP_START_GUARD: u8 = 2;
/// The serial data register itself.
const SDR: usize = 0xc;

const CR_START: u8 = 0x01;
const CR_ONE_SHOT: u8 = 0x08;
const CR_FORCE_LOAD: u8 = 0x10;

/// A 16-bit timer and its pipeline.
///
/// On each cycle, the count input `I` (start bit, or timer A underflow for
/// timer B in cascade) enters a pipeline:
/// - the counter decrements on cycle `t` if `I` was 1 on cycle `t - 2` (so
///   the timer starts 2 cycles after the start bit is written);
/// - it underflows on cycle `t` if it is 0 and `I` was 1 on cycle `t - 1`:
///   it is then reloaded with the latch in the same cycle (the value 0 is
///   never read in continuous mode), and the next cycle's decrement is
///   skipped;
/// - a forced load (CR bit 4, or high byte written while the timer is
///   stopped) happens 2 cycles after the write and also skips the next
///   decrement.
///
/// Measured: `cia_timers` program compared with VICE (decision 0009).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Timer {
    pub(crate) counter: u16,
    pub(crate) latch: u16,
    pub(crate) cr: u8,
    /// Count input of the last cycles: bit 0 = current cycle.
    pub(crate) inputs: u8,
    /// Cycles before a forced load (0: none).
    pub(crate) load_in: u8,
    /// Skip the next cycle's decrement (after a load).
    pub(crate) skip: bool,
}

impl Timer {
    fn new() -> Self {
        Self {
            counter: 0xffff,
            latch: 0xffff,
            cr: 0,
            inputs: 0,
            load_in: 0,
            skip: false,
        }
    }

    fn reload(&mut self) {
        self.counter = self.latch;
        self.skip = true;
    }

    /// One cycle; returns true on underflow.
    fn tick(&mut self, input: bool) -> bool {
        self.inputs = (self.inputs << 1) | input as u8;
        let skip = std::mem::take(&mut self.skip);
        let count = self.inputs & 0b100 != 0 && !skip;
        if count && self.counter != 0 {
            self.counter -= 1;
        }
        let mut underflow = false;
        if self.counter == 0 && self.inputs & 0b10 != 0 {
            underflow = true;
            self.reload();
            if self.cr & CR_ONE_SHOT != 0 {
                // One-shot: immediate stop, pipeline flushed.
                self.cr &= !CR_START;
                self.inputs = 0;
            }
        }
        if self.load_in > 0 {
            self.load_in -= 1;
            if self.load_in == 0 {
                self.reload();
            }
        }
        underflow
    }

    fn write_high(&mut self, value: u8) {
        self.latch = (self.latch & 0x00ff) | ((value as u16) << 8);
        // Timer stopped: writing the high byte loads the counter.
        if self.cr & CR_START == 0 {
            self.load_in = 2;
        }
    }

    fn write_cr(&mut self, value: u8) {
        if value & CR_FORCE_LOAD != 0 {
            self.load_in = 2;
        }
        self.cr = value & !CR_FORCE_LOAD;
    }
}

const ICR_ALARM: u8 = 0x04;
/// CRA bit 7: mains frequency on the TOD pin (1 = 50 Hz).
const CRA_TOD_50HZ: u8 = 0x80;
/// CRB bit 7: writes to the TOD set the alarm.
const CRB_ALARM: u8 = 0x80;

/// TOD clock: tenths, seconds, minutes, hours (BCD, bit 7 of the hours =
/// PM), counted from the mains pulses.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Tod {
    /// Tenths, seconds, minutes, hours.
    pub(crate) clock: [u8; 4],
    pub(crate) alarm: [u8; 4],
    /// Copy frozen by reading the hours, until the tenths are read.
    pub(crate) latch: Option<[u8; 4]>,
    /// Stopped by writing the hours, until the tenths are written.
    pub(crate) stopped: bool,
    /// Mains pulses since the last tenth.
    pub(crate) prescaler: u8,
}

/// BCD increment of a byte (units digit 0-9), back to 0 after `max`.
fn bcd_inc(v: u8, max: u8) -> (u8, bool) {
    if v == max {
        (0, true)
    } else if v & 0x0f == 9 {
        ((v & 0xf0) + 0x10, false)
    } else {
        ((v & 0xf0) | ((v + 1) & 0x0f), false)
    }
}

impl Tod {
    /// One tenth of a second.
    fn advance(&mut self) {
        let c = &mut self.clock;
        let (t, carry) = bcd_inc(c[0] & 0x0f, 0x09);
        c[0] = t;
        if !carry {
            return;
        }
        let (sec, carry) = bcd_inc(c[1] & 0x7f, 0x59);
        c[1] = sec;
        if !carry {
            return;
        }
        let (min, carry) = bcd_inc(c[2] & 0x7f, 0x59);
        c[2] = min;
        if !carry {
            return;
        }
        let pm = c[3] & 0x80;
        c[3] = match c[3] & 0x1f {
            // 11 h -> 12 h: AM/PM toggle.
            0x11 => 0x12 | (pm ^ 0x80),
            0x12 => 0x01 | pm,
            h => bcd_inc(h, 0x12).0 | pm,
        };
    }

    fn read(&self, reg: usize) -> u8 {
        self.latch.unwrap_or(self.clock)[reg]
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Cia {
    pub(crate) pra: u8,
    pub(crate) prb: u8,
    pub(crate) ddra: u8,
    pub(crate) ddrb: u8,
    pub(crate) a: Timer,
    pub(crate) b: Timer,
    /// Interrupt flags (bits 0-4).
    pub(crate) icr_flags: u8,
    pub(crate) icr_mask: u8,
    /// Interrupt output (bit 7 of the ICR), raised one cycle after the flag.
    pub(crate) irq_line: bool,
    pub(crate) irq_next: bool,
    /// Interrupt pin seen by the CPU: follows bit 7 one cycle later (measured:
    /// `cia_irq` program compared with VICE).
    pub(crate) irq_pin: bool,
    pub(crate) tod: Tod,
    /// Serial data register (read back as written) and, in free slots, the
    /// serial port output state (`SP_LEFT`, `SP_QUEUED`).
    pub(crate) other: [u8; 16],
    /// Levels forced from outside on the port A and B pins (keyboard,
    /// joysticks); a 0 bit pulls the pin to 0. $FF = nothing.
    pub pa_input: u8,
    pub pb_input: u8,
}

impl Default for Cia {
    fn default() -> Self {
        Self::new()
    }
}

impl Cia {
    pub fn new() -> Self {
        Self {
            pra: 0,
            prb: 0,
            ddra: 0,
            ddrb: 0,
            a: Timer::new(),
            b: Timer::new(),
            icr_flags: 0,
            icr_mask: 0,
            irq_line: false,
            irq_next: false,
            irq_pin: false,
            tod: Tod {
                clock: [0, 0, 0, 0x01],
                ..Tod::default()
            },
            other: [0; 16],
            pa_input: 0xff,
            pb_input: 0xff,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Interrupt line (IRQ for CIA 1, NMI for CIA 2).
    pub fn irq(&self) -> bool {
        self.irq_pin
    }

    /// Value on the port A pins (inputs pulled up to 1).
    pub fn port_a(&self) -> u8 {
        self.pra | !self.ddra
    }

    /// Value driven by the CIA on the port B pins (inputs pulled up to 1).
    pub fn port_b(&self) -> u8 {
        self.prb | !self.ddrb
    }

    pub fn timer_a(&self) -> u16 {
        self.a.counter
    }

    pub fn tick(&mut self) {
        self.irq_pin = self.irq_line;
        if self.irq_next {
            self.irq_line = true;
            self.irq_next = false;
        }
        // CRA bit 5: counting CNT pulses, never present here.
        let a_input = self.a.cr & CR_START != 0 && self.a.cr & 0x20 == 0;
        let a_underflow = self.a.tick(a_input);
        let b_running = self.b.cr & CR_START != 0;
        let b_input = b_running
            && match (self.b.cr >> 5) & 0x03 {
                0 => true, // system clock
                // Timer A underflows (bit 5: only if CNT is high, which it always
                // is here, the pin being pulled up).
                2 | 3 => a_underflow,
                _ => false, // CNT pulses: never present
            };
        let b_underflow = self.b.tick(b_input);
        if a_underflow {
            self.icr_flags |= ICR_TIMER_A;
        }
        self.shift_out(a_underflow);
        if b_underflow {
            self.icr_flags |= ICR_TIMER_B;
        }
        self.irq_next = !self.irq_line && self.icr_flags & self.icr_mask & 0x1f != 0;
    }

    /// Serial port output, one cycle: timer A underflows toggle CNT and
    /// clock the bits out; after the last one counted the "byte sent" flag
    /// rises, and a byte written meanwhile starts. Nothing is connected to
    /// SP and CNT: no bit is received (fast serial of a 1571).
    fn shift_out(&mut self, underflow: bool) {
        if self.other[SP_DONE] > 0 {
            self.other[SP_DONE] -= 1;
            if self.other[SP_DONE] == 0 {
                self.icr_flags |= ICR_SERIAL;
                if self.other[SP_QUEUED] != 0 {
                    self.other[SP_QUEUED] = 0;
                    self.start_byte();
                }
            }
        }
        if underflow
            && self.a.cr & CRA_SP_OUTPUT != 0
            && self.other[SP_LEFT] > 0
            && self.other[SP_GUARD] == 0
        {
            self.other[SP_LEFT] -= 1;
            if self.other[SP_LEFT] == 0 {
                self.other[SP_DONE] = SP_FLAG_DELAY;
            }
        }
        self.other[SP_GUARD] = self.other[SP_GUARD].saturating_sub(1);
    }

    /// A byte starts going out.
    fn start_byte(&mut self) {
        self.other[SP_LEFT] = SP_UNDERFLOWS;
        self.other[SP_GUARD] = SP_START_GUARD;
    }

    /// A byte is going out (counting underflows or about to raise the
    /// flag).
    fn shifting(&self) -> bool {
        self.other[SP_LEFT] > 0 || self.other[SP_DONE] > 0
    }

    /// Falling edge on the FLAG pin (CIA 1: cassette read; CIA 2: serial
    /// bus SRQ, unused): flag bit 4, an interrupt like the timers.
    pub fn flag(&mut self) {
        self.icr_flags |= ICR_FLAG;
    }

    /// One mains pulse on the TOD pin (50 per second in PAL, 60 in NTSC):
    /// one tenth every 5 pulses if CRA bit 7 says 50 Hz, every 6 otherwise
    /// (a wrong setting makes the clock run slow or fast).
    pub fn tod_pulse(&mut self) {
        if self.tod.stopped {
            return;
        }
        self.tod.prescaler += 1;
        let per_tenth = if self.a.cr & CRA_TOD_50HZ != 0 { 5 } else { 6 };
        if self.tod.prescaler >= per_tenth {
            self.tod.prescaler = 0;
            self.tod.advance();
            if self.tod.clock == self.tod.alarm {
                self.icr_flags |= ICR_ALARM;
            }
        }
    }

    /// Read without side effects (for the debugger).
    pub fn peek(&self, addr: u16) -> u8 {
        match addr & 0x0f {
            0x0 => self.port_a() & self.pa_input,
            0x1 => self.port_b() & self.pb_input,
            0x2 => self.ddra,
            0x3 => self.ddrb,
            0x4 => self.a.counter as u8,
            0x5 => (self.a.counter >> 8) as u8,
            0x6 => self.b.counter as u8,
            0x7 => (self.b.counter >> 8) as u8,
            0x8 => self.tod.read(0),
            0x9 => self.tod.read(1),
            0xa => self.tod.read(2),
            0xb => self.tod.read(3),
            0xd => self.icr_flags | if self.irq_line { 0x80 } else { 0 },
            0xe => self.a.cr,
            0xf => self.b.cr,
            r => self.other[r as usize],
        }
    }

    /// Read by the CPU: reading the ICR clears the flags and the interrupt
    /// output.
    pub fn read(&mut self, addr: u16) -> u8 {
        let v = self.peek(addr);
        match addr & 0x0f {
            // Reading the hours freezes the clock as read, reading the tenths releases it.
            0xb if self.tod.latch.is_none() => self.tod.latch = Some(self.tod.clock),
            0x8 => self.tod.latch = None,
            _ => {}
        }
        if addr & 0x0f == 0xd {
            self.icr_flags = 0;
            self.irq_line = false;
            self.irq_next = false;
            self.irq_pin = false;
        }
        v
    }

    pub fn write(&mut self, addr: u16, value: u8) {
        match addr & 0x0f {
            0x0 => self.pra = value,
            0x1 => self.prb = value,
            0x2 => self.ddra = value,
            0x3 => self.ddrb = value,
            0x4 => self.a.latch = (self.a.latch & 0xff00) | value as u16,
            0x5 => self.a.write_high(value),
            0x6 => self.b.latch = (self.b.latch & 0xff00) | value as u16,
            0x7 => self.b.write_high(value),
            0xd => {
                // Bit 7: 1 = set the mask bits, 0 = clear them.
                if value & 0x80 != 0 {
                    self.icr_mask |= value & 0x1f;
                } else {
                    self.icr_mask &= !(value & 0x1f);
                }
            }
            r @ 0x8..=0xb => {
                let reg = (r - 8) as usize;
                let value = value & [0x0f, 0x7f, 0x7f, 0x9f][reg];
                if self.b.cr & CRB_ALARM != 0 {
                    self.tod.alarm[reg] = value;
                } else {
                    // 6526 quirk: writing 12 h into the hours toggles AM/PM
                    // (checked against VICE, `cia_tod`).
                    let value = if reg == 3 && value & 0x1f == 0x12 {
                        value ^ 0x80
                    } else {
                        value
                    };
                    self.tod.clock[reg] = value;
                    match reg {
                        // Writing the hours stops the clock, writing the tenths
                        // restarts it.
                        3 => self.tod.stopped = true,
                        0 => {
                            self.tod.stopped = false;
                            self.tod.prescaler = 0;
                        }
                        _ => {}
                    }
                }
            }
            0xe => self.a.write_cr(value),
            0xf => self.b.write_cr(value),
            0xc => {
                self.other[SDR] = value;
                if self.a.cr & CRA_SP_OUTPUT != 0 {
                    if !self.shifting() {
                        self.start_byte();
                    } else {
                        self.other[SP_QUEUED] = 1;
                    }
                }
            }
            r => self.other[r as usize] = value,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cycles until `cond` is true (at most 100).
    fn ticks_until(cia: &mut Cia, cond: impl Fn(&Cia) -> bool) -> usize {
        for n in 1..=100 {
            cia.tick();
            if cond(cia) {
                return n;
            }
        }
        panic!("condition never true");
    }

    #[test]
    fn timer_a_continuous_irq() {
        let mut cia = Cia::new();
        cia.write(0xdc04, 0x09);
        cia.write(0xdc05, 0x00); // latch = 9
        cia.write(0xdc0e, CR_FORCE_LOAD);
        cia.tick();
        cia.tick();
        cia.write(0xdc0d, 0x81); // timer A IRQ enabled
        cia.write(0xdc0e, CR_START);
        // Counts down from the 3rd cycle, underflow on the 11th, interrupt
        // output one cycle later.
        assert_eq!(ticks_until(&mut cia, |c| c.peek(0xdc0d) & 1 != 0), 11);
        assert_eq!(cia.timer_a(), 9, "reloaded in the same cycle");
        assert_eq!(cia.peek(0xdc0d), 0x01);
        cia.tick();
        // Bit 7 one cycle after the flag, pin seen by the CPU one more cycle
        // later.
        assert_eq!(cia.peek(0xdc0d), 0x81);
        assert!(!cia.irq());
        cia.tick();
        assert!(cia.irq());
        assert_eq!(cia.read(0xdc0d), 0x81);
        // Reading the ICR acknowledges.
        assert!(!cia.irq());
        assert_eq!(cia.peek(0xdc0d), 0x00);
        // Period: latch + 1 cycles.
        assert_eq!(ticks_until(&mut cia, |c| c.irq()), 10);
    }

    #[test]
    fn one_shot_stops() {
        let mut cia = Cia::new();
        cia.write(0xdc04, 2);
        cia.write(0xdc05, 0);
        cia.tick();
        cia.tick();
        cia.write(0xdc0e, CR_START | CR_ONE_SHOT);
        assert_eq!(ticks_until(&mut cia, |c| c.peek(0xdc0e) & CR_START == 0), 4);
        assert_eq!(cia.peek(0xdc0d) & ICR_TIMER_A, ICR_TIMER_A);
        for _ in 0..10 {
            cia.tick();
        }
        assert_eq!(cia.timer_a(), 2, "stopped, latch reloaded");
    }

    #[test]
    fn timer_b_counts_timer_a_underflows() {
        let mut cia = Cia::new();
        cia.write(0xdc04, 1);
        cia.write(0xdc05, 0); // A: 2-cycle period
        cia.write(0xdc06, 3);
        cia.write(0xdc07, 0);
        cia.tick();
        cia.tick();
        cia.write(0xdc0f, CR_START | 0x40);
        cia.write(0xdc0e, CR_START);
        let mut a_underflows = 0;
        while cia.peek(0xdc0d) & ICR_TIMER_B == 0 {
            cia.tick();
            if cia.read(0xdc0d) & ICR_TIMER_A != 0 {
                a_underflows += 1;
            }
            assert!(a_underflows < 10);
            // Restores B's flag that the read cleared.
            if cia.b.counter == cia.b.latch && a_underflows > 3 {
                break;
            }
        }
        // B counts 3, 2, 1, 0 then restarts: 4 timer A underflows.
        assert_eq!(a_underflows, 4);
    }

    #[test]
    fn masked_flag_raises_irq_once_unmasked() {
        let mut cia = Cia::new();
        cia.write(0xdc04, 0);
        cia.write(0xdc05, 0);
        cia.write(0xdc0e, CR_START);
        for _ in 0..4 {
            cia.tick();
        }
        assert!(!cia.irq());
        assert_eq!(cia.peek(0xdc0d), ICR_TIMER_A);
        cia.write(0xdc0d, 0x81);
        // Flag already raised: bit 7 on the 2nd cycle, pin on the 3rd.
        assert_eq!(ticks_until(&mut cia, |c| c.irq()), 3);
        assert_eq!(cia.read(0xdc0d) & 0x80, 0x80);
        assert!(!cia.irq());
    }

    fn tenths(cia: &mut Cia, n: usize) {
        for _ in 0..n * 5 {
            cia.tod_pulse();
        }
    }

    #[test]
    fn tod_counts_latches_stops_and_alarms() {
        let mut cia = Cia::new();
        cia.write(0xdc0e, CRA_TOD_50HZ);
        for (r, v) in [(0xb, 0x11), (0xa, 0x59), (0x9, 0x59), (0x8, 0x09)] {
            cia.write(0xdc00 + r, v);
        }
        tenths(&mut cia, 1);
        let read = |c: &mut Cia| [0xb, 0xa, 0x9, 0x8].map(|r| c.read(0xdc00 + r));
        assert_eq!(read(&mut cia), [0x92, 0, 0, 0], "11 h -> 12 h PM");
        // Reading the hours freezes until the tenths.
        assert_eq!(cia.read(0xdc0b), 0x92);
        tenths(&mut cia, 3);
        assert_eq!(cia.read(0xdc08), 0x00);
        assert_eq!(cia.read(0xdc08), 0x03);
        // Writing the hours stops, the tenths restart; 12 toggles PM.
        cia.write(0xdc0b, 0x92);
        tenths(&mut cia, 4);
        assert_eq!(cia.peek(0xdc08), 0x03);
        assert_eq!(cia.peek(0xdc0b), 0x12);
        cia.write(0xdc08, 0x00);
        // Alarm at 12:00:00.2.
        cia.write(0xdc0f, CRB_ALARM);
        for (r, v) in [(0xb, 0x12), (0xa, 0), (0x9, 0), (0x8, 2)] {
            cia.write(0xdc00 + r, v);
        }
        cia.write(0xdc0f, 0);
        tenths(&mut cia, 1);
        assert_eq!(cia.peek(0xdc0d) & ICR_ALARM, 0);
        tenths(&mut cia, 1);
        assert_eq!(cia.peek(0xdc0d) & ICR_ALARM, ICR_ALARM);
        // At 60 Hz, 6 pulses per tenth.
        cia.write(0xdc0e, 0);
        for _ in 0..5 {
            cia.tod_pulse();
        }
        assert_eq!(cia.peek(0xdc08), 2);
        cia.tod_pulse();
        assert_eq!(cia.peek(0xdc08), 3);
    }

    #[test]
    fn ports_with_pullups() {
        let mut cia = Cia::new();
        assert_eq!(cia.peek(0xdc00), 0xff);
        cia.write(0xdc02, 0x03);
        cia.write(0xdc00, 0x00);
        assert_eq!(cia.port_a(), 0xfc);
        // No key pressed: port B reads $FF.
        cia.write(0xdc03, 0x00);
        assert_eq!(cia.peek(0xdc01), 0xff);
    }

    /// Cycles from the write of a byte to the SDR to its "byte sent" flag,
    /// timer A (latch `latch`) started `delay` cycles before the write, as
    /// measured in VICE with the `cia_sdr` program: 4 cycles after the 15th
    /// underflow, those of the write cycle and the next one not counted.
    #[test]
    fn serial_port_flag_follows_the_underflows_as_in_vice() {
        for (latch, delay, expected) in [
            (4, 5, 80),
            (4, 8, 77),
            (7, 5, 120),
            (7, 9, 124),
            (10, 5, 165),
            (10, 11, 170),
        ] {
            let mut cia = Cia::new();
            cia.write(0x4, latch);
            cia.write(0x5, 0);
            for _ in 0..5 {
                cia.tick();
            }
            cia.write(0xe, 0x41 | CR_FORCE_LOAD); // start, serial output
            for _ in 0..delay {
                cia.tick();
            }
            cia.write(0xc, 0x55);
            // Counted from the cycle of the write.
            let n = (0..400)
                .find(|_| {
                    cia.tick();
                    cia.icr_flags & ICR_SERIAL != 0
                })
                .unwrap();
            assert_eq!(n, expected, "latch {latch}, delay {delay}");
            assert_eq!(cia.peek(0xc), 0x55);
        }
    }
}
