//! Full screen of the emulated screen (decision 0051): its picture alone on the monitor, with
//! the PC keyboard. The full screen of the whole IDE is in `title_bar.rs`.

use super::*;

/// How long the way out is shown after a movement of the mouse, in seconds.
const BAR_SECS: f64 = 3.0;
/// Height at the top of the monitor where the pointer shows the way out, even with a mouse,
/// paddles or a light pen plugged in the machine.
const BAR_ZONE: f32 = 48.0;

pub struct FullScreen {
    screen: ScreenId,
    /// The whole IDE was in full screen before: it stays so on the way out.
    ide: bool,
    /// The window is in full screen: when it no longer is, the system took it out.
    reached: bool,
    /// The keyboard went to the machine before: it still does on the way out.
    keyboard: bool,
    /// Last stop of the emulation seen: the next one ends the full screen.
    stop_id: u64,
    /// Until when the way out is shown.
    bar_until: f64,
}

impl EmuView {
    pub fn is_full_screen(&self) -> bool {
        self.full_screen.is_some()
    }

    /// The 80-column screen is the one shown in full screen.
    pub fn is_vdc_full_screen(&self) -> bool {
        self.full_screen
            .as_ref()
            .is_some_and(|f| f.screen == ScreenId::Vdc)
    }

    /// Shows the emulated screen alone on the monitor, or goes back to the IDE. On a C128, the
    /// screen shown is the last one that had the keyboard.
    pub fn toggle_full_screen(&mut self, ctx: &egui::Context) {
        if self.full_screen.is_some() {
            self.leave_full_screen(ctx);
        } else if !self.is_idle() {
            let ide = crate::title_bar::is_fullscreen(ctx);
            if !ide {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            }
            self.full_screen = Some(FullScreen {
                screen: if self.is_c128() {
                    self.last_screen
                } else {
                    ScreenId::Main
                },
                ide,
                reached: ide,
                keyboard: self.keyboard_captured,
                stop_id: self.snap.stop_id,
                bar_until: ctx.input(|i| i.time) + BAR_SECS,
            });
        }
    }

    pub fn leave_full_screen(&mut self, ctx: &egui::Context) {
        let Some(full) = self.full_screen.take() else {
            return;
        };
        if !full.ide {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        self.focus_screen = full.keyboard.then_some(full.screen);
    }

    /// Goes back to the IDE when the program stops (breakpoint, step, end) or when the system
    /// took the window out of full screen.
    pub fn watch_full_screen(&mut self, ctx: &egui::Context) {
        let Some(full) = &mut self.full_screen else {
            return;
        };
        let shown = crate::title_bar::is_fullscreen(ctx);
        full.reached |= shown;
        let stopped = self.snap.stop_id != full.stop_id && !self.snap.running;
        full.stop_id = self.snap.stop_id;
        if self.snap.idle || stopped || full.reached && !shown {
            self.leave_full_screen(ctx);
        }
    }

    /// The whole window in full screen; `shortcut`: keys of the way out.
    pub fn full_screen_ui(&mut self, ui: &mut Ui, shortcut: &str) {
        let Some(screen) = self.full_screen.as_ref().map(|f| f.screen) else {
            return;
        };
        let ctx = ui.ctx().clone();
        let area = ui.max_rect();
        let picture = match screen {
            ScreenId::Main => {
                self.update_screen_picture();
                Some(egui::Vec2::from(self.screen_size()))
            }
            ScreenId::Vdc => {
                self.update_vdc_picture();
                self.vdc_size()
            }
        };
        ui.painter().rect_filled(area, 0.0, Color32::BLACK);
        if let Some(picture) = picture {
            let size = picture * (area.size() / picture).min_elem();
            let rect = egui::Rect::from_center_size(area.center(), size);
            let mut keys = Vec::new();
            let builder = egui::UiBuilder::new()
                .id_salt("emulator-full-screen")
                .max_rect(rect);
            ui.scope_builder(builder, |ui| {
                let r = self.screen_image(ui, screen, size, &mut keys);
                // Nothing else takes the keyboard here.
                if !r.has_focus() {
                    r.request_focus();
                    ctx.request_repaint();
                }
            });
            self.send_keys(keys);
        }
        self.full_screen_bar(&ctx, area, shortcut);
    }

    /// The way out, at the top: shown on arrival and when the mouse moves.
    fn full_screen_bar(&mut self, ctx: &egui::Context, area: egui::Rect, shortcut: &str) {
        let pointer_used = self.plugged_devices().iter().any(|d| d.uses_pointer());
        let c128 = self.is_c128();
        let (now, moved, near) = ctx.input(|i| {
            (
                i.time,
                i.pointer.delta() != egui::Vec2::ZERO,
                i.pointer
                    .latest_pos()
                    .is_some_and(|p| p.y < area.top() + BAR_ZONE),
            )
        });
        let Some(full) = &mut self.full_screen else {
            return;
        };
        if near || moved && !pointer_used {
            full.bar_until = now + BAR_SECS;
        }
        if now >= full.bar_until {
            if !pointer_used {
                ctx.set_cursor_icon(egui::CursorIcon::None);
            }
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(full.bar_until - now));
        let mut leave = false;
        egui::Area::new(egui::Id::unique("emulator-full-screen-bar"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_TOP, [0.0, 8.0])
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        leave = ui
                            .button(tr!("Leave full screen ({keys})", keys = shortcut))
                            .clicked();
                        if c128 {
                            let (other, label) = match full.screen {
                                ScreenId::Main => (ScreenId::Vdc, tr!("Show the 80 columns")),
                                ScreenId::Vdc => (ScreenId::Main, tr!("Show the 40 columns")),
                            };
                            if ui.button(label).clicked() {
                                full.screen = other;
                            }
                        }
                    });
                });
            });
        if leave {
            self.leave_full_screen(ctx);
        }
    }
}
