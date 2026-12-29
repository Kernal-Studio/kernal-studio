---
name: settings-config
description: Configuration and project model of Kernal Studio - the global `c64.toml` (sections, reading, writing with toml_edit while keeping comments, XDG/Windows/macOS locations, defaults, `--config`), `c64.example.toml`, the Settings window (tree of pages, validation while typing, Apply/OK/Cancel, applying without restart), the project model (`Project`, `.c64/` folder with one TOML per subject, Project settings window) and the download of the test files. Use when asked to add or change a setting, an option, a preference, a Settings page or a path field ("ajoute une option", "nouveau réglage", "ajoute une page dans les paramètres", "un paramètre par projet", "sauvegarder dans c64.toml", "chemin de ROM/Java/KickAss/VICE", "police de l'éditeur", "choix de la machine du projet"), to change what is stored per project (`.c64/project.toml`, `build.toml`, `debug.toml`, `joystick.toml`, `session.toml`), to pass a setting to the emulator thread, or when touching config.rs, settings_ui.rs, project.rs, project_dir.rs, project_joystick.rs, project_settings_ui.rs, test_resources.rs, `Config`, `Field`, `GROUPS`, `SettingsWindow`, `Page`, `Saved`, `ProjectConfig`, `BuildSettings`, `RomPresence`, or when a GUI check must not touch the user's configuration.
---

# Configuration, Settings window and project model

`app.rs` below stands for `IdeApp`: `c64-ide/src/app.rs` and its modules `c64-ide/src/app/*.rs` (which function is where: skill `ide-ui`).

All files are in `c64-ide/src/` unless stated. Read `CLAUDE.md` for the English-only/`tr!` rules and the
`translate` skill for catalogs (this skill only says which catalog file to use).

## Map

| File | Role |
|---|---|
| `config.rs` | Everything about `c64.toml`: serde structs (`Config` and its sections), path fields (`Field`, `PathKind`, `GROUPS`, `fields()`), `read_*`/`write_*` pairs per setting, validation (`check`, `Check`), tool probing (`probe_tools`), locations (`default_path`, `user_config_dir`, `themes_dir`, `doc_dir`, `test_resources_dir`). |
| `rom_id.rs` | `KNOWN` ROM checksums (SHA-256, key of `[roms]`, name) and `identify`, used by `config::check`. |
| `main.rs` | Parses `--config <file>` (else `config::default_path()`), sets the language from `read_language`, passes `config_path` to `IdeApp::new`. Only other argument = project folder, or file to open. |
| `settings_ui.rs` | `SettingsWindow` (egui window in the main one, blocking the IDE behind it, decision 0005), `Page` enum + `TREE`, per-page drawing, `save()`, `Saved` (what the app must apply live), helpers `section`, `hint`, `indented` (pub(crate), also used by `theme_ui.rs`, `docs_ui.rs`), file `pick`er. |
| `project.rs` | `Project { root, config: ProjectConfig, build: BuildSettings }`, `AssemblerKind`, `Project::create/open/save_config/save_build`, templates, project tree (`TreeNode`, `scan_dir`), file helpers (`create_file`, `rename_entry`, `trash_entry`, `validate_name`). No GUI. `tests::TempDir` is reused by other test modules. |
| `project_dir.rs` | The `.c64/` folder: constants `DIR`, `PROJECT`, `BUILD`, `JOYSTICK`, `DEBUG`, `FOLDS`, `SESSION` (the folder also holds `snapshots/`, see `snapshots_ui.rs`); generic `read<T>`, `read_path`, `write<T>` (merges into the existing file, keeps comments and unknown keys), `replace<T>` (IDE-only files), auto `.gitignore`. |
| `project_joystick.rs` | `load`/`save` of `.c64/joystick.toml` (control ports of the project, decision 0016). |
| `project_settings_ui.rs` | `ProjectSettings` modal (Project > Project settings...), `Outcome`, `assembler_choice` (shared with the New project dialog in `app.rs`). |
| `test_resources.rs` | Download of Dormann/VICE test files into `<config dir>/test-resources` (`start`, `Event`, `install`, `settings`); fixed `COMMIT` + `assets/test-resources.sha256`. |
| `c64.example.toml` (repo root) | Documented template; every user-facing key must appear there (commented out if optional). |
| `c64.toml` (repo root) | Developer's local file, git-ignored; ROM/KickAss/test paths used by `cargo test` (`tests/src/lib.rs` reads it, or `C64_CONFIG`). Never commit, never overwrite. |
| `app.rs` (consumer) | Calls `settings.show(...)` every frame, then re-reads and applies after `Saved` (see "Applying live"). Dialog `Dialog::ProjectSettings`, `Action::ProjectSettings`. |
| `emu_ui.rs` (consumer) | `EmuView` owns `config_path`; `load_roms`, `reload_roms`, `apply_joystick`, `change_joystick`, reads `read_joystick`/`read_memory_zones`/`read_memory_text` in `EmuView::new`. |

