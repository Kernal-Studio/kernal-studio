//! D64 disk images and T64 tape archives: list of the programs they hold,
//! each one extracted in PRG format. This only reads the files: the 1541
//! drive (decision 0018) and the datasette (decision 0019) are elsewhere.

use c64_i18n::tr;

use crate::prg;

/// A program of an image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub name: String,
    /// Name as stored (PETSCII), without its padding.
    pub raw_name: Vec<u8>,
    /// Size in disk blocks (254 bytes), as in a directory.
    pub blocks: u16,
    /// PRG file (load address, then the data), or why it cannot be read.
    pub prg: Result<Vec<u8>, String>,
}

impl Program {
    pub fn load_address(&self) -> Option<u16> {
        let bytes = self.prg.as_ref().ok()?;
        Some(u16::from_le_bytes([*bytes.first()?, *bytes.get(1)?]))
    }
}

/// Content of a disk image or of a tape archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub title: String,
    pub programs: Vec<Program>,
}

const SECTOR: usize = 256;
/// Data bytes in a sector of a file.
const BLOCK: usize = 254;
const DIRECTORY_TRACK: u8 = 18;

use crate::drive::disk::{d64_tracks as track_count, sectors_in};

struct Disk<'a> {
    bytes: &'a [u8],
    tracks: u8,
}

impl<'a> Disk<'a> {
    fn sector(&self, track: u8, sector: u8) -> Option<&'a [u8]> {
        if !(1..=self.tracks).contains(&track) || sector >= sectors_in(track) {
            return None;
        }
        let before: usize = (1..track).map(|t| usize::from(sectors_in(t))).sum();
        let at = (before + usize::from(sector)) * SECTOR;
        self.bytes.get(at..at + SECTOR)
    }

    /// Follows the chain of sectors of a file.
    fn file(&self, mut track: u8, mut sector: u8) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        // A chain longer than the disk loops.
        for _ in 0..self.bytes.len() / SECTOR {
            let data = self.sector(track, sector).ok_or_else(|| {
                tr!(
                    "Damaged or protected file: no sector {track}/{sector}.",
                    track = track,
                    sector = sector
                )
            })?;
            if data[0] == 0 {
                // Last sector: the second byte is the index of the last one used.
                out.extend_from_slice(&data[2..(usize::from(data[1]) + 1).max(2)]);
                return Ok(out);
            }
            out.extend_from_slice(&data[2..]);
            (track, sector) = (data[0], data[1]);
        }
        Err(tr!("Damaged or protected file: its sectors form a loop.").into())
    }
}

/// Reads the directory of a D64 image and its PRG files.
pub fn parse_d64(bytes: &[u8]) -> Result<Image, String> {
    let tracks = track_count(bytes.len()).ok_or_else(|| {
        tr!(
            "Not a D64 disk image: unexpected size ({len} bytes).",
            len = bytes.len()
        )
    })?;
    let disk = Disk { bytes, tracks };
    let bam = disk
        .sector(DIRECTORY_TRACK, 0)
        .ok_or(tr!("Unreadable disk directory."))?;
    let mut programs = Vec::new();
    // Like the 1541, ignore the link of the BAM: the directory is at 18/1.
    let (mut track, mut sector) = (DIRECTORY_TRACK, 1);
    for _ in 0..bytes.len() / SECTOR {
        // A damaged directory still gives the files read so far.
        let Some(data) = disk.sector(track, sector) else {
            break;
        };
        for entry in data.as_chunks::<32>().0 {
            // Closed PRG file (bit 6, "locked", does not matter).
            if entry[2] & 0x87 != 0x82 {
                continue;
            }
            programs.push(Program {
                name: petscii_name(&entry[5..21]),
                raw_name: raw_name(&entry[5..21]),
                blocks: u16::from_le_bytes([entry[30], entry[31]]),
                prg: disk.file(entry[3], entry[4]).and_then(checked),
            });
        }
        if data[0] == 0 {
            break;
        }
        (track, sector) = (data[0], data[1]);
    }
    Ok(Image {
        title: petscii_name(&bam[0x90..0xa0]),
        programs,
    })
}

