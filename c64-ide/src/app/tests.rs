//! The whole application without a window: frames are run by hand, with the keys pressed, on a
//! project in a temporary folder. Neither the user's configuration nor a sound device is used
//! (`config::user_config_dir`, `EmuView::new`). What it looks like is not checked here.

use std::collections::HashMap;
use std::fs;

use super::*;
use crate::menu::{Keys, Listing};
use crate::project::tests::TempDir;

/// A small program that builds, with a definition to go to.
const MAIN: &str = "* = $c000\nstart:\n\tlda #1\n\tjsr clear\n\trts\nclear:\n\trts\n";

struct Ide {
    app: IdeApp,
    ctx: egui::Context,
    frame: eframe::Frame,
    time: f64,
    root: PathBuf,
}

impl Ide {
    /// The IDE without a project.
    fn empty(tmp: &TempDir) -> Self {
        Self::start(tmp, None)
    }

    /// The IDE on the project `game` of the folder, created if needed.
    fn with_project(tmp: &TempDir) -> Self {
        let root = tmp.0.join("game");
        if !root.exists() {
            let kind = ProjectKind::Assembler;
            Project::create(&tmp.0, "game", kind, AssemblerKind::KernalKompiler).unwrap();
            fs::write(root.join("main.asm"), MAIN).unwrap();
            for name in ["a.asm", "b.asm", "c.asm"] {
                fs::write(root.join(name), "\trts\n").unwrap();
            }
        }
        Self::start(tmp, Some(root))
    }

    fn start(tmp: &TempDir, project: Option<PathBuf>) -> Self {
        let config = tmp.0.join("c64.toml");
        if !config.exists() {
            fs::write(&config, "").unwrap();
        }
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut ide = Self {
            app: IdeApp::new(&cc, project, config),
            ctx,
            frame: eframe::Frame::_new_kittest(),
            time: 0.0,
            root: tmp.0.join("game"),
        };
        ide.frames(3);
        ide
    }

    fn run(&mut self, events: Vec<egui::Event>) {
        self.time += 0.02;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1600.0, 1000.0),
            )),
            time: Some(self.time),
            events,
            focused: true,
            ..Default::default()
        };
        let mut output = self.ctx.clone().run_ui(input, |ui| {
            eframe::App::ui(&mut self.app, ui, &mut self.frame);
        });
        // Nothing is drawn.
        output.textures_delta.clear();
    }

    fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.run(Vec::new());
        }
    }

    /// The files are looked at every second.
    fn next_second(&mut self) {
        self.time += 1.1;
        self.frames(2);
    }

    fn press(&mut self, keys: KeyboardShortcut) {
        let event = |pressed| egui::Event::Key {
            key: keys.logical_key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: keys.modifiers,
        };
        let held = egui::Event::ModifiersChanged;
        self.run(vec![held(keys.modifiers), event(true)]);
        self.run(vec![event(false), held(Modifiers::NONE)]);
        self.frames(2);
    }

    fn listing(&mut self) -> Listing {
        let mut listing = Listing::new();
        let ctx = self.ctx.clone();
        self.app.menus(&ctx, &mut Menu::list(&mut listing));
        listing
    }

    fn find(&mut self, menu: &str, label: &str) -> (usize, Item) {
        self.listing()
            .entries
            .into_iter()
            .enumerate()
            .find(|(_, e)| e.path.first().is_some_and(|p| p == menu) && e.item.label == label)
            .map(|(i, e)| (i, e.item))
            .unwrap_or_else(|| panic!("no command {menu} > {label}"))
    }

    fn enabled(&mut self, menu: &str, label: &str) -> bool {
        self.find(menu, label).1.enabled
    }

    /// Runs a command of the menus, as the search box does.
    fn choose(&mut self, menu: &str, label: &str) {
        let (index, item) = self.find(menu, label);
        assert!(item.enabled, "{menu} > {label} is disabled");
        let ctx = self.ctx.clone();
        self.app
            .menus(&ctx, &mut Menu::list(&mut Listing::run(index)));
        self.frames(3);
    }

    fn act(&mut self, action: Action) {
        self.app.actions.push(action);
        self.frames(3);
    }

    fn open(&mut self, name: &str) -> usize {
        self.act(Action::OpenFile(self.root.join(name)));
        self.app
            .docs
            .iter()
            .position(|d| d.path == self.root.join(name))
            .unwrap_or_else(|| panic!("{name} is not open: {:?}", self.app.status))
    }

    /// Changes the text of an open file, as typing does.
    fn edit(&mut self, name: &str, text: &str) {
        let i = self.open(name);
        self.app.docs[i].text = text.into();
        self.frames(1);
        assert!(self.app.docs[i].is_dirty());
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.root.join(name)).unwrap()
    }

    /// Names of the tabs of the area that has the focus.
    fn tabs(&self) -> Vec<String> {
        let area = self.app.areas.focused();
        area.tabs()
            .iter()
            .map(|&d| self.app.docs[self.app.index_of(d).unwrap()].file_name())
            .collect()
    }

    fn active(&self) -> Option<String> {
        self.app.active().map(|i| self.app.docs[i].file_name())
    }

    fn cursor_at(&mut self, name: &str, line: usize, column: usize) {
        self.act(Action::GotoLine(self.root.join(name), line, column));
        assert_eq!(self.app.cursor.map(|c| c.0), Some(line));
    }

    /// Waits for the build in the background.
    fn built(&mut self) {
        let start = std::time::Instant::now();
        while self.app.compile.is_busy() {
            assert!(start.elapsed().as_secs() < 30, "the build does not end");
            std::thread::sleep(std::time::Duration::from_millis(10));
            self.frames(1);
        }
        self.frames(2);
    }
}

