# 0030. Symbols in the debugger

## Decision

- **`SymbolTable`** (`c64-debug`, with no dependency on the assembler) receives names, values
  and whether each is a label. Labels name addresses; constants only serve the lookup by name:
  `COLOR = 7` must not rename address $0007. Several labels at the same address: the first one
  declared is displayed, all are listed in the disassembly.
- **Operands.** The address designated by an operand is replaced with `name`, `name+1` or
  `name+2` (self-modifying code, high byte of a word). Beyond 2 it stays in hexadecimal: a name
  too far away would be misleading. Immediate values are never renamed.
- **Source.** The symbols are those of the last successful build. They are cleared when a
  project is opened or closed; a PRG loaded by hand keeps them. A label inside a scope is named
  `start.inner`.
- **Go to** reads, in this order: `name±offset`, exact name, then number (`$` or nothing:
  hexadecimal; `#`: decimal; `%`: binary). A name wins over hexadecimal, otherwise a label
  `fade` would be unreachable; `$fade` remains the address.
- Illegal opcodes are shown with an asterisk in the disassembly (`*LAX`).
