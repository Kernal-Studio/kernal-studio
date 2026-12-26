//! SID 6581 / 8580 (level 2 targeted).
//!
//! Rules taken from the documentation (6581 datasheet, Bob Yannes interview
//! on the design of the SID, Codebase64 articles on envelopes and noise)
//! and from comparison with VICE (reads of OSC3 and ENV3 in the traces). No
//! code from another emulator.
//!
//! - **Digital part**, on every cycle: oscillators (24-bit accumulator),
//!   sync and ring modulation, noise generator (23-bit shift register), ADSR
//!   envelopes (15-bit rate counter and exponential counter). Always
//!   computed: OSC3 and ENV3 are readable by the CPU. Compared with VICE
//!   instruction by instruction (`sid_osc` program).
//! - **Analog part**, only if a sample rate is requested: converters,
//!   state-variable filter (low-pass, band-pass, high-pass, resonance),
//!   volume. Samples are the average of the cycles they cover.
//!
//! Approximations: combined waveforms (logical AND of the selected
//! waveforms; the chip gives other values, specific to each model), filter
//! cutoff curve (average model for each version), write-only registers read
//! back as the last value written (without decay).

/// Chip version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum SidModel {
    /// Original SID (C64 "breadbin"): non-linear filter, strong DC offset
    /// ("digis" through the volume are audible).
    #[default]
    #[serde(rename = "6581")]
    Mos6581,
    /// C64C SID: more linear filter, almost no DC offset.
    #[serde(rename = "8580")]
    Mos8580,
}

impl SidModel {
    pub const ALL: [SidModel; 2] = [SidModel::Mos6581, SidModel::Mos8580];

    /// Chip number, also its name in `c64.toml` and `project.toml`.
    pub fn key(self) -> &'static str {
        match self {
            SidModel::Mos6581 => "6581",
            SidModel::Mos8580 => "8580",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.key() == key)
    }
}

/// Cycles between two envelope steps, depending on the value of A, D or R
/// (datasheet: attack from 2 ms to 8 s for 255 steps; decay and release
/// three times longer thanks to the exponential counter).
const RATE_PERIODS: [u16; 16] = [
    9, 32, 63, 95, 149, 220, 267, 313, 392, 977, 1954, 3126, 3907, 11720, 19532, 31251,
];

const CTRL_GATE: u8 = 0x01;
const CTRL_SYNC: u8 = 0x02;
const CTRL_RING: u8 = 0x04;
const CTRL_TEST: u8 = 0x08;
const CTRL_TRI: u8 = 0x10;
const CTRL_SAW: u8 = 0x20;
const CTRL_PULSE: u8 = 0x40;
const CTRL_NOISE: u8 = 0x80;

/// Noise register after a reset (bits as on the chip: the output takes bits
/// 20, 18, 14, 11, 9, 5, 2 and 0, the feedback bits 22 and 17).
const NOISE_SEED: u32 = 0x7f_fffe;
/// Bits of the noise register that reach the output (bits 11 to 4).
const NOISE_TAPS: [u32; 8] = [20, 18, 14, 11, 9, 5, 2, 0];
/// While TEST is held, the noise register fills with 1s from bit 0: after a
/// first delay bits 0 and 1 are 1, then at each step every 1 spreads to the
/// bit above. Cycles (first delay, step) on the 6581 and on the 8580,
/// measured in VICE.
const FILL_6581: (u32, u32) = (35_000, 1_000);
const FILL_8580: (u32, u32) = (2_519_870, 314_500);
/// The noise shifts 2 cycles after bit 19 goes to 1 (taken from VICE
/// traces).
const NOISE_DELAY: u8 = 2;
/// Envelope rate counter after a reset: it runs freely, its phase is
/// arbitrary; this value aligns our traces with VICE's (like the mains
/// phase for the TOD).
const RESET_RATE_COUNTER: u16 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub(crate) enum EnvState {
    Attack,
    DecaySustain,
    #[default]
    Release,
}

/// Divider of the exponential counter, changed when the level steps onto
/// $FF, $5D, $36, $1A, $0E, $06 or $00 (decay and release approximate an
/// exponential curve in steps). Between these values it keeps the last one
/// set, also on the way up during an attack.
fn exp_period_on(level: u8) -> Option<u8> {
    match level {
        0xff | 0x00 => Some(1),
        0x5d => Some(2),
        0x36 => Some(4),
        0x1a => Some(8),
        0x0e => Some(16),
        0x06 => Some(30),
        _ => None,
    }
}

