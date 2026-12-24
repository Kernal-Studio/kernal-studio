# 0031. Memory view

## Decision

### Documented zones

A background color per zone, the name of the zone in a margin, and a tooltip on the known
addresses (name, description, current value, bits, values).

- **Only from the documentation.** Zones and locations come from the memory maps of the
  installed packs (decision 0048). Nothing is built into the IDE, except a color per kind of
  zone. Without a pack describing memory, the option is disabled, with the reason on hover.
- **What is visible decides.** The CPU view follows the banking (at $D020: the VIC-II register,
  the character ROM or the RAM); the RAM view only shows entries about RAM.
- **Nested zones**: the smallest one wins. Neighbors of the same kind get different shades.
- The text keeps its colors (ROM, I/O, changed bytes, PC). The value of a write-only register is
  not shown: what the CPU reads there is not what was written.
- "Zones" checkbox, on by default (`[ide] memory_zones`). Hidden on a C16 or Plus/4, whose map
  is not that of the packs.

### Text column

A "Text" selector chooses **screen codes** (default), **PETSCII** or **ASCII**: text on screen
is stored as screen codes, strings of a program as PETSCII. The first two are drawn with the C64
characters from the CHARGEN ROM, each two text columns wide so that it stays square; without
that ROM, a near Unicode character. It is a preference of the person (`[ide] memory_text`).

### Editing

- **Only while paused**, in place, in hexadecimal: a click on a byte selects it and gives the
  keyboard to the view. The second digit writes and goes to the next byte.
- An address opened from the editor selects its byte **without taking the keyboard**: typing
  goes on in the source.
- **What is edited is what is shown.** The RAM view writes the RAM, also under the ROMs and the
  I/O. The CPU view writes the bytes that are RAM with the current banking, and the color RAM.
  ROMs, I/O registers and the processor port are refused, with a message that points to the RAM
  view.
- The write bypasses the bus: no cycle passes, no register reacts. The screen shows it once the
  VIC-II draws it again. There is no undo; a quick snapshot taken before restores the previous
  state.
