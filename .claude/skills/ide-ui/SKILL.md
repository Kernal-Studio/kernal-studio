---
name: ide-ui
description: Map of the Kernal Studio IDE shell and look (crate c64-ide, src/) - app.rs (IdeApp, frame loop, menus, shortcuts, tabs, dialogs, status bar, Files panel, links to threads), areas.rs (split editor view), session.rs, layout.rs (panels, side bars, profiles), toolbar.rs, menu.rs + commands.rs + finder.rs + palette.rs (menus, Ctrl+Space search box), title_bar.rs, icons.rs + assets/icons/*.svg, theme.rs + theme_ui.rs, fonts.rs, centering.rs, new_file.rs, about_ui.rs + version.rs. Settings and c64.toml are in `settings-config`, text editor internals in `code-editor`. Use when asked to add or change a menu item, shortcut, toolbar button or group, panel (Pane), icon, dialog or window, theme colour, font, status message, tab, area, profile, title bar, welcome screen or window layout; in French "ajoute un bouton / un menu / un raccourci / un panneau / une icône / une fenêtre / une couleur de thème", "barre d'outils", "barre latérale", "barre de titre", "plein écran", "palette de commandes", "recherche partout", "vue découpée", "arborescence du projet", "écran d'accueil", "message d'erreur à l'utilisateur". Names - IdeApp, Action, Dialog, Guarded, Pane, Place, Profile, Layout, Context, Areas, Session, ToolbarGroup, Item, Menu, Listing, Finder, Icon, Symbol, SVG_FILES, Look, Theme, UiColor, EDITOR_SLOTS, Fonts, TitleBar, handle_shortcuts, pane_body.
---

# IDE shell and look (c64-ide)

All paths below are relative to `c64-ide/src/` unless they start with `assets/`, `docs/`, `c64-i18n/`. egui/eframe 0.38
(new API: `egui::Panel::top(..)`, `egui::MenuBar`, `egui::Button::selectable`, `ui.close()`). Rules from CLAUDE.md apply:
English everywhere, every user-visible text through `tr!`/`tr_noop!` + a French entry (see skill `translate`).

## Map

| File | Role |
|---|---|
| `main.rs` | `fn main`: `--config <c64.toml>` and a project folder or a file (`IdeApp::open_argument`, decision 0003), language (`c64_i18n::set_lang`), window options (icon from `icons::app_icon(256)`, 1400x900, min 800x500), `eframe::run_native` -> `app::IdeApp::new`. Declares every `mod` (a new file needs a `mod x;` line here). |
| `app.rs` | `IdeApp` (state), `new`, look and fonts, and the frame `impl eframe::App for IdeApp { fn ui }` with its steps `build_finished`, `panels`, `settings_saved`. The methods of `IdeApp` are in the modules below, which are its children (`use super::*`, `pub(super)`). No unit tests. "`app.rs`" alone in the skills stands for all of them. |
| `app/actions.rs` | `Action`, `Guarded`, `apply_actions`, `apply_emu_actions`, `request`/`run_guarded` (unsaved changes) |
| `app/menus.rs`, `app/toolbar.rs`, `app/shortcuts.rs` | `menus`, `emulator_menu`, `menu_bar`, context menus of the Files panel; `toolbar`; `SC_*` constants and `handle_shortcuts` |
| `app/tabs.rs`, `app/panes.rs`, `app/tree.rs`, `app/dialogs.rs` | Areas, tabs, welcome screen; panels (`dock`, `pane_body`, `pane_windows`) and status bar; Files panel; `Dialog` and `dialogs` |
| `app/projects.rs`, `app/view_state.rs`, `app/files.rs` | Open, build, close a project, its machine settings; `.c64/session.toml` and saved folds; read, save, watch, rename, move, delete files |
| `app/editor.rs`, `app/gutter.rs`, `app/links.rs`, `app/search.rs`, `app/help.rs`, `app/debug.rs` | Text editor (skill `code-editor`), its gutter, definitions and addresses, find/replace/folds, documentation tabs, breakpoints/steps/watches/history |
| `areas.rs` | Areas of the editor view (decision 0040): `Areas` = binary tree of cuts (`Axis`, ratio) with `Area {id, tabs: DocIds, active}` leaves and one `focused`; `show`, `split`, `move_tab`, `close`, `holder`, `rects` (areas + `Divider`s), `drag`. No drawing, unit tests. |
| `session.rs` | View of a project in `.c64/session.toml` (decision 0040): `Session { view: Shape<SavedArea> }`, `SavedTab` (file or documentation page, cursor, scroll). In app.rs: `restore_session` (from `open_project`), `save_session` (project or window closed), `watch_session` (every second). `Areas::shape`/`restore` convert the tree. A new state to keep per tab = an optional field of `SavedTab`, filled in `saved_tab`, applied in `restore_area`/`restore_place`. |
| `layout.rs` | `Pane` (22 panels), `Context` (machine, `drive_1541`: which panels exist), `Place` (Left/Right/Bottom), `Profile`, `Layout` (profiles + active + dirty flag), `SavedProfile`/`Saved` (c64.toml form), `left_bar`/`right_bar` (icon bars, drag and drop), `pane_header`, `move_menu`. |
| `toolbar.rs` | `ToolbarGroup` enum (key/title/description) only. The buttons themselves are drawn in `IdeApp::toolbar` (app/toolbar.rs). |
| `icons.rs` | SVG embedding (`SVG_FILES`), `Icon` enum (toolbar), `Kind` (tint rule), `button`/`toggle`, `Symbol` (every small picture inside the UI: buttons, menu items, labels, window titles; decision 0044) with `symbol_button` (square, frame only on hover: panel headers, list rows), `symbol_toggle` (on/off option as an icon, name in the tooltip), `tool_button`/`tool_menu`/`tool_popup` (box that stays open)/`tool_arrow` (tool rows of the asset editors, decision 0045), `symbol`/`symbol_image`/`symbol_image_sized` (an `egui::Image` to put in atoms: `Button::new((image, text))`, `selected_text`, `Window::new`, `hint_text`), `symbol_label` (check/cross + coloured text), `paint_symbol`, `pane_image`, `paint`, `paint_pane`, `git_state`, `app_icon`. Icons live in `assets/icons/*.svg` (repo root, not in src). |
| `theme.rs` | Interface look: `Look { mode: Mode, accent }`, `ACCENTS`, fixed `DARK`/`LIGHT` palettes (private `UiColor`), `visuals`, `apply_ui`, `success_color`, spacing and menu helpers. Editor themes: `Theme`, `EditorColor`/`EDITOR_SLOTS`, `EDITOR_BUILTINS`, `builtins`, `default_theme`, user theme files (`load_user`, `save_user`, `import`). |
| `theme_ui.rs` | `ThemeEditor`: the Editor theme Settings page (picker per slot, hex field, import/save/delete user theme). Loops over `EDITOR_SLOTS`: nothing to edit there for a new slot. The Interface page (palette + accent) is `SettingsWindow::interface_page` in settings_ui.rs. |
| `title_bar.rs` | Title bar drawn by the IDE (decision 0042): `menu` (only with `Look::hamburger_menu`: hamburger button holding `IdeApp::menus` as submenus; by default the plain menus, without hamburger) and `TitleBar::rest` (title with the application icon before its name, buttons) called by `IdeApp::menu_bar`, `edges` (outline and resize grips, end of the frame), `apply` (from `apply_ui_theme`, when `Look::integrated_title_bar` changes). `AVAILABLE` is false on macOS. Also `toggle_fullscreen`/`is_fullscreen` (View ▸ Full screen). |
| `centering.rs` | `update_main_window` (per frame), `window` (centre an egui window when opened), `was_shown`, `file_dialog` (rfd attached to the main window), `block_behind` (window that blocks the IDE without dimming it). |
| `fonts.rs` | Fonts of the editor and of the documentation (decision 0043): `Fonts { editor, docs: TextFont { family, size } }` (sizes 8 to 40; defaults Hack 14, Ubuntu 13), `install`, `editor_family()`, `docs_family()`, `set_docs_style`, `families(ctx)` (system fonts, listed in a thread). Applied by `IdeApp::apply_fonts`; stored by `config::write_fonts`. |
| `program_ui.rs` | `read` (PRG/D64/G64/T64/TAP/CRT -> `Loaded`), `ProgramPicker` + `Outcome`: model of a self-contained modal (`show(ctx, ..) -> Outcome`). |
| `settings_ui.rs`, `config.rs`, `project_settings_ui.rs` | Settings window (egui window that blocks the IDE behind it, decision 0005), `c64.toml` read/write, project settings modal: see skill `settings-config`. |
| `crt.rs` + `crt.wgsl` | CRT effect (decision 0051): `Crt` settings, `Picture` (picture of an emulated screen, drawn plain or through a wgpu paint callback), `init` called by `IdeApp::new`; example to follow for any custom shader |
| `emu_ui/full_screen.rs` | Emulated screen alone in full screen (Ctrl+Shift+M, decision 0051): `EmuView::toggle_full_screen`, `watch_full_screen`, `full_screen_ui`, drawn instead of `panels` and `pane_windows` |
| `emu_ui.rs` / `emulator.rs` | `EmuView` (UI side of the emulator, panel bodies: `cpu_section`, `screen_panel`, `memory_panel`...) / `Emulator` thread, `Command`, `Snapshot`. |
| `compile.rs` | `CompilePanel`: background build thread + Compiler output panel. |
| `palette.rs` | Box over the IDE (decision 0037): `show(ctx, id, add) -> Shown::{Open(T), Closed}`, `list_height(ui) -> (least, most)` for a scrolled list in it (box at most 60% of the window, room for `MIN_ROWS` = 10 rows) (`egui::Area` in front at the top, popup frame, closes on Escape or a click outside). Used by the search box (`finder.rs`, field `finder` of `IdeApp`); shortcuts are off while it is open. |
| `menu.rs` | Menus written once (decision 0037): `Menu::draw(ui)` draws the menu bar, `Menu::list(&mut Listing)` lists every command for the search box, `Listing::run(i)` runs entry `i` through the same code. `Item::new(label).keys(SC_X).enabled(..).hover(..).disabled_hover(..).mark(Mark, on).pic(Pic::Symbol/Pane)`; `m.item(item) -> bool`, `submenu`, `submenu_if` (disabled with reason), `submenu_marked`, `separator`, `heading` (becomes part of the palette path), `note`/`ui` (drawn only), `only_listed` (search box only: the panels, whose buttons are in the side bars). |
| `new_file.rs` | `FileKind` (BASIC, assembly, sprites, font, bitmap, music; decision 0006): title, symbol, default name, extension. Used by `new_file_menu` in app.rs (File > New file, context menu of the folders, and the New file icon above the project tree, opened with `theme::drop_down(&response, ..)`); `Action::NewFileDialog { dir, kind }` opens the name dialog. A new kind is added there only. |
| `commands.rs` | Commands of the search box (decision 0037): `matches(entries, query)` (all words, accents/case ignored, label before path, enabled first), `row(ui, entry, selected)`. |
| `finder.rs` | Search box (decision 0037; Ctrl+Space, View > Search everywhere…): `Finder` (`open(tab, query)`, `show(ctx, entries, docs, root) -> Outcome::{Run, Open, ReplaceAll, Doc, Close}`, `code: ProjectSearch`), `Tab::{All, Commands, Code, Docs}` cycled by Tab/Shift+Tab (field has `lock_focus`). App side: `open_finder(ctx, tab, replacing)`, `Action::Search(tab)`, `IdeApp::finder` lists the menus each frame and runs a chosen command with `Listing::run`. |
| `about_ui.rs`, `version.rs` | Help ▸ About Kernal Studio (`AboutWindow`, egui window shown next to the calculator; version, licence, links, "Check for updates" in a thread) and the version of the build (`VERSION`, `COMMIT`, `RELEASE`, `text()`, `Version` ordering, `check()` asking GitHub `/releases/latest` of `REPOSITORY`; decision 0004). `show` returns an `AboutEvent` (restart, option changed). |
| `update.rs` | Installs a newer release from the About window (decision 0004): `Program::running()` (AppImage, Windows, macOS application, or `None`), `package_name` (**must match the names given by `packaging/`**), `start` (download, SHA-256, replacement, in a thread), `clean`, `restart_at_exit`/`restart_if_asked` (called by `main.rs`; `Guarded::Restart` in app.rs). |
| `launcher.rs` | Launcher, icon and file types of the AppImage in the applications menu (decision 0003): `Launcher::running()` (`None` outside an AppImage), `state`, `install`, `remove`, `follow` (each start). Offered once by `Dialog::AddLauncher` (`IdeApp::start_launcher`), then Settings ▸ Applications menu. To try it without a package: `APPDIR=<folder of the program> APPIMAGE=<any file>`. |
| `git_ui.rs`, `help_ui.rs`, `calc.rs`, `find.rs`, `asset_ui.rs` | Git panel (`GitView`, `GitEvent`), documentation tabs (`HelpTab`, decision 0049), Calculator (egui window), find bar, asset editors in tabs. Editor text internals: skill `code-editor`; asset editors: skill `asset-editors`. |
| `project_search.rs` | Code tab of the search box (decision 0037): `ProjectSearch` (`load`, `search`, `keys`, `contents`), `replace_lines`, at most `MAX_RESULTS` = 2000. |
| Other panel bodies | `snapshots_ui.rs`, `rewind.rs`, `keyboard_ui.rs`, `joystick.rs`, `project_joystick.rs`, `drive_ui.rs`: skills `emulation-core`, `peripherals`; `sid_ui.rs`, `vic_ui.rs`, `ted_ui.rs`, `breakpoints.rs`: skill `debugger`; `saved_folds.rs`, `definition.rs`: skill `code-editor`. |

### IdeApp fields (app.rs), by group
- Project: `project: Option<Project>`, `tree: Vec<TreeNode>`, `recent`, `pending_open`, `watches`, `bps: Breakpoints`.
- Tabs: `docs: Vec<Document>` (a tab = `Document`; sprite/font/bitmap/music tabs have `doc.asset = Some(AssetEditor)` and an empty text, documentation tabs `doc.help = Some(HelpTab)` and an empty path), `areas: Areas` (the tabs: each area lists `Document::id`s; one document can be in several areas), `active()` (index in `docs` of the document shown in the focused area), `cursor`, `focus_editor`, `pending_goto`, `pending_select`, `find: FindBar`, `hover`, `hunk_popup`, `folds` (saved folds), `session` (last view written), `back` (places left by go to definition). Use `active_text()` (not `active`) for anything about text (decision 0045), `active_file()` for anything about a file (not the documentation).
- Deferred work: `actions: Vec<Action>` (IDE actions), `emu_actions: Vec<EmuAction>` (actions needing dialogs/status), `git_events: Vec<GitEvent>`.
- Modal: `dialog: Option<Dialog>` (one at a time), `status: Option<(String, bool)>` (text, is_error).
- Emulator: `emu: EmuView` (owns the emulator thread), `last_idle`, `last_stop_id`, `screen_seen`, `chargen`, `snapshots`, `rewinding`; SID model: `default_sid`, `apply_sid_model`, `choose_sid_model` (decision 0010).
- Windows/panels: `layout: layout::Layout`, `shown_windows`, `settings: SettingsWindow`, `help: help_ui::Docs` (the manuals; the documentation tabs are in `docs`), `calc: CalcWindow`, `compile: CompilePanel`, `git: GitView`, `finder: Finder`, `about: AboutWindow`, `title_bar: TitleBar`.
- Look: `look: theme::Look` and `editor_theme` (from c64.toml), `applied_ui` (look last applied to egui), `fonts`/`applied_fonts`, `toolbar_hidden: Vec<ToolbarGroup>`, `font_size`, `title`, `allow_quit`.
- `IdeApp::new` reads config (`config::read_theme`, `read_toolbar_hidden`, `read_video`, `read_recent`, `read_layout`, `read_tab_width`), loads CHARGEN, reopens the last project, then `apply_video` (C64 on the project's standard).
- Video standard (decision 0011): `default_video` field; `project_video()` (project's, else default), `machine_video()` (from the snapshot), `apply_video()` (also sends the project's `SetMachine`, `SetTedRam`, `Use1551`); Emulator > "Switch to NTSC/PAL" and the Video toolbar group (one text button, hidden by default) send `Command::SetVideoStandard(other)`; the status bar always ends with the machine's standard (warning colour when it is not the project's). Emulator menu ends with SID (6581/8580) and VIC-II (generation, ticks showing `VicModel::chip(machine_video())`, `EmuView::set_vic_model` sends `Command::VicModel` and writes `c64.toml`; the tick reads `snap.vic_model`, decision 0008).

## How it works

### The frame: `impl eframe::App for IdeApp { fn ui }` (app.rs), in this order
1. `centering::update_main_window`; `apply_ui_theme` (applies `shown_themes().0` if changed), `apply_fonts`, language of the open documents for the machine. (`raw_input_hook`, before the frame: `title_bar.release_grab`.)
2. Window close request -> `save_assets()`; if dirty docs: cancel close, `dialog = Dialog::Unsaved(Guarded::Quit)`.
3. `handle_shortcuts` **only if `!is_blocked()`** (no `dialog`, Settings closed) **and the search box is closed**.
4. `emu.update(now)` (copies the emulator snapshot; may return a status message), `layout::set_machine` + `layout.set_context(emu.context())`, `follow_execution` (switch profile on stop/idle, jump to the stopped line via `Action::GotoLine`), `emu.take_debug_request` -> `layout.activate_run_profile`, `take_launch_request` -> open `Pane::Screen` (and `Screen80` on a C128).
5. `git.tick`, `watch_disk` (decision 0038: every second, tree and open tabs compared with the disk), `git.take_head_changed` -> `after_head_change`, `compile.poll()` (build finished: status, open Compiler panel on failure, symbols/debug info to `emu`/`bps`, `Command::RunPrg` if `run_after`).
6. Panels, outer to inner: `Panel::top("menu")` -> `menu_bar`; `Panel::top("toolbar")` -> `toolbar`; `Panel::bottom("status")` -> `status_bar`; `Panel::left("activity-left")`/`right("activity-right")` (40 px icon bars, `layout::left_bar/right_bar`, with badges for Compiler/Git); docks `dock-left`/`dock-right`/`dock-bottom` (ids contain the profile id, only if `layout.docked(place)` is non-empty) -> `dock`; `CentralPanel`: `areas_view` (a press focuses its area, then `area` for each: `tabs_bar` + `editor(ui, area)`, then the dividers), `area` showing `welcome` when there is no project and no tab (buttons + `recent_list`, decision 0006).
7. `pane_windows` (floating panels as `egui::Window` through `centering::window`), `stop_if_screen_closed`, what the emulator must publish for the open panels (`hide_joystick_panel`, `set_sid_scope`, `set_drive_debug`, `set_vdc_screen`, `set_history`…), persist layout if `layout.take_dirty()` (`config::write_layout`), `calc.show`, `about.show`, `finder`, `settings.show` (returns `saved`, applied live: skill `settings-config`), `help.update` (reads the packs), `hover_popup`, `show_hunk_popup`, `dialogs(ctx)`, `title_bar.edges`.
8. Drain `git_events`, then `emu_actions` (file dialogs via `emu.*_dialog()`), then `apply_actions` (every `Action`), `sync_breakpoints`, `sync_folds`, `save_session` (window closing) or `watch_session`, `update_title`.

Invariant: UI code never does the work directly when it needs `&mut self` elsewhere or may open a dialog: it **pushes an `Action`/`EmuAction`/`GitEvent`** and the end of the frame applies it. Unsaved-changes protection: actions that lose edits go through `request(ctx, Guarded::X)` -> `Dialog::Unsaved` -> `run_guarded`.

### Panels and profiles (layout.rs + app.rs)
- A `Pane` has a place (`Place`), is open/closed and docked/floating, **per profile**. Defaults: `Pane::default_place` (Files/Git left; Compiler/Memory/History/Keyboard/Snapshots/DriveMemory bottom; rest right), `default_profiles()` (exactly two, decision 0041: "Editing" id 1 / index `EDIT`, "Debugging" id 2 / index `DEBUG`; `Profile::name()` translates by id, `is_debug()`; no user profiles). Open at first: Editing = Files, Git, Compiler; Debugging = Screen, Cpu, Disasm, Breakpoints, Watches, Memory. `Profile::floating` default `[Sid, Vic, Ted, Joystick, Screen80]` (`Screen80` = the 80-column screen of a C128, decision 0021: opened with the C64 screen on launch when the machine is a C128; `EmuView::set_vdc_screen` asks the emulator for its picture only while it is open).
- Body of every panel, docked or in a window: `IdeApp::pane_body(ui, pane, now)` (one `match`, exhaustive). Docked: `dock` + `pane` (= `layout::pane_header` + `pane_body`); floating: `pane_windows` (the pin that docks it again is in the title bar, left of the close button: `layout::title_button`, laid over the bar after `show`, with `title_button_room` at the end of the title). Sizes/positions are egui memory keyed by `layout.egui_id(..)` / `("dock", profile_id, pane.key())`.
- Panels of absent hardware are not shown (decision 0041): `Pane::exists(Context)` is the rule (Sid/Vic not on a C16/Plus4, Ted only there, Screen80 on a C128, Drive* with a 1541 switched on), `Layout::set_context` is called each frame with `EmuView::context()`; `is_open`, `icons(place)`, `docked`, `windows` leave them out, the profiles keep them. A new panel about a chip or a peripheral gets its condition there, not a message in its body.
- Saved in `[ide]` `profile` + `[[ide.profiles]]` (`SavedProfile`, matched by id; other ids ignored): unknown pane keys ignored, panes missing from the three bars get their default place back (so adding a `Pane` needs no migration). Details: skill `settings-config`.
- Profile switching: `layout.activate_run_profile()` (on run/step/breakpoint) and `activate_edit_profile()` (emulation idle again). Manual switch from the toolbar (one button per profile, right side) or View > Profile (`profiles_menu`: the two profiles + "Reset this profile", `layout.reset_active()`).

### Files panel (project tree, app/tree.rs)
`Pane::Files` body draws `self.tree` (`project::scan_dir`: folders first, hidden files skipped) with
`show_tree(ui, nodes, &TreeCtx { main, active, git }, actions)`, recursive:
- Folder: **not** an `egui::CollapsingHeader` (its header cannot be dragged, and a drag sense laid over it
  steals the clicks): `CollapsingState` (id `make_persistent_id(("tree-dir", path))`) + a horizontal header
  = `fold_mark` (+ folded, − unfolded; left, indent wide) + `tree_file_row(Symbol::Folder, ..)`; a click on either toggles, then
  `state.show_body_indented`. Git colour if `git.dir_changed`; an empty folder shows a weak italic
  `tr!("(empty)")` when unfolded (visual only, nothing created).
- File: `show_file(ui, node, ctx, actions)` = hint (main file / Git state), click -> `Action::OpenFile`,
  context menu (Open, Set as main file, rename/delete, folder entries). The row itself is
  `tree_file_row(ui, symbol, RichText, active)`: icon + name, **no button background and no underline**
  (asked: too much): the open file and the hovered one get accent-coloured text; otherwise the name keeps
  its own colours (yellow main file, Git colour).
- Icon per file type: `file_symbol(path)` (KickAss -> `Symbol::AsmFile`, BASIC -> `BasicFile`, then by
  extension `SpritesFile`/`FontFile`/`BitmapFile`/`MusicFile` (`.music` and `.sid`), else `File`), painted in `icons::file_color(symbol)`
  (fixed colours, same in dark/light; `None` = text colour). New type: SVG `assets/icons/file-<kind>.svg`
  (monochrome white, full box), `SVG_FILES`, `Symbol` variant + `files()` arm, colour, `file_symbol` arm.
- **File that folds like a folder** (assets today, reusable for any editor format with generated files):
  `show_tree` first collects the generated paths of every asset sibling (`assets::export_paths` ->
  `x.ext.asm`, `x.ext.bin`) and skips them in the loop; the asset row is `ui.horizontal(show_file +
  right_to_left layout with a toggle at the panel's right edge)`, the toggle driving an
  `egui::collapsing_header::CollapsingState` (id `make_persistent_id(("asset-exports", path))`, default open
  if a child is the active tab, +/− via `fold_mark`, hover text "Show the exported .asm and
  .bin files"), then `state.show_body_indented(&header, ..)` draws the children with `show_file`. The mark
  is on the right on purpose: a mark on the left shifts the icon and name out of line with other files.
  No children -> plain `show_file`, no mark. To reuse it for another format: make its "is a parent"
  test and "generated paths" function match (today `asset_ui::is_asset` + `export_paths`), the rest is
  generic. Folders use the same `fold_mark` helper.
- **Drag and drop to move** (files, assets, folders): every row (`tree_file_row`, `Sense::click_and_drag`)
  calls `dnd_set_drag_payload(TreeDrag(path))`. `drop_target(ui, &response, dir, actions)` makes a
  response accept it: accent outline while a valid entry hovers (`project::can_move`: not into its own
  folder, a folder not into itself/its subfolders), `Action::Move { path, dir }` on release. Targets: a
  folder header -> that folder; a file row -> the file's folder; the empty space under the tree (`rest` in
  `project_panel`) -> project root. `drag_ghost(ctx)` (end of `project_panel`) shows the name next to the
  pointer and the grabbing cursor. `IdeApp::move_entry` runs `project::move_entry` (refuses existing name,
  keeps the name) then `after_move` (open tabs, breakpoints, main file, tree refresh, shared with Rename);
  an asset takes its existing `export_paths` files along. The paths of the sources follow (`update_imports`). Status "Moved {name} to {dir}". A new row kind
  only needs the payload + `drop_target` calls.

### Talking to threads
- **Emulator thread** (`emulator.rs`): `EmuView` owns `Emulator { tx: Sender<Command>, shared: Arc<Mutex<Snapshot>> }`. UI -> thread: `self.emu.send(Command::..)` (never touch the machine from the UI). Thread -> UI: it publishes a `Snapshot` and calls the repaint closure (`ctx.request_repaint()`); the UI polls `emu.update(now)` each frame (version compare, then copy) and reads `emu.snapshot()`, `is_idle/is_running`. A thread message arrives as `(text, is_error)` returned by `update` and goes to `self.status`. `EmuView::send` also sets `debug_requested`/`launch_requested` (profile switch, screen open) for Run/Restart/RunPrg/Step...: new commands that start execution must be added to those `matches!` lists. Keyboard focus: `emu.keyboard_captured()`; when the C64 screen has it, only full screen, F12/Shift+F12, slot choice, rewind and the stepping keys (F10, F11, Shift+F11, the two of the 1541) stay with the IDE (first block of `handle_shortcuts`).
- **Background tasks** all follow one pattern: `mpsc::channel`, `std::thread::spawn`, a `ctx.clone()` / `wake` closure calling `request_repaint()` when done, a `Receiver` polled with `try_recv()` every frame from the owner's `tick`/`poll`. Examples: `CompilePanel::start/poll` (compile.rs, thread "assembler"), `GitView::tick` (push), `test_resources::start`, `doc_download`, `settings_ui` checks. Results reach the app as a `Finished` struct or `GitEvent`.

### Status/error line
`self.status: Option<(String, bool)>`, drawn right-aligned in `status_bar` (weak colour, or `visuals().error_fg_color` when the bool is true). Never cleared automatically; replaced by the next message. Helpers `self.info(msg)` / `self.error(msg)`; code returning `Option<(String,bool)>` (emu, asset editors, panels) is assigned with `self.status = msg`.

### Look
- Interface (decision 0043): no themes, `Look { mode: Dark|Light, accent }` -> egui `Visuals` in `theme::visuals`; the accent is `selection.bg_fill` (text on it: `selection.stroke.color` = `Look::on_accent`), so anything "active" should paint with `ui.visuals().selection.bg_fill`; the accent as a text colour is `theme::accent_text(visuals)` (kept readable). Default colours come from the logo, contrasts are tested (decision 0043). Editor: `Theme { name, colors }` indexed by `EditorColor as usize` in the order of `EDITOR_SLOTS`. UI widgets read `ui.visuals()` (`error_fg_color`, `warn_fg_color`, `weak_text_color`, `selection.bg_fill`, `widgets.inactive.fg_stroke.color`...). "Success" has no egui slot: `theme::success_color()`; also `warning_color`, `error_color`, `main_file_color`, usable without a `Ui` (palette set by `apply_ui`). Editor colours: `theme.editor(EditorColor::X)` / `theme.token(kind)` from `shown_themes().1`.
- Settings preview: `shown_themes()` returns `(Look, &Theme)`: the Settings window's live values while it is open (`settings.preview_themes()`), else `look`/`editor_theme`. View ▸ Interface (`look_menu`) writes the mode at once and opens Settings on the Interface page (`settings.open_interface`).
- Icons: SVG in `assets/icons/` (viewBox 100x100) embedded via `include_bytes!` in `SVG_FILES`, rasterised by resvg at the exact pixel size, textures cached in egui data (`texture()`), tinted when painted. Colour rule (decision 0044): monochrome icons are **white** and tinted by `Kind`; multicolour ones are split: `<name>.svg` (white neutral part, tinted with text colour) + `<name>-accent.svg` (coloured part, painted untinted). Disabled = `gamma_multiply(0.35)`.
- No font glyph as an icon (decision 0044): never write "✕", "▶", "📁"… in a label or button; add a `Symbol` (SVG in `assets/icons/`, entry in `SVG_FILES`, arm in `Symbol::files`) and pass its image as an atom: `ui.button((icons::symbol(ui, Symbol::Play), tr!("Play")))`. Test `no_font_glyph_is_used_as_an_icon` scans the sources; only typographic characters inside sentences (▸ ← → ↑ ↓ ♯ − • ▏ ● ★) are allowed.
- Spacing and menus (decision 0043): global density in `theme::spacing` (applied by `apply_ui`); menus styled by `theme::menu_style`/`menu_bar_style`. Always use `theme::menu_button(ui, title, ..)` (not `ui.menu_button`), `theme::context_menu(&response, ..)` (not `response.context_menu`), `theme::menu_config()` as base of a custom `MenuConfig`. Inside a menu: no checkbox/radio, use a button + `theme::tick(ui, &r, Mark::Check|Dot, on)` (mark painted in the left padding); group titles/notes via `theme::menu_heading`.
- Centering (decision 0042): egui windows via `centering::window(ctx, id, opening, Window::new(..))` (centres for 4 frames at each opening, then free); `egui::Modal` is centred by egui; file pickers must be `centering::file_dialog()` not `rfd::FileDialog::new()`.

### Menus and shortcuts (menu_bar / handle_shortcuts)
Top-level menus, in order: File, Edit, View, Project, Tools, Emulator (submenus Drive 8, Datasette, Cartridge, Snapshots), Help; all built by `IdeApp::menus` through `menu.rs`, so the search box (Ctrl+Space) lists them. Shortcut constants `SC_*` in app/shortcuts.rs: Ctrl+S save, Ctrl+Shift+S save all, Ctrl+W close tab, Ctrl+O open project, Ctrl+N new file, Ctrl+Tab / Ctrl+Shift+Tab tabs, Ctrl+= / + / - / 0 zoom, F1 help, Ctrl+Shift+Space suggest words (consumed before Ctrl+Space), F2 go to definition, Alt+Left go back, F3 / Shift+F3 find next/previous, Ctrl+F / H / G find, replace, go to line, Ctrl+Shift+F / H find / replace in project, Ctrl+Space search box, F4 / Shift+F4 / Ctrl+F4 fold, F5 build and run, F6 calculator, F7 build, F8 run/pause, Shift+F8 stop, F9 breakpoint, F10 step over, Ctrl+F10 run to cursor, Ctrl+Shift+F10 set next statement, F11 step into, Shift+F11 step out, Ctrl+Shift+F11 / Ctrl+Shift+F9 step into / over in the 1541 (`SC_DRIVE_STEP`, `SC_DRIVE_STEP_OVER`), F12 / Shift+F12 restore/save the current quick slot, Ctrl+Shift+0…9 choose the slot, Ctrl+Shift+Enter full screen (`SC_FULLSCREEN`, also when the C64 has the keyboard), Ctrl+Shift+Backspace held rewind (`SC_REWIND`; read from raw events in the first block of `handle_shortcuts`, release sends `Rewind(false)`), Ctrl+, settings. Emulator ▸ Snapshots submenu = `snapshots_menu` (rewind 1 s, save/restore current slot, per-slot submenus, save/load file dialogs). The Snapshots panel (`Pane::Snapshots`, `snapshots_ui.rs`, `SnapshotsView`) lists `.c64/snapshots/` with thumbnails and owns take/rename/trash; status bar: project | file or manual | language | Ln, Col, then at the right Slot N, standard, computer (not for a plain C64), message. Check `SC_` list before choosing a key.

## Recipes

### 1. Add a menu item (with shortcut)
1. Shortcut constant at the top of app/shortcuts.rs: `const SC_X: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::K);` (`COMMAND` = Ctrl, Cmd on macOS; function keys use `Modifiers::NONE`). Check it is free: grep `SC_` in app/shortcuts.rs and `keymap.rs` (F-keys and Ctrl combos go to the C64 when the screen has the keyboard) and `find.rs`/editor keys.
2. If it is a new operation: add a variant to `Action` and its arm in `apply_actions` (copy `Action::SaveAll`). Quick UI-only toggles can be done inline (as `self.calc.toggle()`).
3. In `IdeApp::menus` (or `emulator_menu`, `snapshots_menu`…), inside the right `m.submenu(tr!("File"|"Edit"|…), |m| ..)`: `if m.item(Item::new(tr!("My item")).keys(SC_X).enabled(cond).hover(tr!(..))) { self.actions.push(Action::X) }` (copy `Save all`). Never draw menu buttons with `ui.button` there: going through `Menu` is what puts the command in the search box (decision 0037). A checkbox-like option is `.mark(theme::Mark::Check, on)`; a widget that is not a command goes in `m.ui(|ui| ..)` (drawn only, not in the search box). An item that opens a box over the IDE (`palette.rs`) should push an `Action` so the click is not seen as a click outside.
4. In `handle_shortcuts`, inside `ctx.input_mut(|i| ..)`, add `if i.consume_shortcut(&SC_X) { self.actions.push(Action::X) }`. **Order matters**: variants with more modifiers must be consumed before the plain ones (Shift+F11 before F11, Ctrl+Shift+S before Ctrl+S). Shortcuts that must work while the C64 has the keyboard go in the first block (see `SC_QUICK_SAVE`) - otherwise they are skipped. Shortcuts are ignored while a `Dialog`, the Settings or the search box is open.
5. Mention the shortcut in the toolbar tooltip if it has a button (`hint(text, &SC_X)`).
6. i18n: add `"My item"` (+ hover texts) to `c64-i18n/locales/fr/ide-core.toml` under `# app.rs`; `cargo test -p c64-i18n`.
7. If the item has a toolbar twin, decision 0041: every toolbar button must keep a menu entry.

### 2. Add a toolbar button or group
Button in an existing group: in `IdeApp::toolbar` (app/toolbar.rs) find the group's `if files { .. }` / `if cartridge { .. }` block, add `if button(ui, Icon::MyIcon, enabled, &tip).clicked() { self.actions.push(..) }` (`toggle(ui, icon, enabled, selected, tip)` for a pressed state; `hint(text, &SC_X)` appends the shortcut). Icon: recipe 4. Add the matching menu item (recipe 1) - hidden groups must stay reachable from the menus.
New group (copy `Cartridge`, decision 0020, or `Datasette`):
Present groups, in order: Files, Build (needs a project), Emulation, Video (hidden by default), Drive (needs its ROM), Datasette, Cartridge (not on a C16/Plus4), Stepping (during an emulation session).
1. `toolbar.rs`: variant in `ToolbarGroup`, add to `ALL` **in toolbar order** (array length constant `[ToolbarGroup; N]` -> bump N), arms in `key()` (the `c64.toml` name; never rename later), `title()`, `description()` (tr!).
2. `app/toolbar.rs`: add `shown(ToolbarGroup::My)` to the tuple, then a block `if my_group && <conditions> { begin(ui); ...buttons... }` placed in the toolbar order (`begin` draws the separator only between shown groups). The right side only holds the profile buttons (no Help/Settings icons: those commands are in the menus).
3. Nothing to do in `settings_ui::toolbar_page` (loops over `ToolbarGroup::ALL`) nor in config (`read/write_toolbar_hidden` use `key()` and store the exceptions; new groups appear by default). A group hidden by default: return false from `shown_by_default()` (stored in `toolbar_shown` when shown, like `Video`). Extend the test in toolbar.rs only if needed (`keys_round_trip` covers `ALL`).
4. i18n: title, description and tooltips in `c64-i18n/locales/fr/settings.toml` (`# Toolbar page`) and `ide-core.toml` for tooltips. Decision record only if it changes the model (0041 covers groups).
Note: the left-group closure in `toolbar` is deeply nested and not re-indented by rustfmt in places; keep the surrounding style.

### 3. Add a panel (side/bottom, dockable, floating)
Copy what `Pane::Joystick` (recent) or `Pane::Git` do. Touch, in order:
1. `layout.rs`: `Pane` variant; `Pane::ALL` (**length `[Pane; 22]` in the type**); `title()` (`tr!`; French in `settings.toml` `# layout.rs`; Screen, Cpu and Keyboard depend on the machine emulated, kept in a static by `layout::set_machine`, called by `IdeApp::ui` each frame); `key()` (stable `c64.toml` name; `from_key` derives from it); `exists()` (on which hardware it is shown, decision 0041); `default_place()` (default: Right); `window_size()` (first size as a window). Optionally add it to the `open` lists in `default_profiles()` and the `floating` default in `Profile::new`.
2. `icons.rs`: panel icon (side bars, search box, window title) = SVG `assets/icons/<key>.svg` (recipe 4) + `pane_icon()` arm (exhaustive match; for a multicolour pane icon also special-case it in `paint_pane`, like Joystick/Breakpoints).
3. `app.rs`: arm in `pane_body` (app/panes.rs) (exhaustive match): `Pane::My => scroll(ui, &mut |ui| self.emu.my_section(ui))` (scroll helper) or draw directly. Put the panel's code in its own module (`my_ui.rs`, add `mod my_ui;` in main.rs) with a `MyView` field in `IdeApp` + init in `IdeApp::new`; text that reports results returns `Option<(String,bool)>` -> `self.status`.
4. Badge (coloured dot on the icon): closure `badge` in `fn ui` (`Pane::Compiler => compile_badge`).
5. Reacting to open/closed state (like `emu.hide_joystick_panel`, `set_sid_scope`): query `self.layout.is_open(Pane::My)` in `fn ui` after `pane_windows`.
6. No config migration needed (see "Panels and profiles"). Extend layout.rs tests that list places (`default_profiles_and_places`, `moving_panels` assert exact lists - adapt if your default place is Left or Bottom).
7. i18n entries for titles/labels; decision record if it changes the layout model (0041 is the reference).

### 4. Add an icon
1. Draw `assets/icons/<name>.svg`: `viewBox="0 0 100 100"`, **stay inside the box including stroke widths** (test checks), fill/stroke `#ffffff` for the neutral part so the tint applies. Copy `assets/icons/stop.svg` (monochrome) or `step-over.svg` + `step-over-accent.svg` (split; accent keeps its own colours, e.g. blue `#5098e8`).
2. `icons.rs`: add `("name", include_bytes!("../../assets/icons/name.svg"))` (and `name-accent`) to `SVG_FILES`. Test `every_icon_file_is_embedded` fails if a file in `assets/icons/` is missing from the list (only `monitor.svg` is exempt).
3. Toolbar icon: add `Icon::MyIcon` to the enum and a `toolbar_icon()` arm: `Kind::Text` (theme text colour), `Kind::Fixed(RED|AMBER|BLUE|..)` (white svg tinted), `Kind::AsDrawn` (baked colours, only faded), `Kind::Split("name-accent")`. Reuse a base drawing with several accents as `disk`/`tape`/`cartridge` do (`("disk", Kind::Split("disk-eject-accent"))`).
4. Panel icon: see recipe 3 step 2. Git state icon: `git_state()` + `git_ui::change_color`.
5. Verify: `cargo test -p c64-ide icons`. Never call `ctx.load_texture` per frame: use `draw()`/`texture()` (cached per icon+size). Window/app icon is `kernal-studio.svg` (packaging/make-icons.py makes the `.png`, Windows and macOS ones; decision 0044); the About window shows `monitor.svg` (`icons::monitor`).

### 5. Add a modal dialog or an egui window (centred)
**Modal (blocks the app)**, copy `Dialog::Rename` in `dialogs()`:
1. Variant in `enum Dialog` with its state (fields, `error: Option<String>`); to open it directly set `self.dialog = Some(Dialog::My{..})` or via an `Action::MyDialog` handled in `apply_actions`.
2. Arm in `fn dialogs(&mut self, ctx)`: `egui::Modal::new(egui::Id::unique("my-dialog")).show(ctx, |ui| { ui.set_width(380.0); ui.heading(tr!(..)); ..; buttons: on OK push an `Action::DoIt{..}` (so the work runs in `apply_actions`), Cancel sets `close = true` })`, then `close |= modal.should_close();` (Esc / click outside). Show errors with `ui.colored_label(ui.visuals().error_fg_color, e)`. Focus first field: `if ui.memory(|m| m.focused().is_none()) { edit.request_focus(); }`; Enter: `ui.input(|i| i.key_pressed(Key::Enter))`.
3. In the `Action::DoIt` arm, on failure write the message back: `if let Some(Dialog::My { error, .. }) = &mut self.dialog { *error = Some(e) }` (dialog stays open), on success `self.dialog = None`.
4. A dialog with lots of code: own module with `show(&mut self, ctx) -> Outcome` like `program_ui::ProgramPicker` / `ProjectSettings` (`Dialog::PickProgram(Box<..>)`, `Dialog::ProjectSettings(..)`), the match in `dialogs` just maps `Outcome`.
5. Unsaved-change guard for destructive entry points: `Guarded` + `request()`.
**Floating non-modal window** (copy `calc.rs::CalcWindow::show`): `let id = egui::Id::unique("my-window"); let opening = !crate::centering::was_shown(ctx, id); crate::centering::window(ctx, id, opening, egui::Window::new(tr!("Title"))).open(&mut open).resizable(..).show(ctx, |ui| ..)`; call its `show(&ctx, ..)` from `fn ui` next to `self.calc.show`. Never use `Window::pivot` (decision 0042). A movable window that blocks the IDE without dimming it: `centering::block_behind` as in `SettingsWindow::window` (invisible backdrop `Area` for the clicks, the window being its sublayer, + `set_modal_layer` for the keyboard; `IdeApp::is_blocked` for the shortcuts; decision 0005). No separate OS windows. File pick: `centering::file_dialog().set_title(tr!(..)).pick_file()`.

### 6. Add a colour
- Interface: no themes (decision 0043). A new fixed colour = a variant at the end of the private `UiColor` + one value in **both** `DARK` and `LIGHT` (test `builtins_have_one_color_per_slot` checks the length), then map it in `theme::visuals` or expose a global like `success_color()`. Something that shows an active state uses the accent: `ui.visuals().selection.bg_fill`.
- Editor theme slot: variant at the **end** of `EditorColor` + matching `slot("key", tr_noop!("Label"), tr_noop!("Group"))` appended to `EDITOR_SLOTS`; one colour in **every** table of `EDITOR_BUILTINS` (2 themes). Missing keys in user themes / `c64.toml` fall back to the dark theme (`Theme::from_table`), so no migration; changing the colours of a built-in theme: add the old ones to `FORMER_BUILTINS`, so that `c64.toml` follows. Use with `theme.editor(EditorColor::X)` / `Theme::token`. `theme_ui.rs` needs no change; add a line to `editor_preview` if visible. Label in `c64-i18n/locales/fr/settings.toml`.
- Panel-specific fixed colours (breakpoints, Git strips, C64 palette) are intentionally outside themes (0043).
- `cargo test -p c64-ide theme`.

### 7. Show a message / error to the user
- Transient result of an action: `self.info(tr!("Saved {path}", path = p.display()))` / `self.error(tr!(..))` in IdeApp methods (status bar, right side).
- From a component that is not IdeApp: return `Option<(String, bool)>` (or `Result<(), String>`) and let `pane_body`/`fn ui` assign `self.status`; `GitEvent::Status(msg, is_error)` for Git; `EmuView::update` for emulator-thread messages.
- Needs attention or a choice: a modal (`Dialog`), error text inside the dialog (`error` field).
- Persistent per-feature state: a badge on the panel icon (closure `badge` in `fn ui`) like the compiler's.
- Texts always through `tr!` with named placeholders pre-formatted (`addr = format!("${a:04X}")`).

### 8. Add a tab type / change tabs
Tabs: `tabs_bar` of an area (list, `tab_widget` draws a tab with Git state icon and close cross, context menu Save/Close/Split right/Split down, drag payload `TabDrag`), `Action::Activate/CloseTab/SplitTab/MoveTab` (area + document id), `Action::Save` (index), `add_document` (new tab in the focused area), `reveal` (tab of an open document), `close_tab` (one tab) / `close_document` (all). Several areas are drawn in a frame: what is unique (cursor, focus, pending jumps, find bar, keyboard of asset and help tabs) is only for the focused one. `open_file` (decides `AssetEditor` vs `Document` by extension via `asset_ui::is_asset`), `editor()` dispatches to the asset editor or the text editor. New editor kinds: see decision 0045 and skill `code-editor`; commands that work on text use `active_text()`.

### 9. Change the default panels of a profile
`default_profiles()` + `Profile::new` in layout.rs (`[Profile; 2]`, ids `EDIT_ID`/`DEBUG_ID`). There are exactly two profiles, on purpose (decision 0041): ask before adding another or user profiles. Update tests in layout.rs.

## Conventions and pitfalls
- `Pane::ALL` and `ToolbarGroup::ALL` have a fixed-size array type: forgetting to bump N is a compile error, forgetting to add the variant to the array is **silent** (the panel is never shown / listed in Settings). The `key()` strings are persisted: never rename.
- `fn ui` is the eframe 0.38 entry (not `update`). Panels must be added in outer-to-inner order (top/bottom/side panels before `CentralPanel`), otherwise egui lays them out wrong.
- Never call `rfd::FileDialog::new()` directly: use `centering::file_dialog()` (parent window, decision 0042). Never `Window::pivot`.
- `egui::Id::unique(("x", ..))` is how this code builds ids (`Id::unique` hashes its argument; the same argument gives the same id): ids of per-profile things must include `layout.profile().id` so each profile keeps its own sizes.
- Shortcut ordering (modifier variants first) and the "keyboard captured by the C64 screen" early return in `handle_shortcuts`; text fields also consume keys: use `ctx.egui_wants_keyboard_input()` for global single-key shortcuts you add outside `handle_shortcuts`.
- Unsaved assets: sprite/font/bitmap/music editors save on every change; `save_assets()` runs before any guarded action.
- Disabled buttons still need tooltips: `on_disabled_hover_text`. `icons::button` already does both.
- `status` is sticky; a stale error stays until another message.
- Widgets use theme colours through `ui.visuals()`; hard-coded `Color32` breaks light/other themes (only icon fixed tints `RED/AMBER/BLUE`, Git colours, C64 palette are intentional).
- GUI verification only under Xvfb (`DISPLAY=:99`), with `--config` **and** `XDG_CONFIG_HOME` redirected to a temp dir, otherwise the IDE writes into the user's `~/.config/kernal-studio/c64.toml`. The window position/size and panel sizes persist in `~/.local/share/kernal-studio/app.ron` (eframe persistence).
- `app.ron` keeps old egui panel sizes: a panel whose id is reused keeps its stored size.

## Verify
- `cargo build -p c64-ide` (needs no ROMs); `cargo clippy --workspace --all-targets`; `cargo fmt --all`.
- Unit tests of this domain: `cargo test -p c64-ide layout`, `... icons`, `... theme`, `... centering`, `... toolbar`, `... config` (layout/toolbar/theme persistence). None need ROMs or KickAss. `app.rs` and `app/`: `cargo test -p c64-ide app::tests` runs the application without a window (skill `testing`, "Add a test of the interface"); a new shortcut, tab or file behaviour gets one there.
- Translations: `cargo test -p c64-i18n` (missing/unused/duplicate/placeholder entries; names the file to fix).
- GUI check: `DISPLAY=:99` Xvfb, `cargo run -p c64-ide -- --config /tmp/x/c64.toml <project>` with `XDG_CONFIG_HOME=/tmp/x`; screenshot with `import`/`xdotool`. Emulator-running states (stepping buttons) need ROMs in the temp c64.toml.

## Related decisions (`docs/decisions/`)

- `0041-panels-and-layouts.md`: Panels, side bars and layouts
- `0042-windows-and-title-bar.md`: Windows and title bar
- `0043-look-and-fonts.md`: Look: palette, accent, editor themes and fonts
- `0044-icons.md`: Icons are SVG files
- `0037-search-everywhere.md`: One search box
- `0038-files-changed-and-renamed.md`: Files changed outside, renamed or deleted
- `0040-split-view-and-session.md`: Split view and session
- `0004-versions-and-releases.md`: Version numbers, About window and releases
- `0005-settings.md`: Settings and `c64.toml`
- `0006-projects.md`: Projects and the `.c64/` folder
- `0003-platforms-and-packages.md`: Linux, Windows and macOS
- `0002-english-and-translations.md`: English project, translated interface
- `0034-code-editor.md`: Code editor
- `0039-git.md`: Git integration
- `0045-sprite-and-font-editors.md`: Sprite and font editors
- `0049-documentation-tabs.md`: Documentation in tabs
