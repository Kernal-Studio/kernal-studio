# 0011. PAL and NTSC

## Context

Kernal Studio is a tool to write programs. A developer who targets both markets needs to see
what an NTSC player gets: a raster interrupt set on a line above 262 never comes, code timed for
63-cycle lines drifts, a game paced by the frame runs 20 % faster, its music is higher, and a
frame has 13 % fewer cycles.

| | PAL (6569) | NTSC (6567R8) |
|---|---|---|
| CPU clock | 985,248 Hz | 1,022,730 Hz |
| Cycles per line | 63 | 65 |
| Lines per frame | 312 | 263 |
| Frames per second | 50.12 | 59.83 |
| TOD input | 50 Hz | 60 Hz |

The KERNAL ROM is the same: at reset it checks whether raster line $137 exists, writes 1 (PAL)
or 0 (NTSC) at $02A6, and sets the CIA 1 timer for a 60 Hz interrupt on either clock.

## Decision

### One description of the timing

`c64-core/src/timing.rs` holds `VideoStandard` and `Timing` (clock, cycles per line, lines per
frame, visible window, X counter, sprite fetch cycles, TOD frequency). No other place has a
clock constant. The VIC-II reads its timing at run time: 1 to 3 % slower than constants, which
does not justify two compiled versions.

### The NTSC machine

- X counter from $19C, 512 values, $184-$18B on two cycles (62 and 63): 520 pixels per line.
- Sprite p accesses on cycles 59, 61, 63, 65, 2, 4, 6, 8, one later than PAL; sprite DMA checked
  on cycles 56 and 57, MC loaded on cycle 59. Everything else is on the same cycles as PAL.
- Picture: 384 × 247 pixels from line 28 to line 11 of the next frame, VICE's normal borders.
- The TOD, the sample rate of the SID, the clock ratio of the drive and the datasette follow the
  machine. A TAP file is converted from the clock of the standard in its header.
- Only the 6567R8 is emulated.

### Choosing the standard

- **A default** in `c64.toml` (`[emulator] video`, PAL when absent), and **a choice per
  project** in `project.toml` (Project settings ▸ Machine).
- **A switch** (Emulator menu, and the "Video standard" toolbar group, hidden by default) puts
  the emulated machine on the other standard without changing the project, to try a build there.
  The machine restarts, as when changing the computer.
- The status bar always shows the standard of the machine, in the warning color when it is not
  the project's.
- **Build symbols.** The build defines `PAL` or `NTSC` for both assemblers, from the project and
  not from the switch: building for PAL and running on NTSC is exactly the test the switch is
  for.

## Checks

The boot to `READY.`, the trace programs and the pictures of every VIC-II program are identical
to `x64sc -ntsc`. `$02A6`, the 60 Hz interrupt and LOAD from the drive are checked with the real
ROMs.

## Not done

The 6567R56A, PAL-N and PAL-M VIC-IIs; separate NTSC colors.
