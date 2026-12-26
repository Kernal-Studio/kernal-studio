//! Highlighting lexer for the C64's BASIC V2, the C16 and Plus/4's BASIC 3.5
//! and the C128's BASIC 7.0 (`.bas` text files; BASIC 7.0 in a C128 project,
//! decision 0027; BASIC 3.5 in a C16 or Plus/4 project, decision 0027).
//!
//! As on the machine, keywords are recognized even without spaces
//! (`FORI=1TO10`). After `REM`, the rest of the line is a comment.

use super::{Token, TokenKind};

/// BASIC V2 keywords (tokens $80 to $CB).
const KEYWORDS: &[&str] = &[
    "END", "FOR", "NEXT", "DATA", "INPUT#", "INPUT", "DIM", "READ", "LET", "GOTO", "RUN", "IF",
    "RESTORE", "GOSUB", "RETURN", "REM", "STOP", "ON", "WAIT", "LOAD", "SAVE", "VERIFY", "DEF",
    "POKE", "PRINT#", "PRINT", "CONT", "LIST", "CLR", "CMD", "SYS", "OPEN", "CLOSE", "GET#", "GET",
    "NEW", "TAB(", "TO", "FN", "SPC(", "THEN", "NOT", "STEP", "AND", "OR", "GO",
];

const FUNCTIONS: &[&str] = &[
    "SGN", "INT", "ABS", "USR", "FRE", "POS", "SQR", "RND", "LOG", "EXP", "COS", "SIN", "TAN",
    "ATN", "PEEK", "LEN", "STR$", "VAL", "ASC", "CHR$", "LEFT$", "RIGHT$", "MID$",
];

/// System variables.
const CONSTANTS: &[&str] = &["TI$", "TI", "ST"];

/// Statements BASIC 3.5 adds, also in BASIC 7.0 (one-byte tokens $CC-$FD).
const KEYWORDS_V35: &[&str] = &[
    "ELSE",
    "RESUME",
    "TRAP",
    "TRON",
    "TROFF",
    "SOUND",
    "VOL",
    "AUTO",
    "PUDEF",
    "GRAPHIC",
    "PAINT",
    "CHAR",
    "BOX",
    "CIRCLE",
    "GSHAPE",
    "SSHAPE",
    "DRAW",
    "LOCATE",
    "COLOR",
    "SCNCLR",
    "SCALE",
    "HELP",
    "DO",
    "LOOP",
    "EXIT",
    "DIRECTORY",
    "DSAVE",
    "DLOAD",
    "HEADER",
    "SCRATCH",
    "COLLECT",
    "COPY",
    "RENAME",
    "BACKUP",
    "DELETE",
    "RENUMBER",
    "KEY",
    "MONITOR",
    "USING",
    "UNTIL",
    "WHILE",
];

/// Statements only BASIC 7.0 has (after the prefix $FE).
const KEYWORDS_V7: &[&str] = &[
    "BANK",
    "FILTER",
    "PLAY",
    "TEMPO",
    "MOVSPR",
    "SPRITE",
    "SPRCOLOR",
    "RREG",
    "ENVELOPE",
    "SLEEP",
    "CATALOG",
    "DOPEN",
    "APPEND",
    "DCLOSE",
    "BSAVE",
    "BLOAD",
    "RECORD",
    "CONCAT",
    "DVERIFY",
    "DCLEAR",
    "SPRSAV",
    "COLLISION",
    "BEGIN",
    "BEND",
    "WINDOW",
    "BOOT",
    "WIDTH",
    "SPRDEF",
    "QUIT",
    "STASH",
    "FETCH",
    "SWAP",
    "OFF",
    "FAST",
    "SLOW",
];

/// Functions of the one-byte tokens of BASIC 3.5 and 7.0.
const FUNCTIONS_V35: &[&str] = &["RGR", "RCLR", "JOY", "RDOT", "DEC", "HEX$", "ERR$", "INSTR"];

/// Function only BASIC 3.5 has (token $CE, a prefix in BASIC 7.0).
const FUNCTIONS_V35_ONLY: &[&str] = &["RLUM"];

/// Functions only BASIC 7.0 has (after the prefix $CE).
const FUNCTIONS_V7: &[&str] = &[
    "POT", "BUMP", "PEN", "RSPPOS", "RSPRITE", "RSPCOLOR", "XOR", "RWINDOW", "POINTER",
];

/// System variables BASIC 3.5 and 7.0 add: error number and line, disk
/// status.
const CONSTANTS_V35: &[&str] = &["ER", "EL", "DS$", "DS"];

/// Which BASIC a text is in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Dialect {
    V2,
    V35,
    V7,
}

/// Finds the longest keyword starting at `pos` (case-insensitive).
fn match_word(s: &[u8], pos: usize, list: &[&str]) -> Option<usize> {
    list.iter()
        .filter(|w| {
            let w = w.as_bytes();
            s.len() >= pos + w.len() && s[pos..pos + w.len()].eq_ignore_ascii_case(w)
        })
        .map(|w| w.len())
        .max()
}

