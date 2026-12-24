//! Full-text search in the manuals, ignoring case and accents. The manuals
//! fit in memory: a search goes through all of them, on an index of folded
//! text built once.

use crate::model::{Block, Inline, Manual, plain};

/// Lower case without accents, so that accented and plain spellings match.
/// The accented letters below are data.
pub fn fold(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            'à' | 'â' | 'ä' | 'á' => folded.push('a'),
            'é' | 'è' | 'ê' | 'ë' => folded.push('e'),
            'î' | 'ï' | 'í' => folded.push('i'),
            'ô' | 'ö' | 'ó' => folded.push('o'),
            'ù' | 'û' | 'ü' | 'ú' => folded.push('u'),
            'ÿ' => folded.push('y'),
            'ç' => folded.push('c'),
            'œ' => folded.push_str("oe"),
            'æ' => folded.push_str("ae"),
            '’' | '‘' => folded.push('\''),
            '“' | '”' => folded.push('"'),
            '\u{a0}' => folded.push(' '),
            c => folded.push(c),
        }
    }
    folded
}

/// Folded text of each section of a manual (title included).
#[derive(Debug, Clone, Default)]
pub struct Index {
    manual: String,
    /// (anchor, folded title, folded text)
    sections: Vec<(String, String, String)>,
}

impl Index {
    pub fn new(manual: &Manual) -> Self {
        let sections = manual
            .sections
            .iter()
            .map(|s| {
                let mut text = fold(&s.title);
                for b in &s.blocks {
                    text.push(' ');
                    collect(b, &mut text);
                }
                (s.anchor.clone(), fold(&s.title), text)
            })
            .collect();
        Self {
            manual: manual.id.clone(),
            sections,
        }
    }
}

fn collect(block: &Block, out: &mut String) {
    let mut add = |inlines: &[Inline]| {
        out.push_str(&fold(&plain(inlines)));
        out.push(' ');
    };
    match block {
        Block::Heading(h) | Block::Image { caption: h, .. } => {
            out.push_str(&fold(h));
            out.push(' ');
        }
        Block::Code(c) => {
            out.push_str(&fold(&c.text));
            out.push(' ');
        }
        Block::Paragraph(p) => add(p),
        Block::Table { rows, .. } => rows.iter().flatten().for_each(|c| add(c)),
        Block::List(items) => items.iter().for_each(|i| add(i)),
    }
}

/// A search result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub manual: String,
    pub anchor: String,
    pub score: usize,
}

/// Sections that contain all the words, most relevant first: number of
/// occurrences, and a strong bonus for words of the title.
pub fn search<'a>(indexes: impl IntoIterator<Item = &'a Index>, query: &str) -> Vec<Hit> {
    let folded = fold(query);
    let words: Vec<&str> = folded.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for index in indexes {
        for (anchor, title, text) in &index.sections {
            if !words.iter().all(|w| text.contains(w)) {
                continue;
            }
            let score = words
                .iter()
                .map(|w| {
                    let exact_title = title
                        .split(|c: char| !c.is_alphanumeric() && c != '.')
                        .any(|t| t == *w);
                    text.matches(w).count()
                        + 20 * usize::from(title.contains(w))
                        + 40 * usize::from(exact_title)
                })
                .sum();
            hits.push(Hit {
                manual: index.manual.clone(),
                anchor: anchor.clone(),
                score,
            });
        }
    }
    // Stable sort: on equal scores, the order of the manuals.
    hits.sort_by_key(|h| std::cmp::Reverse(h.score));
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folding_ignores_case_and_accents() {
        assert_eq!(
            fold("\u{c9}crire un TH\u{c8}ME, c\u{153}ur"),
            "ecrire un theme, coeur"
        );
    }

    #[test]
    fn titles_rank_first() {
        use crate::model::{Block, Inline, Manual, Section};
        let section = |title: &str, anchor: &str, text: &str| Section {
            title: title.into(),
            anchor: anchor.into(),
            level: 2,
            blocks: vec![Block::Paragraph(vec![Inline::text(text)])],
        };
        let manual = Manual {
            id: "6510".into(),
            title: "6510".into(),
            sections: vec![
                section("ADC — Add with carry", "adc", "A + M + C, op\u{e9}ration"),
                section("CLC — Clear carry", "clc", "C = 0"),
                section("LDA — Load accumulator", "lda", "Copies a byte into A."),
                section("STA — Store accumulator", "sta", "Writes A, unlike lda."),
            ],
        };
        let index = Index::new(&manual);
        let hits = search([&index], "lda");
        assert_eq!(hits[0].anchor, "lda");
        let hits = search([&index], "carry");
        assert_eq!(hits.len(), 2, "{hits:?}");
        assert!(search([&index], "   ").is_empty());
        assert!(search([&index], "word-not-found-xyz").is_empty());
        // Accents ignored.
        assert!(!search([&index], "op\u{e9}ration").is_empty());
    }
}
