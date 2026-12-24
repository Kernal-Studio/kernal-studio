//! 6551 ACIA of the Plus/4 (serial port, $FD00-$FD03, repeated up to
//! $FD0F), with nothing connected to it (decision 0022).
//!
//! The registers read and write as the chip's: received data, status,
//! command and control. Without a cable the DSR and DCD inputs are high
//! (status bits 6 and 5) and so is CTS, which stops the transmitter: a byte
//! written to the data register never goes, and the "transmit register
//! empty" bit (4) stays at 0. Nothing is ever received. Measured in VICE
//! `xplus4` with `ted_acia.asm`.

use serde::{Deserialize, Serialize};

/// Status bits.
const TRANSMIT_EMPTY: u8 = 0x10;
const DCD_HIGH: u8 = 0x20;
const DSR_HIGH: u8 = 0x40;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Acia {
    received: u8,
    status: u8,
    command: u8,
    control: u8,
}

impl Default for Acia {
    fn default() -> Self {
        Self {
            received: 0,
            status: TRANSMIT_EMPTY | DCD_HIGH | DSR_HIGH,
            command: 0,
            control: 0,
        }
    }
}

impl Acia {
    /// Hardware reset (the machine's reset line).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Register `reg` (0-3); no read has a side effect while nothing is
    /// connected.
    pub fn read(&self, reg: u8) -> u8 {
        match reg & 3 {
            0 => self.received,
            1 => self.status,
            2 => self.command,
            _ => self.control,
        }
    }

    pub fn write(&mut self, reg: u8, value: u8) {
        match reg & 3 {
            // CTS high: the byte waits in the register for ever.
            0 => self.status &= !TRANSMIT_EMPTY,
            // Programmed reset: the parity and echo bits of the command
            // register stay, the others go to 0.
            1 => self.command &= 0xe0,
            2 => self.command = value,
            _ => self.control = value,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_as_xplus4_shows_them() {
        // The reads of `ted_acia.asm` in VICE.
        let mut acia = Acia::default();
        let all = |a: &Acia| [a.read(0), a.read(1), a.read(2), a.read(3)];
        assert_eq!(all(&acia), [0x00, 0x70, 0x00, 0x00]);
        acia.write(3, 0x16);
        acia.write(2, 0x0b);
        assert_eq!(all(&acia), [0x00, 0x70, 0x0b, 0x16]);
        acia.write(2, 0xff);
        acia.write(1, 0xff);
        assert_eq!(all(&acia), [0x00, 0x70, 0xe0, 0x16]);
        acia.write(2, 0x0b);
        acia.write(0, 0x41);
        assert_eq!(all(&acia), [0x00, 0x60, 0x0b, 0x16]);
        assert_eq!(acia.read(5), acia.read(1), "repeated every 4 bytes");
        acia.reset();
        assert_eq!(all(&acia), [0x00, 0x70, 0x00, 0x00]);
    }
}
