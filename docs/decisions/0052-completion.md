# 0052. Words suggested while typing

## Decision

- **A list under the word being typed**, from two letters (from the dot of a directive, the `#` of
  the preprocessor, or the dot after a namespace). What fits the place only: instructions, macros and
  pseudocommands at the start of a statement; labels, constants, variables, functions and namespaces
  in an operand; keywords in BASIC, those of the computer of the project. Nothing in comments,
  strings, numbers, nor where a new name is being given.
- **Nothing is chosen at first.** Enter and Tab keep their meaning until an arrow key or the mouse
  chooses a word; Escape closes the list. Only the down arrow is taken: it enters the list.
  A whole instruction or keyword closes it, so that the down arrow is free again.
- **Ctrl+Shift+Space asks for the list** anywhere; its first word is then chosen, since the user asked.
  Ctrl+Space is the search box (decision 0037).
- **Names come from the sources, not from the build**, as for go to definition (decision 0036): the
  open tabs as they are shown and the other assembly files of the project. They are read when the
  list opens, and again only for the files that changed. The scopes of the assembler are followed.
- **Only what the assembler of the project accepts** is suggested: fewer directives and no KickAss
  function with KernalKompiler; the directives, functions and macro calls of 64tass (decision 0056)
  and of ACME (decision 0057).
- The explanation beside a word comes from the documentation packs (decision 0048), the value of a
  constant from its source.
- **The word is inserted alone**, without parentheses nor space, as one undo step.
- Settings ▸ Editor turns off the list that opens by itself (`[editor] completion`).

## Limits

- The parameters of macros and functions, the variables of `.for`, the values of `.enum`, the
  multi-labels (`!loop`) and the variables of BASIC are not suggested.
- All the assembly files of the project count, imported or not.
