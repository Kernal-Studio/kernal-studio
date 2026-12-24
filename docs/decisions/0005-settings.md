# 0005. Settings and `c64.toml`

## Decision

### The file

- **`c64.toml` is the reference**; the Settings window edits it. Writing goes through
  `toml_edit`: comments, order, alignment and unknown keys are kept, only the modified values
  change. An empty value removes the key, and default values are not written.
- **Location**, without `--config`:
  1. `c64.toml` in the configuration folder of the system if it exists;
  2. otherwise `c64.toml` in the current folder if it exists (development in the repository);
  3. otherwise the first one, created with its folder at the first save.

  | System | Configuration folder |
  |---|---|
  | Linux | `$XDG_CONFIG_HOME/kernal-studio`, by default `~/.config/kernal-studio`; an empty or relative `XDG_CONFIG_HOME` is ignored, as the standard requires |
  | Windows | `%APPDATA%\kernal-studio` |
  | macOS | `~/Library/Application Support/kernal-studio` |

  The themes, documentation packs and test files are in the same folder. Panel sizes and window
  positions are in egui's memory, kept by eframe in the data folder.
- Relative paths stay relative to the current folder.
- The tests always read the `c64.toml` at the root of the repository (or `C64_CONFIG`): they do
  not depend on the user's configuration.

### The window

- **A tree of pages** (File ▸ Settings…, Ctrl+,). Path settings are described once in
  `config::GROUPS` (section, key, label, kind).
- **Checks in two stages.** On every change, without launching anything: presence, size,
  extension, program found in the PATH when the field is empty. On demand, in a thread: Java,
  KickAss and VICE are asked for their version.
- **Applied without a restart of the IDE.** The ROMs are reloaded if they changed; the machine
  then restarts, as at power-on.
- **An `egui::Window` inside the main window**, movable and resizable, that blocks the IDE
  behind it: a key being chosen for the joystick, or Escape, must not reach the editor or the
  C64. An invisible backdrop takes the clicks (`centering::block_behind`), egui's modal layer
  keeps the keyboard focus, and `IdeApp::is_blocked` stops the shortcuts. The emulator goes on
  running. It is not an `egui::Modal`, which cannot be moved and dims what is behind, where the
  look and the editor theme are previewed live.
- **Escape** closes an open list or abandons the capture of a key first; otherwise, like the
  close button, it means Cancel.

### ROMs recognized by their checksum

A KERNAL and a BASIC have the same size, so the size alone does not tell them apart. A ROM of
the right size is identified by its **SHA-256**, never by its file name
(`c64-ide/src/rom_id.rs`):

- known and in its place: its name is shown ("8 KB, C64 KERNAL 901227-03");
- known, but made for another setting: an orange warning with its name;
- not in the list: accepted, with the mention "unknown ROM (modified or damaged)".

**Nothing is blocked** beyond the size: modified ROMs (JiffyDOS, translations) are legitimate.
The list holds checksums only, no ROM.
