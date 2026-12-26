//! Mapping between source lines and addresses, read from the KickAss
//! `-debugdump` file ("C64debugger" format, one line per range):
//!
//! ```text
//! <Sources values="INDEX,FILE">
//!    2,/project/main.asm
//! </Sources>
//! <Block name="...">
//!    $080e,$080f,2,8,9,8,11      (start, end, file, line, column, line, column)
//! </Block>
//! <Breakpoints values="SEGMENT,ADDRESS,ARGUMENT">
//!    Default,$0810,
//! </Breakpoints>
//! ```

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::system::canonicalize;

/// Address range produced by a source line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineRange {
    pub start: u16,
    pub end: u16,
    /// Index in [`DebugInfo::sources`].
    pub file: usize,
    /// Line, from 1.
    pub line: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DebugInfo {
    /// Source files (KickAss internal files keep their name
    /// "KickAss.jar:/…").
    pub sources: Vec<PathBuf>,
    pub ranges: Vec<LineRange>,
    /// Breakpoints written in the source with the `.break` directive.
    pub breakpoints: Vec<u16>,
    /// Lines of a BASIC program, whose file is the first source; empty for
    /// assembler.
    pub basic_lines: Vec<BasicLine>,
}

/// Line of a BASIC program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BasicLine {
    /// Number that starts the line.
    pub number: u16,
    /// Line of the source, from 1.
    pub line: usize,
    /// Where the tokenized line starts (its link).
    pub address: u16,
}

impl DebugInfo {
    /// Addresses where the code of a line starts (several if the line is
    /// assembled several times: loop, macro). For BASIC, where the tokenized
    /// line starts.
    pub fn addresses_for(&self, file: &Path, line: usize) -> Vec<u16> {
        self.addresses_in(line, |source| same_file(source, file))
    }

