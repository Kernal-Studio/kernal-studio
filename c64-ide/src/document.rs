//! File open in an editor tab.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use c64_i18n::tr;
use egui::Vec2;
use egui::text::LayoutJob;

use crate::areas::{AreaId, DocId};
use crate::asset_ui::AssetEditor;
use crate::build_marks::{FileMarks, Mark};
use crate::diff::Hunk;
use crate::folding::{Fold, Folding};
use crate::help_ui::HelpTab;
use crate::highlight::{Language, Token};
use crate::project::AssemblerKind;

/// What each area keeps of a document (decision 0040): the text is shared,
/// not the folded blocks, the scroll position nor the asset editor.
struct View {
    folding: Folding,
    asset: Option<AssetEditor>,
    scroll: Vec2,
    restore_scroll: bool,
}

pub struct Document {
    pub id: DocId,
    /// Area whose view is in `folding`, `asset` and `scroll`.
    area: AreaId,
    /// Views of the other areas that show the document.
    others: HashMap<AreaId, View>,
    /// Scroll position of the text.
    pub scroll: Vec2,
    /// The view is new in its area: `scroll` is to be applied.
    pub restore_scroll: bool,
    /// Text widget with the current undo history.
    pub undo_view: Option<egui::Id>,
    pub path: PathBuf,
    /// Sprite, font or music editor shown in place of the text, which is then empty.
    pub asset: Option<AssetEditor>,
    /// Documentation shown in place of the text (decision 0049): the tab has
    /// no file, its path is empty.
    pub help: Option<HelpTab>,
    pub text: String,
    /// Content as it is on disk, to know whether changes remain.
    saved_text: String,
    /// The file used Windows line endings: they are restored on save.
    crlf: bool,
    pub language: Language,
    /// Folded blocks.
    pub folding: Folding,
    /// Area whose folded blocks are saved with the project: the last one
    /// where a block was folded or unfolded.
    folds_area: AreaId,
    /// The file was written: the lines of the folded blocks may have moved.
    folds_moved: bool,
    /// Last computed highlighting, reused while the text does not change.
    pub highlight_cache: Option<(u64, Arc<LayoutJob>)>,
    /// Tokens of the text (hover help), recomputed when it changes.
    tokens_cache: Option<(u64, Arc<Vec<Token>>)>,
    /// Version of the file in the last commit of the branch (HEAD), for the
    /// gutter; `None` outside a repository or for a new file.
    git_base: Option<Arc<String>>,
    /// `git_base` is to be read, or read again.
    base_wanted: bool,
    /// Differences with `git_base`, recomputed when the text changes.
    diff_cache: Option<(u64, Arc<Vec<Hunk>>)>,
    /// Errors and warnings of the last build.
    marks: Option<Arc<FileMarks>>,
    /// Those of the current text, recomputed when it changes.
    marks_cache: Option<(u64, Arc<Vec<Mark>>)>,
    /// Date and size of the file when the tab last read or wrote it.
    disk_stamp: Option<Stamp>,
    /// Change on disk waiting for an answer (bar above the text).
    pub disk_change: Option<DiskChange>,
}

/// Date and size of a file: read again only when they change.
pub type Stamp = (SystemTime, u64);

pub fn stamp(path: &Path) -> Option<Stamp> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// Change of the file of a tab, made outside the IDE (decision 0038).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskChange {
    Changed,
    Deleted,
}

/// What the changes of a tab were made from.
pub enum Origin<'a> {
    /// Text read or written last, lines ended by `\n`.
    Text { text: &'a str, crlf: bool },
    /// Hash of the file.
    Asset(Option<u64>),
}

/// What `Document::check_disk` found.
#[derive(Debug, PartialEq, Eq)]
pub enum DiskCheck {
    Same,
    /// Another text: the new one, lines ended by `\n`, and whether the file
    /// uses CRLF.
    Changed(String, bool),
    Deleted,
}

