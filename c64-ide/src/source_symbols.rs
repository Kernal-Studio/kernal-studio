//! Names defined in the KickAss sources, and the value of those that have one
//! (`.const`, `.label`). The symbol file of a build has no constants, and only exists
//! after a build.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use c64_debug::SymbolTable;

use crate::highlight::{Token, TokenKind};

/// Definitions followed from one to another before giving up (cycles).
const MAX_DEPTH: u8 = 16;

/// Value of a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Named {
    pub value: i64,
    /// A label is always an address; a constant may be any value.
    pub is_label: bool,
}

#[derive(Debug)]
struct Definition {
    expr: String,
    scope: Vec<String>,
    is_label: bool,
}

/// Definitions of a source file, by full name (`vic.border`). A scope without
/// a name (`.if`, macro…) is written `{n}`, which no source can refer to.
#[derive(Debug, Default)]
pub struct Source {
    definitions: HashMap<String, Definition>,
}

impl Source {
    pub fn new(tokens: &[Token], text: &str) -> Self {
        let mut definitions = HashMap::new();
        walk(tokens, text, usize::MAX, |name, found| {
            if let Some(expr) = found.expr {
                definitions
                    .entry(full_name(&found.scope, name))
                    .or_insert(Definition {
                        expr,
                        scope: found.scope,
                        is_label: found.kind == NameKind::Label,
                    });
            }
        });
        Self { definitions }
    }
}

/// What a name of a source is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameKind {
    Label,
    Constant,
    Variable,
    Macro,
    Function,
    PseudoCommand,
    Namespace,
}

/// A name of a source, as the completion needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    /// Scopes it is defined in, from the outermost one (`{n}`: without a name).
    pub scope: Vec<String>,
    pub name: String,
    pub kind: NameKind,
    /// As written after `.const` and `.label`.
    pub value: Option<String>,
}

/// Names defined in a source, each one once.
pub fn names(tokens: &[Token], text: &str) -> Vec<Name> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    walk(tokens, text, usize::MAX, |name, found| {
        if seen.insert(full_name(&found.scope, name)) {
            out.push(Name {
                name: name.to_owned(),
                scope: found.scope,
                kind: found.kind,
                value: found.expr,
            });
        }
    });
    out
}

/// A name defined in a source, met by `walk`.
struct Found {
    /// Value of `.const` and `.label`; `None` for the other definitions.
    expr: Option<String>,
    scope: Vec<String>,
    kind: NameKind,
    /// Bytes of the name in the text.
    at: Range<usize>,
}

/// Where each name of a source is defined (decision 0036): labels, `.const`,
/// `.label`, `.var`, `.macro`, `.function`, `.pseudocommand` and `.namespace`,
/// by full name (`vic.border`), with the bytes of the name. The first
/// definition of a name wins.
pub fn places(tokens: &[Token], text: &str) -> Vec<(String, Range<usize>)> {
    let mut out: Vec<(String, Range<usize>)> = Vec::new();
    walk(tokens, text, usize::MAX, |name, found| {
        let full = full_name(&found.scope, name);
        if !out.iter().any(|(n, _)| *n == full) {
            out.push((full, found.at));
        }
    });
    out
}

/// Byte range of `part`, a slice of `text`.
fn range_in(text: &str, part: &str) -> Range<usize> {
    let start = part.as_ptr() as usize - text.as_ptr() as usize;
    start..start + part.len()
}

/// First word of `rest` (letters, digits, `_`), `@` of the root scope left
/// out.
fn first_word(rest: &str) -> &str {
    let rest = rest.trim_start_matches('@');
    let end = rest
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    &rest[..end]
}

fn full_name(scope: &[String], name: &str) -> String {
    let mut parts: Vec<&str> = scope.iter().map(String::as_str).collect();
    parts.push(name);
    parts.join(".")
}

/// Scopes open at the byte `byte`, from the outermost one.
pub fn scope_at(tokens: &[Token], text: &str, byte: usize) -> Vec<String> {
    walk(tokens, text, byte, |_, _| {})
}

