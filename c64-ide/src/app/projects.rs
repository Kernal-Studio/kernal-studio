//! Opening, building and closing a project, and what it asks of the machine.

use super::*;

impl IdeApp {
    /// Start of the IDE with a file, from the file manager or the command line: opened in
    /// its project, if it is in one. A program goes to the emulator.
    pub(super) fn open_argument(&mut self, ctx: &egui::Context, file: PathBuf) {
        if let Some(root) = Project::root_of(&file) {
            self.open_project(ctx, &root);
        }
        if program_ui::is_program(&file) {
            self.opened_program = Some(file);
        } else {
            self.open_file(&file);
        }
    }

    /// Runs a program; the user chooses it in a disk or an archive.
    pub(super) fn run_program(&mut self, loaded: Result<Loaded, String>) {
        match loaded {
            Ok(Loaded::Prg(bytes)) => self.emu.send(Command::RunPrg(bytes)),
            Ok(Loaded::Tape(tape, name)) => self.emu.send(Command::RunTape(tape, name)),
            Ok(Loaded::Cartridge(cart, name)) => {
                self.emu.send(Command::InsertCartridge(Some((cart, name))));
            }
            Ok(Loaded::Image(picker)) => {
                self.dialog = Some(Dialog::PickProgram(Box::new(picker)));
            }
            Err(e) => self.error(e),
        }
    }

    pub(super) fn open_project(&mut self, ctx: &egui::Context, path: &Path) {
        match Project::open(path) {
            Ok(project) => {
                self.emu.set_symbols(Default::default());
                let (saved, err) = SavedDebug::load(&project.root);
                self.bps.load_saved(&project.root, &saved.breakpoints);
                self.watches = saved.watches;
                self.watches_unsaved = false;
                self.sync_folds();
                self.save_session(ctx);
                self.close_files();
                let (folds, folds_err) = SavedFolds::load(&project.root);
                self.folds = folds;
                self.tree = project.tree();
                let main = project.main_path();
                match err {
                    Some(e) => self.error(tr!(
                        "Cannot restore the breakpoints and watches: {error}",
                        error = e
                    )),
                    None => self.info(tr!("Project opened: {name}", name = project.config.name)),
                }
                if let Some(e) = folds_err {
                    self.error(tr!("Cannot restore the folded blocks: {error}", error = e));
                }
                self.remember_project(&project.root);
                self.git.set_project(Some(&project.root));
                if let Err(e) = self.emu.set_joystick_project(Some(&project.root)) {
                    self.error(e);
                }
                self.hunk_popup = None;
                self.project = Some(project);
                self.apply_video();
                self.apply_sid_model();
                if !self.restore_session(ctx)
                    && let Some(main) = main.filter(|p| p.is_file())
                {
                    self.open_file(&main);
                }
                self.offer_recovery();
            }
            Err(e) => self.error(e),
        }
    }

    /// Closes the tabs of a project; the documentation stays open.
    pub(super) fn close_files(&mut self) {
        let (kept, closed) = std::mem::take(&mut self.docs)
            .into_iter()
            .partition(|d| d.help.is_some());
        self.docs = kept;
        for doc in closed {
            self.areas.close_everywhere(doc.id);
        }
        self.areas.show_none(self.areas.focused().id);
    }

    /// Puts the project first in the recent projects and saves the list.
    pub(super) fn remember_project(&mut self, root: &Path) {
        let root = c64_toolchain::system::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let list = config::push_recent(&self.recent, &root);
        self.set_recent(list);
    }

    pub(super) fn set_recent(&mut self, list: Vec<PathBuf>) {
        if list == self.recent {
            return;
        }
        if let Err(e) = config::write_recent(self.emu.config_path(), &list) {
            self.error(tr!(
                "Cannot save the list of recent projects: {error}",
                error = e
            ));
        }
        self.recent = list;
    }

