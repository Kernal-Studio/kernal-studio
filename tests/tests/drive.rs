//! 1541 drive: the real DOS ROM on the emulated serial bus, with a D64 built
//! here. The C64 loads a file through the KERNAL, saves another one, and the
//! saved disk lists it with the right content; a snapshot taken during a load
//! goes on exactly; a G64 whose tracks are not byte-aligned loads and saves
//! like a D64. Skipped without the C64 or 1541 ROMs.

use c64_core::C64;
use c64_core::drive::Disk;
use c64_core::drive::disk::Track;
use c64_tests::{boot_c64_with_drive, screen_lines};

const PAL_CLOCK_HZ: u32 = c64_core::Timing::PAL.clock_hz;

const SECONDS: u64 = PAL_CLOCK_HZ as u64;

/// A formatted 35-track disk holding one PRG file (see
/// `c64_tests::d64_with_file`).
fn d64_with(name: &[u8], addr: u16, data: &[u8]) -> Vec<u8> {
    c64_tests::d64_with_file(name, addr, data)
}

/// Types a BASIC command and runs until BASIC is back at its prompt.
fn command(c64: &mut C64, text: &[u8], max_seconds: u64) {
    let mut line = text.to_vec();
    line.push(b'\r');
    assert!(c64.type_long_text(&line, 5 * SECONDS));
    assert!(c64.run_until(5 * SECONDS, false, |c| !c.at_basic_prompt()));
    assert!(
        c64.run_until_basic_ready(max_seconds * SECONDS),
        "{}: no READY within {max_seconds} s\n{}",
        String::from_utf8_lossy(text),
        screen_lines(c64).join("\n")
    );
}

fn machine_with(d64: &[u8]) -> Option<C64> {
    machine_with_disk(Disk::from_d64(d64).unwrap())
}

fn machine_with_disk(disk: Disk) -> Option<C64> {
    let mut c64 = boot_c64_with_drive()?;
    let drive = c64.mem.drive.as_mut().expect("drive");
    assert!(drive.insert(Some(disk)).is_none());
    assert!(c64.run_until_basic_ready(5 * SECONDS));
    Some(c64)
}

fn data() -> Vec<u8> {
    (0..600u32).map(|i| (i * 7 + i / 256) as u8).collect()
}

#[test]
fn load_a_file_through_the_kernal() {
    let data = data();
    let Some(mut c64) = machine_with(&d64_with(b"HELLO", 0x3000, &data)) else {
        return;
    };
    command(&mut c64, b"LOAD\"HELLO\",8,1", 30);
    assert_eq!(&c64.mem.ram[0x3000..0x3000 + data.len()], &data[..]);
    // End address set by LOAD, and no error status.
    let end = 0x3000 + data.len() as u16;
    assert_eq!(
        u16::from_le_bytes([c64.mem.ram[0xae], c64.mem.ram[0xaf]]),
        end
    );
    assert_eq!(c64.mem.ram[0x90] & 0xbf, 0, "ST");
}

#[test]
fn missing_file_reports_file_not_found() {
    let Some(mut c64) = machine_with(&d64_with(b"HELLO", 0x3000, &data())) else {
        return;
    };
    command(&mut c64, b"LOAD\"NOPE\",8", 30);
    assert!(
        screen_lines(&c64)
            .iter()
            .any(|l| l.contains("FILE NOT FOUND")),
        "{}",
        screen_lines(&c64).join("\n")
    );
}

#[test]
fn saved_file_is_on_the_disk_image() {
    let Some(mut c64) = machine_with(&d64_with(b"HELLO", 0x3000, &data())) else {
        return;
    };
    command(&mut c64, b"10 PRINT \"SAVED\"", 5);
    command(&mut c64, b"SAVE\"PROG\",8", 60);
    let disk = c64.mem.drive.as_ref().unwrap().disk().unwrap();
    assert!(disk.modified);
    let image = c64_core::image::parse_d64(&disk.to_d64()).unwrap();
    let names: Vec<&str> = image.programs.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["HELLO", "PROG"]);
    let prg = image.programs[1].prg.as_ref().unwrap();
    let basic_end = u16::from_le_bytes([c64.mem.ram[0x2d], c64.mem.ram[0x2e]]) as usize;
    assert_eq!(prg[..2], [0x01, 0x08]);
    assert_eq!(prg[2..], c64.mem.ram[0x0801..basic_end]);
}

#[test]
fn snapshot_during_a_load_goes_on_exactly() {
    let data = data();
    let Some(mut a) = machine_with(&d64_with(b"HELLO", 0x3000, &data)) else {
        return;
    };
    assert!(a.type_long_text(b"LOAD\"HELLO\",8,1\r", 5 * SECONDS));
    // In the middle of the transfer: the drive motor turns.
    a.run_for(2 * SECONDS + 12_345);
    assert!(a.mem.drive.as_ref().unwrap().view().motor);
    let snap = a.save_state();
    let mut b = boot_c64_with_drive().unwrap();
    assert!(b.load_state(&snap).unwrap().is_empty());
    for c64 in [&mut a, &mut b] {
        assert!(c64.run_until_basic_ready(30 * SECONDS));
    }
    assert_eq!(a.cpu.cycles, b.cpu.cycles);
    assert!(a.save_state() == b.save_state(), "state diverges");
    assert_eq!(&b.mem.ram[0x3000..0x3000 + data.len()], &data[..]);
}

