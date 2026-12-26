//! egui application: menus, project tree, tabs and editor.

use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use c64_i18n::tr;
use egui::{
    Align, Align2, Color32, FontId, Key, KeyboardShortcut, Layout, Modifiers, Rect, Response,
    RichText, Sense, Stroke, TextBuffer, Ui, Vec2,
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

const APP_NAME: &str = "Kernal Studio";

/// Margins of the menu bar.
const MENU_MARGIN: egui::Vec2 = egui::vec2(6.0, 4.0);

const SC_SAVE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
const SC_SAVE_ALL: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::S);
const SC_CLOSE_TAB: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::W);
const SC_OPEN_PROJECT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
const SC_NEW_FILE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::N);
const SC_NEXT_TAB: KeyboardShortcut = KeyboardShortcut::new(Modifiers::CTRL, Key::Tab);
const SC_PREV_TAB: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::CTRL.plus(Modifiers::SHIFT), Key::Tab);
const SC_ZOOM_IN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Equals);
const SC_ZOOM_IN_PLUS: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Plus);
const SC_ZOOM_OUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Minus);
const SC_ZOOM_RESET: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Num0);
const SC_EMU_STEP: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F11);
const SC_EMU_STEP_OVER: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F10);
const SC_EMU_STEP_OUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::SHIFT, Key::F11);
/// Steps of the 1541's processor (decision 0033).
const SC_DRIVE_STEP: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::F11);
const SC_DRIVE_STEP_OVER: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::F9);
const SC_EMU_RUN_TO_CURSOR: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::F10);
const SC_EMU_SET_NEXT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::F10);
const SC_TOGGLE_BREAKPOINT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F9);
const SC_EMU_RUN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F8);
const SC_EMU_STOP: KeyboardShortcut = KeyboardShortcut::new(Modifiers::SHIFT, Key::F8);
const SC_BUILD: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F7);
const SC_BUILD_RUN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F5);
// F12: free on the C64 side (F1 to F8 go to it when it has the keyboard).
const SC_QUICK_SAVE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::SHIFT, Key::F12);
const SC_QUICK_LOAD: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F12);
/// Held: goes back in time (decision 0014).
const SC_REWIND: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Backspace);
/// Not Ctrl+F11: XFCE takes Ctrl+F1 to F12 to change workspace.
const SC_FULLSCREEN: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Enter);
const SC_SETTINGS: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Comma);
const SC_HELP: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F1);
const SC_CALC: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F6);
const SC_FOLD: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F4);
const SC_FOLD_ALL: KeyboardShortcut = KeyboardShortcut::new(Modifiers::SHIFT, Key::F4);
const SC_UNFOLD_ALL: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::F4);
const SC_FIND: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::F);
const SC_REPLACE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::H);
/// Ctrl, also on macOS, where Cmd+Space belongs to the system.
const SC_SEARCH: KeyboardShortcut = KeyboardShortcut::new(Modifiers::CTRL, Key::Space);
const SC_FIND_IN_PROJECT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::F);
const SC_REPLACE_IN_PROJECT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::H);
const SC_GO_TO_DEFINITION: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F2);
const SC_GO_BACK: KeyboardShortcut = KeyboardShortcut::new(Modifiers::ALT, Key::ArrowLeft);
const SC_GO_TO_LINE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::G);
const SC_FIND_NEXT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F3);
const SC_FIND_PREVIOUS: KeyboardShortcut = KeyboardShortcut::new(Modifiers::SHIFT, Key::F3);
/// Delay before the help popup shows (seconds).
const HOVER_DELAY: f64 = 0.45;

/// Folding command of the menu and the shortcuts.
#[derive(Clone, Copy)]
enum FoldCommand {
    /// Block of the cursor.
    Toggle,
    FoldAll,
    UnfoldAll,
}

/// Help popup when hovering a word of the editor.
struct HoverHelp {
    area: AreaId,
    path: PathBuf,
    found: crate::help_topic::Found,
    /// Rectangle of the word on screen.
    rect: egui::Rect,
    /// Start of the hover.
    since: f64,
    /// Rectangle of the popup on the previous frame.
    popup: Option<egui::Rect>,
}

/// Changed block of the gutter opened by a click: branch version, and
/// revert to that version.
struct HunkPopup {
    path: PathBuf,
    hunk: Hunk,
    pos: egui::Pos2,
    /// Frame where it was opened (the click that opens it must not close it).
    frame: u64,
}

/// Action asked by the interface, applied at the end of the frame.
enum Action {
    NewProjectDialog,
    OpenProjectDialog,
    OpenRecent(PathBuf),
    ClearRecent,
    CreateProject {
        parent: PathBuf,
        name: String,
        kind: ProjectKind,
        assembler: AssemblerKind,
    },
    ProjectSettings,
    CloseProject,
    OpenFile(PathBuf),
    /// Opens a file and places the cursor (line and column from 1).
    GotoLine(PathBuf, usize, usize),
    /// Opens a file and selects characters of it.
    Select(PathBuf, std::ops::Range<usize>),
    /// Tab `i` takes the version on disk (bar of decision 0038).
    ReloadFromDisk(usize),
    /// Tab `i` keeps its text despite the change on disk.
    KeepMine(usize),
    /// Opens the search box on this tab.
    Search(crate::finder::Tab),
    /// Find in the project box, replacing or not.
    FindInProject {
        replacing: bool,
    },
    /// Replaces the search of the box in these files, except in the lines
    /// given (from 0).
    ReplaceInProject(Vec<(PathBuf, Vec<usize>)>),
    /// Builds the main file of the project, then runs it if asked.
    Build {
        run: bool,
    },
    NewEntryDialog {
        dir: PathBuf,
        is_dir: bool,
    },
    /// Asks for the name of a new file of this kind.
    NewFileDialog {
        dir: PathBuf,
        kind: FileKind,
    },
    CreateEntry {
        dir: PathBuf,
        name: String,
        is_dir: bool,
    },
    SetMain(PathBuf),
    RenameDialog(PathBuf),
    Rename {
        path: PathBuf,
        name: String,
    },
    /// Drag and drop in the Files panel: `path` goes into the folder `dir`.
    Move {
        path: PathBuf,
        dir: PathBuf,
    },
    DeleteDialog(PathBuf),
    /// An asset is deleted with its exports, as the dialog said.
    Delete {
        path: PathBuf,
        exports: Vec<PathBuf>,
    },
    RefreshTree,
    /// Shows a tab of an area.
    Activate(AreaId, DocId),
    CloseTab(AreaId, DocId),
    /// Cuts an area in two, the document in the new half (decision 0040).
    SplitTab(AreaId, DocId, Axis),
    /// Drag and drop of a tab: before the tab at a place, or last.
    MoveTab {
        from: AreaId,
        doc: DocId,
        to: AreaId,
        at: Option<usize>,
    },
    Save(usize),
    SaveAll,
    Quit,
}

/// Action that loses unsaved changes unless the user is asked.
#[derive(Clone, Copy)]
enum Guarded {
    CloseTab(AreaId, DocId),
    CloseProject,
    OpenProjectDialog,
    /// Project from "Recent projects" (path in `pending_open`).
    OpenRecent,
    NewProjectDialog,
    Quit,
    /// Quit, then start the version just installed (decision 0004).
    Restart,
}

enum Dialog {
    NewProject {
        name: String,
        parent: Option<PathBuf>,
        kind: ProjectKind,
        assembler: AssemblerKind,
        error: Option<String>,
    },
    NewEntry {
        dir: PathBuf,
        name: String,
        is_dir: bool,
        /// Gives the title and the extension; `None`: any file, or a folder.
        kind: Option<FileKind>,
        error: Option<String>,
    },
    Rename {
        path: PathBuf,
        name: String,
        error: Option<String>,
    },
    Delete {
        path: PathBuf,
        is_dir: bool,
        /// Exports of an asset, deleted with it.
        exports: Vec<PathBuf>,
        /// Tabs open in this path with unsaved changes.
        unsaved: usize,
    },
    ProjectSettings(ProjectSettings),
    /// Choice of a program in a disk image or a tape archive.
    PickProgram(Box<ProgramPicker>),
    Unsaved(Guarded),
}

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
    /// Colour theme of the code editor (`[editor_theme]` of `c64.toml`).
    editor_theme: Theme,
    /// Look applied to the egui visuals.
    applied_ui: Option<crate::theme::Look>,
}

