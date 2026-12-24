//! Boot screen rendered by the VIC-II.

use c64_core::C64;
use c64_tests::{boot_c64, run_until_ready};

const PAL_CLOCK_HZ: u32 = c64_core::Timing::PAL.clock_hz;
const FRAME_WIDTH: usize = c64_core::Timing::PAL.frame_width;
const FRAME_HEIGHT: usize = c64_core::Timing::PAL.frame_height;

const BORDER: u8 = 14; // light blue
const BACKGROUND: u8 = 6; // blue
/// Display area in the frame: 32 border pixels on the left, 35 lines at the top.
const DISPLAY_X: usize = 32;
const DISPLAY_Y: usize = 35;

fn pixel(c64: &C64, x: usize, y: usize) -> u8 {
    c64.mem.vic.frame()[y * FRAME_WIDTH + x]
}

/// Waits until the displayed frame is fully drawn after the current state.
fn next_frames(c64: &mut C64, n: u64) {
    let target = c64.mem.vic.frame_count() + n;
    while c64.mem.vic.frame_count() < target {
        c64.step();
    }
}

/// Checks that a character cell of the frame reproduces the CHARGEN glyph.
fn assert_glyph(c64: &C64, chargen: &[u8], col: usize, row: usize, code: u8, fg: u8) {
    for py in 0..8 {
        let bits = chargen[code as usize * 8 + py];
        for px in 0..8 {
            let expected = if bits & (0x80 >> px) != 0 {
                fg
            } else {
                BACKGROUND
            };
            let (x, y) = (DISPLAY_X + col * 8 + px, DISPLAY_Y + row * 8 + py);
            assert_eq!(
                pixel(c64, x, y),
                expected,
                "character ${code:02X} at ({col},{row}), pixel ({px},{py})"
            );
        }
    }
}

fn chargen() -> Vec<u8> {
    std::fs::read(c64_tests::load_config().roms.chargen.unwrap()).unwrap()
}

#[test]
fn boot_screen_pixels() {
    let Some(mut c64) = boot_c64() else { return };
    run_until_ready(&mut c64);
    next_frames(&mut c64, 2);

    assert_eq!(c64.mem.vic.frame().len(), FRAME_WIDTH * FRAME_HEIGHT);
    // Border all around, background in the display area.
    assert_eq!(pixel(&c64, 0, 0), BORDER);
    assert_eq!(pixel(&c64, FRAME_WIDTH - 1, FRAME_HEIGHT - 1), BORDER);
    assert_eq!(pixel(&c64, DISPLAY_X - 1, 150), BORDER);
    assert_eq!(pixel(&c64, DISPLAY_X + 320, 150), BORDER);
    assert_eq!(pixel(&c64, DISPLAY_X, DISPLAY_Y - 1), BORDER);
    assert_eq!(pixel(&c64, DISPLAY_X + 319, DISPLAY_Y + 199), BACKGROUND);
    assert_eq!(pixel(&c64, DISPLAY_X, DISPLAY_Y + 200), BORDER);

    // Light blue text, drawn with the CHARGEN glyphs.
    let rom = chargen();
    let screen = &c64.mem.ram[0x0400..0x0400 + 1000];
    for (row, col) in [(1, 4), (1, 9), (1, 31), (3, 1), (5, 0), (5, 5)] {
        let code = screen[row * 40 + col];
        assert_glyph(&c64, &rom, col, row, code, BORDER);
    }
}

#[test]
fn cursor_blinks() {
    let Some(mut c64) = boot_c64() else { return };
    run_until_ready(&mut c64);
    // The cursor is on line 7, column 1: it alternates between space and
    // reversed space (bit 7), about every 20 CIA 1 IRQs (1/3 s).
    let cursor = 0x0400 + 6 * 40;
    let mut states = Vec::new();
    let end = c64.cpu.cycles + 2 * PAL_CLOCK_HZ as u64;
    while c64.cpu.cycles < end {
        c64.run_for(PAL_CLOCK_HZ as u64 / 50);
        let v = c64.mem.ram[cursor];
        if states.last() != Some(&v) {
            states.push(v);
        }
    }
    assert!(
        states.len() >= 4,
        "the cursor must blink several times in 2 s: {states:02X?}"
    );
    assert!(
        states.iter().all(|&v| v == 0x20 || v == 0xa0),
        "{states:02X?}"
    );

    // And the frame shows it: the cell switches between background and text.
    let mut seen = std::collections::HashSet::new();
    for _ in 0..30 {
        next_frames(&mut c64, 1);
        seen.insert(pixel(&c64, DISPLAY_X + 3, DISPLAY_Y + 6 * 8 + 3));
    }
    assert_eq!(seen, [BORDER, BACKGROUND].into());
}

#[test]
fn badlines_steal_cpu_cycles() {
    let Some(mut c64) = boot_c64() else { return };
    run_until_ready(&mut c64);
    // `JMP *` loop at $C000, interrupts masked: the CPU only reads.
    c64.mem.ram[0xc000..0xc004].copy_from_slice(&[0x78, 0x4c, 0x01, 0xc0]);
    c64.cpu.pc = 0xc000;
    c64.step();
    // Measure over whole frames: start right after the end of a frame.
    next_frames(&mut c64, 1);
    let frames = 10;
    let mut stolen = 0u64;
    let start = c64.mem.vic.frame_count();
    while c64.mem.vic.frame_count() < start + frames {
        stolen += (c64.step() - 3) as u64;
    }
    let per_frame = stolen as f64 / frames as f64;
    // 25 badlines × 43 cycles (BA low from cycle 12 to 54) = 1075.
    assert_eq!(per_frame, 1075.0, "cycles stolen per frame");
}

/// Pixel-by-pixel comparison with a VICE capture, if one is configured
/// (`[tests] vice_boot_screen` in c64.toml). Since the VICE palette is not
/// ours, we check that each color of the capture always maps to the same
/// color index, and the other way round.
#[test]
fn boot_screen_matches_vice() {
    let Some(path) = c64_tests::load_config().tests.vice_boot_screen else {
        eprintln!("SKIPPED: no VICE capture ([tests] vice_boot_screen in c64.toml).");
        return;
    };
    let Some(mut c64) = boot_c64() else { return };
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap()));
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!(
        (info.width as usize, info.height as usize),
        (FRAME_WIDTH, FRAME_HEIGHT),
        "the VICE capture must be 384 × 272 (normal borders)"
    );
    let channels = info.color_type.samples();
    assert!(channels >= 3, "expected an RGB color capture");

    run_until_ready(&mut c64);
    // Cursor shown as in the capture (look for the matching state).
    let mut best = usize::MAX;
    for _ in 0..40 {
        next_frames(&mut c64, 1);
        let frame = c64.mem.vic.frame();
        let mut map = std::collections::HashMap::new();
        let mut reverse = std::collections::HashMap::new();
        let mut mismatches = 0;
        for (i, &index) in frame.iter().enumerate() {
            let p = &buf[i * channels..i * channels + 3];
            let rgb = (p[0], p[1], p[2]);
            let a = *map.entry(rgb).or_insert(index);
            let b = *reverse.entry(index).or_insert(rgb);
            if a != index || b != rgb {
                mismatches += 1;
            }
        }
        best = best.min(mismatches);
        if best == 0 {
            break;
        }
    }
    assert_eq!(best, 0, "{best} pixels differ from the VICE capture");
}