/// Tokens of a BASIC V2 text.
pub fn tokenize(text: &str) -> Vec<Token> {
    tokenize_dialect(text, Dialect::V2)
}

/// Tokens of a BASIC 7.0 text: the keywords of BASIC V2 and those it adds.
pub fn tokenize_v7(text: &str) -> Vec<Token> {
    tokenize_dialect(text, Dialect::V7)
}

/// Tokens of a BASIC 3.5 text: the keywords of BASIC V2 and those it adds.
pub fn tokenize_v35(text: &str) -> Vec<Token> {
    tokenize_dialect(text, Dialect::V35)
}

/// Longest word of `lists` at `pos`.
fn match_any(s: &[u8], pos: usize, lists: &[&[&str]]) -> Option<usize> {
    lists.iter().filter_map(|l| match_word(s, pos, l)).max()
}

/// Word lists searched together.
type Lists = &'static [&'static [&'static str]];

/// Keywords, functions and system variables of a BASIC.
fn words(dialect: Dialect) -> (Lists, Lists, Lists) {
    match dialect {
        Dialect::V7 => (
            &[KEYWORDS, KEYWORDS_V35, KEYWORDS_V7],
            &[FUNCTIONS, FUNCTIONS_V35, FUNCTIONS_V7],
            &[CONSTANTS, CONSTANTS_V35],
        ),
        Dialect::V35 => (
            &[KEYWORDS, KEYWORDS_V35],
            &[FUNCTIONS, FUNCTIONS_V35, FUNCTIONS_V35_ONLY],
            &[CONSTANTS, CONSTANTS_V35],
        ),
        Dialect::V2 => (&[KEYWORDS], &[FUNCTIONS], &[CONSTANTS]),
    }
}

/// Keywords and functions of the BASIC of `language`, for the completion.
pub fn all_words(language: super::Language) -> impl Iterator<Item = &'static str> {
    let (keywords, functions, _) = words(match language {
        super::Language::Basic7 => Dialect::V7,
        super::Language::Basic35 => Dialect::V35,
        _ => Dialect::V2,
    });
    keywords.iter().chain(functions).copied().flatten().copied()
}

