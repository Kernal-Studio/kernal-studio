//! VICE snapshots (`.vsf`, decision 0014): the format of x64sc 3.9 (file
//! version 2.0).
//!
//! Only the C64 itself is transferred: CPU, RAM and processor port, CIA 1
//! and 2, SID and VIC-II. VICE keeps internal pipeline states that have no
//! equivalent here (and the other way round): they are rebuilt from the
//! registers, so a program can run a few cycles apart after a load. Drives,
//! datasette and cartridge are left out (with a warning on import); the
//! export adds the small modules x64sc needs to accept the file, with
//! neutral values.
//!
//! Layouts and constants come from the VICE 3.9 sources (`snapshot.c`,
//! `mainc64cpu.c`, `interrupt.c`, `c64memsnapshot.c`, `ciacore.c`,
//! `sid-snapshot.c`, `vicii-snapshot.c`) and from snapshots written by
//! x64sc. All integers are little-endian.

use c64_i18n::tr;

use crate::C64;
use crate::VideoStandard;
use crate::vic::{BADLINE_FIRST, BADLINE_LAST};

const MAGIC: &[u8; 19] = b"VICE Snapshot File\x1a";
const VERSION_MAGIC: &[u8; 13] = b"VICE Version\x1a";
/// Machine name written by x64sc.
const MACHINE: &str = "C64SC";
/// Size of the file header, before the first module.
const HEADER: usize = 58;

/// Is `data` a VICE snapshot?
pub fn is_vsf(data: &[u8]) -> bool {
    data.starts_with(MAGIC)
}

// ---------------------------------------------------------------------------
// Reading and writing primitives.

#[derive(Default)]
struct Out(Vec<u8>);

impl Out {
    fn b(&mut self, v: u8) {
        self.0.push(v);
    }
    fn w(&mut self, v: u16) {
        self.0.extend(v.to_le_bytes());
    }
    fn d(&mut self, v: u32) {
        self.0.extend(v.to_le_bytes());
    }
    fn q(&mut self, v: u64) {
        self.0.extend(v.to_le_bytes());
    }
    fn a(&mut self, v: &[u8]) {
        self.0.extend_from_slice(v);
    }
    fn zeros(&mut self, n: usize) {
        self.0.resize(self.0.len() + n, 0);
    }
}

struct In<'a> {
    data: &'a [u8],
    pos: usize,
    module: &'a str,
}

impl<'a> In<'a> {
    fn a(&mut self, n: usize) -> Result<&'a [u8], String> {
        let v = self.data.get(self.pos..self.pos + n).ok_or_else(|| {
            tr!(
                "VICE snapshot: module {module} is too short",
                module = self.module
            )
        })?;
        self.pos += n;
        Ok(v)
    }
    fn b(&mut self) -> Result<u8, String> {
        Ok(self.a(1)?[0])
    }
    fn w(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.a(2)?.try_into().unwrap()))
    }
    fn d(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.a(4)?.try_into().unwrap()))
    }
    fn q(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.a(8)?.try_into().unwrap()))
    }
}

fn name16(name: &str) -> [u8; 16] {
    let mut out = [0; 16];
    out[..name.len()].copy_from_slice(name.as_bytes());
    out
}

/// A module: name, version, payload.
fn module(file: &mut Vec<u8>, name: &str, major: u8, minor: u8, payload: &[u8]) {
    file.extend(name16(name));
    file.extend([major, minor]);
    file.extend((22 + payload.len() as u32).to_le_bytes());
    file.extend_from_slice(payload);
}

struct Module<'a> {
    name: String,
    version: (u8, u8),
    payload: &'a [u8],
}

/// Reader of a module whose major version must be `major`.
fn reader<'a>(m: &'a Module<'a>, major: u8) -> Result<In<'a>, String> {
    if m.version.0 != major {
        return Err(tr!(
            "VICE snapshot: module {module} version {version} is not supported",
            module = m.name.clone(),
            version = format!("{}.{}", m.version.0, m.version.1)
        ));
    }
    Ok(In {
        data: m.payload,
        pos: 0,
        module: &m.name,
    })
}