#[test]
fn switched_off_drive_keeps_its_disk() {
    let data = data();
    let Some(mut c64) = machine_with(&d64_with(b"HELLO", 0x3000, &data)) else {
        return;
    };
    c64.mem.set_drive_power(false);
    assert!(c64.mem.drive.is_none());
    assert!(c64.mem.any_drive().unwrap().disk().is_some());
    // Without the drive, the KERNAL finds no device.
    command(&mut c64, b"LOAD\"HELLO\",8,1", 30);
    assert!(
        screen_lines(&c64)
            .iter()
            .any(|l| l.contains("DEVICE NOT PRESENT")),
        "{}",
        screen_lines(&c64).join("\n")
    );
    // A snapshot restored meanwhile keeps the drive off, with its disk.
    let snap = c64.save_state();
    assert!(c64.load_state(&snap).unwrap().is_empty());
    assert!(c64.mem.drive.is_none());
    c64.mem.set_drive_power(true);
    // Like a real 1541, the drive tests its memory after power-on and does
    // not answer the bus yet.
    c64.run_for(3 * SECONDS);
    command(&mut c64, b"LOAD\"HELLO\",8,1", 30);
    assert_eq!(&c64.mem.ram[0x3000..0x3000 + data.len()], &data[..]);
}

#[test]
fn load_a_file_on_an_ntsc_machine() {
    // The drive keeps its 1 MHz clock; the serial bus timing of the KERNAL
    // follows the faster C64 clock.
    let Some(mut c64) = boot_c64_with_drive() else {
        return;
    };
    c64.set_video_standard(c64_core::VideoStandard::Ntsc);
    let data = data();
    let drive = c64.mem.drive.as_mut().expect("drive");
    drive.insert(Some(
        Disk::from_d64(&d64_with(b"HELLO", 0x3000, &data)).unwrap(),
    ));
    assert!(c64.run_until_basic_ready(5 * SECONDS));
    assert_eq!(c64.mem.ram[0x02a6], 0, "NTSC machine");
    command(&mut c64, b"LOAD\"HELLO\",8,1", 30);
    assert_eq!(&c64.mem.ram[0x3000..0x3000 + data.len()], &data[..]);
    assert_eq!(c64.mem.ram[0x90] & 0xbf, 0, "ST");
}

/// The disk as a G64 whose tracks start 3 bits later and are 5 bits longer
/// than a D64's: no byte of it is where a byte model would expect it.
fn unaligned_g64(d64: &[u8]) -> Vec<u8> {
    let mut disk = Disk::from_d64(d64).unwrap();
    for halftrack in 2..=70 {
        let Some(t) = disk.track_mut(halftrack) else {
            continue;
        };
        let mut shifted = Track {
            data: vec![0x55; t.data.len() + 1],
            bits: t.bits + 5,
            zone: t.zone,
        };
        for i in 0..t.bits {
            shifted.set_bit(i + 3, t.bit(i));
        }
        *t = shifted;
    }
    disk.to_g64()
}

#[test]
fn load_and_save_on_an_unaligned_g64() {
    let data = data();
    let g64 = unaligned_g64(&d64_with(b"HELLO", 0x3000, &data));
    let Some(mut c64) = machine_with_disk(Disk::from_image(&g64).unwrap()) else {
        return;
    };
    command(&mut c64, b"LOAD\"HELLO\",8,1", 30);
    assert_eq!(&c64.mem.ram[0x3000..0x3000 + data.len()], &data[..]);
    assert_eq!(c64.mem.ram[0x90] & 0xbf, 0, "ST");
    command(&mut c64, b"NEW", 5);
    command(&mut c64, b"10 PRINT \"SAVED\"", 5);
    command(&mut c64, b"SAVE\"PROG\",8", 60);
    // Saved as a G64, read back: both files are there.
    let disk = c64.mem.drive.as_ref().unwrap().disk().unwrap();
    let back = Disk::from_image(&disk.to_g64()).unwrap();
    let image = c64_core::image::parse_d64(&back.to_d64()).unwrap();
    let names: Vec<&str> = image.programs.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["HELLO", "PROG"]);
    assert_eq!(image.programs[0].prg.as_ref().unwrap()[2..], data[..]);
}