/// A freshly formatted 35-track D64 named `title`, holding `prg` as its only
/// file, `name` (both in PETSCII, at most 16 characters).
pub fn write_d64(title: &[u8], name: &[u8], prg: &[u8]) -> Result<Vec<u8>, String> {
    const TRACKS: u8 = 35;
    /// Sectors between two blocks of a file, as the 1541 writes them.
    const INTERLEAVE: u8 = 10;
    let blocks = prg.chunks(BLOCK).len();
    let sectors: usize = (1..=TRACKS).map(|t| usize::from(sectors_in(t))).sum();
    if prg.is_empty() || blocks > sectors - usize::from(sectors_in(DIRECTORY_TRACK)) {
        return Err(tr!("the program does not fit on a disk").into());
    }
    let mut d64 = vec![0u8; sectors * SECTOR];
    let at = |track: u8, sector: u8| {
        let before: usize = (1..track).map(|t| usize::from(sectors_in(t))).sum();
        (before + usize::from(sector)) * SECTOR
    };
    // One bit per free sector.
    let mut free: Vec<u32> = (0..=TRACKS).map(|t| (1u32 << sectors_in(t)) - 1).collect();
    free[usize::from(DIRECTORY_TRACK)] &= !0b11;

    // From the directory outwards, for short moves of the head.
    let mut places = Vec::with_capacity(blocks);
    let tracks = (1..=TRACKS)
        .map(|distance| {
            (
                DIRECTORY_TRACK.checked_sub(distance),
                DIRECTORY_TRACK + distance,
            )
        })
        .flat_map(|(below, above)| [below.unwrap_or(0), above])
        .filter(|t| (1..=TRACKS).contains(t));
    for track in tracks {
        let count = sectors_in(track);
        let map = &mut free[usize::from(track)];
        let mut sector = 0;
        while *map != 0 && places.len() < blocks {
            while *map & 1 << sector == 0 {
                sector = (sector + 1) % count;
            }
            *map &= !(1 << sector);
            places.push((track, sector));
            sector = (sector + INTERLEAVE) % count;
        }
    }
    for (i, chunk) in prg.chunks(BLOCK).enumerate() {
        let from = at(places[i].0, places[i].1);
        let link = match places.get(i + 1) {
            Some(&(track, sector)) => [track, sector],
            None => [0, chunk.len() as u8 + 1],
        };
        d64[from..from + 2].copy_from_slice(&link);
        d64[from + 2..from + 2 + chunk.len()].copy_from_slice(chunk);
    }

    let put_name = |to: &mut [u8], name: &[u8]| {
        to.fill(0xa0);
        let len = name.len().min(to.len());
        to[..len].copy_from_slice(&name[..len]);
    };
    let bam = &mut d64[at(DIRECTORY_TRACK, 0)..][..SECTOR];
    bam[..3].copy_from_slice(&[DIRECTORY_TRACK, 1, b'A']);
    for track in 1..=TRACKS {
        let map = free[usize::from(track)];
        let entry = &mut bam[4 * usize::from(track)..][..4];
        entry[0] = map.count_ones() as u8;
        entry[1..].copy_from_slice(&map.to_le_bytes()[..3]);
    }
    bam[0x90..0xab].fill(0xa0);
    put_name(&mut bam[0x90..0xa0], title);
    bam[0xa2..0xa4].copy_from_slice(b"KS");
    bam[0xa5..0xa7].copy_from_slice(b"2A");

    let directory = &mut d64[at(DIRECTORY_TRACK, 1)..][..SECTOR];
    directory[1] = 0xff;
    // Closed PRG file.
    directory[2] = 0x82;
    directory[3..5].copy_from_slice(&[places[0].0, places[0].1]);
    put_name(&mut directory[5..21], name);
    directory[30..32].copy_from_slice(&(blocks as u16).to_le_bytes());
    Ok(d64)
}

/// End address written by a widespread converter whatever the program.
const T64_BOGUS_END: u16 = 0xc3c6;

