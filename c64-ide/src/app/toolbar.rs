//! Toolbar.

use super::*;

impl IdeApp {
    /// Toolbar: icon buttons in groups (files, build, machine, stepping;
    /// settings and help on the right); the name of each action is in its
    /// tooltip. Buttons that do not apply in the context are hidden.
    pub(super) fn toolbar(&mut self, ui: &mut Ui) {
        use crate::icons::{Icon, button, toggle};
        let ctx = ui.ctx().clone();
        let hint = |text: &str, sc: &egui::KeyboardShortcut| {
            format!("{text} ({})", crate::menu::shortcut_text(&ctx, sc))
        };
        let group_gap = |ui: &mut Ui| {
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);
        };
        // Width of the right group (profiles), measured on the
        // previous frame: the left group gets the rest and wraps onto several
        // rows rather than running under the right group.
        let right_id = ui.scope_id().with("toolbar_right_width");
        let right_w: f32 = ui.data(|d| d.get_temp(right_id)).unwrap_or(0.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let left_w = (ui.available_width() - right_w - 12.0).max(crate::icons::BUTTON_SIZE);
            ui.allocate_ui_with_layout(
                egui::vec2(left_w, crate::icons::BUTTON_SIZE),
                Layout::left_to_right(Align::Center).with_main_wrap(true),
                |ui| {
            // Groups chosen in the settings; a separator between two groups
            // shown.
            let shown = |g: ToolbarGroup| !self.toolbar_hidden.contains(&g);
            let (files, build, emulation, video, drive, datasette, cartridge, stepping) = (
                shown(ToolbarGroup::Files),
                shown(ToolbarGroup::Build),
                shown(ToolbarGroup::Emulation),
                shown(ToolbarGroup::Video),
                shown(ToolbarGroup::Drive),
                shown(ToolbarGroup::Datasette),
                shown(ToolbarGroup::Cartridge),
                shown(ToolbarGroup::Stepping),
            );
            let mut drawn = false;
            let mut begin = |ui: &mut Ui| {
                if drawn {
                    group_gap(ui);
                }
                drawn = true;
            };
            let idle = self.emu.is_idle();

            // Files.
            if files {
            begin(ui);
            let tip = hint(tr!("Open project…"), &SC_OPEN_PROJECT);
            if button(ui, Icon::OpenProject, true, &tip).clicked() {
                self.actions.push(Action::OpenProjectDialog);
            }
            if let Some(p) = &self.project {
                let tip = hint(tr!("New file…"), &SC_NEW_FILE);
                if button(ui, Icon::NewFile, true, &tip).clicked() {
                    self.actions.push(Action::NewEntryDialog {
                        dir: p.root.clone(),
                        is_dir: false,
                    });
                }
            }
            if let Some(a) = self.active() {
                let dirty = self.docs[a].is_dirty();
                let tip = hint(tr!("Save"), &SC_SAVE);
                if button(ui, Icon::Save, dirty, &tip).clicked() {
                    self.actions.push(Action::Save(a));
                }
                let any_dirty = self.docs.iter().any(|d| d.is_dirty());
                let tip = hint(tr!("Save all"), &SC_SAVE_ALL);
                if button(ui, Icon::SaveAll, any_dirty, &tip).clicked() {
                    self.actions.push(Action::SaveAll);
                }
            }
            }

            // Build.
            if self.project.is_some() && build {
                begin(ui);
                let can_build = !self.compile.is_busy();
                let tip = hint(tr!("Build the main file"), &SC_BUILD);
                if button(ui, Icon::Build, can_build, &tip).clicked() {
                    self.actions.push(Action::Build { run: false });
                }
                let tip = hint(tr!("Build, then run the program"), &SC_BUILD_RUN);
                if button(ui, Icon::BuildRun, can_build, &tip).clicked() {
                    self.actions.push(Action::Build { run: true });
                }
                if self.compile.is_busy() {
                    ui.add_sized([20.0, 28.0], egui::Spinner::new())
                        .on_hover_text(tr!("Building…"));
                }
            }

            // Machine: run / pause, stop next to it (only when the emulation
            // runs or is paused), restart.
            if emulation {
            begin(ui);
            let (icon, text) = if self.emu.is_running() {
                (Icon::Pause, tr!("Pause the emulation"))
            } else if idle {
                (Icon::Continue, tr!("Start the emulation"))
            } else {
                (Icon::Continue, tr!("Resume the emulation"))
            };
            if button(ui, icon, true, &hint(text, &SC_EMU_RUN)).clicked() {
                self.emu.toggle_run();
            }
            if !idle {
                let tip = hint(
                    tr!("Stop the emulation and reset the machine"),
                    &SC_EMU_STOP,
                );
                if button(ui, Icon::Stop, true, &tip).clicked() {
                    self.emu.stop();
                }
            }
            let tip = tr!("Restart the C64");
            if button(ui, Icon::Restart, true, tip).clicked() {
                self.emu.restart();
            }
            }

            // Video standard: the button names the current one and switches
            // to the other.
            if video {
                begin(ui);
                let current = self.machine_video();
                let label = RichText::new(current.name()).strong();
                let size = egui::vec2(0.0, crate::icons::BUTTON_SIZE);
                if ui
                    .add(egui::Button::new(label).min_size(size))
                    .on_hover_text(self.switch_video_hint())
                    .clicked()
                {
                    self.emu.send(Command::SetVideoStandard(current.other()));
                }
            }

            // Drive 8, if its ROM is set: its own group, floppy disk icons.
            if self.emu.has_drive() && drive {
                begin(ui);
                let on = self.emu.drive_on();
                let tip = if self.emu.has_1551() {
                    tr!("Drive 8: the 1551 is always switched on")
                } else if on {
                    tr!("Drive 8 switched on: click to switch it off (faster emulation)")
                } else {
                    tr!("Drive 8 switched off: click to switch it on")
                };
                let drive = self.emu.drive_view().filter(|_| on);
                let r = toggle(ui, Icon::DiskPower, true, on, tip);
                // The red LED of the 1541 and its motor.
                if drive.is_some_and(|d| d.led) {
                    activity_dot(ui, &r, LED_RED);
                } else if drive.is_some_and(|d| d.motor) {
                    activity_dot(ui, &r, crate::theme::success_color());
                }
                if r.clicked() {
                    self.emu.send(Command::DrivePower(!on));
                }
                let tip = tr!("Drive 8: insert a disk (D64, G64)…");
                if button(ui, Icon::DiskInsert, true, tip).clicked() {
                    self.emu_actions.push(EmuAction::InsertDisk);
                }
                // Peripheral buttons that cannot act are hidden, not greyed.
                if self.emu.has_disk() {
                    let tip = tr!("Drive 8: eject the disk");
                    if button(ui, Icon::DiskEject, true, tip).clicked() {
                        self.emu.send(Command::InsertDisk(None));
                    }
                    let tip = tr!("Drive 8: save the disk as a D64 or G64 file…");
                    let r = button(ui, Icon::DiskSave, true, tip);
                    if drive.is_some_and(|d| d.modified) {
                        activity_dot(ui, &r, ui.visuals().warn_fg_color);
                    }
                    if r.clicked() {
                        self.emu_actions.push(EmuAction::SaveDisk);
                    }
                }
                self.emu.drive_dropdown(ui);
            }

            // Datasette: its own group, cassette icons.
            if datasette {
            begin(ui);
            let tape = self.emu.datasette();
            let tip = tr!("Datasette: insert a tape (TAP or T64)…");
            if button(ui, Icon::TapeInsert, true, tip).clicked() {
                self.emu_actions.push(EmuAction::InsertTape);
            }
            let keys = [
                (
                    Icon::TapePlay,
                    TapeKey::Play,
                    tape.playing && !tape.recording,
                    tr!("Datasette: press PLAY (the tape moves when the C64 starts the motor)"),
                ),
                (
                    Icon::TapeRecord,
                    TapeKey::Record,
                    tape.recording,
                    tr!(
                        "Datasette: press RECORD and PLAY (the recording overwrites the rest \
                         of the tape)"),
                ),
                (
                    Icon::TapeStop,
                    TapeKey::Stop,
                    false,
                    tr!("Datasette: press STOP"),
                ),
                (
                    Icon::TapeRewind,
                    TapeKey::Rewind,
                    tape.winding == Some(Wind::Back),
                    tr!(
                        "Datasette: press REWIND (the tape moves while the C64 runs the \
                         motor)"),
                ),
                (
                    Icon::TapeForward,
                    TapeKey::FastForward,
                    tape.winding == Some(Wind::Forward),
                    tr!(
                        "Datasette: press FAST FORWARD (the tape moves while the C64 runs the \
                         motor)"),
                ),
            ];
            // Without a tape, the keys are hidden.
            for (icon, key, down, tip) in keys.into_iter().filter(|_| tape.has_tape) {
                let r = toggle(ui, icon, true, down, tip);
                // The tape moves: the C64 runs the motor.
                if down && tape.motor {
                    activity_dot(ui, &r, crate::theme::success_color());
                }
                if r.clicked() {
                    self.emu.send(Command::TapeKey(key));
                }
            }
            self.emu.tape_dropdown(ui);
            }

            // Cartridge: one button, which plugs a cartridge in, or takes out
            // the one plugged in (shown pressed).
            if cartridge && !self.emu.snapshot().machine.has_ted() {
                begin(ui);
                match self.emu.cartridge_name() {
                    None => {
                        let tip = tr!(
                            "Cartridge: plug a cartridge in (CRT). The C64 restarts.");
                        if button(ui, Icon::CartridgeInsert, true, tip).clicked() {
                            self.emu_actions.push(EmuAction::InsertCartridge);
                        }
                    }
                    Some(name) => {
                        let mut tip = tr!(
                            "Cartridge {name} plugged in: click to take it out. The C64 \
                             restarts.",
                            name = name
                        );
                        if let Some(details) = self.emu.cartridge_details() {
                            tip = format!("{details}\n{tip}");
                        }
                        if toggle(ui, Icon::CartridgeRemove, true, true, &tip).clicked() {
                            self.emu.send(Command::InsertCartridge(None));
                        }
                        // Shown only for the boards that can do it.
                        if self.emu.can_freeze_cartridge() {
                            let tip = tr!("Cartridge: press the freeze button");
                            if button(ui, Icon::CartridgeFreeze, true, tip).clicked() {
                                self.emu.send(Command::FreezeCartridge);
                            }
                            let tip = tr!("Cartridge: press the reset button");
                            if button(ui, Icon::CartridgeReset, true, tip).clicked() {
                                self.emu.send(Command::ResetCartridge);
                            }
                        }
                        if let Some(modified) = self.emu.cartridge_flash() {
                            let tip = tr!(
                                "Cartridge: save as a CRT file, including the flash memory…");
                            let r = button(ui, Icon::CartridgeSave, true, tip);
                            if modified {
                                activity_dot(ui, &r, ui.visuals().warn_fg_color);
                            }
                            if r.clicked() {
                                self.emu_actions.push(EmuAction::SaveCartridge);
                            }
                        }
                    }
                }
            }

            // Stepping: only during an emulation session.
            if !idle && stepping {
                begin(ui);
                let paused = !self.emu.is_running();
                let basic = self.bps.is_basic();
                let tip = hint(
                    if basic {
                        tr!(
                            "Step over: one BASIC line, without entering subroutines (GOSUB)")
                    } else {
                        tr!(
                            "Step over: one instruction, without entering subroutines (JSR)")
                    },
                    &SC_EMU_STEP_OVER,
                );
                if button(ui, Icon::StepOver, paused, &tip).clicked() {
                    self.step(StepKind::Over);
                }
                let tip = hint(
                    if basic {
                        tr!("Step into: one BASIC line, entering subroutines (GOSUB)")
                    } else {
                        tr!("Step into: one instruction, entering subroutines (JSR)")
                    },
                    &SC_EMU_STEP,
                );
                if button(ui, Icon::StepInto, paused, &tip).clicked() {
                    self.step(StepKind::Into);
                }
                let tip = hint(
                    tr!("Step out: run until the subroutine returns"),
                    &SC_EMU_STEP_OUT,
                );
                if button(ui, Icon::StepOut, paused, &tip).clicked() {
                    self.step(StepKind::Out);
                }
                if self.active_text().is_some() {
                    let tip = hint(
                        tr!("Run to the cursor line"),
                        &SC_EMU_RUN_TO_CURSOR,
                    );
                    if button(ui, Icon::RunToCursor, true, &tip).clicked() {
                        self.run_to_cursor();
                    }
                }
            }

                },
            );

            let right = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // Right to left: walk the profiles backwards.
                let active = self.layout.active_index();
                for (i, p) in self.layout.profiles().to_vec().iter().enumerate().rev() {
                    let mut hint =
                        String::from(tr!("Layout profile: open panels and their positions."));
                    if p.is_debug() {
                        hint.push(' ');
                        hint.push_str(tr!(
                            "Selected automatically when a program is run or debugged."
                        ));
                    }
                    let label = p.name();
                    if ui
                        .add(
                            egui::Button::selectable(i == active, label)
                                .min_size(egui::vec2(0.0, crate::icons::BUTTON_SIZE)),
                        )
                        .on_hover_text(hint)
                        .clicked()
                    {
                        self.layout.set_active(i);
                    }
                }
            });
            let w = right.response.rect.width();
            if (w - right_w).abs() > 0.5 {
                ui.data_mut(|d| d.insert_temp(right_id, w));
                ui.ctx().request_repaint();
            }
        });
    }
}

/// Small dot in the top right corner of a toolbar button: something is
/// active (drive LED, motor) or waits (unsaved changes).
pub(super) fn activity_dot(ui: &Ui, r: &egui::Response, color: egui::Color32) {
    let center = r.rect.right_top() + egui::vec2(-5.0, 5.0);
    ui.painter()
        .circle_filled(center, 3.5, ui.visuals().panel_fill);
    ui.painter().circle_filled(center, 2.5, color);
}
