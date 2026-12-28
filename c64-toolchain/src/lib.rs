//! Build toolchain: KernalKompiler, the built-in assembler ([`builtin`]), or KickAss (a Java
//! JAR), 64tass ([`tass`]) or ACME ([`acme`]) run as a subprocess, and the tokenizer of the BASIC programs ([`basic`]). All give the
//! same [`BuildOutput`].
//!
//! The errors of KickAss are read from the file written by the `-asminfo` option (a stable
//! format, documented by KickAss), not from the console text.
//! Reference version: KickAss 5.25.

pub mod acme;
mod asminfo;
pub mod basic;
pub mod builtin;
mod debuginfo;
pub mod package;
mod symbols;
pub mod system;
pub mod tass;

use std::path::{Path, PathBuf};

use c64_i18n::tr;

pub use asminfo::parse_asminfo;
pub use debuginfo::{BasicLine, DebugInfo, LineRange, RealPaths, parse_debug_info, same_file};
pub use symbols::{Symbol, parse_symbols};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

/// Error or warning from the assembler, with its position in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    /// File concerned (absolute path), if known.
    pub file: Option<PathBuf>,
    /// Line and column, counted from 1.
    pub line: usize,
    pub column: usize,
    pub message: String,
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        match &self.file {
            Some(file) => write!(
                f,
                "{}:{}:{}: {kind}: {}",
                file.display(),
                self.line,
                self.column,
                self.message
            ),
            None => write!(f, "{kind}: {}", self.message),
        }
    }
}

/// Result of a build.
#[derive(Debug, Clone)]
pub struct BuildOutput {
    pub success: bool,
    /// PRG produced (only on success).
    pub prg: Option<PathBuf>,
    pub diagnostics: Vec<Diagnostic>,
    pub symbols: Vec<Symbol>,
    /// Lines ↔ addresses mapping (success only).
    pub debug: Option<DebugInfo>,
    /// Disk, tape and cartridge made from the PRG ([`package`]).
    pub packages: Vec<package::Package>,
    /// Full output of the assembler, for the output panel.
    pub log: String,
}

/// What builds the main file of a project.
#[derive(Debug, Clone)]
pub enum Assembler {
    /// The built-in one ([`builtin`]), which needs nothing installed.
    KernalKompiler,
    KickAss(KickAss),
    Tass(tass::Tass),
    Acme(acme::Acme),
    /// For a BASIC program ([`basic`]).
    Basic,
    /// For a BASIC 7.0 program of the C128 (decision 0021).
    Basic7,
    /// For a BASIC 3.5 program of the C16 and Plus/4 (decision 0022).
    Basic35,
}

impl Assembler {
    /// Builds `source`; the PRG goes to `out_dir`, named after the source
    /// file.
    pub fn assemble(&self, source: &Path, out_dir: &Path) -> Result<BuildOutput, String> {
        self.assemble_with(source, out_dir, &[])
    }

    /// [`Self::assemble`] with preprocessor symbols defined from the start,
    /// as `-define` does for KickAss (`PAL` or `NTSC` for a project). A
    /// BASIC program has no preprocessor: they are ignored.
    pub fn assemble_with(
        &self,
        source: &Path,
        out_dir: &Path,
        defines: &[String],
    ) -> Result<BuildOutput, String> {
        match self {
            Self::KernalKompiler => builtin::assemble_with(source, out_dir, defines),
            Self::KickAss(ka) => ka.assemble_with(source, out_dir, defines),
            Self::Tass(tass) => tass.assemble_with(source, out_dir, defines),
            Self::Acme(acme) => acme.assemble_with(source, out_dir, defines),
            Self::Basic => basic::build(source, out_dir),
            Self::Basic7 => basic::build_for(source, out_dir, basic::Dialect::V7),
            Self::Basic35 => basic::build_for(source, out_dir, basic::Dialect::V35),
        }
    }
}

/// Creates `out_dir` and removes the files of the previous build of
/// `source`: an old result must not pass for the new one. Returns the full
/// path of the folder and the name of the files, without extension.
fn prepare_output<'a>(
    source: &'a Path,
    out_dir: &Path,
) -> Result<(PathBuf, &'a std::ffi::OsStr), String> {
    std::fs::create_dir_all(out_dir).map_err(|e| {
        tr!(
            "Cannot create {path}: {error}",
            path = out_dir.display(),
            error = e
        )
    })?;
    let out_dir = system::canonicalize(out_dir)
        .map_err(|e| tr!("{path}: {error}", path = out_dir.display(), error = e))?;
    let stem = source
        .file_stem()
        .ok_or_else(|| tr!("Invalid source name: {path}", path = source.display()))?;
    for ext in [
        "prg",
        "sym",
        "asminfo.txt",
        "dbg",
        "lst",
        "labels.txt",
        "symbols.txt",
        "errors.txt",
    ] {
        let _ = std::fs::remove_file(out_dir.join(stem).with_extension(ext));
    }
    Ok((out_dir, stem))
}

