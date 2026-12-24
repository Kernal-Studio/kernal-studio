# 0036. Links from the code: definitions and memory

## Decision

| Gesture | Goes to |
|---|---|
| Ctrl+click, F2 | the definition of the name |
| Ctrl+Shift+click | the address, in the memory view |
| Alt+← | back to where the cursor was (50 places) |

While the keys are held, what is a link is underlined, with a hand cursor. Ctrl+Shift is
preferred to Ctrl+Alt: it is pressed with one finger.

### Definitions (`definition.rs`)

- Labels, `.label`, `.const`, `.var`, `.macro`, `.function`, `.pseudocommand`, `.namespace`, and
  the file of an `#import`.
- **Scopes are followed**: inside `.namespace a` or `name: { }`, `x` is looked for as `a.x`,
  then `x`. The current file first, then the other sources of the project. Multi-labels are not
  followed.
- **BASIC**: the number after `GOTO`, `GOSUB`, `THEN` or `RUN` goes to that line.

### Addresses (`address_link.rs`)

- A number of the source: in assembly, any number from $0100 or written with more than two
  hexadecimal digits; below, only as the operand of an instruction, and never right after `#`.
  In BASIC, the number after `POKE`, `PEEK(`, `SYS` or `WAIT`.
- **Names too.** A label always is an address; a constant is one under the same conditions as a
  number. Labels come from the last build, constants from the sources (`source_symbols.rs`),
  since KickAss writes none in its symbol file.
- The Memory panel opens if needed, scrolls to the address and selects its byte.

A large number that is not an address (`.fill 1000, 0`) is a link too: harmless, since it takes
a gesture.
