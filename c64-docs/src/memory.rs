//! Memory map: documented regions and locations of the C64 address space,
//! read from the `memory.toml` part of a documentation pack. The debugger
//! uses it to annotate memory, the editor to explain known addresses.
//!
//! ```toml
//! [[region]]
//! start = 0x0400
//! end = 0x07E7
//! name = "Screen RAM"
//! kind = "video"
//! link = "c64-memory#screen"
//!
//! [[location]]
//! addr = 0xD020
//! bank = "io"
//! name = "EXTCOL"
//! summary = "Border color"
//! bits = [{ bits = "0-3", summary = "color" }]
//! ```
//!
//! What the CPU sees at an address depends on the banking (port `$01`):
//! each entry tells which [`Bank`] it belongs to.

use serde::{Deserialize, Serialize};

/// What occupies an address, as seen by the CPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Bank {
    #[default]
    Ram,
    /// BASIC ROM, `$A000-$BFFF`.
    Basic,
    /// KERNAL ROM, `$E000-$FFFF`.
    Kernal,
    /// Character ROM, `$D000-$DFFF`.
    Chargen,
    /// I/O chips and color RAM, `$D000-$DFFF`.
    Io,
}

impl Bank {
    /// What the CPU reads at `addr` with the processor port `$01` set to
    /// `port`, without cartridge (EXROM and GAME high).
    pub fn at(addr: u16, port: u8) -> Self {
        let loram = port & 1 != 0;
        let hiram = port & 2 != 0;
        let charen = port & 4 != 0;
        match addr {
            0xA000..=0xBFFF if loram && hiram => Self::Basic,
            0xE000..=0xFFFF if hiram => Self::Kernal,
            0xD000..=0xDFFF if loram || hiram => {
                if charen {
                    Self::Io
                } else {
                    Self::Chargen
                }
            }
            _ => Self::Ram,
        }
    }

    fn is_ram(&self) -> bool {
        *self == Self::Ram
    }
}

/// A documented range of addresses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Region {
    pub start: u16,
    /// Last address, included.
    pub end: u16,
    pub name: String,
    /// Category, for the colors: `zero-page`, `stack`, `system`, `basic`,
    /// `kernal`, `io`, `video`, `color`, `free`…
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Bank::is_ram")]
    pub bank: Bank,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Section of a manual, `manual#anchor`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

/// Meaning of some bits of a location.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bits {
    /// `"7"`, `"0-3"`…
    pub bits: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub summary: String,
}

/// Meaning of a value of a location.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Value {
    pub value: u16,
    pub summary: String,
}

/// A documented location (byte, word or small table).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Location {
    pub addr: u16,
    /// Number of bytes.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub size: u16,
    #[serde(default, skip_serializing_if = "Bank::is_ram")]
    pub bank: Bank,
    /// Short name (register or system variable), usable as a label.
    pub name: String,
    pub summary: String,
    /// `r`, `w` or `rw`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<String>,
    /// Longer explanation, in Markdown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bits: Vec<Bits>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

fn one() -> u16 {
    1
}

fn is_one(n: &u16) -> bool {
    *n == 1
}

impl Location {
    /// Last address, included.
    pub fn end(&self) -> u16 {
        self.addr.saturating_add(self.size.max(1) - 1)
    }

    pub fn contains(&self, addr: u16) -> bool {
        (self.addr..=self.end()).contains(&addr)
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MemoryMap {
    #[serde(default, rename = "region", skip_serializing_if = "Vec::is_empty")]
    pub regions: Vec<Region>,
    #[serde(default, rename = "location", skip_serializing_if = "Vec::is_empty")]
    pub locations: Vec<Location>,
}

/// What is documented at an address.
#[derive(Debug, Clone, Copy, Default)]
pub struct Annotation<'a> {
    /// Smallest region containing the address.
    pub region: Option<&'a Region>,
    pub location: Option<&'a Location>,
}

impl MemoryMap {
    pub fn is_empty(&self) -> bool {
        self.regions.is_empty() && self.locations.is_empty()
    }

    /// Adds the entries of another map (several packs can document memory).
    pub fn merge(&mut self, other: &MemoryMap) {
        self.regions.extend(other.regions.iter().cloned());
        self.locations.extend(other.locations.iter().cloned());
    }

    /// What is documented at `addr` in `bank` (see [`Bank::at`]).
    pub fn at(&self, addr: u16, bank: Bank) -> Annotation<'_> {
        self.find(addr, |b| b == bank)
    }

    /// What is documented at `addr` whatever the banking, the I/O first (for
    /// an address written in a program, where the banking is unknown).
    pub fn at_any(&self, addr: u16) -> Annotation<'_> {
        let a = self.at(addr, Bank::Io);
        if a.location.is_some() {
            return a;
        }
        let b = self.find(addr, |_| true);
        Annotation {
            region: a.region.or(b.region),
            location: b.location,
        }
    }

    fn find(&self, addr: u16, bank: impl Fn(Bank) -> bool) -> Annotation<'_> {
        let region = self
            .regions
            .iter()
            .filter(|r| bank(r.bank) && (r.start..=r.end).contains(&addr))
            .min_by_key(|r| r.end - r.start);
        let location = self
            .locations
            .iter()
            .filter(|l| bank(l.bank) && l.contains(addr))
            .min_by_key(|l| l.size);
        Annotation { region, location }
    }

    /// Location named `name` (case ignored).
    pub fn named(&self, name: &str) -> Option<&Location> {
        self.locations
            .iter()
            .find(|l| l.name.eq_ignore_ascii_case(name))
    }

    /// Problems in the map: empty or reversed ranges.
    pub fn check(&self) -> Vec<String> {
        let mut problems = Vec::new();
        for r in &self.regions {
            if r.end < r.start {
                problems.push(format!("region {} ends before it starts", r.name));
            }
        }
        for l in &self.locations {
            if l.size == 0 || u32::from(l.addr) + u32::from(l.size) > 0x1_0000 {
                problems.push(format!("location {} has a bad size", l.name));
            }
        }
        problems
    }
}

