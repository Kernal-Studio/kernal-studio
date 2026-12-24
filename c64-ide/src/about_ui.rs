//! Help ▸ About Kernal Studio: version, commit, licence, links, and the check for a newer
//! release (decision 0004).

use crate::version::{self, Update};
use c64_i18n::tr;
use std::sync::mpsc;

/// Side of the icon, in points: large, to enjoy its details.
const ICON_SIZE: f32 = 256.0;
/// Least side, in a low main window.
const MIN_ICON_SIZE: f32 = 64.0;
/// Height kept for the rest of the window: title, texts, result of the check.
const REST_HEIGHT: f32 = 335.0;

#[derive(Default)]
pub struct AboutWindow {
    pub open: bool,
    /// Icon drawn at the exact size shown, in pixels.
    icon: Option<(u32, egui::TextureHandle)>,
    /// Update check in progress.
    checking: Option<mpsc::Receiver<Update>>,
    update: Option<Update>,
}

impl AboutWindow {
    pub fn open(&mut self) {
        self.open = true;
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.checking
            && let Ok(update) = rx.try_recv()
        {
            self.update = Some(update);
            self.checking = None;
        }
        if !self.open {
            return;
        }
        let id = egui::Id::unique("about-window");
        let opening = !crate::centering::was_shown(ctx, id);
        let mut open = self.open;
        crate::centering::window(
            ctx,
            id,
            opening,
            egui::Window::new(tr!("About Kernal Studio")),
        )
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| self.contents(ui));
        self.open = open;
    }

    /// The monitor, `size` pixels wide; drawn again only when the size changes.
    fn icon(&mut self, ctx: &egui::Context, size: u32) -> egui::TextureId {
        if let Some((drawn, texture)) = &self.icon
            && *drawn == size
        {
            return texture.id();
        }
        let data = crate::icons::monitor(size).unwrap_or(egui::IconData {
            rgba: vec![0; 4],
            width: 1,
            height: 1,
        });
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [data.width as usize, data.height as usize],
            &data.rgba,
        );
        let texture = ctx.load_texture("about-icon", image, egui::TextureOptions::LINEAR);
        let id = texture.id();
        self.icon = Some((size, texture));
        id
    }

    fn contents(&mut self, ui: &mut egui::Ui) {
        ui.set_width(380.0);
        let side = (ui.ctx().content_rect().height() - REST_HEIGHT)
            .clamp(MIN_ICON_SIZE, ICON_SIZE)
            .round();
        let icon = self.icon(
            ui.ctx(),
            (side * ui.ctx().pixels_per_point()).round() as u32,
        );
        ui.vertical_centered(|ui| {
            ui.add(egui::Image::new((icon, egui::Vec2::splat(side))));
            ui.heading("Kernal Studio");
            ui.label(tr!(
                "Development environment for the Commodore 64, 128, 16 and Plus/4"
            ));
            ui.add_space(8.0);
            ui.add(egui::Label::new(
                egui::RichText::new(tr!("Version {version}", version = version::text())).strong(),
            ));
            // A development build already shows its commit in the version.
            if version::RELEASE && !version::COMMIT.is_empty() {
                ui.weak(tr!("Commit {commit}", commit = version::COMMIT));
            }
            ui.weak(tr!("MIT licence"));
            ui.add_space(8.0);
            ui.hyperlink_to(tr!("Source code and releases"), version::REPOSITORY);
            ui.hyperlink_to(tr!("Documentation packs"), crate::doc_download::REPOSITORY);
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(4.0);
            let checking = self.checking.is_some();
            if ui
                .add_enabled(!checking, egui::Button::new(tr!("Check for updates")))
                .on_hover_text(tr!("Checks on GitHub whether a newer version is available"))
                .clicked()
            {
                let ctx = ui.ctx().clone();
                self.update = None;
                self.checking = Some(version::check(move || ctx.request_repaint()));
            }
            if checking {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr!("Checking…"));
                });
            }
            match &self.update {
                None => {}
                Some(Update::UpToDate) => {
                    ui.colored_label(
                        crate::theme::success_color(),
                        tr!("Kernal Studio is up to date."),
                    );
                }
                Some(Update::Newer { version, page }) => {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        tr!("Version {version} is available.", version = version),
                    );
                    ui.hyperlink_to(tr!("Open the release page"), page);
                }
                Some(Update::NoRelease) => {
                    ui.weak(tr!("No published version is available."));
                }
                Some(Update::Failed(error)) => {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
            }
        });
    }
}
