//! Replaces the program by the package of a newer release (decision 0004).
//!
//! The package is received, checked and unpacked in a folder next to the program, then
//! takes its place by a rename: an error or an interruption leaves the program as it was.
//! The running one goes on until it is restarted.

use crate::config::System;
use crate::version::Package;
use c64_i18n::tr;
use std::ffi::OsString;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::time::Duration;

/// Largest accepted package (they are about 15 MB).
const MAX_SIZE: u64 = 256 * 1024 * 1024;
/// Start of the name of the working folder, next to the program.
const WORK_PREFIX: &str = ".kernal-studio-update-";
/// Age from which a working folder is no longer the one of an update in progress.
const STALE: Duration = Duration::from_secs(3600);
/// Name of the program in the Windows package.
const WINDOWS_PROGRAM: &str = "kernal-studio.exe";

/// The running program, when it comes from one of the published packages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Program {
    /// The AppImage file.
    AppImage(PathBuf),
    /// `kernal-studio.exe`.
    Windows(PathBuf),
    /// The `.app` folder.
    MacApp(PathBuf),
}

impl Program {
    /// `None`: built from the sources, or installed in a way that only its installer can
    /// update.
    pub fn running() -> Option<Self> {
        let env = |name| std::env::var_os(name).map(PathBuf::from);
        Self::find(
            System::CURRENT,
            &std::env::current_exe().ok()?,
            env("APPIMAGE"),
            env("APPDIR"),
        )
    }

    fn find(
        os: System,
        exe: &Path,
        appimage: Option<PathBuf>,
        appdir: Option<PathBuf>,
    ) -> Option<Self> {
        match os {
            // The variables are inherited: those of another AppImage, from which the IDE
            // was started, do not count.
            System::Freedesktop => (exe.starts_with(appdir?)).then_some(Self::AppImage(appimage?)),
            System::Windows => {
                (exe.file_name()? == WINDOWS_PROGRAM).then(|| Self::Windows(exe.to_owned()))
            }
            System::MacOs => {
                let app = exe.ancestors().nth(3)?;
                // macOS runs an application not moved from where it was downloaded from a
                // read-only copy, which says nothing of the original.
                let translocated = exe
                    .components()
                    .any(|c| c.as_os_str() == "AppTranslocation");
                (app.extension()? == "app" && !translocated).then(|| Self::MacApp(app.to_owned()))
            }
        }
    }

    fn path(&self) -> &Path {
        match self {
            Self::AppImage(p) | Self::Windows(p) | Self::MacApp(p) => p,
        }
    }

    /// Name of the package that updates this program, as made by the scripts of
    /// `packaging/`.
    pub fn package_name(&self, version: &str) -> String {
        self.package_name_for(version, std::env::consts::ARCH)
    }

    fn package_name_for(&self, version: &str, arch: &str) -> String {
        match self {
            Self::AppImage(_) => format!("kernal-studio-{version}-linux-{arch}.AppImage"),
            Self::Windows(_) => format!("kernal-studio-{version}-windows-{arch}.zip"),
            Self::MacApp(_) => {
                let arch = if arch == "aarch64" { "arm64" } else { arch };
                format!("kernal-studio-{version}-macos-{arch}.dmg")
            }
        }
    }
}

/// What the thread sends.
#[derive(Debug, PartialEq)]
pub enum Event {
    /// Part received, from 0 to 1.
    Progress(f32),
    /// The program is replaced, or the error to show.
    Done(Result<(), String>),
}

/// Downloads and installs `package` in the place of `program`; `wake` is called after each
/// event. Dropping the receiver abandons the download.
pub fn start(
    program: Program,
    package: Package,
    wake: impl Fn() + Send + 'static,
) -> mpsc::Receiver<Event> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let progress = |part| {
            let going_on = tx.send(Event::Progress(part)).is_ok();
            wake();
            going_on
        };
        let result = install(&program, &package, || fetch(&package.url), progress);
        let _ = tx.send(Event::Done(result));
        wake();
    });
    rx
}

