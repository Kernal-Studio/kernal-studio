# 0012. Fidelity measured against VICE

## Context

The emulator must behave like the real machine. VICE serves as the reference: its results are
compared with ours, its code is never read nor copied. Each module declares its level in
`docs/fidelity/`.

## Decision

### Tools (`tests/src/bin/`)

| Tool | Compares |
|---|---|
| `vice_trace` | instruction by instruction: PC, registers, port, elapsed time, then the whole RAM |
| `vice_frames` | the pictures, registers and RAM frame by frame, at full speed |
| `vice_audio` | the sound: level and pitch per window, from VICE's WAV |
| `vice_captures` | makes the reference pictures used by the tests |

All take the machine, the video standard, the VIC-II generation and the SID model as options.
The method to find and fix a difference is in the `improve-emulation` skill.

### How the trace works

- VICE runs **without a window** (`-console`), with the ROMs of `c64.toml` and its **binary
  monitor** on a free TCP port. The client (`tests/src/vice_monitor.rs`) follows the protocol in
  the VICE manual. It runs without a drive (`-drive8type 0`): a 1541 holds DATA low at startup.
- **Synchronisation**: hardware reset of VICE and stop at $FCE2; our machine receives VICE's RAM
  and registers. In program mode, both machines run to `READY.`, then the program is copied on
  both sides and the PC set to its entry point.
- VICE gives no cycle counter: the time elapsed is measured by the beam position, modulo one
  frame. It does not report bus accesses one by one: their duration is checked through that
  time, their effect through the RAM and the registers.
- An interrupt is a separate step for us, whereas VICE chains it with the preceding instruction;
  if only one side has just entered a handler, the other takes one more step.
- VICE's SID only runs with sound enabled to a real device: it plays into a throwaway WAV file.
- VICE shows the value read at $01, not the register.

### Reference captures

Made by `vice_captures`, or by hand for the start screen:

```
x64sc -default -model c64 -pal +sound -VICIIfilter 0 -VICIIborders 0 \
  -kernal <kernal> -basic <basic> -chargen <chargen> \
  -limitcycles 4000000 -exitscreenshot vice-boot.png
```

### Test files

The Dormann test, the VICE captures and VICE's own test programs have licences of their own.
They live in a separate repository, <https://github.com/Kernal-Studio/test-resources>, and are
never part of this one.

- Settings ▸ Tools ▸ VICE and tests downloads them into the configuration folder and sets their
  paths in `c64.toml` when the download ends.
- The IDE contains the commit and the `SHA256SUMS` of that repository
  (`c64-ide/src/assets/test-resources.sha256`), so an installed version never receives something
  untested. Every file is received in memory and checked before the first write.
- To update them: push to `test-resources`, change `COMMIT` in `c64-ide/src/test_resources.rs`,
  copy its `SHA256SUMS`, then run `cargo test -p c64-ide -- --ignored real_download`.
- `ureq` (blocking, rustls) in a thread: the IDE needs no async runtime for a few files.

A test whose files or ROMs are missing prints `SKIPPED` and passes.

## Result

The boot is identical over 4 million instructions, final RAM included, and so are the VIC-II,
CIA and SID test programs. The known differences are listed in `docs/fidelity/`.
