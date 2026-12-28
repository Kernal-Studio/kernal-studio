# 0035. Code folding

## Decision

- **The indentation defines the blocks**, whatever the language. A line followed by more
  indented lines is a header; its block ends before the next line indented as much as it or
  less. No parsing of KickAss: the rule is predictable and works on code that does not assemble.
  In 64tass sources, the pairs of directives make blocks too (decision 0056); in ACME
  sources, the braces (decision 0057).
- **Marked regions**: as in C#, the lines from `//region Description` to `//endregion` are a
  block, whatever their indentation. Both markers are comments for the assemblers; lower case,
  alone on their line. A folded region shows its description in a box. Regions can be nested,
  and blocks never overlap. None in BASIC, which has no `//` comment.
- **Commands**: an arrow in the gutter, a "…" mark after a folded header, and F4 (block of the
  cursor), Shift+F4 (fold all), Ctrl+F4 (unfold all). Function keys are the same on every
  keyboard layout.
- **The text is never changed.** The layouter returns a galley whose folded rows have no height,
  but keep their characters: undo, copy, saving, breakpoints, line numbers and Git marks are not
  affected.
- **The cursor never stays in a folded block.** A move goes over it; an edit or a jump that
  reaches it unfolds it. A selection over a folded block includes its lines.
- **Kept with the project**, in `.c64/folds.toml`: the line and the text of each header. The
  file may have changed outside the IDE: the block is the one whose header has the same text,
  the nearest one if there are several. A block not found again is removed from the file.

## Consequences

- A line at column 0 inside a routine (commented-out code, local label) ends the block.
- The editor must keep one row per line: automatic wrapping would need a mapping between rows
  and lines.
