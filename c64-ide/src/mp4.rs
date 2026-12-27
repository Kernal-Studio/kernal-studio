//! MP4 file (ISO/IEC 14496-12) with one H.264 track and one AAC track, written as the
//! encoded pictures and sound come (decision 0024).
//!
//! The media data comes first and the index (`moov`) last: nothing is kept in memory but a few
//! bytes per sample, and a file that was not finished cannot be read.

use std::io::{self, Seek, SeekFrom, Write};

/// Time unit of the whole file, per second (each track has its own, finer).
const MOVIE_TIMESCALE: u64 = 1000;

/// Position of the size of the media data, after its 8-byte header.
const FTYP: &[u8] = b"\0\0\0\x20ftypisom\0\0\x02\0isomiso2avc1mp41";

pub struct VideoFormat {
    pub width: u16,
    pub height: u16,
    /// Time units per second, and per picture.
    pub timescale: u32,
    pub frame_duration: u32,
}

pub struct AudioFormat {
    pub rate: u32,
    /// Samples of an encoded frame.
    pub frame_length: u32,
    /// `AudioSpecificConfig` of the AAC encoder.
    pub config: Vec<u8>,
    /// Samples the encoder adds before the sound.
    pub priming: u32,
}

/// Where each encoded sample is, and its size.
#[derive(Default)]
struct Samples {
    offsets: Vec<u64>,
    sizes: Vec<u32>,
}

pub struct Mp4Writer<W: Write + Seek> {
    out: W,
    position: u64,
    video: VideoFormat,
    audio: AudioFormat,
    pictures: Samples,
    /// Numbers of the pictures that can be decoded alone, from 1.
    key_pictures: Vec<u32>,
    sound: Samples,
    /// Sequence and picture parameter sets, found in the first picture.
    sps: Vec<u8>,
    pps: Vec<u8>,
}

impl<W: Write + Seek> Mp4Writer<W> {
    pub fn new(mut out: W, video: VideoFormat, audio: AudioFormat) -> io::Result<Self> {
        out.write_all(FTYP)?;
        // Size on 64 bits, written at the end.
        out.write_all(b"\0\0\0\x01mdat\0\0\0\0\0\0\0\0")?;
        Ok(Self {
            out,
            position: FTYP.len() as u64 + 16,
            video,
            audio,
            pictures: Samples::default(),
            key_pictures: Vec::new(),
            sound: Samples::default(),
            sps: Vec::new(),
            pps: Vec::new(),
        })
    }

