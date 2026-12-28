//! Cartridges: the KERNAL starts a cartridge with the "CBM80" signature, an
//! Ocean cartridge switches its banks, and a CRT named by `C64_TEST_CRT`
//! runs (screens written as PNG to look at). Skipped without ROMs.

use c64_core::{C64, Cartridge};
use c64_tests::{boot_c64, screen_lines};

const PAL_CLOCK_HZ: u32 = c64_core::Timing::PAL.clock_hz;

const SECONDS: u64 = PAL_CLOCK_HZ as u64;

/// A CRT file: (bank, load address, data) for each chip.
fn crt(kind: u16, exrom: u8, game: u8, chips: &[(u16, u16, Vec<u8>)]) -> Vec<u8> {
    let mut out = b"C64 CARTRIDGE   ".to_vec();
    out.extend_from_slice(&0x40u32.to_be_bytes());
    out.extend_from_slice(&[1, 0]);
    out.extend_from_slice(&kind.to_be_bytes());
    out.extend_from_slice(&[exrom, game, 0, 0, 0, 0, 0, 0]);
    out.resize(0x40, 0);
    for (bank, load, data) in chips {
        out.extend_from_slice(b"CHIP");
        out.extend_from_slice(&(data.len() as u32 + 16).to_be_bytes());
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(&bank.to_be_bytes());
        out.extend_from_slice(&load.to_be_bytes());
        out.extend_from_slice(&(data.len() as u16).to_be_bytes());
        out.extend_from_slice(data);
    }
    out
}

/// An 8K bank starting with the autostart header (cold and warm start at
/// $8009, "CBM80"), then `code`.
fn autostart_bank(code: &[u8]) -> Vec<u8> {
    let mut bank = vec![0x09, 0x80, 0x09, 0x80, 0xc3, 0xc2, 0xcd, 0x38, 0x30];
    bank.extend_from_slice(code);
    bank.resize(0x2000, 0xff);
    bank
}

fn plug(c64: &mut C64, bytes: &[u8]) {
    c64.set_cartridge(Some(Cartridge::from_crt(bytes).unwrap()));
}

/// The KERNAL jumps to the cartridge at reset: it writes "HI" on the screen.
#[test]
fn kernal_starts_an_8k_cartridge() {
    let Some(mut c64) = boot_c64() else { return };
    #[rustfmt::skip]
    let code = [
        0x78,                   // SEI
        0xa2, 0xff, 0x9a,       // LDX #$FF ; TXS
        0x20, 0x84, 0xff,       // JSR IOINIT
        0x20, 0x87, 0xff,       // JSR RAMTAS
        0x20, 0x8a, 0xff,       // JSR RESTOR
        0x20, 0x81, 0xff,       // JSR CINT
        0xa9, 0x08, 0x8d, 0x00, 0x04, // LDA #'H' ; STA $0400
        0xa9, 0x09, 0x8d, 0x01, 0x04, // LDA #'I' ; STA $0401
        0x4c, 0x23, 0x80,       // JMP * ($8023)
    ];
    plug(
        &mut c64,
        &crt(0, 0, 1, &[(0, 0x8000, autostart_bank(&code))]),
    );
    c64.run_for(2 * SECONDS);
    assert_eq!(c64.cpu.pc, 0x8023);
    assert_eq!(screen_lines(&c64)[0], "HI");
    // Taken out: BASIC starts again.
    c64.set_cartridge(None);
    assert!(c64.run_until_basic_ready(5 * SECONDS));
}

/// Bank 0 switches to bank 3 through $DE00: the CPU goes on in bank 3,
/// whose code marks the RAM.
#[test]
fn ocean_cartridge_switches_banks() {
    let Some(mut c64) = boot_c64() else { return };
    #[rustfmt::skip]
    let switch = [
        0x78,                   // SEI
        0xa9, 0x83, 0x8d, 0x00, 0xde, // LDA #$83 ; STA $DE00
        // The next instruction comes from bank 3.
    ];
    let mut chips = vec![(0, 0x8000, autostart_bank(&switch))];
    for b in 1..8u16 {
        let mut bank = vec![0xff; 0x2000];
        // After the STA $DE00 of bank 0: JMP $9000.
        bank[0x0f..0x12].copy_from_slice(&[0x4c, 0x00, 0x90]);
        // $9000: LDA #bank ; STA $C000 ; JMP *
        bank[0x1000..0x1008].copy_from_slice(&[0xa9, b as u8, 0x8d, 0x00, 0xc0, 0x4c, 0x05, 0x90]);
        chips.push((b, 0x8000, bank));
    }
    plug(&mut c64, &crt(5, 0, 0, &chips));
    c64.run_for(SECONDS / 10);
    assert_eq!(c64.cpu.pc, 0x9005);
    assert_eq!(c64.mem.ram[0xc000], 3);
}

