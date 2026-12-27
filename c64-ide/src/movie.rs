//! Video of the emulated screen with its sound: MP4 file, H.264 pictures (OpenH264) and AAC
//! sound (ruaac), encoded as they come (decision 0024).
//!
//! Time is that of the emulated machine: each picture lasts exactly one frame of the machine. The
//! sound follows the pictures: where the machine made none (warp, rewind), silence takes its
//! place, so that both stay together.

use std::io::{Seek, Write};

use c64_core::{Machine, Timing};
use c64_i18n::tr;
use openh264::OpenH264API;
use openh264::encoder::{
    Encoder, EncoderConfig, FrameRate, IntraFramePeriod, QpRange, RateControlMode, VuiConfig,
};
use openh264::formats::YUVSlices;
use ruaac::{AacEncoder, EncoderOptions};

use crate::mp4::{AudioFormat, Mp4Writer, VideoFormat};
use crate::video::{Capture, palette};

/// Quantization of the pictures (0 to 51, the lower the better).
const QUANTIZATION: QpRange = QpRange::new(14, 22);
/// One picture in this many can be decoded alone: players jump to these.
const KEY_PICTURE_EVERY: u32 = 100;
/// Bits per second of the sound (mono).
const SOUND_BITRATE: u32 = 128_000;
/// Rate of the sound when that of the sound card is not one of AAC.
const DEFAULT_RATE: u32 = 48_000;
/// The sound is corrected when it is this many frames away from the pictures.
const TOLERANCE_FRAMES: u64 = 3;

pub struct MovieWriter<W: Write + Seek> {
    file: Mp4Writer<W>,
    pictures: Encoder,
    planes: Planes,
    sound: AacEncoder,
    rate: u32,
    resampler: Resampler,
    /// Samples waiting to fill a frame of the encoder.
    waiting: Vec<f32>,
    /// Samples and pictures received.
    samples: u64,
    frames: u64,
    timing: &'static Timing,
    encoded: Vec<u8>,
}

impl<W: Write + Seek> MovieWriter<W> {
    /// Writer of the pictures of `machine`, enlarged `scale` times (an even number: the colors of
    /// H.264 have half the definition of the picture). `rate`: that of the sound received.
    pub fn new(
        out: W,
        machine: Machine,
        timing: &'static Timing,
        scale: usize,
        rate: u32,
    ) -> Result<Self, String> {
        let planes = Planes::new(machine, timing, scale);
        let config = EncoderConfig::new()
            // The quality stays the same, whatever the size: no picture is dropped.
            .rate_control_mode(RateControlMode::Off)
            .skip_frames(false)
            .qp(QUANTIZATION)
            .max_frame_rate(FrameRate::from_hz(timing.frame_rate() as f32))
            .intra_frame_period(IntraFramePeriod::from_num_frames(KEY_PICTURE_EVERY))
            .vui(VuiConfig::bt709());
        let pictures = Encoder::with_api_config(OpenH264API::from_source(), config)
            .map_err(|e| e.to_string())?;
        let rate = if [32_000, 44_100, 48_000].contains(&rate) {
            rate
        } else {
            DEFAULT_RATE
        };
        let options = EncoderOptions::new(rate, 1).bitrate(SOUND_BITRATE);
        let sound = AacEncoder::new(&options).map_err(|e| e.to_string())?;
        let video = VideoFormat {
            width: planes.width as u16,
            height: planes.height as u16,
            timescale: timing.clock_hz,
            frame_duration: timing.cycles_per_frame() as u32,
        };
        let audio = AudioFormat {
            rate,
            frame_length: sound.frame_length() as u32,
            config: sound.config().to_bytes().to_vec(),
            priming: sound.priming() as u32,
        };
        Ok(Self {
            file: Mp4Writer::new(out, video, audio).map_err(|e| e.to_string())?,
            pictures,
            planes,
            sound,
            rate,
            resampler: Resampler::default(),
            waiting: Vec::new(),
            samples: 0,
            frames: 0,
            timing,
            encoded: Vec::new(),
        })
    }

