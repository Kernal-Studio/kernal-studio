//! "Project settings" window: what is saved in the `.c64/` folder of the
//! project, one section per file.

use c64_i18n::tr;
use egui::{Key, RichText, Ui};

use c64_core::sid::SidModel;
use c64_core::{Machine, VideoStandard};
use c64_toolchain::package::Medium;

use crate::project::{AssemblerKind, Project, TreeNode};

/// Values being edited.
pub struct ProjectSettings {
    name: String,
    main: String,
    assembler: AssemblerKind,
    /// Media made by the build: disk, tape, cartridge.
    disk: bool,
    tape: bool,
    cartridge: bool,
    /// Computer of the project.
    machine: Machine,
    /// KB of RAM of a C16 (16, 32 or 64).
    ram: u16,
    /// Drive 8 of a C16 or Plus/4: 1541 or 1551.
    drive: u16,
    /// Is the 1551 ROM loaded?
    dos1551_ready: bool,
    /// Are the C128 ROMs loaded?
    c128_ready: bool,
    /// Are the C16 and Plus/4 ROMs loaded?
    ted_ready: bool,
    /// Video standard (`None`: the default one).
    video: Option<VideoStandard>,
    /// Default video standard of `c64.toml`.
    default_video: VideoStandard,
    /// SID model (`None`: the default one).
    sid_model: Option<SidModel>,
    /// Default SID model of `c64.toml`.
    default_sid: SidModel,
    /// Source files offered as the main file.
    files: Vec<String>,
    ready: Ready,
    /// 64tass: names that differ by their capitals are not the same.
    case_sensitive: bool,
    /// ACME: version the sources were written for.
    acme_dialect: Option<String>,
    error: Option<String>,
}

/// External assemblers that can run.
pub struct Ready {
    /// Set up in `c64.toml`.
    pub kickass: bool,
    pub tass: bool,
    pub acme: bool,
}

/// What the user did in the window.
pub enum Outcome {
    Open,
    Cancel,
    Saved,
}

