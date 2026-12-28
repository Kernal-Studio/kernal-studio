//! Freezer cartridges against VICE: random writes to their registers, reads
//! and writes of every window, and presses of the freeze button must give
//! the same bytes on both sides (decision 0020). Skipped without VICE
//! (`[tests] vice`) or the ROMs.
//!
//! `C64_TEST_CARTRIDGE_CASES` sets the number of scripts for each board (40
//! by default).

use c64_core::CartType;
use c64_tests::cart_probe::{MAX_STEPS, Probe, Step, bank};

/// Places read and written, the same three in each window of 8K.
const OFFSETS: [u16; 3] = [0x0023, 0x1e45, 0x1f67];

/// What the script can read of the RAM of a board, I/O pages included.
const CLEARED: [u16; 13] = [
    0x0023, 0x1e00, 0x1e01, 0x1e02, 0x1e23, 0x1e45, 0x1e67, 0x1eff, 0x1f00, 0x1f23, 0x1f45, 0x1f67,
    0x1fff,
];

struct Board {
    kind: CartType,
    /// Type and subtype in the CRT file.
    id: (u16, u8),
    /// Levels of EXROM and GAME in the header.
    lines: [u8; 2],
    /// (load address, size) of each bank.
    chips: Vec<(u16, usize)>,
    /// Registers, and I/O addresses read and written besides [`OFFSETS`].
    registers: &'static [u16],
    /// Writes that give access to each bank of the RAM at $8000.
    ram: &'static [(u16, u8)],
    /// VICE never releases NMI after the first freeze.
    freeze_once: bool,
}

impl Board {
    fn crt(&self) -> Vec<u8> {
        let mut out = b"C64 CARTRIDGE   ".to_vec();
        out.extend(0x40u32.to_be_bytes());
        out.extend([1, self.id.1.min(1)]);
        out.extend(self.id.0.to_be_bytes());
        out.extend([self.lines[0], self.lines[1], self.id.1, 0, 0, 0, 0, 0]);
        out.resize(0x40, 0);
        let mut next = 0;
        for (number, &(load, size)) in self.chips.iter().enumerate() {
            let mut data = Vec::new();
            while data.len() < size {
                data.extend(bank(next));
                next += 1;
            }
            out.extend(b"CHIP");
            out.extend((size as u32 + 16).to_be_bytes());
            out.extend([0, 0]);
            // The two halves of 16K are in the same bank.
            let number = if load == 0xa000 { number - 1 } else { number };
            out.extend((number as u16).to_be_bytes());
            out.extend(load.to_be_bytes());
            out.extend((size as u16).to_be_bytes());
            out.extend(data);
        }
        out
    }

    /// Random steps. The first ones clear the RAM of the board, whose
    /// content is arbitrary at power-on.
    fn script(&self, random: &mut Random) -> Vec<Step> {
        let mut steps = Vec::new();
        for &(register, value) in self.ram {
            steps.push(Step::Write(register, value));
            steps.extend(CLEARED.map(|o| Step::Write(0x8000 + o, 0)));
        }
        if self.kind == CartType::KcsPower {
            steps = [0xdf23, 0xdf45, 0xdf67].map(|a| Step::Write(a, 0)).to_vec();
        }
        // Few freezes: each waits for a frame.
        let freezes = random.below(if self.freeze_once { 2 } else { 4 });
        while steps.len() < 250 {
            let window = random.pick(&[0x4000, 0x8000, 0x8000, 0xa000, 0xa000, 0xe000]);
            let io = random.pick(&[0xde23, 0xde45, 0xde67, 0xdf23, 0xdf45, 0xdf67]);
            let place = match random.below(4) {
                0 => io,
                1 => random.pick(self.registers),
                _ => window + random.pick(&OFFSETS),
            };
            steps.push(match random.below(10) {
                0..=1 => Step::Write(random.pick(self.registers), random.byte()),
                2 if place < 0xe000 => Step::Write(place, random.byte()),
                _ => Step::Read(place),
            });
        }
        for _ in 0..freezes {
            steps.insert(steps.len() / 2 + random.below(90), Step::Freeze);
        }
        steps = self.without_oddities(steps);
        steps.push(Step::Nmis);
        assert!(steps.len() <= MAX_STEPS);
        steps
    }

    /// Leaves out what is only an artefact of VICE.
    fn without_oddities(&self, steps: Vec<Step>) -> Vec<Step> {
        let mut out = Vec::new();
        // Bit 6 ends a freeze, bit 2 switches the register off.
        let (mut frozen, mut off) = (false, false);
        for step in steps {
            // The RAM at $A000 in Ultimax mode, where the PLA selects nothing:
            // VICE shows it when $DE00 is $22 during a freeze.
            if step == Step::Freeze && self.kind == CartType::NordicReplay {
                out.push(Step::Write(0xde00, 0));
            }
            match step {
                Step::Freeze => (frozen, off) = (true, false),
                Step::Write(0xde00, value)
                    if self.kind == CartType::NordicReplay && frozen && value & 0x67 == 0x22 =>
                {
                    continue;
                }
                Step::Write(0xde00, value) if !off => {
                    frozen &= value & 0x40 == 0;
                    off = value & 0x04 != 0;
                }
                _ => {}
            }
            out.push(step);
            // The C64 RAM still mixed with the one of the board, in Ultimax
            // mode, when $DE00 was $22 before the button.
            if step == Step::Freeze && self.kind == CartType::ActionReplay {
                out.push(Step::Write(0xde00, 0x23));
            }
        }
        out
    }

