# 0038. Files changed outside, renamed or deleted

## Decision

### Changed outside the IDE

- **Every second**, the IDE looks at the open files and the project folder: only dates and
  sizes, then the content of what changed. A file counts as changed only if its text differs
  from the one the tab last read or wrote.
- **A tab without changes is reloaded** at once, as one step of the undo history.
- **A tab with changes is not touched**: a bar above it offers "Reload" and "Keep my version". A
  deleted file keeps its tab, with "Save" and "Close".
- **The project tree follows the disk.**
- The sprite, font, bitmap and music editors, which save after each stroke, follow the same
  rules. **A save never writes over a change it has not seen**: it is refused, and the bar asks.
  Exports are not written again when a file changed outside is taken: they may come from the
  same place (a `git pull`).

### Renaming and moving

- **Imports follow.** Renaming or moving a file or a folder updates the paths that name it in
  the sources of the project (`imports.rs`): `#import`, `#importif`, `.import …`,
  `LoadBinary(…)`, `LoadPicture(…)` and `LoadSid(…)`. A path is changed only if it led to that
  file, from the folder of the source, then from that of the main file, where KickAss runs.
  Comments, other strings and paths built from several strings are left alone.
- **The exports of an asset follow it**: renamed, moved or deleted with it. Its source is
  exported again, since its labels are named after the file; the code that uses them must follow
  by hand. If one of the new names is taken, nothing is renamed.
- Only files the IDE wrote follow: a `.asm` without the mark of generated sources stays, and the
  `.bin` beside it.
- An open tab is changed as one step of its undo history, and saved if it had no changes. Other
  files are written at once.
