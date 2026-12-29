//! Trace comparison with VICE: our emulator and VICE (driven through its
//! binary monitor) run the same program one instruction at a time; after
//! each instruction we compare the registers, the 6510 port and the elapsed
//! time (beam position).
//!
//! VICE does not report bus accesses one by one: their effect is checked by
//! comparing the whole RAM at the end, and their duration by the beam
//! position after each instruction.

use std::collections::VecDeque;

use c64_core::{C64, Timing, VideoStandard};

use crate::vice_monitor::{MAX_STEPS, Monitor, Regs, launch, launch_with};

/// Registers of our emulator, in the VICE format.
pub fn our_regs(c64: &C64) -> Regs {
    let s = c64.cpu_state();
    Regs {
        pc: s.pc,
        a: s.a,
        x: s.x,
        y: s.y,
        sp: s.sp,
        p: s.p,
        port_dir: c64.mem.port_ddr,
        // x128 shows $00 until the KERNAL first sets the direction of the
        // 8502 port, then the levels read, as x64sc does.
        port: if c64.mem.c128.is_some() && c64.mem.port_ddr == 0 {
            0
        } else {
            c64.mem.port_read()
        },
        line: c64.mem.beam().0,
        cycle: c64.mem.beam().1 as u16,
    }
}

/// Beam position in cycles since the start of the frame.
pub fn beam(r: &Regs, t: &Timing) -> i64 {
    r.line as i64 * t.cycles_per_line as i64 + r.cycle as i64
}

/// Cycles elapsed since `start`, modulo one frame.
pub fn elapsed(start: &Regs, now: &Regs, t: &Timing) -> i64 {
    (beam(now, t) - beam(start, t)).rem_euclid(t.cycles_per_frame() as i64)
}

fn flags(p: u8) -> String {
    "NV-BDIZC"
        .chars()
        .enumerate()
        .map(|(i, c)| {
            if p & (0x80 >> i) != 0 {
                c
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect()
}

/// One trace line: registers, port, beam position, and time elapsed since
/// the starting point.
pub fn format_regs(r: &Regs, since_start: i64) -> String {
    format!(
        "PC={:04X} A={:02X} X={:02X} Y={:02X} SP={:02X} P={} 00={:02X} 01={:02X} line={:03} cycle={:02} t={}",
        r.pc,
        r.a,
        r.x,
        r.y,
        r.sp,
        flags(r.p),
        r.port_dir,
        r.port,
        r.line,
        r.cycle,
        since_start
    )
}

/// Fields that differ. Bits 4 and 5 of P do not exist in the register (B and
/// the unused bit): ignored. Time is compared as cycles elapsed since the
/// start, so as not to depend on the cycle numbering convention.
pub fn differences(
    vice: &Regs,
    vice_start: &Regs,
    ours: &Regs,
    our_start: &Regs,
    t: &Timing,
) -> Vec<&'static str> {
    let mut d = Vec::new();
    let pairs: [(&str, u16, u16); 9] = [
        ("PC", vice.pc, ours.pc),
        ("A", vice.a.into(), ours.a.into()),
        ("X", vice.x.into(), ours.x.into()),
        ("Y", vice.y.into(), ours.y.into()),
        ("SP", vice.sp.into(), ours.sp.into()),
        ("P", (vice.p | 0x30).into(), (ours.p | 0x30).into()),
        ("$00", vice.port_dir.into(), ours.port_dir.into()),
        ("$01", vice.port.into(), ours.port.into()),
        (
            "time",
            elapsed(vice_start, vice, t) as u16,
            elapsed(our_start, ours, t) as u16,
        ),
    ];
    for (name, a, b) in pairs {
        if a != b {
            d.push(name);
        }
    }
    d
}

/// Most cycles our side waits for VICE in a catch-up.
const MAX_CATCH_UP: i64 = 16;

/// VICE one instruction at a time, run in groups (see
/// [`Monitor::run_steps`]).
struct Steps<'a> {
    vice: &'a mut Monitor,
    ready: VecDeque<Regs>,
}

impl Steps<'_> {
    /// Registers after the next instruction. `left`: how many more are
    /// certainly wanted, this one included; VICE never runs further.
    fn next(&mut self, left: u64) -> Result<Regs, String> {
        if self.ready.is_empty() {
            self.ready = self.vice.run_steps(left.clamp(1, MAX_STEPS))?.into();
        }
        self.ready
            .pop_front()
            .ok_or_else(|| "VICE ran nothing".into())
    }

    /// The CPU of VICE jammed on the last instruction given.
    fn jammed(&self) -> bool {
        self.vice.jammed && self.ready.is_empty()
    }
}

