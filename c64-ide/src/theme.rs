//! Look of the IDE.
//!
//! The interface has no themes: a dark or light palette and an accent
//! colour ([`Look`], `[ide] appearance` and `[ide] accent` in `c64.toml`).
//! The accent marks what is active: hovered or open menu items, the current
//! tab, profile and panel, selected buttons, the text selection.
//!
//! The code editor has colour themes. A theme is a list of colors in the
//! order of [`EDITOR_SLOTS`]. The built-in themes are described here; the
//! user's themes are TOML files in `~/.config/kernal-studio/themes/editor/`:
//!
//! ```toml
//! name = "My theme"
//! background = "#2e3440"
//! # …one key per slot, as "#rrggbb"
//! ```
//!
//! The current editor theme is written the same way in `c64.toml`, section
//! `[editor_theme]`: the colors, not the name, are what counts.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use c64_i18n::{Lang, tr, tr_noop};
use egui::{Color32, Visuals};

use crate::highlight::TokenKind;

// ----- Interface look ---------------------------------------------------------

/// Brightness of the interface.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum Mode {
    #[default]
    Dark,
    Light,
}

impl Mode {
    pub const ALL: [Mode; 2] = [Mode::Dark, Mode::Light];

    /// Value of `[ide] appearance` in `c64.toml`.
    pub fn key(self) -> &'static str {
        match self {
            Mode::Dark => "dark",
            Mode::Light => "light",
        }
    }

    pub fn from_key(key: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.key() == key.trim())
    }

    pub fn label(self) -> &'static str {
        match self {
            Mode::Dark => tr!("Dark"),
            Mode::Light => tr!("Light"),
        }
    }
}

/// Look of the interface: palette, accent colour, title bar.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct Look {
    pub mode: Mode,
    pub accent: Color32,
    /// Title bar drawn by the IDE on the line of the menus (decision 0042),
    /// instead of the one of the system.
    pub integrated_title_bar: bool,
    /// Menus inside the hamburger of that title bar, instead of plain in the bar.
    pub hamburger_menu: bool,
}

impl Default for Look {
    fn default() -> Self {
        Look {
            mode: Mode::Dark,
            accent: rgb(DEFAULT_ACCENT),
            integrated_title_bar: crate::title_bar::AVAILABLE,
            hamburger_menu: false,
        }
    }
}

/// Accent of the first launch: the first of [`ACCENTS`].
pub const DEFAULT_ACCENT: u32 = ACCENTS[0].1;

/// Ready-made accent colours offered in the Settings (name, colour); any
/// other colour can be picked too. Blue, green, yellow, orange and red are the
/// colours of the logo; indigo is its background, brighter to stand out on the
/// dark palette (decision 0043).
pub const ACCENTS: &[(&str, u32)] = &[
    (tr_noop!("Indigo"), 0x5a52e8),
    (tr_noop!("Blue"), 0x7db8ff),
    (tr_noop!("Teal"), 0x12a5a0),
    (tr_noop!("Green"), 0x4cc552),
    (tr_noop!("Yellow"), 0xf4dc3c),
    (tr_noop!("Orange"), 0xf58a2c),
    (tr_noop!("Red"), 0xe8413c),
    (tr_noop!("Pink"), 0xe83c94),
    (tr_noop!("Purple"), 0x9448ec),
    (tr_noop!("Graphite"), 0x6e7580),
];

/// Fixed colours of the interface palettes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum UiColor {
    Window,
    Panel,
    Input,
    Faint,
    Text,
    WeakText,
    Link,
    Widget,
    WidgetHover,
    WidgetActive,
    Border,
    Success,
    Warning,
    Error,
    MainFile,
}

/// Palettes in the order of [`UiColor`]: the indigo of the logo, almost black
/// (little saturated: large areas looked too blue) or very pale, and its other colours for the links and the messages.
const DARK: [u32; 15] = [
    0x13121c, 0x13121c, 0x0b0a11, 0x1b1a27, 0xd8d7e4, 0x918fa8, 0x7db8ff, 0x2a2839, 0x353348,
    0x232130, 0x312f42, 0x4cd552, 0xff9838, 0xff6a62, 0xf4dc3c,
];
const LIGHT: [u32; 15] = [
    0xf7f6fe, 0xf7f6fe, 0xffffff, 0xebe9fb, 0x28244f, 0x68649a, 0x1f5fe0, 0xe2dffa, 0xd5d0f7,
    0xb9b2f0, 0xbbb6e0, 0x127a28, 0xb84a00, 0xd0201a, 0x7d6000,
];

impl Look {
    fn color(&self, c: UiColor) -> Color32 {
        let palette = match self.mode {
            Mode::Dark => &DARK,
            Mode::Light => &LIGHT,
        };
        rgb(palette[c as usize])
    }

