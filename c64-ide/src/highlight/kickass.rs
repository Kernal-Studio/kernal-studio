//! Highlighting lexer for the KickAss assembler.
//!
//! Reference: KickAssembler 5.x manual
//! (<https://www.theweb.dk/KickAssembler/webhelp/content/cpt_Introduction.html>).
//! The goal is highlighting, not parsing: when in doubt, text is left
//! uncolored rather than misclassified.

use super::{Token, TokenKind};

/// The 56 official instructions of the 6502/6510.
pub const MNEMONICS: &[&str] = &[
    "adc", "and", "asl", "bcc", "bcs", "beq", "bit", "bmi", "bne", "bpl", "brk", "bvc", "bvs",
    "clc", "cld", "cli", "clv", "cmp", "cpx", "cpy", "dec", "dex", "dey", "eor", "inc", "inx",
    "iny", "jmp", "jsr", "lda", "ldx", "ldy", "lsr", "nop", "ora", "pha", "php", "pla", "plp",
    "rol", "ror", "rti", "rts", "sbc", "sec", "sed", "sei", "sta", "stx", "sty", "tax", "tay",
    "tsx", "txa", "txs", "tya",
];

/// Illegal opcodes accepted by KickAss with `.cpu _6502` (default), aliases included.
pub const ILLEGAL_MNEMONICS: &[&str] = &[
    "ahx", "sha", "alr", "asr", "anc", "anc2", "arr", "axs", "sbx", "dcp", "dcm", "isc", "ins",
    "isb", "las", "lae", "lds", "lax", "lxa", "rla", "rra", "sax", "sbc2", "shx", "shy", "slo",
    "sre", "tas", "shs", "xaa", "ane",
];

/// Instructions specific to the 65C02 and the C64 DTV (`.cpu _65c02` / `.cpu dtv`).
pub const OTHER_CPU_MNEMONICS: &[&str] = &[
    "bra", "phx", "phy", "plx", "ply", "stz", "trb", "tsb", "stp", "wai", "sac", "sir",
];

/// Directives starting with a dot ("Quick Reference" appendix of the manual).
pub const DIRECTIVES: &[&str] = &[
    "align",
    "assert",
    "asserterror",
    "break",
    "by",
    "byte",
    "const",
    "cpu",
    "define",
    "disk",
    "dw",
    "dword",
    "encoding",
    "enum",
    "error",
    "errorif",
    "eval",
    "file",
    "filemodify",
    "filenamespace",
    "fill",
    "fillword",
    "for",
    "function",
    "if",
    "import",
    "importonce",
    "label",
    "lohifill",
    "macro",
    "memblock",
    "modify",
    "namespace",
    "pc",
    "plugin",
    "print",
    "printnow",
    "pseudocommand",
    "pseudopc",
    "return",
    "segment",
    "segmentdef",
    "segmentout",
    "struct",
    "te",
    "text",
    "var",
    "watch",
    "while",
    "wo",
    "word",
    "zp",
];

/// Sub-keywords of `.import`.
pub const IMPORT_KINDS: &[&str] = &["binary", "c64", "source", "text"];

pub const PREPROCESSOR: &[&str] = &[
    "define",
    "undef",
    "if",
    "elif",
    "else",
    "endif",
    "import",
    "importif",
    "importonce",
];

const KEYWORDS: &[&str] = &[
    "true",
    "false",
    "null",
    "else",
    "var",
    "const",
    "label",
    "enum",
    "function",
    "return",
    "macro",
    "pseudocommand",
    "struct",
];

pub const CONSTANTS: &[&str] = &[
    "BLACK",
    "WHITE",
    "RED",
    "CYAN",
    "PURPLE",
    "GREEN",
    "BLUE",
    "YELLOW",
    "ORANGE",
    "BROWN",
    "LIGHT_RED",
    "DARK_GRAY",
    "DARK_GREY",
    "GRAY",
    "GREY",
    "LIGHT_GREEN",
    "LIGHT_BLUE",
    "LIGHT_GRAY",
    "LIGHT_GREY",
    "PI",
    "E",
    "BF_C64FILE",
    "BF_BITMAP_SINGLECOLOR",
    "BF_KOALA",
    "BF_FLI",
    "BF_DOODLE",
];

