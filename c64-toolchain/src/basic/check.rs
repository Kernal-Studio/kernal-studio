//! Checks a tokenized program before it runs: what the ROM would refuse when
//! it reaches the line is an error, what is only suspicious is a warning.
//!
//! The parser follows the routines of the BASIC ROM, tolerances included:
//! when in doubt, it accepts (see
//! `docs/decisions/0027-basic-programs.md`). As in the ROM,
//! spaces are skipped everywhere except in strings, even inside a name.
//!
//! BASIC 7.0 (decision 0027): the statements of BASIC V2 are checked with what
//! BASIC 7.0 changes about them, the functions it adds are checked as
//! functions; the statements it adds are accepted as they are.

use std::collections::{BTreeMap, HashMap, HashSet};

use c64_i18n::tr;

use super::{DATA, Dialect, KEYWORDS, Line, MAX_LINE_NUMBER, PI, PRINT, Problem, REM};
use crate::Severity;

const FOR: u8 = 0x81;
const GOTO: u8 = 0x89;
const GOSUB: u8 = 0x8d;
const TAB: u8 = 0xa3;
const TO: u8 = 0xa4;
const FN: u8 = 0xa5;
const SPC: u8 = 0xa6;
const THEN: u8 = 0xa7;
const NOT: u8 = 0xa8;
const STEP: u8 = 0xa9;
const PLUS: u8 = 0xaa;
const MINUS: u8 = 0xab;
const OR: u8 = 0xb0;
const GREATER: u8 = 0xb1;
const EQUAL: u8 = 0xb2;
const LESS: u8 = 0xb3;
const SGN: u8 = 0xb4;
const USR: u8 = 0xb7;
const FRE: u8 = 0xb8;
const POS: u8 = 0xb9;
const PEEK: u8 = 0xc2;
const LEN: u8 = 0xc3;
const STR: u8 = 0xc4;
const VAL: u8 = 0xc5;
const ASC: u8 = 0xc6;
const CHR: u8 = 0xc7;
const LEFT: u8 = 0xc8;
const MID: u8 = 0xca;
const GO: u8 = 0xcb;

// BASIC 7.0.
const RESTORE: u8 = 0x8c;
const RUN: u8 = 0x8a;
const GET: u8 = 0xa1;
/// Prefix of the functions $CE02-$CE0A.
const FUNCTION_PREFIX: u8 = 0xce;
/// Prefix of the statements $FE02-$FE26.
const STATEMENT_PREFIX: u8 = 0xfe;
const ELSE: u8 = 0xd5;
const KEY: u8 = 0xf9;
const USING: u8 = 0xfb;
const HEX: u8 = 0xd2;
const ERR: u8 = 0xd3;

/// Precedences of the ROM table ($A080).
const PREC_OPERATORS: [u8; 7] = [0x79, 0x79, 0x7b, 0x7b, 0x7f, 0x50, 0x46];
const PREC_NEGATION: u8 = 0x7d;
const PREC_COMPARISON: u8 = 0x64;
const PREC_NOT: u8 = 0x5a;

/// Problems of the program. `complete`: every line could be tokenized, so
/// that what is missing is really missing.
pub(super) fn check(lines: &BTreeMap<u16, Line>, complete: bool, dialect: Dialect) -> Vec<Problem> {
    let mut program = Program::default();
    for line in lines.values() {
        Parser {
            line,
            pos: 0,
            program: &mut program,
            dialect,
        }
        .line();
    }
    if complete {
        for (number, place) in std::mem::take(&mut program.targets) {
            if !lines.contains_key(&number) {
                program.report(
                    Severity::Error,
                    place,
                    tr!("Line {number} does not exist.", number = number),
                );
            }
        }
        for (key, name, place) in std::mem::take(&mut program.calls) {
            if !program.functions.contains(&key) {
                program.report(
                    Severity::Error,
                    place,
                    tr!("Function FN {name} is not defined.", name = name),
                );
            }
        }
        if let Some(place) = program.read.filter(|_| !program.has_data) {
            program.report(
                Severity::Warning,
                place,
                tr!("READ, but the program has no DATA.").into(),
            );
        }
    }
    program
        .problems
        .sort_by_key(|p| (p.line, p.column, p.severity == Severity::Warning));
    program.problems
}

/// Line and column in the source, from 1.
type Place = (usize, usize);

/// What identifies a variable for the ROM: two characters, type suffix,
/// array or not.
type Key = (u8, u8, u8, bool);

