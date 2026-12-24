//! Checks the sources of the public documentation packs, in the `docs`
//! repository next to this one (github.com/Kernal-Studio/docs): every
//! manual builds, the languages agree, links between the manuals lead to
//! existing pages, and the 6510 instruction set matches
//! the disassembler and the emulated CPU. Prints SKIPPED without that
//! repository.

use std::path::PathBuf;

use c64_core::{Cpu, FlatRam};
use c64_docs::instructions::{Extra, InstructionSet, Mode};
use c64_docs::pack::Pack;
use c64_docs::{authored, generated};

fn manuals() -> Option<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/manuals");
    if dir.is_dir() {
        Some(dir)
    } else {
        eprintln!("SKIPPED: no docs repository at {}", dir.display());
        None
    }
}

fn build(id: &str) -> Option<Vec<Pack>> {
    let dir = manuals()?.join(id);
    if !dir.is_dir() {
        eprintln!("SKIPPED: no manual {id}");
        return None;
    }
    Some(authored::build(&dir).unwrap())
}

fn instructions(id: &str) -> Option<InstructionSet> {
    let packs = build(id)?;
    let en = packs.iter().find(|p| p.manifest.lang == "en")?;
    en.instructions.clone()
}

#[test]
fn every_manual_builds_and_its_languages_agree() {
    let Some(dir) = manuals() else { return };
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let packs = authored::build(&path).unwrap_or_else(|e| panic!("{e}"));
        let anchors = |p: &Pack| -> Vec<String> {
            let m = generated::manual(p);
            m.sections.into_iter().map(|s| s.anchor).collect()
        };
        let first = &packs[0];
        for p in &packs[1..] {
            assert_eq!(
                anchors(first),
                anchors(p),
                "{}: anchors of {} and {} differ",
                path.display(),
                first.manifest.lang,
                p.manifest.lang
            );
            if let (Some(a), Some(b)) = (&first.instructions, &p.instructions) {
                let codes = |s: &InstructionSet| -> Vec<_> {
                    s.instructions
                        .iter()
                        .map(|i| (i.name.clone(), i.flags.clone(), i.opcodes.clone()))
                        .collect()
                };
                assert_eq!(codes(a), codes(b), "{}", path.display());
            }
        }
    }
}

#[test]
fn links_between_manuals_lead_somewhere() {
    let Some(dir) = manuals() else { return };
    let mut manuals = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let packs = authored::build(&entry.unwrap().path()).unwrap_or_else(|e| panic!("{e}"));
        manuals.extend(
            packs
                .iter()
                .map(|p| (p.manifest.lang.clone(), generated::manual(p))),
        );
    }
    let all: Vec<_> = manuals.iter().map(|(_, m)| m.clone()).collect();
    let mut problems = Vec::new();
    for (lang, m) in &manuals {
        for t in c64_docs::links::broken(m, &all) {
            problems.push(format!("{} ({lang}) -> {t}", m.id));
        }
    }
    assert!(
        problems.is_empty(),
        "broken links:\n{}",
        problems.join("\n")
    );
}

fn mode(m: c64_debug::Mode) -> Mode {
    use c64_debug::Mode as D;
    match m {
        D::Imp => Mode::Imp,
        D::Acc => Mode::Acc,
        D::Imm => Mode::Imm,
        D::Zp => Mode::Zp,
        D::Zpx => Mode::Zpx,
        D::Zpy => Mode::Zpy,
        D::Abs => Mode::Abs,
        D::Abx => Mode::Abx,
        D::Aby => Mode::Aby,
        D::Ind => Mode::Ind,
        D::Izx => Mode::Izx,
        D::Izy => Mode::Izy,
        D::Rel => Mode::Rel,
    }
}

#[test]
fn the_6510_set_matches_the_disassembler() {
    let Some(set) = instructions("6510") else {
        return;
    };
    assert_eq!(
        set.instructions
            .iter()
            .filter(|i| i.kind == c64_docs::instructions::Kind::Official)
            .count(),
        56
    );
    for op in 0..=255u8 {
        let (name, m, _) = c64_debug::opcode_info(op);
        let found = set
            .instructions
            .iter()
            .flat_map(|i| i.opcodes.iter())
            .find(|o| o.code == op);
        if name == "JAM" {
            assert!(found.is_none(), "${op:02X} is a JAM");
            continue;
        }
        let o = found.unwrap_or_else(|| panic!("opcode ${op:02X} ({name}) has no page"));
        assert_eq!(o.mode, mode(m), "${op:02X}");
    }
}

fn run(program: &[u8], x: u8, y: u8, pointer: u16) -> u32 {
    let mut ram = FlatRam::new();
    ram.load(0x0200, program);
    ram.mem[0x10] = pointer as u8;
    ram.mem[0x11] = (pointer >> 8) as u8;
    let mut cpu = Cpu::new();
    cpu.pc = 0x0200;
    cpu.sp = 0xfd;
    cpu.x = x;
    cpu.y = y;
    cpu.step(&mut ram)
}

/// The cycles of the 6510 pack are those of the emulated CPU.
#[test]
fn the_6510_cycles_match_the_core() {
    let Some(set) = instructions("6510") else {
        return;
    };
    for i in &set.instructions {
        for o in &i.opcodes {
            // Branch not taken: flags of a fresh CPU; the taken case is
            // avoided by a zero offset.
            let measured = run(&[o.code, 0x10, 0x02], 0, 0, 0x0300);
            let base = o.cycles as u32;
            match o.extra {
                Extra::Branch => assert!(
                    measured == base || measured == base + 1,
                    "{} ${:02X}",
                    i.name,
                    o.code
                ),
                _ => assert_eq!(measured, base, "{} ${:02X}", i.name, o.code),
            }
            // Page crossed: $02F0 + $20, or ($10) = $03FF + 1.
            let crossed = match o.mode {
                Mode::Abx => run(&[o.code, 0xf0, 0x02], 0x20, 0, 0),
                Mode::Aby => run(&[o.code, 0xf0, 0x02], 0, 0x20, 0),
                Mode::Izy => run(&[o.code, 0x10], 0, 1, 0x03ff),
                _ => continue,
            };
            let penalty = u32::from(o.extra == Extra::Page);
            assert_eq!(
                crossed,
                base + penalty,
                "{} ${:02X} page crossed",
                i.name,
                o.code
            );
        }
    }
}

/// The names KickAss gives to the illegal opcodes.
#[test]
fn kickass_names_of_the_6510_set() {
    let Some(set) = instructions("6510") else {
        return;
    };
    let op = |n: &str, m: Mode| {
        set.lookup(n)
            .unwrap_or_else(|| panic!("{n}"))
            .opcodes
            .iter()
            .find(|o| o.mode == m)
            .map(|o| o.code)
    };
    assert_eq!(op("lda", Mode::Imm), Some(0xa9));
    assert_eq!(op("nop", Mode::Imp), Some(0xea));
    assert_eq!(op("nop", Mode::Imm), Some(0x80));
    assert_eq!(op("sbc", Mode::Imm), Some(0xe9));
    assert_eq!(op("sbc2", Mode::Imm), Some(0xeb));
    assert_eq!(op("anc2", Mode::Imm), Some(0x2b));
    assert_eq!(op("sbx", Mode::Imm), Some(0xcb));
    assert_eq!(op("ISB", Mode::Aby), Some(0xfb));
    assert!(set.lookup("jam").is_none());
}
