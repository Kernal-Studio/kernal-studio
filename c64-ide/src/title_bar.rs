//! Title bar of the main window drawn by the IDE
//! (`docs/decisions/0042-windows-and-title-bar.md`): menu, title, minimize,
//! maximize and close buttons, and what the frame of the system does
//! otherwise (moving and resizing the window, its outline).

use c64_i18n::tr;
use egui::viewport::ResizeDirection;
use egui::{
    Align2, Color32, Context, CursorIcon, Id, Order, PointerButton, Pos2, Rect, Sense, Stroke, Ui,
    ViewportCommand, pos2, vec2,
};

use crate::icons::{self, Symbol};
use crate::theme;

/// Can the IDE draw the title bar? Not on macOS, where the menus and the
/// window buttons have their own places.
pub const AVAILABLE: bool = !cfg!(target_os = "macos");

/// Width of a window button; its height is that of the bar.
const BUTTON_WIDTH: f32 = 42.0;
/// Side of the hamburger: whole pixels (see the SVG).
const ICON_SIZE: f32 = 20.0;
const HAMBURGER_BUTTON: egui::Vec2 = vec2(36.0, 26.0);
/// Least width of the menu it opens: only titles of submenus.
const MENU_WIDTH: f32 = 140.0;
/// Thickness of the edges that resize the window.
const EDGE: f32 = 5.0;
/// Length of the corners that resize it both ways.
const CORNER: f32 = 14.0;
/// Side of the application icon before its name: whole pixels (see the SVG).
const APP_ICON_SIZE: f32 = 16.0;
/// Space on both sides of that icon.
const APP_ICON_GAP: f32 = 6.0;
/// Below this width the title is not shown.
const MIN_TITLE: f32 = 60.0;
/// Red of the close button when hovered, the same in both palettes.
const CLOSE_RED: Color32 = Color32::from_rgb(0xc4, 0x2b, 0x1c);

pub struct TitleBar {
    /// Is the frame of the system removed now?
    integrated: bool,
    /// The window manager took the mouse to move or resize the window: egui
    /// must be told that the button was released.
    grabbed: bool,
}

fn is_maximized(ctx: &Context) -> bool {
    ctx.input(|i| i.viewport().maximized.unwrap_or(false))
}

pub fn is_fullscreen(ctx: &Context) -> bool {
    ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
}

/// The IDE on the whole screen, or back in its window.
pub fn toggle_fullscreen(ctx: &Context) {
    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!is_fullscreen(ctx)));
}

impl TitleBar {
    /// `integrated`: state the window was created with.
    pub fn new(integrated: bool) -> Self {
        TitleBar {
            integrated,
            grabbed: false,
        }
    }

    pub fn is_integrated(&self) -> bool {
        self.integrated
    }

    /// Removes or gives back the frame of the system when the setting changes.
    pub fn apply(&mut self, ctx: &Context, integrated: bool) {
        if self.integrated != integrated {
            self.integrated = integrated;
            ctx.send_viewport_cmd(ViewportCommand::Decorations(!integrated));
        }
    }

    /// To call with the events of each frame, before egui sees them. The
    /// window manager keeps the release of the button that started a move:
    /// without it, egui would believe it still down and ignore the next click.
    pub fn release_grab(&mut self, input: &mut egui::RawInput, pointer: Option<Pos2>) {
        if std::mem::take(&mut self.grabbed) {
            let release = egui::Event::PointerButton {
                pos: pointer.unwrap_or_default(),
                button: PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            };
            input.events.insert(0, release);
        }
    }

    /// Hands the mouse over to the window manager.
    fn grab(&mut self, ctx: &Context, command: ViewportCommand) {
        ctx.send_viewport_cmd(command);
        self.grabbed = true;
        ctx.request_repaint();
    }