/// Goes through the definitions before the byte `end`; returns the scopes
/// open there.
fn walk(
    tokens: &[Token],
    text: &str,
    end: usize,
    mut define: impl FnMut(&str, Found),
) -> Vec<String> {
    let mut scope: Vec<String> = Vec::new();
    // Name of the scope opened by the next `{`.
    let mut pending: Option<String> = None;
    for t in tokens.iter().take_while(|t| t.range.start < end) {
        let word = &text[t.range.clone()];
        let rest = || {
            let line = text[t.range.end..].split(['\n', ';']).next().unwrap_or("");
            let line = line.split("//").next().unwrap_or("");
            line.split("/*").next().unwrap_or("").trim()
        };
        match (t.kind, word) {
            (TokenKind::Comment, _) => {}
            (TokenKind::Label, _) => {
                let name = word.trim_end_matches(':').trim_start_matches('@');
                define(
                    name,
                    Found {
                        expr: None,
                        scope: scope.clone(),
                        kind: NameKind::Label,
                        at: range_in(text, name),
                    },
                );
                pending = Some(name.to_owned());
            }
            (TokenKind::Directive, ".namespace") => {
                let name = rest().trim_end_matches('{').trim();
                if !name.is_empty() {
                    define(
                        name,
                        Found {
                            expr: None,
                            scope: scope.clone(),
                            kind: NameKind::Namespace,
                            at: range_in(text, name),
                        },
                    );
                }
                pending = Some(name.to_owned());
            }
            (TokenKind::Directive, ".var" | ".macro" | ".function" | ".pseudocommand") => {
                let name = first_word(rest());
                if !name.is_empty() {
                    define(
                        name,
                        Found {
                            expr: None,
                            scope: scope.clone(),
                            kind: match word {
                                ".var" => NameKind::Variable,
                                ".macro" => NameKind::Macro,
                                ".function" => NameKind::Function,
                                _ => NameKind::PseudoCommand,
                            },
                            at: range_in(text, name),
                        },
                    );
                }
                pending = None;
            }
            (TokenKind::Directive, ".filenamespace") => scope.push(rest().to_owned()),
            (TokenKind::Directive, ".const" | ".label") => {
                if let Some((name, expr)) = rest().split_once('=') {
                    let name = name.trim().trim_start_matches('@');
                    define(
                        name,
                        Found {
                            expr: Some(expr.trim().to_owned()),
                            scope: scope.clone(),
                            kind: if word == ".label" {
                                NameKind::Label
                            } else {
                                NameKind::Constant
                            },
                            at: range_in(text, name),
                        },
                    );
                }
            }
            (TokenKind::Operator, "{") => {
                let name = pending.take();
                scope.push(name.unwrap_or_else(|| format!("{{{}}}", t.range.start)));
            }
            (TokenKind::Operator, "}") => {
                scope.pop();
            }
            // The dots of `.namespace a.b {`.
            (TokenKind::Operator, ".") => {}
            _ => pending = None,
        }
    }
    scope
}

/// Value of `name` used in `scope` of `current`: from this file, the last
/// build, or the other files if they agree.
pub fn resolve(
    name: &str,
    scope: &[String],
    current: &Source,
    others: &[Source],
    symbols: &SymbolTable,
) -> Option<Named> {
    let mut resolver = Resolver {
        files: std::iter::once(current).chain(others).collect(),
        symbols,
        depth: 0,
    };
    resolver.resolve(0, name, scope)
}

struct Resolver<'a> {
    files: Vec<&'a Source>,
    symbols: &'a SymbolTable,
    depth: u8,
}

impl Resolver<'_> {
    fn resolve(&mut self, file: usize, name: &str, scope: &[String]) -> Option<Named> {
        if self.depth >= MAX_DEPTH {
            return None;
        }
        self.depth += 1;
        let found = self.lookup(file, name, scope);
        self.depth -= 1;
        found
    }

    fn lookup(&mut self, file: usize, name: &str, scope: &[String]) -> Option<Named> {
        // From the innermost scope to the root.
        let names: Vec<String> = (0..=scope.len())
            .rev()
            .map(|n| full_name(&scope[..n], name))
            .collect();
        for full in &names {
            let defined = self.files[file].definitions.contains_key(full);
            if let Some(found) = self.defined_in(file, full) {
                return Some(found);
            }
            if let Some(addr) = self.symbols.value_of(full) {
                return Some(Named {
                    value: addr.into(),
                    is_label: self.symbols.labels_at(addr).contains(full),
                });
            }
            if defined {
                // Too complex to compute: no outer name instead.
                return None;
            }
        }
        for full in names.iter().filter(|n| !n.contains('{')) {
            let mut found = None;
            for other in (0..self.files.len()).filter(|&f| f != file) {
                if !self.files[other].definitions.contains_key(full) {
                    continue;
                }
                let named = self.defined_in(other, full)?;
                if found.is_some_and(|f: Named| f.value != named.value) {
                    return None;
                }
                found = Some(named);
            }
            if found.is_some() {
                return found;
            }
        }
        None
    }

    fn defined_in(&mut self, file: usize, full: &str) -> Option<Named> {
        let source = self.files[file];
        let d = source.definitions.get(full)?;
        let mut expr = d.expr.as_str();
        let value = self.sum(file, &d.scope, &mut expr)?;
        expr.trim().is_empty().then_some(Named {
            value,
            is_label: d.is_label,
        })
    }

    /// Sums and products of numbers and names; anything else is `None`.
    fn sum(&mut self, file: usize, scope: &[String], s: &mut &str) -> Option<i64> {
        let mut value = self.product(file, scope, s)?;
        loop {
            if eat(s, '+') {
                value = value.checked_add(self.product(file, scope, s)?)?;
            } else if eat(s, '-') {
                value = value.checked_sub(self.product(file, scope, s)?)?;
            } else {
                return Some(value);
            }
        }
    }

    fn product(&mut self, file: usize, scope: &[String], s: &mut &str) -> Option<i64> {
        let mut value = self.factor(file, scope, s)?;
        while eat(s, '*') {
            value = value.checked_mul(self.factor(file, scope, s)?)?;
        }
        Some(value)
    }

    fn factor(&mut self, file: usize, scope: &[String], s: &mut &str) -> Option<i64> {
        for (open, close) in [('(', ')'), ('[', ']')] {
            if eat(s, open) {
                let value = self.sum(file, scope, s)?;
                return eat(s, close).then_some(value);
            }
        }
        let (radix, digits) = match s.chars().next()? {
            '$' => (16, &s[1..]),
            '%' => (2, &s[1..]),
            _ => (10, *s),
        };
        let len = digits
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
            .unwrap_or(digits.len());
        let (word, rest) = digits.split_at(len);
        *s = rest;
        if radix == 10 && word.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
            return self.resolve(file, word, scope).map(|n| n.value);
        }
        i64::from_str_radix(word, radix).ok()
    }
}

