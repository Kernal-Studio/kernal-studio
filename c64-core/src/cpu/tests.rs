use super::*;
use crate::bus::FlatRam;

/// Base cycles of the 256 NMOS 6502 opcodes (no page crossed, branch not
/// taken). 0 = JAM. Table taken from the MOS documentation and from
/// "NMOS 6510 Unintended Opcodes".
#[rustfmt::skip]
const BASE_CYCLES: [u32; 256] = [
//  0  1  2  3  4  5  6  7  8  9  A  B  C  D  E  F
    7, 6, 0, 8, 3, 3, 5, 5, 3, 2, 2, 2, 4, 4, 6, 6, // 0
    2, 5, 0, 8, 4, 4, 6, 6, 2, 4, 2, 7, 4, 4, 7, 7, // 1
    6, 6, 0, 8, 3, 3, 5, 5, 4, 2, 2, 2, 4, 4, 6, 6, // 2
    2, 5, 0, 8, 4, 4, 6, 6, 2, 4, 2, 7, 4, 4, 7, 7, // 3
    6, 6, 0, 8, 3, 3, 5, 5, 3, 2, 2, 2, 3, 4, 6, 6, // 4
    2, 5, 0, 8, 4, 4, 6, 6, 2, 4, 2, 7, 4, 4, 7, 7, // 5
    6, 6, 0, 8, 3, 3, 5, 5, 4, 2, 2, 2, 5, 4, 6, 6, // 6
    2, 5, 0, 8, 4, 4, 6, 6, 2, 4, 2, 7, 4, 4, 7, 7, // 7
    2, 6, 2, 6, 3, 3, 3, 3, 2, 2, 2, 2, 4, 4, 4, 4, // 8
    2, 6, 0, 6, 4, 4, 4, 4, 2, 5, 2, 5, 5, 5, 5, 5, // 9
    2, 6, 2, 6, 3, 3, 3, 3, 2, 2, 2, 2, 4, 4, 4, 4, // A
    2, 5, 0, 5, 4, 4, 4, 4, 2, 4, 2, 4, 4, 4, 4, 4, // B
    2, 6, 2, 8, 3, 3, 5, 5, 2, 2, 2, 2, 4, 4, 6, 6, // C
    2, 5, 0, 8, 4, 4, 6, 6, 2, 4, 2, 7, 4, 4, 7, 7, // D
    2, 6, 2, 8, 3, 3, 5, 5, 2, 2, 2, 2, 4, 4, 6, 6, // E
    2, 5, 0, 8, 4, 4, 6, 6, 2, 4, 2, 7, 4, 4, 7, 7, // F
];

/// Sets up a CPU and a RAM: program at $0200.
fn setup(program: &[u8]) -> (Cpu, FlatRam) {
    let mut ram = FlatRam::new();
    ram.load(0x0200, program);
    let mut cpu = Cpu::new();
    cpu.pc = 0x0200;
    cpu.sp = 0xfd;
    (cpu, ram)
}

fn branch_taken(opcode: u8, p: u8) -> Option<bool> {
    let f = |flag| p & flag != 0;
    Some(match opcode {
        0x10 => !f(N),
        0x30 => f(N),
        0x50 => !f(V),
        0x70 => f(V),
        0x90 => !f(C),
        0xb0 => f(C),
        0xd0 => !f(Z),
        0xf0 => f(Z),
        _ => return None,
    })
}

#[test]
fn cycle_counts_for_all_opcodes() {
    for opcode in 0..=255u8 {
        if BASE_CYCLES[opcode as usize] == 0 {
            continue;
        }
        // Operand $0210 (or $10 in zero page); pointer ($10) -> $0300.
        let (mut cpu, mut ram) = setup(&[opcode, 0x10, 0x02]);
        ram.mem[0x10] = 0x00;
        ram.mem[0x11] = 0x03;
        let cycles = cpu.step(&mut ram);
        let expected =
            BASE_CYCLES[opcode as usize] + branch_taken(opcode, Cpu::new().p).map_or(0, u32::from);
        assert_eq!(cycles, expected, "opcode ${opcode:02X}");
        assert_eq!(cpu.cycles, cycles as u64);
    }
}

