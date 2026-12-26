---
name: debugger
description: Map and recipes for the debugging features of Kernal Studio - crate c64-debug (disassembler, expressions, symbol table, watches) and, in c64-ide, the debugger panels (emu_ui.rs, breakpoints.rs, memory_zones.rs, memory_edit.rs, sid_ui.rs, vic_ui.rs, ted_ui.rs, drive_ui.rs, Watches / Breakpoints / Execution history in app.rs), the calculator (calc.rs), the breakpoints, steps and run-to of the emulator thread (emulator.rs), the 1541 debugger and BASIC debugging (basic/inspect.rs). Use when asked to add or change a debugger panel, an expression operator (conditions, watches), a breakpoint kind, a hit counter, a stepping command, to show new chip state, annotate or edit memory, or change the disassembler, symbols or calculator. French wording - "ajoute un point d'arrêt", "point d'arrêt mémoire", "pas à pas", "nouveau panneau du débogueur", "surveillance (watch)", "condition de point d'arrêt", "vue mémoire", "désassemblage", "historique d'exécution", "débogueur du 1541", "calculatrice", "zones mémoire". Names - Command::Step, StepOver, StepOut, RunTo, BasicStep, DriveStep, SetBreakpoints, Snapshot, BreakMap, MemoryBreak, HitKey, Breakpoints, SavedDebug, Expr, SymbolTable, eval_watch, EmuView, DrivePanels, Pane, MemoryIndex, RowZones, PokeTarget, inspect::Condition.
---

# Debugger: c64-debug, debugger panels, stepping, BASIC debugging

`app.rs` below stands for `IdeApp`: `c64-ide/src/app.rs` and its modules `c64-ide/src/app/*.rs` (which function is where: skill `ide-ui`).

Domain boundaries: the CPU/VIC/SID/CIA cores are in `c64-core` (skill `improve-emulation` for
accuracy work); documentation packs (`.ksdoc`, memory maps) are in `c64-docs` (skill
`convert-documentation`); user-visible texts follow the `translate` skill. Panels/windows
layout (docking, profiles) is `layout.rs`, only touched here to register a pane.

## Map

Workspace root is `/home/damien/dev/kernal-studio/kernal-studio` (crates are top-level dirs, no `crates/`).

### c64-debug (no GUI, no emulator dependency; only uses `c64-i18n`)
- `lib.rs`: re-exports `disassemble`, `opcode_info`, `Instruction`, `Mode`, `Expr`, `Registers`,
  `SymbolTable`, `WatchValue`, `eval_watch`, `PALETTE`, `screen_code_to_char`, `petscii_to_screen_code`.
- `disasm.rs`: `disassemble(addr, read: impl Fn(u16)->u8) -> Instruction` (6510 incl. illegal
  opcodes, mnemonic prefixed `*` in `Instruction::text`). `Instruction {addr, bytes, mnemonic,
  illegal, operand, target: Option<Target>}`; `Target {addr, prefix, suffix}` is the operand
  address that `Instruction::text_with(&SymbolTable)` replaces by `name` / `name+n`; `hex()`,
  `len()`. Opcode table = `opcode_info(opcode) -> (mnemonic, Mode, illegal)`; `Mode::size/syntax/name`.
- `expr.rs`: expression language for conditions and watches. `Expr::parse(text, &SymbolTable)`
  (symbols are substituted by their VALUE at parse time), `eval(&Registers, peek)`, `is_true`,
  `or` (combine two conditions: text becomes `(a) || (b)`), `text()`. Internals: `Token`
  (`tokenize`, symbol list const `SYMBOLS`), recursive descent `Parser::level/or/and/cmp/bit_or/
  bit_xor/bit_and/sum/unary/atom`, AST `Node` (`Num, Reg, Byte, Word, Not, Bin(Op,..)`), `Reg`,
  `Op`, `eval(node, regs, peek)`, `register(name)`. All values are `u16` with wrapping math.
  Syntax: numbers `10 $0F %1010`; regs `A X Y SP PC P`, flags `C Z I D V N`; `[addr]` byte,
  `w[addr]` word; ops low->high: `|| && (== != < <= > >=, not chained) | ^ & + -`, then unary `! -`.
- `symbols.rs`: `SymbolTable::new(iter of (name, value:i64, is_label))` (values outside
  0..=$FFFF ignored; constants only by name, labels also by address). `label_at`, `labels_at`,
  `labels_in(range)`, `name_for(addr)` (`name+n`, n<=2 = `MAX_OFFSET`), `resolve(text)` (Go to:
  `name+off`, name, then `$hex`/`hex`/`#dec`/`%bin`; name wins over hex), `value_of`.
- `watch.rs`: `eval_watch(text, symbols, regs, peek) -> Result<WatchValue, String>`;
  `WatchValue::{Bytes(addr, Vec<u8>), Word, Value}` with `display()`. Syntax: `name|$addr`
  (byte there), `,w` word, `,1..16` bytes, anything else = `Expr` value.
- `screen.rs`: `screen_code_to_char` (Unicode approximation), `petscii_to_screen_code` (KERNAL table, `None` for control codes), `PALETTE` (16 C64 colours).

