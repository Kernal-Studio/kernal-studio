//! Hover help in the editor: topic under the mouse (instruction or
//! directive), guessed addressing mode, content of the tooltip.
//!
//! The data comes from the documentation packs (decision 0048): the
//! instruction sets (`instructions.toml` of the `6510`, `65c02` and `dtv`
//! packs) and the directives (`keywords.toml` of language `kickass`; of
//! `64tass` and `acme`, with their functions). Without them there is no hover help.

use std::ops::Range;

use c64_docs::instructions::{Extra, Instruction, InstructionSet, Kind, Mode};
use c64_docs::keywords::{Keyword, Keywords};
use c64_docs::model::{CPU_MANUAL, KICKASS_MANUAL, Target};
use c64_docs::pack::Pack;
use c64_i18n::tr;
use egui::{Grid, RichText, Ui, vec2};

use crate::help_ui::{Docs, Follow};
use crate::highlight::{Language, Token, TokenKind, acme, tass};

/// Section of the KickAss manual opened for a directive whose own section
/// is not found: the list of directives in the appendix.
const FALLBACK_SECTION: &str = "Assembler Directives";

/// Language of the keywords of the directives of each assembler.
fn directives_language(language: Language) -> &'static str {
    match language {
        Language::Tass => "64tass",
        Language::Acme => "acme",
        _ => "kickass",
    }
}

/// What the hover help knows, taken from the packs shown.
#[derive(Default)]
pub struct HoverData {
    /// Instruction sets, by processor, with the document they come from.
    sets: Vec<(String, InstructionSet)>,
    /// Directives, by assembler, with the document they come from.
    directives: Vec<(String, Keywords)>,
}

impl HoverData {
    /// Takes what a pack offers.
    pub fn add(&mut self, pack: &Pack) {
        let id = &pack.manifest.id;
        if let Some(set) = &pack.instructions {
            self.sets.push((id.clone(), set.clone()));
        }
        if let Some(k) = &pack.keywords
            && [Language::KickAss, Language::Tass, Language::Acme]
                .iter()
                .any(|l| k.language == directives_language(*l))
        {
            self.directives.push((id.clone(), k.clone()));
        }
    }

    fn set(&self, cpu: &str) -> Option<&(String, InstructionSet)> {
        self.sets.iter().find(|(_, s)| s.cpu == cpu)
    }

    /// Instruction for the processor chosen by the source: its own set, then
    /// the 6510 one (only its official instructions for a 65C02, which has
    /// no illegal opcode).
    fn instruction(&self, cpu: Cpu, word: &str) -> Option<(String, Instruction)> {
        let own = (cpu != Cpu::Nmos)
            .then(|| self.set(cpu.id()))
            .flatten()
            .and_then(|(m, s)| Some((m, s.lookup(word)?)));
        let found = own.or_else(|| {
            let (m, s) = self.set(CPU_MANUAL)?;
            let i = s.lookup(word)?;
            (cpu != Cpu::C02 || i.kind == Kind::Official).then_some((m, i))
        })?;
        Some((found.0.clone(), found.1.clone()))
    }

    fn keywords(&self, language: Language) -> Option<&(String, Keywords)> {
        let wanted = directives_language(language);
        self.directives.iter().find(|(_, k)| k.language == wanted)
    }

    /// What an instruction or a directive (without its dot) does, in a few
    /// words; `None` without the packs.
    pub fn title(&self, language: Language, word: &str, is_directive: bool) -> Option<&str> {
        if is_directive {
            let (_, k) = self.keywords(language)?;
            return k.lookup(word).map(|k| k.summary.as_str());
        }
        let mut sets = self.set(CPU_MANUAL).into_iter().chain(&self.sets);
        sets.find_map(|(_, s)| Some(s.lookup(word)?.title.as_str()))
    }

    fn directive(&self, language: Language, word: &str) -> Option<(String, Keyword)> {
        let (m, k) = self.keywords(language)?;
        Some((m.clone(), k.lookup(word)?.clone()))
    }
}