#[test]
fn page_cross_penalties() {
    // LDA $02F0,X with X=$20: page crossed, +1.
    let (mut cpu, mut ram) = setup(&[0xbd, 0xf0, 0x02]);
    cpu.x = 0x20;
    assert_eq!(cpu.step(&mut ram), 5);
    // STA $02F0,X: always 5, page crossed or not.
    let (mut cpu, mut ram) = setup(&[0x9d, 0xf0, 0x02]);
    cpu.x = 0x20;
    assert_eq!(cpu.step(&mut ram), 5);
    // LDA ($10),Y with page crossed: 6.
    let (mut cpu, mut ram) = setup(&[0xb1, 0x10]);
    ram.mem[0x10] = 0xff;
    ram.mem[0x11] = 0x03;
    cpu.y = 1;
    assert_eq!(cpu.step(&mut ram), 6);
    // Illegal NOP $02F0,X: a read, so the penalty applies too.
    let (mut cpu, mut ram) = setup(&[0x1c, 0xf0, 0x02]);
    cpu.x = 0x20;
    assert_eq!(cpu.step(&mut ram), 5);
    // LAX $02F0,Y.
    let (mut cpu, mut ram) = setup(&[0xbf, 0xf0, 0x02]);
    cpu.y = 0x20;
    assert_eq!(cpu.step(&mut ram), 5);
}

#[test]
fn branch_page_cross() {
    // BNE to the previous page: 2 + 1 (taken) + 1 (page).
    let (mut cpu, mut ram) = setup(&[0xd0, 0x80]);
    cpu.p &= !Z;
    assert_eq!(cpu.step(&mut ram), 4);
    assert_eq!(cpu.pc, 0x0202u16.wrapping_sub(0x80));
}

#[test]
fn taken_branch_without_page_cross_polls_irq_early() {
    let (mut cpu, mut ram) = setup(&[0xd0, 0x10, 0xd0, 0x80, 0xd0, 0x00]);
    cpu.p &= !Z;
    // Taken, same page: poll one cycle before the end.
    cpu.step(&mut ram);
    assert!(cpu.early_irq_poll);
    // Taken with a page crossing: normal poll.
    cpu.pc = 0x0202;
    cpu.step(&mut ram);
    assert!(!cpu.early_irq_poll);
    // Not taken: normal.
    cpu.pc = 0x0204;
    cpu.p |= Z;
    cpu.step(&mut ram);
    assert!(!cpu.early_irq_poll);
}

#[test]
fn bus_sequence_of_rmw_absolute_x() {
    // INC $02F0,X with X=$20: dummy read at $0210 before the right page.
    let (mut cpu, mut ram) = setup(&[0xfe, 0xf0, 0x02]);
    cpu.x = 0x20;
    ram.mem[0x0310] = 0x41;
    ram.log = Some(Vec::new());
    cpu.step(&mut ram);
    assert_eq!(
        ram.log.unwrap(),
        vec![
            (0x0200, 0xfe, false),
            (0x0201, 0xf0, false),
            (0x0202, 0x02, false),
            (0x0210, 0x00, false),
            (0x0310, 0x41, false),
            (0x0310, 0x41, true),
            (0x0310, 0x42, true),
        ]
    );
}

#[test]
fn bus_sequence_of_jsr_and_rts() {
    let (mut cpu, mut ram) = setup(&[0x20, 0x00, 0x03]);
    ram.mem[0x0300] = 0x60; // RTS
    ram.log = Some(Vec::new());
    cpu.step(&mut ram);
    assert_eq!(
        ram.log.take().unwrap(),
        vec![
            (0x0200, 0x20, false),
            (0x0201, 0x00, false),
            (0x01fd, 0x00, false),
            (0x01fd, 0x02, true),
            (0x01fc, 0x02, true),
            (0x0202, 0x03, false),
        ]
    );
    assert_eq!(cpu.pc, 0x0300);
    assert_eq!(cpu.sp, 0xfb);
    assert_eq!(cpu.step(&mut ram), 6);
    assert_eq!(cpu.pc, 0x0203);
    assert_eq!(cpu.sp, 0xfd);
}

