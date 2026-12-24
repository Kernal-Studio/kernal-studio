//! Layout of the interface: an icon bar on each side of the window, and the
//! panels they show or hide.
//!
//! Each panel has a place: left sidebar, right sidebar or bottom area (under
//! the editor). The icons of the left are at the top of the left bar, those
//! of the bottom at the bottom of that same bar, those of the right in the
//! right bar. Dragging an icon from one group to another (or using its
//! context menu) changes the place of the panel. Any panel can also go out
//! into a floating window.
//!
//! A **profile** gathers the open panels, their places and the ones shown in
//! a window. There are two, "Editing" and "Debugging": the IDE switches to
//! "Debugging" as soon as the emulator runs something at the user's request,
//! and goes back to "Editing" when emulation is stopped. The sizes of the
//! panels and the positions of the windows are kept by egui (ids specific to each profile, see [`Profile::id`]).
//!
//! A panel about hardware that is not there (a chip of another machine, a
//! drive switched off) is not shown at all: see [`Context`] (decision 0041).

use crate::icons;
use crate::theme;
use c64_core::Machine;
use c64_i18n::tr;
use egui::{Align, Color32, Id, Pos2, Rect, RichText, Stroke, Ui, UiBuilder, Vec2};
use std::sync::atomic::{AtomicU8, Ordering};

/// Machine of the project, which names some panels (the screen, the CPU,
/// the keyboard): set by the app each frame.
static MACHINE: AtomicU8 = AtomicU8::new(0);

pub fn set_machine(machine: Machine) {
    let index = Machine::ALL.iter().position(|m| *m == machine).unwrap_or(0);
    MACHINE.store(index as u8, Ordering::Relaxed);
}

fn machine() -> Machine {
    Machine::ALL[usize::from(MACHINE.load(Ordering::Relaxed)) % Machine::ALL.len()]
}
use serde::Deserialize;

/// A panel that can be shown, identified by an icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pane {
    Files,
    Git,
    Compiler,
    Memory,
    Screen,
    Cpu,
    Port,
    Disasm,
    Stack,
    Breakpoints,
    Watches,
    Sid,
    Vic,
    /// Registers, timers and sound of the TED (C16, Plus/4).
    Ted,
    Joystick,
    History,
    Keyboard,
    Snapshots,
    /// 80-column screen of a C128.
    Screen80,
    /// The 1541's processor, memory and disassembly (decision 0033).
    DriveCpu,
    DriveMemory,
    DriveDisasm,
}

/// The hardware there is now, which decides the panels shown (decision 0041).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Context {
    /// Machine emulated.
    pub machine: Machine,
    /// A 1541 is there, switched on, and is the drive the machine uses.
    pub drive_1541: bool,
}

/// Place of a docked panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    Left,
    Right,
    Bottom,
}

