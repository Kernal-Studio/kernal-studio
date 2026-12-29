//! Project: a folder holding sources, and its settings in `.c64/` (see
//! [`crate::project_dir`]).
//!
//! This module has no GUI code.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use c64_i18n::tr;
use c64_toolchain::package::Medium;
use serde::{Deserialize, Serialize};

use crate::project_dir;

/// Content of `.c64/project.toml`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectConfig {
    pub name: String,
    /// Main file, relative to the project root (entry point of the build).
    pub main: String,
    /// Video standard the program is built for and run on; absent: the
    /// default one of `c64.toml` (decision 0011).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<c64_core::VideoStandard>,
    /// Computer the program is written for; absent: the C64 (decision
    /// 0021).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<c64_core::Machine>,
    /// KB of RAM of a C16 with a memory expansion (32 or 64); absent: its
    /// 16 KB (decision 0022).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ram: Option<u16>,
    /// Drive 8 of a C16 or Plus/4: 1551 for the parallel drive; absent:
    /// the 1541 on the serial bus (decision 0023).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drive: Option<u16>,
    /// SID model the program is written for; absent: the default one of
    /// `c64.toml` (decision 0010).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sid_model: Option<c64_core::sid::SidModel>,
}

/// Keys of `project.toml` that are left out when they have no value (they
/// are removed from the file then).
const OPTIONAL_PROJECT_KEYS: &[&str] = &["video", "sid_model", "machine", "ram", "drive"];

/// Assembler of a project.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssemblerKind {
    /// The built-in assembler.
    KernalKompiler,
    /// Also for the projects that do not say: they were created before the
    /// built-in assembler existed.
    #[default]
    KickAss,
    /// 64tass, installed by the user (decision 0056).
    #[serde(rename = "64tass")]
    Tass,
    /// ACME, installed by the user (decision 0057).
    Acme,
}

impl AssemblerKind {
    /// Do the two read the same sources?
    pub fn same_syntax(self, other: Self) -> bool {
        let kickass = |kind| matches!(kind, Self::KernalKompiler | Self::KickAss);
        self == other || kickass(self) && kickass(other)
    }
}

/// Content of `.c64/build.toml`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildSettings {
    #[serde(default)]
    pub assembler: AssemblerKind,
    /// 64tass: `Start` and `start` are two names. Off as in 64tass itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub case_sensitive: bool,
    /// ACME: version the sources were written for, if a later one reads them
    /// otherwise (`0.94.6`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acme_dialect: Option<String>,
    /// Media made next to the PRG, to distribute the program (decision
    /// 0028): D64 disk, TAP tape, CRT cartridge.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disk: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tape: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cartridge: bool,
}

/// Keys of `build.toml` that are left out when they are off.
const OPTIONAL_BUILD_KEYS: &[&str] = &[
    "case_sensitive",
    "acme_dialect",
    "disk",
    "tape",
    "cartridge",
];

impl BuildSettings {
    /// Media to make for a program of `machine`.
    pub fn media(&self, machine: c64_core::Machine) -> Vec<Medium> {
        Medium::ALL
            .into_iter()
            .filter(|&m| self.wants(m) && m.fits(machine))
            .collect()
    }