### `c64.toml` sections and their Rust types (config.rs)
- `[roms]` `RomPaths` (kernal, basic, chargen, optional drive1541); `[kickass]` `KickAssPaths` (jar, java); `[64tass]` `TassPaths` (program; `Config::tass`, `has_tass`); `[acme]` `AcmePaths` (same); `[tests]` (dormann, vice, vice_references, vice_drive, vice_carts, vice_boot_screen: **no serde struct**, only the `Field` table and `tests/src/lib.rs`).
- `[emulator]` `EmulatorSection` (`video`: default video standard, `read_video`/`write_video`, Settings > Emulator > Machine, decision 0011; `sid_model` (`read_/write_sid_model`, same page, `Saved::sid_changed`), `muted` and `volume` (percent) written from the Emulator menu, decision 0010; `vic_model` = "old"|"new" (`read_/write_vic_model`, Emulator ▸ VIC-II, person only, no project override, decision 0008)). `[joystick] port1_device` also takes "lightpen" (port 1 only). `[roms]` also has the optional `c128_kernal`, `c128_basic_lo`, `c128_basic_hi`, `c128_chargen` (`GROUPS` index 3, page Settings ▸ Emulator ▸ C128 ROMs, `Page::C128Roms`). And the C16 / Plus/4 ROMs `plus4_kernal`, `plus4_kernal_ntsc`, `plus4_basic`, `plus4_function_lo`, `plus4_function_hi`, optional `dos1551` (the 1551 drive, decision 0023) (`GROUPS` index 4, `Page::TedRoms`; KERNAL and BASIC needed, decision 0022); `machine = "c16"|"plus4"` in `project.toml`. The project can override `video` and `sid_model` in `.c64/project.toml` (`ProjectConfig`, `OPTIONAL_PROJECT_KEYS`, Project settings ▸ Machine).
- `[ide]` `IdeState`: recent_projects, recent_docs (`read_/write_recent_docs`), the two layout profiles (`[[ide.profiles]]`, matched by id 1/2), profile, language, memory_zones, memory_text, toolbar_hidden, toolbar_shown.
- `[crt]` `CrtSection` (`enabled`, `scanlines`, `beam_width`, `curvature`, `color_bleed`; `read_crt`/`write_crt`, Settings ▸ Emulator ▸ Screen `Page::Screen`, shown live through `SettingsWindow::preview_crt`, decision 0051).
- `[keyboard]` `KeyboardSection` (`mode = "positional"`, `[keyboard.keys]` PC key name = C64 key name; `read_keyboard`/`write_keyboard`, Settings ▸ Emulator ▸ Keyboard `Page::Keyboard`, `Saved::keyboard` -> `emu.apply_keyboard`, decision 0015). Project `ram = 32|64` for a C16 (`ProjectConfig::ram`, Project settings ▸ Machine, decision 0022); project `drive = 1551` for a C16/Plus4 (`ProjectConfig::drive`, "Drive 8:" in Project settings ▸ Machine, sent as `Command::Use1551` by `apply_video`, decision 0023). `ProjectSettings::new` takes the `RomPresence`.
- `[editor]` `EditorSettings` (`completion`, absent = on; tab_width, clamped by `indent::clamp_width`; `font`, `font_size`) and `[docs]` `DocsSettings` (`font`, `font_size`): `read_fonts`/`write_fonts` -> `fonts::Fonts` (sizes 8 to 40), pages Editor and Documentation (`font_rows`), shown live through `preview_fonts()` and `IdeApp::apply_fonts` (decision 0043); `[joystick]` `JoystickSection`, defaults omitted on write, two writers: `write_joystick` for the ports, chosen in the Joystick panel (`port1_input`/`port2_input` = "keys", "gamepad1", "gamepad2", "none"; `port1_device`/`port2_device`; `port1_autofire`…; `port1_second_button`…, decision 0016), `write_joystick_controls` for the Settings Joystick page (six PC keys, `fire2` being the second button, the `gamepad_*` lists, `autofire_rate` 2 to 20, default 10).
- `[editor_theme]`: raw table read by `read_theme`, written by `write_theme` (`theme::Theme::from_table/write_into`). Interface look in `[ide] appearance` / `accent` / `system_title_bar` / `hamburger_menu` (`read_look`/`write_look`, decisions 0043, 0042).
- `Config` has `#[serde(default)]` per section and no `deny_unknown_fields`: unknown keys/sections are ignored and preserved on write.

