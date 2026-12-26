//! Documentation page of the Settings: downloads packs from the
//! documentation repository, imports packs made elsewhere, lists and
//! removes them.
//! Packs are written to the user's folder (`config::doc_dir`) at once,
//! without waiting for the settings to be saved.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use c64_docs::catalog::{self, Origin};
use c64_docs::pack::{self, Manifest, Pack};
use c64_i18n::tr;
use egui::{RichText, Ui};

use crate::doc_download::{self, Event, State};
use crate::help_ui::language_name;
use crate::settings_ui::{hint, indented, section};

/// Pack chosen for import, read and checked, waiting for confirmation.
struct Import {
    path: PathBuf,
    bytes: Vec<u8>,
    pack: Pack,
}

/// Packs published in the documentation repository, to choose from.
#[derive(Default)]
struct Remote {
    /// Reading of the list or download in progress.
    rx: Option<Receiver<Event>>,
    listing: Option<c64_docs::listing::Listing>,
    /// One row for each published pack, in the order of the list.
    rows: Vec<Row>,
    /// Language shown, or all of them.
    lang: Option<String>,
    /// Packs received, out of the total.
    progress: (usize, usize),
    error: Option<String>,
}

/// A published pack as it is here.
struct Row {
    state: State,
    /// Version of the copy here, if there is one.
    installed: Option<String>,
    chosen: bool,
}

/// Languages of the published packs, each once, in the order of their codes.
fn languages(listing: &c64_docs::listing::Listing) -> Vec<String> {
    let mut langs: Vec<String> = listing.packs.iter().map(|e| e.lang.clone()).collect();
    langs.sort();
    langs.dedup();
    langs
}

/// Whether a pack in `lang` is shown with the language filter `filter`.
fn shown(filter: &Option<String>, lang: &str) -> bool {
    filter.as_deref().is_none_or(|f| f == lang)
}

/// A pack of the list.
struct Listed {
    path: PathBuf,
    origin: Origin,
    manifest: Result<Manifest, String>,
}

#[derive(Default)]
pub struct DocsPage {
    list: Option<Vec<Listed>>,
    import: Option<Import>,
    /// Last result: (message, success).
    message: Option<(String, bool)>,
    /// Pack whose removal is to be confirmed.
    remove: Option<PathBuf>,
    /// Packs were added or removed: the documentation must read them again.
    changed: bool,
    remote: Remote,
}

/// Name of a file, for messages.
fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// What a pack contains, for the list.
fn parts(m: &pack::Parts) -> String {
    let mut v = Vec::new();
    if m.manual {
        v.push(tr!("text"));
    }
    if m.memory {
        v.push(tr!("memory map"));
    }
    if m.keywords {
        v.push(tr!("keywords"));
    }
    if m.instructions {
        v.push(tr!("instructions"));
    }
    v.join(", ")
}

