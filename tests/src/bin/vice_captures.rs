//! Reference captures of the VIC-II and CIA test programs, taken with VICE.
//!
//! `cargo run -p c64-tests --bin vice_captures [name…]`
//!
//! Reads from `c64.toml`: the ROMs, KickAss, `[tests] vice` (x64sc
//! executable) and `[tests] vice_references` (captures folder). For each
//! program: build, then VICE runs it and saves the screen (normal borders,
//! 384 × 272) to `<folder>/<name>.png`. The TED programs run on a Plus/4 in
//! `xplus4` (next to `x64sc`, ROMs `plus4_kernal` and `plus4_basic`; 384 ×
//! 288). `ted_tape_save` is not a picture: `xplus4` records on a blank tape
//! what `SAVE` writes, to `<folder>/ted_tape_save.tap` (its text monitor
//! presses RECORD).
//!
//! `cargo run -p c64-tests --bin vice_captures -- --open-roms [name…]`
//!
//! The same with Open ROMs for the programs that the tests run with them, in the test
//! resources (`../test-resources` or `C64_TEST_RESOURCES`): the programs go to `programs/`, the
//! pictures to `vice-captures/open-roms/`.

use std::path::{Path, PathBuf};
use std::process::Command;

use c64_tests::{
    CIA_PROGRAMS, TAPE_PROGRAMS, TED_PROGRAMS, VIC_PROGRAMS, build_vic_program, error_disk,
    kickass, load_config, open_roms, test_tape,
};

/// Cycles before the capture: boot, load, a few frames.
const LIMIT_CYCLES: &str = "8000000";
/// Same for a tape: the KERNAL takes about 40 s to load a short program.
const TAPE_LIMIT_CYCLES: &str = "90000000";
/// Same for the disk with errors: the drive retries each bad sector.
const DISK_LIMIT_CYCLES: &str = "150000000";

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--open-roms") {
        return capture_with_open_roms(&std::env::args().skip(2).collect::<Vec<_>>());
    }
    let cfg = load_config();
    let (Some(vice), Some(dir)) = (cfg.tests.vice, cfg.tests.vice_references) else {
        eprintln!("[tests] vice and [tests] vice_references are required in c64.toml.");
        std::process::exit(2);
    };
    let ted_roms = cfg
        .roms
        .plus4_kernal
        .clone()
        .zip(cfg.roms.plus4_basic.clone());
    let (Some(k), Some(b), Some(c)) = (cfg.roms.kernal, cfg.roms.basic, cfg.roms.chargen) else {
        eprintln!("The ROMs are required in c64.toml ([roms]).");
        std::process::exit(2);
    };
    let Some(ka) = kickass() else {
        std::process::exit(2);
    };
    std::fs::create_dir_all(&dir).unwrap();
    let wanted: Vec<String> = std::env::args().skip(1).collect();
    let roms = [k, b, c];
    let chosen = |name: &str| wanted.is_empty() || wanted.iter().any(|w| w == name);
    for name in VIC_PROGRAMS.iter().chain(CIA_PROGRAMS) {
        if chosen(name) {
            let prg = build_vic_program(&ka, name);
            capture(&vice, &roms, name, &prg, LIMIT_CYCLES, &dir);
        }
    }
    // Datasette programs: VICE autostarts the tape (LOAD, PLAY, RUN).
    for name in TAPE_PROGRAMS {
        if chosen(name) {
            let prg = std::fs::read(build_vic_program(&ka, name)).unwrap();
            let tap = std::env::temp_dir().join(format!("{name}.tap"));
            std::fs::write(&tap, test_tape(&prg).to_tap()).unwrap();
            capture(&vice, &roms, name, &tap, TAPE_LIMIT_CYCLES, &dir);
        }
    }
    // The D64 with error bytes: VICE autostarts its program (LOAD"*",8,1,
    // RUN), with its true drive emulation.
    if chosen("disk_errors") {
        let d64 = std::env::temp_dir().join("disk_errors.d64");
        std::fs::write(&d64, error_disk()).unwrap();
        capture(&vice, &roms, "disk_errors", &d64, DISK_LIMIT_CYCLES, &dir);
    }
    for name in TED_PROGRAMS {
        if !chosen(name) {
            continue;
        }
        let Some((k, b)) = &ted_roms else {
            eprintln!("{name}: plus4_kernal and plus4_basic are required in c64.toml.");
            continue;
        };
        let prg = build_vic_program(&ka, name);
        capture_ted(&vice.with_file_name("xplus4"), k, b, name, &prg, &dir);
    }
    if chosen("ted_tape_save") {
        match &ted_roms {
            Some((k, b)) => record_ted_tape(&vice.with_file_name("xplus4"), k, b, &dir),
            None => eprintln!("ted_tape_save: plus4_kernal and plus4_basic are required."),
        }
    }
}

fn capture_with_open_roms(wanted: &[String]) {
    let (Some(vice), Some(ka), Some(resources)) =
        (load_config().tests.vice, kickass(), open_roms::resources())
    else {
        eprintln!("[tests] vice, [kickass] jar and the test resources are required.");
        std::process::exit(2);
    };
    let roms = open_roms::rom_paths(&resources);
    let programs = resources.join(open_roms::PROGRAMS);
    let captures = resources.join(open_roms::CAPTURES);
    std::fs::create_dir_all(&programs).unwrap();
    std::fs::create_dir_all(&captures).unwrap();
    let chosen = |name: &str| wanted.is_empty() || wanted.iter().any(|w| w == name);
    for name in open_roms::assembled_programs().filter(|n| chosen(n)) {
        let prg = build_vic_program(&ka, name);
        std::fs::copy(&prg, programs.join(format!("{name}.prg"))).unwrap();
    }
    for name in open_roms::captured_programs().filter(|n| chosen(n)) {
        let prg = programs.join(format!("{name}.prg"));
        capture(&vice, &roms, name, &prg, LIMIT_CYCLES, &captures);
    }
}