### c64-ide (egui app)
- `emulator.rs`: emulator THREAD. `Emulator::start/send/snapshot/version`; `Command` enum
  (Step, StepOver, StepOut, RunTo(HashSet<u16>), BasicStep(StepKind), RunToBasic, Run, Pause,
  Stop, Restart, SetBreakpoints(BreakMap), SetBasicBreakpoints(BasicBreakMap), SetMemoryBreakpoints,
  SetDriveBreakpoints, DriveStep(StepKind), DriveDebug(bool), ResetHits, History(bool),
  Poke(PokeTarget,addr,val), SidScope(bool), SetRegister(Register, u16) (decision 0029, paused only; PC also bumps `stop_id` and clears `jammed`), …); `Snapshot` (what the UI reads, built by `Snapshot::capture` +
  `Worker::publish`); `Worker` (owns the `C64`, fields `breakpoints`, `basic_breakpoints`,
  `memory_breakpoints`, `drive_breakpoints`, `drive_goal`, `hits`, `drive_hits`, `history`,
  `temp_break`, `step_out`, `last_was_return`, `basic_goal`, `skip_first`, `stop_id`, `break_hit`); `Worker::handle(cmd)`, `Worker::run` (main loop), `Worker::stopped`,
  `start_running(resume)`; `Stop` enum (why it stopped); `hit()` (breakpoint + condition);
  `registers(&C64) -> Registers`; BASIC support: `BasicStatement::under_pc`, `gosub_depth`,
  `BasicGoal`, `basic_line(ram, machine)`; the ROM addresses come from `Machine::rom()`
  (`c64-core/src/machine.rs`: `basic_statement`, `curlin`, `txtptr`; C64 `$A7E1/$39/$7A`, C128
  `$4A9F/$3B/$3D`, C16/Plus4 `$8BD3/$39/$3B`).
  Types: `BreakMap = HashMap<u16, Break<Expr>>`, `BasicBreakMap = HashMap<u16, Break<Condition>>`,
  `StepKind {Into, Over, Out}`, `PokeTarget {Ram, Ram1, CpuRam, ColorRam, DriveRam}` (`Ram1` = bank 1 of a C128, `CpuRam` = where the CPU sees, MMU applied). Memory breakpoints, hit counters and
  the execution history: recipe 3.
- `emu_ui.rs`: `EmuView` (UI-side owner of `Emulator` + latest `Snapshot` + `SymbolTable` +
  memory view state). Panels as methods: `cpu_section` (JAM warning,
  registers, flags, raster, cycles; no command buttons; a click on a value opens a hex field (`reg_edit`, `parse_register`), a click on a flag toggles it; returns a status message), `port_section` (port $00/$01, banking, ROM presence), `disasm_section`
  (12 lines from PC, click = `EmuAction::ToggleBreakpoint`), `stack_section`, `memory_panel`
  (+ `memory_row`, `paint_glyphs`, `row_labels`, `edit_memory`, `poke_target`, `select_visible`, `show_address`),
  `sid_panel` -> `sid_ui::show`, `screen_panel`. `update(now)` pulls a new snapshot and records
  changed bytes (`changed_cpu`/`changed_ram`: (version, time) per byte, drives the fade).
  `send(cmd)` wraps `Emulator::send` and sets `debug_requested`/`launch_requested` flags.
  `EmuAction` = actions that need the app (dialogs, `ToggleBreakpoint(u16)`, `ToggleDriveBreakpoint(u16)`).
  `MemView {Cpu, Ram, Ram1}` (`Ram1` and the labels "RAM 0"/"RAM 1" only when `Snapshot::ram1` is `Some`, i.e. a C128; Go to accepts `1:$4000`; `view_bytes()` picks the array); `MemText {Screen, Petscii, Ascii}` (text column, decision 0031, `[ide] memory_text` via `config::read/write_memory_text`); consts `BYTES_PER_ROW=16`, `ROWS`, `TEXT_START`. The text column of screen codes/PETSCII is drawn with CHARGEN glyphs (`set_chargen` from `app.rs::load_chargen`, `glyph_texture` 16x16 atlas, two text columns per byte, painted over the row by `paint_glyphs`); without CHARGEN, Unicode from `screen_code_to_char`.
- `breakpoints.rs`: `Breakpoints` (IDE-side set: `lines: file -> line -> Settings`,
  `addresses: addr -> Settings`, `memory: Vec<MemoryEntry>`, `drive: addr -> Settings`,
  `debug: Option<DebugInfo>`, `dirty`, `unsaved`; `Settings {condition, from}`). Key fns:
  `toggle_line/toggle_address/toggle_drive`, `set_*_condition`, `set_*_from`, `clear` (Delete all
  breakpoints), `break_map(&symbols)`, `memory_breaks`, `drive_break_map`,
  `basic_break_map()`, `effective()`, `is_basic()`, `execution_line(&Snapshot)`, `location_of`,
  `addresses_for_line`, `lines_of(file)` (for the editor margin), `set_debug`, `take_dirty`,
  `mark_dirty`, `take_unsaved`, `to_saved/load_saved`, `moved/deleted` (file renames).
  Persistence types `SavedBreakpoint {file, line, address, end, access, condition, from, drive}`, `SavedDebug {breakpoints, watches}` -> `.c64/debug.toml`
  via `project_dir::{read, replace, DEBUG}`.
  Paths are compared with `Breakpoints::same_file` (`c64_toolchain::RealPaths`, resolved once), never with
  `c64_toolchain::same_file`, which asks the disk: these lists are read at every frame. Whatever moves or opens files calls `files_changed()`.