## How it works

**Two ways to store a setting** (decision 0005):
1. *Path fields* (`GROUPS` of `Field { section, key, label, help, kind: PathKind }`): described once; the Settings window, `read_fields`/`write_fields`/`update_fields`, `check`, `probe_tools` and `test_resources::settings` are all driven by this table and address values **by index in `fields()` order** (flattened `GROUPS`). `Page::group()` maps a page to a group index (0 C64 ROMs, 1 Assembler, 2 VICE and tests, 3 C128 ROMs, 4 C16 and Plus/4 ROMs; the order of `GROUPS`, not of the tree). Empty value = key removed.
2. *Typed settings* (language, tab width, fonts, video, SID and VIC-II models, volume, toolbar, joystick, keyboard, look, editor theme, memory zones, layout, recent): a serde field on a section struct for reading, plus a hand-written `read_x(path)` (loads `Config`, falls back to default on any error) and `write_x(path, value)` using `toml_edit`.

**Writing keeps the file as the user wrote it**: every writer opens the file with the private `ConfigFile::open(path, header)` (a `toml_edit::DocumentMut` in `doc`; `write_fields` and `edit_ide_table` pass `HEADER`, which starts a missing file), edits only its keys, replaces an existing value while keeping its `decor` (end-of-line comment, alignment), removes keys at default value (and empty sections: see `write_key`, `write_joystick`), then calls `ConfigFile::save` (nothing written if nothing changed, else `safe_write::write_atomic`). `project_dir` writes the same way. Never `fs::write` a file whose former content matters. `[ide]` edits go through `edit_ide_table(path, |table| ...)`: use it for any new `[ide]` key.

**Reading is tolerant**: `Config::load` fails the **whole** file when any key has a wrong type; all `read_x` helpers then silently return defaults. `read_fields` uses `toml_edit` instead and tolerates other sections.

**Locations** (decisions 0003, 0005): without `--config`, `default_path()` = `<user config dir>/c64.toml` if it exists, else `./c64.toml` if it exists (repo development), else the user one (created on first save). `user_config_dir()` = `$XDG_CONFIG_HOME/kernal-studio` or `~/.config/kernal-studio` (relative/empty XDG ignored); Windows `%APPDATA%\kernal-studio`; macOS `~/Library/Application Support/kernal-studio`. `themes/`, `doc/` (`doc_dir`), `test-resources/`, `recovery/` and `crash.log` (decision 0050) always follow `user_config_dir()`, **whichever c64.toml `--config` selects**. `APP_DIR = "kernal-studio"`.

