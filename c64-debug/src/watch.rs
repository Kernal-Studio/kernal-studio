//! Watched variables.
//!
//! - `counter` or `$0830`: the byte at that address;
//! - `ptr,w`: the word (little endian); `table,8`: 8 bytes (16 at most);
//! - any other expression (see [`crate::expr`]): its value, for example
//!   `x`, `[ptr] + 1`, `w[ptr]`.

use c64_i18n::tr;

use crate::{Expr, Registers, SymbolTable};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchValue {
    /// Bytes from an address.
    Bytes(u16, Vec<u8>),
    /// Word at an address.
    Word(u16, u16),
    /// Value of an expression.
    Value(u16),
}

impl WatchValue {
    /// Text shown: `$0830: $03 (3)`, `$00FB: $0400 (1024)` (the French
    /// catalog adds a space before the colon).
    pub fn display(&self) -> String {
        match self {
            WatchValue::Bytes(addr, bytes) if bytes.len() == 1 => {
                tr!(
                    "{address}: {value}",
                    address = format!("${addr:04X}"),
                    value = format!("${:02X} ({})", bytes[0], bytes[0])
                )
            }
            WatchValue::Bytes(addr, bytes) => {
                let hex: Vec<String> = bytes.iter().map(|b| format!("{b:02X}")).collect();
                tr!(
                    "{address}: {value}",
                    address = format!("${addr:04X}"),
                    value = hex.join(" ")
                )
            }
            WatchValue::Word(addr, w) => tr!(
                "{address}: {value}",
                address = format!("${addr:04X}"),
                value = format!("${w:04X} ({w})")
            ),
            WatchValue::Value(v) => format!("${v:04X} ({v})"),
        }
    }
}

/// Evaluates a watched variable.
pub fn eval_watch(
    text: &str,
    symbols: &SymbolTable,
    regs: &Registers,
    peek: &dyn Fn(u16) -> u8,
) -> Result<WatchValue, String> {
    let text = text.trim();
    let (base, size) = match text.rsplit_once(',') {
        Some((base, suffix)) => {
            let suffix = suffix.trim();
            let size = if suffix.eq_ignore_ascii_case("w") {
                Size::Word
            } else {
                match suffix.parse::<u16>() {
                    Ok(n @ 1..=16) => Size::Bytes(n),
                    _ => {
                        return Err(tr!(
                            "',{suffix}': expected ,w or ,1 to ,16",
                            suffix = suffix
                        ));
                    }
                }
            };
            (base.trim(), Some(size))
        }
        None => (text, None),
    };
    // A symbol name or a $hex address: the memory at that place.
    let addr = symbols.value_of(base).or_else(|| {
        base.strip_prefix('$')
            .and_then(|h| u16::from_str_radix(h, 16).ok())
    });
    let addr = match (addr, size) {
        (Some(a), _) => a,
        (None, None) => {
            return Ok(WatchValue::Value(
                Expr::parse(base, symbols)?.eval(regs, peek),
            ));
        }
        // `expression,w`: computed address.
        (None, Some(_)) => Expr::parse(base, symbols)?.eval(regs, peek),
    };
    Ok(match size.unwrap_or(Size::Bytes(1)) {
        Size::Word => WatchValue::Word(
            addr,
            u16::from_le_bytes([peek(addr), peek(addr.wrapping_add(1))]),
        ),
        Size::Bytes(n) => {
            WatchValue::Bytes(addr, (0..n).map(|i| peek(addr.wrapping_add(i))).collect())
        }
    })
}

#[derive(Clone, Copy)]
enum Size {
    Word,
    Bytes(u16),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watches() {
        let syms = SymbolTable::new([("counter", 0x0830, true), ("ptr", 0xfb, true)]);
        let mem = |a: u16| match a {
            0x0830 => 3,
            0x0831 => 4,
            0xfb => 0x00,
            0xfc => 0x04,
            _ => 0,
        };
        let regs = Registers {
            x: 7,
            ..Default::default()
        };
        let w = |t: &str| eval_watch(t, &syms, &regs, &mem);
        assert_eq!(w("counter"), Ok(WatchValue::Bytes(0x0830, vec![3])));
        assert_eq!(w("counter").unwrap().display(), "$0830: $03 (3)");
        assert_eq!(w("ptr,w").unwrap().display(), "$00FB: $0400 (1024)");
        assert_eq!(w("counter,3").unwrap().display(), "$0830: 03 04 00");
        assert_eq!(w("$0830"), Ok(WatchValue::Bytes(0x0830, vec![3])));
        assert_eq!(w("x"), Ok(WatchValue::Value(7)));
        assert_eq!(w("[counter] + x").unwrap().display(), "$000A (10)");
        assert_eq!(w("counter+1,w"), Ok(WatchValue::Word(0x0831, 4)));
        assert!(w("counter,99").is_err());
        assert!(w("nowhere").is_err());
    }
}
