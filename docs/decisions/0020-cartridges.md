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
| 4 | Simons' BASIC | 16K; a read of $DE00-$DEFF switches to 8K, a write back to 16K |
| 5 | Ocean | $DE00: bank (bits 0-5), the same at $8000 and $A000; 8K mode for the 512K ones |
| 10 | Epyx FastLoad | a read of ROML or $DE00-$DEFF turns the ROM on; it goes off after 512 cycles without one; $DF00-$DFFF always reads its last page |
| 19 | Magic Desk | $DE00: bank (bits 0-6), bit 7 switches the cartridge off |
| 32 | EasyFlash | two flash chips of 512K in 64 banks; $DE00 bank, $DE02 mode; 256 bytes of RAM at $DF00 |
| 85 | Magic Desk 16K | the same register as Magic Desk, banks of 16K |

Other types are refused with their number.

**Action Replay**: 32K of ROM in 4 banks and 8K of RAM. Register at $DE00-$DEFF: bit 0 GAME low,
bit 1 EXROM high, bits 3-4 bank, bit 5 RAM instead of ROM at ROML and $DF00, bit 6 ends the
freeze, bit 2 switches the cartridge off until the next reset. The R/W line is not decoded: a
read writes the register too, with the byte left on the bus. In mode $22 (RAM, both lines high)
the RAM of the board and that of the C64 both answer: a read gives the OR of the two, a write
goes to both.

**Freeze button** (Cartridge menu and toolbar, only for a freezer): NMI low and Ultimax mode,
bank 0, RAM at ROML, until the freezer writes bit 6.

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

`tests/tests/cartridge.rs` runs any CRT named by `C64_TEST_CRT` and writes its screens to
`target/crt-screens/`.

## Not done

- Retro Replay, Nordic Power, Atomic Power, Final Cartridge and the other freezers; a reset
  button.
- The EAPI driver VICE injects in EasyFlash images; busy time and erase suspend of the flash.
- Not tried with a real Action Replay, Epyx FastLoad or Simons' BASIC image.
