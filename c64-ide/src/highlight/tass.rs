//! Highlighting lexer for the 64tass assembler, and the pairs of directives
//! that delimit its blocks (decision 0056).
//!
//! 64tass needs no colon after a label: a name at the start of a line is a
//! label, one further in the line is a label or the call of a macro.

use super::kickass::{ILLEGAL_MNEMONICS, MNEMONICS, OTHER_CPU_MNEMONICS};
use super::{Token, TokenKind};

/// Other names 64tass gives to instructions, and its branches that become a
/// jump when the target is too far (`gne`).
const MORE_MNEMONICS: &[&str] = &[
    "bge", "blt", "cpa", "gcc", "gcs", "geq", "gge", "glt", "gmi", "gne", "gpl", "gra", "gvc",
    "gvs", "shl", "shr",
];

/// Other names of the opcodes that stop the processor.
const MORE_ILLEGAL: &[&str] = &["hlt", "jam", "kil"];

/// Name in the instruction sets of an instruction 64tass knows by another.
pub fn usual_name(word: &str) -> String {
    let word = word.to_ascii_lowercase();
    let same = match word.as_str() {
        "bge" | "gge" => "bcs",
        "blt" | "glt" => "bcc",
        "cpa" => "cmp",
        "shl" => "asl",
        "shr" => "lsr",
        w if w.starts_with('g') && MORE_MNEMONICS.contains(&w) => return format!("b{}", &w[1..]),
        _ => return word,
    };
    same.to_owned()
}

/// Directives, without their dot (index of the 64tass manual).
pub const DIRECTIVES: &[&str] = &[
    "addr",
    "al",
    "align",
    "alignblk",
    "alignind",
    "alignpageind",
    "as",
    "assert",
    "autsiz",
    "bend",
    "bfor",
    "binary",
    "binclude",
    "block",
    "break",
    "breakif",
    "brept",
    "bwhile",
    "byte",
    "case",
    "cdef",
    "cerror",
    "char",
    "check",
    "comment",
    "continue",
    "continueif",
    "cpu",
    "cwarn",
    "databank",
    "default",
    "dint",
    "dpage",
    "dsection",
    "dstruct",
    "dunion",
    "dword",
    "edef",
    "elif",
    "else",
    "elsif",
    "enc",
    "encode",
    "end",
    "endalignblk",
    "endblock",
    "endc",
    "endcomment",
    "endencode",
    "endf",
    "endfor",
    "endfunction",
    "endif",
    "endlogical",
    "endm",
    "endmacro",
    "endn",
    "endnamespace",
    "endp",
    "endpage",
    "endproc",
    "endrept",
    "ends",
    "endsection",
    "endsegment",
    "endstruct",
    "endswitch",
    "endu",
    "endunion",
    "endv",
    "endvirtual",
    "endweak",
    "endwhile",
    "endwith",
    "eor",
    "error",
    "fi",
    "fill",
    "for",
    "from",
    "function",
    "goto",
    "here",
    "hidemac",
    "if",
    "ifeq",
    "ifmi",
    "ifne",
    "ifpl",
    "include",
    "lbl",
    "lint",
    "logical",
    "long",
    "macro",
    "mansiz",
    "namespace",
    "next",
    "null",
    "offs",
    "option",
    "page",
    "pend",
    "proc",
    "proff",
    "pron",
    "ptext",
    "rept",
    "rta",
    "section",
    "seed",
    "segment",
    "send",
    "sfunction",
    "shift",
    "shiftl",
    "showmac",
    "sint",
    "struct",
    "switch",
    "tdef",
    "text",
    "union",
    "var",
    "virtual",
    "warn",
    "weak",
    "while",
    "with",
    "word",
    "xl",
    "xs",
];

