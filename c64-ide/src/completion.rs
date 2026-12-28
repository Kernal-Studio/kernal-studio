//! Words suggested in the code editor (decision 0052): what can be written
//! at the cursor ([`find`]), and the list shown under it ([`Completion`]).

use std::ops::Range;

use c64_i18n::tr;
use egui::{Event, Key, Ui, vec2};

use crate::help_topic::HoverData;
use crate::highlight::{Language, Token, TokenKind, acme, basic, kickass, tass};
use crate::source_symbols::{Name, NameKind, scope_at};

/// Letters typed before the list opens by itself.
const MIN_LETTERS: usize = 2;
/// Letters from which a name is also found by its middle.
const MIN_INSIDE: usize = 3;
/// Rows of the list seen at once.
const ROWS: usize = 10;
/// Characters of the explanation of a word.
const MAX_DETAIL: usize = 48;

/// A word that can be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    /// As shown: with the dot of a directive.
    pub label: String,
    /// What replaces the word being typed.
    pub text: String,
    pub detail: String,
    /// Among equals, the lowest first.
    group: u8,
}

/// What can be written at a place of a text.
#[derive(Debug, PartialEq, Eq)]
pub struct Found {
    /// Word being typed, in bytes, without the dot of a directive.
    pub range: Range<usize>,
    /// Never empty.
    pub proposals: Vec<Proposal>,
}

/// Names of another file of the project.
pub struct OtherFile<'a> {
    pub file: &'a str,
    pub names: &'a [Name],
}

/// A text, and what is known around it.
pub struct Place<'a> {
    pub language: Language,
    /// The project is built with KernalKompiler, which knows fewer words.
    pub builtin: bool,
    pub tokens: &'a [Token],
    pub text: &'a str,
    /// Cursor.
    pub byte: usize,
    pub others: &'a [OtherFile<'a>],
    pub hover: &'a HoverData,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Start of the word that ends at `end`.
fn word_start(text: &str, end: usize) -> usize {
    text[..end]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(end, |(at, _)| at)
}

/// Words that fit at the cursor, best first. `asked`: the user wants the
/// list, whatever is typed.
pub fn find(place: &Place, asked: bool) -> Option<Found> {
    if place.language == Language::Plain || in_text(place) {
        return None;
    }
    let (text, byte) = (place.text, place.byte);
    let after = text[byte..].find(|c| !is_word(c));
    let end = byte + after.unwrap_or(text.len() - byte);
    // Inside a word: it is being read or corrected.
    if end > byte && !asked {
        return None;
    }
    let (start, words, least) = match place.language {
        Language::KickAss => assembly(place)?,
        Language::Tass => tass_words(place)?,
        Language::Acme => acme_words(place)?,
        _ => basic_words(place),
    };
    let typed = &text[start..byte];
    if !asked && typed.chars().count() < least {
        return None;
    }
    let mut kept: Vec<(u8, Proposal)> = Vec::new();
    for word in words {
        if word.text == typed {
            // A whole instruction or keyword: nothing to add.
            if !asked && word.group == GROUP_WORD {
                return None;
            }
            continue;
        }
        if let Some(rank) = rank(&word, typed) {
            kept.push((rank, word));
        }
    }
    kept.sort_by_cached_key(|(rank, w)| (*rank, w.group, w.text.to_lowercase()));
    kept.dedup_by(|a, b| a.1.text == b.1.text);
    let proposals: Vec<Proposal> = kept.into_iter().map(|(_, p)| p).collect();
    (!proposals.is_empty()).then_some(Found {
        range: start..end,
        proposals,
    })
}

/// Instructions and BASIC keywords: complete once typed.
const GROUP_WORD: u8 = 0;
const GROUP_NAME: u8 = 1;
const GROUP_RARE: u8 = 2;

/// How well `word` matches what is typed; `None`: not at all.
fn rank(word: &Proposal, typed: &str) -> Option<u8> {
    if word.text.starts_with(typed) {
        return Some(0);
    }
    let (lower, typed) = (word.text.to_lowercase(), typed.to_lowercase());
    if lower.starts_with(&typed) {
        Some(1)
    } else {
        let inside = word.group == GROUP_NAME && typed.chars().count() >= MIN_INSIDE;
        (inside && lower.contains(&typed)).then_some(2)
    }
}

/// Is the cursor in a comment or a string?
fn in_text(place: &Place) -> bool {
    let byte = place.byte;
    place
        .tokens
        .iter()
        .take_while(|t| t.range.start < byte)
        .any(|t| {
            let word = &place.text[t.range.clone()];
            let closed = match t.kind {
                // The block of a `.comment`.
                TokenKind::Comment if place.language == Language::Tass => {
                    let word = word.to_ascii_lowercase();
                    word.starts_with('.')
                        && (word.ends_with(".endc") || word.ends_with(".endcomment"))
                }
                TokenKind::Comment => {
                    word.starts_with("/*") && word.len() > 3 && word.ends_with("*/")
                }
                TokenKind::String if place.language != Language::KickAss => {
                    let quoted = word.trim_start_matches(|c: char| c.is_ascii_alphabetic());
                    quoted.len() > 1 && quoted.ends_with(&quoted[..1])
                }
                TokenKind::String => {
                    let quoted = word.trim_start_matches('@');
                    quoted.len() > 1 && quoted.ends_with('"')
                }
                _ => return false,
            };
            byte < t.range.end || (byte == t.range.end && !closed)
        })
}

fn word(text: &str, detail: String, group: u8) -> Proposal {
    Proposal {
        label: text.to_owned(),
        text: text.to_owned(),
        detail,
        group,
    }
}

/// Start of the word, the words, letters needed.
type Words = (usize, Vec<Proposal>, usize);

