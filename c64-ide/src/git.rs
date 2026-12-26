//! Git repository of the project: calls to the system `git` command.
//!
//! The command is used rather than a library: it picks up the user's
//! configuration (identity, default branch, SSH keys, credential helper for
//! pushing) without reimplementing anything.
//!
//! This module has no GUI code.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use c64_i18n::tr;

/// Kind of a change, on the index side or the working copy side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Change {
    Modified,
    Added,
    Deleted,
    Renamed,
    /// File that Git does not track yet.
    Untracked,
    /// Unresolved merge conflict.
    Conflict,
}

impl Change {
    fn from_code(c: u8) -> Option<Change> {
        match c {
            b'M' | b'T' => Some(Change::Modified),
            b'A' => Some(Change::Added),
            b'D' => Some(Change::Deleted),
            b'R' | b'C' => Some(Change::Renamed),
            _ => None,
        }
    }

    /// Letter shown next to the file name.
    pub fn letter(self) -> &'static str {
        match self {
            Change::Modified => "M",
            Change::Added => "A",
            Change::Deleted => "D",
            Change::Renamed => "R",
            Change::Untracked => "U",
            Change::Conflict => "!",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Change::Modified => tr!("modified"),
            Change::Added => tr!("added"),
            Change::Deleted => tr!("deleted"),
            Change::Renamed => tr!("renamed"),
            Change::Untracked => tr!("new, untracked"),
            Change::Conflict => tr!("in conflict"),
        }
    }
}

/// A changed file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Absolute path (under the project folder).
    pub path: PathBuf,
    /// Staged change (ready to commit).
    pub staged: Option<Change>,
    /// Change of the working copy, not staged yet.
    pub unstaged: Option<Change>,
}

impl Entry {
    /// Most telling change, for the project tree.
    pub fn change(&self) -> Change {
        match (self.staged, self.unstaged) {
            (_, Some(Change::Conflict)) | (Some(Change::Conflict), _) => Change::Conflict,
            (Some(Change::Added), _) => Change::Added,
            (_, Some(c)) => c,
            (Some(c), None) => c,
            (None, None) => Change::Modified,
        }
    }
}

/// State of the repository.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// Current branch; `None`: detached HEAD.
    pub branch: Option<String>,
    /// HEAD commit; `None`: no commit yet.
    pub head: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub entries: Vec<Entry>,
}

impl Status {
    pub fn staged(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| e.staged.is_some())
    }

    pub fn unstaged(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| e.unstaged.is_some())
    }
}

/// The repository that holds the project folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repo {
    /// Project folder, where the commands run.
    workdir: PathBuf,
    /// Path of the project folder in the repository (empty at the root).
    prefix: String,
}

/// Runs `git` in `dir`; returns its standard output, or its error message.
fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    git_os(dir, args.iter().map(std::ffi::OsStr::new))
}

fn git_os<'a>(
    dir: &Path,
    args: impl IntoIterator<Item = &'a std::ffi::OsStr>,
) -> Result<String, String> {
    let out = c64_toolchain::system::command("git")
        .args(args)
        .current_dir(dir)
        // Never ask anything in an invisible terminal (credentials…).
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                tr!("Git is not installed or cannot be found.").to_owned()
            } else {
                tr!("Cannot run git: {error}", error = e)
            }
        })?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        let out = String::from_utf8_lossy(&out.stdout);
        let msg = if err.trim().is_empty() { out } else { err };
        Err(msg.trim().to_owned())
    }
}

impl Repo {
    /// Repository that holds `dir`, if any. Error if git is missing.
    pub fn discover(dir: &Path) -> Result<Option<Repo>, String> {
        // git missing: error; git answering "not a repository": no repository.
        git(dir, &["--version"])?;
        Ok(git(dir, &["rev-parse", "--show-prefix"])
            .ok()
            .map(|prefix| Repo {
                workdir: dir.to_path_buf(),
                prefix: prefix.trim_end_matches(['\n', '\r']).to_owned(),
            }))
    }

    /// Creates a repository in `dir`, with a `.gitignore` for the files the
    /// IDE produces if there is none.
    pub fn init(dir: &Path) -> Result<Repo, String> {
        git(dir, &["init", "-q"])?;
        let ignore = dir.join(".gitignore");
        if !ignore.exists() {
            std::fs::write(&ignore, "# Programs built by the IDE\n/build/\n")
                .map_err(|e| tr!("Cannot write .gitignore: {error}", error = e))?;
        }
        Repo::discover(dir)?.ok_or_else(|| tr!("The new repository cannot be found.").to_owned())
    }

