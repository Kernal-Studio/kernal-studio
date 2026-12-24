//! Links that lead nowhere, within a document and between documents.
//!
//! A link names a document and an anchor (`c64-memory#extcol`). Generated
//! pages count: a memory location or a keyword has a page only when it has
//! details, so a link to a location with a summary alone is broken.

use crate::model::{Block, Inline, Manual, Target};

/// Every link of a manual (prose and generated pages), in order.
pub fn targets(manual: &Manual) -> Vec<Target> {
    let mut out = Vec::new();
    let mut add = |inlines: &[Inline]| out.extend(inlines.iter().filter_map(|i| i.link.clone()));
    for s in &manual.sections {
        for b in &s.blocks {
            match b {
                Block::Paragraph(i) => add(i),
                Block::List(items) => items.iter().for_each(|i| add(i)),
                Block::Table { rows, .. } => rows.iter().flatten().for_each(|c| add(c)),
                Block::Heading(_) | Block::Code(_) | Block::Image { .. } => {}
            }
        }
    }
    out
}

/// Links of `manual` to a missing section: of the manual itself, or of a
/// manual of `others` with the target's id (any language: anchors are the
/// same in all of them). A link to a document absent from `others` is not
/// checked: that document may simply not be installed.
pub fn broken(manual: &Manual, others: &[Manual]) -> Vec<Target> {
    let exists = |m: &Manual, anchor: &str| anchor.is_empty() || m.section(anchor).is_some();
    let mut out: Vec<Target> = Vec::new();
    for t in targets(manual) {
        let ok = if t.manual == manual.id {
            exists(manual, &t.anchor)
        } else {
            let mut same = others.iter().filter(|m| m.id == t.manual).peekable();
            same.peek().is_none() || same.any(|m| exists(m, &t.anchor))
        };
        if !ok && !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Section;

    fn manual(id: &str, anchors: &[&str], links: &[&str]) -> Manual {
        let mut sections: Vec<Section> = anchors
            .iter()
            .map(|a| Section {
                title: a.to_string(),
                anchor: a.to_string(),
                level: 1,
                blocks: vec![],
            })
            .collect();
        sections[0].blocks.push(Block::Paragraph(
            links
                .iter()
                .map(|l| Inline::link("x", Target::parse(l, id)))
                .collect(),
        ));
        Manual {
            id: id.into(),
            title: id.into(),
            sections,
        }
    }

    #[test]
    fn links_within_and_between_documents() {
        let a = manual(
            "a",
            &["one", "two"],
            &["#two", "#three", "b#here", "b#gone", "b#", "missing#any"],
        );
        let b = manual("b", &["here"], &[]);
        let broken: Vec<String> = broken(&a, &[b]).iter().map(|t| t.to_string()).collect();
        assert_eq!(broken, ["a#three", "b#gone"]);
    }
}