/// Suffixes of the opcode constants (`LDA_IMM`, `JMP_IND`, ...).
const OPCODE_CONSTANT_MODES: &[&str] = &[
    "IMM", "ZP", "ZPX", "ZPY", "IZPX", "IZPY", "ABS", "ABSX", "ABSY", "IND", "REL",
];

pub const FUNCTIONS: &[&str] = &[
    "abs",
    "acos",
    "asin",
    "atan",
    "atan2",
    "cbrt",
    "ceil",
    "cos",
    "cosh",
    "exp",
    "expm1",
    "floor",
    "hypot",
    "IEEEremainder",
    "log",
    "log10",
    "log1p",
    "max",
    "min",
    "mod",
    "pow",
    "random",
    "round",
    "signum",
    "sin",
    "sinh",
    "sqrt",
    "tan",
    "tanh",
    "toDegrees",
    "toRadians",
    "toIntString",
    "toBinaryString",
    "toOctalString",
    "toHexString",
    "LoadBinary",
    "LoadSid",
    "LoadPicture",
    "Vector",
    "List",
    "Hashtable",
    "Matrix",
    "RotationMatrix",
    "ScaleMatrix",
    "MoveMatrix",
    "PerspectiveMatrix",
    "createFile",
    "asmCommandSize",
    "BasicUpstart",
    "BasicUpstart2",
];

/// What precedes the current word on the line, to know whether we are at the
/// start of an instruction (and so whether a word like `and` is a mnemonic).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Prev {
    StatementStart,
    Mnemonic,
    ImportDirective,
    Other,
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_mnemonic(word: &str) -> Option<TokenKind> {
    if MNEMONICS.contains(&word) {
        return Some(TokenKind::Mnemonic);
    }
    if ILLEGAL_MNEMONICS.contains(&word) || OTHER_CPU_MNEMONICS.contains(&word) {
        return Some(TokenKind::IllegalMnemonic);
    }
    // 65C02: bbr0-7, bbs0-7, rmb0-7, smb0-7.
    let b = word.as_bytes();
    if b.len() == 4
        && matches!(&word[..3], "bbr" | "bbs" | "rmb" | "smb")
        && (b'0'..=b'7').contains(&b[3])
    {
        return Some(TokenKind::IllegalMnemonic);
    }
    None
}

fn is_opcode_constant(word: &str) -> bool {
    let Some((mnemonic, mode)) = word.split_once('_') else {
        return false;
    };
    OPCODE_CONSTANT_MODES.contains(&mode)
        && mnemonic
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && is_mnemonic(&mnemonic.to_ascii_lowercase()).is_some()
}

