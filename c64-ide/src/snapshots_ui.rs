//! Snapshots panel (decision 0014): the snapshots kept with the project, in
//! `.c64/snapshots/`, with a thumbnail of the screen.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use c64_i18n::tr;
use egui::{RichText, Ui};

use crate::emu_ui::SNAPSHOT_EXT;
use crate::icons::{self, Symbol};

/// Folder of the snapshots of a project.
pub fn folder(project_root: &Path) -> PathBuf {
    project_root.join(crate::project_dir::DIR).join("snapshots")
}

/// Time between two readings of the folder.
const RESCAN: Duration = Duration::from_secs(2);
/// Size of a thumbnail in the list.
const THUMB: egui::Vec2 = egui::vec2(96.0, 68.0);

struct Entry {
    path: PathBuf,
    name: String,
    /// Quick slot this file holds, if it is one.
    slot: Option<usize>,
    modified: SystemTime,
    cycles: Option<u64>,
    thumb: Option<egui::TextureHandle>,
}

/// What the panel asks the application to do.
pub enum Request {
    /// Take a snapshot into this file.
    Take(PathBuf),
    /// Restore this snapshot file.
    Restore(PathBuf),
}

#[derive(Default)]
pub struct SnapshotsView {
    dir: Option<PathBuf>,
    entries: Vec<Entry>,
    scanned: Option<Instant>,
    name: String,
    renaming: Option<(PathBuf, String)>,
    error: Option<String>,
}

/// Quick slot held by a file named `slot-N`.
fn slot_of(name: &str) -> Option<usize> {
    let n = name.strip_prefix("slot-")?.parse::<usize>().ok()?;
    (n < crate::rewind::SLOTS).then_some(n)
}

/// A name a snapshot can be given: an error if not.
fn check_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        Err(tr!("Enter a name for the snapshot."))
    } else if name.contains(['/', '\\', ':']) || name.starts_with('.') {
        Err(tr!(
            "A snapshot name cannot contain / \\ : or start with a dot."
        ))
    } else if slot_of(name).is_some() {
        Err(tr!("This name is reserved for the quick slots."))
    } else {
        Ok(())
    }
}

