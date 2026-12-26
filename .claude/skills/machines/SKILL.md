---
name: machines
description: Map and recipes for the machines Kernal Studio emulates besides the C64, the C128 and the TED machines (C16, C116, Plus/4), across the core, toolchain, debugger and IDE. Covers c64-core machine.rs (Machine, Rom), c128.rs (MMU 8722), vdc.rs (8563, 80 columns), ted.rs, ted_sound.rs, memory/ted_bus.rs, acia.rs (6551), the 1551 seen from the machine, ted_ui.rs, their ROM settings (c128_*, plus4_*, dos1551), the project keys machine / ram / drive, the panels that follow the hardware (layout.rs Context) and their tests against x128 and xplus4. Use when asked to add or fix something on a C128, C16 or Plus/4, to add another machine (VIC-20, C64 DTV, PET...), a memory expansion, a feature that depends on the machine, BASIC 7.0 or 3.5 in the debugger, or when something works on a C64 only. French wording - "mode C128", "écran 80 colonnes", "le Plus/4", "ajoute une machine", "selon la machine du projet", "ça ne marche pas sur C16". Names - Machine, Rom, has_ted, build_symbols, set_machine, SetMachine, SetTedRam, Use1551, C128, Mmu, Vdc, Ted, TedPart, TedSound, TedView, Acia, Dialect::V7, Dialect::V35, Basic7, Basic35. Chips of the C64, snapshots and the thread are in `emulation-core`, the drives in `peripherals`, tokenizer and checker in `toolchain`.
---

# Machines: C64, C128, C16, Plus/4

`app.rs` below stands for `IdeApp`: `c64-ide/src/app.rs` and its modules `c64-ide/src/app/*.rs` (which function is where: skill `ide-ui`).

One machine type for all: `C64 {cpu, mem}`. What a machine adds lives in `Memory`:
`c128: Option<Box<C128>>`, `ted: Option<Box<TedPart>>`, `d1551: Option<D1551Slot>`. The C128 is a C64 with
more; a TED machine replaces the C64's chips, which stay in `Memory` and are not ticked.

## `machine.rs`

`Machine::{C64, C128, C16, Plus4}` (`ALL`, `name()`, `key()`/`from_key()` = `c64`, `c128`, `c16`, `plus4`, `has_ted()`,
`build_symbols()` = `C64` | `C128` | `C16 TED` | `PLUS4 TED`). `Machine::rom() -> &'static Rom` holds every address that depends on a ROM:

| | C64 | C128 | C16, Plus/4 |
|---|---|---|---|
| BASIC start | $0801 | $1C01 | $1001 |
| Keyboard buffer / count | $0277 / $C6 | $034A / $D0 | $0527 / $EF |
| Function-key text count | - | $D1 | $055D |
| Key-wait loop | $E5CD-$E5D4 | $C25E-$C263 | $D90A-$D90F |
| BASIC statement hook | $A7E1 | $4A9F | $8BD3 |
| CURLIN / TXTPTR | $39 / $7A | $3B / $3D | $39 / $3B |

Never write one of these figures elsewhere. They are those of the stock ROMs.

`C64::set_machine(machine) -> Result` checks the ROMs (`Roms::missing_c128()`, `missing_ted(standard)`), builds the
part and resets; `set_ted_ram(kb)`, `set_video_standard`, `basic_start()`, `keys_pending()`. `RomPresence::{c128, ted, dos1551}`.

## C128 (decision 0021)

- `Memory::c128_mode()` = C128 present and MCR bit 6 = 0 (else its C64 mode, plain PLA).
- `c128.rs`: `Mmu` (CR `$D500`/`$FF00`, PCR A-D, LCR `$FF01-04`, MCR, RCR, page pointers P0/P1 swapped, `area(addr) -> Area`,
  `write_area`, `vic_bank`), `C128 {mmu, ram1, color_ram1, key_lines ($D02F), d030, half_cycle, vdc}`. In `memory.rs`:
  `c128_io_read/write`, `c128_peek/write`, the VIC view (bank from RCR bit 6, upper 4 KB of the 8 KB chargen, port bit 2 = RAM
  instead of chargen, port bit 1 = colour bank), `poke_cpu_ram/poke_ram/poke_color_ram` (debugger), `idle_cycles(n)`.
