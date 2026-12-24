//! Datasette: the KERNAL loads a tape encoded here from PRG files (what a T64
//! becomes), saves a program on a blank tape and loads it back, and a
//! snapshot taken while the tape plays goes on exactly. Skipped without ROMs.

use c64_core::C64;
use c64_core::tape::Tape;
use c64_tests::{boot_c64, screen_lines};

const PAL_CLOCK_HZ: u32 = c64_core::Timing::PAL.clock_hz;

const SECONDS: u64 = PAL_CLOCK_HZ as u64;

/// Types a BASIC command (it must leave the prompt).
fn type_command(c64: &mut C64, text: &[u8]) {
    let mut line = text.to_vec();
    line.push(b'\r');
    assert!(c64.type_long_text(&line, 5 * SECONDS));
    assert!(c64.run_until(5 * SECONDS, false, |c| !c.at_basic_prompt()));
}

fn wait_ready(c64: &mut C64, max_seconds: u64, what: &str) {
    assert!(
        c64.run_until_basic_ready(max_seconds * SECONDS),
        "{what}: no READY within {max_seconds} s\n{}",
        screen_lines(c64).join("\n")
    );
}

fn machine() -> Option<C64> {
    let mut c64 = boot_c64()?;
    assert!(c64.run_until_basic_ready(5 * SECONDS));
    Some(c64)
}

fn prg(addr: u16, len: usize) -> Vec<u8> {
    let mut prg = addr.to_le_bytes().to_vec();
    prg.extend((0..len as u32).map(|i| (i * 13 + i / 256) as u8));
    prg
}

/// Tape of two files; LOAD by name finds the second one.
#[test]
fn load_from_an_encoded_tape() {
    let Some(mut c64) = machine() else { return };
    let first = prg(0x0801, 100);
    let second = prg(0x3000, 700);
    let (tape, starts) = Tape::from_programs(&[(b"FIRST", &first), (b"SECOND", &second)]);
    assert_eq!(starts.len(), 2);
    c64.mem.datasette.insert(Some(tape));
    type_command(&mut c64, b"LOAD\"SECOND\",1,1");
    c64.run_for(SECONDS);
    assert!(
        screen_lines(&c64).iter().any(|l| l == "PRESS PLAY ON TAPE"),
        "{}",
        screen_lines(&c64).join("\n")
    );
    c64.mem.datasette.play(false);
    wait_ready(&mut c64, 120, "LOAD");
    let lines = screen_lines(&c64);
    assert!(
        lines.iter().any(|l| l == "FOUND FIRST"),
        "{}",
        lines.join("\n")
    );
    assert!(lines.iter().any(|l| l == "LOADING"), "{}", lines.join("\n"));
    assert_eq!(&c64.mem.ram[0x3000..0x3000 + 700], &second[2..]);
    assert_eq!(c64.mem.ram[0x90] & 0xbf, 0, "ST");
}

#[test]
fn save_then_load_back() {
    let Some(mut c64) = machine() else { return };
    c64.mem.datasette.insert(Some(Tape::default()));
    type_command(&mut c64, b"10 PRINT \"ON TAPE\"");
    wait_ready(&mut c64, 5, "line");
    let program = c64.mem.ram[0x0801..0x0801 + 20].to_vec();
    type_command(&mut c64, b"SAVE\"MINE\"");
    c64.run_for(SECONDS);
    assert!(
        screen_lines(&c64)
            .iter()
            .any(|l| l == "PRESS RECORD & PLAY ON TAPE"),
        "{}",
        screen_lines(&c64).join("\n")
    );
    c64.mem.datasette.play(true);
    wait_ready(&mut c64, 120, "SAVE");
    let tape = c64.mem.datasette.tape().unwrap();
    assert!(tape.modified && tape.pulses.len() > 20_000);
    // The tape survives a TAP file.
    let tape = Tape::from_tap(&tape.to_tap()).unwrap();

    type_command(&mut c64, b"NEW");
    wait_ready(&mut c64, 5, "NEW");
    c64.mem.datasette.insert(Some(tape));
    c64.mem.datasette.play(false);
    type_command(&mut c64, b"LOAD");
    wait_ready(&mut c64, 120, "LOAD");
    assert!(screen_lines(&c64).iter().any(|l| l == "FOUND MINE"));
    assert_eq!(c64.mem.ram[0x0801..0x0801 + 20], program[..]);
}

