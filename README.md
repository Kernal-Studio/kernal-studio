# Kernal Studio

> [!IMPORTANT]
> **The emulator in Kernal Studio was generated entirely by AI.** All of its adjustments and
> fine-tuning were made by comparing its results with those of
> [**VICE**](https://vice-emu.sourceforge.io/), the reference emulator for Commodore machines.
>
> It is there to test the programs you write. **To play games or emulate a Commodore, use VICE.**
>
> Above all, **please support the VICE team**. They have done an incredible job, and they did it by
> hand. Without their work, this emulator would not be what it is.

---

Kernal Studio is a desktop application for making programs for the **Commodore 64**, **Commodore
128**, **Commodore 16** and **Plus/4**. Write assembly or BASIC, draw sprites, fonts and pictures,
compose music, then run and debug the result, all in one place.

- **Nothing else to install to build a program**: an assembler is included. Kick Assembler,
  64tass and ACME can be used too.
- **Build and run with one key** (F5) in an accurate emulator, with disk drive, datasette,
  cartridges, joysticks, mouse and paddles.
- **Debugger for assembly and BASIC**: breakpoints, steps, watches, memory, rewind.
- **Editors** for sprites, fonts, bitmap pictures and SID music.
- **Manuals** of the machines and their chips, readable in the application.
- In **English and French**.

The full list is in [features.md](features.md).

## Install

Packages are on the [releases page](https://github.com/Kernal-Studio/kernal-studio/releases).

### Linux

Download the `.AppImage` file, make it executable, then open it:

```bash
chmod +x kernal-studio-*.AppImage
```

It runs on Debian 12, Ubuntu 22.04, Fedora, RHEL 9 and later versions. If it does not start on a
system without FUSE, run it with `--appimage-extract-and-run`.

The first time, it offers to add itself to the applications menu; **File > Settings > Applications
menu** changes this later. The file manager then offers Kernal Studio for the programs, disks, tapes,
sources, sprites, fonts, bitmaps and music.

### Windows

Unpack the `.zip` and run `kernal-studio.exe`. The program is not signed, so Windows shows a
warning at the first start: choose **More info**, then **Run anyway**.

### macOS

Open the `.dmg` and drag Kernal Studio to Applications. The program is not signed: after the first
attempt to open it, go to **System Settings > Privacy & Security** and choose **Open Anyway**.

Shortcuts use Cmd instead of Ctrl. The function keys may need Fn, and macOS keeps F11 (step into)
for itself until that shortcut is turned off in System Settings > Keyboard.

> The Windows and macOS packages have not been tried on real machines yet. Reports are welcome.

### Updates

**Help > About Kernal Studio** checks for a newer version, installs it in place of the current one and
restarts. It can also check at each start. A program built from the sources is updated from the
sources.

## First start

1. **Give the ROMs.** The emulator needs the ROMs of the machine, which are copyrighted and not
   supplied. For the C64: KERNAL, BASIC and character ROMs. Choose the files in **File > Settings**
   (Ctrl+,), section Emulator. The 1541 drive, the C128 and the C16 and Plus/4 have their own ROMs,
   needed only if you use them.
2. **Create a project** from the welcome screen, in assembly or in BASIC. It starts with a small
   program.
3. **Press F5** to build it and run it.
4. **Get the manuals**, free, in **File > Settings > Tools > Documentation**. F1 on an instruction
   opens its page.

To use Kick Assembler, install Java and Kick Assembler, give their location in **File > Settings >
Tools > Assembler**, and choose it in **Project > Project settings**. 64tass and ACME work the same
way; their location is only needed when the system does not find them.

## Your files

- A project is a folder. Its settings are in its `.c64/` subfolder.
- The settings of the application are in `c64.toml`, in this folder:

  | System | Folder |
  |---|---|
  | Linux | `~/.config/kernal-studio` |
  | Windows | `%APPDATA%\kernal-studio` |
  | macOS | `~/Library/Application Support/kernal-studio` |

## Help and bug reports

Found a bug, or missing something? [Open an issue](https://github.com/Kernal-Studio/kernal-studio/issues).
For a bug, give your system, the version (**Help > About Kernal Studio**) and the steps that lead to
it. Please do not attach ROMs or copyrighted programs.

To build the application yourself, see [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE.md). The ROMs, Kick Assembler, 64tass, ACME and the original manuals belong to their owners and are
not part of Kernal Studio.
