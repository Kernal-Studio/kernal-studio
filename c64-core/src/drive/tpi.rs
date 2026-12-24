//! 6523 / 6525 TPI in port mode, as the 1551 and its interface cartridge
//! use them: three 8-bit ports with their direction registers (the 6525's
//! control and interrupt registers are only kept, the 1551 never sets them).

/// Registers: 0-2 ports A, B, C; 3-5 their directions (1 = output).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Tpi {
    pub out: [u8; 3],
    pub ddr: [u8; 3],
    others: [u8; 2],
}

impl Tpi {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Levels the chip puts on the pins of port `port` (0-2): its outputs,
    /// and 1 where pins are inputs (pulled up).
    pub fn drive(&self, port: usize) -> u8 {
        self.out[port] | !self.ddr[port]
    }

    /// Register `reg` read with `pins` the levels on the three ports.
    pub fn read(&self, reg: u8, pins: [u8; 3]) -> u8 {
        match reg & 7 {
            r @ 0..=2 => {
                let p = usize::from(r);
                (self.out[p] & self.ddr[p]) | (pins[p] & !self.ddr[p])
            }
            r @ 3..=5 => self.ddr[usize::from(r - 3)],
            r => self.others[usize::from(r - 6)],
        }
    }

    pub fn write(&mut self, reg: u8, value: u8) {
        match reg & 7 {
            r @ 0..=2 => self.out[usize::from(r)] = value,
            r @ 3..=5 => self.ddr[usize::from(r - 3)] = value,
            r => self.others[usize::from(r - 6)] = value,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outputs_read_back_inputs_read_the_pins() {
        let mut tpi = Tpi::default();
        assert_eq!(tpi.drive(0), 0xff, "inputs float high");
        tpi.write(3, 0x0f);
        tpi.write(0, 0x5a);
        assert_eq!(tpi.drive(0), 0xfa);
        assert_eq!(tpi.read(0, [0x00, 0, 0]), 0x0a);
        assert_eq!(tpi.read(3, [0; 3]), 0x0f);
        assert_eq!(tpi.read(8 + 3, [0; 3]), 0x0f, "8 registers repeated");
    }
}
