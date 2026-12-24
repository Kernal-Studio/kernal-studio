# 0004. Version numbers, About window and releases

## Decision

### Numbers

- Semantic versioning, `MAJOR.MINOR.PATCH`, in `0.x` until the IDE is called stable. A release
  with new features raises MINOR; a release with fixes only raises PATCH.
- One number for the whole workspace: `[workspace.package] version` in the root `Cargo.toml`. In
  `master` it is the published version; in `develop`, the lowest one that can follow: after
  `0.2.0`, `0.2.1`. The release raises it further if there are new features.
- A release is the commit of `master` tagged `vMAJOR.MINOR.PATCH`, equal to the workspace
  version. The release workflow makes the tag.
- Any other build is a development build of the next release and shows `0.2.0-dev+314c2c0` (the
  short commit after `+`; just `0.2.0-dev` without Git). By the rules of semantic versioning,
  `0.2.0-dev` comes before `0.2.0`, so a development build is offered the release it leads to.

### How a build knows

`c64-ide/build.rs` sets two values for the program:

- the commit: `KERNAL_STUDIO_COMMIT` if set, else `git rev-parse --short=7 HEAD`, else none;
- whether it is the release: the tag is `KERNAL_STUDIO_TAG` if set, else `GITHUB_REF_NAME` when
  `GITHUB_REF_TYPE` is `tag`, else `git describe --exact-match --tags HEAD`; the build is the
  release when that tag is `v` followed by the workspace version.

The AppImage is built in a container without Git: `package.sh` gives it these variables.
`c64-ide/src/version.rs` holds the result and compares versions.

### About window

Help ▸ About Kernal Studio shows the icon, the name, the version as selectable text, the commit,
the licence and links to the repositories. "Check for updates" asks the GitHub API for the
latest release (`/releases/latest`, which leaves out drafts and pre-releases) in a thread. It
only runs when the button is clicked: the IDE does not contact GitHub on its own.

### Branches

- `master` is the published version, `develop` the next one. Both only change through pull
  requests: to `develop` from any branch made from it, to `master` from `release/vX.Y.Z` only
  (the `flow` job of the CI checks it). `.githooks/` refuses direct commits and pushes locally.
- Pull requests are merged with a merge commit, never squashed or rebased: `master` and
  `develop` keep a common history, and the changelog finds each pull request from its merge.
- The CI tests every pull request. Packages are only built from `master`, or by hand to try
  them.

### Publishing a release

`packaging/release.py` does the work, the user decides by merging:

1. `prepare` makes `release/vX.Y.Z` from `develop` and its pull request to `master`. The number
   comes from the labels of the pull requests merged since the last release: `enhancement` raises
   MINOR, anything else PATCH. It writes the version in `Cargo.toml` and `Cargo.lock`, and the
   `<release>` line of `packaging/linux/kernal-studio.metainfo.xml`.
2. Once merged, `.github/workflows/release.yml` builds the three packages, and only when all are
   built makes the tag and publishes the release: a failed build leaves nothing behind. The
   packages are told their tag by `KERNAL_STUDIO_TAG`, since it does not exist yet.
3. `finish` makes the pull request that brings `master` back to `develop` with the next version.

The changelog is the text of the GitHub release: one line per pull request, with its title and its
link, sorted by label. It is not a file of the repository, which each pull request would have
to change.

The pull requests of a release are made with the account of the user, not by a workflow: GitHub
does not run the CI on those a workflow opens.

## Not done

Installing an update from the IDE, signing the Windows and macOS packages, a changelog shown in
the IDE.
