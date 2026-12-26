//! Background build with the assembler of the project, and the output panel.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use crate::build_marks::FileMarks;
use c64_toolchain::package::Packaging;
use c64_toolchain::{Assembler, BuildOutput, Severity};
use egui::{RichText, Ui};

use c64_i18n::{tr, tr_noop};

const NO_BUILD_YET: &str = tr_noop!("No build. Use Project ▸ Build (F7) or Build and run (F5).");

/// End of a build, with its errors and warnings placed in the sources.
type Outcome = (Result<BuildOutput, String>, Vec<Arc<FileMarks>>);

/// Build started, not finished yet.
struct Job {
    rx: Receiver<Outcome>,
    source: PathBuf,
    run_after: bool,
    started: Instant,
}

/// Finished build, ready to run.
pub struct Finished {
    pub prg: Option<PathBuf>,
    /// Line ↔ address mapping (successful build).
    pub debug: Option<c64_toolchain::DebugInfo>,
    /// Symbols from the `.sym` file (successful build).
    pub symbols: Vec<c64_toolchain::Symbol>,
    /// Errors and warnings to show in the editor.
    pub marks: Vec<Arc<FileMarks>>,
    pub run_after: bool,
}

pub struct CompilePanel {
    job: Option<Job>,
    result: Option<Result<BuildOutput, String>>,
    source: Option<PathBuf>,
    duration: Duration,
    show_log: bool,
}

impl CompilePanel {
    pub fn new() -> Self {
        Self {
            job: None,
            result: None,
            source: None,
            duration: Duration::ZERO,
            show_log: false,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.job.is_some()
    }

    /// Runs the assembler on `source` with the preprocessor symbols
    /// `defines`, then makes the media of `packaging`; the output goes to
    /// `out_dir`.
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        &mut self,
        assembler: Assembler,
        source: PathBuf,
        defines: Vec<String>,
        out_dir: PathBuf,
        packaging: Packaging,
        run_after: bool,
        ctx: &egui::Context,
    ) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let src = source.clone();
        std::thread::Builder::new()
            .name("assembler".into())
            .spawn(move || {
                packaging.remove_old(&src, &out_dir);
                let mut result = assembler.assemble_with(&src, &out_dir, &defines);
                if let Ok(output) = &mut result {
                    packaging.apply(output);
                }
                let marks = result
                    .as_ref()
                    .map(|b| crate::build_marks::collect(&b.diagnostics))
                    .unwrap_or_default();
                let _ = tx.send((result, marks));
                ctx.request_repaint();
            })
            .expect("spawning the build thread");
        self.job = Some(Job {
            rx,
            source,
            run_after,
            started: Instant::now(),
        });
    }

    /// To call every frame: returns the build that just finished.
    pub fn poll(&mut self) -> Option<Finished> {
        let job = self.job.as_ref()?;
        let (result, marks) = match job.rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => {
                let error = tr!("The build was interrupted.").to_owned();
                (Err(error), Vec::new())
            }
        };
        let job = self.job.take().unwrap();
        self.duration = job.started.elapsed();
        self.source = Some(job.source);
        let prg = result.as_ref().ok().and_then(|b| b.prg.clone());
        let debug = result.as_ref().ok().and_then(|b| b.debug.clone());
        let symbols = result
            .as_ref()
            .map(|b| b.symbols.clone())
            .unwrap_or_default();
        self.result = Some(result);
        Some(Finished {
            prg,
            debug,
            symbols,
            marks,
            run_after: job.run_after,
        })
    }

    /// Status bar message for the last build.
    pub fn summary(&self) -> Option<(String, bool)> {
        Some(match self.result.as_ref()? {
            Err(e) => (e.clone(), true),
            Ok(b) if b.success => {
                let seconds = format!("{:.2}", self.duration.as_secs_f32());
                let text = match b.diagnostics.len() {
                    0 => tr!("Build succeeded in {seconds} s.", seconds = seconds),
                    // On success, there are only warnings.
                    n => tr!(
                        "Build succeeded in {seconds} s, {n} warning(s).",
                        seconds = seconds,
                        n = n
                    ),
                };
                (text, false)
            }
            Ok(b) => {
                let n = b
                    .diagnostics
                    .iter()
                    .filter(|d| d.severity == Severity::Error)
                    .count();
                (tr!("Build failed: {n} error(s).", n = n), true)
            }
        })
    }

    /// The panel; returns the location of a clicked error.
    pub fn ui(&mut self, ui: &mut Ui, root: Option<&Path>) -> Option<(PathBuf, usize, usize)> {
        let mut goto = None;
        ui.horizontal(|ui| {
            if let Some(job) = &self.job {
                ui.spinner();
                ui.label(tr!("Building {file}…", file = rel(&job.source, root)));
            } else if let Some((msg, is_error)) = self.summary() {
                let color = if is_error {
                    ui.visuals().error_fg_color
                } else {
                    crate::theme::success_color()
                };
                ui.label(RichText::new(msg).color(color));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.toggle_value(&mut self.show_log, tr!("Assembler log"));
            });
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("compile-output")
            .auto_shrink(false)
            .stick_to_bottom(true)
            .show(ui, |ui| match &self.result {
                None => {
                    ui.label(RichText::new(c64_i18n::translate(NO_BUILD_YET)).weak());
                }
                Some(Err(e)) => {
                    ui.label(RichText::new(e).color(ui.visuals().error_fg_color));
                }
                Some(Ok(build)) => {
                    for d in &build.diagnostics {
                        let color = match d.severity {
                            Severity::Error => ui.visuals().error_fg_color,
                            Severity::Warning => ui.visuals().warn_fg_color,
                        };
                        let kind = match d.severity {
                            Severity::Error => tr!("Error"),
                            Severity::Warning => tr!("Warning"),
                        };
                        let place = d
                            .file
                            .as_ref()
                            .map(|f| format!("{}:{}:{}  ", rel(f, root), d.line, d.column))
                            .unwrap_or_default();
                        let text = RichText::new(tr!(
                            "{place}{kind}: {message}",
                            place = place,
                            kind = kind,
                            message = d.message
                        ))
                        .monospace()
                        .color(color);
                        if let Some(file) = &d.file {
                            let r = ui
                                .add(egui::Label::new(text).sense(egui::Sense::click()))
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(tr!("Open the file at this line"));
                            if r.clicked() {
                                goto = Some((file.clone(), d.line, d.column));
                            }
                        } else {
                            ui.label(text);
                        }
                    }
                    if build.success
                        && let Some(prg) = &build.prg
                    {
                        ui.label(
                            RichText::new(tr!(
                                "PRG: {path}  ({count} symbols)",
                                path = rel(prg, root),
                                count = build.symbols.len()
                            ))
                            .monospace(),
                        );
                    }
                    for package in &build.packages {
                        let mut text = tr!(
                            "{medium}: {path}",
                            medium = package.medium.name(),
                            path = rel(&package.path, root)
                        );
                        if !package.commands.is_empty() {
                            text.push_str(&format!("  ({})", package.commands));
                        }
                        ui.label(RichText::new(text).monospace());
                    }
                    if self.show_log {
                        ui.separator();
                        ui.label(RichText::new(&build.log).monospace().small());
                    }
                }
            });
        goto
    }
}

fn rel(path: &Path, root: Option<&Path>) -> String {
    root.and_then(|r| path.strip_prefix(r).ok())
        .unwrap_or(path)
        .display()
        .to_string()
}
