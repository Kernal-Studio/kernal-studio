//! Turns packs back into Markdown and TOML sources, the inverse of
//! [`crate::authored`]: to correct or translate a pack whose sources do not
//! are lost, then build it again.
//!
//! Every text is read again with the parser of [`crate::authored`] before it
//! is written: the sources give the same document as the pack, or the
//! conversion fails. Only what is invisible is normalized (see
//! [`normalize`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::authored::{Credit, Meta, sections_of};
use crate::model::{Block, Code, Inline, Manual, Section, Style};
use crate::pack::{IMAGES, Pack};

/// Source files of the packs of one document (one pack per language), with
/// their path in the folder of the document.
pub fn decompile(packs: &[Pack]) -> Result<Vec<(PathBuf, Vec<u8>)>, String> {
    let first = &packs.first().ok_or("no pack")?.manifest;
    let mut title = BTreeMap::new();
    let mut credit = BTreeMap::new();
    let mut files = Vec::new();
    let own = own_images(packs);
    for pack in packs {
        let m = &pack.manifest;
        // Each language counts its own versions: they may differ.
        if (&m.id, &m.source, m.redistributable)
            != (&first.id, &first.source, first.redistributable)
        {
            return Err(format!(
                "{} and {} differ by their identifier or source",
                first.file_name(),
                m.file_name()
            ));
        }
        if title.insert(m.lang.clone(), m.title.clone()).is_some() {
            return Err(format!("{} is given twice", m.file_name()));
        }
        if let Some(c) = &m.credit {
            credit.insert(m.lang.clone(), c.clone());
        }
        let dir = PathBuf::from(&m.lang);
        if let Some(manual) = &pack.manual {
            for (name, mut text) in chapters(manual)? {
                for image in &own {
                    text = text.replace(
                        &format!("](../{IMAGES}/{image})"),
                        &format!("]({IMAGES}/{image})"),
                    );
                }
                files.push((dir.join(name), text.into_bytes()));
            }
        }
        for (name, data) in &pack.images {
            let shared = PathBuf::from(IMAGES).join(name);
            if own.contains(name) {
                files.push((dir.join(shared), data.clone()));
            } else if !files.iter().any(|(p, _)| *p == shared) {
                files.push((shared, data.clone()));
            }
        }
        if let Some(memory) = &pack.memory {
            let text = toml::to_string(memory).map_err(|e| e.to_string())?;
            files.push((dir.join("memory.toml"), text.into_bytes()));
        }
        if let Some(keywords) = &pack.keywords {
            let text = toml::to_string(keywords).map_err(|e| e.to_string())?;
            files.push((dir.join("keywords.toml"), text.into_bytes()));
        }
        if let Some(instructions) = &pack.instructions {
            let text = toml::to_string(instructions).map_err(|e| e.to_string())?;
            files.push((dir.join("instructions.toml"), text.into_bytes()));
        }
    }
    let meta = Meta {
        id: first.id.clone(),
        version: first.version.clone(),
        redistributable: Some(first.redistributable),
        credit: (!credit.is_empty()).then_some(Credit::ByLang(credit)),
        title,
        source: first.source.clone(),
    };
    let text = toml::to_string(&meta).map_err(|e| e.to_string())?;
    files.insert(0, (PathBuf::from("manual.toml"), text.into_bytes()));
    Ok(files)
}

/// Names of the images that are not the same in every language, such as
/// screenshots: each language has its own folder for them.
fn own_images(packs: &[Pack]) -> BTreeSet<&String> {
    let mut seen = BTreeMap::new();
    let images = packs.iter().flat_map(|p| &p.images);
    images
        .filter(|(name, data)| *seen.entry(*name).or_insert(*data) != *data)
        .map(|(name, _)| name)
        .collect()
}

/// One Markdown file per chapter (section of level 1): `02-getting-started.md`.
/// The names come from the anchors, the same in every language.
fn chapters(manual: &Manual) -> Result<Vec<(String, String)>, String> {
    let mut groups: Vec<&[Section]> = Vec::new();
    let mut rest = manual.sections.as_slice();
    while !rest.is_empty() {
        let end = rest[1..]
            .iter()
            .position(|s| s.level == 1)
            .map_or(rest.len(), |i| i + 1);
        groups.push(&rest[..end]);
        rest = &rest[end..];
    }
    let number = |anchor: &str| -> Option<(usize, String)> {
        let (n, name) = anchor.split_once('-')?;
        Some((n.parse().ok()?, name.to_owned()))
    };
    // The files are numbered like the chapters when these are: an
    // unnumbered introduction before chapter 1 gets 00.
    let start = groups
        .iter()
        .enumerate()
        .find_map(|(i, g)| number(&g[0].anchor)?.0.checked_sub(i))
        .unwrap_or(1);
    let mut files = Vec::new();
    for (i, sections) in groups.iter().enumerate() {
        let anchor = &sections[0].anchor;
        let name = number(anchor).map_or_else(|| anchor.clone(), |(_, name)| name);
        let text = markdown(sections, &manual.id)?;
        files.push((format!("{:02}-{name}.md", start + i), text));
    }
    Ok(files)
}