- `vdc.rs`: 8563 at register level (R18/R19/R31 auto-increment, R30 block fill/copy, status),
  `Vdc::render(frame) -> VdcFrame` (text with attributes and cursor, bitmap, `BORDER`, `RGBI` palette). Shown by `EmuView::vdc_panel`
  (`Pane::Screen80`), computed only when asked (`EmuView::set_vdc_screen`).
- 2 MHz: `$D030` bit 0; `cpu_access_cycle` lets two non-I/O accesses share one 1 MHz tick (`half_cycle`, `Memory::fast_accesses`
  subtracted in `C64::step`), so `cpu.cycles` stays in 1 MHz cycles.
- Extra keys: matrix columns 8-10 through `$D02F`; CAPS LOCK (`Keyboard::caps_lock`, port bit 6) and 40/80 DISPLAY (`display_80`, MCR
  bit 7) are locks outside the matrix, `Command::C128Locks`, `Snapshot::c128_locks`; host state kept by `release_all`. PC keys: `keymap.rs` (skill `peripherals`).
- BASIC 7.0 keeps `GOSUB`/`FOR`/`DO` frames on its own stack in bank 0, from $09FF down, top in $7D/$7E (`basic_stack_depth` in `emulator.rs`).
- Left out: Z80 and CP/M, 1571 and fast serial, VDC to the cycle.

## TED machines (decisions 0022, 0023)

- `memory/ted_bus.rs`: `TedPart` (machine, `ted`, ROM banks `$FDD0-$FDDF`, ROM/RAM switch `$FF3E/$FF3F`, `$FD30` key columns, `ram_kb`,
  `acia`), `ted_access_cycle` (one tick per access, two at single clock, waits while `Ted::blocks_cpu`), `ted_tick`, `ted_port_read`.
  With `ted` set, `Bus` read/write/peek, `region`, `irq`, `timing`, `frame`, `frame_count`, `beam` go to the TED.
- `ted.rs`: `Ted` (registers, three timers, raster IRQ, display drawn **line by line** from the registers at its start, colours 0-127 =
  luminance × 16 + hue), `PALETTE` (fitted to xplus4), `key_position(C64Key)` (Plus/4 matrix), `view -> TedView`. `Timing::TED_PAL`/`TED_NTSC`
  count the **double clock** (114 cycles per line, 1,773,447 / 1,789,772 Hz, `pixels_per_cycle` 4). Constants measured on xplus4:
  `REFRESH_SINGLE`, `DISPLAY_SINGLE`, `LAST_SINGLE_LINE`, `DMA_HOLD`, `DMA_LINES_END`, `HCOUNT_ZERO`. xplus4 line = TED line + 55 on PAL.
- `ted_sound.rs`: `TedSound`, ticked by `Ted::tick`: two 10-bit counters (`COUNT_CYCLES` = 8), 8-bit noise, `LEVEL_ONE`/`LEVEL_TWO`. The D/A
  mode follows the volume, on purpose unlike xplus4.
- Port of the 7501: bits 0-2 DATA, CLK, ATN out (inverted; CLK is also the tape write line), bit 3 motor, bit 4 tape read
  (`TedPart::tape_level`), bits 6-7 CLK and DATA in (kept in `cia2.pa_input`). `$FD10` bit 2 = tape key sense. `Memory::follow_machine_clock`
  gives the datasette and the sound the machine's clock.
- RAM: C16 16 KB, or 32/64 (`C64::set_ted_ram`). `acia.rs`: `Acia` at `$FD00-$FD0F`, Plus/4 only, nothing connected (status $70).
- 1551: `Memory::d1551` (`want_1551` host wish, `update_1551`, `sync_1551`, no undo), interface `$FEF0-$FEFF`; the drive itself is in `peripherals`.
- BASIC 3.5 frames: from $07B0 down, top in $7C/$7D.
- Fidelity: `docs/fidelity/ted.md` (level 2). Not done: registers written mid-line, NTSC and C16 not
  compared with xplus4, TED cartridges, user port, `.vsf`.

## Where the machine matters outside the core

