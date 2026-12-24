//! Audio output (cpal): the emulator thread drops the SID samples into a
//! shared buffer, which the sound card callback drains. The music editor has
//! a buffer of its own, mixed with the first one.
//!
//! On Linux, cpal first tries PulseAudio (also served by PipeWire through
//! pipewire-pulse), then falls back to ALSA: the ALSA "default" device only
//! goes through PipeWire if pipewire-alsa is installed, otherwise it is
//! silent.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use c64_i18n::tr;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

/// Beyond this lead (in seconds), the oldest samples are dropped: the
/// emulator clock and the sound card clock drift apart.
const MAX_LATENCY: f32 = 0.12;
/// Lead kept after such a catch-up.
const KEPT_LATENCY: f32 = 0.05;

/// Periods of the sound card per second. Without a size asked for, PulseAudio
/// and PipeWire keep two seconds of sound in advance.
const PERIODS_PER_SECOND: u32 = 50;

/// Producer side: where to drop the samples.
#[derive(Clone)]
pub struct AudioSink {
    buffer: Arc<Mutex<VecDeque<f32>>>,
    pub sample_rate: u32,
    /// Microseconds between the callback and the loudspeaker.
    output_latency: Arc<AtomicU32>,
}

impl AudioSink {
    pub fn push(&self, samples: &[f32]) {
        let mut buf = self.buffer.lock().expect("audio buffer");
        buf.extend(samples);
        let max = (self.sample_rate as f32 * MAX_LATENCY) as usize;
        if buf.len() > max {
            let keep = (self.sample_rate as f32 * KEPT_LATENCY) as usize;
            let drop = buf.len() - keep;
            buf.drain(..drop);
        }
    }

    /// Seconds of sound waiting to be played.
    pub fn buffered(&self) -> f32 {
        self.buffer.lock().expect("audio buffer").len() as f32 / self.sample_rate as f32
    }

    /// Time before a sample added now is heard.
    pub fn delay(&self) -> Duration {
        let output = self.output_latency.load(Ordering::Relaxed) as u64;
        Duration::from_secs_f32(self.buffered()) + Duration::from_micros(output)
    }

    #[cfg(test)]
    pub fn silent(sample_rate: u32) -> Self {
        Self {
            buffer: Default::default(),
            sample_rate,
            output_latency: Default::default(),
        }
    }

    #[cfg(test)]
    pub fn take(&self) -> Vec<f32> {
        self.buffer
            .lock()
            .expect("audio buffer")
            .drain(..)
            .collect()
    }

    /// Plays `time` of sound, as the sound card does.
    #[cfg(test)]
    pub fn play(&self, time: Duration) {
        let mut buf = self.buffer.lock().expect("audio buffer");
        let played = (time.as_secs_f32() * self.sample_rate as f32) as usize;
        let played = played.min(buf.len());
        buf.drain(..played);
    }

    /// Empties the buffer (pause, reset).
    pub fn clear(&self) {
        self.buffer.lock().expect("audio buffer").clear();
    }
}

/// Interface side: the open stream (it stops when dropped).
pub struct Audio {
    _stream: cpal::Stream,
    /// For the emulator.
    pub sink: AudioSink,
    /// For the music editor.
    pub music: AudioSink,
    /// Master volume, bits of an f32 from 0 to 1 (decision 0010).
    volume: Arc<AtomicU32>,
}

impl Audio {
    /// Opens the default output. Readable error if there is no sound card.
    pub fn open() -> Result<Self, String> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or(tr!("no audio output"))?;
        eprintln!("audio: host {}", host.id().name());
        let supported = device
            .default_output_config()
            .map_err(|e| tr!("audio configuration: {error}", error = e))?;
        // f32 is requested first (PulseAudio readily advertises I24 by
        // default); otherwise, conversion to the offered format.
        let supported = device
            .supported_output_configs()
            .ok()
            .and_then(|mut configs| {
                configs.find(|c| {
                    c.sample_format() == cpal::SampleFormat::F32
                        && c.channels() == supported.channels()
                })
            })
            .and_then(|c| c.try_with_sample_rate(supported.sample_rate()))
            .unwrap_or(supported);
        let sample_rate = supported.sample_rate();
        let output_latency = Arc::new(AtomicU32::new(0));
        let sink = || AudioSink {
            buffer: Default::default(),
            sample_rate,
            output_latency: output_latency.clone(),
        };
        let (sink, music) = (sink(), sink());
        let mut config: cpal::StreamConfig = supported.config();
        config.buffer_size = cpal::BufferSize::Fixed(sample_rate / PERIODS_PER_SECOND);
        let format = supported.sample_format();
        let volume = Arc::new(AtomicU32::new(1.0f32.to_bits()));
        let stream = open_stream(&device, config, format, &sink, &music, &volume).or_else(|e| {
            // A device that refuses this size: its own, whatever the delay.
            eprintln!("audio: {e}; default buffer size");
            open_stream(&device, supported.config(), format, &sink, &music, &volume)
        })?;
        Ok(Self {
            _stream: stream,
            sink,
            music,
            volume,
        })
    }

    /// Master volume of the emulator and the music editor, from 0 to 1.
    pub fn set_volume(&self, volume: f32) {
        self.volume
            .store(volume.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }
}

