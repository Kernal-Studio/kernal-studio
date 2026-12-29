//! Settings window: paths of `c64.toml` (ROMs, KickAss, Java, VICE, test
//! files), interface language, tab width of the editor, color themes of the
//! interface and the editor, and controls of the joystick (keyboard, gamepad);
//! checked while typing, saved without losing the comments of the file, then
//! applied without restarting the IDE.
//!
//! Laid out like desktop IDEs: a window in the main one, the (filterable) tree of
//! pages on the left, the chosen page on the right with its breadcrumb and
//! titled sections, and OK / Cancel / Apply at the bottom.

use crate::fonts::{Fonts, TextFont};
use crate::icons::Symbol;
use crate::launcher::{Launcher, State};
use c64_i18n::{Lang, tr};
use std::path::Path;
use std::sync::mpsc;

use egui::{CentralPanel, Color32, Frame, Key, Margin, Panel, RichText, Sense, Stroke, Ui, vec2};

use crate::config::{self, Check, PathKind};
use crate::joystick::{Gamepads, PadCapture, PadMapping};
use crate::test_resources;
use crate::toolbar::ToolbarGroup;

type Probe = Vec<(&'static str, Result<String, String>)>;

/// Maximum width of the content of a page (the lines of the section titles
/// stop there, like the fields).
const PAGE_WIDTH: f32 = 620.0;
/// Height of a row of the tree.
const ROW_HEIGHT: f32 = 22.0;
/// Indentation of a level of the tree.
const TREE_INDENT: f32 = 16.0;

/// What changed when saving.
pub struct Saved {
    pub roms_changed: bool,
    /// The default video standard changed.
    pub video_changed: bool,
    /// The default SID model changed.
    pub sid_changed: bool,
    /// Keys of the keyboard-emulated joystick and controls of the gamepads.
    pub joystick: Option<([egui::Key; 6], PadMapping, u8)>,
    /// Positional mode and keys chosen by the user.
    pub keyboard: Option<crate::keymap::KeyboardSettings>,
}

/// Color of accepted values (success color of the interface theme).
fn good() -> Color32 {
    crate::theme::success_color()
}

/// Color of rejected values.
fn bad() -> Color32 {
    crate::theme::error_color()
}

/// Pages of the window.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Language,
    Editor,
    Appearance,
    Interface,
    EditorTheme,
    Toolbar,
    Emulator,
    Machine,
    Screen,
    Roms,
    C128Roms,
    TedRoms,
    Keyboard,
    Joystick,
    Tools,
    Assembler,
    ViceTests,
    Docs,
    Launcher,
}

/// Tree of the pages: a node and its children.
const TREE: &[(Page, &[Page])] = &[
    (Page::Language, &[]),
    (Page::Editor, &[]),
    (
        Page::Appearance,
        &[Page::Interface, Page::EditorTheme, Page::Toolbar],
    ),
    (
        Page::Emulator,
        &[
            Page::Machine,
            Page::Screen,
            Page::Roms,
            Page::C128Roms,
            Page::TedRoms,
            Page::Keyboard,
            Page::Joystick,
        ],
    ),
    (Page::Tools, &[Page::Assembler, Page::ViceTests, Page::Docs]),
    // Only in an AppImage.
    (Page::Launcher, &[]),
];

impl Page {
    fn title(self) -> &'static str {
        match self {
            Page::Language => tr!("Language"),
            Page::Editor => tr!("Editor"),
            Page::Appearance => tr!("Appearance"),
            Page::Interface => tr!("Interface"),
            Page::EditorTheme => tr!("Editor theme"),
            Page::Toolbar => tr!("Toolbar"),
            Page::Emulator => tr!("Emulator"),
            Page::Machine => tr!("Machine"),
            Page::Screen => tr!("Screen"),
            Page::Roms => tr!("C64 ROMs"),
            Page::C128Roms => tr!("C128 ROMs"),
            Page::TedRoms => tr!("C16 and Plus/4 ROMs"),
            Page::Keyboard => tr!("Keyboard"),
            Page::Joystick => tr!("Joystick"),
            Page::Tools => tr!("Tools"),
            Page::Assembler => tr!("Assembler"),
            Page::ViceTests => tr!("VICE and tests"),
            Page::Docs => tr!("Documentation"),
            Page::Launcher => tr!("Applications menu"),
        }
    }

    /// Group of [`config::GROUPS`] shown by the page.
    fn group(self) -> Option<usize> {
        match self {
            Page::Roms => Some(0),
            Page::Assembler => Some(1),
            Page::ViceTests => Some(2),
            Page::C128Roms => Some(3),
            Page::TedRoms => Some(4),
            _ => None,
        }
    }

    fn parent(self) -> Option<Page> {
        TREE.iter()
            .find(|(_, children)| children.contains(&self))
            .map(|(p, _)| *p)
    }

    fn children(self) -> &'static [Page] {
        TREE.iter()
            .find(|(p, _)| *p == self)
            .map_or(&[], |(_, c)| *c)
    }

    /// Words found by the search, in addition to the title.
    fn keywords(self) -> &'static str {
        match self {
            Page::Language => tr!("language english french translation locale"),
            Page::Editor => tr!("tab indentation spaces font size text"),
            Page::Interface => tr!("accent colour color dark light highlight"),
            Page::Appearance | Page::EditorTheme => {
                tr!("theme colors dark light import background")
            }
            Page::Joystick => {
                tr!("keys keyboard gamepad buttons fire second up down left right autofire rate")
            }
            Page::Keyboard => tr!("keys mapping positional layout games qwerty azerty"),
            Page::Toolbar => tr!("icons buttons groups hide show datasette tape drive disk"),
            Page::Machine => tr!("video standard pal ntsc 50 60 hz europe america sid 6581 8580"),
            Page::Screen => {
                tr!(
                    "crt effect scanlines beam lines curvature color bleed composite monitor tube television"
                )
            }
            Page::Tools => tr!("check version java kickass 64tass acme vice"),
            Page::ViceTests => tr!("download test files github"),
            Page::Launcher => tr!(
                "appimage launcher icon desktop shortcut install file types extensions open with"
            ),
            Page::Docs => tr!("help manual pack ksdoc download import font size text"),
            _ => "",
        }
    }

    /// Does the page match the search (already in lowercase)?
    fn matches(self, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        let hit = |s: &str| s.to_lowercase().contains(query);
        hit(self.title())
            || hit(self.keywords())
            || self.group().is_some_and(|g| {
                config::GROUPS[g].1.iter().any(|f| {
                    hit(c64_i18n::translate(f.label))
                        || hit(c64_i18n::translate(f.help))
                        || hit(f.key)
                })
            })
            || self.children().iter().any(|c| c.matches(query))
    }
}

/// Range of the values of a group in `values`.
fn group_range(group: usize) -> std::ops::Range<usize> {
    let start: usize = config::GROUPS[..group].iter().map(|(_, f)| f.len()).sum();
    start..start + config::GROUPS[group].1.len()
}

