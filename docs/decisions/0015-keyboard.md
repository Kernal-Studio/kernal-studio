# 0015. Keyboard

## Decision

### Matrix and queue

`c64-core/src/keyboard.rs` models the 8 × 8 matrix read through CIA 1, scanned in both
directions. RESTORE is wired to the NMI.

Every key, except the SHIFT, C= and CTRL modifiers, goes through a queue of successive
keystrokes:

- each one is held **at least two frames**, then released for one frame: the KERNAL scans the
  keyboard at 60 Hz, and a shorter press could escape it;
- a key of the PC stays pressed **as long as it is held**, also while the following ones are
  typed;
- the queue keeps **the typing order**.

Time is counted in emulated cycles, so the same keystrokes always give the same execution.

### From the PC keyboard

`c64-ide/src/keymap.rs`, active when the emulator screen has the focus. Two modes (Settings ▸
Emulator ▸ Keyboard, `[keyboard]` in `c64.toml`):

- **By character** (default), for typing on any layout:
  - letters, digits and space are held keys, identified by the logical key and released by the
    physical one. A digit is sent without SHIFT, even if the PC requires it (AZERTY, BÉPO);
  - punctuation is read from the text produced by the PC and converted into a keystroke with the
    SHIFT of the C64;
- **Positional** (`mode = "positional"`), for games: every PC key gives the C64 key at the same
  place on a US keyboard, held and released with it, and the PC SHIFT is the C64 SHIFT.
  `keymap::POSITIONAL_DIFFERENCES` lists the keys whose place differs from their label.

`[keyboard.keys]` holds the **keys chosen by the user** (`PcKeyName = "C64KeyName"`), recognized
by their place, before every other rule and in both modes. The choice is personal, not stored in
the project.

On a C128, C16 or Plus/4, F9 is ESC and End is HELP; on a C128, Alt is ALT and Page Down is NO
SCROLL. Escape stays RUN/STOP and Tab stays CTRL on every machine, so that habits do not change.

When the C64 has the keyboard, the shortcuts of the IDE are off, except the steps (F10, F11),
the snapshots, the rewind and full screen. A click elsewhere gives the keyboard back and
releases all keys.

### On-screen keyboard

Some keys have no obvious PC key (C=, RESTORE, £, the graphics of the key fronts). A panel draws
the keyboard of the machine:

- **Real layout**: offsets and widths of the rows, F-keys in a column; on a C128 also the top
  row and the keypad.
- **Front graphics from the ROMs**: read from the decode tables of the KERNAL ($EB81, $EBC2,
  $EC03) and drawn with the CHARGEN glyphs, so they are exactly what typing gives. Without these
  ROMs, only the main legends are drawn. Legends are not translated: they are printed on the
  machine.
- **Clicking** holds the key as long as the button. SHIFT, C= and CTRL latch for the next key
  with one click and lock with a double click; SHIFT LOCK locks. CAPS LOCK and 40/80 DISPLAY of
  the C128, outside the matrix, are toggles.
- **What the machine sees**: every key down in the matrix is drawn pressed, whatever its source.

The emulator takes the whole set of held keys at once (`Command::HeldKeys`): `EmuView` sends the
union of those of the PC and of the on-screen keyboard.

## Limits

egui does not tell the keypad of the PC from the main digits: the keypad and LINE FEED of the
C128 are reached with the on-screen keyboard. In character mode some C64 keys (£, ↑, ←) cannot
be held.
