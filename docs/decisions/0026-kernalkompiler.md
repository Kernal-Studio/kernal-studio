# 0026. KernalKompiler, the built-in assembler

## Context

KickAss needs Java and a JAR the IDE cannot ship. The IDE must be able to build programs on its
own once installed, with what the processor offers and no more.

## Decision

- **A strict subset of KickAss.** Every source accepted by KernalKompiler
  (`c64-toolchain/src/builtin/`) is accepted by KickAss without any change and gives the same
  bytes. Highlighting, folding, help and the exports of the asset editors work unchanged, and
  moving to KickAss only takes a setting.
- **When in doubt, refuse.** Whatever KickAss reads differently, or silently truncates, is an
  error: `lda #300`, `.byte 5--3`, `lda(…)` without a space (a macro call in KickAss). There are
  no extensions of our own.
- **Accepted**: the 56 instructions and the illegal opcodes, `name:` labels, `//` and `/* */`
  comments, `;` between two instructions, `*=`, `.const`, `.label`, `.byte`, `.word`, `.text`,
  `.fill`, `.align`, `.encoding`, `#import "file"`, `.import binary "file"`, expressions
  (`+ - * / & | ^ << >>`, `<`, `>`, parentheses and brackets, `*`) and the preprocessor below.
- **Refused, with a message that points to KickAss**: macros, loops, `.if`, variables,
  functions, multi-labels, scopes, segments, `BasicUpstart2`.
- **Two passes.** As in KickAss, an operand takes one byte only if its value is known when it is
  read: an address defined further on is absolute even when it ends up in the zero page. `*=`,
  `.align` and the size of `.fill` only use names defined above.
- **Opcodes** come from the table of the disassembler, so that both always agree.
- It fills the same `BuildOutput` as KickAss: the debugger, the breakpoints and the error panel
  do not know which assembler was used.

### Preprocessor

`#define`, `#undef`, `#if`, `#elif`, `#else` and `#endif` let one source hold the values of
several machines (`PAL`, `NTSC`, `C64`, `PLUS4`…).

- A symbol is defined or not; it has no value and is not a label. Names are case-sensitive. A
  condition is made of symbols, `!`, `&&`, `||` and parentheses; `&&` binds tighter.
- Symbols defined in an imported file stay defined in the importing one.
- The lines left out are still split into tokens: an unclosed text or an unknown directive is an
  error there too. `#import` is not followed in a left-out part.
- Stricter than KickAss: each file must balance its own `#if`; no empty condition, no `==` nor
  `!=`, no `#importif` nor `#importonce`, no directive after a label on the same line.

### Measured on KickAss 5.25

Found by running it, not in its manual:

- the arithmetic is on floating-point numbers, truncated at the end (`7/2*2` is 7);
- `<` and `>` apply to everything on their right: `>$1200+$100` is `$13`;
- shifts are looser than `+` and tighter than `&`;
- instructions are only recognised in lower case, and `asl a` is an error;
- a constant cannot be used before its definition, a label can;
- `# if` with a space and an unknown `#bogus` are refused, even in a left-out part; `#if true`
  is a syntax error.

## Checks

`tests/tests/builtin_assembler.rs` compares both assemblers (bytes, labels, lines) on every
instruction, on the whole syntax, on the preprocessor and on random statements. Anything added
to KernalKompiler must be added to these fixtures first.