    /// Rest of the bar, from the end of the menu (`left`) to the right edge
    /// of `bar`: title, empty space that moves the window, buttons. The icon
    /// of the application stands before its name `app`, the end of `title`.
    pub fn rest(&mut self, ui: &mut Ui, bar: Rect, left: f32, title: &str, app: &str) {
        let fullscreen = is_fullscreen(ui.ctx());
        let maximized = is_maximized(ui.ctx());
        // Middle button and double click.
        let resize = |ctx: &Context| {
            if fullscreen {
                toggle_fullscreen(ctx);
            } else {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
            }
        };
        let mut right = bar.right();
        let mut button = |ui: &mut Ui, symbol, name: &str, close: bool| {
            let rect = Rect::from_min_max(
                pos2(right - BUTTON_WIDTH, bar.top()),
                pos2(right, bar.bottom()),
            );
            right = rect.left();
            window_button(ui, rect, symbol, name, close)
        };
        if button(ui, Symbol::Cross, tr!("Close"), true) {
            // Unsaved files: asked by the frame that sees the request.
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
        let (symbol, name) = if fullscreen {
            (Symbol::Float, tr!("Exit full screen"))
        } else if maximized {
            (Symbol::Float, tr!("Restore"))
        } else {
            (Symbol::Maximize, tr!("Maximize"))
        };
        if button(ui, symbol, name, false) {
            resize(ui.ctx());
        }
        if button(ui, Symbol::Minus, tr!("Minimize"), false) {
            ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
        }

        let free = Rect::from_min_max(pos2(left, bar.top()), pos2(right, bar.bottom()));
        if !free.is_positive() {
            return;
        }
        let r = ui.interact(free, Id::unique("title-bar"), Sense::click_and_drag());
        if r.double_clicked() {
            resize(ui.ctx());
        } else if !fullscreen && r.drag_started_by(PointerButton::Primary) {
            self.grab(ui.ctx(), ViewportCommand::StartDrag);
        }

        let space = free.shrink2(vec2(12.0, 0.0));
        if space.width() < MIN_TITLE {
            return;
        }
        let color = if ui.input(|i| i.viewport().focused.unwrap_or(true)) {
            ui.visuals().text_color()
        } else {
            ui.visuals().weak_text_color()
        };
        let font = egui::TextStyle::Body.resolve(ui.style());
        let layout = |text: &str| {
            let mut job =
                egui::text::LayoutJob::simple_singleline(text.to_owned(), font.clone(), color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(space.width());
            ui.painter().layout_job(job)
        };
        let paint = |x: f32, text: std::sync::Arc<egui::Galley>| {
            let pos = Align2::LEFT_CENTER
                .anchor_size(pos2(x, bar.center().y), text.size())
                .min;
            ui.painter().galley(pos, text, color);
        };
        let before = layout(title.strip_suffix(app).unwrap_or(title).trim_end());
        let name = layout(app);
        let icon_width = APP_ICON_SIZE + APP_ICON_GAP;
        // Without file or project, the icon comes first.
        let icon_left = match before.size().x {
            0.0 => 0.0,
            width => width + APP_ICON_GAP,
        };
        let width = icon_left + icon_width + name.size().x;
        if !title.ends_with(app) || width > space.width() {
            // No room for the name: the file and the project matter more.
            let text = layout(title);
            paint(title_left(bar, space, text.size().x), text);
            return;
        }
        let x = title_left(bar, space, width);
        let icon_x = x + icon_left;
        paint(x, before);
        let icon = Rect::from_center_size(
            pos2(icon_x + APP_ICON_SIZE / 2.0, bar.center().y),
            vec2(APP_ICON_SIZE, APP_ICON_SIZE),
        );
        icons::paint_app_icon(ui.painter(), icon);
        paint(icon_x + icon_width, name);
    }

    /// Edges of a window without a system frame: outline and resizing. To
    /// call at the end of the frame.
    pub fn edges(&mut self, ctx: &Context) {
        if !self.integrated || is_maximized(ctx) || is_fullscreen(ctx) {
            return;
        }
        let window = ctx.viewport_rect();
        let stroke = Stroke::new(
            1.0,
            ctx.global_style()
                .visuals
                .widgets
                .noninteractive
                .bg_stroke
                .color,
        );
        ctx.layer_painter(egui::LayerId::new(
            Order::Foreground,
            Id::unique("window-outline"),
        ))
        .rect_stroke(window, 0.0, stroke, egui::StrokeKind::Inside);
        for (i, (rect, direction)) in grips(window).into_iter().enumerate() {
            // Above everything, dialogs included.
            egui::Area::new(Id::unique(("window-edge", i)))
                .order(Order::Tooltip)
                .fixed_pos(rect.min)
                .constrain(false)
                .show(ctx, |ui| {
                    let r = ui
                        .allocate_response(rect.size(), Sense::drag())
                        .on_hover_and_drag_cursor(cursor(direction));
                    if r.drag_started_by(PointerButton::Primary) {
                        self.grab(ctx, ViewportCommand::BeginResize(direction));
                    }
                });
        }
    }
}

/// Hamburger button, which opens the menus (File, Edit…) as submenus.
pub fn menu(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let menu = ui.scope(|ui| {
        // Grey, not the accent: as discreet as the bars.
        let w = &mut ui.visuals_mut().widgets;
        let fill = w.noninteractive.bg_stroke.color;
        for v in [&mut w.hovered, &mut w.active, &mut w.open] {
            v.weak_bg_fill = fill;
        }
        let button = egui::Button::new("").min_size(HAMBURGER_BUTTON);
        egui::containers::menu::MenuButton::from_button(button)
            .config(theme::menu_config())
            .ui(ui, |ui| {
                ui.set_min_width(MENU_WIDTH);
                add(ui);
            })
            .0
    });
    let r = menu.inner;
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr!("Menus")));
    let bars = Rect::from_center_size(r.rect.center(), vec2(ICON_SIZE, ICON_SIZE));
    icons::paint_hamburger(ui.painter(), bars, ui.visuals().text_color());
}

