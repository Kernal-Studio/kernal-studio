# 0014. Snapshots and rewind

## Decision

### Format

- **serde** in `c64-core` (`snapshot` module, no I/O): `Serialize`/`Deserialize` on every state
  structure. A field added without a decision does not compile: it is either saved or marked
  `#[serde(skip)]`.
- `KRNLSNAP`, a 2-byte version, then the state in postcard format, about 280 KB. The version
  (`VERSION` in `c64-core/src/snapshot.rs`) is raised with every change of the layout; a file of
  another version is refused with a message, before anything changes.
- **In the snapshot**: the machine and its chips, the drive with its disk, the datasette with
  its tape, the bank and RAM of the cartridge. A restored machine goes on byte for byte, even
  during a transfer.
- **Not in the snapshot**:
  - the ROMs, copyrighted: only their fingerprint is saved, and a warning reports different
    ones;
  - the ROM of a cartridge: it must be plugged in when the snapshot is restored, otherwise a
    warning says so;
  - the keyboard, joysticks, mouse, paddles and light pen, which are the state of the PC;
  - sampling and oscilloscope settings.
- A snapshot of another machine or video standard switches to it, with a message. Without the
  ROMs of that machine it is refused before anything changes.
- Loading keeps the running or paused state.

### Rewind

While the machine runs, the thread keeps a snapshot every 0.2 s of machine time over the last 10
seconds (about 14 MB). Holding **Ctrl+Shift+Backspace** goes back one step after another, so the
picture runs backwards; releasing the keys resumes from there. It works while the C64 has the
keyboard. The history is emptied when the machine restarts, a program is launched or a snapshot
is loaded.

### Ten quick slots

**Shift+F12** saves to the current slot, **F12** goes back to it (these keys are free on the C64
side), **Ctrl+Shift+0…9** chooses it. With a project open the slots are in `.c64/snapshots/` and
survive a restart; otherwise they stay in memory.

### Snapshots of the project

`.c64/snapshots/` holds `slot-N.c64snap` and `<name>.c64snap`, each with a `.png` thumbnail. The
**Snapshots** panel lists, takes, restores, renames and deletes them; the menu keeps the quick
slots, the rewind and the file dialogs. The list reads only the header of the files
(`snapshot::cycles_of`).

### VICE snapshots (`.vsf`)

"Load snapshot…" and "Save snapshot…" also read and write the format of x64sc 3.9.

- Only the C64 is transferred: CPU, RAM and port, both CIAs, SID, VIC-II. A warning names what
  the file holds that is left out (drive, datasette, cartridge). A snapshot of another machine
  than a C64 cannot be saved in that format.
- VICE keeps pipeline states that have no equivalent here: they are rebuilt from the registers.
  The picture is redrawn from the next frame.
- An exported file also holds the minimal modules x64sc requires, with neutral values. VICE
  refuses a snapshot of another VIC-II model than its own.

How states map, found by writing both snapshots at the same instant (`vsf_pairs`, ignored test):

- Clock: VICE's `clk` is our cycle count minus 1; its `raster_cycle` is our cycle in the line
  plus 1, and at 0 it already counts the next line; on the last line it keeps its number there and
  sets `start_of_frame` instead.
- VIC-II: on raster cycles 15-54 VICE has made the g access of the cycle, so VC and VMLI are one
  step ahead; at cycle 57 its RC (and VCBASE at the end of a row) is already updated.
  `cycle_flags` comes from tables written by x64sc.
- Badlines: VICE's `allow_bad_lines` is true from line $30 (with DEN) to line $F7 only, in its own
  count of lines, while our latch of DEN lasts until the end of the frame. Exported as it is, it made
  VICE see badlines in the lower border.
- CIA: a counting timer reads one less in VICE. The pipeline is in the `ciat_state` bits
  (COUNT2/COUNT3/COUNT, LOAD1/LOAD, ONESHOT, OUT). The TOD phase is given as cycles before the
  next tenth.
- SID: the rate counter is one step further along its period; `rate_counter_period` is the
  period minus 1.
- Modules DRIVE8-11 and FSDRIVE are required: they are written with a switched-off drive, byte 2
  being the video standard (1 PAL, 2 NTSC).

## Checks

- A snapshot taken mid-frame then loaded into another machine gives, one second later, the same
  state byte for byte and the same picture.
- A VICE snapshot loaded here, and one of ours loaded into VICE, run on for 300,000 instructions
  in lockstep with VICE, PAL and NTSC, without a difference (`tests/tests/vsf.rs`). The same over
  10,000 instructions for snapshots taken around lines $30 and $F7, in the lower border and at the
  end of the frame.

## Not done

VSF modules of the drive, the datasette and the cartridge; other versions of VICE.
