//! Panels, docked or in windows, and status bar.

use super::*;

impl IdeApp {
    /// Panels docked at a placement: stacked top to bottom on the sides, side
    /// by side at the bottom; the split between two panels moves with the
    /// mouse.
    pub(super) fn dock(&mut self, ui: &mut Ui, place: Place, now: f64) {
        let panes = self.layout.docked(place);
        let n = panes.len();
        let across = place == Place::Bottom;
        for (i, &pane) in panes.iter().enumerate() {
            if i + 1 < n {
                // Minimum room kept for each of the following panels.
                let rest = (n - 1 - i) as f32 * if across { 160.0 } else { 80.0 };
                let avail = if across {
                    ui.available_width()
                } else {
                    ui.available_height()
                };
                let min = if across { 120.0 } else { 60.0 };
                let max = (avail - rest).max(min);
                // The screen keeps its proportions (plus its two rows of
                // controls); the others share the room.
                let default = if pane == Pane::Screen && !across {
                    let t = self.emu.snapshot().timing;
                    let width = t.frame_width as f32 * t.pixel_aspect();
                    ui.available_width() * t.frame_height as f32 / width + 80.0
                } else {
                    avail / (n - i) as f32
                };
                let id = ("dock", self.layout.profile().id, pane.key());
                let (panel, margin) = if across {
                    (egui::Panel::left(id), egui::Margin::symmetric(4, 0))
                } else {
                    (egui::Panel::top(id), egui::Margin::symmetric(0, 4))
                };
                panel
                    .resizable(true)
                    .frame(egui::Frame::NONE.inner_margin(margin))
                    .default_size(default.min(max))
                    .size_range(min..=max)
                    .show(ui, |ui| self.pane(ui, pane, now));
            } else {
                egui::CentralPanel::no_frame().show(ui, |ui| {
                    ui.add_space(4.0);
                    self.pane(ui, pane, now);
                });
            }
        }
    }

    /// A docked panel: header, then its content.
    pub(super) fn pane(&mut self, ui: &mut Ui, pane: Pane, now: f64) {
        layout::pane_header(ui, &mut self.layout, pane);
        self.pane_body(ui, pane, now);
    }

    /// Panels taken out into windows, centered when opened. Each profile keeps
    /// the position and size of its open windows.
    pub(super) fn pane_windows(&mut self, ctx: &egui::Context, now: f64) {
        let profile = self.layout.egui_id("windows");
        let windows = self.layout.windows();
        // At startup or after a change of profile, the windows come back
        // where they were.
        let restored = self.shown_windows.0 != Some(profile);
        let before = std::mem::replace(&mut self.shown_windows, (Some(profile), windows.clone()));
        for pane in windows {
            let mut open = true;
            let mut dock = false;
            let id = self.layout.egui_id(("window", pane.key()));
            let place = self.layout.place_of(pane);
            let opening = !restored && !before.1.contains(&pane);
            let title = (
                crate::icons::pane_image(ctx, pane),
                pane.title(),
                layout::title_button_room(ctx),
            );
            let shown = crate::centering::window(ctx, id, opening, egui::Window::new(title))
                .open(&mut open)
                .resizable(true)
                .default_size(pane.window_size())
                .show(ctx, |ui| self.pane_body(ui, pane, now));
            if let Some(shown) = shown.filter(|_| open) {
                let r = layout::title_button(ctx, &shown.response, crate::icons::Symbol::Pin)
                    .on_hover_text(tr!(
                        "Dock this panel ({place}); right-click: other placement",
                        place = place.label().to_lowercase()
                    ));
                dock = r.clicked();
                theme::context_menu(&r, |ui| layout::move_menu(ui, &mut self.layout, pane));
            }
            if !open {
                self.layout.set_open(pane, false);
            }
            if dock {
                self.layout.set_floating(pane, false);
            }
        }
    }