/// The BASIC program saved on tape by `record_ted_tape` (and by
/// `tests/tests/ted.rs`), typed in lower case: VICE's key buffer types
/// upper case letters shifted.
pub const TED_TAPE_PROGRAM: &str = "10 print\"hi\"\nsave\"t\"\n";

/// A PAL Plus/4 in `xplus4` saves a BASIC line on a blank TAP, RECORD
/// pressed through the text monitor.
fn record_ted_tape(xplus4: &Path, kernal: &Path, basic: &Path, dir: &Path) {
    use std::io::Write;
    let out = dir.join("ted_tape_save.tap");
    // A TAP for the C16 that VICE accepts: version 2, platform 2, and some
    // data (an empty one is refused).
    let mut blank = b"C16-TAPE-RAW".to_vec();
    blank.extend([2, 2, 0, 0, 4, 0, 0, 0, 0x20, 0x20, 0x20, 0x20]);
    std::fs::write(&out, blank).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .unwrap();
    let mut child = Command::new(xplus4)
        .args(["-default", "-console", "-model", "plus4pal", "+sound"])
        .args(["-drive8type", "0", "-tapeport1device", "1"])
        .arg("-kernal")
        .arg(kernal)
        .arg("-basic")
        .arg(basic)
        .arg("-1")
        .arg(&out)
        .args(["-keybuf", TED_TAPE_PROGRAM, "-limitcycles", "70000000"])
        .args(["-remotemonitor", "-remotemonitoraddress"])
        .arg(format!("ip4://127.0.0.1:{port}"))
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("starting xplus4");
    let mut monitor = None;
    for _ in 0..40 {
        match std::net::TcpStream::connect(("127.0.0.1", port)) {
            Ok(s) => {
                monitor = Some(s);
                break;
            }
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(300)),
        }
    }
    let Some(mut monitor) = monitor else {
        let _ = child.kill();
        let _ = child.wait();
        println!("ted_tape_save FAILED (no monitor)");
        return;
    };
    // The monitor stops the machine when it connects: let the KERNAL type
    // the program and ask for RECORD, then press it.
    let send = |m: &mut std::net::TcpStream, text: &str| {
        m.write_all(text.as_bytes()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(700));
    };
    send(&mut monitor, "x\n");
    std::thread::sleep(std::time::Duration::from_secs(5));
    send(&mut monitor, "\n");
    send(&mut monitor, "tapectrl 4\n");
    send(&mut monitor, "x\n");
    let status = child.wait().expect("xplus4");
    let size = std::fs::metadata(&out).map_or(0, |m| m.len());
    println!(
        "ted_tape_save {}",
        if size > 1000 {
            format!("→ {}", out.display())
        } else {
            format!("FAILED ({status})")
        }
    );
}

/// Runs a TED program on a PAL Plus/4 in `xplus4` and saves its screen.
fn capture_ted(xplus4: &Path, kernal: &Path, basic: &Path, name: &str, prg: &Path, dir: &Path) {
    let out = dir.join(format!("{name}.png"));
    let _ = std::fs::remove_file(&out);
    let status = Command::new(xplus4)
        .args(["-default", "-model", "plus4pal", "+sound", "-warp"])
        .args(["-TEDfilter", "0", "-TEDborders", "0"])
        .arg("-kernal")
        .arg(kernal)
        .arg("-basic")
        .arg(basic)
        .args(["-autostartprgmode", "1", "-limitcycles", LIMIT_CYCLES])
        .arg("-exitscreenshot")
        .arg(&out)
        .arg("-autostart")
        .arg(prg)
        .output()
        .expect("starting xplus4");
    let ok = out.exists();
    println!(
        "{name:10} {}",
        if ok {
            format!("→ {}", out.display())
        } else {
            format!("FAILED ({})", status.status)
        }
    );
}

/// Runs `media` in VICE and saves its screen to `<dir>/<name>.png`.
fn capture(
    vice: &Path,
    [k, b, c]: &[PathBuf; 3],
    name: &str,
    media: &Path,
    limit: &str,
    dir: &Path,
) {
    let out = dir.join(format!("{name}.png"));
    let _ = std::fs::remove_file(&out);
    let status = Command::new(vice)
        .args(["-default", "-model", "c64", "-pal", "+sound", "-warp"])
        .args(["-VICIIfilter", "0", "-VICIIborders", "0"])
        // An ideal tape: no speed deviation, wobble or azimuth error.
        .args([
            "-dsspeedtuning",
            "0",
            "-dstapewobbleamp",
            "0",
            "-dstapeerror",
            "0",
        ])
        .arg("-kernal")
        .arg(k)
        .arg("-basic")
        .arg(b)
        .arg("-chargen")
        .arg(c)
        .args(["-autostartprgmode", "1", "-limitcycles", limit])
        .arg("-exitscreenshot")
        .arg(&out)
        .arg("-autostart")
        .arg(media)
        .output()
        .expect("starting VICE");
    let ok = out.exists();
    println!(
        "{name:10} {}",
        if ok {
            format!("→ {}", out.display())
        } else {
            format!("FAILED ({})", status.status)
        }
    );
}