/// Reads the programs of a T64 archive.
pub fn parse_t64(bytes: &[u8]) -> Result<Image, String> {
    const HEADER: usize = 64;
    const ENTRY: usize = 32;
    if bytes.len() < HEADER + ENTRY || !bytes.starts_with(b"C64") {
        return Err(tr!("Not a T64 tape archive.").into());
    }
    let word = |b: &[u8], at: usize| u16::from_le_bytes([b[at], b[at + 1]]);
    let offset =
        |e: &[u8]| usize::try_from(u32::from_le_bytes([e[8], e[9], e[10], e[11]])).unwrap_or(!0);
    // The "used entries" counter is often wrong: look at all of them.
    let entries: Vec<&[u8]> = bytes[HEADER..]
        .as_chunks::<ENTRY>()
        .0
        .iter()
        .take(usize::from(word(bytes, 34)).max(1))
        .filter(|e| e[0] != 0)
        .map(|e| e.as_slice())
        .collect();
    let programs = entries
        .iter()
        // Type 1: file; the others are memory snapshots of the C64S emulator.
        .filter(|e| e[0] == 1)
        .map(|e| {
            let (start, end, from) = (word(e, 2), word(e, 4), offset(e));
            // The data stops at most where that of another entry starts.
            let limit = entries
                .iter()
                .map(|other| offset(other))
                .filter(|&o| o > from)
                .fold(bytes.len(), usize::min);
            let available = limit.saturating_sub(from);
            // 0 stands for $10000.
            let end_address = if end == 0 { 0x10000 } else { usize::from(end) };
            let len = match end_address.checked_sub(usize::from(start)) {
                Some(n) if n > 0 && end != T64_BOGUS_END => n.min(available),
                _ => available.min(0x10000 - usize::from(start)),
            };
            let prg = match bytes.get(from..from.saturating_add(len)) {
                Some(data) if !data.is_empty() => {
                    checked([&start.to_le_bytes()[..], data].concat())
                }
                _ => Err(tr!("The data of this program is missing from the archive.").into()),
            };
            Program {
                name: petscii_name(&e[16..32]),
                raw_name: raw_name(&e[16..32]),
                blocks: (len + 2).div_ceil(BLOCK) as u16,
                prg,
            }
        })
        .collect();
    Ok(Image {
        title: petscii_name(&bytes[40..64]),
        programs,
    })
}

/// Refuses what the emulator could not load.
fn checked(prg: Vec<u8>) -> Result<Vec<u8>, String> {
    prg::parse(&prg)?;
    Ok(prg)
}

fn raw_name(bytes: &[u8]) -> Vec<u8> {
    let name: Vec<u8> = bytes
        .iter()
        .copied()
        .take_while(|&b| b != 0xa0 && b != 0)
        .collect();
    // T64 names are padded with spaces.
    let end = name.iter().rposition(|&b| b != b' ').map_or(0, |i| i + 1);
    name[..end].to_vec()
}

