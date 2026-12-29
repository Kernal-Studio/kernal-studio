//! egui application: menus, project tree, tabs and editor.

mod actions;
mod complete;
mod debug;
mod dialogs;
mod editor;
mod files;
mod gutter;
mod help;
mod links;
mod menus;
mod panes;
mod projects;
mod recovery;
mod search;
mod shortcuts;
mod tabs;
#[cfg(test)]
mod tests;
mod toolbar;
mod tree;
mod view_state;

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use c64_i18n::tr;
use egui::{
    Align, Color32, FontId, Key, KeyboardShortcut, Layout, Modifiers, Rect, Response, RichText,
    Sense, Stroke, TextBuffer, Ui, Vec2,
};

use crate::about_ui::{AboutEvent, AboutWindow};
use crate::areas::{AreaId, Areas, Axis, DocId, GAP};
use crate::asset_ui::{self, AssetEditor};
use c64_toolchain::Assembler;
use c64_toolchain::package::Packaging;

use crate::breakpoints::{Breakpoints, SavedDebug};
use crate::compile::CompilePanel;
use crate::config::{self, Config};
use crate::diff::{Hunk, HunkKind};
use crate::document::{DiskChange, DiskCheck, Document};
use crate::emu_ui::{EmuAction, EmuView};
use crate::emulator::{AccessKind, Command, HitKey, StepKind, TapeKey};
use crate::find::{self, FindBar};
use crate::fonts::Fonts;
use crate::git_ui::{GitEvent, GitView};
use crate::help_ui::{HelpEvent, HelpTab};
use crate::highlight::{self, Language};
use crate::layout::{self, Pane, Place};
use crate::menu::{Item, Menu, Pic};
use crate::new_file::FileKind;
use crate::program_ui::{self, Loaded, ProgramPicker};
use crate::project::{self, AssemblerKind, Project, ProjectKind, TreeNode};
use crate::project_settings_ui::{Outcome, ProjectSettings, assembler_choice};
use crate::saved_folds::SavedFolds;
use crate::session::{self, SavedArea, SavedTab, Session};
use crate::source_symbols::{self, Source};
use crate::theme::{self, EditorColor, Theme};
use crate::toolbar::ToolbarGroup;
use c64_core::tape::Wind;

use actions::*;
use dialogs::*;
use editor::*;
use links::*;
use menus::*;
use projects::*;
use search::*;
use shortcuts::*;
use tabs::*;
use tree::*;

const APP_NAME: &str = "Kernal Studio";

