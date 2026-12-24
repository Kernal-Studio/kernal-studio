//! BASIC programs written as text: tokenized like the ROM does, then loaded
//! and run. Skipped if the ROMs are not configured.

use c64_core::keyboard::Tap;
use c64_core::{C64, Launch};
use c64_tests::{boot_c64, run_until_ready, screen_codes, workspace_root};
use c64_toolchain::Assembler;

const PAL_CLOCK_HZ: u32 = c64_core::Timing::PAL.clock_hz;

/// Every keyword, and the cases where the ROM has its own idea of a word.
const LINES: &str = "\
10 FORI=1TO10STEP2:NEXTI:IFA<>BTHEN10
20 DATA FOR,\"A:B\",TO:READA$:RESTORE:DATA 1,END
30 INPUT#1,A:INPUT A:GET#1,A$:GETA$:PRINT#1,A:PRINTA
40 DIMA(5):LETA=1:GOTO10:GO TO 10:GOSUB10:RETURN
50 ONAGOTO10,20:WAIT1,2:LOAD:SAVE:VERIFY:STOP
60 DEFFNA(X)=X+1-2*3/4^5:POKE53280,0:CONT:LIST
70 CLR:CMD1:SYS2064:OPEN1,8:CLOSE1:NEW:RUN:END
80 PRINTTAB(5)SPC(3);:A=NOTB ANDC ORD
90 A=SGN(1)+INT(1)+ABS(1)+USR(1)+FRE(1)+POS(1)
100 A=SQR(1)+RND(1)+LOG(1)+EXP(1)+COS(1)+SIN(1)
110 A=TAN(1)+ATN(1)+PEEK(1)+LEN(A$)+VAL(A$)
120 A$=STR$(1)+CHR$(1)+LEFT$(A$,1)+RIGHT$(A$,1)
130 A=ASC(A$):A$=MID$(A$,1,2):PRINTSCORE;BANDIT
140 ?\"FOR ? REM\":?:REM PRINT \"FOR\":END
150 PRINT \"UNFINISHED: GOTO
";

#[test]
fn tokenized_like_the_rom() {
    let Some(mut c64) = boot_c64() else { return };
    run_until_ready(&mut c64);
    for line in LINES.lines() {
        c64.mem
            .keyboard
            .type_taps(Tap::for_text(&format!("{line}\r")));
        while c64.mem.keyboard.is_typing() {
            c64.run_for(10_000);
        }
        c64.run_for(PAL_CLOCK_HZ as u64 / 5);
    }
    let prg = c64_toolchain::basic::tokenize(LINES).prg;
    let ours = &prg[2..];
    let rom = &c64.mem.ram[0x0801..0x0801 + ours.len()];
    assert!(ours == rom, "ours: {ours:02x?}\nROM: {rom:02x?}");
}

