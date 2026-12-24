//! Sound of a program compared with VICE (decision 0010).
//!
//! ```text
//! cargo run --release -p c64-tests --bin vice_audio -- <file.prg> [-s SECONDS] [--sid 6581|8580]
//!     [--window MS] [--plus4|--c16]
//! ```
//!
//! `<file.prg>` may also be the name of a test program (`ted_sound`...),
//! built with KickAss. `--plus4` or `--c16`: `xplus4` and our TED machine
//! (decision 0022), with the TED's two voices instead of the SID.
//!
//! VICE (reSID, the configured ROMs, PAL) runs the program in real time and
//! writes its sound to a WAV file; our emulator runs it too, with the SID
//! output at the same rate. The two recordings are aligned (the programs do
//! not start at the same moment: VICE autostarts by itself), our level is
//! scaled to the same overall level as VICE's, and every window (100 ms by default)
//! the level (dB) and the pitch (Hz, by autocorrelation) of both are
//! printed. Both aligned recordings are written to `target/vice-audio/`
//! (`<name>-vice.wav`, `<name>-ours.wav`) for a closer look (spectra,
//! filter fits).

use c64_core::Timing;
use c64_core::sid::SidModel;
use c64_tests::{boot_c64, boot_ted, load_config, workspace_root};

const RATE: u32 = 44_100;
/// Seconds VICE is given for its boot and autostart before the program.
const VICE_BOOT: f64 = 5.0;

fn usage() -> ! {
    eprintln!(
        "usage: vice_audio <file.prg> [-s seconds] [--sid 6581|8580] [--window ms] [--plus4|--c16]"
    );
    std::process::exit(2);
}

fn main() {
    let mut file = None;
    let mut seconds = 5.0;
    let mut window_ms = 100.0;
    let mut model = SidModel::Mos6581;
    let mut ted = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "-s" => {
                seconds = args
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or_else(|| usage())
            }
            "--window" => {
                window_ms = args
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or_else(|| usage())
            }
            "--sid" => {
                model = args
                    .next()
                    .and_then(|m| SidModel::from_key(&m))
                    .unwrap_or_else(|| usage())
            }
            "--plus4" => ted = Some(c64_core::Machine::Plus4),
            "--c16" => ted = Some(c64_core::Machine::C16),
            _ if file.is_none() => file = Some(a),
            _ => usage(),
        }
    }
    let Some(mut file) = file else { usage() };
    let known = [
        c64_tests::TED_PROGRAMS,
        c64_tests::TED_TRACE_PROGRAMS,
        c64_tests::TRACE_PROGRAMS,
    ];
    if known.iter().any(|l| l.contains(&file.as_str())) {
        let Some(ka) = c64_tests::kickass() else {
            std::process::exit(2)
        };
        file = c64_tests::build_vic_program(&ka, &file)
            .to_string_lossy()
            .into_owned();
    }
    if let Err(e) = run(&file, seconds, window_ms, model, ted) {
        eprintln!("Error: {e}");
        std::process::exit(1);
    }
}

fn run(
    file: &str,
    seconds: f64,
    window_ms: f64,
    model: SidModel,
    ted: Option<c64_core::Machine>,
) -> Result<(), String> {
    let prg = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    let name = std::path::Path::new(file)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "program".into());
    let dir = workspace_root().join("target").join("vice-audio");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let vice_wav = dir.join(format!("{name}-vice.wav"));
    let (vice, ours) = match ted {
        Some(machine) => (
            record_xplus4(file, &vice_wav, seconds, machine)?,
            record_ours_ted(&prg, seconds, machine)?,
        ),
        None => (
            record_vice(file, &vice_wav, seconds, model)?,
            record_ours(&prg, seconds, model)?,
        ),
    };
    let (lag, gain) = align(&vice, &ours).ok_or("no sound to align")?;
    let n = ours.len().min(vice.len() - lag);
    let vice = &vice[lag..lag + n];
    let ours: Vec<f32> = ours[..n].iter().map(|s| s * gain).collect();
    write_wav(&vice_wav, vice)?;
    let ours_wav = dir.join(format!("{name}-ours.wav"));
    write_wav(&ours_wav, &ours)?;
    report(vice, &ours, window_ms);
    println!(
        "Our level scaled by {:+.1} dB. Correlation {:.3}. Recordings: {} and {}",
        20.0 * gain.log10(),
        correlation(vice, &ours),
        vice_wav.display(),
        ours_wav.display()
    );
    Ok(())
}

