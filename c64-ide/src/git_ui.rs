//! Git panel: current branch, changed files, index, commit, push.
//!
//! Also keeps the repository state used by the project tree (changed or new
//! files) and the editor (branch version for the gutter).
//!
//! The repository is read in threads: starting `git` takes milliseconds, much
//! more on a large repository, and the interface must not wait for it.

use crate::icons::{Symbol, symbol_button};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use c64_i18n::tr;
use egui::{Align, Color32, Layout, RichText, Ui};

use crate::git::{Change, Repo, Status};

/// Time between two reads of the repository state, to follow what is done
/// outside the IDE (terminal…), in seconds.
const REFRESH_EVERY: f64 = 3.0;

/// What the panel asks of the application.
pub enum GitEvent {
    /// Message for the status bar (text, error).
    Status(String, bool),
    OpenFile(PathBuf),
    SaveAll,
    /// Versions of files in the last commit of the branch, asked with
    /// [`GitView::request_bases`]; `None`: not in the commit.
    Bases(Vec<(PathBuf, Option<String>)>),
}

/// Work done in a thread, at most one at a time.
struct Job<T>(Option<Receiver<T>>);

impl<T> Default for Job<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Send + 'static> Job<T> {
    fn start(&mut self, ctx: &egui::Context, work: impl FnOnce() -> T + Send + 'static) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            // Nobody listens any more if the project was closed.
            let _ = tx.send(work());
            ctx.request_repaint();
        });
        self.0 = Some(rx);
    }

    fn running(&self) -> bool {
        self.0.is_some()
    }

    /// The result, once.
    fn poll(&mut self) -> Option<T> {
        let result = self.0.as_ref()?.try_recv();
        if !matches!(result, Err(TryRecvError::Empty)) {
            self.0 = None;
        }
        result.ok()
    }
}

/// What a read of the repository gives.
#[derive(Default)]
struct State {
    repo: Option<Repo>,
    /// git not found, or unreadable state.
    error: Option<String>,
    status: Status,
    branches: Vec<String>,
    /// Change of each changed file of the project.
    files: HashMap<PathBuf, Change>,
    /// Folders that hold changed files.
    dirs: HashSet<PathBuf>,
}

impl State {
    /// Runs git several times: never on the interface thread.
    fn read(root: &Path) -> Self {
        let mut state = Self::default();
        let repo = match Repo::discover(root) {
            Ok(Some(repo)) => repo,
            Ok(None) => return state,
            Err(e) => {
                state.error = Some(e);
                return state;
            }
        };
        match repo.status() {
            Ok(status) => {
                state.status = status;
                state.branches = repo.branches().unwrap_or_default();
            }
            Err(e) => state.error = Some(e),
        }
        state.repo = Some(repo);
        for e in &state.status.entries {
            state.files.insert(e.path.clone(), e.change());
            let mut dir = e.path.parent();
            while let Some(d) = dir.filter(|d| d.starts_with(root) && *d != root) {
                state.dirs.insert(d.to_path_buf());
                dir = d.parent();
            }
        }
        state
    }
}

