//! Order of what is typed in the editor during one frame.
//!
//! The IDE handles Tab, Enter and Backspace itself (see [`crate::indent`]),
//! the `TextEdit` everything else: letters, paste, cursor keys. Several of
//! them can arrive in the same frame. [`sort`] applies the keys of the IDE up
//! to the first event of the `TextEdit`; a key of the IDE typed after it waits,
//! with all that follows, until the `TextEdit` has done its part: the next frame.

use crate::indent;
use egui::{Event, Key};

/// What becomes of the events of a frame.
pub struct Sorted {
    /// For the `TextEdit`, in this frame.
    pub now: Vec<Event>,
    /// To put before the events of the next frame.
    pub later: Vec<Event>,
    /// New selection `(start, end)` in characters, if the text or the cursor changed.
    pub selection: Option<(usize, usize)>,
}

/// Applies to `text` the keys of the IDE that come first and sorts the other events.
/// `sel` is the selection in characters, `width` that of a tab.
pub fn sort(
    events: Vec<Event>,
    text: &mut String,
    mut sel: (usize, usize),
    width: usize,
) -> Sorted {
    let mut now = Vec::with_capacity(events.len());
    let mut later = Vec::new();
    let mut changed = false;
    // Left to the TextEdit so far: something, and how many plain Backspaces
    // if there was nothing else.
    let mut pending = false;
    let mut backspaces = Some(0);
    for event in events {
        if !is_typed(&event) {
            now.push(event);
            continue;
        }
        if !later.is_empty() {
            later.push(event);
            continue;
        }
        match own_key(&event) {
            // A held Backspace: no need to wait after each character.
            Some((Key::Backspace, false))
                if sel.0 == sel.1
                    && backspaces.is_some_and(|n| indent::plain_backspace(text, sel.0, n)) =>
            {
                backspaces = backspaces.map(|n| n + 1);
                pending = true;
                now.push(event);
                continue;
            }
            Some(_) if pending => {
                later.push(event);
                continue;
            }
            Some((Key::Tab, true)) => sel = indent::untab(text, sel, width),
            Some((Key::Tab, false)) => sel = indent::tab(text, sel, width),
            Some((Key::Enter, _)) => sel = indent::newline(text, sel),
            Some((Key::Backspace, false))
                if sel.0 == sel.1
                    && let Some(c) = indent::backspace(text, sel.0, width) =>
            {
                sel = (c, c);
            }
            _ => {
                if !matches!(event, Event::Key { pressed: false, .. }) {
                    pending = true;
                    backspaces = None;
                }
                now.push(event);
                continue;
            }
        }
        changed = true;
    }
    Sorted {
        now,
        later,
        selection: changed.then_some(sel),
    }
}

/// Event of the keyboard or of the clipboard, whose order matters.
fn is_typed(event: &Event) -> bool {
    matches!(
        event,
        Event::Key { .. }
            | Event::Text(_)
            | Event::Paste(_)
            | Event::Cut
            | Event::Copy
            | Event::Ime(_)
    )
}

/// Key pressed that the IDE may handle instead of the `TextEdit`, and whether
/// Shift is down.
fn own_key(event: &Event) -> Option<(Key, bool)> {
    match event {
        Event::Key {
            key: key @ (Key::Tab | Key::Enter | Key::Backspace),
            pressed: true,
            modifiers: m,
            ..
        } if !(m.command || m.ctrl || m.alt) => Some((*key, m.shift)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Modifiers;

    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn letter(c: &str) -> Event {
        Event::Text(c.into())
    }

    /// Sorts `events` typed at the end of `text`.
    fn typed(text: &str, events: &[Event]) -> (String, Sorted) {
        let mut text = text.to_owned();
        let end = text.chars().count();
        let sorted = sort(events.to_vec(), &mut text, (end, end), 4);
        (text, sorted)
    }

    #[test]
    fn a_key_typed_after_a_letter_waits_with_what_follows() {
        for k in [Key::Enter, Key::Backspace, Key::Tab] {
            let events = [letter("k"), key(k), letter("x"), key(Key::ArrowUp)];
            let (text, sorted) = typed("    ", &events);
            assert_eq!(text, "    ", "{k:?}");
            assert_eq!(sorted.now, events[..1], "{k:?}");
            assert_eq!(sorted.later, events[1..], "{k:?}");
            assert_eq!(sorted.selection, None, "{k:?}");
        }
    }

    #[test]
    fn keys_typed_first_are_applied_at_once() {
        let (text, sorted) = typed("    a", &[key(Key::Enter), key(Key::Tab), letter("k")]);
        assert_eq!(text, "    a\n        ");
        assert_eq!(sorted.now, [letter("k")]);
        assert!(sorted.later.is_empty());
        assert_eq!(sorted.selection, Some((14, 14)));
    }

    #[test]
    fn paste_and_cursor_keys_keep_their_place() {
        for first in [Event::Paste("x".into()), key(Key::ArrowLeft), Event::Cut] {
            let (text, sorted) = typed("ab", &[first.clone(), key(Key::Enter)]);
            assert_eq!(text, "ab");
            assert_eq!(sorted.now, [first]);
            assert_eq!(sorted.later, [key(Key::Enter)]);
        }
    }

    #[test]
    fn events_that_type_nothing_do_not_wait_nor_make_wait() {
        let mut release = key(Key::A);
        if let Event::Key { pressed, .. } = &mut release {
            *pressed = false;
        }
        let (text, sorted) = typed("a", &[release.clone(), key(Key::Enter)]);
        assert_eq!(text, "a\n");
        assert_eq!(sorted.now, [release]);
        let gone = Event::PointerGone;
        let (_, sorted) = typed("a", &[letter("k"), key(Key::Enter), gone.clone()]);
        assert_eq!(sorted.now, [letter("k"), gone]);
        assert_eq!(sorted.later, [key(Key::Enter)]);
    }

    #[test]
    fn repeated_backspaces_wait_only_at_the_indentation() {
        let events = vec![key(Key::Backspace); 4];
        let (text, sorted) = typed("    lda", &events);
        assert_eq!(text, "    lda");
        assert_eq!((sorted.now.len(), sorted.later.len()), (3, 1));
        let (text, sorted) = typed("    ", &events[..1]);
        assert_eq!(text, "");
        assert!(sorted.now.is_empty() && sorted.later.is_empty());
    }
}
