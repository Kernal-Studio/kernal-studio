//! Unsaved work kept out of the user's files, to be found again after a crash (decision 0050).
//!
//! Each running IDE has its own folder in `recovery/`, next to `c64.toml`, only while it has
//! unsaved changes. The folder is locked by the IDE that writes it: one that is not locked was
//! left by a crash.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use c64_i18n::tr;
use serde::{Deserialize, Serialize};

use crate::areas::DocId;
use crate::document::{Document, Origin};
use crate::safe_write::write_atomic;
use crate::session;

const INDEX: &str = "index.toml";
const LOCK: &str = "lock";
/// Seconds between two looks at the changes.
const PERIOD: f64 = 2.0;

/// What a folder holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Index {
    /// Root of the project; none for files opened without a project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project: Option<PathBuf>,
    #[serde(default, rename = "file")]
    files: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Entry {
    /// As in `session.toml`: from the root of the project, or absolute.
    path: String,
    /// File of the folder with the unsaved content.
    copy: String,
    /// The same with the text the changes were made from; none for an asset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    base: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    crlf: bool,
    /// Hash of the file the changes of an asset were made from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hash: Option<String>,
}

/// Folder of a running IDE, or of one that crashed, locked.
struct Folder {
    path: PathBuf,
    lock: Lock,
}

/// Released at once when dropped: closing the file is not enough while a program
/// being started, such as Git, still has a copy of it.
struct Lock(File);

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl Folder {
    fn create(parent: &Path) -> io::Result<Self> {
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let path = parent.join(format!("{millis}-{}", std::process::id()));
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        // Private sources stay private, whatever the permissions around.
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&path)?;
        Self::lock(path)
    }

    /// Fails if an IDE that runs holds it.
    fn lock(path: PathBuf) -> io::Result<Self> {
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.join(LOCK))?;
        lock.try_lock()?;
        Ok(Self {
            path,
            lock: Lock(lock),
        })
    }

    fn index(path: &Path) -> Option<Index> {
        toml::from_str(&fs::read_to_string(path.join(INDEX)).ok()?).ok()
    }

    fn write_index(&self, index: &Index) -> Result<(), String> {
        let text = toml::to_string(index).map_err(|e| e.to_string())?;
        write_atomic(&self.path.join(INDEX), text.as_bytes()).map_err(|e| e.to_string())
    }

    /// The index goes first: without it, the folder counts for nothing.
    fn delete(self) {
        let Self { path, lock } = self;
        let _ = fs::remove_file(path.join(INDEX));
        // Windows keeps a folder whose files are open.
        drop(lock);
        if let Err(e) = fs::remove_dir_all(&path) {
            eprintln!("{}: {e}", path.display());
        }
    }
}

/// Unsaved work of this IDE.
pub struct Recovery {
    /// `recovery/`; none if the system gives no configuration folder.
    parent: Option<PathBuf>,
    folder: Option<Folder>,
    index: Index,
    /// Content last written of each document.
    written: HashMap<DocId, u64>,
    last_look: f64,
    /// The last write failed: said once.
    failed: bool,
}

impl Recovery {
    pub fn new(parent: Option<PathBuf>) -> Self {
        Self {
            parent,
            folder: None,
            index: Index::default(),
            written: HashMap::new(),
            last_look: 0.0,
            failed: false,
        }
    }

    /// To call at each frame: what was saved or given up is forgotten at once, so that an IDE
    /// that is closed leaves nothing; the changes are written every other second.
    pub fn watch(
        &mut self,
        project: Option<&Path>,
        docs: &[Document],
        now: f64,
    ) -> Result<(), String> {
        if self.folder.is_some() && !docs.iter().any(Document::is_dirty) {
            self.clear();
        }
        if now - self.last_look < PERIOD {
            return Ok(());
        }
        self.last_look = now;
        let result = self.write(project, docs);
        let known = std::mem::replace(&mut self.failed, result.is_err());
        if known { Ok(()) } else { result }
    }

    /// Nothing is unsaved any more.
    pub fn clear(&mut self) {
        if let Some(folder) = self.folder.take() {
            folder.delete();
        }
        self.index = Index::default();
        self.written.clear();
    }

