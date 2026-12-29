//! Launcher, icon and file types of the AppImage in the applications menu of the user (decision 0003).
//! `packaging/linux/install.sh` does the same for a program installed from the sources.

use crate::update::Program;
use crate::version::VERSION;
use c64_i18n::tr;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const TEMPLATE: &str = include_str!("../../packaging/linux/kernal-studio.desktop");
const ICON: &[u8] = include_bytes!("../../assets/icons/kernal-studio.svg");
const FILE_TYPES: &[u8] = include_bytes!("../../packaging/linux/kernal-studio-mime.xml");
/// Keys that only the launchers written here have.
const APPIMAGE_KEY: &str = "X-KernalStudio-AppImage";
const VERSION_KEY: &str = "X-KernalStudio-Version";

/// What the applications menu of the user has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Absent,
    /// The launcher of this AppImage.
    Mine,
    /// The launcher of another AppImage, which still exists.
    OtherAppImage(PathBuf),
    /// Not written here: by install.sh, or by hand.
    Foreign,
}

/// The launcher of the running AppImage.
#[derive(Debug, Clone)]
pub struct Launcher {
    /// `~/.local/share`.
    data: PathBuf,
    appimage: PathBuf,
}

impl Launcher {
    /// `None` if the program does not run from an AppImage.
    pub fn running() -> Option<Self> {
        let Some(Program::AppImage(appimage)) = Program::running() else {
            return None;
        };
        let var = |name| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
        };
        let data = var("XDG_DATA_HOME").or_else(|| Some(var("HOME")?.join(".local/share")))?;
        Some(Self { data, appimage })
    }

    /// The `.desktop` file.
    pub fn file(&self) -> PathBuf {
        self.data.join("applications/kernal-studio.desktop")
    }

    fn icon(&self) -> PathBuf {
        self.data
            .join("icons/hicolor/scalable/apps/kernal-studio.svg")
    }

    fn file_types(&self) -> PathBuf {
        self.data.join("mime/packages/kernal-studio.xml")
    }

    pub fn state(&self) -> State {
        let text = match std::fs::read(self.file()) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(e) if e.kind() == ErrorKind::NotFound => return State::Absent,
            Err(_) => return State::Foreign,
        };
        match value(&text, APPIMAGE_KEY).map(PathBuf::from) {
            None => State::Foreign,
            // Moved or renamed: the launcher follows.
            Some(path) if path == self.appimage || !path.exists() => State::Mine,
            Some(path) => State::OtherAppImage(path),
        }
    }

    /// Writes the launcher, the icon and the file types, whatever was there.
    pub fn install(&self) -> Result<(), String> {
        let entry = self.entry()?;
        write(&self.icon(), ICON)?;
        write(&self.file_types(), FILE_TYPES)?;
        write(&self.file(), entry.as_bytes())?;
        self.refresh();
        Ok(())
    }

    /// Removes the launcher, the icon and the file types, if they were written here.
    pub fn remove(&self) -> Result<(), String> {
        if self.state() != State::Mine {
            return Ok(());
        }
        for path in [self.file(), self.icon(), self.file_types()] {
            match std::fs::remove_file(&path) {
                Err(e) if e.kind() != ErrorKind::NotFound => {
                    return Err(tr!(
                        "Cannot delete {path}: {error}",
                        path = path.display(),
                        error = e
                    ));
                }
                _ => {}
            }
        }
        self.refresh();
        Ok(())
    }

    /// Start of the IDE: writes the launcher again if the AppImage was moved or updated
    /// since. The one of someone else, or none, stays as it is.
    pub fn follow(&self) -> Result<(), String> {
        if self.state() != State::Mine {
            return Ok(());
        }
        let text = std::fs::read_to_string(self.file()).unwrap_or_default();
        let current = value(&text, APPIMAGE_KEY).map(PathBuf::from).as_ref()
            == Some(&self.appimage)
            && value(&text, VERSION_KEY).as_deref() == Some(VERSION);
        if current { Ok(()) } else { self.install() }
    }

    /// The template of `packaging/`, for this AppImage.
    fn entry(&self) -> Result<String, String> {
        let path = self
            .appimage
            .to_str()
            .filter(|p| !p.contains(char::is_control))
            .ok_or_else(|| {
                tr!(
                    "The path of the AppImage cannot be written in a launcher: {path}",
                    path = self.appimage.display()
                )
            })?;
        let mut entry = String::new();
        for line in TEMPLATE.lines().filter(|l| !l.starts_with('#')) {
            match line.split_once('=') {
                // Desktops hide the launcher once the AppImage is deleted.
                Some(("TryExec", _)) => entry += &format!("TryExec={}", escape(path)),
                Some(("Exec", value)) => {
                    let arguments = value.strip_prefix("kernal-studio").unwrap_or_default();
                    entry += &format!("Exec={}{arguments}", escape(&quote(path)));
                }
                _ => entry += line,
            }
            entry.push('\n');
        }
        entry += "# Kernal Studio writes this file again when it is moved or updated.\n\
                  # Without the next line, it leaves it alone.\n";
        entry += &format!("{APPIMAGE_KEY}={}\n{VERSION_KEY}={VERSION}\n", escape(path));
        Ok(entry)
    }

    /// Tells the desktop, in a thread; without these tools, it sees the changes later. Same
    /// as `refresh_caches` in install.sh.
    fn refresh(&self) {
        let data = self.data.clone();
        std::thread::spawn(move || {
            run("update-mime-database", &[], &data.join("mime"));
            run(
                "update-desktop-database",
                &["-q"],
                &data.join("applications"),
            );
            // A cache left by another application hides the icons it does not know.
            let icons = data.join("icons/hicolor");
            if icons.join("icon-theme.cache").exists() || icons.join("index.theme").exists() {
                run("gtk-update-icon-cache", &["-q", "-f", "-t"], &icons);
            }
        });
    }
}