fn tokenize_dialect(text: &str, dialect: Dialect) -> Vec<Token> {
    let (keywords, functions, constants) = words(dialect);
    let s = text.as_bytes();
    let n = s.len();
    let mut tokens = Vec::new();
    let mut i = 0;
    let mut line_start = true;

    while i < n {
        let c = s[i];
        let start = i;
        if c == b'\n' {
            line_start = true;
            i += 1;
            continue;
        }
        if c == b' ' || c == b'\t' || c == b'\r' {
            i += 1;
            continue;
        }
        // Line number at the start.
        if line_start && c.is_ascii_digit() {
            line_start = false;
            while i < n && s[i].is_ascii_digit() {
                i += 1;
            }
            tokens.push(Token {
                range: start..i,
                kind: TokenKind::LineNumber,
            });
            continue;
        }
        line_start = false;

        if c == b'"' {
            i += 1;
            while i < n && s[i] != b'"' && s[i] != b'\n' {
                i += 1;
            }
            if i < n && s[i] == b'"' {
                i += 1;
            }
            tokens.push(Token {
                range: start..i,
                kind: TokenKind::String,
            });
            continue;
        }
        if c.is_ascii_digit() || (c == b'.' && s.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            while i < n && (s[i].is_ascii_digit() || s[i] == b'.') {
                i += 1;
            }
            // Exponent notation: 1E10, 2.5E-3.
            if i < n && (s[i] == b'E' || s[i] == b'e') {
                let mut j = i + 1;
                if j < n && (s[j] == b'+' || s[j] == b'-') {
                    j += 1;
                }
                if j < n && s[j].is_ascii_digit() {
                    i = j;
                    while i < n && s[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            tokens.push(Token {
                range: start..i,
                kind: TokenKind::Number,
            });
            continue;
        }
        if c.is_ascii_alphabetic() {
            if let Some(len) = match_any(s, i, keywords) {
                let word = &text[i..i + len];
                i += len;
                if word.eq_ignore_ascii_case("REM") {
                    tokens.push(Token {
                        range: start..i,
                        kind: TokenKind::Keyword,
                    });
                    let rest = i;
                    while i < n && s[i] != b'\n' {
                        i += 1;
                    }
                    if i > rest {
                        tokens.push(Token {
                            range: rest..i,
                            kind: TokenKind::Comment,
                        });
                    }
                } else {
                    tokens.push(Token {
                        range: start..i,
                        kind: TokenKind::Keyword,
                    });
                }
                continue;
            }
            if let Some(len) = match_any(s, i, functions) {
                i += len;
                tokens.push(Token {
                    range: start..i,
                    kind: TokenKind::Function,
                });
                continue;
            }
            if let Some(len) = match_any(s, i, constants) {
                // ST and TI are system variables only when standing alone.
                let next = s.get(i + len).copied().unwrap_or(b' ');
                if !next.is_ascii_alphanumeric() {
                    i += len;
                    tokens.push(Token {
                        range: start..i,
                        kind: TokenKind::Constant,
                    });
                    continue;
                }
            }
            // Variable: a letter, then letters and digits up to the next
            // keyword, with an optional $ or % suffix.
            i += 1;
            while i < n
                && s[i].is_ascii_alphanumeric()
                && match_any(s, i, keywords).is_none()
                && match_any(s, i, functions).is_none()
            {
                i += 1;
            }
            if i < n && (s[i] == b'$' || s[i] == b'%') {
                i += 1;
            }
            continue;
        }
        if c.is_ascii() {
            if c == b'?' {
                // Abbreviation of PRINT.
                tokens.push(Token {
                    range: start..i + 1,
                    kind: TokenKind::Keyword,
                });
            } else {
                tokens.push(Token {
                    range: start..i + 1,
                    kind: TokenKind::Operator,
                });
            }
            i += 1;
        } else {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::super::kinds_of;
    use super::*;
    use TokenKind::*;

    fn lex(text: &str) -> Vec<(&str, TokenKind)> {
        kinds_of(text, &tokenize(text))
            .into_iter()
            .filter(|(_, k)| *k != Operator)
            .collect()
    }

    #[test]
    fn simple_program() {
        assert_eq!(
            lex("10 PRINT \"HELLO\"\n20 GOTO 10"),
            vec![
                ("10", LineNumber),
                ("PRINT", Keyword),
                ("\"HELLO\"", String),
                ("20", LineNumber),
                ("GOTO", Keyword),
                ("10", Number),
            ]
        );
    }

    #[test]
    fn keywords_without_spaces() {
        assert_eq!(
            lex("10 FORI=1TO10:POKE53280,I:NEXT"),
            vec![
                ("10", LineNumber),
                ("FOR", Keyword),
                ("1", Number),
                ("TO", Keyword),
                ("10", Number),
                ("POKE", Keyword),
                ("53280", Number),
                ("NEXT", Keyword),
            ]
        );
    }

    #[test]
    fn rem_is_comment() {
        assert_eq!(
            lex("10 rem print this\n20 a$=chr$(65)"),
            vec![
                ("10", LineNumber),
                ("rem", Keyword),
                (" print this", Comment),
                ("20", LineNumber),
                ("chr$", Function),
                ("65", Number),
            ]
        );
    }

    #[test]
    fn basic_7_keywords_only_in_basic_7() {
        let text = "10 DO:DOPEN#1,\"F\":X=DEC(\"FF\")+ER:LOOP";
        assert_eq!(
            kinds_of(text, &tokenize_v7(text))
                .into_iter()
                .filter(|(_, k)| *k != Operator)
                .collect::<Vec<_>>(),
            vec![
                ("10", LineNumber),
                ("DO", Keyword),
                ("DOPEN", Keyword),
                ("1", Number),
                ("\"F\"", String),
                ("DEC", Function),
                ("\"FF\"", String),
                ("ER", Constant),
                ("LOOP", Keyword),
            ]
        );
        // In BASIC V2 these are names.
        assert_eq!(lex("10 DO:LOOP"), vec![("10", LineNumber)]);
    }

    /// The keywords of BASIC 7.0 and 3.5 also end the name before them.
    #[test]
    fn keywords_stuck_to_a_variable() {
        let words = |text, tokens: Vec<Token>| {
            kinds_of(text, &tokens)
                .into_iter()
                .filter(|(_, k)| matches!(k, Keyword | Function))
                .map(|(w, _)| w)
                .collect::<Vec<_>>()
        };
        let text = "10 IFA=BTHENC=1:ELSEC=2\n20 DOUNTILX=INSTR(A$,B$)\n30 PRINTAUSINGB$";
        assert_eq!(
            words(text, tokenize_v7(text)),
            [
                "IF", "THEN", "ELSE", "DO", "UNTIL", "INSTR", "PRINT", "USING"
            ]
        );
        assert_eq!(
            words(text, tokenize_v35(text)),
            words(text, tokenize_v7(text))
        );
        let text = "10 X=ABANKB";
        assert_eq!(words(text, tokenize_v7(text)), ["BANK"]);
        assert!(words(text, tokenize_v35(text)).is_empty());
    }

    #[test]
    fn basic_3_5_has_rlum_and_no_two_byte_keywords() {
        let text = "10 DO:X=RLUM(1)+ER:BANK 1:LOOP";
        assert_eq!(
            kinds_of(text, &tokenize_v35(text))
                .into_iter()
                .filter(|(_, k)| *k != Operator)
                .collect::<Vec<_>>(),
            vec![
                ("10", LineNumber),
                ("DO", Keyword),
                ("RLUM", Function),
                ("1", Number),
                ("ER", Constant),
                ("1", Number),
                ("LOOP", Keyword),
            ]
        );
    }
}