    /// Adds a picture and the sound made since the one before.
    pub fn push(&mut self, capture: &Capture) -> Result<(), String> {
        self.planes.fill(&capture.frame)?;
        let p = &self.planes;
        let source = YUVSlices::new(
            (&p.y, &p.u, &p.v),
            (p.width, p.height),
            (p.width, p.width / 2, p.width / 2),
        );
        let stream = self.pictures.encode(&source).map_err(|e| e.to_string())?;
        let layers: Vec<_> = (0..stream.num_layers())
            .filter_map(|l| stream.layer(l))
            .collect();
        let units = layers
            .iter()
            .flat_map(|l| (0..l.nal_count()).filter_map(|n| l.nal_unit(n)))
            .map(without_start_code);
        self.file.push_picture(units).map_err(|e| e.to_string())?;
        self.frames += 1;

        let before = self.waiting.len();
        self.resampler
            .push(&capture.samples, capture.rate, self.rate, &mut self.waiting);
        self.samples += (self.waiting.len() - before) as u64;
        let expected = self.samples_at(self.frames);
        let tolerance = self.samples_at(TOLERANCE_FRAMES);
        if self.samples + tolerance < expected {
            self.fit_sound(expected);
        } else if self.samples > expected + tolerance {
            // Only what is not encoded yet can be taken back.
            self.fit_sound(expected);
        }
        self.encode_sound()
    }

    /// Samples in the time of `frames` pictures.
    fn samples_at(&self, frames: u64) -> u64 {
        frames * self.timing.cycles_per_frame() * u64::from(self.rate)
            / u64::from(self.timing.clock_hz)
    }

    /// Adds silence or takes samples back to have `target` of them.
    fn fit_sound(&mut self, target: u64) {
        let encoded = self.samples - self.waiting.len() as u64;
        let length = target.saturating_sub(encoded) as usize;
        self.waiting.resize(length, 0.0);
        self.samples = encoded + length as u64;
    }

    fn encode_sound(&mut self) -> Result<(), String> {
        let length = self.sound.frame_length();
        let full = self.waiting.len() / length * length;
        for frame in self.waiting[..full].chunks(length) {
            let ready = self
                .sound
                .encode(frame, &mut self.encoded)
                .map_err(|e| e.to_string())?;
            if ready {
                self.file
                    .push_sound(&self.encoded)
                    .map_err(|e| e.to_string())?;
            }
        }
        self.waiting.drain(..full);
        Ok(())
    }

    /// Finishes the file and returns the output.
    pub fn finish(mut self) -> Result<W, String> {
        // The sound ends with the last picture; its last frame is completed with silence.
        self.fit_sound(self.samples_at(self.frames).max(self.samples));
        let length = self.samples;
        let frame = self.sound.frame_length();
        self.waiting
            .resize(self.waiting.len().next_multiple_of(frame), 0.0);
        self.encode_sound()?;
        while self
            .sound
            .finish(&mut self.encoded)
            .map_err(|e| e.to_string())?
        {
            self.file
                .push_sound(&self.encoded)
                .map_err(|e| e.to_string())?;
        }
        self.file.finish(length).map_err(|e| e.to_string())
    }
}

/// A NAL unit comes with its start code, 3 or 4 bytes.
fn without_start_code(unit: &[u8]) -> &[u8] {
    let code = [0u8, 0, 0, 1];
    unit.strip_prefix(&code[..])
        .or_else(|| unit.strip_prefix(&code[1..]))
        .unwrap_or(unit)
}

/// Picture in the form H.264 takes: brightness, and two colors with half its definition.
struct Planes {
    scale: usize,
    /// Size of the frames of the machine.
    frame: (usize, usize),
    /// Size of the video.
    width: usize,
    height: usize,
    /// Brightness and colors of each color of the machine.
    colors: Vec<[u8; 3]>,
    y: Vec<u8>,
    u: Vec<u8>,
    v: Vec<u8>,
}

impl Planes {
    fn new(machine: Machine, timing: &Timing, scale: usize) -> Self {
        let (w, h) = (timing.frame_width, timing.frame_height);
        let (width, height) = (w * scale, h * scale);
        Self {
            scale,
            frame: (w, h),
            width,
            height,
            colors: palette(machine).iter().map(|c| to_yuv(*c)).collect(),
            y: vec![0; width * height],
            u: vec![0; width * height / 4],
            v: vec![0; width * height / 4],
        }
    }