**Tree of pages** (`TREE`, 18 pages): Language; Editor (first shown); Appearance {Interface, Editor theme, Toolbar}; Emulator {Machine, C64 ROMs, C128 ROMs, C16 and Plus/4 ROMs, Keyboard, Joystick}; Tools {Assembler, VICE and tests, Documentation}; Applications menu (`Page::Launcher`, only in an AppImage, acts at once without Apply, decision 0003). A plain `open` shows the last page used; `open_docs`/`open_interface` choose one.

**Settings window lifecycle** (`SettingsWindow`):
- `open(path)` (no-op for state if already open, only refocuses): loads every value twice (`values` + `saved`, `language` + `saved_language`, `tab_width` + `saved_tab_width`, ...). Edited fields are plain struct members, compared with their `saved_*` twin.
- `show(ctx, path, gamepads)` each frame from `app.rs`: polls the test-file download even when closed, runs `refresh_checks()` (calls `config::check` on every value only when `values` changed: no process launched), draws the window (`window()`), then handles buttons. Returns `(Option<Saved>, Option<(msg, is_error)>)`.
- `changed()` enables Apply; `page_modified(page)` shows the orange dot in the tree; `page_bad(page)` shows the red cross. Both recurse over children via `TREE`.
- Apply/OK -> `save()`: chain of `config::write_*` with `and_then`, then copies edited -> saved, `c64_i18n::set_lang(...)`, returns `Saved { roms_changed, video_changed, sid_changed, joystick: Option<(keys, pad, rate)>, keyboard: Option<KeyboardSettings> }`. On error: message in status bar + `self.error`, window stays open. Cancel/Escape/close restores `values`, tab width, fonts, video, SID model, toolbar, joystick, keyboard, themes (language is not touched while editing: it only applies in `save()`).
- Slow checks are on demand: `probe_section` spawns a thread running `config::probe_tools(values)` (Java `-version`, KickAss banner, VICE `--version`) and answers through `mpsc`; the download uses the same pattern with `test_resources::start` + `Event`.

**Applying live** (app.rs, after `settings.show`): `if let Some(saved) = saved { ... }` re-reads from the file: `look` (`read_look`), `editor_theme`, fonts, `toolbar_hidden`, `load_chargen()`, `indent::set_tab_width(read_tab_width)`; `saved.roms_changed` -> `emu.reload_roms()` (sends `Command::SetRoms`, machine resets); `saved.joystick` -> `emu.apply_joystick`; `saved.keyboard` -> `emu.apply_keyboard`; `video_changed` -> `apply_video` and `sid_changed` -> `apply_sid_model`, unless the project has its own value. KickAss/Java paths are read again at each build (`Config::load(...).kickass()` in the build action), nothing to do. Language is applied inside `save()` via a global (`c64_i18n::set_lang`). The look and the editor theme preview live through `preview_themes()` while the window is open.

**Emulator thread never reads `c64.toml`.** Data goes in by `Emulator::send(Command::X)` (mpsc) and is handled in `Worker::handle` (emulator.rs); results come back through the shared `Snapshot`. Settings that are applied once at startup are read in `EmuView::new`.

**Project model**: a project is a folder; settings live in `.c64/` (decision 0006): `project.toml` = `ProjectConfig {name, main, video, sid_model, machine, ram, drive}` (`video: Option<VideoStandard>`, absent = the `[emulator] video` default; `machine: Option<c64_core::Machine>`, `"c128"`, `"c16"`, `"plus4"` or absent = C64, Project settings ▸ "Computer:", applied by `IdeApp::apply_video` with `Command::SetMachine`, decision 0021; `save_config` uses `project_dir::write_with_optional`, which removes the optional keys left at `None`); `build.toml` = `BuildSettings {assembler, disk, tape, cartridge}` (the media of decision 0028, keys left out when off) (`AssemblerKind::KernalKompiler | KickAss`, serde lowercase; **absent file = KickAss**; new projects are created with KernalKompiler); `debug.toml` = `breakpoints::SavedDebug` (breakpoints, watches; git-ignored via `.c64/.gitignore`, written with `project_dir::replace`); `joystick.toml` = control ports (`project_joystick::load/save`, in Git; overrides the ports of `[joystick]`, `EmuView::set_joystick_project` on open/close, written by `change_joystick`; decision 0016); `folds.toml` = `saved_folds::SavedFolds` (folded blocks of the editor, git-ignored too); `session.toml` = `session::Session` (areas, tabs, cursors and scroll positions, git-ignored too, decision 0040). `Project::open` reads each file with `project_dir::read` (`Ok(None)` if missing, `Err(message)` if invalid). A folder without settings stays untouched until something is saved. The machine-level paths of Java/KickAss remain in `c64.toml`; the project only says *which* assembler.

