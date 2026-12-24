//! Disk surface: the bits of each half-track as the head of the 1541 reads
//! them, from a D64 image (converted to GCR) or a G64 image (taken as it
//! is), and back to D64 or G64 after writes (decision 0018).
//!
//! A formatted track holds its sectors one after the other: sync, header
//! block (track, sector, disk ID), gap, sync, data block (256 bytes and their
//! checksum), gap. One bit passes under the head every 3.25 to 4 µs
//! depending on the speed zone. Source: "Inside Commodore DOS" (Immers,
//! Neufeld), chapter 7; G64 format: VICE documentation.

use c64_i18n::tr;

/// Half-tracks numbered from 2 (track 1) to 84 (track 42).
pub const MAX_HALFTRACK: u8 = 84;
pub const MIN_HALFTRACK: u8 = 2;

const SECTOR: usize = 256;
const SYNC_LEN: usize = 5;
const HEADER_GAP: usize = 9;
/// A sector on the surface without the gap after it: two syncs, the header
/// block (10 GCR bytes), the header gap and the data block (325).
const SECTOR_GCR_LEN: usize = 2 * SYNC_LEN + 10 + HEADER_GAP + 325;

/// Speed zone of a track: 3 (outer tracks, fastest) to 0.
pub fn speed_zone(track: u8) -> u8 {
    match track {
        0..=17 => 3,
        18..=24 => 2,
        25..=30 => 1,
        _ => 0,
    }
}

pub fn sectors_in(track: u8) -> u8 {
    [17, 18, 19, 21][usize::from(speed_zone(track))]
}

/// Bytes per revolution (300 rpm) in each zone.
fn track_length(track: u8) -> usize {
    [6250, 6666, 7142, 7692][usize::from(speed_zone(track))]
}

/// Gap after a data block, chosen so that the sectors fill the track.
fn sector_gap(track: u8) -> usize {
    [13, 16, 21, 12][usize::from(speed_zone(track))]
}

const GCR: [u8; 16] = [
    0x0a, 0x0b, 0x12, 0x13, 0x0e, 0x0f, 0x16, 0x17, 0x09, 0x19, 0x1a, 0x1b, 0x0d, 0x1d, 0x1e, 0x15,
];

/// 4 bytes → 5 GCR bytes.
fn encode4(input: &[u8], out: &mut Vec<u8>) {
    let mut bits: u64 = 0;
    for &b in input {
        bits = (bits << 10)
            | u64::from(GCR[usize::from(b >> 4)]) << 5
            | u64::from(GCR[usize::from(b & 15)]);
    }
    for i in (0..5).rev() {
        out.push((bits >> (i * 8)) as u8);
    }
}

fn encode(input: &[u8], out: &mut Vec<u8>) {
    for chunk in input.chunks(4) {
        encode4(chunk, out);
    }
}

/// The first `count` bytes coded in `input`, ignoring what follows: the
/// DOS stops reading a data block after its checksum, and the last GCR
/// byte of a block it wrote is cut short when it goes back to reading.
fn decode_first(input: &[u8], count: usize) -> Option<Vec<u8>> {
    let bits = |at: usize| {
        (0..5).fold(0u8, |c, k| {
            let i = at + k;
            c << 1 | (input[i / 8] >> (7 - i % 8)) & 1
        })
    };
    let nib = |code: u8| GCR.iter().position(|&g| g == code).map(|n| n as u8);
    (0..count)
        .map(|n| Some(nib(bits(n * 10))? << 4 | nib(bits(n * 10 + 5))?))
        .collect()
}

/// Number of tracks of a D64 of this size (with or without error bytes).
pub fn d64_tracks(len: usize) -> Option<u8> {
    [35, 40, 42].into_iter().find(|&tracks| {
        let sectors: usize = (1..=tracks).map(|t| usize::from(sectors_in(t))).sum();
        len == sectors * SECTOR || len == sectors * (SECTOR + 1)
    })
}