pub struct SettingsWindow {
    pub open: bool,
    values: Vec<String>,
    /// Values of the file when opened (to know what changed).
    saved: Vec<String>,
    checks: Vec<Check>,
    checked: Vec<String>,
    error: Option<String>,
    probe_rx: Option<mpsc::Receiver<Probe>>,
    probe: Option<Probe>,
    /// Download of the test files in progress, and files received out of the
    /// total.
    download_rx: Option<mpsc::Receiver<test_resources::Event>>,
    download_progress: (usize, usize),
    /// Result of the last download, shown under its button.
    download_result: Option<Result<String, String>>,
    /// Language of the interface (`None`: the system language).
    language: Option<Lang>,
    saved_language: Option<Lang>,
    /// Groups of toolbar icons hidden.
    toolbar_hidden: Vec<ToolbarGroup>,
    saved_toolbar_hidden: Vec<ToolbarGroup>,
    /// Tab width of the editor (section `[editor]`).
    tab_width: usize,
    saved_tab_width: usize,
    completion: bool,
    saved_completion: bool,
    /// Fonts of the editor and of the documentation (shown live).
    fonts: Fonts,
    saved_fonts: Fonts,
    /// Filter of the list of fonts being open.
    font_filter: String,
    /// Default video standard (section `[emulator]`).
    video: c64_core::VideoStandard,
    saved_video: c64_core::VideoStandard,
    /// Default SID model (section `[emulator]`).
    sid_model: c64_core::sid::SidModel,
    saved_sid_model: c64_core::sid::SidModel,
    /// CRT effect being adjusted (shown live) and the saved one (section `[crt]`).
    crt: crate::crt::Crt,
    saved_crt: crate::crt::Crt,
    /// Joystick keys (up, down, left, right, fire, second button).
    joy_keys: [egui::Key; 6],
    saved_joy_keys: [egui::Key; 6],
    /// Controls of the PC gamepads.
    joy_pad: PadMapping,
    saved_joy_pad: PadMapping,
    /// Autofire shots a second.
    joy_rate: u8,
    saved_joy_rate: u8,
    /// Positional mode and keys chosen by the user (section `[keyboard]`).
    keyboard: crate::keymap::KeyboardSettings,
    saved_keyboard: crate::keymap::KeyboardSettings,
    /// PC key awaited for the keyboard: replaces that key, or adds one.
    key_capture: Option<Option<Key>>,
    /// Action whose key is awaited.
    capturing: Option<usize>,
    /// Gamepad control awaited.
    pad_capture: Option<PadCapture>,
    /// Shown page.
    page: Page,
    /// Collapsed nodes of the tree.
    collapsed: Vec<Page>,
    /// Filter of the tree.
    search: String,
    /// Look of the interface being adjusted (shown live) and the saved one.
    look: crate::theme::Look,
    saved_look: crate::theme::Look,
    /// Hexadecimal input of the accent.
    accent_hex: String,
    editor_theme: crate::theme_ui::ThemeEditor,
    docs: crate::docs_ui::DocsPage,
    /// Launcher of the AppImage, with its state when the window was opened or changed it.
    launcher: Option<(Launcher, State)>,
    /// Add (true) or remove the launcher at the end of the frame.
    change_launcher: Option<bool>,
}

impl Default for SettingsWindow {
    fn default() -> Self {
        Self {
            open: false,
            values: Vec::new(),
            saved: Vec::new(),
            checks: Vec::new(),
            checked: Vec::new(),
            error: None,
            probe_rx: None,
            probe: None,
            download_rx: None,
            download_progress: (0, 0),
            download_result: None,
            language: None,
            saved_language: None,
            toolbar_hidden: Vec::new(),
            saved_toolbar_hidden: Vec::new(),
            tab_width: crate::indent::DEFAULT_TAB_WIDTH,
            saved_tab_width: crate::indent::DEFAULT_TAB_WIDTH,
            completion: true,
            saved_completion: true,
            fonts: Default::default(),
            saved_fonts: Default::default(),
            font_filter: String::new(),
            video: c64_core::VideoStandard::Pal,
            saved_video: c64_core::VideoStandard::Pal,
            sid_model: Default::default(),
            saved_sid_model: Default::default(),
            crt: Default::default(),
            saved_crt: Default::default(),
            joy_keys: crate::joystick::DEFAULT_KEYS,
            saved_joy_keys: crate::joystick::DEFAULT_KEYS,
            joy_pad: PadMapping::default(),
            saved_joy_pad: PadMapping::default(),
            joy_rate: crate::joystick::DEFAULT_AUTOFIRE_RATE,
            saved_joy_rate: crate::joystick::DEFAULT_AUTOFIRE_RATE,
            keyboard: Default::default(),
            saved_keyboard: Default::default(),
            key_capture: None,
            capturing: None,
            pad_capture: None,
            page: Page::Editor,
            collapsed: Vec::new(),
            search: String::new(),
            look: Default::default(),
            saved_look: Default::default(),
            accent_hex: String::new(),
            editor_theme: crate::theme_ui::ThemeEditor::new(),
            docs: Default::default(),
            launcher: None,
            change_launcher: None,
        }
    }
}

/// What the bottom buttons ask for.
#[derive(Default)]
struct Actions {
    apply: bool,
    ok: bool,
    cancel: bool,
}

impl SettingsWindow {
    /// Opens the window on the Documentation page.
    pub fn open_docs(&mut self, path: &Path) {
        self.open(path);
        self.page = Page::Docs;
    }

    /// True once after documentation packs were added or removed.
    pub fn take_docs_changed(&mut self) -> bool {
        self.docs.take_changed()
    }

    /// Opens the window with the current content of the file.
    pub fn open(&mut self, path: &Path) {
        if self.open {
            // Already open: the pending changes are kept.
            return;
        }
        match config::read_fields(path) {
            Ok(v) => {
                self.values = v.clone();
                self.saved = v;
                self.error = None;
            }
            Err(e) => {
                self.values = vec![String::new(); config::fields().count()];
                self.saved = self.values.clone();
                self.error = Some(e);
            }
        }
        self.language = config::read_language(path);
        self.saved_language = self.language;
        self.toolbar_hidden = config::read_toolbar_hidden(path);
        self.saved_toolbar_hidden = self.toolbar_hidden.clone();
        self.tab_width = config::read_tab_width(path);
        self.saved_tab_width = self.tab_width;
        self.completion = config::read_completion(path);
        self.saved_completion = self.completion;
        self.fonts = config::read_fonts(path);
        self.saved_fonts = self.fonts.clone();
        self.video = config::read_video(path);
        self.saved_video = self.video;
        self.sid_model = config::read_sid_model(path);
        self.saved_sid_model = self.sid_model;
        self.crt = config::read_crt(path);
        self.saved_crt = self.crt;
        self.keyboard = config::read_keyboard(path);
        self.saved_keyboard = self.keyboard.clone();
        let joystick = config::read_joystick(path);
        self.joy_keys = joystick.keys;
        self.saved_joy_keys = self.joy_keys;
        self.joy_pad = joystick.pad;
        self.saved_joy_pad = self.joy_pad.clone();
        self.joy_rate = joystick.autofire_rate;
        self.saved_joy_rate = self.joy_rate;
        self.stop_capture();
        self.look = config::read_look(path);
        self.saved_look = self.look;
        self.accent_hex = crate::theme::to_hex(self.look.accent);
        self.editor_theme.open(path);
        self.checked.clear();
        self.probe = None;
        self.download_result = None;
        self.launcher = Launcher::running().map(|l| {
            let state = l.state();
            (l, state)
        });
        self.open = true;
    }

    fn refresh_checks(&mut self) {
        if self.checked != self.values {
            self.checks = config::fields()
                .zip(&self.values)
                .map(|(f, v)| config::check(f, v))
                .collect();
            self.checked = self.values.clone();
        }
    }

    fn joystick_changed(&self) -> bool {
        self.joy_keys != self.saved_joy_keys
            || self.joy_pad != self.saved_joy_pad
            || self.joy_rate != self.saved_joy_rate
    }

    /// Gives up waiting for a key or a gamepad control.
    fn stop_capture(&mut self) {
        self.key_capture = None;
        self.capturing = None;
        self.pad_capture = None;
    }

    fn changed(&self) -> bool {
        self.values != self.saved
            || self.language != self.saved_language
            || self.toolbar_hidden != self.saved_toolbar_hidden
            || self.tab_width != self.saved_tab_width
            || self.completion != self.saved_completion
            || self.fonts != self.saved_fonts
            || self.video != self.saved_video
            || self.sid_model != self.saved_sid_model
            || self.crt != self.saved_crt
            || self.joystick_changed()
            || self.keyboard != self.saved_keyboard
            || self.look != self.saved_look
            || self.editor_theme.changed()
    }

    /// Look of the interface and editor theme being adjusted, shown live
    /// while the window is open.
    pub fn preview_themes(&self) -> Option<(crate::theme::Look, &crate::theme::Theme)> {
        self.open.then_some((self.look, &self.editor_theme.current))
    }

    /// Fonts being adjusted, shown live while the window is open.
    pub fn preview_fonts(&self) -> Option<&Fonts> {
        self.open.then_some(&self.fonts)
    }

    /// CRT effect being adjusted, shown live while the window is open.
    pub fn preview_crt(&self) -> Option<crate::crt::Crt> {
        self.open.then_some(self.crt)
    }

    fn roms_changed(&self) -> bool {
        config::fields()
            .zip(self.values.iter().zip(&self.saved))
            .any(|(f, (a, b))| f.section == "roms" && a.trim() != b.trim())
    }