## Recipes

### 1. Add a new global setting (typed, e.g. a bool in `[editor]`)
Copy what `tab_width` does (config.rs `EditorSettings`, `read_tab_width`, `write_tab_width`; settings_ui.rs `Page::Editor`; app.rs `set_tab_width`).
1. `config.rs`: add `pub my_option: Option<bool>` to the section struct (create the struct + `#[serde(default)] pub section: ...` in `Config` for a new section; for `[ide]` add to `IdeState`). Keep `Option` so "absent" = default.
2. `config.rs`: add `read_my_option(path) -> T` (`Config::load(path).ok().and_then(..).unwrap_or(DEFAULT)`) and `write_my_option(path, v) -> Result<(), String>`: for `[ide]` use `edit_ide_table`; otherwise call the private `write_key(path, section, key, Option<Item>)` as `write_tab_width` does (`None` at the default: removes the key and the empty section, writes nothing if unchanged). Add a unit test in `config.rs::tests` (use `TempDir`; check comments/other keys survive and the default writes nothing).
3. `settings_ui.rs`: add `my_option` and `saved_my_option` to `SettingsWindow` and to `Default`; load both in `open()`; compare in `changed()` and `page_modified()`; restore in the `actions.cancel` block; write in the `save()` chain (`.and_then(|()| config::write_my_option(...))`) and copy to `saved_*` after it. If something outside the window must react, add a field to `Saved` and fill it in `save()`.
4. Widget: in `page()` under the right `Page` use `section(ui, tr!(..), Some(tr!(..)))`, `indented(ui, |ui| ...)`, `hint(...)`. Give `egui::Grid::new`/`ComboBox` a fixed id.
5. Apply live: in `app.rs` inside `if let Some(saved) = saved { ... }` re-read with `config::read_my_option(self.emu.config_path())` and apply it; also read it once in `IdeApp::new` next to `set_tab_width`. For a value the emulator needs, see recipe 5. For a value only shown in the UI, store it as an `IdeApp`/`EmuView` field (like `toolbar_hidden`, `show_zones`).
6. If the page has a search keyword list, extend `Page::keywords` (`tr!`).
7. `c64.example.toml`: add the key, commented out (`# [section]` / `# key = value`), with an English comment and the default; mention "also adjustable in File > Settings".
8. i18n: every new `tr!` needs a French entry in `c64-i18n/locales/fr/settings.toml` (Settings window, config.rs messages), unless shared (`common.toml`). Run `cargo test -p c64-i18n`.
9. A setting changed *outside* the Settings window (a checkbox in a panel, like `memory_zones`, or joystick ports) is written immediately by the panel code (`config::write_memory_zones(self.config_path, v)` in `emu_ui.rs`) and does not go through `save()`; the Settings window then must not own a stale copy.