fn record_vice(
    file: &str,
    wav: &std::path::Path,
    seconds: f64,
    model: SidModel,
) -> Result<Vec<f32>, String> {
    let config = load_config();
    let vice = config
        .tests
        .vice
        .ok_or("[tests] vice is required in c64.toml")?;
    let roms = config.roms;
    let (Some(k), Some(b), Some(c)) = (roms.kernal, roms.basic, roms.chargen) else {
        return Err("ROMs not configured in c64.toml".into());
    };
    let prg = std::fs::canonicalize(file).map_err(|e| format!("{file}: {e}"))?;
    let cycles = ((VICE_BOOT + seconds) * Timing::PAL.clock_hz as f64) as u64;
    let _ = std::fs::remove_file(wav);
    let status = std::process::Command::new(&vice)
        .args([
            "-default",
            "-console",
            "-model",
            "c64",
            "-sound",
            "-sidengine",
            "1",
        ])
        .args([
            "-sidmodel",
            if model == SidModel::Mos8580 { "1" } else { "0" },
        ])
        .args([
            "-sounddev",
            "wav",
            "-soundrate",
            &RATE.to_string(),
            "-soundarg",
        ])
        .arg(wav)
        .args(["-drive8type", "0", "-limitcycles", &cycles.to_string()])
        .args(["+autostart-warp", "-autostartprgmode", "1"])
        .arg("-kernal")
        .arg(&k)
        .arg("-basic")
        .arg(&b)
        .arg("-chargen")
        .arg(&c)
        .arg("-autostart")
        .arg(&prg)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|e| format!("starting {}: {e}", vice.display()))?;
    // `-limitcycles` ends VICE with a non-zero status: the WAV tells.
    let _ = status;
    read_wav(wav)
}

/// The program in `xplus4` (PAL), its sound to `wav`.
fn record_xplus4(
    file: &str,
    wav: &std::path::Path,
    seconds: f64,
    machine: c64_core::Machine,
) -> Result<Vec<f32>, String> {
    let config = load_config();
    let vice = config
        .tests
        .vice
        .ok_or("[tests] vice is required in c64.toml")?
        .with_file_name("xplus4");
    let roms = config.roms;
    let (Some(k), Some(b)) = (roms.plus4_kernal, roms.plus4_basic) else {
        return Err("C16 / Plus/4 ROMs not configured in c64.toml".into());
    };
    let prg = std::fs::canonicalize(file).map_err(|e| format!("{file}: {e}"))?;
    let cycles = ((VICE_BOOT + seconds) * Timing::TED_PAL.clock_hz as f64) as u64;
    let _ = std::fs::remove_file(wav);
    let model = if machine == c64_core::Machine::C16 {
        "c16pal"
    } else {
        "plus4pal"
    };
    let _ = std::process::Command::new(&vice)
        .args(["-default", "-console", "-model", model, "-sound"])
        .args([
            "-sounddev",
            "wav",
            "-soundrate",
            &RATE.to_string(),
            "-soundarg",
        ])
        .arg(wav)
        .args(["-drive8type", "0", "-limitcycles", &cycles.to_string()])
        .args(["+autostart-warp", "-autostartprgmode", "1"])
        .arg("-kernal")
        .arg(&k)
        .arg("-basic")
        .arg(&b)
        .arg("-autostart")
        .arg(&prg)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|e| format!("starting {}: {e}", vice.display()))?;
    read_wav(wav)
}

