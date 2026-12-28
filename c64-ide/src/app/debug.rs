//! Breakpoints, steps, watches and execution history.

use super::*;

/// Language of a condition.
#[derive(Clone, Copy)]
pub(super) enum ConditionLanguage<'a> {
    /// Registers, memory and symbols.
    Machine(&'a c64_debug::SymbolTable),
    /// Variables of the program.
    Basic,
}

impl IdeApp {
    /// Sends the breakpoints to the emulator if they changed, and saves them
    /// with the project.
    pub(super) fn sync_breakpoints(&mut self) {
        if self.bps.take_dirty() {
            self.emu.send(Command::SetBreakpoints(
                self.bps.break_map(self.emu.symbols()),
            ));
            self.emu
                .send(Command::SetBasicBreakpoints(self.bps.basic_break_map()));
            self.emu.send(Command::SetDriveBreakpoints(
                self.bps.drive_break_map(self.emu.symbols()),
            ));
            self.emu.send(Command::SetMemoryBreakpoints(
                self.bps.memory_breaks(self.emu.symbols()),
            ));
        }
        if self.bps.take_unsaved() || std::mem::take(&mut self.watches_unsaved) {
            self.save_debug_state();
        }
    }

    /// The emulator crashed: says so until a new machine is started.
    pub(super) fn crash_bar(&mut self, ui: &mut Ui) {
        let mut start = false;
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                ui.visuals().error_fg_color,
                tr!("The emulator stopped because of an internal error."),
            );
            if ui
                .button(tr!("Start a new machine"))
                .on_hover_text(tr!(
                    "Same settings and breakpoints. The program in memory, the disk, the tape \
                     and the cartridge are lost."
                ))
                .clicked()
            {
                start = true;
            }
            crate::about_ui::copy_crash_report(ui);
        });
        if start {
            self.restart_crashed_emulator(ui.ctx());
        }
    }

    /// Replaces the machine of a crashed emulator with a new one, stopped,
    /// with the same settings and breakpoints.
    pub(super) fn restart_crashed_emulator(&mut self, ctx: &egui::Context) {
        let old = self.emu.snapshot();
        let (standard, warp) = (old.timing.standard, old.warp);
        let drive_on = old.drive_on && !old.drive_1551;
        self.emu.start_again(ctx);
        self.apply_video();
        // What the menus change without touching the project.
        self.emu.send(Command::SetVideoStandard(standard));
        self.emu.set_warp(warp);
        if drive_on {
            self.emu.send(Command::DrivePower(true));
        }
        self.bps.mark_dirty();
        self.sync_breakpoints();
        self.last_stop_id = self.emu.snapshot().stop_id;
        self.info(tr!("New machine ready."));
    }

    /// Saves breakpoints and watched variables in the project.
    pub(super) fn save_debug_state(&mut self) {
        let Some(p) = &self.project else { return };
        let saved = SavedDebug {
            breakpoints: self.bps.to_saved(&p.root),
            watches: self.watches.clone(),
        };
        if let Err(e) = saved.save(&p.root) {
            self.error(tr!("Cannot save the breakpoints: {error}", error = e));
        }
    }

    /// Step: by line in a BASIC program, by instruction otherwise.
    pub(super) fn step(&mut self, step: StepKind) {
        if !self.bps.is_basic() {
            self.emu.send(match step {
                StepKind::Into => Command::Step,
                StepKind::Over => Command::StepOver,
                StepKind::Out => Command::StepOut,
            });
        } else if self.basic_is_started() {
            self.emu.send(Command::BasicStep(step));
        }
    }

    /// Is there a BASIC program to step through? Says so if not.
    pub(super) fn basic_is_started(&mut self) -> bool {
        let started = !self.emu.is_idle();
        if !started {
            self.info(tr!("Run the BASIC program first (Build and run)."));
        }
        started
    }

    /// Runs to the cursor line (addresses from the last build).
    pub(super) fn run_to_cursor(&mut self) {
        let (Some(a), Some((line, _))) = (self.active_text(), self.cursor) else {
            return;
        };
        let addrs = self.bps.addresses_for_line(&self.docs[a].path, line);
        if addrs.is_empty() {
            self.error(tr!(
                "No code at line {line} according to the last build.",
                line = line
            ));
        } else if !self.bps.is_basic() {
            self.emu.send(Command::RunTo(addrs.into_iter().collect()));
        } else if self.basic_is_started() {
            self.emu
                .send(Command::RunToBasic(addrs.into_iter().collect()));
        }
    }

    /// PC takes the address of the cursor line, nothing is run (decision
    /// 0029).
    pub(super) fn set_next_statement(&mut self) {
        let (Some(a), Some((line, _))) = (self.active_text(), self.cursor) else {
            return;
        };
        let snap = self.emu.snapshot();
        if snap.running || snap.idle {
            self.error(tr!("Pause the program to set the next statement."));
            return;
        }
        if self.bps.is_basic() {
            self.error(tr!(
                "Set next statement is not available for BASIC programs."
            ));
            return;
        }
        let addrs = self.bps.addresses_for_line(&self.docs[a].path, line);
        match addrs.iter().min() {
            Some(&addr) => {
                self.emu
                    .send(Command::SetRegister(crate::emulator::Register::Pc, addr));
                self.info(tr!("Next statement: {addr}", addr = format!("${addr:04X}")));
            }
            None => self.error(tr!(
                "No code at line {line} according to the last build.",
                line = line
            )),
        }
    }

    /// When the emulator stops (breakpoint, step), the editor shows the source
    /// line of the next instruction.
    /// One step of the 1541's processor; its panels open.
    pub(super) fn drive_step(&mut self, kind: StepKind) {
        if !self.emu.context().drive_1541 || self.emu.is_running() || self.emu.is_idle() {
            return;
        }
        self.layout.set_open(Pane::DriveDisasm, true);
        self.emu.send(Command::DriveStep(kind));
    }

    pub(super) fn follow_execution(&mut self) {
        let snap = self.emu.snapshot();
        // Emulation stopped (not only paused): back to editing.
        if snap.idle != self.last_idle {
            self.last_idle = snap.idle;
            if snap.idle {
                self.layout.activate_edit_profile();
                self.last_stop_id = snap.stop_id;
                return;
            }
        }
        if snap.stop_id == self.last_stop_id {
            return;
        }
        self.last_stop_id = snap.stop_id;
        if snap.running {
            return;
        }
        // Stop (breakpoint, step, pause): "on run" profile.
        self.layout.activate_run_profile();
        // Stopped on the 1541: its panels, and its line if the build has it.
        let line = match snap.drive_stop {
            Some(pc) => {
                self.layout.set_open(Pane::DriveDisasm, true);
                self.bps.location_of(pc)
            }
            None => self.bps.execution_line(snap),
        };
        if let Some((file, line)) = line
            && file.is_file()
        {
            self.actions.push(Action::GotoLine(file, line, 1));
        }
    }

    /// List of breakpoints.
    pub(super) fn breakpoints_section(&mut self, ui: &mut Ui) {
        let root = self.project.as_ref().map(|p| p.root.clone());
        let lines = self.bps.line_list();
        let addrs = self.bps.address_list();
        let memory = self.bps.memory_list().to_vec();
        let drive = self.bps.drive_list();
        let source = self.bps.source_breaks();
        let symbols = self.emu.symbols().clone();
        let hits = self.emu.snapshot().hits.clone();
        let count = |key: HitKey| hits.get(&key).copied().unwrap_or(0);
        let basic = self.bps.is_basic();

        // A memory breakpoint typed by hand.
        ui.horizontal_wrapped(|ui| {
            let edit = ui
                .add(
                    egui::TextEdit::singleline(&mut self.memory_break_text)
                        .desired_width(130.0)
                        .hint_text(tr!("$D020, $0400-$07E7"))
                        .font(egui::TextStyle::Monospace),
                )
                .on_hover_text(tr!(
                    "Memory breakpoint: address or range (start-end) in hexadecimal ($D020) \
                     or decimal (#53280), or label (table+8). In the memory view: right-click \
                     a byte, Shift+click to select a range."
                ));
            egui::ComboBox::from_id_salt("memory-break-kind")
                .selected_text(access_label(self.memory_break_kind))
                .show_ui(ui, |ui| {
                    for kind in [AccessKind::Write, AccessKind::Read, AccessKind::Both] {
                        ui.selectable_value(&mut self.memory_break_kind, kind, access_label(kind));
                    }
                });
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let add = ui
                .add_enabled(
                    !self.memory_break_text.trim().is_empty(),
                    egui::Button::new(tr!("Add")),
                )
                .clicked();
            if (add || enter) && !self.memory_break_text.trim().is_empty() {
                match crate::breakpoints::parse_range(&self.memory_break_text, &symbols) {
                    Some((start, end)) => {
                        self.bps.set_memory(start, end, self.memory_break_kind);
                        self.memory_break_text.clear();
                    }
                    None => {
                        let text = self.memory_break_text.trim().to_owned();
                        self.error(tr!("Unknown address: {text}", text = text));
                    }
                }
            }
            if !hits.is_empty()
                && ui
                    .button(tr!("Reset the counters"))
                    .on_hover_text(tr!(
                        "Resets the hit counters of the breakpoints. They are also reset at \
                         each build."
                    ))
                    .clicked()
            {
                self.emu.send(Command::ResetHits);
            }
        });
        ui.separator();

        if lines.is_empty()
            && addrs.is_empty()
            && memory.is_empty()
            && drive.is_empty()
            && source.is_empty()
        {
            ui.label(
                RichText::new(tr!(
                    "No breakpoint. To add one: click in the editor margin (or F9), click a \
                     line of the disassembly, or right-click a byte in the memory view."
                ))
                .weak(),
            );
            return;
        }
        for (file, line, addrs, settings) in lines {
            let name = root
                .as_deref()
                .and_then(|r| file.strip_prefix(r).ok())
                .unwrap_or(&file)
                .display()
                .to_string();
            let where_ = match addrs.first() {
                Some(&a) => match symbols.name_for(a) {
                    Some(name) => format!("${a:04X} {name}"),
                    None => format!("${a:04X}"),
                },
                None => "—".to_owned(),
            };
            ui.horizontal(|ui| {
                if crate::icons::symbol_button(ui, crate::icons::Symbol::Cross)
                    .on_hover_text(tr!("Remove breakpoint"))
                    .clicked()
                {
                    self.bps.toggle_line(&file, line);
                }
                let r = ui
                    .add(
                        egui::Label::new(
                            RichText::new(format!("{name}:{line}  {where_}")).monospace(),
                        )
                        .sense(Sense::click()),
                    )
                    .on_hover_text(tr!("Go to the line"));
                if r.clicked() {
                    self.actions.push(Action::GotoLine(file.clone(), line, 1));
                }
            });
            let language = if is_basic_file(&file) {
                ConditionLanguage::Basic
            } else {
                ConditionLanguage::Machine(&symbols)
            };
            let n = addrs
                .iter()
                .map(|&a| {
                    count(if basic {
                        HitKey::Basic(a)
                    } else {
                        HitKey::Code(a)
                    })
                })
                .sum();
            let (condition, from) = condition_field(ui, &settings, n, language);
            if let Some(c) = condition {
                self.bps.set_line_condition(&file, line, &c);
            }
            if let Some(f) = from {
                self.bps.set_line_from(&file, line, f);
            }
        }
        for (a, settings) in addrs {
            ui.horizontal(|ui| {
                if crate::icons::symbol_button(ui, crate::icons::Symbol::Cross)
                    .on_hover_text(tr!("Remove breakpoint"))
                    .clicked()
                {
                    self.bps.toggle_address(a);
                }
                let name = symbols.name_for(a).unwrap_or_default();
                ui.label(
                    RichText::new(tr!(
                        "{address} {name}  (address)",
                        address = format!("${a:04X}"),
                        name = name
                    ))
                    .monospace(),
                );
            });
            let n = count(HitKey::Code(a));
            let (condition, from) =
                condition_field(ui, &settings, n, ConditionLanguage::Machine(&symbols));
            if let Some(c) = condition {
                self.bps.set_address_condition(a, &c);
            }
            if let Some(f) = from {
                self.bps.set_address_from(a, f);
            }
        }
        for (i, m) in memory.iter().enumerate() {
            let range = if m.start == m.end {
                match symbols.name_for(m.start) {
                    Some(name) => format!("${:04X} {name}", m.start),
                    None => format!("${:04X}", m.start),
                }
            } else {
                format!("${:04X}-${:04X}", m.start, m.end)
            };
            ui.horizontal(|ui| {
                if crate::icons::symbol_button(ui, crate::icons::Symbol::Cross)
                    .on_hover_text(tr!("Remove breakpoint"))
                    .clicked()
                {
                    self.bps.remove_memory(m.start, m.end);
                }
                ui.label(
                    RichText::new(tr!(
                        "{range}  ({access})",
                        range = range,
                        access = access_label(m.kind)
                    ))
                    .monospace(),
                );
            });
            let n = count(HitKey::Memory(m.start, m.end, m.kind));
            let (condition, from) =
                condition_field(ui, &m.settings, n, ConditionLanguage::Machine(&symbols));
            if let Some(c) = condition {
                self.bps.set_memory_condition(i, &c);
            }
            if let Some(f) = from {
                self.bps.set_memory_from(i, f);
            }
        }
        for (a, settings) in drive {
            ui.horizontal(|ui| {
                if crate::icons::symbol_button(ui, crate::icons::Symbol::Cross)
                    .on_hover_text(tr!("Remove breakpoint"))
                    .clicked()
                {
                    self.bps.toggle_drive(a);
                }
                let name = symbols.name_for(a).unwrap_or_default();
                ui.label(
                    RichText::new(tr!(
                        "{address} {name}  (1541)",
                        address = format!("${a:04X}"),
                        name = name
                    ))
                    .monospace(),
                )
                .on_hover_text(tr!("Address of the drive's processor"));
            });
            let n = count(HitKey::Drive(a));
            let (condition, from) =
                condition_field(ui, &settings, n, ConditionLanguage::Machine(&symbols));
            if let Some(c) = condition {
                self.bps.set_drive_condition(a, &c);
            }
            if let Some(f) = from {
                self.bps.set_drive_from(a, f);
            }
        }
        for a in source {
            let n = count(HitKey::Code(a));
            ui.label(
                RichText::new(tr!(
                    "   {address}  (.break in the source)",
                    address = format!("${a:04X}")
                ))
                .monospace(),
            )
            .on_hover_text(tr!("Hits: {count}", count = n));
        }
    }

    /// Last instructions executed, most recent first (decision 0029); a
    /// click shows the source line.
    pub(super) fn history_section(&mut self, ui: &mut Ui) {
        let history = &self.emu.snapshot().history;
        if history.is_empty() {
            ui.label(
                RichText::new(tr!(
                    "No instruction recorded. This panel lists the last {count} instructions \
                     executed while it is open.",
                    count = crate::emulator::HISTORY_LEN
                ))
                .weak(),
            );
            return;
        }
        let symbols = self.emu.symbols();
        let font = egui::TextStyle::Monospace.resolve(ui.style());
        let row_height = ui.fonts_mut(|f| f.row_height(&font));
        let mut clicked = None;
        egui::ScrollArea::both()
            .id_salt("history")
            .auto_shrink(false)
            .show_rows(ui, row_height, history.len(), |ui, range| {
                for i in range {
                    let t = &history[history.len() - 1 - i];
                    let ins = c64_debug::disassemble(t.pc, |a| {
                        t.bytes
                            .get(usize::from(a.wrapping_sub(t.pc)))
                            .copied()
                            .unwrap_or(0)
                    });
                    let text = format!(
                        "{:>12}  ${:04X}  {:<9} {:<22} A={:02X} X={:02X} Y={:02X} SP={:02X} P={:02X}",
                        t.cycles,
                        t.pc,
                        ins.hex(),
                        ins.text_with(symbols),
                        t.a,
                        t.x,
                        t.y,
                        t.sp,
                        t.p
                    );
                    let r = ui
                        .add(
                            egui::Label::new(RichText::new(text).monospace())
                                .sense(Sense::click())
                                .extend(),
                        )
                        .on_hover_text(tr!("Show the source line"));
                    if r.clicked() {
                        clicked = Some(t.pc);
                    }
                }
            });
        if let Some(pc) = clicked {
            match self.bps.location_of(pc) {
                Some((file, line)) => self.actions.push(Action::GotoLine(file, line, 1)),
                None => self.info(tr!(
                    "No source line for {addr} in the last build.",
                    addr = format!("${pc:04X}")
                )),
            }
        }
    }

    /// Is BASIC debugged here: last build, or main file before any build?
    pub(super) fn debugs_basic(&self) -> bool {
        let main = self.project.as_ref().and_then(|p| p.main_path());
        self.bps.is_basic() || main.is_some_and(|m| is_basic_file(&m))
    }

    /// Watched variables.
    pub(super) fn watches_section(&mut self, ui: &mut Ui) {
        let basic = self.debugs_basic();
        let snap = self.emu.snapshot();
        let regs = c64_debug::Registers {
            a: snap.cpu.a,
            x: snap.cpu.x,
            y: snap.cpu.y,
            sp: snap.cpu.sp,
            pc: snap.cpu.pc,
            p: snap.cpu.p,
        };
        let peek = |a: u16| snap.cpu_view[a as usize];
        let mut remove = None;
        for (i, w) in self.watches.iter().enumerate() {
            ui.horizontal(|ui| {
                if crate::icons::symbol_button(ui, crate::icons::Symbol::Cross)
                    .on_hover_text(tr!("Remove watch"))
                    .clicked()
                {
                    remove = Some(i);
                }
                ui.label(RichText::new(w).monospace().strong());
                let value = if basic {
                    c64_toolchain::basic::inspect::watch(
                        w,
                        crate::emulator::basic_memory(
                            snap.machine,
                            &peek,
                            &snap.ram,
                            snap.ram1.as_deref(),
                        ),
                    )
                } else {
                    c64_debug::eval_watch(w, self.emu.symbols(), &regs, &peek).map(|v| v.display())
                };
                match value {
                    Ok(v) => ui.label(RichText::new(v).monospace()),
                    Err(e) => ui.colored_label(ui.visuals().error_fg_color, e),
                };
            });
        }
        if let Some(i) = remove {
            self.watches.remove(i);
            self.watches_unsaved = true;
        }
        let (hint, help) = if basic {
            (
                tr!("SC, A$, T(3)…"),
                tr!(
                    "BASIC variable, array element or expression (A+1, PEEK(828)). $address: \
                     byte at this address; 828,w: word; 828,8: 8 bytes."
                ),
            )
        } else {
            (
                tr!("counter, ptr,w, x…"),
                tr!(
                    "Name or $address: byte at this address; ,w: word; ,8: 8 bytes. \
                     Expressions are also accepted (x, [ptr]+1, w[ptr])."
                ),
            )
        };
        ui.horizontal(|ui| {
            let edit = ui
                .add(
                    egui::TextEdit::singleline(&mut self.watch_input)
                        .desired_width(150.0)
                        .hint_text(hint)
                        .font(egui::TextStyle::Monospace),
                )
                .on_hover_text(help);
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button(tr!("Add")).clicked() || enter) && !self.watch_input.trim().is_empty() {
                self.watches.push(self.watch_input.trim().to_owned());
                self.watch_input.clear();
                self.watches_unsaved = true;
            }
        });
    }
}