#[derive(Default)]
pub struct GitView {
    /// Folder of the open project.
    root: Option<PathBuf>,
    state: State,
    /// The state was read since the project was opened.
    known: bool,
    reading: Job<State>,
    /// Files whose branch version is asked for.
    bases_wanted: Vec<PathBuf>,
    reading_bases: Job<Vec<(PathBuf, Option<String>)>>,
    message: String,
    /// Name of the branch to create, when the field is open.
    new_branch: Option<String>,
    /// Give focus to the branch name field on the next frame.
    focus_new_branch: bool,
    push: Job<Result<String, String>>,
    /// When the state was last read.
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
        // The reads in progress for the former project are dropped with it.
        *self = Self {
            root: root.map(Path::to_path_buf),
            refresh_wanted: true,
            ..Default::default()
        };
    }

    /// Read the state again (file saved, created…). A read in progress may
    /// have missed the change: another one follows it.
    pub fn request_refresh(&mut self) {
        self.refresh_wanted = true;
    }

    /// Reads the version of files in the last commit of the branch, given by
    /// [`GitEvent::Bases`].
    pub fn request_bases(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        self.bases_wanted.extend(paths);
    }

    /// Start of a frame: takes what the threads have read.
    pub fn tick(&mut self, now: f64, events: &mut Vec<GitEvent>) {
        if let Some(result) = self.push.poll() {
            match result {
                Ok(msg) => events.push(GitEvent::Status(msg, false)),
                Err(e) => events.push(GitEvent::Status(
                    tr!("Push refused: {error}", error = e),
                    true,
                )),
            }
            self.refresh_wanted = true;
        }
        if let Some(bases) = self.reading_bases.poll() {
            events.push(GitEvent::Bases(bases));
        }
        if let Some(state) = self.reading.poll() {
            self.last_refresh = now;
            self.take_state(state);
        }
    }

    fn take_state(&mut self, state: State) {
        self.known = true;
        self.state = state;
        if self.state.error.is_some() {
            return;
        }
        let status = &self.state.status;
        let head = (status.head.clone(), status.branch.clone());
        if self.head_seen.as_ref() != Some(&head) {
            self.head_changed |= self.head_seen.is_some();
            self.head_seen = Some(head);
        }
    }

    /// End of a frame: starts the reads asked for, or due.
    pub fn start_reads(&mut self, ctx: &egui::Context, now: f64) {
        let Some(root) = &self.root else {
            self.bases_wanted.clear();
            return;
        };
        if !self.reading.running()
            && (self.refresh_wanted || now - self.last_refresh > REFRESH_EVERY)
        {
            self.refresh_wanted = false;
            let root = root.clone();
            self.reading.start(ctx, move || State::read(&root));
        }
        if !self.reading_bases.running() && !self.bases_wanted.is_empty() {
            let paths = std::mem::take(&mut self.bases_wanted);
            let (repo, root) = (self.state.repo.clone(), root.clone());
            self.reading_bases.start(ctx, move || {
                let repo = repo.or_else(|| Repo::discover(&root).ok().flatten());
                paths
                    .into_iter()
                    .map(|path| {
                        let text = repo.as_ref().and_then(|r| r.head_text(&path));
                        (path, text)
                    })
                    .collect()
            });
        }
    }

    /// True once after a change of commit or branch: files may have changed
    /// on disk, and so may the gutter's reference version.
    pub fn take_head_changed(&mut self) -> bool {
        std::mem::take(&mut self.head_changed)
    }

    pub fn file_change(&self, path: &Path) -> Option<Change> {
        self.state.files.get(path).copied()
    }

    /// True if the project is in a Git repository.
    pub fn has_repo(&self) -> bool {
        self.state.repo.is_some()
    }

    pub fn dir_changed(&self, path: &Path) -> bool {
        self.state.dirs.contains(path)
    }

    /// Badge on the panel icon: changed files, push in progress.
    pub fn badge(&self) -> Option<Color32> {
        if self.push.running() {
            Some(Color32::from_rgb(0x50, 0x90, 0xe0))
        } else if !self.state.status.entries.is_empty() {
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
        self.request_refresh();
    }

    pub fn ui(&mut self, ui: &mut Ui, unsaved: bool, events: &mut Vec<GitEvent>) {
        let Some(root) = self.root.clone() else {
            ui.label(RichText::new(tr!("No project open.")).weak());
            return;
        };
        if !self.known {
            ui.spinner();
            return;
        }
        if let Some(e) = &self.state.error {
            ui.label(RichText::new(e).color(ui.visuals().error_fg_color));
            if self.state.repo.is_none() {
                return;
            }
        }
        let Some(repo) = self.state.repo.clone() else {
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
            let current = self.state.status.branch.clone();
            let shown = current
                .clone()
                .unwrap_or_else(|| tr!("(detached HEAD)").into());
            let mut target = None;
            ui.add_enabled_ui(!unsaved, |ui| {
                egui::ComboBox::from_id_salt("git-branch")
                    .selected_text((crate::icons::symbol(ui, Symbol::Branch), shown))
                    .show_ui(ui, |ui| {
                        if self.state.branches.is_empty() {
                            ui.label(RichText::new(tr!("No other branch")).weak());
                        }
                        for b in &self.state.branches {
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
                if result.is_ok() {
                    // The files are already those of the other branch: the tabs
                    // follow in this frame, without waiting for the next read,
                    // which has nothing more to announce.
                    self.head_changed = true;
                    self.head_seen = None;
                }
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
                    self.request_refresh();
                }
                if self.push.running() {
                    ui.spinner();
                } else if ui
                    .button((crate::icons::symbol(ui, Symbol::ArrowUp), tr!("Push")))
                    .on_hover_text(match &self.state.status.upstream {
                        Some(u) => tr!("Push the commits to {upstream}", upstream = u),
                        None => {
                            tr!("Push the branch to the remote repository (origin) and track it")
                                .to_owned()
                        }
                    })
                    .clicked()
                {
                    match repo.push_command(&self.state.status) {
                        Ok(job) => {
                            events.push(GitEvent::Status(format!("{}…", job.describe()), false));
                            self.push.start(ui.ctx(), move || job.run());
                        }
                        Err(e) => events.push(GitEvent::Status(e, true)),
                    }
                }
                let st = &self.state.status;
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
        let staged = self.state.status.staged().count();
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
        let staged: Vec<_> = self.state.status.staged().cloned().collect();
        let unstaged: Vec<_> = self.state.status.unstaged().cloned().collect();
        let has_head = self.state.status.head.is_some();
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
                Ok(_) => self.request_refresh(),
                Err(e) => self.report(events, Err(e)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::setup;
    use std::time::{Duration, Instant};

    /// Frames until `done`, or a failure after a while.
    fn frames(view: &mut GitView, now: f64, mut done: impl FnMut(&GitView, &[GitEvent]) -> bool) {
        let ctx = egui::Context::default();
        let start = Instant::now();
        let mut events = Vec::new();
        loop {
            view.tick(now, &mut events);
            if done(view, &events) {
                return;
            }
            view.start_reads(&ctx, now);
            assert!(start.elapsed() < Duration::from_secs(20), "nothing read");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn idle(view: &GitView) -> bool {
        view.known && !view.refresh_wanted && !view.reading.running()
    }

    #[test]
    fn the_state_is_read_in_a_thread_and_followed() {
        let Some((tmp, repo)) = setup() else { return };
        let file = tmp.0.join("src/a.asm");
        std::fs::create_dir(tmp.0.join("src")).unwrap();
        std::fs::write(&file, "one\n").unwrap();
        repo.stage_all().unwrap();
        repo.commit("first").unwrap();

        let mut view = GitView::default();
        view.set_project(Some(&tmp.0));
        assert!(!view.has_repo(), "not read yet");
        frames(&mut view, 0.0, |v, _| idle(v));
        assert!(view.has_repo() && view.file_change(&file).is_none());
        assert!(!view.take_head_changed(), "first read: nothing changed");

        // A request made during a read starts another one after it.
        view.request_refresh();
        view.start_reads(&egui::Context::default(), 0.0);
        assert!(view.reading.running() && !view.refresh_wanted);
        std::fs::write(&file, "two\n").unwrap();
        view.request_refresh();
        view.start_reads(&egui::Context::default(), 0.0);
        assert!(view.refresh_wanted, "one read at a time");
        frames(&mut view, 0.0, |v, _| idle(v));
        assert_eq!(view.file_change(&file), Some(Change::Modified));
        assert!(view.dir_changed(&tmp.0.join("src")));

        // The gutter compares with the commit, not with the disk.
        let new = tmp.0.join("new.asm");
        view.request_bases([file.clone(), new.clone()]);
        frames(&mut view, 0.0, |_, events| {
            events.iter().any(|e| match e {
                GitEvent::Bases(b) => {
                    assert_eq!(
                        b[..],
                        [(file.clone(), Some("one\n".into())), (new.clone(), None)]
                    );
                    true
                }
                _ => false,
            })
        });

        // Commit made outside, seen at the periodic read, announced once.
        repo.stage_all().unwrap();
        repo.commit("second").unwrap();
        frames(&mut view, REFRESH_EVERY + 1.0, |v, _| v.head_changed);
        assert!(view.take_head_changed() && !view.take_head_changed());
        assert_eq!(view.file_change(&file), None);
    }

    #[test]
    fn what_was_read_for_a_closed_project_is_dropped() {
        let Some((tmp, _)) = setup() else { return };
        std::fs::write(tmp.0.join("a.asm"), "x").unwrap();
        let ctx = egui::Context::default();
        let mut view = GitView::default();
        view.set_project(Some(&tmp.0));
        view.request_bases([tmp.0.join("a.asm")]);
        view.start_reads(&ctx, 0.0);
        assert!(view.reading.running() && view.reading_bases.running());
        view.set_project(None);
        std::thread::sleep(Duration::from_millis(100));
        let mut events = Vec::new();
        view.tick(0.0, &mut events);
        view.start_reads(&ctx, 100.0);
        assert!(events.is_empty() && !view.known && !view.has_repo());
        assert!(!view.reading.running(), "nothing to read without a project");
    }
}
