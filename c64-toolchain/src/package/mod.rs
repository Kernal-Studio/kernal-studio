//! Media made from a built program, to distribute it: D64 disk, TAP tape
//! and CRT cartridge (decision 0028).

use std::path::{Path, PathBuf};

use c64_core::tape::Tape;
use c64_core::{Cartridge, Machine, image, prg};
use c64_i18n::tr;

use crate::{BuildOutput, Diagnostic, Severity, builtin};

const LOADER: &str = include_str!("cartridge_loader.asm");
/// Page of bank 0 where the program starts, after the loader.
const PROGRAM_PAGE: usize = 0x81;
/// The cartridge copies the program from the cassette buffer.
const CARTRIDGE_LOWEST: u16 = 0x0400;

/// Kinds of media.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Medium {
    Disk,
    Tape,
    Cartridge,
}

impl Medium {
    pub const ALL: [Self; 3] = [Self::Disk, Self::Tape, Self::Cartridge];

    pub fn extension(self) -> &'static str {
        match self {
            Self::Disk => "d64",
            Self::Tape => "tap",
            Self::Cartridge => "crt",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Disk => tr!("Disk"),
            Self::Tape => tr!("Tape"),
            Self::Cartridge => tr!("Cartridge"),
        }
    }

    /// Can a program of this machine be put on it?
    pub fn fits(self, machine: Machine) -> bool {
        match self {
            Self::Disk | Self::Tape => true,
            // Magic Desk is a C64 board.
            Self::Cartridge => machine == Machine::C64,
        }
    }
}

/// What to make after a build.
#[derive(Debug, Clone)]
pub struct Packaging {
    /// Name of the disk, of the file on it, of the tape and of the cartridge.
    pub title: String,
    pub machine: Machine,
    pub media: Vec<Medium>,
}

/// A file made by [`Packaging::apply`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub medium: Medium,
    pub path: PathBuf,
    /// What to type to start the program (nothing for a cartridge).
    pub commands: String,
}

impl Packaging {
    /// Removes the media of the previous build of `source`: an old one must
    /// not pass for the new one if this build fails.
    pub fn remove_old(&self, source: &Path, out_dir: &Path) {
        if let Some(stem) = source.file_stem() {
            for medium in &self.media {
                let file = out_dir.join(stem).with_extension(medium.extension());
                let _ = std::fs::remove_file(file);
            }
        }
    }

    /// Writes the media next to the PRG of a successful build. A medium that
    /// cannot be made is a warning: the program itself is built.
    pub fn apply(&self, output: &mut BuildOutput) {
        let Some(path) = output.prg.clone() else {
            return;
        };
        let prg = match std::fs::read(&path) {
            Ok(prg) => prg,
            Err(e) => {
                output.diagnostics.push(warning(tr!(
                    "{path}: {error}",
                    path = path.display(),
                    error = e
                )));
                return;
            }
        };
        for &medium in &self.media {
            let file = path.with_extension(medium.extension());
            let written = self.make(medium, &prg).and_then(|bytes| {
                std::fs::write(&file, bytes)
                    .map_err(|e| tr!("{path}: {error}", path = file.display(), error = e))
            });
            match written {
                Ok(()) => {
                    if medium != Medium::Cartridge && self.covers_io(&prg) {
                        output.diagnostics.push(warning(tr!(
                            "{medium}: the program covers $D000-$DFFF, where LOAD writes to the \
                             chips instead of the RAM: it will not load correctly.",
                            medium = medium.name()
                        )));
                    }
                    output.packages.push(Package {
                        medium,
                        path: file,
                        commands: self.commands(medium, &prg),
                    });
                }
                Err(e) => output.diagnostics.push(warning(tr!(
                    "{medium} not created: {error}",
                    medium = medium.name(),
                    error = e
                ))),
            }
        }
    }