/// Divider for a level, as if it had been reached by decaying (only used to
/// rebuild the state of a snapshot that does not hold it).
fn exp_period_below(level: u8) -> u8 {
    match level {
        0x5e.. => 1,
        0x37.. => 2,
        0x1b.. => 4,
        0x0f.. => 8,
        0x07.. => 16,
        0x01.. => 30,
        0 => 1,
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Envelope {
    pub(crate) level: u8,
    pub(crate) state: EnvState,
    /// 15-bit rate counter: counts up to the comparison value
    /// (`timing.rate_period`), then restarts from 0 one cycle later.
    pub(crate) rate_counter: u16,
    pub(crate) exp_counter: u8,
    pub(crate) attack_decay: u8,
    pub(crate) sustain_release: u8,
    pub(crate) gate: bool,
    /// Level 0 reached: the envelope is frozen until the next attack.
    pub(crate) frozen: bool,
    /// Delays inside the chip (saved after the rest, see snapshot.rs).
    #[serde(skip)]
    pub(crate) timing: EnvTiming,
}

/// The chip is pipelined: a rate match, an exponential counter match, a
/// GATE change take effect one to four cycles later. Rules measured on the
/// chip by sampling ENV3 (the reSID engine of VICE does the same):
///
/// - the rate counter is compared with the period of the current state
///   minus one; on a match, it restarts from 0 on the next cycle;
/// - in attack, the level then goes up 2 cycles later;
/// - in decay or release, the exponential counter counts that cycle; when it
///   reaches its divider, it is cleared 1 cycle later (divider 1) or 2 cycles
///   later (other dividers), and the level goes down on the cycle after that;
/// - GATE on selects the decay rate at once and the attack rate 2 cycles
///   later (3 if an exponential step is just about to land); GATE off
///   selects the release rate 1 or 2 cycles later depending on the state;
/// - AD and SR writes change the period of the current state at once;
/// - ENV3 gives the level from the start of the cycle.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct EnvTiming {
    /// Level at the start of the cycle (what ENV3 reads).
    env3: u8,
    /// Rate counter comparison value (period of the state minus one).
    rate_period: u16,
    /// The rate counter matched: it restarts from 0 on the next cycle.
    rate_matched: bool,
    /// Divider of the exponential counter.
    exp_period: u8,
    /// Cycles before the exponential counter is cleared (0: none pending).
    exp_delay: u8,
    /// Cycles before the level steps (0: none pending).
    step_delay: u8,
    /// State asked for by the last GATE change, and cycles before it is
    /// reached (0: reached).
    target: EnvState,
    state_delay: u8,
}

impl Default for Envelope {
    fn default() -> Self {
        let mut env = Self {
            level: 0,
            state: EnvState::Release,
            rate_counter: RESET_RATE_COUNTER,
            exp_counter: 0,
            attack_decay: 0,
            sustain_release: 0,
            gate: false,
            frozen: true,
            timing: EnvTiming::default(),
        };
        env.rebuild_timing();
        env
    }
}

impl Envelope {
    /// Cycles between two steps at `rate` (value of A, D or R).
    fn rate_period(rate: u8) -> u16 {
        RATE_PERIODS[rate as usize & 0x0f] - 1
    }

    fn attack_period(&self) -> u16 {
        Self::rate_period(self.attack_decay >> 4)
    }

    fn decay_period(&self) -> u16 {
        Self::rate_period(self.attack_decay & 0x0f)
    }

    fn release_period(&self) -> u16 {
        Self::rate_period(self.sustain_release & 0x0f)
    }

    fn sustain_level(&self) -> u8 {
        (self.sustain_release >> 4) * 0x11
    }

    /// Period of the rate counter in the current state, in cycles.
    pub(crate) fn current_period(&self) -> u16 {
        self.timing.rate_period + 1
    }

    /// Divider of the exponential counter.
    pub(crate) fn exp_divider(&self) -> u8 {
        self.timing.exp_period
    }

    /// Delays of a snapshot that does not hold them: none pending, period
    /// and divider of the current state and level.
    pub(crate) fn rebuild_timing(&mut self) {
        self.timing = EnvTiming {
            env3: self.level,
            rate_period: match self.state {
                EnvState::Attack => self.attack_period(),
                EnvState::DecaySustain => self.decay_period(),
                EnvState::Release => self.release_period(),
            },
            rate_matched: false,
            exp_period: exp_period_below(self.level),
            exp_delay: 0,
            step_delay: 0,
            target: self.state,
            state_delay: 0,
        };
    }

    fn write_attack_decay(&mut self, value: u8) {
        self.attack_decay = value;
        match self.state {
            EnvState::Attack => self.timing.rate_period = self.attack_period(),
            EnvState::DecaySustain => self.timing.rate_period = self.decay_period(),
            EnvState::Release => {}
        }
    }

    fn write_sustain_release(&mut self, value: u8) {
        self.sustain_release = value;
        if self.state == EnvState::Release {
            self.timing.rate_period = self.release_period();
        }
    }

    fn set_gate(&mut self, gate: bool) {
        if gate == self.gate {
            return;
        }
        self.gate = gate;
        let t = &mut self.timing;
        if gate {
            // The decay rate is selected during the first cycle of the attack.
            t.target = EnvState::Attack;
            self.state = EnvState::DecaySustain;
            t.rate_period = Self::rate_period(self.attack_decay & 0x0f);
            t.state_delay = 2;
            if t.rate_matched || t.exp_delay == 2 {
                t.step_delay = if t.exp_period == 1 || t.exp_delay == 2 {
                    2
                } else {
                    4
                };
            } else if t.exp_delay == 1 {
                t.state_delay = 3;
            }
        } else {
            t.target = EnvState::Release;
            t.state_delay = if t.step_delay > 0 { 3 } else { 2 };
        }
    }

    /// One cycle of the state change started by GATE.
    fn advance_state(&mut self) {
        self.timing.state_delay -= 1;
        let delay = self.timing.state_delay;
        match self.timing.target {
            EnvState::Attack if delay == 1 => self.timing.rate_period = self.decay_period(),
            EnvState::Attack if delay == 0 => {
                self.state = EnvState::Attack;
                self.timing.rate_period = self.attack_period();
                self.frozen = false;
            }
            EnvState::Release
                if (self.state == EnvState::Attack && delay == 0)
                    || (self.state == EnvState::DecaySustain && delay == 1) =>
            {
                self.state = EnvState::Release;
                self.timing.rate_period = self.release_period();
            }
            _ => {}
        }
    }

    /// The level moves one step.
    fn step(&mut self) {
        match self.state {
            EnvState::Attack => {
                self.level = self.level.wrapping_add(1);
                if self.level == 0xff {
                    self.state = EnvState::DecaySustain;
                    self.timing.rate_period = self.decay_period();
                }
            }
            // Down from 0, the level wraps to $FF (attack then release at once).
            EnvState::DecaySustain | EnvState::Release => self.level = self.level.wrapping_sub(1),
        }
        if let Some(period) = exp_period_on(self.level) {
            self.timing.exp_period = period;
        }
        if self.level == 0 {
            self.frozen = true;
        }
    }

    #[inline]
    fn clock(&mut self) {
        let t = &mut self.timing;
        t.env3 = self.level;
        if t.state_delay | t.step_delay | t.exp_delay != 0 {
            self.clock_pending();
            return;
        }
        // No delay running (most cycles).
        if t.rate_matched {
            self.restart_rate();
        }
        self.count_rate();
    }

    /// The cycle after a rate match: the rate counter restarts from 0 and
    /// the level or the exponential counter moves on.
    #[inline]
    fn restart_rate(&mut self) {
        self.rate_counter = 0;
        self.timing.rate_matched = false;
        if self.state == EnvState::Attack {
            self.exp_counter = 0;
            self.timing.step_delay = 2;
        } else if !self.frozen {
            self.exp_counter = self.exp_counter.wrapping_add(1);
            if self.exp_counter == self.timing.exp_period {
                self.timing.exp_delay = if self.timing.exp_period == 1 { 1 } else { 2 };
            }
        }
    }

    /// Rate counter, compared for equality: a period set below the counter
    /// makes it run up to $7FFF and wrap to 1 first (the ADSR "bug", which
    /// delays a note).
    #[inline]
    fn count_rate(&mut self) {
        if self.rate_counter == self.timing.rate_period {
            self.timing.rate_matched = true;
        } else {
            self.rate_counter += 1;
            if self.rate_counter == 0x8000 {
                self.rate_counter = 1;
            }
        }
    }

    /// A cycle with a delay running.
    #[inline(never)]
    fn clock_pending(&mut self) {
        if self.timing.state_delay > 0 {
            self.advance_state();
        }
        if self.timing.step_delay > 0 {
            self.timing.step_delay -= 1;
            if self.timing.step_delay == 0 && !self.frozen {
                self.step();
            }
        }
        let exp_cleared = self.timing.exp_delay > 0 && {
            self.timing.exp_delay -= 1;
            self.timing.exp_delay == 0
        };
        if exp_cleared {
            self.exp_counter = 0;
            if self.state == EnvState::Release
                || (self.state == EnvState::DecaySustain && self.level != self.sustain_level())
            {
                self.timing.step_delay = 1;
            }
        } else if self.timing.rate_matched {
            self.restart_rate();
        }
        self.count_rate();
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Voice {
    pub(crate) acc: u32,
    pub(crate) freq: u16,
    pub(crate) pulse_width: u16,
    pub(crate) ctrl: u8,
    pub(crate) noise: u32,
    /// Bit 23 of the accumulator has just gone to 1 (sync).
    pub(crate) msb_rose: bool,
    /// Cycles before the noise shift (bit 19 gone to 1).
    pub(crate) noise_pending: u8,
    pub(crate) env: Envelope,
    /// The noise shifts at the end of this cycle (set and used inside one
    /// `Sid::clock`).
    #[serde(skip)]
    shift_due: bool,
    /// Cycles since TEST was set (saved apart, see snapshot.rs).
    #[serde(skip)]
    pub(crate) test_cycles: u32,
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            acc: 0,
            freq: 0,
            pulse_width: 0,
            ctrl: 0,
            noise: NOISE_SEED,
            msb_rose: false,
            noise_pending: 0,
            shift_due: false,
            test_cycles: 0,
            env: Envelope::default(),
        }
    }
}

impl Voice {
    fn clock_oscillator(&mut self) {
        if self.ctrl & CTRL_TEST != 0 {
            // The TEST bit holds the accumulator at 0; after a long time the
            // noise register fills with 1s.
            self.acc = 0;
            self.msb_rose = false;
            self.test_cycles = self.test_cycles.saturating_add(1);
            return;
        }
        let before = self.acc;
        self.acc = (self.acc + self.freq as u32) & 0xff_ffff;
        self.msb_rose = before & 0x80_0000 == 0 && self.acc & 0x80_0000 != 0;
        // The noise advances when bit 19 goes to 1.
        if self.noise_pending > 0 {
            self.noise_pending -= 1;
            self.shift_due = self.noise_pending == 0;
        }
        if before & 0x08_0000 == 0 && self.acc & 0x08_0000 != 0 {
            self.noise_pending = NOISE_DELAY;
        }
    }

    /// Clears the noise register bits whose output bit is 0.
    fn write_back_noise(&mut self, out: u16) {
        for (k, tap) in NOISE_TAPS.iter().enumerate() {
            if out & (0x800 >> k) == 0 {
                self.noise &= !(1 << tap);
            }
        }
    }

    fn shift_noise(&mut self) {
        let bit = ((self.noise >> 22) ^ (self.noise >> 17)) & 1;
        self.noise = ((self.noise << 1) | bit) & 0x7f_ffff;
    }

    fn write_control(&mut self, value: u8) {
        // The falling edge of the TEST bit shifts the noise register once.
        if self.ctrl & CTRL_TEST != 0 && value & CTRL_TEST == 0 {
            // TEST still holds the feedback input at 1 for this shift.
            let bit = !(self.noise >> 17) & 1;
            self.noise = ((self.noise << 1) | bit) & 0x7f_ffff;
        }
        if self.ctrl & CTRL_TEST == 0 && value & CTRL_TEST != 0 {
            self.noise_pending = 0;
            self.test_cycles = 0;
        }
        self.ctrl = value;
        self.env.set_gate(value & CTRL_GATE != 0);
    }

    /// 12-bit waveform output; `ring_msb`: bit 23 of the source voice (ring
    /// modulation of the triangle).
    fn waveform(&self, ring_msb: bool, model: SidModel) -> u16 {
        let sel = self.ctrl & 0xf0;
        if sel == 0 {
            return 0;
        }
        // Two or three of triangle, sawtooth and pulse: what the chip gives,
        // measured in VICE (decision 0010).
        if let Some(table) = combined_table(sel & 0x70, model) {
            let pulse_low = sel & CTRL_PULSE != 0
                && self.ctrl & CTRL_TEST == 0
                && ((self.acc >> 12) as u16) < self.pulse_width;
            let mut index = (self.acc >> 12) as usize;
            // Ring modulation inverts the top bit seen by the triangle part
            // when the source's bit 23 is 0, as for the triangle alone.
            if RING_TABLES & (1 << (sel >> 4 & 7)) != 0 && self.ctrl & CTRL_RING != 0 && !ring_msb {
                index ^= 0x800;
            }
            let mut out = if pulse_low {
                0
            } else {
                (table[index] as u16) << 4
            };
            if sel & CTRL_NOISE != 0 {
                out &= self.noise_output();
            }
            return out;
        }
        let mut out = 0xfff;
        if sel & CTRL_TRI != 0 {
            let mut msb = self.acc & 0x80_0000 != 0;
            if self.ctrl & CTRL_RING != 0 {
                // Polarity taken from VICE traces: source at 0 -> inverted
                // triangle.
                msb ^= !ring_msb;
            }
            let v = if msb { !self.acc } else { self.acc };
            out &= ((v >> 11) & 0xfff) as u16;
        }
        if sel & CTRL_SAW != 0 {
            out &= (self.acc >> 12) as u16;
        }
        if sel & CTRL_PULSE != 0 {
            let high = self.ctrl & CTRL_TEST != 0 || (self.acc >> 12) as u16 >= self.pulse_width;
            if !high {
                out = 0;
            }
        }
        if sel & CTRL_NOISE != 0 {
            out &= self.noise_output();
        }
        out
    }

    /// The 8 bits of the noise register that reach the output (bits 11-4).
    fn noise_output(&self) -> u16 {
        NOISE_TAPS.iter().enumerate().fold(0, |out, (k, tap)| {
            out | (((self.noise >> tap) & 1) << (11 - k)) as u16
        })
    }
}

/// 6581 cutoff frequencies (Hz) at cutoff 0, 128, ..., 1920 and 2047,
/// measured in VICE (decision 0010).
const FC_6581: [f32; 17] = [
    290.0, 420.0, 600.0, 1_330.0, 2_220.0, 3_710.0, 5_360.0, 7_730.0, 8_790.0, 11_360.0, 12_680.0,
    14_680.0, 15_800.0, 17_000.0, 18_000.0, 19_000.0, 20_000.0,
];

/// 6581: the filter output saturates (tanh, at this level in the units of
/// the voice outputs) and comes out quieter than the voices heard directly
/// (decision 0010, `vice_audio` on `sid_saturation.asm`).
const SATURATION_6581: f32 = 12_000.0;
const FILTER_GAIN_6581: f32 = 0.714;

/// Combined waveforms, read on OSC3 in VICE for each of the 4096 positions
/// of the top 12 bits of the accumulator, the pulse high
/// (`tests/fixtures/asm/sid/sid_waves.asm`, decision 0010): triangle+sawtooth,
/// pulse+triangle, pulse+sawtooth, pulse+triangle+sawtooth, 4096 bytes each.
/// OSC3 shows the top 8 bits of the 12-bit output: the low 4 bits are 0.
static WAVES_6581: &[u8; 4 * 4096] = include_bytes!("sid_waves/6581.bin");
static WAVES_8580: &[u8; 4 * 4096] = include_bytes!("sid_waves/8580.bin");

/// Combinations whose table is indexed through the ring modulation (bit
/// `sel >> 4`).
const RING_TABLES: u8 = 1 << 5;

/// Table of a combination of triangle ($10), sawtooth ($20) and pulse ($40)
/// that has more than one of them.
fn combined_table(sel: u8, model: SidModel) -> Option<&'static [u8]> {
    let block = match sel {
        0x30 => 0,
        0x50 => 1,
        0x60 => 2,
        0x70 => 3,
        _ => return None,
    };
    let all = match model {
        SidModel::Mos6581 => WAVES_6581,
        SidModel::Mos8580 => WAVES_8580,
    };
    Some(&all[block * 4096..(block + 1) * 4096])
}

