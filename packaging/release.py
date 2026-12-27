#!/usr/bin/env python3
"""Versions, changelog and release branches of Kernal Studio (decision 0004).

  release.py version               the version in Cargo.toml
  release.py check [--branch B]    checks that this commit can be released
  release.py notes                 the changelog since the last release, in Markdown
  release.py test [COMMIT]         every test on this machine, none skipped (origin/develop)
  release.py prepare [VERSION]     the same tests, then the release branch from develop, and its pull request to master
  release.py finish                brings a published release back to develop, by a pull request

test, prepare and finish work in a temporary copy: the current branch and its changes are left
alone. With --dry-run they show what they would do, without the tests, and push nothing. notes, prepare and
finish need the GitHub CLI (gh), logged in.
"""

import argparse
import contextlib
import datetime
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
METAINFO = "packaging/linux/kernal-studio.metainfo.xml"
VERSION_LINE = re.compile(r'(\[workspace\.package\][^\[]*?\nversion = ")(\d+\.\d+\.\d+)(")')
# Pull requests of these branches only move versions: not in the changelog.
RELEASE_BRANCH = "release/"
SECTIONS = [("enhancement", "New"), ("bug", "Fixed"), ("documentation", "Documentation")]
OTHER = "Other changes"
# The words GitHub recognises, as in "Closes #15".
CLOSING = re.compile(r"\b(?:close[sd]?|fix(?:e[sd])?|resolve[sd]?):?\s+#(\d+)\b", re.IGNORECASE)


def run(*command, cwd=ROOT):
    done = subprocess.run(command, cwd=cwd, stdout=subprocess.PIPE, text=True)
    if done.returncode:
        sys.exit(f"Failed: {' '.join(command[:4])}")
    return done.stdout.strip()


def parse(version):
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        sys.exit(f"Not a version (X.Y.Z): {version}")
    return tuple(int(n) for n in version.split("."))


def read_version(root=ROOT):
    found = VERSION_LINE.search((root / "Cargo.toml").read_text(encoding="utf-8"))
    if not found:
        sys.exit("No [workspace.package] version in Cargo.toml.")
    return found[2]


def tags(cwd=ROOT):
    return [t for t in run("git", "tag", "--list", "v*", cwd=cwd).split() if re.fullmatch(r"v\d+\.\d+\.\d+", t)]


def last_tag(commit, cwd=ROOT):
    """Last release `commit` contains."""
    merged = run("git", "tag", "--merged", commit, "--list", "v*", cwd=cwd).split()
    merged = [t for t in merged if re.fullmatch(r"v\d+\.\d+\.\d+", t)]
    return max(merged, key=lambda t: parse(t[1:]), default=None)


def next_version(last, current, labels):
    """New features raise MINOR, fixes only raise PATCH; `current` for a first release."""
    if last is None:
        return current
    major, minor, patch = parse(last)
    return f"{major}.{minor + 1}.0" if "enhancement" in labels else f"{major}.{minor}.{patch + 1}"


def pull_requests(commit, since, cwd=ROOT):
    """Merged pull requests that `commit` has and `since` has not, oldest first."""
    span = f"{since}..{commit}" if since else commit
    commits = set(run("git", "rev-list", span, cwd=cwd).split())
    fields = "number,title,url,labels,mergeCommit,headRefName,body,closingIssuesReferences"
    merged = json.loads(run("gh", "pr", "list", "--state", "merged", "--limit", "1000", "--json", fields, cwd=cwd))
    return sorted(
        (
            p
            for p in merged
            if (p["mergeCommit"] or {}).get("oid") in commits and not p["headRefName"].startswith(RELEASE_BRANCH)
        ),
        key=lambda p: p["number"],
    )


def label_names(pull):
    return {label["name"] for label in pull["labels"]}


def closed_issues(pulls):
    """Issues these pull requests close. GitHub only links the ones named in the text when the
    pull request goes to the default branch, and these go to develop: the text is read too."""
    linked = {i["number"] for p in pulls for i in p["closingIssuesReferences"]}
    return sorted(linked | {int(n) for p in pulls for n in CLOSING.findall(p["body"])})