    /// Content of the file of a medium holding the program.
    pub fn make(&self, medium: Medium, program: &[u8]) -> Result<Vec<u8>, String> {
        let (start, data) = prg::parse(program)?;
        if !medium.fits(self.machine) {
            return Err(tr!(
                "not available for a {machine} program",
                machine = self.machine.name()
            ));
        }
        let name = petscii_name(&self.title);
        match medium {
            Medium::Disk => image::write_d64(&name, &name, program),
            Medium::Tape => {
                let files: &[(&[u8], &[u8])] = &[(&name, program)];
                let (tape, _) = if self.machine.has_ted() {
                    Tape::from_ted_programs(files)
                } else {
                    Tape::from_programs(files)
                };
                Ok(tape.to_tap())
            }
            Medium::Cartridge => cartridge(&name, start, data),
        }
    }

    fn commands(&self, medium: Medium, program: &[u8]) -> String {
        let load = match medium {
            Medium::Disk => "LOAD\"*\",8,1",
            Medium::Tape => "LOAD",
            Medium::Cartridge => return String::new(),
        };
        let start = u16::from_le_bytes([program[0], program[1]]);
        if start == basic_start(self.machine) {
            format!("{load}, RUN")
        } else {
            format!("{load}, SYS {start}")
        }
    }

    /// Does LOAD, which keeps the I/O area mapped on a C64, miss a part of
    /// the program?
    fn covers_io(&self, program: &[u8]) -> bool {
        let start = usize::from(u16::from_le_bytes([program[0], program[1]]));
        let end = start + program.len() - 2;
        self.machine == Machine::C64 && start < 0xe000 && end > 0xd000
    }
}

fn basic_start(machine: Machine) -> u16 {
    match machine {
        Machine::C64 => c64_core::BASIC_START,
        Machine::C128 => crate::basic::Dialect::V7.start() as u16,
        Machine::C16 | Machine::Plus4 => crate::basic::Dialect::V35.start() as u16,
    }
}

fn warning(message: String) -> Diagnostic {
    Diagnostic {
        severity: Severity::Warning,
        file: None,
        line: 0,
        column: 0,
        message,
    }
}

/// Magic Desk cartridge that copies the program to RAM, takes itself away
/// and starts it, as RUN or SYS would.
fn cartridge(name: &[u8], start: u16, data: &[u8]) -> Result<Vec<u8>, String> {
    if start < CARTRIDGE_LOWEST {
        return Err(tr!("the program is loaded below $0400").into());
    }
    let first = usize::from(start);
    let end = first + data.len();
    let mut text = format!(
        ".const START = {first}\n.const END = {}\n.const PAGES = {}\n.const SOURCE = {PROGRAM_PAGE}\n",
        end & 0xffff,
        (end - 1) / 256 - first / 256 + 1,
    );
    if start == c64_core::BASIC_START {
        text.insert_str(0, "#define BASIC\n");
    }
    text.push_str(LOADER);
    let (loader, _) = builtin::assemble_text("cartridge_loader.asm", &text)?;
    let mut rom = loader[2..].to_vec();
    let at = (PROGRAM_PAGE - 0x80) * 256;
    debug_assert!(rom.len() <= at, "the loader is too big");
    rom.resize(at + first % 256, 0);
    rom.extend(data);
    Ok(Cartridge::magic_desk(&String::from_utf8_lossy(name), &rom)?.to_crt())
}

