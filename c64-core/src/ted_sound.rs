//! Sound of the TED (C16, Plus/4; decision 0022).
//!
//! Two voices. Each has a 10-bit counter that counts up from its frequency
//! register (voice 1: $FF0E and bits 0-1 of $FF12; voice 2: $FF0F and bits
//! 0-1 of $FF10) once every `COUNT_CYCLES` cycles of the double clock; when it
//! reaches $3FF it starts again from the register and the voice's square
//! wave changes level. A tone of register value `f` is therefore at
//! `clock / (2 * COUNT_CYCLES * (1023 - f))` Hz (measured on VICE `xplus4`:
//! `tests/fixtures/asm/ted/ted_sound.asm`, `vice_audio ted_sound --plus4`).
//!
//! $FF11: bits 0-3 the volume (above 8, 8), bit 4 voice 1 on, bit 5 voice 2
//! on (square), bit 6 voice 2 plays noise instead, bit 7 "D/A" mode: the
//! counters are held and the voices that are on stay high, so that the
//! volume alone sets the output (digitized sound).
//!
//! The noise is an 8-bit shift register clocked each time voice 2's counter
//! reaches $3FF; its bits repeat every 255 (taps measured on `xplus4`).
//!
//! The output level depends on the volume and on how many voices are high:
//! `LEVEL_ONE` and `LEVEL_TWO`, measured on `xplus4` (two voices high give
//! more than twice one). Samples are averages of it over their period.

/// Cycles of the double clock between two counts of the voice counters.
pub const COUNT_CYCLES: u32 = 8;

/// Output level with one voice high, at each volume (0 to 8), out of 32768.
pub const LEVEL_ONE: [u16; 9] = [0, 585, 1609, 2633, 3657, 4681, 5705, 6729, 7753];

/// Output level with both voices high.
pub const LEVEL_TWO: [u16; 9] = [0, 1171, 3283, 5525, 7983, 10657, 13547, 16653, 19975];

/// Registers of the sound, as offsets in the TED.
pub const FREQ1_LO: usize = 0x0e;
pub const FREQ2_LO: usize = 0x0f;
pub const FREQ2_HI: usize = 0x10;
pub const CONTROL: usize = 0x11;
pub const FREQ1_HI: usize = 0x12;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct TedSound {
    /// Counters of the two voices and their square-wave levels.
    counter: [u16; 2],
    high: [bool; 2],
    /// Shift register of the noise.
    noise: u8,
    /// Cycles until the next count.
    prescaler: u32,
    #[serde(skip)]
    sampling: Sampling,
}

/// Turning the output into samples: a host setting, kept across resets.
#[derive(Clone, Default)]
struct Sampling {
    /// Samples per second (0: none made).
    rate: u32,
    cycles_per_sample: f64,
    phase: f64,
    sum: f32,
    count: u32,
    samples: Vec<f32>,
    /// Do not compute the samples (warp).
    paused: bool,
    /// Machine clock, Hz.
    clock_hz: u32,
}

impl TedSound {
    /// Sets the sample rate (0: no samples) for a machine clocked at
    /// `clock_hz`.
    pub fn set_sample_rate(&mut self, rate: u32, clock_hz: u32) {
        let s = &mut self.sampling;
        s.rate = rate;
        s.clock_hz = clock_hz;
        s.cycles_per_sample = if rate == 0 {
            0.0
        } else {
            f64::from(clock_hz) / f64::from(rate)
        };
        s.phase = 0.0;
        s.sum = 0.0;
        s.count = 0;
        s.samples.clear();
    }

    pub fn sample_rate(&self) -> u32 {
        self.sampling.rate
    }

