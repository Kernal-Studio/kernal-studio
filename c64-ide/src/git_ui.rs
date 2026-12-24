//! Git panel: current branch, changed files, index, commit, push.
//!
//! Also keeps the repository state used by the project tree (changed or new
//! files) and the editor (branch version for the gutter).

use crate::icons::{Symbol, symbol_button};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use c64_i18n::tr;
use egui::{Align, Color32, Layout, RichText, Ui};

use crate::git::{Change, Repo, Status};

/// Interval between reads of the repository state, to follow what is done
/// outside the IDE (terminal…), in seconds.
const REFRESH_EVERY: f64 = 3.0;

/// What the panel asks of the application.
pub enum GitEvent {
    /// Message for the status bar (text, error).
    Status(String, bool),
    OpenFile(PathBuf),
    SaveAll,
}

#[derive(Default)]
pub struct GitView {
    /// Folder of the open project.
    root: Option<PathBuf>,
    repo: Option<Repo>,
    /// git not found, or unreadable state.
    error: Option<String>,
    status: Status,
    branches: Vec<String>,
    /// Change of each changed file of the project.
    files: HashMap<PathBuf, Change>,
    /// Folders that hold changed files.
    dirs: HashSet<PathBuf>,
    message: String,
    /// Name of the branch to create, when the field is open.
    new_branch: Option<String>,
    /// Give focus to the branch name field on the next frame.
    focus_new_branch: bool,
    push: Option<Receiver<Result<String, String>>>,
    last_refresh: f64,
    refresh_wanted: bool,
    /// HEAD (commit, branch) at the last read.
    head_seen: Option<(Option<String>, Option<String>)>,
    head_changed: bool,
}

/// Colour of a Git state, readable on the current palette.
pub fn change_color(change: Change) -> Color32 {
    use crate::theme;
    match change {
        Change::Modified | Change::Renamed => theme::warning_color(),
        Change::Added | Change::Untracked => theme::success_color(),
        Change::Deleted | Change::Conflict => theme::error_color(),
    }
}

impl GitView {
    /// Project opened (or closed): looks for its repository.
    pub fn set_project(&mut self, root: Option<&Path>) {
        *self = Self {
            root: root.map(Path::to_path_buf),
            ..Default::default()
        };
        self.refresh();
    }

    /// Read the state again on the next frame (file saved, created…).
    pub fn request_refresh(&mut self) {
        self.refresh_wanted = true;
    }

    fn refresh(&mut self) {
        self.refresh_wanted = false;
        self.files.clear();
        self.dirs.clear();
        let Some(root) = &self.root else {
            self.repo = None;
            return;
        };
        match Repo::discover(root) {
            Ok(repo) => {
                self.repo = repo;
                self.error = None;
            }
            Err(e) => {
                self.repo = None;
                self.error = Some(e);
            }
        }
        let Some(repo) = &self.repo else {
            self.status = Status::default();
            return;
        };
        match repo.status() {
            Ok(st) => self.status = st,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        }
        self.branches = repo.branches().unwrap_or_default();
        for e in &self.status.entries {
            self.files.insert(e.path.clone(), e.change());
            let mut dir = e.path.parent();
            while let Some(d) = dir.filter(|d| d.starts_with(root) && *d != root) {
                self.dirs.insert(d.to_path_buf());
                dir = d.parent();
            }
        }
        let head = (self.status.head.clone(), self.status.branch.clone());
        if self.head_seen.as_ref() != Some(&head) {
            self.head_changed = self.head_seen.is_some();
            self.head_seen = Some(head);
        }
    }

    /// Every frame: read again if asked or periodic, end of a push.
    pub fn tick(&mut self, now: f64, events: &mut Vec<GitEvent>) {
        if let Some(rx) = &self.push
            && let Ok(result) = rx.try_recv()
        {
            self.push = None;
            match result {
                Ok(msg) => events.push(GitEvent::Status(msg, false)),
                Err(e) => events.push(GitEvent::Status(
                    tr!("Push refused: {error}", error = e),
                    true,
                )),
            }
            self.refresh_wanted = true;
        }
        if self.root.is_some() && (self.refresh_wanted || now - self.last_refresh > REFRESH_EVERY) {
            self.last_refresh = now;
            self.refresh();
        }
    }

