---
name: code-editor
description: "Map and recipes for the text editor of the Kernal Studio IDE (crate c64-ide) - document.rs (open/save/CRLF, views per area, changes on disk), the editor drawn in app.rs (TextEdit, layouter, gutter, tabs, shortcuts), syntax highlighting (highlight/, theme colours; assembly, BASIC V2/3.5/7.0), folding.rs, saved_folds.rs, find.rs, project_search.rs (find/replace in project), indent.rs, help_topic.rs (hover help, F1), address_link.rs, source_symbols.rs, definition.rs (F2, Ctrl+click), diff.rs + git.rs + git_ui.rs (gutter marks, Git panel), compile.rs (build output). Use to change or add anything in the code editor, its Git panel or its build output - \"ajoute un raccourci clavier / une commande d'édition\", \"nouveau langage à colorer\", \"nouvelle couleur de syntaxe\", \"info-bulle au survol\", \"une action Git\", \"affiche les erreurs de compilation autrement\", \"numéros de ligne\", \"marge\", \"replier le code\", \"chercher/remplacer\", \"aller à la définition\", \"indentation\", \"fichier modifié sur le disque\" - or when a task mentions Document, Language, TokenKind, EditorColor, Folding, FindBar, ProjectSearch, HoverHelp, HunkPopup, GitView, Repo, CompilePanel, pending_goto, indent_keys, disk_bar, editor() in app.rs."
---

# Code editor of Kernal Studio

`app.rs` below stands for `IdeApp`: `c64-ide/src/app.rs` and its modules `c64-ide/src/app/*.rs` (which function is where: skill `ide-ui`).

All paths below are in `c64-ide/src/` unless stated. Names (not line numbers) are given: grep them.
Rules of the project (English only, `tr!` + French catalog, GUI checks under Xvfb `DISPLAY=:99`,
decisions in `docs/decisions/`) are in `CLAUDE.md`; for texts see the `translate` skill.

## Map

