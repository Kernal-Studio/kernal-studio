//! IDE breakpoints: set on source lines (editor margin, F9) or on addresses
//! (disassembly). Lines are turned into addresses with the debug information
//! of the last successful build. Each one can carry a condition (see
//! [`c64_debug::expr`], or [`inspect`] on a BASIC line); the list is saved with the project.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use c64_toolchain::basic::inspect;
use c64_toolchain::{DebugInfo, RealPaths};

use c64_debug::{Expr, SymbolTable};
use serde::{Deserialize, Serialize};

use crate::emulator::{AccessKind, BasicBreakMap, Break, BreakMap, MemoryBreak, Snapshot};
use crate::{project, project_dir};

/// What the user sets on a breakpoint: its condition (empty: always) and
/// the hit from which it stops (decision 0029; 0 or 1: the first).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub condition: String,
    pub from: u32,
}

impl Settings {
    pub fn stop_hit(&self) -> u32 {
        self.from.max(1)
    }
}

/// Breakpoint on reads or writes of `start..=end`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryEntry {
    pub start: u16,
    pub end: u16,
    pub kind: AccessKind,
    pub settings: Settings,
}

#[derive(Default)]
pub struct Breakpoints {
    /// Lines per file, with their settings.
    lines: BTreeMap<PathBuf, BTreeMap<usize, Settings>>,
    addresses: BTreeMap<u16, Settings>,
    memory: Vec<MemoryEntry>,
    /// Addresses of the 1541's processor (decision 0033).
    drive: BTreeMap<u16, Settings>,
    debug: Option<DebugInfo>,
    /// Paths resolved once: the lists are read at every frame.
    paths: RealPaths,
    /// The effective set changed: to send again to the emulator.
    dirty: bool,
    /// The list changed: to save with the project.
    unsaved: bool,
}

impl Breakpoints {
    fn changed(&mut self) {
        self.dirty = true;
        self.unsaved = true;
    }

    pub fn toggle_line(&mut self, file: &Path, line: usize) {
        let set = self.lines.entry(file.to_path_buf()).or_default();
        if set.remove(&line).is_none() {
            set.insert(line, Settings::default());
        }
        if set.is_empty() {
            self.lines.remove(file);
        }
        self.changed();
    }

    pub fn toggle_address(&mut self, addr: u16) {
        if self.addresses.remove(&addr).is_none() {
            self.addresses.insert(addr, Settings::default());
        }
        self.changed();
    }

    pub fn toggle_drive(&mut self, addr: u16) {
        if self.drive.remove(&addr).is_none() {
            self.drive.insert(addr, Settings::default());
        }
        self.changed();
    }

    pub fn set_drive_condition(&mut self, addr: u16, condition: &str) {
        if let Some(s) = self.drive.get_mut(&addr) {
            s.condition = condition.to_owned();
            self.changed();
        }
    }

    pub fn set_drive_from(&mut self, addr: u16, from: u32) {
        if let Some(s) = self.drive.get_mut(&addr) {
            s.from = from;
            self.changed();
        }
    }

    /// Drive addresses, with their settings.
    pub fn drive_list(&self) -> Vec<(u16, Settings)> {
        self.drive
            .iter()
            .map(|(&a, settings)| (a, settings.clone()))
            .collect()
    }

    /// Breakpoints on the drive's processor, for the emulator.
    pub fn drive_break_map(&self, symbols: &SymbolTable) -> BreakMap {
        self.drive
            .iter()
            .map(|(&a, s)| {
                let brk = Break {
                    condition: Expr::parse(&s.condition, symbols).ok(),
                    from: s.stop_hit(),
                };
                (a, brk)
            })
            .collect()
    }

    /// Addresses where the drive may stop.
    pub fn drive_addresses(&self) -> HashSet<u16> {
        self.drive.keys().copied().collect()
    }

    /// Condition of a breakpoint on a line (no effect if it does not exist).
    pub fn set_line_condition(&mut self, file: &Path, line: usize, condition: &str) {
        if let Some(s) = self.lines.get_mut(file).and_then(|l| l.get_mut(&line)) {
            s.condition = condition.to_owned();
            self.changed();
        }
    }

