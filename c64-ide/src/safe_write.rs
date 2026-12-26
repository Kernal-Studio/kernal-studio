//! Writing files without ever leaving one cut short (decision 0006).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

/// Writes a file through a temporary one next to it, renamed at the end: a
/// crash, a power cut or a full disk leaves the former content. A link stays a
/// link (the file it points to is written), the permissions are kept, and a
/// read-only file is refused.
pub fn write_atomic(path: &Path, content: &[u8]) -> io::Result<()> {
    let target = c64_toolchain::system::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let permissions = match OpenOptions::new().write(true).open(&target) {
        Ok(file) => Some(file.metadata()?.permissions()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let mut tmp = target.as_os_str().to_owned();
    tmp.push(".tmp~");
    let written = write_synced(Path::new(&tmp), content, permissions)
        .and_then(|()| fs::rename(&tmp, &target));
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

/// The content must be on the disk before the renaming is.
fn write_synced(
    path: &Path,
    content: &[u8],
    permissions: Option<fs::Permissions>,
) -> io::Result<()> {
    let mut file = File::create(path)?;
    if let Some(p) = permissions {
        file.set_permissions(p)?;
    }
    file.write_all(content)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests::TempDir;

    #[test]
    fn a_failed_write_keeps_the_former_content() {
        let tmp = TempDir::new();
        let path = tmp.0.join("c64.toml");
        write_atomic(&path, b"old").unwrap();
        write_atomic(&path, b"new").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 1);

        // The temporary file cannot be created.
        fs::create_dir(tmp.0.join("c64.toml.tmp~")).unwrap();
        assert!(write_atomic(&path, b"lost").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"new");
    }

    #[test]
    fn a_read_only_file_is_refused() {
        let tmp = TempDir::new();
        let path = tmp.0.join("game.d64");
        fs::write(&path, b"old").unwrap();
        let writable = fs::metadata(&path).unwrap().permissions();
        let mut locked = writable.clone();
        locked.set_readonly(true);
        fs::set_permissions(&path, locked).unwrap();
        // The administrator may write it all the same.
        let refused = OpenOptions::new().write(true).open(&path).is_err();
        assert_eq!(write_atomic(&path, b"new").is_err(), refused);
        if refused {
            assert_eq!(fs::read(&path).unwrap(), b"old");
        }
        // Windows does not delete a read-only file.
        fs::set_permissions(&path, writable).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn links_and_permissions_are_kept() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let tmp = TempDir::new();
        let real = tmp.0.join("dotfiles.toml");
        let link = tmp.0.join("c64.toml");
        fs::write(&real, b"old").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
        symlink(&real, &link).unwrap();
        write_atomic(&link, b"new").unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::read(&real).unwrap(), b"new");
        assert_eq!(
            fs::metadata(&real).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}