    fn fill(&mut self, frame: &[u8]) -> Result<(), String> {
        let (w, h) = self.frame;
        if frame.len() != w * h {
            return Err(tr!("the frame size changed").into());
        }
        let mask = self.colors.len() - 1;
        let half = self.scale / 2;
        for (k, plane, scale) in [
            (0, &mut self.y, self.scale),
            (1, &mut self.u, half),
            (2, &mut self.v, half),
        ] {
            let stride = w * scale;
            for (row, lines) in frame.chunks(w).zip(plane.chunks_mut(stride * scale)) {
                let (first, others) = lines.split_at_mut(stride);
                for (&color, pixels) in row.iter().zip(first.chunks_mut(scale)) {
                    pixels.fill(self.colors[color as usize & mask][k]);
                }
                for line in others.chunks_mut(stride) {
                    line.copy_from_slice(first);
                }
            }
        }
        Ok(())
    }
}

/// BT.709, limited range.
fn to_yuv(rgb: [u8; 3]) -> [u8; 3] {
    let [r, g, b] = rgb.map(|c| f64::from(c) / 255.0);
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    [
        16.0 + 219.0 * y,
        128.0 + 224.0 * (b - y) / 1.8556,
        128.0 + 224.0 * (r - y) / 1.5748,
    ]
    .map(|v| v.round() as u8)
}

/// Changes the rate of the sound, by straight lines between the samples. The usual rates go
/// through unchanged.
#[derive(Default)]
struct Resampler {
    /// Last sample of the previous call.
    last: f32,
    /// Position of the next sample to make, in samples received after `last`.
    position: f64,
}

