---
name: pull-request
description: The Git flow of Kernal Studio - master is the published version, develop the next one, and both only change through pull requests. Covers the issue, the branch made from develop, commits, the pull request to develop and its label (which decides the next version and the section of the changelog), the CI, the merge, what follows it (issue label, pull requests of the manual and the site), and the local Git hooks (.githooks). Use before starting a change that will be committed, and when asked to commit, push, make a branch, open an issue or a pull request, or fix a red CI - in French "ouvre une issue", "fais une branche", "commite", "pousse", "ouvre la PR", "fusionne", "le CI est rouge". To publish a version, use `release`.
---

# From a change to develop

`master` = the published version. `develop` = everything done since. Never commit or push on
them: branch from `develop`, then a pull request to `develop`. Only `release/vX.Y.Z` branches go to
`master` (skill `release`). Decision 0004.

## Steps

1. **Hooks**, once per clone: `git config core.hooksPath .githooks`. `pre-commit` refuses commits
   on `master` and `develop`; `pre-push` refuses to push them or a `v*` tag, and unformatted code.
   Never go around them with `--no-verify`.
2. **Issue**, for every change, even a small one: `gh issue create`. In English, without personal data. If
   the change has an impact (behaviour, format, tools, way of working), its decision goes in
   `docs/decisions/` in the same pull request: the record of the subject rewritten, or a new one.
3. **Branch** `<type>/<issue>-<name>` (`feat/12-second-drive`, `fix/15-sid-filter`, `docs/…`, `ci/…`):
   `git fetch origin && git switch -c fix/15-sid-filter origin/develop`. `release/` is reserved. If the
   user has changes in progress, do not carry them along: `git worktree add` in another folder.
4. **Before pushing**: `cargo fmt --all`, clippy with `-D warnings`, tests (skill `testing`), skills and
   decision records up to date.
5. **Pull request**: `gh pr create --base develop --label <label>`, with `Closes #15` in its body.
   - Its title is the line of the changelog: written for the users, in English ("Add a second
     drive"), not for the developers.
   - Its label gives the section of the changelog and the next version:

     | Label | Section | Version |
     |---|---|---|
     | `enhancement` | New | MINOR |
     | `bug` | Fixed | PATCH |
     | `documentation` | Documentation | PATCH |
     | none | Other changes | PATCH |

6. **CI** (`.github/workflows/ci.yml`): formatting, clippy and tests on the three systems, on each push to
   the pull request, and on `develop` after a merge, which fills the cache the pull requests read. No package is built. When `Cargo.lock`, a `Cargo.toml` or `deny.toml` changes, `dependencies.yml` runs `cargo deny check`
   (vulnerabilities, licences; decision 0053). `manual.yml` only warns about the pages of the manual to look at (skill `user-manual`). Fix what is red; rerun a job only when its runner failed.
7. **Merge**, when the user asks for it: `gh pr merge <n> --merge --delete-branch`. Always a merge commit,
   never a squash or a rebase: `packaging/release.py` finds what a release contains from them.
8. **Mark the issues** the pull request closes, once merged:
   `gh issue edit <n> --add-label "pending release"`. `gh issue list --label "pending release"` then
   shows what is done and waits for the release; `gh issue list --search '-label:"pending release"'` what is left to do.
9. **Manual and site, without being asked**: as soon as a pull request that changes what the user sees
   or does is merged, update the manual (skill `user-manual`, "Update after a change of the IDE") and
   open its pull request in `../docs`; same in `../site` if one of its own pages (features, emulator,
   KernalKompiler, install, home) is concerned. Nothing visible changed: no pull request, say so.
   They are **merged with the release**, not before: `master` of these repositories is public at once,
   for users who have the published version. While one is still open, add to its branch: two branches
   would conflict in `dist/`.

The issue stays open until the release: GitHub closes issues when `master` is reached, and the
release pull request repeats the `Closes #…` lines.