/// Number of [`Bank`]s.
const BANKS: usize = 5;
/// No entry at an address, in the tables of [`MemoryIndex`].
const NONE: u16 = u16::MAX;

/// A memory map with the entry of every address computed in advance: the
/// memory view asks for hundreds of addresses per frame.
#[derive(Debug, Clone, Default)]
pub struct MemoryIndex {
    map: MemoryMap,
    /// For each bank then address: indexes of the region and the location.
    /// Empty when the map is.
    cells: Vec<(u16, u16)>,
}

impl MemoryIndex {
    pub fn new(map: MemoryMap) -> Self {
        if map.is_empty() {
            return Self::default();
        }
        let mut cells = vec![(NONE, NONE); BANKS << 16];
        let slot = |bank: Bank, addr: u16| ((bank as usize) << 16) | usize::from(addr);
        // Smallest range last, so that it wins; at equal sizes, the first
        // entry of the map, like `MemoryMap::at`.
        let count = |n: usize| 0..n.min(usize::from(NONE));
        let mut order: Vec<usize> = count(map.regions.len())
            .filter(|i| map.regions[*i].start <= map.regions[*i].end)
            .collect();
        order.sort_by_key(|i| std::cmp::Reverse((map.regions[*i].end - map.regions[*i].start, *i)));
        for i in order {
            let r = &map.regions[i];
            for addr in r.start..=r.end {
                cells[slot(r.bank, addr)].0 = i as u16;
            }
        }
        let mut order: Vec<usize> = count(map.locations.len()).collect();
        order.sort_by_key(|i| std::cmp::Reverse((map.locations[*i].size, *i)));
        for i in order {
            let l = &map.locations[i];
            for addr in l.addr..=l.end() {
                cells[slot(l.bank, addr)].1 = i as u16;
            }
        }
        Self { map, cells }
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn regions(&self) -> &[Region] {
        &self.map.regions
    }

    /// Index in [`Self::regions`] of the region at an address.
    pub fn region_at(&self, addr: u16, bank: Bank) -> Option<usize> {
        let cell = self
            .cells
            .get(((bank as usize) << 16) | usize::from(addr))?;
        (cell.0 != NONE).then_some(usize::from(cell.0))
    }

    /// Same answer as [`MemoryMap::at`].
    pub fn at(&self, addr: u16, bank: Bank) -> Annotation<'_> {
        let location = self
            .cells
            .get(((bank as usize) << 16) | usize::from(addr))
            .and_then(|c| self.map.locations.get(usize::from(c.1)));
        Annotation {
            region: self.region_at(addr, bank).map(|i| &self.map.regions[i]),
            location,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_index_answers_like_the_map() {
        let map: MemoryMap = toml::from_str(MAP).unwrap();
        let index = MemoryIndex::new(map.clone());
        for bank in [
            Bank::Ram,
            Bank::Basic,
            Bank::Kernal,
            Bank::Chargen,
            Bank::Io,
        ] {
            for addr in 0..=u16::MAX {
                let (a, b) = (index.at(addr, bank), map.at(addr, bank));
                assert_eq!(a.region, b.region, "{addr:04x} {bank:?}");
                assert_eq!(a.location, b.location, "{addr:04x} {bank:?}");
            }
        }
        let empty = MemoryIndex::default();
        assert!(empty.is_empty());
        assert!(empty.at(0, Bank::Ram).region.is_none());
    }

    const MAP: &str = r#"
        [[region]]
        start = 0xD000
        end = 0xDFFF
        name = "I/O"
        bank = "io"

        [[region]]
        start = 0xD000
        end = 0xD3FF
        name = "VIC-II"
        bank = "io"

        [[region]]
        start = 0x0000
        end = 0xFFFF
        name = "RAM"

        [[location]]
        addr = 0xD020
        bank = "io"
        name = "EXTCOL"
        summary = "Border color"
        bits = [{ bits = "0-3", summary = "color" }]

        [[location]]
        addr = 0x0314
        size = 2
        name = "CINV"
        summary = "IRQ vector"
    "#;

    #[test]
    fn banking() {
        assert_eq!(Bank::at(0xD020, 0x37), Bank::Io);
        assert_eq!(Bank::at(0xD020, 0x33), Bank::Chargen);
        assert_eq!(Bank::at(0xD020, 0x30), Bank::Ram);
        assert_eq!(Bank::at(0xA000, 0x37), Bank::Basic);
        assert_eq!(Bank::at(0xA000, 0x36), Bank::Ram);
        assert_eq!(Bank::at(0xE000, 0x36), Bank::Kernal);
        assert_eq!(Bank::at(0x0400, 0x37), Bank::Ram);
    }

    #[test]
    fn annotations_follow_the_banking() {
        let map: MemoryMap = toml::from_str(MAP).unwrap();
        let io = map.at(0xD020, Bank::Io);
        assert_eq!(io.region.unwrap().name, "VIC-II");
        assert_eq!(io.location.unwrap().name, "EXTCOL");
        let ram = map.at(0xD020, Bank::Ram);
        assert_eq!(ram.region.unwrap().name, "RAM");
        assert!(ram.location.is_none());
        assert_eq!(map.at(0x0315, Bank::Ram).location.unwrap().name, "CINV");
        assert_eq!(map.at_any(0xD020).location.unwrap().name, "EXTCOL");
        assert_eq!(map.named("extcol").unwrap().addr, 0xD020);
        assert!(map.check().is_empty());
    }
}
