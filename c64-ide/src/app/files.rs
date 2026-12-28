//! Files of the project: reading, saving, changes on disk, renaming, moving, deleting.

use super::*;

impl IdeApp {
    pub(super) fn refresh_tree(&mut self) {
        if let Some(p) = &self.project {
            self.tree = p.tree();
        }
        self.git.request_refresh();
    }

    /// Commit or branch changed (from the IDE or elsewhere): open files
    /// without changes are reloaded, those that disappeared are closed, and
    /// the gutter restarts from the new branch version.
    pub(super) fn after_head_change(&mut self) {
        self.bps.files_changed();
        let mut i = 0;
        while i < self.docs.len() {
            let doc = &mut self.docs[i];
            if doc.help.is_none() && !doc.is_dirty() {
                if !doc.path.is_file() {
                    self.close_document(i);
                    continue;
                }
                if let Err(e) = doc.reload() {
                    self.status = Some((e, true));
                }
            }
            i += 1;
        }
        self.docs.iter_mut().for_each(Document::want_git_base);
        if let Some(p) = &self.project {
            self.tree = p.tree();
        }
        self.hunk_popup = None;
    }

    /// Asks for the branch version of the tabs that miss it: opened, or commit
    /// changed.
    pub(super) fn read_git_bases(&mut self) {
        let wanted = self
            .docs
            .iter_mut()
            .filter_map(|d| d.take_base_wanted().then(|| d.path.clone()));
        self.git.request_bases(wanted);
    }

    pub(super) fn take_git_bases(&mut self, bases: Vec<(PathBuf, Option<String>)>) {
        for (path, base) in bases {
            if let Some(doc) = self.docs.iter_mut().find(|d| d.is_text() && d.path == path) {
                doc.set_git_base(base);
            }
        }
    }

    /// Every second: open text tabs and the project tree compared with the
    /// disk (decision 0038).
    pub(super) fn watch_disk(&mut self, ctx: &egui::Context, now: f64) {
        let Some(project) = &self.project else {
            return;
        };
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        if now - self.last_disk_check < 1.0 {
            return;
        }
        self.last_disk_check = now;
        let tree = project.tree();
        if tree != self.tree {
            self.tree = tree;
            self.git.request_refresh();
        }
        for i in 0..self.docs.len() {
            if self.docs[i].asset.is_some() {
                self.check_asset(i);
                continue;
            }
            match self.docs[i].check_disk() {
                DiskCheck::Same => {}
                DiskCheck::Deleted => self.docs[i].disk_change = Some(DiskChange::Deleted),
                DiskCheck::Changed(..) if self.docs[i].is_dirty() => {
                    self.docs[i].disk_change = Some(DiskChange::Changed);
                }
                DiskCheck::Changed(..) => self.reload_from_disk(ctx, i, true),
            }
        }
    }

    /// Compares the file of an asset tab with the disk: taken again if the
    /// tab has no changes, else the bar asks (decision 0038).
    pub(super) fn check_asset(&mut self, i: usize) {
        let doc = &mut self.docs[i];
        match doc.check_asset() {
            None => {}
            Some(DiskChange::Changed) if !doc.is_dirty() => match doc.accept_asset() {
                Ok(()) => {
                    let name = doc.file_name();
                    self.info(tr!("{name} changed on disk and was reloaded", name = name));
                }
                // Not readable, perhaps half written: tried again every
                // second, reported once.
                Err(e) => {
                    if doc.disk_change.replace(DiskChange::Changed).is_none() {
                        self.error(e);
                    }
                }
            },
            change => doc.disk_change = change,
        }
    }

    /// Puts the disk version of tab `i` in the editor, as one undo step, the
    /// cursor left where it was.
    pub(super) fn reload_from_disk(&mut self, ctx: &egui::Context, i: usize, report: bool) {
        let Some(doc) = self.docs.get_mut(i) else {
            return;
        };
        if doc.asset.is_some() {
            if let Err(e) = doc.accept_asset() {
                self.error(e);
            }
            return;
        }
        let DiskCheck::Changed(text, crlf) = doc.check_disk() else {
            return;
        };
        doc.accept_disk(text.clone(), crlf);
        let name = doc.file_name();
        if text != doc.text {
            let cursor = egui::text_edit::TextEditState::load(ctx, self.text_id(i))
                .and_then(|s| s.cursor.char_range())
                .map_or(0, |r| r.primary.index.0);
            self.replace_text(ctx, i, text, cursor);
        }
        if report {
            self.info(tr!("{name} changed on disk and was reloaded", name = name));
        }
    }

    pub(super) fn open_file(&mut self, path: &Path) {
        self.focus_editor = true;
        if let Some(i) = self.docs.iter().position(|d| d.path == path) {
            self.reveal(i);
            return;
        }
        match self.load_document(path) {
            Ok(doc) => {
                let asset = doc.asset.is_some();
                self.add_document(doc);
                if asset {
                    // A new file gets its first exports.
                    self.refresh_tree();
                }
            }
            Err(e) => self.error(e),
        }
    }