impl Pane {
    pub const ALL: [Pane; 22] = [
        Pane::Files,
        Pane::Git,
        Pane::Compiler,
        Pane::Memory,
        Pane::Screen,
        Pane::Cpu,
        Pane::Port,
        Pane::Disasm,
        Pane::Stack,
        Pane::Breakpoints,
        Pane::Watches,
        Pane::Sid,
        Pane::Vic,
        Pane::Ted,
        Pane::Joystick,
        Pane::History,
        Pane::Keyboard,
        Pane::Snapshots,
        Pane::Screen80,
        Pane::DriveCpu,
        Pane::DriveDisasm,
        Pane::DriveMemory,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Pane::Files => tr!("Files"),
            Pane::Git => "Git",
            Pane::Compiler => tr!("Compiler output"),
            Pane::Memory => tr!("Memory"),
            Pane::Screen => match machine() {
                Machine::C64 => tr!("C64 screen"),
                Machine::C128 => tr!("C128 screen"),
                Machine::C16 => tr!("C16 screen"),
                Machine::Plus4 => tr!("Plus/4 screen"),
            },
            Pane::Cpu => match machine() {
                Machine::C64 => tr!("6510 CPU"),
                Machine::C128 => tr!("8502 CPU"),
                Machine::C16 => tr!("7501 CPU"),
                Machine::Plus4 => tr!("8501 CPU"),
            },
            Pane::Port => tr!("Processor port and banking"),
            Pane::Disasm => tr!("Disassembly"),
            Pane::Stack => tr!("Stack"),
            Pane::Breakpoints => tr!("Breakpoints"),
            Pane::Watches => tr!("Watches"),
            Pane::Sid => tr!("SID voices"),
            Pane::Vic => tr!("VIC-II memory"),
            Pane::Ted => tr!("TED"),
            Pane::Joystick => tr!("Joystick"),
            Pane::History => tr!("Execution history"),
            Pane::Keyboard => match machine() {
                Machine::C64 => tr!("C64 keyboard"),
                Machine::C128 => tr!("C128 keyboard"),
                Machine::C16 => tr!("C16 keyboard"),
                Machine::Plus4 => tr!("Plus/4 keyboard"),
            },
            Pane::Snapshots => tr!("Snapshots"),
            Pane::Screen80 => tr!("80-column screen"),
            Pane::DriveCpu => tr!("1541 CPU"),
            Pane::DriveDisasm => tr!("1541 disassembly"),
            Pane::DriveMemory => tr!("1541 memory"),
        }
    }

    /// Does what this panel shows exist now?
    fn exists(self, context: Context) -> bool {
        match self {
            Pane::Sid | Pane::Vic => !context.machine.has_ted(),
            Pane::Ted => context.machine.has_ted(),
            Pane::Screen80 => context.machine == Machine::C128,
            Pane::DriveCpu | Pane::DriveDisasm | Pane::DriveMemory => context.drive_1541,
            Pane::Files
            | Pane::Git
            | Pane::Compiler
            | Pane::Memory
            | Pane::Screen
            | Pane::Cpu
            | Pane::Port
            | Pane::Disasm
            | Pane::Stack
            | Pane::Breakpoints
            | Pane::Watches
            | Pane::Joystick
            | Pane::History
            | Pane::Keyboard
            | Pane::Snapshots => true,
        }
    }

    /// Name in `c64.toml`.
    pub fn key(self) -> &'static str {
        match self {
            Pane::Files => "files",
            Pane::Git => "git",
            Pane::Compiler => "compiler",
            Pane::Memory => "memory",
            Pane::Screen => "screen",
            Pane::Cpu => "cpu",
            Pane::Port => "port",
            Pane::Disasm => "disasm",
            Pane::Stack => "stack",
            Pane::Breakpoints => "breakpoints",
            Pane::Watches => "watches",
            Pane::Sid => "sid",
            Pane::Vic => "vic",
            Pane::Ted => "ted",
            Pane::Joystick => "joystick",
            Pane::History => "history",
            Pane::Keyboard => "keyboard",
            Pane::Snapshots => "snapshots",
            Pane::Screen80 => "screen80",
            Pane::DriveCpu => "drive_cpu",
            Pane::DriveDisasm => "drive_disasm",
            Pane::DriveMemory => "drive_memory",
        }
    }

    pub fn from_key(key: &str) -> Option<Pane> {
        Pane::ALL.into_iter().find(|p| p.key() == key)
    }

    /// Default place: files and Git on the left, compiler and memory at the
    /// bottom, the debugger on the right.
    fn default_place(self) -> Place {
        match self {
            Pane::Files | Pane::Git => Place::Left,
            Pane::Compiler
            | Pane::Memory
            | Pane::History
            | Pane::Keyboard
            | Pane::Snapshots
            | Pane::DriveMemory => Place::Bottom,
            _ => Place::Right,
        }
    }

    /// Size of a window when first opened.
    pub fn window_size(self) -> Vec2 {
        match self {
            // 1.5 × 384 × 272, plus the two rows of controls.
            Pane::Screen => Vec2::new(576.0, 460.0),
            // 672 × 216 pixels, twice as high, plus the hint.
            Pane::Screen80 => Vec2::new(700.0, 480.0),
            Pane::Memory | Pane::History | Pane::DriveMemory => Vec2::new(640.0, 360.0),
            Pane::Keyboard => Vec2::new(760.0, 250.0),
            Pane::Snapshots => Vec2::new(520.0, 360.0),
            Pane::Sid => Vec2::new(560.0, 320.0),
            Pane::Vic => Vec2::new(720.0, 600.0),
            Pane::Ted => Vec2::new(560.0, 560.0),
            Pane::Joystick => Vec2::new(380.0, 400.0),
            Pane::Compiler | Pane::Files | Pane::Git => Vec2::new(420.0, 300.0),
            _ => Vec2::new(340.0, 300.0),
        }
    }
}

impl Place {
    pub const ALL: [Place; 3] = [Place::Left, Place::Right, Place::Bottom];

    fn index(self) -> usize {
        match self {
            Place::Left => 0,
            Place::Right => 1,
            Place::Bottom => 2,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Place::Left => tr!("On the left"),
            Place::Right => tr!("On the right"),
            Place::Bottom => tr!("At the bottom"),
        }
    }
}

