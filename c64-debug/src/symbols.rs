//! Symbol table of a program (labels and constants), to show names instead
//! of addresses and to accept a name wherever an address is typed.

use std::collections::{BTreeMap, HashMap};

/// Largest offset accepted to name an address `label+n` in the disassembly
/// (`STA table+1`, self-modifying code).
const MAX_OFFSET: u16 = 2;

#[derive(Debug, Clone, Default)]
pub struct SymbolTable {
    /// Labels by address; the first one declared is the name shown.
    labels: BTreeMap<u16, Vec<String>>,
    /// All values by name (labels and 16-bit constants).
    by_name: HashMap<String, u16>,
}

impl SymbolTable {
    /// `symbols`: (name, value, is a label). Values outside 0..=$FFFF are
    /// ignored; constants are only used for lookup by name.
    pub fn new<'a>(symbols: impl IntoIterator<Item = (&'a str, i64, bool)>) -> Self {
        let mut table = Self::default();
        for (name, value, is_label) in symbols {
            let Ok(value) = u16::try_from(value) else {
                continue;
            };
            if is_label {
                table.labels.entry(value).or_default().push(name.to_owned());
            }
            table.by_name.entry(name.to_owned()).or_insert(value);
        }
        table
    }

    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }

    /// Name of the label at this exact address.
    pub fn label_at(&self, addr: u16) -> Option<&str> {
        self.labels.get(&addr).map(|names| names[0].as_str())
    }

    /// All the labels at this address.
    pub fn labels_at(&self, addr: u16) -> &[String] {
        self.labels.get(&addr).map_or(&[], |n| n.as_slice())
    }

    /// Labels in `range` (increasing addresses).
    pub fn labels_in(
        &self,
        range: std::ops::RangeInclusive<u16>,
    ) -> impl Iterator<Item = (u16, &str)> {
        self.labels
            .range(range)
            .map(|(&a, names)| (a, names[0].as_str()))
    }

    /// Name for an operand address: `name` or `name+n` (n ≤ 2).
    pub fn name_for(&self, addr: u16) -> Option<String> {
        let (&base, names) = self
            .labels
            .range(addr.saturating_sub(MAX_OFFSET)..=addr)
            .next_back()?;
        let name = &names[0];
        Some(match addr - base {
            0 => name.clone(),
            n => format!("{name}+{n}"),
        })
    }

    /// Address of a typed text: symbol name (with an optional `+n` or `-n`),
    /// `$C000`, `C000` (hexadecimal) or `49152` preceded by `#`. A name wins
    /// over hexadecimal (`fade` is a name if it exists).
    pub fn resolve(&self, text: &str) -> Option<u16> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        // Offset at the end of the text: "name+3", "$c000-1".
        if let Some(i) = text.rfind(['+', '-']).filter(|&i| i > 0) {
            let (base, offset) = text.split_at(i);
            if let (Some(base), Some(n)) = (self.resolve(base), parse_number(&offset[1..])) {
                return Some(if offset.starts_with('+') {
                    base.wrapping_add(n)
                } else {
                    base.wrapping_sub(n)
                });
            }
        }
        if let Some(&v) = self.by_name.get(text) {
            return Some(v);
        }
        parse_number(text)
    }

    /// Value of a symbol (label or constant).
    pub fn value_of(&self, name: &str) -> Option<u16> {
        self.by_name.get(name).copied()
    }

    /// Names starting with `prefix` (completion), sorted.
    pub fn names_starting_with(&self, prefix: &str) -> Vec<(&str, u16)> {
        let mut out: Vec<_> = self
            .by_name
            .iter()
            .filter(|(n, _)| n.starts_with(prefix))
            .map(|(n, &v)| (n.as_str(), v))
            .collect();
        out.sort();
        out
    }
}

/// `$C000` or `C000` in hexadecimal, `#49152` in decimal, `%1010` in binary.
fn parse_number(s: &str) -> Option<u16> {
    let s = s.trim();
    if let Some(dec) = s.strip_prefix('#') {
        dec.parse().ok()
    } else if let Some(bin) = s.strip_prefix('%') {
        u16::from_str_radix(bin, 2).ok()
    } else {
        u16::from_str_radix(s.strip_prefix('$').unwrap_or(s), 16).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> SymbolTable {
        SymbolTable::new([
            ("start", 0x080e, true),
            ("colors", 0x0826, true),
            ("fade", 0x0900, true),
            ("music.play", 0x1003, true),
            ("alias", 0x0826, true),
            ("LIVES", 3, false),
            ("big", 0x12345, true),
        ])
    }

    #[test]
    fn names_for_addresses() {
        let t = table();
        assert_eq!(t.label_at(0x0826), Some("colors"));
        assert_eq!(t.labels_at(0x0826), ["colors", "alias"]);
        assert_eq!(t.name_for(0x0826).as_deref(), Some("colors"));
        assert_eq!(t.name_for(0x0828).as_deref(), Some("colors+2"));
        assert_eq!(t.name_for(0x0829), None);
        assert_eq!(t.name_for(3), None, "constants do not name addresses");
        assert_eq!(
            t.labels_in(0x0800..=0x0900).collect::<Vec<_>>(),
            vec![(0x080e, "start"), (0x0826, "colors"), (0x0900, "fade")]
        );
    }

    #[test]
    fn resolving_typed_text() {
        let t = table();
        assert_eq!(t.resolve("start"), Some(0x080e));
        assert_eq!(t.resolve(" music.play "), Some(0x1003));
        assert_eq!(t.resolve("colors+3"), Some(0x0829));
        assert_eq!(t.resolve("start-$e"), Some(0x0800));
        assert_eq!(
            t.resolve("fade"),
            Some(0x0900),
            "the name before hexadecimal"
        );
        assert_eq!(t.resolve("$fade"), Some(0xfade));
        assert_eq!(t.resolve("d020"), Some(0xd020));
        assert_eq!(t.resolve("#49152"), Some(0xc000));
        assert_eq!(t.resolve("LIVES"), Some(3));
        assert_eq!(t.resolve("big"), None);
        assert_eq!(t.resolve("nowhere"), None);
        assert_eq!(t.resolve(""), None);
        assert_eq!(t.names_starting_with("co"), vec![("colors", 0x0826)]);
    }
}
