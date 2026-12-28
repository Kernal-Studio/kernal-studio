//! 64tass, an external assembler run as a subprocess (decision 0056).
//!
//! Its messages come from the file written with `-E`, the lines and addresses
//! from the listing (`-L --line-numbers`), the only output that links them,
//! and the symbols from two label files. Reference version: 64tass 1.60.

use std::path::{Path, PathBuf};
use std::process::Command;

use c64_core::{Machine, VideoStandard};
use c64_i18n::tr;

use crate::debuginfo::{DebugInfo, LineRange};
use crate::{BuildOutput, Diagnostic, Severity, Symbol, prepare_output, system, unexplained};

/// Name of the program, looked up in the PATH when no path is set.
pub const PROGRAM: &str = "64tass";

/// Where 64tass is, and the option that depends on the project.
#[derive(Debug, Clone)]
pub struct Tass {
    pub program: PathBuf,
    /// `Start` and `start` are two names (`--case-sensitive`).
    pub case_sensitive: bool,
}

impl Tass {
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            case_sensitive: false,
        }
    }

    fn command(&self) -> Command {
        let mut command = system::command(&self.program);
        // In the "C" locale (a program started from the macOS Finder), it
        // opens no file with an accent in its path.
        if cfg!(target_os = "macos") {
            command.env("LC_ALL", "en_US.UTF-8");
        } else if cfg!(unix) {
            command.env("LC_ALL", "C.UTF-8");
        }
        command
    }

    fn cannot_run(&self, error: &std::io::Error) -> String {
        if error.kind() == std::io::ErrorKind::NotFound {
            return tr!(
                "64tass not found: {path} (see File ▸ Settings ▸ Tools ▸ Assembler)",
                path = self.program.display()
            );
        }
        tr!(
            "Cannot run {program}: {error}",
            program = self.program.display(),
            error = error
        )
    }

    /// Version announced by the program ("64tass 1.60.3243"), or the reason
    /// of the failure.
    pub fn version(&self) -> Result<String, String> {
        let output = self
            .command()
            .arg("--version")
            .output()
            .map_err(|e| self.cannot_run(&e))?;
        let text = String::from_utf8_lossy(&output.stdout);
        // "64tass Turbo Assembler Macro V1.60.3243"
        text.lines()
            .find(|l| l.starts_with("64tass "))
            .and_then(|l| l.rsplit_once(" V"))
            .map(|(_, version)| format!("64tass {}", version.trim()))
            .ok_or_else(|| {
                tr!(
                    "this program is not 64tass ({path})",
                    path = self.program.display()
                )
            })
    }

    /// Assembles `source`; the PRG, the listing and the labels go to
    /// `out_dir`, named after the source file. The symbols of the projects
    /// that are not in `defines` are defined as false: testing an unknown
    /// one is an error.
    pub fn assemble_with(
        &self,
        source: &Path,
        out_dir: &Path,
        defines: &[String],
    ) -> Result<BuildOutput, String> {
        let (out_dir, stem) = prepare_output(source, out_dir)?;
        let file = |ext: &str| out_dir.join(stem).with_extension(ext);
        let prg = file("prg");
        let messages = file("errors.txt");
        let listing = file("lst");
        let labels = file("labels.txt");
        let constants = file("symbols.txt");

        let mut command = self.command();
        command
            .args(["--quiet", "--ascii", "--m6502", "--no-caret-diag"])
            .args(self.case_sensitive.then_some("--case-sensitive"));
        for (name, on) in project_symbols(defines) {
            command.arg("-D").arg(format!("{name}={on}"));
        }
        let output = command
            .arg("-E")
            .arg(&messages)
            .arg("--cbm-prg")
            .arg("-o")
            .arg(&prg)
            .arg("--line-numbers")
            .arg("-L")
            .arg(&listing)
            .arg("--vice-labels")
            .arg("-l")
            .arg(&labels)
            .arg("--dump-labels")
            .arg("-l")
            .arg(&constants)
            .arg(source)
            .current_dir(source.parent().unwrap_or(Path::new(".")))
            .output()
            .map_err(|e| self.cannot_run(&e))?;

        let read = |path: &Path| {
            std::fs::read(path)
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .unwrap_or_default()
        };
        let text = read(&messages);
        let mut log = String::from_utf8_lossy(&output.stdout).into_owned();
        log.push_str(&String::from_utf8_lossy(&output.stderr));
        log.push_str(&text);
        let mut diagnostics = parse_messages(&text);
        let success = output.status.success() && prg.is_file();
        if !success && !diagnostics.iter().any(|d| d.severity == Severity::Error) {
            diagnostics.push(unexplained("64tass", &log, output.status));
        }
        let (symbols, debug) = if success {
            (
                parse_labels(&read(&labels), &read(&constants)),
                Some(parse_listing(&read(&listing))),
            )
        } else {
            (Vec::new(), None)
        };
        let _ = std::fs::remove_file(&messages);
        Ok(BuildOutput {
            success,
            prg: success.then_some(prg),
            diagnostics,
            symbols,
            debug,
            packages: Vec::new(),
            log,
        })
    }
}