- `app.rs` (debugger parts): `Pane::{Cpu, Port, Disasm, Stack, Breakpoints, Watches, Memory,
  History, Sid, Vic, Ted, DriveCpu, DriveDisasm, DriveMemory, Screen}` rendered by `pane_body`; `breakpoints_section`, `watches_section`,
  `condition_field` + `ConditionLanguage::{Machine(&SymbolTable), Basic}`, `debugs_basic`,
  `sync_breakpoints`, `save_debug_state`, `step(StepKind)`, `basic_is_started`, `run_to_cursor`,
  `history_section`, `drive_step`, `follow_execution` (on new `stop_id`: "Debugging" profile, go to the source line),
  `handle_shortcuts` (`SC_EMU_STEP` F11, `SC_EMU_STEP_OVER` F10, `SC_EMU_STEP_OUT` Shift+F11,
  `SC_EMU_RUN_TO_CURSOR` Ctrl+F10, `SC_EMU_SET_NEXT` Ctrl+Shift+F10 (`set_next_statement`, consumed before Ctrl+F10), `SC_TOGGLE_BREAKPOINT` F9, `SC_EMU_RUN` F8, `SC_CALC` F6),
  menus "Emulator" and toolbar "Stepping" group, `symbol_table(&[Symbol])`, `EmuAction` dispatch.
- `layout.rs`: `Pane` enum, `ALL`, `exists(Context)` (`Context {machine, drive_1541}` from
  `EmuView::context()`: panels follow the hardware, decision 0041), `title`, `key` (name in `c64.toml`),
  `default_place`, `window_size`; default profiles (`default_profiles`: "Debugging" profile opens Screen, Cpu,
  Disasm, Breakpoints, Watches, Memory). `icons.rs`: `pane_icon(Pane)` + `SVG_FILES` (embedded
  `assets/icons/<name>.svg`, one per pane).
- `memory_zones.rs`: documented zones in the memory view: `ZoneColors`, `RowZones`
  (`backgrounds`, `paint_name`, `tooltip`), `kind_color(kind)`, `cell_rects`, `cell_at`, `GUTTER`.
  Data comes ONLY from `c64_docs::memory::MemoryIndex` (`regions()`, `region_at`, `at(addr, Bank)`),
  built from the `memory.toml` of installed packs; `Bank::{Ram, Basic, Kernal, Chargen, Io}`.
- `memory_edit.rs`: keyboard model of in-place hex editing: `EditKey`, `edit_keys(events,..)`,
  `MemoryEdit::{digit, confirm, cancel, pending_at}`, `moved`, `scroll_target`. Pure, unit tested.
- `sid_ui.rs`: `show(ui, &Snapshot)` = 3 voices, filter, oscilloscope; helpers `frequency_hz`,
  `note_name`, `trigger`; reads `Snapshot::sid_voices/sid_filter/sid_scope`.
- `ted_ui.rs` (decision 0022): "TED" window (`Pane::Ted`, floating) of the C16/Plus/4, decoded from
  `Snapshot::ted` (`c64_core::ted::TedView`: regs $FF00-$FF1F read with `peek`, timers running, voice
  levels, `rom_on`, `banks`; built by `Memory::ted_view`); helpers `voice_value`, `matrix_base`,
  `charset_base`, `bitmap_base`, `rom_bank`; `rom_map` is shown by `EmuView::ted_port_section` (the port
  panel of a TED machine). The SID and VIC-II panels are not shown on a TED machine, nor this one elsewhere (`Pane::exists`, decision 0041).
- `vic_ui.rs` (decision 0032): "VIC-II memory" window (`Pane::Vic`, floating). `VicSource {ram, chargen, bank}`
  reads like the VIC-II (CHARGEN at $1000-$1FFF of banks 0/2; `cpu_address` -> `Location::{Ram, Chargen}`),
  `Registers::new(&snap.vic_regs)` (matrix/charset/bitmap offsets, ECM/BMM/MCM, colours), `sprite_info`, pure
  decoders to colour indexes (`CLEAR` = transparent) `decode_sprite`, `decode_sprite_grid`, `decode_charset`,
  `decode_bitmap`, `decode_screen`; `show(ui, snap, chargen, &mut VicUiState) -> Option<u16>` (tabs Sprites /
  Characters / Bitmap / Screen, "Follow the VIC-II" or manual bank/addresses, textures rebuilt per snapshot
  version for the shown tab only). `EmuView::vic_panel` turns a clicked address into `show_address` (RAM view
  if the CPU sees ROM/I-O there); `app.rs` then opens `Pane::Memory`. Snapshot fields: `vic_regs` (`VIC_REGS`),
  `vic_bank`, `color_ram`.
