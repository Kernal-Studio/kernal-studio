//! "TED" panel of the C16 and Plus/4 (decision 0022): the video mode and
//! its addresses, the beam and the raster interrupt, the colours, the three
//! timers, the two voices of the sound and the ROM map, all decoded from
//! the registers $FF00-$FF1F as the CPU reads them.

use c64_core::ted::TedView;
use c64_core::ted_sound::TedSound;
use c64_i18n::tr;
use egui::{Color32, RichText, Ui};

use crate::emulator::Snapshot;

/// Interrupt sources of $FF09/$FF0A: bit, name.
const IRQS: [(u8, &str); 4] = [(0x02, "RASTER"), (0x08, "T1"), (0x10, "T2"), (0x40, "T3")];

pub fn show(ui: &mut Ui, snap: &Snapshot) {
    let Some(ted) = &snap.ted else {
        return;
    };
    let r = &ted.regs;
    let mono = |t: String| RichText::new(t).monospace();

    ui.heading(tr!("Video"));
    egui::Grid::new("ted-video")
        .num_columns(2)
        .spacing([12.0, 2.0])
        .show(ui, |ui| {
            ui.label(tr!("Mode"));
            ui.label(mode(r));
            ui.end_row();
            ui.label(tr!("Display"));
            ui.label(mono(format!(
                "{}  {}×{}  X {}  Y {}",
                if r[0x06] & 0x10 != 0 { "DEN" } else { "---" },
                if r[0x07] & 0x08 != 0 { 40 } else { 38 },
                if r[0x06] & 0x08 != 0 { 25 } else { 24 },
                r[0x07] & 7,
                r[0x06] & 7
            )))
            .on_hover_text(tr!(
                "$FF06 bit 4: display on; columns, rows; fine scrolling ($FF07, $FF06)"
            ));
            ui.end_row();
            ui.label(tr!("Attributes, characters"));
            let matrix = matrix_base(r);
            ui.label(mono(format!("${matrix:04X}, ${:04X}", matrix + 0x400)))
                .on_hover_text(tr!("$FF14: the colors and luminances, then the codes"));
            ui.end_row();
            if r[0x06] & 0x20 != 0 {
                ui.label(tr!("Bitmap"));
                ui.label(mono(format!("${:04X}", bitmap_base(r))))
                    .on_hover_text("$FF12");
            } else {
                ui.label(tr!("Characters"));
                ui.label(mono(format!("${:04X}", charset_base(r))))
                    .on_hover_text("$FF13");
            }
            ui.end_row();
            ui.label(tr!("Read from"));
            ui.label(if r[0x12] & 0x04 != 0 {
                tr!("ROM")
            } else {
                tr!("RAM")
            })
            .on_hover_text(tr!("$FF12 bit 2"));
            ui.end_row();
            ui.label(tr!("Cursor"));
            let cursor = (u16::from(r[0x0c] & 3) << 8) | u16::from(r[0x0d]);
            ui.label(mono(format!("{cursor} ({}, {})", cursor % 40, cursor / 40)))
                .on_hover_text(tr!("$FF0C-$FF0D: position, column and row"));
            ui.end_row();
            ui.label(tr!("Clock"));
            ui.label(if r[0x13] & 0x02 != 0 {
                tr!("single, forced")
            } else {
                tr!("double outside the display")
            })
            .on_hover_text(tr!("$FF13 bit 1"));
            ui.end_row();
        });

    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        for (name, reg) in [
            ("BG0", 0x15),
            ("BG1", 0x16),
            ("BG2", 0x17),
            ("BG3", 0x18),
            (tr!("Border"), 0x19),
        ] {
            colour(ui, name, r[reg]);
        }
    });

    ui.add_space(6.0);
    ui.heading(tr!("Beam and interrupts"));
    egui::Grid::new("ted-beam")
        .num_columns(2)
        .spacing([12.0, 2.0])
        .show(ui, |ui| {
            let line = (u16::from(r[0x1c] & 1) << 8) | u16::from(r[0x1d]);
            let compare = (u16::from(r[0x0a] & 1) << 8) | u16::from(r[0x0b]);
            ui.label(tr!("Line"));
            ui.label(mono(format!("{line}  X ${:02X}", r[0x1e])))
                .on_hover_text(tr!("$FF1C-$FF1D, and the horizontal position $FF1E"));
            ui.end_row();
            ui.label(tr!("Raster interrupt at"));
            ui.label(mono(compare.to_string()))
                .on_hover_text("$FF0A bit 0, $FF0B");
            ui.end_row();
            ui.label(tr!("Requested, enabled"));
            ui.horizontal(|ui| {
                for (bit, name) in IRQS {
                    flag(ui, r[0x09] & bit != 0, r[0x0a] & bit != 0, name);
                }
            })
            .response
            .on_hover_text(tr!(
                "$FF09: requested interrupts (bold); $FF0A: enabled interrupts (underlined)"
            ));
            ui.end_row();
            for t in 0..3 {
                ui.label(tr!("Timer {n}", n = t + 1));
                let value = u16::from(r[2 * t]) | (u16::from(r[2 * t + 1]) << 8);
                let state = if ted.timers_running[t] {
                    tr!("counting")
                } else {
                    tr!("stopped")
                };
                ui.label(mono(format!("${value:04X} {value:>5}  {state}")));
                ui.end_row();
            }
        });

    ui.add_space(6.0);
    ui.heading(tr!("Sound"));
    sound(ui, ted, snap.timing.clock_hz);
}

