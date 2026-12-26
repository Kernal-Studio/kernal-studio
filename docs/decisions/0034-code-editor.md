# 0034. Code editor

## Decision

### Text

- A multi-line `egui::TextEdit` without word wrap, whose `layouter` applies the highlighting.
  Line numbers are drawn from the lines of the resulting `Galley`.
- **Hand-written lexers** (`c64-ide/src/highlight/`), pure and tested without a GUI. The usual
  libraries have no KickAss grammar, and a dedicated lexer can follow the KickAss manual
  closely. The result is cached per document.
- Illegal opcodes and 65C02/DTV instructions have a distinct color, so that a beginner sees that
  they are leaving the official instruction set.
- A mnemonic is only colored at the start of an instruction, so that a variable named `and` is
  not.
- Very large files are laid out again in full on every keystroke; that is acceptable for C64
  sources.

### Indentation (`indent.rs`)

egui inserts a real `\t` and does not carry the indentation over, so the IDE takes these keys
before it does:

- Tab inserts spaces up to the next stop (`[editor] tab_width`, 4 by default); on several lines,
  each non-blank one is indented.
- Shift+Tab, and Backspace inside the indentation, go back to the previous stop.
- Enter carries over the indentation of the current line, or of the last non-empty one.
- What is typed applies in the order it was typed, even when one frame receives several keys
  (`typed_keys.rs`). One of these keys typed after a letter, a paste or a cursor key waits, with
  all that follows, for the next frame, which is asked for at once: the `TextEdit` does its part
  in between, so there is no second implementation of its editing, cursor and undo.

### Find, replace, go to line (`find.rs`)

- **A bar above the text**, not a window: it hides nothing. Ctrl+F finds, Ctrl+H replaces,
  Ctrl+G goes to a line (`120` or `120:8`); F3 and Shift+F3 work with the bar closed.
- The search starts while typing, from the cursor, and wraps around. The selected text becomes
  the search.
- **Plain text, no regular expressions**: `$`, `#`, `(` and `*` are everywhere in assembly
  language. Case is ignored unless asked.
- "Replace" acts on the framed result only; if none is, it first shows the next one. "Replace
  all" is one step of the undo history.
- In a BASIC program, "Go to line" takes the line of the file, not the number of the BASIC line.

### Hover help

The word under the mouse comes from the lexer. The tooltip shows the instruction or directive
from the documentation packs (decision 0048), highlights the addressing mode written, and stays
open while the mouse is on it so that its link can be clicked. F1 opens the page, except when
the C64 has the keyboard. The last `.cpu` before the pointer chooses the instruction set.

### Errors and warnings of the build (`build_marks.rs`)

- **The word is underlined with a wave, the number of its line is framed**, in the colour of errors
  or warnings of the interface. The frame takes no room in the gutter and cannot be mistaken for a
  breakpoint. The header of a folded block carries the marks of its hidden lines.
- **The message shows under the mouse**, on the word (above the hover help, if any) or on the
  number.
- The assemblers give one position, not a range: the word at this place is underlined, or the whole
  line if there is nothing there.
- **A mark follows its line and goes away when the line changes**: the text is compared with the one
  that was built (`diff.rs`, as the Git marks). Undoing the change brings it back. The next build
  replaces all the marks; those of a file opened later are kept for it.
