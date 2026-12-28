# Kernal Studio

Desktop IDE for Commodore 64 development, in Rust (egui + eframe): editor, KickAss/64tass/ACME/BASIC
build, cycle-exact emulator and debugger. Architecture and its rules:
[docs/architecture.md](docs/architecture.md); design decisions:
[docs/decisions/](docs/decisions/README.md); what is not done yet:
[docs/roadmap.md](docs/roadmap.md). `README.md` and `features.md` are for the users of the
application, `CONTRIBUTING.md` for building it.

## Language: English only, with translations

The project is written **entirely in English**: code, identifiers, comments, doc comments,
test names, commit messages, error and log messages, `c64.toml` comments, documentation and
decision records. Do not add French (or any other language) anywhere except in translation
catalogs.

The user interface **offers translations**. English is the source and default language;
French is available, chosen automatically from the system locale and selectable in
Settings > Language (`[ide] language = "en" | "fr"` in `c64.toml`, absent = system).

### How to write a user-visible text

Use the `c64-i18n` crate (`c64-i18n/src/lib.rs`):

- `tr!("Open project")` returns a `&'static str` in the current language.
- `tr!("Saved {path}", path = p.display())` returns a `String`. Placeholders are named, in
  braces; no format specs: pre-format the value (`addr = format!("${a:04X}")`).
  `{{`/`}}` are literal braces.
- In a `const`/`static`, mark the text with `tr_noop!("…")` and call
  `c64_i18n::translate(text)` where it is shown.
- The argument must be a single string literal (use `\` line continuations for long texts,
  never `concat!` or a variable), because the catalog test finds texts by scanning sources.
- Every text passed to `tr!`/`tr_noop!` needs a French entry in
  `c64-i18n/locales/fr/<area>.toml` (`"English text" = "Texte français"`), with the same
  placeholders. A key must appear in only one catalog file; shared texts go to
  `common.toml`. Remove entries whose text is no longer used.
- What is not shown in the interface (console logs, `panic!`/`expect` messages, test
  assertions, internal identifiers, TOML keys, file formats) stays plain English, without
  `tr!`.

Check with `cargo test -p c64-i18n`: it fails on a missing, unused, duplicated or
placeholder-mismatched translation and names the file to fix.

French style: a plain space before `: ; ! ?`, « » quotes, an impersonal tone with
infinitives for actions ("Ouvrir le projet"), never "vous" or "tu".

## Working on the project

- Never commit or push on `master` (published version) or `develop` (next version): make a branch
  from `develop`, then a pull request to `develop` (skill `pull-request`). `master` only receives
  releases (skill `release`).
- Build and test: `cargo build`, `cargo test --workspace`, `cargo clippy --workspace
  --all-targets`, `cargo fmt --all`.
- `docs/decisions/` has one record per subject, describing the current state. When a design
  choice changes, rewrite its record in the same change, without a history of what it was; a
  new subject gets the next number and a line in `docs/decisions/README.md`.
- GUI checks run under Xvfb (`DISPLAY=:99`), never on the user's desktop:
  `.claude/skills/testing/scripts/gui-check.sh` (scratch copy of the user's configuration; see
  skill `testing`).
- Never put ROMs, the KickAss JAR or copyrighted manuals and programs in the repository, nor
  code from VICE or another emulator.

## Skills: load the domain's skill before exploring the code

Each skill in `.claude/skills/` maps its domain (files, key types, data flow) and gives
step-by-step recipes for the usual requests, so the code need not be re-read to find out how
things are done. Keep them up to date: a change that moves, renames or adds what a skill
describes updates that skill in the same change.

| Skill | Domain |
|-------|--------|
| `ide-ui` | Shell of the IDE: `app.rs` and `app/`, menus, shortcuts, toolbar, panels and side bars, icons, themes, windows |
| `settings-config` | `c64.toml`, Settings window, project `.c64/` folder, XDG paths |
| `code-editor` | Text editor: highlighting, folding, find, indentation, hover help, git gutter, build output |
| `emulation-core` | `c64-core` (CPU, memory, VIC-II, CIA, SID, snapshots) and the emulator thread |
| `machines` | C128, C16 and Plus/4 (MMU, VDC, TED), features that depend on the machine, adding a machine |
| `peripherals` | 1541 drive, datasette, cartridges, D64/T64, keyboard, joysticks and gamepads, audio, video |
| `debugger` | Disassembly, breakpoints, expressions, watches, memory view, SID window, BASIC debugging |
| `toolchain` | KernalKompiler (built-in assembler), KickAss, 64tass, ACME, BASIC tokenizer and checker, debug info |
| `asset-editors` | Sprite, font, bitmap and music (SID tracker) editors and their exports |
| `help-docs` | Documentation packs (`.ksdoc`), documentation tabs, hover help data, docs repositories |
| `user-manual` | Manual of the application (`../docs/manuals/kernal-studio`): what a change makes out of date, screenshots, languages, web site |
| `testing` | Tests, fixtures, VICE references, GUI checks under Xvfb, CI, packaging |
| `pull-request` | Issue, branch, pull request to `develop`, labels, CI, Git hooks; after a merge that changes what the user sees: pull requests of the manual and the site |
| `release` | Version number, changelog, `develop` to `master`, tag, packages, GitHub release |
| `translate`, `add-language` | Interface translations |
| `convert-documentation` | Turn any external document into a `.ksdoc` pack |
| `improve-emulation` | Compare a program with VICE and fix the emulator |
