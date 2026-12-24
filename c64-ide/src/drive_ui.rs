//! Panels of the 1541's processor (decision 0033): registers, stack and
//! VIAs, disassembly, memory. They show the drive as it was at a stop on it
//! (its copy), or the live drive.

use std::collections::HashSet;
use std::ops::Range;

use c64_debug::SymbolTable;
use c64_i18n::tr;
use egui::{Color32, RichText, Sense, Ui};

use crate::emu_ui::EmuAction;
use crate::emulator::{Command, DriveDebug, PokeTarget, Snapshot};
use crate::icons::Symbol;
use crate::memory_edit::{self, EditKey, MemoryEdit};

const BYTES_PER_ROW: usize = 16;
const ROWS: usize = 0x10000 / BYTES_PER_ROW;

/// First address that is not RAM (RAM and its mirrors end at $17FF).
const RAM_END: u16 = 0x1800;

/// State of the 1541 memory panel.
#[derive(Default)]
pub struct DrivePanels {
    goto_text: String,
    goto_error: bool,
    scroll_to_row: Option<usize>,
    selected: Option<u16>,
    edit: MemoryEdit,
    visible_rows: Range<usize>,
}

fn mono(text: String) -> RichText {
    RichText::new(text).monospace()
}

/// What the panels show: the copy of the stop or the live drive.
fn state_line(ui: &mut Ui, d: &DriveDebug, drive_on: bool) {
    let (text, hint) = if d.stopped {
        (
            tr!("Stopped on the 1541"),
            tr!("State of the drive when it stopped"),
        )
    } else if drive_on {
        (tr!("Drive running"), tr!("Current state of the drive"))
    } else {
        (
            tr!("Drive 8 is switched off."),
            tr!("The drive is switched on in Emulator ▸ Drive 8."),
        )
    };
    let color = if d.stopped {
        ui.visuals().warn_fg_color
    } else {
        ui.visuals().weak_text_color()
    };
    ui.label(RichText::new(text).color(color))
        .on_hover_text(hint);
}

impl DrivePanels {
    /// Registers, cycles, head, stack and the two VIAs.
    pub fn cpu(&self, ui: &mut Ui, snap: &Snapshot, symbols: &SymbolTable) {
        // Published from the frame after the panel opens.
        let Some(d) = snap.drive_debug.as_deref() else {
            return;
        };
        state_line(ui, d, snap.drive_on);
        let cpu = d.cpu;
        egui::Grid::new("drive-registers")
            .num_columns(3)
            .spacing([12.0, 2.0])
            .show(ui, |ui| {
                ui.label("PC");
                ui.label(mono(format!("${:04X}", cpu.pc)).strong());
                ui.label(mono(symbols.name_for(cpu.pc).unwrap_or_default()).weak());
                ui.end_row();
                for (name, v) in [("A", cpu.a), ("X", cpu.x), ("Y", cpu.y)] {
                    ui.label(name);
                    ui.label(mono(format!("${v:02X}")).strong());
                    ui.label(mono(format!("{v:3}  %{v:08b}")).weak());
                    ui.end_row();
                }
                ui.label("SP");
                ui.label(mono(format!("${:02X}", cpu.sp)).strong());
                ui.label(
                    mono(tr!(
                        "stack at {addr}",
                        addr = format!("${:04X}", 0x0100 | u16::from(cpu.sp))
                    ))
                    .weak(),
                );
                ui.end_row();
                ui.label("P");
                ui.label(mono(format!("${:02X}", cpu.p)).strong());
                flags(ui, cpu.p);
                ui.end_row();
            });
        ui.label(tr!(
            "Cycles: {cycles} (1 MHz)",
            cycles = crate::emu_ui::group_digits(cpu.cycles)
        ));
        let on_off = |on: bool| if on { tr!("on") } else { tr!("off") };
        ui.label(tr!(
            "Head on track {track}, motor {motor}, light {led}",
            track = format!("{:.1}", d.view.track),
            motor = on_off(d.view.motor),
            led = on_off(d.view.led)
        ));

        ui.separator();
        ui.label(RichText::new(tr!("Stack")).strong());
        let used = 0xff - usize::from(cpu.sp);
        if used == 0 {
            ui.label(RichText::new(tr!("Empty stack.")).weak());
        }
        for i in 1..=used.min(8) {
            let addr = 0x0100 + usize::from(cpu.sp) + i;
            ui.label(mono(format!("${addr:04X}  ${:02X}", d.mem[addr])));
        }

        for (title, base) in [("VIA 1 ($1800)", 0x1800), ("VIA 2 ($1C00)", 0x1c00)] {
            ui.separator();
            ui.label(RichText::new(title).strong());
            via(ui, &d.mem, base);
        }
    }

