use super::*;

/// Folder of sources for a test, removed at the end.
struct Dir(PathBuf);

impl Dir {
    fn new(files: &[(&str, &[u8])]) -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ks-asm-{}-{n}", std::process::id()));
        for (name, bytes) in files {
            let path = dir.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        Self(crate::system::canonicalize(&dir).unwrap())
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(source: &str) -> Assembled {
    let dir = Dir::new(&[("t.asm", source.as_bytes())]);
    assemble_file(&dir.0.join("t.asm"), &[])
}

/// Bytes of a source placed at $1000, without the load address.
#[track_caller]
fn bytes(source: &str) -> Vec<u8> {
    let a = run(&format!("*=$1000\n{source}"));
    assert!(a.diagnostics.is_empty(), "{source}: {:?}", a.diagnostics);
    a.prg[2..].to_vec()
}

/// First error: line, column, message.
#[track_caller]
fn error(source: &str) -> (usize, usize, String) {
    let a = run(source);
    let d = a.diagnostics.first().expect(source);
    assert!(a.prg.is_empty());
    (d.line, d.column, d.message.clone())
}

#[test]
fn every_official_opcode_round_trips() {
    for op in 0..=255u8 {
        let (name, mode, illegal) = c64_debug::opcode_info(op);
        if illegal {
            continue;
        }
        let operand = match mode {
            Mode::Imp | Mode::Acc => "",
            Mode::Imm => "#$12",
            Mode::Zp => "$12",
            Mode::Zpx => "$12,x",
            Mode::Zpy => "$12,y",
            Mode::Abs => "$1234",
            Mode::Abx => "$1234,x",
            Mode::Aby => "$1234,y",
            Mode::Ind => "($1234)",
            Mode::Izx => "($12,x)",
            Mode::Izy => "($12),y",
            Mode::Rel => "$1014",
        };
        let code = bytes(&format!("{} {operand}", name.to_lowercase()));
        let expected: &[u8] = match mode.size() {
            1 => &[op],
            2 => &[op, 0x12],
            _ => &[op, 0x34, 0x12],
        };
        assert_eq!(code, expected, "{name} {operand}");
    }
}

#[test]
fn expressions_follow_kickass() {
    for (text, value) in [
        ("1+2*3", 7),
        ("7/2*2", 7),
        ("7/2+7/2", 7),
        ("-5/2", 0xfe),
        ("6&3+1", 4),
        ("13&6^3", 7),
        ("5^12|2", 0x0b),
        ("1<<2+1", 8),
        (">$1200+$100", 0x13),
        (">$1280*2", 0x25),
        ("2+<$1234", 0x36),
        ("(<$1234)+1", 0x35),
        ("<$1234+$ff00>>8", 0x11),
        ("-$1234>>8", 0xed),
        ("2*-3", 0xfa),
        ("[1+2]*3", 9),
        ("'a'", 1),
        ("5 - -3", 8),
        ("%101", 5),
        ("$aBcD>>8", 0xab),
    ] {
        assert_eq!(bytes(&format!(".byte {text}")), [value as u8], "{text}");
    }
}

#[test]
fn zero_page_when_the_value_is_already_known() {
    assert_eq!(bytes(".label p=$12\nlda p"), [0xa5, 0x12]);
    assert_eq!(bytes("lda p\n.label p=$12"), [0xad, 0x12, 0]);
    assert_eq!(bytes("lda $0012"), [0xa5, 0x12]);
    assert_eq!(bytes("lda $12,y"), [0xb9, 0x12, 0]);
    assert_eq!(bytes("ldx $12,y"), [0xb6, 0x12]);
    assert_eq!(bytes("jmp $12"), [0x4c, 0x12, 0]);
    // Defined from a name that comes later: not known in time either.
    assert_eq!(bytes(".label q=r\n.label r=$34\nlda q"), [0xad, 0x34, 0]);
}

#[test]
fn parentheses_of_addresses_and_of_expressions() {
    assert_eq!(bytes("lda (3+4),y"), [0xb1, 7]);
    assert_eq!(bytes("lda (3+4,x)"), [0xa1, 7]);
    assert_eq!(bytes("lda (3+4)*2"), [0xa5, 14]);
    assert_eq!(bytes("lda (3+4),x"), [0xb5, 7]);
    assert_eq!(bytes("lda [$12],y"), [0xb9, 0x12, 0]);
    assert_eq!(bytes("jmp ($1234)"), [0x6c, 0x34, 0x12]);
}

#[test]
fn directives() {
    assert_eq!(bytes(".byte 1, -1, $ff"), [1, 0xff, 0xff]);
    assert_eq!(bytes(".word $1234, -1"), [0x34, 0x12, 0xff, 0xff]);
    assert_eq!(bytes(".text \"aB\""), [1, 0x42]);
    assert_eq!(
        bytes(".encoding \"petscii_mixed\"; .text \"aB\""),
        [0x41, 0xc2]
    );
    assert_eq!(bytes(".fill 3, $ea"), [0xea; 3]);
    assert_eq!(bytes("nop\n.align 4\nnop"), [0xea, 0, 0, 0, 0xea]);
    assert_eq!(
        bytes("*=$1004\nnop\n*=$1001 \"low\"\nrts"),
        [0x60, 0, 0, 0xea]
    );
    assert_eq!(
        bytes("a: b: lda #<b // comment\n/* x\n */ rts"),
        [0xa9, 0, 0x60]
    );
}

#[test]
fn without_origin_the_program_starts_at_2000() {
    assert_eq!(run("nop").prg, [0x00, 0x20, 0xea]);
}

#[test]
fn imports_are_relative_to_the_importing_file() {
    let dir = Dir::new(&[
        ("t.asm", b"#import \"lib/a.asm\"\nlda #K\n"),
        ("lib/a.asm", b".const K = 7\n#import \"b.asm\"\n"),
        ("lib/b.asm", b"nop\n.import binary \"d.bin\"\n"),
        ("lib/d.bin", &[1, 2]),
    ]);
    let a = assemble_file(&dir.0.join("t.asm"), &[]);
    assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
    assert_eq!(a.prg, [0x00, 0x20, 0xea, 1, 2, 0xa9, 7]);
    assert_eq!(
        a.debug.location_of(0x2000),
        Some((dir.0.join("lib/b.asm").as_path(), 1))
    );
    assert_eq!(a.debug.addresses_for(&dir.0.join("t.asm"), 2), [0x2003]);
    assert_eq!(a.symbols[0].name, "K");
    assert!(!a.symbols[0].is_label);
}

#[test]
fn import_errors() {
    let dir = Dir::new(&[
        ("t.asm", b"nop\n#import \"a.asm\"\n"),
        ("a.asm", b"nop\n #import \"t.asm\"\n  lda #nowhere\n"),
    ]);
    let a = assemble_file(&dir.0.join("t.asm"), &[]);
    let at: Vec<_> = a.diagnostics.iter().map(|d| (d.line, d.column)).collect();
    assert_eq!(at, [(2, 10), (3, 8)]);
    assert_eq!(a.diagnostics[0].file, Some(dir.0.join("a.asm")));
    assert!(error("#import \"gone.asm\"").2.contains("gone.asm"));
}

#[test]
fn errors_have_a_position_and_a_reason() {
    for (source, line, column, part) in [
        ("nop\n  lda nowhere", 2, 7, "Unknown symbol 'nowhere'"),
        ("asl a", 1, 5, "write the instruction alone"),
        ("LDA #1", 1, 1, "lower case: lda"),
        ("foo #1", 1, 1, "Unknown instruction 'foo'"),
        ("foo = 1", 1, 1, ".const foo"),
        ("lda", 1, 1, "needs an operand"),
        ("lda #", 1, 6, "Incomplete"),
        ("lda #300", 1, 6, "out of range: 300"),
        ("lda 65536", 1, 5, "out of range"),
        ("lda -1", 1, 5, "out of range"),
        ("lda ($1234),y", 1, 6, "out of range"),
        ("stx $1234,y", 1, 5, "zero page"),
        ("stx p,y\n.label p=2", 1, 5, "defined above"),
        ("sta #1", 1, 5, "addressing mode: Immediate"),
        ("rts rts", 1, 5, "takes no operand"),
        ("*=$1000\nbne $1082", 2, 5, "Branch too far: 128"),
        ("a: nop\na: nop", 2, 1, "already defined (t.asm, line 1)"),
        (".byte k\n.const k=1", 1, 7, "before its definition"),
        (".label p=q\n.label q=p\nlda p", 2, 10, "from itself"),
        (".fill end,1\nend:", 1, 7, "defined above"),
        (".fill 2,i", 1, 9, "'i'"),
        (".byte 1/0", 1, 8, "zero"),
        (".byte 5--3", 1, 8, "Unexpected '--'"),
        (".byte 2.5", 1, 7, "Invalid number '2.5'"),
        (".byte 1,", 1, 9, "Incomplete"),
        (".text \"é\"", 1, 8, "'é'"),
        (".text \"abc", 1, 7, "not closed"),
        ("nop /* x", 1, 5, "not closed"),
        (".macro m() {", 1, 1, "KickAss can be selected"),
        ("!loop: nop", 1, 1, "KickAss can be selected"),
        ("lda($12),y", 1, 4, "space is missing"),
        (".byte$12", 1, 6, "space is missing"),
        ("lda.abs $12", 1, 4, "'lda.abs'"),
        ("#if X\n", 1, 1, "#if without #endif"),
        ("nop\n#endif", 2, 1, "#endif without #if"),
        ("#else\nnop", 1, 1, "#else without #if"),
        ("#elif A\nnop", 1, 1, "#elif without #if"),
        ("#if A\n#else\n#else\n#endif", 3, 1, "#else after #else"),
        ("#if A\n#else\n#elif B\n#endif", 3, 1, "#elif after #else"),
        ("#if\n#endif", 1, 4, "condition is missing"),
        ("#if A B\n#endif", 1, 7, "Unexpected 'B'"),
        ("#if (A\n#endif", 1, 7, "Incomplete line"),
        ("#if A &&\n#endif", 1, 9, "symbol expected"),
        ("#if A == B\n#endif", 1, 7, "KickAss can be selected"),
        ("#if true\n#endif", 1, 5, "reserved"),
        ("#define 1A", 1, 9, "Invalid number"),
        ("#define A B", 1, 11, "Unexpected 'B'"),
        ("l: #define A", 1, 4, "start of its line"),
        ("# if A\n#endif", 1, 1, "without a space"),
        ("#bogus", 1, 1, "Unknown preprocessor directive '#bogus'"),
        ("#importonce", 1, 1, "KickAss can be selected"),
        ("#if A\n#bogus\n#endif", 2, 1, "'#bogus'"),
        ("#if A\n.text \"abc\n#endif", 2, 7, "not closed"),
        ("nop ; load it", 1, 7, "starts with //"),
        ("*=$1000\nnop\n*=$1000\nnop", 3, 3, "overlaps"),
        ("*=$ffff\njmp 0", 2, 6, "beyond $FFFF"),
        ("// nothing", 1, 1, "empty"),
        (".label l=5/2", 1, 8, "integer"),
        ("true: nop", 1, 1, "reserved"),
    ] {
        let (l, c, message) = error(source);
        assert!(message.contains(part), "{source}: {message}");
        assert_eq!((l, c), (line, column), "{source}: {message}");
    }
}

#[test]
fn every_error_is_reported_once_in_order() {
    let a = run("lda #x1\n.const k = $zz\nlda #k\nfoo\nlda #x2\n");
    let lines: Vec<_> = a.diagnostics.iter().map(|d| d.line).collect();
    assert_eq!(lines, [1, 2, 4, 5], "{:?}", a.diagnostics);
}

#[test]
fn deep_expressions_are_refused_without_crashing() {
    let source = format!(".byte {}1{}", "(".repeat(5000), ")".repeat(5000));
    assert!(error(&source).2.contains("too complex"));
    let long = format!(".byte {}1", "1+".repeat(5000));
    assert!(error(&long).2.contains("too complex"));
    let long = format!(".byte {}1", "1+".repeat(99));
    assert_eq!(bytes(&long), [100]);
}

#[test]
fn files_of_the_build() {
    let dir = Dir::new(&[("t.asm", b"start: rts"), ("out/t.sym", b"old")]);
    let (source, out) = (dir.0.join("t.asm"), dir.0.join("out"));
    let b = assemble(&source, &out).unwrap();
    assert!(b.success);
    assert_eq!(std::fs::read(b.prg.unwrap()).unwrap(), [0, 0x20, 0x60]);
    assert!(!out.join("t.sym").exists());
    // A failed build does not leave the old program behind.
    std::fs::write(&source, "oops").unwrap();
    let b = assemble(&source, &out).unwrap();
    assert!(!b.success && b.prg.is_none() && b.debug.is_none());
    assert!(!out.join("t.prg").exists());
}

/// Bytes of a source placed at $1000, with preprocessor symbols.
#[track_caller]
fn bytes_with(source: &str, defines: &[&str]) -> Vec<u8> {
    let dir = Dir::new(&[("t.asm", format!("*=$1000\n{source}").as_bytes())]);
    let defines: Vec<String> = defines.iter().map(|d| d.to_string()).collect();
    let a = assemble_file(&dir.0.join("t.asm"), &defines);
    assert!(a.diagnostics.is_empty(), "{source}: {:?}", a.diagnostics);
    a.prg[2..].to_vec()
}

#[test]
fn preprocessor_chooses_the_lines() {
    let choice = "#if X\n.byte 1\n#elif Y\n.byte 2\n#else\n.byte 3\n#endif\n";
    assert_eq!(bytes_with(choice, &[]), [3]);
    assert_eq!(bytes_with(choice, &["X"]), [1]);
    assert_eq!(bytes_with(choice, &["Y"]), [2]);
    assert_eq!(bytes_with(choice, &["X", "Y"]), [1]);
    // Names are case-sensitive; && binds tighter than ||.
    assert_eq!(bytes_with(choice, &["x"]), [3]);
    let logic = "#if A || B && C\n.byte 1\n#endif\n#if !(A || !B)\n.byte 2\n#endif\n";
    assert_eq!(bytes_with(logic, &["A"]), [1]);
    assert_eq!(bytes_with(logic, &["B"]), [2]);
    assert_eq!(bytes_with(logic, &["B", "C"]), [1, 2]);
    // #define and #undef, indentation, comments after a directive.
    let local = "  #define A // on\n#if A\n.byte 1\n#endif\n#undef A\n#if A\n.byte 2\n#endif";
    assert_eq!(bytes_with(local, &[]), [1]);
    // Nested conditions; a left-out part may hold anything readable.
    let nested = "#if A\n#if B\n.byte 1\n#else\n.byte 5\n#endif\n#elif B\n                  #if A\n.byte 9\n#endif\n.byte 2\n#endif";
    assert_eq!(bytes_with(nested, &["A", "B"]), [1]);
    assert_eq!(bytes_with(nested, &["A"]), [5]);
    assert_eq!(
        bytes_with("#if X\nnot assembled @@ 'x\n#endif\n.byte 4", &[]),
        [4]
    );
    assert_eq!(bytes_with(nested, &["B"]), [2]);
    // Preprocessor symbols are not labels.
    assert_eq!(
        bytes_with("start:\n#if start\n.byte 1\n#endif\n.byte 2", &[]),
        [2]
    );
    assert_eq!(bytes_with("#define start\nstart: .byte 9", &[]), [9]);
}

#[test]
fn preprocessor_symbols_cross_imports() {
    let dir = Dir::new(&[
        ("t.asm", b"*=$1000\n#import \"lib.asm\"\n#if LIB\n.byte 1\n#endif\n#if X\n#import \"gone.asm\"\n#endif\n"),
        ("lib.asm", b"#define LIB\n"),
    ]);
    let a = assemble_file(&dir.0.join("t.asm"), &[]);
    assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
    assert_eq!(a.prg[2..], [1]);
    // An #if ends in its own file.
    let dir = Dir::new(&[
        ("t.asm", b"#if X\n#import \"lib.asm\"\n"),
        ("lib.asm", b"nop\n#endif\n"),
    ]);
    let a = assemble_file(&dir.0.join("t.asm"), &[]);
    let found: Vec<_> = a
        .diagnostics
        .iter()
        .map(|d| (d.line, d.message.as_str()))
        .collect();
    assert_eq!(found, [(1, "#if without #endif in this file")]);
}

#[test]
fn defines_of_the_build_are_in_the_log() {
    let dir = Dir::new(&[("t.asm", b"#if NTSC\nrts\n#endif")]);
    let b = assemble_with(&dir.0.join("t.asm"), &dir.0.join("out"), &["NTSC".into()]).unwrap();
    assert!(b.success, "{}", b.log);
    assert!(b.log.contains("-define NTSC"), "{}", b.log);
    assert_eq!(std::fs::read(b.prg.unwrap()).unwrap(), [0, 0x20, 0x60]);
}