    /// Adds a picture, as the NAL units of the encoder without their start code.
    pub fn push_picture<'a>(&mut self, units: impl Iterator<Item = &'a [u8]>) -> io::Result<()> {
        let mut data = Vec::new();
        let mut key = false;
        for unit in units {
            match unit.first().map(|b| b & 0x1f) {
                None => continue,
                Some(7) => self.sps = unit.to_vec(),
                Some(8) => self.pps = unit.to_vec(),
                Some(kind) => {
                    key |= kind == 5;
                    data.extend((unit.len() as u32).to_be_bytes());
                    data.extend(unit);
                }
            }
        }
        if key {
            self.key_pictures.push(self.pictures.sizes.len() as u32 + 1);
        }
        write_sample(&mut self.out, &mut self.position, &mut self.pictures, &data)
    }

    /// Adds an encoded AAC frame.
    pub fn push_sound(&mut self, data: &[u8]) -> io::Result<()> {
        write_sample(&mut self.out, &mut self.position, &mut self.sound, data)
    }

    /// Writes the index and returns the output. `sound_length`: samples of sound to play, without
    /// what the encoder added before and after.
    pub fn finish(mut self, sound_length: u64) -> io::Result<W> {
        let index = self.index(sound_length);
        self.out.write_all(&index)?;
        self.out.seek(SeekFrom::Start(FTYP.len() as u64 + 8))?;
        let size = self.position - FTYP.len() as u64;
        self.out.write_all(&size.to_be_bytes())?;
        self.out.flush()?;
        Ok(self.out)
    }

    fn index(&self, sound_length: u64) -> Vec<u8> {
        let v = &self.video;
        let video_units = self.pictures.sizes.len() as u64 * u64::from(v.frame_duration);
        let video_time = (video_units * MOVIE_TIMESCALE).div_ceil(u64::from(v.timescale));
        let sound_time = (sound_length * MOVIE_TIMESCALE).div_ceil(u64::from(self.audio.rate));
        let mut mvhd = Body::full(0, 0);
        mvhd.u32s(&[0, 0, MOVIE_TIMESCALE as u32]);
        mvhd.u32s(&[video_time.max(sound_time) as u32, 0x0001_0000]);
        mvhd.u16s(&[0x0100, 0]).u32s(&[0, 0]).u32s(&MATRIX);
        mvhd.u32s(&[0; 6]).u32s(&[3]);
        concat(
            b"moov",
            &[
                mvhd.named(b"mvhd"),
                self.video_track(video_units, video_time),
                self.audio_track(sound_length, sound_time),
            ],
        )
    }

    fn video_track(&self, units: u64, time: u64) -> Vec<u8> {
        let v = &self.video;
        let sps = &self.sps;
        let mut config = Body::default();
        config.bytes(&[1]).bytes(sps.get(1..4).unwrap_or(&[0; 3]));
        // Lengths on 4 bytes, one set of each kind.
        config.bytes(&[0xff, 0xe1]).u16s(&[sps.len() as u16]);
        config.bytes(sps).bytes(&[1]);
        config.u16s(&[self.pps.len() as u16]).bytes(&self.pps);
        let mut colors = Body::default();
        // BT.709, limited range, as in the picture itself.
        colors.bytes(b"nclx").u16s(&[1, 1, 1]).bytes(&[0]);
        let mut entry = Body::default();
        entry.u32s(&[0]).u16s(&[0, 1]).u32s(&[0; 4]);
        entry.u16s(&[v.width, v.height]);
        entry.u32s(&[0x0048_0000, 0x0048_0000, 0]).u16s(&[1]);
        entry.bytes(&[0; 32]).u16s(&[24, 0xffff]);
        entry.bytes(&config.named(b"avcC"));
        entry.bytes(&colors.named(b"colr"));

        let mut keys = Body::full(0, 0);
        keys.u32s(&[self.key_pictures.len() as u32]);
        keys.u32s(&self.key_pictures);
        let mut header = Body::full(0, 1);
        header.u16s(&[0; 4]);
        let table = self.pictures.table(
            entry.named(b"avc1"),
            v.frame_duration,
            Some(keys.named(b"stss")),
        );
        track(
            1,
            (time, 0),
            (v.width, v.height),
            (v.timescale, units),
            (b"vide", header.named(b"vmhd")),
            None,
            table,
        )
    }

    fn audio_track(&self, length: u64, time: u64) -> Vec<u8> {
        let a = &self.audio;
        let bytes: u64 = self.sound.sizes.iter().map(|&s| u64::from(s)).sum();
        let units = self.sound.sizes.len() as u64 * u64::from(a.frame_length);
        let bitrate = (bytes * 8 * u64::from(a.rate) / units.max(1)) as u32;
        // MPEG-4 descriptors: the stream, its decoder (AAC, audio) and its configuration.
        let descriptor = |tag: u8, body: &[u8]| {
            let mut d = vec![tag, body.len() as u8];
            d.extend(body);
            d
        };
        let mut decoder = Body::default();
        decoder.bytes(&[0x40, 0x15, 0, 0, 0]);
        decoder.u32s(&[bitrate, bitrate]);
        decoder.bytes(&descriptor(5, &a.config));
        let mut stream = Body::default();
        stream.u16s(&[0]).bytes(&[0]);
        stream.bytes(&descriptor(4, &decoder.0));
        stream.bytes(&descriptor(6, &[2]));
        let mut esds = Body::full(0, 0);
        esds.bytes(&descriptor(3, &stream.0));
        let mut entry = Body::default();
        entry.u32s(&[0]).u16s(&[0, 1]).u32s(&[0, 0]);
        // Mono, 16 bits (nominal), and the rate if it fits.
        entry.u16s(&[1, 16, 0, 0]);
        entry.u32s(&[u16::try_from(a.rate).map_or(0, u32::from) << 16]);
        entry.bytes(&esds.named(b"esds"));

        let mut header = Body::full(0, 0);
        header.u32s(&[0]);
        // Skips what the encoder added before the sound.
        let mut edits = Body::full(0, 0);
        edits.u32s(&[1, time as u32, a.priming, 0x0001_0000]);
        let table = self.sound.table(entry.named(b"mp4a"), a.frame_length, None);
        track(
            2,
            (time, 0x0100),
            (0, 0),
            (a.rate, units.max(length)),
            (b"soun", header.named(b"smhd")),
            Some(concat(b"edts", &[edits.named(b"elst")])),
            table,
        )
    }
}