    /// Twelve instructions from the PC; a click sets or clears a drive
    /// breakpoint.
    pub fn disasm(
        &self,
        ui: &mut Ui,
        snap: &Snapshot,
        symbols: &SymbolTable,
        breakpoints: &HashSet<u16>,
        actions: &mut Vec<EmuAction>,
    ) {
        // Published from the frame after the panel opens.
        let Some(d) = snap.drive_debug.as_deref() else {
            return;
        };
        state_line(ui, d, snap.drive_on);
        let mut addr = d.cpu.pc;
        let bp_color = Color32::from_rgb(0xe0, 0x40, 0x40);
        let label_color = ui.visuals().warn_fg_color;
        for i in 0..12 {
            let ins = c64_debug::disassemble(addr, |a| d.mem[usize::from(a)]);
            for name in symbols.labels_at(addr) {
                ui.label(mono(format!("   {name}:")).color(label_color));
            }
            let mut text = mono(format!(
                "{addr:04X}  {:<8}  {}",
                ins.hex(),
                ins.text_with(symbols)
            ));
            if i == 0 {
                text = text.strong().color(ui.visuals().hyperlink_color);
            } else if ins.illegal {
                text = text.color(ui.visuals().warn_fg_color);
            }
            let clicked = ui
                .horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let size = egui::TextStyle::Monospace.resolve(ui.style()).size;
                    let bp = if breakpoints.contains(&addr) {
                        bp_color
                    } else {
                        Color32::TRANSPARENT
                    };
                    let dot = crate::icons::symbol_image_sized(ui, Symbol::Dot, bp, size);
                    let a = ui.add(dot.sense(Sense::click()));
                    let pc = if i == 0 {
                        ui.visuals().hyperlink_color
                    } else {
                        Color32::TRANSPARENT
                    };
                    let marker = crate::icons::symbol_image_sized(ui, Symbol::Play, pc, size);
                    let m = ui.add(marker.sense(Sense::click()));
                    let b = ui.add(egui::Label::new(text).sense(Sense::click()));
                    (a | m | b)
                        .on_hover_text(tr!("Click: set or clear a 1541 breakpoint"))
                        .clicked()
                })
                .inner;
            if clicked {
                actions.push(EmuAction::ToggleDriveBreakpoint(addr));
            }
            addr = addr.wrapping_add(ins.len());
        }
    }

    /// The 64 KB of the drive, 16 bytes a row; its RAM is edited in place
    /// while paused.
    pub fn memory(
        &mut self,
        ui: &mut Ui,
        snap: &Snapshot,
        symbols: &SymbolTable,
        send: &dyn Fn(Command),
    ) -> Option<(String, bool)> {
        let d = snap.drive_debug.as_deref()?;
        let mut message = None;
        ui.horizontal_wrapped(|ui| {
            state_line(ui, d, snap.drive_on);
            ui.separator();
            ui.label(tr!("Go to"));
            let mut edit = egui::TextEdit::singleline(&mut self.goto_text)
                .desired_width(110.0)
                .hint_text(tr!("$0300, label"))
                .font(egui::TextStyle::Monospace);
            if self.goto_error {
                edit = edit.text_color(ui.visuals().error_fg_color);
            }
            let edit = ui.add(edit).on_hover_text(tr!(
                "Address in hexadecimal ($0300 or 0300) or decimal (#768), or label or \
                 constant, with an optional offset (table+8)."
            ));
            if edit.changed() {
                self.goto_error = false;
            }
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("OK").clicked() || enter {
                match symbols.resolve(self.goto_text.trim()) {
                    Some(addr) => self.scroll_to_row = Some(usize::from(addr) / BYTES_PER_ROW),
                    None => self.goto_error = true,
                }
            }
            if self.goto_error {
                ui.colored_label(ui.visuals().error_fg_color, tr!("unknown"));
            }
            for (label, addr) in [
                (tr!("Zero page"), 0x0000u16),
                (tr!("Stack"), 0x0100),
                ("VIA 1", 0x1800),
                ("VIA 2", 0x1c00),
                ("ROM", 0xc000),
                ("PC", d.cpu.pc),
            ] {
                if ui.button(label).clicked() {
                    self.scroll_to_row = Some(usize::from(addr) / BYTES_PER_ROW);
                }
            }
        });
        ui.separator();

        // The keyboard focus belongs to an invisible widget that is always
        // there (the rows are only laid out when visible).
        let focus = ui.interact(
            egui::Rect::from_min_size(ui.cursor().min, egui::Vec2::ZERO),
            ui.scope_id().with("drive-memory-edit"),
            Sense::focusable_noninteractive(),
        );
        if focus.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    focus.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                )
            });
            let paused = !snap.running && !snap.idle;
            message = self.edit(ui, paused, send);
        } else {
            self.edit.cancel();
        }

        let font = egui::FontId::monospace(12.5);
        let row_height = ui.fonts_mut(|f| f.row_height(&font));
        let spacing = ui.spacing().item_spacing.y;
        let mut area = egui::ScrollArea::both()
            .id_salt("drive-memory")
            .auto_shrink(false);
        if let Some(row) = self.scroll_to_row.take() {
            area = area.vertical_scroll_offset(row as f32 * (row_height + spacing));
        }
        let visuals = ui.visuals().clone();
        let colors = [
            visuals.text_color(),
            visuals.warn_fg_color,
            visuals.weak_text_color(),
        ];
        let pc = d.cpu.pc;
        let mut clicked = None;
        area.show_rows(ui, row_height, ROWS, |ui, rows| {
            self.visible_rows = rows.clone();
            for row in rows {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let start = row * BYTES_PER_ROW;
                    ui.label(mono(format!("{start:04X}  ")).color(visuals.weak_text_color()));
                    for i in 0..BYTES_PER_ROW {
                        let addr = (start + i) as u16;
                        let text = match self.edit.pending_at(addr) {
                            Some(digit) => format!("{digit:X}_ "),
                            None => format!("{:02X} ", d.mem[usize::from(addr)]),
                        };
                        let kind = match addr {
                            0..RAM_END => 0,
                            0x1800..=0x1fff => 1,
                            _ => 2,
                        };
                        let mut rich = mono(text).color(colors[kind]);
                        if addr == pc {
                            rich = rich.strong().color(visuals.hyperlink_color);
                        }
                        if self.selected == Some(addr) {
                            rich = rich
                                .background_color(visuals.selection.bg_fill)
                                .color(visuals.selection.stroke.color);
                        }
                        let r = ui.add(egui::Label::new(rich).sense(Sense::click()));
                        if r.clicked() {
                            clicked = Some(addr);
                        }
                    }
                    let text: String = (start..start + BYTES_PER_ROW)
                        .map(|a| match d.mem[a] {
                            b @ 0x20..=0x7e => b as char,
                            _ => '.',
                        })
                        .collect();
                    ui.label(mono(format!(" {text}")).color(visuals.weak_text_color()));
                    if let Some(name) = symbols.labels_in(start as u16..=(start + 15) as u16).next()
                    {
                        ui.label(mono(format!("  {}", name.1)).color(visuals.warn_fg_color));
                    }
                });
            }
        });
        if let Some(addr) = clicked {
            self.selected = Some(addr);
            self.edit.cancel();
            focus.request_focus();
        }
        message
    }

    /// Keys of the memory view: arrows, and hexadecimal digits typed over
    /// the selected byte.
    fn edit(&mut self, ui: &Ui, paused: bool, send: &dyn Fn(Command)) -> Option<(String, bool)> {
        let mut message = None;
        let keys = ui.input(|i| memory_edit::edit_keys(&i.events, BYTES_PER_ROW as i32));
        for key in keys {
            let Some(addr) = self.selected else { break };
            let refused = if !paused {
                Some(tr!(
                    "The memory can only be edited while the emulation is paused."
                ))
            } else if addr >= RAM_END {
                Some(tr!("Only the 1541's RAM ($0000-$17FF) can be edited."))
            } else {
                None
            };
            let value = match key {
                EditKey::Move(delta) => {
                    self.edit.cancel();
                    self.select(memory_edit::moved(addr, delta));
                    continue;
                }
                EditKey::Erase => {
                    self.edit.cancel();
                    continue;
                }
                EditKey::Digit(digit) => match refused {
                    None => self.edit.digit(addr, digit),
                    Some(e) => {
                        self.edit.cancel();
                        message = Some((e.to_owned(), true));
                        None
                    }
                },
                EditKey::Confirm => self.edit.confirm(addr),
            };
            if let (Some(value), None) = (value, refused) {
                send(Command::Poke(PokeTarget::DriveRam, addr, value));
                self.select(memory_edit::moved(addr, 1));
            }
        }
        message
    }

    /// Selects `addr`, scrolling only if it is not visible.
    fn select(&mut self, addr: u16) {
        self.selected = Some(addr);
        let row = usize::from(addr) / BYTES_PER_ROW;
        if let Some(first) = memory_edit::scroll_target(row, &self.visible_rows) {
            self.scroll_to_row = Some(first);
        }
    }
}

