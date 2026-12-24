# 0043. Look: palette, accent, editor themes and fonts

## Decision

### Interface

- **Two palettes, dark and light, and one accent color**: `theme::Look { mode, accent }`, stored
  in `[ide]` of `c64.toml`. Themes for the whole interface would multiply color slots that few
  people change and make unreadable combinations easy; one accent keeps a personal touch and
  gives a single signal for "this is active".
- **The accent marks what is active**: hovered or open menu item, current tab, layout and panel,
  OK button, selected text.
- **Colors come from the logo**: indigo `#3a34a4`, red `#e8413c`, orange `#f58a2c`, yellow
  `#f4dc3c`, green `#4cc552`, blue `#7db8ff`. Backgrounds are the indigo, very pale in light and
  almost black in dark (`#13121c`), only slightly tinted. The default accent is a brighter
  indigo (`#5a52e8`), since that of the logo would vanish on the dark palette.
- **Contrast is tested**: at least 4.5:1 (WCAG AA) for text on the backgrounds and on every
  ready-made accent. Text on the accent is white or black according to the real contrast; the
  accent used as text is moved towards the text color when needed (`theme::accent_text`).
- **No fixed color for a text**: states and messages use the palette (`success_color`,
  `warning_color`, `error_color`, `main_file_color`).

### Density and menus

- `theme::spacing` is the one place for the density of the interface, applied to every egui
  style.
- Every menu goes through the helpers of `theme.rs` (`menu_button`, `context_menu`,
  `menu_config`): rows about 26 px high, at least 230 px wide, the hovered item filled with the
  accent. egui's own menu style is fixed, so ours has to be passed explicitly.
- Inside menus, ticks (`theme::tick`) replace checkboxes and radio buttons, so that labels stay
  aligned.

### Editor themes

- One color per kind of token, plus background, line numbers, selection and cursor
  (`EDITOR_SLOTS`). "Dark" and "Light" are built in, with the hues of the logo.
- **The pickers are authoritative**: choosing a theme fills them in, and the list shows
  "(modified)" when a color differs. The colors are stored in `[editor_theme]`; a missing one
  takes that of the dark theme.
- **User themes** are TOML files in `themes/editor/` of the configuration folder, in the same
  format. "Import…" copies a file there; an import never replaces a theme. Deleting goes to the
  trash.
- Changes are previewed live while the Settings are open; Cancel goes back.

Colors specific to a panel (breakpoints, gutter strips, C64 palette) are fixed.

### Fonts (`fonts.rs`)

- The font and size of the editor and of the documentation are chosen among the **fonts of the
  system**, listed with `fontique`, which eframe already uses. The editor is offered only the
  fixed-width ones. The rest of the interface keeps its font.
- Two egui families, `editor` and `docs`, always declared: the chosen font, then the built-in
  ones. A font that is not installed gives the default (Hack 14, Ubuntu 13), and the Settings
  say so.
- Code in the documentation has the font of the editor, at the size of the page.
- The zoom of the editor (Ctrl+plus, Ctrl+minus) is temporary; Ctrl+0 goes back to the size of
  the settings.