/// Any CRT file, given by `C64_TEST_CRT`: runs it for `C64_TEST_CRT_SECONDS`
/// (20 by default) and writes a screen every 5 seconds next to the test
/// binaries, in `target/crt-screens/`.
#[test]
fn crt_from_environment() {
    let Some(path) = std::env::var_os("C64_TEST_CRT") else {
        return;
    };
    let Some(mut c64) = boot_c64() else { return };
    let bytes = std::fs::read(&path).unwrap();
    let cart = Cartridge::from_crt(&bytes).unwrap();
    eprintln!(
        "{:?}: {} ({} banks)",
        path,
        cart.kind().name(),
        cart.banks()
    );
    c64.set_cartridge(Some(cart));
    let seconds: u64 = std::env::var("C64_TEST_CRT_SECONDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(20);
    let dir = c64_tests::workspace_root().join("target/crt-screens");
    std::fs::create_dir_all(&dir).unwrap();
    for t in (5..=seconds).step_by(5) {
        // Fire on both joysticks for a moment, past the title screens.
        c64.mem.keyboard.set_joystick(1, 0x10);
        c64.mem.keyboard.set_joystick(2, 0x10);
        c64.run_for(SECONDS / 5);
        c64.mem.keyboard.set_joystick(1, 0);
        c64.mem.keyboard.set_joystick(2, 0);
        c64.run_for(5 * SECONDS - SECONDS / 5);
        assert!(!c64.cpu.jammed, "CPU jammed at {:04X}", c64.cpu.pc);
        let rgb: Vec<u8> = c64
            .mem
            .vic
            .frame()
            .iter()
            .flat_map(|&i| c64_debug::PALETTE[(i & 15) as usize])
            .collect();
        let file = std::fs::File::create(dir.join(format!("{t:03}s.png"))).unwrap();
        let mut enc = png::Encoder::new(
            file,
            c64_core::Timing::PAL.frame_width as u32,
            c64_core::Timing::PAL.frame_height as u32,
        );
        enc.set_color(png::ColorType::Rgb);
        enc.write_header().unwrap().write_image_data(&rgb).unwrap();
        eprintln!(
            "{t} s: PC ${:04X}, bank {}",
            c64.cpu.pc,
            c64.mem.cartridge().unwrap().state().bank
        );
    }
}

/// Plugs a CRT in and runs it until it writes its result to $D7FF, as
/// VICE's cartridge test programs do (0 = passed), for at most `seconds` of
/// emulated time. Returns the machine (last screen in
/// `target/crt-screens/<name>.png`).
fn run_cart_program(
    path: &std::path::Path,
    prg: Option<&std::path::Path>,
    seconds: u64,
) -> Option<C64> {
    let mut c64 = boot_c64()?;
    let cart = Cartridge::from_crt(&std::fs::read(path).unwrap()).unwrap();
    c64.set_cartridge(Some(cart));
    // A program run with the cartridge, once it has started (its own
    // screen may not be BASIC's).
    if let Some(prg) = prg {
        c64.run_for(3 * SECONDS);
        c64.load_and_launch(&std::fs::read(prg).unwrap()).unwrap();
    }
    c64.mem.debug_cart = None;
    let mut tenths = 0;
    while c64.mem.debug_cart.is_none() && tenths < seconds * 10 {
        c64.run_for(SECONDS / 10);
        tenths += 1;
    }
    // A few frames more, for a whole picture of the last screen.
    c64.run_for(SECONDS / 5);
    let dir = c64_tests::workspace_root().join("target/crt-screens");
    std::fs::create_dir_all(&dir).unwrap();
    let name = prg.unwrap_or(path).file_name().unwrap().to_string_lossy();
    c64_tests::write_png(&c64, &dir.join(format!("{name}.png")));
    eprintln!(
        "{name}: result {:?} after {:.1} s",
        c64.mem.debug_cart,
        tenths as f64 / 10.0
    );
    Some(c64)
}

/// VICE's cartridge test programs (`[tests] vice_carts`), which report on
/// $D7FF: a CRT alone, or a PRG run with a dummy cartridge (decision 0020).
#[test]
fn vice_cartridge_programs() {
    let Some(dir) = c64_tests::load_config().tests.vice_carts else {
        println!("SKIPPED: [tests] vice_carts is not set");
        return;
    };
    let ar = "aracidtest/ardummy.crt";
    let rr = "aracidtest/rrdummy.crt";
    let np = "aracidtest/npdummy.crt";
    let nr = "aracidtest/nrdummy.crt";
    let programs = [
        ("ef-test/ef_test.crt", None),
        ("nordicpower/artest.crt", None),
        ("nordicpower/arramwrite.crt", None),
        (ar, Some("aracidtest/test-ramdetect-ar.prg")),
        (ar, Some("aracidtest/test-ramsizedetect-ar.prg")),
        (ar, Some("aracidtest/test-ariotest1-ar.prg")),
        (ar, Some("aracidtest/test-ariotest2-ar.prg")),
        (ar, Some("aracidtest/test-arramtest2-ar.prg")),
        // Each program is for some boards only: these pass in VICE.
        (np, Some("aracidtest/test-ariotest1-ar.prg")),
        (np, Some("aracidtest/test-ariotest2-ar.prg")),
        (np, Some("aracidtest/test-arramtest2-ar.prg")),
        (np, Some("aracidtest/test-arramtest2-nr.prg")),
        (np, Some("aracidtest/test-ramdetect-ar.prg")),
        (np, Some("aracidtest/test-ramdetect.prg")),
        (np, Some("aracidtest/test-ramsizedetect-ar.prg")),
        (nr, Some("aracidtest/test-ariotest1-ar.prg")),
        (nr, Some("aracidtest/test-ariotest1.prg")),
        (nr, Some("aracidtest/test-ariotest2-ar.prg")),
        (nr, Some("aracidtest/test-ariotest2.prg")),
        (nr, Some("aracidtest/test-arramtest2-ar.prg")),
        (nr, Some("aracidtest/test-arramtest2-nr.prg")),
        (nr, Some("aracidtest/test-ramdetect-ar.prg")),
        (nr, Some("aracidtest/test-ramdetect.prg")),
        (nr, Some("aracidtest/test-ramsizedetect.prg")),
        (rr, Some("aracidtest/test-ariotest1-ar.prg")),
        (rr, Some("aracidtest/test-ariotest1.prg")),
        (rr, Some("aracidtest/test-ariotest2-ar.prg")),
        (rr, Some("aracidtest/test-ariotest2.prg")),
        (rr, Some("aracidtest/test-arramtest2.prg")),
        (rr, Some("aracidtest/test-ramdetect-ar.prg")),
        (rr, Some("aracidtest/test-ramdetect.prg")),
        (rr, Some("aracidtest/test-ramsizedetect.prg")),
    ];
    let mut failed = Vec::new();
    for (crt, prg) in programs {
        let prg = prg.map(|p| dir.join(p));
        let Some(c64) = run_cart_program(&dir.join(crt), prg.as_deref(), 10) else {
            return;
        };
        if c64.mem.debug_cart != Some(0) {
            failed.push(format!("{crt} {prg:?}: {:?}", c64.mem.debug_cart));
        }
    }
    assert!(failed.is_empty(), "failed: {failed:?}");
}

/// Runs the CRT in `C64_TEST_CRT_PROGRAM` (with the PRG in
/// `C64_TEST_CRT_PRG`, if set) until it reports on $D7FF;
/// `C64_TEST_CRT_REFERENCE` names a VICE screenshot to compare with.
#[test]
fn crt_program_from_environment() {
    let Some(path) = std::env::var_os("C64_TEST_CRT_PROGRAM") else {
        return;
    };
    let prg = std::env::var_os("C64_TEST_CRT_PRG").map(std::path::PathBuf::from);
    let Some(c64) = run_cart_program(std::path::Path::new(&path), prg.as_deref(), 30) else {
        return;
    };
    if let Some(reference) = std::env::var_os("C64_TEST_CRT_REFERENCE") {
        let (_, _, rgb) = c64_tests::read_png_rgb(std::path::Path::new(&reference));
        let diff = c64_tests::frame_differences(c64.mem.vic.frame(), &rgb);
        let count = diff.iter().filter(|&&d| d).count();
        eprintln!("{count} pixels differ from the reference");
        assert_eq!(count, 0);
    }
    assert_eq!(c64.mem.debug_cart, Some(0));
}
