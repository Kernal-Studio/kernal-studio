//! Shared helpers for the integration tests.
//!
//! Paths to external files (ROMs, Dormann binary) come from `c64.toml` at the
//! workspace root, or from environment variables.

pub mod cart_probe;
pub mod open_roms;
pub mod programs;
pub mod trace;
pub mod vice_monitor;

use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
pub struct AcmeConfig {
    pub program: Option<PathBuf>,
}

#[derive(Debug, Default, Deserialize)]
pub struct TassConfig {
    pub program: Option<PathBuf>,
}

#[derive(Debug, Default, Deserialize)]
pub struct KickAssConfig {
    pub jar: Option<PathBuf>,
    pub java: Option<PathBuf>,
}

#[derive(Debug, Default, Deserialize)]
pub struct TestsConfig {
    pub dormann: Option<PathBuf>,
    /// PNG capture of the boot screen taken with VICE (normal borders).
    pub vice_boot_screen: Option<PathBuf>,
    /// VICE executable (x64sc), used to take the reference captures.
    pub vice: Option<PathBuf>,
    /// Folder of the VICE captures of the VIC-II test programs.
    pub vice_references: Option<PathBuf>,
    /// Folder of VICE's 1541 test programs on their disk images
    /// (`vice-drive/` of the test resources).
    pub vice_drive: Option<PathBuf>,
    /// Folder of VICE's cartridge test programs (`vice-carts/` of the test
    /// resources).
    pub vice_carts: Option<PathBuf>,
}

#[derive(Debug, Default, Deserialize)]
pub struct RomsConfig {
    pub kernal: Option<PathBuf>,
    pub basic: Option<PathBuf>,
    pub chargen: Option<PathBuf>,
    /// DOS ROM of the 1541 (`drive1541`), for the drive tests.
    pub drive1541: Option<PathBuf>,
    /// DOS ROM of the 1551 (`dos1551`), for the C16 and Plus/4 tests.
    pub dos1551: Option<PathBuf>,
    /// ROMs of the C128 mode, for the C128 tests.
    pub c128_kernal: Option<PathBuf>,
    pub c128_basic_lo: Option<PathBuf>,
    pub c128_basic_hi: Option<PathBuf>,
    pub c128_chargen: Option<PathBuf>,
    /// ROMs of the C16 and Plus/4 (decision 0022).
    pub plus4_kernal: Option<PathBuf>,
    pub plus4_kernal_ntsc: Option<PathBuf>,
    pub plus4_basic: Option<PathBuf>,
    pub plus4_function_lo: Option<PathBuf>,
    pub plus4_function_hi: Option<PathBuf>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub roms: RomsConfig,
    #[serde(default)]
    pub tests: TestsConfig,
    #[serde(default)]
    pub kickass: KickAssConfig,
    #[serde(default, rename = "64tass")]
    pub tass: TassConfig,
    #[serde(default)]
    pub acme: AcmeConfig,
}

pub fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the tests crate is inside the workspace")
        .to_path_buf()
}

/// Reads `c64.toml` (or the file named by `C64_CONFIG`). Missing: empty config.
pub fn load_config() -> Config {
    let path = std::env::var_os("C64_CONFIG")
        .map(PathBuf::from)
        .unwrap_or_else(|| workspace_root().join("c64.toml"));
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            toml::from_str(&text).unwrap_or_else(|e| panic!("{} is invalid: {e}", path.display()))
        }
        Err(_) => Config::default(),
    }
}

/// Path to the Dormann binary: `DORMANN_BIN` variable, otherwise `c64.toml`,
/// otherwise the test resources (see [`open_roms::resources`]).
pub fn dormann_path() -> Option<PathBuf> {
    std::env::var_os("DORMANN_BIN")
        .map(PathBuf::from)
        .or_else(|| load_config().tests.dormann)
        .or_else(|| Some(open_roms::resources()?.join("dormann/6502_functional_test.bin")))
}

