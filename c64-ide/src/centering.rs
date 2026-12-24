//! Windows opened in the center (`docs/decisions/0042-windows-and-title-bar.md`):
//! the main window in the center of the screen, egui windows in the center of
//! the main window, file pickers attached to the main window.

use std::cell::RefCell;

use egui::{
    Area, AreaState, Context, Id, LayerId, Order, Pos2, Rect, Sense, Vec2, ViewportCommand, Window,
};

/// Frames during which a window that opens is kept in the center: its final
/// size is only known after the first ones.
const SETTLE_FRAMES: u8 = 4;

type Attach = Box<dyn Fn(rfd::FileDialog) -> rfd::FileDialog>;

thread_local! {
    /// Attaches a file picker to the main window.
    static ATTACH: RefCell<Option<Attach>> = const { RefCell::new(None) };
}

fn screen_id() -> Id {
    Id::unique("centering-screen")
}

/// To call at each frame of the main window: notes the screen it is on and,
/// at startup, centers it there.
pub fn update_main_window(ctx: &Context, frame: &eframe::Frame) {
    let Some(window) = frame.winit_window() else {
        return;
    };
    if let Some(monitor) = window.current_monitor() {
        let (pos, size) = (monitor.position(), monitor.size());
        let pixels = Rect::from_min_size(
            Pos2::new(pos.x as f32, pos.y as f32),
            Vec2::new(size.width as f32, size.height as f32),
        );
        if pixels.is_positive() {
            let screen = pixels / ctx.pixels_per_point();
            ctx.data_mut(|d| d.insert_temp(screen_id(), screen));
        }
    }

    let first = ATTACH.with_borrow(|a| a.is_none());
    if !first {
        return;
    }
    // Weak: the window must not outlive the application.
    let weak = std::sync::Arc::downgrade(window);
    ATTACH.set(Some(Box::new(move |dialog| match weak.upgrade() {
        Some(w) => dialog.set_parent(&*w),
        None => dialog,
    })));
    let filling = window.is_maximized()
        || window.fullscreen().is_some()
        || ctx.input(|i| i.viewport().maximized == Some(true));
    let size = window.outer_size();
    let size = Vec2::new(size.width as f32, size.height as f32) / ctx.pixels_per_point();
    if !filling && let Some(pos) = on_screen(ctx, size) {
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
    }
}

/// Position that centers the main window, of this size, on its screen; `None` if the screen is unknown.
fn on_screen(ctx: &Context, size: Vec2) -> Option<Pos2> {
    ctx.data(|d| d.get_temp::<Rect>(screen_id()))
        .map(|screen| centered_pos(screen, size))
}

/// Top left corner of a centered window; one that is too large keeps its
/// title bar visible.
fn centered_pos(area: Rect, size: Vec2) -> Pos2 {
    (area.center() - size / 2.0).max(area.min)
}

/// File picker attached to the main window: the desktop centers it there.
pub fn file_dialog() -> rfd::FileDialog {
    let dialog = rfd::FileDialog::new();
    ATTACH.with_borrow(|a| match a {
        Some(attach) => attach(dialog),
        None => dialog,
    })
}

/// Was the egui window shown on the previous frame?
pub fn was_shown(ctx: &Context, id: Id) -> bool {
    ctx.memory(|m| {
        m.areas()
            .visible_last_frame(&LayerId::new(Order::Middle, id))
    })
}

/// Gives its `id` to an egui window, and centers it in the main window when
/// it is `opening` or has never been placed. It can then be moved freely.
pub fn window<'a>(ctx: &Context, id: Id, opening: bool, window: Window<'a>) -> Window<'a> {
    let window = window.id(id);
    let state = AreaState::load(ctx, id);
    let key = id.with("centering");
    let left = if opening || state.is_none() {
        SETTLE_FRAMES
    } else {
        ctx.data(|d| d.get_temp(key)).unwrap_or(0)
    };
    if left == 0 {
        return window;
    }
    ctx.data_mut(|d| d.insert_temp(key, left - 1));
    ctx.request_repaint();
    // Not with a pivot: egui resizes a window badly when its pivot is not
    // the top left corner.
    let size = state.and_then(|s| s.size).unwrap_or_default();
    window.current_pos(centered_pos(ctx.content_rect(), size))
}

