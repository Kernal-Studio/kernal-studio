# 0027. BASIC programs

## Decision

### Building

- **Same commands as for assembler.** Build and Build and run look at the extension of the main
  file. A `.bas` goes through our own tokenizer (`c64-toolchain/src/basic/`), whatever the
  assembler of the project. The machine of the project gives the dialect: BASIC V2, 7.0 (C128)
  or 3.5 (C16, Plus/4).
- **The tokenizer follows the ROM**: the first keyword of its table that matches wins, spaces or
  not, except in strings, `DATA` and `REM`.
- **Letters have no case**: `print "hello"` and `PRINT "HELLO"` give the same bytes. A shifted
  letter is written `{SHIFT-A}`. Abbreviated keywords are therefore not recognized, except `?`.
- **Control codes between braces**, with the names of VICE's `petcat` (`{CLR}`, `{DOWN}`,
  `{RVON}`…) or a hexadecimal value (`{$93}`). `£`, `π`, `↑` and `←` are written as such.
- **Lines are sorted by number**, as when they are typed. What would be lost silently is an
  error: missing or repeated number, empty line, character unknown to the machine.

### Checking before the run

- `basic/check.rs` reports every faulty statement in the output panel. An error prevents the
  launch, a warning does not.
- **An error is what the ROM refuses when it runs the statement**: syntax, missing target line,
  string in place of a number, constant out of range, function without `DEF`. The parser follows
  the routines of the ROM and keeps their tolerances (`PRINT"A"B`, unclosed string). When in
  doubt, it accepts.
- A faulty line that the program never reaches is an error too, as with any compiler.
- **A keyword hidden in a name is named**: `SCORE=5` is read `SC OR E=5`.
- **Warnings**: two names that are the same variable (only two characters count), `READ` without
  any `DATA`.
- **Not checked**, because it depends on the execution: computed values, `NEXT` without `FOR`,
  array sizes. The rest of a statement after `SYS` is free.
- **BASIC 7.0 and 3.5**: the statements of BASIC V2 are checked with what these dialects change
  about them (`ELSE`, `RESTORE line`, `GETKEY`, `PRINT USING`, `MID$(…)=`, new functions). The
  arguments of the statements they add are not checked.
- A program that installs its own BASIC extension and uses its statements is refused.

### Breakpoints and steps

- The ROM goes through `JMP ($0308)` before each statement ($A7E1 on a C64), with the current
  line in $39-$3A. The emulator thread looks there: neither the program nor the machine is
  changed, cycles included.
- A breakpoint stops **before** the first statement of its line. When the last build is a BASIC
  program, the step commands go from line to line; those of the CPU panel still go by
  instruction, of use after a `SYS`.
- **Step over and step out count the `GOSUB` frames** among those of the loops, on the processor
  stack or on that of BASIC 7.0 and 3.5. The stack pointer alone would take a loop for a
  subroutine.
- A statement after `THEN` belongs to the step of its `IF`.

### Variables in watches and conditions

- `basic/inspect.rs` reads the variables and arrays where the ROM keeps them, and computes `TI`,
  `TI$` and `ST` as it does.
- **The language follows the place.** On a BASIC line, and in the watches of a BASIC program,
  `A`, `X` and `I` are variables; on a code address, they are the registers of decision 0029.
  One language with both would give two meanings to the most common names.
- **Written as in BASIC** (`I=5 AND A$="YES"`, `T(3)<>0`, `PEEK(828)`); the operators and
  `[828]` of the other language are also accepted. True is -1.
- A variable not used yet is 0 or empty, and the watch says so. Numbers are equal within the
  precision of the machine. `FN`, string and mathematical functions are not available.
- A condition that cannot be computed stops, like an invalid one.

## Checks

`tests/tests/basic_programs.rs`, `c128.rs` and `basic_35.rs` type lines in the emulator and
compare with the ROM: bytes of the tokenizer, verdicts of the checker on valid, faulty and
thousands of random lines, values of variables.