    /// True once after a change of commit or branch: files may have changed
    /// on disk, and so may the gutter's reference version.
    pub fn take_head_changed(&mut self) -> bool {
        std::mem::take(&mut self.head_changed)
    }

    pub fn file_change(&self, path: &Path) -> Option<Change> {
        self.files.get(path).copied()
    }

    /// True if the project is in a Git repository.
    pub fn has_repo(&self) -> bool {
        self.repo.is_some()
    }

    pub fn dir_changed(&self, path: &Path) -> bool {
        self.dirs.contains(path)
    }

    /// Version of a file in the last commit of the branch.
    pub fn head_text(&self, path: &Path) -> Option<String> {
        let repo = self.repo.as_ref()?;
        self.status.head.as_ref()?;
        repo.head_text(path)
    }

    /// Badge on the panel icon: changed files, push in progress.
    pub fn badge(&self) -> Option<Color32> {
        if self.push.is_some() {
            Some(Color32::from_rgb(0x50, 0x90, 0xe0))
        } else if !self.status.entries.is_empty() {
            Some(change_color(Change::Modified))
        } else {
            None
        }
    }

    fn report(&mut self, events: &mut Vec<GitEvent>, result: Result<String, String>) {
        match result {
            Ok(msg) => events.push(GitEvent::Status(msg, false)),
            Err(e) => events.push(GitEvent::Status(e, true)),
        }
        self.refresh();
    }

    pub fn ui(&mut self, ui: &mut Ui, unsaved: bool, events: &mut Vec<GitEvent>) {
        let Some(root) = self.root.clone() else {
            ui.label(RichText::new(tr!("No project open.")).weak());
            return;
        };
        if let Some(e) = &self.error {
            ui.label(RichText::new(e).color(ui.visuals().error_fg_color));
            if self.repo.is_none() {
                return;
            }
        }
        let Some(repo) = self.repo.clone() else {
            ui.label(tr!("This project is not in a Git repository."));
            ui.add_space(4.0);
            if ui
                .button(tr!("Initialise a Git repository"))
                .on_hover_text(tr!(
                    "Creates a Git repository in the project folder, with a .gitignore file \
                     that excludes build/"
                ))
                .clicked()
            {
                let result = Repo::init(&root).map(|_| tr!("Git repository created.").to_owned());
                self.report(events, result);
            }
            return;
        };

        self.branch_bar(ui, &repo, unsaved, events);
        ui.separator();
        self.commit_box(ui, &repo, unsaved, events);
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("git-files")
            .auto_shrink(false)
            .show(ui, |ui| self.file_lists(ui, &repo, &root, events));
    }