| Place | What |
|---|---|
| `project.rs` | `ProjectConfig::{machine, ram, drive}`, `OPTIONAL_PROJECT_KEYS`; edited in `project_settings_ui.rs` (warns when ROMs are missing) |
| `app.rs` | `apply_video` sends `SetVideoStandard`, `SetMachine`, `SetTedRam`, `Use1551`; `build` picks `Assembler::{Basic, Basic7, Basic35}` and the defines; menus and toolbar hide Cartridge, SID, VIC-II on a TED machine |
| `emulator.rs` | `Worker::set_machine`, `has_kernal`, `basic_stack_depth`, `Snapshot::{machine, ted, vdc_frame, c128_locks}` |
| `layout.rs` | `Context {machine, drive_1541}`, `Pane::exists(context)`, panel names per machine (decision 0041) |
| `emu_ui.rs`, `ted_ui.rs` | port panel (`ted_ui::rom_map`), TED panel (`ted_ui::show`), RAM bank 1 view (`MemView::Ram1`), palettes |
| `config.rs` | `[roms]` keys `c128_{kernal,basic_lo,basic_hi,chargen}`, `plus4_{kernal,kernal_ntsc,basic,function_lo,function_hi}`, `dos1551`: `RomPaths`, `load_roms`, `GROUPS`, `c64.example.toml` |
| `highlight/mod.rs`, toolchain `basic/` | `Language::{Basic7, Basic35}`, `Dialect::{V2, V7, V35}` (skills `code-editor`, `toolchain`) |
| `keymap.rs`, `keyboard_ui.rs`, `joystick.rs` | extra keys; `Device::exists_on(machine)` (TED: joystick or nothing) |
| `../docs/manuals/{c128,plus4}` | user documentation: keep in step with registers and keywords (skill `help-docs`) |

## Recipes

### A feature that depends on the machine
1. Core: test `mem.machine()`, `has_ted()`, `c128_mode()`; a ROM address goes in `Rom`; time from `c64.timing()`.
2. UI thread: `self.emu.snapshot().machine`; a panel that has no meaning elsewhere: `Pane::exists`. Hide what the machine does not have, do not grey it out.
3. Try it on the four machines, and with the ROMs of a machine missing (the error must leave the machine usable).

### Add a machine
1. `machine.rs`: variant, `ALL`, `name`, `key`, `build_symbols`, `rom()` (measure the figures on the real ROM). The compiler lists most of the `match`es; also grep `has_ted(` and `Machine::C128`.
2. A C64 with more: a part like `C128`. Other chips: a part like `TedPart` with its own bus file, and every `Memory` accessor (`timing`, `frame`, `beam`, `irq`, `nmi`, sound) routed to it. Add a `Timing` if the clock differs.
3. ROMs: `Roms::set_*` + `missing_*` + `RomPresence`, then the `config.rs` row above and `RomsConfig` in `tests/src/lib.rs`. ROMs are never distributed.
4. `C64::set_machine`: check the ROMs before touching anything.
5. Snapshot: add the part, raise `VERSION` (recipe C of `emulation-core`).
6. IDE: the table above, line by line. BASIC: a `Dialect` checked against the ROM's own tokenizer.
7. VICE: a `Session::start_*` in `tests/src/trace.rs`, `boot_*` in `tests/src/lib.rs`, a fidelity page, a decision record.

## Tests

- `tests/tests/c128.rs` (`boot_c128`): boot, BASIC 7.0 run, tokenized and checked like the ROM, keypad, locks, 80 columns (PNG in
  `target/c128-screens/`), snapshot, FAST. `boot_matches_x128` is ignored: x128 keeps a state after its Z80 boot (decision 0021).
- `tests/tests/ted.rs` (`boot_ted`, `boot_ted_with_drive`, `boot_ted_with_1551`, `ted_screen_lines`): boot, C16 RAM sizes, `TED_PROGRAMS` against
  xplus4 captures, 1541, 1551, tape; `tests/tests/basic_35.rs`. Tests print SKIPPED without the ROMs.
- `vice_trace`, `vice_frames`, `vice_audio` take `--plus4` or `--c16` (skill `improve-emulation`); the C128 only through `Session::start_c128`.
- IDE: `cycle_tests.rs` (`debug_basic` per machine), `layout.rs` tests (panels per `Context`).
