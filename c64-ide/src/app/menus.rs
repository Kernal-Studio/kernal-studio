//! Menu bar, its menus and the context menus of the Files panel.

use super::*;

/// Margins of the menu bar.
pub(super) const MENU_MARGIN: egui::Vec2 = egui::vec2(6.0, 4.0);

impl IdeApp {
    /// Submenu of the editor themes: built-in, then saved.
    pub(super) fn themes_menu(&mut self, m: &mut Menu) {
        let user = config::themes_dir()
            .map(|d| crate::theme::load_user(&d).0)
            .unwrap_or_default();
        let mut chosen = None;
        let current = self.editor_theme.clone();
        let mut item = |m: &mut Menu, t: &Theme| {
            let on = t.name == current.name && t.same_colors(&current);
            if m.item(Item::new(t.display_name()).mark(theme::Mark::Dot, on)) {
                chosen = Some(t.clone());
            }
        };
        for t in crate::theme::builtins() {
            item(m, &t);
        }
        if !user.is_empty() {
            m.separator();
            for (t, _) in &user {
                item(m, t);
            }
        }
        m.separator();
        if m.item(Item::new(tr!("Customise…"))) {
            self.settings.open_editor_theme(self.emu.config_path());
        }
        if let Some(t) = chosen {
            self.set_theme(t);
        }
    }

    /// Submenu of the look of the interface: dark or light, accent.
    pub(super) fn look_menu(&mut self, m: &mut Menu) {
        for mode in crate::theme::Mode::ALL {
            let item = Item::new(mode.label()).mark(theme::Mark::Dot, self.look.mode == mode);
            if m.item(item) && self.look.mode != mode {
                let look = crate::theme::Look { mode, ..self.look };
                match config::write_look(self.emu.config_path(), &look) {
                    Ok(()) => self.look = look,
                    Err(e) => self.error(e),
                }
            }
        }
        m.separator();
        if m.item(Item::new(tr!("Accent color…"))) {
            self.settings.open_interface(self.emu.config_path());
        }
    }

    /// Emulator ▸ Snapshots: quick slots, rewind, snapshot files.
    pub(super) fn snapshots_menu(&mut self, m: &mut Menu) {
        let snap = self.emu.snapshot();
        let (slots, current, history) = (snap.slots, snap.slot, snap.rewind_seconds);
        let running = !self.emu.is_idle();
        let item = Item::new(tr!("Rewind 1 second"))
            .held(SC_REWIND)
            .enabled(running && history >= 1.0)
            .hover(tr!(
                "Rewinds the emulation. Hold the keys to rewind up to 10 seconds; release \
                 them to resume."
            ))
            .disabled_hover(tr!("Available while the C64 is running."));
        if m.item(item) {
            self.emu.send(Command::RewindBy(1.0));
        }
        m.separator();
        let item = Item::new(tr!("Save to slot {slot}", slot = current))
            .keys(SC_QUICK_SAVE)
            .enabled(running);
        if m.item(item) {
            self.emu.send(Command::QuickSave);
        }
        let item = Item::new(tr!("Restore slot {slot}", slot = current))
            .keys(SC_QUICK_LOAD)
            .enabled(slots[usize::from(current)].is_some())
            .disabled_hover(tr!("This slot is empty."));
        if m.item(item) {
            self.emu.send(Command::QuickLoad);
        }
        m.note(tr!("Quick slots (Ctrl+Shift+0…9)"));
        for (n, info) in slots.iter().enumerate() {
            let n8 = n as u8;
            let label = match info {
                Some(i) => tr!(
                    "Slot {slot}: {age}, cycle {cycles}",
                    slot = n,
                    age = crate::rewind::age(i.taken),
                    cycles = i.cycles
                ),
                None => tr!("Slot {slot}: empty", slot = n),
            };
            m.submenu_marked(&label, theme::Mark::Dot, n8 == current, |m| {
                if m.item(Item::new(tr!("Save here")).enabled(running)) {
                    self.emu.send(Command::SaveSlot(n8));
                }
                if m.item(Item::new(tr!("Restore")).enabled(info.is_some())) {
                    self.emu.send(Command::LoadSlot(n8));
                }
            });
        }
        m.separator();
        if m.item(Item::new(tr!("Save a snapshot…"))) {
            self.emu_actions.push(EmuAction::SaveState);
        }
        if m.item(Item::new(tr!("Load a snapshot…"))) {
            self.emu_actions.push(EmuAction::LoadState);
        }
    }

