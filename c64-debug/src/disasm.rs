//! 6510 disassembler, illegal opcodes included.
//!
//! Illegal opcodes are prefixed with an asterisk (`*LAX`).

use c64_i18n::tr;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Imp,
    Acc,
    Imm,
    Zp,
    Zpx,
    Zpy,
    Abs,
    Abx,
    Aby,
    Ind,
    Izx,
    Izy,
    Rel,
}

impl Mode {
    /// Size of the instruction in bytes.
    pub fn size(self) -> u16 {
        match self {
            Self::Imp | Self::Acc => 1,
            Self::Imm | Self::Zp | Self::Zpx | Self::Zpy | Self::Izx | Self::Izy | Self::Rel => 2,
            Self::Abs | Self::Abx | Self::Aby | Self::Ind => 3,
        }
    }

    /// Shape of the operand as written in a source, for example `$nnnn,X`.
    pub fn syntax(self) -> &'static str {
        match self {
            // `asl` alone: KickAss takes the `a` of `asl a` for a symbol.
            Self::Imp | Self::Acc => "",
            Self::Imm => "#$nn",
            Self::Zp => "$nn",
            Self::Zpx => "$nn,X",
            Self::Zpy => "$nn,Y",
            Self::Abs => "$nnnn",
            Self::Abx => "$nnnn,X",
            Self::Aby => "$nnnn,Y",
            Self::Ind => "($nnnn)",
            Self::Izx => "($nn,X)",
            Self::Izy => "($nn),Y",
            Self::Rel => tr!("label"),
        }
    }

    /// Name of the addressing mode, in the current language.
    pub fn name(self) -> &'static str {
        match self {
            Self::Imp => tr!("Implied"),
            Self::Acc => tr!("Accumulator"),
            Self::Imm => tr!("Immediate"),
            Self::Zp => tr!("Zero page"),
            Self::Zpx => tr!("Zero page,X"),
            Self::Zpy => tr!("Zero page,Y"),
            Self::Abs => tr!("Absolute"),
            Self::Abx => tr!("Absolute,X"),
            Self::Aby => tr!("Absolute,Y"),
            Self::Ind => tr!("Indirect"),
            Self::Izx => tr!("Indirect,X"),
            Self::Izy => tr!("Indirect,Y"),
            Self::Rel => tr!("Relative"),
        }
    }
}

/// Mnemonic (upper case), mode and illegal flag of an opcode.
pub fn opcode_info(opcode: u8) -> (&'static str, Mode, bool) {
    OPCODES[opcode as usize]
}

