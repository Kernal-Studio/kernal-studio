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

### GIF video

- **Frames are captured in the emulator thread**: the interface only sees a snapshot at about 60
  Hz and would skip some.
- **Time of the machine**: a frame lasts 2 hundredths of a second. NTSC drops one frame in six,
  since browsers slow down shorter delays. Pausing freezes the video.
- **Encoded in a thread** as frames arrive (`gif` crate), with the exact colors. A frame
  identical to the previous one extends its duration; otherwise only the smallest changed
  rectangle is written.
- A recording ends when the machine changes its video standard. When the IDE closes, it is
  finalised.

## Not done

WEBM or MP4 with sound, scaling, a maximum duration.