/// A profile: open panels, places, windows.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    /// Stable (saved) id: it is part of the egui ids of the panels and
    /// windows, so that each profile keeps its sizes and positions.
    pub id: u64,
    open: Vec<Pane>,
    /// Panels of each place, in the order of the icons (index:
    /// [`Place::index`]). Each panel is in a single list.
    places: [Vec<Pane>; 3],
    /// Panels shown in a window rather than at their place.
    floating: Vec<Pane>,
}

/// Id of the editing profile.
const EDIT_ID: u64 = 1;
/// Id of the debugging profile.
const DEBUG_ID: u64 = 2;
/// Index of the editing profile in [`Layout::profiles`].
const EDIT: usize = 0;
/// Index of the debugging profile.
const DEBUG: usize = 1;

impl Profile {
    /// Name shown, in the interface language.
    pub fn name(&self) -> &'static str {
        if self.id == DEBUG_ID {
            tr!("Debugging")
        } else {
            tr!("Editing")
        }
    }

    /// True for the profile the IDE switches to when execution starts.
    pub fn is_debug(&self) -> bool {
        self.id == DEBUG_ID
    }

    fn new(id: u64, open: &[Pane]) -> Self {
        let mut places: [Vec<Pane>; 3] = Default::default();
        for p in Pane::ALL {
            places[p.default_place().index()].push(p);
        }
        Self {
            id,
            open: open.to_vec(),
            places,
            floating: vec![
                Pane::Sid,
                Pane::Vic,
                Pane::Ted,
                Pane::Joystick,
                Pane::Screen80,
            ],
        }
    }

    fn place_of(&self, pane: Pane) -> Place {
        Place::ALL
            .into_iter()
            .find(|pl| self.places[pl.index()].contains(&pane))
            .unwrap_or(pane.default_place())
    }
}

/// Default profiles: editing (files, Git, compiler) and debugging.
fn default_profiles() -> [Profile; 2] {
    [
        Profile::new(EDIT_ID, &[Pane::Files, Pane::Git, Pane::Compiler]),
        Profile::new(
            DEBUG_ID,
            &[
                Pane::Screen,
                Pane::Cpu,
                Pane::Disasm,
                Pane::Breakpoints,
                Pane::Watches,
                Pane::Memory,
            ],
        ),
    ]
}

/// A profile as saved in `c64.toml` (`[[ide.profiles]]`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct SavedProfile {
    pub id: u64,
    pub open: Vec<String>,
    pub left: Vec<String>,
    pub right: Vec<String>,
    pub bottom: Vec<String>,
    pub floating: Vec<String>,
}

/// The profiles and the active profile, as saved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Saved {
    pub profiles: Vec<SavedProfile>,
    pub active: Option<u64>,
}

fn parse(keys: &[String]) -> Vec<Pane> {
    let mut out = Vec::new();
    for p in keys.iter().filter_map(|k| Pane::from_key(k)) {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

fn keys(panes: &[Pane]) -> Vec<String> {
    panes.iter().map(|p| p.key().to_owned()).collect()
}

impl SavedProfile {
    /// Profile read back: an unknown or duplicate name is ignored, a panel
    /// missing from the three bars gets its default place back.
    fn to_profile(&self, id: u64) -> Profile {
        let mut profile = Profile::new(id, &parse(&self.open));
        let mut places: [Vec<Pane>; 3] = Default::default();
        let mut seen = Vec::new();
        for (i, bar) in [&self.left, &self.right, &self.bottom]
            .into_iter()
            .enumerate()
        {
            for p in parse(bar) {
                if !seen.contains(&p) {
                    seen.push(p);
                    places[i].push(p);
                }
            }
        }
        let mut floating = parse(&self.floating);
        for p in Pane::ALL.into_iter().filter(|p| !seen.contains(p)) {
            places[p.default_place().index()].push(p);
            // A panel added since the profile was saved floats if it does
            // by default.
            if profile.floating.contains(&p) && !floating.contains(&p) {
                floating.push(p);
            }
        }
        profile.places = places;
        profile.floating = floating;
        profile
    }

    fn from_profile(p: &Profile) -> Self {
        Self {
            id: p.id,
            open: keys(&p.open),
            left: keys(&p.places[0]),
            right: keys(&p.places[1]),
            bottom: keys(&p.places[2]),
            floating: keys(&p.floating),
        }
    }
}

/// The two profiles, and the one that is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    profiles: [Profile; 2],
    active: usize,
    /// Not saved: the profiles keep the panels that do not exist now, which
    /// come back as they were with their hardware.
    context: Context,
    /// Changed since the last write to `c64.toml`.
    dirty: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            profiles: default_profiles(),
            active: EDIT,
            context: Context::default(),
            dirty: false,
        }
    }
}

