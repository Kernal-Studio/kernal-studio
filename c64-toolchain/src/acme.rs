//! ACME, an external assembler run as a subprocess (decision 0057).
//!
//! Its messages come from its error output, the lines and addresses from the
//! listing (`--report`), the only output that links them, and the global
//! symbols from the symbol list. Reference version: ACME 0.97.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use c64_i18n::tr;

use crate::debuginfo::{DebugInfo, LineRange};
use crate::{BuildOutput, Diagnostic, Severity, Symbol, prepare_output, system, unexplained};

/// Name of the program, looked up in the PATH when no path is set.
pub const PROGRAM: &str = "acme";

/// Older versions ACME can behave like (`--dialect`), each with the last
/// version that behaves the same.
pub const DIALECTS: &[(&str, &str)] = &[
    ("0.95.2", "0.96.5"),
    ("0.94.12", "0.95.1"),
    ("0.94.8", "0.94.11"),
    ("0.94.6", "0.94.7"),
    ("0.86", "0.94.5"),
    ("0.85", "0.85"),
];

/// Where ACME is, and the option that depends on the project.
#[derive(Debug, Clone)]
pub struct Acme {
    pub program: PathBuf,
    /// Version whose behaviour is wanted ([`DIALECTS`]); `None`: its own.
    pub dialect: Option<String>,
}

impl Acme {
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            dialect: None,
        }
    }

    fn command(&self) -> Command {
        let mut command = system::command(&self.program);
        // The illegal opcodes, as the other assemblers.
        command.args(["--cpu", "6510"]);
        if let Some(dialect) = &self.dialect {
            command.arg("--dialect").arg(dialect);
        }
        command
    }

    fn cannot_run(&self, error: &std::io::Error) -> String {
        if error.kind() == std::io::ErrorKind::NotFound {
            return tr!(
                "ACME not found: {path} (see File ▸ Settings ▸ Tools ▸ Assembler)",
                path = self.program.display()
            );
        }
        tr!(
            "Cannot run {program}: {error}",
            program = self.program.display(),
            error = error
        )
    }

    /// Version announced by the program ("ACME 0.97"), or the reason of the
    /// failure.
    pub fn version(&self) -> Result<String, String> {
        let output = system::command(&self.program)
            .arg("--version")
            .output()
            .map_err(|e| self.cannot_run(&e))?;
        let text = String::from_utf8_lossy(&output.stdout);
        // `This is ACME, release 0.97 ("Zem"), 16 Nov 2025`
        text.lines()
            .find_map(|l| l.strip_prefix("This is ACME, release "))
            .and_then(|l| l.split([' ', ',']).next())
            .map(|version| format!("ACME {version}"))
            .ok_or_else(|| {
                tr!(
                    "this program is not ACME ({path})",
                    path = self.program.display()
                )
            })
    }

    /// Assembles `source`; the PRG, the listing and the symbols go to
    /// `out_dir`, named after the source file, whatever `!to` says. Each of
    /// `defines` is a symbol worth 1; the others stay undefined, for `!ifdef`.
    pub fn assemble_with(
        &self,
        source: &Path,
        out_dir: &Path,
        defines: &[String],
    ) -> Result<BuildOutput, String> {
        let (out_dir, stem) = prepare_output(source, out_dir)?;
        let file = |ext: &str| out_dir.join(stem).with_extension(ext);
        let prg = file("prg");
        let listing = file("lst");
        let list = file("symbols.txt");
        // ACME looks for every file from the folder where it runs.
        let folder = match source.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };
        let folder = system::canonicalize(folder)
            .map_err(|e| tr!("{path}: {error}", path = folder.display(), error = e))?;

        let output = self
            .command()
            .args(["-v2", "--maxerrors", "100", "--format", "cbm"])
            .args(defines.iter().map(|name| format!("-D{name}=1")))
            .arg("--outfile")
            .arg(&prg)
            .arg("--report")
            .arg(&listing)
            .arg("--symbollist")
            .arg(&list)
            .arg(source.file_name().unwrap_or(source.as_os_str()))
            .current_dir(&folder)
            .output()
            .map_err(|e| self.cannot_run(&e))?;

        let read = |path: &Path| {
            std::fs::read(path)
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .unwrap_or_default()
        };
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        let log = format!("{stdout}{stderr}");
        let mut diagnostics = parse_messages(&stderr, &folder);
        let success = output.status.success() && prg.is_file();
        if !success && !diagnostics.iter().any(|d| d.severity == Severity::Error) {
            diagnostics.push(unexplained("ACME", &log, output.status));
        }
        let (mut symbols, mut debug) = (Vec::new(), None);
        if success {
            let list = read(&list);
            let mut known: HashMap<(String, Option<u32>), Option<u32>> = HashMap::new();
            let run_address = |expr: &str, at: u32| {
                let key = (expr.to_owned(), expr.contains('*').then_some(at));
                *known
                    .entry(key)
                    .or_insert_with(|| self.value_of(expr, at, &list, &file("probe")))
            };
            let escapes = self.dialect.is_none();
            let found = Listing::read(
                &read(&listing),
                &folder,
                &segments(&stdout),
                escapes,
                run_address,
            );
            symbols = parse_symbols(&list, &found.constants, defines);
            diagnostics.extend(found.unknown.into_iter().map(|(file, line)| {
                Diagnostic {
                    severity: Severity::Warning,
                    file: Some(file),
                    line,
                    column: 1,
                    message: tr!(
                        "The address of this !pseudopc block uses a local name: no breakpoint \
                         nor stepping inside."
                    )
                    .to_owned(),
                }
            }));
            debug = Some(found.info);
        }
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

    /// Value of an expression of the source at the address `at`, computed by
    /// ACME itself from the symbols of the build (`list`). The listing does
    /// not give the address of a `!pseudopc` block. `None` if the expression
    /// uses a local name.
    fn value_of(&self, expr: &str, at: u32, list: &str, file: &Path) -> Option<u32> {
        let source = file.with_extension("probe.a");
        let result = file.with_extension("probe.bin");
        let text = format!("{list}\n*=0\n!pseudopc {at} {{\n!le32 ({expr})\n}}\n");
        std::fs::write(&source, text).ok()?;
        let output = self
            .command()
            .args(["--format", "plain", "--outfile"])
            .arg(&result)
            .arg(&source)
            .output();
        let bytes = std::fs::read(&result);
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_file(&result);
        if !output.ok()?.status.success() {
            return None;
        }
        Some(u32::from_le_bytes(bytes.ok()?.try_into().ok()?))
    }
}