    fn compare(&self) {
        let Some(vice) = c64_tests::load_config().tests.vice else {
            println!("SKIPPED: [tests] vice is not set");
            return;
        };
        if c64_tests::boot_c64().is_none() {
            return;
        }
        let cases = std::env::var("C64_TEST_CARTRIDGE_CASES")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(40);
        let mut probe = Probe::start(&vice, &self.crt()).unwrap();
        assert_eq!(probe.cartridge().kind(), self.kind);
        let mut random = Random(0x1234_5678_9abc_def1);
        let mut report = String::new();
        let mut failed = 0;
        for case in 0..cases {
            let steps = self.script(&mut random);
            let differences = probe.run(&steps).unwrap();
            if let Some(d) = differences.first() {
                failed += 1;
                if failed <= 6 {
                    // What led there: the last writes, freezes and reads.
                    let before = &steps[d.step.saturating_sub(10)..=d.step];
                    report += &format!(
                        "case {case}: {} bytes differ, first ${:02X} in VICE, ${:02X} here: {before:X?}\n",
                        differences.len(),
                        d.vice,
                        d.ours
                    );
                }
            }
        }
        assert!(
            failed == 0,
            "{:?}: {failed} of {cases}\n{report}",
            self.kind
        );
    }
}

/// xorshift64.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 >> 16
    }

    fn byte(&mut self) -> u8 {
        self.next() as u8
    }

    fn below(&mut self, end: usize) -> usize {
        self.next() as usize % end
    }

    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())]
    }
}

const REPLAY_RAM: &[(u16, u8)] = &[(0xde00, 0x23)];
const RETRO_RAM: &[(u16, u8)] = &[
    (0xde00, 0x23),
    (0xde00, 0x2b),
    (0xde00, 0x33),
    (0xde00, 0x3b),
];

macro_rules! boards {
    ($($name:ident: $kind:ident, $id:expr, $lines:expr, $chips:expr, $registers:expr, $ram:expr;)*) => {
        $(#[test]
        fn $name() {
            Board {
                kind: CartType::$kind,
                id: $id,
                lines: $lines,
                chips: $chips,
                registers: &$registers,
                ram: $ram,
                freeze_once: matches!(
                    CartType::$kind,
                    CartType::ActionReplay3 | CartType::ActionReplay4
                ),
            }
            .compare();
        })*
    };
}

boards! {
    action_replay_5: ActionReplay, (1, 0), [0, 1], vec![(0x8000, 0x2000); 4], [0xde00, 0xdeff], REPLAY_RAM;
    atomic_power: AtomicPower, (9, 0), [0, 1], vec![(0x8000, 0x2000); 4], [0xde00, 0xdeff], REPLAY_RAM;
    retro_replay: RetroReplay, (36, 0), [0, 1], vec![(0x8000, 0x2000); 8], [0xde00, 0xde00, 0xde01, 0xde02], RETRO_RAM;
    nordic_replay: NordicReplay, (36, 1), [0, 1], vec![(0x8000, 0x2000); 8], [0xde00, 0xde00, 0xde01, 0xde02], RETRO_RAM;
    action_replay_3: ActionReplay3, (35, 0), [0, 1], vec![(0x8000, 0x2000); 2], [0xde00, 0xdeff], &[];
    action_replay_4: ActionReplay4, (30, 0), [0, 1], vec![(0x8000, 0x2000); 4], [0xde00, 0xdeff], &[];
    final_cartridge: FinalCartridge, (13, 0), [0, 0], vec![(0x8000, 0x4000)], [0xde00, 0xdf00, 0xdfff], &[];
    final_cartridge_3: FinalCartridge3, (3, 0), [1, 1], vec![(0x8000, 0x4000); 4], [0xdfff, 0xdfff, 0xdffe], &[];
    kcs_power: KcsPower, (2, 0), [0, 0], vec![(0x8000, 0x2000), (0xa000, 0x2000)], [0xde00, 0xde01, 0xde02, 0xde03, 0xdf80, 0xdfff], &[];
    super_snapshot_5: SuperSnapshot5, (20, 0), [0, 0], vec![(0x8000, 0x4000); 4], [0xde00, 0xdeff], &[(0xde00, 0x00)];
    freeze_frame: FreezeFrame, (45, 0), [0, 1], vec![(0x8000, 0x2000)], [0xde00, 0xdf00, 0xdfff], &[];
}
