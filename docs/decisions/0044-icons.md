# 0044. Icons are SVG files

## Decision

- **Each icon is an SVG file** of `assets/icons/` (view box `0 0 100 100`), embedded in the
  executable. Any SVG editor can change it.
- **Never a font glyph.** A Unicode symbol depends on the fonts present, sits off-centre in a
  button and does not match the weight of the other icons. `no_font_glyph_is_used_as_an_icon`
  scans the sources of `c64-ide` for such characters. Typographic characters inside sentences
  stay text: "File ▸ Settings", arrow keys, "C♯".
- **Rendered with `resvg` at the exact size shown**, in physical pixels, aligned on the pixel
  grid. A large image scaled down by the GPU has jagged edges without mipmaps. Each texture is
  created on first use and kept: `Context::load_texture` sends the image to the GPU every time.
- **Colors**:
  - monochrome icons are drawn in **white** and tinted when painted;
  - icons with several colors are **split in two files**, the neutral parts in white
    (`<name>.svg`) and the colored ones in `<name>-accent.svg`, so that the neutral parts follow
    the palette;
  - fully colored icons are tinted white, and only faded when disabled.
- Drawings stay inside the view box, line widths included; tests check it, and that every file
  is valid and embedded.
- `icons::Icon` lists the toolbar and panel icons, `icons::Symbol` the small pictures. A new
  picture needs a file and a variant.

### Application icon

`assets/icons/kernal-studio.svg`: five separate bars of different lengths and indents, like
lines of code, on a plain blue square. It stays readable at 16 pixels, its bars being on whole
pixels at 16, 32 and 48. The bars must stay separate: touching rainbow stripes are the trademark
of Polaroid. The monitor (`monitor.svg`) is the picture of the About window.
`packaging/make-icons.py` makes the other formats.