fn modules(data: &[u8]) -> Result<Vec<Module<'_>>, String> {
    let mut out = Vec::new();
    let mut pos = HEADER;
    while pos + 22 <= data.len() {
        let name = String::from_utf8_lossy(&data[pos..pos + 16])
            .trim_end_matches('\0')
            .to_owned();
        let size = u32::from_le_bytes(data[pos + 18..pos + 22].try_into().unwrap()) as usize;
        if size < 22 || pos + size > data.len() {
            return Err(tr!(
                "VICE snapshot: module {module} is truncated",
                module = name
            ));
        }
        out.push(Module {
            version: (data[pos + 16], data[pos + 17]),
            payload: &data[pos + 22..pos + size],
            name,
        });
        pos += size;
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// VIC-II tables.

/// VICE models of the VIC-II: 6569 (PAL) and 6567 (NTSC, R8).
const MODEL_6569: u8 = 0;
const MODEL_6567: u8 = 3;

/// `cycle_flags` of x64sc for each `raster_cycle`, read from snapshots it
/// wrote. VICE recomputes them on the next cycle; they matter only for the
/// first one after a load.
const PAL_CYCLE_FLAGS: [u32; 63] = [
    3290648, 3356728, 3425840, 3491952, 3561056, 3627232, 3696320, 3762368, 3831424, 3897472,
    3932672, 3998464, 4064000, 16777984, 138511104, 105022720, 2688779520, 2151974144, 4556032,
    4621568, 4687104, 4752640, 4818176, 4883712, 4949248, 5014784, 5080320, 5145856, 5211392,
    5276928, 5342464, 5408000, 5473536, 5539072, 5604608, 5670144, 5735680, 5801216, 5866752,
    5932288, 5997824, 6063360, 6128896, 6194432, 6259968, 6325504, 6391040, 6456576, 6522112,
    6587648, 6653184, 6718720, 6784256, 6849792, 36242433, 1378484225, 1613430787, 78382595,
    2951175, 3020294, 3086350, 3155468, 3221532,
];
/// The same for NTSC; the cycles x64sc's snapshots did not show are taken
/// from the PAL table, one cycle later.
const NTSC_CYCLE_FLAGS: [u32; 65] = [
    3356728, 3425840, 3491952, 3561056, 3627232, 3696320, 3762368, 3831424, 3897472, 3932672,
    3998208, 4064000, 4129536, 16777984, 138511104, 105022720, 2688779520, 2151974144, 4556032,
    4621568, 4687104, 4752640, 4818176, 4883712, 4949248, 5014784, 5080320, 5145856, 5211392,
    5276928, 5342464, 5408000, 5473536, 5539072, 5604608, 5670144, 5735680, 5801216, 5866752,
    5932288, 5997824, 6063360, 6128896, 6194432, 6259968, 6325504, 6391040, 6456576, 6522112,
    6587648, 6653184, 6718720, 6784256, 6849792, 36242433, 1378484225, 1646985217, 11272195,
    70059523, 2951175, 3085830, 3151886, 3155468, 3221532, 3290648,
];

/// Height of the draw buffer VICE saves with the VIC-II (lines), per
/// standard.
fn draw_buffer_height(standard: VideoStandard) -> u32 {
    match standard {
        VideoStandard::Pal => 312,
        VideoStandard::Ntsc => 275,
    }
}

// ---------------------------------------------------------------------------
// CIA timer state bits (VICE `ciatimer.h`).

const CIAT_CR_START: u16 = 0x001;
const CIAT_COUNT2: u16 = 0x002;
const CIAT_CR_ONESHOT: u16 = 0x008;
const CIAT_PHI2IN: u16 = 0x020;
const CIAT_COUNT3: u16 = 0x040;
const CIAT_LOAD1: u16 = 0x080;
const CIAT_ONESHOT0: u16 = 0x100;
const CIAT_LOAD: u16 = 0x200;
const CIAT_OUT: u16 = 0x400;
const CIAT_COUNT: u16 = 0x800;
const CIAT_ONESHOT: u16 = 0x1000;

/// VICE state word of one of our timers. `cascade`: the CR bits that make
/// the timer count something else than the clock.
fn timer_state(t: &crate::cia::Timer, cascade: u8) -> u16 {
    let mut s = 0;
    if t.cr & 0x01 != 0 {
        s |= CIAT_CR_START;
    }
    if t.cr & cascade == 0 {
        s |= CIAT_PHI2IN;
    }
    if t.cr & 0x08 != 0 {
        s |= CIAT_CR_ONESHOT | CIAT_ONESHOT0 | CIAT_ONESHOT;
    }
    if t.inputs & 1 != 0 {
        s |= CIAT_COUNT2;
    }
    if t.inputs & 2 != 0 {
        s |= CIAT_COUNT3;
    }
    if t.inputs & 4 != 0 {
        s |= CIAT_COUNT;
    }
    match t.load_in {
        2 => s |= CIAT_LOAD1,
        1 => s |= CIAT_LOAD,
        _ => {}
    }
    if t.skip {
        s |= CIAT_OUT;
    }
    s
}

/// Our timer pipeline from a VICE state word.
fn set_timer_state(t: &mut crate::cia::Timer, s: u16) {
    t.inputs = u8::from(s & CIAT_COUNT2 != 0)
        | u8::from(s & CIAT_COUNT3 != 0) << 1
        | u8::from(s & CIAT_COUNT != 0) << 2;
    t.load_in = if s & CIAT_LOAD1 != 0 {
        2
    } else if s & CIAT_LOAD != 0 {
        1
    } else {
        0
    };
    t.skip = s & CIAT_OUT != 0;
}

/// VICE shows a counting timer one count further than we do at the same
/// instant (its value is that of the end of the cycle).
fn vice_counter(t: &crate::cia::Timer) -> u16 {
    if t.inputs & 4 != 0 && t.counter > 0 && !t.skip {
        t.counter - 1
    } else {
        t.counter
    }
}

fn our_counter(t: &mut crate::cia::Timer) {
    if t.inputs & 4 != 0 && !t.skip && t.counter < t.latch {
        t.counter += 1;
    }
}

/// VICE cycles (`raster_cycle`) whose g access VICE has already made while
/// we have not: the video counters are one step ahead there.
const G_AHEAD: std::ops::RangeInclusive<u32> = 15..=54;
/// VICE cycle where VICE has already updated RC (and VCBASE) and we have
/// not.
const RC_AHEAD: u32 = 57;

// ---------------------------------------------------------------------------
// Export.

impl C64 {
    /// The machine as a VICE snapshot (x64sc 3.9).
    pub fn save_vsf(&self) -> Vec<u8> {
        let mut file = Vec::new();
        file.extend_from_slice(MAGIC);
        file.extend([2, 0]);
        file.extend(name16(MACHINE));
        file.extend_from_slice(VERSION_MAGIC);
        file.extend([3, 9, 0, 0]);
        file.extend(0u32.to_le_bytes());
        let clk = self.cpu.cycles.saturating_sub(1);

        // MAINCPU 1.4.
        let mut m = Out::default();
        let cpu = &self.cpu;
        m.q(clk);
        for v in [cpu.a, cpu.x, cpu.y, cpu.sp] {
            m.b(v);
        }
        m.w(cpu.pc);
        m.b(cpu.p);
        m.d(0); // last opcode info
        m.d(0); // ANE log level
        m.d(0); // LXA log level
        m.d(u32::from(cpu.jammed));
        m.d(0); // BA low flags
        let irq = self.mem.irq();
        let nmi = cpu.nmi_pending();
        m.q(if irq { clk.saturating_sub(10) } else { 0 }); // IRQ clock
        m.q(if nmi { clk.saturating_sub(10) } else { 0 }); // NMI clock
        m.q(u64::MAX); // IRQ pending clock
        m.q(0); // last stolen cycles
        m.q(0); // their clock
        m.d(u32::from(self.mem.vic.irq()) + u32::from(self.mem.cia1.irq()));
        m.d(u32::from(self.mem.nmi()));
        m.d(u32::from(nmi) | if irq { 0x42 } else { 0 });
        m.q(0); // IRQ delay cycles
        m.q(0); // NMI delay cycles
        module(&mut file, "MAINCPU", 1, 4, &m.0);

        // C64MEM 0.1.
        let mut m = Out::default();
        let mem = &self.mem;
        m.b(mem.port_data);
        m.b(mem.port_ddr);
        m.b(0); // EXROM: no cartridge
        m.b(0); // GAME: no cartridge
        m.a(&mem.ram[..]);
        m.b(mem.port_data);
        m.b(mem.port_read());
        m.b(mem.port_ddr);
        m.d(0);
        m.d(0);
        m.zeros(4);
        module(&mut file, "C64MEM", 0, 1, &m.0);
        module(&mut file, "C64CART", 0, 1, &[0]);

        for (name, cia) in [("CIA1", &mem.cia1), ("CIA2", &mem.cia2)] {
            module(&mut file, name, 2, 5, &self.cia_vsf(cia));
        }

        // SID 1.5 and SIDEXTENDED 1.4 (reSID engine).
        let sid = &mem.sid;
        let regs = sid_registers(sid);
        let mut m = Out::default();
        m.b(0); // no second SID
        m.b(1); // sound on
        m.b(1); // reSID
        m.b(match sid.model() {
            crate::sid::SidModel::Mos6581 => 0,
            crate::sid::SidModel::Mos8580 => 1,
        });
        m.a(&regs);
        module(&mut file, "SID", 1, 5, &m.0);
        let mut m = Out::default();
        m.a(&regs);
        m.b(sid.last_write);
        m.d(0);
        let v = &sid.voices;
        for voice in v {
            m.d(voice.acc & 0x00ff_ffff);
        }
        for voice in v {
            m.d(voice.noise);
        }
        for voice in v {
            // VICE's counter is one step further along its period.
            let period = voice.env.current_period() - 1;
            m.w(if period > 0 {
                voice.env.rate_counter % period + 1
            } else {
                voice.env.rate_counter
            });
        }
        for voice in v {
            m.w(u16::from(voice.env.exp_counter));
        }
        for voice in v {
            m.b(voice.env.level);
        }
        for voice in v {
            m.b(match voice.env.state {
                crate::sid::EnvState::Attack => 0,
                crate::sid::EnvState::DecaySustain => 1,
                crate::sid::EnvState::Release => 2,
            });
        }
        for voice in v {
            m.b(u8::from(voice.env.frozen));
        }
        for voice in v {
            m.w(voice.env.current_period() - 1);
        }
        for voice in v {
            m.w(u16::from(voice.env.exp_divider()));
        }
        m.zeros(3 + 3); // envelope and shift pipelines
        m.zeros(12 + 12); // shift register reset, floating output
        m.zeros(6); // pulse output
        m.b(0); // write pipeline
        m.b(0); // write address
        m.b(0x0f); // voice mask
        module(&mut file, "SIDEXTENDED", 1, 4, &m.0);

        // Drives 8 to 11 switched off: x64sc refuses a file without them.
        let mut drive = from_hex(DRIVE_OFF);
        // Byte 2: the machine's video standard (1 PAL, 2 NTSC).
        drive[2] = match self.timing().standard {
            VideoStandard::Pal => 1,
            VideoStandard::Ntsc => 2,
        };
        for unit in 8..12 {
            module(&mut file, &format!("DRIVE{unit}"), 2, 0, &drive);
        }
        module(&mut file, "FSDRIVE", 0, 0, &[0; 258]);
        module(&mut file, "VIC-II", 1, 3, &self.vic_vsf());

        // Modules x64sc requires, with neutral values.
        let bank = !mem.cia2.port_a() & 3;
        module(&mut file, "GLUE", 1, 0, &[0, bank, 0]);
        module(&mut file, "C64MEMHACKS", 0, 0, &[0]);
        module(&mut file, "TAPEPORT", 1, 0, &[1, 1]);
        module(&mut file, "DATASETTE", 1, 5, &DATASETTE);
        module(&mut file, "KEYBOARD", 1, 1, &[0; 96]);
        for n in 0..2 {
            module(&mut file, &format!("JOYPORT{n}"), 0, 0, &[1]);
            module(&mut file, &format!("JOYSTICK{n}"), 1, 2, &[0, 0]);
        }
        module(&mut file, "USERPORT", 1, 0, &[1, 0]);
        file
    }

    fn cia_vsf(&self, cia: &crate::cia::Cia) -> Vec<u8> {
        let mut m = Out::default();
        for v in [cia.pra, cia.prb, cia.ddra, cia.ddrb] {
            m.b(v);
        }
        m.w(vice_counter(&cia.a));
        m.w(vice_counter(&cia.b));
        m.a(&cia.tod.clock);
        m.b(cia.other[0x0c]);
        m.b(cia.icr_mask);
        m.b(cia.a.cr);
        m.b(cia.b.cr);
        m.w(cia.a.latch);
        m.w(cia.b.latch);
        m.b(cia.icr_flags | if cia.irq_line { 0x80 } else { 0 });
        m.b(0); // PB6/PB7 toggles
        m.b(0); // serial bits
        m.a(&cia.tod.alarm);
        m.b(0); // ICR read
        m.b(u8::from(cia.tod.latch.is_some()) | u8::from(cia.tod.stopped) << 1);
        m.a(&cia.tod.latch.unwrap_or(cia.tod.clock));
        m.q(self.tod_ticks(cia));
        m.w(timer_state(&cia.a, 0x20));
        m.w(timer_state(&cia.b, 0x60));
        m.b(0); // shifter
        m.b(0); // SDR valid
        m.b(u8::from(cia.irq_line));
        m.b(cia.tod.prescaler);
        m.b(0); // shifter, high byte
        m.b(0); // SDR alarm
        m.b(0xc0); // SP and CNT inputs high
        m.d(0); // SDR delay
        m.b(0x40); // CNT output high
        m.d(0); // IFR delay
        m.q(0); // acknowledged IRQ flags (a double)
        m.q(0); // new IRQ flags (a double)
        m.0
    }

    /// Cycles before the next tenth of a second of a TOD.
    fn tod_ticks(&self, cia: &crate::cia::Cia) -> u64 {
        let t = self.timing();
        let (hz, tod) = (u64::from(t.clock_hz), u64::from(t.tod_hz));
        let to_pulse = (hz - self.mem.tod_phase).div_ceil(tod);
        let per_tenth = if cia.a.cr & 0x80 != 0 { 5 } else { 6 };
        let pulses = u64::from(per_tenth - cia.tod.prescaler.min(per_tenth - 1)) - 1;
        to_pulse + pulses * hz / tod
    }

    fn vic_vsf(&self) -> Vec<u8> {
        let vic = &self.mem.vic;
        let t = self.timing();
        let standard = t.standard;
        let cpl = u32::from(t.cycles_per_line);
        let lines = u32::from(t.lines_per_frame);
        let raster_cycle = (u32::from(vic.cycle) + 1) % cpl;
        // On our last cycle of a line VICE already counts the next one; at
        // the end of the frame it only notes that line 0 comes next.
        let line = u32::from(vic.raster_line);
        let start_of_frame = raster_cycle == 0 && line + 1 == lines;
        let raster_line = if raster_cycle == 0 && !start_of_frame {
            line + 1
        } else {
            line
        };
        let flags = match standard {
            VideoStandard::Pal => PAL_CYCLE_FLAGS[raster_cycle as usize],
            VideoStandard::Ntsc => NTSC_CYCLE_FLAGS[raster_cycle as usize],
        };
        let ysmooth = vic.regs[0x11] & 7;
        // VICE forgets DEN after the last line that can be a badline, on its
        // own line count; we keep it until the end of the frame.
        let allow_bad_lines = (u32::from(BADLINE_FIRST)..=u32::from(BADLINE_LAST))
            .contains(&raster_line)
            && (vic.den_latched || raster_line == u32::from(BADLINE_FIRST) && vic.den());
        let bad_line = allow_bad_lines && raster_line & 7 == u32::from(ysmooth);
        let mut m = Out::default();
        m.b(match standard {
            VideoStandard::Pal => MODEL_6569,
            VideoStandard::Ntsc => MODEL_6567,
        });
        let mut regs = vic.regs;
        regs[0x12] = vic.raster_compare as u8;
        for r in &mut regs[0x20..=0x2e] {
            *r &= 0x0f;
        }
        m.a(&regs);
        m.d(raster_cycle);
        m.d(flags);
        m.d(raster_line);
        m.b(u8::from(start_of_frame));
        m.b(vic.irq_flags | if vic.irq() { 0x80 } else { 0 });
        m.d(u32::from(vic.raster_compare));
        m.b(u8::from(u32::from(vic.raster_compare) == raster_line));
        for c in vic.line_buffer {
            m.b(c as u8);
        }
        for c in vic.line_buffer {
            m.b((c >> 8) as u8);
        }
        m.b(vic.gfx_shift);
        m.d(0);
        m.zeros(520);
        m.d(u32::from(ysmooth));
        m.b(u8::from(allow_bad_lines));
        m.b(vic.sprite_sprite);
        m.b(vic.sprite_background);
        m.b(0);
        let g_ahead = u32::from(vic.display_state && G_AHEAD.contains(&raster_cycle));
        let (mut rc, mut vcbase, mut idle) = (vic.rc, vic.vcbase, !vic.display_state);
        if raster_cycle == RC_AHEAD && vic.display_state {
            if rc == 7 {
                idle = true;
                vcbase = vic.vc;
            } else {
                rc += 1;
            }
        }
        for v in [
            u32::from(idle),
            u32::from(vcbase),
            u32::from(vic.vc) + g_ahead,
            u32::from(rc),
            vic.vmli as u32 + g_ahead,
            u32::from(bad_line),
        ] {
            m.d(v);
        }
        m.b(0); // light pen
        m.b(0);
        m.zeros(12);
        m.q(u64::MAX);
        m.b(vic.regs[0x11]);
        m.d(0); // prefetch cycles
        let mut display = 0;
        let mut dma = 0;
        for (i, s) in vic.sprites.iter().enumerate() {
            display |= u32::from(s.drawing.is_some()) << i;
            dma |= u8::from(s.dma) << i;
        }
        m.d(display);
        m.b(dma);
        m.b(0xff); // last colour register written
        m.b(0);
        m.b(vic.phi1_byte);
        m.b(0xff);
        m.b(u8::from(vic.vertical_border));
        m.b(u8::from(vic.vertical_border));
        m.b(u8::from(vic.main_border));
        m.b(vic.refresh);
        m.a(&self.mem.color_ram[..]);
        for (i, s) in vic.sprites.iter().enumerate() {
            m.d(s.current.unwrap_or(0));
            m.b(s.mc);
            m.b(s.mcbase);
            m.b(0); // pointer
            m.b(u8::from(s.exp_ff));
            let x = u32::from(vic.regs[i * 2]) | u32::from(vic.regs[0x10] >> i & 1) << 8;
            m.d(x);
        }
        // Drawing pipeline.
        m.zeros(16);
        m.zeros(32);
        m.b(vic.regs[0x1b]);
        m.b(vic.regs[0x1c]);
        m.b(vic.regs[0x1d]);
        m.zeros(3);
        m.zeros(32);
        m.zeros(8);
        m.zeros(3);
        m.zeros(24);
        m.a(&vic.regs[..0x2f]);
        m.b(0xff);
        m.b(0);
        m.d(flags);
        // Raster: current line, draw buffer size and contents.
        let height = draw_buffer_height(standard);
        m.d(u32::from(vic.raster_line));
        m.d(384);
        m.d(height);
        m.d(384);
        m.zeros(384 * (height as usize + 4));
        m.0
    }

    // -----------------------------------------------------------------------
    // Import.

    /// Loads a VICE snapshot (x64sc). The machine is reset first, then
    /// takes the saved state; the ROMs, keyboard and audio settings are
    /// kept. Returns warnings (what is left out, change of standard).
    pub fn load_vsf(&mut self, data: &[u8]) -> Result<Vec<String>, String> {
        if !is_vsf(data) || data.len() < HEADER {
            return Err(tr!("not a VICE snapshot").into());
        }
        if self.mem.machine() != crate::Machine::C64 {
            return Err(tr!(
                "VICE snapshots are supported on the C64 only. The machine is selected in \
                 Project ▸ Project settings."
            )
            .into());
        }
        if data[19] != 2 {
            return Err(tr!(
                "unsupported VICE snapshot version: {version} (expected: 2)",
                version = format!("{}.{}", data[19], data[20])
            ));
        }
        let machine = String::from_utf8_lossy(&data[21..37])
            .trim_end_matches('\0')
            .to_owned();
        if machine != MACHINE {
            return Err(tr!(
                "VICE snapshot of a {machine}: only x64sc (C64SC) snapshots are supported",
                machine = machine
            ));
        }
        let modules = modules(data)?;
        let find = |name: &str| -> Result<&Module<'_>, String> {
            modules
                .iter()
                .find(|m| m.name == name)
                .ok_or_else(|| tr!("VICE snapshot without the {module} module", module = name))
        };
        let mut warnings = Vec::new();

        // Video standard from the VIC-II model.
        let vic_module = find("VIC-II")?;
        let mut vr = reader(vic_module, 1)?;
        let standard = match vr.b()? {
            0..=2 => VideoStandard::Pal,
            3..=5 => VideoStandard::Ntsc,
            m => {
                return Err(tr!(
                    "unsupported VIC-II model in the VICE snapshot: {model}",
                    model = m
                ));
            }
        };
        if standard != self.timing().standard {
            warnings.push(tr!(
                "the C64 switches to {standard}",
                standard = standard.name()
            ));
        }
        self.mem.set_video_standard(standard);
        self.reset();

        // CPU.
        let mut r = reader(find("MAINCPU")?, 1)?;
        let _clk = r.q()?;
        self.cpu.a = r.b()?;
        self.cpu.x = r.b()?;
        self.cpu.y = r.b()?;
        self.cpu.sp = r.b()?;
        self.cpu.pc = r.w()?;
        self.cpu.p = r.b()?;
        r.d()?;
        r.d()?;
        r.d()?;
        self.cpu.jammed = r.d()? != 0;
        r.a(4 + 5 * 8 + 8)?;
        let pending = r.d()?;

        // Memory.
        let mut r = reader(find("C64MEM")?, 0)?;
        self.mem.port_data = r.b()?;
        self.mem.port_ddr = r.b()?;
        let (exrom, game) = (r.b()?, r.b()?);
        self.mem.ram.copy_from_slice(r.a(0x10000)?);
        if exrom != 0 || game != 0 {
            warnings.push(tr!("the cartridge of the snapshot is not plugged in").into());
        }

        // CIAs.
        for name in ["CIA1", "CIA2"] {
            let mut r = reader(find(name)?, 2)?;
            let ticks = self.read_cia(name == "CIA1", &mut r)?;
            if name == "CIA1" {
                self.set_tod_ticks(ticks);
            }
        }

        // SID.
        if let Ok(m) = find("SID") {
            let mut r = reader(m, 1)?;
            r.b()?;
            r.b()?;
            let engine = r.b()?;
            let model = r.b()?;
            let regs: [u8; 32] = r.a(32)?.try_into().unwrap();
            self.mem.sid.set_model(if model == 0 {
                crate::sid::SidModel::Mos6581
            } else {
                crate::sid::SidModel::Mos8580
            });
            for (i, &v) in regs.iter().enumerate().take(0x19) {
                self.mem.sid.write(i as u16, v);
            }
            match find("SIDEXTENDED") {
                Ok(m) if engine == 1 => {
                    let mut r = reader(m, 1)?;
                    self.read_sid(&mut r)?;
                }
                _ => {
                    for v in &mut self.mem.sid.voices {
                        v.env.rebuild_timing();
                    }
                }
            }
        } else {
            warnings.push(tr!("the snapshot has no SID state").into());
        }

        // VIC-II and colour RAM.
        self.read_vic(&mut vr)?;

        // Interrupt lines, without a new NMI edge.
        self.cpu.set_irq(self.mem.irq());
        self.cpu.set_nmi(self.mem.nmi());
        self.cpu.set_nmi_pending(pending & 1 != 0);
        self.mem.update_keyboard_lines();
        self.mem.update_serial_bus();

        let left_out: Vec<&str> = modules
            .iter()
            .filter_map(|m| {
                let n = m.name.as_str();
                if n.starts_with("DRIVE")
                    && m.payload.first() == Some(&1)
                    && m.payload.get(1) == Some(&1)
                {
                    // A drive emulated, but only if one is switched on: the
                    // drive state of each unit follows.
                    None
                } else if n.starts_with("DRIVECPU") || n.starts_with("DRIVEMEM") {
                    Some(tr!("the 1541 drive"))
                } else if n.starts_with("CART") || n == "EASYFLASH" || n == "ACTIONREPLAY" {
                    Some(tr!("the cartridge"))
                } else {
                    None
                }
            })
            .collect();
        let mut left_out = left_out;
        left_out.dedup();
        for what in left_out {
            warnings.push(tr!("{what} of the snapshot is not restored", what = what));
        }
        Ok(warnings)
    }

    fn read_cia(&mut self, first: bool, r: &mut In<'_>) -> Result<u64, String> {
        let cia = if first {
            &mut self.mem.cia1
        } else {
            &mut self.mem.cia2
        };
        cia.pra = r.b()?;
        cia.prb = r.b()?;
        cia.ddra = r.b()?;
        cia.ddrb = r.b()?;
        cia.a.counter = r.w()?;
        cia.b.counter = r.w()?;
        cia.tod.clock.copy_from_slice(r.a(4)?);
        cia.other[0x0c] = r.b()?;
        cia.icr_mask = r.b()? & 0x1f;
        cia.a.cr = r.b()? & !0x10;
        cia.b.cr = r.b()? & !0x10;
        cia.a.latch = r.w()?;
        cia.b.latch = r.w()?;
        let ifr = r.b()?;
        cia.icr_flags = ifr & 0x1f;
        cia.irq_line = ifr & 0x80 != 0;
        cia.irq_pin = cia.irq_line;
        cia.irq_next = false;
        r.b()?;
        r.b()?;
        cia.tod.alarm.copy_from_slice(r.a(4)?);
        r.b()?;
        let tod_flags = r.b()?;
        let latch: [u8; 4] = r.a(4)?.try_into().unwrap();
        cia.tod.latch = (tod_flags & 1 != 0).then_some(latch);
        cia.tod.stopped = tod_flags & 2 != 0;
        let ticks = r.q()?;
        let a = r.w()?;
        let b = r.w()?;
        set_timer_state(&mut cia.a, a);
        set_timer_state(&mut cia.b, b);
        our_counter(&mut cia.a);
        our_counter(&mut cia.b);
        r.b()?;
        r.b()?;
        r.b()?;
        cia.tod.prescaler = r.b()?;
        Ok(ticks)
    }

    /// Mains phase from the cycles before the next tenth of CIA 1's TOD.
    fn set_tod_ticks(&mut self, ticks: u64) {
        let t = self.timing();
        let (hz, tod) = (u64::from(t.clock_hz), u64::from(t.tod_hz));
        let period = hz / tod;
        let to_pulse = (ticks % period).max(1);
        self.mem.tod_phase = hz.saturating_sub(to_pulse * tod);
    }

    fn read_sid(&mut self, r: &mut In<'_>) -> Result<(), String> {
        let sid = &mut self.mem.sid;
        r.a(32)?;
        sid.last_write = r.b()?;
        r.d()?;
        for v in &mut sid.voices {
            v.acc = r.d()? & 0x00ff_ffff;
        }
        for v in &mut sid.voices {
            v.noise = r.d()?;
        }
        let mut rate = [0; 3];
        for r_ in &mut rate {
            *r_ = r.w()? & 0x7fff;
        }
        for v in &mut sid.voices {
            v.env.exp_counter = r.w()? as u8;
        }
        for v in &mut sid.voices {
            v.env.level = r.b()?;
        }
        for v in &mut sid.voices {
            v.env.state = match r.b()? {
                0 => crate::sid::EnvState::Attack,
                1 => crate::sid::EnvState::DecaySustain,
                _ => crate::sid::EnvState::Release,
            };
        }
        for (v, rate) in sid.voices.iter_mut().zip(rate) {
            v.env.frozen = r.b()? != 0;
            v.env.gate = v.ctrl & 1 != 0;
            v.env.rebuild_timing();
            let period = v.env.current_period() - 1;
            v.env.rate_counter = if period > 0 {
                (rate + period - 2) % period + 1
            } else {
                rate
            };
        }
        Ok(())
    }

    fn read_vic(&mut self, r: &mut In<'_>) -> Result<(), String> {
        let t = self.timing();
        let cpl = u32::from(t.cycles_per_line);
        let vic = &mut self.mem.vic;
        vic.regs.copy_from_slice(r.a(0x40)?);
        let raster_cycle = r.d()?;
        r.d()?;
        let raster_line = r.d()?;
        let start_of_frame = r.b()?;
        vic.irq_flags = r.b()? & 0x0f;
        vic.irq_mask = vic.regs[0x1a] & 0x0f;
        vic.raster_compare = r.d()? as u16 & 0x1ff;
        r.b()?;
        vic.cycle = ((raster_cycle + cpl - 1) % cpl) as u8;
        vic.raster_line = if start_of_frame != 0 && raster_cycle == 1 {
            // Never written by VICE, but by Kernal Studio up to 0.3.
            0
        } else if raster_cycle == 0 && start_of_frame == 0 && raster_line > 0 {
            raster_line as u16 - 1
        } else {
            raster_line as u16
        };
        let vbuf: Vec<u8> = r.a(40)?.to_vec();
        let cbuf: Vec<u8> = r.a(40)?.to_vec();
        for i in 0..40 {
            vic.line_buffer[i] = u16::from(vbuf[i]) | u16::from(cbuf[i] & 0x0f) << 8;
        }
        vic.gfx_shift = r.b()?;
        r.d()?;
        r.a(520)?;
        r.d()?;
        vic.den_latched = r.b()? != 0;
        vic.sprite_sprite = r.b()?;
        vic.sprite_background = r.b()?;
        r.b()?;
        let idle = r.d()? != 0;
        vic.vcbase = r.d()? as u16;
        vic.vc = r.d()? as u16;
        vic.rc = r.d()? as u8;
        vic.vmli = r.d()? as usize;
        vic.display_state = !idle;
        if !idle && G_AHEAD.contains(&raster_cycle) && vic.vmli > 0 {
            vic.vc -= 1;
            vic.vmli -= 1;
        }
        if raster_cycle == RC_AHEAD && !idle && vic.rc > 0 {
            vic.rc -= 1;
        }
        vic.vmli = vic.vmli.min(40);
        r.d()?;
        r.a(2 + 12 + 8 + 1 + 4)?;
        let display = r.d()?;
        let dma = r.b()?;
        r.a(2)?;
        vic.phi1_byte = r.b()?;
        r.b()?;
        vic.vertical_border = r.b()? != 0;
        r.b()?;
        vic.main_border = r.b()? != 0;
        vic.refresh = r.b()?;
        let color = r.a(0x400)?;
        for (i, s) in vic.sprites.iter_mut().enumerate() {
            let data = r.d()?;
            s.mc = r.b()?;
            s.mcbase = r.b()?;
            r.b()?;
            s.exp_ff = r.b()? != 0;
            r.d()?;
            s.dma = dma >> i & 1 != 0;
            s.current = (s.dma || display >> i & 1 != 0).then_some(data);
            s.next = None;
            s.drawing = None;
        }
        vic.shown_mode = None;
        for (c, &v) in self.mem.color_ram.iter_mut().zip(color) {
            *c = v & 0x0f;
        }
        Ok(())
    }
}

