//! BASIC V2: turns a `.bas` text file into a tokenized program, as the
//! machine does for each line typed, so that it can be loaded at $0801 and
//! started with `RUN` (see `docs/decisions/0027-basic-programs.md`).
//! BASIC 7.0 of the C128 ([`Dialect::V7`], decision 0021) is tokenized the
//! same way, for $1C01, and BASIC 3.5 of the C16 and Plus/4
//! ([`Dialect::V35`], decision 0027) for $1001.
//!
//! Keywords are found like the ROM does ($A57C): the first one of the table
//! that matches, with or without spaces around it, except in strings, after
//! `REM` and in `DATA`. BASIC 7.0 looks in its two tables of two-byte tokens
//! (prefixes $FE, then $CE) before the one-byte table: `DOPEN` is not `DO`.
//!
//! The program is then checked ([`check`]), so that its errors show before
//! it runs; the arguments of the statements BASIC 3.5 and 7.0 add are not
//! checked yet.

mod check;
pub mod inspect;

use std::collections::BTreeMap;
use std::path::Path;

use c64_i18n::tr;

use crate::{BasicLine, BuildOutput, DebugInfo, Diagnostic, Severity};

/// Which BASIC a program is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dialect {
    /// BASIC V2 of the C64.
    #[default]
    V2,
    /// BASIC 7.0 of the C128.
    V7,
    /// BASIC 3.5 of the C16 and Plus/4: the one-byte tokens of BASIC 7.0,
    /// with `RLUM` at $CE and no two-byte token.
    V35,
}

impl Dialect {
    /// Start of the BASIC programs.
    pub fn start(self) -> usize {
        match self {
            Dialect::V2 => 0x0801,
            Dialect::V7 => 0x1c01,
            Dialect::V35 => 0x1001,
        }
    }

    /// BASIC 3.5 or 7.0: the keywords from $CC.
    fn extended(self) -> bool {
        self != Dialect::V2
    }

    /// End of the memory for the program text (start of the ROM, or of the
    /// MMU registers for BASIC 7.0, whose variables are in bank 1, or of
    /// the Plus/4's I/O; a C16 has less RAM, which the build cannot know).
    fn memory_end(self) -> usize {
        match self {
            Dialect::V2 => 0xa000,
            Dialect::V7 => 0xff00,
            Dialect::V35 => 0xfd00,
        }
    }

    /// Name in the build log.
    fn name(self) -> &'static str {
        match self {
            Dialect::V2 => "BASIC V2",
            Dialect::V7 => "BASIC 7.0",
            Dialect::V35 => "BASIC 3.5",
        }
    }
}
/// Highest line number accepted by the ROM.
const MAX_LINE_NUMBER: u32 = 63999;
/// Tokenized length of a line: with its header and its end, BASIC scans it
/// with an 8-bit index.
const MAX_LINE_LENGTH: usize = 250;

const DATA: u8 = 0x83;
const REM: u8 = 0x8f;
const PRINT: u8 = 0x99;
const PI: u8 = 0xff;

/// Keywords in the order of the ROM table; the first one is token $80.
#[rustfmt::skip]
const KEYWORDS: [&str; 76] = [
    "END", "FOR", "NEXT", "DATA", "INPUT#", "INPUT", "DIM", "READ", "LET", "GOTO", "RUN", "IF",
    "RESTORE", "GOSUB", "RETURN", "REM", "STOP", "ON", "WAIT", "LOAD", "SAVE", "VERIFY", "DEF",
    "POKE", "PRINT#", "PRINT", "CONT", "LIST", "CLR", "CMD", "SYS", "OPEN", "CLOSE", "GET", "NEW",
    "TAB(", "TO", "FN", "SPC(", "THEN", "NOT", "STEP", "+", "-", "*", "/", "^", "AND", "OR", ">",
    "=", "<", "SGN", "INT", "ABS", "USR", "FRE", "POS", "SQR", "RND", "LOG", "EXP", "COS", "SIN",
    "TAN", "ATN", "PEEK", "LEN", "STR$", "VAL", "ASC", "CHR$", "LEFT$", "RIGHT$", "MID$", "GO",
];

