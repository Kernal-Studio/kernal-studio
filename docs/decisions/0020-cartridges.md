# 0020. CRT cartridges

## Decision

### Memory map

`Region::at` follows the equations of the PLA with the EXROM and GAME lines:

- 8K and 16K modes: ROML at $8000 when LORAM and HIRAM are set, ROMH at $A000 in place of BASIC.
  Writes under the cartridge go to the RAM;
- Ultimax (GAME low, EXROM high): RAM up to $0FFF, ROML, I/O, ROMH at $E000 and nothing
  elsewhere. The VIC-II sees the upper 4 KB of ROMH at $3000-$3FFF of every bank.

The bank registers are write-only: reading them gives the byte left on the bus by the VIC-II.

### Types (`c64-core/src/cartridge.rs`)

| CRT type | Cartridge | Behaviour |
|---|---|---|
| 0 | Generic | mode from the header; chips of 4K, 8K or 16K |
| 1 | Action Replay 4.2, 5, 6 | see below |
| 2 | KCS Power Cartridge | an access to $DE00-$DEFF sets EXROM from address line 1 and GAME from R/W (a write pulls it low); 128 bytes of RAM at $DF00; both lines are read in bits 7 and 6 of $DF80-$DFFF |
| 3 | The Final Cartridge III | $DFFF: bank (bits 0-3), EXROM, GAME, NMI (bit 6 low), bit 7 hides the register; the ROM shows at $DE00-$DFFF |
| 4 | Simons' BASIC | 16K; a read of $DE00-$DEFF switches to 8K, a write back to 16K |
| 5 | Ocean | $DE00: bank (bits 0-5), the same at $8000 and $A000; 8K mode for the 512K ones |
| 9 | Atomic Power, Nordic Power | an Action Replay whose mode $22 puts the ROM at $8000 and the RAM at $A000 |
| 10 | Epyx FastLoad | a read of ROML or $DE00-$DEFF turns the ROM on; it goes off after 512 cycles without one; $DF00-$DFFF always reads its last page |
| 13 | The Final Cartridge | an access to $DE00-$DEFF switches it off, to $DF00-$DFFF on (16K); the ROM shows in both pages |
| 19 | Magic Desk | $DE00: bank (bits 0-6), bit 7 switches the cartridge off |
| 20 | Super Snapshot V5 | $DE00: GAME, EXROM, bank, bit 3 switches the register off; 8K of RAM at ROML in Ultimax mode |
| 30 | Action Replay 4 | $DE00: bank (bits 0 and 4), GAME, EXROM, bit 2 ends the freeze and switches the register off |
| 32 | EasyFlash | two flash chips of 512K in 64 banks; $DE00 bank, $DE02 mode; 256 bytes of RAM at $DF00 |
| 35 | Action Replay 3 | the same with 2 banks |
| 36 | Retro Replay; Nordic Replay (subtype 1) | see below |
| 45 | Freeze Frame | a read of $DE00 selects 16K, a read of $DF00 switches it off |
| 85 | Magic Desk 16K | the same register as Magic Desk, banks of 16K |

Other types are refused with their number.

**Action Replay**: 32K of ROM in 4 banks and 8K of RAM. Register at $DE00-$DEFF: bit 0 GAME low,
bit 1 EXROM high, bits 3-4 bank, bit 5 RAM instead of ROM at ROML and $DF00, bit 6 ends the
freeze, bit 2 switches the cartridge off until the next reset. The R/W line is not decoded: a
read writes the register too, with the byte left on the bus. In mode $22 (RAM, both lines high)
the RAM of the board and that of the C64 both answer: a read gives the OR of the two, a write
goes to both.

**Retro Replay**: the register of the Action Replay at $DE00, with 8 banks of ROM (bit 7) and 4 of
RAM. $DE01 changes the bank too; its bits 1 (every bank of RAM in the I/O page), 2 (no freeze) and
6 (that page at $DE00 instead of $DF00) are written once, bit 0 opens the clock port at
$DE02-$DE0F, which reads 0 since nothing is plugged in there. Both registers read the bank and
whether the button was pressed. The Nordic Replay adds the mode $22 of the Nordic Power. Their
flash cannot be written. The new boards are in `c64-core/src/cartridge/freezers.rs`.

**Freeze button** (Cartridge menu and toolbar, only for a freezer): NMI low and Ultimax mode, on
the first bank, until the freezer releases it with its register. The boards without a register for
it (Final Cartridge, KCS Power, Freeze Frame) pulse NMI for 256 cycles.

**Reset button** (same places, same boards): the reset line of the C64. The content of both RAMs
is kept. It restarts a paused machine.

**EasyFlash** writes its flash in Ultimax mode with the commands of the AM29F040B (identifiers,
byte program, sector and chip erase), without busy time. "Save the cartridge as…" writes a CRT
with every bank that is not erased. Taking out a cartridge whose flash was written says that the
changes are lost.

**Reads with side effects** are those of the CPU (`Cartridge::read_access`), never those of the
debugger.

### In the IDE

- Plugging a cartridge in restarts the machine, as switching it off and on would; the RAM is
  kept.
- The toolbar has one button: it plugs a cartridge in, or names the one present and takes it
  out.
- Under the screen, a line gives the file, its type and the current bank. The memory view shows
  the cartridge windows as ROM.
- C16 and Plus/4 have no cartridge menu: these cartridges are the C64's.

## Checks

Every mode is checked against the table of the PLA. VICE's cartridge programs pass
(`[tests] vice_carts`): EasyFlash, Action Replay mapping, RAM and mode $22, VIC-II in Ultimax
mode. Three commercial-size cartridges (Ocean 512K, Magic Desk 16K 2 MB, EasyFlash 1 MB) reach
their game screens. The freeze is checked with a freezer written for the test.

Each freezer is compared with VICE by `tests/tests/freezers.rs`: random scripts write the
registers, read and write every window and press the button on both sides, and every byte read must
be the same, open bus included (`tests/src/cart_probe.rs`). The ROMs are made for the test. VICE is
only observed; none of its code is used.

Differences with VICE, on purpose, left out of the scripts:

- Action Replay 3 and 4: VICE never releases NMI after a freeze; here bit 2 does.
- Nordic Replay: VICE shows its RAM at $A000 during a freeze in mode $22, although the PLA selects
  nothing there in Ultimax mode.
- Action Replay: after a freeze in mode $22, VICE still mixes the C64 RAM with the one of the
  board until the next write to $DE00.

`tests/tests/cartridge.rs` runs any CRT named by `C64_TEST_CRT` and writes its screens to
`target/crt-screens/`.

## Not done

- Final Cartridge Plus (29: its ROM shows at $8000, $A000 and $E000 at once, which EXROM and GAME
  cannot say), Super Snapshot V4 (40), Expert (6), Magic Formel (14), Capture, Freeze Machine (46),
  Action Replay 2 (50), Freeze Frame MK2 (77): some of them are only guesswork in VICE too.
- The flash and the clock port devices of the Retro Replay.
- The EAPI driver VICE injects in EasyFlash images; busy time and erase suspend of the flash.
- Not tried with a real image of a freezer, Epyx FastLoad or Simons' BASIC.
