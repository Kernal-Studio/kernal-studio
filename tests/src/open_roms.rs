//! Open ROMs, the free replacement of the C64 ROMs, and the programs already assembled that
//! come with it in the test resources: what the CI and contributors have without the Commodore
//! ROMs nor Kick Assembler (decision 0012).

use std::path::PathBuf;

use c64_core::{C64, Roms, Timing};

use crate::{CIA_PROGRAMS, VIC_PROGRAMS, screen_lines, workspace_root};

/// Folder of the ROMs, of the assembled programs and of the pictures taken by VICE with these
/// ROMs, in the test resources.
pub const ROMS: &str = "open-roms";
pub const PROGRAMS: &str = "programs";
pub const CAPTURES: &str = "vice-captures/open-roms";

/// Its picture changes by a few pixels from one VICE run to the next with these ROMs.
pub const LEFT_OUT: &[&str] = &["splits"];

/// Programs without a picture, for the snapshots.
const OTHERS: &[&str] = &["sid_osc"];

/// Programs with a picture taken with Open ROMs.
pub fn captured_programs() -> impl Iterator<Item = &'static str> {
    VIC_PROGRAMS
        .iter()
        .chain(CIA_PROGRAMS)
        .copied()
        .filter(|name| !LEFT_OUT.contains(name))
}

/// Programs kept assembled in the test resources.
pub fn assembled_programs() -> impl Iterator<Item = &'static str> {
    captured_programs().chain(OTHERS.iter().copied())
}

/// The test resources: the folder named by `C64_TEST_RESOURCES`, which must then be complete,
/// or their repository next to this one. `None` (SKIPPED) without them.
pub fn resources() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("C64_TEST_RESOURCES") {
        let dir = workspace_root().join(dir);
        assert!(
            dir.join(ROMS).is_dir(),
            "C64_TEST_RESOURCES: no {ROMS} in {}",
            dir.display()
        );
        return Some(dir);
    }
    let dir = workspace_root().join("../test-resources");
    if dir.join(ROMS).is_dir() {
        return Some(dir);
    }
    eprintln!(
        "SKIPPED: no test resources with Open ROMs at {} (or C64_TEST_RESOURCES).",
        dir.display()
    );
    None
}

/// The KERNAL, BASIC and character ROM, in this order.
pub fn rom_paths(resources: &std::path::Path) -> [PathBuf; 3] {
    [
        "kernal_generic.rom",
        "basic_generic.rom",
        "chargen_openroms.rom",
    ]
    .map(|name| resources.join(ROMS).join(name))
}

/// PAL C64 with Open ROMs, at the prompt of BASIC.
pub fn boot(resources: &std::path::Path) -> C64 {
    let [kernal, basic, chargen] = rom_paths(resources)
        .map(|p| std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())));
    let mut roms = Roms::default();
    roms.set_kernal(kernal).unwrap();
    roms.set_basic(basic).unwrap();
    roms.set_chargen(chargen).unwrap();
    let mut c64 = C64::with_roms(roms);
    // The loop that waits for a key is not where `C64::at_basic_prompt` expects it: the
    // prompt is found on the screen, then given the time to reach that loop.
    while !screen_lines(&c64).iter().any(|l| l == "READY.") {
        c64.run_for(10_000);
        assert!(!c64.cpu.jammed, "CPU jammed at ${:04X}", c64.cpu.pc);
        assert!(
            c64.cpu.cycles < 10 * Timing::PAL.clock_hz as u64,
            "READY. never shown"
        );
    }
    c64.run_for(100_000);
    c64
}
