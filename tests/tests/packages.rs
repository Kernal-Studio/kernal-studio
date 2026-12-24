//! Media made from a built program (decision 0028): the cartridge starts by
//! itself, the disk and the tape load through the KERNAL. Skipped without
//! ROMs.

use c64_core::drive::Disk;
use c64_core::tape::Tape;
use c64_core::{Bus, C64, Cartridge, Machine, Timing};
use c64_tests::{
    boot_c64, boot_c64_with_drive, boot_c128, boot_ted, screen_lines, ted_screen_lines,
};
use c64_toolchain::basic::{Dialect, tokenize_for};
use c64_toolchain::package::{Medium, Packaging};

const SECONDS: u64 = Timing::PAL.clock_hz as u64;

fn make(medium: Medium, machine: Machine, prg: &[u8]) -> Vec<u8> {
    let packaging = Packaging {
        title: "My game".into(),
        machine,
        media: vec![medium],
    };
    packaging.make(medium, prg).unwrap()
}

fn basic(text: &str, dialect: Dialect) -> Vec<u8> {
    let program = tokenize_for(text, dialect);
    assert!(program.problems.is_empty(), "{:?}", program.problems);
    program.prg
}

/// `basic`, followed by a pattern up to `end` (excluded).
fn filled(mut prg: Vec<u8>, end: usize) -> Vec<u8> {
    let start = usize::from(u16::from_le_bytes([prg[0], prg[1]]));
    let mut i = 0u32;
    while start + prg.len() - 2 < end {
        prg.push((i * 13 + i / 256) as u8);
        i += 1;
    }
    prg
}

fn command(c64: &mut C64, text: &[u8], max_seconds: u64) {
    let mut line = text.to_vec();
    line.push(b'\r');
    assert!(c64.type_long_text(&line, 5 * SECONDS));
    assert!(c64.run_until(5 * SECONDS, false, |c| !c.at_basic_prompt()));
    assert!(
        c64.run_until_basic_ready(max_seconds * SECONDS),
        "{}\n{}",
        String::from_utf8_lossy(text),
        if c64.mem.machine().has_ted() {
            ted_screen_lines(c64)
        } else {
            screen_lines(c64)
        }
        .join("\n")
    );
}

fn shows(c64: &C64, text: &str) -> bool {
    screen_lines(c64).iter().any(|l| l.trim() == text)
}

const PROGRAM: &str = "10 A=6*7\n20 PRINT \"ANSWER\";A;PEEK(55)+256*PEEK(56)\n";

/// Within a bank and over several.
#[test]
fn cartridge_runs_a_basic_program() {
    for end in [0, 0x2700, 0x2701, 0x9000] {
        let Some(mut c64) = boot_c64() else { return };
        let prg = filled(basic(PROGRAM, Dialect::V2), end);
        let crt = make(Medium::Cartridge, Machine::C64, &prg);
        c64.set_cartridge(Some(Cartridge::from_crt(&crt).unwrap()));
        c64.run_for(6 * SECONDS);
        assert!(
            shows(&c64, "ANSWER 42  40960"),
            "{end:04X} PC {:04X}\n{}",
            c64.cpu.pc,
            screen_lines(&c64).join("\n")
        );
        assert!(c64.at_basic_prompt());
        let code = &prg[2..];
        assert!(
            c64.mem.ram[0x0801..0x0801 + code.len()] == code[..],
            "{end:04X}"
        );
        // The cartridge is out of the way: RAM again at $8000.
        c64.mem.ram[0x8004] = 0x5a;
        assert_eq!(c64.mem.peek(0x8004), 0x5a);
        // The program can be listed and run again.
        command(&mut c64, b"RUN", 5);
    }
}

/// Machine code behind a SYS line, up to the end of memory, with the RAM
/// under the ROMs and the I/O area.
#[test]
fn cartridge_fills_the_memory() {
    for end in [0xa123, 0xd800, 0x10000] {
        let Some(mut c64) = boot_c64() else { return };
        let mut prg = basic("10 SYS 2064\n", Dialect::V2);
        prg.resize(2 + 0x0810 - 0x0801, 0);
        // LDA #5 ; STA $D020 ; RTS
        prg.extend([0xa9, 5, 0x8d, 0x20, 0xd0, 0x60]);
        let prg = filled(prg, end);
        let crt = make(Medium::Cartridge, Machine::C64, &prg);
        c64.set_cartridge(Some(Cartridge::from_crt(&crt).unwrap()));
        c64.run_for(6 * SECONDS);
        assert_eq!(c64.mem.peek(0xd020) & 15, 5, "{end:04X}");
        assert!(c64.at_basic_prompt());
        assert!(c64.mem.ram[0x0801..end] == prg[2..], "{end:04X}");
    }
}