impl IdeApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        project_path: Option<PathBuf>,
        config_path: PathBuf,
    ) -> Self {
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
            pending_goto: None,
            pending_select: None,
            selected_result: None,
            find: Default::default(),
            finder: Default::default(),
            bps: Breakpoints::default(),
            folds: SavedFolds::default(),
            session: None,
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
            editor_theme: crate::theme::default_theme(),
            applied_ui: None,
        };
        app.look = config::read_look(app.emu.config_path());
        // The window was created with this setting (main.rs).
        app.title_bar = crate::title_bar::TitleBar::new(app.look.integrated_title_bar);
        app.toolbar_hidden = config::read_toolbar_hidden(app.emu.config_path());
        app.default_video = config::read_video(app.emu.config_path());
        app.default_sid = config::read_sid_model(app.emu.config_path());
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
        // Project from the command line, otherwise the last one opened.
        let path = project_path.or_else(|| app.recent.first().filter(|p| p.is_dir()).cloned());
        if let Some(path) = path {
            app.open_project(&cc.egui_ctx, &path);
        }
        app.apply_video();
        app.apply_sid_model();
        app
    }

    // ----------------------------------------------------------------------
    // Operations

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

    /// Submenu of the editor themes: built-in, then saved.
    fn themes_menu(&mut self, m: &mut Menu) {
        let user = config::themes_dir()
            .map(|d| crate::theme::load_user(&d).0)
            .unwrap_or_default();
        let mut chosen = None;
        let current = self.editor_theme.clone();
        let mut item = |m: &mut Menu, t: &Theme| {
            let on = t.name == current.name && t.same_colors(&current);
            if m.item(Item::new(t.display_name()).mark(theme::Mark::Dot, on)) {
                chosen = Some(t.clone());
            }
        };
        for t in crate::theme::builtins() {
            item(m, &t);
        }
        if !user.is_empty() {
            m.separator();
            for (t, _) in &user {
                item(m, t);
            }
        }
        m.separator();
        if m.item(Item::new(tr!("Customise…"))) {
            self.settings.open_editor_theme(self.emu.config_path());
        }
        if let Some(t) = chosen {
            self.set_theme(t);
        }
    }

    /// Submenu of the look of the interface: dark or light, accent.
    fn look_menu(&mut self, m: &mut Menu) {
        for mode in crate::theme::Mode::ALL {
            let item = Item::new(mode.label()).mark(theme::Mark::Dot, self.look.mode == mode);
            if m.item(item) && self.look.mode != mode {
                let look = crate::theme::Look { mode, ..self.look };
                match config::write_look(self.emu.config_path(), &look) {
                    Ok(()) => self.look = look,
                    Err(e) => self.error(e),
                }
            }
        }
        m.separator();
        if m.item(Item::new(tr!("Accent color…"))) {
            self.settings.open_interface(self.emu.config_path());
        }
    }

    fn info(&mut self, msg: impl Into<String>) {
        self.status = Some((msg.into(), false));
    }

    fn error(&mut self, msg: impl Into<String>) {
        self.status = Some((msg.into(), true));
    }

    fn open_project(&mut self, ctx: &egui::Context, path: &Path) {
        match Project::open(path) {
            Ok(project) => {
                self.emu.set_symbols(Default::default());
                let (saved, err) = SavedDebug::load(&project.root);
                self.bps.load_saved(&project.root, &saved.breakpoints);
                self.watches = saved.watches;
                self.watches_unsaved = false;
                self.sync_folds();
                self.save_session(ctx);
                self.close_files();
                let (folds, folds_err) = SavedFolds::load(&project.root);
                self.folds = folds;
                self.tree = project.tree();
                let main = project.main_path();
                match err {
                    Some(e) => self.error(tr!(
                        "Cannot restore the breakpoints and watches: {error}",
                        error = e
                    )),
                    None => self.info(tr!("Project opened: {name}", name = project.config.name)),
                }
                if let Some(e) = folds_err {
                    self.error(tr!("Cannot restore the folded blocks: {error}", error = e));
                }
                self.remember_project(&project.root);
                self.git.set_project(Some(&project.root));
                if let Err(e) = self.emu.set_joystick_project(Some(&project.root)) {
                    self.error(e);
                }
                self.hunk_popup = None;
                self.project = Some(project);
                self.apply_video();
                self.apply_sid_model();
                if !self.restore_session(ctx)
                    && let Some(main) = main.filter(|p| p.is_file())
                {
                    self.open_file(&main);
                }
            }
            Err(e) => self.error(e),
        }
    }

    /// Opens the view the project was left with. Returns false if there is
    /// none, or if all its files are gone.
    fn restore_session(&mut self, ctx: &egui::Context) -> bool {
        self.session = None;
        let Some(root) = self.project.as_ref().map(|p| p.root.clone()) else {
            return false;
        };
        let saved = match Session::load(&root) {
            Ok(Some(saved)) => saved,
            Ok(None) => return false,
            Err(e) => {
                self.error(tr!("Cannot restore the open tabs: {error}", error = e));
                return false;
            }
        };
        // The documentation tabs are part of the view.
        self.docs.clear();
        let mut areas = std::mem::take(&mut self.areas);
        let mut focused = None;
        let any = areas.restore(&saved.view, |area, tabs| {
            if tabs.focused {
                focused = Some(area);
            }
            self.restore_area(ctx, &root, area, tabs)
        });
        if let Some(area) = focused {
            areas.focus(area);
        }
        self.areas = areas;
        self.focus_editor = true;
        // An asset without exports gets them when opened.
        self.refresh_tree();
        let restored = any || saved.is_empty();
        self.session = Some(saved);
        restored
    }

    /// Documents of the tabs of a saved area, and the visible one. Files that
    /// are gone are left out.
    fn restore_area(
        &mut self,
        ctx: &egui::Context,
        root: &Path,
        area: AreaId,
        saved: &SavedArea,
    ) -> (Vec<DocId>, Option<DocId>) {
        let (mut tabs, mut shown) = (Vec::new(), None);
        for tab in &saved.tabs {
            let i = if let Some(page) = &tab.page {
                let scroll = tab.scroll.map_or(0.0, |s| s.1);
                let help = HelpTab::restored(page.clone(), tab.contents, scroll);
                let mut doc = Document::from_help(help);
                doc.set_area(area);
                self.docs.push(doc);
                self.docs.len() - 1
            } else {
                let Some(path) = &tab.path else { continue };
                let path = session::full_path(root, path);
                if !path.is_file() {
                    continue;
                }
                let i = match self.docs.iter().position(|d| d.path == path) {
                    Some(i) => i,
                    None => match self.load_document(&path) {
                        Ok(mut doc) => {
                            doc.set_area(area);
                            self.docs.push(doc);
                            self.docs.len() - 1
                        }
                        Err(e) => {
                            self.error(e);
                            continue;
                        }
                    },
                };
                self.restore_place(ctx, i, area, tab);
                i
            };
            let id = self.docs[i].id;
            tabs.push(id);
            if tab.shown {
                shown = Some(id);
            }
        }
        let shown = shown.or(tabs.first().copied());
        (tabs, shown)
    }

    /// Cursor and scroll position of a text in an area.
    fn restore_place(&mut self, ctx: &egui::Context, i: usize, area: AreaId, tab: &SavedTab) {
        let doc = &mut self.docs[i];
        // An asset has its view in each area when it is drawn.
        if !doc.is_text() {
            return;
        }
        if let Err(e) = doc.use_view(area) {
            self.error(e);
            return;
        }
        let (x, y) = tab.scroll.unwrap_or_default();
        doc.scroll = Vec2::new(x, y) * self.font_size;
        doc.restore_scroll = true;
        let (line, column) = tab.cursor.unwrap_or((1, 1));
        let at = egui::text::CCursor::new(doc.char_index(line, column));
        let mut state = egui::text_edit::TextEditState::default();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(at)));
        state.store(ctx, editor_id(area, &doc.path));
    }

    /// The view as it is now.
    fn current_session(&self, ctx: &egui::Context, root: &Path) -> Session {
        let focused = self.areas.focused().id;
        let view = self.areas.shape(|area| SavedArea {
            focused: area.id == focused,
            tabs: area
                .tabs()
                .iter()
                .filter_map(|&id| self.index_of(id))
                .map(|i| self.saved_tab(ctx, root, area.id, i, area.active()))
                .collect(),
        });
        Session { view }
    }

    fn saved_tab(
        &self,
        ctx: &egui::Context,
        root: &Path,
        area: AreaId,
        i: usize,
        active: Option<DocId>,
    ) -> SavedTab {
        let doc = &self.docs[i];
        let mut tab = SavedTab {
            shown: active == Some(doc.id),
            ..Default::default()
        };
        if let Some(help) = &doc.help {
            let (page, contents, scroll) = help.place();
            tab.page = Some(page.clone());
            tab.contents = contents;
            tab.scroll = Some((0.0, scroll));
            return tab;
        }
        tab.path = Some(session::saved_path(root, &doc.path));
        if doc.is_text() {
            tab.cursor = egui::text_edit::TextEditState::load(ctx, editor_id(area, &doc.path))
                .and_then(|state| state.cursor.char_range())
                .map(|r| doc.line_col(r.primary.index.0));
            let scroll = doc.scroll_in(area) / self.font_size;
            tab.scroll = Some((scroll.x, scroll.y));
        }
        tab
    }

    /// Writes the view with the project if it changed.
    fn save_session(&mut self, ctx: &egui::Context) {
        let Some(root) = self.project.as_ref().map(|p| p.root.clone()) else {
            return;
        };
        let session = self.current_session(ctx, &root);
        // A folder just looked at is left alone.
        if self.session.as_ref() == Some(&session) || self.session.is_none() && session.is_empty() {
            return;
        }
        let saved = session.save(&root);
        // Also after a failure: tried again at the next change only.
        self.session = Some(session);
        if let Err(e) = saved {
            self.error(tr!("Cannot save the open tabs: {error}", error = e));
        }
    }

    /// Every second, so that the view is not lost if the IDE is killed.
    fn watch_session(&mut self, ctx: &egui::Context, now: f64) {
        if now - self.last_session_check >= 1.0 {
            self.last_session_check = now;
            self.save_session(ctx);
        }
    }

    /// Closes the tabs of a project; the documentation stays open.
    fn close_files(&mut self) {
        let (kept, closed) = std::mem::take(&mut self.docs)
            .into_iter()
            .partition(|d| d.help.is_some());
        self.docs = kept;
        for doc in closed {
            self.areas.close_everywhere(doc.id);
        }
        self.areas.show_none(self.areas.focused().id);
    }

    /// Puts the project first in the recent projects and saves the list.
    fn remember_project(&mut self, root: &Path) {
        let root = c64_toolchain::system::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let list = config::push_recent(&self.recent, &root);
        self.set_recent(list);
    }

    fn set_recent(&mut self, list: Vec<PathBuf>) {
        if list == self.recent {
            return;
        }
        if let Err(e) = config::write_recent(self.emu.config_path(), &list) {
            self.error(tr!(
                "Cannot save the list of recent projects: {error}",
                error = e
            ));
        }
        self.recent = list;
    }

    fn close_project(&mut self, ctx: &egui::Context) {
        self.save_debug_state();
        self.sync_folds();
        self.save_session(ctx);
        self.session = None;
        self.folds = SavedFolds::default();
        self.project = None;
        self.emu.set_symbols(Default::default());
        self.bps = Breakpoints::default();
        self.bps.mark_dirty();
        self.watches.clear();
        self.tree.clear();
        self.close_files();
        self.cursor = None;
        self.git.set_project(None);
        // Without a project, there is no file of its own to fail on.
        let _ = self.emu.set_joystick_project(None);
        self.hunk_popup = None;
        self.info(tr!("Project closed."));
        self.apply_video();
        self.apply_sid_model();
    }

    /// Video standard of the project (or the default one without a project
    /// or when the project does not choose).
    fn project_video(&self) -> c64_core::VideoStandard {
        self.project
            .as_ref()
            .and_then(|p| p.config.video)
            .unwrap_or(self.default_video)
    }

    /// Puts the C64 on the standard of the project (it restarts if it was on
    /// the other one), and makes it the project's computer (C64 or C128).
    fn apply_video(&self) {
        self.emu
            .send(Command::SetVideoStandard(self.project_video()));
        self.emu.send(Command::SetMachine(self.project_machine()));
        let ram = self.project.as_ref().and_then(|p| p.config.ram);
        self.emu.send(Command::SetTedRam(ram.unwrap_or(16)));
        let drive = self.project.as_ref().and_then(|p| p.config.drive);
        self.emu.send(Command::Use1551(drive == Some(1551)));
    }

    /// Computer of the project (the C64 without a project or when the
    /// project does not choose).
    fn project_machine(&self) -> c64_core::Machine {
        self.project
            .as_ref()
            .and_then(|p| p.config.machine)
            .unwrap_or_default()
    }

    /// SID model of the project (or the default one without a project or
    /// when the project does not choose).
    fn project_sid_model(&self) -> c64_core::sid::SidModel {
        self.project
            .as_ref()
            .and_then(|p| p.config.sid_model)
            .unwrap_or(self.default_sid)
    }

    /// Puts the emulated SID on the model in force (no restart).
    fn apply_sid_model(&mut self) {
        let model = self.project_sid_model();
        if model != self.emu.sid_model() {
            self.emu.set_sid_model(model);
        }
    }

    /// Emulator ▸ SID: the machine changes, and the choice is kept where
    /// the model in force comes from (the project, or `c64.toml`).
    fn choose_sid_model(&mut self, model: c64_core::sid::SidModel) {
        self.emu.set_sid_model(model);
        let saved = match self
            .project
            .as_mut()
            .filter(|p| p.config.sid_model.is_some())
        {
            Some(project) => {
                project.config.sid_model = Some(model);
                project.save_config()
            }
            None => {
                self.default_sid = model;
                config::write_sid_model(self.emu.config_path(), model)
            }
        };
        if let Err(e) = saved {
            self.error(e);
        }
    }

    /// Video standard of the emulated C64.
    fn machine_video(&self) -> c64_core::VideoStandard {
        self.emu.snapshot().timing.standard
    }

    /// Hover text of the command that switches the C64 to the other
    /// standard.
    fn switch_video_hint(&self) -> String {
        let other = self.machine_video().other();
        tr!(
            "Restarts the C64 in {standard}. The project settings are not changed.",
            standard = other.name()
        )
    }

    fn refresh_tree(&mut self) {
        if let Some(p) = &self.project {
            self.tree = p.tree();
        }
        self.git.request_refresh();
    }

    /// Commit or branch changed (from the IDE or elsewhere): open files
    /// without changes are reloaded, those that disappeared are closed, and
    /// the gutter restarts from the new branch version.
    fn after_head_change(&mut self) {
        let mut i = 0;
        while i < self.docs.len() {
            let doc = &mut self.docs[i];
            if doc.help.is_none() && !doc.is_dirty() {
                if !doc.path.is_file() {
                    self.close_document(i);
                    continue;
                }
                if let Err(e) = doc.reload() {
                    self.status = Some((e, true));
                }
            }
            i += 1;
        }
        for doc in self.docs.iter_mut().filter(|d| d.is_text()) {
            doc.set_git_base(self.git.head_text(&doc.path));
        }
        if let Some(p) = &self.project {
            self.tree = p.tree();
        }
        self.hunk_popup = None;
    }

    /// Every second: open text tabs and the project tree compared with the
    /// disk (decision 0038).
    fn watch_disk(&mut self, ctx: &egui::Context, now: f64) {
        let Some(project) = &self.project else {
            return;
        };
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        if now - self.last_disk_check < 1.0 {
            return;
        }
        self.last_disk_check = now;
        let tree = project.tree();
        if tree != self.tree {
            self.tree = tree;
            self.git.request_refresh();
        }
        for i in 0..self.docs.len() {
            if self.docs[i].asset.is_some() {
                self.check_asset(i);
                continue;
            }
            match self.docs[i].check_disk() {
                DiskCheck::Same => {}
                DiskCheck::Deleted => self.docs[i].disk_change = Some(DiskChange::Deleted),
                DiskCheck::Changed(..) if self.docs[i].is_dirty() => {
                    self.docs[i].disk_change = Some(DiskChange::Changed);
                }
                DiskCheck::Changed(..) => self.reload_from_disk(ctx, i, true),
            }
        }
    }

    /// Compares the file of an asset tab with the disk: taken again if the
    /// tab has no changes, else the bar asks (decision 0038).
    fn check_asset(&mut self, i: usize) {
        let doc = &mut self.docs[i];
        match doc.check_asset() {
            None => {}
            Some(DiskChange::Changed) if !doc.is_dirty() => match doc.accept_asset() {
                Ok(()) => {
                    let name = doc.file_name();
                    self.info(tr!("{name} changed on disk and was reloaded", name = name));
                }
                // Not readable, perhaps half written: tried again every
                // second, reported once.
                Err(e) => {
                    if doc.disk_change.replace(DiskChange::Changed).is_none() {
                        self.error(e);
                    }
                }
            },
            change => doc.disk_change = change,
        }
    }

    /// Puts the disk version of tab `i` in the editor, as one undo step, the
    /// cursor left where it was.
    fn reload_from_disk(&mut self, ctx: &egui::Context, i: usize, report: bool) {
        let Some(doc) = self.docs.get_mut(i) else {
            return;
        };
        if doc.asset.is_some() {
            if let Err(e) = doc.accept_asset() {
                self.error(e);
            }
            return;
        }
        let DiskCheck::Changed(text, crlf) = doc.check_disk() else {
            return;
        };
        doc.accept_disk(text.clone(), crlf);
        let name = doc.file_name();
        if text != doc.text {
            let cursor = egui::text_edit::TextEditState::load(ctx, self.text_id(i))
                .and_then(|s| s.cursor.char_range())
                .map_or(0, |r| r.primary.index.0);
            self.replace_text(ctx, i, text, cursor);
        }
        if report {
            self.info(tr!("{name} changed on disk and was reloaded", name = name));
        }
    }

    fn open_file(&mut self, path: &Path) {
        self.focus_editor = true;
        if let Some(i) = self.docs.iter().position(|d| d.path == path) {
            self.reveal(i);
            return;
        }
        match self.load_document(path) {
            Ok(doc) => {
                let asset = doc.asset.is_some();
                self.add_document(doc);
                if asset {
                    // A new file gets its first exports.
                    self.refresh_tree();
                }
            }
            Err(e) => self.error(e),
        }
    }

    /// Reads a file for a tab, with its folded blocks.
    fn load_document(&self, path: &Path) -> Result<Document, String> {
        if asset_ui::is_asset(path) {
            return AssetEditor::open(path, self.chargen.as_deref(), self.project_video())
                .map(Document::from_asset);
        }
        let mut doc = Document::open(path)?;
        doc.set_git_base(self.git.head_text(path));
        doc.folding.restore(&doc.text, self.folds.of(path));
        Ok(doc)
    }

    fn save(&mut self, i: usize) -> bool {
        let Some(doc) = self.docs.get_mut(i) else {
            return false;
        };
        match doc.save() {
            Ok(()) => {
                let name = doc.file_name();
                self.info(tr!("Saved: {name}", name = name));
                // Now: the tab may be closed right after.
                self.sync_folds();
                self.git.request_refresh();
                true
            }
            Err(e) => {
                self.error(e);
                // Refused because the file changed: the bar asks.
                if self.docs[i].asset.is_some() {
                    self.check_asset(i);
                }
                false
            }
        }
    }

    /// Saves everything, then builds the main file of the project: with its
    /// assembler, or the tokenizer for a BASIC program.
    fn build(&mut self, ctx: &egui::Context, run: bool) {
        if self.compile.is_busy() {
            self.info(tr!("A build is already running."));
            return;
        }
        let Some(project) = &self.project else {
            self.error(tr!("Open a project to build."));
            return;
        };
        let Some(main) = project.main_path() else {
            self.error(tr!(
                "No main file. To choose one: right-click a file ▸ Set as main file."
            ));
            return;
        };
        let has_extension = |ext| {
            main.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(ext))
        };
        let is_basic = has_extension("bas");
        if !is_basic && !has_extension("asm") {
            self.error(tr!(
                "Only assembler (.asm) and BASIC (.bas) sources can be built."
            ));
            return;
        }
        let out_dir = project.root.join("build");
        let kind = project.build.assembler;
        let c128 = project.config.machine == Some(c64_core::Machine::C128);
        let ted = project.config.machine.is_some_and(|m| m.has_ted());
        let machine = project.config.machine.unwrap_or_default();
        let packaging = Packaging {
            title: project.config.name.clone(),
            machine,
            media: project.build.media(machine),
        };
        if !self.save_all() {
            return;
        }
        let assembler = match kind {
            _ if is_basic && c128 => Assembler::Basic7,
            _ if is_basic && ted => Assembler::Basic35,
            _ if is_basic => Assembler::Basic,
            AssemblerKind::KernalKompiler => Assembler::KernalKompiler,
            AssemblerKind::KickAss => {
                match Config::load(self.emu.config_path()).and_then(|c| c.kickass()) {
                    Ok(ka) => Assembler::KickAss(ka),
                    Err(e) => {
                        self.error(tr!(
                            "{error} The built-in assembler, KernalKompiler, can be selected \
                             in Project ▸ Project settings.",
                            error = e
                        ));
                        return;
                    }
                }
            }
        };
        // The standard and the machine of the project, not those the C64 was
        // switched to: the program is built for the machine it is meant for.
        let mut defines = vec![self.project_video().name().to_owned()];
        defines.extend(
            self.project_machine()
                .build_symbols()
                .iter()
                .map(|s| (*s).to_owned()),
        );
        self.compile
            .start(assembler, main, defines, out_dir, packaging, run, ctx);
    }

    fn save_all(&mut self) -> bool {
        let mut ok = true;
        let mut count = 0;
        for i in 0..self.docs.len() {
            if self.docs[i].is_dirty() {
                ok &= self.save(i);
                count += 1;
            }
        }
        if ok && count > 1 {
            self.info(tr!("{count} files saved.", count = count));
        }
        ok
    }

    /// After a rename: paths of the tabs and the main file.
    fn after_move(&mut self, from: &Path, to: &Path) {
        self.bps.moved(from, to);
        self.folds.moved(from, to);
        for doc in &mut self.docs {
            if let Some(new) = project::moved_path(&doc.path, from, to) {
                doc.set_path(new);
            }
        }
        if let Some(p) = &mut self.project
            && let Some(main) = p.main_path()
            && let Some(new) = project::moved_path(&main, from, to)
        {
            p.config.main = p.relative_name(&new);
            if let Err(e) = p.save_config() {
                self.status = Some((e, true));
            }
        }
        self.refresh_tree();
    }

    /// Moves a file or a folder into `dir` (drag and drop in the Files
    /// panel). An asset takes its exports along, as they are shown under it,
    /// and the sources of the project name the new paths.
    fn move_entry(&mut self, ctx: &egui::Context, path: &Path, dir: &Path) {
        let mut paths = vec![path.to_path_buf()];
        if asset_ui::is_asset(path) {
            let (asm, bin) = crate::assets::export_paths(path);
            paths.extend([asm, bin].into_iter().filter(|p| p.is_file()));
        }
        // All or nothing.
        let mut targets = paths.iter().filter_map(|p| Some(dir.join(p.file_name()?)));
        if project::can_move(path, dir)
            && let Some(taken) = targets.find(|t| t.symlink_metadata().is_ok())
        {
            return self.error(tr!("{path} already exists.", path = taken.display()));
        }
        let mut errors = Vec::new();
        let mut moved = Vec::new();
        for p in paths {
            match project::move_entry(&p, dir) {
                Ok(new) => {
                    self.after_move(&p, &new);
                    moved.push((p, new));
                }
                Err(e) => {
                    errors.push(e);
                    break;
                }
            }
        }
        let (places, files) = self.update_imports(ctx, &moved, &mut errors);
        if !errors.is_empty() {
            return self.error(errors.join(" "));
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let dir = match &self.project {
            Some(p) if p.root == dir => p.config.name.clone(),
            Some(p) => p.relative_name(dir),
            None => dir.display().to_string(),
        };
        self.info(if places > 0 {
            tr!(
                "Moved {name} to {dir}, {count} path(s) updated in {files} file(s)",
                name = name,
                dir = dir,
                count = places,
                files = files
            )
        } else {
            tr!("Moved {name} to {dir}", name = name, dir = dir)
        });
    }

    /// Renames a file or a folder; an asset takes its exports along, and the
    /// sources of the project name the new paths.
    fn rename_entry(&mut self, ctx: &egui::Context, path: &Path, name: &str) -> Result<(), String> {
        let exports = crate::assets::renamed_exports(path, &path.with_file_name(name.trim()))?;
        let new = project::rename_entry(path, name)?;
        self.after_move(path, &new);
        self.dialog = None;
        let mut errors = Vec::new();
        let mut renamed = vec![(path.to_path_buf(), new.clone())];
        for (from, to) in exports {
            let name = to.file_name().unwrap_or_default().to_string_lossy();
            match project::rename_entry(&from, &name) {
                Ok(_) => {
                    self.after_move(&from, &to);
                    renamed.push((from, to));
                }
                Err(e) => errors.push(e),
            }
        }
        // The labels of the source are named after the file.
        let source = |(_, to): &(PathBuf, PathBuf)| to.extension().is_some_and(|e| e == "asm");
        if renamed[1..].iter().any(source)
            && let Err(e) =
                AssetEditor::open(&new, None, self.project_video()).and_then(|asset| asset.export())
        {
            errors.push(e);
        }
        let (places, files) = self.update_imports(ctx, &renamed, &mut errors);
        let name = name.trim();
        if !errors.is_empty() {
            self.error(errors.join(" "));
        } else if places > 0 {
            self.info(tr!(
                "Renamed to {name}, {count} path(s) updated in {files} file(s)",
                name = name,
                count = places,
                files = files
            ));
        } else {
            self.info(tr!("Renamed to {name}", name = name));
        }
        Ok(())
    }

    /// Updates the paths of renamed or moved files in the sources of the project
    /// (decision 0038). Returns the number of paths and of files changed.
    fn update_imports(
        &mut self,
        ctx: &egui::Context,
        renamed: &[crate::imports::Renamed],
        errors: &mut Vec<String>,
    ) -> (usize, usize) {
        let Some(project) = &self.project else {
            return (0, 0);
        };
        let main = project.main_path();
        let (mut places, mut files) = (0, 0);
        for source in self.sources() {
            if Language::from_path(&source.path) != Language::KickAss {
                continue;
            }
            let update =
                |text: &str| crate::imports::update(text, &source.path, main.as_deref(), renamed);
            match self.change_source(ctx, &source.path, true, update) {
                Ok(0) => {}
                Ok(count) => {
                    places += count;
                    files += 1;
                }
                Err(e) => errors.push(e),
            }
        }
        if files > 0 {
            self.git.request_refresh();
        }
        (places, files)
    }

    /// Text files of the project, with the text of the open tabs.
    fn sources(&self) -> Vec<crate::project_search::Source> {
        if self.project.is_none() {
            return Vec::new();
        }
        let open: Vec<(PathBuf, String)> = self
            .docs
            .iter()
            .filter(|d| d.is_text())
            .map(|d| (d.path.clone(), d.text.clone()))
            .collect();
        crate::project_search::sources(&self.tree, &open)
    }

    /// Changes a source: in its tab if it is open, as one undo step, else on
    /// disk. `change` gives the new text and the number of places changed,
    /// which is returned. With `save`, a tab that had no changes is saved.
    fn change_source(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        save: bool,
        change: impl Fn(&str) -> Option<(String, usize)>,
    ) -> Result<usize, String> {
        let Some(i) = self.docs.iter().position(|d| d.is_text() && d.path == path) else {
            let mut doc = Document::open(path)?;
            let Some((new, count)) = change(&doc.text) else {
                return Ok(0);
            };
            doc.text = new;
            doc.save()?;
            return Ok(count);
        };
        let Some((new, count)) = change(&self.docs[i].text) else {
            return Ok(0);
        };
        // A change on disk not taken yet is not written over.
        let doc = &mut self.docs[i];
        let save = save && !doc.is_dirty() && doc.check_disk() == DiskCheck::Same;
        let cursor = egui::text_edit::TextEditState::load(ctx, self.text_id(i))
            .and_then(|s| s.cursor.char_range())
            .map_or(0, |r| r.primary.index.0);
        self.replace_text(ctx, i, new, cursor);
        if save {
            self.docs[i].save()?;
        }
        Ok(count)
    }

    /// After a deletion: closes the tabs concerned, main file.
    fn after_delete(&mut self, path: &Path) {
        self.bps.deleted(path);
        self.folds.deleted(path);
        while let Some(i) = self.docs.iter().position(|d| d.path.starts_with(path)) {
            self.close_document(i);
        }
        if let Some(p) = &mut self.project
            && p.main_path().is_some_and(|m| m.starts_with(path))
        {
            p.config.main.clear();
            if let Err(e) = p.save_config() {
                self.status = Some((e, true));
            }
        }
        self.refresh_tree();
    }

    /// Active tab when it shows a file (text or asset), not the documentation.
    fn active_file(&self) -> Option<usize> {
        self.active()
            .filter(|&a| self.docs.get(a).is_some_and(|d| d.help.is_none()))
    }

    /// Active tab when it shows text, not a sprite or font editor.
    fn active_text(&self) -> Option<usize> {
        self.active()
            .filter(|&a| self.docs.get(a).is_some_and(Document::is_text))
    }

    /// Document shown in the area that has the focus.
    fn active(&self) -> Option<usize> {
        self.index_of(self.areas.focused().active()?)
    }

    fn index_of(&self, doc: DocId) -> Option<usize> {
        self.docs.iter().position(|d| d.id == doc)
    }

    /// New document, in a tab of the area that has the focus.
    fn add_document(&mut self, mut doc: Document) -> usize {
        let area = self.areas.focused().id;
        doc.set_area(area);
        self.areas.show(area, doc.id);
        self.docs.push(doc);
        self.docs.len() - 1
    }

    /// Shows an open document, in the area where it already is.
    fn reveal(&mut self, i: usize) {
        let doc = self.docs[i].id;
        if let Some(area) = self.areas.holder(doc) {
            self.areas.show(area, doc);
        }
    }

    /// Closes a tab, and the document with its last one.
    fn close_tab(&mut self, area: AreaId, doc: DocId) {
        let Some(i) = self.index_of(doc) else {
            return;
        };
        self.areas.close(area, doc);
        if self.areas.count(doc) == 0 {
            self.docs.remove(i);
        } else {
            self.docs[i].drop_view(area);
        }
    }

    /// Closes a document in every area.
    fn close_document(&mut self, i: usize) {
        let doc = self.docs.remove(i);
        self.areas.close_everywhere(doc.id);
    }

    /// Cuts an area in two and shows the document in the new half: its tab
    /// goes there, unless it is the only one, then shown in both.
    fn split_tab(&mut self, ctx: &egui::Context, area: AreaId, doc: DocId, axis: Axis) {
        // A second asset editor reads the file.
        self.save_assets();
        let (Some(i), Some(from)) = (self.index_of(doc), self.areas.get(area)) else {
            return;
        };
        let alone = from.tabs().len() == 1;
        // Two documentation tabs: each its page.
        let copy = self.docs[i]
            .help
            .as_ref()
            .filter(|_| alone)
            .map(|help| Document::from_help(help.duplicate()));
        let copy_id = copy.as_ref().map(|d| d.id);
        let Some(new) = self.areas.split(area, doc, axis, copy_id) else {
            return;
        };
        if let Some(mut copy) = copy {
            copy.set_area(new);
            self.docs.push(copy);
        } else {
            copy_cursor(ctx, &self.docs[i], area, new);
            if !alone {
                self.docs[i].move_view(area, new);
            }
        }
        self.focus_editor = true;
    }

    fn move_tab(
        &mut self,
        ctx: &egui::Context,
        from: AreaId,
        doc: DocId,
        to: AreaId,
        at: Option<usize>,
    ) {
        let Some(i) = self.index_of(doc) else {
            return;
        };
        // An editor given up for the one of the other area.
        self.save_assets();
        if from != to {
            if !self.areas.has(to, doc) {
                copy_cursor(ctx, &self.docs[i], from, to);
            }
            self.docs[i].move_view(from, to);
        }
        self.areas.move_tab(from, doc, to, at);
        self.focus_editor = true;
    }

    /// Text widget of a document: in the area that has the focus, otherwise
    /// in the last one drawn.
    fn text_id(&self, i: usize) -> egui::Id {
        let doc = &self.docs[i];
        let focused = self.areas.focused().id;
        let area = if self.areas.has(focused, doc.id) {
            focused
        } else {
            doc.area()
        };
        editor_id(area, &doc.path)
    }

    fn has_unsaved(&self, guarded: Guarded) -> bool {
        match guarded {
            // Still open in another area: nothing is lost.
            Guarded::CloseTab(_, doc) => {
                self.areas.count(doc) == 1
                    && self.index_of(doc).is_some_and(|i| self.docs[i].is_dirty())
            }
            _ => self.docs.iter().any(Document::is_dirty),
        }
    }

    /// Runs the action without checking pending changes.
    fn run_guarded(&mut self, ctx: &egui::Context, guarded: Guarded) {
        match guarded {
            Guarded::CloseTab(area, doc) => self.close_tab(area, doc),
            Guarded::CloseProject => self.close_project(ctx),
            Guarded::OpenProjectDialog => {
                if let Some(dir) = crate::centering::file_dialog()
                    .set_title(tr!("Open a project (folder)"))
                    .pick_folder()
                {
                    self.open_project(ctx, &dir);
                }
            }
            Guarded::OpenRecent => {
                if let Some(dir) = self.pending_open.take() {
                    if dir.is_dir() {
                        self.open_project(ctx, &dir);
                    } else {
                        self.error(tr!("Project not found: {path}", path = dir.display()));
                    }
                }
            }
            Guarded::NewProjectDialog => {
                let parent = self
                    .project
                    .as_ref()
                    .and_then(|p| p.root.parent().map(Path::to_path_buf))
                    .or_else(home_dir);
                self.dialog = Some(Dialog::NewProject {
                    name: String::new(),
                    parent,
                    kind: ProjectKind::Assembler,
                    assembler: AssemblerKind::KernalKompiler,
                    error: None,
                });
            }
            Guarded::Quit | Guarded::Restart => {
                if matches!(guarded, Guarded::Restart) {
                    crate::update::restart_at_exit();
                }
                self.save_session(ctx);
                self.allow_quit = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// Sprite, font and music editors save every change: writes what is still being
    /// typed, so that closing only asks about them when a save fails.
    fn save_assets(&mut self) {
        for i in 0..self.docs.len() {
            if self.docs[i].asset.is_some() && self.docs[i].is_dirty() {
                self.save(i);
            }
        }
    }

    /// Runs the action, after confirmation if changes remain.
    fn request(&mut self, ctx: &egui::Context, guarded: Guarded) {
        self.save_assets();
        if self.has_unsaved(guarded) {
            self.dialog = Some(Dialog::Unsaved(guarded));
        } else {
            self.run_guarded(ctx, guarded);
        }
    }

    fn apply_actions(&mut self, ctx: &egui::Context) {
        for action in std::mem::take(&mut self.actions) {
            match action {
                Action::NewProjectDialog => self.request(ctx, Guarded::NewProjectDialog),
                Action::OpenProjectDialog => self.request(ctx, Guarded::OpenProjectDialog),
                Action::OpenRecent(dir) => {
                    self.pending_open = Some(dir);
                    self.request(ctx, Guarded::OpenRecent);
                }
                Action::ClearRecent => self.set_recent(Vec::new()),
                Action::CreateProject {
                    parent,
                    name,
                    kind,
                    assembler,
                } => match Project::create(&parent, &name, kind, assembler) {
                    Ok(p) => {
                        self.dialog = None;
                        let root = p.root.clone();
                        self.open_project(ctx, &root);
                        self.info(tr!("Project created: {path}", path = root.display()));
                    }
                    Err(e) => {
                        if let Some(Dialog::NewProject { error, .. }) = &mut self.dialog {
                            *error = Some(e);
                        }
                    }
                },
                Action::ProjectSettings => {
                    if let Some(p) = &self.project {
                        let ready = Config::load(self.emu.config_path())
                            .is_ok_and(|c| c.kickass.jar.is_some());
                        self.dialog = Some(Dialog::ProjectSettings(ProjectSettings::new(
                            p,
                            &self.tree,
                            ready,
                            self.default_video,
                            self.default_sid,
                            self.emu.snapshot().roms,
                        )));
                    }
                }
                Action::CloseProject => self.request(ctx, Guarded::CloseProject),
                Action::OpenFile(path) => self.open_file(&path),
                Action::GotoLine(path, line, col) => {
                    self.open_file(&path);
                    if self
                        .active_text()
                        .is_some_and(|i| self.docs[i].path == path)
                    {
                        self.pending_goto = Some((line, col));
                        self.focus_editor = true;
                    }
                }
                Action::Select(path, range) => {
                    self.open_file(&path);
                    if self
                        .active_text()
                        .is_some_and(|i| self.docs[i].path == path)
                    {
                        self.pending_select = Some(range);
                        self.focus_editor = true;
                    }
                }
                Action::FindInProject { replacing } => {
                    self.open_finder(ctx, crate::finder::Tab::Code, replacing)
                }
                Action::Search(tab) => self.open_finder(ctx, tab, false),
                Action::ReplaceInProject(files) => self.replace_in_project(ctx, files),
                Action::Build { run } => self.build(ctx, run),
                Action::NewEntryDialog { dir, is_dir } => {
                    self.dialog = Some(Dialog::NewEntry {
                        dir,
                        name: String::new(),
                        is_dir,
                        kind: None,
                        error: None,
                    });
                }
                Action::NewFileDialog { dir, kind } => {
                    self.dialog = Some(Dialog::NewEntry {
                        name: kind.free_name(&dir),
                        dir,
                        is_dir: false,
                        kind: Some(kind),
                        error: None,
                    });
                }
                Action::CreateEntry { dir, name, is_dir } => {
                    let result = if is_dir {
                        project::create_dir(&dir, &name)
                    } else {
                        project::create_file(&dir, &name)
                    };
                    match result {
                        Ok(path) => {
                            self.dialog = None;
                            self.refresh_tree();
                            if !is_dir {
                                self.open_file(&path);
                            }
                        }
                        Err(e) => {
                            if let Some(Dialog::NewEntry { error, .. }) = &mut self.dialog {
                                *error = Some(e);
                            }
                        }
                    }
                }
                Action::SetMain(path) => {
                    if let Some(p) = &mut self.project {
                        p.config.main = p.relative_name(&path);
                        match p.save_config() {
                            Ok(()) => {
                                let main = p.config.main.clone();
                                self.info(tr!("Main file: {path}", path = main));
                            }
                            Err(e) => self.error(e),
                        }
                    }
                }
                Action::RenameDialog(path) => {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    self.dialog = Some(Dialog::Rename {
                        path,
                        name,
                        error: None,
                    });
                }
                Action::Rename { path, name } => {
                    if let Err(e) = self.rename_entry(ctx, &path, &name)
                        && let Some(Dialog::Rename { error, .. }) = &mut self.dialog
                    {
                        *error = Some(e);
                    }
                }
                Action::Move { path, dir } => self.move_entry(ctx, &path, &dir),
                Action::DeleteDialog(path) => {
                    let exports = crate::assets::own_exports(&path);
                    let unsaved = self
                        .docs
                        .iter()
                        .filter(|d| d.path.starts_with(&path) || exports.contains(&d.path))
                        .filter(|d| d.is_dirty())
                        .count();
                    self.dialog = Some(Dialog::Delete {
                        is_dir: path.is_dir(),
                        path,
                        exports,
                        unsaved,
                    });
                }
                Action::Delete { path, exports } => {
                    self.dialog = None;
                    match project::trash_entry(&path) {
                        Ok(()) => {
                            self.after_delete(&path);
                            let name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            self.info(tr!("{name} moved to the trash.", name = name));
                            for export in exports.iter().filter(|p| p.is_file()) {
                                match project::trash_entry(export) {
                                    Ok(()) => self.after_delete(export),
                                    Err(e) => self.error(e),
                                }
                            }
                        }
                        Err(e) => self.error(e),
                    }
                }
                Action::RefreshTree => self.refresh_tree(),
                Action::Activate(area, doc) => {
                    if self.areas.has(area, doc) {
                        self.areas.show(area, doc);
                        self.focus_editor = true;
                    }
                }
                Action::CloseTab(area, doc) => self.request(ctx, Guarded::CloseTab(area, doc)),
                Action::SplitTab(area, doc, axis) => self.split_tab(ctx, area, doc, axis),
                Action::MoveTab { from, doc, to, at } => self.move_tab(ctx, from, doc, to, at),
                Action::Save(i) => {
                    self.save(i);
                }
                Action::ReloadFromDisk(i) => {
                    self.reload_from_disk(ctx, i, false);
                    self.focus_editor = true;
                }
                Action::KeepMine(i) => {
                    if let Some(doc) = self.docs.get_mut(i) {
                        doc.keep_mine();
                    }
                    self.focus_editor = true;
                }
                Action::SaveAll => {
                    self.save_all();
                }
                Action::Quit => self.request(ctx, Guarded::Quit),
            }
        }
    }

    // ----------------------------------------------------------------------
    // Interface

    /// Emulator ▸ Snapshots: quick slots, rewind, snapshot files.
    fn snapshots_menu(&mut self, m: &mut Menu) {
        let snap = self.emu.snapshot();
        let (slots, current, history) = (snap.slots, snap.slot, snap.rewind_seconds);
        let running = !self.emu.is_idle();
        let item = Item::new(tr!("Rewind 1 second"))
            .held(SC_REWIND)
            .enabled(running && history >= 1.0)
            .hover(tr!(
                "Rewinds the emulation. Hold the keys to rewind up to 10 seconds; release \
                 them to resume."
            ))
            .disabled_hover(tr!("Available while the C64 is running."));
        if m.item(item) {
            self.emu.send(Command::RewindBy(1.0));
        }
        m.separator();
        let item = Item::new(tr!("Save to slot {slot}", slot = current))
            .keys(SC_QUICK_SAVE)
            .enabled(running);
        if m.item(item) {
            self.emu.send(Command::QuickSave);
        }
        let item = Item::new(tr!("Restore slot {slot}", slot = current))
            .keys(SC_QUICK_LOAD)
            .enabled(slots[usize::from(current)].is_some())
            .disabled_hover(tr!("This slot is empty."));
        if m.item(item) {
            self.emu.send(Command::QuickLoad);
        }
        m.note(tr!("Quick slots (Ctrl+Shift+0…9)"));
        for (n, info) in slots.iter().enumerate() {
            let n8 = n as u8;
            let label = match info {
                Some(i) => tr!(
                    "Slot {slot}: {age}, cycle {cycles}",
                    slot = n,
                    age = crate::rewind::age(i.taken),
                    cycles = i.cycles
                ),
                None => tr!("Slot {slot}: empty", slot = n),
            };
            m.submenu_marked(&label, theme::Mark::Dot, n8 == current, |m| {
                if m.item(Item::new(tr!("Save here")).enabled(running)) {
                    self.emu.send(Command::SaveSlot(n8));
                }
                if m.item(Item::new(tr!("Restore")).enabled(info.is_some())) {
                    self.emu.send(Command::LoadSlot(n8));
                }
            });
        }
        m.separator();
        if m.item(Item::new(tr!("Save a snapshot…"))) {
            self.emu_actions.push(EmuAction::SaveState);
        }
        if m.item(Item::new(tr!("Load a snapshot…"))) {
            self.emu_actions.push(EmuAction::LoadState);
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        // Even when the C64 has the keyboard: the way out must always work.
        if ctx.input_mut(|i| i.consume_shortcut(&SC_FULLSCREEN)) {
            crate::title_bar::toggle_fullscreen(ctx);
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
        ctx.input_mut(|i| {
            if i.consume_shortcut(&SC_GO_BACK) {
                self.go_back();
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

    /// Folds or unfolds blocks of the active document.
    fn fold(&mut self, command: FoldCommand) {
        let Some(a) = self.active_text() else {
            return;
        };
        let doc = &mut self.docs[a];
        doc.folding.sync(&doc.text);
        match command {
            FoldCommand::Toggle => {
                // Not `self.cursor`: a menu takes the focus of the editor.
                let line = doc.line_col(doc.folding.last_cursor()).0;
                doc.folding.toggle_around(line - 1);
            }
            FoldCommand::FoldAll => doc.folding.fold_all(),
            FoldCommand::UnfoldAll => doc.folding.unfold_all(),
        }
    }

    /// Selected characters of the active document (start, end), even without
    /// the focus.
    fn editor_selection(&self, ctx: &egui::Context) -> (usize, usize) {
        let (start, end) = self.editor_range(ctx);
        match &self.selected_result {
            Some(r) if start == end && r.end == end => (r.start, r.end),
            _ => (start, end),
        }
    }

    /// Selection known to egui.
    fn editor_range(&self, ctx: &egui::Context) -> (usize, usize) {
        self.active_text()
            .and_then(|a| egui::text_edit::TextEditState::load(ctx, self.text_id(a)))
            .and_then(|state| state.cursor.char_range())
            .map_or((0, 0), |range| {
                let r = range.as_sorted_char_range();
                (r.start.0, r.end.0)
            })
    }

    fn open_find(&mut self, ctx: &egui::Context, mode: find::Mode) {
        let Some(a) = self.active_text() else {
            return;
        };
        let (start, end) = self.editor_selection(ctx);
        let text = &self.docs[a].text;
        let selected = text.get(char_to_byte(text, start)..char_to_byte(text, end));
        self.find.open(mode, selected.unwrap_or_default());
        if start < end {
            self.selected_result = Some(start..end);
        }
    }

    /// The search box: commands of the menus (listed each frame, so that
    /// their state is current; a chosen one runs through its menu code),
    /// code of the project and documentation.
    fn finder(&mut self, ctx: &egui::Context) {
        if !self.finder.is_open() {
            return;
        }
        let mut listing = crate::menu::Listing::new();
        self.menus(ctx, &mut Menu::list(&mut listing));
        let root = self.project.as_ref().map(|p| p.root.clone());
        let outcome = self
            .finder
            .show(ctx, &listing.entries, &self.help, root.as_deref());
        match outcome {
            Some(crate::finder::Outcome::Run(index)) => {
                let mut run = crate::menu::Listing::run(index);
                self.menus(ctx, &mut Menu::list(&mut run));
                self.focus_editor = true;
            }
            Some(crate::finder::Outcome::Open(path, range)) => {
                self.actions.push(Action::Select(path, range));
            }
            Some(crate::finder::Outcome::ReplaceAll(files)) => {
                self.actions.push(Action::ReplaceInProject(files));
                self.focus_editor = true;
            }
            Some(crate::finder::Outcome::Doc(target)) => {
                // Ctrl+click: in a new tab, as for a link.
                self.show_help(target, ctx.input(|i| i.modifiers.command));
            }
            Some(crate::finder::Outcome::Close) => self.focus_editor = true,
            None => {}
        }
    }

    /// Opens the search box on `tab`; the files of the project are read for
    /// the Code tab (and All). Find and replace in project put the text
    /// selected in the editor in the field.
    fn open_finder(&mut self, ctx: &egui::Context, tab: crate::finder::Tab, replacing: bool) {
        self.help.ensure_loaded(ctx);
        let selected = self
            .active_text()
            .map(|a| {
                let (start, end) = self.editor_selection(ctx);
                let text = &self.docs[a].text;
                text.get(char_to_byte(text, start)..char_to_byte(text, end))
                    .unwrap_or_default()
                    .to_owned()
            })
            .unwrap_or_default();
        let sources = self.sources();
        self.finder.code.load(replacing, sources);
        let query = (tab == crate::finder::Tab::Code).then_some(selected);
        self.finder.open(tab, query);
    }

    /// "Replace all" of the find in project box: open tabs are changed in the
    /// editor (one undo step each, unsaved), other files on disk.
    fn replace_in_project(&mut self, ctx: &egui::Context, files: Vec<(PathBuf, Vec<usize>)>) {
        let query = self.finder.code.query().to_owned();
        let with = self.finder.code.replacement().to_owned();
        let options = self.finder.code.options();
        let (mut places, mut changed) = (0, 0);
        let mut errors = Vec::new();
        for (path, skipped) in files {
            let replace = |text: &str| {
                let (new, count) =
                    crate::project_search::replace_lines(text, &query, options, &with, &skipped);
                (count > 0).then_some((new, count))
            };
            match self.change_source(ctx, &path, false, replace) {
                Ok(0) => {}
                Ok(count) => {
                    places += count;
                    changed += 1;
                }
                Err(e) => errors.push(e),
            }
        }
        self.git.request_refresh();
        if errors.is_empty() {
            self.info(tr!(
                "{count} replacement(s) in {files} file(s)",
                count = places,
                files = changed
            ));
        } else {
            self.error(errors.join(" "));
        }
    }

    /// Applies a request of the find bar, or of its shortcuts.
    fn find_request(&mut self, ctx: &egui::Context, request: find::Request) {
        use find::Request;
        let Some(a) = self.active_text() else {
            return;
        };
        let selection = self.editor_selection(ctx);
        let text = &self.docs[a].text;
        let found = self.find.matches(text);
        match request {
            Request::Close => {
                self.find.close();
                if selection.0 < selection.1 {
                    self.pending_select = Some(selection.0..selection.1);
                }
                self.focus_editor = true;
            }
            Request::GoTo(line, column) => {
                self.find.close();
                let lines = text.split('\n').count();
                self.pending_goto = Some((line.min(lines), column));
                self.focus_editor = true;
            }
            Request::Changed => {
                self.pending_select = find::first_from(&found, selection.0);
            }
            Request::Next | Request::Previous if !self.find.has_query() => {
                self.open_find(ctx, find::Mode::Find);
            }
            Request::Next => self.pending_select = find::next(&found, selection),
            Request::Previous => self.pending_select = find::previous(&found, selection),
            Request::Replace => {
                let current = found
                    .iter()
                    .find(|r| (r.start, r.end) == selection)
                    .cloned();
                let Some(current) = current else {
                    // Nothing selected yet: first show what will be replaced.
                    self.pending_select = find::first_from(&found, selection.0);
                    return;
                };
                let with = self.find.replacement().to_owned();
                let end = current.start + with.chars().count();
                let new = find::replace(text, &[current], &with);
                self.replace_text(ctx, a, new, end);
                let found = self.find.matches(&self.docs[a].text);
                self.pending_select = find::first_from(&found, end);
            }
            Request::ReplaceAll => {
                if found.is_empty() {
                    return;
                }
                let new = find::replace(text, &found, self.find.replacement());
                self.replace_text(ctx, a, new, selection.0);
                self.info(tr!("{count} replacement(s)", count = found.len()));
            }
        }
    }

    /// Changes the text of a document in one step of its undo history.
    fn replace_text(&mut self, ctx: &egui::Context, i: usize, new: String, cursor: usize) {
        use egui::text::{CCursor, CCursorRange};
        let id = self.text_id(i);
        let doc = &mut self.docs[i];
        share_undo(ctx, doc, id);
        let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
        let before = state.cursor.char_range().unwrap_or_default();
        let cursor = cursor.min(new.chars().count());
        let after = CCursorRange::one(CCursor::new(cursor));
        let mut undoer = state.undoer();
        let old = std::mem::replace(&mut doc.text, new);
        find::record_undo(&mut undoer, (before, old), (after, doc.text.clone()));
        state.set_undoer(undoer);
        state.cursor.set_char_range(Some(after));
        state.store(ctx, id);
    }

    /// F1: documentation of the instruction or directive under the cursor,
    /// otherwise the home page of the documentation.
    fn help_at_cursor(&mut self) {
        let mut link = None;
        if let (Some(a), Some((line, col))) = (self.active_text(), self.cursor) {
            let doc = &mut self.docs[a];
            let chars = doc.char_index(line, col);
            let byte = char_to_byte(&doc.text, chars);
            let tokens = doc.tokens();
            let data = self.help.hover_data();
            if let Some(found) = crate::help_topic::topic_at(&tokens, &doc.text, byte, data) {
                link = Some(found.topic.link(&mut self.help));
            }
        }
        match link {
            Some(link) => self.show_help(link, false),
            None => self.show_help_home(false),
        }
    }

    /// Brings the documentation to the front, on `link` (see
    /// [`Self::front_help`]).
    fn show_help(&mut self, link: c64_docs::model::Target, new_tab: bool) {
        self.front_help(Some(link.clone()), new_tab).show_link(link);
    }

    /// Same, on its home page.
    fn show_help_home(&mut self, new_tab: bool) {
        self.front_help(None, new_tab).show_home();
    }

    /// Brings to the front the documentation tab seen last, or a new one
    /// starting on `start` (`None`: the home page) if there is none or `new_tab` asks for it.
    fn front_help(
        &mut self,
        start: Option<c64_docs::model::Target>,
        new_tab: bool,
    ) -> &mut HelpTab {
        let seen = |i: &usize| self.docs[*i].help.as_ref().map_or(0.0, |h| h.seen);
        let last = (0..self.docs.len())
            .filter(|&i| self.docs[i].help.is_some())
            .max_by(|a, b| seen(a).total_cmp(&seen(b)));
        let i = match last {
            Some(i) if !new_tab => i,
            _ => self.add_document(Document::from_help(HelpTab::new(start))),
        };
        self.reveal(i);
        self.focus_editor = true;
        self.docs[i].help.as_mut().expect("documentation tab")
    }

    /// Opens `tab`, for a link of the documentation tab shown in an area, behind it,
    /// after the documentation tabs that follow it.
    fn open_help_behind(&mut self, area: AreaId, tab: HelpTab) {
        let Some(shown) = self.areas.get(area) else {
            return;
        };
        let is_help = |doc: &DocId| {
            self.index_of(*doc)
                .is_some_and(|i| self.docs[i].help.is_some())
        };
        let start = shown
            .tabs()
            .iter()
            .position(|&d| Some(d) == shown.active())
            .map_or(0, |a| a + 1);
        let at = start
            + shown.tabs()[start..]
                .iter()
                .take_while(|d| is_help(d))
                .count();
        let mut doc = Document::from_help(tab);
        doc.set_area(area);
        self.areas.insert(area, doc.id, at);
        self.docs.push(doc);
    }

    /// "Recent projects" submenu: folder name, path in a tooltip.
    fn recent_menu(&mut self, m: &mut Menu) {
        let current = self
            .project
            .as_ref()
            .and_then(|p| c64_toolchain::system::canonicalize(&p.root).ok());
        for path in self.recent.clone() {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            let label = if current.as_ref() == Some(&path) {
                tr!("{name}  (open)", name = name)
            } else {
                name
            };
            let item = Item::new(label)
                .enabled(path.is_dir())
                .hover(path.display().to_string())
                .disabled_hover(tr!("Not found: {path}", path = path.display()));
            if m.item(item) {
                self.actions.push(Action::OpenRecent(path.clone()));
            }
        }
        m.separator();
        if m.item(Item::new(tr!("Clear the list"))) {
            self.actions.push(Action::ClearRecent);
        }
    }

    fn menu_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        egui::MenuBar::new()
            .style(theme::menu_bar_style)
            .config(theme::menu_config())
            .ui(ui, |ui| {
                let integrated = self.title_bar.is_integrated();
                if integrated && self.shown_themes().0.hamburger_menu {
                    crate::title_bar::menu(ui, |ui| self.menus(&ctx, &mut Menu::draw(ui)));
                } else {
                    self.menus(&ctx, &mut Menu::draw(ui));
                }
                if integrated {
                    // The bar with the margins of its panel, and the end of
                    // the menus.
                    let bar = ui.max_rect().union(ui.min_rect()).expand2(MENU_MARGIN);
                    let left = ui.cursor().left();
                    self.title_bar.rest(ui, bar, left, &self.title, APP_NAME);
                }
            });
    }

    /// Every menu of the menu bar, drawn or listed for the command palette
    /// (decision 0037).
    fn menus(&mut self, ctx: &egui::Context, m: &mut Menu) {
        let has_project = self.project.is_some();
        let has_doc = self.active().is_some();
        let has_file = self.active_file().is_some();
        let has_text = self.active_text().is_some();
        m.submenu(tr!("File"), |m| {
            if m.item(Item::new(tr!("New project…"))) {
                self.actions.push(Action::NewProjectDialog);
            }
            if m.item(Item::new(tr!("Open project…")).keys(SC_OPEN_PROJECT)) {
                self.actions.push(Action::OpenProjectDialog);
            }
            m.submenu_if(tr!("Recent projects"), !self.recent.is_empty(), "", |m| {
                self.recent_menu(m)
            });
            if m.item(Item::new(tr!("Close project")).enabled(has_project)) {
                self.actions.push(Action::CloseProject);
            }
            m.separator();
            let root = self.project.as_ref().map(|p| p.root.clone());
            m.submenu_if(
                tr!("New file"),
                has_project,
                tr!("Open a project first"),
                |m| new_file_menu(m, &root.unwrap_or_default(), true, &mut self.actions),
            );
            if m.item(Item::new(tr!("Save")).keys(SC_SAVE).enabled(has_file))
                && let Some(a) = self.active_file()
            {
                self.actions.push(Action::Save(a));
            }
            if m.item(
                Item::new(tr!("Save all"))
                    .keys(SC_SAVE_ALL)
                    .enabled(has_doc),
            ) {
                self.actions.push(Action::SaveAll);
            }
            if m.item(
                Item::new(tr!("Close tab"))
                    .keys(SC_CLOSE_TAB)
                    .enabled(has_doc),
            ) && let Some(doc) = self.areas.focused().active()
            {
                let area = self.areas.focused().id;
                self.actions.push(Action::CloseTab(area, doc));
            }
            m.separator();
            if m.item(Item::new(tr!("Settings…")).keys(SC_SETTINGS)) {
                self.settings.open(self.emu.config_path());
            }
            m.separator();
            if m.item(Item::new(tr!("Quit"))) {
                self.actions.push(Action::Quit);
            }
        });
        m.submenu(tr!("Edit"), |m| {
            for (label, keys, mode) in [
                (tr!("Find…"), SC_FIND, find::Mode::Find),
                (tr!("Replace…"), SC_REPLACE, find::Mode::Replace),
            ] {
                if m.item(Item::new(label).keys(keys).enabled(has_text)) {
                    self.open_find(ctx, mode);
                }
            }
            for (label, keys, request) in [
                (tr!("Find next"), SC_FIND_NEXT, find::Request::Next),
                (
                    tr!("Find previous"),
                    SC_FIND_PREVIOUS,
                    find::Request::Previous,
                ),
            ] {
                if m.item(Item::new(label).keys(keys).enabled(has_text)) {
                    self.find_request(ctx, request);
                }
            }
            m.separator();
            for (label, keys, replacing) in [
                (tr!("Find in project…"), SC_FIND_IN_PROJECT, false),
                (tr!("Replace in project…"), SC_REPLACE_IN_PROJECT, true),
            ] {
                let item = Item::new(label)
                    .keys(keys)
                    .enabled(has_project)
                    .disabled_hover(tr!("No project open."));
                if m.item(item) {
                    self.actions.push(Action::FindInProject { replacing });
                }
            }
            m.separator();
            let item = Item::new(tr!("Go to definition"))
                .keys(SC_GO_TO_DEFINITION)
                .enabled(has_text)
                .hover(tr!("Shortcut in the editor: Ctrl+click on a name"));
            if m.item(item) {
                self.definition_at_cursor();
            }
            let item = Item::new(tr!("Go back"))
                .keys(SC_GO_BACK)
                .enabled(self.can_go_back());
            if m.item(item) {
                self.go_back();
            }
            if m.item(
                Item::new(tr!("Go to line…"))
                    .keys(SC_GO_TO_LINE)
                    .enabled(has_text),
            ) {
                self.open_find(ctx, find::Mode::GoToLine);
            }
        });
        m.submenu(tr!("View"), |m| {
            if m.item(Item::new(tr!("Search everywhere…")).keys(SC_SEARCH)) {
                // At the end of the frame: the click that chose the item must
                // not count as a click outside the box.
                self.actions.push(Action::Search(crate::finder::Tab::All));
            }
            m.separator();
            let fullscreen = crate::title_bar::is_fullscreen(ctx);
            if m.item(
                Item::new(tr!("Full screen"))
                    .keys(SC_FULLSCREEN)
                    .mark(theme::Mark::Check, fullscreen),
            ) {
                crate::title_bar::toggle_fullscreen(ctx);
            }
            m.separator();
            if m.item(Item::new(tr!("Larger text")).keys(SC_ZOOM_IN)) {
                self.font_size = (self.font_size + 1.0).min(crate::fonts::MAX_SIZE.into());
            }
            if m.item(Item::new(tr!("Smaller text")).keys(SC_ZOOM_OUT)) {
                self.font_size = (self.font_size - 1.0).max(crate::fonts::MIN_SIZE.into());
            }
            if m.item(Item::new(tr!("Normal size")).keys(SC_ZOOM_RESET)) {
                self.font_size = self.fonts.editor.size.into();
            }
            m.separator();
            let (foldable, folded) = self.active_text().map_or((false, false), |a| {
                let folding = &self.docs[a].folding;
                (folding.has_regions(), folding.has_folds())
            });
            for (label, keys, command, enabled) in [
                (
                    tr!("Fold or unfold the block"),
                    SC_FOLD,
                    FoldCommand::Toggle,
                    foldable,
                ),
                (tr!("Fold all"), SC_FOLD_ALL, FoldCommand::FoldAll, foldable),
                (
                    tr!("Unfold all"),
                    SC_UNFOLD_ALL,
                    FoldCommand::UnfoldAll,
                    folded,
                ),
            ] {
                if m.item(Item::new(label).keys(keys).enabled(enabled)) {
                    self.fold(command);
                }
            }
            m.separator();
            m.submenu(tr!("Profile"), |m| self.profiles_menu(m));
            m.separator();
            m.submenu(tr!("Interface"), |m| self.look_menu(m));
            m.submenu(tr!("Editor theme"), |m| self.themes_menu(m));
        });
        // The side bars show and hide the panels: only the search box needs
        // these commands.
        m.only_listed(|m| {
            m.submenu(tr!("Panels"), |m| {
                for pane in Place::ALL.map(|p| self.layout.icons(p)).concat() {
                    let open = self.layout.is_open(pane);
                    let item = Item::new(pane.title())
                        .pic(Pic::Pane(pane))
                        .mark(theme::Mark::Check, open);
                    if m.item(item) {
                        self.layout.set_open(pane, !open);
                    }
                }
            });
        });
        m.submenu(tr!("Project"), |m| {
            let enabled = has_project && !self.compile.is_busy();
            if m.item(Item::new(tr!("Build")).keys(SC_BUILD).enabled(enabled)) {
                self.actions.push(Action::Build { run: false });
            }
            if m.item(
                Item::new(tr!("Build and run"))
                    .keys(SC_BUILD_RUN)
                    .enabled(enabled),
            ) {
                self.actions.push(Action::Build { run: true });
            }
            m.separator();
            if m.item(Item::new(tr!("Project settings…")).enabled(has_project)) {
                self.actions.push(Action::ProjectSettings);
            }
        });
        m.submenu(tr!("Tools"), |m| {
            let item = Item::new(tr!("Calculator"))
                .keys(SC_CALC)
                .hover(tr!("Conversions and operations in HEX, DEC, OCT and BIN"))
                .mark(theme::Mark::Check, self.calc.open);
            if m.item(item) {
                self.calc.toggle();
            }
        });
        m.submenu(tr!("Emulator"), |m| self.emulator_menu(m, has_text));
        m.submenu(tr!("Help"), |m| {
            let item = Item::new(tr!("Documentation")).keys(SC_HELP).hover(tr!(
                "In the editor, F1 opens the help for the word under the cursor"
            ));
            if m.item(item) {
                // Ctrl+click: in a new tab, as for a link.
                self.show_help_home(ctx.input(|i| i.modifiers.command));
            }
            m.separator();
            let item = Item::new(tr!("About Kernal Studio"))
                .hover(tr!("Version, licence and check for updates"));
            if m.item(item) {
                self.about.open();
            }
        });
    }

    fn emulator_menu(&mut self, m: &mut Menu, has_text: bool) {
        let label = if self.emu.is_running() {
            tr!("Pause")
        } else {
            tr!("Run")
        };
        if m.item(Item::new(label).keys(SC_EMU_RUN)) {
            self.emu.toggle_run();
        }
        let item = Item::new(tr!("Stop"))
            .keys(SC_EMU_STOP)
            .enabled(!self.emu.is_idle())
            .hover(tr!("Stop the emulation and reset the machine"));
        if m.item(item) {
            self.emu.stop();
        }
        let item = Item::new(tr!("Step into")).keys(SC_EMU_STEP).hover(tr!(
            "One instruction (one line in BASIC), entering subroutines"
        ));
        if m.item(item) {
            self.step(StepKind::Into);
        }
        let item = Item::new(tr!("Step over"))
            .keys(SC_EMU_STEP_OVER)
            .hover(tr!(
                "One instruction (one line in BASIC), without entering subroutines"
            ));
        if m.item(item) {
            self.step(StepKind::Over);
        }
        let item = Item::new(tr!("Step out"))
            .keys(SC_EMU_STEP_OUT)
            .hover(tr!("Run until the subroutine returns (RTS, RETURN)"));
        if m.item(item) {
            self.step(StepKind::Out);
        }
        let item = Item::new(tr!("Run to cursor"))
            .keys(SC_EMU_RUN_TO_CURSOR)
            .enabled(has_text);
        if m.item(item) {
            self.run_to_cursor();
        }
        let item = Item::new(tr!("Set next statement"))
            .keys(SC_EMU_SET_NEXT)
            .enabled(has_text)
            .hover(tr!(
                "Sets the program counter to the cursor line, without executing code. \
                 Available when the program is paused."
            ));
        if m.item(item) {
            self.set_next_statement();
        }
        let item = Item::new(tr!("Toggle breakpoint"))
            .keys(SC_TOGGLE_BREAKPOINT)
            .enabled(has_text);
        if m.item(item)
            && let (Some(a), Some((line, _))) = (self.active_text(), self.cursor)
        {
            self.bps.toggle_line(&self.docs[a].path, line);
        }
        if m.item(Item::new(tr!("Delete all breakpoints")).enabled(!self.bps.is_empty())) {
            self.bps.clear();
        }
        if m.item(Item::new(tr!("Reset"))) {
            self.emu.send(Command::Reset);
        }
        let other = self.machine_video().other();
        let item = Item::new(tr!("Switch to {standard}", standard = other.name()))
            .hover(self.switch_video_hint());
        if m.item(item) {
            self.emu.send(Command::SetVideoStandard(other));
        }
        m.separator();
        if m.item(Item::new(tr!("Load a program…"))) {
            self.emu_actions.push(EmuAction::LoadProgram);
        }
        let has_drive = self.emu.has_drive();
        m.submenu_if(
            tr!("Drive 8"),
            has_drive,
            tr!(
                "1541 drive not available: its ROM is set in File ▸ Settings ▸ Emulator ▸ C64 \
                 ROMs."
            ),
            |m| {
                let on = self.emu.drive_on();
                // A 1551 is always on.
                if !self.emu.has_1551() {
                    let item = Item::new(tr!("Drive 8 switched on"))
                        .hover(tr!(
                            "The emulation is faster when the drive is off. Once switched on, \
                             the drive is ready after about two seconds."
                        ))
                        .mark(theme::Mark::Check, on);
                    if m.item(item) {
                        self.emu.send(Command::DrivePower(!on));
                    }
                    m.separator();
                }
                if m.item(Item::new(tr!("Insert a disk…"))) {
                    self.emu_actions.push(EmuAction::InsertDisk);
                }
                let has_disk = self.emu.has_disk();
                if m.item(Item::new(tr!("Eject the disk")).enabled(has_disk)) {
                    self.emu.send(Command::InsertDisk(None));
                }
                let item = Item::new(tr!("Save the disk as…"))
                    .enabled(has_disk)
                    .hover(tr!(
                        "The changes made by programs are kept only if the disk is saved"
                    ));
                if m.item(item) {
                    self.emu_actions.push(EmuAction::SaveDisk);
                }
                // The debugger of the drive: a 1541, switched on.
                if !self.emu.context().drive_1541 {
                    return;
                }
                m.separator();
                let paused = !self.emu.is_running() && !self.emu.is_idle();
                for (label, keys, kind, hover) in [
                    (
                        tr!("Step into (1541)"),
                        Some(SC_DRIVE_STEP),
                        StepKind::Into,
                        tr!("One instruction of the drive's processor, entering subroutines"),
                    ),
                    (
                        tr!("Step over (1541)"),
                        Some(SC_DRIVE_STEP_OVER),
                        StepKind::Over,
                        tr!(
                            "One instruction of the drive's processor, without entering \
                             subroutines"
                        ),
                    ),
                    (
                        tr!("Step out (1541)"),
                        None,
                        StepKind::Out,
                        tr!("Run until the drive's subroutine returns (RTS, RTI)"),
                    ),
                ] {
                    let mut item = Item::new(label).enabled(paused).hover(hover);
                    if let Some(keys) = keys {
                        item = item.keys(keys);
                    }
                    if m.item(item) {
                        self.drive_step(kind);
                    }
                }
            },
        );
        m.submenu(tr!("Datasette"), |m| {
            let tape = self.emu.datasette();
            if m.item(Item::new(tr!("Insert a tape…"))) {
                self.emu_actions.push(EmuAction::InsertTape);
            }
            if m.item(Item::new(tr!("Insert a blank tape"))) {
                self.emu.send(Command::InsertTape(Some((
                    c64_core::tape::Tape::default(),
                    tr!("blank tape").into(),
                    0,
                ))));
            }
            if m.item(Item::new(tr!("Take the tape out")).enabled(tape.has_tape)) {
                self.emu.send(Command::InsertTape(None));
            }
            m.separator();
            use crate::icons::Symbol;
            for (key, symbol, label, hover) in [
                (
                    TapeKey::Play,
                    Symbol::Play,
                    tr!("Press PLAY"),
                    tr!("The tape moves when the C64 starts the motor"),
                ),
                (
                    TapeKey::Record,
                    Symbol::Dot,
                    tr!("Press RECORD and PLAY"),
                    tr!("The recording overwrites the rest of the tape"),
                ),
                (
                    TapeKey::Stop,
                    Symbol::Stop,
                    tr!("Press STOP"),
                    tr!("All keys up"),
                ),
                (
                    TapeKey::Rewind,
                    Symbol::Rewind,
                    tr!("Rewind"),
                    tr!("Rewinds the tape while the C64 runs the motor"),
                ),
                (
                    TapeKey::FastForward,
                    Symbol::FastForward,
                    tr!("Fast forward"),
                    tr!("Winds the tape forward while the C64 runs the motor"),
                ),
            ] {
                let item = Item::new(label)
                    .pic(Pic::Symbol(symbol))
                    .enabled(tape.has_tape)
                    .hover(hover);
                if m.item(item) {
                    self.emu.send(Command::TapeKey(key));
                }
            }
            m.separator();
            let item = Item::new(tr!("Save the tape as…"))
                .enabled(tape.has_tape)
                .hover(tr!(
                    "The recordings made by programs are kept only if the tape is saved"
                ));
            if m.item(item) {
                self.emu_actions.push(EmuAction::SaveTape);
            }
        });
        // The cartridges are the C64's: a C16 or Plus/4 does not take them.
        if !self.emu.snapshot().machine.has_ted() {
            m.submenu(tr!("Cartridge"), |m| {
                let item = Item::new(tr!("Plug a cartridge in…"))
                    .hover(tr!("CRT file. The C64 restarts."));
                if m.item(item) {
                    self.emu_actions.push(EmuAction::InsertCartridge);
                }
                let item = Item::new(tr!("Take the cartridge out"))
                    .enabled(self.emu.has_cartridge())
                    .hover(tr!("The C64 restarts."));
                if m.item(item) {
                    self.emu.send(Command::InsertCartridge(None));
                }
                let item = Item::new(tr!("Freeze"))
                    .enabled(self.emu.can_freeze_cartridge())
                    .hover(tr!(
                        "Interrupts the program and opens the menu of the cartridge (Action \
                         Replay)"
                    ));
                if m.item(item) {
                    self.emu.send(Command::FreezeCartridge);
                }
                let item = Item::new(tr!("Save the cartridge as…"))
                    .enabled(self.emu.cartridge_flash().is_some())
                    .hover(tr!(
                        "Saves the cartridge to a CRT file, including its flash memory \
                         (EasyFlash)"
                    ));
                if m.item(item) {
                    self.emu_actions.push(EmuAction::SaveCartridge);
                }
            });
        }
        let warp = self.emu.warp();
        let item = Item::new(tr!("Warp: maximum speed")).mark(theme::Mark::Check, warp);
        if m.item(item) {
            self.emu.set_warp(!warp);
        }
        m.separator();
        let video = if self.emu.is_recording() {
            tr!("Stop the video recording")
        } else {
            tr!("Record a GIF video…")
        };
        if m.item(Item::new(video)) {
            self.status = self.emu.toggle_recording().or(self.status.take());
        }
        m.separator();
        m.submenu(tr!("Snapshots"), |m| self.snapshots_menu(m));
        if m.item(Item::new(tr!("Reload the ROMs"))) {
            self.status = self.emu.reload_roms();
        }
        m.separator();
        let muted = self.emu.muted();
        let mut item = Item::new(tr!("Sound muted"))
            .enabled(self.emu.has_audio())
            .mark(theme::Mark::Check, muted);
        if let Some(e) = &self.emu.audio_error {
            item = item.disabled_hover(tr!("No sound: {error}", error = e));
        }
        if m.item(item)
            && let Err(e) = self.emu.set_muted(!muted)
        {
            self.error(e);
        }
        m.ui(|ui| {
            ui.horizontal(|ui| {
                // In line with the text of the menu items.
                ui.add_space(theme::MENU_GUTTER);
                ui.label(tr!("Volume"));
                let mut volume = self.emu.volume();
                let r = ui
                    .add_enabled(
                        self.emu.has_audio(),
                        egui::Slider::new(&mut volume, 0..=100).suffix(" %"),
                    )
                    .on_hover_text(tr!("Volume of the emulator and the music editor"));
                let r = match &self.emu.audio_error {
                    Some(e) => r.on_disabled_hover_text(tr!("No sound: {error}", error = e)),
                    None => r,
                };
                // Written to c64.toml once the slider is released.
                let release = r.drag_stopped() || (r.changed() && !r.dragged());
                if (r.changed() || release)
                    && let Err(e) = self.emu.set_volume(volume, release)
                {
                    self.error(e);
                }
            });
        });
        // A C16 or Plus/4 has neither a SID nor a VIC-II.
        if self.emu.snapshot().machine.has_ted() {
            return;
        }
        use c64_core::sid::SidModel;
        let mut model = self.emu.sid_model();
        m.heading(tr!("SID:"));
        for (value, label, hint) in [
            (
                SidModel::Mos6581,
                "6581",
                tr!("Original C64: non-linear filter, audible digitised samples"),
            ),
            (SidModel::Mos8580, "8580", tr!("C64C: more linear filter")),
        ] {
            let item = Item::new(label)
                .hover(hint)
                .mark(theme::Mark::Dot, model == value);
            if m.item(item) {
                model = value;
            }
        }
        if model != self.emu.sid_model() {
            self.choose_sid_model(model);
        }
        use c64_core::VicModel;
        let standard = self.machine_video();
        let mut vic = self.emu.vic_model();
        m.heading(tr!("VIC-II:"));
        for (value, hint) in [
            (VicModel::Old, tr!("Original C64")),
            (
                VicModel::New,
                tr!("C64C: grey dots when a color register is written"),
            ),
        ] {
            let item = Item::new(value.chip(standard))
                .hover(hint)
                .mark(theme::Mark::Dot, vic == value);
            if m.item(item) {
                vic = value;
            }
        }
        if vic != self.emu.vic_model()
            && let Err(e) = self.emu.set_vic_model(vic)
        {
            self.error(e);
        }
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

    /// Sends the breakpoints to the emulator if they changed, and saves them
    /// with the project.
    fn sync_breakpoints(&mut self) {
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

    /// Saves the folded blocks with the project if they changed.
    fn sync_folds(&mut self) {
        for doc in &mut self.docs {
            if let Some(folds) = doc.take_folds() {
                self.folds.set(&doc.path, folds);
            }
        }
        if let Err(e) = self.folds.save() {
            self.error(tr!("Cannot save the folded blocks: {error}", error = e));
        }
    }

    /// Saves breakpoints and watched variables in the project.
    fn save_debug_state(&mut self) {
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
    fn step(&mut self, step: StepKind) {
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
    fn basic_is_started(&mut self) -> bool {
        let started = !self.emu.is_idle();
        if !started {
            self.info(tr!("Run the BASIC program first (Build and run)."));
        }
        started
    }

    /// Runs to the cursor line (addresses from the last build).
    fn run_to_cursor(&mut self) {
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
    fn set_next_statement(&mut self) {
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
    fn drive_step(&mut self, kind: StepKind) {
        if !self.emu.context().drive_1541 || self.emu.is_running() || self.emu.is_idle() {
            return;
        }
        self.layout.set_open(Pane::DriveDisasm, true);
        self.emu.send(Command::DriveStep(kind));
    }

    fn follow_execution(&mut self) {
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
    fn breakpoints_section(&mut self, ui: &mut Ui) {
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
    fn history_section(&mut self, ui: &mut Ui) {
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
    fn debugs_basic(&self) -> bool {
        let main = self.project.as_ref().and_then(|p| p.main_path());
        self.bps.is_basic() || main.is_some_and(|m| is_basic_file(&m))
    }

    /// Watched variables.
    fn watches_section(&mut self, ui: &mut Ui) {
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

    /// Toolbar: icon buttons in groups (files, build, machine, stepping;
    /// settings and help on the right); the name of each action is in its
    /// tooltip. Buttons that do not apply in the context are hidden.
    fn toolbar(&mut self, ui: &mut Ui) {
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

    /// Layout profiles (View menu): choice of the shown one, reset.
    fn profiles_menu(&mut self, m: &mut Menu) {
        let active = self.layout.active_index();
        for (i, p) in self.layout.profiles().to_vec().iter().enumerate() {
            if m.item(Item::new(p.name()).mark(theme::Mark::Dot, i == active)) {
                self.layout.set_active(i);
            }
        }
        m.separator();
        let item = Item::new(tr!("Reset this profile"))
            .pic(Pic::Symbol(crate::icons::Symbol::Undo))
            .hover(tr!("Default panels and placements"));
        if m.item(item) {
            self.layout.reset_active();
        }
    }

    /// Panels docked at a placement: stacked top to bottom on the sides, side
    /// by side at the bottom; the split between two panels moves with the
    /// mouse.
    fn dock(&mut self, ui: &mut Ui, place: Place, now: f64) {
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
                // The screen keeps its proportions (384 × 272 on PAL, plus
                // its two rows of controls); the others share the room.
                let default = if pane == Pane::Screen && !across {
                    let t = self.emu.snapshot().timing;
                    ui.available_width() * t.frame_height as f32 / t.frame_width as f32 + 80.0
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
    fn pane(&mut self, ui: &mut Ui, pane: Pane, now: f64) {
        layout::pane_header(ui, &mut self.layout, pane);
        self.pane_body(ui, pane, now);
    }

    /// Panels taken out into windows, centered when opened. Each profile keeps
    /// the position and size of its open windows.
    fn pane_windows(&mut self, ctx: &egui::Context, now: f64) {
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
    fn pane_body(&mut self, ui: &mut Ui, pane: Pane, now: f64) {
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

    fn status_bar(&mut self, ui: &mut Ui) {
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

    fn project_panel(&mut self, ui: &mut Ui) {
        let Some(project) = &self.project else {
            ui.label(RichText::new(tr!("No project open.")).weak());
            return;
        };
        let root = project.root.clone();
        let main = project.main_path();
        let active_path = self
            .active()
            .and_then(|a| self.docs.get(a))
            .map(|d| d.path.clone());

        ui.horizontal(|ui| {
            ui.label(RichText::new(&project.config.name).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                use crate::icons::{Symbol, symbol_button};
                if symbol_button(ui, Symbol::Refresh)
                    .on_hover_text(tr!("Refresh"))
                    .clicked()
                {
                    self.actions.push(Action::RefreshTree);
                }
                if symbol_button(ui, Symbol::NewFolder)
                    .on_hover_text(tr!("New folder"))
                    .clicked()
                {
                    self.actions.push(Action::NewEntryDialog {
                        dir: root.clone(),
                        is_dir: true,
                    });
                }
                let new_file = symbol_button(ui, Symbol::NewFile).on_hover_text(tr!("New file"));
                theme::drop_down(&new_file, |ui| {
                    new_file_menu(&mut Menu::draw(ui), &root, true, &mut self.actions)
                });
            });
        });
        ui.separator();

        let tree = &self.tree;
        let actions = &mut self.actions;
        let ctx = TreeCtx {
            main: main.as_deref(),
            active: active_path.as_deref(),
            git: &self.git,
        };
        egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
            show_tree(ui, tree, &ctx, actions);
            // Right-click in the empty space: creation at the root.
            let rest = ui.allocate_response(
                ui.available_size().max(Vec2::new(0.0, 40.0)),
                Sense::click(),
            );
            theme::context_menu(&rest, |ui| entry_menu(ui, &root, actions));
            drop_target(ui, &rest, &root, actions);
        });
        tree_drag_ghost(ui.ctx());
    }

    /// The areas of the editor view, and the lines that resize them.
    fn areas_view(&mut self, ui: &mut Ui) {
        let (rects, dividers) = self.areas.rects(ui.max_rect());
        // Before drawing: the area pressed has the keyboard and the commands.
        let pressed = ui
            .input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()))
            .flatten()
            .filter(|&p| ui.ctx().layer_id_at(p) == Some(ui.layer_id()));
        if let Some(p) = pressed
            && let Some(&(area, _)) = rects.iter().find(|(_, r)| r.contains(p))
            && area != self.areas.focused().id
        {
            self.areas.focus(area);
            self.selected_result = None;
        }
        for doc in &mut self.docs {
            let id = doc.id;
            doc.hide_assets(|area| self.areas.shows(area, id));
        }
        for (area, rect) in rects {
            let margin = egui::Frame::central_panel(ui.style()).inner_margin;
            let mut content = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("area", area))
                    .max_rect(rect - margin)
                    .layout(Layout::top_down(Align::Min)),
            );
            content.set_clip_rect(rect.intersect(ui.clip_rect()));
            self.area(&mut content, area, rect);
        }
        for d in dividers {
            let sense = Sense::drag();
            let r = ui.interact(d.rect, ui.scope_id().with(("divider", d.cut)), sense);
            let active = r.hovered() || r.dragged();
            if active {
                ui.set_cursor_icon(match d.axis {
                    Axis::Horizontal => egui::CursorIcon::ResizeHorizontal,
                    Axis::Vertical => egui::CursorIcon::ResizeVertical,
                });
            }
            if r.dragged()
                && let Some(p) = r.interact_pointer_pos()
            {
                self.areas.drag(&d, d.axis.at(p) - GAP / 2.0);
                ui.ctx().request_repaint();
            }
            let v = &ui.visuals().widgets;
            let stroke = if r.dragged() {
                v.active.fg_stroke
            } else if active {
                v.hovered.fg_stroke
            } else {
                v.noninteractive.bg_stroke
            };
            let c = d.rect.center();
            match d.axis {
                Axis::Horizontal => ui.painter().vline(c.x, d.rect.y_range(), stroke),
                Axis::Vertical => ui.painter().hline(d.rect.x_range(), c.y, stroke),
            };
        }
        // The commands work on the view of the area that has the focus.
        let focused = self.areas.focused().id;
        if let Some(i) = self.active()
            && let Err(e) = self.docs[i].use_view(focused)
        {
            self.error(e);
        }
        if let Some(dragged) = egui::DragAndDrop::payload::<TabDrag>(ui.ctx())
            && let Some(i) = self.index_of(dragged.doc)
        {
            drag_ghost(ui.ctx(), tab_title(&self.docs[i], &self.help));
        }
    }

    /// An area: its tabs, then the document shown. A tab dropped on it goes
    /// there.
    fn area(&mut self, ui: &mut Ui, area: AreaId, rect: Rect) {
        let Some(shown) = self.areas.get(area) else {
            return;
        };
        let (has_tabs, active) = (!shown.tabs().is_empty(), shown.active());
        if has_tabs {
            self.tabs_bar(ui, area, rect);
            ui.separator();
        }
        let body = rect.with_min_y(ui.cursor().top());
        // Without a project, only documentation tabs can be open.
        if self.project.is_none() && active.is_none() && area == self.areas.focused().id {
            self.welcome(ui);
        } else {
            self.editor(ui, area);
        }
        let ctx = ui.ctx().clone();
        let Some(dragged) = egui::DragAndDrop::payload::<TabDrag>(&ctx) else {
            return;
        };
        if dragged.area == area || !pointer_over(ui, body) {
            return;
        }
        let accent = ui.visuals().selection.bg_fill;
        ui.painter().rect(
            body.shrink(2.0),
            3.0,
            accent.gamma_multiply(0.15),
            Stroke::new(1.5, accent),
            egui::StrokeKind::Inside,
        );
        if ctx.input(|i| i.pointer.any_released()) {
            self.actions.push(Action::MoveTab {
                from: dragged.area,
                doc: dragged.doc,
                to: area,
                at: None,
            });
        }
    }

    fn tabs_bar(&mut self, ui: &mut Ui, area: AreaId, rect: Rect) {
        let Some(shown) = self.areas.get(area) else {
            return;
        };
        let (tabs, active) = (shown.tabs().to_vec(), shown.active());
        let focused = self.areas.focused().id == area;
        let mut places: Vec<Rect> = Vec::new();
        egui::ScrollArea::horizontal()
            .id_salt("tabs")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for id in tabs {
                        let Some(i) = self.index_of(id) else {
                            continue;
                        };
                        let doc = &self.docs[i];
                        let selected = active == Some(id);
                        let label = tab_title(doc, &self.help);
                        let (icon, hint) = if let Some(help) = &doc.help {
                            (TabIcon::Help, help.manual_title(&self.help).to_owned())
                        } else {
                            let path = doc.path.display();
                            match self.git.file_change(&doc.path) {
                                _ if !self.git.has_repo() => (TabIcon::None, path.to_string()),
                                Some(c) => (
                                    TabIcon::Git(Some(c)),
                                    format!("{path}\n{}", tr!("Git: {state}", state = c.label())),
                                ),
                                None => (
                                    TabIcon::Git(None),
                                    format!("{path}\n{}", tr!("Git: up to date")),
                                ),
                            }
                        };
                        let r = tab_widget(ui, id, selected, focused, &label, doc.is_dirty(), icon);
                        places.push(r.tab.rect);
                        r.tab.dnd_set_drag_payload(TabDrag { area, doc: id });
                        let tab = r.tab.on_hover_text(hint);
                        if r.close.on_hover_text(tr!("Close")).clicked() || tab.middle_clicked() {
                            self.actions.push(Action::CloseTab(area, id));
                        } else if tab.clicked() {
                            self.actions.push(Action::Activate(area, id));
                        }
                        theme::context_menu(&tab, |ui| {
                            if doc.help.is_none() && ui.button(tr!("Save")).clicked() {
                                self.actions.push(Action::Save(i));
                            }
                            if ui.button(tr!("Close")).clicked() {
                                self.actions.push(Action::CloseTab(area, id));
                            }
                            ui.separator();
                            for (label, axis) in [
                                (tr!("Split right"), Axis::Horizontal),
                                (tr!("Split down"), Axis::Vertical),
                            ] {
                                if ui.button(label).clicked() {
                                    self.actions.push(Action::SplitTab(area, id, axis));
                                }
                            }
                        });
                    }
                });
            });
        // A tab dropped on the bar goes between two others.
        let bar = rect.with_max_y(ui.cursor().top());
        let ctx = ui.ctx().clone();
        let Some(dragged) = egui::DragAndDrop::payload::<TabDrag>(&ctx) else {
            return;
        };
        let Some(p) = ctx.pointer_interact_pos().filter(|_| pointer_over(ui, bar)) else {
            return;
        };
        let at = places.iter().filter(|r| r.center().x < p.x).count();
        let x = match places.get(at) {
            Some(next) => next.left() - 1.0,
            None => places.last().map_or(bar.left(), |r| r.right() + 1.0),
        };
        if let Some(tab) = places.first() {
            let accent = ui.visuals().selection.bg_fill;
            ui.painter()
                .vline(x, tab.y_range(), Stroke::new(2.0, accent));
        }
        if ctx.input(|i| i.pointer.any_released()) {
            self.actions.push(Action::MoveTab {
                from: dragged.area,
                doc: dragged.doc,
                to: area,
                at: Some(at),
            });
        }
    }

    /// Documentation shown in tab `i`.
    fn help_tab(&mut self, ui: &mut Ui, i: usize, area: AreaId) {
        let focused = self.leave_text(ui, area);
        let theme = self.shown_themes().1.clone();
        let keyboard = focused && !self.is_blocked() && !self.emu.keyboard_captured();
        let Some(help) = &mut self.docs[i].help else {
            return;
        };
        match help.ui(ui, &mut self.help, &theme, keyboard) {
            Some(HelpEvent::OpenSettings) => self.settings.open_docs(self.emu.config_path()),
            Some(HelpEvent::OpenTab(tab)) => self.open_help_behind(area, *tab),
            None => {}
        }
    }

    /// Something else than text is shown in an area: no cursor nor help popup
    /// there. Returns whether the area has the focus.
    fn leave_text(&mut self, ui: &Ui, area: AreaId) -> bool {
        self.hover.take_if(|h| h.area == area);
        let focused = self.areas.focused().id == area;
        if focused {
            self.cursor = None;
            if std::mem::take(&mut self.focus_editor) {
                // The text of the previous tab no longer has the keyboard.
                ui.memory_mut(|m| m.stop_text_input());
            }
        }
        focused
    }

    /// Document shown in an area.
    fn editor(&mut self, ui: &mut Ui, area: AreaId) {
        let focused = self.areas.focused().id == area;
        let shown = self.areas.get(area).and_then(|a| a.active());
        let Some(i) = shown.and_then(|doc| self.index_of(doc)) else {
            ui.centered_and_justified(|ui| {
                ui.label(
                    RichText::new(tr!("Select a file in the project tree."))
                        .color(ui.visuals().weak_text_color()),
                );
            });
            self.hover.take_if(|h| h.area == area);
            if focused {
                self.cursor = None;
            }
            return;
        };
        if self.docs[i].help.is_some() {
            self.help_tab(ui, i, area);
            return;
        }
        if let Err(e) = self.docs[i].use_view(area) {
            ui.colored_label(ui.visuals().error_fg_color, e);
            return;
        }
        let video = self.project_video();
        if self.docs[i].asset.is_some() {
            self.leave_text(ui, area);
        }
        if let Some(change) = self.docs[i].disk_change {
            let doc = &self.docs[i];
            let can_save = doc.can_save();
            disk_bar(ui, change, i, (area, doc.id), can_save, &mut self.actions);
        }
        let blocked = self.is_blocked();
        if let Some(asset) = &mut self.docs[i].asset {
            let context = asset_ui::AssetContext {
                chargen: self.chargen.as_deref(),
                keyboard: focused && !blocked && !self.emu.keyboard_captured(),
                sound: self.emu.music_sink(),
                sound_error: self.emu.audio_error.as_deref(),
                sid_model: self.emu.sid_model(),
                video,
            };
            let message = asset.ui(ui, &context);
            let open = asset.open.take();
            if let Some(msg) = message {
                let wrote = !msg.1;
                self.status = Some(msg);
                if wrote {
                    self.refresh_tree();
                } else {
                    // Refused because the file changed: the bar asks.
                    self.check_asset(i);
                }
            }
            if let Some(path) = open {
                self.refresh_tree();
                self.actions.push(Action::OpenFile(path));
            }
            return;
        }
        // Before the text is shown: a replacement changes it.
        let mut found = Arc::default();
        let mut current = None;
        if focused && self.find.is_open() {
            let (start, end) = self.editor_selection(ui.ctx());
            if self.find.is_searching() {
                found = self.find.matches(&self.docs[i].text);
            }
            current = Some(start..end);
            let position = found.iter().position(|r| *r == (start..end));
            if let Some(request) = self.find.show(ui, position, found.len()) {
                let ctx = ui.ctx().clone();
                self.find_request(&ctx, request);
                ctx.request_repaint();
            }
            found = if self.find.is_searching() {
                self.find.matches(&self.docs[i].text)
            } else {
                Arc::default()
            };
        }
        let font = FontId::new(self.font_size, crate::fonts::editor_family());
        let theme = self.shown_themes().1.clone();
        // Breakpoints and line being executed (machine paused).
        let bp_lines = self.bps.lines_of(&self.docs[i].path);
        let exec_line = if self.emu.is_running() {
            None
        } else {
            self.bps
                .execution_line(self.emu.snapshot())
                .filter(|(f, _)| c64_toolchain::same_file(f, &self.docs[i].path))
                .map(|(_, l)| l)
        };
        let doc = &mut self.docs[i];
        // Blocks changed since the last commit of the branch.
        let hunks = doc.hunks();
        // Requested jump (clicked build error, execution): its line must be
        // visible, and the scrolling is asked inside the `ScrollArea`, which
        // would ignore it afterwards.
        let goto = self.pending_goto.take_if(|_| focused).map(|(line, col)| {
            doc.folding.sync(&doc.text);
            doc.folding.reveal(line.saturating_sub(1));
            let at = doc.char_index(line, col);
            at..at
        });
        let select = self.pending_select.take_if(|_| focused);
        if let Some(range) = &select {
            self.selected_result = Some(range.clone());
            doc.folding.sync(&doc.text);
            let line = doc.line_col(range.start).0;
            doc.folding.reveal(line - 1);
        }
        let centered = goto.is_some();
        let goto = goto.or(select).map(|r| {
            egui::text::CCursorRange::two(
                egui::text::CCursor::new(r.start),
                egui::text::CCursor::new(r.end),
            )
        });
        let mut scroll_to_cursor = doc.folding.take_scroll();
        let editor_id = editor_id(area, &doc.path);
        if focused {
            share_undo(ui.ctx(), doc, editor_id);
        }
        // Shared by the layouter (called again on each edit) and the gutter.
        let folding = RefCell::new(&mut doc.folding);
        let language = doc.language;
        let cache = &mut doc.highlight_cache;

        let mut layouter = |ui: &Ui, buf: &dyn TextBuffer, _wrap_width: f32| {
            let text = buf.as_str();
            let mut hasher = DefaultHasher::new();
            (text, &theme, font.size.to_bits()).hash(&mut hasher);
            let hash = hasher.finish();
            let job = match cache {
                Some((h, job)) if *h == hash => job.clone(),
                _ => {
                    let job = Arc::new(highlight::layout_job(text, language, font.clone(), |k| {
                        theme.token(k)
                    }));
                    *cache = Some((hash, job.clone()));
                    job
                }
            };
            let mut job = (*job).clone();
            job.wrap.max_width = f32::INFINITY;
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            let mut folding = folding.borrow_mut();
            folding.sync(text);
            folding.apply(galley)
        };

        // The keys handled here never reach the TextEdit, which would
        // otherwise keep the cursor in view itself (Enter on the last line).
        scroll_to_cursor |= indent_keys(ui, editor_id, &mut doc.text);

        let line_count = doc.text.split('\n').count().max(1);
        let gutter_chars = line_count.to_string().len().max(3) as f32;
        let char_width = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
        // Strip of Git changes, room for the breakpoint dot, then the line
        // numbers and the fold arrows.
        let git_width = 6.0;
        let dot_width = (self.font_size * 1.1).max(14.0);
        let fold_width = (self.font_size * 1.2).max(14.0);
        let gutter_width = git_width + dot_width + gutter_chars * char_width + 4.0 + fold_width;
        let mut marks: Vec<Option<HunkKind>> = vec![None; line_count];
        for h in hunks.iter().filter(|h| h.kind() != HunkKind::Deleted) {
            for line in h.new.clone().filter(|&l| l < line_count) {
                marks[line] = Some(h.kind());
            }
        }
        // Block under the pointer in the Git strip (line from 0): added or
        // changed lines, or a deletion just above or below the line.
        let hunk_at = |line: usize, upper: bool| -> Option<Hunk> {
            hunks
                .iter()
                .find(|h| h.new.contains(&line))
                .or_else(|| {
                    let deleted = |s: usize| {
                        hunks
                            .iter()
                            .find(|h| h.kind() == HunkKind::Deleted && h.new.start == s)
                    };
                    if upper {
                        deleted(line).or_else(|| deleted(line + 1))
                    } else {
                        deleted(line + 1).or_else(|| deleted(line))
                    }
                })
                .cloned()
        };
        let line_color = theme.editor(EditorColor::LineNumbers);
        // Editor background, up to the edges of the area.
        let clip = ui.clip_rect();
        let background = egui::Rect::from_min_max(
            egui::pos2(clip.left(), ui.cursor().top()),
            clip.right_bottom(),
        );
        ui.painter()
            .rect_filled(background, 0.0, theme.editor(EditorColor::Background));
        ui.visuals_mut().selection.bg_fill = theme.editor(EditorColor::Selection);
        // egui draws the selected text in this colour.
        ui.visuals_mut().selection.stroke.color = theme.editor(EditorColor::Text);
        ui.visuals_mut().text_cursor.stroke.color = theme.editor(EditorColor::Cursor);
        // No fade-out gradient at the edges of the text.
        ui.spacing_mut().scroll.fade.strength = 0.0;

        let mut scroll_area = egui::ScrollArea::both()
            .id_salt(("editor", &doc.path))
            .auto_shrink(false);
        if std::mem::take(&mut doc.restore_scroll) && goto.is_none() {
            scroll_area = scroll_area.scroll_offset(doc.scroll);
        }
        let output = scroll_area.show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let (_, gutter) = ui.allocate_space(Vec2::new(gutter_width, 0.0));
                let output = egui::TextEdit::multiline(&mut doc.text)
                    .id(editor_id)
                    .font(font.clone())
                    .code_editor()
                    .lock_focus(true)
                    .desired_width(f32::INFINITY)
                    .desired_rows(40)
                    .frame(egui::Frame::NONE)
                    .layouter(&mut layouter)
                    .show(ui);
                // As high as the text: the height available is only that of the
                // view, and the lines below it would not answer to clicks.
                let gutter = gutter.with_max_y(output.response.response.rect.bottom());
                let gutter_resp = ui.interact(gutter, editor_id.with("gutter"), Sense::click());
                let cursor_rect = |cursor| {
                    output
                        .galley
                        .pos_from_cursor(cursor)
                        .translate(output.galley_pos.to_vec2())
                };
                if let Some(range) = goto {
                    let rect = cursor_rect(range.secondary).union(cursor_rect(range.primary));
                    // A search result already in view does not move the text.
                    if centered || !ui.clip_rect().contains_rect(rect) {
                        ui.scroll_to_rect(rect.expand(40.0), Some(Align::Center));
                    }
                } else if scroll_to_cursor && let Some(range) = output.state.cursor.char_range() {
                    ui.scroll_to_rect(cursor_rect(range.primary).expand(2.0), None);
                }

                // Line numbers aligned on the shown lines, breakpoints and
                // execution line (one line = one row: no automatic
                // wrapping).
                let painter = ui.painter();
                let bp_color = Color32::from_rgb(0xe0, 0x40, 0x40);
                let text_right = output.response.response.rect.right();
                let mut clicked_line = None;
                let mut clicked_hunk = None;
                let mut clicked_fold = None;
                let folding = folding.borrow();
                let fold_left = gutter.right() - fold_width;
                let pointer = gutter_resp
                    .clicked()
                    .then(|| gutter_resp.interact_pointer_pos())
                    .flatten();
                let in_strip = |p: egui::Pos2| p.x < gutter.left() + git_width + 2.0;
                let hover = gutter_resp.hover_pos().filter(|&p| in_strip(p));
                let rows = output.galley.rows.len();
                paint_results(painter, &output, &found, current.as_ref(), &folding);
                for (n, row) in output.galley.rows.iter().enumerate() {
                    if folding.is_hidden(n) {
                        continue;
                    }
                    let line = n + 1;
                    let y = output.galley_pos.y + row.pos.y;
                    let h = row.rect().height().max(font.size);
                    // Git changes: green strip (addition), blue
                    // (modification), red triangle (deletion).
                    if let Some(Some(kind)) = marks.get(n) {
                        let color = match kind {
                            HunkKind::Added => Color32::from_rgb(0x60, 0xc0, 0x60),
                            _ => Color32::from_rgb(0x50, 0x90, 0xe0),
                        };
                        let strip = egui::Rect::from_min_max(
                            egui::pos2(gutter.left() + 1.0, y),
                            egui::pos2(gutter.left() + git_width - 1.0, y + h),
                        );
                        painter.rect_filled(strip, 0.0, color);
                    }
                    for edge in hunks
                        .iter()
                        .filter(|hk| hk.kind() == HunkKind::Deleted)
                        .filter_map(|hk| match hk.new.start {
                            s if s == n => Some(y),
                            s if s == n + 1 && n + 1 == rows => Some(y + h),
                            _ => None,
                        })
                    {
                        let x = gutter.left();
                        painter.add(egui::Shape::convex_polygon(
                            vec![
                                egui::pos2(x, edge - 4.0),
                                egui::pos2(x + git_width + 1.0, edge),
                                egui::pos2(x, edge + 4.0),
                            ],
                            Color32::from_rgb(0xe0, 0x50, 0x50),
                            Stroke::NONE,
                        ));
                    }
                    if let Some(p) = hover
                        && p.y >= y
                        && p.y < y + h
                        && hunk_at(n, p.y < y + h / 2.0).is_some()
                    {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if exec_line == Some(line) {
                        let band = egui::Rect::from_min_max(
                            egui::pos2(gutter.left(), y),
                            egui::pos2(text_right, y + h),
                        );
                        painter.rect_filled(
                            band,
                            0.0,
                            Color32::from_rgba_unmultiplied(0xe5, 0xc0, 0x40, 40),
                        );
                    }
                    painter.text(
                        egui::pos2(fold_left, y),
                        Align2::RIGHT_TOP,
                        line.to_string(),
                        font.clone(),
                        line_color,
                    );
                    let region = folding.region(n);
                    if let Some(region) = region {
                        let folded = folding.is_folded(n);
                        let arrow = egui::Rect::from_min_max(
                            egui::pos2(fold_left, y),
                            egui::pos2(gutter.right(), y + h),
                        );
                        let hovered = gutter_resp.hover_pos().is_some_and(|p| arrow.contains(p));
                        if hovered {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        let color = if hovered || folded {
                            theme.token(highlight::TokenKind::Text)
                        } else {
                            line_color
                        };
                        paint_fold_arrow(painter, arrow.center(), h * 0.2, folded, color);
                        if folded {
                            // Description of a marked region in a box, or "…"
                            // after the header: a click unfolds.
                            let label = folding.label(n).map(|l| {
                                let text = painter.layout_no_wrap(
                                    l.text.clone(),
                                    font.clone(),
                                    Color32::PLACEHOLDER,
                                );
                                let x = row.pos.x + row.x_offset(l.marker.end.into())
                                    - crate::folding::LABEL_PADDING;
                                (output.galley_pos.x + x, text)
                            });
                            let mark = match &label {
                                Some((left, text)) => egui::Rect::from_min_size(
                                    egui::pos2(*left, y),
                                    Vec2::new(
                                        text.size().x + 2.0 * crate::folding::LABEL_PADDING,
                                        h,
                                    ),
                                ),
                                None => egui::Rect::from_min_size(
                                    egui::pos2(
                                        output.galley_pos.x + row.rect().right() + char_width,
                                        y + h * 0.15,
                                    ),
                                    Vec2::new(char_width * 2.5, h * 0.7),
                                ),
                            };
                            let r = ui
                                .interact(mark, editor_id.with(("fold", n)), Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(tr!(
                                    "Folded lines: {count}",
                                    count = region.hidden_lines()
                                ));
                            let color = if r.hovered() { color } else { line_color };
                            painter.rect_stroke(
                                mark,
                                if label.is_some() { 0.0 } else { 3.0 },
                                Stroke::new(1.0, color),
                                egui::StrokeKind::Inside,
                            );
                            if let Some((left, text)) = label {
                                let x = left + crate::folding::LABEL_PADDING;
                                painter.galley(egui::pos2(x, y), text, color);
                            } else {
                                for dx in [-1.0, 0.0, 1.0] {
                                    let dot =
                                        mark.center() + Vec2::new(dx * mark.width() / 4.0, 0.0);
                                    painter.circle_filled(dot, 1.2, color);
                                }
                            }
                            if r.clicked() {
                                clicked_fold = Some(n);
                            }
                        }
                    }
                    let center =
                        egui::pos2(gutter.left() + git_width + dot_width / 2.0, y + h / 2.0);
                    let radius = h * 0.3;
                    if let Some(&(_, resolved)) = bp_lines.iter().find(|(l, _)| *l == line) {
                        if resolved == Some(false) {
                            // No code on this line: never reached.
                            painter.circle_stroke(center, radius, (1.5, bp_color));
                        } else {
                            painter.circle_filled(center, radius, bp_color);
                        }
                    }
                    if exec_line == Some(line) {
                        crate::icons::paint_symbol(
                            painter,
                            Rect::from_center_size(center, Vec2::splat(h * 0.6)),
                            crate::icons::Symbol::Play,
                            Color32::from_rgb(0xe5, 0xc0, 0x40),
                        );
                    }
                    if let Some(p) = pointer
                        && p.y >= y
                        && p.y < y + h
                    {
                        // Click on a fold arrow, or in the Git strip on a
                        // changed block: branch version; elsewhere:
                        // breakpoint.
                        if p.x >= fold_left {
                            clicked_fold = region.map(|r| r.header);
                            continue;
                        }
                        match hunk_at(n, p.y < y + h / 2.0).filter(|_| in_strip(p)) {
                            Some(hk) => clicked_hunk = Some((hk, p)),
                            None => clicked_line = Some(line),
                        }
                    }
                }
                (output, clicked_line, clicked_hunk, clicked_fold)
            })
            .inner
        });
        let scroll = output.state.clamped_offset();
        let (mut output, clicked_line, clicked_hunk, clicked_fold) = output.inner;
        self.docs[i].scroll = scroll;
        // Cursor kept out of the folded lines. The state is read again: a
        // click moves it after `cursor_range` is computed.
        let folding = &mut self.docs[i].folding;
        if let Some(range) = output.state.cursor.char_range() {
            let had_folds = folding.has_folds();
            if let Some(range) = folding.settle(range, &output.galley) {
                output.state.cursor.set_char_range(Some(range));
                output.state.clone().store(ui.ctx(), editor_id);
                output.cursor_range = output.cursor_range.and(Some(range));
                ui.ctx().request_repaint();
            } else if had_folds != folding.has_folds() {
                ui.ctx().request_repaint();
            }
        }
        if let Some(line) = clicked_fold {
            folding.toggle(line);
            ui.ctx().request_repaint();
        }
        self.track_hover(ui, i, area, &output);
        self.editor_links(ui, i, &output);
        if let Some((hunk, pos)) = clicked_hunk {
            self.hunk_popup = Some(HunkPopup {
                path: self.docs[i].path.clone(),
                hunk,
                pos,
                frame: ui.ctx().cumulative_frame_nr(),
            });
        }
        if let Some(line) = clicked_line {
            let path = self.docs[i].path.clone();
            self.bps.toggle_line(&path, line);
        }

        if let Some(range) = goto {
            let mut state = output.state.clone();
            state.cursor.set_char_range(Some(range));
            state.store(ui.ctx(), output.response.response.id);
        }
        if focused {
            // Gives focus to the editor when the tab changes.
            if std::mem::take(&mut self.focus_editor) {
                output.response.response.request_focus();
            }
            self.cursor = output
                .cursor_range
                .map(|r| self.docs[i].line_col(r.primary.index.0));
        }
        self.editor_menu(ui, i, &output);
    }

    /// Right-click in the editor: the cursor moves there, and a menu offers
    /// the commands that work at the cursor (decision 0029).
    fn editor_menu(&mut self, ui: &Ui, i: usize, output: &egui::text_edit::TextEditOutput) {
        let response = &output.response.response;
        if response.secondary_clicked()
            && let Some(p) = response.interact_pointer_pos()
        {
            let at = output.galley.cursor_from_pos(p - output.galley_pos);
            let mut state = output.state.clone();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(at)));
            state.store(ui.ctx(), response.id);
            self.cursor = Some(self.docs[i].line_col(at.index.0));
        }
        let mut chosen = None;
        theme::context_menu(response, |ui| {
            let ctx = ui.ctx().clone();
            let items = [
                (tr!("Go to definition"), &SC_GO_TO_DEFINITION, 0),
                (tr!("Run to cursor"), &SC_EMU_RUN_TO_CURSOR, 1),
                (tr!("Set next statement"), &SC_EMU_SET_NEXT, 2),
            ];
            for (label, shortcut, n) in items {
                let button = egui::Button::new(label).shortcut_text(theme::shortcut(
                    ui,
                    crate::menu::shortcut_text(&ctx, shortcut),
                ));
                if ui.add(button).clicked() {
                    chosen = Some(n);
                }
            }
        });
        if chosen.is_none() {
            return;
        }
        // The click on the menu took the focus from the editor, which then
        // gives no cursor: its state still has it.
        if let Some(r) = egui::text_edit::TextEditState::load(ui.ctx(), response.id)
            .and_then(|state| state.cursor.char_range())
        {
            self.cursor = Some(self.docs[i].line_col(r.primary.index.0));
        }
        self.focus_editor = true;
        match chosen {
            Some(0) => self.definition_at_cursor(),
            Some(1) => self.run_to_cursor(),
            Some(2) => self.set_next_statement(),
            _ => {}
        }
    }

    /// With Ctrl held, the address under the pointer is a link to the memory
    /// view, opened if needed.
    /// Links of the editor while Ctrl is held: Ctrl+click goes to the
    /// definition of a name (decision 0036), Ctrl+Shift+click shows an address
    /// in the memory view (decision 0036).
    fn editor_links(&mut self, ui: &Ui, i: usize, output: &egui::text_edit::TextEditOutput) {
        let response = &output.response.response;
        let (ctrl, shift, pointer) = ui.input(|inp| {
            (
                inp.modifiers.command,
                inp.modifiers.shift,
                inp.pointer.hover_pos(),
            )
        });
        if !ctrl {
            // Read again next time: the files may have changed.
            self.link_sources = None;
            self.definition_sources = None;
        }
        let Some(p) = pointer.filter(|_| ctrl && response.hovered()) else {
            return;
        };
        // The other files are not the same from one document to another.
        let id = self.docs[i].id;
        if self.link_doc.replace(id) != Some(id) {
            self.link_sources = None;
            self.definition_sources = None;
        }
        let cursor = output.galley.cursor_from_pos(p - output.galley_pos);
        let byte = char_to_byte(&self.docs[i].text, cursor.index.0);
        let (range, jump) = if shift {
            let Some(link) = self.address_at(i, byte) else {
                return;
            };
            (link.range, None)
        } else {
            let doc = &mut self.docs[i];
            let tokens = doc.tokens();
            let Some(link) = crate::definition::link_at(doc.language, &tokens, &doc.text, byte)
            else {
                return;
            };
            let Some(jump) = self.definition_target(i, &link) else {
                return;
            };
            (link.range, Some(jump))
        };
        let rect = word_rect(output, &self.docs[i].text, &range);
        if !rect.contains(p) {
            return;
        }
        ui.set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().hline(
            rect.x_range(),
            rect.bottom() - 1.0,
            Stroke::new(1.0, ui.visuals().hyperlink_color),
        );
        if response.clicked() {
            match jump {
                Some(jump) => self.jump(jump),
                None => {
                    if let Some(link) = self.address_at(i, byte) {
                        self.layout.set_open(Pane::Memory, true);
                        self.emu.show_address(link.addr);
                    }
                }
            }
        }
    }

    /// Address written at `byte` of tab `i` (decision 0036).
    fn address_at(&mut self, i: usize, byte: usize) -> Option<crate::address_link::AddressLink> {
        let tokens = self.docs[i].tokens();
        let doc = &self.docs[i];
        let resolve = |name: &str| {
            let others = self
                .link_sources
                .get_or_insert_with(|| other_sources(&self.docs, i, &self.tree));
            let scope = source_symbols::scope_at(&tokens, &doc.text, byte);
            let current = Source::new(&tokens, &doc.text);
            source_symbols::resolve(name, &scope, &current, others, self.emu.symbols())
        };
        crate::address_link::address_at(doc.language, &tokens, &doc.text, byte, resolve)
    }

    /// Where a link of tab `i` leads (decision 0036).
    fn definition_target(&mut self, i: usize, link: &crate::definition::Link) -> Option<Jump> {
        use crate::definition::Wanted;
        let doc = &mut self.docs[i];
        let chars = |text: &str, r: std::ops::Range<usize>| {
            let start = text[..r.start].chars().count();
            start..start + text[r].chars().count()
        };
        match &link.wanted {
            Wanted::BasicLine(number) => {
                let tokens = doc.tokens();
                let start = crate::definition::basic_line(&tokens, &doc.text, *number)?;
                let end = start + number.to_string().len();
                Some(Jump::Select(doc.path.clone(), chars(&doc.text, start..end)))
            }
            Wanted::Import(file) => {
                let near = doc.path.parent().map(|d| d.join(file));
                let root = self.project.as_ref().map(|p| p.root.join(file));
                near.into_iter()
                    .chain(root)
                    .find(|p| p.is_file())
                    .map(Jump::Open)
            }
            Wanted::Name { name, scope } => {
                let tokens = doc.tokens();
                let current = source_symbols::places(&tokens, &doc.text);
                let path = doc.path.clone();
                let sources = self
                    .definition_sources
                    .get_or_insert_with(|| definition_sources(&self.docs, &path, &self.tree));
                let others: Vec<&[(String, std::ops::Range<usize>)]> =
                    sources.iter().map(|(_, _, p)| p.as_slice()).collect();
                let (file, range) = crate::definition::find(name, scope, &current, &others)?;
                Some(match file {
                    None => Jump::Select(path, chars(&self.docs[i].text, range)),
                    Some(f) => {
                        let (path, text, _) = &sources[f];
                        Jump::Select(path.clone(), chars(text, range))
                    }
                })
            }
        }
    }

    /// F2: definition of what is at the cursor.
    fn definition_at_cursor(&mut self) {
        let (Some(i), Some((line, col))) = (self.active_text(), self.cursor) else {
            return;
        };
        // Files read again: nothing is held.
        self.definition_sources = None;
        let doc = &mut self.docs[i];
        let byte = char_to_byte(&doc.text, doc.char_index(line, col));
        let tokens = doc.tokens();
        let link = crate::definition::link_at(doc.language, &tokens, &doc.text, byte);
        match link.and_then(|link| self.definition_target(i, &link)) {
            Some(jump) => self.jump(jump),
            None => self.info(tr!("No definition found.")),
        }
        self.definition_sources = None;
    }

    /// Goes to a definition, the place left kept for "go back".
    fn jump(&mut self, jump: Jump) {
        if let (Some(i), Some((line, col))) = (self.active_text(), self.cursor) {
            let doc = &self.docs[i];
            self.back
                .push((doc.path.clone(), doc.char_index(line, col)));
            if self.back.len() > MAX_BACK {
                self.back.remove(0);
            }
        }
        self.actions.push(match jump {
            Jump::Select(path, range) => Action::Select(path, range),
            Jump::Open(path) => Action::OpenFile(path),
        });
    }

    fn can_go_back(&self) -> bool {
        match self.active().and_then(|a| self.docs[a].help.as_ref()) {
            Some(help) => help.can_go_back(),
            None => !self.back.is_empty(),
        }
    }

    /// Alt+←: back to the place left by the last jump; in the documentation,
    /// to the previous page.
    fn go_back(&mut self) {
        if let Some(help) = self.active().and_then(|a| self.docs[a].help.as_mut()) {
            help.go_back();
            return;
        }
        while let Some((path, at)) = self.back.pop() {
            // A file closed since is opened again; a deleted one is skipped.
            if path.is_file() || self.docs.iter().any(|d| d.path == path) {
                self.actions.push(Action::Select(path, at..at));
                return;
            }
        }
    }

    /// Follows the hovered word in the editor for the help popup.
    fn track_hover(
        &mut self,
        ui: &Ui,
        i: usize,
        area: AreaId,
        output: &egui::text_edit::TextEditOutput,
    ) {
        let now = ui.input(|inp| inp.time);
        let pointer = ui.input(|inp| inp.pointer.hover_pos());
        let doc = &mut self.docs[i];
        let mut hovered = None;
        if doc.language == Language::KickAss
            && output.response.response.hovered()
            && let Some(p) = pointer
        {
            let cursor = output.galley.cursor_from_pos(p - output.galley_pos);
            let byte = char_to_byte(&doc.text, cursor.index.0);
            let tokens = doc.tokens();
            let data = self.help.hover_data();
            if let Some(found) = crate::help_topic::topic_at(&tokens, &doc.text, byte, data) {
                let rect = word_rect(output, &doc.text, &found.range);
                if rect.contains(p) {
                    hovered = Some((found, rect));
                }
            }
        }
        let over_popup = |h: &HoverHelp| {
            pointer.is_some_and(|p| h.popup.is_some_and(|r| r.expand(8.0).contains(p)))
        };
        match (&mut self.hover, hovered) {
            (Some(h), Some((found, rect)))
                if h.area == area && h.path == doc.path && h.found.range == found.range =>
            {
                h.found = found;
                h.rect = rect;
            }
            (Some(h), None) if over_popup(h) => {}
            (_, Some((found, rect))) => {
                self.hover = Some(HoverHelp {
                    area,
                    path: doc.path.clone(),
                    found,
                    rect,
                    since: now,
                    popup: None,
                });
            }
            // The word of another area is followed there.
            (Some(h), None) if h.area != area => {}
            (_, None) => self.hover = None,
        }
        if let Some(h) = &self.hover
            && h.popup.is_none()
        {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(HOVER_DELAY));
        }
    }

    /// Draws the help popup after the delay; a click on its link opens the
    /// documentation.
    fn hover_popup(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let Some(h) = &mut self.hover else {
            return;
        };
        if now - h.since < HOVER_DELAY {
            return;
        }
        let docs = &mut self.help;
        let found = &h.found;
        let response = egui::Area::new(egui::Id::unique("hover-help"))
            .order(egui::Order::Tooltip)
            .fixed_pos(h.rect.left_bottom() + Vec2::new(0.0, 2.0))
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .show(ui, |ui| crate::help_topic::popup(ui, found, docs))
                    .inner
            });
        h.popup = Some(response.response.rect);
        if let Some(link) = response.inner {
            self.hover = None;
            self.show_help(link.target, link.new_tab);
        }
    }

    /// Changed block opened from the gutter: branch lines, and revert to that
    /// version (the file is still to be saved).
    fn show_hunk_popup(&mut self, ctx: &egui::Context) {
        let Some(popup) = &self.hunk_popup else {
            return;
        };
        let Some(i) = self.docs.iter().position(|d| d.path == popup.path) else {
            self.hunk_popup = None;
            return;
        };
        // The text may have changed since the click: the block must still be there.
        let doc = &mut self.docs[i];
        if !doc.hunks().contains(&popup.hunk) {
            self.hunk_popup = None;
            return;
        }
        let Some(base) = doc.git_base().map(str::to_owned) else {
            self.hunk_popup = None;
            return;
        };
        let hunk = popup.hunk.clone();
        let (first, last) = (hunk.new.start + 1, hunk.new.end);
        let title = match hunk.kind() {
            HunkKind::Added if first == last => tr!("Line {line} added", line = first),
            HunkKind::Added => tr!("Lines {first} to {last} added", first = first, last = last),
            HunkKind::Modified if first == last => tr!("Line {line} modified", line = first),
            HunkKind::Modified => {
                tr!(
                    "Lines {first} to {last} modified",
                    first = first,
                    last = last
                )
            }
            HunkKind::Deleted => match hunk.old.len() {
                1 => tr!("1 line deleted").to_owned(),
                n => tr!("{n} lines deleted", n = n),
            },
        };
        let mut revert = false;
        let mut close = false;
        let font = FontId::new(self.font_size, crate::fonts::editor_family());
        let area = egui::Area::new(egui::Id::unique("git-hunk-popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(popup.pos + Vec2::new(8.0, 0.0))
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(640.0);
                    ui.label(RichText::new(title).strong());
                    if hunk.old.is_empty() {
                        ui.label(
                            RichText::new(tr!("These lines are new since the last commit.")).weak(),
                        );
                    } else {
                        ui.label(RichText::new(tr!("Version of the last commit:")).weak());
                        egui::ScrollArea::both()
                            .id_salt("git-hunk-old")
                            .max_height(260.0)
                            .show(ui, |ui| {
                                for line in hunk.old_lines(&base) {
                                    let text = if line.trim().is_empty() {
                                        RichText::new(tr!("- (empty line)")).italics()
                                    } else {
                                        RichText::new(format!("- {line}"))
                                    };
                                    ui.label(
                                        text.font(font.clone()).color(crate::theme::error_color()),
                                    );
                                }
                            });
                    }
                    ui.horizontal(|ui| {
                        revert = ui
                            .button((
                                crate::icons::symbol(ui, crate::icons::Symbol::Undo),
                                tr!("Restore the last commit version"),
                            ))
                            .on_hover_text(tr!(
                                "Restores these lines. The file must then be saved."
                            ))
                            .clicked();
                        close = ui.button(tr!("Close")).clicked();
                    });
                });
            });
        let opened_now = ctx.cumulative_frame_nr() == popup.frame;
        if (!opened_now && area.response.clicked_elsewhere())
            || ctx.input(|i| i.key_pressed(Key::Escape))
        {
            close = true;
        }
        if revert {
            let text = &self.docs[i].text;
            let reverted = crate::diff::revert(text, &base, &hunk);
            let before = text.split_inclusive('\n').take(hunk.new.start);
            let cursor = before.map(|l| l.chars().count()).sum();
            self.replace_text(ctx, i, reverted, cursor);
            self.focus_editor = true;
            self.info(tr!("Lines restored. The file is not saved."));
        }
        if revert || close {
            self.hunk_popup = None;
        }
    }

    fn welcome(&mut self, ui: &mut Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.25);
            ui.heading(RichText::new(APP_NAME).size(32.0));
            ui.label(tr!(
                "Development environment for the Commodore 64, 128, 16 and Plus/4"
            ));
            ui.add_space(24.0);
            if ui
                .add_sized([220.0, 32.0], egui::Button::new(tr!("New project…")))
                .clicked()
            {
                self.actions.push(Action::NewProjectDialog);
            }
            ui.add_space(8.0);
            if ui
                .add_sized([220.0, 32.0], egui::Button::new(tr!("Open project…")))
                .clicked()
            {
                self.actions.push(Action::OpenProjectDialog);
            }
            if !self.recent.is_empty() {
                ui.add_space(32.0);
                ui.label(RichText::new(tr!("Recent projects")).strong());
                ui.add_space(6.0);
                self.recent_list(ui);
            }
        });
    }

    /// Recent projects of the welcome screen (decision 0006): icon, name and
    /// folder; a click opens the project.
    fn recent_list(&mut self, ui: &mut Ui) {
        const WIDTH: f32 = 480.0;
        let home = home_dir();
        let weak = ui.visuals().weak_text_color();
        for path in &self.recent {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            let shown = match home.as_ref().and_then(|h| path.strip_prefix(h).ok()) {
                Some(rest) => format!("~/{}", rest.display()),
                None => path.display().to_string(),
            };
            let exists = path.is_dir();
            let button = egui::Button::new((
                crate::icons::symbol(ui, crate::icons::Symbol::Folder),
                RichText::new(name).strong(),
                egui::Atom::grow(),
                RichText::new(shown).color(weak),
            ))
            .frame_when_inactive(false)
            .truncate()
            .min_size(egui::vec2(WIDTH, 28.0));
            let r = ui
                .add_enabled(exists, button)
                .on_hover_text(path.display().to_string())
                .on_disabled_hover_text(tr!("Not found: {path}", path = path.display()));
            if r.clicked() {
                self.actions.push(Action::OpenRecent(path.clone()));
            }
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        let mut close = false;
        match dialog {
            Dialog::NewProject {
                name,
                parent,
                kind,
                assembler,
                error,
            } => {
                let modal = egui::Modal::new(egui::Id::unique("new-project")).show(ctx, |ui| {
                    ui.set_width(420.0);
                    ui.heading(tr!("New project"));
                    ui.add_space(8.0);
                    egui::Grid::new("new-project-grid")
                        .num_columns(2)
                        .spacing([8.0, 8.0])
                        .show(ui, |ui| {
                            ui.label(tr!("Name:"));
                            let edit = ui.add(
                                egui::TextEdit::singleline(name)
                                    .hint_text(tr!("MyGame"))
                                    .desired_width(300.0),
                            );
                            if edit.changed() {
                                *error = None;
                            }
                            if ui.memory(|m| m.focused().is_none()) {
                                edit.request_focus();
                            }
                            ui.end_row();

                            ui.label(tr!("Parent folder:"));
                            ui.horizontal(|ui| {
                                let shown = parent
                                    .as_ref()
                                    .map_or(tr!("(none)").to_owned(), |p| p.display().to_string());
                                ui.label(RichText::new(shown).monospace());
                                if ui.button(tr!("Choose…")).clicked() {
                                    let mut dialog = crate::centering::file_dialog()
                                        .set_title(tr!("Parent folder of the project"));
                                    if let Some(p) = parent.as_ref() {
                                        dialog = dialog.set_directory(p);
                                    }
                                    if let Some(dir) = dialog.pick_folder() {
                                        *parent = Some(dir);
                                    }
                                }
                            });
                            ui.end_row();

                            ui.label(tr!("Type:"));
                            ui.horizontal(|ui| {
                                ui.radio_value(kind, ProjectKind::Assembler, tr!("Assembly"));
                                ui.radio_value(kind, ProjectKind::Basic, "BASIC");
                            });
                            ui.end_row();

                            if *kind == ProjectKind::Assembler {
                                ui.label(tr!("Assembler:"));
                                ui.vertical(|ui| assembler_choice(ui, assembler));
                                ui.end_row();
                            }
                        });
                    if let (Some(p), false) = (parent.as_ref(), name.trim().is_empty()) {
                        ui.label(
                            RichText::new(tr!(
                                "Will be created in: {path}",
                                path = p.join(name.trim()).display()
                            ))
                            .color(ui.visuals().weak_text_color()),
                        );
                    }
                    if let Some(e) = error {
                        ui.colored_label(ui.visuals().error_fg_color, e.as_str());
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let can_create = parent.is_some() && !name.trim().is_empty();
                        let enter = ui.input(|i| i.key_pressed(Key::Enter));
                        if (ui
                            .add_enabled(can_create, egui::Button::new(tr!("Create")))
                            .clicked()
                            || (enter && can_create))
                            && let Some(parent) = parent.clone()
                        {
                            self.actions.push(Action::CreateProject {
                                parent,
                                name: name.clone(),
                                kind: *kind,
                                assembler: *assembler,
                            });
                        }
                        if ui.button(tr!("Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
                close |= modal.should_close();
            }
            Dialog::ProjectSettings(settings) => match &mut self.project {
                Some(project) => match settings.show(ctx, project) {
                    Outcome::Open => {}
                    Outcome::Cancel => close = true,
                    Outcome::Saved => {
                        close = true;
                        self.status = Some((tr!("Project settings saved.").into(), false));
                        self.apply_video();
                        self.apply_sid_model();
                    }
                },
                None => close = true,
            },
            Dialog::PickProgram(picker) => match picker.show(ctx, self.emu.has_drive()) {
                program_ui::Outcome::Open => {}
                program_ui::Outcome::Cancel => close = true,
                program_ui::Outcome::Run { prg, disk, tape } => {
                    close = true;
                    match disk {
                        Some(run) if self.emu.has_drive() => self.emu.send(Command::RunDisk(run)),
                        _ => self.emu.send(Command::RunPrg(prg)),
                    }
                    if let Some(tape) = tape {
                        self.emu.send(Command::InsertTape(Some(tape)));
                    }
                }
                program_ui::Outcome::Load(prg) => {
                    close = true;
                    self.emu.send(Command::LoadPrg(prg));
                }
            },
            Dialog::NewEntry {
                dir,
                name,
                is_dir,
                kind,
                error,
            } => {
                let title = match kind {
                    Some(kind) => tr!("New file: {kind}", kind = kind.title()),
                    None if *is_dir => tr!("New folder").to_owned(),
                    None => tr!("New file").to_owned(),
                };
                let modal = egui::Modal::new(egui::Id::unique("new-entry")).show(ctx, |ui| {
                    ui.set_width(360.0);
                    ui.heading(title);
                    let shown = self
                        .project
                        .as_ref()
                        .map_or(dir.as_path(), |p| p.relative(dir))
                        .display()
                        .to_string();
                    ui.label(
                        RichText::new(tr!("In: /{path}", path = shown))
                            .color(ui.visuals().weak_text_color()),
                    );
                    ui.add_space(4.0);
                    let hint = if *is_dir { "lib" } else { "sprites.asm" };
                    let edit = ui.add(
                        egui::TextEdit::singleline(name)
                            .hint_text(hint)
                            .desired_width(f32::INFINITY),
                    );
                    if edit.changed() {
                        *error = None;
                    }
                    if ui.memory(|m| m.focused().is_none()) {
                        edit.request_focus();
                        // The proposed name is replaced by typing, not its
                        // extension.
                        if let Some(dot) = name.rfind('.') {
                            select_start(ui.ctx(), edit.id, name[..dot].chars().count());
                        }
                    }
                    if let Some(e) = error {
                        ui.colored_label(ui.visuals().error_fg_color, e.as_str());
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let ok = !name.trim().is_empty();
                        let enter = ui.input(|i| i.key_pressed(Key::Enter));
                        if ui
                            .add_enabled(ok, egui::Button::new(tr!("Create")))
                            .clicked()
                            || (enter && ok)
                        {
                            self.actions.push(Action::CreateEntry {
                                dir: dir.clone(),
                                name: kind.map_or_else(|| name.clone(), |k| k.complete(name)),
                                is_dir: *is_dir,
                            });
                        }
                        if ui.button(tr!("Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
                close |= modal.should_close();
            }
            Dialog::Rename { path, name, error } => {
                let modal = egui::Modal::new(egui::Id::unique("rename")).show(ctx, |ui| {
                    ui.set_width(360.0);
                    ui.heading(tr!("Rename"));
                    let edit =
                        ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY));
                    if edit.changed() {
                        *error = None;
                    }
                    if ui.memory(|m| m.focused().is_none()) {
                        edit.request_focus();
                    }
                    if let Some(e) = error {
                        ui.colored_label(ui.visuals().error_fg_color, e.as_str());
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let ok = !name.trim().is_empty();
                        let enter = ui.input(|i| i.key_pressed(Key::Enter));
                        if ui
                            .add_enabled(ok, egui::Button::new(tr!("Rename")))
                            .clicked()
                            || (enter && ok)
                        {
                            self.actions.push(Action::Rename {
                                path: path.clone(),
                                name: name.clone(),
                            });
                        }
                        if ui.button(tr!("Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
                close |= modal.should_close();
            }
            Dialog::Delete {
                path,
                is_dir,
                exports,
                unsaved,
            } => {
                let modal = egui::Modal::new(egui::Id::unique("delete")).show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.heading(if *is_dir {
                        tr!("Delete the folder?")
                    } else {
                        tr!("Delete the file?")
                    });
                    let shown = self
                        .project
                        .as_ref()
                        .map_or(path.as_path(), |p| p.relative(path))
                        .display()
                        .to_string();
                    ui.label(RichText::new(format!("/{shown}")).monospace());
                    if *is_dir {
                        ui.label(tr!(
                            "The folder and all its content will be moved to the trash."
                        ));
                    } else {
                        ui.label(tr!("The file will be moved to the trash."));
                    }
                    if !exports.is_empty() {
                        ui.label(tr!("Its exported files will also be moved:"));
                        for name in exports.iter().filter_map(|p| p.file_name()) {
                            ui.label(RichText::new(name.to_string_lossy()).monospace());
                        }
                    }
                    if *unsaved > 0 {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            tr!(
                                "{count} open tab(s) have unsaved changes, which will be lost.",
                                count = unsaved
                            ),
                        );
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr!("Move to the trash")).clicked() {
                            self.actions.push(Action::Delete {
                                path: path.clone(),
                                exports: exports.clone(),
                            });
                        }
                        if ui.button(tr!("Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
                close |= modal.should_close();
            }
            Dialog::Unsaved(guarded) => {
                let guarded = *guarded;
                let names: Vec<String> = match guarded {
                    Guarded::CloseTab(_, doc) => self
                        .index_of(doc)
                        .map(|i| self.docs[i].file_name())
                        .into_iter()
                        .collect(),
                    _ => self
                        .docs
                        .iter()
                        .filter(|d| d.is_dirty())
                        .map(Document::file_name)
                        .collect(),
                };
                let mut choice = None;
                let modal = egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.heading(tr!("Unsaved changes"));
                    ui.add_space(4.0);
                    ui.label(tr!("These files were modified:"));
                    for n in &names {
                        ui.label(RichText::new(format!("  • {n}")).monospace());
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr!("Save")).clicked() {
                            choice = Some(true);
                        }
                        if ui.button(tr!("Don't save")).clicked() {
                            choice = Some(false);
                        }
                        if ui.button(tr!("Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
                close |= modal.should_close();
                if let Some(save) = choice {
                    self.dialog = None;
                    let saved = !save
                        || match guarded {
                            Guarded::CloseTab(_, doc) => {
                                self.index_of(doc).is_none_or(|i| self.save(i))
                            }
                            _ => self.save_all(),
                        };
                    // If writing fails, the action is not run.
                    if saved {
                        self.run_guarded(ctx, guarded);
                    }
                    return;
                }
            }
        }
        if close {
            self.dialog = None;
        }
    }

    /// Closing the C64 screen (panel or window) stops the emulation. Switching
    /// display profile does not count as closing.
    fn stop_if_screen_closed(&mut self) {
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
        // C16 or Plus/4 project BASIC 3.5 (decision 0022).
        let machine = self.project_machine();
        for doc in &mut self.docs {
            doc.set_language(doc.language.for_machine(machine));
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
            self.status = self.compile.summary();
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
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }

        // Each area has the margins of the panel.
        egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(ui.style()).inner_margin(0))
            .show(ui, |ui| self.areas_view(ui));

        // Panels taken out into windows.
        self.pane_windows(&ctx, now);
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
        self.emu
            .set_vdc_screen(self.emu.is_c128() && self.layout.is_open(Pane::Screen80));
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
        self.calc.show(&ctx, keyboard_free);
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
            self.look = config::read_look(self.emu.config_path());
            self.fonts = config::read_fonts(self.emu.config_path());
            self.toolbar_hidden = config::read_toolbar_hidden(self.emu.config_path());
            self.editor_theme = config::read_theme(self.emu.config_path());
            // KickAss and Java are read again at each build; the ROMs and the
            // editors' CHARGEN are reloaded here.
            self.load_chargen();
            crate::indent::set_tab_width(config::read_tab_width(self.emu.config_path()));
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
            }
        }
        if self.git.take_head_changed() {
            self.after_head_change();
        }
        for action in std::mem::take(&mut self.emu_actions) {
            match action {
                EmuAction::LoadProgram => match self.emu.load_program_dialog() {
                    Some(Ok(Loaded::Prg(bytes))) => self.emu.send(Command::LoadPrg(bytes)),
                    Some(Ok(Loaded::Tape(tape, name))) => {
                        self.emu.send(Command::RunTape(tape, name));
                    }
                    Some(Ok(Loaded::Cartridge(cart, name))) => {
                        self.emu.send(Command::InsertCartridge(Some((cart, name))));
                    }
                    Some(Ok(Loaded::Image(picker))) => {
                        self.dialog = Some(Dialog::PickProgram(Box::new(picker)));
                    }
                    Some(Err(e)) => self.error(e),
                    None => {}
                },
                EmuAction::InsertDisk => {
                    if let Some(msg) = self.emu.insert_disk_dialog() {
                        self.status = Some(msg);
                    }
                }
                EmuAction::SaveDisk => self.emu.save_disk_dialog(),
                EmuAction::InsertTape => {
                    if let Some(msg) = self.emu.insert_tape_dialog() {
                        self.status = Some(msg);
                    }
                }
                EmuAction::SaveTape => self.emu.save_tape_dialog(),
                EmuAction::InsertCartridge => {
                    if let Some(msg) = self.emu.insert_cartridge_dialog() {
                        self.status = Some(msg);
                    }
                }
                EmuAction::SaveCartridge => self.emu.save_cartridge_dialog(),
                EmuAction::SaveState => self.emu.save_state_dialog(),
                EmuAction::LoadState => {
                    if let Some(msg) = self.emu.load_state_dialog() {
                        self.status = Some(msg);
                    }
                }
                EmuAction::ToggleBreakpoint(addr) => self.bps.toggle_address(addr),
                EmuAction::ToggleDriveBreakpoint(addr) => self.bps.toggle_drive(addr),
                EmuAction::MemoryBreak(start, end, kind) => match kind {
                    Some(kind) => {
                        self.bps.set_memory(start, end, kind);
                        self.layout.set_open(Pane::Breakpoints, true);
                    }
                    None => self.bps.remove_memory(start, end),
                },
            }
        }
        self.apply_actions(&ctx);
        self.sync_breakpoints();
        self.sync_folds();
        if ctx.input(|i| i.viewport().close_requested()) {
            self.save_session(&ctx);
        } else {
            self.watch_session(&ctx, now);
        }
        self.update_title(&ctx);
    }
}

// --------------------------------------------------------------------------
// Project tree

struct TreeCtx<'a> {
    main: Option<&'a Path>,
    active: Option<&'a Path>,
    /// Files changed or new since the last commit.
    git: &'a GitView,
}

/// Rename and delete (files and folders of the project, not the root).
fn edit_entry_menu(ui: &mut Ui, path: &Path, actions: &mut Vec<Action>) {
    if ui.button(tr!("Rename…")).clicked() {
        actions.push(Action::RenameDialog(path.to_path_buf()));
    }
    if ui.button(tr!("Delete…")).clicked() {
        actions.push(Action::DeleteDialog(path.to_path_buf()));
    }
}

/// Content of the "New file" submenus: a command for each kind of file, created
/// in `dir`. `keys`: the shortcut, which creates at the root, is shown.
fn new_file_menu(m: &mut Menu, dir: &Path, keys: bool, actions: &mut Vec<Action>) {
    for kind in FileKind::ALL {
        if m.item(Item::new(kind.title()).pic(Pic::Symbol(kind.symbol()))) {
            actions.push(Action::NewFileDialog {
                dir: dir.to_path_buf(),
                kind,
            });
        }
    }
    m.separator();
    let mut other = Item::new(tr!("Other file…")).pic(Pic::Symbol(crate::icons::Symbol::File));
    if keys {
        other = other.keys(SC_NEW_FILE);
    }
    if m.item(other) {
        actions.push(Action::NewEntryDialog {
            dir: dir.to_path_buf(),
            is_dir: false,
        });
    }
}

/// Selects the first `count` characters of the text field `id`.
fn select_start(ctx: &egui::Context, id: egui::Id, count: usize) {
    use egui::text::{CCursor, CCursorRange};
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(0),
        CCursor::new(count),
    )));
    state.store(ctx, id);
}

fn entry_menu(ui: &mut Ui, dir: &Path, actions: &mut Vec<Action>) {
    theme::menu_button(ui, tr!("New file"), |ui| {
        new_file_menu(&mut Menu::draw(ui), dir, false, actions)
    });
    if ui.button(tr!("New folder…")).clicked() {
        actions.push(Action::NewEntryDialog {
            dir: dir.to_path_buf(),
            is_dir: true,
        });
    }
}

struct TabResponse {
    tab: Response,
    close: Response,
}

/// Picture before the title of a tab.
#[derive(Clone, Copy)]
enum TabIcon {
    None,
    /// Git state of the file (`None`: up to date).
    Git(Option<crate::git::Change>),
    Help,
}

/// Title of a tab: file name, or page of the documentation.
fn tab_title(doc: &Document, docs: &crate::help_ui::Docs) -> String {
    match &doc.help {
        Some(help) => help.title(docs),
        None => doc.file_name(),
    }
}

/// A tab in one piece: Git icon, name and close cross on the same
/// background. `focused`: its area has the focus, the selected tab is in the
/// accent colour.
fn tab_widget(
    ui: &mut Ui,
    doc: DocId,
    selected: bool,
    focused: bool,
    label: &str,
    dirty: bool,
    icon: TabIcon,
) -> TabResponse {
    const PAD: f32 = 6.0;
    const GAP: f32 = 5.0;
    const DOT: f32 = 8.0;
    const CLOSE: f32 = 14.0;
    let font = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let height = ui.spacing().interact_size.y.max(galley.size().y + 4.0);
    let icon_size = match icon {
        TabIcon::None => 0.0,
        TabIcon::Git(_) => 9.0,
        TabIcon::Help => 12.0,
    };
    let icon_w = if icon_size > 0.0 {
        icon_size + GAP
    } else {
        0.0
    };
    let dot_w = if dirty { DOT + GAP } else { 0.0 };
    let width = PAD + icon_w + dot_w + galley.size().x + GAP + CLOSE + PAD * 0.5;
    let id = ui.scope_id().with(("tab", doc));
    let (_, rect) = ui.allocate_space(Vec2::new(width, height));
    // Its own identifier: a dragged tab stays the same when others move.
    let tab = ui.interact(rect, id, Sense::click_and_drag());
    let close_rect = Rect::from_center_size(
        egui::pos2(rect.right() - PAD * 0.5 - CLOSE * 0.5, rect.center().y),
        Vec2::splat(CLOSE),
    );
    // Registered after the tab: the cross has priority under the mouse.
    let close = ui.interact(close_rect, id.with("close"), Sense::click());

    if ui.is_rect_visible(rect) {
        let v = ui.visuals();
        let hovered = tab.hovered() || close.hovered();
        let (fill, text) = if selected && focused {
            (v.selection.bg_fill, v.selection.stroke.color)
        } else if selected {
            (
                v.widgets.active.weak_bg_fill,
                v.widgets.active.fg_stroke.color,
            )
        } else if hovered {
            (
                v.widgets.hovered.weak_bg_fill,
                v.widgets.hovered.fg_stroke.color,
            )
        } else {
            (Color32::TRANSPARENT, v.widgets.inactive.fg_stroke.color)
        };
        let painter = ui.painter();
        let radius = v.widgets.inactive.corner_radius;
        painter.rect_filled(rect, radius, fill);
        let mut x = rect.left() + PAD;
        let r = Rect::from_center_size(
            egui::pos2(x + icon_size * 0.5, rect.center().y),
            Vec2::splat(icon_size),
        );
        match icon {
            TabIcon::None => {}
            TabIcon::Git(change) => {
                // On the selection background, the "up to date" tick takes the text colour.
                let clean = if selected {
                    text.gamma_multiply(0.7)
                } else {
                    v.weak_text_color()
                };
                let on_accent = (selected && focused).then_some(text);
                crate::icons::git_state(painter, r, change, clean, on_accent);
            }
            TabIcon::Help => {
                crate::icons::paint_symbol(painter, r, crate::icons::Symbol::Help, text);
            }
        }
        x += icon_w;
        if dirty {
            let r = Rect::from_center_size(
                egui::pos2(x + DOT * 0.5, rect.center().y),
                Vec2::splat(DOT),
            );
            crate::icons::paint_symbol(painter, r, crate::icons::Symbol::Dot, text);
            x += DOT + GAP;
        }
        painter.galley(
            egui::pos2(x, rect.center().y - galley.size().y * 0.5),
            galley,
            text,
        );
        if close.hovered() {
            let bg = if selected {
                text.gamma_multiply(0.25)
            } else {
                v.widgets.active.weak_bg_fill
            };
            painter.rect_filled(close_rect, 3.0, bg);
        }
        let c = close_rect.shrink(4.0);
        let stroke = Stroke::new(1.4, text);
        painter.line_segment([c.left_top(), c.right_bottom()], stroke);
        painter.line_segment([c.right_top(), c.left_bottom()], stroke);
    }
    TabResponse { tab, close }
}

/// Fold mark of a folder or an asset in the Files panel: a plus when `state`
/// is folded, a minus when it is unfolded. The caller toggles `state` on a
/// click.
fn fold_mark(ui: &mut Ui, state: &egui::collapsing_header::CollapsingState) -> Response {
    let size = Vec2::new(ui.spacing().indent, ui.spacing().icon_width);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let symbol = if state.is_open() {
        crate::icons::Symbol::Minus
    } else {
        crate::icons::Symbol::Plus
    };
    let icon = egui::Rect::from_center_size(rect.center(), Vec2::splat(12.0));
    let tint = ui.style().interact(&response).fg_stroke.color;
    crate::icons::paint_symbol(ui.painter(), icon, symbol, tint);
    response
}

/// What is dragged in the Files panel: a file or a folder.
struct TreeDrag(PathBuf);

/// Makes `response` accept a file or folder dragged from the Files panel,
/// to move it into `dir`: outlined in the accent colour while a valid
/// entry hovers it, `Action::Move` when it is dropped.
fn drop_target(ui: &Ui, response: &Response, dir: &Path, actions: &mut Vec<Action>) {
    let Some(dragged) = response.dnd_hover_payload::<TreeDrag>() else {
        return;
    };
    if !project::can_move(&dragged.0, dir) {
        return;
    }
    let accent = ui.visuals().selection.bg_fill;
    ui.painter().rect_stroke(
        response.rect.expand(1.0),
        3.0,
        Stroke::new(1.5, accent),
        egui::StrokeKind::Inside,
    );
    if let Some(dropped) = response.dnd_release_payload::<TreeDrag>() {
        actions.push(Action::Move {
            path: dropped.0.clone(),
            dir: dir.to_path_buf(),
        });
    }
}

/// Tab dragged from an area.
struct TabDrag {
    area: AreaId,
    doc: DocId,
}

/// Is the pointer in `rect`, with no window or popup between them?
fn pointer_over(ui: &Ui, rect: Rect) -> bool {
    ui.ctx()
        .pointer_interact_pos()
        .is_some_and(|p| rect.contains(p) && ui.ctx().layer_id_at(p) == Some(ui.layer_id()))
}

/// Name of the entry dragged in the Files panel.
fn tree_drag_ghost(ctx: &egui::Context) {
    if let Some(dragged) = egui::DragAndDrop::payload::<TreeDrag>(ctx) {
        let name = dragged.0.file_name();
        drag_ghost(
            ctx,
            name.map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        );
    }
}

/// Name of what is dragged next to the mouse pointer.
fn drag_ghost(ctx: &egui::Context, name: String) {
    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    let Some(pos) = ctx.pointer_interact_pos() else {
        return;
    };
    egui::Area::new(egui::Id::unique("drag-ghost"))
        .fixed_pos(pos + Vec2::new(14.0, 6.0))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| ui.add(egui::Label::new(name).extend()));
        });
}

/// Symbol of a file in the Files panel, from its extension.
fn file_symbol(path: &Path) -> crate::icons::Symbol {
    use crate::icons::Symbol;
    match Language::from_path(path) {
        Language::KickAss => return Symbol::AsmFile,
        Language::Basic | Language::Basic7 | Language::Basic35 => return Symbol::BasicFile,
        Language::Plain => {}
    }
    match path.extension().and_then(|e| e.to_str()) {
        Some(crate::assets::sprites::EXTENSION) => Symbol::SpritesFile,
        Some(crate::assets::font::EXTENSION) => Symbol::FontFile,
        Some(crate::assets::bitmap::EXTENSION) => Symbol::BitmapFile,
        Some(crate::assets::music::EXTENSION | crate::assets::sid_file::EXTENSION) => {
            Symbol::MusicFile
        }
        _ => Symbol::File,
    }
}

/// A file of the Files panel: symbol and name, without a button background.
/// The name of the open file, and the one under the mouse, take the accent
/// colour.
fn tree_file_row(
    ui: &mut Ui,
    symbol: crate::icons::Symbol,
    text: RichText,
    active: bool,
) -> Response {
    const GAP: f32 = 6.0;
    let galley = egui::WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Button,
    );
    let icon = egui::TextStyle::Button.resolve(ui.style()).size;
    let height = ui.spacing().interact_size.y.max(galley.size().y);
    let width = icon + GAP + galley.size().x;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, height), Sense::click_and_drag());
    if ui.is_rect_visible(rect) {
        let v = ui.visuals();
        let accent = crate::theme::accent_text(v);
        let hovered = response.hovered();
        let normal = v.widgets.inactive.fg_stroke.color;
        let tint = crate::icons::file_color(symbol).unwrap_or(normal);
        let painter = ui.painter();
        let icon_rect = Rect::from_center_size(
            egui::pos2(rect.left() + icon * 0.5, rect.center().y),
            Vec2::splat(icon),
        );
        crate::icons::paint_symbol(painter, icon_rect, symbol, tint);
        let pos = egui::pos2(
            icon_rect.right() + GAP,
            rect.center().y - galley.size().y * 0.5,
        );
        if hovered || active {
            painter.galley_with_override_text_color(pos, galley, accent);
        } else {
            painter.galley(pos, galley, normal);
        }
    }
    response
}

fn show_tree(ui: &mut Ui, nodes: &[TreeNode], ctx: &TreeCtx<'_>, actions: &mut Vec<Action>) {
    // Exports of an asset are shown under it, not next to it.
    let exported: Vec<PathBuf> = nodes
        .iter()
        .filter(|n| n.children.is_none() && asset_ui::is_asset(&n.path))
        .flat_map(|n| {
            let (asm, bin) = crate::assets::export_paths(&n.path);
            [asm, bin]
        })
        .collect();
    for node in nodes {
        match &node.children {
            Some(children) => {
                let mut title = RichText::new(&node.name);
                if ctx.git.dir_changed(&node.path) {
                    title = title.color(crate::git_ui::change_color(crate::git::Change::Modified));
                }
                // Not an `egui::CollapsingHeader`: the row must be dragged
                // as well as clicked, like a file row.
                let id = ui.make_persistent_id(("tree-dir", &node.path));
                let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
                    ui.ctx(),
                    id,
                    false,
                );
                let header = ui.horizontal(|ui| {
                    let spacing = ui.spacing().item_spacing;
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let mark = fold_mark(ui, &state);
                    ui.spacing_mut().item_spacing = spacing;
                    let row = tree_file_row(ui, crate::icons::Symbol::Folder, title, false);
                    if mark.clicked() || row.clicked() {
                        state.toggle(ui);
                    }
                    row
                });
                let row = header.inner;
                row.dnd_set_drag_payload(TreeDrag(node.path.clone()));
                drop_target(ui, &header.response, &node.path, actions);
                theme::context_menu(&row, |ui| {
                    entry_menu(ui, &node.path, actions);
                    ui.separator();
                    edit_entry_menu(ui, &node.path, actions);
                });
                state.show_body_indented(&header.response, ui, |ui| {
                    if children.is_empty() {
                        // Visual only: nothing is created in the folder.
                        ui.label(RichText::new(tr!("(empty)")).italics().weak());
                    } else {
                        show_tree(ui, children, ctx, actions);
                    }
                });
            }
            None if exported.contains(&node.path) => {}
            None if asset_ui::is_asset(&node.path) => {
                let (asm, bin) = crate::assets::export_paths(&node.path);
                let exports: Vec<&TreeNode> = nodes
                    .iter()
                    .filter(|n| n.children.is_none() && (n.path == asm || n.path == bin))
                    .collect();
                if exports.is_empty() {
                    show_file(ui, node, ctx, actions);
                    continue;
                }
                // Folded under the asset: a click on the name opens the
                // editor, the arrow at the right edge shows the generated files.
                let open = exports.iter().any(|e| ctx.active == Some(e.path.as_path()));
                let id = ui.make_persistent_id(("asset-exports", &node.path));
                let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
                    ui.ctx(),
                    id,
                    open,
                );
                let header = ui
                    .horizontal(|ui| {
                        show_file(ui, node, ctx, actions);
                        // At the right edge of the panel, not next to the name.
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let toggle = fold_mark(ui, &state)
                                .on_hover_text(tr!("Show the exported .asm and .bin files"));
                            if toggle.clicked() {
                                state.toggle(ui);
                            }
                        });
                    })
                    .response;
                state.show_body_indented(&header, ui, |ui| {
                    for export in exports {
                        show_file(ui, export, ctx, actions);
                    }
                });
            }
            None => show_file(ui, node, ctx, actions),
        }
    }
}

/// A file of the Files panel, with its hint, click and context menu.
fn show_file(ui: &mut Ui, node: &TreeNode, ctx: &TreeCtx<'_>, actions: &mut Vec<Action>) {
    let is_main = ctx.main == Some(node.path.as_path());
    let is_active = ctx.active == Some(node.path.as_path());
    let icon = file_symbol(&node.path);
    let change = ctx.git.file_change(&node.path);
    let label = match change {
        Some(c) => format!("{}  {}", node.name, c.letter()),
        None => node.name.clone(),
    };
    let mut text = RichText::new(label);
    if is_main {
        text = text.strong().color(crate::theme::main_file_color());
    }
    if let Some(c) = change {
        text = text.color(crate::git_ui::change_color(c));
    }
    let response = tree_file_row(ui, icon, text, is_active);
    let hint = match (is_main, change) {
        (true, Some(c)) => Some(tr!("Main file of the project — {state}", state = c.label())),
        (true, None) => Some(tr!("Main file of the project").to_owned()),
        (false, Some(c)) => Some(tr!("Git: {state}", state = c.label())),
        (false, None) => None,
    };
    let response = match hint {
        Some(h) => response.on_hover_text(h),
        None => response,
    };
    if response.clicked() {
        actions.push(Action::OpenFile(node.path.clone()));
    }
    response.dnd_set_drag_payload(TreeDrag(node.path.clone()));
    if let Some(dir) = node.path.parent() {
        // Dropped on a file: into the folder of that file.
        drop_target(ui, &response, dir, actions);
    }
    theme::context_menu(&response, |ui| {
        if ui.button(tr!("Open")).clicked() {
            actions.push(Action::OpenFile(node.path.clone()));
        }
        if ui
            .add_enabled(!is_main, egui::Button::new(tr!("Set as main file")))
            .clicked()
        {
            actions.push(Action::SetMain(node.path.clone()));
        }
        edit_entry_menu(ui, &node.path, actions);
        ui.separator();
        if let Some(dir) = node.path.parent() {
            entry_menu(ui, dir, actions);
        }
    });
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// Tab, Shift+Tab, Enter and Backspace in the editor: tabs as spaces
/// aligned on the stops, kept indentation (see [`crate::indent`]). The
/// handled keys are removed from the events before the `TextEdit` sees
/// them, so the caller must keep the cursor in view: returns whether
/// a key was handled.
fn indent_keys(ui: &Ui, id: egui::Id, text: &mut String) -> bool {
    use egui::text::{CCursor, CCursorRange};
    if !ui.memory(|m| m.has_focus(id)) {
        return false;
    }
    let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), id) else {
        return false;
    };
    let Some(range) = state.cursor.char_range() else {
        return false;
    };
    let sorted = range.as_sorted_char_range();
    let mut sel = (sorted.start.0, sorted.end.0);
    let width = crate::indent::tab_width();
    let mut changed = false;
    ui.input_mut(|input| {
        input.events.retain(|event| {
            let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            else {
                return true;
            };
            if modifiers.command || modifiers.ctrl || modifiers.alt {
                return true;
            }
            match key {
                Key::Tab if modifiers.shift => sel = crate::indent::untab(text, sel, width),
                Key::Tab => sel = crate::indent::tab(text, sel, width),
                Key::Enter => sel = crate::indent::newline(text, sel),
                Key::Backspace if sel.0 == sel.1 && !modifiers.shift => {
                    match crate::indent::backspace(text, sel.0, width) {
                        Some(c) => sel = (c, c),
                        None => return true,
                    }
                }
                _ => return true,
            }
            changed = true;
            false
        });
    });
    if changed {
        state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(sel.0),
            CCursor::new(sel.1),
        )));
        state.store(ui.ctx(), id);
    }
    changed
}

