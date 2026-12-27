//! Checks of the test programs, whatever the ROMs of the machine: the Commodore ones of
//! `c64.toml` (`vic_modes`, `cia_programs`, `snapshots`) or Open ROMs (`open_roms`).
//!
//! The machines given are at the `READY.` prompt.

use std::path::Path;

use c64_core::{C64, Timing};

use crate::{
    frame_differences, read_png_rgb, screen_codes_from_capture, screen_text, workspace_root,
};

const PAL_CLOCK_HZ: u64 = Timing::PAL.clock_hz as u64;
const FRAME_WIDTH: usize = Timing::PAL.frame_width;
const FRAME_HEIGHT: usize = Timing::PAL.frame_height;

/// The program must show, pixel for pixel, the picture of VICE. On a mismatch, our frame
/// and a map of the differences are written to `target/vic-tests/`, as `<label>-ours.png`
/// and `<label>-diff.png`.
pub fn same_picture_as_vice(c64: &mut C64, label: &str, prg: &[u8], reference: &Path) {
    c64.load_and_launch(prg).unwrap();
    c64.run_for(2 * PAL_CLOCK_HZ);

    let (w, h, rgb) = read_png_rgb(reference);
    assert_eq!(
        (w, h),
        (FRAME_WIDTH, FRAME_HEIGHT),
        "capture with normal borders"
    );
    let frame = c64.mem.vic.frame();
    let diff = frame_differences(frame, &rgb);
    let count = diff.iter().filter(|&&d| d).count();
    if count > 0 {
        save_debug_images(label, frame, &rgb, &diff);
        let first = diff.iter().position(|&d| d).unwrap();
        panic!(
            "{label}: {count} pixels differ from VICE (first at x={}, y={}); see target/vic-tests/",
            first % FRAME_WIDTH,
            first / FRAME_WIDTH
        );
    }
}

/// Our frame (in the capture's palette when possible) and the map of the
/// differences (red) over the darkened capture.
fn save_debug_images(label: &str, frame: &[u8], rgb: &[u8], diff: &[bool]) {
    let dir = workspace_root().join("target/vic-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let mut colors = [[0u8; 3]; 16];
    for (i, &index) in frame.iter().enumerate() {
        if !diff[i] {
            colors[index as usize & 15] = [rgb[3 * i], rgb[3 * i + 1], rgb[3 * i + 2]];
        }
    }
    let ours: Vec<u8> = frame
        .iter()
        .flat_map(|&i| colors[i as usize & 15])
        .collect();
    let map: Vec<u8> = (0..frame.len())
        .flat_map(|i| {
            if diff[i] {
                [255, 0, 0]
            } else {
                [rgb[3 * i] / 3, rgb[3 * i + 1] / 3, rgb[3 * i + 2] / 3]
            }
        })
        .collect();
    for (suffix, data) in [("ours", ours), ("diff", map)] {
        let path = dir.join(format!("{label}-{suffix}.png"));
        let file = std::fs::File::create(&path).unwrap();
        let mut enc = png::Encoder::new(file, FRAME_WIDTH as u32, FRAME_HEIGHT as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.write_header().unwrap().write_image_data(&data).unwrap();
    }
}

/// The program prints its measurements: the text of our screen must be the one read back
/// from the picture of VICE, with the characters of `chargen`.
pub fn same_text_as_vice(c64: &mut C64, name: &str, prg: &[u8], reference: &Path, chargen: &[u8]) {
    c64.load_and_launch(prg).unwrap();
    c64.run_for(5 * PAL_CLOCK_HZ);

    let (_, _, rgb) = read_png_rgb(reference);
    let theirs = screen_text(&screen_codes_from_capture(&rgb, chargen));
    let ours = screen_text(
        &c64.mem.ram[0x0400..0x07e8]
            .iter()
            .map(|&c| Some(c))
            .collect::<Vec<_>>(),
    );
    if ours != theirs {
        let mut report = String::new();
        for (i, (a, b)) in ours.lines().zip(theirs.lines()).enumerate() {
            let mark = if a == b { "  " } else { "≠ " };
            report.push_str(&format!("{mark}{i:2} ours: {a}\n   {i:2} VICE: {b}\n"));
        }
        panic!("{name}: the screen differs from VICE\n{report}");
    }
}

/// A machine restored from a snapshot of `a` carries on exactly like it. `b` is any
/// machine with the same ROMs.
pub fn restored_snapshot_carries_on(a: &mut C64, b: &mut C64, name: &str, prg: &[u8]) {
    a.load_and_launch(prg).unwrap();
    // Stop in the middle of a frame, away from any particular instruction
    // boundary.
    a.run_for(PAL_CLOCK_HZ / 3 + 12_345);
    let snap = a.save_state();
    a.run_for(PAL_CLOCK_HZ);

    assert!(b.load_state(&snap).unwrap().is_empty(), "{name}: same ROMs");
    b.run_for(PAL_CLOCK_HZ);
    assert!(
        a.save_state() == b.save_state(),
        "{name}: state diverges after restore"
    );
    assert!(
        a.mem.vic.frame() == b.mem.vic.frame(),
        "{name}: different frame"
    );
}

/// Warp draws one frame in 10 (and computes no sound): the machine must run
/// exactly the same, sprite collisions included.
pub fn warp_runs_the_same(a: &mut C64, b: &mut C64, name: &str, prg: &[u8]) {
    a.load_and_launch(prg).unwrap();
    assert!(b.load_state(&a.save_state()).unwrap().is_empty());
    a.mem.sid.set_sample_rate(48_000);
    b.mem.sid.set_sample_rate(48_000);
    b.mem.vic.draw_one_in = 10;
    b.mem.sid.analog_paused = true;
    for _ in 0..5 {
        a.run_for(PAL_CLOCK_HZ / 3 + 777);
        b.run_for(PAL_CLOCK_HZ / 3 + 777);
        assert_eq!(a.cpu.cycles, b.cpu.cycles, "{name}");
        assert!(a.mem.ram == b.mem.ram, "{name}: RAM differs");
        let regs = |c: &C64| (0..0x40).map(|r| c.mem.vic.peek(r)).collect::<Vec<_>>();
        assert_eq!(regs(a), regs(b), "{name}: VIC-II registers differ");
        assert_eq!(a.cpu_state().pc, b.cpu_state().pc, "{name}");
    }
}