impl SnapshotsView {
    fn file(&self, name: &str) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join(format!("{name}.{SNAPSHOT_EXT}")))
    }

    /// Reads the folder again soon (a snapshot is being written).
    fn rescan_soon(&mut self) {
        self.scanned = Instant::now().checked_sub(RESCAN - Duration::from_millis(300));
    }

    fn rescan(&mut self, ctx: &egui::Context) {
        self.scanned = Some(Instant::now());
        let Some(dir) = &self.dir else {
            self.entries.clear();
            return;
        };
        let mut old = std::mem::take(&mut self.entries);
        let Ok(list) = std::fs::read_dir(dir) else {
            return;
        };
        for item in list.flatten() {
            let path = item.path();
            if path.extension().and_then(|e| e.to_str()) != Some(SNAPSHOT_EXT) {
                continue;
            }
            let Some(name) = path.file_stem().and_then(|n| n.to_str()).map(str::to_owned) else {
                continue;
            };
            let modified = item
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            if let Some(i) = old
                .iter()
                .position(|e| e.path == path && e.modified == modified)
            {
                self.entries.push(old.swap_remove(i));
                continue;
            }
            let cycles = std::fs::read(&path)
                .ok()
                .and_then(|d| c64_core::snapshot::cycles_of(&d));
            let thumb = std::fs::read(path.with_extension("png"))
                .ok()
                .and_then(|d| crate::help_ui::decode_png(&d))
                .map(|image| {
                    ctx.load_texture(
                        format!("snapshot:{}", path.display()),
                        image,
                        egui::TextureOptions::NEAREST,
                    )
                });
            self.entries.push(Entry {
                slot: slot_of(&name),
                path,
                name,
                modified,
                cycles,
                thumb,
            });
        }
        // Quick slots first, then the newest.
        self.entries.sort_by(|a, b| match (a.slot, b.slot) {
            (Some(x), Some(y)) => x.cmp(&y),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => b.modified.cmp(&a.modified),
        });
    }

    /// The panel. `dir`: snapshot folder of the project; `can_take`: the
    /// machine has a state to save.
    pub fn show(&mut self, ui: &mut Ui, dir: Option<PathBuf>, can_take: bool) -> Option<Request> {
        if dir != self.dir {
            self.dir = dir;
            self.scanned = None;
            self.renaming = None;
        }
        if self.scanned.is_none_or(|t| t.elapsed() >= RESCAN) {
            self.rescan(ui.ctx());
        }
        ui.ctx().request_repaint_after(RESCAN);
        if self.dir.is_none() {
            ui.label(RichText::new(tr!("Open a project to take snapshots.")).weak());
            return None;
        }
        let mut request = None;
        ui.horizontal(|ui| {
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.name)
                    .hint_text(tr!("Name of the snapshot"))
                    .desired_width(180.0),
            );
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let take = ui
                .add_enabled(can_take, egui::Button::new(tr!("Take a snapshot")))
                .on_hover_text(tr!("Saves the state of the machine in the project."))
                .on_disabled_hover_text(tr!("The C64 is not running."));
            if (take.clicked() || (enter && can_take)) && !self.name.trim().is_empty() {
                let name = self.name.trim().to_owned();
                match check_name(&name) {
                    Err(e) => self.error = Some(e.into()),
                    Ok(()) => {
                        if let Some(path) = self.file(&name) {
                            request = Some(Request::Take(path));
                            self.name.clear();
                            self.error = None;
                            self.rescan_soon();
                        }
                    }
                }
            }
        });
        if let Some(e) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        ui.separator();
        if self.entries.is_empty() {
            ui.label(RichText::new(tr!("No snapshot in this project.")).weak());
        }
        let mut delete = None;
        let mut rename = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for entry in &self.entries {
                ui.horizontal(|ui| {
                    match &entry.thumb {
                        Some(t) => {
                            ui.add(egui::Image::new(t).fit_to_exact_size(THUMB));
                        }
                        None => {
                            let (rect, _) = ui.allocate_exact_size(THUMB, egui::Sense::hover());
                            ui.painter()
                                .rect_filled(rect, 2.0, ui.visuals().faint_bg_color);
                        }
                    }
                    ui.vertical(|ui| {
                        let editing = self.renaming.as_mut().filter(|(p, _)| *p == entry.path);
                        if let Some((_, text)) = editing {
                            let edit = ui.text_edit_singleline(text);
                            if !edit.has_focus() && !edit.lost_focus() {
                                edit.request_focus();
                            }
                            if edit.lost_focus() {
                                rename = Some(ui.input(|i| i.key_pressed(egui::Key::Enter)));
                            }
                        } else {
                            let title = match entry.slot {
                                Some(n) => tr!("Quick slot {slot}", slot = n),
                                None => entry.name.clone(),
                            };
                            ui.label(RichText::new(title).strong());
                        }
                        let age = crate::rewind::age(entry.modified);
                        let detail = match entry.cycles {
                            Some(c) => tr!("{age}, cycle {cycles}", age = age, cycles = c),
                            None => tr!("{age}, unreadable", age = age),
                        };
                        ui.label(RichText::new(detail).weak());
                        ui.horizontal(|ui| {
                            if ui.button(tr!("Restore")).clicked() {
                                request = Some(Request::Restore(entry.path.clone()));
                            }
                            if entry.slot.is_none() && ui.button(tr!("Rename")).clicked() {
                                self.renaming = Some((entry.path.clone(), entry.name.clone()));
                            }
                            if icons::symbol_button(ui, Symbol::Cross)
                                .on_hover_text(tr!("Move the snapshot to the trash"))
                                .clicked()
                            {
                                delete = Some(entry.path.clone());
                            }
                        });
                    });
                });
                ui.add_space(4.0);
            }
        });
        if let Some(path) = delete {
            self.error = trash_snapshot(&path).err();
            self.scanned = None;
        }
        match rename {
            Some(true) => {
                if let Some((from, name)) = self.renaming.take() {
                    let name = name.trim().to_owned();
                    self.error = match check_name(&name) {
                        Err(e) => Some(e.into()),
                        Ok(()) => self
                            .file(&name)
                            .and_then(|to| rename_snapshot(&from, &to).err()),
                    };
                    self.scanned = None;
                }
            }
            Some(false) => self.renaming = None,
            None => {}
        }
        request
    }
}

/// Moves a snapshot and its thumbnail to the trash.
fn trash_snapshot(path: &Path) -> Result<(), String> {
    let thumb = path.with_extension("png");
    if thumb.exists() {
        let _ = trash::delete(&thumb);
    }
    trash::delete(path).map_err(|e| {
        tr!(
            "Cannot move {path} to the trash: {error}",
            path = path.display(),
            error = e
        )
    })
}

/// Renames a snapshot and its thumbnail.
fn rename_snapshot(from: &Path, to: &Path) -> Result<(), String> {
    if from == to {
        return Ok(());
    }
    if to.exists() {
        return Err(tr!("A snapshot with this name already exists.").into());
    }
    std::fs::rename(from, to).map_err(|e| {
        tr!(
            "Cannot rename {path}: {error}",
            path = from.display(),
            error = e
        )
    })?;
    let _ = std::fs::rename(from.with_extension("png"), to.with_extension("png"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_snapshots() {
        assert_eq!(slot_of("slot-3"), Some(3));
        assert_eq!(slot_of("slot-10"), None);
        assert_eq!(slot_of("level 2"), None);
        assert!(check_name("level 2").is_ok());
        assert!(check_name("").is_err());
        assert!(check_name("a/b").is_err());
        assert!(check_name(".hidden").is_err());
        assert!(check_name("slot-1").is_err());
    }

    #[test]
    fn renaming_takes_the_thumbnail_along() {
        let dir = std::env::temp_dir().join(format!("ks-snaps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.c64snap");
        std::fs::write(&a, b"x").unwrap();
        std::fs::write(dir.join("a.png"), b"y").unwrap();
        std::fs::write(dir.join("c.c64snap"), b"z").unwrap();
        rename_snapshot(&a, &dir.join("b.c64snap")).unwrap();
        assert!(dir.join("b.c64snap").exists() && dir.join("b.png").exists());
        assert!(!a.exists());
        assert!(rename_snapshot(&dir.join("b.c64snap"), &dir.join("c.c64snap")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
