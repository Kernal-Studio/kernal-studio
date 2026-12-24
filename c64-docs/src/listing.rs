//! List of the packs of a folder, `index.toml`, published next to them in
//! the documentation repository: a client reads it to know which packs
//! exist, whether its own are older (their versions, see
//! [`next_version`]), and checks each download against its SHA-256 before
//! installing it.
//!
//! ```toml
//! format = 1
//!
//! [[pack]]
//! file = "basic-v2.fr.ksdoc"
//! id = "basic-v2"
//! lang = "fr"
//! title = "BASIC V2"
//! version = "1.2.0"
//! size = 24573
//! sha256 = "…"
//! ```

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::pack;

pub const FILE: &str = "index.toml";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub file: String,
    pub id: String,
    pub lang: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    /// Newest version of the pack format among the listed packs.
    pub format: u32,
    #[serde(default, rename = "pack")]
    pub packs: Vec<Entry>,
}

impl Listing {
    /// Lists the packs of a folder (each one read and checked).
    pub fn of_folder(dir: &Path) -> Result<Self, String> {
        let mut packs = Vec::new();
        let mut format = 1;
        for path in crate::catalog::files(dir) {
            let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let p = pack::read(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            let m = p.manifest;
            format = format.max(m.format);
            packs.push(Entry {
                file: m.file_name(),
                id: m.id,
                lang: m.lang,
                title: m.title,
                version: m.version,
                size: bytes.len() as u64,
                sha256: pack::sha256(&bytes),
            });
        }
        Ok(Self { format, packs })
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }

    pub fn to_toml(&self) -> String {
        toml::to_string(self).expect("a listing is always serializable")
    }
}

/// Version of a pack, `X.Y.Z` (decision 0048): X major (the document
/// rewritten), Y minor (content added: a chapter, a section, entries),
/// Z correction (typos, fixes). Missing parts read as 0 (`"1"` = 1.0.0), a
/// text that is not a version as 0.0.0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl Version {
    pub const FIRST: Version = Version {
        major: 1,
        minor: 0,
        patch: 0,
    };

    pub fn parse(text: &str) -> Self {
        let mut parts = text.trim().split('.').map(|p| {
            let digits: String = p.chars().take_while(char::is_ascii_digit).collect();
            digits.parse::<u64>().unwrap_or(0)
        });
        Version {
            major: parts.next().unwrap_or(0),
            minor: parts.next().unwrap_or(0),
            patch: parts.next().unwrap_or(0),
        }
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Whether two packs say the same thing, whatever their version and the
/// program that wrote them.
fn same_content(a: &pack::Pack, b: &pack::Pack) -> bool {
    let bare = |p: &pack::Pack| {
        let mut p = p.clone();
        p.manifest.version.clear();
        p.manifest.generator = None;
        p
    };
    bare(a) == bare(b)
}

/// Anchors of every page of a pack (prose and generated pages).
fn anchors(p: &pack::Pack) -> std::collections::BTreeSet<String> {
    crate::generated::manual(p)
        .sections
        .into_iter()
        .map(|s| s.anchor)
        .collect()
}

/// Version of a pack just built, given the one published before it:
/// - nothing changed: the same version;
/// - a page was added (a new anchor: chapter, section, location, keyword,
///   instruction): next minor version, `X.Y+1.0`;
/// - anything else changed: next correction, `X.Y.Z+1`;
/// - the `version` of the sources (`manual.toml`) is a floor: writing
///   `version = "2"` there after a rewrite gives 2.0.0.
///
/// A new pack starts at 1.0.0, or at its sources' version. Versions only
/// grow, so that a client can tell an update.
pub fn next_version(built: &pack::Pack, previous: Option<&pack::Pack>) -> String {
    let floor = Version::parse(&built.manifest.version);
    let version = match previous {
        None => floor.max(Version::FIRST),
        Some(p) => {
            let old = Version::parse(&p.manifest.version).max(Version::FIRST);
            let auto = if same_content(built, p) {
                old
            } else if anchors(built).difference(&anchors(p)).next().is_some() {
                Version {
                    minor: old.minor + 1,
                    patch: 0,
                    ..old
                }
            } else {
                Version {
                    patch: old.patch + 1,
                    ..old
                }
            };
            auto.max(floor)
        }
    };
    version.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::{Bank, Location, MemoryMap};
    use crate::pack::{Manifest, Pack, Source};

    #[test]
    fn lists_a_folder() {
        let dir = std::env::temp_dir().join(format!("ksdoc-listing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Pack::new(Manifest::new("demo", "fr", "Démo", Source::Authored));
        p.memory = Some(MemoryMap {
            regions: vec![],
            locations: vec![Location {
                addr: 0xD020,
                size: 1,
                bank: Bank::Io,
                name: "EXTCOL".into(),
                summary: "Bord".into(),
                access: None,
                description: None,
                bits: vec![],
                values: vec![],
                link: None,
            }],
        });
        let bytes = pack::write(&p).unwrap();
        std::fs::write(dir.join("demo.fr.ksdoc"), &bytes).unwrap();
        let listing = Listing::of_folder(&dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(listing.packs.len(), 1);
        let e = &listing.packs[0];
        assert_eq!((e.file.as_str(), e.lang.as_str()), ("demo.fr.ksdoc", "fr"));
        assert_eq!(e.size, bytes.len() as u64);
        assert_eq!(e.sha256, pack::sha256(&bytes));
        assert_eq!(Listing::parse(&listing.to_toml()).unwrap(), listing);
    }

    #[test]
    fn versions_follow_the_changes() {
        let mut built = Pack::new(Manifest::new("demo", "en", "Demo", Source::Authored));
        built.manual = Some(crate::model::Manual {
            id: "demo".into(),
            title: "Demo".into(),
            sections: vec![crate::model::Section {
                title: "One".into(),
                anchor: "one".into(),
                level: 1,
                blocks: vec![],
            }],
        });
        assert_eq!(next_version(&built, None), "1.0.0");
        let mut published = built.clone();
        published.manifest.version = "1".into();
        published.manifest.generator = Some("c64-docs 0.1".into());
        // Same content, written by another program: same version.
        assert_eq!(next_version(&built, Some(&published)), "1.0.0");
        published.manifest.version = "1.2.3".into();
        // A correction.
        built.manifest.title = "Demo, corrected".into();
        assert_eq!(next_version(&built, Some(&published)), "1.2.4");
        // A new section.
        let mut more = built.clone();
        let m = more.manual.as_mut().unwrap();
        let mut s = m.sections[0].clone();
        s.anchor = "two".into();
        m.sections.push(s);
        assert_eq!(next_version(&more, Some(&published)), "1.3.0");
        // A rewrite, declared in the sources.
        built.manifest.version = "2".into();
        assert_eq!(next_version(&built, Some(&published)), "2.0.0");
        assert_eq!(Version::parse("1.0"), Version::FIRST);
        assert!(Version::parse("1.10.0") > Version::parse("1.9.4"));
        assert_eq!(Version::parse("beta"), Version::default());
    }
}
