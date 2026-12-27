# 0051. CRT effect and full screen of the emulated screen

## Decision

### CRT effect (`crt.rs`, `crt.wgsl`)

- **Off by default**, set in Settings ▸ Emulator ▸ Screen and kept in `[crt]` of `c64.toml`: darkness
  of the gaps between the lines, width of the beam, curvature, color bleed, each in percent. The change is shown
  live behind the Settings window. There is no menu entry: one place per command.
- **Computed by the graphics card**, in a paint callback of egui (eframe draws with wgpu). The
  picture of the machine is sent as it is and the shader works on each pixel of the display, so that
  the lines are exact at any size.
- **Only the display changes**: PNG captures, GIF videos, thumbnails of snapshots and comparisons
  with VICE use the frame of the machine, which the effect never touches.
- **Lines drawn as light**: each raster line has a Gaussian profile, mixed in linear light, thicker
  for a brighter color. What a pixel of the display covers is added to its thickness: on a small
  panel the lines melt into the plain picture instead of making a moire pattern. They show from
  about two pixels of the display per line.
- **Color bleed as a composite signal makes it**: the brightness stays sharp, the color is smeared
  sideways and comes a little late, to the right. Black and white text is unchanged. Not on the 80
  columns of the C128, which go to the monitor as RGBI.
- **Few reads for each pixel**: three lines, one filtered read each, and six more with the bleed. The ignored test `crt_speed`
  measures a frame on the graphics card of the computer.
- **Curvature that hides nothing**: the middle of each edge stays in place and the corners are drawn
  inwards. The same formula places the pointer (`Crt::picture_pos`), so that the light pen, the mouse
  and the paddles stay exact.
- **Both screens** have it: VIC-II or TED, and the 80 columns of the C128. Not the full raster of
  "Show the beam position", where the exact pixels matter.

### Full screen of the emulated screen (`emu_ui/full_screen.rs`)

- View ▸ Emulated screen in full screen, Ctrl+Shift+M (as in monitor), beside the full screen of the
  whole IDE (decision 0042). The main window goes full screen and draws only the picture, with its
  proportions; a second window would be placed by the compositor on Wayland.
- **The keyboard goes to the machine**, Escape included (RUN/STOP). The ways out: the same keys, or
  Ctrl+Shift+Enter, both read before the machine, and a button at the top of the monitor. The button is
  shown for three seconds on arrival and when the mouse moves; when the mouse drives a device of the
  machine, only near the top edge.
- **It ends by itself** when the program stops (breakpoint), when a dialog opens, when the window is
  closed (it would open again in full screen) and when the system takes it out of full screen, where
  winit reports it (not on X11). The IDE comes back as it was, full screen included.
- On a C128, the screen shown is the last one that had the keyboard; the bar offers the other one.

### Proportions of the picture

- **Pixels have the shape they had on a television set**, in the panel as in full screen: on a C64,
  0.94 wide for 1 high in PAL and 0.75 in NTSC (`Timing::pixel_aspect`, from the pixel clock). A
  C64 PAL picture is then 1.32 wide for 1 high and fills a 4:3 monitor.
- **Square pixels** remain in the full raster of "Show the beam position", a view of exact pixels,
  and in PNG captures and videos, which keep the pixels of the machine. The 80 columns of the C128
  keep pixels twice as high as wide.

## Not done

Misaligned colors, phosphor mask and persistence. Scaling by whole
factors only.