/// Instruction set chosen with `.cpu`, `!cpu` for ACME.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cpu {
    /// `_6502` (default) and `_6502NoIllegals`.
    Nmos,
    /// `_65c02`; for 64tass, `"65c02"` and those that extend it.
    C02,
    /// `dtv`; for 64tass, `"65dtv02"`.
    Dtv,
}

impl Cpu {
    fn id(self) -> &'static str {
        match self {
            Cpu::Nmos => CPU_MANUAL,
            Cpu::C02 => "65c02",
            Cpu::Dtv => "dtv",
        }
    }
}

/// Processor in force at `byte`: the last `.cpu` or `!cpu` before it.
fn cpu_at(tokens: &[Token], text: &str, byte: usize) -> Cpu {
    let mut cpu = Cpu::Nmos;
    for t in tokens.iter().take_while(|t| t.range.end <= byte) {
        let word = &text[t.range.clone()];
        if t.kind != TokenKind::Directive
            || !(word.eq_ignore_ascii_case(".cpu") || word.eq_ignore_ascii_case("!cpu"))
        {
            continue;
        }
        let name: String = text[t.range.end..]
            .trim_start()
            .trim_start_matches(['"', '\''])
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        cpu = match name.to_ascii_lowercase().as_str() {
            "_65c02" | "65c02" | "65ce02" | "r65c02" | "w65c02" | "65816" | "65el02" | "4502"
            | "m65" => Cpu::C02,
            "dtv" | "65dtv02" | "c64dtv2" => Cpu::Dtv,
            _ => Cpu::Nmos,
        };
    }
    cpu
}

/// Whether the source chose a 65C02 or a DTV before `byte`.
pub fn other_cpu_at(tokens: &[Token], text: &str, byte: usize) -> bool {
    cpu_at(tokens, text, byte) != Cpu::Nmos
}

#[derive(Debug, Clone)]
pub enum Topic {
    /// Instruction, with the document that describes it.
    Instr(String, Box<Instruction>),
    /// Directive, with the document of the directives.
    Directive(String, Box<Keyword>),
}

impl Topic {
    /// Where the documentation of the topic is.
    pub fn link(&self, docs: &mut Docs) -> Target {
        match self {
            Topic::Instr(manual, i) => Target::new(manual, &i.anchor()),
            Topic::Directive(manual, k) => {
                // The section of the KickAss manual by its title, when that
                // manual is installed; otherwise the page of the directive.
                let linked = k.link.as_deref().map(|l| Target::parse(l, manual).manual);
                if let Some(id) = linked
                    && let Some(m) = docs.manual(&id)
                    && let Some(anchor) = k
                        .section
                        .as_deref()
                        .and_then(|s| m.find_by_title(s))
                        .or_else(|| m.find_by_title(FALLBACK_SECTION))
                {
                    return Target::new(&id, &anchor);
                }
                Target::new(manual, &k.anchor())
            }
        }
    }
}

/// Topic found in the text.
#[derive(Debug, Clone)]
pub struct Found {
    /// Byte range of the word.
    pub range: Range<usize>,
    /// Word as written (`LDA.z`, `.byte`).
    pub word: String,
    pub topic: Topic,
    /// Operand of the instruction (up to the comment or the `;`).
    pub operand: String,
}

/// Words after `.import` (`.import binary "…"`).
const IMPORT_KINDS: &[&str] = &["binary", "c64", "text", "source"];

