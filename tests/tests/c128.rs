//! C128 mode (decision 0021): boot, BASIC 7.0, MMU, VDC. Needs the C128
//! ROMs in c64.toml, otherwise SKIPPED.

use c64_tests::{boot_c128, screen_lines};

#[test]
fn boots_to_basic_7() {
    let Some(mut c128) = boot_c128() else { return };
    c128.run_for(c128.timing().seconds(3));
    let lines = screen_lines(&c128);
    assert!(lines.iter().any(|l| l.contains("BASIC V7.0")), "{lines:#?}");
    assert!(lines.iter().any(|l| l == "READY."), "{lines:#?}");
    let dir = c64_tests::workspace_root().join("target/c128-screens");
    std::fs::create_dir_all(&dir).unwrap();
    c64_tests::write_png(&c128, &dir.join("boot.png"));
}

/// A tokenized BASIC line at $1C01: `10 PRINT "HELLO C128"`.
fn hello_prg() -> Vec<u8> {
    let mut line = vec![10, 0, 0x99];
    line.extend_from_slice(b"\"HELLO C128\"");
    line.push(0);
    let next = 0x1c01 + 2 + line.len() as u16;
    let mut prg = vec![0x01, 0x1c];
    prg.extend_from_slice(&next.to_le_bytes());
    prg.extend(line);
    prg.extend([0, 0]);
    prg
}

#[test]
fn runs_a_basic_program() {
    let Some(mut c128) = boot_c128() else { return };
    assert!(c128.run_until_basic_ready(c128.timing().seconds(5)));
    let launch = c128.load_and_launch(&hello_prg()).unwrap();
    assert_eq!(launch, c64_core::Launch::BasicRun);
    c128.run_for(c128.timing().seconds(1));
    let lines = screen_lines(&c128);
    assert!(lines.iter().any(|l| l == "HELLO C128"), "{lines:#?}");
    assert!(
        c128.run_until_basic_ready(c128.timing().seconds(1)),
        "back at READY."
    );
}

/// Bytes of line 10 as BASIC 7.0 tokenizes `text` (typed at the prompt).
fn rom_tokens(c128: &mut c64_core::C64, text: &str) -> Vec<u8> {
    assert!(c128.run_until_basic_ready(c128.timing().seconds(5)));
    c128.type_long_text(b"NEW\r", c128.timing().seconds(1));
    assert!(c128.run_until_basic_ready(c128.timing().seconds(5)));
    let mut typed = format!("10 {text}").into_bytes();
    typed.push(b'\r');
    assert!(c128.type_long_text(&typed, c128.timing().seconds(5)));
    assert!(c128.run_until_basic_ready(c128.timing().seconds(5)));
    let ram = &c128.mem.ram;
    let end = (0x1c05..0x1d00).find(|&i| ram[i] == 0).unwrap();
    ram[0x1c05..end].to_vec()
}