/// Markdown of sections of the document `doc`.
pub fn markdown(sections: &[Section], doc: &str) -> Result<String, String> {
    let sections: Vec<Section> = sections.iter().map(normalize).collect();
    let mut out = String::new();
    for s in &sections {
        if !(1..=3).contains(&s.level) {
            return Err(format!("section `{}`: bad level {}", s.anchor, s.level));
        }
        if !out.is_empty() {
            out.push('\n');
        }
        let title = [Inline::text(s.title.as_str())];
        let marks = "#".repeat(s.level.into());
        let anchor = &s.anchor;
        out += &format!(
            "{}\n",
            minimal(&title, doc, &|t| format!("{marks} {t} {{#{anchor}}}"))
        );
        for b in &s.blocks {
            out.push('\n');
            out += &block(b, doc);
            out.push('\n');
        }
    }
    let read = sections_of(&out, doc)?;
    if let Some((a, b)) = sections.iter().zip(&read).find(|(a, b)| a != b) {
        let detail = a.blocks.iter().zip(&b.blocks).find(|(x, y)| x != y);
        return Err(format!(
            "section `{}` cannot be written in Markdown: {detail:?}",
            a.anchor
        ));
    }
    if sections.len() != read.len() {
        return Err("sections cannot be written in Markdown".into());
    }
    Ok(out)
}

fn block(block: &Block, doc: &str) -> String {
    match block {
        Block::Heading(t) => minimal(&[Inline::text(t.as_str())], doc, &|t| format!("#### {t}")),
        Block::Paragraph(p) => minimal(p, doc, &str::to_owned),
        Block::Image { file, caption } => minimal(&[Inline::text(caption.as_str())], doc, &|t| {
            format!("![{t}](../{IMAGES}/{file})")
        }),
        Block::Code(Code {
            text: code,
            language,
        }) => {
            let longest = code
                .split(|c| c != '`')
                .map(str::len)
                .max()
                .unwrap_or_default();
            let fence = "`".repeat((longest + 1).max(3));
            let language = language.as_deref().unwrap_or_default();
            format!("{fence}{language}\n{code}\n{fence}")
        }
        Block::List(items) => items
            .iter()
            .map(|i| minimal(i, doc, &|t| format!("- {}", t.replace('\n', "\n  "))))
            .collect::<Vec<_>>()
            .join("\n"),
        Block::Table { header, rows } => {
            let columns = rows.first().map_or(0, Vec::len);
            let mut lines = Vec::new();
            let separator = format!("|{}", "---|".repeat(columns));
            if !header {
                lines.push(format!("|{}", "  |".repeat(columns)));
                lines.push(separator.clone());
            }
            for (i, row) in rows.iter().enumerate() {
                let mut line = String::from("|");
                for cell in row {
                    // A cell is tried alone, in the header of a table.
                    let cell =
                        write_minimal(cell, doc, &[PIPE_IN_CODE], &|t| format!("| {t} |\n|---|"));
                    line += cell
                        .lines()
                        .next()
                        .unwrap_or("|  |")
                        .trim_start_matches('|');
                    if !line.ends_with('|') {
                        line.push('|');
                    }
                }
                lines.push(line);
                if *header && i == 0 {
                    lines.push(separator.clone());
                }
            }
            lines.join("\n")
        }
    }
}

/// Characters that may have a meaning in Markdown. `START` stands for the
/// first characters of a block (`- `, `1. `, `#`…).
const SPECIAL: [char; 11] = ['\\', '*', '_', '~', '`', '<', '&', '[', ']', '|', START];
const START: char = '\0';
/// Stands for the pipes of the code of a table.
const PIPE_IN_CODE: char = '\u{1}';

/// Writes inlines in `wrap`, with a backslash only before the kinds of
/// characters that need one to be read back as they are.
fn minimal(inlines: &[Inline], doc: &str, wrap: &dyn Fn(&str) -> String) -> String {
    write_minimal(inlines, doc, &[], wrap)
}

