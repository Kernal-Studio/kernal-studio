//! Which computer is emulated: a C64, a C128 in its C128 mode (decision
//! 0021), or a C16 or Plus/4 (decision 0022). Chosen per project; the C64
//! is the default.

/// The computer of a project.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Machine {
    #[default]
    C64,
    /// A flat C128 (8502, MMU 8722, 128 KB, VDC 8563 with 16 KB).
    C128,
    /// C16 or C116: 7501, TED, 16 KB.
    C16,
    /// Plus/4: 8501, TED, 64 KB, the 3-plus-1 ROMs.
    Plus4,
}

impl Machine {
    pub const ALL: [Machine; 4] = [Machine::C64, Machine::C128, Machine::C16, Machine::Plus4];

    /// Name shown to the user (the same in every language).
    pub fn name(self) -> &'static str {
        match self {
            Machine::C64 => "C64",
            Machine::C128 => "C128",
            Machine::C16 => "C16",
            Machine::Plus4 => "Plus/4",
        }
    }

    /// Name in text files (`c64`, `c128`).
    /// Symbols a build defines for this machine (decision 0022): its name,
    /// and `TED` for the C16 and the Plus/4, which run the same programs.
    pub fn build_symbols(self) -> &'static [&'static str] {
        match self {
            Machine::C64 => &["C64"],
            Machine::C128 => &["C128"],
            Machine::C16 => &["C16", "TED"],
            Machine::Plus4 => &["PLUS4", "TED"],
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Machine::C64 => "c64",
            Machine::C128 => "c128",
            Machine::C16 => "c16",
            Machine::Plus4 => "plus4",
        }
    }

    /// A machine built around the TED (C16, Plus/4).
    pub fn has_ted(self) -> bool {
        matches!(self, Machine::C16 | Machine::Plus4)
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.key() == key)
    }
}

/// Figures of the KERNAL and BASIC of a machine that the launch helpers
/// need (stock ROMs: KERNAL 901227-03 for the C64, 318020-05 for the C128).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rom {
    /// Start of BASIC programs (in RAM bank 0).
    pub basic_start: u16,
    /// Keyboard buffer, its count, its size.
    pub keyboard_buffer: u16,
    pub keyboard_count: u16,
    pub keyboard_max: usize,
    /// Count of function-key text still to be typed (C128), or `None`.
    pub key_text_count: Option<u16>,
    /// Key wait loop of the screen editor: the CPU spins there while BASIC
    /// waits for a line at the `READY.` prompt.
    pub wait_key: (u16, u16),
    /// End of the BASIC text, set after a program is put into RAM (like
    /// LOAD does), each a two-byte pointer.
    pub text_end: &'static [u16],
    /// `JMP ($0308)` of BASIC, executed before each statement (the text
    /// pointer is then just before the statement).
    pub basic_statement: u16,
    /// Current line number of BASIC (high byte $FF in direct mode) and its
    /// text pointer.
    pub curlin: u16,
    pub txtptr: u16,
}

impl Machine {
    pub fn rom(self) -> &'static Rom {
        match self {
            Machine::C64 => &Rom {
                basic_start: 0x0801,
                keyboard_buffer: 0x0277,
                keyboard_count: 0x00c6,
                keyboard_max: 10,
                key_text_count: None,
                wait_key: (0xe5cd, 0xe5d4),
                // VARTAB, ARYTAB, STREND.
                text_end: &[0x2d, 0x2f, 0x31],
                basic_statement: 0xa7e1,
                curlin: 0x39,
                txtptr: 0x7a,
            },
            Machine::C128 => &Rom {
                basic_start: 0x1c01,
                keyboard_buffer: 0x034a,
                keyboard_count: 0x00d0,
                keyboard_max: 10,
                key_text_count: Some(0x00d1),
                wait_key: (0xc25e, 0xc263),
                // TEXT_TOP: BASIC 7.0 keeps its variables in bank 1.
                text_end: &[0x1210],
                basic_statement: 0x4a9f,
                curlin: 0x3b,
                txtptr: 0x3d,
            },
            // KERNAL 318004-05 and BASIC 3.5 318006-01.
            Machine::C16 | Machine::Plus4 => &Rom {
                basic_start: 0x1001,
                keyboard_buffer: 0x0527,
                keyboard_count: 0x00ef,
                keyboard_max: 10,
                key_text_count: Some(0x055d),
                wait_key: (0xd90a, 0xd90f),
                // VARTAB, ARYTAB, STREND.
                text_end: &[0x2d, 0x2f, 0x31],
                basic_statement: 0x8bd3,
                curlin: 0x39,
                txtptr: 0x3b,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip() {
        for m in Machine::ALL {
            assert_eq!(Machine::from_key(m.key()), Some(m));
        }
        assert_eq!(Machine::default(), Machine::C64);
    }
}
