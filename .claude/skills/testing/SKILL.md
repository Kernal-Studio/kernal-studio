---
name: testing
description: How Kernal Studio is tested, checked and packaged - unit tests, the c64-tests integration crate (tests/), the IDE cycle tests (cycle_tests.rs), fixtures, what c64.toml must provide ([roms], [kickass], [tests]), VICE reference captures and comparison tools (vice_trace, vice_frames, vice_captures, vice_audio), GUI checks under Xvfb with an isolated configuration (scripts/gui-check.sh), CI and packaging/release. Use when writing or running tests, when a test prints SKIPPED, when asked to check a change in the real interface ("vérifie dans l'IDE", "fais une capture", "lance l'appli", "lance les tests"), to add a test program, a VICE reference or a file of ../test-resources, or to touch .github/workflows or packaging/ ("fais un paquet", "AppImage", "prépare une version", install.sh, package.sh, package.ps1, build.rs, version.rs). Names - load_config, boot_c64, boot_c128, boot_ted, VIC_PROGRAMS, CIA_PROGRAMS, TED_PROGRAMS, test_resources.rs. To find and fix an emulation fault with VICE, use `improve-emulation`.
---

# Testing and checking Kernal Studio

## Map

| Where | What |
|-------|------|
| `#[cfg(test)]` modules in each crate | Unit tests, no external files. `c64-core/src/cpu/tests.rs`, `c64-toolchain/src/builtin/tests.rs` are separate files. |
| `c64-i18n/tests/catalogs.rs` | Every `tr!`/`tr_noop!` text translated, no unused/duplicate key, same placeholders (see skill `translate`). |
| `c64-ide/src/cycle_tests.rs` | End-to-end IDE scenarios without GUI: project → build → emulator thread → breakpoints, stepping (assembly, BASIC V2, BASIC 3.5, 1541), symbols, sprite/font/bitmap/music editors on screen, quick snapshot, both assemblers. Reads only the root `c64.toml` (not `$C64_CONFIG`). Skipped without KickAss and ROMs (Plus/4 and 1541 ROMs for their tests). |
| `c64-ide/src/app/tests.rs` | The whole application without a window (decision 0054): tabs, session, files changed, renamed, moved, shortcuts, state of the menus, build, breakpoints. No ROM needed. |
| `tests/` (crate `c64-tests`) | Integration tests needing ROMs/KickAss/VICE; helpers in `tests/src/lib.rs`. |
| `tests/src/lib.rs` | `load_config()` (root `c64.toml` or `$C64_CONFIG`), `dormann_path()` (`$DORMANN_BIN` first), `boot_c64()`, `boot_c64_with_drive()`, `boot_c128()`, `boot_ted(machine)`, `boot_ted_with_drive(machine)`, `boot_ted_with_1551(machine)`, `ted_screen_lines()`, `run_until_ready()`, `screen_lines()`, `screen_codes()`, `kickass()`, `vic_program(ka, name)` (PRG content, built and read under a lock: use it in tests), `build_vic_program()`, `read_png_rgb()`, `frame_differences()`, `screen_codes_from_capture()`, `screen_text()`, `write_png()`, `four_at_a_time(items, check)` (long lists of programs on four threads). VICE test programs report on $D7FF: `Memory::debug_cart`. |
| `tests/src/trace.rs`, `vice_monitor.rs` | Instruction-by-instruction comparison with VICE through its binary monitor. `launch` starts VICE; `Monitor::run_steps` runs up to 10,000 instructions without a stop and reads the registers its text monitor prints (decision 0012). `Session::run_to_ready` boots at full speed, `compare` goes step by step. |
| `tests/tests/vsf.rs` | VICE snapshots (decision 0014): `dump`/`undump` through the monitor, VICE snapshot loaded here and ours loaded in VICE, then `compare` in lockstep (PAL, NTSC). Ignored `vsf_probe` (many VICE snapshots, to read its tables) and `vsf_pairs` (`VSF_NTSC=1` for NTSC) writes both snapshots at the same instants for a field-by-field diff. |
| `tests/src/cart_probe.rs` | `Probe`: runs a script of reads, writes and freezes on a cartridge in VICE and here (`probe.asm`), returns the bytes that differ. |
| `tests/src/bin/` | `vice_captures` (take VICE reference PNGs, opens a window → Xvfb), `vice_frames`, `vice_trace` (both take `--ntsc` and `--sid 6581|8580`; `vice_frames` also `--new-vic`, `--skip K` and `--dump START LENGTH`; `--plus4`/`--c16` run xplus4, `vice_trace` adds `--catch-up`, `--keep-going`, `--traces`, `vice_frames` accepts `boot` and the `TED_PROGRAMS` names; `vice_captures` captures the TED programs with xplus4), `vice_audio` (sound against VICE's WAV, decision 0010; see skill `improve-emulation`). `tests/tests/vice_traces.rs::sid_programs_match_vice_on_both_models` traces `sid/sid_osc`, `sid_env_write` and `sid_combined` on both SID models. `tests/tests/vice_traces.rs::light_pen_matches_vice_on_both_generations` traces `vic/lightpen.asm` on both generations; `vic/grey_dots.asm` is checked by hand with `vice_frames --new-vic` (no capture). |
| `tests/tests/*.rs` | `kernal_boot`, `vic_screen`, `vic_modes`, `cia_programs`, `keyboard`, `snapshots`, `drive`, `datasette`, `cartridge`, `freezers` (random scripts on each freezer cartridge, against VICE), `basic_programs`, `basic_35` (BASIC 3.5 against the Plus/4 ROM), `build_and_run`, `builtin_assembler`, `dormann`, `vice_traces`, `vsf`, `c128` (boot, BASIC 7.0, VDC, 2 MHz; ignored `boot_matches_x128`), `ted` (C16, Plus/4, 1551, tape). |
| `tests/src/programs.rs`, `open_roms.rs`, `tests/tests/open_roms.rs` | Checks of the test programs shared by the Commodore ROMs (`vic_modes`, `cia_programs`, `snapshots`) and Open ROMs. `open_roms.rs` needs only `../test-resources` (or `C64_TEST_RESOURCES`: then a missing file fails instead of being skipped, as in CI): ROMs in `open-roms/`, assembled programs in `programs/`, pictures in `vice-captures/open-roms/`. `splits` is left out. |
| Tests driven by the environment | Do nothing, without `SKIPPED`, when unset: `C64_TEST_CRT` (+ `_SECONDS`), `C64_TEST_CRT_PROGRAM` (+ `C64_TEST_CRT_PRG`, `C64_TEST_CRT_REFERENCE`) in `cartridge`, `C64_TEST_DISK` (+ `_SECONDS`) in `drive`. |
| `tests/fixtures/asm/` | KickAss test programs: `vic/` (one per VIC-II effect, `common.asm` shared), `cia/`, `sid/`, `ted/`, `tape/`, `builtin/` (built-in assembler cases), `lib/`, `hello.asm`, `broken.asm`, `machine.asm`. |
| `../test-resources/` | Sibling checkout of github.com/Kernal-Studio/test-resources (Dormann binary, VICE captures, `vice-drive/`, `vice-carts/`), pinned by `COMMIT` in `c64-ide/src/test_resources.rs` and the checksums in `c64-ide/src/assets/test-resources.sha256`; installed by Settings > Tools > VICE and tests into `<user config>/test-resources`. Its captures lack the newest programs (`tape_motor`, `disk_errors`, `ted_*`): their tests are skipped with it alone. |
| `../docs/manuals/` | Sources of the public documentation packs. `c64-docs/tests/public_packs.rs` (every manual builds, languages agree, the 6510 set matches the disassembler and the CPU cycles) and `c64-ide` `help_topic::every_lexer_word_has_help` read them and print `SKIPPED` when the folder is absent (as in CI). |
| `../__tests__/Sprite/` | A sample project (sprites, music, `.c64/`) handy for GUI checks. |

## External files: `c64.toml` at the repository root

Not versioned (`.gitignore`). Template: `c64.example.toml`. The tests read `[roms]` (`kernal`,
`basic`, `chargen`, optional `drive1541`, `dos1551`, `c128_*` and `plus4_*` ROMs: `tests/tests/ted.rs` boots the Plus/4 and C16 with `boot_ted`), `[kickass] jar`/`java`, `[64tass] program` and `[acme] program` (else the PATH), `[tests] dormann`,
`vice_boot_screen`, `vice`, `vice_references`, `vice_drive` (VICE's 1541 test programs, `vice-drive/` of the
test resources), `vice_carts` (VICE's cartridge test programs, `vice-carts/`). **A test missing a file prints `SKIPPED` and still
passes**: after running, grep the output, and say which tests really ran.

```bash
cargo test -p c64-tests -- --nocapture 2>&1 | grep -E 'SKIPPED|test result'
```

CI has no `c64.toml`: there, only the unit tests, `open_roms` and `dormann` run, with the test
resources at `COMMIT` of `c64-ide/src/test_resources.rs`; the others are skipped.

## Commands

```bash
cargo test --workspace                       # everything (c64-core is opt-level 2 even in dev)
cargo test -p c64-core                       # emulation unit tests
cargo test -p c64-tests --test vic_modes     # one integration file
cargo test -p c64-ide cycle_tests            # IDE scenarios
cargo test -p c64-i18n                       # translations
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
```

CI (`.github/workflows/ci.yml`, pull requests, pushes to `develop` or by hand, Linux/Windows/macOS): `cargo fmt --all --check`
(Linux), `cargo clippy --workspace --all-targets --locked -- -D warnings`,
`cargo test --workspace --locked --no-fail-fast`. So before saying a change is done: fmt,
clippy with `-D warnings`, tests. Code under `#[cfg(windows)]`/`#[cfg(target_os = "macos")]`
is only compiled there: keep it trivially correct.

## Recipes

### Add a unit test
Put it in the `#[cfg(test)] mod tests` at the bottom of the module (or the existing
`tests.rs` sibling). Pure crates (`c64-core`, `c64-debug`, `c64-docs`, `c64-toolchain`) need no
GUI. For IDE logic, keep the logic in a GUI-free function and test that (e.g. `find.rs`,
`indent.rs`, `folding.rs`, `diff.rs` all do this).

### Add an emulator test program compared with VICE
1. Write `tests/fixtures/asm/vic/<name>.asm` (copy a neighbour, `#import "common.asm"`).
2. Add `"<name>"` to `VIC_PROGRAMS` in `tests/src/lib.rs` **and** to the `vic_tests!(…)` list
   in `tests/tests/vic_modes.rs` (same order; `every_program_is_tested` checks both agree).
   CIA programs: `CIA_PROGRAMS` + `cia_programs.rs`; trace-only programs: `TRACE_PROGRAMS`, `TED_TRACE_PROGRAMS`;
   TED programs (`ted/ted_<name>.asm`, prefix `ted_`, run on a Plus/4): `TED_PROGRAMS` + the
   `ted_tests!(…)` list in `tests/tests/ted.rs` (compared by colour within 1, two frames 16 apart);
   tape programs (`tape/`, run with a TAP image, `program_dir` maps the `tape_` prefix): `TAPE_PROGRAMS` +
   `test_tape` (`datasette.rs::tape_programs_match_vice`). Disk tests build a D64 in code
   (`d64_with_file`, `d64_offset`, `error_disk()` with `DISK_ERRORS`) and compare with a capture taken by
   `vice_captures disk_errors` (D64 autostart). VIC-II mid-line programs: `mode_switch`, `xscroll_switch`,
   `reg_switch` (decision 0008).
3. Take the reference under Xvfb: `DISPLAY=:99 cargo run -p c64-tests --bin vice_captures <name>`
   (writes into `[tests] vice_references`).
   Then the same with Open ROMs, which also stores the assembled program (also after any change of the
   source, else `assembled_programs_are_up_to_date` fails): `vice_captures --open-roms <name>`, writes into
   `../test-resources`; add the program to the list of `tests/tests/open_roms.rs`.
4. On mismatch `vic_modes` writes `<name>-ours.png` and `<name>-diff.png` under
   `target/vic-tests/`. CIA results are compared as screen text read back from the capture.
5. Captures are published in the test-resources repository; updating them means
   regenerating its `SHA256SUMS`, copying it to `c64-ide/src/assets/test-resources.sha256` and
   changing `COMMIT` in `c64-ide/src/test_resources.rs`; check with
   `cargo test -p c64-ide -- --ignored real_download` (decision 0012).

### Add an integration test needing ROMs
Copy the shape of `tests/tests/kernal_boot.rs`: `let Some(mut c64) = boot_c64() else { return };`
(the helper itself prints `SKIPPED: …`), `run_until_ready(&mut c64)`, then drive the machine and
assert on `screen_lines()`/memory. A new skip condition prints a line starting with `SKIPPED:`:
it is what people grep.

### Add an IDE end-to-end scenario
Add a `#[test]` to `c64-ide/src/cycle_tests.rs` using its `config()` (returns `None` → skip)
and `wait_stop()`; it drives `Project`, `Document`, the build and `emulator::Emulator` exactly
as `app.rs` does, without a window.

### Add a test of the interface
Add a `#[test]` to `c64-ide/src/app/tests.rs`: `let mut ide = Ide::with_project(&tmp)` (or `Ide::empty`), then
`ide.press(SC_SAVE)`, `ide.choose(menu, command)`, `ide.act(Action::…)`, `ide.edit(name, text)`,
`ide.next_second()` (the files are watched every second), `ide.built()`, and assert on `ide.app`, `ide.tabs()`,
`ide.read(name)`. Never `Action::Delete` (the user's trash) nor a command that opens a native file dialog.
Then break the code on purpose to see the test fail.

## Coverage

By hand, not in the CI, without a minimum (decision 0054). Once: `rustup component add llvm-tools`,
`cargo install cargo-llvm-cov cargo-nextest`.

```bash
cargo llvm-cov nextest -p c64-ide --no-fail-fast      # the interface: about 4 minutes, the build included
cargo llvm-cov report --html                          # target/llvm-cov/html/index.html, line by line
cargo llvm-cov nextest --workspace --no-fail-fast     # everything: 7 minutes without the ROMs, 20 with them and VICE
```

- With `nextest`, one process per test: with `cargo test`, the threads fight over the counters and the
  emulator tests hardly move.
- Without the ROMs: from a worktree, which has no `c64.toml`.
- The measured code is slow: a few tests with a limit in real time fail (`recording_writes_*`,
  `kernal_boot_reaches_ready`, some `cycle_tests`). Only `cargo test` says whether they pass. `report` still
  gives the figures.

## GUI check (real interface)

Never on the user's desktop, never with the user's real configuration. Use the script:

```bash
S=.claude/skills/testing/scripts/gui-check.sh
$S start ../__tests__/Sprite      # builds c64-ide, Xvfb :99 1600x1000, IDE with a scratch config
# If Xvfb is gone after the call that started it (a tool that kills the processes a command
# leaves behind), run the start in its own session: setsid sh $S start … </dev/null
# The scratch config is a copy of the user's: ROMs only in the repo's c64.toml (C16/Plus/4)
# must be added to target/gui-check/config/kernal-studio/c64.toml for that check.
$S shot target/gui-check/1.png    # then Read the PNG to look at it
$S key ctrl+b ; $S key F5         # xdotool key names
$S click 293 92                   # screen coordinates as seen on the screenshot
$S type 'lda #$01'
$S log                            # IDE stdout/stderr
$S stop                           # kills IDE + Xvfb, fails if ~/.config/kernal-studio/c64.toml changed
```

- It copies `c64.toml`, `doc/`, `themes/` of the real config folder into
  `target/gui-check/config/kernal-studio` and sets `HOME`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME`.
  (`HOME` alone is not enough: the user's session sets `XDG_CONFIG_HOME`.)
- The interface follows `[ide] language` of the copied `c64.toml`, else the system locale: French
  here, so menu texts on screenshots are French.
- No window manager under Xvfb: if typed text does not arrive, give the window the keyboard first:
  `DISPLAY=:99 xdotool windowfocus $(DISPLAY=:99 xdotool search --name "Kernal Studio" | tail -1)`.
- Full screen needs a window manager to resize the window: `dbus-run-session -- xfwm4 --compositor=off` with
  `DISPLAY=:99` and a scratch `HOME` (it then keeps F5 and F11 for itself: use the toolbar).
- Native file dialogs do not open under Xvfb (portal): pass the project on the command line,
  and test file-picking code through its non-GUI part.
- Wait after an action before the screenshot (`sleep 1`; a build or boot needs 2–3 s).
- Only left clicks: for a right click, a drag or the wheel, call `xdotool` with `DISPLAY=:99`.
- Say exactly what was checked on screen and what was not.

## Packaging and release

- `packaging/linux/appimage/package.sh [--docs DIR]` (Docker; output `target/package/*.AppImage`),
  `packaging/linux/install.sh` (`--prefix`, `--no-build`, `--docs`, `--uninstall`; packs from
  `../docs/dist` by default), `.desktop`, `kernal-studio-mime.xml` (file types, also embedded in the IDE by `launcher.rs`), `metainfo.xml`; `packaging/macos/package.sh [--docs DIR]` (`.dmg`, +
  `Info.plist`, `.icns`); `packaging/windows/package.ps1 [-Docs DIR]` (`.zip`, + `.ico`, `c64-ide/build.rs` sets the
  icon/version). `packaging/make-icons.py` regenerates the icon files.
- `packaging/notices.py [--target TRIPLE] DIR` (called by the three scripts, and by the CI for the three
  systems) writes the licences of the linked crates. "Crates without the text of their licence": find the
  text in the repository of the crate, at the published commit (`.cargo_vcs_info.json`), add it to
  `packaging/notices/<name>/` and to `SUPPLEMENTS`; an unknown SPDX identifier goes in `PROOFS`.
- `packaging/linux/appimage/build.sh` also puts in the AppImage the licences of the system libraries and of the
  static runtime. "No licence found for the package": name in `licences()` the package of the same sources that has
  it, or add the text to `appimage/licenses/<package>/`. New `RUNTIME_VERSION`: new `appimage/licenses/runtime-<version>/`.
- `.github/workflows/release.yml`: on `master`, builds the three packages (without `--docs`: no documentation
  pack inside), then makes the tag and the GitHub release; run by hand it only keeps the artifacts.
  Publishing a version: skill `release`. The Windows and macOS packages were never tried on real machines.
  Version (decision 0004): `[workspace.package] version` in the root `Cargo.toml`; `c64-ide/build.rs`
  sets `KERNAL_STUDIO_COMMIT` and `KERNAL_STUDIO_RELEASE` (tag from `KERNAL_STUDIO_TAG`, GitHub's
  `GITHUB_REF_*`, or `git describe`; the AppImage container has no Git, `package.sh` passes them with
  `-e`); `version::text()` = `X.Y.Z` or `X.Y.Z-dev+commit`.
- Installed documentation packs location per OS: `config::installed_doc_dir_from`.
- Decisions: 0003 (systems, installation, packages), 0004 (version numbers, About window), 0005 (`c64.toml`, XDG).

## Pitfalls

- A green run can hide skipped tests: always grep `SKIPPED`. `python3 packaging/release.py test <commit>` runs
  everything in a temporary worktree and fails on a skipped test; `prepare` does it before each release.
- Never copy user programs, ROMs or captures of copyrighted programs into the repository
  (`*.prg`, `*.bin`, `*.rom` are git-ignored for this reason).
- Artifacts of tests go to `target/<something>/` (`vic-tests`, `vice-frames`, `vice-audio`, `traces`, `crt-screens`, `disk-screens`, `c128-screens`…),
  never into the source tree.
- Related decisions: 0055 (CI and its cache), 0012 (comparison with VICE, downloading the test files), 0024 (beam position, used by the traces).
