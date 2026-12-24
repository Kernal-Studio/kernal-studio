//! C16 and Plus/4 (decision 0022): start, keyboard, programs.

use c64_core::Machine;
use c64_tests::{boot_ted, ted_screen_lines};

/// Seconds of machine time.
fn seconds(c64: &c64_core::C64, s: f64) -> u64 {
    (c64.timing().clock_hz as f64 * s) as u64
}

#[test]
fn plus4_starts_to_ready() {
    let Some(mut c64) = boot_ted(Machine::Plus4) else {
        return;
    };
    assert!(c64.run_until_basic_ready(seconds(&c64, 5.0)));
    let lines = ted_screen_lines(&c64);
    assert_eq!(
        lines[1], " COMMODORE BASIC V3.5 60671 BYTES FREE",
        "{lines:?}"
    );
    assert_eq!(lines[2], " 3-PLUS-1 ON KEY F1");
    assert_eq!(lines[4], "READY.");
    // The text is drawn: the border, then the characters of the window.
    let frame = c64.mem.frame();
    assert!(frame.iter().any(|&p| p != frame[0]));
}

#[test]
fn c16_with_a_memory_expansion_counts_its_ram() {
    // The KERNAL finds the RAM by itself: 12277 bytes free on 16 KB.
    for (kb, free) in [(32, "28661"), (64, "60671")] {
        let Some(mut c64) = boot_ted(Machine::C16) else {
            return;
        };
        c64.set_ted_ram(kb);
        assert!(c64.run_until_basic_ready(seconds(&c64, 5.0)), "{kb} KB");
        let lines = ted_screen_lines(&c64);
        assert!(
            lines[1].contains(&format!("{free} BYTES FREE")),
            "{lines:?}"
        );
    }
}

#[test]
fn typed_line_runs_in_basic_3_5() {
    for machine in [Machine::Plus4, Machine::C16] {
        let Some(mut c64) = boot_ted(machine) else {
            return;
        };
        assert!(
            c64.run_until_basic_ready(seconds(&c64, 5.0)),
            "{machine:?} READY."
        );
        assert!(c64.type_long_text(b"PRINT 6*7\r", seconds(&c64, 1.0)));
        assert!(c64.run_until_basic_ready(seconds(&c64, 2.0)));
        let lines = ted_screen_lines(&c64);
        assert!(lines.iter().any(|l| l == " 42"), "{machine:?}: {lines:?}");
        if machine == Machine::C16 {
            assert!(lines[1].contains("12277 BYTES FREE"), "{lines:?}");
        }
    }
}

#[test]
fn basic_program_loads_at_1001_and_runs() {
    let Some(mut c64) = boot_ted(Machine::Plus4) else {
        return;
    };
    assert!(c64.run_until_basic_ready(seconds(&c64, 5.0)));
    // 10 PRINT "HI";2+3
    let prg = c64_toolchain::basic::tokenize("10 PRINT \"HI\";2+3\n");
    let mut bytes = vec![0x01, 0x10];
    bytes.extend(relocate(&prg.prg[2..], 0x0801, 0x1001));
    assert_eq!(
        c64.load_and_launch(&bytes).unwrap(),
        c64_core::Launch::BasicRun
    );
    assert!(c64.run_until_basic_ready(seconds(&c64, 2.0)));
    let lines = ted_screen_lines(&c64);
    assert!(lines.iter().any(|l| l == "HI 5"), "{lines:?}");
}

/// Moves the line links of a tokenized BASIC V2 program to another start.
fn relocate(body: &[u8], from: u16, to: u16) -> Vec<u8> {
    let mut out = body.to_vec();
    let mut at = 0;
    loop {
        let link = u16::from_le_bytes([out[at], out[at + 1]]);
        if link == 0 {
            return out;
        }
        let moved = link - from + to;
        out[at..at + 2].copy_from_slice(&moved.to_le_bytes());
        at = usize::from(link - from);
    }
}

