---
name: improve-emulation
description: Run a program (.prg game, demo or test program) in both VICE and the built-in emulator of Kernal Studio, compare them (instructions, timing, RAM, pictures, sound), find the cause of the first difference and fix it in c64-core. Covers the tools vice_trace, vice_frames, vice_audio and vice_captures (x64sc, and xplus4 with --plus4 / --c16). Use when asked to test a PRG, check or improve compatibility or accuracy of the emulator, or when a program looks, sounds or behaves wrong in the IDE but not in VICE - in French "ce jeu ne marche pas dans l'émulateur", "compare avec VICE", "l'image est différente de VICE", "améliore la fidélité", "le son n'est pas bon".
---

# Improving the emulator by comparing it with VICE

Both machines start from the same RAM and registers, so on the same program they must stay
identical, cycle for cycle. The first difference is the fault, or just after it: what follows
is only its consequences. Always work on the first one.

## Before starting

- `c64.toml` at the root needs the ROMs, `[tests] vice` (x64sc) and `[kickass] jar`.
  `[tests] vice_references` must be the folder that holds the `.png` files themselves.
- A test that lacks something prints `SKIPPED` and still counts as `ok`. Look for it:
  `cargo test -p c64-tests --test vic_modes -- --nocapture 2>&1 | grep SKIPPED`
- `vice_trace`, `vice_frames` and `vice_audio` take the path of a `.prg`; `vice_trace` and `vice_audio` also the name of a test program
  (KickAss builds it), `vice_frames` that of a `TED_PROGRAMS` one.
- `vice_trace` and `vice_frames` open no window. `vice_captures` does: run it under Xvfb
  (`DISPLAY=:99`), never on the user's desktop.
- The user's programs are copyrighted: read them where they are, never copy them, or pictures
  of them, into the repository.

## 1. Compare the pictures

```bash
cargo run -p c64-tests --bin vice_frames -- <file.prg> -n 1500 --save 150
```

Full speed, about 30 frames per second. Each frame, both machines are stopped below the
display; registers, beam position, RAM and pixels are compared. `--every 5` compares pictures
and RAM less often, and is faster. It stops at the first difference and writes `vice.png`,
`ours.png` and `diff.png` to `target/vice-frames/`.

**Look at the saved pictures** (`frame-*.png`), even when everything is identical: a program
that waits for a button proves nothing about the rest of it. Say what was really reached.

## 2. Compare the instructions

```bash
cargo run -p c64-tests --bin vice_trace -- <file.prg> -n 3000000 --context 20
```