/// Every BASIC 7.0 keyword, and lines where the search order matters.
const V7_LINES: &[&str] = &[
    "RGR(0)",
    "RCLR(0)",
    "JOY(1)",
    "RDOT(0)",
    "DEC(\"A\")",
    "HEX$(1)",
    "ERR$(1)",
    "INSTR(A$,B$)",
    "IF A THEN 1:ELSE 2",
    "RESUME",
    "TRAP 10",
    "TRON",
    "TROFF",
    "SOUND1,2,3",
    "VOL 8",
    "AUTO 10",
    "PUDEF\" \"",
    "GRAPHIC 1",
    "PAINT 1,2,3",
    "CHAR 1,2,3",
    "BOX 1,2,3",
    "CIRCLE 1",
    "GSHAPE A$",
    "SSHAPE A$,1,2",
    "DRAW 1,2",
    "LOCATE 1,2",
    "COLOR 0,1",
    "SCNCLR",
    "SCALE 1",
    "HELP",
    "DO:LOOP",
    "EXIT",
    "DIRECTORY",
    "DSAVE\"A\"",
    "DLOAD\"A\"",
    "HEADER\"A\"",
    "SCRATCH\"A\"",
    "COLLECT",
    "COPY\"A\"TO\"B\"",
    "RENAME\"A\"TO\"B\"",
    "BACKUP D0 TO D1",
    "DELETE 10",
    "RENUMBER",
    "KEY 1,\"A\"",
    "MONITOR",
    "PRINT USING\"#\";1",
    "DO UNTIL A:LOOP WHILE B",
    "X=POT(1)+BUMP(1)+PEN(1)",
    "X=RSPPOS(1,2)+RSPRITE(1,2)+RSPCOLOR(1)",
    "X=XOR(1,2)+RWINDOW(1)+POINTER(A)",
    "BANK 15",
    "FILTER 1",
    "PLAY\"A\"",
    "TEMPO 8",
    "MOVSPR 1,2,3",
    "SPRITE 1",
    "SPRCOLOR 1",
    "RREG A",
    "ENVELOPE 1",
    "SLEEP 1",
    "CATALOG",
    "DOPEN#1,\"A\"",
    "APPEND#1,\"A\"",
    "DCLOSE",
    "BSAVE\"A\"",
    "BLOAD\"A\"",
    "RECORD#1,1",
    "CONCAT\"A\"TO\"B\"",
    "DVERIFY\"A\"",
    "DCLEAR",
    "SPRSAV 1,A$",
    "COLLISION 1",
    "BEGIN:BEND",
    "WINDOW 1,2,3,4",
    "BOOT",
    "WIDTH 2",
    "SPRDEF",
    "QUIT",
    "STASH 1,2,3,4",
    "FETCH 1,2,3,4",
    "SWAP 1,2,3,4",
    "OFF",
    "FAST:SLOW",
    "GO TO 10",
    "GOTO10",
    "ONX GOSUB1",
    "DEF FNA(X)=X",
    "REM DO LOOP",
    "DATA DO,LOOP",
    "PRINT\"DOPEN\"",
    "A=1:B=2",
    "X=ABS(-1)",
    "PRINT {}π",
];

#[test]
fn basic_7_tokenized_like_the_rom() {
    let Some(mut c128) = boot_c128() else { return };
    for text in V7_LINES {
        let text = text.replace("{}", "");
        let rom = rom_tokens(&mut c128, &text.replace('π', "~"));
        let ours = c64_toolchain::basic::tokenize_for(
            &format!("10 {text}"),
            c64_toolchain::basic::Dialect::V7,
        )
        .prg;
        assert_eq!(&ours[6..ours.len() - 3], &rom[..], "{text}");
    }
}

#[test]
fn snapshot_of_a_c128_goes_on_exactly() {
    let Some(mut a) = boot_c128() else { return };
    a.run_for(a.timing().seconds(2));
    let saved = a.save_state();
    // Another machine, a C64 at first: the snapshot makes it a C128.
    let mut b = c64_tests::boot_c64().unwrap();
    b.set_roms(a.mem.roms().clone());
    let warnings = b.load_state(&saved).unwrap();
    assert!(warnings.iter().any(|w| w.contains("C128")), "{warnings:?}");
    assert_eq!(b.mem.machine(), c64_core::Machine::C128);
    a.run_for(a.timing().seconds(1));
    b.run_for(b.timing().seconds(1));
    assert_eq!(a.save_state(), b.save_state());
}

#[test]
fn keypad_keys_type_on_a_c128() {
    let Some(mut c128) = boot_c128() else { return };
    assert!(c128.run_until_basic_ready(c128.timing().seconds(5)));
    for key in [
        c64_core::keyboard::C64Key::Keypad7,
        c64_core::keyboard::C64Key::KeypadPlus,
        c64_core::keyboard::C64Key::Keypad1,
    ] {
        c128.mem.keyboard.set_held(&[key], None);
        c128.run_for(c128.timing().seconds(1) / 10);
        c128.mem.keyboard.set_held(&[], None);
        c128.run_for(c128.timing().seconds(1) / 10);
    }
    let lines = screen_lines(&c128);
    assert!(lines.iter().any(|l| l == "7+1"), "{lines:#?}");
}