/// The 32 SID registers as VICE saves them (what was written).
fn sid_registers(sid: &crate::sid::Sid) -> [u8; 32] {
    let mut r = [0; 32];
    for (i, v) in sid.voices.iter().enumerate() {
        let b = i * 7;
        r[b] = v.freq as u8;
        r[b + 1] = (v.freq >> 8) as u8;
        r[b + 2] = v.pulse_width as u8;
        r[b + 3] = (v.pulse_width >> 8) as u8 & 0x0f;
        r[b + 4] = v.ctrl;
        r[b + 5] = v.env.attack_decay;
        r[b + 6] = v.env.sustain_release;
    }
    r[0x15] = sid.cutoff as u8 & 7;
    r[0x16] = (sid.cutoff >> 3) as u8;
    r[0x17] = sid.res_filt;
    r[0x18] = sid.mode_vol;
    r
}

/// DRIVE module (version 2.0) of a drive x64sc does not emulate.
const DRIVE_OFF: &str = "0101010000000000000000000000010124000000000000000000010000000000\
    5500000000000000000000000000000000000000000000000000000000000000\
    0000000000000000000000000000000000000000000000000000000000000000\
    000000000000000000000000000000cdab341200000000000000000000000000\
    0000000000000000000000000000000100";

fn from_hex(text: &str) -> Vec<u8> {
    let digits: Vec<u8> = text.bytes().filter(u8::is_ascii_hexdigit).collect();
    digits
        .chunks(2)
        .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap())
        .collect()
}

