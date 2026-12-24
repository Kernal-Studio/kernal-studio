//! The built-in assembler compared with KickAss: what it accepts, KickAss
//! accepts too, with the same bytes, labels and lines. Skipped without
//! KickAss, except for the last test.

use std::path::{Path, PathBuf};

use c64_core::Launch;
use c64_tests::{boot_c64, kickass, screen_codes, workspace_root};
use c64_toolchain::{BuildOutput, builtin};

const PAL_CLOCK_HZ: u32 = c64_core::Timing::PAL.clock_hz;

fn fixture(name: &str) -> PathBuf {
    workspace_root()
        .join("tests/fixtures/asm/builtin")
        .join(name)
}

fn out_dir(test: &str) -> PathBuf {
    workspace_root().join("target/builtin-tests").join(test)
}

fn bytes(build: &BuildOutput) -> Vec<u8> {
    std::fs::read(build.prg.as_ref().unwrap()).unwrap()
}

/// Labels of the program, sorted (KickAss does not list the constants).
fn labels(build: &BuildOutput) -> Vec<(String, i64)> {
    let mut out: Vec<_> = build
        .symbols
        .iter()
        .filter(|s| s.is_label)
        .map(|s| (s.name.clone(), s.value))
        .collect();
    out.sort();
    out
}

/// File, line and addresses of each statement, sorted.
fn lines(build: &BuildOutput) -> Vec<(PathBuf, usize, u16, u16)> {
    let debug = build.debug.as_ref().unwrap();
    let mut out: Vec<_> = debug
        .ranges
        .iter()
        .map(|r| (debug.sources[r.file].clone(), r.line, r.start, r.end))
        .collect();
    out.sort();
    out
}

/// Builds with both assemblers and compares everything.
fn compare(source: &Path, test: &str) {
    compare_with(source, test, &[]);
}

/// [`compare`] with preprocessor symbols (`-define`).
fn compare_with(source: &Path, test: &str, defines: &[String]) {
    let Some(ka) = kickass() else { return };
    let ours = builtin::assemble_with(source, &out_dir(test).join("builtin"), defines).unwrap();
    assert!(ours.success, "{}", ours.log);
    let theirs = ka
        .assemble_with(source, &out_dir(test).join("kickass"), defines)
        .unwrap();
    assert!(theirs.success, "refused by KickAss: {}", theirs.log);
    assert_eq!(lines(&ours), lines(&theirs));
    assert_eq!(labels(&ours), labels(&theirs));
    assert_eq!(bytes(&ours), bytes(&theirs));
}

#[test]
fn same_result_for_every_instruction() {
    compare(&fixture("opcodes.asm"), "opcodes");
}

#[test]
fn same_result_for_the_whole_syntax() {
    compare(&fixture("syntax.asm"), "syntax");
}

#[test]
fn same_result_for_the_preprocessor() {
    for standard in ["PAL", "NTSC"] {
        let test = format!("preprocessor-{standard}");
        compare_with(&fixture("preprocessor.asm"), &test, &[standard.into()]);
    }
    compare_with(&fixture("preprocessor.asm"), "preprocessor-none", &[]);
    for (name, symbols) in [
        ("c64", &["PAL", "C64"][..]),
        ("c128", &["PAL", "C128"]),
        ("c16", &["PAL", "C16", "TED"]),
        ("plus4", &["NTSC", "PLUS4", "TED"]),
    ] {
        let defines: Vec<String> = symbols.iter().map(|s| (*s).to_owned()).collect();
        compare_with(
            &fixture("preprocessor.asm"),
            &format!("preprocessor-{name}"),
            &defines,
        );
    }
}

/// Small pseudo-random generator (xorshift): the same programs every time.
struct Random(u32);

impl Random {
    fn below(&mut self, n: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 % n
    }

    fn pick<'a>(&mut self, list: &[&'a str]) -> &'a str {
        list[self.below(list.len() as u32) as usize]
    }

    fn expression(&mut self, depth: u32) -> String {
        if depth == 0 || self.below(4) == 0 {
            return match self.below(6) {
                0 => format!("${:x}", self.below(0x10000)),
                1 => format!("%{:b}", self.below(64)),
                2 => "*".into(),
                3 => self.pick(&["before", "after", "K", "half"]).into(),
                _ => self.below(40).to_string(),
            };
        }
        match self.below(10) {
            0 => format!("-{}", self.expression(0)),
            1 => format!("<{}", self.expression(depth - 1)),
            2 => format!(">{}", self.expression(depth - 1)),
            3 => format!("({})", self.expression(depth - 1)),
            4 => format!("[{}]", self.expression(depth - 1)),
            _ => {
                let op = self.pick(&["+", "-", "*", "/", "&", "|", "^", "<<", ">>"]);
                let (a, b) = (self.expression(depth - 1), self.expression(depth - 1));
                format!("{a} {op} {b}")
            }
        }
    }
}

#[test]
fn same_result_for_random_statements() {
    if kickass().is_none() {
        return;
    }
    let dir = out_dir("random");
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("random.asm");
    let program = |statements: &[String]| {
        format!(
            "* = $1000\n.const K = 300\n.const half = 7 / 2\nbefore: nop\n{}\nafter: nop\n",
            statements.join("\n")
        )
    };
    let mut random = Random(0x6510);
    let mut statements: Vec<String> = (0..3000)
        .map(|_| {
            let start = random.pick(&[
                ".byte", ".word", ".word", "lda #", "lda", "sta", "ldx", "jmp",
            ]);
            let end = match start {
                "lda" | "sta" => random.pick(&["", ",x", ",y"]),
                _ => "",
            };
            format!("{start} {}{end}", random.expression(4))
        })
        .collect();
    // Drops the statements refused here (value out of range, division by
    // zero…): the others must all be accepted by KickAss. Removing some
    // moves the addresses, hence the loop.
    loop {
        std::fs::write(&source, program(&statements)).unwrap();
        let build = builtin::assemble(&source, &dir.join("builtin")).unwrap();
        if build.success {
            break;
        }
        let refused: Vec<usize> = build.diagnostics.iter().map(|d| d.line).collect();
        let mut line = 4;
        statements.retain(|_| {
            line += 1;
            !refused.contains(&line)
        });
    }
    assert!(statements.len() > 500, "{} statements", statements.len());
    compare(&source, "random");
}

#[test]
fn program_runs_without_kickass() {
    let build = builtin::assemble(&fixture("hello.asm"), &out_dir("hello")).unwrap();
    assert!(build.success, "{}", build.log);
    let Some(mut c64) = boot_c64() else { return };
    assert!(c64.run_until_basic_ready(5 * PAL_CLOCK_HZ as u64));
    let launch = c64.load_and_launch(&bytes(&build)).unwrap();
    assert_eq!(launch, Launch::BasicRun);
    c64.run_for(PAL_CLOCK_HZ as u64 / 2);
    let row = 0x0400 + 10 * 40;
    let text = screen_codes("HELLO");
    assert_eq!(&c64.mem.ram[row..row + text.len()], &text[..]);
}
