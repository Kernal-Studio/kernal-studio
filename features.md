# Kernal Studio: features

Kernal Studio is a desktop development environment for the Commodore 64, Commodore 128,
Commodore 16 and Plus/4. Write a program, draw its graphics, compose its music, run it and
debug it, all in one application.

**Contents**

- [At a glance](#at-a-glance)
- [Projects and files](#projects-and-files)
- [Code editor](#code-editor)
- [Building programs](#building-programs)
- [Emulated machines](#emulated-machines)
- [Disks, tapes and cartridges](#disks-tapes-and-cartridges)
- [Keyboard, joysticks and other controllers](#keyboard-joysticks-and-other-controllers)
- [Snapshots, rewind and recording](#snapshots-rewind-and-recording)
- [Debugger](#debugger)
- [Sprite, font and bitmap editors](#sprite-font-and-bitmap-editors)
- [Music editor](#music-editor)
- [Git](#git)
- [Documentation and help](#documentation-and-help)
- [Interface and settings](#interface-and-settings)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Systems and requirements](#systems-and-requirements)
- [Current limits](#current-limits)

## At a glance

- Assembly and BASIC, with an assembler included: nothing else to install to build a program.
- One key (F5) to build the program and run it on the emulated machine.
- An accurate emulator, with disk drive, datasette, cartridges, joysticks, mouse and paddles.
- A debugger for assembly **and** BASIC: breakpoints, steps, watches, memory, rewind.
- Editors for sprites, fonts, bitmap pictures and SID music.
- Manuals of the machines and of their chips, in the application.
- Interface and manuals in English and French.

## Projects and files

- **New project**: assembly or BASIC, with a small starter program ready to run.
- **Open any folder** as a project.
- **Recent projects** on the welcome screen and in the File menu. The last project reopens at
  startup with its tabs, split views, cursors and folded blocks.
- **Project settings**: name, main file, assembler, computer (Commodore 64, Commodore 128,
  C16 or Plus/4), memory of the C16, type of disk drive, PAL or NTSC, SID model.
- **Files panel**: create, open, rename, move by drag and drop, delete (to the system trash),
  choose the main file. Renaming or moving a file or a folder updates the imports of the project's
  assembler sources. Files generated from a drawing or a piece of music are grouped under it.
- **Changes made by another program** are noticed, in text files as in sprites, fonts, pictures and
  music: an unmodified file reloads by itself; a modified one lets you choose between the version on disk and yours.
- Nothing is lost by accident: unsaved changes are always pointed out before closing.
- **Recovery after a crash**: unsaved changes are offered when the project is next opened, and
  the crash report is kept for a bug report. If only the emulator crashes, a new machine starts
  with the same settings and breakpoints, without leaving the IDE.

## Code editor

- **Syntax colouring** for assembly (illegal opcodes, 65C02 and C64 DTV included), BASIC V2,
  BASIC 7.0 (C128) and BASIC 3.5 (C16, Plus/4).
- **Tabs and split view**: as many areas as wanted, side by side or one above the other. The
  same file can be shown in several of them.
- **Folding** of indented blocks and of regions (`//region Description` … `//endregion`).
- **Commenting** of the selected lines, and back, with one key.
- **Find and replace** in the file, with match case and whole word, and **in the whole project**,
  with a preview where files and lines can be left out.
- **Completion** while typing: instructions, directives, BASIC keywords of the computer, and the
  labels, constants, macros and functions of the whole project.
- **Go to definition** of a label, constant, macro, function, imported file or BASIC line, and
  go back.
- **Go to line**, with an optional column.
- **Automatic indentation**, indenting and unindenting of several lines, adjustable tab width.
- **Help on hover** for instructions and directives: summary, flags, addressing modes, bytes and
  cycles.
- **From the code to the memory**: Ctrl+Shift+click an address or a name to see it in the Memory
  panel.
- **Margin** with line numbers, breakpoints, the line being executed and the changes since the
  last commit.

## Building programs

- **Build** (F7) or **Build and run** (F5). Files are saved first.
- **Disk, tape and cartridge** made by the build, to distribute the program: D64 and TAP for all the
  machines, CRT that starts by itself on the C64 (Project settings).
- **Compiler output** panel: click an error or a warning to go to its line.
- **Errors and warnings in the editor**: the faulty word is underlined and its line number framed;
  the message shows under the mouse.

### Assembly

- **KernalKompiler**, the included assembler: constants, labels, data, text in several encodings,
  binary and source imports, conditional assembly, illegal opcodes, clear error messages.
- **Kick Assembler**, for projects that need macros, loops and scripts (installed separately).
- **64tass**, for sources in the Turbo Assembler syntax (installed separately): colouring, folding,
  completion, help, breakpoints and exports of the editors follow the assembler of the project.
- **ACME**, for sources in its syntax, `.a` files included (installed separately), with the same help from
  the editor and the debugger. Sources written for its older versions build too.
- What KernalKompiler accepts is also valid for Kick Assembler: a project can move from one to
  the other without rewriting.
- The source can tell which machine and which video standard it is built for.

### BASIC

- BASIC V2, 7.0 or 3.5, according to the computer of the project.
- Lines typed as plain text, with readable control codes such as `{CLR}`, `{DOWN}` or `{F1}`.
- **Checked before running**: syntax, types, missing lines, numbers out of range, program too
  big, keywords hidden in variable names, variables whose names are too much alike, and more.

## Emulated machines

| Machine | What is included |
|---|---|
| **Commodore 64** | PAL and NTSC, down to the cycle: raster effects, open borders, sprite tricks |
| **Commodore 128** | 128 KB, BASIC 7.0, fast mode, 40 and 80-column screens, C64 mode |
| **Commodore 16** | BASIC 3.5, 16, 32 or 64 KB |
| **Plus/4** | BASIC 3.5, 64 KB, built-in programs (with their ROMs) |

- **Sound** of the SID (6581 or 8580) and of the C16 and Plus/4, with volume and mute.
- **Choice of the VIC-II**: original generation or that of the C64C.
- **PAL / NTSC** switch to try a program on the other standard.
- **Warp** mode, as fast as the computer allows.
- **Load a program**: PRG, D64, G64, T64, TAP and CRT files. For a disk or a T64 archive, a list
  shows the programs to choose from.
- Loading from disk or tape at launch is sped up automatically.

## Disks, tapes and cartridges

- **1541 disk drive** that behaves like the real one, fast loaders included: insert, eject and
  save disks, in D64 and G64 formats.
- **1551 disk drive** for the C16 and Plus/4.
- **Datasette**: TAP and T64 files, blank tapes, recording, all the keys of the real one and the
  tape counter; tapes are saved as TAP.
- **Cartridges** (CRT files, C64 and C128): standard 8K, 16K and Ultimax, Simons' BASIC, Ocean,
  Epyx FastLoad, Magic Desk and EasyFlash, which can be written and saved.
- **Freezer cartridges**, with their freeze and reset buttons: Action Replay, Retro Replay, Nordic
  Power, Atomic Power, Final Cartridge I and III, KCS Power, Super Snapshot V5 and Freeze Frame.

What a program writes on a disk, a tape or an EasyFlash is kept in a file only when you save it.

## Keyboard, joysticks and other controllers

- **PC keyboard**: by character, or by position as on the real machine. Any Commodore key can be
  given the PC key of your choice.
- **On-screen keyboard** of the machine, with its graphic symbols, for the keys and combinations
  missing on a PC.
- **Joysticks** on both ports, played with the PC keyboard, a gamepad or the on-screen stick,
  with autofire and, on the C64 and C128, a second button. Keys and gamepad controls are
  configurable. When BASIC waits for a line, the arrows move its cursor instead.
- **1351 mouse, paddles and light pen** (C64 and C128), played with the PC mouse.
- What is plugged into the ports is remembered for each project.

## Snapshots, rewind and recording

- **Rewind**: hold Ctrl+Shift+Backspace to go back up to 10 seconds.
- **Ten quick slots** to save the machine and restore it with one key.
- **Snapshots panel**: the snapshots of the project with their picture; take, restore, rename,
  delete.
- **Snapshot files**, including the VICE format (`.vsf`, C64 only) to read and write.
- **CRT effect** for the look of a tube monitor: scanlines, beam width, curvature and color bleed,
  adjustable in the settings. Screenshots and videos keep the plain picture.
- **Full screen** of the emulated screen alone.
- **Screenshot** as PNG.
- **Video** of the screen with its sound, as MP4 (H.264 and AAC), 768 × 544 or 1536 × 1088; or as
  an animated GIF, without sound.

## Debugger

### Running step by step

- Run, pause, stop, step into, step over, step out, run to the cursor, choose the next
  statement (assembly).
- The editor follows the program and highlights the current line.
- **BASIC too**: breakpoints and steps, line by line.

### Breakpoints

- On a **source line**, an **address**, or a **memory** area (when it is read, written, or both).
- With an optional **condition** and a number of passes to ignore; the hits are counted.
- Kept with the project.

### Panels

- **Processor**: registers and flags, which can be changed while paused.
- **Disassembly**, **Stack**, and **Processor port and banking**.
- **Memory**: as seen by the processor or the RAM itself, editable while paused, with text in
  screen codes, PETSCII or ASCII, changes highlighted, and, on the C64 and C128, the documented
  zones of the C64 in colour with an explanation on hover.
- **Watches**: values, series of bytes, expressions or BASIC variables.
- **Execution history**: the last 1,000 instructions.
- **SID voices**: notes, waveforms, envelopes, filter and an oscilloscope per voice.
- **VIC-II memory**: the sprites, characters, bitmap and screen being used.
- **TED**: display, timers and sound of the C16 and Plus/4.
- **Position of the beam** on the screen while paused.
- **1541 debugger**: processor, disassembly, memory, breakpoints and steps in the disk drive.

### Calculator

- Hexadecimal, decimal, octal and binary at the same time, 8 to 64 bits, signed or not, with
  logic operations, shifts, rotations and clickable bits.

## Sprite, font and bitmap editors

They open in tabs like any other file. They export ready-to-use assembly source and binary
data, automatically at each save if wanted.
The exported files are renamed, moved and deleted with their picture or music.

### Sprites

- High resolution or multicolour, as many sprites as needed in a file.
- Draw, select, copy, cut and paste (also between sprites, characters and files), invert, mirror
  and shift.
- Animated preview, with double width and height.
- Import from binary files and PNG pictures.

### Fonts

- 1 to 256 characters, high resolution or multicolour, with the same drawing tools.
- Table of the characters and preview of a text of your own.
- Import from binary files, `.64c`, PNG pictures and the characters of the C64.

### Bitmap pictures

- 320 × 200 high-resolution pictures, two colours per 8 × 8 cell, or 160 × 200 multicolour ones,
  three colours per cell and a common background, with a choice of what happens when a cell gets
  too many colours. A picture can be converted from one mode to the other.
- Pen of several sizes, line, rectangle, ellipse, fill, dithering, selection, mirror, zoom up to
  ×32, undo and redo.
- Import from Art Studio, Doodle, Koala Painter and PNG; export to Art Studio, Koala Painter and
  PNG.

## Music editor

- **Three-voice SID tracker**: patterns, up to 16 songs per file, 31 instruments and 32 sound
  effects to play over the music.
- **Notes played on the PC keyboard**, laid out as a piano, heard as you type.
- **Instruments**: envelope, waveforms, pulse width, vibrato, filter, arpeggios. Six are ready to
  use: lead, bass, arpeggio, kick, snare and hi-hat.
- **Effects**: slides, glide, envelope, filter, volume and speed.
- Copy, paste and transpose blocks of notes.
- Listen from the start or from the cursor, mute a voice, edit while the music plays.
- PAL or NTSC, with a music player that keeps the pitch and the tempo on the other standard.
- **Export** with its player, ready to be called by your program, or as a `.sid` file.
- **Play `.sid` files**; those exported by Kernal Studio can be reopened as music and edited.

## Git

- Create a repository, create and switch branches.
- Choose the files to commit, commit, push; number of commits ahead and behind.
- Changed files are coloured in the Files panel and in the tabs.
- Changes are shown in the margin of the editor; a click shows the former text and can bring it
  back.

## Documentation and help

- **Manuals in tabs**, next to the code, with contents, links, search and history.
- **F1** on an instruction or a directive opens its page.
- **Available manuals**, free, in English and French: Kernal Studio itself, BASIC V2, KernalKompiler, C64 memory map,
  VIC-II, SID, CIA, KERNAL routines, peripherals and file formats, character sets, Commodore 128,
  C16 and Plus/4, 6510, 65C02 and DTV instructions, Kick Assembler,
  64tass and ACME directives.
- **Download and update** them from the settings, or **import** documentation packs of your own.

## Interface and settings

- **Search everywhere** (Ctrl+Space): one box for the commands, the code of the project and the
  documentation.
- **Panels** docked on the left, on the right or at the bottom, or in their own window. Only those
  that make sense for the machine are offered.
- **Two layouts**, Editing and Debugging, switched automatically when a program starts and stops.
- **Dark or light** interface with an accent colour of your choice; editor themes to customise,
  save and import.
- Choice of the **fonts** of the editor and of the documentation.
- **Toolbar** whose groups can be shown or hidden, **full screen**, menus in the title bar.
- **Updates** installed from Help > About Kernal Studio, with an optional check at each start.
- **English or French**, following the system or chosen in the settings.

## Keyboard shortcuts

On macOS, Cmd replaces Ctrl, except in Ctrl+Space and Ctrl+Tab.

### Files and editing

| Keys | Action |
|---|---|
| Ctrl+O | Open a project |
| Ctrl+N | New file |
| Ctrl+S / Ctrl+Shift+S | Save / save all |
| Ctrl+W | Close the tab |
| Ctrl+Tab / Ctrl+Shift+Tab | Next / previous tab |
| Ctrl+F / Ctrl+H | Find / replace |
| F3 / Shift+F3 | Next / previous result |
| Ctrl+Shift+F / Ctrl+Shift+H | Find / replace in the project |
| Ctrl+G | Go to line |
| Ctrl+Shift+K | Comment or uncomment lines |
| Ctrl+Shift+Space | Suggest words |
| F2 or Ctrl+click / Alt+Left | Go to definition / go back |
| Ctrl+Shift+click | Show the address in the Memory panel |
| F4 / Shift+F4 / Ctrl+F4 | Fold or unfold the block / fold all / unfold all |
| Ctrl+Z / Ctrl+Y or Ctrl+Shift+Z | Undo / redo, also in the sprite, font, bitmap and music editors |

### Building and debugging

| Keys | Action |
|---|---|
| F5 / F7 | Build and run / build |
| F8 / Shift+F8 | Run or pause / stop |
| F9 | Set or remove a breakpoint |
| F10 / F11 / Shift+F11 | Step over / into / out |
| Ctrl+F10 | Run to the cursor |
| Ctrl+Shift+F10 | Set the next statement |
| Ctrl+Shift+F9 / Ctrl+Shift+F11 | Step over / into in the 1541 |

### Snapshots

| Keys | Action |
|---|---|
| Shift+F12 / F12 | Save to / restore the current slot |
| Ctrl+Shift+0 … 9 | Choose the slot |
| Ctrl+Shift+Backspace (held) | Rewind |

### General

| Keys | Action |
|---|---|
| Ctrl+Space | Search everywhere |
| F1 | Documentation |
| F6 | Calculator |
| Ctrl+, | Settings |
| Ctrl+plus / Ctrl+minus / Ctrl+0 | Larger / smaller / normal text |
| Ctrl+Shift+Enter | Full screen |
| Ctrl+Shift+M | Emulated screen in full screen, and back |

## Systems and requirements

- **Linux**: installation script, or AppImage (a single file, nothing to install), which can add itself to
  the applications menu.
- **Files** opened from the file manager (Linux) or the command line: programs, disks, tapes and
  cartridges run in the emulator, sources and assets open in the editor, in their project.
- **Windows** and **macOS**: packages exist but have not been tried on real machines yet.
- **ROMs of the machines**: not supplied. Give the location of yours in the settings.
- **Optional**: Java and Kick Assembler, 64tass or ACME, for the projects that use them; Git, for the
  Git panel.

## Current limits

- **C16 and Plus/4**: effects that change the display in the middle of a line are not shown.
- **C128**: no CP/M and no 1571 drive.
- **Disk drive**: one only, as device 8.
- **Cartridges**: a few freezers are not supported (Super Snapshot V4, Final Cartridge Plus,
  Expert, Magic Formel).
- **Git**: no pull or merge.