/// Opens a stream that mixes both sinks, and starts it.
fn open_stream(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    format: cpal::SampleFormat,
    sink: &AudioSink,
    music: &AudioSink,
    volume: &Arc<AtomicU32>,
) -> Result<cpal::Stream, String> {
    let channels = config.channels as usize;
    let volume = volume.clone();
    let latency = sink.output_latency.clone();
    let sources = [sink.buffer.clone(), music.buffer.clone()];
    // When samples run short, the last value decays towards 0 (no
    // click).
    let mut last = [0.0f32; 2];
    let fill = move |out: &mut [f32]| {
        let mut bufs = sources.each_ref().map(|s| s.lock().expect("audio buffer"));
        let gain = f32::from_bits(volume.load(Ordering::Relaxed));
        for frame in out.chunks_mut(channels) {
            for (last, buf) in last.iter_mut().zip(&mut bufs) {
                *last = match buf.pop_front() {
                    Some(s) => s,
                    None => *last * 0.995,
                };
            }
            frame.fill(((last[0] + last[1]) * gain).clamp(-1.0, 1.0));
        }
    };
    use cpal::SampleFormat as F;
    let stream = match format {
        F::F32 => build::<f32>(device, config, latency, fill),
        F::F64 => build::<f64>(device, config, latency, fill),
        F::I8 => build::<i8>(device, config, latency, fill),
        F::I16 => build::<i16>(device, config, latency, fill),
        F::I24 => build::<cpal::I24>(device, config, latency, fill),
        F::I32 => build::<i32>(device, config, latency, fill),
        F::U8 => build::<u8>(device, config, latency, fill),
        F::U16 => build::<u16>(device, config, latency, fill),
        F::U32 => build::<u32>(device, config, latency, fill),
        f => {
            return Err(tr!(
                "unsupported audio format: {format}",
                format = format!("{f:?}")
            ));
        }
    }
    .map_err(|e| tr!("audio stream: {error}", error = e))?;
    stream
        .play()
        .map_err(|e| tr!("audio playback: {error}", error = e))?;
    Ok(stream)
}

/// Opens a stream in format `T`, filled in f32 then converted.
fn build<T: cpal::SizedSample + cpal::FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    latency: Arc<AtomicU32>,
    mut fill: impl FnMut(&mut [f32]) + Send + 'static,
) -> Result<cpal::Stream, cpal::Error> {
    let mut tmp = Vec::new();
    device.build_output_stream(
        config,
        move |out: &mut [T], info: &cpal::OutputCallbackInfo| {
            let time = info.timestamp();
            let ahead = time.playback.duration_since(time.callback);
            latency.store(ahead.as_micros() as u32, Ordering::Relaxed);
            tmp.resize(out.len(), 0.0);
            fill(&mut tmp);
            for (d, &s) in out.iter_mut().zip(&tmp) {
                *d = T::from_sample(s);
            }
        },
        |e| eprintln!("audio: {e}"),
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sink_drops_old_samples_beyond_the_latency() {
        let sink = AudioSink::silent(1000);
        sink.push(&[0.5; 100]);
        assert_eq!(sink.buffer.lock().unwrap().len(), 100);
        sink.push(&[0.25; 50]);
        // 150 > 120: the 50 most recent are kept.
        let buf = sink.buffer.lock().unwrap();
        assert_eq!(buf.len(), 50);
        assert!(buf.iter().all(|&s| s == 0.25));
    }
}

#[cfg(test)]
mod manual {
    /// Neither producer runs dry in front of the real sound card (silent).
    #[test]
    #[ignore]
    fn producers_keep_up() {
        use crate::emulator::{Command, Emulator};
        let audio = super::Audio::open().expect("audio output");
        let emu = Emulator::start(c64_core::Roms::default(), || {});
        // $1000: jmp $1000.
        emu.send(Command::Audio(Some(audio.sink.clone())));
        emu.send(Command::RunPrg(vec![0x00, 0x10, 0x4c, 0x00, 0x10]));
        let playback = crate::music_playback::Playback::start(audio.music.clone(), || {});
        playback.play(&crate::assets::music::Music::default(), 0, 0, false);
        std::thread::sleep(std::time::Duration::from_secs(1));
        let mut empty = [0; 2];
        let mut lowest = [f32::MAX; 2];
        for _ in 0..4000 {
            for (i, sink) in [&audio.sink, &audio.music].into_iter().enumerate() {
                let left = sink.buffered();
                lowest[i] = lowest[i].min(left);
                empty[i] += u32::from(left == 0.0);
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        eprintln!("empty {empty:?}, lowest {lowest:?} s");
        assert!(empty.iter().all(|n| *n < 40), "{empty:?}");
    }

    /// The sound card keeps little sound in advance (silent): `cargo test -p
    /// c64-ide -- --ignored short_output_delay`.
    #[test]
    #[ignore]
    fn short_output_delay() {
        let audio = super::Audio::open().expect("audio output");
        std::thread::sleep(std::time::Duration::from_secs(2));
        let delay = audio.sink.delay();
        eprintln!("delay: {delay:?}");
        assert!(!delay.is_zero() && delay.as_millis() < 150, "{delay:?}");
    }

    /// Plays an A (440 Hz) for two seconds: `cargo test -p c64-ide -- --ignored beep`.
    #[test]
    #[ignore]
    fn beep() {
        let audio = super::Audio::open().expect("audio output");
        let rate = audio.sink.sample_rate as f32;
        for chunk in 0..40 {
            let s: Vec<f32> = (0..(rate as usize / 20))
                .map(|i| {
                    let t = (chunk * (rate as usize / 20) + i) as f32 / rate;
                    0.2 * (t * 440.0 * std::f32::consts::TAU).sin()
                })
                .collect();
            audio.sink.push(&s);
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}