// Tabs.

#[test]
fn a_file_has_one_tab_and_tabs_go_round() {
    let tmp = TempDir::new();
    let mut ide = Ide::with_project(&tmp);
    let before = ide.tabs();
    for name in ["a.asm", "b.asm", "c.asm", "a.asm"] {
        ide.open(name);
    }
    let mut expected = before.clone();
    expected.extend(["a.asm", "b.asm", "c.asm"].map(String::from));
    assert_eq!(ide.tabs(), expected);
    assert_eq!(ide.active().as_deref(), Some("a.asm"));
    ide.press(SC_NEXT_TAB);
    assert_eq!(ide.active().as_deref(), Some("b.asm"));
    ide.press(SC_NEXT_TAB);
    ide.press(SC_NEXT_TAB);
    assert_eq!(ide.active(), Some(expected[0].clone()));
    ide.press(SC_PREV_TAB);
    assert_eq!(ide.active().as_deref(), Some("c.asm"));
}

#[test]
fn a_file_given_at_startup_opens_in_its_project() {
    let tmp = TempDir::new();
    let root = Ide::with_project(&tmp).root;
    fs::create_dir(root.join("sub")).unwrap();
    fs::write(root.join("sub/d.asm"), "\trts\n").unwrap();
    let ide = Ide::start(&tmp, Some(root.join("sub/d.asm")));
    assert!(ide.app.project.is_some());
    assert_eq!(ide.active().as_deref(), Some("d.asm"));

    // Alone: its folder does not become a project.
    let alone = tmp.0.join("alone.asm");
    fs::write(&alone, "\trts\n").unwrap();
    let ide = Ide::start(&tmp, Some(alone));
    assert!(ide.app.project.is_none());
    assert_eq!(ide.tabs(), ["alone.asm"]);

    // The settings of a project still open it.
    let ide = Ide::start(&tmp, Some(root.join(".c64/project.toml")));
    assert!(ide.app.project.is_some());
}

