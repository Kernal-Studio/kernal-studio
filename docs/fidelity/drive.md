# Fidelity: 1541 drive

**Current level: 1** (real DOS ROM; KERNAL LOAD, SAVE and errors checked by
`tests/tests/drive.rs`; the 2-bit fast loader of "(B)arty Demo" loads its
files without error and the demo plays like in VICE; VICE's drive test
programs pass: HLS protection, track scanner 35/40/42, track skew, RPM —
`vice_drive_programs`, decision 0018).

| Item | State |
|---|---|
| 6502 of the drive, RAM $0000-$07FF mirrored up to $17FF, ROM $8000-$FFFF (16 KB, also seen at $C000) | ✔ |
| VIA 1: IEC bus, ATN on CA1, ATN acknowledge (ATNA) in hardware, device number 8 | ✔ |
| VIA 2: stepper, motor, LED, speed zones, write protect, SYNC, byte ready (CA1, SO pin) | ✔ |
| VIA timers 1 and 2, interrupt flags and mask, port A latching | ✔ (unit tests); timer edge cases not compared with VICE |
| Serial bus C64 ↔ drive, exact to the cycle (dated writes, replay) | ✔ (decision 0018) |
| D64 35/40/42 tracks, written back on request | ✔ |
| Half-tracks (head between two tracks: nothing read) | ✔ |
| GCR bit by bit: bit cell per zone, SYNC = ten 1 bits, byte ready every 8 bits, write register loaded at each byte boundary | ✔ (decision 0018) |
| Weak bits (no flux: random bits from the 4th 0 in a row) | ✔ approximate threshold, not compared with VICE |
| Track density independent of the read zone (flux position) | ✘ bits pass at the rate set by the DOS |
| Disk change while running (write-protect sensor covered for 0.5 s) | ✔ |
| Error bytes of D64 images: errors 20, 21, 22, 23, 27, 29 written on the surface (write errors 24-26, 28 leave the sector intact); written back without error bytes | ✔ the DOS gives the same errors as in VICE (`error_disk`, decision 0018) |
| G64 version 0, read and written | ✔; per-byte speed zones refused |
| Track skew: angle kept across steps, D64 laid out like a DOS format | ✔ (VICE `skew` test) |
| Rotation speed 300 rpm | ✔ (VICE `rpm1`: 199,999 cycles per revolution) |
| NIB, P64 | ✘ |
| Drive sounds | ✘ |
| 1541-II / 1541C ROM differences | the ROM configured decides |