/// Address held by an interrupt vector, as seen by the CPU.
fn vector(c64: &C64, addr: u16) -> u16 {
    u16::from_le_bytes([c64.peek(addr), c64.peek(addr.wrapping_add(1))])
}

/// Result of a comparison.
pub struct Report {
    pub instructions: u64,
    /// First divergence: description and context lines.
    pub divergence: Option<String>,
    /// Number of diverging instructions (more than one only with
    /// `continue_after`).
    pub divergences: u64,
    /// Instructions where one side took up to 16 cycles more than the
    /// other (with `Session::catch_up`): (instruction number, cycles VICE
    /// took more; negative when ours took more). Our side waits for VICE;
    /// when it is late, the TED's beam moves back, or else the difference is
    /// kept until VICE makes it up.
    pub catch_ups: Vec<(u64, i64)>,
    /// RAM addresses that differ at the end (if no divergence).
    pub ram_differences: Vec<(u16, u8, u8)>,
    /// Both full traces, if requested.
    pub vice_trace: Vec<String>,
    pub our_trace: Vec<String>,
}

/// Runs `count` instructions on both sides from synchronized states, and
/// stops at the first divergence. With `continue_after`, goes on by copying
/// the VICE registers into ours after each divergence (to see a series of
/// discrepancies). After a divergence VICE may be up to [`MAX_STEPS`]
/// instructions further.
///
/// An interrupt is a separate step on our side; if only one of the two sides
/// has just entered a handler (PC = IRQ or NMI vector), the other one takes
/// one more step to realign.
pub fn compare(
    vice: &mut Monitor,
    c64: &mut C64,
    count: u64,
    context: usize,
    keep_traces: bool,
    continue_after: bool,
    catch_up: bool,
) -> Result<Report, String> {
    let vice_start = vice.registers()?;
    let our_start = our_regs(c64);
    let t = c64.timing();
    let mut history: VecDeque<(Regs, Regs)> = VecDeque::new();
    let line = |r: &Regs, start: &Regs| format_regs(r, elapsed(start, r, t));
    let mut report = Report {
        instructions: 0,
        divergence: None,
        divergences: 0,
        catch_ups: Vec::new(),
        ram_differences: Vec::new(),
        vice_trace: Vec::new(),
        our_trace: Vec::new(),
    };
    let push = |report: &mut Report, history: &mut VecDeque<(Regs, Regs)>, v: &Regs, o: &Regs| {
        if keep_traces {
            report.vice_trace.push(line(v, &vice_start));
            report.our_trace.push(line(o, &our_start));
        }
        history.push_back((*v, *o));
        if history.len() > context + 1 {
            history.pop_front();
        }
    };
    push(&mut report, &mut history, &vice_start, &our_start);
    // Cycles our side is ahead of VICE after catch-ups (VICE faster).
    let mut ahead = 0i64;
    let mut steps = Steps {
        vice,
        ready: VecDeque::new(),
    };
    for n in 0..count {
        let mut v = steps.next(count - n)?;
        c64.step();
        let mut o = our_regs(c64);
        if v.pc != o.pc {
            let handlers = [vector(c64, 0xfffe), vector(c64, 0xfffa)];
            if handlers.contains(&o.pc) && !handlers.contains(&v.pc) {
                v = steps.next(count - n)?;
            } else if handlers.contains(&v.pc) && !handlers.contains(&o.pc) {
                c64.step();
                o = our_regs(c64);
            }
        }
        report.instructions = n + 1;
        let mut diff = differences(&v, &vice_start, &o, &our_start, t);
        if catch_up && diff.contains(&"time") {
            let frame = t.cycles_per_frame() as i64;
            let gap = elapsed(&vice_start, &v, t) - elapsed(&our_start, &o, t) + ahead;
            // From -frame/2 to frame/2: VICE later (> 0) or earlier.
            let mut late = (gap + frame / 2).rem_euclid(frame) - frame / 2;
            if late.abs() <= MAX_CATCH_UP {
                if late != 0 {
                    report.catch_ups.push((n + 1, late));
                }
                if late > 0 {
                    let back = late.min(ahead);
                    ahead -= back;
                    late -= back;
                    c64.mem.idle_cycles(late as u64);
                } else if !c64.mem.ted_move_beam_back((-late) as u8) {
                    ahead -= late;
                }
                o = our_regs(c64);
                diff.retain(|d| *d != "time");
            }
        }
        push(&mut report, &mut history, &v, &o);
        if !diff.is_empty() || steps.jammed() != c64.cpu.jammed {
            let mut text = format!(
                "Divergence after {} instructions: {}\n",
                n + 1,
                if diff.is_empty() {
                    "CPU jammed (JAM) on one side only".to_string()
                } else {
                    diff.join(", ")
                }
            );
            for (i, (v, o)) in history.iter().enumerate() {
                let mark = if i + 1 == history.len() { "≠" } else { " " };
                let (vl, ol) = (line(v, &vice_start), line(o, &our_start));
                text.push_str(&format!("{mark} VICE: {vl}\n{mark} ours: {ol}\n"));
            }
            report.divergences += 1;
            if report.divergence.is_none() {
                report.divergence = Some(text);
            }
            if !continue_after {
                return Ok(report);
            }
            c64.cpu.pc = v.pc;
            c64.cpu.a = v.a;
            c64.cpu.x = v.x;
            c64.cpu.y = v.y;
            c64.cpu.sp = v.sp;
            c64.cpu.p = v.p;
        }
        if c64.cpu.jammed {
            break;
        }
    }
    let theirs = vice.ram(0x0000, 0xffff)?;
    report.ram_differences = theirs
        .iter()
        .zip(c64.mem.ram.iter())
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(i, (&a, &b))| (i as u16, a, b))
        .collect();
    Ok(report)
}

