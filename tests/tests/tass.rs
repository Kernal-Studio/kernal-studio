//! Builds with 64tass: PRG, messages, symbols, lines and addresses. Skipped
//! if 64tass is not installed.

use std::path::{Path, PathBuf};

use c64_tests::{boot_c64, screen_codes, tass, workspace_root};
use c64_toolchain::{BuildOutput, Severity};

fn build(source: &str, test: &str, defines: &[&str]) -> Option<BuildOutput> {
    let fixtures = workspace_root().join("tests/fixtures/asm/tass");
    let out = workspace_root().join("target/tass-tests").join(test);
    let defines: Vec<String> = defines.iter().map(|d| (*d).to_owned()).collect();
    Some(
        tass()?
            .assemble_with(&fixtures.join(source), &out, &defines)
            .unwrap(),
    )
}

fn name(path: &Path) -> &str {
    path.file_name().unwrap().to_str().unwrap()
}

#[test]
fn program_with_includes_and_macros_runs() {
    let Some(build) = build("main.asm", "run", &["PAL", "C64"]) else {
        return;
    };
    assert!(
        build.success && build.diagnostics.is_empty(),
        "{}",
        build.log
    );
    let prg = std::fs::read(build.prg.unwrap()).unwrap();
    assert_eq!(prg[prg.len() - 5..], [50, 64, 0, 1, 2]);

    let value = |name: &str| {
        let found = build.symbols.iter().find(|s| s.name == name);
        found.map(|s| (s.value, s.is_label))
    };
    assert_eq!(value("SCREEN"), Some((0x0400, false)));
    assert_eq!(value("DRAWN"), Some((5, false)));
    let (char, true) = value("draw.char").unwrap() else {
        panic!("not a label");
    };
    assert_eq!(value("draw.char._end"), Some((char + 6, true)));
    assert_eq!(value("C128"), None, "defined by the project");

    let Some(mut c64) = boot_c64() else { return };
    assert!(c64.run_until_basic_ready(5_000_000));
    c64.load_and_launch(&prg).unwrap();
    c64.run_for(500_000);
    let row = 0x0400 + 15 * 40;
    assert_eq!(c64.mem.ram[row..row + 5], screen_codes("HELLO"));
    assert_eq!(c64.peek(0xd020) & 0x0f, 5);
    assert_eq!(i64::from(c64.cpu.pc), value("done").unwrap().0);
}

/// Every instruction has its line, in the file where it is written.
#[test]
fn lines_and_addresses() {
    let Some(build) = build("main.asm", "lines", &["NTSC", "C128"]) else {
        return;
    };
    let debug = build.debug.unwrap();
    let address = |name: &str| {
        let found = build.symbols.iter().find(|s| s.name == name);
        found.unwrap().value as u16
    };
    let at = |address: u16| debug.location_of(address).map(|(f, l)| (name(f), l));
    let (start, looped) = (address("start"), address("loop"));
    assert_eq!(at(start), Some(("main.asm", 11)));
    assert_eq!(at(looped), Some(("main.asm", 12)));
    // The code of a macro is where the macro is written.
    assert_eq!(at(looped + 3), Some(("macros.asm", 4)));
    assert_eq!(at(looped + 5), Some(("macros.asm", 5)));
    assert_eq!(at(looped + 8), Some(("main.asm", 14)));
    assert_eq!(at(address("draw.char")), Some(("draw.asm", 4)));
    // The three turns of the loop are one line.
    let machine = address("machine");
    let turns: Vec<_> = (1..=3).map(|n| at(machine + n)).collect();
    assert_eq!(turns, [Some(("main.asm", 28)); 3]);
    let prg = std::fs::read(build.prg.unwrap()).unwrap();
    assert_eq!(prg[prg.len() - 5..prg.len() - 3], [60, 128]);
}

#[test]
fn messages_have_their_place() {
    let Some(build) = build("broken.asm", "broken", &["PAL", "C64"]) else {
        return;
    };
    assert!(!build.success && build.prg.is_none());
    let found: Vec<(Severity, &str, usize)> = build
        .diagnostics
        .iter()
        .map(|d| (d.severity, name(d.file.as_deref().unwrap()), d.line))
        .collect();
    for expected in [
        (Severity::Error, "broken.asm", 5),
        (Severity::Error, "broken.asm", 2),
        (Severity::Error, "broken.asm", 7),
    ] {
        assert!(found.contains(&expected), "{expected:?} in {found:?}");
    }
    let included = build.diagnostics.iter().find(|d| d.line == 2).unwrap();
    let folder = included.file.as_deref().and_then(Path::parent).unwrap();
    assert_eq!(name(folder), "lib");
    assert!(included.message.contains("nowhere"), "{}", included.message);
    assert!(build.diagnostics.iter().all(|d| d.column > 0));

    let build = self::build("broken.asm", "warning", &[]).unwrap();
    assert!(build.success, "{}", build.log);
    let [warning] = &build.diagnostics[..] else {
        panic!("{:?}", build.diagnostics);
    };
    assert_eq!((warning.severity, warning.line), (Severity::Warning, 3));
}

#[test]
fn a_missing_program_is_explained() {
    let path = PathBuf::from("/nowhere/64tass");
    let tass = c64_toolchain::tass::Tass::new(path);
    let source = workspace_root().join("tests/fixtures/asm/tass/main.asm");
    let out = workspace_root().join("target/tass-tests/missing");
    let error = tass.assemble_with(&source, &out, &[]).unwrap_err();
    assert!(error.contains("/nowhere/64tass"), "{error}");
    assert_eq!(tass.version().unwrap_err(), error);
}

/// An accent, a space and a quote in the names.
#[test]
fn any_path() {
    let Some(tass) = tass() else { return };
    let dir = workspace_root().join("target/tass-tests/été d'or");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main é.asm");
    std::fs::write(&main, "* = $c000\n .include 'l i b.asm'\n rts\n").unwrap();
    std::fs::write(dir.join("l i b.asm"), "Start inc $d020\n LDA START\n").unwrap();
    let build = |case_sensitive| {
        let mut tass = tass.clone();
        tass.case_sensitive = case_sensitive;
        tass.assemble_with(&main, &dir.join("build"), &[]).unwrap()
    };
    let output = build(false);
    assert!(output.success, "{}", output.log);
    let debug = output.debug.unwrap();
    let at = |address| debug.location_of(address).map(|(f, l)| (name(f), l));
    assert_eq!(at(0xc000), Some(("l i b.asm", 1)));
    assert_eq!(at(0xc006), Some(("main é.asm", 3)));
    assert!(!build(true).success, "START is not Start");
}
