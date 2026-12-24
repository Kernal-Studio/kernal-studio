# 0046. Hires bitmap editor

## Context

An editor of 320 × 200 hires pictures in the manner of HermIRES, treated like the other assets
(decision 0045).

## Decision

### File and exports

- `.bitmap`: `border`, `colors` (25 rows of 40 bytes, set pixels in the high nibble) and
  `pixels` (200 lines of 40 bytes, top to bottom, so that a version comparison shows the lines
  that changed).
- `.bin`: 8000 bytes of pixels in the order of the VIC-II, 1000 of colors, the border. `.asm`:
  the same with labels. The program places the import at a multiple of $2000 and copies the
  colors to its screen memory.
- **Export picture…** writes Art Studio or PNG. **Import…** reads Art Studio, Doodle, the `.bin`
  and PNG: each cell takes the pair of C64 colors with the least error.

### Two colors per cell, always

The picture is kept in the layout of the machine, so a file can always be shown by a C64. All
the pixels painted in a cell by one movement are considered together. When a third color would
be left, a rule applies, chosen in the editor:

- **refused**: the third color is not painted;
- **uses those of the cell**: colors 1 and 2 paint the two colors of the cell;
- **replaces the less used** (default): the color with the fewest pixels becomes the new one.

The rule applies to pasting, mirroring and erasing too. Snap to cells keeps areas on the 8 × 8
cells, where the colors are exact.

### Tools

- Left button color 1, right button color 2. Pen, line, rectangle, ellipse, fill, dithering. A
  shape is shown as it will be painted while it is dragged; Shift constrains it.
- The wheel zooms around the pointer, the middle button and the arrows move the view.
- Keys 0-9 and A-F choose a color, by the place of the digits for AZERTY. Function keys stay
  those of the IDE.
- Undo and redo, 100 steps, one per stroke.

## Not done

Multicolor (Koala), FLI and AFLI pictures; HermIRES's `.hbm`; other palettes; paste with
transparency; rotation.