    pub(super) fn close_project(&mut self, ctx: &egui::Context) {
        self.save_debug_state();
        self.sync_folds();
        self.save_session(ctx);
        self.session = None;
        self.folds = SavedFolds::default();
        self.project = None;
        self.emu.set_symbols(Default::default());
        self.bps = Breakpoints::default();
        self.bps.mark_dirty();
        self.watches.clear();
        self.tree.clear();
        self.close_files();
        self.cursor = None;
        self.git.set_project(None);
        // Without a project, there is no file of its own to fail on.
        let _ = self.emu.set_joystick_project(None);
        self.hunk_popup = None;
        self.info(tr!("Project closed."));
        self.apply_video();
        self.apply_sid_model();
    }

    /// Video standard of the project (or the default one without a project
    /// or when the project does not choose).
    pub(super) fn project_video(&self) -> c64_core::VideoStandard {
        self.project
            .as_ref()
            .and_then(|p| p.config.video)
            .unwrap_or(self.default_video)
    }

    /// Puts the C64 on the standard of the project (it restarts if it was on
    /// the other one), and makes it the project's computer (C64 or C128).
    pub(super) fn apply_video(&self) {
        self.emu
            .send(Command::SetVideoStandard(self.project_video()));
        self.emu.send(Command::SetMachine(self.project_machine()));
        let ram = self.project.as_ref().and_then(|p| p.config.ram);
        self.emu.send(Command::SetTedRam(ram.unwrap_or(16)));
        let drive = self.project.as_ref().and_then(|p| p.config.drive);
        self.emu.send(Command::Use1551(drive == Some(1551)));
    }

    /// Computer of the project (the C64 without a project or when the
    /// project does not choose).
    pub(super) fn project_machine(&self) -> c64_core::Machine {
        self.project
            .as_ref()
            .and_then(|p| p.config.machine)
            .unwrap_or_default()
    }

    /// Assembler of the project; without one, that of the projects that do
    /// not choose.
    pub(super) fn project_assembler(&self) -> AssemblerKind {
        self.project
            .as_ref()
            .map(|p| p.build.assembler)
            .unwrap_or_default()
    }

    /// Folder of the main file, from which ACME looks for every file.
    pub(super) fn main_folder(&self) -> Option<PathBuf> {
        let main = self.project.as_ref()?.main_path()?;
        Some(main.parent()?.to_path_buf())
    }

    /// Writes the exports of an asset, as it is on the disk.
    pub(super) fn export_asset(&self, path: &Path) -> Result<String, String> {
        let mut asset = AssetEditor::open(path, None, self.project_video())?;
        asset.assembler = self.project_assembler();
        asset.export()
    }

    /// The project changed from one syntax to another (decision 0056): the
    /// sources already exported by the asset editors are written again.
    pub(super) fn convert_exports(&mut self) {
        fn assets(nodes: &[TreeNode], out: &mut Vec<PathBuf>) {
            for node in nodes {
                match &node.children {
                    Some(children) => assets(children, out),
                    None if asset_ui::is_asset(&node.path) => out.push(node.path.clone()),
                    None => {}
                }
            }
        }
        let mut paths = Vec::new();
        assets(&self.tree, &mut paths);
        for path in paths {
            let has_source = crate::assets::own_exports(&path)
                .iter()
                .any(|p| p.extension().is_some_and(|e| e == "asm"));
            if has_source && let Err(e) = self.export_asset(&path) {
                self.error(e);
            }
        }
        self.refresh_tree();
    }

    /// SID model of the project (or the default one without a project or
    /// when the project does not choose).
    pub(super) fn project_sid_model(&self) -> c64_core::sid::SidModel {
        self.project
            .as_ref()
            .and_then(|p| p.config.sid_model)
            .unwrap_or(self.default_sid)
    }

    /// Puts the emulated SID on the model in force (no restart).
    pub(super) fn apply_sid_model(&mut self) {
        let model = self.project_sid_model();
        if model != self.emu.sid_model() {
            self.emu.set_sid_model(model);
        }
    }