fn record_ours_ted(
    prg: &[u8],
    seconds: f64,
    machine: c64_core::Machine,
) -> Result<Vec<f32>, String> {
    let mut c64 = boot_ted(machine).ok_or("C16 / Plus/4 ROMs not configured in c64.toml")?;
    let hz = u64::from(c64.timing().clock_hz);
    if !c64.run_until_basic_ready(5 * hz) {
        return Err("our emulator never reaches READY.".into());
    }
    c64.mem.set_sample_rate(RATE);
    c64.mem.take_samples();
    c64.load_and_launch(prg)?;
    let total = (seconds * RATE as f64) as usize;
    let mut out = Vec::with_capacity(total);
    while out.len() < total {
        c64.run_for(c64.timing().cycles_per_frame());
        out.extend(c64.mem.take_samples());
    }
    out.truncate(total);
    Ok(out)
}

fn record_ours(prg: &[u8], seconds: f64, model: SidModel) -> Result<Vec<f32>, String> {
    let mut c64 = boot_c64().ok_or("ROMs not configured in c64.toml")?;
    c64.mem.sid.set_model(model);
    if !c64.run_until_basic_ready(10_000_000) {
        return Err("our emulator never reaches READY.".into());
    }
    c64.mem.sid.set_sample_rate(RATE);
    c64.mem.sid.take_samples();
    c64.load_and_launch(prg)?;
    let total = (seconds * RATE as f64) as usize;
    let mut out = Vec::with_capacity(total);
    while out.len() < total {
        c64.run_for(Timing::PAL.cycles_per_frame());
        out.extend(c64.mem.sid.take_samples());
    }
    out.truncate(total);
    Ok(out)
}

/// Where our recording starts in VICE's, and the gain that brings our level
/// to VICE's.
fn align(vice: &[f32], ours: &[f32]) -> Option<(usize, f32)> {
    const BLOCK: usize = 441;
    let env = |x: &[f32]| -> Vec<f32> {
        x.chunks(BLOCK)
            .map(|c| {
                let m = c.iter().sum::<f32>() / c.len() as f32;
                (c.iter().map(|s| (s - m) * (s - m)).sum::<f32>() / c.len() as f32).sqrt()
            })
            .collect()
    };
    let (ev, eo) = (env(vice), env(ours));
    if eo.len() > ev.len() {
        return None;
    }
    let score = |lag: usize| -> f32 {
        let a = &ev[lag..lag + eo.len()];
        let dot: f32 = a.iter().zip(&eo).map(|(x, y)| x * y).sum();
        let na: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
        if na == 0.0 { 0.0 } else { dot / na }
    };
    let coarse = (0..=ev.len() - eo.len()).max_by(|&a, &b| score(a).total_cmp(&score(b)))?;
    // Refined on the samples, 0.1 s around the coarse position, with half a
    // second of ours from where it is first loud (an envelope can be
    // misplaced by tens of milliseconds, by flat sounds such as noise).
    let loud = eo.iter().cloned().fold(0.0, f32::max) * 0.1;
    let first = eo.iter().position(|&e| e > loud)? * BLOCK;
    let seg = &ours[first..(first + RATE as usize / 2).min(ours.len())];
    let span = RATE as usize / 10;
    let lo = (coarse * BLOCK).saturating_sub(span);
    let hi = (coarse * BLOCK + span).min(vice.len() - ours.len());
    let lag = (lo..=hi).max_by(|&a, &b| {
        let at = |l: usize| correlation(&vice[l + first..l + first + seg.len()], seg);
        at(a).total_cmp(&at(b))
    })?;
    // Same overall level: the shapes may differ (filters of the output
    // stage), so a least-squares gain would be too low.
    let power = |x: &[f32]| centered(x).iter().map(|s| s * s).sum::<f32>();
    let (pv, po) = (power(&vice[lag..lag + ours.len()]), power(ours));
    let gain = if po == 0.0 { 1.0 } else { (pv / po).sqrt() };
    Some((lag, gain))
}

fn centered(x: &[f32]) -> Vec<f32> {
    let m = x.iter().sum::<f32>() / x.len().max(1) as f32;
    x.iter().map(|s| s - m).collect()
}

fn correlation(a: &[f32], b: &[f32]) -> f32 {
    let (a, b) = (centered(a), centered(b));
    let dot: f32 = a.iter().zip(&b).map(|(x, y)| x * y).sum();
    let na: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let nb: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na * nb)
    }
}