    /// Does the page (or one of its subpages) have changes?
    fn page_modified(&self, page: Page) -> bool {
        let own = match page {
            Page::Language => self.language != self.saved_language,
            Page::Editor => {
                self.tab_width != self.saved_tab_width
                    || self.completion != self.saved_completion
                    || self.fonts.editor != self.saved_fonts.editor
            }
            Page::Docs => self.fonts.docs != self.saved_fonts.docs,
            Page::Machine => {
                self.video != self.saved_video || self.sid_model != self.saved_sid_model
            }
            Page::Screen => self.crt != self.saved_crt,
            Page::Toolbar => self.toolbar_hidden != self.saved_toolbar_hidden,
            Page::Joystick => self.joystick_changed(),
            Page::Keyboard => self.keyboard != self.saved_keyboard,
            Page::Interface => self.look != self.saved_look,
            Page::EditorTheme => self.editor_theme.changed(),
            p => p.group().is_some_and(|g| {
                let r = group_range(g);
                self.values[r.clone()] != self.saved[r]
            }),
        };
        own || page.children().iter().any(|c| self.page_modified(*c))
    }

    /// Does the page (or one of its subpages) have a rejected value?
    fn page_bad(&self, page: Page) -> bool {
        let own = match page {
            Page::Joystick => !crate::joystick::key_problems(&self.joy_keys).is_empty(),
            p => p.group().is_some_and(|g| {
                self.checks[group_range(g)]
                    .iter()
                    .any(|c| matches!(c, Check::Bad(_)))
            }),
        };
        own || page.children().iter().any(|c| self.page_bad(*c))
    }

