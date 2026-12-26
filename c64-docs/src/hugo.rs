//! Turns packs into pages of a static site made with Hugo, for a site whose
//! languages each have their content folder:
//!
//! ```text
//! <content>/<lang>/docs/<id>/
//!   _index.md        title of the manual
//!   <chapter>.md     one page per section of level 1, named after its anchor
//!   images/*.png
//! ```
//!
//! The names are the same in every language, and so is `translationKey`.
//! The pages have the type `docs`: their look is up to the layouts of the
//! site. The title is in the front matter, not in the text. A link to a
//! manual that is not exported with the others becomes plain text.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::decompile::markdown;
use crate::generated;
use crate::model::{Block, Inline, Manual, Section, Target, plain};
use crate::pack::{IMAGES, Pack};

/// Section of the site that holds the manuals, and type of their pages.
const SECTION: &str = "docs";
const INDEX: &str = "_index.md";
/// Mark of the folders written here: no other one is ever replaced.
const GENERATOR: &str = "ksdoc hugo";
/// Longest description, in characters.
const DESCRIPTION: usize = 160;

#[derive(Serialize)]
struct FrontMatter<'a> {
    title: &'a str,
    #[serde(skip_serializing_if = "String::is_empty")]
    description: String,
    weight: usize,
    r#type: &'static str,
    #[serde(rename = "translationKey")]
    translation_key: String,
    params: Params,
}

#[derive(Serialize)]
struct Params {
    generator: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    credit: Option<String>,
}

/// Files of one manual in one language.
pub struct Folder {
    /// Place in the content folder of the site.
    pub path: PathBuf,
    pub files: Vec<(PathBuf, Vec<u8>)>,
}

/// Pages of the packs, which are kept in the order given.
pub fn export(packs: &[Pack]) -> Result<Vec<Folder>, String> {
    let manuals: Vec<Manual> = packs.iter().map(generated::manual).collect();
    // Page of each section, by manual and anchor.
    let mut pages: BTreeMap<(&str, &str), &str> = BTreeMap::new();
    for manual in &manuals {
        for chapter in chapters(manual) {
            for section in chapter {
                pages.insert((&manual.id, &section.anchor), &chapter[0].anchor);
            }
        }
    }
    let mut ids: Vec<&str> = Vec::new();
    let mut folders = Vec::new();
    for (pack, manual) in packs.iter().zip(&manuals) {
        let m = &pack.manifest;
        if !m.redistributable {
            return Err(format!("{} must not be published", m.file_name()));
        }
        if !ids.contains(&m.id.as_str()) {
            ids.push(&m.id);
        }
        let params = || Params {
            generator: GENERATOR,
            credit: m.credit.clone(),
        };
        let index = FrontMatter {
            title: &m.title,
            description: String::new(),
            weight: ids.iter().position(|i| *i == m.id).unwrap_or_default() + 1,
            r#type: SECTION,
            translation_key: m.id.clone(),
            params: params(),
        };
        let mut files = vec![(PathBuf::from(INDEX), page(&index, "")?)];
        let mut names = BTreeSet::new();
        for (i, chapter) in chapters(manual).into_iter().enumerate() {
            let anchor = &chapter[0].anchor;
            if !names.insert(anchor) {
                return Err(format!("{}: two chapters `{anchor}`", m.file_name()));
            }
            let mut sections = chapter.to_vec();
            for section in &mut sections {
                for block in &mut section.blocks {
                    relink(block, &manual.id, anchor, &pages);
                }
            }
            let text = markdown(&sections, &manual.id)?;
            // The first line is the title, already in the front matter.
            let text = text.split_once('\n').map_or("", |(_, rest)| rest);
            let front = FrontMatter {
                title: &chapter[0].title,
                description: description(&chapter[0]),
                weight: i + 1,
                r#type: SECTION,
                translation_key: format!("{}/{anchor}", m.id),
                params: params(),
            };
            files.push((PathBuf::from(format!("{anchor}.md")), page(&front, text)?));
        }
        for (name, data) in &pack.images {
            files.push((Path::new(IMAGES).join(name), data.clone()));
        }
        folders.push(Folder {
            path: Path::new(&m.lang).join(SECTION).join(&m.id),
            files,
        });
    }
    Ok(folders)
}

/// Sections of each chapter; it starts at a section of level 1.
fn chapters(manual: &Manual) -> Vec<&[Section]> {
    manual
        .sections
        .chunk_by(|_, next| next.level != 1)
        .collect()
}

fn page(front: &FrontMatter, text: &str) -> Result<Vec<u8>, String> {
    let front = toml::to_string(front).map_err(|e| e.to_string())?;
    let text = text.trim_start();
    // Hugo would read these as its own commands.
    if text.contains("{{<") || text.contains("{{%") {
        return Err("`{{<` and `{{%` cannot be written for Hugo".into());
    }
    let blank = if text.is_empty() { "" } else { "\n" };
    Ok(format!("+++\n{front}+++\n{blank}{text}").into_bytes())
}

