# 0046. Bitmap editor

## Context

An editor of pictures, hires (320 × 200) in the manner of HermIRES and multicolor (160 × 200),
treated like the other assets (decision 0045).

## Decision

### File and exports

- `.bitmap`: `border`, `colors` (25 rows of 40 bytes, set pixels in the high nibble) and
  `pixels` (200 lines of 40 bytes, top to bottom, so that a version comparison shows the lines
  that changed). In multicolor also `multicolor = true`, `background` and `color_ram` (25 rows of
  40 bytes); a hires file has none of these keys.
- `.bin`: 8000 bytes of pixels in the order of the VIC-II, 1000 of colors, the border. `.asm`:
  the same with labels. The program places the import at a multiple of $2000 and copies the
  colors to its screen memory.
- In multicolor, `.bin`: pixels, screen memory, color RAM (1000), background, border: 10,002 bytes.
  The `.asm` adds the labels `_background` and `_color_ram`; the program copies the latter to $D800.
- **Export picture…** writes PNG (320 × 200 in both modes) and the file of a drawing program: Art
  Studio in hires, Koala Painter in multicolor (without the border, which it does not have).
- **Import…** reads Art Studio, Doodle, Koala Painter, Advanced Art Studio and the `.bin`, told apart
  by size and load address; the picture takes the mode of the file.
- A PNG keeps the mode of the picture: each cell takes the C64 colors with the least error, two, or
  three and the background. The background is the one that leaves the least error in the whole
  picture. A PNG of 160 pixels or fewer across gives one pixel each, a wider one two pixels each.

### Never more colors than the C64 shows

The picture is kept in the layout of the machine, so a file can always be shown by a C64. All
the pixels painted in a cell by one movement are considered together. When a third color (in
multicolor, a fourth beside the background) would be left, a rule applies, chosen in the editor:

- **refused**: the third color is not painted;
- **uses those of the cell**: colors 1 and 2 paint the two colors of the cell; in multicolor, the
  nearest color of the cell is painted;
- **replaces the less used** (default): the color with the fewest pixels becomes the new one, never
  the background.

The rule applies to pasting, mirroring and erasing too. Snap to cells keeps areas on the 8 × 8
cells, where the colors are exact.

### Multicolor

- **Multicolor** converts the drawing, as one undo step: two pixels become a wide one (the rarer
  color of the cell, so that thin lines remain); the other way, each cell keeps its two best colors.
- The background is a register: changing it changes all its pixels, in every cell.
- The tools work on wide pixels, but shapes, pen and Shift follow the screen: a circle is round. An
  area copied from the other mode keeps its size on the screen.

### Tools

- Left button color 1, right button color 2. Pen, line, rectangle, ellipse, fill, dithering. A
  shape is shown as it will be painted while it is dragged; Shift constrains it.
- The wheel zooms around the pointer, the middle button and the arrows move the view.
- Keys 0-9 and A-F choose a color, by the place of the digits for AZERTY. Function keys stay
  those of the IDE.
- Undo and redo, 100 steps, one per stroke.

## Not done

FLI and AFLI pictures; HermIRES's `.hbm`; compressed Koala files; other palettes; paste with
transparency; rotation.