    /// Text drawn on the accent: white if it is easy to read, else black or
    /// white, whichever has the best contrast.
    pub fn on_accent(&self) -> Color32 {
        let white = contrast(self.accent, Color32::WHITE);
        if white >= READABLE || white >= contrast(self.accent, Color32::BLACK) {
            Color32::WHITE
        } else {
            Color32::BLACK
        }
    }
}

// ----- Editor themes --------------------------------------------------------

/// A color slot of the editor: TOML key, label, group shown in the Settings. `label` and
/// `group` are marked with `tr_noop!`: translate them where they are shown.
pub struct Slot {
    pub key: &'static str,
    pub label: &'static str,
    pub group: &'static str,
}

const fn slot(key: &'static str, label: &'static str, group: &'static str) -> Slot {
    Slot { key, label, group }
}

/// Colors of the editor, in the order of [`EDITOR_SLOTS`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EditorColor {
    Background,
    LineNumbers,
    Selection,
    Cursor,
    Text,
    Comment,
    Mnemonic,
    IllegalMnemonic,
    Directive,
    Preprocessor,
    Number,
    String,
    Label,
    MultiLabel,
    Keyword,
    Constant,
    Function,
    Operator,
    BasicLineNumber,
}

pub const EDITOR_SLOTS: &[Slot] = &[
    slot("background", tr_noop!("Background"), tr_noop!("Text area")),
    slot(
        "line_numbers",
        tr_noop!("Line numbers"),
        tr_noop!("Text area"),
    ),
    slot("selection", tr_noop!("Selection"), tr_noop!("Text area")),
    slot("cursor", tr_noop!("Cursor"), tr_noop!("Text area")),
    slot("text", tr_noop!("Text"), tr_noop!("Syntax")),
    slot("comment", tr_noop!("Comments"), tr_noop!("Syntax")),
    slot(
        "mnemonic",
        tr_noop!("6510 instructions"),
        tr_noop!("Syntax"),
    ),
    slot(
        "illegal_mnemonic",
        tr_noop!("Illegal instructions"),
        tr_noop!("Syntax"),
    ),
    slot(
        "directive",
        tr_noop!("Directives (.byte, .macro…)"),
        tr_noop!("Syntax"),
    ),
    slot(
        "preprocessor",
        tr_noop!("Preprocessor (#import…)"),
        tr_noop!("Syntax"),
    ),
    slot("number", tr_noop!("Numbers"), tr_noop!("Syntax")),
    slot("string", tr_noop!("Strings"), tr_noop!("Syntax")),
    slot("label", tr_noop!("Labels"), tr_noop!("Syntax")),
    slot(
        "multi_label",
        tr_noop!("Multi-labels (!loop)"),
        tr_noop!("Syntax"),
    ),
    slot("keyword", tr_noop!("Keywords"), tr_noop!("Syntax")),
    slot("constant", tr_noop!("Constants"), tr_noop!("Syntax")),
    slot("function", tr_noop!("Functions"), tr_noop!("Syntax")),
    slot("operator", tr_noop!("Operators"), tr_noop!("Syntax")),
    slot(
        "basic_line_number",
        tr_noop!("BASIC line numbers"),
        tr_noop!("Syntax"),
    ),
];

/// Section of `c64.toml` that keeps the current editor theme.
pub const SECTION: &str = "editor_theme";

/// Built-in editor themes.
pub fn builtins() -> Vec<Theme> {
    EDITOR_BUILTINS
        .iter()
        .map(|(name, colors)| Theme {
            name: (*name).to_owned(),
            colors: colors.iter().map(|&c| rgb(c)).collect(),
        })
        .collect()
}

/// Editor theme of the first launch: the dark theme.
pub fn default_theme() -> Theme {
    builtins().remove(0)
}

/// Built-in theme name (in English, as stored) that `name` stands for, in
/// any interface language: the names saved before the interface was
/// translated were French.
pub fn builtin_name(name: &str) -> Option<&'static str> {
    EDITOR_BUILTINS.iter().map(|(n, _)| *n).find(|n| {
        Lang::ALL
            .into_iter()
            .any(|lang| same_name(c64_i18n::translate_to(lang, n), name))
    })
}

pub fn is_builtin_name(name: &str) -> bool {
    builtin_name(name).is_some()
}

/// An editor theme: its name and one color per slot.
#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub struct Theme {
    pub name: String,
    pub colors: Vec<Color32>,
}

impl Theme {
    /// Name shown in the interface: built-in names are translated.
    pub fn display_name(&self) -> &str {
        match builtin_name(&self.name) {
            Some(n) => c64_i18n::translate(n),
            None => &self.name,
        }
    }

    pub fn editor(&self, c: EditorColor) -> Color32 {
        self.colors[c as usize]
    }