/// State-variable filter (two integrators), computed on every cycle.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Filter {
    low: f32,
    band: f32,
    /// Coefficient 2·sin(π·fc/clock) and damping 1/Q.
    w0: f32,
    damping: f32,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Sid {
    pub(crate) model: SidModel,
    pub(crate) voices: [Voice; 3],
    /// Cutoff (11 bits), resonance and routing, mode and volume.
    pub(crate) cutoff: u16,
    pub(crate) res_filt: u8,
    pub(crate) mode_vol: u8,
    pub(crate) filter: Filter,
    /// Last value written (read back from the write-only registers).
    pub(crate) last_write: u8,
    /// Clock of the machine in Hz (it follows the video standard; kept
    /// across snapshot loads like the sampling).
    #[serde(skip, default = "pal_clock")]
    pub(crate) clock_hz: u32,
    // Sampling: a host setting, not in snapshots.
    #[serde(skip)]
    pub(crate) sample_rate: u32,
    /// The analog part (filter, samples) is not computed, in warp: the C64
    /// reads nothing of it.
    #[serde(skip)]
    pub analog_paused: bool,
    #[serde(skip)]
    pub(crate) cycles_per_sample: f64,
    #[serde(skip)]
    pub(crate) sample_phase: f64,
    #[serde(skip)]
    pub(crate) sum: f32,
    #[serde(skip)]
    pub(crate) count: u32,
    #[serde(skip)]
    pub(crate) samples: Vec<f32>,
    /// Voices left out of the samples (music editor), a host setting.
    #[serde(skip)]
    pub(crate) muted: [bool; 3],
    /// Oscilloscope (for display): output of each voice every `SCOPE_STEP`
    /// cycles, in a ring buffer. Empty if disabled.
    #[serde(skip)]
    pub(crate) scope: [Vec<i16>; 3],
    #[serde(skip)]
    pub(crate) scope_pos: usize,
    #[serde(skip)]
    pub(crate) scope_tick: u32,
    /// Accumulators of voices 2 and 3 one cycle before: the 8580 shows the
    /// waveforms one cycle late on OSC3, the noise on time (measured in
    /// VICE). Saved apart, see snapshot.rs.
    #[serde(skip)]
    pub(crate) late_acc: [u32; 2],
}

