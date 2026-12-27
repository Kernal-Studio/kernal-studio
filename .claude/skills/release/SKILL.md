---
name: release
description: Publish a version of Kernal Studio - packaging/release.py (version number, metainfo, changelog, release/vX.Y.Z branch and its pull request from develop to master), the Release workflow (.github/workflows/release.yml - packages, tag, GitHub release) and the return to develop. Use when asked to release, publish or prepare a version, to go from develop to master, to see the changelog or the next version number, to try the packages without publishing, or when the Release workflow fails - in French "publie une version", "prépare la release", "passe develop sur master", "quel est le changelog", "construis les paquets", "la release a échoué".
---

# Publishing a version

Decision 0004. Two pull requests; everything else is automatic. Merging the first one
**publishes** the version: only do it when the user says so for this version.

0. **Manual**: `../docs/scripts/shots.py status` tells what the version makes out of date (skill
   `user-manual`). Its pull requests wait in `../docs` and `../site`
   (`gh pr list -R Kernal-Studio/docs`, `-R Kernal-Studio/kernal-studio.github.io`).
1. **Look**: `python3 packaging/release.py prepare --dry-run` shows the version and the changelog, and
   pushes nothing. New features (`enhancement`) raise MINOR, the rest raises PATCH. Wrong section or
   title: correct the label or the title of the pull request on GitHub. Another number: give it
   (`prepare 1.0.0`).
2. **Prepare**: the same without `--dry-run`. It makes `release/vX.Y.Z` from `develop` (version in
   `Cargo.toml` and `Cargo.lock`, `<release>` line of the metainfo) and its pull request to `master`.
   First it runs every test on that content (several minutes, run it in the background), with the
   `c64.toml` of the checkout and `../docs`, `../test-resources`: one failed or `SKIPPED` test and nothing is pushed. All the
   output is in `target/release-tests.log`. `python3 packaging/release.py test [COMMIT]` does only this
   part (default `origin/develop`), to know earlier.
   If `develop` moves before the merge, delete the branch and run it again.
3. **Merge** it once the CI is green and the user agrees: `gh pr merge <n> --merge --delete-branch`.
4. The `Release` workflow builds the three packages, then makes the tag `vX.Y.Z` and the release with the
   packages and the changelog. Follow it with `gh run watch`, then check `gh release view vX.Y.Z`.
   Once the release is there, merge the waiting pull requests of `docs`, then of the site: this is what
   puts the manual of the version online.
5. **Return to develop**: `python3 packaging/release.py finish` opens the pull request that brings `master`
   back and raises the version for the `X.Y.Z-dev` builds. Merge it the same way. `prepare` refuses to
   run for the next version until this is done.

`prepare` and `finish` work in a temporary worktree: the user's branch and changes are left alone.

## When it fails

- **Tests failed or skipped** in `prepare`: a skipped one means a path missing from `c64.toml` or a missing
  repository next to this one. A failure is fixed by a pull request to `develop`. There is no option to go around it.
- **A package fails**: there is no tag and no release yet. If the runner is to blame,
  `gh run rerun <id> --failed`. Otherwise fix it by a pull request to `develop`
  and run `prepare` again: the version is still free, so the same number is used.
- **The release exists but is wrong**: `gh release edit` for its text. Do not move or reuse a published
  tag: release a new PATCH.

## Trying the packages without publishing

`gh workflow run release.yml --ref <branch>`, then `gh run download <id>`: only artifacts of the run. The
programs show `X.Y.Z-dev+commit`.
