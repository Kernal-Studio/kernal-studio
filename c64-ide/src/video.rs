//! Video recording of the C64 screen: animated GIF here, MP4 with sound in `movie.rs`.
//!
//! The emulator thread sends each finished VIC-II frame (color indexes, of
//! the size given by the machine's `Timing`), with the sound made since the one before, into a
//! channel; a writer thread encodes them as they come.
//! Time is that of the emulated machine: a PAL frame lasts 2 hundredths of
//! a second in the GIF (pausing freezes the video, a machine that is too
//! slow does not slow it down). A GIF counts in hundredths and browsers
//! slow down shorter delays, so an NTSC recording (60 frames a second)
//! drops one frame in six and keeps 2 hundredths for the others
//! (decision 0011).
//!
//! The global palette of the GIF is that of the machine, lossless: 16
//! colors, or the 128 of the TED on a C16 or Plus/4. To keep files small, a frame identical to the previous one
//! lengthens the previous one, and only the rectangle that changed is
//! written (the pixels around stay those of the previous frame).

use std::borrow::Cow;
use std::io::{Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;

use c64_core::{Machine, Timing};
use c64_i18n::tr;

use crate::movie::MovieWriter;

/// Duration of a frame in the GIF, in hundredths of a second (50 Hz).
pub const FRAME_DELAY_CS: u16 = 2;

/// On NTSC, one frame in this many is not written.
const NTSC_DROP_ONE_IN: u64 = 6;

/// A finished frame, and the sound since the one before.
pub struct Capture {
    /// Color indexes.
    pub frame: Vec<u8>,
    /// Samples from -1 to 1, and their number per second.
    pub samples: Vec<f32>,
    pub rate: u32,
}

/// Channel through which the emulator sends its frames.
pub type FrameSink = Sender<Capture>;

/// Kind of video file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// H.264 and AAC, each pixel of the machine drawn as a square of this many pixels.
    Mp4 { scale: usize },
    /// Animated GIF: exact colors, no sound.
    Gif,
}

impl Format {
    pub const ALL: [Self; 3] = [Self::Mp4 { scale: 2 }, Self::Mp4 { scale: 4 }, Self::Gif];

    /// Text of the menus, for the frames of `timing`.
    pub fn label(self, timing: &Timing) -> String {
        match self {
            Self::Mp4 { scale } => tr!(
                "MP4 with sound, {width} × {height}…",
                width = timing.frame_width * scale,
                height = timing.frame_height * scale
            ),
            Self::Gif => tr!(
                "Animated GIF without sound, {width} × {height}…",
                width = timing.frame_width,
                height = timing.frame_height
            ),
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 { .. } => "mp4",
            Self::Gif => "gif",
        }
    }
}

/// Colors of the frames of `machine`: the 16 of the VIC-II, or the 128 of the TED.
pub fn palette(machine: Machine) -> &'static [[u8; 3]] {
    if machine.has_ted() {
        &*c64_core::ted::PALETTE
    } else {
        &c64_debug::PALETTE
    }
}

/// Rectangle of a frame: (left, top, width, height).
type Rect = (usize, usize, usize, usize);

/// Size of the frames: (width, height).
type Size = (usize, usize);

/// GIF encoder of C64 frames, independent of the threads (testable).
pub struct GifWriter<W: Write> {
    encoder: gif::Encoder<W>,
    size: Size,
    /// Last frame received (reference for the changed rectangle).
    previous: Option<Vec<u8>>,
    /// Frame to write, waiting for its duration (known at the next different
    /// frame).
    pending: Option<gif::Frame<'static>>,
    /// One frame in this many is dropped (0: none).
    drop_one_in: u64,
    /// Frames received.
    received: u64,
    /// Bits of a pixel that make its color index.
    color_mask: u8,
}

