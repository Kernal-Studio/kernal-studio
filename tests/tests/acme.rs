//! Builds with ACME: PRG, messages, symbols, lines and addresses. Skipped if
//! ACME is not installed.

use std::path::{Path, PathBuf};

use c64_tests::{acme, boot_c64, screen_codes, workspace_root};
use c64_toolchain::{BuildOutput, Severity};

fn build(source: &str, test: &str, defines: &[&str]) -> Option<BuildOutput> {
    let fixtures = workspace_root().join("tests/fixtures/asm/acme");
    let out = workspace_root().join("target/acme-tests").join(test);
    let defines: Vec<String> = defines.iter().map(|d| (*d).to_owned()).collect();
    Some(
        acme()?
            .assemble_with(&fixtures.join(source), &out, &defines)
            .unwrap(),
    )
}

fn name(path: &Path) -> &str {
    path.file_name().unwrap().to_str().unwrap()
}

#[test]
fn program_with_includes_and_macros_runs() {
    let Some(build) = build("main.a", "run", &["PAL", "C64"]) else {
        return;
    };
    assert!(
        build.success && build.diagnostics.is_empty(),
        "{:?}\n{}",
        build.diagnostics,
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
    assert_eq!(value("moved"), Some((0xc000, true)));
    assert_eq!(value("PAL"), None, "defined by the project");

    let Some(mut c64) = boot_c64() else { return };
    assert!(c64.run_until_basic_ready(5_000_000));
    c64.load_and_launch(&prg).unwrap();
    c64.run_for(500_000);
    let row = 0x0400 + 15 * 40;
    assert_eq!(c64.mem.ram[row..row + 5], screen_codes("HELLO"));
    assert_eq!(c64.peek(0xd020) & 0x0f, 7);
    assert_eq!(i64::from(c64.cpu.pc), value("done").unwrap().0);
}

/// Every instruction has its line, in the file where it is written, at the
/// address where it runs.
#[test]
fn lines_and_addresses() {
    let Some(build) = build("main.a", "lines", &["NTSC", "C128"]) else {
        return;
    };
    let debug = build.debug.unwrap();
    let address = |name: &str| {
        let found = build.symbols.iter().find(|s| s.name == name);
        found.unwrap().value as u16
    };
    let at = |address: u16| debug.location_of(address).map(|(f, l)| (name(f), l));
    let start = address("start");
    assert_eq!(at(start), Some(("main.a", 13)));
    assert_eq!(at(start + 2), Some(("main.a", 14)));
    // The code of a macro is where the macro is written.
    assert_eq!(at(start + 5), Some(("macros.a", 3)));
    assert_eq!(at(start + 6), Some(("macros.a", 4)));
    assert_eq!(at(start + 12), Some(("main.a", 16)));
    assert_eq!(at(address("draw_char")), Some(("draw.a", 5)));
    assert_eq!(at(address("text") + 4), Some(("text.a", 1)));
    // Moved code, and a macro in it.
    assert_eq!(at(0xc000), Some(("main.a", 30)));
    assert_eq!(at(0xc002), Some(("macros.a", 3)));
    assert_eq!(at(0xc009), Some(("main.a", 32)));
    assert_eq!(at(address("stored")), None);
    // The bytes of a loop are on its last line.
    let speed = address("speed");
    assert_eq!(at(speed), Some(("main.a", 36)));
    let turns: Vec<_> = (2..=4).map(|n| at(speed + n)).collect();
    assert_eq!(turns, [Some(("main.a", 43)); 3]);
    let prg = std::fs::read(build.prg.unwrap()).unwrap();
    assert_eq!(prg[prg.len() - 5..prg.len() - 3], [60, 128]);
}

#[test]
fn messages_have_their_place() {
    let Some(build) = build("broken.a", "broken", &["PAL", "C64"]) else {
        return;
    };
    assert!(!build.success && build.prg.is_none());
    let found: Vec<(Severity, &str, usize)> = build
        .diagnostics
        .iter()
        .map(|d| (d.severity, name(d.file.as_deref().unwrap()), d.line))
        .collect();
    for expected in [
        (Severity::Error, "broken.a", 4),
        (Severity::Error, "broken.a", 2),
        (Severity::Warning, "broken.a", 9),
    ] {
        assert!(found.contains(&expected), "{expected:?} in {found:?}");
    }
    let included = build.diagnostics.iter().find(|d| d.line == 2).unwrap();
    let folder = included.file.as_deref().and_then(Path::parent).unwrap();
    assert_eq!(name(folder), "lib");
    assert!(
        included.message.contains("broken.a:6"),
        "{}",
        included.message
    );

    let build = self::build("broken.a", "warning", &[]).unwrap();
    assert!(build.success, "{}", build.log);
    let [warning] = &build.diagnostics[..] else {
        panic!("{:?}", build.diagnostics);
    };
    assert_eq!((warning.severity, warning.line), (Severity::Warning, 9));
    assert_eq!(warning.message, "to do");
}

#[test]
fn a_missing_program_is_explained() {
    let acme = c64_toolchain::acme::Acme::new(PathBuf::from("/nowhere/acme"));
    let source = workspace_root().join("tests/fixtures/asm/acme/main.a");
    let out = workspace_root().join("target/acme-tests/missing");
    let error = acme.assemble_with(&source, &out, &[]).unwrap_err();
    assert!(error.contains("/nowhere/acme"), "{error}");
    assert_eq!(acme.version().unwrap_err(), error);
}

/// An accent, a space and a quote in the names; a source for an older ACME.
#[test]
fn any_path_and_older_sources() {
    let Some(mut acme) = acme() else { return };
    let dir = workspace_root().join("target/acme-tests/été d'or");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main é.a");
    let text = "* = $1000\n !source \"l i b.a\"\n!cbm\n !text \"a\\\"\n!pseudopc $c000\n nop\n\
                !realpc\n rts\n";
    std::fs::write(&main, text).unwrap();
    std::fs::write(dir.join("l i b.a"), "start inc $d020\n").unwrap();
    let output = acme.assemble_with(&main, &dir.join("build"), &[]).unwrap();
    assert!(!output.success, "refused by 0.97");
    for (dialect, _) in c64_toolchain::acme::DIALECTS {
        acme.dialect = Some((*dialect).to_owned());
        let output = acme.assemble_with(&main, &dir.join("build"), &[]).unwrap();
        // `!cbm` and `!realpc` are errors since 0.94.8.
        let old = ["0.85", "0.86", "0.94.6"].contains(dialect);
        assert_eq!(output.success, old, "{dialect}: {}", output.log);
        let Some(debug) = output.debug else { continue };
        let at = |address| debug.location_of(address).map(|(f, l)| (name(f), l));
        assert_eq!(at(0x1000), Some(("l i b.a", 1)));
        assert_eq!(at(0xc000), Some(("main é.a", 6)));
        assert_eq!(at(0x1006), Some(("main é.a", 8)));
    }
}