#[test]
fn jmp_indirect_page_bug() {
    let (mut cpu, mut ram) = setup(&[0x6c, 0xff, 0x02]);
    ram.mem[0x02ff] = 0x34;
    ram.mem[0x0200] = 0x6c; // high byte read at $0200, not at $0300
    ram.mem[0x0300] = 0x99;
    cpu.step(&mut ram);
    assert_eq!(cpu.pc, 0x6c34);
}

fn run_adc(a: u8, v: u8, p: u8, sbc: bool) -> (u8, u8) {
    let (mut cpu, mut ram) = setup(&[if sbc { 0xe9 } else { 0x69 }, v]);
    cpu.a = a;
    cpu.p = p | U;
    cpu.step(&mut ram);
    (cpu.a, cpu.p)
}

#[test]
fn adc_binary_flags() {
    let (a, p) = run_adc(0x50, 0x50, 0, false);
    assert_eq!(a, 0xa0);
    assert_eq!(p & (N | V | C | Z), N | V);
    let (a, p) = run_adc(0xff, 0x01, 0, false);
    assert_eq!(a, 0x00);
    assert_eq!(p & (N | V | C | Z), C | Z);
    let (a, p) = run_adc(0x7f, 0x00, C, false);
    assert_eq!(a, 0x80);
    assert_eq!(p & (V | N), V | N);
}

#[test]
fn sbc_binary_flags() {
    let (a, p) = run_adc(0x50, 0xb0, C, true);
    assert_eq!(a, 0xa0);
    assert_eq!(p & (N | V | C), N | V);
    let (a, p) = run_adc(0x05, 0x05, C, true);
    assert_eq!(a, 0);
    assert_eq!(p & (Z | C), Z | C);
}

#[test]
fn decimal_mode() {
    assert_eq!(run_adc(0x09, 0x01, D, false).0, 0x10);
    assert_eq!(run_adc(0x58, 0x46, D | C, false).0, 0x05);
    // 99 + 01: A=00, C=1, but Z=0 on NMOS (Z comes from the binary result $9A).
    let (a, p) = run_adc(0x99, 0x01, D, false);
    assert_eq!(a, 0x00);
    assert_eq!(p & C, C);
    assert_eq!(p & Z, 0);
    assert_eq!(p & N, N);
    assert_eq!(run_adc(0x10, 0x01, D | C, true).0, 0x09);
    let (a, p) = run_adc(0x00, 0x01, D | C, true);
    assert_eq!(a, 0x99);
    assert_eq!(p & C, 0);
}