/// `always`: characters escaped whatever is read back.
fn write_minimal(
    inlines: &[Inline],
    doc: &str,
    always: &[char],
    wrap: &dyn Fn(&str) -> String,
) -> String {
    let parse = |text: &str| {
        sections_of(&format!("# t\n\n{text}\n"), doc)
            .ok()
            .filter(|s| s.len() <= 2)
    };
    let mut escaped: Vec<char> = [&SPECIAL, always].concat();
    let mut text = wrap(&render(inlines, &escaped, doc));
    let wanted = parse(&text);
    for c in SPECIAL {
        let fewer: Vec<char> = escaped.iter().copied().filter(|e| *e != c).collect();
        let candidate = wrap(&render(inlines, &fewer, doc));
        if candidate == text || parse(&candidate) == wanted {
            escaped = fewer;
            text = candidate;
        }
    }
    text
}

fn render(inlines: &[Inline], escaped: &[char], doc: &str) -> String {
    let mut out = String::new();
    for (i, inline) in inlines.iter().enumerate() {
        let Style { bold, italic, code } = inline.style;
        let mut t = if code {
            code_span(&inline.text, escaped.contains(&PIPE_IN_CODE))
        } else {
            escape(&inline.text, escaped, i == 0)
        };
        if italic {
            t = format!("*{t}*");
        }
        if bold {
            t = format!("**{t}**");
        }
        if let Some(link) = &inline.link {
            t = if link.manual == doc {
                format!("[{t}](#{})", link.anchor)
            } else {
                format!("[{t}]({link})")
            };
        }
        out += &t;
    }
    out
}

/// Code between backquotes. In a table, a pipe is escaped even there.
fn code_span(text: &str, in_table: bool) -> String {
    let longest = text
        .split(|c| c != '`')
        .map(str::len)
        .max()
        .unwrap_or_default();
    let fence = "`".repeat(longest + 1);
    // One space is removed on each side when both are present.
    let pad = if text.starts_with('`')
        || text.ends_with('`')
        || (text.starts_with(' ') && text.ends_with(' ') && !text.trim().is_empty())
    {
        " "
    } else {
        ""
    };
    let span = format!("{fence}{pad}{text}{pad}{fence}");
    if in_table {
        span.replace('|', "\\|")
    } else {
        span
    }
}

