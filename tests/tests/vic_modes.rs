//! Each VIC-II test program must produce, pixel for pixel, the
//! same frame as the VICE capture (`[tests] vice_references` in c64.toml;
//! captures taken with `cargo run -p c64-tests --bin vice_captures`).
//! Skipped without KickAss, ROMs or captures.
//!
//! On a mismatch, our frame and a map of the differences are written to
//! `target/vic-tests/`.

use c64_tests::{
    boot_c64, frame_differences, kickass, load_config, read_png_rgb, vic_program, workspace_root,
};

const PAL_CLOCK_HZ: u32 = c64_core::Timing::PAL.clock_hz;
const FRAME_WIDTH: usize = c64_core::Timing::PAL.frame_width;
const FRAME_HEIGHT: usize = c64_core::Timing::PAL.frame_height;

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
    c64.load_and_launch(&prg).unwrap();
    c64.run_for(2 * PAL_CLOCK_HZ as u64);

    let (w, h, rgb) = read_png_rgb(&reference);
    assert_eq!(
        (w, h),
        (FRAME_WIDTH, FRAME_HEIGHT),
        "capture with normal borders"
    );
    let frame = c64.mem.vic.frame();
    let diff = frame_differences(frame, &rgb);
    let count = diff.iter().filter(|&&d| d).count();
    if count > 0 {
        save_debug_images(name, frame, &rgb, &diff);
        let first = diff.iter().position(|&d| d).unwrap();
        panic!(
            "{name}: {count} pixels differ from VICE (first at x={}, y={}); see target/vic-tests/",
            first % FRAME_WIDTH,
            first / FRAME_WIDTH
        );
    }
}

/// Our frame (in the capture's palette when possible) and the map of the
/// differences (red) over the darkened capture.
fn save_debug_images(name: &str, frame: &[u8], rgb: &[u8], diff: &[bool]) {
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
        let path = dir.join(format!("{name}-{suffix}.png"));
        let file = std::fs::File::create(&path).unwrap();
        let mut enc = png::Encoder::new(file, FRAME_WIDTH as u32, FRAME_HEIGHT as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.write_header().unwrap().write_image_data(&data).unwrap();
    }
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
