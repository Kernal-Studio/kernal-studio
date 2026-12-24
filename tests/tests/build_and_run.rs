//! Full chain: KickAss → PRG → load → run → result on
//! screen. Skipped if KickAss or the ROMs are not configured.

use std::path::PathBuf;

use c64_core::{C64, Launch};
use c64_tests::{boot_c64, kickass, screen_codes, workspace_root};
use c64_toolchain::Severity;

const PAL_CLOCK_HZ: u32 = c64_core::Timing::PAL.clock_hz;

fn fixture(name: &str) -> PathBuf {
    workspace_root().join("tests/fixtures/asm").join(name)
}

fn out_dir(test: &str) -> PathBuf {
    workspace_root().join("target/kickass-tests").join(test)
}

/// Boots the C64 to the prompt, loads and starts the PRG, then lets it run
/// for half a second.
fn run_prg(prg: &[u8]) -> Option<(C64, Launch)> {
    let mut c64 = boot_c64()?;
    assert!(
        c64.run_until_basic_ready(5 * PAL_CLOCK_HZ as u64),
        "READY. prompt never reached"
    );
    let launch = c64.load_and_launch(prg).unwrap();
    c64.run_for(PAL_CLOCK_HZ as u64 / 2);
    Some((c64, launch))
}

#[test]
fn basic_program_runs_and_prints() {
    let Some(ka) = kickass() else { return };
    let build = ka
        .assemble(&fixture("hello.asm"), &out_dir("hello"))
        .unwrap();
    assert!(
        build.success,
        "build: {:?}\n{}",
        build.diagnostics, build.log
    );
    assert!(
        build
            .symbols
            .iter()
            .any(|s| s.name == "start" && s.is_label && s.value == 0x080e)
    );

    let prg = std::fs::read(build.prg.unwrap()).unwrap();
    let Some((c64, launch)) = run_prg(&prg) else {
        return;
    };
    assert_eq!(launch, Launch::BasicRun);

    let row = 0x0400 + 10 * 40;
    let text = screen_codes("HELLO FROM KICKASS");
    assert_eq!(&c64.mem.ram[row..row + text.len()], &text[..]);
    assert!(
        c64.mem.color_ram[10 * 40..10 * 40 + text.len()]
            .iter()
            .all(|&c| c & 0x0f == 7)
    );
    assert_eq!(c64.peek(0xd020) & 0x0f, 0);
    // The CPU spins in the program's `forever` loop.
    let forever = build_symbol(&build.symbols, "forever");
    assert!(
        (forever..forever + 3).contains(&c64.cpu.pc),
        "PC=${:04X}",
        c64.cpu.pc
    );
    // And it shows in the frame: the 'H' is drawn in yellow.
    let frame = c64.mem.vic.frame();
    let cell: Vec<u8> = (0..8)
        .flat_map(|y| (0..8).map(move |x| (x, y)))
        .map(|(x, y)| frame[(35 + 80 + y) * c64_core::Timing::PAL.frame_width + 32 + x])
        .collect();
    assert!(cell.contains(&7), "no yellow pixel in the 'H'");
}

fn build_symbol(symbols: &[c64_toolchain::Symbol], name: &str) -> u16 {
    symbols.iter().find(|s| s.name == name).unwrap().value as u16
}

#[test]
fn machine_code_program_starts_at_load_address() {
    let Some(ka) = kickass() else { return };
    let build = ka
        .assemble(&fixture("machine.asm"), &out_dir("machine"))
        .unwrap();
    assert!(build.success, "{:?}", build.diagnostics);
    let prg = std::fs::read(build.prg.unwrap()).unwrap();
    assert_eq!(&prg[..2], &[0x00, 0xc0]);
    let Some((c64, launch)) = run_prg(&prg) else {
        return;
    };
    assert_eq!(launch, Launch::Jump(0xc000));
    assert_eq!(c64.peek(0xd021) & 0x0f, 2);
    assert_eq!(c64.mem.ram[0x0400], 0x01);
    let done = build_symbol(&build.symbols, "done");
    assert!((done..done + 3).contains(&c64.cpu.pc));
}

#[test]
fn errors_point_to_the_imported_file() {
    let Some(ka) = kickass() else { return };
    let build = ka
        .assemble(&fixture("broken.asm"), &out_dir("broken"))
        .unwrap();
    assert!(!build.success);
    assert!(build.prg.is_none());
    let err = &build.diagnostics[0];
    assert_eq!(err.severity, Severity::Error);
    assert_eq!(
        err.file.as_deref(),
        Some(fixture("lib/bad.asm").canonicalize().unwrap().as_path())
    );
    assert_eq!((err.line, err.column), (2, 13));
    assert!(err.message.contains("nowhere"), "{}", err.message);
}

#[test]
fn missing_jar_is_reported() {
    let ka = c64_toolchain::KickAss::new("/nowhere/KickAss.jar");
    let err = ka
        .assemble(&fixture("machine.asm"), &out_dir("nojar"))
        .unwrap_err();
    assert!(err.contains("not found"), "{err}");
}