/// C64 with the ROMs from `c64.toml`, after reset. `None` if not configured.
pub fn boot_c64() -> Option<c64_core::C64> {
    let cfg = load_config().roms;
    let (Some(k), Some(b), Some(c)) = (cfg.kernal, cfg.basic, cfg.chargen) else {
        eprintln!("SKIPPED: ROMs not configured in c64.toml.");
        return None;
    };
    let mut roms = c64_core::Roms::default();
    roms.set_kernal(std::fs::read(k).unwrap()).unwrap();
    roms.set_basic(std::fs::read(b).unwrap()).unwrap();
    roms.set_chargen(std::fs::read(c).unwrap()).unwrap();
    Some(c64_core::C64::with_roms(roms))
}

/// C128 in C128 mode, through reset. `None` (SKIPPED) without its ROMs
/// (`c128_kernal`, `c128_basic_lo`, `c128_basic_hi`, `c128_chargen`).
pub fn boot_c128() -> Option<c64_core::C64> {
    let cfg = load_config().roms;
    let (Some(k), Some(lo), Some(hi), Some(c)) = (
        cfg.c128_kernal,
        cfg.c128_basic_lo,
        cfg.c128_basic_hi,
        cfg.c128_chargen,
    ) else {
        eprintln!("SKIPPED: C128 ROMs not configured in c64.toml.");
        return None;
    };
    let mut c64 = boot_c64().unwrap_or_default();
    let mut roms = c64.mem.roms().clone();
    roms.set_c128_kernal(std::fs::read(k).unwrap()).unwrap();
    roms.set_c128_basic_lo(std::fs::read(lo).unwrap()).unwrap();
    roms.set_c128_basic_hi(std::fs::read(hi).unwrap()).unwrap();
    roms.set_c128_chargen(std::fs::read(c).unwrap()).unwrap();
    c64.set_roms(roms);
    c64.set_machine(c64_core::Machine::C128).unwrap();
    Some(c64)
}

/// A C16 or Plus/4 just switched on, with its ROMs from c64.toml
/// (`plus4_kernal`, `plus4_basic`, and the optional NTSC KERNAL and
/// 3-plus-1 halves). `None` (and SKIPPED printed) without them.
pub fn boot_ted(machine: c64_core::Machine) -> Option<c64_core::C64> {
    let cfg = load_config().roms;
    let (Some(k), Some(b)) = (cfg.plus4_kernal, cfg.plus4_basic) else {
        eprintln!("SKIPPED: C16 / Plus/4 ROMs not configured in c64.toml.");
        return None;
    };
    let mut roms = c64_core::Roms::default();
    roms.set_plus4_kernal(std::fs::read(k).unwrap()).unwrap();
    roms.set_plus4_basic(std::fs::read(b).unwrap()).unwrap();
    if let Some(p) = cfg.plus4_kernal_ntsc {
        roms.set_plus4_kernal_ntsc(std::fs::read(p).unwrap())
            .unwrap();
    }
    if let Some(p) = cfg.plus4_function_lo {
        roms.set_plus4_function_lo(std::fs::read(p).unwrap())
            .unwrap();
    }
    if let Some(p) = cfg.plus4_function_hi {
        roms.set_plus4_function_hi(std::fs::read(p).unwrap())
            .unwrap();
    }
    let mut c64 = c64_core::C64::with_roms(roms);
    c64.set_machine(machine).unwrap();
    Some(c64)
}

/// A TED machine with the 1541 on its serial bus (`drive1541` ROM).
pub fn boot_ted_with_drive(machine: c64_core::Machine) -> Option<c64_core::C64> {
    let Some(path) = load_config().roms.drive1541 else {
        eprintln!("SKIPPED: drive1541 ROM not configured in c64.toml.");
        return None;
    };
    let mut c64 = boot_ted(machine)?;
    let mut roms = c64.mem.roms().clone();
    roms.set_drive(std::fs::read(path).unwrap()).unwrap();
    c64.set_roms(roms);
    c64.set_machine(machine).unwrap();
    Some(c64)
}