    /// Like [`Self::addresses_for`], in the source that `is_file` recognizes.
    pub fn addresses_in(&self, line: usize, is_file: impl Fn(&Path) -> bool) -> Vec<u16> {
        let is_file = |index: usize| self.sources.get(index).is_some_and(|f| is_file(f));
        if let Some(basic) = self.basic_lines.iter().find(|b| b.line == line)
            && is_file(0)
        {
            return vec![basic.address];
        }
        let mut out: Vec<u16> = self
            .ranges
            .iter()
            .filter(|r| r.line == line && is_file(r.file))
            .map(|r| r.start)
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// File and line of the code at `addr` (the instruction that contains it).
    pub fn location_of(&self, addr: u16) -> Option<(&Path, usize)> {
        self.ranges
            .iter()
            .filter(|r| (r.start..=r.end).contains(&addr))
            // The narrowest range: a line rather than a macro call.
            .min_by_key(|r| r.end - r.start)
            .and_then(|r| Some((self.sources.get(r.file)?.as_path(), r.line)))
    }

    /// File and line of the BASIC line `number`.
    pub fn basic_location(&self, number: u16) -> Option<(&Path, usize)> {
        let basic = self.basic_lines.iter().find(|b| b.number == number)?;
        Some((self.sources.first()?.as_path(), basic.line))
    }
}

/// Whether two paths designate the same file (links and `..` resolved).
pub fn same_file(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (canonicalize(a), canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// [`same_file`] for what is drawn at every frame: the file system is asked
/// once for each path, until [`RealPaths::forget`].
#[derive(Default)]
pub struct RealPaths(RefCell<HashMap<PathBuf, PathBuf>>);

impl RealPaths {
    pub fn same_file(&self, a: &Path, b: &Path) -> bool {
        if a == b {
            return true;
        }
        let mut known = self.0.borrow_mut();
        for path in [a, b] {
            if !known.contains_key(path) {
                // A file that does not exist is only the same as itself.
                let real = canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
                known.insert(path.to_path_buf(), real);
            }
        }
        known[a] == known[b]
    }

    /// Files were created, moved or deleted: the paths are resolved again.
    pub fn forget(&self) {
        self.0.borrow_mut().clear();
    }
}

fn parse_addr(s: &str) -> Option<u16> {
    let s = s.trim();
    match s.strip_prefix('$') {
        Some(hex) => u16::from_str_radix(hex, 16).ok(),
        None => s.parse().ok(),
    }
}

pub fn parse_debug_info(text: &str) -> DebugInfo {
    #[derive(PartialEq)]
    enum Section {
        None,
        Sources,
        Block,
        Breakpoints,
    }
    let mut info = DebugInfo::default();
    let mut section = Section::None;
    let mut sources: Vec<(usize, PathBuf)> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('<') {
            section = if line.starts_with("<Sources") {
                Section::Sources
            } else if line.starts_with("<Block") {
                Section::Block
            } else if line.starts_with("<Breakpoints") {
                Section::Breakpoints
            } else {
                Section::None
            };
            if line.ends_with("/>") {
                section = Section::None;
            }
            continue;
        }
        if line.is_empty() {
            continue;
        }
        match section {
            Section::Sources => {
                if let Some((index, path)) = line.split_once(',')
                    && let Ok(index) = index.trim().parse()
                {
                    sources.push((index, PathBuf::from(path.trim())));
                }
            }
            Section::Block => {
                let f: Vec<&str> = line.split(',').collect();
                if f.len() >= 4
                    && let (Some(start), Some(end), Ok(file), Ok(line)) = (
                        parse_addr(f[0]),
                        parse_addr(f[1]),
                        f[2].trim().parse(),
                        f[3].trim().parse(),
                    )
                {
                    info.ranges.push(LineRange {
                        start,
                        end,
                        file,
                        line,
                    });
                }
            }
            Section::Breakpoints => {
                if let Some(addr) = line.split(',').nth(1).and_then(parse_addr) {
                    info.breakpoints.push(addr);
                }
            }
            Section::None => {}
        }
    }
    let count = sources.iter().map(|(i, _)| i + 1).max().unwrap_or(0);
    info.sources = vec![PathBuf::new(); count];
    for (i, path) in sources {
        info.sources[i] = path;
    }
    info
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<C64debugger version="1.0">
   <Sources values="INDEX,FILE">
      0,KickAss.jar:/include/autoinclude.asm
      1,/p/lib/wait.asm
      2,/p/main.asm
   </Sources>

   <Segment name="Default" dest="" values="START,END,FILE_IDX,LINE1,COL1,LINE2,COL2">
      <Block name="Basic">
         $0801,$0802,0,56,2,56,6
      </Block>
      <Block name="Code">
         $080e,$080f,2,8,9,8,11
         $0810,$0812,2,9,9,9,11
         $0813,$0820,2,12,1,12,20
         $0815,$0817,1,3,9,3,11
         $0821,$0822,2,9,9,9,11
      </Block>
   </Segment>

   <Labels values="SEGMENT,ADDRESS,NAME,START,END,FILE_IDX,LINE1,COL1,LINE2,COL2">
      Default,$080e,start,2,7,1,7,6
   </Labels>

   <Breakpoints values="SEGMENT,ADDRESS,ARGUMENT">
      Default,$0810,
   </Breakpoints>
</C64debugger>
"#;

    #[test]
    fn parses_sources_ranges_and_breakpoints() {
        let info = parse_debug_info(SAMPLE);
        assert_eq!(info.sources.len(), 3);
        assert_eq!(info.sources[2], PathBuf::from("/p/main.asm"));
        assert_eq!(info.ranges.len(), 6);
        assert_eq!(info.breakpoints, vec![0x0810]);
    }

    #[test]
    fn line_to_addresses_and_back() {
        let info = parse_debug_info(SAMPLE);
        let main = Path::new("/p/main.asm");
        assert_eq!(info.addresses_for(main, 8), vec![0x080e]);
        // Line assembled twice.
        assert_eq!(info.addresses_for(main, 9), vec![0x0810, 0x0821]);
        assert!(info.addresses_for(main, 99).is_empty());
        assert_eq!(info.location_of(0x080f), Some((main, 8)));
        // Macro code (wait.asm) inside the range of a call: the most precise line.
        assert_eq!(
            info.location_of(0x0816),
            Some((Path::new("/p/lib/wait.asm"), 3))
        );
        assert_eq!(info.location_of(0x0900), None);
    }
}