fn run(program: &str, options: &[&str], folder: &Path) {
    let _ = Command::new(program)
        .args(options)
        .arg(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn write(path: &Path, content: &[u8]) -> Result<(), String> {
    path.parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| crate::safe_write::write_atomic(path, content))
        .map_err(|e| {
            tr!(
                "Cannot write {path}: {error}",
                path = path.display(),
                error = e
            )
        })
}

/// An argument of `Exec`, between quotes (Desktop Entry Specification, "The Exec key").
fn quote(argument: &str) -> String {
    let mut quoted = String::from("\"");
    for c in argument.chars() {
        match c {
            '"' | '`' | '$' | '\\' => quoted.extend(['\\', c]),
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

/// Escaping of every text value, on top of the one of `Exec`.
fn escape(value: &str) -> String {
    value.replace('\\', "\\\\")
}

/// Value of a key of a `.desktop` file.
fn value(text: &str, key: &str) -> Option<String> {
    text.lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
        .map(|v| v.replace("\\\\", "\\"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests::TempDir;
    use std::fs;

    fn launcher(tmp: &TempDir, name: &str) -> Launcher {
        let appimage = tmp.0.join(name);
        fs::write(&appimage, "").unwrap();
        Launcher {
            data: tmp.0.join("share"),
            appimage,
        }
    }

    #[test]
    fn added_then_removed() {
        let tmp = TempDir::new();
        let launcher = launcher(&tmp, "ks.AppImage");
        assert_eq!(launcher.state(), State::Absent);
        // Nothing is written without being asked.
        launcher.follow().unwrap();
        assert_eq!(launcher.state(), State::Absent);

        launcher.install().unwrap();
        assert_eq!(launcher.state(), State::Mine);
        let text = fs::read_to_string(launcher.file()).unwrap();
        assert_eq!(
            value(&text, "TryExec").unwrap(),
            launcher.appimage.to_str().unwrap()
        );
        assert!(text.contains("\nIcon=kernal-studio\n"), "{text}");
        assert!(!text.contains("install.sh"), "{text}");
        assert_eq!(fs::read(launcher.icon()).unwrap(), ICON);
        assert_eq!(fs::read(launcher.file_types()).unwrap(), FILE_TYPES);

        launcher.remove().unwrap();
        assert_eq!(launcher.state(), State::Absent);
        assert!(!launcher.icon().exists());
        assert!(!launcher.file_types().exists());
    }

    #[test]
    fn follows_an_appimage_moved_or_updated() {
        let tmp = TempDir::new();
        let old = launcher(&tmp, "old.AppImage");
        old.install().unwrap();
        let new = launcher(&tmp, "new.AppImage");
        // Two copies: the launcher stays the one of the first.
        assert_eq!(new.state(), State::OtherAppImage(old.appimage.clone()));
        new.follow().unwrap();
        assert_eq!(old.state(), State::Mine);

        fs::remove_file(&old.appimage).unwrap();
        new.follow().unwrap();
        let text = fs::read_to_string(new.file()).unwrap();
        assert_eq!(
            value(&text, APPIMAGE_KEY).unwrap(),
            new.appimage.to_str().unwrap()
        );

        let before = text.replace(
            &format!("{VERSION_KEY}={VERSION}"),
            "X-KernalStudio-Version=0",
        );
        fs::write(new.file(), before).unwrap();
        new.follow().unwrap();
        assert_eq!(fs::read_to_string(new.file()).unwrap(), text);
    }

    #[test]
    fn a_foreign_launcher_is_left_alone() {
        let tmp = TempDir::new();
        let launcher = launcher(&tmp, "ks.AppImage");
        fs::create_dir_all(launcher.file().parent().unwrap()).unwrap();
        fs::write(launcher.file(), TEMPLATE).unwrap();
        assert_eq!(launcher.state(), State::Foreign);
        launcher.follow().unwrap();
        launcher.remove().unwrap();
        assert_eq!(fs::read_to_string(launcher.file()).unwrap(), TEMPLATE);
        // Asked for: replaced.
        launcher.install().unwrap();
        assert_eq!(launcher.state(), State::Mine);
    }

    /// A type missing from the launcher would open nothing.
    #[test]
    fn the_launcher_opens_every_file_type() {
        let entry = value(TEMPLATE, "MimeType").unwrap();
        let types: Vec<&str> = std::str::from_utf8(FILE_TYPES)
            .unwrap()
            .split("<mime-type type=\"")
            .skip(1)
            .map(|t| t.split('"').next().unwrap())
            .collect();
        assert_eq!(types.len(), 8);
        for name in types {
            assert!(entry.split(';').any(|e| e == name), "{name}");
        }
    }

    #[test]
    fn special_characters_of_the_path_are_escaped() {
        let launcher = Launcher {
            data: PathBuf::new(),
            appimage: r#"/a b/$x "50%" \k.AppImage"#.into(),
        };
        let entry = launcher.entry().unwrap();
        let exec = entry.lines().find(|l| l.starts_with("Exec=")).unwrap();
        assert_eq!(exec, r#"Exec="/a b/\\$x \\"50%%\\" \\\\k.AppImage" %f"#);
        assert_eq!(
            Path::new(&value(&entry, APPIMAGE_KEY).unwrap()),
            launcher.appimage
        );
        let launcher = Launcher {
            data: PathBuf::new(),
            appimage: "/a\nExec=b".into(),
        };
        assert!(launcher.entry().is_err());
    }
}