### 2. Add a new path setting with validation
Copy the `kickass`/`jar` or `tests`/`dormann` entries of `config::GROUPS`.
1. `config.rs`: add a `Field { section, key, label, help, kind }` to the right group of `GROUPS` (`label`/`help` through `tr_noop!`; `label` may be a plain proper name). `PathKind`: `Sized(bytes)` (exact size), `File(&["ext"])`, `Program("name")` (empty = looked up in PATH by `find_program`), `Dir`. **Order matters**: values are addressed by index in `fields()`; add at the end of a group, and never reorder without checking `test_resources::settings`, `roms_changed` (compares `section == "roms"`), `probe_tools` (looks up keys by name `"java"`, `"jar"`, `"vice"`) and the test `pages_show_their_group_of_fields`.
2. If the section has no serde struct yet, add it to `Config` (`RomPaths`/`KickAssPaths` pattern) so code can use the value (`Config::load(path)?.section.key`). `[tests]` values are read by `tests/src/lib.rs` instead.
3. Validation is `config::check(field, value)`; it has special cases by `field.key == "java"` (missing = Bad) and `field.section == "tests"` (empty = "optional"). New rule = extend `check` (return `Check::Ok/Empty/Warning/Bad(String)` with `tr!` texts; no process launching: it runs at each keystroke). `[roms]` files are also identified by SHA-256 (`rom_id.rs`, decision 0005): a new ROM setting needs an entry in `rom_id::KNOWN`. Slow validation (run the tool) goes in `probe_tools` instead.
4. A new group = new entry in `GROUPS` + a `Page` variant whose `group()` returns its index + `TREE` entry + `page()` arm calling `self.fields_section(ui, group, title, description)` + `title()`/`keywords()` + French entries. `fields_section`, the "..." picker (`pick`) and the check line under each field are automatic.
5. If a change must take effect (like ROMs): add a `*_changed()` helper like `roms_changed`, a bool in `Saved`, and handle it in `app.rs` after save.
6. Add the key to `c64.example.toml`; extend the `check_sizes_and_kinds` / `write_fields_keeps_comments_and_other_keys` tests in `config.rs`.

### 3. Add a new Settings page
Copy `Page::Toolbar` (`toolbar_page`) or `Page::Language` (`language_page`).
1. `settings_ui.rs`: add a `Page` variant; add it to `TREE` (top level or child of `Appearance`/`Emulator`/`Tools`; parent pages without own content list their children, see the `Page::Emulator | Page::Tools | Page::Appearance` arm); `title()` with `tr!`; `keywords()` (`tr!` string of search words); `page()` arm.
2. State as in recipe 1 (fields, `open`, `changed`, `page_modified`, `page_bad`, cancel, `save`).
3. If the page holds a sub-component with its own state (themes: `theme_ui::ThemeEditor` with `open/changed/revert/mark_saved`; docs: `docs_ui::DocsPage`), instantiate it in `SettingsWindow`/`Default` and delegate the same four calls.
4. Default page shown at first open is `Page::Editor` (`Default`); `open_docs()` shows an example of opening on a given page from the app.
5. French entries (title, keywords, section texts) in `settings.toml`.

### 4. Add a per-project setting (`.c64/<file>.toml`)
Copy `BuildSettings` (project.rs) + `assembler` in `project_settings_ui.rs`.
1. Same subject as an existing file: add a `#[serde(default)]` field to its struct (`ProjectConfig`/`BuildSettings`). New subject: new constant `pub const X: &str = "x.toml";` in `project_dir.rs`, a `#[derive(Serialize, Deserialize, Default)]` struct, a `Project` field, loaded in `Project::open` with `project_dir::read(&root, project_dir::X)?.unwrap_or_default()` (add it to the `Self { .. }` of `Project::create` too), and `save_x()` calling `project_dir::write` (user-editable: keeps comments and unknown keys) or `replace` (IDE-only, personal: also add it to `GITIGNORE` in project_dir.rs, like `debug.toml`, and see `FORMER_GITIGNORES` for the existing projects).
2. A missing file or field takes its default. Never make a folder without settings fail to open.
3. UI: add a member to `ProjectSettings` (init in `new`, write into `project` and call `save_*` in `save()`); widgets in `show()` under a `section(...)`. `ProjectSettings::new(project, tree, ready: Ready, default_video, default_sid, roms: RomPresence)` is built in `app.rs` (`Action::ProjectSettings`); pass any extra machine info there. Saved status text is in `app.rs` (`Dialog::ProjectSettings`, `Outcome::Saved`). A choice also offered at creation: `Dialog::NewProject` in `app.rs` (see how `assembler_choice` is shared) and `Project::create`.
4. Use the value where needed from `self.project` (e.g. app.rs build action reads `project.build.assembler`). Remember `Project::open` is called when opening, so there is nothing to reload.
5. Tests: `project.rs::tests` (create/open round-trip, folder without settings) and `project_dir.rs::tests` for generic behaviour. French entries in `ide-core.toml` (project) / `settings.toml`.
6. Record a decision or amend 0006 if a new file is added; update the table of files in it.