/// Arrow of a foldable block: to the right when folded, down otherwise.
fn paint_fold_arrow(
    painter: &egui::Painter,
    center: egui::Pos2,
    size: f32,
    folded: bool,
    color: Color32,
) {
    let points = [(-1.0, -0.5), (0.0, 0.5), (1.0, -0.5)].map(|(x, y)| {
        let (x, y) = if folded { (y, x) } else { (x, y) };
        center + Vec2::new(x, y) * size
    });
    painter.add(egui::Shape::line(points.to_vec(), Stroke::new(1.5, color)));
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

/// Language of a condition.
#[derive(Clone, Copy)]
enum ConditionLanguage<'a> {
    /// Registers, memory and symbols.
    Machine(&'a c64_debug::SymbolTable),
    /// Variables of the program.
    Basic,
}

/// Condition of a breakpoint, its hit counter and "stop from hit"; returns
/// the new condition and the new "from" when they changed. A parse error is
/// shown in red.
fn condition_field(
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
fn access_label(kind: AccessKind) -> &'static str {
    match kind {
        AccessKind::Write => tr!("write"),
        AccessKind::Read => tr!("read"),
        AccessKind::Both => tr!("read or write"),
    }
}

/// Definitions of the KickAss sources other than the tab `current`: open
/// tabs as they are shown, and files of the project.
fn other_sources(docs: &[Document], current: usize, tree: &[TreeNode]) -> Vec<Source> {
    fn add_files(nodes: &[TreeNode], docs: &[Document], out: &mut Vec<Source>) {
        for node in nodes {
            if let Some(children) = &node.children {
                add_files(children, docs, out);
            } else if Language::from_path(&node.path) == Language::KickAss
                && !docs.iter().any(|d| d.path == node.path)
                && let Ok(bytes) = std::fs::read(&node.path)
            {
                let text = String::from_utf8_lossy(&bytes);
                out.push(Source::new(&Language::KickAss.tokenize(&text), &text));
            }
        }
    }
    let mut out: Vec<Source> = docs
        .iter()
        .enumerate()
        .filter(|(i, d)| *i != current && d.language == Language::KickAss)
        .map(|(_, d)| Source::new(&Language::KickAss.tokenize(&d.text), &d.text))
        .collect();
    add_files(tree, docs, &mut out);
    out
}

/// Places of "go back" kept at most.
const MAX_BACK: usize = 50;

/// Where "go to definition" leads.
enum Jump {
    /// Characters of a file, selected.
    Select(PathBuf, std::ops::Range<usize>),
    /// A whole file (`#import`).
    Open(PathBuf),
}

/// A KickAss file of the project, its text and where its names are defined.
type DefinitionSource = (PathBuf, String, Vec<(String, std::ops::Range<usize>)>);

/// The KickAss files of the project other than `current`: open tabs as they
/// are shown, then the files of the tree.
fn definition_sources(
    docs: &[Document],
    current: &Path,
    tree: &[TreeNode],
) -> Vec<DefinitionSource> {
    fn source(path: &Path, text: String) -> DefinitionSource {
        let places = source_symbols::places(&Language::KickAss.tokenize(&text), &text);
        (path.to_path_buf(), text, places)
    }
    fn add_files(
        nodes: &[TreeNode],
        docs: &[Document],
        current: &Path,
        out: &mut Vec<DefinitionSource>,
    ) {
        for node in nodes {
            if let Some(children) = &node.children {
                add_files(children, docs, current, out);
            } else if Language::from_path(&node.path) == Language::KickAss
                && node.path != current
                && !docs.iter().any(|d| d.path == node.path)
                && let Ok(bytes) = std::fs::read(&node.path)
            {
                // Same characters as once opened (CRLF read as LF).
                let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
                out.push(source(&node.path, text));
            }
        }
    }
    let mut out: Vec<DefinitionSource> = docs
        .iter()
        .filter(|d| d.path != current && d.language == Language::KickAss)
        .map(|d| source(&d.path, d.text.clone()))
        .collect();
    add_files(tree, docs, current, &mut out);
    out
}

/// Place on screen of a word of the editor (byte range in its text).
fn word_rect(
    output: &egui::text_edit::TextEditOutput,
    text: &str,
    range: &std::ops::Range<usize>,
) -> egui::Rect {
    let start = text[..range.start].chars().count();
    let end = start + text[range.clone()].chars().count();
    let pos = |i| output.galley.pos_from_cursor(egui::text::CCursor::new(i));
    pos(start)
        .union(pos(end))
        .translate(output.galley_pos.to_vec2())
}

/// Bar above the text of a tab whose file changed or vanished on disk
/// (decision 0038). `tab`: its area and its document.
fn disk_bar(
    ui: &mut Ui,
    change: DiskChange,
    i: usize,
    tab: (AreaId, DocId),
    can_save: bool,
    actions: &mut Vec<Action>,
) {
    egui::Frame::NONE
        .fill(ui.visuals().panel_fill)
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let warn = ui.visuals().warn_fg_color;
                match change {
                    DiskChange::Changed => {
                        ui.colored_label(warn, tr!("This file changed on disk."));
                        if ui
                            .button(tr!("Reload"))
                            .on_hover_text(tr!("Load the version on disk (Ctrl+Z to undo)"))
                            .clicked()
                        {
                            actions.push(Action::ReloadFromDisk(i));
                        }
                        if ui
                            .button(tr!("Keep the editor version"))
                            .on_hover_text(tr!("Saving will overwrite the version on disk"))
                            .clicked()
                        {
                            actions.push(Action::KeepMine(i));
                        }
                    }
                    DiskChange::Deleted => {
                        ui.colored_label(warn, tr!("This file was deleted on disk."));
                        if can_save && ui.button(tr!("Save")).clicked() {
                            actions.push(Action::Save(i));
                        }
                        if ui.button(tr!("Close")).clicked() {
                            actions.push(Action::CloseTab(tab.0, tab.1));
                        }
                    }
                }
            });
        });
}