impl ProjectSettings {
    pub fn new(
        project: &Project,
        tree: &[TreeNode],
        ready: Ready,
        default_video: VideoStandard,
        default_sid: SidModel,
        roms: c64_core::RomPresence,
    ) -> Self {
        let mut files = Vec::new();
        add_sources(project, tree, &mut files);
        Self {
            name: project.config.name.clone(),
            main: project.config.main.clone(),
            assembler: project.build.assembler,
            disk: project.build.disk,
            tape: project.build.tape,
            cartridge: project.build.cartridge,
            machine: project.config.machine.unwrap_or_default(),
            ram: project.config.ram.unwrap_or(16),
            drive: project.config.drive.unwrap_or(1541),
            dos1551_ready: roms.dos1551,
            c128_ready: roms.c128,
            ted_ready: roms.ted,
            video: project.config.video,
            default_video,
            sid_model: project.config.sid_model,
            default_sid,
            files,
            ready,
            case_sensitive: project.build.case_sensitive,
            acme_dialect: project.build.acme_dialect.clone(),
            error: None,
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, project: &mut Project) -> Outcome {
        let mut outcome = Outcome::Open;
        let modal = egui::Modal::new(egui::Id::unique("project-settings")).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.heading(tr!("Project settings"));
            section(ui, tr!("General"));
            egui::Grid::new("project-settings-general")
                .num_columns(2)
                .spacing([8.0, 8.0])
                .show(ui, |ui| {
                    ui.label(tr!("Name:"));
                    ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(300.0));
                    ui.end_row();
                    ui.label(tr!("Main file:"));
                    egui::ComboBox::from_id_salt("project-settings-main")
                        .width(300.0)
                        .selected_text(if self.main.is_empty() {
                            tr!("none")
                        } else {
                            &self.main
                        })
                        .show_ui(ui, |ui| {
                            for f in &self.files {
                                ui.selectable_value(&mut self.main, f.clone(), f);
                            }
                        });
                    ui.end_row();
                });
            section(ui, tr!("Compilation"));
            ui.label(tr!("Assembler:"));
            assembler_choice(ui, &mut self.assembler);
            if self.assembler == AssemblerKind::KickAss && !self.ready.kickass {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    tr!("KickAss is not configured: see File ▸ Settings ▸ Tools ▸ Assembler."),
                );
            }
            if self.assembler == AssemblerKind::Tass {
                if !self.ready.tass {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        tr!("64tass is not found: see File ▸ Settings ▸ Tools ▸ Assembler."),
                    );
                }
                ui.checkbox(&mut self.case_sensitive, tr!("Case-sensitive names"))
                    .on_hover_text(tr!(
                        "Loop and LOOP are two names. Instructions and directives are then written \
                         in lower case."
                    ));
            }
            if self.assembler == AssemblerKind::Acme {
                if !self.ready.acme {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        tr!("ACME is not found: see File ▸ Settings ▸ Tools ▸ Assembler."),
                    );
                }
                self.dialect_choice(ui);
            }
            ui.label(tr!("Also create, next to the PRG:"));
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.disk, tr!("Disk (D64)"));
                ui.checkbox(&mut self.tape, tr!("Tape (TAP)"));
                let fits = Medium::Cartridge.fits(self.machine);
                // The choice is kept, but shown as what the build does.
                let mut off = false;
                let cartridge = if fits { &mut self.cartridge } else { &mut off };
                ui.add_enabled(fits, egui::Checkbox::new(cartridge, tr!("Cartridge (CRT)")))
                    .on_hover_text(tr!(
                        "Magic Desk cartridge that starts the program when the C64 is switched on."
                    ))
                    .on_disabled_hover_text(tr!("Only for a C64 program."));
            });
            section(ui, tr!("Machine"));
            ui.label(tr!("Computer:"));
            ui.horizontal(|ui| {
                for machine in Machine::ALL {
                    ui.radio_value(&mut self.machine, machine, machine.name());
                }
            });
            if self.machine == Machine::C16 {
                ui.horizontal(|ui| {
                    ui.label(tr!("RAM:"));
                    for kb in [16, 32, 64] {
                        ui.radio_value(&mut self.ram, kb, tr!("{kb} KB", kb = kb));
                    }
                })
                .response
                .on_hover_text(tr!(
                    "Standard C16: 16 KB. With a memory expansion: 32 or 64 KB."
                ));
            }
            if self.machine.has_ted() {
                ui.horizontal(|ui| {
                    ui.label(tr!("Drive 8:"));
                    ui.radio_value(&mut self.drive, 1541, "1541");
                    ui.radio_value(&mut self.drive, 1551, "1551");
                })
                .response
                .on_hover_text(tr!(
                    "1541: serial connection. 1551: parallel connection, faster."
                ));
                if self.drive == 1551 && !self.dos1551_ready {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        tr!(
                            "The 1551 ROM is not set: see File ▸ Settings ▸ Emulator ▸ C16 and \
                             Plus/4 ROMs."
                        ),
                    );
                }
            }
            if self.machine == Machine::C128 && !self.c128_ready {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    tr!("The C128 ROMs are not set: see File ▸ Settings ▸ Emulator ▸ C128 ROMs."),
                );
            }
            if self.machine.has_ted() && !self.ted_ready {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    tr!(
                        "The C16 and Plus/4 ROMs are not set: see File ▸ Settings ▸ Emulator ▸ \
                         C16 and Plus/4 ROMs."
                    ),
                );
            }
            ui.label(tr!("Video standard:"));
            ui.horizontal(|ui| {
                let default = tr!("Default ({standard})", standard = self.default_video.name());
                ui.radio_value(&mut self.video, None, default);
                for standard in VideoStandard::ALL {
                    ui.radio_value(&mut self.video, Some(standard), standard.name());
                }
            });
            ui.label(tr!("SID model:"));
            ui.horizontal(|ui| {
                let default = tr!("Default ({model})", model = self.default_sid.key());
                ui.radio_value(&mut self.sid_model, None, default);
                for model in SidModel::ALL {
                    ui.radio_value(&mut self.sid_model, Some(model), model.key());
                }
            });
            ui.label(
                RichText::new(tr!(
                    "Target machine of the program. Default values are set in File ▸ Settings \
                     ▸ Emulator ▸ Machine."
                ))
                .small()
                .weak(),
            );
            if let Some(e) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let ok = !self.name.trim().is_empty();
                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                if ui.add_enabled(ok, egui::Button::new(tr!("Save"))).clicked() || (enter && ok) {
                    match self.save(project) {
                        Ok(()) => outcome = Outcome::Saved,
                        Err(e) => self.error = Some(e),
                    }
                }
                if ui.button(tr!("Cancel")).clicked() {
                    outcome = Outcome::Cancel;
                }
            });
        });
        if matches!(outcome, Outcome::Open) && modal.should_close() {
            outcome = Outcome::Cancel;
        }
        outcome
    }

    /// Old sources are read as the version of ACME they were written for did.
    fn dialect_choice(&mut self, ui: &mut Ui) {
        let name = |first: &str, last: &str| match first == last {
            true => format!("ACME {first}"),
            false => tr!("ACME {first} to {last}", first = first, last = last),
        };
        let current = tr!("Installed version");
        let dialects = c64_toolchain::acme::DIALECTS;
        ui.horizontal(|ui| {
            ui.label(tr!("Sources written for:"));
            let shown = match self.acme_dialect.as_deref() {
                None => current.to_owned(),
                Some(set) => match dialects.iter().find(|(first, _)| *first == set) {
                    Some((first, last)) => name(first, last),
                    None => format!("ACME {set}"),
                },
            };
            egui::ComboBox::from_id_salt("project-settings-dialect")
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.acme_dialect, None, current);
                    for (first, last) in dialects {
                        let value = Some((*first).to_owned());
                        ui.selectable_value(&mut self.acme_dialect, value, name(first, last));
                    }
                });
        })
        .response
        .on_hover_text(tr!(
            "For sources that the installed version refuses or reads differently: !cbm, !realpc, \
             backslash in texts…"
        ));
    }

    fn save(&self, project: &mut Project) -> Result<(), String> {
        project.config.name = self.name.trim().to_owned();
        project.config.main = self.main.clone();
        project.build.assembler = self.assembler;
        project.build.case_sensitive = self.case_sensitive;
        project.build.acme_dialect = self.acme_dialect.clone();
        project.build.disk = self.disk;
        project.build.tape = self.tape;
        project.build.cartridge = self.cartridge;
        project.config.video = self.video;
        project.config.machine = (self.machine != Machine::C64).then_some(self.machine);
        project.config.sid_model = self.sid_model;
        project.config.ram = (self.machine == Machine::C16 && self.ram != 16).then_some(self.ram);
        project.config.drive = (self.machine.has_ted() && self.drive == 1551).then_some(1551);
        project.save_config()?;
        project.save_build()
    }
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(title).strong());
    ui.separator();
}