| File | Role |
|---|---|
| `document.rs` | `Document`: one open file, or a documentation tab; it can be shown in several areas. `id: DocId`, `text`, private `saved_text`, `crlf`, `language`, `folding`, caches (`highlight_cache`, `tokens_cache`, `diff_cache`, all keyed by a hash of the text), `git_base`. `open` (UTF-8 only, CRLF -> LF), `save` (tmp file + rename, CRLF restored), `reload`, `is_dirty`, `tokens()`, `hunks()`, `char_index(line,col)` / `line_col(idx)` (1-based, in chars), `set_path` (rename), `set_language`, `take_folds`; what belongs to one area (folding, scroll, asset editor) is swapped by `use_view(area)`, with `move_view`/`drop_view`/`scroll_in`/`hide_assets` (decision 0040); `undo_view`; changes on disk (decision 0038): `disk_stamp` (mtime+len), `disk_change: Option<DiskChange {Changed, Deleted}>` (bar), `check_disk() -> DiskCheck {Same, Changed(text, crlf), Deleted}`, `accept_disk`, `keep_mine` (asset and documentation tabs always answer `Same`). `asset: Some(AssetEditor)` = sprite/font/bitmap/music/SID tab, `help: Some(HelpTab)` (`from_help`, decision 0049) = documentation tab with an empty path: `text` is empty, the text editor code is skipped; `is_text()` = neither. |
| `highlight/mod.rs` | `TokenKind` (Text, Comment, Mnemonic, IllegalMnemonic, Directive, Preprocessor, Number, String, Label, MultiLabel, Keyword, Constant, Function, Operator, LineNumber), `Token {range: byte range, kind}`, `Language {KickAss, Basic, Basic7, Basic35, Plain}` with `from_path` (`asm s a inc kick ka` -> KickAss, `bas` -> Basic, anything else Plain; never gives `Basic7`/`Basic35`), `for_machine(machine)` (app.rs turns every BASIC tab into `Basic7` on a C128 project, `Basic35` on a C16/Plus4 one, each frame, through `Document::set_language`, which drops the caches; decisions 0021, 0022), `tokenize`, `label` (status bar), and `layout_job(text, language, font, color_fn)` -> egui `LayoutJob`. Lexers are pure (no egui). |
| `highlight/kickass.rs` | `tokenize` for KickAss/KernalKompiler sources. Word lists: `MNEMONICS`, `ILLEGAL_MNEMONICS`, `OTHER_CPU_MNEMONICS`, `DIRECTIVES`, `PREPROCESSOR`, `KEYWORDS`, `CONSTANTS`, `FUNCTIONS`, `OPCODE_CONSTANT_MODES`; `Prev` enum = "are we at statement start" (a mnemonic is only coloured there). |
| `highlight/basic.rs` | `tokenize` (V2), `tokenize_v35`, `tokenize_v7`, all through `tokenize_dialect(text, Dialect::{V2, V35, V7})`. Word lists: `KEYWORDS`, `KEYWORDS_V35` (3.5 and 7.0), `KEYWORDS_V7`; `FUNCTIONS`, `FUNCTIONS_V35` (3.5 and 7.0), `FUNCTIONS_V35_ONLY` (RLUM), `FUNCTIONS_V7`; `CONSTANTS` (TI$ TI ST), `CONSTANTS_V35` (ER EL DS$ DS, both). Line numbers at line start, `REM` comment, `?` = PRINT. Keywords match without spaces (`FORI=1TO10`); a variable name stops only at a V2 keyword or function. |
| `theme.rs` | `EditorColor` enum + `EDITOR_SLOTS` (TOML key, label, group) + `EDITOR_BUILTINS` (2 themes x 4+15 colours) + `Theme::token(TokenKind) -> Color32` (the TokenKind -> EditorColor map). `theme_ui.rs` has the preview (`editor_preview`, `SAMPLE`, `SAMPLE_BASIC`). |
| `app/editor.rs`, `app/gutter.rs`, `app/links.rs`, `app/search.rs` (children of `app.rs`; the rest of this row: skill `ide-ui`) | `areas_view` -> `area` -> `tabs_bar(ui, area, rect)` + `editor(ui, area)` (see below) or `help_tab`. `handle_shortcuts` (global keys, consts `SC_*`), `menus` (Edit / View menus as `menu.rs` `Menu`/`Item`; drawn by `menu_bar`, also listed by the search box, decision 0037), `indent_keys` (free fn, Tab/Enter/Backspace), `fold`, `editor_selection`/`editor_range`, `open_find`, `find_request`, `replace_text`, `help_at_cursor` (F1), `track_hover` + `hover_popup` (`HoverHelp`), `editor_links` (Ctrl+click definition, Ctrl+Shift+click memory), `definition_target`, `definition_at_cursor` (F2), `editor_menu` (right-click: cursor moved there; Go to definition, Run to cursor, Set next statement), `jump` / `go_back` (Alt+Left, `back` history), `show_hunk_popup` (`HunkPopup`), `disk_bar`, `share_undo`, `copy_cursor`, `split_tab`/`move_tab`/`close_tab`, `open_file` -> `load_document`, `file_symbol` (tree and tab icon), `build`, `after_head_change`, `apply_actions` (`Action::GotoLine`), free fns `word_rect`, `editor_id`, `paint_results`, `paint_fold_arrow`, `char_to_byte`, `other_sources`, `definition_sources`, `is_basic_file`. |
| `fonts.rs` | Fonts of the editor and of the documentation (decision 0043): `Fonts {editor, docs}` of `TextFont {family, size}`, egui families `editor_family()`/`docs_family()` declared by `install`, `families(ctx)` (fonts of the system, read in a thread), `set_docs_style`. `IdeApp::apply_fonts` follows the settings; `IdeApp::font_size` is the zoomed size. Draw code with `FontId::new(self.font_size, fonts::editor_family())`, not `FontId::monospace`. |
| `folding.rs` | `regions(text, tab_width)` (blocks from indentation, and `//region …` / `//endregion` pairs found by `marked_regions`; always nested), `Folding` (per document: `sync`, `region`, `toggle`, `toggle_around`, `fold_all`, `unfold_all`, `reveal`, `apply(galley)` -> galley with folded rows collapsed to zero height via `collapse`, `settle` keeps cursor out of hidden lines, `take_scroll`, `last_cursor`, `folds`/`restore`/`take_changed` for saving). Lines numbered from 0 (`Fold::line` from 1). |
| `saved_folds.rs` | `SavedFolds`: folded blocks per file in `.c64/folds.toml` (`load`, `of`, `set`, `moved`, `deleted`, `save`). `IdeApp::sync_folds` (end of frame, after a save, before a project closes) takes `Document::take_folds`; `open_file` calls `Folding::restore`, which drops the blocks not found. |
| `find.rs` | `FindBar` (bar above the text: `open`, `show` -> `Option<Request>`, `matches` cached), `Mode {Find, Replace, GoToLine}`, `Request {Changed, Next, Previous, Replace, ReplaceAll, GoTo(line,col), Close}`, `find_all`, `next`, `previous`, `first_from`, `replace`, `record_undo`. Positions are char indices. |
| `project_search.rs` | Find/replace in the whole project (decision 0037): `sources(tree, open_tabs)` (text files of the tree minus assets and their generated exports; open tabs' text), `search` -> `Vec<FileHits {path, open, lines: Vec<LineHit {line, text, ranges, first, included}>}>` (stops at `MAX_RESULTS`), `replace_lines(text, query, options, with, skipped_lines)`, `ProjectSearch` (content of the Code tab of the search box `finder.rs`, decision 0037: `load(replacing, sources)`, `search(query)`, `keys`, `contents(ui, root, query_id, keys) -> Option<Outcome {Open(path, char range), ReplaceAll(files)}>`). App side: `open_finder(ctx, Tab::Code, replacing)`, `replace_in_project` (open tabs through `replace_text`, other files via `Document::open` + `save`), `Action::Select/FindInProject/ReplaceInProject`, `SC_FIND_IN_PROJECT`/`SC_REPLACE_IN_PROJECT` (Ctrl+Shift+F/H, consumed before Ctrl+F/H). |
| `imports.rs` | `update(text, file, main, renamed)`: paths of `#import`, `.import`, `LoadBinary`… after a renaming or a move (decision 0038), called by `IdeApp::update_imports` from `rename_entry` and `move_entry`; `IdeApp::change_source` writes the result (tab or disk), also for "Replace all". |
| `indent.rs` | Global `tab_width()`/`set_tab_width` (atomic, from `[editor] tab_width` in c64.toml), `tab`, `untab`, `newline`, `backspace` (take/return `(start,end)` char selection), plus `unit`, `pad_to_stop`, `code_block` used by generated files (templates, sprite/font exports). |
| `help_topic.rs` | `HoverData` (instruction sets and KickAss directives of the loaded packs, built by `Docs::index_parts`, read with `docs.hover_data()`), `topic_at(tokens, text, byte, &HoverData) -> Option<Found>` (Mnemonic/IllegalMnemonic -> `Topic::Instr(manual, instr)` in the set chosen by the last `.cpu` before it: `_65c02`, `dtv`, else 6510; Directive -> `Topic::Directive(manual, keyword)`), `Topic::link(docs) -> Target`, `guess_modes` (`c64_docs::instructions::Mode` from the operand), `popup(ui, found, docs) -> Option<Follow {target, new_tab}>` (tooltip content and its clicked link). No help data in the code (decision 0048): it comes from the packs `6510`, `65c02`, `dtv`, `kickass-directives`; display in `help_ui.rs`. |
| `address_link.rs` | `address_at(language, tokens, text, byte, resolve) -> Option<AddressLink {range, addr}>`: numbers (rules per language) and, for KickAss, names. `FIRST_OBVIOUS = $100`. |
| `definition.rs` | Decision 0036. `link_at(language, tokens, text, byte) -> Option<Link {range, wanted}>`, `Wanted {Name{name, scope}, Import(file), BasicLine(n)}` (names not on a token other than Operator; `#import`/`.import source` strings; numbers after GOTO/GOSUB/THEN/RUN), `basic_line`, `find(name, scope, current, others)` (innermost scope first, current file then others, by `source_symbols::places`). |
| `source_symbols.rs` | `places(tokens, text)` = where every name is defined (labels, `.const/.label/.var/.macro/.function/.pseudocommand/.namespace`, full scoped name + byte range). `Source::new(tokens, text)` = `.const`/`.label` definitions with scopes (`.namespace`, `name: {}`), `scope_at`, `resolve(name, scope, current, others, symbols) -> Option<Named {value, is_label}>` (current file, then last build symbols, then other files if they agree). |
| `diff.rs` | `hunks(old, new) -> Vec<Hunk {old: Range, new: Range}>` (Myers, 0-based lines, >1000 edits -> one block), `HunkKind {Added, Modified, Deleted}`, `Hunk::old_lines`, `revert(new, old, hunk)`. |
| `git.rs` | No GUI. `Repo` (`discover`, `init`, `status` -> `Status`, `branches`, `check_branch_name`, `create_branch`, `switch`, `stage`, `stage_all`, `unstage`, `commit`, `remotes`, `push_command` -> `PushJob::run`, `head_text`), `Change` (letter, label), `Entry`. Private `git()`/`git_os()` run the system `git` (no libgit), `GIT_TERMINAL_PROMPT=0`, stdin null. |
| `git_ui.rs` | `GitView` (state + panel): `set_project`, `tick(now, events)` (3 s refresh, push thread result), `refresh`, `request_refresh`, `take_head_changed`, `file_change`, `dir_changed`, `head_text`, `badge`, `ui` -> `branch_bar`, `commit_box`, `file_lists`; `GitEvent {Status(msg,is_error), OpenFile, SaveAll}`; `change_color`. |
| `compile.rs` | `CompilePanel`: `start` (thread "assembler", mpsc), `poll` -> `Finished {prg, debug, symbols, run_after}`, `summary` (status bar text), `ui` (panel, returns clicked `(file, line, col)`), `is_busy`. Data comes from `c64_toolchain::BuildOutput {success, prg, diagnostics: Vec<Diagnostic {severity, file: Option<PathBuf>, line, column, message}>, symbols, debug, log}`. |
| `areas.rs`, `session.rs`, `finder.rs`, `new_file.rs` | Shell around the editor, detailed in `ide-ui`: areas and their tabs (0040), view kept in `.c64/session.toml` (areas, tabs, cursor, scroll; 0040), search box Ctrl+Space with `Tab {All, Commands, Code, Docs}` (0037), `FileKind` of the New file menu (0006). |
| `breakpoints.rs` | `Breakpoints` (`lines_of(file)` -> `(line, Option<resolved>)`, `toggle_line`, `execution_line(snapshot)`, `moved`, `deleted`, `set_debug`); the editor only reads/toggles it. See decision 0029 for the rest. |

## How it works

**Frame order (`eframe::App::ui`)**: `handle_shortcuts` (only if not `is_blocked()` and the search box is closed; when the C64 has the keyboard only full screen, F12/Shift+F12, Ctrl+Shift+0-9, rewind and the step keys stay with the IDE) -> `emu.update` -> `follow_execution` -> `git.tick` -> `watch_disk` -> `after_head_change` -> `compile.poll` (on failure opens the Compiler pane, on success feeds symbols + debug info to emulator/breakpoints) -> menu, toolbar, status bar, panels -> `areas_view` (one `editor` per area) -> windows, search box -> `hover_popup`, `show_hunk_popup`, `dialogs` -> `git_events` -> `apply_actions` (`Action` queue, e.g. `OpenFile`, `GotoLine`, `Save`, `Build`) -> `sync_breakpoints` -> `sync_folds` -> session.

**`IdeApp::editor(ui, area)`** (dispatches to `help_tab`, `asset_tab` or `text_tab`; helpers `find_bar`, `take_jump`, `Gutter`), in this order:
1. `doc.use_view(area)`; documentation tab -> `help_tab`, asset tab -> `asset.ui()`, and return. No tab -> placeholder.
2. `disk_bar`, then the find bar (`self.find.show`, focused area only) *before* the text, since a replacement changes `doc.text`.
3. Compute theme, `bp_lines`, `exec_line` (only when the machine is paused), `hunks = doc.hunks()`.
4. Pending jumps: `self.pending_goto` (line, col from 1) and `pending_select` (char range) are consumed here, by the focused area only, after `folding.sync` + `folding.reveal(line)`; scrolling must be requested *inside* the `ScrollArea`, so it is done right after `TextEdit::show`.
5. `layouter` closure: highlight `LayoutJob` cached in `doc.highlight_cache` keyed by hash of (text, theme, font size); wrap disabled (`max_width = INFINITY`: **one galley row = one text line**, everything else relies on this); then `folding.apply(galley)`.
6. `share_undo`, then `indent_keys(ui, editor_id, &mut doc.text)` (returns true when it edited, to scroll to the cursor), *before* the `TextEdit`: it removes Tab/Shift+Tab/Enter/Backspace key events (without Ctrl/Alt/Cmd) from `input.events` and edits text + cursor itself via `TextEditState`.
7. Gutter (`Gutter::show` in `app/gutter.rs`, returns a `GutterClick`; its click area is laid after the `TextEdit`, as high as the text; left of the `TextEdit`, inside the same `horizontal_top`, width = git strip 6 + breakpoint dot + line-number digits + fold arrow): painted row by row from `output.galley.rows`, skipping `folding.is_hidden(n)`. Order per row: Git strip/deletion triangle, execution band, line number, fold arrow (+ "..." chip after a folded header, or `Folding::label`: description of a folded `//region` in a box, whose header row `collapse` leaves blank), breakpoint dot (filled; hollow if `resolved == Some(false)`), execution arrow. One click handler: x in fold zone -> toggle fold; x in the Git strip over a hunk -> `HunkPopup`; anywhere else -> `bps.toggle_line(path, line)`. Colours of the gutter marks (breakpoint red, Git green/blue/red, execution yellow) are hard-coded, not theme slots (decision 0043); only line numbers (`EditorColor::LineNumbers`), background, selection, cursor and syntax come from the editor theme.
8. After the `TextEdit`: `folding.settle` (cursor out of folded lines), `track_hover`, `editor_links`, set `HunkPopup`, apply `goto`, `focus_editor`, store `self.cursor = (line, col)` (shown in the status bar, used by F9, F1, run-to-cursor), `editor_menu` on a right click.

**Tokens vs layout job**: `layout_job` tokenizes for colouring; `Document::tokens()` tokenizes again (cached) for hover, Ctrl+click and `source_symbols`. Both are keyed by text hash, recomputed only on change. Byte ranges everywhere in tokens; egui cursors are char indices: convert with `char_to_byte` / `word_rect`.

**Shortcuts**: `SC_*` constants at the top of `app/shortcuts.rs`; consumed in `handle_shortcuts` inside one `ctx.input_mut`. Order matters: variants with more modifiers first (`SC_FOLD_ALL` before `SC_FOLD`, `SC_SAVE_ALL` before `SC_SAVE`). Find/Replace/GoTo/F3 only when `active_text().is_some()`. Function keys are preferred to Ctrl+Shift+symbol (layout independence, decision 0035). F1 = help, F2 go to definition (Alt+Left back), F3 find next, F4 fold, F5 build+run, F6 calculator, F7 build, F8 run, F9 breakpoint, F10/F11 step (Ctrl+F10 run to cursor, Ctrl+Shift+F10 set next statement), F12 quick load, Shift+F12 quick save.

**Jump to a place** (build error, debugger stop, Git/other): push `Action::GotoLine(path, line, col)`; `apply_actions` opens the file, sets `pending_goto` and `focus_editor`. `follow_execution` does the same on each emulator stop.

**Build**: `IdeApp::build` saves all, picks `Assembler::{Basic, Basic7 (C128), Basic35 (C16/Plus4), KernalKompiler, KickAss(from c64.toml)}`, calls `compile.start(assembler, main, defines, out_dir, run, ctx)` (thread; `defines` = video standard and machine symbols, output in `build/`). `CompilePanel::ui` lists `diagnostics` as monospace labels `file:line:col  Error|Warning: message`, clickable only when `d.file` is `Some`; `build.log` behind the "Assembler log" toggle. Only `.asm`/`.bas` main files build.

**Git**: `GitView` owns the `Repo` and `Status`; re-read after each IDE action (`git.request_refresh()` in `save`, create/rename/delete) and every 3 s. When HEAD or branch changes (`take_head_changed`), `after_head_change` reloads clean tabs, closes tabs of vanished files, refreshes the tree and calls `doc.set_git_base(git.head_text(path))`. The gutter diff compares the editor text with `git show HEAD:./file` (`git_base`), not the index. The revert popup changes the editor text only (file still to save). Long operations (push) run in a thread with a `Receiver` polled in `tick`.

**Folding** never edits the text: the `TextEdit` keeps the whole text, folded rows are collapsed in the galley. Anything that must be visible (jump, search result) calls `folding.sync(&text)` then `folding.reveal(line0)`.

**Find**: the selection is reduced by egui when the editor loses focus, so the app keeps `selected_result`; `editor_selection` merges both. A text change outside the `TextEdit` (`replace_text`, hunk revert uses plain `doc.text =`) must go through `find::record_undo` to be undoable as one step.

## Recipes

### 1. Add an editor keyboard command (global shortcut + menu entry)
1. Add `const SC_X: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::...)` near the others in `app/shortcuts.rs`; check it does not collide (grep `SC_`, F-keys list above, and `keymap.rs` which forwards keys to the C64 when it has the keyboard).
2. In `handle_shortcuts`, add `if i.consume_shortcut(&SC_X) { ... }` in the right place (more-specific modifier combos first). Inside `ctx.input_mut` you only have `&mut self` fields; for work needing `&egui::Context` set a local flag (like `help_at_cursor`, `open_find`) and act after the closure.
3. Implement as a method on `IdeApp` working on `self.active_text()` -> `self.docs[a]`. Copy `fold` (changes doc state) or `help_at_cursor` (reads `self.cursor` + `doc.tokens()`).
4. Menu: `m.item(Item::new(tr!("...")).keys(SC_X).enabled(has_text))` in `IdeApp::menus`, under Edit (find, go to) or View (zoom, folds). The search box lists it too, nothing more to do.
5. Text-changing commands that must be one undo step: copy `replace_text` (loads `TextEditState`, `find::record_undo`, sets cursor, `store`). Pure logic goes in a testable module (`indent.rs`/`find.rs` style: functions on `&mut String` + char selection) with unit tests.
6. Keys that must act *inside* the `TextEdit` before egui does (Tab-like, no Ctrl): extend the `match key` in `indent_keys`, delegating to a new function in `indent.rs`; return `false` from the `retain` closure to swallow the event.
7. French catalog entries in `c64-i18n/locales/fr/ide-core.toml` (section order follows the source file), `cargo test -p c64-i18n`. Add a new shortcut to the tables of `features.md`.

### 2. Support a new file type / language highlighting
1. `highlight/mod.rs`: add a `Language::Foo` variant; extend `from_path` (lower-cased extension), `tokenize`, `label` (status bar, `tr!` unless a proper name like "BASIC"). Fix every exhaustive `match` (rustc lists them): `address_link::address_at` (`Language::Plain => false`), `definition::link_at`, `is_basic_file`, the icon in `file_symbol` (`Symbol::AsmFile`/`BasicFile`, colour in `icons::file_color`), `FileKind` (`new_file.rs`) for the New file menu, `track_hover` (hover only for `KickAss`), `other_sources`.
2. New lexer `highlight/foo.rs` (`pub mod foo;`) with `pub fn tokenize(text: &str) -> Vec<Token>`: tokens must be sorted, non-overlapping byte ranges on char boundaries (`layout_job` fills gaps with `Text`); copy the structure of `basic.rs` (small) or `kickass.rs`. Reuse existing `TokenKind`s so every theme works; for a new class see recipe 3. Tests inside the file (`kinds_of(text, &tokens)` helper in `highlight/mod.rs`), include non-ASCII input.
3. Also add the sample to `theme_ui.rs::editor_preview` only if the theme preview should show it.
4. If the file can be built/run, wire `IdeApp::build` (extension checks, `Assembler` variant in `c64-toolchain`) and `Project` (`project.rs` main file guess `guess_main`, templates). Plain text editing works without any of this (`Language::Plain`, any UTF-8 file opens; binary files are refused by `Document::open`).
5. Folding, find, indentation, gutter, Git diff are language-independent; nothing to do.
6. `cargo test -p c64-ide highlight`.

### 3. Add a highlight token class (with theme colour)
1. `highlight/mod.rs`: new `TokenKind::Foo`.
2. Lexer(s): emit it (`push(&mut tokens, start, i, TokenKind::Foo)` in `kickass.rs`, `Token {..}` in `basic.rs`); add a test.
3. `theme.rs`: add `EditorColor::Foo` **at the end of the enum** (order = slot order = colour array order), add a `slot("foo", tr_noop!("Foos"), tr_noop!("Syntax"))` at the end of `EDITOR_SLOTS`, map it in `Theme::token`, append one colour to **each of the 2** arrays of `EDITOR_BUILTINS` (comment above lists the order; update it), and update the test `builtins_have_one_color_per_slot` (`EditorColor::Foo as usize + 1`). When changing a colour of a built-in theme, keep the old set in `FORMER_BUILTINS` (`Theme::updated`). Existing user themes keep working: `from_table` falls back to the default for a missing key.
4. French label in `c64-i18n/locales/fr/settings.toml` (where "BASIC line numbers" lives), `cargo test -p c64-i18n`.
5. Check other `match` on `TokenKind` (rustc), e.g. `address_link.rs` and `source_symbols.rs` only look at some kinds.
6. If the new class has hover help or links, see recipes 4 and the address-link rules.

### 4. Add a hover tooltip kind
Current flow: `track_hover` (app.rs; KickAss only; picks the token under the pointer via `doc.tokens()` and `help_topic::topic_at`) -> `HoverHelp {area, path, found, rect, since, popup}` -> after `HOVER_DELAY` (0.45 s) `hover_popup` draws an `egui::Area` (Order::Tooltip) calling `help_topic::popup`, whose returned `Follow` opens a documentation tab (`show_help(target, new_tab)`). Without the packs there is no hover help.
1. New topic: add a variant to `help_topic::Topic` (and a `link` arm), produce it in `topic_at` from the right `TokenKind` (e.g. `TokenKind::Label` -> look up the symbol), add the content branch in `popup` (use `tr!`, `c64_i18n::translate` for static data texts).
2. F1 (`help_at_cursor`) uses the same `topic_at`/`link`, so it follows automatically.
3. A tooltip that is not documentation (e.g. value of a label): add a second path in `track_hover`/`HoverHelp` rather than overloading `Found`; keep `rect` from `word_rect(output, text, &range)`; pop-up must stay open when the pointer is over it (`over_popup`).
4. BASIC has no hover today: remove the `doc.language == Language::KickAss` condition in `track_hover` and handle `Language::Basic` tokens in `topic_at`.
5. Tests: `help_topic.rs` tests (`sample_data()` builds a small `HoverData` by hand; `every_lexer_word_has_help` checks every lexer word against the packs' sources in `../docs/manuals/{6510,65c02,dtv,kickass-directives}` when they are there: if you add words to `DIRECTIVES`/`MNEMONICS`, add the keyword or instruction to those sources). Texts into `locales/fr/` (`editors-help.toml` / `ide-core.toml`, grep an existing popup text to find the file).

### 5. Add a Git action
1. `git.rs`: add a `Repo` method calling `self.run(&[...])` or `run_paths` (paths are made relative to the project; `-- .` scoping), returning `Result<String, String>` with git's own message as error. Add a test with the helper `setup()` (needs `git` installed; it returns `None` and skips otherwise).
2. `git_ui.rs`: add the button/menu in `branch_bar`, `commit_box` or `file_lists`; call the method and route the result with `self.report(events, result)` (pushes `GitEvent::Status` and re-reads state). Slow or network operations: copy the push (`std::thread::spawn` + `mpsc` receiver field polled in `tick`, `ctx.request_repaint()`, spinner while pending).
3. If the app must react (open a file, save before, reload tabs): add a `GitEvent` variant and handle it in the `for event in take(&mut self.git_events)` loop of `eframe::App::ui` (copy `GitEvent::SaveAll`). Changes that move HEAD are picked up through `take_head_changed` -> `after_head_change`.
4. Per-file marks: `change_color`, `Change::letter`/`label`; the project tree uses `git.file_change` / `dir_changed`, tabs show it in `tabs_bar`.
5. Gutter/hunk popup actions: extend `show_hunk_popup` (app/editor.rs) with another button next to "Revert"; use `crate::diff` helpers (add pure functions and tests to `diff.rs`).
6. Catalog: `locales/fr/ide-core.toml` (Git panel section). Record a decision (0039 is the base; add a new numbered file if behaviour is notable). Operations like pull/fetch/stash/history are explicitly *not* in the IDE yet (0039).

### 6. Change how build errors are shown
- Panel content: `CompilePanel::ui` in `compile.rs` (diagnostic line format `"{place}{kind}: {message}"`, colours from `ui.visuals()`; click returns `(file, line, col)`; `Action::GotoLine` does the jump, folds revealed, cursor placed at `char_index(line, col)`).
- Status bar text: `CompilePanel::summary` (also drives the Compiler pane badge in `eframe::App::ui` via `compile_badge`).
- Opening behaviour: in `eframe::App::ui` after `compile.poll()` (`done.prg.is_none()` -> `layout.set_open(Pane::Compiler, true)`).
- Squiggles/markers in the editor for diagnostics do not exist: you would pass `build.diagnostics` for the current file into `editor()` (like `bp_lines`/`exec_line`), draw in the gutter loop (one more mark) and/or underline via `word_rect`; keep them keyed by path (`c64_toolchain::same_file`) and clear them on text change or new build.
- Diagnostics are produced by `c64-toolchain` (see the `toolchain` skill: KickAss output parser, built-in assembler, BASIC checker, decisions 0026/0027); change the message/position there, not in the panel. Diagnostics with `file: None` are not clickable.
- Texts: `tr!` + `locales/fr/ide-core.toml` (compile.rs section at the top).

### 7. Change the gutter (new mark, column, click behaviour)
Everything is in `app/gutter.rs`: add the width in `Gutter::new`, a per-line data vector there (like `changes`), draw in a method called by the row loop of `Gutter::show` (like `breakpoint_marks`, with `GutterRow { n, y, h }`), hit-test in `Gutter::clicked` and return what was clicked in `GutterClick`, applied at the end of `text_tab`. Hidden (folded) rows are skipped, and line numbers are 1-based while `n` is 0-based.

### 8. Change find / folding / indentation / address-link behaviour
- Find: pure logic in `find.rs` (`find_all`, options), bar UI in `FindBar::show`, wiring in `find_request`; update decision 0034 text if semantics change.
- Folding rule: `folding::regions` (+ its tests); UI in `app/gutter.rs` and `fold`.
- Indentation: `indent.rs` functions; width setting `[editor] tab_width` (`config.rs` `EditorSettings::tab_width`, `read_tab_width`, `write_tab_width`; Settings UI in `settings_ui.rs`; applied at startup and after Settings save with `indent::set_tab_width`).
- What counts as an address: `address_link::address_at` (number rules per `Language`) and `source_symbols` (names); the Ctrl+Shift+click action is in `IdeApp::editor_links` / `address_at` (`layout.set_open(Pane::Memory, true)`, `emu.show_address`). Other-file definitions are read once while Ctrl is held (`link_sources` for values, `definition_sources` for go to definition).
- Go to definition: what is a link in `definition::link_at`, what is a definition in `source_symbols::walk` (the `Found` callback; add a directive there and `places` picks it up), import paths resolved from the file's folder then the project root in `IdeApp::definition_target`.

## Conventions and pitfalls

- **One row per line**: never enable wrapping in the editor `TextEdit` (gutter, folding, find highlights, `paint_results` and hunk marks index `galley.rows` by line number).
- Units: lexers and `Token` = **bytes**; egui cursors, `find`, `indent`, `Document::char_index/line_col` = **chars**; folding, diff, hunks = **0-based lines**; `GotoLine`, `line_col`, build diagnostics, breakpoints = **1-based lines/columns**.
- The `TextEdit` widget id is `editor_id(area, &doc.path)`, one per area (decision 0040); outside `editor()`, use `self.text_id(i)`. `share_undo` moves the undo history between the widgets of a document. `doc.folding`/`scroll`/`asset` are those of the area given to `doc.use_view(area)`. The id is used to load/store `TextEditState` to move the cursor or read the selection (`pending_goto` writes it after `show`). Renaming a file changes the id (state is lost, fine).
- `indent_keys` runs only when the editor has focus and swallows events; global shortcuts that use Tab/Enter without modifiers would never fire in the editor. Ctrl/Alt/Cmd combos are left to egui.
- egui `TextEdit` inserts real `\t`; the IDE never wants them: soft tabs only via `indent.rs`.
- The highlight cache hash includes theme and font size; if a new input changes colouring (e.g. a setting) it must be added to that hash in the layouter, or stale colours persist.
- `Document::reload` (after branch switch) keeps the caches; they are hash-keyed so it is safe, but it must only be called on clean documents (`after_head_change` checks `is_dirty`).
- Saving: `safe_write::write_atomic` (tmp file `name.ext.tmp~`, synced, renamed; links and permissions kept, read-only files refused); CRLF files stay CRLF (internal text is always LF). Do not write files with `fs::write` directly.
- Asset tabs (`doc.asset`) have an empty `text`; every editor feature must use `active_text()` (not `active`) to skip them.
- Git: always the system `git` with `-- .`-scoped paths, errors shown verbatim in the status bar; never prompt (stdin closed). Don't add a git library. Tests that need git must tolerate its absence (`setup()` returns `None`).
- Gutter colours for breakpoints/Git are intentionally not themeable (0043); new theme slots go through `EDITOR_SLOTS` only for syntax/text-area colours.
- Hover help and F1 exist for KickAss only; Ctrl+Shift+click addresses exist for KickAss and BASIC (`POKE`, `PEEK(`, `SYS`, `WAIT`); both ignore Plain.
- `source_symbols` knows only `.const`/`.label`/scopes; KickAss writes no constants in `.sym`, labels need a successful build (decision 0036).
- User-visible strings: `tr!` with named placeholders; static tables use `tr_noop!` + `c64_i18n::translate`. Strings of `Language::label` (`"BASIC"`) are proper names, not translated.
- Menu/shortcut texts shown via `ctx.format_shortcut` adapt to Cmd/Ctrl automatically: use `Modifiers::COMMAND`, not `CTRL`, except for Ctrl+Tab and the Ctrl+click links (`modifiers.command` there too).
- Generated sources (project template, sprite/font exports) must use `indent::code_block`/`unit` so the user's tab width is respected.

## Verify

- `cargo test -p c64-ide` (unit tests of document, highlight, folding, find, indent, diff, git, address_link, source_symbols, definition, help_topic, theme). Focused: `cargo test -p c64-ide highlight`, `... folding`, `... find::`, `... indent`, `... diff`, `... git::`, `... address_link`, `... source_symbols`, `... help_topic`, `... theme`, `... document`.
- `cargo test -p c64-i18n` after any `tr!`/`tr_noop!` change (missing/unused/duplicate/placeholder errors name the catalog file).
- `cargo clippy --workspace --all-targets` and `cargo fmt --all`.
- Needs: `git` in PATH for `git.rs` tests; nothing for the lexer/folding/find/indent tests; no ROMs or KickAss for this domain (build-related tests live in `c64-toolchain`; KickAss tests need Java + KickAss.jar configured in `c64.toml`; the built-in assembler needs nothing). `egui` galley-dependent code (gutter, `Folding::settle`, hover) has no headless tests: check by running the IDE under Xvfb (`DISPLAY=:99`) with an isolated `XDG_CONFIG_HOME` and config (the IDE writes into `c64.toml`; skill `testing`, `scripts/gui-check.sh`).

## Related decisions (`docs/decisions/`)

- `0034-code-editor.md`: Code editor
- `0035-code-folding.md`: Code folding
- `0036-definitions-and-memory-links.md`: Links from the code: definitions and memory
- `0037-search-everywhere.md`: One search box
- `0038-files-changed-and-renamed.md`: Files changed outside, renamed or deleted
- `0039-git.md`: Git integration
- `0040-split-view-and-session.md`: Split view and session
- `0029-breakpoints-and-stepping.md`: Breakpoints, stepping and expressions
- `0030-symbols.md`: Symbols in the debugger
- `0026-kernalkompiler.md`: KernalKompiler, the built-in assembler
- `0027-basic-programs.md`: BASIC programs
- `0041-panels-and-layouts.md`: Panels, side bars and layouts
- `0043-look-and-fonts.md`: Look: palette, accent, editor themes and fonts
- `0048-documentation-packs.md`: Documentation packs
- `0049-documentation-tabs.md`: Documentation in tabs

## See also (other skills)

`translate` (catalog rules), `toolchain` (what produces `BuildOutput`/`Diagnostic`, build panel data), `settings-config` (adding a setting such as `[editor]` keys, Settings pages), `help-docs` (content of the hover/F1 documentation in `c64-docs`), `testing` (Xvfb GUI checks with an isolated config), `asset-editors` (tabs whose `Document.asset` is set).