impl Layout {
    /// Layout read back: each profile is found by its id; a missing one gets
    /// its defaults, other ids are ignored.
    pub fn from_saved(saved: &Saved) -> Self {
        let mut layout = Self::default();
        for p in &mut layout.profiles {
            if let Some(sp) = saved.profiles.iter().find(|sp| sp.id == p.id) {
                *p = sp.to_profile(p.id);
            }
        }
        layout.active = if saved.active == Some(DEBUG_ID) {
            DEBUG
        } else {
            EDIT
        };
        layout
    }

    pub fn to_saved(&self) -> Saved {
        Saved {
            profiles: self
                .profiles
                .iter()
                .map(SavedProfile::from_profile)
                .collect(),
            active: Some(self.profile().id),
        }
    }

    // --- Profiles

    pub fn profiles(&self) -> &[Profile] {
        &self.profiles
    }

    pub fn active_index(&self) -> usize {
        self.active
    }

    pub fn profile(&self) -> &Profile {
        &self.profiles[self.active]
    }

    fn profile_mut(&mut self) -> &mut Profile {
        self.dirty = true;
        &mut self.profiles[self.active]
    }

    pub fn set_active(&mut self, index: usize) {
        if index < self.profiles.len() && index != self.active {
            self.active = index;
            self.dirty = true;
        }
    }

    /// Switches to the debugging profile (execution starts).
    pub fn activate_run_profile(&mut self) {
        self.set_active(DEBUG);
    }

    /// Goes back to the editing profile (emulation stopped).
    pub fn activate_edit_profile(&mut self) {
        self.set_active(EDIT);
    }

    /// Resets the shown profile to its default panels and placements.
    pub fn reset_active(&mut self) {
        let fresh = default_profiles()[self.active].clone();
        *self.profile_mut() = fresh;
    }

    // --- Panels of the shown profile

    /// The hardware there is now (each frame).
    pub fn set_context(&mut self, context: Context) {
        self.context = context;
    }

    /// Open and shown: a panel whose hardware is not there is not.
    pub fn is_open(&self, pane: Pane) -> bool {
        pane.exists(self.context) && self.profile().open.contains(&pane)
    }

    pub fn set_open(&mut self, pane: Pane, open: bool) {
        if self.profile().open.contains(&pane) == open {
            return;
        }
        let p = self.profile_mut();
        if open {
            p.open.push(pane);
        } else {
            p.open.retain(|&q| q != pane);
        }
    }

    pub fn toggle(&mut self, pane: Pane) {
        self.set_open(pane, !self.is_open(pane));
    }

    pub fn is_floating(&self, pane: Pane) -> bool {
        self.profile().floating.contains(&pane)
    }

    pub fn set_floating(&mut self, pane: Pane, floating: bool) {
        if self.is_floating(pane) == floating {
            return;
        }
        let p = self.profile_mut();
        if floating {
            p.floating.push(pane);
        } else {
            p.floating.retain(|&q| q != pane);
        }
    }

    /// Every panel of a place, in order, shown or not.
    fn placed(&self, place: Place) -> &[Pane] {
        &self.profile().places[place.index()]
    }

    /// Icons of a place, in order: its panels whose hardware is there.
    pub fn icons(&self, place: Place) -> Vec<Pane> {
        self.placed(place)
            .iter()
            .copied()
            .filter(|p| p.exists(self.context))
            .collect()
    }

    /// Moves a panel to `place`, before the icon shown at index `index`
    /// (beyond them: at the end).
    fn drop_at(&mut self, pane: Pane, place: Place, index: usize) {
        let before = self.icons(place).get(index).copied();
        let index = before
            .and_then(|b| self.placed(place).iter().position(|&p| p == b))
            .unwrap_or(usize::MAX);
        self.move_to(pane, place, index);
    }

    pub fn place_of(&self, pane: Pane) -> Place {
        self.profile().place_of(pane)
    }

    /// Moves a panel to `place`, before the icon at index `index` (counted in
    /// the list before the move; beyond it: at the end).
    pub fn move_to(&mut self, pane: Pane, place: Place, mut index: usize) {
        let from = self.place_of(pane);
        let old = self.placed(from).iter().position(|&p| p == pane);
        if let Some(i) = old
            && from == place
            && i < index
        {
            index -= 1;
        }
        let index = index.min(self.placed(place).len() - usize::from(from == place));
        if from == place && old == Some(index) {
            return;
        }
        let p = self.profile_mut();
        if let Some(i) = old {
            p.places[from.index()].remove(i);
        }
        p.places[place.index()].insert(index, pane);
    }

    /// Open panels docked at a place, in the order of the icons.
    pub fn docked(&self, place: Place) -> Vec<Pane> {
        self.placed(place)
            .iter()
            .copied()
            .filter(|&p| self.is_open(p) && !self.is_floating(p))
            .collect()
    }

