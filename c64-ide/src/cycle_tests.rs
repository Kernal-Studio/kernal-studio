//! Full edit → build → run cycle on a two-file
//! project, with the same building blocks as the IDE (project, document,
//! KickAss, emulator thread). Skipped if `c64.toml` does not configure
//! KickAss and the ROMs.

use std::path::Path;
use std::time::{Duration, Instant};

use c64_toolchain::Severity;

use crate::config::Config;
use crate::document::Document;
use crate::emulator::{Command, Emulator, StepKind};
use crate::project::tests::TempDir;
use crate::project::{self, Project, ProjectKind};

fn config() -> Option<Config> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../c64.toml");
    let cfg = Config::load(&path).ok()?;
    if cfg.kickass.jar.is_none() || cfg.roms.kernal.is_none() {
        return None;
    }
    Some(cfg)
}

/// Screen codes of the uppercase character set.
fn screen_codes(text: &str) -> Vec<u8> {
    text.bytes()
        .map(|c| if c.is_ascii_uppercase() { c - b'@' } else { c })
        .collect()
}

#[test]
fn edit_build_run_two_files() {
    let Some(cfg) = config() else {
        eprintln!("SKIPPED: KickAss or ROMs not configured in c64.toml.");
        return;
    };
    let tmp = TempDir::new();
    let project = Project::create(
        &tmp.0,
        "Cycle",
        ProjectKind::Assembler,
        crate::project::AssemblerKind::KickAss,
    )
    .unwrap();
    let main = project.main_path().unwrap();

    // Second file, created as from the file tree, then edited.
    let lib = project::create_file(&project.root, "message.asm").unwrap();
    let mut lib_doc = Document::open(&lib).unwrap();
    lib_doc.text = "show:   ldx #0\n\
                    !loop:  lda text,x\n\
                    \x20       beq !done+\n\
                    \x20       sta $0400 + 15 * 40,x\n\
                    \x20       inx\n\
                    \x20       bne !loop-\n\
                    !done:  rts\n\
                    .encoding \"screencode_upper\"\n\
                    text:   .text \"FIRST VERSION\"\n\
                    \x20       .byte 0\n"
        .into();
    lib_doc.save().unwrap();

    // The main file calls the second one.
    let mut main_doc = Document::open(&main).unwrap();
    main_doc.text = main_doc.text.replace(
        "    rts\n",
        "        jsr show\nwait:   jmp wait\n#import \"message.asm\"\n",
    );
    assert!(main_doc.is_dirty());
    main_doc.save().unwrap();

    let kickass = cfg.kickass().unwrap();
    let (roms, errors) = cfg.load_roms();
    assert!(errors.is_empty(), "{errors:?}");
    let emu = Emulator::start(roms, || {});
    // The emulator does not run until something is launched.
    std::thread::sleep(Duration::from_millis(50));
    assert!(!emu.snapshot().running);

    let run = |expected: &str| {
        let build = kickass
            .assemble(&main, &project.root.join("build"))
            .unwrap();
        assert!(build.success, "{:?}\n{}", build.diagnostics, build.log);
        let bytes = std::fs::read(build.prg.unwrap()).unwrap();
        emu.send(Command::RunPrg(bytes));
        let want = screen_codes(expected);
        let row = 0x0400 + 15 * 40;
        let start = Instant::now();
        loop {
            let snap = emu.snapshot();
            if snap.ram[row..row + want.len()] == want[..] {
                assert!(snap.running);
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "\"{expected}\" never shown"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    run("FIRST VERSION");

    // An error in the second file is reported where it is…
    lib_doc.text = lib_doc.text.replace("inx", "inz");
    lib_doc.save().unwrap();
    let build = kickass
        .assemble(&main, &project.root.join("build"))
        .unwrap();
    assert!(!build.success);
    let err = &build.diagnostics[0];
    assert_eq!(err.severity, Severity::Error);
    assert_eq!(
        err.file.as_deref().and_then(Path::file_name),
        lib.file_name()
    );
    assert_eq!(err.line, 5);

    // … then the fix and a new version make it to the screen.
    lib_doc.text = lib_doc
        .text
        .replace("inz", "inx")
        .replace("FIRST VERSION", "SECOND VERSION!");
    lib_doc.save().unwrap();
    run("SECOND VERSION!");
}

/// Waits for an emulator stop later than `after` (stop number).
fn wait_stop(emu: &Emulator, after: u64) -> crate::emulator::Snapshot {
    let start = Instant::now();
    loop {
        let snap = emu.snapshot();
        if snap.stop_id > after && !snap.running {
            return snap;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "no stop");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn breakpoints_and_stepping_through_source() {
    let Some(cfg) = config() else {
        eprintln!("SKIPPED: KickAss or ROMs not configured in c64.toml.");
        return;
    };
    let tmp = TempDir::new();
    let project = Project::create(
        &tmp.0,
        "Debug",
        ProjectKind::Assembler,
        crate::project::AssemblerKind::KickAss,
    )
    .unwrap();
    let main = project.main_path().unwrap();
    std::fs::write(
        &main,
        "BasicUpstart2(start)\n\
         start:  ldx #0\n\
         loop:   jsr bump\n\
         \x20       inx\n\
         \x20       jmp loop\n\
         #import \"lib.asm\"\n",
    )
    .unwrap();
    let lib = project::create_file(&project.root, "lib.asm").unwrap();
    std::fs::write(&lib, "bump:   inc $d020\n        rts\n").unwrap();

    let build = cfg
        .kickass()
        .unwrap()
        .assemble(&main, &project.root.join("build"))
        .unwrap();
    assert!(build.success, "{:?}", build.diagnostics);
    let mut bps = crate::breakpoints::Breakpoints::default();
    bps.set_debug(build.debug.clone());
    bps.toggle_line(&lib, 1);

    let (roms, _) = cfg.load_roms();
    let emu = Emulator::start(roms, || {});
    emu.send(Command::SetBreakpoints(bps.break_map(&Default::default())));
    emu.send(Command::RunPrg(std::fs::read(build.prg.unwrap()).unwrap()));

    let debug = build.debug.clone().unwrap();
    let at = |snap: &crate::emulator::Snapshot| {
        let (f, l) = debug
            .location_of(snap.cpu.pc)
            .expect("PC outside the program");
        (f.file_name().unwrap().to_string_lossy().into_owned(), l)
    };

    // Stop on the first line of `bump`, in the imported file.
    let snap = wait_stop(&emu, 0);
    assert_eq!(at(&snap), ("lib.asm".into(), 1));
    assert_eq!(snap.break_hit, Some(snap.cpu.pc));
    assert_eq!(snap.cpu.x, 0);

    // Step into: rts, then back after the jsr.
    emu.send(Command::Step);
    let snap = wait_stop(&emu, snap.stop_id);
    assert_eq!(at(&snap), ("lib.asm".into(), 2));
    emu.send(Command::Step);
    let snap = wait_stop(&emu, snap.stop_id);
    assert_eq!(at(&snap), ("main.asm".into(), 4));

    // Breakpoint on the jsr, without the one in bump; resume.
    bps.toggle_line(&lib, 1);
    bps.toggle_line(&main, 3);
    emu.send(Command::SetBreakpoints(bps.break_map(&Default::default())));
    emu.send(Command::Run);
    let snap = wait_stop(&emu, snap.stop_id);
    assert_eq!(at(&snap), ("main.asm".into(), 3));
    assert_eq!(snap.cpu.x, 1);

    // Step over: the jsr runs entirely, stop on inx.
    emu.send(Command::StepOver);
    let snap = wait_stop(&emu, snap.stop_id);
    assert_eq!(at(&snap), ("main.asm".into(), 4));
    assert_eq!(snap.break_hit, None);

    // Resume from a breakpoint: one loop and back to it.
    emu.send(Command::Run);
    let snap = wait_stop(&emu, snap.stop_id);
    assert_eq!(at(&snap), ("main.asm".into(), 3));
    assert_eq!(snap.cpu.x, 2);
}

/// Same with 64tass: a breakpoint in a macro of an included file, then steps
/// back to the main file.
#[test]
fn breakpoints_and_stepping_with_64tass() {
    let Some((cfg, tass)) = config()
        .and_then(|c| Some((c.has_tass().then(|| c.tass())?, c)))
        .map(|(t, c)| (c, t))
    else {
        eprintln!("SKIPPED: 64tass or ROMs not configured in c64.toml.");
        return;
    };
    let tmp = TempDir::new();
    let kind = crate::project::AssemblerKind::Tass;
    let project = Project::create(&tmp.0, "Tass", ProjectKind::Assembler, kind).unwrap();
    let main = project.main_path().unwrap();
    let mut text = std::fs::read_to_string(&main).unwrap();
    text = text.replacen("    rts", "loop\n    #flash 2\n    inx\n    jmp loop", 1);
    let line_of = |text: &str, word: &str| text.lines().position(|l| l.contains(word)).unwrap() + 1;
    let inx = line_of(&text, "inx") + 1;
    std::fs::write(&main, format!(" .include \"lib.asm\"\n{text}")).unwrap();
    let lib = project::create_file(&project.root, "lib.asm").unwrap();
    std::fs::write(&lib, "flash .macro\n ldy #\\1\n inc $d020\n .endm\n").unwrap();

    let build = tass
        .assemble_with(&main, &project.root.join("build"), &[])
        .unwrap();
    assert!(build.success, "{}", build.log);
    let debug = build.debug.clone().unwrap();
    let mut bps = crate::breakpoints::Breakpoints::default();
    bps.set_debug(build.debug.clone());
    bps.toggle_line(&lib, 3);
    let (roms, _) = cfg.load_roms();
    let emu = Emulator::start(roms, || {});
    emu.send(Command::SetBreakpoints(bps.break_map(&Default::default())));
    emu.send(Command::RunPrg(std::fs::read(build.prg.unwrap()).unwrap()));
    let at = |snap: &crate::emulator::Snapshot| {
        let (f, l) = debug.location_of(snap.cpu.pc).unwrap();
        (f.file_name().unwrap().to_string_lossy().into_owned(), l)
    };
    let snap = wait_stop(&emu, 0);
    assert_eq!(at(&snap), ("lib.asm".into(), 3));
    assert_eq!(snap.cpu.y, 2);
    emu.send(Command::StepOver);
    let snap = wait_stop(&emu, snap.stop_id);
    assert_eq!(at(&snap), ("main.asm".into(), inx));
}

/// Same with ACME, in ordinary code of an included file, then in a macro.
#[test]
fn breakpoints_and_stepping_with_acme() {
    let Some(cfg) = config().filter(|c| c.has_acme()) else {
        eprintln!("SKIPPED: ACME or ROMs not configured in c64.toml.");
        return;
    };
    let tmp = TempDir::new();
    let kind = crate::project::AssemblerKind::Acme;
    let project = Project::create(&tmp.0, "Acme", ProjectKind::Assembler, kind).unwrap();
    let main = project.main_path().unwrap();
    let mut text = std::fs::read_to_string(&main).unwrap();
    text = text.replacen("    rts", "loop\n    jsr flash\n    +next\n    jmp loop", 1);
    let line_of = |text: &str, word: &str| text.lines().position(|l| l.contains(word)).unwrap() + 1;
    text.push_str("    !source \"lib/code.a\"\n");
    let jmp = line_of(&text, "jmp loop") + 1;
    std::fs::write(&main, format!("    !source \"lib/macros.a\"\n{text}")).unwrap();
    std::fs::create_dir(project.root.join("lib")).unwrap();
    let write = |name: &str, text: &str| {
        let path = project.root.join("lib").join(name);
        std::fs::write(&path, text).unwrap();
        path
    };
    write("macros.a", "!macro next {\n    inx\n}\n");
    let code = write("code.a", "flash\n    ldy #2\n    inc $d020\n    rts\n");

    let build = cfg
        .acme()
        .assemble_with(&main, &project.root.join("build"), &[])
        .unwrap();
    assert!(build.success, "{}", build.log);
    let debug = build.debug.clone().unwrap();
    let mut bps = crate::breakpoints::Breakpoints::default();
    bps.set_debug(build.debug.clone());
    bps.toggle_line(&code, 3);
    let (roms, _) = cfg.load_roms();
    let emu = Emulator::start(roms, || {});
    emu.send(Command::SetBreakpoints(bps.break_map(&Default::default())));
    emu.send(Command::RunPrg(std::fs::read(build.prg.unwrap()).unwrap()));
    let at = |snap: &crate::emulator::Snapshot| {
        let (f, l) = debug.location_of(snap.cpu.pc).unwrap();
        (f.file_name().unwrap().to_string_lossy().into_owned(), l)
    };
    let mut snap = wait_stop(&emu, 0);
    assert_eq!(at(&snap), ("code.a".into(), 3));
    assert_eq!(snap.cpu.y, 2);
    let main_name = main.file_name().unwrap().to_string_lossy().into_owned();
    for expected in [
        ("code.a".to_owned(), 4),
        ("macros.a".to_owned(), 2),
        (main_name, jmp),
    ] {
        emu.send(Command::StepOver);
        snap = wait_stop(&emu, snap.stop_id);
        assert_eq!(at(&snap), expected);
    }
}

/// On a built program, the disassembly and the
/// memory view show the symbols of the `.sym` file, and "Go to" accepts a
/// label.
#[test]
fn symbols_in_disassembly_and_memory_view() {
    let Some(cfg) = config() else {
        eprintln!("SKIPPED: KickAss or ROMs not configured in c64.toml.");
        return;
    };
    let tmp = TempDir::new();
    let project = Project::create(
        &tmp.0,
        "Symbols",
        ProjectKind::Assembler,
        crate::project::AssemblerKind::KickAss,
    )
    .unwrap();
    let main = project.main_path().unwrap();
    std::fs::write(
        &main,
        "BasicUpstart2(start)\n\
         start:  jsr colors\n\
         \x20       sta table+1,x\n\
         wait:   jmp wait\n\
         colors: lda #0\n\
         \x20       sta $d020\n\
         \x20       rts\n\
         table:  .byte 1, 2, 3\n",
    )
    .unwrap();
    let build = cfg
        .kickass()
        .unwrap()
        .assemble(&main, &project.root.join("build"))
        .unwrap();
    assert!(build.success, "{:?}\n{}", build.diagnostics, build.log);
    let symbols = crate::app::symbol_table(&build.symbols);

    let (roms, _) = cfg.load_roms();
    let emu = Emulator::start(roms, || {});
    emu.send(Command::RunPrg(std::fs::read(build.prg.unwrap()).unwrap()));
    let start = symbols.resolve("start").expect("start label");
    let wait = symbols.resolve("wait").unwrap();
    let t0 = Instant::now();
    let snap = loop {
        let snap = emu.snapshot();
        if (wait..wait + 3).contains(&snap.cpu.pc) {
            break snap;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "wait loop never reached"
        );
        std::thread::sleep(Duration::from_millis(20));
    };

    // Disassembly from start, like the CPU panel.
    let mut addr = start;
    let mut lines = Vec::new();
    for _ in 0..3 {
        let ins = c64_debug::disassemble(addr, |a| snap.cpu_view[a as usize]);
        lines.push(ins.text_with(&symbols));
        addr += ins.len();
    }
    assert_eq!(lines, ["JSR colors", "STA table+1,X", "JMP wait"]);
    assert_eq!(symbols.label_at(start), Some("start"));

    // Memory view: the row that holds start names the label; "Go to"
    // accepts a name and an offset.
    let row = start & !0x0f;
    let names = crate::emu_ui::row_labels(&symbols, row).unwrap();
    assert!(
        names.contains(&format!("start (+{:X})", start - row)),
        "{names}"
    );
    let table = symbols.resolve("table").unwrap();
    assert_eq!(symbols.resolve("table+2"), Some(table + 2));
    // The program wrote 0 (A after colors) into table+1.
    assert_eq!(snap.cpu_view[table as usize..table as usize + 3], [1, 0, 3]);
}

/// A debugging scenario uses each feature —
/// conditional breakpoint on a register then on memory, watches by symbol,
/// step out, run to cursor, and breakpoints saved with the project then
/// read back.
#[test]
fn advanced_debugging_scenario() {
    use crate::breakpoints::{Breakpoints, SavedDebug};
    let Some(cfg) = config() else {
        eprintln!("SKIPPED: KickAss or ROMs not configured in c64.toml.");
        return;
    };
    let tmp = TempDir::new();
    let project = Project::create(
        &tmp.0,
        "Advanced",
        ProjectKind::Assembler,
        crate::project::AssemblerKind::KickAss,
    )
    .unwrap();
    let main = project.main_path().unwrap();
    std::fs::write(
        &main,
        "BasicUpstart2(start)\n\
         start:   ldx #0\n\
         loop:    stx counter\n\
         \x20        jsr work\n\
         \x20        inx\n\
         \x20        cpx #10\n\
         \x20        bne loop\n\
         done:    jmp done\n\
         work:    lda counter\n\
         \x20        asl\n\
         \x20        sta result\n\
         \x20        rts\n\
         counter: .byte 0\n\
         result:  .byte 0\n",
    )
    .unwrap();
    let build = cfg
        .kickass()
        .unwrap()
        .assemble(&main, &project.root.join("build"))
        .unwrap();
    assert!(build.success, "{:?}", build.diagnostics);
    let symbols = crate::app::symbol_table(&build.symbols);
    let debug = build.debug.clone().unwrap();
    let mut bps = crate::breakpoints::Breakpoints::default();
    bps.set_debug(build.debug.clone());

    let (roms, _) = cfg.load_roms();
    let emu = Emulator::start(roms, || {});
    let line_of = |snap: &crate::emulator::Snapshot| debug.location_of(snap.cpu.pc).unwrap().1;
    let watch = |snap: &crate::emulator::Snapshot, name: &str| {
        let regs = c64_debug::Registers {
            x: snap.cpu.x,
            ..Default::default()
        };
        c64_debug::eval_watch(name, &symbols, &regs, &|a| snap.cpu_view[a as usize]).unwrap()
    };

    // 1. Condition on a register: stop on "jsr work" when X is 5.
    bps.toggle_line(&main, 4);
    bps.set_line_condition(&main, 4, "x == 5");
    emu.send(Command::SetBreakpoints(bps.break_map(&symbols)));
    emu.send(Command::RunPrg(std::fs::read(build.prg.unwrap()).unwrap()));
    let snap = wait_stop(&emu, 0);
    assert_eq!((line_of(&snap), snap.cpu.x), (4, 5));
    assert_eq!(snap.break_hit, Some(snap.cpu.pc));
    // Watch by its symbol.
    assert_eq!(
        watch(&snap, "counter").display(),
        format!("${:04X}: $05 (5)", symbols.resolve("counter").unwrap())
    );

    // 2. Step into work, then step out: back after the jsr, result
    //    computed.
    emu.send(Command::Step);
    let snap = wait_stop(&emu, snap.stop_id);
    assert_eq!(line_of(&snap), 9);
    emu.send(Command::StepOut);
    let snap = wait_stop(&emu, snap.stop_id);
    assert_eq!(line_of(&snap), 5, "instruction that follows the jsr");
    assert_eq!(snap.break_hit, None);
    assert_eq!(
        watch(&snap, "result"),
        c64_debug::WatchValue::Bytes(symbols.resolve("result").unwrap(), vec![10])
    );

    // 3. Condition on memory, by symbol.
    bps.set_line_condition(&main, 4, "[counter] == 7");
    emu.send(Command::SetBreakpoints(bps.break_map(&symbols)));
    emu.send(Command::Run);
    let snap = wait_stop(&emu, snap.stop_id);
    assert_eq!((line_of(&snap), snap.cpu.x), (4, 7));

    // 4. Run to cursor (line 8, "done"), the breakpoint does not get in
    //    the way (its condition will no longer be true).
    let done: std::collections::HashSet<u16> =
        bps.addresses_for_line(&main, 8).into_iter().collect();
    assert_eq!(done.len(), 1);
    emu.send(Command::RunTo(done));
    let snap = wait_stop(&emu, snap.stop_id);
    assert_eq!(line_of(&snap), 8);
    assert_eq!(
        watch(&snap, "counter,2").display(),
        format!("${:04X}: 09 12", symbols.resolve("counter").unwrap())
    );

    // 5. Saved with the project, then read back.
    SavedDebug {
        breakpoints: bps.to_saved(&project.root),
        watches: vec!["counter".into(), "result".into()],
    }
    .save(&project.root)
    .unwrap();
    let (saved, err) = SavedDebug::load(&project.root);
    assert_eq!(err, None);
    assert_eq!(saved.watches, ["counter", "result"]);
    let mut reloaded = Breakpoints::default();
    reloaded.load_saved(&project.root, &saved.breakpoints);
    assert_eq!(reloaded.line_list()[0].1, 4);
    assert_eq!(reloaded.line_list()[0].3.condition, "[counter] == 7");
    // The file is hidden: absent from the project tree.
    assert!(!format!("{:?}", project.tree()).contains("debug.toml"));
}

/// A sprite and a font created with the IDE editors
/// are imported by a program built by KickAss, and the emulator frame shows
/// them pixel by pixel.
#[test]
fn sprite_and_font_from_editors_on_screen() {
    use crate::asset_ui::AssetEditor;
    const FRAME_WIDTH: usize = c64_core::Timing::PAL.frame_width;
    const FRAME_HEIGHT: usize = c64_core::Timing::PAL.frame_height;
    let Some(cfg) = config() else {
        eprintln!("SKIPPED: KickAss or ROMs not configured in c64.toml.");
        return;
    };
    let Some(chargen) = cfg
        .roms
        .chargen
        .as_ref()
        .and_then(|p| std::fs::read(p).ok())
    else {
        eprintln!("SKIPPED: CHARGEN ROM not configured.");
        return;
    };
    let tmp = TempDir::new();
    let project = Project::create(
        &tmp.0,
        "Graphics",
        ProjectKind::Assembler,
        crate::project::AssemblerKind::KickAss,
    )
    .unwrap();

    // Multicolor sprite drawn in the editor: frame, diagonal and an area of
    // each color.
    let spr_path = project::create_file(&project.root, "player.sprites").unwrap();
    let mut spr = AssetEditor::open(&spr_path, Some(&chargen), Default::default()).unwrap();
    let sheet = spr.sheet_mut();
    sheet.background = 0;
    sheet.multicolor1 = 7;
    sheet.multicolor2 = 13;
    let s = &mut sheet.sprites[0];
    s.name = "ship".into();
    s.multicolor = true;
    s.color = 2;
    for x in 0..12 {
        s.set(x, 0, 1);
        s.set(x, 20, 1);
    }
    for y in 0..21 {
        s.set(0, y, 2);
        s.set(11, y, 3);
        s.set(y * 11 / 20, y, 3 - (y as u8 % 3));
    }
    let sprite = s.clone();
    let (background, mc1, mc2) = (sheet.background, sheet.multicolor1, sheet.multicolor2);
    spr.save().unwrap();

    // Font taken from CHARGEN, with an "A" redrawn as a checkerboard.
    let font_path = project::create_file(&project.root, "title.font").unwrap();
    let mut fnt = AssetEditor::open(&font_path, Some(&chargen), Default::default()).unwrap();
    let font = fnt.font_mut();
    for y in 0..8 {
        for x in 0..8 {
            font.set_pixel(1, x, y, u8::from((x + y) % 2 == 0));
        }
    }
    let glyph_a = font.char(1);
    let glyph_b = font.char(2);
    assert_eq!(glyph_b, chargen[16..24], "B imported from CHARGEN");
    fnt.save().unwrap();

    let main = project.main_path().unwrap();
    std::fs::write(
        &main,
        "BasicUpstart2(start)\n\
         start:  sei\n\
         \x20       lda #0\n\
         \x20       sta $d020\n\
         \x20       lda #player_background\n\
         \x20       sta $d021\n\
         \x20       lda #$1c        // screen $0400, font $3000\n\
         \x20       sta $d018\n\
         \x20       ldx #0\n\
         !:      lda #32\n\
         \x20       sta $0400,x\n\
         \x20       sta $0500,x\n\
         \x20       sta $0600,x\n\
         \x20       sta $06e8,x\n\
         \x20       lda #1\n\
         \x20       sta $d800,x\n\
         \x20       sta $d900,x\n\
         \x20       sta $da00,x\n\
         \x20       sta $dae8,x\n\
         \x20       inx\n\
         \x20       bne !-\n\
         \x20       lda #1          // \"AB\"\n\
         \x20       sta $0400\n\
         \x20       lda #2\n\
         \x20       sta $0401\n\
         \x20       lda #player_ship / 64\n\
         \x20       sta $07f8\n\
         \x20       lda #player_ship_color\n\
         \x20       sta $d027\n\
         \x20       lda #player_multicolor1\n\
         \x20       sta $d025\n\
         \x20       lda #player_multicolor2\n\
         \x20       sta $d026\n\
         \x20       lda #player_ship_multicolor\n\
         \x20       sta $d01c\n\
         \x20       lda #100\n\
         \x20       sta $d000\n\
         \x20       sta $d001\n\
         \x20       lda #0\n\
         \x20       sta $d010\n\
         \x20       lda #1\n\
         \x20       sta $d015\n\
         wait:   jmp wait\n\
         * = $2000\n\
         #import \"player.sprites.asm\"\n\
         * = $3000\n\
         #import \"title.font.asm\"\n",
    )
    .unwrap();
    let build = cfg
        .kickass()
        .unwrap()
        .assemble(&main, &project.root.join("build"))
        .unwrap();
    assert!(build.success, "{:?}\n{}", build.diagnostics, build.log);

    let (roms, errors) = cfg.load_roms();
    assert!(errors.is_empty(), "{errors:?}");
    let mut c64 = c64_core::C64::with_roms(roms);
    assert!(c64.run_until_basic_ready(5_000_000));
    c64.load_and_launch(&std::fs::read(build.prg.unwrap()).unwrap())
        .unwrap();
    c64.run_for(3_000_000);
    let frame = c64.mem.vic.frame();
    let at = |x: usize, y: usize| frame[y * FRAME_WIDTH + x];

    // The redrawn "A", then the CHARGEN "B" just to its right.
    let glyph_at = |gx: usize, gy: usize, glyph: &[u8]| {
        (0..8).all(|y| {
            (0..8).all(|x| {
                let on = glyph[y] & (0x80 >> x) != 0;
                at(gx + x, gy + y) == if on { 1 } else { background }
            })
        })
    };
    let (cx, cy) = (0..FRAME_HEIGHT - 8)
        .flat_map(|y| (0..FRAME_WIDTH - 16).map(move |x| (x, y)))
        .find(|&(x, y)| glyph_at(x, y, &glyph_a))
        .expect("redrawn character missing from the frame");
    assert!(glyph_at(cx + 8, cy, &glyph_b));

    // Sprite at (100, 100): (24, 50) matches the corner of character (0, 0).
    let (sx, sy) = (cx + 100 - 24, cy + 100 - 50);
    for y in 0..21 {
        for x in 0..24 {
            let want = match sprite.get(x / 2, y) {
                0 => background,
                1 => sprite.color,
                2 => mc1,
                _ => mc2,
            };
            assert_eq!(at(sx + x, sy + y), want, "sprite pixel ({x}, {y})");
        }
    }
}

/// The export of a bitmap, built and shown by the machine, is the picture drawn.
#[test]
fn bitmap_from_the_editor_on_screen() {
    show_bitmap(false);
}

#[test]
fn multicolor_bitmap_from_the_editor_on_screen() {
    show_bitmap(true);
}

fn show_bitmap(multicolor: bool) {
    use crate::assets::bitmap::{self, Clash};
    const FRAME_WIDTH: usize = c64_core::Timing::PAL.frame_width;
    let Some(cfg) = config() else {
        eprintln!("SKIPPED: KickAss or ROMs not configured in c64.toml.");
        return;
    };
    let tmp = TempDir::new();
    let project = Project::create(
        &tmp.0,
        "Picture",
        ProjectKind::Assembler,
        crate::project::AssemblerKind::KernalKompiler,
    )
    .unwrap();
    let path = project::create_file(&project.root, "title.bitmap").unwrap();
    let mut editor = crate::asset_ui::AssetEditor::open(&path, None, Default::default()).unwrap();
    let picture = editor.bitmap_mut();
    picture.border = 6;
    picture.set_multicolor(multicolor);
    picture.background = 11;
    for i in 0..320i32 {
        picture.paint([(i, i * 199 / 319, (i / 20) as u8)], Clash::Replace);
        picture.paint([(319 - i, i * 199 / 319, 7)], Clash::Replace);
        picture.paint([(i, 0, 13), (i, 199, 10)], Clash::Replace);
    }
    let picture = picture.clone();
    editor.save().unwrap();

    let main = project.main_path().unwrap();
    // The colour RAM and the background, then the mode.
    let (more, mode) = if multicolor {
        let copy: String = ["", "+$100", "+$200", "+$2e8"]
            .iter()
            .map(|at| format!("lda title_color_ram{at},x\nsta $d800{at},x\n"))
            .collect();
        let more = format!("lda #title_background\nsta $d021\nldx #0\nmore: {copy}inx\nbne more\n");
        (more, "$18")
    } else {
        (String::new(), "$08")
    };
    let source = "* = $0801\n\
         .byte $0b,$08,$0a,$00,$9e,$32,$30,$36,$34,$00,$00,$00 // SYS 2064\n\
         * = $0810\n\
         start:  sei\n\
         MORE\
         \x20       lda #title_border\n\
         \x20       sta $d020\n\
         \x20       ldx #0\n\
         copy:   lda title_colors,x\n\
         \x20       sta $0400,x\n\
         \x20       lda title_colors+$100,x\n\
         \x20       sta $0500,x\n\
         \x20       lda title_colors+$200,x\n\
         \x20       sta $0600,x\n\
         \x20       lda title_colors+$2e8,x\n\
         \x20       sta $06e8,x\n\
         \x20       inx\n\
         \x20       bne copy\n\
         \x20       lda #$3b\n\
         \x20       sta $d011\n\
         \x20       lda #MODE\n\
         \x20       sta $d016\n\
         \x20       lda #$18\n\
         \x20       sta $d018\n\
         wait:   jmp wait\n\
         * = $2000\n\
         #import \"title.bitmap.asm\"\n";
    let source = source.replace("MORE", &more).replace("MODE", mode);
    std::fs::write(&main, source).unwrap();
    let build = c64_toolchain::builtin::assemble(&main, &project.root.join("build")).unwrap();
    assert!(build.success, "{}", build.log);

    let (roms, errors) = cfg.load_roms();
    assert!(errors.is_empty(), "{errors:?}");
    let mut c64 = c64_core::C64::with_roms(roms);
    assert!(c64.run_until_basic_ready(5_000_000));
    c64.load_and_launch(&std::fs::read(build.prg.unwrap()).unwrap())
        .unwrap();
    c64.run_for(3_000_000);
    let frame = c64.mem.vic.frame();
    let same = |left: usize, top: usize| {
        (0..bitmap::HEIGHT).all(|y| {
            (0..bitmap::WIDTH).all(|x| {
                frame[(top + y) * FRAME_WIDTH + left + x]
                    == picture.get(x / picture.pixel_width(), y)
            })
        })
    };
    let rows = frame.len() / FRAME_WIDTH - bitmap::HEIGHT;
    let (left, top) = (0..=rows)
        .flat_map(|top| (1..=FRAME_WIDTH - bitmap::WIDTH).map(move |left| (left, top)))
        .find(|&(left, top)| same(left, top))
        .expect("the picture is not on the screen");
    assert_eq!(frame[top * FRAME_WIDTH + left - 1], 6, "border");
}

#[test]
fn quick_snapshot_restores_the_machine() {
    // Without ROMs: $1000 inc $2000; jmp $1000.
    let emu = Emulator::start(c64_core::Roms::default(), || {});
    emu.send(Command::LoadPrg(vec![
        0x00, 0x10, 0xee, 0x00, 0x20, 0x4c, 0x00, 0x10,
    ]));
    let mut stop = emu.snapshot().stop_id;
    for _ in 0..5 {
        emu.send(Command::Step);
        stop = wait_stop(&emu, stop).stop_id;
    }
    emu.send(Command::QuickSave);
    let start = Instant::now();
    while emu.snapshot().slots[0].is_none() {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    }
    let saved = emu.snapshot();
    assert_eq!(saved.slots[0].map(|s| s.cycles), Some(saved.cpu.cycles));
    for _ in 0..7 {
        emu.send(Command::Step);
        stop = wait_stop(&emu, stop).stop_id;
    }
    assert_ne!(emu.snapshot().ram[0x2000], saved.ram[0x2000]);

    emu.send(Command::QuickLoad);
    let back = wait_stop(&emu, stop);
    assert_eq!(back.cpu, saved.cpu);
    assert_eq!(back.ram[0x2000], saved.ram[0x2000]);
    assert!(
        back.message.as_ref().is_some_and(|m| !m.1),
        "{:?}",
        back.message
    );
}

/// A music from the editor, played by a program on the whole machine: from the
/// interrupt (`.asm` export) and from the `.bin` at $1000.
#[test]
fn music_from_the_editor_in_a_program() {
    use crate::asset_ui::AssetEditor;
    use crate::assets::music::Row;
    let Some(cfg) = config() else {
        eprintln!("SKIPPED: KickAss or ROMs not configured in c64.toml.");
        return;
    };
    let tmp = TempDir::new();
    let project = Project::create(
        &tmp.0,
        "Music",
        ProjectKind::Assembler,
        crate::project::AssemblerKind::KernalKompiler,
    )
    .unwrap();
    let path = project::create_file(&project.root, "tune.music").unwrap();
    let mut editor = AssetEditor::open(&path, None, Default::default()).unwrap();
    let music = editor.music_mut();
    for (voice, row, text) in [
        (0, 0, "A-4 02 ..."),
        (1, 0, "C-3 01 ..."),
        (0, 8, "C-5 .. ..."),
    ] {
        music.patterns[voice][row] = Row::parse(text).unwrap();
    }
    editor.save().unwrap();

    let main = project.main_path().unwrap();
    let start = "* = $0801\n .word next, 10\n .byte $9e\n .text \"2064\"\n .byte 0\n\
                 next: .word 0\n* = $0810\n";
    let programs = [
        format!(
            "{start} sei\n lda #0\n jsr tune_init\n lda #<irq\n sta $0314\n\
             \x20lda #>irq\n sta $0315\n cli\nwait: jmp wait\n\
             irq: jsr tune_play\n jmp $ea31\n#import \"tune.music.asm\"\n"
        ),
        format!(
            "{start} sei\n lda #0\n jsr $1000\n lda #<irq\n sta $0314\n\
             \x20lda #>irq\n sta $0315\n cli\nwait: jmp wait\n\
             irq: jsr $1003\n jmp $ea31\n* = $1000\n.import binary \"tune.music.bin\"\n"
        ),
    ];
    for program in programs {
        std::fs::write(&main, program).unwrap();
        let build = c64_toolchain::builtin::assemble(&main, &project.root.join("build")).unwrap();
        assert!(build.success, "{}", build.log);
        let mut c64 = c64_core::C64::with_roms(cfg.load_roms().0);
        assert!(c64.run_until_basic_ready(5_000_000));
        c64.load_and_launch(&std::fs::read(build.prg.unwrap()).unwrap())
            .unwrap();
        let (mut notes, mut filtered) = (Vec::new(), false);
        for _ in 0..80 {
            c64.run_for(19_656);
            let v = c64.mem.sid.voice_view(0);
            if v.control & 1 != 0 && notes.last() != Some(&v.freq) {
                notes.push(v.freq);
            }
            filtered |= c64.mem.sid.filter_view().res_filt & 1 != 0;
        }
        assert_eq!(notes, [7493, 8910], "A-4 then C-5");
        assert!(filtered && c64.mem.sid.voice_view(1).envelope > 0);
    }
}

/// What the IDE writes itself (new project, exports of the sprite, font and
/// music editors) builds with the built-in assembler, and with KickAss unchanged:
/// same bytes.
#[test]
fn generated_sources_build_with_every_assembler() {
    use crate::assets::{bitmap::Bitmap, font::Font, music::Music, sprites::SpriteSheet};
    let tmp = TempDir::new();
    let project = Project::create(
        &tmp.0,
        "Both",
        ProjectKind::Assembler,
        crate::project::AssemblerKind::KernalKompiler,
    )
    .unwrap();
    let main = project.main_path().unwrap();
    let root = &project.root;
    let sprites = SpriteSheet::default().to_asm("player.sprites");
    let font = Font::default().to_asm("letters.font");
    std::fs::write(root.join("player.asm"), sprites).unwrap();
    std::fs::write(root.join("letters.asm"), font).unwrap();
    let picture = Bitmap::default().to_asm("title.bitmap");
    std::fs::write(root.join("title.asm"), picture).unwrap();
    let mut music = Music::default();
    music.patterns[0][3] = crate::assets::music::Row::parse("C-4 03 120").unwrap();
    std::fs::write(root.join("tune.asm"), music.to_asm("tune.music")).unwrap();
    // Written for NTSC and adapted: both tables, and $02A6 read at init.
    (music.standard, music.adapt) = (c64_core::VideoStandard::Ntsc, true);
    std::fs::write(root.join("both.asm"), music.to_asm("both.music")).unwrap();
    let mut text = std::fs::read_to_string(&main).unwrap();
    text.push_str(
        "#import \"player.asm\"\n* = $2800\n#import \"letters.asm\"\n#import \"tune.asm\"\n\
         #import \"both.asm\"\n* = $6000\n#import \"title.asm\"\n",
    );
    std::fs::write(&main, text).unwrap();

    let ours = c64_toolchain::builtin::assemble(&main, &root.join("a")).unwrap();
    assert!(ours.success, "{}", ours.log);
    let read = |b: c64_toolchain::BuildOutput| std::fs::read(b.prg.unwrap()).unwrap();
    let ours = read(ours);

    // The same in the syntax of 64tass, after its own main program.
    let config_found = Config::load(Path::new("")).unwrap_or_default();
    if config_found.has_tass() {
        use crate::project::AssemblerKind::Tass;
        let other = Project::create(&tmp.0, "Tass", ProjectKind::Assembler, Tass).unwrap();
        for name in ["player", "letters", "tune", "both", "title"] {
            let text = std::fs::read_to_string(root.join(name).with_extension("asm")).unwrap();
            let text = crate::assets::source_for(Tass, text);
            std::fs::write(other.root.join(name).with_extension("asm"), text).unwrap();
        }
        let main = other.main_path().unwrap();
        let mut text = std::fs::read_to_string(&main).unwrap();
        text = text.replacen("\nstart\n", "\n* = $0810\nstart\n", 1);
        text.push_str(
            " .include \"player.asm\"\n* = $2800\n .include \"letters.asm\"\n\
             \x20.include \"tune.asm\"\n .include \"both.asm\"\n* = $6000\n\
             \x20.include \"title.asm\"\n",
        );
        std::fs::write(&main, text).unwrap();
        let tass = config_found.tass();
        let build = tass
            .assemble_with(&main, &other.root.join("a"), &[])
            .unwrap();
        assert!(build.success, "{}", build.log);
        assert!(read(build) == ours, "64tass gives other bytes");
    } else {
        eprintln!("SKIPPED: no 64tass.");
    }

    // The same with ACME, from another folder.
    if config_found.has_acme() {
        use crate::project::AssemblerKind::Acme;
        let other = Project::create(&tmp.0, "Acme", ProjectKind::Assembler, Acme).unwrap();
        std::fs::create_dir(other.root.join("data")).unwrap();
        let mut lines = std::collections::HashMap::new();
        for name in ["player", "letters", "tune", "both", "title"] {
            let text = std::fs::read_to_string(root.join(name).with_extension("asm")).unwrap();
            let path = other.root.join("data").join(name).with_extension("asm");
            std::fs::write(&path, crate::assets::source_for(Acme, text)).unwrap();
            let line = crate::assets::import_line(Acme, &path, Some(&other.root));
            lines.insert(name, line);
        }
        let main = other.main_path().unwrap();
        let mut text = std::fs::read_to_string(&main).unwrap();
        text = text.replacen("\nstart\n", "\n* = $0810\nstart\n", 1);
        let line = |name: &str| lines[name].as_str();
        text.push_str(&format!(
            "{}\n* = $2800\n{}\n{}\n{}\n* = $6000\n{}\n",
            line("player"),
            line("letters"),
            line("tune"),
            line("both"),
            line("title")
        ));
        std::fs::write(&main, text).unwrap();
        let build = config_found
            .acme()
            .assemble_with(&main, &other.root.join("a"), &[])
            .unwrap();
        assert!(build.success, "{}", build.log);
        assert!(build.diagnostics.is_empty(), "{:?}", build.diagnostics);
        assert!(read(build) == ours, "ACME gives other bytes");
    } else {
        eprintln!("SKIPPED: no ACME.");
    }

    let Some(cfg) = config() else {
        eprintln!("SKIPPED: KickAss or ROMs not configured in c64.toml.");
        return;
    };
    let theirs = cfg
        .kickass()
        .unwrap()
        .assemble(&main, &root.join("b"))
        .unwrap();
    assert!(theirs.success, "{}", theirs.log);
    assert_eq!(ours, read(theirs));
}

#[test]
fn breakpoints_and_stepping_through_basic() {
    debug_basic(c64_core::Machine::C64, c64_toolchain::Assembler::Basic);
}

/// The same on a Plus/4, in BASIC 3.5 (decision 0027).
#[test]
fn breakpoints_and_stepping_through_basic_3_5() {
    debug_basic(c64_core::Machine::Plus4, c64_toolchain::Assembler::Basic35);
}

/// The same on a C128, in BASIC 7.0, whose variables are in RAM bank 1.
#[test]
fn breakpoints_and_stepping_through_basic_7() {
    debug_basic(c64_core::Machine::C128, c64_toolchain::Assembler::Basic7);
}

fn debug_basic(machine: c64_core::Machine, assembler: c64_toolchain::Assembler) {
    let Some(cfg) = config() else {
        eprintln!("SKIPPED: KickAss or ROMs not configured in c64.toml.");
        return;
    };
    let tmp = TempDir::new();
    let project = Project::create(
        &tmp.0,
        "Basic",
        ProjectKind::Basic,
        crate::project::AssemblerKind::KernalKompiler,
    )
    .unwrap();
    let main = project.main_path().unwrap();
    let source = "10 A=1:A$=\"HI\"+\"!\":DIM T(3):T(2)=.5\n\
                  20 FOR I=1 TO 3\n\
                  30 POKE 828,I: GOSUB 100: A=A+1\n\
                  40 NEXT\n\
                  50 GOTO 50\n\
                  \n\
                  100 FOR J=1 TO 2\n\
                  110 NEXT\n\
                  120 RETURN\n";
    std::fs::write(&main, source).unwrap();
    let build = assembler
        .assemble(&main, &project.root.join("build"))
        .unwrap();
    assert!(build.success, "{}", build.log);

    let (roms, errors) = cfg.load_roms();
    assert!(errors.is_empty(), "{errors:?}");
    if machine.has_ted() && !roms.missing_ted(c64_core::VideoStandard::Pal).is_empty() {
        eprintln!("SKIPPED: C16 / Plus/4 ROMs not configured in c64.toml.");
        return;
    }
    if machine == c64_core::Machine::C128 && !roms.missing_c128().is_empty() {
        eprintln!("SKIPPED: C128 ROMs not configured in c64.toml.");
        return;
    }
    let emu = Emulator::start(roms, || {});
    emu.send(Command::SetMachine(machine));
    let mut bps = crate::breakpoints::Breakpoints::default();
    bps.set_debug(build.debug);
    let send_breakpoints = |bps: &crate::breakpoints::Breakpoints| {
        emu.send(Command::SetBasicBreakpoints(bps.basic_break_map()));
    };
    // Sends a command, waits for the stop, returns the line of the source.
    let mut last_stop = emu.snapshot().stop_id;
    let mut go = |bps: &crate::breakpoints::Breakpoints, command: Command| {
        emu.send(command);
        let snap = wait_stop(&emu, last_stop);
        last_stop = snap.stop_id;
        let (file, line) = bps.execution_line(&snap).expect("line");
        assert!(c64_toolchain::same_file(&file, &main));
        line
    };
    let step = |kind| Command::BasicStep(kind);

    // The very first line stops before it runs.
    bps.toggle_line(&main, 1);
    send_breakpoints(&bps);
    let prg = std::fs::read(build.prg.unwrap()).unwrap();
    assert_eq!(go(&bps, Command::RunPrg(prg)), 1);
    let message = emu.snapshot().message.unwrap().0;
    assert!(message.contains("10"), "{message}");

    assert_eq!(go(&bps, step(StepKind::Into)), 2);
    assert_eq!(go(&bps, step(StepKind::Over)), 3);
    // Into the subroutine, which has a loop of its own, and out of it.
    assert_eq!(go(&bps, step(StepKind::Into)), 7);
    assert_eq!(go(&bps, step(StepKind::Over)), 8);
    assert_eq!(go(&bps, step(StepKind::Out)), 3);
    assert_eq!(go(&bps, step(StepKind::Over)), 4);
    // NEXT goes back to the line after the FOR; then over the GOSUB, the
    // loop in progress not being taken for a subroutine.
    assert_eq!(go(&bps, step(StepKind::Over)), 3);
    assert_eq!(go(&bps, step(StepKind::Over)), 4);

    // Run to the cursor, and a condition on the memory.
    let target = bps.addresses_for_line(&main, 9).into_iter().collect();
    assert_eq!(go(&bps, Command::RunToBasic(target)), 9);
    assert_eq!(emu.snapshot().ram[828], 3);
    bps.toggle_line(&main, 7);
    bps.set_line_condition(&main, 7, "[828] == 2");
    bps.toggle_line(&main, 1);
    send_breakpoints(&bps);
    let prg = std::fs::read(project.root.join("build/main.prg")).unwrap();
    assert_eq!(go(&bps, Command::RunPrg(prg)), 7);
    assert_eq!(emu.snapshot().ram[828], 2);

    // Conditions on the variables, the one of the loop included.
    for (condition, i) in [("I=3 AND J=3", 3), ("A == 2 && i < 3", 2)] {
        bps.set_line_condition(&main, 7, condition);
        send_breakpoints(&bps);
        let prg = std::fs::read(project.root.join("build/main.prg")).unwrap();
        assert_eq!(go(&bps, Command::RunPrg(prg)), 7, "{condition}");
        let snap = emu.snapshot();
        let peek = |a: u16| snap.cpu_view[usize::from(a)];
        let memory = crate::emulator::basic_memory(machine, &peek, &snap.ram, snap.ram1.as_deref());
        let shows = |text: &str| c64_toolchain::basic::inspect::watch(text, memory).unwrap();
        assert_eq!(shows("I"), i.to_string(), "{condition}");
        assert_eq!(
            (shows("A$"), shows("T(2)")),
            ("\"HI!\"".into(), "0.5".into())
        );
        assert_eq!(shows("ZZ"), "0 (not defined)");
        // The clock started with the machine, less than a minute ago.
        let clock: u32 = shows("TI").parse().unwrap();
        assert!((1..3600).contains(&clock), "TI = {clock}");
    }

    // A line that jumps to itself is entered each time.
    let target = bps.addresses_for_line(&main, 5).into_iter().collect();
    assert_eq!(go(&bps, Command::RunToBasic(target)), 5);
    assert_eq!(go(&bps, step(StepKind::Over)), 5);

    // Pause inside a statement, then step: the line is still known.
    emu.send(Command::Run);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(go(&bps, Command::Pause), 5);
    assert_eq!(go(&bps, step(StepKind::Over)), 5);
}

/// Decision 0033: a breakpoint on the 1541's processor, steps of the drive,
/// and editing its RAM. Needs the C64 and 1541 ROMs (no assembler).
#[test]
fn drive_breakpoints_and_steps() {
    use crate::emulator::{Break, BreakMap, PokeTarget};
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../c64.toml");
    let Some(cfg) = Config::load(&path)
        .ok()
        .filter(|c| c.roms.kernal.is_some() && c.roms.drive1541.is_some())
    else {
        eprintln!("SKIPPED: C64 and 1541 ROMs not configured in c64.toml.");
        return;
    };
    let (roms, errors) = cfg.load_roms();
    assert!(errors.is_empty(), "{errors:?}");
    let emu = Emulator::start(roms, || {});
    emu.send(Command::DrivePower(true));
    emu.send(Command::DriveDebug(true));
    emu.send(Command::Run);
    std::thread::sleep(Duration::from_millis(300));
    emu.send(Command::Pause);
    let snap = wait_stop(&emu, 0);
    let live = snap.drive_debug.clone().expect("drive published");
    assert!(!live.stopped);
    assert_eq!(snap.drive_stop, None);
    // The drive's IRQ handler runs every 10 ms.
    let irq = u16::from_le_bytes([live.mem[0xfffe], live.mem[0xffff]]);

    emu.send(Command::SetDriveBreakpoints(BreakMap::from([(
        irq,
        Break::always(),
    )])));
    emu.send(Command::Run);
    let snap = wait_stop(&emu, snap.stop_id);
    assert_eq!(snap.drive_stop, Some(irq));
    let d = snap.drive_debug.clone().unwrap();
    assert!(d.stopped);
    assert_eq!(d.cpu.pc, irq);
    assert!(
        snap.message
            .as_ref()
            .unwrap()
            .0
            .contains(&format!("${irq:04X}"))
    );

    // Step into: the next instruction of the handler.
    let len = c64_debug::disassemble(irq, |a| d.mem[usize::from(a)]).len();
    emu.send(Command::DriveStep(StepKind::Into));
    let snap = wait_stop(&emu, snap.stop_id);
    let d = snap.drive_debug.clone().unwrap();
    assert_eq!(d.cpu.pc, irq.wrapping_add(len));
    assert_eq!(snap.drive_stop, Some(d.cpu.pc));

    // Step out of the handler: after its RTI the stack is higher.
    emu.send(Command::SetDriveBreakpoints(BreakMap::new()));
    let sp = d.cpu.sp;
    emu.send(Command::DriveStep(StepKind::Out));
    let snap = wait_stop(&emu, snap.stop_id);
    let d = snap.drive_debug.clone().unwrap();
    assert!(d.stopped);
    assert!(d.cpu.sp > sp, "{:02X} {:02X}", d.cpu.sp, sp);

    // The drive's RAM is edited while paused (and its mirror follows).
    emu.send(Command::Poke(PokeTarget::DriveRam, 0x0700, 0x42));
    std::thread::sleep(Duration::from_millis(50));
    let d = emu.snapshot().drive_debug.clone().unwrap();
    assert_eq!((d.mem[0x0700], d.mem[0x0f00]), (0x42, 0x42));

    // Running again drops the stop.
    emu.send(Command::Run);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(emu.snapshot().drive_stop, None);
}