    fn wants(&self, medium: Medium) -> bool {
        match medium {
            Medium::Disk => self.disk,
            Medium::Tape => self.tape,
            Medium::Cartridge => self.cartridge,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Project {
    pub root: PathBuf,
    pub config: ProjectConfig,
    pub build: BuildSettings,
}

/// Kind of main file offered at creation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectKind {
    Assembler,
    Basic,
}

/// Main program of an assembler project, indented by one tab.
fn asm_template(assembler: AssemblerKind, width: usize) -> String {
    match assembler {
        AssemblerKind::KernalKompiler => builtin_template(width),
        AssemblerKind::KickAss => kickass_template(width),
        AssemblerKind::Tass => tass_template(width),
        AssemblerKind::Acme => acme_template(width),
    }
}

/// For the built-in assembler: the BASIC stub is written byte by byte.
fn builtin_template(width: usize) -> String {
    let stub = crate::indent::code_block(
        &[
            ("!* = $0801 \"BASIC stub\"", ""),
            (".word next", "address of the next BASIC line"),
            (".word 10", "line number"),
            (".byte $9e", "SYS"),
            (".text \"2064\"", "$0810 in decimal"),
            (".byte 0", "end of the line"),
            ("!next:", ""),
            (".word 0", "end of the BASIC program"),
        ],
        width,
    );
    let program = crate::indent::code_block(
        &[
            ("!* = $0810 \"Program\"", ""),
            ("!start:", ""),
            ("lda #0", "black"),
            ("sta $d020", "border colour"),
            ("sta $d021", "background colour"),
            ("rts", ""),
        ],
        width,
    );
    format!(
        "// Main program\n// The BASIC stub (10 SYS 2064) lets RUN start the program.\n\n\
         {stub}\n{program}"
    )
}

fn kickass_template(width: usize) -> String {
    let header = "// Main program\n// The BASIC stub lets RUN start the program.\n\n\
                  BasicUpstart2(start)\n\n";
    let body = crate::indent::code_block(
        &[
            ("* = $0810 \"Program\"", ""),
            ("", ""),
            ("!start:", ""),
            ("lda #BLACK", ""),
            ("sta $d020", "border colour"),
            ("sta $d021", "background colour"),
            ("rts", ""),
        ],
        width,
    );
    format!("{header}{body}")
}

/// ACME writes the digits of the address one by one.
fn acme_template(width: usize) -> String {
    let block = |lines| crate::indent::code_block_with(lines, width, ";");
    let stub = block(&[
        ("!* = $0801", ""),
        ("\t!word next, 10", "next BASIC line, line number"),
        ("\t!byte $9e", "SYS and the address"),
        ("\t!byte '0' + start DIV 1000, '0' + start DIV 100 % 10", ""),
        ("\t!byte '0' + start DIV 10 % 10, '0' + start % 10, 0", ""),
        ("!next", ""),
        ("\t!word 0", "end of the BASIC program"),
    ]);
    let program = block(&[
        ("!start", ""),
        ("lda #0", "black"),
        ("sta $d020", "border colour"),
        ("sta $d021", "background colour"),
        ("rts", ""),
    ]);
    format!(
        "; Main program\n; The BASIC stub (10 SYS start) lets RUN start the program.\n\n\
         {stub}\n{program}"
    )
}

/// 64tass computes the address in the BASIC line, and labels need no colon.
fn tass_template(width: usize) -> String {
    let block = |lines| crate::indent::code_block_with(lines, width, ";");
    let stub = block(&[
        ("!* = $0801", ""),
        (".word next, 10", "next BASIC line, line number"),
        (".null $9e, format(\"%d\", start)", "SYS and the address"),
        ("!next", ""),
        (".word 0", "end of the BASIC program"),
    ]);
    let program = block(&[
        ("!start", ""),
        ("lda #0", "black"),
        ("sta $d020", "border colour"),
        ("sta $d021", "background colour"),
        ("rts", ""),
    ]);
    format!(
        "; Main program\n; The BASIC stub (10 SYS start) lets RUN start the program.\n\n\
         {stub}\n{program}"
    )
}

const BASIC_TEMPLATE: &str = "10 PRINT \"HELLO C64\"\n20 GOTO 10\n";

/// Project name valid as a folder name.
pub fn validate_name(name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(tr!("The name cannot be empty.").into());
    }
    if name == "." || name == ".." || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
    {
        return Err(tr!("The name contains forbidden characters.").into());
    }
    Ok(())
}

impl Project {
    /// Creates the folder `parent/name`, the settings and a main file.
    pub fn create(
        parent: &Path,
        name: &str,
        kind: ProjectKind,
        assembler: AssemblerKind,
    ) -> Result<Self, String> {
        validate_name(name)?;
        let name = name.trim();
        let root = parent.join(name);
        if root.exists() {
            return Err(tr!(
                "The folder {path} already exists.",
                path = root.display()
            ));
        }
        let (main, template) = match kind {
            ProjectKind::Assembler => (
                "main.asm",
                asm_template(assembler, crate::indent::tab_width()),
            ),
            ProjectKind::Basic => ("main.bas", BASIC_TEMPLATE.to_owned()),
        };
        let config = ProjectConfig {
            name: name.to_owned(),
            main: main.to_owned(),
            video: None,
            machine: None,
            ram: None,
            drive: None,
            sid_model: None,
        };
        let io_err = |e: io::Error| tr!("Cannot create the project: {error}", error = e);
        fs::create_dir_all(&root).map_err(io_err)?;
        fs::write(root.join(main), template).map_err(io_err)?;
        let project = Self {
            root,
            config,
            build: BuildSettings {
                assembler,
                ..BuildSettings::default()
            },
        };
        project.save_config()?;
        project.save_build()?;
        Ok(project)
    }