    /// Color of a syntax highlighting segment.
    pub fn token(&self, kind: TokenKind) -> Color32 {
        self.editor(match kind {
            TokenKind::Text => EditorColor::Text,
            TokenKind::Comment => EditorColor::Comment,
            TokenKind::Mnemonic => EditorColor::Mnemonic,
            TokenKind::IllegalMnemonic => EditorColor::IllegalMnemonic,
            TokenKind::Directive => EditorColor::Directive,
            TokenKind::Preprocessor => EditorColor::Preprocessor,
            TokenKind::Number => EditorColor::Number,
            TokenKind::String => EditorColor::String,
            TokenKind::Label => EditorColor::Label,
            TokenKind::MultiLabel => EditorColor::MultiLabel,
            TokenKind::Keyword => EditorColor::Keyword,
            TokenKind::Constant => EditorColor::Constant,
            TokenKind::Function => EditorColor::Function,
            TokenKind::Operator => EditorColor::Operator,
            TokenKind::LineNumber => EditorColor::BasicLineNumber,
        })
    }

    /// Same colors as `other` (the name does not count).
    pub fn same_colors(&self, other: &Theme) -> bool {
        self.colors == other.colors
    }

    /// Reads a theme from a TOML table (theme file or section of
    /// `c64.toml`). A missing or unreadable color takes the one of
    /// `fallback`. A built-in name, in any language, becomes the stored
    /// English name.
    pub fn from_table(table: &toml::Table, fallback: &Theme) -> Theme {
        let colors = EDITOR_SLOTS
            .iter()
            .zip(&fallback.colors)
            .map(|(s, &d)| {
                table
                    .get(s.key)
                    .and_then(toml::Value::as_str)
                    .and_then(parse_hex)
                    .unwrap_or(d)
            })
            .collect();
        let name = table
            .get("name")
            .and_then(toml::Value::as_str)
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .unwrap_or(&fallback.name);
        let name = builtin_name(name).unwrap_or(name).to_owned();
        Theme { name, colors }
    }

    /// Writes the name and the colors in a `toml_edit` table (the other keys
    /// are kept).
    pub fn write_into(&self, table: &mut dyn toml_edit::TableLike) {
        table.insert("name", toml_edit::value(self.name.clone()));
        for (s, &c) in EDITOR_SLOTS.iter().zip(&self.colors) {
            table.insert(s.key, toml_edit::value(to_hex(c)));
        }
    }

    /// Content of a theme file.
    pub fn to_toml(&self) -> String {
        let mut doc = toml_edit::DocumentMut::new();
        self.write_into(doc.as_table_mut());
        format!("# Kernal Studio editor theme (colors as #rrggbb).\n{doc}")
    }
}

/// Two identical theme names, ignoring case and surrounding spaces.
pub fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// `#rrggbb` (or `#rrggbbaa` for a transparent color).
pub fn to_hex(c: Color32) -> String {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    if a == 255 {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
    }
}

/// Reads `#rrggbb`, `rrggbb` or `#rrggbbaa`.
pub fn parse_hex(s: &str) -> Option<Color32> {
    let s = s.trim();
    let s = s.strip_prefix('#').unwrap_or(s);
    if !s.is_ascii() || !(s.len() == 6 || s.len() == 8) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    let (r, g, b) = (byte(0)?, byte(2)?, byte(4)?);
    let a = if s.len() == 8 { byte(6)? } else { 255 };
    Some(Color32::from_rgba_unmultiplied(r, g, b, a))
}

const fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// Smallest contrast of a text that is easy to read (WCAG AA).
const READABLE: f32 = 4.5;

/// Relative luminance (WCAG; 0 black, 1 white).
fn luminance(c: Color32) -> f32 {
    let c = egui::Rgba::from(c);
    0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b()
}

/// Contrast ratio of two opaque colours (WCAG; 1 to 21).
fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The accent as a colour of text on the background of the panels: moved
/// towards the text colour until it can be read.
pub fn accent_text(v: &Visuals) -> Color32 {
    let (accent, text) = (v.selection.bg_fill, v.text_color());
    (0..10)
        .map(|i| accent.lerp_to_gamma(text, i as f32 / 10.0))
        .find(|&c| contrast(c, v.panel_fill) >= READABLE)
        .unwrap_or(text)
}

// ----- Interface ------------------------------------------------------------

/// Is the light palette in use? Set by [`apply_ui`], for the colours that are
/// not in egui's visuals or are needed without a `Ui`.
static LIGHT_MODE: AtomicBool = AtomicBool::new(false);

fn current(c: UiColor) -> Color32 {
    let light = LIGHT_MODE.load(Ordering::Relaxed);
    rgb(if light { LIGHT } else { DARK }[c as usize])
}

/// "Success" color of the interface (egui has none).
pub fn success_color() -> Color32 {
    current(UiColor::Success)
}

pub fn warning_color() -> Color32 {
    current(UiColor::Warning)
}

pub fn error_color() -> Color32 {
    current(UiColor::Error)
}

/// Name of the main file in the Files panel.
pub fn main_file_color() -> Color32 {
    current(UiColor::MainFile)
}