#[test]
fn a_program_given_at_startup_goes_to_the_emulator() {
    let tmp = TempDir::new();
    let path = tmp.0.join("game.D64");
    // The directory (track 18, sector 1) has one PRG, "A", on track 17, sector 0.
    let mut disk = vec![0; 174_848];
    let directory = (17 * 21 + 1) * 256;
    disk[directory + 1] = 0xff;
    disk[directory + 2..directory + 6].copy_from_slice(&[0x82, 17, 0, 0x41]);
    disk[directory + 6..directory + 21].fill(0xa0);
    let program = 16 * 21 * 256;
    disk[program..program + 5].copy_from_slice(&[0, 4, 1, 8, 0]);
    fs::write(&path, disk).unwrap();
    let ide = Ide::start(&tmp, Some(path));
    assert!(ide.app.project.is_none());
    assert!(ide.tabs().is_empty());
    assert!(matches!(ide.app.dialog, Some(Dialog::PickProgram(_))));
}

#[test]
fn closing_a_changed_tab_asks_first() {
    let tmp = TempDir::new();
    let mut ide = Ide::with_project(&tmp);
    ide.edit("a.asm", "\tnop\n");
    ide.press(SC_CLOSE_TAB);
    assert!(matches!(
        ide.app.dialog,
        Some(Dialog::Unsaved(Guarded::CloseTab(..)))
    ));
    assert_eq!(ide.active().as_deref(), Some("a.asm"));
    // The dialog has the keyboard: no other command.
    ide.press(SC_SAVE);
    assert_eq!(ide.read("a.asm"), "\trts\n");
    ide.app.dialog = None;
    ide.press(SC_SAVE);
    assert_eq!(ide.read("a.asm"), "\tnop\n");
    ide.press(SC_CLOSE_TAB);
    assert!(ide.app.dialog.is_none());
    assert!(!ide.tabs().contains(&"a.asm".into()));
    assert!(ide.app.docs.iter().all(|d| d.file_name() != "a.asm"));
}

#[test]
fn a_document_shown_twice_closes_with_its_last_tab() {
    let tmp = TempDir::new();
    let mut ide = Ide::with_project(&tmp);
    while !ide.tabs().is_empty() {
        ide.press(SC_CLOSE_TAB);
    }
    ide.edit("a.asm", "\tnop\n");
    let area = ide.app.areas.focused().id;
    let doc = ide.app.areas.focused().active().unwrap();
    ide.act(Action::SplitTab(area, doc, Axis::Horizontal));
    assert_eq!(ide.app.areas.all().len(), 2);
    assert_eq!(ide.app.areas.count(doc), 2);
    // Still open in the other area: nothing is lost, nothing is asked.
    ide.press(SC_CLOSE_TAB);
    assert!(ide.app.dialog.is_none());
    assert_eq!(ide.app.areas.count(doc), 1);
    assert_eq!(ide.app.docs[ide.app.index_of(doc).unwrap()].text, "\tnop\n");
    ide.press(SC_CLOSE_TAB);
    assert!(matches!(ide.app.dialog, Some(Dialog::Unsaved(_))));
}

#[test]
fn a_project_opens_as_it_was_left() {
    let tmp = TempDir::new();
    let mut ide = Ide::with_project(&tmp);
    for name in ["a.asm", "b.asm", "main.asm"] {
        ide.open(name);
    }
    ide.cursor_at("main.asm", 4, 2);
    ide.open("b.asm");
    let tabs = ide.tabs();
    ide.next_second();
    drop(ide);
    let mut ide = Ide::with_project(&tmp);
    assert_eq!(ide.tabs(), tabs);
    assert_eq!(ide.active().as_deref(), Some("b.asm"));
    ide.open("main.asm");
    assert_eq!(ide.app.cursor, Some((4, 2)));
    ide.next_second();
    drop(ide);
    // A file that is gone is left out.
    fs::remove_file(tmp.0.join("game/a.asm")).unwrap();
    let ide = Ide::with_project(&tmp);
    let left: Vec<String> = tabs.into_iter().filter(|t| t != "a.asm").collect();
    assert_eq!(ide.tabs(), left);
}