/// Keyboard wait loop of KERNAL 901227-03 (READY. shown).
pub const KERNAL_IDLE: u16 = 0xe5cd;

/// VICE started without a window and our emulator, synchronized on reset.
pub struct Session {
    child: std::process::Child,
    /// WAV file VICE writes its sound to (deleted at the end).
    wav: std::path::PathBuf,
    pub vice: Monitor,
    pub c64: C64,
    /// Registers of both sides at the start (after reset).
    pub vice_start: Regs,
    pub our_start: Regs,
    /// When one side takes up to 16 more cycles on an instruction, the
    /// comparison goes on (counted in [`Report::catch_ups`]).
    pub catch_up: bool,
}

/// A new file for the sound VICE has to write.
fn throwaway_wav() -> Result<std::path::PathBuf, String> {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let dir = crate::workspace_root().join("target").join("traces");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Ok(dir.join(format!("vice-sound-{}-{n}.wav", std::process::id())))
}

/// Several VICE start at once when tests run in parallel, and one sometimes
/// closes the connection to its monitor: up to two more tries.
fn three_tries(start: impl Fn() -> Result<Session, String>) -> Result<Session, String> {
    for _ in 0..2 {
        match start() {
            Err(e) if e.contains("VICE") => eprintln!("VICE did not start ({e}): one more try."),
            result => return result,
        }
    }
    start()
}

impl Session {
    /// Starts VICE (`-console`: no window, no 1541 drive) with the ROMs from
    /// `c64.toml`, synchronizes it on the first instruction after a hardware
    /// reset and puts our emulator in the same state (VICE RAM and registers
    /// copied). A PAL machine.
    pub fn start(vice_bin: &std::path::Path) -> Result<Self, String> {
        Self::start_with(vice_bin, VideoStandard::Pal)
    }

    /// [`Session::start`] with a machine of the given standard (VICE
    /// `-pal` or `-ntsc`, a 6569 or a 6567R8).
    pub fn start_with(vice_bin: &std::path::Path, standard: VideoStandard) -> Result<Self, String> {
        Self::start_model(vice_bin, standard, false)
    }

    /// [`Session::start_with`], and with `new_vic` a VIC-II of the later
    /// models on both sides (VICE `-VICIImodel 8565` or `8562`).
    pub fn start_model(
        vice_bin: &std::path::Path,
        standard: VideoStandard,
        new_vic: bool,
    ) -> Result<Self, String> {
        Self::start_machine(
            vice_bin,
            standard,
            new_vic,
            c64_core::sid::SidModel::Mos6581,
        )
    }

