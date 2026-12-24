//! The documentation packs found on the computer, read at startup.
//!
//! Folders are searched in order: the user's (packs downloaded or
//! imported), then the installed ones (written for Kernal
//! Studio). For a given document and language, the first pack found wins.

use std::path::{Path, PathBuf};

use crate::model::Manual;
use crate::pack::{self, EXTENSION, Manifest, Pack};
use crate::search::Index;

/// Where a pack was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Folder of the user, `~/.config/kernal-studio/doc`.
    User,
    /// Installed with Kernal Studio, `<prefix>/share/kernal-studio/doc`.
    Installed,
}

/// A pack ready to show.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub pack: Pack,
    pub path: PathBuf,
    pub origin: Origin,
    /// What the documentation window shows: the prose of the pack followed
    /// by pages generated from its memory map and keywords.
    pub manual: Manual,
    pub index: Index,
}

#[derive(Debug, Default)]
pub struct Catalog {
    pub packs: Vec<Loaded>,
    /// Files that could not be read, with the reason.
    pub errors: Vec<(PathBuf, String)>,
}

/// `.ksdoc` files of a folder, sorted (none if it does not exist).
pub fn files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == EXTENSION))
        .collect();
    files.sort();
    files
}

/// Manifests of the packs of a folder (quick: for lists).
pub fn manifests(dir: &Path) -> Vec<(PathBuf, Result<Manifest, String>)> {
    files(dir)
        .into_iter()
        .map(|p| {
            let m = std::fs::read(&p)
                .map_err(|e| e.to_string())
                .and_then(|b| pack::read_manifest(&b));
            (p, m)
        })
        .collect()
}

impl Catalog {
    /// Reads every pack of the folders.
    pub fn load(dirs: &[(PathBuf, Origin)]) -> Self {
        let mut catalog = Catalog::default();
        for (dir, origin) in dirs {
            for path in files(dir) {
                let pack = std::fs::read(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|bytes| pack::read(&bytes));
                match pack {
                    Ok(pack) => {
                        let m = &pack.manifest;
                        if catalog.get(&m.id, &m.lang).is_some() {
                            continue;
                        }
                        let manual = crate::generated::manual(&pack);
                        catalog.packs.push(Loaded {
                            index: Index::new(&manual),
                            manual,
                            pack,
                            path,
                            origin: *origin,
                        });
                    }
                    Err(e) => catalog.errors.push((path, e)),
                }
            }
        }
        catalog
    }

    pub fn get(&self, id: &str, lang: &str) -> Option<&Loaded> {
        self.packs
            .iter()
            .find(|l| l.pack.manifest.id == id && l.pack.manifest.lang == lang)
    }

    /// Languages available for a document.
    pub fn langs(&self, id: &str) -> Vec<&str> {
        let mut v: Vec<&str> = self
            .packs
            .iter()
            .filter(|l| l.pack.manifest.id == id)
            .map(|l| l.pack.manifest.lang.as_str())
            .collect();
        v.sort_unstable();
        v
    }

    /// The pack of a document in the first available language of `prefs`,
    /// otherwise in any language.
    pub fn choose(&self, id: &str, prefs: &[&str]) -> Option<&Loaded> {
        prefs
            .iter()
            .find_map(|lang| self.get(id, lang))
            .or_else(|| self.packs.iter().find(|l| l.pack.manifest.id == id))
    }

    /// Identifiers of the documents, once each, in the order found.
    pub fn ids(&self) -> Vec<&str> {
        let mut ids: Vec<&str> = Vec::new();
        for l in &self.packs {
            if !ids.contains(&l.pack.manifest.id.as_str()) {
                ids.push(&l.pack.manifest.id);
            }
        }
        ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::{Location, MemoryMap};
    use crate::pack::Source;

    fn write(dir: &Path, id: &str, lang: &str, title: &str) {
        let mut p = Pack::new(Manifest::new(id, lang, title, Source::Authored));
        p.memory = Some(MemoryMap {
            regions: vec![],
            locations: vec![Location {
                addr: 0xD020,
                size: 1,
                bank: crate::memory::Bank::Io,
                name: "EXTCOL".into(),
                summary: "Border".into(),
                access: None,
                description: None,
                bits: vec![],
                values: vec![],
                link: None,
            }],
        });
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(p.manifest.file_name()), pack::write(&p).unwrap()).unwrap();
    }

    #[test]
    fn first_folder_wins_and_languages_are_chosen() {
        let root = std::env::temp_dir().join(format!("ksdoc-catalog-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (user, installed) = (root.join("user"), root.join("installed"));
        write(&user, "c64-memory", "fr", "Mine");
        write(&installed, "c64-memory", "fr", "Installed");
        write(&installed, "c64-memory", "en", "Installed EN");
        std::fs::write(user.join("broken.en.ksdoc"), b"junk").unwrap();
        let c = Catalog::load(&[(user, Origin::User), (installed, Origin::Installed)]);
        std::fs::remove_dir_all(&root).unwrap();

        assert_eq!(c.errors.len(), 1);
        assert_eq!(c.packs.len(), 2);
        assert_eq!(
            c.get("c64-memory", "fr").unwrap().pack.manifest.title,
            "Mine"
        );
        assert_eq!(c.langs("c64-memory"), ["en", "fr"]);
        assert_eq!(
            c.choose("c64-memory", &["de", "en"])
                .unwrap()
                .pack
                .manifest
                .lang,
            "en"
        );
        assert!(c.choose("c64-memory", &["de"]).is_some());
        assert_eq!(c.ids(), ["c64-memory"]);
        // Generated pages for a memory map without prose.
        assert!(!c.packs[0].manual.sections.is_empty());
    }
}