    /// Content of a panel, docked or in a window.
    pub(super) fn pane_body(&mut self, ui: &mut Ui, pane: Pane, now: f64) {
        let scroll = |ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)| {
            egui::ScrollArea::vertical()
                .id_salt(("pane-scroll", pane.key()))
                .auto_shrink(false)
                .show(ui, |ui| add(ui));
        };
        match pane {
            Pane::Cpu => scroll(ui, &mut |ui| {
                if let Some(message) = self.emu.cpu_section(ui) {
                    self.status = Some(message);
                }
            }),
            Pane::Port => scroll(ui, &mut |ui| self.emu.port_section(ui)),
            Pane::Disasm => {
                let effective = self.bps.effective();
                scroll(ui, &mut |ui| {
                    self.emu
                        .disasm_section(ui, &effective, &mut self.emu_actions)
                });
            }
            Pane::Stack => scroll(ui, &mut |ui| self.emu.stack_section(ui)),
            Pane::DriveCpu => scroll(ui, &mut |ui| self.emu.drive_cpu_panel(ui)),
            Pane::DriveDisasm => {
                let drive = self.bps.drive_addresses();
                scroll(ui, &mut |ui| {
                    self.emu
                        .drive_disasm_panel(ui, &drive, &mut self.emu_actions)
                });
            }
            Pane::DriveMemory => {
                if let Some(message) = self.emu.drive_memory_panel(ui) {
                    self.status = Some(message);
                }
            }
            Pane::History => self.history_section(ui),
            Pane::Keyboard => self.emu.keyboard_panel(ui),
            Pane::Snapshots => {
                let dir = self
                    .project
                    .as_ref()
                    .map(|p| crate::snapshots_ui::folder(&p.root));
                match self.snapshots.show(ui, dir, !self.emu.is_idle()) {
                    Some(crate::snapshots_ui::Request::Take(path)) => {
                        self.emu.send(Command::SaveNamedState(path));
                    }
                    Some(crate::snapshots_ui::Request::Restore(path)) => {
                        if let Some(msg) = self.emu.load_state_file(&path) {
                            self.status = Some(msg);
                        }
                    }
                    None => {}
                }
            }
            Pane::Breakpoints => scroll(ui, &mut |ui| self.breakpoints_section(ui)),
            Pane::Watches => scroll(ui, &mut |ui| self.watches_section(ui)),
            Pane::Files => self.project_panel(ui),
            Pane::Git => {
                let unsaved = self.docs.iter().any(Document::is_dirty);
                self.git.ui(ui, unsaved, &mut self.git_events);
            }
            Pane::Compiler => {
                let root = self.project.as_ref().map(|p| p.root.clone());
                if let Some((file, line, col)) = self.compile.ui(ui, root.as_deref()) {
                    self.actions.push(Action::GotoLine(file, line, col));
                }
            }
            Pane::Memory => {
                let watched: Vec<(u16, u16, AccessKind)> = self
                    .bps
                    .memory_list()
                    .iter()
                    .map(|m| (m.start, m.end, m.kind))
                    .collect();
                if let Some(msg) = self.emu.memory_panel(
                    ui,
                    now,
                    self.help.memory(),
                    &watched,
                    &mut self.emu_actions,
                ) {
                    self.status = Some(msg);
                }
            }
            Pane::Screen => {
                if let Some(msg) = self.emu.screen_panel(ui) {
                    self.status = Some(msg);
                }
            }
            Pane::Sid => scroll(ui, &mut |ui| self.emu.sid_panel(ui)),
            Pane::Ted => scroll(ui, &mut |ui| self.emu.ted_panel(ui)),
            Pane::Screen80 => self.emu.vdc_panel(ui),
            Pane::Vic => {
                let mut clicked = false;
                scroll(ui, &mut |ui| clicked = self.emu.vic_panel(ui));
                if clicked {
                    self.layout.set_open(Pane::Memory, true);
                }
            }
            Pane::Joystick => {
                let mut msg = None;
                scroll(ui, &mut |ui| msg = self.emu.joystick_panel(ui));
                if msg.is_some() {
                    self.status = msg;
                }
            }
        }
    }

    pub(super) fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if let Some(p) = &self.project {
                ui.label(RichText::new(&p.config.name).strong());
            }
            if let Some(doc) = self.active().and_then(|a| self.docs.get(a)) {
                ui.separator();
                if let Some(help) = &doc.help {
                    ui.label(help.manual_title(&self.help));
                } else {
                    let rel = self
                        .project
                        .as_ref()
                        .map_or(doc.path.as_path(), |p| p.relative(&doc.path));
                    ui.label(rel.display().to_string());
                }
                ui.separator();
                ui.label(doc.label());
                if let Some((line, col)) = self.cursor {
                    ui.separator();
                    ui.label(tr!("Ln {line}, Col {col}", line = line, col = col));
                }
            }
            // At the right end: the standard of the emulated C64 (marked when
            // it is not the project's), then the last message.
            let machine = self.machine_video();
            let project = self.project_video();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let snap = self.emu.snapshot();
                let slot = snap.slot;
                let tip = match snap.slots[usize::from(slot)] {
                    Some(info) => tr!(
                        "Quick slot: saved {age}, cycle {cycles}. Shift+F12: save. F12: \
                         restore. Ctrl+Shift+0…9: select a slot.",
                        age = crate::rewind::age(info.taken),
                        cycles = info.cycles
                    ),
                    None => tr!(
                        "Quick slot: empty. Shift+F12: save. F12: restore. Ctrl+Shift+0…9: \
                         select a slot."
                    )
                    .to_owned(),
                };
                ui.label(tr!("Slot {slot}", slot = slot)).on_hover_text(tip);
                ui.separator();
                if machine == project {
                    ui.label(machine.name())
                        .on_hover_text(tr!("Video standard of the emulated C64"));
                } else {
                    ui.label(RichText::new(machine.name()).color(ui.visuals().warn_fg_color))
                        .on_hover_text(tr!(
                            "Emulated standard: {machine}. Standard of the project: \
                             {project}.",
                            machine = machine.name(),
                            project = project.name()
                        ));
                }
                // The computer, only once a project chooses another one
                // than the C64 or the machine is not the project's.
                let computer = self.emu.snapshot().machine;
                let wanted = self.project_machine();
                if computer != c64_core::Machine::C64 || wanted != computer {
                    ui.separator();
                    if computer == wanted {
                        ui.label(computer.name())
                            .on_hover_text(tr!("Computer emulated"));
                    } else {
                        ui.label(RichText::new(computer.name()).color(ui.visuals().warn_fg_color))
                            .on_hover_text(tr!(
                                "Emulated machine: {machine}. Machine of the project: \
                                 {project}.",
                                machine = computer.name(),
                                project = wanted.name()
                            ));
                    }
                }
                if let Some((msg, is_error)) = &self.status {
                    ui.separator();
                    let color = if *is_error {
                        ui.visuals().error_fg_color
                    } else {
                        ui.visuals().weak_text_color()
                    };
                    ui.label(RichText::new(msg).color(color));
                }
            });
        });
    }

    /// Closing the C64 screen (panel or window) stops the emulation. Switching
    /// display profile does not count as closing.
    pub(super) fn stop_if_screen_closed(&mut self) {
        let seen = (self.layout.profile().id, self.layout.is_open(Pane::Screen));
        if let Some((profile, true)) = self.screen_seen
            && profile == seen.0
            && !seen.1
            && !self.emu.is_idle()
        {
            self.emu.stop();
        }
        self.screen_seen = Some(seen);
    }
}
