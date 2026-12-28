# Sources and format of a documentation pack

A pack holds one document in one language. Sources hold all the languages of a document:

```text
sid-guide/
  manual.toml          identity of the document
  en/
    01-introduction.md   prose, files read in alphabetical order
    02-voices.md
    memory.toml          memory map (optional)
    keywords.toml        keywords (optional)
    instructions.toml    instruction set of a processor (optional)
    images/
      window.png         figures of this language, such as screenshots (optional)
  fr/                    same files, same anchors
  images/
    waveforms.png        figures shared by the languages (optional)
```

Each language needs at least one of: a `.md` file, `memory.toml`, `keywords.toml`,
`instructions.toml`.

## manual.toml

```toml
id = "sid-guide"
redistributable = false

[title]                     # one entry per language: each one gives a pack
en = "SID Programming Guide"
fr = "Guide de programmation du SID"

[credit]                    # shown under every page; or one text: credit = "…"
en = "Converted from the SID Programming Guide (Jane Doe, 1985), for personal use."
fr = "Converti du SID Programming Guide (Jane Doe, 1985), pour un usage personnel."

[source]
kind = "document"
file = "sid-guide.pdf"      # file name without its folder, or address of the page
sha256 = "…"                # optional: sha256sum sid-guide.pdf
```

Keys outside a `[table]` come first. For a text written for the pack and not converted,
omit `[source]` (same as `kind = "authored"`; `redistributable` is then true by default).
Name the author, the title and the year in the credit. Versions are `X.Y.Z`: X major (the document rewritten almost entirely), Y minor (content added: a
chapter, a section, memory locations, keywords, instructions), Z correction (typos and
fixes).
Do not write a `version` in general: `ksdoc build` compares with the pack already in the
output folder (or in `--previous <folder>`) and gives 1.0.0 to a new pack, the same version
to an unchanged one, `X.Y+1.0` when a page appeared, `X.Y.Z+1` otherwise. Write
`version = "2"` only after rewriting the document (a floor: the build gives 2.0.0).

### Identifiers

Lower-case ASCII letters, digits and dashes, the same in every language. The language is a
code: `en`, `fr`, `pt-br`. The user's packs take the place of the installed ones with the
same identifier and language.

| Identifier | Document |
|---|---|
| `kickass` | Kick Assembler manual: F1 and the hover help of the directives open it |
| `6510`, `65c02`, `dtv` | instruction sets used by the hover help (published, written for Kernal Studio) |
| `basic-v2`, `c64-memory`, `kernalkompiler`, `vic-ii`, `sid`, `cia`, `kernal`, `peripherals`, `charsets`, `c128`, `plus4`, `kickass-directives` | written for Kernal Studio: take another identifier unless you replace them |
| `prg` | Commodore 64 Programmer's Reference Guide, by convention |

For `kickass`, the directives find their section by its **English title** (number and case
ignored): keep the titles of the manual exactly ("3.6. Data Directives"). The titles used
are the `section` fields of `../docs/manuals/kickass-directives/en/keywords.toml`. In a
translation with translated titles, these links open the section titled "Assembler Directives"
or, if that title is translated too, the page of the directive in `kickass-directives`.

## Markdown

### Sections

```markdown
# 2. Voices {#voices}

Text of the chapter.

## Waveforms {#waveforms}

#### Summary of the bits
```

- `#`, `##`, `###` start a section: an entry of the contents and a search result.
  `####` and deeper are subheadings inside the section: title of a table, of an example.
- A page shows a section with all its subsections. Prefer sections of one to three
  screens: one per keyword, register, routine or topic.
- `{#anchor}` is the address of the section. Without it, the title gives it (lower case,
  other characters replaced by dashes). Anchors are unique in the document, and the same
  in every language. The search shows titles alone, so "Example" is a poor title.
- A file starts with a heading: text before the first heading of the document is an error.

### Accepted

