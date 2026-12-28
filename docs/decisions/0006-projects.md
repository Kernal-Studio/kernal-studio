# 0006. Projects and the `.c64/` folder

## Decision

- **A project is a folder.** Its settings are in `.c64/` at its root, one TOML file per subject,
  on the model of the `.idea` folder of the JetBrains IDEs:

  | File | Content | In Git |
  |---|---|---|
  | `project.toml` | name, main file, machine and its options, video standard, SID model | yes |
  | `build.toml` | `assembler = "kernalkompiler"` or `"kickass"`; `disk`, `tape`, `cartridge` (decision 0028) | yes |
  | `joystick.toml` | control ports: device, mapping, autofire, second button (decision 0016) | yes |
  | `debug.toml` | breakpoints, watches (decision 0029) | no |
  | `folds.toml` | folded blocks of the editor (decision 0035) | no |
  | `session.toml` | areas and tabs of the editor view (decision 0040) | no |
  | `snapshots/` | snapshots of the project (decision 0014) | yes |
  | `.gitignore` | excludes the personal files | yes |

  A new kind of setting gets its own file (`c64-ide/src/project_dir.rs`).
- **The project says which assembler to use, the machine says where it is.** The paths of Java
  KickAss, 64tass and ACME stay in `c64.toml`.
- **New projects use KernalKompiler**, the built-in assembler (decision 0026). A project without
  `build.toml` uses KickAss.
- **Settings absent from the project follow `c64.toml`**: video standard, SID model, control
  ports.
- **Comments and unknown keys are kept** when the IDE writes `project.toml` and `build.toml`.
- **A folder without settings stays untouched** until something is saved.
- **Any folder opens as a project.** The welcome screen lists the recent projects, the same list
  as File ▸ Recent projects; a folder that no longer exists stays in it, greyed.

### Files

- **File ▸ New file** lists the kinds (`c64-ide/src/new_file.rs`): BASIC, Assembly, Sprites,
  Font, Bitmap, Music, then Other file… The icon above the project tree and the context menu of
  the folders offer the same list. Every kind asks for its name, with a free one proposed; the
  extension is added when it is missing.
- **Deleting goes through the system trash**, never through permanent erasure: a slip can be
  undone. Confirmation is always asked and points out the open tabs whose changes would be lost.
- **No file is left cut short.** Sources, assets, `.c64/`, `c64.toml`, themes, snapshots, disk,
  tape and cartridge images are written to a temporary file next to them, forced to the disk,
  then renamed (`safe_write::write_atomic`): a crash, a power cut or a full disk leaves the former
  content. A link stays a link, the permissions are kept, a read-only file is refused.
- CRLF line ends are kept when saving.
