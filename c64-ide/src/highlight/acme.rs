//! Highlighting lexer for the ACME assembler (decision 0057).
//!
//! ACME needs no colon after a label, which may be anywhere before a
//! statement: a name is a label when it is not an instruction.

use super::kickass::MNEMONICS;
use super::{Token, TokenKind};

/// Undocumented instructions of the 6510, under the names ACME knows.
pub const ILLEGAL_MNEMONICS: &[&str] = &[
    "alr", "anc", "ane", "arr", "asr", "dcp", "dop", "isc", "jam", "las", "lax", "lxa", "rla",
    "rra", "sax", "sbx", "sha", "shx", "shy", "slo", "sre", "tas", "top",
];

/// Name under which the documentation knows an instruction ACME names
/// otherwise.
pub fn usual_name(name: &str) -> Option<&'static str> {
    let names = [("asr", "alr"), ("dop", "nop"), ("top", "nop")];
    let same = |(own, _): &&(&str, &str)| own.eq_ignore_ascii_case(name);
    names.iter().find(same).map(|(_, usual)| *usual)
}

/// Instructions of the other processors: only after a `!cpu`, as many are
/// likely names of labels (`tab`, `row`).
pub const OTHER_CPU_MNEMONICS: &[&str] = &[
    "asw", "aug", "bra", "brl", "bsr", "cle", "cop", "cpz", "dew", "dez", "inw", "inz", "jml",
    "jsl", "ldz", "mvn", "mvp", "pea", "pei", "per", "phb", "phd", "phk", "phw", "phx", "phy",
    "plb", "pld", "plx", "ply", "rep", "row", "rtl", "sac", "see", "sep", "sir", "stp", "stz",
    "tab", "taz", "tba", "tcd", "tcs", "tdc", "trb", "tsb", "tsc", "tsy", "txy", "tyx", "tys",
    "tza", "wai", "wdm", "xba", "xce",
];

/// Pseudo opcodes, without their exclamation mark.
pub const DIRECTIVES: &[&str] = &[
    "08",
    "16",
    "24",
    "32",
    "8",
    "addr",
    "address",
    "al",
    "align",
    "as",
    "be16",
    "be24",
    "be32",
    "bin",
    "binary",
    "by",
    "byt",
    "byte",
    "cbm",
    "convtab",
    "cpu",
    "ct",
    "debug",
    "do",
    "endoffile",
    "eof",
    "error",
    "fi",
    "fill",
    "for",
    "h",
    "hex",
    "if",
    "ifdef",
    "ifndef",
    "info",
    "initmem",
    "le16",
    "le24",
    "le32",
    "macro",
    "pet",
    "pseudopc",
    "raw",
    "realpc",
    "rl",
    "rs",
    "scr",
    "scrxor",
    "serious",
    "set",
    "skip",
    "sl",
    "source",
    "src",
    "subzone",
    "symbollist",
    "sz",
    "text",
    "to",
    "tx",
    "txt",
    "warn",
    "while",
    "wo",
    "word",
    "xor",
    "zn",
    "zone",
];

pub const FUNCTIONS: &[&str] = &[
    "addr",
    "address",
    "arccos",
    "arcsin",
    "arctan",
    "cos",
    "float",
    "int",
    "is_list",
    "is_number",
    "is_string",
    "len",
    "sin",
    "tan",
];

/// Operators written in letters.
const OPERATORS: &[&str] = &[
    "and", "asl", "asr", "div", "eor", "lsl", "lsr", "mod", "not", "or", "xor",
];

/// Pseudo opcodes that read a file.
pub const FILE_DIRECTIVES: &[&str] = &["!source", "!src", "!binary", "!bin", "!convtab", "!ct"];

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || !b.is_ascii()
}

fn is_ident_char(b: u8) -> bool {
    is_ident_start(b) || b.is_ascii_digit()
}

/// End of the word that starts at `from`.
fn word_end(s: &[u8], from: usize) -> usize {
    from + s[from..].iter().take_while(|b| is_ident_char(**b)).count()
}