/// egui visuals of a look. The dark or light egui visuals are the base
/// (shadows); the accent fills the selection and what is active.
pub fn visuals(look: &Look) -> Visuals {
    use UiColor as U;
    let c = |k| look.color(k);
    let dark = look.mode == Mode::Dark;
    let mut v = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    v.dark_mode = dark;
    v.window_fill = c(U::Window);
    v.window_stroke.color = c(U::Border);
    v.panel_fill = c(U::Panel);
    v.extreme_bg_color = c(U::Input);
    v.text_edit_bg_color = Some(c(U::Input));
    v.code.bg_color = c(U::Input);
    v.faint_bg_color = c(U::Faint);
    v.override_text_color = None;
    v.weak_text_color = Some(c(U::WeakText));
    v.hyperlink_color = c(U::Link);
    v.warn_fg_color = c(U::Warning);
    v.error_fg_color = c(U::Error);
    v.selection.bg_fill = look.accent;
    v.selection.stroke.color = look.on_accent();
    v.text_cursor.stroke.color = c(U::Text);

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = c(U::Window);
    w.noninteractive.weak_bg_fill = c(U::Window);
    w.noninteractive.bg_stroke.color = c(U::Border);
    w.noninteractive.fg_stroke.color = c(U::Text);
    w.inactive.bg_fill = c(U::Widget);
    w.inactive.weak_bg_fill = c(U::Widget);
    w.inactive.fg_stroke.color = c(U::Text);
    w.hovered.bg_fill = c(U::WidgetHover);
    w.hovered.weak_bg_fill = c(U::WidgetHover);
    w.hovered.bg_stroke.color = c(U::Border);
    w.hovered.fg_stroke.color = c(U::Text);
    w.active.bg_fill = c(U::WidgetActive);
    w.active.weak_bg_fill = c(U::WidgetActive);
    w.active.bg_stroke.color = look.accent;
    w.active.fg_stroke.color = c(U::Text);
    w.open.bg_fill = c(U::Window);
    w.open.weak_bg_fill = c(U::Widget);
    w.open.bg_stroke.color = c(U::Border);
    w.open.fg_stroke.color = c(U::Text);
    v
}

/// Applies a look to the whole application, whatever the light or dark
/// theme of the system.
pub fn apply_ui(ctx: &egui::Context, look: &Look) {
    let v = visuals(look);
    ctx.set_visuals_of(egui::Theme::Dark, v.clone());
    ctx.set_visuals_of(egui::Theme::Light, v);
    ctx.all_styles_mut(spacing);
    LIGHT_MODE.store(look.mode == Mode::Light, Ordering::Relaxed);
}

// ----- Spacing and menus ------------------------------------------------------

/// Smallest width of a drop-down menu, so that labels and shortcuts do not
/// touch.
pub const MENU_MIN_WIDTH: f32 = 230.0;

/// Left and right padding of a menu item: room for a tick on the left.
pub const MENU_GUTTER: f32 = 22.0;

/// Gap between a menu and the submenu it opens.
const SUBMENU_GAP: f32 = 4.0;

/// Spacing of the whole interface: roomier than egui's defaults, since an
/// IDE window has plenty of space.
pub fn spacing(style: &mut egui::Style) {
    let s = &mut style.spacing;
    s.item_spacing = egui::vec2(8.0, 6.0);
    s.button_padding = egui::vec2(8.0, 4.0);
    s.interact_size.y = 24.0;
    s.window_margin = egui::Margin::same(12);
    s.menu_margin = egui::Margin::same(6);
    s.indent = 20.0;
    s.icon_spacing = 6.0;
    // Room for the long lists of the documentation (400 by default).
    s.default_area_size.y = 640.0;
    let w = &mut style.visuals.widgets;
    for v in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        v.corner_radius = egui::CornerRadius::ZERO;
    }
    style.visuals.window_corner_radius = egui::CornerRadius::ZERO;
    style.visuals.menu_corner_radius = egui::CornerRadius::ZERO;
}

/// Style of the items of a drop-down or context menu: tall rows, no frame
/// until hovered, then filled with the selection colour from edge to edge.
pub fn menu_style(style: &mut egui::Style) {
    style.spacing.button_padding = egui::vec2(MENU_GUTTER, 5.0);
    style.spacing.item_spacing.y = 1.0;
    menu_colors(style);
}

/// Style of the titles of the menu bar (File, Edit…): the open one is
/// filled with the selection colour like a hovered item.
pub fn menu_bar_style(style: &mut egui::Style) {
    style.spacing.button_padding = egui::vec2(10.0, 4.0);
    style.spacing.item_spacing.x = 2.0;
    menu_colors(style);
}

