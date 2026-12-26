//! Unsaved work found after a crash (decision 0050).

use super::*;
use crate::recovery::{Content, Found, Unsaved};

impl IdeApp {
    /// Keeps the unsaved changes safe from a crash.
    pub(super) fn watch_recovery(&mut self, ctx: &egui::Context, now: f64) {
        // Closing, and what is not saved was given up.
        if self.allow_quit {
            self.recovery.clear();
            return;
        }
        let root = self.project.as_ref().map(|p| p.root.as_path());
        // With a project, `watch_disk` does it.
        if root.is_none() && !self.docs.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
        }
        if let Err(e) = self.recovery.watch(root, &self.docs, now) {
            self.error(e);
        }
    }

    /// Asks about the work a crash left in the project just opened.
    pub(super) fn offer_recovery(&mut self) {
        let root = self.project.as_ref().map(|p| p.root.as_path());
        if let Some(found) = self.recovery.find(root) {
            self.dialog = Some(Dialog::Recover(Box::new(found)));
        }
    }

    /// Puts the unsaved changes back in the tabs, still unsaved.
    pub(super) fn recover(&mut self, ctx: &egui::Context, mut found: Found) {
        let mut left = Vec::new();
        let mut failure = None;
        let mut first = None;
        for file in std::mem::take(&mut found.files) {
            match self.recover_file(ctx, &file) {
                Ok(i) => {
                    first.get_or_insert(self.docs[i].id);
                }
                Err(e) => {
                    failure = Some(e);
                    left.push(file);
                }
            }
        }
        if let Some(i) = first.and_then(|id| self.index_of(id)) {
            self.reveal(i);
            self.focus_editor = true;
        }
        // Kept safe again before the former copy goes.
        let root = self.project.as_ref().map(|p| p.root.as_path());
        if let Err(e) = self.recovery.write(root, &self.docs) {
            self.error(e);
            return;
        }
        if left.is_empty() {
            found.delete();
            self.info(tr!(
                "Unsaved changes restored. Save the files to keep them."
            ));
        } else {
            let kept = found.keep(left);
            if let Some(e) = failure.or(kept.err()) {
                self.error(e);
            }
        }
    }

    /// Returns the index of the document.
    fn recover_file(&mut self, ctx: &egui::Context, file: &Unsaved) -> Result<usize, String> {
        let open = self.docs.iter().position(|d| d.path == file.path);
        if let Some(i) = open.filter(|&i| self.docs[i].is_dirty()) {
            return Err(tr!(
                "{name} has other unsaved changes: its recovered version was not restored.",
                name = self.docs[i].file_name()
            ));
        }
        // An asset editor would create the missing file.
        let loaded = match open {
            Some(i) => Some(i),
            None if file.path.is_file() => self
                .load_document(&file.path)
                .ok()
                .map(|doc| self.add_document(doc)),
            None => None,
        };
        match (&file.content, loaded) {
            (Content::Text { text, base, crlf }, Some(i)) => {
                self.replace_text(ctx, i, text.clone(), 0);
                self.docs[i].recover_text(base.clone(), *crlf);
                Ok(i)
            }
            (Content::Text { text, base, crlf }, None) => {
                let mut doc = Document::with_text(&file.path, text.clone());
                doc.recover_text(base.clone(), *crlf);
                Ok(self.add_document(doc))
            }
            (Content::Asset { hash }, Some(i)) => {
                self.docs[i].recover_asset(&file.copy, *hash)?;
                Ok(i)
            }
            (Content::Asset { hash }, None) => {
                let asset = AssetEditor::recovered(&file.path, &file.copy, *hash)?;
                Ok(self.add_document(Document::from_asset(asset)))
            }
        }
    }
}