impl<W: Write> GifWriter<W> {
    /// Writer of the frames of `machine`, of the size given by `timing`.
    pub fn new(out: W, machine: Machine, timing: &Timing) -> Result<Self, String> {
        let size = (timing.frame_width, timing.frame_height);
        let colors = palette(machine);
        let palette: Vec<u8> = colors.iter().flatten().copied().collect();
        let mut encoder = gif::Encoder::new(out, size.0 as u16, size.1 as u16, &palette)
            .map_err(|e| e.to_string())?;
        encoder
            .set_repeat(gif::Repeat::Infinite)
            .map_err(|e| e.to_string())?;
        Ok(Self {
            encoder,
            size,
            previous: None,
            pending: None,
            drop_one_in: match timing.standard {
                c64_core::VideoStandard::Pal => 0,
                c64_core::VideoStandard::Ntsc => NTSC_DROP_ONE_IN,
            },
            received: 0,
            color_mask: (colors.len() - 1) as u8,
        })
    }

    /// Adds a VIC-II frame (color indexes).
    pub fn push(&mut self, frame: &[u8]) -> Result<(), String> {
        let (width, height) = self.size;
        if frame.len() != width * height {
            return Err(tr!("the frame size changed").into());
        }
        self.received += 1;
        if self.drop_one_in != 0 && self.received.is_multiple_of(self.drop_one_in) {
            return Ok(());
        }
        let rect = match &self.previous {
            None => Some((0, 0, width, height)),
            Some(prev) => changed_rect(prev, frame, self.size),
        };
        let Some(rect) = rect else {
            // Identical frame: the previous one lasts longer.
            if let Some(p) = &mut self.pending {
                if p.delay > u16::MAX - FRAME_DELAY_CS {
                    self.flush()?;
                    // The frame repeats: a one-pixel rectangle is enough.
                    self.pending = Some(sub_frame(frame, width, (0, 0, 1, 1), self.color_mask));
                } else {
                    p.delay += FRAME_DELAY_CS;
                }
            }
            return Ok(());
        };
        self.flush()?;
        self.pending = Some(sub_frame(frame, width, rect, self.color_mask));
        match &mut self.previous {
            Some(prev) => prev.copy_from_slice(frame),
            None => self.previous = Some(frame.to_vec()),
        }
        Ok(())
    }