#[test]
fn locking_keys_are_read() {
    let Some(mut c128) = boot_c128() else { return };
    // 40/80 DISPLAY down at reset: the editor starts on the 80-column screen.
    c128.mem.keyboard.display_80 = true;
    c128.reset();
    assert!(c128.run_until_basic_ready(c128.timing().seconds(5)));
    let text = vdc_text(&c128);
    assert!(text.contains("READY."), "{text}");
    // CAPS LOCK down: processor port bit 6 at 0.
    c128.mem.keyboard.caps_lock = true;
    assert!(c128.type_long_text(b"PRINT PEEK(1)AND64\r", c128.timing().seconds(5)));
    c128.run_for(c128.timing().seconds(1));
    let text = vdc_text(&c128);
    assert!(text.contains("\n 0 "), "{text}");
}

/// The 80 × 25 screen codes of the VDC, as text.
fn vdc_text(c128: &c64_core::C64) -> String {
    let vdc = &c128.mem.c128.as_ref().unwrap().vdc;
    vdc.ram[..2000]
        .chunks(80)
        .map(|row| {
            row.iter()
                .map(|&c| c64_debug::screen_code_to_char(c).0)
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn prints_on_the_80_column_screen() {
    use c64_core::keyboard::C64Key;
    let Some(mut c128) = boot_c128() else { return };
    assert!(c128.run_until_basic_ready(c128.timing().seconds(5)));
    // ESC then X: the editor moves to the other screen.
    for key in [C64Key::Escape, C64Key::X] {
        c128.mem.keyboard.set_held(&[key], None);
        c128.run_for(c128.timing().seconds(1) / 10);
        c128.mem.keyboard.set_held(&[], None);
        c128.run_for(c128.timing().seconds(1) / 10);
    }
    assert!(c128.type_long_text(b"PRINT 6*7\r", c128.timing().seconds(5)));
    c128.run_for(c128.timing().seconds(1));
    let vdc = &c128.mem.c128.as_ref().unwrap().vdc;
    // The screen codes of the VDC hold the result, not the 40-column screen.
    let text: String = vdc.ram[..2000]
        .chunks(80)
        .map(|row| {
            row.iter()
                .map(|&c| c64_debug::screen_code_to_char(c).0)
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains(" 42"), "{text}");
    let frame = vdc.render(0);
    let rgb: Vec<u8> = frame
        .pixels
        .iter()
        .flat_map(|&i| c64_core::vdc::RGBI[usize::from(i)])
        .collect();
    let dir = c64_tests::workspace_root().join("target/c128-screens");
    std::fs::create_dir_all(&dir).unwrap();
    let file = std::fs::File::create(dir.join("vdc.png")).unwrap();
    let mut enc = png::Encoder::new(file, frame.width as u32, frame.height as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.write_header()
        .and_then(|mut w| w.write_image_data(&rgb))
        .unwrap();
}

/// 1 MHz cycles from RUN to READY. of a BASIC 7.0 program.
fn run_time(text: &str) -> u64 {
    let mut c128 = boot_c128().unwrap();
    assert!(c128.run_until_basic_ready(c128.timing().seconds(5)));
    let program = c64_toolchain::basic::tokenize_for(text, c64_toolchain::basic::Dialect::V7);
    assert!(program.is_valid(), "{:?}", program.problems);
    c128.load_and_launch(&program.prg).unwrap();
    let start = c128.cpu.cycles;
    // Leave the prompt first, then wait for it again.
    c128.run_for(c128.timing().seconds(1) / 10);
    assert!(c128.run_until_basic_ready(c128.timing().seconds(30)));
    c128.cpu.cycles - start
}

#[test]
fn fast_mode_runs_at_2_mhz() {
    if boot_c128().is_none() {
        return;
    }
    let slow = run_time("10 FOR I=1 TO 3000:NEXT\n");
    let fast = run_time("10 FAST:FOR I=1 TO 3000:NEXT:SLOW\n");
    let ratio = slow as f64 / fast as f64;
    eprintln!("slow {slow}, fast {fast}, ratio {ratio:.2}");
    assert!((1.7..2.3).contains(&ratio), "ratio {ratio:.2}");
}

/// Boot of the C128 compared with x128 instruction by instruction
/// (registers, port, elapsed time). Needs `[tests] vice` (x64sc, x128 next
/// to it) in c64.toml. Ignored: the first 607 instructions are the same,
/// then x128 holds the 8502 on a badline every 8 lines from line 48 while
/// $D011 reads $00 on both sides: a state x128 keeps after the Z80 boot,
/// against the documented bad line rule (decision 0021).
/// `C128_TRACE_ALL=1` writes both traces of 20,000 instructions to
/// target/traces/x128.txt and ours128.txt.
#[test]
#[ignore]
fn boot_matches_x128() {
    let Some(vice) = c64_tests::load_config().tests.vice else {
        eprintln!("SKIPPED: no VICE ([tests] vice in c64.toml).");
        return;
    };
    if boot_c128().is_none() {
        return;
    }
    let mut s = c64_tests::trace::Session::start_c128(&vice).unwrap_or_else(|e| panic!("{e}"));
    if std::env::var("C128_TRACE_ALL").is_ok() {
        let r = s.compare_all(20_000, 2, true).unwrap();
        let t = c64_tests::workspace_root().join("target/traces");
        std::fs::write(t.join("x128.txt"), r.vice_trace.join("\n")).unwrap();
        std::fs::write(t.join("ours128.txt"), r.our_trace.join("\n")).unwrap();
        eprintln!("{} divergences", r.divergences);
        return;
    }
    let report = s.compare(2_000_000, 12, false).unwrap();
    eprintln!("{} instructions compared", report.instructions);
    if let Some(d) = report.divergence {
        panic!("{d}");
    }
}

const SYNTAX: u8 = 0x0b;
const UNDEFINED_STATEMENT: u8 = 0x11;
const TYPE_MISMATCH: u8 = 0x16;

/// Errors found by our check of a BASIC 7.0 text, and the error of the ROM
/// when it runs it from the `READY.` state `ready` (decision 0021).
fn compare_v7(c128: &mut c64_core::C64, ready: &[u8], text: &str) -> (Vec<String>, Option<u8>) {
    use c64_toolchain::basic::{Dialect, tokenize_for};
    let program = tokenize_for(text, Dialect::V7);
    let errors = program
        .problems
        .iter()
        .filter(|p| p.severity == c64_toolchain::Severity::Error)
        .map(|p| format!("{}:{} {}", p.line, p.column, p.message))
        .collect();
    c128.load_state(ready).unwrap();
    c128.load_and_launch(&program.prg).unwrap();
    // BASIC 7.0 goes through the IERROR vector ($0300) with the error in X.
    let ierror = u16::from_le_bytes([c128.mem.ram[0x300], c128.mem.ram[0x301]]);
    let rom = *c128.rom();
    let mut error = None;
    let mut waiting = false;
    let second = c128.timing().seconds(1);
    c128.run_until(second, true, |c| {
        if c.cpu.pc == ierror && c.cpu.x < 0x80 {
            error = Some(c.cpu.x);
        }
        waiting = (rom.wait_key.0..=rom.wait_key.1).contains(&c.cpu.pc)
            && c.mem.ram[usize::from(rom.keyboard_count)] == 0;
        error.is_some() || waiting
    });
    (errors, error)
}

fn c128_at_ready() -> Option<(c64_core::C64, Vec<u8>)> {
    let mut c128 = boot_c128()?;
    assert!(c128.run_until_basic_ready(c128.timing().seconds(5)));
    let ready = c128.save_state();
    Some((c128, ready))
}

/// Lines BASIC 7.0 accepts.
const VALID_V7: &[&str] = &[
    "DO:EXIT:LOOP",
    "DO WHILE 0:LOOP",
    "DO UNTIL 1:LOOP",
    "IF 0 THEN PRINT 1:ELSE PRINT 2",
    "IF 0 THEN 60:ELSE 50",
    "IF 1 THEN BEGIN:PRINT:BEND",
    "PRINT DEC(\"FF\")+XOR(1,2)+JOY(1)+RGR(0)",
    "A$=HEX$(10)+ERR$(1)",
    "PRINT INSTR(\"AB\",\"B\")",
    "PRINT USING \"##\";5",
    "RESTORE 50",
    "RESTORE",
    "TRAP 50:PRINT",
    "VOL 5:TEMPO 8",
    "A$=\"AB\":MID$(A$,1,1)=\"X\"",
    "FAST:SLOW",
    "X=RWINDOW(2)+POT(1)+BUMP(1)+RSPPOS(1,0)+RSPRITE(1,0)+RSPCOLOR(1)+RCLR(0)+RDOT(0)",
    "COLOR 0,1",
    "GO TO 50",
    "PRINT FRE(1)",
];

/// Lines BASIC 7.0 refuses with an error our check finds.
const INVALID_V7: &[&str] = &[
    "PRINT HEX$(1)+1",
    "A=ERR$(1)",
    "RESTORE 99",
    "IF 0 THEN 50:ELSE 99",
    "IF 0 THEN 50:ELSE PRONT",
    "GO65",
    "USING",
    "UNTIL 1",
    "RGR(0)",
    "PRINT RGR",
    "PRINT DEC(1",
    "PRINT(1",
    "GOTO 99",
    "POKE 70000,1",
    "TI=5",
    "SCORE=5",
    "A$=\"AB\":MID$(A$,1)=5",
    "MID$(A,1)=\"X\"",
    "MID$(A$)=\"X\"",
];

#[test]
fn basic_7_checked_like_the_rom() {
    let Some((mut c128, ready)) = c128_at_ready() else {
        return;
    };
    let mut failures = Vec::new();
    let cases = VALID_V7
        .iter()
        .map(|l| (l, true))
        .chain(INVALID_V7.iter().map(|l| (l, false)));
    for (line, valid) in cases {
        let text = format!("10 {line}\n50 END\n60 RETURN\n");
        let (ours, rom) = compare_v7(&mut c128, &ready, &text);
        if ours.is_empty() != valid || rom.is_none() != valid {
            failures.push(format!("{line}: ours {ours:?}, ROM {rom:02x?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Random BASIC V2 statements run by BASIC 7.0: what we refuse, the ROM
/// refuses; its syntax and type errors are all found.
#[test]
fn random_lines_checked_like_the_c128_rom() {
    let Some((mut c128, ready)) = c128_at_ready() else {
        return;
    };
    #[rustfmt::skip]
    const WORDS: &[&str] = &[
        "A", "B$", "C%", "D(1)", "E$(1)", "1", "2.5", "\"X\"", "(", ")", ",", ";", "+", "-", "*",
        "^", "=", "<", ">", "AND", "OR", "NOT", "PEEK(", "CHR$(", "LEN(", "LEFT$(", "MID$(", "STR$(",
        "SIN(", "TO", "STEP", "THEN", "TAB(", "50", "GOTO", "\u{3c0}", "FRE(", "ASC(", "FNA(",
        "HEX$(", "DEC(", "XOR(",
    ];
    #[rustfmt::skip]
    const STARTS: &[&str] = &[
        "PRINT", "PRINT", "PRINT", "A=", "A$=", "B%=", "A(1)=", "FORI=1TO", "FOR", "POKE1024,",
        "ON1GOTO", "READ", "DIM", "LET", "IF1THEN", "NEXT", "WAIT1,", "OPEN1,3,", "GOSUB",
        "IF0THEN50:ELSE",
    ];
    let mut seed = 0x2042_u32;
    let mut random = |n: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as usize % n
    };
    let mut failures = Vec::new();
    let mut accepted = 0;
    for _ in 0..3000 {
        let mut line = STARTS[random(STARTS.len())].to_owned();
        for _ in 0..random(7) {
            line.push_str(WORDS[random(WORDS.len())]);
        }
        let text = format!("5 DEFFNA(X)=X\n10 {line}\n50 END\n60 DATA1,2,3,4\n");
        let (ours, rom) = compare_v7(&mut c128, &ready, &text);
        let found = !ours.is_empty();
        let must = matches!(rom, Some(SYNTAX | TYPE_MISMATCH | UNDEFINED_STATEMENT));
        // The arguments of the functions of BASIC 7.0 are not checked.
        let unchecked = ["HEX$(", "DEC(", "XOR("].iter().any(|f| line.contains(f));
        if (found && rom.is_none()) || (must && !found && !unchecked) {
            failures.push(format!("{line}: ours {ours:?}, ROM {rom:02x?}"));
        }
        accepted += usize::from(!found);
    }
    assert!(accepted > 150, "only {accepted} valid lines");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