// Files changed, renamed, moved, deleted.

#[test]
fn a_file_changed_elsewhere_is_reloaded_unless_it_has_changes() {
    let tmp = TempDir::new();
    let mut ide = Ide::with_project(&tmp);
    let a = ide.open("a.asm");
    ide.edit("b.asm", "\tnop\n");
    let b = ide.open("b.asm");
    fs::write(ide.root.join("a.asm"), "\tinx ; elsewhere\n").unwrap();
    fs::write(ide.root.join("b.asm"), "\tiny ; elsewhere\n").unwrap();
    ide.next_second();
    assert_eq!(ide.app.docs[a].text, "\tinx ; elsewhere\n");
    assert!(!ide.app.docs[a].is_dirty());
    assert_eq!(ide.app.docs[b].text, "\tnop\n");
    assert_eq!(ide.app.docs[b].disk_change, Some(DiskChange::Changed));
    // Not written over without an answer.
    assert_eq!(ide.read("b.asm"), "\tiny ; elsewhere\n");
    ide.act(Action::ReloadFromDisk(b));
    assert_eq!(ide.app.docs[b].text, "\tiny ; elsewhere\n");
    assert_eq!(ide.app.docs[b].disk_change, None);

    fs::remove_file(ide.root.join("a.asm")).unwrap();
    ide.next_second();
    assert_eq!(ide.app.docs[a].disk_change, Some(DiskChange::Deleted));
    assert_eq!(ide.app.docs[a].text, "\tinx ; elsewhere\n");
}

#[test]
fn renaming_follows_the_tab_the_main_file_and_the_imports() {
    let tmp = TempDir::new();
    let mut ide = Ide::with_project(&tmp);
    fs::write(ide.root.join("b.asm"), "#import \"a.asm\"\n").unwrap();
    let a = ide.open("a.asm");
    ide.act(Action::RenameDialog(ide.root.join("a.asm")));
    // A name already taken: said in the dialog, which stays.
    ide.act(Action::Rename {
        path: ide.root.join("a.asm"),
        name: "c.asm".into(),
    });
    assert!(matches!(
        &ide.app.dialog,
        Some(Dialog::Rename { error: Some(_), .. })
    ));
    ide.act(Action::Rename {
        path: ide.root.join("a.asm"),
        name: "lib.asm".into(),
    });
    assert!(ide.app.dialog.is_none());
    assert_eq!(ide.app.docs[a].path, ide.root.join("lib.asm"));
    assert_eq!(ide.read("b.asm"), "#import \"lib.asm\"\n");

    ide.act(Action::Rename {
        path: ide.root.join("main.asm"),
        name: "game.asm".into(),
    });
    let project = Project::open(&ide.root).unwrap();
    assert_eq!(project.config.main, "game.asm");
}

#[test]
fn moving_into_a_folder_keeps_the_text_not_saved() {
    let tmp = TempDir::new();
    let mut ide = Ide::with_project(&tmp);
    fs::create_dir(ide.root.join("lib")).unwrap();
    ide.edit("a.asm", "\tnop\n");
    let a = ide.open("a.asm");
    ide.act(Action::Move {
        path: ide.root.join("a.asm"),
        dir: ide.root.join("lib"),
    });
    assert_eq!(ide.app.docs[a].path, ide.root.join("lib/a.asm"));
    assert_eq!(ide.app.docs[a].text, "\tnop\n");
    assert_eq!(ide.read("lib/a.asm"), "\trts\n");
    ide.press(SC_SAVE);
    assert_eq!(ide.read("lib/a.asm"), "\tnop\n");
    assert!(!ide.root.join("a.asm").exists());
}

