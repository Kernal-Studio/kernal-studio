//! Completion in the text editor: names of the project, words chosen in the
//! list (`completion.rs`, decision 0052).

use super::*;
use crate::completion::{Done, OtherFile, Place};
use crate::source_symbols::{Name, names};
use std::time::SystemTime;

/// What the names of a file were read from.
#[derive(PartialEq, Eq)]
enum Version {
    /// Text of an open tab.
    Open(u64),
    Disk(Option<SystemTime>, u64),
}

/// Names of the other assembly files of the project, read again only when a
/// file changes.
#[derive(Default)]
pub(super) struct ProjectNames {
    /// Language of the files when they were read.
    language: Option<Language>,
    files: Vec<(PathBuf, Version, Vec<Name>)>,
}

impl ProjectNames {
    /// Follows the open tabs and the files of the tree, except `current`.
    fn update(&mut self, docs: &[Document], current: &Path, tree: &[TreeNode], language: Language) {
        if self.language.replace(language) != Some(language) {
            self.files.clear();
        }
        fn paths(nodes: &[TreeNode], out: &mut Vec<PathBuf>) {
            for node in nodes {
                match &node.children {
                    Some(children) => paths(children, out),
                    None if Language::from_path(&node.path).is_assembly() => {
                        out.push(node.path.clone());
                    }
                    None => {}
                }
            }
        }
        let read = |text: &str| names(language, &language.tokenize(text), text);
        let mut known: HashMap<PathBuf, (Version, Vec<Name>)> = std::mem::take(&mut self.files)
            .into_iter()
            .map(|(path, version, names)| (path, (version, names)))
            .collect();
        let mut wanted = Vec::new();
        let open = |d: &&Document| d.language.is_assembly() && d.path != current;
        wanted.extend(docs.iter().filter(open).map(|d| d.path.clone()));
        let first_closed = wanted.len();
        paths(tree, &mut wanted);
        for (n, path) in wanted.into_iter().enumerate() {
            let doc = docs.iter().find(|d| d.path == path);
            if path == current || (n >= first_closed && doc.is_some()) {
                continue;
            }
            let version = match doc {
                Some(doc) => {
                    let mut hasher = DefaultHasher::new();
                    doc.text.hash(&mut hasher);
                    Version::Open(hasher.finish())
                }
                None => match std::fs::metadata(&path) {
                    Ok(m) => Version::Disk(m.modified().ok(), m.len()),
                    Err(_) => continue,
                },
            };
            let names = match known.remove(&path) {
                Some((v, names)) if v == version => names,
                _ => match doc {
                    Some(doc) => read(&doc.text),
                    None => match std::fs::read(&path) {
                        Ok(bytes) => read(&String::from_utf8_lossy(&bytes)),
                        Err(_) => continue,
                    },
                },
            };
            self.files.push((path, version, names));
        }
    }
}

impl IdeApp {
    /// Keys of the list, before the editor sees them; returns whether the
    /// text changed.
    pub(super) fn completion_keys(&mut self, ctx: &egui::Context, i: usize) -> bool {
        let id = self.text_id(i);
        match self.completion.keys(ctx, id, &self.docs[i].text) {
            Done::Nothing => false,
            Done::Closed => {
                ctx.memory_mut(|m| m.request_focus(id));
                false
            }
            Done::Insert(range, word) => {
                let text = &self.docs[i].text;
                let cursor = text[..range.start].chars().count() + word.chars().count();
                let new = [&text[..range.start], &word, &text[range.end..]].concat();
                self.replace_text(ctx, i, new, cursor);
                ctx.memory_mut(|m| m.request_focus(id));
                true
            }
        }
    }

    /// Makes the list again after the text or the cursor changed, and shows
    /// it. `typed`: a character of a word was typed in this frame.
    pub(super) fn show_completion(
        &mut self,
        ui: &Ui,
        i: usize,
        output: &egui::text_edit::TextEditOutput,
        typed: bool,
    ) {
        let id = output.response.response.id;
        let cursor = output
            .state
            .cursor
            .char_range()
            .filter(|r| r.is_empty() && ui.memory(|m| m.has_focus(id)))
            .map(|r| super::editor::char_to_byte(&self.docs[i].text, r.primary.index.0));
        let wanted = self.completion.wants(id, &self.docs[i].text, cursor, typed);
        if wanted && let Some(byte) = cursor {
            if !self.completion.is_open() {
                let current = self.docs[i].path.clone();
                let language = self.docs[i].language;
                self.project_names
                    .update(&self.docs, &current, &self.tree, language);
            }
            let builtin = self
                .project
                .as_ref()
                .is_some_and(|p| p.build.assembler == AssemblerKind::KernalKompiler);
            let others: Vec<(String, &[Name])> = self
                .project_names
                .files
                .iter()
                .map(|(path, _, names)| {
                    let file = path.file_name().unwrap_or_default();
                    (file.to_string_lossy().into_owned(), names.as_slice())
                })
                .collect();
            let others: Vec<OtherFile> = others
                .iter()
                .map(|(file, names)| OtherFile { file, names })
                .collect();
            let doc = &mut self.docs[i];
            let tokens = doc.tokens();
            let place = Place {
                language: doc.language,
                builtin,
                tokens: &tokens,
                text: &doc.text,
                byte,
                others: &others,
                hover: self.help.hover_data(),
            };
            let found = crate::completion::find(&place, self.completion.asked());
            self.completion.set(id, &doc.text, byte, found);
        }
        if let Some(word) = self.completion.word(id) {
            // The help of a word under the mouse would cover the list.
            self.hover = None;
            let rect = word_rect(output, &self.docs[i].text, &word);
            if ui.clip_rect().intersects(rect) {
                let font = FontId::new(self.font_size, crate::fonts::editor_family());
                self.completion.show(ui.ctx(), rect, &font);
            }
        }
    }
}

/// Whether the last character typed in this frame belongs to a word, or
/// starts a directive.
pub(super) fn typed_word(ctx: &egui::Context) -> bool {
    let last = ctx.input(|i| {
        i.events.iter().rev().find_map(|e| match e {
            egui::Event::Text(text) => text.chars().next_back(),
            _ => None,
        })
    });
    last.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '#'))
}
