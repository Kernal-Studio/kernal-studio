//! Gutter of the text editor: Git strip, breakpoints, line numbers, fold arrows, and the
//! marks of folded blocks in the text.

use super::*;
use crate::build_marks::Mark;
use crate::folding::{Folding, LABEL_PADDING, Region};
use c64_toolchain::Severity;
use egui::text_edit::TextEditOutput;

/// Width of the strip of Git changes.
const GIT_WIDTH: f32 = 6.0;
/// Half height of the triangle of a deletion.
const DELETION_HEIGHT: f32 = 4.0;
const BREAKPOINT_COLOR: Color32 = Color32::from_rgb(0xe0, 0x40, 0x40);
const EXECUTION_COLOR: Color32 = Color32::from_rgb(0xe5, 0xc0, 0x40);

/// What the gutter shows, and its sizes.
pub(super) struct Gutter<'a> {
    pub(super) theme: &'a Theme,
    pub(super) font: &'a FontId,
    /// Lines with a breakpoint (from 1), and whether there is code there.
    pub(super) breakpoints: Vec<(usize, Option<bool>)>,
    /// Line being executed (from 1).
    pub(super) execution: Option<usize>,
    /// Blocks changed since the last commit.
    pub(super) hunks: &'a [Hunk],
    /// Errors and warnings of the last build.
    pub(super) marks: &'a [Mark],
    /// Change of each line.
    changes: Vec<Option<HunkKind>>,
    char_width: f32,
    dot_width: f32,
    fold_width: f32,
    width: f32,
}

/// What was clicked in the gutter (lines from 0, except `line`).
#[derive(Default)]
pub(super) struct GutterClick {
    /// Breakpoint to set or remove (line from 1).
    pub(super) line: Option<usize>,
    /// Changed block to show, and where.
    pub(super) hunk: Option<(Hunk, egui::Pos2)>,
    /// Header of the block to fold or unfold.
    pub(super) fold: Option<usize>,
}

/// Row of the text next to which the gutter is drawn.
struct GutterRow<'a> {
    /// Line, from 0.
    n: usize,
    row: &'a egui::epaint::text::PlacedRow,
    y: f32,
    h: f32,
}

impl<'a> Gutter<'a> {
    pub(super) fn new(
        ui: &Ui,
        theme: &'a Theme,
        font: &'a FontId,
        breakpoints: Vec<(usize, Option<bool>)>,
        execution: Option<usize>,
        hunks: &'a [Hunk],
        line_count: usize,
    ) -> Self {
        let digits = line_count.to_string().len().max(3) as f32;
        let char_width = ui.fonts_mut(|f| f.glyph_width(font, '0'));
        let dot_width = (font.size * 1.1).max(14.0);
        let fold_width = (font.size * 1.2).max(14.0);
        let mut changes = vec![None; line_count];
        for h in hunks.iter().filter(|h| h.kind() != HunkKind::Deleted) {
            for line in h.new.clone().filter(|&l| l < line_count) {
                changes[line] = Some(h.kind());
            }
        }
        Self {
            theme,
            font,
            breakpoints,
            execution,
            hunks,
            marks: &[],
            changes,
            char_width,
            dot_width,
            fold_width,
            // Git strip, breakpoint dot, line numbers, fold arrows.
            width: GIT_WIDTH + dot_width + digits * char_width + 4.0 + fold_width,
        }
    }

    pub(super) fn width(&self) -> f32 {
        self.width
    }

    /// Draws the gutter in `rect` along the lines shown by `output` (one line = one row:
    /// no automatic wrapping), and handles its clicks.
    pub(super) fn show(
        &self,
        ui: &Ui,
        rect: Rect,
        id: egui::Id,
        output: &TextEditOutput,
        folding: &Folding,
    ) -> GutterClick {
        // As high as the text: the height available before it is only that of the view, and
        // the lines below it would not answer to clicks.
        let text = output.response.response.rect;
        let rect = rect.with_max_y(text.bottom());
        let response = ui.interact(rect, id.with("gutter"), Sense::click());
        let pressed = response
            .clicked()
            .then(|| response.interact_pointer_pos())
            .flatten();
        let hover = response.hover_pos();
        let visible = ui.clip_rect().y_range();
        let mut click = GutterClick::default();
        let mut hovered = None;
        for (n, row) in output.galley.rows.iter().enumerate() {
            if folding.is_hidden(n) {
                continue;
            }
            let row = GutterRow {
                n,
                row,
                y: output.galley_pos.y + row.pos.y,
                h: row.rect().height().max(self.font.size),
            };
            // The triangle of a deletion goes a little beyond its line.
            if row.y + row.h + DELETION_HEIGHT < visible.min {
                continue;
            }
            if row.y - DELETION_HEIGHT > visible.max {
                break;
            }
            self.git_marks(ui, rect, &row, output.galley.rows.len(), hover);
            if self.execution == Some(n + 1) {
                let band = Rect::from_min_max(
                    egui::pos2(rect.left(), row.y),
                    egui::pos2(text.right(), row.y + row.h),
                );
                let [r, g, b, _] = EXECUTION_COLOR.to_array();
                ui.painter()
                    .rect_filled(band, 0.0, Color32::from_rgba_unmultiplied(r, g, b, 40));
            }
            let region = folding.region(n);
            // The marks of folded lines show on their header.
            let last = region
                .filter(|_| folding.is_folded(n))
                .map_or(n, |r| r.last);
            if self.line_number(ui, rect, &row, last)
                && hover.is_some_and(|p| row.contains(p.y) && self.on_number(rect, p))
            {
                hovered = Some(n..=last);
            }
            if let Some(region) = region
                && self.fold_marks(
                    ui,
                    rect,
                    id,
                    &row,
                    region,
                    hover,
                    output.galley_pos.x,
                    folding,
                )
            {
                click.fold = Some(n);
            }
            self.breakpoint_marks(ui, rect, &row);
            if let Some(p) = pressed.filter(|p| row.contains(p.y)) {
                self.clicked(rect, &row, p, region, &mut click);
            }
        }
        if let Some(lines) = hovered {
            response.on_hover_ui_at_pointer(|ui| {
                let marks = self.marks.iter().filter(|m| lines.contains(&m.line));
                crate::build_marks::messages(ui, marks);
            });
        }
        click
    }