/// Without the trash of the system: `Action::Delete` would fill the user's.
#[test]
fn deleting_a_folder_closes_its_tabs_and_frees_the_main_file() {
    let tmp = TempDir::new();
    let mut ide = Ide::with_project(&tmp);
    fs::create_dir(ide.root.join("lib")).unwrap();
    fs::write(ide.root.join("lib/x.asm"), "\trts\n").unwrap();
    ide.open("lib/x.asm");
    ide.open("a.asm");
    ide.act(Action::SetMain(ide.root.join("lib/x.asm")));
    fs::remove_dir_all(ide.root.join("lib")).unwrap();
    let dir = ide.root.join("lib");
    ide.app.after_delete(&dir);
    ide.frames(2);
    assert!(!ide.tabs().contains(&"x.asm".into()));
    assert!(ide.tabs().contains(&"a.asm".into()));
    assert_eq!(Project::open(&ide.root).unwrap().config.main, "");
}

// Shortcuts and menus.

/// Each command of the menus has its own keys.
#[test]
fn no_two_commands_have_the_same_keys() {
    let tmp = TempDir::new();
    let mut ide = Ide::with_project(&tmp);
    ide.open("a.asm");
    let mut seen: HashMap<String, String> = HashMap::new();
    for entry in ide.listing().entries {
        let Some(Keys::Press(keys) | Keys::Held(keys)) = entry.item.keys else {
            continue;
        };
        let name = format!("{} > {}", entry.path.join(" > "), entry.item.label);
        if let Some(other) = seen.insert(format!("{keys:?}"), name.clone()) {
            panic!("{keys:?}: {other} and {name}");
        }
    }
    assert!(seen.len() > 20, "{} shortcuts", seen.len());
}

/// egui takes Ctrl+Shift+S for Ctrl+S too: the longer one must be read first.
#[test]
fn shortcuts_with_shift_are_not_taken_by_the_others() {
    let tmp = TempDir::new();
    let mut ide = Ide::with_project(&tmp);
    ide.edit("a.asm", "\tnop\n");
    ide.edit("b.asm", "\tnop\n");
    ide.press(SC_SAVE_ALL);
    assert_eq!(ide.read("a.asm"), "\tnop\n");
    assert_eq!(ide.read("b.asm"), "\tnop\n");
    ide.press(SC_FIND_IN_PROJECT);
    assert!(ide.app.finder.is_open() && !ide.app.find.is_open());
    ide.app.finder.close();
    ide.press(SC_FIND);
    assert!(ide.app.find.is_open() && !ide.app.finder.is_open());
}

#[test]
fn text_size_stays_within_its_limits() {
    let tmp = TempDir::new();
    let mut ide = Ide::empty(&tmp);
    let normal = ide.app.font_size;
    ide.press(SC_ZOOM_IN);
    assert_eq!(ide.app.font_size, normal + 1.0);
    for _ in 0..100 {
        ide.press(SC_ZOOM_OUT);
    }
    assert_eq!(ide.app.font_size, f32::from(crate::fonts::MIN_SIZE));
    ide.press(SC_ZOOM_RESET);
    assert_eq!(ide.app.font_size, normal);
}

#[test]
fn the_menus_follow_what_is_open() {
    let tmp = TempDir::new();
    let mut ide = Ide::empty(&tmp);
    let (file, edit) = (tr!("File"), tr!("Edit"));
    let state = |ide: &mut Ide| {
        [
            ide.enabled(file, tr!("Close project")),
            ide.enabled(file, tr!("Save")),
            ide.enabled(file, tr!("Close tab")),
            ide.enabled(edit, tr!("Find…")),
            ide.enabled(edit, tr!("Find in project…")),
        ]
    };
    assert_eq!(state(&mut ide), [false; 5]);
    drop(ide);

    let mut ide = Ide::with_project(&tmp);
    ide.open("a.asm");
    assert_eq!(state(&mut ide), [true; 5]);
    // A sprite sheet is saved but has no text.
    let sheet = FileKind::Sprites.free_name(&ide.root);
    ide.act(Action::CreateEntry {
        dir: ide.root.clone(),
        name: sheet.clone(),
        is_dir: false,
    });
    assert_eq!(ide.active(), Some(sheet));
    assert_eq!(state(&mut ide), [true, true, true, false, true]);
    while !ide.tabs().is_empty() {
        ide.press(SC_CLOSE_TAB);
    }
    assert_eq!(state(&mut ide), [true, false, false, false, true]);
    ide.choose(file, tr!("Close project"));
    assert!(ide.app.project.is_none());
    assert_eq!(state(&mut ide), [false; 5]);
}

