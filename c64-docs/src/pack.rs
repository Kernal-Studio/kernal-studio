//! Documentation packs: a `.ksdoc` file is a zip archive holding one
//! document in one language, ready to show without any further work.
//!
//! ```text
//! prg.en.ksdoc
//!   manifest.toml   identity of the pack (see [`Manifest`])
//!   manual.json     prose: a serialized [`Manual`]       (optional)
//!   memory.toml     a [`MemoryMap`]                      (optional)
//!   keywords.toml   [`Keywords`] of a language           (optional)
//!   instructions.toml  an [`InstructionSet`]             (optional)
//!   images/*.png    figures shown by the manual          (optional, format 2)
//! ```
//!
//! A pack holds at least one of these parts. Its file name is
//! `<id>.<lang>.ksdoc` ([`file_name`]); the manifest repeats both.

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

use c64_i18n::tr;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::instructions::InstructionSet;
use crate::keywords::Keywords;
use crate::memory::MemoryMap;
use crate::model::{Block, Manual};

/// Newest version of the format known by this code: 3 added the language
/// of blocks of code.
pub const FORMAT: u32 = 3;
/// Version of a pack with figures and no code language.
const FORMAT_IMAGES: u32 = 2;
/// Version of a pack without images or code languages: still written for
/// these, so that older programs read them.
const FORMAT_TEXT: u32 = 1;
pub const EXTENSION: &str = "ksdoc";

const MANIFEST: &str = "manifest.toml";
const MANUAL: &str = "manual.json";
const MEMORY: &str = "memory.toml";
const KEYWORDS: &str = "keywords.toml";
const INSTRUCTIONS: &str = "instructions.toml";
/// Folder of the figures, in a pack and in the sources.
pub const IMAGES: &str = "images";

/// Where the content of a pack comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Source {
    /// Written for Kernal Studio (Markdown and TOML sources).
    Authored,
    /// Converted from an existing document (PDF, HTML, text…). `pdf` is
    /// the name written by the first versions, with an `importer` key that
    /// is now ignored.
    #[serde(alias = "pdf")]
    Document {
        /// Name of the file, without its folder, or address of the page.
        file: String,
        /// SHA-256 of the file, to recognize its edition.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        sha256: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    /// Identifier of the document, the same in every language: `prg`,
    /// `basic-v2`, `c64-memory`… Links between documents use it.
    pub id: String,
    /// Language code: `en`, `fr`…
    pub lang: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    pub source: Source,
    /// False for a pack converted from a copyrighted document: it is for
    /// the personal use of whoever converted it.
    pub redistributable: bool,
    /// Credit shown under the pages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credit: Option<String>,
    /// Program and version that wrote the pack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generator: Option<String>,
}

impl Manifest {
    pub fn new(id: &str, lang: &str, title: &str, source: Source) -> Self {
        Self {
            format: FORMAT_TEXT,
            id: id.into(),
            lang: lang.into(),
            title: title.into(),
            version: String::new(),
            redistributable: matches!(source, Source::Authored),
            source,
            credit: None,
            generator: Some(format!("c64-docs {}", env!("CARGO_PKG_VERSION"))),
        }
    }

    pub fn file_name(&self) -> String {
        file_name(&self.id, &self.lang)
    }
}

/// A pack in memory.
#[derive(Debug, Clone, PartialEq)]
pub struct Pack {
    pub manifest: Manifest,
    pub manual: Option<Manual>,
    pub memory: Option<MemoryMap>,
    pub keywords: Option<Keywords>,
    pub instructions: Option<InstructionSet>,
    /// Figures of the manual (PNG), by file name.
    pub images: BTreeMap<String, Vec<u8>>,
}

/// What a pack contains, for lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Parts {
    pub manual: bool,
    pub memory: bool,
    pub keywords: bool,
    pub instructions: bool,
}

impl Pack {
    pub fn new(manifest: Manifest) -> Self {
        Self {
            manifest,
            manual: None,
            memory: None,
            keywords: None,
            instructions: None,
            images: BTreeMap::new(),
        }
    }

    /// Sets the figures, and the format the pack needs.
    pub fn set_images(&mut self, images: BTreeMap<String, Vec<u8>>) {
        self.images = images;
        self.manifest.format = self.needed_format();
    }

    /// Oldest format that holds everything the pack uses, so that older
    /// programs keep reading the packs they can show.
    pub fn needed_format(&self) -> u32 {
        if self.has_code_languages() {
            FORMAT
        } else if !self.images.is_empty() {
            FORMAT_IMAGES
        } else {
            FORMAT_TEXT
        }
    }

    fn has_code_languages(&self) -> bool {
        self.manual.iter().flat_map(|m| &m.sections).any(|s| {
            s.blocks
                .iter()
                .any(|b| matches!(b, Block::Code(c) if c.language.is_some()))
        })
    }

