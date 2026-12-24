//! Instruction set of a processor (6510, 65C02, DTV…), read from the
//! `instructions.toml` part of a documentation pack: the documentation
//! window shows one page per instruction, and the editor uses the same data
//! for its hover help.
//!
//! ```toml
//! cpu = "6510"
//!
//! [[group]]
//! id = "load-and-store"
//! title = "Load and store"
//!
//! [[instruction]]
//! name = "lda"
//! group = "load-and-store"
//! title = "Load accumulator"
//! summary = "Copies a byte into A."
//! operation = "A ← M"
//! flags = "*----*-"
//! opcodes = [
//!   { code = 0xA9, mode = "imm", cycles = 2 },
//!   { code = 0xBD, mode = "abx", cycles = 4, extra = "page" },
//! ]
//! ```
//!
//! `flags` has one character per flag of `NVBDIZC`: `-` unchanged, `*`
//! follows the result, `0` or `1` forced, `M` copied from memory.

use c64_i18n::{Lang, tr_noop, translate_to};
use serde::{Deserialize, Serialize};

/// Addressing mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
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
    /// `($nn)`: pointer in the zero page, without index (65C02).
    Zpi,
    /// `($nnnn,X)`: `JMP` through a table (65C02).
    Iax,
    /// `$nn,label`: bit test of a zero page byte and branch (65C02 `BBR`,
    /// `BBS`).
    Zpr,
}

impl Mode {
    pub const ALL: [Mode; 16] = [
        Mode::Imp,
        Mode::Acc,
        Mode::Imm,
        Mode::Zp,
        Mode::Zpx,
        Mode::Zpy,
        Mode::Abs,
        Mode::Abx,
        Mode::Aby,
        Mode::Ind,
        Mode::Izx,
        Mode::Izy,
        Mode::Rel,
        Mode::Zpi,
        Mode::Iax,
        Mode::Zpr,
    ];

    /// Size of the instruction in bytes.
    pub fn size(self) -> u8 {
        match self {
            Mode::Imp | Mode::Acc => 1,
            Mode::Imm
            | Mode::Zp
            | Mode::Zpx
            | Mode::Zpy
            | Mode::Izx
            | Mode::Izy
            | Mode::Rel
            | Mode::Zpi => 2,
            Mode::Abs | Mode::Abx | Mode::Aby | Mode::Ind | Mode::Iax | Mode::Zpr => 3,
        }
    }

    /// Shape of the operand as written in a source, for example `$nnnn,X`
    /// (`label` in the given language). Empty for the accumulator: KickAss
    /// takes the `a` of `asl a` for a symbol.
    pub fn syntax(self, lang: Lang) -> &'static str {
        match self {
            Mode::Imp | Mode::Acc => "",
            Mode::Imm => "#$nn",
            Mode::Zp => "$nn",
            Mode::Zpx => "$nn,X",
            Mode::Zpy => "$nn,Y",
            Mode::Abs => "$nnnn",
            Mode::Abx => "$nnnn,X",
            Mode::Aby => "$nnnn,Y",
            Mode::Ind => "($nnnn)",
            Mode::Izx => "($nn,X)",
            Mode::Izy => "($nn),Y",
            Mode::Rel => translate_to(lang, tr_noop!("label")),
            Mode::Zpi => "($nn)",
            Mode::Iax => "($nnnn,X)",
            Mode::Zpr => translate_to(lang, tr_noop!("$nn,label")),
        }
    }

    /// Name of the mode in the given language.
    pub fn name(self, lang: Lang) -> &'static str {
        let english = match self {
            Mode::Imp => tr_noop!("Implied"),
            Mode::Acc => tr_noop!("Accumulator"),
            Mode::Imm => tr_noop!("Immediate"),
            Mode::Zp => tr_noop!("Zero page"),
            Mode::Zpx => tr_noop!("Zero page,X"),
            Mode::Zpy => tr_noop!("Zero page,Y"),
            Mode::Abs => tr_noop!("Absolute"),
            Mode::Abx => tr_noop!("Absolute,X"),
            Mode::Aby => tr_noop!("Absolute,Y"),
            Mode::Ind => tr_noop!("Indirect"),
            Mode::Izx => tr_noop!("Indirect,X"),
            Mode::Izy => tr_noop!("Indirect,Y"),
            Mode::Rel => tr_noop!("Relative"),
            Mode::Zpi => tr_noop!("Zero page indirect"),
            Mode::Iax => tr_noop!("Absolute indirect,X"),
            Mode::Zpr => tr_noop!("Zero page, relative"),
        };
        translate_to(lang, english)
    }
}