    /// Reads a file for a tab, with its folded blocks.
    pub(super) fn load_document(&self, path: &Path) -> Result<Document, String> {
        self.bps.files_changed();
        if asset_ui::is_asset(path) {
            let mut asset = AssetEditor::open(path, self.chargen.as_deref(), self.project_video())?;
            asset.assembler = self.project_assembler();
            return Ok(Document::from_asset(asset));
        }
        let mut doc = Document::open(path)?;
        doc.follow_project(
            self.project_machine(),
            self.project_assembler(),
            self.main_folder().as_deref(),
        );
        doc.set_marks(crate::build_marks::of_file(&self.build_marks, path));
        doc.folding.restore(&doc.text, self.folds.of(path));
        Ok(doc)
    }

    pub(super) fn save(&mut self, i: usize) -> bool {
        let Some(doc) = self.docs.get_mut(i) else {
            return false;
        };
        match doc.save() {
            Ok(()) => {
                let name = doc.file_name();
                self.info(tr!("Saved: {name}", name = name));
                // Now: the tab may be closed right after.
                self.sync_folds();
                self.git.request_refresh();
                true
            }
            Err(e) => {
                self.error(e);
                // Refused because the file changed: the bar asks.
                if self.docs[i].asset.is_some() {
                    self.check_asset(i);
                }
                false
            }
        }
    }

    pub(super) fn save_all(&mut self) -> bool {
        let mut ok = true;
        let mut count = 0;
        for i in 0..self.docs.len() {
            if self.docs[i].is_dirty() {
                ok &= self.save(i);
                count += 1;
            }
        }
        if ok && count > 1 {
            self.info(tr!("{count} files saved.", count = count));
        }
        ok
    }

    /// After a rename: paths of the tabs and the main file.
    pub(super) fn after_move(&mut self, from: &Path, to: &Path) {
        self.bps.moved(from, to);
        self.folds.moved(from, to);
        for doc in &mut self.docs {
            if let Some(new) = project::moved_path(&doc.path, from, to) {
                doc.set_path(new);
            }
        }
        if let Some(p) = &mut self.project
            && let Some(main) = p.main_path()
            && let Some(new) = project::moved_path(&main, from, to)
        {
            p.config.main = p.relative_name(&new);
            if let Err(e) = p.save_config() {
                self.status = Some((e, true));
            }
        }
        self.refresh_tree();
    }

