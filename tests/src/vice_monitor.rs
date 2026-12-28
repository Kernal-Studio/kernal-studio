//! Client for the VICE binary monitor (`-binarymonitor` option), based on the
//! protocol documentation (VICE manual, "Binary Monitor"): single step,
//! registers, memory, breakpoints, reset.
//!
//! Request frame: STX ($02), API version ($02), body length (u32), request
//! ID (u32), command (u8), body. Response: STX, version, length (u32), type
//! (u8), error (u8), request ID (u32), body. Events (stopped, resumed,
//! registers) carry the ID $FFFFFFFF. Integers are little-endian.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const STX: u8 = 0x02;
const API: u8 = 0x02;
const EVENT_ID: u32 = 0xffff_ffff;

const CMD_MEMORY_GET: u8 = 0x01;
const CMD_MEMORY_SET: u8 = 0x02;
const CMD_CHECKPOINT_SET: u8 = 0x12;
const CMD_CHECKPOINT_DELETE: u8 = 0x13;
const CMD_CHECKPOINT_TOGGLE: u8 = 0x15;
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

/// Monitor commands VICE runs when it starts: checkpoint 1 does not stop the
/// machine, it prints the registers before each instruction. Off until
/// [`Monitor::run_steps`] needs it.
const TRACE_COMMANDS: &str = "trace exec 0000 ffff\ncommand 1 \"r\"\ndisable 1\n";
const TRACE_CHECKPOINT: u32 = 1;

/// Most instructions of one [`Monitor::run_steps`] (the count of the command
/// is 16 bits).
pub const MAX_STEPS: u64 = 10_000;

pub struct Monitor {
    stream: TcpStream,
    /// The same connection, read through a buffer: the frames are tiny.
    input: BufReader<TcpStream>,
    /// Registers VICE prints for each instruction (see [`launch`]).
    printed: Option<mpsc::Receiver<Regs>>,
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

/// Starts `command` (an emulator of VICE, with the options of its machine)
/// without a window, its text monitor on its standard output and its binary
/// monitor on a free port, and connects to it. The process is killed if
/// that fails.
pub fn launch(command: &Command) -> Result<(Child, Monitor), String> {
    launch_with(command, TRACE_COMMANDS)
}

/// [`launch`], with other commands for the text monitor when VICE starts:
/// [`Monitor::run_steps`] cannot be used then. A single checkpoint: with two
/// of them, VICE misses the breakpoint set for a reset.
pub fn launch_with(command: &Command, monitor_commands: &str) -> Result<(Child, Monitor), String> {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .map_err(|e| format!("free TCP port: {e}"))?;
    let addr = format!("127.0.0.1:{port}");
    let dir = crate::workspace_root().join("target").join("traces");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let commands = dir.join(format!("vice-commands-{port}.txt"));
    std::fs::write(&commands, monitor_commands)
        .map_err(|e| format!("{}: {e}", commands.display()))?;
    // `stdbuf` (then replaced by VICE): each line comes out at once, else the
    // last ones would stay in VICE at a stop.
    let started = Command::new("stdbuf")
        .arg("-oL")
        .arg(command.get_program())
        .args(command.get_args())
        .args(["-nativemonitor", "-moncommands"])
        .arg(&commands)
        .args(["-binarymonitor", "-binarymonitoraddress"])
        .arg(format!("ip4://{addr}"))
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("starting {}: {e}", command.get_program().display()));
    let connected = started.and_then(|mut child| {
        let (send, printed) = mpsc::channel();
        let output = child.stdout.take().expect("piped");
        std::thread::spawn(move || read_printed(output, &send));
        match Monitor::connect(&addr, Duration::from_secs(20)) {
            Ok(mut monitor) => {
                monitor.printed = Some(printed);
                Ok((child, monitor))
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(e)
            }
        }
    });
    // Read before the monitor answers.
    let _ = std::fs::remove_file(&commands);
    connected
}

/// Sends the registers printed by the text monitor, up to the end of VICE.
fn read_printed(output: impl Read, send: &mpsc::Sender<Regs>) {
    let mut output = BufReader::with_capacity(1 << 16, output);
    let mut line = Vec::new();
    while matches!(output.read_until(b'\n', &mut line), Ok(n) if n > 0) {
        if let Some(regs) = printed_regs(&line)
            && send.send(regs).is_err()
        {
            // Nobody listens any more, but VICE must not block.
            let _ = std::io::copy(&mut output, &mut std::io::sink());
            return;
        }
        line.clear();
    }
}