/// Widget of the text of a document in an area.
fn editor_id(area: AreaId, path: &Path) -> egui::Id {
    egui::Id::unique(("editor-text", area, path))
}

/// The text of a document goes to another area, or is also shown there: same
/// cursor and same undo history.
fn copy_cursor(ctx: &egui::Context, doc: &Document, from: AreaId, to: AreaId) {
    if let Some(state) = egui::text_edit::TextEditState::load(ctx, editor_id(from, &doc.path)) {
        state.store(ctx, editor_id(to, &doc.path));
    }
}

/// Before the text is edited in the widget `id`: it takes the undo history of
/// the one used before, in another area. Its cursor stays in the text, which
/// may be shorter.
fn share_undo(ctx: &egui::Context, doc: &mut Document, id: egui::Id) {
    use egui::text::{CCursor, CCursorRange};
    use egui::text_edit::TextEditState;
    let Some(last) = doc.undo_view.replace(id).filter(|&last| last != id) else {
        return;
    };
    let Some(source) = TextEditState::load(ctx, last) else {
        return;
    };
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    // What was typed there is a step of its own.
    let mut undoer = source.undoer();
    undoer.add_undo(&(
        source.cursor.char_range().unwrap_or_default(),
        doc.text.clone(),
    ));
    state.set_undoer(undoer);
    if let Some(range) = state.cursor.char_range() {
        let end = doc.text.chars().count();
        let clamp = |c: CCursor| CCursor::new(c.index.0.min(end));
        let range = CCursorRange::two(clamp(range.secondary), clamp(range.primary));
        state.cursor.set_char_range(Some(range));
    }
    state.store(ctx, id);
}

