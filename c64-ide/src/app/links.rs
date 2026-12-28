//! Links of the editor: definitions and addresses (decision 0036).

use super::*;

/// Where "go to definition" leads.
pub(super) enum Jump {
    /// Characters of a file, selected.
    Select(PathBuf, std::ops::Range<usize>),
    /// A whole file (`#import`, `.include`).
    Open(PathBuf),
}

/// An assembly file of the project, its text and where its names are defined.
pub(super) type DefinitionSource = (PathBuf, String, Vec<(String, std::ops::Range<usize>)>);

impl IdeApp {
    /// With Ctrl held, the address under the pointer is a link to the memory
    /// view, opened if needed.
    /// Links of the editor while Ctrl is held: Ctrl+click goes to the
    /// definition of a name (decision 0036), Ctrl+Shift+click shows an address
    /// in the memory view (decision 0036).
    pub(super) fn editor_links(
        &mut self,
        ui: &Ui,
        i: usize,
        output: &egui::text_edit::TextEditOutput,
    ) {
        let response = &output.response.response;
        let (ctrl, shift, pointer) = ui.input(|inp| {
            (
                inp.modifiers.command,
                inp.modifiers.shift,
                inp.pointer.hover_pos(),
            )
        });
        if !ctrl {
            // Read again next time: the files may have changed.
            self.link_sources = None;
            self.definition_sources = None;
        }
        let Some(p) = pointer.filter(|_| ctrl && response.hovered()) else {
            return;
        };
        // The other files are not the same from one document to another.
        let id = self.docs[i].id;
        if self.link_doc.replace(id) != Some(id) {
            self.link_sources = None;
            self.definition_sources = None;
        }
        let cursor = output.galley.cursor_from_pos(p - output.galley_pos);
        let byte = char_to_byte(&self.docs[i].text, cursor.index.0);
        let (range, jump) = if shift {
            let Some(link) = self.address_at(i, byte) else {
                return;
            };
            (link.range, None)
        } else {
            let doc = &mut self.docs[i];
            let tokens = doc.tokens();
            let Some(link) = crate::definition::link_at(doc.language, &tokens, &doc.text, byte)
            else {
                return;
            };
            let Some(jump) = self.definition_target(i, &link) else {
                return;
            };
            (link.range, Some(jump))
        };
        let rect = word_rect(output, &self.docs[i].text, &range);
        if !rect.contains(p) {
            return;
        }
        ui.set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().hline(
            rect.x_range(),
            rect.bottom() - 1.0,
            Stroke::new(1.0, ui.visuals().hyperlink_color),
        );
        if response.clicked() {
            match jump {
                Some(jump) => self.jump(jump),
                None => {
                    if let Some(link) = self.address_at(i, byte) {
                        self.layout.set_open(Pane::Memory, true);
                        self.emu.show_address(link.addr);
                    }
                }
            }
        }
    }

    /// Address written at `byte` of tab `i` (decision 0036).
    pub(super) fn address_at(
        &mut self,
        i: usize,
        byte: usize,
    ) -> Option<crate::address_link::AddressLink> {
        let tokens = self.docs[i].tokens();
        let doc = &self.docs[i];
        let resolve = |name: &str| {
            let others = self
                .link_sources
                .get_or_insert_with(|| other_sources(&self.docs, i, &self.tree, doc.language));
            let scope = source_symbols::scope_at(doc.language, &tokens, &doc.text, byte);
            let current = Source::new(doc.language, &tokens, &doc.text);
            source_symbols::resolve(name, &scope, &current, others, self.emu.symbols())
        };
        crate::address_link::address_at(doc.language, &tokens, &doc.text, byte, resolve)
    }

    /// Where a link of tab `i` leads (decision 0036).
    pub(super) fn definition_target(
        &mut self,
        i: usize,
        link: &crate::definition::Link,
    ) -> Option<Jump> {
        use crate::definition::Wanted;
        let doc = &mut self.docs[i];
        let chars = |text: &str, r: std::ops::Range<usize>| {
            let start = text[..r.start].chars().count();
            start..start + text[r].chars().count()
        };
        match &link.wanted {
            Wanted::BasicLine(number) => {
                let tokens = doc.tokens();
                let start = crate::definition::basic_line(&tokens, &doc.text, *number)?;
                let end = start + number.to_string().len();
                Some(Jump::Select(doc.path.clone(), chars(&doc.text, start..end)))
            }
            Wanted::Import(file) => {
                let near = doc.path.parent().map(|d| d.join(file));
                let root = self.project.as_ref().map(|p| p.root.join(file));
                let main = (doc.language == Language::Acme)
                    .then(|| self.project.as_ref()?.main_path())
                    .flatten()
                    .and_then(|main| Some(main.parent()?.join(file)));
                main.into_iter()
                    .chain(near)
                    .chain(root)
                    .find(|p| p.is_file())
                    .map(Jump::Open)
            }
            Wanted::Name { name, scope } => {
                let tokens = doc.tokens();
                let language = doc.language;
                let current = source_symbols::places(language, &tokens, &doc.text);
                let path = doc.path.clone();
                let sources = self.definition_sources.get_or_insert_with(|| {
                    definition_sources(&self.docs, &path, &self.tree, language)
                });
                let others: Vec<&[(String, std::ops::Range<usize>)]> =
                    sources.iter().map(|(_, _, p)| p.as_slice()).collect();
                let (file, range) = crate::definition::find(
                    name,
                    scope,
                    &current,
                    &others,
                    language == Language::Tass,
                )?;
                Some(match file {
                    None => Jump::Select(path, chars(&self.docs[i].text, range)),
                    Some(f) => {
                        let (path, text, _) = &sources[f];
                        Jump::Select(path.clone(), chars(text, range))
                    }
                })
            }
        }
    }