impl Document {
    pub fn open(path: &Path) -> Result<Self, String> {
        let bytes = fs::read(path).map_err(|e| {
            tr!(
                "Cannot open {path}: {error}",
                path = path.display(),
                error = e
            )
        })?;
        let raw = String::from_utf8(bytes)
            .map_err(|_| tr!("{path} is not a text file (UTF-8).", path = path.display()))?;
        let crlf = raw.contains("\r\n");
        let text = if crlf { raw.replace("\r\n", "\n") } else { raw };
        Ok(Self {
            saved_text: text.clone(),
            text,
            crlf,
            disk_stamp: stamp(path),
            ..Self::without_text(path.to_path_buf())
        })
    }

    /// Text of a file that is not read, or no longer exists.
    pub fn with_text(path: &Path, text: String) -> Self {
        Self {
            text,
            ..Self::without_text(path.to_path_buf())
        }
    }

    /// Tab of a sprite, font or music editor.
    pub fn from_asset(asset: AssetEditor) -> Self {
        let mut doc = Self::without_text(asset.path.clone());
        doc.asset = Some(asset);
        doc
    }

    /// Documentation tab.
    pub fn from_help(help: HelpTab) -> Self {
        Self {
            help: Some(help),
            ..Self::without_text(PathBuf::new())
        }
    }

