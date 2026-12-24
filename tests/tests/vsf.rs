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

/// A snapshot written by VICE, loaded here, runs as in VICE.
fn vice_snapshot_runs_here(standard: VideoStandard, after: u64) {
    let Some(mut s) = session(standard) else {
        return;
    };
    assert_same(s.compare(after, 4, false).unwrap());
    let path = scratch(&format!("from-vice-{after}.vsf"));
    s.vice.dump(&path).unwrap();
    let mut ours = c64_tests::boot_c64().expect("ROMs");
    ours.set_video_standard(standard);
    let warnings = ours.load_vsf(&std::fs::read(&path).unwrap()).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    s.c64 = ours;
    assert_same(s.compare(300_000, 8, false).unwrap());
}

/// A snapshot written here, loaded into VICE, runs as here.
fn our_snapshot_runs_in_vice(standard: VideoStandard, after: u64) {
    let Some(mut s) = session(standard) else {
        return;
    };
    assert_same(s.compare(after, 4, false).unwrap());
    let path = scratch(&format!("to-vice-{after}.vsf"));
    std::fs::write(&path, s.c64.save_vsf()).unwrap();
    s.vice
        .undump(&path)
        .unwrap_or_else(|e| panic!("{e}: {}", path.display()));
    assert_same(s.compare(300_000, 8, false).unwrap());
}

#[test]
fn vice_snapshot_during_the_boot() {
    vice_snapshot_runs_here(VideoStandard::Pal, 20_000);
}

#[test]
fn vice_snapshot_at_ready() {
    vice_snapshot_runs_here(VideoStandard::Pal, 650_000);
}

#[test]
fn vice_ntsc_snapshot_at_ready() {
    vice_snapshot_runs_here(VideoStandard::Ntsc, 650_000);
}

#[test]
fn our_snapshot_during_the_boot() {
    our_snapshot_runs_in_vice(VideoStandard::Pal, 20_000);
}

#[test]
fn our_snapshot_at_ready() {
    our_snapshot_runs_in_vice(VideoStandard::Pal, 650_000);
}

#[test]
fn our_ntsc_snapshot_at_ready() {
    our_snapshot_runs_in_vice(VideoStandard::Ntsc, 650_000);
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