pub fn tokenize(text: &str) -> Vec<Token> {
    let s = text.as_bytes();
    let n = s.len();
    let mut tokens = Vec::new();
    let mut i = 0;
    let mut prev = Prev::StatementStart;
    // True as long as only blanks were seen since the start of the line.
    let mut line_start = true;

    let push = |tokens: &mut Vec<Token>, start: usize, end: usize, kind: TokenKind| {
        tokens.push(Token {
            range: start..end,
            kind,
        });
    };

    while i < n {
        let c = s[i];
        let start = i;

        // End of line: back to the start of an instruction.
        if c == b'\n' {
            i += 1;
            prev = Prev::StatementStart;
            line_start = true;
            continue;
        }
        if c == b' ' || c == b'\t' || c == b'\r' {
            i += 1;
            continue;
        }
        let at_line_start = line_start;
        line_start = false;

        // Line comment.
        if c == b'/' && s.get(i + 1) == Some(&b'/') {
            while i < n && s[i] != b'\n' {
                i += 1;
            }
            push(&mut tokens, start, i, TokenKind::Comment);
            continue;
        }
        // Block comment (can span several lines).
        if c == b'/' && s.get(i + 1) == Some(&b'*') {
            i += 2;
            while i < n && !(s[i] == b'*' && s.get(i + 1) == Some(&b'/')) {
                i += 1;
            }
            i = (i + 2).min(n);
            push(&mut tokens, start, i, TokenKind::Comment);
            continue;
        }
        // Strings: "..." without escapes, @"..." with escapes.
        if c == b'"' || (c == b'@' && s.get(i + 1) == Some(&b'"')) {
            let escapes = c == b'@';
            i += if escapes { 2 } else { 1 };
            while i < n && s[i] != b'"' && s[i] != b'\n' {
                if escapes && s[i] == b'\\' && i + 1 < n && s[i + 1] != b'\n' {
                    i += 1;
                }
                i += 1;
            }
            if i < n && s[i] == b'"' {
                i += 1;
            }
            push(&mut tokens, start, i, TokenKind::String);
            prev = Prev::Other;
            continue;
        }
        // Character: 'A'.
        if c == b'\'' {
            let ch_len = text[i + 1..].chars().next().map_or(0, char::len_utf8);
            if ch_len > 0 && s.get(i + 1 + ch_len) == Some(&b'\'') {
                i += 2 + ch_len;
                push(&mut tokens, start, i, TokenKind::Number);
                prev = Prev::Other;
                continue;
            }
        }
        // Numbers.
        if c == b'$' && s.get(i + 1).is_some_and(u8::is_ascii_hexdigit) {
            i += 1;
            while i < n && s[i].is_ascii_hexdigit() {
                i += 1;
            }
            push(&mut tokens, start, i, TokenKind::Number);
            prev = Prev::Other;
            continue;
        }
        if c == b'%' && matches!(s.get(i + 1), Some(b'0' | b'1')) {
            i += 1;
            while i < n && matches!(s[i], b'0' | b'1') {
                i += 1;
            }
            push(&mut tokens, start, i, TokenKind::Number);
            prev = Prev::Other;
            continue;
        }
        if c.is_ascii_digit() {
            while i < n && s[i].is_ascii_digit() {
                i += 1;
            }
            if i + 1 < n && s[i] == b'.' && s[i + 1].is_ascii_digit() {
                i += 1;
                while i < n && s[i].is_ascii_digit() {
                    i += 1;
                }
            }
            push(&mut tokens, start, i, TokenKind::Number);
            prev = Prev::Other;
            continue;
        }
        // Preprocessor directive: # at the start of a line.
        if c == b'#' && at_line_start {
            let mut j = i + 1;
            while j < n && is_ident_char(s[j]) {
                j += 1;
            }
            if PREPROCESSOR.contains(&&text[i + 1..j]) {
                i = j;
                push(&mut tokens, start, i, TokenKind::Preprocessor);
                prev = Prev::Other;
                continue;
            }
        }
        // Dot: addressing mode suffix, directive or member access.
        if c == b'.' && s.get(i + 1).copied().is_some_and(is_ident_start) {
            let mut j = i + 1;
            while j < n && is_ident_char(s[j]) {
                j += 1;
            }
            let word = &text[i + 1..j];
            let glued = i > 0 && (is_ident_char(s[i - 1]) || matches!(s[i - 1], b')' | b']'));
            if prev == Prev::Mnemonic && glued {
                // lda.z, jmp.i, sta.abs ...
                if let Some(last) = tokens.last_mut() {
                    last.range.end = j;
                }
                i = j;
                continue;
            }
            if !glued && DIRECTIVES.contains(&word) {
                i = j;
                push(&mut tokens, start, i, TokenKind::Directive);
                prev = if word == "import" {
                    Prev::ImportDirective
                } else {
                    Prev::Other
                };
                continue;
            }
            // Member access (vic.border, list.get): plain text.
            push(&mut tokens, start, start + 1, TokenKind::Operator);
            i += 1;
            prev = Prev::Other;
            continue;
        }
        // Multi-labels: !name:  !:  !name+  !-  !+++
        if c == b'!' {
            let mut j = i + 1;
            while j < n && is_ident_char(s[j]) {
                j += 1;
            }
            let has_name = j > i + 1;
            if j < n && s[j] == b':' && s.get(j + 1) != Some(&b':') {
                i = j + 1;
                push(&mut tokens, start, i, TokenKind::MultiLabel);
                prev = Prev::StatementStart;
                continue;
            }
            if j < n && (s[j] == b'+' || s[j] == b'-') {
                let sign = s[j];
                while j < n && s[j] == sign {
                    j += 1;
                }
                // `!x-1` stays an expression (logical not then subtraction)
                // only if an operand follows; otherwise it is a reference.
                let next = s.get(j).copied().unwrap_or(b'\n');
                if !has_name || !(is_ident_char(next) || next == b'$' || next == b'%') {
                    i = j;
                    push(&mut tokens, start, i, TokenKind::MultiLabel);
                    prev = Prev::Other;
                    continue;
                }
            }
        }
        // Identifiers (with an optional @ for the root scope).
        let ident_start = if c == b'@' && s.get(i + 1).copied().is_some_and(is_ident_start) {
            i + 1
        } else {
            i
        };
        if is_ident_start(s[ident_start]) {
            let mut j = ident_start;
            while j < n && is_ident_char(s[j]) {
                j += 1;
            }
            let word = &text[ident_start..j];
            i = j;
            // Label declaration: name followed by ':' (but not '::').
            if s.get(j) == Some(&b':') && s.get(j + 1) != Some(&b':') {
                i = j + 1;
                push(&mut tokens, start, i, TokenKind::Label);
                prev = Prev::StatementStart;
                continue;
            }
            let next_non_space = s[j..].iter().copied().find(|b| *b != b' ' && *b != b'\t');
            let kind = if prev == Prev::StatementStart && ident_start == start {
                is_mnemonic(word)
            } else {
                None
            };
            let kind = kind.or_else(|| {
                if prev == Prev::ImportDirective && IMPORT_KINDS.contains(&word) {
                    Some(TokenKind::Directive)
                } else if KEYWORDS.contains(&word) {
                    Some(TokenKind::Keyword)
                } else if CONSTANTS.contains(&word) || is_opcode_constant(word) {
                    Some(TokenKind::Constant)
                } else if next_non_space == Some(b'(') && FUNCTIONS.contains(&word) {
                    Some(TokenKind::Function)
                } else {
                    None
                }
            });
            match kind {
                Some(k) => {
                    push(&mut tokens, start, i, k);
                    prev = if matches!(k, TokenKind::Mnemonic | TokenKind::IllegalMnemonic) {
                        Prev::Mnemonic
                    } else {
                        Prev::Other
                    };
                }
                None => prev = Prev::Other,
            }
            continue;
        }
        // The rest: punctuation and operators (UTF-8 handled as plain text).
        if c.is_ascii() {
            push(&mut tokens, start, start + 1, TokenKind::Operator);
            prev = if c == b'{' || c == b'}' {
                Prev::StatementStart
            } else {
                Prev::Other
            };
            i += 1;
        } else {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
            prev = Prev::Other;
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
    fn instruction_with_label_and_comment() {
        assert_eq!(
            lex("loop: inc $d020 // border"),
            vec![
                ("loop:", Label),
                ("inc", Mnemonic),
                ("$d020", Number),
                ("// border", Comment)
            ]
        );
    }

    #[test]
    fn numbers() {
        assert_eq!(
            lex("lda #%1010\nldx #42\nldy #'A'\n.var f = 2.5"),
            vec![
                ("lda", Mnemonic),
                ("%1010", Number),
                ("ldx", Mnemonic),
                ("42", Number),
                ("ldy", Mnemonic),
                ("'A'", Number),
                (".var", Directive),
                ("2.5", Number),
            ]
        );
    }

    #[test]
    fn semicolon_is_not_a_comment() {
        let tokens = lex(".for (var i=0; i<8; i++) { nop }");
        assert!(tokens.iter().all(|(_, k)| *k != Comment));
        assert!(tokens.contains(&(".for", Directive)));
        assert!(tokens.contains(&("var", Keyword)));
        assert!(tokens.contains(&("nop", Mnemonic)));
    }

    #[test]
    fn block_comment_spans_lines() {
        assert_eq!(
            lex("/* one\ntwo */ rts"),
            vec![("/* one\ntwo */", Comment), ("rts", Mnemonic)]
        );
    }

    #[test]
    fn strings() {
        assert_eq!(
            lex(r#".text "HELLO" + @"a\"b\n""#),
            vec![
                (".text", Directive),
                ("\"HELLO\"", String),
                (r#"@"a\"b\n""#, String)
            ]
        );
    }

    #[test]
    fn preprocessor_and_import() {
        assert_eq!(
            lex("#import \"lib.asm\"\n.import binary \"music.bin\"\nlda #1"),
            vec![
                ("#import", Preprocessor),
                ("\"lib.asm\"", String),
                (".import", Directive),
                ("binary", Directive),
                ("\"music.bin\"", String),
                ("lda", Mnemonic),
                ("1", Number),
            ]
        );
    }

    #[test]
    fn immediate_is_not_preprocessor() {
        assert_eq!(lex("  lda #$ff"), vec![("lda", Mnemonic), ("$ff", Number)]);
    }

    #[test]
    fn multi_labels() {
        assert_eq!(
            lex("!loop: dex\n bne !loop-\n!: jmp !+"),
            vec![
                ("!loop:", MultiLabel),
                ("dex", Mnemonic),
                ("bne", Mnemonic),
                ("!loop-", MultiLabel),
                ("!:", MultiLabel),
                ("jmp", Mnemonic),
                ("!+", MultiLabel),
            ]
        );
    }

    #[test]
    fn addressing_suffix_and_illegal_opcodes() {
        assert_eq!(
            lex("lda.z $30,x\nlax ($20),y\njmp.i $1000"),
            vec![
                ("lda.z", Mnemonic),
                ("$30", Number),
                ("lax", IllegalMnemonic),
                ("$20", Number),
                ("jmp.i", Mnemonic),
                ("$1000", Number),
            ]
        );
    }

    #[test]
    fn mnemonic_only_at_statement_start() {
        // `and` as a variable name is not an instruction.
        let tokens = lex(".var x = and + 1");
        assert!(!tokens.iter().any(|(_, k)| *k == Mnemonic));
        // After a brace, we are at the start of an instruction.
        assert!(lex("{ and #$0f }").contains(&("and", Mnemonic)));
    }

    #[test]
    fn member_access_is_not_a_directive() {
        let tokens = lex("lda music.init");
        assert_eq!(tokens, vec![("lda", Mnemonic)]);
        let tokens = lex(".var x = list.size()");
        assert!(!tokens.contains(&(".size", Directive)));
    }

    #[test]
    fn builtins() {
        assert_eq!(
            lex("lda #BLACK\n.byte LDA_IMM, round(sin(PI))"),
            vec![
                ("lda", Mnemonic),
                ("BLACK", Constant),
                (".byte", Directive),
                ("LDA_IMM", Constant),
                ("round", Function),
                ("sin", Function),
                ("PI", Constant),
            ]
        );
    }

    #[test]
    fn root_scope_label() {
        assert_eq!(
            lex("@outside: rts"),
            vec![("@outside:", Label), ("rts", Mnemonic)]
        );
    }

    #[test]
    fn non_ascii_text_is_safe() {
        // Must not panic and must respect UTF-8 boundaries.
        let text = "// smørrebrød\nlda #'ø' ø ★ \"straße\"";
        let tokens = tokenize(text);
        for t in &tokens {
            let _ = &text[t.range.clone()];
        }
        assert!(kinds_of(text, &tokens).contains(&("'ø'", Number)));
    }
}