    /// Writes the pending frame.
    fn flush(&mut self) -> Result<(), String> {
        if let Some(frame) = self.pending.take() {
            self.encoder
                .write_frame(&frame)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Finishes the file and returns the output.
    pub fn finish(mut self) -> Result<W, String> {
        self.flush()?;
        self.encoder.into_inner().map_err(|e| e.to_string())
    }
}

/// Smallest rectangle that holds the differing pixels (None: identical
/// frames).
fn changed_rect(prev: &[u8], next: &[u8], (width, height): Size) -> Option<Rect> {
    let rows = |y: usize| &prev[y * width..(y + 1) * width];
    let rows_next = |y: usize| &next[y * width..(y + 1) * width];
    let top = (0..height).find(|&y| rows(y) != rows_next(y))?;
    let bottom = (top..height).rev().find(|&y| rows(y) != rows_next(y))?;
    let (mut left, mut right) = (width, 0);
    for y in top..=bottom {
        let (a, b) = (rows(y), rows_next(y));
        if let Some(l) = (0..left).find(|&x| a[x] != b[x]) {
            left = l;
        }
        if let Some(r) = (right..width).rev().find(|&x| a[x] != b[x]) {
            right = right.max(r);
        }
    }
    Some((left, top, right - left + 1, bottom - top + 1))
}

/// GIF frame that only holds `rect` of `frame` (`frame_width` pixels wide).
fn sub_frame(
    frame: &[u8],
    frame_width: usize,
    (left, top, width, height): Rect,
    color_mask: u8,
) -> gif::Frame<'static> {
    let mut buffer = Vec::with_capacity(width * height);
    for y in top..top + height {
        let row = &frame[y * frame_width + left..][..width];
        buffer.extend(row.iter().map(|&c| c & color_mask));
    }
    gif::Frame {
        delay: FRAME_DELAY_CS,
        dispose: gif::DisposalMethod::Keep,
        left: left as u16,
        top: top as u16,
        width: width as u16,
        height: height as u16,
        buffer: Cow::Owned(buffer),
        ..Default::default()
    }
}

fn write_gif(
    out: impl Write,
    captures: Receiver<Capture>,
    machine: Machine,
    timing: &Timing,
    counter: &AtomicU64,
) -> Result<(), String> {
    let mut writer = GifWriter::new(out, machine, timing)?;
    for capture in captures {
        writer.push(&capture.frame)?;
        counter.fetch_add(1, Ordering::Relaxed);
    }
    writer.finish()?.flush().map_err(|e| e.to_string())
}

fn write_mp4(
    out: impl Write + Seek,
    captures: Receiver<Capture>,
    machine: Machine,
    timing: &'static Timing,
    scale: usize,
    counter: &AtomicU64,
) -> Result<(), String> {
    // The rate of the sound comes with the first frame, sent as soon as the recording starts.
    let mut captures = captures.into_iter();
    let Some(first) = captures.next() else {
        return Err(tr!("nothing was recorded").into());
    };
    let mut writer = MovieWriter::new(out, machine, timing, scale, first.rate)?;
    for capture in std::iter::once(first).chain(captures) {
        writer.push(&capture)?;
        counter.fetch_add(1, Ordering::Relaxed);
    }
    writer.finish()?.flush().map_err(|e| e.to_string())
}

/// Recording in progress: the writer thread and what it received.
pub struct Recording {
    path: PathBuf,
    /// Frames received.
    frames: Arc<AtomicU64>,
    /// Duration of a frame of the machine, in seconds.
    frame_seconds: f64,
    thread: Option<JoinHandle<Result<(), String>>>,
}

impl Recording {
    /// Creates the file and starts the writer thread. The returned channel
    /// goes to the emulator; the recording ends when it is dropped (the file
    /// is then completed).
    pub fn start(
        path: &Path,
        format: Format,
        machine: Machine,
        timing: &'static Timing,
    ) -> Result<(Self, FrameSink), String> {
        let file = std::fs::File::create(path).map_err(|e| {
            tr!(
                "Cannot create {path}: {error}",
                path = path.display(),
                error = e
            )
        })?;
        let out = std::io::BufWriter::new(file);
        let (tx, rx) = mpsc::channel();
        let frames = Arc::new(AtomicU64::new(0));
        let counter = frames.clone();
        let thread = std::thread::Builder::new()
            .name("video".into())
            .spawn(move || match format {
                Format::Gif => write_gif(out, rx, machine, timing, &counter),
                Format::Mp4 { scale } => write_mp4(out, rx, machine, timing, scale, &counter),
            })
            .map_err(|e| e.to_string())?;
        Ok((
            Self {
                path: path.to_owned(),
                frames,
                frame_seconds: timing.cycles_per_frame() as f64 / f64::from(timing.clock_hz),
                thread: Some(thread),
            },
            tx,
        ))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Recorded duration, in seconds of emulated time.
    pub fn seconds(&self) -> f64 {
        self.frames.load(Ordering::Relaxed) as f64 * self.frame_seconds
    }

    /// The writer thread has finished (channel dropped, or write error).
    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(|t| t.is_finished())
    }