def changelog(pulls, since, version, repository):
    sections = {title: [] for _, title in SECTIONS} | {OTHER: []}
    for p in pulls:
        title = next((title for label, title in SECTIONS if label in label_names(p)), OTHER)
        sections[title].append(f"- {p['title']} ([#{p['number']}]({p['url']}))")
    text = "".join(f"## {title}\n\n" + "\n".join(lines) + "\n\n" for title, lines in sections.items() if lines)
    if not pulls:
        text = "No pull request in this release.\n\n" if since else "First release.\n\n"
    if since:
        text += f"All the changes: [{since}...v{version}]({repository}/compare/{since}...v{version})\n"
    return text


def repository_url(cwd=ROOT):
    return run("gh", "repo", "view", "--json", "url", "--jq", ".url", cwd=cwd)


def set_version(root, version):
    path = root / "Cargo.toml"
    text, count = VERSION_LINE.subn(rf"\g<1>{version}\g<3>", path.read_text(encoding="utf-8"), count=1)
    assert count == 1
    path.write_text(text, encoding="utf-8")
    # Only the crates of the workspace change in Cargo.lock.
    run("cargo", "update", "--workspace", "--offline", "--quiet", cwd=root)


def add_metainfo_release(text, version, date):
    text = re.sub(rf'\n *<release version="{re.escape(version)}"[^\n]*', "", text)
    return text.replace("<releases>\n", f'<releases>\n    <release version="{version}" date="{date}"/>\n', 1)


@contextlib.contextmanager
def worktree(start):
    # In target/, on the disk: the tests build several gigabytes, too much for a /tmp in memory.
    (ROOT / "target").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="release-", dir=ROOT / "target") as folder:
        path = Path(folder) / "kernal-studio"
        run("git", "worktree", "add", "--quiet", "--detach", str(path), start)
        try:
            yield path
        finally:
            run("git", "worktree", "remove", "--force", str(path))


def test_failures(output, code):
    """What makes a run of the tests unfit for a release, one line each."""
    lines = output.splitlines()
    # "test name ... FAILED", or "name --- FAILED" when only the failures are shown.
    problems = [l.strip() for l in lines if re.search(r"(\.\.\.|---) FAILED$", l)]
    # Printed anywhere on the line: the tests run in parallel.
    problems += sorted({l[l.index("SKIPPED") :].strip() for l in lines if "SKIPPED" in l})
    if code and not problems:
        problems = ["\n".join(lines[-30:])]
    if not code and "test result: ok" not in output:
        problems.append("No test was run.")
    return problems


def run_tests(root):
    """Every test in the worktree `root`, with the ROMs, Kick Assembler and VICE of this machine:
    the CI has none of them. Stops the release if a test fails or is skipped."""
    config = ROOT / "c64.toml"
    if not config.is_file():
        sys.exit(f"The tests before a release need the ROMs, Kick Assembler and VICE: no {config}.")
    # Not versioned, like the repositories cloned next to this one that the tests read.
    (root / "c64.toml").write_bytes(config.read_bytes())
    for name in ("docs", "test-resources"):
        if (ROOT.parent / name).is_dir():
            (root.parent / name).symlink_to(ROOT.parent / name, target_is_directory=True)
    env = os.environ | {"CARGO_TARGET_DIR": str(root / "target"), "CARGO_PROFILE_DEV_DEBUG": "0"}
    env.pop("C64_CONFIG", None)
    print("Running every test (several minutes)...", file=sys.stderr, flush=True)
    done = subprocess.run(
        ("cargo", "test", "--workspace", "--locked", "--no-fail-fast", "--", "--nocapture"),
        cwd=root,
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        errors="replace",
    )
    log = ROOT / "target" / "release-tests.log"
    log.write_text(done.stdout, encoding="utf-8")
    if problems := test_failures(done.stdout, done.returncode):
        sys.exit("Not releasable, tests failed or skipped:\n  " + "\n  ".join(problems) + f"\nAll the output: {log}")
    passed = sum(int(n) for n in re.findall(r"test result: ok\. (\d+) passed", done.stdout))
    print(f"{passed} tests passed, none skipped.", file=sys.stderr)


def test(commit):
    run("git", "fetch", "--quiet", "origin", "develop")
    with worktree(commit) as root:
        run_tests(root)


