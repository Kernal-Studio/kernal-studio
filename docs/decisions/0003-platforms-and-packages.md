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

### Licences of the code in the packages

MIT, BSD, Apache-2.0 and most licences of the crates ask to keep their text and copyright notices
with the program. Each package has them next to the licence of OpenH264, in
`usr/share/licenses/kernal-studio` (AppImage), `licenses` (Windows) and `Contents/Resources/licenses`
(macOS):

- `RustCrates.txt`: the crates linked for this system, the fonts of egui included, each text once;
- `RustStandardLibrary.html`: the notices of the standard library, delivered with Rust. Those of
  AlmaLinux leave out the crates this library contains: the script takes them from `rust-src`.

- **Written while packaging**, by `packaging/notices.py`, not versioned: the list follows `Cargo.lock`,
  the system and the version of Rust. Procedural macros and build dependencies are left out: they are
  not in the program.
- **A crate without its licence stops the packaging**, and before that the CI of the pull request,
  which checks the three systems. The texts found must be those the SPDX expression of the crate asks
  for: a file that only names a licence is not enough.
- **Some crates are published without their licence** (egui, objc2, accesskit…): the texts come from their
  repositories and are in `packaging/notices/`. `dispatch` (macOS) and the Rust code of `openh264` have
  none there either: the standard text is used, preceded by a sentence that says so, without
  inventing a copyright line.
- **A script rather than `cargo about`**: for a crate without a licence file, `cargo about` uses a generic
  text without the names of the authors, and it would be one more program to install in the
  AppImage container and on the three runners. The script only needs Python.
- `packaging/linux/install.sh` installs a program built on the same machine from its sources: nothing is
  distributed, so it does not install these files.

### Licences of the system libraries in the AppImage

- **One folder per package of AlmaLinux** in `usr/share/licenses`, filled by `build.sh`. `rpm -q
  --licensefiles` is not enough: the X libraries mark their `COPYING` as documentation, and libstdc++,
  libxkbcommon-x11 and libX11-xcb leave theirs to another package of the same sources (libgcc,
  libxkbcommon, libX11-common). libxcb has none in AlmaLinux: the text of its sources is in
  `packaging/linux/appimage/licenses`.
- **A library without a licence stops the packaging**, instead of being left out silently.
- **The static runtime contains other projects**: libfuse (LGPL 2.1), squashfuse, zstd, zlib, musl and
  mimalloc, which its own list leaves out. Their texts, from the sources of the versions it was built
  with, are in `licenses/runtime-<version>` and go to `usr/share/licenses/appimage-runtime`. A new
  version of the runtime stops the packaging until its folder exists.

### CI and releases

- `.github/workflows/manual.yml`: what a pull request makes out of date in the manual, as a warning
- `.github/workflows/ci.yml`: clippy, tests and licences of the crates on the three systems, for each
  pull request or by hand. The ROMs and KickAss are not there: the tests that
  need them are skipped.
- `.github/workflows/release.yml` attaches the three packages to the release (decision
  0004).

### Linux: the AppImage in the applications menu

- The AppImage writes its launcher and its icon in `~/.local/share` itself, with the file types (`launcher.rs`), from the
  template of `packaging/linux`: install.sh is only for a program built from the sources.
- **Nothing without a yes**: a question at the first start, whatever the answer never asked again
  (`[ide] offer_launcher = false`), then File > Settings > Applications menu, shown only in an AppImage.
- The launcher has the key `X-KernalStudio-AppImage`, the path of its AppImage. At each start it is
  written again if the AppImage was moved (the path no longer exists) or updated
  (`X-KernalStudio-Version`). A launcher without this key (install.sh, or by hand), or of another
  AppImage that still exists, is only replaced when asked.
- `TryExec` is the AppImage: once it is deleted, desktops hide the launcher.

### Linux: file types

- `kernal-studio-mime.xml` declares the types the systems do not know, `MimeType=` of the launcher all
  those the IDE opens. Both come with install.sh and with the launcher of the AppImage.
- **No default program is written**: `mimeapps.list` belongs to the user. For a type without a
  default program, the desktop may take Kernal Studio.
- **Not `.crt`**: it is also the extension of the security certificates, and a rule strong enough to
  recognise the cartridges would take the certificates. They open from "Open with" or the IDE.
- A file given at startup (`IdeApp::open_argument`) opens in its project, the nearest folder above it
  with a `.c64` folder; its own folder does not become one. A program, a disk, a tape or a cartridge
  runs in the emulator. Each file starts an IDE: one already open does not receive it.

## Checked

The AppImage shows its window under Xvfb in containers of Debian 12 and 13, Ubuntu 22.04, 24.04
and 26.04, AlmaLinux 9, Fedora 45, openSUSE Tumbleweed and Arch Linux, and starts under Wayland
on AlmaLinux 10 and Fedora 45.

The application runs well on a real Mac (reported in December 2026, without the detail of each point
listed below for Windows).

## Limits

- `wayland-protocols-plasma`, brought by winit on Linux, is published under the MIT licence, but the
  protocol file winit uses in it (`blur.xml`) is under the LGPL 2.1 or later. The AppImage has this file
  and the text of the LGPL in `RustCrates.txt`.
- The Windows package has not been tried on a real machine. To check there: start
  from the desktop, display, sound, gamepads, file dialogs, trash, AZERTY keyboard and fire key,
  builds in a folder with spaces and accents, clickable errors and breakpoints, Git without
  flashing consoles, settings kept after a restart, updating from the About window (decision 0004).
- Distributions without glibc (Alpine) are not supported. Without FUSE (containers), the
  AppImage runs with `--appimage-extract-and-run`.
- The AppImage script accepts aarch64 on such a machine; not tried.