/// A TED test program must give, pixel for pixel, the picture of its
/// `xplus4` capture (`[tests] vice_references`, bin `vice_captures`). The
/// cursor and flashing characters change every 16 frames and the capture is
/// not taken on the same frame as ours: a second picture, 16 frames later,
/// may match instead.
fn check_ted_program(name: &str) {
    let Some(dir) = c64_tests::load_config().tests.vice_references else {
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
    let Some(ka) = c64_tests::kickass() else {
        return;
    };
    let Some(mut c64) = boot_ted(Machine::Plus4) else {
        return;
    };
    let prg = c64_tests::vic_program(&ka, name);
    assert!(c64.run_until_basic_ready(seconds(&c64, 5.0)));
    c64.load_and_launch(&prg).unwrap();
    c64.run_for(seconds(&c64, 2.0));
    let (w, h, rgb) = c64_tests::read_png_rgb(&reference);
    let t = c64.timing();
    assert_eq!(
        (w, h),
        (t.frame_width, t.frame_height),
        "{name}: capture size"
    );
    let mut counts = Vec::new();
    for _ in 0..2 {
        let count = color_differences(c64.mem.frame(), &rgb);
        if count == 0 {
            return;
        }
        counts.push(count);
        c64.run_for(16 * t.cycles_per_frame());
    }
    panic!("{name}: {counts:?} pixels differ from xplus4");
}

/// Pixels whose colour differs from the capture by more than 1 on a
/// channel. Our palette is fitted to xplus4's within 1 (decision 0022);
/// xplus4 gives some colours to several indices, so the indices themselves
/// cannot be found back from the capture.
fn color_differences(frame: &[u8], rgb: &[u8]) -> usize {
    frame
        .iter()
        .zip(rgb.chunks(3))
        .filter(|(i, theirs)| {
            let ours = c64_core::ted::PALETTE[**i as usize & 0x7f];
            ours.iter()
                .zip(theirs.iter())
                .any(|(a, b)| a.abs_diff(*b) > 1)
        })
        .count()
}

macro_rules! ted_tests {
    ($($name:ident),*) => {
        $(#[test]
        fn $name() {
            check_ted_program(stringify!($name));
        })*

        #[test]
        fn every_ted_program_is_tested() {
            let tested = [$(stringify!($name)),*];
            assert_eq!(&tested[..], c64_tests::TED_PROGRAMS);
        }
    };
}

ted_tests!(
    ted_text,
    ted_mc_text,
    ted_ecm,
    ted_bitmap,
    ted_mc_bitmap,
    ted_palette,
    ted_scroll
);

/// The 1541 on the serial bus of the 7501 (decision 0022): a file
/// saved by the KERNAL is listed in the directory and loads back.
#[test]
fn load_and_save_with_the_1541() {
    for machine in [Machine::Plus4, Machine::C16] {
        let Some(mut c64) = c64_tests::boot_ted_with_drive(machine) else {
            return;
        };
        let data: Vec<u8> = (0..300u32).map(|i| (i * 7 + i / 256) as u8).collect();
        let d64 = c64_tests::d64_with_file(b"HELLO", 0x3000, &data);
        let disk = c64_core::drive::Disk::from_d64(&d64).unwrap();
        c64.mem.drive.as_mut().expect("drive").insert(Some(disk));
        assert!(c64.run_until_basic_ready(seconds(&c64, 5.0)));
        // The Plus/4 is at READY. long before the 1541 has started.
        c64.run_for(seconds(&c64, 2.0));
        ted_command(&mut c64, b"LOAD\"HELLO\",8,1", 30.0);
        assert_eq!(
            &c64.mem.ram[0x3000..0x3000 + data.len()],
            &data[..],
            "{machine:?}"
        );
        ted_command(&mut c64, b"SAVE\"COPY\",8", 30.0);
        ted_command(&mut c64, b"DIRECTORY", 30.0);
        let lines = ted_screen_lines(&c64);
        assert!(
            lines.iter().any(|l| l.contains("\"COPY\"")),
            "{machine:?}: {lines:?}"
        );
        assert!(
            lines.iter().any(|l| l.contains("\"HELLO\"")),
            "{machine:?}: {lines:?}"
        );
    }
}

/// The 1551 on the parallel cable (decision 0023): the KERNAL finds it,
/// and a file saved on it is listed and loads back.
#[test]
fn load_and_save_with_the_1551() {
    for machine in [Machine::Plus4, Machine::C16] {
        let Some(mut c64) = c64_tests::boot_ted_with_1551(machine) else {
            return;
        };
        let data: Vec<u8> = (0..300u32).map(|i| (i * 7 + i / 256) as u8).collect();
        let d64 = c64_tests::d64_with_file(b"HELLO", 0x3000, &data);
        let disk = c64_core::drive::Disk::from_d64(&d64).unwrap();
        c64.mem.d1551_mut().expect("1551").insert(Some(disk));
        assert!(c64.run_until_basic_ready(seconds(&c64, 5.0)));
        c64.run_for(seconds(&c64, 2.0));
        ted_command(&mut c64, b"LOAD\"HELLO\",8,1", 30.0);
        assert_eq!(
            &c64.mem.ram[0x3000..0x3000 + data.len()],
            &data[..],
            "{machine:?}\n{}",
            ted_screen_lines(&c64).join("\n")
        );
        ted_command(&mut c64, b"SAVE\"COPY\",8", 30.0);
        ted_command(&mut c64, b"DIRECTORY", 30.0);
        let lines = ted_screen_lines(&c64);
        assert!(
            lines.iter().any(|l| l.contains("\"COPY\"")),
            "{machine:?}: {lines:?}"
        );
        assert!(
            lines.iter().any(|l| l.contains("\"HELLO\"")),
            "{machine:?}: {lines:?}"
        );
    }
}

/// The 1551 idle after the boot, without a disk, as VICE `xplus4
/// -drive8type 1551` shows it: port direction $6F, port $78 (LED off, zone
/// 3, nothing ready), the DOS waiting in its loop at $EABD-$EACF.
#[test]
fn idle_1551_as_in_vice() {
    let Some(mut c64) = c64_tests::boot_ted_with_1551(Machine::Plus4) else {
        return;
    };
    assert!(c64.run_until_basic_ready(seconds(&c64, 5.0)));
    // The DOS switches the motor off about three seconds after its start.
    c64.run_for(seconds(&c64, 5.0));
    let d = c64.mem.d1551().unwrap();
    assert_eq!((d.peek(0), d.peek(1)), (0x6f, 0x78));
    assert!(
        (0xeabd..=0xeacf).contains(&d.cpu().pc),
        "{:04x}",
        d.cpu().pc
    );
}

/// A snapshot taken while the 1551 loads goes on exactly as the machine
/// it was taken from.
#[test]
fn snapshot_during_a_1551_load_goes_on_exactly() {
    let Some(mut c64) = c64_tests::boot_ted_with_1551(Machine::Plus4) else {
        return;
    };
    let data: Vec<u8> = (0..2000u32).map(|i| (i * 13) as u8).collect();
    let d64 = c64_tests::d64_with_file(b"BIG", 0x3000, &data);
    let disk = c64_core::drive::Disk::from_d64(&d64).unwrap();
    c64.mem.d1551_mut().expect("1551").insert(Some(disk));
    assert!(c64.run_until_basic_ready(seconds(&c64, 5.0)));
    c64.run_for(seconds(&c64, 2.0));
    assert!(c64.type_long_text(b"LOAD\"BIG\",8,1\r", seconds(&c64, 5.0)));
    c64.run_for(seconds(&c64, 1.0));
    let saved = c64.save_state();
    let mut other = c64_tests::boot_ted_with_1551(Machine::Plus4).unwrap();
    other.load_state(&saved).unwrap();
    assert_eq!(other.save_state(), saved);
    c64.run_for(seconds(&c64, 3.0));
    other.run_for(seconds(&other, 3.0));
    assert!(
        c64.save_state() == other.save_state(),
        "the two machines differ"
    );
    assert_eq!(&other.mem.ram[0x3000..0x3000 + data.len()], &data[..]);
}

/// Types a BASIC command and runs until BASIC is back at its prompt.
fn ted_command(c64: &mut c64_core::C64, text: &[u8], max_seconds: f64) {
    let mut line = text.to_vec();
    line.push(b'\r');
    assert!(c64.type_long_text(&line, seconds(c64, 5.0)));
    assert!(c64.run_until(seconds(c64, 5.0), false, |c| !c.at_basic_prompt()));
    assert!(
        c64.run_until_basic_ready(seconds(c64, max_seconds)),
        "{}: no READY within {max_seconds} s\n{}",
        String::from_utf8_lossy(text),
        ted_screen_lines(c64).join("\n")
    );
}

/// The 1531 datasette (decision 0022): a BASIC line saved by the
/// KERNAL on a blank tape becomes a TAP version 2 (half-waves) that loads
/// back on another machine. Its waves are those `xplus4` records for the
/// same line (`ted_tape_save.tap`, bin `vice_captures`), which writes one
/// value per full wave: two of our half-waves make one of them.
#[test]
fn tape_saved_and_loaded_back() {
    for machine in [Machine::Plus4, Machine::C16] {
        let Some(mut c64) = boot_ted(machine) else {
            return;
        };
        c64.mem
            .datasette
            .insert(Some(c64_core::tape::Tape::default()));
        assert!(c64.run_until_basic_ready(seconds(&c64, 5.0)));
        assert!(c64.type_long_text(b"10 PRINT\"HI\"\rSAVE\"T\"\r", seconds(&c64, 5.0)));
        c64.run_for(seconds(&c64, 1.0));
        assert!(
            ted_screen_lines(&c64)
                .iter()
                .any(|l| l == "PRESS PLAY & RECORD ON TAPE")
        );
        c64.mem.datasette.play(true);
        ted_until_ready_again(&mut c64, 60.0);
        let tape = c64.mem.datasette.tape().unwrap();
        assert!(tape.half_waves && tape.modified, "{machine:?}");
        let tap = tape.to_tap();
        assert_eq!(&tap[..16], b"C16-TAPE-RAW\x02\x02\x00\x00");
        let program = c64.mem.ram[0x1001..0x100e].to_vec();

        let Some(mut other) = boot_ted(machine) else {
            return;
        };
        let tape = c64_core::tape::Tape::from_tap(&tap).unwrap();
        other.mem.datasette.insert(Some(tape.clone()));
        assert!(other.run_until_basic_ready(seconds(&other, 5.0)));
        assert!(other.type_long_text(b"LOAD\r", seconds(&other, 5.0)));
        other.run_for(seconds(&other, 1.0));
        other.mem.datasette.play(false);
        // A snapshot in the middle of the load (decision 0022).
        other.run_for(seconds(&other, 3.0));
        let snap = other.save_state();
        ted_until_ready_again(&mut other, 60.0);
        let Some(mut third) = boot_ted(machine) else {
            return;
        };
        let warnings = third.load_state(&snap).unwrap();
        assert!(warnings.is_empty(), "{machine:?}: {warnings:?}");
        ted_until_ready_again(&mut third, 60.0);
        assert!(
            third.save_state() == other.save_state(),
            "{machine:?}: the load goes on exactly after a snapshot"
        );
        let lines = ted_screen_lines(&other);
        assert!(
            lines.iter().any(|l| l == "FOUND T"),
            "{machine:?}: {lines:?}"
        );
        assert_eq!(other.mem.ram[0x1001..0x100e], program[..], "{machine:?}");

        if machine == Machine::Plus4 {
            compare_with_xplus4_tape(&tap);
        }
    }
}

/// Runs until a new READY. appears under the last command.
fn ted_until_ready_again(c64: &mut c64_core::C64, max_seconds: f64) {
    let before = ted_screen_lines(c64)
        .iter()
        .filter(|l| *l == "READY.")
        .count();
    let step = seconds(c64, 0.5);
    for _ in 0..(max_seconds * 2.0) as usize {
        c64.run_for(step);
        if ted_screen_lines(c64)
            .iter()
            .filter(|l| *l == "READY.")
            .count()
            > before
        {
            return;
        }
    }
    panic!(
        "no READY. within {max_seconds} s: {:?}",
        ted_screen_lines(c64)
    );
}

/// Values of a TAP file (cycles of its clock, overflows as 24-bit values).
fn tap_values(tap: &[u8]) -> Vec<u32> {
    let mut out = Vec::new();
    let mut i = 20;
    while i < tap.len() {
        let b = tap[i];
        i += 1;
        if b != 0 {
            out.push(u32::from(b) * 8);
        } else if let Some(n) = tap.get(i..i + 3) {
            out.push(u32::from_le_bytes([n[0], n[1], n[2], 0]));
            i += 3;
        }
    }
    out
}

fn compare_with_xplus4_tape(ours: &[u8]) {
    let Some(dir) = c64_tests::load_config().tests.vice_references else {
        eprintln!("SKIPPED: no VICE captures ([tests] vice_references in c64.toml).");
        return;
    };
    let reference = dir.join("ted_tape_save.tap");
    let Ok(theirs) = std::fs::read(&reference) else {
        eprintln!(
            "SKIPPED: {} missing (bin vice_captures).",
            reference.display()
        );
        return;
    };
    let theirs = tap_values(&theirs);
    let halves = tap_values(ours);
    // The first value after the leader of short waves (432 cycles).
    let after_leader = |v: &[u32]| {
        v.iter()
            .skip(8)
            .position(|&x| x.abs_diff(432) > 16)
            .unwrap()
            + 8
    };
    // Our half-waves by pairs, in the phase where they make the same waves.
    let pairs = |phase: usize| -> Vec<u32> {
        halves[phase..]
            .chunks(2)
            .filter(|c| c.len() == 2)
            .map(|c| c[0] + c[1])
            .collect()
    };
    let (a, b) = (pairs(0), pairs(1));
    let waves = if a.iter().filter(|&&x| x > 1000).count() > b.iter().filter(|&&x| x > 1000).count()
    {
        b
    } else {
        a
    };
    let (i, j) = (after_leader(&theirs), after_leader(&waves));
    // Up to two 8-cycle units apart: each recording rounds its own way, and
    // a rounding can move from one wave to the next.
    let n = 2000;
    let differ = theirs[i..i + n]
        .iter()
        .zip(&waves[j..j + n])
        .filter(|(x, y)| x.abs_diff(**y) > 16)
        .count();
    let first = (0..n).find(|&k| theirs[i + k].abs_diff(waves[j + k]) > 16);
    assert_eq!(
        differ,
        0,
        "waves after the leader differ from xplus4's, first at {first:?}: {:?} / {:?}",
        first.map(|k| &theirs[i + k.saturating_sub(3)..i + k + 3]),
        first.map(|k| &waves[j + k.saturating_sub(3)..j + k + 3])
    );
}
