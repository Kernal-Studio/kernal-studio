//! Choice of a program in a D64, G64 or T64 image.

use std::path::Path;

use c64_core::image::{self, Image};

use c64_core::tape::Tape;

use crate::emulator::{DiskRun, load_pattern};

/// The programs of a T64 as a tape, as the KERNAL would have saved them;
/// with the first pulse of each program (an unreadable one takes no room).
pub fn t64_tape(image: &Image) -> (Tape, Vec<usize>) {
    let programs: Vec<(&[u8], &[u8])> = image
        .programs
        .iter()
        .map(|p| (p.raw_name.as_slice(), p.prg.as_deref().unwrap_or(&[])))
        .collect();
    Tape::from_programs(&programs)
}
use c64_i18n::tr;
use egui::{Key, RichText};

/// What a file to load contains.
pub enum Loaded {
    Prg(Vec<u8>),
    /// A TAP tape (file name).
    Tape(Tape, String),
    /// Several programs: the user chooses.
    Image(ProgramPicker),
    /// A CRT cartridge (file name).
    Cartridge(c64_core::Cartridge, String),
}

/// Is this a program, a disk, a tape or a cartridge, for the emulator?
pub fn is_program(path: &Path) -> bool {
    path.extension().is_some_and(|e| {
        ["prg", "d64", "g64", "t64", "tap", "crt"]
            .iter()
            .any(|known| e.eq_ignore_ascii_case(known))
    })
}

/// Reads a program file, whose extension gives the format.
pub fn read(path: &Path) -> Result<Loaded, String> {
    let bytes = std::fs::read(path).map_err(|e| {
        tr!(
            "Cannot read {path}: {error}",
            path = path.display(),
            error = e
        )
    })?;
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    let file = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (image, disk) = match extension.as_deref() {
        Some("d64") => (image::parse_d64(&bytes)?, Some(bytes)),
        // The programs of a G64 are listed from the sectors it decodes to;
        // the drive gets the whole surface.
        Some("g64") => {
            let d64 = c64_core::drive::Disk::from_g64(&bytes)
                .map_err(|e| tr!("{file}: {error}", file = file, error = e))?
                .to_d64();
            (image::parse_d64(&d64)?, Some(bytes))
        }
        Some("t64") => (image::parse_t64(&bytes)?, None),
        Some("tap") => return Ok(Loaded::Tape(Tape::from_tap(&bytes)?, file)),
        Some("crt") => {
            let cart = c64_core::Cartridge::from_crt(&bytes)
                .map_err(|e| tr!("{file}: {error}", file = file, error = e))?;
            return Ok(Loaded::Cartridge(cart, file));
        }
        _ => return Ok(Loaded::Prg(bytes)),
    };
    if image.programs.is_empty() {
        return Err(tr!("No program in {file}.", file = file));
    }
    Ok(Loaded::Image(ProgramPicker::new(file, image, disk)))
}

/// Window that lists the programs of an image.
pub struct ProgramPicker {
    file: String,
    image: Image,
    /// The disk image, for a D64 or a G64: the program can then be loaded from drive
    /// 8.
    disk_image: Option<Vec<u8>>,
    /// Always a readable program, if there is one.
    selected: Option<usize>,
}

/// What the user did in the window.
pub enum Outcome {
    Open,
    Cancel,
    /// Restart the C64 and run this PRG, from the disk if there is one.
    /// From a T64, `tape` is the archive as a tape, wound to the next
    /// program, to put in the datasette afterwards.
    Run {
        prg: Vec<u8>,
        disk: Option<DiskRun>,
        tape: Option<(Tape, String, usize)>,
    },
    /// Put this PRG in memory and pause.
    Load(Vec<u8>),
}

impl ProgramPicker {
    fn new(file: String, image: Image, disk_image: Option<Vec<u8>>) -> Self {
        let selected = image.programs.iter().position(|p| p.prg.is_ok());
        Self {
            file,
            image,
            disk_image,
            selected,
        }
    }

    /// Next readable program, downwards or upwards.
    fn move_selection(&mut self, down: bool) -> bool {
        let Some(from) = self.selected else {
            return false;
        };
        let readable = |i: &usize| self.image.programs[*i].prg.is_ok();
        let next = if down {
            (from + 1..self.image.programs.len()).find(readable)
        } else {
            (0..from).rev().find(readable)
        };
        if next.is_some() {
            self.selected = next;
        }
        next.is_some()
    }

    fn selected_prg(&self) -> Option<Vec<u8>> {
        self.image.programs[self.selected?].prg.clone().ok()
    }

