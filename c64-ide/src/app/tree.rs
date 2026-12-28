//! Files panel: tree of the project.

use super::*;

pub(super) struct TreeCtx<'a> {
    pub(super) main: Option<&'a Path>,
    pub(super) active: Option<&'a Path>,
    /// Files changed or new since the last commit.
    pub(super) git: &'a GitView,
}

/// What is dragged in the Files panel: a file or a folder.
pub(super) struct TreeDrag(pub(super) PathBuf);

impl IdeApp {
    pub(super) fn project_panel(&mut self, ui: &mut Ui) {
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
}

/// Fold mark of a folder or an asset in the Files panel: a plus when `state`
/// is folded, a minus when it is unfolded. The caller toggles `state` on a
/// click.
pub(super) fn fold_mark(ui: &mut Ui, state: &egui::collapsing_header::CollapsingState) -> Response {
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

/// Makes `response` accept a file or folder dragged from the Files panel,
/// to move it into `dir`: outlined in the accent colour while a valid
/// entry hovers it, `Action::Move` when it is dropped.
pub(super) fn drop_target(ui: &Ui, response: &Response, dir: &Path, actions: &mut Vec<Action>) {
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

/// Is the pointer in `rect`, with no window or popup between them?
pub(super) fn pointer_over(ui: &Ui, rect: Rect) -> bool {
    ui.ctx()
        .pointer_interact_pos()
        .is_some_and(|p| rect.contains(p) && ui.ctx().layer_id_at(p) == Some(ui.layer_id()))
}

/// Name of the entry dragged in the Files panel.
pub(super) fn tree_drag_ghost(ctx: &egui::Context) {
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
pub(super) fn drag_ghost(ctx: &egui::Context, name: String) {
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
pub(super) fn file_symbol(path: &Path) -> crate::icons::Symbol {
    use crate::icons::Symbol;
    match Language::from_path(path) {
        Language::KickAss | Language::Tass | Language::Acme => return Symbol::AsmFile,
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
pub(super) fn tree_file_row(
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

pub(super) fn show_tree(
    ui: &mut Ui,
    nodes: &[TreeNode],
    ctx: &TreeCtx<'_>,
    actions: &mut Vec<Action>,
) {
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
pub(super) fn show_file(
    ui: &mut Ui,
    node: &TreeNode,
    ctx: &TreeCtx<'_>,
    actions: &mut Vec<Action>,
) {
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