### 5. Read a setting from the emulator thread
The thread owns the `C64`; it never touches `c64.toml` or the UI. Copy `Command::Warp(bool)` / `Command::SidScope(bool)` / `Command::SetRoms(Roms)`.
1. `emulator.rs`: add a variant to `Command` (data already loaded: parse the file on the UI side), a match arm in `Worker::handle`, and a `Worker` field if state is kept.
2. UI side: at startup, send it in `EmuView::new` (after `Emulator::start`, like `Command::Audio`); after Apply, send it from the `if let Some(saved)` block of `app.rs` via a method of `EmuView` (like `reload_roms`/`apply_joystick`) driven by a field of `Saved`.
3. Machine-only data that must be in the C64 at construction goes through `Emulator::start(roms, ..)`; changing ROMs is `Command::SetRoms` (+ reset).
4. Do not add settings that change cycle-exact behaviour without checking `docs/fidelity/` and the `improve-emulation` skill; snapshots (decision 0014) do not include IDE settings.
5. Something the thread must tell back goes in `Snapshot`/`Worker::message`, not through the config.

### 6. Write a key from a panel (immediate persistence)
Copy `write_memory_zones` + the checkbox in `emu_ui.rs`, or `change_joystick`: call the `config::write_*` straight from the handler, report `Err` with `self.error(e)` / `Some((e, true))`; skip the write if unchanged. For `[ide]` keys use `edit_ide_table`.

### 7. Change the default location, add a config-dependent folder
Add a `pub fn x_dir() -> Option<PathBuf> { user_config_dir().map(|d| d.join("x")) }` in config.rs (next to `themes_dir`, `doc_dir`, `test_resources_dir`); it follows XDG/APPDATA/Library automatically. Test location logic via `config_dir_from(System, var)`, which takes a fake environment (see `config_folder_of_each_system`).

### 8. Update the downloadable test files
Decision 0012: push to the `test-resources` repo, change `COMMIT` in `test_resources.rs`, copy its `SHA256SUMS` to `assets/test-resources.sha256`, add new settings to `SETTINGS` (key -> installed path; the key must be a `[tests]` `Field`), check `cargo test -p c64-ide -- --ignored real_download` (needs network). The test `manifest_contains_every_configured_path` fails if a `SETTINGS` path is not in the manifest.

## Conventions and pitfalls