/// Where the ROMs are seen by the CPU of a C16 or Plus/4 (in the processor
/// port panel).
pub fn rom_map(ui: &mut Ui, ted: &TedView, plus4: bool) {
    let mono = |t: &str| RichText::new(t).monospace();
    egui::Grid::new("ted-rom")
        .num_columns(2)
        .spacing([12.0, 0.0])
        .show(ui, |ui| {
            for (range, high) in [("$8000-$BFFF", false), ("$C000-$FBFF", true)] {
                ui.label(mono(range));
                ui.label(if ted.rom_on {
                    rom_name(rom_bank(ted.banks, high), high, plus4)
                } else {
                    tr!("RAM")
                });
                ui.end_row();
            }
            ui.label(mono("$FD00-$FF3F"));
            ui.label(tr!("Input/output"));
            ui.end_row();
        })
        .response
        .on_hover_text(tr!(
            "ROM on after a write to $FF3E, RAM after $FF3F; a write to $FDD0-$FDDF chooses \
             the ROM banks"
        ));
}

fn sound(ui: &mut Ui, ted: &TedView, clock_hz: u32) {
    let r = &ted.regs;
    let control = r[0x11];
    let da = control & 0x80 != 0;
    egui::Grid::new("ted-sound")
        .num_columns(3)
        .spacing([12.0, 2.0])
        .show(ui, |ui| {
            for v in 0..2 {
                let value = voice_value(r, v);
                let on = if v == 0 {
                    control & 0x10 != 0
                } else {
                    control & 0x60 != 0
                };
                ui.label(tr!("Voice {n}", n = v + 1));
                let wave = match v {
                    _ if !on => tr!("silent"),
                    1 if control & 0x40 != 0 => tr!("noise"),
                    _ if da => tr!("D/A: held high"),
                    _ => tr!("square"),
                };
                let level = if v == 1 && control & 0x40 != 0 {
                    ted.noise
                } else {
                    ted.voice_high[v]
                };
                flag(ui, on && level, on, wave);
                let hz = TedSound::frequency(value, clock_hz);
                let note = crate::sid_ui::note_name(hz)
                    .map(|(name, cents)| format!("  {name} {cents:+}"))
                    .unwrap_or_default();
                ui.label(RichText::new(format!("${value:03X}  {hz:.1} Hz{note}")).monospace());
                ui.end_row();
            }
            ui.label(tr!("Volume"));
            ui.label(RichText::new(format!("{}", (control & 0x0f).min(8))).monospace())
                .on_hover_text(tr!("$FF11 bits 0-3 (maximum volume from 8)"));
            ui.end_row();
        });
}

/// Value of the 10-bit frequency register of voice `v` (0 or 1).
pub fn voice_value(r: &[u8; 0x20], v: usize) -> u16 {
    if v == 0 {
        u16::from(r[0x0e]) | (u16::from(r[0x12] & 3) << 8)
    } else {
        u16::from(r[0x0f]) | (u16::from(r[0x10] & 3) << 8)
    }
}

