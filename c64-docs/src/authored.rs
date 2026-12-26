//! Builds packs from Markdown and TOML sources: one folder per
//! document, one subfolder per language.
//!
//! ```text
//! basic-v2/
//!   manual.toml          id, credit, title in each language
//!   en/
//!     01-intro.md        prose: each heading of level 1 to 3 starts a section
//!     02-commands.md
//!     keywords.toml      (optional)
//!     memory.toml        (optional)
//!     instructions.toml  (optional)
//!     images/*.png       figures of this language, such as screenshots (optional)
//!   fr/
//!     …
//!   images/*.png         figures shared by the languages (optional)
//! ```
//!
//! `manual.toml`:
//!
//! ```toml
//! id = "basic-v2"
//! credit = { en = "Written for Kernal Studio.", fr = "Écrit pour Kernal Studio." }
//! [title]
//! en = "BASIC V2"
//! fr = "BASIC V2"
//! ```
//!
//! The version of a pack (`X.Y.Z`) is given by `ksdoc build` from the
//! changes since the previous build (see `listing::next_version`); a
//! `version` key, if present, is a floor: `version = "2"` after a rewrite.
//!
//! Sources converted from an existing document also have
//! `redistributable = false` and the origin of the text:
//!
//! ```toml
//! [source]
//! kind = "document"
//! file = "KickAssembler.pdf"
//! sha256 = "…"           (optional)
//! ```
//!
//! In the Markdown files, `# Title {#anchor}` sets the anchor of a section
//! (otherwise it comes from the title); headings of level 4 and more are
//! subheadings of the section. Links `[text](#anchor)` lead to a section of
//! the same document, `[text](id#anchor)` to another document. Tables
//! (GFM), lists, code blocks, bold, italics and inline code are kept. A table
//! whose header cells are all empty is a table without header. A figure is
//! alone in its paragraph: `![Caption](../images/name.png)`, or
//! `![Caption](images/name.png)` for a figure of the language. A name in the
//! folder of the language hides the shared one.

use std::collections::BTreeMap;
use std::path::Path;

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use serde::{Deserialize, Serialize};

use crate::instructions::InstructionSet;
use crate::keywords::Keywords;
use crate::memory::MemoryMap;
use crate::model::{Block, Code, Inline, Manual, Section, Style, Target, slug};
use crate::pack::{IMAGES, Manifest, Pack, Source, valid_image, valid_lang};

/// Content of `manual.toml`.
#[derive(Serialize, Deserialize)]
pub(crate) struct Meta {
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    /// By default, true for an authored document only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redistributable: Option<bool>,
    /// Credit, the same in every language or per language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credit: Option<Credit>,
    pub title: BTreeMap<String, String>,
    #[serde(default = "authored")]
    pub source: Source,
}

