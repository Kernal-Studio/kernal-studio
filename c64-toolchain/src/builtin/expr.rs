//! Expressions: numbers, symbols and operators.
//!
//! Same values as KickAss: the arithmetic is done on floating-point numbers
//! (`7/2*2` is 7) and truncated at the end; `<` and `>` apply to everything
//! on their right (`>$1200+$100` is `$13`). Operators, from the loosest to
//! the tightest: `|`, `^`, `&`, `<< >>`, `+ -`, `* /`, unary `-`.

use c64_i18n::tr;

use super::lexer::Pos;

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number(f64),
    Symbol(String, Pos),
    /// `*`: address of the statement.
    Pc,
    Neg(Box<Expr>),
    Low(Box<Expr>),
    High(Box<Expr>),
    Binary(&'static str, Box<Expr>, Box<Expr>, Pos),
}

/// Why an expression has no value.
#[derive(Debug, Clone, PartialEq)]
pub enum EvalError {
    /// A symbol is not known yet (first pass).
    Unresolved,
    /// The cause is already reported elsewhere.
    Reported,
    At(Pos, String),
}

/// Values beyond this are refused: the assembler only handles 16-bit
/// addresses, and KickAss has its own rules for very large numbers.
const LIMIT: f64 = 4_294_967_296.0;

/// Precedence of a binary operator; `None` if it is not one.
pub fn precedence(op: &str) -> Option<u8> {
    Some(match op {
        "|" => 1,
        "^" => 2,
        "&" => 3,
        "<<" | ">>" => 4,
        "+" | "-" => 5,
        "*" | "/" => 6,
        _ => return None,
    })
}

impl Expr {
    /// Value, `symbol` giving that of each name.
    pub fn eval(
        &self,
        pc: u16,
        symbol: &mut dyn FnMut(&str, Pos) -> Result<f64, EvalError>,
    ) -> Result<f64, EvalError> {
        Ok(match self {
            Self::Number(n) => *n,
            Self::Pc => f64::from(pc),
            Self::Symbol(name, pos) => symbol(name, *pos)?,
            Self::Neg(e) => -e.eval(pc, symbol)?,
            Self::Low(e) => ((e.eval(pc, symbol)? as i64) & 0xff) as f64,
            Self::High(e) => (((e.eval(pc, symbol)? as i64) >> 8) & 0xff) as f64,
            Self::Binary(op, a, b, pos) => {
                let (a, b) = (a.eval(pc, symbol)?, b.eval(pc, symbol)?);
                let (ia, ib) = (a as i64, b as i64);
                let v = match *op {
                    "+" => a + b,
                    "-" => a - b,
                    "*" => a * b,
                    "/" if b == 0.0 => {
                        return Err(EvalError::At(*pos, tr!("Division by zero").into()));
                    }
                    "/" => a / b,
                    "&" => (ia & ib) as f64,
                    "|" => (ia | ib) as f64,
                    "^" => (ia ^ ib) as f64,
                    _ if !(0..32).contains(&ib) => {
                        return Err(EvalError::At(
                            *pos,
                            tr!("Shift by {n}: 0 to 31 expected", n = ib),
                        ));
                    }
                    "<<" => (ia << ib) as f64,
                    _ => (ia >> ib) as f64,
                };
                if v.abs() > LIMIT {
                    return Err(EvalError::At(*pos, tr!("Number too large").into()));
                }
                v
            }
        })
    }

    /// Position of the first use of the symbol `name`.
    pub fn find(&self, name: &str) -> Option<Pos> {
        match self {
            Self::Symbol(n, pos) => (n == name).then_some(*pos),
            Self::Number(_) | Self::Pc => None,
            Self::Neg(e) | Self::Low(e) | Self::High(e) => e.find(name),
            Self::Binary(_, a, b, _) => a.find(name).or_else(|| b.find(name)),
        }
    }
}