/// DATASETTE module of an x64sc with no tape (version 1.5).
const DATASETTE: [u8; 78] = [
    0, 0, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0xff, 0xff, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0xc4, 9, 0,
    0, 0, 0, 0, 0, 0xb8, 0x0b, 0, 0, 0xf4, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];

#[cfg(test)]
mod tests {
    use super::*;

    /// A running machine (sprites, raster interrupt, timers, SID).
    fn machine() -> C64 {
        let mut c = C64::new();
        let prog = [
            0xa9, 0x01, 0x8d, 0x15, 0xd0, // sprite 0 on
            0xa9, 0x64, 0x8d, 0x00, 0xd0, 0x8d, 0x01, 0xd0, // at 100, 100
            0xa9, 0x11, 0x8d, 0x04, 0xd4, // SID voice 1: triangle, gate
            0xa9, 0x20, 0x8d, 0x01, 0xd4, // frequency
            0xa9, 0x81, 0x8d, 0x0e, 0xdc, // CIA 1 timer A on
            0xee, 0x00, 0x20, 0x4c, 0x1e, 0x10, // loop
        ];
        c.mem.ram[0x1000..0x1000 + prog.len()].copy_from_slice(&prog);
        c.cpu.pc = 0x1000;
        c.mem.port_ddr = 0x2f;
        c.mem.port_data = 0x35;
        c.run_until(70_000, false, |_| false);
        c
    }