fn authored() -> Source {
    Source::Authored
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum Credit {
    All(String),
    ByLang(BTreeMap<String, String>),
}

impl Credit {
    fn get(&self, lang: &str) -> Option<String> {
        match self {
            Credit::All(c) => Some(c.clone()),
            Credit::ByLang(m) => m.get(lang).or_else(|| m.get("en")).cloned(),
        }
    }
}

/// Builds the packs of a source folder, one per language.
pub fn build(dir: &Path) -> Result<Vec<Pack>, String> {
    let meta_path = dir.join("manual.toml");
    let meta: Meta =
        toml::from_str(&read(&meta_path)?).map_err(|e| format!("{}: {e}", meta_path.display()))?;
    let mut packs = Vec::new();
    for (lang, title) in &meta.title {
        if !valid_lang(lang) {
            return Err(format!("{}: bad language `{lang}`", meta_path.display()));
        }
        let lang_dir = dir.join(lang);
        if !lang_dir.is_dir() {
            return Err(format!("missing folder {}", lang_dir.display()));
        }
        let mut manifest = Manifest::new(&meta.id, lang, title, meta.source.clone());
        manifest.version = meta.version.clone();
        if let Some(r) = meta.redistributable {
            manifest.redistributable = r;
        }
        manifest.credit = meta.credit.as_ref().and_then(|c| c.get(lang));
        let mut pack = Pack::new(manifest);

        let mut files: Vec<_> = std::fs::read_dir(&lang_dir)
            .map_err(|e| format!("{}: {e}", lang_dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "md"))
            .collect();
        files.sort();
        if !files.is_empty() {
            let mut sections = Vec::new();
            for f in &files {
                let text = read(f)?;
                sections.extend(
                    sections_of(&text, &meta.id).map_err(|e| format!("{}: {e}", f.display()))?,
                );
            }
            pack.manual = Some(Manual {
                id: meta.id.clone(),
                title: title.clone(),
                sections,
            });
        }
        pack.set_images(images_of(&pack, dir, &lang_dir)?);
        let memory = lang_dir.join("memory.toml");
        if memory.exists() {
            pack.memory = Some(
                toml::from_str::<MemoryMap>(&read(&memory)?)
                    .map_err(|e| format!("{}: {e}", memory.display()))?,
            );
        }
        let keywords = lang_dir.join("keywords.toml");
        if keywords.exists() {
            pack.keywords = Some(
                toml::from_str::<Keywords>(&read(&keywords)?)
                    .map_err(|e| format!("{}: {e}", keywords.display()))?,
            );
        }
        let instructions = lang_dir.join("instructions.toml");
        if instructions.exists() {
            pack.instructions = Some(
                toml::from_str::<InstructionSet>(&read(&instructions)?)
                    .map_err(|e| format!("{}: {e}", instructions.display()))?,
            );
        }
        let problems = crate::pack::check(&pack);
        if !problems.is_empty() {
            return Err(format!(
                "{} ({lang}): {}",
                dir.display(),
                problems.join("; ")
            ));
        }
        packs.push(pack);
    }
    if packs.is_empty() {
        return Err(format!("{}: no language in [title]", meta_path.display()));
    }
    Ok(packs)
}

/// Files of the figures of a pack: those of its language, else the shared ones.
fn images_of(
    pack: &Pack,
    dir: &Path,
    lang_dir: &Path,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut images = BTreeMap::new();
    let sections = pack.manual.iter().flat_map(|m| &m.sections);
    for block in sections.flat_map(|s| &s.blocks) {
        if let Block::Image { file, .. } = block
            && !images.contains_key(file)
        {
            let own = lang_dir.join(IMAGES).join(file);
            let path = if own.is_file() {
                own
            } else {
                dir.join(IMAGES).join(file)
            };
            let data = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            images.insert(file.clone(), data);
        }
    }
    Ok(images)
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Rows of a table being read, and its current row.
type TableState = (Vec<Vec<Vec<Inline>>>, Vec<Vec<Inline>>);

/// What is being read.
enum Open {
    None,
    Paragraph,
    Heading,
    Code,
    Cell,
}

struct Builder<'a> {
    doc: &'a str,
    sections: Vec<Section>,
    inlines: Vec<Inline>,
    style: Style,
    link: Option<Target>,
    open: Open,
    code: String,
    /// Language of the open block of code (info string of its fence).
    code_language: Option<String>,
    /// Section heading being read: (level, explicit anchor).
    heading: Option<(u8, Option<String>)>,
    /// Lists being read (nested lists are flattened into their parent).
    lists: Vec<Vec<Vec<Inline>>>,
    item_depth: usize,
    table: Option<TableState>,
    /// File of the figure whose caption is being read.
    image: Option<String>,
}

impl Builder<'_> {
    fn push_block(&mut self, block: Block) -> Result<(), String> {
        match self.sections.last_mut() {
            Some(s) => {
                s.blocks.push(block);
                Ok(())
            }
            None => Err("text before the first heading".into()),
        }
    }

    fn text(&mut self, text: &str) {
        match self.open {
            Open::Code => self.code.push_str(text),
            _ => {
                // Consecutive texts of the same style and link are merged.
                if let Some(last) = self.inlines.last_mut()
                    && last.style == self.style
                    && last.link == self.link
                {
                    last.text.push_str(text);
                    return;
                }
                self.inlines.push(Inline {
                    text: text.into(),
                    style: self.style,
                    link: self.link.clone(),
                });
            }
        }
    }

    fn take(&mut self) -> Vec<Inline> {
        let mut v = std::mem::take(&mut self.inlines);
        if let Some(first) = v.first_mut() {
            first.text = first.text.trim_start().to_owned();
        }
        if let Some(last) = v.last_mut() {
            last.text = last.text.trim_end().to_owned();
        }
        v.retain(|i| !i.text.is_empty());
        v
    }

    fn event(&mut self, event: Event) -> Result<(), String> {
        match event {
            Event::Start(tag) => self.start(tag)?,
            Event::End(tag) => self.end(tag)?,
            Event::Text(t) => self.text(&t),
            Event::Code(t) => {
                let saved = self.style;
                self.style.code = true;
                self.text(&t);
                self.style = saved;
            }
            Event::SoftBreak => self.text(" "),
            Event::HardBreak => self.text("\n"),
            Event::Html(_) | Event::InlineHtml(_) => {}
            other => return Err(format!("unsupported Markdown: {other:?}")),
        }
        Ok(())
    }

    fn start(&mut self, tag: Tag) -> Result<(), String> {
        match tag {
            Tag::Heading { level, id, .. } => {
                let level = heading_level(level);
                self.open = Open::Heading;
                self.heading = (level <= 3).then(|| (level, id.map(|i| i.to_string())));
            }
            Tag::Paragraph => {
                if self.item_depth == 0 && self.table.is_none() {
                    self.open = Open::Paragraph;
                }
            }
            Tag::CodeBlock(kind) => {
                self.open = Open::Code;
                self.code.clear();
                // ```asm, ```basic; ```text or no word means plain text.
                self.code_language = match kind {
                    CodeBlockKind::Fenced(info) => info
                        .split_whitespace()
                        .next()
                        .filter(|w| *w != "text")
                        .map(str::to_owned),
                    CodeBlockKind::Indented => None,
                };
            }
            Tag::List(_) => {
                if self.lists.is_empty() {
                    self.lists.push(Vec::new());
                } else {
                    // A nested list continues the current item on new lines.
                    self.text(" ");
                }
            }
            Tag::Item => {
                self.item_depth += 1;
                if self.item_depth > 1 {
                    self.text("\n– ");
                }
            }
            Tag::Table(_) => self.table = Some((Vec::new(), Vec::new())),
            Tag::TableHead | Tag::TableRow => {
                if let Some((_, row)) = &mut self.table {
                    row.clear();
                }
            }
            Tag::TableCell => self.open = Open::Cell,
            Tag::Strong => self.style.bold = true,
            Tag::Emphasis => self.style.italic = true,
            Tag::Link { dest_url, .. } => self.link = Some(Target::parse(&dest_url, self.doc)),
            Tag::BlockQuote(_) => {}
            Tag::Image { dest_url, .. } => {
                let file = dest_url
                    .strip_prefix("../")
                    .unwrap_or(&dest_url)
                    .strip_prefix("images/")
                    .filter(|f| valid_image(f))
                    .ok_or_else(|| {
                        format!(
                            "image `{dest_url}` is not `images/<name>.png` or \
                             `../images/<name>.png`"
                        )
                    })?;
                let alone = matches!(self.open, Open::Paragraph)
                    && self.item_depth == 0
                    && self.inlines.iter().all(|i| i.text.trim().is_empty());
                if !alone {
                    return Err(format!("image `{file}` is not alone in its paragraph"));
                }
                self.inlines.clear();
                self.image = Some(file.to_owned());
            }
            other => return Err(format!("unsupported Markdown: {other:?}")),
        }
        Ok(())
    }

    fn end(&mut self, tag: TagEnd) -> Result<(), String> {
        match tag {
            TagEnd::Heading(_) => {
                let inlines = self.take();
                let title: String = inlines.iter().map(|i| i.text.as_str()).collect();
                match self.heading.take() {
                    Some((level, anchor)) => self.sections.push(Section {
                        anchor: anchor.unwrap_or_else(|| slug(&title)),
                        title,
                        level,
                        blocks: Vec::new(),
                    }),
                    None => self.push_block(Block::Heading(title))?,
                }
                self.open = Open::None;
            }
            TagEnd::Paragraph => {
                if matches!(self.open, Open::Paragraph) {
                    let p = self.take();
                    if !p.is_empty() {
                        self.push_block(Block::Paragraph(p))?;
                    }
                    self.open = Open::None;
                } else if self.item_depth > 0 {
                    self.text(" ");
                }
            }
            TagEnd::CodeBlock => {
                let code = std::mem::take(&mut self.code);
                let language = self.code_language.take();
                let text = code.trim_end_matches('\n');
                self.push_block(Block::Code(Code::new(text, language.as_deref())))?;
                self.open = Open::None;
            }
            TagEnd::Item => {
                self.item_depth -= 1;
                if self.item_depth == 0 {
                    let item = self.take();
                    if let Some(list) = self.lists.last_mut() {
                        list.push(item);
                    }
                }
            }
            TagEnd::List(_) => {
                if self.item_depth == 0
                    && let Some(items) = self.lists.pop()
                {
                    self.push_block(Block::List(items))?;
                }
            }
            TagEnd::TableCell => {
                let cell = self.take();
                if let Some((_, row)) = &mut self.table {
                    row.push(cell);
                }
                self.open = Open::None;
            }
            TagEnd::TableHead | TagEnd::TableRow => {
                if let Some((rows, row)) = &mut self.table {
                    rows.push(std::mem::take(row));
                }
            }
            TagEnd::Table => {
                if let Some((mut rows, _)) = self.table.take() {
                    // GFM requires a header: an empty one means none.
                    let header = rows.len() < 2 || rows[0].iter().any(|c| !c.is_empty());
                    if !header {
                        rows.remove(0);
                    }
                    self.push_block(Block::Table { header, rows })?;
                }
            }
            TagEnd::Strong => self.style.bold = false,
            TagEnd::Emphasis => self.style.italic = false,
            TagEnd::Image => {
                let caption = crate::model::plain(&self.take());
                if let Some(file) = self.image.take() {
                    self.push_block(Block::Image { file, caption })?;
                }
            }
            TagEnd::Link => self.link = None,
            _ => {}
        }
        Ok(())
    }
}