/// Keywords and functions of BASIC. They are recognized without spaces, so
/// the word may start in the middle of the letters (`THENPRI`).
fn basic_words(place: &Place) -> Words {
    let text = place.text;
    let run = word_start(text, place.byte);
    let run = run
        + text[run..place.byte]
            .rfind(|c: char| !c.is_ascii_alphabetic())
            .map_or(0, |at| at + 1);
    let all: Vec<&str> = basic::all_words(place.language).collect();
    let starts = |at: usize| {
        let typed = &text[at..place.byte];
        all.iter().any(|w| {
            w.len() > typed.len()
                && w.as_bytes()[..typed.len()].eq_ignore_ascii_case(typed.as_bytes())
        })
    };
    let tokens = place
        .tokens
        .iter()
        .flat_map(|t| [t.range.start, t.range.end]);
    let start = std::iter::once(run)
        .chain(tokens.filter(|at| (run + 1..place.byte).contains(at)))
        .find(|at| starts(*at))
        .unwrap_or(run);
    // Typed in lower case: answered in lower case.
    let lower = text[start..place.byte].starts_with(|c: char| c.is_ascii_lowercase());
    let words = all.iter().map(|w| {
        let w = if lower {
            w.to_lowercase()
        } else {
            (*w).to_owned()
        };
        word(&w, String::new(), GROUP_WORD)
    });
    (start, words.collect(), MIN_LETTERS)
}

/// Where the cursor is in a line of assembly.
#[derive(Debug, PartialEq, Eq)]
enum Spot {
    /// An instruction, a macro…
    Statement,
    /// A value.
    Operand,
    /// After `.import`.
    ImportKind,
    /// A new name, or the rest of a preprocessor line: nothing to suggest.
    Nothing,
}

fn spot(place: &Place, line_start: usize, word: usize) -> Spot {
    let text = place.text;
    let mut at = line_start;
    let mut spot = Spot::Statement;
    // Until this sign, names are being defined.
    let mut defining: Option<&str> = None;
    let mut parentheses = 0;
    let blank = |r: Range<usize>| text.get(r).is_none_or(|s| s.trim().is_empty());
    let first = place.tokens.partition_point(|t| t.range.end <= line_start);
    for t in place.tokens[first..]
        .iter()
        .take_while(|t| t.range.end <= word)
    {
        if !blank(at..t.range.start) {
            spot = Spot::Operand;
        }
        at = t.range.end;
        let sign = &text[t.range.clone()];
        if defining == Some(sign) {
            defining = None;
        }
        spot = match (t.kind, sign) {
            (TokenKind::Comment, _) => continue,
            (TokenKind::Label | TokenKind::MultiLabel, _) if spot == Spot::Statement => continue,
            (TokenKind::Preprocessor, _) => return Spot::Nothing,
            (TokenKind::Directive, ".import") => Spot::ImportKind,
            (TokenKind::Directive, _) => {
                defining = match sign {
                    ".macro" | ".function" | ".pseudocommand" | ".namespace" | ".filenamespace"
                    | ".segmentdef" => Some("{"),
                    ".const" | ".label" | ".var" | ".enum" | ".struct" => Some("="),
                    _ => None,
                };
                Spot::Operand
            }
            // `.for (var i = 0…`
            (TokenKind::Keyword, "var" | "const" | "label") => {
                defining = Some("=");
                Spot::Operand
            }
            (TokenKind::Operator, "(") => {
                parentheses += 1;
                Spot::Operand
            }
            (TokenKind::Operator, ")") => {
                parentheses -= 1;
                Spot::Operand
            }
            (TokenKind::Operator, "{" | "}") => Spot::Statement,
            (TokenKind::Operator, ";") if parentheses <= 0 => Spot::Statement,
            // `:name` calls a macro.
            (TokenKind::Operator, ":") if spot == Spot::Statement => Spot::Statement,
            _ => Spot::Operand,
        };
    }
    if defining.is_some() {
        Spot::Nothing
    } else if blank(at..word) {
        spot
    } else {
        Spot::Operand
    }
}

fn assembly(place: &Place) -> Option<Words> {
    let (text, byte) = (place.text, place.byte);
    let start = word_start(text, byte);
    let line_start = text[..start].rfind('\n').map_or(0, |at| at + 1);
    let before = &text[line_start..start];
    let mut words = Vec::new();
    // A number, `$ff`, `!name`: not a word.
    if text[start..byte].starts_with(|c: char| c.is_ascii_digit())
        || before.ends_with(['$', '%', '!', '\''])
    {
        return None;
    }
    if before.trim_start() == "#" {
        words.extend(kickass::PREPROCESSOR.iter().map(|w| Proposal {
            label: format!("#{w}"),
            ..word(w, String::new(), GROUP_NAME)
        }));
        return Some((start, words, 0));
    }
    if let Some(owner) = before.strip_suffix('.') {
        if owner.ends_with([')', ']']) {
            return None;
        }
        let owner_end = line_start + owner.len();
        let from = text[..owner_end]
            .char_indices()
            .rev()
            .take_while(|(_, c)| is_word(*c) || *c == '.')
            .last()
            .map_or(owner_end, |(at, _)| at);
        let path = &text[from..owner_end];
        if path.is_empty() {
            if spot(place, line_start, start - 1) == Spot::Nothing {
                return None;
            }
            let all = if place.builtin {
                c64_toolchain::builtin::DIRECTIVES
            } else {
                kickass::DIRECTIVES
            };
            words.extend(all.iter().map(|w| Proposal {
                label: format!(".{w}"),
                ..word(
                    w,
                    detail(place.hover.title(place.language, w, true)),
                    GROUP_NAME,
                )
            }));
        } else {
            add_names(place, from, Some(path), &mut words, |_| true);
        }
        return Some((start, words, 0));
    }
    match spot(place, line_start, start) {
        Spot::Nothing => return None,
        Spot::ImportKind => {
            let all: &[&str] = if place.builtin {
                &["binary"]
            } else {
                kickass::IMPORT_KINDS
            };
            words.extend(all.iter().map(|w| word(w, String::new(), GROUP_WORD)));
        }
        Spot::Statement => {
            let mut add = |list: &[&str], group| {
                for w in list {
                    words.push(word(
                        w,
                        detail(place.hover.title(place.language, w, false)),
                        group,
                    ));
                }
            };
            add(kickass::MNEMONICS, GROUP_WORD);
            if crate::help_topic::other_cpu_at(place.tokens, text, byte) {
                add(kickass::OTHER_CPU_MNEMONICS, GROUP_WORD);
            } else {
                add(kickass::ILLEGAL_MNEMONICS, GROUP_RARE);
            }
            add_names(place, start, None, &mut words, |k| {
                matches!(
                    k,
                    NameKind::Macro | NameKind::PseudoCommand | NameKind::Namespace
                )
            });
        }
        Spot::Operand => {
            add_names(place, start, None, &mut words, |k| {
                !matches!(k, NameKind::Macro | NameKind::PseudoCommand)
            });
            if !place.builtin {
                let of_kickass = |list: &[&str], what: &str| -> Vec<Proposal> {
                    let new = |w: &&str| word(w, what.to_owned(), GROUP_RARE);
                    list.iter().map(new).collect()
                };
                words.extend(of_kickass(kickass::FUNCTIONS, tr!("function")));
                words.extend(of_kickass(kickass::CONSTANTS, tr!("constant")));
            }
        }
    }
    Some((start, words, MIN_LETTERS))
}

