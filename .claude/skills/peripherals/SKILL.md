---
name: peripherals
description: Map of everything plugged into the emulated machine and of the host input/output in Kernal Studio - the 1541 and 1551 drives (c64-core/src/drive/ - mod.rs, head.rs, via.rs, disk.rs, d1551.rs, tpi.rs), datasette (tape.rs), CRT cartridges (cartridge.rs), D64/T64 parsing (image.rs), keyboard matrix (keyboard.rs), and in c64-ide the PC and virtual keyboards (keymap.rs, keyboard_ui.rs), joysticks, gamepads, mouse, paddles, light pen (joystick.rs, project_joystick.rs), sound (audio.rs), video, MP4 and GIF (video.rs, movie.rs, mp4.rs), program picker (program_ui.rs), Snapshots panel (snapshots_ui.rs), and the insert/eject/save paths in app.rs, emu_ui.rs, emulator.rs. Use to add or change a cartridge type, a disk or tape format (NIB, P64, WAV), a drive or datasette feature (second drive), an input device or mapping, audio output, video recording, a media menu or toolbar action, drag and drop of a media file - "nouveau type de cartouche", "ajoute le format NIB", "ajoute un bouton pour le lecteur / le magnétophone", "la manette ne répond pas", "mapper une touche", "tir automatique", "insérer une disquette", "éjecter la cassette", "enregistrer une vidéo". Names - Drive, Drive1551, Disk, Head, Via, Datasette, Tape, Cartridge, CartType, CartLines, ProgramPicker, Loaded, KeyCapture, VirtualKeyboard, Mixer, Device, PadMapping, Gamepads, AudioSink, GifWriter, MovieWriter, Mp4Writer, EmuAction, InsertDisk, InsertTape, InsertCartridge.
---

# Peripherals: drive, tape, cartridge, images, keyboard, joystick, audio, video

`app.rs` below stands for `IdeApp`: `c64-ide/src/app.rs` and its modules `c64-ide/src/app/*.rs` (which function is where: skill `ide-ui`).

Paths are relative to the repository root (`c64-core/`, `c64-ide/`, `tests/`). Project rules (English only,
`tr!` + French catalog, GUI under Xvfb `DISPLAY=:99`, decision records) are in `CLAUDE.md`; for catalog work use the
`translate` skill, for VICE comparisons the `improve-emulation` skill, for the C128 and TED machines the `machines` skill.

## Map

### c64-core (no I/O, no graphics; media arrive as bytes)

- `c64-core/src/drive/mod.rs` - `Drive` (1541: own `Cpu`, `DriveBus` with 2 KB RAM + ROM + disk + `State`),
  `DriveView` (what the UI shows), `C64Lines` (ATN/CLK/DATA held by the C64), `Undo`/`Change` (replay of the last
  instruction), consts `DRIVE_ROM_SIZE`, `DRIVE_CLOCK_HZ` (1 MHz), `SWAP_CYCLES`. Key fns: `Drive::new(rom)`,
  `run_until(cycle)`, `rewind_to`, `set_c64_lines(lines, cycle)`, `bus_lines_at(cycle)`, `insert(Option<Disk>)`,
  `disk()/disk_mut()`, `view()`. `DriveBus::rotate` = one *bit* under the head every (16 - zone) / 4 cycles (zone
  from VIA 2 PB5-6; the state of the head is `State::head: Head`, see `head.rs`), SYNC = ten 1 bits (holds the bit counter), byte ready every 8 bits after a sync ->
  VIA 2 CA1 + SO pin (V flag); the write register loads port A at every byte boundary; from the 4th 0 bit in a row
  the read bit is random (xorshift `Head::noise`); on an empty half-track the position still advances (`Disk::bits_at`
  = nominal length) and steps scale it by `bits_at`, so the angle is kept. Decision 0018.
- `c64-core/src/drive/head.rs` - `Head` (stepper, bit position, SYNC, read/write shift, noise): `turn(disk,
  quarters, zone, writing, next_write, record) -> Option<byte>`, `step_to(phase, disk)`; shared by the 1541
  (`State::head`, 4 quarters per 1 MHz cycle) and the 1551 (2 per 2 MHz cycle). Same serde layout as before.
