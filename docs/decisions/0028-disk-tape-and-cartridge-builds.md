# 0028. Disk, tape and cartridge made by the build

## Context

A program is easier to distribute as a disk, a cassette or a cartridge than as a PRG.

## Decision

- **Project settings ▸ Compilation** has three boxes: Disk (D64), Tape (TAP), Cartridge (CRT),
  off by default (`disk`, `tape`, `cartridge` in `build.toml`).
- Each successful build writes the chosen files next to the PRG. They hold that PRG only, under
  the name of the project. The Compiler output lists them with the commands that start the
  program.
- A medium that cannot be made is a **warning**: the program itself is built. Build and run
  always runs the PRG directly.

| Medium | Machines | Format |
|---|---|---|
| Disk | all | 35 tracks, one file, interleave 10, from the tracks around the directory |
| Tape | all | KERNAL format, no turbo loader; TAP version 2 for the C16 and Plus/4 |
| Cartridge | C64 | Magic Desk (CRT type 19), up to 8 banks of 8K for a whole PRG |

### Cartridge

- **Always Magic Desk**, even for a small program: a plain 8K or 16K cartridge cannot be
  switched off and hides the RAM at $8000. Magic Desk leaves the bus, so the program finds the
  memory as after a LOAD.
- The loader (`cartridge_loader.asm`, built by KernalKompiler) does the reset of the KERNAL and
  of BASIC, copies the program from the cassette buffer, takes the cartridge away, then does as
  `RUN` for a program at $0801, or calls its load address.
- It writes under the I/O area, so a program may cover $D000-$DFFF.
- A program loaded below $0400, where the loader works, is refused.

### Limits of the KERNAL

LOAD keeps the I/O area mapped: a C64 program that covers $D000-$DFFF does not load from a disk
or a tape. The files are made, with a warning.

## Checks

`tests/tests/packages.rs` runs the media through the real ROMs, with programs up to $FFFF from
the cartridge. They also start in VICE (`x64sc`, `xplus4`), and `c1541` and `cartconv` read
them; `write_media_for_vice` makes them again. Not tried on real hardware.
