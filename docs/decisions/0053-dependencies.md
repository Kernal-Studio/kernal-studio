# 0053. Watching the dependencies

## Decision

`Cargo.lock` holds more than 500 crates, most of them brought by egui. Three things are watched:

| What | How | When |
|---|---|---|
| Known vulnerabilities, unsound crates, versions withdrawn from crates.io | `cargo deny check`, RustSec database | dependencies changed in a pull request; every Monday |
| Licences, and crates that do not come from crates.io | the same command | the same |
| New versions of the crates and of the GitHub actions | Dependabot, grouped pull requests to `develop` | every week |

- The rules are in `deny.toml`, the check in `.github/workflows/dependencies.yml`. `cargo deny` rather
  than `cargo audit`: one tool for the vulnerabilities and the licences.
- Only the systems of the published packages count (decision 0003).
- The weekly run checks `master` and `develop`: a vulnerability also concerns the published version.
- **GitHub reads the schedule and `.github/dependabot.yml` in `master` only**: a change to them takes effect
  with the next release.
- The pull requests of Dependabot have no label, so they are under "Other changes" in the
  changelog and only raise PATCH (decision 0004). They go through the CI, never merged by themselves.
- `fontique`, `skrifa` and `pollster` must have the version eframe uses: Dependabot leaves them alone, they
  change by hand with it.

### An advisory without a fix

It goes in `ignore` of `deny.toml`, with what it can do to the IDE and what is awaited. `cargo deny`
warns once the entry no longer serves.

### Licences

The IDE is under the MIT licence and its crates are linked into one program. `deny.toml` lists the
licences accepted: permissive ones, and those of the fonts of egui. Anything else fails, GPL and LGPL
included, until someone has looked at it.

## Not done

The packages contain the licence of OpenH264 and of the system libraries of the AppImage, not the
notices of the Rust crates, which most of their licences ask to keep with the program.
