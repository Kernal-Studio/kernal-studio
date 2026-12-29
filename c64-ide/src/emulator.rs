//! Runs the emulator in a dedicated thread.
//!
//! The thread owns the machine. The interface sends it commands and reads a
//! snapshot of the state (registers, memory) published regularly. While
//! running, the clock is locked to the machine's frequency (985,248 Hz on
//! PAL, see `c64_core::Timing`); the result only depends on the number of
//! cycles, not on real time.

use c64_core::keyboard::{C64Key, Tap};
use c64_core::tape::{Tape, Wind};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use c64_core::{C64, CpuState, Launch, RomPresence, Roms, Timing};
use c64_debug::{Expr, Registers};
use c64_i18n::tr;
use c64_toolchain::basic::inspect::Condition;

/// A breakpoint for the emulator: its condition (`None`: always) and the
/// hit from which it stops (decision 0029).
#[derive(Clone, Debug)]
pub struct Break<C> {
    pub condition: Option<C>,
    pub from: u32,
}

impl<C> Break<C> {
    pub fn always() -> Self {
        Self {
            condition: None,
            from: 1,
        }
    }
}

/// Breakpoints: address and condition.
pub type BreakMap = HashMap<u16, Break<Expr>>;
/// Breakpoints on BASIC lines: address of the tokenized line and condition.
pub type BasicBreakMap = HashMap<u16, Break<Condition>>;

/// Accesses watched by a memory breakpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AccessKind {
    Read,
    Write,
    Both,
}

impl AccessKind {
    pub fn matches(self, write: bool) -> bool {
        match self {
            AccessKind::Read => !write,
            AccessKind::Write => write,
            AccessKind::Both => true,
        }
    }
}

/// Breakpoint on reads or writes of `start..=end` (decision 0029).
#[derive(Clone, Debug)]
pub struct MemoryBreak {
    pub start: u16,
    pub end: u16,
    pub kind: AccessKind,
    pub brk: Break<Expr>,
}

/// What a hit counter counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HitKey {
    Code(u16),
    /// Breakpoint on the 1541's processor (decision 0033).
    Drive(u16),
    Basic(u16),
    Memory(u16, u16, AccessKind),
}

/// An instruction of the execution history, with the registers before it
/// ran (decision 0029).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trace {
    pub cycles: u64,
    pub pc: u16,
    /// Opcode and operands as they were.
    pub bytes: [u8; 3],
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub sp: u8,
    pub p: u8,
}

/// Instructions kept in the history.
pub const HISTORY_LEN: usize = 1000;

/// RTS and RTI opcodes, for step out.
const RTS: u8 = 0x60;
const RTI: u8 = 0x40;

/// Interval between two snapshot publications while running (~60 Hz).
/// Real time between two steps back while the rewind key is held.
const REWIND_STEP_INTERVAL: Duration = Duration::from_millis(200);
const PUBLISH_INTERVAL: Duration = Duration::from_millis(16);
/// Part of a second (1/n) the machine may be away from the loop of its screen editor.
const EDITOR_ABSENCE_PART: u64 = 5;
/// Samples per second of a video recorded without a sound card.
const RECORDING_SAMPLE_RATE: u32 = 48_000;
/// Largest delay caught up, in cycles (a tenth of a second); beyond it, the
/// clock is resynced (machine too slow).
fn max_lag_cycles(timing: &Timing) -> u64 {
    u64::from(timing.clock_hz) / 10
}

pub enum Command {
    Reset,
    Step,
    Run,
    Pause,
    /// Stops the emulation: the machine is reset and stays idle until the
    /// next launch.
    Stop,
    SetRoms(Roms),
    /// Changes the video standard of the machine, which is reset (nothing
    /// happens if it already has it).
    SetVideoStandard(c64_core::VideoStandard),
    /// Changes the computer (C64 or C128), which is reset (nothing happens
    /// if it already is that one).
    SetMachine(c64_core::Machine),
    /// KB of RAM of a C16 (16, 32 or 64; ignored on other machines).
    SetTedRam(u16),
    /// Drive 8 of a C16 or Plus/4 is the 1551 on the parallel cable rather
    /// than the 1541 on the serial bus (decision 0023).
    Use1551(bool),
    /// Loads a PRG into RAM, sets PC to the entry point and pauses.
    LoadPrg(Vec<u8>),
    /// Restarts the C64 up to `READY.`, loads the PRG and launches it
    /// (`RUN` in the keyboard buffer, or a jump to the load address).
    RunPrg(Vec<u8>),
    /// Reset then run (cold start up to `READY.`).
    Restart,
    /// Puts a disk in drive 8 (D64 or G64 content, name shown), or takes it
    /// out.
    InsertDisk(Option<(Vec<u8>, String)>),
    /// Writes the disk of drive 8 to this file: G64 for a `.g64` path, D64
    /// otherwise.
    SaveDisk(std::path::PathBuf),
    /// Restarts the C64 with this disk in drive 8, types `LOAD"file",8,1`,
    /// then `RUN` (or a jump) once the program is loaded.
    RunDisk(DiskRun),
    /// Runs as fast as possible instead of at the PAL speed.
    Warp(bool),
    /// Switches drive 8 on or off.
    DrivePower(bool),
    /// Puts a tape in the datasette (name shown, first pulse), keys up, or
    /// takes it out.
    InsertTape(Option<(Tape, String, usize)>),
    /// Datasette keys.
    TapeKey(TapeKey),
    /// Plugs a cartridge in (file name shown), or takes it out, then
    /// restarts the C64 and runs it.
    InsertCartridge(Option<(c64_core::Cartridge, String)>),
    /// Presses the freeze button of the cartridge.
    FreezeCartridge,
    /// Presses its reset button: the C64 restarts, both RAMs keep their
    /// content.
    ResetCartridge,
    /// Writes the cartridge, with what was written in its flash, to this CRT
    /// file.
    SaveCartridge(std::path::PathBuf),
    /// Writes the tape to this TAP file.
    SaveTape(std::path::PathBuf),
    /// Restarts the C64 with this tape, types `LOAD`, presses PLAY, then
    /// `RUN` once the program is loaded.
    RunTape(Tape, String),
    /// Replaces the whole set of breakpoints (addresses and conditions).
    SetBreakpoints(BreakMap),
    /// Same for the BASIC lines (addresses of the tokenized lines).
    SetBasicBreakpoints(BasicBreakMap),
    SetMemoryBreakpoints(Vec<MemoryBreak>),
    /// Breakpoints on the 1541's processor (decision 0033).
    SetDriveBreakpoints(BreakMap),
    /// Steps the 1541's processor (the C64 runs along); only while paused.
    DriveStep(StepKind),
    /// Publish the 1541's processor and memory (its panels are open).
    DriveDebug(bool),
    /// Hit counters back to zero.
    ResetHits,
    /// Record the execution history (while the History panel is open).
    History(bool),
    /// Step that runs a JSR until it returns.
    StepOver,
    /// Runs until the current subroutine returns (RTS or RTI that goes back
    /// above the current stack).
    StepOut,
    /// Runs until one of these addresses (cursor line).
    RunTo(HashSet<u16>),
    /// Step in a BASIC program, line by line.
    BasicStep(StepKind),
    /// Runs until one of these BASIC lines (addresses of the tokenized lines).
    RunToBasic(HashSet<u16>),
    /// Keyboard: held keys (SHIFT forced or not).
    HeldKeys {
        keys: Vec<c64_core::keyboard::C64Key>,
        shift: Option<bool>,
    },
    /// Keyboard: successive key taps.
    TypeTaps(Vec<c64_core::keyboard::Tap>),
    /// Locking keys of the C128: CAPS LOCK and 40/80 DISPLAY (down = `true`).
    C128Locks {
        caps_lock: bool,
        display_80: bool,
    },
    /// RESTORE key.
    Restore(bool),
    /// Joystick of port 1 or 2: bits 0-4 = up, down, left, right, fire.
    Joystick(u8, u8),
    /// Potentiometers (POTX, POTY) of the device on port 1 or 2 (paddles,
    /// 1351 mouse); None: nothing there.
    Pots(u8, Option<[u8; 2]>),
    /// Light pen held in front of the screen: column and row of the image
    /// (decision 0016); None: it sees nothing.
    LightPen(Option<(usize, usize)>),
    /// Generation of the VIC-II (6569/6567R8 or 8565/8562).
    VicModel(c64_core::VicModel),
    /// Audio output (None: none, the SID does not compute its analog
    /// part).
    Audio(Option<crate::audio::AudioSink>),
    /// Sound muted (the SID keeps running).
    Mute(bool),
    SidModel(c64_core::sid::SidModel),
    /// Oscilloscope of the SID voices (SID window open).
    SidScope(bool),
    /// Picture of the 80-column screen of a C128 (its panel open).
    VdcScreen(bool),
    /// Writes a snapshot of the machine to this file.
    SaveState(std::path::PathBuf),
    /// Restores a snapshot (file content, name for the message).
    LoadState(Vec<u8>, String),
    /// Quick snapshot in the current slot: save, restore.
    QuickSave,
    QuickLoad,
    /// Current quick slot (0 to 9).
    SelectSlot(u8),
    /// Saves to or restores a quick slot, which becomes the current one.
    SaveSlot(u8),
    LoadSlot(u8),
    /// Folder where the quick slots are also written (the project's
    /// `.c64/snapshots/`); its slot files are read. None: in memory only.
    SnapshotFolder(Option<std::path::PathBuf>),
    /// Writes a snapshot of the machine to this file, with a thumbnail of
    /// the screen next to it (same name, `.png`).
    SaveNamedState(std::path::PathBuf),
    /// Rewind key held (true) or released (false): goes back through the
    /// history of the last seconds, step by step.
    Rewind(bool),
    /// Goes back this many seconds of C64 time.
    RewindBy(f64),
    /// Video recording: each finished VIC-II frame is sent to this channel
    /// (None: end of the recording, the channel is dropped).
    Record(Option<crate::video::FrameSink>),
    /// Writes a byte, only while paused: the program is never modified while
    /// it runs, and an idle machine has no state to edit.
    Poke(PokeTarget, u16, u8),
    /// Changes a register of the CPU (decision 0029); ignored unless paused.
    SetRegister(Register, u16),
    Shutdown,
    /// Makes the thread panic.
    #[cfg(test)]
    Crash,
}

/// Kind of step; the descriptions are those of a BASIC program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
    /// Next line executed, in a subroutine or not.
    Into,
    /// Next line of this subroutine (or of its caller, once it has returned).
    Over,
    /// Until `RETURN`.
    Out,
}

/// Line number of the BASIC program being executed; `None` at the prompt.
pub fn basic_line(ram: &[u8; 0x10000], machine: c64_core::Machine) -> Option<u16> {
    // The ROM puts $FF in the high byte in direct mode.
    let at = usize::from(machine.rom().curlin);
    (ram[at + 1] != 0xff).then(|| u16::from_le_bytes([ram[at], ram[at + 1]]))
}

/// BASIC statement about to be executed.
struct BasicStatement {
    /// Line number.
    number: u16,
    /// Address of the tokenized line, if this is its first statement.
    line_start: Option<u16>,
}

impl BasicStatement {
    fn under_pc(c: &C64) -> Option<Self> {
        // The ROM may be banked out: RAM code at the same address.
        let rom = c.rom();
        if c.cpu.pc != rom.basic_statement || c.peek(rom.basic_statement) != 0x6c {
            return None;
        }
        let ram = &c.mem.ram;
        let number = basic_line(ram, c.mem.machine())?;
        let txtptr = usize::from(rom.txtptr);
        // At the start of a line, the pointer is on the high byte of its
        // number, after the link; elsewhere, on a colon.
        let text = u16::from_le_bytes([ram[txtptr], ram[txtptr + 1]]);
        let start = text.wrapping_sub(3);
        let at = |offset: u16| ram[usize::from(start.wrapping_add(offset))];
        let is_start = u16::from_le_bytes([at(2), at(3)]) == number
            && ram[usize::from(start.wrapping_sub(1))] == 0;
        Some(Self {
            number,
            line_start: is_start.then_some(start),
        })
    }
}

/// Memory of `machine` as the watches and conditions of a BASIC program read
/// it: through its CPU, and in RAM for the variables (bank 1 for BASIC 7.0).
pub fn basic_memory<'a>(
    machine: c64_core::Machine,
    cpu: &'a dyn Fn(u16) -> u8,
    ram: &'a [u8; 0x10000],
    ram1: Option<&'a [u8; 0x10000]>,
) -> c64_toolchain::basic::inspect::Memory<'a> {
    use c64_toolchain::basic::{Dialect, inspect::Memory};
    let dialect = match machine {
        c64_core::Machine::C64 => Dialect::V2,
        c64_core::Machine::C128 => Dialect::V7,
        c64_core::Machine::C16 | c64_core::Machine::Plus4 => Dialect::V35,
    };
    Memory {
        dialect,
        cpu,
        ram: ram1.unwrap_or(ram),
    }
}

/// Number of `GOSUB` in progress, before a statement: the stack then holds
/// only the frames of the loops (18 bytes) and of the subroutines (5 bytes),
/// each one starting with the token of its keyword.
fn gosub_depth(c: &C64) -> usize {
    match c.mem.machine() {
        c64_core::Machine::C128 => return basic_stack_depth(&c.mem.ram[..], 0x7d, 0x09ff),
        m if m.has_ted() => return basic_stack_depth(&c.mem.ram[..], 0x7c, 0x07b0),
        _ => {}
    }
    const STACK_TOP: usize = 0x01fa;
    let mut depth = 0;
    let mut at = 0x0101 + usize::from(c.cpu.sp);
    while at <= STACK_TOP {
        match c.mem.ram[at] {
            0x81 => at += 18,
            0x8d => {
                depth += 1;
                at += 5;
            }
            _ => break,
        }
    }
    depth
}

/// The same for BASIC 7.0 (decision 0021) and 3.5 (decision 0022): their
/// frames are on a stack of their own, from `top` down to the address in
/// `pointer` (BASIC 7.0: $09FF and $7D/$7E in bank 0; BASIC 3.5: $07B0 and
/// $7C/$7D): `FOR` 18 bytes, `GOSUB` 5, `DO` 5.
fn basic_stack_depth(ram: &[u8], pointer: usize, top: usize) -> usize {
    let mut depth = 0;
    let mut at = usize::from(u16::from_le_bytes([ram[pointer], ram[pointer + 1]]));
    while at < top {
        match ram[at] {
            0x81 => at += 18,
            0x8d => {
                depth += 1;
                at += 5;
            }
            0xeb => at += 5,
            _ => break,
        }
    }
    depth
}

