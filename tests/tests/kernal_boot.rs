//! KERNAL boot up to the `READY.` prompt.
//!
//! The banner and `READY.` must be written to screen memory ($0400),
//! and the full boot take less than one second of computing time.
//! Skipped if the ROMs are not configured in `c64.toml`.

use std::time::{Duration, Instant};

use c64_core::C64;
use c64_tests::{boot_c64, run_until_ready, screen_codes};

const PAL_CLOCK_HZ: u32 = c64_core::Timing::PAL.clock_hz;

fn screen_line(c64: &C64, row: usize) -> &[u8] {
    let start = 0x0400 + row * 40;
    &c64.mem.ram[start..start + 40]
}

#[test]
fn kernal_boot_reaches_ready() {
    let Some(mut c64) = boot_c64() else { return };
    assert_eq!(c64.cpu.pc, 0xfce2, "KERNAL reset vector");

    let started = Instant::now();
    run_until_ready(&mut c64);
    let elapsed = started.elapsed();
    eprintln!(
        "READY. after {} cycles ({:.2} s of C64 time) in {:?} of computing.",
        c64.cpu.cycles,
        c64.cpu.cycles as f64 / PAL_CLOCK_HZ as f64,
        elapsed
    );
    assert!(
        elapsed < Duration::from_secs(1),
        "boot too slow: {elapsed:?}"
    );

    assert_eq!(
        screen_line(&c64, 1),
        &screen_codes("    **** COMMODORE 64 BASIC V2 ****     ")[..]
    );
    assert_eq!(
        screen_line(&c64, 3),
        &screen_codes(" 64K RAM SYSTEM  38911 BASIC BYTES FREE  ")[..40]
    );

    let ram = &c64.mem.ram;
    // PAL machine detected by the KERNAL (flag at $02A6).
    assert_eq!(ram[0x02a6], 1, "the KERNAL must detect a PAL machine");
    // Processor port: DDR=$2F, data=$37 (BASIC + I/O + KERNAL).
    assert_eq!((c64.peek(0x0000), c64.peek(0x0001)), (0x2f, 0x37));
    // RAM test: BASIC memory from $0800 to $A000, screen at $0400.
    assert_eq!(u16::from_le_bytes([ram[0x0281], ram[0x0282]]), 0x0800);
    assert_eq!(u16::from_le_bytes([ram[0x0283], ram[0x0284]]), 0xa000);
    assert_eq!(ram[0x0288], 0x04);
    // RAM IRQ vector ($0314) pointing to $EA31.
    assert_eq!(u16::from_le_bytes([ram[0x0314], ram[0x0315]]), 0xea31);
}

/// Jiffy clock of the KERNAL ($A0-$A2), incremented 60 times a second by
/// its interrupt on both standards.
fn jiffies(c64: &C64) -> u32 {
    u32::from_be_bytes([0, c64.mem.ram[0xa0], c64.mem.ram[0xa1], c64.mem.ram[0xa2]])
}

#[test]
fn kernal_boot_on_ntsc() {
    let Some(mut c64) = boot_c64() else { return };
    c64.set_video_standard(c64_core::VideoStandard::Ntsc);
    assert_eq!(c64.cpu.pc, 0xfce2, "KERNAL reset vector");
    run_until_ready(&mut c64);
    assert_eq!(
        screen_line(&c64, 1),
        &screen_codes("    **** COMMODORE 64 BASIC V2 ****     ")[..]
    );
    // NTSC machine detected by the KERNAL: no raster line $137.
    assert_eq!(
        c64.mem.ram[0x02a6], 0,
        "the KERNAL must detect an NTSC machine"
    );
    assert_60_jiffies_a_second(&mut c64);
}

#[test]
fn kernal_interrupt_is_60_hz_on_pal() {
    let Some(mut c64) = boot_c64() else { return };
    run_until_ready(&mut c64);
    assert_60_jiffies_a_second(&mut c64);
}

/// The KERNAL sets its interrupt timer for 60 Hz on either clock.
fn assert_60_jiffies_a_second(c64: &mut C64) {
    let start = jiffies(c64);
    c64.run_for(c64.timing().seconds(2));
    let ticks = jiffies(c64) - start;
    assert!((119..=121).contains(&ticks), "{ticks} jiffies in 2 s");
}
