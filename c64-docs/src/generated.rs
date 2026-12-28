//! Pages generated from the structured parts of a pack (memory map,
//! keywords, instructions), so that they can be read and searched in the documentation
//! window like prose. Headings are in the language of the pack.

use c64_i18n::{Lang, tr_noop, translate_to};

use crate::instructions::{Extra, Instruction, InstructionSet, Kind};
use crate::keywords::{Keyword, Keywords};
use crate::memory::{Bank, Location, MemoryMap, Region};
use crate::model::{Block, Code, Inline, Manual, Section, Target, slug};
use crate::pack::Pack;

/// Text of a generated page in the language of the pack (English if the
/// interface has no translation in that language).
fn t(lang: Lang, text: &'static str) -> &'static str {
    translate_to(lang, text)
}

/// Manual shown for a pack: its prose, then the generated pages, written in
/// the language of the pack.
pub fn manual(pack: &Pack) -> Manual {
    let id = &pack.manifest.id;
    let lang = Lang::from_code(&pack.manifest.lang).unwrap_or(Lang::En);
    let mut m = pack.manual.clone().unwrap_or_else(|| Manual {
        id: id.clone(),
        title: pack.manifest.title.clone(),
        sections: Vec::new(),
    });
    m.id = id.clone();
    m.title = pack.manifest.title.clone();
    if let Some(memory) = &pack.memory {
        m.sections.extend(memory_sections(memory, id, lang));
    }
    if let Some(k) = &pack.keywords {
        m.sections.extend(keyword_sections(k, id, lang));
    }
    if let Some(set) = &pack.instructions {
        m.sections.extend(instruction_sections(set, id, lang));
    }
    m.dedup_anchors();
    m
}

/// `$D020`, or `$D000-$D02E` for a range.
pub fn address_range(start: u16, end: u16) -> String {
    if start == end {
        format!("${start:04X}")
    } else {
        format!("${start:04X}-${end:04X}")
    }
}

fn cell(text: impl Into<String>) -> Vec<Inline> {
    vec![Inline::text(text)]
}

fn code_cell(text: impl Into<String>) -> Vec<Inline> {
    vec![Inline::code(text)]
}

/// Blocks of a short Markdown text.
fn markdown(text: &str, doc: &str) -> Vec<Block> {
    crate::authored::sections_of(&format!("# x\n\n{text}"), doc)
        .ok()
        .and_then(|s| s.into_iter().next())
        .map(|s| s.blocks)
        .unwrap_or_else(|| vec![Block::Paragraph(cell(text))])
}

fn see_also(link: &Option<String>, doc: &str, lang: Lang) -> Option<Block> {
    let target = Target::parse(link.as_deref()?, doc);
    Some(Block::Paragraph(vec![
        Inline::text(t(lang, tr_noop!("See also: "))),
        Inline::link(target.to_string(), target),
    ]))
}

fn has_details(l: &Location) -> bool {
    l.description.is_some() || !l.bits.is_empty() || !l.values.is_empty()
}

/// Anchor of the page of a region: from its addresses and bank, the same
/// in every language (`region-d000-d3ff-io`).
fn region_anchor(r: &Region) -> String {
    let bank = match r.bank {
        Bank::Ram => "ram",
        Bank::Basic => "basic",
        Bank::Kernal => "kernal",
        Bank::Chargen => "chargen",
        Bank::Io => "io",
    };
    format!("region-{:04x}-{:04x}-{bank}", r.start, r.end)
}

/// Smallest region of the same bank that holds a location.
fn region_of<'a>(map: &'a MemoryMap, l: &Location) -> Option<&'a Region> {
    map.regions
        .iter()
        .filter(|r| r.bank == l.bank && r.start <= l.addr && l.end() <= r.end)
        .min_by_key(|r| r.end - r.start)
}

/// Language of the code of a keyword list, to colour its syntax lines.
fn code_language(keywords: &str) -> Option<&'static str> {
    match keywords {
        "basic-v2" => Some("basic"),
        "basic-7" => Some("basic-7"),
        "basic-3.5" => Some("basic-3.5"),
        "kickass" | "kernalkompiler" => Some("asm"),
        "64tass" => Some("64tass"),
        "acme" => Some("acme"),
        _ => None,
    }
}

