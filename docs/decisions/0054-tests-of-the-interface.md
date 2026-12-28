# 0054. Tests of the interface and coverage

## Decision

### The whole application, without a window

`c64-ide/src/app/tests.rs` runs the real `IdeApp`: `eframe` and `egui` give an empty context meant for
tests, each frame is run by hand with the keys pressed, and a command of the menus is run as the search
box does (decision 0037). The tests check what happened to the tabs, the files and the project.

- The logic stays where it is, next to what draws it. Moving it out only to test it would have
  tested the parts and not what goes wrong: the order of the shortcuts, an action applied at the end
  of the frame, a dialog that has the keyboard.
- **Nothing of the user's is touched**: in the tests of `c64-ide`, `config::user_config_dir` is none and no sound
  device is opened. A project and its `c64.toml` are in a temporary folder. Files are not deleted
  through `Action::Delete`, which would fill the user's trash.
- What it looks like is not checked: that is for a look at the screen (skill `testing`).
- They need no ROM, so the CI runs them.

### Coverage

Measured by hand with `cargo llvm-cov`, **not in the CI**, and without a minimum. The CI has no Commodore
ROMs, so its figure would leave out part of the tests, and each run would take several minutes to give a
number that no one acts on. The figure is there to find what no test runs, when working on it.

Lines run by a test, December 2026:

| | Before these tests | With them |
|---|---|---|
| All the crates, with the ROMs | 61.5 % | |
| All the crates, without the ROMs | 59.3 % | |
| `c64-ide`, with the ROMs | 47.7 % | 60.9 % |
| `c64-ide/src/app.rs` and `app/`, with the ROMs | 2.4 % | 55.3 % |

Without the ROMs, `c64-core` goes from 96.3 % to 89.3 % and `c64-toolchain` from 93.8 % to 85.7 %; the other
crates hardly change.

The holes left in the interface are the dialogs, the debugger commands that need a running
program, the windows and the native file dialogs.
