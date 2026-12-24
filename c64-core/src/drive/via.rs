//! VIA 6522: two ports with handshake lines, two timers, interrupts.
//!
//! What the 1541 uses: ports A and B, CA1 (ATN, byte ready), CA2 and CB2
//! as outputs (byte ready to the SO pin, read or write), timer 1 (job loop
//! interrupt), timer 2 (one-shot), port A latching on CA1. The shift
//! register only keeps its value; timer 2 does not count PB6 pulses.
//!
//! Source: Rockwell R6522 and MOS 6522 data sheets.

/// Bits of the interrupt flag and enable registers.
const IRQ_CA2: u8 = 0x01;
const IRQ_CA1: u8 = 0x02;
const IRQ_CB2: u8 = 0x08;
const IRQ_CB1: u8 = 0x10;
const IRQ_T2: u8 = 0x20;
const IRQ_T1: u8 = 0x40;

/// ACR: latch port A on CA1, timer 1 free-running.
const ACR_LATCH_A: u8 = 0x01;
const ACR_T1_FREE_RUN: u8 = 0x40;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Via {
    ora: u8,
    orb: u8,
    ddra: u8,
    ddrb: u8,
    t1_counter: u16,
    t1_latch: u16,
    /// Timer 1 interrupt not given yet since it was started (one-shot).
    t1_armed: bool,
    /// The counter shows $FFFF for one cycle before taking the latch
    /// (free-running mode): the period is the latch + 2 cycles.
    t1_reload: bool,
    t2_counter: u16,
    t2_latch_low: u8,
    t2_armed: bool,
    sr: u8,
    acr: u8,
    pcr: u8,
    ifr: u8,
    ier: u8,
    /// Port A as latched by the last active edge of CA1.
    ira_latch: u8,
    ca1: bool,
    /// Levels on the input pins (1 = high); output pins ignore them.
    pub pa_input: u8,
    pub pb_input: u8,
}

impl Default for Via {
    fn default() -> Self {
        Self::new()
    }
}

impl Via {
    pub fn new() -> Self {
        Self {
            ora: 0,
            orb: 0,
            ddra: 0,
            ddrb: 0,
            t1_counter: 0xffff,
            t1_latch: 0xffff,
            t1_armed: false,
            t1_reload: false,
            t2_counter: 0xffff,
            t2_latch_low: 0xff,
            t2_armed: false,
            sr: 0,
            acr: 0,
            pcr: 0,
            ifr: 0,
            ier: 0,
            ira_latch: 0xff,
            ca1: false,
            pa_input: 0xff,
            pb_input: 0xff,
        }
    }

    /// Reset line: registers cleared, timers and shift register keep
    /// counting from their values (as on the chip).
    pub fn reset(&mut self) {
        self.ora = 0;
        self.orb = 0;
        self.ddra = 0;
        self.ddrb = 0;
        self.acr = 0;
        self.pcr = 0;
        self.ifr = 0;
        self.ier = 0;
        self.t1_armed = false;
        self.t2_armed = false;
    }

    pub fn irq(&self) -> bool {
        self.ifr & self.ier & 0x7f != 0
    }

    /// Port B pins as driven by the chip (an input pin reads 1).
    pub fn port_b(&self) -> u8 {
        self.orb | !self.ddrb
    }

    /// Port A pins as driven by the chip (an input pin reads 1).
    pub fn port_a(&self) -> u8 {
        self.ora | !self.ddra
    }

    /// Level of CA2 when it is an output (manual low: 110); high otherwise.
    pub fn ca2_high(&self) -> bool {
        (self.pcr >> 1) & 0x07 != 0b110
    }

    /// Level of CB2 when it is an output (manual low: 110); high otherwise.
    pub fn cb2_high(&self) -> bool {
        (self.pcr >> 5) & 0x07 != 0b110
    }

    /// New level of CA1; the active edge (PCR bit 0: 1 = rising) sets the
    /// flag and latches port A.
    pub fn set_ca1(&mut self, level: bool) {
        let rising = self.pcr & 0x01 != 0;
        if level != self.ca1 && level == rising {
            self.ca1_edge();
        }
        self.ca1 = level;
    }

    /// Active edge of CA1, whatever its polarity (byte ready pulse).
    pub fn ca1_edge(&mut self) {
        self.ifr |= IRQ_CA1;
        if self.acr & ACR_LATCH_A != 0 {
            self.ira_latch = self.pa_input;
        }
    }

    /// One clock cycle.
    pub fn tick(&mut self) {
        if self.t1_reload {
            self.t1_reload = false;
            self.t1_counter = self.t1_latch;
        } else {
            self.t1_counter = self.t1_counter.wrapping_sub(1);
            if self.t1_counter == 0xffff {
                let free_run = self.acr & ACR_T1_FREE_RUN != 0;
                if self.t1_armed || free_run {
                    self.ifr |= IRQ_T1;
                    self.t1_armed = free_run;
                }
                // The counter also reloads in one-shot mode, without interrupt.
                self.t1_reload = true;
            }
        }
        self.t2_counter = self.t2_counter.wrapping_sub(1);
        if self.t2_counter == 0xffff && self.t2_armed {
            self.ifr |= IRQ_T2;
            self.t2_armed = false;
        }
    }

    fn read_a(&self) -> u8 {
        let pins = if self.acr & ACR_LATCH_A != 0 {
            self.ira_latch
        } else {
            self.pa_input
        };
        (self.ora & self.ddra) | (pins & !self.ddra)
    }