fn memory_sections(map: &MemoryMap, doc: &str, lang: Lang) -> Vec<Section> {
    let mut regions: Vec<&Region> = map.regions.iter().collect();
    regions.sort_by_key(|r| (r.start, std::cmp::Reverse(r.end)));
    let mut locations: Vec<&Location> = map.locations.iter().collect();
    locations.sort_by_key(|l| (l.addr, l.bank != Bank::Ram));
    let holds = |r: &Region| {
        locations
            .iter()
            .any(|l| region_of(map, l).is_some_and(|x| std::ptr::eq(x, r)))
    };

    let mut rows = vec![vec![
        cell(t(lang, tr_noop!("Addresses"))),
        cell(t(lang, tr_noop!("Name"))),
        cell(t(lang, tr_noop!("Description"))),
    ]];
    for r in &regions {
        let name = if holds(r) {
            vec![Inline::link(
                r.name.clone(),
                Target::new(doc, &region_anchor(r)),
            )]
        } else if let Some(link) = &r.link {
            vec![Inline::link(r.name.clone(), Target::parse(link, doc))]
        } else {
            cell(r.name.clone())
        };
        rows.push(vec![
            code_cell(address_range(r.start, r.end)),
            name,
            cell(r.summary.clone().unwrap_or_default()),
        ]);
    }
    let mut out = vec![Section {
        title: t(lang, tr_noop!("Memory map")).into(),
        anchor: "memory-map".into(),
        level: 1,
        blocks: vec![Block::Table { header: true, rows }],
    }];

    let mut groups: Vec<(Option<&Region>, Vec<&Location>)> = Vec::new();
    for l in &locations {
        let r = region_of(map, l);
        match groups.iter_mut().find(|(g, _)| match (g, r) {
            (Some(a), Some(b)) => std::ptr::eq(*a, b),
            (None, None) => true,
            _ => false,
        }) {
            Some((_, v)) => v.push(l),
            None => groups.push((r, vec![l])),
        }
    }
    for (region, locs) in groups {
        let (title, anchor) = match region {
            Some(r) => (
                format!("{} ({})", r.name, address_range(r.start, r.end)),
                region_anchor(r),
            ),
            None => (
                t(lang, tr_noop!("Other locations")).into(),
                "region-other".into(),
            ),
        };
        let mut blocks = Vec::new();
        if let Some(r) = region {
            if let Some(s) = &r.summary {
                blocks.push(Block::Paragraph(cell(s.clone())));
            }
            blocks.extend(see_also(&r.link, doc, lang));
        }
        let mut rows = vec![vec![
            cell(t(lang, tr_noop!("Address"))),
            cell(t(lang, tr_noop!("Name"))),
            cell(t(lang, tr_noop!("Description"))),
        ]];
        for l in &locs {
            let name = if has_details(l) {
                vec![Inline::link(
                    l.name.clone(),
                    Target::new(doc, &slug(&l.name)),
                )]
            } else {
                code_cell(l.name.clone())
            };
            rows.push(vec![
                code_cell(address_range(l.addr, l.end())),
                name,
                cell(l.summary.clone()),
            ]);
        }
        blocks.push(Block::Table { header: true, rows });
        out.push(Section {
            title,
            anchor,
            level: 2,
            blocks,
        });
        for l in locs.into_iter().filter(|l| has_details(l)) {
            out.push(location_section(l, doc, lang));
        }
    }
    out
}

fn location_section(l: &Location, doc: &str, lang: Lang) -> Section {
    let mut blocks = vec![Block::Paragraph(cell(l.summary.clone()))];
    if let Some(access) = &l.access {
        let text = match access.as_str() {
            "r" => t(lang, tr_noop!("Read only.")),
            "w" => t(lang, tr_noop!("Write only.")),
            _ => t(lang, tr_noop!("Read and write.")),
        };
        blocks.push(Block::Paragraph(vec![Inline::text(text)]));
    }
    if let Some(d) = &l.description {
        blocks.extend(markdown(d, doc));
    }
    if !l.bits.is_empty() {
        let mut rows = vec![vec![
            cell(t(lang, tr_noop!("Bits"))),
            cell(t(lang, tr_noop!("Name"))),
            cell(t(lang, tr_noop!("Meaning"))),
        ]];
        for b in &l.bits {
            rows.push(vec![
                code_cell(b.bits.clone()),
                cell(b.name.clone().unwrap_or_default()),
                cell(b.summary.clone()),
            ]);
        }
        blocks.push(Block::Table { header: true, rows });
    }
    if !l.values.is_empty() {
        let mut rows = vec![vec![
            cell(t(lang, tr_noop!("Value"))),
            cell(t(lang, tr_noop!("Meaning"))),
        ]];
        for v in &l.values {
            rows.push(vec![
                code_cell(v.value.to_string()),
                cell(v.summary.clone()),
            ]);
        }
        blocks.push(Block::Table { header: true, rows });
    }
    blocks.extend(see_also(&l.link, doc, lang));
    Section {
        title: format!("{} {}", address_range(l.addr, l.end()), l.name),
        anchor: slug(&l.name),
        level: 3,
        blocks,
    }
}

