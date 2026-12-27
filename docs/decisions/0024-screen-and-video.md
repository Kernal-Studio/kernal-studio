# 0024. Screen, beam position and video

## Decision

### Beam position

Shown in the vocabulary of the machine: the **raster line** and the **cycle** within it, not a
text column. The full-frame view shows one row per raster line, cycle 0 on the left (504 × 312
pixels in PAL), with the visible picture placed where its pixels are produced: the beam of a
cycle falls exactly on the pixels it draws.

When stopped, `Vic::frame_in_progress` assembles the current frame up to the last cycle and the
previous one beyond it, so that the beam and the picture agree when stepping. While running, the
last complete picture is shown.

The normal screen and the full frame have different proportions: each has its own window, hence
its own size.

### Colors of the C64

The 16 colors are those of **Colodore** (Philip Timmermann), computed from the signals of the
VIC-II, for the screen, the editors, screenshots and videos alike. The window of x64sc 3.9, with its
default settings, is at a mean distance of 15 in RGB, partly since it darkens one line in two; its own
colors depend on settings (brightness, saturation…) that the IDE does not have.

The simplified table found in many tools (light blue `#0088FF`, blue `#0000AA`) is at 52. A picture
made of exactly its colors is recognized when imported (`from_simple_palette`): the nearest color
would turn its cyan into white. The palette of the TED is in decision 0022.

### Video

- **Frames are captured in the emulator thread**: the interface only sees a snapshot at about 60
  Hz and would skip some. Each comes with the sound made since the one before.
- **Encoded in a thread** as frames arrive. The queue has no limit: Star Drift is
  encoded 16 times faster than it runs in the small size, 5 times in the large one. Only a picture
  where every pixel changes at each frame would be too slow, and in the large size only.
- A recording ends when the machine changes its video standard. When the IDE closes, it is
  finalised.
- Videos show the plain picture, without the CRT effect.

**MP4**, H.264 and AAC, is the format to share: every player, browser and site reads it.

- Time of the machine: the time unit is its clock cycle, so that a frame lasts exactly its number
  of cycles. Pausing freezes the video.
- The picture is enlarged 2 or 4 times without smoothing: H.264 stores the colors with half the
  definition of the picture, which at 1:1 would blur them. An even scale also gives the even sizes
  it needs (247 lines on NTSC).
- The quantization is fixed at a low level, with no bitrate to hold: the picture stays sharp and
  its still parts, most of it, cost almost nothing (Star Drift: 1.3 MB a minute). A key
  picture every 100 frames, for players to jump to. BT.709 colors, limited range.
- The sound follows the pictures. Where the machine makes none (warp, rewind), silence takes its
  place; it is corrected when 3 frames away. It is recorded even when the IDE is muted or has no
  sound card (then at 48 kHz). A rate other than 32, 44.1 or 48 kHz is converted to 48.
- H.264 comes from **OpenH264** (BSD), compiled with the IDE: it adds a C++ compiler to the build and
  `libstdc++` to what the program needs on Linux; its licence goes with the packages. AV1 in Rust
  (`rav1e`) was 30 times slower, too slow to follow the emulator. AAC comes from **ruaac**
  (MIT, Rust, no dependency).
- The licence of OpenH264 covers its copyright, not the patents on H.264: Cisco pays their fees
  only for the binaries it distributes itself, not for a copy compiled here.
- The file is written by `mp4.rs`, a few boxes for two tracks, rather than by one more
  dependency. The index is at the end: nothing accumulates in memory, but a file cut short by a crash
  cannot be read.

**Animated GIF**, for pages that take only pictures: exact colors, no sound.

- A frame lasts 2 hundredths of a second. NTSC drops one frame in six, since browsers slow down
  shorter delays.
- A frame identical to the previous one extends its duration; otherwise only the smallest changed
  rectangle is written.

## Not done

WEBM, a maximum duration.