- `drive_ui.rs` (decision 0033): `DrivePanels`, the three 1541 panels, see recipe 11.
- `calc.rs`: programmer's calculator. Engine `Calc` (no UI: `bits`, `signed`, `Base`, `BinOp`,
  `UnOp`, `digit`, `binary`, `equals`, `unary`, `format`, `parse_number`) and window
  `CalcWindow {open, show(ctx, keyboard_free), contents, keypad, bits_row, keyboard}`. Floating
  window, never a pane. Infix, left to right, no precedence.
- `cycle_tests.rs` (`#[cfg(test)]`): end-to-end scenarios on the real emulator thread (see Verify).
- `address_link.rs` (decision 0036): Ctrl+Shift+click on an address in the editor (Ctrl+click = go to definition) -> `EmuView::show_address`.
- `source_symbols.rs`: symbols of the KickAss source for the editor (not the debugger table).

### c64-toolchain BASIC
- `basic/mod.rs`: `tokenize(text)` / `tokenize_for(text, Dialect)` `-> Program {prg, lines: Vec<BasicLine>, problems}`, `build()`
  (gives `DebugInfo.basic_lines` = line number -> source line -> tokenized address).
- `basic/check.rs`: `check(lines, complete, dialect) -> Vec<Problem>` (called by `tokenize`): parser that
  follows the ROM; `Severity::Error|Warning`; messages via `tr!` (catalog `debug-toolchain.toml`).
- `basic/inspect.rs`: BASIC-language counterpart of c64-debug: `Condition::{parse, is_true(Memory),
  or, text}` (breakpoint conditions on BASIC lines), `watch(text, Memory) -> Result<String,String>`.
  Handles `TI/TI$/ST`. Own `Parser`
  with `LEVELS` table; true = -1; two characters of a name count.
  `inspect::Memory {dialect, cpu, ram}` (built by `emulator::basic_memory`): pointers and clock per dialect (V2 `$2D`/`$A0`, V7 `$2F`/`$A0`,
  V35 `$2D`/`$A3`); variables, arrays and strings are read in `ram` (bank 1 on a C128, under the ROM on a Plus/4), `PEEK` through `cpu`.
- `debuginfo.rs`: `DebugInfo {sources, ranges, breakpoints (.break), basic_lines}` with
  `addresses_for(file,line)`, `location_of(addr)`, `basic_location(number)`; `parse_debug_info`
  reads KickAss `-debugdump`.

## How it works

**Threads.** The `Worker` thread owns the `C64`. The UI never touches it: it sends `Command`s
(`EmuView::send` -> mpsc) and reads a `Snapshot` (an `Arc<Mutex<Snapshot>>`) published after each
command and every ~16 ms while running (`PUBLISH_INTERVAL`). `EmuView::update` swaps in the new
snapshot when `Emulator::version()` changed. Everything the UI shows must therefore be COPIED into
`Snapshot` (note: `ram` and `cpu_view` 64 KB are cloned at each publish).

**Run loop** (`Worker::run`): while running, computes how many cycles are due (PAL clock, or one
frame in warp) and calls `C64::run_for` when nothing is watched, else `C64::run_until(max,
skip_first, stop)`; `stop(&C64)` is called BEFORE each instruction, in this order: 1541 stop
(`Stop::Drive`), `memory_hit` (access of the instruction that just ran), step-out end (`step_out` SP + `last_was_return`: RTS/RTI that leaves SP above start), `temp_break` (step
over return address, run to cursor), code breakpoints (`hit` -> `Expr::is_true` with `registers(c)`
and `c.peek`), then BASIC (`BasicStatement::under_pc` when PC == `Machine::rom().basic_statement` and the byte is `JMP ($0308)`:
BASIC line breakpoints, then `basic_goal.is_reached`). The result is a `Stop` variant; `stopped()`
clears the temporary state, bumps `stop_id`, sets `break_hit`, then a `tr!` message is set and the
snapshot published. The cost of watching only exists when something is armed (`watching`).
`skip_first` lets a resume run the instruction under a breakpoint without re-stopping.