/// Functions, then types, which convert a value when they are called.
pub const FUNCTIONS: &[&str] = &[
    "abs", "acos", "addr", "all", "any", "asin", "atan", "atan2", "binary", "byte", "cbrt", "ceil",
    "char", "cos", "cosh", "deg", "dint", "dword", "exp", "floor", "format", "frac", "hypot",
    "len", "lint", "log", "log10", "long", "pow", "rad", "random", "range", "repr", "round", "rta",
    "sign", "sin", "sinh", "sint", "size", "sort", "sqrt", "tan", "tanh", "trunc", "word",
    "address", "bits", "bool", "bytes", "code", "dict", "float", "int", "list", "str", "tuple",
    "type",
];

pub const CONSTANTS: &[&str] = &["true", "false", "pi"];

/// Directives that delimit a block.
struct BlockKind {
    open: &'static [&'static str],
    close: &'static [&'static str],
    /// The names defined inside belong to the block.
    scope: bool,
}

const fn block(
    open: &'static [&'static str],
    close: &'static [&'static str],
    scope: bool,
) -> BlockKind {
    BlockKind { open, close, scope }
}

const BLOCKS: &[BlockKind] = &[
    block(&["proc"], &["pend", "endproc"], true),
    block(&["block"], &["bend", "endblock"], true),
    block(&["macro"], &["endm", "endmacro"], true),
    block(&["segment"], &["endm", "endsegment"], true),
    block(&["function"], &["endf", "endfunction"], true),
    block(&["struct"], &["ends", "endstruct"], true),
    block(&["union"], &["endu", "endunion"], true),
    block(&["namespace"], &["endn", "endnamespace"], true),
    block(&["bfor"], &["next", "endfor"], true),
    block(&["brept"], &["next", "endrept"], true),
    block(&["bwhile"], &["next", "endwhile"], true),
    block(&["for"], &["next", "endfor"], false),
    block(&["rept"], &["next", "endrept"], false),
    block(&["while"], &["next", "endwhile"], false),
    block(
        &["if", "ifeq", "ifmi", "ifne", "ifpl"],
        &["fi", "endif"],
        false,
    ),
    block(&["switch"], &["endswitch"], false),
    block(&["logical"], &["here", "endlogical"], false),
    block(&["virtual"], &["endv", "endvirtual"], false),
    block(&["page"], &["endp", "endpage"], false),
    block(&["alignblk"], &["endalignblk"], false),
    block(&["section"], &["send", "endsection"], false),
    block(&["encode"], &["endencode"], false),
    block(&["weak"], &["endweak"], false),
    block(&["with"], &["endwith"], false),
];

/// What a directive (with its dot, any case) does to the blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delimiter {
    /// Opens a block; do the names inside belong to it?
    Open(BlockId, bool),
    Close,
}

/// Kind of a block, to pair its two ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockId(usize);

pub fn delimiter(directive: &str) -> Option<Delimiter> {
    let word = directive.trim_start_matches('.').to_ascii_lowercase();
    let word = word.as_str();
    if let Some(id) = BLOCKS.iter().position(|b| b.open.contains(&word)) {
        return Some(Delimiter::Open(BlockId(id), BLOCKS[id].scope));
    }
    BLOCKS
        .iter()
        .any(|b| b.close.contains(&word))
        .then_some(Delimiter::Close)
}

impl BlockId {
    /// Does `directive` end a block of this kind?
    pub fn is_closed_by(self, directive: &str) -> bool {
        let word = directive.trim_start_matches('.').to_ascii_lowercase();
        BLOCKS[self.0].close.contains(&word.as_str())
    }
}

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

/// Kind of an instruction, in lower or upper case.
fn mnemonic(word: &str) -> Option<TokenKind> {
    if word.len() > 4 || !word.is_ascii() {
        return None;
    }
    let word = word.to_ascii_lowercase();
    let word = word.as_str();
    if MNEMONICS.contains(&word) || MORE_MNEMONICS.contains(&word) {
        Some(TokenKind::Mnemonic)
    } else if ILLEGAL_MNEMONICS.contains(&word)
        || MORE_ILLEGAL.contains(&word)
        || OTHER_CPU_MNEMONICS.contains(&word)
    {
        Some(TokenKind::IllegalMnemonic)
    } else {
        None
    }
}