    /// "Recent projects" submenu: folder name, path in a tooltip.
    pub(super) fn recent_menu(&mut self, m: &mut Menu) {
        let current = self
            .project
            .as_ref()
            .and_then(|p| c64_toolchain::system::canonicalize(&p.root).ok());
        for path in self.recent.clone() {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            let label = if current.as_ref() == Some(&path) {
                tr!("{name}  (open)", name = name)
            } else {
                name
            };
            let item = Item::new(label)
                .enabled(path.is_dir())
                .hover(path.display().to_string())
                .disabled_hover(tr!("Not found: {path}", path = path.display()));
            if m.item(item) {
                self.actions.push(Action::OpenRecent(path.clone()));
            }
        }
        m.separator();
        if m.item(Item::new(tr!("Clear the list"))) {
            self.actions.push(Action::ClearRecent);
        }
    }

    pub(super) fn menu_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        egui::MenuBar::new()
            .style(theme::menu_bar_style)
            .config(theme::menu_config())
            .ui(ui, |ui| {
                let integrated = self.title_bar.is_integrated();
                if integrated && self.shown_themes().0.hamburger_menu {
                    crate::title_bar::menu(ui, |ui| self.menus(&ctx, &mut Menu::draw(ui)));
                } else {
                    self.menus(&ctx, &mut Menu::draw(ui));
                }
                if integrated {
                    // The bar with the margins of its panel, and the end of
                    // the menus.
                    let bar = ui.max_rect().union(ui.min_rect()).expand2(MENU_MARGIN);
                    let left = ui.cursor().left();
                    self.title_bar.rest(ui, bar, left, &self.title, APP_NAME);
                }
            });
    }

    /// Every menu of the menu bar, drawn or listed for the command palette
    /// (decision 0037).
    pub(super) fn menus(&mut self, ctx: &egui::Context, m: &mut Menu) {
        let has_project = self.project.is_some();
        let has_doc = self.active().is_some();
        let has_file = self.active_file().is_some();
        let has_text = self.active_text().is_some();
        m.submenu(tr!("File"), |m| {
            if m.item(Item::new(tr!("New project…"))) {
                self.actions.push(Action::NewProjectDialog);
            }
            if m.item(Item::new(tr!("Open project…")).keys(SC_OPEN_PROJECT)) {
                self.actions.push(Action::OpenProjectDialog);
            }
            m.submenu_if(tr!("Recent projects"), !self.recent.is_empty(), "", |m| {
                self.recent_menu(m)
            });
            if m.item(Item::new(tr!("Close project")).enabled(has_project)) {
                self.actions.push(Action::CloseProject);
            }
            m.separator();
            let root = self.project.as_ref().map(|p| p.root.clone());
            m.submenu_if(
                tr!("New file"),
                has_project,
                tr!("Open a project first"),
                |m| new_file_menu(m, &root.unwrap_or_default(), true, &mut self.actions),
            );
            if m.item(Item::new(tr!("Save")).keys(SC_SAVE).enabled(has_file))
                && let Some(a) = self.active_file()
            {
                self.actions.push(Action::Save(a));
            }
            if m.item(
                Item::new(tr!("Save all"))
                    .keys(SC_SAVE_ALL)
                    .enabled(has_doc),
            ) {
                self.actions.push(Action::SaveAll);
            }
            if m.item(
                Item::new(tr!("Close tab"))
                    .keys(SC_CLOSE_TAB)
                    .enabled(has_doc),
            ) && let Some(doc) = self.areas.focused().active()
            {
                let area = self.areas.focused().id;
                self.actions.push(Action::CloseTab(area, doc));
            }
            m.separator();
            if m.item(Item::new(tr!("Settings…")).keys(SC_SETTINGS)) {
                self.settings.open(self.emu.config_path());
            }
            m.separator();
            if m.item(Item::new(tr!("Quit"))) {
                self.actions.push(Action::Quit);
            }
        });
        m.submenu(tr!("Edit"), |m| {
            for (label, keys, mode) in [
                (tr!("Find…"), SC_FIND, find::Mode::Find),
                (tr!("Replace…"), SC_REPLACE, find::Mode::Replace),
            ] {
                if m.item(Item::new(label).keys(keys).enabled(has_text)) {
                    self.open_find(ctx, mode);
                }
            }
            for (label, keys, request) in [
                (tr!("Find next"), SC_FIND_NEXT, find::Request::Next),
                (
                    tr!("Find previous"),
                    SC_FIND_PREVIOUS,
                    find::Request::Previous,
                ),
            ] {
                if m.item(Item::new(label).keys(keys).enabled(has_text)) {
                    self.find_request(ctx, request);
                }
            }
            m.separator();
            for (label, keys, replacing) in [
                (tr!("Find in project…"), SC_FIND_IN_PROJECT, false),
                (tr!("Replace in project…"), SC_REPLACE_IN_PROJECT, true),
            ] {
                let item = Item::new(label)
                    .keys(keys)
                    .enabled(has_project)
                    .disabled_hover(tr!("No project open."));
                if m.item(item) {
                    self.actions.push(Action::FindInProject { replacing });
                }
            }
            m.separator();
            let has_comments = self
                .active_text()
                .is_some_and(|a| self.docs[a].language.line_comment().is_some());
            let item = Item::new(tr!("Comment or uncomment lines"))
                .keys(SC_COMMENT)
                .enabled(has_comments);
            if m.item(item) {
                self.toggle_comment(ctx);
                self.focus_editor = true;
            }
            let item = Item::new(tr!("Suggest words"))
                .keys(SC_COMPLETE)
                .enabled(has_text);
            if m.item(item) {
                self.completion.ask();
                self.focus_editor = true;
            }
            let item = Item::new(tr!("Go to definition"))
                .keys(SC_GO_TO_DEFINITION)
                .enabled(has_text)
                .hover(tr!("Shortcut in the editor: Ctrl+click on a name"));
            if m.item(item) {
                self.definition_at_cursor();
            }
            let item = Item::new(tr!("Go back"))
                .keys(SC_GO_BACK)
                .enabled(self.can_go_back());
            if m.item(item) {
                self.go_back();
            }
            if m.item(
                Item::new(tr!("Go to line…"))
                    .keys(SC_GO_TO_LINE)
                    .enabled(has_text),
            ) {
                self.open_find(ctx, find::Mode::GoToLine);
            }
        });
        m.submenu(tr!("View"), |m| {
            if m.item(Item::new(tr!("Search everywhere…")).keys(SC_SEARCH)) {
                // At the end of the frame: the click that chose the item must
                // not count as a click outside the box.
                self.actions.push(Action::Search(crate::finder::Tab::All));
            }
            m.separator();
            let fullscreen = crate::title_bar::is_fullscreen(ctx);
            if m.item(
                Item::new(tr!("Full screen"))
                    .keys(SC_FULLSCREEN)
                    .mark(theme::Mark::Check, fullscreen),
            ) {
                crate::title_bar::toggle_fullscreen(ctx);
            }
            let item = Item::new(tr!("Emulated screen in full screen"))
                .keys(SC_EMU_FULL_SCREEN)
                .enabled(!self.emu.is_idle())
                .disabled_hover(tr!("No program is running."))
                .hover(tr!(
                    "Only the picture of the machine, which has the keyboard. The same keys \
                     go back to the IDE."
                ));
            if m.item(item) {
                self.emu.toggle_full_screen(ctx);
            }
            m.separator();
            if m.item(Item::new(tr!("Larger text")).keys(SC_ZOOM_IN)) {
                self.font_size = (self.font_size + 1.0).min(crate::fonts::MAX_SIZE.into());
            }
            if m.item(Item::new(tr!("Smaller text")).keys(SC_ZOOM_OUT)) {
                self.font_size = (self.font_size - 1.0).max(crate::fonts::MIN_SIZE.into());
            }
            if m.item(Item::new(tr!("Normal size")).keys(SC_ZOOM_RESET)) {
                self.font_size = self.fonts.editor.size.into();
            }
            m.separator();
            let (foldable, folded) = self.active_text().map_or((false, false), |a| {
                let folding = &self.docs[a].folding;
                (folding.has_regions(), folding.has_folds())
            });
            for (label, keys, command, enabled) in [
                (
                    tr!("Fold or unfold the block"),
                    SC_FOLD,
                    FoldCommand::Toggle,
                    foldable,
                ),
                (tr!("Fold all"), SC_FOLD_ALL, FoldCommand::FoldAll, foldable),
                (
                    tr!("Unfold all"),
                    SC_UNFOLD_ALL,
                    FoldCommand::UnfoldAll,
                    folded,
                ),
            ] {
                if m.item(Item::new(label).keys(keys).enabled(enabled)) {
                    self.fold(command);
                }
            }
            m.separator();
            m.submenu(tr!("Profile"), |m| self.profiles_menu(m));
            m.separator();
            m.submenu(tr!("Interface"), |m| self.look_menu(m));
            m.submenu(tr!("Editor theme"), |m| self.themes_menu(m));
        });
        // The side bars show and hide the panels: only the search box needs
        // these commands.
        m.only_listed(|m| {
            m.submenu(tr!("Panels"), |m| {
                for pane in Place::ALL.map(|p| self.layout.icons(p)).concat() {
                    let open = self.layout.is_open(pane);
                    let item = Item::new(pane.title())
                        .pic(Pic::Pane(pane))
                        .mark(theme::Mark::Check, open);
                    if m.item(item) {
                        self.layout.set_open(pane, !open);
                    }
                }
            });
        });
        m.submenu(tr!("Project"), |m| {
            let enabled = has_project && !self.compile.is_busy();
            if m.item(Item::new(tr!("Build")).keys(SC_BUILD).enabled(enabled)) {
                self.actions.push(Action::Build { run: false });
            }
            if m.item(
                Item::new(tr!("Build and run"))
                    .keys(SC_BUILD_RUN)
                    .enabled(enabled),
            ) {
                self.actions.push(Action::Build { run: true });
            }
            m.separator();
            if m.item(Item::new(tr!("Project settings…")).enabled(has_project)) {
                self.actions.push(Action::ProjectSettings);
            }
        });
        m.submenu(tr!("Tools"), |m| {
            let item = Item::new(tr!("Calculator"))
                .keys(SC_CALC)
                .hover(tr!("Conversions and operations in HEX, DEC, OCT and BIN"))
                .mark(theme::Mark::Check, self.calc.open);
            if m.item(item) {
                self.calc.toggle();
            }
        });
        m.submenu(tr!("Emulator"), |m| self.emulator_menu(m, has_text));
        m.submenu(tr!("Help"), |m| {
            let item = Item::new(tr!("Documentation")).keys(SC_HELP).hover(tr!(
                "In the editor, F1 opens the help for the word under the cursor"
            ));
            if m.item(item) {
                // Ctrl+click: in a new tab, as for a link.
                self.show_help_home(ctx.input(|i| i.modifiers.command));
            }
            m.separator();
            let item = Item::new(tr!("About Kernal Studio"))
                .hover(tr!("Version, licence and check for updates"));
            if m.item(item) {
                self.about.open();
            }
        });
    }

    pub(super) fn emulator_menu(&mut self, m: &mut Menu, has_text: bool) {
        let label = if self.emu.is_running() {
            tr!("Pause")
        } else {
            tr!("Run")
        };
        if m.item(Item::new(label).keys(SC_EMU_RUN)) {
            self.emu.toggle_run();
        }
        let item = Item::new(tr!("Stop"))
            .keys(SC_EMU_STOP)
            .enabled(!self.emu.is_idle())
            .hover(tr!("Stop the emulation and reset the machine"));
        if m.item(item) {
            self.emu.stop();
        }
        let item = Item::new(tr!("Step into")).keys(SC_EMU_STEP).hover(tr!(
            "One instruction (one line in BASIC), entering subroutines"
        ));
        if m.item(item) {
            self.step(StepKind::Into);
        }
        let item = Item::new(tr!("Step over"))
            .keys(SC_EMU_STEP_OVER)
            .hover(tr!(
                "One instruction (one line in BASIC), without entering subroutines"
            ));
        if m.item(item) {
            self.step(StepKind::Over);
        }
        let item = Item::new(tr!("Step out"))
            .keys(SC_EMU_STEP_OUT)
            .hover(tr!("Run until the subroutine returns (RTS, RETURN)"));
        if m.item(item) {
            self.step(StepKind::Out);
        }
        let item = Item::new(tr!("Run to cursor"))
            .keys(SC_EMU_RUN_TO_CURSOR)
            .enabled(has_text);
        if m.item(item) {
            self.run_to_cursor();
        }
        let item = Item::new(tr!("Set next statement"))
            .keys(SC_EMU_SET_NEXT)
            .enabled(has_text)
            .hover(tr!(
                "Sets the program counter to the cursor line, without executing code. \
                 Available when the program is paused."
            ));
        if m.item(item) {
            self.set_next_statement();
        }
        let item = Item::new(tr!("Toggle breakpoint"))
            .keys(SC_TOGGLE_BREAKPOINT)
            .enabled(has_text);
        if m.item(item)
            && let (Some(a), Some((line, _))) = (self.active_text(), self.cursor)
        {
            self.bps.toggle_line(&self.docs[a].path, line);
        }
        if m.item(Item::new(tr!("Delete all breakpoints")).enabled(!self.bps.is_empty())) {
            self.bps.clear();
        }
        if m.item(Item::new(tr!("Reset"))) {
            self.emu.send(Command::Reset);
        }
        let other = self.machine_video().other();
        let item = Item::new(tr!("Switch to {standard}", standard = other.name()))
            .hover(self.switch_video_hint());
        if m.item(item) {
            self.emu.send(Command::SetVideoStandard(other));
        }
        m.separator();
        if m.item(Item::new(tr!("Load a program…"))) {
            self.emu_actions.push(EmuAction::LoadProgram);
        }
        let has_drive = self.emu.has_drive();
        m.submenu_if(
            tr!("Drive 8"),
            has_drive,
            tr!(
                "1541 drive not available: its ROM is set in File ▸ Settings ▸ Emulator ▸ C64 \
                 ROMs."
            ),
            |m| {
                let on = self.emu.drive_on();
                // A 1551 is always on.
                if !self.emu.has_1551() {
                    let item = Item::new(tr!("Drive 8 switched on"))
                        .hover(tr!(
                            "The emulation is faster when the drive is off. Once switched on, \
                             the drive is ready after about two seconds."
                        ))
                        .mark(theme::Mark::Check, on);
                    if m.item(item) {
                        self.emu.send(Command::DrivePower(!on));
                    }
                    m.separator();
                }
                if m.item(Item::new(tr!("Insert a disk…"))) {
                    self.emu_actions.push(EmuAction::InsertDisk);
                }
                let has_disk = self.emu.has_disk();
                if m.item(Item::new(tr!("Eject the disk")).enabled(has_disk)) {
                    self.emu.send(Command::InsertDisk(None));
                }
                let item = Item::new(tr!("Save the disk as…"))
                    .enabled(has_disk)
                    .hover(tr!(
                        "The changes made by programs are kept only if the disk is saved"
                    ));
                if m.item(item) {
                    self.emu_actions.push(EmuAction::SaveDisk);
                }
                // The debugger of the drive: a 1541, switched on.
                if !self.emu.context().drive_1541 {
                    return;
                }
                m.separator();
                let paused = !self.emu.is_running() && !self.emu.is_idle();
                for (label, keys, kind, hover) in [
                    (
                        tr!("Step into (1541)"),
                        Some(SC_DRIVE_STEP),
                        StepKind::Into,
                        tr!("One instruction of the drive's processor, entering subroutines"),
                    ),
                    (
                        tr!("Step over (1541)"),
                        Some(SC_DRIVE_STEP_OVER),
                        StepKind::Over,
                        tr!(
                            "One instruction of the drive's processor, without entering \
                             subroutines"
                        ),
                    ),
                    (
                        tr!("Step out (1541)"),
                        None,
                        StepKind::Out,
                        tr!("Run until the drive's subroutine returns (RTS, RTI)"),
                    ),
                ] {
                    let mut item = Item::new(label).enabled(paused).hover(hover);
                    if let Some(keys) = keys {
                        item = item.keys(keys);
                    }
                    if m.item(item) {
                        self.drive_step(kind);
                    }
                }
            },
        );
        m.submenu(tr!("Datasette"), |m| {
            let tape = self.emu.datasette();
            if m.item(Item::new(tr!("Insert a tape…"))) {
                self.emu_actions.push(EmuAction::InsertTape);
            }
            if m.item(Item::new(tr!("Insert a blank tape"))) {
                self.emu.send(Command::InsertTape(Some((
                    c64_core::tape::Tape::default(),
                    tr!("blank tape").into(),
                    0,
                ))));
            }
            if m.item(Item::new(tr!("Take the tape out")).enabled(tape.has_tape)) {
                self.emu.send(Command::InsertTape(None));
            }
            m.separator();
            use crate::icons::Symbol;
            for (key, symbol, label, hover) in [
                (
                    TapeKey::Play,
                    Symbol::Play,
                    tr!("Press PLAY"),
                    tr!("The tape moves when the C64 starts the motor"),
                ),
                (
                    TapeKey::Record,
                    Symbol::Dot,
                    tr!("Press RECORD and PLAY"),
                    tr!("The recording overwrites the rest of the tape"),
                ),
                (
                    TapeKey::Stop,
                    Symbol::Stop,
                    tr!("Press STOP"),
                    tr!("All keys up"),
                ),
                (
                    TapeKey::Rewind,
                    Symbol::Rewind,
                    tr!("Rewind"),
                    tr!("Rewinds the tape while the C64 runs the motor"),
                ),
                (
                    TapeKey::FastForward,
                    Symbol::FastForward,
                    tr!("Fast forward"),
                    tr!("Winds the tape forward while the C64 runs the motor"),
                ),
            ] {
                let item = Item::new(label)
                    .pic(Pic::Symbol(symbol))
                    .enabled(tape.has_tape)
                    .hover(hover);
                if m.item(item) {
                    self.emu.send(Command::TapeKey(key));
                }
            }
            m.separator();
            let item = Item::new(tr!("Save the tape as…"))
                .enabled(tape.has_tape)
                .hover(tr!(
                    "The recordings made by programs are kept only if the tape is saved"
                ));
            if m.item(item) {
                self.emu_actions.push(EmuAction::SaveTape);
            }
        });
        // The cartridges are the C64's: a C16 or Plus/4 does not take them.
        if !self.emu.snapshot().machine.has_ted() {
            m.submenu(tr!("Cartridge"), |m| {
                let item = Item::new(tr!("Plug a cartridge in…"))
                    .hover(tr!("CRT file. The C64 restarts."));
                if m.item(item) {
                    self.emu_actions.push(EmuAction::InsertCartridge);
                }
                let item = Item::new(tr!("Take the cartridge out"))
                    .enabled(self.emu.has_cartridge())
                    .hover(tr!("The C64 restarts."));
                if m.item(item) {
                    self.emu.send(Command::InsertCartridge(None));
                }
                let item = Item::new(tr!("Freeze"))
                    .enabled(self.emu.can_freeze_cartridge())
                    .hover(tr!(
                        "Interrupts the program and opens the menu of the cartridge (freezers: \
                         Action Replay, Final Cartridge…)"
                    ));
                if m.item(item) {
                    self.emu.send(Command::FreezeCartridge);
                }
                let item = Item::new(tr!("Reset"))
                    .enabled(self.emu.can_freeze_cartridge())
                    .hover(tr!(
                        "Reset button of the cartridge: restarts the C64 without clearing its \
                         RAM nor the one of the cartridge"
                    ));
                if m.item(item) {
                    self.emu.send(Command::ResetCartridge);
                }
                let item = Item::new(tr!("Save the cartridge as…"))
                    .enabled(self.emu.cartridge_flash().is_some())
                    .hover(tr!(
                        "Saves the cartridge to a CRT file, including its flash memory \
                         (EasyFlash)"
                    ));
                if m.item(item) {
                    self.emu_actions.push(EmuAction::SaveCartridge);
                }
            });
        }
        let warp = self.emu.warp();
        let item = Item::new(tr!("Warp: maximum speed")).mark(theme::Mark::Check, warp);
        if m.item(item) {
            self.emu.set_warp(!warp);
        }
        m.separator();
        if self.emu.is_recording() {
            if m.item(Item::new(tr!("Stop the video recording"))) {
                self.emu.stop_recording();
            }
        } else {
            m.submenu(tr!("Record a video"), |m| {
                for (format, label) in self.emu.video_formats() {
                    if m.item(Item::new(label)) {
                        self.status = self.emu.start_recording(format).or(self.status.take());
                    }
                }
            });
        }
        m.separator();
        m.submenu(tr!("Snapshots"), |m| self.snapshots_menu(m));
        if m.item(Item::new(tr!("Reload the ROMs"))) {
            self.status = self.emu.reload_roms();
        }
        m.separator();
        let muted = self.emu.muted();
        let mut item = Item::new(tr!("Sound muted"))
            .enabled(self.emu.has_audio())
            .mark(theme::Mark::Check, muted);
        if let Some(e) = &self.emu.audio_error {
            item = item.disabled_hover(tr!("No sound: {error}", error = e));
        }
        if m.item(item)
            && let Err(e) = self.emu.set_muted(!muted)
        {
            self.error(e);
        }
        m.ui(|ui| {
            ui.horizontal(|ui| {
                // In line with the text of the menu items.
                ui.add_space(theme::MENU_GUTTER);
                ui.label(tr!("Volume"));
                let mut volume = self.emu.volume();
                let r = ui
                    .add_enabled(
                        self.emu.has_audio(),
                        egui::Slider::new(&mut volume, 0..=100).suffix(" %"),
                    )
                    .on_hover_text(tr!("Volume of the emulator and the music editor"));
                let r = match &self.emu.audio_error {
                    Some(e) => r.on_disabled_hover_text(tr!("No sound: {error}", error = e)),
                    None => r,
                };
                // Written to c64.toml once the slider is released.
                let release = r.drag_stopped() || (r.changed() && !r.dragged());
                if (r.changed() || release)
                    && let Err(e) = self.emu.set_volume(volume, release)
                {
                    self.error(e);
                }
            });
        });
        // A C16 or Plus/4 has neither a SID nor a VIC-II.
        if self.emu.snapshot().machine.has_ted() {
            return;
        }
        use c64_core::sid::SidModel;
        let mut model = self.emu.sid_model();
        m.heading(tr!("SID:"));
        for (value, label, hint) in [
            (
                SidModel::Mos6581,
                "6581",
                tr!("Original C64: non-linear filter, audible digitised samples"),
            ),
            (SidModel::Mos8580, "8580", tr!("C64C: more linear filter")),
        ] {
            let item = Item::new(label)
                .hover(hint)
                .mark(theme::Mark::Dot, model == value);
            if m.item(item) {
                model = value;
            }
        }
        if model != self.emu.sid_model() {
            self.choose_sid_model(model);
        }
        use c64_core::VicModel;
        let standard = self.machine_video();
        let mut vic = self.emu.vic_model();
        m.heading(tr!("VIC-II:"));
        for (value, hint) in [
            (VicModel::Old, tr!("Original C64")),
            (
                VicModel::New,
                tr!("C64C: grey dots when a color register is written"),
            ),
        ] {
            let item = Item::new(value.chip(standard))
                .hover(hint)
                .mark(theme::Mark::Dot, vic == value);
            if m.item(item) {
                vic = value;
            }
        }
        if vic != self.emu.vic_model()
            && let Err(e) = self.emu.set_vic_model(vic)
        {
            self.error(e);
        }
    }

    /// Layout profiles (View menu): choice of the shown one, reset.
    pub(super) fn profiles_menu(&mut self, m: &mut Menu) {
        let active = self.layout.active_index();
        for (i, p) in self.layout.profiles().to_vec().iter().enumerate() {
            if m.item(Item::new(p.name()).mark(theme::Mark::Dot, i == active)) {
                self.layout.set_active(i);
            }
        }
        m.separator();
        let item = Item::new(tr!("Reset this profile"))
            .pic(Pic::Symbol(crate::icons::Symbol::Undo))
            .hover(tr!("Default panels and placements"));
        if m.item(item) {
            self.layout.reset_active();
        }
    }
}

