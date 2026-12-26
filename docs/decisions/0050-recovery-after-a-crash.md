# 0050. Recovery after a crash

## Decision

- **Unsaved changes are copied every two seconds** to `recovery/`, next to `c64.toml`, never over
  the files of the user nor into the project (`c64-ide/src/recovery.rs`). Texts and assets alike.
- **A folder per running IDE, only while something is unsaved.** It is deleted as soon as
  everything is saved or given up: an IDE that closes normally leaves nothing.
- **A lock tells a crash.** The IDE holds a lock on its folder; the system releases it whatever
  the end of the program. A folder without a lock was left by a crash, even if several IDEs run.
- **The work is offered when its project opens**, which is at the next start for the last project:
  Restore, Discard the changes, or Later. Changes already in their file are not offered. The
  folders of other projects wait for them.
- **Restoring gives back the tab as it was**: the changes, unsaved, as one undo step. The text
  they were made from is kept too (a hash for an asset), so that a file changed or deleted since
  shows the bar of decision 0038 instead of being overwritten.
- **A crash writes its message and backtrace** to `crash.log`, next to `c64.toml`
  (`c64-ide/src/crash.rs`), for every thread. Help ▸ About copies the last report. Nothing is sent.
  Beyond 256 KB, the log starts afresh.

## Limits

- The last two seconds may be lost.
- An end forced by the system (memory, power) leaves no report, but the work is recovered.
- On a disk without file locks, nothing is kept safe: the status bar says so.
