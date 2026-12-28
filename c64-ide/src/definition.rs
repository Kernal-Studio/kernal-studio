//! Go to the definition (decision 0036): what a Ctrl+click or F2 points at in
//! the text, and where it is defined.

use std::ops::Range;

use crate::highlight::{Language, Token, TokenKind};
use crate::source_symbols;

/// What has a definition somewhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wanted {
    /// A name of an assembly source, with the scopes open where it is used.
    Name { name: String, scope: Vec<String> },
    /// The file of an `#import` or `.include`, as written.
    Import(String),
    /// A BASIC line number.
    BasicLine(u32),
}

/// A link of the text: its bytes and what it leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub range: Range<usize>,
    pub wanted: Wanted,
}

/// Link at the byte `byte` (bounds included).
pub fn link_at(language: Language, tokens: &[Token], text: &str, byte: usize) -> Option<Link> {
    match language {
        Language::KickAss | Language::Tass | Language::Acme => {
            import_at(language, tokens, text, byte)
                .or_else(|| name_at(language, tokens, text, byte))
        }
        Language::Basic | Language::Basic7 | Language::Basic35 => basic_at(tokens, text, byte),
        Language::Plain => None,
    }
}

fn token_at(tokens: &[Token], byte: usize) -> Option<&Token> {
    tokens
        .iter()
        .find(|t| t.range.start <= byte && byte <= t.range.end)
}

/// Bytes from the start of the line of `byte` to `byte`.
fn line_before(text: &str, byte: usize) -> &str {
    let start = text[..byte].rfind('\n').map_or(0, |n| n + 1);
    &text[start..byte]
}

/// The string of `#import "file"`, `#importonce`-free, or `.import source "file"`;
/// of `.include "file"` for 64tass, `!source "file"` for ACME.
fn import_at(language: Language, tokens: &[Token], text: &str, byte: usize) -> Option<Link> {
    let t = token_at(tokens, byte).filter(|t| t.kind == TokenKind::String)?;
    let before = line_before(text, t.range.start).trim();
    // A label may come before.
    let directive = before.split_whitespace().next_back().unwrap_or("");
    let is_one_of = |all: &[&str]| all.iter().any(|d| directive.eq_ignore_ascii_case(d));
    let is_import = match language {
        Language::Tass => is_one_of(&[".include", ".binclude"]),
        Language::Acme => is_one_of(&["!source", "!src"]),
        _ => {
            before == "#import"
                || before == "#include"
                || before.starts_with(".import") && before.ends_with("source")
        }
    };
    let quoted = &text[t.range.clone()];
    let file = quoted.trim_matches(['"', '\'']);
    (is_import && !file.is_empty()).then(|| Link {
        range: t.range.clone(),
        wanted: Wanted::Import(file.to_owned()),
    })
}

/// A name (`border`, `vic.border`, `:clear(`), not where it is defined.
fn name_at(language: Language, tokens: &[Token], text: &str, byte: usize) -> Option<Link> {
    let in_name = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.';
    let start = byte
        - text[..byte]
            .chars()
            .rev()
            .take_while(|&c| in_name(c))
            .count();
    let end = byte + text[byte..].chars().take_while(|&c| in_name(c)).count();
    let name = text[start..end].trim_end_matches('.');
    let end = start + name.len();
    // `.name` and `@name` are local names of ACME.
    let mut start = start;
    let bare = if language == Language::Acme {
        start -= usize::from(text[..start].ends_with('@'));
        name.trim_start_matches('.')
    } else {
        name
    };
    let name = &text[start..end];
    if !bare.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
        return None;
    }
    // Words with another meaning (instruction, directive, comment, string…),
    // and the definition itself (`name:`).
    let other = tokens
        .iter()
        .any(|t| t.range.start < end && start < t.range.end && t.kind != TokenKind::Operator);
    if other {
        return None;
    }
    let scope = source_symbols::scope_at(language, tokens, text, start);
    Some(Link {
        range: start..end,
        wanted: Wanted::Name {
            name: name.to_owned(),
            scope,
        },
    })
}

/// A line number after `GOTO`, `GOSUB`, `THEN` or `RUN` (`ON X GOTO 10,20`).
fn basic_at(tokens: &[Token], text: &str, byte: usize) -> Option<Link> {
    let t = token_at(tokens, byte).filter(|t| t.kind == TokenKind::Number)?;
    let number: u32 = text[t.range.clone()].parse().ok()?;
    let before = line_before(text, t.range.start)
        .trim_end_matches(|c: char| c.is_ascii_digit() || c == ',' || c == ' ')
        .to_ascii_uppercase();
    let jump = ["GOTO", "GO TO", "GOSUB", "THEN", "RUN"]
        .iter()
        .any(|k| before.ends_with(k));
    jump.then(|| Link {
        range: t.range.clone(),
        wanted: Wanted::BasicLine(number),
    })
}