    /// Opens a folder. Without settings, the folder name is the project name
    /// and the files are created when they are first saved.
    /// The project a file is in: the nearest folder above it with settings.
    pub fn root_of(file: &Path) -> Option<PathBuf> {
        file.ancestors()
            .skip(1)
            .find(|dir| dir.join(project_dir::DIR).is_dir())
            .map(Path::to_path_buf)
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        // The path of the project file itself is accepted too.
        let root = if path.is_file() {
            let dir = path.parent().unwrap_or(path);
            match dir.parent() {
                Some(root) if dir.ends_with(project_dir::DIR) => root.to_path_buf(),
                _ => dir.to_path_buf(),
            }
        } else {
            path.to_path_buf()
        };
        if !root.is_dir() {
            return Err(tr!("{path} is not a folder.", path = root.display()));
        }
        let config = project_dir::read(&root, project_dir::PROJECT)?;
        let config = config.unwrap_or_else(|| ProjectConfig {
            name: root
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| tr!("Project").into()),
            main: guess_main(&root).unwrap_or_default(),
            video: None,
            machine: None,
            ram: None,
            drive: None,
            sid_model: None,
        });
        let build = project_dir::read(&root, project_dir::BUILD)?.unwrap_or_default();
        Ok(Self {
            root,
            config,
            build,
        })
    }

    pub fn save_config(&self) -> Result<(), String> {
        project_dir::write_with_optional(
            &self.root,
            project_dir::PROJECT,
            &self.config,
            OPTIONAL_PROJECT_KEYS,
        )
    }

    pub fn save_build(&self) -> Result<(), String> {
        project_dir::write_with_optional(
            &self.root,
            project_dir::BUILD,
            &self.build,
            OPTIONAL_BUILD_KEYS,
        )
    }

    pub fn main_path(&self) -> Option<PathBuf> {
        (!self.config.main.is_empty()).then(|| self.root.join(&self.config.main))
    }

    /// Displayed path, relative to the project root.
    pub fn relative<'a>(&self, path: &'a Path) -> &'a Path {
        path.strip_prefix(&self.root).unwrap_or(path)
    }

    /// Path relative to the root as saved in the settings, with `/`.
    pub fn relative_name(&self, path: &Path) -> String {
        self.relative(path).to_string_lossy().replace('\\', "/")
    }

    pub fn tree(&self) -> Vec<TreeNode> {
        scan_dir(&self.root)
    }
}

/// Can this file be the main one, by its extension? `.a` is usual for ACME.
pub fn is_main_source(path: &Path) -> bool {
    let is = |ext: &str| {
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(ext))
    };
    is("asm") || is("a") || is("bas")
}

/// First source file found at the root, for a folder without config.
fn guess_main(root: &Path) -> Option<String> {
    let mut candidates: Vec<String> = fs::read_dir(root)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| is_main_source(Path::new(n)))
        .collect();
    candidates.sort();
    candidates
        .iter()
        .find(|n| n.to_ascii_lowercase().starts_with("main."))
        .or(candidates.first())
        .cloned()
}

/// Node of the project tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeNode {
    pub name: String,
    pub path: PathBuf,
    /// `Some` for a folder (sorted children), `None` for a file.
    pub children: Option<Vec<TreeNode>>,
}

/// Reads a folder recursively. Hidden files and folders (name starting with
/// a dot) are skipped. Folders first, then case-insensitive alphabetical
/// order.
pub fn scan_dir(dir: &Path) -> Vec<TreeNode> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut nodes: Vec<TreeNode> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                return None;
            }
            let path = entry.path();
            let file_type = entry.file_type().ok()?;
            let children = if file_type.is_dir() || (file_type.is_symlink() && path.is_dir()) {
                // Symbolic links to folders are not followed (risk of a loop).
                Some(if file_type.is_symlink() {
                    Vec::new()
                } else {
                    scan_dir(&path)
                })
            } else {
                None
            };
            Some(TreeNode {
                name,
                path,
                children,
            })
        })
        .collect();
    nodes.sort_by(|a, b| {
        b.children
            .is_some()
            .cmp(&a.children.is_some())
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    nodes
}

/// Creates an empty file in `dir`. Refuses to overwrite an existing file.
pub fn create_file(dir: &Path, name: &str) -> Result<PathBuf, String> {
    validate_name(name)?;
    let path = dir.join(name.trim());
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| match e.kind() {
            io::ErrorKind::AlreadyExists => tr!("{path} already exists.", path = path.display()),
            _ => tr!(
                "Cannot create {path}: {error}",
                path = path.display(),
                error = e
            ),
        })?;
    Ok(path)
}