/// Path of a file as ACME names it.
fn real_path(folder: &Path, file: &str) -> PathBuf {
    let path = folder.join(file);
    system::canonicalize(&path).unwrap_or(path)
}

/// Said when the source chooses its output files (`!to`, `!symbollist`): the
/// IDE does, no need to tell.
const NOT_USEFUL: &[&str] = &[
    "Output file name already chosen.",
    "Symbol list file name already chosen.",
];

/// Reads the messages, `<severity> - File <file>, line <line> (<zone>): <message>`.
/// Those of level "Info" complete the message above them. ACME repeats the
/// warnings at each pass.
fn parse_messages(text: &str, folder: &Path) -> Vec<Diagnostic> {
    let mut out: Vec<Diagnostic> = Vec::new();
    for line in text.lines() {
        let Some((severity, place)) = line.split_once(" - File ") else {
            // "Error: Cannot open toplevel file "x"."
            if let Some(message) = line.strip_prefix("Error: ") {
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
        // The name of the file may hold ", line ".
        let found = place.match_indices(", line ").find_map(|(at, sign)| {
            let rest = &place[at + sign.len()..];
            let (number, rest) = rest.split_once(" (")?;
            let (_, message) = rest.split_once("): ")?;
            Some((&place[..at], number.parse::<usize>().ok()?, message))
        });
        let Some((file, number, message)) = found else {
            continue;
        };
        let severity = match severity {
            "Error" | "Serious error" => Severity::Error,
            "Warning" => Severity::Warning,
            _ => {
                if let Some(last) = out.last_mut() {
                    add_note(last, file, number, message);
                }
                continue;
            }
        };
        if NOT_USEFUL.contains(&message) {
            continue;
        }
        let message = ["!error: ", "!serious: ", "!warn: "]
            .iter()
            .find_map(|own| message.strip_prefix(own))
            .unwrap_or(message);
        let new = Diagnostic {
            severity,
            file: Some(real_path(folder, file)),
            line: number,
            // ACME gives no column.
            column: 1,
            message: message.to_owned(),
        };
        if !out.contains(&new) {
            out.push(new);
        }
    }
    out
}

fn add_note(diagnostic: &mut Diagnostic, file: &str, line: usize, note: &str) {
    let note = if file.contains("SYMBOL=VALUE") {
        tr!("this name is defined by the project settings").to_owned()
    } else if note.starts_with("...called from here") || note.starts_with("Previous definition") {
        let note = note.trim_matches('.');
        let file = Path::new(file).file_name().unwrap_or_default();
        format!("{note}: {}:{line}", file.to_string_lossy())
    } else {
        // `!info` of the source: in the log.
        return;
    };
    // A macro called from another gives several.
    if !diagnostic.message.ends_with(')') {
        diagnostic.message = format!("{} ({note})", diagnostic.message);
    }
}

/// Global symbols, from the symbol list (`<tab>name<tab>= $837<tab>; unused`).
/// It does not tell the labels from the `constants`.
fn parse_symbols(list: &str, constants: &HashSet<String>, defines: &[String]) -> Vec<Symbol> {
    list.lines()
        .filter_map(|line| {
            let (name, value) = line.split_once('=')?;
            // `!addr` may come before.
            let name = name.split_whitespace().next_back()?;
            let value = value.split(';').next()?.trim();
            let (sign, value) = match value.strip_prefix('-') {
                Some(value) => (-1, value),
                None => (1, value),
            };
            let value = match value.strip_prefix('$') {
                Some(hex) => i64::from_str_radix(hex, 16),
                None => value.parse(),
            };
            (!defines.iter().any(|d| d == name)).then_some(Symbol {
                name: name.to_owned(),
                value: sign * value.ok()?,
                is_label: !constants.contains(name),
            })
        })
        .collect()
}

/// Segments of the last pass (`-v2`), as (start, address after the end):
/// `Segment size is 37 (0x0025) bytes (0x3000 - 0x3025 exclusive).`
fn segments(log: &str) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    for line in log.lines() {
        if line.starts_with("Pass ") {
            out.clear();
        }
        let range = line
            .strip_prefix("Segment size is ")
            .and_then(|l| l.rsplit_once('('))
            .and_then(|(_, range)| range.strip_suffix(" exclusive)."))
            .and_then(|range| range.split_once(" - "));
        if let Some((start, end)) = range {
            let hex = |s: &str| u32::from_str_radix(s.trim_start_matches("0x"), 16).ok();
            out.extend(hex(start).zip(hex(end)));
        }
    }
    out
}

/// What a line of source does to the blocks, in order.
#[derive(Debug, PartialEq, Eq)]
enum Piece<'a> {
    /// A statement, or what comes before a `{`.
    Statement(&'a str),
    Open,
    Close,
}

/// Splits a line at its braces and colons, without its comment. `escapes`: a
/// backslash protects the next character of a string.
fn pieces(line: &str, escapes: bool) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut quote = None;
    let mut chars = line.char_indices().peekable();
    let mut end = line.len();
    while let Some((at, c)) = chars.next() {
        if let Some(q) = quote {
            if c == '\\' && escapes {
                chars.next();
            } else if c == q {
                quote = None;
            }
            continue;
        }
        let slashes = c == '/' && chars.peek().is_some_and(|(_, next)| *next == '/');
        match c {
            '"' | '\'' => quote = Some(c),
            ';' => {
                end = at;
                break;
            }
            _ if slashes => {
                end = at;
                break;
            }
            ':' | '{' | '}' => {
                out.push(Piece::Statement(line[start..at].trim()));
                start = at + 1;
                match c {
                    '{' => out.push(Piece::Open),
                    '}' => out.push(Piece::Close),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    out.push(Piece::Statement(line[start..end].trim()));
    out.retain(|p| *p != Piece::Statement(""));
    out
}

/// What follows the pseudo opcode `word` in a statement, after a label or not.
fn after<'a>(statement: &'a str, word: &str) -> Option<&'a str> {
    let at = statement.to_ascii_lowercase().find(word)?;
    let rest = &statement[at + word.len()..];
    (!rest.starts_with(|c: char| c.is_alphanumeric())).then(|| rest.trim())
}

/// Name given a value by a statement (`name = 5`, `!set name = 5`), or
/// counter of a loop.
fn constant(statement: &str) -> Option<&str> {
    let is_name = |c: char| c.is_alphanumeric() || c == '_';
    let first_name = |s: &str| s.find(|c| !is_name(c)).unwrap_or(s.len());
    if let Some(rest) = after(statement, "!for") {
        return Some(&rest[..first_name(rest)]);
    }
    // `!addr name = $d020` says that it is an address, as a label.
    let rest = after(statement, "!set").unwrap_or(statement);
    let (name, value) = rest.split_at(first_name(rest));
    let value = value.trim_start();
    (!name.is_empty() && value.starts_with('=') && !value.starts_with("==")).then_some(name)
}

/// Block open in a source file.
#[derive(Debug, Clone)]
enum Block {
    /// `!pseudopc`: its line and the expression of its address. `old`: without
    /// braces, up to `!realpc`.
    Moved {
        line: usize,
        expr: String,
        old: bool,
    },
    /// The code of a macro runs where it is called.
    Macro,
    Other,
}

/// A source file, as the listing shows it.
#[derive(Default)]
struct Source {
    open: Vec<Block>,
    /// `!pseudopc` blocks around the code of each line, the outer one first.
    /// Those around a macro do not count for its lines.
    lines: HashMap<usize, Vec<(usize, String)>>,
}

impl Source {
    /// Reads a line, the ones before it already read.
    fn add(&mut self, number: usize, text: &str, escapes: bool, constants: &mut HashSet<String>) {
        if self.lines.contains_key(&number) {
            return;
        }
        let mut around = None;
        let mut moved = None;
        let pieces = pieces(text, escapes);
        for (n, piece) in pieces.iter().enumerate() {
            match piece {
                Piece::Open => {}
                Piece::Close => {
                    // The old blocks inside end with it.
                    while let Some(Block::Moved { old: true, .. }) = self.open.last() {
                        self.open.pop();
                    }
                    self.open.pop();
                    continue;
                }
                Piece::Statement(s) => {
                    let braces = pieces.get(n + 1) == Some(&Piece::Open);
                    constants.extend(constant(s).map(str::to_owned));
                    if let Some(expr) = after(s, "!pseudopc") {
                        let block = Block::Moved {
                            line: number,
                            expr: expr.to_owned(),
                            old: !braces,
                        };
                        if !braces
                            && matches!(self.open.last(), Some(Block::Moved { old: true, .. }))
                        {
                            self.open.pop();
                        }
                        self.open.push(block);
                        moved = Some(self.around());
                        continue;
                    }
                    if after(s, "!realpc").is_some() {
                        if let Some(Block::Moved { old: true, .. }) = self.open.last() {
                            self.open.pop();
                        }
                        continue;
                    }
                    around.get_or_insert_with(|| self.around());
                    if braces {
                        self.open.push(match after(s, "!macro") {
                            Some(_) => Block::Macro,
                            None => Block::Other,
                        });
                        // A macro on one line.
                        around = Some(self.around());
                    }
                    continue;
                }
            }
            // A brace without a statement before (`else {` has one).
            if n == 0 || !matches!(pieces[n - 1], Piece::Statement(_)) {
                self.open.push(Block::Other);
            }
        }
        let around = moved.or(around).unwrap_or_else(|| self.around());
        self.lines.insert(number, around);
    }

    fn around(&self) -> Vec<(usize, String)> {
        let start = self.open.iter().rposition(|b| matches!(b, Block::Macro));
        self.open[start.map_or(0, |n| n + 1)..]
            .iter()
            .filter_map(|b| match b {
                Block::Moved { line, expr, .. } => Some((*line, expr.clone())),
                _ => None,
            })
            .collect()
    }
}

/// A file or a macro being listed.
struct Frame {
    file: usize,
    is_macro: bool,
    /// Last line listed, and its text.
    line: usize,
    text: String,
    /// Distance from where the code of each `!pseudopc` block is stored to
    /// where it runs, by line; `None` if it is not known.
    moved: HashMap<usize, Option<i64>>,
}

/// Bytes of a line. `size`: `None` when the listing only shows the first ones.
struct Row {
    offset: u32,
    size: Option<u32>,
    distance: i64,
    file: usize,
    line: usize,
}

/// What the listing tells.
#[derive(Default)]
struct Listing {
    info: DebugInfo,
    /// Names given a value, not labels.
    constants: HashSet<String>,
    /// `!pseudopc` blocks whose address could not be computed.
    unknown: Vec<(PathBuf, usize)>,
}

impl Listing {
    /// Reads a listing:
    ///
    /// ```text
    /// ; ******** Source: main.a
    ///     10                          +border 3
    ///
    /// ; ******** macro from lib/macros.a
    ///      2  0812 a903                lda #.c
    ///
    /// ; ******** Source: main.a
    ///     12  0817 0b080a009e323036... !byte $0b,$08,$0a,0,$9e,$32,$30,$36,$31
    /// ```
    ///
    /// The bytes of a loop are on the line where it ends, without its text.
    /// `run_address` gives the value of the expression of a `!pseudopc` found
    /// at an address.
    fn read(
        text: &str,
        folder: &Path,
        segments: &[(u32, u32)],
        escapes: bool,
        mut run_address: impl FnMut(&str, u32) -> Option<u32>,
    ) -> Self {
        let mut out = Self::default();
        let mut names: Vec<String> = Vec::new();
        let mut sources: Vec<Source> = Vec::new();
        let mut frames: Vec<Frame> = Vec::new();
        let mut rows: Vec<Row> = Vec::new();
        // "back" was just read: the end of a loop in the macro, or the return
        // from a macro it calls. The next line tells.
        let mut back = false;
        for line in text.lines() {
            if let Some(header) = line.strip_prefix("; ******** ") {
                back = header == "back";
                let (name, is_macro) = match header.split_once(": ") {
                    Some(("Source", name)) => (name, false),
                    _ => match header.strip_prefix("macro from ") {
                        Some(name) => (name, true),
                        None => continue,
                    },
                };
                let file = names.iter().position(|n| n == name).unwrap_or_else(|| {
                    names.push(name.to_owned());
                    sources.push(Source::default());
                    out.info.sources.push(real_path(folder, name));
                    names.len() - 1
                });
                let includes = frames.last().is_none_or(|f| {
                    ["!source", "!src"]
                        .iter()
                        .any(|w| after(&f.text, w).is_some())
                });
                let known = frames.iter().rposition(|f| !f.is_macro && f.file == file);
                match known {
                    // Back in a file, or the end of a loop in it.
                    Some(n) if !is_macro => frames.truncate(n + 1),
                    None if !is_macro && !includes => {}
                    _ => frames.push(Frame {
                        file,
                        is_macro,
                        line: 0,
                        text: String::new(),
                        moved: HashMap::new(),
                    }),
                }
                continue;
            }
            let Some((number, offset, hex, text)) = listed(line) else {
                continue;
            };
            if std::mem::take(&mut back) && !text.trim().is_empty() && frames.len() > 1 {
                frames.pop();
            }
            let depth = frames.len();
            let Some(frame) = frames.last_mut() else {
                continue;
            };
            let file = frame.file;
            sources[file].add(number, text, escapes, &mut out.constants);
            frame.line = number;
            if !text.trim().is_empty() {
                frame.text = text.to_owned();
                if after(text, "!pseudopc").is_some() {
                    // The block starts again, maybe elsewhere.
                    frame.moved.remove(&number);
                }
            }
            let Some(offset) = offset else {
                continue;
            };
            match distance(&mut frames, &sources, depth - 1, offset, &mut run_address) {
                Ok(distance) => rows.push(Row {
                    offset,
                    size: (!hex.ends_with("...")).then_some(hex.len() as u32 / 2),
                    distance,
                    file,
                    line: number,
                }),
                Err(place) => {
                    let place = (out.info.sources[place.0].clone(), place.1);
                    if !out.unknown.contains(&place) {
                        out.unknown.push(place);
                    }
                    // Its bytes still end those of the line before.
                    rows.push(Row {
                        offset,
                        size: Some(0),
                        distance: 0,
                        file,
                        line: number,
                    });
                }
            }
        }
        for (n, row) in rows.iter().enumerate() {
            let size = row.size.unwrap_or_else(|| {
                let shown = row.offset + SHOWN;
                let next = rows.get(n + 1).map(|r| r.offset);
                let segment = segments
                    .iter()
                    .filter(|(start, end)| *start <= row.offset && shown < *end)
                    .map(|(_, end)| *end)
                    .min();
                let ends = next.into_iter().chain(segment);
                ends.filter(|end| *end > shown).min().unwrap_or(shown) - row.offset
            });
            let start = i64::from(row.offset) + row.distance;
            let end = start + i64::from(size) - 1;
            if let (true, Ok(start), Ok(end)) = (
                size > 0,
                u16::try_from(start),
                u16::try_from(end.min(0xffff)),
            ) {
                out.info.ranges.push(LineRange {
                    start,
                    end,
                    file: row.file,
                    line: row.line,
                });
            }
        }
        out
    }
}

/// Bytes of a line shown by the listing.
const SHOWN: u32 = 8;

/// Number, address, bytes and text of a line of the listing, at fixed places:
/// `    10  0812 a903                lda #.c`.
fn listed(line: &str) -> Option<(usize, Option<u32>, &str, &str)> {
    let digits = line.trim_start();
    let end = digits.find(' ')?;
    let number = digits[..end].parse().ok()?;
    let rest = digits[end..].strip_prefix("  ")?;
    let offset = rest
        .get(..4)
        .and_then(|hex| u32::from_str_radix(hex, 16).ok());
    let hex = rest.get(5..24)?.trim();
    Some((number, offset, hex, rest.get(24..)?))
}

/// Distance from where the code of the line reached by the frame `n` is
/// stored, `offset`, to where it runs; or the file and the line of the
/// `!pseudopc` that does not tell.
fn distance(
    frames: &mut [Frame],
    sources: &[Source],
    n: usize,
    offset: u32,
    run_address: &mut impl FnMut(&str, u32) -> Option<u32>,
) -> Result<i64, (usize, usize)> {
    let (file, line) = (frames[n].file, frames[n].line);
    let none = Vec::new();
    let around = sources[file].lines.get(&line).unwrap_or(&none);
    // A macro runs where it is called, a file where it is included.
    let mut total = match n {
        0 => 0,
        _ if around.is_empty() => {
            return distance(frames, sources, n - 1, offset, run_address);
        }
        // An absolute address needs nothing from outside.
        _ => distance(frames, sources, n - 1, offset, run_address).unwrap_or(0),
    };
    for (line, expr) in around {
        let moved = *frames[n].moved.entry(*line).or_insert_with(|| {
            let at = u32::try_from(i64::from(offset) + total).ok()?;
            Some(i64::from(run_address(expr, at)?) - i64::from(offset))
        });
        total = moved.ok_or((file, *line))?;
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_and_their_notes() {
        let text = "Error - File bad, line 1.a, line 2 (Zone <untitled>): Number does not fit in 8 bits.\n\
            Warning - File main.a, line 2 (Zone <untitled>): Output file name already chosen.\n\
            Error - File lib/m.a, line 7 (Macro m): !error: in macro\n\
            Info - File bad.a, line 8 (Zone <untitled>): ...called from here.\n\
            Info - File bad.a, line 9 (Zone <untitled>): ...called from here.\n\
            Warning - File bad.a, line 12 (Zone <untitled>): !warn: careful: file x, line 3\n\
            Warning - File bad.a, line 12 (Zone <untitled>): !warn: careful: file x, line 3\n\
            Error - File d.a, line 1 (Zone <untitled>): Symbol already defined.\n\
            Info - File \"-D SYMBOL=VALUE\", line 1 (earlier section): Previous definition.\n\
            Serious error - File bad.a, line 13 (Zone a (b)): !serious: stop\n\
            Info - File bad.a, line 14 (Zone <untitled>): !info: x\n\
            Error: Cannot open toplevel file \"z\".\n\
            Writing output file \"x\".\n";
        let found = parse_messages(text, Path::new("/no"));
        let short: Vec<(Severity, usize, &str)> = found
            .iter()
            .map(|d| (d.severity, d.line, d.message.as_str()))
            .collect();
        use Severity::{Error, Warning};
        assert_eq!(
            short,
            [
                (Error, 2, "Number does not fit in 8 bits."),
                (Error, 7, "in macro (called from here: bad.a:8)"),
                (Warning, 12, "careful: file x, line 3"),
                (
                    Error,
                    1,
                    "Symbol already defined. (this name is defined by the project settings)"
                ),
                (Error, 13, "stop"),
                (Error, 0, "Cannot open toplevel file \"z\"."),
            ]
        );
        assert_eq!(found[0].file, Some(PathBuf::from("/no/bad, line 1.a")));
        assert_eq!(found[1].file, Some(PathBuf::from("/no/lib/m.a")));
        assert_eq!(found[5].file, None);
    }

    #[test]
    fn symbols_of_the_list() {
        let constants = HashSet::from(["const".to_owned(), "neg".to_owned()]);
        let symbols = parse_symbols(
            "\tstart\t= $80d\t; unused\n\tfl\t= 1.5000\t; ?\n\tconst\t= $2a\n!addr\tneg\t= -$2\n\tPAL\t= $1\n",
            &constants,
            &["PAL".to_owned()],
        );
        let found: Vec<(&str, i64, bool)> = symbols
            .iter()
            .map(|s| (s.name.as_str(), s.value, s.is_label))
            .collect();
        assert_eq!(
            found,
            [
                ("start", 0x80d, true),
                ("const", 42, false),
                ("neg", -2, false)
            ]
        );
    }

    #[test]
    fn names_given_a_value() {
        for (statement, name) in [
            ("x = 5", Some("x")),
            ("!set y=y+1", Some("y")),
            ("!addr z = $d020", None),
            ("!for i, 1, 3", Some("i")),
            ("x lda #1", None),
            ("!if x = 5", None),
            ("x == 5", None),
            ("*= $1000", None),
        ] {
            assert_eq!(constant(statement), name, "{statement}");
        }
    }

    #[test]
    fn lines_split_into_statements() {
        use Piece::*;
        assert_eq!(
            pieces("a: !if x { !text \"}\\\"{\" ; }", true),
            [
                Statement("a"),
                Statement("!if x"),
                Open,
                Statement("!text \"}\\\"{\"")
            ]
        );
        assert_eq!(pieces("} // {", true), [Close]);
        assert_eq!(
            pieces("!tx \"\\\" }", false),
            [Statement("!tx \"\\\""), Close]
        );
    }

    #[test]
    fn segments_of_the_last_pass() {
        let log = "Pass 1:\nSegment size is 1 (0x0001) bytes (0x1000 - 0x1001 exclusive).\n\
                   Pass 2:\nSegment size is 256 (0x0100) bytes (0x2000 - 0x2100 exclusive).\n";
        assert_eq!(segments(log), [(0x2000, 0x2100)]);
    }

    /// (first address, last one, file, line).
    fn ranges(listing: &Listing) -> Vec<(u16, u16, usize, usize)> {
        let ranges = listing.info.ranges.iter();
        ranges.map(|r| (r.start, r.end, r.file, r.line)).collect()
    }

    fn read(text: &str) -> Listing {
        let segments = [(0x0801, 0x0900), (0x2000, 0x2131)];
        Listing::read(
            text,
            Path::new("/no"),
            &segments,
            true,
            |expr, at| match expr {
                "* + 1" => Some(at + 1),
                e if e.contains('.') => None,
                e => u32::from_str_radix(e.trim_start_matches('$'), 16).ok(),
            },
        )
    }

    #[test]
    fn listing_with_files_macros_and_loops() {
        let found = read(
            "\n; ******** Source: main.a\n\
             \x20    1                          !source \"m.a\"\n\
             \n; ******** Source: m.a\n\
             \x20    1                          !macro in { nop\n\
             \x20    2                          }\n\
             \x20    3                          !macro out {\n\
             \n; ******** Source: main.a\n\
             \x20    2                          \t+out\n\
             \n; ******** macro from m.a\n\
             \x20    4  0801 e8                  inx\n\
             \x20    5                           +in\n\
             \n; ******** macro from m.a\n\
             \x20    1  0802 ea                 \n\
             \n; ******** back\n\
             \x20    6  0803 c8                  iny\n\
             \x20    7                           !for .i,1,2 {\n\
             \n; ******** back\n\
             \x20    8  0804 eaea               \n\
             \x20    9  0806 18                  clc\n\
             \n; ******** Source: main.a\n\
             \x20    3  0807 0102030405060708...\t!byte 1,2,3,4,5,6,7,8,9\n\
             \x20    4  0810 60                 \trts\n\
             \x20    5  2000 0101010101010101...\t!fill 305, 1\n\
             \n; ******** done\n",
        );
        assert_eq!(
            found.info.sources,
            [PathBuf::from("/no/main.a"), PathBuf::from("/no/m.a")]
        );
        assert_eq!(
            ranges(&found),
            [
                (0x801, 0x801, 1, 4),
                (0x802, 0x802, 1, 1),
                (0x803, 0x803, 1, 6),
                (0x804, 0x805, 1, 8),
                (0x806, 0x806, 1, 9),
                (0x807, 0x80f, 0, 3),
                (0x810, 0x810, 0, 4),
                (0x2000, 0x2130, 0, 5),
            ]
        );
    }

    #[test]
    fn code_that_runs_elsewhere() {
        let found = read(
            "\n; ******** Source: main.a\n\
             \x20    1                          !pseudopc $c000 {\n\
             \x20    2                          !macro m { nop }\n\
             \x20    3  1000 ea                 \tnop\n\
             \x20    4                          \t+m\n\
             \n; ******** macro from main.a\n\
             \x20    2  1001 ea                 \n\
             \n; ******** Source: main.a\n\
             \x20    5                          \t!pseudopc $e000 {\n\
             \x20    6  1002 ea                 \tnop\n\
             \x20    7                          \t}\n\
             \x20    8  1003 60                 \trts }\n\
             \x20    9                          \t+m\n\
             \n; ******** macro from main.a\n\
             \x20    2  1004 ea                 \n\
             \n; ******** Source: main.a\n\
             \x20   10  1005 ea                 \t!pseudopc * + 1 { nop }\n\
             \x20   11                          !pseudopc .there {\n\
             \x20   12  1006 ea                 \tnop\n\
             \x20   13                          }\n\
             \x20   14                          !pseudopc $c100\n\
             \x20   15  1007 ea                 \tnop\n\
             \x20   16                          !realpc\n\
             \x20   17  1008 ea                 \tnop\n",
        );
        assert_eq!(
            ranges(&found),
            [
                (0xc000, 0xc000, 0, 3),
                (0xc001, 0xc001, 0, 2),
                (0xe000, 0xe000, 0, 6),
                (0xc003, 0xc003, 0, 8),
                (0x1004, 0x1004, 0, 2),
                (0x1006, 0x1006, 0, 10),
                (0xc100, 0xc100, 0, 15),
                (0x1008, 0x1008, 0, 17),
            ]
        );
        assert_eq!(found.unknown, [(PathBuf::from("/no/main.a"), 11)]);
    }
}