fn keyword_sections(k: &Keywords, doc: &str, lang: Lang) -> Vec<Section> {
    let detailed = |kw: &Keyword| kw.syntax.is_some() || kw.description.is_some();
    // Columns that no keyword fills are left out (directives have neither
    // abbreviation nor token).
    let abbrevs = k.keywords.iter().any(|kw| kw.abbrev.is_some());
    let tokens = k.keywords.iter().any(|kw| kw.token.is_some());
    let mut header = vec![cell(t(lang, tr_noop!("Keyword")))];
    if abbrevs {
        header.push(cell(t(lang, tr_noop!("Abbreviation"))));
    }
    if tokens {
        header.push(cell(t(lang, tr_noop!("Token"))));
    }
    header.push(cell(t(lang, tr_noop!("Description"))));
    let mut rows = vec![header];
    for kw in &k.keywords {
        let name = if detailed(kw) {
            vec![Inline::link(
                kw.name.clone(),
                Target::new(doc, &kw.anchor()),
            )]
        } else if let Some(link) = &kw.link {
            vec![Inline::link(kw.name.clone(), Target::parse(link, doc))]
        } else {
            code_cell(kw.name.clone())
        };
        let mut row = vec![name];
        if abbrevs {
            row.push(code_cell(kw.abbrev.clone().unwrap_or_default()));
        }
        if tokens {
            row.push(code_cell(
                kw.token.map(|t| format!("${t:02X}")).unwrap_or_default(),
            ));
        }
        row.push(cell(kw.summary.clone()));
        rows.push(row);
    }
    let mut out = vec![Section {
        title: t(lang, tr_noop!("Keywords")).into(),
        anchor: "keywords".into(),
        level: 1,
        blocks: vec![Block::Table { header: true, rows }],
    }];
    for kw in k.keywords.iter().filter(|kw| detailed(kw)) {
        let mut blocks = vec![Block::Paragraph(cell(kw.summary.clone()))];
        if let Some(s) = &kw.syntax {
            blocks.push(Block::Heading(t(lang, tr_noop!("Syntax")).into()));
            blocks.push(Block::Code(Code::new(
                s.as_str(),
                code_language(&k.language),
            )));
        }
        if let Some(d) = &kw.description {
            blocks.extend(markdown(d, doc));
        }
        if let Some(link) = &kw.link {
            let target = Target::parse(link, doc);
            let text = kw.section.clone().unwrap_or_else(|| target.to_string());
            blocks.push(Block::Paragraph(vec![
                Inline::text(t(lang, tr_noop!("See also: "))),
                Inline::link(text, target),
            ]));
        }
        out.push(Section {
            title: kw.name.clone(),
            anchor: kw.anchor(),
            level: 2,
            blocks,
        });
    }
    out
}

/// Table of instructions, with links to their pages.
fn instruction_table(instrs: &[&Instruction], doc: &str, lang: Lang) -> Block {
    let mut rows = vec![vec![
        cell(t(lang, tr_noop!("Instruction"))),
        cell(t(lang, tr_noop!("Description"))),
    ]];
    for i in instrs {
        rows.push(vec![
            vec![Inline::link(
                i.name.to_uppercase(),
                Target::new(doc, &i.anchor()),
            )],
            cell(i.title.clone()),
        ]);
    }
    Block::Table { header: true, rows }
}

