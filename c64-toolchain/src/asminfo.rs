//! Reads the KickAss `-asminfo` file.
//!
//! Format (sections in brackets, fields separated by `;`):
//!
//! ```text
//! [errors]
//! Error;4,7,4,13,0;Unknown symbol 'nowhere'
//! [files]
//! 0;/path/to/lib.asm
//! ```
//!
//! The range is `start line, start column, end line, end column, file`.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::{Diagnostic, Severity};

pub fn parse_asminfo(text: &str) -> Vec<Diagnostic> {
    let mut section = "";
    let mut raw = Vec::new();
    let mut files = HashMap::new();
    for line in text.lines() {
        let line = line.trim_end();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = match name {
                "errors" => "errors",
                "files" => "files",
                _ => "",
            };
            continue;
        }
        match section {
            "errors" => {
                let mut parts = line.splitn(3, ';');
                let (Some(level), Some(range), Some(message)) =
                    (parts.next(), parts.next(), parts.next())
                else {
                    continue;
                };
                let severity = if level.eq_ignore_ascii_case("warning") {
                    Severity::Warning
                } else {
                    Severity::Error
                };
                let nums: Vec<i64> = range
                    .split(',')
                    .map(|n| n.trim().parse().unwrap_or(-1))
                    .collect();
                let get = |i: usize| nums.get(i).copied().unwrap_or(-1);
                raw.push((severity, get(0), get(1), get(4), message.to_owned()));
            }
            "files" => {
                if let Some((index, path)) = line.split_once(';')
                    && let Ok(index) = index.trim().parse::<i64>()
                {
                    files.insert(index, PathBuf::from(path));
                }
            }
            _ => {}
        }
    }
    raw.into_iter()
        .map(|(severity, line, column, file, message)| Diagnostic {
            severity,
            file: files.get(&file).cloned(),
            line: line.max(0) as usize,
            column: column.max(0) as usize,
            message,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_with_files() {
        let text = "[errors]\nError;4,7,4,13,1;Unknown symbol 'nowhere'\n\
                    Warning;2,1,2,8,0;Something odd\n[files]\n0;/p/main.asm\n1;/p/sub/lib.asm\n";
        let d = parse_asminfo(text);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].severity, Severity::Error);
        assert_eq!(
            d[0].file.as_deref(),
            Some(std::path::Path::new("/p/sub/lib.asm"))
        );
        assert_eq!((d[0].line, d[0].column), (4, 7));
        assert_eq!(d[0].message, "Unknown symbol 'nowhere'");
        assert_eq!(d[1].severity, Severity::Warning);
        assert_eq!(
            d[1].file.as_deref(),
            Some(std::path::Path::new("/p/main.asm"))
        );
    }

    #[test]
    fn message_may_contain_semicolons() {
        let d = parse_asminfo("[errors]\nError;1,1,1,2,0;a;b\n[files]\n0;/x.asm\n");
        assert_eq!(d[0].message, "a;b");
    }

    #[test]
    fn empty_report() {
        assert!(parse_asminfo("[errors]\n[files]\n").is_empty());
    }
}