/// One-byte keywords of BASIC 7.0 after those of BASIC V2, from token $CC;
/// `""` for $CE and $FE, the prefixes of the two-byte tokens.
#[rustfmt::skip]
const KEYWORDS_V7: [&str; 51] = [
    "RGR", "RCLR", "", "JOY", "RDOT", "DEC", "HEX$", "ERR$", "INSTR", "ELSE", "RESUME", "TRAP",
    "TRON", "TROFF", "SOUND", "VOL", "AUTO", "PUDEF", "GRAPHIC", "PAINT", "CHAR", "BOX", "CIRCLE",
    "GSHAPE", "SSHAPE", "DRAW", "LOCATE", "COLOR", "SCNCLR", "SCALE", "HELP", "DO", "LOOP", "EXIT",
    "DIRECTORY", "DSAVE", "DLOAD", "HEADER", "SCRATCH", "COLLECT", "COPY", "RENAME", "BACKUP",
    "DELETE", "RENUMBER", "KEY", "MONITOR", "USING", "UNTIL", "WHILE", "",
];

/// One-byte keywords of BASIC 3.5 after those of BASIC V2, from token $CC:
/// those of BASIC 7.0, with `RLUM` where BASIC 7.0 has its prefix $CE.
#[rustfmt::skip]
const KEYWORDS_V35: [&str; 50] = [
    "RGR", "RCLR", "RLUM", "JOY", "RDOT", "DEC", "HEX$", "ERR$", "INSTR", "ELSE", "RESUME", "TRAP",
    "TRON", "TROFF", "SOUND", "VOL", "AUTO", "PUDEF", "GRAPHIC", "PAINT", "CHAR", "BOX", "CIRCLE",
    "GSHAPE", "SSHAPE", "DRAW", "LOCATE", "COLOR", "SCNCLR", "SCALE", "HELP", "DO", "LOOP", "EXIT",
    "DIRECTORY", "DSAVE", "DLOAD", "HEADER", "SCRATCH", "COLLECT", "COPY", "RENAME", "BACKUP",
    "DELETE", "RENUMBER", "KEY", "MONITOR", "USING", "UNTIL", "WHILE",
];

/// Functions of BASIC 7.0 after the prefix $CE, from $CE02.
#[rustfmt::skip]
const KEYWORDS_CE: [&str; 9] = [
    "POT", "BUMP", "PEN", "RSPPOS", "RSPRITE", "RSPCOLOR", "XOR", "RWINDOW", "POINTER",
];

/// Statements of BASIC 7.0 after the prefix $FE, from $FE02 (`""`: places
/// the ROM leaves unused).
#[rustfmt::skip]
const KEYWORDS_FE: [&str; 37] = [
    "BANK", "FILTER", "PLAY", "TEMPO", "MOVSPR", "SPRITE", "SPRCOLOR", "RREG", "ENVELOPE", "SLEEP",
    "CATALOG", "DOPEN", "APPEND", "DCLOSE", "BSAVE", "BLOAD", "RECORD", "CONCAT", "DVERIFY",
    "DCLEAR", "SPRSAV", "COLLISION", "BEGIN", "BEND", "WINDOW", "BOOT", "WIDTH", "SPRDEF", "QUIT",
    "STASH", "", "FETCH", "", "SWAP", "OFF", "FAST", "SLOW",
];

