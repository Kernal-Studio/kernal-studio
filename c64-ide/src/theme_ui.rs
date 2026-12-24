//! Settings page that sets the editor theme: list of the
//! built-in and saved themes, one picker per color, saving under a name in
//! `~/.config/kernal-studio/themes/`.
//!
//! The pickers are what counts: choosing a theme in the list only fills
//! them; the IDE shows the colors of the pickers live, and Apply / OK write
//! them to `c64.toml`.

use std::path::{Path, PathBuf};

use c64_i18n::tr;
use egui::{Color32, RichText, Ui};

use crate::theme::{self, EDITOR_SLOTS, EditorColor, Theme};

pub struct ThemeEditor {
    /// Colors of the pickers (and name of the theme they come from).
    pub current: Theme,
    /// Theme written in `c64.toml`.
    saved: Theme,
    /// Theme chosen in the list (colors restored by ↺).
    base: Option<Theme>,
    /// Name to save under.
    name: String,
    /// Hexadecimal input of each color.
    hex: Vec<String>,
    user: Vec<(Theme, PathBuf)>,
    load_errors: Vec<String>,
    /// Result of saving or deleting, and whether it is an error.
    message: Option<(String, bool)>,
    /// The same for the last import, shown under the list.
    import_message: Option<(String, bool)>,
}

impl ThemeEditor {
    pub fn new() -> Self {
        let t = theme::default_theme();
        Self {
            current: t.clone(),
            saved: t,
            base: None,
            name: String::new(),
            hex: Vec::new(),
            user: Vec::new(),
            load_errors: Vec::new(),
            message: None,
            import_message: None,
        }
    }

    /// Reads again the theme of `c64.toml` and the saved themes.
    pub fn open(&mut self, path: &Path) {
        self.saved = crate::config::read_theme(path);
        self.current = self.saved.clone();
        self.reload_user();
        self.base = self
            .all()
            .into_iter()
            .find(|t| t.name == self.current.name && t.same_colors(&self.current));
        self.name = if theme::is_builtin_name(&self.current.name) {
            String::new()
        } else {
            self.current.name.clone()
        };
        self.message = None;
        self.import_message = None;
        self.sync_hex();
    }

    fn reload_user(&mut self) {
        (self.user, self.load_errors) = match crate::config::themes_dir() {
            Some(dir) => theme::load_user(&dir),
            None => Default::default(),
        };
    }

    fn sync_hex(&mut self) {
        self.hex = self
            .current
            .colors
            .iter()
            .map(|&c| theme::to_hex(c))
            .collect();
    }

    /// Built-in then saved themes.
    fn all(&self) -> Vec<Theme> {
        let mut all = theme::builtins();
        all.extend(self.user.iter().map(|(t, _)| t.clone()));
        all
    }

    pub fn changed(&self) -> bool {
        self.current != self.saved
    }

    pub fn revert(&mut self) {
        self.current = self.saved.clone();
        self.sync_hex();
    }

    pub fn mark_saved(&mut self) {
        self.saved = self.current.clone();
    }

    fn choose(&mut self, t: Theme) {
        self.name = if theme::is_builtin_name(&t.name) {
            String::new()
        } else {
            t.name.clone()
        };
        self.current = t.clone();
        self.base = Some(t);
        self.message = None;
        self.import_message = None;
        self.sync_hex();
    }

    /// Content of the page.
    pub fn show(&mut self, ui: &mut Ui) {
        self.chooser(ui);
        self.colors(ui);
        super_section(ui, tr!("Preview"), None);
        indented(ui, |ui| editor_preview(ui, &self.current));
        self.save_section(ui);
    }

