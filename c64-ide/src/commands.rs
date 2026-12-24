//! Commands of the search box (decision 0037): every command of the
//! menus, found by typing. They come from the menu code itself (`menu.rs`), so
//! the list always matches the menus.

use c64_docs::search::fold;
use egui::{RichText, Ui};

use crate::menu::Entry;

/// Indexes of the entries that match every word of `query`, best first:
/// enabled before disabled, then words found in the label before words found
/// only in the menus, then words at the start of a word; menu order
/// otherwise. Case and accents are ignored.
pub fn matches(entries: &[Entry], query: &str) -> Vec<usize> {
    let words: Vec<String> = fold(query).split_whitespace().map(str::to_owned).collect();
    let mut found: Vec<(usize, u32)> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            let label = fold(&e.item.label);
            let path = fold(&e.path.join(" "));
            let mut score = 0;
            for w in &words {
                score += if starts_word(&label, w) {
                    3
                } else if label.contains(w.as_str()) {
                    2
                } else if path.contains(w.as_str()) {
                    1
                } else {
                    return None;
                };
            }
            if e.item.enabled {
                score += 100;
            }
            Some((i, score))
        })
        .collect();
    // Stable: the menu order is kept among equals.
    found.sort_by_key(|f| std::cmp::Reverse(f.1));
    found.into_iter().map(|(i, _)| i).collect()
}

fn starts_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric())
    })
}

/// A command as a row of the search box; `selected` on the accent colour.
pub fn row(ui: &mut Ui, entry: &Entry, selected: bool) -> egui::Response {
    let item = &entry.item;
    let mut text = egui::text::LayoutJob::default();
    let style = ui.style();
    let mut add = |rich: RichText| {
        rich.append_to(
            &mut text,
            style,
            egui::FontSelection::Default,
            egui::Align::Center,
        );
    };
    // The menus that lead to the command, then the command.
    if !entry.path.is_empty() {
        let path = RichText::new(format!("{} ▸ ", entry.path.join(" ▸ ")));
        // Weak text cannot be read on the accent colour.
        add(if selected {
            path.color(ui.visuals().selection.stroke.color.gamma_multiply(0.8))
        } else {
            path.weak()
        });
    }
    add(RichText::new(&item.label));
    let mut button = match item.pic {
        Some(pic) => egui::Button::selectable(selected, (pic.image(ui), text)),
        None => egui::Button::selectable(selected, text),
    };
    if let Some(keys) = item.keys {
        let keys = RichText::new(keys.text(ui.ctx()));
        button = button.shortcut_text(if selected {
            keys.color(ui.visuals().selection.stroke.color.gamma_multiply(0.8))
        } else {
            keys.weak()
        });
    }
    let width = ui.available_width();
    let mut r = ui.add_enabled(item.enabled, button.min_size(egui::vec2(width, 0.0)));
    if let Some(h) = &item.hover {
        r = r.on_hover_text(h);
    }
    if let Some(h) = &item.disabled_hover {
        r = r.on_disabled_hover_text(h);
    }
    if let Some((mark, on)) = item.mark {
        crate::theme::tick(ui, &r, mark, on);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::Item;

    fn entry(path: &[&str], label: &str, enabled: bool) -> Entry {
        Entry {
            path: path.iter().map(|s| s.to_string()).collect(),
            item: Item::new(label).enabled(enabled),
        }
    }

    #[test]
    fn words_match_labels_then_menus() {
        let entries = [
            entry(&["File"], "Save all", true),
            entry(&["Emulator", "Datasette"], "Save the tape as…", false),
            entry(&["File"], "Save", true),
            entry(&["Emulator", "Drive 8"], "Insert a disk…", true),
            entry(&["Édition"], "Réglages", true),
        ];
        assert_eq!(matches(&entries, ""), [0, 2, 3, 4, 1]);
        assert_eq!(matches(&entries, "save"), [0, 2, 1]);
        // A word found only in the menus counts less than in the label.
        assert_eq!(matches(&entries, "drive"), [3]);
        assert_eq!(matches(&entries, "disk ins"), [3]);
        assert_eq!(matches(&entries, "tape SAVE"), [1]);
        // Accents and case are ignored.
        assert_eq!(matches(&entries, "edition reglage"), [4]);
        assert!(matches(&entries, "cobol").is_empty());
    }
}