    pub fn set_line_from(&mut self, file: &Path, line: usize, from: u32) {
        if let Some(s) = self.lines.get_mut(file).and_then(|l| l.get_mut(&line)) {
            s.from = from;
            self.changed();
        }
    }

    pub fn set_address_condition(&mut self, addr: u16, condition: &str) {
        if let Some(s) = self.addresses.get_mut(&addr) {
            s.condition = condition.to_owned();
            self.changed();
        }
    }

    pub fn set_address_from(&mut self, addr: u16, from: u32) {
        if let Some(s) = self.addresses.get_mut(&addr) {
            s.from = from;
            self.changed();
        }
    }

    /// Adds a memory breakpoint, or changes the accesses of the one on the
    /// same range.
    pub fn set_memory(&mut self, start: u16, end: u16, kind: AccessKind) {
        let (start, end) = (start.min(end), start.max(end));
        match self
            .memory
            .iter_mut()
            .find(|m| m.start == start && m.end == end)
        {
            Some(m) => m.kind = kind,
            None => self.memory.push(MemoryEntry {
                start,
                end,
                kind,
                settings: Settings::default(),
            }),
        }
        self.changed();
    }

    pub fn remove_memory(&mut self, start: u16, end: u16) {
        self.memory.retain(|m| !(m.start == start && m.end == end));
        self.changed();
    }

    pub fn set_memory_condition(&mut self, index: usize, condition: &str) {
        if let Some(m) = self.memory.get_mut(index) {
            m.settings.condition = condition.to_owned();
            self.changed();
        }
    }

    pub fn set_memory_from(&mut self, index: usize, from: u32) {
        if let Some(m) = self.memory.get_mut(index) {
            m.settings.from = from;
            self.changed();
        }
    }

    pub fn memory_list(&self) -> &[MemoryEntry] {
        &self.memory
    }

    /// Memory breakpoints for the emulator.
    pub fn memory_breaks(&self, symbols: &SymbolTable) -> Vec<MemoryBreak> {
        self.memory
            .iter()
            .map(|m| MemoryBreak {
                start: m.start,
                end: m.end,
                kind: m.kind,
                brk: Break {
                    condition: Expr::parse(&m.settings.condition, symbols).ok(),
                    from: m.settings.stop_hit(),
                },
            })
            .collect()
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.addresses.clear();
        self.memory.clear();
        self.drive.clear();
        self.changed();
    }

    /// Whether two paths designate the same file, without asking the file
    /// system again at every frame.
    pub fn same_file(&self, a: &Path, b: &Path) -> bool {
        self.paths.same_file(a, b)
    }

    /// Files may have changed place on the disk, or a new one is shown.
    pub fn files_changed(&self) {
        self.paths.forget();
    }

    /// Code addresses of a line, from the last build.
    pub fn addresses_for_line(&self, file: &Path, line: usize) -> Vec<u16> {
        self.debug
            .as_ref()
            .map(|d| d.addresses_in(line, |source| self.same_file(source, file)))
            .unwrap_or_default()
    }

    /// Lines of `file` holding a breakpoint, with the state of their
    /// resolution: `Some(true)` = address found, `Some(false)` = no code on
    /// that line, `None` = not built yet.
    pub fn lines_of(&self, file: &Path) -> Vec<(usize, Option<bool>)> {
        self.lines
            .iter()
            .filter(|(f, _)| self.same_file(f, file))
            .flat_map(|(f, lines)| lines.keys().map(move |&l| (l, self.resolved(f, l))))
            .collect()
    }

    fn resolved(&self, file: &Path, line: usize) -> Option<bool> {
        self.debug
            .as_ref()
            .map(|_| !self.addresses_for_line(file, line).is_empty())
    }

