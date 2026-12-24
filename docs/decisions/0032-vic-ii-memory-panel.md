# 0032. "VIC-II memory" panel

## Decision

- Four tabs: **Sprites** (the 8 sprites as the registers describe them, then the 256 blocks of
  64 bytes of the bank, those of an enabled sprite framed), **Characters**, **Bitmap** and
  **Screen** (the video matrix drawn with the character set).
- **Follow the VIC-II** (on by default): bank from CIA 2, addresses from $D018, modes from
  $D011/$D016. Off, the user picks them from lists of the values the VIC-II can take, to look at
  data that is not on screen yet. Hires or multicolor can be forced.
- Memory is read **as the VIC-II reads it**: the character ROM at $1000-$1FFF of banks 0 and 2,
  the RAM elsewhere. The ROMH of an Ultimax cartridge is not shown.
- Hovering an element gives its CPU address; a click selects it in the memory view. The panel
  holds no command.
- The snapshot carries the registers (read without side effect), the bank and the color RAM,
  about 1.1 KB per publication. Pictures are decoded in the interface, only for the tab shown.
