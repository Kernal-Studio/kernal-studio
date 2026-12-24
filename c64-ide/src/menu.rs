//! The menus of the IDE, written once for two uses (decision 0037): drawn in
//! the menu bar, or listed for the search box (decision 0037). The menu code calls
//! [`Menu::item`] for each command; when drawing, that adds a button and says
//! whether it was clicked; when listing, it records the command and says
//! whether the palette chose it, so that running a command from the palette
//! runs the very code of its menu item.

use egui::{KeyboardShortcut, Response, RichText, Ui};

use crate::icons::Symbol;
use crate::layout::Pane;
use crate::theme::{self, Mark};

/// Text of a shortcut in the language of the interface.
pub fn shortcut_text(ctx: &egui::Context, shortcut: &KeyboardShortcut) -> String {
    let text = ctx.format_shortcut(shortcut);
    let key = shortcut.logical_key;
    match text.strip_suffix(key.name()) {
        Some(modifiers) => {
            modifiers.replace("Shift+", c64_i18n::tr!("Shift+")) + &crate::joystick::key_label(key)
        }
        None => text,
    }
}

/// Keys shown beside a command.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Keys {
    Press(KeyboardShortcut),
    /// Keys held down (rewind).
    Held(KeyboardShortcut),
}

impl Keys {
    pub fn text(self, ctx: &egui::Context) -> String {
        match self {
            Keys::Press(k) => shortcut_text(ctx, &k),
            Keys::Held(k) => c64_i18n::tr!("{keys} (held)", keys = shortcut_text(ctx, &k)),
        }
    }
}

/// Picture before the text of a command.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pic {
    Symbol(Symbol),
    Pane(Pane),
}

impl Pic {
    pub fn image(self, ui: &Ui) -> egui::Image<'static> {
        match self {
            Pic::Symbol(s) => match crate::icons::file_color(s) {
                Some(color) => crate::icons::symbol_image(ui, s, color),
                None => crate::icons::symbol(ui, s),
            },
            Pic::Pane(p) => crate::icons::pane_image(ui.ctx(), p),
        }
    }
}

/// A command of a menu.
#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    pub label: String,
    pub keys: Option<Keys>,
    pub enabled: bool,
    pub hover: Option<String>,
    pub disabled_hover: Option<String>,
    /// A ticked option or a chosen value, and whether it is on.
    pub mark: Option<(Mark, bool)>,
    pub pic: Option<Pic>,
}

impl Item {
    pub fn new(label: impl Into<String>) -> Self {
        Item {
            label: label.into(),
            keys: None,
            enabled: true,
            hover: None,
            disabled_hover: None,
            mark: None,
            pic: None,
        }
    }

    pub fn keys(mut self, keys: KeyboardShortcut) -> Self {
        self.keys = Some(Keys::Press(keys));
        self
    }

    pub fn held(mut self, keys: KeyboardShortcut) -> Self {
        self.keys = Some(Keys::Held(keys));
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn hover(mut self, text: impl Into<String>) -> Self {
        self.hover = Some(text.into());
        self
    }

    pub fn disabled_hover(mut self, text: impl Into<String>) -> Self {
        self.disabled_hover = Some(text.into());
        self
    }

    pub fn mark(mut self, mark: Mark, on: bool) -> Self {
        self.mark = Some((mark, on));
        self
    }

    pub fn pic(mut self, pic: Pic) -> Self {
        self.pic = Some(pic);
        self
    }
}

/// A command found in the menus, for the palette.
#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    /// Menus that lead to it, outermost first.
    pub path: Vec<String>,
    pub item: Item,
}

/// What listing the menus gathers.
#[derive(Default)]
pub struct Listing {
    pub entries: Vec<Entry>,
    /// Index of the command to run, during a run pass.
    run: Option<usize>,
    path: Vec<String>,
    /// Group title of the next commands (a heading inside a menu).
    heading: Option<String>,
    /// Depth of disabled submenus around the current place.
    disabled: usize,
}

impl Listing {
    /// A pass that only lists.
    pub fn new() -> Self {
        Listing::default()
    }

    /// A pass that runs the command at `index` of an earlier listing.
    pub fn run(index: usize) -> Self {
        Listing {
            run: Some(index),
            ..Listing::default()
        }
    }

    fn add(&mut self, mut item: Item) -> bool {
        let index = self.entries.len();
        item.enabled &= self.disabled == 0;
        let mut path = self.path.clone();
        path.extend(self.heading.clone());
        let run = self.run == Some(index) && item.enabled;
        self.entries.push(Entry { path, item });
        run
    }
}

enum Mode<'a> {
    Draw(&'a mut Ui),
    List(&'a mut Listing),
}

pub struct Menu<'a> {
    mode: Mode<'a>,
}

impl<'a> Menu<'a> {
    pub fn draw(ui: &'a mut Ui) -> Self {
        Menu {
            mode: Mode::Draw(ui),
        }
    }

    pub fn list(listing: &'a mut Listing) -> Self {
        Menu {
            mode: Mode::List(listing),
        }
    }

    /// A command: true when it is clicked, or chosen in the palette.
    pub fn item(&mut self, item: Item) -> bool {
        match &mut self.mode {
            Mode::List(l) => l.add(item),
            Mode::Draw(ui) => button(ui, &item).clicked(),
        }
    }

