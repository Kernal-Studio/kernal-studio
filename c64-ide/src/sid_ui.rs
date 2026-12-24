//! "SID voices" window: state of the 3 voices (note, registers, envelope,
//! oscilloscope) and of the filter, updated while running.

use c64_core::sid::{EnvPhase, FilterView, VoiceView};
use c64_i18n::tr;
use egui::{Color32, RichText, Sense, Stroke, Ui};

use crate::emulator::Snapshot;

/// Points shown in the oscilloscope (half of the buffer: the other half is
/// used to find the trigger).
const SCOPE_SHOWN: usize = c64_core::sid::SCOPE_LEN / 2;

/// Note names in letter notation (English).
const NOTES_LETTERS: [&str; 12] = [
    "C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B",
];
/// Note names in fixed-do solfège (French).
const NOTES_SOLFEGE: [&str; 12] = [
    "Do", "Do♯", "Ré", "Ré♯", "Mi", "Fa", "Fa♯", "Sol", "Sol♯", "La", "La♯", "Si",
];

/// Note names of the interface language. They are a naming system rather
/// than a text, so they are chosen by language instead of going through the
/// catalogs (one-letter keys would clash with other texts).
fn note_names() -> &'static [&'static str; 12] {
    match c64_i18n::lang() {
        c64_i18n::Lang::En => &NOTES_LETTERS,
        c64_i18n::Lang::Fr => &NOTES_SOLFEGE,
    }
}

/// Frequency in Hz of a register value, on a machine clocked at `clock_hz`.
pub fn frequency_hz(freq: u16, clock_hz: u32) -> f64 {
    freq as f64 * f64::from(clock_hz) / 16_777_216.0
}

/// Nearest note ("A 4") and offset in hundredths of a semitone.
pub fn note_name(hz: f64) -> Option<(String, i32)> {
    if hz < 8.0 {
        return None;
    }
    let semis = 12.0 * (hz / 440.0).log2() + 69.0;
    let n = semis.round();
    let cents = ((semis - n) * 100.0).round() as i32;
    let n = n as i32;
    Some((
        format!(
            "{} {}",
            note_names()[n.rem_euclid(12) as usize],
            n.div_euclid(12) - 1
        ),
        cents,
    ))
}

/// Start of the display: first rising zero crossing in the first half
/// (stable picture, like an oscilloscope trigger).
pub fn trigger(points: &[i16]) -> usize {
    let last = points.len().saturating_sub(SCOPE_SHOWN);
    (1..=last)
        .find(|&i| points[i - 1] < 0 && points[i] >= 0)
        .unwrap_or(last)
}

fn waveforms(control: u8) -> String {
    let names = [
        (0x10, tr!("triangle")),
        (0x20, tr!("sawtooth")),
        (0x40, tr!("pulse")),
        (0x80, tr!("noise")),
    ];
    let list: Vec<&str> = names
        .iter()
        .filter(|(bit, _)| control & bit != 0)
        .map(|(_, n)| *n)
        .collect();
    if list.is_empty() {
        tr!("no waveform").into()
    } else {
        list.join(" + ")
    }
}

