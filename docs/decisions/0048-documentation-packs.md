# 0048. Documentation packs

## Context

The manuals must be available as soon as the IDE opens, in several languages, without a new
release for each correction. Some are structured, so that the editor and the debugger can use
them: memory map, keywords, instructions. Others are copyrighted and can only be used by those
who own them.

## Decision

### No documentation in the IDE

The IDE reads `.ksdoc` packs at startup and carries no documentation text of its own. Without
packs there is no hover help nor memory zones, and the help says where to get them.

### The `.ksdoc` format

A zip archive holding one document in one language, `<id>.<lang>.ksdoc`. `id` is the same in
every language; links between documents use it (`id#anchor`).

| File | Content |
|------|---------|
| `manifest.toml` | `format` (1 to 3), `id`, `lang`, `title`, `version`, `source`, `redistributable`, `credit`, `generator` |
| `manual.json` | optional: prose (sections, blocks, inlines, links) |
| `memory.toml` | optional: memory map (`[[region]]`, `[[location]]`) |
| `keywords.toml` | optional: keywords of a language, directives included |
| `instructions.toml` | optional: instruction set of a processor |
| `images/*.png` | optional: figures |

- At least one part is present. A pack only declares the format it needs: 2 with figures, 3 with
  code blocks that name their language. A reader refuses a newer format and ignores files it
  does not know.
- `source` is `{ kind = "authored" }` or `{ kind = "document", file, sha256 }`.
- The search index is rebuilt when loading, in a few milliseconds.
- **Memory map**: a region has a `kind`, used for colors; a location has a size, a short name,
  bits and values. Both carry a `bank`: what the CPU must see at that address for the entry to
  apply. The maps of all packs are merged into one index, whose banks are those of the C64: the
  packs of the other machines describe their memory in prose.
- **Keywords**: name, abbreviation, token, syntax, summary, link. An optional `section` gives
  the title to open in a manual whose anchors are not known in advance.
- **Instructions**: for each, its names, group, operation, flags, kind (official, illegal,
  unstable), notes and opcodes with their mode and cycles.
- Pages are generated from the structured parts (`c64_docs::generated`), in the language of the
  pack.
- **Code blocks** name their language (`asm`, `asm-classic`, `64tass`, `acme`, `basic`, `basic-7`, `basic-3.5`)
  and are colored with the lexers and theme of the editor. `asm-classic` is for listings where
  `;` starts a comment.

### Where packs come from

- **Installed** with the program (`install.sh --docs DIR`, the packages).
- **Downloaded** from Settings ▸ Tools ▸ Documentation: `dist/index.toml` of
  <https://github.com/Kernal-Studio/docs> lists the packs, with their versions and SHA-256. No
  commit is pinned: corrections reach the IDE without a new release. Nothing is written until
  every chosen pack has been received and checked.
- **Imported** from a file, checked, then copied to the user's folder.

The user's folder is searched first, so a user can replace an installed pack. The language shown
is that of the interface, then English, then any.

### Converting other documents

**The IDE does not read original documents.** An importer would be tied to the layout of one
edition, and its result would still need correcting by hand. The conversion is done by an AI
assistant guided by the `convert-documentation` skill: it writes Markdown and TOML sources,
builds the pack and compares it with the original. The sources are the result to keep. A pack
made from a copyrighted manual is marked `redistributable = false`: it is for personal use and
never published.

### Figures

A figure is shared by the languages (`images/`), or belongs to one (`<lang>/images/`), as the
screenshots of the application do. The pack does not tell them apart: each holds its own files.

### On the web site

The manual is read in the application and on the web site, which is made with Hugo. Both come from
the same sources, so that they never say different things.

**Hugo is not part of Kernal Studio.** The application neither contains it, nor runs it, nor needs
it. `ksdoc hugo` only writes Markdown files; the repository of the site (`kernal-studio.github.io`)
runs Hugo on them.

Hugo cannot read the sources as they are: a file has to be cut into one page per chapter, the
links (`#debugger`, `kernalkompiler#introduction`) turned into addresses of pages, and the figures
of each language found.

**Why in `ksdoc`**: it already reads this format and resolves these links to make the packs. The
export reuses that code and holds in one file (`c64-docs/src/hugo.rs`).

**Rejected: a script in the `docs` repository.** This one would then not mention Hugo at all, but
the format would be read by two programs, to be changed together, and the site could end up
different from the packs.

- A page is named after the anchor of its chapter, the same in every language: links and
  translations follow.
- The site is given text, not HTML: its look stays in its layouts.
- A manual that is not redistributable is refused.
- The pages are not committed in the site: its workflow writes them each time it publishes.

The `ksdoc` command (`cargo run -p c64-docs --bin ksdoc`) builds, checks and decompiles packs.
Builds are reproducible. `decompile` is the inverse of `build`: it fails rather than lose
content.

### Versions

`X.Y.Z`: X the document rewritten, Y content added, Z corrections. `ksdoc build` counts them
from the previous pack: same content, same version; a new page anchor, `X.Y+1.0`; any other
change, `X.Y.Z+1`. An unchanged pack is written again byte for byte, whatever the version of the
tool. The major version is the author's call (`version` in `manual.toml`). The
Settings offer to update the packs with a lower version; a pack corrected on this computer is
never replaced unasked.

### Public manuals

Written for Kernal Studio in English and French, in the `docs` repository. Their facts come from
the ROMs, the measurements of this project and public references; every sentence is written for
them, and no passage is copied or translated from a book. Where a book and the ROM disagree, the
ROM wins.

The **manual of Kernal Studio** (`kernal-studio`) is one of them. Its pictures are taken by a
script (`docs/scripts/shots.py`), from the interface in each language, with a list of what each
page and picture depends on: only what a change of the IDE makes out of date is done again. The
languages are those of its `manual.toml`; nothing else names them.

## Checks

`c64-docs/tests/public_packs.rs`, when the `docs` repository is next to this one: every opcode
of the disassembler is documented with the same mode and the cycles of the CPU core; both
languages have the same anchors. `every_lexer_word_has_help` checks every highlighted word.

## Not done

A memory map per machine: the index would need to know the machine.