#[test]
fn snapshot_while_the_tape_plays_goes_on_exactly() {
    let Some(mut a) = machine() else { return };
    let data = prg(0x3000, 300);
    a.mem
        .datasette
        .insert(Some(Tape::from_programs(&[(b"X", &data)]).0));
    a.mem.datasette.play(false);
    type_command(&mut a, b"LOAD\"X\",1,1");
    // Past "FOUND X" (the KERNAL stops the motor while it shows it), in the
    // data block.
    a.run_for(16 * SECONDS);
    assert!(a.run_until(30 * SECONDS, false, |c| c.mem.datasette.running()));
    a.run_for(SECONDS + 12_345);
    assert!(a.mem.datasette.running());
    let snap = a.save_state();
    let mut b = boot_c64().unwrap();
    assert!(b.load_state(&snap).unwrap().is_empty());
    for c64 in [&mut a, &mut b] {
        wait_ready(c64, 60, "LOAD");
    }
    assert_eq!(a.cpu.cycles, b.cpu.cycles);
    assert!(a.save_state() == b.save_state(), "state diverges");
    assert_eq!(&b.mem.ram[0x3000..0x3000 + 300], &data[2..]);
}

/// Datasette test programs (`tests/fixtures/asm/tape/`): loaded from tape
/// with PLAY left down, they print their measurements; the durations they
/// show must match the VICE capture (`bin vice_captures`, an ideal tape).
/// The absolute times depend on when the program starts after the load
/// (VICE autostart or LOAD and RUN typed here), so only differences are
/// compared. Skipped without KickAss, ROMs or captures.
#[test]
fn tape_programs_match_vice() {
    use c64_tests::{
        TAPE_PROGRAMS, kickass, load_config, read_png_rgb, screen_codes_from_capture, screen_text,
        test_tape, vic_program,
    };
    let cfg = load_config();
    let Some(dir) = cfg.tests.vice_references.clone() else {
        eprintln!("SKIPPED: no VICE captures ([tests] vice_references in c64.toml).");
        return;
    };
    let Some(ka) = kickass() else { return };
    for name in TAPE_PROGRAMS {
        let reference = dir.join(format!("{name}.png"));
        if !reference.exists() {
            eprintln!(
                "SKIPPED: {} missing (bin vice_captures).",
                reference.display()
            );
            continue;
        }
        let Some(mut c64) = machine() else { return };
        let chargen = std::fs::read(cfg.roms.chargen.as_ref().unwrap()).unwrap();
        let prg = vic_program(&ka, name);
        c64.mem.datasette.insert(Some(test_tape(&prg)));
        type_command(&mut c64, b"LOAD");
        c64.mem.datasette.play(false);
        wait_ready(&mut c64, 120, name);
        type_command(&mut c64, b"RUN");
        c64.run_for(5 * SECONDS);
        let (_, _, rgb) = read_png_rgb(&reference);
        let theirs = motor_durations(&screen_text(&screen_codes_from_capture(&rgb, &chargen)));
        let ours = motor_durations(&screen_text(
            &c64.mem.ram[0x0400..0x07e8]
                .iter()
                .map(|&c| Some(c))
                .collect::<Vec<_>>(),
        ));
        assert_eq!(ours.len(), 5, "{name}: results missing\n{ours:?}");
        assert_eq!(ours, theirs, "{name}: ours (left) and VICE (right) differ");
    }
}

/// What `tape_motor` prints, as durations in cycles: for each of the four
/// stops, the pulses that still came, the last of them after the stop and
/// the first pulse after the start; then the length of 256 pulses.
fn motor_durations(screen: &str) -> Vec<[i64; 3]> {
    let bytes: Vec<i64> = screen
        .split_whitespace()
        .filter_map(|h| i64::from_str_radix(h, 16).ok())
        .collect();
    // Timer B low, timer A high and low, all counting down.
    let time = |at: usize| -(bytes[at] * 65536 + bytes[at + 1] * 256 + bytes[at + 2]);
    let mut out: Vec<[i64; 3]> = (0..4)
        .take_while(|c| bytes.len() >= 13 * c + 13)
        .map(|c| {
            let b = 13 * c;
            [
                bytes[b + 6],
                time(b + 3) - time(b),
                time(b + 10) - time(b + 7),
            ]
        })
        .collect();
    if bytes.len() >= 58 {
        out.push([256, time(55) - time(52), 0]);
    }
    out
}