fn eat(s: &mut &str, c: char) -> bool {
    *s = s.trim_start();
    let Some(rest) = s.strip_prefix(c) else {
        return false;
    };
    *s = rest.trim_start();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::highlight::Language;

    fn source(text: &str) -> Source {
        Source::new(&Language::KickAss.tokenize(text), text)
    }

    /// Value of `name` at the end of `text`.
    fn value(text: &str, name: &str, others: &[&str]) -> Option<i64> {
        let others: Vec<Source> = others.iter().map(|t| source(t)).collect();
        let symbols = SymbolTable::new([
            ("start", 0x0810, true),
            ("start.inner", 0x0812, true),
            ("music.play", 0x1003, true),
        ]);
        let tokens = Language::KickAss.tokenize(text);
        let scope = scope_at(&tokens, text, text.len());
        resolve(name, &scope, &source(text), &others, &symbols).map(|n| n.value)
    }

    #[test]
    fn computed_constants() {
        let text = ".const SCREEN = $0400 // screen\n\
                    .const LINE=SCREEN + 40*[2+1]; .label zp = %11\n\
                    .const HALF = SCREEN / 2\n.const LOOP = LOOP + 1\n\
                    // .const OLD = 1\n";
        assert_eq!(value(text, "SCREEN", &[]), Some(0x400));
        assert_eq!(value(text, "LINE", &[]), Some(0x400 + 120));
        assert_eq!(value(text, "zp", &[]), Some(3));
        assert_eq!(value(text, "HALF", &[]), None);
        assert_eq!(value(text, "LOOP", &[]), None);
        assert_eq!(value(text, "OLD", &[]), None);
    }

    #[test]
    fn scopes() {
        let text = ".const A = 1\n.namespace vic {\n.const A = 2\n.label border = $d020\n";
        assert_eq!(value(text, "A", &[]), Some(2));
        assert_eq!(value(text, "border", &[]), Some(0xd020));
        let closed = format!("{text}}}\n");
        assert_eq!(value(&closed, "A", &[]), Some(1));
        assert_eq!(value(&closed, "border", &[]), None);
        assert_eq!(value(&closed, "vic.border", &[]), Some(0xd020));
        // Labels of the build.
        assert_eq!(
            value("start: {\n .if (true) {\n", "inner", &[]),
            Some(0x0812)
        );
        assert_eq!(value("start: {\n}\n", "inner", &[]), None);
        assert_eq!(value("", "music.play", &[]), Some(0x1003));
        // Constants of a macro stay in it.
        let mac = ".macro m() {\n.const L = 5\n";
        assert_eq!(value(mac, "L", &[]), Some(5));
        assert_eq!(value(&format!("{mac}}}\n"), "L", &[]), None);
    }

    #[test]
    fn places_of_every_definition() {
        let text = "start: {\n  inner: nop\n}\n.namespace vic {\n.label border = $d020\n}\n\
                    .const N = 3 // n\n.var count = 0\n.macro clear(addr) {\n}\n\
                    .function double(x) { .return x*2 }\n.pseudocommand mov src : dst {\n}\n\
                    @root: rts\n";
        let tokens = Language::KickAss.tokenize(text);
        let found = places(&tokens, text);
        let names: Vec<(&str, &str)> = found
            .iter()
            .map(|(n, r)| (n.as_str(), &text[r.clone()]))
            .collect();
        assert_eq!(
            names,
            vec![
                ("start", "start"),
                ("start.inner", "inner"),
                ("vic", "vic"),
                ("vic.border", "border"),
                ("N", "N"),
                ("count", "count"),
                ("clear", "clear"),
                ("double", "double"),
                ("mov", "mov"),
                ("root", "root"),
            ]
        );
    }

    #[test]
    fn other_files() {
        let hw = ".const BASE = $d000\n.const BORDER = BASE+$20\n.macro m() {\n.const L = 5\n}\n";
        assert_eq!(value("", "BORDER", &[hw]), Some(0xd020));
        assert_eq!(value("", "L", &[hw]), None);
        assert_eq!(value("", "BORDER", &[hw, ".const BORDER = 1\n"]), None);
        assert_eq!(value(".const BORDER = 2\n", "BORDER", &[hw]), Some(2));
    }
}