/// Renames a file or a folder within its folder. Returns the new path.
pub fn rename_entry(path: &Path, new_name: &str) -> Result<PathBuf, String> {
    validate_name(new_name)?;
    let parent = path
        .parent()
        .ok_or_else(|| tr!("{path} cannot be renamed.", path = path.display()))?;
    let target = parent.join(new_name.trim());
    if target == path {
        return Ok(target);
    }
    // `exists` follows links; a broken link with the same name counts too.
    if target.symlink_metadata().is_ok() {
        return Err(tr!("{path} already exists.", path = target.display()));
    }
    fs::rename(path, &target).map_err(|e| {
        tr!(
            "Cannot rename {path}: {error}",
            path = path.display(),
            error = e
        )
    })?;
    Ok(target)
}

/// Whether `path` can be moved into the folder `dir`: not into its own
/// folder, and a folder not into itself or one of its subfolders.
pub fn can_move(path: &Path, dir: &Path) -> bool {
    path.parent() != Some(dir) && !dir.starts_with(path)
}

/// Moves a file or a folder into the folder `dir`, keeping its name. Returns
/// the new path.
pub fn move_entry(path: &Path, dir: &Path) -> Result<PathBuf, String> {
    let name = path
        .file_name()
        .ok_or_else(|| tr!("{path} cannot be moved.", path = path.display()))?;
    if !can_move(path, dir) {
        return Err(tr!(
            "{path} cannot be moved into {dir}.",
            path = path.display(),
            dir = dir.display()
        ));
    }
    let target = dir.join(name);
    if target.symlink_metadata().is_ok() {
        return Err(tr!("{path} already exists.", path = target.display()));
    }
    fs::rename(path, &target).map_err(|e| {
        tr!(
            "Cannot move {path}: {error}",
            path = path.display(),
            error = e
        )
    })?;
    Ok(target)
}

/// Moves a file or a folder to the system trash (recoverable).
pub fn trash_entry(path: &Path) -> Result<(), String> {
    trash::delete(path).map_err(|e| {
        tr!(
            "Cannot move {path} to the trash: {error}",
            path = path.display(),
            error = e
        )
    })
}

/// Path of `path` after renaming `from` to `to` (if it is inside).
pub fn moved_path(path: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    path.strip_prefix(from).ok().map(|rest| {
        if rest.as_os_str().is_empty() {
            to.to_path_buf()
        } else {
            to.join(rest)
        }
    })
}

