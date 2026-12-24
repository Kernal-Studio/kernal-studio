//! Trace comparison with VICE.
//!
//! ```text
//! cargo run -p c64-tests --bin vice_trace -- boot [-n N] [--context K] [--traces] [--ntsc]
//! cargo run -p c64-tests --bin vice_trace -- <program> [-n N] [--context K] [--traces] [--ntsc]
//! ```
//!
//! VICE (`[tests] vice` in `c64.toml`) is started without a window
//! (`-console`) with its binary monitor, the same ROMs as ours and no drive.
//! Both machines start from the same reset: VICE stops on the first KERNAL
//! instruction, and we copy its RAM and registers.
//!
//! - `boot`: traces the first N instructions after reset.
//! - `<program>`: a test program (`raster`, `cia_irq`…, built with KickAss)
//!   or a `.prg` file. Both machines boot at full speed until the KERNAL
//!   keyboard wait ($E5CD), then the program is copied into memory, the PC
//!   set to its entry point, and N instructions are compared.
//!
//! After each instruction: PC, A, X, Y, SP, P, $00, $01 and the elapsed time
//! (beam position). Stops at the first divergence, showing the instructions
//! before it; otherwise compares the whole RAM at the end.
//! `--traces` writes both full traces to `target/traces/`; `--keep-going`
//! does not stop at the first divergence (the VICE registers are copied into
//! ours) and counts the diverging instructions. `--ntsc`: both machines are
//! NTSC (VICE `-model ntsc`, a 6567R8). `--sid 8580`: both SIDs are 8580s
//! (6581 by default). `--plus4` or `--c16`: both machines are that TED machine (VICE
//! `xplus4`, next to `x64sc`; ROMs `plus4_*` of `c64.toml`). `--catch-up`:
//! when one side takes up to 16 more cycles on an instruction (xplus4 times a
//! few instructions around the line start in ways decision 0022 lists), the
//! comparison goes on: ours waits for VICE or keeps its advance until VICE
//! makes it up; these instructions are counted.

use std::path::PathBuf;
use std::time::Instant;

use c64_tests::trace::{Session, format_regs};
use c64_tests::{
    CIA_PROGRAMS, TED_PROGRAMS, TED_TRACE_PROGRAMS, TRACE_PROGRAMS, VIC_PROGRAMS,
    build_vic_program, kickass, load_config, workspace_root,
};

fn usage() -> ! {
    eprintln!(
        "usage: vice_trace boot|<program>|<file.prg> [-n instructions] [--context K] [--traces] [--keep-going] [--catch-up] [--ntsc] [--sid 6581|8580] [--plus4|--c16]"
    );
    std::process::exit(2);
}