fn menu_colors(style: &mut egui::Style) {
    let selection = style.visuals.selection;
    let w = &mut style.visuals.widgets;
    for v in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        v.bg_stroke = egui::Stroke::NONE;
        v.corner_radius = egui::CornerRadius::ZERO;
        v.expansion = 0.0;
    }
    w.inactive.weak_bg_fill = Color32::TRANSPARENT;
    for v in [&mut w.hovered, &mut w.active, &mut w.open] {
        v.weak_bg_fill = selection.bg_fill;
        v.bg_fill = selection.bg_fill;
        v.fg_stroke.color = selection.stroke.color;
    }
}

/// Shortcut text of the next menu item added to `ui`, for
/// `Button::shortcut_text`. egui paints it in the weak text colour, which
/// cannot be read on the accent fill of a hovered item: while the item is
/// hovered (seen from the previous frame, like egui's own widget states) the
/// text takes the colour of the item's label instead.
pub fn shortcut(ui: &egui::Ui, text: String) -> egui::RichText {
    let hovered = ui
        .ctx()
        .read_response(ui.next_auto_id())
        .is_some_and(|r| r.enabled() && (r.hovered() || r.highlighted() || r.has_focus()));
    let visuals = ui.visuals();
    let color = if hovered {
        visuals.selection.stroke.color
    } else {
        visuals.weak_text_color()
    };
    egui::RichText::new(text).color(color)
}

/// Configuration of every menu of the IDE (menu bar and context menus).
pub fn menu_config() -> egui::containers::menu::MenuConfig {
    egui::containers::menu::MenuConfig::new()
        .style(menu_style)
        .submenu_gap(SUBMENU_GAP)
}

/// A drop-down menu: a title in the menu bar, or a submenu inside a menu.
/// The title of an open menu of the bar is highlighted.
pub fn menu_button<R>(
    ui: &mut egui::Ui,
    title: &str,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::Response {
    let body = |ui: &mut egui::Ui| {
        ui.set_min_width(MENU_MIN_WIDTH);
        add(ui)
    };
    if egui::containers::menu::is_in_menu(ui) {
        return ui.menu_button(title, body).response;
    }
    let id = ui.scope_id().with(("menu-open", title));
    let open = ui.data(|d| d.get_temp::<bool>(id).unwrap_or(false));
    let button = egui::Button::new(title).selected(open);
    let (response, inner) = egui::containers::menu::MenuButton::from_button(button)
        .config(menu_config())
        .ui(ui, body);
    ui.data_mut(|d| d.insert_temp(id, inner.is_some()));
    response
}

/// Mark painted in the left margin of a menu item.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    /// Ticked option (replaces a checkbox inside a menu).
    Check,
    /// Chosen value among several (replaces a radio button inside a menu).
    Dot,
}

/// Paints `mark` in the left margin of the menu item `r` when `on`: the
/// label stays aligned with the other items of the menu.
pub fn tick(ui: &egui::Ui, r: &egui::Response, mark: Mark, on: bool) {
    if !on {
        return;
    }
    let size = MENU_GUTTER * 0.45;
    let rect = egui::Rect::from_center_size(
        egui::pos2(r.rect.left() + MENU_GUTTER * 0.5, r.rect.center().y),
        egui::Vec2::splat(size),
    );
    let mut color = ui.style().interact(r).text_color();
    if !r.enabled() {
        color = color.gamma_multiply(0.5);
    }
    match mark {
        Mark::Check => {
            let p = |x: f32, y: f32| {
                egui::pos2(
                    rect.left() + x * rect.width(),
                    rect.top() + y * rect.height(),
                )
            };
            ui.painter().add(egui::Shape::line(
                vec![p(0.05, 0.55), p(0.38, 0.88), p(0.95, 0.12)],
                egui::Stroke::new(1.6, color),
            ));
        }
        Mark::Dot => {
            ui.painter()
                .circle_filled(rect.center(), rect.width() * 0.3, color);
        }
    }
}

/// Title of a group of items, or a note, inside a menu, aligned with the
/// labels of the items.
pub fn menu_heading(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) {
    let pad = ui.spacing().button_padding;
    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(pad.x as i8, (pad.y / 2.0) as i8))
        .show(ui, |ui| ui.label(text));
}

/// Context menu of a widget, styled like the other menus.
pub fn context_menu(response: &egui::Response, add: impl FnOnce(&mut egui::Ui)) {
    popup_menu(egui::Popup::context_menu(response), add);
}

/// Menu opened by a click on a button that is not a title (an icon), styled
/// like the other menus.
pub fn drop_down(response: &egui::Response, add: impl FnOnce(&mut egui::Ui)) {
    popup_menu(egui::Popup::menu(response), add);
}

fn popup_menu(popup: egui::Popup, add: impl FnOnce(&mut egui::Ui)) {
    popup
        .style(menu_style)
        .info(egui::UiStackInfo::new(egui::UiKind::Menu).with_tag_value(
            egui::containers::menu::MenuConfig::MENU_CONFIG_TAG,
            menu_config(),
        ))
        .show(|ui| {
            ui.set_min_width(MENU_MIN_WIDTH * 0.8);
            add(ui)
        });
}