    /// Waits for the writing to end and returns its result.
    pub fn join(mut self) -> Result<(), String> {
        match self.thread.take().map(|t| t.join()) {
            Some(Ok(result)) => result,
            Some(Err(_)) => Err(tr!("unexpected error while writing the file").into()),
            None => Ok(()),
        }
    }
}

impl Drop for Recording {
    /// Completes the file. The channel must already be dropped (the emulator
    /// is destroyed first, see the field order of `EmuView`).
    fn drop(&mut self) {
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAL: &Timing = &Timing::PAL;
    const FRAME_WIDTH: usize = PAL.frame_width;
    const SIZE: Size = (FRAME_WIDTH, PAL.frame_height);
    const N: usize = FRAME_WIDTH * PAL.frame_height;

    /// (left, top, width, height, delay) of a decoded frame.
    type FrameInfo = (u16, u16, u16, u16, u16);

    /// Decodes a GIF: (left, top, width, height, delay) of each frame and
    /// the final composed frame.
    fn decode(data: &[u8]) -> (Vec<FrameInfo>, Vec<u8>) {
        let mut opts = gif::DecodeOptions::new();
        opts.set_color_output(gif::ColorOutput::Indexed);
        let mut dec = opts.read_info(data).unwrap();
        let mut canvas = vec![0u8; N];
        let mut frames = Vec::new();
        while let Some(f) = dec.read_next_frame().unwrap() {
            frames.push((f.left, f.top, f.width, f.height, f.delay));
            for y in 0..f.height as usize {
                for x in 0..f.width as usize {
                    canvas[(f.top as usize + y) * FRAME_WIDTH + f.left as usize + x] =
                        f.buffer[y * f.width as usize + x];
                }
            }
        }
        (frames, canvas)
    }

    #[test]
    fn repeated_frames_lengthen_the_previous_one() {
        let mut w = GifWriter::new(Vec::new(), Machine::C64, PAL).unwrap();
        let blue = vec![6u8; N];
        for _ in 0..3 {
            w.push(&blue).unwrap();
        }
        let (frames, canvas) = decode(&w.finish().unwrap());
        assert_eq!(frames, vec![(0, 0, 384, 272, 6)]);
        assert!(canvas.iter().all(|&c| c == 6));
    }

    #[test]
    fn only_the_changed_rectangle_is_written() {
        let mut w = GifWriter::new(Vec::new(), Machine::C64, PAL).unwrap();
        let mut img = vec![14u8; N];
        w.push(&img).unwrap();
        img[40 * FRAME_WIDTH + 10] = 1;
        img[50 * FRAME_WIDTH + 30] = 2;
        w.push(&img).unwrap();
        w.push(&img).unwrap();
        img[0] = 0;
        w.push(&img).unwrap();
        let (frames, canvas) = decode(&w.finish().unwrap());
        assert_eq!(
            frames,
            vec![(0, 0, 384, 272, 2), (10, 40, 21, 11, 4), (0, 0, 1, 1, 2),]
        );
        assert_eq!(canvas, img);
    }

    #[test]
    fn ntsc_drops_one_frame_in_six() {
        let ntsc = &Timing::NTSC;
        let n = ntsc.frame_width * ntsc.frame_height;
        let mut w = GifWriter::new(Vec::new(), Machine::C64, ntsc).unwrap();
        // 12 different frames (one second on NTSC is about 60): 10 written.
        for i in 0..12u8 {
            w.push(&vec![i & 0x0f; n]).unwrap();
        }
        let data = w.finish().unwrap();
        let mut dec = gif::DecodeOptions::new().read_info(&data[..]).unwrap();
        let mut delays = Vec::new();
        while let Some(f) = dec.read_next_frame().unwrap() {
            assert_eq!((f.width, f.height), (384, 247));
            delays.push(f.delay);
        }
        assert_eq!(delays, vec![2; 10], "0.2 s for 12 frames of 1/60 s");
        // A frame of another size is refused.
        let mut w = GifWriter::new(Vec::new(), Machine::C64, ntsc).unwrap();
        assert!(w.push(&vec![0; N]).is_err());
    }

    /// A C16 or Plus/4 has 128 colors, each one kept.
    #[test]
    fn ted_colors_are_kept() {
        let timing = c64_core::ted::timing(c64_core::VideoStandard::Pal);
        let n = timing.frame_width * timing.frame_height;
        let img: Vec<u8> = (0..n).map(|i| (i % 128) as u8).collect();
        let mut w = GifWriter::new(Vec::new(), Machine::Plus4, timing).unwrap();
        w.push(&img).unwrap();
        let data = w.finish().unwrap();
        let mut dec = gif::DecodeOptions::new().read_info(&data[..]).unwrap();
        let palette = dec.global_palette().unwrap().to_vec();
        assert_eq!(palette, c64_core::ted::PALETTE.as_flattened());
        assert_eq!(dec.read_next_frame().unwrap().unwrap().buffer[..], img[..]);
    }

    #[test]
    fn changed_rect_bounds() {
        let a = vec![0u8; N];
        assert_eq!(changed_rect(&a, &a, SIZE), None);
        let mut b = a.clone();
        b[N - 1] = 3;
        b[100 * FRAME_WIDTH + 200] = 3;
        assert_eq!(changed_rect(&a, &b, SIZE), Some((200, 100, 184, 172)));
    }
}