- `c64-core/src/drive/d1551.rs` - `Drive1551` (decision 0023): 1551 of the C16/Plus4, 6510T at 2 MHz, 6525 TPI at
  $4000, byte ready on port bit 7, IRQ every 20,000 cycles; `host_read/host_write` = the interface TPI at
  $FEF0-$FEF7 (cable wiring in the module doc), `run_until`, `insert`, `view`. `drive/tpi.rs` = `Tpi` (6523/6525
  ports). In `Memory`: `d1551()`, `d1551_mut()`, `set_use_1551`; the IDE routes insert/eject/save/run-from-disk
  to it when present (`Command::Use1551` from the project's `drive = 1551`). Drive debugger: 1541 only.
- `c64-core/src/drive/via.rs` - `Via` 6522 (ports, DDR, timers 1/2, IRQ flags, CA1/CA2/CB2; `pa_input`, `pb_input`).
- `c64-core/src/drive/disk.rs` - `Track { data (bits packed MSB first), bits, zone }` (`bit`, `set_bit` returns
  (byte index, old byte) for the undo record), `Disk` (`tracks: Vec<Option<Track>>` by half-track, the original `d64`
  for sectors that cannot be decoded - empty for a G64 -, `write_protected`, `modified`), `Disk::from_image` (G64 by
  its `GCR-1541` signature, else D64), `from_d64`, `from_g64` (version 0, at most 84 half-tracks, per-byte speed
  zones refused), `to_d64` (sectors decoded from the bits), `to_g64` (84 half-tracks, size >= 7928),
  `from_g64_image`, `track/track_mut`, `speed_zone`, `sectors_in`, `d64_tracks` (35/40/42 tracks, with or without
  error bytes), `encode_track(d64, track, id, errors)` (the D64 error bytes are written on the surface: mod `error`,
  20 no header id, 21 sync bytes $55 (whole track $55 if every sector), 22 no data id, 23/27 checksum inverted,
  29 ID inverted, write errors left intact; decision 0018), `decode_track` (bit-level syncs; `from_d64` rotates each track by VICE's format skew; `decode_first` stops at the checksum, the last GCR
  byte of a written block is cut short), `MIN_HALFTRACK`=2, `MAX_HALFTRACK`=84.
- `c64-core/src/tape.rs` - `Tape` (`pulses: Vec<u32>` PAL cycles between falling edges, `modified`; an NTSC TAP, header byte 14 = 1, is converted when read, and `Datasette::set_video_standard` makes an NTSC machine convert each pulse to its cycles, decision 0011), `Tape::from_tap`,
  `to_tap` (TAP v1, or v2 `C16-TAPE-RAW` for a tape recorded on a TED machine: `Tape::half_waves`, decision 0022), `from_programs` (T64 -> KERNAL-format tape, returns first pulse of each file; `from_ted_programs` for the C16 and Plus/4, `Encoding`),
  `Datasette` (`insert`, `play(record)`, `stop`, `rewind`, `press_wind`, `seek`, `sense`, `running`, `set_ted_clock(hz)` (TED machine clock, set by `Memory::follow_machine_clock`), `tick_lines(motor, write) -> bool` (both machines; on a TED each pulse sets port bit 4 from `half_wave_level`, the polarity of VICE, decision 0028), `tick(port, ddr) -> bool`
  "pulse ended = FLAG edge", `transport()`/`set_transport()` for the snapshots), `DatasetteView`; `Transport { wanted,
  countdown, winding }`, `Wind::{Forward, Back}`, `MOTOR_DELAY` (32,000 cycles both ways), `RESTART_PULSE`,
  `WIND_SPEED` (20x; decision 0018). `TapeKey::FastForward` in the IDE (menu + toolbar). Test helpers `Writer` (short/medium/long pulses = 0x30/0x42/0x56 * 8).
- `c64-core/src/cartridge.rs` - `Cartridge::from_crt`, `to_crt` (writes it back, erased banks left out),
  `CartType` (Generic 0, ActionReplay 1, SimonsBasic 4, Ocean 5, EpyxFastLoad 10, MagicDesk 19, EasyFlash 32,
  MagicDesk16 85, and the freezers below; `from_crt(id, subtype)`, `crt_id`, `name()`, `can_freeze()`, `writable()`), `CartLines` (exrom/game
  levels, `NONE/MODE_8K/MODE_16K/ULTIMAX`), `CartState` (saved in snapshots: bank, lines, control register, RAM
  (EasyFlash 256 B, Action Replay 8K), flash state, `disabled`, `nmi`, `extra`: Epyx capacitor, or bits of a freezer), `Chip` (ROM banks of 8 KB, flash commands `flash_read/flash_write`), `Cartridge::{roml, romh,
  rom_write(romh, ultimax, ..), read_access (CPU reads of ROML and $DE00-$DEFF with side effects), tick (every
  cycle), freeze, nmi, roml_with_c64_ram (AR mode $22: Memory ORs C64 RAM in), vic_romh, window_read (what the CPU sees), io_read, io_write, reset,
  state/set_state, lines, banks, kind, modified (flash written)}`. `BANK_SIZE` 0x2000. Unit-test helper `cartridge::tests::crt(kind, exrom,
  game, chips)` builds a CRT in memory (reused by memory.rs, snapshot.rs tests).
- `c64-core/src/cartridge/freezers.rs` - boards of the freezers other than the Action Replay 5 (KcsPower 2, FinalCartridge3 3,
  AtomicPower 9, FinalCartridge 13, SuperSnapshot5 20, ActionReplay4 30, ActionReplay3 35, RetroReplay / NordicReplay 36,
  FreezeFrame 45): `is_freezer_board`, `freezer_io_write` (registers), `freezer_read_access`, `window_shown` / `io_shown` ->
  `Shown` (what answers in a window), `freezer_freeze`, `freezer_tick` (NMI pulse), `freezer_vic_bank`. Each one is compared with
  VICE by `tests/tests/freezers.rs` (`boards!` table, random scripts, `C64_TEST_CARTRIDGE_CASES`).
- `c64-core/src/image.rs` - D64/T64 as lists of PRG: `parse_d64`, `parse_t64`, `write_d64` (new disk with one file), `Image { title, programs }`,
  `Program { name, raw_name, blocks, prg: Result<Vec<u8>,String> }`. Pure parsing, independent of the drive
  (the drive uses `drive::disk::Disk`, a second D64 reader, for GCR).
- `c64-core/src/keyboard.rs` - `C64Key` (matrix keys, plus the 24 C128 keys of the `$D02F` lines in `EXTENDED`, columns 8-10; `matrix() -> (col,row)`, `for_char`), `MATRIX_COLUMNS` = 11, `Keyboard::lines()` (11 columns; `matrix()` = the first 8), `port_inputs_with(pa, pb, k_out)` (C128 lines driven by `$D02F`), `Tap` (keys + forced
  shift + sticky), `Keyboard` (`set_held`, `type_taps`, `set_joystick(port, bits)`, `set_pots(port, Option<[potx, poty]>)` / `tick_pots(pa_out)` / `pot(which)` (SID POTX/POTY: sampled every `POT_PERIOD` 512 cycles from the port chosen by CIA 1 PA6 = port 1, PA7 = port 2, both = the lower value; `Memory::io_read` answers $D419/$D41A from it, decision 0016), `set_restore`, `release_all`,
  `tick`, `take_changed`, `matrix`, `port_inputs(pa_out, pb_out)` = electrical propagation incl. ghosting and
  joysticks), `TAP_HOLD_CYCLES` (2 frames) / `TAP_GAP_CYCLES` (1 frame).
- `c64-core/src/memory.rs` (the glue, shared with other domains): `Memory` holds `drive`, `parked_drive`,
  `drive_off`, `clock`, `datasette`, `cartridge`, `keyboard`; `Region::at(addr, banking, RomPresence, CartLines)`
  = PLA map (`RomL`, `RomH`, `Open`...); `set_drive_power`, `any_drive(_mut)`, `sync_drive`, `drive_target`,
  `update_serial_bus` (CIA 2 port A <-> drive lines), `update_keyboard_lines` (CIA 1), `set_cartridge`,
  `cart_lines`, `restore_from`, `restore_drive`, `Roms::{set_drive, drive}`, `RomPresence.drive`.
- `c64-core/src/c64.rs` - `C64::set_cartridge` (swaps then resets, RAM kept), `reset`, `step` (calls
  `mem.sync_drive()` after each instruction), `type_text`/`type_long_text`/`run_until_basic_ready`/`at_basic_prompt`
  (used by the launch sequences), `load_and_launch`, `Launch`.
- `c64-core/src/snapshot.rs` - format in skill `emulation-core`; it holds the drives, the datasette and the cartridge state.

### c64-ide

- `c64-ide/src/emulator.rs` - emulator thread. `Command` enum (all UI -> thread messages), `Worker`
  (`handle(cmd)`, `run()` loop, `publish()`), `Snapshot` (published state: `drive`, `drive_on`, `disk_name`,
  `datasette`, `tape_name`, `cartridge: Option<CartridgeView>`, `cart_lines`, `warp`, `fast`), `Snapshot::capture`,
  `TapeKey`, `DiskRun`, `load_pattern`, `Autostart`, `KERNAL_FOUND_WAIT`, `Worker::{run_prg, run_disk, run_tape,
  insert_disk, save_disk, insert_tape, save_tape, tape_key, check_autostart, wants_fast, load_state}`.
- `c64-ide/src/emu_ui.rs` - `EmuView` (UI side owner of `Emulator`, `snap`, `KeyCapture`, `Mixer`, `Gamepads`,
  `screen_joy`, `recording`). Dialogs: `load_program_dialog`, `insert_disk_dialog`, `save_disk_dialog`,
  `insert_tape_dialog`, `save_tape_dialog`, `insert_cartridge_dialog`; media state is shown in the toolbar only
  (no lines in the Screen panel): `drive_dropdown` (track; disk, motor, modified), `tape_dropdown` (counter relative
  to `counter_zero`, "Reset the counter", reset when the tape changes), `cartridge_details` (tooltip of the
  cartridge button), `drive_view`; `app.rs` paints `activity_dot`s (LED red / motor green on Drive power, green on
  a pressed tape key while the motor runs, amber on Save disk when modified); peripheral toolbar buttons that cannot act are
  hidden, not greyed (Eject/Save disk only with a disk, tape keys only with a tape); `send(cmd)` (flags `debug_requested`/`launch_requested`), `send_keys`, `update_joysticks`,
  `joystick_panel`, `apply_joystick`, `change_joystick`, `start_recording`/`stop_recording`/`poll_recording`, `reload_roms`.
  `EmuAction` enum (actions that need `App`: dialogs/messages).
- `c64-ide/src/app.rs` - `emulator_menu` (`Menu`/`Item` of `menu.rs`: `m.submenu_if(tr!("Drive 8"), ..)`, "Datasette", "Cartridge" (not on a TED machine), "Warp", "Snapshots"),
  toolbar buttons (Drive, Datasette, Cartridge groups), `Dialog::PickProgram`, the `for action in
  std::mem::take(&mut self.emu_actions)` dispatcher (`EmuAction::LoadProgram`, `InsertDisk`, ...).
- `c64-ide/src/program_ui.rs` - `read(path) -> Loaded` (by extension: prg/d64/t64/tap/crt), `Loaded` enum,
  `ProgramPicker::show -> Outcome { Open, Cancel, Run{prg,disk,tape}, Load(prg) }`, `t64_tape`.
- `c64-ide/src/keyboard_ui.rs` - virtual C64 keyboard (decision 0015): `layout(c128)` (caps in key units, 16 + F-keys,
  `VKey::{Key, Restore, ShiftLock, CapsLock, Display80}`; on a C128, decision 0021, a top row ESC TAB ALT CAPS LOCK /
  HELP LINE FEED 40/80 NO SCROLL / cursor keys and a keypad at x 18.5; `extent(caps)`), `KeyTables::from_kernal` (decode tables $EB81/$EBC2/$EC03, checked), front
  graphics drawn from the CHARGEN atlas (`emu_ui::glyph_texture`), `VirtualKeyboard::show(ui, matrix, restore,
  locks, chargen) -> Changes` (`matrix` = 11 columns; `locks: Option<(caps, 40/80)>` on a C128, toggled by a click,
  `Changes.locks` -> `Command::C128Locks`, which sets `Keyboard::caps_lock` (port bit 6) and `display_80` (MMU MCR bit 7);
  `Snapshot::c128_locks`) (held while the button is down, a sub-frame click is held one frame, modifiers latched /
  locked by a double click). `EmuView::keyboard_panel` (pane `Pane::Keyboard`) and `send_held_keys`: the PC keys
  (`pc_keys`, last `KeyCommand::Held`) and the virtual ones are sent as ONE `Command::HeldKeys` (it replaces the
  whole set). `Snapshot::key_matrix` / `restore` (from `Keyboard::matrix`) light the keys.
- `c64-ide/src/keymap.rs` - `KeyCapture::update(events, modifiers) -> Vec<KeyCommand>` (`Held`, `Taps`, `Restore`),
  `special(key, machine)` (End = HELP and F9 = ESC on a C128, C16 or Plus/4; Page Down = NO SCROLL on a C128 only;
  `set_machine(Machine)`, called by `EmuView` when the snapshot's machine changes; Alt = ALT in `push_state`, C128 only; Esc stays RUN/STOP and Tab CTRL; the PC keypad cannot be told apart in egui), `held_char`, `text_contradicts`, joystick key capture (`set_joystick_keys`, `joystick_bits`).
  PC key mapping (decision 0015): `KeyboardSettings { positional, keys: BTreeMap<Key, C64Key> }`, `KeyCapture::set_layout`
  (`EmuView::new` reads `config::read_keyboard`, `EmuView::apply_keyboard` after Settings ▸ Emulator ▸ Keyboard,
  `Page::Keyboard`); order in `update`: a user key (by physical key, held alone) > joystick > positional (`positional()` =
  `POSITIONAL_DIFFERENCES` then `special`/`held_char`, text ignored) > by character. `c64_key_label`, and in the core
  `C64Key::all/name/from_name` (names stored in `[keyboard.keys]`).
- `c64-ide/src/joystick.rs` - host input of the control ports:
  - `Device` per port (`Joystick`, `Mouse`, `Paddles`, `LightPen`, `None`; `key`, `uses_pointer`, `fits(port)`: light pen on port 1
    only, `exists_on(machine)`: joystick or nothing on a TED machine). `Input` per port (`Input::ALL` = `Keys`, `Gamepad(0)`, `Gamepad(1)`,
    `None`), never the same on both: `JoystickSettings::set_input` swaps. Defaults: port 1 gamepad 1, port 2 keys.
  - `JoystickSettings` (`inputs`, `devices`, `autofire` per port, `autofire_rate` (`AUTOFIRE_RATES`, 2-20/s, default 10),
    `second_button` per port, keys, pads); `active_keys` = no keys unless their port holds a joystick.
  - `PadMapping` (`bits`, `bind`), `PadInput` (`Button`, `Stick`, `Raw`), `PAD_INPUTS`, `ACTIONS`, `KEY_NAMES`, `PAD_KEY_NAMES`,
    `Gamepads` (gilrs: `poll`, `held`), `PadCapture`, `reserved_key`, `key_problems`, `key_label`, `port_label`.
  - `Mixer::combine` ORs the sources (`Sources`) per port; a mouse/paddle/pen port takes the pointer buttons instead (mouse left = FIRE,
    right = UP; paddles left = LEFT, right = RIGHT; pen left = UP). `update(settings, src, now)` applies autofire; `autofiring`.
  - `PointerDevices::update(devices, pointer)`: 1351 counters in C64 pixels, value `(counter & 63) << 1`, Y up; paddle 1 = `255 - x`; sent
    as `Command::Pots`. `light_pen_at(Pointer)` -> `Command::LightPen(Option<(col, row)>)`, None in the beam view or off the picture.
  - On-screen: `screen_joystick`, `screen_paddle` (drag the knob; a double click grabs the mouse with `CursorGrab`, until a double click,
    Escape or focus loss; `EmuView::finish_screen` releases it when the panel is not drawn).
  - Drawn by `EmuView::joystick_panel` (one box per port: `port_device`, `joystick_mapping`).
- `c64-ide/src/project_joystick.rs` - `load`/`save` of a project's ports in `.c64/joystick.toml` (decision 0016); keys and gamepad
  controls stay in `c64.toml`.
- `c64-ide/src/snapshots_ui.rs` - `SnapshotsView` (`Pane::Snapshots`): `.c64/snapshots/*.c64snap` with PNG thumbnails, take, restore,
  rename, trash; `show -> Option<Request>`. The history and quick slots are `rewind.rs` (skill `emulation-core`).
- `c64-ide/src/config.rs` - `[joystick]`: `JoystickSection::settings()`, `read_joystick`, `write_joystick`
  (toml_edit, default values omitted), `write_joystick_controls`; `[roms] drive1541`: `RomPaths`, `GROUPS`
  (Settings fields), `Config::load_roms`. `[ide] toolbar_hidden`.
- `c64-ide/src/settings_ui.rs` - joystick pages (`joystick_keys`, `gamepad_controls`), ROM paths page.
- `c64-ide/src/toolbar.rs` - `ToolbarGroup::{Drive, Datasette, Cartridge}` (show/hide keys "drive", "datasette",
  "cartridge").
- `c64-ide/src/audio.rs` - `Audio::open` (cpal, PulseAudio first), `AudioSink` (`push`, `clear`, `buffered`; drops
  samples beyond `MAX_LATENCY` 0.12 s, keeps `KEPT_LATENCY`), second sink `music` for the music editor.
- `c64-ide/src/video.rs` - `GifWriter` (palette of the machine: 16 colours, or the 128 of the TED, changed-rectangle frames, 2 cs per frame; on NTSC one frame in 6 dropped; refuses a frame of another size), `Recording::start(path, format, ..)` (size and duration from the `Timing`; the emulator ends the recording when the standard, or VIC-II/TED, changes)
  (writer thread), `Capture`, `Format`, `FrameSink`, `FRAME_DELAY_CS` = 2. MP4 with sound: `movie.rs` (`MovieWriter`: OpenH264, ruaac) and `mp4.rs` (`Mp4Writer`).
- Tests: `tests/tests/{drive,datasette,cartridge,keyboard}.rs` (+ `snapshots.rs`), helpers in `tests/src/lib.rs`
  (`boot_c64`, `boot_c64_with_drive`, `run_until_ready`, `screen_lines`, `screen_codes`, `write_png`).
  `drive.rs::vice_drive_programs` runs VICE's 1541 test programs from `[tests] vice_drive` (test-resources
  `vice-drive/`: hlstest.g64, scan35/40/42, skew, rpm); they report on $D7FF, kept in `Memory::debug_cart`.
  `C64_TEST_DISK=/path/x.g64 cargo test -p c64-tests --test drive disk_from_environment -- --nocapture` runs any
  such disk (screen in `target/disk-screens/`). `cartridge.rs::vice_cartridge_programs` runs VICE's cartridge
  tests from `[tests] vice_carts` (`vice-carts/`: ef_test, artest, arramwrite, aracidtest PRGs with ardummy.crt);
  `C64_TEST_CRT_PROGRAM=x.crt [C64_TEST_CRT_PRG=y.prg] [C64_TEST_CRT_REFERENCE=vice.png] cargo test --release -p
  c64-tests --test cartridge crt_program_from_environment -- --nocapture` runs one (screen in `target/crt-screens/`).

## How it works

**Threads.** The emulator runs in its own thread (`Worker::run`); the UI owns an `Emulator` handle. UI -> thread:
`Emulator::send(Command)` over an mpsc channel. Thread -> UI: the whole `Snapshot` is rebuilt by `publish()` into an
`Arc<Mutex<Snapshot>>` (every ~16 ms while running, and after each command) and `request_repaint`. The UI copies it
(`EmuView::snap`). Everything that is mutable machine state therefore goes through a `Command`; the UI never touches
`C64`. Messages shown to the user are returned as `self.message = Some((text, is_error))` and surface in the
status bar via `message_id`.

**Media never live in the UI.** Dialogs (`emu_ui.rs`) read the file on the UI thread, parse it (`Disk::from_image`
happens in the worker, `Tape::from_tap`/`Cartridge::from_crt`/`parse_*` on the UI side) and send owned data. Names
shown in the UI (`disk_name`, `tape_name`, `cart_name`) are kept by the `Worker`, not by the core.

**Drive (decision 0018).** Present only if `[roms] drive1541` loads (`Roms::drive`); `Memory::set_roms` creates or
drops it. The IDE starts with `set_drive_power(false)` (the drive is *parked* in `parked_drive`, off the bus, faster);
inserting a disk or `run_disk` switches it on. The drive is lazy-synchronized: `Memory::sync_drive` runs it up to
`drive_target()` (C64 clock scaled 1 MHz / 985248 Hz) after every C64 instruction and before a CIA 2 read; a C64
write to $DD00 calls `update_serial_bus` -> `Drive::set_c64_lines(lines, now+1)` which may rewind the drive (`Undo`)
and replay. Invariants: the drive may be up to one instruction ahead; any state the drive instruction mutates
(RAM, track bytes, port B writes) must be recorded in `Change`/`Undo` or the replay breaks. Writes go to the GCR in
memory only (`Disk::modified`); `Save the disk as` = `Disk::to_d64`. Disk swap covers the write-protect sensor for
`SWAP_CYCLES`. Running a program from a D64: `Worker::run_disk` restarts, types `LOAD"name",8,1`, then
`check_autostart` (each slice) waits for the BASIC prompt, compares 64 bytes with the expected PRG, types `RUN` or
sets PC. `wants_fast()` = warp, or an autostart with the drive motor / tape running (no sound, 1 frame in
`WARP_DRAW_ONE_IN`=10 drawn).

**Datasette (decision 0019).** No ROM, always present, ticked synchronously in `Memory::tick`:
`datasette.tick(port_read(), port_ddr)` returns true on a pulse end -> `cia1.flag()`. Motor = port $01 bit 5 output
low; key sense = bit 4 (`sense()`); write line bit 3. `RunTape` types `LOAD`, presses PLAY, `check_autostart`
types `C=` at `KERNAL_FOUND_WAIT` (otherwise the KERNAL waits 8 s) then `RUN`. A T64 picked in `ProgramPicker`
loads the program directly and inserts the archive as a tape wound to the next program (`Outcome::Run.tape`).

**Cartridge (decision 0020).** `Memory.cartridge: Option<Box<Cartridge>>`. The PLA map takes `CartLines` in
`Region::at`; ROML/ROMH reads go to `Cartridge::roml/romh`; $DE00-$DFFF go to `io_read/io_write` (reads return
`None` = open bus: the VIC byte). Writes to ROML/ROMH reach `rom_write` in every mode (`ultimax` flag: EasyFlash
flash only then; Action Replay RAM in any mode, the C64 RAM gets the byte too outside Ultimax). CPU reads of ROML
and I/O 1 call `read_access` (Epyx capacitor, Simons' BASIC 8K switch, AR register written with the VIC byte);
`peek` (debugger) does not. `Memory::tick` calls `Cartridge::tick` and passes `vic_romh()` to the VIC in Ultimax.
`Memory::nmi` includes `Cartridge::nmi` (freeze button: `Memory::freeze_cartridge`, `Command::FreezeCartridge`;
the freezer releases it with its register, bit 6 of $DE00 on an Action Replay). Reset button: `Command::ResetCartridge`. Saving: `Command::SaveCartridge(path)` -> `to_crt` (decision 0020). Inserting restarts the C64 (`C64::set_cartridge`, RAM kept) and the
KERNAL boots the "CBM80" signature. `Cartridge::reset` is called from `Memory::reset`.

**Keyboard.** PC side `KeyCapture` (only while the screen widget has focus) turns egui `Event`s into `KeyCommand`s,
sent as `Command::HeldKeys/TypeTaps/Restore`. Core side `Keyboard` queues taps (each >= 2 frames, in emulated
cycles, deterministic), `Memory::update_keyboard_lines` pushes `port_inputs` into CIA 1 `pa_input/pb_input` whenever
the matrix changes or CIA 1 ports/DDR are written. Joysticks use the same lines (port 2 -> columns, port 1 -> rows).
Letters/digits/space = held keys by logical key, released by physical key; punctuation = text -> `Tap` with the C64
shift (decision 0015).

**Joysticks (decision 0016).** Three sources (keyboard keys via `KeyCapture::joystick_bits`, on-screen
`screen_joystick`, `Gamepads::poll`) are combined per port (on-screen one OR the single `Input` of the port) by `Mixer::update` once per frame in
`EmuView::update_joysticks`, which sends `Command::Joystick(port, bits)` only for ports that changed. Bits:
`UP=1 DOWN=2 LEFT=4 RIGHT=8 FIRE=0x10`, and in the IDE only `FIRE2=0x20` (second button, decision 0016:
`JoystickSettings::second_button` per port, off by default, sent as POTX = 0 by `PointerDevices::update`; when off, it
fires like FIRE and `active_keys` leaves its key out). Joystick state is host state: not in snapshots; `Keyboard::release_all`
also clears joysticks.

**Audio.** `Command::Audio(Some(sink))` gives the worker the `AudioSink`; `flush_audio()` pushes SID samples each
slice (dropped when muted or `fast`). The cpal callback mixes the emulator sink and the music-editor sink.
Decision 0010: the callback multiplies the mix by the master volume (`Audio::set_volume`, an f32 in an
`AtomicU32`); `EmuView::set_volume(percent, save)` / `set_muted` write `[emulator] volume` / `muted` (`config::
read_/write_volume`, `read_/write_muted`), read back in `EmuView::new`. Mute is the emulator only; volume is both
sinks. The SID model in force = project `sid_model` (`.c64/project.toml`) or `[emulator] sid_model`
(`IdeApp::project_sid_model`, `apply_sid_model` next to every `apply_video`, `choose_sid_model` for the menu,
which saves where the model came from); `SidModel::key/from_key/ALL` ("6581"/"8580", also its serde names).

**Video.** `Command::Record(Some(FrameSink))`; the worker sends every finished VIC frame with its sound (`record_frame`; `flush_audio` fills `recorded_sound`, `update_sample_rate` makes sound without a card), slices are
shortened to < 1 frame while recording; `video::Recording` encodes in its own thread. `Record(None)` finalizes.

**Snapshots (decision 0014).** `Memory` fields marked `#[serde(skip)]` (drive, datasette, cartridge, keyboard, clock) are not in the
`mem` block; each is a separate item appended to the payload (order and versions: skill `emulation-core`). ROMs, cartridge ROM and
flash are never saved, only fingerprints; mismatches become warnings. `restore_from` keeps the host state.

## Recipes

### 1. Add a cartridge hardware type (e.g. Retro Replay, Final Cartridge III)
Copy how `MagicDesk` / `MagicDesk16` are done in `c64-core/src/cartridge.rs`.
1. `CartType`: add the variant; `CartType::from_crt` (CRT hardware id from the VICE/CCS64 CRT table) and `name()`
   (product name, not translated).
2. `Cartridge::from_crt`: if chips load differently (like Ocean: all chips into `roml`), special-case it in the
   `match (load, size)` block; set `(reset_lines, bank_mask)` in the `match kind` after parsing.
3. Reads: `roml`/`romh`/`vic_romh` (if bank storage differs); I/O: `io_read` (return `Some` only if the board
   drives the bus) and `io_write` (bank register, `state.lines` changes for on/off); `rom_write` for flash/RAM.
4. Extra mutable state (RAM, registers) goes in `CartState` (it is serialized: adding a field changes the postcard
   layout -> raise `snapshot::VERSION`).
   A cartridge RAM must also be sized in `set_state` (see `ram_len`) and created in `from_crt`.
5. A freezer: add it to `cartridge/freezers.rs` and a line to `boards!` in `tests/tests/freezers.rs`; it must return true from `CartType::can_freeze`, implement `Cartridge::freeze` (NMI + mode), release
   `state.nmi` from the register; the Freeze menu item and toolbar button appear by themselves. A board that
   reacts to reads goes in `read_access`; one with a timer in `tick`. A flash that can be saved: `writable`.
6. Errors: update the text of "cartridge hardware type {id} is not supported (...)" in `from_crt` AND its key in
   `c64-i18n/locales/fr/core.toml`; the "Plug a cartridge in..." hover text in `app.rs` (and
   `locales/fr/emulator.toml`) lists the types too. Run `cargo test -p c64-i18n`.
7. Tests: unit tests at the bottom of `cartridge.rs` (use the `crt()` helper); an integration test in
   `tests/tests/cartridge.rs` (`kernal_starts_an_8k_cartridge`, `ocean_cartridge_switches_banks` are the templates;
   needs ROMs). Real games are not distributable: `C64_TEST_CRT=/path/game.crt C64_TEST_CRT_SECONDS=20 cargo test
   -p c64-tests --test cartridge crt_from_environment -- --nocapture` writes PNGs to `target/crt-screens/`.
8. Update decision 0020, `docs/fidelity/memory.md`, `features.md`, and `docs/roadmap.md` if the type is listed there.
The UI needs no change (menu, toolbar, picker already handle any `Cartridge`; `CartridgeView.kind` = `name()`).

### More recipes (in [reference.md](reference.md))
- 2. Add a disk image format (NIB, P64) or fix D64/G64 handling (the disk is bit-level, decision 0018).
- 3. Add a tape format (WAV, T64 variants): write `Tape::from_xxx` in tape.rs, hook `program_ui::read` and the dialog filters.
- 4. Add a drive feature (second drive, sounds; the drive debugger of decision 0033 is described there): State/Undo rules, bus lines, snapshot bump.
- 8. Accept a new media type / drag and drop (no dropped-files handling exists today).
- 9. Change sound or video output (audio.rs, video.rs, movie.rs, mp4.rs).

### 5. Add a peripheral action reachable from the UI (menu item, toolbar button, command)
Copy the datasette `Save the tape as...` / `TapeKey` path or the cartridge `Take the cartridge out` path:
1. `emulator.rs`: add a `Command::Xxx(..)` variant (doc comment). If it must reset the idle/autostart state, add it
   to the two `matches!` lists at the top of `Worker::handle` (first list clears `autostart`, second clears `idle`).
   Implement `Worker::xxx(&mut self, ..) -> (String, bool)` and call it in the `match cmd` of `handle`
   (`self.message = Some(self.xxx(..))`). Set Worker-owned display state (name) there if needed.
2. If the UI needs the result: add a field to `Snapshot` (struct + `Snapshot::capture` + `publish()` for
   Worker-owned values such as names) or extend a `*View` struct from the core.
3. If it needs a file dialog or message: `EmuAction::Xxx` in `emu_ui.rs`, a `pub fn xxx_dialog(&self)` on `EmuView`
   using `crate::centering::file_dialog()`, and a branch in the `for action in std::mem::take(&mut self.emu_actions)`
   loop in `app.rs` (set `self.status = Some(msg)` on error). Pure commands call `self.emu.send(..)` directly.
4. Menu: `app/menus.rs` `emulator_menu` (`m.item(Item::new(tr!("..")).enabled(..).hover(..))` inside `m.submenu(..)`). Toolbar: the matching group block in `app.rs` (`begin(ui)`, `button(..)`
   / `toggle(..)`) and, for a new group, `ToolbarGroup` in `toolbar.rs` (`ALL`, key, label, help) + an icon in
   `icons.rs`/assets (decisions 0044, 0041).
5. `EmuView::send` marks `debug_requested` / `launch_requested` for commands that start execution: add the variant
   to those lists when it launches a program.
6. i18n: every `tr!` string needs a French entry in `c64-i18n/locales/fr/emulator.toml` (media/menus) - see the
   `translate` skill; run `cargo test -p c64-i18n`.
7. Tests: `Emulator` thread tests in `emulator.rs` (`next`, `stop_returns_machine_to_idle` pattern); core logic in
   `c64-core` tests.

### 6. Add a joystick/gamepad mapping or an input source
- New gamepad control name: `PAD_INPUTS` table in `joystick.rs` (array length is part of the type: update `[..; 27]`),
  `tr_noop!` label + French entry in `emulator.toml`, detection in `held_inputs`. Names in `c64.toml` are the
  second column of the table; unrecognized buttons are `Raw(code)` = `ButtonNNN`.
- Default mapping: `PadMapping::default()`; keyboard defaults: `DEFAULT_KEYS`. One control belongs to one action
  (`PadMapping::bind` removes it elsewhere). Reserved keys: `reserved_key` (Escape, F10-F12).
- New setting: field in `JoystickSettings` (+ `Default`), field in `config::JoystickSection` + `settings()`, the
  entry in `config::write_joystick` (default values omitted from the file), `PAD_KEY_NAMES`/`KEY_NAMES` if it is
  an action, UI in `settings_ui.rs` (`joystick_keys`, `gamepad_controls`; `joystick_changed()` decides whether
  the settings window reports a change; applied through `EmuView::apply_joystick`) and in `joystick_panel`.
- Mouse, paddles and autofire exist (decision 0016): `screen_image` records `EmuView::pointer` (C64 pixels, through `Crt::picture_pos` which undoes the curvature; buttons) when a port uses the pointer, `update_joysticks` feeds `Mixer` and `PointerDevices`. New source: extend `Sources` + `Mixer::combine` (OR per port), collect it in
  `EmuView::update_joysticks`; add a unit test like `sources_add_up_on_their_ports`. Potentiometers go through `Command::Pots(port, Option<[u8; 2]>)` to `Keyboard::set_pots`. Joystick bits go to `Keyboard::set_joystick`; the core is unchanged by new host sources.
- Keyboard layout changes: `keymap.rs` `special` (non-text keys) / `held_char` / `KeyCapture::update`; update the
  table at the top of `keymap.rs` and README. Tests at the bottom of `keymap.rs` (events built with `key()`).
- C64 keys: `C64Key` and `MATRIX` in `keyboard.rs` (unique positions test); `for_char` for typed characters.

### 7. Keep snapshots working with a new or changed peripheral
1. Mutable state of the peripheral must be `Serialize + Deserialize` (the compiler enforces it for derive'd structs;
   mark scratch with `#[serde(skip)]` and rebuild it on load). ROM/media contents that are not user state (cartridge
   ROM, drive ROM) stay out; save only what the program changed (see `CartState`).
2. A `Memory` field that is `#[serde(skip)]` must be taken and put back in `Memory::restore_from` (so loading a
   snapshot keeps the host's drive/datasette/cartridge/keyboard) and written separately in `StateRef`
   (`save_state`) and `State` (applied in `load_state`).
3. Raise `VERSION`, and add a warning (via `warnings.push(tr!(..))`, French
   entry in `core.toml`) when the snapshot and the current machine disagree (as for cartridge/drive ROM).
4. Test: `snapshot_during_a_load_goes_on_exactly` (`tests/tests/drive.rs`) and
   `snapshot_while_the_tape_plays_goes_on_exactly` (`datasette.rs`) are the templates (snapshot mid-operation,
   reload into another machine, run the same time, compare `save_state()` bytes); also `tests/tests/snapshots.rs`.
5. Host-side state (joysticks, PC keyboard, audio) is deliberately not saved (decisions 0014, 0016).

## Conventions and pitfalls

- The core never does I/O and never names the UI. Media errors are `Result<_, String>` with `tr!` messages (areas:
  `core.toml`, shared texts `common.toml`; each key in one catalog only).
- Product/hardware names (`CartType::name`, "EasyFlash", "1541") are not translated; `Drive 8`, `Datasette`,
  `Cartridge` words are (`Lecteur 8`, `Magnétophone`).
- Drive ROM absent = no drive at all: menus are disabled (`has_drive()`), `insert_disk` errors with "No 1541 drive:
  set its ROM in File > Settings." and `Load a program...` falls back to extracting PRGs (`Outcome::Run` without
  `DiskRun` -> `RunPrg`).
- Drive power off (default at IDE start) parks the drive; `any_drive(_mut)` reaches it, `Memory.drive` is `None`.
  Use `any_drive_mut()` to change a disk, never `drive` alone. `set_roms` re-creates the drive and carries the disk.
- Drive timing: do not add C64-side reads of drive state without `sync_drive()`; the +1 cycle (`now + 1` in
  `update_serial_bus`) was measured on a 2-bit fast loader (684 wrong bytes without it).
- Commands that restart the machine (`RunPrg`, `RunDisk`, `RunTape`, `InsertCartridge`, `Restart`) set
  `running = false` then `start_running(false)`; `autostart` is cleared by any new launch/reset command. A launch
  that waits for the BASIC prompt has a cycle deadline (600 s disk, 1800 s tape).
- `type_text` writes into the KERNAL keyboard buffer (max 10 chars); long strings use `type_long_text`.
- Keys: while the screen has focus the IDE shortcuts are off except F10/F11 (stepping). Escape, F10, F11, F12 are
  never valid joystick keys. Joystick keys type while the machine is in its screen editor (`Snapshot::editing`, `Worker::is_editing` -> `KeyCapture::set_editing`). They are detected by logical key on press and released by physical key; the
  text event right after is swallowed (`skip_text`).
- Keyboard queue timing is in emulated cycles; tests must tick the machine, not wall-clock.
- EasyFlash flash contents and cartridge ROM are not in snapshots; restoring needs the same cartridge plugged in
  (warning otherwise). A cartridge write in EasyFlash flash is lost when unplugged unless saved with "Save the
  cartridge as…" (warning on take-out; amber dot on the toolbar Save button).
- `Region::at` is also used by the UI memory view (`emu_ui.rs`): changing the PLA map changes the CPU panel and the
  "ROM, not editable" display; a test checks every mode against the table (`memory.rs`).
- The Ocean 16K test case in `from_crt` assumes size 0x80000 =
  8K mode. Decision 0020 lists the freezers left out.

## Verify

- Core: `cargo test -p c64-core` (cartridge, drive, via, disk, tape, image, keyboard, snapshot, memory tests: no
  ROMs needed).
- Integration: `cargo test -p c64-tests --test drive --test datasette --test cartridge --test keyboard --test
  snapshots -- --nocapture`. They need `c64.toml` at the root with `[roms] kernal/basic/chargen` (and `drive1541`
  for `drive.rs`); without them a test prints `SKIPPED` and still counts as `ok`: check with
  `... -- --nocapture 2>&1 | grep SKIPPED`. KickAss is not needed.
- IDE: `cargo test -p c64-ide` (keymap, joystick, program_ui, video, audio, emulator thread, config tests);
  audio hardware tests are `#[ignore]`.
- i18n after any `tr!` change: `cargo test -p c64-i18n`. Then `cargo clippy --workspace --all-targets`,
  `cargo fmt --all`.
- GUI checks (menus, picker, joystick panel): only under Xvfb `DISPLAY=:99`, with `XDG_CONFIG_HOME` and the config
  redirected to a scratch folder (the IDE writes `~/.config/kernal-studio/c64.toml` otherwise).
- Programs used for manual checks (no automated test): (B)arty Demo (drive fast loader), "Sherwood"
  (turbo tape), Van Helsing (Ocean), SVC64 Stronger / Update 3 (Magic Desk 16K / EasyFlash).

## Related decisions (`docs/decisions/`)

- `0015-keyboard.md`: Keyboard
- `0016-control-ports.md`: Control ports: joysticks, mouse, paddles, light pen
- `0017-running-programs.md`: Running a program
- `0018-1541-drive.md`: 1541 drive
- `0019-datasette.md`: Datasette
- `0020-cartridges.md`: CRT cartridges
- `0023-1551-drive.md`: 1551 parallel drive
- `0009-cia.md`: Cycle-exact CIA
- `0010-sid.md`: SID
- `0014-snapshots-and-rewind.md`: Snapshots and rewind
- `0013-warp.md`: Warp mode
- `0021-c128.md`: Commodore 128
- `0024-screen-and-video.md`: Screen, beam position and video
- `0033-1541-debugger.md`: 1541 debugger
- `0041-panels-and-layouts.md`: Panels, side bars and layouts
