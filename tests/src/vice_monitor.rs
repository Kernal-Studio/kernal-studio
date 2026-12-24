//! Client for the VICE binary monitor (`-binarymonitor` option), based on the
//! protocol documentation (VICE manual, "Binary Monitor"): single step,
//! registers, memory, breakpoints, reset.
//!
//! Request frame: STX ($02), API version ($02), body length (u32), request
//! ID (u32), command (u8), body. Response: STX, version, length (u32), type
//! (u8), error (u8), request ID (u32), body. Events (stopped, resumed,
//! registers) carry the ID $FFFFFFFF. Integers are little-endian.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

const STX: u8 = 0x02;
const API: u8 = 0x02;
const EVENT_ID: u32 = 0xffff_ffff;

const CMD_MEMORY_GET: u8 = 0x01;
const CMD_MEMORY_SET: u8 = 0x02;
const CMD_CHECKPOINT_SET: u8 = 0x12;
const CMD_CHECKPOINT_DELETE: u8 = 0x13;
const CMD_CONDITION_SET: u8 = 0x22;
const CMD_REGISTERS_GET: u8 = 0x31;
const CMD_REGISTERS_SET: u8 = 0x32;
const CMD_ADVANCE: u8 = 0x71;
const CMD_BANKS: u8 = 0x82;
const CMD_REGISTERS_AVAILABLE: u8 = 0x83;
const CMD_DISPLAY_GET: u8 = 0x84;
const CMD_DUMP: u8 = 0x41;
const CMD_UNDUMP: u8 = 0x42;
const CMD_EXIT: u8 = 0xaa;
const CMD_QUIT: u8 = 0xbb;
const CMD_RESET: u8 = 0xcc;

const EVENT_REGISTERS: u8 = 0x31;
const EVENT_JAM: u8 = 0x61;
const EVENT_STOPPED: u8 = 0x62;

/// CPU registers and beam position, as VICE reports them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Regs {
    pub pc: u16,
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub sp: u8,
    pub p: u8,
    /// 6510 port: direction ($00) and value read at $01.
    pub port_dir: u8,
    pub port: u8,
    /// Raster line and cycle within the line.
    pub line: u16,
    pub cycle: u16,
}

/// A response or an event.
#[derive(Debug, Clone)]
struct Frame {
    kind: u8,
    error: u8,
    id: u32,
    body: Vec<u8>,
}