- **GUI checks must not touch the user's config.** The IDE writes `~/.config/kernal-studio/c64.toml` (and themes, docs, test-resources) when Settings are saved or a recent project/layout changes. Setting only `HOME` is not enough: run with `XDG_CONFIG_HOME=<scratch dir>` **and** `HOME=<scratch>`, copy a c64.toml there (or pass `--config <scratch>/c64.toml`, though themes/doc/test-resources still follow `XDG_CONFIG_HOME`), run under `DISPLAY=:99`, and check the real file's mtime afterwards. Native file dialogs (`rfd` via the portal) do not open under Xvfb: type paths into the fields instead of using "...". The repo-root `c64.toml` is also found as `./c64.toml` when no user file exists: do not let a GUI check save into it.
- Tests use the repo-root `c64.toml` or `C64_CONFIG`, never the user config; ROM/KickAss/Dormann dependent tests print `SKIPPED` when not configured.
- Values addressed by **index in `fields()`**; `Page::group()` hardcodes group numbers 0 to 4. Inserting a group or field in the middle silently shifts everything.
- `Config::load` is all-or-nothing: a bad type anywhere makes every `read_*` return its default, so the IDE "forgets" settings rather than erroring. Writers keep the text; writers that parse with `toml_edit` fail with a message only if the TOML is syntactically invalid.
- Write defaults as *absent keys* (joystick, tab width, video; toolbar groups store the exceptions: `toolbar_hidden` for groups shown by default, so newly added groups show, `toolbar_shown` for those hidden by default, `ToolbarGroup::shown_by_default`). A simple `[section] key` is written with the private `config::write_key(path, section, key, Option<Item>)` (keeps the value's comment, removes the key and the empty section). Remove the section when it becomes empty.
- Preserve comments: replace values in place keeping `decor` (see `write_fields`, `project_dir::write`); never rebuild a file with `toml::to_string` when it is user-edited. `project_dir::replace` is only for IDE-owned files.
- Relative paths in `c64.toml` stay relative to the current folder (decision 0005); the IDE never absolutizes them. Paths downloaded by `test_resources` are absolute.
- Settings text widgets whose id comes from the label need a stable id (`Grid::new("settings-...")`, `id_salt`): the language can change while the window is open.
- `labels`/`help` of `Field` and `Page::keywords` are `tr!`/`tr_noop!` literals: translate with `c64_i18n::translate(...)` where shown; the i18n scan needs a single literal.
- Language changes immediately on save through a global; other settings apply only when the `Saved` handler in `app.rs` re-reads them. A setting added to `save()` but not re-read in `app.rs` is saved yet not applied until restart.
- `save()` writes sequentially with `and_then`; on a failing writer the earlier ones are already on disk and the `saved_*` copies are not updated.
- Download result paths are written straight to the file (`update_fields`) when it ends, even if the window is closed; the open window's `values` and `saved` are patched so they do not show as modified.
- `Project::open` accepts a folder or the path of a `.c64/*.toml` file; do not assume `.c64/` exists (created by `ensure` on first write, with `.gitignore`).
- The `System` enum (`Freedesktop/Windows/MacOs`) is private; test platform behaviour through `config_dir_from` and `installed_doc_dir_from`.

## Verify

- `cargo test -p c64-ide config` (read/write, locations, comments kept), `cargo test -p c64-ide project` (project model and `.c64/`), `cargo test -p c64-ide settings_ui`, `cargo test -p c64-ide test_resources` (manifest, offline install).
- `cargo test -p c64-i18n` after any new text (missing/unused/duplicate/placeholder errors name the catalog file).
- `cargo clippy --workspace --all-targets` and `cargo fmt --all`.
- Network only: `cargo test -p c64-ide -- --ignored real_download`.
- These tests need no ROMs or KickAss (they use temp folders). Emulator/integration tests (`cargo test -p c64-tests`) need the repo-root `c64.toml`.
- Manual: Xvfb GUI check as described in the first pitfall; open File > Settings (Ctrl+,), change the value, Apply, confirm the live effect and that comments in the scratch c64.toml survive.

## Related decisions (`docs/decisions/`)

- `0005-settings.md`: Settings and `c64.toml`
- `0006-projects.md`: Projects and the `.c64/` folder
- `0003-platforms-and-packages.md`: Linux, Windows and macOS
- `0002-english-and-translations.md`: English project, translated interface
- `0011-pal-and-ntsc.md`: PAL and NTSC
- `0010-sid.md`: SID
- `0008-vic-ii.md`: Cycle-exact VIC-II
- `0012-comparison-with-vice.md`: Fidelity measured against VICE
- `0014-snapshots-and-rewind.md`: Snapshots and rewind
- `0015-keyboard.md`: Keyboard
- `0016-control-ports.md`: Control ports: joysticks, mouse, paddles, light pen
- `0022-c16-and-plus4.md`: Commodore 16 and Plus/4
- `0026-kernalkompiler.md`: KernalKompiler, the built-in assembler
- `0031-memory-view.md`: Memory view
- `0040-split-view-and-session.md`: Split view and session
- `0041-panels-and-layouts.md`: Panels, side bars and layouts
- `0042-windows-and-title-bar.md`: Windows and title bar
- `0043-look-and-fonts.md`: Look: palette, accent, editor themes and fonts
- `0048-documentation-packs.md`: Documentation packs