    /// Current branch (choice of another), new branch, push.
    fn branch_bar(&mut self, ui: &mut Ui, repo: &Repo, unsaved: bool, events: &mut Vec<GitEvent>) {
        ui.horizontal(|ui| {
            let current = self.status.branch.clone();
            let shown = current
                .clone()
                .unwrap_or_else(|| tr!("(detached HEAD)").into());
            let mut target = None;
            ui.add_enabled_ui(!unsaved, |ui| {
                egui::ComboBox::from_id_salt("git-branch")
                    .selected_text((crate::icons::symbol(ui, Symbol::Branch), shown))
                    .show_ui(ui, |ui| {
                        if self.branches.is_empty() {
                            ui.label(RichText::new(tr!("No other branch")).weak());
                        }
                        for b in &self.branches {
                            let here = current.as_ref() == Some(b);
                            if ui.selectable_label(here, b).clicked() && !here {
                                target = Some(b.clone());
                            }
                        }
                    })
                    .response
                    .on_hover_text(tr!("Current branch; choose another branch to switch to it"))
                    .on_disabled_hover_text(tr!(
                        "Save the changed files before switching branches"
                    ));
            });
            if let Some(b) = target {
                let result = repo
                    .switch(&b)
                    .map(|()| tr!("Switched to branch {branch}.", branch = b));
                self.report(events, result);
            }
            if ui
                .selectable_label(self.new_branch.is_some(), "+")
                .on_hover_text(tr!("New branch from the current branch"))
                .clicked()
            {
                self.new_branch = match self.new_branch {
                    Some(_) => None,
                    None => Some(String::new()),
                };
                self.focus_new_branch = self.new_branch.is_some();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if symbol_button(ui, Symbol::Refresh)
                    .on_hover_text(tr!("Refresh"))
                    .clicked()
                {
                    self.refresh();
                }
                if self.push.is_some() {
                    ui.spinner();
                } else if ui
                    .button((crate::icons::symbol(ui, Symbol::ArrowUp), tr!("Push")))
                    .on_hover_text(match &self.status.upstream {
                        Some(u) => tr!("Push the commits to {upstream}", upstream = u),
                        None => {
                            tr!("Push the branch to the remote repository (origin) and track it")
                                .to_owned()
                        }
                    })
                    .clicked()
                {
                    match repo.push_command(&self.status) {
                        Ok(job) => {
                            events.push(GitEvent::Status(format!("{}…", job.describe()), false));
                            let (tx, rx) = channel();
                            let ctx = ui.ctx().clone();
                            std::thread::spawn(move || {
                                let _ = tx.send(job.run());
                                ctx.request_repaint();
                            });
                            self.push = Some(rx);
                        }
                        Err(e) => events.push(GitEvent::Status(e, true)),
                    }
                }
                let st = &self.status;
                if st.upstream.is_some() && (st.ahead > 0 || st.behind > 0) {
                    let atoms = (
                        crate::icons::symbol(ui, Symbol::ArrowUp),
                        st.ahead.to_string(),
                        crate::icons::symbol(ui, Symbol::ArrowDown),
                        st.behind.to_string(),
                    );
                    ui.add(egui::WidgetAtom::new(atoms)).on_hover_text(tr!(
                        "{ahead} commit(s) to push, {behind} commit(s) to pull",
                        ahead = st.ahead,
                        behind = st.behind
                    ));
                }
            });
        });
        if let Some(name) = &mut self.new_branch {
            let mut create = false;
            let mut cancel = false;
            ui.horizontal(|ui| {
                let field = ui.add(
                    egui::TextEdit::singleline(name)
                        .hint_text(tr!("branch-name"))
                        .desired_width(ui.available_width() - 70.0),
                );
                if std::mem::take(&mut self.focus_new_branch) {
                    field.request_focus();
                }
                if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    cancel = true;
                }
                if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    create = true;
                }
                create |= ui
                    .add_enabled(!name.trim().is_empty(), egui::Button::new(tr!("Create")))
                    .clicked();
            });
            if cancel {
                self.new_branch = None;
            } else if create {
                let name = name.trim().to_owned();
                match repo.create_branch(&name) {
                    Ok(()) => {
                        self.new_branch = None;
                        self.report(events, Ok(tr!("Branch {name} created.", name = name)));
                    }
                    Err(e) => events.push(GitEvent::Status(e, true)),
                }
            }
        }
    }

    fn commit_box(&mut self, ui: &mut Ui, repo: &Repo, unsaved: bool, events: &mut Vec<GitEvent>) {
        ui.add(
            egui::TextEdit::multiline(&mut self.message)
                .hint_text(tr!("Commit message"))
                .desired_rows(2)
                .desired_width(f32::INFINITY),
        );
        let staged = self.status.staged().count();
        ui.horizontal(|ui| {
            let ok = staged > 0 && !self.message.trim().is_empty();
            let hint = if staged == 0 {
                tr!("Add files (+) to the changes to commit first")
            } else if self.message.trim().is_empty() {
                tr!("Enter a commit message")
            } else {
                tr!("Records the staged changes in the branch")
            };
            if ui
                .add_enabled(
                    ok,
                    egui::Button::new((
                        crate::icons::symbol(ui, Symbol::Check),
                        tr!("Commit ({count})", count = staged),
                    )),
                )
                .on_hover_text(hint)
                .on_disabled_hover_text(hint)
                .clicked()
            {
                match repo.commit(&self.message) {
                    Ok(summary) => {
                        self.message.clear();
                        self.report(events, Ok(tr!("Commit: {summary}", summary = summary)));
                    }
                    Err(e) => events.push(GitEvent::Status(e, true)),
                }
            }
            if unsaved
                && ui
                    .small_button(tr!("Save all"))
                    .on_hover_text(tr!(
                        "Some open files are not saved. Their changes will not be included in \
                         the commit."
                    ))
                    .clicked()
            {
                events.push(GitEvent::SaveAll);
            }
        });
    }

    fn file_lists(&mut self, ui: &mut Ui, repo: &Repo, root: &Path, events: &mut Vec<GitEvent>) {
        let staged: Vec<_> = self.status.staged().cloned().collect();
        let unstaged: Vec<_> = self.status.unstaged().cloned().collect();
        let has_head = self.status.head.is_some();
        let mut result = None;

        let mut section = |ui: &mut Ui,
                           title: &str,
                           entries: &[crate::git::Entry],
                           staged_side: bool,
                           result: &mut Option<Result<String, String>>| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{title} ({})", entries.len())).strong());
                if entries.is_empty() {
                    return;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (symbol, hint) = if staged_side {
                        (Symbol::Minus, tr!("Remove all files from the commit"))
                    } else {
                        (Symbol::Plus, tr!("Add all files to the commit"))
                    };
                    let button = egui::Button::new((crate::icons::symbol(ui, symbol), tr!("all")))
                        .frame_when_inactive(false);
                    if ui.add(button).on_hover_text(hint).clicked() {
                        *result = Some(if staged_side {
                            let paths: Vec<_> = entries.iter().map(|e| e.path.clone()).collect();
                            repo.unstage(&paths, has_head).map(|()| String::new())
                        } else {
                            repo.stage_all().map(|()| String::new())
                        });
                    }
                });
            });
            for e in entries {
                let change = if staged_side { e.staged } else { e.unstaged };
                let Some(change) = change else { continue };
                let rel = e.path.strip_prefix(root).unwrap_or(&e.path);
                ui.horizontal(|ui| {
                    let (symbol, hint) = if staged_side {
                        (Symbol::Minus, tr!("Remove from the commit"))
                    } else {
                        (Symbol::Plus, tr!("Add to the commit"))
                    };
                    if symbol_button(ui, symbol).on_hover_text(hint).clicked() {
                        let paths = [e.path.clone()];
                        *result = Some(
                            if staged_side {
                                repo.unstage(&paths, has_head)
                            } else {
                                repo.stage(&paths)
                            }
                            .map(|()| String::new()),
                        );
                    }
                    ui.label(
                        RichText::new(change.letter())
                            .monospace()
                            .color(change_color(change)),
                    )
                    .on_hover_text(change.label());
                    let name = RichText::new(rel.display().to_string()).color(change_color(change));
                    let name = if change == Change::Deleted {
                        name.strikethrough()
                    } else {
                        name
                    };
                    let r = ui.add(egui::Label::new(name).sense(egui::Sense::click()));
                    if change != Change::Deleted && r.on_hover_text(tr!("Open")).clicked() {
                        events.push(GitEvent::OpenFile(e.path.clone()));
                    }
                });
            }
        };
        section(ui, tr!("Changes to commit"), &staged, true, &mut result);
        ui.add_space(6.0);
        section(ui, tr!("Changes"), &unstaged, false, &mut result);
        if staged.is_empty() && unstaged.is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new(tr!("No changes since the last commit.")).weak());
        }
        if let Some(r) = result {
            match r {
                Ok(_) => self.refresh(),
                Err(e) => self.report(events, Err(e)),
            }
        }
    }
}