fn fetch(url: &str) -> Result<Box<dyn Read>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        // Even on a slow connection.
        .timeout_recv_body(Some(Duration::from_secs(3600)))
        .https_only(true)
        .build()
        .into();
    let response = agent
        .get(url)
        .header("User-Agent", "Kernal-Studio")
        .call()
        .map_err(|e| tr!("Cannot reach GitHub: {error}", error = e))?;
    Ok(Box::new(
        response
            .into_body()
            .into_with_config()
            .limit(MAX_SIZE)
            .reader(),
    ))
}

/// Folder next to the program, on the same file system, removed at the end.
struct WorkDir(PathBuf);

impl WorkDir {
    fn new(program: &Path) -> Result<Self, String> {
        let parent = program.parent().unwrap_or(Path::new("."));
        // An abandoned update may still be removing its own.
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let dir = parent.join(format!(
            "{WORK_PREFIX}{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&dir).map_err(|e| {
            tr!(
                "The folder of the program cannot be changed ({path}): {error}",
                path = parent.display(),
                error = e
            )
        })?;
        Ok(Self(dir))
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        // On Windows, the running program is still in it: `clean` removes it later.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn install(
    program: &Program,
    package: &Package,
    fetch: impl FnOnce() -> Result<Box<dyn Read>, String>,
    progress: impl Fn(f32) -> bool,
) -> Result<(), String> {
    // First, so as not to download for nothing.
    let work = WorkDir::new(program.path())?;
    let bytes = receive(&mut *fetch()?, package.size, &progress)?;
    if c64_docs::pack::sha256(&bytes) != package.sha256 {
        return Err(tr!("The downloaded package is damaged. The program was not changed.").into());
    }
    let new = match program {
        Program::AppImage(_) => write_program(&work.0.join("new"), &bytes),
        Program::Windows(_) => {
            unzip_program(&bytes).and_then(|exe| write_program(&work.0.join("new.exe"), &exe))
        }
        Program::MacApp(_) => copy_app(&work.0, &bytes),
    }
    .map_err(|e| tr!("The new version cannot be prepared: {error}", error = e))?;
    // Abandoned since the end of the download: the program must not change any more.
    if !progress(1.0) {
        return Err(tr!("The download was interrupted.").into());
    }
    replace(program.path(), &new, &work.0.join("old"))
        .map_err(|e| tr!("The program cannot be replaced: {error}", error = e))
}

fn receive(
    from: &mut dyn Read,
    size: u64,
    progress: impl Fn(f32) -> bool,
) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut percent = 0;
    loop {
        let n = from
            .read(&mut buffer)
            .map_err(|e| tr!("Cannot reach GitHub: {error}", error = e))?;
        if n == 0 {
            return Ok(bytes);
        }
        bytes.extend_from_slice(&buffer[..n]);
        let now = bytes.len() as u64 * 100 / size.max(1);
        if now != percent {
            percent = now;
            if !progress((now as f32 / 100.0).min(1.0)) {
                return Err(tr!("The download was interrupted.").into());
            }
        }
    }
}

fn write_program(path: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    let write = || {
        let mut file = std::fs::File::create(path)?;
        std::io::Write::write_all(&mut file, bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(std::fs::Permissions::from_mode(0o755))?;
        }
        // On the disk before it takes the place of the program.
        file.sync_all()
    };
    write().map_err(|e: std::io::Error| e.to_string())?;
    Ok(path.to_owned())
}

