# 0017. Running a program

## Decision

### Build and run

A **deterministic** cold start: reset, fast execution up to the `READY.` prompt, direct loading
into RAM without LOAD, then start:

- PRG loaded at the start of BASIC ($0801 on a C64): the end-of-program pointers are updated as
  LOAD would do ($2D, $2F, $31), then `RUN` + RETURN is placed in the keyboard buffer ($0277,
  count at $C6);
- any other address: direct jump to it.

The prompt is recognized when the CPU is in the key-wait loop of the screen editor with an empty
keyboard buffer. The addresses depend on the KERNAL: `machine.rs` holds those of each machine
($E5CD-$E5D4 for the 901227-03 of the C64).

### Load a program…

One menu entry for every format, chosen by the extension:

- **PRG**: loaded and paused.
- **D64, G64**: a window lists the programs (`c64-core/src/image.rs`). With a drive, the C64
  restarts with the disk in it and BASIC gets `LOAD"name",8,1`; the program starts when BASIC is
  back at its prompt. Without the ROM of the drive, the program is extracted from the image: one
  that loads other files stops there, and the window says so. Files whose sectors cannot be
  followed are shown but cannot be chosen.
- **T64**: the chosen program is loaded directly, then the archive goes into the datasette as a
  tape, wound to the next program. Many archives have a wrong counter or end address: all the
  entries are read, and the data present limits their length.
- **TAP**: `LOAD` is typed, PLAY pressed, then `RUN` when BASIC is back at its prompt.
- **CRT**: the cartridge is plugged in, which restarts the machine.

Launches from a disk or a tape run in warp (decision 0013).
