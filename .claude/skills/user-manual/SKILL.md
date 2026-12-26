---
name: user-manual
description: Maintain the manual of Kernal Studio itself (../docs/manuals/kernal-studio, pack kernal-studio.<lang>.ksdoc) and its screenshots at the lowest cost - find which pages and pictures a change of the IDE makes out of date, take only those again, in every language, build the packs, publish the pages in the Hugo site. Covers docs/scripts/shots.py, shots.toml, shots.lock.toml, docs/scripts/site.sh, the Star Drift example project, adding a page, a picture or a language (German, Spanish…). Use after a change of the interface, before a release, or when asked to update, correct, translate or illustrate the manual - in French "mets à jour le manuel", "refais les captures", "ajoute une page au manuel", "traduis le manuel en allemand", "mets la doc sur le site", "le manuel est-il à jour ?". Other packs and the pack format are in `help-docs`; IDE texts in `translate`.
---

# Manual of Kernal Studio

Goal: read and redo **only what a change made out of date**. The script knows what depends on
what; do not reread the whole manual nor look at every picture.

## Map

| Where (from the workspace folder) | What |
|---|---|
| `docs/manuals/kernal-studio/manual.toml` | id, titles. **`[title]` is the only list of languages** |
| `…/<lang>/NN-name.md` | pages; same files, anchors and pictures in every language |
| `…/<lang>/images/*.png` | pictures, written by the script, never by hand |
| `…/shots.toml` | `[page.NAME] uses` = sources of the IDE the page describes; `[shot.NAME]` = steps that lead to a picture. The options are described at its top |
| `…/shots.lock.toml` | commit of the IDE each page was reviewed at and each picture taken at (written by the script) |
| `…/demo/` | small sample projects, and `demo/stardrift/<lang>/` = files of Star Drift translated for the pictures |
| `StarDrift/` | the example project, repository `demo-project`: the pictures show it, there is no other copy |
| `docs/scripts/shots.py` | `status`, `take`, `reviewed` |
| `docs/scripts/build.sh`, `docs/scripts/site.sh` | packs in `docs/dist/`; pages in `site/content/<lang>/docs/kernal-studio/` |
| `c64-docs/src/hugo.rs` | the export to Hugo (`ksdoc hugo`) |
| `site/layouts/docs/`, `site/static/css/style.css` | look of the pages on the site |
| `site/content/<lang>/*.md`, `site/i18n/<lang>.toml` | the other pages of the site (home, features, emulator, KernalKompiler, install, about), after `features.md` and `README.md`; the texts of the home page are in the front matter of `_index.md` |

## Update after a change of the IDE

1. `docs/scripts/shots.py status`. It lists the pages whose sources changed, with the `git diff` to
   read, the pictures out of date, and the `PROBLEM`s: page or picture missing in a language, picture
   shown nowhere, menu path (`**File ▸ Settings…**`) whose label no longer exists.
2. For each page listed, read **that diff only**. Most changes are internal: nothing to write. If
   what the user sees changed, correct the page in every language. Labels come from
   `c64-i18n/locales/<lang>/*.toml`: grep them, never translate them from memory.
3. `docs/scripts/shots.py take --stale`. It builds the IDE, takes the pictures in parallel and prints
   `unchanged`, `changed` or `new`. **Look only at `changed` and `new`**, several at once:
   `montage a.png b.png c.png -tile 3x -geometry 900x+3+3 /tmp/sheet.png`. A picture that shows the
   same thing is not rewritten, so the packs do not grow for nothing.
4. `docs/scripts/shots.py reviewed PAGE…` for the pages read, changed or not. `status` is then clean.
5. `docs/scripts/build.sh`: in `docs/dist/`, only `kernal-studio.*.ksdoc` and `index.toml` may change.
6. `docs/scripts/site.sh`, then `hugo` in `site/`, to look at it. The site (repository
   `kernal-studio.github.io`) does not hold these pages: its workflow writes them from `docs` `master`,
   on each push, each night and on demand (`gh workflow run site.yml`). Never correct the pages in `site/content/*/docs/`:
   they are replaced at each export.
7. Sources, `shots.lock.toml` and `dist/` go in one commit of `docs`, on a branch: pull request to
   `master`, merged with the release (skill `pull-request`, step 9).

A picture `changed` for no reason (cursor that blinks, panel a few points higher, running drive) is
taken again: if it changes each time, put the former one back (`git checkout`), the lock stays.