    pub fn parts(&self) -> Parts {
        Parts {
            manual: self.manual.is_some(),
            memory: self.memory.is_some(),
            keywords: self.keywords.is_some(),
            instructions: self.instructions.is_some(),
        }
    }
}

/// `prg.en.ksdoc`.
pub fn file_name(id: &str, lang: &str) -> String {
    format!("{id}.{lang}.{EXTENSION}")
}

/// `prg.en.ksdoc` → `("prg", "en")`.
pub fn parse_file_name(name: &str) -> Option<(&str, &str)> {
    let stem = name.strip_suffix(EXTENSION)?.strip_suffix('.')?;
    let (id, lang) = stem.rsplit_once('.')?;
    (valid_id(id) && valid_lang(lang)).then_some((id, lang))
}

/// Lower-case letters, digits and dashes.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// `en`, `fr`, `pt-br`…
pub fn valid_lang(lang: &str) -> bool {
    let mut parts = lang.split('-');
    let main = parts.next().unwrap_or_default();
    (2..=3).contains(&main.len())
        && main.chars().all(|c| c.is_ascii_lowercase())
        && parts.all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// Name of a figure: lower-case letters, digits and dashes, then `.png`.
pub fn valid_image(name: &str) -> bool {
    name.strip_suffix(".png").is_some_and(valid_id)
}

/// SHA-256 of a file, in hexadecimal.
pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

type Archive<'a> = zip::ZipArchive<Cursor<&'a [u8]>>;

fn entry(archive: &mut Archive<'_>, name: &str) -> Result<Option<String>, String> {
    let mut file = match archive.by_name(name) {
        Ok(f) => f,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(tr!("damaged archive: {error}", error = e)),
    };
    let mut text = String::new();
    file.read_to_string(&mut text)
        .map_err(|e| tr!("damaged archive: {error}", error = e))?;
    Ok(Some(text))
}

fn open(bytes: &[u8]) -> Result<(Archive<'_>, Manifest), String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| tr!("not a documentation pack: {error}", error = e))?;
    let text = entry(&mut archive, MANIFEST)?
        .ok_or_else(|| tr!("not a documentation pack: manifest.toml is missing"))?;
    let manifest: Manifest = toml::from_str(&text)
        .map_err(|e| tr!("invalid {file}: {error}", file = MANIFEST, error = e))?;
    if manifest.format > FORMAT {
        return Err(tr!(
            "pack format {format} is too recent: update Kernal Studio",
            format = manifest.format
        ));
    }
    if !valid_id(&manifest.id) || !valid_lang(&manifest.lang) {
        return Err(tr!(
            "invalid identifier or language in the manifest: {id}, {lang}",
            id = manifest.id,
            lang = manifest.lang
        ));
    }
    Ok((archive, manifest))
}

/// Reads only the manifest (quick, to list the packs).
pub fn read_manifest(bytes: &[u8]) -> Result<Manifest, String> {
    open(bytes).map(|(_, m)| m)
}

/// Reads and checks a whole pack.
pub fn read(bytes: &[u8]) -> Result<Pack, String> {
    let (mut archive, manifest) = open(bytes)?;
    let invalid = |file: &str, e: &dyn std::fmt::Display| {
        tr!("invalid {file}: {error}", file = file, error = e)
    };
    let manual = entry(&mut archive, MANUAL)?
        .map(|t| serde_json::from_str::<Manual>(&t).map_err(|e| invalid(MANUAL, &e)))
        .transpose()?;
    let memory = entry(&mut archive, MEMORY)?
        .map(|t| toml::from_str::<MemoryMap>(&t).map_err(|e| invalid(MEMORY, &e)))
        .transpose()?;
    let keywords = entry(&mut archive, KEYWORDS)?
        .map(|t| toml::from_str::<Keywords>(&t).map_err(|e| invalid(KEYWORDS, &e)))
        .transpose()?;
    let instructions = entry(&mut archive, INSTRUCTIONS)?
        .map(|t| toml::from_str::<InstructionSet>(&t).map_err(|e| invalid(INSTRUCTIONS, &e)))
        .transpose()?;
    let prefix = format!("{IMAGES}/");
    let names: Vec<String> = archive
        .file_names()
        .filter_map(Result::ok)
        .filter_map(|n| n.strip_prefix(&prefix).map(String::from))
        .filter(|n| valid_image(n))
        .collect();
    let mut images = BTreeMap::new();
    for name in names {
        let mut data = Vec::new();
        archive
            .by_name(&format!("{prefix}{name}"))
            .map_err(|e| tr!("damaged archive: {error}", error = e))?
            .read_to_end(&mut data)
            .map_err(|e| tr!("damaged archive: {error}", error = e))?;
        images.insert(name, data);
    }
    let pack = Pack {
        manifest,
        manual,
        memory,
        keywords,
        instructions,
        images,
    };
    let problems = check(&pack);
    if let Some(first) = problems.first() {
        return Err(tr!("invalid pack: {problem}", problem = first));
    }
    Ok(pack)
}

/// Problems that make a pack unusable (messages in English: they are for
/// the authors of packs).
pub fn check(pack: &Pack) -> Vec<String> {
    let m = &pack.manifest;
    let mut problems = Vec::new();
    if !valid_id(&m.id) {
        problems.push(format!("bad identifier `{}`", m.id));
    }
    if !valid_lang(&m.lang) {
        problems.push(format!("bad language `{}`", m.lang));
    }
    if pack.parts() == Parts::default() {
        problems.push("the pack has no manual, memory map, keywords or instructions".into());
    }
    if m.format < pack.needed_format() {
        problems.push(format!(
            "format {} is too old for what the pack uses (needs {})",
            m.format,
            pack.needed_format()
        ));
    }
    if let Some(manual) = &pack.manual {
        if manual.id != m.id {
            problems.push(format!(
                "the manual is `{}` but the pack is `{}`",
                manual.id, m.id
            ));
        }
        let mut seen = std::collections::HashSet::new();
        for s in &manual.sections {
            if !seen.insert(&s.anchor) {
                problems.push(format!("anchor `{}` is used twice", s.anchor));
            }
            for b in &s.blocks {
                if let Block::Image { file, .. } = b
                    && !pack.images.contains_key(file)
                {
                    problems.push(format!("image `{file}` is missing"));
                }
                if let Block::Code(c) = b
                    && let Some(l) = &c.language
                    && !crate::model::CODE_LANGUAGES.contains(&l.as_str())
                {
                    problems.push(format!("unknown code language `{l}`"));
                }
            }
        }
    }
    for (name, data) in &pack.images {
        if !valid_image(name) {
            problems.push(format!("bad image name `{name}`"));
        }
        if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
            problems.push(format!("image `{name}` is not a PNG file"));
        }
    }
    if let Some(memory) = &pack.memory {
        problems.extend(memory.check());
    }
    if let Some(keywords) = &pack.keywords {
        problems.extend(keywords.check());
    }
    if let Some(instructions) = &pack.instructions {
        problems.extend(instructions.check());
    }
    problems
}

