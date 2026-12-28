# Design decisions

How Kernal Studio works and why, one record per subject. A record describes the current state: when
a choice changes, its record is rewritten in the same change. A new subject gets the next number.

## Project

- [0001. The project is called Kernal Studio](0001-name-and-identifiers.md)
- [0002. English project, translated interface](0002-english-and-translations.md)
- [0003. Linux, Windows and macOS](0003-platforms-and-packages.md)
- [0004. Version numbers, About window and releases](0004-versions-and-releases.md)
- [0053. Watching the dependencies](0053-dependencies.md)
- [0005. Settings and `c64.toml`](0005-settings.md)
- [0006. Projects and the `.c64/` folder](0006-projects.md)
- [0054. Tests of the interface and coverage](0054-tests-of-the-interface.md)
- [0055. Continuous integration and its build cache](0055-continuous-integration.md)

## Emulation

- [0007. 6510 execution model and emulator thread](0007-cpu-and-emulator-thread.md)
- [0008. Cycle-exact VIC-II](0008-vic-ii.md)
- [0009. Cycle-exact CIA](0009-cia.md)
- [0010. SID](0010-sid.md)
- [0011. PAL and NTSC](0011-pal-and-ntsc.md)
- [0012. Fidelity measured against VICE](0012-comparison-with-vice.md)
- [0013. Warp mode](0013-warp.md)
- [0014. Snapshots and rewind](0014-snapshots-and-rewind.md)
- [0015. Keyboard](0015-keyboard.md)
- [0016. Control ports: joysticks, mouse, paddles, light pen](0016-control-ports.md)
- [0017. Running a program](0017-running-programs.md)
- [0018. 1541 drive](0018-1541-drive.md)
- [0019. Datasette](0019-datasette.md)
- [0020. CRT cartridges](0020-cartridges.md)
- [0021. Commodore 128](0021-c128.md)
- [0022. Commodore 16 and Plus/4](0022-c16-and-plus4.md)
- [0023. 1551 parallel drive](0023-1551-drive.md)
- [0024. Screen, beam position and video](0024-screen-and-video.md)
- [0051. CRT effect and full screen of the emulated screen](0051-crt-effect-and-full-screen.md)

## Building programs

- [0025. Kick Assembler](0025-kickass.md)
- [0026. KernalKompiler, the built-in assembler](0026-kernalkompiler.md)
- [0027. BASIC programs](0027-basic-programs.md)
- [0056. 64tass](0056-64tass.md)
- [0057. ACME](0057-acme.md)
- [0028. Disk, tape and cartridge made by the build](0028-disk-tape-and-cartridge-builds.md)

## Debugger

- [0029. Breakpoints, stepping and expressions](0029-breakpoints-and-stepping.md)
- [0030. Symbols in the debugger](0030-symbols.md)
- [0031. Memory view](0031-memory-view.md)
- [0032. "VIC-II memory" panel](0032-vic-ii-memory-panel.md)
- [0033. 1541 debugger](0033-1541-debugger.md)

## Editor

- [0034. Code editor](0034-code-editor.md)
- [0035. Code folding](0035-code-folding.md)
- [0036. Links from the code: definitions and memory](0036-definitions-and-memory-links.md)
- [0037. One search box](0037-search-everywhere.md)
- [0038. Files changed outside, renamed or deleted](0038-files-changed-and-renamed.md)
- [0039. Git integration](0039-git.md)
- [0040. Split view and session](0040-split-view-and-session.md)
- [0050. Recovery after a crash](0050-recovery-after-a-crash.md)
- [0052. Words suggested while typing](0052-completion.md)

## Interface

- [0041. Panels, side bars and layouts](0041-panels-and-layouts.md)
- [0042. Windows and title bar](0042-windows-and-title-bar.md)
- [0043. Look: palette, accent, editor themes and fonts](0043-look-and-fonts.md)
- [0044. Icons are SVG files](0044-icons.md)

## Graphics and music

- [0045. Sprite and font editors](0045-sprite-and-font-editors.md)
- [0046. Bitmap editor](0046-bitmap-editor.md)
- [0047. SID tracker](0047-music-editor.md)

## Documentation

- [0048. Documentation packs](0048-documentation-packs.md)
- [0049. Documentation in tabs](0049-documentation-tabs.md)