fn is_directive(word: &str) -> bool {
    let word = word.to_ascii_lowercase();
    DIRECTIVES.contains(&word.as_str())
}

/// Does `rest`, what follows a name, define it (`= 5`, `:= 5`, `:?= 5`)?
/// Gives whether it can change, and what follows the sign.
pub fn assignment(rest: &str) -> Option<(bool, &str)> {
    let rest = rest.trim_start_matches([' ', '\t']);
    for (sign, variable) in [(":?=", true), (":=", true), ("=", false)] {
        if let Some(value) = rest.strip_prefix(sign) {
            return (!value.starts_with('=')).then_some((variable, value));
        }
    }
    None
}

/// Is a name that starts a statement, followed by `rest`, a label? At the
/// start of a line it always is; further, it may call a macro.
fn is_label(at_line_start: bool, rest: &str) -> bool {
    let next = rest.trim_start_matches([' ', '\t']);
    if at_line_start || next.is_empty() || next.starts_with(['\n', '\r', ';']) {
        return true;
    }
    if next.starts_with(':') && !next.starts_with(":=") {
        return true;
    }
    // Followed by a statement of its own.
    let word = &next[..word_end(next.as_bytes(), 0)];
    if let Some(directive) = next.strip_prefix('.') {
        return is_directive(&directive[..word_end(directive.as_bytes(), 0)]);
    }
    mnemonic(word).is_some()
}

fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