fn main() {
    let mut target = None;
    let mut count = None;
    let mut context = 8;
    let mut keep = false;
    let mut keep_going = false;
    let mut catch_up = false;
    let mut standard = c64_core::VideoStandard::Pal;
    let mut sid = c64_core::sid::SidModel::Mos6581;
    let mut ted = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "-n" => {
                count = Some(
                    args.next()
                        .and_then(|v| v.replace('_', "").parse().ok())
                        .unwrap_or_else(|| usage()),
                )
            }
            "--context" => {
                context = args
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or_else(|| usage())
            }
            "--traces" => keep = true,
            "--keep-going" => keep_going = true,
            "--catch-up" => catch_up = true,
            "--ntsc" => standard = c64_core::VideoStandard::Ntsc,
            "--plus4" => ted = Some(c64_core::Machine::Plus4),
            "--c16" => ted = Some(c64_core::Machine::C16),
            "--sid" => {
                sid = args
                    .next()
                    .and_then(|m| c64_core::sid::SidModel::from_key(&m))
                    .unwrap_or_else(|| usage())
            }
            _ if target.is_none() => target = Some(a),
            _ => usage(),
        }
    }
    let Some(target) = target else { usage() };
    let boot = target == "boot";
    let count = count.unwrap_or(if boot { 700_000 } else { 100_000 });

    let Some(vice_bin) = load_config().tests.vice else {
        eprintln!("[tests] vice is required in c64.toml.");
        std::process::exit(2);
    };
    let prg = if boot {
        None
    } else if [
        VIC_PROGRAMS,
        CIA_PROGRAMS,
        TRACE_PROGRAMS,
        TED_PROGRAMS,
        TED_TRACE_PROGRAMS,
    ]
    .iter()
    .any(|l| l.contains(&target.as_str()))
    {
        let Some(ka) = kickass() else {
            std::process::exit(2)
        };
        Some(std::fs::read(build_vic_program(&ka, &target)).expect("reading the PRG"))
    } else {
        Some(std::fs::read(&target).unwrap_or_else(|e| {
            eprintln!("{target}: {e}");
            std::process::exit(2)
        }))
    };
    let session = match ted {
        Some(machine) => Session::start_ted(&vice_bin, machine, standard),
        None => Session::start_machine(&vice_bin, standard, false, sid),
    };
    if let Err(e) = session.and_then(|mut s| {
        s.catch_up = catch_up;
        run(s, prg.as_deref(), count, context, keep, keep_going, &target)
    }) {
        eprintln!("Error: {e}");
        std::process::exit(1);
    }
}

fn run(
    mut s: Session,
    prg: Option<&[u8]>,
    count: u64,
    context: usize,
    keep: bool,
    keep_going: bool,
    name: &str,
) -> Result<(), String> {
    println!("Start (reset):");
    println!("  VICE: {}", format_regs(&s.vice_start, 0));
    println!("  ours: {}", format_regs(&s.our_start, 0));
    if let Some(prg) = prg {
        let (tv, to, load, entry) = s.load_program(prg)?;
        println!("READY. reached (time modulo one frame): VICE t={tv}, ours t={to}");
        if tv != to {
            println!(
                "  Warning: boot does not take the same time; run `vice_trace boot` to find the discrepancy."
            );
        }
        println!("Program loaded at ${load:04X}, entry ${entry:04X}.");
    }

    let t = Instant::now();
    let report = if keep_going {
        s.compare_all(count, context, keep)?
    } else {
        s.compare(count, context, keep)?
    };
    let secs = t.elapsed().as_secs_f64();
    println!(
        "{} instructions compared in {secs:.1} s ({:.0} per second).",
        report.instructions,
        report.instructions as f64 / secs.max(1e-9)
    );
    if s.catch_up {
        let total: i64 = report.catch_ups.iter().map(|c| c.1.abs()).sum();
        println!(
            "{} instructions took a different time ({total} cycles in all).",
            report.catch_ups.len()
        );
        for (n, late) in report.catch_ups.iter().take(40) {
            println!("  instruction {n}: VICE {late:+} cycles");
        }
    }
    if keep {
        let dir = workspace_root().join("target/traces");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let stem = PathBuf::from(name)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "trace".into());
        for (side, lines) in [("vice", &report.vice_trace), ("ours", &report.our_trace)] {
            let path = dir.join(format!("{stem}-{side}.txt"));
            std::fs::write(&path, lines.join("\n") + "\n").map_err(|e| e.to_string())?;
            println!("Trace: {}", path.display());
        }
    }
    if let Some(d) = report.divergence {
        println!("{d}");
        if keep_going {
            println!("{} diverging instructions in total.", report.divergences);
        }
        return Err("the traces diverge".into());
    }
    if report.ram_differences.is_empty() {
        println!("No divergence; RAM identical at the end.");
        Ok(())
    } else {
        println!(
            "No register divergence, but {} RAM bytes differ at the end:",
            report.ram_differences.len()
        );
        for (addr, v, o) in report.ram_differences.iter().take(32) {
            println!("  ${addr:04X}: VICE {v:02X}, ours {o:02X}");
        }
        Err("the RAM differs".into())
    }
}
