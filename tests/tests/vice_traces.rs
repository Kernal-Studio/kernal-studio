//! Traces compared with VICE: the boot up to READY. and
//! test programs, instruction by instruction (registers, 6510 port, elapsed
//! time), then the RAM. Skipped if VICE or the ROMs are not configured.
//! Detailed tool: `cargo run -p c64-tests --bin vice_trace`.

use c64_core::VideoStandard;
use c64_tests::trace::Session;
use c64_tests::vice_monitor::{MAX_STEPS, Regs};
use c64_tests::{four_at_a_time, kickass, load_config, vic_program};

fn session() -> Option<Session> {
    session_with(VideoStandard::Pal)
}

fn session_with(standard: VideoStandard) -> Option<Session> {
    let Some(vice) = load_config().tests.vice else {
        eprintln!("SKIPPED: no VICE ([tests] vice in c64.toml).");
        return None;
    };
    Some(Session::start_with(&vice, standard).unwrap_or_else(|e| panic!("{e}")))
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

/// Full boot: about 605,000 instructions until READY.
#[test]
fn boot_matches_vice_until_ready() {
    let Some(mut s) = session() else { return };
    assert_same(s.compare(610_000, 8, false).unwrap());
    let ready: Vec<u8> = c64_tests::screen_codes("READY.");
    assert_eq!(
        s.c64.mem.ram[0x0400 + 5 * 40..0x0400 + 5 * 40 + 6],
        ready[..]
    );
}

const PROGRAMS: [&str; 10] = [
    "raster",
    "sprites",
    "cia_irq",
    "cia_nmi_branch",
    "vic_bus",
    "sid_osc",
    "sid_env_write",
    "badline_fuzz",
    "fli",
    "sprite_fuzz",
];

#[test]
fn test_programs_match_vice() {
    let Some(ka) = kickass() else { return };
    four_at_a_time(&PROGRAMS, |name| {
        let Some(mut s) = session() else { return };
        let prg = vic_program(&ka, name);
        let (tv, to, _, _) = s.load_program(&prg).unwrap();
        assert_eq!(tv, to, "{name}: boot");
        assert_same(s.compare(instructions(name), 8, false).unwrap());
    });
}

/// The registers VICE prints while it runs are those it gives when it stops
/// after each instruction: interrupts, NMI on a branch, badlines, sprites.
#[test]
fn printed_steps_are_the_steps_of_vice() {
    let Some(ka) = kickass() else { return };
    four_at_a_time(
        &["raster", "cia_irq", "cia_nmi_branch", "sprite_fuzz"],
        |name| {
            let (Some(mut stopped), Some(mut printed)) = (session(), session()) else {
                return;
            };
            let prg = vic_program(&ka, name);
            stopped.load_program(&prg).unwrap();
            printed.load_program(&prg).unwrap();
            let steps = printed.vice.run_steps(MAX_STEPS).unwrap();
            assert_eq!(steps.len() as u64, MAX_STEPS);
            for (n, step) in steps.into_iter().enumerate() {
                let mut expected = stopped.vice.step().unwrap();
                // B and the unused bit do not exist in the register.
                expected.p |= 0x30;
                let step = Regs {
                    p: step.p | 0x30,
                    ..step
                };
                assert_eq!(step, expected, "{name}, instruction {n}");
            }
        },
    );
}

/// NTSC boot (VICE `-model ntsc`, a 6567R8): the KERNAL finds 263 lines,
/// with the same badlines and interrupts as VICE, cycle for cycle.
#[test]
fn ntsc_boot_matches_vice_until_ready() {
    let Some(mut s) = session_with(VideoStandard::Ntsc) else {
        return;
    };
    assert_same(s.compare(610_000, 8, false).unwrap());
    assert_eq!(s.c64.mem.ram[0x02a6], 0, "NTSC detected");
}

/// Instructions compared for a test program: enough to reach its end.
fn instructions(name: &str) -> u64 {
    match name {
        // 18 trials of about 10,000 instructions each.
        "sid_env_write" => 200_000,
        // Every combined waveform, the noise written back and refilled.
        "sid_combined" => 380_000,
        _ => 100_000,
    }
}

/// The test programs on NTSC. They are timed for PAL lines, so their
/// writes fall on other cycles: as many new cases.
#[test]
fn test_programs_match_vice_on_ntsc() {
    let Some(ka) = kickass() else { return };
    four_at_a_time(&PROGRAMS, |name| {
        let Some(mut s) = session_with(VideoStandard::Ntsc) else {
            return;
        };
        let prg = vic_program(&ka, name);
        let (tv, to, _, _) = s.load_program(&prg).unwrap();
        assert_eq!(tv, to, "{name}: boot");
        assert_same(s.compare(instructions(name), 8, false).unwrap());
    });
}

/// The SID test programs on both chips (VICE `-sidmodel`): combined
/// waveforms measured in VICE, noise register, TEST, envelopes, and the
/// accumulator the 8580 shows on OSC3 one cycle late (decision 0010).
#[test]
fn sid_programs_match_vice_on_both_models() {
    use c64_core::sid::SidModel;
    let Some(ka) = kickass() else { return };
    let Some(vice) = load_config().tests.vice else {
        eprintln!("SKIPPED: no VICE ([tests] vice in c64.toml).");
        return;
    };
    let cases = [SidModel::Mos6581, SidModel::Mos8580]
        .map(|model| ["sid_osc", "sid_env_write", "sid_combined"].map(|name| (model, name)));
    four_at_a_time(cases.as_flattened(), |&(model, name)| {
        let mut s = Session::start_machine(&vice, VideoStandard::Pal, false, model)
            .unwrap_or_else(|e| panic!("{e}"));
        let prg = vic_program(&ka, name);
        let (tv, to, _, _) = s.load_program(&prg).unwrap();
        assert_eq!(tv, to, "{name} on {model:?}: boot");
        assert_same(s.compare(instructions(name), 8, false).unwrap());
    });
}

/// The light pen latch triggered by CIA 1 (PB4 driven low on every cycle of
/// a line, a second edge, LP held low across the start of a frame), on the
/// first VIC-II generation and on the later one (VICE `-VICIImodel 8565`).
/// The grey dots of the later one only show in the picture: they are
/// compared with `vice_frames --new-vic` on `grey_dots` (decision 0008).
#[test]
fn light_pen_matches_vice_on_both_generations() {
    let Some(ka) = kickass() else { return };
    let Some(vice) = load_config().tests.vice else {
        eprintln!("SKIPPED: no VICE ([tests] vice in c64.toml).");
        return;
    };
    let prg = vic_program(&ka, "lightpen");
    four_at_a_time(&[false, true], |&new_vic| {
        let mut s = Session::start_model(&vice, VideoStandard::Pal, new_vic)
            .unwrap_or_else(|e| panic!("{e}"));
        if new_vic {
            s.c64.set_vic_model(c64_core::VicModel::New);
        }
        let (tv, to, _, _) = s.load_program(&prg).unwrap();
        assert_eq!(tv, to, "boot");
        // About 80 frames of `nop`s: up to the end of the program.
        assert_same(s.compare(900_000, 8, false).unwrap());
        assert_eq!(s.c64.mem.ram[0xc1ff], 1, "the program reached its end");
    });
}