pub struct Monitor {
    stream: TcpStream,
    next_id: u32,
    /// Register ID → name ("PC", "A", "LIN"…).
    names: HashMap<u8, String>,
    /// Last registers received as an event (sent at every stop).
    last_regs: Option<Regs>,
    /// The VICE CPU has jammed (JAM opcode).
    pub jammed: bool,
    ram_bank: u16,
    /// `xplus4` counts its lines from another place than the TED's
    /// vertical counter: (lines to take off, lines per frame).
    pub line_shift: Option<(u16, u16)>,
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

impl Monitor {
    /// Connects (retrying until `timeout`, while VICE starts up); connecting
    /// stops the machine.
    pub fn connect(addr: &str, timeout: Duration) -> Result<Self, String> {
        let start = Instant::now();
        let stream = loop {
            match TcpStream::connect(addr) {
                Ok(s) => break s,
                Err(e) if start.elapsed() > timeout => {
                    return Err(format!("connecting to the VICE monitor ({addr}): {e}"));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        };
        stream.set_nodelay(true).map_err(|e| e.to_string())?;
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .map_err(|e| e.to_string())?;
        let mut m = Self {
            stream,
            next_id: 0,
            names: HashMap::new(),
            last_regs: None,
            jammed: false,
            ram_bank: 0,
            line_shift: None,
        };
        m.load_names()?;
        m.ram_bank = m.bank_id("ram")?;
        Ok(m)
    }

    fn read_frame(&mut self) -> Result<Frame, String> {
        let mut hdr = [0u8; 12];
        self.stream
            .read_exact(&mut hdr)
            .map_err(|e| format!("reading from VICE: {e}"))?;
        if hdr[0] != STX {
            return Err(format!("invalid frame from VICE (byte {:02X})", hdr[0]));
        }
        let len = u32::from_le_bytes(hdr[2..6].try_into().unwrap()) as usize;
        let mut body = vec![0; len];
        self.stream
            .read_exact(&mut body)
            .map_err(|e| format!("reading from VICE: {e}"))?;
        let frame = Frame {
            kind: hdr[6],
            error: hdr[7],
            id: u32::from_le_bytes(hdr[8..12].try_into().unwrap()),
            body,
        };
        if frame.id == EVENT_ID {
            match frame.kind {
                EVENT_REGISTERS => self.last_regs = Some(self.parse_regs(&frame.body)),
                EVENT_JAM => self.jammed = true,
                _ => {}
            }
        }
        Ok(frame)
    }

    /// Sends a command and waits for its response (events received in the
    /// meantime are handled along the way).
    fn request(&mut self, cmd: u8, body: &[u8]) -> Result<Vec<u8>, String> {
        self.next_id = self.next_id.wrapping_add(1) & 0x7fff_ffff;
        let id = self.next_id;
        let mut out = Vec::with_capacity(11 + body.len());
        out.extend([STX, API]);
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(id.to_le_bytes());
        out.push(cmd);
        out.extend(body);
        self.stream
            .write_all(&out)
            .map_err(|e| format!("sending to VICE: {e}"))?;
        loop {
            let f = self.read_frame()?;
            if f.id == id {
                if f.error != 0 {
                    return Err(format!(
                        "VICE rejects command {cmd:02X} (error {:02X})",
                        f.error
                    ));
                }
                return Ok(f.body);
            }
        }
    }

    /// Waits for the stopped event; returns the PC.
    fn wait_stopped(&mut self) -> Result<u16, String> {
        loop {
            let f = self.read_frame()?;
            if f.id == EVENT_ID && matches!(f.kind, EVENT_STOPPED | EVENT_JAM) {
                return Ok(u16_at(&f.body, 0));
            }
        }
    }

    fn load_names(&mut self) -> Result<(), String> {
        let b = self.request(CMD_REGISTERS_AVAILABLE, &[0])?;
        let count = u16_at(&b, 0) as usize;
        let mut i = 2;
        for _ in 0..count {
            let size = b[i] as usize;
            let id = b[i + 1];
            let name_len = b[i + 3] as usize;
            let name = String::from_utf8_lossy(&b[i + 4..i + 4 + name_len]).into_owned();
            self.names.insert(id, name);
            i += size + 1;
        }
        Ok(())
    }

    fn bank_id(&mut self, wanted: &str) -> Result<u16, String> {
        let b = self.request(CMD_BANKS, &[])?;
        let count = u16_at(&b, 0) as usize;
        let mut i = 2;
        for _ in 0..count {
            let size = b[i] as usize;
            let id = u16_at(&b, i + 1);
            let name_len = b[i + 3] as usize;
            if &b[i + 4..i + 4 + name_len] == wanted.as_bytes() {
                return Ok(id);
            }
            i += size + 1;
        }
        Err(format!("bank \"{wanted}\" unknown to VICE"))
    }

    fn parse_regs(&self, b: &[u8]) -> Regs {
        let mut r = Regs::default();
        let count = u16_at(b, 0) as usize;
        let mut i = 2;
        for _ in 0..count {
            let size = b[i] as usize;
            let id = b[i + 1];
            let v = u16_at(b, i + 2);
            match self.names.get(&id).map(String::as_str) {
                Some("PC") => r.pc = v,
                Some("A") => r.a = v as u8,
                Some("X") => r.x = v as u8,
                Some("Y") => r.y = v as u8,
                Some("SP") => r.sp = v as u8,
                Some("FL") => r.p = v as u8,
                Some("00") => r.port_dir = v as u8,
                Some("01") => r.port = v as u8,
                Some("LIN") => {
                    r.line = match self.line_shift {
                        Some((shift, lines)) => (v + lines - shift) % lines,
                        None => v,
                    }
                }
                Some("CYC") => r.cycle = v,
                _ => {}
            }
            i += size + 1;
        }
        r
    }

    /// Registers of drive 8 (memspace 1; names as for the computer).
    pub fn drive_registers(&mut self) -> Result<Regs, String> {
        let b = self.request(CMD_REGISTERS_GET, &[1])?;
        Ok(self.parse_regs(&b))
    }

    /// Writes to the memory of drive 8 from `start`.
    pub fn set_drive_ram(&mut self, start: u16, data: &[u8]) -> Result<(), String> {
        let end = start.wrapping_add(data.len() as u16 - 1);
        let mut body = vec![0];
        body.extend(start.to_le_bytes());
        body.extend(end.to_le_bytes());
        body.push(1);
        body.extend(0u16.to_le_bytes());
        body.extend(data);
        self.request(CMD_MEMORY_SET, &body).map(|_| ())
    }

    /// Memory `start..=end` of drive 8, as its CPU sees it.
    pub fn drive_ram(&mut self, start: u16, end: u16) -> Result<Vec<u8>, String> {
        let mut body = vec![0];
        body.extend(start.to_le_bytes());
        body.extend(end.to_le_bytes());
        body.push(1);
        body.extend(0u16.to_le_bytes());
        let b = self.request(CMD_MEMORY_GET, &body)?;
        Ok(b[2..].to_vec())
    }

    pub fn registers(&mut self) -> Result<Regs, String> {
        let b = self.request(CMD_REGISTERS_GET, &[0])?;
        Ok(self.parse_regs(&b))
    }

    /// Runs one instruction; returns the registers at the next stop.
    pub fn step(&mut self) -> Result<Regs, String> {
        self.last_regs = None;
        self.request(CMD_ADVANCE, &[0, 1, 0])?;
        self.wait_stopped()?;
        match self.last_regs {
            Some(r) => Ok(r),
            None => self.registers(),
        }
    }

    /// Execution breakpoint at `addr` (removed once hit if `temporary`).
    pub fn break_at(&mut self, addr: u16, temporary: bool) -> Result<(), String> {
        let mut body = Vec::new();
        body.extend(addr.to_le_bytes());
        body.extend(addr.to_le_bytes());
        body.extend([1, 1, 4, temporary as u8, 0]);
        self.request(CMD_CHECKPOINT_SET, &body).map(|_| ())
    }

    /// Runs at full speed until the first instruction that starts on raster
    /// line `line`; returns the registers.
    pub fn run_until_line(&mut self, line: u16) -> Result<Regs, String> {
        let mut body = vec![0x00, 0x00, 0xff, 0xff];
        body.extend([1, 1, 4, 0, 0]);
        let reply = self.request(CMD_CHECKPOINT_SET, &body)?;
        let id = &reply[..4];
        let line = match self.line_shift {
            Some((shift, lines)) => (line + shift) % lines,
            None => line,
        };
        let condition = format!("RL == ${line:x}");
        let mut body = id.to_vec();
        body.push(condition.len() as u8);
        body.extend(condition.as_bytes());
        self.request(CMD_CONDITION_SET, &body)?;
        self.run_until_stop()?;
        self.request(CMD_CHECKPOINT_DELETE, id)?;
        self.registers()
    }

    /// VIC-II picture, as color indices (0 to 15): `width` × `height` pixels
    /// whose top left corner is `left` pixels left of and `top` lines above
    /// the 320 × 200 display area.
    pub fn display(
        &mut self,
        left: usize,
        top: usize,
        width: usize,
        height: usize,
    ) -> Result<Vec<u8>, String> {
        let b = self.request(CMD_DISPLAY_GET, &[1, 0])?;
        let at = |i: usize| u16_at(&b, i) as usize;
        let header = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
        // Full line, then position of the display area.
        let stride = at(4);
        let (x, y) = (at(8), at(10));
        if x < left || y < top {
            return Err(format!("VICE picture: display area at {x}, {y}"));
        }
        let pixels = &b[4 + header + 4..];
        if (y - top + height) * stride > pixels.len() {
            return Err(format!(
                "VICE picture: {} bytes for {height} lines from line {}",
                pixels.len(),
                y - top
            ));
        }
        let mut out = Vec::with_capacity(width * height);
        for row in y - top..y - top + height {
            out.extend_from_slice(&pixels[row * stride + x - left..][..width]);
        }
        Ok(out)
    }

    /// Whole picture VICE draws, as colour indices: (width, height,
    /// pixels). On `xplus4` it is the 384 × 288 (PAL) visible frame.
    pub fn display_whole(&mut self) -> Result<(usize, usize, Vec<u8>), String> {
        let b = self.request(CMD_DISPLAY_GET, &[1, 0])?;
        let at = |i: usize| u16_at(&b, i) as usize;
        let header = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
        let (width, height) = (at(4), at(6));
        // After the header, the buffer length, then the pixels; xplus4 sends
        // 4 bytes fewer than it announces: the last pixels stay 0.
        let mut pixels = b[4 + header + 4..].to_vec();
        if pixels.len() + 4 < width * height {
            return Err(format!("VICE picture: {} bytes", pixels.len()));
        }
        pixels.resize(width * height, 0);
        Ok((width, height, pixels[..width * height].to_vec()))
    }

    /// Resumes execution until the next stop; returns the PC.
    pub fn run_until_stop(&mut self) -> Result<u16, String> {
        self.request(CMD_EXIT, &[])?;
        self.wait_stopped()
    }

    /// Hardware (`hard`) or software reset. The machine resumes by itself:
    /// set a breakpoint first, then wait with [`Monitor::wait_stop`].
    pub fn reset(&mut self, hard: bool) -> Result<(), String> {
        self.request(CMD_RESET, &[hard as u8]).map(|_| ())
    }

    /// Waits for the next stop (machine already running); returns the PC.
    pub fn wait_stop(&mut self) -> Result<u16, String> {
        self.wait_stopped()
    }

    /// RAM `start..=end` (without side effects, whatever the memory
    /// configuration).
    pub fn ram(&mut self, start: u16, end: u16) -> Result<Vec<u8>, String> {
        let mut body = vec![0];
        body.extend(start.to_le_bytes());
        body.extend(end.to_le_bytes());
        body.push(0);
        body.extend(self.ram_bank.to_le_bytes());
        let b = self.request(CMD_MEMORY_GET, &body)?;
        Ok(b[2..].to_vec())
    }

    /// Bytes `start..=end` of a VICE bank ("io", "ram1"...), without side
    /// effects.
    pub fn bank(&mut self, name: &str, start: u16, end: u16) -> Result<Vec<u8>, String> {
        let id = self.bank_id(name)?;
        let mut body = vec![0];
        body.extend(start.to_le_bytes());
        body.extend(end.to_le_bytes());
        body.push(0);
        body.extend(id.to_le_bytes());
        let b = self.request(CMD_MEMORY_GET, &body)?;
        Ok(b[2..].to_vec())
    }

    /// Writes to RAM from `start`.
    pub fn set_ram(&mut self, start: u16, data: &[u8]) -> Result<(), String> {
        if data.is_empty() {
            return Ok(());
        }
        let end = start.wrapping_add(data.len() as u16 - 1);
        let mut body = vec![0];
        body.extend(start.to_le_bytes());
        body.extend(end.to_le_bytes());
        body.push(0);
        body.extend(self.ram_bank.to_le_bytes());
        body.extend(data);
        self.request(CMD_MEMORY_SET, &body).map(|_| ())
    }

    pub fn set_pc(&mut self, pc: u16) -> Result<(), String> {
        let id = self
            .names
            .iter()
            .find(|(_, n)| n.as_str() == "PC")
            .map(|(&id, _)| id)
            .ok_or("PC register unknown to VICE")?;
        let mut body = vec![0];
        body.extend(1u16.to_le_bytes());
        body.extend([3, id]);
        body.extend(pc.to_le_bytes());
        self.request(CMD_REGISTERS_SET, &body).map(|_| ())
    }

    /// Writes a VICE snapshot (`.vsf`) of the machine to `path`.
    pub fn dump(&mut self, path: &std::path::Path) -> Result<(), String> {
        let name = path.to_string_lossy();
        let mut body = vec![0, 0, name.len() as u8];
        body.extend(name.as_bytes());
        self.request(CMD_DUMP, &body).map(|_| ())
    }

    /// Loads a VICE snapshot; the machine stays stopped.
    pub fn undump(&mut self, path: &std::path::Path) -> Result<(), String> {
        let name = path.to_string_lossy();
        let mut body = vec![name.len() as u8];
        body.extend(name.as_bytes());
        self.request(CMD_UNDUMP, &body).map(|_| ())
    }

    /// Quits VICE.
    pub fn quit(mut self) {
        let _ = self.request(CMD_QUIT, &[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn reply(s: &mut TcpStream, kind: u8, id: u32, body: &[u8]) {
        let mut out = vec![STX, API];
        out.extend((body.len() as u32).to_le_bytes());
        out.extend([kind, 0]);
        out.extend(id.to_le_bytes());
        out.extend(body);
        s.write_all(&out).unwrap();
    }

    fn read_request(s: &mut TcpStream) -> (u32, u8, Vec<u8>) {
        let mut hdr = [0u8; 11];
        s.read_exact(&mut hdr).unwrap();
        assert_eq!(&hdr[..2], &[STX, API]);
        let len = u32::from_le_bytes(hdr[2..6].try_into().unwrap()) as usize;
        let mut body = vec![0; len];
        s.read_exact(&mut body).unwrap();
        (
            u32::from_le_bytes(hdr[6..10].try_into().unwrap()),
            hdr[10],
            body,
        )
    }

    /// Fake VICE: available registers, banks, then one step.
    #[test]
    fn step_reads_registers_from_the_stop_event() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let (id, cmd, _) = read_request(&mut s);
            assert_eq!(cmd, CMD_REGISTERS_AVAILABLE);
            let mut b = 2u16.to_le_bytes().to_vec();
            b.extend([5, 3, 16, 2, b'P', b'C']);
            b.extend([6, 53, 16, 3, b'L', b'I', b'N']);
            reply(&mut s, cmd, id, &b);
            let (id, cmd, _) = read_request(&mut s);
            assert_eq!(cmd, CMD_BANKS);
            let mut b = 2u16.to_le_bytes().to_vec();
            b.extend([5, 0, 0, 2, b'c', b'p']);
            b.extend([6, 1, 0, 3, b'r', b'a', b'm']);
            reply(&mut s, cmd, id, &b);
            let (id, cmd, body) = read_request(&mut s);
            assert_eq!((cmd, body), (CMD_ADVANCE, vec![0, 1, 0]));
            reply(&mut s, cmd, id, &[]);
            let mut regs = 2u16.to_le_bytes().to_vec();
            regs.extend([3, 3, 0xe2, 0xfc, 3, 53, 0x2a, 0x01]);
            reply(&mut s, EVENT_REGISTERS, EVENT_ID, &regs);
            reply(&mut s, EVENT_STOPPED, EVENT_ID, &[0xe2, 0xfc]);
            let (id, cmd, body) = read_request(&mut s);
            assert_eq!(cmd, CMD_MEMORY_GET);
            assert_eq!(body, vec![0, 0x00, 0x04, 0x01, 0x04, 0, 1, 0]);
            reply(&mut s, cmd, id, &[2, 0, 0x20, 0x21]);
        });
        let mut m = Monitor::connect(&addr, Duration::from_secs(5)).unwrap();
        assert_eq!(m.ram_bank, 1);
        let r = m.step().unwrap();
        assert_eq!((r.pc, r.line), (0xfce2, 0x12a));
        assert_eq!(m.ram(0x0400, 0x0401).unwrap(), vec![0x20, 0x21]);
        server.join().unwrap();
    }
}