impl Resampler {
    fn push(&mut self, samples: &[f32], from: u32, to: u32, out: &mut Vec<f32>) {
        let Some(&end) = samples.last() else { return };
        if from == to {
            out.extend(samples);
        } else {
            let step = f64::from(from) / f64::from(to);
            while self.position < samples.len() as f64 {
                let i = self.position as usize;
                let before = if i == 0 { self.last } else { samples[i - 1] };
                let part = self.position.fract() as f32;
                out.push(before + (samples[i] - before) * part);
                self.position += step;
            }
            self.position -= samples.len() as f64;
        }
        self.last = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mp4::tests::find;
    use std::io::Cursor;

    const PAL: &Timing = &Timing::PAL;
    const N: usize = PAL.frame_width * PAL.frame_height;

    fn writer(rate: u32) -> MovieWriter<Cursor<Vec<u8>>> {
        MovieWriter::new(Cursor::new(Vec::new()), Machine::C64, PAL, 2, rate).unwrap()
    }

    fn capture(frame: Vec<u8>, samples: usize, rate: u32) -> Capture {
        let samples = (0..samples)
            .map(|i| (i as f32 * 0.06).sin() * 0.5)
            .collect();
        Capture {
            frame,
            samples,
            rate,
        }
    }

    fn table<'a>(data: &'a [u8], name: &[u8; 4]) -> &'a [u8] {
        let path = [b"moov", b"trak", b"mdia", b"minf", b"stbl", name];
        find(data, &path).unwrap()
    }

    /// Pictures of the file, decoded to brightness.
    fn decode(data: &[u8]) -> Vec<Vec<u8>> {
        use openh264::decoder::Decoder;
        use openh264::formats::YUVSource;
        let mut decoder = Decoder::new().unwrap();
        let word = |d: &[u8], i: usize| u32::from_be_bytes(d[i..i + 4].try_into().unwrap());
        // avcC: the parameter sets, after the 78 bytes of the picture entry.
        let entry = table(data, b"stsd");
        let at = entry.windows(4).position(|w| w == b"avcC").unwrap() + 4;
        let avc = &entry[at..];
        let sps = u16::from_be_bytes([avc[6], avc[7]]) as usize;
        let pps = u16::from_be_bytes([avc[9 + sps], avc[10 + sps]]) as usize;
        let mut head = vec![0, 0, 0, 1];
        head.extend(&avc[8..8 + sps]);
        head.extend([0, 0, 0, 1]);
        head.extend(&avc[11 + sps..11 + sps + pps]);
        let sizes = table(data, b"stsz");
        let offsets = table(data, b"co64");
        (0..word(sizes, 8) as usize)
            .map(|n| {
                let size = word(sizes, 12 + 4 * n) as usize;
                let offset = word(offsets, 8 + 8 * n + 4) as usize;
                let mut stream = std::mem::take(&mut head);
                let mut sample = &data[offset..offset + size];
                while !sample.is_empty() {
                    let (unit, rest) = sample[4..].split_at(word(sample, 0) as usize);
                    stream.extend([0, 0, 0, 1]);
                    stream.extend(unit);
                    sample = rest;
                }
                let picture = decoder.decode(&stream).unwrap().unwrap();
                assert_eq!(picture.dimensions(), (768, 544));
                let stride = picture.strides().0;
                let rows = picture.y().chunks(stride).take(544);
                rows.flat_map(|r| &r[..768]).copied().collect()
            })
            .collect()
    }

    /// Length of the sound, in thousandths of a second, from the edit list.
    fn sound_time(data: &[u8]) -> u32 {
        let moov = find(data, &[b"moov"]).unwrap();
        // The second track.
        let first = moov.windows(4).position(|w| w == b"trak").unwrap();
        let second = first
            + 4
            + moov[first + 4..]
                .windows(4)
                .position(|w| w == b"trak")
                .unwrap();
        let elst = find(&moov[second - 4..], &[b"trak", b"edts", b"elst"]).unwrap();
        u32::from_be_bytes(elst[8..12].try_into().unwrap())
    }

    #[test]
    fn pictures_come_back_sharp() {
        let mut w = writer(48_000);
        // One-pixel stripes, the hardest for a video, moving at each picture.
        let image = |n: usize| -> Vec<u8> { (0..N).map(|i| ((i + n) % 2) as u8).collect() };
        for n in 0..5 {
            w.push(&capture(image(n), 957, 48_000)).unwrap();
        }
        let pictures = decode(&w.finish().unwrap().into_inner());
        assert_eq!(pictures.len(), 5);
        let (black, white) = (
            to_yuv(c64_debug::PALETTE[0])[0],
            to_yuv(c64_debug::PALETTE[1])[0],
        );
        for (n, picture) in pictures.iter().enumerate() {
            let frame = image(n);
            for (i, &y) in picture.iter().enumerate() {
                let (x, line) = (i % 768 / 2, i / 768 / 2);
                let color = frame[line * PAL.frame_width + x];
                let wanted = if color == 0 { black } else { white };
                assert!(y.abs_diff(wanted) <= 12, "picture {n}, {x},{line}: {y}");
            }
        }
    }

    #[test]
    fn sound_stays_with_the_pictures() {
        // 100 frames: 1.995 s. Whole sound, none at all (warp), the first half only, twice too much.
        for (first, second) in [(957, 957), (0, 0), (957, 0), (1914, 1914)] {
            let mut w = writer(48_000);
            for n in 0..100 {
                let samples = if n < 50 { first } else { second };
                w.push(&capture(vec![6; N], samples, 48_000)).unwrap();
            }
            let time = sound_time(&w.finish().unwrap().into_inner());
            assert!(time.abs_diff(1995) <= 70, "{first}, {second}: {time} ms");
        }
    }

    #[test]
    fn an_unusual_rate_is_converted() {
        let mut w = writer(96_000);
        assert_eq!(w.rate, DEFAULT_RATE);
        for _ in 0..50 {
            w.push(&capture(vec![6; N], 1915, 96_000)).unwrap();
        }
        assert!(w.samples.abs_diff(50 * 957) <= 60, "{}", w.samples);

        let mut out = Vec::new();
        let mut r = Resampler::default();
        // A ramp stays one, across the calls.
        r.push(&[1.0, 2.0, 3.0], 1, 2, &mut out);
        r.push(&[4.0], 1, 2, &mut out);
        assert_eq!(out, [0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5]);
    }

    #[test]
    fn every_machine_can_be_recorded() {
        let pal = c64_core::VideoStandard::Pal;
        for (machine, timing) in [
            (Machine::C64, &Timing::NTSC),
            (Machine::Plus4, c64_core::ted::timing(pal)),
        ] {
            for scale in [2, 4] {
                let n = timing.frame_width * timing.frame_height;
                let out = Cursor::new(Vec::new());
                let mut w = MovieWriter::new(out, machine, timing, scale, 44_100).unwrap();
                let frame: Vec<u8> = (0..n).map(|i| i as u8).collect();
                w.push(&capture(frame, 700, 44_100)).unwrap();
                // A frame of another size is refused.
                assert!(w.push(&capture(vec![0; 10], 0, 44_100)).is_err());
                assert!(w.finish().is_ok());
            }
        }
    }
}
