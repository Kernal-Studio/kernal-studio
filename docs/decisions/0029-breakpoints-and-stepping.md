# 0029. Breakpoints, stepping and expressions

## Decision

### Lines and addresses

KickAss (`-debugdump`) and KernalKompiler give, for each assembled line, its file and the
addresses produced. `DebugInfo` maps line → addresses (several if the line is assembled several
times) and address → line (the narrowest range). `.break` directives of the source become
breakpoints.

### Breakpoints

- Set on a **source line**, an **address** in the disassembly, a **BASIC line** (decision 0027),
  a **memory area**, or an address of the **1541** (decision 0033).
- The IDE keeps breakpoints per source line and sends the emulator the full set of addresses on
  every change and after every successful build, before the program is started. A line set
  before any build is pending; a line without code has a hollow dot. The addresses are those of
  the last successful build.
- The core stops **before** the instruction at a breakpoint, and ignores the one under the
  starting PC.
- **Condition** and **"Stop from hit N"** are optional on each. The count of hits, those reached
  with the condition true, is shown in the panel; it goes back to zero at each successful build.
- Several conditions on one address: one or the other. A breakpoint without a condition wins. An
  invalid condition always stops, and the error is shown: better one stop too many than a
  breakpoint that looks active and is not.
- Breakpoints and watches are in `.c64/debug.toml`, written on every change.

### Memory breakpoints

- One address or a range, for reads, writes or both. Set from the memory view, or typed in the
  Breakpoints panel (`$D020`, `$0400-$07E7`, `label+2`).
- They stop **just after the instruction that made the access**, with a message: "Write of $05
  to $D020 by the instruction at $0815".
- **What counts**: the reads and writes of the program, stack included, and both writes of a
  read-modify-write instruction. Not the fetch of the instruction, the dummy reads, nor the
  accesses of the VIC-II.
- `Cpu::accesses` logs the accesses of the last instruction only while such breakpoints exist.

### Stepping

- Step into (F11): one instruction. Step over (F10): on a JSR, runs up to the instruction that
  follows; real breakpoints met on the way still stop.
- Step out (Shift+F11): stops after an RTS or RTI that leaves SP above its starting value. An
  interrupt during the subroutine does not end the step.
- Run to cursor (Ctrl+F10); a line without code says so.
- **Set next statement** (Ctrl+Shift+F10): PC takes the address of the line, without running
  anything. Refused while running, and for BASIC programs.
- At each stop, the editor opens the file of the current line. Outside the program, only the
  disassembly follows.

The thread tests, before each instruction: end of step out, temporary stop, breakpoint and its
condition. Nothing is tested when none is set.

### Registers

Only while paused. In the CPU panel, a click on a value turns it into a hexadecimal field, a
click on a flag toggles it. The change takes no cycle and bypasses the bus. Setting PC also
leaves the jammed state, a convenience of the debugger.

### Execution history

A panel lists the last 1000 instructions: cycle, address, instruction as its bytes were,
registers before it ran. Recorded only while the panel is open.

### Expressions

One language (`c64_debug::expr`) for the conditions and watches of machine code: registers and
flags, `[address]` (byte), `w[address]` (word), symbols, numbers (decimal by default, `$`, `%`),
comparisons, logical and bitwise operations. A symbol stands for its value: for its contents,
write `[counter]`. A lone `=` is rejected with a message, to avoid confusion with `==`.

## Checks

`advanced_debugging_scenario`, `breakpoints_and_stepping_through_basic` and
`breakpoints_and_stepping_through_basic_3_5` (c64-ide) run whole sessions in the emulator
thread.