/// Names accepted between braces in a string: those of `petcat`, and longer
/// ones for the abbreviated names.
#[rustfmt::skip]
const CONTROLS: &[(&str, u8)] = &[
    ("CLR", 0x93), ("HOME", 0x13), ("UP", 0x91), ("DOWN", 0x11), ("LEFT", 0x9d),
    ("RGHT", 0x1d), ("RIGHT", 0x1d), ("RVON", 0x12), ("RVOF", 0x92), ("RVOFF", 0x92),
    ("DEL", 0x14), ("INST", 0x94), ("SWLC", 0x0e), ("SWUC", 0x8e),
    ("BLK", 0x90), ("BLACK", 0x90), ("WHT", 0x05), ("WHITE", 0x05), ("RED", 0x1c),
    ("CYN", 0x9f), ("CYAN", 0x9f), ("PUR", 0x9c), ("PURPLE", 0x9c), ("GRN", 0x1e),
    ("GREEN", 0x1e), ("BLU", 0x1f), ("BLUE", 0x1f), ("YEL", 0x9e), ("YELLOW", 0x9e),
    ("ORNG", 0x81), ("ORANGE", 0x81), ("BRN", 0x95), ("BROWN", 0x95), ("LRED", 0x96),
    ("GRY1", 0x97), ("GRY2", 0x98), ("LGRN", 0x99), ("LBLU", 0x9a), ("GRY3", 0x9b),
    ("F1", 0x85), ("F3", 0x86), ("F5", 0x87), ("F7", 0x88),
    ("F2", 0x89), ("F4", 0x8a), ("F6", 0x8b), ("F8", 0x8c),
];

/// Builds `source` into `out_dir` (`main.bas` → `main.prg`).
pub fn build(source: &Path, out_dir: &Path) -> Result<BuildOutput, String> {
    build_for(source, out_dir, Dialect::V2)
}

/// [`build`] for a BASIC dialect.
pub fn build_for(source: &Path, out_dir: &Path, dialect: Dialect) -> Result<BuildOutput, String> {
    let (out_dir, stem) = crate::prepare_output(source, out_dir)?;
    let path = out_dir.join(stem).with_extension("prg");
    let error = |p: &Path, e: std::io::Error| tr!("{path}: {error}", path = p.display(), error = e);
    let source = crate::system::canonicalize(source).map_err(|e| error(source, e))?;
    let bytes = std::fs::read(&source).map_err(|e| error(&source, e))?;

    let program = tokenize_for(&String::from_utf8_lossy(&bytes), dialect);
    let success = program.is_valid();
    let diagnostics: Vec<_> = program
        .problems
        .into_iter()
        .map(|p| Diagnostic {
            severity: p.severity,
            file: Some(source.clone()),
            line: p.line,
            column: p.column,
            message: p.message,
        })
        .collect();
    let mut log = format!("{}\n", dialect.name());
    for d in &diagnostics {
        log.push_str(&format!("{d}\n"));
    }
    if success {
        std::fs::write(&path, &program.prg).map_err(|e| error(&path, e))?;
        let start = dialect.start();
        let end = start + program.prg.len() - 3;
        log.push_str(&format!("${start:04X}-${end:04X}"));
    }
    Ok(BuildOutput {
        success,
        prg: success.then_some(path),
        diagnostics,
        symbols: Vec::new(),
        debug: success.then(|| DebugInfo {
            sources: vec![source],
            basic_lines: program.lines,
            ..Default::default()
        }),
        packages: Vec::new(),
        log: log.trim_end().to_owned(),
    })
}

/// Error or warning in the source; line and column counted from 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub severity: Severity,
    pub line: usize,
    pub column: usize,
    pub message: String,
}

/// Result of [`tokenize`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// PRG, load address included. To be run only if the program is valid.
    pub prg: Vec<u8>,
    pub lines: Vec<BasicLine>,
    pub problems: Vec<Problem>,
}

impl Program {
    /// No error (warnings do not count).
    pub fn is_valid(&self) -> bool {
        self.problems.iter().all(|p| p.severity != Severity::Error)
    }
}

/// Tokenized line.
struct Line {
    /// Line of the source, from 1.
    source_line: usize,
    text: Vec<char>,
    code: Vec<u8>,
    /// Column in the source of each byte of the code, from 0.
    columns: Columns,
}

impl Line {
    fn column(&self, at: usize) -> usize {
        self.columns.get(at).copied().unwrap_or(self.text.len())
    }
}

/// Tokenizes and checks a program. The lines are put in the order of their
/// numbers.
pub fn tokenize(text: &str) -> Program {
    tokenize_for(text, Dialect::V2)
}

