//! Reads the KickAss symbol file (`-symbolfile`).
//!
//! Recognised lines: `.label name=$813` and `.const name=12`. Namespaces
//! (`.namespace x {` … `}`) and labels with a scope (`.label x=$813 {` … `}`)
//! prefix the names: `x.name`.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    pub value: i64,
    /// `true` for a label (address), `false` for a constant.
    pub is_label: bool,
}

pub fn parse_symbols(text: &str) -> Vec<Symbol> {
    let mut namespaces: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix(".namespace") {
            namespaces.push(rest.trim().trim_end_matches('{').trim().to_owned());
            continue;
        }
        if line == "}" {
            namespaces.pop();
            continue;
        }
        let (is_label, rest) = if let Some(r) = line.strip_prefix(".label ") {
            (true, r)
        } else if let Some(r) = line.strip_prefix(".const ") {
            (false, r)
        } else {
            continue;
        };
        let Some((name, value)) = rest.split_once('=') else {
            continue;
        };
        let (value, scoped) = match value.trim().strip_suffix('{') {
            Some(v) => (v.trim(), true),
            None => (value.trim(), false),
        };
        let number = parse_number(value);
        let mut full = namespaces.join(".");
        if !full.is_empty() {
            full.push('.');
        }
        full.push_str(name.trim());
        if let Some(value) = number {
            out.push(Symbol {
                name: full,
                value,
                is_label,
            });
        }
        if scoped {
            namespaces.push(name.trim().to_owned());
        }
    }
    out
}

fn parse_number(s: &str) -> Option<i64> {
    if let Some(hex) = s.strip_prefix('$') {
        i64::from_str_radix(hex, 16).ok()
    } else if let Some(bin) = s.strip_prefix('%') {
        i64::from_str_radix(bin, 2).ok()
    } else {
        s.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_with_a_scope() {
        let text = ".label start=$810 {\n  .label inner=$812\n}\n.label end=$900\n";
        let names: Vec<_> = parse_symbols(text)
            .into_iter()
            .map(|s| (s.name, s.value))
            .collect();
        let expected = [("start", 0x810), ("start.inner", 0x812), ("end", 0x900)];
        assert_eq!(names, expected.map(|(n, v)| (n.to_owned(), v)));
    }

    #[test]
    fn labels_constants_namespaces() {
        let text = ".label start=$80e\n.const LIVES=3\n.namespace music {\n.label play=$1003\n}\n.label end=$900\n.var ignored=1\n";
        let s = parse_symbols(text);
        assert_eq!(
            s,
            vec![
                Symbol {
                    name: "start".into(),
                    value: 0x80e,
                    is_label: true
                },
                Symbol {
                    name: "LIVES".into(),
                    value: 3,
                    is_label: false
                },
                Symbol {
                    name: "music.play".into(),
                    value: 0x1003,
                    is_label: true
                },
                Symbol {
                    name: "end".into(),
                    value: 0x900,
                    is_label: true
                },
            ]
        );
    }
}
