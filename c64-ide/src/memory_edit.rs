//! Keyboard input of the memory view: a byte is typed as two hexadecimal
//! digits, and written once the second one is typed.

use egui::{Event, Key};

/// What a key does in the memory view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKey {
    Digit(u8),
    /// Moves the selection by this number of bytes.
    Move(i32),
    /// Writes the byte with the only digit typed.
    Confirm,
    /// Forgets the digit typed.
    Erase,
}

/// Keys of a frame that matter to the memory view, in order.
pub fn edit_keys(events: &[Event], bytes_per_row: i32) -> Vec<EditKey> {
    let mut keys = Vec::new();
    for event in events {
        match event {
            Event::Text(text) => keys.extend(
                text.chars()
                    .filter_map(|c| c.to_digit(16))
                    .map(|d| EditKey::Digit(d as u8)),
            ),
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if modifiers.is_none() => keys.extend(match key {
                Key::ArrowLeft => Some(EditKey::Move(-1)),
                Key::ArrowRight => Some(EditKey::Move(1)),
                Key::ArrowUp => Some(EditKey::Move(-bytes_per_row)),
                Key::ArrowDown => Some(EditKey::Move(bytes_per_row)),
                Key::Enter => Some(EditKey::Confirm),
                Key::Backspace => Some(EditKey::Erase),
                _ => None,
            }),
            _ => {}
        }
    }
    keys
}

/// First digit of a byte being typed, and the address of the byte.
#[derive(Default)]
pub struct MemoryEdit {
    pending: Option<(u16, u8)>,
}

impl MemoryEdit {
    /// Digit waiting for the second one at `addr`.
    pub fn pending_at(&self, addr: u16) -> Option<u8> {
        self.pending.filter(|p| p.0 == addr).map(|p| p.1)
    }

    pub fn cancel(&mut self) {
        self.pending = None;
    }

    /// Types a digit at `addr`; returns the byte to write once complete.
    pub fn digit(&mut self, addr: u16, digit: u8) -> Option<u8> {
        match self.pending_at(addr) {
            Some(high) => {
                self.pending = None;
                Some(high << 4 | digit)
            }
            None => {
                self.pending = Some((addr, digit));
                None
            }
        }
    }

    /// Byte to write when a single digit is confirmed.
    pub fn confirm(&mut self, addr: u16) -> Option<u8> {
        let value = self.pending_at(addr);
        self.pending = None;
        value
    }
}

/// Address `delta` bytes further; `addr` itself past the ends of memory.
pub fn moved(addr: u16, delta: i32) -> u16 {
    u16::try_from(i32::from(addr) + delta).unwrap_or(addr)
}

/// First row to show so that `row` is visible, if it is not among the
/// `visible` ones.
pub fn scroll_target(row: usize, visible: &std::ops::Range<usize>) -> Option<usize> {
    if visible.contains(&row) {
        None
    } else if row < visible.start {
        // One row above it: the edge of the scroll area is faded.
        Some(row.saturating_sub(1))
    } else {
        Some((row + 3).saturating_sub(visible.len()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Modifiers;

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn keys_of_the_memory_view() {
        let events = [
            Event::Text("a".into()),
            Event::Text("g".into()),
            Event::Text("7".into()),
            key(Key::ArrowDown, Modifiers::NONE),
            key(Key::ArrowLeft, Modifiers::CTRL),
            key(Key::Enter, Modifiers::NONE),
        ];
        assert_eq!(
            edit_keys(&events, 16),
            [
                EditKey::Digit(10),
                EditKey::Digit(7),
                EditKey::Move(16),
                EditKey::Confirm
            ]
        );
    }

    #[test]
    fn a_byte_is_two_digits() {
        let mut edit = MemoryEdit::default();
        assert_eq!(edit.digit(0x0400, 0xa), None);
        assert_eq!(edit.pending_at(0x0400), Some(0xa));
        assert_eq!(edit.digit(0x0400, 0x5), Some(0xa5));
        assert_eq!(edit.pending_at(0x0400), None);
        // Another byte selected in between: its first digit starts again.
        edit.digit(0x0400, 1);
        assert_eq!(edit.digit(0x0401, 2), None);
        assert_eq!(edit.confirm(0x0401), Some(2));
        assert_eq!(edit.confirm(0x0401), None);
    }

    #[test]
    fn selection_stays_in_memory_and_visible() {
        assert_eq!(moved(0x0005, -16), 0x0005);
        assert_eq!(moved(0xffff, 1), 0xffff);
        assert_eq!(moved(0x0400, 16), 0x0410);
        assert_eq!(scroll_target(12, &(10..20)), None);
        assert_eq!(scroll_target(9, &(10..20)), Some(8));
        assert_eq!(scroll_target(20, &(10..20)), Some(13));
    }
}