// Building and debugging.

#[test]
fn a_build_fails_with_a_mark_then_succeeds() {
    let tmp = TempDir::new();
    let mut ide = Ide::with_project(&tmp);
    ide.app.layout.set_open(Pane::Compiler, false);
    ide.edit("main.asm", "* = $c000\n\tlda nowhere\n");
    ide.press(SC_BUILD);
    ide.built();
    // Building saves the files first.
    assert_eq!(ide.read("main.asm"), "* = $c000\n\tlda nowhere\n");
    assert!(ide.app.status.as_ref().is_some_and(|s| s.1));
    assert!(ide.app.layout.is_open(Pane::Compiler));
    let main = ide.open("main.asm");
    assert!(!ide.app.docs[main].marks().is_empty());

    ide.edit("main.asm", MAIN);
    ide.press(SC_BUILD);
    ide.built();
    assert!(
        ide.app.status.as_ref().is_some_and(|s| !s.1),
        "{:?}",
        ide.app.status
    );
    assert!(ide.app.docs[main].marks().is_empty());
    let path = ide.root.join("main.asm");
    assert_eq!(ide.app.bps.addresses_for_line(&path, 3), [0xc000]);
}

#[test]
fn a_breakpoint_goes_on_the_line_of_the_cursor_and_is_kept() {
    let tmp = TempDir::new();
    let mut ide = Ide::with_project(&tmp);
    let path = ide.root.join("main.asm");
    ide.cursor_at("main.asm", 3, 1);
    ide.press(SC_TOGGLE_BREAKPOINT);
    let lines = |ide: &Ide| -> Vec<usize> {
        let list = ide.app.bps.lines_of(&path);
        list.into_iter().map(|(line, _)| line).collect()
    };
    assert_eq!(lines(&ide), [3]);
    drop(ide);
    let mut ide = Ide::with_project(&tmp);
    assert_eq!(lines(&ide), [3]);
    ide.cursor_at("main.asm", 3, 1);
    ide.press(SC_TOGGLE_BREAKPOINT);
    assert!(lines(&ide).is_empty());
}

#[test]
fn the_definition_opens_and_going_back_returns() {
    let tmp = TempDir::new();
    let mut ide = Ide::with_project(&tmp);
    // On "clear" of "jsr clear".
    ide.cursor_at("main.asm", 4, 7);
    assert!(!ide.app.can_go_back());
    ide.press(SC_GO_TO_DEFINITION);
    assert_eq!(ide.app.cursor.map(|c| c.0), Some(6));
    ide.press(SC_GO_BACK);
    assert_eq!(ide.app.cursor.map(|c| c.0), Some(4));
}