/// The registers in a line of the `r` command:
/// `.;fd77 55 00 a7 fd 2f 37 00100111 000 008      39320` (PC, A, X, Y, SP,
/// $00, $01, flags, line, cycle, clock).
fn printed_regs(line: &[u8]) -> Option<Regs> {
    let line = std::str::from_utf8(line).ok()?.strip_prefix(".;")?;
    let mut fields = line.split_ascii_whitespace();
    let mut number = |radix| u16::from_str_radix(fields.next()?, radix).ok();
    Some(Regs {
        pc: number(16)?,
        a: number(16)? as u8,
        x: number(16)? as u8,
        y: number(16)? as u8,
        sp: number(16)? as u8,
        port_dir: number(16)? as u8,
        port: number(16)? as u8,
        p: number(2)? as u8,
        line: number(10)?,
        cycle: number(10)?,
    })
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
        let input = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
        let mut m = Self {
            stream,
            input,
            printed: None,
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
        self.input
            .read_exact(&mut hdr)
            .map_err(|e| format!("reading from VICE: {e}"))?;
        if hdr[0] != STX {
            return Err(format!("invalid frame from VICE (byte {:02X})", hdr[0]));
        }
        let len = u32::from_le_bytes(hdr[2..6].try_into().unwrap()) as usize;
        let mut body = vec![0; len];
        self.input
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
                Some("LIN") => r.line = self.shifted_line(v),
                Some("CYC") => r.cycle = v,
                _ => {}
            }
            i += size + 1;
        }
        r
    }

    /// Raster line of the machine for a line as VICE counts them.
    fn shifted_line(&self, line: u16) -> u16 {
        match self.line_shift {
            Some((shift, lines)) => (line + lines - shift) % lines,
            None => line,
        }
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

    /// Runs `count` instructions (at most [`MAX_STEPS`]), like as many
    /// [`Monitor::step`]; returns the registers after each of them, fewer if
    /// the CPU jams. VICE does not stop in between, as stops are what takes
    /// the time: it prints the registers before each instruction, and those
    /// after the last one come with the stop. Only after [`launch`].
    pub fn run_steps(&mut self, count: u64) -> Result<Vec<Regs>, String> {
        assert!((1..=MAX_STEPS).contains(&count));
        if count == 1 {
            // Nothing to print but the starting point, which would be left
            // for the next call to read.
            return Ok(vec![self.step()?]);
        }
        let start = self.registers()?;
        self.toggle_checkpoint(TRACE_CHECKPOINT, true)?;
        self.last_regs = None;
        let [low, high] = (count as u16).to_le_bytes();
        self.request(CMD_ADVANCE, &[0, low, high])?;
        self.wait_stopped()?;
        let end = match self.last_regs {
            Some(r) => r,
            None => self.registers()?,
        };
        self.toggle_checkpoint(TRACE_CHECKPOINT, false)?;
        let mut steps = Vec::with_capacity(count as usize);
        while self.jammed || steps.len() + 1 < count as usize {
            let wait = Duration::from_millis(if self.jammed { 500 } else { 10_000 });
            let printed = self.printed.as_ref().ok_or("VICE not started by launch")?;
            let mut regs = match printed.recv_timeout(wait) {
                Ok(r) => r,
                // How many instructions ran before the jam is not known.
                Err(_) if self.jammed => break,
                Err(e) => {
                    return Err(format!(
                        "VICE printed {} instructions out of {count}: {e}",
                        steps.len()
                    ));
                }
            };
            regs.line = self.shifted_line(regs.line);
            // The starting point is printed too, except after a breakpoint
            // on it. No instruction ends where it began on the beam.
            if steps.is_empty() && (regs.line, regs.cycle) == (start.line, start.cycle) {
                continue;
            }
            steps.push(regs);
        }
        steps.push(end);
        Ok(steps)
    }

    pub fn toggle_checkpoint(&mut self, id: u32, enabled: bool) -> Result<(), String> {
        let mut body = id.to_le_bytes().to_vec();
        body.push(enabled as u8);
        self.request(CMD_CHECKPOINT_TOGGLE, &body).map(|_| ())
    }

    /// Execution breakpoint at `addr` (removed once hit if `temporary`).
    pub fn break_at(&mut self, addr: u16, temporary: bool) -> Result<(), String> {
        let mut body = Vec::new();
        body.extend(addr.to_le_bytes());
        body.extend(addr.to_le_bytes());
        body.extend([1, 1, 4, temporary as u8, 0]);
        self.request(CMD_CHECKPOINT_SET, &body).map(|_| ())
    }

    /// Runs until `addr`, where the program loops for ever. VICE may already
    /// go on when it receives a breakpoint: one that lasts stops it again.
    pub fn run_to_loop(&mut self, addr: u16) -> Result<(), String> {
        let mut body = Vec::new();
        body.extend(addr.to_le_bytes());
        body.extend(addr.to_le_bytes());
        body.extend([1, 1, 4, 0, 0]);
        let reply = self.request(CMD_CHECKPOINT_SET, &body)?;
        let pc = self.run_until_stop()?;
        self.request(CMD_CHECKPOINT_DELETE, &reply[..4])?;
        if pc != addr {
            return Err(format!("VICE stopped at ${pc:04X} instead of ${addr:04X}"));
        }
        Ok(())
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

    #[test]
    fn printed_registers_are_read() {
        let line = b".;fd77 55 01 a7 fd 2f 37 00100111 311 008      39320\n";
        let expected = Regs {
            pc: 0xfd77,
            a: 0x55,
            x: 0x01,
            y: 0xa7,
            sp: 0xfd,
            p: 0x27,
            port_dir: 0x2f,
            port: 0x37,
            line: 311,
            cycle: 8,
        };
        assert_eq!(printed_regs(line), Some(expected));
        assert_eq!(printed_regs(b"Executing: r\n"), None);
        assert_eq!(printed_regs(b".;fd77 55 01\n"), None);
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
