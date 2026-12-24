# 0047. SID tracker

## Decision

### Principles

- A `.music` file opens in a tab and follows the rules of the other assets (decision 0045):
  readable TOML, one text per row (`C-4 01 37F`), saved on every change, exported as `.asm` and
  `.bin`.
- **The export contains the player** (`assets/music_player.asm`), written for KernalKompiler and
  thus KickAss.
- **The editor plays the exported code**, on a 6510 and a SID of its own (`music_playback.rs`):
  what is heard is what the program plays. The emulator keeps running, and both sounds are
  mixed.
- **Edits are heard at once**: the new export replaces the old one under the running player,
  whose variables are copied and read pointers found again.
- The row highlighted is the one heard, after the delay of the sound output. The music stops
  when its tab is hidden, since nothing on screen could stop it.

### Format

- Up to 16 **songs**, each with its name, speed, order of positions and loop. Patterns (128, of
  1 to 64 rows), instruments (31) and the number of rows are shared.
- **Instrument**: envelope, pulse width and its movement, vibrato, filter and its sweep, and a
  table of waveforms read one line per frame (arpeggios, drums).
- **Commands**, numbered as in GoatTracker: 1 and 2 slides, 3 glide, 5 and 6 envelope, C cutoff,
  D volume, F speed.
- Up to 32 **sound effects**: an instrument, a note and a length in frames.

### Player

| Entry | `.bin` at | |
|---|---|---|
| `<name>_init` | $1000 | A = song, from 0 |
| `<name>_play` | $1003 | every frame |
| `<name>_sfx` | $1006 | A = effect, from 0, on voice 3 |

- During an effect, the music of voice 3 goes on being read but is not heard: the player writes
  its registers at $D419-$D41F, which the SID ignores. The voice comes back at its next note.
- A row is read two frames early: the voices about to play are released with a null envelope,
  which avoids the delay of the ADSR bug. Hence a speed of 3 at least.
- 1,715 bytes with the starting instruments, 2,527 cycles in the worst frame measured. $FB and
  $FC are saved and restored; its variables are inside it, so it must be in RAM.

### PAL and NTSC

A music says which standard it is written for, since its tempo is counted in frames. The editor
plays on the machine of the project and warns when the two differ. **Adapt to the machine** puts
both note tables in the export: init reads $02A6 and play keeps the tempo, skipping one call in
six on NTSC or playing two frames every fifth call on PAL.

### Editing

- **The keyboard is a piano by key position**, the same on QWERTY and AZERTY. A note sounds as
  long as its key is held, up to three together; the preview drives the real player.
- **Blocks**: rows and voices selected with Shift+arrows or the mouse, copied as text,
  transposed by a semitone (Ctrl+Shift+↑/↓) or an octave (Ctrl+Shift+Page Up/Down). A
  transposition that would take a note out of range is refused: clamping would break the melody.
  Ctrl+↑/↓ change the octave of the keyboard.
- Patterns are shared: changing one changes every position that plays it.
- **One row of commands**; what is set once for the music is in a box opened from it.
  Instruments and sound effects are two tabs of the side panel. What is wrong (a music that
  cannot be exported, or made for the other standard) has its line under the row.

### `.sid` files

- **Export**: PSID v2 with all the songs. After the player, the file carries the `.music` itself
  (marker `KSMUSIC`, compressed), left out with a warning if it does not fit.
- **Import**: a `.sid` file opens in a tab that shows its header and plays its songs. When it
  carries a `.music`, a button makes it editable again. RSID and tunes that install their own
  interrupt are refused.

## Checks

The registers of the SID are checked frame by frame, and an edit at any moment gives the same
writes as a music that had always been so. `music_from_the_editor_in_a_program` runs both
exports in a complete machine. Not compared with a real C64.

## Not done

Selecting columns inside a voice, blocks over several positions, effects on another voice than 3
or with priorities, one `.sid` per song.