/// Extra cycles depending on the execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Extra {
    #[default]
    None,
    /// +1 if the indexed address crosses a page.
    Page,
    /// +1 if the branch is taken, +1 more if it changes page.
    Branch,
}

impl Extra {
    fn is_none(&self) -> bool {
        *self == Extra::None
    }

    /// Explanation in the given language.
    pub fn text(self, lang: Lang) -> &'static str {
        match self {
            Extra::None => "",
            Extra::Page => translate_to(lang, tr_noop!("+1 if a page is crossed")),
            Extra::Branch => translate_to(lang, tr_noop!("+1 if taken, +2 if a page is crossed")),
        }
    }

    /// Mark after the number of cycles in short tables.
    pub fn mark(self) -> &'static str {
        match self {
            Extra::None => "",
            Extra::Page => "*",
            Extra::Branch => "**",
        }
    }
}

/// One opcode of an instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opcode {
    pub code: u8,
    pub mode: Mode,
    /// Cycles of the shortest case.
    pub cycles: u8,
    #[serde(default, skip_serializing_if = "Extra::is_none")]
    pub extra: Extra,
    /// Undocumented opcode of a documented instruction (`NOP $nn`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub illegal: bool,
}

/// Status of an instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Official,
    /// Undocumented, but reliable.
    Illegal,
    /// Undocumented, with a result that depends on the chip.
    Unstable,
}

impl Kind {
    fn is_official(&self) -> bool {
        *self == Kind::Official
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Instruction {
    /// Mnemonic in lower case.
    pub name: String,
    /// Other names accepted by assemblers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// Identifier of its group.
    pub group: String,
    pub title: String,
    pub summary: String,
    pub operation: String,
    pub flags: String,
    #[serde(default, skip_serializing_if = "Kind::is_official")]
    pub kind: Kind,
    /// Remarks, in Markdown.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    pub opcodes: Vec<Opcode>,
}

/// Chapter of the instructions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Group {
    /// Anchor of the chapter, the same in every language.
    pub id: String,
    pub title: String,
    /// Introduction, in Markdown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstructionSet {
    /// Processor: `6510`, `65c02`, `dtv`…
    pub cpu: String,
    #[serde(default, rename = "group")]
    pub groups: Vec<Group>,
    #[serde(default, rename = "instruction")]
    pub instructions: Vec<Instruction>,
}

impl Instruction {
    /// Anchor of its page.
    pub fn anchor(&self) -> String {
        self.name.to_ascii_lowercase()
    }

    /// "LDA — Load accumulator".
    pub fn heading(&self) -> String {
        format!("{} — {}", self.name.to_uppercase(), self.title)
    }

    /// Flags changed, for example `N Z C` or `C=0`.
    pub fn flags_text(&self, lang: Lang) -> String {
        let parts: Vec<String> = "NVBDIZC"
            .chars()
            .zip(self.flags.chars())
            .filter_map(|(f, e)| match e {
                '-' => None,
                '*' => Some(f.to_string()),
                'M' => Some(format!("{f}=M")),
                c => Some(format!("{f}={c}")),
            })
            .collect();
        if parts.is_empty() {
            translate_to(lang, tr_noop!("none")).into()
        } else {
            parts.join(" ")
        }
    }

