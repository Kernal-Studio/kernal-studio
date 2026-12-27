//! Snapshots: a machine restored from a snapshot carries on exactly like the
//! original (same state byte for byte, same frame), on real programs with
//! interrupts, sprites, timers and SID.
//! Skipped without KickAss or ROMs.

use c64_tests::programs::{restored_snapshot_carries_on, warp_runs_the_same};
use c64_tests::{boot_c64, kickass, vic_program};

const PAL_CLOCK_HZ: u32 = c64_core::Timing::PAL.clock_hz;

fn check(name: &str) {
    let Some(ka) = kickass() else { return };
    let Some(mut a) = boot_c64() else { return };
    let Some(mut b) = boot_c64() else { return };
    let prg = vic_program(&ka, name);
    assert!(a.run_until_basic_ready(5 * PAL_CLOCK_HZ as u64));
    restored_snapshot_carries_on(&mut a, &mut b, name, &prg);
}

#[test]
fn raster_display() {
    check("raster_display");
}

#[test]
fn sprites() {
    check("sprites");
}

#[test]
fn cia_irq() {
    check("cia_irq");
}

#[test]
fn sid_osc() {
    check("sid_osc");
}

#[test]
fn badline_fuzz() {
    check("badline_fuzz");
}

fn check_warp(name: &str) {
    let Some(ka) = kickass() else { return };
    let Some(mut a) = boot_c64() else { return };
    let Some(mut b) = boot_c64() else { return };
    let prg = vic_program(&ka, name);
    assert!(a.run_until_basic_ready(5 * PAL_CLOCK_HZ as u64));
    warp_runs_the_same(&mut a, &mut b, name, &prg);
}

#[test]
fn warp_sprites() {
    check_warp("sprites");
}

#[test]
fn warp_badline_fuzz() {
    check_warp("badline_fuzz");
}

#[test]
fn warp_raster_display() {
    check_warp("raster_display");
}