fn escape(text: &str, escaped: &[char], first: bool) -> String {
    let mut out = String::new();
    let mut rest = text;
    if first && escaped.contains(&START) {
        let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits > 0 && text[digits..].starts_with(['.', ')']) {
            out += &text[..digits];
            out.push('\\');
            out += &text[digits..=digits];
            rest = &text[digits + 1..];
        } else if text.starts_with(['#', '>', '-', '+', '=']) {
            out.push('\\');
            out += &text[..1];
            rest = &text[1..];
        }
    }
    for c in rest.chars() {
        if c == '\n' || escaped.contains(&c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The section as it is read back from Markdown: control characters
/// removed, texts of the same style merged, spaces removed around blocks
/// and moved out of styled texts.
fn normalize(section: &Section) -> Section {
    let line = |t: &str| clean(t).trim().to_owned();
    Section {
        title: line(&section.title),
        anchor: section.anchor.clone(),
        level: section.level,
        blocks: section
            .blocks
            .iter()
            .map(|b| match b {
                Block::Heading(t) => Block::Heading(line(t)),
                Block::Paragraph(p) => Block::Paragraph(inlines(p)),
                Block::Image { file, caption } => Block::Image {
                    file: file.clone(),
                    caption: line(caption),
                },
                Block::Code(c) => Block::Code(Code {
                    text: clean(&c.text).trim_end_matches('\n').to_owned(),
                    language: c.language.clone(),
                }),
                Block::List(items) => Block::List(items.iter().map(|i| inlines(i)).collect()),
                Block::Table { header, rows } => Block::Table {
                    header: *header,
                    rows: rows
                        .iter()
                        .map(|r| r.iter().map(|c| inlines(c)).collect())
                        .collect(),
                },
            })
            .filter(|b| *b != Block::Paragraph(Vec::new()))
            .collect(),
    }
}

fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}

fn inlines(list: &[Inline]) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::new();
    let mut push = |i: Inline| match out.last_mut() {
        _ if i.text.is_empty() => {}
        Some(last) if last.style == i.style && last.link == i.link => last.text += &i.text,
        _ => out.push(i),
    };
    for i in list {
        let text = clean(&i.text);
        if i.style.code || (i.style == Style::default() && i.link.is_none()) {
            push(Inline { text, ..i.clone() });
            continue;
        }
        let body = text.trim();
        let start = text.len() - text.trim_start().len();
        push(Inline::text(&text[..start]));
        push(Inline {
            text: body.to_owned(),
            ..i.clone()
        });
        push(Inline::text(&text[start + body.len()..]));
    }
    if let Some(first) = out.first_mut() {
        first.text = first.text.trim_start().to_owned();
    }
    if let Some(last) = out.last_mut() {
        last.text = last.text.trim_end().to_owned();
    }
    out.retain(|i| !i.text.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Target;
    use crate::pack::{Manifest, Source};

    fn section(blocks: Vec<Block>) -> Section {
        Section {
            title: "1. Title".into(),
            anchor: "1-title".into(),
            level: 1,
            blocks,
        }
    }

    fn text(t: &str) -> Vec<Inline> {
        vec![Inline::text(t)]
    }

    #[test]
    fn special_characters_are_kept() {
        let texts = [
            "10. not a list",
            "- not an item",
            "# not a title",
            "+",
            "OPEN<file>,<device> [,<address>]",
            "2*3*4 and *stars* and _x_",
            "a && b || c, &amp; ~~no~~ `tick`",
            "c:\\new \\* [a](#b)",
            "A  B   C",
            "---",
            "<",
        ];
        let blocks = texts
            .iter()
            .flat_map(|t| {
                [
                    Block::Paragraph(text(t)),
                    Block::Heading((*t).into()),
                    Block::List(vec![text(t), text("x")]),
                    Block::Table {
                        header: false,
                        rows: vec![vec![text(t), vec![]], vec![vec![], text(t)]],
                    },
                    Block::Table {
                        header: true,
                        rows: vec![vec![text(t), text("|")], vec![text(t), text("\\")]],
                    },
                ]
            })
            .collect();
        let s = [section(blocks)];
        assert_eq!(
            sections_of(&markdown(&s, "x").unwrap(), "x").unwrap(),
            s.to_vec()
        );
    }

    #[test]
    fn escapes_only_what_needs_it() {
        let md = |t: &str| markdown(&[section(vec![Block::Paragraph(text(t))])], "x").unwrap();
        assert!(md("a * b [c] 1_000 x < 3 & y").ends_with("\na * b [c] 1_000 x < 3 & y\n"));
        assert!(md("IF <expr>").ends_with("\nIF \\<expr>\n"));
        assert!(md("20 PRINT").ends_with("\n20 PRINT\n"));
    }

    #[test]
    fn styles_links_and_code_are_kept() {
        let link = |t: &str, m: &str| Inline::link(t, Target::new(m, "lda"));
        let s = [section(vec![
            Block::Paragraph(vec![
                Inline::bold("Bold"),
                Inline::text(" see "),
                link("here", "x"),
                Inline::text(" or "),
                link("there", "6510"),
                Inline::text(", "),
                Inline::code("a`b"),
                Inline::text(" "),
                Inline::code("a || b"),
            ]),
            Block::Table {
                header: true,
                rows: vec![vec![vec![Inline::code("a || b")]]; 2],
            },
            Block::Code("  10 PRINT\n\n```\n\tx".into()),
            Block::Code(Code::new("lda #1", Some("asm"))),
        ])];
        let md = markdown(&s, "x").unwrap();
        assert_eq!(sections_of(&md, "x").unwrap(), s.to_vec());
        assert!(md.contains("[here](#lda) or [there](6510#lda)"));
    }

    #[test]
    fn rebuilds_the_same_pack() {
        let source = Source::Document {
            file: "a.pdf".into(),
            sha256: "00".into(),
        };
        let packs: Vec<Pack> = ["en", "fr"]
            .iter()
            .map(|lang| {
                let mut m = Manifest::new("demo", lang, "Demo", source.clone());
                m.redistributable = false;
                m.credit = Some(format!("Credit {lang}"));
                let mut p = Pack::new(m);
                let mut intro = section(vec![Block::Image {
                    file: "a.png".into(),
                    caption: "[x] <y>".into(),
                }]);
                intro.anchor = "introduction".into();
                p.manual = Some(Manual {
                    id: "demo".into(),
                    title: "Demo".into(),
                    sections: vec![intro, section(vec![Block::Paragraph(text("Hello"))])],
                });
                let png = b"\x89PNG\r\n\x1a\n".to_vec();
                p.set_images([("a.png".to_string(), png)].into());
                p
            })
            .collect();
        let dir = std::env::temp_dir().join(format!("ksdoc-decompile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (path, text) in decompile(&packs).unwrap() {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        assert!(dir.join("fr/00-introduction.md").exists());
        assert!(dir.join("fr/01-title.md").exists());
        let built = crate::authored::build(&dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(built, packs);
    }
}