    /// `has_drive`: a 1541 is there to load from the disk.
    pub fn show(&mut self, ctx: &egui::Context, has_drive: bool) -> Outcome {
        let from_disk = has_drive && self.disk_image.is_some();
        let mut run = false;
        let mut load = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::unique("program-picker")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading(tr!("Choose a program"));
            let title = if self.image.title.is_empty() {
                self.file.clone()
            } else {
                format!("{} — {}", self.file, self.image.title)
            };
            ui.label(RichText::new(title).weak());
            ui.add_space(8.0);
            ui.label(RichText::new(tr!("Size in blocks, name, load address:")).small());

            let moved = ui.input(|i| {
                if i.key_pressed(Key::ArrowDown) {
                    Some(true)
                } else if i.key_pressed(Key::ArrowUp) {
                    Some(false)
                } else {
                    None
                }
            });
            let moved = moved.is_some_and(|down| self.move_selection(down));

            egui::ScrollArea::vertical()
                .max_height(320.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (i, p) in self.image.programs.iter().enumerate() {
                        let address = p
                            .load_address()
                            .map_or_else(|| "    -".to_owned(), |a| format!("${a:04X}"));
                        let text = format!("{:>4}  {:<16}  {address}", p.blocks, p.name);
                        let row = ui.add_enabled(
                            p.prg.is_ok(),
                            egui::Button::selectable(
                                self.selected == Some(i),
                                RichText::new(text).monospace(),
                            )
                            .min_size(egui::vec2(ui.available_width(), 0.0)),
                        );
                        let row = match &p.prg {
                            Ok(_) => row,
                            Err(e) => row.on_disabled_hover_text(e),
                        };
                        if row.clicked() {
                            self.selected = Some(i);
                        }
                        run |= row.double_clicked();
                        if moved && self.selected == Some(i) {
                            row.scroll_to_me(None);
                        }
                    }
                });

            ui.add_space(8.0);
            let note = if from_disk {
                tr!("Run inserts the disk in drive 8: the program can load its other files.")
            } else if self.disk_image.is_none() {
                tr!(
                    "Run inserts the archive in the datasette: the program can load the \
                     following files."
                )
            } else {
                tr!(
                    "Drive 8 is not available: programs that load other files will not run \
                     correctly."
                )
            };
            ui.label(RichText::new(note).small().weak());
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let ok = self.selected.is_some();
                run |= ui
                    .add_enabled(ok, egui::Button::new(tr!("Run")))
                    .on_hover_text(tr!("Restart the C64 and run the program"))
                    .clicked();
                load |= ui
                    .add_enabled(ok, egui::Button::new(tr!("Load without running")))
                    .on_hover_text(tr!("Loads the program and pauses at its first instruction"))
                    .clicked();
                cancel |= ui.button(tr!("Cancel")).clicked();
            });
            // A focused button already handles Enter.
            run |= ui.memory(|m| m.focused().is_none()) && ui.input(|i| i.key_pressed(Key::Enter));
        });
        if cancel {
            return Outcome::Cancel;
        }
        match self.selected_prg() {
            Some(prg) if run => {
                let disk = self
                    .disk_image
                    .clone()
                    .zip(self.selected)
                    .map(|(image, i)| DiskRun {
                        image,
                        disk_name: self.file.clone(),
                        file: load_pattern(&self.image.programs[i].raw_name),
                        prg: prg.clone(),
                    });
                let tape = match (&self.disk_image, self.selected) {
                    (None, Some(i)) => {
                        let (tape, starts) = t64_tape(&self.image);
                        let next = starts.get(i + 1).copied().unwrap_or(tape.pulses.len());
                        Some((tape, self.file.clone(), next))
                    }
                    _ => None,
                };
                Outcome::Run { prg, disk, tape }
            }
            Some(prg) if load => Outcome::Load(prg),
            _ if modal.should_close() => Outcome::Cancel,
            _ => Outcome::Open,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use c64_core::image::Program;

    fn picker() -> ProgramPicker {
        let program = |name: &str, prg: Result<Vec<u8>, String>| Program {
            name: name.into(),
            raw_name: name.as_bytes().to_vec(),
            blocks: 1,
            prg,
        };
        ProgramPicker::new(
            "test.d64".into(),
            Image {
                title: "TEST".into(),
                programs: vec![
                    program("-----", Err("no data".into())),
                    program("FIRST", Ok(vec![1, 8, 1])),
                    program("-----", Err("no data".into())),
                    program("SECOND", Ok(vec![1, 8, 2])),
                ],
            },
            Some(vec![0; 174_848]),
        )
    }

    fn press(picker: &mut ProgramPicker, ctx: &egui::Context, key: Key) -> Outcome {
        let mut outcome = Outcome::Open;
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| outcome = picker.show(ui.ctx(), true));
        output.textures_delta.clear();
        outcome
    }

    #[test]
    fn keyboard_choice_skips_unreadable_programs() {
        let ctx = egui::Context::default();
        let mut p = picker();
        assert_eq!(p.selected, Some(1));
        assert!(matches!(press(&mut p, &ctx, Key::ArrowUp), Outcome::Open));
        assert_eq!(p.selected, Some(1));
        press(&mut p, &ctx, Key::ArrowDown);
        assert_eq!(p.selected, Some(3));
        match press(&mut p, &ctx, Key::Enter) {
            Outcome::Run { prg, disk, .. } => {
                assert_eq!(prg, [1, 8, 2]);
                let disk = disk.expect("from the disk");
                assert_eq!(disk.file, b"SECOND");
                assert_eq!(disk.disk_name, "test.d64");
            }
            _ => panic!("the program should run"),
        }
        assert!(matches!(press(&mut p, &ctx, Key::Escape), Outcome::Cancel));
    }
}