/// What is gathered over the whole program.
#[derive(Default)]
struct Program {
    problems: Vec<Problem>,
    /// Lines jumped to.
    targets: Vec<(u16, Place)>,
    /// Functions defined, and called.
    functions: HashSet<Key>,
    calls: Vec<(Key, String, Place)>,
    /// First name met for each variable.
    names: HashMap<Key, String>,
    /// Pairs of names already reported.
    confused: HashSet<(String, String)>,
    read: Option<Place>,
    has_data: bool,
}

impl Program {
    fn report(&mut self, severity: Severity, (line, column): Place, message: String) {
        self.problems.push(Problem {
            severity,
            line,
            column,
            message,
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Type {
    Number,
    Text,
}

/// Result of an expression: its type, and its value if it is only a number.
#[derive(Debug, Clone, Copy)]
struct Value {
    kind: Type,
    literal: Option<f64>,
    /// Position of the expression, for the messages.
    at: usize,
}

struct Name {
    key: Key,
    text: String,
    at: usize,
}

impl Name {
    fn kind(&self) -> Type {
        if self.key.2 == b'$' {
            Type::Text
        } else {
            Type::Number
        }
    }
}

/// Position in the code, and message.
type Failure = (usize, String);
type Parsed<T> = Result<T, Failure>;

struct Parser<'a> {
    line: &'a Line,
    pos: usize,
    program: &'a mut Program,
    dialect: Dialect,
}

fn syntax<T>(at: usize) -> Parsed<T> {
    Err((at, tr!("Syntax error.").into()))
}

/// Text of a token or of a character.
fn shown(byte: u8) -> String {
    match byte {
        0x80..=GO => KEYWORDS[usize::from(byte - 0x80)].to_owned(),
        _ => char::from(byte).to_string(),
    }
}

impl Parser<'_> {
    /// Next byte, spaces skipped; 0 at the end of the line.
    fn peek(&mut self) -> u8 {
        let code = &self.line.code;
        while code.get(self.pos) == Some(&b' ') {
            self.pos += 1;
        }
        code.get(self.pos).copied().unwrap_or(0)
    }

    fn accept(&mut self, byte: u8) -> bool {
        let found = self.peek() == byte;
        if found {
            self.pos += 1;
        }
        found
    }

    fn expect(&mut self, byte: u8) -> Parsed<()> {
        if self.accept(byte) {
            return Ok(());
        }
        Err((self.pos, tr!("{text} expected.", text = shown(byte))))
    }

    fn at_end(&mut self) -> bool {
        matches!(self.peek(), 0 | b':')
    }

    fn place(&self, at: usize) -> Place {
        (self.line.source_line, self.line.column(at) + 1)
    }

    /// Goes to the end of the statement, as the ROM does after a jump or for
    /// `DATA`: the next colon outside quotes.
    fn skip_statement(&mut self) {
        let mut quoted = false;
        while let Some(&c) = self.line.code.get(self.pos) {
            match c {
                b'"' => quoted = !quoted,
                b':' if !quoted => return,
                _ => {}
            }
            self.pos += 1;
        }
    }

    fn line(mut self) {
        loop {
            if self.accept(b':') {
                continue;
            }
            if self.peek() == 0 {
                return;
            }
            let start = self.pos;
            let result = self.statement().and_then(|()| {
                if self.at_end() {
                    Ok(())
                } else {
                    syntax(self.pos)
                }
            });
            if let Err((at, message)) = result {
                let message = match self.hidden_keyword(at) {
                    Some((name, keyword)) => tr!(
                        "The name {name} contains the keyword {keyword}.",
                        name = name,
                        keyword = keyword
                    ),
                    None => message,
                };
                let place = self.place(at);
                self.program.report(Severity::Error, place, message);
                // The comment must not be read as code.
                self.pos = start;
                self.skip_statement();
                if self.line.code[start..self.pos].contains(&REM) {
                    return;
                }
            }
        }
    }

    /// Explains an error at `at` by a variable name that the ROM cuts
    /// (`SCORE` is `SC OR E`): the name, and the keyword found in it.
    fn hidden_keyword(&self, at: usize) -> Option<(String, &'static str)> {
        let text = &self.line.text;
        let in_word = |i: usize| text.get(i).is_some_and(char::is_ascii_alphanumeric);
        let mut start = self.line.column(at);
        while start > 0 && !in_word(start) {
            start -= 1;
            // The word just before, not further.
            if !in_word(start) && text[start] != ' ' {
                return None;
            }
        }
        while start > 0 && in_word(start - 1) {
            start -= 1;
        }
        let end = (start..).find(|&i| !in_word(i))?;
        if !text.get(start)?.is_ascii_alphabetic() {
            return None;
        }
        let word: String = text[start..end].iter().collect::<String>().to_uppercase();
        let assigned = text[end..].iter().find(|c| !" $%".contains(**c)) == Some(&'=');
        let keywords = self
            .line
            .code
            .iter()
            .enumerate()
            .filter(|(i, _)| (start..end).contains(&self.line.column(*i)))
            .filter_map(|(i, c)| {
                let keyword = *KEYWORDS.get(usize::from(c.checked_sub(0x80)?))?;
                Some((self.line.column(i), keyword))
            });
        let (column, keyword) = keywords.min()?;
        // `PRINTA`: a keyword followed by a name is usual.
        let usual = column == start && !assigned;
        (!usual && keyword.len() < word.len()).then_some((word, keyword))
    }

    // ------------------------------------------------------------------
    // Statements

    fn statement(&mut self) -> Parsed<()> {
        let at = self.pos;
        let token = self.peek();
        if token < 0x80 {
            return self.assignment(true).map(|_| ());
        }
        self.pos += 1;
        if self.dialect.extended()
            && let Some(result) = self.statement_extended(token, at)
        {
            return result;
        }
        match token {
            // END, STOP, RETURN, RESTORE, CONT, CLR, NEW.
            0x80 | 0x90 | 0x8e | 0x8c | 0x9a | 0x9c | 0xa2 => Ok(()),
            FOR => {
                let variable = self.assignment(false)?;
                self.expect(TO)?;
                if variable.kind() == Type::Text {
                    return Err((variable.at, tr!("A number is expected.").into()));
                }
                self.number()?;
                if self.accept(STEP) {
                    self.number()?;
                }
                Ok(())
            }
            // NEXT
            0x82 => {
                if self.at_end() {
                    return Ok(());
                }
                loop {
                    let name = self.assignable(true)?;
                    if name.key.2 != 0 || name.key.3 {
                        return Err((
                            name.at,
                            tr!("NEXT expects the simple numeric variable of a FOR.").into(),
                        ));
                    }
                    if !self.accept(b',') {
                        return Ok(());
                    }
                }
            }
            DATA => {
                self.program.has_data = true;
                self.skip_statement();
                Ok(())
            }
            // INPUT#
            0x84 => {
                self.byte()?;
                self.expect(b',')?;
                self.variables()
            }
            // INPUT
            0x85 => {
                if self.peek() == b'"' {
                    self.string();
                    self.expect(b';')?;
                }
                self.variables()
            }
            // DIM
            0x86 => self.variables(),
            // READ
            0x87 => {
                let place = self.place(at);
                self.program.read.get_or_insert(place);
                self.variables()
            }
            // LET
            0x88 => self.assignment(true).map(|_| ()),
            GOTO | GOSUB => self.jump(),
            // RUN
            0x8a => {
                if self.at_end() {
                    Ok(())
                } else {
                    self.jump()
                }
            }
            // IF
            0x8b => {
                self.expression(0)?;
                if self.peek() != GOTO {
                    self.expect(THEN)?;
                    if self.peek().is_ascii_digit() {
                        return self.jump();
                    }
                }
                if self.at_end() {
                    return Ok(());
                }
                self.statement()
            }
            REM => {
                self.pos = self.line.code.len();
                Ok(())
            }
            // ON
            0x91 => {
                // The place chosen, when it is written as a number.
                let chosen = self.byte()?.literal.map(|v| v as usize);
                if !self.accept(GOTO) && !self.accept(GOSUB) {
                    return Err((self.pos, tr!("GOTO or GOSUB expected.").into()));
                }
                let list = self.pos;
                let mut empty = true;
                for place in 1.. {
                    // An empty place jumps to line 0, only if it is chosen.
                    if self.peek().is_ascii_digit() {
                        self.target()?;
                        empty = false;
                    } else if chosen == Some(place) {
                        let at = self.place(self.pos);
                        self.program.targets.push((0, at));
                    }
                    if !self.accept(b',') {
                        break;
                    }
                }
                if empty {
                    return Err((list, tr!("Line number expected.").into()));
                }
                // What follows is ignored when the jump is made.
                self.skip_statement();
                Ok(())
            }
            // WAIT
            0x92 => {
                self.address()?;
                self.expect(b',')?;
                self.byte()?;
                if self.accept(b',') {
                    self.byte()?;
                }
                Ok(())
            }
            // LOAD, SAVE, VERIFY
            0x93..=0x95 => {
                if self.at_end() {
                    return Ok(());
                }
                self.text()?;
                self.device().map(|_| ())
            }
            // DEF
            0x96 => {
                self.expect(FN)?;
                let name = self.function_name()?;
                self.program.functions.insert(name.key);
                self.expect(b'(')?;
                let parameter = self.assignable(false)?;
                if parameter.kind() == Type::Text {
                    return Err((parameter.at, tr!("A number is expected.").into()));
                }
                self.expect(b')')?;
                self.expect(EQUAL)?;
                self.number().map(|_| ())
            }
            // POKE
            0x97 => {
                self.address()?;
                self.expect(b',')?;
                self.byte().map(|_| ())
            }
            // PRINT#, CMD
            0x98 | 0x9d => {
                self.byte()?;
                if self.at_end() {
                    return Ok(());
                }
                self.expect(b',')?;
                self.print_list()
            }
            PRINT => self.print_list(),
            // LIST: stops the program anyway.
            0x9b => {
                self.skip_statement();
                Ok(())
            }
            // SYS: the called routine may read arguments of its own.
            0x9e => {
                self.address()?;
                self.skip_statement();
                Ok(())
            }
            // OPEN, CLOSE
            0x9f | 0xa0 => {
                self.byte()?;
                if self.device()? && self.accept(b',') {
                    self.text()?;
                }
                Ok(())
            }
            // GET
            0xa1 => {
                if self.accept(b'#') {
                    self.byte()?;
                    self.expect(b',')?;
                }
                self.variables()
            }
            GO => {
                self.expect(TO)?;
                self.jump()
            }
            _ => syntax(at),
        }
    }

    /// A statement as BASIC 3.5 or 7.0 reads it, when it differs from BASIC
    /// V2 (`token` is read); `None`: as in BASIC V2.
    fn statement_extended(&mut self, token: u8, at: usize) -> Option<Parsed<()>> {
        let v7 = self.dialect == Dialect::V7;
        Some(match token {
            // Functions (the prefix $CE included), and words that only
            // follow another keyword.
            0xcc..=0xd4 | USING | 0xfc | 0xfd => syntax(at),
            ELSE => {
                if self.peek().is_ascii_digit() {
                    self.jump()
                } else if self.at_end() {
                    Ok(())
                } else {
                    self.statement()
                }
            }
            // Statements of BASIC 3.5 and 7.0: their arguments are not
            // checked.
            0xd6..=0xfa | STATEMENT_PREFIX => {
                self.skip_statement();
                Ok(())
            }
            RESTORE => {
                if self.peek().is_ascii_digit() {
                    self.target()
                } else {
                    Ok(())
                }
            }
            // RUN "name": the program is loaded first.
            RUN if v7 && self.peek() == b'"' => {
                self.skip_statement();
                Ok(())
            }
            // GO64.
            GO if v7 && self.peek() == b'6' => {
                self.pos += 1;
                self.expect(b'4')
            }
            // GETKEY.
            GET if self.accept(KEY) => self.variables(),
            // MID$(A$,1,1)="X".
            MID => (|| {
                self.expect(b'(')?;
                let name = self.assignable(true)?;
                if name.kind() != Type::Text {
                    return Err((name.at, tr!("A string is expected.").into()));
                }
                self.expect(b',')?;
                self.number()?;
                if self.accept(b',') {
                    self.number()?;
                }
                self.expect(b')')?;
                self.expect(EQUAL)?;
                self.text().map(|_| ())
            })(),
            _ => return None,
        })
    }

    /// `variable = expression`. `full`: arrays and integers are accepted.
    fn assignment(&mut self, full: bool) -> Parsed<Name> {
        let name = self.assignable(full)?;
        self.expect(EQUAL)?;
        let value = self.expression(0)?;
        self.same_type(name.kind(), value)?;
        if name.key.2 == b'%' {
            self.in_range(value, -32768.0, 32767.0)?;
        }
        Ok(name)
    }

    fn variables(&mut self) -> Parsed<()> {
        loop {
            self.assignable(true)?;
            if !self.accept(b',') {
                return Ok(());
            }
        }
    }

    fn print_list(&mut self) -> Parsed<()> {
        // PRINT USING: the format is read when it runs.
        if self.dialect.extended() && self.peek() == USING {
            self.skip_statement();
            return Ok(());
        }
        while !self.at_end() {
            match self.peek() {
                b',' | b';' => self.pos += 1,
                TAB | SPC => {
                    self.pos += 1;
                    self.byte()?;
                    self.expect(b')')?;
                }
                _ => {
                    self.expression(0)?;
                }
            }
        }
        Ok(())
    }

    /// Device and secondary address, both optional. Returns whether both are
    /// there.
    fn device(&mut self) -> Parsed<bool> {
        for _ in 0..2 {
            if !self.accept(b',') {
                return Ok(false);
            }
            self.byte()?;
        }
        Ok(true)
    }

    /// Line number of a jump; the ROM ignores what follows.
    fn jump(&mut self) -> Parsed<()> {
        if !self.peek().is_ascii_digit() {
            // The ROM reads 0.
            return Err((self.pos, tr!("Line number expected.").into()));
        }
        self.target()?;
        self.skip_statement();
        Ok(())
    }

    fn target(&mut self) -> Parsed<()> {
        self.peek();
        let at = self.pos;
        let mut number = 0u32;
        while self.peek().is_ascii_digit() {
            number = number * 10 + u32::from(self.line.code[self.pos] - b'0');
            if number > MAX_LINE_NUMBER {
                return Err((
                    at,
                    tr!(
                        "Line number too high: {max} at most.",
                        max = MAX_LINE_NUMBER
                    ),
                ));
            }
            self.pos += 1;
        }
        let place = self.place(at);
        self.program.targets.push((number as u16, place));
        Ok(())
    }

    // ------------------------------------------------------------------
    // Variables

    /// Name with its type suffix, without its indexes.
    fn name(&mut self) -> Parsed<Name> {
        let first = self.peek();
        let at = self.pos;
        if !first.is_ascii_uppercase() {
            return Err((at, tr!("Variable name expected.").into()));
        }
        let mut text = String::new();
        while self.peek().is_ascii_uppercase() || (self.pos > at && self.peek().is_ascii_digit()) {
            text.push(char::from(self.line.code[self.pos]));
            self.pos += 1;
        }
        let second = text.as_bytes().get(1).copied().unwrap_or(0);
        let mut suffix = 0;
        if matches!(self.peek(), b'$' | b'%') {
            suffix = self.peek();
            self.pos += 1;
            text.push(char::from(suffix));
        }
        Ok(Name {
            key: (first, second, suffix, false),
            text,
            at,
        })
    }

    /// Variable, with its indexes if it is an array element.
    fn variable(&mut self) -> Parsed<Name> {
        let mut name = self.name()?;
        if self.accept(b'(') {
            name.key.3 = true;
            loop {
                let index = self.number()?;
                self.in_range(index, 0.0, 32767.0)?;
                if !self.accept(b',') {
                    break;
                }
            }
            self.expect(b')')?;
        }
        self.remember(&name);
        Ok(name)
    }

    /// Variable that receives a value. `full`: arrays and integers too.
    fn assignable(&mut self, full: bool) -> Parsed<Name> {
        let name = if full {
            self.variable()?
        } else {
            let name = self.name()?;
            if name.key.2 == b'%' {
                return Err((
                    name.at,
                    tr!("An integer variable is not allowed here.").into(),
                ));
            }
            if self.peek() == b'(' {
                return Err((
                    self.pos,
                    tr!("An array element is not allowed here.").into(),
                ));
            }
            self.remember(&name);
            name
        };
        if let (b'T', b'I', 0, false) | (b'S', b'T', 0, false) = name.key {
            return Err((
                name.at,
                tr!(
                    "{name} is {reserved} for BASIC, a variable that cannot be changed.",
                    name = name.text,
                    reserved = &name.text[..2]
                ),
            ));
        }
        Ok(name)
    }

    fn function_name(&mut self) -> Parsed<Name> {
        let name = self.name()?;
        if name.key.2 != 0 {
            return Err((name.at, tr!("The name of a function has no $ or %.").into()));
        }
        Ok(name)
    }

    /// Reports two names that are the same variable for the ROM.
    fn remember(&mut self, name: &Name) {
        let first = self
            .program
            .names
            .entry(name.key)
            .or_insert_with(|| name.text.clone())
            .clone();
        if first != name.text
            && self
                .program
                .confused
                .insert((first.clone(), name.text.clone()))
        {
            let place = self.place(name.at);
            self.program.report(
                Severity::Warning,
                place,
                tr!(
                    "{name} and {other} are the same variable: only two characters count.",
                    name = name.text,
                    other = first
                ),
            );
        }
    }

    // ------------------------------------------------------------------
    // Expressions

    fn same_type(&self, kind: Type, value: Value) -> Parsed<()> {
        if value.kind == kind {
            return Ok(());
        }
        let message = match kind {
            Type::Number => tr!("A number is expected."),
            Type::Text => tr!("A string is expected."),
        };
        Err((value.at, message.into()))
    }

    fn number(&mut self) -> Parsed<Value> {
        let value = self.expression(0)?;
        self.same_type(Type::Number, value)?;
        Ok(value)
    }

    fn text(&mut self) -> Parsed<Value> {
        let value = self.expression(0)?;
        self.same_type(Type::Text, value)?;
        Ok(value)
    }

    /// Refuses a number written in the source that is out of range; the
    /// decimals are dropped by the ROM.
    fn in_range(&self, value: Value, min: f64, max: f64) -> Parsed<()> {
        match value.literal {
            Some(v) if v < min || v >= max + 1.0 => Err((
                value.at,
                tr!(
                    "Value out of range: {min} to {max} expected.",
                    min = min,
                    max = max
                ),
            )),
            _ => Ok(()),
        }
    }

    fn byte(&mut self) -> Parsed<Value> {
        let value = self.number()?;
        self.in_range(value, 0.0, 255.0)?;
        Ok(value)
    }

    fn address(&mut self) -> Parsed<Value> {
        let value = self.number()?;
        self.in_range(value, 0.0, 65535.0)?;
        Ok(value)
    }

    /// Expression made of operators tighter than `min`.
    fn expression(&mut self, min: u8) -> Parsed<Value> {
        let mut left = self.operand()?;
        loop {
            let operator = self.peek();
            match operator {
                // Joining strings comes before everything.
                PLUS if left.kind == Type::Text => {
                    self.pos += 1;
                    let right = self.operand()?;
                    self.same_type(Type::Text, right)?;
                }
                PLUS..=OR => {
                    let precedence = PREC_OPERATORS[usize::from(operator - PLUS)];
                    if min >= precedence {
                        return Ok(left);
                    }
                    self.same_type(Type::Number, left)?;
                    self.pos += 1;
                    let right = self.expression(precedence)?;
                    self.same_type(Type::Number, right)?;
                }
                GREATER..=LESS => {
                    if min >= PREC_COMPARISON {
                        return Ok(left);
                    }
                    let mut seen = 0;
                    while let c @ GREATER..=LESS = self.peek() {
                        let bit = 1 << (c - GREATER);
                        if seen & bit != 0 {
                            return syntax(self.pos);
                        }
                        seen |= bit;
                        self.pos += 1;
                    }
                    let right = self.expression(PREC_COMPARISON)?;
                    self.same_type(left.kind, right)?;
                    left.kind = Type::Number;
                }
                _ => return Ok(left),
            }
            left.literal = None;
        }
    }

    fn operand(&mut self) -> Parsed<Value> {
        while self.accept(PLUS) {}
        let c = self.peek();
        let at = self.pos;
        let value = |kind| Value {
            kind,
            literal: None,
            at,
        };
        match c {
            b'0'..=b'9' | b'.' => Ok(Value {
                literal: self.literal(),
                ..value(Type::Number)
            }),
            b'A'..=b'Z' => Ok(value(self.variable()?.kind())),
            b'"' => {
                self.string();
                Ok(value(Type::Text))
            }
            b'(' => {
                self.pos += 1;
                let inner = self.expression(0)?;
                self.expect(b')')?;
                Ok(Value { at, ..inner })
            }
            PI => {
                self.pos += 1;
                Ok(value(Type::Number))
            }
            MINUS => {
                self.pos += 1;
                let inner = self.expression(PREC_NEGATION)?;
                self.same_type(Type::Number, inner)?;
                Ok(Value {
                    literal: inner.literal.map(|v| -v),
                    ..value(Type::Number)
                })
            }
            NOT => {
                self.pos += 1;
                let inner = self.expression(PREC_NOT)?;
                self.same_type(Type::Number, inner)?;
                Ok(value(Type::Number))
            }
            FN => {
                self.pos += 1;
                let name = self.function_name()?;
                self.expect(b'(')?;
                self.number()?;
                self.expect(b')')?;
                let place = self.place(name.at);
                self.program.calls.push((name.key, name.text, place));
                Ok(value(Type::Number))
            }
            SGN..=MID => {
                self.pos += 1;
                Ok(value(self.function(c)?))
            }
            0xcc | 0xcd | 0xcf..=0xd4 | FUNCTION_PREFIX if self.dialect == Dialect::V7 => {
                self.pos += if c == FUNCTION_PREFIX { 2 } else { 1 };
                Ok(value(self.function_v7(c)?))
            }
            // RLUM is at $CE in BASIC 3.5.
            0xcc..=0xd4 if self.dialect == Dialect::V35 => {
                self.pos += 1;
                Ok(value(self.function_v7(c)?))
            }
            0 | b':' => Err((at, tr!("Expression expected.").into())),
            _ => syntax(at),
        }
    }

    /// Arguments of a function; returns the type of its result.
    fn function(&mut self, token: u8) -> Parsed<Type> {
        self.expect(b'(')?;
        if token >= LEFT {
            self.text()?;
            self.expect(b',')?;
            let first = self.number()?;
            // The first character of MID$ is number 1.
            let min = if token == MID { 1.0 } else { 0.0 };
            self.in_range(first, min, 255.0)?;
            if token == MID && self.accept(b',') {
                self.byte()?;
            }
            self.expect(b')')?;
            return Ok(Type::Text);
        }
        let argument = self.expression(0)?;
        self.expect(b')')?;
        match token {
            LEN | VAL | ASC => self.same_type(Type::Text, argument)?,
            // The ROM does not check the type of these arguments.
            USR | FRE | POS | PEEK | CHR => {}
            _ => self.same_type(Type::Number, argument)?,
        }
        match token {
            PEEK => self.in_range(argument, 0.0, 65535.0)?,
            CHR => self.in_range(argument, 0.0, 255.0)?,
            _ => {}
        }
        Ok(if matches!(token, STR | CHR) {
            Type::Text
        } else {
            Type::Number
        })
    }

    /// Arguments of a function of BASIC 3.5 or 7.0, checked as expressions; returns
    /// the type of its result.
    fn function_v7(&mut self, token: u8) -> Parsed<Type> {
        self.expect(b'(')?;
        loop {
            self.expression(0)?;
            if !self.accept(b',') {
                break;
            }
        }
        self.expect(b')')?;
        Ok(if matches!(token, HEX | ERR) {
            Type::Text
        } else {
            Type::Number
        })
    }

    /// String up to its closing quote or the end of the line.
    fn string(&mut self) {
        self.pos += 1;
        while let Some(&c) = self.line.code.get(self.pos) {
            self.pos += 1;
            if c == b'"' {
                return;
            }
        }
    }

    /// Number, read as the ROM does ($BCF3): an `E` always belongs to it.
    fn literal(&mut self) -> Option<f64> {
        let mut text = String::new();
        let mut dot = false;
        loop {
            match self.peek() {
                c @ b'0'..=b'9' => text.push(char::from(c)),
                b'.' if !dot => {
                    dot = true;
                    text.push('.');
                }
                _ => break,
            }
            self.pos += 1;
        }
        if text == "." {
            text = "0".into();
        }
        if self.accept(b'E') {
            text.push('E');
            match self.peek() {
                MINUS | b'-' => {
                    text.push('-');
                    self.pos += 1;
                }
                PLUS | b'+' => self.pos += 1,
                _ => {}
            }
            text.push('0');
            while self.peek().is_ascii_digit() {
                text.push(char::from(self.line.code[self.pos]));
                self.pos += 1;
            }
        }
        text.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use crate::Severity;
    use crate::basic::{Dialect, tokenize};

    /// Problems of a program: `E` or `W`, line, column and message.
    fn problems(text: &str) -> Vec<String> {
        problems_in(text, Dialect::V2)
    }

    fn problems_in(text: &str, dialect: Dialect) -> Vec<String> {
        super::super::tokenize_for(text, dialect)
            .problems
            .iter()
            .map(|p| {
                let kind = match p.severity {
                    Severity::Error => 'E',
                    Severity::Warning => 'W',
                };
                format!("{kind} {}:{} {}", p.line, p.column, p.message)
            })
            .collect()
    }

    #[test]
    fn each_faulty_statement_is_reported() {
        assert_eq!(
            problems("10 PRINT (1:A$ = 5:A=\"X\"\n20 GOTO 99\n30 POKE 53280, 300"),
            [
                "E 1:12 ) expected.",
                "E 1:18 A string is expected.",
                "E 1:22 A number is expected.",
                "E 2:9 Line 99 does not exist.",
                "E 3:16 Value out of range: 0 to 255 expected.",
            ]
        );
        assert_eq!(
            problems("10 A=1+\n20 IF A PRINT"),
            ["E 1:8 Expression expected.", "E 2:9 THEN expected."]
        );
    }

    #[test]
    fn keywords_hidden_in_names_are_explained() {
        for (line, name, keyword) in [
            ("SCORE = 5", "SCORE", "OR"),
            ("total=5", "TOTAL", "TO"),
            ("INPUT SCORE", "SCORE", "OR"),
            ("FOR COST=1 TO 2", "COST", "COS"),
        ] {
            let found = problems(&format!("10 {line}"));
            let want = format!("The name {name} contains the keyword {keyword}.");
            assert!(found.len() == 1 && found[0].ends_with(&want), "{found:?}");
        }
        assert_eq!(problems("10 PRINTA)"), ["E 1:10 Syntax error."]);
    }

    #[test]
    fn suspicious_programs_are_still_valid() {
        let text = "10 LEVEL=1:LEFT=2:LE$=\"A\":LE(1)=3\n20 READ LEVEL:LEFT=1";
        // LEFT alone is not a keyword, unlike LEFT$.
        assert_eq!(
            problems(text),
            [
                "W 1:12 LEFT and LEVEL are the same variable: only two characters count.",
                "W 2:4 READ, but the program has no DATA.",
            ]
        );
        assert!(tokenize(text).is_valid());
    }

    #[test]
    fn missing_lines_are_not_reported_when_some_are_faulty() {
        assert_eq!(problems("10 GOTO 20\n20\n"), ["E 2:1 Line 20 is empty."]);
    }

    #[test]
    fn empty_place_of_on_jumps_to_line_0_when_chosen() {
        assert_eq!(
            problems("10 ON 1 GOTO ,10"),
            ["E 1:14 Line 0 does not exist."]
        );
        assert!(problems("10 ON 2 GOTO ,10").is_empty());
        assert!(problems("10 ON A GOTO ,10").is_empty());
    }

    #[test]
    fn comments_are_not_checked_after_an_error() {
        assert_eq!(problems("10 A=:REM B=:C=").len(), 1);
        assert_eq!(problems("10 A= REM B=:C=").len(), 1);
    }

    #[test]
    fn basic_7_statements_and_functions() {
        let v7 = |text| problems_in(text, Dialect::V7);
        assert!(v7("10 DO:IF X THEN PRINT:ELSE 10\n20 LOOP UNTIL HEX$(1)=\"1\"").is_empty());
        assert!(v7("10 DOPEN#1,\"F\":GETKEY A$:RESTORE 10:GRAPHIC 1").is_empty());
        assert_eq!(v7("10 RESTORE 20"), ["E 1:12 Line 20 does not exist."]);
        assert_eq!(v7("10 A=ERR$(1)"), ["E 1:6 A number is expected."]);
        assert_eq!(v7("10 USING"), ["E 1:4 Syntax error."]);
        // BASIC V2 reads these as names, or refuses them.
        assert!(problems("10 DOG=1").is_empty());
        assert_eq!(problems("10 RESTORE 10"), ["E 1:12 Syntax error."]);
    }

    #[test]
    fn basic_3_5_statements_and_functions() {
        let v35 = |text| problems_in(text, Dialect::V35);
        assert!(v35("10 DO:IF X THEN PRINT:ELSE 10\n20 LOOP UNTIL HEX$(1)=\"1\"").is_empty());
        assert!(v35("10 GETKEY A$:RESTORE 10:GRAPHIC 1:X=RLUM(1)+JOY(1)").is_empty());
        assert_eq!(v35("10 RESTORE 20"), ["E 1:12 Line 20 does not exist."]);
        assert_eq!(v35("10 A=ERR$(1)"), ["E 1:6 A number is expected."]);
        // Only BASIC 7.0 has GO 64; both have MID$ as a statement.
        assert_eq!(v35("10 GO64"), ["E 1:6 TO expected."]);
        assert!(v35("10 MID$(A$,1)=\"X\"").is_empty());
        // RLUM takes the place of BASIC 7.0's prefix $CE.
        let program = crate::basic::tokenize_for("10 X=RLUM(1)", Dialect::V35);
        assert_eq!(program.prg[8], 0xce);
    }
}
