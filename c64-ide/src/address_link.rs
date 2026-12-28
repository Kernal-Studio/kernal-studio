//! Memory addresses written in the source code: Ctrl+click in the editor
//! shows them in the memory view.

use std::ops::Range;

use crate::highlight::{Language, Token, TokenKind};
use crate::source_symbols::Named;

/// Smallest value taken for an address wherever it is written. Below, a
/// number is more often a value or a size than a zero page address.
const FIRST_OBVIOUS: u16 = 0x100;

/// Address found in the text, as a number or a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressLink {
    /// Byte range of the number or name.
    pub range: Range<usize>,
    pub addr: u16,
}

/// Address written at the byte `byte` (bounds included). `resolve` gives the
/// value of a name of the assembly source.
pub fn address_at(
    language: Language,
    tokens: &[Token],
    text: &str,
    byte: usize,
    resolve: impl FnOnce(&str) -> Option<Named>,
) -> Option<AddressLink> {
    let Some(i) = tokens
        .iter()
        .position(|t| t.kind == TokenKind::Number && t.range.start <= byte && byte <= t.range.end)
    else {
        return match language {
            l if l.is_assembly() => name_at(tokens, text, byte, resolve),
            _ => None,
        };
    };
    let range = tokens[i].range.clone();
    let literal = text.get(range.clone())?;
    let addr = parse(literal)?;
    // What precedes the number on its line.
    let line_start = text[..range.start].rfind('\n').map_or(0, |n| n + 1);
    let before = text[line_start..range.start].trim_end();
    let previous = previous(tokens, before, line_start);
    let is_address = match language {
        Language::KickAss | Language::Tass | Language::Acme => {
            // `#` announces a value, but `#<$0400` is about an address.
            !before.ends_with('#')
                && (addr >= FIRST_OBVIOUS
                    || literal.starts_with('$') && literal.len() > 3
                    // Zero page: first thing in the operand of an instruction.
                    || previous.is_some_and(is_instruction))
        }
        Language::Basic | Language::Basic7 | Language::Basic35 => previous.is_some_and(|t| {
            ["POKE", "PEEK", "SYS", "WAIT"]
                .iter()
                .any(|k| text[t.range.clone()].eq_ignore_ascii_case(k))
        }),
        Language::Plain => false,
    };
    is_address.then_some(AddressLink { range, addr })
}

/// Address named at the byte `byte`: a label, or a constant under the same
/// conditions as a number.
fn name_at(
    tokens: &[Token],
    text: &str,
    byte: usize,
    resolve: impl FnOnce(&str) -> Option<Named>,
) -> Option<AddressLink> {
    let in_name = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.';
    let start = byte
        - text[..byte]
            .chars()
            .rev()
            .take_while(|&c| in_name(c))
            .count();
    let end = byte + text[byte..].chars().take_while(|&c| in_name(c)).count();
    let name = &text[start..end];
    // After `@`, a local name of ACME.
    if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        || text[..start].ends_with('@')
    {
        return None;
    }
    // Words with another meaning: instruction, comment, string…
    let other = tokens.iter().any(|t| {
        t.range.start < end
            && start < t.range.end
            && !matches!(t.kind, TokenKind::Label | TokenKind::Operator)
    });
    let line_start = text[..start].rfind('\n').map_or(0, |n| n + 1);
    let before = text[line_start..start].trim_end();
    if other || before.ends_with('#') {
        return None;
    }
    let named = resolve(name)?;
    let addr = u16::try_from(named.value).ok()?;
    let is_address = named.is_label
        || addr >= FIRST_OBVIOUS
        || previous(tokens, before, line_start).is_some_and(is_instruction);
    is_address.then_some(AddressLink {
        range: start..end,
        addr,
    })
}

fn is_instruction(token: &Token) -> bool {
    matches!(token.kind, TokenKind::Mnemonic | TokenKind::IllegalMnemonic)
}

fn parse(literal: &str) -> Option<u16> {
    let hex = literal.strip_prefix('$');
    if let Some(hex) = hex.or_else(|| literal.strip_prefix("0x")) {
        u16::from_str_radix(hex, 16).ok()
    } else if let Some(bin) = literal.strip_prefix('%') {
        u16::from_str_radix(bin, 2).ok()
    } else {
        literal.parse().ok()
    }
}