/// A program without BASIC line starts at its load address.
#[test]
fn cartridge_starts_machine_code() {
    let Some(mut c64) = boot_c64() else { return };
    // LDA #5 ; STA $D020 ; RTS at $C0FE, over two pages.
    let prg = [0xfe, 0xc0, 0xa9, 5, 0x8d, 0x20, 0xd0, 0x60];
    let crt = make(Medium::Cartridge, Machine::C64, &prg);
    c64.set_cartridge(Some(Cartridge::from_crt(&crt).unwrap()));
    assert!(c64.run_until_basic_ready(5 * SECONDS));
    assert_eq!(c64.mem.peek(0xd020) & 15, 5);
}

#[test]
fn disk_loads_and_runs() {
    let Some(mut c64) = boot_c64_with_drive() else {
        return;
    };
    let prg = filled(basic(PROGRAM, Dialect::V2), 0x5000);
    let disk = Disk::from_image(&make(Medium::Disk, Machine::C64, &prg)).unwrap();
    c64.mem.drive.as_mut().unwrap().insert(Some(disk));
    assert!(c64.run_until_basic_ready(5 * SECONDS));
    command(&mut c64, b"LOAD\"*\",8,1", 120);
    assert!(c64.mem.ram[0x0801..0x5000] == prg[2..]);
    command(&mut c64, b"RUN", 5);
    assert!(shows(&c64, "ANSWER 42  40960"));
}

#[test]
fn tape_loads_and_runs() {
    let Some(mut c64) = boot_c64() else { return };
    assert!(c64.run_until_basic_ready(5 * SECONDS));
    let prg = filled(basic(PROGRAM, Dialect::V2), 0x0a00);
    let tape = Tape::from_tap(&make(Medium::Tape, Machine::C64, &prg)).unwrap();
    c64.mem.datasette.insert(Some(tape));
    c64.mem.datasette.play(false);
    command(&mut c64, b"LOAD", 120);
    assert!(shows(&c64, "FOUND MY GAME"));
    command(&mut c64, b"RUN", 5);
    assert!(shows(&c64, "ANSWER 42  40960"));
}

#[test]
fn tape_loads_on_a_c128() {
    let Some(mut c128) = boot_c128() else { return };
    assert!(c128.run_until_basic_ready(10 * SECONDS));
    let prg = basic("10 PRINT \"HELLO\";6*7\n", Dialect::V7);
    let tape = Tape::from_tap(&make(Medium::Tape, Machine::C128, &prg)).unwrap();
    c128.mem.datasette.insert(Some(tape));
    c128.mem.datasette.play(false);
    command(&mut c128, b"LOAD", 120);
    command(&mut c128, b"RUN", 5);
    assert!(
        shows(&c128, "HELLO 42"),
        "{}",
        screen_lines(&c128).join("\n")
    );
}

#[test]
fn tape_loads_on_a_plus4() {
    let Some(mut plus4) = boot_ted(Machine::Plus4) else {
        return;
    };
    assert!(plus4.run_until_basic_ready(20 * SECONDS));
    let prg = basic("10 PRINT \"HELLO\";6*7\n", Dialect::V35);
    let tape = Tape::from_tap(&make(Medium::Tape, Machine::Plus4, &prg)).unwrap();
    plus4.mem.datasette.insert(Some(tape));
    plus4.mem.datasette.play(false);
    command(&mut plus4, b"LOAD", 240);
    command(&mut plus4, b"RUN", 10);
    let lines = ted_screen_lines(&plus4);
    assert!(
        lines.iter().any(|l| l.trim() == "HELLO 42"),
        "{}",
        lines.join("\n")
    );
}

/// Writes the three media of a program in `target/packages/`, to try them in
/// VICE: `cargo test -p c64-tests --test packages -- --ignored`.
#[test]
#[ignore = "writes files to try by hand"]
fn write_media_for_vice() {
    let dir = c64_tests::workspace_root().join("target/packages");
    std::fs::create_dir_all(&dir).unwrap();
    let prg = filled(basic(PROGRAM, Dialect::V2), 0x5000);
    for medium in Medium::ALL {
        let file = dir.join("game").with_extension(medium.extension());
        std::fs::write(file, make(medium, Machine::C64, &prg)).unwrap();
    }
    std::fs::write(dir.join("game.prg"), prg).unwrap();
    let prg = basic("10 PRINT \"HELLO\";6*7\n", Dialect::V35);
    let tap = make(Medium::Tape, Machine::Plus4, &prg);
    std::fs::write(dir.join("plus4.tap"), tap).unwrap();
}