fn write_sample(
    out: &mut impl Write,
    position: &mut u64,
    samples: &mut Samples,
    data: &[u8],
) -> io::Result<()> {
    out.write_all(data)?;
    samples.offsets.push(*position);
    samples.sizes.push(data.len() as u32);
    *position += data.len() as u64;
    Ok(())
}

impl Samples {
    /// Sample table: every sample lasts `duration` and is a chunk of its own.
    fn table(&self, entry: Vec<u8>, duration: u32, keys: Option<Vec<u8>>) -> Vec<u8> {
        let count = self.sizes.len() as u32;
        let mut stsd = Body::full(0, 0);
        stsd.u32s(&[1]).bytes(&entry);
        let mut stts = Body::full(0, 0);
        stts.u32s(&[1, count, duration]);
        let mut stsc = Body::full(0, 0);
        stsc.u32s(&[1, 1, 1, 1]);
        let mut stsz = Body::full(0, 0);
        stsz.u32s(&[0, count]).u32s(&self.sizes);
        let mut co64 = Body::full(0, 0);
        co64.u32s(&[count]);
        for offset in &self.offsets {
            co64.bytes(&offset.to_be_bytes());
        }
        let mut parts = vec![stsd.named(b"stsd"), stts.named(b"stts")];
        parts.extend(keys);
        parts.extend([
            stsc.named(b"stsc"),
            stsz.named(b"stsz"),
            co64.named(b"co64"),
        ]);
        concat(b"stbl", &parts)
    }
}

/// Identity transformation of the picture.
const MATRIX: [u32; 9] = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];

/// A track: number, (duration in the unit of the file, volume), size of the picture, (time units per
/// second, duration), (kind, header of this kind), edit list, sample table.
fn track(
    number: u32,
    (time, volume): (u64, u16),
    (width, height): (u16, u16),
    (timescale, units): (u32, u64),
    (kind, kind_header): (&[u8; 4], Vec<u8>),
    edits: Option<Vec<u8>>,
    table: Vec<u8>,
) -> Vec<u8> {
    // Enabled, and part of the presentation.
    let mut tkhd = Body::full(0, 3);
    tkhd.u32s(&[0, 0, number, 0, time as u32, 0, 0]);
    tkhd.u16s(&[0, 0, volume, 0]).u32s(&MATRIX);
    tkhd.u32s(&[u32::from(width) << 16, u32::from(height) << 16]);
    // Version 1: durations on 64 bits. A unit of one machine cycle overflows 32 bits in 73 minutes.
    let mut mdhd = Body::full(1, 0);
    mdhd.u32s(&[0; 4]).u32s(&[timescale]);
    mdhd.bytes(&units.to_be_bytes());
    // Language "und".
    mdhd.u16s(&[0x55c4, 0]);
    let mut hdlr = Body::full(0, 0);
    hdlr.u32s(&[0]).bytes(kind).u32s(&[0; 3]).bytes(&[0]);
    let mut url = Body::full(0, 1);
    let url = std::mem::take(&mut url).named(b"url ");
    let mut dref = Body::full(0, 0);
    dref.u32s(&[1]).bytes(&url);
    let minf = concat(
        b"minf",
        &[kind_header, concat(b"dinf", &[dref.named(b"dref")]), table],
    );
    let mdia = concat(b"mdia", &[mdhd.named(b"mdhd"), hdlr.named(b"hdlr"), minf]);
    let mut parts = vec![tkhd.named(b"tkhd")];
    parts.extend(edits);
    parts.push(mdia);
    concat(b"trak", &parts)
}