/// Every symbol a project may define (video standards and machines), true
/// for those of `defines`.
fn project_symbols(defines: &[String]) -> Vec<(String, bool)> {
    let standards = VideoStandard::ALL.iter().map(|s| s.name());
    let machines = Machine::ALL.iter().flat_map(|m| m.build_symbols());
    let mut out: Vec<(String, bool)> = Vec::new();
    let known = standards.chain(machines.copied()).map(str::to_owned);
    for name in known.chain(defines.iter().cloned()) {
        if !out.iter().any(|(n, _)| *n == name) {
            let on = defines.contains(&name);
            out.push((name, on));
        }
    }
    out
}

/// Splits `<file>:<line>:<column>: <rest>`; the file may hold colons.
fn place(line: &str) -> Option<(&str, usize, usize, &str)> {
    line.match_indices(": ").find_map(|(at, _)| {
        let (before, column) = line[..at].rsplit_once(':')?;
        let (file, number) = before.rsplit_once(':')?;
        let place = (number.parse().ok()?, column.parse().ok()?);
        Some((file, place.0, place.1, &line[at + 2..]))
    })
}

/// File given for what `-D` defines.
const COMMAND_LINE: &str = "<command line>";

/// Reads the messages, `<file>:<line>:<column>: <severity>: <message>`. A
/// note completes the message above it.
fn parse_messages(text: &str) -> Vec<Diagnostic> {
    let mut out: Vec<Diagnostic> = Vec::new();
    for line in text.lines() {
        let Some((file, number, column, rest)) = place(line) else {
            // An error about no place of a source: "64tass: fatal error: …".
            if let Some(message) = line.strip_prefix("64tass: ") {
                let message = message.trim_start_matches("fatal error: ");
                out.push(Diagnostic {
                    severity: Severity::Error,
                    file: None,
                    line: 0,
                    column: 0,
                    message: message.to_owned(),
                });
            }
            continue;
        };
        let Some((severity, message)) = rest.split_once(": ") else {
            continue;
        };
        let severity = match severity {
            "error" | "fatal error" => Severity::Error,
            "warning" => Severity::Warning,
            "note" => {
                if let Some(last) = out.last_mut() {
                    add_note(last, file, number, message);
                }
                continue;
            }
            _ => continue,
        };
        out.push(Diagnostic {
            severity,
            file: Some(real_path(file)),
            line: number,
            column,
            message: message.to_owned(),
        });
    }
    out
}

fn add_note(diagnostic: &mut Diagnostic, file: &str, line: usize, note: &str) {
    if note.starts_with("searched in") {
        return;
    }
    let note = if file == COMMAND_LINE {
        tr!("this name is defined by the project settings").to_owned()
    } else {
        let file = Path::new(file).file_name().unwrap_or_default();
        format!("{note}: {}:{line}", file.to_string_lossy())
    };
    diagnostic.message = format!("{} ({note})", diagnostic.message);
}

fn real_path(file: &str) -> PathBuf {
    let path = PathBuf::from(file);
    system::canonicalize(&path).unwrap_or(path)
}

/// Labels, from the VICE format (`al 82f .sub:x`), then the numeric
/// constants, from the dump (`<file>:<line>:<column>: NAME = $1234`). Scopes
/// are written with dots.
fn parse_labels(labels: &str, dump: &str) -> Vec<Symbol> {
    let mut out: Vec<Symbol> = labels
        .lines()
        .filter_map(|line| {
            let (address, name) = line.strip_prefix("al ")?.split_once(" .")?;
            Some(Symbol {
                name: name.replace(':', "."),
                value: i64::from_str_radix(address, 16).ok()?,
                is_label: true,
            })
        })
        .collect();
    let known: std::collections::HashSet<String> = out.iter().map(|s| s.name.clone()).collect();
    out.extend(dump.lines().filter_map(|line| {
        let (file, _, _, rest) = place(line)?;
        let (name, value) = rest.split_once(" = ")?;
        if file == COMMAND_LINE || known.contains(name) {
            return None;
        }
        let value = match value.strip_prefix('$') {
            Some(hex) => i64::from_str_radix(hex, 16),
            None => value.parse(),
        };
        Some(Symbol {
            name: name.to_owned(),
            value: value.ok()?,
            is_label: false,
        })
    }));
    out
}