/// To call at each frame a window is shown, before it: puts it in front of
/// the others and keeps the pointer and the keyboard from what is behind,
/// without dimming it.
pub fn block_behind(ctx: &Context, window: LayerId) {
    let area = ctx.content_rect();
    // Invisible; takes the clicks (the modal layer only keeps the keyboard).
    let backdrop = Area::new(window.id.with("backdrop"))
        .order(window.order)
        .fixed_pos(area.min)
        .show(ctx, |ui| {
            ui.allocate_response(area.size(), Sense::click_and_drag())
        })
        .response
        .layer_id;
    ctx.move_to_top(backdrop);
    // A sublayer, always in front of its parent: egui otherwise keeps the
    // relative order of the two, even from one session to the next, and the
    // backdrop could cover the window.
    ctx.set_sublayer(backdrop, window);
    ctx.memory_mut(|m| m.set_modal_layer(window));
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect {
        min: Pos2::ZERO,
        max: Pos2::new(1400.0, 900.0),
    };

    /// Runs a few frames with a window; returns its rectangle.
    fn frames(ctx: &Context, id: Id, keep: bool, moved: Option<Pos2>) -> Rect {
        let mut rect = Rect::NOTHING;
        for _ in 0..8 {
            let input = egui::RawInput {
                screen_rect: Some(SCREEN),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let ctx = ui.ctx();
                let opening = !keep && !was_shown(ctx, id);
                let mut w = window(ctx, id, opening, Window::new("Test"));
                if let Some(pos) = moved {
                    w = w.current_pos(pos);
                }
                let shown = w.show(ctx, |ui| ui.allocate_space(Vec2::new(300.0, 200.0)));
                rect = shown.unwrap().response.rect;
            });
            output.textures_delta.clear();
        }
        rect
    }

    fn close(ctx: &Context) {
        for _ in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
            output.textures_delta.clear();
        }
    }

    fn is_centered(r: Rect) -> bool {
        (r.center() - SCREEN.center()).length() < 2.0
    }

    #[test]
    fn egui_windows_open_in_the_center() {
        let ctx = Context::default();
        let id = Id::unique("test-window");
        assert!(is_centered(frames(&ctx, id, false, None)));
        // Moved: it stays where it was put…
        let aside = Pos2::new(40.0, 50.0);
        frames(&ctx, id, false, Some(aside));
        assert_eq!(frames(&ctx, id, false, None).min, aside);
        // …until it is opened again.
        close(&ctx);
        assert!(is_centered(frames(&ctx, id, false, None)));
    }

    #[test]
    fn kept_position_of_a_restored_window() {
        let ctx = Context::default();
        let id = Id::unique("test-window");
        assert!(is_centered(frames(&ctx, id, true, None)));
        let aside = Pos2::new(40.0, 50.0);
        frames(&ctx, id, true, Some(aside));
        close(&ctx);
        assert_eq!(frames(&ctx, id, true, None).min, aside);
    }

    #[test]
    fn blocking_window_stays_in_front_of_its_backdrop() {
        let ctx = Context::default();
        let id = Id::unique("test-window");
        let layer = LayerId::new(Order::Middle, id);
        // Known to egui before its backdrop, as in a saved session.
        let inside = frames(&ctx, id, false, None).center();
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(SCREEN),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let ctx = ui.ctx();
                block_behind(ctx, layer);
                window(ctx, id, false, Window::new("Test"))
                    .show(ctx, |ui| ui.allocate_space(Vec2::new(300.0, 200.0)));
            });
            output.textures_delta.clear();
        }
        // Real order: `Context::layer_id_at` answers the modal layer anyway.
        let front = |pos| ctx.memory(|m| m.areas().layer_id_at(pos, &Default::default()));
        assert_eq!(front(inside), Some(layer));
        // Beside the window: the backdrop, not what is behind.
        let beside = front(Pos2::new(5.0, 5.0)).unwrap();
        assert_eq!(beside.id, id.with("backdrop"));
    }

    #[test]
    fn second_screen_and_large_window() {
        let screen = Rect::from_min_size(Pos2::new(1920.0, 0.0), Vec2::new(1280.0, 1024.0));
        assert_eq!(
            centered_pos(screen, Vec2::new(1000.0, 624.0)),
            Pos2::new(2060.0, 200.0)
        );
        assert_eq!(centered_pos(screen, Vec2::new(1400.0, 1100.0)), screen.min);
    }
}