// ----- Files ----------------------------------------------------------------

/// Folder of the user's editor themes.
pub fn user_dir(themes_dir: &Path) -> PathBuf {
    themes_dir.join("editor")
}

/// File name of a theme: letters, digits, `-` and `_` are kept, the rest is
/// replaced by `_`.
pub fn file_name(name: &str) -> String {
    let stem: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{stem}.toml")
}

/// Themes of the user, sorted by name, and the unreadable files.
pub fn load_user(themes_dir: &Path) -> (Vec<(Theme, PathBuf)>, Vec<String>) {
    let mut themes = Vec::new();
    let mut errors = Vec::new();
    let Ok(entries) = std::fs::read_dir(user_dir(themes_dir)) else {
        return (themes, errors);
    };
    let fallback = default_theme();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        let table = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| t.parse::<toml::Table>().map_err(|e| e.to_string()));
        match table {
            Ok(table) => {
                let mut theme = Theme::from_table(&table, &fallback);
                if !table.contains_key("name") {
                    theme.name = path
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                }
                themes.push((theme, path));
            }
            Err(e) => errors.push(tr!("{name}: {value}", name = path.display(), value = e)),
        }
    }
    themes.sort_by_key(|(t, _)| t.name.to_lowercase());
    (themes, errors)
}

/// Saves a theme of the user; returns the written file.
pub fn save_user(themes_dir: &Path, theme: &Theme) -> Result<PathBuf, String> {
    let name = theme.name.trim();
    if name.is_empty() {
        return Err(tr!("Enter a name for the theme.").into());
    }
    if is_builtin_name(name) {
        return Err(tr!(
            "\"{name}\" is a built-in theme: choose another name.",
            name = name
        ));
    }
    let dir = user_dir(themes_dir);
    std::fs::create_dir_all(&dir).map_err(|e| {
        tr!(
            "Cannot create {path}: {error}",
            path = dir.display(),
            error = e
        )
    })?;
    // A theme of the same name (other file) is replaced.
    let (existing, _) = load_user(themes_dir);
    let path = existing
        .into_iter()
        .find(|(t, _)| same_name(&t.name, name))
        .map_or_else(|| dir.join(file_name(name)), |(_, p)| p);
    let theme = Theme {
        name: name.to_owned(),
        ..theme.clone()
    };
    crate::safe_write::write_atomic(&path, theme.to_toml().as_bytes()).map_err(|e| {
        tr!(
            "Cannot write {path}: {error}",
            path = path.display(),
            error = e
        )
    })?;
    Ok(path)
}

/// Adds a theme file (same format as the saved themes) to the themes of the
/// user and returns the theme. A theme already there with the same colors is
/// not added twice; a name already taken gets a number, so that an import
/// never replaces a theme.
pub fn import(themes_dir: &Path, file: &Path) -> Result<Theme, String> {
    let text = std::fs::read_to_string(file).map_err(|e| {
        tr!(
            "Cannot read {path}: {error}",
            path = file.display(),
            error = e
        )
    })?;
    let table: toml::Table = text
        .parse()
        .map_err(|e| tr!("{name}: {value}", name = file.display(), value = e))?;
    let mut found = false;
    for slot in EDITOR_SLOTS {
        let Some(value) = table.get(slot.key) else {
            continue;
        };
        if value.as_str().and_then(parse_hex).is_none() {
            return Err(tr!(
                "{path}: \"{key}\" is not a color (#rrggbb).",
                path = file.display(),
                key = slot.key
            ));
        }
        found = true;
    }
    if !found {
        return Err(tr!("{path} is not an editor theme.", path = file.display()));
    }
    let mut theme = Theme::from_table(&table, &default_theme());
    let named = table
        .get("name")
        .and_then(toml::Value::as_str)
        .is_some_and(|n| !n.trim().is_empty());
    if !named {
        theme.name = file
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
    }
    let mut known = builtins();
    known.extend(load_user(themes_dir).0.into_iter().map(|(t, _)| t));
    let name = theme.name.clone();
    let mut number = 1;
    loop {
        // Two names can also give the same file name.
        let taken = known.iter().find(|t| {
            same_name(&t.name, &theme.name)
                || file_name(&t.name).to_lowercase() == file_name(&theme.name).to_lowercase()
        });
        match taken {
            Some(t) if t.same_colors(&theme) => return Ok(t.clone()),
            None if !is_builtin_name(&theme.name)
                && !user_dir(themes_dir).join(file_name(&theme.name)).exists() =>
            {
                break;
            }
            _ => {}
        }
        number += 1;
        theme.name = format!("{name} {number}");
    }
    save_user(themes_dir, &theme)?;
    Ok(theme)
}

// ----- Built-in themes ------------------------------------------------------

type Builtin = (&'static str, &'static [u32]);

