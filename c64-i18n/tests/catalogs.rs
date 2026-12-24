//! Checks the catalogs against the sources of the workspace: every text
//! passed to `tr!` or `tr_noop!` is translated in every language, no catalog entry is left
//! unused, each key appears once, and translations keep the placeholders.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use c64_i18n::{Lang, catalog_files, parse_catalog, placeholders};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy();
        if path.is_dir() {
            // The i18n crate itself only shows `tr!` in examples.
            if !name.starts_with('.') && name != "target" && name != "c64-i18n" {
                rust_files(&path, out);
            }
        } else if name.ends_with(".rs") {
            out.push(path);
        }
    }
}

/// Reads the Rust string literal at the start of `s` (after `"`, or `r#"`
/// for a raw string). Returns its value and the rest of the text.
fn string_literal(s: &str) -> Option<(String, &str)> {
    if let Some(raw) = s.strip_prefix('r') {
        let hashes = raw.len() - raw.trim_start_matches('#').len();
        let body = raw[hashes..].strip_prefix('"')?;
        let end_marker = format!("\"{}", "#".repeat(hashes));
        let end = body.find(&end_marker)?;
        return Some((body[..end].to_owned(), &body[end + end_marker.len()..]));
    }
    let body = s.strip_prefix('"')?;
    let mut value = String::new();
    let mut chars = body.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some((value, &body[i + 1..])),
            '\\' => {
                let (_, e) = chars.next()?;
                match e {
                    'n' => value.push('\n'),
                    't' => value.push('\t'),
                    'r' => value.push('\r'),
                    '0' => value.push('\0'),
                    '\\' | '"' | '\'' => value.push(e),
                    '\n' => {
                        // Line continuation: skip the leading whitespace.
                        let rest = chars.as_str();
                        let skipped = rest.len() - rest.trim_start().len();
                        for _ in 0..rest[..skipped].chars().count() {
                            chars.next();
                        }
                    }
                    'u' => {
                        let rest = chars.as_str();
                        let close = rest.find('}')?;
                        let code = u32::from_str_radix(&rest[1..close], 16).ok()?;
                        value.push(char::from_u32(code)?);
                        for _ in 0..rest[..=close].chars().count() {
                            chars.next();
                        }
                    }
                    'x' => {
                        let rest = chars.as_str();
                        let code = u8::from_str_radix(rest.get(..2)?, 16).ok()?;
                        value.push(code as char);
                        chars.next();
                        chars.next();
                    }
                    _ => return None,
                }
            }
            _ => value.push(c),
        }
    }
    None
}

/// Texts passed to `tr!` in the sources, with the file where each is used.
fn source_texts() -> BTreeMap<String, PathBuf> {
    let mut files = Vec::new();
    rust_files(&workspace_root(), &mut files);
    let mut texts = BTreeMap::new();
    for file in files {
        let source = std::fs::read_to_string(&file).unwrap();
        for marker in ["tr!(", "tr_noop!("] {
            let mut rest = source.as_str();
            while let Some(i) = rest.find(marker) {
                let after = rest[i + marker.len()..].trim_start();
                let line_start = rest[..i].rfind('\n').map_or(0, |n| n + 1);
                // `include_str!(` is another macro.
                let other_macro =
                    rest[..i].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
                let in_comment = rest[line_start..i].trim_start().starts_with("//");
                if in_comment || other_macro {
                    rest = &rest[i + marker.len()..];
                } else if let Some((text, tail)) = string_literal(after) {
                    texts.entry(text).or_insert_with(|| file.clone());
                    rest = tail;
                } else {
                    rest = &rest[i + marker.len()..];
                }
            }
        }
    }
    texts
}

#[test]
fn catalogs_match_the_sources() {
    let texts = source_texts();
    let mut problems = Vec::new();
    for lang in Lang::ALL.into_iter().filter(|l| *l != Lang::En) {
        let mut entries: BTreeMap<String, (String, &str)> = BTreeMap::new();
        for (code, file, content) in catalog_files() {
            if *code != lang.code() {
                continue;
            }
            match parse_catalog(content) {
                Ok(list) => {
                    for (key, value) in list {
                        if let Some((_, other)) = entries.get(&key) {
                            problems.push(format!("{code}: {key:?} is in both {other} and {file}"));
                        }
                        let a: BTreeSet<_> = placeholders(&key).into_iter().collect();
                        let b: BTreeSet<_> = placeholders(&value).into_iter().collect();
                        if a != b {
                            problems.push(format!(
                                "{code}/{file}: placeholders differ in {key:?} → {value:?}"
                            ));
                        }
                        entries.insert(key, (value, file));
                    }
                }
                Err(e) => problems.push(format!("{code}/{file}: {e}")),
            }
        }
        for (text, file) in &texts {
            if !entries.contains_key(text) {
                problems.push(format!(
                    "{}: no translation for {text:?} (used in {})",
                    lang.code(),
                    file.strip_prefix(workspace_root())
                        .unwrap_or(file)
                        .display()
                ));
            }
        }
        for (key, (_, file)) in &entries {
            if !texts.contains_key(key) {
                problems.push(format!("{}/{file}: {key:?} is never used", lang.code()));
            }
        }
    }
    assert!(problems.is_empty(), "\n{}\n", problems.join("\n"));
}

#[test]
fn literal_reader() {
    assert_eq!(
        string_literal(r#""a\"b\n" x"#),
        Some(("a\"b\n".to_owned(), " x"))
    );
    assert_eq!(
        string_literal("\"one \\\n      two\")"),
        Some(("one two".to_owned(), ")"))
    );
    assert_eq!(
        string_literal(r##"r#"say "hi""# z"##),
        Some(("say \"hi\"".to_owned(), " z"))
    );
    assert_eq!(string_literal("\"\\u{e9}\""), Some(("é".to_owned(), "")));
}
