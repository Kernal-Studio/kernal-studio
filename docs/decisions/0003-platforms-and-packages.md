# 0003. Linux, Windows and macOS

## Decision

### Differences between systems

- **`c64_toolchain::system`** holds the differences when running programs:
  - `command` starts Java, Git and VICE without a console window on Windows;
  - on macOS, programs are also looked for in the Homebrew folders, before the PATH: an
    application started from the Finder gets a minimal PATH, and `/usr/bin/java` exists even
    when no Java is installed;
  - `canonicalize` (crate `dunce`) avoids the `\\?\` paths of Windows, which other programs may
    not understand.
- **Keyboard**: shortcuts use Cmd on macOS. The fire button of the keyboard joystick is right
  Option there, most Mac keyboards having no right Ctrl.
- **Line ends**: `.gitattributes` keeps LF everywhere, including in Git for Windows.
- **Documentation packs installed with the program**: `<prefix>/share/kernal-studio/doc` on
  Linux, `doc` next to the program on Windows, `Contents/Resources/doc` on macOS.
- Configuration folders are in decision 0005.

### Linux: installation script

`packaging/linux/install.sh` installs the program, the launcher (full path in `Exec=`), the SVG
icon and the AppStream metadata in `~/.local`, after a release build, or in `/usr/local` as
root. As root it does not build, so as not to leave root-owned files in `target/`. It honours
`DESTDIR`, refreshes the desktop caches, and copies the `c64.toml` of the repository to the
user's configuration folder if there is none. Uninstalling keeps the configuration.

### Linux: AppImage

- **Built in an AlmaLinux 9 container** (`packaging/linux/appimage/`), whose glibc 2.34 is the
  oldest of the targets: RHEL 9, Debian 12, Ubuntu 22.04 and later versions. A program built on
  a recent distribution does not start on one with an older glibc. Docker is the only
  requirement, and the result does not depend on the distribution of the developer. Rust comes
  from the signed packages of AlmaLinux.
- **Static AppImage runtime** (`AppImage/type2-runtime`), fixed by version and SHA-256. It does
  not need libfuse2, which recent distributions do not install.
- **No linuxdeploy or appimagetool**: the program links to few libraries, so the script lays out
  the folder and appends a squashfs image to the runtime, which is all the format asks for.
- **System libraries first.** The ones missing from some installations (libxkbcommon-x11,
  libXcursor, libasound, libstdc++…) are in the AppImage as a fallback: `AppRun` adds to `LD_LIBRARY_PATH`
  only the groups the system lacks. Always preferring bundled copies would risk conflicts with
  the graphics drivers and the sound server, and would leak into Java and Git. The OpenGL and
  Vulkan drivers, libX11, libxcb and libwayland-client are never included.

### Windows and macOS

- `packaging/windows/package.ps1` makes a `.zip` (x86_64), `packaging/macos/package.sh` a `.dmg`
  (Apple Silicon). Icons are made from the SVG by `packaging/make-icons.py`.
- **No paid signature**: the Mac application only has an ad hoc signature. Both systems warn at
  the first start.

### CI and releases

- `.github/workflows/manual.yml`: what a pull request makes out of date in the manual, as a warning
- `.github/workflows/ci.yml`: clippy and tests on the three systems, for each pull request
  or by hand. The ROMs and KickAss are not there: the tests that
  need them are skipped.
- `.github/workflows/release.yml` attaches the three packages to the release (decision
  0004).

## Checked

The AppImage shows its window under Xvfb in containers of Debian 12 and 13, Ubuntu 22.04, 24.04
and 26.04, AlmaLinux 9, Fedora 45, openSUSE Tumbleweed and Arch Linux, and starts under Wayland
on AlmaLinux 10 and Fedora 45.

## Limits

- The Windows and macOS packages have not been tried on real machines. To check there: start
  from the desktop, display, sound, gamepads, file dialogs, trash, AZERTY keyboard and fire key,
  builds in a folder with spaces and accents, clickable errors and breakpoints, Git without
  flashing consoles, settings kept after a restart, updating from the About window (decision 0004).
- Distributions without glibc (Alpine) are not supported. Without FUSE (containers), the
  AppImage runs with `--appimage-extract-and-run`. It does not add itself to the applications
  menu.
- The AppImage script accepts aarch64 on such a machine; not tried.