/// Condition of a breakpoint, its hit counter and "stop from hit"; returns
/// the new condition and the new "from" when they changed. A parse error is
/// shown in red.
pub(super) fn condition_field(
    ui: &mut Ui,
    settings: &crate::breakpoints::Settings,
    hits: u32,
    language: ConditionLanguage,
) -> (Option<String>, Option<u32>) {
    let cond = settings.condition.as_str();
    let mut text = cond.to_owned();
    let parse = || match language {
        ConditionLanguage::Machine(symbols) => c64_debug::Expr::parse(cond, symbols).err(),
        ConditionLanguage::Basic => c64_toolchain::basic::inspect::Condition::parse(cond).err(),
    };
    let (hint, help) = match language {
        ConditionLanguage::Machine(_) => (
            tr!("condition: x == 5, [counter] >= 3"),
            tr!(
                "Without a condition, the program always stops. Accepted: registers A X Y SP \
                 PC P, flags C Z I D V N, [address] byte, w[address] word, symbols, == != < \
                 <= > >= && || ! + - & | ^."
            ),
        ),
        ConditionLanguage::Basic => (
            tr!("condition: I=5, A$=\"YES\""),
            tr!(
                "Without a condition, the program always stops. Accepted: variables (SC, N%, \
                 A$, T(3), TI, ST), PEEK(address), = <> < <= > >= AND OR NOT + - * /."
            ),
        ),
    };
    let error = (!cond.trim().is_empty()).then(parse).flatten();
    let mut changed = None;
    let mut from_changed = None;
    ui.horizontal_wrapped(|ui| {
        ui.add_space(22.0);
        let mut edit = egui::TextEdit::singleline(&mut text)
            .desired_width(200.0)
            .hint_text(hint)
            .font(egui::TextStyle::Monospace);
        if error.is_some() {
            edit = edit.text_color(ui.visuals().error_fg_color);
        }
        let r = ui.add(edit).on_hover_text(help);
        if r.changed() {
            changed = Some(text.clone());
        }
        let mut from = settings.stop_hit();
        ui.label(tr!("from hit"));
        if ui
            .add(egui::DragValue::new(&mut from).range(1..=u32::MAX))
            .on_hover_text(tr!("Number of the first hit that stops the program"))
            .changed()
        {
            from_changed = Some(from);
        }
        ui.label(RichText::new(tr!("Hits: {count}", count = hits)).weak())
            .on_hover_text(tr!(
                "Number of hits with the condition met, since the last build"
            ));
    });
    if let Some(e) = error {
        ui.horizontal(|ui| {
            ui.add_space(22.0);
            ui.colored_label(
                ui.visuals().error_fg_color,
                tr!("{error}. The condition is ignored.", error = e),
            );
        });
    }
    (changed, from_changed)
}

/// Name of the accesses watched by a memory breakpoint.
pub(super) fn access_label(kind: AccessKind) -> &'static str {
    match kind {
        AccessKind::Write => tr!("write"),
        AccessKind::Read => tr!("read"),
        AccessKind::Both => tr!("read or write"),
    }
}
