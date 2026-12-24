//! Values of a BASIC program in memory: watched variables, and conditions of
//! the breakpoints on its lines.
//!
//! Syntax, that of BASIC with the operators of [`c64_debug::expr`] besides:
//! - numbers `10`, `1.5`, `1E3`, `$0F`, `%1010`, and strings `"YES"`;
//! - variables `SC`, `N%`, `A$`, elements of arrays `T(3)`, `M$(I,2)`, and
//!   `TI`, `TI$`, `ST`. As in BASIC, only two characters of a name count;
//! - memory: `PEEK(828)` or `[828]` for a byte, `w[828]` for a word;
//! - from lowest to highest precedence: `||`, `&&`, `OR`, `AND`, `NOT`,
//!   `= == <> != < <= > >=`, `|`, `&`, `+ -`, `* /`, then `-` `!` and
//!   parentheses. A true comparison is -1, as in BASIC.
//!
//! The processor registers have no name here: `A` and `X` are variables.

use c64_debug::WatchValue;
use c64_i18n::tr;

use super::{CONTROLS, Dialect, KEYWORDS, PI, control, keyword, petscii};

/// Status of the last input or output, the same in every ROM.
const STATUS: u16 = 0x90;

/// Where a ROM keeps its pointers and its clock, in zero page.
struct Pointers {
    /// Start of the variables, of the arrays, and end of the arrays.
    variables: u16,
    arrays: u16,
    arrays_end: u16,
    /// Clock (3 bytes, high byte first), in sixtieths of a second.
    clock: u16,
}

/// Memory of the machine that runs the program.
#[derive(Clone, Copy)]
pub struct Memory<'a> {
    pub dialect: Dialect,
    /// What the processor reads.
    pub cpu: &'a dyn Fn(u16) -> u8,
    /// RAM that holds the variables, the arrays and the strings: bank 1 of a
    /// C128; on a C16 or Plus/4 the processor sees the ROM over a part of it.
    pub ram: &'a [u8; 0x10000],
}

