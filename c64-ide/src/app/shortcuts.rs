//! Keyboard shortcuts of the IDE.

use super::*;

pub(super) const SC_SAVE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
pub(super) const SC_SAVE_ALL: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::S);
pub(super) const SC_CLOSE_TAB: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::W);
pub(super) const SC_OPEN_PROJECT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
pub(super) const SC_NEW_FILE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::N);
pub(super) const SC_NEXT_TAB: KeyboardShortcut = KeyboardShortcut::new(Modifiers::CTRL, Key::Tab);
pub(super) const SC_PREV_TAB: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::CTRL.plus(Modifiers::SHIFT), Key::Tab);
pub(super) const SC_ZOOM_IN: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND, Key::Equals);
pub(super) const SC_ZOOM_IN_PLUS: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND, Key::Plus);
pub(super) const SC_ZOOM_OUT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND, Key::Minus);
pub(super) const SC_ZOOM_RESET: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND, Key::Num0);
pub(super) const SC_EMU_STEP: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F11);
pub(super) const SC_EMU_STEP_OVER: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::NONE, Key::F10);
pub(super) const SC_EMU_STEP_OUT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::SHIFT, Key::F11);
/// Steps of the 1541's processor (decision 0033).
pub(super) const SC_DRIVE_STEP: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::F11);
pub(super) const SC_DRIVE_STEP_OVER: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::F9);
pub(super) const SC_EMU_RUN_TO_CURSOR: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND, Key::F10);
pub(super) const SC_EMU_SET_NEXT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::F10);
pub(super) const SC_TOGGLE_BREAKPOINT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::NONE, Key::F9);
pub(super) const SC_EMU_RUN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F8);
pub(super) const SC_EMU_STOP: KeyboardShortcut = KeyboardShortcut::new(Modifiers::SHIFT, Key::F8);
pub(super) const SC_BUILD: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F7);
pub(super) const SC_BUILD_RUN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F5);
// F12: free on the C64 side (F1 to F8 go to it when it has the keyboard).
pub(super) const SC_QUICK_SAVE: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::SHIFT, Key::F12);
pub(super) const SC_QUICK_LOAD: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F12);
/// Held: goes back in time (decision 0014).
pub(super) const SC_REWIND: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Backspace);
/// Not Ctrl+F11: XFCE takes Ctrl+F1 to F12 to change workspace.
pub(super) const SC_FULLSCREEN: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Enter);
/// The emulated screen alone (decision 0051); M as in monitor.
pub(super) const SC_EMU_FULL_SCREEN: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::M);
pub(super) const SC_SETTINGS: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND, Key::Comma);
pub(super) const SC_HELP: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F1);
pub(super) const SC_CALC: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F6);
pub(super) const SC_FOLD: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F4);
pub(super) const SC_FOLD_ALL: KeyboardShortcut = KeyboardShortcut::new(Modifiers::SHIFT, Key::F4);
pub(super) const SC_UNFOLD_ALL: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND, Key::F4);
pub(super) const SC_FIND: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::F);
pub(super) const SC_REPLACE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::H);
/// Words suggested at the cursor (decision 0052).
pub(super) const SC_COMPLETE: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::CTRL.plus(Modifiers::SHIFT), Key::Space);
/// Ctrl, also on macOS, where Cmd+Space belongs to the system.
pub(super) const SC_SEARCH: KeyboardShortcut = KeyboardShortcut::new(Modifiers::CTRL, Key::Space);
pub(super) const SC_COMMENT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::K);
pub(super) const SC_FIND_IN_PROJECT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::F);
pub(super) const SC_REPLACE_IN_PROJECT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::H);
pub(super) const SC_GO_TO_DEFINITION: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::NONE, Key::F2);
pub(super) const SC_GO_BACK: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::ALT, Key::ArrowLeft);
pub(super) const SC_GO_TO_LINE: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND, Key::G);
pub(super) const SC_FIND_NEXT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F3);
pub(super) const SC_FIND_PREVIOUS: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::SHIFT, Key::F3);

