# Fidelity: memory and banking

**Current level: 1** (functional).

| Item | State |
|---|---|
| 64 KB of RAM, power-on pattern ($00/$FF in 64-byte blocks) | ✔ |
| Processor port $00/$01, reading of input pins | ✔ (bits 0-2 and 4 at 1, bit 5 at 0) |
| BASIC / KERNAL / CHARGEN / I/O banking for the 8 combinations of LORAM/HIRAM/CHAREN | ✔ test for each combination |
| Writes under the ROMs | ✔ |
| 4-bit color RAM | ✔ high nibble = byte left on the bus by the VIC-II (decision 0008) |
| Writes to $00/$01 going to RAM | ✔ the RAM receives the byte left on the bus by the VIC-II |
| I/O 1 and 2 ($DE00-$DFFF) without a cartridge | ✔ byte left on the bus by the VIC-II |
| Port bits 6-7 (capacitance effect) | ✘ |
| Cartridges (EXROM, GAME, ULTIMAX) | ✔ map of the PLA for 8K, 16K and Ultimax, test for each mode; CRT types 0, 1 (Action Replay: RAM, freeze, mode $22 in conflict with the C64 RAM), 4 (Simons' BASIC), 5 (Ocean), 10 (Epyx FastLoad), 19 (Magic Desk), the freezers 2, 3, 9, 13, 20, 30, 35, 36 and 45 (Retro Replay, Nordic and Atomic Power, Final Cartridge I and III… each compared with VICE by random scripts), 32 (EasyFlash, flash commands, saved as CRT), 85 (Magic Desk 16K) (decision 0020); VICE's EasyFlash, Action Replay, Retro Replay and Nordic Power test programs pass |
| VIC-II in Ultimax mode | ✔ upper 4 KB of ROMH at $3000-$3FFF of every bank; VICE's `8k-vic-ef`, `16k-vic-ef` and `ultimax-vic-ef` match their references except where they show RAM never written (arbitrary at power-on) |
| Freezer cartridge RAM at power-on | ~ zeros; VICE fills it with a pattern (arbitrary on a real board) |
| VIC-II, SID and CIA registers | ✔ emulated by their chips ($DE00-$DFFF: see above) |