    fn chooser(&mut self, ui: &mut Ui) {
        super_section(
            ui,
            tr!("Theme"),
            Some(tr!(
                "Theme of the code editor. Its colors can be customised below."
            )),
        );
        let modified = self
            .base
            .as_ref()
            .is_none_or(|b| !b.same_colors(&self.current));
        let shown = if modified {
            tr!("{name} (modified)", name = self.current.display_name())
        } else {
            self.current.display_name().to_owned()
        };
        let mut chosen = None;
        let mut file = None;
        let themes_dir = crate::config::themes_dir();
        indented(ui, |ui| {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("theme-choice")
                    .width(280.0)
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        ui.label(RichText::new(tr!("Built-in")).weak().small());
                        for t in theme::builtins() {
                            let on = !modified && self.current.name == t.name;
                            if ui.selectable_label(on, t.display_name()).clicked() {
                                chosen = Some(t);
                            }
                        }
                        if !self.user.is_empty() {
                            ui.separator();
                            ui.label(RichText::new(tr!("My themes")).weak().small());
                            for (t, path) in &self.user {
                                let on = !modified && self.current.name == t.name;
                                if ui
                                    .selectable_label(on, t.display_name())
                                    .on_hover_text(path.display().to_string())
                                    .clicked()
                                {
                                    chosen = Some(t.clone());
                                }
                            }
                        }
                    });
                if ui
                    .add_enabled(themes_dir.is_some(), egui::Button::new(tr!("Import…")))
                    .on_hover_text(tr!(
                        "Add a Kernal Studio theme file (.toml) to \"My themes\""
                    ))
                    .clicked()
                {
                    file = crate::centering::file_dialog()
                        .set_title(tr!("Import an editor theme"))
                        .add_filter(tr!("Editor theme"), &["toml"])
                        .pick_file();
                }
            });
            if let Some((msg, error)) = &self.import_message {
                message(ui, msg, *error);
            }
            for e in &self.load_errors {
                let color = ui.visuals().error_fg_color;
                let image = crate::icons::symbol_image(ui, crate::icons::Symbol::Cross, color);
                let text = RichText::new(tr!("Unreadable theme: {error}", error = e)).color(color);
                ui.add(egui::WidgetAtom::new((image, text)));
            }
        });
        if let Some(t) = chosen {
            self.choose(t);
        }
        if let (Some(file), Some(dir)) = (file, themes_dir) {
            match theme::import(&dir, &file) {
                Ok(t) => {
                    let name = t.display_name().to_owned();
                    self.reload_user();
                    self.choose(t);
                    self.import_message =
                        Some((tr!("Theme \"{name}\" imported.", name = name), false));
                }
                Err(e) => self.import_message = Some((e, true)),
            }
        }
    }

    fn colors(&mut self, ui: &mut Ui) {
        let slots = EDITOR_SLOTS;
        let mut groups: Vec<&str> = Vec::new();
        for s in slots {
            if !groups.contains(&s.group) {
                groups.push(s.group);
            }
        }
        for group in groups {
            super_section(ui, c64_i18n::translate(group), None);
            indented(ui, |ui| {
                egui::Grid::new(("theme-colors", group))
                    .num_columns(4)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        for (i, s) in slots.iter().enumerate().filter(|(_, s)| s.group == group) {
                            // Fixed width: the groups stay aligned.
                            ui.allocate_ui_with_layout(
                                egui::vec2(LABEL_WIDTH, ui.spacing().interact_size.y),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_min_width(LABEL_WIDTH);
                                    ui.label(tr!("{label}:", label = c64_i18n::translate(s.label)));
                                },
                            );
                            let color = &mut self.current.colors[i];
                            let mut rgb = [color.r(), color.g(), color.b()];
                            if ui.color_edit_button_srgb(&mut rgb).changed() {
                                *color = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                                self.hex[i] = theme::to_hex(*color);
                            }
                            let r = ui.add_sized(
                                egui::vec2(84.0, ui.spacing().interact_size.y),
                                egui::TextEdit::singleline(&mut self.hex[i])
                                    .font(egui::TextStyle::Monospace),
                            );
                            match theme::parse_hex(&self.hex[i]) {
                                Some(c) if r.changed() => *color = c,
                                Some(c) if c == *color => {}
                                // Incomplete input: kept while typing.
                                _ if !r.has_focus() => self.hex[i] = theme::to_hex(*color),
                                _ => {}
                            }
                            let original = self.base.as_ref().map(|b| b.colors[i]);
                            let differs = original.is_some_and(|o| o != *color);
                            if ui
                                .add_enabled_ui(differs, |ui| {
                                    crate::icons::symbol_button(ui, crate::icons::Symbol::Undo)
                                })
                                .inner
                                .on_hover_text(tr!("Restore the color of the theme"))
                                .clicked()
                                && let Some(o) = original
                            {
                                *color = o;
                                self.hex[i] = theme::to_hex(o);
                            }
                            ui.end_row();
                        }
                    });
            });
        }
    }

    fn save_section(&mut self, ui: &mut Ui) {
        let dir = crate::config::themes_dir();
        let shown = dir.as_ref().map_or_else(
            || tr!("(configuration folder not found)").to_owned(),
            |d| theme::user_dir(d).display().to_string(),
        );
        super_section(
            ui,
            tr!("Save the theme"),
            Some(&tr!("Themes are saved in {path}.", path = shown)),
        );
        indented(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(tr!("Name:"));
                ui.add(
                    egui::TextEdit::singleline(&mut self.name)
                        .hint_text(tr!("My theme"))
                        .desired_width(220.0),
                );
                let can = dir.is_some() && !self.name.trim().is_empty();
                if ui
                    .add_enabled(can, egui::Button::new(tr!("Save")))
                    .clicked()
                    && let Some(dir) = &dir
                {
                    let t = Theme {
                        name: self.name.trim().to_owned(),
                        ..self.current.clone()
                    };
                    match theme::save_user(dir, &t) {
                        Ok(p) => {
                            self.message =
                                Some((tr!("Saved in {path}.", path = p.display()), false));
                            self.current.name = t.name.clone();
                            self.base = Some(t);
                            self.reload_user();
                        }
                        Err(e) => self.message = Some((e, true)),
                    }
                }
                let existing = self
                    .user
                    .iter()
                    .find(|(t, _)| theme::same_name(&t.name, &self.name))
                    .map(|(_, p)| p.clone());
                if let Some(path) = existing
                    && ui
                        .button(tr!("Delete theme"))
                        .on_hover_text(tr!("Move the theme to the trash"))
                        .clicked()
                {
                    match trash::delete(&path) {
                        Ok(()) => {
                            self.message = Some((
                                tr!("{path} moved to the trash.", path = path.display()),
                                false,
                            ));
                            self.base = None;
                            self.reload_user();
                        }
                        Err(e) => {
                            self.message = Some((
                                tr!(
                                    "Cannot delete {path}: {error}",
                                    path = path.display(),
                                    error = e
                                ),
                                true,
                            ));
                        }
                    }
                }
            });
            if theme::is_builtin_name(&self.name) {
                hint(
                    ui,
                    tr!("This is the name of a built-in theme: choose another one."),
                );
            } else if self
                .user
                .iter()
                .any(|(t, _)| theme::same_name(&t.name, &self.name))
            {
                hint(
                    ui,
                    tr!("A theme with this name already exists and will be replaced."),
                );
            }
            if let Some((msg, error)) = &self.message {
                message(ui, msg, *error);
            }
        });
    }
}