    /// [`Session::start_model`], and the SID model of both sides (VICE
    /// `-sidmodel 0` for the 6581, `1` for the 8580).
    pub fn start_machine(
        vice_bin: &std::path::Path,
        standard: VideoStandard,
        new_vic: bool,
        sid: c64_core::sid::SidModel,
    ) -> Result<Self, String> {
        three_tries(|| Self::start_machine_once(vice_bin, standard, new_vic, sid))
    }

    /// [`Session::start`] with this CRT file plugged in on both sides, and
    /// its RAM cleared. VICE presses the freeze button each time its CPU
    /// comes to `freeze`, once checkpoint 1 is enabled.
    pub fn start_cartridge(
        vice_bin: &std::path::Path,
        crt: &[u8],
        freeze: u16,
    ) -> Result<Self, String> {
        three_tries(|| Self::start_cartridge_once(vice_bin, crt, freeze))
    }

    fn start_cartridge_once(
        vice_bin: &std::path::Path,
        crt: &[u8],
        freeze: u16,
    ) -> Result<Self, String> {
        let Some(mut c64) = crate::boot_c64() else {
            return Err("ROMs not configured in c64.toml".into());
        };
        let roms = crate::load_config().roms;
        let wav = throwaway_wav()?;
        let file = wav.with_extension("crt");
        std::fs::write(&file, crt).map_err(|e| format!("{}: {e}", file.display()))?;
        let mut cmd = std::process::Command::new(vice_bin);
        cmd.args(["-default", "-console", "-model", "c64", "-drive8type", "0"])
            .args(["-warp", "-sound", "-sounddev", "dummy"])
            .args(["-raminitstartvalue", "0", "-raminitvalueinvert", "0"])
            .args(["-raminitpatterninvert", "0", "-raminitstartrandom", "0"])
            .args(["-raminitrandomchance", "0"]);
        for (option, rom) in [
            ("-kernal", &roms.kernal),
            ("-basic", &roms.basic),
            ("-chargen", &roms.chargen),
        ] {
            cmd.arg(option).arg(rom.as_deref().expect("booted with it"));
        }
        cmd.arg("-cartcrt").arg(&file);
        let commands = format!("trace exec {freeze:04x}\ncommand 1 \"cartfreeze\"\ndisable 1\n");
        let started = launch_with(&cmd, &commands);
        // Read before the monitor answers.
        let _ = std::fs::remove_file(&file);
        let (child, mut vice) = started?;
        let mut guard = ChildGuard(Some(child));
        c64.set_cartridge(Some(c64_core::Cartridge::from_crt(crt)?));
        let vice_start = vice.registers()?;
        let our_start = our_regs(&c64);
        Ok(Self {
            child: guard.0.take().unwrap(),
            wav,
            vice,
            c64,
            vice_start,
            our_start,
            catch_up: false,
        })
    }

    fn start_machine_once(
        vice_bin: &std::path::Path,
        standard: VideoStandard,
        new_vic: bool,
        sid: c64_core::sid::SidModel,
    ) -> Result<Self, String> {
        let roms = crate::load_config().roms;
        let (Some(k), Some(b), Some(c)) = (roms.kernal, roms.basic, roms.chargen) else {
            return Err("ROMs not configured in c64.toml".into());
        };
        let wav = throwaway_wav()?;
        let mut cmd = std::process::Command::new(vice_bin);
        cmd.args(["-default", "-console", "-model"])
            .arg(match standard {
                VideoStandard::Pal => "c64",
                VideoStandard::Ntsc => "ntsc",
            })
            .args(if new_vic {
                vec![
                    "-VICIImodel",
                    match standard {
                        VideoStandard::Pal => "8565",
                        VideoStandard::Ntsc => "8562",
                    },
                ]
            } else {
                vec![]
            })
            // The VICE SID only advances when sound goes to a real device
            // (the "dummy" output leaves it frozen, and without sound OSC3 is
            // faked): output to a throwaway WAV file.
            .args([
                "-sound",
                "-sidengine",
                "1",
                "-sidmodel",
                match sid {
                    c64_core::sid::SidModel::Mos6581 => "0",
                    c64_core::sid::SidModel::Mos8580 => "1",
                },
                "-sounddev",
                "wav",
            ])
            .arg("-soundarg")
            .arg(&wav)
            // No 1541 drive: we do not emulate one (it holds the serial bus
            // DATA line low at boot, which shows in $DD00).
            .args(["-drive8type", "0"])
            .arg("-kernal")
            .arg(&k)
            .arg("-basic")
            .arg(&b)
            .arg("-chargen")
            .arg(&c);
        let (child, mut vice) = launch(&cmd)?;
        // `child` is killed by Drop even if what follows fails.
        let mut guard = ChildGuard(Some(child));
        // Same starting point: the first instruction after reset. The
        // machine resumes by itself after the reset.
        vice.break_at(0xfce2, true)?;
        vice.reset(true)?;
        let pc = vice.wait_stop()?;
        if pc != 0xfce2 {
            return Err(format!("VICE stopped at ${pc:04X} instead of $FCE2"));
        }
        let Some(mut c64) = crate::boot_c64() else {
            return Err("ROMs not configured".into());
        };
        c64.set_video_standard(standard);
        c64.mem.sid.set_model(sid);
        let ram = vice.ram(0x0000, 0xffff)?;
        c64.mem.ram.copy_from_slice(&ram);
        let vice_start = vice.registers()?;
        // Reset sets neither A, X, Y nor the initial SP value: take the
        // VICE ones.
        c64.cpu.a = vice_start.a;
        c64.cpu.x = vice_start.x;
        c64.cpu.y = vice_start.y;
        c64.cpu.sp = vice_start.sp;
        c64.cpu.p = vice_start.p;
        let our_start = our_regs(&c64);
        Ok(Self {
            child: guard.0.take().unwrap(),
            wav,
            vice,
            c64,
            vice_start,
            our_start,
            catch_up: false,
        })
    }

