//! Download of documentation packs from the documentation repository
//! (<https://github.com/Kernal-Studio/docs>), into the user's folder.
//!
//! Unlike the test files, the packs follow the `master` branch: new
//! documents and corrections are offered without a new version of the IDE.
//! The list (`dist/index.toml`) gives the SHA-256 of each pack; every pack
//! is checked against it, read and validated, and nothing is written until
//! all the chosen packs have been received.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use c64_docs::listing::{self, Entry, Listing, Version};
use c64_docs::pack;
use c64_i18n::tr;

/// Page of the repository, for the user.
pub const REPOSITORY: &str = "https://github.com/Kernal-Studio/docs";
/// Folder of the published packs.
const BASE: &str = "https://raw.githubusercontent.com/Kernal-Studio/docs/master/dist";

/// Largest accepted pack (the largest one is about 25 KB).
const MAX_PACK_SIZE: u64 = 16 * 1024 * 1024;
/// Largest accepted list.
const MAX_LISTING_SIZE: u64 = 1024 * 1024;

/// What the threads send.
pub enum Event {
    /// The list of the published packs.
    Listing(Result<Listing, String>),
    /// Packs received, out of the total.
    Progress(usize, usize),
    /// Names of the installed files, or the error to show.
    Done(Result<Vec<String>, String>),
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(120)))
        .https_only(true)
        .build()
        .into()
}

fn fetch(agent: &ureq::Agent, file: &str, limit: u64) -> Result<Vec<u8>, String> {
    agent
        .get(&format!("{BASE}/{file}"))
        .call()
        .and_then(|mut r| r.body_mut().with_config().limit(limit).read_to_vec())
        .map_err(|e| tr!("Cannot download {file}: {error}", file = file, error = e))
}

/// Reads the list of the published packs; `wake` is called when it arrives.
pub fn fetch_listing(wake: impl Fn() + Send + 'static) -> mpsc::Receiver<Event> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = fetch(&agent(), listing::FILE, MAX_LISTING_SIZE).and_then(|bytes| {
            let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
            parse_listing(&text)
        });
        let _ = tx.send(Event::Listing(result));
        wake();
    });
    rx
}

/// Reads a list, refused if its packs are of a newer format.
fn parse_listing(text: &str) -> Result<Listing, String> {
    let listing = Listing::parse(text).map_err(|e| {
        tr!(
            "The list of the documentation is invalid: {error}",
            error = e
        )
    })?;
    if listing.format > pack::FORMAT {
        return Err(
            tr!("The published documentation needs a newer version of Kernal Studio.").into(),
        );
    }
    Ok(listing)
}

/// Downloads the chosen packs into `dir`; `wake` is called after each event.
pub fn start(
    entries: Vec<Entry>,
    dir: PathBuf,
    wake: impl Fn() + Send + 'static,
) -> mpsc::Receiver<Event> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let agent = agent();
        let result = install(
            &dir,
            &entries,
            |file| fetch(&agent, file, MAX_PACK_SIZE),
            |done, total| {
                let _ = tx.send(Event::Progress(done, total));
                wake();
            },
        );
        let _ = tx.send(Event::Done(result));
        wake();
    });
    rx
}

/// State of a published pack on this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// No pack of this name.
    New,
    /// An older pack of this name (its version), which the published one
    /// updates.
    Older(Version),
    /// A different pack of this name that is not older (corrected or built
    /// on this computer, or without a version number).
    Changed,
    /// The same pack is already there.
    Installed,
}

/// Compares a published pack with those of the folders (the first one found
/// is the one the IDE reads).
pub fn state(entry: &Entry, dirs: &[PathBuf]) -> State {
    let Some(local) = dirs
        .iter()
        .map(|d| d.join(&entry.file))
        .find(|p| p.is_file())
    else {
        return State::New;
    };
    let Ok(bytes) = std::fs::read(&local) else {
        return State::Changed;
    };
    if pack::sha256(&bytes) == entry.sha256 {
        return State::Installed;
    }
    let published = Version::parse(&entry.version);
    match pack::read_manifest(&bytes).map(|m| Version::parse(&m.version)) {
        Ok(mine) if mine < published => State::Older(mine),
        _ => State::Changed,
    }
}