    /// List for display: (file, line, addresses, settings).
    pub fn line_list(&self) -> Vec<(PathBuf, usize, Vec<u16>, Settings)> {
        self.lines
            .iter()
            .flat_map(|(f, lines)| {
                lines.iter().map(move |(&l, settings)| {
                    (
                        f.clone(),
                        l,
                        self.addresses_for_line(f, l),
                        settings.clone(),
                    )
                })
            })
            .collect()
    }

    /// Addresses set by hand, with their settings.
    pub fn address_list(&self) -> Vec<(u16, Settings)> {
        self.addresses
            .iter()
            .map(|(&a, settings)| (a, settings.clone()))
            .collect()
    }

    /// Breakpoints written in the source (`.break`).
    pub fn source_breaks(&self) -> Vec<u16> {
        self.debug
            .as_ref()
            .map(|d| d.breakpoints.clone())
            .unwrap_or_default()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
            && self.addresses.is_empty()
            && self.memory.is_empty()
            && self.drive.is_empty()
            && self.source_breaks().is_empty()
    }

    /// Addresses where the emulator may stop (with or without a condition).
    pub fn effective(&self) -> HashSet<u16> {
        self.break_map(&SymbolTable::default())
            .into_keys()
            .collect()
    }

    /// Was the last build a BASIC program?
    pub fn is_basic(&self) -> bool {
        self.debug
            .as_ref()
            .is_some_and(|d| !d.basic_lines.is_empty())
    }

    /// Breakpoints on code addresses, for the emulator. Several conditions on
    /// the same address: either one; an invalid condition always stops (the
    /// error is shown in the list).
    pub fn break_map(&self, symbols: &SymbolTable) -> BreakMap {
        let mut map = BreakMap::new();
        let parse = |s: &Settings| Break {
            condition: Expr::parse(&s.condition, symbols).ok(),
            from: s.stop_hit(),
        };
        for (&a, s) in &self.addresses {
            add_break(&mut map, a, parse(s), Expr::or);
        }
        if !self.is_basic() {
            for (a, s) in self.line_addresses() {
                add_break(&mut map, a, parse(s), Expr::or);
            }
        }
        for a in self.source_breaks() {
            add_break(&mut map, a, Break::always(), Expr::or);
        }
        map
    }

    /// Breakpoints on BASIC lines, by address of the tokenized line.
    pub fn basic_break_map(&self) -> BasicBreakMap {
        let mut map = BasicBreakMap::new();
        if self.is_basic() {
            for (a, s) in self.line_addresses() {
                let brk = Break {
                    condition: inspect::Condition::parse(&s.condition).ok(),
                    from: s.stop_hit(),
                };
                add_break(&mut map, a, brk, inspect::Condition::or);
            }
        }
        map
    }

    /// Address and settings of each breakpoint on a line.
    fn line_addresses(&self) -> impl Iterator<Item = (u16, &Settings)> {
        self.lines.iter().flat_map(move |(file, set)| {
            set.iter().flat_map(move |(&line, s)| {
                self.addresses_for_line(file, line)
                    .into_iter()
                    .map(move |a| (a, s))
            })
        })
    }

    /// New debug information (after a successful build).
    pub fn set_debug(&mut self, debug: Option<DebugInfo>) {
        self.debug = debug;
        self.files_changed();
        self.dirty = true;
    }

    /// Source line being executed: that of the instruction under the PC, or
    /// the current line of a BASIC program.
    pub fn execution_line(&self, snap: &Snapshot) -> Option<(PathBuf, usize)> {
        if !self.is_basic() {
            return self.location_of(snap.cpu.pc);
        }
        let number = crate::emulator::basic_line(&snap.ram, snap.machine).filter(|_| !snap.idle)?;
        let (file, line) = self.debug.as_ref()?.basic_location(number)?;
        Some((file.to_path_buf(), line))
    }

    /// Source line of the instruction at `pc`, from the last build.
    pub fn location_of(&self, pc: u16) -> Option<(PathBuf, usize)> {
        let (file, line) = self.debug.as_ref()?.location_of(pc)?;
        Some((file.to_path_buf(), line))
    }

    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    /// The symbols changed: the conditions must be parsed again.
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn take_unsaved(&mut self) -> bool {
        std::mem::take(&mut self.unsaved)
    }

