//! Each VIC-II test program must produce, pixel for pixel, the
//! same frame as the VICE capture (`[tests] vice_references` in c64.toml;
//! captures taken with `cargo run -p c64-tests --bin vice_captures`).
//! Skipped without KickAss, ROMs or captures.
//!
//! On a mismatch, our frame and a map of the differences are written to
//! `target/vic-tests/`.

use c64_tests::programs::same_picture_as_vice;
use c64_tests::{boot_c64, kickass, load_config, vic_program};

const PAL_CLOCK_HZ: u32 = c64_core::Timing::PAL.clock_hz;

fn check(name: &str) {
    let Some(dir) = load_config().tests.vice_references else {
        eprintln!("SKIPPED: no VICE captures ([tests] vice_references in c64.toml).");
        return;
    };
    let reference = dir.join(format!("{name}.png"));
    if !reference.exists() {
        eprintln!(
            "SKIPPED: {} missing (bin vice_captures).",
            reference.display()
        );
        return;
    }
    let Some(ka) = kickass() else { return };
    let Some(mut c64) = boot_c64() else { return };
    let prg = vic_program(&ka, name);
    assert!(c64.run_until_basic_ready(5 * PAL_CLOCK_HZ as u64));
    same_picture_as_vice(&mut c64, name, &prg, &reference);
}

macro_rules! vic_tests {
    ($($name:ident),*) => {
        $(#[test]
        fn $name() {
            check(stringify!($name));
        })*

        #[test]
        fn every_program_is_tested() {
            let tested = [$(stringify!($name)),*];
            assert_eq!(&tested[..], c64_tests::VIC_PROGRAMS);
        }
    };
}

vic_tests!(
    mc_text,
    ecm,
    bitmap,
    mc_bitmap,
    scroll,
    sprites,
    splits,
    raster,
    raster_display,
    fld,
    fli,
    vsp_early,
    vsp_middle,
    vsp_late,
    linecrunch,
    badline_fuzz,
    open_borders,
    sprite_crunch,
    sprite_fuzz,
    mode_switch,
    xscroll_switch,
    reg_switch
);