    /// Shows the window; returns what changed after a successful save, and a
    /// message for the status bar.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        gamepads: &Gamepads,
    ) -> (Option<Saved>, Option<(String, bool)>) {
        // Even when closed: a download started before goes on.
        let downloaded = self.poll_download(path);
        if !self.open {
            return (None, downloaded);
        }
        if let Some(rx) = &self.probe_rx
            && let Ok(result) = rx.try_recv()
        {
            self.probe = Some(result);
            self.probe_rx = None;
        }
        self.refresh_checks();

        let actions = self.window(ctx, gamepads);

        let mut saved = None;
        let mut status = downloaded;
        if let Some(add) = self.change_launcher.take() {
            status = Some(match self.update_launcher(add, path) {
                Ok(()) if add => (
                    tr!("Kernal Studio is in the applications menu.").into(),
                    false,
                ),
                Ok(()) => (
                    tr!("Kernal Studio is not in the applications menu.").into(),
                    false,
                ),
                Err(e) => {
                    self.error = Some(e.clone());
                    (e, true)
                }
            });
        }
        if (actions.apply || actions.ok) && self.changed() {
            match self.save(path) {
                Ok(s) => {
                    saved = Some(s);
                    status = Some((
                        tr!("Settings saved in {path}.", path = path.display()),
                        false,
                    ));
                }
                Err(e) => {
                    status = Some((e.clone(), true));
                    self.error = Some(e);
                    // Do not close: the error stays shown.
                    return (None, status);
                }
            }
        }
        if actions.cancel {
            self.values = self.saved.clone();
            self.tab_width = self.saved_tab_width;
            self.completion = self.saved_completion;
            self.fonts = self.saved_fonts.clone();
            self.video = self.saved_video;
            self.sid_model = self.saved_sid_model;
            self.crt = self.saved_crt;
            self.toolbar_hidden = self.saved_toolbar_hidden.clone();
            self.joy_keys = self.saved_joy_keys;
            self.joy_pad = self.saved_joy_pad.clone();
            self.joy_rate = self.saved_joy_rate;
            self.keyboard = self.saved_keyboard.clone();
            self.look = self.saved_look;
            self.editor_theme.revert();
        }
        if actions.ok || actions.cancel {
            self.open = false;
            self.stop_capture();
        }
        (saved, status)
    }

    /// Draws the window in the main one. The IDE behind it takes neither the
    /// pointer nor the keyboard (a key being chosen must not reach the editor
    /// or the C64), but is not dimmed: the themes are previewed there.
    fn window(&mut self, ctx: &egui::Context, gamepads: &Gamepads) -> Actions {
        if self.page != Page::Joystick && self.page != Page::Keyboard {
            self.stop_capture();
        }
        let id = egui::Id::unique("settings-window");
        let layer = egui::LayerId::new(egui::Order::Middle, id);
        // Escape first closes a dialog in front or an open list, or abandons
        // the capture of a key or a control.
        let in_front = ctx.memory(|m| m.top_modal_layer()) == Some(layer);
        let capturing =
            self.capturing.is_some() || self.pad_capture.is_some() || self.key_capture.is_some();
        let escape = in_front
            && !capturing
            && !egui::Popup::is_any_open(ctx)
            && ctx.input(|i| i.key_pressed(Key::Escape));

        crate::centering::block_behind(ctx, layer);
        let opening = !crate::centering::was_shown(ctx, id);
        let room = ctx.content_rect().size() - vec2(40.0, 80.0);
        let mut open = true;
        let shown = crate::centering::window(ctx, id, opening, egui::Window::new(tr!("Settings")))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(vec2(920.0, 620.0).min(room))
            .min_size(vec2(640.0, 380.0).min(room))
            .max_size(room)
            .show(ctx, |ui| self.contents(ui, gamepads));
        let mut actions = shown.and_then(|r| r.inner).unwrap_or_default();
        // The close button of the window and Escape mean Cancel.
        actions.cancel |= !open || escape;
        actions
    }

    /// Follows the download of the test files. Once they are installed, their
    /// paths are written to `c64.toml` at once; the other pending changes of
    /// the window stay pending. Returns a message for the status bar.
    fn poll_download(&mut self, path: &Path) -> Option<(String, bool)> {
        let rx = self.download_rx.as_ref()?;
        let result = loop {
            match rx.try_recv() {
                Ok(test_resources::Event::Progress(done, total)) => {
                    self.download_progress = (done, total);
                }
                Ok(test_resources::Event::Done(result)) => break result,
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    break Err(tr!("The download was interrupted.").into());
                }
            }
        };
        self.download_rx = None;
        let result = result.and_then(|dir| {
            let changes = test_resources::settings(&dir);
            config::update_fields(path, &changes)?;
            if self.open {
                for (i, value) in changes {
                    self.values[i] = value.clone();
                    self.saved[i] = value;
                }
            }
            Ok(tr!(
                "Test files installed in {path}. The paths have been updated.",
                path = dir.display()
            ))
        });
        self.download_result = Some(result.clone());
        Some(match result {
            Ok(msg) => (msg, false),
            Err(e) => (e, true),
        })
    }

    fn save(&mut self, path: &Path) -> Result<Saved, String> {
        let roms_changed = self.roms_changed();
        let joy_changed = self.joystick_changed();
        let video_changed = self.video != self.saved_video;
        let sid_changed = self.sid_model != self.saved_sid_model;
        let keyboard_changed = self.keyboard != self.saved_keyboard;
        config::write_fields(path, &self.values)
            .and_then(|()| config::write_language(path, self.language))
            .and_then(|()| config::write_tab_width(path, self.tab_width))
            .and_then(|()| config::write_completion(path, self.completion))
            .and_then(|()| config::write_fonts(path, &self.fonts))
            .and_then(|()| config::write_video(path, self.video))
            .and_then(|()| config::write_sid_model(path, self.sid_model))
            .and_then(|()| config::write_crt(path, &self.crt))
            .and_then(|()| config::write_toolbar_hidden(path, &self.toolbar_hidden))
            .and_then(|()| {
                config::write_joystick_controls(path, self.joy_keys, &self.joy_pad, self.joy_rate)
            })
            .and_then(|()| config::write_keyboard(path, &self.keyboard))
            .and_then(|()| config::write_look(path, &self.look))
            .and_then(|()| config::write_theme(path, &self.editor_theme.current))?;
        self.saved_look = self.look;
        self.editor_theme.mark_saved();
        self.saved = self.values.clone();
        self.saved_tab_width = self.tab_width;
        self.saved_completion = self.completion;
        self.saved_fonts = self.fonts.clone();
        self.saved_video = self.video;
        self.saved_sid_model = self.sid_model;
        self.saved_crt = self.crt;
        self.saved_toolbar_hidden = self.toolbar_hidden.clone();
        self.saved_joy_keys = self.joy_keys;
        self.saved_joy_pad = self.joy_pad.clone();
        self.saved_joy_rate = self.joy_rate;
        self.saved_keyboard = self.keyboard.clone();
        self.saved_language = self.language;
        c64_i18n::set_lang(config::effective_language(self.language));
        self.error = None;
        Ok(Saved {
            roms_changed,
            video_changed,
            sid_changed,
            joystick: joy_changed.then(|| (self.joy_keys, self.joy_pad.clone(), self.joy_rate)),
            keyboard: keyboard_changed.then(|| self.keyboard.clone()),
        })
    }

    fn contents(&mut self, ui: &mut Ui, gamepads: &Gamepads) -> Actions {
        let mut actions = Actions::default();
        let visuals = ui.visuals().clone();

        Panel::bottom("settings-buttons")
            .frame(
                Frame::new()
                    .fill(visuals.panel_fill)
                    .inner_margin(Margin::symmetric(12, 10)),
            )
            .show(ui, |ui| self.buttons(ui, &mut actions));

        Panel::left("settings-tree")
            .resizable(true)
            .default_size(250.0)
            .size_range(180.0..=420.0)
            .frame(
                Frame::new()
                    .fill(visuals.extreme_bg_color)
                    .inner_margin(Margin::symmetric(8, 10)),
            )
            .show(ui, |ui| self.tree(ui));

        CentralPanel::default()
            .frame(Frame::new().fill(visuals.panel_fill).inner_margin(Margin {
                left: 16,
                right: 16,
                top: 10,
                bottom: 8,
            }))
            .show(ui, |ui| {
                self.breadcrumb(ui);
                ui.add_space(10.0);
                egui::ScrollArea::vertical()
                    .id_salt("settings-page")
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        ui.set_max_width(PAGE_WIDTH.min(ui.available_width()));
                        self.page(ui, gamepads);
                    });
            });
        actions
    }

    // ----- Tree ------------------------------------------------------------

    fn tree(&mut self, ui: &mut Ui) {
        ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .hint_text((
                    crate::icons::symbol_image(ui, Symbol::Search, ui.visuals().weak_text_color()),
                    tr!("Search"),
                ))
                .background_color(ui.visuals().panel_fill)
                .desired_width(f32::INFINITY),
        );
        ui.add_space(6.0);
        let query = self.search.trim().to_lowercase();
        egui::ScrollArea::vertical()
            .id_salt("settings-tree-scroll")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut any = false;
                for (node, children) in TREE {
                    let exists = *node != Page::Launcher || self.launcher.is_some();
                    if !exists || !node.matches(&query) {
                        continue;
                    }
                    any = true;
                    let has_children = !children.is_empty();
                    // During a search, everything is expanded.
                    let open = !query.is_empty() || !self.collapsed.contains(node);
                    let response = self.tree_row(ui, *node, 0, has_children.then_some(open));
                    if response.clicked() {
                        self.page = *node;
                        if has_children && query.is_empty() {
                            if open {
                                self.collapsed.push(*node);
                            } else {
                                self.collapsed.retain(|p| p != node);
                            }
                        }
                    }
                    if open {
                        for child in *children {
                            let shown = child.matches(&query)
                                || node.title().to_lowercase().contains(&query);
                            if shown && self.tree_row(ui, *child, 1, None).clicked() {
                                self.page = *child;
                            }
                        }
                    }
                }
                if !any {
                    ui.add_space(8.0);
                    ui.weak(tr!("No settings found."));
                }
            });
    }

    /// A row of the tree, over the full width; `open` is `Some` for a node
    /// that has children.
    fn tree_row(
        &self,
        ui: &mut Ui,
        page: Page,
        depth: usize,
        open: Option<bool>,
    ) -> egui::Response {
        let width = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), Sense::click());
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let visuals = ui.visuals();
        let selected = self.page == page;
        let painter = ui.painter();
        if selected {
            painter.rect_filled(rect, 3.0, visuals.selection.bg_fill);
        } else if response.hovered() {
            painter.rect_filled(rect, 3.0, visuals.widgets.hovered.weak_bg_fill);
        }
        let text_color = if selected {
            visuals.selection.stroke.color
        } else {
            visuals.text_color()
        };
        let x = rect.left() + 4.0 + depth as f32 * TREE_INDENT;
        let cy = rect.center().y;
        if let Some(open) = open {
            // Chevron: › collapsed, ⌄ expanded.
            let c = egui::pos2(x + 6.0, cy);
            let s = 3.5;
            let points = if open {
                vec![
                    c + vec2(-s, -s * 0.5),
                    c + vec2(0.0, s * 0.5),
                    c + vec2(s, -s * 0.5),
                ]
            } else {
                vec![
                    c + vec2(-s * 0.5, -s),
                    c + vec2(s * 0.5, 0.0),
                    c + vec2(-s * 0.5, s),
                ]
            };
            painter.add(egui::Shape::line(points, Stroke::new(1.5, text_color)));
        }
        let font = egui::TextStyle::Body.resolve(ui.style());
        painter.text(
            egui::pos2(x + TREE_INDENT, cy),
            egui::Align2::LEFT_CENTER,
            page.title(),
            font.clone(),
            text_color,
        );
        // Mark on the right: error, otherwise unsaved change.
        let mark = if self.page_bad(page) {
            Some((Symbol::Cross, bad(), tr!("Invalid value")))
        } else if self.page_modified(page) {
            Some((
                Symbol::Dot,
                visuals.warn_fg_color,
                tr!("Modified, not saved"),
            ))
        } else {
            None
        };
        if let Some((symbol, color, tip)) = mark {
            let side = font.size * 0.6;
            let r = egui::Rect::from_center_size(
                egui::pos2(rect.right() - 8.0 - side * 0.5, cy),
                egui::Vec2::splat(side),
            );
            crate::icons::paint_symbol(painter, r, symbol, color);
            return response.on_hover_text(tip);
        }
        response
    }

    // ----- Page ------------------------------------------------------------

    fn breadcrumb(&self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if let Some(parent) = self.page.parent() {
                ui.label(parent.title());
                ui.add(crate::icons::symbol_image(
                    ui,
                    Symbol::Next,
                    ui.visuals().weak_text_color(),
                ));
            }
            ui.label(RichText::new(self.page.title()).strong());
        });
    }

    fn page(&mut self, ui: &mut Ui, gamepads: &Gamepads) {
        match self.page {
            Page::Language => self.language_page(ui),
            Page::Launcher => self.launcher_page(ui),
            Page::Editor => {
                section(
                    ui,
                    tr!("Text"),
                    Some(tr!(
                        "Font of the editor and of the code in the documentation."
                    )),
                );
                font_rows(
                    ui,
                    "settings-editor-font",
                    &mut self.fonts.editor,
                    crate::fonts::DEFAULT_EDITOR_FONT,
                    true,
                    &mut self.font_filter,
                );
                section(ui, tr!("Indentation"), None);
                indented(ui, |ui| {
                    egui::Grid::new("settings-editor")
                        .num_columns(2)
                        .spacing([12.0, 8.0])
                        .show(ui, |ui| {
                            ui.label(tr!("Tab width:"));
                            ui.add(
                                egui::DragValue::new(&mut self.tab_width)
                                    .range(
                                        crate::indent::MIN_TAB_WIDTH..=crate::indent::MAX_TAB_WIDTH,
                                    )
                                    .suffix(tr!(" spaces")),
                            );
                            ui.end_row();
                        });
                    hint(ui, tr!("The Tab key inserts spaces."));
                });
                section(ui, tr!("Completion"), None);
                indented(ui, |ui| {
                    ui.checkbox(&mut self.completion, tr!("Suggest words while typing"));
                    hint(
                        ui,
                        tr!("Ctrl+Shift+Space shows the suggestions at any time."),
                    );
                });
            }
            Page::Interface => self.interface_page(ui),
            Page::EditorTheme => self.editor_theme.show(ui),
            Page::Toolbar => self.toolbar_page(ui),
            Page::Machine => self.machine_page(ui),
            Page::Screen => self.screen_page(ui),
            Page::Emulator | Page::Tools | Page::Appearance => {
                if self.page == Page::Tools {
                    self.probe_section(ui);
                }
                section(ui, tr!("Pages"), None);
                indented(ui, |ui| {
                    for child in self.page.children() {
                        if ui.link(child.title()).clicked() {
                            self.page = *child;
                        }
                    }
                });
            }
            Page::Roms => {
                self.fields_section(
                    ui,
                    0,
                    tr!("ROM images"),
                    tr!(
                        "Original ROM files required by the emulator. The machine restarts \
                         when a changed ROM is saved."
                    ),
                );
            }
            Page::C128Roms => {
                self.fields_section(
                    ui,
                    3,
                    tr!("ROM images"),
                    tr!(
                        "Original ROM files, required only for C128 projects. The machine \
                         restarts when a changed ROM is saved."
                    ),
                );
            }
            Page::TedRoms => {
                self.fields_section(
                    ui,
                    4,
                    tr!("ROM images"),
                    tr!(
                        "Original ROM files, required only for C16 and Plus/4 projects. The \
                         machine restarts when a changed ROM is saved."
                    ),
                );
            }
            Page::Keyboard => self.keyboard_page(ui),
            Page::Joystick => {
                self.joystick_keys(ui);
                self.gamepad_controls(ui, gamepads);
                self.autofire_rate(ui);
            }
            Page::Assembler => {
                self.fields_section(
                    ui,
                    1,
                    "KickAss, 64tass, ACME",
                    tr!("Assemblers of the projects that choose them. KickAss requires Java."),
                );
                self.probe_section(ui);
            }
            Page::ViceTests => {
                self.fields_section(
                    ui,
                    2,
                    "VICE",
                    tr!(
                        "Files used to test the accuracy of the emulator. Not required to use \
                         Kernal Studio."
                    ),
                );
                self.download_section(ui);
                self.probe_section(ui);
            }
            Page::Docs => {
                section(
                    ui,
                    tr!("Text"),
                    Some(tr!(
                        "Font of the documentation. The font of the code is set in Editor."
                    )),
                );
                font_rows(
                    ui,
                    "settings-docs-font",
                    &mut self.fonts.docs,
                    crate::fonts::DEFAULT_DOCS_FONT,
                    false,
                    &mut self.font_filter,
                );
                self.docs.show(ui);
            }
        }
    }

    /// Defaults of the machine: video standard, SID model.
    fn machine_page(&mut self, ui: &mut Ui) {
        use c64_core::VideoStandard;
        section(
            ui,
            tr!("Video standard"),
            Some(tr!(
                "Default standard, used when the project does not specify one. The machine \
                 restarts when it changes."
            )),
        );
        indented(ui, |ui| {
            for (standard, help) in [
                (
                    VideoStandard::Pal,
                    tr!("European C64: 50 frames a second, 312 lines of 63 cycles."),
                ),
                (
                    VideoStandard::Ntsc,
                    tr!("American C64: 60 frames a second, 263 lines of 65 cycles."),
                ),
            ] {
                ui.radio_value(&mut self.video, standard, standard.name());
                ui.indent(standard.key(), |ui| hint(ui, help));
            }
        });
        section(
            ui,
            tr!("SID model"),
            Some(tr!(
                "Default sound chip, used when the project does not specify one."
            )),
        );
        indented(ui, |ui| {
            use c64_core::sid::SidModel;
            for (model, help) in [
                (
                    SidModel::Mos6581,
                    tr!("Original C64: non-linear filter, audible digitised samples"),
                ),
                (SidModel::Mos8580, tr!("C64C: more linear filter")),
            ] {
                ui.radio_value(&mut self.sid_model, model, model.key());
                ui.indent(model.key(), |ui| hint(ui, help));
            }
        });
    }

    /// CRT effect of the emulated screens (decision 0051).
    fn screen_page(&mut self, ui: &mut Ui) {
        section(
            ui,
            tr!("CRT effect"),
            Some(tr!(
                "Look of a tube monitor on the emulated screens. Screenshots and videos keep \
                 the plain picture."
            )),
        );
        indented(ui, |ui| {
            ui.checkbox(&mut self.crt.enabled, tr!("Show the CRT effect"));
            ui.add_space(6.0);
            let default = crate::crt::Crt::default();
            ui.add_enabled_ui(self.crt.enabled, |ui| {
                egui::Grid::new("settings-crt")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        for (label, help, value) in [
                            (
                                tr!("Scanlines:"),
                                tr!("Darkness of the gaps between the lines"),
                                &mut self.crt.scanlines,
                            ),
                            (
                                tr!("Beam width:"),
                                tr!("Thickness of the lines drawn by the beam"),
                                &mut self.crt.beam_width,
                            ),
                            (
                                tr!("Curvature:"),
                                tr!("Bulge of the picture; 0 for a flat screen"),
                                &mut self.crt.curvature,
                            ),
                            (
                                tr!("Color bleed:"),
                                tr!("Colors spilling over the pixels beside them, as with a \
                                     composite video cable; not on the 80-column screen"),
                                &mut self.crt.color_bleed,
                            ),
                        ] {
                            ui.label(label);
                            ui.add(egui::Slider::new(value, 0..=100).suffix(" %"))
                                .on_hover_text(help);
                            ui.end_row();
                        }
                    });
                hint(
                    ui,
                    tr!(
                        "The lines appear once the screen is enlarged to about twice its size, \
                         and are clearest in full screen."
                    ),
                );
                ui.add_space(8.0);
                let defaults = crate::crt::Crt {
                    enabled: self.crt.enabled,
                    ..default
                };
                if ui
                    .add_enabled(
                        self.crt != defaults,
                        egui::Button::new(tr!("Restore the default values")),
                    )
                    .clicked()
                {
                    self.crt = defaults;
                }
            });
        });
    }

    /// Groups of icons shown in the toolbar.
    fn toolbar_page(&mut self, ui: &mut Ui) {
        section(
            ui,
            tr!("Icon groups"),
            Some(tr!(
                "Groups of buttons shown in the toolbar. Hidden commands remain available in \
                 the menus."
            )),
        );
        indented(ui, |ui| {
            for group in ToolbarGroup::ALL {
                let mut shown = !self.toolbar_hidden.contains(&group);
                if ui.checkbox(&mut shown, group.title()).changed() {
                    if shown {
                        self.toolbar_hidden.retain(|g| *g != group);
                    } else {
                        // Kept in the order of the toolbar.
                        self.toolbar_hidden.push(group);
                        self.toolbar_hidden
                            .sort_by_key(|g| ToolbarGroup::ALL.iter().position(|a| a == g));
                    }
                }
                ui.indent(group.key(), |ui| hint(ui, group.description()));
            }
        });
    }

    /// Opens the window on the page of the editor theme.
    pub fn open_editor_theme(&mut self, path: &Path) {
        self.open(path);
        self.page = Page::EditorTheme;
    }

    /// Opens the window on the Interface page (palette and accent).
    pub fn open_interface(&mut self, path: &Path) {
        self.open(path);
        self.page = Page::Interface;
    }

    fn interface_page(&mut self, ui: &mut Ui) {
        use crate::theme::{ACCENTS, Mode};
        section(ui, tr!("Brightness"), None);
        indented(ui, |ui| {
            ui.horizontal(|ui| {
                for mode in Mode::ALL {
                    ui.radio_value(&mut self.look.mode, mode, mode.label());
                }
            });
        });
        if crate::title_bar::AVAILABLE {
            section(ui, tr!("Title bar"), None);
            indented(ui, |ui| {
                ui.checkbox(
                    &mut self.look.integrated_title_bar,
                    tr!("Title bar of the IDE, with the menus and the window buttons"),
                )
                .on_hover_text(tr!("When unchecked, the title bar of the system is used."));
                ui.add_enabled(
                    self.look.integrated_title_bar,
                    egui::Checkbox::new(
                        &mut self.look.hamburger_menu,
                        tr!("Menus grouped under a single button"),
                    ),
                )
                .on_hover_text(tr!("When unchecked, the menus are shown in the title bar."));
            });
        }
        section(
            ui,
            tr!("Accent color"),
            Some(tr!(
                "Color of the active items: menus, current tab, buttons and selected text."
            )),
        );
        indented(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                for &(name, color) in ACCENTS {
                    let color = egui::Color32::from_rgb(
                        (color >> 16) as u8,
                        (color >> 8) as u8,
                        color as u8,
                    );
                    let (rect, r) =
                        ui.allocate_exact_size(egui::Vec2::splat(30.0), egui::Sense::click());
                    let chosen = self.look.accent == color;
                    let painter = ui.painter();
                    if chosen || r.hovered() {
                        painter.rect_stroke(
                            rect,
                            8.0,
                            egui::Stroke::new(2.0, ui.visuals().strong_text_color()),
                            egui::StrokeKind::Inside,
                        );
                    }
                    painter.rect_filled(rect.shrink(4.0), 5.0, color);
                    if r.on_hover_text(c64_i18n::translate(name)).clicked() {
                        self.look.accent = color;
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(tr!("Other color:"));
                let accent = &mut self.look.accent;
                let mut rgb = [accent.r(), accent.g(), accent.b()];
                if ui.color_edit_button_srgb(&mut rgb).changed() {
                    *accent = egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                }
                let r = ui.add_sized(
                    egui::vec2(84.0, ui.spacing().interact_size.y),
                    egui::TextEdit::singleline(&mut self.accent_hex)
                        .font(egui::TextStyle::Monospace),
                );
                if r.changed()
                    && let Some(c) = crate::theme::parse_hex(&self.accent_hex)
                {
                    *accent = egui::Color32::from_rgb(c.r(), c.g(), c.b());
                }
                // An incomplete input is kept while typing.
                if !r.has_focus() {
                    self.accent_hex = crate::theme::to_hex(*accent);
                }
            });
        });
    }

    fn launcher_page(&mut self, ui: &mut Ui) {
        section(
            ui,
            tr!("Applications menu"),
            Some(tr!(
                "The launcher, the icon and the file types follow this AppImage when it is updated or moved."
            )),
        );
        let Some((launcher, state)) = &self.launcher else {
            return;
        };
        indented(ui, |ui| {
            let (text, button) = match state {
                State::Absent => (
                    tr!("Kernal Studio is not in the applications menu.").to_owned(),
                    tr!("Add"),
                ),
                State::Mine => (
                    tr!("Kernal Studio is in the applications menu.").to_owned(),
                    tr!("Remove"),
                ),
                State::OtherAppImage(path) => (
                    tr!(
                        "The launcher starts another AppImage: {path}",
                        path = path.display()
                    ),
                    tr!("Use this AppImage"),
                ),
                State::Foreign => (
                    tr!(
                        "The launcher was not written by this AppImage: {path}",
                        path = launcher.file().display()
                    ),
                    tr!("Replace"),
                ),
            };
            ui.label(text);
            ui.add_space(4.0);
            if ui.button(button).clicked() {
                self.change_launcher = Some(*state != State::Mine);
            }
        });
    }

    /// Done at once, without waiting for Apply.
    fn update_launcher(&mut self, add: bool, config: &Path) -> Result<(), String> {
        let Some((launcher, state)) = &mut self.launcher else {
            return Ok(());
        };
        let done = if add {
            launcher.install()
        } else {
            launcher.remove()
        };
        *state = launcher.state();
        done?;
        self.error = None;
        config::stop_offering_launcher(config)
    }

    fn language_page(&mut self, ui: &mut Ui) {
        section(ui, tr!("Interface language"), None);
        indented(ui, |ui| {
            let system = c64_i18n::system_lang();
            ui.radio_value(
                &mut self.language,
                None,
                tr!(
                    "System language ({language})",
                    language = system.native_name()
                ),
            );
            for lang in Lang::ALL {
                ui.radio_value(&mut self.language, Some(lang), lang.native_name());
            }
        });
    }

    /// Section of the paths of a group of `c64.toml`.
    fn fields_section(&mut self, ui: &mut Ui, group: usize, title: &str, description: &str) {
        section(ui, title, Some(description));
        let range = group_range(group);
        indented(ui, |ui| {
            egui::Grid::new(("settings-fields", group))
                .num_columns(3)
                .spacing([12.0, 3.0])
                .show(ui, |ui| {
                    for (field, index) in config::GROUPS[group].1.iter().zip(range) {
                        let label = c64_i18n::translate(field.label);
                        let help = c64_i18n::translate(field.help);
                        ui.label(tr!("{label}:", label = label)).on_hover_text(help);
                        let value = &mut self.values[index];
                        ui.add_sized(
                            [360.0, 22.0],
                            egui::TextEdit::singleline(value).hint_text(help),
                        );
                        if ui.button("…").on_hover_text(tr!("Browse")).clicked()
                            && let Some(p) = pick(field.kind, label, value)
                        {
                            *value = p;
                        }
                        ui.end_row();
                        // State of the value, under the field.
                        ui.label("");
                        let (icon, color, text) = match &self.checks[index] {
                            Check::Ok(t) => (Symbol::Check, good(), t),
                            Check::Empty(t) => (Symbol::Minus, ui.visuals().weak_text_color(), t),
                            Check::Warning(t) => {
                                (Symbol::Warning, crate::theme::warning_color(), t)
                            }
                            Check::Bad(t) => (Symbol::Cross, bad(), t),
                        };
                        ui.vertical(|ui| {
                            crate::icons::symbol_label(ui, icon, color, text.as_str(), true);
                            ui.add_space(8.0);
                        });
                        ui.end_row();
                    }
                });
        });
    }

    /// Downloads the test files and sets their paths, instead of choosing
    /// them by hand in the fields above.
    fn download_section(&mut self, ui: &mut Ui) {
        section(
            ui,
            tr!("Test files"),
            Some(tr!(
                "Downloads the test files (about 6 MB) and fills in the paths above."
            )),
        );
        indented(ui, |ui| {
            let Some(dir) = config::test_resources_dir() else {
                ui.weak(tr!("(configuration folder not found)"));
                return;
            };
            let busy = self.download_rx.is_some();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!busy, egui::Button::new(tr!("Download the test files")))
                    .on_hover_text(tr!("Installed in {path}.", path = dir.display()))
                    .clicked()
                {
                    let repaint = ui.ctx().clone();
                    self.download_rx = Some(test_resources::start(dir, move || {
                        repaint.request_repaint()
                    }));
                    self.download_progress = (0, 0);
                    self.download_result = None;
                }
                if busy {
                    let (done, total) = self.download_progress;
                    ui.spinner();
                    ui.weak(tr!("{done} of {total} files", done = done, total = total));
                } else {
                    ui.hyperlink_to("GitHub", test_resources::REPOSITORY)
                        .on_hover_text(test_resources::REPOSITORY);
                }
            });
            match &self.download_result {
                Some(Ok(msg)) => {
                    crate::icons::symbol_label(ui, Symbol::Check, good(), msg.as_str(), false)
                }
                Some(Err(e)) => {
                    crate::icons::symbol_label(ui, Symbol::Cross, bad(), e.as_str(), false)
                }
                None => return,
            };
        });
    }

    /// Runs Java, KickAss, 64tass, ACME and VICE to read their version.
    fn probe_section(&mut self, ui: &mut Ui) {
        section(
            ui,
            tr!("Tool check"),
            Some(tr!(
                "Checks the paths of Java, KickAss, 64tass, ACME and VICE and shows their versions."
            )),
        );
        indented(ui, |ui| {
            let busy = self.probe_rx.is_some();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!busy, egui::Button::new(tr!("Check the tools")))
                    .clicked()
                {
                    let (tx, rx) = mpsc::channel();
                    let values = self.values.clone();
                    let repaint = ui.ctx().clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(config::probe_tools(&values));
                        repaint.request_repaint();
                    });
                    self.probe_rx = Some(rx);
                    self.probe = None;
                }
                if busy {
                    ui.spinner();
                }
            });
            if let Some(probe) = &self.probe {
                ui.add_space(4.0);
                for (tool, result) in probe {
                    match result {
                        Ok(v) => crate::icons::symbol_label(
                            ui,
                            Symbol::Check,
                            good(),
                            tr!("{name}: {value}", name = tool, value = v),
                            false,
                        ),
                        Err(e) => crate::icons::symbol_label(
                            ui,
                            Symbol::Cross,
                            bad(),
                            tr!("{name}: {value}", name = tool, value = e),
                            false,
                        ),
                    };
                }
            }
        });
    }

    /// Autofire rate.
    fn autofire_rate(&mut self, ui: &mut Ui) {
        use crate::joystick::{AUTOFIRE_RATES, DEFAULT_AUTOFIRE_RATE};
        section(
            ui,
            tr!("Autofire"),
            Some(tr!(
                "Rate of fire while the button is held. Autofire is enabled for each joystick \
                 in the Joystick panel."
            )),
        );
        indented(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    egui::Slider::new(&mut self.joy_rate, AUTOFIRE_RATES)
                        .suffix(tr!(" per second")),
                );
                if ui
                    .add_enabled(
                        self.joy_rate != DEFAULT_AUTOFIRE_RATE,
                        egui::Button::new(tr!("Restore the default rate")),
                    )
                    .clicked()
                {
                    self.joy_rate = DEFAULT_AUTOFIRE_RATE;
                }
            });
        });
    }

    /// Joystick keys: one button per action; a click waits for the next key
    /// (Escape cancels).
    /// Page Emulator ▸ Keyboard: positional mode and keys chosen by the user.
    fn keyboard_page(&mut self, ui: &mut Ui) {
        use crate::joystick::{key_label, reserved_key};
        use crate::keymap::c64_key_label;
        use c64_core::keyboard::C64Key;
        if let Some(target) = self.key_capture {
            let pressed = ui.input(|inp| {
                inp.events.iter().find_map(|e| match e {
                    egui::Event::Key {
                        key,
                        physical_key,
                        pressed: true,
                        ..
                    } => Some(physical_key.unwrap_or(*key)),
                    _ => None,
                })
            });
            match pressed {
                Some(Key::Escape) => self.key_capture = None,
                Some(key) if !reserved_key(key) && key != Key::PageUp => {
                    let c64 = target
                        .and_then(|old| self.keyboard.keys.remove(&old))
                        .unwrap_or(C64Key::RunStop);
                    self.keyboard.keys.insert(key, c64);
                    self.key_capture = None;
                }
                _ => {}
            }
            ui.input_mut(|inp| {
                inp.events
                    .retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_)))
            });
        }
        section(
            ui,
            tr!("Keys"),
            Some(tr!(
                "Correspondence between the PC keyboard and the keyboard of the emulated \
                 computer."
            )),
        );
        indented(ui, |ui| {
            ui.radio_value(
                &mut self.keyboard.positional,
                false,
                tr!("By character: each key types the character of the PC keyboard"),
            );
            hint(
                ui,
                tr!(
                    "Recommended for typing text. Compatible with all PC keyboard layouts \
                     (AZERTY, BEPO…)."
                ),
            );
            ui.radio_value(
                &mut self.keyboard.positional,
                true,
                tr!("By position: each key corresponds to the C64 key at the same place"),
            );
            hint(
                ui,
                tr!(
                    "Recommended for games. Positions are based on a US keyboard. Keys with a \
                     different legend:"
                ),
            );
            egui::Grid::new("settings-keyboard-places")
                .spacing([18.0, 2.0])
                .show(ui, |ui| {
                    let places = crate::keymap::POSITIONAL_DIFFERENCES;
                    for row in places.chunks(6) {
                        for &(pc, c64) in row {
                            ui.label(
                                RichText::new(format!(
                                    "{}  →  {}",
                                    key_label(pc),
                                    c64_key_label(c64)
                                ))
                                .monospace()
                                .weak(),
                            );
                        }
                        ui.end_row();
                    }
                });
        });
        section(
            ui,
            tr!("Custom keys"),
            Some(tr!(
                "These assignments apply in both modes and take priority over the default \
                 ones."
            )),
        );
        indented(ui, |ui| {
            let mut remove = None;
            let mut change = None;
            egui::Grid::new("settings-keyboard-keys")
                .num_columns(3)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    for (&pc, &c64) in &self.keyboard.keys {
                        let text = if self.key_capture == Some(Some(pc)) {
                            RichText::new(tr!("Press a key…")).color(ui.visuals().warn_fg_color)
                        } else {
                            RichText::new(key_label(pc)).monospace()
                        };
                        if ui
                            .add(egui::Button::new(text).min_size(vec2(160.0, 0.0)))
                            .on_hover_text(tr!("Click, then press the new key (Escape: cancel)"))
                            .clicked()
                        {
                            self.capturing = None;
                            self.key_capture = Some(Some(pc));
                        }
                        let mut chosen = c64;
                        egui::ComboBox::from_id_salt(("settings-keyboard-c64", pc.name()))
                            .selected_text(c64_key_label(c64))
                            .height(320.0)
                            .show_ui(ui, |ui| {
                                for k in C64Key::all() {
                                    ui.selectable_value(&mut chosen, k, c64_key_label(k));
                                }
                            });
                        if chosen != c64 {
                            change = Some((pc, chosen));
                        }
                        if ui
                            .button(tr!("Remove"))
                            .on_hover_text(tr!("Restore the default assignment of this key"))
                            .clicked()
                        {
                            remove = Some(pc);
                        }
                        ui.end_row();
                    }
                });
            if let Some((pc, k)) = change {
                self.keyboard.keys.insert(pc, k);
            }
            if let Some(pc) = remove {
                self.keyboard.keys.remove(&pc);
            }
            ui.add_space(6.0);
            let text = if self.key_capture == Some(None) {
                RichText::new(tr!("Press a key…")).color(ui.visuals().warn_fg_color)
            } else {
                RichText::new(tr!("Add a key…"))
            };
            if ui
                .button(text)
                .on_hover_text(tr!(
                    "Press the PC key, then choose the C64 key. Escape, Page Up and F10 to \
                     F12 cannot be assigned."
                ))
                .clicked()
            {
                self.capturing = None;
                self.key_capture = Some(None);
            }
        });
    }

    fn joystick_keys(&mut self, ui: &mut Ui) {
        use crate::joystick::{ACTIONS, DEFAULT_KEYS, key_label, key_problems, reserved_key};
        if let Some(i) = self.capturing {
            let pressed = ui.input(|inp| {
                inp.events.iter().find_map(|e| match e {
                    egui::Event::Key {
                        key, pressed: true, ..
                    } => Some(*key),
                    _ => None,
                })
            });
            match pressed {
                Some(Key::Escape) => self.capturing = None,
                Some(key) if !reserved_key(key) => {
                    self.joy_keys[i] = key;
                    self.capturing = None;
                }
                _ => {}
            }
            // The key must not act elsewhere in the window.
            ui.input_mut(|inp| {
                inp.events
                    .retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_)))
            });
        }
        section(
            ui,
            tr!("Keys"),
            Some(tr!(
                "PC keys used as a joystick when the C64 screen is active. They are then \
                 unavailable for typing on the C64."
            )),
        );
        indented(ui, |ui| {
            egui::Grid::new("settings-joystick")
                .num_columns(2)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    for (i, (_, name)) in ACTIONS.iter().enumerate() {
                        ui.label(tr!("{label}:", label = c64_i18n::translate(name)));
                        let text = if self.capturing == Some(i) {
                            RichText::new(tr!("Press a key…")).color(ui.visuals().warn_fg_color)
                        } else {
                            RichText::new(key_label(self.joy_keys[i])).monospace()
                        };
                        if ui
                            .add(egui::Button::new(text).min_size(vec2(180.0, 0.0)))
                            .on_hover_text(tr!("Click, then press the new key (Escape: cancel)"))
                            .clicked()
                        {
                            self.pad_capture = None;
                            self.capturing = Some(i);
                        }
                        ui.end_row();
                    }
                });
            ui.add_space(8.0);
            if ui
                .add_enabled(
                    self.joy_keys != DEFAULT_KEYS,
                    egui::Button::new(tr!("Restore the default keys")),
                )
                .on_hover_text(tr!("Arrows and {key}", key = key_label(DEFAULT_KEYS[4])))
                .clicked()
            {
                self.joy_keys = DEFAULT_KEYS;
                self.capturing = None;
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new(tr!(
                    "The second button is enabled for each joystick in the Joystick panel."
                ))
                .small()
                .weak(),
            );
            for problem in key_problems(&self.joy_keys) {
                crate::icons::symbol_label(ui, Symbol::Cross, bad(), problem, false);
            }
        });
    }

    /// Controls of the PC gamepads: several per action. A click waits for the
    /// next control pressed on a gamepad (Escape cancels).
    fn gamepad_controls(&mut self, ui: &mut Ui, gamepads: &Gamepads) {
        use crate::joystick::ACTIONS;
        if let Some(capture) = &mut self.pad_capture {
            let (action, add) = (capture.action, capture.add);
            if let Some(input) = capture.update(&gamepads.held()) {
                self.joy_pad.bind(action, input, add);
                self.pad_capture = None;
            } else if gamepads.pads().is_empty() || ui.input(|i| i.key_pressed(Key::Escape)) {
                self.pad_capture = None;
            } else {
                // The gamepads are read once per frame.
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(20));
            }
        }
        section(
            ui,
            tr!("PC gamepad"),
            Some(tr!(
                "Controls of the PC gamepads (USB, Bluetooth…), common to all gamepads. The \
                 port is chosen in the Joystick panel."
            )),
        );
        indented(ui, |ui| {
            let connected = !gamepads.pads().is_empty();
            if let Some(e) = gamepads.error() {
                ui.colored_label(bad(), e);
            } else if !connected {
                // A gamepad plugged in now shows up without any click.
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(500));
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    tr!("No gamepad detected. Connect a gamepad to change its controls."),
                );
            }
            for pad in gamepads.pads() {
                let image = crate::icons::symbol(ui, Symbol::Gamepad);
                ui.add(egui::WidgetAtom::new((image, pad.name.as_str())));
            }
            ui.add_space(4.0);
            egui::Grid::new("settings-gamepad")
                .num_columns(3)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    for (i, (_, name)) in ACTIONS.iter().enumerate() {
                        ui.label(tr!("{label}:", label = c64_i18n::translate(name)));
                        ui.horizontal(|ui| {
                            for (add, text, hint) in [
                                (
                                    false,
                                    tr!("Change"),
                                    tr!("Replace the controls: click, then press a control of \
                                         the gamepad (Escape: cancel)"),
                                ),
                                (
                                    true,
                                    tr!("Add"),
                                    tr!("Add a control: click, then press a control of the \
                                         gamepad (Escape: cancel)"),
                                ),
                            ] {
                                if ui
                                    .add_enabled(connected, egui::Button::new(text))
                                    .on_hover_text(hint)
                                    .clicked()
                                {
                                    self.capturing = None;
                                    self.pad_capture =
                                        Some(PadCapture::new(i, add, gamepads.held()));
                                }
                            }
                        });
                        let waiting = self.pad_capture.as_ref().is_some_and(|c| c.action == i);
                        let text = if waiting {
                            RichText::new(tr!("Press a control of the gamepad…"))
                                .color(ui.visuals().warn_fg_color)
                        } else if self.joy_pad.0[i].is_empty() {
                            RichText::new(tr!("no control")).weak()
                        } else {
                            let labels: Vec<String> =
                                self.joy_pad.0[i].iter().map(|c| c.label()).collect();
                            RichText::new(labels.join(", "))
                        };
                        ui.scope(|ui| {
                            ui.set_max_width(360.0);
                            ui.add(egui::Label::new(text).wrap());
                        });
                        ui.end_row();
                    }
                });
            ui.add_space(8.0);
            if ui
                .add_enabled(
                    self.joy_pad != PadMapping::default(),
                    egui::Button::new(tr!("Restore the default controls")),
                )
                .on_hover_text(tr!(
                    "D-pad and left stick, fire on the buttons and triggers"
                ))
                .clicked()
            {
                self.joy_pad = PadMapping::default();
                self.pad_capture = None;
            }
        });
    }

    // ----- Buttons ---------------------------------------------------------

    fn buttons(&mut self, ui: &mut Ui, actions: &mut Actions) {
        let changed = self.changed();
        ui.horizontal(|ui| {
            // On the left: the error if any.
            if let Some(e) = &self.error {
                ui.colored_label(bad(), e);
            } else if self.roms_changed() {
                ui.weak(tr!("The machine will restart."));
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let size = vec2(84.0, 26.0);
                if ui
                    .add_enabled(changed, egui::Button::new(tr!("Apply")).min_size(size))
                    .clicked()
                {
                    actions.apply = true;
                }
                if ui
                    .add(egui::Button::new(tr!("Cancel")).min_size(size))
                    .clicked()
                {
                    actions.cancel = true;
                }
                let visuals = ui.visuals();
                let ok =
                    egui::Button::new(RichText::new("OK").color(visuals.selection.stroke.color))
                        .fill(visuals.selection.bg_fill)
                        .min_size(size);
                if ui.add(ok).clicked() {
                    actions.ok = true;
                }
            });
        });
    }
}