    /// Read without side effects (debugger).
    pub fn peek(&self, reg: u16) -> u8 {
        match reg & 0x0f {
            0x0 => (self.orb & self.ddrb) | (self.pb_input & !self.ddrb),
            0x1 | 0xf => self.read_a(),
            0x2 => self.ddrb,
            0x3 => self.ddra,
            0x4 => self.t1_counter as u8,
            0x5 => (self.t1_counter >> 8) as u8,
            0x6 => self.t1_latch as u8,
            0x7 => (self.t1_latch >> 8) as u8,
            0x8 => self.t2_counter as u8,
            0x9 => (self.t2_counter >> 8) as u8,
            0xa => self.sr,
            0xb => self.acr,
            0xc => self.pcr,
            0xd => self.ifr | if self.irq() { 0x80 } else { 0 },
            _ => self.ier | 0x80,
        }
    }

    /// CA2 and CB2 flags are cleared by port accesses unless their line is
    /// an independent interrupt input (PCR x01).
    fn clear_port_flags(&mut self, port_a: bool) {
        let (c1, c2, mode) = if port_a {
            (IRQ_CA1, IRQ_CA2, (self.pcr >> 1) & 0x05)
        } else {
            (IRQ_CB1, IRQ_CB2, (self.pcr >> 5) & 0x05)
        };
        self.ifr &= !c1;
        if mode != 0b001 {
            self.ifr &= !c2;
        }
    }

    pub fn read(&mut self, reg: u16) -> u8 {
        let v = self.peek(reg);
        match reg & 0x0f {
            0x0 => self.clear_port_flags(false),
            0x1 => self.clear_port_flags(true),
            0x4 => self.ifr &= !IRQ_T1,
            0x8 => self.ifr &= !IRQ_T2,
            _ => {}
        }
        v
    }

    pub fn write(&mut self, reg: u16, value: u8) {
        match reg & 0x0f {
            0x0 => {
                self.orb = value;
                self.clear_port_flags(false);
            }
            0x1 => {
                self.ora = value;
                self.clear_port_flags(true);
            }
            0xf => self.ora = value,
            0x2 => self.ddrb = value,
            0x3 => self.ddra = value,
            0x4 | 0x6 => self.t1_latch = (self.t1_latch & 0xff00) | u16::from(value),
            0x5 => {
                self.t1_latch = (self.t1_latch & 0x00ff) | (u16::from(value) << 8);
                self.t1_counter = self.t1_latch;
                self.t1_reload = false;
                self.t1_armed = true;
                self.ifr &= !IRQ_T1;
            }
            0x7 => {
                self.t1_latch = (self.t1_latch & 0x00ff) | (u16::from(value) << 8);
                self.ifr &= !IRQ_T1;
            }
            0x8 => self.t2_latch_low = value,
            0x9 => {
                self.t2_counter = u16::from(self.t2_latch_low) | (u16::from(value) << 8);
                self.t2_armed = true;
                self.ifr &= !IRQ_T2;
            }
            0xa => self.sr = value,
            0xb => self.acr = value,
            0xc => self.pcr = value,
            0xd => self.ifr &= !value,
            _ => {
                if value & 0x80 != 0 {
                    self.ier |= value & 0x7f;
                } else {
                    self.ier &= !value;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticks_until(via: &mut Via, cond: impl Fn(&Via) -> bool) -> usize {
        for n in 1..100_000 {
            via.tick();
            if cond(via) {
                return n;
            }
        }
        panic!("never");
    }

    #[test]
    fn timer_1_free_running_period_is_latch_plus_two() {
        let mut via = Via::new();
        via.write(0xb, ACR_T1_FREE_RUN);
        via.write(0xe, 0x80 | IRQ_T1);
        via.write(0x4, 10);
        via.write(0x5, 0);
        assert_eq!(ticks_until(&mut via, Via::irq), 11);
        via.read(0x4);
        assert!(!via.irq());
        assert_eq!(ticks_until(&mut via, Via::irq), 12);
    }

    #[test]
    fn timer_1_one_shot_interrupts_once() {
        let mut via = Via::new();
        via.write(0xe, 0x80 | IRQ_T1);
        via.write(0x4, 5);
        via.write(0x5, 0);
        assert_eq!(ticks_until(&mut via, Via::irq), 6);
        via.write(0xd, IRQ_T1);
        for _ in 0..100 {
            via.tick();
        }
        assert!(!via.irq());
    }

    #[test]
    fn timer_2_one_shot() {
        let mut via = Via::new();
        via.write(0xe, 0x80 | IRQ_T2);
        via.write(0x8, 3);
        via.write(0x9, 0);
        assert_eq!(ticks_until(&mut via, Via::irq), 4);
        assert_eq!(via.read(0x8), 0xff);
        assert!(!via.irq());
    }

    #[test]
    fn ports_and_ca1_latch() {
        let mut via = Via::new();
        via.write(0x2, 0x0f);
        via.write(0x0, 0xa5);
        via.pb_input = 0x3c;
        assert_eq!(via.read(0x0), 0x35);
        via.write(0xb, ACR_LATCH_A);
        via.write(0xc, 0x01); // CA1 rising edge
        via.write(0xe, 0x80 | IRQ_CA1);
        via.pa_input = 0x42;
        via.set_ca1(true);
        via.pa_input = 0x00;
        assert!(via.irq());
        assert_eq!(via.read(0x1), 0x42);
        assert!(!via.irq());
        via.set_ca1(false);
        assert!(!via.irq(), "falling edge ignored");
    }

    #[test]
    fn control_lines() {
        let mut via = Via::new();
        via.write(0xc, 0xee);
        assert!(via.ca2_high() && via.cb2_high());
        via.write(0xc, 0xcc);
        assert!(!via.ca2_high() && !via.cb2_high());
    }
}