**Step commands** (`Worker::handle`): `Step` executes one instruction synchronously (ignores
the C64's breakpoints; a 1541 breakpoint can still stop, `after_single_step`) then `stopped`. `StepOver`: if opcode at PC is `$20` (JSR) -> `start_running(true)` with
`temp_break = {pc+3}`, otherwise like Step. `StepOut`: stores SP, sets `last_was_return`, runs.
`RunTo(addrs)`: temp_break. BASIC: `BasicStep(kind)` / `RunToBasic(lines)` set `basic_goal`; Step
over/out count GOSUB frames in the stack (`gosub_depth`: `$81` FOR = 18 bytes, `$8D` GOSUB = 5; on a C128
`basic_stack_depth(ram, pointer, top)` walks the BASIC 7.0 stack in bank 0 from `$09FF` down to the pointer
`$7D/$7E`, or the BASIC 3.5 one (C16/Plus/4) from `$07B0` down to `$7C/$7D`: FOR 18, GOSUB 5, DO `$EB` 5;
decisions 0021, 0022; `Machine::rom()` gives the statement hook, `$8BD3` on TED machines).
Commands that execute code also reset `idle` and make `EmuView::send` set `debug_requested` (the app
then switches to the debug profile).

**Breakpoints data flow.** IDE keeps lines (file, line) and addresses (`Breakpoints`). After each
change (`dirty`), after each successful build (`set_debug` then `sync_breakpoints`, BEFORE launching)
and when symbols change (`mark_dirty`, conditions are re-parsed because symbols are substituted at
parse time), `app/debug.rs::sync_breakpoints` sends `SetBreakpoints(break_map(symbols))`,
`SetBasicBreakpoints(basic_break_map())`, `SetDriveBreakpoints` and `SetMemoryBreakpoints`. `break_map`: addresses + (line addresses if the build is NOT
BASIC) + `.break` of the source; several conditions at one address are OR-ed (`add_break` /
`Expr::or`, the smallest `from` applies); no condition or invalid condition = always stop (the error is shown in the list);
`.break` wins. For a BASIC build, lines go to `basic_break_map` instead (a line is data for the CPU).
Saved on change (`take_unsaved` -> `save_debug_state` -> `.c64/debug.toml`), loaded on project open
(`SavedDebug::load`).

**Following the execution.** `follow_execution` (every frame) compares `snapshot.stop_id` to
`last_stop_id`; on a new stop not running -> `layout.activate_run_profile()` and
`Breakpoints::execution_line(snap)` (PC -> source line via `DebugInfo`, or BASIC current line from
`curlin` via `basic_line`) -> `Action::GotoLine`; a 1541 stop (`snap.drive_stop`) opens `Pane::DriveDisasm`
and uses the drive's PC. `snap.idle` flips -> back to the edit profile.

**Which language, where.** Condition/watch language = machine (`c64_debug::Expr`) for code
addresses and assembler projects, BASIC (`inspect`) for BASIC lines and watches of a BASIC project
(`debugs_basic`: last build is BASIC, or main file is `.bas`). `A X Y` are registers in one, variables
in the other (decision 0027).

**Memory view.** `MemView::Cpu` = `snap.cpu_view` with banking, `Ram` = `snap.ram`, `Ram1` = bank 1 (C128). Per
frame only visible rows are laid out (`show_rows`); each row is one `LayoutJob` (`memory_row`) with a
format per byte (region colour, change fade, PC, label underline, pending digit). Zones: `RowZones`
paints backgrounds under the text from the `MemoryIndex` using `mem_bank(addr)` (CPU view follows
banking -> `Bank`; on a C16/Plus4 the zones are off and the Zones box disabled, since the index is the C64's: `documented` in `memory_panel`, decision 0022); the margin (`GUTTER`) names zones. Editing: click selects a byte and takes the
focus of an invisible widget; keys -> `memory_edit::edit_keys` -> `MemoryEdit` -> `Command::Poke`
(ignored by the worker unless paused and not idle). `poke_target` decides what is writable (RAM
view: all 64 KB; CPU view: RAM except $00/$01, and colour RAM; ROM/I-O refused with a message).

## Recipes

### 1. Add a debugger panel/view (a new `Pane`)
Copy `Pane::Stack` (simple, snapshot-only) or `Pane::Watches` (needs app state).
1. `layout.rs`: add the variant to `Pane`, to `Pane::ALL` (and fix the array length), and to `exists`
   (hardware needed), `title` (`tr!`), `key` (name stored in `c64.toml` profiles), optionally `default_place` and
   `window_size`. The tests in `layout.rs` iterate `Pane::ALL`.
2. `icons.rs`: add the `match` arm in `pane_icon` and the `("name", include_bytes!(..))` entry in
   `SVG_FILES`; create `assets/icons/<name>.svg` (white monochrome, see header of `icons.rs`).
3. Content: a method on `EmuView` in `emu_ui.rs` (`pub fn xxx_section(&self, ui)`, reading
   `self.snap`) or on the app in `app.rs` (needs `self.bps`, `self.watches`...). Add the arm in
   `app/panes.rs::pane_body` (wrap in `scroll(ui, &mut |ui| ...)`).
4. Anything that must be in the snapshot: see recipe 5.
5. Add the pane to `default_profiles` only if it belongs to the "Debugging" profile (this changes
   defaults for everybody; otherwise users open it from the panel menu).
6. French strings: `c64-i18n/locales/fr/emulator.toml` (emu_ui.rs texts) or `ide-core.toml` (app.rs,
   layout.rs titles are in `settings.toml` e.g. "Disassembly"); run `cargo test -p c64-i18n`.

### 2. Add an expression operator or function (conditions and watches)
Machine language (`c64-debug/src/expr.rs`):
1. Operator: add a `Op` variant, its text in `SYMBOLS` (fix the array length; longer symbols first,
   the tokenizer matches the first that is a prefix), a `(text, Op)` entry in the right `Parser` level
   (or a new level between two existing ones, chained through `Parser::level`), and its computation in
   the `eval` `match` (wrapping `u16` math). Update the module doc comment (syntax list).
2. Function / new atom (e.g. `lo(x)`, `hi(x)`, `bit(x,n)`): add a `Node` variant, parse it in
   `Parser::atom` in the `Token::Name` arm BEFORE the register/symbol lookup (copy the `w[` word case),
   evaluate in `eval`. Beware: names `A X Y C Z I D V N P SP PC W` are taken by registers/flags/`w[`.
3. Unit tests in `expr.rs` (`mod tests`). Watches use the same parser (`watch.rs` only adds `,w` / `,n`).
4. Help texts: the tooltip/hint in `app/debug.rs::condition_field` (`ConditionLanguage::Machine`, a `tr!`
   listing the operators) and `watches_section` hint; update the French entries in
   `debug-toolchain.toml` (errors) / `ide-core.toml` (tooltips).
5. BASIC language is separate: `c64-toolchain/src/basic/inspect.rs` (`LEVELS`, `Op`, `Node::value`,
   `Parser::atom`; tokenizer `tokenize`). Add there too only if it makes sense in BASIC (true is -1).
6. If the semantics are non-obvious, note it in the decision record (0029 for machine, 0027 for BASIC;
   new file only for a new decision).

### 3. Memory breakpoints, hit counters, history (decision 0029) / add a breakpoint kind
How it works:
- Core: `Cpu::accesses: Option<AccessLog {pc, list: Vec<Access {addr, value, write}>}>` (serde skip).
  `Cpu::read`/`write` log when it is `Some`; `read_unwatched` (fetches, dummy reads, page-fix reads)
  never logs. `step()` sets `log.pc` and clears the list. No timing change; `None` costs nothing.
- Worker: `memory_breakpoints: Vec<MemoryBreak {start, end, kind: AccessKind, brk: Break<Expr>}>`
  (`Command::SetMemoryBreakpoints`); `arm_access_log()` makes the log `Some` only when there are
  some (also after `load_state`). In the `run_until` closure `memory_hit` checks the log of the
  instruction that just ran FIRST (so it stops just after it), taking the LAST matching access (RMW
  writes the old value then the new one). `Stop::Memory {access, pc, condition}`.
- Every breakpoint is a `Break<C> {condition: Option<C>, from: u32}`; `BreakMap`/`BasicBreakMap`
  map addresses to it. `hit`/`count` increment `hits: HashMap<HitKey, u32>` (key `Code(addr)`,
  `Basic(line addr)`, `Memory(start, end, kind)`) when the condition is true and stop when
  count >= `from`. `Command::ResetHits` (sent after each successful build and by the panel button).
  `Snapshot::hits` is what the panel shows.
- History: `Command::History(bool)` (from `EmuView::set_history(layout.is_open(Pane::History))`),
  `Worker::history: Option<VecDeque<Trace>>`, `HISTORY_LEN` = 1000; `push_trace` only for
  instructions that run (not the one a stop lands on); `trace_next` for Step/StepOver/skip_first.
  `Snapshot::history`; `IdeApp::history_section` disassembles `Trace::bytes`, click -> `location_of`.
- IDE: `Breakpoints` holds `Settings {condition, from}` per line/address and `memory: Vec<MemoryEntry>`
  (`set_memory`, `remove_memory`, `set_memory_condition/from`, `memory_list`, `memory_breaks`);
  `parse_range` reads `$0400-$07E7`, labels, `label+2`. Saved as `[[breakpoint]] address, end, access
  ("read"/"write"/"both"), from`. Memory view: Shift+click extends `selected` with `range_end`, a
  right-click opens the menu -> `EmuAction::MemoryBreak(start, end, Option<AccessKind>)`; watched bytes
  are underlined in red (`watched` argument of `memory_panel`). Panel: `breakpoints_section` +
  `condition_field(ui, &Settings, hits, language) -> (Option<String>, Option<u32>)`.
New breakpoint kind: copy the memory one: a `HitKey` variant, a `Worker` field checked in the
closure (and in `watching`), a `Stop` variant with a `tr!` message, `Breakpoints` storage +
`SavedBreakpoint` fields with `#[serde(default, skip_serializing_if)]`, `sync_breakpoints`, the
panel list. Test: `memory_breakpoints_hit_counts_and_history` in `emulator.rs`.

### 4. Add a stepping command (e.g. step to next RTS, step N instructions, step out of IRQ)
Copy `StepOut` end to end:
1. `emulator.rs`: add a `Command` variant; in `Worker::handle` add it to BOTH `matches!` lists at the top
   that apply to run/step commands (the one that clears `idle`) and implement the arm: either execute
   synchronously (`self.c64.step(); self.stopped(None)`, like `Step`) or arm a goal and
   `start_running(true)`. For a new goal add a field on `Worker`, include it in `watching`, test it in the
   `run_until` closure in `Worker::run`, clear it in `stopped()`, and map it to a `Stop` variant
   (`Stop::Temporary` has no message; `Stop::Returned` shows one).
2. `emu_ui.rs`: add the variant to the `matches!` in `EmuView::send` that sets `debug_requested`
   (otherwise the IDE does not switch to the debug profile).
3. `app.rs`: if it has a BASIC meaning, extend `StepKind` + `step()` + `BasicGoal::is_reached`; else call
   `self.emu.send(..)` directly. Add: a `KeyboardShortcut` const `SC_...`, its handling in
   `handle_shortcuts` (twice: the `keyboard_captured` branch only if it must work while the C64 has the
   keyboard; modifier variants must be consumed BEFORE their plain key), a menu entry in the "Emulator"
   menu (`shortcut_text(ctx.format_shortcut(..))`), a toolbar button in the stepping group in `toolbar`
   (`icons::Icon` + SVG, copy `Icon::StepOut`). Never a button in a panel: each command has one place,
   the toolbar and the menus.
4. French catalog entries for all new tooltips/menu labels (`ide-core.toml`, `emulator.toml`).
5. Test: `cycle_tests.rs` scenario with `wait_stop(&emu, stop_id)` (copy `advanced_debugging_scenario`).
Decision 0029 describes the semantics: update it when they change.

### 5. Show new chip state in a window or panel (copy the SID window)
1. State accessor in the core (`c64-core`, e.g. `sid.voice_view(v)`, `filter_view()` returning a small
   `Clone` view struct): read-only, no side effects, must not change emulation.
2. `emulator.rs`: add a field to `Snapshot` and fill it in `Snapshot::capture` (or in
   `Worker::publish` if it needs worker state, like `disk_name`). Keep it cheap: it is copied at every
   publish (~60/s). If it is expensive, gate it behind a command like `Command::SidScope(bool)` +
   `EmuView::set_sid_scope(layout.is_open(Pane))` (app.rs updates it each frame).
3. New file `c64-ide/src/<chip>_ui.rs` with `pub fn show(ui: &mut Ui, snap: &Snapshot)` (copy `sid_ui.rs`:
   `tr!` for labels, pure helpers tested in `mod tests`); `mod <chip>_ui;` in `main.rs`; a method on `EmuView`
   (`pub fn xxx_panel(&self, ui)`) and a `Pane` (recipe 1; set `floating` default as `Pane::Sid` is in
   `layout.rs` `Profile::new`, and `window_size`).
4. If the chip state must survive in snapshots (`.c64snap`), that is `c64-core/src/snapshot.rs`, not here.
5. Catalog `emulator.toml`; i18n test.

### 6-10. Zones, memory editing, disassembly/symbols, calculator, BASIC checking
Detailed step lists in [reference.md](reference.md): 6 annotate memory with documented zones (data lives in doc packs, decision 0031; code only for `kind_color`, `mem_bank`, tooltips), 7 editable memory targets (copy `PokeTarget::ColorRam`), 8 disassembly/symbols, 9 calculator operations (`Calc::apply`, `keypad`), 10 BASIC checks and watches (`basic/check.rs`, `basic/inspect.rs`, `tests/tests/basic_programs.rs`).


### 11. The 1541 debugger (decision 0033)
- Shown only when drive 8 is a 1541 switched on (`Pane::exists`, decision 0041).
- Panes `DriveCpu`, `DriveDisasm`, `DriveMemory`, drawn by `drive_ui.rs::DrivePanels` (`cpu`, `disasm`,
  `memory`) through `EmuView::drive_*_panel`. They read `Snapshot::drive_debug` (`DriveDebug`: CPU, 64 KB as
  the drive sees them, `stopped`), published only while one of them is open (`Command::DriveDebug`, set each
  frame next to `set_sid_scope`). `Snapshot::drive_stop` (PC of the stop) is always published:
  `follow_execution` opens the 1541 disassembly and jumps to that address's source line.
- A stop never holds the drive: `Drive::set_watch` makes it copy itself (`DriveCapture`) and run on; the
  C64's stop closure sees the copy and stops at the end of its instruction (`Stop::Drive`). The panels show
  the copy; any run or C64 step drops it (`Worker::release_drive`, called by `start_running`).
- Limits: no 1551, no register editing, no watch, memory breakpoint, source-line breakpoint or run to cursor.
- Drive breakpoints: `Breakpoints::drive` (`toggle_drive`, `set_drive_condition/from`, `drive_list`,
  `drive_break_map`, saved with `drive = true`), `Command::SetDriveBreakpoints`, hits under `HitKey::Drive`.
  Machine-language conditions on the drive's registers and memory.
- Steps: `Command::DriveStep(StepKind)` -> `Worker::drive_step`: a `DriveGoal` (`Into {skip}`, `Over(ret)`,
  `Out {sp, returned}`) walks the copies first (no run), then is installed in the watch and the machine runs.
  Menu Emulator ▸ Drive 8, shortcuts `SC_DRIVE_STEP` Ctrl+Shift+F11 and `SC_DRIVE_STEP_OVER` Ctrl+Shift+F9.
- `PokeTarget::DriveRam` -> `Drive::poke_ram` (RAM and its mirrors below $1800 only).
- Test: `cycle_tests::drive_breakpoints_and_steps` (needs the C64 and 1541 ROMs).

## Conventions and pitfalls

- **Symbols are substituted at parse time** (`Expr::parse`): a condition parsed before a rebuild holds stale
  values. That is why `set_debug`/symbol changes call `mark_dirty()` and `sync_breakpoints` re-parses
  (`break_map(self.emu.symbols())`). `Breakpoints::effective()` parses with an EMPTY table: use it only for
  its keys (addresses), never for conditions.
- A symbol in an expression is its ADDRESS; its contents are `[sym]`. Constants never name addresses.
- Invalid or empty condition = always stops (by design, error shown in the list). Do not "fix" it to never stop.
- Lines -> addresses come from the LAST successful build; a line with no code is a hollow dot, a line set
  before any build is pending. For BASIC builds line breakpoints go only to `basic_break_map`, never to `break_map`.
- Breakpoints stop BEFORE the instruction at the address; `skip_first` ignores the one under PC on resume;
  `Step` ignores the C64's breakpoints; `RTS`/`RTI` detection uses `c.peek(pc)` of the NEXT instruction, tracked in
  `last_was_return` across `run_until` slices (a slice ends every ~1 frame; keep that state on `Worker`).
- Step out relies on SP > start SP after RTS/RTI; an IRQ inside the routine pushes then pulls 3 bytes so it
  does not end the step (decision 0029). BASIC step over/out count GOSUB frames (`$8D`) among FOR frames (`$81`).
- Reading memory for the UI is `snap.cpu_view` (banking applied) for disassembly/watches/conditions in the UI;
  the worker uses `C64::peek` (same view). RAM under ROM is only in `snap.ram`.
- `Snapshot` is cloned at every publish: never put large or lazily-computed data in it without gating it
  behind a command (cf. `SidScope`). Remember that every `Command` ends with `publish()` in `handle`.
- `Command::Poke` is silently ignored while running or idle; the UI must check first (`poke_target`) to tell the user.
- Watches use their own `Registers` built by hand in `app/debug.rs::watches_section` (not `emulator::registers`):
  keep both in sync if `Registers` gets a field.
- The CPU panel (`cpu_section`) has no command buttons and no run state (only a JAM warning): run, stop, reset, steps and Load a program live in the toolbar, the Emulator menu and the shortcuts only.
- Zones/tooltips never come from the IDE (decision 0031): do not hard-code addresses names in Rust.
- Condition/watch texts the user types are NOT translated; the messages around them are (`tr!`). Named
  placeholders only, pre-formatted values (`addr = format!("${a:04X}")`); the catalog test scans string literals.
- Catalog files for this domain: `debug-toolchain.toml` (c64-debug errors, BASIC check messages),
  `emulator.toml` (emulator.rs messages, emu_ui.rs, sid_ui.rs, calc.rs), `ide-core.toml` (app.rs: breakpoints,
  watches, menus, toolbar tooltips), `settings.toml` (pane titles in layout.rs), `common.toml` (shared texts such as
  "division by zero"); a key lives in exactly ONE file.
- GUI checks: Xvfb `DISPLAY=:99`, isolated config (also `XDG_CONFIG_HOME`), see skill `testing`. Under Xvfb
  Ctrl+F10 collides with console switching (decision 0029). Settings/`c64.toml` keys: skill `settings-config`
  (`.c64/debug.toml` is `project_dir::DEBUG`). BASIC tokenizer/assembler internals: skill `toolchain`.
- Debug settings are in `.c64/debug.toml` (decision 0006).

## Verify

No build needed to read; to check a change:
- `cargo test -p c64-debug` (expr, symbols, watch, disasm, screen: pure, no config).
- `cargo test -p c64-ide` runs unit tests (breakpoints, memory_edit, calc, sid_ui, layout, emulator thread tests
  such as `memory_is_written_only_when_paused`, `stop_returns_machine_to_idle`) AND `cycle_tests.rs`
  (`breakpoints_and_stepping_through_source`, `symbols_in_disassembly_and_memory_view`,
  `advanced_debugging_scenario`, `breakpoints_and_stepping_through_basic` and `.._basic_3_5` (both `debug_basic`),
  `drive_breakpoints_and_steps`). Those need `c64.toml` at the repo root
  with `[roms]` (kernal, basic, chargen) and `[kickass] jar` (Java); otherwise they print `SKIPPED` and still pass.
  Look: `cargo test -p c64-ide -- --nocapture 2>&1 | grep SKIPPED`. Pattern in them: build a project, `Emulator::start`,
  `emu.send(Command::..)`, `wait_stop(&emu, last_stop_id)`, assert on `snapshot()`.
- `cargo test -p c64-toolchain` (basic check/inspect unit tests) and `cargo test -p c64-tests --test basic_programs`
  (compares checks and variable reading with the real ROM; needs ROMs).
- `cargo test -p c64-i18n` after any `tr!` change; `cargo clippy --workspace --all-targets`; `cargo fmt --all`.
- Visual checks of panels: skill `testing` (Xvfb, `scripts/gui-check.sh`), never on the user's desktop.

## Related decisions (`docs/decisions/`)

- `0029-breakpoints-and-stepping.md`: Breakpoints, stepping and expressions
- `0030-symbols.md`: Symbols in the debugger
- `0031-memory-view.md`: Memory view
- `0032-vic-ii-memory-panel.md`: "VIC-II memory" panel
- `0033-1541-debugger.md`: 1541 debugger
- `0027-basic-programs.md`: BASIC programs
- `0016-control-ports.md`: Control ports: joysticks, mouse, paddles, light pen
- `0014-snapshots-and-rewind.md`: Snapshots and rewind
- `0021-c128.md`: Commodore 128
- `0022-c16-and-plus4.md`: Commodore 16 and Plus/4
- `0024-screen-and-video.md`: Screen, beam position and video
- `0040-split-view-and-session.md`: Split view and session
- `0041-panels-and-layouts.md`: Panels, side bars and layouts