    /// Emulator ▸ SID: the machine changes, and the choice is kept where
    /// the model in force comes from (the project, or `c64.toml`).
    pub(super) fn choose_sid_model(&mut self, model: c64_core::sid::SidModel) {
        self.emu.set_sid_model(model);
        let saved = match self
            .project
            .as_mut()
            .filter(|p| p.config.sid_model.is_some())
        {
            Some(project) => {
                project.config.sid_model = Some(model);
                project.save_config()
            }
            None => {
                self.default_sid = model;
                config::write_sid_model(self.emu.config_path(), model)
            }
        };
        if let Err(e) = saved {
            self.error(e);
        }
    }

    /// Video standard of the emulated C64.
    pub(super) fn machine_video(&self) -> c64_core::VideoStandard {
        self.emu.snapshot().timing.standard
    }

    /// Hover text of the command that switches the C64 to the other
    /// standard.
    pub(super) fn switch_video_hint(&self) -> String {
        let other = self.machine_video().other();
        tr!(
            "Restarts the C64 in {standard}. The project settings are not changed.",
            standard = other.name()
        )
    }

    /// Saves everything, then builds the main file of the project: with its
    /// assembler, or the tokenizer for a BASIC program.
    pub(super) fn build(&mut self, ctx: &egui::Context, run: bool) {
        if self.compile.is_busy() {
            self.info(tr!("A build is already running."));
            return;
        }
        let Some(project) = &self.project else {
            self.error(tr!("Open a project to build."));
            return;
        };
        let Some(main) = project.main_path() else {
            self.error(tr!(
                "No main file. To choose one: right-click a file ▸ Set as main file."
            ));
            return;
        };
        let has_extension = |ext| {
            main.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(ext))
        };
        let is_basic = has_extension("bas");
        if !crate::project::is_main_source(&main) {
            self.error(tr!(
                "Only assembler (.asm, .a) and BASIC (.bas) sources can be built."
            ));
            return;
        }
        let out_dir = project.root.join("build");
        let kind = project.build.assembler;
        let project_case = project.build.case_sensitive;
        let dialect = project.build.acme_dialect.clone();
        let c128 = project.config.machine == Some(c64_core::Machine::C128);
        let ted = project.config.machine.is_some_and(|m| m.has_ted());
        let machine = project.config.machine.unwrap_or_default();
        let packaging = Packaging {
            title: project.config.name.clone(),
            machine,
            media: project.build.media(machine),
        };
        if !self.save_all() {
            return;
        }
        let assembler = match kind {
            _ if is_basic && c128 => Assembler::Basic7,
            _ if is_basic && ted => Assembler::Basic35,
            _ if is_basic => Assembler::Basic,
            AssemblerKind::KernalKompiler => Assembler::KernalKompiler,
            AssemblerKind::Tass => match Config::load(self.emu.config_path()) {
                Ok(config) => {
                    let mut tass = config.tass();
                    tass.case_sensitive = project_case;
                    Assembler::Tass(tass)
                }
                Err(e) => {
                    self.error(e);
                    return;
                }
            },
            AssemblerKind::Acme => match Config::load(self.emu.config_path()) {
                Ok(config) => {
                    let mut acme = config.acme();
                    acme.dialect = dialect;
                    Assembler::Acme(acme)
                }
                Err(e) => {
                    self.error(e);
                    return;
                }
            },
            AssemblerKind::KickAss => {
                match Config::load(self.emu.config_path()).and_then(|c| c.kickass()) {
                    Ok(ka) => Assembler::KickAss(ka),
                    Err(e) => {
                        self.error(tr!(
                            "{error} The built-in assembler, KernalKompiler, can be selected \
                             in Project ▸ Project settings.",
                            error = e
                        ));
                        return;
                    }
                }
            }
        };
        // The standard and the machine of the project, not those the C64 was
        // switched to: the program is built for the machine it is meant for.
        let mut defines = vec![self.project_video().name().to_owned()];
        defines.extend(
            self.project_machine()
                .build_symbols()
                .iter()
                .map(|s| (*s).to_owned()),
        );
        self.compile
            .start(assembler, main, defines, out_dir, packaging, run, ctx);
    }
}

pub(super) fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}