/// [`tokenize`] for a BASIC dialect.
pub fn tokenize_for(text: &str, dialect: Dialect) -> Program {
    let start = dialect.start();
    let mut lines = BTreeMap::new();
    let mut problems = Vec::new();
    let mut error = |line, column, message| {
        problems.push(Problem {
            severity: Severity::Error,
            line,
            column,
            message,
        });
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (i, line) in text.lines().enumerate() {
        let chars: Vec<char> = line.trim_end().chars().collect();
        match numbered_line(&chars, dialect) {
            Ok(None) => {}
            Ok(Some((number, _, _))) if lines.contains_key(&number) => error(
                i + 1,
                1,
                tr!("Line number {number} already used.", number = number),
            ),
            Ok(Some((number, code, columns))) => {
                let line = Line {
                    source_line: i + 1,
                    text: chars,
                    code,
                    columns,
                };
                lines.insert(number, line);
            }
            Err((column, message)) => error(i + 1, column + 1, message),
        }
    }
    let mut prg = (start as u16).to_le_bytes().to_vec();
    let mut addresses = Vec::new();
    for (&number, line) in &lines {
        // Address of the next line: after the link, the number, the code and
        // its final zero.
        let address = start + prg.len() - 2;
        let next = address + 4 + line.code.len() + 1;
        addresses.push(BasicLine {
            number,
            line: line.source_line,
            address: address as u16,
        });
        prg.extend((next as u16).to_le_bytes());
        prg.extend(number.to_le_bytes());
        prg.extend(&line.code);
        prg.push(0);
    }
    prg.extend([0, 0]);
    let complete = problems.is_empty();
    if complete {
        let message = if lines.is_empty() {
            Some(tr!("The program is empty."))
        } else if start + prg.len() - 2 > dialect.memory_end() {
            Some(tr!("The program does not fit in the BASIC memory."))
        } else {
            None
        };
        problems.extend(message.map(|message| Problem {
            severity: Severity::Error,
            line: 1,
            column: 1,
            message: message.to_owned(),
        }));
    }
    problems.extend(check::check(&lines, complete, dialect));
    problems.sort_by_key(|p| p.line);
    Program {
        prg,
        lines: addresses,
        problems,
    }
}

/// Position in the line (from 0) and message.
type LineError = (usize, String);

/// Column in the source of each byte of the code, from 0.
type Columns = Vec<usize>;

/// Number and tokenized code of a line, with the column of each byte; `None`
/// if it is blank.
fn numbered_line(
    s: &[char],
    dialect: Dialect,
) -> Result<Option<(u16, Vec<u8>, Columns)>, LineError> {
    let skip_blanks = |from: usize| {
        let blanks = s[from..].iter().take_while(|c| c.is_whitespace());
        from + blanks.count()
    };
    let start = skip_blanks(0);
    if start == s.len() {
        return Ok(None);
    }
    let digits: String = s[start..]
        .iter()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        return Err((start, tr!("Line number missing.").into()));
    }
    let number = digits
        .parse::<u32>()
        .ok()
        .filter(|n| *n <= MAX_LINE_NUMBER)
        .ok_or_else(|| {
            (
                start,
                tr!(
                    "Line number too high: {max} at most.",
                    max = MAX_LINE_NUMBER
                ),
            )
        })?;
    let code_start = skip_blanks(start + digits.len());
    if code_start == s.len() {
        return Err((start, tr!("Line {number} is empty.", number = number)));
    }
    let (code, columns) = crunch(s, code_start, dialect)?;
    if code.len() > MAX_LINE_LENGTH {
        return Err((start, tr!("Line {number} is too long.", number = number)));
    }
    Ok(Some((number as u16, code, columns)))
}