/// Byte where the BASIC line `number` starts in `text`.
pub fn basic_line(tokens: &[Token], text: &str, number: u32) -> Option<usize> {
    tokens
        .iter()
        .find(|t| t.kind == TokenKind::LineNumber && text[t.range.clone()].parse() == Ok(number))
        .map(|t| t.range.start)
}

/// Where `name`, used inside `scope`, is defined: from the innermost scope to
/// the root, in `current` first, then in `others` (in order). Gives the index
/// of the file (`None`: `current`) and the bytes of the name there. `any_case`:
/// failing the name as it is written, one with other capitals (64tass).
pub fn find(
    name: &str,
    scope: &[String],
    current: &[(String, Range<usize>)],
    others: &[&[(String, Range<usize>)]],
    any_case: bool,
) -> Option<(Option<usize>, Range<usize>)> {
    // The root scope of KickAss; `@name` of ACME is found as it is.
    let is_known = |n: &str| current.iter().any(|(full, _)| full.ends_with(n));
    let name = match name.strip_prefix('@') {
        Some(root) if !is_known(name) => root,
        _ => name,
    };
    let fulls: Vec<String> = (0..=scope.len())
        .rev()
        .map(|n| {
            let mut parts: Vec<&str> = scope[..n].iter().map(String::as_str).collect();
            parts.push(name);
            parts.join(".")
        })
        .collect();
    let lookup = |places: &[(String, Range<usize>)], full: &str| {
        places
            .iter()
            .find(|(n, _)| n == full)
            .or_else(|| {
                let same = |(n, _): &&(String, _)| n.eq_ignore_ascii_case(full);
                places.iter().find(same).filter(|_| any_case)
            })
            .map(|(_, r)| r.clone())
    };
    for full in &fulls {
        if let Some(r) = lookup(current, full) {
            return Some((None, r));
        }
    }
    // Unnamed scopes (`{12}`) are private to their file.
    for full in fulls.iter().filter(|f| !f.contains('{')) {
        for (i, places) in others.iter().enumerate() {
            if let Some(r) = lookup(places, full) {
                return Some((Some(i), r));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(language: Language, text: &str, at: &str) -> Option<Link> {
        let tokens = language.tokenize(text);
        let byte = text.find(at).unwrap() + 1;
        link_at(language, &tokens, text, byte)
    }

    fn name(text: &str, at: &str) -> Option<(String, Vec<String>)> {
        match link(Language::KickAss, text, at)?.wanted {
            Wanted::Name { name, scope } => Some((name, scope)),
            _ => None,
        }
    }

    #[test]
    fn names_with_their_scope() {
        let text = "start: {\n  lda border\n  jmp vic.border\n  :clear($0400)\n}\n";
        assert_eq!(
            name(text, "border\n"),
            Some(("border".into(), vec!["start".into()]))
        );
        assert_eq!(name(text, "vic.").map(|n| n.0), Some("vic.border".into()));
        assert_eq!(name(text, "clear").map(|n| n.0), Some("clear".into()));
        // Not names: instruction, definition, comment, number.
        assert_eq!(name(text, "lda"), None);
        assert_eq!(name(text, "start:"), None);
        assert_eq!(name("// see border\n", "border"), None);
        assert_eq!(name("lda #$10\n", "$10"), None);
        // `#` announces a constant, which has a definition too.
        assert_eq!(
            name("lda #COLOR\n", "COLOR").map(|n| n.0),
            Some("COLOR".into())
        );
        assert_eq!(
            name("lda border.\n", "border").map(|n| n.0),
            Some("border".into())
        );
    }

    #[test]
    fn imports() {
        let wanted = |text: &str, at| link(Language::KickAss, text, at).map(|l| l.wanted);
        assert_eq!(
            wanted("#import \"lib/irq.asm\"\n", "lib"),
            Some(Wanted::Import("lib/irq.asm".into()))
        );
        assert_eq!(
            wanted(".import source \"x.asm\"\n", "x.asm"),
            Some(Wanted::Import("x.asm".into()))
        );
        assert_eq!(wanted(".text \"x.asm\"\n", "x.asm"), None);
        assert_eq!(wanted(".import binary \"x.bin\"\n", "x.bin"), None);
    }

    #[test]
    fn basic_jumps() {
        let text = "10 GOTO 30\n20 ON X GOSUB 10, 30\n30 IF A THEN 20\n40 PRINT 10\n";
        let wanted = |at| link(Language::Basic, text, at).map(|l| l.wanted);
        assert_eq!(wanted("30\n20"), Some(Wanted::BasicLine(30)));
        assert_eq!(wanted("10, "), Some(Wanted::BasicLine(10)));
        assert_eq!(wanted("30\n30"), Some(Wanted::BasicLine(30)));
        assert_eq!(wanted("20\n40"), Some(Wanted::BasicLine(20)));
        // `PRINT 10`: a value, not a line.
        assert_eq!(wanted("10\n"), None);
        let tokens = Language::Basic.tokenize(text);
        assert_eq!(basic_line(&tokens, text, 30), text.find("30 IF"));
        assert_eq!(basic_line(&tokens, text, 50), None);
    }

    #[test]
    fn search_through_scopes_and_files() {
        let text = "x: nop\n.namespace vic {\n  x: nop\n  .label border = $d020\n}\n";
        let tokens = Language::KickAss.tokenize(text);
        let current = source_symbols::places(Language::KickAss, &tokens, text);
        let other_text = ".macro clear(a) {\n}\nborder: nop\n";
        let other = source_symbols::places(
            Language::KickAss,
            &Language::KickAss.tokenize(other_text),
            other_text,
        );
        let others: Vec<&[(String, Range<usize>)]> = vec![&other];
        let at = |name: &str, scope: &[&str]| {
            let scope: Vec<String> = scope.iter().map(|s| s.to_string()).collect();
            find(name, &scope, &current, &others, false)
        };
        let second_x = text.rfind("x:").unwrap();
        assert_eq!(at("x", &["vic"]), Some((None, second_x..second_x + 1)));
        assert_eq!(at("x", &[]), Some((None, 0..1)));
        assert_eq!(at("vic.border", &[]).map(|f| f.0), Some(None));
        // `border` alone at the root: only the other file has one.
        let other_border = other_text.find("border").unwrap();
        assert_eq!(
            at("border", &[]),
            Some((Some(0), other_border..other_border + 6))
        );
        assert_eq!(at("clear", &["vic"]).map(|f| f.0), Some(Some(0)));
        assert_eq!(at("nothing", &[]), None);
    }

    #[test]
    fn links_of_a_64tass_source() {
        let text = "        .include 'lib/irq.asm'\nstart   lda #0\n_loop   jmp _loop\n\
                    \x20       #wait 5\n        jmp START ; start\n        .binary \"x.bin\"\n\
                    COLOR = 5\n        .text \"irq\"\n";
        let wanted = |at| link(Language::Tass, text, at).map(|l| l.wanted);
        assert_eq!(wanted("lib/"), Some(Wanted::Import("lib/irq.asm".into())));
        let name = |name: &str, scope: &[&str]| {
            Some(Wanted::Name {
                name: name.into(),
                scope: scope.iter().map(|s| (*s).to_owned()).collect(),
            })
        };
        assert_eq!(wanted("_loop\n"), name("_loop", &["start"]));
        assert_eq!(wanted("wait"), name("wait", &["start"]));
        assert_eq!(wanted("START"), name("START", &["start"]));
        for other in ["x.bin", "COLOR", "irq\"", "start\n", "start  "] {
            assert_eq!(wanted(other), None, "{other}");
        }
        let places = source_symbols::places(Language::Tass, &Language::Tass.tokenize(text), text);
        let at = |any_case| find("START", &[], &places, &[], any_case);
        let start = text.find("start").unwrap();
        assert_eq!(at(true), Some((None, start..start + 5)));
        assert_eq!(at(false), None);
    }

    #[test]
    fn links_of_an_acme_source() {
        let text = "!source \"lib/a.a\"\nx !SRC \"b.a\"\n!bin \"x.bin\"\nstart lda BORDER\n.loop bne .loop ;\n\
                    @a beq @a ;\nother beq @a !\n!macro set .v { lda #.v ;\n}\n +set 1\n";
        let tokens = Language::Acme.tokenize(text);
        let places = source_symbols::places(Language::Acme, &tokens, text);
        let link = |needle: &str| {
            let byte = text.find(needle).unwrap() + 2;
            link_at(Language::Acme, &tokens, text, byte)
        };
        let import = |needle: &str| link(needle).map(|l| l.wanted);
        assert_eq!(import("lib/a.a"), Some(Wanted::Import("lib/a.a".into())));
        assert_eq!(import("b.a\"\n!bin"), Some(Wanted::Import("b.a".into())));
        assert_eq!(import("x.bin"), None);
        let definition = |needle: &str| match link(needle)?.wanted {
            Wanted::Name { name, scope } => {
                let (_, range) = find(&name, &scope, &places, &[], false)?;
                Some((name, range.start))
            }
            _ => None,
        };
        let at = |name: &str, place: &str| Some((name.to_owned(), text.find(place).unwrap()));
        assert_eq!(definition(".loop ;"), at(".loop", ".loop bne"));
        assert_eq!(definition("@a ;"), at("@a", "@a beq"));
        assert_eq!(definition("@a !"), None, "after another label");
        assert_eq!(definition(".v ;"), at(".v", ".v {"));
        assert_eq!(definition("set 1"), at("set", "set .v"));
        assert_eq!(definition("BORDER"), None);
        assert_eq!(definition("start"), None, "where it is defined");
    }
}