    /// Number of a line, in a box of their colour if there are errors or warnings from this
    /// line to `last`. Returns whether there are.
    fn line_number(&self, ui: &Ui, rect: Rect, row: &GutterRow, last: usize) -> bool {
        let mark = self
            .marks
            .iter()
            .filter(|m| (row.n..=last).contains(&m.line))
            .max_by_key(|m| m.severity == Severity::Error);
        let at = egui::pos2(rect.right() - self.fold_width, row.y);
        let number = ui.painter().layout_no_wrap(
            (row.n + 1).to_string(),
            self.font.clone(),
            self.theme.editor(EditorColor::LineNumbers),
        );
        let size = number.size();
        let left = at - Vec2::new(size.x, 0.0);
        if let Some(mark) = mark {
            let color = mark.color();
            let area = Rect::from_min_size(left, Vec2::new(size.x, row.h));
            ui.painter().rect(
                area.expand2(Vec2::new(3.0, 0.0)),
                3.0,
                color.gamma_multiply(0.25),
                Stroke::new(1.0, color),
                egui::StrokeKind::Inside,
            );
            ui.painter()
                .galley_with_override_text_color(left, number, color);
        } else {
            ui.painter().galley(left, number, Color32::PLACEHOLDER);
        }
        mark.is_some()
    }

    /// Is `p` on the line numbers?
    fn on_number(&self, rect: Rect, p: egui::Pos2) -> bool {
        let left = rect.left() + GIT_WIDTH + self.dot_width;
        (left..rect.right() - self.fold_width).contains(&p.x)
    }

    /// A click on a fold arrow folds, in the Git strip on a changed block shows the branch
    /// version, elsewhere sets a breakpoint.
    fn clicked(
        &self,
        rect: Rect,
        row: &GutterRow,
        p: egui::Pos2,
        region: Option<Region>,
        click: &mut GutterClick,
    ) {
        if p.x >= rect.right() - self.fold_width {
            click.fold = region.map(|r| r.header);
            return;
        }
        match self
            .hunk_at(row.n, row.upper_half(p.y))
            .filter(|_| in_strip(rect, p))
        {
            Some(hunk) => click.hunk = Some((hunk.clone(), p)),
            None => click.line = Some(row.n + 1),
        }
    }

    /// Block under the pointer in the Git strip (line from 0): added or changed lines, or a
    /// deletion just above or below the line.
    fn hunk_at(&self, line: usize, upper: bool) -> Option<&Hunk> {
        let deleted = |s: usize| {
            self.hunks
                .iter()
                .find(|h| h.kind() == HunkKind::Deleted && h.new.start == s)
        };
        let (first, second) = if upper {
            (line, line + 1)
        } else {
            (line + 1, line)
        };
        self.hunks
            .iter()
            .find(|h| h.new.contains(&line))
            .or_else(|| deleted(first))
            .or_else(|| deleted(second))
    }