/// Tokenized code from position `i`, and the column of each byte.
fn crunch(s: &[char], mut i: usize, dialect: Dialect) -> Result<(Vec<u8>, Columns), LineError> {
    let mut out = Vec::new();
    let mut columns = Vec::new();
    let mut quoted = false;
    let mut data = false;
    while i < s.len() {
        let c = s[i];
        // Each turn gives one byte, except for a comment.
        columns.push(i);
        if c == '{' && (quoted || data) {
            let (byte, len) = control(&s[i..]).ok_or_else(|| {
                (
                    i,
                    tr!(
                        "Unknown control code. Examples: {examples}.",
                        examples = "{CLR}, {DOWN}, {SHIFT-A}, {$93}"
                    ),
                )
            })?;
            out.push(byte);
            i += len;
            continue;
        }
        if c == '"' {
            quoted = !quoted;
        } else if !quoted && c == ':' {
            data = false;
        }
        if !quoted && !data {
            if c == '?' {
                out.push(PRINT);
                i += 1;
                continue;
            }
            if let Some((prefix, token, len)) = keyword(&s[i..], dialect) {
                if let Some(prefix) = prefix {
                    out.push(prefix);
                    columns.push(i);
                }
                out.push(token);
                i += len;
                if token == REM {
                    // A comment may hold anything: nothing to refuse.
                    out.extend(s[i..].iter().map(|c| petscii(*c).unwrap_or(b'?')));
                    columns.extend(i..s.len());
                    break;
                }
                data = token == DATA;
                continue;
            }
        }
        out.push(petscii(c).ok_or_else(|| {
            (
                i,
                tr!("The character {char} does not exist on the C64.", char = c),
            )
        })?);
        i += 1;
    }
    Ok((out, columns))
}

/// Token of the keyword at the start of `s` (with its prefix byte for a
/// two-byte token of BASIC 7.0), and its length.
fn keyword(s: &[char], dialect: Dialect) -> Option<(Option<u8>, u8, usize)> {
    // The arrow of the C64 keyboard is its power operator.
    let same = |c: char, k: char| c.to_ascii_uppercase() == k || (c == '↑' && k == '^');
    let find = |words: &[&str]| {
        words.iter().position(|word| {
            !word.is_empty()
                && s.len() >= word.len()
                && word.chars().zip(s).all(|(k, c)| same(*c, k))
        })
    };
    if dialect == Dialect::V7 {
        for (prefix, words) in [(0xfe, &KEYWORDS_FE[..]), (0xce, &KEYWORDS_CE[..])] {
            if let Some(i) = find(words) {
                return Some((Some(prefix), 2 + i as u8, words[i].len()));
            }
        }
    }
    if let Some(i) = find(&KEYWORDS) {
        return Some((None, 0x80 + i as u8, KEYWORDS[i].len()));
    }
    let extended: &[&str] = match dialect {
        Dialect::V2 => &[],
        Dialect::V7 => &KEYWORDS_V7,
        Dialect::V35 => &KEYWORDS_V35,
    };
    if let Some(i) = find(extended) {
        let token = 0x80 + (KEYWORDS.len() + i) as u8;
        return Some((None, token, extended[i].len()));
    }
    None
}

/// Code of a character. Both cases give the unshifted letter, the capital of
/// the character set shown at startup.
fn petscii(c: char) -> Option<u8> {
    Some(match c {
        '\t' => b' ',
        ' '..='[' | ']' => c as u8,
        'a'..='z' => c.to_ascii_uppercase() as u8,
        '£' => 0x5c,
        '^' | '↑' => 0x5e,
        '←' => 0x5f,
        'π' => PI,
        _ => return None,
    })
}