    /// Example of the syntax of an opcode: `lda $nnnn,X`.
    pub fn syntax(&self, mode: Mode, lang: Lang) -> String {
        let operand = mode.syntax(lang);
        if operand.is_empty() {
            self.name.clone()
        } else {
            format!("{} {operand}", self.name)
        }
    }
}

impl InstructionSet {
    /// Instruction written `word` (name or alias, case ignored).
    pub fn lookup(&self, word: &str) -> Option<&Instruction> {
        self.instructions.iter().find(|i| {
            i.name.eq_ignore_ascii_case(word)
                || i.aliases.iter().any(|a| a.eq_ignore_ascii_case(word))
        })
    }

    /// Problems: duplicated names or opcodes, unknown groups, bad flags.
    pub fn check(&self) -> Vec<String> {
        let mut problems = Vec::new();
        let mut names = std::collections::HashSet::new();
        let mut codes = std::collections::HashSet::new();
        let mut groups = std::collections::HashSet::new();
        for g in &self.groups {
            if !groups.insert(g.id.as_str()) {
                problems.push(format!("group {} is defined twice", g.id));
            }
        }
        for i in &self.instructions {
            for n in std::iter::once(&i.name).chain(&i.aliases) {
                if !names.insert(n.to_ascii_lowercase()) {
                    problems.push(format!("instruction {n} is defined twice"));
                }
            }
            if !groups.contains(i.group.as_str()) {
                problems.push(format!("{}: unknown group {}", i.name, i.group));
            }
            if i.flags.chars().count() != 7 || !i.flags.chars().all(|c| "-*01M".contains(c)) {
                problems.push(format!("{}: flags must be 7 of - * 0 1 M", i.name));
            }
            if i.opcodes.is_empty() {
                problems.push(format!("{} has no opcode", i.name));
            }
            for o in &i.opcodes {
                if !codes.insert(o.code) {
                    problems.push(format!("opcode ${:02X} is used twice", o.code));
                }
            }
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
        cpu = "6510"
        [[group]]
        id = "load-and-store"
        title = "Load and store"
        [[instruction]]
        name = "lda"
        group = "load-and-store"
        title = "Load accumulator"
        summary = "Copies a byte into A."
        operation = "A ← M"
        flags = "*----*-"
        opcodes = [
          { code = 0xA9, mode = "imm", cycles = 2 },
          { code = 0xBD, mode = "abx", cycles = 4, extra = "page" },
        ]
        [[instruction]]
        name = "isc"
        aliases = ["isb", "ins"]
        group = "load-and-store"
        title = "Increment and subtract"
        summary = "INC then SBC."
        operation = "M ← M + 1, A ← A - M - !C"
        flags = "**---**"
        kind = "illegal"
        opcodes = [{ code = 0xFB, mode = "aby", cycles = 7 }]
    "#;

    #[test]
    fn reads_and_looks_up() {
        let set: InstructionSet = toml::from_str(SAMPLE).unwrap();
        assert!(set.check().is_empty(), "{:?}", set.check());
        let lda = set.lookup("LDA").unwrap();
        assert_eq!(lda.opcodes[1].extra, Extra::Page);
        assert_eq!(lda.flags_text(Lang::En), "N Z");
        assert_eq!(lda.syntax(Mode::Abx, Lang::En), "lda $nnnn,X");
        assert_eq!(set.lookup("isb").unwrap().kind, Kind::Illegal);
        assert_eq!(lda.heading(), "LDA — Load accumulator");
        let back: InstructionSet = toml::from_str(&toml::to_string(&set).unwrap()).unwrap();
        assert_eq!(back, set);
    }

    #[test]
    fn finds_problems() {
        let mut set: InstructionSet = toml::from_str(SAMPLE).unwrap();
        set.instructions[1].opcodes[0].code = 0xA9;
        set.instructions[1].group = "nothing".into();
        set.instructions[1].aliases.push("LDA".into());
        assert_eq!(set.check().len(), 3, "{:?}", set.check());
    }
}
