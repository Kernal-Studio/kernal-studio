//! Actions asked by the interface, applied at the end of the frame.

use super::*;

/// Action asked by the interface, applied at the end of the frame.
pub(super) enum Action {
    NewProjectDialog,
    OpenProjectDialog,
    OpenRecent(PathBuf),
    ClearRecent,
    CreateProject {
        parent: PathBuf,
        name: String,
        kind: ProjectKind,
        assembler: AssemblerKind,
    },
    ProjectSettings,
    CloseProject,
    OpenFile(PathBuf),
    /// Opens a file and places the cursor (line and column from 1).
    GotoLine(PathBuf, usize, usize),
    /// Opens a file and selects characters of it.
    Select(PathBuf, std::ops::Range<usize>),
    /// Tab `i` takes the version on disk (bar of decision 0038).
    ReloadFromDisk(usize),
    /// Tab `i` keeps its text despite the change on disk.
    KeepMine(usize),
    /// Opens the search box on this tab.
    Search(crate::finder::Tab),
    /// Find in the project box, replacing or not.
    FindInProject {
        replacing: bool,
    },
    /// Replaces the search of the box in these files, except in the lines
    /// given (from 0).
    ReplaceInProject(Vec<(PathBuf, Vec<usize>)>),
    /// Builds the main file of the project, then runs it if asked.
    Build {
        run: bool,
    },
    NewEntryDialog {
        dir: PathBuf,
        is_dir: bool,
    },
    /// Asks for the name of a new file of this kind.
    NewFileDialog {
        dir: PathBuf,
        kind: FileKind,
    },
    CreateEntry {
        dir: PathBuf,
        name: String,
        is_dir: bool,
    },
    SetMain(PathBuf),
    RenameDialog(PathBuf),
    Rename {
        path: PathBuf,
        name: String,
    },
    /// Drag and drop in the Files panel: `path` goes into the folder `dir`.
    Move {
        path: PathBuf,
        dir: PathBuf,
    },
    DeleteDialog(PathBuf),
    /// An asset is deleted with its exports, as the dialog said.
    Delete {
        path: PathBuf,
        exports: Vec<PathBuf>,
    },
    RefreshTree,
    /// Shows a tab of an area.
    Activate(AreaId, DocId),
    CloseTab(AreaId, DocId),
    /// Cuts an area in two, the document in the new half (decision 0040).
    SplitTab(AreaId, DocId, Axis),
    /// Drag and drop of a tab: before the tab at a place, or last.
    MoveTab {
        from: AreaId,
        doc: DocId,
        to: AreaId,
        at: Option<usize>,
    },
    Save(usize),
    SaveAll,
    Quit,
}

/// Action that loses unsaved changes unless the user is asked.
#[derive(Clone, Copy)]
pub(super) enum Guarded {
    CloseTab(AreaId, DocId),
    CloseProject,
    OpenProjectDialog,
    /// Project from "Recent projects" (path in `pending_open`).
    OpenRecent,
    NewProjectDialog,
    Quit,
    /// Quit, then start the version just installed (decision 0004).
    Restart,
}

impl IdeApp {
    pub(super) fn has_unsaved(&self, guarded: Guarded) -> bool {
        match guarded {
            // Still open in another area: nothing is lost.
            Guarded::CloseTab(_, doc) => {
                self.areas.count(doc) == 1
                    && self.index_of(doc).is_some_and(|i| self.docs[i].is_dirty())
            }
            _ => self.docs.iter().any(Document::is_dirty),
        }
    }