impl DocsPage {
    /// True once after packs were added or removed.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    fn refresh(&mut self) {
        let mut list = Vec::new();
        for (dir, origin) in crate::config::doc_dirs() {
            for (path, manifest) in catalog::manifests(&dir) {
                list.push(Listed {
                    path,
                    origin,
                    manifest,
                });
            }
        }
        self.list = Some(list);
    }

    fn done(&mut self, message: String, ok: bool) {
        self.message = Some((message, ok));
        if ok {
            self.changed = true;
        }
        self.refresh();
        self.update_states();
    }

    /// Draws the page.
    pub fn show(&mut self, ui: &mut Ui) {
        if self.list.is_none() {
            self.refresh();
        }
        self.poll_remote();
        let Some(dir) = crate::config::doc_dir() else {
            hint(ui, tr!("Configuration folder not found (HOME is not set)."));
            return;
        };

        section(
            ui,
            tr!("Download"),
            Some(tr!(
                "Documents available for Kernal Studio: BASIC, memory map…"
            )),
        );
        indented(ui, |ui| self.download_section(ui, &dir));

        section(
            ui,
            tr!("Import"),
            Some(tr!("Adds a documentation pack from a .ksdoc file.")),
        );
        indented(ui, |ui| self.import_section(ui, &dir));

        if let Some((text, ok)) = &self.message {
            let color = if *ok {
                crate::theme::success_color()
            } else {
                ui.visuals().error_fg_color
            };
            indented(ui, |ui| {
                ui.label(RichText::new(text).color(color));
            });
        }

        section(ui, tr!("Installed documentation"), None);
        indented(ui, |ui| self.list_section(ui, &dir));
    }

    /// States of the published packs here.
    fn update_states(&mut self) {
        let dirs: Vec<PathBuf> = crate::config::doc_dirs()
            .into_iter()
            .map(|(d, _)| d)
            .collect();
        let Some(listing) = &self.remote.listing else {
            return;
        };
        self.remote.rows = listing
            .packs
            .iter()
            .enumerate()
            .map(|(i, e)| Row {
                state: doc_download::state(e, &dirs),
                installed: doc_download::local_version(e, &dirs),
                chosen: self.remote.rows.get(i).is_some_and(|r| r.chosen),
            })
            .collect();
    }

    /// Follows the reading of the list and the downloads.
    fn poll_remote(&mut self) {
        let Some(rx) = &self.remote.rx else {
            return;
        };
        loop {
            match rx.try_recv() {
                Ok(Event::Listing(Ok(listing))) => {
                    self.remote.rx = None;
                    self.remote.rows.clear();
                    // A language no longer published is not kept as the filter.
                    if let Some(l) = &self.remote.lang
                        && !languages(&listing).contains(l)
                    {
                        self.remote.lang = None;
                    }
                    self.remote.listing = Some(listing);
                    self.update_states();
                    return;
                }
                Ok(Event::Listing(Err(e))) => {
                    self.remote.rx = None;
                    self.remote.error = Some(e);
                    return;
                }
                Ok(Event::Progress(done, total)) => self.remote.progress = (done, total),
                Ok(Event::Done(result)) => {
                    self.remote.rx = None;
                    match result {
                        Ok(names) => {
                            for row in &mut self.remote.rows {
                                row.chosen = false;
                            }
                            self.done(tr!("Installed: {files}.", files = names.join(", ")), true);
                        }
                        Err(e) => self.done(e, false),
                    }
                    self.update_states();
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.remote.rx = None;
                    self.remote.error = Some(tr!("The download was interrupted.").into());
                    return;
                }
            }
        }
    }

    fn download_section(&mut self, ui: &mut Ui, dir: &Path) {
        let busy = self.remote.rx.is_some();
        let wake = {
            let ctx = ui.ctx().clone();
            move || ctx.request_repaint()
        };
        let Some(listing) = &self.remote.listing else {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(tr!("Show the available documentation")),
                    )
                    .clicked()
                {
                    self.remote.error = None;
                    self.remote.rx = Some(doc_download::fetch_listing(wake));
                }
                if busy {
                    ui.spinner();
                }
                ui.hyperlink_to("GitHub", doc_download::REPOSITORY)
                    .on_hover_text(doc_download::REPOSITORY);
            });
            if let Some(e) = &self.remote.error {
                ui.label(RichText::new(e).color(ui.visuals().error_fg_color));
            }
            return;
        };
        if listing.packs.is_empty() {
            hint(ui, tr!("No documentation available."));
        }
        let langs = languages(listing);
        if langs.len() > 1 {
            ui.horizontal(|ui| {
                ui.label(tr!("Language:"));
                let all = tr!("All languages");
                let current = self
                    .remote
                    .lang
                    .as_deref()
                    .map_or(all.into(), language_name);
                egui::ComboBox::from_id_salt("docs-remote-lang")
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(self.remote.lang.is_none(), all)
                            .clicked()
                        {
                            self.remote.lang = None;
                        }
                        for l in &langs {
                            let on = self.remote.lang.as_ref() == Some(l);
                            if ui.selectable_label(on, language_name(l)).clicked() {
                                self.remote.lang = Some(l.clone());
                            }
                        }
                    });
            });
            ui.add_space(4.0);
        }
        let filter = self.remote.lang.clone();
        let rows = &mut self.remote.rows;
        egui::Grid::new("docs-remote")
            .num_columns(7)
            .spacing([12.0, 4.0])
            .striped(true)
            .show(ui, |ui| {
                ui.label("");
                for title in [
                    tr!("Document"),
                    tr!("Language"),
                    tr!("Installed"),
                    tr!("Online"),
                    tr!("State"),
                    tr!("Size"),
                ] {
                    ui.label(RichText::new(title).strong());
                }
                ui.end_row();
                for (entry, row) in listing.packs.iter().zip(rows.iter_mut()) {
                    if !shown(&filter, &entry.lang) {
                        continue;
                    }
                    ui.add_enabled(!busy, egui::Checkbox::without_text(&mut row.chosen));
                    ui.label(&entry.title);
                    ui.label(language_name(&entry.lang));
                    ui.label(row.installed.as_deref().unwrap_or("—"));
                    ui.label(if entry.version.is_empty() {
                        "—"
                    } else {
                        &entry.version
                    });
                    let (text, color) = match row.state {
                        State::New => (tr!("not installed"), ui.visuals().text_color()),
                        State::Older(_) => (tr!("update available"), ui.visuals().warn_fg_color),
                        State::Changed => (tr!("different version"), ui.visuals().warn_fg_color),
                        State::Installed => (tr!("installed"), crate::theme::success_color()),
                    };
                    ui.label(RichText::new(text).color(color));
                    ui.label(RichText::new(format!("{} KB", entry.size.div_ceil(1024))).weak())
                        .on_hover_text(&entry.file);
                    ui.end_row();
                }
            });
        // Only what the filter shows is downloaded.
        let visible = |e: &c64_docs::listing::Entry| shown(&filter, &e.lang);
        let chosen: Vec<_> = listing
            .packs
            .iter()
            .zip(&self.remote.rows)
            .filter(|(e, r)| r.chosen && visible(e))
            .map(|(e, _)| e.clone())
            .collect();
        let updates: Vec<_> = listing
            .packs
            .iter()
            .zip(&self.remote.rows)
            .filter(|(e, r)| matches!(r.state, State::Older(_)) && visible(e))
            .map(|(e, _)| e.clone())
            .collect();
        ui.add_space(4.0);
        let mut select_missing = false;
        let mut refresh = false;
        ui.horizontal(|ui| {
            let label = tr!("Download ({count})", count = chosen.len());
            if ui
                .add_enabled(!busy && !chosen.is_empty(), egui::Button::new(label))
                .on_hover_text(tr!("Installed in {path}.", path = dir.display()))
                .clicked()
            {
                self.message = None;
                self.remote.progress = (0, chosen.len());
                self.remote.rx = Some(doc_download::start(
                    chosen.clone(),
                    dir.to_path_buf(),
                    wake.clone(),
                ));
            }
            if !updates.is_empty()
                && ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(tr!("Update all ({count})", count = updates.len())),
                    )
                    .on_hover_text(tr!(
                        "Downloads the new versions of the installed documents."
                    ))
                    .clicked()
            {
                self.message = None;
                self.remote.progress = (0, updates.len());
                self.remote.rx = Some(doc_download::start(updates, dir.to_path_buf(), wake));
            }
            if ui
                .add_enabled(
                    !busy,
                    egui::Button::new(tr!("Select the missing documents")),
                )
                .clicked()
            {
                select_missing = true;
            }
            if ui
                .add_enabled(!busy, egui::Button::new(tr!("Refresh the list")))
                .clicked()
            {
                refresh = true;
            }
            if busy {
                let (done, total) = self.remote.progress;
                ui.spinner();
                ui.weak(tr!("{done} of {total} packs", done = done, total = total));
            }
        });
        if select_missing {
            let packs = &self
                .remote
                .listing
                .as_ref()
                .map_or(&[][..], |l| &l.packs[..]);
            for (entry, row) in packs.iter().zip(&mut self.remote.rows) {
                if shown(&self.remote.lang, &entry.lang) {
                    // Not the other versions: the user may have changed them.
                    row.chosen = row.state == State::New;
                }
            }
        }
        if refresh {
            self.remote.listing = None;
            self.remote.error = None;
            let ctx = ui.ctx().clone();
            self.remote.rx = Some(doc_download::fetch_listing(move || ctx.request_repaint()));
        }
    }

    fn import_section(&mut self, ui: &mut Ui, dir: &Path) {
        if let Some(i) = &self.import {
            let m = &i.pack.manifest;
            let target = dir.join(m.file_name());
            egui::Grid::new("docs-import")
                .num_columns(2)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    ui.label(tr!("File:"));
                    ui.label(file_name(&i.path));
                    ui.end_row();
                    ui.label(tr!("Title:"));
                    ui.label(&m.title);
                    ui.end_row();
                    ui.label(tr!("Language:"));
                    ui.label(language_name(&m.lang));
                    ui.end_row();
                    ui.label(tr!("Content:"));
                    ui.label(parts(&i.pack.parts()));
                    ui.end_row();
                    ui.label(tr!("Creates:"));
                    ui.label(RichText::new(m.file_name()).monospace());
                    ui.end_row();
                });
            if !m.redistributable {
                hint(
                    ui,
                    tr!("Converted from a copyrighted document: for personal use only."),
                );
            }
            if target.exists() {
                ui.label(
                    RichText::new(tr!("This file already exists and will be replaced."))
                        .color(ui.visuals().warn_fg_color),
                );
            }
            ui.add_space(4.0);
            let (mut ok, mut cancel) = (false, false);
            ui.horizontal(|ui| {
                ok = ui.button(tr!("Import")).clicked();
                cancel = ui.button(tr!("Cancel")).clicked();
            });
            if ok && let Some(i) = self.import.take() {
                let result = std::fs::create_dir_all(dir)
                    .and_then(|_| crate::safe_write::write_atomic(&target, &i.bytes));
                match result {
                    Ok(()) => self.done(tr!("Imported {file}.", file = file_name(&target)), true),
                    Err(e) => self.done(
                        tr!(
                            "Cannot write {path}: {error}",
                            path = target.display(),
                            error = e
                        ),
                        false,
                    ),
                }
            }
            if cancel {
                self.import = None;
            }
            return;
        }
        if ui.button(tr!("Import a pack…")).clicked()
            && let Some(path) = crate::centering::file_dialog()
                .set_title(tr!("Documentation pack to import"))
                .add_filter(tr!("Documentation pack"), &[pack::EXTENSION])
                .pick_file()
        {
            let read = std::fs::read(&path)
                .map_err(|e| {
                    tr!(
                        "Cannot read {path}: {error}",
                        path = path.display(),
                        error = e
                    )
                })
                .and_then(|bytes| pack::read(&bytes).map(|p| (bytes, p)));
            match read {
                Ok((bytes, pack)) => {
                    self.message = None;
                    self.import = Some(Import { path, bytes, pack });
                }
                Err(e) => {
                    self.message = Some((
                        tr!(
                            "{file} cannot be imported: {error}",
                            file = file_name(&path),
                            error = e
                        ),
                        false,
                    ))
                }
            }
        }
    }

    fn list_section(&mut self, ui: &mut Ui, dir: &Path) {
        let Some(list) = &self.list else {
            return;
        };
        if list.is_empty() {
            hint(ui, tr!("No documentation pack installed."));
        }
        let mut remove = None;
        let mut confirmed = None;
        let filter = &self.remote.lang;
        egui::Grid::new("docs-list")
            .num_columns(6)
            .spacing([12.0, 4.0])
            .striped(true)
            .show(ui, |ui| {
                for l in list {
                    if let Ok(m) = &l.manifest
                        && !shown(filter, &m.lang)
                    {
                        continue;
                    }
                    match &l.manifest {
                        Ok(m) => {
                            ui.label(&m.title)
                                .on_hover_text(l.path.display().to_string());
                            ui.label(language_name(&m.lang));
                            ui.label(&m.version);
                            let origin = match l.origin {
                                Origin::Installed => tr!("installed"),
                                Origin::User => tr!("imported"),
                            };
                            ui.label(origin);
                        }
                        Err(e) => {
                            ui.label(file_name(&l.path));
                            ui.label("");
                            ui.label("");
                            ui.label(
                                RichText::new(tr!("unreadable")).color(ui.visuals().error_fg_color),
                            )
                            .on_hover_text(e);
                        }
                    }
                    ui.label(RichText::new(file_name(&l.path)).monospace().weak());
                    if l.origin == Origin::User {
                        if self.remove.as_ref() == Some(&l.path) {
                            ui.horizontal(|ui| {
                                if ui.button(tr!("Confirm removal")).clicked() {
                                    confirmed = Some(l.path.clone());
                                }
                                if ui.button(tr!("Cancel")).clicked() {
                                    remove = Some(None);
                                }
                            });
                        } else if ui.button(tr!("Remove")).clicked() {
                            remove = Some(Some(l.path.clone()));
                        }
                    } else {
                        ui.label("");
                    }
                    ui.end_row();
                }
            });
        if let Some(r) = remove {
            self.remove = r;
        }
        if let Some(path) = confirmed {
            self.remove = None;
            // To the trash, like the files of the project.
            match trash::delete(&path) {
                Ok(()) => self.done(tr!("Removed {file}.", file = file_name(&path)), true),
                Err(e) => self.done(
                    tr!(
                        "Cannot remove {path}: {error}",
                        path = path.display(),
                        error = e
                    ),
                    false,
                ),
            }
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            hint(ui, &tr!("Folder: {path}", path = dir.display()));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use c64_docs::listing::{Entry, Listing};

    fn entry(id: &str, lang: &str) -> Entry {
        Entry {
            file: format!("{id}.{lang}.ksdoc"),
            id: id.into(),
            lang: lang.into(),
            title: id.into(),
            version: "1.0.0".into(),
            size: 1,
            sha256: String::new(),
        }
    }

    #[test]
    fn languages_come_from_the_published_packs() {
        let listing = Listing {
            format: 1,
            packs: vec![
                entry("a", "fr"),
                entry("b", "pt-br"),
                entry("a", "en"),
                entry("b", "fr"),
            ],
        };
        assert_eq!(languages(&listing), ["en", "fr", "pt-br"]);
        assert!(shown(&None, "fr"));
        assert!(shown(&Some("fr".into()), "fr"));
        assert!(!shown(&Some("fr".into()), "en"));
    }
}