    #[test]
    fn export_has_the_modules_x64sc_needs() {
        let c = machine();
        let file = c.save_vsf();
        assert!(is_vsf(&file));
        let names: Vec<String> = modules(&file)
            .unwrap()
            .into_iter()
            .map(|m| m.name)
            .collect();
        for needed in [
            "MAINCPU",
            "C64MEM",
            "CIA1",
            "CIA2",
            "SID",
            "SIDEXTENDED",
            "VIC-II",
            "GLUE",
            "C64MEMHACKS",
            "JOYPORT0",
            "JOYPORT1",
        ] {
            assert!(names.iter().any(|n| n == needed), "{needed} missing");
        }
        // Sizes x64sc writes.
        let size = |name: &str| {
            modules(&file)
                .unwrap()
                .into_iter()
                .find(|m| m.name == name)
                .unwrap()
                .payload
                .len()
        };
        assert_eq!(size("MAINCPU"), 103);
        assert_eq!(size("C64MEM"), 65555);
        assert_eq!(size("CIA1"), 77);
        assert_eq!(size("SID"), 36);
        assert_eq!(size("SIDEXTENDED"), 133);
        assert_eq!(size("VIC-II"), 123_415);
        assert_eq!(size("DRIVE8"), 145);
    }

    /// `allow_bad_lines` and `bad_line` as x64sc writes them at the same
    /// instants (YSCROLL 3): it counts the next line from our last cycle.
    #[test]
    fn badlines_are_allowed_on_the_lines_of_vice() {
        for standard in [VideoStandard::Pal, VideoStandard::Ntsc] {
            let mut c = C64::new();
            c.set_video_standard(standard);
            c.mem.vic.write(0x11, 0x1b);
            let t = c.timing();
            let last = t.cycles_per_line - 1;
            for (line, cycle, expected) in [
                (0x2f, last - 1, (0, 0)),
                (0x2f, last, (1, 0)),
                (0x30, 0, (1, 0)),
                (0x32, last - 1, (1, 0)),
                (0x32, last, (1, 1)),
                (0x33, last - 1, (1, 1)),
                (0x33, last, (1, 0)),
                (0xf7, last - 1, (1, 0)),
                (0xf7, last, (0, 0)),
                (0xf8, 0, (0, 0)),
                (0xfb, 20, (0, 0)),
                (t.lines_per_frame - 1, last, (0, 0)),
            ] {
                while c.mem.beam() != (line, cycle) {
                    c.mem.idle_cycles(1);
                }
                let vic = c.vic_vsf();
                assert_eq!(
                    (vic[693], vic[717]),
                    expected,
                    "{standard:?}, line {line}, cycle {cycle}"
                );
            }
        }
    }