/// Start of the attributes ($FF14 bits 3-7); the characters follow at
/// +$400.
pub fn matrix_base(r: &[u8; 0x20]) -> u16 {
    u16::from(r[0x14] & 0xf8) << 8
}

/// Start of the character set ($FF13 bits 2-7).
pub fn charset_base(r: &[u8; 0x20]) -> u16 {
    u16::from(r[0x13] & 0xfc) << 8
}

/// Start of the bitmap ($FF12 bits 3-5).
pub fn bitmap_base(r: &[u8; 0x20]) -> u16 {
    u16::from(r[0x12] & 0x38) << 10
}

/// ROM bank at $8000 (`high` false) or $C000.
pub fn rom_bank(banks: u8, high: bool) -> u8 {
    (if high { banks >> 2 } else { banks }) & 3
}

fn rom_name(bank: u8, high: bool, plus4: bool) -> &'static str {
    match (bank, high) {
        (0, false) => "BASIC",
        (0, true) => "KERNAL",
        (1, _) if plus4 => tr!("3-plus-1"),
        (1, _) => tr!("Bank 1: empty"),
        (2, _) => tr!("Cartridge 1: empty"),
        _ => tr!("Cartridge 2: empty"),
    }
}

/// Name of the video mode.
fn mode(r: &[u8; 0x20]) -> String {
    let ecm = r[0x06] & 0x40 != 0;
    let bitmap = r[0x06] & 0x20 != 0;
    let multi = r[0x07] & 0x10 != 0;
    let base = match (bitmap, multi, ecm) {
        (_, _, true) if bitmap || multi => tr!("invalid (black)"),
        (true, true, _) => tr!("multicolor bitmap"),
        (true, false, _) => tr!("hires bitmap"),
        (false, true, _) => tr!("multicolor text"),
        (false, false, true) => tr!("extended color text"),
        (false, false, false) => tr!("text"),
    };
    if !bitmap && r[0x07] & 0x80 != 0 {
        tr!("{mode}, 256 characters", mode = base)
    } else if !bitmap && !ecm && !multi {
        tr!("{mode}, 128 characters and their reverse", mode = base)
    } else {
        base.to_owned()
    }
}

/// A colour register: swatch, then hue and luminance.
fn colour(ui: &mut Ui, name: &str, value: u8) {
    let c = c64_core::ted::PALETTE[usize::from(value & 0x7f)];
    let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, 2.0, Color32::from_rgb(c[0], c[1], c[2]));
    ui.painter().rect_stroke(
        rect,
        2.0,
        egui::Stroke::new(1.0, ui.visuals().weak_text_color()),
        egui::StrokeKind::Inside,
    );
    ui.label(RichText::new(format!("{name} ${:02X}", value & 0x7f)).monospace())
        .on_hover_text(tr!(
            "Hue {hue}, luminance {lum}",
            hue = value & 0x0f,
            lum = (value >> 4) & 7
        ));
    ui.add_space(6.0);
}

/// A bit shown strong when `active`, underlined when `enabled`.
fn flag(ui: &mut Ui, active: bool, enabled: bool, text: &str) {
    let mut t = RichText::new(text).monospace();
    t = if active {
        t.strong().color(ui.visuals().strong_text_color())
    } else {
        t.color(ui.visuals().weak_text_color())
    };
    if enabled {
        t = t.underline();
    }
    ui.label(t);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_and_voices_from_the_registers() {
        let mut r = [0u8; 0x20];
        r[0x14] = 0x0f; // low bits ignored
        r[0x13] = 0xd3;
        r[0x12] = 0x2b; // bitmap bits 3-5 = 5, voice 1 high bits = 3
        r[0x0e] = 0x45;
        r[0x0f] = 0x12;
        r[0x10] = 0xfe;
        assert_eq!(matrix_base(&r), 0x0800);
        assert_eq!(charset_base(&r), 0xd000);
        assert_eq!(bitmap_base(&r), 0xa000);
        assert_eq!(voice_value(&r, 0), 0x345);
        assert_eq!(voice_value(&r, 1), 0x212);
        assert_eq!(rom_bank(0b0110, false), 2);
        assert_eq!(rom_bank(0b0110, true), 1);
    }
}