    /// Panels open in a window.
    pub fn windows(&self) -> Vec<Pane> {
        Pane::ALL
            .into_iter()
            .filter(|&p| self.is_open(p) && self.is_floating(p))
            .collect()
    }

    /// egui id specific to the shown profile (sizes, positions).
    pub fn egui_id(&self, what: impl std::hash::Hash + std::fmt::Debug) -> Id {
        Id::unique(("layout", self.profile().id, what))
    }

    /// True once after each change to be saved.
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }
}

// --------------------------------------------------------------------------
// Icon bars

/// Height of an icon in a bar, spacing included.
const ICON_STEP: f32 = 34.0;
const ICON_SIZE: f32 = 30.0;
/// Side of the icon drawn in a button of the sidebars.
const PANE_ICON_SIZE: f32 = 18.0;

/// Colored dot on an icon (compiler state…).
pub type Badge<'a> = &'a dyn Fn(Pane) -> Option<Color32>;

/// Left bar: left panels at the top, bottom panels at the bottom, separated
/// by a line.
pub fn left_bar(ui: &mut Ui, layout: &mut Layout, badge: Badge<'_>) {
    let full = ui.available_rect_before_wrap();
    let n = layout.icons(Place::Bottom).len().max(1) as f32;
    let split = (full.bottom() - n * ICON_STEP - 12.0).max(full.top() + ICON_STEP);
    let top = Rect::from_min_max(full.min, Pos2::new(full.right(), split));
    let bottom = Rect::from_min_max(Pos2::new(full.left(), split + 8.0), full.max);
    icon_group(ui, layout, Place::Left, top, badge);
    ui.painter().hline(
        full.x_range().shrink(6.0),
        split + 4.0,
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    icon_group(ui, layout, Place::Bottom, bottom, badge);
    ui.allocate_rect(full, egui::Sense::hover());
}

/// Right bar: right panels.
pub fn right_bar(ui: &mut Ui, layout: &mut Layout, badge: Badge<'_>) {
    let full = ui.available_rect_before_wrap();
    icon_group(ui, layout, Place::Right, full, badge);
    ui.allocate_rect(full, egui::Sense::hover());
}

/// A group of icons in `rect`, which accepts the icons dropped on it.
fn icon_group(ui: &mut Ui, layout: &mut Layout, place: Place, rect: Rect, badge: Badge<'_>) {
    let panes = layout.icons(place);
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(Align::Center)),
    );
    child.add_space(4.0);
    let mut centers = Vec::new();
    for pane in panes {
        let r = child
            .push_id(("bar-icon", pane.key()), |ui| {
                icon_button(ui, layout, pane, badge)
            })
            .inner;
        centers.push(r.rect.center().y);
    }

    // An icon being dragged hovers over this group: insertion line, and drop
    // on release.
    let ctx = ui.ctx().clone();
    let Some(dragged) = egui::DragAndDrop::payload::<Pane>(&ctx) else {
        return;
    };
    let Some(pos) = ctx.pointer_interact_pos().filter(|p| rect.contains(*p)) else {
        return;
    };
    let index = centers.iter().filter(|&&y| y < pos.y).count();
    let y = match (centers.get(index), centers.last()) {
        (Some(c), _) => c - ICON_STEP / 2.0,
        (None, Some(last)) => last + ICON_STEP / 2.0,
        (None, None) => rect.top() + 4.0,
    };
    ui.painter().hline(
        rect.x_range().shrink(4.0),
        y,
        Stroke::new(2.0, ui.visuals().selection.bg_fill),
    );
    if ctx.input(|i| i.pointer.any_released()) {
        egui::DragAndDrop::clear_payload(&ctx);
        layout.drop_at(*dragged, place, index);
    }
}

