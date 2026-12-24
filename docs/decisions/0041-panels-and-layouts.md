# 0041. Panels, side bars and layouts

## Decision

### Panels

- **Three locations**: left, right, and bottom under the editor. Icons in the side bars show and
  hide the panels; dragging an icon, or its context menu, moves a panel.
- Panels are **stacked** in each location; the last one takes the rest. Any panel can be taken
  out into a window and docked again: the content is the same (`pane_body`).
- A badge on the icon of the compiler output gives the state of the build, another on that of
  Git the pending changes.

### Two layouts

- **Editing and Debugging**, each with its open panels, their places and their windows. The IDE
  switches to Debugging when the user runs something or the emulator stops, and back when the
  emulation is idle. Two layouts cover the need: there is no way to add others.
- Each layout has its own identifiers in egui, so it keeps its own sizes and positions. View ▸
  Profile resets one to its defaults.
- Stored in `[[ide.profiles]]` of `c64.toml`. Unknown panels are ignored, a panel that is
  missing gets its default place.

### Panels follow the hardware

- **A panel whose hardware is not there is not shown**: no icon, no window, no entry in the
  search box. `Pane::exists` is the only rule, given the machine emulated:

  | Panels | Shown |
  |--------|-------|
  | SID voices, VIC-II memory | C64, C128 |
  | TED | C16, Plus/4 |
  | 80-column screen | C128 |
  | 1541 CPU, disassembly, memory | drive 8 is a 1541 and is switched on |
  | the others | always |

- The layouts keep the place and state of the hidden panels, which come back with their
  hardware.
- It is the **machine emulated** that counts, not the one of the project: they differ when its
  ROMs are missing.
- The menus and the toolbar follow the same rule. A drive without a ROM stays in the menu,
  disabled: its hint says which setting to fill.

### Toolbar

- Icons are in groups (`toolbar.rs`): files, build, emulation, drive 8, datasette, cartridge,
  step by step, video standard. Settings ▸ Appearance ▸ Toolbar shows or hides each.
- **`c64.toml` stores the exceptions**: `toolbar_hidden` for the groups shown by default,
  `toolbar_shown` for the others. A new group thus appears as intended.
- **Every button has a menu entry**, so hiding a group never takes a function away.

### One place per command

A command is in the menus, and in the toolbar if it is frequent. Panels do not repeat it.