/// Where a step or a "run to cursor" ends in a BASIC program.
enum BasicGoal {
    Lines(HashSet<u16>),
    /// Kind of step, line number and `GOSUB` depth at the start; `None` if
    /// execution was in the middle of a statement.
    Step(StepKind, Option<(u16, usize)>),
}

impl BasicGoal {
    fn is_reached(&self, c: &C64, statement: &BasicStatement) -> bool {
        match self {
            Self::Lines(lines) => statement.line_start.is_some_and(|a| lines.contains(&a)),
            Self::Step(_, None) => true,
            Self::Step(kind, Some((number, depth))) => {
                let new_line = statement.number != *number || statement.line_start.is_some();
                match kind {
                    StepKind::Into => new_line,
                    StepKind::Over => new_line && gosub_depth(c) <= *depth,
                    StepKind::Out => gosub_depth(c) < *depth,
                }
            }
        }
    }
}

/// Keys of the datasette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TapeKey {
    Play,
    Record,
    Stop,
    Rewind,
    FastForward,
}

/// Loop of the KERNAL that waits after "FOUND" (tape), revisions 2 and 3.
/// Drive cycles the 1541 takes from its reset to its idle loop (its ROM
/// and RAM tests), with some margin.
const DRIVE_STARTED: u64 = 1_500_000;

const KERNAL_FOUND_WAIT: std::ops::RangeInclusive<u16> = 0xe4e2..=0xe4eb;

/// In warp, the VIC-II draws one frame in this many.
const WARP_DRAW_ONE_IN: u32 = 10;

/// What [`Command::RunDisk`] loads.
pub struct DiskRun {
    /// D64 or G64 content.
    pub image: Vec<u8>,
    pub disk_name: String,
    /// Name typed after LOAD (PETSCII).
    pub file: Vec<u8>,
    /// The program as it is on the disk, to check that it was loaded.
    pub prg: Vec<u8>,
}

/// Name to type after `LOAD` for a file: its characters, `?` (any
/// character) for those that cannot be typed.
pub fn load_pattern(raw_name: &[u8]) -> Vec<u8> {
    raw_name
        .iter()
        .take(16)
        .map(|&b| match b {
            b'"' => b'?',
            0x20..=0x5f => b,
            _ => b'?',
        })
        .collect()
}

#[cfg(test)]
#[test]
fn load_patterns() {
    assert_eq!(load_pattern(b"(B)OOT"), b"(B)OOT");
    assert_eq!(load_pattern(b"A\"B\xc1\x05"), b"A?B??");
    assert_eq!(load_pattern(&[b'X'; 20]).len(), 16);
}

/// Launch from a disk or a tape, until the program is loaded.
struct Autostart {
    /// The program as it is on the disk, to check it; `None` (a tape):
    /// BASIC program, RUN.
    prg: Option<Vec<u8>>,
    /// Given up after this cycle.
    deadline: u64,
}

/// Register changed by [`Command::SetRegister`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Register {
    Pc,
    A,
    X,
    Y,
    Sp,
    P,
}

impl Register {
    /// Largest value the register holds.
    pub fn max(self) -> u16 {
        match self {
            Register::Pc => 0xffff,
            _ => 0xff,
        }
    }
}

/// Memory written by [`Command::Poke`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PokeTarget {
    /// The 64 KB of RAM (bank 0 of a C128), including under the ROMs and
    /// the I/O.
    Ram,
    /// RAM bank 1 of a C128.
    Ram1,
    /// The RAM the CPU sees at that address (bank and relocated pages of a
    /// C128 applied).
    CpuRam,
    /// Color RAM ($D800-$DBFF), 4 bits wide.
    ColorRam,
    /// RAM of the 1541 ($0000-$07FF and its mirrors).
    DriveRam,
}

/// The 1541's processor and memory for its panels (decision 0033).
pub struct DriveDebug {
    pub cpu: CpuState,
    /// Copy taken at a stop on the drive (`false`: the live drive).
    pub stopped: bool,
    /// The 64 KB as the drive's processor sees them.
    pub mem: Box<[u8; 0x10000]>,
    pub view: c64_core::drive::DriveView,
}

impl DriveDebug {
    fn of(drive: &c64_core::drive::Drive) -> Self {
        let (capture, stopped) = match drive.captures().first() {
            Some(c) => (c.clone(), true),
            None => (drive.snapshot(), false),
        };
        let mut mem = Box::new([0; 0x10000]);
        for (addr, byte) in mem.iter_mut().enumerate() {
            *byte = drive.peek_capture(&capture, addr as u16);
        }
        Self {
            cpu: capture.cpu.state(),
            stopped,
            mem,
            view: capture.view,
        }
    }
}

/// End of a step of the 1541 (decision 0033), tested before each of its
/// instructions.
#[derive(Clone, Copy, Debug)]
enum DriveGoal {
    /// The next instruction (`skip`: not the one about to run).
    Into { skip: bool },
    /// The return address of a `JSR`.
    Over(u16),
    /// After an `RTS`/`RTI` that lifts the stack above `sp`.
    Out { sp: u8, returned: bool },
}

impl DriveGoal {
    fn reached(&mut self, cpu: &c64_core::Cpu, peek: &dyn Fn(u16) -> u8) -> bool {
        match self {
            Self::Into { skip } => !std::mem::take(skip),
            Self::Over(at) => cpu.pc == *at,
            Self::Out { sp, returned } => {
                let done = *returned && cpu.sp > *sp;
                *returned = matches!(peek(cpu.pc), RTS | RTI);
                done
            }
        }
    }
}

/// A drive breakpoint at the drive's PC whose condition is true (hit
/// counted).
fn drive_hit(
    bps: &BreakMap,
    hits: &Mutex<HashMap<HitKey, u32>>,
    cpu: &c64_core::Cpu,
    peek: &dyn Fn(u16) -> u8,
) -> bool {
    let Some(brk) = bps.get(&cpu.pc) else {
        return false;
    };
    let regs = Registers {
        a: cpu.a,
        x: cpu.x,
        y: cpu.y,
        sp: cpu.sp,
        pc: cpu.pc,
        p: cpu.p,
    };
    let mut hits = hits.lock().expect("drive hits");
    count(brk, HitKey::Drive(cpu.pc), &mut hits, |e: &Expr| {
        e.is_true(&regs, peek)
    })
    .is_some()
}

/// What the CPU of the machine sees at each address. The map only changes from
/// a page to the next, except in the last one (I/O of the TED machines, MMU
/// of the C128).
#[derive(Clone)]
pub struct RegionMap {
    pages: [c64_core::Region; 256],
    last_page: [c64_core::Region; 256],
}

impl RegionMap {
    fn of(c64: &C64) -> Self {
        Self {
            pages: std::array::from_fn(|page| c64.mem.region((page as u16) << 8)),
            last_page: std::array::from_fn(|low| c64.mem.region(0xff00 | low as u16)),
        }
    }

    pub fn at(&self, addr: u16) -> c64_core::Region {
        let [page, low] = addr.to_be_bytes();
        if page == 0xff {
            self.last_page[usize::from(low)]
        } else {
            self.pages[usize::from(page)]
        }
    }
}

/// State published for the interface.
#[derive(Clone)]
pub struct Snapshot {
    /// Incremented on each publication.
    pub version: u64,
    pub running: bool,
    /// Idle machine: never launched, or stopped (not just paused).
    pub idle: bool,
    /// The machine waits for a line in its screen editor (BASIC prompt, `INPUT`).
    pub editing: bool,
    pub cpu: CpuState,
    /// Raw RAM content.
    pub ram: Box<[u8; 0x10000]>,
    /// RAM bank 1 of a C128.
    pub ram1: Option<Box<[u8; 0x10000]>>,
    /// Memory as the CPU sees it (ROM and I/O depending on banking).
    pub cpu_view: Box<[u8; 0x10000]>,
    /// What is behind each address of `cpu_view`.
    pub regions: RegionMap,
    pub port_ddr: u8,
    pub port_data: u8,
    pub port_read: u8,
    /// Effective LORAM/HIRAM/CHAREN bits.
    pub banking: u8,
    pub roms: RomPresence,
    pub machine: c64_core::Machine,
    /// Keys down in the keyboard matrix, column by column, and the RESTORE
    /// line (virtual keyboard, decision 0015).
    /// Keys down, column by column: 8 columns, and 3 more on a C128.
    pub key_matrix: [u8; c64_core::keyboard::MATRIX_COLUMNS],
    /// C128 locking keys down: CAPS LOCK, 40/80 DISPLAY.
    pub c128_locks: (bool, bool),
    pub restore: bool,
    /// Timing of the machine (video standard, clock, frame size).
    pub timing: &'static Timing,
    /// Generation of the VIC-II.
    pub vic_model: c64_core::VicModel,
    /// VIC-II beam position.
    pub raster_line: u16,
    pub raster_cycle: u8,
    /// Last VIC-II frame (color indexes) and its number.
    pub frame: Vec<u8>,
    /// Frame being drawn (see `Vic::frame_in_progress`), only when stopped:
    /// while running it has no stable meaning.
    pub frame_in_progress: Option<Vec<u8>>,
    pub frame_count: u64,
    /// Last message of the thread (PRG loaded, error...), repeated in each
    /// publication: it is new when `message_id` changes (a publication can
    /// replace another before the interface reads it).
    pub message: Option<(String, bool)>,
    pub message_id: u64,
    /// Incremented each time execution stops on an instruction (step,
    /// breakpoint, end of a step over): the editor follows the PC.
    pub stop_id: u64,
    /// Breakpoint on which execution has just stopped.
    pub break_hit: Option<u16>,
    /// State of the 3 SID voices and of the filter.
    pub sid_voices: [c64_core::sid::VoiceView; 3],
    pub sid_filter: c64_core::sid::FilterView,
    /// Oscilloscope of each voice (empty if the SID window is closed).
    pub sid_scope: [Vec<i16>; 3],
    /// 80-column screen of a C128, drawn only while its panel is open.
    pub vdc_frame: Option<Arc<c64_core::vdc::VdcFrame>>,
    /// Quick slots that hold a snapshot, and the current slot.
    pub slots: [Option<crate::rewind::SlotInfo>; crate::rewind::SLOTS],
    pub slot: u8,
    /// Seconds of C64 time the rewind history goes back.
    pub rewind_seconds: f64,
    /// Rewind key held.
    pub rewinding: bool,
    /// Drive 8, if its ROM is there, and the name of its disk.
    pub drive: Option<c64_core::drive::DriveView>,
    /// Drive 8 switched on.
    pub drive_on: bool,
    /// Drive 8 is a 1551 (C16, Plus/4) and not the 1541.
    pub drive_1551: bool,
    pub disk_name: Option<String>,
    /// The datasette, and the name of its tape.
    pub datasette: c64_core::tape::DatasetteView,
    /// The cartridge plugged in, and its EXROM and GAME lines.
    pub cartridge: Option<CartridgeView>,
    pub cart_lines: c64_core::CartLines,
    pub tape_name: Option<String>,
    /// Warp asked for, and running fast right now (warp, or loading at
    /// launch).
    pub warp: bool,
    pub fast: bool,
    /// Hit counters of the breakpoints.
    pub hits: HashMap<HitKey, u32>,
    /// Execution history, oldest first (empty unless recorded).
    pub history: Vec<Trace>,
    /// VIC-II registers $D000-$D02E as read without side effects.
    pub vic_regs: [u8; VIC_REGS],
    /// The TED and the ROM map of a C16 or Plus/4.
    pub ted: Option<c64_core::ted::TedView>,
    /// Start of the 16 KB bank seen by the VIC-II (CIA 2 port A).
    pub vic_bank: u16,
    /// Colour RAM (low 4 bits significant).
    pub color_ram: Box<[u8; 0x400]>,
    /// The 1541's processor and memory, while its panels are open.
    pub drive_debug: Option<Arc<DriveDebug>>,
    /// Execution stopped on the 1541: its PC at the stop.
    pub drive_stop: Option<u16>,
}

/// Number of VIC-II registers copied into the snapshot.
pub const VIC_REGS: usize = 0x2f;

impl Snapshot {
    fn capture(c64: &C64, version: u64, running: bool, message: Option<(String, bool)>) -> Self {
        Self {
            version,
            running,
            idle: false,
            editing: false,
            cpu: c64.cpu_state(),
            ram: c64.mem.ram.clone(),
            ram1: c64.mem.c128.as_ref().map(|c| c.ram1.clone()),
            cpu_view: c64.mem.cpu_view(),
            regions: RegionMap::of(c64),
            port_ddr: c64.mem.port_ddr,
            port_data: c64.mem.port_data,
            port_read: c64.mem.port_read(),
            banking: c64.mem.banking(),
            roms: c64.mem.rom_presence(),
            machine: c64.mem.machine(),
            key_matrix: c64.mem.keyboard.lines(),
            c128_locks: (c64.mem.keyboard.caps_lock, c64.mem.keyboard.display_80),
            restore: c64.mem.keyboard.restore(),
            timing: c64.timing(),
            vic_model: c64.mem.vic.model(),
            raster_line: c64.mem.beam().0,
            raster_cycle: c64.mem.beam().1,
            frame: c64.mem.frame().to_vec(),
            frame_in_progress: (!running).then(|| c64.mem.frame_in_progress()),
            frame_count: c64.mem.frame_count(),
            message,
            message_id: 0,
            stop_id: 0,
            break_hit: None,
            sid_voices: std::array::from_fn(|v| c64.mem.sid.voice_view(v)),
            sid_filter: c64.mem.sid.filter_view(),
            sid_scope: std::array::from_fn(|v| c64.mem.sid.scope(v)),
            vdc_frame: None,
            slots: [None; crate::rewind::SLOTS],
            slot: 0,
            rewind_seconds: 0.0,
            rewinding: false,
            drive: match c64.mem.d1551() {
                Some(d) => Some(d.view()),
                None => c64.mem.any_drive().map(|d| d.view()),
            },
            drive_1551: c64.mem.d1551().is_some(),
            drive_on: c64.mem.d1551().is_some() || c64.mem.drive_power(),
            disk_name: None,
            datasette: c64.mem.datasette.view(),
            tape_name: None,
            cartridge: c64.mem.cartridge().map(|c| CartridgeView {
                name: String::new(),
                kind: c.kind().name(),
                bank: c.state().bank,
                banks: c.banks(),
                can_freeze: c.kind().can_freeze(),
                writable: c.kind().writable(),
                modified: c.modified,
            }),
            cart_lines: c64.mem.cart_lines(),
            warp: false,
            fast: false,
            hits: HashMap::new(),
            history: Vec::new(),
            vic_regs: std::array::from_fn(|r| c64.mem.vic.peek(0xd000 + r as u16)),
            ted: c64.mem.ted_view(),
            vic_bank: c64.mem.vic_bank(),
            color_ram: c64.mem.color_ram.clone(),
            drive_debug: None,
            drive_stop: c64
                .mem
                .any_drive()
                .and_then(|d| d.captures().first())
                .map(|c| c.cpu.pc),
        }
    }
}