    /// Runs the action without checking pending changes.
    pub(super) fn run_guarded(&mut self, ctx: &egui::Context, guarded: Guarded) {
        match guarded {
            Guarded::CloseTab(area, doc) => self.close_tab(area, doc),
            Guarded::CloseProject => self.close_project(ctx),
            Guarded::OpenProjectDialog => {
                if let Some(dir) = crate::centering::file_dialog()
                    .set_title(tr!("Open a project (folder)"))
                    .pick_folder()
                {
                    self.open_project(ctx, &dir);
                }
            }
            Guarded::OpenRecent => {
                if let Some(dir) = self.pending_open.take() {
                    if dir.is_dir() {
                        self.open_project(ctx, &dir);
                    } else {
                        self.error(tr!("Project not found: {path}", path = dir.display()));
                    }
                }
            }
            Guarded::NewProjectDialog => {
                let parent = self
                    .project
                    .as_ref()
                    .and_then(|p| p.root.parent().map(Path::to_path_buf))
                    .or_else(home_dir);
                self.dialog = Some(Dialog::NewProject {
                    name: String::new(),
                    parent,
                    kind: ProjectKind::Assembler,
                    assembler: AssemblerKind::KernalKompiler,
                    error: None,
                });
            }
            Guarded::Quit | Guarded::Restart => {
                if matches!(guarded, Guarded::Restart) {
                    crate::update::restart_at_exit();
                }
                self.save_session(ctx);
                self.allow_quit = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// Runs the action, after confirmation if changes remain.
    pub(super) fn request(&mut self, ctx: &egui::Context, guarded: Guarded) {
        self.save_assets();
        if self.has_unsaved(guarded) {
            self.dialog = Some(Dialog::Unsaved(guarded));
        } else {
            self.run_guarded(ctx, guarded);
        }
    }

    pub(super) fn apply_actions(&mut self, ctx: &egui::Context) {
        for action in std::mem::take(&mut self.actions) {
            match action {
                Action::NewProjectDialog => self.request(ctx, Guarded::NewProjectDialog),
                Action::OpenProjectDialog => self.request(ctx, Guarded::OpenProjectDialog),
                Action::OpenRecent(dir) => {
                    self.pending_open = Some(dir);
                    self.request(ctx, Guarded::OpenRecent);
                }
                Action::ClearRecent => self.set_recent(Vec::new()),
                Action::CreateProject {
                    parent,
                    name,
                    kind,
                    assembler,
                } => match Project::create(&parent, &name, kind, assembler) {
                    Ok(p) => {
                        self.dialog = None;
                        let root = p.root.clone();
                        self.open_project(ctx, &root);
                        self.info(tr!("Project created: {path}", path = root.display()));
                    }
                    Err(e) => {
                        if let Some(Dialog::NewProject { error, .. }) = &mut self.dialog {
                            *error = Some(e);
                        }
                    }
                },
                Action::ProjectSettings => {
                    if let Some(p) = &self.project {
                        let config = Config::load(self.emu.config_path()).unwrap_or_default();
                        self.dialog = Some(Dialog::ProjectSettings(ProjectSettings::new(
                            p,
                            &self.tree,
                            crate::project_settings_ui::Ready {
                                kickass: config.kickass.jar.is_some(),
                                tass: config.has_tass(),
                                acme: config.has_acme(),
                            },
                            self.default_video,
                            self.default_sid,
                            self.emu.snapshot().roms,
                        )));
                    }
                }
                Action::CloseProject => self.request(ctx, Guarded::CloseProject),
                Action::OpenFile(path) => self.open_file(&path),
                Action::GotoLine(path, line, col) => {
                    self.open_file(&path);
                    if self
                        .active_text()
                        .is_some_and(|i| self.docs[i].path == path)
                    {
                        self.pending_goto = Some((line, col));
                        self.focus_editor = true;
                    }
                }
                Action::Select(path, range) => {
                    self.open_file(&path);
                    if self
                        .active_text()
                        .is_some_and(|i| self.docs[i].path == path)
                    {
                        self.pending_select = Some(range);
                        self.focus_editor = true;
                    }
                }
                Action::FindInProject { replacing } => {
                    self.open_finder(ctx, crate::finder::Tab::Code, replacing)
                }
                Action::Search(tab) => self.open_finder(ctx, tab, false),
                Action::ReplaceInProject(files) => self.replace_in_project(ctx, files),
                Action::Build { run } => self.build(ctx, run),
                Action::NewEntryDialog { dir, is_dir } => {
                    self.dialog = Some(Dialog::NewEntry {
                        dir,
                        name: String::new(),
                        is_dir,
                        kind: None,
                        error: None,
                    });
                }
                Action::NewFileDialog { dir, kind } => {
                    self.dialog = Some(Dialog::NewEntry {
                        name: kind.free_name(&dir),
                        dir,
                        is_dir: false,
                        kind: Some(kind),
                        error: None,
                    });
                }
                Action::CreateEntry { dir, name, is_dir } => {
                    let result = if is_dir {
                        project::create_dir(&dir, &name)
                    } else {
                        project::create_file(&dir, &name)
                    };
                    match result {
                        Ok(path) => {
                            self.dialog = None;
                            self.refresh_tree();
                            if !is_dir {
                                self.open_file(&path);
                            }
                        }
                        Err(e) => {
                            if let Some(Dialog::NewEntry { error, .. }) = &mut self.dialog {
                                *error = Some(e);
                            }
                        }
                    }
                }
                Action::SetMain(path) => {
                    if let Some(p) = &mut self.project {
                        p.config.main = p.relative_name(&path);
                        match p.save_config() {
                            Ok(()) => {
                                let main = p.config.main.clone();
                                self.info(tr!("Main file: {path}", path = main));
                            }
                            Err(e) => self.error(e),
                        }
                    }
                }
                Action::RenameDialog(path) => {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    self.dialog = Some(Dialog::Rename {
                        path,
                        name,
                        error: None,
                    });
                }
                Action::Rename { path, name } => {
                    if let Err(e) = self.rename_entry(ctx, &path, &name)
                        && let Some(Dialog::Rename { error, .. }) = &mut self.dialog
                    {
                        *error = Some(e);
                    }
                }
                Action::Move { path, dir } => self.move_entry(ctx, &path, &dir),
                Action::DeleteDialog(path) => {
                    let exports = crate::assets::own_exports(&path);
                    let unsaved = self
                        .docs
                        .iter()
                        .filter(|d| d.path.starts_with(&path) || exports.contains(&d.path))
                        .filter(|d| d.is_dirty())
                        .count();
                    self.dialog = Some(Dialog::Delete {
                        is_dir: path.is_dir(),
                        path,
                        exports,
                        unsaved,
                    });
                }
                Action::Delete { path, exports } => {
                    self.dialog = None;
                    match project::trash_entry(&path) {
                        Ok(()) => {
                            self.after_delete(&path);
                            let name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            self.info(tr!("{name} moved to the trash.", name = name));
                            for export in exports.iter().filter(|p| p.is_file()) {
                                match project::trash_entry(export) {
                                    Ok(()) => self.after_delete(export),
                                    Err(e) => self.error(e),
                                }
                            }
                        }
                        Err(e) => self.error(e),
                    }
                }
                Action::RefreshTree => self.refresh_tree(),
                Action::Activate(area, doc) => {
                    if self.areas.has(area, doc) {
                        self.areas.show(area, doc);
                        self.focus_editor = true;
                    }
                }
                Action::CloseTab(area, doc) => self.request(ctx, Guarded::CloseTab(area, doc)),
                Action::SplitTab(area, doc, axis) => self.split_tab(ctx, area, doc, axis),
                Action::MoveTab { from, doc, to, at } => self.move_tab(ctx, from, doc, to, at),
                Action::Save(i) => {
                    self.save(i);
                }
                Action::ReloadFromDisk(i) => {
                    self.reload_from_disk(ctx, i, false);
                    self.focus_editor = true;
                }
                Action::KeepMine(i) => {
                    if let Some(doc) = self.docs.get_mut(i) {
                        doc.keep_mine();
                    }
                    self.focus_editor = true;
                }
                Action::SaveAll => {
                    self.save_all();
                }
                Action::Quit => self.request(ctx, Guarded::Quit),
            }
        }
    }

    /// Actions of the emulator that need a dialog, the status bar or the breakpoints.
    pub(super) fn apply_emu_actions(&mut self) {
        for action in std::mem::take(&mut self.emu_actions) {
            match action {
                EmuAction::LoadProgram => match self.emu.load_program_dialog() {
                    Some(Ok(Loaded::Prg(bytes))) => self.emu.send(Command::LoadPrg(bytes)),
                    Some(Ok(Loaded::Tape(tape, name))) => {
                        self.emu.send(Command::RunTape(tape, name));
                    }
                    Some(Ok(Loaded::Cartridge(cart, name))) => {
                        self.emu.send(Command::InsertCartridge(Some((cart, name))));
                    }
                    Some(Ok(Loaded::Image(picker))) => {
                        self.dialog = Some(Dialog::PickProgram(Box::new(picker)));
                    }
                    Some(Err(e)) => self.error(e),
                    None => {}
                },
                EmuAction::InsertDisk => {
                    if let Some(msg) = self.emu.insert_disk_dialog() {
                        self.status = Some(msg);
                    }
                }
                EmuAction::SaveDisk => self.emu.save_disk_dialog(),
                EmuAction::InsertTape => {
                    if let Some(msg) = self.emu.insert_tape_dialog() {
                        self.status = Some(msg);
                    }
                }
                EmuAction::SaveTape => self.emu.save_tape_dialog(),
                EmuAction::InsertCartridge => {
                    if let Some(msg) = self.emu.insert_cartridge_dialog() {
                        self.status = Some(msg);
                    }
                }
                EmuAction::SaveCartridge => self.emu.save_cartridge_dialog(),
                EmuAction::SaveState => self.emu.save_state_dialog(),
                EmuAction::LoadState => {
                    if let Some(msg) = self.emu.load_state_dialog() {
                        self.status = Some(msg);
                    }
                }
                EmuAction::ToggleBreakpoint(addr) => self.bps.toggle_address(addr),
                EmuAction::ToggleDriveBreakpoint(addr) => self.bps.toggle_drive(addr),
                EmuAction::MemoryBreak(start, end, kind) => match kind {
                    Some(kind) => {
                        self.bps.set_memory(start, end, kind);
                        self.layout.set_open(Pane::Breakpoints, true);
                    }
                    None => self.bps.remove_memory(start, end),
                },
            }
        }
    }
}