    /// Moves a file or a folder into `dir` (drag and drop in the Files
    /// panel). An asset takes its exports along, as they are shown under it,
    /// and the sources of the project name the new paths.
    pub(super) fn move_entry(&mut self, ctx: &egui::Context, path: &Path, dir: &Path) {
        let mut paths = vec![path.to_path_buf()];
        if asset_ui::is_asset(path) {
            let (asm, bin) = crate::assets::export_paths(path);
            paths.extend([asm, bin].into_iter().filter(|p| p.is_file()));
        }
        // All or nothing.
        let mut targets = paths.iter().filter_map(|p| Some(dir.join(p.file_name()?)));
        if project::can_move(path, dir)
            && let Some(taken) = targets.find(|t| t.symlink_metadata().is_ok())
        {
            return self.error(tr!("{path} already exists.", path = taken.display()));
        }
        let mut errors = Vec::new();
        let mut moved = Vec::new();
        for p in paths {
            match project::move_entry(&p, dir) {
                Ok(new) => {
                    self.after_move(&p, &new);
                    moved.push((p, new));
                }
                Err(e) => {
                    errors.push(e);
                    break;
                }
            }
        }
        let (places, files) = self.update_imports(ctx, &moved, &mut errors);
        if !errors.is_empty() {
            return self.error(errors.join(" "));
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let dir = match &self.project {
            Some(p) if p.root == dir => p.config.name.clone(),
            Some(p) => p.relative_name(dir),
            None => dir.display().to_string(),
        };
        self.info(if places > 0 {
            tr!(
                "Moved {name} to {dir}, {count} path(s) updated in {files} file(s)",
                name = name,
                dir = dir,
                count = places,
                files = files
            )
        } else {
            tr!("Moved {name} to {dir}", name = name, dir = dir)
        });
    }

    /// Renames a file or a folder; an asset takes its exports along, and the
    /// sources of the project name the new paths.
    pub(super) fn rename_entry(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        name: &str,
    ) -> Result<(), String> {
        let exports = crate::assets::renamed_exports(path, &path.with_file_name(name.trim()))?;
        let new = project::rename_entry(path, name)?;
        self.after_move(path, &new);
        self.dialog = None;
        let mut errors = Vec::new();
        let mut renamed = vec![(path.to_path_buf(), new.clone())];
        for (from, to) in exports {
            let name = to.file_name().unwrap_or_default().to_string_lossy();
            match project::rename_entry(&from, &name) {
                Ok(_) => {
                    self.after_move(&from, &to);
                    renamed.push((from, to));
                }
                Err(e) => errors.push(e),
            }
        }
        // The labels of the source are named after the file.
        let source = |(_, to): &(PathBuf, PathBuf)| to.extension().is_some_and(|e| e == "asm");
        if renamed[1..].iter().any(source)
            && let Err(e) = self.export_asset(&new)
        {
            errors.push(e);
        }
        let (places, files) = self.update_imports(ctx, &renamed, &mut errors);
        let name = name.trim();
        if !errors.is_empty() {
            self.error(errors.join(" "));
        } else if places > 0 {
            self.info(tr!(
                "Renamed to {name}, {count} path(s) updated in {files} file(s)",
                name = name,
                count = places,
                files = files
            ));
        } else {
            self.info(tr!("Renamed to {name}", name = name));
        }
        Ok(())
    }

    /// Updates the paths of renamed or moved files in the sources of the project
    /// (decision 0038). Returns the number of paths and of files changed.
    pub(super) fn update_imports(
        &mut self,
        ctx: &egui::Context,
        renamed: &[crate::imports::Renamed],
        errors: &mut Vec<String>,
    ) -> (usize, usize) {
        let Some(project) = &self.project else {
            return (0, 0);
        };
        let main = project.main_path();
        let language =
            Language::KickAss.for_project(self.project_machine(), project.build.assembler);
        let (mut places, mut files) = (0, 0);
        for source in self.sources() {
            if !Language::from_path(&source.path).is_assembly() {
                continue;
            }
            let update = |text: &str| {
                crate::imports::update(language, text, &source.path, main.as_deref(), renamed)
            };
            match self.change_source(ctx, &source.path, true, update) {
                Ok(0) => {}
                Ok(count) => {
                    places += count;
                    files += 1;
                }
                Err(e) => errors.push(e),
            }
        }
        if files > 0 {
            self.git.request_refresh();
        }
        (places, files)
    }

    /// Text files of the project, with the text of the open tabs.
    pub(super) fn sources(&self) -> Vec<crate::project_search::Source> {
        if self.project.is_none() {
            return Vec::new();
        }
        let open: Vec<(PathBuf, String)> = self
            .docs
            .iter()
            .filter(|d| d.is_text())
            .map(|d| (d.path.clone(), d.text.clone()))
            .collect();
        crate::project_search::sources(&self.tree, &open)
    }

    /// Changes a source: in its tab if it is open, as one undo step, else on
    /// disk. `change` gives the new text and the number of places changed,
    /// which is returned. With `save`, a tab that had no changes is saved.
    pub(super) fn change_source(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        save: bool,
        change: impl Fn(&str) -> Option<(String, usize)>,
    ) -> Result<usize, String> {
        let Some(i) = self.docs.iter().position(|d| d.is_text() && d.path == path) else {
            let mut doc = Document::open(path)?;
            let Some((new, count)) = change(&doc.text) else {
                return Ok(0);
            };
            doc.text = new;
            doc.save()?;
            return Ok(count);
        };
        let Some((new, count)) = change(&self.docs[i].text) else {
            return Ok(0);
        };
        // A change on disk not taken yet is not written over.
        let doc = &mut self.docs[i];
        let save = save && !doc.is_dirty() && doc.check_disk() == DiskCheck::Same;
        let cursor = egui::text_edit::TextEditState::load(ctx, self.text_id(i))
            .and_then(|s| s.cursor.char_range())
            .map_or(0, |r| r.primary.index.0);
        self.replace_text(ctx, i, new, cursor);
        if save {
            self.docs[i].save()?;
        }
        Ok(count)
    }

    /// After a deletion: closes the tabs concerned, main file.
    pub(super) fn after_delete(&mut self, path: &Path) {
        self.bps.deleted(path);
        self.folds.deleted(path);
        while let Some(i) = self.docs.iter().position(|d| d.path.starts_with(path)) {
            self.close_document(i);
        }
        if let Some(p) = &mut self.project
            && p.main_path().is_some_and(|m| m.starts_with(path))
        {
            p.config.main.clear();
            if let Err(e) = p.save_config() {
                self.status = Some((e, true));
            }
        }
        self.refresh_tree();
    }

    /// Sprite, font and music editors save every change: writes what is still being
    /// typed, so that closing only asks about them when a save fails.
    pub(super) fn save_assets(&mut self) {
        for i in 0..self.docs.len() {
            if self.docs[i].asset.is_some() && self.docs[i].is_dirty() {
                self.save(i);
            }
        }
    }
}