pub fn tokenize(text: &str) -> Vec<Token> {
    let s = text.as_bytes();
    let n = s.len();
    let mut tokens: Vec<Token> = Vec::new();
    let mut i = 0;
    // At the start of a statement: only a label may precede on the line.
    let mut statement = true;
    // The last thing read is a value: what follows is an operator.
    let mut value = false;
    let mut line_start = 0;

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
            line_start = i;
            statement = true;
            value = false;
            continue;
        }
        if matches!(c, b' ' | b'\t' | b'\r') {
            i += 1;
            continue;
        }
        if c == b';' {
            i += s[i..].iter().take_while(|b| **b != b'\n').count();
            push(start, i, TokenKind::Comment);
            continue;
        }
        // Strings, in one kind of quotes or the other; doubled, a quote is a
        // character. A letter in front gives the kind of bytes: x"00ff".
        let prefix = usize::from(
            matches!(c, b'b' | b'l' | b'n' | b'p' | b's' | b'x' | b'z')
                && matches!(s.get(i + 1), Some(b'"' | b'\'')),
        );
        if matches!(s[i + prefix], b'"' | b'\'') {
            let quote = s[i + prefix];
            i += prefix + 1;
            while i < n && s[i] != b'\n' {
                if s[i] == quote {
                    if s.get(i + 1) != Some(&quote) {
                        break;
                    }
                    i += 1;
                }
                i += 1;
            }
            if s.get(i) == Some(&quote) {
                i += 1;
            }
            push(start, i, TokenKind::String);
            (statement, value) = (false, true);
            continue;
        }
        // Numbers. After a value, `%` is the remainder of a division.
        let digits = |from: usize, ok: fn(&u8) -> bool| {
            from + s[from..]
                .iter()
                .take_while(|b| ok(b) || **b == b'_')
                .count()
        };
        let number_end = match c {
            b'$' if s.get(i + 1).is_some_and(u8::is_ascii_hexdigit) => {
                Some(digits(i + 1, u8::is_ascii_hexdigit))
            }
            b'%' if !value && matches!(s.get(i + 1), Some(b'0' | b'1')) => {
                Some(digits(i + 1, |b| matches!(b, b'0' | b'1')))
            }
            b'0'..=b'9' => {
                let mut end = digits(i, u8::is_ascii_digit);
                if s.get(end) == Some(&b'.') && s.get(end + 1).is_some_and(u8::is_ascii_digit) {
                    end = digits(end + 1, u8::is_ascii_digit);
                }
                Some(end)
            }
            _ => None,
        };
        if let Some(end) = number_end {
            i = end;
            push(start, i, TokenKind::Number);
            (statement, value) = (false, true);
            continue;
        }
        // A directive, unless it is a member (`vic.border`).
        if c == b'.' && s.get(i + 1).copied().is_some_and(is_ident_start) {
            let glued = i > 0 && (is_ident_char(s[i - 1]) || matches!(s[i - 1], b')' | b']'));
            let end = word_end(s, i + 1);
            let word = &text[i + 1..end];
            if statement && !glued && word.eq_ignore_ascii_case("comment") {
                i = comment_end(text, end);
                push(start, i, TokenKind::Comment);
                statement = false;
                continue;
            }
            if !glued && is_directive(word) {
                i = end;
                push(start, i, TokenKind::Directive);
            } else {
                i += 1;
                push(start, i, TokenKind::Operator);
            }
            (statement, value) = (false, false);
            continue;
        }
        // Labels without a name: `+` and `-` alone at the start of a
        // statement, and where they are used (`bne -`, `jmp ++`).
        if matches!(c, b'+' | b'-') && !value {
            let end = i + s[i..].iter().take_while(|b| **b == c).count();
            let next = s[end..].iter().find(|b| !matches!(b, b' ' | b'\t'));
            let alone = matches!(next, None | Some(b'\n' | b'\r' | b';' | b')' | b',' | b']'));
            let defined =
                statement && end == i + 1 && s.get(end).is_none_or(u8::is_ascii_whitespace);
            if alone || defined {
                i = end;
                push(start, i, TokenKind::MultiLabel);
                value = !defined;
                statement = defined;
                continue;
            }
        }
        if is_ident_start(c) {
            i = word_end(s, i);
            let word = &text[start..i];
            let rest = &text[i..];
            // The parameter of a macro (`\name`) or a member (`vic.border`).
            let part = start > 0 && matches!(s[start - 1], b'\\' | b'.');
            if statement && !part {
                if assignment(rest).is_some() {
                    push(start, i, TokenKind::Label);
                    (statement, value) = (false, true);
                    continue;
                }
                if let Some(kind) = mnemonic(word) {
                    push(start, i, kind);
                    (statement, value) = (false, false);
                    continue;
                }
                if is_label(start == line_start, rest) {
                    push(start, i, TokenKind::Label);
                    value = false;
                    continue;
                }
            }
            let next = rest.trim_start_matches(is_blank).chars().next();
            let lower = word.to_ascii_lowercase();
            if !part && next == Some('(') && FUNCTIONS.contains(&lower.as_str()) {
                push(start, i, TokenKind::Function);
            } else if !part && CONSTANTS.contains(&lower.as_str()) {
                push(start, i, TokenKind::Constant);
            }
            // A macro called without its `#`: its parameters follow.
            value = !statement;
            statement = false;
            continue;
        }
        i += 1;
        push(start, i, TokenKind::Operator);
        // The colon of a label: the statement is still to come.
        statement &= c == b':';
        value = matches!(c, b')' | b']' | b'}');
    }
    tokens
}