fn message(ui: &mut Ui, text: &str, error: bool) {
    let color = if error {
        ui.visuals().error_fg_color
    } else {
        theme::success_color()
    };
    ui.colored_label(color, text);
}

/// Width of the color labels.
const LABEL_WIDTH: f32 = 230.0;

/// Sample program of the preview.
const SAMPLE: &str = "\
// Blinking border
#import \"macros.asm\"
.const BORDER = $d020
start:  lda #BLACK
        sta BORDER
!loop:  inc $d021
        lax $fb
        bne !loop-
        .for (var i=0; i<2; i++) { nop }
        .byte round(sin(PI))
msg:    .text \"HELLO\"";

const SAMPLE_BASIC: &str = "10 PRINT \"HELLO\"\n20 GOTO 10";

/// Sample code with the colors of the editor: line numbers, KickAss and
/// BASIC syntax, selection and cursor.
fn editor_preview(ui: &mut Ui, t: &Theme) {
    use crate::highlight::{Language, layout_job};
    let font = egui::FontId::monospace(13.0);
    egui::Frame::new()
        .fill(t.editor(EditorColor::Background))
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .inner_margin(egui::Margin::same(8))
        .corner_radius(4.0)
        .show(ui, |ui| {
            ui.set_min_width(520.0);
            let mut job = layout_job(SAMPLE, Language::KickAss, font.clone(), |k| t.token(k));
            job.append("\n        ", 0.0, Default::default());
            job.append(
                tr!("selected text"),
                0.0,
                egui::TextFormat {
                    font_id: font.clone(),
                    color: t.editor(EditorColor::Text),
                    background: t.editor(EditorColor::Selection),
                    ..Default::default()
                },
            );
            job.append(
                "▏",
                0.0,
                egui::TextFormat::simple(font.clone(), t.editor(EditorColor::Cursor)),
            );
            let basic = layout_job(SAMPLE_BASIC, Language::Basic, font.clone(), |k| t.token(k));
            let lines = SAMPLE.lines().count() + 1;
            let numbers: String = (1..=lines).map(|n| format!("{n:>2}\n")).collect();
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                ui.label(
                    RichText::new(numbers.trim_end())
                        .font(font.clone())
                        .color(t.editor(EditorColor::LineNumbers)),
                );
                ui.vertical(|ui| {
                    ui.label(job);
                    ui.add_space(8.0);
                    ui.label(basic);
                });
            });
        });
}

fn super_section(ui: &mut Ui, title: &str, description: Option<&str>) {
    crate::settings_ui::section(ui, title, description);
}

fn indented(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    crate::settings_ui::indented(ui, add);
}

fn hint(ui: &mut Ui, text: &str) {
    crate::settings_ui::hint(ui, text);
}