/// A cartridge on the expansion port, for the interface.
#[derive(Clone, Debug)]
pub struct CartridgeView {
    /// File name.
    pub name: String,
    /// Hardware type.
    pub kind: &'static str,
    pub bank: u8,
    pub banks: usize,
    /// It has a freeze button, and a reset button.
    pub can_freeze: bool,
    /// Programs write its flash: it can be saved.
    pub writable: bool,
    /// Its flash was written since it was plugged in or saved.
    pub modified: bool,
}

pub struct Emulator {
    tx: Sender<Command>,
    shared: Arc<Mutex<Snapshot>>,
    /// The thread ended by a panic.
    crashed: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Emulator {
    /// Starts the thread, machine stopped: the emulation only runs on demand
    /// (Run, Step, Build and run). `repaint` is called after each
    /// publication.
    pub fn start(roms: Roms, repaint: impl Fn() + Send + 'static) -> Self {
        let mut c64 = C64::with_roms(roms);
        // Drive 8 starts switched off: most programs do without it, and the
        // emulation runs faster. Inserting a disk switches it on.
        c64.mem.set_drive_power(false);
        let mut first = Snapshot::capture(&c64, 0, false, None);
        first.idle = true;
        let shared = Arc::new(Mutex::new(first));
        let (tx, rx) = mpsc::channel();
        let thread_shared = shared.clone();
        let crashed = Arc::new(AtomicBool::new(false));
        let thread_crashed = crashed.clone();
        let thread = std::thread::Builder::new()
            .name("emulator".into())
            .spawn(move || {
                let worker = Worker::new(c64, rx, thread_shared, thread_crashed, Box::new(repaint));
                worker.run()
            })
            .expect("spawning the emulator thread");
        Self {
            tx,
            shared,
            crashed,
            thread: Some(thread),
        }
    }

    /// Nothing happens once the thread has crashed (see [`Self::has_crashed`]).
    pub fn send(&self, cmd: Command) {
        let _ = self.tx.send(cmd);
    }

    /// The thread panicked: the last snapshot stays, the commands are lost.
    pub fn has_crashed(&self) -> bool {
        self.crashed.load(Ordering::Acquire)
    }

    /// Copy of the current snapshot.
    pub fn snapshot(&self) -> Snapshot {
        self.shared.lock().expect("snapshot").clone()
    }

    /// Version of the snapshot, without copying it.
    pub fn version(&self) -> u64 {
        self.shared.lock().expect("snapshot").version
    }
}

impl Drop for Emulator {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Shutdown);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Worker {
    c64: C64,
    /// Draw the 80-column screen at each publication.
    vdc_screen: bool,
    rx: Receiver<Command>,
    shared: Arc<Mutex<Snapshot>>,
    crashed: Arc<AtomicBool>,
    repaint: Box<dyn Fn() + Send>,
    running: bool,
    /// Idle machine (see `Snapshot::idle`).
    idle: bool,
    /// Last cycle where the machine was seen waiting for a key in its screen editor.
    editor_seen: Option<u64>,
    version: u64,
    message: Option<(String, bool)>,
    /// Last published message and its number.
    last_message: Option<(String, bool)>,
    message_id: u64,
    /// Clock reference point: (instant, CPU cycles at that instant).
    clock_origin: (Instant, u64),
    breakpoints: BreakMap,
    basic_breakpoints: BasicBreakMap,
    memory_breakpoints: Vec<MemoryBreak>,
    hits: HashMap<HitKey, u32>,
    /// Execution history, while recorded.
    history: Option<VecDeque<Trace>>,
    /// End of the BASIC step in progress.
    basic_goal: Option<BasicGoal>,
    /// Temporary stops: return of the JSR (step over), cursor line.
    temp_break: HashSet<u16>,
    /// Step out in progress: stack pointer at the start.
    step_out: Option<u8>,
    /// The last executed instruction was an RTS or an RTI.
    last_was_return: bool,
    /// Ignore the breakpoint under the PC when resuming.
    skip_first: bool,
    stop_id: u64,
    break_hit: Option<u16>,
    audio: Option<crate::audio::AudioSink>,
    muted: bool,
    /// Quick slots, current slot, folder where they are also written.
    slots: [Option<crate::rewind::Slot>; crate::rewind::SLOTS],
    slot: u8,
    snapshot_dir: Option<std::path::PathBuf>,
    /// Snapshots of the last seconds.
    rewind: crate::rewind::History,
    /// Rewind key held: the machine ran before (it resumes on release),
    /// time of the last step back.
    rewinding: Option<(bool, Instant)>,
    /// Video recording in progress and number of the last frame sent.
    recorder: Option<crate::video::FrameSink>,
    /// Sound of the recording since its last frame.
    recorded_sound: Vec<f32>,
    /// Samples per second made by the sound chip (0: none).
    sample_rate: u32,
    recorded_frame: u64,
    disk_name: Option<String>,
    tape_name: Option<String>,
    cart_name: Option<String>,
    warp: bool,
    /// Running fast during the current slice.
    fast: bool,
    autostart: Option<Autostart>,
    /// 1541 debugging (decision 0033): its breakpoints and their hits, the
    /// step in progress, the watch to install again, the panels open.
    drive_breakpoints: Arc<BreakMap>,
    drive_hits: Arc<Mutex<HashMap<HitKey, u32>>>,
    drive_goal: Option<DriveGoal>,
    drive_watch_changed: bool,
    drive_debug: bool,
}

/// A panic of the thread is told to the interface (decision 0050).
impl Drop for Worker {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.crashed.store(true, Ordering::Release);
            (self.repaint)();
        }
    }
}

impl Worker {
    fn new(
        c64: C64,
        rx: Receiver<Command>,
        shared: Arc<Mutex<Snapshot>>,
        crashed: Arc<AtomicBool>,
        repaint: Box<dyn Fn() + Send>,
    ) -> Self {
        let cycles = c64.cpu.cycles;
        Self {
            c64,
            vdc_screen: false,
            rx,
            shared,
            crashed,
            repaint,
            running: false,
            idle: true,
            editor_seen: None,
            version: 0,
            message: None,
            last_message: None,
            message_id: 0,
            clock_origin: (Instant::now(), cycles),
            breakpoints: BreakMap::new(),
            basic_breakpoints: BasicBreakMap::new(),
            memory_breakpoints: Vec::new(),
            hits: HashMap::new(),
            history: None,
            basic_goal: None,
            temp_break: HashSet::new(),
            step_out: None,
            last_was_return: false,
            skip_first: false,
            stop_id: 0,
            break_hit: None,
            audio: None,
            muted: false,
            slots: std::array::from_fn(|_| None),
            slot: 0,
            snapshot_dir: None,
            rewind: crate::rewind::History::default(),
            rewinding: None,
            recorder: None,
            recorded_sound: Vec::new(),
            sample_rate: 0,
            recorded_frame: 0,
            disk_name: None,
            tape_name: None,
            cart_name: None,
            warp: false,
            fast: false,
            autostart: None,
            drive_breakpoints: Arc::new(BreakMap::new()),
            drive_hits: Arc::default(),
            drive_goal: None,
            drive_watch_changed: false,
            drive_debug: false,
        }
    }

    /// Sends the last finished frame to the video recording, if it is
    /// new.
    fn record_frame(&mut self) {
        let Some(sink) = &self.recorder else { return };
        let count = self.c64.mem.frame_count();
        if count == self.recorded_frame {
            return;
        }
        self.recorded_frame = count;
        let capture = crate::video::Capture {
            frame: self.c64.mem.frame().to_vec(),
            samples: std::mem::take(&mut self.recorded_sound),
            rate: self.sample_rate,
        };
        if sink.send(capture).is_err() {
            // The writer thread stopped (error): the interface reports
            // it.
            self.recorder = None;
        }
    }

    /// Makes the sound the sound card takes or, without one, the sound a recording needs.
    fn update_sample_rate(&mut self) {
        let rate = match (&self.audio, &self.recorder) {
            (Some(sink), _) => sink.sample_rate,
            (None, Some(_)) => RECORDING_SAMPLE_RATE,
            (None, None) => 0,
        };
        if rate != self.sample_rate {
            self.sample_rate = rate;
            self.c64.mem.set_sample_rate(rate);
        }
    }

    /// Restores a snapshot; running or paused is kept.
    fn load_state(&mut self, data: &[u8], name: &str) {
        let before = self.screen_kind();
        let loaded = if c64_core::vsf::is_vsf(data) {
            self.c64.load_vsf(data)
        } else {
            self.c64.load_state(data)
        };
        match loaded {
            Ok(warnings) => {
                self.arm_access_log();
                self.resync_clock();
                let stopped = self.screen_changed(before);
                if let Some(sink) = &self.audio {
                    sink.clear();
                }
                if !self.running {
                    // The editor follows the new PC.
                    self.stopped(None);
                }
                let mut text = tr!("Snapshot restored: {name}.", name = name);
                for w in &warnings {
                    text.push(' ');
                    text.push_str(&tr!("Warning: {warning}.", warning = w));
                }
                if let Some(stopped) = stopped {
                    text.push(' ');
                    text.push_str(&stopped);
                }
                self.message = Some((text, !warnings.is_empty()));
            }
            Err(e) => self.message = Some((tr!("{name}: {error}", name = name, error = e), true)),
        }
    }