/// Path of a header of the listing, in quotes when it has a space or a
/// character of its own.
fn unquote(name: &str) -> String {
    let Some(inner) = name.strip_prefix('"').and_then(|n| n.strip_suffix('"')) else {
        return name.to_owned();
    };
    let mut out = String::new();
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        match chars.peek() {
            Some(&next @ ('"' | '\\')) if c == '\\' => {
                out.push(next);
                chars.next();
            }
            _ => out.push(c),
        }
    }
    out
}

/// Reads a listing made with `--line-numbers`. Columns are separated by
/// tabs and named by the header; `PC` is only there when some code runs
/// elsewhere than where it is stored (`.logical`):
///
/// ```text
/// ;Line  ;Offset  ;PC   ;Hex         ;Monitor   ;Source
/// :1     ;******  Processing input file: /p/main.asm
/// 8      .080d          a9 00        lda #$00   start lda #0
/// 2:2    .0815          a2 05        ldx #$05   ldx #5       (line 2 of file 2)
/// 29     >0832          01 02 03 04                          (data)
///        >0842          05                                   (its next bytes)
/// ```
fn parse_listing(text: &str) -> DebugInfo {
    let mut info = DebugInfo::default();
    let (mut pc_column, mut hex_column) = (None, 2);
    let mut file = 0;
    // Offset and address where the last range starts, for its next bytes.
    let mut start = (0u32, 0u32);
    let mut open = false;
    for line in text.lines() {
        let columns: Vec<&str> = line.split('\t').collect();
        if columns[0] == ";Line" {
            let find = |name: &str| columns.iter().position(|c| *c == name);
            pc_column = find(";PC");
            hex_column = find(";Hex").unwrap_or(hex_column);
            continue;
        }
        let Some(second) = columns.get(1) else {
            continue;
        };
        if let Some(header) = second.strip_prefix(";******  ") {
            open = false;
            let Some(index) = columns[0]
                .strip_prefix(':')
                .and_then(|n| n.parse::<usize>().ok())
                .and_then(|n| n.checked_sub(1))
            else {
                continue;
            };
            file = index;
            let name = ["Processing input file: ", "Processing file: "]
                .iter()
                .find_map(|title| header.strip_prefix(title));
            if let Some(name) = name {
                if info.sources.len() <= index {
                    info.sources.resize(index + 1, PathBuf::new());
                }
                info.sources[index] = real_path(&unquote(name));
            }
            continue;
        }
        // Every line may tell a change of file, even without bytes.
        let number = columns[0].split_once(':').map_or(columns[0], |(n, f)| {
            if let Some(index) = f.parse::<usize>().ok().and_then(|f| f.checked_sub(1)) {
                file = index;
            }
            n
        });
        let Some(offset) = second
            .strip_prefix(['.', '>'])
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        else {
            // "...repeated 17 times (272 bytes)...": more bytes follow.
            open &= columns[0].is_empty();
            continue;
        };
        let size = columns
            .get(hex_column)
            .map_or(0, |hex| hex.split_whitespace().count()) as u32;
        if size == 0 {
            open = false;
            continue;
        }
        if number.is_empty() {
            if open && let Some(last) = info.ranges.last_mut() {
                let end = start.1 + offset.saturating_sub(start.0) + size - 1;
                last.end = u16::try_from(end).unwrap_or(u16::MAX);
            }
            continue;
        }
        let address = pc_column
            .and_then(|c| columns.get(c))
            .and_then(|pc| u32::from_str_radix(pc, 16).ok())
            .unwrap_or(offset);
        open = false;
        if let (Ok(line), Ok(first)) = (number.parse(), u16::try_from(address)) {
            info.ranges.push(LineRange {
                start: first,
                end: u16::try_from(address + size - 1).unwrap_or(u16::MAX),
                file,
                line,
            });
            start = (offset, address);
            open = true;
        }
    }
    info
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_and_their_notes() {
        let text = "/p/a.asm:2:14: error: too large for a 8 bit unsigned integer int '300'\n\
                    In file included from /p/a.asm:7:9:\n\
                    C:\\p\\b.asm:9:13: error: not defined symbol 'nope'\n\
                    /p/a.asm:7:9: note: searched in this scope and in all it's parents\n\
                    /p/a.asm:3:1: error: duplicate definition 'PAL'\n\
                    <command line>:1:1: note: original definition of 'PAL' was here\n\
                    /p/a.asm:4:1: error: duplicate definition 'x'\n\
                    /p/c.asm:1:1: note: original definition of 'x' was here\n\
                    /p/a.asm:8:2: warning: x: y\n\
                    /p/a.asm:11:18: fatal error: can't open file 'm.asm': No such file\n\
                    64tass: fatal error: can't open file 'z'\n";
        let found = parse_messages(text);
        let short: Vec<(Severity, usize, usize, &str)> = found
            .iter()
            .map(|d| (d.severity, d.line, d.column, d.message.as_str()))
            .collect();
        use Severity::{Error, Warning};
        assert_eq!(
            short,
            [
                (
                    Error,
                    2,
                    14,
                    "too large for a 8 bit unsigned integer int '300'"
                ),
                (Error, 9, 13, "not defined symbol 'nope'"),
                (
                    Error,
                    3,
                    1,
                    "duplicate definition 'PAL' (this name is defined by the project settings)"
                ),
                (
                    Error,
                    4,
                    1,
                    "duplicate definition 'x' (original definition of 'x' was here: c.asm:1)"
                ),
                (Warning, 8, 2, "x: y"),
                (Error, 11, 18, "can't open file 'm.asm': No such file"),
                (Error, 0, 0, "can't open file 'z'"),
            ]
        );
        assert_eq!(found[1].file, Some(PathBuf::from("C:\\p\\b.asm")));
        assert_eq!(found[6].file, None);
    }

    #[test]
    fn labels_and_constants() {
        let symbols = parse_labels(
            "al 82f .sub\nal 831 .sub:x\n",
            "/p/m.asm:36:1: CONST = 5\n/p/m.asm:25:1: sub = $082f\n/p/m.asm:27:1: sub.x = $0831\n\
             /p/m.asm:17:14: i := 2\n/p/m.asm:37:1: name = \"abc\"\n<command line>:1:1: PAL = true\n",
        );
        let found: Vec<(&str, i64, bool)> = symbols
            .iter()
            .map(|s| (s.name.as_str(), s.value, s.is_label))
            .collect();
        assert_eq!(
            found,
            [
                ("sub", 0x82f, true),
                ("sub.x", 0x831, true),
                ("CONST", 5, false)
            ]
        );
    }

    #[test]
    fn listing_with_macros_data_and_moved_code() {
        let text = "\n; 64tass listing file\n\n\
            ;Line\t;Offset\t;PC\t;Hex\t\t;Monitor\t;Source\n\n\
            \t=true\t\t\t\t\t\tPAL=true\n\n\
            :1\t;******  Processing input file: /no/main.asm\n\n\
            8\t.080d\t\ta9 00\t\tlda #$00\tstart   lda #0\n\n\
            :2\t;******  Processing file: \"/no/b \\\"c.asm\"\n\n\
            1\t.080f\t\t60\t\trts\t\t        rts\n\n\
            :1\t;******  Return to file: /no/main.asm\n\n\
            2:2\t.0815\t\ta2 05\t\tldx #$05\t        ldx #5\n\
            3\t.0817\t\tca\t\tdex\t\t-       dex\n\
            17:1\t.0821\t\t8d 00 04\tsta $0400\t        sta $0400+i\n\
            25\t.082f\t\t\t\t\tsub     .proc\n\
            29\t>0832\t\t01 02 03 04 05 06 07 08\t\tdata    .byte 1\n\
            \t;\t\t...repeated 17 times (272 bytes)...\n\
            \t>094a\t\t09 0a\n\
            34\t.0896\tc000\tad 00 c0\tlda $c000\trel     lda rel\n";
        let info = parse_listing(text);
        assert_eq!(
            info.sources,
            [
                PathBuf::from("/no/main.asm"),
                PathBuf::from("/no/b \"c.asm")
            ]
        );
        let ranges: Vec<(u16, u16, usize, usize)> = info
            .ranges
            .iter()
            .map(|r| (r.start, r.end, r.file, r.line))
            .collect();
        assert_eq!(
            ranges,
            [
                (0x80d, 0x80e, 0, 8),
                (0x80f, 0x80f, 1, 1),
                (0x815, 0x816, 1, 2),
                (0x817, 0x817, 1, 3),
                (0x821, 0x823, 0, 17),
                (0x832, 0x94b, 0, 29),
                (0xc000, 0xc002, 0, 34),
            ]
        );
    }

    #[test]
    fn every_project_symbol_has_a_value() {
        let defines = ["NTSC", "PLUS4", "TED"].map(str::to_owned);
        let symbols = project_symbols(&defines);
        let on: Vec<&str> = symbols
            .iter()
            .filter(|(_, on)| *on)
            .map(|(n, _)| n.as_str())
            .collect();
        assert_eq!(on, ["NTSC", "TED", "PLUS4"]);
        assert_eq!(symbols.len(), 7, "{symbols:?}");
    }
}
