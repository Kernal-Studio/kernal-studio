//! Download of the files used by the tests of the emulator (Dormann test,
//! VICE screenshots, VICE's 1541 and cartridge test programs), from <https://github.com/Kernal-Studio/test-resources>.
//!
//! The commit and the SHA-256 of every file are fixed here: what is installed
//! cannot change without a new version of the IDE. Nothing is written until
//! every file has been received and checked.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use c64_i18n::tr;
use sha2::{Digest, Sha256};

/// Page of the repository, for the user.
pub const REPOSITORY: &str = "https://github.com/Kernal-Studio/test-resources";
/// Commit of the repository that matches [`MANIFEST`].
const COMMIT: &str = "e7b7b74c1cc346ee2d1d3c04ccd53eb71cd60573";
/// `SHA256SUMS` of the repository at [`COMMIT`].
const MANIFEST: &str = include_str!("assets/test-resources.sha256");

/// Largest accepted file (the largest one, an EasyFlash image, is about 1 MB).
const MAX_FILE_SIZE: u64 = 8 * 1024 * 1024;

/// Settings of the `[tests]` section and the installed file or folder each
/// one points to.
const SETTINGS: &[(&str, &str)] = &[
    ("vice_references", "vice-captures/programs"),
    ("vice_boot_screen", "vice-captures/vice-boot.png"),
    ("dormann", "dormann/6502_functional_test.bin"),
    ("vice_drive", "vice-drive"),
    ("vice_carts", "vice-carts"),
];

/// State of a download, sent by its thread.
pub enum Event {
    /// Files received, out of the total.
    Progress(usize, usize),
    /// Folder of the installed files, or the error to show.
    Done(Result<PathBuf, String>),
}

/// Starts the download into `dir`; `wake` is called after each event.
pub fn start(dir: PathBuf, wake: impl Fn() + Send + 'static) -> mpsc::Receiver<Event> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_global(Some(Duration::from_secs(120)))
            .https_only(true)
            .build()
            .into();
        let result = install(
            &dir,
            MANIFEST,
            |file| fetch(&agent, file),
            |done, total| {
                let _ = tx.send(Event::Progress(done, total));
                wake();
            },
        );
        let _ = tx.send(Event::Done(result.map(|()| dir)));
        wake();
    });
    rx
}

/// Values of the `[tests]` settings once the files are in `dir`, as indexes
/// in [`crate::config::fields`].
pub fn settings(dir: &Path) -> Vec<(usize, String)> {
    crate::config::fields()
        .enumerate()
        .filter(|(_, f)| f.section == "tests")
        .filter_map(|(i, f)| {
            let (_, file) = SETTINGS.iter().find(|(key, _)| *key == f.key)?;
            Some((i, dir.join(file).display().to_string()))
        })
        .collect()
}

fn fetch(agent: &ureq::Agent, file: &str) -> Result<Vec<u8>, String> {
    let url =
        format!("https://raw.githubusercontent.com/Kernal-Studio/test-resources/{COMMIT}/{file}");
    agent
        .get(&url)
        .call()
        .and_then(|mut r| {
            r.body_mut()
                .with_config()
                .limit(MAX_FILE_SIZE)
                .read_to_vec()
        })
        .map_err(|e| tr!("Cannot download {file}: {error}", file = file, error = e))
}

/// Files of a `sha256sum` list: checksum and relative path.
fn entries(manifest: &str) -> Vec<(&str, &str)> {
    manifest
        .lines()
        .filter_map(|l| l.split_once("  "))
        .collect()
}

/// Fetches and checks every file of `manifest`, then writes them in `dir`.
/// Other files of the folder are left alone.
fn install(
    dir: &Path,
    manifest: &str,
    fetch: impl Fn(&str) -> Result<Vec<u8>, String>,
    progress: impl Fn(usize, usize),
) -> Result<(), String> {
    let entries = entries(manifest);
    let mut files = Vec::with_capacity(entries.len());
    progress(0, entries.len());
    for (sum, file) in &entries {
        let data = fetch(file)?;
        let actual: String = Sha256::digest(&data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if actual != *sum {
            return Err(tr!(
                "The downloaded file {file} is invalid. Nothing was installed.",
                file = file
            ));
        }
        files.push((dir.join(file), data));
        progress(files.len(), entries.len());
    }
    for (path, data) in files {
        write(&path, &data).map_err(|e| {
            tr!(
                "Cannot write {path}: {error}",
                path = path.display(),
                error = e
            )
        })?;
    }
    Ok(())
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

    // SHA-256 of "abc" and of the empty text.
    const SUMS: &str = "\
ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  a/abc.bin
e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  empty
";

    #[test]
    fn manifest_contains_every_configured_path() {
        let entries = entries(MANIFEST);
        assert_eq!(entries.len(), MANIFEST.lines().count());
        for (sum, file) in &entries {
            assert_eq!(sum.len(), 64, "{file}");
            let relative = Path::new(file)
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)));
            assert!(relative, "{file}");
        }
        for (_, target) in SETTINGS {
            assert!(
                entries
                    .iter()
                    .any(|(_, f)| Path::new(f).starts_with(target)),
                "{target}"
            );
        }
        assert_eq!(settings(Path::new("/d")).len(), SETTINGS.len());
    }

    #[test]
    fn files_are_installed_and_others_kept() {
        let tmp = TempDir::new();
        std::fs::write(tmp.0.join("mine"), "x").unwrap();
        let fetch = |f: &str| {
            Ok(if f == "empty" {
                vec![]
            } else {
                b"abc".to_vec()
            })
        };
        let last = std::cell::Cell::new((0, 0));
        // The second time, the files are replaced.
        for _ in 0..2 {
            install(&tmp.0, SUMS, fetch, |d, t| last.set((d, t))).unwrap();
        }
        assert_eq!(last.get(), (2, 2));
        assert_eq!(std::fs::read(tmp.0.join("a/abc.bin")).unwrap(), b"abc");
        assert!(tmp.0.join("empty").is_file());
        assert!(tmp.0.join("mine").is_file());
        assert!(!tmp.0.join("a/abc.bin.part").exists());
    }

    #[test]
    fn nothing_is_written_on_error() {
        let tmp = TempDir::new();
        let dir = tmp.0.join("out");
        // "empty" receives the wrong content, after a valid first file.
        assert!(install(&dir, SUMS, |_| Ok(b"abc".to_vec()), |_, _| ()).is_err());
        let offline = |f: &str| match f {
            "empty" => Err("offline".to_string()),
            _ => Ok(b"abc".to_vec()),
        };
        assert_eq!(
            install(&dir, SUMS, offline, |_, _| ()),
            Err("offline".into())
        );
        assert!(!dir.exists());
    }

    /// Real download: `cargo test -p c64-ide -- --ignored real_download`.
    #[test]
    #[ignore = "needs the network"]
    fn real_download() {
        let tmp = TempDir::new();
        let rx = start(tmp.0.clone(), || ());
        let result = rx.iter().find_map(|e| match e {
            Event::Done(r) => Some(r),
            Event::Progress(..) => None,
        });
        assert_eq!(result, Some(Ok(tmp.0.clone())));
        let fields: Vec<_> = crate::config::fields().collect();
        for (i, value) in settings(&tmp.0) {
            let check = crate::config::check(fields[i], &value);
            assert!(matches!(check, crate::config::Check::Ok(_)), "{value}");
        }
    }
}