/// Where the word that starts at `word` is in a line of a 64tass source.
fn tass_spot(place: &Place, line_start: usize, word: usize) -> Spot {
    let text = place.text;
    // At the start of a line, a new label.
    if word == line_start {
        return Spot::Nothing;
    }
    let mut spot = Spot::Statement;
    let mut at = line_start;
    let blank = |r: Range<usize>| text.get(r).is_none_or(|s| s.trim().is_empty());
    let first = place.tokens.partition_point(|t| t.range.end <= line_start);
    let before = place.tokens[first..].iter();
    for t in before.take_while(|t| t.range.end <= word) {
        if !blank(at..t.range.start) {
            spot = Spot::Operand;
        }
        at = t.range.end;
        let sign = &text[t.range.clone()];
        spot = match t.kind {
            // The end of a `.comment` block.
            TokenKind::Comment => return Spot::Nothing,
            TokenKind::Label | TokenKind::MultiLabel if spot == Spot::Statement => continue,
            TokenKind::Operator if sign == ":" && spot == Spot::Statement => continue,
            TokenKind::Directive => {
                // The names of the parameters.
                let new = [".macro", ".segment", ".function", ".sfunction"];
                if new.iter().any(|d| sign.eq_ignore_ascii_case(d)) {
                    return Spot::Nothing;
                }
                Spot::Operand
            }
            _ => Spot::Operand,
        };
    }
    if blank(at..word) { spot } else { Spot::Operand }
}

/// [`assembly`] in a 64tass source.
fn tass_words(place: &Place) -> Option<Words> {
    let (text, byte) = (place.text, place.byte);
    let start = word_start(text, byte);
    let line_start = text[..start].rfind('\n').map_or(0, |at| at + 1);
    let before = &text[line_start..start];
    let mut words = Vec::new();
    // A number, `$ff`, the parameter `\name`: not a word.
    if text[start..byte].starts_with(|c: char| c.is_ascii_digit())
        || before.ends_with(['$', '%', '\\'])
    {
        return None;
    }
    let is_macro = |k| matches!(k, NameKind::Macro);
    // `#name` calls a macro.
    if before.ends_with('#') {
        let at = start - 1;
        let first = blank_or_label(place, line_start, at);
        if first {
            add_names(place, start, None, &mut words, is_macro);
            return Some((start, words, 0));
        }
    }
    if let Some(owner) = before.strip_suffix('.') {
        if owner.ends_with([')', ']']) {
            return None;
        }
        let owner_end = line_start + owner.len();
        let from = text[..owner_end]
            .char_indices()
            .rev()
            .take_while(|(_, c)| is_word(*c) || *c == '.')
            .last()
            .map_or(owner_end, |(at, _)| at);
        let path = &text[from..owner_end];
        if path.is_empty() {
            words.extend(tass::DIRECTIVES.iter().map(|w| {
                let title = place.hover.title(place.language, &format!(".{w}"), true);
                Proposal {
                    label: format!(".{w}"),
                    ..word(w, detail(title), GROUP_NAME)
                }
            }));
        } else {
            add_names(place, from, Some(path), &mut words, |_| true);
        }
        return Some((start, words, 0));
    }
    match tass_spot(place, line_start, start) {
        Spot::Nothing | Spot::ImportKind => return None,
        Spot::Statement => {
            let other_cpu = crate::help_topic::other_cpu_at(place.tokens, text, byte);
            let (more, group) = if other_cpu {
                (kickass::OTHER_CPU_MNEMONICS, GROUP_WORD)
            } else {
                (kickass::ILLEGAL_MNEMONICS, GROUP_RARE)
            };
            for (list, group) in [(kickass::MNEMONICS, GROUP_WORD), (more, group)] {
                words.extend(list.iter().map(|w| {
                    let title = place.hover.title(place.language, w, false);
                    word(w, detail(title), group)
                }));
            }
            add_names(place, start, None, &mut words, |k| {
                is_macro(k) || k == NameKind::Namespace
            });
        }
        Spot::Operand => {
            add_names(place, start, None, &mut words, |k| !is_macro(k));
            for (list, what) in [
                (tass::FUNCTIONS, tr!("function")),
                (tass::CONSTANTS, tr!("constant")),
            ] {
                let new = |w: &&str| word(w, what.to_owned(), GROUP_RARE);
                words.extend(list.iter().map(new));
            }
        }
    }
    Some((start, words, MIN_LETTERS))
}