#[test]
fn illegal_opcodes() {
    // LAX $10
    let (mut cpu, mut ram) = setup(&[0xa7, 0x10]);
    ram.mem[0x10] = 0x81;
    cpu.step(&mut ram);
    assert_eq!((cpu.a, cpu.x), (0x81, 0x81));
    assert_eq!(cpu.p & N, N);

    // SAX $10
    let (mut cpu, mut ram) = setup(&[0x87, 0x10]);
    cpu.a = 0xf0;
    cpu.x = 0x3c;
    cpu.step(&mut ram);
    assert_eq!(ram.mem[0x10], 0x30);

    // DCP $10: decrements then compares.
    let (mut cpu, mut ram) = setup(&[0xc7, 0x10]);
    ram.mem[0x10] = 0x43;
    cpu.a = 0x42;
    cpu.step(&mut ram);
    assert_eq!(ram.mem[0x10], 0x42);
    assert_eq!(cpu.p & (Z | C), Z | C);

    // ISC $10: increments then subtracts.
    let (mut cpu, mut ram) = setup(&[0xe7, 0x10]);
    ram.mem[0x10] = 0x0f;
    cpu.a = 0x20;
    cpu.p |= C;
    cpu.step(&mut ram);
    assert_eq!(ram.mem[0x10], 0x10);
    assert_eq!(cpu.a, 0x10);

    // SLO $10: shifts then ORA.
    let (mut cpu, mut ram) = setup(&[0x07, 0x10]);
    ram.mem[0x10] = 0x81;
    cpu.a = 0x01;
    cpu.step(&mut ram);
    assert_eq!(ram.mem[0x10], 0x02);
    assert_eq!(cpu.a, 0x03);
    assert_eq!(cpu.p & C, C);

    // RLA $10: rotates then AND.
    let (mut cpu, mut ram) = setup(&[0x27, 0x10]);
    ram.mem[0x10] = 0x40;
    cpu.a = 0xff;
    cpu.p |= C;
    cpu.step(&mut ram);
    assert_eq!(ram.mem[0x10], 0x81);
    assert_eq!(cpu.a, 0x81);

    // SRE $10: shifts right then EOR.
    let (mut cpu, mut ram) = setup(&[0x47, 0x10]);
    ram.mem[0x10] = 0x03;
    cpu.a = 0xff;
    cpu.step(&mut ram);
    assert_eq!(ram.mem[0x10], 0x01);
    assert_eq!(cpu.a, 0xfe);
    assert_eq!(cpu.p & C, C);

    // RRA $10: rotates right then ADC (with the carry out of ROR).
    let (mut cpu, mut ram) = setup(&[0x67, 0x10]);
    ram.mem[0x10] = 0x03;
    cpu.a = 0x10;
    cpu.step(&mut ram);
    assert_eq!(ram.mem[0x10], 0x01);
    assert_eq!(cpu.a, 0x12);

    // ANC #$80: C gets bit 7.
    let (mut cpu, mut ram) = setup(&[0x0b, 0x80]);
    cpu.a = 0xff;
    cpu.step(&mut ram);
    assert_eq!(cpu.a, 0x80);
    assert_eq!(cpu.p & (C | N), C | N);

    // ALR #$03
    let (mut cpu, mut ram) = setup(&[0x4b, 0x03]);
    cpu.a = 0xff;
    cpu.step(&mut ram);
    assert_eq!(cpu.a, 0x01);
    assert_eq!(cpu.p & C, C);

    // ARR #$ff (binary) with C=1: A = $C0 >> ... ; C = bit 6, V = b6^b5.
    let (mut cpu, mut ram) = setup(&[0x6b, 0xff]);
    cpu.a = 0xc0;
    cpu.p |= C;
    cpu.step(&mut ram);
    assert_eq!(cpu.a, 0xe0);
    assert_eq!(cpu.p & (C | V | N), C | N);

    // SBX #$02: X = (A & X) - 2.
    let (mut cpu, mut ram) = setup(&[0xcb, 0x02]);
    cpu.a = 0x0f;
    cpu.x = 0xfc;
    cpu.step(&mut ram);
    assert_eq!(cpu.x, 0x0a);
    assert_eq!(cpu.p & C, C);

    // SHX $02F0,Y without page crossing: X & ($02 + 1).
    let (mut cpu, mut ram) = setup(&[0x9e, 0xf0, 0x02]);
    cpu.x = 0xff;
    cpu.y = 0x01;
    cpu.step(&mut ram);
    assert_eq!(ram.mem[0x02f1], 0x03);
}

#[test]
fn brk_and_rti() {
    let (mut cpu, mut ram) = setup(&[0x00, 0xea]);
    ram.mem[0xfffe] = 0x00;
    ram.mem[0xffff] = 0x04;
    ram.mem[0x0400] = 0x40; // RTI
    cpu.p = U | C;
    assert_eq!(cpu.step(&mut ram), 7);
    assert_eq!(cpu.pc, 0x0400);
    assert_eq!(cpu.p & I, I);
    // P pushed with B and U.
    assert_eq!(ram.mem[0x01fb], U | B | C);
    // The return address skips the padding byte.
    assert_eq!(ram.mem[0x01fc], 0x02);
    cpu.step(&mut ram);
    assert_eq!(cpu.pc, 0x0202);
    assert_eq!(cpu.p, U | C);
}

#[test]
fn php_plp_handle_b_and_u() {
    let (mut cpu, mut ram) = setup(&[0x08, 0x28]);
    cpu.p = U;
    cpu.step(&mut ram);
    assert_eq!(ram.mem[0x01fd], U | B);
    ram.mem[0x01fd] = 0xff;
    cpu.step(&mut ram);
    assert_eq!(cpu.p, !B);
}

