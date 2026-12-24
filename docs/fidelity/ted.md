# Fidelity: TED machines (C16, Plus/4)

**Current level: 2** (decision 0022). Compared with VICE `xplus4` (PAL
Plus/4): the boot trace, register for register, seven test programs pixel for pixel, the
timers, a tape recording wave by wave and the sound of `ted_sound`.

| Item | State |
|---|---|
| Memory map, ROM on/off ($FF3E/$FF3F), ROM banks ($FDD0-$FDDF) | ✔ boots BASIC 3.5 and the 3-plus-1 line |
| C16 16 KB (mirrored) | ✔ 12277 bytes free |
| CPU clock: double clock, single clock (refresh, display), two DMA lines per row | ✔ 99.99 % of the boot instructions take the same time as in `xplus4`; the rest are `xplus4`'s own counting (decision 0022) |
| Port of the 7501 ($00/$01) without peripherals | ✔ as `xplus4` |
| Timers 1-3, raster interrupt | ✔ the boot interrupts fall on the same instructions; `ted_timers` identical |
| Keyboard ($FD30 / $FF08), joysticks | ✔ typing works; joysticks not checked against a program |
| Text, reverse, cursor, flashing, ECM, multicolour text, 256 characters | ✔ `ted_text`, `ted_mc_text`, `ted_ecm`, `ted_scroll` identical |
| Hires and multicolour bitmap | ✔ `ted_bitmap`, `ted_mc_bitmap` identical |
| XSCROLL, YSCROLL, 38 columns, 24 rows | ✔ `ted_scroll` identical |
| Palette (128 indices, 121 colours) | ✔ fitted to `xplus4`'s within 1 (`ted_palette`) |
| Registers written in the middle of a line | ✘ the picture is drawn line by line |
| Sound: two square voices, noise, volume | ✔ pitch within 0.1 %, levels within 1.8 dB of `xplus4` (`vice_audio ted_sound --plus4`) |
| Sound: D/A mode (bit 7 of $FF11) | ~ ours follows the volume (digitized sound), chosen apart from `xplus4`, which is almost silent (decision 0022) |
| Serial bus, 1541 | ✔ LOAD, SAVE and the directory (`load_and_save_with_the_1541`); run from D64 |
| Datasette, TAP version 2 | ✔ KERNAL SAVE and LOAD; the waves equal `xplus4`'s recording within 2 units (half-waves in ours, full waves in `xplus4`'s files: `xplus4` loads our tapes, its own files do not load here) |
| 1551 | ✔ LOAD, SAVE, run from a disk; block timing identical to `xplus4`, except one more head step in VICE before its first read (decision 0023) |
| Documentation | ✔ `plus4` pack (map, TED registers, BASIC 3.5 keywords); no memory zones |
| Snapshots | ✔ a reload in the middle of a tape LOAD goes on exactly (`tape_saved_and_loaded_back`); not in VICE's format |
| NTSC TED, C16 | ~ same code, not compared with `xplus4` |
