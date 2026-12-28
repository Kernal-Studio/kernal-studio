# Architecture

Kernal Studio is a desktop application that edits, builds, runs and debugs programs for the
Commodore 64, 128, 16 and Plus/4. Its emulator must be faithful enough for a program tested in it
to behave the same on the real machine, and its use must stay simple for someone new to 6502
assembly.

## Workspace

| Folder | Content |
|--------|---------|
| `c64-core/` | The machines: CPU, memory, VIC-II, CIA, SID, TED, VDC, drives, datasette, cartridges, snapshots |
| `c64-debug/` | Disassembler, symbols, expressions, watches |
| `c64-toolchain/` | KernalKompiler, Kick Assembler, 64tass and ACME as subprocesses, BASIC tokenizer and checker, disk, tape and cartridge packaging, differences between systems |
| `c64-docs/` | Documentation packs (`.ksdoc`): format, search, and the `ksdoc` tool |
| `c64-i18n/` | Translations of the interface |
| `c64-ide/` | The application (egui + eframe): editor, panels, asset editors, emulator thread |
| `tests/` | Integration tests, fixtures, and the tools that compare with VICE |
| `packaging/` | Linux, Windows and macOS packages |
| `docs/decisions/` | [Design decisions](decisions/README.md), one record per subject |
| `docs/fidelity/` | Fidelity of each module |

Only `c64-ide` depends on the graphical interface.

## Rules

- `c64-core` does no input or output of its own and has no graphical dependency: it is given the
  content of the files and exposes a state.
- The CPU reaches the memory and the chips through the `Bus` trait, so that it is testable alone.
- The emulator runs in its own thread, with a deterministic clock. The interface sends it commands
  and reads a copy of its state; it never touches the machine.
- No file path is written in the code: paths come from `c64.toml`, the project or the command line.
- No code comes from VICE or another emulator. Behaviour comes from the documentation of the chips
  and from measurements; VICE is run as a reference to compare with.
- ROMs, the Kick Assembler JAR and copyrighted manuals are never in the repository.

## Fidelity

Each module states its level in `docs/fidelity/`:

1. **Functional**: programs run, with no guarantee on timing.
2. **Approximately cycle-exact**: usual visual and sound effects are right.
3. **Cycle-exact**, checked by comparing traces with VICE.

The aim is level 3 wherever a program can tell the difference. A change of level is written in the
page of the module, in the same change. How the comparison works is in
[decision 0012](decisions/0012-comparison-with-vice.md).
