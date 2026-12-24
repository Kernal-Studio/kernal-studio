//! BASIC 3.5 of the C16 and Plus/4 (decision 0027): our tokenizer
//! and our check against the Plus/4 ROM. Needs the Plus/4 ROMs in c64.toml.

use c64_core::Machine;
use c64_tests::boot_ted;
use c64_toolchain::basic::{Dialect, tokenize_for};

fn seconds(c64: &c64_core::C64, s: f64) -> u64 {
    (s * f64::from(c64.timing().clock_hz)) as u64
}

/// Bytes of line 10 as BASIC 3.5 tokenizes `text` (typed at the prompt).
fn rom_tokens(plus4: &mut c64_core::C64, text: &str) -> Vec<u8> {
    assert!(plus4.run_until_basic_ready(seconds(plus4, 5.0)));
    plus4.type_long_text(b"NEW\r", seconds(plus4, 1.0));
    assert!(plus4.run_until_basic_ready(seconds(plus4, 5.0)));
    let mut typed = format!("10 {text}").into_bytes();
    typed.push(b'\r');
    assert!(plus4.type_long_text(&typed, seconds(plus4, 5.0)));
    assert!(plus4.run_until_basic_ready(seconds(plus4, 5.0)));
    let ram = &plus4.mem.ram;
    let end = (0x1005..0x1100).find(|&i| ram[i] == 0).unwrap();
    ram[0x1005..end].to_vec()
}

/// Every BASIC 3.5 keyword, and lines where the search order matters.
const LINES: &[&str] = &[
    "X=RGR(0)+RCLR(0)+RLUM(1)+JOY(1)+RDOT(0)",
    "X=DEC(\"A\")+INSTR(A$,B$)",
    "A$=HEX$(1)+ERR$(1)",
    "IF A THEN 1:ELSE 2",
    "RESUME",
    "TRAP 10",
    "TRON:TROFF",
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
    "GETKEY A$",
    // Words of BASIC 7.0 only: names, or a one-byte keyword they start with.
    "DOPEN=1:BANK=2:FAST=3",
    "GO TO 10",
    "GOTO10",
    "ONX GOSUB1",
    "DEF FNA(X)=X",
    "REM DO LOOP",
    "DATA DO,LOOP",
    "PRINT\"DO\"",
    "X=ABS(-1)",
];