/// Topic of the token that contains the byte `byte` (bounds included).
pub fn topic_at(
    language: Language,
    tokens: &[Token],
    text: &str,
    byte: usize,
    data: &HoverData,
) -> Option<Found> {
    let is_tass = language == Language::Tass;
    let is_acme = language == Language::Acme;
    let token = tokens
        .iter()
        .find(|t| t.range.start <= byte && byte <= t.range.end && t.range.start < t.range.end)?;
    let word = text.get(token.range.clone())?;
    let topic = match token.kind {
        TokenKind::Mnemonic | TokenKind::IllegalMnemonic => {
            let name = word.split('.').next().unwrap_or(word);
            let cpu = cpu_at(tokens, text, token.range.start);
            let (manual, i) = data
                .instruction(cpu, name)
                .or_else(|| is_tass.then(|| data.instruction(cpu, &tass::usual_name(name)))?)
                .or_else(|| is_acme.then(|| data.instruction(cpu, acme::usual_name(name)?))?)?;
            Topic::Instr(manual, Box::new(i))
        }
        TokenKind::Directive => {
            let name = if language == Language::KickAss
                && IMPORT_KINDS.contains(&word.to_ascii_lowercase().as_str())
            {
                ".import"
            } else {
                word
            };
            let (manual, k) = data.directive(language, name)?;
            Topic::Directive(manual, Box::new(k))
        }
        TokenKind::Function if is_tass || is_acme => {
            let (manual, k) = data.directive(language, &format!("{word}()"))?;
            Topic::Directive(manual, Box::new(k))
        }
        _ => return None,
    };
    let rest = &text[token.range.end..];
    let line = rest.split('\n').next().unwrap_or("");
    let line = match is_tass {
        true => line,
        false => line.split("//").next().unwrap_or(""),
    };
    let mut operand = line.split(';').next().unwrap_or("").trim().to_string();
    if is_acme {
        // Another statement, or the end of the block. The size after the name
        // is written as for 64tass.
        operand.truncate(operand.find([':', '{', '}']).unwrap_or(operand.len()));
        operand.truncate(operand.trim_end().len());
        for (size, same) in [("+1", "@b"), ("+2", "@w")] {
            if let Some(rest) = operand.strip_prefix(size) {
                operand = format!("{same}{rest}");
                break;
            }
        }
    }
    Some(Found {
        range: token.range.clone(),
        word: word.to_string(),
        topic,
        operand,
    })
}

/// Size of a number literal: Some(true) if it fits in one byte,
/// Some(false) in two, None if it is not a literal (label…).
fn literal_is_byte(s: &str) -> Option<bool> {
    let value = if let Some(h) = s.strip_prefix('$') {
        if h.is_empty() || !h.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        // $0010 is written as absolute: the length matters.
        return Some(h.len() <= 2);
    } else if let Some(b) = s.strip_prefix('%') {
        u32::from_str_radix(b, 2).ok()?
    } else {
        s.parse::<u32>().ok()?
    };
    Some(value < 0x100)
}

/// Possible modes from the written operand and the mnemonic suffix (`.z`
/// forces zero page, `.a` absolute; `@b` and `@w` do in a 64tass operand).
pub fn guess_modes(operand: &str, suffix: &str) -> Vec<Mode> {
    use Mode::*;
    let o: String = operand
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    let (o, suffix) = match (o.strip_prefix("@b"), o.strip_prefix("@w")) {
        (Some(o), _) => (o.to_owned(), "z"),
        (_, Some(o)) => (o.to_owned(), "a"),
        _ => (o, suffix),
    };
    if o.is_empty() || o == "a" {
        return vec![Imp, Acc];
    }
    if o.starts_with('#') {
        return vec![Imm];
    }
    if o.starts_with('(') {
        return if o.ends_with(",x)") {
            vec![Izx, Iax]
        } else if o.ends_with("),y") {
            vec![Izy]
        } else {
            vec![Ind, Zpi]
        };
    }
    if o.contains(',') && !o.ends_with(",x") && !o.ends_with(",y") {
        // `bbr0 $20,label`.
        return vec![Zpr];
    }
    let (base, zp, abs) = if let Some(b) = o.strip_suffix(",x") {
        (b, Zpx, Abx)
    } else if let Some(b) = o.strip_suffix(",y") {
        (b, Zpy, Aby)
    } else {
        (o.as_str(), Zp, Abs)
    };
    let suffix = suffix.to_ascii_lowercase();
    let size = if suffix.starts_with('z') {
        Some(true)
    } else if suffix.starts_with('a') {
        Some(false)
    } else {
        literal_is_byte(base)
    };
    match size {
        Some(true) => vec![zp, Rel],
        Some(false) => vec![abs, Rel],
        None => vec![zp, abs, Rel],
    }
}