fn one_of(list: &[&str], word: &str) -> bool {
    list.iter().any(|w| w.eq_ignore_ascii_case(word))
}

/// Instructions known after a `!cpu`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cpu {
    Nmos,
    /// Some of those of the 6510 and others.
    Dtv,
    Other,
}

fn mnemonic(word: &str, cpu: Cpu) -> Option<TokenKind> {
    let bit = |w: &str| {
        w.len() == 4
            && w.is_ascii()
            && one_of(&["bbr", "bbs", "rmb", "smb"], &w[..3])
            && matches!(w.as_bytes()[3], b'0'..=b'7')
    };
    if one_of(MNEMONICS, word) {
        Some(TokenKind::Mnemonic)
    } else if cpu != Cpu::Other && one_of(ILLEGAL_MNEMONICS, word)
        || cpu != Cpu::Nmos && (one_of(OTHER_CPU_MNEMONICS, word) || bit(word))
    {
        Some(TokenKind::IllegalMnemonic)
    } else {
        None
    }
}

/// Value given to a name by what follows it (`= 5`).
pub fn assignment(rest: &str) -> Option<&str> {
    let value = rest.trim_start_matches([' ', '\t']).strip_prefix('=')?;
    (!value.starts_with('=')).then_some(value)
}

/// End of the number that starts at `i`. `value`: a value comes before, so
/// that `%` and `&` are operators.
fn number_end(s: &[u8], i: usize, value: bool) -> Option<usize> {
    let run = |from: usize, ok: fn(&u8) -> bool| {
        let n = s[from..].iter().take_while(|b| ok(b)).count();
        (n > 0).then_some(from + n)
    };
    let binary: fn(&u8) -> bool = |b| matches!(b, b'0' | b'1' | b'.' | b'#');
    let next = s.get(i + 1).copied();
    match s[i] {
        b'$' => run(i + 1, u8::is_ascii_hexdigit),
        b'0' if matches!(next, Some(b'x' | b'X')) => run(i + 2, u8::is_ascii_hexdigit),
        b'0' if matches!(next, Some(b'b' | b'B')) => run(i + 2, binary),
        b'%' if !value => run(i + 1, binary),
        b'&' if !value => run(i + 1, |b| matches!(b, b'0'..=b'7')),
        b'0'..=b'9' => {
            let end = run(i, u8::is_ascii_digit)?;
            match s.get(end) {
                Some(b'.') => run(end + 1, u8::is_ascii_digit).or(Some(end)),
                _ => Some(end),
            }
        }
        _ => None,
    }
}