/// Left of a title `width` wide: centered in the bar, moved aside when the
/// menu or the buttons are in the way.
fn title_left(bar: Rect, space: Rect, width: f32) -> f32 {
    (bar.center().x - width / 2.0)
        .min(space.right() - width)
        .max(space.left())
}

/// Areas along the edges of the window that resize it.
fn grips(w: Rect) -> [(Rect, ResizeDirection); 8] {
    let area = |x0: f32, y0: f32, x1: f32, y1: f32| {
        Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1))
    };
    let (l, t, r, b) = (w.left(), w.top(), w.right(), w.bottom());
    use ResizeDirection as D;
    [
        (area(l + CORNER, t, r - CORNER, t + EDGE), D::North),
        (area(l + CORNER, b - EDGE, r - CORNER, b), D::South),
        (area(l, t + CORNER, l + EDGE, b - CORNER), D::West),
        (area(r - EDGE, t + CORNER, r, b - CORNER), D::East),
        // Small at the top: the close button and the menu are there.
        (area(l, t, l + CORNER, t + EDGE), D::NorthWest),
        (area(r - CORNER, t, r, t + EDGE), D::NorthEast),
        (area(l, b - CORNER, l + CORNER, b), D::SouthWest),
        (area(r - CORNER, b - CORNER, r, b), D::SouthEast),
    ]
}

fn cursor(direction: ResizeDirection) -> CursorIcon {
    match direction {
        ResizeDirection::North => CursorIcon::ResizeNorth,
        ResizeDirection::South => CursorIcon::ResizeSouth,
        ResizeDirection::East => CursorIcon::ResizeEast,
        ResizeDirection::West => CursorIcon::ResizeWest,
        ResizeDirection::NorthEast => CursorIcon::ResizeNorthEast,
        ResizeDirection::SouthEast => CursorIcon::ResizeSouthEast,
        ResizeDirection::NorthWest => CursorIcon::ResizeNorthWest,
        ResizeDirection::SouthWest => CursorIcon::ResizeSouthWest,
    }
}

fn window_button(ui: &mut Ui, rect: Rect, symbol: Symbol, name: &str, close: bool) -> bool {
    let r = ui.interact(
        rect,
        Id::unique(("window-button", symbol as u8)),
        Sense::click(),
    );
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let visuals = ui.visuals();
    let mut tint = visuals.widgets.inactive.fg_stroke.color;
    if r.hovered() {
        let fill = if close {
            tint = Color32::WHITE;
            CLOSE_RED
        } else {
            visuals.widgets.hovered.weak_bg_fill
        };
        ui.painter().rect_filled(rect, 0.0, fill);
    }
    let icon = Rect::from_center_size(rect.center(), vec2(14.0, 14.0));
    icons::paint_symbol(ui.painter(), icon, symbol, tint);
    r.on_hover_text(name).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_centered_unless_something_is_in_the_way() {
        let bar = Rect::from_min_max(pos2(0.0, 0.0), pos2(1000.0, 30.0));
        let space = |l, r| Rect::from_min_max(pos2(l, 0.0), pos2(r, 30.0));
        assert_eq!(title_left(bar, space(300.0, 870.0), 200.0), 400.0);
        assert_eq!(title_left(bar, space(450.0, 870.0), 200.0), 450.0);
        assert_eq!(title_left(bar, space(300.0, 550.0), 200.0), 350.0);
    }

    #[test]
    fn grips_stay_in_the_window_without_overlapping() {
        let w = Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 500.0));
        let grips = grips(w);
        for (i, (a, _)) in grips.iter().enumerate() {
            assert!(w.contains_rect(*a) && a.is_positive());
            for (b, _) in &grips[i + 1..] {
                assert!(!a.shrink(0.1).intersects(b.shrink(0.1)));
            }
        }
    }
}
