# 0001. The project is called Kernal Studio

## Context

The name nods to the operating system of the C64, spelled "KERNAL" after a typo that went down
in history. It must not be confused with IDE64, a well-known cartridge that connects a disk to
the C64.

## Decision

- **Displayed name**: "Kernal Studio" (window title, launcher, metadata, documentation).
- **Technical identifier**: `kernal-studio`. It names the installed program, the window's app_id
  and `StartupWMClass`, the `.desktop` launcher, the icon, the AppStream metadata, the
  configuration folder and the data folder of eframe.
- **The crates are named after what they contain**, not after the product: `c64-core`,
  `c64-debug`, `c64-toolchain`, `c64-docs`, `c64-i18n`, `c64-ide`. The compiled binary is
  `target/release/c64-ide`; the packages install it as `kernal-studio`.
- Snapshots carry the signature `KRNLSNAP`, projects keep their settings in `.c64/`.
