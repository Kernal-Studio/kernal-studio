//! Names defined in the assembly sources, and the value of those that have one
//! (`.const`, `.label`; `NAME = value` for 64tass and ACME). The symbol file of a build has no constants, and only exists
//! after a build.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use c64_debug::SymbolTable;

use crate::highlight::tass::{self, Delimiter};
use crate::highlight::{Language, Token, TokenKind, acme};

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
    /// 64tass: names are also found without regard to case.
    any_case: bool,
    /// 64tass and ACME: `[…]` is a list.
    lists: bool,
}

impl Source {
    pub fn new(language: Language, tokens: &[Token], text: &str) -> Self {
        let mut definitions = HashMap::new();
        walk(language, tokens, text, usize::MAX, |name, found| {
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
        Self {
            definitions,
            any_case: language == Language::Tass,
            lists: matches!(language, Language::Tass | Language::Acme),
        }
    }

    /// Definition of `full`, exactly as written if there is one.
    fn get(&self, full: &str) -> Option<&Definition> {
        self.definitions.get(full).or_else(|| {
            self.any_case.then(|| {
                let mut same = self.definitions.iter();
                same.find(|(n, _)| n.eq_ignore_ascii_case(full))
                    .map(|(_, d)| d)
            })?
        })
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
pub fn names(language: Language, tokens: &[Token], text: &str) -> Vec<Name> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    walk(language, tokens, text, usize::MAX, |name, found| {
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
pub fn places(language: Language, tokens: &[Token], text: &str) -> Vec<(String, Range<usize>)> {
    let mut out: Vec<(String, Range<usize>)> = Vec::new();
    walk(language, tokens, text, usize::MAX, |name, found| {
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
pub fn scope_at(language: Language, tokens: &[Token], text: &str, byte: usize) -> Vec<String> {
    walk(language, tokens, text, byte, |_, _| {})
}

/// Goes through the definitions before the byte `end`; returns the scopes
/// open there.
fn walk(
    language: Language,
    tokens: &[Token],
    text: &str,
    end: usize,
    define: impl FnMut(&str, Found),
) -> Vec<String> {
    match language {
        Language::Tass => walk_tass(tokens, text, end, define),
        Language::Acme => walk_acme(tokens, text, end, define),
        _ => walk_kickass(tokens, text, end, define),
    }
}

/// Block of a 64tass source being read.
struct TassBlock {
    id: tass::BlockId,
    /// Name of its scope; `None` if its names belong to the block around it.
    name: Option<String>,
    /// Last label seen inside: the names that start with `_` belong to it, as
    /// in the label files of 64tass (`start._loop`).
    label: Option<String>,
}

/// Scope of a name defined, or used, after `blocks` were opened. `label`: the
/// last one of the file.
fn tass_scope(blocks: &[TassBlock], label: Option<&String>, local: bool) -> Vec<String> {
    let mut scope: Vec<String> = blocks.iter().filter_map(|b| b.name.clone()).collect();
    if local {
        // A block without names of its own shares the label around it.
        let inner = blocks.iter().rev().find(|b| b.name.is_some());
        scope.extend(inner.map_or(label, |b| b.label.as_ref()).cloned());
    }
    scope
}

/// [`walk`] in a 64tass source.
fn walk_tass(
    tokens: &[Token],
    text: &str,
    end: usize,
    mut define: impl FnMut(&str, Found),
) -> Vec<String> {
    let mut blocks: Vec<TassBlock> = Vec::new();
    let mut file_label: Option<String> = None;
    let count = tokens.partition_point(|t| t.range.start < end);
    let tokens = &tokens[..count];
    let line_of = |at: usize| text[at..].split('\n').next().unwrap_or("");
    // A directive after a label on the same line gives its meaning.
    for (n, t) in tokens.iter().enumerate() {
        let word = &text[t.range.clone()];
        match t.kind {
            TokenKind::Label => {
                let rest = line_of(t.range.end);
                let after = rest.trim_start_matches([' ', '\t', ':']);
                let next = after.split([' ', '\t', ';', '\r']).next().unwrap_or("");
                let (kind, expr) = match tass::assignment(rest) {
                    Some((true, _)) => (NameKind::Variable, None),
                    Some((false, value)) => {
                        let value = value.split(';').next().unwrap_or("").trim();
                        (NameKind::Constant, Some(value.to_owned()))
                    }
                    None => {
                        let kind = match next.to_ascii_lowercase().as_str() {
                            ".macro" | ".segment" => NameKind::Macro,
                            ".function" | ".sfunction" => NameKind::Function,
                            ".namespace" => NameKind::Namespace,
                            ".var" => NameKind::Variable,
                            _ => NameKind::Label,
                        };
                        (kind, None)
                    }
                };
                let scope = tass_scope(&blocks, file_label.as_ref(), word.starts_with('_'));
                if kind == NameKind::Label && !word.starts_with('_') {
                    let inner = blocks.iter_mut().rev().find(|b| b.name.is_some());
                    *inner.map_or(&mut file_label, |b| &mut b.label) = Some(word.to_owned());
                }
                let at = t.range.clone();
                define(
                    word,
                    Found {
                        expr,
                        scope,
                        kind,
                        at,
                    },
                );
            }
            TokenKind::Directive => {
                match tass::delimiter(word) {
                    Some(Delimiter::Open(id, scoped)) => {
                        // The label on the same line gives its name.
                        let label = tokens[..n]
                            .iter()
                            .rev()
                            .find(|p| p.kind != TokenKind::Operator)
                            .filter(|p| p.kind == TokenKind::Label)
                            .filter(|p| !text[p.range.end..t.range.start].contains('\n'));
                        let name = scoped.then(|| {
                            label.map_or_else(
                                || format!("{{{}}}", t.range.start),
                                |p| text[p.range.clone()].to_owned(),
                            )
                        });
                        blocks.push(TassBlock {
                            id,
                            name,
                            label: None,
                        });
                    }
                    Some(Delimiter::Close) => {
                        if let Some(open) = blocks.iter().rposition(|b| b.id.is_closed_by(word)) {
                            blocks.truncate(open);
                        }
                    }
                    None => {}
                }
                // The variable of a loop: `.for i := 0, …`, `.for i in …`.
                let rest = line_of(t.range.end).trim_start();
                let name = first_word(rest);
                let is_loop = [".for", ".bfor"]
                    .iter()
                    .any(|w| word.eq_ignore_ascii_case(w));
                if is_loop && !name.is_empty() {
                    define(
                        name,
                        Found {
                            expr: None,
                            scope: tass_scope(&blocks, file_label.as_ref(), false),
                            kind: NameKind::Variable,
                            at: range_in(text, name),
                        },
                    );
                }
            }
            _ => {}
        }
    }
    tass_scope(&blocks, file_label.as_ref(), true)
}

/// Where the local names of an ACME source belong.
#[derive(Clone, Copy, Default)]
struct AcmeZone {
    /// Byte where the zone or the macro starts: `.name` belongs to it.
    start: usize,
    /// Last global label in it: `@name` belongs to it.
    label: usize,
}

impl AcmeZone {
    /// Scope of a name, from its first character. The two kinds of local names
    /// are private to their file.
    fn scope(self, name: &str) -> Vec<String> {
        let mut scope = self.all();
        scope.truncate(match name.as_bytes().first() {
            Some(b'.') => 1,
            Some(b'@') => 2,
            _ => 0,
        });
        scope
    }

    fn all(self) -> Vec<String> {
        vec![format!("{{{}}}", self.start), format!("{{{}}}", self.label)]
    }
}

/// First name of `rest`, its `.` or `@` included.
fn acme_word(rest: &str) -> &str {
    let bare = rest.strip_prefix(['.', '@']).unwrap_or(rest);
    let end = bare
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(bare.len());
    match end {
        0 => "",
        _ => &rest[..rest.len() - bare.len() + end],
    }
}

/// [`walk`] in an ACME source.
fn walk_acme(
    tokens: &[Token],
    text: &str,
    end: usize,
    mut define: impl FnMut(&str, Found),
) -> Vec<String> {
    let mut zone = AcmeZone::default();
    // For each open `{`, the zone to go back to at its end.
    let mut open: Vec<Option<AcmeZone>> = Vec::new();
    // A block that starts on this line has its own zone.
    let mut pending: Option<AcmeZone> = None;
    let mut directive = String::new();
    let mut last = 0;
    for (n, t) in tokens.iter().enumerate() {
        if t.range.start >= end {
            break;
        }
        if text[last..t.range.start].contains('\n') {
            pending = None;
            directive.clear();
        }
        last = t.range.end;
        let word = &text[t.range.clone()];
        // The rest of the statement.
        let rest = || {
            let line = text[t.range.end..].split('\n').next().unwrap_or("");
            let limit = t.range.end + line.len();
            let next = tokens[n + 1..]
                .iter()
                .take_while(|t| t.range.start < limit)
                .find(|t| {
                    t.kind == TokenKind::Comment
                        || t.kind == TokenKind::Operator
                            && [":", "{", "}"].contains(&&text[t.range.clone()])
                });
            &text[t.range.end..next.map_or(limit, |t| t.range.start)]
        };
        let mut add = |name: &str, kind, expr, zone: AcmeZone| {
            if !name.is_empty() {
                let found = Found {
                    expr,
                    scope: zone.scope(name),
                    kind,
                    at: range_in(text, name),
                };
                define(name, found);
            }
        };
        match (t.kind, word) {
            (TokenKind::Label, _) => {
                let value = acme::assignment(rest()).map(|v| v.trim().to_owned());
                let kind = match (directive.as_str(), &value) {
                    ("!set", _) => NameKind::Variable,
                    ("!addr" | "!address", _) | (_, None) => NameKind::Label,
                    _ => NameKind::Constant,
                };
                if value.is_none() && !word.starts_with(['.', '@']) {
                    zone.label = t.range.start;
                }
                let value = value.filter(|_| kind != NameKind::Variable);
                add(word, kind, value, zone);
            }
            (TokenKind::Directive, _) => {
                directive = word.to_ascii_lowercase();
                let start = t.range.start;
                match directive.as_str() {
                    "!macro" => {
                        let rest = rest().trim_start();
                        let name = acme_word(rest);
                        add(name, NameKind::Macro, None, zone);
                        pending = Some(zone);
                        zone = AcmeZone {
                            start,
                            label: start,
                        };
                        for parameter in rest[name.len()..].split(',') {
                            let parameter = parameter.trim_start().trim_start_matches('~');
                            add(acme_word(parameter), NameKind::Variable, None, zone);
                        }
                    }
                    "!zone" | "!zn" | "!subzone" | "!sz" => {
                        pending = Some(zone);
                        zone = AcmeZone {
                            start,
                            label: start,
                        };
                    }
                    "!for" => {
                        let name = acme_word(rest().trim_start());
                        add(name, NameKind::Variable, None, zone);
                    }
                    _ => {}
                }
            }
            (TokenKind::Operator, "{") => {
                open.push(pending.take());
                directive.clear();
            }
            (TokenKind::Operator, "}") => {
                if let Some(Some(around)) = open.pop() {
                    zone = around;
                }
                directive.clear();
            }
            (TokenKind::Operator, ":") => {
                pending = None;
                directive.clear();
            }
            _ => {}
        }
    }
    zone.all()
}

/// [`walk`] in a source of KickAss or KernalKompiler.
fn walk_kickass(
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
            let any_case = self.files[file].any_case;
            let defined = self.files[file].get(full).is_some();
            if let Some(found) = self.defined_in(file, full) {
                return Some(found);
            }
            let symbol = match self.symbols.value_of(full) {
                None if any_case => self.symbols.value_of_any_case(full),
                found => found,
            };
            if let Some(addr) = symbol {
                let same = |l: &String| l == full || any_case && l.eq_ignore_ascii_case(full);
                return Some(Named {
                    value: addr.into(),
                    is_label: self.symbols.labels_at(addr).iter().any(same),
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
                if self.files[other].get(full).is_none() {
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
        let d = source.get(full)?;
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
            if open == '[' && self.files[file].lists {
                continue;
            }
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

    fn source(text: &str) -> Source {
        Source::new(Language::KickAss, &Language::KickAss.tokenize(text), text)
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
        let scope = scope_at(Language::KickAss, &tokens, text, text.len());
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
        let found = places(Language::KickAss, &tokens, text);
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

    #[test]
    fn names_of_a_64tass_source() {
        let text = "SCREEN = $0400 ; screen\nLINE = SCREEN + 40*(2+1)\nLIST = [1]\n\
                    start   lda #0\n_loop:  bne _loop\nwait    .macro\nin      nop\n        .endm\n\
                    vic     .namespace\nborder = $d020\n        .endn\n\
                    \x20       .if true\nsub     .proc\n_loop   rts\n        .pend\n        .fi\n\
                    count   := 3\n        .for i := 0, i < 2, i += 1\n        .next\n\
                    fn      .function a\n        .endf a\n        .block\ninner = 1\n        .bend\n\
                    two\n_loop   nop\n";
        let tokens = Language::Tass.tokenize(text);
        let found: Vec<(String, NameKind)> = names(Language::Tass, &tokens, text)
            .into_iter()
            .map(|n| (full_name(&n.scope, &n.name), n.kind))
            .collect();
        let block = text.find(".block").unwrap();
        let inner = format!("{{{block}}}.inner");
        use NameKind::*;
        let expected = [
            ("SCREEN", Constant),
            ("LINE", Constant),
            ("LIST", Constant),
            ("start", Label),
            ("start._loop", Label),
            ("wait", Macro),
            ("wait.in", Label),
            ("vic", Namespace),
            ("vic.border", Constant),
            ("sub", Label),
            ("sub._loop", Label),
            ("count", Variable),
            ("i", Variable),
            ("fn", Function),
            (inner.as_str(), Constant),
            ("two", Label),
            ("two._loop", Label),
        ];
        let expected = expected.map(|(n, k)| (n.to_owned(), k));
        assert_eq!(found, expected);

        let source = Source::new(Language::Tass, &tokens, text);
        let symbols = SymbolTable::new([("start", 0x0810, true), ("start._loop", 0x0812, true)]);
        let at = |name: &str, place: &str| {
            let byte = text.find(place).unwrap();
            let scope = scope_at(Language::Tass, &tokens, text, byte);
            resolve(name, &scope, &source, &[], &symbols).map(|n| (n.value, n.is_label))
        };
        assert_eq!(at("LINE", "two"), Some((0x400 + 120, false)));
        assert_eq!(at("line", "two"), Some((0x400 + 120, false)), "any case");
        assert_eq!(at("START", "two"), Some((0x810, true)));
        assert_eq!(at("LIST", "two"), None);
        assert_eq!(at("_loop", "_loop\n"), Some((0x812, true)));
        assert_eq!(at("vic.border", "two"), Some((0xd020, false)));
        assert_eq!(at("border", "two"), None);
    }

    #[test]
    fn names_of_an_acme_source() {
        let text = "SCREEN = $0400 ; screen\nLINE = SCREEN + 40*(2+1) : nop\n!addr BORDER = $d020\n\
                    start\tlda #0\n.loop\tbne .loop\n@a\tbne @a\nnext: bne @a\n@a\trts\n\
                    !macro fill .n, ~.to {\n.loop\tdex\nin\n}\n!zone draw {\n.loop\trts\n}\n\
                    !zone last\n!for i, 0, 3 {\n.loop\tinx\n}\n!set n = 1\nLIST = [1]\n";
        let tokens = Language::Acme.tokenize(text);
        let at = |place: &str| text.find(place).unwrap();
        let found: Vec<(String, NameKind)> = names(Language::Acme, &tokens, text)
            .into_iter()
            .map(|n| (full_name(&n.scope, &n.name), n.kind))
            .collect();
        let local = |start: usize, name: &str| format!("{{{start}}}.{name}");
        let (start, next) = (at("start"), at("next"));
        let (fill, draw, last) = (at("!macro"), at("!zone draw"), at("!zone last"));
        use NameKind::*;
        let expected = [
            ("SCREEN".to_owned(), Constant),
            ("LINE".to_owned(), Constant),
            ("BORDER".to_owned(), Label),
            ("start".to_owned(), Label),
            (local(0, ".loop"), Label),
            (local(0, &format!("{{{start}}}.@a")), Label),
            ("next".to_owned(), Label),
            (local(0, &format!("{{{next}}}.@a")), Label),
            ("fill".to_owned(), Macro),
            (local(fill, ".n"), Variable),
            (local(fill, ".to"), Variable),
            (local(fill, ".loop"), Label),
            ("in".to_owned(), Label),
            (local(draw, ".loop"), Label),
            ("i".to_owned(), Variable),
            (local(last, ".loop"), Label),
            ("n".to_owned(), Variable),
            ("LIST".to_owned(), Constant),
        ];
        assert_eq!(found, expected);

        let source = Source::new(Language::Acme, &tokens, text);
        let symbols = SymbolTable::new([("start", 0x0810, true)]);
        let value = |name: &str| {
            let named = resolve(name, &[], &source, &[], &symbols);
            named.map(|n| (n.value, n.is_label))
        };
        assert_eq!(value("LINE"), Some((0x400 + 120, false)));
        assert_eq!(value("line"), None);
        assert_eq!(value("BORDER"), Some((0xd020, true)));
        assert_eq!(value("start"), Some((0x810, true)));
        assert_eq!(value("LIST"), None);
        // After a block, the zone around it.
        let scope = scope_at(Language::Acme, &tokens, text, last);
        assert_eq!(scope[0], "{0}");
    }
}