    /// List to save, with paths relative to `root`.
    pub fn to_saved(&self, root: &Path) -> Vec<SavedBreakpoint> {
        let mut out = Vec::new();
        for (file, lines) in &self.lines {
            let rel = file.strip_prefix(root).unwrap_or(file);
            let rel = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            for (&line, s) in lines {
                out.push(SavedBreakpoint {
                    file: Some(rel.clone()),
                    line: Some(line),
                    ..SavedBreakpoint::with(s)
                });
            }
        }
        for (&a, s) in &self.addresses {
            out.push(SavedBreakpoint {
                address: Some(format!("${a:04X}")),
                ..SavedBreakpoint::with(s)
            });
        }
        for m in &self.memory {
            out.push(SavedBreakpoint {
                address: Some(format!("${:04X}", m.start)),
                end: (m.end != m.start).then(|| format!("${:04X}", m.end)),
                access: Some(access_key(m.kind).to_owned()),
                ..SavedBreakpoint::with(&m.settings)
            });
        }
        for (&a, s) in &self.drive {
            out.push(SavedBreakpoint {
                address: Some(format!("${a:04X}")),
                drive: true,
                ..SavedBreakpoint::with(s)
            });
        }
        out
    }

    /// Replaces the list with the one saved with project `root`.
    pub fn load_saved(&mut self, root: &Path, saved: &[SavedBreakpoint]) {
        self.lines.clear();
        self.addresses.clear();
        self.memory.clear();
        self.drive.clear();
        self.debug = None;
        self.files_changed();
        for b in saved {
            let settings = Settings {
                condition: b.condition.clone(),
                from: b.from.unwrap_or(1),
            };
            let addr = b.address.as_deref().and_then(parse_address);
            if b.drive {
                if let Some(addr) = addr {
                    self.drive.insert(addr, settings);
                }
            } else if let (Some(file), Some(line)) = (&b.file, b.line) {
                self.lines
                    .entry(root.join(file))
                    .or_default()
                    .insert(line, settings);
            } else if let (Some(start), Some(kind)) =
                (addr, b.access.as_deref().and_then(access_from_key))
            {
                let end = b.end.as_deref().and_then(parse_address).unwrap_or(start);
                self.memory.push(MemoryEntry {
                    start,
                    end,
                    kind,
                    settings,
                });
            } else if let Some(addr) = addr {
                self.addresses.insert(addr, settings);
            }
        }
        self.dirty = true;
        self.unsaved = false;
    }

    /// A file or folder was renamed.
    pub fn moved(&mut self, from: &Path, to: &Path) {
        let old = std::mem::take(&mut self.lines);
        for (file, lines) in old {
            let file = project::moved_path(&file, from, to).unwrap_or(file);
            self.lines.entry(file).or_default().extend(lines);
        }
        self.files_changed();
        self.changed();
    }

    /// A file or folder was deleted.
    pub fn deleted(&mut self, path: &Path) {
        self.lines.retain(|f, _| !f.starts_with(path));
        self.files_changed();
        self.changed();
    }
}

/// Adds a breakpoint to those of the same address. No condition (empty, or
/// invalid): it always stops. The smallest "from hit" applies.
fn add_break<C>(map: &mut HashMap<u16, Break<C>>, addr: u16, brk: Break<C>, either: fn(C, C) -> C) {
    let brk = match map.remove(&addr) {
        None => brk,
        Some(old) => Break {
            condition: old
                .condition
                .zip(brk.condition)
                .map(|(old, new)| either(old, new)),
            from: old.from.min(brk.from),
        },
    };
    map.insert(addr, brk);
}

/// Name of the watched accesses in `debug.toml`.
fn access_key(kind: AccessKind) -> &'static str {
    match kind {
        AccessKind::Read => "read",
        AccessKind::Write => "write",
        AccessKind::Both => "both",
    }
}