impl Memory<'_> {
    fn pointers(self) -> Pointers {
        let (variables, clock) = match self.dialect {
            Dialect::V2 => (0x2d, 0xa0),
            Dialect::V7 => (0x2f, 0xa0),
            Dialect::V35 => (0x2d, 0xa3),
        };
        Pointers {
            variables,
            arrays: variables + 2,
            arrays_end: variables + 4,
            clock,
        }
    }

    fn peek(self, at: u16) -> u8 {
        (self.cpu)(at)
    }

    fn word(self, at: u16) -> u16 {
        u16::from_le_bytes([self.peek(at), self.peek(at.wrapping_add(1))])
    }

    /// Byte of the variables, arrays and strings.
    fn data(self, at: u16) -> u8 {
        self.ram[usize::from(at)]
    }

    fn data_word(self, at: u16) -> u16 {
        u16::from_le_bytes([self.data(at), self.data(at.wrapping_add(1))])
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Value {
    Number(f64),
    Text(Vec<u8>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Float,
    Integer,
    Text,
}

/// Variable as the ROM knows it: two characters (0 if absent) and a type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Name {
    chars: [u8; 2],
    kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Either,
    Both,
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    BitOr,
    BitAnd,
    Add,
    Sub,
    Mul,
    Div,
}

#[derive(Debug, Clone, PartialEq)]
enum Node {
    Value(Value),
    Variable(Name),
    Element(Name, Vec<Node>),
    Byte(Box<Node>),
    Word(Box<Node>),
    /// `NOT`: on the bits.
    Not(Box<Node>),
    /// `!`: true or false.
    IsZero(Box<Node>),
    Binary(Op, Box<Node>, Box<Node>),
}

/// Condition of a breakpoint on a BASIC line.
#[derive(Debug, Clone, PartialEq)]
pub struct Condition {
    root: Node,
    text: String,
}

impl Condition {
    pub fn parse(text: &str) -> Result<Self, String> {
        let root = parse(text)?;
        if root.is_text() {
            return Err(tr!("a string must be compared to be used as a condition").into());
        }
        Ok(Self {
            root,
            text: text.trim().to_owned(),
        })
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// A condition that cannot be computed (subscript out of the array) is
    /// true: better one stop too many than one that never comes.
    pub fn is_true(&self, mem: Memory) -> bool {
        self.root.number(mem) != Ok(0.0)
    }

    /// Several conditions on the same line: either one.
    pub fn or(self, other: Self) -> Self {
        Self {
            text: format!("({}) || ({})", self.text, other.text),
            root: Node::Binary(Op::Either, Box::new(self.root), Box::new(other.root)),
        }
    }
}

/// Text shown for a watch of a BASIC program. `$0830`, `828,w` and `828,8`
/// show the memory, as in [`c64_debug::watch`].
pub fn watch(text: &str, mem: Memory) -> Result<String, String> {
    let text = text.trim();
    // `T(1,2)` also has a comma: its end is not a size.
    let sized = text.rsplit_once(',').and_then(|(base, size)| {
        let size = size.trim();
        if size.eq_ignore_ascii_case("w") {
            return Some((base, None));
        }
        let count = size.parse::<u16>().ok().filter(|n| (1..=16).contains(n))?;
        Some((base, Some(count)))
    });
    let is_address = |t: &str| t.starts_with('$') && t[1..].chars().all(|c| c.is_ascii_hexdigit());
    let memory = sized.or_else(|| is_address(text).then_some((text, Some(1))));
    if let Some((base, count)) = memory {
        let address = parse(base)?.address(mem)?;
        return Ok(match count {
            None => WatchValue::Word(address, mem.word(address)),
            Some(n) => {
                let bytes = (0..n).map(|i| mem.peek(address.wrapping_add(i)));
                WatchValue::Bytes(address, bytes.collect())
            }
        }
        .display());
    }
    let root = parse(text)?;
    let value = shown(&root.value(mem)?);
    let place = match &root {
        Node::Variable(name) if name.is_computed() => return Ok(value),
        Node::Variable(name) => find_variable(*name, mem),
        Node::Element(name, _) => find_array(*name, mem),
        _ => return Ok(value),
    };
    Ok(match place {
        Some(_) => value,
        None => tr!("{value} (not defined)", value = value),
    })
}

// ----------------------------------------------------------------------
// Memory

impl Name {
    /// Name as stored: the high bits give the type.
    fn stored(self) -> [u8; 2] {
        let [a, b] = self.chars;
        match self.kind {
            Kind::Float => [a, b],
            Kind::Integer => [a | 0x80, b | 0x80],
            Kind::Text => [a, b | 0x80],
        }
    }

    /// Variables that the ROM computes: `TI`, `TI$`, `ST`.
    fn is_computed(self) -> bool {
        match &self.chars {
            b"TI" => self.kind != Kind::Integer,
            b"ST" => self.kind == Kind::Float,
            _ => false,
        }
    }

    fn zero(self) -> Value {
        match self.kind {
            Kind::Text => Value::Text(Vec::new()),
            _ => Value::Number(0.0),
        }
    }

    /// Value stored at `at`.
    fn read(self, at: u16, mem: Memory) -> Value {
        let byte = |i: u16| mem.data(at.wrapping_add(i));
        match self.kind {
            Kind::Integer => Value::Number(f64::from(i16::from_be_bytes([byte(0), byte(1)]))),
            Kind::Text => {
                let start = mem.data_word(at.wrapping_add(1));
                let text = (0..u16::from(byte(0))).map(|i| mem.data(start.wrapping_add(i)));
                Value::Text(text.collect())
            }
            Kind::Float => {
                if byte(0) == 0 {
                    return Value::Number(0.0);
                }
                // The first bit of the mantissa is always 1: the sign is there.
                let mantissa = u32::from_be_bytes([byte(1) | 0x80, byte(2), byte(3), byte(4)]);
                let size = f64::from(mantissa) * 2f64.powi(i32::from(byte(0)) - 160);
                Value::Number(if byte(1) & 0x80 == 0 { size } else { -size })
            }
        }
    }
}

/// Address of the value of a variable; none before its first use.
fn find_variable(name: Name, mem: Memory) -> Option<u16> {
    let pointers = mem.pointers();
    let end = mem.word(pointers.arrays);
    (mem.word(pointers.variables)..end)
        .step_by(7)
        .find(|&at| mem.data_word(at).to_le_bytes() == name.stored())
        .map(|at| at.wrapping_add(2))
}

/// Address of the number of dimensions of an array; none before its `DIM` or
/// its first use.
fn find_array(name: Name, mem: Memory) -> Option<u16> {
    let pointers = mem.pointers();
    let end = mem.word(pointers.arrays_end);
    let mut at = mem.word(pointers.arrays);
    while at < end {
        if mem.data_word(at).to_le_bytes() == name.stored() {
            return Some(at.wrapping_add(4));
        }
        // A size that does not move forward: not a BASIC memory.
        let size = mem.data_word(at.wrapping_add(2));
        at = at.checked_add(size).filter(|_| size >= 5)?;
    }
    None
}

fn variable(name: Name, mem: Memory) -> Value {
    if name.is_computed() {
        if name.chars == *b"ST" {
            return Value::Number(f64::from(mem.peek(STATUS) as i8));
        }
        let at = mem.pointers().clock;
        let clock = u32::from_be_bytes([0, mem.peek(at), mem.peek(at + 1), mem.peek(at + 2)]);
        if name.kind == Kind::Float {
            return Value::Number(f64::from(clock));
        }
        let s = clock / 60;
        let time = format!("{:02}{:02}{:02}", s / 3600, s / 60 % 60, s % 60);
        return Value::Text(time.into_bytes());
    }
    find_variable(name, mem).map_or_else(|| name.zero(), |at| name.read(at, mem))
}

fn element(name: Name, subscripts: &[u16], mem: Memory) -> Result<Value, String> {
    let Some(at) = find_array(name, mem) else {
        return Ok(name.zero());
    };
    let count = usize::from(mem.data(at));
    if count != subscripts.len() {
        return Err(tr!(
            "the array has {count} dimension(s)",
            count = count.to_string()
        ));
    }
    // Sizes from the last dimension to the first, high byte first.
    let mut at = at.wrapping_add(1);
    let mut index = 0u32;
    for &subscript in subscripts.iter().rev() {
        let size = mem.data_word(at).swap_bytes();
        if subscript >= size {
            return Err(tr!("array subscript out of range").into());
        }
        index = index
            .wrapping_mul(u32::from(size))
            .wrapping_add(u32::from(subscript));
        at = at.wrapping_add(2);
    }
    let size = match name.kind {
        Kind::Float => 5,
        Kind::Integer => 2,
        Kind::Text => 3,
    };
    let offset = index.wrapping_mul(size) as u16;
    Ok(name.read(at.wrapping_add(offset), mem))
}

// ----------------------------------------------------------------------
// Evaluation

impl Node {
    fn is_text(&self) -> bool {
        match self {
            Node::Value(v) => matches!(v, Value::Text(_)),
            Node::Variable(name) | Node::Element(name, _) => name.kind == Kind::Text,
            Node::Binary(Op::Add, a, _) => a.is_text(),
            _ => false,
        }
    }

    fn value(&self, mem: Memory) -> Result<Value, String> {
        let truth = |b: bool| Value::Number(if b { -1.0 } else { 0.0 });
        Ok(match self {
            Node::Value(v) => v.clone(),
            Node::Variable(name) => variable(*name, mem),
            Node::Element(name, subscripts) => {
                let subscripts = subscripts
                    .iter()
                    .map(|s| {
                        let n = s.number(mem)?.floor();
                        if (0.0..32768.0).contains(&n) {
                            Ok(n as u16)
                        } else {
                            Err(tr!("array subscript out of range").to_owned())
                        }
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                element(*name, &subscripts, mem)?
            }
            Node::Byte(a) => Value::Number(f64::from(mem.peek(a.address(mem)?))),
            Node::Word(a) => Value::Number(f64::from(mem.word(a.address(mem)?))),
            Node::Not(a) => Value::Number(!bits(a.number(mem)?) as f64),
            Node::IsZero(a) => truth(a.number(mem)? == 0.0),
            Node::Binary(op, a, b) => {
                let left = a.value(mem)?;
                // Short-circuit for || and &&.
                if let Value::Number(n) = left {
                    match op {
                        Op::Either if n != 0.0 => return Ok(truth(true)),
                        Op::Both if n == 0.0 => return Ok(truth(false)),
                        _ => {}
                    }
                }
                match (left, b.value(mem)?) {
                    (Value::Number(x), Value::Number(y)) => match op {
                        Op::Either | Op::Both => truth(y != 0.0),
                        Op::Or | Op::BitOr => Value::Number((bits(x) | bits(y)) as f64),
                        Op::And | Op::BitAnd => Value::Number((bits(x) & bits(y)) as f64),
                        Op::Add => Value::Number(x + y),
                        Op::Sub => Value::Number(x - y),
                        Op::Mul => Value::Number(x * y),
                        Op::Div if y == 0.0 => return Err(tr!("division by zero").into()),
                        Op::Div => Value::Number(x / y),
                        _ => truth(op.compares(compare(x, y))),
                    },
                    (Value::Text(mut x), Value::Text(y)) => {
                        if *op == Op::Add {
                            x.extend(y);
                            Value::Text(x)
                        } else {
                            truth(op.compares(x.cmp(&y)))
                        }
                    }
                    // Refused when parsing.
                    _ => return Err(mismatch()),
                }
            }
        })
    }

    fn number(&self, mem: Memory) -> Result<f64, String> {
        match self.value(mem)? {
            Value::Number(n) => Ok(n),
            Value::Text(_) => Err(mismatch()),
        }
    }

    fn address(&self, mem: Memory) -> Result<u16, String> {
        Ok(bits(self.number(mem)?) as u16)
    }
}

impl Op {
    fn compares(self, order: std::cmp::Ordering) -> bool {
        match self {
            Op::Eq => order.is_eq(),
            Op::Ne => order.is_ne(),
            Op::Lt => order.is_lt(),
            Op::Le => order.is_le(),
            Op::Gt => order.is_gt(),
            Op::Ge => order.is_ge(),
            _ => false,
        }
    }
}

fn mismatch() -> String {
    tr!("a string and a number cannot be combined").into()
}

fn bits(n: f64) -> i64 {
    n.floor() as i64
}

/// The C64 keeps 32 bits of a number: `0.1` written here is not exactly its
/// own, and must be equal to it all the same.
fn compare(x: f64, y: f64) -> std::cmp::Ordering {
    let tolerance = x.abs().max(y.abs()) / f64::from(1u32 << 31);
    if (x - y).abs() <= tolerance {
        std::cmp::Ordering::Equal
    } else {
        x.total_cmp(&y)
    }
}

// ----------------------------------------------------------------------
// Display

fn shown(value: &Value) -> String {
    match value {
        Value::Number(n) => shown_number(*n),
        Value::Text(bytes) => {
            let text: String = bytes.iter().map(|b| shown_char(*b)).collect();
            format!("\"{text}\"")
        }
    }
}

/// Nine digits, and an exponent in the same cases as `PRINT`.
fn shown_number(n: f64) -> String {
    let rounded = format!("{n:.8e}");
    let (digits, exponent) = rounded.split_once('e').unwrap_or((&rounded, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let trim = |s: &str| s.trim_end_matches('0').trim_end_matches('.').to_owned();
    match exponent {
        8 => format!("{n:.0}"),
        -2..=7 => trim(&format!("{n:.*}", (8 - exponent) as usize)),
        _ => {
            let sign = if exponent < 0 { '-' } else { '+' };
            format!("{}E{sign}{:02}", trim(digits), exponent.abs())
        }
    }
}

/// Character as it is written in a source.
fn shown_char(byte: u8) -> String {
    match byte {
        0x5c => "£".into(),
        0x5e => "↑".into(),
        0x5f => "←".into(),
        PI => "π".into(),
        b' '..=b']' => char::from(byte).into(),
        0xc1..=0xda => format!("{{SHIFT-{}}}", char::from(byte - 0x80)),
        _ => match CONTROLS.iter().find(|(_, b)| *b == byte) {
            Some((name, _)) => format!("{{{name}}}"),
            None => format!("{{${byte:02X}}}"),
        },
    }
}

// ----------------------------------------------------------------------
// Parsing

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Value(Value),
    /// Name in upper case, with its `$` or `%`.
    Name(String),
    Symbol(&'static str),
}

/// The longest ones first.
const SYMBOLS: [&str; 21] = [
    "||", "&&", "==", "!=", "<>", "<=", ">=", "<", ">", "=", "|", "&", "+", "-", "*", "/", "!",
    "(", ")", "[", "]",
];

fn tokenize(text: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        let end_of = |from: usize, ok: &dyn Fn(char) -> bool| {
            from + chars[from..].iter().take_while(|c| ok(**c)).count()
        };
        let start = i;
        if c.is_whitespace() {
            i += 1;
        } else if c == ',' {
            out.push(Token::Symbol(","));
            i += 1;
        } else if c == '"' {
            let mut bytes = Vec::new();
            i += 1;
            // As in BASIC, the last quote may be missing.
            while let Some(&c) = chars.get(i).filter(|c| **c != '"') {
                let code = if c == '{' {
                    control(&chars[i..])
                } else {
                    petscii(c).map(|b| (b, 1))
                };
                let (byte, len) =
                    code.ok_or_else(|| tr!("unexpected character '{character}'", character = c))?;
                bytes.push(byte);
                i += len;
            }
            i += 1;
            out.push(Token::Value(Value::Text(bytes)));
        } else if c.is_ascii_digit() || c == '.' || c == '$' || c == '%' {
            let value = match c {
                '$' | '%' => {
                    i = end_of(i + 1, &|c| c.is_ascii_alphanumeric());
                    let digits: String = chars[start + 1..i].iter().collect();
                    u16::from_str_radix(&digits, if c == '$' { 16 } else { 2 })
                        .ok()
                        .map(f64::from)
                }
                _ => {
                    i = end_of(i, &|c| c.is_ascii_digit() || c == '.');
                    if chars.get(i).is_some_and(|c| c.eq_ignore_ascii_case(&'e')) {
                        let signed = matches!(chars.get(i + 1), Some('+' | '-'));
                        let digits = i + 1 + usize::from(signed);
                        let end = end_of(digits, &|c| c.is_ascii_digit());
                        if end > digits {
                            i = end;
                        }
                    }
                    chars[start..i].iter().collect::<String>().parse().ok()
                }
            };
            let number: String = chars[start..i].iter().collect();
            let value = value.ok_or_else(|| tr!("invalid number '{number}'", number = number))?;
            out.push(Token::Value(Value::Number(value)));
        } else if c.is_ascii_alphabetic() {
            i = end_of(i, &|c| c.is_ascii_alphanumeric());
            if matches!(chars.get(i), Some('$' | '%')) {
                i += 1;
            }
            let name: String = chars[start..i].iter().collect();
            out.push(Token::Name(name.to_ascii_uppercase()));
        } else {
            let rest: String = chars[i..chars.len().min(i + 2)].iter().collect();
            let Some(symbol) = SYMBOLS.iter().find(|s| rest.starts_with(**s)) else {
                return Err(tr!("unexpected character '{character}'", character = c));
            };
            out.push(Token::Symbol(symbol));
            i += symbol.len();
        }
    }
    Ok(out)
}

fn parse(text: &str) -> Result<Node, String> {
    let tokens = tokenize(text)?;
    if tokens.is_empty() {
        return Err(tr!("empty expression").into());
    }
    let mut p = Parser { tokens, pos: 0 };
    let root = p.level(0)?;
    match p.tokens.get(p.pos) {
        Some(token) => Err(unexpected(token)),
        None => Ok(root),
    }
}

fn unexpected(token: &Token) -> String {
    let text = match token {
        Token::Value(v) => shown(v),
        Token::Name(name) => name.clone(),
        Token::Symbol(s) => (*s).to_owned(),
    };
    tr!("unexpected '{token}'", token = text)
}

/// Binary operators, from the lowest precedence to the highest.
const LEVELS: [&[(&str, Op)]; 9] = [
    &[("||", Op::Either)],
    &[("&&", Op::Both)],
    &[("OR", Op::Or)],
    &[("AND", Op::And)],
    &[
        ("=", Op::Eq),
        ("==", Op::Eq),
        ("<>", Op::Ne),
        ("!=", Op::Ne),
        ("<=", Op::Le),
        (">=", Op::Ge),
        ("<", Op::Lt),
        (">", Op::Gt),
    ],
    &[("|", Op::BitOr)],
    &[("&", Op::BitAnd)],
    &[("+", Op::Add), ("-", Op::Sub)],
    &[("*", Op::Mul), ("/", Op::Div)],
];
/// Level of the comparisons: `NOT` applies to a whole one.
const COMPARISON: usize = 4;

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    /// Operator or keyword here.
    fn word(&self) -> Option<&str> {
        match self.tokens.get(self.pos)? {
            Token::Symbol(s) => Some(s),
            Token::Name(name) => Some(name),
            Token::Value(_) => None,
        }
    }

    fn accept(&mut self, word: &str) -> bool {
        let found = self.word() == Some(word);
        self.pos += usize::from(found);
        found
    }

    fn expect(&mut self, symbol: &str) -> Result<(), String> {
        if self.accept(symbol) {
            Ok(())
        } else {
            Err(tr!("'{symbol}' expected", symbol = symbol))
        }
    }

    fn level(&mut self, level: usize) -> Result<Node, String> {
        let Some(operators) = LEVELS.get(level) else {
            return self.unary();
        };
        if level == COMPARISON && self.accept("NOT") {
            let operand = self.level(level)?;
            return Ok(Node::Not(numeric(operand)?));
        }
        let mut left = self.level(level + 1)?;
        while let Some(&(_, op)) = operators.iter().find(|(s, _)| self.word() == Some(*s)) {
            self.pos += 1;
            let right = self.level(level + 1)?;
            if left.is_text() != right.is_text() {
                return Err(mismatch());
            }
            if left.is_text() && level != COMPARISON && op != Op::Add {
                return Err(tr!("a number is expected here, not a string").into());
            }
            left = Node::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Node, String> {
        if self.accept("!") {
            let operand = self.unary()?;
            return Ok(Node::IsZero(numeric(operand)?));
        }
        if self.accept("-") {
            let operand = self.unary()?;
            let zero = Box::new(Node::Value(Value::Number(0.0)));
            return Ok(Node::Binary(Op::Sub, zero, numeric(operand)?));
        }
        self.atom()
    }

    fn atom(&mut self) -> Result<Node, String> {
        let Some(token) = self.tokens.get(self.pos).cloned() else {
            return Err(tr!("incomplete expression").into());
        };
        self.pos += 1;
        match token {
            Token::Value(value) => Ok(Node::Value(value)),
            Token::Symbol("(") => {
                let inside = self.level(0)?;
                self.expect(")")?;
                Ok(inside)
            }
            Token::Symbol("[") => Ok(Node::Byte(self.address("]")?)),
            Token::Name(name) if name == "W" && self.accept("[") => {
                Ok(Node::Word(self.address("]")?))
            }
            Token::Name(name) if name == "PEEK" => {
                self.expect("(")?;
                Ok(Node::Byte(self.address(")")?))
            }
            Token::Name(text) => {
                let name = variable_name(&text)?;
                if !self.accept("(") {
                    return Ok(Node::Variable(name));
                }
                let mut subscripts = Vec::new();
                loop {
                    let subscript = self.level(0)?;
                    subscripts.push(*numeric(subscript)?);
                    if !self.accept(",") {
                        break;
                    }
                }
                self.expect(")")?;
                Ok(Node::Element(name, subscripts))
            }
            token => Err(unexpected(&token)),
        }
    }

    fn address(&mut self, end: &str) -> Result<Box<Node>, String> {
        let address = self.level(0)?;
        self.expect(end)?;
        numeric(address)
    }
}

fn numeric(node: Node) -> Result<Box<Node>, String> {
    if node.is_text() {
        return Err(tr!("a number is expected here, not a string").into());
    }
    Ok(Box::new(node))
}

fn variable_name(text: &str) -> Result<Name, String> {
    let chars: Vec<char> = text.chars().collect();
    // No variable can hold a keyword: the ROM would cut its name.
    if let Some((_, token, len)) = (0..chars.len()).find_map(|i| keyword(&chars[i..], Dialect::V2))
    {
        if len == chars.len() {
            return Err(tr!("{keyword} cannot be used here", keyword = text));
        }
        return Err(tr!(
            "no variable can be named {name}: it contains the keyword {keyword}",
            name = text,
            keyword = KEYWORDS[usize::from(token - 0x80)]
        ));
    }
    let (kind, name) = match text.as_bytes() {
        [name @ .., b'$'] => (Kind::Text, name),
        [name @ .., b'%'] => (Kind::Integer, name),
        name => (Kind::Float, name),
    };
    let char_at = |i: usize| name.get(i).copied().unwrap_or(0);
    Ok(Name {
        chars: [char_at(0), char_at(1)],
        kind,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Memory of `SC=-2.5`, `N%=-3`, `A$="HI"`, then `DIM T%(1,2)` with
    /// `T%(1,2)=7`; 12:34:56 on the clock.
    fn bytes(address: u16) -> u8 {
        const VALUES: [u8; 21] = [
            b'S',
            b'C',
            0x82,
            0xa0,
            0,
            0,
            0, //
            b'N' | 0x80,
            0x80,
            0xff,
            0xfd,
            0,
            0,
            0, //
            b'A',
            0x80,
            2,
            0x00,
            0x30,
            0,
            0,
        ];
        const ARRAY: [u8; 9] = [b'T' | 0x80, 0x80, 21, 0, 2, 0, 3, 0, 2];
        match address {
            0x2d => 0x00,
            0x2e | 0x30 | 0x32 => 0x10,
            0x2f => 21,
            0x31 => 42,
            0xa0 => 0x29,
            0xa1 => 0x78,
            0xa2 => 0x40,
            0x1000..=0x1014 => VALUES[usize::from(address - 0x1000)],
            0x1015..=0x101d => ARRAY[usize::from(address - 0x1015)],
            0x1029 => 7,
            0x3000 => b'H',
            0x3001 => b'I',
            828 => 0x34,
            829 => 0x12,
            _ => 0,
        }
    }

    /// The same bytes for the processor and in the RAM (kept until the end of
    /// the tests).
    fn v2(cpu: &dyn Fn(u16) -> u8) -> Memory<'_> {
        Memory {
            dialect: Dialect::V2,
            cpu,
            ram: Box::leak(Box::new(std::array::from_fn(|a| cpu(a as u16)))),
        }
    }

    fn shows(text: &str) -> String {
        watch(text, v2(&bytes)).unwrap()
    }

    #[test]
    fn variables_and_arrays() {
        assert_eq!(shows("SC"), "-2.5");
        assert_eq!(shows("screw"), "-2.5", "two characters count");
        assert_eq!(shows("n%"), "-3");
        assert_eq!(shows("A$"), "\"HI\"");
        assert_eq!(shows("T%(1,2)"), "7");
        assert_eq!(shows("T%(1,-N%-1)"), "7");
        assert_eq!(shows("T%(0, 2)"), "0");
        assert_eq!(shows("N"), "0 (not defined)");
        assert_eq!(shows("B$"), "\"\" (not defined)");
        assert_eq!(shows("U(3)"), "0 (not defined)");
        assert_eq!(shows("TI$"), "\"123456\"");
        assert_eq!(shows("ST"), "0");
    }

    #[test]
    fn memory_is_still_readable() {
        assert_eq!(shows("$033C"), "$033C: $34 (52)");
        assert_eq!(shows("828,w"), "$033C: $1234 (4660)");
        assert_eq!(shows("828,2"), "$033C: 34 12");
        assert_eq!(shows("PEEK(828)+1"), "53");
        assert_eq!(shows("w[828]"), "4660");
    }

    #[test]
    fn expressions() {
        assert_eq!(shows("1+2*3"), "7");
        assert_eq!(shows("N%=-3 AND A$=\"hi\""), "-1");
        assert_eq!(shows("NOT SC=0"), "-1");
        assert_eq!(shows("[828] & $0f == 4"), "-1");
        assert_eq!(shows("!(n% < 0) || a$ <> \"HI\""), "0");
        assert_eq!(shows("A$+\"{CLR}{SHIFT-A}\""), "\"HI{CLR}{SHIFT-A}\"");
        assert_eq!(shows("1/3"), "0.333333333");
        assert_eq!(shows("999999999"), "999999999");
        assert_eq!(shows("1E9"), "1E+09");
        assert_eq!(shows(".001"), "1E-03");
        assert_eq!(shows("100"), "100");
    }

    #[test]
    fn errors_are_explained() {
        let err = |t: &str| watch(t, v2(&bytes)).unwrap_err();
        assert_eq!(
            err("SCORE"),
            "no variable can be named SCORE: it contains the keyword OR"
        );
        assert_eq!(err("LEN(A$)"), "LEN cannot be used here");
        assert_eq!(err("A$=1"), "a string and a number cannot be combined");
        assert_eq!(err("-A$"), "a number is expected here, not a string");
        assert_eq!(err("T%(2,0)"), "array subscript out of range");
        assert_eq!(err("T%(1)"), "the array has 2 dimension(s)");
        assert_eq!(err("SC="), "incomplete expression");
        assert_eq!(err("T%(1"), "')' expected");
        assert_eq!(err("SC 5"), "unexpected '5'");
        assert_eq!(err("SC,99"), "unexpected ','");
        assert_eq!(err(""), "empty expression");
        assert!(Condition::parse("A$").is_err());
    }

    #[test]
    fn conditions() {
        let is_true = |t: &str| Condition::parse(t).unwrap().is_true(v2(&bytes));
        assert!(is_true("N% == -3"));
        assert!(!is_true("N% > 0"));
        assert!(is_true("T%(5,5)=1"), "impossible to compute: stop");
        assert!(!is_true("N%=0 && T%(5,5)=1"));
        let either = Condition::parse("SC=0").unwrap();
        let either = either.or(Condition::parse("A$=\"HI\"").unwrap());
        assert!(either.is_true(v2(&bytes)));
        assert_eq!(either.text(), "(SC=0) || (A$=\"HI\")");
    }

    /// Nothing loaded, or anything at all in the memory: no endless search.
    #[test]
    fn any_memory_is_read() {
        assert_eq!(watch("A(1)", v2(&|_| 0)), Ok("0 (not defined)".into()));
        for fill in [1, 4, 0x80, 0xff] {
            let _ = watch("A", v2(&|_| fill));
            let _ = watch("A(1)", v2(&|_| fill));
            let _ = watch("A$(1)", v2(&|a| if a > 0x100 { fill } else { a as u8 }));
        }
    }
}