    /// Writes the unsaved changes that are not in the folder yet.
    pub fn write(&mut self, project: Option<&Path>, docs: &[Document]) -> Result<(), String> {
        let dirty: Vec<&Document> = docs.iter().filter(|d| d.is_dirty()).collect();
        let Some(parent) = self.parent.as_ref().filter(|_| !dirty.is_empty()) else {
            return Ok(());
        };
        let error = |e: String| tr!("Unsaved changes cannot be kept safe: {error}", error = e);
        let folder = match &self.folder {
            Some(folder) => folder,
            None => {
                let new = Folder::create(parent).map_err(|e| error(e.to_string()))?;
                self.folder.insert(new)
            }
        };
        let mut index = Index {
            project: project.map(canonical),
            files: Vec::new(),
        };
        for doc in &dirty {
            let copy = match doc.path.extension() {
                Some(e) => format!("{}.{}", doc.id, e.to_string_lossy()),
                None => doc.id.to_string(),
            };
            let origin = doc.origin();
            let mut entry = Entry {
                path: project.map_or_else(
                    || doc.path.to_string_lossy().into_owned(),
                    |root| session::saved_path(root, &doc.path),
                ),
                copy,
                base: None,
                crlf: false,
                hash: None,
            };
            let content = doc.unsaved_hash();
            let changed = self.written.get(&doc.id) != Some(&content);
            match origin {
                Origin::Text { text, crlf } => {
                    let name = format!("{}.base", doc.id);
                    if changed {
                        write_atomic(&folder.path.join(&name), text.as_bytes())
                            .map_err(|e| error(e.to_string()))?;
                    }
                    entry.base = Some(name);
                    entry.crlf = crlf;
                }
                Origin::Asset(hash) => entry.hash = hash.map(|h| format!("{h:016x}")),
            }
            if changed {
                doc.write_copy(&folder.path.join(&entry.copy))
                    .map_err(error)?;
                self.written.insert(doc.id, content);
            }
            index.files.push(entry);
        }
        if index != self.index {
            folder.write_index(&index).map_err(error)?;
            for old in &self.index.files {
                if !index.files.iter().any(|f| f.copy == old.copy) {
                    for name in std::iter::once(&old.copy).chain(&old.base) {
                        let _ = fs::remove_file(folder.path.join(name));
                    }
                }
            }
            self.index = index;
        }
        self.written
            .retain(|id, _| dirty.iter().any(|d| d.id == *id));
        Ok(())
    }

    /// Work left by an IDE that crashed in this project, the latest first.
    pub fn find(&self, project: Option<&Path>) -> Option<Found> {
        let root = project.map(canonical);
        let mut folders: Vec<_> = fs::read_dir(self.parent.as_ref()?)
            .ok()?
            .flatten()
            .filter_map(|e| {
                let written = fs::metadata(e.path().join(INDEX)).ok()?.modified().ok()?;
                Some((written, e.path()))
            })
            .collect();
        folders.sort();
        for (written, path) in folders.into_iter().rev() {
            if Folder::index(&path).is_none_or(|i| i.project != root) {
                continue;
            }
            let Ok(folder) = Folder::lock(path) else {
                continue;
            };
            // Read again: its IDE may have been closing.
            let Some(index) = Folder::index(&folder.path) else {
                continue;
            };
            let files: Vec<Unsaved> = index
                .files
                .into_iter()
                .filter_map(|entry| Unsaved::read(&folder.path, project, entry))
                .collect();
            if files.is_empty() {
                folder.delete();
                continue;
            }
            return Some(Found {
                folder,
                project: index.project,
                files,
                written,
            });
        }
        None
    }
}