/// End of the `.comment` block whose text starts at `from`: after its
/// `.endc`, or the end of the text.
fn comment_end(text: &str, from: usize) -> usize {
    let mut at = from;
    for line in text[from..].split_inclusive('\n') {
        let word = line.trim_start();
        let indent = line.len() - word.len();
        for end in [".endcomment", ".endc"] {
            let found = word
                .get(..end.len())
                .is_some_and(|w| w.eq_ignore_ascii_case(end));
            let after = word.as_bytes().get(end.len());
            if at > from && found && !after.is_some_and(|b| is_ident_char(*b)) {
                return at + indent + end.len();
            }
        }
        at += line.len();
    }
    text.len()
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
            lex("start   LDA #$01 ; x // y\n  loop: dex\nend\n  bne loop\n  slo $10"),
            vec![
                ("start", Label),
                ("LDA", Mnemonic),
                ("$01", Number),
                ("; x // y", Comment),
                ("loop", Label),
                ("dex", Mnemonic),
                ("end", Label),
                ("bne", Mnemonic),
                ("slo", IllegalMnemonic),
                ("$10", Number),
            ]
        );
    }

    #[test]
    fn labels_without_a_name() {
        assert_eq!(
            lex(
                "-       dex\n        bne -\n        beq ++\n+\n+ rts\n .word (+), 10\n lda #a - 1"
            ),
            vec![
                ("-", MultiLabel),
                ("dex", Mnemonic),
                ("bne", Mnemonic),
                ("-", MultiLabel),
                ("beq", Mnemonic),
                ("++", MultiLabel),
                ("+", MultiLabel),
                ("+", MultiLabel),
                ("rts", Mnemonic),
                (".word", Directive),
                ("+", MultiLabel),
                ("10", Number),
                ("lda", Mnemonic),
                ("1", Number),
            ]
        );
    }

    #[test]
    fn definitions_and_macros() {
        assert_eq!(
            lex(
                "SCREEN = $0400\n i := 7 % 2\nwait .macro\n ldx #\\1\n .endm\n #wait 5\n wait 6\n x += 1"
            ),
            vec![
                ("SCREEN", Label),
                ("$0400", Number),
                ("i", Label),
                ("7", Number),
                ("2", Number),
                ("wait", Label),
                (".macro", Directive),
                ("ldx", Mnemonic),
                ("1", Number),
                (".endm", Directive),
                ("5", Number),
                ("6", Number),
                ("1", Number),
            ]
        );
    }

    #[test]
    fn strings_functions_and_members() {
        assert_eq!(
            lex(".text 'it''s', \"a;b\", x\"ff\"\n .byte SIN(pi), vic.word, %1010\n .if true"),
            vec![
                (".text", Directive),
                ("'it''s'", String),
                ("\"a;b\"", String),
                ("x\"ff\"", String),
                (".byte", Directive),
                ("SIN", Function),
                ("pi", Constant),
                ("%1010", Number),
                (".if", Directive),
                ("true", Constant),
            ]
        );
    }

    #[test]
    fn comment_block() {
        assert_eq!(
            lex("  .comment\n lda #1\n  .ENDC\n rts"),
            vec![(".comment\n lda #1\n  .ENDC", Comment), ("rts", Mnemonic)]
        );
        assert_eq!(lex(".comment\n rts").len(), 1);
    }

    #[test]
    fn any_text_is_safe() {
        for text in [
            "é = 'ø\n.é \\é ★ $ % x\"",
            "'",
            "x",
            ".",
            "x'",
            "\\",
            "+",
            "a.b.",
            "$é",
        ] {
            for t in tokenize(text) {
                let _ = &text[t.range.clone()];
            }
        }
    }

    #[test]
    fn usual_names() {
        for (word, usual) in [
            ("GNE", "bne"),
            ("blt", "bcc"),
            ("shl", "asl"),
            ("lda", "lda"),
        ] {
            assert_eq!(usual_name(word), usual);
        }
    }

    #[test]
    fn delimiters() {
        let Some(Delimiter::Open(id, true)) = delimiter(".PROC") else {
            panic!("no block");
        };
        assert!(id.is_closed_by(".pend") && !id.is_closed_by(".bend"));
        assert_eq!(delimiter(".fi"), Some(Delimiter::Close));
        assert_eq!(delimiter(".byte"), None);
        for block in BLOCKS {
            for word in block.open.iter().chain(block.close) {
                assert!(DIRECTIVES.contains(word), "{word}");
            }
        }
    }
}