    fn run(&self, args: &[&str]) -> Result<String, String> {
        git(&self.workdir, args)
    }

    /// Runs git with file paths at the end of the command.
    fn run_paths(&self, args: &[&str], paths: &[PathBuf]) -> Result<String, String> {
        let rel: Vec<&Path> = paths.iter().map(|p| self.relative(p)).collect();
        let all = args
            .iter()
            .map(std::ffi::OsStr::new)
            .chain([std::ffi::OsStr::new("--")])
            .chain(rel.iter().map(|p| p.as_os_str()));
        git_os(&self.workdir, all)
    }

    fn relative<'a>(&self, path: &'a Path) -> &'a Path {
        path.strip_prefix(&self.workdir).unwrap_or(path)
    }

    /// Path given by git (relative to the repository root) to an absolute path
    /// under the project.
    fn absolute(&self, repo_path: &str) -> Option<PathBuf> {
        let rest = repo_path.strip_prefix(self.prefix.as_str())?;
        Some(self.workdir.join(rest))
    }

    /// State of the project files (not of the rest of the repository).
    pub fn status(&self) -> Result<Status, String> {
        let out = self.run(&[
            // Read every few seconds: must not lock the index, which would make a git
            // command typed in a terminal at that moment fail.
            "--no-optional-locks",
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--untracked-files=all",
            "--",
            ".",
        ])?;
        Ok(self.parse_status(&out))
    }

    fn parse_status(&self, out: &str) -> Status {
        let mut status = Status::default();
        let mut fields = out.split('\0');
        while let Some(line) = fields.next() {
            if let Some(header) = line.strip_prefix("# ") {
                let (key, value) = header.split_once(' ').unwrap_or((header, ""));
                match key {
                    "branch.oid" if value != "(initial)" => status.head = Some(value.into()),
                    "branch.head" if value != "(detached)" => status.branch = Some(value.into()),
                    "branch.upstream" => status.upstream = Some(value.into()),
                    "branch.ab" => {
                        for part in value.split(' ') {
                            if let Some(n) = part.strip_prefix('+') {
                                status.ahead = n.parse().unwrap_or(0);
                            } else if let Some(n) = part.strip_prefix('-') {
                                status.behind = n.parse().unwrap_or(0);
                            }
                        }
                    }
                    _ => {}
                }
                continue;
            }
            let bytes = line.as_bytes();
            let (staged, unstaged, path) = match bytes.first() {
                // Changed: "1 XY sub mH mI mW hH hI path".
                Some(b'1') => match line.splitn(9, ' ').collect::<Vec<_>>()[..] {
                    [_, xy, .., path] => {
                        let xy = xy.as_bytes();
                        (Change::from_code(xy[0]), Change::from_code(xy[1]), path)
                    }
                    _ => continue,
                },
                // Renamed: "2 XY sub mH mI mW hH hI score path", then the old
                // path in the next field.
                Some(b'2') => {
                    fields.next();
                    match line.splitn(10, ' ').collect::<Vec<_>>()[..] {
                        [_, xy, .., path] => {
                            let xy = xy.as_bytes();
                            (Change::from_code(xy[0]), Change::from_code(xy[1]), path)
                        }
                        _ => continue,
                    }
                }
                // Conflict: "u XY sub m1 m2 m3 mW h1 h2 h3 path".
                Some(b'u') => match line.splitn(11, ' ').last() {
                    Some(path) => (None, Some(Change::Conflict), path),
                    None => continue,
                },
                Some(b'?') => (None, Some(Change::Untracked), &line[2..]),
                _ => continue,
            };
            if let Some(path) = self.absolute(path) {
                status.entries.push(Entry {
                    path,
                    staged,
                    unstaged,
                });
            }
        }
        status
    }

    /// Local branches, sorted.
    pub fn branches(&self) -> Result<Vec<String>, String> {
        let out = self.run(&["for-each-ref", "--format=%(refname:short)", "refs/heads"])?;
        let mut list: Vec<String> = out.lines().map(str::to_owned).collect();
        list.sort();
        Ok(list)
    }

    /// Checks that Git accepts a branch name.
    pub fn check_branch_name(&self, name: &str) -> Result<(), String> {
        if name.trim().is_empty() {
            return Err(tr!("The branch name cannot be empty.").into());
        }
        self.run(&["check-ref-format", "--branch", name])
            .map(|_| ())
            .map_err(|_| tr!("\"{name}\" is not a valid branch name.", name = name))
    }

    /// Creates a branch from HEAD and switches to it.
    pub fn create_branch(&self, name: &str) -> Result<(), String> {
        self.check_branch_name(name)?;
        self.run(&["switch", "-q", "-c", name]).map(|_| ())
    }

    /// Switches to another branch (refused by git if local changes would be
    /// overwritten).
    pub fn switch(&self, name: &str) -> Result<(), String> {
        self.run(&["switch", "-q", name]).map(|_| ())
    }

    /// Stages files (a deletion is staged too).
    pub fn stage(&self, paths: &[PathBuf]) -> Result<(), String> {
        self.run_paths(&["add", "-A"], paths).map(|_| ())
    }

    /// Stages all the changes of the project.
    pub fn stage_all(&self) -> Result<(), String> {
        self.run(&["add", "-A", "--", "."]).map(|_| ())
    }

    /// Unstages files (the working copy does not change).
    pub fn unstage(&self, paths: &[PathBuf], has_head: bool) -> Result<(), String> {
        if has_head {
            self.run_paths(&["restore", "--staged"], paths)
        } else {
            // No commit yet: nothing to restore, empty the index.
            self.run_paths(&["rm", "--cached", "-r", "-q"], paths)
        }
        .map(|_| ())
    }

    /// Commits the index. Returns git's summary (first line).
    pub fn commit(&self, message: &str) -> Result<String, String> {
        if message.trim().is_empty() {
            return Err(tr!("The commit message cannot be empty.").into());
        }
        let out = self.run(&["commit", "-m", message])?;
        Ok(out.lines().next().unwrap_or_default().to_owned())
    }

    /// Configured remotes.
    pub fn remotes(&self) -> Result<Vec<String>, String> {
        Ok(self.run(&["remote"])?.lines().map(str::to_owned).collect())
    }

    /// Command pushing the current branch: `git push`, or, without an
    /// upstream branch, `git push -u <remote> <branch>` (`origin` preferably).
    /// Run separately: pushing can take long.
    pub fn push_command(&self, status: &Status) -> Result<PushJob, String> {
        let Some(branch) = &status.branch else {
            return Err(tr!("HEAD is detached: switch to a branch to push.").into());
        };
        if status.head.is_none() {
            return Err(tr!("Nothing to push: the branch has no commit.").into());
        }
        let args = if status.upstream.is_some() {
            vec!["push".to_owned()]
        } else {
            let remotes = self.remotes()?;
            let remote = remotes
                .iter()
                .find(|r| *r == "origin")
                .or(remotes.first())
                .ok_or(tr!(
                    "No remote repository: add one with \"git remote add origin <url>\"."
                ))?;
            vec!["push".into(), "-u".into(), remote.clone(), branch.clone()]
        };
        Ok(PushJob {
            dir: self.workdir.clone(),
            args,
        })
    }

    /// Content of a file in the last commit of the branch (HEAD), with Windows
    /// line endings turned into `\n` as in the editor. `None` if the file is
    /// not there (new, no commit yet).
    pub fn head_text(&self, path: &Path) -> Option<String> {
        let rel = self.relative(path).to_string_lossy().replace('\\', "/");
        let spec = format!("HEAD:./{rel}");
        let text = self.run(&["show", &spec]).ok()?;
        Some(if text.contains("\r\n") {
            text.replace("\r\n", "\n")
        } else {
            text
        })
    }
}

