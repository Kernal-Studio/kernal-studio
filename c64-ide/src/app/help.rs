//! Documentation opened from the editor and the menus.

use super::*;

impl IdeApp {
    /// F1: documentation of the instruction or directive under the cursor,
    /// otherwise the home page of the documentation.
    pub(super) fn help_at_cursor(&mut self) {
        let mut link = None;
        if let (Some(a), Some((line, col))) = (self.active_text(), self.cursor) {
            let doc = &mut self.docs[a];
            let chars = doc.char_index(line, col);
            let byte = char_to_byte(&doc.text, chars);
            let tokens = doc.tokens();
            let data = self.help.hover_data();
            if let Some(found) =
                crate::help_topic::topic_at(doc.language, &tokens, &doc.text, byte, data)
            {
                link = Some(found.topic.link(&mut self.help));
            }
        }
        match link {
            Some(link) => self.show_help(link, false),
            None => self.show_help_home(false),
        }
    }

    /// Brings the documentation to the front, on `link` (see
    /// [`Self::front_help`]).
    pub(super) fn show_help(&mut self, link: c64_docs::model::Target, new_tab: bool) {
        self.front_help(Some(link.clone()), new_tab).show_link(link);
    }

    /// Same, on its home page.
    pub(super) fn show_help_home(&mut self, new_tab: bool) {
        self.front_help(None, new_tab).show_home();
    }

    /// Brings to the front the documentation tab seen last, or a new one
    /// starting on `start` (`None`: the home page) if there is none or `new_tab` asks for it.
    pub(super) fn front_help(
        &mut self,
        start: Option<c64_docs::model::Target>,
        new_tab: bool,
    ) -> &mut HelpTab {
        let seen = |i: &usize| self.docs[*i].help.as_ref().map_or(0.0, |h| h.seen);
        let last = (0..self.docs.len())
            .filter(|&i| self.docs[i].help.is_some())
            .max_by(|a, b| seen(a).total_cmp(&seen(b)));
        let i = match last {
            Some(i) if !new_tab => i,
            _ => self.add_document(Document::from_help(HelpTab::new(start))),
        };
        self.reveal(i);
        self.focus_editor = true;
        self.docs[i].help.as_mut().expect("documentation tab")
    }

    /// Opens `tab`, for a link of the documentation tab shown in an area, behind it,
    /// after the documentation tabs that follow it.
    pub(super) fn open_help_behind(&mut self, area: AreaId, tab: HelpTab) {
        let Some(shown) = self.areas.get(area) else {
            return;
        };
        let is_help = |doc: &DocId| {
            self.index_of(*doc)
                .is_some_and(|i| self.docs[i].help.is_some())
        };
        let start = shown
            .tabs()
            .iter()
            .position(|&d| Some(d) == shown.active())
            .map_or(0, |a| a + 1);
        let at = start
            + shown.tabs()[start..]
                .iter()
                .take_while(|d| is_help(d))
                .count();
        let mut doc = Document::from_help(tab);
        doc.set_area(area);
        self.areas.insert(area, doc.id, at);
        self.docs.push(doc);
    }
}