#[test]
fn program_is_built_loaded_and_run() {
    let Some(mut c64) = boot_c64() else { return };
    let dir = workspace_root().join("target/basic-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("hello.bas");
    let text = "20 print a$;6*7\n10 a$=\"{clr}hello\"\n30 goto 30\n";
    std::fs::write(&source, text).unwrap();
    let build = Assembler::Basic
        .assemble(&source, &dir.join("build"))
        .unwrap();
    assert!(build.success, "{}", build.log);

    assert!(c64.run_until_basic_ready(5 * PAL_CLOCK_HZ as u64));
    let prg = std::fs::read(build.prg.unwrap()).unwrap();
    assert_eq!(c64.load_and_launch(&prg).unwrap(), Launch::BasicRun);
    c64.run_for(PAL_CLOCK_HZ as u64 / 2);
    let want = screen_codes("HELLO 42");
    assert_eq!(c64.mem.ram[0x0400..0x0400 + want.len()], want[..]);
}

#[test]
fn errors_give_no_program() {
    let dir = workspace_root().join("target/basic-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("broken.bas");
    std::fs::write(&source, "10 PRINT\nGOTO 10\n").unwrap();
    let build = Assembler::Basic
        .assemble(&source, &dir.join("build"))
        .unwrap();
    assert!(!build.success && build.prg.is_none());
    let e = &build.diagnostics[0];
    assert_eq!((e.line, e.column), (2, 1));
    assert!(e.file.as_ref().unwrap().ends_with("broken.bas"));
}

/// ROM entry that prints an error, its number in X ($80 and more: none).
const ROM_ERROR: u16 = 0xa437;
const OUT_OF_DATA: u8 = 0x0d;
const SYNTAX: u8 = 0x0b;
const UNDEFINED_STATEMENT: u8 = 0x11;
const TYPE_MISMATCH: u8 = 0x16;

/// Errors found by our check, and the error of the ROM when it runs the
/// program from the `READY.` state `ready`.
fn compare(c64: &mut C64, ready: &[u8], text: &str) -> (Vec<String>, Option<u8>) {
    let program = c64_toolchain::basic::tokenize(text);
    let errors = program
        .problems
        .iter()
        .filter(|p| p.severity == c64_toolchain::Severity::Error)
        .map(|p| format!("{}:{} {}", p.line, p.column, p.message))
        .collect();
    c64.load_state(ready).unwrap();
    c64.load_and_launch(&program.prg).unwrap();
    // Until the error, or until BASIC waits for a key (prompt, INPUT).
    let mut waiting = false;
    let mut error = None;
    c64.run_until(PAL_CLOCK_HZ as u64, true, |c| {
        if c.cpu.pc == ROM_ERROR && c.cpu.x < 0x80 {
            error = Some(c.cpu.x);
        }
        waiting = (0xe5cd..=0xe5d5).contains(&c.cpu.pc) && c.mem.ram[0xc6] == 0;
        error.is_some() || waiting
    });
    (errors, error)
}

fn at_ready() -> Option<(C64, Vec<u8>)> {
    let mut c64 = boot_c64()?;
    assert!(c64.run_until_basic_ready(5 * PAL_CLOCK_HZ as u64));
    let ready = c64.save_state();
    Some((c64, ready))
}

/// Lines accepted by the ROM, its tolerances included.
const VALID: &[&str] = &[
    "PRINT\"A\"B;C,D$\"X",
    "PRINT1.2.3",
    "PRINT.",
    "PRINT1E",
    "PRINT1E+2:PRINT1E-2",
    "PRINT1 0",
    "A B=5:PRINTAB",
    "::",
    "IF1GOTO50",
    "IF1THEN",
    "IF1THEN50",
    "IF1THENPRINT1",
    "IFA$THENPRINT",
    "IF\"A\"THENPRINT",
    "GOTO50XYZ",
    "ON1GOTO50XYZ",
    "GO TO 50",
    "GOSUB60XYZ:PRINT1",
    "ON0GOTO,50",
    "ON1GOTO50,60",
    "ON3GOTO50,60:PRINT",
    "PRINT-2^-1*3",
    "PRINTNOT1ANDNOT0",
    "PRINTA$=B$",
    "PRINTA$<=B$+C$",
    "PRINTA<>B=C",
    "PRINT1=<2",
    "A$=\"X\"+\"Y\"+STR$(1)",
    "A%=32767:A%=-32768",
    "A%=1.9",
    "A(1)=2",
    "A$(1,2)=\"X\"",
    "DIMA(5),B$(2,3),C",
    "FORI=1TO3STEP.5:NEXTI",
    "FORI=1TO2:FORJ=1TO2:NEXTJ,I",
    "FORI=1TO2:NEXT",
    "TI$=\"000000\"",
    "PRINTTI,TI$,ST",
    "PRINTTIME",
    "POKE255.5,255.5",
    "POKE53280,0",
    "PRINTTAB(255)SPC(0)1",
    "PRINTPEEK(65535)",
    "PRINTPOS(\"A\")FRE(\"A\")",
    "PRINTLEFT$(\"ABC\",0)RIGHT$(\"A\",9)MID$(\"ABC\",1)MID$(\"ABC\",2,0)",
    "PRINTLEN(\"\")VAL(\"\")",
    "DEFFNA(X)=X+1:PRINTFNA(2)",
    "DEFFNA(X)=X+1:DEFFNAB(X)=X",
    "RESTORE:CLR",
    "STOP",
    "END",
    "NEW",
    "READA$,A:DATA,",
    "READA$:DATA\"A:B\",C",
    "GETA$",
    "GETA,B$",
    "INPUTA",
    "INPUT\"A\";A$,B",
    "WAIT1,255",
    "WAIT1,255,0",
    "LIST",
    "LIST10-",
    "OPEN1,3:PRINT#1:CLOSE1",
    "OPEN1,3,0,\"X\":PRINT#1,\"A\";B:CLOSE1",
    "OPEN1,3:CMD1:CLOSE1",
    "CLOSE1,2,3",
    "PRINT\u{3c0}",
    "PRINT+-+1",
    "PRINT(((1)))",
    "REM FOR ?:NEXT",
    "RUN50",
    "LETA=1",
    "PRINTSCORE",
    "PRINTA1B2",
    "PRINTSGN(1)INT(1)ABS(1)SQR(1)RND(1)LOG(1)EXP(1)COS(1)SIN(1)TAN(1)ATN(1)",
];

/// Lines refused by the ROM when it runs them, that we must refuse too.
#[rustfmt::skip]
const INVALID: &[&str] = &[
    "PRINT(1", "PRINT1)", "PRINT1+", "PRINT*1", "PRINT1>>2", "PRINTA$*2", "PRINT-A$", "PRINT1+A$",
    "PRINTA$+1", "PRINT1=A$", "PRINTNOTA$", "A=", "A 5", "A=\"X\"", "A$=5", "A%=70000", "A%=A$",
    "A(-1)=1", "A(1=2", "SCORE=5", "TOTAL=5", "TI=5", "TIME=5", "ST=1", "STATUS=1", "FORA$=1TO2",
    "FORI%=1TO2", "FORI(1)=1TO2", "FORI=1", "FORI=1TO", "FORI=1TO2STEP", "FORI=1TOA$", "FORI=A$TO2",
    "FORI=1TO2:NEXTI$", "FORI=1TO2:NEXTI%", "FORI=1TO2:NEXTI,", "IF1PRINT", "IF1THENPRONT",
    "GOTO", "GOTOA", "GOTO99", "GOTO70000", "GOSUB99", "IF1THEN99", "RUN99", "ON1GOTO99", "ON1",
    "ON1PRINT", "ON1GOTO", "ON1GOTO,", "ON256GOTO50", "ONA$GOTO50", "POKE70000,0", "POKE53280,300", "POKE53280,-1",
    "POKE53280", "POKE\"A\",1", "PRINTPEEK(65536)", "PRINTCHR$(256)", "PRINTTAB(256)", "PRINTTAB(1",
    "PRINTLEFT$(3,1)", "PRINTLEFT$(A$)", "PRINTMID$(\"A\",0)", "PRINTLEN(5)", "PRINTASC(5)",
    "PRINTVAL(5)", "PRINTSIN(A$)", "PRINTSTR$(A$)", "PRINTSIN", "PRINTFNA(1)", "DEFFNA$(X)=1",
    "DEFFNA(X%)=1", "DEFFNA(X$)=1", "DEFFNA(X)1", "DEFFNA(X)=X+:PRINTFNA(1)",
    "DEFFNA(X)=A$:PRINTFNA(1)", "RESTORE50", "END1", "CLR1", "RETURN1", "STOP1", "READ",
    "READA$B$:DATA1,2", "READ5:DATA1", "GET", "GET#1A$", "INPUT\"A\",A$", "DIM", "DIM5",
    "WAIT1", "SYS", "SYS70000", "OPEN", "OPEN1,", "OPENA$", "OPEN1,3,0,5", "CLOSE", "CMD", "PRINT#",
    "LOAD5", "SAVE5", "TO5", "THEN", "+1", "5", "\"A\"", "@", "GO50", "PRINTGO", "STEP1", "LET",
];

#[test]
fn checked_like_the_rom() {
    let Some((mut c64, ready)) = at_ready() else {
        return;
    };
    let mut failures = Vec::new();
    let cases = VALID
        .iter()
        .map(|l| (l, true))
        .chain(INVALID.iter().map(|l| (l, false)));
    for (line, valid) in cases {
        let text = format!("10 {line}\n50 END\n60 RETURN\n");
        let (ours, rom) = compare(&mut c64, &ready, &text);
        if ours.is_empty() != valid || rom.is_none() != valid {
            failures.push(format!("{line}: ours {ours:?}, ROM {rom:02x?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Random statements: what we refuse, the ROM refuses; its syntax and type
/// errors are all found.
#[test]
fn random_lines_checked_like_the_rom() {
    let Some((mut c64, ready)) = at_ready() else {
        return;
    };
    #[rustfmt::skip]
    const WORDS: &[&str] = &[
        "A", "B$", "C%", "D(1)", "E$(1)", "1", "2.5", "\"X\"", "(", ")", ",", ";", "+", "-", "*",
        "^", "=", "<", ">", "AND", "OR", "NOT", "PEEK(", "CHR$(", "LEN(", "LEFT$(", "MID$(", "STR$(",
        "SIN(", "TO", "STEP", "THEN", "TAB(", "50", "GOTO", "\u{3c0}", "FRE(", "ASC(", "FNA(",
    ];
    #[rustfmt::skip]
    const STARTS: &[&str] = &[
        "PRINT", "PRINT", "PRINT", "A=", "A$=", "B%=", "A(1)=", "FORI=1TO", "FOR", "POKE1024,",
        "ON1GOTO", "READ", "DIM", "GET", "LET", "IF1THEN", "NEXT", "WAIT1,", "OPEN1,3,", "GOSUB",
    ];
    let mut seed = 0x2042_u32;
    let mut random = |n: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as usize % n
    };
    let mut failures = Vec::new();
    let mut accepted = 0;
    for _ in 0..4000 {
        let mut line = STARTS[random(STARTS.len())].to_owned();
        for _ in 0..random(7) {
            line.push_str(WORDS[random(WORDS.len())]);
        }
        let text = format!("5 DEFFNA(X)=X\n10 {line}\n50 END\n60 DATA1,2,3,4\n");
        let (ours, rom) = compare(&mut c64, &ready, &text);
        let found = !ours.is_empty();
        let must = matches!(rom, Some(SYNTAX | TYPE_MISMATCH | UNDEFINED_STATEMENT));
        // READ of a string in a number is a syntax error on the DATA line.
        let data = rom == Some(OUT_OF_DATA);
        if (found && rom.is_none()) || (must && !found) || (data && !line.starts_with("READ")) {
            failures.push(format!("{line}: ours {ours:?}, ROM {rom:02x?}"));
        }
        accepted += usize::from(!found);
    }
    assert!(accepted > 200, "only {accepted} valid lines");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The variables left by a program, as the ROM stores them.
#[test]
fn variables_read_like_the_rom() {
    use c64_toolchain::basic::inspect::{Condition, Memory, watch};
    let Some((mut c64, ready)) = at_ready() else {
        return;
    };
    let numbers = [
        "0",
        "1",
        "-1",
        ".1",
        "-2.5",
        "1/3",
        "100",
        "99999.5",
        ".01",
        ".001",
        "1E9",
        "999999999",
        "-1.5E-7",
        "1.23456789E20",
        "65535",
        "2^31",
    ];
    let mut text = String::from(
        "10 SCALE=7:N%=-300:W$=\"HI\"+\" YOU\":E$=\"\"\n\
         20 DIM T(3,4),C%(2,3,4),M$(5)\n\
         30 FOR I=0 TO 3:FOR J=0 TO 4:T(I,J)=I*10+J+.5:NEXT:NEXT\n\
         40 FOR I=0 TO 2:FOR J=0 TO 3:FOR K=0 TO 4:C%(I,J,K)=-I*100-J*10-K:NEXT:NEXT:NEXT\n\
         50 M$(5)=\"END\":U(4)=1:B=.1\n",
    );
    for (i, n) in numbers.iter().enumerate() {
        let line = 100 + i;
        text += &format!("{line} V({i})={n}:S$({i})=STR$(V({i}))\n");
    }
    text = text.replace(
        "50 M$",
        &format!("45 DIM V({0}),S$({0})\n50 M$", numbers.len()),
    );
    let (errors, error) = compare(&mut c64, &ready, &text);
    assert_eq!((errors, error), (Vec::new(), None));
    // It takes longer than `compare` waits.
    assert!(c64.run_until_basic_ready(20 * PAL_CLOCK_HZ as u64));

    let peek = |a: u16| c64.mem.ram[usize::from(a)];
    let memory = Memory {
        dialect: c64_toolchain::basic::Dialect::V2,
        cpu: &peek,
        ram: &c64.mem.ram,
    };
    let shows = |t: &str| watch(t, memory).unwrap();
    for (name, value) in [
        ("SC", "7"),
        ("N%", "-300"),
        ("W$", "\"HI YOU\""),
        ("E$", "\"\""),
        ("T(3,0)", "30.5"),
        ("T(0,4)", "4.5"),
        ("T(2,3)", "23.5"),
        ("C%(1,2,3)", "-123"),
        ("C%(2,0,4)", "-204"),
        ("M$(5)", "\"END\""),
        ("U(4)", "1"),
        ("I", "3"),
        ("Z", "0 (not defined)"),
    ] {
        assert_eq!(shows(name), value, "{name}");
    }
    assert!(
        Condition::parse("B=.1 AND V(5)=1/3")
            .unwrap()
            .is_true(memory)
    );
    for (i, n) in numbers.iter().enumerate() {
        // `STR$` puts a space before positive numbers, and no zero before
        // the point.
        let rom = shows(&format!("S$({i})")).replace([' ', '"'], "");
        let ours = shows(&format!("V({i})"));
        assert_eq!(
            ours.replacen(
                "0.",
                ".",
                usize::from(ours.trim_start_matches('-').starts_with("0."))
            ),
            rom,
            "{n}"
        );
    }
}
