# 0019. Datasette

## Decision

- **A real datasette, not a LOAD trap.** `c64-core/src/tape.rs` plays a list of pulses. The tape
  moves when PLAY is down and the computer drives the motor (port $01 bit 5). Each pulse ends
  with a falling edge on the FLAG pin of CIA 1. The key sense is port $01 bit 4. KERNAL routines
  and turbo loaders then read the tape as on the real machine. It needs no ROM and ticks with
  the other chips, cycle by cycle.
- **Motor delay**: the tape starts and stops 32,000 cycles after the port changes; the pulse cut
  by a stop is not resumed. Identical to VICE (`tape/tape_motor.asm`).
- **Fast forward and rewind** move the tape 20 times faster than playing, without pulses: an
  estimate, not compared with VICE.
- **Recording**: with RECORD and PLAY down, the periods between rising edges of the write signal
  (port $01 bit 3) replace the rest of the tape from the current position. The tape is marked
  modified and only kept by "Save the tape as…".
- **TAP** versions 0, 1 and 2. A version 0 overflow byte is a pause of 20,000 cycles. The
  declared length, often wrong, never goes beyond the data present.
- **T64 archives become tapes**: their programs are encoded as the KERNAL SAVE writes them
  (leader, countdown, bytes with a marker and a parity bit, checksum, each block twice).

### C16 and Plus/4

The KERNAL times half-waves between two falling edges of port bit 4, so each pulse toggles the
read line. A tape written there is a TAP version 2 (`C16-TAPE-RAW`), one value per half-wave as
the published format says. The recording keeps the first half-wave, and the line is high after
the first half-wave of the tape (`Datasette::half_wave_level`), as in VICE. VICE `xplus4` loads
our tapes, but records one value per full wave into its own files: those do not load.

## Checks

`tests/tests/datasette.rs` saves and loads with the KERNAL. The waves of a Plus/4 SAVE equal
those recorded by `xplus4` within two units.

## Not done

Speed variations of the tape, the tape counter of the real device (the interface shows minutes
and seconds), recording over the middle of a tape without losing the rest.