/// Rename and delete (files and folders of the project, not the root).
pub(super) fn edit_entry_menu(ui: &mut Ui, path: &Path, actions: &mut Vec<Action>) {
    if ui.button(tr!("Rename…")).clicked() {
        actions.push(Action::RenameDialog(path.to_path_buf()));
    }
    if ui.button(tr!("Delete…")).clicked() {
        actions.push(Action::DeleteDialog(path.to_path_buf()));
    }
}

/// Content of the "New file" submenus: a command for each kind of file, created
/// in `dir`. `keys`: the shortcut, which creates at the root, is shown.
pub(super) fn new_file_menu(m: &mut Menu, dir: &Path, keys: bool, actions: &mut Vec<Action>) {
    for kind in FileKind::ALL {
        if m.item(Item::new(kind.title()).pic(Pic::Symbol(kind.symbol()))) {
            actions.push(Action::NewFileDialog {
                dir: dir.to_path_buf(),
                kind,
            });
        }
    }
    m.separator();
    let mut other = Item::new(tr!("Other file…")).pic(Pic::Symbol(crate::icons::Symbol::File));
    if keys {
        other = other.keys(SC_NEW_FILE);
    }
    if m.item(other) {
        actions.push(Action::NewEntryDialog {
            dir: dir.to_path_buf(),
            is_dir: false,
        });
    }
}

pub(super) fn entry_menu(ui: &mut Ui, dir: &Path, actions: &mut Vec<Action>) {
    theme::menu_button(ui, tr!("New file"), |ui| {
        new_file_menu(&mut Menu::draw(ui), dir, false, actions)
    });
    if ui.button(tr!("New folder…")).clicked() {
        actions.push(Action::NewEntryDialog {
            dir: dir.to_path_buf(),
            is_dir: true,
        });
    }
}
