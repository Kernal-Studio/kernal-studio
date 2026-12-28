//! Help ▸ About Kernal Studio: version, commit, licence, links, the check for a newer
//! release and its installation (decision 0004).

use crate::update::{self, Program};
use crate::version::{self, Package, Update};
use c64_i18n::tr;
use std::sync::mpsc;

/// Side of the icon, in points: large, to enjoy its details.
const ICON_SIZE: f32 = 256.0;
/// Least side, in a low main window.
const MIN_ICON_SIZE: f32 = 64.0;
/// Height kept for the rest of the window: title, texts, result of the check.
const REST_HEIGHT: f32 = 400.0;

/// What the window asks the application.
pub enum AboutEvent {
    /// Close the IDE and start the installed version.
    Restart,
    /// The option to check when the IDE starts was changed.
    CheckAtStart(bool),
}

/// Installation of a newer version.
enum Install {
    Running(mpsc::Receiver<update::Event>, f32),
    /// The version to restart for.
    Done(String),
    Failed(String),
}

#[derive(Default)]
pub struct AboutWindow {
    pub open: bool,
    /// Icon drawn at the exact size shown, in pixels.
    icon: Option<(u32, egui::TextureHandle)>,
    /// Update check in progress.
    checking: Option<mpsc::Receiver<Update>>,
    update: Option<Update>,
    install: Option<Install>,
    /// The check in progress was not asked for by a click: only a newer version is shown.
    quiet: bool,
    check_at_start: bool,
}

impl AboutWindow {
    pub fn open(&mut self) {
        self.open = true;
    }

    /// Start of the IDE; `check`: look for a newer version, and open the window if there
    /// is one.
    pub fn start(&mut self, ctx: &egui::Context, check: bool) {
        self.check_at_start = check;
        if check {
            self.check(ctx);
            self.quiet = true;
        }
    }

    fn check(&mut self, ctx: &egui::Context) {
        let ctx = ctx.clone();
        self.update = None;
        self.install = None;
        self.quiet = false;
        self.checking = Some(version::check(move || ctx.request_repaint()));
    }

    /// Follows the threads, even when the window is closed.
    fn poll(&mut self) {
        if let Some(rx) = &self.checking
            && let Ok(update) = rx.try_recv()
        {
            let newer = matches!(update, Update::Newer { .. });
            if newer || !self.quiet || self.open {
                self.update = Some(update);
            }
            self.open |= newer && self.quiet;
            self.checking = None;
        }
        let Some(Install::Running(rx, part)) = &mut self.install else {
            return;
        };
        let result = loop {
            match rx.try_recv() {
                Ok(update::Event::Progress(p)) => *part = p,
                Ok(update::Event::Done(result)) => break result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    break Err(tr!("The download was interrupted.").into());
                }
            }
        };
        self.install = Some(match (result, &self.update) {
            (Ok(()), Some(Update::Newer { version, .. })) => Install::Done(version.clone()),
            (Ok(()), _) => Install::Done(String::new()),
            (Err(e), _) => Install::Failed(e),
        });
        self.open = true;
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<AboutEvent> {
        self.poll();
        if !self.open {
            return None;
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
        .show(ctx, |ui| self.contents(ui))
        .and_then(|r| {
            self.open = open;
            r.inner.flatten()
        })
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

    fn contents(&mut self, ui: &mut egui::Ui) -> Option<AboutEvent> {
        let mut event = None;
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
            copy_crash_report(ui);
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(4.0);
            let checking = self.checking.is_some();
            // Once a version is installed, there is only to restart.
            let installing = matches!(self.install, Some(Install::Running(..) | Install::Done(_)));
            if ui
                .add_enabled(
                    !checking && !installing,
                    egui::Button::new(tr!("Check for updates")),
                )
                .on_hover_text(tr!("Checks on GitHub whether a newer version is available"))
                .clicked()
            {
                self.check(ui.ctx());
            }
            if ui
                .checkbox(&mut self.check_at_start, tr!("Check when the IDE starts"))
                .on_hover_text(tr!(
                    "Asks GitHub at each start, and opens this window if a newer version is \
                     available"
                ))
                .changed()
            {
                event = Some(AboutEvent::CheckAtStart(self.check_at_start));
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
                Some(Update::Newer {
                    version,
                    page,
                    package,
                }) => {
                    if !matches!(self.install, Some(Install::Done(_))) {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            tr!("Version {version} is available.", version = version),
                        );
                    }
                    if install_row(ui, &mut self.install, package.as_ref()) {
                        event = Some(AboutEvent::Restart);
                    }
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
        event
    }
}

/// Button, progress or result of the installation of `package`. Returns true to restart.
fn install_row(
    ui: &mut egui::Ui,
    install: &mut Option<Install>,
    package: Option<&Package>,
) -> bool {
    match install {
        Some(Install::Running(_, part)) => {
            ui.add(
                egui::ProgressBar::new(*part)
                    .desired_width(260.0)
                    .show_percentage(),
            );
            if ui.button(tr!("Cancel")).clicked() {
                // The thread stops when nobody listens any more.
                *install = None;
            }
            return false;
        }
        Some(Install::Done(version)) => {
            ui.colored_label(
                crate::theme::success_color(),
                tr!("Version {version} is installed.", version = version),
            );
            return ui
                .button(tr!("Restart Kernal Studio"))
                .on_hover_text(tr!("Otherwise, it is used from the next start"))
                .clicked();
        }
        Some(Install::Failed(error)) => {
            ui.colored_label(ui.visuals().error_fg_color, error.as_str());
        }
        None => {}
    }
    match (Program::running(), package) {
        (Some(program), Some(package)) => {
            if ui
                .button(tr!("Update"))
                .on_hover_text(tr!(
                    "Downloads this version ({size} MB) and replaces the program with it",
                    size = package.size.div_ceil(1_000_000)
                ))
                .clicked()
            {
                let ctx = ui.ctx().clone();
                let rx = update::start(program, package.clone(), move || ctx.request_repaint());
                *install = Some(Install::Running(rx, 0.0));
            }
        }
        (Some(_), None) => {
            ui.weak(tr!("This version has no package for this computer."));
        }
        (None, _) => {
            ui.weak(tr!(
                "This copy does not come from a published package: update it the way it was \
                 installed."
            ));
        }
    }
    false
}
/// Button that copies the last crash report, if there is one.
pub fn copy_crash_report(ui: &mut egui::Ui) {
    if let Some(log) = crate::config::crash_log().filter(|log| log.is_file())
        && ui
            .button(tr!("Copy the last crash report"))
            .on_hover_text(tr!(
                "For a bug report. All of them: {path}",
                path = log.display()
            ))
            .clicked()
        && let Some(report) = crate::crash::last(&log)
    {
        ui.ctx().copy_text(report);
    }
}
