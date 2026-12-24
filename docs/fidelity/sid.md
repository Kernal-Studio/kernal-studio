# Fidelity: 6581 / 8580 SID

**Current level: 3** for the digital part, cycle-exact on what the CPU can read (OSC3, ENV3),
on the 6581 and the 8580: `tests/fixtures/asm/sid/sid_osc.asm`, `sid_env_write.asm` and
`sid_combined.asm` are identical to VICE (reSID) to their end (PAL and NTSC for the first two).
**Level 2** for the analog part (filter, output sound): cutoff, resonance, levels and the 6581
saturation are fitted to VICE's sound with `vice_audio` (decision 0010).

| Item | State |
|---|---|
| Oscillators: 24-bit accumulator, sawtooth, triangle, pulse | ✔ (`sid_osc`) |
| TEST bit: accumulator at 0, pulse at 1 | ✔ |
| Noise: 23-bit register in the chip's layout, shifted 2 cycles after bit 19 goes to 1, and when TEST falls (feedback forced to 1) | ✔ (`sid_osc`, `sid_combined`, decision 0010) |
| Noise register filling with ones when TEST stays at 1 for a long time | ✔ 6581: from 35,000 cycles, a bit every 1,000; 8580: from 2,519,870, every 314,500 (decision 0010) |
| Synchronisation (voice 1 ← 3, 2 ← 1, 3 ← 2) | ✔ (`sid_osc`) |
| Triangle ring modulation (source at 0: inverted triangle) | ✔ (`sid_osc`) |
| Combined waveforms | ✔ tables measured in VICE for each model (`sid_waves/*.bin`, `sid_combined`) |
| Sawtooth combinations holding bit 23 of the accumulator down (6581) | ✔ (`sid_combined`) |
| Combined waveforms with noise (noise register emptied) | ✔ (`sid_combined`) |
| 8580: OSC3 shows the accumulator one cycle late | ✔ (`sid_osc`, `sid_combined` with `--sid 8580`) |
| Envelopes: 15-bit rate counter, exponential counter (divider set on reaching $FF, $5D, $36, $1A, $0E, $06, $00), sustain | ✔ (`sid_osc`) |
| Rate period changed while the counter runs (AD/SR or GATE written near the end of a period) | ✔ (`sid_env_write`, PAL and NTSC; see below) |
| ADSR "bug" (faster rate chosen after an overshoot: wrap-around through $7FFF) | ✔ (`sid_osc`) |
| Phase of the rate counter at reset | arbitrary, aligned with VICE |
| Phase of the accumulators at power-on | arbitrary (different from VICE until a program goes through TEST) |
| Filter: low-pass, band-pass, high-pass, resonance, 3OFF, voice routing | ✔ state-variable model |
| Cutoff curve and resonance | ✔ fitted to VICE: 6581 S-curve measured every 128 steps (290 Hz to 20 kHz), 8580 linear (9 Hz a step, 18.5 kHz at the top); every real chip differs |
| Sign of the filter outputs (low-pass and high-pass inverted) | ✔ (VICE) |
| 6581 filter non-linearities (distortion) | approximation: `tanh` saturation and a gain of 0.714, fitted on levels; VICE's second harmonic is about 15 dB higher |
| Output level | ✔ as VICE's WAV (one voice: −17 dBFS 6581, −20 dBFS 8580), no clipping |
| Sound with the volume or the envelope at 0 | VICE leaks −55 to −64 dB; we are silent |
| DC offset ("digis" through the volume on the 6581, nearly silent on the 8580) | ✔ approximated |
| Potentiometers (paddles, 1351 mouse) $D419/$D41A | ✔ sampled every 512 cycles from the port chosen by CIA 1 PA6/PA7 (decision 0016); the charge curve itself is not emulated |
| Write-only registers | read back as the last value written (no fading over time) |
| IDE audio output (cpal), average of the cycles of each sample | ✔ |
| "SID voices" window: note, registers, envelope, oscilloscope of each voice, filter | ✔ (right side bar, closed by default) |

## Envelope delays

The envelope generator is pipelined; these rules, measured on the chip by sampling ENV3, are
also what VICE's reSID does when it clocks the SID cycle by cycle (its default "resampling"
method), and our traces match it on every cycle:

- the rate counter is compared with the period of the current state minus one; on a match it
  restarts from 0 on the next cycle. AD and SR writes change the compared value at once, the
  counter is never reset by them (hence the ADSR "bug" when it is already past it);
- in attack, the level goes up 2 cycles after the restart;
- in decay and release, the restart counts one step of the exponential counter; when it reaches
  its divider, it is cleared 1 cycle later (divider 1) or 2 cycles later (other dividers), and
  the level goes down on the next cycle;
- GATE on selects the decay rate at once and the attack rate 2 cycles later (3 when an
  exponential step is about to land); GATE off selects the release rate 1 or 2 cycles later;
- ENV3 reads the level from the start of the cycle.

The divider only changes when the level steps onto one of its values, on the way up too: an
attack stopped above $5D keeps divider 2 for its release. These delays are saved in snapshots.

## Comparison with VICE

- VICE's SID only advances if sound is running to a real device: the traces start VICE with
  `-sound -sounddev wav` into a throwaway file in `target/traces/`. With `+sound`, VICE
  simulates OSC3; with the `dummy` output, the SID stays frozen.
- `vice_trace`, `vice_frames` and `vice_traces` take the model (`--sid 8580`).
- The analog part is compared with `vice_audio` (VICE's WAV against ours, aligned: level and
  pitch per window, both WAVs in `target/vice-audio/`) on `sid_tones.asm`, `sid_filter.asm`
  and `sid_saturation.asm`; how the filter was fitted is in decision 0010.
