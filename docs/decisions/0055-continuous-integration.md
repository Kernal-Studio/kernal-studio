# 0055. Continuous integration and its build cache

## Decision

`.github/workflows/ci.yml` checks the formatting (Linux), then runs clippy and the tests on the three
systems: for each pull request, and on `develop` after each merge. Packages are made elsewhere (decision
0004), the dependencies are watched elsewhere (decision 0053).

### One build cache, saved by `develop`

GitHub lets a pull request read its own caches and those of its base branch, never those of another
pull request. So **only `develop` saves a cache** (`save-if` of `rust-cache`), and the pull requests to
it read that one.

- Saved by each pull request, the caches took about 2.2 GB each time: over the 10 GB of the
  repository, GitHub deletes the oldest. The first run of a pull request found none.
- On Ubuntu, a run took 5 min 50 without a cache and 1 min 54 with one (December 2026).
- The price is one more run after each merge. A pull request that changes `Cargo.lock` compiles
  what changed on each push.
- Release pull requests go to `master` and cannot read the cache of `develop`: they build everything.
  They are rare, and `master` would need a run and 2.2 GB of its own.

### Clippy and the tests in one job

Clippy checks the code without producing it, so the tests compile it again. With the cache only the
crates of the workspace are concerned. Two jobs would need twice as many macOS machines, which are
the ones GitHub makes wait.