    /// Writes a snapshot and its thumbnail (the last frame, same name with
    /// `.png`).
    fn write_state(&self, path: &std::path::Path, data: &[u8]) -> Result<(), String> {
        let cannot = |e: &dyn std::fmt::Display| {
            tr!(
                "Cannot write {path}: {error}",
                path = path.display(),
                error = e
            )
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| cannot(&e))?;
        }
        crate::safe_write::write_atomic(path, data).map_err(|e| cannot(&e))?;
        let width = self.c64.timing().frame_width;
        let palette: &[[u8; 3]] = if self.c64.mem.ted.is_some() {
            &*c64_core::ted::PALETTE
        } else {
            &c64_debug::PALETTE
        };
        crate::rewind::write_thumbnail(
            &path.with_extension("png"),
            self.c64.mem.frame(),
            width,
            palette,
        )
        .map_err(|e| cannot(&e))
    }

    /// Saves the machine in quick slot `n`, which becomes the current one
    /// (and in the project, if there is one).
    fn save_slot(&mut self, n: u8) {
        let n = n.min(crate::rewind::SLOTS as u8 - 1);
        self.slot = n;
        let cycles = self.c64.cpu.cycles;
        let state = self.c64.save_state();
        let mut text = tr!(
            "Snapshot saved to slot {slot}, cycle {cycles}.",
            slot = n,
            cycles = cycles
        );
        let mut error = false;
        if let Some(dir) = &self.snapshot_dir {
            let path = dir.join(crate::rewind::slot_file(usize::from(n)));
            if let Err(e) = self.write_state(&path, &state) {
                text.push(' ');
                text.push_str(&e);
                error = true;
            }
        }
        self.slots[usize::from(n)] = Some(crate::rewind::Slot {
            state,
            info: crate::rewind::SlotInfo {
                cycles,
                taken: std::time::SystemTime::now(),
            },
        });
        self.message = Some((text, error));
    }

    /// Restores quick slot `n`, which becomes the current one.
    fn load_slot(&mut self, n: u8) {
        let n = n.min(crate::rewind::SLOTS as u8 - 1);
        self.slot = n;
        match self.slots[usize::from(n)].take() {
            Some(slot) => {
                let name = tr!(
                    "slot {slot} (cycle {cycles})",
                    slot = n,
                    cycles = slot.info.cycles
                );
                self.load_state(&slot.state, &name);
                self.slots[usize::from(n)] = Some(slot);
            }
            None => {
                self.message = Some((tr!("Slot {slot} is empty.", slot = n), true));
            }
        }
    }

    /// Quick slots written to `dir` too; the slot files already there are
    /// read (the others are emptied).
    fn set_snapshot_folder(&mut self, dir: Option<std::path::PathBuf>) {
        if dir == self.snapshot_dir {
            return;
        }
        self.slots = std::array::from_fn(|n| {
            let path = dir.as_ref()?.join(crate::rewind::slot_file(n));
            let state = std::fs::read(&path).ok()?;
            let cycles = c64_core::snapshot::cycles_of(&state)?;
            let taken = std::fs::metadata(&path)
                .and_then(|m| m.modified())
                .unwrap_or_else(|_| std::time::SystemTime::now());
            Some(crate::rewind::Slot {
                state,
                info: crate::rewind::SlotInfo { cycles, taken },
            })
        });
        self.snapshot_dir = dir;
    }

    /// Goes back at least `cycles` through the rewind history. Returns the
    /// cycles gone back (0: no history).
    fn step_back(&mut self, cycles: u64) -> u64 {
        let now = self.c64.cpu.cycles;
        let Some((at, state)) = self.rewind.back_to(now.saturating_sub(cycles)) else {
            return 0;
        };
        if at >= now {
            return 0;
        }
        if self.c64.load_state(state).is_err() {
            self.rewind.clear();
            return 0;
        }
        self.arm_access_log();
        self.resync_clock();
        if let Some(sink) = &self.audio {
            sink.clear();
        }
        self.c64.mem.take_samples();
        now - at
    }

    /// Keeps a snapshot for the rewind history when one is due.
    fn record_history(&mut self) {
        let cycles = self.c64.cpu.cycles;
        let step = (crate::rewind::STEP_SECONDS * f64::from(self.c64.timing().clock_hz)) as u64;
        if self.rewind.due(cycles, step) {
            self.rewind.push(cycles, self.c64.save_state());
        }
    }

    /// Sends what the SID produced to the sound card, and to the video recording: that one
    /// also when the sound is muted, which is only for the ears.
    fn flush_audio(&mut self) {
        let samples = self.c64.mem.take_samples();
        if self.recorder.is_some() {
            self.recorded_sound.extend(&samples);
        }
        // In warp, the sound would come faster than it is played: dropped.
        if let Some(sink) = &self.audio
            && !self.muted
            && !self.fast
        {
            sink.push(&samples);
        }
    }

    /// The machine is in its screen editor. It leaves the loop that waits for a key for each
    /// interrupt and each key typed: a short absence does not count.
    fn is_editing(&self) -> bool {
        let absence = u64::from(self.c64.timing().clock_hz) / EDITOR_ABSENCE_PART;
        self.editor_seen
            .and_then(|seen| self.c64.cpu.cycles.checked_sub(seen))
            .is_some_and(|cycles| cycles <= absence)
    }

    fn publish(&mut self) {
        self.version += 1;
        let mut snap = Snapshot::capture(&self.c64, self.version, self.running, None);
        if let Some(m) = self.message.take() {
            self.message_id += 1;
            self.last_message = Some(m);
        }
        snap.message = self.last_message.clone();
        snap.message_id = self.message_id;
        snap.stop_id = self.stop_id;
        snap.break_hit = self.break_hit;
        snap.slots = std::array::from_fn(|n| self.slots[n].as_ref().map(|s| s.info));
        snap.slot = self.slot;
        let timing = self.c64.timing();
        snap.rewind_seconds =
            self.rewind.span(self.c64.cpu.cycles) as f64 / f64::from(timing.clock_hz);
        snap.rewinding = self.rewinding.is_some();
        snap.idle = self.idle && !self.running;
        snap.editing = self.is_editing();
        snap.disk_name = self.disk_name.clone();
        snap.tape_name = self.tape_name.clone();
        if let (Some(c), Some(name)) = (&mut snap.cartridge, &self.cart_name) {
            c.name = name.clone();
        }
        snap.warp = self.warp;
        snap.fast = self.fast && self.running;
        snap.hits = self.hits.clone();
        snap.hits
            .extend(self.drive_hits.lock().expect("drive hits").iter());
        if self.drive_debug
            && let Some(d) = self.c64.mem.any_drive()
        {
            snap.drive_debug = Some(Arc::new(DriveDebug::of(d)));
        }
        if self.vdc_screen
            && let Some(c) = &self.c64.mem.c128
        {
            snap.vdc_frame = Some(Arc::new(c.vdc.render(self.c64.mem.vic.frame_count())));
        }
        if let Some(history) = &self.history {
            snap.history = history.iter().copied().collect();
        }
        *self.shared.lock().expect("snapshot") = snap;
        (self.repaint)();
    }

    /// Execution stops on an instruction: the interface must follow the PC.
    fn stopped(&mut self, breakpoint: Option<u16>) {
        self.running = false;
        // The sound stops with the machine.
        if let Some(sink) = &self.audio {
            sink.clear();
        }
        self.basic_goal = None;
        self.temp_break.clear();
        self.step_out = None;
        if self.drive_goal.take().is_some() {
            self.drive_watch_changed = true;
        }
        self.stop_id += 1;
        self.break_hit = breakpoint;
        // Accesses already checked: not again when resuming.
        if let Some(log) = &mut self.c64.cpu.accesses {
            log.list.clear();
        }
    }

    /// Records the memory accesses of each instruction only if a memory
    /// breakpoint needs them.
    fn arm_access_log(&mut self) {
        let wanted = !self.memory_breakpoints.is_empty();
        if wanted != self.c64.cpu.accesses.is_some() {
            self.c64.cpu.accesses = wanted.then(c64_core::AccessLog::default);
        }
    }

    /// The instruction under the PC goes into the history (it runs without
    /// the check before each instruction: a step, or the first one resumed).
    fn trace_next(&mut self) {
        if let Some(history) = &mut self.history {
            push_trace(history, &self.c64);
        }
    }

    /// Starts running (resuming without stopping on the breakpoint under the
    /// PC if `resume`).
    fn start_running(&mut self, resume: bool) {
        self.release_drive();
        if !self.c64.cpu.jammed {
            self.running = true;
            self.skip_first = resume;
            self.break_hit = None;
            self.resync_clock();
        }
    }

    /// The copies of a stop on the drive are dropped: the machine runs again
    /// from the real drive (decision 0033).
    fn release_drive(&mut self) {
        if let Some(d) = self.c64.mem.any_drive_mut() {
            d.clear_captures();
        }
    }

    /// Installs (or removes) the drive's watch: its breakpoints and the step
    /// in progress. Again when the drive was replaced (snapshot, ROMs).
    fn arm_drive(&mut self) {
        let wanted = !self.drive_breakpoints.is_empty() || self.drive_goal.is_some();
        let changed = std::mem::take(&mut self.drive_watch_changed);
        let Some(d) = self.c64.mem.any_drive_mut() else {
            return;
        };
        if !changed && d.has_watch() == wanted {
            return;
        }
        if !wanted {
            d.set_watch(None);
            return;
        }
        let (bps, hits, mut goal) = (
            self.drive_breakpoints.clone(),
            self.drive_hits.clone(),
            self.drive_goal,
        );
        d.set_watch(Some(Box::new(move |cpu, peek| {
            let reached = goal.as_mut().is_some_and(|g| g.reached(cpu, peek));
            drive_hit(&bps, &hits, cpu, peek) || reached
        })));
    }

    /// The drive copied itself at a stop: execution stops there.
    fn drive_stopped(&mut self) {
        let pc = self
            .c64
            .mem
            .any_drive()
            .and_then(|d| d.captures().first())
            .map(|c| c.cpu.pc);
        let out = matches!(self.drive_goal, Some(DriveGoal::Out { .. }));
        self.stopped(None);
        let Some(pc) = pc else { return };
        self.message = if let Some(brk) = self.drive_breakpoints.get(&pc) {
            let addr = format!("${pc:04X}");
            Some((
                match &brk.condition {
                    None => tr!("1541 breakpoint reached at {addr}.", addr = addr),
                    Some(c) => tr!(
                        "1541 breakpoint reached at {addr} (condition {condition}).",
                        addr = addr,
                        condition = c.text()
                    ),
                },
                false,
            ))
        } else if out {
            Some((tr!("1541: returned from the subroutine.").into(), false))
        } else {
            None
        };
    }

    /// Stops after an instruction run alone: on the drive if it stopped
    /// during it.
    fn after_single_step(&mut self) {
        let on_drive = self
            .c64
            .mem
            .any_drive()
            .is_some_and(|d| !d.captures().is_empty());
        if on_drive {
            self.drive_stopped();
        } else {
            self.stopped(None);
        }
    }

    /// One step of the drive's processor: along the instructions it ran
    /// after the stop first, then by running the machine (decision 0033).
    fn drive_step(&mut self, kind: StepKind) {
        if self.running || self.idle {
            return;
        }
        let Some(d) = self.c64.mem.drive.as_deref() else {
            self.message = Some((tr!("Drive 8 is switched off.").into(), true));
            return;
        };
        let captures = d.captures();
        let stopped = !captures.is_empty();
        let current = captures.first().cloned().unwrap_or_else(|| d.snapshot());
        let pc = current.cpu.pc;
        let opcode = d.peek_capture(&current, pc);
        let mut goal = match kind {
            StepKind::Into => DriveGoal::Into { skip: !stopped },
            StepKind::Over if opcode == 0x20 => DriveGoal::Over(pc.wrapping_add(3)),
            StepKind::Over => DriveGoal::Into { skip: !stopped },
            StepKind::Out => DriveGoal::Out {
                sp: current.cpu.sp,
                returned: stopped && matches!(opcode, RTS | RTI),
            },
        };
        // The live drive has not run the instruction under its PC yet: the
        // goal sees it first (`skip`, `returned` above).
        let found = captures.iter().skip(1).position(|c| {
            let peek = |a| d.peek_capture(c, a);
            let reached = goal.reached(&c.cpu, &peek);
            drive_hit(&self.drive_breakpoints, &self.drive_hits, &c.cpu, &peek) || reached
        });
        if let Some(i) = found {
            let d = self.c64.mem.drive.as_deref_mut().expect("drive");
            for _ in 0..=i {
                d.advance_capture();
            }
            self.drive_goal = Some(goal);
            self.drive_stopped();
            return;
        }
        self.start_running(true);
        self.drive_goal = Some(goal);
        self.drive_watch_changed = true;
    }

    fn resync_clock(&mut self) {
        self.clock_origin = (Instant::now(), self.c64.cpu.cycles);
    }

    /// What a video recording depends on: TED or VIC-II (colors), and the
    /// standard (size of the frames).
    fn screen_kind(&self) -> (bool, c64_core::VideoStandard) {
        (self.c64.mem.machine().has_ted(), self.c64.timing().standard)
    }

    /// After something that may have changed the kind of screen (it was
    /// `before`): a video recording, made for the old one, ends. Returns the
    /// sentence that says so.
    fn screen_changed(&mut self, before: (bool, c64_core::VideoStandard)) -> Option<String> {
        let now = self.screen_kind();
        if now == before || self.recorder.take().is_none() {
            return None;
        }
        Some(if now.0 == before.0 {
            tr!("Video recording stopped: the video standard has changed.").into()
        } else {
            tr!("Video recording stopped: the machine has changed.").into()
        })
    }

    /// Switches the machine to `standard` (reset); running or idle is kept.
    fn set_video_standard(&mut self, standard: c64_core::VideoStandard) {
        let before = self.screen_kind();
        if standard == before.1 {
            return;
        }
        self.c64.set_video_standard(standard);
        self.resync_clock();
        if let Some(sink) = &self.audio {
            sink.clear();
        }
        let mut text = tr!("C64 switched to {standard}.", standard = standard.name());
        if let Some(stopped) = self.screen_changed(before) {
            text.push(' ');
            text.push_str(&stopped);
        }
        self.message = Some((text, false));
        if !self.running && !self.idle {
            self.stopped(None);
        }
    }

    /// Is there a KERNAL to boot? A C128 always has its own (the machine
    /// cannot become a C128 without its ROMs).
    fn has_kernal(&self) -> bool {
        let machine = self.c64.mem.machine();
        machine == c64_core::Machine::C128
            || machine.has_ted()
            || self.c64.mem.rom_presence().kernal
    }

    fn set_machine(&mut self, machine: c64_core::Machine) {
        if machine == self.c64.mem.machine() {
            return;
        }
        let before = self.screen_kind();
        self.message = Some(match self.c64.set_machine(machine) {
            Ok(()) => {
                // The clock may run at another speed.
                self.resync_clock();
                let stopped = self.screen_changed(before);
                if let Some(sink) = &self.audio {
                    sink.clear();
                }
                if !self.running && !self.idle {
                    self.stopped(None);
                }
                let mut text = tr!("Emulated machine: {machine}.", machine = machine.name());
                if let Some(stopped) = stopped {
                    text.push(' ');
                    text.push_str(&stopped);
                }
                (text, false)
            }
            Err(e) => (e, true),
        });
    }

    /// Fast cold start (not locked to real time), then load and launch.
    /// Deterministic: same PRG, same execution.
    fn run_prg(&mut self, bytes: &[u8]) -> (String, bool) {
        if !self.has_kernal() {
            return (tr!("Cannot run: KERNAL ROM missing.").into(), true);
        }
        self.c64.reset();
        if !self.c64.run_until_basic_ready(self.c64.timing().seconds(5)) {
            return (tr!("The C64 did not reach the READY prompt.").into(), true);
        }
        match self.c64.load_and_launch(bytes) {
            Ok(Launch::BasicRun) => (tr!("BASIC program loaded, RUN started.").into(), false),
            Ok(Launch::Jump(addr)) => (
                tr!("Program started at {addr}.", addr = format!("${addr:04X}")),
                false,
            ),
            Err(e) => (e, true),
        }
    }

    /// Restarts the C64 with a disk in drive 8 and types the LOAD command;
    /// the rest happens while running (see [`Worker::check_autostart`]).
    fn run_disk(&mut self, run: DiskRun) -> (String, bool) {
        if !self.has_kernal() {
            return (tr!("Cannot run: KERNAL ROM missing.").into(), true);
        }
        let disk = match c64_core::drive::Disk::from_image(&run.image) {
            Ok(d) => d,
            Err(e) => return (e, true),
        };
        if let Some(drive) = self.c64.mem.d1551_mut() {
            drive.insert(Some(disk));
        } else {
            // Running from a disk needs the drive.
            self.c64.mem.set_drive_power(true);
            let Some(drive) = &mut self.c64.mem.drive else {
                return (
                    tr!(
                        "1541 drive not available: its ROM is set in File ▸ Settings ▸ \
                         Emulator ▸ C64 ROMs."
                    )
                    .into(),
                    true,
                );
            };
            drive.insert(Some(disk));
        }
        self.disk_name = Some(run.disk_name);
        self.c64.reset();
        let drive_cycles = |c: &C64| match c.mem.d1551() {
            // Twice the clock of the 1541.
            Some(d) => d.cycles() / 2,
            None => c.mem.drive.as_ref().map_or(0, |d| d.cycles()),
        };
        let reset_at = drive_cycles(&self.c64);
        if !self.c64.run_until_basic_ready(self.c64.timing().seconds(5)) {
            return (tr!("The C64 did not reach the READY prompt.").into(), true);
        }
        // A command sent while the 1541 runs its start-up tests is lost: the
        // Plus/4 and the C16 are at READY. long before it has started.
        let started = self.c64.timing().seconds(5);
        self.c64.run_until(started, false, |c| {
            drive_cycles(c) >= reset_at + DRIVE_STARTED
        });
        let mut text = b"LOAD\"".to_vec();
        text.extend(&run.file);
        text.extend(b"\",8,1\r");
        let typed = self.c64.type_long_text(&text, self.c64.timing().seconds(5))
            && self
                .c64
                .run_until(self.c64.timing().seconds(5), false, |c| {
                    c.keys_pending() == 0 && !c.at_basic_prompt()
                });
        if !typed {
            return (tr!("The LOAD command could not be executed.").into(), true);
        }
        self.autostart = Some(Autostart {
            prg: Some(run.prg),
            // Ten minutes: a long load at the speed of the KERNAL.
            deadline: self.c64.cpu.cycles + self.c64.timing().seconds(600),
        });
        let name = String::from_utf8_lossy(&run.file).into_owned();
        (tr!("Loading {name} from the disk…", name = name), false)
    }

    /// Launch from a disk: once BASIC is back at the prompt, the program is
    /// loaded; it is started like a PRG. A program that starts by itself
    /// never gives the prompt back.
    fn check_autostart(&mut self) {
        let Some(a) = &self.autostart else {
            return;
        };
        if self.c64.cpu.cycles > a.deadline {
            self.autostart = None;
            return;
        }
        // After finding a tape file, the C64 KERNAL waits up to 8 seconds,
        // motor stopped, unless a key of the STOP row is down: C=, as a user
        // would press it. The KERNAL of the C16 and Plus/4 goes on by itself.
        if a.prg.is_none()
            && !self.c64.mem.machine().has_ted()
            && KERNAL_FOUND_WAIT.contains(&self.c64.cpu.pc)
            && !self.c64.mem.keyboard.is_typing()
        {
            self.c64
                .mem
                .keyboard
                .type_taps([Tap::new(C64Key::Commodore, false)]);
        }
        if !self.c64.at_basic_prompt() {
            return;
        }
        let Some(a) = self.autostart.take() else {
            return;
        };
        let Some(prg) = a.prg else {
            // From a tape: what LOAD found is in memory, from BASIC's start.
            self.message = Some(match self.c64.type_text(b"RUN\r") {
                Ok(()) => (
                    tr!("Program loaded from the tape, RUN started.").into(),
                    false,
                ),
                Err(e) => (e, true),
            });
            return;
        };
        let Ok((addr, data)) = c64_core::prg::parse(&prg) else {
            return;
        };
        let start = usize::from(addr);
        let n = data.len().min(64);
        if self.c64.mem.ram[start..start + n] != data[..n] {
            self.message = Some((
                tr!("The program could not be loaded. See the message on the C64 screen.").into(),
                true,
            ));
            return;
        }
        self.message = Some(if addr == self.c64.basic_start() {
            match self.c64.type_text(b"RUN\r") {
                Ok(()) => (tr!("BASIC program loaded, RUN started.").into(), false),
                Err(e) => (e, true),
            }
        } else {
            self.c64.cpu.pc = addr;
            (
                tr!("Program started at {addr}.", addr = format!("${addr:04X}")),
                false,
            )
        });
    }

    /// Runs fast during this slice: warp, or the disk or the tape turning
    /// while a launch loads.
    fn wants_fast(&self) -> bool {
        self.warp
            || (self.autostart.is_some()
                && (self.c64.mem.drive.as_ref().is_some_and(|d| d.view().motor)
                    || self.c64.mem.d1551().is_some_and(|d| d.view().motor)
                    || self.c64.mem.datasette.running()))
    }

    /// Restarts the C64 with a tape, types LOAD and presses PLAY.
    fn run_tape(&mut self, tape: Tape, name: String) -> (String, bool) {
        if !self.has_kernal() {
            return (tr!("Cannot run: KERNAL ROM missing.").into(), true);
        }
        self.c64.mem.datasette.insert(Some(tape));
        self.tape_name = Some(name.clone());
        self.c64.reset();
        if !self.c64.run_until_basic_ready(self.c64.timing().seconds(5)) {
            return (tr!("The C64 did not reach the READY prompt.").into(), true);
        }
        let typed = self
            .c64
            .type_long_text(b"LOAD\r", self.c64.timing().seconds(5))
            && self
                .c64
                .run_until(self.c64.timing().seconds(5), false, |c| {
                    c.keys_pending() == 0 && !c.at_basic_prompt()
                });
        if !typed {
            return (tr!("The LOAD command could not be executed.").into(), true);
        }
        self.c64.mem.datasette.play(false);
        self.autostart = Some(Autostart {
            prg: None,
            // A long tape at the speed of the KERNAL.
            deadline: self.c64.cpu.cycles + self.c64.timing().seconds(1800),
        });
        (tr!("Loading {name} from the tape…", name = name), false)
    }

    fn insert_tape(&mut self, tape: Option<(Tape, String, usize)>) -> (String, bool) {
        let datasette = &mut self.c64.mem.datasette;
        let (text, name) = match tape {
            Some((tape, name, start)) => {
                let lost = datasette.insert(Some(tape)).is_some_and(|t| t.modified);
                datasette.seek(start);
                let mut text = tr!("Tape {name} in the datasette.", name = name);
                if lost {
                    text.push(' ');
                    text.push_str(tr!("The unsaved changes of the previous tape were lost."));
                }
                (text, Some(name))
            }
            None => {
                let lost = datasette.insert(None).is_some_and(|t| t.modified);
                let mut text: String = tr!("Tape taken out of the datasette.").into();
                if lost {
                    text.push(' ');
                    text.push_str(tr!("The unsaved changes of the previous tape were lost."));
                }
                (text, None)
            }
        };
        self.tape_name = name;
        (text, false)
    }

    fn tape_key(&mut self, key: TapeKey) {
        let datasette = &mut self.c64.mem.datasette;
        match key {
            TapeKey::Play => datasette.play(false),
            TapeKey::Record => datasette.play(true),
            TapeKey::Stop => datasette.stop(),
            TapeKey::Rewind => datasette.press_wind(Wind::Back),
            TapeKey::FastForward => datasette.press_wind(Wind::Forward),
        }
    }

    fn save_tape(&mut self, path: &std::path::Path) -> (String, bool) {
        let Some(tape) = self.c64.mem.datasette.tape_mut() else {
            return (tr!("No tape in the datasette.").into(), true);
        };
        match crate::safe_write::write_atomic(path, &tape.to_tap()) {
            Ok(()) => {
                tape.modified = false;
                self.tape_name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                (tr!("Tape saved: {path}.", path = path.display()), false)
            }
            Err(e) => (
                tr!(
                    "Cannot write {path}: {error}",
                    path = path.display(),
                    error = e
                ),
                true,
            ),
        }
    }

    fn insert_disk(&mut self, disk: Option<(Vec<u8>, String)>) -> (String, bool) {
        if self.c64.mem.d1551().is_some() {
            return self.insert_disk_1551(disk);
        }
        let Some(drive) = self.c64.mem.any_drive_mut() else {
            return (
                tr!(
                    "1541 drive not available: its ROM is set in File ▸ Settings ▸ Emulator ▸ \
                     C64 ROMs."
                )
                .into(),
                true,
            );
        };
        let (new, name) = match disk {
            Some((bytes, name)) => match c64_core::drive::Disk::from_image(&bytes) {
                Ok(d) => (Some(d), Some(name)),
                Err(e) => return (e, true),
            },
            None => (None, None),
        };
        let inserted = new.is_some();
        let old = drive.insert(new);
        let lost = old.is_some_and(|d| d.modified);
        // A disk is put in to be read: the drive must be on.
        let switched_on = inserted && !self.c64.mem.drive_power();
        if switched_on {
            self.c64.mem.set_drive_power(true);
        }
        let mut text = match &name {
            Some(n) => tr!("Disk {name} inserted in drive 8.", name = n),
            None => tr!("Disk ejected from drive 8.").into(),
        };
        if switched_on {
            text.push(' ');
            text.push_str(tr!("Drive 8 switched on."));
        }
        if lost {
            text.push(' ');
            text.push_str(tr!("The unsaved changes of the previous disk were lost."));
        }
        self.disk_name = name;
        (text, lost)
    }

    /// A disk in the 1551 of a C16 or Plus/4, always switched on.
    fn insert_disk_1551(&mut self, disk: Option<(Vec<u8>, String)>) -> (String, bool) {
        let (new, name) = match disk {
            Some((bytes, name)) => match c64_core::drive::Disk::from_image(&bytes) {
                Ok(d) => (Some(d), Some(name)),
                Err(e) => return (e, true),
            },
            None => (None, None),
        };
        let Some(drive) = self.c64.mem.d1551_mut() else {
            return (String::new(), false);
        };
        let lost = drive.insert(new).is_some_and(|d| d.modified);
        let mut text = match &name {
            Some(n) => tr!("Disk {name} inserted in drive 8.", name = n),
            None => tr!("Disk ejected from drive 8.").into(),
        };
        if lost {
            text.push(' ');
            text.push_str(tr!("The unsaved changes of the previous disk were lost."));
        }
        self.disk_name = name;
        (text, lost)
    }

    fn save_cartridge(&mut self, path: &std::path::Path) -> (String, bool) {
        let Some(cart) = self.c64.mem.cartridge_mut() else {
            return (tr!("No cartridge plugged in.").into(), true);
        };
        match crate::safe_write::write_atomic(path, &cart.to_crt()) {
            Ok(()) => {
                cart.modified = false;
                self.cart_name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                (
                    tr!("Cartridge saved: {path}.", path = path.display()),
                    false,
                )
            }
            Err(e) => (
                tr!(
                    "Cannot write {path}: {error}",
                    path = path.display(),
                    error = e
                ),
                true,
            ),
        }
    }

    fn save_disk(&mut self, path: &std::path::Path) -> (String, bool) {
        let disk = if self.c64.mem.d1551().is_some() {
            self.c64.mem.d1551_mut().and_then(|d| d.disk_mut())
        } else {
            self.c64.mem.any_drive_mut().and_then(|d| d.disk_mut())
        };
        let Some(disk) = disk else {
            return (tr!("No disk in drive 8.").into(), true);
        };
        let g64 = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("g64"));
        let bytes = if g64 { disk.to_g64() } else { disk.to_d64() };
        match crate::safe_write::write_atomic(path, &bytes) {
            Ok(()) => {
                disk.modified = false;
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let mut text = tr!("Disk saved: {path}.", path = path.display());
                if !g64 && disk.from_g64_image() {
                    text.push(' ');
                    text.push_str(tr!(
                        "The D64 format contains only the standard sectors. Use the G64 \
                         format to save the whole disk."
                    ));
                }
                self.disk_name = Some(name);
                (text, false)
            }
            Err(e) => (
                tr!(
                    "Cannot write {path}: {error}",
                    path = path.display(),
                    error = e
                ),
                true,
            ),
        }
    }

    /// Stops the emulation: no more execution nor pending stop, machine
    /// reset, sound cut.
    fn stop(&mut self) {
        self.running = false;
        self.idle = true;
        self.basic_goal = None;
        self.temp_break.clear();
        self.step_out = None;
        self.last_was_return = false;
        self.skip_first = false;
        self.break_hit = None;
        self.c64.reset();
        self.c64.mem.take_samples();
        if let Some(sink) = &self.audio {
            sink.clear();
        }
        self.message = Some((tr!("Emulation stopped, machine reset.").into(), false));
    }

    /// Handles a command; returns `false` to stop the thread.
    fn handle(&mut self, cmd: Command) -> bool {
        if matches!(
            cmd,
            Command::Reset
                | Command::Stop
                | Command::Restart
                | Command::LoadPrg(_)
                | Command::RunPrg(_)
                | Command::RunDisk(_)
                | Command::RunTape(..)
                | Command::InsertCartridge(_)
                | Command::ResetCartridge
                | Command::LoadState(..)
                | Command::QuickLoad
                | Command::LoadSlot(_)
                | Command::SetRoms(_)
                | Command::SetVideoStandard(_)
                | Command::SetMachine(_)
                | Command::SetTedRam(_)
                | Command::Use1551(_)
        ) {
            self.autostart = None;
            self.rewind.clear();
        }
        if matches!(
            cmd,
            Command::Step
                | Command::StepOver
                | Command::StepOut
                | Command::RunTo(_)
                | Command::BasicStep(_)
                | Command::RunToBasic(_)
                | Command::Run
                | Command::LoadPrg(_)
                | Command::RunPrg(_)
                | Command::Restart
                | Command::InsertCartridge(_)
                | Command::FreezeCartridge
                | Command::ResetCartridge
                | Command::LoadState(..)
                | Command::QuickLoad
                | Command::LoadSlot(_)
        ) {
            self.idle = false;
        }
        match cmd {
            Command::Reset => self.c64.reset(),
            Command::Step => {
                self.release_drive();
                self.arm_drive();
                self.trace_next();
                self.c64.step();
                self.after_single_step();
            }
            Command::StepOver => {
                let pc = self.c64.cpu.pc;
                if self.c64.peek(pc) == 0x20 {
                    // JSR: run up to the instruction that follows it.
                    self.start_running(true);
                    self.temp_break = HashSet::from([pc.wrapping_add(3)]);
                } else {
                    self.release_drive();
                    self.arm_drive();
                    self.trace_next();
                    self.c64.step();
                    self.after_single_step();
                }
            }
            Command::StepOut => {
                let pc = self.c64.cpu.pc;
                self.step_out = Some(self.c64.cpu.sp);
                // The instruction under the PC runs unchecked (resume).
                self.last_was_return = matches!(self.c64.peek(pc), RTS | RTI);
                self.start_running(true);
            }
            Command::RunTo(addrs) => {
                self.start_running(true);
                self.temp_break = addrs;
            }
            Command::BasicStep(kind) => {
                let from =
                    BasicStatement::under_pc(&self.c64).map(|s| (s.number, gosub_depth(&self.c64)));
                self.start_running(true);
                self.basic_goal = Some(BasicGoal::Step(kind, from));
            }
            Command::RunToBasic(lines) => {
                self.start_running(true);
                self.basic_goal = Some(BasicGoal::Lines(lines));
            }
            Command::Run => self.start_running(true),
            Command::Pause => {
                if self.running {
                    self.stopped(None);
                }
            }
            Command::Stop => self.stop(),
            Command::SetBreakpoints(set) => self.breakpoints = set,
            Command::SetBasicBreakpoints(set) => self.basic_breakpoints = set,
            Command::SetMemoryBreakpoints(set) => {
                self.memory_breakpoints = set;
                self.arm_access_log();
            }
            Command::ResetHits => {
                self.hits.clear();
                self.drive_hits.lock().expect("drive hits").clear();
            }
            Command::SetDriveBreakpoints(set) => {
                self.drive_breakpoints = Arc::new(set);
                self.drive_watch_changed = true;
                self.arm_drive();
            }
            Command::DriveStep(kind) => self.drive_step(kind),
            Command::DriveDebug(on) => self.drive_debug = on,
            Command::History(on) => {
                if on != self.history.is_some() {
                    self.history = on.then(|| VecDeque::with_capacity(HISTORY_LEN));
                }
            }
            Command::HeldKeys { keys, shift } => self.c64.mem.keyboard.set_held(&keys, shift),
            Command::C128Locks {
                caps_lock,
                display_80,
            } => {
                self.c64.mem.keyboard.caps_lock = caps_lock;
                self.c64.mem.keyboard.display_80 = display_80;
            }
            Command::TypeTaps(taps) => self.c64.mem.keyboard.type_taps(taps),
            Command::Restore(down) => self.c64.mem.keyboard.set_restore(down),
            Command::Joystick(port, bits) => {
                self.c64.mem.keyboard.set_joystick(port as usize, bits)
            }
            Command::Pots(port, pots) => self.c64.mem.keyboard.set_pots(port as usize, pots),
            Command::LightPen(at) => self.c64.mem.vic.set_pen(at),
            Command::VicModel(model) => self.c64.set_vic_model(model),
            Command::Audio(sink) => {
                self.audio = sink;
                self.update_sample_rate();
            }
            Command::Mute(muted) => {
                self.muted = muted;
                if let Some(sink) = &self.audio {
                    sink.clear();
                }
            }
            Command::SidModel(model) => self.c64.mem.sid.set_model(model),
            Command::SidScope(on) => self.c64.mem.sid.set_scope(on),
            Command::VdcScreen(on) => self.vdc_screen = on,
            Command::SaveState(path)
                if self.c64.mem.machine() != c64_core::Machine::C64
                    && path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case(crate::emu_ui::VSF_EXT)) =>
            {
                self.message = Some((
                    tr!(
                        "The VICE snapshot format is not available for the {machine}. Use the \
                         Kernal Studio format.",
                        machine = self.c64.mem.machine().name()
                    ),
                    true,
                ));
            }
            Command::SaveState(path) => {
                let vice = path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(crate::emu_ui::VSF_EXT));
                let data = if vice {
                    self.c64.save_vsf()
                } else {
                    self.c64.save_state()
                };
                self.message = Some(match crate::safe_write::write_atomic(&path, &data) {
                    Ok(()) if vice => (
                        tr!(
                            "VICE snapshot saved: {path}. The drives, the datasette and the \
                             cartridge are not included.",
                            path = path.display()
                        ),
                        false,
                    ),
                    Ok(()) => (
                        tr!(
                            "Snapshot saved: {path} ({size} KB).",
                            path = path.display(),
                            size = data.len().div_ceil(1024)
                        ),
                        false,
                    ),
                    Err(e) => (
                        tr!(
                            "Cannot write {path}: {error}",
                            path = path.display(),
                            error = e
                        ),
                        true,
                    ),
                });
            }
            Command::LoadState(data, name) => self.load_state(&data, &name),
            Command::QuickSave => self.save_slot(self.slot),
            Command::QuickLoad => self.load_slot(self.slot),
            Command::SelectSlot(n) => self.slot = n.min(crate::rewind::SLOTS as u8 - 1),
            Command::SaveSlot(n) => self.save_slot(n),
            Command::LoadSlot(n) => self.load_slot(n),
            Command::SnapshotFolder(dir) => self.set_snapshot_folder(dir),
            Command::SaveNamedState(path) => {
                let data = self.c64.save_state();
                self.message = Some(match self.write_state(&path, &data) {
                    Ok(()) => (
                        tr!(
                            "Snapshot saved: {path} ({size} KB).",
                            path = path.display(),
                            size = data.len().div_ceil(1024)
                        ),
                        false,
                    ),
                    Err(e) => (e, true),
                });
            }
            Command::Rewind(true) => {
                if self.rewinding.is_none() && !self.idle {
                    self.rewinding = Some((self.running, Instant::now()));
                    self.running = false;
                    self.step_back(1);
                }
            }
            Command::Rewind(false) => {
                if let Some((resume, _)) = self.rewinding.take() {
                    if resume {
                        self.start_running(false);
                    } else {
                        self.stopped(None);
                    }
                }
            }
            Command::RewindBy(seconds) => {
                if !self.idle {
                    let cycles = (seconds * f64::from(self.c64.timing().clock_hz)) as u64;
                    let back = self.step_back(cycles);
                    self.message = Some(if back > 0 {
                        (
                            tr!(
                                "Rewound by {seconds} s.",
                                seconds = format!(
                                    "{:.1}",
                                    back as f64 / f64::from(self.c64.timing().clock_hz)
                                )
                            ),
                            false,
                        )
                    } else {
                        (tr!("No history available.").into(), true)
                    });
                    if !self.running {
                        self.stopped(None);
                    }
                }
            }
            Command::SetRoms(roms) => {
                self.c64.set_roms(roms);
                self.c64.reset();
            }
            Command::SetVideoStandard(standard) => self.set_video_standard(standard),
            Command::SetMachine(machine) => self.set_machine(machine),
            Command::Use1551(on) => {
                let before = self.c64.mem.d1551().is_some();
                // The disk goes along to the drive that answers now.
                let disk = if on {
                    self.c64.mem.any_drive_mut().and_then(|d| d.insert(None))
                } else {
                    self.c64.mem.d1551_mut().and_then(|d| d.insert(None))
                };
                self.c64.mem.set_use_1551(on);
                let now = self.c64.mem.d1551().is_some();
                match (now, disk) {
                    (true, disk) => {
                        if let Some(d) = self.c64.mem.d1551_mut() {
                            d.insert(disk);
                        }
                    }
                    (false, Some(disk)) => {
                        if let Some(d) = self.c64.mem.any_drive_mut() {
                            d.insert(Some(disk));
                        }
                    }
                    (false, None) => {}
                }
                if now != before {
                    self.c64.reset();
                    if !self.running && !self.idle {
                        self.stopped(None);
                    }
                    self.message = Some((
                        if now {
                            tr!("Drive 8: 1551.")
                        } else {
                            tr!("Drive 8: 1541.")
                        }
                        .into(),
                        false,
                    ));
                }
            }
            Command::SetTedRam(kb) => {
                let before = self.c64.ram_size();
                self.c64.set_ted_ram(kb);
                let now = self.c64.ram_size();
                if now != before {
                    if !self.running && !self.idle {
                        self.stopped(None);
                    }
                    self.message = Some((tr!("RAM of the machine: {kb} KB.", kb = now), false));
                }
            }
            Command::LoadPrg(bytes) => {
                self.running = false;
                self.message = Some(match self.c64.load_prg(&bytes) {
                    Ok((start, end, entry)) => {
                        self.c64.cpu.pc = entry;
                        self.c64.cpu.jammed = false;
                        (
                            tr!(
                                "PRG loaded from {start} to {end}, PC = {entry}",
                                start = format!("${start:04X}"),
                                end = format!("${:04X}", end - 1),
                                entry = format!("${entry:04X}")
                            ),
                            false,
                        )
                    }
                    Err(e) => (e, true),
                });
            }
            Command::RunPrg(bytes) => {
                self.running = false;
                self.message = Some(self.run_prg(&bytes));
                self.start_running(false);
            }
            Command::Restart => {
                self.c64.reset();
                self.start_running(false);
                self.message = Some((tr!("C64 restarted.").into(), false));
            }
            Command::InsertDisk(disk) => self.message = Some(self.insert_disk(disk)),
            Command::SaveDisk(path) => self.message = Some(self.save_disk(&path)),
            Command::RunDisk(run) => {
                self.running = false;
                self.message = Some(self.run_disk(run));
                if self.autostart.is_some() {
                    self.start_running(false);
                }
            }
            Command::InsertTape(tape) => self.message = Some(self.insert_tape(tape)),
            Command::TapeKey(key) => self.tape_key(key),
            Command::InsertCartridge(cart) => {
                let mut text = match &cart {
                    Some((_, name)) => {
                        tr!("Cartridge {name} plugged in, C64 restarted.", name = name)
                    }
                    None => tr!("Cartridge taken out, C64 restarted.").into(),
                };
                self.cart_name = cart.as_ref().map(|(_, name)| name.clone());
                let old = self.c64.set_cartridge(cart.map(|(c, _)| c));
                let lost = old.is_some_and(|c| c.modified);
                if lost {
                    text.push(' ');
                    text.push_str(tr!(
                        "The unsaved changes of the previous cartridge were lost."
                    ));
                }
                self.start_running(false);
                self.message = Some((text, lost));
            }
            Command::FreezeCartridge => {
                // Like RESTORE, the NMI is taken when the machine runs (or
                // at the next step when paused).
                if self.c64.mem.freeze_cartridge() {
                    self.message = Some((tr!("Cartridge frozen.").into(), false));
                } else {
                    self.message = Some((tr!("This cartridge has no freeze button.").into(), true));
                }
            }
            Command::ResetCartridge => {
                self.c64.reset();
                self.start_running(false);
                self.message = Some((tr!("C64 restarted by the cartridge.").into(), false));
            }
            Command::SaveCartridge(path) => self.message = Some(self.save_cartridge(&path)),
            Command::SaveTape(path) => self.message = Some(self.save_tape(&path)),
            Command::RunTape(tape, name) => {
                self.running = false;
                self.message = Some(self.run_tape(tape, name));
                if self.autostart.is_some() {
                    self.start_running(false);
                }
            }
            Command::DrivePower(_) if self.c64.mem.d1551().is_some() => {
                self.message = Some((
                    tr!(
                        "The 1551 cannot be switched off. The 1541 can be selected in Project \
                         settings."
                    )
                    .into(),
                    true,
                ));
            }
            Command::DrivePower(on) => {
                self.c64.mem.set_drive_power(on);
                self.message = Some((
                    if on {
                        tr!("Drive 8 switched on.")
                    } else {
                        tr!("Drive 8 switched off.")
                    }
                    .into(),
                    false,
                ));
            }
            Command::Warp(on) => {
                self.warp = on;
                self.resync_clock();
            }
            Command::Record(sink) => {
                self.recorder = sink;
                self.recorded_sound.clear();
                self.update_sample_rate();
                // The first frame is the one on screen.
                self.recorded_frame = self.c64.mem.frame_count().wrapping_sub(1);
            }
            Command::Poke(target, addr, value) => {
                if !self.running && !self.idle {
                    match target {
                        PokeTarget::Ram => self.c64.mem.poke_ram(0, addr, value),
                        PokeTarget::Ram1 => self.c64.mem.poke_ram(1, addr, value),
                        PokeTarget::CpuRam => self.c64.mem.poke_cpu_ram(addr, value),
                        PokeTarget::ColorRam => self.c64.mem.poke_color_ram(addr, value),
                        PokeTarget::DriveRam => {
                            if let Some(d) = self.c64.mem.any_drive_mut() {
                                d.poke_ram(addr, value);
                            }
                        }
                    }
                }
            }
            Command::SetRegister(register, value) => {
                if !self.running && !self.idle {
                    let cpu = &mut self.c64.cpu;
                    let byte = value as u8;
                    match register {
                        Register::Pc => {
                            cpu.pc = value;
                            // A convenience of the debugger: a real 6510
                            // only leaves the JAM state by a reset.
                            cpu.jammed = false;
                        }
                        Register::A => cpu.a = byte,
                        Register::X => cpu.x = byte,
                        Register::Y => cpu.y = byte,
                        Register::Sp => cpu.sp = byte,
                        Register::P => cpu.set_status(byte),
                    }
                    if register == Register::Pc {
                        // The editor shows the new line, as after a step.
                        self.stopped(None);
                    }
                }
            }
            Command::Shutdown => return false,
            #[cfg(test)]
            Command::Crash => panic!("crash asked for by a test"),
        }
        self.record_frame();
        self.publish();
        true
    }

    fn run(mut self) {
        let mut last_publish = Instant::now();
        loop {
            // Commands: blocking when paused, non-blocking when running.
            let cmd = if self.running {
                match self.rx.try_recv() {
                    Ok(c) => Some(c),
                    Err(mpsc::TryRecvError::Empty) => None,
                    Err(mpsc::TryRecvError::Disconnected) => return,
                }
            } else {
                let wait = if self.rewinding.is_some() { 20 } else { 200 };
                match self.rx.recv_timeout(Duration::from_millis(wait)) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            };
            if let Some(cmd) = cmd {
                if !self.handle(cmd) {
                    return;
                }
                continue;
            }
            if !self.running {
                if let Some((_, last)) = &mut self.rewinding
                    && last.elapsed() >= REWIND_STEP_INTERVAL
                {
                    *last = Instant::now();
                    if self.step_back(1) > 0 {
                        self.publish();
                    }
                }
                continue;
            }

            // How many cycles should have elapsed since the origin? In warp:
            // one frame per slice, as fast as possible.
            let fast = self.wants_fast();
            if self.fast
                && !fast
                && let Some(sink) = &self.audio
            {
                sink.clear();
            }
            self.fast = fast;
            // In warp, most frames are never shown and the sound is dropped:
            // the VIC-II draws one frame in 10 and the SID computes no sound.
            // The machine itself runs the same.
            self.c64.mem.vic.draw_one_in = if fast { WARP_DRAW_ONE_IN } else { 0 };
            self.c64.mem.set_sound_paused(fast);
            let (t0, c0) = self.clock_origin;
            let now = self.c64.cpu.cycles;
            let timing = self.c64.timing();
            let cycles_per_frame = timing.cycles_per_frame();
            let target = if fast {
                now + cycles_per_frame
            } else {
                c0 + (t0.elapsed().as_secs_f64() * f64::from(timing.clock_hz)) as u64
            };
            if target > now {
                let mut todo = (target - now).min(max_lag_cycles(timing));
                if self.recorder.is_some() {
                    // At most one finished frame per slice: none is missing
                    // from the video.
                    todo = todo.min(cycles_per_frame - 1);
                }
                let mut reason = None;
                let mut last_was_return = self.last_was_return;
                if self.skip_first {
                    // It runs without the check that records the others.
                    self.trace_next();
                }
                self.arm_drive();
                let drive_watched = self.c64.mem.drive.as_ref().is_some_and(|d| d.has_watch());
                let (bps, temp, step_out) = (&self.breakpoints, &self.temp_break, self.step_out);
                let (basic_bps, basic_goal) = (&self.basic_breakpoints, &self.basic_goal);
                let (mem_bps, hits, history) =
                    (&self.memory_breakpoints, &mut self.hits, &mut self.history);
                // Nothing to watch: no test before each instruction (twice as
                // fast in warp).
                let watching = drive_watched
                    || step_out.is_some()
                    || !temp.is_empty()
                    || !bps.is_empty()
                    || !basic_bps.is_empty()
                    || basic_goal.is_some()
                    || !mem_bps.is_empty()
                    || history.is_some();
                if !watching {
                    self.c64.run_for(todo);
                    last_was_return = false;
                } else {
                    self.c64.run_until(todo, self.skip_first, |c| {
                        let pc = c.cpu.pc;
                        let returned = std::mem::replace(
                            &mut last_was_return,
                            matches!(c.peek(pc), RTS | RTI),
                        );
                        let is_true = |e: &Expr| e.is_true(&registers(c), &|a| c.peek(a));
                        let on_drive = drive_watched
                            && c.mem
                                .drive
                                .as_ref()
                                .is_some_and(|d| !d.captures().is_empty());
                        reason = if on_drive {
                            Some(Stop::Drive)
                        } else if let Some(stop) = memory_hit(c, mem_bps, hits, is_true) {
                            Some(stop)
                        } else if step_out.is_some_and(|sp0| returned && c.cpu.sp > sp0) {
                            Some(Stop::Returned)
                        } else if temp.contains(&pc) {
                            Some(Stop::Temporary)
                        } else if let Some(cond) = hit(bps, pc, HitKey::Code(pc), hits, is_true) {
                            Some(Stop::Breakpoint(pc, cond.map(|e| e.text().to_owned())))
                        } else {
                            BasicStatement::under_pc(c).and_then(|s| {
                                let is_true = |e: &Condition| {
                                    let ram1 = c.mem.c128.as_ref().map(|m| &*m.ram1);
                                    e.is_true(basic_memory(
                                        c.mem.machine(),
                                        &|a| c.peek(a),
                                        &c.mem.ram,
                                        ram1,
                                    ))
                                };
                                if let Some(cond) = s.line_start.and_then(|a| {
                                    hit(basic_bps, a, HitKey::Basic(a), hits, is_true)
                                }) {
                                    let cond = cond.map(|e| e.text().to_owned());
                                    return Some(Stop::BasicBreakpoint(s.number, cond));
                                }
                                let goal = basic_goal.as_ref()?;
                                goal.is_reached(c, &s).then_some(Stop::Temporary)
                            })
                        };
                        // Only the instructions that run go into the history.
                        if reason.is_none()
                            && let Some(history) = history.as_mut()
                        {
                            push_trace(history, c);
                        }
                        reason.is_some()
                    });
                }
                self.last_was_return = last_was_return;
                self.skip_first = false;
                if self.c64.at_basic_prompt() {
                    self.editor_seen = Some(self.c64.cpu.cycles);
                }
                self.flush_audio();
                self.record_frame();
                self.record_history();
                self.check_autostart();
                if fast {
                    self.resync_clock();
                }
                if let Some(reason) = reason {
                    match reason {
                        Stop::Memory {
                            access,
                            pc,
                            condition,
                        } => {
                            self.stopped(None);
                            let (value, addr, pc) = (
                                format!("${:02X}", access.value),
                                format!("${:04X}", access.addr),
                                format!("${pc:04X}"),
                            );
                            let mut text = if access.write {
                                tr!(
                                    "Write of {value} to {addr} by the instruction at {pc}.",
                                    value = value,
                                    addr = addr,
                                    pc = pc
                                )
                            } else {
                                tr!(
                                    "Read of {value} at {addr} by the instruction at {pc}.",
                                    value = value,
                                    addr = addr,
                                    pc = pc
                                )
                            };
                            if let Some(c) = condition {
                                text.push(' ');
                                text.push_str(&tr!("(condition {condition})", condition = c));
                            }
                            self.message = Some((text, false));
                        }
                        Stop::Breakpoint(addr, cond) => {
                            self.stopped(Some(addr));
                            self.message = Some((
                                match cond {
                                    None => tr!(
                                        "Breakpoint reached at {addr}.",
                                        addr = format!("${addr:04X}")
                                    ),
                                    Some(c) => tr!(
                                        "Breakpoint reached at {addr} (condition {condition}).",
                                        addr = format!("${addr:04X}"),
                                        condition = c
                                    ),
                                },
                                false,
                            ));
                        }
                        Stop::BasicBreakpoint(number, cond) => {
                            self.stopped(None);
                            self.message = Some((
                                match cond {
                                    None => tr!(
                                        "Breakpoint reached at BASIC line {number}.",
                                        number = number
                                    ),
                                    Some(c) => tr!(
                                        "Breakpoint reached at BASIC line {number} (condition {condition}).",
                                        number = number,
                                        condition = c
                                    ),
                                },
                                false,
                            ));
                        }
                        Stop::Returned => {
                            self.stopped(None);
                            self.message =
                                Some((tr!("Returned from the subroutine.").into(), false));
                        }
                        Stop::Temporary => self.stopped(None),
                        Stop::Drive => self.drive_stopped(),
                    }
                    self.publish();
                    last_publish = Instant::now();
                    continue;
                }
                if target - now > max_lag_cycles(timing) {
                    self.resync_clock();
                }
            }
            if self.c64.cpu.jammed {
                self.running = false;
                self.message = Some((
                    tr!(
                        "CPU jammed (JAM) at {addr}",
                        addr = format!("${:04X}", self.c64.cpu.pc)
                    ),
                    true,
                ));
                self.publish();
                continue;
            }
            if last_publish.elapsed() >= PUBLISH_INTERVAL {
                self.publish();
                last_publish = Instant::now();
            }
            if !self.fast {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }
}

/// Breakpoint of `map` at `addr` whose condition is true: that condition, if
/// it has one.
/// Breakpoint of `map` at `addr`: its condition is checked, the hit counted;
/// stops (with the condition met) from the hit asked for.
fn hit<'a, C>(
    map: &'a HashMap<u16, Break<C>>,
    addr: u16,
    key: HitKey,
    hits: &mut HashMap<HitKey, u32>,
    is_true: impl Fn(&C) -> bool,
) -> Option<Option<&'a C>> {
    count(map.get(&addr)?, key, hits, is_true)
}

