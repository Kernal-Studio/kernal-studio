//! Opcodes of the instructions, and characters of the texts.

use std::collections::HashMap;
use std::sync::OnceLock;

use c64_debug::{Mode, opcode_info};

/// Names of illegal opcodes that KickAss accepts besides those of the
/// disassembler.
const ALIASES: &[(&str, &str)] = &[
    ("ahx", "sha"),
    ("ane", "xaa"),
    ("asr", "alr"),
    ("axs", "sbx"),
    ("dcm", "dcp"),
    ("ins", "isc"),
    ("isb", "isc"),
    ("lae", "las"),
    ("lds", "las"),
    ("shs", "tas"),
];

/// Opcodes of an instruction, by addressing mode.
pub type Modes = HashMap<Mode, u8>;

/// Opcodes of the instruction `name` (lower case), if it exists.
pub fn instruction(name: &str) -> Option<&'static Modes> {
    static TABLE: OnceLock<HashMap<String, Modes>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut table: HashMap<String, Modes> = HashMap::new();
        // The official opcode of a mode wins, then the lowest.
        for want_illegal in [false, true] {
            for op in 0..=255u8 {
                let (name, mode, illegal) = opcode_info(op);
                // JAM has no name in KickAss.
                if illegal == want_illegal && name != "JAM" {
                    table
                        .entry(name.to_ascii_lowercase())
                        .or_default()
                        .entry(mode)
                        .or_insert(op);
                }
            }
        }
        table
    });
    let name = ALIASES
        .iter()
        .find(|(alias, _)| *alias == name)
        .map_or(name, |(_, n)| n);
    table.get(name)
}

/// Character encoding chosen with `.encoding`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Encoding {
    Ascii,
    PetsciiMixed,
    PetsciiUpper,
    #[default]
    ScreencodeMixed,
    ScreencodeUpper,
}

impl Encoding {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "ascii" => Self::Ascii,
            "petscii_mixed" => Self::PetsciiMixed,
            "petscii_upper" => Self::PetsciiUpper,
            "screencode_mixed" => Self::ScreencodeMixed,
            "screencode_upper" => Self::ScreencodeUpper,
            _ => return None,
        })
    }

    /// Byte of a character; `None` if the C64 does not have it.
    pub fn encode(self, c: char) -> Option<u8> {
        let screen = matches!(self, Self::ScreencodeMixed | Self::ScreencodeUpper);
        let mixed = matches!(self, Self::PetsciiMixed | Self::ScreencodeMixed);
        if c == '£' {
            return Some(match self {
                Self::Ascii => 0xa3,
                _ if screen => 0x1c,
                _ => 0x5c,
            });
        }
        let b = u8::try_from(c).ok().filter(|b| (0x20..0x7f).contains(b))?;
        Some(match b {
            b'a'..=b'z' if mixed && screen => b - 0x60,
            b'a'..=b'z' if mixed => b - 0x20,
            b'A'..=b'Z' if mixed && !screen => b + 0x80,
            b'A'..=b'Z' if screen && !mixed => b - 0x40,
            b'@' | b'[' | b']' if screen => b - 0x40,
            _ => b,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_instructions_are_complete() {
        // 151 official opcodes, one per (instruction, mode).
        let official = (0..=255u8).filter(|&op| !opcode_info(op).2);
        let mut count = 0;
        for op in official {
            let (name, mode, _) = opcode_info(op);
            assert_eq!(instruction(&name.to_lowercase()).unwrap()[&mode], op);
            count += 1;
        }
        assert_eq!(count, 151);
        assert!(instruction("jam").is_none());
        assert!(instruction("LDA").is_none());
    }

    #[test]
    fn aliases_exist() {
        for (alias, name) in ALIASES {
            assert!(instruction(name).is_some(), "{name}");
            assert_eq!(instruction(alias), instruction(name));
        }
    }

    #[test]
    fn encodings() {
        let e = |enc: &str, s: &str| -> Vec<u8> {
            let enc = Encoding::from_name(enc).unwrap();
            s.chars().map(|c| enc.encode(c).unwrap()).collect()
        };
        assert_eq!(
            e("screencode_mixed", "aA@[1_"),
            [1, 0x41, 0, 0x1b, 0x31, 0x5f]
        );
        assert_eq!(e("screencode_upper", "aA"), [0x61, 1]);
        assert_eq!(e("petscii_mixed", "aA@"), [0x41, 0xc1, 0x40]);
        assert_eq!(e("petscii_upper", "aA£"), [0x61, 0x41, 0x5c]);
        assert_eq!(Encoding::Ascii.encode('é'), None);
    }
}
