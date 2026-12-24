---
name: translate
description: Add, update or review interface translations of Kernal Studio (crate c64-i18n - tr!, tr_noop!, translate, Lang, catalogs locales/fr/*.toml, test catalogs.rs). Use when adding or changing any user-visible text (label, menu, button, tooltip, status or error message, help content), when `cargo test -p c64-i18n` fails (missing, unused, duplicated or placeholder-mismatched entry), or when asked to translate, review or fix a translation; in French "traduis", "corrige la traduction", "texte resté en anglais", "libellé trop long".
---

# Translating Kernal Studio

Kernal Studio is written entirely in English. English texts in the sources are the
translation keys; each other language has a catalog in `c64-i18n/locales/<lang>/*.toml`
(today: `fr`). Rules are in `CLAUDE.md` ("Language: English only, with translations").

## Adding or changing a user-visible text

1. Write the text in English in the code:
   - `tr!("Build the project")` → `&'static str`;
   - `tr!("{n} errors in {file}", n = count, file = name)` → `String` (named
     placeholders only; pre-format numbers such as addresses: `addr = format!("${a:04X}")`);
   - in a `const`/`static`: `tr_noop!("…")`, then `c64_i18n::translate(text)` where shown.
   The argument is always one string literal (`\` continuations allowed).
2. Give a stable id to egui widgets whose id comes from their label (`CollapsingHeader`,
   `ComboBox::from_label`, `Window::new`, `Grid::new`) so that changing the language does
   not reset their state: `.id_salt("…")` / `Id::new("…")`.
3. Add the translation to the catalog of the area, under the `# file.rs` comment of the
   source file that uses it:

   | File | Texts of |
   |------|----------|
   | `common.toml` | several areas |
   | `ide-core.toml` | app.rs, menus, project, build, Git, find, search box, About, title bar |
   | `settings.toml` | config.rs, Settings window, themes, panels (layout.rs), toolbar groups |
   | `emulator.toml` | emulator, its panels, keyboard, joysticks, media, calculator |
   | `editors-help.toml` | sprite, font, bitmap and music editors, documentation tabs, hover help |
   | `docs.toml`, `help-content.toml` | documentation packs, generated pages |
   | `debug-toolchain.toml` | c64-debug, c64-toolchain (assembler and BASIC messages) |
   | `core.toml` | c64-core |

   An entry is `"English text" = "Texte français"`, with the same placeholders. A key lives in exactly
   one file of a language: `grep -rF '"English text"' c64-i18n/locales/` first.
4. Changing an English text changes the key: update the entry of every language (do not
   leave the old key behind).
5. Run `cargo test -p c64-i18n`. It lists missing, unused, duplicated and
   placeholder-mismatched entries with the file to fix. Fix all of them. It scans the
   sources of every crate (tests included, commented lines skipped) for `tr!(` and
   `tr_noop!(` followed by a literal: a text reached another way is not seen.

Not translated (plain English, no `tr!`): console logs, `panic!`/`expect`, test messages,
TOML keys and saved values, file formats, C64 data (PETSCII, BASIC keywords, mnemonics,
KickAss directives), the product name "Kernal Studio".

## Writing style (every language)

Write for the end user: only what is needed to use the application.

- Factual and professional: no familiar wording, no personification ("the IDE does it by
  itself"), no justification.
- No internal behaviour: no storage file (`c64.toml`, `.c64/`), thread, or implementation
  detail, unless the user must act on it. Details belong in the documentation.
- An error says what is wrong, then where to fix it, with the full path
  ("see File ▸ Settings ▸ Tools ▸ Assembler").
- One or two short sentences in a tooltip or under a title; none when the label is enough.
- American "color" in English texts. Shortcuts are shown with `menu::shortcut_text`, keys
  with `joystick::key_label`, never `format_shortcut` or a key name directly.

## French style

Plain space before `: ; ! ?`; « » quotes; impersonal style, infinitives for actions
(« Ouvrir le projet »), never « vous »/« tu »; C64 and programming terms as French
programmers say them (« point d'arrêt », « instantané », « surveillance », « fonte »,
« assembleur »). Keep translations as short as the English so that layouts still fit.

## Reviewing translations

- Read the catalog next to the code that uses each key: the meaning must fit the
  context (button, title, message).
- Check the interface in each language under Xvfb (`DISPLAY=:99`): Settings > Language,
  or `[ide] language = "fr"` in the `c64.toml` given with `--config`. Look for truncated
  or overflowing texts and for texts still in English.
