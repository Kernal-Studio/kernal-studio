//! Klaus Dormann's 6502 functional test (6502_functional_test.bin).
//!
//! The binary is not versioned: its path comes from `[tests] dormann` in
//! `c64.toml` or from the `DORMANN_BIN` variable. It is the 64 KB image
//! assembled with the default options (loaded at $0000, started at $0400,
//! decimal mode tested). On success, the program loops on itself at
//! address $3469.

use c64_core::{Bus, Cpu, FlatRam};

const START: u16 = 0x0400;
const SUCCESS: u16 = 0x3469;
const MAX_CYCLES: u64 = 200_000_000;

#[test]
fn dormann_functional_test() {
    let Some(path) = c64_tests::dormann_path() else {
        eprintln!(
            "SKIPPED: Dormann binary not configured ([tests] dormann in c64.toml or DORMANN_BIN)."
        );
        return;
    };
    let image =
        std::fs::read(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    assert_eq!(image.len(), 0x10000, "expected a 64 KB image");

    let mut ram = FlatRam::new();
    ram.load(0, &image);
    let mut cpu = Cpu::new();
    cpu.pc = START;
    cpu.sp = 0xff;

    loop {
        let pc = cpu.pc;
        cpu.step(&mut ram);
        if cpu.pc == pc {
            // Trap: `JMP *` or a branch to itself.
            assert_eq!(
                pc,
                SUCCESS,
                "Dormann test failed: trap at ${pc:04X} (A=${:02X} X=${:02X} Y=${:02X} P=${:02X}, test #${:02X})",
                cpu.a,
                cpu.x,
                cpu.y,
                cpu.p,
                ram.peek(0x0200)
            );
            eprintln!("Dormann test passed in {} cycles.", cpu.cycles);
            return;
        }
        assert!(!cpu.jammed, "CPU jammed at ${pc:04X}");
        assert!(cpu.cycles < MAX_CYCLES, "too many cycles, PC=${pc:04X}");
    }
}
