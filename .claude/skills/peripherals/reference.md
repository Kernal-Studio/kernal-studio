# Peripherals: extra recipes

Companion of SKILL.md (same conventions). Paths relative to the repository root.

### 2. Add a disk image format (NIB, P64) or fix D64/G64 handling
- Pure listing of programs (picker only): add `parse_xxx` to `c64-core/src/image.rs` returning `Image`, or decode
  to a D64 first as the G64 case does (`Disk::from_g64(..).to_d64()` then `parse_d64` in `program_ui::read`); add
  the extension in `program_ui::read` (`match extension`), in the filter list of `EmuView::load_program_dialog`
  (both cases), and tests.
- Real drive support: `Disk` holds `Option<Track>` per half-track, a `Track` being bits packed MSB first with its
  length in bits and speed zone (decision 0018). A new format is a `Disk::from_xxx` building tracks (and `to_xxx`
  to save), selected in `Disk::from_image` by signature. `DriveBus::rotate` reads one bit per cell; the undo record
  keeps (half-track, byte index, old byte) through `Track::set_bit`. Changing `Disk`/`Track`/`State` fields changes
  the snapshot layout: raise `VERSION`.
- UI: `EmuView::insert_disk_dialog` filter ("Disk image": d64, g64), `Command::InsertDisk((bytes, name))` ->
  `Worker::insert_disk` -> `Disk::from_image`; `Worker::save_disk` picks the format by extension (`.g64` ->
  `to_g64`, else `to_d64`, with a note when a G64 disk is saved as D64); `save_disk_dialog` offers both filters,
  G64 first when `disk_name` ends in `.g64`; picker path `ProgramPicker.disk_image` / `DiskRun.image`
  (`Command::RunDisk`).
- Messages: French entries for new strings (`core.toml` for core errors, `emulator.toml` for worker/UI).
- Tests: `disk.rs` unit tests (round trips, unaligned sectors, bad images), `tests/tests/drive.rs`
  (`unaligned_g64`, `load_and_save_on_an_unaligned_g64`; build a disk in memory like `d64_with`,
  `machine_with_disk`, `command`; needs `drive1541` ROM). Update `docs/fidelity/drive.md` and decision 0018.

### 3. Add a tape format (WAV, T64 variants)
- `Tape` is just pulses: write `Tape::from_xxx(bytes) -> Result<Tape,String>` in `tape.rs` next to `from_tap`
  (reads versions 0, 1 and 2; v2 sets `Tape::half_waves`). Add `to_xxx` only if saving is wanted (`Worker::save_tape` always writes `to_tap`).
- Hook-up: `program_ui::read` (`Some("tap") => Loaded::Tape`), `EmuView::insert_tape_dialog` (filter list and the
  `t64` branch show the pattern), `load_program_dialog` filter.
- Timings must be in PAL C64 cycles (TAP byte * 8). Keep `Tape::length()` consistent (progress display).
- Tests in `tape.rs` and `tests/tests/datasette.rs` (`prg`, `type_command`, `wait_ready` helpers).

### 4. Add a drive feature (device 9, sounds, parallel cable)
- Second drive: `Memory.drive` is a single `Option<Box<Drive>>`; the serial bus logic in `update_serial_bus`
  (`d.set_c64_lines`, `d.bus_lines_at`) must OR the lines of all drives; device number comes from the VIA 1
  port B bits 5-6 (jumpers) in `drive/mod.rs` `update_bus_inputs`/`lines_with`. Everything keyed on "the" drive
  (`any_drive`, `parked_drive`, `Snapshot.drive`, `DriveView`, `Command::InsertDisk`, menus) needs a drive index.
  Snapshot layout changes -> bump `VERSION`.
- New drive-state field: add to `State` (copied into `Undo` and serialized) rather than `DriveBus` unless it is
  `#[serde(skip)]` scratch; anything the drive CPU can change during one instruction must be undoable.
- Drive CPU in the debugger (decision 0033): `Drive::set_watch(DriveWatch)` is tested before each drive
  instruction; when it says yes the drive pushes a `DriveCapture` (CPU, RAM, VIAs, cycle, view) and keeps
  running, then copies every following instruction (the trail, `MAX_TRAIL`) until the C64 stops at the end of
  its instruction. `captures()`, `advance_capture`, `clear_captures`, `snapshot()` (live drive as a capture),
  `peek_capture`, `poke_ram` (debugger write, also into the copy). `rewind_to` drops copies taken after the
  undone instruction. Watch and copies are `#[serde(skip)]` host state; `reset` clears the copies. IDE side:
  `emulator.rs` (`DriveGoal`, `drive_hit`, `Worker::{arm_drive, drive_step, drive_stopped, release_drive}`,
  `Stop::Drive`, `Snapshot::{drive_debug, drive_stop}`), panels in `drive_ui.rs`.
- Show something in the UI: extend `DriveView`, fill it in `Drive::view()`, render in `EmuView::drive_dropdown` (toolbar)
  (strings through `tr!`, French in `emulator.toml`).
- Tests: `drive/via.rs` unit tests for chip behaviour; `tests/tests/drive.rs` for KERNAL-level behaviour; for
  timing-exact bus changes compare with VICE using the `improve-emulation` skill, run the (B)arty Demo manually
  (2-bit fast loader, decision 0018) because no automated test covers it.

### 8. Accept a new media type in "Load a program..." / drag and drop
There is no drag-and-drop handling of dropped files in the code today (grep `dropped_files` finds nothing; only pane
drag in `layout.rs`). To add it, read `ctx.input(|i| i.raw.dropped_files)` in `app.rs` `update`, then reuse
`program_ui::read(path)` and the same dispatch as `EmuAction::LoadProgram` in `app.rs` (`Loaded::Prg/Tape/Cartridge/
Image`). For a new extension: `program_ui::read` match, `Loaded` variant if it needs its own command, the filter of
`EmuView::load_program_dialog`, the dispatcher in `app.rs`, and a `Command` per recipe 5.

### 9. Change sound or video output
- Audio: device/stream handling only in `audio.rs`; sample production is the SID or the TED (`Memory::take_samples`, other
  domain). Latency constants `MAX_LATENCY`, `KEPT_LATENCY`, `PERIODS_PER_SECOND`. Manual `#[ignore]` tests: `cargo
  test -p c64-ide -- --ignored short_output_delay` / `beep` / `producers_keep_up` (need a sound card).
- Video (decision 0024): `video.rs` has `Capture` (frame + samples + rate, sent by the emulator thread), `Format`
  (menu items, extension), `Recording::start` and the GIF writer; `movie.rs` = `MovieWriter` (planes, OpenH264,
  AAC, sound kept with the pictures); `mp4.rs` = `Mp4Writer` (boxes). New format: a variant of `Format` (`ALL`,
  `label`, `extension`), a writer called from the thread of `Recording::start`, the filter in
  `EmuView::start_recording`; menus follow `Format::ALL`. Frames are colour indexes of the size given by the
  `Timing`; colours from `video::palette(machine)`. Check a file with `ffprobe -count_frames` and
  `ffmpeg -v warning -i x.mp4 -f null -`; compare raw YUV planes, not RGB (ffmpeg's conversion blurs edges).