pub fn tokenize(text: &str) -> Vec<Token> {
    let s = text.as_bytes();
    let n = s.len();
    let mut tokens: Vec<Token> = Vec::new();
    let mut i = 0;
    // At the start of a statement, and after its label.
    let mut statement = true;
    let mut labelled = false;
    // The last thing read is a value: what follows is an operator.
    let mut value = false;
    let mut cpu = Cpu::Nmos;
    // What the next name is.
    #[derive(Clone, Copy, PartialEq)]
    enum Next {
        Usual,
        /// After `!ifdef`: a statement may follow the name.
        Condition,
        Cpu,
        /// After a `}`: `else`, `until`, `while`.
        AfterBlock,
        /// After `else`: `if`, `ifdef`, `ifndef`.
        AfterElse,
        /// After `!for`, then after its counter.
        Counter,
        In,
    }
    let mut next = Next::Usual;
    let mut depth = 0usize;
    // Something was read on the line.
    let mut started = false;

    let mut push = |start: usize, end: usize, kind: TokenKind| {
        tokens.push(Token {
            range: start..end,
            kind,
        });
    };
    while i < n {
        let c = s[i];
        let start = i;
        if c == b'\n' {
            i += 1;
            (statement, labelled, value, started) = (true, false, false, false);
            next = Next::Usual;
            continue;
        }
        if matches!(c, b' ' | b'\t' | b'\r') {
            i += 1;
            continue;
        }
        if c == b';' || s[i..].starts_with(b"//") {
            i += s[i..].iter().take_while(|b| **b != b'\n').count();
            push(start, i, TokenKind::Comment);
            continue;
        }
        let first = !std::mem::replace(&mut started, true);
        if matches!(c, b':' | b'{' | b'}') {
            i += 1;
            push(start, i, TokenKind::Operator);
            (statement, labelled, value) = (true, false, false);
            next = Next::Usual;
            match c {
                b'{' => depth += 1,
                b'}' => {
                    depth = depth.saturating_sub(1);
                    next = Next::AfterBlock;
                }
                _ => {}
            }
            continue;
        }
        if matches!(c, b'"' | b'\'') {
            i += 1;
            while i < n && s[i] != b'\n' && s[i] != c {
                // A backslash protects the next character.
                i += 1 + usize::from(s[i] == b'\\' && s.get(i + 1).is_some_and(|b| *b != b'\n'));
            }
            if s.get(i) == Some(&c) {
                i += 1;
            }
            push(start, i, TokenKind::String);
            (statement, value) = (false, true);
            continue;
        }
        if c == b'!' && s.get(i + 1).copied().is_some_and(is_ident_char) {
            let end = word_end(s, i + 1);
            let word = text[i + 1..end].to_ascii_lowercase();
            if statement && DIRECTIVES.contains(&word.as_str()) {
                i = end;
                if depth == 0 && first && matches!(word.as_str(), "eof" | "endoffile") {
                    push(start, i, TokenKind::Directive);
                    // ACME reads nothing after it.
                    if !text[i..].trim().is_empty() {
                        let blank = text[i..].len() - text[i..].trim_start().len();
                        push(i + blank, n, TokenKind::Comment);
                    }
                    break;
                }
                push(start, i, TokenKind::Directive);
                value = false;
                (statement, labelled) = (false, false);
                match word.as_str() {
                    "ifdef" | "ifndef" => next = Next::Condition,
                    "cpu" => next = Next::Cpu,
                    "for" => next = Next::Counter,
                    "do" => next = Next::AfterBlock,
                    // A definition follows.
                    "set" | "addr" | "address" => statement = true,
                    "h" | "hex" => {
                        while i < n && !matches!(s[i], b'\n' | b';' | b':' | b'{' | b'}') {
                            let end = word_end(s, i);
                            if end > i {
                                push(i, end, TokenKind::Number);
                            }
                            i = end.max(i + 1);
                        }
                    }
                    _ => {}
                }
                continue;
            }
            // The complement of a value.
            i += 1;
            push(start, i, TokenKind::Operator);
            (statement, value) = (false, false);
            continue;
        }
        if next == Next::Cpu {
            // Its name starts with a digit.
            let end = word_end(s, i).max(i + 1);
            let word = &text[i..text.ceil_char_boundary(end)];
            cpu = match word.to_ascii_lowercase().as_str() {
                "6502" | "6510" | "nmos6502" => Cpu::Nmos,
                "c64dtv2" | "m65" => Cpu::Dtv,
                _ => Cpu::Other,
            };
            i += word.len();
            push(start, i, TokenKind::Constant);
            (next, value) = (Next::Usual, true);
            continue;
        }
        if let Some(end) = number_end(s, i, value) {
            i = end;
            push(start, i, TokenKind::Number);
            (statement, value) = (false, true);
            continue;
        }
        // Labels without a name: `+` and `-` before a statement, and where
        // they are used (`bne -`, `jmp ++`). `+name` calls a macro.
        if matches!(c, b'+' | b'-') && !value {
            let end = i + s[i..].iter().take_while(|b| **b == c).count();
            let blank = s[end..]
                .iter()
                .take_while(|b| matches!(b, b' ' | b'\t'))
                .count();
            let after = s.get(end + blank).copied();
            let ends = matches!(
                after,
                None | Some(b'\n' | b'\r' | b';' | b':' | b'/' | b'{' | b'}' | b')' | b',' | b']')
            );
            if statement && !labelled && (blank > 0 || ends) {
                push(start, end, TokenKind::MultiLabel);
                labelled = true;
                i = end;
                continue;
            }
            if !statement && ends {
                push(start, end, TokenKind::MultiLabel);
                value = true;
                i = end;
                continue;
            }
            i += 1;
            push(start, i, TokenKind::Operator);
            if statement && c == b'+' {
                // The name of the macro, then its parameters.
                let local = usize::from(matches!(s.get(i), Some(b'.' | b'@')));
                i = word_end(s, i + local);
            }
            statement = false;
            continue;
        }
        let local = usize::from(matches!(c, b'.' | b'@'));
        if s.get(i + local).copied().is_some_and(is_ident_start) {
            let end = word_end(s, i + local);
            let word = &text[i..end];
            i = end;
            let what = std::mem::replace(&mut next, Next::Usual);
            let keyword = match what {
                Next::AfterBlock => one_of(&["else", "until", "while"], word),
                Next::AfterElse => one_of(&["if", "ifdef", "ifndef"], word),
                Next::In => word.eq_ignore_ascii_case("in"),
                _ => false,
            };
            if keyword {
                push(start, i, TokenKind::Keyword);
                next = match word.to_ascii_lowercase().as_str() {
                    "else" => Next::AfterElse,
                    "ifdef" | "ifndef" => Next::Condition,
                    _ => Next::Usual,
                };
                (statement, value) = (false, false);
                continue;
            }
            match what {
                Next::Condition => {
                    (statement, labelled, value) = (true, false, false);
                    continue;
                }
                Next::Counter => {
                    next = Next::In;
                    value = true;
                    continue;
                }
                _ => {}
            }
            if statement {
                if let Some(kind) = mnemonic(word, cpu).filter(|_| local == 0) {
                    push(start, i, kind);
                    statement = false;
                } else if labelled {
                    statement = false;
                } else {
                    push(start, i, TokenKind::Label);
                    labelled = true;
                }
                value = false;
                continue;
            }
            let calls = s[i..].iter().find(|b| !matches!(b, b' ' | b'\t')) == Some(&b'(');
            if local == 0 && calls && one_of(FUNCTIONS, word) {
                push(start, i, TokenKind::Function);
                value = false;
            } else if local == 0 && one_of(OPERATORS, word) {
                push(start, i, TokenKind::Keyword);
                value = false;
            } else {
                value = true;
            }
            continue;
        }
        // Any other sign; `*` is the address of the statement where a value
        // is expected.
        i += 1;
        push(start, i, TokenKind::Operator);
        value = matches!(c, b')' | b']') || c == b'*' && !value;
        statement = false;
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
    fn labels_instructions_and_comments() {
        assert_eq!(
            lex(
                "start LDA #$01 ; x // y\n.loop: dex // z\n@cheap\n  bne .loop\n  slo $10 : rts\nlab"
            ),
            vec![
                ("start", Label),
                ("LDA", Mnemonic),
                ("$01", Number),
                ("; x // y", Comment),
                (".loop", Label),
                ("dex", Mnemonic),
                ("// z", Comment),
                ("@cheap", Label),
                ("bne", Mnemonic),
                ("slo", IllegalMnemonic),
                ("$10", Number),
                ("rts", Mnemonic),
                ("lab", Label),
            ]
        );
    }

    #[test]
    fn labels_without_a_name_and_macros() {
        assert_eq!(
            lex(
                "-\tdex\n bne -\n beq ++\n+\n++ rts\n+border 3\n x +.far -1\n lda #a - 1\n lda+1 5"
            ),
            vec![
                ("-", MultiLabel),
                ("dex", Mnemonic),
                ("bne", Mnemonic),
                ("-", MultiLabel),
                ("beq", Mnemonic),
                ("++", MultiLabel),
                ("+", MultiLabel),
                ("++", MultiLabel),
                ("rts", Mnemonic),
                ("3", Number),
                ("x", Label),
                ("1", Number),
                ("lda", Mnemonic),
                ("1", Number),
                ("lda", Mnemonic),
                ("1", Number),
                ("5", Number),
            ]
        );
    }

    #[test]
    fn numbers() {
        let numbers = |text| -> Vec<&str> {
            let found = lex(text).into_iter();
            found.filter(|(_, k)| *k == Number).map(|t| t.0).collect()
        };
        assert_eq!(
            numbers("!by 7 % 3, 7%3, %.#.#, x&3, &17, 0x1F, 0b1.1, 1.5, $ff\n!h f0 F1f2 ; a0"),
            [
                "7", "3", "7", "3", "%.#.#", "3", "&17", "0x1F", "0b1.1", "1.5", "$ff", "f0",
                "F1f2"
            ]
        );
    }

    #[test]
    fn definitions_and_blocks() {
        assert_eq!(
            lex(
                "*=$0801\nx = 5\n!set y = x XOR 1\n!macro m .a, ~.b {\n nop }\n\
                 !if x = 5 { a } else if len(z) { b }\n!ifdef x rts\n!for i in l { !byte i }\n\
                 !do while y < 3 { nop } until y > 4"
            ),
            vec![
                ("$0801", Number),
                ("x", Label),
                ("5", Number),
                ("!set", Directive),
                ("y", Label),
                ("XOR", Keyword),
                ("1", Number),
                ("!macro", Directive),
                ("nop", Mnemonic),
                ("!if", Directive),
                ("5", Number),
                ("a", Label),
                ("else", Keyword),
                ("if", Keyword),
                ("len", Function),
                ("b", Label),
                ("!ifdef", Directive),
                ("rts", Mnemonic),
                ("!for", Directive),
                ("in", Keyword),
                ("!byte", Directive),
                ("!do", Directive),
                ("while", Keyword),
                ("3", Number),
                ("nop", Mnemonic),
                ("until", Keyword),
                ("4", Number),
            ]
        );
    }

    #[test]
    fn strings() {
        assert_eq!(
            lex("!text \"a\\\"b;c\", '\\'', \"\\\\\" ; d"),
            vec![
                ("!text", Directive),
                ("\"a\\\"b;c\"", String),
                ("'\\''", String),
                ("\"\\\\\"", String),
                ("; d", Comment),
            ]
        );
    }

    #[test]
    fn instructions_of_the_processor() {
        assert_eq!(
            lex("tab rts\n!cpu 65c02\n stz 1\n smb0 1\n lax\n!cpu 6510 { stz }"),
            vec![
                ("tab", Label),
                ("rts", Mnemonic),
                ("!cpu", Directive),
                ("65c02", Constant),
                ("stz", IllegalMnemonic),
                ("1", Number),
                ("smb0", IllegalMnemonic),
                ("1", Number),
                ("lax", Label),
                ("!cpu", Directive),
                ("6510", Constant),
                ("stz", Label),
            ]
        );
    }

    #[test]
    fn nothing_is_read_after_the_end() {
        assert_eq!(
            lex("!ifdef x !eof\n nop\n!eof\n it's over\n nop"),
            vec![
                ("!ifdef", Directive),
                ("!eof", Directive),
                ("nop", Mnemonic),
                ("!eof", Directive),
                ("it's over\n nop", Comment),
            ]
        );
    }

    #[test]
    fn any_text_is_safe() {
        for text in [
            "é = 'ø\n!é \\é ★ $ % x\"",
            "'",
            "'\\",
            "\"\\é\"",
            "!",
            "!cpu",
            "!cpu é",
            "!cpu ★x",
            "+é",
            "+.",
            ".",
            "@é -★",
            "!hex é★",
            "0x",
            "bbré",
            "}",
        ] {
            for t in tokenize(text) {
                let _ = &text[t.range.clone()];
            }
        }
    }
}