pub fn create_dir(dir: &Path, name: &str) -> Result<PathBuf, String> {
    validate_name(name)?;
    let path = dir.join(name.trim());
    fs::create_dir(&path).map_err(|e| match e.kind() {
        io::ErrorKind::AlreadyExists => tr!("{path} already exists.", path = path.display()),
        _ => tr!(
            "Cannot create {path}: {error}",
            path = path.display(),
            error = e
        ),
    })?;
    Ok(path)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Temporary folder removed at the end of the test.
    pub struct TempDir(pub PathBuf);

    impl TempDir {
        pub fn new() -> Self {
            static COUNTER: AtomicU32 = AtomicU32::new(0);
            let path = std::env::temp_dir().join(format!(
                "c64-ide-test-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn asm_template_is_indented_by_one_tab() {
        assert_eq!(
            asm_template(AssemblerKind::KickAss, 4),
            "// Main program\n// The BASIC stub lets RUN start the program.\n\n\
             BasicUpstart2(start)\n\n    * = $0810 \"Program\"\n\nstart:\n    lda #BLACK\n\
             \x20   sta $d020   // border colour\n    sta $d021   // background colour\n    rts\n"
        );
        assert!(asm_template(AssemblerKind::KickAss, 2).contains("\n  sta $d020 // border"));
    }

    #[test]
    fn create_then_open_project() {
        let tmp = TempDir::new();
        let project = Project::create(
            &tmp.0,
            "Demo",
            ProjectKind::Assembler,
            AssemblerKind::KernalKompiler,
        )
        .unwrap();
        assert_eq!(project.root, tmp.0.join("Demo"));
        let file = project_dir::file(&project.root, project_dir::PROJECT);
        assert!(file.is_file());
        assert!(project.main_path().unwrap().is_file());

        let reopened = Project::open(&project.root).unwrap();
        assert_eq!(reopened.config, project.config);
        assert_eq!(reopened.config.main, "main.asm");
        assert_eq!(reopened.build.assembler, AssemblerKind::KernalKompiler);

        // The project file itself is accepted too.
        let by_file = Project::open(&file).unwrap();
        assert_eq!(by_file.root, project.root);
    }

    #[test]
    fn machine_of_a_project() {
        use c64_core::Machine;
        let tmp = TempDir::new();
        let mut project = Project::create(
            &tmp.0,
            "Demo",
            ProjectKind::Assembler,
            AssemblerKind::KernalKompiler,
        )
        .unwrap();
        let file = project_dir::file(&project.root, project_dir::PROJECT);
        let text = || fs::read_to_string(&file).unwrap();
        assert_eq!(project.config.machine, None, "a C64");
        assert!(!text().contains("machine"));
        project.config.machine = Some(Machine::C128);
        project.save_config().unwrap();
        assert!(text().contains("machine = \"c128\""), "{}", text());
        let reopened = Project::open(&project.root).unwrap();
        assert_eq!(reopened.config.machine, Some(Machine::C128));
        project.config.machine = None;
        project.save_config().unwrap();
        assert!(!text().contains("machine"), "{}", text());
    }

    #[test]
    fn video_standard_of_a_project() {
        use c64_core::VideoStandard;
        let tmp = TempDir::new();
        let mut project = Project::create(
            &tmp.0,
            "Demo",
            ProjectKind::Assembler,
            AssemblerKind::KernalKompiler,
        )
        .unwrap();
        let file = project_dir::file(&project.root, project_dir::PROJECT);
        let text = || fs::read_to_string(&file).unwrap();
        assert_eq!(project.config.video, None, "the default one");
        assert!(!text().contains("video"));
        project.config.video = Some(VideoStandard::Ntsc);
        project.save_config().unwrap();
        assert!(text().contains("video = \"ntsc\""), "{}", text());
        let reopened = Project::open(&project.root).unwrap();
        assert_eq!(reopened.config.video, Some(VideoStandard::Ntsc));
        // Back to the default: the key goes, a comment of the user stays.
        fs::write(&file, format!("# mine\n{}", text())).unwrap();
        project.config.video = None;
        project.save_config().unwrap();
        assert!(
            !text().contains("video") && text().contains("# mine"),
            "{}",
            text()
        );
    }

    #[test]
    fn sid_model_of_a_project() {
        use c64_core::sid::SidModel;
        let tmp = TempDir::new();
        let mut project = Project::create(
            &tmp.0,
            "Tune",
            ProjectKind::Assembler,
            AssemblerKind::KernalKompiler,
        )
        .unwrap();
        let file = project_dir::file(&project.root, project_dir::PROJECT);
        let text = || fs::read_to_string(&file).unwrap();
        assert!(!text().contains("sid_model"));
        project.config.sid_model = Some(SidModel::Mos8580);
        project.save_config().unwrap();
        assert!(text().contains("sid_model = \"8580\""), "{}", text());
        let reopened = Project::open(&project.root).unwrap();
        assert_eq!(reopened.config.sid_model, Some(SidModel::Mos8580));
        project.config.sid_model = None;
        project.save_config().unwrap();
        assert!(!text().contains("sid_model"), "{}", text());
    }

    #[test]
    fn builtin_template_builds_without_anything_installed() {
        let tmp = TempDir::new();
        let project = Project::create(
            &tmp.0,
            "Demo",
            ProjectKind::Assembler,
            AssemblerKind::KernalKompiler,
        )
        .unwrap();
        let build = c64_toolchain::builtin::assemble(
            &project.main_path().unwrap(),
            &project.root.join("build"),
        )
        .unwrap();
        assert!(build.success, "{}", build.log);
        let prg = fs::read(build.prg.unwrap()).unwrap();
        assert_eq!(
            prg[..14],
            [1, 8, 0x0b, 8, 10, 0, 0x9e, b'2', b'0', b'6', b'4', 0, 0, 0]
        );
        assert_eq!(
            prg[2 + 0x0f..],
            [0xa9, 0, 0x8d, 0x20, 0xd0, 0x8d, 0x21, 0xd0, 0x60]
        );
    }

    #[test]
    fn project_built_with_64tass() {
        let tmp = TempDir::new();
        let mut project =
            Project::create(&tmp.0, "Demo", ProjectKind::Assembler, AssemblerKind::Tass).unwrap();
        let file = project_dir::file(&project.root, project_dir::BUILD);
        let text = || fs::read_to_string(&file).unwrap();
        assert!(text().contains("assembler = \"64tass\""), "{}", text());
        assert!(!text().contains("case_sensitive"));
        project.build.case_sensitive = true;
        project.save_build().unwrap();
        assert_eq!(Project::open(&project.root).unwrap().build, project.build);
        let main = fs::read_to_string(project.main_path().unwrap()).unwrap();
        assert!(main.contains("\nstart\n") && main.contains("   ; border colour"));
        assert!(!main.contains("//"), "{main}");
    }

    #[test]
    fn project_built_with_acme() {
        let tmp = TempDir::new();
        let mut project =
            Project::create(&tmp.0, "Demo", ProjectKind::Assembler, AssemblerKind::Acme).unwrap();
        let file = project_dir::file(&project.root, project_dir::BUILD);
        let text = || fs::read_to_string(&file).unwrap();
        assert!(text().contains("assembler = \"acme\""), "{}", text());
        assert!(!text().contains("dialect"));
        project.build.acme_dialect = Some("0.94.6".into());
        project.save_build().unwrap();
        assert_eq!(Project::open(&project.root).unwrap().build, project.build);
        project.build.acme_dialect = None;
        project.save_build().unwrap();
        assert!(!text().contains("dialect"));
        let main = fs::read_to_string(project.main_path().unwrap()).unwrap();
        assert!(main.contains("\nstart\n") && main.contains("\n    !word next, 10"));

        let old = tmp.0.join("old");
        fs::create_dir(&old).unwrap();
        fs::write(old.join("intro.a"), "").unwrap();
        assert_eq!(Project::open(&old).unwrap().config.main, "intro.a");
    }

    #[test]
    fn folder_without_settings_opens_untouched() {
        let tmp = TempDir::new();
        fs::write(tmp.0.join("game.asm"), "").unwrap();
        let project = Project::open(&tmp.0).unwrap();
        assert_eq!(project.config.main, "game.asm");
        assert_eq!(project.build.assembler, AssemblerKind::KickAss);
        assert!(!tmp.0.join(project_dir::DIR).exists());
        // The path of a settings file opens the project too.
        project.save_config().unwrap();
        let file = project_dir::file(&tmp.0, project_dir::PROJECT);
        assert_eq!(Project::open(&file).unwrap().root, tmp.0);
    }

    #[test]
    fn create_refuses_existing_folder_and_bad_names() {
        let tmp = TempDir::new();
        Project::create(
            &tmp.0,
            "Demo",
            ProjectKind::Basic,
            AssemblerKind::KernalKompiler,
        )
        .unwrap();
        assert!(
            Project::create(
                &tmp.0,
                "Demo",
                ProjectKind::Basic,
                AssemblerKind::KernalKompiler
            )
            .is_err()
        );
        assert!(
            Project::create(
                &tmp.0,
                "  ",
                ProjectKind::Basic,
                AssemblerKind::KernalKompiler
            )
            .is_err()
        );
        assert!(
            Project::create(
                &tmp.0,
                "a/b",
                ProjectKind::Basic,
                AssemblerKind::KernalKompiler
            )
            .is_err()
        );
    }

    #[test]
    fn open_folder_without_config() {
        let tmp = TempDir::new();
        fs::write(tmp.0.join("zeta.asm"), "").unwrap();
        fs::write(tmp.0.join("main.asm"), "").unwrap();
        let project = Project::open(&tmp.0).unwrap();
        assert_eq!(project.config.main, "main.asm");
    }

    #[test]
    fn tree_sorted_and_hidden_skipped() {
        let tmp = TempDir::new();
        fs::write(tmp.0.join("b.asm"), "").unwrap();
        fs::write(tmp.0.join("A.asm"), "").unwrap();
        fs::write(tmp.0.join(".hidden"), "").unwrap();
        fs::create_dir(tmp.0.join("lib")).unwrap();
        fs::write(tmp.0.join("lib").join("macros.asm"), "").unwrap();

        let tree = scan_dir(&tmp.0);
        let names: Vec<_> = tree.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["lib", "A.asm", "b.asm"]);
        assert_eq!(tree[0].children.as_ref().unwrap()[0].name, "macros.asm");
    }

    #[test]
    fn create_file_and_dir() {
        let tmp = TempDir::new();
        let dir = create_dir(&tmp.0, "src").unwrap();
        let file = create_file(&dir, "sprites.asm").unwrap();
        assert!(file.is_file());
        assert!(create_file(&dir, "sprites.asm").is_err());
        assert!(create_dir(&tmp.0, "src").is_err());
    }

    #[test]
    fn rename_file_and_conflicts() {
        let tmp = TempDir::new();
        let a = create_file(&tmp.0, "a.asm").unwrap();
        create_file(&tmp.0, "b.asm").unwrap();
        assert!(
            rename_entry(&a, "b.asm")
                .unwrap_err()
                .contains("already exists")
        );
        assert!(rename_entry(&a, "x/y.asm").is_err());
        let c = rename_entry(&a, "c.asm").unwrap();
        assert!(c.is_file() && !a.exists());
        assert_eq!(rename_entry(&c, "c.asm").unwrap(), c);
    }

    #[test]
    fn move_entries_between_folders() {
        let tmp = TempDir::new();
        let src = create_dir(&tmp.0, "src").unwrap();
        let sub = create_dir(&src, "sub").unwrap();
        let a = create_file(&tmp.0, "a.asm").unwrap();
        let moved = move_entry(&a, &src).unwrap();
        assert_eq!(moved, src.join("a.asm"));
        assert!(moved.is_file() && !a.exists());
        // Into its own folder, into itself, into a subfolder: refused.
        assert!(move_entry(&moved, &src).is_err());
        assert!(move_entry(&src, &src).is_err());
        assert!(move_entry(&src, &sub).is_err());
        // Name already taken in the target.
        create_file(&tmp.0, "a.asm").unwrap();
        assert!(
            move_entry(&moved, &tmp.0)
                .unwrap_err()
                .contains("already exists")
        );
        // A folder moves with its content.
        let new_sub = move_entry(&sub, &tmp.0).unwrap();
        assert!(new_sub.is_dir() && !sub.exists());
    }

    #[test]
    fn moved_paths_follow_renamed_dir() {
        let from = Path::new("/p/lib");
        let to = Path::new("/p/src");
        assert_eq!(
            moved_path(Path::new("/p/lib/a.asm"), from, to),
            Some(PathBuf::from("/p/src/a.asm"))
        );
        assert_eq!(moved_path(from, from, to), Some(to.to_path_buf()));
        assert_eq!(moved_path(Path::new("/p/library.asm"), from, to), None);
    }

    /// The media are off by default and leave no key in `build.toml` then;
    /// a cartridge is only made for a C64.
    #[test]
    fn media_of_the_build() {
        use c64_core::Machine;
        let dir = TempDir::new();
        let mut p = Project::create(
            &dir.0,
            "Game",
            ProjectKind::Assembler,
            AssemblerKind::KernalKompiler,
        )
        .unwrap();
        let text = |p: &Project| std::fs::read_to_string(p.root.join(".c64/build.toml")).unwrap();
        assert!(p.build.media(Machine::C64).is_empty());
        assert_eq!(text(&p).trim(), "assembler = \"kernalkompiler\"");
        p.build.disk = true;
        p.build.cartridge = true;
        p.save_build().unwrap();
        let read = Project::open(&p.root).unwrap().build;
        assert_eq!(read, p.build);
        assert_eq!(read.media(Machine::C64), [Medium::Disk, Medium::Cartridge]);
        assert_eq!(read.media(Machine::Plus4), [Medium::Disk]);
        p.build.cartridge = false;
        p.save_build().unwrap();
        assert!(!text(&p).contains("cartridge"));
    }
}