fn sector_offset(track: u8, sector: u8) -> usize {
    let before: usize = (1..track).map(|t| usize::from(sectors_in(t))).sum();
    (before + usize::from(sector)) * SECTOR
}

/// G64 files start with this signature, then version 0.
const G64_SIGNATURE: &[u8; 8] = b"GCR-1541";
/// Track size written in G64 files (the largest track VICE writes).
const G64_TRACK_SIZE: usize = 7928;

/// One half-track: bits as they pass under the head, packed MSB first.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Track {
    pub data: Vec<u8>,
    /// Length of the track in bits (`data` may have unused bits at the end).
    pub bits: usize,
    /// Speed zone it was written with (0 to 3).
    pub zone: u8,
}

impl Track {
    fn from_bytes(data: Vec<u8>, zone: u8) -> Self {
        Self {
            bits: data.len() * 8,
            data,
            zone,
        }
    }

    pub fn bit(&self, position: usize) -> bool {
        self.data[position / 8] & (0x80 >> (position % 8)) != 0
    }

    /// Sets a bit; returns the index of its byte and the byte before.
    pub fn set_bit(&mut self, position: usize, bit: bool) -> (usize, u8) {
        let (at, mask) = (position / 8, 0x80 >> (position % 8));
        let old = self.data[at];
        if bit {
            self.data[at] |= mask;
        } else {
            self.data[at] &= !mask;
        }
        (at, old)
    }
}

/// A disk in the drive.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Disk {
    /// Each half-track (index = half-track number); `None` between tracks
    /// and beyond the last one.
    tracks: Vec<Option<Track>>,
    /// The D64 it comes from (without error bytes), kept for the sectors
    /// that cannot be read back; empty for a G64.
    d64: Vec<u8>,
    pub write_protected: bool,
    /// Written since it was inserted.
    pub modified: bool,
}

fn no_tracks() -> Vec<Option<Track>> {
    vec![None; usize::from(MAX_HALFTRACK) + 2]
}