/// Version of the first copy here of a published pack, if there is one.
pub fn local_version(entry: &Entry, dirs: &[PathBuf]) -> Option<String> {
    let local = dirs
        .iter()
        .map(|d| d.join(&entry.file))
        .find(|p| p.is_file())?;
    let bytes = std::fs::read(local).ok()?;
    pack::read_manifest(&bytes).ok().map(|m| m.version)
}

/// Fetches and checks every chosen pack, then writes them in `dir`. Other
/// files of the folder are left alone.
fn install(
    dir: &Path,
    entries: &[Entry],
    fetch: impl Fn(&str) -> Result<Vec<u8>, String>,
    progress: impl Fn(usize, usize),
) -> Result<Vec<String>, String> {
    let mut received = Vec::with_capacity(entries.len());
    progress(0, entries.len());
    for entry in entries {
        // The name comes from the list: it must be a plain pack name, the one
        // of its content, so that nothing is written outside `dir`.
        if pack::parse_file_name(&entry.file) != Some((entry.id.as_str(), entry.lang.as_str())) {
            return Err(tr!(
                "{file} is not a valid pack name. Nothing was installed.",
                file = entry.file
            ));
        }
        let data = fetch(&entry.file)?;
        if pack::sha256(&data) != entry.sha256 {
            return Err(tr!(
                "The downloaded file {file} is invalid. Nothing was installed.",
                file = entry.file
            ));
        }
        let p = pack::read(&data).map_err(|e| {
            tr!(
                "{file} cannot be imported: {error}",
                file = entry.file,
                error = e
            )
        })?;
        if p.manifest.file_name() != entry.file {
            return Err(tr!(
                "{file} is not a valid pack name. Nothing was installed.",
                file = entry.file
            ));
        }
        received.push((entry.file.clone(), data));
        progress(received.len(), entries.len());
    }
    let mut names = Vec::with_capacity(received.len());
    for (file, data) in received {
        let path = dir.join(&file);
        write(&path, &data).map_err(|e| {
            tr!(
                "Cannot write {path}: {error}",
                path = path.display(),
                error = e
            )
        })?;
        names.push(file);
    }
    Ok(names)
}

