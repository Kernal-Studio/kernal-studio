//! Processor address bus.
//!
//! Each call to `read` or `write` is exactly one 6510 clock cycle: the CPU
//! performs all of its accesses, including the "dummy" reads and writes of
//! the real processor. A `Bus` implementation can therefore advance the
//! other chips (VIC-II, CIA) by one cycle on each access.

pub trait Bus {
    /// Read by the CPU (one cycle).
    fn read(&mut self, addr: u16) -> u8;
    /// Write by the CPU (one cycle).
    fn write(&mut self, addr: u16, value: u8);
    /// Read without side effects or cycle, for the debugger and the interface.
    fn peek(&self, addr: u16) -> u8;
}

/// 64 KB of flat RAM, without banking. Used by the CPU tests (Dormann, etc.).
pub struct FlatRam {
    pub mem: Box<[u8; 0x10000]>,
    /// Access log, if enabled: (address, value, write?).
    pub log: Option<Vec<(u16, u8, bool)>>,
}

impl Default for FlatRam {
    fn default() -> Self {
        Self::new()
    }
}

impl FlatRam {
    pub fn new() -> Self {
        Self {
            mem: Box::new([0; 0x10000]),
            log: None,
        }
    }

    /// Copies `data` starting at `addr` (wrapping around at $FFFF).
    pub fn load(&mut self, addr: u16, data: &[u8]) {
        for (i, b) in data.iter().enumerate() {
            self.mem[addr.wrapping_add(i as u16) as usize] = *b;
        }
    }
}

impl Bus for FlatRam {
    fn read(&mut self, addr: u16) -> u8 {
        let v = self.mem[addr as usize];
        if let Some(log) = &mut self.log {
            log.push((addr, v, false));
        }
        v
    }

    fn write(&mut self, addr: u16, value: u8) {
        if let Some(log) = &mut self.log {
            log.push((addr, value, true));
        }
        self.mem[addr as usize] = value;
    }

    fn peek(&self, addr: u16) -> u8 {
        self.mem[addr as usize]
    }
}