/// The same folder, whatever the way it was opened.
fn canonical(path: &Path) -> PathBuf {
    c64_toolchain::system::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Unsaved work found after a crash. No other IDE can take it meanwhile.
pub struct Found {
    folder: Folder,
    project: Option<PathBuf>,
    pub files: Vec<Unsaved>,
    /// Time of the last change of the list of files.
    pub written: SystemTime,
}

impl Found {
    pub fn delete(self) {
        self.folder.delete();
    }

    /// Keeps only these files, for the next time.
    pub fn keep(self, files: Vec<Unsaved>) -> Result<(), String> {
        self.folder.write_index(&Index {
            project: self.project,
            files: files.into_iter().map(|f| f.entry).collect(),
        })
    }
}

/// A file with unsaved changes.
pub struct Unsaved {
    entry: Entry,
    pub path: PathBuf,
    /// File with the changes.
    pub copy: PathBuf,
    pub content: Content,
}

pub enum Content {
    Text {
        text: String,
        base: String,
        crlf: bool,
    },
    Asset {
        hash: Option<u64>,
    },
}

impl Unsaved {
    /// None if there is nothing to recover: the file has this content.
    fn read(folder: &Path, project: Option<&Path>, entry: Entry) -> Option<Self> {
        let path = match project {
            Some(root) => session::full_path(root, &entry.path),
            None => PathBuf::from(&entry.path),
        };
        let copy = folder.join(&entry.copy);
        let bytes = fs::read(&copy).ok()?;
        let on_disk = fs::read(&path).ok();
        let content = match &entry.base {
            Some(base) => {
                let text = String::from_utf8(bytes).ok()?;
                let same = on_disk
                    .and_then(|d| String::from_utf8(d).ok())
                    .is_some_and(|d| d.replace("\r\n", "\n") == text);
                if same {
                    return None;
                }
                Content::Text {
                    text,
                    // Without it, the file counts as changed since.
                    base: fs::read_to_string(folder.join(base)).unwrap_or_default(),
                    crlf: entry.crlf,
                }
            }
            None if on_disk.is_some_and(|d| d == bytes) => return None,
            None => Content::Asset {
                hash: entry
                    .hash
                    .as_ref()
                    .and_then(|h| u64::from_str_radix(h, 16).ok()),
            },
        };
        Some(Self {
            entry,
            path,
            copy,
            content,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests::TempDir;

    struct Setup {
        tmp: TempDir,
        root: PathBuf,
        parent: PathBuf,
    }

    impl Setup {
        fn new() -> Self {
            let tmp = TempDir::new();
            let (root, parent) = (tmp.0.join("game"), tmp.0.join("recovery"));
            fs::create_dir(&root).unwrap();
            Self { tmp, root, parent }
        }

        fn ide(&self) -> Recovery {
            Recovery::new(Some(self.parent.clone()))
        }

        fn edited(&self, name: &str, disk: &str, text: &str) -> Document {
            let path = self.root.join(name);
            fs::write(&path, disk).unwrap();
            let mut doc = Document::open(&path).unwrap();
            doc.text = text.into();
            doc
        }

        fn folders(&self) -> usize {
            fs::read_dir(&self.parent).map_or(0, Iterator::count)
        }
    }

    #[test]
    fn a_crash_leaves_the_unsaved_text() {
        let s = Setup::new();
        let docs = [
            s.edited("main.asm", "nop\r\n", "nop\nrts\n"),
            s.edited("lib.asm", "rts\n", "rts\n"),
        ];
        let mut ide = s.ide();
        ide.watch(Some(&s.root), &docs, 10.0).unwrap();
        // The user's file is not touched.
        assert_eq!(fs::read(&docs[0].path).unwrap(), b"nop\r\n");
        // Its IDE runs: not offered to another one.
        assert!(s.ide().find(Some(&s.root)).is_none());

        drop(ide);
        let next = s.ide();
        // Not in another project.
        assert!(next.find(Some(&s.tmp.0)).is_none());
        assert!(next.find(None).is_none());
        let found = next.find(Some(&s.root)).unwrap();
        assert_eq!(found.files.len(), 1);
        assert_eq!(found.files[0].path, docs[0].path);
        let Content::Text { text, base, crlf } = &found.files[0].content else {
            panic!("a text");
        };
        assert_eq!((&**text, &**base, *crlf), ("nop\nrts\n", "nop\n", true));
        // Offered once at a time, and again until it is answered.
        assert!(next.find(Some(&s.root)).is_none());
        drop(found);
        next.find(Some(&s.root)).unwrap().delete();
        assert_eq!(s.folders(), 0);
    }

    #[test]
    fn nothing_is_left_once_saved() {
        let s = Setup::new();
        let mut docs = [s.edited("a.asm", "", "a\n"), s.edited("b.asm", "", "b\n")];
        let mut ide = s.ide();
        ide.watch(Some(&s.root), &docs, 10.0).unwrap();
        // One of the two: at the next look.
        docs[0].save().unwrap();
        ide.watch(Some(&s.root), &docs, 12.0).unwrap();
        assert_eq!(ide.index.files.len(), 1);
        let names = fs::read_dir(&ide.folder.as_ref().unwrap().path).unwrap();
        // Lock, index, text and its base.
        assert_eq!(names.count(), 4);
        // The last one: at once.
        docs[1].save().unwrap();
        ide.watch(Some(&s.root), &docs, 12.1).unwrap();
        assert_eq!(s.folders(), 0);
    }

    #[test]
    fn a_text_already_in_its_file_is_not_offered() {
        let s = Setup::new();
        let mut docs = [s.edited("a.asm", "", "a\n")];
        let mut ide = s.ide();
        ide.watch(Some(&s.root), &docs, 10.0).unwrap();
        // Saved, then a crash before the next look.
        docs[0].save().unwrap();
        drop(ide);
        assert!(s.ide().find(Some(&s.root)).is_none());
        assert_eq!(s.folders(), 0);
    }

    #[test]
    fn the_latest_text_is_kept_and_failures_are_said_once() {
        let s = Setup::new();
        let mut docs = [s.edited("a.asm", "", "a\n")];
        let mut ide = s.ide();
        ide.watch(None, &docs, 10.0).unwrap();
        docs[0].text = "b\n".into();
        ide.watch(None, &docs, 10.5).unwrap();
        let copy = |ide: &Recovery| {
            let folder = &ide.folder.as_ref().unwrap().path;
            fs::read_to_string(folder.join(&ide.index.files[0].copy)).unwrap()
        };
        assert_eq!(copy(&ide), "a\n");
        ide.watch(None, &docs, 12.0).unwrap();
        assert_eq!(copy(&ide), "b\n");

        let file = s.tmp.0.join("file");
        fs::write(&file, "").unwrap();
        let mut ide = Recovery::new(Some(file));
        assert!(ide.watch(None, &docs, 10.0).is_err());
        assert!(ide.watch(None, &docs, 20.0).is_ok());
    }

    #[test]
    fn files_not_restored_wait_for_the_next_time() {
        let s = Setup::new();
        let docs = [s.edited("a.asm", "", "a\n"), s.edited("b.asm", "", "b\n")];
        let mut ide = s.ide();
        ide.watch(Some(&s.root), &docs, 10.0).unwrap();
        drop(ide);
        let mut found = s.ide().find(Some(&s.root)).unwrap();
        let left = found.files.split_off(1);
        found.keep(left).unwrap();
        let found = s.ide().find(Some(&s.root)).unwrap();
        assert_eq!(found.files.len(), 1);
        assert_eq!(found.files[0].path, docs[1].path);
    }

    #[test]
    fn a_sprite_sheet_is_recovered() {
        let s = Setup::new();
        let path = s.root.join("ship.sprites");
        let open = || {
            crate::asset_ui::AssetEditor::open(&path, None, c64_core::VideoStandard::Pal).unwrap()
        };
        let mut asset = open();
        asset.sheet_mut().background = 5;
        asset.set_dirty();
        let mut ide = s.ide();
        ide.watch(Some(&s.root), &[Document::from_asset(asset)], 10.0)
            .unwrap();
        drop(ide);
        assert_ne!(open().sheet_mut().background, 5);

        let found = s.ide().find(Some(&s.root)).unwrap();
        let file = &found.files[0];
        let Content::Asset { hash } = file.content else {
            panic!("an asset");
        };
        let mut doc = Document::from_asset(open());
        doc.recover_asset(&file.copy, hash).unwrap();
        assert!(doc.is_dirty());
        assert_eq!(doc.check_asset(), None);
        doc.save().unwrap();
        assert_eq!(open().sheet_mut().background, 5);

        // The file changed since: the bar asks.
        doc.recover_asset(&file.copy, Some(1)).unwrap();
        assert_eq!(
            doc.check_asset(),
            Some(crate::document::DiskChange::Changed)
        );
    }
}