    /// Starts x128 (found next to `vice_bin`, flat PAL C128, no drive) with
    /// the C128 ROMs of `c64.toml`, synchronized on the first instruction of
    /// the 8502 ($FF3D, after the Z80 handed over in VICE), and our C128
    /// reset to the same instruction with the same registers. RAM is not
    /// copied: the KERNAL sets up what it reads.
    pub fn start_c128(vice_bin: &std::path::Path) -> Result<Self, String> {
        three_tries(|| Self::start_c128_once(vice_bin))
    }

    fn start_c128_once(vice_bin: &std::path::Path) -> Result<Self, String> {
        let roms = crate::load_config().roms;
        let (Some(k), Some(lo), Some(hi), Some(c)) = (
            roms.c128_kernal,
            roms.c128_basic_lo,
            roms.c128_basic_hi,
            roms.c128_chargen,
        ) else {
            return Err("C128 ROMs not configured in c64.toml".into());
        };
        let x128 = vice_bin.with_file_name("x128");
        let wav = throwaway_wav()?;
        let mut cmd = std::process::Command::new(&x128);
        cmd.args(["-default", "-console", "-pal"])
            .args([
                "-sound",
                "-sidengine",
                "1",
                "-sidmodel",
                "0",
                "-sounddev",
                "wav",
            ])
            .arg("-soundarg")
            .arg(&wav)
            .args(["-drive8type", "0"])
            .arg("-kernal")
            .arg(&k)
            .arg("-basiclo")
            .arg(&lo)
            .arg("-basichi")
            .arg(&hi)
            .arg("-chargen")
            .arg(&c);
        let (child, mut vice) = launch(&cmd)?;
        // `child` is killed by Drop even if what follows fails.
        let mut guard = ChildGuard(Some(child));
        vice.break_at(0xff3d, true)?;
        vice.reset(true)?;
        let pc = vice.wait_stop()?;
        if pc != 0xff3d {
            return Err(format!("x128 stopped at ${pc:04X} instead of $FF3D"));
        }
        let Some(mut c64) = crate::boot_c128() else {
            return Err("C128 ROMs not configured".into());
        };
        if c64.cpu.pc != 0xff3d {
            return Err(format!("our C128 starts at ${:04X}", c64.cpu.pc));
        }
        let vice_start = vice.registers()?;
        // In VICE the Z80 ran first: bring our beam to the same place.
        let t = c64.timing();
        let ours = our_regs(&c64);
        let behind =
            (beam(&vice_start, t) - beam(&ours, t)).rem_euclid(t.cycles_per_frame() as i64);
        c64.mem.idle_cycles(behind as u64);
        c64.cpu.a = vice_start.a;
        c64.cpu.x = vice_start.x;
        c64.cpu.y = vice_start.y;
        c64.cpu.sp = vice_start.sp;
        c64.cpu.p = vice_start.p;
        let our_start = our_regs(&c64);
        Ok(Self {
            child: guard.0.take().unwrap(),
            wav,
            vice,
            c64,
            vice_start,
            our_start,
            catch_up: false,
        })
    }

