# 0025. Kick Assembler

## Decision

- `c64-toolchain` calls `java -jar KickAss.jar` as a subprocess. Reference version: **5.25**.
  `[kickass]` in `c64.toml` gives `jar`, and optionally `java`.
- Options:
  `-odir <build> -o <build>/<name>.prg -symbolfile -debugdump -asminfo errors|files -asminfofile <build>/<name>.asminfo.txt`,
  and `-define` for the symbols of the project (decisions 0011 and 0022). The output folder is
  `build/` at the root of the project. The former files are deleted before each build, so that a
  failure does not let an old PRG through.
- **Errors are read from the `-asminfo` report**, not from the console: a stable format, which
  gives the right file even for an error inside an `#import`. Without a readable report (Java
  missing, invalid JAR), the last lines of the output become the error message.
- **Symbols** come from the `.sym` file, which only holds labels; constants are read in the
  sources (`source_symbols.rs`).
- **Lines and addresses** come from the `.dbg` file (decision 0029).
- The build runs in a thread, so the IDE stays responsive.
- KickAss is the property of its author: the IDE neither ships it nor contains any excerpt of
  its manual.