#[test]
fn basic_3_5_tokenized_like_the_rom() {
    let Some(mut plus4) = boot_ted(Machine::Plus4) else {
        return;
    };
    let mut failures = Vec::new();
    for text in LINES {
        let rom = rom_tokens(&mut plus4, text);
        let ours = tokenize_for(&format!("10 {text}"), Dialect::V35).prg;
        if ours[6..ours.len() - 3] != rom[..] {
            failures.push(format!(
                "{text}\n  ours {:02x?}\n  ROM  {rom:02x?}",
                &ours[6..ours.len() - 3]
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Errors found by our check of a BASIC 3.5 text, and the error of the ROM
/// when it runs it (the IERROR vector at $0300 gets the error in X).
fn compare(plus4: &mut c64_core::C64, text: &str) -> (Vec<String>, Option<u8>) {
    let program = tokenize_for(text, Dialect::V35);
    let errors = program
        .problems
        .iter()
        .filter(|p| p.severity == c64_toolchain::Severity::Error)
        .map(|p| format!("{}:{} {}", p.line, p.column, p.message))
        .collect();
    assert!(plus4.run_until_basic_ready(seconds(plus4, 5.0)));
    // A clear screen, so that RUN is typed on an empty line (the state of
    // a TED machine cannot be saved to start again from it).
    assert!(plus4.type_long_text(&[0x93], seconds(plus4, 1.0)));
    plus4.run_for(seconds(plus4, 0.1));
    plus4.load_and_launch(&program.prg).unwrap();
    let ierror = u16::from_le_bytes([plus4.mem.ram[0x300], plus4.mem.ram[0x301]]);
    let mut error = None;
    let max = seconds(plus4, 1.0);
    // Until an error, or READY. again once the prompt was left.
    let mut left = false;
    plus4.run_until(max, true, |c| {
        if c.cpu.pc == ierror && c.cpu.x < 0x80 {
            error = Some(c.cpu.x);
        }
        let prompt = c.at_basic_prompt();
        left |= !prompt;
        error.is_some() || (left && prompt)
    });
    if error.is_some() || !plus4.at_basic_prompt() {
        // Some errors leave BASIC 3.5 in a state where even a RUN typed
        // afterwards fails (after `IF 0 THEN 50:ELSE TAB(TO`, every line
        // gives a syntax error), and a program may still run (`WAIT`):
        // start again from a reset.
        plus4.reset();
    }
    (errors, error)
}

/// Lines BASIC 3.5 accepts.
const VALID: &[&str] = &[
    "DO:EXIT:LOOP",
    "DO WHILE 0:LOOP",
    "DO UNTIL 1:LOOP",
    "IF 0 THEN PRINT 1:ELSE PRINT 2",
    "IF 0 THEN 60:ELSE 50",
    "PRINT DEC(\"FF\")+JOY(1)+RGR(0)+RLUM(1)+RCLR(1)",
    "A$=HEX$(10)+ERR$(1)",
    "PRINT INSTR(\"AB\",\"B\")",
    "PRINT USING \"##\";5",
    "RESTORE 50",
    "RESTORE",
    "TRAP 50:PRINT",
    "VOL 5",
    "COLOR 0,1",
    "GO TO 50",
    "PRINT FRE(1)",
    "A$=\"AB\":MID$(A$,1,1)=\"X\"",
];

/// Lines BASIC 3.5 refuses with an error our check finds.
const INVALID: &[&str] = &[
    "PRINT HEX$(1)+1",
    "A=ERR$(1)",
    "RESTORE 99",
    "IF 0 THEN 50:ELSE 99",
    "IF 0 THEN 50:ELSE PRONT",
    "GO64",
    "USING",
    "UNTIL 1",
    "RGR(0)",
    "PRINT RGR",
    "PRINT DEC(1",
    "GOTO 99",
    "POKE 70000,1",
    "TI=5",
    "A$=\"AB\":MID$(A$,1)=5",
    "MID$(A,1)=\"X\"",
    "MID$(A$)=\"X\"",
];

#[test]
fn basic_3_5_checked_like_the_rom() {
    let Some(mut plus4) = boot_ted(Machine::Plus4) else {
        return;
    };
    let mut failures = Vec::new();
    let cases = VALID
        .iter()
        .map(|l| (l, true))
        .chain(INVALID.iter().map(|l| (l, false)));
    for (line, valid) in cases {
        let text = format!("10 {line}\n50 END\n60 RETURN\n");
        let (ours, rom) = compare(&mut plus4, &text);
        if ours.is_empty() != valid || rom.is_none() != valid {
            failures.push(format!("{line}: ours {ours:?}, ROM {rom:02x?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

const SYNTAX: u8 = 0x0b;
const UNDEFINED_STATEMENT: u8 = 0x11;
const TYPE_MISMATCH: u8 = 0x16;

/// Random statements run by BASIC 3.5: what we refuse, the ROM refuses; its
/// syntax and type errors are all found.
#[test]
fn random_lines_checked_like_the_plus4_rom() {
    let Some(mut plus4) = boot_ted(Machine::Plus4) else {
        return;
    };
    #[rustfmt::skip]
    const WORDS: &[&str] = &[
        "A", "B$", "C%", "D(1)", "E$(1)", "1", "2.5", "\"X\"", "(", ")", ",", ";", "+", "-", "*",
        "^", "=", "<", ">", "AND", "OR", "NOT", "PEEK(", "CHR$(", "LEN(", "LEFT$(", "MID$(", "STR$(",
        "SIN(", "TO", "STEP", "THEN", "TAB(", "50", "GOTO", "\u{3c0}", "FRE(", "ASC(", "FNA(",
        "HEX$(", "DEC(", "RLUM(",
    ];
    #[rustfmt::skip]
    const STARTS: &[&str] = &[
        "PRINT", "PRINT", "PRINT", "A=", "A$=", "B%=", "A(1)=", "FORI=1TO", "FOR", "POKE4096,",
        "ON1GOTO", "READ", "DIM", "LET", "IF1THEN", "NEXT", "WAIT1,", "OPEN1,3,", "GOSUB",
        "IF0THEN50:ELSE",
    ];
    let mut seed = 0x3542_u32;
    let mut random = |n: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as usize % n
    };
    let mut failures = Vec::new();
    let mut accepted = 0;
    for _ in 0..2000 {
        let mut line = STARTS[random(STARTS.len())].to_owned();
        for _ in 0..random(7) {
            line.push_str(WORDS[random(WORDS.len())]);
        }
        let text = format!("5 DEFFNA(X)=X\n10 {line}\n50 END\n60 DATA1,2,3,4\n");
        let (ours, rom) = compare(&mut plus4, &text);
        let found = !ours.is_empty();
        let must = matches!(rom, Some(SYNTAX | TYPE_MISMATCH | UNDEFINED_STATEMENT));
        // The arguments of the functions BASIC 3.5 adds are not checked.
        let unchecked = ["HEX$(", "DEC(", "RLUM("].iter().any(|f| line.contains(f));
        if (found && rom.is_none()) || (must && !found && !unchecked) {
            failures.push(format!("{line}: ours {ours:?}, ROM {rom:02x?}"));
        }
        accepted += usize::from(!found);
    }
    assert!(accepted > 100, "only {accepted} valid lines");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The keywords of the `plus4` documentation pack have the tokens of our
/// tokenizer, in both languages (sources in the sibling `docs` folder;
/// skipped without it).
#[test]
fn documented_keywords_have_our_tokens() {
    #[derive(serde::Deserialize)]
    struct Keywords {
        language: String,
        keyword: Vec<Keyword>,
    }
    #[derive(serde::Deserialize)]
    struct Keyword {
        name: String,
        token: u8,
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/manuals/plus4");
    if !dir.is_dir() {
        println!("SKIPPED: no {}", dir.display());
        return;
    }
    for lang in ["en", "fr"] {
        let text = std::fs::read_to_string(dir.join(lang).join("keywords.toml")).unwrap();
        let k: Keywords = toml::from_str(&text).unwrap();
        assert_eq!(k.language, "basic-3.5");
        assert_eq!(k.keyword.len(), 50, "{lang}");
        for kw in &k.keyword {
            // As a statement, then inside an expression for the functions.
            let lines = [format!("10 {}", kw.name), format!("10 X={}(0)", kw.name)];
            let found = lines.iter().any(|line| {
                // After the load address, the link and the line number.
                let prg = tokenize_for(line, Dialect::V35).prg;
                prg[6..].contains(&kw.token)
            });
            assert!(found, "{lang}: {} is not ${:02X}", kw.name, kw.token);
        }
    }
}