#[test]
fn reset_sequence() {
    let mut ram = FlatRam::new();
    ram.mem[0xfffc] = 0xe2;
    ram.mem[0xfffd] = 0xfc;
    let mut cpu = Cpu::new();
    cpu.reset(&mut ram);
    assert_eq!(cpu.pc, 0xfce2);
    assert_eq!(cpu.sp, 0xfd);
    assert_eq!(cpu.cycles, 7);
    assert_eq!(cpu.p & I, I);
}

#[test]
fn irq_respects_i_flag_with_cli_delay() {
    // CLI ; NOP ; NOP
    let (mut cpu, mut ram) = setup(&[0x58, 0xea, 0xea]);
    ram.mem[0xfffe] = 0x00;
    ram.mem[0xffff] = 0x05;
    cpu.p = U | I;
    cpu.irq_masked_for_poll = true;
    cpu.set_irq(true);
    cpu.step(&mut ram); // CLI
    assert_eq!(cpu.pc, 0x0201);
    cpu.step(&mut ram); // the next NOP still executes
    assert_eq!(cpu.pc, 0x0202);
    assert_eq!(cpu.step(&mut ram), 7); // then the IRQ
    assert_eq!(cpu.pc, 0x0500);
    // P pushed without B.
    assert_eq!(ram.mem[0x01fb] & B, 0);
    // I is set: the still-active IRQ is no longer taken.
    ram.mem[0x0500] = 0xea;
    cpu.step(&mut ram);
    assert_eq!(cpu.pc, 0x0501);
}

#[test]
fn nmi_is_edge_triggered() {
    let (mut cpu, mut ram) = setup(&[0xea, 0xea, 0xea]);
    ram.mem[0xfffa] = 0x00;
    ram.mem[0xfffb] = 0x06;
    ram.mem[0x0600] = 0xea;
    ram.mem[0x0601] = 0xea;
    cpu.set_nmi(true);
    cpu.step(&mut ram);
    assert_eq!(cpu.pc, 0x0600);
    // Line still active: no new NMI.
    cpu.step(&mut ram);
    assert_eq!(cpu.pc, 0x0601);
}

#[test]
fn jam_halts_cpu() {
    let (mut cpu, mut ram) = setup(&[0x02, 0xea]);
    cpu.step(&mut ram);
    assert!(cpu.jammed);
    assert_eq!(cpu.pc, 0x0200);
    cpu.step(&mut ram);
    assert_eq!(cpu.pc, 0x0200);
    cpu.reset(&mut ram);
    assert!(!cpu.jammed);
}

#[test]
fn accesses_of_the_program_are_logged_without_fetches_and_dummy_reads() {
    let accesses = |program: &[u8], x: u8| {
        let (mut cpu, mut ram) = setup(program);
        cpu.x = x;
        cpu.accesses = Some(AccessLog::default());
        cpu.step(&mut ram);
        let log = cpu.accesses.unwrap();
        assert_eq!(log.pc, 0x0200);
        log.list
            .iter()
            .map(|a| (a.addr, a.write))
            .collect::<Vec<_>>()
    };
    // LDA $12FF,X with a page crossing: the read at $1200 is a dummy one.
    assert_eq!(accesses(&[0xbd, 0xff, 0x12], 1), [(0x1300, false)]);
    // INC $10: read, write back, write.
    assert_eq!(
        accesses(&[0xe6, 0x10], 0),
        [(0x10, false), (0x10, true), (0x10, true)]
    );
    // JSR: two pushes, no fetch and no dummy stack read.
    assert_eq!(
        accesses(&[0x20, 0x00, 0x30], 0),
        [(0x01fd, true), (0x01fc, true)]
    );
    // LDA $10,X: the read of the base address is a dummy one.
    assert_eq!(accesses(&[0xb5, 0x10], 2), [(0x12, false)]);
    // Without a log, nothing is recorded.
    let (mut cpu, mut ram) = setup(&[0xe6, 0x10]);
    cpu.step(&mut ram);
    assert!(cpu.accesses.is_none());
}