/// Readable form of a PETSCII name, without its padding. Letters are in upper
/// case, as on the startup screen; graphic characters become dots.
fn petscii_name(bytes: &[u8]) -> String {
    let name: String = bytes
        .iter()
        .take_while(|&&b| b != 0xa0 && b != 0)
        .map(|&b| match b {
            0x5c => '£',
            0x5e => '↑',
            0x5f => '←',
            0x20..=0x5d => b as char,
            0x61..=0x7a => (b - 0x20) as char,
            0xc1..=0xda => (b - 0x80) as char,
            _ => '·',
        })
        .collect();
    name.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const D64_SIZE: usize = 174_848;

    fn at(track: u8, sector: u8) -> usize {
        let before: usize = (1..track).map(|t| usize::from(sectors_in(t))).sum();
        (before + usize::from(sector)) * SECTOR
    }

    fn padded(name: &[u8], len: usize, fill: u8) -> Vec<u8> {
        let mut out = name.to_vec();
        out.resize(len, fill);
        out
    }

    /// Directory entry `n` of sector 18/1.
    fn add_file(d: &mut [u8], n: usize, kind: u8, name: &[u8], track: u8, sector: u8) {
        let e = at(18, 1) + n * 32;
        d[e + 2..e + 5].copy_from_slice(&[kind, track, sector]);
        d[e + 5..e + 21].copy_from_slice(&padded(name, 16, 0xa0));
        d[e + 30] = 2;
    }

    fn disk() -> Vec<u8> {
        let mut d = vec![0; D64_SIZE];
        d[at(18, 0) + 0x90..at(18, 0) + 0xa0].copy_from_slice(&padded(b"MY DISK", 16, 0xa0));
        d[at(18, 1) + 1] = 0xff;
        // Two sectors: 254 bytes, then 3.
        let s = at(17, 0);
        d[s..s + 4].copy_from_slice(&[17, 10, 0x01, 0x08]);
        d[s + 4..s + 256].fill(0xaa);
        let s = at(17, 10);
        d[s..s + 6].copy_from_slice(&[0, 4, 1, 2, 3, 0xff]);
        add_file(&mut d, 0, 0x82, b"GAME", 17, 0);
        d
    }

    #[test]
    fn d64_files_follow_their_sectors() {
        let image = parse_d64(&disk()).unwrap();
        assert_eq!(image.title, "MY DISK");
        assert_eq!(image.programs.len(), 1);
        let p = &image.programs[0];
        assert_eq!((p.name.as_str(), p.blocks), ("GAME", 2));
        assert_eq!(p.load_address(), Some(0x0801));
        let prg = p.prg.as_ref().unwrap();
        assert_eq!(prg.len(), 254 + 3);
        assert_eq!(prg[254..], [1, 2, 3]);
    }

    #[test]
    fn d64_keeps_only_closed_programs() {
        let mut d = disk();
        add_file(&mut d, 1, 0x81, b"TEXT", 17, 0); // SEQ
        add_file(&mut d, 2, 0x02, b"UNCLOSED", 17, 0);
        add_file(&mut d, 3, 0xc2, b"LOCKED", 17, 0);
        let names: Vec<_> = parse_d64(&d)
            .unwrap()
            .programs
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(names, ["GAME", "LOCKED"]);
    }

    #[test]
    fn d64_damaged_chains_are_reported() {
        let mut d = disk();
        add_file(&mut d, 1, 0x82, b"----------", 0, 0);
        add_file(&mut d, 2, 0x82, b"LOOP", 1, 0);
        d[at(1, 0)] = 1;
        // The directory loops too.
        d[at(18, 1)] = 18;
        d[at(18, 1) + 1] = 1;
        let image = parse_d64(&d).unwrap();
        assert!(image.programs[0].prg.is_ok());
        assert!(image.programs[1].prg.is_err());
        assert!(image.programs[2].prg.is_err());
    }

    #[test]
    fn d64_sizes() {
        for (len, tracks) in [
            (174_848, 35),
            (175_531, 35),
            (196_608, 40),
            (197_376, 40),
            (205_312, 42),
            (206_114, 42),
        ] {
            assert_eq!(track_count(len), Some(tracks), "{len}");
        }
        assert!(parse_d64(&[0; 1000]).is_err());
        assert!(parse_d64(&[]).is_err());
    }

    /// Archive whose programs are (start, declared end, data).
    fn tape(files: &[(u16, u16, &[u8])]) -> Vec<u8> {
        let mut t = padded(b"C64S tape image file", 64, 0);
        t[34] = files.len() as u8;
        t[40..64].copy_from_slice(&padded(b"MY TAPE", 24, b' '));
        let mut offset = 64 + 32 * files.len() as u32;
        for (start, end, data) in files {
            let mut e = vec![1, 0x82];
            e.extend(start.to_le_bytes());
            e.extend(end.to_le_bytes());
            e.extend([0, 0]);
            e.extend(offset.to_le_bytes());
            e.extend([0; 4]);
            e.extend(padded(b"GAME", 16, b' '));
            t.extend(e);
            offset += data.len() as u32;
        }
        for (_, _, data) in files {
            t.extend(*data);
        }
        t
    }

    #[test]
    fn t64_programs() {
        let image = parse_t64(&tape(&[
            (0x0801, 0x0804, &[1, 2, 3]),
            (0xc000, 0xc002, &[4, 5]),
        ]))
        .unwrap();
        assert_eq!(image.title, "MY TAPE");
        assert_eq!(image.programs[0].name, "GAME");
        assert_eq!(image.programs[0].prg, Ok(vec![0x01, 0x08, 1, 2, 3]));
        assert_eq!(image.programs[1].prg, Ok(vec![0x00, 0xc0, 4, 5]));
    }

    #[test]
    fn t64_wrong_end_addresses() {
        // End too far, bogus end, end before the start: the data decides.
        for end in [0x9000, T64_BOGUS_END, 0x0100] {
            let image = parse_t64(&tape(&[
                (0x0801, end, &[1, 2, 3]),
                (0xc000, 0xc002, &[4, 5]),
            ]))
            .unwrap();
            assert_eq!(
                image.programs[0].prg,
                Ok(vec![0x01, 0x08, 1, 2, 3]),
                "{end:04x}"
            );
        }
    }

    #[test]
    fn t64_damaged() {
        assert!(parse_t64(b"C64").is_err());
        assert!(parse_t64(&[0; 200]).is_err());
        // Data outside the file.
        let mut t = tape(&[(0x0801, 0x0804, &[1, 2, 3])]);
        t[64 + 8..64 + 12].fill(0xff);
        assert!(parse_t64(&t).unwrap().programs[0].prg.is_err());
    }

    #[test]
    fn names() {
        assert_eq!(petscii_name(b"A\xc2c 1\xa0HIDDEN"), "ABC 1");
        assert_eq!(petscii_name(b"\x5c\x01  "), "£·");
    }
}
