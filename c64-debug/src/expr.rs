//! Debugger expressions: breakpoint conditions and watched variables.
//!
//! Syntax:
//! - numbers: `10` (decimal), `$0F` (hexadecimal), `%1010` (binary);
//! - registers `A X Y SP PC P` and flags `C Z I D V N` (0 or 1), in upper
//!   or lower case;
//! - symbols of the build: their value (the address of a label);
//! - memory: `[address]` for a byte, `w[address]` for a word (little
//!   endian), for example `[counter]`, `[$d020]`, `w[ptr]`;
//! - operators, from lowest to highest precedence: `||`, `&&`,
//!   `== != < <= > >=`, `|`, `^`, `&`, `+ -`, then `!` (not) and parentheses.
//!
//! A condition is true when its value is not zero.

use c64_i18n::tr;

use crate::SymbolTable;

/// Processor registers as seen by an expression.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Registers {
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub sp: u8,
    pub pc: u16,
    pub p: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reg {
    A,
    X,
    Y,
    Sp,
    Pc,
    P,
    /// Flag: bit number in P.
    Flag(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    BitOr,
    BitXor,
    BitAnd,
    Add,
    Sub,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Node {
    Num(u16),
    Reg(Reg),
    Byte(Box<Node>),
    Word(Box<Node>),
    Not(Box<Node>),
    Bin(Op, Box<Node>, Box<Node>),
}

/// A parsed expression (symbols already replaced by their value).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expr {
    root: Node,
    text: String,
}

impl Expr {
    pub fn parse(text: &str, symbols: &SymbolTable) -> Result<Expr, String> {
        let tokens = tokenize(text)?;
        if tokens.is_empty() {
            return Err(tr!("empty expression").into());
        }
        let mut p = Parser {
            tokens,
            pos: 0,
            symbols,
        };
        let root = p.or()?;
        if let Some(t) = p.tokens.get(p.pos) {
            return Err(tr!("unexpected '{token}'", token = t.text()));
        }
        Ok(Expr {
            root,
            text: text.trim().to_owned(),
        })
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// 16-bit value (computations wrap around modulo 65,536).
    pub fn eval(&self, regs: &Registers, peek: &dyn Fn(u16) -> u8) -> u16 {
        eval(&self.root, regs, peek)
    }

    pub fn is_true(&self, regs: &Registers, peek: &dyn Fn(u16) -> u8) -> bool {
        self.eval(regs, peek) != 0
    }

    /// Several conditions on the same address: either one.
    pub fn or(self, other: Expr) -> Expr {
        Expr {
            text: format!("({}) || ({})", self.text, other.text),
            root: Node::Bin(Op::Or, Box::new(self.root), Box::new(other.root)),
        }
    }
}

fn eval(node: &Node, r: &Registers, peek: &dyn Fn(u16) -> u8) -> u16 {
    match node {
        Node::Num(n) => *n,
        Node::Reg(reg) => match reg {
            Reg::A => r.a as u16,
            Reg::X => r.x as u16,
            Reg::Y => r.y as u16,
            Reg::Sp => r.sp as u16,
            Reg::Pc => r.pc,
            Reg::P => r.p as u16,
            Reg::Flag(bit) => ((r.p >> bit) & 1) as u16,
        },
        Node::Byte(a) => peek(eval(a, r, peek)) as u16,
        Node::Word(a) => {
            let addr = eval(a, r, peek);
            u16::from_le_bytes([peek(addr), peek(addr.wrapping_add(1))])
        }
        Node::Not(a) => (eval(a, r, peek) == 0) as u16,
        Node::Bin(op, a, b) => {
            let x = eval(a, r, peek);
            // Short-circuit for || and &&.
            match op {
                Op::Or if x != 0 => return 1,
                Op::And if x == 0 => return 0,
                _ => {}
            }
            let y = eval(b, r, peek);
            match op {
                Op::Or | Op::And => (y != 0) as u16,
                Op::Eq => (x == y) as u16,
                Op::Ne => (x != y) as u16,
                Op::Lt => (x < y) as u16,
                Op::Le => (x <= y) as u16,
                Op::Gt => (x > y) as u16,
                Op::Ge => (x >= y) as u16,
                Op::BitOr => x | y,
                Op::BitXor => x ^ y,
                Op::BitAnd => x & y,
                Op::Add => x.wrapping_add(y),
                Op::Sub => x.wrapping_sub(y),
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Num(u16),
    Name(String),
    Sym(&'static str),
}

impl Token {
    fn text(&self) -> String {
        match self {
            Token::Num(n) => n.to_string(),
            Token::Name(s) => s.clone(),
            Token::Sym(s) => (*s).to_owned(),
        }
    }
}

const SYMBOLS: [&str; 19] = [
    "||", "&&", "==", "!=", "<=", ">=", "<", ">", "|", "^", "&", "+", "-", "!", "(", ")", "[", "]",
    "=",
];

fn tokenize(text: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        let word_end = |from: usize, ok: &dyn Fn(char) -> bool| {
            let mut j = from;
            while j < chars.len() && ok(chars[j]) {
                j += 1;
            }
            j
        };
        if c == '$' || c == '%' || c.is_ascii_digit() {
            let (radix, start) = match c {
                '$' => (16, i + 1),
                '%' => (2, i + 1),
                _ => (10, i),
            };
            let end = word_end(start, &|c| c.is_ascii_alphanumeric());
            let digits: String = chars[start..end].iter().collect();
            let n = u32::from_str_radix(&digits, radix)
                .ok()
                .filter(|&n| n <= 0xffff)
                .ok_or_else(|| {
                    tr!(
                        "invalid number '{number}'",
                        number = text_of(&chars, i, end)
                    )
                })?;
            out.push(Token::Num(n as u16));
            i = end;
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let end = word_end(i, &|c| c.is_alphanumeric() || c == '_' || c == '.');
            out.push(Token::Name(chars[i..end].iter().collect()));
            i = end;
            continue;
        }
        let rest: String = chars[i..chars.len().min(i + 2)].iter().collect();
        let Some(sym) = SYMBOLS.iter().find(|s| rest.starts_with(**s)) else {
            return Err(tr!("unexpected character '{character}'", character = c));
        };
        if *sym == "=" {
            return Err(tr!("'=' alone: to compare, write '=='").into());
        }
        out.push(Token::Sym(sym));
        i += sym.len();
    }
    Ok(out)
}

fn text_of(chars: &[char], from: usize, to: usize) -> String {
    chars[from..to].iter().collect()
}

struct Parser<'a> {
    tokens: Vec<Token>,
    pos: usize,
    symbols: &'a SymbolTable,
}

impl Parser<'_> {
    fn peek_sym(&self) -> Option<&'static str> {
        match self.tokens.get(self.pos) {
            Some(Token::Sym(s)) => Some(s),
            _ => None,
        }
    }

    fn eat(&mut self, sym: &str) -> bool {
        if self.peek_sym() == Some(sym) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, sym: &str) -> Result<(), String> {
        if self.eat(sym) {
            Ok(())
        } else {
            Err(tr!("'{symbol}' expected", symbol = sym))
        }
    }

    /// Generic level: operands of `next` separated by the operators `ops`.
    fn level(
        &mut self,
        ops: &[(&str, Op)],
        next: fn(&mut Self) -> Result<Node, String>,
        chain: bool,
    ) -> Result<Node, String> {
        let mut left = next(self)?;
        loop {
            let Some(&(_, op)) = ops.iter().find(|(s, _)| Some(*s) == self.peek_sym()) else {
                return Ok(left);
            };
            self.pos += 1;
            let right = next(self)?;
            left = Node::Bin(op, Box::new(left), Box::new(right));
            if !chain {
                return Ok(left);
            }
        }
    }

    fn or(&mut self) -> Result<Node, String> {
        self.level(&[("||", Op::Or)], Self::and, true)
    }

    fn and(&mut self) -> Result<Node, String> {
        self.level(&[("&&", Op::And)], Self::cmp, true)
    }

    fn cmp(&mut self) -> Result<Node, String> {
        self.level(
            &[
                ("==", Op::Eq),
                ("!=", Op::Ne),
                ("<=", Op::Le),
                (">=", Op::Ge),
                ("<", Op::Lt),
                (">", Op::Gt),
            ],
            Self::bit_or,
            false,
        )
    }

    fn bit_or(&mut self) -> Result<Node, String> {
        self.level(&[("|", Op::BitOr)], Self::bit_xor, true)
    }

    fn bit_xor(&mut self) -> Result<Node, String> {
        self.level(&[("^", Op::BitXor)], Self::bit_and, true)
    }

    fn bit_and(&mut self) -> Result<Node, String> {
        self.level(&[("&", Op::BitAnd)], Self::sum, true)
    }

    fn sum(&mut self) -> Result<Node, String> {
        self.level(&[("+", Op::Add), ("-", Op::Sub)], Self::unary, true)
    }

    fn unary(&mut self) -> Result<Node, String> {
        if self.eat("!") {
            return Ok(Node::Not(Box::new(self.unary()?)));
        }
        if self.eat("-") {
            let v = self.unary()?;
            return Ok(Node::Bin(Op::Sub, Box::new(Node::Num(0)), Box::new(v)));
        }
        self.atom()
    }

    fn atom(&mut self) -> Result<Node, String> {
        let Some(token) = self.tokens.get(self.pos).cloned() else {
            return Err(tr!("incomplete expression").into());
        };
        self.pos += 1;
        match token {
            Token::Num(n) => Ok(Node::Num(n)),
            Token::Sym("(") => {
                let e = self.or()?;
                self.expect(")")?;
                Ok(e)
            }
            Token::Sym("[") => {
                let e = self.or()?;
                self.expect("]")?;
                Ok(Node::Byte(Box::new(e)))
            }
            Token::Name(name) if name.eq_ignore_ascii_case("w") && self.eat("[") => {
                let e = self.or()?;
                self.expect("]")?;
                Ok(Node::Word(Box::new(e)))
            }
            Token::Name(name) => {
                if let Some(reg) = register(&name) {
                    return Ok(Node::Reg(reg));
                }
                self.symbols
                    .value_of(&name)
                    .map(Node::Num)
                    .ok_or_else(|| tr!("unknown symbol '{name}'", name = name))
            }
            Token::Sym(s) => Err(tr!("unexpected '{token}'", token = s)),
        }
    }
}

fn register(name: &str) -> Option<Reg> {
    Some(match name.to_ascii_uppercase().as_str() {
        "A" => Reg::A,
        "X" => Reg::X,
        "Y" => Reg::Y,
        "SP" => Reg::Sp,
        "PC" => Reg::Pc,
        "P" => Reg::P,
        "C" => Reg::Flag(0),
        "Z" => Reg::Flag(1),
        "I" => Reg::Flag(2),
        "D" => Reg::Flag(3),
        "V" => Reg::Flag(6),
        "N" => Reg::Flag(7),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn syms() -> SymbolTable {
        SymbolTable::new([
            ("counter", 0x0830, true),
            ("ptr", 0xfb, true),
            ("MAX", 10, false),
        ])
    }

    fn mem(addr: u16) -> u8 {
        match addr {
            0x0830 => 3,
            0xfb => 0x00,
            0xfc => 0x04,
            0xd020 => 0xfe,
            _ => 0,
        }
    }

    fn eval(text: &str) -> u16 {
        let regs = Registers {
            a: 0x10,
            x: 5,
            y: 0,
            sp: 0xf6,
            pc: 0x0812,
            p: 0b0000_0011, // C and Z
        };
        Expr::parse(text, &syms()).unwrap().eval(&regs, &mem)
    }

    #[test]
    fn registers_flags_and_numbers() {
        assert_eq!(eval("x == 5"), 1);
        assert_eq!(eval("A == $10 && X < 10"), 1);
        assert_eq!(eval("a == 16"), 1);
        assert_eq!(eval("y != 0 || c"), 1);
        assert_eq!(eval("z && !n"), 1);
        assert_eq!(eval("pc"), 0x0812);
        assert_eq!(eval("p & %10"), 2);
        assert_eq!(eval("sp + 2"), 0xf8);
    }

    #[test]
    fn memory_and_symbols() {
        assert_eq!(eval("[counter]"), 3);
        assert_eq!(eval("[counter] == 3"), 1);
        assert_eq!(eval("[counter + 1]"), 0);
        assert_eq!(eval("counter"), 0x0830);
        assert_eq!(eval("w[ptr]"), 0x0400);
        assert_eq!(eval("([$d020] & $0f) == 14"), 1);
        assert_eq!(eval("[counter] >= MAX"), 0);
        assert_eq!(eval("x + 1 == 6"), 1, "+ before ==");
    }

    #[test]
    fn errors_are_explained() {
        let err = |t: &str| Expr::parse(t, &syms()).unwrap_err();
        assert_eq!(err("x = 5"), "'=' alone: to compare, write '=='");
        assert_eq!(err("[counter"), "']' expected");
        assert_eq!(err("nowhere == 1"), "unknown symbol 'nowhere'");
        assert_eq!(err("x =="), "incomplete expression");
        assert_eq!(err(""), "empty expression");
        assert_eq!(err("$10000"), "invalid number '$10000'");
        assert_eq!(err("x 5"), "unexpected '5'");
    }

    #[test]
    fn combined_conditions() {
        let s = syms();
        let a = Expr::parse("x == 1", &s).unwrap();
        let b = Expr::parse("x == 5", &s).unwrap();
        let regs = Registers {
            x: 5,
            ..Default::default()
        };
        assert!(a.or(b).is_true(&regs, &mem));
    }
}