    /// Samples made since the last call.
    pub fn take_samples(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.sampling.samples)
    }

    /// No samples while paused (warp): the machine reads nothing of them.
    pub fn set_paused(&mut self, paused: bool) {
        self.sampling.paused = paused;
    }

    /// Back to the power-on state, keeping the sampling.
    pub fn reset(&mut self) {
        let sampling = std::mem::take(&mut self.sampling);
        *self = Self::default();
        self.sampling = sampling;
    }

    /// Takes the state of another (a snapshot), keeping the sampling.
    pub fn restore_from(&mut self, saved: TedSound) {
        let sampling = std::mem::take(&mut self.sampling);
        *self = saved;
        self.sampling = sampling;
    }

    /// One cycle of the double clock, with the TED registers.
    pub fn tick(&mut self, regs: &[u8; 0x40]) {
        let control = regs[CONTROL];
        let da = control & 0x80 != 0;
        if self.prescaler == 0 {
            self.prescaler = COUNT_CYCLES;
            if da {
                self.counter = [0; 2];
                self.high = [true; 2];
            } else {
                let freq = [
                    u16::from(regs[FREQ1_LO]) | (u16::from(regs[FREQ1_HI] & 3) << 8),
                    u16::from(regs[FREQ2_LO]) | (u16::from(regs[FREQ2_HI] & 3) << 8),
                ];
                for v in 0..2 {
                    self.counter[v] = (self.counter[v] + 1) & 0x3ff;
                    if self.counter[v] == 0x3ff {
                        self.counter[v] = freq[v];
                        self.high[v] = !self.high[v];
                        if v == 1 {
                            self.clock_noise();
                        }
                    }
                }
            }
        }
        self.prescaler -= 1;
        if self.sampling.cycles_per_sample > 0.0 && !self.sampling.paused {
            let level = self.level(control);
            self.sample(level);
        }
    }

    fn clock_noise(&mut self) {
        // The new bit is the parity of the bits that came 2, 5, 6 and 8
        // steps before; never all zeros.
        let n = if self.noise == 0 { 0xff } else { self.noise };
        let bit = (n >> 1) ^ (n >> 4) ^ (n >> 5) ^ (n >> 7);
        self.noise = (n << 1) | (bit & 1);
    }

    /// Output level, out of 1.
    fn level(&self, control: u8) -> f32 {
        let volume = usize::from((control & 0x0f).min(8));
        let mut on = 0;
        if control & 0x10 != 0 && self.high[0] {
            on += 1;
        }
        let voice2 = if control & 0x80 != 0 {
            control & 0x60 != 0
        } else if control & 0x40 != 0 {
            self.noise & 1 != 0
        } else {
            control & 0x20 != 0 && self.high[1]
        };
        if voice2 {
            on += 1;
        }
        let level = match on {
            0 => 0,
            1 => LEVEL_ONE[volume],
            _ => LEVEL_TWO[volume],
        };
        f32::from(level) / 32768.0
    }

    fn sample(&mut self, level: f32) {
        let s = &mut self.sampling;
        s.sum += level;
        s.count += 1;
        s.phase += 1.0;
        if s.phase >= s.cycles_per_sample {
            s.phase -= s.cycles_per_sample;
            s.samples.push(s.sum / s.count as f32);
            s.sum = 0.0;
            s.count = 0;
        }
    }

    /// Square-wave levels of the two voices, and the noise output.
    pub fn outputs(&self) -> ([bool; 2], bool) {
        (self.high, self.noise & 1 != 0)
    }

    /// Frequency of a voice register value, in Hz, on a machine clocked at
    /// `clock_hz`.
    pub fn frequency(value: u16, clock_hz: u32) -> f64 {
        f64::from(clock_hz) / (2.0 * f64::from(COUNT_CYCLES) * f64::from(1023 - value.min(1022)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn regs(control: u8, f1: u16) -> [u8; 0x40] {
        let mut r = [0; 0x40];
        r[CONTROL] = control;
        r[FREQ1_LO] = f1 as u8;
        r[FREQ1_HI] = (f1 >> 8) as u8;
        r
    }

    /// A square wave of the register's frequency.
    #[test]
    fn voice_1_square_wave() {
        let mut s = TedSound::default();
        let r = regs(0x18, 0x3f0);
        let mut changes = Vec::new();
        let mut last = s.high[0];
        for c in 0..2000 {
            s.tick(&r);
            if s.high[0] != last {
                changes.push(c);
                last = s.high[0];
            }
        }
        // (1023 - $3F0) = 15 counts of 8 cycles between changes.
        let gaps: Vec<_> = changes.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps.iter().all(|&g| g == 120), "{gaps:?}");
        assert!((TedSound::frequency(0x3f0, 1_773_447) - 7389.4).abs() < 0.1);
    }

    /// The noise repeats every 255 steps, as on `xplus4`.
    #[test]
    fn noise_period() {
        let mut s = TedSound::default();
        let seq: Vec<u8> = (0..600)
            .map(|_| {
                s.clock_noise();
                s.noise & 1
            })
            .collect();
        assert!((0..300).all(|i| seq[i] == seq[i + 255]));
        assert!((1..255).all(|p| (0..300).any(|i| seq[i] != seq[i + p])));
    }

    #[test]
    fn samples_follow_the_rate() {
        let mut s = TedSound::default();
        s.set_sample_rate(44_100, 1_773_447);
        let r = regs(0x98, 0);
        for _ in 0..1_773_447 {
            s.tick(&r);
        }
        let n = s.take_samples().len();
        assert!((44_099..=44_101).contains(&n), "{n}");
    }
}