After each instruction: registers, $00/$01 and elapsed time; the RAM at the end. About 20,000
instructions per second, so ten times slower than a C64: use it to pin down a difference that
`vice_frames` found in the registers or the RAM, or on the first seconds of a program. It does
not see the picture. `boot` instead of a file compares the start of the machine. `--keep-going` goes on past
differences (VICE's registers are copied into ours) and counts them; `--traces` writes both to `target/traces/`.

## 3. Find the cause

| What differs first | Where to look |
|---|---|
| time only | stolen cycles: badlines, sprite DMA (`vic.rs`), or the length of an instruction |
| A, X, Y after a read of $D0xx, $DCxx, $DDxx, $D4xx | `vic.rs`, `cia.rs`, `sid.rs` |
| PC, entering an interrupt | raster or CIA interrupt, one cycle early or late |
| P or a result | `cpu.rs`, undocumented opcodes included |
| pixels only | `vic.rs`: the moment a register takes effect, sprites, borders |

No known open fault on the VIC-II test programs (decisions 0008, `docs/fidelity/vic.md`).
Registers written mid-line are swept by
`mode_switch`, `xscroll_switch` and `reg_switch`: run them with `--ntsc` and `--new-vic`
(and both) after any VIC-II change; `scroll` guards the left edge under the vertical border.

Shell note: the user's shell is zsh, where `set -- $var` does not split words; loop over
the arguments one by one instead of packing flags into one variable.

- Column `x` of the picture is drawn on cycle `(103 + x) / 8` of the line (0 to 62, our
  numbering; add 1 for Bauer's). Compare it with the cycle of the write that causes it.
- VICE's cycle number is ours + 1.
- Find the code that runs there: the trace gives the PC, the IDE disassembles it.
- **Not a fault of ours**: memory the program never initialized and the phase of the 50 Hz mains
  (TOD clock) are arbitrary. `vice_captures` does not share its RAM with us; the two other
  tools do.

State the cause as a rule of the chip and check it in public documentation (Christian Bauer's
VIC-II article, the 6526 and 6581 data sheets, the Programmer's Reference Guide). VICE tells
what happens, not why. **Do not copy or translate VICE's source**: it is GPL, this project is
MIT. Never add a special case for one program.

## 4. Reproduce it in a small program, then fix

1. Write a program in `tests/fixtures/asm/<chip>/` that shows the fault alone. For the VIC-II,
   `timeline.asm` places a write on a given cycle of a given line: sweep the cycles around the
   fault, do not test only the one the game uses. Pseudo-random writes (`badline_fuzz.asm`,
   `sprite_fuzz.asm`) find the cases nobody thought of.
2. Fill all the memory the chips read: see `FillMatrix`.
3. Register it: `VIC_PROGRAMS` in `tests/src/lib.rs` and `vic_tests!` in
   `tests/tests/vic_modes.rs` (picture), or `TRACE_PROGRAMS` (trace only). Then
   `DISPLAY=:99 cargo run -p c64-tests --bin vice_captures <name>`.
4. **Check that it fails before the fix.** A test that already passed proves nothing.
5. Fix `c64-core`, and add a unit test there: it is the only one that runs in the CI, which has
   neither ROMs nor VICE.
6. If the saved state changes, increase `VERSION` in `snapshot.rs` and keep reading the old one.

## 5. Check everything

- The original program again, further than the fault: there is often another one behind.
- `cargo test --workspace`, `cargo clippy --workspace --all-targets`, `cargo fmt --all`.
- A decision record if a rule of the chip was found, like `docs/decisions/0008-*.md`.
- Tell the user: what was fixed, up to which frame the program is identical, what it showed,
  and that the new captures have to be added to the `test-resources` repository.

## TED machines (C16, Plus/4; decision 0022)

- `vice_trace boot --plus4 -n 700000 --catch-up`: xplus4 times a few instructions near a line
  start in its own way (no TED rule explains it). `--catch-up` lets the comparison go on (ours
  waits, or the TED beam moves back) and counts them; a real fault shows as a register difference.
- `vice_frames <ted_program|file.prg|boot> --plus4 -n 150 --skip 9`: pictures read on TED line 1;
  registers are only reported; `--skip` leaves out the frames drawn while the program fills memory.
- Test programs: `tests/fixtures/asm/ted/` (`common.asm`: BASIC line `10 SYS4112`, TED register
  labels), `TED_PROGRAMS`, captures with `vice_captures` (xplus4), `tests/tests/ted.rs`.
  `TED_TRACE_PROGRAMS` (`ted_timers`, `ted_sound`, `ted_acia`) are built by name for `vice_trace` and
  `vice_audio`. `vice_audio ted_sound --plus4` (or `--c16`) compares the TED sound with
  xplus4's WAV. `vice_captures ted_tape_save` records a KERNAL SAVE in xplus4 through its
  remote monitor (`tapectrl 4` presses RECORD; xplus4 writes full waves in TAP v2).
  `boot_ted_with_drive(machine)` gives a TED machine with the 1541; send disk commands only
  after the drive's start-up (about one million drive cycles).

## Limits

- **No input yet**: nobody presses keys or moves the joystick. A game stays on its first screen
  that waits for a button.
- One file only: the tools start VICE without a drive. A program that loads its next part stops there. Drive, tape and cartridge
  behaviour is checked by the tests of `tests/tests/{drive,datasette,cartridge}.rs` (skill `peripherals`).
- No C128 option: only `Session::start_c128` in tests (x128).
- The sound: `vice_audio <prg> [-s seconds] [--sid 6581|8580] [--window ms]` records the
  program in VICE (real time, `-limitcycles`, WAV) and in ours, aligns them, prints level and
  pitch per window and writes both WAVs to `target/vice-audio/` (spectra, filter fits:
  decision 0010, test programs `sid/sid_tones.asm`, `sid_filter.asm`, `sid_saturation.asm`).
- SID model: `--sid 6581|8580` on `vice_trace` and `vice_frames` (VICE `-sidmodel`;
  `Session::start_machine(vice, standard, new_vic, sid)` in tests). To measure a chip value
  the CPU cannot sweep (decision 0010): write a program that sets the state, freezes it
  (e.g. frequency 0) and reads the register, run it with `vice_frames ... --dump START LEN`,
  and turn the dump into data with a script next to the program (`sid/make_waves.py`).
- PAL (6569) or, with `--ntsc` on `vice_trace` and `vice_frames`, NTSC (6567R8, VICE
  `-model ntsc`; `Session::start_with`). The test programs are timed for PAL lines: on
  NTSC their writes land on other cycles, which finds cases PAL never reaches.
- `--new-vic` on `vice_frames` (and `Session::start_model(vice, standard, true)` in tests)
  runs the later VIC-II generation on both sides (VICE `-VICIImodel 8565`/`8562`, ours
  `C64::set_vic_model(VicModel::New)`), for the grey dots and the light pen.
  `--dump START LENGTH` (hex start) runs the frames without comparing and prints VICE's RAM:
  handy to read the results a test program stores (`lightpen.asm` writes at $C000).