/// The flags, upper case when set.
fn flags(ui: &mut Ui, p: u8) {
    let text: String = "NV-BDIZC"
        .chars()
        .enumerate()
        .map(|(i, c)| {
            if p & (0x80 >> i) != 0 {
                c
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect();
    ui.label(mono(text).weak());
}

/// Registers of a VIA, as read without side effects.
fn via(ui: &mut Ui, mem: &[u8; 0x10000], base: usize) {
    let r = |n: usize| mem[base + n];
    let word = |n: usize| u16::from_le_bytes([r(n), r(n + 1)]);
    egui::Grid::new(("drive-via", base))
        .num_columns(4)
        .spacing([12.0, 2.0])
        .show(ui, |ui| {
            let rows = [
                (
                    tr!("Port B"),
                    format!("${:02X}", r(0)),
                    tr!("direction"),
                    format!("${:02X}", r(2)),
                ),
                (
                    tr!("Port A"),
                    format!("${:02X}", r(1)),
                    tr!("direction"),
                    format!("${:02X}", r(3)),
                ),
                (
                    "T1",
                    format!("${:04X}", word(4)),
                    tr!("latch"),
                    format!("${:04X}", word(6)),
                ),
                (
                    "T2",
                    format!("${:04X}", word(8)),
                    "SR",
                    format!("${:02X}", r(10)),
                ),
                (
                    "ACR",
                    format!("${:02X}", r(11)),
                    "PCR",
                    format!("${:02X}", r(12)),
                ),
                (
                    "IFR",
                    format!("%{:08b}", r(13)),
                    "IER",
                    format!("%{:08b}", r(14)),
                ),
            ];
            for (a, va, b, vb) in rows {
                ui.label(a);
                ui.label(mono(va));
                ui.label(b);
                ui.label(mono(vb));
                ui.end_row();
            }
        });
}