/// Content of a box being built, big-endian.
#[derive(Default)]
struct Body(Vec<u8>);

impl Body {
    /// Content that starts with a version and flags.
    fn full(version: u8, flags: u32) -> Self {
        let mut body = Self::default();
        body.u32s(&[u32::from(version) << 24 | flags]);
        body
    }

    fn bytes(&mut self, data: &[u8]) -> &mut Self {
        self.0.extend(data);
        self
    }

    fn u16s(&mut self, values: &[u16]) -> &mut Self {
        self.0.extend(values.iter().flat_map(|v| v.to_be_bytes()));
        self
    }

    fn u32s(&mut self, values: &[u32]) -> &mut Self {
        self.0.extend(values.iter().flat_map(|v| v.to_be_bytes()));
        self
    }

    fn named(self, name: &[u8; 4]) -> Vec<u8> {
        concat(name, &[self.0])
    }
}

/// Box `name` with these contents one after the other.
fn concat(name: &[u8; 4], parts: &[Vec<u8>]) -> Vec<u8> {
    let size = 8 + parts.iter().map(Vec::len).sum::<usize>();
    let mut out = Vec::with_capacity(size);
    out.extend((size as u32).to_be_bytes());
    out.extend(name);
    parts.iter().for_each(|p| out.extend(p));
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Content of the box at `path` (the first one of each name), version and flags included.
    pub fn find<'a>(mut data: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
        for name in path {
            loop {
                let size = u32::from_be_bytes(data.get(..4)?.try_into().unwrap()) as usize;
                // Size on 64 bits: only the media data.
                let (start, size) = if size == 1 {
                    (
                        16,
                        u64::from_be_bytes(data[8..16].try_into().unwrap()) as usize,
                    )
                } else {
                    (8, size)
                };
                assert!(size >= start && size <= data.len(), "box of {size} bytes");
                if &data[4..8] == *name {
                    data = &data[start..size];
                    break;
                }
                data = &data[size..];
            }
        }
        Some(data)
    }

    #[test]
    fn samples_are_where_the_index_says() {
        let video = VideoFormat {
            width: 768,
            height: 544,
            timescale: 985_248,
            frame_duration: 19_656,
        };
        let audio = AudioFormat {
            rate: 48_000,
            frame_length: 1024,
            config: vec![0x11, 0x88],
            priming: 1024,
        };
        let mut w = Mp4Writer::new(io::Cursor::new(Vec::new()), video, audio).unwrap();
        let first: [&[u8]; 3] = [&[0x67, 66, 0, 40], &[0x68, 1], &[0x65, 9, 9]];
        w.push_picture(first.into_iter()).unwrap();
        w.push_sound(&[1, 2, 3, 4, 5]).unwrap();
        w.push_picture([&[0x41u8, 7][..]].into_iter()).unwrap();
        let data = w.finish(500).unwrap().into_inner();

        assert_eq!(&data[4..8], b"ftyp");
        // The parameter sets are in the index, not in the pictures.
        let mdat = find(&data, &[b"mdat"]).unwrap();
        assert_eq!(
            mdat,
            [0, 0, 0, 3, 0x65, 9, 9, 1, 2, 3, 4, 5, 0, 0, 0, 2, 0x41, 7]
        );
        let table = |name| {
            let path: [&[u8; 4]; 6] = [b"moov", b"trak", b"mdia", b"minf", b"stbl", name];
            find(&data, &path).unwrap()
        };
        let second = u64::from_be_bytes(table(b"co64")[16..24].try_into().unwrap()) as usize;
        assert_eq!(data[second..second + 6], [0, 0, 0, 2, 0x41, 7]);
        assert_eq!(table(b"stsz")[12..], [0, 0, 0, 7, 0, 0, 0, 6]);
        assert_eq!(table(b"stss")[4..], [0, 0, 0, 1, 0, 0, 0, 1]);
        let avc = [0x67u8, 66, 0, 40];
        assert!(table(b"stsd").windows(4).any(|w| w == avc));
    }
}
