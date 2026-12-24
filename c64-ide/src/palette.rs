//! A box shown over the IDE, at the top of the main window, in front of
//! everything (decision 0037). It closes with Escape or a click outside. The
//! search box (`finder.rs`, decision 0037) is shown in it.

use egui::{Align2, Id, Key, Modifiers, Ui};

pub enum Shown<T> {
    /// Still open; what the content returned.
    Open(T),
    /// Escape or a click outside: the caller closes it.
    Closed,
}

/// Distance from the top of the window.
const TOP: f32 = 56.0;
const MAX_WIDTH: f32 = 760.0;
const MARGIN: i8 = 10;
/// Part of the window's height the box may take at most.
const MAX_HEIGHT: f32 = 0.6;
/// Results a list in the box always has room for, whatever the window.
pub const MIN_ROWS: usize = 10;

/// Height for a list of results drawn next in the box: (smallest, largest).
/// The box stays within `MAX_HEIGHT` of the window, except that the list
/// always has room for `MIN_ROWS` rows.
pub fn list_height(ui: &Ui) -> (f32, f32) {
    let spacing = ui.spacing();
    let text = ui
        .text_style_height(&egui::TextStyle::Body)
        .max(ui.text_style_height(&egui::TextStyle::Monospace));
    let row = spacing
        .interact_size
        .y
        .max(text + 2.0 * spacing.button_padding.y)
        + spacing.item_spacing.y;
    let least = MIN_ROWS as f32 * row;
    // What the box already shows above the list, and its frame.
    let above = ui.cursor().top() - ui.min_rect().top();
    let frame = 2.0 * (f32::from(MARGIN) + ui.visuals().window_stroke.width);
    let most = ui.ctx().content_rect().height() * MAX_HEIGHT - above - frame;
    (least, most.max(least))
}

pub fn show<T>(ctx: &egui::Context, id: Id, add: impl FnOnce(&mut Ui) -> T) -> Shown<T> {
    let escape = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    let width = (ctx.content_rect().width() - 80.0).clamp(320.0, MAX_WIDTH);
    let area = egui::Area::new(id)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_TOP, [0.0, TOP])
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .inner_margin(MARGIN)
                .show(ui, |ui| {
                    ui.set_width(width);
                    // Otherwise the area keeps the height of its last frame.
                    ui.set_max_height(ctx.content_rect().height());
                    add(ui)
                })
                .inner
        });
    let outside = ctx.input(|i| {
        i.pointer.any_pressed()
            && i.pointer
                .interact_pos()
                .is_some_and(|p| !area.response.rect.contains(p))
    });
    if escape || outside {
        Shown::Closed
    } else {
        Shown::Open(area.inner)
    }
}