/// Push to the remote repository, to run off the UI thread.
pub struct PushJob {
    dir: PathBuf,
    args: Vec<String>,
}

impl PushJob {
    pub fn describe(&self) -> String {
        format!("git {}", self.args.join(" "))
    }

    pub fn run(self) -> Result<String, String> {
        let args: Vec<&str> = self.args.iter().map(String::as_str).collect();
        // git writes the push report to standard error.
        git(&self.dir, &args).map(|_| tr!("Branch pushed.").to_owned())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::project::tests::TempDir;
    use std::fs;

    pub(crate) fn setup() -> Option<(TempDir, Repo)> {
        let tmp = TempDir::new();
        let dir = tmp.0.clone();
        if git(&dir, &["--version"]).is_err() {
            eprintln!("git missing: test skipped");
            return None;
        }
        let repo = Repo::init(&dir).unwrap();
        for (k, v) in [
            ("user.name", "Test"),
            ("user.email", "test@example.invalid"),
            ("commit.gpgsign", "false"),
            // Git for Windows turns it on: switching branches would rewrite the
            // files with "\r\n".
            ("core.autocrlf", "false"),
        ] {
            git(&dir, &["config", k, v]).unwrap();
        }
        Some((tmp, repo))
    }

    #[test]
    fn not_a_repo() {
        let tmp = TempDir::new();
        // Temporary folders are not in a repository.
        if let Ok(found) = Repo::discover(&tmp.0) {
            assert!(found.is_none());
        }
    }

    #[test]
    fn init_stage_commit_and_branches() {
        let Some((tmp, repo)) = setup() else { return };
        let dir = &tmp.0;
        assert!(dir.join(".gitignore").is_file());
        fs::write(dir.join("main.asm"), "rts\n").unwrap();
        fs::create_dir(dir.join("build")).unwrap();
        fs::write(dir.join("build/main.prg"), "x").unwrap();

        let st = repo.status().unwrap();
        assert!(st.head.is_none());
        let main = dir.join("main.asm");
        let entry = st.entries.iter().find(|e| e.path == main).unwrap();
        assert_eq!(entry.change(), Change::Untracked);
        // The build folder is ignored.
        assert!(
            !st.entries
                .iter()
                .any(|e| e.path.starts_with(dir.join("build")))
        );

        repo.stage(std::slice::from_ref(&main)).unwrap();
        let st = repo.status().unwrap();
        assert_eq!(st.staged().count(), 1);
        repo.unstage(std::slice::from_ref(&main), false).unwrap();
        assert_eq!(repo.status().unwrap().staged().count(), 0);

        repo.stage_all().unwrap();
        assert!(repo.commit("  ").is_err());
        repo.commit("First commit").unwrap();
        let st = repo.status().unwrap();
        assert!(st.head.is_some());
        assert!(st.entries.is_empty());
        assert_eq!(repo.head_text(&main).as_deref(), Some("rts\n"));

        fs::write(&main, "nop\nrts\n").unwrap();
        let st = repo.status().unwrap();
        assert_eq!(st.entries.len(), 1);
        assert_eq!(st.entries[0].change(), Change::Modified);
        repo.stage(std::slice::from_ref(&main)).unwrap();
        repo.unstage(std::slice::from_ref(&main), true).unwrap();
        assert_eq!(repo.status().unwrap().unstaged().count(), 1);

        let first = st.branch.clone().unwrap();
        assert!(repo.create_branch("bad name").is_err());
        repo.stage_all().unwrap();
        repo.create_branch("trial").unwrap();
        repo.commit("On trial").unwrap();
        assert_eq!(repo.status().unwrap().branch.as_deref(), Some("trial"));
        let branches = repo.branches().unwrap();
        assert!(branches.contains(&first) && branches.contains(&"trial".to_owned()));
        repo.switch(&first).unwrap();
        assert_eq!(fs::read_to_string(&main).unwrap(), "rts\n");

        // Without a remote, pushing is refused with an explanation.
        let st = repo.status().unwrap();
        assert!(repo.push_command(&st).is_err());
    }

    #[test]
    fn project_in_a_subfolder() {
        let Some((tmp, _)) = setup() else { return };
        let sub = tmp.0.join("game");
        fs::create_dir(&sub).unwrap();
        fs::write(sub.join("a.asm"), "rts\n").unwrap();
        fs::write(tmp.0.join("elsewhere.txt"), "x").unwrap();
        let repo = Repo::discover(&sub).unwrap().unwrap();
        let st = repo.status().unwrap();
        assert_eq!(st.entries.len(), 1);
        assert_eq!(st.entries[0].path, sub.join("a.asm"));
        repo.stage_all().unwrap();
        repo.commit("c").unwrap();
        assert_eq!(repo.head_text(&sub.join("a.asm")).as_deref(), Some("rts\n"));
    }

    #[test]
    fn parse_renames_and_conflicts() {
        let repo = Repo {
            workdir: PathBuf::from("/p"),
            prefix: String::new(),
        };
        let out = "# branch.oid abc\0# branch.head main\0# branch.upstream origin/main\0\
                   # branch.ab +2 -1\0\
                   2 R. N... 100644 100644 100644 h1 h2 R100 new name.asm\0old.asm\0\
                   u UU N... 100644 100644 100644 100644 h1 h2 h3 conflict.asm\0\
                   1 .M N... 100644 100644 100644 h1 h2 a b.asm\0? x.asm\0";
        let st = repo.parse_status(out);
        assert_eq!(st.branch.as_deref(), Some("main"));
        assert_eq!((st.ahead, st.behind), (2, 1));
        let paths: Vec<_> = st.entries.iter().map(|e| e.path.clone()).collect();
        assert_eq!(
            paths,
            ["new name.asm", "conflict.asm", "a b.asm", "x.asm"].map(|p| Path::new("/p").join(p))
        );
        assert_eq!(st.entries[0].change(), Change::Renamed);
        assert_eq!(st.entries[1].change(), Change::Conflict);
        assert_eq!(st.entries[2].change(), Change::Modified);
    }
}
