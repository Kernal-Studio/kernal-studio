# 0037. One search box

## Decision

- **Ctrl+Space** (Ctrl on every system: on macOS Cmd+Space belongs to the system) opens a box
  over the IDE (`palette.rs`, `finder.rs`), closed by Escape or a click outside. Four tabs above
  one field: **All**, **Commands**, **Code** and **Documentation**. Tab and Shift+Tab change
  tab, Up, Down and Enter work in each. All shows the first results of the three others.
- While the box is open, the shortcuts of the IDE are off, as with a dialog.

### Commands

- **The menus are the list.** The menu code is written once against a small builder (`menu.rs`):
  drawn, it adds the buttons of the menu bar; listed, it records each command with its path,
  shortcut, state and icon. Running a command goes through the menu code again with that command
  marked as clicked: the box does exactly what the menu item does and cannot fall out of step
  with it.
- Panels, which the side bars already show, are listed without being in a menu
  (`Menu::only_listed`).
- Every word typed must be found, case and accents ignored, in the command or its menus.
  Disabled commands come last, greyed, with the reason on hover.

### Code: find and replace in the project

- **Ctrl+Shift+F** and **Ctrl+Shift+H** open the box on this tab, with the selected text.
- The same search as in the file (decision 0034), over the text files of the project tree; not
  the asset files nor their exports. An open tab is searched as it is in the editor, even
  unsaved. It stops at 2,000 results and says so.
- **Replacing shows a preview**: each line before and after, with a check box per file and per
  line. The open tabs change in the editor, as one undo step each; the other files change on
  disk.