/// The program in the Windows package, which holds one folder.
fn unzip_program(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let file = archive.by_index(i).map_err(|e| e.to_string())?;
        // `Compress-Archive` of old versions of PowerShell writes backslashes.
        let is_program = file
            .name()
            .is_ok_and(|n| n.rsplit(['/', '\\']).next() == Some(WINDOWS_PROGRAM));
        if is_program {
            let mut exe = Vec::new();
            file.take(MAX_SIZE)
                .read_to_end(&mut exe)
                .map_err(|e| e.to_string())?;
            return Ok(exe);
        }
    }
    Err(tr!("{file} is missing", file = WINDOWS_PROGRAM))
}

/// Copies the application out of the disk image, with the tools of macOS.
fn copy_app(work: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    let (image, volume, app) = (
        work.join("package.dmg"),
        work.join("volume"),
        work.join("new.app"),
    );
    std::fs::write(&image, bytes).map_err(|e| e.to_string())?;
    run(Command::new("/usr/bin/hdiutil")
        .args([
            "attach",
            "-nobrowse",
            "-readonly",
            "-noautoopen",
            "-mountpoint",
        ])
        .args([&volume, &image]))?;
    let copied = run(Command::new("/usr/bin/ditto")
        .arg(volume.join("Kernal Studio.app"))
        .arg(&app));
    let detached = run(Command::new("/usr/bin/hdiutil")
        .args(["detach", "-force"])
        .arg(&volume));
    copied.and(detached)?;
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict"])
        .arg(&app))?;
    Ok(app)
}