/// Where the word that starts at `word` is in a line of an ACME source.
fn acme_spot(place: &Place, line_start: usize, word: usize) -> Spot {
    let text = place.text;
    let mut spot = Spot::Statement;
    let mut at = line_start;
    let mut directive = String::new();
    let blank = |r: Range<usize>| text.get(r).is_none_or(|s| s.trim().is_empty());
    let first = place.tokens.partition_point(|t| t.range.end <= line_start);
    let before = place.tokens[first..].iter();
    for t in before.take_while(|t| t.range.end <= word) {
        if !blank(at..t.range.start) && spot == Spot::Statement {
            spot = Spot::Operand;
        }
        at = t.range.end;
        let sign = &text[t.range.clone()];
        spot = match t.kind {
            TokenKind::Comment => return Spot::Nothing,
            TokenKind::Operator if ["{", "}", ":"].contains(&sign) => Spot::Statement,
            TokenKind::Operator if sign == "=" => Spot::Operand,
            TokenKind::Directive => {
                directive = sign.to_ascii_lowercase();
                match directive.as_str() {
                    // A new name, or that of a processor.
                    "!macro" | "!zone" | "!zn" | "!subzone" | "!sz" | "!set" | "!addr"
                    | "!address" | "!for" | "!cpu" => Spot::Nothing,
                    _ => Spot::Operand,
                }
            }
            // The bounds of a loop.
            TokenKind::Operator | TokenKind::Keyword if directive == "!for" => Spot::Operand,
            _ if spot == Spot::Nothing => continue,
            TokenKind::Label | TokenKind::MultiLabel if spot == Spot::Statement => continue,
            _ => Spot::Operand,
        };
    }
    match spot {
        Spot::Statement if !blank(at..word) => Spot::Operand,
        spot => spot,
    }
}

/// [`assembly`] in an ACME source.
fn acme_words(place: &Place) -> Option<Words> {
    let (text, byte) = (place.text, place.byte);
    let start = word_start(text, byte);
    let line_start = text[..start].rfind('\n').map_or(0, |at| at + 1);
    let before = &text[line_start..start];
    let mut words = Vec::new();
    if before.ends_with('!') {
        if acme_spot(place, line_start, start - 1) != Spot::Statement {
            return None;
        }
        words.extend(acme::DIRECTIVES.iter().map(|w| {
            let title = place.hover.title(place.language, &format!("!{w}"), true);
            Proposal {
                label: format!("!{w}"),
                ..word(w, detail(title), GROUP_NAME)
            }
        }));
        return Some((start, words, 0));
    }
    // A number: not a word.
    if text[start..byte].starts_with(|c: char| c.is_ascii_digit()) || before.ends_with(['$', '%']) {
        return None;
    }
    // A local name is known with its sign.
    let local = before.ends_with(['.', '@']);
    let start = start - usize::from(local);
    let least = if local { 0 } else { MIN_LETTERS };
    let is_macro = |k| matches!(k, NameKind::Macro);
    // `+name` calls a macro.
    if text[line_start..start].ends_with('+')
        && acme_spot(place, line_start, start - 1) == Spot::Statement
    {
        add_names(place, start, None, &mut words, is_macro);
        return Some((start, words, 0));
    }
    match acme_spot(place, line_start, start) {
        Spot::Nothing | Spot::ImportKind => return None,
        // A new label.
        Spot::Statement if local || start == line_start => return None,
        Spot::Statement => {
            let other_cpu = crate::help_topic::other_cpu_at(place.tokens, text, byte);
            let (more, group) = if other_cpu {
                (acme::OTHER_CPU_MNEMONICS, GROUP_WORD)
            } else {
                (acme::ILLEGAL_MNEMONICS, GROUP_RARE)
            };
            for (list, group) in [(kickass::MNEMONICS, GROUP_WORD), (more, group)] {
                words.extend(list.iter().map(|w| {
                    let title = place.hover.title(place.language, w, false);
                    word(w, detail(title), group)
                }));
            }
        }
        Spot::Operand => {
            add_names(place, start, None, &mut words, |k| !is_macro(k));
            let new = |w: &&str| word(w, tr!("function").to_owned(), GROUP_RARE);
            words.extend(acme::FUNCTIONS.iter().map(new));
        }
    }
    Some((start, words, least))
}

/// Is `at` where a statement starts, after a label at most?
fn blank_or_label(place: &Place, line_start: usize, at: usize) -> bool {
    at == line_start || tass_spot(place, line_start, at) == Spot::Statement
}

/// Explanation of a word, on one short line.
fn detail(text: Option<&str>) -> String {
    let text = text.unwrap_or("").lines().next().unwrap_or("");
    let text = text.replace('`', "");
    if text.chars().count() <= MAX_DETAIL {
        return text;
    }
    let cut: String = text.chars().take(MAX_DETAIL - 1).collect();
    format!("{}…", cut.trim_end())
}