    /// Starts xplus4 (next to `vice_bin`, no drive) as a C16 or Plus/4 with
    /// the ROMs of `c64.toml`, synchronized on the first instruction after
    /// reset, and our machine in the same state (VICE RAM and registers
    /// copied).
    pub fn start_ted(
        vice_bin: &std::path::Path,
        machine: c64_core::Machine,
        standard: VideoStandard,
    ) -> Result<Self, String> {
        Self::start_ted_with(vice_bin, machine, standard, false)
    }

    /// [`Session::start_ted`], with a 1551 as drive 8 in VICE when
    /// `drive_1551` (its ROM from VICE's own folder).
    pub fn start_ted_with(
        vice_bin: &std::path::Path,
        machine: c64_core::Machine,
        standard: VideoStandard,
        drive_1551: bool,
    ) -> Result<Self, String> {
        Self::start_ted_with_disk(vice_bin, machine, standard, drive_1551, None)
    }

    /// [`Session::start_ted_with`], with `disk` in drive 8 of VICE.
    pub fn start_ted_with_disk(
        vice_bin: &std::path::Path,
        machine: c64_core::Machine,
        standard: VideoStandard,
        drive_1551: bool,
        disk: Option<&std::path::Path>,
    ) -> Result<Self, String> {
        three_tries(|| {
            Self::start_ted_with_disk_once(vice_bin, machine, standard, drive_1551, disk)
        })
    }

    fn start_ted_with_disk_once(
        vice_bin: &std::path::Path,
        machine: c64_core::Machine,
        standard: VideoStandard,
        drive_1551: bool,
        disk: Option<&std::path::Path>,
    ) -> Result<Self, String> {
        let roms = crate::load_config().roms;
        let (Some(k), Some(b)) = (
            match standard {
                VideoStandard::Pal => roms.plus4_kernal.clone(),
                VideoStandard::Ntsc => roms.plus4_kernal_ntsc.clone(),
            },
            roms.plus4_basic.clone(),
        ) else {
            return Err("C16 / Plus/4 ROMs not configured in c64.toml".into());
        };
        let xplus4 = vice_bin.with_file_name("xplus4");
        let wav = throwaway_wav()?;
        let model = match (machine, standard) {
            (c64_core::Machine::C16, VideoStandard::Pal) => "c16pal",
            (c64_core::Machine::C16, VideoStandard::Ntsc) => "c16ntsc",
            (_, VideoStandard::Pal) => "plus4pal",
            (_, VideoStandard::Ntsc) => "plus4ntsc",
        };
        let mut cmd = std::process::Command::new(&xplus4);
        cmd.args(["-default", "-console", "-model", model])
            .args(["-sound", "-sounddev", "wav"])
            .arg("-soundarg")
            .arg(&wav)
            .args(["-drive8type", if drive_1551 { "1551" } else { "0" }]);
        if let Some(d) = disk {
            cmd.arg("-8").arg(d);
        }
        cmd.arg("-kernal").arg(&k).arg("-basic").arg(&b);
        if machine == c64_core::Machine::Plus4 {
            if let Some(lo) = &roms.plus4_function_lo {
                cmd.arg("-functionlo").arg(lo);
            }
            if let Some(hi) = &roms.plus4_function_hi {
                cmd.arg("-functionhi").arg(hi);
            }
        }
        let (child, mut vice) = launch(&cmd)?;
        // `child` is killed by Drop even if what follows fails.
        let mut guard = ChildGuard(Some(child));
        // Line 0 of the TED is line 55 of xplus4 on PAL (measured with
        // $FF1C/$FF1D).
        vice.line_shift = Some(match standard {
            VideoStandard::Pal => (55, 312),
            VideoStandard::Ntsc => (55, 262),
        });
        let Some(mut c64) = crate::boot_ted(machine) else {
            return Err("C16 / Plus/4 ROMs not configured".into());
        };
        c64.set_video_standard(standard);
        let reset = c64.cpu.pc;
        vice.break_at(reset, true)?;
        vice.reset(true)?;
        let pc = vice.wait_stop()?;
        if pc != reset {
            return Err(format!(
                "xplus4 stopped at ${pc:04X} instead of ${reset:04X}"
            ));
        }
        let ram = vice.ram(0x0000, 0xffff)?;
        c64.mem.ram.copy_from_slice(&ram);
        let vice_start = vice.registers()?;
        // Bring our beam to VICE's, reset does not say where it is.
        let t = c64.timing();
        let ours = our_regs(&c64);
        let behind =
            (beam(&vice_start, t) - beam(&ours, t)).rem_euclid(t.cycles_per_frame() as i64);
        c64.mem.idle_cycles(behind as u64);
        c64.cpu.a = vice_start.a;
        c64.cpu.x = vice_start.x;
        c64.cpu.y = vice_start.y;
        c64.cpu.sp = vice_start.sp;
        c64.cpu.p = vice_start.p;
        let our_start = our_regs(&c64);
        Ok(Self {
            child: guard.0.take().unwrap(),
            wav,
            vice,
            c64,
            vice_start,
            our_start,
            catch_up: false,
        })
    }

