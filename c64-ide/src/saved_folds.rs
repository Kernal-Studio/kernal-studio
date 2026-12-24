//! Folded blocks of the files of a project, kept in `.c64/folds.toml` so that
//! a file opens as it was left (decision 0035).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::folding::Fold;
use crate::{project, project_dir};

/// Content of `folds.toml`.
#[derive(Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default, rename = "file")]
    files: Vec<SavedFile>,
}

#[derive(Serialize, Deserialize)]
struct SavedFile {
    /// Relative to the project, with `/`.
    path: String,
    folds: Vec<Fold>,
}

#[derive(Default)]
pub struct SavedFolds {
    /// Project folder; `None` without a project: nothing is kept.
    root: Option<PathBuf>,
    /// Files with folded blocks.
    files: BTreeMap<PathBuf, Vec<Fold>>,
    unsaved: bool,
}

impl SavedFolds {
    /// Folds of a project; missing or unreadable: empty (with the error
    /// message). Files that are gone are forgotten.
    pub fn load(root: &Path) -> (Self, Option<String>) {
        let (saved, error) = match project_dir::read::<Saved>(root, project_dir::FOLDS) {
            Ok(saved) => (saved.unwrap_or_default(), None),
            Err(e) => (Saved::default(), Some(e)),
        };
        let count = saved.files.len();
        let files: BTreeMap<_, _> = saved
            .files
            .into_iter()
            .map(|f| (root.join(f.path), f.folds))
            .filter(|(path, _)| path.is_file())
            .collect();
        let folds = Self {
            root: Some(root.to_path_buf()),
            unsaved: files.len() != count,
            files,
        };
        (folds, error)
    }

    pub fn of(&self, path: &Path) -> &[Fold] {
        self.files.get(path).map_or(&[], Vec::as_slice)
    }

    /// Folds of a file now. Files outside the project are not kept.
    pub fn set(&mut self, path: &Path, folds: Vec<Fold>) {
        let inside = self.root.as_ref().is_some_and(|r| path.starts_with(r));
        if !inside || self.of(path) == folds {
            return;
        }
        if folds.is_empty() {
            self.files.remove(path);
        } else {
            self.files.insert(path.to_path_buf(), folds);
        }
        self.unsaved = true;
    }

    /// A file or folder was renamed.
    pub fn moved(&mut self, from: &Path, to: &Path) {
        for (path, folds) in std::mem::take(&mut self.files) {
            let new = project::moved_path(&path, from, to);
            self.unsaved |= new.is_some();
            self.files.insert(new.unwrap_or(path), folds);
        }
    }

    /// A file or folder was deleted.
    pub fn deleted(&mut self, path: &Path) {
        let count = self.files.len();
        self.files.retain(|f, _| !f.starts_with(path));
        self.unsaved |= self.files.len() != count;
    }

    /// Writes the file of the project if something changed.
    pub fn save(&mut self) -> Result<(), String> {
        if !std::mem::take(&mut self.unsaved) {
            return Ok(());
        }
        let Some(root) = &self.root else {
            return Ok(());
        };
        let files = self
            .files
            .iter()
            .filter_map(|(path, folds)| {
                let relative = path.strip_prefix(root).ok()?;
                Some(SavedFile {
                    path: relative.to_string_lossy().replace('\\', "/"),
                    folds: folds.clone(),
                })
            })
            .collect();
        project_dir::replace(root, project_dir::FOLDS, &Saved { files })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests::TempDir;
    use std::fs;

    fn fold(line: usize, text: &str) -> Fold {
        Fold {
            line,
            text: text.into(),
        }
    }

    #[test]
    fn folds_are_kept_with_the_project() {
        let tmp = TempDir::new();
        let root = &tmp.0;
        fs::create_dir(root.join("lib")).unwrap();
        let (main, lib) = (root.join("main.asm"), root.join("lib/a.asm"));
        fs::write(&main, "").unwrap();
        fs::write(&lib, "").unwrap();

        let (mut folds, error) = SavedFolds::load(root);
        assert_eq!(error, None);
        folds.set(&main, Vec::new());
        folds.set(Path::new("/elsewhere/b.asm"), vec![fold(1, "b:")]);
        folds.save().unwrap();
        // Nothing to keep: the project is left alone.
        assert!(!root.join(".c64").exists());

        folds.set(&main, vec![fold(3, "main:"), fold(9, "//region \"A\"")]);
        folds.set(&lib, vec![fold(1, "a:")]);
        folds.save().unwrap();
        let (back, error) = SavedFolds::load(root);
        assert_eq!((back.files, error), (folds.files.clone(), None));

        // Renamed folder, then deleted file.
        fs::rename(root.join("lib"), root.join("src")).unwrap();
        folds.moved(&root.join("lib"), &root.join("src"));
        folds.deleted(&main);
        folds.save().unwrap();
        let (back, _) = SavedFolds::load(root);
        assert_eq!(back.of(&root.join("src/a.asm")), [fold(1, "a:")]);
        assert_eq!(back.files.len(), 1);

        // File gone while the project was closed.
        fs::remove_file(root.join("src/a.asm")).unwrap();
        let (mut back, _) = SavedFolds::load(root);
        assert!(back.files.is_empty());
        back.save().unwrap();
        let text = fs::read_to_string(root.join(".c64/folds.toml")).unwrap();
        assert!(!text.contains("a.asm"));
    }

    #[test]
    fn unreadable_file_is_reported() {
        let tmp = TempDir::new();
        fs::create_dir(tmp.0.join(".c64")).unwrap();
        fs::write(tmp.0.join(".c64/folds.toml"), "file = 3").unwrap();
        let (folds, error) = SavedFolds::load(&tmp.0);
        assert!(folds.files.is_empty() && error.is_some());
    }
}