/// Adds the names that can be used at `at`: those of the open scopes, or of
/// the scope `path` seen from there.
fn add_names(
    place: &Place,
    at: usize,
    path: Option<&str>,
    out: &mut Vec<Proposal>,
    wanted: impl Fn(NameKind) -> bool,
) {
    let scope = scope_at(place.language, place.tokens, place.text, at);
    let path: Vec<&str> = path.map_or(Vec::new(), |p| p.split('.').collect());
    let own = crate::source_symbols::names(place.language, place.tokens, place.text);
    let files = std::iter::once((None, own.as_slice()))
        .chain(place.others.iter().map(|o| (Some(o.file), o.names)));
    // The innermost scope that has the name is the one meant.
    let mut found: Vec<(usize, Proposal)> = Vec::new();
    for (file, names) in files {
        for n in names.iter().filter(|n| wanted(n.kind)) {
            let Some(depth) = n.scope.len().checked_sub(path.len()) else {
                continue;
            };
            let (outer, inner) = n.scope.split_at(depth);
            if inner != path || !scope.starts_with(outer) {
                continue;
            }
            // `{n}` is a place in its own file.
            if file.is_some() && n.scope.iter().any(|s| s.starts_with('{')) {
                continue;
            }
            let mut text = match &n.value {
                Some(value) => format!("= {value}"),
                None => kind_text(n.kind).to_owned(),
            };
            if let Some(file) = file {
                text = format!("{text}  ({file})");
            }
            found.push((depth, word(&n.name, detail(Some(&text)), GROUP_NAME)));
        }
    }
    found.sort_by_key(|(depth, _)| std::cmp::Reverse(*depth));
    let mut seen = std::collections::HashSet::new();
    out.extend(
        found
            .into_iter()
            .map(|(_, p)| p)
            .filter(|p| seen.insert(p.text.clone())),
    );
}

fn kind_text(kind: NameKind) -> &'static str {
    match kind {
        NameKind::Label => tr!("label"),
        NameKind::Constant => tr!("constant"),
        NameKind::Variable => tr!("variable"),
        NameKind::Macro => tr!("macro"),
        NameKind::Function => tr!("function"),
        NameKind::PseudoCommand => tr!("pseudocommand"),
        NameKind::Namespace => tr!("namespace"),
    }
}

/// The list shown.
struct Open {
    /// Text editor it belongs to.
    editor: egui::Id,
    found: Found,
    /// Word and cursor it was made for.
    typed: String,
    cursor: usize,
    /// Nothing at first: Enter and Tab keep their meaning.
    selected: Option<usize>,
    /// The selection changed: to scroll to.
    moved: bool,
    clicked: Option<usize>,
}

/// List of words under the cursor of the editor that has the focus.
pub struct Completion {
    /// Opens while typing; otherwise only when asked.
    pub automatic: bool,
    open: Option<Open>,
    asked: bool,
}

impl Default for Completion {
    fn default() -> Self {
        Self {
            automatic: true,
            open: None,
            asked: false,
        }
    }
}

/// What to do after the keys.
#[derive(Debug, PartialEq, Eq)]
pub enum Done {
    Nothing,
    /// Escape closed the list: egui took the focus of the editor away.
    Closed,
    /// This word replaces these bytes.
    Insert(Range<usize>, String),
}

impl Completion {
    /// Shows the list at the next frame, whatever is typed.
    pub fn ask(&mut self) {
        self.asked = true;
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Takes the keys of the list, before the editor `id` sees them. Those
    /// typed after something else in the same frame are for the editor.
    pub fn keys(&mut self, ctx: &egui::Context, id: egui::Id, text: &str) -> Done {
        let Some(open) = &mut self.open else {
            return Done::Nothing;
        };
        if open.editor != id
            || text
                .get(open.found.range.clone())
                .is_none_or(|t| !t.starts_with(&open.typed))
        {
            self.open = None;
            return Done::Nothing;
        }
        let last = open.found.proposals.len() - 1;
        let mut chosen = open.clicked.take();
        let mut closed = false;
        let mut selected = open.selected;
        ctx.input_mut(|input| {
            let mut mine = chosen.is_none();
            input.events.retain(|event| {
                if !mine {
                    return true;
                }
                match event {
                    Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => {
                        let taken = modifiers.is_none()
                            && match (key, selected) {
                                (Key::ArrowDown, _) => {
                                    selected = Some(selected.map_or(0, |n| (n + 1).min(last)));
                                    true
                                }
                                (Key::ArrowUp, Some(n)) => {
                                    selected = n.checked_sub(1);
                                    true
                                }
                                (Key::PageDown, Some(n)) => {
                                    selected = Some((n + ROWS).min(last));
                                    true
                                }
                                (Key::PageUp, Some(n)) => {
                                    selected = Some(n.saturating_sub(ROWS));
                                    true
                                }
                                (Key::Enter | Key::Tab, Some(n)) => {
                                    chosen = Some(n);
                                    mine = false;
                                    true
                                }
                                (Key::Escape, _) => {
                                    closed = true;
                                    mine = false;
                                    true
                                }
                                _ => false,
                            };
                        mine &= taken;
                        !taken
                    }
                    Event::Text(_) | Event::Paste(_) | Event::Cut | Event::Ime(_) => {
                        mine = false;
                        true
                    }
                    _ => true,
                }
            });
        });
        open.moved |= selected != open.selected;
        open.selected = selected;
        if let Some(n) = chosen {
            let done = Done::Insert(
                open.found.range.clone(),
                open.found.proposals[n].text.clone(),
            );
            self.open = None;
            return done;
        }
        if closed {
            self.open = None;
            return Done::Closed;
        }
        Done::Nothing
    }

    /// Does the list have to be made again? `cursor`: byte in the text, if
    /// the editor `id` has the focus and nothing is selected; `typed`: a
    /// character of a word was just typed.
    pub fn wants(&mut self, id: egui::Id, text: &str, cursor: Option<usize>, typed: bool) -> bool {
        let clicked = self.open.as_ref().is_some_and(|o| o.clicked.is_some());
        let Some(cursor) = cursor else {
            // A click on the list takes the focus away.
            if !clicked {
                self.open = None;
            }
            self.asked = false;
            return false;
        };
        if self.asked || (typed && self.automatic) {
            return true;
        }
        let Some(open) = &self.open else {
            return false;
        };
        let start = open.found.range.start;
        if open.editor == id && text.get(start..cursor) == Some(open.typed.as_str()) {
            return false;
        }
        // Backspace in the word shortens it; anywhere else, the list closes.
        let same = open.editor == id
            && text
                .get(start..cursor)
                .is_some_and(|t| !t.is_empty() && open.typed.starts_with(t));
        if !same {
            self.open = None;
        }
        same
    }

    pub fn asked(&self) -> bool {
        self.asked
    }

    /// Shows what was found, or nothing.
    pub fn set(&mut self, id: egui::Id, text: &str, cursor: usize, found: Option<Found>) {
        let asked = std::mem::take(&mut self.asked);
        self.open = found.map(|found| Open {
            editor: id,
            typed: text[found.range.start..cursor].to_owned(),
            cursor,
            found,
            selected: asked.then_some(0),
            moved: true,
            clicked: None,
        });
    }

    /// Word the list is under (bytes).
    pub fn word(&self, id: egui::Id) -> Option<Range<usize>> {
        let open = self.open.as_ref().filter(|o| o.editor == id)?;
        Some(open.found.range.start..open.cursor)
    }

    /// Draws the list under `word`, or above it near the bottom of the window.
    pub fn show(&mut self, ctx: &egui::Context, word: egui::Rect, font: &egui::FontId) {
        let Some(open) = &mut self.open else {
            return;
        };
        let row = font.size.max(12.0) * 1.5;
        let shown = open.found.proposals.len().min(ROWS) as f32;
        let height = shown * row + 14.0;
        let above = word.bottom() + height > ctx.content_rect().bottom()
            && word.top() - height > ctx.content_rect().top();
        let (pivot, pos) = if above {
            (egui::Align2::LEFT_BOTTOM, word.left_top() - vec2(11.0, 2.0))
        } else {
            (
                egui::Align2::LEFT_TOP,
                word.left_bottom() + vec2(-11.0, 2.0),
            )
        };
        egui::Area::new(egui::Id::unique("completion"))
            .order(egui::Order::Foreground)
            .pivot(pivot)
            .fixed_pos(pos)
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(4)
                    .show(ui, |ui| open.rows(ui, font, row));
            });
    }
}