    fn without_text(path: PathBuf) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            area: 0,
            others: HashMap::new(),
            scroll: Vec2::ZERO,
            restore_scroll: false,
            undo_view: None,
            language: Language::from_path(&path),
            path,
            asset: None,
            help: None,
            text: String::new(),
            saved_text: String::new(),
            crlf: false,
            folding: Folding::default(),
            folds_area: 0,
            folds_moved: false,
            highlight_cache: None,
            tokens_cache: None,
            git_base: None,
            base_wanted: true,
            diff_cache: None,
            marks: None,
            marks_cache: None,
            disk_stamp: None,
            disk_change: None,
        }
    }

    pub fn area(&self) -> AreaId {
        self.area
    }

    /// First area of a document just opened.
    pub fn set_area(&mut self, area: AreaId) {
        self.area = area;
    }

    /// Takes the view of an area: the one it had, or a copy of the current
    /// one.
    pub fn use_view(&mut self, area: AreaId) -> Result<(), String> {
        if area != self.area {
            let mut view = match self.others.remove(&area) {
                Some(view) => view,
                None => View {
                    folding: self.folding.clone(),
                    asset: self
                        .asset
                        .as_ref()
                        .map(AssetEditor::duplicate)
                        .transpose()?,
                    scroll: self.scroll,
                    restore_scroll: true,
                },
            };
            std::mem::swap(&mut self.folding, &mut view.folding);
            std::mem::swap(&mut self.asset, &mut view.asset);
            std::mem::swap(&mut self.scroll, &mut view.scroll);
            std::mem::swap(&mut self.restore_scroll, &mut view.restore_scroll);
            self.others.insert(self.area, view);
            self.area = area;
        }
        let latest = self
            .others
            .values()
            .filter_map(|v| v.asset.as_ref())
            .map(AssetEditor::revision)
            .max();
        match (&mut self.asset, latest) {
            (Some(asset), Some(latest)) => asset.follow(latest),
            _ => Ok(()),
        }
    }

    /// Scroll position in an area, applied or to be applied.
    pub fn scroll_in(&self, area: AreaId) -> Vec2 {
        self.others.get(&area).map_or(self.scroll, |v| v.scroll)
    }

    /// The tab went from an area to another.
    pub fn move_view(&mut self, from: AreaId, to: AreaId) {
        if to == self.area || self.others.contains_key(&to) {
            self.drop_view(from);
        } else if from == self.area {
            self.area = to;
            self.restore_scroll = true;
        } else if let Some(mut view) = self.others.remove(&from) {
            view.restore_scroll = true;
            self.others.insert(to, view);
        }
    }

    /// The tab of an area was closed, others remain.
    pub fn drop_view(&mut self, area: AreaId) {
        if area == self.area
            && let Some(&other) = self.others.keys().next()
        {
            // The view is there: only reading an asset again can fail, and
            // is tried again when it is shown.
            let _ = self.use_view(other);
        }
        self.others.remove(&area);
    }

    /// Folded blocks to save with the project, if they changed or if the file
    /// was written since the last call.
    pub fn take_folds(&mut self) -> Option<Vec<Fold>> {
        let mut changed = std::mem::take(&mut self.folds_moved);
        if self.folding.take_changed() {
            self.folds_area = self.area;
            changed = true;
        }
        for (&area, view) in &mut self.others {
            if view.folding.take_changed() {
                self.folds_area = area;
                changed = true;
            }
        }
        if !changed || !self.is_text() {
            return None;
        }
        let folding = match self.others.get_mut(&self.folds_area) {
            Some(view) => &mut view.folding,
            None => &mut self.folding,
        };
        folding.sync(&self.text);
        Some(folding.folds())
    }

    /// Asset editors of all the areas.
    fn assets(&self) -> impl Iterator<Item = &AssetEditor> {
        let others = self.others.values().filter_map(|v| v.asset.as_ref());
        self.asset.iter().chain(others)
    }

    fn assets_mut(&mut self) -> impl Iterator<Item = &mut AssetEditor> {
        let others = self.others.values_mut().filter_map(|v| v.asset.as_mut());
        self.asset.iter_mut().chain(others)
    }

    /// Tells the asset editors that are not visible that they are hidden.
    pub fn hide_assets(&mut self, visible: impl Fn(AreaId) -> bool) {
        if let Some(asset) = self.asset.as_mut().filter(|_| !visible(self.area)) {
            asset.hidden();
        }
        for (&area, view) in &mut self.others {
            if let Some(asset) = view.asset.as_mut().filter(|_| !visible(area)) {
                asset.hidden();
            }
        }
    }

    /// Shows the text of a file, not an asset editor or the documentation.
    pub fn is_text(&self) -> bool {
        self.asset.is_none() && self.help.is_none()
    }

    /// Language of the text, when it depends on more than the extension
    /// (BASIC 7.0 in a C128 project): the caches are dropped on a change.
    pub fn set_language(&mut self, language: Language) {
        if language != self.language {
            self.language = language;
            self.folding.set_language(language);
            for view in self.others.values_mut() {
                view.folding.set_language(language);
            }
            self.highlight_cache = None;
            self.tokens_cache = None;
        }
    }

    /// Follows the machine and the assembler of the project: the language of a
    /// text, the syntax of the exports of an asset. `main_folder`: that of the
    /// main file.
    pub fn follow_project(
        &mut self,
        machine: c64_core::Machine,
        assembler: AssemblerKind,
        main_folder: Option<&Path>,
    ) {
        self.set_language(self.language.for_project(machine, assembler));
        for asset in self.assets_mut() {
            asset.assembler = assembler;
            if asset.main_folder.as_deref() != main_folder {
                asset.main_folder = main_folder.map(Path::to_path_buf);
            }
        }
    }

    /// Follows a renamed file.
    pub fn set_path(&mut self, path: PathBuf) {
        self.set_language(Language::from_path(&path));
        for asset in self.assets_mut() {
            asset.path = path.clone();
        }
        self.path = path;
    }

    /// Kind of file, for the status bar.
    pub fn label(&self) -> &'static str {
        match &self.asset {
            Some(asset) => asset.label(),
            None if self.help.is_some() => tr!("Documentation"),
            None => self.language.label(),
        }
    }

    /// Reloads the file from disk (after a branch switch). Unsaved changes are
    /// lost: call it only on a clean document.
    pub fn reload(&mut self) -> Result<(), String> {
        if self.asset.is_some() {
            self.assets_mut().try_for_each(AssetEditor::reload)?;
            self.disk_change = None;
            return Ok(());
        }
        if self.help.is_some() {
            return Ok(());
        }
        let fresh = Self::open(&self.path)?;
        if fresh.text != self.text {
            self.text = fresh.text.clone();
        }
        self.saved_text = fresh.saved_text;
        self.crlf = fresh.crlf;
        self.disk_stamp = fresh.disk_stamp;
        self.disk_change = None;
        Ok(())
    }

    /// Compares the file with the text the tab last read or wrote. Only its
    /// date and size are read while they do not change. Documentation tabs
    /// always give `Same`, and so do asset tabs: see `check_asset`.
    pub fn check_disk(&mut self) -> DiskCheck {
        if !self.is_text() {
            return DiskCheck::Same;
        }
        let Some(now) = stamp(&self.path) else {
            return if self.path.exists() {
                DiskCheck::Same
            } else {
                DiskCheck::Deleted
            };
        };
        if self.disk_stamp == Some(now) {
            return DiskCheck::Same;
        }
        let Ok(raw) = fs::read(&self.path).map(String::from_utf8) else {
            return DiskCheck::Same;
        };
        // No longer text: left as it is, the tab keeps its version.
        let Ok(raw) = raw else {
            self.disk_stamp = Some(now);
            return DiskCheck::Same;
        };
        let crlf = raw.contains("\r\n");
        let text = if crlf { raw.replace("\r\n", "\n") } else { raw };
        if text == self.saved_text {
            self.disk_stamp = Some(now);
            self.disk_change = None;
            DiskCheck::Same
        } else {
            DiskCheck::Changed(text, crlf)
        }
    }

    /// The disk version, read by `check_disk`, is now the saved one. The
    /// caller puts it in `text` (as an undo step) if it should be shown.
    pub fn accept_disk(&mut self, text: String, crlf: bool) {
        self.saved_text = text;
        self.crlf = crlf;
        self.disk_stamp = stamp(&self.path);
        self.disk_change = None;
    }

    /// The same for an asset tab: the change of its file, if any.
    pub fn check_asset(&mut self) -> Option<DiskChange> {
        let latest = self.assets().map(AssetEditor::revision).max()?;
        if !self.path.exists() {
            return Some(DiskChange::Deleted);
        }
        // An editor of another area may be late on the last save of the IDE:
        // it follows when it is shown.
        let changed = self
            .assets_mut()
            .filter(|a| a.is_dirty() || a.revision() == latest)
            .any(AssetEditor::changed_on_disk);
        if changed {
            return Some(DiskChange::Changed);
        }
        self.disk_change = None;
        None
    }

    /// The asset editors take the disk version, as an undo step.
    pub fn accept_asset(&mut self) -> Result<(), String> {
        self.assets_mut().try_for_each(AssetEditor::accept_disk)?;
        self.disk_change = None;
        Ok(())
    }

    /// Can the tab write its file? Not a `.sid`.
    pub fn can_save(&self) -> bool {
        !self.assets().any(AssetEditor::is_read_only)
    }

    /// The tab keeps its text: the change on disk is no longer reported, and
    /// a save will write over it.
    pub fn keep_mine(&mut self) {
        if self.asset.is_some() {
            self.assets_mut().for_each(AssetEditor::keep_mine);
            if !self.assets().any(AssetEditor::is_dirty)
                && let Some(asset) = &mut self.asset
            {
                asset.set_dirty();
            }
            self.disk_change = None;
            return;
        }
        self.disk_stamp = stamp(&self.path);
        self.disk_change = None;
    }

    pub fn git_base(&self) -> Option<&str> {
        self.git_base.as_deref().map(String::as_str)
    }

    /// The commit changed: the branch version is to be read again. The former
    /// one is kept until then.
    pub fn want_git_base(&mut self) {
        self.base_wanted = true;
    }

    /// True once when the branch version is to be read.
    pub fn take_base_wanted(&mut self) -> bool {
        std::mem::take(&mut self.base_wanted) && self.is_text()
    }

    pub fn set_git_base(&mut self, base: Option<String>) {
        if self.git_base.as_deref() != base.as_ref() {
            self.git_base = base.map(Arc::new);
            self.diff_cache = None;
        }
    }

    /// Blocks changed from the branch version, kept while the text does not
    /// change.
    pub fn hunks(&mut self) -> Arc<Vec<Hunk>> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let Some(base) = &self.git_base else {
            return Arc::default();
        };
        let mut hasher = DefaultHasher::new();
        self.text.hash(&mut hasher);
        let hash = hasher.finish();
        match &self.diff_cache {
            Some((h, d)) if *h == hash => d.clone(),
            _ => {
                let d = Arc::new(crate::diff::hunks(base, &self.text));
                self.diff_cache = Some((hash, d.clone()));
                d
            }
        }
    }

    pub fn set_marks(&mut self, marks: Option<Arc<FileMarks>>) {
        self.marks = marks;
        self.marks_cache = None;
    }

    /// Errors and warnings of the last build whose line did not change since, kept while
    /// the text does not change.
    pub fn marks(&mut self) -> Arc<Vec<Mark>> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let Some(built) = &self.marks else {
            return Arc::default();
        };
        let mut hasher = DefaultHasher::new();
        self.text.hash(&mut hasher);
        let hash = hasher.finish();
        match &self.marks_cache {
            Some((h, marks)) if *h == hash => marks.clone(),
            _ => {
                let marks = Arc::new(built.in_text(&self.text));
                self.marks_cache = Some((hash, marks.clone()));
                marks
            }
        }
    }

    /// Tokens of the text, kept while it does not change.
    pub fn tokens(&mut self) -> Arc<Vec<Token>> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        self.text.hash(&mut hasher);
        let hash = hasher.finish();
        match &self.tokens_cache {
            Some((h, t)) if *h == hash => t.clone(),
            _ => {
                let tokens = Arc::new(self.language.tokenize(&self.text));
                self.tokens_cache = Some((hash, tokens.clone()));
                tokens
            }
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.text != self.saved_text || self.assets().any(AssetEditor::is_dirty)
    }

    /// Asset editor with the unsaved changes.
    fn dirty_asset(&self) -> Option<&AssetEditor> {
        self.assets().find(|a| a.is_dirty())
    }

    /// What the unsaved changes were made from (decision 0050).
    pub fn origin(&self) -> Origin<'_> {
        match self.dirty_asset() {
            Some(asset) => Origin::Asset(asset.disk_hash()),
            None => Origin::Text {
                text: &self.saved_text,
                crlf: self.crlf,
            },
        }
    }

    /// Changes with the unsaved content.
    pub fn unsaved_hash(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        match self.dirty_asset() {
            Some(asset) => (asset.version(), asset.disk_hash()).hash(&mut hasher),
            None => (&self.text, &self.saved_text).hash(&mut hasher),
        }
        hasher.finish()
    }

    /// Writes the unsaved content elsewhere: the tab keeps its changes.
    pub fn write_copy(&self, path: &Path) -> Result<(), String> {
        match self.dirty_asset() {
            Some(asset) => asset.write_content(path),
            None => crate::safe_write::write_atomic(path, self.text.as_bytes())
                .map_err(|e| e.to_string()),
        }
    }

    /// The text comes from a crash, changed from `base`: as before the crash, the file is
    /// compared with it.
    pub fn recover_text(&mut self, base: String, crlf: bool) {
        self.saved_text = base;
        self.crlf = crlf;
        self.disk_stamp = None;
        self.disk_change = None;
    }

    /// The same for an asset: takes the unsaved content from `copy`, as an undo step.
    pub fn recover_asset(&mut self, copy: &Path, hash: Option<u64>) -> Result<(), String> {
        match &mut self.asset {
            Some(asset) => asset.recover(copy, hash),
            None => Ok(()),
        }
    }

    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.display().to_string())
    }

    /// Writes the file through a temporary file and a rename, so that an error
    /// never leaves a half-written file.
    pub fn save(&mut self) -> Result<(), String> {
        if self.assets().any(AssetEditor::is_dirty) {
            return self
                .assets_mut()
                .filter(|a| a.is_dirty())
                .try_for_each(|a| a.save().map(|_| ()));
        }
        if let Some(asset) = &mut self.asset {
            return asset.save().map(|_| ());
        }
        if self.help.is_some() {
            return Ok(());
        }
        let content = if self.crlf {
            self.text.replace('\n', "\r\n")
        } else {
            self.text.clone()
        };
        let err = |e: std::io::Error| {
            tr!(
                "Cannot save {path}: {error}",
                path = self.path.display(),
                error = e
            )
        };
        crate::safe_write::write_atomic(&self.path, content.as_bytes()).map_err(err)?;
        self.saved_text = self.text.clone();
        self.folds_moved = true;
        self.disk_stamp = stamp(&self.path);
        self.disk_change = None;
        Ok(())
    }

    /// Character index of a line and a column (from 1), clamped to the text
    /// if they go past it.
    pub fn char_index(&self, line: usize, col: usize) -> usize {
        let mut index = 0;
        for (n, text) in self.text.split('\n').enumerate() {
            let len = text.chars().count();
            if n + 1 == line.max(1) {
                return index + (col.max(1) - 1).min(len);
            }
            index += len + 1;
        }
        self.text.chars().count()
    }

    /// Line and column (from 1) of a character index.
    pub fn line_col(&self, char_index: usize) -> (usize, usize) {
        let mut line = 1;
        let mut col = 1;
        for c in self.text.chars().take(char_index) {
            if c == '\n' {
                line += 1;
                col = 1;
            } else {
                col += 1;
            }
        }
        (line, col)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests::TempDir;

    #[test]
    fn edit_and_save() {
        let tmp = TempDir::new();
        let path = tmp.0.join("main.asm");
        fs::write(&path, "rts\n").unwrap();

        let mut doc = Document::open(&path).unwrap();
        assert!(!doc.is_dirty());
        assert_eq!(doc.language, Language::KickAss);

        doc.text.insert_str(0, "nop\n");
        assert!(doc.is_dirty());
        doc.save().unwrap();
        assert!(!doc.is_dirty());
        assert_eq!(fs::read_to_string(&path).unwrap(), "nop\nrts\n");
        // No temporary file must remain.
        assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 1);
    }

    #[test]
    fn each_area_keeps_its_view_of_the_text() {
        let tmp = TempDir::new();
        let path = tmp.0.join("main.asm");
        fs::write(&path, "main:\n    rts\n").unwrap();
        let mut doc = Document::open(&path).unwrap();
        doc.set_area(1);
        doc.folding.sync(&doc.text);
        doc.scroll = Vec2::new(0.0, 30.0);

        // The new view starts as a copy, then is on its own.
        doc.use_view(2).unwrap();
        assert!(doc.restore_scroll);
        assert_eq!(doc.scroll.y, 30.0);
        doc.folding.fold_all();
        assert!(doc.folding.has_folds());
        doc.use_view(1).unwrap();
        assert!(!doc.folding.has_folds());
        assert!(!doc.restore_scroll);

        // The tab of area 2 goes to area 3; the one of area 1 is closed.
        doc.move_view(2, 3);
        doc.drop_view(1);
        assert_eq!(doc.area(), 3);
        assert!(doc.folding.has_folds());
        assert!(doc.others.is_empty());
    }

    #[test]
    fn folds_to_save_are_those_last_changed() {
        let tmp = TempDir::new();
        let path = tmp.0.join("main.asm");
        fs::write(&path, "main:\n    rts\n").unwrap();
        let mut doc = Document::open(&path).unwrap();
        doc.set_area(1);
        assert_eq!(doc.take_folds(), None);
        doc.use_view(2).unwrap();
        doc.folding.sync(&doc.text);
        doc.folding.fold_all();
        doc.use_view(1).unwrap();
        let lines = |f: Option<Vec<Fold>>| f.map(|f| f.iter().map(|f| f.line).collect::<Vec<_>>());
        assert_eq!(lines(doc.take_folds()), Some(vec![1]));
        assert_eq!(doc.take_folds(), None);
        // An edit is followed once the file is written.
        doc.text.insert_str(0, "nop\n");
        assert_eq!(doc.take_folds(), None);
        doc.save().unwrap();
        assert_eq!(lines(doc.take_folds()), Some(vec![2]));
    }

    #[test]
    fn two_editors_of_an_asset_follow_each_other() {
        let tmp = TempDir::new();
        let path = tmp.0.join("a.sprites");
        let asset = AssetEditor::open(&path, None, c64_core::VideoStandard::Pal).unwrap();
        let mut doc = Document::from_asset(asset);
        doc.set_area(1);
        doc.use_view(2).unwrap();
        let sheet = |doc: &mut Document| doc.asset.as_mut().unwrap().sheet_mut().clone();
        for (here, there, name) in [(2, 1, "first"), (1, 2, "second")] {
            doc.use_view(here).unwrap();
            let asset = doc.asset.as_mut().unwrap();
            asset.sheet_mut().sprites[0].name = name.to_owned();
            doc.save().unwrap();
            doc.use_view(there).unwrap();
            assert_eq!(sheet(&mut doc).sprites[0].name, name);
        }
    }

    #[test]
    fn keeps_crlf_line_endings() {
        let tmp = TempDir::new();
        let path = tmp.0.join("prog.bas");
        fs::write(&path, "10 PRINT\r\n20 END\r\n").unwrap();
        let mut doc = Document::open(&path).unwrap();
        assert_eq!(doc.text, "10 PRINT\n20 END\n");
        doc.text.push_str("30 REM\n");
        doc.save().unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "10 PRINT\r\n20 END\r\n30 REM\r\n"
        );
    }

    #[test]
    fn changes_on_disk_are_found() {
        let tmp = TempDir::new();
        let path = tmp.0.join("main.asm");
        fs::write(&path, "rts\n").unwrap();
        let mut doc = Document::open(&path).unwrap();
        assert_eq!(doc.check_disk(), DiskCheck::Same);

        // Same text written again: not a change.
        fs::write(&path, "rts\n").unwrap();
        assert_eq!(doc.check_disk(), DiskCheck::Same);

        // Another length, so another stamp even within the same second.
        fs::write(&path, "nop\r\nrts\r\n").unwrap();
        let DiskCheck::Changed(text, crlf) = doc.check_disk() else {
            panic!("change not found");
        };
        assert_eq!((text.as_str(), crlf), ("nop\nrts\n", true));
        // Reported until answered.
        assert!(matches!(doc.check_disk(), DiskCheck::Changed(..)));
        doc.accept_disk(text.clone(), crlf);
        doc.text = text;
        assert!(!doc.is_dirty());
        assert_eq!(doc.check_disk(), DiskCheck::Same);

        // The IDE's own save is not a change.
        doc.text.push_str("brk\n");
        doc.save().unwrap();
        assert_eq!(doc.check_disk(), DiskCheck::Same);

        // Kept version of an edited tab: no longer reported, until the next
        // change.
        doc.text.push_str("nop\n");
        fs::write(&path, "x").unwrap();
        assert!(matches!(doc.check_disk(), DiskCheck::Changed(..)));
        doc.keep_mine();
        assert_eq!(doc.check_disk(), DiskCheck::Same);
        assert!(doc.is_dirty());

        fs::remove_file(&path).unwrap();
        assert_eq!(doc.check_disk(), DiskCheck::Deleted);
        // Back with the text the tab last read: nothing to report.
        doc.save().unwrap();
        assert_eq!(doc.check_disk(), DiskCheck::Same);
    }

    #[test]
    fn rejects_binary_files() {
        let tmp = TempDir::new();
        let path = tmp.0.join("game.prg");
        fs::write(&path, [0x01, 0x08, 0xff, 0xfe]).unwrap();
        assert!(Document::open(&path).is_err());
    }

    #[test]
    fn line_col() {
        let tmp = TempDir::new();
        let path = tmp.0.join("a.asm");
        fs::write(&path, "ab\ncd").unwrap();
        let doc = Document::open(&path).unwrap();
        assert_eq!(doc.line_col(0), (1, 1));
        assert_eq!(doc.line_col(2), (1, 3));
        assert_eq!(doc.line_col(3), (2, 1));
        assert_eq!(doc.line_col(5), (2, 3));
    }

    #[test]
    fn char_index_round_trip() {
        let tmp = TempDir::new();
        let path = tmp.0.join("a.asm");
        fs::write(&path, "ab\ncdé\n\nx").unwrap();
        let doc = Document::open(&path).unwrap();
        assert_eq!(doc.char_index(1, 1), 0);
        assert_eq!(doc.char_index(2, 3), 5);
        assert_eq!(doc.line_col(5), (2, 3));
        assert_eq!(doc.char_index(2, 99), 6);
        assert_eq!(doc.char_index(4, 1), 8);
        assert_eq!(doc.char_index(99, 1), 9);
    }
}