/// Start of the first paragraph, cut between two words.
fn description(section: &Section) -> String {
    let first = section.blocks.iter().find_map(|b| match b {
        Block::Paragraph(p) => Some(plain(p)),
        _ => None,
    });
    let mut out = String::new();
    for word in first.unwrap_or_default().split_whitespace() {
        if out.chars().count() + word.chars().count() >= DESCRIPTION {
            out.push('…');
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out += word;
    }
    out
}

/// Makes the links of a block lead to the pages of the site.
fn relink(block: &mut Block, doc: &str, chapter: &str, pages: &BTreeMap<(&str, &str), &str>) {
    let fix = |inlines: &mut Vec<Inline>| {
        for inline in inlines {
            let Some(link) = &inline.link else { continue };
            let page = pages.get(&(link.manual.as_str(), link.anchor.as_str()));
            inline.link = page.map(|page| match link.manual == doc {
                true if *page == chapter => link.clone(),
                true => Target::new(&format!("../{page}/"), &link.anchor),
                false => Target::new(&format!("../../{}/{page}/", link.manual), &link.anchor),
            });
        }
    };
    match block {
        Block::Paragraph(p) => fix(p),
        Block::List(items) => items.iter_mut().for_each(fix),
        Block::Table { rows, .. } => rows.iter_mut().flatten().for_each(fix),
        Block::Heading(_) | Block::Code(_) | Block::Image { .. } => {}
    }
}

impl Folder {
    /// Writes the pages in the content folder of the site, in place of those
    /// of the previous export. Returns the folder of the manual.
    pub fn write(&self, content: &Path) -> Result<PathBuf, String> {
        let dir = content.join(&self.path);
        let error = |path: &Path, e: std::io::Error| format!("{}: {e}", path.display());
        if dir.exists() {
            let index = std::fs::read_to_string(dir.join(INDEX)).unwrap_or_default();
            if !index.contains(&format!("generator = \"{GENERATOR}\"")) {
                return Err(format!(
                    "{} was not written by ksdoc: it is left as it is",
                    dir.display()
                ));
            }
            std::fs::remove_dir_all(&dir).map_err(|e| error(&dir, e))?;
        }
        for (path, data) in &self.files {
            let path = dir.join(path);
            let parent = path.parent().unwrap_or(&dir);
            std::fs::create_dir_all(parent).map_err(|e| error(parent, e))?;
            std::fs::write(&path, data).map_err(|e| error(&path, e))?;
        }
        Ok(dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authored::sections_of;
    use crate::pack::{Manifest, Source};

    fn pack(id: &str, lang: &str, text: &str) -> Pack {
        let mut p = Pack::new(Manifest::new(id, lang, "The \"Title\"", Source::Authored));
        p.manual = Some(Manual {
            id: id.into(),
            title: "Title".into(),
            sections: sections_of(text, id).unwrap(),
        });
        p
    }

    const TEXT: &str = "# One {#one}\n\nFirst [near](#part), [far](#two), [deep](#deep), \
        [other](b#x), [absent](c#x).\n\n![A wave](images/wave.png)\n\n## Part {#part}\n\nText.\n\n\
        # Two {#two}\n\n- [back](#part)\n\n### Deep {#deep}\n";

    fn text(folder: &Folder, name: &str) -> String {
        let (_, data) = folder
            .files
            .iter()
            .find(|(p, _)| p == Path::new(name))
            .unwrap();
        String::from_utf8(data.clone()).unwrap()
    }

    #[test]
    fn one_page_per_chapter_with_links_between_them() {
        let mut a = pack("a", "en", TEXT);
        a.images.insert("wave.png".into(), vec![1]);
        let folders = export(&[a, pack("a", "fr", TEXT), pack("b", "en", "# X {#x}\n")]).unwrap();
        let paths: Vec<_> = folders.iter().map(|f| f.path.as_path()).collect();
        assert_eq!(
            paths,
            ["en/docs/a", "fr/docs/a", "en/docs/b"].map(Path::new)
        );
        let one = text(&folders[0], "one.md");
        assert!(one.starts_with("+++\ntitle = \"One\"\n"), "{one}");
        assert!(one.contains("translationKey = \"a/one\""));
        assert!(!one.contains("# One"));
        assert!(one.contains(
            "First [near](#part), [far](../two/#two), [deep](../two/#deep), \
             [other](../../b/x/#x), absent."
        ));
        assert!(one.contains("![A wave](../images/wave.png)"));
        assert!(one.contains("\n## Part {#part}\n"));
        assert!(text(&folders[0], "two.md").contains("- [back](../one/#part)"));
        assert!(text(&folders[0], INDEX).contains("title = 'The \"Title\"'"));
        assert!(text(&folders[2], INDEX).contains("weight = 2"));
    }

    #[test]
    fn a_private_manual_is_refused() {
        let mut p = pack("a", "en", "# One\n");
        p.manifest.redistributable = false;
        assert!(export(&[p]).is_err());
    }

    #[test]
    fn replaces_only_its_own_folder() {
        let out = std::env::temp_dir().join(format!("ksdoc-hugo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        let old = export(&[pack("a", "en", TEXT)]).unwrap();
        let new = export(&[pack("a", "en", "# One {#one}\n")]).unwrap();
        let dir = old[0].write(&out).unwrap();
        assert!(dir.join("two.md").exists());
        new[0].write(&out).unwrap();
        assert!(dir.join("one.md").exists());
        assert!(!dir.join("two.md").exists());
        std::fs::write(dir.join(INDEX), "mine").unwrap();
        assert!(new[0].write(&out).is_err());
        assert!(dir.join("one.md").exists());
        std::fs::remove_dir_all(&out).unwrap();
    }
}