/// Error for an assembler that failed without a readable one: the end of its
/// output.
fn unexplained(name: &str, log: &str, status: std::process::ExitStatus) -> Diagnostic {
    let tail: Vec<&str> = log
        .lines()
        .rev()
        .filter(|l| !l.trim().is_empty())
        .take(3)
        .collect();
    Diagnostic {
        severity: Severity::Error,
        file: None,
        line: 0,
        column: 0,
        message: if tail.is_empty() {
            tr!("{name} failed ({status})", name = name, status = status)
        } else {
            tail.into_iter().rev().collect::<Vec<_>>().join(" / ")
        },
    }
}

/// KickAss configuration: the JAR and the Java command.
#[derive(Debug, Clone)]
pub struct KickAss {
    pub java: PathBuf,
    pub jar: PathBuf,
}

impl KickAss {
    pub fn new(jar: impl Into<PathBuf>) -> Self {
        Self {
            java: PathBuf::from("java"),
            jar: jar.into(),
        }
    }

    pub fn with_java(mut self, java: impl Into<PathBuf>) -> Self {
        self.java = java.into();
        self
    }

    /// Version announced by KickAss run without a file ("Kick Assembler
    /// v5.25"), or the reason of the failure.
    pub fn version(&self) -> Result<String, String> {
        if !self.jar.is_file() {
            return Err(tr!("JAR not found: {path}", path = self.jar.display()));
        }
        let output = system::command(&self.java)
            .arg("-jar")
            .arg(&self.jar)
            .output()
            .map_err(|e| {
                tr!(
                    "Cannot run {program}: {error}",
                    program = self.java.display(),
                    error = e
                )
            })?;
        let text = String::from_utf8_lossy(&output.stdout);
        text.lines()
            .find_map(|l| {
                let i = l.find("Kick Assembler v")?;
                let v = &l[i + "Kick Assembler ".len()..];
                Some(format!(
                    "KickAss {}",
                    v.split_whitespace().next().unwrap_or(v)
                ))
            })
            .ok_or_else(|| {
                let err = String::from_utf8_lossy(&output.stderr);
                let first = err.lines().next().unwrap_or("").trim();
                tr!("this JAR is not KickAss ({detail})", detail = first)
            })
    }

    /// Assembles `source`; the PRG, the symbols and the report go to `out_dir`,
    /// named after the source file (`main.asm` → `main.prg`, `main.sym`).
    pub fn assemble(&self, source: &Path, out_dir: &Path) -> Result<BuildOutput, String> {
        self.assemble_with(source, out_dir, &[])
    }

    /// [`Self::assemble`] with `-define name` for each symbol.
    pub fn assemble_with(
        &self,
        source: &Path,
        out_dir: &Path,
        defines: &[String],
    ) -> Result<BuildOutput, String> {
        if !self.jar.is_file() {
            return Err(tr!(
                "KickAss.jar not found: {path} (see File ▸ Settings ▸ Tools ▸ Assembler)",
                path = self.jar.display()
            ));
        }
        let (out_dir, stem) = prepare_output(source, out_dir)?;
        let prg = out_dir.join(stem).with_extension("prg");
        let sym = out_dir.join(stem).with_extension("sym");
        let info = out_dir.join(stem).with_extension("asminfo.txt");
        let dbg = out_dir.join(stem).with_extension("dbg");

        let output = system::command(&self.java)
            .arg("-jar")
            .arg(&self.jar)
            .arg(source)
            .arg("-odir")
            .arg(&out_dir)
            .arg("-o")
            .arg(&prg)
            .arg("-symbolfile")
            .arg("-debugdump")
            .args(["-asminfo", "errors|files", "-asminfofile"])
            .arg(&info)
            .args(defines.iter().flat_map(|d| ["-define", d.as_str()]))
            .current_dir(source.parent().unwrap_or(Path::new(".")))
            .output()
            .map_err(|e| {
                tr!(
                    "Cannot run {program}: {error}",
                    program = self.java.display(),
                    error = e
                )
            })?;

        let mut log = String::from_utf8_lossy(&output.stdout).into_owned();
        log.push_str(&String::from_utf8_lossy(&output.stderr));

        let mut diagnostics = std::fs::read_to_string(&info)
            .map(|text| parse_asminfo(&text))
            .unwrap_or_default();
        let success = output.status.success() && prg.is_file();
        if !success && !diagnostics.iter().any(|d| d.severity == Severity::Error) {
            // No Java, invalid JAR…
            diagnostics.push(unexplained("KickAss", &log, output.status));
        }
        let symbols = std::fs::read_to_string(&sym)
            .map(|text| parse_symbols(&text))
            .unwrap_or_default();
        let debug = std::fs::read_to_string(&dbg)
            .ok()
            .filter(|_| success)
            .map(|text| parse_debug_info(&text));
        Ok(BuildOutput {
            success,
            debug,
            prg: success.then_some(prg),
            diagnostics,
            symbols,
            packages: Vec::new(),
            log,
        })
    }
}