/// The syntax of the open files and of the exported sources is that of the
/// assembler chosen (decision 0056).
#[test]
fn another_assembler_changes_the_syntax_everywhere() {
    use crate::highlight::Language;
    let tmp = TempDir::new();
    let mut ide = Ide::with_project(&tmp);
    let root = ide.root.clone();
    let main = ide.open("main.asm");
    assert_eq!(ide.app.docs[main].language, Language::KickAss);
    for (name, export) in [("a.sprites", true), ("b.sprites", false)] {
        let path = crate::project::create_file(&root, name).unwrap();
        if export {
            ide.app.export_asset(&path).unwrap();
        }
    }
    ide.app.refresh_tree();
    let exported = root.join("a.sprites.asm");
    let kernal = fs::read_to_string(&exported).unwrap();
    assert!(kernal.starts_with("// Generated"), "{kernal}");

    let mut choose = |assembler| {
        let project = ide.app.project.as_mut().unwrap();
        project.build.assembler = assembler;
        ide.app.convert_exports();
        ide.frames(3);
        ide.app.docs[main].language
    };
    assert_eq!(choose(AssemblerKind::Tass), Language::Tass);
    assert!(
        fs::read_to_string(&exported)
            .unwrap()
            .starts_with("; Generated")
    );
    assert!(!root.join("b.sprites.asm").exists(), "never exported");
    assert_eq!(choose(AssemblerKind::Acme), Language::Acme);
    let acme = fs::read_to_string(&exported).unwrap();
    assert!(
        acme.starts_with("; Generated") && acme.contains("!byte"),
        "{acme}"
    );
    assert_eq!(choose(AssemblerKind::KickAss), Language::KickAss);
    assert_eq!(fs::read_to_string(&exported).unwrap(), kernal);
}

#[test]
fn lines_are_commented_in_the_language_of_the_file() {
    let tmp = TempDir::new();
    let mut ide = Ide::with_project(&tmp);
    ide.cursor_at("main.asm", 3, 2);
    ide.press(SC_COMMENT);
    let text = |ide: &Ide| ide.app.docs[ide.app.active_text().unwrap()].text.clone();
    assert_eq!(text(&ide), MAIN.replace("\tlda", "\t// lda"));
    ide.choose("Edit", "Comment or uncomment lines");
    assert_eq!(text(&ide), MAIN);
    let project = ide.app.project.as_mut().unwrap();
    project.build.assembler = AssemblerKind::Tass;
    ide.frames(2);
    ide.press(SC_COMMENT);
    assert_eq!(text(&ide), MAIN.replace("\tlda", "\t; lda"));
}

#[test]
fn a_crashed_emulator_starts_again_with_its_settings() {
    let tmp = TempDir::new();
    let mut ide = Ide::with_project(&tmp);
    // Waits for the emulator thread.
    fn until(ide: &mut Ide, what: &str, done: impl Fn(&IdeApp) -> bool) {
        for _ in 0..500 {
            ide.frames(1);
            if done(&ide.app) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("{what}");
    }
    let ntsc = c64_core::VideoStandard::Ntsc;
    ide.app.emu.send(Command::SetVideoStandard(ntsc));
    ide.app.emu.set_warp(true);
    // $c000: NOP, then JMP $c000.
    let run = |app: &IdeApp| {
        let prg = vec![0x00, 0xc0, 0xea, 0x4c, 0x00, 0xc0];
        app.emu.send(Command::LoadPrg(prg));
        app.emu.send(Command::Run);
    };
    ide.app.bps.toggle_address(0xc001);
    ide.frames(1);
    run(&ide.app);
    until(&mut ide, "no breakpoint", |app| {
        app.emu.snapshot().break_hit == Some(0xc001)
    });
    ide.app.emu.send(Command::Crash);
    until(&mut ide, "no crash", |app| app.emu.has_crashed());
    ide.frames(2);
    assert!(!ide.app.emu.is_running());

    let ctx = ide.ctx.clone();
    ide.app.restart_crashed_emulator(&ctx);
    assert!(!ide.app.emu.has_crashed());
    until(&mut ide, "settings lost", |app| {
        let snap = app.emu.snapshot();
        snap.idle && snap.warp && snap.timing.standard == ntsc
    });
    run(&ide.app);
    until(&mut ide, "breakpoint lost", |app| {
        app.emu.snapshot().break_hit == Some(0xc001)
    });
}