/// Cycles between two oscilloscope points.
pub const SCOPE_STEP: u32 = 16;
/// Points kept per voice (2048 × 16 cycles ≈ 33 ms).
pub const SCOPE_LEN: usize = 2048;

/// Envelope: current phase, for display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvPhase {
    Attack,
    DecaySustain,
    Release,
}

/// State of a voice, for display and debugging.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceView {
    pub freq: u16,
    pub pulse_width: u16,
    /// Control register (waveforms, TEST, ring, sync, GATE).
    pub control: u8,
    pub attack_decay: u8,
    pub sustain_release: u8,
    pub envelope: u8,
    pub phase: EnvPhase,
    /// Waveform output (12 bits).
    pub waveform: u16,
}

/// Filter and volume registers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilterView {
    /// 11-bit cutoff.
    pub cutoff: u16,
    /// Resonance (bits 4-7) and filtered voices (bits 0-2, bit 3: external input).
    pub res_filt: u8,
    /// Mode (bits 4-6), 3OFF (bit 7), volume (bits 0-3).
    pub mode_vol: u8,
}

fn pal_clock() -> u32 {
    crate::Timing::PAL.clock_hz
}

impl Default for Sid {
    fn default() -> Self {
        Self::new(SidModel::default())
    }
}

/// Maximum samples kept if nobody takes them (one second).
const MAX_PENDING_SAMPLES: usize = 96_000;

impl Sid {
    pub fn new(model: SidModel) -> Self {
        let mut sid = Self {
            model,
            voices: Default::default(),
            cutoff: 0,
            res_filt: 0,
            mode_vol: 0,
            filter: Filter::default(),
            last_write: 0,
            clock_hz: pal_clock(),
            sample_rate: 0,
            analog_paused: false,
            cycles_per_sample: 0.0,
            sample_phase: 0.0,
            sum: 0.0,
            count: 0,
            samples: Vec::new(),
            muted: [false; 3],
            scope: Default::default(),
            scope_pos: 0,
            late_acc: [0; 2],
            scope_tick: 0,
        };
        sid.update_filter();
        sid
    }

    pub fn model(&self) -> SidModel {
        self.model
    }

    pub fn set_model(&mut self, model: SidModel) {
        self.model = model;
        self.update_filter();
    }

    /// Clock of the machine, in Hz.
    pub fn clock_hz(&self) -> u32 {
        self.clock_hz
    }

    /// Sets the clock of the machine (video standard).
    pub fn set_clock_hz(&mut self, hz: u32) {
        self.clock_hz = hz;
        self.update_filter();
        self.set_sample_rate(self.sample_rate);
    }

    /// Reset: registers at zero, voices silent (the sample rate, the model
    /// and the clock are kept).
    pub fn reset(&mut self) {
        let (model, rate, scope) = (self.model, self.sample_rate, self.scope_enabled());
        let (muted, clock) = (self.muted, self.clock_hz);
        *self = Self::new(model);
        self.muted = muted;
        self.clock_hz = clock;
        self.update_filter();
        self.set_sample_rate(rate);
        self.set_scope(scope);
    }

    /// Takes the state of a snapshot, keeping the current sampling and
    /// oscilloscope.
    pub(crate) fn restore_from(&mut self, saved: Sid) {
        let (rate, scope, muted) = (self.sample_rate, self.scope_enabled(), self.muted);
        let clock = self.clock_hz;
        *self = saved;
        self.muted = muted;
        self.clock_hz = clock;
        self.set_sample_rate(rate);
        self.set_scope(scope);
    }

    /// State the snapshots save apart (see snapshot.rs): cycles since TEST
    /// was set on each voice, accumulators of voices 2 and 3 one cycle
    /// before.
    pub(crate) fn hidden_state(&self) -> ([u32; 3], [u32; 2]) {
        (self.voices.each_ref().map(|v| v.test_cycles), self.late_acc)
    }

    /// Sets what [`Sid::hidden_state`] gives.
    pub(crate) fn set_hidden_state(&mut self, (test, late): ([u32; 3], [u32; 2])) {
        for (v, t) in self.voices.iter_mut().zip(test) {
            v.test_cycles = t;
        }
        self.late_acc = late;
    }

    /// Delays inside the envelope generators (saved apart, see snapshot.rs).
    pub(crate) fn envelope_timing(&self) -> [EnvTiming; 3] {
        self.voices.each_ref().map(|v| v.env.timing)
    }

    /// Sets the delays of the envelope generators.
    pub(crate) fn set_envelope_timing(&mut self, timing: [EnvTiming; 3]) {
        for (v, t) in self.voices.iter_mut().zip(timing) {
            v.env.timing = t;
        }
    }

    /// Produces samples at `rate` Hz (0: none, the analog part is not
    /// computed).
    pub fn set_sample_rate(&mut self, rate: u32) {
        self.sample_rate = rate;
        self.cycles_per_sample = if rate == 0 {
            0.0
        } else {
            self.clock_hz as f64 / rate as f64
        };
        self.sample_phase = 0.0;
        self.sum = 0.0;
        self.count = 0;
        self.samples.clear();
    }

