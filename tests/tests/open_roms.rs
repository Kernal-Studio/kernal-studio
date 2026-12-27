//! The VIC-II and CIA programs, the snapshots and warp with Open ROMs, a free replacement of
//! the Commodore ROMs: these tests run for everybody, the CI included. They need the test
//! resources only (`../test-resources` or `C64_TEST_RESOURCES`): ROMs, assembled programs and
//! pictures taken by VICE with the same ROMs
//! (`cargo run -p c64-tests --bin vice_captures -- --open-roms`).

use std::path::Path;

use c64_tests::open_roms::{
    CAPTURES, LEFT_OUT, PROGRAMS, assembled_programs, boot, resources, rom_paths,
};
use c64_tests::programs::{
    restored_snapshot_carries_on, same_picture_as_vice, same_text_as_vice, warp_runs_the_same,
};
use c64_tests::{CIA_PROGRAMS, VIC_PROGRAMS, kickass, vic_program};

fn program(resources: &Path, name: &str) -> Vec<u8> {
    let path = resources.join(PROGRAMS).join(format!("{name}.prg"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn picture(name: &str) {
    let Some(dir) = resources() else { return };
    let reference = dir.join(CAPTURES).join(format!("{name}.png"));
    let label = format!("open-roms-{name}");
    same_picture_as_vice(&mut boot(&dir), &label, &program(&dir, name), &reference);
}

fn text(name: &str) {
    let Some(dir) = resources() else { return };
    let reference = dir.join(CAPTURES).join(format!("{name}.png"));
    let [_, _, chargen] = rom_paths(&dir);
    let chargen = std::fs::read(chargen).unwrap();
    let prg = program(&dir, name);
    same_text_as_vice(&mut boot(&dir), name, &prg, &reference, &chargen);
}

fn snapshot(name: &str) {
    let Some(dir) = resources() else { return };
    let prg = program(&dir, name);
    restored_snapshot_carries_on(&mut boot(&dir), &mut boot(&dir), name, &prg);
}

fn warp(name: &str) {
    let Some(dir) = resources() else { return };
    let prg = program(&dir, name);
    warp_runs_the_same(&mut boot(&dir), &mut boot(&dir), name, &prg);
}

macro_rules! open_roms_tests {
    ($($check:ident: $($name:ident),*;)*) => {
        $(mod $check {
            $(#[test]
            fn $name() {
                super::$check(stringify!($name));
            })*

            pub const TESTED: &[&str] = &[$(stringify!($name)),*];
        })*
    };
}

open_roms_tests!(
    picture: mc_text, ecm, bitmap, mc_bitmap, scroll, sprites, raster, raster_display, fld, fli,
        vsp_early, vsp_middle, vsp_late, linecrunch, badline_fuzz, open_borders, sprite_crunch,
        sprite_fuzz, mode_switch, xscroll_switch, reg_switch;
    text: cia_timers, cia_irq, cia_tod, cia_sdr;
    snapshot: raster_display, sprites, cia_irq, sid_osc, badline_fuzz;
    warp: sprites, badline_fuzz, raster_display;
);

#[test]
fn every_program_is_tested() {
    let expected: Vec<&str> = VIC_PROGRAMS
        .iter()
        .copied()
        .filter(|name| !LEFT_OUT.contains(name))
        .collect();
    assert_eq!(picture::TESTED, expected);
    assert_eq!(text::TESTED, CIA_PROGRAMS);
    let assembled: Vec<&str> = assembled_programs().collect();
    for name in snapshot::TESTED.iter().chain(warp::TESTED) {
        assert!(assembled.contains(name), "{name} is not in the resources");
    }
}

/// The programs of the test resources are the present sources of `tests/fixtures/asm`.
#[test]
fn assembled_programs_are_up_to_date() {
    let Some(dir) = resources() else { return };
    let Some(ka) = kickass() else { return };
    for name in assembled_programs() {
        assert!(
            program(&dir, name) == vic_program(&ka, name),
            "{name}: the test resources are out of date (vice_captures --open-roms)"
        );
    }
}
