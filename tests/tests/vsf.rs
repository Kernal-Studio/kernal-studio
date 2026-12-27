//! VICE snapshots (`.vsf`, decision 0014): a snapshot written by VICE is
//! loaded into our emulator, and one of ours into VICE; both then run the
//! same, instruction by instruction. Skipped if VICE or the ROMs are not
//! configured.

use c64_core::VideoStandard;
use c64_tests::load_config;
use c64_tests::trace::Session;

fn session(standard: VideoStandard) -> Option<Session> {
    let Some(vice) = load_config().tests.vice else {
        eprintln!("SKIPPED: no VICE ([tests] vice in c64.toml).");
        return None;
    };
    Some(Session::start_with(&vice, standard).unwrap_or_else(|e| panic!("{e}")))
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ks-vsf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn assert_same(report: c64_tests::trace::Report) {
    if let Some(d) = report.divergence {
        panic!("{d}");
    }
    assert!(
        report.ram_differences.is_empty(),
        "RAM differs: {:02X?}",
        &report.ram_differences[..report.ram_differences.len().min(16)]
    );
}

/// When the snapshot is taken.
#[derive(Debug, Clone, Copy)]
enum When {
    /// In the middle of the RAM test.
    Boot,
    /// Idle, the cursor blinking. The way there is not compared step by
    /// step: `vice_traces` does it, on PAL and NTSC.
    Ready,
}

/// Both sides at the instant `when`, checked to be the same.
fn session_at(standard: VideoStandard, when: When) -> Option<Session> {
    let mut s = session(standard)?;
    let instructions = match when {
        When::Boot => 20_000,
        When::Ready => {
            let (vice, ours) = s.run_to_ready().unwrap();
            assert_eq!(vice, ours, "boot time");
            42_000
        }
    };
    assert_same(s.compare(instructions, 4, false).unwrap());
    Some(s)
}

/// A snapshot written by VICE, loaded here, runs as in VICE.
fn vice_snapshot_runs_here(standard: VideoStandard, when: When) {
    let Some(mut s) = session_at(standard, when) else {
        return;
    };
    let path = scratch(&format!("from-vice-{standard:?}-{when:?}.vsf"));
    s.vice.dump(&path).unwrap();
    let mut ours = c64_tests::boot_c64().expect("ROMs");
    ours.set_video_standard(standard);
    let warnings = ours.load_vsf(&std::fs::read(&path).unwrap()).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    s.c64 = ours;
    assert_same(s.compare(300_000, 8, false).unwrap());
}

/// A snapshot written here, loaded into VICE, runs as here.
fn our_snapshot_runs_in_vice(standard: VideoStandard, when: When) {
    let Some(mut s) = session_at(standard, when) else {
        return;
    };
    let path = scratch(&format!("to-vice-{standard:?}-{when:?}.vsf"));
    std::fs::write(&path, s.c64.save_vsf()).unwrap();
    s.vice
        .undump(&path)
        .unwrap_or_else(|e| panic!("{e}: {}", path.display()));
    assert_same(s.compare(300_000, 8, false).unwrap());
}

#[test]
fn vice_snapshot_during_the_boot() {
    vice_snapshot_runs_here(VideoStandard::Pal, When::Boot);
}

#[test]
fn vice_snapshot_at_ready() {
    vice_snapshot_runs_here(VideoStandard::Pal, When::Ready);
}

#[test]
fn vice_ntsc_snapshot_at_ready() {
    vice_snapshot_runs_here(VideoStandard::Ntsc, When::Ready);
}

#[test]
fn our_snapshot_during_the_boot() {
    our_snapshot_runs_in_vice(VideoStandard::Pal, When::Boot);
}

#[test]
fn our_snapshot_at_ready() {
    our_snapshot_runs_in_vice(VideoStandard::Pal, When::Ready);
}

#[test]
fn our_ntsc_snapshot_at_ready() {
    our_snapshot_runs_in_vice(VideoStandard::Ntsc, When::Ready);
}

/// Runs both sides, compared, until our beam is on `line` at `cycle`. The
/// step of the program must reach every cycle of a line after some frames.
fn run_to(s: &mut Session, line: u16, cycle: u8) {
    for _ in 0..50_000 {
        let (l, c) = s.c64.mem.beam();
        if (l, c) == (line, cycle) {
            return;
        }
        // Each comparison reads the whole RAM: one instruction at a time only
        // near `line`, else 20 per line (25 fit in one without a badline).
        let lines = s.c64.timing().lines_per_frame;
        let away = u64::from((line + lines - l) % lines);
        let count = (away.saturating_sub(1) * 20).max(1);
        assert_same(s.compare(count, 4, false).unwrap());
    }
    panic!("line {line}, cycle {cycle} never reached");
}

/// Snapshots taken where badlines start and stop being allowed (lines $30 and
/// $F7), in the lower border and at the end of the frame, both ways. VICE must
/// not be told that badlines are allowed after line $F7: it would see one
/// wherever YSCROLL matches.
fn snapshots_around_the_badlines(standard: VideoStandard) {
    let Some(mut s) = session(standard) else {
        return;
    };
    // * = $1000; loop: nop; jmp loop
    let (vice, ours, ..) = s
        .load_program(&[0x00, 0x10, 0xea, 0x4c, 0x00, 0x10])
        .unwrap();
    assert_eq!(vice, ours, "boot time");
    let t = s.c64.timing();
    let (last_line, last_cycle) = (t.lines_per_frame - 1, t.cycles_per_line - 1);
    for (line, cycle) in [
        // VICE already counts the next line on the last cycle.
        (0x2f, last_cycle),
        (0x32, last_cycle),
        (0x33, last_cycle),
        (0xf7, last_cycle - 1),
        (0xf7, last_cycle),
        (0xf8, 0),
        (0xfa, last_cycle),
        (0xfb, 20),
        (last_line - 1, last_cycle),
        (last_line, last_cycle),
        (0, 0),
    ] {
        println!("{standard:?}: line {line}, cycle {cycle}");
        run_to(&mut s, line, cycle);
        let path = scratch(&format!("border-to-vice-{standard:?}.vsf"));
        std::fs::write(&path, s.c64.save_vsf()).unwrap();
        s.vice.undump(&path).unwrap();
        assert_same(s.compare(10_000, 4, false).unwrap());

        run_to(&mut s, line, cycle);
        let path = scratch(&format!("border-from-vice-{standard:?}.vsf"));
        s.vice.dump(&path).unwrap();
        s.c64.load_vsf(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(s.c64.mem.beam(), (line, cycle));
        assert_same(s.compare(10_000, 4, false).unwrap());

        // Our own file, loaded here.
        run_to(&mut s, line, cycle);
        let file = s.c64.save_vsf();
        s.c64.load_vsf(&file).unwrap();
        assert_same(s.compare(10_000, 4, false).unwrap());
    }
}

#[test]
fn snapshots_around_the_badlines_pal() {
    snapshots_around_the_badlines(VideoStandard::Pal);
}

#[test]
fn snapshots_around_the_badlines_ntsc() {
    snapshots_around_the_badlines(VideoStandard::Ntsc);
}

/// Writes VICE snapshots after many instructions (to read VICE's tables).
#[test]
#[ignore]
fn vsf_probe() {
    for (standard, tag) in [(VideoStandard::Pal, "pal"), (VideoStandard::Ntsc, "ntsc")] {
        let Some(mut s) = session(standard) else {
            return;
        };
        s.compare(20_000, 4, false).unwrap();
        for n in 0..if tag == "pal" { 300 } else { 3000 } {
            s.compare(1, 4, false).unwrap();
            let path = scratch(&format!("{tag}-{n}.vsf"));
            s.vice.dump(&path).unwrap();
            if n == 0 {
                println!("{}", path.display());
            }
        }
    }
}

/// Writes a VICE snapshot and one of ours at the same instants, to compare
/// them field by field.
#[test]
#[ignore]
fn vsf_pairs() {
    let standard = if std::env::var_os("VSF_NTSC").is_some() {
        VideoStandard::Ntsc
    } else {
        VideoStandard::Pal
    };
    let Some(mut s) = session(standard) else {
        return;
    };
    s.compare(650_000, 4, false).unwrap();
    for n in 0..40 {
        s.compare(1 + n % 3, 4, false).unwrap();
        let vice = scratch(&format!("pair-{n}-vice.vsf"));
        s.vice.dump(&vice).unwrap();
        std::fs::write(scratch(&format!("pair-{n}-ours.vsf")), s.c64.save_vsf()).unwrap();
        if n == 0 {
            println!("{}", vice.display());
        }
    }
}
