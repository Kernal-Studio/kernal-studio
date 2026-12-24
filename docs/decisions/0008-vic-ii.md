# 0008. Cycle-exact VIC-II

## Context

The emulation must show every mode, sprites, and register changes in the middle of a line, with
pictures identical to VICE's. The base is Christian Bauer's documentation; what it does not say
was measured in VICE 3.9 (x64sc), never read in its source. Cycle numbers below are Bauer's.

## Decision

### One cycle, 8 pixels

`Vic::tick` performs, at each cycle, the memory accesses of the VIC (c, g, p, s) at the
documented cycles, then produces 8 pixels with the current registers. `Memory::tick` hands it a
view of the memory (`VicMemory`: RAM, CHARGEN, color RAM, bank).

- **X coordinate.** All rendering is based on the X coordinate of the VIC, the sprite one:
  border comparisons, sprite start, loading of the graphics shift register.
- **Pixel output delay.** A write to a color register at cycle n is visible from the X position
  of cycle n + 1, minus 11 (`PIXEL_LAG`).
- **Picture**: 384 × 272 pixels in PAL (lines 16 to 287), like the normal borders of VICE. NTSC
  is in decision 0011.
- **Sprites.** The data read by the s accesses go into the slot of the line they display:
  sprites 0 to 2 are read at the end of the line, for the next one; sprites 3 to 7 at the start.
  MC, MCBASE, the vertical expansion flip-flop and the DMA follow the documentation. MCBASE
  copies MC on cycle 16, so that clearing the expansion on cycle 15 mixes both values ("sprite
  crunch"). The expansion flip-flop toggles on cycle 56, after the start of the DMA.
- **Phase at power-on.** The VIC starts two cycles before the end of the last line, so that the
  first instruction falls on the same cycle as in VICE. The raster interrupt comes at cycle 1 of
  every line.

### Bus

- **Cycle stealing.** A CPU read waits as long as BA is low (badline: cycles 12 to 54; sprite:
  three cycles before its p access); a write only when the VIC has the bus (AEC). The VIC takes
  the bus three cycles after BA goes low, whenever that is. With a late badline, the CPU can
  still write during these three cycles, and the first three c accesses read $FF in the video
  matrix and, as color, the low bits of what the CPU has on the bus: the "FLI bug".
  `Vic::ba_low` counts the cycles.
- **g access before the badline.** The g access is in phi1: a badline that starts on the same
  cycle only changes the next one.
- **Byte left on the bus.** On every cycle the VIC records the byte of its phi1 access
  (`Vic::bus_value`): pointers and sprite data on cycles 1 to 10 and 58 to 63, refresh at $3F00
  + REF on 11 to 15, graphics on 16 to 55 ($3FFF, or $39FF in ECM, in the idle state), idle
  access on 56 and 57. The CPU reads that byte in the high nibble of the color RAM and in
  $DE00-$DFFF without a cartridge; the RAM under $00/$01 receives it when the port is written.

### Registers written in the middle of a line

Pixels are counted on the cycle after the write; pixel 0 is the first one where a color register
written on the same cycle shows.

1. **Mode bits, first generation.** ECM or BMM going to 1 is seen by the color decoder from
   pixel 3, going to 0 from pixel 5; on pixels 3 and 4 the decoder sees the old and new bits
   ORed. MCM is seen from pixel 3 both ways. The address of the g access takes BMM going to 0
   one cycle late.
2. **Mode bits, later generation.** ECM and BMM reach the decoder from pixel 7, set or cleared,
   with no mixed pixels; the g access takes both one cycle late. MCM is the same on both
   generations.
3. **Pixel latch.** Behind the shift register, a latch holds what the decoder reads: in hires
   the bit of the pixel, in multicolor a pair of bits, taken when a flip-flop is set. The
   flip-flop is set by each load of the shift register, toggles on each pixel while MCM is set,
   and stays clear while MCM is not. The latch sees MCM from pixel 6, and BMM as the decoder
   does. Multicolor text with a color below 8 is a hires character: its latch holds each bit as
   a doubled pair, so a switch to multicolor in the middle of it shows pairs.
4. **XSCROLL** is seen by the shift register from pixel 7, except for the byte of the last g
   access of the line (cycle 55): written on that cycle, it is loaded with the old XSCROLL
   (`Vic::last_xscroll`).
5. **Left of the first character**, with XSCROLL above 0, the pixels show the colors of the last
   byte loaded, with no graphics.
6. **Under the vertical border** the shift register loads nothing, except on the line where the
   border opens, before the left comparison (X $18 with 40 columns, $1F with 38): there the byte
   of the first g access is loaded (`Vic::border_opens_at`, `load_shifter`).
7. **"Cycle 63"** of the vertical border comparison is the last cycle of the line: 65 on the
   6567R8.
8. **A sprite disabled between its two DMA checks**, on the line of its Y, keeps its DMA (the
   CPU loses the same cycles) but is not shown until the DMA ends (`Sprite::hidden`).
9. **$D01B** (sprite priority) takes effect from pixel 3.

### Two generations

Emulator ▸ VIC-II chooses the **old** generation (6569 PAL, 6567R8 NTSC, the default) or the
**new** one (8565 PAL, 8562 NTSC). It is a preference of the person,
`[emulator] vic_model = "old" | "new"` in `c64.toml`, applied at once. A snapshot brings its own
generation.

**Grey dots** of the new generation: writing a color register $D020-$D02E, even with the same
value, turns into light grey the last pixel drawn with that register before the write.

### Light pen

The LP input is wired to CIA 1 PB4, also the fire line of joystick port 1 and a line of the
keyboard. The emulation reads it **at the pin** (`Vic::set_light_pen_line`), so a program that
drives PB4 low through the CIA triggers the light pen, as on a real C64.

- On a falling edge of LP, the VIC latches the beam position **of the next cycle**: $D013 = X /
  2, $D014 = its line. The later generation latches one less in $D013.
- Only the first edge of a frame is taken; it sets ILP ($D019 bit 3).
- The latch is re-armed at line 0. If LP is still low there, it latches at once with line 0 and
  the X of the frame start ($D1 PAL, $D5 NTSC).

The pen itself, driven by the PC mouse, is a device of decision 0016.

## Checks

- Programs of `tests/fixtures/asm/vic/`, compared with VICE pixel for pixel (`vic_modes`,
  `vice_frames`) and instruction by instruction (`vice_traces`): every mode, scrolling, sprites,
  splits, cycle-exact bars, FLD, FLI, VSP, line crunch, sprite crunch, open borders, registers
  written on pseudo-random cycles (`badline_fuzz`, `sprite_fuzz`, `mode_switch`,
  `xscroll_switch`, `reg_switch`), `lightpen`, `grey_dots`. All are identical on PAL, NTSC and
  both generations.
- Those programs synchronize themselves on the start of a line, which makes the picture
  independent of when they start. `timeline.asm` places each write on a given cycle of a given
  line.
- The KERNAL's start screen is identical to VICE's capture (`boot_screen_matches_vice`).
- Palettes differ between emulators: comparisons map each color index to one RGB color of the
  capture.

## Not done

- Corruption of the DRAM by a VSP on some machines (VICE does not do it by default either).
- The old NTSC 6567R56A (64 cycles × 262 lines), PAL-N and PAL-M.
- Brightness and delay of a real light pen.