/// (mnemonic, mode, illegal)
type Op = (&'static str, Mode, bool);

const fn o(m: &'static str, mode: Mode) -> Op {
    (m, mode, false)
}

const fn x(m: &'static str, mode: Mode) -> Op {
    (m, mode, true)
}

use Mode::*;

#[rustfmt::skip]
const OPCODES: [Op; 256] = [
    // 0x00
    o("BRK", Imp), o("ORA", Izx), x("JAM", Imp), x("SLO", Izx), x("NOP", Zp),  o("ORA", Zp),  o("ASL", Zp),  x("SLO", Zp),
    o("PHP", Imp), o("ORA", Imm), o("ASL", Acc), x("ANC", Imm), x("NOP", Abs), o("ORA", Abs), o("ASL", Abs), x("SLO", Abs),
    // 0x10
    o("BPL", Rel), o("ORA", Izy), x("JAM", Imp), x("SLO", Izy), x("NOP", Zpx), o("ORA", Zpx), o("ASL", Zpx), x("SLO", Zpx),
    o("CLC", Imp), o("ORA", Aby), x("NOP", Imp), x("SLO", Aby), x("NOP", Abx), o("ORA", Abx), o("ASL", Abx), x("SLO", Abx),
    // 0x20
    o("JSR", Abs), o("AND", Izx), x("JAM", Imp), x("RLA", Izx), o("BIT", Zp),  o("AND", Zp),  o("ROL", Zp),  x("RLA", Zp),
    o("PLP", Imp), o("AND", Imm), o("ROL", Acc), x("ANC", Imm), o("BIT", Abs), o("AND", Abs), o("ROL", Abs), x("RLA", Abs),
    // 0x30
    o("BMI", Rel), o("AND", Izy), x("JAM", Imp), x("RLA", Izy), x("NOP", Zpx), o("AND", Zpx), o("ROL", Zpx), x("RLA", Zpx),
    o("SEC", Imp), o("AND", Aby), x("NOP", Imp), x("RLA", Aby), x("NOP", Abx), o("AND", Abx), o("ROL", Abx), x("RLA", Abx),
    // 0x40
    o("RTI", Imp), o("EOR", Izx), x("JAM", Imp), x("SRE", Izx), x("NOP", Zp),  o("EOR", Zp),  o("LSR", Zp),  x("SRE", Zp),
    o("PHA", Imp), o("EOR", Imm), o("LSR", Acc), x("ALR", Imm), o("JMP", Abs), o("EOR", Abs), o("LSR", Abs), x("SRE", Abs),
    // 0x50
    o("BVC", Rel), o("EOR", Izy), x("JAM", Imp), x("SRE", Izy), x("NOP", Zpx), o("EOR", Zpx), o("LSR", Zpx), x("SRE", Zpx),
    o("CLI", Imp), o("EOR", Aby), x("NOP", Imp), x("SRE", Aby), x("NOP", Abx), o("EOR", Abx), o("LSR", Abx), x("SRE", Abx),
    // 0x60
    o("RTS", Imp), o("ADC", Izx), x("JAM", Imp), x("RRA", Izx), x("NOP", Zp),  o("ADC", Zp),  o("ROR", Zp),  x("RRA", Zp),
    o("PLA", Imp), o("ADC", Imm), o("ROR", Acc), x("ARR", Imm), o("JMP", Ind), o("ADC", Abs), o("ROR", Abs), x("RRA", Abs),
    // 0x70
    o("BVS", Rel), o("ADC", Izy), x("JAM", Imp), x("RRA", Izy), x("NOP", Zpx), o("ADC", Zpx), o("ROR", Zpx), x("RRA", Zpx),
    o("SEI", Imp), o("ADC", Aby), x("NOP", Imp), x("RRA", Aby), x("NOP", Abx), o("ADC", Abx), o("ROR", Abx), x("RRA", Abx),
    // 0x80
    x("NOP", Imm), o("STA", Izx), x("NOP", Imm), x("SAX", Izx), o("STY", Zp),  o("STA", Zp),  o("STX", Zp),  x("SAX", Zp),
    o("DEY", Imp), x("NOP", Imm), o("TXA", Imp), x("XAA", Imm), o("STY", Abs), o("STA", Abs), o("STX", Abs), x("SAX", Abs),
    // 0x90
    o("BCC", Rel), o("STA", Izy), x("JAM", Imp), x("SHA", Izy), o("STY", Zpx), o("STA", Zpx), o("STX", Zpy), x("SAX", Zpy),
    o("TYA", Imp), o("STA", Aby), o("TXS", Imp), x("TAS", Aby), x("SHY", Abx), o("STA", Abx), x("SHX", Aby), x("SHA", Aby),
    // 0xA0
    o("LDY", Imm), o("LDA", Izx), o("LDX", Imm), x("LAX", Izx), o("LDY", Zp),  o("LDA", Zp),  o("LDX", Zp),  x("LAX", Zp),
    o("TAY", Imp), o("LDA", Imm), o("TAX", Imp), x("LAX", Imm), o("LDY", Abs), o("LDA", Abs), o("LDX", Abs), x("LAX", Abs),
    // 0xB0
    o("BCS", Rel), o("LDA", Izy), x("JAM", Imp), x("LAX", Izy), o("LDY", Zpx), o("LDA", Zpx), o("LDX", Zpy), x("LAX", Zpy),
    o("CLV", Imp), o("LDA", Aby), o("TSX", Imp), x("LAS", Aby), o("LDY", Abx), o("LDA", Abx), o("LDX", Aby), x("LAX", Aby),
    // 0xC0
    o("CPY", Imm), o("CMP", Izx), x("NOP", Imm), x("DCP", Izx), o("CPY", Zp),  o("CMP", Zp),  o("DEC", Zp),  x("DCP", Zp),
    o("INY", Imp), o("CMP", Imm), o("DEX", Imp), x("SBX", Imm), o("CPY", Abs), o("CMP", Abs), o("DEC", Abs), x("DCP", Abs),
    // 0xD0
    o("BNE", Rel), o("CMP", Izy), x("JAM", Imp), x("DCP", Izy), x("NOP", Zpx), o("CMP", Zpx), o("DEC", Zpx), x("DCP", Zpx),
    o("CLD", Imp), o("CMP", Aby), x("NOP", Imp), x("DCP", Aby), x("NOP", Abx), o("CMP", Abx), o("DEC", Abx), x("DCP", Abx),
    // 0xE0
    o("CPX", Imm), o("SBC", Izx), x("NOP", Imm), x("ISC", Izx), o("CPX", Zp),  o("SBC", Zp),  o("INC", Zp),  x("ISC", Zp),
    o("INX", Imp), o("SBC", Imm), o("NOP", Imp), x("SBC", Imm), o("CPX", Abs), o("SBC", Abs), o("INC", Abs), x("ISC", Abs),
    // 0xF0
    o("BEQ", Rel), o("SBC", Izy), x("JAM", Imp), x("ISC", Izy), x("NOP", Zpx), o("SBC", Zpx), o("INC", Zpx), x("ISC", Zpx),
    o("SED", Imp), o("SBC", Aby), x("NOP", Imp), x("ISC", Aby), x("NOP", Abx), o("SBC", Abx), o("INC", Abx), x("ISC", Abx),
];

/// A disassembled instruction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instruction {
    pub addr: u16,
    pub bytes: Vec<u8>,
    pub mnemonic: &'static str,
    pub illegal: bool,
    pub operand: String,
    /// Address designated by the operand (memory read or written, jump,
    /// branch), and the operand text before and after it.
    pub target: Option<Target>,
}