fn level_db(x: &[f32]) -> f32 {
    let c = centered(x);
    let rms = (c.iter().map(|s| s * s).sum::<f32>() / c.len().max(1) as f32).sqrt();
    20.0 * rms.max(1e-6).log10()
}

/// Fundamental (Hz) by autocorrelation, from 40 Hz to 4 kHz; `None` for
/// silence or noise.
fn pitch(x: &[f32]) -> Option<f32> {
    let c = centered(x);
    let energy: f32 = c.iter().map(|s| s * s).sum();
    if energy < 1e-6 {
        return None;
    }
    let (min, max) = ((RATE / 4000) as usize, (RATE / 40) as usize);
    let max = max.min(c.len() / 2);
    let r: Vec<f32> = (0..=max)
        .map(|lag| {
            c[..c.len() - lag]
                .iter()
                .zip(&c[lag..])
                .map(|(a, b)| a * b)
                .sum()
        })
        .collect();
    // The first peak that comes close to the best one: the period, not a
    // multiple of it.
    let best = (min..=max).map(|l| r[l]).fold(f32::MIN, f32::max);
    if best < 0.3 * r[0] {
        return None;
    }
    let lag =
        (min + 1..max).find(|&l| r[l] >= 0.9 * best && r[l] >= r[l - 1] && r[l] >= r[l + 1])?;
    // Parabolic interpolation around the peak.
    let (a, b, c) = (r[lag - 1], r[lag], r[lag + 1]);
    let shift = 0.5 * (a - c) / (a - 2.0 * b + c);
    Some(RATE as f32 / (lag as f32 + if shift.is_finite() { shift } else { 0.0 }))
}

fn report(vice: &[f32], ours: &[f32], window_ms: f64) {
    let w = ((window_ms / 1000.0) * RATE as f64) as usize;
    println!("  time   VICE dB   ours dB   diff   VICE Hz   ours Hz");
    let mut worst: f32 = 0.0;
    for (i, (v, o)) in vice.chunks(w).zip(ours.chunks(w)).enumerate() {
        if v.len() < w {
            break;
        }
        let (lv, lo) = (level_db(v), level_db(o));
        let hz = |p: Option<f32>| p.map_or("     -".to_string(), |f| format!("{f:7.1}"));
        println!(
            "{:6.2}  {lv:8.1}  {lo:8.1}  {:5.1}  {:>8}  {:>8}",
            i as f64 * window_ms / 1000.0,
            lo - lv,
            hz(pitch(v)),
            hz(pitch(o))
        );
        if lv > -60.0 {
            worst = worst.max((lo - lv).abs());
        }
    }
    println!("Largest level difference (windows above -60 dB): {worst:.1} dB.");
}

fn read_wav(path: &std::path::Path) -> Result<Vec<f32>, String> {
    let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if data.len() < 12 || &data[..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return Err(format!("{}: not a WAV file", path.display()));
    }
    let mut pos = 12;
    let mut channels = 1;
    while pos + 8 <= data.len() {
        let id = &data[pos..pos + 4];
        let len = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let body = &data[pos + 8..];
        if id == b"fmt " {
            channels = u16::from_le_bytes([body[2], body[3]]) as usize;
            let bits = u16::from_le_bytes([body[14], body[15]]);
            if bits != 16 {
                return Err(format!("{}: {bits}-bit samples", path.display()));
            }
        } else if id == b"data" {
            // VICE may leave the length at 0 when killed: read to the end.
            let body = if len == 0 || len > body.len() {
                body
            } else {
                &body[..len]
            };
            return Ok(body
                .chunks_exact(2 * channels)
                .map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0)
                .collect());
        }
        pos += 8 + len + (len & 1);
    }
    Err(format!("{}: no sound data", path.display()))
}

fn write_wav(path: &std::path::Path, samples: &[f32]) -> Result<(), String> {
    let mut out = Vec::with_capacity(44 + samples.len() * 2);
    let len = (samples.len() * 2) as u32;
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    std::fs::write(path, out).map_err(|e| format!("{}: {e}", path.display()))
}