/// Search results over the visible lines; the selected one is framed.
fn paint_results(
    painter: &egui::Painter,
    output: &egui::text_edit::TextEditOutput,
    found: &[std::ops::Range<usize>],
    selected: Option<&std::ops::Range<usize>>,
    folding: &crate::folding::Folding,
) {
    let clip = painter.clip_rect();
    let color = Color32::from_rgb(0xe5, 0xc0, 0x40);
    let mut start = 0;
    // A result is always on one line.
    for (n, row) in output.galley.rows.iter().enumerate() {
        let end = start + row.char_count_including_newline().0;
        let y = output.galley_pos.y + row.pos.y;
        let height = row.rect().height();
        if !folding.is_hidden(n) && y <= clip.bottom() && y + height >= clip.top() {
            let first = found.partition_point(|r| r.start < start);
            for r in found[first..].iter().take_while(|r| r.start < end) {
                let x = |i: usize| {
                    let cursor = egui::text::CCursor::new(i);
                    output.galley_pos.x + output.galley.pos_from_cursor(cursor).left()
                };
                let rect =
                    Rect::from_min_max(egui::pos2(x(r.start), y), egui::pos2(x(r.end), y + height));
                painter.rect_filled(rect, 2.0, color.gamma_multiply(0.3));
                if selected == Some(r) {
                    let stroke = Stroke::new(1.5, color);
                    painter.rect_stroke(rect, 2.0, stroke, egui::StrokeKind::Outside);
                }
            }
        }
        start = end;
    }
}

/// Byte position of character number `chars` (end of the text beyond).
fn char_to_byte(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(b, _)| b)
}

/// Colour of the LED of the 1541.
const LED_RED: egui::Color32 = egui::Color32::from_rgb(0xe0, 0x40, 0x30);

/// Small dot in the top right corner of a toolbar button: something is
/// active (drive LED, motor) or waits (unsaved changes).
fn activity_dot(ui: &Ui, r: &egui::Response, color: egui::Color32) {
    let center = r.rect.right_top() + egui::vec2(-5.0, 5.0);
    ui.painter()
        .circle_filled(center, 3.5, ui.visuals().panel_fill);
    ui.painter().circle_filled(center, 2.5, color);
}

/// Digit 0 to 9 of a key, if it is one.
fn digit(key: Option<Key>) -> Option<u8> {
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