/// Section title followed by a line up to the width of the page, then its
/// description in gray.
pub(crate) fn section(ui: &mut Ui, title: &str, description: Option<&str>) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).strong());
        let left = ui.cursor().left() + 6.0;
        let right = ui.min_rect().left() + PAGE_WIDTH.min(ui.max_rect().width());
        if right > left {
            let y = ui.min_rect().center().y;
            ui.painter().hline(
                left..=right,
                y,
                Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color),
            );
        }
    });
    if let Some(d) = description {
        hint(ui, d);
    }
    ui.add_space(6.0);
}

/// Help text in gray.
pub(crate) fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(ui.visuals().weak_text_color()));
}

/// Content of a section, indented under its title.
pub(crate) fn indented(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.horizontal_top(|ui| {
        ui.add_space(20.0);
        ui.vertical(add);
    });
    ui.add_space(12.0);
}

/// Choice of a font (`default`: name of the built-in one; `monospace`: only
/// the fixed-width ones are listed) and of its size.
fn font_rows(
    ui: &mut Ui,
    id: &str,
    font: &mut TextFont,
    default: &str,
    monospace: bool,
    filter: &mut String,
) {
    let default = tr!("Default ({font})", font = default);
    let families = crate::fonts::families(ui.ctx());
    indented(ui, |ui| {
        egui::Grid::new(id)
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label(tr!("Font:"));
                let list = egui::ComboBox::from_id_salt((id, "family"))
                    .selected_text(font.family.as_deref().unwrap_or(&default))
                    .width(260.0)
                    .height(320.0)
                    // A click in the filter must not close the list.
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show_ui(ui, |ui| {
                        font_list(ui, font, &default, families, monospace, filter);
                    });
                if list.response.clicked() {
                    filter.clear();
                }
                ui.end_row();
                ui.label(tr!("Size:"));
                ui.add(
                    egui::DragValue::new(&mut font.size)
                        .range(crate::fonts::MIN_SIZE..=crate::fonts::MAX_SIZE)
                        .speed(0.1),
                );
                ui.end_row();
            });
        if let (Some(name), Some(families)) = (&font.family, families)
            && !families.iter().any(|f| f.name.eq_ignore_ascii_case(name))
        {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                tr!("This font is not installed. The default font is used."),
            );
        }
    });
}