pub struct IdeApp {
    project: Option<Project>,
    tree: Vec<TreeNode>,
    /// Open documents. Their tabs are in `areas`, each in one or more.
    docs: Vec<Document>,
    areas: Areas,
    dialog: Option<Dialog>,
    status: Option<(String, bool)>,
    cursor: Option<(usize, usize)>,
    /// Fonts of the editor and of the documentation, from `c64.toml`.
    fonts: Fonts,
    /// Fonts given to egui.
    applied_fonts: Option<Fonts>,
    /// Size of the text of the editor: the one of the settings, then zoomed.
    font_size: f32,
    allow_quit: bool,
    /// Give focus to the editor on the next frame (tab change).
    focus_editor: bool,
    title: String,
    actions: Vec<Action>,
    emu: EmuView,
    emu_actions: Vec<EmuAction>,
    /// The rewind key is held.
    rewinding: bool,
    snapshots: crate::snapshots_ui::SnapshotsView,
    compile: CompilePanel,
    /// Errors and warnings of the last build, for the files opened later.
    build_marks: Vec<Arc<crate::build_marks::FileMarks>>,
    /// Position where to put the editor cursor on the next frame.
    pending_goto: Option<(usize, usize)>,
    /// Characters to select in the editor on the next frame (search result).
    pending_select: Option<std::ops::Range<usize>>,
    /// Last search result selected: egui reduces a selection to its end when
    /// the editor does not have the focus.
    selected_result: Option<std::ops::Range<usize>>,
    /// Find, replace and go to line.
    find: FindBar,
    finder: crate::finder::Finder,
    bps: Breakpoints,
    /// Folded blocks of the files of the project.
    folds: SavedFolds,
    /// Editor view of the project as last read or written (decision 0040).
    session: Option<Session>,
    /// Unsaved changes kept safe from a crash (decision 0050).
    recovery: crate::recovery::Recovery,
    /// Time of the last look at the changes of the view.
    last_session_check: f64,
    /// Watched variables (saved with the project).
    watches: Vec<String>,
    watch_input: String,
    watches_unsaved: bool,
    /// Memory breakpoint being typed in the Breakpoints panel.
    memory_break_text: String,
    memory_break_kind: AccessKind,
    /// Last emulator stop followed in the editor.
    last_stop_id: u64,
    /// Machine idle on the previous frame: when it stops, the editing profile
    /// comes back.
    last_idle: bool,
    /// Time of the last look at the files on disk (decision 0038).
    last_disk_check: f64,
    /// Profile (its egui id) and panels in windows of the previous frame.
    shown_windows: (Option<egui::Id>, Vec<Pane>),
    /// C64 screen open at the end of the previous frame (and shown profile):
    /// closing it stops the emulation.
    screen_seen: Option<(u64, bool)>,
    /// CHARGEN ROM (import in the font editor), read at startup.
    chargen: Option<Vec<u8>>,
    settings: crate::settings_ui::SettingsWindow,
    calc: crate::calc::CalcWindow,
    about: AboutWindow,
    /// The manuals; the documentation tabs are in `docs`.
    help: crate::help_ui::Docs,
    hover: Option<HoverHelp>,
    /// Definitions of the other sources of the project, read while Ctrl is
    /// held over a name of the editor.
    link_sources: Option<Vec<Source>>,
    /// Words suggested while typing (decision 0052).
    completion: crate::completion::Completion,
    project_names: complete::ProjectNames,
    /// Where the names of the other KickAss files are defined, read while
    /// Ctrl is held (decision 0036): path, text, places.
    definition_sources: Option<Vec<DefinitionSource>>,
    /// Document `link_sources` and `definition_sources` were read for.
    link_doc: Option<DocId>,
    /// Places left by "go to definition", for "go back": file and character.
    back: Vec<(PathBuf, usize)>,
    /// Recently opened projects (`[ide]` section of `c64.toml`).
    recent: Vec<PathBuf>,
    /// Recent project to open once the changes are dealt with.
    pending_open: Option<PathBuf>,
    /// Panels shown in the side bars, by mode.
    layout: layout::Layout,
    /// Git repository of the project.
    git: GitView,
    git_events: Vec<GitEvent>,
    hunk_popup: Option<HunkPopup>,
    /// Look of the interface (`[ide] appearance` and `accent` in
    /// `c64.toml`).
    look: crate::theme::Look,
    title_bar: crate::title_bar::TitleBar,
    /// Groups of toolbar icons hidden in the settings.
    toolbar_hidden: Vec<ToolbarGroup>,
    /// Default video standard (`[emulator] video` of `c64.toml`).
    default_video: c64_core::VideoStandard,
    /// Default SID model of `c64.toml` (decision 0010).
    default_sid: c64_core::sid::SidModel,
    /// CRT effect of the emulated screens (`[crt]` of `c64.toml`, decision 0051).
    crt: crate::crt::Crt,
    /// Colour theme of the code editor (`[editor_theme]` of `c64.toml`).
    editor_theme: Theme,
    /// Look applied to the egui visuals.
    applied_ui: Option<crate::theme::Look>,
    /// Program given at startup, run once no dialog is open.
    opened_program: Option<PathBuf>,
    /// Launcher to offer once no other dialog is open.
    offered_launcher: Option<crate::launcher::Launcher>,
}

