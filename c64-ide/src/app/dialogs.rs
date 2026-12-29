//! Modal dialogs.

use super::*;
use crate::launcher::{Launcher, State};

pub(super) enum Dialog {
    NewProject {
        name: String,
        parent: Option<PathBuf>,
        kind: ProjectKind,
        assembler: AssemblerKind,
        error: Option<String>,
    },
    NewEntry {
        dir: PathBuf,
        name: String,
        is_dir: bool,
        /// Gives the title and the extension; `None`: any file, or a folder.
        kind: Option<FileKind>,
        error: Option<String>,
    },
    Rename {
        path: PathBuf,
        name: String,
        error: Option<String>,
    },
    Delete {
        path: PathBuf,
        is_dir: bool,
        /// Exports of an asset, deleted with it.
        exports: Vec<PathBuf>,
        /// Tabs open in this path with unsaved changes.
        unsaved: usize,
    },
    ProjectSettings(ProjectSettings),
    /// Choice of a program in a disk image or a tape archive.
    PickProgram(Box<ProgramPicker>),
    Unsaved(Guarded),
    /// Work left by a crash.
    Recover(Box<crate::recovery::Found>),
    /// First start of the AppImage: add it to the applications menu?
    AddLauncher(Launcher),
}

impl IdeApp {
    /// Start of the IDE from an AppImage: its launcher follows it, or is offered once.
    pub(super) fn start_launcher(&mut self) {
        let Some(launcher) = Launcher::running() else {
            return;
        };
        match launcher.state() {
            State::Mine => {
                if let Err(e) = launcher.follow() {
                    self.error(e);
                }
            }
            State::OtherAppImage(_) => {}
            State::Absent | State::Foreign => {
                if config::read_offer_launcher(self.emu.config_path()) {
                    self.offered_launcher = Some(launcher);
                }
            }
        }
    }

    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        let mut close = false;
        match dialog {
            Dialog::NewProject {
                name,
                parent,
                kind,
                assembler,
                error,
            } => {
                let modal = egui::Modal::new(egui::Id::unique("new-project")).show(ctx, |ui| {
                    ui.set_width(420.0);
                    ui.heading(tr!("New project"));
                    ui.add_space(8.0);
                    egui::Grid::new("new-project-grid")
                        .num_columns(2)
                        .spacing([8.0, 8.0])
                        .show(ui, |ui| {
                            ui.label(tr!("Name:"));
                            let edit = ui.add(
                                egui::TextEdit::singleline(name)
                                    .hint_text(tr!("MyGame"))
                                    .desired_width(300.0),
                            );
                            if edit.changed() {
                                *error = None;
                            }
                            if ui.memory(|m| m.focused().is_none()) {
                                edit.request_focus();
                            }
                            ui.end_row();

                            ui.label(tr!("Parent folder:"));
                            ui.horizontal(|ui| {
                                let shown = parent
                                    .as_ref()
                                    .map_or(tr!("(none)").to_owned(), |p| p.display().to_string());
                                ui.label(RichText::new(shown).monospace());
                                if ui.button(tr!("Choose…")).clicked() {
                                    let mut dialog = crate::centering::file_dialog()
                                        .set_title(tr!("Parent folder of the project"));
                                    if let Some(p) = parent.as_ref() {
                                        dialog = dialog.set_directory(p);
                                    }
                                    if let Some(dir) = dialog.pick_folder() {
                                        *parent = Some(dir);
                                    }
                                }
                            });
                            ui.end_row();

                            ui.label(tr!("Type:"));
                            ui.horizontal(|ui| {
                                ui.radio_value(kind, ProjectKind::Assembler, tr!("Assembly"));
                                ui.radio_value(kind, ProjectKind::Basic, "BASIC");
                            });
                            ui.end_row();

                            if *kind == ProjectKind::Assembler {
                                ui.label(tr!("Assembler:"));
                                ui.vertical(|ui| assembler_choice(ui, assembler));
                                ui.end_row();
                            }
                        });
                    if let (Some(p), false) = (parent.as_ref(), name.trim().is_empty()) {
                        ui.label(
                            RichText::new(tr!(
                                "Will be created in: {path}",
                                path = p.join(name.trim()).display()
                            ))
                            .color(ui.visuals().weak_text_color()),
                        );
                    }
                    if let Some(e) = error {
                        ui.colored_label(ui.visuals().error_fg_color, e.as_str());
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let can_create = parent.is_some() && !name.trim().is_empty();
                        let enter = ui.input(|i| i.key_pressed(Key::Enter));
                        if (ui
                            .add_enabled(can_create, egui::Button::new(tr!("Create")))
                            .clicked()
                            || (enter && can_create))
                            && let Some(parent) = parent.clone()
                        {
                            self.actions.push(Action::CreateProject {
                                parent,
                                name: name.clone(),
                                kind: *kind,
                                assembler: *assembler,
                            });
                        }
                        if ui.button(tr!("Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
                close |= modal.should_close();
            }
            Dialog::ProjectSettings(settings) => match &mut self.project {
                Some(project) => {
                    let before = project.build.assembler;
                    match settings.show(ctx, project) {
                        Outcome::Open => {}
                        Outcome::Cancel => close = true,
                        Outcome::Saved => {
                            close = true;
                            let after = project.build.assembler;
                            self.status = Some((tr!("Project settings saved.").into(), false));
                            self.apply_video();
                            self.apply_sid_model();
                            if !before.same_syntax(after) {
                                self.convert_exports();
                            }
                        }
                    }
                }
                None => close = true,
            },
            Dialog::PickProgram(picker) => match picker.show(ctx, self.emu.has_drive()) {
                program_ui::Outcome::Open => {}
                program_ui::Outcome::Cancel => close = true,
                program_ui::Outcome::Run { prg, disk, tape } => {
                    close = true;
                    match disk {
                        Some(run) if self.emu.has_drive() => self.emu.send(Command::RunDisk(run)),
                        _ => self.emu.send(Command::RunPrg(prg)),
                    }
                    if let Some(tape) = tape {
                        self.emu.send(Command::InsertTape(Some(tape)));
                    }
                }
                program_ui::Outcome::Load(prg) => {
                    close = true;
                    self.emu.send(Command::LoadPrg(prg));
                }
            },
            Dialog::NewEntry {
                dir,
                name,
                is_dir,
                kind,
                error,
            } => {
                let title = match kind {
                    Some(kind) => tr!("New file: {kind}", kind = kind.title()),
                    None if *is_dir => tr!("New folder").to_owned(),
                    None => tr!("New file").to_owned(),
                };
                let modal = egui::Modal::new(egui::Id::unique("new-entry")).show(ctx, |ui| {
                    ui.set_width(360.0);
                    ui.heading(title);
                    let shown = self
                        .project
                        .as_ref()
                        .map_or(dir.as_path(), |p| p.relative(dir))
                        .display()
                        .to_string();
                    ui.label(
                        RichText::new(tr!("In: /{path}", path = shown))
                            .color(ui.visuals().weak_text_color()),
                    );
                    ui.add_space(4.0);
                    let hint = if *is_dir { "lib" } else { "sprites.asm" };
                    let edit = ui.add(
                        egui::TextEdit::singleline(name)
                            .hint_text(hint)
                            .desired_width(f32::INFINITY),
                    );
                    if edit.changed() {
                        *error = None;
                    }
                    if ui.memory(|m| m.focused().is_none()) {
                        edit.request_focus();
                        // The proposed name is replaced by typing, not its
                        // extension.
                        if let Some(dot) = name.rfind('.') {
                            select_start(ui.ctx(), edit.id, name[..dot].chars().count());
                        }
                    }
                    if let Some(e) = error {
                        ui.colored_label(ui.visuals().error_fg_color, e.as_str());
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let ok = !name.trim().is_empty();
                        let enter = ui.input(|i| i.key_pressed(Key::Enter));
                        if ui
                            .add_enabled(ok, egui::Button::new(tr!("Create")))
                            .clicked()
                            || (enter && ok)
                        {
                            self.actions.push(Action::CreateEntry {
                                dir: dir.clone(),
                                name: kind.map_or_else(|| name.clone(), |k| k.complete(name)),
                                is_dir: *is_dir,
                            });
                        }
                        if ui.button(tr!("Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
                close |= modal.should_close();
            }
            Dialog::Rename { path, name, error } => {
                let modal = egui::Modal::new(egui::Id::unique("rename")).show(ctx, |ui| {
                    ui.set_width(360.0);
                    ui.heading(tr!("Rename"));
                    let edit =
                        ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY));
                    if edit.changed() {
                        *error = None;
                    }
                    if ui.memory(|m| m.focused().is_none()) {
                        edit.request_focus();
                    }
                    if let Some(e) = error {
                        ui.colored_label(ui.visuals().error_fg_color, e.as_str());
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let ok = !name.trim().is_empty();
                        let enter = ui.input(|i| i.key_pressed(Key::Enter));
                        if ui
                            .add_enabled(ok, egui::Button::new(tr!("Rename")))
                            .clicked()
                            || (enter && ok)
                        {
                            self.actions.push(Action::Rename {
                                path: path.clone(),
                                name: name.clone(),
                            });
                        }
                        if ui.button(tr!("Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
                close |= modal.should_close();
            }
            Dialog::Delete {
                path,
                is_dir,
                exports,
                unsaved,
            } => {
                let modal = egui::Modal::new(egui::Id::unique("delete")).show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.heading(if *is_dir {
                        tr!("Delete the folder?")
                    } else {
                        tr!("Delete the file?")
                    });
                    let shown = self
                        .project
                        .as_ref()
                        .map_or(path.as_path(), |p| p.relative(path))
                        .display()
                        .to_string();
                    ui.label(RichText::new(format!("/{shown}")).monospace());
                    if *is_dir {
                        ui.label(tr!(
                            "The folder and all its content will be moved to the trash."
                        ));
                    } else {
                        ui.label(tr!("The file will be moved to the trash."));
                    }
                    if !exports.is_empty() {
                        ui.label(tr!("Its exported files will also be moved:"));
                        for name in exports.iter().filter_map(|p| p.file_name()) {
                            ui.label(RichText::new(name.to_string_lossy()).monospace());
                        }
                    }
                    if *unsaved > 0 {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            tr!(
                                "{count} open tab(s) have unsaved changes, which will be lost.",
                                count = unsaved
                            ),
                        );
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr!("Move to the trash")).clicked() {
                            self.actions.push(Action::Delete {
                                path: path.clone(),
                                exports: exports.clone(),
                            });
                        }
                        if ui.button(tr!("Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
                close |= modal.should_close();
            }
            Dialog::Unsaved(guarded) => {
                let guarded = *guarded;
                let names: Vec<String> = match guarded {
                    Guarded::CloseTab(_, doc) => self
                        .index_of(doc)
                        .map(|i| self.docs[i].file_name())
                        .into_iter()
                        .collect(),
                    _ => self
                        .docs
                        .iter()
                        .filter(|d| d.is_dirty())
                        .map(Document::file_name)
                        .collect(),
                };
                let mut choice = None;
                let modal = egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.heading(tr!("Unsaved changes"));
                    ui.add_space(4.0);
                    ui.label(tr!("These files were modified:"));
                    for n in &names {
                        ui.label(RichText::new(format!("  • {n}")).monospace());
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr!("Save")).clicked() {
                            choice = Some(true);
                        }
                        if ui.button(tr!("Don't save")).clicked() {
                            choice = Some(false);
                        }
                        if ui.button(tr!("Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
                close |= modal.should_close();
                if let Some(save) = choice {
                    self.dialog = None;
                    let saved = !save
                        || match guarded {
                            Guarded::CloseTab(_, doc) => {
                                self.index_of(doc).is_none_or(|i| self.save(i))
                            }
                            _ => self.save_all(),
                        };
                    // If writing fails, the action is not run.
                    if saved {
                        self.run_guarded(ctx, guarded);
                    }
                    return;
                }
            }
            Dialog::Recover(found) => {
                let root = self.project.as_ref().map(|p| p.root.as_path());
                let log = config::crash_log().filter(|log| {
                    std::fs::metadata(log)
                        .and_then(|m| m.modified())
                        .is_ok_and(|crash| crash >= found.written)
                });
                let mut choice = None;
                let modal = egui::Modal::new(egui::Id::unique("recover")).show(ctx, |ui| {
                    ui.set_width(440.0);
                    ui.heading(tr!("Recover unsaved changes"));
                    ui.add_space(4.0);
                    ui.label(tr!(
                        "Kernal Studio did not close normally. These files had unsaved changes:"
                    ));
                    egui::ScrollArea::vertical()
                        .max_height(200.0)
                        .show(ui, |ui| {
                            for file in &found.files {
                                let name = match root {
                                    Some(root) => session::saved_path(root, &file.path),
                                    None => file.path.display().to_string(),
                                };
                                ui.label(RichText::new(format!("  • {name}")).monospace());
                            }
                        });
                    if let Some(log) = log {
                        ui.add_space(4.0);
                        ui.label(tr!("Crash report: {path}", path = log.display()));
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .button(tr!("Restore"))
                            .on_hover_text(tr!("Opens the files with their changes, not saved yet"))
                            .clicked()
                        {
                            choice = Some(true);
                        }
                        if ui
                            .button(tr!("Discard the changes"))
                            .on_hover_text(tr!("Forgets these changes for good"))
                            .clicked()
                        {
                            choice = Some(false);
                        }
                        if ui
                            .button(tr!("Later"))
                            .on_hover_text(tr!("Asks again when the project is next opened"))
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
                close |= modal.should_close();
                if let Some(restore) = choice
                    && let Some(Dialog::Recover(found)) = self.dialog.take()
                {
                    if restore {
                        self.recover(ctx, *found);
                    } else {
                        found.delete();
                        self.offer_recovery();
                    }
                    return;
                }
            }
            Dialog::AddLauncher(launcher) => {
                let mut choice = None;
                let modal = egui::Modal::new(egui::Id::unique("add-launcher")).show(ctx, |ui| {
                    ui.set_width(440.0);
                    ui.heading(tr!("Add Kernal Studio to the applications menu?"));
                    ui.add_space(4.0);
                    ui.label(tr!(
                        "The launcher, the icon and the file types follow this AppImage when it is updated or moved."
                    ));
                    if launcher.state() == State::Foreign {
                        ui.add_space(4.0);
                        ui.label(tr!("This launcher, already there, will be replaced:"));
                        ui.label(RichText::new(launcher.file().display().to_string()).monospace());
                    }
                    ui.add_space(4.0);
                    ui.weak(tr!(
                        "Can be changed later in File > Settings > Applications menu."
                    ));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr!("Add")).clicked() {
                            choice = Some(true);
                        }
                        if ui.button(tr!("No")).clicked() {
                            choice = Some(false);
                        }
                    });
                });
                if modal.should_close() {
                    choice = Some(false);
                }
                if let Some(add) = choice {
                    let added = if add { launcher.install() } else { Ok(()) };
                    self.dialog = None;
                    let answered = config::stop_offering_launcher(self.emu.config_path());
                    match added.and(answered) {
                        Ok(()) if add => {
                            self.info(tr!("Kernal Studio is in the applications menu."));
                        }
                        Ok(()) => {}
                        Err(e) => self.error(e),
                    }
                    return;
                }
            }
        }
        if close {
            self.dialog = None;
        }
    }
}

/// Selects the first `count` characters of the text field `id`.
pub(super) fn select_start(ctx: &egui::Context, id: egui::Id, count: usize) {
    use egui::text::{CCursor, CCursorRange};
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(0),
        CCursor::new(count),
    )));
    state.store(ctx, id);
}