/// Content of the list of fonts: a filter, then the names it leaves.
fn font_list(
    ui: &mut Ui,
    font: &mut TextFont,
    default: &str,
    families: Option<&[crate::fonts::Family]>,
    monospace: bool,
    filter: &mut String,
) {
    ui.add(
        egui::TextEdit::singleline(filter)
            .hint_text(tr!("Search"))
            .desired_width(f32::INFINITY),
    );
    let query = filter.trim().to_lowercase();
    let mut chosen = false;
    if query.is_empty() {
        chosen |= ui
            .selectable_value(&mut font.family, None, default)
            .clicked();
    }
    match families {
        None => {
            ui.weak(tr!("Loading the fonts…"));
        }
        Some(families) => {
            for f in families
                .iter()
                .filter(|f| f.monospace || !monospace)
                .filter(|f| f.name.to_lowercase().contains(&query))
            {
                chosen |= ui
                    .selectable_value(&mut font.family, Some(f.name.clone()), &f.name)
                    .clicked();
            }
        }
    }
    if chosen {
        ui.close();
    }
}

/// File or folder picker, opened where the value points.
fn pick(kind: PathKind, label: &str, current: &str) -> Option<String> {
    let mut dialog = crate::centering::file_dialog().set_title(label);
    let current = Path::new(current.trim());
    if let Some(dir) = if current.is_dir() {
        Some(current)
    } else {
        current.parent().filter(|p| p.is_dir())
    } {
        dialog = dialog.set_directory(dir);
    }
    let path = match kind {
        PathKind::Dir => dialog.pick_folder(),
        PathKind::File(exts) if !exts.is_empty() => dialog.add_filter(label, exts).pick_file(),
        _ => dialog.pick_file(),
    }?;
    Some(path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_show_their_group_of_fields() {
        let section = |page: Page| config::GROUPS[page.group().unwrap()].1[0].section;
        assert_eq!(section(Page::Roms), "roms");
        assert_eq!(section(Page::Assembler), "kickass");
        assert_eq!(section(Page::ViceTests), "tests");
        assert_eq!(
            config::GROUPS[Page::TedRoms.group().unwrap()].1[0].key,
            "plus4_kernal"
        );
    }
}