    /// Raster line and `start_of_frame` as x64sc writes them at the end of
    /// the frame; read back, they give our position.
    #[test]
    fn beam_position_at_the_end_of_the_frame() {
        for standard in [VideoStandard::Pal, VideoStandard::Ntsc] {
            let mut c = C64::new();
            c.set_video_standard(standard);
            let t = c.timing();
            let (last_line, last) = (t.lines_per_frame - 1, t.cycles_per_line - 1);
            for (line, cycle, expected) in [
                (last_line - 1, last - 1, (last_line - 1, 0)),
                (last_line - 1, last, (last_line, 0)),
                (last_line, 0, (last_line, 0)),
                (last_line, last - 1, (last_line, 0)),
                (last_line, last, (last_line, 1)),
                (0, 0, (0, 0)),
                (0, 1, (0, 0)),
                (0, last, (1, 0)),
            ] {
                while c.mem.beam() != (line, cycle) {
                    c.mem.idle_cycles(1);
                }
                let vic = c.vic_vsf();
                let written = (u16::from_le_bytes([vic[73], vic[74]]), vic[77]);
                assert_eq!(
                    written, expected,
                    "{standard:?}, line {line}, cycle {cycle}"
                );
                let mut b = C64::new();
                b.load_vsf(&c.save_vsf()).unwrap();
                assert_eq!(b.mem.beam(), (line, cycle), "{standard:?}");
            }
        }
    }