/// Runs the first program of a disk image (D64 or G64) until it writes its
/// result to $D7FF, as VICE's drive test programs do (0 = passed), for at
/// most `seconds` of emulated time. Returns the result and the last screen
/// (in `target/disk-screens/`).
fn run_disk_program(path: &std::path::Path, seconds: u64) -> Option<Option<u8>> {
    let mut c64 = boot_c64_with_drive()?;
    let disk = Disk::from_image(&std::fs::read(path).unwrap()).unwrap();
    c64.mem.drive.as_mut().unwrap().insert(Some(disk));
    assert!(c64.run_until_basic_ready(5 * SECONDS));
    assert!(c64.type_long_text(b"LOAD\"*\",8,1\r", 5 * SECONDS));
    assert!(c64.run_until_basic_ready(60 * SECONDS), "LOAD");
    assert!(c64.type_long_text(b"RUN\r", 5 * SECONDS));
    c64.mem.debug_cart = None;
    let mut tenths = 0;
    while c64.mem.debug_cart.is_none() && tenths < seconds * 10 {
        c64.run_for(SECONDS / 10);
        tenths += 1;
    }
    let dir = c64_tests::workspace_root().join("target/disk-screens");
    std::fs::create_dir_all(&dir).unwrap();
    let name = path.file_name().unwrap().to_string_lossy();
    c64_tests::write_png(&c64, &dir.join(format!("{name}.png")));
    eprintln!(
        "{name}: result {:?} after {:.1} s",
        c64.mem.debug_cart,
        tenths as f64 / 10.0
    );
    Some(c64.mem.debug_cart)
}

/// VICE's 1541 test programs (`[tests] vice_drive`, decision 0018): a copy
/// protection on a G64, every sector of 35 to 42 tracks from G64 and D64,
/// the track skew of both formats, the rotation speed.
#[test]
fn vice_drive_programs() {
    let Some(dir) = c64_tests::load_config().tests.vice_drive else {
        println!("SKIPPED: [tests] vice_drive is not set");
        return;
    };
    let images = [
        "hls-protection/hlstest.g64",
        "scanner/scan35.g64",
        "scanner/scan40.g64",
        "scanner/scan42.g64",
        "scanner/scan35.d64",
        "scanner/scan42.d64",
        "skew/skew.g64",
        "skew/skew.d64",
        "rpm/rpm.g64",
    ];
    let failed = std::sync::Mutex::new(Vec::new());
    c64_tests::four_at_a_time(&images, |image| {
        // None: no ROMs, skipped.
        if let Some(result) = run_disk_program(&dir.join(image), 60)
            && result != Some(0)
        {
            failed.lock().unwrap().push(format!("{image}: {result:?}"));
        }
    });
    let failed = failed.into_inner().unwrap();
    assert!(failed.is_empty(), "failed: {failed:?}");
}

/// Runs the first program of the disk image in `C64_TEST_DISK` (D64 or G64):
/// `C64_TEST_DISK_SECONDS` limits the emulated time (default 120).
#[test]
fn disk_from_environment() {
    let Some(path) = std::env::var_os("C64_TEST_DISK") else {
        return;
    };
    let seconds = std::env::var("C64_TEST_DISK_SECONDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(120);
    if let Some(result) = run_disk_program(std::path::Path::new(&path), seconds) {
        assert_eq!(result, Some(0));
    }
}

/// A D64 with error bytes: its program reads the bad sectors with the DOS
/// and prints the errors the drive gives; the screen must match the VICE
/// capture (`bin vice_captures disk_errors`). Skipped without the ROMs or
/// the capture.
#[test]
fn disk_errors_match_vice() {
    use c64_tests::{load_config, read_png_rgb, screen_codes_from_capture, screen_text};
    let cfg = load_config();
    let Some(dir) = cfg.tests.vice_references.clone() else {
        eprintln!("SKIPPED: no VICE captures ([tests] vice_references in c64.toml).");
        return;
    };
    let reference = dir.join("disk_errors.png");
    if !reference.exists() {
        eprintln!(
            "SKIPPED: {} missing (bin vice_captures).",
            reference.display()
        );
        return;
    }
    let Some(mut c64) = machine_with(&c64_tests::error_disk()) else {
        return;
    };
    command(&mut c64, b"LOAD\"*\",8,1", 60);
    command(&mut c64, b"RUN", 120);
    let chargen = std::fs::read(cfg.roms.chargen.as_ref().unwrap()).unwrap();
    let (_, _, rgb) = read_png_rgb(&reference);
    let theirs = screen_text(&screen_codes_from_capture(&rgb, &chargen));
    let ours = screen_text(
        &c64.mem.ram[0x0400..0x07e8]
            .iter()
            .map(|&c| Some(c))
            .collect::<Vec<_>>(),
    );
    // The lines of the results (" track  sector  error text"), up to DONE
    // (the screen may have scrolled the RUN away).
    let results = |text: &str| -> Vec<String> {
        text.lines()
            .take_while(|l| !l.starts_with("DONE"))
            .filter(|l| l.starts_with(' ') && l[1..].starts_with(|c: char| c.is_ascii_digit()))
            .map(str::to_string)
            .collect()
    };
    assert!(
        !results(&theirs).is_empty(),
        "VICE capture without results:\n{theirs}"
    );
    assert_eq!(
        results(&ours),
        results(&theirs),
        "ours (left), VICE (right)"
    );
}