/// Token just before the number or name, an opening parenthesis aside: `sta` in
/// `sta ($fb),y`, `PEEK` in `PEEK(197)`.
fn previous<'a>(tokens: &'a [Token], before: &str, line_start: usize) -> Option<&'a Token> {
    let end = line_start + before.trim_end_matches(['(', ' ', '\t']).len();
    tokens.iter().find(|t| t.range.end == end)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Address at the `|` mark of the text.
    fn at(language: Language, marked: &str) -> Option<u16> {
        let byte = marked.find('|').expect("no mark");
        let text = marked.replacen('|', "", 1);
        let named = |value, is_label| Some(Named { value, is_label });
        address_at(
            language,
            &language.tokenize(&text),
            &text,
            byte,
            |name| match name {
                "start" => named(0x0810, true),
                "zp" => named(0xfb, true),
                "music.play" => named(0x1003, true),
                "BORDER" => named(0xd020, false),
                "LIVES" => named(3, false),
                "BIG" => named(0x12345, false),
                _ => None,
            },
        )
        .map(|l| l.addr)
    }

    #[test]
    fn kickass_addresses() {
        let at = |s| at(Language::KickAss, s);
        assert_eq!(at("  sta $d0|20"), Some(0xd020));
        assert_eq!(at("  sta |$d020,x // border"), Some(0xd020));
        assert_eq!(at("  sta $d020|"), Some(0xd020));
        assert_eq!(at("  lda 532|80"), Some(53280));
        assert_eq!(at("* = $08|01"), Some(0x0801));
        assert_eq!(at(".const SCREEN = $04|00"), Some(0x0400));
        assert_eq!(at("  lda #<$03|14"), Some(0x0314));
        assert_eq!(at("  lda $00|01"), Some(1));
    }

    #[test]
    fn kickass_zero_page_only_in_operands() {
        let at = |s| at(Language::KickAss, s);
        assert_eq!(at("loop: lda $f|b"), Some(0xfb));
        assert_eq!(at("  lda.z $f|b"), Some(0xfb));
        assert_eq!(at("  sta ($f|b),y"), Some(0xfb));
        assert_eq!(at("  lda #$f|b"), None);
        assert_eq!(at("  lda # $f|b"), None);
        assert_eq!(at("  .byte $f|b"), None);
        assert_eq!(at("  sta table+|8"), None);
        assert_eq!(at("  nop\n  .byte |8"), None);
    }

    #[test]
    fn not_addresses() {
        let at = |s| at(Language::KickAss, s);
        assert_eq!(at("  st|a $d020"), None);
        assert_eq!(at("// see $d0|20"), None);
        assert_eq!(at(".var x = $123|45"), None, "over 16 bits");
        assert_eq!(at(".var x = 300.|5"), None);
        assert_eq!(super::tests::at(Language::Plain, "$d0|20"), None);
    }

    #[test]
    fn names() {
        let at = |s| at(Language::KickAss, s);
        assert_eq!(at("  jmp st|art"), Some(0x0810));
        assert_eq!(at("st|art: rts"), Some(0x0810));
        assert_eq!(at("  lda #<st|art"), Some(0x0810));
        assert_eq!(at("  jsr mus|ic.play"), Some(0x1003));
        assert_eq!(at("  sta BOR|DER+1"), Some(0xd020));
        assert_eq!(at("  .byte z|p"), Some(0xfb));
        assert_eq!(at("  lda LI|VES"), Some(3));
        assert_eq!(at("  lda #LI|VES"), None);
        assert_eq!(at("  .byte LI|VES"), None);
        assert_eq!(at("  sta BI|G"), None);
        assert_eq!(at("  jmp else|where"), None);
        assert_eq!(at("// st|art"), None);
        assert_eq!(at(".text \"st|art\""), None);
        assert_eq!(super::tests::at(Language::Basic, "10 st|art"), None);
    }

    #[test]
    fn basic_addresses() {
        let at = |s| at(Language::Basic, s);
        assert_eq!(at("10 POKE 532|80,0"), Some(53280));
        assert_eq!(at("10 POKE53280,|0"), None);
        assert_eq!(at("10 poke|2,0"), Some(2));
        assert_eq!(at("10 A=PEEK(1|97)"), Some(197));
        assert_eq!(at("10 SYS 20|64"), Some(2064));
        assert_eq!(at("10 GOTO 10|00"), None);
        assert_eq!(at("10|00 END"), None);
    }
}