fn heading_level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

/// Sections of a Markdown text of the document `doc`.
pub fn sections_of(markdown: &str, doc: &str) -> Result<Vec<Section>, String> {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_HEADING_ATTRIBUTES | Options::ENABLE_STRIKETHROUGH;
    let mut b = Builder {
        doc,
        sections: Vec::new(),
        inlines: Vec::new(),
        style: Style::default(),
        link: None,
        open: Open::None,
        code: String::new(),
        code_language: None,
        heading: None,
        lists: Vec::new(),
        item_depth: 0,
        table: None,
        image: None,
    };
    for event in Parser::new_ext(markdown, options) {
        b.event(event)?;
    }
    Ok(b.sections)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::plain;

    const TEXT: &str = r#"
# Introduction {#intro}

Some **bold** text, `code` and a [link](#print) to
[another document](6510#lda).

## PRINT

#### Syntax

```basic
PRINT "HELLO"
```

| Code | Meaning |
|------|---------|
| `?`  | short form |

- first item
- second item
  - nested
"#;

    #[test]
    fn markdown_becomes_sections() {
        let s = sections_of(TEXT, "basic-v2").unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].anchor.as_str(), s[0].level), ("intro", 1));
        assert_eq!((s[1].anchor.as_str(), s[1].level), ("print", 2));
        let Block::Paragraph(p) = &s[0].blocks[0] else {
            panic!("{:?}", s[0].blocks)
        };
        assert_eq!(
            plain(p),
            "Some bold text, code and a link to another document."
        );
        assert!(p.iter().any(|i| i.style.bold && i.text == "bold"));
        assert!(p.iter().any(|i| i.style.code && i.text == "code"));
        let links: Vec<_> = p.iter().filter_map(|i| i.link.clone()).collect();
        assert_eq!(
            links,
            [Target::new("basic-v2", "print"), Target::new("6510", "lda")]
        );
        assert_eq!(s[1].blocks[0], Block::Heading("Syntax".into()));
        assert_eq!(
            s[1].blocks[1],
            Block::Code(Code::new("PRINT \"HELLO\"", Some("basic")))
        );
        let Block::Table { header, rows } = &s[1].blocks[2] else {
            panic!()
        };
        assert!(header);
        assert_eq!(rows.len(), 2);
        assert_eq!(plain(&rows[1][1]), "short form");
        let Block::List(items) = &s[1].blocks[3] else {
            panic!("{:?}", s[1].blocks)
        };
        assert_eq!(items.len(), 2);
        assert_eq!(plain(&items[1]), "second item \n– nested");
    }

    #[test]
    fn images_are_blocks() {
        let s = sections_of("# A\n\n![A *wave*](../images/wave.png)\n\nText.\n", "x").unwrap();
        let wave = Block::Image {
            file: "wave.png".into(),
            caption: "A wave".into(),
        };
        assert_eq!(s[0].blocks[0], wave);
        assert_eq!(s[0].blocks.len(), 2);
        let own = sections_of("# A\n\n![A *wave*](images/wave.png)\n", "x").unwrap();
        assert_eq!(own[0].blocks[0], wave);
        for bad in [
            "see ![a](../images/a.png)",
            "![a](http://x/a.png)",
            "- ![a](../images/a.png)",
        ] {
            assert!(
                sections_of(&format!("# A\n\n{bad}\n"), "x").is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn figures_of_a_language_come_first() {
        let dir = std::env::temp_dir().join(format!("ksdoc-figures-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let png = |last: u8| [b"\x89PNG\r\n\x1a\n".as_slice(), &[last]].concat();
        let write = |path: &str, data: &[u8]| {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, data).unwrap();
        };
        write(
            "manual.toml",
            b"id = \"demo\"\n[title]\nen = \"Demo\"\nfr = \"Demo\"\n",
        );
        let text = b"# A\n\n![Window](images/window.png)\n\n![Wave](../images/wave.png)\n";
        for (lang, last) in [("en", 1), ("fr", 2)] {
            write(&format!("{lang}/01.md"), text);
            write(&format!("{lang}/images/window.png"), &png(last));
        }
        write("images/wave.png", &png(0));
        let packs = build(&dir).unwrap();
        // Written back as they were, then built again.
        let files = crate::decompile::decompile(&packs).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        for (pack, last) in packs.iter().zip([1, 2]) {
            assert_eq!(pack.images["window.png"], png(last));
            assert_eq!(pack.images["wave.png"], png(0));
        }
        let find = |name: &str| files.iter().find(|(p, _)| p == Path::new(name));
        assert_eq!(find("fr/images/window.png").unwrap().1, png(2));
        assert_eq!(find("images/wave.png").unwrap().1, png(0));
        assert!(find("images/window.png").is_none());
        let source = String::from_utf8(find("fr/01-a.md").unwrap().1.clone()).unwrap();
        assert!(source.contains("](images/window.png)"));
        assert!(source.contains("](../images/wave.png)"));
    }

    #[test]
    fn text_before_a_heading_is_an_error() {
        assert!(sections_of("Hello", "x").is_err());
    }

    #[test]
    fn builds_a_folder() {
        let dir = std::env::temp_dir().join(format!("ksdoc-authored-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("en")).unwrap();
        std::fs::create_dir_all(dir.join("fr")).unwrap();
        std::fs::write(
            dir.join("manual.toml"),
            "id = \"demo\"\n[title]\nen = \"Demo\"\nfr = \"Démo\"\n",
        )
        .unwrap();
        std::fs::write(dir.join("en/01.md"), "# Start\n\nHello.\n").unwrap();
        std::fs::write(dir.join("fr/01.md"), "# Début {#start}\n\nBonjour.\n").unwrap();
        std::fs::write(
            dir.join("fr/memory.toml"),
            "[[location]]\naddr = 0xD020\nbank = \"io\"\nname = \"EXTCOL\"\nsummary = \"Bord\"\n",
        )
        .unwrap();
        let packs = build(&dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(packs.len(), 2);
        assert_eq!(packs[0].manifest.file_name(), "demo.en.ksdoc");
        assert!(packs[0].memory.is_none());
        assert_eq!(packs[1].manifest.title, "Démo");
        assert_eq!(
            packs[1].manual.as_ref().unwrap().sections[0].anchor,
            "start"
        );
        assert!(packs[1].memory.is_some());
        assert!(packs[1].manifest.redistributable);
    }
}