def propose(root, branch, base, title, body, dry_run):
    """Commits everything, pushes the branch and opens its pull request."""
    run("git", "commit", "--quiet", "--all", "-m", title, cwd=root)
    print(run("git", "show", "--stat", "--format=%s", "HEAD", cwd=root))
    if dry_run:
        print(f"\n--- Pull request {branch} -> {base} (not made: --dry-run) ---\n{title}\n\n{body}")
        return
    run("git", "push", "--quiet", "origin", f"HEAD:refs/heads/{branch}", cwd=root)
    print(run("gh", "pr", "create", "--base", base, "--head", branch, "--title", title, "--body", body, cwd=root))


def check(branch=None):
    version = read_version()
    if f"v{version}" in tags():
        sys.exit(f"v{version} is already released.")
    if branch is not None and branch != f"release/v{version}":
        sys.exit(f"The branch is {branch}, but the version in Cargo.toml is {version}.")
    if f'<release version="{version}"' not in (ROOT / METAINFO).read_text(encoding="utf-8"):
        sys.exit(f"No <release> line for {version} in {METAINFO}.")
    print(f"v{version} can be released.", file=sys.stderr)


def notes():
    since = last_tag("HEAD")
    print(changelog(pull_requests("HEAD", since), since, read_version(), repository_url()), end="")


def prepare(version, dry_run):
    run("git", "fetch", "--quiet", "--tags", "origin", "develop", "master")
    since = last_tag("origin/master")
    if since and since != last_tag("origin/develop"):
        sys.exit(f"develop does not contain {since} yet: run finish and merge its pull request first.")
    pulls = pull_requests("origin/develop", since)
    if since and not pulls:
        sys.exit(f"No pull request merged in develop since {since}: nothing to release.")
    with worktree("origin/develop") as root:
        # Nothing to merge, except after a release whose packages failed: it is in master,
        # without a tag, and its version lines would conflict with the new ones.
        run("git", "merge", "--quiet", "--no-edit", "origin/master", cwd=root)
        if version is None:
            labels = set().union(*map(label_names, pulls))
            version = next_version(since and since[1:], read_version(root), labels)
        if since and parse(version) <= parse(since[1:]):
            sys.exit(f"{version} does not come after {since}.")
        set_version(root, version)
        metainfo = root / METAINFO
        date = datetime.date.today().isoformat()
        text = add_metainfo_release(metainfo.read_text(encoding="utf-8"), version, date)
        metainfo.write_text(text, encoding="utf-8")
        body = changelog(pulls, since, version, repository_url())
        if dry_run:
            print("Tests not run: --dry-run.", file=sys.stderr)
        else:
            run_tests(root)
        # GitHub closes issues when their pull request reaches the default branch, master.
        body += "".join(f"\nCloses #{n}" for n in closed_issues(pulls))
        propose(root, f"release/v{version}", "master", f"Release v{version}", body, dry_run)


def finish(dry_run):
    run("git", "fetch", "--quiet", "--tags", "origin", "develop", "master")
    since = last_tag("origin/master")
    if since is None:
        sys.exit("No release in master yet.")
    if since == last_tag("origin/develop"):
        sys.exit(f"develop already contains {since}.")
    major, minor, patch = parse(since[1:])
    # The lowest version that can follow; prepare raises it if there are new features.
    version = f"{major}.{minor}.{patch + 1}"
    with worktree("origin/master") as root:
        set_version(root, version)
        body = f"Brings {since} back to develop, whose builds are now `{version}-dev`."
        propose(root, f"release/after-{since}", "develop", f"Start the development after {since}", body, dry_run)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("version")
    commands.add_parser("check").add_argument("--branch")
    commands.add_parser("notes")
    commands.add_parser("test").add_argument("commit", nargs="?", default="origin/develop")
    p = commands.add_parser("prepare")
    p.add_argument("version", nargs="?")
    p.add_argument("--dry-run", action="store_true")
    commands.add_parser("finish").add_argument("--dry-run", action="store_true")
    args = parser.parse_args()
    match args.command:
        case "version":
            print(read_version())
        case "check":
            check(args.branch)
        case "notes":
            notes()
        case "test":
            test(args.commit)
        case "prepare":
            prepare(args.version, args.dry_run)
        case "finish":
            finish(args.dry_run)


if __name__ == "__main__":
    main()
