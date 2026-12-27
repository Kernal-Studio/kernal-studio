//! CIA level 2: each CIA test program prints its measurements (timer, ICR,
//! TOD values…); the text on our screen must match the one read back from
//! the VICE capture (`[tests] vice_references`, captures taken with
//! `cargo run -p c64-tests --bin vice_captures`). Skipped without KickAss,
//! ROMs or captures.

use c64_tests::programs::same_text_as_vice;
use c64_tests::{boot_c64, kickass, load_config, vic_program};

const PAL_CLOCK_HZ: u32 = c64_core::Timing::PAL.clock_hz;

fn check(name: &str) {
    let cfg = load_config();
    let Some(dir) = cfg.tests.vice_references else {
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
    let chargen = std::fs::read(cfg.roms.chargen.unwrap()).unwrap();
    let prg = vic_program(&ka, name);
    assert!(c64.run_until_basic_ready(5 * PAL_CLOCK_HZ as u64));
    same_text_as_vice(&mut c64, name, &prg, &reference, &chargen);
}

macro_rules! cia_tests {
    ($($name:ident),*) => {
        $(#[test]
        fn $name() {
            check(stringify!($name));
        })*

        #[test]
        fn every_program_is_tested() {
            let tested = [$(stringify!($name)),*];
            assert_eq!(&tested[..], c64_tests::CIA_PROGRAMS);
        }
    };
}

cia_tests!(cia_timers, cia_irq, cia_tod, cia_sdr);
