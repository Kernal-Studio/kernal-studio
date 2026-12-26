# 0045. Sprite and font editors

## Decision

### Files (all asset editors)

- **One source file per resource, generated exports.** The editor works on a TOML file of the
  project (`.sprites`, `.font`, `.bitmap`, `.music`): readable, comparable from one version to
  the next, and able to keep what the bytes do not say. The program uses the exports:
  `<file>.asm` and `<file>.bin`.
- The full name is kept (`player.sprites.asm`) so as never to clash with a source of the user.
  An existing `.asm` that does not start with the mark of generated files (`GENERATED_MARK`) is
  not overwritten.
- **Saved on every change.** With "Export on save" (on by default) the exports follow: the next
  build always uses the drawing on screen.
- **They open in tabs**, in place of the text, with the same shortcuts, Git state, closing and
  renaming. Commands about text are disabled there.
- **Labels rather than constants in the export**: a `.const` cannot be used before its
  definition, yet the export is usually imported at the end of the program. The sprite export
  starts with `.align 64`; the alignment of a font is left to the program.

### Interface (all asset editors)

- Every command is a **picture with a tooltip** giving its name, what it does and its shortcut,
  in **one row** above the drawing. Text stays where a picture would not be understood.
- A choice between a few values is a button with the picture of the current one; its menu shows
  the names.
- In the sprite and font editors, the color painted and the colors of the sheet are one set of
  swatches.
- The grids grow with the tab.

### Pixels

- **One numbering of colors.** Each pixel designates its source: 0 background, 1 own color, 2
  multicolor 1, 3 multicolor 2. Switching to multicolor keeps the bytes, as on the machine: the
  drawing is reinterpreted, not converted.
- **Draw and Select tools.** Copy, Cut, Paste, Erase and Select all work on the selection, or on
  the whole grid. A pasted block **floats** under the pointer until a click drops it. Pixels
  keep their source from one sprite, character or editor to another. The system clipboard also
  gets them as text (`C64 pixels 3x2`…).
- Between two frames, the cells between the old and new positions of the mouse are painted
  (Bresenham).

### Sprites

- **Byte 64 in the `.bin`**: color in the low 4 bits, bit 7 for multicolor, the most widespread
  convention; the VIC-II does not read this byte.
- The preview can double width and height and play an animation. These choices are saved but do
  not change the exports: on the C64 they belong to the program.

### Fonts

- 1 to 256 characters. A new font is a copy of the uppercase set of CHARGEN.
- **Multicolor characters**: the editor draws the ink as `ink & 7`, since only a color RAM value
  of 8 to 15 shows a character in multicolor, with the color of its low three bits.

### Import

- Sprites: a multiple of 64 bytes (with byte 64), else of 63. Fonts: a multiple of 8, or 2 more
  for a load address (`.64c`).
- PNG: the picture is cut into cells from its top-left corner; each pixel takes the nearest of
  the colors in use, a transparent one is background.
- An import is one undo step.

### Undo and redo

The same in the four asset editors (`Undo` in `asset_ui.rs`): 100 steps of whole states, Ctrl+Z,
Ctrl+Y or Ctrl+Shift+Z, two buttons in the tool row. A change after an undo forgets what was
undone. A stroke that changes no pixel is not a step.

## Checks

`sprite_and_font_from_editors_on_screen` (c64-ide) compares, pixel for pixel, a sprite and
characters drawn in the editors with the picture of a program that imports them.

## Not done

Copying whole sprites or characters in the table, paste with transparency, PNG export.