fn flag(ui: &mut Ui, on: bool, text: &str, hint: &str) {
    let color = if on {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    ui.label(RichText::new(text).monospace().color(color))
        .on_hover_text(hint);
}

fn voice(
    ui: &mut Ui,
    n: usize,
    v: &VoiceView,
    filter: &FilterView,
    scope: &[i16],
    color: Color32,
    clock_hz: u32,
) {
    let hz = frequency_hz(v.freq, clock_hz);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr!("Voice {n}", n = n + 1))
                .strong()
                .color(color),
        );
        let note = match note_name(hz) {
            Some((name, cents)) => format!("{name} ({cents:+} c)"),
            None => "—".into(),
        };
        ui.label(format!("{hz:.1} Hz  {note}"));
        ui.label(RichText::new(waveforms(v.control)).weak());
    });
    ui.horizontal(|ui| {
        flag(ui, v.control & 0x01 != 0, "GATE", tr!("Note held (bit 0)"));
        flag(
            ui,
            v.control & 0x02 != 0,
            "SYNC",
            tr!("Synchronized with the previous voice"),
        );
        flag(ui, v.control & 0x04 != 0, "RING", tr!("Ring modulation"));
        flag(ui, v.control & 0x08 != 0, "TEST", tr!("Oscillator locked"));
        flag(
            ui,
            filter.res_filt & (1 << n) != 0,
            "FILT",
            tr!("Goes through the filter"),
        );
        if n == 2 {
            flag(
                ui,
                filter.mode_vol & 0x80 != 0,
                "3OFF",
                tr!("Voice 3 disconnected from the audio output"),
            );
        }
        ui.separator();
        ui.label(
            RichText::new(format!(
                "FREQ ${:04X}  PW ${:03X} ({:.0} %)  AD ${:02X}  SR ${:02X}",
                v.freq,
                v.pulse_width,
                v.pulse_width as f32 * 100.0 / 4096.0,
                v.attack_decay,
                v.sustain_release
            ))
            .monospace(),
        );
    });
    ui.horizontal(|ui| {
        let phase = match v.phase {
            EnvPhase::Attack => tr!("attack"),
            EnvPhase::DecaySustain => tr!("decay / sustain"),
            EnvPhase::Release => tr!("release"),
        };
        ui.add(
            egui::ProgressBar::new(v.envelope as f32 / 255.0)
                .desired_width(160.0)
                .fill(color)
                .text(format!("${:02X}", v.envelope)),
        )
        .on_hover_text(tr!("Envelope level (ENV)"));
        ui.label(RichText::new(phase).weak());
    });
    // Oscilloscope.
    let width = ui.available_width().max(100.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 60.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
    painter.hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0, ui.visuals().faint_bg_color),
    );
    if scope.is_empty() {
        return;
    }
    let start = trigger(scope);
    let shown = &scope[start..(start + SCOPE_SHOWN).min(scope.len())];
    let points: Vec<egui::Pos2> = shown
        .iter()
        .enumerate()
        .map(|(i, &s)| {
            egui::pos2(
                rect.left() + i as f32 * rect.width() / SCOPE_SHOWN as f32,
                rect.center().y - s as f32 / 2048.0 * (rect.height() / 2.0 - 2.0),
            )
        })
        .collect();
    painter.add(egui::Shape::line(points, Stroke::new(1.2, color)));
}

fn filter_line(ui: &mut Ui, f: &FilterView) {
    let modes: Vec<&str> = [
        (0x10, tr!("low-pass")),
        (0x20, tr!("band-pass")),
        (0x40, tr!("high-pass")),
    ]
    .iter()
    .filter(|(bit, _)| f.mode_vol & bit != 0)
    .map(|(_, n)| *n)
    .collect();
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(tr!("Filter")).strong());
        ui.label(if modes.is_empty() {
            tr!("no mode").to_string()
        } else {
            modes.join(" + ")
        });
        ui.label(
            RichText::new(tr!(
                "cutoff {cutoff}  resonance {resonance}  volume {volume}",
                cutoff = format!("${:03X}", f.cutoff),
                resonance = format!("{:X}", f.res_filt >> 4),
                volume = format!("{:X}", f.mode_vol & 0x0f)
            ))
            .monospace(),
        );
    });
}

/// Content of the window.
pub fn show(ui: &mut Ui, snap: &Snapshot) {
    let colors = [
        Color32::from_rgb(0x4f, 0xa3, 0xe0),
        Color32::from_rgb(0xe0, 0x8a, 0x3c),
        Color32::from_rgb(0x6c, 0xc0, 0x5a),
    ];
    if !snap.running {
        ui.label(RichText::new(tr!("Emulation stopped: last state shown.")).weak());
    }
    for n in 0..3 {
        voice(
            ui,
            n,
            &snap.sid_voices[n],
            &snap.sid_filter,
            &snap.sid_scope[n],
            colors[n],
            snap.timing.clock_hz,
        );
        ui.separator();
    }
    filter_line(ui, &snap.sid_filter);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a440_register_value_is_named() {
        // $1D45: 440 Hz on PAL.
        let hz = frequency_hz(0x1d45, c64_core::Timing::PAL.clock_hz);
        assert!((hz - 440.0).abs() < 0.1, "{hz}");
        assert_eq!(note_name(hz), Some(("A 4".into(), 0)));
        assert_eq!(note_name(261.63).unwrap().0, "C 4");
        assert_eq!(note_name(0.0), None);
    }

    #[test]
    fn trigger_finds_the_first_rising_zero_crossing() {
        let mut pts = vec![-5i16; c64_core::sid::SCOPE_LEN];
        pts[10] = 3;
        assert_eq!(trigger(&pts), 10);
        let flat = vec![7i16; c64_core::sid::SCOPE_LEN];
        assert_eq!(trigger(&flat), c64_core::sid::SCOPE_LEN - SCOPE_SHOWN);
    }
}
