//! What differs from one operating system to another when running programs
//! and naming files.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Full path of a file or folder, links resolved. On Windows, without the
/// `\\?\` prefix of the standard library when the path can do without it:
/// many programs do not understand it.
pub use dunce::canonicalize;

/// Folders searched before the PATH. On macOS, a program started from the
/// Finder gets a minimal PATH without Homebrew; and `/usr/bin/java` is always
/// there, even when no Java is installed, so these folders come first.
const EXTRA_DIRS: &[&str] = if cfg!(target_os = "macos") {
    &[
        "/opt/homebrew/bin",
        "/opt/homebrew/opt/openjdk/bin",
        "/usr/local/bin",
        "/usr/local/opt/openjdk/bin",
    ]
} else {
    &[]
};

/// Folders where programs are looked for, in order.
fn search_dirs() -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    EXTRA_DIRS
        .iter()
        .map(PathBuf::from)
        .chain(std::env::split_paths(&path))
        .collect()
}

/// Looks for a program by its name, without extension.
pub fn find_program(name: &str) -> Option<PathBuf> {
    find_in(&search_dirs(), name)
}

fn find_in(dirs: &[PathBuf], name: &str) -> Option<PathBuf> {
    let exts: &[&str] = if cfg!(windows) {
        &["exe", "bat", "cmd"]
    } else {
        &[""]
    };
    dirs.iter().find_map(|dir| {
        exts.iter()
            .map(|e| dir.join(name).with_extension(e))
            .find(|p| p.is_file())
    })
}

/// Command that runs `program` (a path, or a name to look for) in the
/// background: on Windows, no console window appears.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    let program = program.as_ref();
    let mut command = if EXTRA_DIRS.is_empty() {
        Command::new(program)
    } else {
        let is_name = Path::new(program).components().count() == 1;
        let found = program.to_str().filter(|_| is_name).and_then(find_program);
        let mut command = Command::new(found.as_deref().map_or(program, Path::as_os_str));
        // The program may itself run others (Git: gpg, credential helpers).
        if let Ok(path) = std::env::join_paths(search_dirs()) {
            command.env("PATH", path);
        }
        command
    };
    hide_console(&mut command);
    command
}

#[cfg(windows)]
fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console(_command: &mut Command) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_found_in_the_order_of_the_folders() {
        let root = std::env::temp_dir().join(format!("ks-system-{}", std::process::id()));
        let (a, b) = (root.join("a"), root.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let file = if cfg!(windows) { "tool.exe" } else { "tool" };
        std::fs::write(b.join(file), "").unwrap();
        let dirs = [a.clone(), b.clone()];
        assert_eq!(find_in(&dirs, "tool"), Some(b.join(file)));
        std::fs::write(a.join(file), "").unwrap();
        assert_eq!(find_in(&dirs, "tool"), Some(a.join(file)));
        assert_eq!(find_in(&dirs, "other"), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn canonical_paths_have_no_verbatim_prefix() {
        let dir = canonicalize(std::env::temp_dir()).unwrap();
        assert!(dir.is_absolute());
        assert!(!dir.to_string_lossy().starts_with(r"\\?\"));
    }
}