/// Code between braces at the start of `s` (`{CLR}`, `{SHIFT-A}`, `{$93}`),
/// and its length.
fn control(s: &[char]) -> Option<(u8, usize)> {
    let end = s.iter().position(|c| *c == '}')?;
    let name: String = s[1..end].iter().collect::<String>().to_ascii_uppercase();
    let byte = if let Some(hex) = name.strip_prefix('$') {
        // Zero would end the line.
        u8::from_str_radix(hex, 16).ok().filter(|b| *b != 0)?
    } else if let Some(letter) = name.strip_prefix("SHIFT-") {
        match letter.as_bytes() {
            [c @ b'A'..=b'Z'] => c + 0x80,
            _ => return None,
        }
    } else {
        CONTROLS.iter().find(|(n, _)| *n == name)?.1
    };
    Some((byte, end + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tokenized code of a single line.
    fn code(line: &str) -> Vec<u8> {
        let s: Vec<char> = format!("10 {line}").chars().collect();
        let (_, code, columns) = numbered_line(&s, Dialect::V2).unwrap().unwrap();
        assert_eq!(code.len(), columns.len());
        code
    }

    fn error(text: &str) -> (usize, usize) {
        let program = tokenize(text);
        assert!(!program.is_valid());
        let errors = program.problems;
        assert_eq!(errors.len(), 1, "{errors:?}");
        (errors[0].line, errors[0].column)
    }

    #[test]
    fn program_with_links() {
        let prg = tokenize("10 PRINT \"HI\"\r\n\r\n20 GOTO 10\r\n").prg;
        #[rustfmt::skip]
        assert_eq!(prg, [
            0x01, 0x08,
            0x0c, 0x08, 10, 0, 0x99, b' ', b'"', b'H', b'I', b'"', 0,
            0x15, 0x08, 20, 0, 0x89, b' ', b'1', b'0', 0,
            0, 0,
        ]);
    }

    #[test]
    fn lines_are_sorted() {
        let program = tokenize("20 END\n10 CLR");
        assert_eq!(program.prg, tokenize("10 CLR\n20 END").prg);
        let lines: Vec<_> = program
            .lines
            .iter()
            .map(|l| (l.number, l.line, l.address))
            .collect();
        assert_eq!(lines, [(10, 2, 0x0801), (20, 1, 0x0807)]);
    }

    #[test]
    fn first_keyword_of_the_table_wins() {
        assert_eq!(code("forI=1to9"), b"\x81I\xb21\xa49");
        assert_eq!(code("GET#1,A$"), b"\xa1#1,A$");
        assert_eq!(code("PRINT#1:INPUT#1,A"), b"\x981:\x841,A");
        assert_eq!(code("?2^3↑4"), b"\x992\xae3\xae4");
        // The classic trap: SCORE holds OR.
        assert_eq!(code("SCORE=π"), b"SC\xb0E\xb2\xff");
    }

    #[test]
    fn strings_data_and_comments_are_kept() {
        assert_eq!(code("?\"FOR ?"), b"\x99\"FOR ?");
        assert_eq!(code("DATA TO,\"A:B\",+:END"), b"\x83 TO,\"A:B\",+:\x80");
        assert_eq!(code("REM for: é{X}"), b"\x8f FOR: ??X?");
    }

    #[test]
    fn control_codes() {
        assert_eq!(
            code("?\"{clr}{SHIFT-A}{$0d}{right}£←\""),
            b"\x99\"\x93\xc1\x0d\x1d\x5c\x5f\""
        );
        assert_eq!(error("10 ?\"A{WHAT}\""), (1, 7));
        assert_eq!(error("10 ?\"{$00}\""), (1, 6));
        assert_eq!(error("10 ?\"{CLR\""), (1, 6));
        // Outside a string, the ROM would drop the code.
        assert_eq!(error("10 {CLR}"), (1, 4));
    }

    #[test]
    fn errors_are_located() {
        assert_eq!(error(""), (1, 1));
        assert_eq!(error("10 END\n  PRINT"), (2, 3));
        assert_eq!(error("64000 END"), (1, 1));
        assert_eq!(error("99999999999 END"), (1, 1));
        assert_eq!(error("10 END\n10 CLR"), (2, 1));
        assert_eq!(error("10"), (1, 1));
        assert_eq!(error("10 ?\"é\""), (1, 6));
        assert_eq!(error(&format!("10 ?\"{}", "A".repeat(250))), (1, 1));
        let big: String = (0..200)
            .map(|n| format!("{n} ?\"{}\n", "A".repeat(240)))
            .collect();
        assert_eq!(error(&big), (1, 1));
    }
}