/// The assemblers, each with what it implies.
pub fn assembler_choice(ui: &mut Ui, kind: &mut AssemblerKind) {
    for (value, label, help) in [
        (
            AssemblerKind::KernalKompiler,
            "KernalKompiler",
            tr!("Built-in assembler, no installation required. Subset of the KickAss syntax."),
        ),
        (
            AssemblerKind::KickAss,
            "KickAss",
            tr!("Macros, loops, scripts… Requires Java and KickAss.jar."),
        ),
        (
            AssemblerKind::Tass,
            "64tass",
            tr!("Turbo Assembler syntax, macros, scopes, sections. Requires the program 64tass."),
        ),
        (
            AssemblerKind::Acme,
            "ACME",
            tr!("ACME syntax, macros, zones, loops. Requires the program ACME."),
        ),
    ] {
        ui.radio_value(kind, value, label);
        ui.indent(label, |ui| ui.label(RichText::new(help).small().weak()));
    }
}

/// Assembler and BASIC files of the project, relative to its root.
fn add_sources(project: &Project, nodes: &[TreeNode], out: &mut Vec<String>) {
    for node in nodes {
        if let Some(children) = &node.children {
            add_sources(project, children, out);
        } else if crate::project::is_main_source(&node.path) {
            out.push(project.relative_name(&node.path));
        }
    }
}