    #[test]
    fn export_then_import_keeps_the_machine() {
        let a = machine();
        let mut b = C64::new();
        let warnings = b.load_vsf(&a.save_vsf()).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(b.cpu.pc, a.cpu.pc);
        assert_eq!(b.cpu.a, a.cpu.a);
        assert_eq!(b.mem.ram[..], a.mem.ram[..]);
        assert_eq!(b.mem.color_ram[..], a.mem.color_ram[..]);
        assert_eq!(b.mem.vic.raster_line(), a.mem.vic.raster_line());
        assert_eq!(b.mem.vic.cycle_in_line(), a.mem.vic.cycle_in_line());
        assert_eq!(b.mem.cia1.timer_a(), a.mem.cia1.timer_a());
        assert_eq!(b.mem.sid.voices[0].acc, a.mem.sid.voices[0].acc);
        assert_eq!(b.mem.sid.voices[0].env.level, a.mem.sid.voices[0].env.level);
        // Both go on the same way.
        let (mut a, mut b) = (a, b);
        for _ in 0..2000 {
            a.step();
            b.step();
            assert_eq!(b.cpu.pc, a.cpu.pc);
        }
        assert_eq!(b.mem.ram[0x2000], a.mem.ram[0x2000]);
        assert_eq!(b.mem.cia1.timer_a(), a.mem.cia1.timer_a());
    }

    #[test]
    fn other_files_are_refused() {
        let mut c = C64::new();
        assert!(c.load_vsf(b"KRNLSNAP").is_err());
        let mut file = C64::new().save_vsf();
        file[21..26].copy_from_slice(b"VIC20");
        assert!(c.load_vsf(&file).unwrap_err().contains("VIC20"));
    }
}