fn count<'a, C>(
    brk: &'a Break<C>,
    key: HitKey,
    hits: &mut HashMap<HitKey, u32>,
    is_true: impl Fn(&C) -> bool,
) -> Option<Option<&'a C>> {
    let cond = brk.condition.as_ref();
    if !cond.is_none_or(is_true) {
        return None;
    }
    let n = hits.entry(key).or_insert(0);
    *n = n.saturating_add(1);
    (*n >= brk.from).then_some(cond)
}

/// A memory breakpoint hit by the accesses of the last instruction (one hit
/// per instruction and breakpoint).
fn memory_hit(
    c: &C64,
    breaks: &[MemoryBreak],
    hits: &mut HashMap<HitKey, u32>,
    is_true: impl Fn(&Expr) -> bool,
) -> Option<Stop> {
    let log = c.cpu.accesses.as_ref().filter(|l| !l.list.is_empty())?;
    let mut stop = None;
    for m in breaks {
        // The last access: a read-modify-write instruction writes the old
        // value first, then the new one, which is the one to show.
        let Some(access) = log
            .list
            .iter()
            .rev()
            .find(|a| (m.start..=m.end).contains(&a.addr) && m.kind.matches(a.write))
        else {
            continue;
        };
        let key = HitKey::Memory(m.start, m.end, m.kind);
        if let Some(cond) = count(&m.brk, key, hits, &is_true)
            && stop.is_none()
        {
            stop = Some(Stop::Memory {
                access: *access,
                pc: log.pc,
                condition: cond.map(|e| e.text().to_owned()),
            });
        }
    }
    stop
}