| Markdown | Result |
|---|---|
| paragraph, `**bold**`, `*italic*`, `` `code` `` | as usual; a backslash at the end of a line breaks it |
| ` ``` ` block | fixed-width font, spaces and lines kept. Name its language after the fence to colour it like the editor: ` ```64tass ` (sources for 64tass), ` ```acme ` (for ACME), ` ```asm ` (KickAss/KernalKompiler syntax, `//` comments), ` ```asm-classic ` (6510 listings of other assemblers or monitors: `;` comments, capitals allowed), ` ```basic ` (BASIC V2), ` ```basic-7 ` (BASIC 7.0 of the C128), ` ```basic-3.5 ` (C16 and Plus/4); ` ```text ` or nothing for output, tables, diagrams. Another name is an error. A pack with a language needs format 3 (set by the build) |
| `- item` | bulleted list |
| table with `\|` | first row is the header; alignment is ignored |
| table whose header cells are all empty | table without header |
| `[text](#anchor)` | link in the document |
| `[text](other-id#anchor)` | link to another document: `[LDA](6510#lda)` |
| `![Caption](../images/name.png)` | figure shared by the languages, alone in its paragraph |
| `![Caption](images/name.png)` | figure of the language (`<lang>/images/`) |

### To avoid

These are errors: `---` rules, HTML blocks, `~~strikethrough~~`, an image inside a
paragraph, a list or a table, an image elsewhere than in `images/` or
`../images/`.

These pass, **but lose or move something**:

| Written | What happens | Instead |
|---|---|---|
| `1.` numbered list | numbers become bullets | if numbers matter: `- 1\. First step` |
| `<br>`, `<kbd>` and other inline HTML | tags dropped, words may stick together | plain Markdown |
| nested list | flattened on new lines of the parent item | keep short, or use subheadings |
| code block or table in a list item | moved before the whole list | end the list, put the block, start another list |
| `> quote` | shown as a plain paragraph | `**Note:** …` |
| `[site](https://…)`, `<https://…>` | dead link | write the address as text: `https://…` |

Escape with a backslash what Markdown would interpret: `\<file-number>`, `\*`, `\_`,
`\|` in a table (even inside code). BASIC, assembly and syntax lines are safer in code.

### Figures

PNG only, named in lower case with digits and dashes (`vic-timing.png`). They are shown at
half their size, reduced to the page (about 850 points): crop at 200-300 dpi, up to 1700
pixels wide. Use grayscale, RGB, RGBA or palette colors, not grayscale with transparency.
The caption is the only searchable text: describe the figure, with the names on it.

```bash
pdftoppm -r 250 -png -f 42 -l 42 -x 300 -y 500 -W 1500 -H 900 -singlefile manual.pdf images/waveforms
```

## memory.toml

Describes the C64 memory: the memory view of the debugger colors the regions and names the
locations, and pages are generated for the documentation tabs. The zones are not shown on a C16 or Plus/4.

```toml
[[region]]
start = 0xD400
end = 0xD7FF                # included
name = "SID"
kind = "io"
bank = "io"
summary = "Sound chip registers."
link = "sid-guide#registers"

[[location]]
addr = 0xD404
size = 1                    # bytes, 1 by default
bank = "io"
name = "VCREG1"
summary = "Voice 1 control register."
access = "w"                # r, w or rw
description = "Longer text, in **Markdown**."
bits = [
  { bits = "0", name = "GATE", summary = "1 starts the attack, 0 the release." },
  { bits = "4-7", summary = "Waveform." },
]
values = [{ value = 0x11, summary = "Triangle, gate on." }]
link = "sid-guide#control"
```

- `start`, `end`, `name` are required in a region; `addr`, `name`, `summary` in a location.
- `bank`: what the CPU must see there for the entry to apply: `ram` (default), `basic`,
  `kernal`, `chargen`, `io`. Registers at `$D000-$DFFF` need `bank = "io"`, ROM routines
  `kernal` or `basic`, or they never show at the right time.
- `kind` gives the color: `zero-page`, `stack`, `system`, `basic-program`, `basic`,
  `kernal`, `io`, `video`, `color`, `free`, `cartridge`.
- `name` of a location is a short label without spaces, from the document.
- Links are written `id#anchor`. The maps of all the installed packs are merged: do not
  repeat what `c64-memory` already describes unless the document adds something.

## keywords.toml

Keywords of a language; a page is generated for each one.

```toml
language = "basic-v2"

[[keyword]]
name = "PRINT"
abbrev = "?"                # optional, like everything but name and summary
token = 0x99
syntax = "PRINT [expression] [; | ,] …"
summary = "Writes values on the screen."
description = "Longer text, in **Markdown**."
link = "basic-v2#printing"
```

Names and tokens are unique. If the prose already has a full section per keyword, do not
repeat it: keep short entries with a `link`. `section = "Title"` (optional) names the
section of the `link` document to open, found by its title (number and case ignored): used
when that document's anchors are not known, as for the KickAss manual. The directives of
KickAss are keywords of language `kickass`, named with their dot (`.align`).

## instructions.toml

Instruction set of a processor; pages are generated: "All instructions" (anchor
`instructions`), one chapter per group (anchor = group `id`), one page per instruction
(anchor = its name). The hover help of the editor uses the sets of `cpu` `6510`, `65c02`
and `dtv`.

```toml
cpu = "6510"

[[group]]
id = "load-and-store"
title = "Load and store"
text = "Optional introduction, in **Markdown**."

[[instruction]]
name = "lda"                 # lower case
aliases = []                 # other names accepted by assemblers
group = "load-and-store"
title = "Load accumulator"
summary = "Reads a byte into A."
operation = "A ← M"
flags = "*----*-"            # N V B D I Z C: - unchanged, * changed, 0, 1, M from memory
kind = "official"            # or "illegal", "unstable"
notes = ["Optional remark, in **Markdown**."]   # a list, one paragraph each
opcodes = [
  { code = 0xA9, mode = "imm", cycles = 2 },
  { code = 0xBD, mode = "abx", cycles = 4, extra = "page" },   # or "branch"
  { code = 0x1A, mode = "imp", cycles = 2, illegal = true },
]
```

Modes: `imp acc imm zp zpx zpy abs abx aby ind izx izy rel zpi iax zpr` (the last three:
`($nn)`, `($nnnn,X)`, `$nn,label` of the 65C02). Names, groups and opcodes are unique; the
`flags` keep the same seven characters in every language.

In a TOML text between `"…"`, a backslash is doubled; between `'''…'''`, nothing is escaped.

## Commands

`cargo run -q -p c64-docs --bin ksdoc -- <command>`, from the Kernal Studio repository:

| Command | Effect |
|---|---|
| `build <folder>… -o <output>` | one pack per language, and `index.toml` (for publishing, can be ignored) |
| `check <pack>…` | validates the packs, their file names and the links inside each document and between the packs given |
| `show <pack>` | same, to see the parts, version and source of a pack |
| `hugo <source folder>… -o <content>` | pages of a Hugo site, in `<content>/<lang>/docs/<id>/`; refused if `redistributable = false` |
| `decompile <pack>… -o <folder>` | sources from packs; give all the languages of a document together |
| `index <folder>` | rewrites `index.toml` |

Links to a document that is not among the packs given are not checked: add its pack to the
command, or verify the anchors yourself.

## Inside a pack

Only needed to write a pack without `ksdoc`. A pack is a zip archive (deflate) named
`<id>.<lang>.ksdoc`:

- `manifest.toml`:

  ```toml
  format = 1                 # 2 with images, 3 if a block of code names its language
  id = "sid-guide"
  lang = "en"
  title = "SID Programming Guide"
  version = "1.2.0"
  redistributable = false
  credit = "…"

  [source]
  kind = "document"
  file = "sid-guide.pdf"
  ```

- `manual.json`, the prose (`id` is the one of the manifest):

  ```json
  {"id": "sid-guide", "title": "SID Programming Guide", "sections": [
    {"title": "Voices", "anchor": "voices", "level": 1, "blocks": [
      {"heading": "Summary"},
      {"paragraph": [{"text": "See "},
                     {"text": "LDA", "style": {"code": true}, "link": "6510#lda"}]},
      {"code": "lda #$0f\nsta $d418"},
      {"list": [[{"text": "first item"}], [{"text": "second item"}]]},
      {"table": {"header": true, "rows": [[[{"text": "Bit"}], [{"text": "Use"}]],
                                          [[{"text": "0"}], [{"text": "gate"}]]]}},
      {"image": {"file": "waveforms.png", "caption": "The four waveforms"}}
    ]}
  ]}
  ```

  Code in a language is `{"code": {"text": "lda #$0f", "language": "asm"}}`.
  A text has an optional `style` (`bold`, `italic`, `code`) and an optional `link`, always
  written `id#anchor`. `level` is 1 to 3.
- `memory.toml`, `keywords.toml` and `instructions.toml`, as in the sources;
- `images/*.png`, the figures named in `manual.json`.

The IDE checks the pack when importing it and tells what is wrong.