fn run(command: &mut Command) -> Result<(), String> {
    let output = command.output().map_err(|e| e.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    let error = String::from_utf8_lossy(&output.stderr);
    Err(format!(
        "{}: {}",
        command.get_program().to_string_lossy(),
        error.trim()
    ))
}

/// Puts `new` at `path`; what was there goes to `old`, and comes back on failure.
fn replace(path: &Path, new: &Path, old: &Path) -> std::io::Result<()> {
    // A file is replaced at once, except the running one on Windows, which can only be
    // moved.
    if cfg!(unix) && path.is_file() {
        return std::fs::rename(new, path);
    }
    std::fs::rename(path, old)?;
    std::fs::rename(new, path).inspect_err(|_| {
        let _ = std::fs::rename(old, path);
    })
}

/// Removes, in a thread, what the previous updates could not: the program that was running
/// on Windows, an update cut by the end of the IDE.
pub fn clean() {
    if let Some(program) = Program::running() {
        std::thread::spawn(move || {
            if let Some(dir) = program.path().parent() {
                clean_dir(dir, STALE);
            }
        });
    }
}

fn clean_dir(dir: &Path, age: Duration) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let ours = entry.file_name().to_string_lossy().starts_with(WORK_PREFIX);
        // Not the one of another window of the IDE that is updating.
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|e| e >= age));
        if ours && old {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

static RESTART: AtomicBool = AtomicBool::new(false);

/// The program is started again once this one has ended.
pub fn restart_at_exit() {
    RESTART.store(true, Ordering::Relaxed);
}

/// Called when the window is closed and everything is saved: starts the new version if
/// [`restart_at_exit`] asked for it, on the same configuration. It opens the last project
/// by itself.
pub fn restart_if_asked(config: Option<&Path>) {
    if !RESTART.load(Ordering::Relaxed) {
        return;
    }
    if let Some(program) = Program::running()
        && let Err(e) = restart_command(&program, config).spawn()
    {
        eprintln!("cannot restart {}: {e}", program.path().display());
    }
}

fn restart_command(program: &Program, config: Option<&Path>) -> Command {
    let args: Vec<OsString> = config
        .map(|c| vec!["--config".into(), c.into()])
        .unwrap_or_default();
    match program {
        Program::MacApp(app) => {
            let mut command = Command::new("/usr/bin/open");
            command.arg("-n").arg(app);
            if !args.is_empty() {
                command.arg("--args").args(args);
            }
            command
        }
        // The AppImage stays mounted as long as someone holds a pipe that its programs
        // inherit: the new version must not keep the old one.
        Program::AppImage(path) => {
            let mut command = Command::new("/bin/sh");
            command
                .args([
                    "-c",
                    "exec 3>&- 4>&- 5>&- 6>&- 7>&- 8>&- 9>&-; exec \"$0\" \"$@\"",
                ])
                .arg(path)
                .args(args);
            command
        }
        Program::Windows(path) => {
            let mut command = Command::new(path);
            command.args(args);
            command
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests::TempDir;

    fn package(bytes: &[u8]) -> Package {
        Package {
            url: String::new(),
            sha256: c64_docs::pack::sha256(bytes),
            size: bytes.len() as u64,
        }
    }

    fn source(bytes: &[u8]) -> Result<Box<dyn Read>, String> {
        Ok(Box::new(Cursor::new(bytes.to_vec())))
    }

    /// Names in a folder.
    fn names(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    #[test]
    fn programs_that_can_be_updated() {
        let find = |os, exe: &str, image: Option<&str>, dir: Option<&str>| {
            Program::find(
                os,
                Path::new(exe),
                image.map(Into::into),
                dir.map(Into::into),
            )
        };
        let linux = System::Freedesktop;
        let mounted = "/tmp/.mount_k/usr/bin/kernal-studio";
        let (image, dir) = (Some("/home/a/ks.AppImage"), Some("/tmp/.mount_k"));
        assert_eq!(
            find(linux, mounted, image, dir),
            Some(Program::AppImage("/home/a/ks.AppImage".into()))
        );
        // Installed by install.sh, alone or started from another AppImage.
        let installed = "/home/a/.local/bin/kernal-studio";
        assert_eq!(find(linux, installed, None, None), None);
        assert_eq!(find(linux, installed, image, dir), None);

        assert_eq!(
            find(System::Windows, "/ks/kernal-studio.exe", None, None),
            Some(Program::Windows("/ks/kernal-studio.exe".into()))
        );
        assert_eq!(
            find(System::Windows, "/target/release/c64-ide.exe", None, None),
            None
        );

        let mac = |app: &str| {
            let exe = format!("{app}/Contents/MacOS/kernal-studio");
            find(System::MacOs, &exe, None, None)
        };
        assert_eq!(
            mac("/Applications/Kernal Studio.app"),
            Some(Program::MacApp("/Applications/Kernal Studio.app".into()))
        );
        assert_eq!(mac("/private/AppTranslocation/X/d/Kernal Studio.app"), None);
        assert_eq!(
            find(System::MacOs, "/ks/target/release/c64-ide", None, None),
            None
        );
    }

    /// The names of the files of the v0.1.0 release.
    #[test]
    fn package_names() {
        let name = |p: Program, arch| p.package_name_for("0.1.0", arch);
        assert_eq!(
            name(Program::AppImage("a".into()), "x86_64"),
            "kernal-studio-0.1.0-linux-x86_64.AppImage"
        );
        assert_eq!(
            name(Program::Windows("a".into()), "x86_64"),
            "kernal-studio-0.1.0-windows-x86_64.zip"
        );
        assert_eq!(
            name(Program::MacApp("a".into()), "aarch64"),
            "kernal-studio-0.1.0-macos-arm64.dmg"
        );
    }

    #[test]
    fn an_appimage_is_replaced() {
        let tmp = TempDir::new();
        let path = tmp.0.join("ks.AppImage");
        std::fs::write(&path, "old").unwrap();
        let new = vec![7; 200_000];
        let last = std::cell::Cell::new(0.0);
        let progress = |part| {
            last.set(part);
            true
        };
        let program = Program::AppImage(path.clone());
        install(&program, &package(&new), || source(&new), progress).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), new);
        assert_eq!(last.get(), 1.0);
        assert_eq!(names(&tmp.0), ["ks.AppImage"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
    }

    #[test]
    fn a_windows_program_is_taken_out_of_its_package() {
        let tmp = TempDir::new();
        let path = tmp.0.join(WINDOWS_PROGRAM);
        std::fs::write(&path, "old").unwrap();
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, content) in [("README.md", "read me"), (WINDOWS_PROGRAM, "new")] {
            zip.start_file(format!("kernal-studio-0.2.0/{name}"), options)
                .unwrap();
            std::io::Write::write_all(&mut zip, content.as_bytes()).unwrap();
        }
        let bytes = zip.finish().unwrap().into_inner();
        let program = Program::Windows(path.clone());
        install(&program, &package(&bytes), || source(&bytes), |_| true).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert_eq!(names(&tmp.0), [WINDOWS_PROGRAM]);

        let empty = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let empty = empty.finish().unwrap().into_inner();
        assert!(install(&program, &package(&empty), || source(&empty), |_| true).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
    }

    /// What was there comes back when the new one cannot take its place.
    #[test]
    fn a_folder_is_replaced_or_comes_back() {
        let tmp = TempDir::new();
        let (app, new, old) = (tmp.0.join("K.app"), tmp.0.join("new"), tmp.0.join("old"));
        std::fs::create_dir(&app).unwrap();
        std::fs::write(app.join("v1"), "").unwrap();
        assert!(replace(&app, &new, &old).is_err());
        assert_eq!(names(&app), ["v1"]);
        std::fs::create_dir(&new).unwrap();
        std::fs::write(new.join("v2"), "").unwrap();
        replace(&app, &new, &old).unwrap();
        assert_eq!(names(&app), ["v2"]);
    }

    #[test]
    fn the_program_stays_on_error() {
        let tmp = TempDir::new();
        let path = tmp.0.join("ks.AppImage");
        std::fs::write(&path, "old").unwrap();
        let program = Program::AppImage(path.clone());
        let good = package(&[1; 1000]);
        // Damaged, cut, abandoned, offline.
        assert!(install(&program, &good, || source(&[2; 1000]), |_| true).is_err());
        assert!(install(&program, &good, || source(&[1; 900]), |_| true).is_err());
        assert!(install(&program, &good, || source(&[1; 1000]), |_| false).is_err());
        // Abandoned once everything is received.
        let calls = std::cell::Cell::new(0);
        let late = |_| {
            calls.set(calls.get() + 1);
            calls.get() < 2
        };
        assert!(install(&program, &good, || source(&[1; 1000]), late).is_err());
        assert_eq!(calls.get(), 2);
        let offline = || Err("offline".to_owned());
        assert_eq!(
            install(&program, &good, offline, |_| true),
            Err("offline".into())
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
        assert_eq!(names(&tmp.0), ["ks.AppImage"]);
    }

    #[test]
    fn only_old_working_folders_are_removed() {
        let tmp = TempDir::new();
        let work = tmp.0.join(format!("{WORK_PREFIX}1"));
        std::fs::create_dir(&work).unwrap();
        std::fs::create_dir(tmp.0.join("other")).unwrap();
        clean_dir(&tmp.0, STALE);
        assert!(work.exists());
        clean_dir(&tmp.0, Duration::ZERO);
        assert_eq!(names(&tmp.0), ["other"]);
    }

    #[test]
    fn restarting_keeps_the_configuration() {
        let args = |p: Program, c: Option<&str>| {
            let command = restart_command(&p, c.map(Path::new));
            let args = command.get_args().map(|a| a.to_str().unwrap().to_owned());
            args.collect::<Vec<_>>().join(" ")
        };
        assert_eq!(args(Program::Windows("k".into()), None), "");
        assert!(
            args(Program::AppImage("k".into()), Some("c.toml")).ends_with(" k --config c.toml")
        );
        assert_eq!(
            args(Program::Windows("k".into()), Some("c.toml")),
            "--config c.toml"
        );
        assert_eq!(
            args(Program::MacApp("K.app".into()), Some("c.toml")),
            "-n K.app --args --config c.toml"
        );
    }
}
