# Fidelity: VIC-II

**Current level: 3** (cycle-exact), based on Christian Bauer's documentation, and checked by
pixel-by-pixel comparison with VICE 3.9 (x64sc).

| Item | State |
|---|---|
| PAL raster counter (63 cycles × 312 lines), $D011 bit 7, $D012 | ✔ |
| NTSC 6567R8: 65 cycles × 263 lines, X counter with $184-$18B repeated, sprite fetch and DMA cycles one later, 384 × 247 image from line 28 | ✔ compared with VICE (`vice_traces` NTSC tests, `vice_frames --ntsc`: every VIC-II program identical; decisions 0011, 0008) |
| Raster compare, raster IRQ, $D019/$D01A; writing the current line triggers | ✔ IRQ at cycle 1 of every line, line 0 included (cycle 2 on the real VIC) |
| Mirrored registers, 4-bit colors, non-existent registers at $FF | ✔ |
| Badlines (YSCROLL, DEN on line $30), display and idle states | ✔ |
| VC, VCBASE, RC, VMLI; c, g, p, s accesses at the documented cycles | ✔ |
| Cycle stealing: badlines (BA 12-54, AEC from 15) and sprite DMA (BA 3 cycles before) | ✔ |
| Text, multicolor text, bitmap, multicolor bitmap, ECM, invalid modes (black) | ✔ compared with VICE |
| Idle-state data ($3FFF, $39FF in ECM) | ✔ |
| XSCROLL / YSCROLL fine scrolling, 38 columns, 24 rows | ✔ compared with VICE |
| Main and vertical border flip-flops (opening the borders is possible); the vertical comparison of "cycle 63" is the last cycle of the line, 65 on the 6567R8 | ✔ compared with VICE (`reg_switch --ntsc`, decision 0008) |
| Register changes in the middle of a line | ✔ 11-pixel output delay, measured on the colors (border and background) |
| Sprites: hires, multicolor, X and Y expanded, X > 255, priorities | ✔ compared with VICE |
| Sprite-sprite and sprite-background collisions, clear on read, IRQ | ✔ compared with VICE |
| VIC banks (CIA 2), CHARGEN visible at $1000/$9000 | ✔ |
| Phase relative to the CPU at power-on | VICE's (first instruction at cycle 5) |
| Byte left on the bus by the phi1 access of every cycle (g, p, s, refresh $3F00 + REF, idle $3FFF) | ✔ compared with VICE through the traces (`vic_bus`, decision 0008) |
| "Sprite crunch": $D017 cleared in the middle of a line (cycle 15 mixes MC and MCBASE) | ✔ compared with VICE (`sprite_crunch`, decision 0008) |
| Mode bits (ECM, BMM, MCM) changed in the middle of a line, display and idle states: color decoder, pixel latch and multicolor flip-flop, g access after BMM is cleared, colors left of the first character | ✔ compared with VICE (`mode_switch`, decision 0008); multicolor text with a color below 8 keeps each pixel as a doubled pair in the latch (decision 0008) |
| XSCROLL changed in the middle of a line: seen from pixel 7 of the next cycle, except by the byte of the last g access, loaded with the XSCROLL from before a write made on its cycle | ✔ compared with VICE (`xscroll_switch`, `mode_switch --ntsc`, decision 0008) |
| Other registers written in the middle of a line ($D018, CSEL, RSEL, sprite position, enable, priority, multicolor, expansion and colors) | ✔ compared with VICE on the 6569 and 8565 (`reg_switch`, decision 0008) |
| Last NTSC cases | ✔ nothing loaded under the vertical border except before the left comparison of its opening line; a sprite disabled between its two DMA checks keeps its DMA, unseen; $D01B from pixel 3 of the next cycle (decision 0008) |
| Light pen: latch of $D013/$D014 on a falling edge of LP (CIA 1 PB4: program, joystick 1 fire, keyboard, the IDE's pen), once a frame, re-armed at line 0, ILP in $D019 | ✔ compared with VICE on the 6569, 8565, 6567R8 and 8562 (`lightpen`, decision 0008) |
| Light pen brightness: the real pen needs a bright enough pixel | ✘ the IDE's pen triggers on any color (as VICE does) |
| Later VIC-II generation (8565 / 8562): grey dot where a color register is written | ✔ compared with VICE `-VICIImodel 8565/8562` (`grey_dots`, `raster`; decision 0008) |
| Later generation: mode bits changed in the middle of a line (ECM and BMM reach the decoder from pixel 7 both ways, the g access takes them one cycle late) | ✔ compared with VICE `-VICIImodel 8565/8562` (`mode_switch`, `reg_switch` with `--new-vic`; decision 0008) |
| Old NTSC 6567R56A (64 cycles × 262 lines) | ✘ |

## Comparison with VICE

Programs in `tests/fixtures/asm/vic/`, all identical pixel by pixel to VICE captures
(`vic_modes` test): `mc_text`, `ecm`, `bitmap`, `mc_bitmap`, `scroll`, `sprites` (with the
collision registers written on screen), `splits` (background, character set and mode changes
at given lines), `raster` (cycle-exact bars in the border) and `raster_display` (cycle-exact
bars with display, badlines and sprite DMA). `mode_switch` writes $D011 and $D016 on pseudo-random cycles of
every line (decision 0008); `xscroll_switch` changes XSCROLL there, `reg_switch` one of the other
registers (decision 0008).