On GitHub, the workflow `manual.yml` of the IDE warns on each pull request about what it makes out of
date (`status --since REV`: from that commit, whatever was reviewed). `ci.yml` of `docs` builds the packs
again, runs `shots.py check`, and refuses a `dist/` that is not the result of the sources. No picture is
taken there: the ROMs are missing.

`status` compares with a **commit** of the IDE: run `reviewed` and the last `take` when the change is
committed, best on `develop`. A commit that no longer exists (branch squashed) makes everything
"never recorded": if the manual is known to be right, `reviewed --all` and `take --all` settle it
(about two minutes for two languages).

## Recipes

**A picture.** Add `[shot.name]` to `shots.toml`, copying the nearest one, and
`![Caption](images/name.png)` alone in its paragraph in every language. Try it in one language:
`take name --lang en --no-build --debug /tmp/dbg` also saves the whole screen in points, to read the
coordinates and the `crop`. Then take it in all.
- Prefer keys, `command Label` (search box, label in English, translated by the script) and the
  options `tabs`, `panels`, `files` to clicks: widths change with the language. `menu Emulator` finds
  a menu of the title bar in any language.
- For the debugger, give the breakpoint in `files` (`.c64/debug.toml`) rather than clicking: the
  program stops at the same cycle each time and the picture is stable.
- What cannot be still (clock, sound, animation) needs a `tolerance`. Take it twice: the second time
  must say `unchanged`.
- A shot depends on the `uses` of its pages; give it its own `uses` if it needs much less.

**A page.** `NN-name.md` in every language, first line `# Title {#anchor}`, and `[page.NN-name]` with
its `uses`: the few files that decide what the user sees, not whole crates (too many false alarms).
The number gives the order; the anchor names the page on the site, so never rename one.

**A language** (after `add-language`, so that the interface exists in it).
1. Add it to `[title]` and `credit` of `manual.toml`. Nothing else lists the languages.
2. Translate `en/*.md` into `<lang>/`, keeping anchors, pictures and code. Labels come from the catalog.
3. Optional: `demo/<project>/<lang>/` with the sources whose comments show in the pictures. Without
   it, the English ones are used.
4. `take --all --lang <lang>`, look at all of them once (long labels, crops too narrow: widen the crop
   for everybody), then `status`, `build.sh`, `site.sh`.
5. In the site: a `[languages.<lang>]` block of `hugo.toml` with its `contentDir` and the menu entry of
   the manual, `i18n/<lang>.toml`, and `content/<lang>/` with the same file names (`slug` gives the
   address in the language).
6. `docs/README.md` table.

**The other pages of the site.** A change of `features.md` that a visitor would care about is also in
`site/content/<lang>/features.md` or `emulator.md`. They show the pictures of the manual by name, in the
language of the page: `{{% feature shot="debugger" caption="…" doc="debugger" %}}` (text beside a picture,
with a link to a chapter) and `{{< shot >}}`; links between pages name the file (`/emulator/#limits`),
whatever the language. A picture, a chapter or a page that no longer exists stops `hugo`.

**Star Drift.** Changing `main.asm` moves the lines that the shots name (breakpoint, `type 48`…):
correct `shots.toml` and every `demo/stardrift/<lang>/main.asm`. Its exported `.asm` and `.bin` come
from the editors of the IDE. It uses KernalKompiler only, and nothing copyrighted.

## Style

- Short: what it is for, how to do it, what may surprise. No history, no internals, no promise.
- Labels in bold, exactly as in the interface; menu paths with ` ▸ ` inside one pair of `**`.
- Tables for keys and choices, prose for the rest. The words of the interface, no synonyms.
- French: infinitive, never "vous" nor "tu"; plain space before `: ; ! ?`; « »; apostrophe ’.
- Format: `convert-documentation/references/format.md` (no numbered lists, no external links).
- A feature described here is also in `features.md`: keep both true.

## Pitfalls

- The pictures need the ROMs of `kernal-studio/c64.toml`, `xvfb`, `xdotool`, `bubblewrap`,
  ImageMagick for the sheets. The script never touches the user's screen nor configuration.
- The `documentation` picture and the hover help use the packs of `docs/dist`: build first.
- Test builds raise the version of the pack: before committing, delete from `dist/` a pack never
  published, or see "Versions" in `help-docs`.
- `cargo test -p c64-docs --test public_packs` checks anchors and links in all languages.
- The site has its own copies of the icon: when `assets/icons/kernal-studio.{svg,png}` change, copy them to
  `site/static/images/logo.svg` and `favicon.png`.
- `ksdoc hugo` refuses a manual that is not redistributable, and a folder it did not write.