/// Content of the tooltip. Returns the clicked link.
pub fn popup(ui: &mut Ui, found: &Found, docs: &mut Docs) -> Option<Follow> {
    ui.set_max_width(460.0);
    let lang = c64_i18n::lang();
    match &found.topic {
        Topic::Instr(_, instr) => {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(instr.heading()).strong());
                let typed = found
                    .word
                    .split('.')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if typed != instr.name {
                    ui.weak(format!(
                        "({} = {})",
                        typed.to_uppercase(),
                        instr.name.to_uppercase()
                    ));
                }
            });
            match instr.kind {
                Kind::Official => {}
                Kind::Illegal => {
                    ui.label(
                        RichText::new(tr!("Illegal opcode"))
                            .small()
                            .color(ui.visuals().warn_fg_color),
                    );
                }
                Kind::Unstable => {
                    ui.label(
                        RichText::new(tr!("Unstable illegal opcode"))
                            .small()
                            .color(ui.visuals().error_fg_color),
                    );
                }
            }
            ui.label(&instr.summary);
            Grid::new("hover-op")
                .num_columns(2)
                .spacing(vec2(8.0, 2.0))
                .show(ui, |ui| {
                    ui.weak(tr!("Operation"));
                    ui.add(egui::Label::new(RichText::new(&instr.operation).monospace()).wrap());
                    ui.end_row();
                    ui.weak(tr!("Flags"));
                    ui.label(instr.flags_text(lang));
                    ui.end_row();
                });
            ui.add_space(4.0);
            let suffix = found.word.split_once('.').map_or("", |(_, s)| s);
            let modes = guess_modes(&found.operand, suffix);
            // One line per mode: the documented opcode, or the first one.
            let mut rows: Vec<&c64_docs::instructions::Opcode> = Vec::new();
            for o in &instr.opcodes {
                match rows.iter_mut().find(|r| r.mode == o.mode) {
                    Some(r) if r.illegal && !o.illegal => *r = o,
                    Some(_) => {}
                    None => rows.push(o),
                }
            }
            let highlighted: Vec<usize> = rows
                .iter()
                .enumerate()
                .filter(|(_, r)| modes.contains(&r.mode))
                .map(|(k, _)| k + 1)
                .collect();
            let strong_bg = ui.visuals().selection.bg_fill.gamma_multiply(0.45);
            let mut extras = Vec::new();
            Grid::new("hover-modes")
                .striped(false)
                .spacing(vec2(10.0, 1.0))
                .with_row_color(move |row, _| highlighted.contains(&row).then_some(strong_bg))
                .show(ui, |ui| {
                    for h in [
                        tr!("Mode"),
                        tr!("Syntax"),
                        tr!("Opcode"),
                        tr!("Bytes"),
                        tr!("Cycles"),
                    ] {
                        ui.weak(h);
                    }
                    ui.end_row();
                    for r in &rows {
                        ui.label(r.mode.name(lang));
                        ui.label(RichText::new(instr.syntax(r.mode, lang)).monospace());
                        ui.label(RichText::new(format!("${:02X}", r.code)).monospace());
                        ui.label(r.mode.size().to_string());
                        ui.label(format!("{}{}", r.cycles, r.extra.mark()));
                        ui.end_row();
                        if r.extra != Extra::None && !extras.contains(&r.extra) {
                            extras.push(r.extra);
                        }
                    }
                });
            for e in extras {
                ui.weak(format!("{} {}", e.mark(), e.text(lang)));
            }
        }
        Topic::Directive(_, k) => {
            ui.label(RichText::new(&k.name).strong());
            ui.label(&k.summary);
            if let Some(s) = &k.syntax {
                ui.label(RichText::new(s).monospace());
            }
        }
    }
    ui.add_space(4.0);
    let link = found.topic.link(docs);
    let text = match &found.topic {
        Topic::Directive(..) if link.manual == KICKASS_MANUAL => {
            let title = docs
                .manual(&link.manual)
                .and_then(|m| m.section(&link.anchor))
                .map(|s| s.title.clone())
                .unwrap_or_default();
            tr!("KickAss manual: {title} ▸", title = title)
        }
        _ => tr!("Open the documentation ▸").to_string(),
    };
    Follow::clicked(&ui.link(text), || link)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Mode::*;

    /// Hover data of the public packs' sources (the `docs` repository next
    /// to this one), or None.
    fn packs_data() -> Option<HoverData> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/manuals");
        let mut data = HoverData::default();
        for id in ["6510", "65c02", "dtv", "kickass-directives"] {
            let Ok(packs) = c64_docs::authored::build(&dir.join(id)) else {
                eprintln!("SKIPPED: no manual {id} in {}", dir.display());
                return None;
            };
            data.add(packs.iter().find(|p| p.manifest.lang == "en")?);
        }
        Some(data)
    }

    /// Small data written here, so that the tests run without the packs.
    fn sample_data() -> HoverData {
        let set = |cpu: &str, body: &str| -> InstructionSet {
            toml::from_str(&format!(
                "cpu = \"{cpu}\"\n[[group]]\nid = \"g\"\ntitle = \"G\"\n{body}"
            ))
            .unwrap()
        };
        let instr = |name: &str, aliases: &str, kind: &str, code: u8, mode: &str| {
            format!(
                "[[instruction]]\nname = \"{name}\"\naliases = [{aliases}]\ngroup = \"g\"\n\
                 title = \"T\"\nsummary = \"S\"\noperation = \"O\"\nflags = \"-------\"\n\
                 kind = \"{kind}\"\nopcodes = [{{ code = {code}, mode = \"{mode}\", cycles = 2 }}]\n"
            )
        };
        let mut data = HoverData::default();
        data.sets.push((
            "6510".into(),
            set(
                "6510",
                &(instr("lda", "", "official", 0xa9, "imm")
                    + &instr("sta", "", "official", 0x85, "zp")
                    + &instr("isc", "\"isb\"", "illegal", 0xff, "abx")),
            ),
        ));
        data.sets.push((
            "65c02".into(),
            set("65c02", &instr("bra", "", "official", 0x80, "rel")),
        ));
        let keywords: Keywords = toml::from_str(
            "language = \"kickass\"\n[[keyword]]\nname = \".byte\"\nsummary = \"Bytes.\"\n\
             [[keyword]]\nname = \".import\"\nsummary = \"Imports.\"\n",
        )
        .unwrap();
        data.directives
            .push(("kickass-directives".into(), keywords));
        let keywords: Keywords = toml::from_str(
            "language = \"64tass\"\n[[keyword]]\nname = \".byte\"\nsummary = \"Tass.\"\n\
             [[keyword]]\nname = \"byte()\"\nsummary = \"Function.\"\n",
        )
        .unwrap();
        data.directives.push(("64tass-directives".into(), keywords));
        data
    }

    fn at(text: &str, needle: &str, data: &HoverData) -> Option<Found> {
        let byte = text.find(needle).unwrap() + 1;
        topic_at(
            Language::KickAss,
            &Language::KickAss.tokenize(text),
            text,
            byte,
            data,
        )
    }

    fn instr_name(f: &Found) -> Option<(&str, &str)> {
        match &f.topic {
            Topic::Instr(m, i) => Some((m.as_str(), i.name.as_str())),
            Topic::Directive(..) => None,
        }
    }

    fn directive_name(f: &Found) -> Option<&str> {
        match &f.topic {
            Topic::Directive(_, k) => Some(k.name.as_str()),
            Topic::Instr(..) => None,
        }
    }

    #[test]
    fn finds_instructions_and_directives() {
        let data = sample_data();
        let src = "start:  lda #$00   // lda in a comment\n        sta.z $20,x ; inx\n.byte 1,2\n.import binary \"a.bin\"\n        isb $1000\n";
        let f = at(src, "lda #", &data).unwrap();
        assert_eq!(instr_name(&f), Some(("6510", "lda")));
        assert_eq!(f.operand, "#$00");
        assert!(at(src, "lda in", &data).is_none(), "word in a comment");
        let f = at(src, "sta.z", &data).unwrap();
        assert_eq!(f.word, "sta.z");
        assert_eq!(f.operand, "$20,x");
        assert_eq!(
            directive_name(&at(src, ".byte", &data).unwrap()),
            Some(".byte")
        );
        assert_eq!(
            directive_name(&at(src, "binary", &data).unwrap()),
            Some(".import")
        );
        assert_eq!(
            instr_name(&at(src, "isb", &data).unwrap()),
            Some(("6510", "isc"))
        );
        assert!(at(src, "start", &data).is_none());
        // Nothing without the packs.
        assert!(at(src, "lda #", &HoverData::default()).is_none());
    }

    #[test]
    fn the_cpu_directive_chooses_the_set() {
        let data = sample_data();
        let src = "  isb $1000\n.cpu _65c02\n  bra x\n  lda #1\n  isb $1000\n";
        assert!(at(src, "bra", &data).is_some_and(|f| instr_name(&f) == Some(("65c02", "bra"))));
        // Shared instruction: from the 6510 set.
        assert!(at(src, "lda", &data).is_some_and(|f| instr_name(&f) == Some(("6510", "lda"))));
        // No illegal opcode on a 65C02, but before `.cpu` it is a 6510.
        let second = src.rfind("isb").unwrap() + 1;
        let tokens = Language::KickAss.tokenize(src);
        assert!(topic_at(Language::KickAss, &tokens, src, second, &data).is_none());
        assert!(at(src, "isb", &data).is_some());
    }

    #[test]
    fn guesses_addressing_modes() {
        assert_eq!(guess_modes("", ""), [Imp, Acc]);
        assert_eq!(guess_modes("#<table", ""), [Imm]);
        assert_eq!(guess_modes("($fb),y", ""), [Izy]);
        assert_eq!(guess_modes("( $fb , x )", ""), [Izx, Iax]);
        assert_eq!(guess_modes("($fffc)", ""), [Ind, Zpi]);
        assert_eq!(guess_modes("$20", ""), [Zp, Rel]);
        assert_eq!(guess_modes("$0020", ""), [Abs, Rel]);
        assert_eq!(guess_modes("$d020,x", ""), [Abx, Rel]);
        assert_eq!(guess_modes("label,y", ""), [Zpy, Aby, Rel]);
        assert_eq!(guess_modes("label", "z"), [Zp, Rel]);
        assert_eq!(guess_modes("16", "a"), [Abs, Rel]);
        assert_eq!(guess_modes("300", ""), [Abs, Rel]);
        assert_eq!(guess_modes("$20, loop", ""), [Zpr]);
    }

    /// Every mnemonic highlighted by the lexer has a page in the packs of
    /// its processor, and every directive has help.
    #[test]
    fn every_lexer_word_has_help() {
        use crate::highlight::kickass::{DIRECTIVES, ILLEGAL_MNEMONICS, MNEMONICS};
        let Some(data) = packs_data() else { return };
        for m in MNEMONICS.iter().chain(ILLEGAL_MNEMONICS) {
            assert!(
                data.instruction(Cpu::Nmos, m).is_some(),
                "{m} has no reference page"
            );
        }
        let c02 = [
            "bra", "phx", "phy", "plx", "ply", "stz", "trb", "tsb", "stp", "wai",
        ];
        let bits = ["bbr", "bbs", "rmb", "smb"]
            .iter()
            .flat_map(|b| (0..8).map(move |n| format!("{b}{n}")));
        for m in c02.iter().map(|s| s.to_string()).chain(bits) {
            assert!(data.instruction(Cpu::C02, &m).is_some(), "65C02 {m}");
        }
        for m in ["sac", "sir", "bra"] {
            assert!(data.instruction(Cpu::Dtv, m).is_some(), "DTV {m}");
        }
        for d in DIRECTIVES {
            let found = data.directive(Language::KickAss, d);
            assert!(found.is_some(), ".{d} has no help");
        }
    }

    #[test]
    fn help_of_a_64tass_source() {
        let data = sample_data();
        let src = "start .byte BYTE(1)\n lda @w $20 // 2 ; x\n .cpu \"65c02\"\n bra start\n";
        let at = |needle: &str| {
            let byte = src.find(needle).unwrap() + 1;
            let tokens = Language::Tass.tokenize(src);
            topic_at(Language::Tass, &tokens, src, byte, &data)
        };
        let summary = |f: Option<Found>| match f?.topic {
            Topic::Directive(m, k) => Some((m, k.summary)),
            Topic::Instr(..) => None,
        };
        let of = |s: &str| Some(("64tass-directives".to_owned(), s.to_owned()));
        assert_eq!(summary(at(".byte")), of("Tass."));
        assert_eq!(summary(at("BYTE(")), of("Function."));
        let lda = at("lda").unwrap();
        assert_eq!(lda.operand, "@w $20 // 2");
        assert_eq!(guess_modes("@w $20", ""), [Abs, Rel]);
        assert_eq!(guess_modes("@b label,x", ""), [Zpx, Rel]);
        assert!(at("bra").is_some_and(|f| instr_name(&f) == Some(("65c02", "bra"))));
    }

    /// Every directive and function of 64tass has help.
    #[test]
    fn every_64tass_word_has_help() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/manuals");
        let Ok(packs) = c64_docs::authored::build(&dir.join("64tass-directives")) else {
            eprintln!("SKIPPED: no manual 64tass-directives in {}", dir.display());
            return;
        };
        for pack in &packs {
            let mut data = HoverData::default();
            data.add(pack);
            for d in tass::DIRECTIVES {
                let found = data.directive(Language::Tass, &format!(".{d}"));
                assert!(found.is_some_and(|(_, k)| k.name.starts_with('.')), ".{d}");
            }
            for f in tass::FUNCTIONS {
                let found = data.directive(Language::Tass, &format!("{f}()"));
                assert!(found.is_some(), "{f}()");
            }
        }
    }

    #[test]
    fn help_of_an_acme_source() {
        let mut data = sample_data();
        let keywords: Keywords = toml::from_str(
            "language = \"acme\"\n[[keyword]]\nname = \"!addr\"\nsummary = \"Block.\"\n\
             [[keyword]]\nname = \"addr()\"\nsummary = \"Function.\"\n",
        )
        .unwrap();
        data.directives.push(("acme-directives".into(), keywords));
        let src = "!if 1 { lda+2 $20 : nop }\n!addr x = addr(1)\n!cpu 65c02\n bra start\n";
        let at = |needle: &str| {
            let byte = src.find(needle).unwrap() + 1;
            let tokens = Language::Acme.tokenize(src);
            topic_at(Language::Acme, &tokens, src, byte, &data)
        };
        let summary = |f: Option<Found>| match f?.topic {
            Topic::Directive(_, k) => Some(k.summary),
            Topic::Instr(..) => None,
        };
        assert_eq!(summary(at("!addr")).as_deref(), Some("Block."));
        assert_eq!(summary(at("addr(")).as_deref(), Some("Function."));
        let lda = at("lda").unwrap();
        assert_eq!(guess_modes(&lda.operand, ""), [Abs, Rel]);
        assert!(at("bra").is_some_and(|f| instr_name(&f) == Some(("65c02", "bra"))));
    }

    /// Every pseudo opcode, function and illegal instruction of ACME has help.
    #[test]
    fn every_acme_word_has_help() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/manuals");
        let mut data = HoverData::default();
        for pack in c64_docs::authored::build(&dir.join("6510")).unwrap_or_default() {
            data.add(&pack);
        }
        if data.sets.is_empty() {
            eprintln!("SKIPPED: no manual 6510 in {}", dir.display());
        } else {
            // `jam` stops the processor: the manual only mentions it.
            for m in acme::ILLEGAL_MNEMONICS.iter().filter(|m| **m != "jam") {
                let known = |name: &str| data.instruction(Cpu::Nmos, name).is_some();
                assert!(known(m) || acme::usual_name(m).is_some_and(known), "{m}");
            }
        }
        let Ok(packs) = c64_docs::authored::build(&dir.join("acme-directives")) else {
            eprintln!("SKIPPED: no manual acme-directives in {}", dir.display());
            return;
        };
        for pack in &packs {
            let mut data = HoverData::default();
            data.add(pack);
            let words = acme::DIRECTIVES.iter().map(|d| format!("!{d}"));
            for word in words.chain(acme::FUNCTIONS.iter().map(|f| format!("{f}()"))) {
                let found = data.directive(Language::Acme, &word);
                assert!(found.is_some_and(|(_, k)| k.name == word), "{word}");
            }
        }
    }
}