    /// A submenu.
    pub fn submenu(&mut self, title: &str, add: impl FnOnce(&mut Menu)) {
        self.submenu_if(title, true, "", add);
    }

    /// A submenu that may be disabled, with the reason on hover.
    pub fn submenu_if(
        &mut self,
        title: &str,
        enabled: bool,
        why: &str,
        add: impl FnOnce(&mut Menu),
    ) {
        match &mut self.mode {
            Mode::Draw(ui) => {
                let r = ui
                    .add_enabled_ui(enabled, |ui| {
                        theme::menu_button(ui, title, |ui| add(&mut Menu::draw(ui)));
                    })
                    .response;
                if !why.is_empty() {
                    r.on_disabled_hover_text(why);
                }
            }
            Mode::List(l) => {
                let heading = l.heading.take();
                l.path.extend(heading.clone());
                l.path.push(title.to_owned());
                l.disabled += usize::from(!enabled);
                add(&mut Menu::list(l));
                l.disabled -= usize::from(!enabled);
                l.path.pop();
                if heading.is_some() {
                    l.path.pop();
                }
                l.heading = heading;
            }
        }
    }

    /// A submenu whose own entry shows a mark (a chosen slot, say).
    pub fn submenu_marked(
        &mut self,
        title: &str,
        mark: Mark,
        on: bool,
        add: impl FnOnce(&mut Menu),
    ) {
        match &mut self.mode {
            Mode::Draw(ui) => {
                let r = theme::menu_button(ui, title, |ui| add(&mut Menu::draw(ui)));
                theme::tick(ui, &r, mark, on);
            }
            Mode::List(_) => self.submenu(title, add),
        }
    }

    pub fn separator(&mut self) {
        match &mut self.mode {
            Mode::Draw(ui) => {
                ui.separator();
            }
            Mode::List(l) => l.heading = None,
        }
    }

    /// Title of the next commands, which the palette puts in their path; a
    /// colon at the end is left out there.
    pub fn heading(&mut self, text: &str) {
        match &mut self.mode {
            Mode::Draw(ui) => theme::menu_heading(ui, RichText::new(text).weak()),
            Mode::List(l) => {
                l.heading = Some(text.trim_end_matches(':').trim_end().to_owned());
            }
        }
    }

    /// A remark inside the menu, not listed.
    pub fn note(&mut self, text: impl Into<egui::WidgetText>) {
        if let Mode::Draw(ui) = &mut self.mode {
            theme::menu_heading(ui, text);
        }
    }

    /// Commands only listed for the search box: their buttons are elsewhere
    /// than in the menus.
    pub fn only_listed(&mut self, add: impl FnOnce(&mut Menu)) {
        if let Mode::List(l) = &mut self.mode {
            add(&mut Menu::list(l));
        }
    }

    /// Something only drawn (a slider), not listed.
    pub fn ui(&mut self, add: impl FnOnce(&mut Ui)) {
        if let Mode::Draw(ui) = &mut self.mode {
            add(ui);
        }
    }
}

fn button(ui: &mut Ui, item: &Item) -> Response {
    let mut button = match item.pic {
        Some(pic) => egui::Button::new((pic.image(ui), item.label.as_str())),
        None => egui::Button::new(item.label.as_str()),
    };
    if let Some(keys) = item.keys {
        // Built right before the button: it reads the button's state.
        button = button.shortcut_text(theme::shortcut(ui, keys.text(ui.ctx())));
    }
    let mut r = ui.add_enabled(item.enabled, button);
    if let Some(h) = &item.hover {
        r = r.on_hover_text(h);
    }
    if let Some(h) = &item.disabled_hover {
        r = r.on_disabled_hover_text(h);
    }
    if let Some((mark, on)) = item.mark {
        theme::tick(ui, &r, mark, on);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menus(m: &mut Menu, ran: &mut Vec<&'static str>) {
        m.submenu("File", |m| {
            if m.item(Item::new("Open")) {
                ran.push("open");
            }
            m.heading("SID:");
            if m.item(Item::new("6581").mark(Mark::Dot, true)) {
                ran.push("6581");
            }
            m.separator();
            m.submenu_if("Drive 8", false, "no drive", |m| {
                if m.item(Item::new("Eject")) {
                    ran.push("eject");
                }
            });
            m.ui(|_| unreachable!());
        });
    }

    #[test]
    fn listing_gives_paths_and_runs_the_chosen_command() {
        let mut listing = Listing::new();
        let mut ran = Vec::new();
        menus(&mut Menu::list(&mut listing), &mut ran);
        assert!(ran.is_empty());
        let found: Vec<(String, bool)> = listing
            .entries
            .iter()
            .map(|e| {
                (
                    format!("{} > {}", e.path.join(" > "), e.item.label),
                    e.item.enabled,
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                ("File > Open".to_string(), true),
                ("File > SID > 6581".to_string(), true),
                ("File > Drive 8 > Eject".to_string(), false),
            ]
        );
        let mut listing = Listing::run(1);
        menus(&mut Menu::list(&mut listing), &mut ran);
        assert_eq!(ran, ["6581"]);
        // A disabled command does not run.
        let mut listing = Listing::run(2);
        menus(&mut Menu::list(&mut listing), &mut ran);
        assert_eq!(ran, ["6581"]);
    }
}