    /// Runs both machines at full speed until READY. ($E5CD). Returns the
    /// boot time (modulo one frame) of VICE and of ours.
    pub fn run_to_ready(&mut self) -> Result<(i64, i64), String> {
        let idle = self.c64.mem.machine().rom().wait_key.0;
        self.vice.break_at(idle, true)?;
        self.vice.run_until_stop()?;
        let v1 = self.vice.registers()?;
        let start = self.c64.cpu.cycles;
        while self.c64.cpu.pc != idle {
            self.c64.step();
            if self.c64.cpu.cycles - start > 10_000_000 {
                return Err("our emulator never reaches READY.".into());
            }
        }
        let o1 = our_regs(&self.c64);
        let t = self.c64.timing();
        Ok((
            elapsed(&self.vice_start, &v1, t),
            elapsed(&self.our_start, &o1, t),
        ))
    }

    /// [`Session::run_to_ready`], then copies the VICE RAM, puts the program
    /// in memory on both sides and the PC on its entry point. Returns the
    /// boot times, the load address and the entry point.
    pub fn load_program(&mut self, prg: &[u8]) -> Result<(i64, i64, u16, u16), String> {
        let times = self.run_to_ready()?;
        let ram = self.vice.ram(0x0000, 0xffff)?;
        self.c64.mem.ram.copy_from_slice(&ram);
        let (load, _, entry) = self.c64.load_prg(prg)?;
        let len = prg.len().saturating_sub(2);
        let data = self.c64.mem.ram[load as usize..load as usize + len].to_vec();
        self.vice.set_ram(load, &data)?;
        // End-of-BASIC-program pointers (VARTAB, ARYTAB, STREND).
        let ptrs = self.c64.mem.ram[0x2d..0x33].to_vec();
        self.vice.set_ram(0x2d, &ptrs)?;
        self.vice.set_pc(entry)?;
        self.c64.cpu.pc = entry;
        Ok((times.0, times.1, load, entry))
    }

    /// Compares `count` instructions (see [`compare`]).
    pub fn compare(&mut self, count: u64, context: usize, keep: bool) -> Result<Report, String> {
        compare(
            &mut self.vice,
            &mut self.c64,
            count,
            context,
            keep,
            false,
            self.catch_up,
        )
    }

    /// Compares without stopping at divergences (see [`compare`]).
    pub fn compare_all(
        &mut self,
        count: u64,
        context: usize,
        keep: bool,
    ) -> Result<Report, String> {
        compare(
            &mut self.vice,
            &mut self.c64,
            count,
            context,
            keep,
            true,
            self.catch_up,
        )
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.wav);
    }
}

struct ChildGuard(Option<std::process::Child>);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(c) = &mut self.0 {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elapsed_wraps_at_frame_end() {
        let start = Regs {
            line: 311,
            cycle: 60,
            ..Regs::default()
        };
        let now = Regs {
            line: 0,
            cycle: 2,
            ..Regs::default()
        };
        assert_eq!(elapsed(&start, &now, &Timing::PAL), 5);
    }

    #[test]
    fn differences_ignore_b_and_unused_flags() {
        let a = Regs {
            p: 0x24,
            ..Regs::default()
        };
        let b = Regs {
            p: 0x34,
            ..Regs::default()
        };
        let t = &Timing::PAL;
        assert!(differences(&a, &a, &b, &b, t).is_empty());
        let c = Regs { x: 1, ..b };
        assert_eq!(differences(&a, &a, &c, &b, t), ["X"]);
        assert_eq!(flags(0xa5), "Nv-bdIzC");
    }
}