/// An icon: click to show or hide, drag to move, right-click to choose the
/// place.
fn icon_button(ui: &mut Ui, layout: &mut Layout, pane: Pane, badge: Badge<'_>) -> egui::Response {
    let open = layout.is_open(pane);
    let action = if open { tr!("hide") } else { tr!("show") };
    let r = ui
        .add(
            egui::Button::selectable(open, "")
                .min_size(Vec2::splat(ICON_SIZE))
                .sense(egui::Sense::click_and_drag()),
        )
        .on_hover_text(tr!(
            "{panel} — click: {action}; drag to another bar (or right-click) to change \
             its place",
            panel = pane.title(),
            action = action
        ));
    if ui.is_rect_visible(r.rect) {
        // Open: drawn on the accent, in its text colour for contrast.
        let color = if open {
            ui.visuals().selection.stroke.color
        } else {
            ui.visuals().widgets.inactive.fg_stroke.color
        };
        let icon = Rect::from_center_size(r.rect.center(), Vec2::splat(PANE_ICON_SIZE));
        icons::paint_pane(ui.painter(), icon, pane, color);
    }
    if let Some(color) = badge(pane) {
        ui.painter()
            .circle_filled(r.rect.right_top() + Vec2::new(-6.0, 6.0), 4.0, color);
    }
    r.dnd_set_drag_payload(pane);
    if r.dragged()
        && let Some(pos) = ui.ctx().pointer_interact_pos()
    {
        // The icon follows the pointer while dragged.
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            Id::unique(("bar-icon-drag", pane.key())),
        ));
        let rect = Rect::from_center_size(pos, Vec2::splat(ICON_SIZE));
        painter.rect_filled(rect, 4.0, ui.visuals().selection.bg_fill);
        icons::paint_pane(
            &painter,
            Rect::from_center_size(pos, Vec2::splat(PANE_ICON_SIZE)),
            pane,
            ui.visuals().selection.stroke.color,
        );
    }
    if r.clicked() {
        layout.toggle(pane);
    }
    theme::context_menu(&r, |ui| move_menu(ui, layout, pane));
    r
}

/// Choice of the place of a panel (context menu).
pub fn move_menu(ui: &mut Ui, layout: &mut Layout, pane: Pane) {
    theme::menu_heading(ui, RichText::new(pane.title()).strong());
    let here = layout.place_of(pane);
    let floating = layout.is_floating(pane);
    for place in Place::ALL {
        if ui
            .add_enabled(floating || place != here, egui::Button::new(place.label()))
            .clicked()
        {
            layout.move_to(pane, place, usize::MAX);
            layout.set_floating(pane, false);
            ui.close();
        }
    }
    if ui
        .add_enabled(
            !floating,
            egui::Button::new((icons::symbol(ui, icons::Symbol::Float), tr!("In a window"))),
        )
        .clicked()
    {
        layout.set_floating(pane, true);
        layout.set_open(pane, true);
        ui.close();
    }
}

/// Header of a docked panel: icon, title (right-click: place), "in a
/// window" and "hide" buttons.
pub fn pane_header(ui: &mut Ui, layout: &mut Layout, pane: Pane) {
    ui.horizontal(|ui| {
        let (icon, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
        icons::paint_pane(ui.painter(), icon, pane, ui.visuals().strong_text_color());
        let title = ui
            .label(RichText::new(pane.title()).strong())
            .on_hover_text(tr!("Right-click: change the place"));
        theme::context_menu(&title, |ui| move_menu(ui, layout, pane));
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if icons::symbol_button(ui, icons::Symbol::Cross)
                .on_hover_text(tr!("Hide this panel"))
                .clicked()
            {
                layout.set_open(pane, false);
            }
            if icons::symbol_button(ui, icons::Symbol::Float)
                .on_hover_text(tr!("Detach this panel into a window"))
                .clicked()
            {
                layout.set_floating(pane, true);
            }
        });
    });
    ui.separator();
}

/// Side of the square egui gives to the close button of a window.
fn title_button_side(ctx: &egui::Context) -> f32 {
    let style = ctx.global_style();
    let font = egui::TextStyle::Heading.resolve(&style);
    let height = ctx.fonts_mut(|f| f.row_height(&font));
    height.max(style.spacing.icon_width)
}

/// Empty end of a window title: keeps a long title from running under
/// [`title_button`].
pub fn title_button_room(ctx: &egui::Context) -> egui::Atom<'static> {
    let side = Vec2::splat(title_button_side(ctx));
    egui::Atom::custom(egui::IdSalt::new("title-button"), side)
}