    /// F2: definition of what is at the cursor.
    pub(super) fn definition_at_cursor(&mut self) {
        let (Some(i), Some((line, col))) = (self.active_text(), self.cursor) else {
            return;
        };
        // Files read again: nothing is held.
        self.definition_sources = None;
        let doc = &mut self.docs[i];
        let byte = char_to_byte(&doc.text, doc.char_index(line, col));
        let tokens = doc.tokens();
        let link = crate::definition::link_at(doc.language, &tokens, &doc.text, byte);
        match link.and_then(|link| self.definition_target(i, &link)) {
            Some(jump) => self.jump(jump),
            None => self.info(tr!("No definition found.")),
        }
        self.definition_sources = None;
    }

    /// Goes to a definition, the place left kept for "go back".
    pub(super) fn jump(&mut self, jump: Jump) {
        if let (Some(i), Some((line, col))) = (self.active_text(), self.cursor) {
            let doc = &self.docs[i];
            self.back
                .push((doc.path.clone(), doc.char_index(line, col)));
            if self.back.len() > MAX_BACK {
                self.back.remove(0);
            }
        }
        self.actions.push(match jump {
            Jump::Select(path, range) => Action::Select(path, range),
            Jump::Open(path) => Action::OpenFile(path),
        });
    }

    pub(super) fn can_go_back(&self) -> bool {
        match self.active().and_then(|a| self.docs[a].help.as_ref()) {
            Some(help) => help.can_go_back(),
            None => !self.back.is_empty(),
        }
    }

    /// Alt+←: back to the place left by the last jump; in the documentation,
    /// to the previous page.
    pub(super) fn go_back(&mut self) {
        if let Some(help) = self.active().and_then(|a| self.docs[a].help.as_mut()) {
            help.go_back();
            return;
        }
        while let Some((path, at)) = self.back.pop() {
            // A file closed since is opened again; a deleted one is skipped.
            if path.is_file() || self.docs.iter().any(|d| d.path == path) {
                self.actions.push(Action::Select(path, at..at));
                return;
            }
        }
    }
}

/// Definitions of the assembly sources other than the tab `current`: open
/// tabs as they are shown, and files of the project, all in `language`.
pub(super) fn other_sources(
    docs: &[Document],
    current: usize,
    tree: &[TreeNode],
    language: Language,
) -> Vec<Source> {
    fn add_files(nodes: &[TreeNode], docs: &[Document], language: Language, out: &mut Vec<Source>) {
        for node in nodes {
            if let Some(children) = &node.children {
                add_files(children, docs, language, out);
            } else if Language::from_path(&node.path).is_assembly()
                && !docs.iter().any(|d| d.path == node.path)
                && let Ok(bytes) = std::fs::read(&node.path)
            {
                let text = String::from_utf8_lossy(&bytes);
                out.push(Source::new(language, &language.tokenize(&text), &text));
            }
        }
    }
    let mut out: Vec<Source> = docs
        .iter()
        .enumerate()
        .filter(|(i, d)| *i != current && d.language.is_assembly())
        .map(|(_, d)| Source::new(language, &language.tokenize(&d.text), &d.text))
        .collect();
    add_files(tree, docs, language, &mut out);
    out
}

/// The assembly files of the project other than `current`: open tabs as they
/// are shown, then the files of the tree.
pub(super) fn definition_sources(
    docs: &[Document],
    current: &Path,
    tree: &[TreeNode],
    language: Language,
) -> Vec<DefinitionSource> {
    fn source(language: Language, path: &Path, text: String) -> DefinitionSource {
        let places = source_symbols::places(language, &language.tokenize(&text), &text);
        (path.to_path_buf(), text, places)
    }
    fn add_files(
        nodes: &[TreeNode],
        docs: &[Document],
        current: &Path,
        language: Language,
        out: &mut Vec<DefinitionSource>,
    ) {
        for node in nodes {
            if let Some(children) = &node.children {
                add_files(children, docs, current, language, out);
            } else if Language::from_path(&node.path).is_assembly()
                && node.path != current
                && !docs.iter().any(|d| d.path == node.path)
                && let Ok(bytes) = std::fs::read(&node.path)
            {
                // Same characters as once opened (CRLF read as LF).
                let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
                out.push(source(language, &node.path, text));
            }
        }
    }
    let mut out: Vec<DefinitionSource> = docs
        .iter()
        .filter(|d| d.path != current && d.language.is_assembly())
        .map(|d| source(language, &d.path, d.text.clone()))
        .collect();
    add_files(tree, docs, current, language, &mut out);
    out
}
