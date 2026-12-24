# 0022. Commodore 16 and Plus/4

## Context

The C16, C116 and Plus/4 share one design, which shares almost nothing with the C64 apart from
the processor core: a 7501/8501, and the TED 7360/8360 for video, sound, timers and keyboard.
The facts below were measured on VICE 3.9 `xplus4` (PAL Plus/4), whose source was not read, and
in the ROMs.

## Decision

### The machine

- `Machine::C16` and `Machine::Plus4` (`c16`, `plus4` in `project.toml`). As for the C128, the
  type stays `C64`: `Memory::ted: Option<Box<TedPart>>` (`memory/ted_bus.rs`) takes over the
  bus. The RAM, keyboard and CPU are reused; the C64 chips are not ticked.
- **Memory**: ROM at $8000-$FFFF after a write to $FF3E, RAM after $FF3F. $FDD0-$FDDF choose the
  banks by address bits (bank 0 BASIC and KERNAL, bank 1 the 3-plus-1 programs on the Plus/4).
  $FC00-$FCFF and $FF40-$FFFF are always the KERNAL, $FD00-$FF3F always I/O. Writes always reach
  the RAM.
- **C16**: 16 KB by default, or 32 or 64 (`ram` in `project.toml`); smaller sizes are seen
  several times.
- **Port of the 7501**: bits 0-2 DATA, CLK and ATN out, through inverters; bit 3 the tape motor;
  bit 4 the tape; bits 6-7 CLK and DATA in. The key sense of the datasette is bit 2 of $FD10.
  Reset: $00 = $0F, $01 = $08.
- **ROMs**: `plus4_kernal` and `plus4_basic` are needed; `plus4_kernal_ntsc` and the two
  3-plus-1 ROMs are optional.
- **6551 ACIA** of the Plus/4 (`acia.rs`, $FD00-$FD0F) with nothing connected: DSR and DCD high,
  CTS high stops the transmitter, nothing is received.

### Clock

Time counts cycles of the **double clock**: 1,773,447 Hz PAL, 1,789,772 Hz NTSC, 114 per line. A
CPU access takes one cycle, or two at single clock.

- `xplus4` numbers its lines from another place: TED line = VICE line − 55. $FF1E = (2 × cycle −
  32) mod 228.
- Single clock for an access that starts on cycles 91-99 of every line (refresh), and on cycles
  3-99 of lines 0-204 when the display is on.
- Two DMA lines per character row: L with L & 7 = YSCROLL and L < 203, then L + 1. An access
  that would start on cycles 3-88 waits until cycle 89.
- The timers count every other cycle. A low-byte write stops one, a high-byte write starts it;
  timer 1 restarts from its latch.

With this model, 99.99 % of the boot instructions take the same time as in `xplus4`. The others
(instructions starting on cycles 112-113 before a display line, a JSR on cycle 1 or 2 of a
second DMA line) follow no rule a TED could see: they look like the way `xplus4` counts the
clock per instruction, which is not copied. `vice_trace --catch-up` lets a comparison go on past
them.

### Display

Drawn **line by line** into 384 × 288 pixels (PAL) of TED colors 0-127 (luminance × 16 + hue).

- Multicolor bitmap: pairs 01 take the color of the set pixels of hires, pairs 10 the other one.
- No reversed character and no cursor in multicolor mode; no cursor in extended color mode.
- Flashing: a 4-bit frame counter ($FF1F bits 6-3) drives a flip-flop that changes one frame
  after each wrap.
- Palette: a YUV model fitted on `xplus4`, every color within 1.

### Sound

- Each voice counts from its register up to $3FF once every 8 double-clock cycles:
  `clock / (16 × (1023 − f))` Hz.
- The noise is an 8-bit shift register clocked at each reload of voice 2, its new bit the parity
  of the bits 2, 5, 6 and 8 steps before.
- One level per volume (0 to 8) for one voice high and another for both, not twice the first.
- **D/A mode differs from `xplus4` on purpose**: ours holds the enabled voices high so that the
  volume alone sets the output, as players of digitized sound use it; `xplus4` is almost silent.

### Drives and tape

The 1541 works on the serial bus. The KERNAL is ready long before the drive has finished its
self-test, so running a program from a disk waits for it (`DRIVE_STARTED`). The 1551 is in
decision 0023, the tape in decision 0019.

### Development tools

- **BASIC 3.5** at $1001: one-byte tokens from $CC to $FD, `FOR`, `GOSUB` and `DO` frames on a
  stack from $07B0 down to the address in $7C/$7D. See decision 0027.
- **Build symbols** for both assemblers: `C64`, `C128`, `C16` or `PLUS4`, and `TED` for the C16
  and Plus/4.
- **TED panel**: video mode, addresses, cursor, clock, colors with swatches, beam, interrupts,
  timers and voices, read without side effects. The port panel shows the lines of the 7501 and
  where the ROMs are. Panels are named after the machine.
- **No zones in the memory view**: the memory maps of the packs are those of the C64 (decision
  0048).

## Checks

`tests/tests/ted.rs` and `basic_35.rs`: boot, keyboard, LOAD and SAVE with the drives and the
tape, seven display programs identical to `xplus4` pixel for pixel, timers, sound within 0.1 %
in pitch and 1.8 dB in level, every keyword tokenized like the ROM. The ACIA reads are identical
over 1.1 million instructions.

## Not done

- Registers of the TED written in the middle of a line.
- The NTSC TED was not compared with `xplus4`; nor was the C16's open bus at $FD00.
- A real serial line, the Commodore 232, the V364 and other prototypes.