/// Writes next to the destination, then renames: never a truncated file.
fn write(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    std::fs::write(&part, data)?;
    std::fs::rename(&part, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests::TempDir;
    use c64_docs::keywords::{Keyword, Keywords};
    use c64_docs::pack::{Manifest, Pack, Source};

    fn pack_bytes(id: &str, lang: &str) -> Vec<u8> {
        let mut p = Pack::new(Manifest::new(id, lang, "Demo", Source::Authored));
        p.keywords = Some(Keywords {
            language: "basic-v2".into(),
            keywords: vec![Keyword {
                name: "PRINT".into(),
                abbrev: None,
                token: Some(0x99),
                syntax: None,
                summary: "Prints.".into(),
                description: None,
                link: None,
                section: None,
            }],
        });
        pack::write(&p).unwrap()
    }

    fn entry(id: &str, lang: &str, data: &[u8]) -> Entry {
        Entry {
            file: pack::file_name(id, lang),
            id: id.into(),
            lang: lang.into(),
            title: "Demo".into(),
            version: String::new(),
            size: data.len() as u64,
            sha256: pack::sha256(data),
        }
    }

    #[test]
    fn packs_are_installed_and_states_follow() {
        let tmp = TempDir::new();
        let (a, b) = (pack_bytes("demo", "en"), pack_bytes("demo", "fr"));
        let entries = vec![entry("demo", "en", &a), entry("demo", "fr", &b)];
        assert_eq!(state(&entries[0], std::slice::from_ref(&tmp.0)), State::New);
        std::fs::write(tmp.0.join("mine.en.ksdoc"), "x").unwrap();
        let fetch = |f: &str| {
            Ok(if f.contains(".en.") {
                a.clone()
            } else {
                b.clone()
            })
        };
        let last = std::cell::Cell::new((0, 0));
        let names = install(&tmp.0, &entries, fetch, |d, t| last.set((d, t))).unwrap();
        assert_eq!(names, ["demo.en.ksdoc", "demo.fr.ksdoc"]);
        assert_eq!(last.get(), (2, 2));
        assert!(tmp.0.join("mine.en.ksdoc").is_file());
        assert!(!tmp.0.join("demo.en.ksdoc.part").exists());
        assert_eq!(
            state(&entries[0], std::slice::from_ref(&tmp.0)),
            State::Installed
        );
        std::fs::write(tmp.0.join("demo.fr.ksdoc"), "older").unwrap();
        assert_eq!(
            state(&entries[1], std::slice::from_ref(&tmp.0)),
            State::Changed
        );
        // A local pack with a lower version number is an update.
        let mut newer = entry("demo", "en", b"other bytes");
        newer.version = "1.1.0".into();
        let local = |v: &str| {
            let mut p = pack::read(&a).unwrap();
            p.manifest.version = v.into();
            std::fs::write(tmp.0.join("demo.en.ksdoc"), pack::write(&p).unwrap()).unwrap();
        };
        local("1.0.4");
        assert_eq!(
            state(&newer, std::slice::from_ref(&tmp.0)),
            State::Older(Version::parse("1.0.4"))
        );
        local("1.1");
        assert_eq!(state(&newer, std::slice::from_ref(&tmp.0)), State::Changed);
    }

    #[test]
    fn nothing_is_written_on_error() {
        let tmp = TempDir::new();
        let dir = tmp.0.join("out");
        let a = pack_bytes("demo", "en");
        let good = entry("demo", "en", &a);
        // Wrong checksum for the second pack.
        let mut bad_sum = entry("demo", "fr", &a);
        bad_sum.sha256 = "0".repeat(64);
        let fetch = |_: &str| Ok(a.clone());
        assert!(install(&dir, &[good.clone(), bad_sum], fetch, |_, _| ()).is_err());
        // A name leading out of the folder.
        let mut escape = good.clone();
        escape.file = "../demo.en.ksdoc".into();
        assert!(install(&dir, &[escape], fetch, |_, _| ()).is_err());
        // A pack whose content is another document than announced.
        let mut other = entry("other", "en", &a);
        other.sha256 = pack::sha256(&a);
        assert!(install(&dir, &[other], fetch, |_, _| ()).is_err());
        // Network error.
        let offline = |_: &str| Err("offline".to_string());
        assert_eq!(
            install(&dir, &[good], offline, |_, _| ()),
            Err("offline".into())
        );
        assert!(!dir.exists());
    }

    #[test]
    fn newer_formats_are_refused() {
        assert!(parse_listing("format = 1\n").is_ok());
        assert!(parse_listing(&format!("format = {}\n", pack::FORMAT + 1)).is_err());
        assert!(parse_listing("junk").is_err());
    }

    /// Real list: `cargo test -p c64-ide -- --ignored real_listing`.
    #[test]
    #[ignore = "needs the network"]
    fn real_listing() {
        let rx = fetch_listing(|| ());
        let Ok(Event::Listing(Ok(listing))) = rx.recv() else {
            panic!("no list");
        };
        assert!(!listing.packs.is_empty());
        let tmp = TempDir::new();
        let rx = start(listing.packs.clone(), tmp.0.clone(), || ());
        let result = rx.iter().find_map(|e| match e {
            Event::Done(r) => Some(r),
            _ => None,
        });
        assert_eq!(result.unwrap().unwrap().len(), listing.packs.len());
    }
}
