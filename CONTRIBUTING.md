# Contributing

## Issues yes, pull requests no

- **Issues are welcome**: bugs, programs that behave differently on the real machine, ideas,
  mistakes in the documentation or in a translation.
- **Pull requests are not accepted for now.** They will be closed without review. If you have a fix
  in mind, describe it in an issue.

The project is under the [MIT license](LICENSE.md): you are free to build it, change it and keep
your own version.

### A good bug report

- The system, and the version shown in **Help > About Kernal Studio**.
- The machine of the project (C64, C128, C16, Plus/4; PAL or NTSC).
- The steps, what happens, and what should happen. A short source file that shows the problem is
  the best help.
- No ROMs, no copyrighted programs.

## Building

### Dependencies

| System | Needed |
|---|---|
| All | [Rust](https://rustup.rs), latest stable version; Git |
| Linux | A C and C++ compiler, `pkg-config`, and the development files of ALSA and udev |
| Windows | The Visual Studio C++ build tools |
| macOS | The Xcode command line tools (`xcode-select --install`) |

Debian and Ubuntu:

```bash
sudo apt-get install build-essential pkg-config libasound2-dev libudev-dev
```

Fedora and RHEL:

```bash
sudo dnf install gcc gcc-c++ make pkgconf-pkg-config alsa-lib-devel systemd-devel
```

### Build and run

```bash
git clone https://github.com/Kernal-Studio/kernal-studio.git
```

```bash
cd kernal-studio
```

```bash
cargo run --release -p c64-ide
```

A project folder can be given at the end: `cargo run --release -p c64-ide -- path/to/project`. The
program itself is `target/release/c64-ide`.

To run programs in the emulator, give the ROMs in File > Settings. They are not in the repository.

### Install from the sources (Linux)

```bash
packaging/linux/install.sh
```

Builds `kernal-studio`, then installs it with its launcher, icon and metadata in `~/.local`. As
root it installs in `/usr/local` and does not build: build first, as your user. Options:
`--prefix DIR`, `--no-build`, `--docs DIR`, `--uninstall`.

### Packages

Each one is made on its own system, in `target/package/`:

| Package | Command | Also needed |
|---|---|---|
| Linux `.AppImage` | `packaging/linux/appimage/package.sh` | Docker (the build runs in a container) |
| Windows `.zip` | `packaging\windows\package.ps1` | |
| macOS `.dmg` | `packaging/macos/package.sh` | |

`--docs DIR` (`-Docs DIR` on Windows) adds a folder of documentation packs. Branches and releases are
explained in [decision 0004](docs/decisions/0004-versions-and-releases.md).

## Branches

`master` is the published version, `develop` the next one. Work is done in a branch made from
`develop` and comes back to it by a pull request. To have Git refuse direct commits and pushes on
these two branches, once per clone:

```bash
git config core.hooksPath .githooks
```

## Tests

```bash
cargo test --workspace
```

```bash
cargo clippy --workspace --all-targets -- -D warnings
```

```bash
cargo fmt --all --check
```

After a change of the dependencies, also `cargo deny check`
([cargo-deny](https://github.com/EmbarkStudios/cargo-deny),
[decision 0053](docs/decisions/0053-dependencies.md)).

The VIC-II, CIA, snapshot and 6502 tests need no Commodore ROM: clone
[test-resources](https://github.com/Kernal-Studio/test-resources) next to this repository, and they
run with Open ROMs, as in the CI.

Many other tests need files that are not in the repository. **A test that lacks one prints `SKIPPED` and
passes.** To run them, copy [c64.example.toml](c64.example.toml) to `c64.toml` at the root of the
repository (it is not versioned) and set the paths:

| For | Needed |
|---|---|
| Emulator tests | The ROMs |
| Kick Assembler tests, test programs | Java and Kick Assembler 5.25 |
| CPU test, reference pictures, drive and cartridge tests | The [test-resources](https://github.com/Kernal-Studio/test-resources) repository |
| Comparison with a reference emulator | VICE 3.9 (`x64sc`, `xplus4`) |
| Documentation packs | The [docs](https://github.com/Kernal-Studio/docs) repository, cloned as `docs` next to this one |

```bash
cargo test -p c64-tests -- --nocapture 2>&1 | grep -E 'SKIPPED|test result'
```

## Finding your way

- [docs/architecture.md](docs/architecture.md): the crates and the rules they follow.
- [docs/decisions/](docs/decisions/README.md): how each part works, and why.
- [docs/fidelity/](docs/fidelity/): how close the emulation of each chip is to the real one.
- [docs/roadmap.md](docs/roadmap.md): what is not done yet.
- [CLAUDE.md](CLAUDE.md) and `.claude/skills/`: conventions, and a map of each domain of the code,
  written for the AI assistant used on the project.

The project is written in English. The texts of the interface go through the `c64-i18n` crate and
are translated in `c64-i18n/locales/`.

### Documentation packs

The manuals read by the application are `.ksdoc` files
([decision 0048](docs/decisions/0048-documentation-packs.md)). Those written for Kernal Studio are
in the [docs](https://github.com/Kernal-Studio/docs) repository. The `ksdoc` tool builds and checks
them:

```bash
cargo run -p c64-docs --bin ksdoc -- help
```

The `convert-documentation` skill helps an AI assistant turn a document of your own into a pack.
Copyrighted manuals must stay on your machine.