/// Writes a pack (checked first).
pub fn write(pack: &Pack) -> Result<Vec<u8>, String> {
    if let Some(first) = check(pack).first() {
        return Err(format!("invalid pack: {first}"));
    }
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut add_bytes = |name: &str, data: &[u8]| -> Result<(), String> {
        zip.start_file(name, options).map_err(|e| e.to_string())?;
        zip.write_all(data).map_err(|e| e.to_string())
    };
    let mut add = |name: &str, text: String| add_bytes(name, text.as_bytes());
    add(
        MANIFEST,
        toml::to_string(&pack.manifest).map_err(|e| e.to_string())?,
    )?;
    if let Some(manual) = &pack.manual {
        add(
            MANUAL,
            serde_json::to_string(manual).map_err(|e| e.to_string())?,
        )?;
    }
    if let Some(memory) = &pack.memory {
        add(MEMORY, toml::to_string(memory).map_err(|e| e.to_string())?)?;
    }
    if let Some(keywords) = &pack.keywords {
        add(
            KEYWORDS,
            toml::to_string(keywords).map_err(|e| e.to_string())?,
        )?;
    }
    if let Some(instructions) = &pack.instructions {
        add(
            INSTRUCTIONS,
            toml::to_string(instructions).map_err(|e| e.to_string())?,
        )?;
    }
    for (name, data) in &pack.images {
        add_bytes(&format!("{IMAGES}/{name}"), data)?;
    }
    let cursor = zip.finish().map_err(|e| e.to_string())?;
    Ok(cursor.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keywords::Keyword;
    use crate::memory::{Bank, Location};
    use crate::model::{Block, Inline, Section, Target};

    fn sample() -> Pack {
        let mut pack = Pack::new(Manifest::new("demo", "fr", "Démo", Source::Authored));
        pack.manual = Some(Manual {
            id: "demo".into(),
            title: "Démo".into(),
            sections: vec![Section {
                title: "Début".into(),
                anchor: "debut".into(),
                level: 1,
                blocks: vec![
                    Block::Paragraph(vec![
                        Inline::bold("Voir "),
                        Inline::link("LDA", Target::new("6510", "lda")),
                    ]),
                    Block::Table {
                        header: true,
                        rows: vec![vec![vec![Inline::code("$D020")]]],
                    },
                ],
            }],
        });
        pack.memory = Some(MemoryMap {
            regions: vec![],
            locations: vec![Location {
                addr: 0xD020,
                size: 1,
                bank: Bank::Io,
                name: "EXTCOL".into(),
                summary: "Couleur du bord".into(),
                access: Some("rw".into()),
                description: None,
                bits: vec![],
                values: vec![],
                link: Some("demo#debut".into()),
            }],
        });
        pack.keywords = Some(Keywords {
            language: "basic-v2".into(),
            keywords: vec![Keyword {
                name: "PRINT".into(),
                abbrev: Some("?".into()),
                token: Some(0x99),
                syntax: None,
                summary: "Écrit.".into(),
                description: None,
                link: None,
                section: None,
            }],
        });
        pack
    }

    #[test]
    fn round_trip() {
        let pack = sample();
        let bytes = write(&pack).unwrap();
        assert_eq!(read(&bytes).unwrap(), pack);
        assert_eq!(read_manifest(&bytes).unwrap(), pack.manifest);
    }

    #[test]
    fn code_languages_need_format_3_and_plain_code_stays_readable() {
        use crate::model::Code;
        let mut pack = sample();
        let blocks = &mut pack.manual.as_mut().unwrap().sections[0].blocks;
        blocks.push(Block::Code("plain".into()));
        pack.set_images(BTreeMap::new());
        assert_eq!(pack.manifest.format, 1);
        // Plain code is written as older programs read it.
        let json = serde_json::to_string(pack.manual.as_ref().unwrap()).unwrap();
        assert!(json.contains(r#"{"code":"plain"}"#), "{json}");

        let blocks = &mut pack.manual.as_mut().unwrap().sections[0].blocks;
        blocks.push(Block::Code(Code::new("lda #1", Some("asm"))));
        assert!(check(&pack).iter().any(|p| p.contains("too old")));
        pack.set_images(BTreeMap::new());
        assert_eq!(pack.manifest.format, FORMAT);
        assert!(check(&pack).is_empty(), "{:?}", check(&pack));
        assert_eq!(read(&write(&pack).unwrap()).unwrap(), pack);

        let blocks = &mut pack.manual.as_mut().unwrap().sections[0].blocks;
        blocks.push(Block::Code(Code::new("x", Some("cobol"))));
        assert!(check(&pack).iter().any(|p| p.contains("cobol")));
    }

    #[test]
    fn images_are_kept_and_checked() {
        let mut pack = sample();
        assert_eq!(pack.manifest.format, 1);
        let section = &mut pack.manual.as_mut().unwrap().sections[0];
        section.blocks.push(Block::Image {
            file: "wave.png".into(),
            caption: "Onde".into(),
        });
        assert!(write(&pack).is_err());
        let png = b"\x89PNG\r\n\x1a\n...".to_vec();
        pack.set_images([("wave.png".to_string(), png)].into());
        assert_eq!(pack.manifest.format, 2);
        let bytes = write(&pack).unwrap();
        assert_eq!(read(&bytes).unwrap(), pack);
        pack.set_images([("wave.png".to_string(), b"GIF".to_vec())].into());
        assert!(write(&pack).is_err());
        assert!(!valid_image("../a.png"));
    }

    #[test]
    fn rejects_bad_packs() {
        assert!(read(b"not a zip").is_err());
        let mut pack = sample();
        pack.manual.as_mut().unwrap().id = "other".into();
        assert!(write(&pack).is_err());
        let empty = Pack::new(Manifest::new("demo", "fr", "x", Source::Authored));
        assert!(write(&empty).is_err());
        let mut future = sample();
        future.manifest.format = FORMAT + 1;
        let bytes = write(&future).unwrap();
        assert!(read(&bytes).is_err());
    }

    #[test]
    fn sources_of_the_first_packs_are_read() {
        let read = |t: &str| toml::from_str::<Source>(t).unwrap();
        let document = Source::Document {
            file: "a.pdf".into(),
            sha256: "00".into(),
        };
        let old = "kind = \"pdf\"\nfile = \"a.pdf\"\nsha256 = \"00\"\nimporter = \"prg\"\n";
        assert_eq!(read(old), document);
        assert_eq!(read(&toml::to_string(&document).unwrap()), document);
        read("kind = \"document\"\nfile = \"https://example.org/\"\n");
    }

    #[test]
    fn file_names() {
        assert_eq!(file_name("prg", "en"), "prg.en.ksdoc");
        assert_eq!(
            parse_file_name("c64-memory.fr.ksdoc"),
            Some(("c64-memory", "fr"))
        );
        assert_eq!(
            parse_file_name("basic.pt-br.ksdoc"),
            Some(("basic", "pt-br"))
        );
        assert_eq!(parse_file_name("prg.ksdoc"), None);
        assert_eq!(parse_file_name("Prg.en.ksdoc"), None);
        assert_eq!(parse_file_name("prg.en.zip"), None);
    }
}
