# 0042. Windows and title bar

## Decision

### Title bar in the interface (`title_bar.rs`)

- **One line instead of two**: the main window has no system frame; one line holds the menus,
  the title and the minimize, maximize and close buttons, on the right.
- **What a system frame does is asked of the window manager**, not imitated: dragging the empty
  part of the bar moves the window (so snapping still works), a double click maximizes it, the
  edges resize it. The window manager keeps the release of the mouse button, so the IDE gives it
  to egui itself (`release_grab`).
- **The title is centered in the window**, moved aside when the menus are in the way, shortened,
  then hidden.
- **Options** in Settings ▸ Appearance ▸ Interface: the title bar of the system
  (`system_title_bar`), and the menus inside a hamburger button (`hamburger_menu`). The latter
  is off by default: it costs one more click for every menu.
- **Not on macOS**, where the window buttons have their own place.

### Full screen

View ▸ Full screen (Ctrl+Shift+Enter) shows the whole IDE; the title bar stays, being the line
of the menus. The shortcut also works when the C64 has the keyboard, so that there is always a
way out. The full screen of the emulated screen alone is in decision 0051. Ctrl+F11 was not possible: XFCE takes Ctrl+F1 to F12 to change workspace.

### Windows opened in the center (`centering.rs`)

- The main window, the only system window, is centered on its screen at each start, unless
  maximized or full screen.
- egui windows (calculator, Settings, panels) are centered in it at each opening, and can then
  be moved. Panels already in windows at startup come back where they were.
- File pickers are attached to the main window, which lets the desktop center them.
- No egui pivot: resizing a window whose pivot is its center moves the opposite edge. The
  position is computed from the size, during the first frames.

## Limits

- Wayland does not let an application place its windows: the compositor decides.
- While a modal dialog is open, the window can be resized but not moved by its bar.
