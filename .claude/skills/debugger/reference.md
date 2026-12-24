# Debugger skill: extra recipes (6-10)

Companion of SKILL.md (same domain, same conventions).

## 6. Annotate memory with documented zones / known addresses
Zones are DATA, not code (decision 0031): add/correct them in the documentation pack's `memory.toml`
(`[[region]] start,end,name,kind,link,bank` and `[[location]] addr,bank,name,summary,bits,values`), see
`c64-docs/src/memory.rs` (`MemoryMap`, `Region`, `Location`, `Bank`) and the `convert-documentation` skill.
In this repo only change code when you need:
- a new zone kind colour: add an arm in `memory_zones.rs::kind_color` (unknown kinds get grey);
- a different tooltip layout: `RowZones::tooltip`, `location_tooltip`, `zone_header`, `bit_field`;
- a new bank rule: `EmuView::mem_bank` (CPU view region -> `Bank`) and `c64_docs::memory::Bank::at`;
- the index building: `MemoryIndex::new` (smallest range wins; equal size = first entry).
The "Zones" checkbox is stored in `c64.toml` `[ide] memory_zones` (`config::read_memory_zones` /
`write_memory_zones`, default on, disabled when the packs have no memory map and on a C16/Plus4). Texts in `emulator.toml`.

## 7. Edit memory / new editable target
Copy `PokeTarget::ColorRam`: add the variant to `PokeTarget`, handle it in `Worker::handle` `Command::Poke`
(only when `!running && !idle`; writes bypass the bus, no cycle, no I/O side effect), decide in
`EmuView::poke_target` when a view/bank maps to it (error `String` with a `tr!` message otherwise). Keyboard
logic stays in `memory_edit.rs` (pure, tested). I/O registers need a real bus write path (decision 0031).

## 8. Change the disassembly or symbols
- Operand display / new addressing info: `disasm.rs` (`Instruction`, `Target`, `text_with`); keep the table
  `opcode_info` in sync with `c64-core/src/cpu` (illegal opcodes are marked, mnemonic printed with `*`).
- `EmuView::disasm_section` draws 12 lines from the PC with the breakpoint dot and the label lines
  (`labels_at`); the disassembly reads `snap.cpu_view` (what the CPU sees).
- Symbols come from the last successful build only: `app.rs` build-done handler calls
  `emu.set_symbols(symbol_table(&done.symbols))` then `bps.set_debug(done.debug)`; cleared on project
  open/close. `SymbolTable` stays independent of KickAss (triples).

## 9. Calculator (programmer's calculator)
Add an operation: `BinOp`/`UnOp` variant + `symbol()`, compute in `Calc::apply`/`Calc::unary` (wrap through
`Calc::wrap`, set `carry`/`overflow`), a key in `keypad` (`K::B/K::U`, with a `tr!` tooltip) and the keyboard
mapping in `CalcWindow::keyboard`; tests in `calc.rs` (`mod tests`, `typed()` helper). Opening: menu "Tools"
button + `SC_CALC` (F6) in `app.rs`; `CalcWindow::show(ctx, keyboard_free)` is called once per frame.

## 10. BASIC checking / debugging
- New ROM error to detect: `basic/check.rs` `Parser` (`dialect`, `statement_extended` for 3.5/7.0; follow the ROM routine; when in doubt ACCEPT: false
  errors block the launch); report with `self.program.report(Severity, place, tr!(..))`; messages go in
  `debug-toolchain.toml`. Add a case to `tests/tests/basic_programs.rs` (`checked_like_the_rom`, and the
  random-line test that compares with the real ROM).
- New variable kind or function in watches/conditions: `basic/inspect.rs` (`Node`, `Parser::atom`, `Node::value`);
  test `variables_read_like_the_rom` in `tests/tests/basic_programs.rs`.
- Stepping semantics: `emulator.rs` `BasicStatement`, `BasicGoal::is_reached`, `gosub_depth`. A statement after
  `THEN` does not pass through `Machine::rom().basic_statement` (`$A7E1` on a C64; belongs to its IF's step).