/// Page of one instruction.
fn instruction_section(i: &Instruction, doc: &str, lang: Lang) -> Section {
    let mut blocks = vec![
        Block::Paragraph(cell(i.summary.clone())),
        Block::Paragraph(vec![
            Inline::bold(t(lang, tr_noop!("Operation: "))),
            Inline::code(i.operation.clone()),
        ]),
        Block::Paragraph(vec![
            Inline::bold(t(lang, tr_noop!("Flags: "))),
            Inline::text(i.flags_text(lang)),
        ]),
    ];
    if !i.aliases.is_empty() {
        let names: Vec<String> = i.aliases.iter().map(|a| a.to_uppercase()).collect();
        blocks.push(Block::Paragraph(vec![
            Inline::bold(t(lang, tr_noop!("Other names: "))),
            Inline::text(names.join(", ")),
        ]));
    }
    let status = match i.kind {
        Kind::Official => None,
        Kind::Illegal => Some(tr_noop!(
            "Illegal opcode: not documented by MOS, but reliable on every C64."
        )),
        Kind::Unstable => Some(tr_noop!(
            "Unstable illegal opcode: use only in the documented cases."
        )),
    };
    if let Some(text) = status {
        blocks.push(Block::Paragraph(vec![Inline::bold(t(lang, text))]));
    }
    let mut rows = vec![
        [
            tr_noop!("Mode"),
            tr_noop!("Syntax"),
            tr_noop!("Opcode"),
            tr_noop!("Bytes"),
            tr_noop!("Cycles"),
        ]
        .map(|h| cell(t(lang, h)))
        .to_vec(),
    ];
    for o in &i.opcodes {
        let mode = if o.illegal {
            t(lang, tr_noop!("{mode} (illegal)")).replace("{mode}", o.mode.name(lang))
        } else {
            o.mode.name(lang).into()
        };
        let cycles = match o.extra {
            Extra::None => o.cycles.to_string(),
            e => format!("{} ({})", o.cycles, e.text(lang)),
        };
        rows.push(vec![
            cell(mode),
            code_cell(i.syntax(o.mode, lang)),
            code_cell(format!("${:02X}", o.code)),
            cell(o.mode.size().to_string()),
            cell(cycles),
        ]);
    }
    blocks.push(Block::Table { header: true, rows });
    if !i.notes.is_empty() {
        blocks.push(Block::Heading(t(lang, tr_noop!("Notes")).into()));
        blocks.push(Block::List(
            i.notes
                .iter()
                .map(|n| {
                    markdown(n, doc)
                        .into_iter()
                        .find_map(|b| match b {
                            Block::Paragraph(p) => Some(p),
                            _ => None,
                        })
                        .unwrap_or_else(|| cell(n.clone()))
                })
                .collect(),
        ));
    }
    Section {
        title: i.heading(),
        anchor: i.anchor(),
        level: 2,
        blocks,
    }
}

/// The list of all instructions, then one chapter per group with the page
/// of each of its instructions.
fn instruction_sections(set: &InstructionSet, doc: &str, lang: Lang) -> Vec<Section> {
    let all: Vec<&Instruction> = set.instructions.iter().collect();
    let mut out = vec![Section {
        title: t(lang, tr_noop!("All instructions")).into(),
        anchor: "instructions".into(),
        level: 1,
        blocks: vec![instruction_table(&all, doc, lang)],
    }];
    for g in &set.groups {
        let members: Vec<&Instruction> = all.iter().copied().filter(|i| i.group == g.id).collect();
        let mut blocks = g
            .text
            .as_deref()
            .map(|t| markdown(t, doc))
            .unwrap_or_default();
        blocks.push(instruction_table(&members, doc, lang));
        out.push(Section {
            title: g.title.clone(),
            anchor: g.id.clone(),
            level: 1,
            blocks,
        });
        out.extend(members.iter().map(|i| instruction_section(i, doc, lang)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::{Manifest, Source};

    #[test]
    fn memory_pages() {
        let map: MemoryMap = toml::from_str(
            r#"
            [[region]]
            start = 0xD000
            end = 0xD3FF
            name = "VIC-II"
            bank = "io"
            [[region]]
            start = 0x0400
            end = 0x07E7
            name = "Screen RAM"
            [[location]]
            addr = 0xD020
            bank = "io"
            name = "EXTCOL"
            summary = "Border color"
            bits = [{ bits = "0-3", summary = "color" }]
            [[location]]
            addr = 0xD021
            bank = "io"
            name = "BGCOL0"
            summary = "Background color"
            "#,
        )
        .unwrap();
        let mut pack = Pack::new(Manifest::new("m", "en", "Memory", Source::Authored));
        pack.memory = Some(map);
        let m = manual(&pack);
        let anchors: Vec<_> = m.sections.iter().map(|s| s.anchor.as_str()).collect();
        assert_eq!(anchors, ["memory-map", "region-d000-d3ff-io", "extcol"]);
        assert_eq!(m.sections[2].title, "$D020 EXTCOL");
    }
}
