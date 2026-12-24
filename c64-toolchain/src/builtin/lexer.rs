//! Splits a source into tokens. An unreadable token becomes [`Tok::Bad`],
//! reported by the parser, which then skips to the next line.

use c64_i18n::tr;

/// Position in a file: line and column (in characters), from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pos {
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Ident(String),
    /// `.name`, without the dot.
    Directive(String),
    Number(f64),
    /// `'c'`
    Char(char),
    /// `"text"`
    Str(String),
    Punct(&'static str),
    Newline,
    End,
    Bad(String),
    /// Text or comment not closed: an error even in a part of the source
    /// that `#if` leaves out, as in KickAss.
    Unclosed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub pos: Pos,
    /// First token of its line.
    pub first: bool,
    /// Directly follows the previous token, without a blank.
    pub glued: bool,
}

/// Operators, longest first. Those the assembler does not know are read as
/// one token too: KickAss gives them a meaning of their own, so `5--3` must
/// not be taken for `5 - -3`.
const PUNCTS: &[&str] = &[
    ">>>", "<<<", "<<", ">>", "--", "++", "==", "!=", "<=", ">=", "&&", "||", "+=", "-=", "+", "-",
    "*", "/", "&", "|", "^", "<", ">", "(", ")", "[", "]", "{", "}", ",", ";", ":", "=", "#", "!",
    "?", "@",
];

pub fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

pub fn tokenize(text: &str) -> Vec<Token> {
    let s: Vec<char> = text.chars().collect();
    let mut out: Vec<Token> = Vec::new();
    let mut i = 0;
    let mut pos = Pos { line: 1, column: 1 };
    let mut first = true;
    let mut glued = false;
    let at = |i: usize| s.get(i).copied().unwrap_or('\0');
    while i < s.len() {
        let c = s[i];
        if c == '\n' {
            out.push(Token {
                tok: Tok::Newline,
                pos,
                first: false,
                glued,
            });
            i += 1;
            pos = Pos {
                line: pos.line + 1,
                column: 1,
            };
            first = true;
            glued = false;
            continue;
        }
        if c.is_whitespace() || c == '\u{feff}' {
            i += 1;
            pos.column += 1;
            glued = false;
            continue;
        }
        if c == '/' && at(i + 1) == '/' {
            while i < s.len() && s[i] != '\n' {
                i += 1;
                pos.column += 1;
            }
            glued = false;
            continue;
        }
        if c == '/' && at(i + 1) == '*' {
            let start = pos;
            let mut j = i + 2;
            while j < s.len() && !(s[j] == '*' && at(j + 1) == '/') {
                j += 1;
            }
            if j >= s.len() {
                out.push(Token {
                    tok: Tok::Unclosed(tr!("Comment not closed: '*/' is missing").into()),
                    pos: start,
                    first,
                    glued,
                });
                break;
            }
            // A comment over several lines does not end the statement.
            for &c in &s[i..j + 2] {
                if c == '\n' {
                    pos.line += 1;
                    pos.column = 1;
                } else {
                    pos.column += 1;
                }
            }
            i = j + 2;
            glued = false;
            continue;
        }
        let start = i;
        let word_end = |from: usize| {
            let mut j = from;
            while is_ident_char(at(j)) {
                j += 1;
            }
            j
        };
        let tok = if is_ident_start(c) {
            i = word_end(i);
            Tok::Ident(s[start..i].iter().collect())
        } else if c == '.' && is_ident_start(at(i + 1)) {
            i = word_end(i + 1);
            Tok::Directive(s[start + 1..i].iter().collect())
        } else if c.is_ascii_digit() || c == '$' || c == '%' {
            let (radix, digits) = match c {
                '$' => (16, i + 1),
                '%' => (2, i + 1),
                _ => (10, i),
            };
            i = word_end(digits);
            if at(i) == '.' && at(i + 1).is_ascii_digit() {
                i = word_end(i + 1);
            }
            let word: String = s[digits..i].iter().collect();
            match u32::from_str_radix(&word, radix) {
                Ok(n) => Tok::Number(f64::from(n)),
                Err(_) => {
                    let number: String = s[start..i].iter().collect();
                    Tok::Bad(tr!("Invalid number '{number}'", number = number))
                }
            }
        } else if c == '\'' {
            if i + 2 < s.len() && s[i + 1] != '\n' && s[i + 2] == '\'' {
                i += 3;
                Tok::Char(s[start + 1])
            } else {
                i += 1;
                Tok::Bad(tr!("Invalid character: write 'A'").into())
            }
        } else if c == '"' {
            i += 1;
            while i < s.len() && s[i] != '"' && s[i] != '\n' {
                i += 1;
            }
            if at(i) == '"' {
                i += 1;
                Tok::Str(s[start + 1..i - 1].iter().collect())
            } else {
                Tok::Unclosed(tr!("Text not closed: '\"' is missing").into())
            }
        } else if let Some(p) = PUNCTS
            .iter()
            .find(|p| p.chars().enumerate().all(|(k, pc)| at(i + k) == pc))
        {
            i += p.len();
            Tok::Punct(p)
        } else {
            i += 1;
            Tok::Bad(tr!("Unexpected character '{character}'", character = c))
        };
        out.push(Token {
            tok,
            pos,
            first,
            glued,
        });
        pos.column += i - start;
        first = false;
        glued = true;
    }
    for tok in [Tok::Newline, Tok::End] {
        out.push(Token {
            tok,
            pos,
            first: false,
            glued: false,
        });
    }
    out
}