fn u16_at(bytes: &[u8], at: usize) -> Option<usize> {
    let b = bytes.get(at..at + 2)?;
    Some(usize::from(u16::from_le_bytes([b[0], b[1]])))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<usize> {
    let b = bytes.get(at..at + 4)?;
    usize::try_from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok()
}

impl Disk {
    /// A D64 or a G64, told apart by the G64 signature.
    pub fn from_image(bytes: &[u8]) -> Result<Self, String> {
        if bytes.starts_with(G64_SIGNATURE) {
            Self::from_g64(bytes)
        } else {
            Self::from_d64(bytes)
        }
    }

    pub fn from_d64(bytes: &[u8]) -> Result<Self, String> {
        let count = d64_tracks(bytes.len()).ok_or_else(|| {
            tr!(
                "Not a D64 disk image: unexpected size ({len} bytes).",
                len = bytes.len()
            )
        })?;
        let data_len = sector_offset(count + 1, 0);
        let d64 = bytes[..data_len].to_vec();
        // Error bytes, one per sector, after the sectors (1: no error).
        let errors = bytes.get(data_len..).filter(|e| !e.is_empty());
        // The disk ID, as formatted, is in the BAM (track 18, sector 0).
        let bam = sector_offset(18, 0);
        let id = [d64[bam + 0xa2], d64[bam + 0xa3]];
        let mut tracks = no_tracks();
        // Where each track starts, as if the DOS had formatted the disk:
        // the next track begins where the head lands after writing the
        // previous one and stepping (the offsets of VICE, which its skew
        // test program measures as "not aligned").
        let mut offset = 0;
        for track in 1..=count {
            let first = sector_offset(track, 0) / SECTOR;
            let track_errors = errors.map(|e| &e[first..first + usize::from(sectors_in(track))]);
            let mut gcr = encode_track(&d64, track, id, track_errors);
            let len = gcr.len();
            let written = usize::from(sectors_in(track)) * SECTOR_GCR_LEN
                + usize::from(sectors_in(track)) * sector_gap(track)
                - sector_gap(track);
            offset = (offset + written + len * 100 / 270) % len;
            gcr.rotate_right(offset);
            tracks[usize::from(track) * 2] = Some(Track::from_bytes(gcr, speed_zone(track)));
        }
        Ok(Self {
            tracks,
            d64,
            write_protected: false,
            modified: false,
        })
    }

    /// A G64 image: the tracks as they were read from the surface, with
    /// their own lengths and speed zones.
    pub fn from_g64(bytes: &[u8]) -> Result<Self, String> {
        let truncated = || tr!("Truncated G64 disk image.");
        if !bytes.starts_with(G64_SIGNATURE) {
            return Err(tr!("Not a G64 disk image.").into());
        }
        let version = *bytes.get(8).ok_or_else(truncated)?;
        if version != 0 {
            return Err(tr!(
                "G64 version {version} is not supported (only version 0).",
                version = version
            ));
        }
        let count = usize::from(*bytes.get(9).ok_or_else(truncated)?);
        if count > usize::from(MAX_HALFTRACK) {
            return Err(tr!(
                "G64 disk image with {count} half-tracks (at most {max}).",
                count = count,
                max = MAX_HALFTRACK
            ));
        }
        let mut tracks = no_tracks();
        for i in 0..count {
            let offset = u32_at(bytes, 12 + 4 * i).ok_or_else(truncated)?;
            let speed = u32_at(bytes, 12 + 4 * (count + i)).ok_or_else(truncated)?;
            if offset == 0 {
                continue;
            }
            let halftrack = i + usize::from(MIN_HALFTRACK);
            if speed > 3 {
                return Err(tr!(
                    "Track {track} of the G64 image changes speed inside the track: not supported.",
                    track = format!("{}", halftrack as f32 / 2.0)
                ));
            }
            let len = u16_at(bytes, offset).ok_or_else(truncated)?;
            let data = bytes
                .get(offset + 2..offset + 2 + len)
                .ok_or_else(truncated)?;
            if len > 0 {
                tracks[halftrack] = Some(Track::from_bytes(data.to_vec(), speed as u8));
            }
        }
        Ok(Self {
            tracks,
            d64: Vec::new(),
            write_protected: false,
            modified: false,
        })
    }

    /// Whether the disk came from a G64 (saving it as a D64 may lose what is
    /// not a standard sector).
    pub fn from_g64_image(&self) -> bool {
        self.d64.is_empty()
    }

    /// Length in bits of a half-track, or for an empty one the length of
    /// a standard track there: the disk turns under the head all the same.
    pub fn bits_at(&self, halftrack: u8) -> usize {
        self.track(halftrack)
            .map_or(track_length(halftrack / 2) * 8, |t| t.bits)
    }

    pub fn track(&self, halftrack: u8) -> Option<&Track> {
        self.tracks.get(usize::from(halftrack))?.as_ref()
    }

    pub fn track_mut(&mut self, halftrack: u8) -> Option<&mut Track> {
        self.tracks.get_mut(usize::from(halftrack))?.as_mut()
    }

    /// The disk as a D64: each sector found on the surface, the original
    /// content (or zeros, for a G64) for the others.
    pub fn to_d64(&self) -> Vec<u8> {
        let mut out = self.d64.clone();
        if out.is_empty() {
            // Enough tracks for the highest one that has data.
            let highest = (1..=42u8)
                .rev()
                .find(|&t| self.track(t * 2).is_some())
                .unwrap_or(35);
            let count = [35, 40, 42]
                .into_iter()
                .find(|&c| c >= highest)
                .unwrap_or(42);
            out = vec![0; sector_offset(count + 1, 0)];
        }
        let count = d64_tracks(out.len()).unwrap_or(35);
        for track in 1..=count {
            let Some(t) = self.track(track * 2) else {
                continue;
            };
            for (sector, data) in decode_track(t) {
                if sector < sectors_in(track) {
                    let at = sector_offset(track, sector);
                    out[at..at + SECTOR].copy_from_slice(&data);
                }
            }
        }
        out
    }

    /// The disk as a G64 (version 0, 84 half-tracks), bits as they are.
    pub fn to_g64(&self) -> Vec<u8> {
        let count = usize::from(MAX_HALFTRACK);
        let halftracks = || (0..count).map(|i| self.tracks.get(i + 2).and_then(Option::as_ref));
        let size = halftracks()
            .flatten()
            .map(|t| t.data.len())
            .max()
            .unwrap_or(0)
            .max(G64_TRACK_SIZE);
        let mut out = G64_SIGNATURE.to_vec();
        out.push(0);
        out.push(count as u8);
        out.extend((size as u16).to_le_bytes());
        let mut offset = 12 + 8 * count;
        for track in halftracks() {
            let at = if track.is_some() { offset } else { 0 };
            out.extend((at as u32).to_le_bytes());
            if track.is_some() {
                offset += 2 + size;
            }
        }
        for track in halftracks() {
            out.extend(u32::from(track.map_or(0, |t| t.zone)).to_le_bytes());
        }
        for track in halftracks().flatten() {
            out.extend((track.data.len() as u16).to_le_bytes());
            out.extend(&track.data);
            out.resize(out.len() + size - track.data.len(), 0);
        }
        out
    }
}

/// Error byte of a D64 sector: the DOS error it gave when the image was
/// made, written on the surface so that the DOS finds it again ("D64"
/// format notes by Peter Schepers; 1541 error list of the user's guide).
mod error {
    /// Header block descriptor not found: error 20.
    pub const NO_HEADER: u8 = 2;
    /// No sync mark: error 21.
    pub const NO_SYNC: u8 = 3;
    /// Data block descriptor not found: error 22.
    pub const NO_DATA: u8 = 4;
    /// Data block checksum: error 23.
    pub const DATA_CHECKSUM: u8 = 5;
    /// Header block checksum: error 27.
    pub const HEADER_CHECKSUM: u8 = 9;
    /// Disk ID mismatch: error 29.
    pub const ID_MISMATCH: u8 = 11;
}

/// A track as the DOS formats it, with the errors of its sectors (`None`:
/// none). Errors that only arise when writing (24 to 26, 28) leave the
/// sector as it is.
fn encode_track(d64: &[u8], track: u8, id: [u8; 2], errors: Option<&[u8]>) -> Vec<u8> {
    let length = track_length(track);
    let mut out = Vec::with_capacity(length);
    // A track whose every sector has no sync has none at all.
    let no_sync_track = errors.is_some_and(|e| e.iter().all(|&e| e == error::NO_SYNC));
    for sector in 0..sectors_in(track) {
        let e = errors.map_or(1, |e| e[usize::from(sector)]);
        let sync = if e == error::NO_SYNC { 0x55 } else { 0xff };
        out.extend([sync; SYNC_LEN]);
        let id = match e {
            error::ID_MISMATCH => [id[0] ^ 0xff, id[1] ^ 0xff],
            _ => id,
        };
        let mut header = [
            0x08,
            sector ^ track ^ id[1] ^ id[0],
            sector,
            track,
            id[1],
            id[0],
            0x0f,
            0x0f,
        ];
        match e {
            error::NO_HEADER => header[0] = 0,
            error::HEADER_CHECKSUM => header[1] ^= 0xff,
            _ => {}
        }
        encode(&header, &mut out);
        out.extend([0x55; HEADER_GAP]);
        out.extend([sync; SYNC_LEN]);
        let at = sector_offset(track, sector);
        let data = &d64[at..at + SECTOR];
        let mut block = Vec::with_capacity(260);
        block.push(if e == error::NO_DATA { 0 } else { 0x07 });
        block.extend_from_slice(data);
        let checksum = data.iter().fold(0, |c, b| c ^ b);
        block.push(match e {
            error::DATA_CHECKSUM => checksum ^ 0xff,
            _ => checksum,
        });
        block.extend([0, 0]);
        encode(&block, &mut out);
        out.extend(std::iter::repeat_n(0x55, sector_gap(track)));
    }
    if no_sync_track {
        out.iter_mut().for_each(|b| *b = 0x55);
    }
    // The rest of the revolution is a longer gap.
    out.resize(length, 0x55);
    out
}

/// Sectors whose header and data block read correctly. Bytes start at the
/// first bit after a sync (ten 1 bits or more), as the drive reads them.
fn decode_track(track: &Track) -> Vec<(u8, Vec<u8>)> {
    let len = track.bits;
    let mut found = Vec::new();
    if len == 0 {
        return found;
    }
    // Read across the end of the revolution.
    let bit = |i: usize| track.bit(i % len);
    let bytes = |from: usize, n: usize| {
        (0..n)
            .map(|k| (0..8).fold(0u8, |b, j| b << 1 | u8::from(bit(from + k * 8 + j))))
            .collect::<Vec<_>>()
    };
    // Positions where a sync ends (first 0 bit after ten 1 bits or more).
    let syncs: Vec<usize> = (0..len)
        .filter(|&i| !bit(i) && (1..=10).all(|k| bit(i + len * 2 - k)))
        .collect();
    for (n, &start) in syncs.iter().enumerate() {
        let Some(header) = decode_first(&bytes(start, 10), 8) else {
            continue;
        };
        if header[0] != 0x08 {
            continue;
        }
        let sector = header[2];
        // The data block follows the next sync.
        let Some(&data_start) = syncs.get(n + 1).or(syncs.first()) else {
            continue;
        };
        let Some(block) = decode_first(&bytes(data_start, 323), 258) else {
            continue;
        };
        let checksum = block[1..257].iter().fold(0, |c, b| c ^ b);
        if block[0] == 0x07 && block[257] == checksum {
            found.push((sector, block[1..257].to_vec()));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image() -> Vec<u8> {
        let mut d = vec![0u8; 174_848];
        for (i, b) in d.iter_mut().enumerate() {
            *b = (i * 7 + i / 256) as u8;
        }
        let bam = sector_offset(18, 0);
        d[bam + 0xa2] = b'A';
        d[bam + 0xa3] = b'B';
        d
    }

    #[test]
    fn gcr_round_trip() {
        let data: Vec<u8> = (0..=255).collect();
        let mut gcr = Vec::new();
        encode(&data, &mut gcr);
        assert_eq!(gcr.len(), 320);
        assert_eq!(decode_first(&gcr, 256).unwrap(), data);
        // Known code: $08 $00 → 01001 01010 = $4A $8...
        let mut g = Vec::new();
        encode4(&[0x08, 0x10, 0x00, 0x00], &mut g);
        assert_eq!(g[0], 0x52);
    }

    #[test]
    fn tracks_have_the_length_of_a_revolution() {
        let disk = Disk::from_d64(&image()).unwrap();
        for track in 1..=35u8 {
            let t = disk.track(track * 2).unwrap();
            assert_eq!(t.bits, track_length(track) * 8, "{track}");
            assert_eq!(t.zone, speed_zone(track));
            assert!(disk.track(track * 2 + 1).is_none());
        }
        assert!(disk.track(36 * 2).is_none());
    }

    #[test]
    fn d64_round_trip_and_writes() {
        let d64 = image();
        let mut disk = Disk::from_d64(&d64).unwrap();
        assert_eq!(disk.to_d64(), d64);
        // Overwrite sector 5 of track 1 on the surface.
        let mut changed = d64.clone();
        let at = sector_offset(1, 5);
        changed[at..at + 256].fill(0x99);
        let new = Disk::from_d64(&changed).unwrap();
        *disk.track_mut(2).unwrap() = new.track(2).unwrap().clone();
        assert_eq!(disk.to_d64(), changed);
    }

    /// Error bytes are written on the surface: the sectors they mark do not
    /// read back (except write errors), the others do; the D64 written back
    /// keeps their content, without error bytes.
    #[test]
    fn error_bytes_are_written_on_the_surface() {
        let mut d64 = image();
        let mut errors = vec![1u8; 683];
        // Track 1: sectors 0 to 6 with errors 20, 21, 22, 23, 25, 27, 29.
        errors[..7].copy_from_slice(&[2, 3, 4, 5, 7, 9, 11]);
        // Track 2: no sync at all.
        errors[21..42].fill(3);
        d64.extend(errors);
        let disk = Disk::from_d64(&d64).unwrap();
        let mut read: Vec<u8> = decode_track(disk.track(2).unwrap())
            .into_iter()
            .map(|(s, _)| s)
            .collect();
        read.sort();
        // 0 to 3 cannot be read. 4 (a write error) is intact; 5 and 6 have
        // a wrong header checksum or ID, which the DOS refuses but which
        // still gives their data back here.
        assert_eq!(read, (4..=20).collect::<Vec<u8>>());
        let track2 = disk.track(4).unwrap();
        assert!(track2.data.iter().all(|&b| b == 0x55), "no sync on track 2");
        assert_eq!(disk.to_d64(), image());
        assert!(Disk::from_d64(&[0; 100]).is_err());
    }

    #[test]
    fn d64_tracks_are_skewed_like_a_dos_format() {
        let disk = Disk::from_d64(&image()).unwrap();
        // Track 1 does not start with the sync of its sector 0 any more,
        // and track 2 starts elsewhere.
        let start = |h: u8| disk.track(h).unwrap().data.iter().position(|&b| b == 0xff);
        assert_ne!(start(2), Some(0));
        assert_ne!(start(2), start(4));
    }

    #[test]
    fn g64_round_trip() {
        let disk = Disk::from_d64(&image()).unwrap();
        let g64 = disk.to_g64();
        assert!(g64.starts_with(b"GCR-1541\0\x54"));
        let back = Disk::from_image(&g64).unwrap();
        assert!(back.from_g64_image());
        for halftrack in MIN_HALFTRACK..=MAX_HALFTRACK {
            assert_eq!(back.track(halftrack), disk.track(halftrack), "{halftrack}");
        }
        assert_eq!(back.to_g64(), g64);
        // Its sectors decode to the same D64.
        assert_eq!(back.to_d64(), image());
    }

    #[test]
    fn sectors_are_found_off_byte_boundaries() {
        // Track 1 as encoded, ending with its gap.
        let t = &Track::from_bytes(encode_track(&image(), 1, *b"AB", None), 3);
        // The same track three bits later, and five bits longer.
        let mut shifted = Track {
            data: vec![0x55; t.data.len() + 1],
            bits: t.bits + 1,
            zone: 3,
        };
        for i in 0..t.bits {
            shifted.set_bit(i + 3, t.bit(i));
        }
        let mut sectors = decode_track(&shifted);
        sectors.sort();
        let mut expected = decode_track(t);
        expected.sort();
        assert_eq!(sectors.len(), 21);
        assert_eq!(sectors, expected);
    }

    #[test]
    fn bad_g64_images_are_refused() {
        let mut g64 = Disk::from_d64(&image()).unwrap().to_g64();
        assert!(Disk::from_g64(&g64[..300]).is_err());
        assert!(Disk::from_g64(b"GCR-1541").is_err());
        // A speed table entry above 3 points to per-byte zones.
        let speeds = 12 + 4 * 84;
        g64[speeds] = 0x40;
        assert!(Disk::from_g64(&g64).is_err());
        g64[8] = 1;
        assert!(Disk::from_g64(&g64).is_err());
    }
}