/// Name of at most 16 characters that can be typed on a C64 and means
/// nothing special to the DOS.
fn petscii_name(title: &str) -> Vec<u8> {
    let mut name = String::new();
    for c in title.trim().chars() {
        match c {
            'à'..='å' | 'À'..='Å' => name.push('A'),
            'ç' | 'Ç' => name.push('C'),
            'è'..='ë' | 'È'..='Ë' => name.push('E'),
            'ì'..='ï' | 'Ì'..='Ï' => name.push('I'),
            'ñ' | 'Ñ' => name.push('N'),
            'ò'..='ö' | 'Ò'..='Ö' => name.push('O'),
            'ù'..='ü' | 'Ù'..='Ü' => name.push('U'),
            'æ' | 'Æ' => name.push_str("AE"),
            'œ' | 'Œ' => name.push_str("OE"),
            ' ' | '!' | '#' | '%' | '&' | '\'' | '(' | ')' | '+' | '-' | '.' => name.push(c),
            c if c.is_ascii_alphanumeric() => name.push(c.to_ascii_uppercase()),
            _ => name.push('-'),
        }
    }
    name.truncate(16);
    let name = name.trim_end();
    if name.is_empty() { "PROGRAM" } else { name }
        .as_bytes()
        .to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packaging(machine: Machine) -> Packaging {
        Packaging {
            title: "Été: le jeu".into(),
            machine,
            media: Medium::ALL.to_vec(),
        }
    }

    fn program(start: u16, len: usize) -> Vec<u8> {
        let mut prg = start.to_le_bytes().to_vec();
        prg.extend((0..len).map(|i| (i * 7 + i / 256) as u8));
        prg
    }

    #[test]
    fn names() {
        assert_eq!(petscii_name("Été: le jeu"), b"ETE- LE JEU");
        assert_eq!(petscii_name("A name that is too long"), b"A NAME THAT IS T");
        assert_eq!(petscii_name("  "), b"PROGRAM");
    }

    #[test]
    fn disk_holds_the_program() {
        for len in [1, 254, 1000, 0xf000] {
            let prg = program(0x0801, len);
            let d64 = packaging(Machine::C64).make(Medium::Disk, &prg).unwrap();
            let image = image::parse_d64(&d64).unwrap();
            assert_eq!(image.title, "ETE- LE JEU");
            assert_eq!(image.programs.len(), 1);
            assert_eq!(image.programs[0].name, "ETE- LE JEU");
            assert_eq!(image.programs[0].prg.as_ref().unwrap(), &prg);
        }
    }

    #[test]
    fn cartridge_banks() {
        let p = packaging(Machine::C64);
        for (len, banks) in [(100, 1), (0x1eff, 1), (0x1f00, 2), (0xf000, 8)] {
            let crt = p.make(Medium::Cartridge, &program(0x0801, len)).unwrap();
            let cart = Cartridge::from_crt(&crt).unwrap();
            assert_eq!(cart.banks(), banks, "{len} bytes");
        }
        assert!(p.make(Medium::Cartridge, &program(0x0326, 10)).is_err());
    }

    #[test]
    fn media_of_each_machine() {
        let prg = program(0x1001, 10);
        let p = packaging(Machine::Plus4);
        assert!(p.make(Medium::Disk, &prg).is_ok());
        assert!(
            p.make(Medium::Tape, &prg)
                .unwrap()
                .starts_with(b"C16-TAPE-RAW")
        );
        assert!(p.make(Medium::Cartridge, &prg).is_err());
        assert_eq!(p.commands(Medium::Disk, &prg), "LOAD\"*\",8,1, RUN");
        let c64 = packaging(Machine::C64);
        assert_eq!(c64.commands(Medium::Tape, &prg), "LOAD, SYS 4097");
        assert!(!c64.covers_io(&program(0x0801, 0xd000 - 0x0801)));
        assert!(c64.covers_io(&program(0x0801, 0xd001 - 0x0801)));
    }

    #[test]
    fn a_medium_that_cannot_be_made_is_a_warning() {
        let dir = std::env::temp_dir().join(format!("c64-package-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("main.prg");
        std::fs::write(&path, program(0x0326, 10)).unwrap();
        let mut output = BuildOutput {
            success: true,
            prg: Some(path),
            diagnostics: Vec::new(),
            symbols: Vec::new(),
            debug: None,
            packages: Vec::new(),
            log: String::new(),
        };
        let p = packaging(Machine::C64);
        p.apply(&mut output);
        assert_eq!(output.packages.len(), 2);
        assert!(output.packages.iter().all(|p| p.path.is_file()));
        assert_eq!(output.diagnostics.len(), 1);
        assert_eq!(output.diagnostics[0].severity, Severity::Warning);
        p.remove_old(Path::new("main.asm"), &dir);
        assert!(output.packages.iter().all(|p| !p.path.exists()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