fn access_from_key(key: &str) -> Option<AccessKind> {
    [AccessKind::Read, AccessKind::Write, AccessKind::Both]
        .into_iter()
        .find(|&k| access_key(k) == key)
}

/// Address or range typed for a memory breakpoint: `$D020`, `$0400-$07E7`,
/// a label, `label+2`, `start-end` with labels.
pub fn parse_range(text: &str, symbols: &SymbolTable) -> Option<(u16, u16)> {
    let text = text.trim();
    if let Some((a, b)) = text.split_once('-')
        && let (Some(a), Some(b)) = (symbols.resolve(a), symbols.resolve(b))
    {
        return Some((a.min(b), a.max(b)));
    }
    symbols.resolve(text).map(|a| (a, a))
}

fn parse_address(text: &str) -> Option<u16> {
    u16::from_str_radix(text.trim().trim_start_matches('$'), 16).ok()
}

/// Breakpoint saved with the project: line of a file (path relative to the
/// project), address (`$C000`), or memory range (`address`, `end`, `access`),
/// with its condition and the hit from which it stops.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedBreakpoint {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// Last address of a memory range.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,
    /// Memory breakpoint: "read", "write" or "both".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub condition: String,
    /// Stops from this hit (absent: the first).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<u32>,
    /// Address of the 1541's processor (decision 0033).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub drive: bool,
}

impl SavedBreakpoint {
    fn with(settings: &Settings) -> Self {
        Self {
            condition: settings.condition.clone(),
            from: (settings.stop_hit() > 1).then_some(settings.from),
            ..Default::default()
        }
    }
}

/// Debugger state saved in the project's `.c64/debug.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedDebug {
    #[serde(default, rename = "breakpoint")]
    pub breakpoints: Vec<SavedBreakpoint>,
    /// Watched variables.
    #[serde(default)]
    pub watches: Vec<String>,
}

impl SavedDebug {
    /// Saved state; missing or unreadable: empty (with the error message).
    pub fn load(root: &Path) -> (Self, Option<String>) {
        match project_dir::read(root, project_dir::DEBUG) {
            Ok(saved) => (saved.unwrap_or_default(), None),
            Err(e) => (Self::default(), Some(e)),
        }
    }