/// Editor themes, colors in the order of [`EDITOR_SLOTS`]: background, line
/// numbers, selection, cursor, then text, comments, instructions, illegal
/// instructions, directives, preprocessor, numbers, strings, labels,
/// multi-labels, keywords, constants, functions, operators, BASIC line
/// numbers.
const EDITOR_BUILTINS: &[Builtin] = &[
    (
        tr_noop!("Dark"),
        &[
            0x13121c, 0x757292, 0x3a34a4, 0xf4dc3c, //
            0xececf2, 0x9693bd, 0x7db8ff, 0xff6a62, 0xc792ff, 0xff7ac6, 0xff9838, 0x4cd552,
            0xf4dc3c, 0xffb52e, 0x2fdcc8, 0x5ce1ff, 0xf4dc3c, 0xb8b4e0, 0xff9838,
        ],
    ),
    (
        tr_noop!("Light"),
        &[
            0xffffff, 0x7d78aa, 0xd3cfff, 0x3a34a4, //
            0x1c1840, 0x66619c, 0x1f5fe0, 0xd0201a, 0x8a1fd6, 0xc4157f, 0xb84a00, 0x127a28,
            0x7d6000, 0x9c5200, 0x00736f, 0x006bad, 0x7d6000, 0x54508a, 0xb84a00,
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtins_have_one_color_per_slot() {
        assert_eq!(
            EditorColor::BasicLineNumber as usize + 1,
            EDITOR_SLOTS.len()
        );
        let themes = builtins();
        assert_eq!(themes.len(), 2);
        for t in themes {
            assert_eq!(t.colors.len(), EDITOR_SLOTS.len(), "{}", t.name);
        }
        assert_eq!(UiColor::MainFile as usize + 1, DARK.len());
    }

    #[test]
    fn default_editor_themes_are_readable() {
        for t in &builtins() {
            let background = t.editor(EditorColor::Background);
            let selection = t.editor(EditorColor::Selection);
            let numbers = t.editor(EditorColor::LineNumbers);
            assert!(contrast(numbers, background) >= 4.0, "{}", t.name);
            // The selected text is drawn in the text colour.
            let text = t.editor(EditorColor::Text);
            assert!(contrast(text, selection) >= READABLE, "{}", t.name);
            for (slot, &c) in EDITOR_SLOTS.iter().zip(&t.colors).skip(4) {
                let r = contrast(c, background);
                assert!(r >= READABLE, "{} {}: {r}", t.name, slot.key);
            }
        }
    }

    #[test]
    fn interface_is_readable() {
        for mode in Mode::ALL {
            let look = Look {
                mode,
                ..Look::default()
            };
            for text in [
                UiColor::Text,
                UiColor::WeakText,
                UiColor::Link,
                UiColor::Success,
                UiColor::Warning,
                UiColor::Error,
                UiColor::MainFile,
            ] {
                for background in [UiColor::Window, UiColor::Panel, UiColor::Input] {
                    let r = contrast(look.color(text), look.color(background));
                    assert!(r >= READABLE, "{mode:?} {text:?} on {background:?}: {r}");
                }
            }
            for background in [UiColor::Widget, UiColor::WidgetHover, UiColor::WidgetActive] {
                let r = contrast(look.color(UiColor::Text), look.color(background));
                assert!(r >= READABLE, "{mode:?} text on {background:?}: {r}");
            }
            for &(name, accent) in ACCENTS {
                let look = Look {
                    accent: rgb(accent),
                    ..look
                };
                let v = visuals(&look);
                assert!(
                    contrast(look.on_accent(), look.accent) >= READABLE,
                    "{name}"
                );
                assert!(
                    contrast(accent_text(&v), v.panel_fill) >= READABLE,
                    "{mode:?} {name}"
                );
            }
        }
    }

    #[test]
    fn slot_keys_are_unique() {
        let mut keys: Vec<_> = EDITOR_SLOTS.iter().map(|s| s.key).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), EDITOR_SLOTS.len());
        assert!(!keys.contains(&"name"));
    }

    #[test]
    fn hex_round_trip() {
        let c = Color32::from_rgb(0x12, 0xab, 0xef);
        assert_eq!(to_hex(c), "#12abef");
        assert_eq!(parse_hex("#12abef"), Some(c));
        assert_eq!(parse_hex("12ABEF"), Some(c));
        assert_eq!(parse_hex("#12abef80").map(|c| c.a()), Some(0x80));
        assert_eq!(parse_hex("#12abe"), None);
        assert_eq!(parse_hex("#zzzzzz"), None);
        assert_eq!(parse_hex("#ééé"), None);
    }

    #[test]
    fn toml_round_trip_and_fallback() {
        let light = builtins().pop().unwrap();
        let table: toml::Table = light.to_toml().parse().unwrap();
        let back = Theme::from_table(&table, &default_theme());
        assert_eq!(back, light);

        // Missing or unreadable color: the one of the fallback theme.
        let partial: toml::Table = "name = \"X\"\nbackground = \"#010203\"\ntext = \"red\""
            .parse()
            .unwrap();
        let fallback = default_theme();
        let t = Theme::from_table(&partial, &fallback);
        assert_eq!(t.name, "X");
        assert_eq!(
            t.editor(EditorColor::Background),
            Color32::from_rgb(1, 2, 3)
        );
        assert_eq!(
            t.editor(EditorColor::Text),
            fallback.editor(EditorColor::Text)
        );
    }

    #[test]
    fn builtin_names_in_any_language() {
        let french = c64_i18n::translate_to(Lang::Fr, "Dark");
        let table: toml::Table = format!("name = {french:?}").parse().unwrap();
        let t = Theme::from_table(&table, &default_theme());
        assert_eq!(t.name, "Dark");
        assert!(is_builtin_name(" dark "));
        assert!(!is_builtin_name("Mine"));
    }

    #[test]
    fn look_sets_palette_and_accent() {
        for mode in Mode::ALL {
            assert_eq!(Mode::from_key(mode.key()), Some(mode));
            let look = Look {
                mode,
                accent: Color32::from_rgb(200, 30, 30),
                ..Look::default()
            };
            let v = visuals(&look);
            assert_eq!(v.dark_mode, mode == Mode::Dark);
            assert_eq!(v.selection.bg_fill, look.accent);
            assert_eq!(v.selection.stroke.color, Color32::WHITE);
        }
        assert_eq!(Mode::from_key("solarized"), None);
        let pale = Look {
            accent: Color32::from_rgb(250, 230, 120),
            ..Look::default()
        };
        assert_eq!(pale.on_accent(), Color32::BLACK);
    }

    #[test]
    fn user_themes_saved_and_loaded() {
        let dir = std::env::temp_dir().join(format!("kernal-studio-themes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut t = default_theme();
        t.name = "My theme / test".into();
        t.colors[0] = Color32::from_rgb(1, 2, 3);
        let path = save_user(&dir, &t).unwrap();
        assert_eq!(path, dir.join("editor").join("My_theme___test.toml"));

        // Same name, different case: same file.
        t.name = "MY THEME / TEST".into();
        t.colors[1] = Color32::from_rgb(4, 5, 6);
        assert_eq!(save_user(&dir, &t).unwrap(), path);

        let (themes, errors) = load_user(&dir);
        assert!(errors.is_empty());
        assert_eq!(themes.len(), 1);
        assert_eq!(themes[0].0.name, "MY THEME / TEST");
        assert!(themes[0].0.same_colors(&t));

        // Empty name or name of a built-in theme: rejected.
        t.name = "  ".into();
        assert!(save_user(&dir, &t).is_err());
        t.name = "light".into();
        assert!(save_user(&dir, &t).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn themes_are_imported() {
        let dir = std::env::temp_dir().join(format!("kernal-studio-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (themes, file) = (dir.join("themes"), dir.join("Shared.toml"));
        let count = || load_user(&themes).0.len();

        // A saved theme comes back identical; twice: added once.
        let mut t = default_theme();
        t.name = "Ocean".into();
        t.colors[0] = Color32::from_rgb(1, 2, 3);
        std::fs::write(&file, t.to_toml()).unwrap();
        assert_eq!(import(&themes, &file).unwrap(), t);
        assert_eq!(import(&themes, &file).unwrap(), t);
        assert_eq!(count(), 1);

        // Same name, other colors: both are kept.
        t.colors[0] = Color32::from_rgb(4, 5, 6);
        std::fs::write(&file, t.to_toml()).unwrap();
        assert_eq!(import(&themes, &file).unwrap().name, "Ocean 2");
        assert_eq!(import(&themes, &file).unwrap().name, "Ocean 2");
        assert_eq!(count(), 2);

        // Name of a built-in theme; no name: the one of the file.
        std::fs::write(&file, "name = \"Dark\"\ntext = \"#010203\"\n").unwrap();
        assert_eq!(import(&themes, &file).unwrap().name, "Dark 2");
        std::fs::write(&file, "text = \"#010203\"\n").unwrap();
        assert_eq!(import(&themes, &file).unwrap().name, "Shared");
        assert_eq!(count(), 4);

        // Not a theme, bad color, not TOML, missing file: refused.
        for text in ["name = \"X\"\n", "text = \"red\"\n", "text = 3\n", "<html>"] {
            std::fs::write(&file, text).unwrap();
            assert!(import(&themes, &file).is_err(), "{text}");
        }
        assert!(import(&themes, &dir.join("missing.toml")).is_err());
        assert_eq!(count(), 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_names_are_safe() {
        assert_eq!(file_name(" a/b\\c.d "), "a_b_c_d.toml");
        assert_eq!(file_name("Été-2026_v1"), "Été-2026_v1.toml");
    }
}
