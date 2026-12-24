//! Snapshots: a machine restored from a snapshot carries on exactly like the
//! original (same state byte for byte, same frame), on real programs with
//! interrupts, sprites, timers and SID.
//! Skipped without KickAss or ROMs.

use c64_tests::{boot_c64, kickass, vic_program};

const PAL_CLOCK_HZ: u32 = c64_core::Timing::PAL.clock_hz;

fn check(name: &str) {
    let Some(ka) = kickass() else { return };
    let Some(mut a) = boot_c64() else { return };
    let Some(mut b) = boot_c64() else { return };
    let prg = vic_program(&ka, name);
    assert!(a.run_until_basic_ready(5 * PAL_CLOCK_HZ as u64));
    a.load_and_launch(&prg).unwrap();
    // Stop in the middle of a frame, away from any particular instruction
    // boundary.
    a.run_for(PAL_CLOCK_HZ as u64 / 3 + 12_345);
    let snap = a.save_state();
    a.run_for(PAL_CLOCK_HZ as u64);

    assert!(b.load_state(&snap).unwrap().is_empty(), "{name}: same ROMs");
    b.run_for(PAL_CLOCK_HZ as u64);
    assert!(
        a.save_state() == b.save_state(),
        "{name}: state diverges after restore"
    );
    assert!(
        a.mem.vic.frame() == b.mem.vic.frame(),
        "{name}: different frame"
    );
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

/// Warp draws one frame in 10 (and computes no sound): the machine must run
/// exactly the same, sprite collisions included.
fn warp_runs_the_same(name: &str) {
    let Some(ka) = kickass() else { return };
    let Some(mut a) = boot_c64() else { return };
    let prg = vic_program(&ka, name);
    assert!(a.run_until_basic_ready(5 * PAL_CLOCK_HZ as u64));
    a.load_and_launch(&prg).unwrap();
    let mut b = boot_c64().unwrap();
    assert!(b.load_state(&a.save_state()).unwrap().is_empty());
    a.mem.sid.set_sample_rate(48_000);
    b.mem.sid.set_sample_rate(48_000);
    b.mem.vic.draw_one_in = 10;
    b.mem.sid.analog_paused = true;
    for _ in 0..5 {
        a.run_for(PAL_CLOCK_HZ as u64 / 3 + 777);
        b.run_for(PAL_CLOCK_HZ as u64 / 3 + 777);
        assert_eq!(a.cpu.cycles, b.cpu.cycles, "{name}");
        assert!(a.mem.ram == b.mem.ram, "{name}: RAM differs");
        let regs = |c: &c64_core::C64| (0..0x40).map(|r| c.mem.vic.peek(r)).collect::<Vec<_>>();
        assert_eq!(regs(&a), regs(&b), "{name}: VIC-II registers differ");
        assert_eq!(a.cpu_state().pc, b.cpu_state().pc, "{name}");
    }
}

#[test]
fn warp_sprites() {
    warp_runs_the_same("sprites");
}

#[test]
fn warp_badline_fuzz() {
    warp_runs_the_same("badline_fuzz");
}

#[test]
fn warp_raster_display() {
    warp_runs_the_same("raster_display");
}