/// Address of an operand, to replace it with a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub addr: u16,
    pub prefix: &'static str,
    pub suffix: &'static str,
}

impl Instruction {
    pub fn len(&self) -> u16 {
        self.bytes.len() as u16
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Text of the instruction, for example `LDA ($20),Y` or `*LAX #$10`.
    pub fn text(&self) -> String {
        let star = if self.illegal { "*" } else { "" };
        if self.operand.is_empty() {
            format!("{star}{}", self.mnemonic)
        } else {
            format!("{star}{} {}", self.mnemonic, self.operand)
        }
    }

    /// Text with symbol names: `JSR colors`, `STA table+1,X`.
    /// Without a symbol for the address, same as [`Instruction::text`].
    pub fn text_with(&self, symbols: &crate::SymbolTable) -> String {
        let Some(t) = &self.target else {
            return self.text();
        };
        let Some(name) = symbols.name_for(t.addr) else {
            return self.text();
        };
        let star = if self.illegal { "*" } else { "" };
        format!("{star}{} {}{name}{}", self.mnemonic, t.prefix, t.suffix)
    }

    /// Bytes in hexadecimal, for example `B1 20`.
    pub fn hex(&self) -> String {
        self.bytes
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Disassembles the instruction at `addr`. `read` gives the byte at an address.
pub fn disassemble(addr: u16, read: impl Fn(u16) -> u8) -> Instruction {
    let opcode = read(addr);
    let (mnemonic, mode, illegal) = OPCODES[opcode as usize];
    let len = mode.size();
    let bytes: Vec<u8> = (0..len).map(|i| read(addr.wrapping_add(i))).collect();
    let b1 = bytes.get(1).copied().unwrap_or(0);
    let word = u16::from_le_bytes([b1, bytes.get(2).copied().unwrap_or(0)]);
    let target = |addr: u16, prefix, suffix| {
        Some(Target {
            addr,
            prefix,
            suffix,
        })
    };
    let target = match mode {
        Imp | Acc | Imm => None,
        Zp => target(b1 as u16, "", ""),
        Zpx => target(b1 as u16, "", ",X"),
        Zpy => target(b1 as u16, "", ",Y"),
        Abs => target(word, "", ""),
        Abx => target(word, "", ",X"),
        Aby => target(word, "", ",Y"),
        Ind => target(word, "(", ")"),
        Izx => target(b1 as u16, "(", ",X)"),
        Izy => target(b1 as u16, "(", "),Y"),
        Rel => target(addr.wrapping_add(2).wrapping_add(b1 as i8 as u16), "", ""),
    };
    let operand = match mode {
        Imp => String::new(),
        Acc => "A".into(),
        Imm => format!("#${b1:02X}"),
        Zp => format!("${b1:02X}"),
        Zpx => format!("${b1:02X},X"),
        Zpy => format!("${b1:02X},Y"),
        Abs => format!("${word:04X}"),
        Abx => format!("${word:04X},X"),
        Aby => format!("${word:04X},Y"),
        Ind => format!("(${word:04X})"),
        Izx => format!("(${b1:02X},X)"),
        Izy => format!("(${b1:02X}),Y"),
        Rel => {
            let target = addr.wrapping_add(2).wrapping_add(b1 as i8 as u16);
            format!("${target:04X}")
        }
    };
    Instruction {
        addr,
        bytes,
        mnemonic,
        illegal,
        operand,
        target,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dis(bytes: &[u8]) -> String {
        let mut mem = [0u8; 0x10000];
        mem[0x1000..0x1000 + bytes.len()].copy_from_slice(bytes);
        disassemble(0x1000, |a| mem[a as usize]).text()
    }

    #[test]
    fn official() {
        assert_eq!(dis(&[0xa9, 0x01]), "LDA #$01");
        assert_eq!(dis(&[0x8d, 0x20, 0xd0]), "STA $D020");
        assert_eq!(dis(&[0xb1, 0xfb]), "LDA ($FB),Y");
        assert_eq!(dis(&[0x6c, 0xfc, 0xff]), "JMP ($FFFC)");
        assert_eq!(dis(&[0x0a]), "ASL A");
        assert_eq!(dis(&[0x60]), "RTS");
        // Backward branch: $1002 - 2 = $1000.
        assert_eq!(dis(&[0xd0, 0xfe]), "BNE $1000");
    }

    #[test]
    fn symbols_replace_addresses() {
        let syms = crate::SymbolTable::new([
            ("colors", 0x0826, true),
            ("ptr", 0xfb, true),
            ("loop", 0x1000, true),
            ("table", 0x2000, true),
        ]);
        let dis = |bytes: &[u8]| {
            let mut mem = [0u8; 0x10000];
            mem[0x1000..0x1000 + bytes.len()].copy_from_slice(bytes);
            disassemble(0x1000, |a| mem[a as usize]).text_with(&syms)
        };
        assert_eq!(dis(&[0x20, 0x26, 0x08]), "JSR colors");
        assert_eq!(dis(&[0xb1, 0xfb]), "LDA (ptr),Y");
        assert_eq!(dis(&[0xd0, 0xfe]), "BNE loop");
        assert_eq!(dis(&[0x9d, 0x01, 0x20]), "STA table+1,X");
        assert_eq!(dis(&[0x8d, 0x20, 0xd0]), "STA $D020", "no symbol");
        assert_eq!(
            dis(&[0xa9, 0x26]),
            "LDA #$26",
            "never for an immediate value"
        );
        assert_eq!(dis(&[0x6c, 0x26, 0x08]), "JMP (colors)");
    }

    #[test]
    fn illegal_have_star() {
        assert_eq!(dis(&[0xa7, 0x10]), "*LAX $10");
        assert_eq!(dis(&[0xeb, 0x01]), "*SBC #$01");
        assert_eq!(dis(&[0x02]), "*JAM");
        assert_eq!(dis(&[0xea]), "NOP");
        assert_eq!(dis(&[0x1a]), "*NOP");
    }

    #[test]
    fn official_opcode_count() {
        // 151 official opcodes: 56 instructions with their modes.
        assert_eq!(OPCODES.iter().filter(|o| !o.2).count(), 151);
        let mut names: Vec<_> = OPCODES.iter().filter(|o| !o.2).map(|o| o.0).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 56);
    }
}