    /// Git changes: green strip (addition), blue (modification), red triangle (deletion).
    fn git_marks(
        &self,
        ui: &Ui,
        rect: Rect,
        row: &GutterRow,
        rows: usize,
        hover: Option<egui::Pos2>,
    ) {
        let (n, y, h) = (row.n, row.y, row.h);
        if let Some(Some(kind)) = self.changes.get(n) {
            let color = match kind {
                HunkKind::Added => Color32::from_rgb(0x60, 0xc0, 0x60),
                _ => Color32::from_rgb(0x50, 0x90, 0xe0),
            };
            let strip = Rect::from_min_max(
                egui::pos2(rect.left() + 1.0, y),
                egui::pos2(rect.left() + GIT_WIDTH - 1.0, y + h),
            );
            ui.painter().rect_filled(strip, 0.0, color);
        }
        for hunk in self.hunks.iter().filter(|h| h.kind() == HunkKind::Deleted) {
            let edge = match hunk.new.start {
                s if s == n => y,
                s if s == n + 1 && n + 1 == rows => y + h,
                _ => continue,
            };
            let x = rect.left();
            ui.painter().add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(x, edge - DELETION_HEIGHT),
                    egui::pos2(x + GIT_WIDTH + 1.0, edge),
                    egui::pos2(x, edge + DELETION_HEIGHT),
                ],
                Color32::from_rgb(0xe0, 0x50, 0x50),
                Stroke::NONE,
            ));
        }
        if let Some(p) = hover.filter(|&p| in_strip(rect, p) && row.contains(p.y))
            && self.hunk_at(n, row.upper_half(p.y)).is_some()
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }

    /// Arrow of a foldable block and, when it is folded, the mark after its header:
    /// description of a marked region in a box, or "…". Returns whether the mark was
    /// clicked, which unfolds.
    #[allow(clippy::too_many_arguments)]
    fn fold_marks(
        &self,
        ui: &Ui,
        rect: Rect,
        id: egui::Id,
        row: &GutterRow,
        region: Region,
        hover: Option<egui::Pos2>,
        text_left: f32,
        folding: &Folding,
    ) -> bool {
        let (n, y, h) = (row.n, row.y, row.h);
        let line_color = self.theme.editor(EditorColor::LineNumbers);
        let painter = ui.painter();
        let folded = folding.is_folded(n);
        let arrow = Rect::from_min_max(
            egui::pos2(rect.right() - self.fold_width, y),
            egui::pos2(rect.right(), y + h),
        );
        let hovered = hover.is_some_and(|p| arrow.contains(p));
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let color = if hovered || folded {
            self.theme.token(highlight::TokenKind::Text)
        } else {
            line_color
        };
        paint_fold_arrow(painter, arrow.center(), h * 0.2, folded, color);
        if !folded {
            return false;
        }
        let label = folding.label(n).map(|l| {
            let text =
                painter.layout_no_wrap(l.text.clone(), self.font.clone(), Color32::PLACEHOLDER);
            let x = row.row.pos.x + row.row.x_offset(l.marker.end.into()) - LABEL_PADDING;
            (text_left + x, text)
        });
        let mark = match &label {
            Some((left, text)) => Rect::from_min_size(
                egui::pos2(*left, y),
                Vec2::new(text.size().x + 2.0 * LABEL_PADDING, h),
            ),
            None => Rect::from_min_size(
                egui::pos2(
                    text_left + row.row.rect().right() + self.char_width,
                    y + h * 0.15,
                ),
                Vec2::new(self.char_width * 2.5, h * 0.7),
            ),
        };
        let r = ui
            .interact(mark, id.with(("fold", n)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tr!("Folded lines: {count}", count = region.hidden_lines()));
        let color = if r.hovered() { color } else { line_color };
        painter.rect_stroke(
            mark,
            if label.is_some() { 0.0 } else { 3.0 },
            Stroke::new(1.0, color),
            egui::StrokeKind::Inside,
        );
        if let Some((left, text)) = label {
            painter.galley(egui::pos2(left + LABEL_PADDING, y), text, color);
        } else {
            for dx in [-1.0, 0.0, 1.0] {
                let dot = mark.center() + Vec2::new(dx * mark.width() / 4.0, 0.0);
                painter.circle_filled(dot, 1.2, color);
            }
        }
        r.clicked()
    }

    /// Breakpoint dot (hollow without code on the line: never reached) and arrow of the line
    /// being executed.
    fn breakpoint_marks(&self, ui: &Ui, rect: Rect, row: &GutterRow) {
        let (line, h) = (row.n + 1, row.h);
        let center = egui::pos2(
            rect.left() + GIT_WIDTH + self.dot_width / 2.0,
            row.y + h / 2.0,
        );
        if let Some(&(_, resolved)) = self.breakpoints.iter().find(|(l, _)| *l == line) {
            if resolved == Some(false) {
                ui.painter()
                    .circle_stroke(center, h * 0.3, (1.5, BREAKPOINT_COLOR));
            } else {
                ui.painter()
                    .circle_filled(center, h * 0.3, BREAKPOINT_COLOR);
            }
        }
        if self.execution == Some(line) {
            crate::icons::paint_symbol(
                ui.painter(),
                Rect::from_center_size(center, Vec2::splat(h * 0.6)),
                crate::icons::Symbol::Play,
                EXECUTION_COLOR,
            );
        }
    }
}

impl GutterRow<'_> {
    fn contains(&self, y: f32) -> bool {
        y >= self.y && y < self.y + self.h
    }

    fn upper_half(&self, y: f32) -> bool {
        y < self.y + self.h / 2.0
    }
}

/// Is `p` in the strip of Git changes, a little wider than what is drawn?
fn in_strip(rect: Rect, p: egui::Pos2) -> bool {
    p.x < rect.left() + GIT_WIDTH + 2.0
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