    pub fn save(&self, root: &Path) -> Result<(), String> {
        project_dir::replace(root, project_dir::DEBUG, self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use c64_toolchain::parse_debug_info;

    fn debug() -> DebugInfo {
        parse_debug_info(
            "<Sources values=\"INDEX,FILE\">\n0,/p/main.asm\n1,/p/lib.asm\n</Sources>\n\
             <Block name=\"x\">\n$0810,$0811,0,3,1,3,5\n$0812,$0814,0,4,1,4,5\n$0815,$0815,1,2,1,2,4\n</Block>\n\
             <Breakpoints values=\"SEGMENT,ADDRESS,ARGUMENT\">\nDefault,$0815,\n</Breakpoints>\n",
        )
    }

    #[test]
    fn lines_become_addresses_after_build() {
        let mut bp = Breakpoints::default();
        let main = Path::new("/p/main.asm");
        bp.toggle_line(main, 4);
        bp.toggle_line(main, 9);
        assert!(bp.take_dirty());
        assert_eq!(bp.lines_of(main), vec![(4, None), (9, None)]);
        assert!(bp.effective().is_empty());

        bp.set_debug(Some(debug()));
        assert_eq!(bp.lines_of(main), vec![(4, Some(true)), (9, Some(false))]);
        bp.toggle_address(0xc000);
        assert!(bp.take_unsaved());
        // Line 4, the address set by hand, and the `.break` of the source.
        assert_eq!(bp.effective(), HashSet::from([0x0812, 0xc000, 0x0815]));
        assert_eq!(bp.location_of(0x0813), Some((main.to_path_buf(), 4)));

        bp.toggle_line(main, 4);
        bp.toggle_address(0xc000);
        assert_eq!(bp.effective(), HashSet::from([0x0815]));
    }

    #[test]
    fn basic_lines_are_not_code_addresses() {
        let mut bp = Breakpoints::default();
        let main = Path::new("/p/main.bas");
        bp.toggle_line(main, 2);
        bp.toggle_line(main, 3);
        bp.toggle_address(0xc000);
        bp.set_debug(Some(DebugInfo {
            sources: vec![main.to_path_buf()],
            basic_lines: c64_toolchain::basic::tokenize("10 CLR\n20 END\n").lines,
            ..Default::default()
        }));
        assert_eq!(bp.lines_of(main), vec![(2, Some(true)), (3, Some(false))]);
        assert_eq!(bp.effective(), HashSet::from([0xc000]));
        let lines = bp.basic_break_map();
        assert_eq!(lines.into_keys().collect::<Vec<_>>(), [0x0807]);
    }

    #[test]
    fn follow_renames_and_deletions() {
        let mut bp = Breakpoints::default();
        bp.toggle_line(Path::new("/p/lib/a.asm"), 1);
        bp.toggle_line(Path::new("/p/main.asm"), 2);
        bp.moved(Path::new("/p/lib"), Path::new("/p/src"));
        assert_eq!(bp.lines_of(Path::new("/p/src/a.asm")), vec![(1, None)]);
        bp.deleted(Path::new("/p/src"));
        assert!(bp.lines_of(Path::new("/p/src/a.asm")).is_empty());
        assert_eq!(bp.line_list().len(), 1);
    }

    /// Links and `..` lead to the breakpoints of a file, and the disk is not
    /// read again while drawing.
    #[test]
    #[cfg(unix)]
    fn paths_are_resolved_once() {
        let tmp = crate::project::tests::TempDir::new();
        let (main, link) = (tmp.0.join("main.asm"), tmp.0.join("link.asm"));
        std::fs::create_dir(tmp.0.join("lib")).unwrap();
        std::fs::write(&main, "").unwrap();
        std::os::unix::fs::symlink(&main, &link).unwrap();
        let dots = tmp.0.join("lib/../main.asm");
        let mut bp = Breakpoints::default();
        bp.toggle_line(&link, 4);
        bp.set_debug(Some(DebugInfo {
            sources: vec!["KickAss.jar:/include/autoinclude.asm".into(), main.clone()],
            ..debug()
        }));
        // Line 2 of the second source.
        bp.toggle_line(&link, 2);
        let expected = vec![(2, Some(true)), (4, Some(false))];
        assert_eq!(bp.lines_of(&main), expected);
        assert_eq!(bp.lines_of(&dots), expected);
        assert!(bp.lines_of(&tmp.0.join("other.asm")).is_empty());

        // The link now leads elsewhere: seen after a build or a new tab.
        std::fs::remove_file(&link).unwrap();
        std::fs::write(&link, "").unwrap();
        assert_eq!(bp.lines_of(&main), expected);
        bp.files_changed();
        assert!(bp.lines_of(&main).is_empty());
        assert_eq!(bp.lines_of(&link), [(2, Some(false)), (4, Some(false))]);
    }

    #[test]
    fn conditions_are_combined_per_address() {
        let mut bp = Breakpoints::default();
        let main = Path::new("/p/main.asm");
        bp.set_debug(Some(debug()));
        bp.toggle_line(main, 3); // $0810
        bp.toggle_address(0x0810);
        bp.set_line_condition(main, 3, "x == 5");
        bp.set_address_condition(0x0810, "a == 1");
        let syms = SymbolTable::default();
        let map = bp.break_map(&syms);
        let cond = map[&0x0810].condition.as_ref().unwrap();
        assert_eq!(cond.text(), "(a == 1) || (x == 5)");
        // The smallest "from hit" applies.
        bp.set_line_from(main, 3, 4);
        bp.set_address_from(0x0810, 2);
        assert_eq!(bp.break_map(&syms)[&0x0810].from, 2);
        // An invalid condition always stops.
        bp.set_address_condition(0x0810, "x =");
        assert!(bp.break_map(&syms)[&0x0810].condition.is_none());
        // A .break without a condition wins.
        assert!(bp.break_map(&syms)[&0x0815].condition.is_none());
    }

    #[test]
    fn saved_with_relative_paths() {
        let mut bp = Breakpoints::default();
        bp.toggle_line(Path::new("/p/lib/a.asm"), 7);
        bp.set_line_condition(Path::new("/p/lib/a.asm"), 7, "[$fb] == 0");
        bp.toggle_address(0xc000);
        bp.set_address_from(0xc000, 3);
        bp.set_memory(0x07e7, 0x0400, AccessKind::Write);
        bp.set_memory(0xd020, 0xd020, AccessKind::Read);
        bp.set_memory(0xd020, 0xd020, AccessKind::Both);
        bp.set_memory_condition(0, "a == 1");
        bp.toggle_drive(0x0500);
        bp.set_drive_condition(0x0500, "x == 2");
        let saved = SavedDebug {
            breakpoints: bp.to_saved(Path::new("/p")),
            watches: vec!["counter".into()],
        };
        let text = toml::to_string(&saved).unwrap();
        assert!(text.contains("file = \"lib/a.asm\""), "{text}");
        assert!(text.contains("address = \"$C000\""), "{text}");
        assert!(text.contains("end = \"$07E7\""), "{text}");
        assert!(text.contains("access = \"both\""), "{text}");
        let back: SavedDebug = toml::from_str(&text).unwrap();
        assert_eq!(back, saved);

        let mut other = Breakpoints::default();
        other.load_saved(Path::new("/q"), &back.breakpoints);
        assert_eq!(other.lines_of(Path::new("/q/lib/a.asm")), vec![(7, None)]);
        let from_3 = Settings {
            condition: String::new(),
            from: 3,
        };
        assert_eq!(other.address_list(), vec![(0xc000, from_3)]);
        assert_eq!(other.line_list()[0].3.condition, "[$fb] == 0");
        let memory = other.memory_list();
        assert_eq!(memory.len(), 2);
        assert_eq!((memory[0].start, memory[0].end), (0x0400, 0x07e7));
        assert_eq!(memory[0].settings.condition, "a == 1");
        assert_eq!(memory[1].kind, AccessKind::Both);
        assert_eq!(other.memory_breaks(&SymbolTable::default())[1].brk.from, 1);
        assert!(text.contains("drive = true"), "{text}");
        assert_eq!(other.drive_list()[0].0, 0x0500);
        assert_eq!(other.drive_list()[0].1.condition, "x == 2");
        let map = other.drive_break_map(&SymbolTable::default());
        assert!(map[&0x0500].condition.is_some());
        // A drive address is not a C64 one.
        assert!(!other.effective().contains(&0x0500));
    }

    #[test]
    fn memory_ranges() {
        let symbols = SymbolTable::new([("screen", 0x0400, true)]);
        assert_eq!(parse_range("$D020", &symbols), Some((0xd020, 0xd020)));
        assert_eq!(
            parse_range(" $07E7 - $0400 ", &symbols),
            Some((0x0400, 0x07e7))
        );
        assert_eq!(
            parse_range("screen-$07E7", &symbols),
            Some((0x0400, 0x07e7))
        );
        assert_eq!(parse_range("screen+2", &symbols), Some((0x0402, 0x0402)));
        assert_eq!(parse_range("nothing", &symbols), None);
    }

    #[test]
    fn saved_in_the_settings_folder() {
        let tmp = crate::project::tests::TempDir::new();
        let root = &tmp.0;
        let mut bp = Breakpoints::default();
        bp.load_saved(
            root,
            &[SavedBreakpoint {
                address: Some("$C000".into()),
                ..Default::default()
            }],
        );
        for breakpoints in [bp.to_saved(root), Vec::new()] {
            let saved = SavedDebug {
                breakpoints,
                watches: vec!["x".into()],
            };
            saved.save(root).unwrap();
            assert!(root.join(".c64/debug.toml").is_file());
            assert_eq!(SavedDebug::load(root), (saved, None));
        }
    }
}