impl Open {
    fn rows(&mut self, ui: &mut Ui, font: &egui::FontId, height: f32) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let detail_font = egui::FontId::proportional((font.size * 0.85).max(10.0));
        let color = egui::Color32::PLACEHOLDER;
        let lines: Vec<_> = self
            .found
            .proposals
            .iter()
            .map(|p| {
                let painter = ui.painter();
                (
                    painter.layout_no_wrap(p.label.clone(), font.clone(), color),
                    painter.layout_no_wrap(p.detail.clone(), detail_font.clone(), color),
                )
            })
            .collect();
        let widest = lines
            .iter()
            .map(|(label, detail)| label.size().x + detail.size().x);
        let width = widest.fold(120.0, f32::max) + 40.0;
        egui::ScrollArea::vertical()
            .max_height(height * ROWS as f32)
            // Otherwise a list that grows keeps the height it had.
            .min_scrolled_height(height * self.found.proposals.len().min(ROWS) as f32)
            .auto_shrink(true)
            .show(ui, |ui| {
                for (n, (label, detail)) in lines.into_iter().enumerate() {
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(width, height), egui::Sense::click());
                    let selected = self.selected == Some(n);
                    if selected && self.moved {
                        ui.scroll_to_rect(rect, None);
                    }
                    let visuals = ui.visuals();
                    let (back, text, weak) = if selected {
                        let on = visuals.selection.stroke.color;
                        (visuals.selection.bg_fill, on, on.gamma_multiply(0.8))
                    } else {
                        let back = if response.hovered() {
                            visuals.widgets.hovered.weak_bg_fill
                        } else {
                            egui::Color32::TRANSPARENT
                        };
                        (back, visuals.text_color(), visuals.weak_text_color())
                    };
                    let painter = ui.painter();
                    painter.rect_filled(rect, 3.0, back);
                    let y = |size: f32| rect.center().y - size / 2.0;
                    let at = egui::pos2(rect.left() + 6.0, y(label.size().y));
                    painter.galley(at, label, text);
                    let at = egui::pos2(rect.right() - 6.0 - detail.size().x, y(detail.size().y));
                    painter.galley(at, detail, weak);
                    // On the press: the editor loses the focus with it.
                    if response.is_pointer_button_down_on() {
                        self.clicked = Some(n);
                    }
                }
            });
        self.moved = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source_symbols::names;

    /// Words suggested at `|` in `text`.
    fn at(
        language: Language,
        builtin: bool,
        text: &str,
        others: &[&str],
        asked: bool,
    ) -> Vec<String> {
        let byte = text.find('|').unwrap();
        let text = text.replacen('|', "", 1);
        let tokens = language.tokenize(&text);
        let names: Vec<Vec<Name>> = others
            .iter()
            .map(|t| names(language, &language.tokenize(t), t))
            .collect();
        let others: Vec<OtherFile> = names
            .iter()
            .map(|names| OtherFile {
                file: "hw.asm",
                names,
            })
            .collect();
        let place = Place {
            language,
            builtin,
            tokens: &tokens,
            text: &text,
            byte,
            others: &others,
            hover: &HoverData::default(),
        };
        find(&place, asked).map_or(Vec::new(), |f| {
            f.proposals.into_iter().map(|p| p.label).collect()
        })
    }

    fn asm(text: &str) -> Vec<String> {
        at(Language::KickAss, false, text, &[], false)
    }

    #[test]
    fn words_of_a_64tass_source() {
        let tass = |text: &str| at(Language::Tass, false, text, &[], false);
        assert_eq!(tass("  ld|"), ["lda", "ldx", "ldy", "lds"]);
        assert_eq!(tass("loop: in|"), ["inc", "inx", "iny", "ins"]);
        assert_eq!(tass("loop  in|"), ["inc", "inx", "iny", "ins"]);
        assert_eq!(
            tass(" .cpu \"65c02\"\n  st|"),
            ["sta", "stp", "stx", "sty", "stz"]
        );
        assert_eq!(tass("sub .pro|"), [".proc", ".proff", ".pron", ".endproc"]);
        assert_eq!(tass("  .INCL|"), [".include", ".binclude"]);
        assert!(tass("  .byte sin|").contains(&"sinh".to_owned()));
        let macros = "wait .macro\n .endm\nWIDTH = 40\nwide = 1\n";
        assert_eq!(tass(&format!("{macros} #|")), ["wait"]);
        assert_eq!(tass(&format!("{macros}x #w|")), ["wait"]);
        assert_eq!(tass(&format!("{macros} lda #wi|")), ["wide", "WIDTH"]);
        let local = "start nop\n_loop dex\n";
        assert_eq!(tass(&format!("{local} bne _l|")), ["_loop"]);
        assert_eq!(tass(&format!("{local}other nop\n bne start.|")), ["_loop"]);
        assert!(tass(&format!("{local}other nop\n bne _l|")).is_empty());
        for text in [
            "ld|",
            "  ; ld|",
            "  .comment\n ld|",
            "  .text 'ld|",
            "  .text \"ld|",
            "  lda $ad|",
            "m .macro in|",
            "m .macro\n lda #\\in|",
        ] {
            assert!(tass(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn words_of_an_acme_source() {
        let acme = |text: &str| at(Language::Acme, false, text, &[], false);
        assert_eq!(acme("  ld|"), ["lda", "ldx", "ldy"]);
        assert_eq!(acme("loop in|"), ["inc", "inx", "iny"]);
        assert_eq!(acme("!if x { nop : in|"), ["inc", "inx", "iny"]);
        assert_eq!(
            acme("!cpu 65c02\n  st|"),
            ["sta", "stp", "stx", "sty", "stz"]
        );
        assert_eq!(acme("!by|"), ["!by", "!byt", "!byte"][1..]);
        assert_eq!(acme("x !PSEU|"), ["!pseudopc"]);
        assert!(acme("  !byte si|").contains(&"sin".to_owned()));
        let macros = "!macro wait .n {\n lda #.n\n}\nWIDTH = 40\nwide = 1\n";
        assert_eq!(acme(&format!("{macros} +|")), ["wait"]);
        assert_eq!(acme(&format!("{macros}x +w|")), ["wait"]);
        assert_eq!(acme(&format!("{macros} lda #wi|")), ["wide", "WIDTH"]);
        assert_eq!(acme("!macro wait .number {\n lda #.|"), [".number"]);
        assert_eq!(acme("!for i, 0, wi| {\nwide = 1"), ["wide"]);
        let local = "start nop\n.loop dex\n@cheap dey\n";
        assert_eq!(acme(&format!("{local} bne .l|")), [".loop"]);
        assert_eq!(acme(&format!("{local} bne @|")), ["@cheap"]);
        assert!(acme(&format!("{local}other nop\n bne @|")).is_empty());
        assert!(acme(&format!("{local}!zone x\n bne .|")).is_empty());
        for text in [
            "ld|",
            "  ; ld|",
            "  // ld|",
            "  !text 'ld|",
            "  !text \"ld|",
            "  lda $ad|",
            "  lda #!by|",
            "wide = 1\n!macro wi|",
            "wide = 1\n!zone wi|",
            "wide = 1\n!set wi|",
        ] {
            assert!(acme(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn instructions_at_the_start_of_a_statement() {
        assert_eq!(asm("  ld|"), ["lda", "ldx", "ldy", "lds"]);
        assert_eq!(asm("loop: in|"), ["inc", "inx", "iny", "ins"]);
        assert_eq!(asm("  sei; cl|").len(), 4);
        assert_eq!(asm(".if (x) { st|"), ["sta", "stx", "sty"]);
        // One letter is too short, a whole instruction needs nothing.
        assert!(asm("  l|").is_empty());
        assert!(asm("  lda|").is_empty());
        assert!(asm("  lda ld|").is_empty());
        assert_eq!(
            asm(".cpu _65c02\n  st|"),
            ["sta", "stp", "stx", "sty", "stz"]
        );
    }

    #[test]
    fn nothing_in_comments_strings_numbers_and_new_names() {
        for text in [
            "// ld|",
            "/* ld|",
            "/* a\n ld|",
            ".text \"ld|",
            " lda $ad|",
            " lda #%10|",
            " lda #12|",
            "label: .const in|",
            ".macro cl|",
            ".macro clear(ad|",
            ".var sc|",
            ".namespace vi|",
            "#import \"in|",
            "#if DE|",
            ".for (var in|",
            " bne !lo|",
            " lda l|da",
        ] {
            assert_eq!(
                asm(&format!("lots: vic: inner:\n{text}")),
                [""; 0],
                "{text}"
            );
        }
        assert_eq!(asm("/* x */ ld|").len(), 4);
        assert_eq!(asm("inner: .const N = in|"), ["inner"]);
    }

    #[test]
    fn directives_and_preprocessor() {
        assert_eq!(asm(".by|"), [".byte"]);
        assert_eq!(asm("data: .wo|"), [".word"]);
        assert_eq!(asm("  #un|"), ["#undef"]);
        assert_eq!(asm("  #|").len(), kickass::PREPROCESSOR.len());
        assert_eq!(asm(".import b|"), [""; 0]);
        assert_eq!(asm(".import bi|"), ["binary"]);
        assert!(asm("  lda.z|").is_empty() && asm("  lda.|").is_empty());
        let builtin = |text| at(Language::KickAss, true, text, &[], false);
        assert_eq!(
            builtin(".|").len(),
            c64_toolchain::builtin::DIRECTIVES.len()
        );
        assert!(builtin(".mac|").is_empty());
        assert!(builtin(" lda #si|").is_empty());
        assert_eq!(asm(" lda #si|"), ["signum", "sin", "sinh"]);
    }

    #[test]
    fn names_of_the_project() {
        let text = "screen: .const Speed = 2\n.macro scroll() {}\n.namespace vic {\n\
                    .label border = $d020\n in: {\n deep: nop\n }\n}\n";
        let here = |end: &str, others: &[&str]| {
            at(
                Language::KickAss,
                false,
                &format!("{text}{end}"),
                others,
                false,
            )
        };
        assert_eq!(here(" sta sc|", &[]), ["screen", "ScaleMatrix"]);
        assert_eq!(here(" lda #sp|", &[]), ["Speed"]);
        assert_eq!(here(" scr|", &[]), ["scroll"]);
        assert_eq!(here(" jsr ree|", &[]), ["screen"]);
        assert_eq!(here(" sta vic.|", &[]), ["border", "in"]);
        assert_eq!(here(" sta vic.in.d|", &[]), ["deep"]);
        assert!(here(" sta bor|", &[]).is_empty());
        let hw = ".label bordure = 1\n.macro m() {\n.label borne = 1\n}\n.namespace vic {\n raster: nop\n}";
        assert_eq!(here(" sta bor|", &[hw]), ["bordure"]);
        assert_eq!(here(" sta vic.|", &[hw]), ["border", "in", "raster"]);
        assert_eq!(
            here(".namespace vic {\n sta bo|", &[hw]),
            ["border", "bordure"]
        );
    }

    #[test]
    fn basic_of_the_computer() {
        let v2 = |text| at(Language::Basic, false, text, &[], false);
        assert_eq!(v2("10 PRI|"), ["PRINT", "PRINT#"]);
        assert_eq!(v2("10 pri|"), ["print", "print#"]);
        assert_eq!(v2("10 IFA=1THENGOS|"), ["GOSUB"]);
        assert_eq!(v2("10 IFA=1THENPRI|"), ["PRINT", "PRINT#"]);
        assert_eq!(v2("10 STO|"), ["STOP"]);
        assert!(v2("10 PRINT|").is_empty());
        assert!(v2("10 PRINT\"GOS|").is_empty() && v2("10 REM GOS|").is_empty());
        assert!(v2("10 SPRI|").is_empty());
        let v7 = |text| at(Language::Basic7, false, text, &[], false);
        assert_eq!(v7("10 SPRI|"), ["SPRITE"]);
        assert_eq!(
            at(Language::Basic35, false, "10 RLU|", &[], false),
            ["RLUM"]
        );
    }

    #[test]
    fn asked_for() {
        let ask = |text| at(Language::KickAss, true, text, &[], true);
        assert!(ask("|").len() > 56);
        assert_eq!(ask("loop: jmp |"), ["loop"]);
        assert_eq!(ask("loop: jmp l|o"), ["loop"]);
        assert!(ask("// |").is_empty());
    }

    /// The list on the word `ld`, then these keys.
    fn press(events: Vec<Event>) -> (Done, Vec<Event>, bool) {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("text");
        let mut list = Completion::default();
        let proposals = ["lda", "ldx"]
            .map(|w| word(w, String::new(), GROUP_WORD))
            .into();
        let found = Found {
            range: 1..3,
            proposals,
        };
        list.set(id, " ld", 3, Some(found));
        ctx.input_mut(|i| i.events = events);
        let done = list.keys(&ctx, id, " ld");
        (done, ctx.input(|i| i.events.clone()), list.is_open())
    }

    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn enter_and_tab_are_for_the_editor_until_a_word_is_chosen() {
        for k in [Key::Enter, Key::Tab, Key::ArrowUp, Key::ArrowLeft] {
            assert_eq!(press(vec![key(k)]), (Done::Nothing, vec![key(k)], true));
        }
        for k in [Key::Enter, Key::Tab] {
            let (done, left, open) = press(vec![key(Key::ArrowDown), key(k), key(k)]);
            assert_eq!(done, Done::Insert(1..3, "lda".into()));
            assert_eq!((left, open), (vec![key(k)], false));
        }
        let down = || key(Key::ArrowDown);
        let (done, ..) = press(vec![down(), down(), down(), key(Key::Enter)]);
        assert_eq!(done, Done::Insert(1..3, "ldx".into()));
        // Back above the first word: nothing is chosen any more.
        let (done, left, _) = press(vec![down(), key(Key::ArrowUp), key(Key::Enter)]);
        assert_eq!((done, left), (Done::Nothing, vec![key(Key::Enter)]));
        assert_eq!(press(vec![key(Key::Escape)]), (Done::Closed, vec![], false));
        // Typed before the keys: the list is not the right one any more.
        let typed = vec![Event::Text("a".into()), down(), key(Key::Enter)];
        assert_eq!(press(typed.clone()), (Done::Nothing, typed, true));
    }

    #[test]
    fn the_list_follows_the_word() {
        let id = egui::Id::unique("text");
        let mut list = Completion::default();
        let open = |list: &mut Completion| {
            let proposals = vec![word("lda", String::new(), GROUP_WORD)];
            list.set(
                id,
                " ld",
                3,
                Some(Found {
                    range: 1..3,
                    proposals,
                }),
            );
        };
        open(&mut list);
        assert!(!list.wants(id, " ld", Some(3), false) && list.is_open());
        assert!(list.wants(id, " l", Some(2), false), "Backspace");
        for (text, cursor) in [(" ld ", Some(4)), (" ld", Some(1)), (" ld", None)] {
            open(&mut list);
            assert!(
                !list.wants(id, text, cursor, false) && !list.is_open(),
                "{text:?}"
            );
        }
        assert!(list.wants(id, " ld", Some(3), true));
        list.automatic = false;
        assert!(!list.wants(id, " ld", Some(3), true));
        list.ask();
        assert!(list.wants(id, " ld", Some(3), false));
    }
}