impl IdeApp {
    pub(super) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        // Even when the C64 has the keyboard: the way out must always work.
        if ctx.input_mut(|i| i.consume_shortcut(&SC_FULLSCREEN)) {
            // The emulated screen alone: back to the IDE as it was before.
            if self.emu.is_full_screen() {
                self.emu.leave_full_screen(ctx);
            } else {
                crate::title_bar::toggle_fullscreen(ctx);
            }
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_EMU_FULL_SCREEN)) {
            self.emu.toggle_full_screen(ctx);
        }
        // Quick snapshot, even when the C64 has the keyboard (Shift+F12 before F12).
        ctx.input_mut(|i| {
            if i.consume_shortcut(&SC_QUICK_SAVE) {
                self.emu.send(Command::QuickSave);
            }
            if i.consume_shortcut(&SC_QUICK_LOAD) {
                self.emu.send(Command::QuickLoad);
            }
            // Ctrl+Shift+0…9: current quick slot (by the key's place, so
            // that it works whatever the layout).
            let mut slot = None;
            i.events.retain(|e| match e {
                egui::Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.command && modifiers.shift => {
                    match digit(*physical_key).or_else(|| digit(Some(*key))) {
                        Some(n) => {
                            slot = Some(n);
                            false
                        }
                        None => true,
                    }
                }
                _ => true,
            });
            if let Some(n) = slot {
                self.emu.send(Command::SelectSlot(n));
            }
            // Rewind while the keys are held.
            if i.consume_shortcut(&SC_REWIND) && !self.rewinding {
                self.rewinding = true;
                self.emu.send(Command::Rewind(true));
            }
            if self.rewinding {
                if i.key_down(Key::Backspace) && i.modifiers.shift {
                    i.events.retain(|e| {
                        !matches!(
                            e,
                            egui::Event::Key {
                                key: Key::Backspace,
                                ..
                            }
                        )
                    });
                } else {
                    self.rewinding = false;
                    self.emu.send(Command::Rewind(false));
                }
            }
        });
        // Keyboard directed to the C64: only stepping stays with the IDE
        // (F1 to F8, Ctrl, Esc… go to the C64).
        if self.emu.keyboard_captured() {
            ctx.input_mut(|i| {
                if i.consume_shortcut(&SC_DRIVE_STEP) {
                    self.drive_step(StepKind::Into);
                }
                if i.consume_shortcut(&SC_DRIVE_STEP_OVER) {
                    self.drive_step(StepKind::Over);
                }
                if i.consume_shortcut(&SC_EMU_STEP_OUT) {
                    self.step(StepKind::Out);
                }
                if i.consume_shortcut(&SC_EMU_STEP_OVER) {
                    self.step(StepKind::Over);
                }
                if i.consume_shortcut(&SC_EMU_STEP) {
                    self.step(StepKind::Into);
                }
            });
            return;
        }
        let has_project = self.project.is_some();
        let mut run_to_cursor = false;
        let mut set_next = false;
        let mut help_at_cursor = false;
        let mut open_find = None;
        let mut find_request = None;
        let mut go_to_definition = false;
        let mut comment = false;
        ctx.input_mut(|i| {
            if i.consume_shortcut(&SC_GO_BACK) {
                self.go_back();
            }
            // Before Ctrl+Space.
            if self.active_text().is_some() && i.consume_shortcut(&SC_COMPLETE) {
                self.completion.ask();
            }
            if i.consume_shortcut(&SC_SEARCH) {
                self.actions.push(Action::Search(crate::finder::Tab::All));
            }
            // Before Ctrl+F and Ctrl+H, which would take them too.
            if has_project {
                if i.consume_shortcut(&SC_REPLACE_IN_PROJECT) {
                    self.actions.push(Action::FindInProject { replacing: true });
                }
                if i.consume_shortcut(&SC_FIND_IN_PROJECT) {
                    self.actions
                        .push(Action::FindInProject { replacing: false });
                }
            }
            if self.active_text().is_some() {
                for (shortcut, mode) in [
                    (SC_FIND, find::Mode::Find),
                    (SC_REPLACE, find::Mode::Replace),
                    (SC_GO_TO_LINE, find::Mode::GoToLine),
                ] {
                    if i.consume_shortcut(&shortcut) {
                        open_find = Some(mode);
                    }
                }
                if i.consume_shortcut(&SC_FIND_PREVIOUS) {
                    find_request = Some(find::Request::Previous);
                }
                if i.consume_shortcut(&SC_GO_TO_DEFINITION) {
                    go_to_definition = true;
                }
                if i.consume_shortcut(&SC_COMMENT) {
                    comment = true;
                }
                if i.consume_shortcut(&SC_FIND_NEXT) {
                    find_request = Some(find::Request::Next);
                }
                if self.find.is_open() && i.consume_key(Modifiers::NONE, Key::Escape) {
                    find_request = Some(find::Request::Close);
                }
            }
            // Variants with a modifier first.
            if i.consume_shortcut(&SC_EMU_STOP) {
                self.emu.stop();
            }
            if i.consume_shortcut(&SC_DRIVE_STEP) {
                self.drive_step(StepKind::Into);
            }
            if i.consume_shortcut(&SC_DRIVE_STEP_OVER) {
                self.drive_step(StepKind::Over);
            }
            if i.consume_shortcut(&SC_EMU_STEP_OUT) {
                self.step(StepKind::Out);
            }
            // Before Ctrl+F10.
            if i.consume_shortcut(&SC_EMU_SET_NEXT) {
                set_next = true;
            }
            if i.consume_shortcut(&SC_EMU_RUN_TO_CURSOR) {
                run_to_cursor = true;
            }
            if i.consume_shortcut(&SC_EMU_STEP) {
                self.step(StepKind::Into);
            }
            if i.consume_shortcut(&SC_EMU_STEP_OVER) {
                self.step(StepKind::Over);
            }
            if i.consume_shortcut(&SC_TOGGLE_BREAKPOINT)
                && let (Some(a), Some((line, _))) = (self.active_text(), self.cursor)
            {
                self.bps.toggle_line(&self.docs[a].path, line);
            }
            if i.consume_shortcut(&SC_BUILD) {
                self.actions.push(Action::Build { run: false });
            }
            if i.consume_shortcut(&SC_BUILD_RUN) {
                self.actions.push(Action::Build { run: true });
            }
            if i.consume_shortcut(&SC_EMU_RUN) {
                self.emu.toggle_run();
            }

            // Variants with Shift first, so that the others do not take them.
            if i.consume_shortcut(&SC_SAVE_ALL) {
                self.actions.push(Action::SaveAll);
            }
            if i.consume_shortcut(&SC_SAVE)
                && let Some(a) = self.active_file()
            {
                self.actions.push(Action::Save(a));
            }
            if i.consume_shortcut(&SC_CLOSE_TAB)
                && let Some(doc) = self.areas.focused().active()
            {
                let area = self.areas.focused().id;
                self.actions.push(Action::CloseTab(area, doc));
            }
            if i.consume_shortcut(&SC_SETTINGS) {
                self.settings.open(self.emu.config_path());
            }
            if i.consume_shortcut(&SC_HELP) {
                help_at_cursor = true;
            }
            if i.consume_shortcut(&SC_CALC) {
                self.calc.toggle();
            }
            if i.consume_shortcut(&SC_OPEN_PROJECT) {
                self.actions.push(Action::OpenProjectDialog);
            }
            if i.consume_shortcut(&SC_NEW_FILE)
                && has_project
                && let Some(p) = &self.project
            {
                self.actions.push(Action::NewEntryDialog {
                    dir: p.root.clone(),
                    is_dir: false,
                });
            }
            // Tabs of the area that has the focus.
            let area = self.areas.focused();
            let tabs = area.tabs();
            if !tabs.is_empty() {
                let n = tabs.len();
                let a = tabs
                    .iter()
                    .position(|&d| Some(d) == area.active())
                    .unwrap_or(0);
                if i.consume_shortcut(&SC_PREV_TAB) {
                    self.actions
                        .push(Action::Activate(area.id, tabs[(a + n - 1) % n]));
                }
                if i.consume_shortcut(&SC_NEXT_TAB) {
                    self.actions
                        .push(Action::Activate(area.id, tabs[(a + 1) % n]));
                }
            }
            // Variants with a modifier first.
            if i.consume_shortcut(&SC_FOLD_ALL) {
                self.fold(FoldCommand::FoldAll);
            }
            if i.consume_shortcut(&SC_UNFOLD_ALL) {
                self.fold(FoldCommand::UnfoldAll);
            }
            if i.consume_shortcut(&SC_FOLD) {
                self.fold(FoldCommand::Toggle);
            }
            if i.consume_shortcut(&SC_ZOOM_IN) || i.consume_shortcut(&SC_ZOOM_IN_PLUS) {
                self.font_size = (self.font_size + 1.0).min(crate::fonts::MAX_SIZE.into());
            }
            if i.consume_shortcut(&SC_ZOOM_OUT) {
                self.font_size = (self.font_size - 1.0).max(crate::fonts::MIN_SIZE.into());
            }
            if i.consume_shortcut(&SC_ZOOM_RESET) {
                self.font_size = self.fonts.editor.size.into();
            }
        });
        if let Some(mode) = open_find {
            self.open_find(ctx, mode);
        }
        if let Some(request) = find_request {
            self.find_request(ctx, request);
        }
        if comment {
            self.toggle_comment(ctx);
        }
        if go_to_definition {
            self.definition_at_cursor();
        }
        if set_next {
            self.set_next_statement();
        }
        if run_to_cursor {
            self.run_to_cursor();
        }
        if help_at_cursor {
            self.help_at_cursor();
        }
    }
}

/// Digit 0 to 9 of a key, if it is one.
pub(super) fn digit(key: Option<Key>) -> Option<u8> {
    const DIGITS: [Key; 10] = [
        Key::Num0,
        Key::Num1,
        Key::Num2,
        Key::Num3,
        Key::Num4,
        Key::Num5,
        Key::Num6,
        Key::Num7,
        Key::Num8,
        Key::Num9,
    ];
    let key = key?;
    DIGITS.iter().position(|k| *k == key).map(|n| n as u8)
}