/// Button in the title bar of a window, left of its close button. To call
/// after the window is shown, with its response: egui has no room for other
/// buttons there, so it is laid over the title bar.
pub fn title_button(
    ctx: &egui::Context,
    window: &egui::Response,
    symbol: icons::Symbol,
) -> egui::Response {
    let style = ctx.global_style();
    let frame = egui::Frame::window(&style);
    let side = title_button_side(ctx);
    let bar = window.rect - frame.total_margin();
    let right = bar.right() - side - style.spacing.item_spacing.x;
    let rect = egui::Rect::from_min_size(egui::pos2(right - side, bar.top()), Vec2::splat(side));
    let mut ui = Ui::new(
        ctx.clone(),
        window.id.with("title-button"),
        egui::UiBuilder::new()
            .layer_id(window.layer_id)
            .max_rect(rect),
    );
    ui.spacing_mut().interact_size.y = side;
    ui.spacing_mut().button_padding = Vec2::ZERO;
    icons::symbol_button(&mut ui, symbol)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn debug_layout() -> Layout {
        let mut l = Layout::default();
        l.activate_run_profile();
        l
    }

    #[test]
    fn keys_round_trip() {
        for p in Pane::ALL {
            assert_eq!(Pane::from_key(p.key()), Some(p));
        }
        assert_eq!(Pane::from_key("unknown"), None);
    }

    #[test]
    fn default_profiles_and_places() {
        let l = Layout::default();
        assert_eq!(l.profile().name(), "Editing");
        assert_eq!(l.placed(Place::Left), [Pane::Files, Pane::Git]);
        assert_eq!(
            l.placed(Place::Bottom),
            [
                Pane::Compiler,
                Pane::Memory,
                Pane::History,
                Pane::Keyboard,
                Pane::Snapshots,
                Pane::DriveMemory
            ]
        );
        assert_eq!(l.placed(Place::Right)[0], Pane::Screen);
        assert!(l.is_floating(Pane::Sid));
        let d = debug_layout();
        assert_eq!(d.profile().name(), "Debugging");
        assert!(d.profile().is_debug());
        assert!(d.is_open(Pane::Cpu));
    }

    #[test]
    fn back_to_edit_profile() {
        let mut l = debug_layout();
        l.activate_edit_profile();
        assert_eq!(l.profile().name(), "Editing");
    }

    #[test]
    fn each_profile_keeps_its_panels() {
        let mut l = Layout::default();
        l.toggle(Pane::Memory);
        assert!(l.take_dirty());
        assert!(!l.take_dirty());
        l.move_to(Pane::Files, Place::Right, 0);
        l.activate_run_profile();
        assert!(l.take_dirty());
        assert!(l.is_open(Pane::Memory));
        assert_eq!(l.place_of(Pane::Files), Place::Left);
        l.toggle(Pane::Memory);
        l.set_active(0);
        assert!(l.is_open(Pane::Memory));
        assert_eq!(l.place_of(Pane::Files), Place::Right);
    }

    #[test]
    fn moving_panels() {
        let mut l = Layout::default();
        l.move_to(Pane::Cpu, Place::Left, 0);
        assert!(l.take_dirty());
        assert_eq!(l.placed(Place::Left), [Pane::Cpu, Pane::Files, Pane::Git]);
        assert!(!l.placed(Place::Right).contains(&Pane::Cpu));
        // In the same group, after the next icon (index before the move).
        l.move_to(Pane::Cpu, Place::Left, 2);
        assert_eq!(l.placed(Place::Left), [Pane::Files, Pane::Cpu, Pane::Git]);
        // At the same place: nothing changes.
        l.take_dirty();
        l.move_to(Pane::Cpu, Place::Left, 1);
        assert!(!l.take_dirty());
        l.move_to(Pane::Cpu, Place::Left, usize::MAX);
        assert_eq!(l.placed(Place::Left), [Pane::Files, Pane::Git, Pane::Cpu]);
        l.take_dirty();
        l.move_to(Pane::Cpu, Place::Left, usize::MAX);
        assert!(!l.take_dirty());
        l.move_to(Pane::Files, Place::Bottom, usize::MAX);
        assert_eq!(
            l.placed(Place::Bottom),
            [
                Pane::Compiler,
                Pane::Memory,
                Pane::History,
                Pane::Keyboard,
                Pane::Snapshots,
                Pane::DriveMemory,
                Pane::Files
            ]
        );
    }

    fn context(machine: Machine, drive_1541: bool) -> Context {
        Context {
            machine,
            drive_1541,
        }
    }

    #[test]
    fn panels_follow_the_hardware() {
        let shown = |machine, drive| {
            let mut l = Layout::default();
            l.set_context(context(machine, drive));
            let all = Place::ALL.map(|p| l.icons(p)).concat();
            [
                Pane::Sid,
                Pane::Vic,
                Pane::Ted,
                Pane::Screen80,
                Pane::DriveCpu,
                Pane::DriveDisasm,
                Pane::DriveMemory,
            ]
            .map(|p| all.contains(&p))
        };
        let (y, n) = (true, false);
        assert_eq!(shown(Machine::C64, false), [y, y, n, n, n, n, n]);
        assert_eq!(shown(Machine::C64, true), [y, y, n, n, y, y, y]);
        assert_eq!(shown(Machine::C128, true), [y, y, n, y, y, y, y]);
        assert_eq!(shown(Machine::C16, false), [n, n, y, n, n, n, n]);
        assert_eq!(shown(Machine::Plus4, true), [n, n, y, n, y, y, y]);
    }

    #[test]
    fn a_panel_comes_back_with_its_hardware() {
        let mut l = debug_layout();
        l.set_context(context(Machine::C64, true));
        l.set_open(Pane::DriveMemory, true);
        l.set_open(Pane::Sid, true);
        l.take_dirty();
        let saved = l.to_saved();
        l.set_context(context(Machine::Plus4, false));
        assert!(!l.is_open(Pane::DriveMemory));
        assert_eq!(l.docked(Place::Bottom), [Pane::Memory]);
        assert!(l.windows().is_empty());
        // Nothing is forgotten, nor written.
        assert!(!l.take_dirty());
        assert_eq!(l.to_saved(), saved);
        // Opened again meanwhile: still there once.
        l.set_open(Pane::Sid, true);
        assert_eq!(l.to_saved(), saved);
        l.set_context(context(Machine::C64, true));
        assert_eq!(l.docked(Place::Bottom), [Pane::Memory, Pane::DriveMemory]);
        assert_eq!(l.windows(), [Pane::Sid]);
    }

    #[test]
    fn dropping_an_icon_skips_the_hidden_ones() {
        let mut l = Layout::default();
        // Bottom: compiler, memory, history, keyboard, snapshots (and the
        // hidden 1541 memory). Right: the hidden TED is before the joystick.
        let joystick = l
            .icons(Place::Right)
            .iter()
            .position(|&p| p == Pane::Joystick)
            .unwrap();
        l.drop_at(Pane::Files, Place::Right, joystick);
        let right = l.icons(Place::Right);
        assert_eq!(right[joystick..joystick + 2], [Pane::Files, Pane::Joystick]);
        l.drop_at(Pane::Files, Place::Bottom, 5);
        assert_eq!(l.icons(Place::Bottom).last(), Some(&Pane::Files));
    }

    #[test]
    fn floating_panels() {
        let mut l = debug_layout();
        assert_eq!(l.docked(Place::Bottom), [Pane::Memory]);
        assert!(l.windows().is_empty());
        l.set_floating(Pane::Memory, true);
        assert!(l.docked(Place::Bottom).is_empty());
        assert_eq!(l.windows(), [Pane::Memory]);
        l.set_open(Pane::Sid, true);
        assert_eq!(l.windows(), [Pane::Memory, Pane::Sid]);
        l.set_floating(Pane::Sid, false);
        assert!(l.docked(Place::Right).contains(&Pane::Sid));
    }

    #[test]
    fn reset_profile() {
        let mut l = debug_layout();
        l.toggle(Pane::Cpu);
        l.move_to(Pane::Files, Place::Right, 0);
        l.reset_active();
        assert!(l.is_open(Pane::Cpu));
        assert_eq!(l.place_of(Pane::Files), Place::Left);
        assert!(l.profile().is_debug());
    }

    #[test]
    fn saved_round_trip() {
        let mut l = debug_layout();
        l.toggle(Pane::Stack);
        l.set_floating(Pane::Screen, true);
        l.move_to(Pane::Watches, Place::Bottom, 0);
        l.take_dirty();
        let back = Layout::from_saved(&l.to_saved());
        assert_eq!(back, l);
    }

    #[test]
    fn saved_profiles_are_repaired() {
        let s = |v: &[&str]| v.iter().map(|k| k.to_string()).collect::<Vec<_>>();
        let saved = Saved {
            profiles: vec![
                // An unknown profile: ignored.
                SavedProfile {
                    id: 4,
                    open: s(&["stack"]),
                    ..Default::default()
                },
                SavedProfile {
                    id: 2,
                    open: s(&["cpu", "zzz", "cpu"]),
                    left: s(&["memory", "files"]),
                    bottom: s(&["memory", "compiler"]),
                    ..Default::default()
                },
            ],
            active: Some(4),
        };
        let l = Layout::from_saved(&saved);
        assert_eq!(l.active_index(), EDIT);
        assert_eq!(l.profiles()[EDIT], default_profiles()[EDIT]);
        let d = &l.profiles()[DEBUG];
        assert_eq!(d.open, [Pane::Cpu]);
        assert_eq!(d.places[0], [Pane::Memory, Pane::Files, Pane::Git]);
        assert_eq!(
            d.places[2],
            [
                Pane::Compiler,
                Pane::History,
                Pane::Keyboard,
                Pane::Snapshots,
                Pane::DriveMemory
            ]
        );
        assert_eq!(d.places[1].len(), 14);
        // Panels missing from the saved bars float if they do by default.
        assert_eq!(
            d.floating,
            [
                Pane::Sid,
                Pane::Vic,
                Pane::Ted,
                Pane::Joystick,
                Pane::Screen80
            ]
        );
        assert_eq!(Layout::from_saved(&Saved::default()), Layout::default());
    }
}
