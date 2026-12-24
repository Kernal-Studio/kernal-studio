# 0004. Version numbers, About window and releases

## Decision

### Numbers

- Semantic versioning, `MAJOR.MINOR.PATCH`, in `0.x` until the IDE is called stable. A release
  with new features raises MINOR; a release with fixes only raises PATCH.
- One number for the whole workspace: `[workspace.package] version` in the root `Cargo.toml`. It
  is the number of the **next** release: right after publishing `0.1.0`, it becomes `0.2.0` (or
  `0.1.1` for a fix release).
- A release is the commit tagged `vMAJOR.MINOR.PATCH`, equal to the workspace version. The
  release workflow refuses a tag that differs from it.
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

### Publishing a release

1. The workspace version in `Cargo.toml` is the version to publish; add a `<release>` line for
   it at the top of `<releases>` in `packaging/linux/kernal-studio.metainfo.xml`.
2. Tag the commit `vX.Y.Z` and push the tag: the workflow checks it against the version, builds
   the three packages and attaches them to a draft release.
3. Check and publish the draft on GitHub (the update check only sees published releases).
4. Raise the workspace version to the next one.

## Not done

Installing an update from the IDE, signing the Windows and macOS packages, a changelog shown in
the IDE.