fn push_trace(history: &mut VecDeque<Trace>, c: &C64) {
    if history.len() == HISTORY_LEN {
        history.pop_front();
    }
    let cpu = &c.cpu;
    let pc = cpu.pc;
    history.push_back(Trace {
        cycles: cpu.cycles,
        pc,
        bytes: [0, 1, 2].map(|i| c.peek(pc.wrapping_add(i))),
        a: cpu.a,
        x: cpu.x,
        y: cpu.y,
        sp: cpu.sp,
        p: cpu.p,
    });
}

/// Why execution stopped.
enum Stop {
    /// Memory breakpoint: the access, the instruction that made it, the
    /// condition met.
    Memory {
        access: c64_core::Access,
        pc: u16,
        condition: Option<String>,
    },
    /// Breakpoint (address, condition met).
    Breakpoint(u16, Option<String>),
    /// Breakpoint on a BASIC line (number, condition met).
    BasicBreakpoint(u16, Option<String>),
    /// End of a step out.
    Returned,
    /// Temporary stop: step over, run to cursor.
    Temporary,
    /// The 1541 copied itself at a breakpoint or at the end of its step.
    Drive,
}

/// Registers seen by breakpoint conditions.
pub fn registers(c64: &C64) -> Registers {
    let cpu = c64.cpu_state();
    Registers {
        a: cpu.a,
        x: cpu.x,
        y: cpu.y,
        sp: cpu.sp,
        pc: cpu.pc,
        p: cpu.p,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Waits for a publication newer than `after`.
    fn next(emu: &Emulator, after: u64) -> Snapshot {
        let t0 = Instant::now();
        while emu.version() <= after {
            assert!(t0.elapsed() < Duration::from_secs(5), "no publication");
            std::thread::sleep(Duration::from_millis(2));
        }
        emu.snapshot()
    }

    #[test]
    fn a_crash_is_told_to_the_interface() {
        let (told, repainted) = mpsc::channel();
        let emu = Emulator::start(Roms::default(), move || {
            let _ = told.send(());
        });
        assert!(!emu.has_crashed());
        emu.send(Command::Crash);
        repainted
            .recv_timeout(Duration::from_secs(5))
            .expect("a repaint");
        assert!(emu.has_crashed());
        // The last state can still be read, and commands are harmless.
        emu.send(Command::Run);
        assert!(!emu.snapshot().running);
    }

    #[test]
    fn stop_returns_machine_to_idle() {
        let emu = Emulator::start(Roms::default(), || {});
        let snap = emu.snapshot();
        assert!(snap.idle && !snap.running);

        emu.send(Command::Step);
        let snap = next(&emu, snap.version);
        assert!(!snap.idle, "a step leaves the idle state");
        assert!(snap.cpu.cycles > 0);

        emu.send(Command::Stop);
        let snap = next(&emu, snap.version);
        assert!(snap.idle && !snap.running);
        assert_eq!(
            snap.message.as_ref().map(|m| m.0.as_str()),
            Some("Emulation stopped, machine reset.")
        );
    }

    #[test]
    fn a_freezer_is_frozen_then_reset() {
        // An Action Replay with one bank of zeros.
        let mut crt = b"C64 CARTRIDGE   ".to_vec();
        crt.extend([0, 0, 0, 0x40, 1, 0, 0, 1, 0, 1]);
        crt.resize(0x40, 0);
        crt.extend(b"CHIP");
        crt.extend([0, 0, 0x20, 0x10, 0, 0, 0, 0, 0x80, 0, 0x20, 0]);
        crt.resize(0x40 + 0x2010, 0);
        let cart = c64_core::Cartridge::from_crt(&crt).unwrap();
        let emu = Emulator::start(Roms::default(), || {});
        emu.send(Command::InsertCartridge(Some((cart, "ar.crt".into()))));
        let wait = |text: &str| {
            let mut snap = emu.snapshot();
            while snap.message.as_ref().is_none_or(|m| m.0 != text) {
                snap = next(&emu, snap.version);
            }
            snap
        };
        emu.send(Command::FreezeCartridge);
        assert!(wait("Cartridge frozen.").cart_lines.ultimax());
        emu.send(Command::Pause);
        emu.send(Command::ResetCartridge);
        let snap = wait("C64 restarted by the cartridge.");
        assert!(snap.running && !snap.idle);
        assert_eq!(snap.cart_lines, c64_core::CartLines::MODE_8K);
        assert!(snap.cartridge.is_some_and(|c| c.can_freeze));
    }

    #[test]
    fn rewind_goes_back_through_the_history() {
        let emu = Emulator::start(Roms::default(), || {});
        // Increments $2000 forever.
        emu.send(Command::LoadPrg(vec![
            0x00, 0x10, 0xee, 0x00, 0x20, 0x4c, 0x00, 0x10,
        ]));
        emu.send(Command::Warp(true));
        emu.send(Command::Run);
        let mut snap = emu.snapshot();
        while snap.rewind_seconds < 2.0 {
            snap = next(&emu, snap.version);
        }
        emu.send(Command::Pause);
        let mut snap = next(&emu, snap.version);
        while snap.running {
            snap = next(&emu, snap.version);
        }
        let cycles = snap.cpu.cycles;
        emu.send(Command::RewindBy(1.0));
        let snap = next(&emu, snap.version);
        let back = cycles - snap.cpu.cycles;
        let second = u64::from(snap.timing.clock_hz);
        assert!(back >= second && back < second * 13 / 10, "{back}");
        assert!(!snap.running);

        // Held: steps back, then resumes as before (paused).
        emu.send(Command::Rewind(true));
        let snap2 = next(&emu, snap.version);
        assert!(snap2.rewinding && snap2.cpu.cycles < snap.cpu.cycles);
        emu.send(Command::Rewind(false));
        let snap3 = next(&emu, snap2.version);
        assert!(!snap3.rewinding && !snap3.running);
    }

    #[test]
    fn quick_slots_are_kept_in_the_project() {
        let dir = std::env::temp_dir().join(format!("ks-slots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let emu = Emulator::start(Roms::default(), || {});
        emu.send(Command::SnapshotFolder(Some(dir.clone())));
        emu.send(Command::Step);
        emu.send(Command::SaveSlot(3));
        let mut snap = emu.snapshot();
        while snap.slots[3].is_none() {
            snap = next(&emu, snap.version);
        }
        assert_eq!(snap.slot, 3);
        assert!(dir.join("slot-3.c64snap").is_file());
        assert!(dir.join("slot-3.png").is_file());
        // Half the size of the picture of the screen.
        let png = png::Decoder::new(std::io::BufReader::new(
            std::fs::File::open(dir.join("slot-3.png")).unwrap(),
        ))
        .read_info()
        .unwrap();
        assert_eq!((png.info().width, png.info().height), (192, 136));

        // Another session finds it.
        let other = Emulator::start(Roms::default(), || {});
        other.send(Command::SnapshotFolder(Some(dir.clone())));
        other.send(Command::SelectSlot(3));
        let mut s = other.snapshot();
        while s.slot != 3 {
            s = next(&other, s.version);
        }
        assert_eq!(s.slots[3].map(|i| i.cycles), Some(snap.cpu.cycles));
        other.send(Command::QuickLoad);
        let s = next(&other, s.version);
        assert_eq!(s.cpu.cycles, snap.cpu.cycles);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn memory_is_written_only_when_paused() {
        let emu = Emulator::start(Roms::default(), || {});
        let poke = |target, addr, value| {
            let before = emu.version();
            emu.send(Command::Poke(target, addr, value));
            next(&emu, before)
        };
        let before = emu.snapshot().ram[0xc000];
        let snap = poke(PokeTarget::Ram, 0xc000, !before);
        assert_eq!(snap.ram[0xc000], before, "idle machine");

        let version = emu.version();
        emu.send(Command::Step);
        next(&emu, version);
        let snap = poke(PokeTarget::Ram, 0xc000, 0x5a);
        assert_eq!((snap.ram[0xc000], snap.cpu_view[0xc000]), (0x5a, 0x5a));

        // Color RAM is apart from the RAM at the same address.
        let ram = snap.ram[0xd805];
        let snap = poke(PokeTarget::ColorRam, 0xd805, 0x07);
        assert_eq!(snap.cpu_view[0xd805] & 0x0f, 0x07);
        assert_eq!(snap.ram[0xd805], ram);
    }

    #[test]
    fn registers_are_changed_only_when_paused() {
        let emu = Emulator::start(Roms::default(), || {});
        let set = |register, value| {
            let before = emu.version();
            emu.send(Command::SetRegister(register, value));
            next(&emu, before)
        };
        let a = emu.snapshot().cpu.a;
        assert_eq!(set(Register::A, u16::from(!a)).cpu.a, a, "idle machine");

        let version = emu.version();
        emu.send(Command::Step);
        next(&emu, version);
        let stop = emu.snapshot().stop_id;
        let snap = set(Register::A, 0x42);
        assert_eq!(snap.cpu.a, 0x42);
        assert_eq!(snap.stop_id, stop, "no stop for a data register");
        let snap = set(Register::Pc, 0xc000);
        assert_eq!(snap.cpu.pc, 0xc000);
        assert_eq!(snap.stop_id, stop + 1, "the editor follows the new PC");
        // U stays set and B clear.
        assert_eq!(set(Register::P, 0x10).cpu.p, 0x20);
        assert_eq!(set(Register::Sp, 0x80).cpu.sp, 0x80);
    }

    #[test]
    fn memory_breakpoints_hit_counts_and_history() {
        let emu = Emulator::start(Roms::default(), || {});
        let wait_stop = |stop: u64| {
            let t0 = Instant::now();
            loop {
                let snap = emu.snapshot();
                if snap.stop_id > stop && !snap.running {
                    return snap;
                }
                assert!(t0.elapsed() < Duration::from_secs(5), "no stop");
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        let version = emu.version();
        emu.send(Command::Step);
        next(&emu, version);
        // LDX #0 / loop: INX / STX $D020 / JMP loop
        let program = [0xa2, 0x00, 0xe8, 0x8e, 0x20, 0xd0, 0x4c, 0x02, 0xc0];
        for (i, b) in program.into_iter().enumerate() {
            emu.send(Command::Poke(PokeTarget::Ram, 0xc000 + i as u16, b));
        }
        emu.send(Command::History(true));
        emu.send(Command::SetMemoryBreakpoints(vec![MemoryBreak {
            start: 0xd020,
            end: 0xd020,
            kind: AccessKind::Write,
            brk: Break::always(),
        }]));
        // Changing PC is a stop too: the editor follows it.
        let stop = emu.snapshot().stop_id;
        emu.send(Command::SetRegister(Register::Pc, 0xc000));
        let stop = wait_stop(stop).stop_id;
        emu.send(Command::Run);
        let snap = wait_stop(stop);
        // Just after the STX.
        assert_eq!(snap.cpu.pc, 0xc006);
        assert_eq!(
            snap.hits[&HitKey::Memory(0xd020, 0xd020, AccessKind::Write)],
            1
        );
        let (text, _) = snap.message.clone().unwrap();
        assert!(text.contains("$D020") && text.contains("$C003"), "{text}");
        assert!(text.contains("$01"), "the value written by STX: {text}");
        let pcs: Vec<u16> = snap.history.iter().map(|t| t.pc).collect();
        assert!(pcs.ends_with(&[0xc000, 0xc002, 0xc003]), "{pcs:X?}");

        // A code breakpoint that stops from its third hit.
        emu.send(Command::SetMemoryBreakpoints(Vec::new()));
        emu.send(Command::ResetHits);
        let brk = Break {
            condition: None,
            from: 3,
        };
        emu.send(Command::SetBreakpoints(HashMap::from([(0xc002, brk)])));
        let stop = snap.stop_id;
        emu.send(Command::Run);
        let snap = wait_stop(stop);
        assert_eq!((snap.cpu.pc, snap.cpu.x), (0xc002, 3));
        assert_eq!(snap.hits[&HitKey::Code(0xc002)], 3);

        // INC writes twice: the stop shows the value it leaves.
        emu.send(Command::SetBreakpoints(HashMap::new()));
        for (i, b) in [0xee, 0x00, 0xc1, 0x4c, 0x00, 0xc0].into_iter().enumerate() {
            emu.send(Command::Poke(PokeTarget::Ram, 0xc000 + i as u16, b));
        }
        emu.send(Command::Poke(PokeTarget::Ram, 0xc100, 0x41));
        emu.send(Command::SetMemoryBreakpoints(vec![MemoryBreak {
            start: 0xc100,
            end: 0xc100,
            kind: AccessKind::Write,
            brk: Break::always(),
        }]));
        emu.send(Command::SetRegister(Register::Pc, 0xc000));
        let stop = wait_stop(snap.stop_id).stop_id;
        emu.send(Command::Run);
        let snap = wait_stop(stop);
        let (text, _) = snap.message.clone().unwrap();
        assert!(text.contains("$42 to $C100"), "{text}");

        // One command at a time: each publication answers its own command.
        let version = emu.version();
        emu.send(Command::History(false));
        let snap = next(&emu, version);
        assert!(snap.history.is_empty());
        let version = emu.version();
        emu.send(Command::ResetHits);
        let snap = next(&emu, version);
        assert!(snap.hits.is_empty());
    }

    #[test]
    fn recording_receives_every_frame() {
        let emu = Emulator::start(Roms::default(), || {});
        let start = emu.snapshot();
        let (tx, rx) = mpsc::channel();
        emu.send(Command::Record(Some(tx)));
        emu.send(Command::Run);
        // Frames rather than a fixed time: the computer may be busy.
        for _ in 0..1000 {
            if emu.snapshot().frame_count >= start.frame_count + 10 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        emu.send(Command::Pause);
        emu.send(Command::Record(None));
        // The channel closes when Record(None) is handled, after the pause
        // is published: the snapshot has the final count.
        let frames: Vec<Vec<u8>> = rx.iter().map(|c| c.frame).collect();
        let snap = emu.snapshot();
        // The frame shown at the start, then each finished frame.
        let produced = snap.frame_count - start.frame_count;
        assert!(produced >= 5, "only {produced} frames");
        assert_eq!(frames.len() as u64, produced + 1);
    }

    #[test]
    fn switching_the_standard_ends_a_recording() {
        use c64_core::VideoStandard;
        let emu = Emulator::start(Roms::default(), || {});
        let snap = emu.snapshot();
        assert_eq!(snap.timing.standard, VideoStandard::Pal);
        // Nothing to do: no publication with a message.
        emu.send(Command::SetVideoStandard(VideoStandard::Pal));
        let snap = next(&emu, snap.version);
        assert!(snap.message.is_none());

        let (tx, rx) = mpsc::channel();
        emu.send(Command::Record(Some(tx)));
        emu.send(Command::SetVideoStandard(VideoStandard::Ntsc));
        let mut snap = next(&emu, snap.version);
        while snap.timing.standard != VideoStandard::Ntsc {
            snap = next(&emu, snap.version);
        }
        assert_eq!(snap.frame.len(), 384 * 247);
        let message = snap.message.unwrap().0;
        assert!(message.starts_with("C64 switched to NTSC."), "{message}");
        assert!(message.contains("recording stopped"), "{message}");
        // The channel is closed: only the frame of the PAL machine came.
        let frames: Vec<Vec<u8>> = rx.iter().map(|c| c.frame).collect();
        assert!(frames.iter().all(|f| f.len() == 384 * 272));
    }

    #[test]
    fn recording_writes_a_gif() {
        let path =
            std::env::temp_dir().join(format!("kernal-studio-video-{}.gif", std::process::id()));
        let emu = Emulator::start(Roms::default(), || {});
        let (rec, sink) = crate::video::Recording::start(
            &path,
            crate::video::Format::Gif,
            c64_core::Machine::C64,
            &Timing::PAL,
        )
        .unwrap();
        emu.send(Command::Record(Some(sink)));
        run_frames(&emu, 10);
        emu.send(Command::Pause);
        emu.send(Command::Record(None));
        rec.join().unwrap();
        let data = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let mut dec = gif::DecodeOptions::new().read_info(&data[..]).unwrap();
        assert_eq!((dec.width(), dec.height()), (384, 272));
        let mut delay = 0u32;
        while let Some(f) = dec.read_next_frame().unwrap() {
            delay += f.delay as u32;
        }
        // At least a few frames of 2 hundredths of a second.
        assert!(
            delay >= 10 && delay.is_multiple_of(2),
            "duration {delay} cs"
        );
    }

    #[test]
    fn the_screen_editor_is_recognized() {
        // A KERNAL reduced to the loop that waits for a key, and another one for BRK.
        let mut kernal = vec![0u8; 0x2000];
        kernal[..3].copy_from_slice(&[0x4c, 0x00, 0xe0]);
        // Reset: no key waits in the buffer.
        kernal[0x10..0x17].copy_from_slice(&[0xa9, 0x00, 0x85, 0xc6, 0x4c, 0xcd, 0xe5]);
        kernal[0x5cd..0x5d0].copy_from_slice(&[0x4c, 0xcd, 0xe5]);
        kernal[0x1ffc..].copy_from_slice(&[0x10, 0xe0, 0x00, 0xe0]);
        let mut roms = Roms::default();
        roms.set_kernal(kernal).unwrap();
        let emu = Emulator::start(roms, || {});
        let wait = |editing: bool| {
            for _ in 0..1000 {
                if emu.snapshot().editing == editing {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            false
        };
        emu.send(Command::Run);
        assert!(wait(true), "editor not seen");
        // A program runs: BRK leads to the other loop.
        emu.send(Command::Pause);
        emu.send(Command::SetRegister(Register::Pc, 0xc000));
        emu.send(Command::Run);
        assert!(wait(false), "still in the editor");
    }

    /// Run for some frames, not for a duration: a busy computer draws fewer in the same time.
    fn run_frames(emu: &Emulator, frames: u64) {
        let start = emu.snapshot().frame_count;
        emu.send(Command::Run);
        for _ in 0..1000 {
            if emu.snapshot().frame_count >= start + frames {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the emulator does not run");
    }

    #[test]
    fn recording_writes_an_mp4() {
        let path =
            std::env::temp_dir().join(format!("kernal-studio-video-{}.mp4", std::process::id()));
        let emu = Emulator::start(Roms::default(), || {});
        let format = crate::video::Format::Mp4 { scale: 2 };
        let machine = c64_core::Machine::C64;
        let (rec, sink) =
            crate::video::Recording::start(&path, format, machine, &Timing::PAL).unwrap();
        emu.send(Command::Record(Some(sink)));
        run_frames(&emu, 10);
        emu.send(Command::Pause);
        emu.send(Command::Record(None));
        rec.join().unwrap();
        let data = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        // The index is written last: the file is complete.
        let table: [&[u8; 4]; 6] = [b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stsz"];
        let sizes = crate::mp4::tests::find(&data, &table).unwrap();
        let pictures = u32::from_be_bytes(sizes[8..12].try_into().unwrap());
        assert!(pictures >= 5, "{pictures} pictures");
    }

    /// The sound is recorded without a sound card and when muted, as long as the picture.
    #[test]
    fn a_recording_has_the_sound_of_its_frames() {
        let emu = Emulator::start(Roms::default(), || {});
        emu.send(Command::Mute(true));
        let start = emu.snapshot().frame_count;
        let (tx, rx) = mpsc::channel();
        emu.send(Command::Record(Some(tx)));
        emu.send(Command::Run);
        for _ in 0..1000 {
            if emu.snapshot().frame_count >= start + 25 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        emu.send(Command::Pause);
        emu.send(Command::Record(None));
        let captures: Vec<_> = rx.iter().collect();
        assert!(captures.len() >= 20, "{} frames", captures.len());
        assert!(captures.iter().all(|c| c.rate == RECORDING_SAMPLE_RATE));
        let samples: usize = captures.iter().map(|c| c.samples.len()).sum();
        // The first frame was on the screen before; 957.6 samples in each of the others.
        let expected = (captures.len() - 1) as f64 * 957.6;
        assert!(
            (samples as f64 - expected).abs() <= 1000.0,
            "{samples} samples for {} frames",
            captures.len()
        );
    }

    #[test]
    fn basic_7_gosub_frames_are_counted() {
        // Measured in the emulated C128: GOSUB, FOR then DO, from $09FF down.
        let mut ram = vec![0u8; 0x10000];
        let frames: &[(u8, usize)] = &[(0x8d, 5), (0x81, 18), (0xeb, 5), (0x8d, 5)];
        let mut at = 0x09ff;
        for &(token, size) in frames {
            at -= size;
            ram[at] = token;
        }
        ram[0x7d..0x7f].copy_from_slice(&(at as u16).to_le_bytes());
        assert_eq!(super::basic_stack_depth(&ram, 0x7d, 0x09ff), 2);
        ram[0x7d..0x7f].copy_from_slice(&0x09ffu16.to_le_bytes());
        assert_eq!(super::basic_stack_depth(&ram, 0x7d, 0x09ff), 0);
    }
}