impl IdeApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        path: Option<PathBuf>,
        config_path: PathBuf,
    ) -> Self {
        crate::crt::init(cc.wgpu_render_state.as_ref());
        let mut app = Self {
            project: None,
            tree: Vec::new(),
            docs: Vec::new(),
            areas: Areas::default(),
            dialog: None,
            status: None,
            cursor: None,
            fonts: Default::default(),
            applied_fonts: None,
            font_size: crate::fonts::DEFAULT_EDITOR_SIZE.into(),
            allow_quit: false,
            focus_editor: false,
            title: String::new(),
            actions: Vec::new(),
            emu: EmuView::new(&cc.egui_ctx, config_path),
            emu_actions: Vec::new(),
            rewinding: false,
            snapshots: Default::default(),
            compile: CompilePanel::new(),
            build_marks: Vec::new(),
            pending_goto: None,
            pending_select: None,
            selected_result: None,
            find: Default::default(),
            finder: Default::default(),
            bps: Breakpoints::default(),
            folds: SavedFolds::default(),
            session: None,
            recovery: crate::recovery::Recovery::new(config::recovery_dir()),
            last_session_check: 0.0,
            watches: Vec::new(),
            watch_input: String::new(),
            watches_unsaved: false,
            memory_break_text: String::new(),
            memory_break_kind: AccessKind::Write,
            last_stop_id: 0,
            last_idle: true,
            last_disk_check: 0.0,
            shown_windows: (None, Vec::new()),
            screen_seen: None,
            chargen: None,
            settings: Default::default(),
            calc: Default::default(),
            about: Default::default(),
            help: Default::default(),
            hover: None,
            link_sources: None,
            completion: Default::default(),
            project_names: Default::default(),
            definition_sources: None,
            link_doc: None,
            back: Vec::new(),
            recent: Vec::new(),
            pending_open: None,
            layout: Default::default(),
            git: Default::default(),
            git_events: Vec::new(),
            hunk_popup: None,
            look: Default::default(),
            title_bar: crate::title_bar::TitleBar::new(false),
            toolbar_hidden: Vec::new(),
            default_video: c64_core::VideoStandard::Pal,
            default_sid: Default::default(),
            crt: Default::default(),
            editor_theme: crate::theme::default_theme(),
            applied_ui: None,
            offered_launcher: None,
            opened_program: None,
        };
        app.look = config::read_look(app.emu.config_path());
        // The window was created with this setting (main.rs).
        app.title_bar = crate::title_bar::TitleBar::new(app.look.integrated_title_bar);
        app.toolbar_hidden = config::read_toolbar_hidden(app.emu.config_path());
        app.default_video = config::read_video(app.emu.config_path());
        app.default_sid = config::read_sid_model(app.emu.config_path());
        app.crt = config::read_crt(app.emu.config_path());
        app.editor_theme = config::read_theme(app.emu.config_path());
        app.apply_ui_theme(&cc.egui_ctx);
        app.fonts = config::read_fonts(app.emu.config_path());
        app.apply_fonts(&cc.egui_ctx);
        app.recent = config::read_recent(app.emu.config_path());
        app.help
            .set_recent(config::read_recent_docs(app.emu.config_path()));
        app.layout = config::read_layout(app.emu.config_path());
        app.about.start(
            &cc.egui_ctx,
            config::read_check_updates(app.emu.config_path()),
        );
        app.load_chargen();
        crate::indent::set_tab_width(config::read_tab_width(app.emu.config_path()));
        app.completion.automatic = config::read_completion(app.emu.config_path());
        // Project or file from the command line, otherwise the last project opened.
        let path = path.or_else(|| app.recent.first().filter(|p| p.is_dir()).cloned());
        if let Some(path) = path {
            let settings = path
                .parent()
                .is_some_and(|dir| dir.ends_with(crate::project_dir::DIR));
            if path.is_file() && !settings {
                let file = c64_toolchain::system::canonicalize(&path).unwrap_or(path);
                app.open_argument(&cc.egui_ctx, file);
            } else {
                app.open_project(&cc.egui_ctx, &path);
            }
        }
        if app.project.is_none() {
            app.offer_recovery();
        }
        app.start_launcher();
        app.apply_video();
        app.apply_sid_model();
        app
    }

    /// Is a dialog or the Settings window open? The rest of the IDE then
    /// takes neither the shortcuts nor the keyboard.
    fn is_blocked(&self) -> bool {
        self.dialog.is_some() || self.settings.open
    }

    /// Shown look and editor theme: those of the Settings while they are
    /// being adjusted, otherwise those of `c64.toml`.
    fn shown_themes(&self) -> (crate::theme::Look, &Theme) {
        self.settings
            .preview_themes()
            .unwrap_or((self.look, &self.editor_theme))
    }

    /// Applies the shown look if it changed.
    fn apply_ui_theme(&mut self, ctx: &egui::Context) {
        let look = self.shown_themes().0;
        if self.applied_ui != Some(look) {
            crate::theme::apply_ui(ctx, &look);
            self.title_bar.apply(ctx, look.integrated_title_bar);
            self.applied_ui = Some(look);
            ctx.request_repaint();
        }
    }

    /// Shown fonts: those of the Settings while they are being adjusted,
    /// otherwise those of `c64.toml`.
    fn shown_fonts(&self) -> &Fonts {
        self.settings.preview_fonts().unwrap_or(&self.fonts)
    }

    /// Follows the shown fonts. The zoom of the editor is kept until its size
    /// changes in the settings.
    fn apply_fonts(&mut self, ctx: &egui::Context) {
        let fonts = self.shown_fonts();
        let applied = self.applied_fonts.as_ref();
        if applied == Some(fonts) {
            return;
        }
        let fonts = fonts.clone();
        if applied.is_none_or(|a| {
            a.editor.family != fonts.editor.family || a.docs.family != fonts.docs.family
        }) {
            crate::fonts::install(ctx, &fonts);
        }
        if applied.is_none_or(|a| a.editor.size != fonts.editor.size) {
            self.font_size = fonts.editor.size.into();
        }
        self.help.text_size = fonts.docs.size;
        self.applied_fonts = Some(fonts);
        ctx.request_repaint();
    }

    /// Chooses an editor theme from the View menu and writes it to
    /// `c64.toml`.
    fn set_theme(&mut self, theme: Theme) {
        let r = config::write_theme(self.emu.config_path(), &theme);
        let name = theme.display_name().to_owned();
        self.editor_theme = theme;
        match r {
            Ok(()) => self.info(tr!("Theme \"{name}\" selected.", name = name)),
            Err(e) => self.error(e),
        }
    }

    fn info(&mut self, msg: impl Into<String>) {
        self.status = Some((msg.into(), false));
    }

    fn error(&mut self, msg: impl Into<String>) {
        self.status = Some((msg.into(), true));
    }

    /// CHARGEN of `c64.toml` for the font and sprite editors.
    fn load_chargen(&mut self) {
        self.chargen = Config::load(self.emu.config_path())
            .ok()
            .and_then(|c| c.roms.chargen)
            .and_then(|p| std::fs::read(p).ok())
            .filter(|d| d.len() == c64_core::memory::CHARGEN_SIZE);
        self.emu.set_chargen(self.chargen.clone());
        let kernal = Config::load(self.emu.config_path())
            .ok()
            .and_then(|c| c.roms.kernal)
            .and_then(|p| std::fs::read(p).ok());
        self.emu.set_kernal(kernal.as_deref());
    }

    /// Shows the result of a build, and runs the program if asked.
    fn build_finished(&mut self, done: crate::compile::Finished) {
        self.status = self.compile.summary();
        self.build_marks = done.marks;
        for doc in &mut self.docs {
            doc.set_marks(crate::build_marks::of_file(&self.build_marks, &doc.path));
        }
        if done.prg.is_none() {
            // Failure: show the errors.
            self.layout.set_open(Pane::Compiler, true);
        } else {
            self.emu.set_symbols(symbol_table(&done.symbols));
            self.bps.set_debug(done.debug);
            // A new program: its breakpoints count from zero.
            self.emu.send(Command::ResetHits);
            // Before the launch: the program must be able to stop right away.
            self.sync_breakpoints();
        }
        if done.run_after
            && let Some(prg) = done.prg
        {
            match std::fs::read(&prg) {
                Ok(bytes) => self.emu.send(Command::RunPrg(bytes)),
                Err(e) => self.error(tr!(
                    "Cannot read {file}: {error}",
                    file = prg.display(),
                    error = e
                )),
            }
        }
    }

    /// Menus, toolbar, side bars, docked panels, then the editor view in what is left.
    fn panels(&mut self, ui: &mut Ui, now: f64) {
        egui::Panel::top("menu")
            .frame(
                egui::Frame::side_top_panel(ui.style()).inner_margin(egui::Margin::symmetric(
                    MENU_MARGIN.x as i8,
                    MENU_MARGIN.y as i8,
                )),
            )
            .show(ui, |ui| self.menu_bar(ui));
        // Same margin above and below the buttons.
        egui::Panel::top("toolbar")
            .frame(
                egui::Frame::side_top_panel(ui.style())
                    .inner_margin(egui::Margin::symmetric(10, 6)),
            )
            .show(ui, |ui| self.toolbar(ui));
        if self.emu.has_crashed() {
            egui::Panel::top("emulator-crash")
                .frame(
                    egui::Frame::side_top_panel(ui.style())
                        .inner_margin(egui::Margin::symmetric(10, 6)),
                )
                .show(ui, |ui| self.crash_bar(ui));
        }
        egui::Panel::bottom("status")
            .frame(
                egui::Frame::side_top_panel(ui.style())
                    .inner_margin(egui::Margin::symmetric(10, 4)),
            )
            .show(ui, |ui| self.status_bar(ui));
        // Compiler badge: running, error or success.
        let compile_badge = if self.compile.is_busy() {
            Some(ui.visuals().warn_fg_color)
        } else {
            self.compile.summary().map(|(_, error)| {
                if error {
                    ui.visuals().error_fg_color
                } else {
                    crate::theme::success_color()
                }
            })
        };
        let git_badge = self.git.badge();
        let badge = |p: Pane| match p {
            Pane::Compiler => compile_badge,
            Pane::Git => git_badge,
            _ => None,
        };
        let pid = self.layout.profile().id;
        egui::Panel::left("activity-left")
            .resizable(false)
            .exact_size(40.0)
            .show(ui, |ui| layout::left_bar(ui, &mut self.layout, &badge));
        egui::Panel::right("activity-right")
            .resizable(false)
            .exact_size(40.0)
            .show(ui, |ui| layout::right_bar(ui, &mut self.layout, &badge));
        if !self.layout.docked(Place::Left).is_empty() {
            egui::Panel::left(("dock-left", pid))
                .resizable(true)
                .default_size(280.0)
                .show(ui, |ui| self.dock(ui, Place::Left, now));
        }
        if !self.layout.docked(Place::Right).is_empty() {
            egui::Panel::right(("dock-right", pid))
                .resizable(true)
                .default_size(420.0)
                .show(ui, |ui| self.dock(ui, Place::Right, now));
        }
        // Under the editor only, between the two side bars.
        if !self.layout.docked(Place::Bottom).is_empty() {
            egui::Panel::bottom(("dock-bottom", pid))
                .resizable(true)
                .default_size(240.0)
                .show(ui, |ui| self.dock(ui, Place::Bottom, now));
        }
        // Fading highlight: repaint while it is visible.
        if self.emu.is_running() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(50));
        }

        // Each area has the margins of the panel.
        egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(ui.style()).inner_margin(0))
            .show(ui, |ui| self.areas_view(ui));
    }

    /// Applies the settings just saved, without a restart.
    fn settings_saved(&mut self, saved: crate::settings_ui::Saved) {
        self.look = config::read_look(self.emu.config_path());
        self.fonts = config::read_fonts(self.emu.config_path());
        self.toolbar_hidden = config::read_toolbar_hidden(self.emu.config_path());
        self.editor_theme = config::read_theme(self.emu.config_path());
        self.crt = config::read_crt(self.emu.config_path());
        // KickAss and Java are read again at each build; the ROMs and the
        // editors' CHARGEN are reloaded here.
        self.load_chargen();
        crate::indent::set_tab_width(config::read_tab_width(self.emu.config_path()));
        self.completion.automatic = config::read_completion(self.emu.config_path());
        if saved.sid_changed {
            self.default_sid = config::read_sid_model(self.emu.config_path());
            self.apply_sid_model();
        }
        if saved.video_changed {
            self.default_video = config::read_video(self.emu.config_path());
            if self
                .project
                .as_ref()
                .is_none_or(|p| p.config.video.is_none())
            {
                self.apply_video();
            }
        }
        if saved.roms_changed {
            self.status = self.emu.reload_roms();
        }
        if let Some(keyboard) = saved.keyboard {
            self.emu.apply_keyboard(keyboard);
        }
        if let Some((keys, pad, autofire_rate)) = saved.joystick {
            let settings = crate::joystick::JoystickSettings {
                keys,
                pad,
                autofire_rate,
                ..self.emu.joystick_settings().clone()
            };
            self.emu.apply_joystick(settings);
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let mut title = APP_NAME.to_owned();
        if let Some(p) = &self.project {
            title = format!("{} — {title}", p.config.name);
        }
        if let Some(doc) = self.active().and_then(|a| self.docs.get(a)) {
            let dirty = if doc.is_dirty() { "● " } else { "" };
            title = format!("{dirty}{} — {title}", tab_title(doc, &self.help));
        }
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

impl eframe::App for IdeApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        // Only the main window has this title bar.
        if input.viewport_id == egui::ViewportId::ROOT {
            self.title_bar.release_grab(input, ctx.pointer_latest_pos());
        }
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        crate::centering::update_main_window(&ctx, frame);
        // A .bas file of a C128 project is BASIC 7.0 (decision 0021), of a
        // C16 or Plus/4 project BASIC 3.5 (decision 0022); a .asm file has
        // the syntax of the assembler of the project (decision 0056).
        let (machine, assembler) = (self.project_machine(), self.project_assembler());
        let main_folder = self.main_folder();
        for doc in &mut self.docs {
            doc.follow_project(machine, assembler, main_folder.as_deref());
        }
        self.apply_ui_theme(&ctx);
        self.apply_fonts(&ctx);

        // Closing the window: ask if files are modified.
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_quit {
            self.save_assets();
            if self.docs.iter().any(Document::is_dirty) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.dialog = Some(Dialog::Unsaved(Guarded::Quit));
            }
        }

        if !self.is_blocked() && !self.finder.is_open() {
            self.handle_shortcuts(&ctx);
        }

        let now = ctx.input(|i| i.time);
        if let Some(msg) = self.emu.update(now) {
            self.status = Some(msg);
        }
        // The panels shown, and the names of some of them, follow the
        // machine emulated and its drive.
        crate::layout::set_machine(self.emu.snapshot().machine);
        self.layout.set_context(self.emu.context());
        self.follow_execution();

        if self.emu.take_debug_request() {
            self.layout.activate_run_profile();
        }
        // Closing the screen stops the emulation: a launch opens it again.
        if self.emu.take_launch_request() {
            self.layout.set_open(Pane::Screen, true);
            // A C128 has its two screens, side by side (decision 0021).
            if self.emu.is_c128() {
                self.layout.set_open(Pane::Screen80, true);
            }
        }
        self.git.tick(now, &mut self.git_events);
        self.watch_disk(&ctx, now);
        if self.git.take_head_changed() {
            self.after_head_change();
        }
        if let Some(done) = self.compile.poll() {
            self.build_finished(done);
        }

        // The Settings show the CRT effect live.
        self.emu
            .set_crt(self.settings.preview_crt().unwrap_or(self.crt));
        // A dialog, the search box or the bar of a crash needs the IDE; a
        // window closed in full screen would open again that way.
        let closing = ctx.input(|i| i.viewport().close_requested());
        if closing || self.is_blocked() || self.finder.is_open() || self.emu.has_crashed() {
            self.emu.leave_full_screen(&ctx);
        }
        self.emu.watch_full_screen(&ctx);
        let full_screen = self.emu.is_full_screen();
        if full_screen {
            let keys = crate::menu::shortcut_text(&ctx, &shortcuts::SC_EMU_FULL_SCREEN);
            self.emu.full_screen_ui(ui, &keys);
        } else {
            self.panels(ui, now);
            // Panels taken out into windows.
            self.pane_windows(&ctx, now);
        }
        self.stop_if_screen_closed();
        if !self.layout.is_open(Pane::Joystick) {
            self.emu.hide_joystick_panel();
        }
        if let Some(msg) = self.emu.finish_screen(&ctx) {
            self.status = Some(msg);
        }
        self.emu.set_sid_scope(self.layout.is_open(Pane::Sid));
        let drive_panels = [Pane::DriveCpu, Pane::DriveDisasm, Pane::DriveMemory];
        self.emu
            .set_drive_debug(drive_panels.iter().any(|&p| self.layout.is_open(p)));
        self.emu.set_vdc_screen(
            self.emu.is_c128()
                && (self.layout.is_open(Pane::Screen80) || self.emu.is_vdc_full_screen()),
        );
        let snapshots = self
            .project
            .as_ref()
            .map(|p| crate::snapshots_ui::folder(&p.root));
        self.emu.set_snapshot_folder(snapshots);
        self.emu.set_history(self.layout.is_open(Pane::History));
        if self.layout.take_dirty()
            && let Err(e) = config::write_layout(self.emu.config_path(), &self.layout)
        {
            self.error(e);
        }
        let keyboard_free =
            !self.is_blocked() && !ctx.egui_wants_keyboard_input() && !self.emu.keyboard_captured();
        if !full_screen {
            self.calc.show(&ctx, keyboard_free);
        }
        match self.about.show(&ctx) {
            None => {}
            Some(AboutEvent::Restart) => self.request(&ctx, Guarded::Restart),
            Some(AboutEvent::CheckAtStart(on)) => {
                if let Err(e) = config::write_check_updates(self.emu.config_path(), on) {
                    self.error(e);
                }
            }
        }
        self.finder(&ctx);
        let (saved, msg) = self
            .settings
            .show(&ctx, self.emu.config_path(), self.emu.gamepads());
        if msg.is_some() {
            self.status = msg;
        }
        // Colours or fonts changed in the Settings: shown on the next frame.
        if self.applied_ui != Some(self.shown_themes().0)
            || self.applied_fonts.as_ref() != Some(self.shown_fonts())
        {
            ctx.request_repaint();
        }
        if let Some(saved) = saved {
            self.settings_saved(saved);
        }
        self.help.update(&ctx);
        if let Some(pages) = self.help.take_recent_changed()
            && let Err(e) = config::write_recent_docs(self.emu.config_path(), pages)
        {
            eprintln!("last documentation pages not saved: {e}");
        }
        if self.settings.take_docs_changed() {
            self.help.reload();
        }
        self.hover_popup(&ctx);
        self.show_hunk_popup(&ctx);
        if self.dialog.is_none()
            && let Some(path) = self.opened_program.take()
        {
            self.run_program(program_ui::read(&path));
        }
        if self.dialog.is_none()
            && let Some(launcher) = self.offered_launcher.take()
        {
            self.dialog = Some(Dialog::AddLauncher(launcher));
        }
        self.dialogs(&ctx);
        self.title_bar.edges(&ctx);
        for event in std::mem::take(&mut self.git_events) {
            match event {
                GitEvent::Status(msg, error) => {
                    if !msg.is_empty() {
                        self.status = Some((msg, error));
                    }
                }
                GitEvent::OpenFile(path) => self.actions.push(Action::OpenFile(path)),
                GitEvent::SaveAll => self.actions.push(Action::SaveAll),
                GitEvent::Bases(bases) => self.take_git_bases(bases),
            }
        }
        if self.git.take_head_changed() {
            self.after_head_change();
        }
        self.apply_emu_actions();
        self.apply_actions(&ctx);
        self.read_git_bases();
        self.git.start_reads(&ctx, now);
        self.sync_breakpoints();
        self.sync_folds();
        if ctx.input(|i| i.viewport().close_requested()) {
            self.save_session(&ctx);
        } else {
            self.watch_session(&ctx, now);
        }
        self.watch_recovery(&ctx, now);
        self.update_title(&ctx);
    }
}

/// Symbol table of the debugger, from the symbols of the build.
pub fn symbol_table(symbols: &[c64_toolchain::Symbol]) -> c64_debug::SymbolTable {
    c64_debug::SymbolTable::new(
        symbols
            .iter()
            .map(|s| (s.name.as_str(), s.value, s.is_label)),
    )
}

/// Is `path` a BASIC source?
fn is_basic_file(path: &Path) -> bool {
    Language::from_path(path) == Language::Basic
}

/// Places of "go back" kept at most.
const MAX_BACK: usize = 50;

/// Colour of the LED of the 1541.
const LED_RED: egui::Color32 = egui::Color32::from_rgb(0xe0, 0x40, 0x30);