    /// Leaves voices out of the samples; the chip itself does not change.
    pub fn set_muted_voices(&mut self, muted: [bool; 3]) {
        self.muted = muted;
    }

    /// Samples produced since the last call (from -1 to 1).
    pub fn take_samples(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.samples)
    }

    /// Register (address modulo 32).
    pub fn peek(&self, addr: u16) -> u8 {
        match addr & 0x1f {
            // Potentiometers: nothing connected.
            0x19 | 0x1a => 0xff,
            0x1b => (self.osc3() >> 4) as u8,
            0x1c => self.voices[2].env.timing.env3,
            _ => self.last_write,
        }
    }

    pub fn write(&mut self, addr: u16, value: u8) {
        self.last_write = value;
        let reg = (addr & 0x1f) as usize;
        if reg < 21 {
            let v = &mut self.voices[reg / 7];
            match reg % 7 {
                0 => v.freq = (v.freq & 0xff00) | value as u16,
                1 => v.freq = (v.freq & 0x00ff) | (value as u16) << 8,
                2 => v.pulse_width = (v.pulse_width & 0x0f00) | value as u16,
                3 => v.pulse_width = (v.pulse_width & 0x00ff) | ((value as u16 & 0x0f) << 8),
                4 => v.write_control(value),
                5 => v.env.write_attack_decay(value),
                _ => v.env.write_sustain_release(value),
            }
            return;
        }
        match reg {
            0x15 => self.cutoff = (self.cutoff & 0x7f8) | (value as u16 & 0x07),
            0x16 => self.cutoff = (self.cutoff & 0x007) | (value as u16) << 3,
            0x17 => self.res_filt = value,
            0x18 => self.mode_vol = value,
            _ => return,
        }
        self.update_filter();
    }

    /// Cutoff frequency (Hz) and damping depending on the model, fitted to
    /// VICE's sound (decision 0010, `vice_audio` on `sid_filter.asm`).
    fn update_filter(&mut self) {
        let c = self.cutoff as f32;
        let res = (self.res_filt >> 4) as f32;
        let (fc, q) = match self.model {
            // 8580: linear, about 9 Hz a step, up to 18.5 kHz; the resonance
            // doubles Q every 7.5 steps.
            SidModel::Mos8580 => (30.0 + 9.0 * c, 0.72 * (res / 7.5).exp2()),
            // 6581: an S-curve, measured every 128 steps (interpolated on a
            // log scale); Q lower at the bottom, the resonance steeper at
            // the top of its range.
            SidModel::Mos6581 => {
                let i = ((c / 128.0) as usize).min(FC_6581.len() - 2);
                let t = (c / 128.0 - i as f32).min(1.0);
                let fc = (FC_6581[i].ln() * (1.0 - t) + FC_6581[i + 1].ln() * t).exp();
                let low = c.min(1024.0) / 1024.0;
                let q0 = 0.4 + 0.32 * low;
                (fc, q0 / (1.0 - (0.036 + 0.012 * low) * res))
            }
        };
        let clock = self.clock_hz as f32;
        self.filter.w0 = 2.0 * (std::f32::consts::PI * fc.min(clock / 8.0) / clock).sin();
        self.filter.damping = 1.0 / q;
    }

    /// Waveform output of voice 3 as OSC3 shows it.
    fn osc3(&self) -> u16 {
        match self.model {
            SidModel::Mos6581 => {
                self.voices[2].waveform(self.voices[1].acc & 0x80_0000 != 0, self.model)
            }
            SidModel::Mos8580 => {
                let mut v = self.voices[2].clone();
                v.acc = self.late_acc[1];
                v.waveform(self.late_acc[0] & 0x80_0000 != 0, self.model)
            }
        }
    }

    /// One clock cycle.
    pub fn clock(&mut self) {
        let (start, step) = match self.model {
            SidModel::Mos6581 => FILL_6581,
            SidModel::Mos8580 => FILL_8580,
        };
        for v in &mut self.voices {
            if v.ctrl & CTRL_TEST != 0
                && v.test_cycles >= start
                && (v.test_cycles - start) % step == 0
            {
                v.noise = (v.noise | v.noise << 1 | 3) & 0x7f_ffff;
            }
        }
        self.late_acc = [self.voices[1].acc, self.voices[2].acc];
        // Noise combined with other waveforms: the output pulls down the
        // register bits it comes from (measured in VICE).
        for i in 0..3 {
            let v = &self.voices[i];
            if v.ctrl & CTRL_NOISE != 0 && v.ctrl & 0x70 != 0 {
                let ring_msb = self.voices[(i + 2) % 3].acc & 0x80_0000 != 0;
                let out = v.waveform(ring_msb, self.model);
                self.voices[i].write_back_noise(out);
            }
        }
        for v in &mut self.voices {
            v.clock_oscillator();
        }
        // 6581: a combined waveform with the sawtooth pulls bit 23 of the
        // accumulator down while its output's top bit is 0 (measured in VICE;
        // not on the 8580).
        for i in 0..3 {
            let v = &self.voices[i];
            if self.model == SidModel::Mos6581
                && v.acc & 0x80_0000 != 0
                && v.ctrl & CTRL_SAW != 0
                && v.ctrl & 0xd0 != 0
            {
                let ring_msb = self.voices[(i + 2) % 3].acc & 0x80_0000 != 0;
                if v.waveform(ring_msb, self.model) & 0x800 == 0 {
                    self.voices[i].acc &= 0x7f_ffff;
                    self.voices[i].msb_rose = false;
                }
            }
        }
        // Sync: voice 1 <- 3, 2 <- 1, 3 <- 2.
        for i in 0..3 {
            let src = (i + 2) % 3;
            if self.voices[i].ctrl & CTRL_SYNC != 0 && self.voices[src].msb_rose {
                self.voices[i].acc = 0;
            }
        }
        // The noise shifts after sync, when bit 19 rose.
        for v in &mut self.voices {
            if v.shift_due {
                v.shift_due = false;
                v.shift_noise();
            }
        }
        for v in &mut self.voices {
            v.env.clock();
        }
        if self.sample_rate != 0 && !self.analog_paused {
            self.clock_analog();
        }
        if !self.scope[0].is_empty() {
            self.scope_tick += 1;
            if self.scope_tick == SCOPE_STEP {
                self.scope_tick = 0;
                for i in 0..3 {
                    let out = self.voice_output(i);
                    self.scope[i][self.scope_pos] = out;
                }
                self.scope_pos = (self.scope_pos + 1) % SCOPE_LEN;
            }
        }
    }

    /// Output of a voice: centered waveform × envelope (-2048 to 2047).
    fn voice_output(&self, i: usize) -> i16 {
        let ring = self.voices[(i + 2) % 3].acc & 0x80_0000 != 0;
        let v = &self.voices[i];
        ((v.waveform(ring, self.model) as i32 - 0x800) * v.env.level as i32 / 255) as i16
    }

    /// Turns the oscilloscope on or off (cost: one point per voice every
    /// `SCOPE_STEP` cycles).
    pub fn set_scope(&mut self, enabled: bool) {
        self.scope = if enabled {
            std::array::from_fn(|_| vec![0; SCOPE_LEN])
        } else {
            Default::default()
        };
        self.scope_pos = 0;
        self.scope_tick = 0;
    }

    pub fn scope_enabled(&self) -> bool {
        !self.scope[0].is_empty()
    }

    /// Latest oscilloscope points of a voice, from oldest to newest (empty if
    /// disabled).
    pub fn scope(&self, voice: usize) -> Vec<i16> {
        let buf = &self.scope[voice];
        let mut out = Vec::with_capacity(buf.len());
        out.extend_from_slice(&buf[self.scope_pos.min(buf.len())..]);
        out.extend_from_slice(&buf[..self.scope_pos.min(buf.len())]);
        out
    }

    /// State of a voice (0 to 2).
    pub fn voice_view(&self, voice: usize) -> VoiceView {
        let ring = self.voices[(voice + 2) % 3].acc & 0x80_0000 != 0;
        let v = &self.voices[voice];
        VoiceView {
            freq: v.freq,
            pulse_width: v.pulse_width,
            control: v.ctrl,
            attack_decay: v.env.attack_decay,
            sustain_release: v.env.sustain_release,
            envelope: v.env.level,
            phase: match v.env.state {
                EnvState::Attack => EnvPhase::Attack,
                EnvState::DecaySustain => EnvPhase::DecaySustain,
                EnvState::Release => EnvPhase::Release,
            },
            waveform: v.waveform(ring, self.model),
        }
    }

    pub fn filter_view(&self) -> FilterView {
        FilterView {
            cutoff: self.cutoff,
            res_filt: self.res_filt,
            mode_vol: self.mode_vol,
        }
    }

    fn clock_analog(&mut self) {
        // Output of each voice: centered waveform × envelope. The 6581 has a DC
        // offset in its converters (waveform zero below the midpoint).
        let wave_zero = match self.model {
            SidModel::Mos6581 => 0x380 as f32,
            SidModel::Mos8580 => 0x800 as f32,
        };
        let mut direct = 0.0;
        let mut filtered = 0.0;
        for i in 0..3 {
            if self.muted[i] {
                continue;
            }
            let src = (i + 2) % 3;
            let ring = self.voices[src].acc & 0x80_0000 != 0;
            let v = &self.voices[i];
            let out =
                (v.waveform(ring, self.model) as f32 - wave_zero) * v.env.level as f32 / 255.0;
            if self.res_filt & (1 << i) != 0 {
                filtered += out;
            } else if i != 2 || self.mode_vol & 0x80 == 0 {
                // Voice 3 muted by 3OFF, unless it goes through the filter.
                direct += out;
            }
        }
        let f = &mut self.filter;
        let high = filtered - f.low - f.damping * f.band;
        f.band += f.w0 * high;
        f.low += f.w0 * f.band;
        // The low-pass and high-pass outputs come out inverted (measured in
        // VICE), the band-pass not.
        let mut fout = 0.0;
        if self.mode_vol & 0x10 != 0 {
            fout -= f.low;
        }
        if self.mode_vol & 0x20 != 0 {
            fout += f.band;
        }
        if self.mode_vol & 0x40 != 0 {
            fout -= high;
        }
        // No output of the filter chosen: nothing to saturate.
        if self.model == SidModel::Mos6581 && fout != 0.0 {
            fout = FILTER_GAIN_6581 * SATURATION_6581 * (fout / SATURATION_6581).tanh();
        }
        let out = direct + fout;
        // DC offset of the mixer, multiplied by the volume: this is what makes
        // volume writes ("digis") audible on the 6581.
        let mixer_dc = match self.model {
            SidModel::Mos6581 => 1500.0,
            SidModel::Mos8580 => 60.0,
        };
        let volume = (self.mode_vol & 0x0f) as f32 / 15.0;
        // Same loudness as VICE: a voice alone with the 6581 at -17 dBFS,
        // the 8580 at -20 dBFS (it has no DC offset).
        let scale = match self.model {
            SidModel::Mos6581 => 14_300.0,
            SidModel::Mos8580 => 20_700.0,
        };
        let sample = (out + mixer_dc) * volume / scale;
        self.sum += sample;
        self.count += 1;
        self.sample_phase += 1.0;
        if self.sample_phase >= self.cycles_per_sample {
            self.sample_phase -= self.cycles_per_sample;
            let s = (self.sum / self.count as f32).clamp(-1.0, 1.0);
            self.sum = 0.0;
            self.count = 0;
            if self.samples.len() >= MAX_PENDING_SAMPLES {
                self.samples.drain(..MAX_PENDING_SAMPLES / 2);
            }
            self.samples.push(s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock_n(sid: &mut Sid, n: u32) {
        for _ in 0..n {
            sid.clock();
        }
    }

    #[test]
    fn sawtooth_on_osc3() {
        let mut sid = Sid::default();
        sid.write(0xd40e, 0x00);
        sid.write(0xd40f, 0x10); // frequency $1000
        sid.write(0xd412, CTRL_SAW);
        clock_n(&mut sid, 256);
        // 256 × $1000 = $100000: bits 23-12 = $100, OSC3 = high 8 bits.
        assert_eq!(sid.peek(0xd41b), 0x10);
    }

    #[test]
    fn test_bit_resets_the_oscillator() {
        let mut sid = Sid::default();
        sid.write(0xd40f, 0x40);
        sid.write(0xd412, CTRL_SAW);
        clock_n(&mut sid, 100);
        assert_ne!(sid.peek(0xd41b), 0);
        sid.write(0xd412, CTRL_SAW | CTRL_TEST);
        sid.clock();
        assert_eq!(sid.peek(0xd41b), 0);
    }

    #[test]
    fn pulse_width_compares_the_accumulator() {
        let mut sid = Sid::default();
        sid.write(0xd410, 0x00);
        sid.write(0xd411, 0x08); // width $800: 50 %
        sid.write(0xd40f, 0x10);
        sid.write(0xd412, CTRL_PULSE);
        let mut high = 0;
        for _ in 0..4096 {
            sid.clock();
            high += (sid.peek(0xd41b) == 0xff) as u32;
        }
        assert_eq!(high, 2048);
    }

    #[test]
    fn noise_changes_when_bit_19_rises() {
        let mut sid = Sid::default();
        sid.write(0xd40f, 0x08); // $0800 per cycle: bit 19 every 256
        sid.write(0xd412, CTRL_NOISE);
        let first = sid.peek(0xd41b);
        clock_n(&mut sid, 255);
        assert_eq!(sid.peek(0xd41b), first);
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..64 {
            clock_n(&mut sid, 512);
            seen.insert(sid.peek(0xd41b));
        }
        assert!(seen.len() > 20, "{seen:?}");
    }

    #[test]
    fn attack_then_decay_to_sustain_then_release() {
        let mut sid = Sid::default();
        sid.write(0xd413, 0x00); // A=0 (9 cycles/step), D=0
        sid.write(0xd414, 0x80); // S=8 ($88), R=0
        sid.write(0xd412, CTRL_GATE);
        // Attack: 255 steps of 9 cycles, plus the delays of the chip.
        clock_n(&mut sid, 9 * 255 + 3);
        assert_eq!(sid.peek(0xd41c), 0xff);
        clock_n(&mut sid, 40_000);
        assert_eq!(sid.peek(0xd41c), 0x88, "sustain level");
        sid.write(0xd412, 0);
        clock_n(&mut sid, 200_000);
        assert_eq!(sid.peek(0xd41c), 0, "full release");
    }

    #[test]
    fn adsr_bug_delays_a_faster_rate() {
        // Counter heading for a long period, then a short period selected after
        // it has passed it: it wraps around through $7FFF.
        let mut sid = Sid::default();
        sid.write(0xd413, 0xf0); // A=15 (31251 cycles)
        sid.write(0xd412, CTRL_GATE);
        clock_n(&mut sid, 1000);
        sid.write(0xd413, 0x00); // A=0 (9 cycles)
        clock_n(&mut sid, 32_768 - 1000 - 1);
        assert_eq!(sid.peek(0xd41c), 0, "no step yet");
        clock_n(&mut sid, 20);
        assert_eq!(sid.peek(0xd41c), 1);
    }

    #[test]
    fn rate_period_change_keeps_the_counter_running() {
        // As `sid_env_write`: release at rate 0 (period 9), level 0; the
        // release rate is set to 3 (period 95) on cycle `k`, then GATE starts
        // an attack at rate 2 (period 63) 24 cycles later. The counter is not
        // reset by the write: the first step comes when it next matches the
        // attack period, at a time that depends on its phase. Cycles from GATE
        // to the first step seen in ENV3, checked against VICE (reSID).
        let expected = [42, 41, 40, 39, 38, 37, 36, 35, 43];
        for k in 0..18 {
            let mut sid = Sid::default();
            sid.write(0xd413, 0x24);
            clock_n(&mut sid, k);
            sid.write(0xd414, 0x83);
            clock_n(&mut sid, 24);
            sid.write(0xd412, CTRL_GATE);
            let mut n = 0;
            while sid.peek(0xd41c) == 0 {
                sid.clock();
                n += 1;
            }
            assert_eq!(n, expected[k as usize % 9], "write on cycle {k}");
        }
    }

    #[test]
    fn envelope_steps_land_after_the_rate_match() {
        // Attack: the level moves 2 cycles after the counter restarts. Decay
        // with divider 1: 2 cycles after; with divider 2: 3 cycles after.
        let mut env = Envelope::default();
        env.write_attack_decay(0x00);
        env.timing.target = EnvState::Attack;
        env.state = EnvState::Attack;
        env.frozen = false;
        env.timing.rate_period = Envelope::rate_period(0);
        let restart = |env: &mut Envelope| {
            env.rate_counter = env.timing.rate_period;
            env.clock(); // match
            let mut n = 0;
            let level = env.level;
            while env.level == level {
                env.clock();
                n += 1;
            }
            n - 1
        };
        assert_eq!(restart(&mut env), 2, "attack");
        env.state = EnvState::DecaySustain;
        env.level = 0x80;
        env.timing.exp_period = 1;
        env.exp_counter = 0;
        assert_eq!(restart(&mut env), 2, "decay, divider 1");
        env.timing.exp_period = 2;
        env.exp_counter = 1;
        assert_eq!(restart(&mut env), 3, "decay, divider 2");
        // ENV3 lags one cycle behind the level.
        assert_eq!(env.timing.env3, 0x7f);
        assert_eq!(env.level, 0x7e);
    }

    #[test]
    fn sync_resets_on_source_msb() {
        let mut sid = Sid::default();
        // Voice 2 (source of voice 3) fast, voice 3 slow and synced.
        sid.write(0xd408, 0x80); // voice 2: $8000 per cycle (MSB every 256)
        sid.write(0xd40b, CTRL_SAW);
        sid.write(0xd40f, 0x01); // voice 3: $0100
        sid.write(0xd412, CTRL_SAW | CTRL_SYNC);
        clock_n(&mut sid, 255);
        assert_eq!(sid.peek(0xd41b), 0x00);
        clock_n(&mut sid, 2);
        let after = sid.peek(0xd41b);
        clock_n(&mut sid, 254);
        assert_eq!(after, 0);
    }

    #[test]
    fn samples_follow_the_volume() {
        let mut sid = Sid::new(SidModel::Mos6581);
        sid.set_sample_rate(48_000);
        clock_n(&mut sid, 20_000);
        let quiet = sid.take_samples();
        assert!(quiet.iter().all(|s| s.abs() < 1e-6));
        // Volume at maximum: the 6581 DC offset gives a jump.
        sid.write(0xd418, 0x0f);
        clock_n(&mut sid, 20_000);
        let loud = sid.take_samples();
        assert!(loud.len() > 900 && loud.len() < 1000, "{}", loud.len());
        assert!(loud.last().unwrap() > &0.1);
        // 8580: much smaller jump.
        let mut sid = Sid::new(SidModel::Mos8580);
        sid.set_sample_rate(48_000);
        sid.write(0xd418, 0x0f);
        clock_n(&mut sid, 20_000);
        assert!(sid.take_samples().last().unwrap().abs() < 0.02);
    }

    #[test]
    fn lowpass_filter_attenuates_high_frequencies() {
        let rms = |model, cutoff: u8| {
            let mut sid = Sid::new(model);
            sid.set_sample_rate(48_000);
            sid.write(0xd400, 0x00);
            sid.write(0xd401, 0x80); // ~1.9 kHz... as a sawtooth
            sid.write(0xd405, 0x00);
            sid.write(0xd406, 0xf0);
            sid.write(0xd404, CTRL_SAW | CTRL_GATE);
            sid.write(0xd416, cutoff);
            sid.write(0xd417, 0x01); // voice 1 filtered
            sid.write(0xd418, 0x1f); // low-pass, volume 15
            clock_n(&mut sid, 100_000);
            let s = sid.take_samples();
            let tail = &s[s.len() / 2..];
            let mean = tail.iter().sum::<f32>() / tail.len() as f32;
            (tail.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / tail.len() as f32).sqrt()
        };
        for model in [SidModel::Mos6581, SidModel::Mos8580] {
            let open = rms(model, 0xff);
            let closed = rms(model, 0x00);
            assert!(closed < open / 4.0, "{model:?}: {closed} / {open}");
        }
    }

    #[test]
    fn ring_with_source_low_inverts_the_triangle() {
        let mut sid = Sid::default();
        sid.write(0xd40f, 0x10);
        sid.write(0xd412, CTRL_TRI);
        clock_n(&mut sid, 64);
        let plain = sid.peek(0xd41b);
        sid.write(0xd412, CTRL_TRI | CTRL_RING); // voice 2 stopped: bit 23 at 0
        assert_eq!(sid.peek(0xd41b), 0xff - plain);
    }

    #[test]
    fn releasing_test_shifts_the_noise() {
        let mut sid = Sid::default();
        sid.write(0xd412, CTRL_NOISE | CTRL_TEST);
        let before = sid.voices[2].noise;
        sid.write(0xd412, CTRL_NOISE);
        // TEST holds the feedback at 1: the bit that enters is NOT bit 17.
        let bit = !(before >> 17) & 1;
        assert_eq!(sid.voices[2].noise, ((before << 1) | bit) & 0x7f_ffff);
    }

    #[test]
    fn test_held_fills_the_noise_register() {
        let mut sid = Sid::default();
        sid.voices[2].noise = 0;
        sid.write(0xd412, CTRL_NOISE | CTRL_TEST);
        clock_n(&mut sid, FILL_6581.0 - 10);
        assert_eq!(sid.voices[2].noise, 0);
        clock_n(&mut sid, 20);
        assert_eq!(sid.voices[2].noise, 3);
        clock_n(&mut sid, FILL_6581.1);
        assert_eq!(sid.voices[2].noise, 7);
        clock_n(&mut sid, 30 * FILL_6581.1);
        assert_eq!(sid.voices[2].noise, 0x7f_ffff);
    }

    #[test]
    fn noise_with_a_low_pulse_clears_its_taps() {
        let mut sid = Sid::default();
        sid.write(0xd410, 0xff);
        sid.write(0xd411, 0x0f); // pulse width $fff: the pulse is low
        sid.write(0xd412, CTRL_NOISE | CTRL_PULSE);
        sid.clock();
        sid.clock();
        let taps = NOISE_TAPS.iter().fold(0, |m, t| m | 1 << t);
        assert_eq!(sid.voices[2].noise & taps, 0);
    }

    /// Cutoff frequency the filter is set to (Hz).
    fn cutoff_hz(sid: &Sid) -> f32 {
        let clock = sid.clock_hz as f32;
        (sid.filter.w0 / 2.0).asin() * clock / std::f32::consts::PI
    }

    #[test]
    fn filter_curves_fitted_to_vice() {
        let mut sid = Sid::new(SidModel::Mos8580);
        sid.write(0xd415, 7);
        sid.write(0xd416, 0xff);
        assert!(
            (cutoff_hz(&sid) - 18_453.0).abs() < 20.0,
            "{}",
            cutoff_hz(&sid)
        );
        sid.write(0xd417, 0xf0);
        assert!((1.0 / sid.filter.damping - 2.88).abs() < 0.01);
        let mut sid = Sid::new(SidModel::Mos6581);
        sid.write(0xd416, 0x40); // cutoff 512: a measured point
        assert!(
            (cutoff_hz(&sid) - 2_220.0).abs() < 5.0,
            "{}",
            cutoff_hz(&sid)
        );
        sid.write(0xd416, 0x48); // 576: between 2220 and 3710 Hz
        assert!((2_220.0..3_710.0).contains(&cutoff_hz(&sid)));
    }

    #[test]
    fn low_pass_comes_out_inverted() {
        let mut sid = Sid::new(SidModel::Mos8580);
        sid.set_sample_rate(44_100);
        sid.write(0xd405, 0x00);
        sid.write(0xd406, 0xf0);
        sid.write(0xd404, 0x41); // pulse width 0: held high
        sid.write(0xd418, 0x0f);
        clock_n(&mut sid, 20_000);
        let direct = *sid.take_samples().last().unwrap();
        sid.write(0xd417, 0x01);
        sid.write(0xd418, 0x1f); // through the low-pass
        sid.write(0xd416, 0xff);
        clock_n(&mut sid, 20_000);
        let filtered = *sid.take_samples().last().unwrap();
        assert!(direct > 0.05 && filtered < -0.05, "{direct} {filtered}");
    }

    #[test]
    fn combined_sawtooth_holds_bit_23_down_on_the_6581() {
        for (model, below) in [(SidModel::Mos6581, true), (SidModel::Mos8580, false)] {
            let mut sid = Sid::new(model);
            sid.write(0xd40f, 0x10);
            sid.write(0xd412, CTRL_SAW | CTRL_PULSE); // pulse width 0: pulse high
            clock_n(&mut sid, 3_000);
            assert_eq!(sid.voices[2].acc < 0x80_0000, below, "{model:?}");
        }
    }

    #[test]
    fn exponential_period_changes_on_reaching_the_threshold() {
        // Release is the state after a reset.
        let mut env = Envelope {
            frozen: false,
            ..Default::default()
        };
        for (level, period) in [
            (0x5e, 1),
            (0x5d, 2),
            (0x36, 4),
            (0x1a, 8),
            (0x0e, 16),
            (0x06, 30),
        ] {
            env.level = level + 1;
            env.step();
            assert_eq!(env.timing.exp_period, period, "level {level:#x}");
            assert_eq!(exp_period_below(level), period, "level {level:#x}");
        }
        // Kept between the thresholds, also on the way up.
        env.state = EnvState::Attack;
        env.level = 0x5c;
        env.step();
        env.step();
        assert_eq!((env.level, env.timing.exp_period), (0x5e, 2));
    }

    #[test]
    fn a440_triangle_has_the_right_pitch() {
        for model in [SidModel::Mos6581, SidModel::Mos8580] {
            let mut sid = Sid::new(model);
            sid.set_sample_rate(48_000);
            // 440 Hz × 2^24 / 985 248 Hz = 7493 ($1D45).
            sid.write(0xd400, 0x45);
            sid.write(0xd401, 0x1d);
            sid.write(0xd405, 0x00);
            sid.write(0xd406, 0xf0);
            sid.write(0xd418, 0x0f);
            sid.write(0xd404, CTRL_TRI | CTRL_GATE);
            clock_n(&mut sid, crate::Timing::PAL.clock_hz); // one second
            let s = sid.take_samples();
            let tail = &s[s.len() / 2..];
            let mean = tail.iter().sum::<f32>() / tail.len() as f32;
            let rising = tail
                .windows(2)
                .filter(|w| w[0] < mean && w[1] >= mean)
                .count();
            // Half a second: 220 periods.
            assert!((218..=222).contains(&rising), "{model:?}: {rising}");
        }
    }

    #[test]
    fn scope_records_the_voice_output_in_order() {
        let mut sid = Sid::default();
        assert!(sid.scope(0).is_empty());
        sid.set_scope(true);
        sid.write(0xd401, 0x10);
        sid.write(0xd406, 0xf0);
        sid.write(0xd404, CTRL_SAW | CTRL_GATE);
        clock_n(&mut sid, SCOPE_STEP * SCOPE_LEN as u32 * 2);
        let s = sid.scope(0);
        assert_eq!(s.len(), SCOPE_LEN);
        assert_eq!(*s.last().unwrap(), sid.voice_output(0));
        assert!(s.iter().any(|&x| x > 1000) && s.iter().any(|&x| x < -1000));
        assert!(sid.scope(1).iter().all(|&x| x == 0), "voice 2 silent");
        let v = sid.voice_view(0);
        assert_eq!(
            (v.freq, v.control, v.envelope),
            (0x1000, CTRL_SAW | CTRL_GATE, 0xff)
        );
        assert_eq!(v.phase, EnvPhase::DecaySustain);
        sid.set_scope(false);
        assert!(sid.scope(0).is_empty());
    }
}