/// A TED machine with the 1551 on its parallel cable (`dos1551` ROM).
pub fn boot_ted_with_1551(machine: c64_core::Machine) -> Option<c64_core::C64> {
    let Some(path) = load_config().roms.dos1551 else {
        eprintln!("SKIPPED: dos1551 ROM not configured in c64.toml.");
        return None;
    };
    let mut c64 = boot_ted(machine)?;
    let mut roms = c64.mem.roms().clone();
    roms.set_dos1551(std::fs::read(path).unwrap()).unwrap();
    c64.set_roms(roms);
    c64.mem.set_use_1551(true);
    c64.reset();
    Some(c64)
}

/// Text screen of a TED machine (screen codes at $0C00), as
/// [`screen_lines`] reads the C64's.
pub fn ted_screen_lines(c64: &c64_core::C64) -> Vec<String> {
    c64.mem.ram[0x0c00..0x0c00 + 1000]
        .chunks(40)
        .map(|row| {
            row.iter()
                .map(|&c| match c & 0x7f {
                    0 => '@',
                    c @ 1..=26 => (b'@' + c) as char,
                    c @ 0x20..=0x3f => c as char,
                    _ => '.',
                })
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect()
}

/// Same, with a 1541 drive on the serial bus. `None` if its ROM is not
/// configured either.
pub fn boot_c64_with_drive() -> Option<c64_core::C64> {
    let Some(path) = load_config().roms.drive1541 else {
        eprintln!("SKIPPED: drive1541 ROM not configured in c64.toml.");
        return None;
    };
    let mut c64 = boot_c64()?;
    let mut roms = c64.mem.roms().clone();
    roms.set_drive(std::fs::read(path).unwrap()).unwrap();
    c64.set_roms(roms);
    c64.reset();
    Some(c64)
}

/// Screen text of the C64 (uppercase set; other characters as `.`), one
/// line per row, trailing spaces removed.
pub fn screen_lines(c64: &c64_core::C64) -> Vec<String> {
    c64.mem.ram[0x0400..0x0400 + 1000]
        .chunks(40)
        .map(|row| {
            row.iter()
                .map(|&c| match c & 0x7f {
                    0 => '@',
                    c @ 1..=26 => (b'@' + c) as char,
                    c @ 0x20..=0x3f => c as char,
                    _ => '.',
                })
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect()
}

/// Screen codes (uppercase set) of an ASCII text.
pub fn screen_codes(text: &str) -> Vec<u8> {
    text.bytes()
        .map(|c| match c {
            b'@'..=b'Z' => c - b'@',
            _ => c,
        })
        .collect()
}

/// Runs until `READY.` is on screen line 6.
pub fn run_until_ready(c64: &mut c64_core::C64) {
    let ready = screen_codes("READY.");
    while c64.mem.ram[0x0400 + 5 * 40..0x0400 + 5 * 40 + 6] != ready[..] {
        c64.run_for(10_000);
        assert!(!c64.cpu.jammed, "CPU jammed at ${:04X}", c64.cpu.pc);
        assert!(c64.cpu.cycles < 10_000_000, "READY. never shown");
    }
}

/// KickAss as configured in `c64.toml`, or `None` (test skipped).
pub fn kickass() -> Option<c64_toolchain::KickAss> {
    let cfg = load_config().kickass;
    let Some(jar) = cfg.jar else {
        eprintln!("SKIPPED: KickAss not configured ([kickass] jar in c64.toml).");
        return None;
    };
    let ka = c64_toolchain::KickAss::new(jar);
    Some(match cfg.java {
        Some(java) => ka.with_java(java),
        None => ka,
    })
}

/// ACME as configured in `c64.toml`, or that of the PATH, or `None` (test
/// skipped).
pub fn acme() -> Option<c64_toolchain::acme::Acme> {
    let set = load_config().acme.program;
    let program = set.unwrap_or_else(|| c64_toolchain::acme::PROGRAM.into());
    let acme = c64_toolchain::acme::Acme::new(program);
    if let Err(e) = acme.version() {
        eprintln!("SKIPPED: no ACME: {e}");
        return None;
    }
    Some(acme)
}

/// 64tass as configured in `c64.toml`, or that of the PATH, or `None` (test
/// skipped).
pub fn tass() -> Option<c64_toolchain::tass::Tass> {
    let set = load_config().tass.program;
    let program = set.unwrap_or_else(|| c64_toolchain::tass::PROGRAM.into());
    let tass = c64_toolchain::tass::Tass::new(program);
    if let Err(e) = tass.version() {
        eprintln!("SKIPPED: no 64tass: {e}");
        return None;
    }
    Some(tass)
}

/// VIC-II test programs (`tests/fixtures/asm/vic/<name>.asm`).
pub const VIC_PROGRAMS: &[&str] = &[
    "mc_text",
    "ecm",
    "bitmap",
    "mc_bitmap",
    "scroll",
    "sprites",
    "splits",
    "raster",
    "raster_display",
    "fld",
    "fli",
    "vsp_early",
    "vsp_middle",
    "vsp_late",
    "linecrunch",
    "badline_fuzz",
    "open_borders",
    "sprite_crunch",
    "sprite_fuzz",
    "mode_switch",
    "xscroll_switch",
    "reg_switch",
];

/// CIA test programs (`tests/fixtures/asm/cia/<name>.asm`): they print their
/// measurements in hexadecimal, compared with the text read back from the
/// VICE capture.
pub const CIA_PROGRAMS: &[&str] = &["cia_timers", "cia_irq", "cia_tod", "cia_sdr"];

/// Datasette test programs (`tests/fixtures/asm/tape/<name>.asm`): loaded
/// from a tape made by `test_tape`, they print their measurements like the
/// CIA programs.
pub const TAPE_PROGRAMS: &[&str] = &["tape_motor"];

/// Tape of a datasette test program: the program in the KERNAL format, then
/// a minute of regular pulses, one every 1024 cycles.
pub fn test_tape(prg: &[u8]) -> c64_core::tape::Tape {
    let (mut tape, _) = c64_core::tape::Tape::from_programs(&[(b"TEST", prg)]);
    tape.pulses.extend(std::iter::repeat_n(1024, 60_000));
    tape
}

/// Programs checked only by comparing traces with VICE
/// (`tests/fixtures/asm/vic/`, or `sid/` for those starting with `sid_`).
pub const TRACE_PROGRAMS: &[&str] = &["vic_bus", "sid_osc", "sid_env_write", "sid_combined"];

/// TED programs compared with `xplus4` by trace only
/// (`tests/fixtures/asm/ted/<name>.asm`, `vice_trace <name> --plus4`).
pub const TED_TRACE_PROGRAMS: &[&str] = &["ted_timers", "ted_sound", "ted_acia"];

/// TED test programs (`tests/fixtures/asm/ted/<name>.asm`), run on a
/// Plus/4 and compared with VICE `xplus4` pictures.
pub const TED_PROGRAMS: &[&str] = &[
    "ted_text",
    "ted_mc_text",
    "ted_ecm",
    "ted_bitmap",
    "ted_mc_bitmap",
    "ted_palette",
    "ted_scroll",
];

/// Source folder of a test program: `cia_…` for the CIA, `sid_…` for the
/// SID, `tape_…` for the datasette, `ted_…` for the TED, otherwise the
/// VIC-II.
fn program_dir(name: &str) -> &'static str {
    if name.starts_with("ted_") {
        "ted"
    } else if name.starts_with("cia_") {
        "cia"
    } else if name.starts_with("sid_") {
        "sid"
    } else if name.starts_with("tape_") {
        "tape"
    } else {
        "vic"
    }
}

/// Held while a test program is built and read: tests run in parallel, in one
/// process or several, and a build deletes the former PRG first.
fn build_lock() -> std::fs::File {
    let dir = workspace_root().join("target/kickass-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let lock = std::fs::File::create(dir.join("build.lock")).unwrap();
    lock.lock().unwrap();
    lock
}

/// Builds a test program (VIC-II, CIA or SID); returns the content of the PRG.
pub fn vic_program(ka: &c64_toolchain::KickAss, name: &str) -> Vec<u8> {
    let _lock = build_lock();
    std::fs::read(build_unlocked(ka, name)).unwrap()
}

/// The same for a tool that needs the path of the PRG. Tests use
/// [`vic_program`]: another one may build the program again meanwhile.
pub fn build_vic_program(ka: &c64_toolchain::KickAss, name: &str) -> PathBuf {
    let _lock = build_lock();
    build_unlocked(ka, name)
}

fn build_unlocked(ka: &c64_toolchain::KickAss, name: &str) -> PathBuf {
    let dir = program_dir(name);
    let source = workspace_root()
        .join("tests/fixtures/asm")
        .join(dir)
        .join(format!("{name}.asm"));
    let out = workspace_root()
        .join("target/kickass-tests")
        .join(dir)
        .join(name);
    let build = ka.assemble(&source, &out).unwrap();
    assert!(
        build.success,
        "{name}: {:?}\n{}",
        build.diagnostics, build.log
    );
    build.prg.expect("PRG produced")
}

/// RGB PNG image: width, height, pixels (3 bytes each).
pub fn read_png_rgb(path: &Path) -> (usize, usize, Vec<u8>) {
    let file = std::fs::File::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let decoder = png::Decoder::new(std::io::BufReader::new(file));
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    let channels = info.color_type.samples();
    assert!(
        channels >= 3,
        "{}: expected an RGB color image",
        path.display()
    );
    let rgb = buf[..info.buffer_size()]
        .chunks(channels)
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    (info.width as usize, info.height as usize, rgb)
}

/// Pixels that differ between a C64 frame (color indices) and an RGB capture
/// from another emulator, whose palette is not ours.
///
/// Each index is mapped to the most frequent RGB color at its positions; two
/// indices mapped to the same color are an error. Returns a mask of the
/// differing pixels.
pub fn frame_differences(frame: &[u8], rgb: &[u8]) -> Vec<bool> {
    use std::collections::HashMap;
    assert_eq!(frame.len() * 3, rgb.len(), "sizes differ");
    let mut votes: HashMap<(u8, [u8; 3]), usize> = HashMap::new();
    for (i, &index) in frame.iter().enumerate() {
        let p = [rgb[3 * i], rgb[3 * i + 1], rgb[3 * i + 2]];
        *votes.entry((index, p)).or_default() += 1;
    }
    let mut best: HashMap<u8, ([u8; 3], usize)> = HashMap::new();
    for (&(index, p), &n) in &votes {
        let e = best.entry(index).or_insert((p, 0));
        if n > e.1 || (n == e.1 && p < e.0) {
            *e = (p, n);
        }
    }
    // Two indices for the same color: keep the most frequent one.
    let mut owner: HashMap<[u8; 3], (u8, usize)> = HashMap::new();
    for (&index, &(p, n)) in &best {
        let e = owner.entry(p).or_insert((index, n));
        if n > e.1 {
            *e = (index, n);
        }
    }
    frame
        .iter()
        .enumerate()
        .map(|(i, &index)| {
            let p = [rgb[3 * i], rgb[3 * i + 1], rgb[3 * i + 2]];
            best[&index].0 != p || owner[&p].0 != index
        })
        .collect()
}

/// Screen codes of the 40 × 25 characters of an RGB capture (384 × 272,
/// normal borders, standard text screen), found by comparing each cell with
/// the characters of `chargen` (uppercase set, reversed ones included).
/// A cell that matches no character gives `None`.
pub fn screen_codes_from_capture(rgb: &[u8], chargen: &[u8]) -> Vec<Option<u8>> {
    const W: usize = 384;
    const LEFT: usize = 32;
    const TOP: usize = 35;
    let px = |x: usize, y: usize| {
        let i = 3 * (y * W + x);
        [rgb[i], rgb[i + 1], rgb[i + 2]]
    };
    // Background color: the most frequent one in the display area.
    let mut counts = std::collections::HashMap::new();
    for y in TOP..TOP + 200 {
        for x in LEFT..LEFT + 320 {
            *counts.entry(px(x, y)).or_insert(0usize) += 1;
        }
    }
    let background = counts.into_iter().max_by_key(|&(_, n)| n).unwrap().0;
    let mut out = Vec::with_capacity(1000);
    for row in 0..25 {
        for col in 0..40 {
            let glyph: Vec<u8> = (0..8)
                .map(|y| {
                    (0..8).fold(0u8, |acc, x| {
                        let on = px(LEFT + col * 8 + x, TOP + row * 8 + y) != background;
                        acc << 1 | on as u8
                    })
                })
                .collect();
            out.push((0..=255u8).find(|&code| {
                let c = (code & 0x7f) as usize * 8;
                let inv = if code & 0x80 != 0 { 0xff } else { 0 };
                (0..8).all(|y| chargen[c + y] ^ inv == glyph[y])
            }));
        }
    }
    out
}

/// Readable text from screen codes (uppercase set): letters, digits,
/// punctuation; `?` for anything else or an unrecognized cell.
pub fn screen_text(codes: &[Option<u8>]) -> String {
    codes
        .chunks(40)
        .map(|row| {
            row.iter()
                .map(|c| match c {
                    Some(0) => '@',
                    Some(c @ 1..=26) => (b'@' + c) as char,
                    Some(c @ 32..=63) => *c as char,
                    _ => '?',
                })
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Writes the last frame of the VIC-II as a PNG (screens of manual checks).
pub fn write_png(c64: &c64_core::C64, path: &Path) {
    let timing = c64.timing();
    let rgb: Vec<u8> = c64
        .mem
        .vic
        .frame()
        .iter()
        .flat_map(|&i| c64_debug::PALETTE[(i & 15) as usize])
        .collect();
    let file = std::fs::File::create(path).expect("PNG file");
    let mut enc = png::Encoder::new(file, timing.frame_width as u32, timing.frame_height as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.write_header()
        .and_then(|mut w| w.write_image_data(&rgb))
        .expect("PNG encoding");
}

/// Offset of a sector in a 35-track D64.
pub fn d64_offset(track: u8, sector: u8) -> usize {
    use c64_core::drive::disk::sectors_in;
    (1..track).map(|t| sectors_in(t) as usize).sum::<usize>() * 256 + sector as usize * 256
}

/// A formatted 35-track disk named TEST DISK, ID 42, holding one PRG file
/// (`name`, loaded at `addr`), written from track 17 sector 0 on.
pub fn d64_with_file(name: &[u8], addr: u16, data: &[u8]) -> Vec<u8> {
    use c64_core::drive::disk::sectors_in;
    let mut d64 = vec![0u8; 174_848];
    let mut used: Vec<(u8, u8)> = vec![(18, 0), (18, 1)];
    let mut prg = addr.to_le_bytes().to_vec();
    prg.extend(data);
    let chunks: Vec<&[u8]> = prg.chunks(254).collect();
    for (i, chunk) in chunks.iter().enumerate() {
        let sector = i as u8;
        let at = d64_offset(17, sector);
        if i + 1 < chunks.len() {
            d64[at] = 17;
            d64[at + 1] = sector + 1;
        } else {
            d64[at] = 0;
            d64[at + 1] = chunk.len() as u8 + 1;
        }
        d64[at + 2..at + 2 + chunk.len()].copy_from_slice(chunk);
        used.push((17, sector));
    }

    let bam = d64_offset(18, 0);
    d64[bam..bam + 4].copy_from_slice(&[18, 1, 0x41, 0]);
    for track in 1..=35u8 {
        let mut bits = 0u32;
        for s in 0..sectors_in(track) {
            if !used.contains(&(track, s)) {
                bits |= 1 << s;
            }
        }
        let at = bam + 4 * track as usize;
        d64[at] = bits.count_ones() as u8;
        d64[at + 1..at + 4].copy_from_slice(&bits.to_le_bytes()[..3]);
    }
    d64[bam + 0x90..bam + 0xab].fill(0xa0);
    d64[bam + 0x90..bam + 0x99].copy_from_slice(b"TEST DISK");
    d64[bam + 0xa2..bam + 0xa4].copy_from_slice(b"42");
    d64[bam + 0xa5..bam + 0xa7].copy_from_slice(b"2A");

    let dir = d64_offset(18, 1);
    d64[dir + 1] = 0xff;
    let entry = &mut d64[dir + 2..dir + 32];
    entry[0] = 0x82;
    entry[1] = 17;
    entry[2] = 0;
    entry[3..19].fill(0xa0);
    entry[3..3 + name.len()].copy_from_slice(name);
    entry[28] = chunks.len() as u8;
    d64
}

/// Sectors given an error in the error bytes of `error_disk`, with the
/// value stored there (2 to 11 stand for the DOS errors 20 to 29). Each on
/// a track of its own: when it retries, the DOS reads other headers of the
/// track. The whole of track 2 has error 21 (no sync).
pub const DISK_ERRORS: &[(u8, u8, u8)] = &[
    (1, 0, 2),
    (3, 0, 3),
    (4, 0, 4),
    (5, 0, 5),
    (6, 0, 6),
    (7, 0, 7),
    (8, 0, 8),
    (9, 0, 9),
    (10, 0, 10),
    (11, 0, 11),
];

/// A D64 with error bytes (`DISK_ERRORS`) whose program reads each sector
/// with the DOS command U1, and the sector after it, plus a sector of track
/// 2, and prints the error the drive gives.
pub fn error_disk() -> Vec<u8> {
    use c64_core::drive::disk::sectors_in;
    // Each bad sector, then the next one on its track; then track 2.
    let mut sectors: Vec<(u8, u8)> = DISK_ERRORS
        .iter()
        .flat_map(|&(t, s, _)| [(t, s), (t, s + 1)])
        .collect();
    sectors.push((2, 1));
    let data: Vec<String> = sectors.iter().map(|(t, s)| format!("{t},{s}")).collect();
    let text = format!(
        "10 OPEN15,8,15:OPEN2,8,2,\"#\"\n\
         20 READT,S:IFT=0THEN60\n\
         30 PRINT#15,\"U1 2 0\";T;S\n\
         40 INPUT#15,E,E$,A,B:PRINTT;S;E;E$\n\
         50 GOTO20\n\
         60 CLOSE2:CLOSE15:PRINT\"DONE\"\n\
         70 DATA{},0,0\n",
        data.join(",")
    );
    let program = c64_toolchain::basic::tokenize(&text);
    assert!(program.problems.is_empty(), "{:?}", program.problems);
    let mut d64 = d64_with_file(b"ERRORS", 0x0801, &program.prg[2..]);
    let mut errors = vec![1u8; 683];
    let index = |t: u8, s: u8| d64_offset(t, s) / 256;
    for &(t, s, e) in DISK_ERRORS {
        errors[index(t, s)] = e;
    }
    for s in 0..sectors_in(2) {
        errors[index(2, s)] = 3;
    }
    d64.extend(errors);
    d64
}

/// Runs `check` on every item, four at a time: enough to shorten a list of
/// programs without starting as many VICE as there are programs. A failure
/// fails the test once the other items are done.
pub fn four_at_a_time<T: Sync>(items: &[T], check: impl Fn(&T) + Sync) {
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some(item) =
                    items.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    check(item);
                }
            });
        }
    });
}
