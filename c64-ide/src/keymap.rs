//! PC keyboard → C64 keyboard.
//!
//! Two paths, so that typed characters give the same characters on the C64
//! whatever the PC layout (BEPO, AZERTY, QWERTY):
//!
//! - **held keys**: letters, digits, space and special keys are pressed and
//!   released at the same time as on the PC (games, auto-repeat). They are
//!   identified by the *logical* key (the letter of the layout), and tracked
//!   by the *physical* key for the release;
//! - **characters**: punctuation (`"`, `:`, `(`…) arrives as text and becomes
//!   a short tap with the SHIFT the C64 needs, even if the PC wanted another
//!   one (`:` is without SHIFT on the C64, `"` with it).
//!
//! Mapping of the special keys:
//!
//! | PC | C64 |
//! |---|---|
//! | Enter | RETURN |
//! | Backspace, Delete | INST/DEL |
//! | Insert | INST (SHIFT + INST/DEL) |
//! | Arrows | cursors (left and up = SHIFT + cursor) |
//! | F1 to F8 | F1 to F8 (F2, F4, F6, F8 = SHIFT + F1, F3, F5, F7) |
//! | Escape | RUN/STOP |
//! | Home | CLR/HOME |
//! | Tab | CTRL |
//! | Ctrl | C= |
//! | Shift | SHIFT |
//! | Page Up | RESTORE |
//!
//! On a C128 (decision 0015), also: Alt = ALT, End = HELP, F9 = ESC, Page
//! Down = NO SCROLL. On a C16 or Plus/4 (decision 0015): End = HELP, F9 =
//! ESC. Its keypad and LINE FEED are on the virtual keyboard
//! only: egui does not tell the PC keypad from the main digits.
//!
//! **Positional mode** (`[keyboard] mode = "positional"`, decision 0015):
//! every PC key gives the C64 key at the same place on a US keyboard, held
//! and released with the PC key, and the PC SHIFT is the C64 SHIFT (games,
//! keyboard layouts of their own). No text is typed. Keys that differ from
//! their label: [`POSITIONAL_DIFFERENCES`]; the other keys keep the table
//! above.
//!
//! **Keys chosen by the user** (`[keyboard.keys]`, Settings ▸ Emulator ▸
//! Keyboard): a PC key, by its place, gives one C64 key, in both modes,
//! before every other rule.
//!
//! With a joystick plugged in (port 1 or 2, chosen above the screen or in
//! the 🕹 Joystick panel), its five keys (the arrows and right Ctrl by
//! default, configurable in the Settings) give the directions and fire; they
//! lose their usual role, except while the machine waits for a line in its screen editor
//! ([`KeyCapture::set_editing`]): the arrows then move its cursor. The joystick state is read by
//! [`KeyCapture::joystick_bits`] and mixed with the other sources in
//! [`crate::joystick::Mixer`].

use std::collections::BTreeMap;

use c64_core::Machine;
use c64_core::keyboard::{C64Key, Tap};
use egui::{Event, Key, Modifiers};

/// What to send to the emulator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyCommand {
    /// Held keys; `shift` forces the SHIFT state.
    Held {
        keys: Vec<C64Key>,
        shift: Option<bool>,
    },
    Taps(Vec<Tap>),
    Restore(bool),
}

/// How the PC keys reach the C64 keys (Settings ▸ Emulator ▸ Keyboard).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyboardSettings {
    /// Every PC key gives the C64 key at the same place.
    pub positional: bool,
    /// PC key (by its place) → C64 key, before every other rule.
    pub keys: BTreeMap<Key, C64Key>,
}

/// PC keys of a US keyboard whose C64 key at the same place has another
/// legend (positional mode).
pub const POSITIONAL_DIFFERENCES: [(Key, C64Key); 12] = [
    (Key::Backtick, C64Key::LeftArrow),
    (Key::Minus, C64Key::Plus),
    (Key::Equals, C64Key::Minus),
    (Key::Insert, C64Key::Pound),
    (Key::Delete, C64Key::Equals),
    (Key::OpenBracket, C64Key::At),
    (Key::CloseBracket, C64Key::Asterisk),
    (Key::Backslash, C64Key::UpArrow),
    (Key::Semicolon, C64Key::Colon),
    (Key::Quote, C64Key::Semicolon),
    (Key::Tab, C64Key::Ctrl),
    (Key::Escape, C64Key::RunStop),
];

/// C64 key at the place of a PC key on a US keyboard (positional mode);
/// the other keys of [`special`] are not listed.
fn positional(key: Key) -> Option<C64Key> {
    use C64Key as C;
    if let Some(&(_, k)) = POSITIONAL_DIFFERENCES.iter().find(|(pc, _)| *pc == key) {
        return Some(k);
    }
    Some(match key {
        Key::Backspace => C::InstDel,
        Key::Comma => C::Comma,
        Key::Period => C::Period,
        Key::Slash => C::Slash,
        _ => return held_char(key).map(|(k, _)| k),
    })
}

/// Text shown for a C64 key in the interface (the legend of its key cap).
pub fn c64_key_label(key: C64Key) -> String {
    use C64Key as C;
    let text = match key {
        C::InstDel => "INST/DEL",
        C::Return => "RETURN",
        C::CursorRight => "CRSR ← →",
        C::CursorDown => "CRSR ↑ ↓",
        C::LeftShift => "SHIFT (L)",
        C::RightShift => "SHIFT (R)",
        C::Plus => "+",
        C::Minus => "-",
        C::Period => ".",
        C::Colon => ":",
        C::At => "@",
        C::Comma => ",",
        C::Pound => "£",
        C::Asterisk => "*",
        C::Semicolon => ";",
        C::ClrHome => "CLR/HOME",
        C::Equals => "=",
        C::UpArrow => "↑",
        C::Slash => "/",
        C::LeftArrow => "←",
        C::Ctrl => "CTRL",
        C::Space => "SPACE",
        C::Commodore => "C=",
        C::RunStop => "RUN/STOP",
        C::Help => "HELP",
        C::Tab => "TAB",
        C::Escape => "ESC",
        C::LineFeed => "LINE FEED",
        C::Alt => "ALT",
        C::NoScroll => "NO SCROLL",
        C::KeypadPlus => "+ (keypad)",
        C::KeypadMinus => "- (keypad)",
        C::KeypadEnter => "ENTER (keypad)",
        C::KeypadPeriod => ". (keypad)",
        C::Up => "↑ (C128)",
        C::Down => "↓ (C128)",
        C::Left => "← (C128)",
        C::Right => "→ (C128)",
        _ => {
            let name = key.name();
            let name = name.strip_prefix("Num").unwrap_or(&name);
            return match name.strip_prefix("Keypad") {
                Some(digit) => format!("{digit} (keypad)"),
                None => name.to_string(),
            };
        }
    };
    text.to_string()
}

/// Special key and forced SHIFT, with the keys of `machine` (HELP and ESC on
/// a C128, C16 or Plus/4; NO SCROLL on a C128).
fn special(key: Key, machine: Machine) -> Option<(C64Key, Option<bool>)> {
    use C64Key as C;
    let c128 = machine == Machine::C128;
    let help_esc = c128 || machine.has_ted();
    Some(match key {
        Key::End if help_esc => (C::Help, None),
        Key::F9 if help_esc => (C::Escape, None),
        Key::PageDown if c128 => (C::NoScroll, None),
        Key::Enter => (C::Return, None),
        Key::Backspace | Key::Delete => (C::InstDel, Some(false)),
        Key::Insert => (C::InstDel, Some(true)),
        Key::ArrowRight => (C::CursorRight, Some(false)),
        Key::ArrowLeft => (C::CursorRight, Some(true)),
        Key::ArrowDown => (C::CursorDown, Some(false)),
        Key::ArrowUp => (C::CursorDown, Some(true)),
        Key::F1 => (C::F1, Some(false)),
        Key::F2 => (C::F1, Some(true)),
        Key::F3 => (C::F3, Some(false)),
        Key::F4 => (C::F3, Some(true)),
        Key::F5 => (C::F5, Some(false)),
        Key::F6 => (C::F5, Some(true)),
        Key::F7 => (C::F7, Some(false)),
        Key::F8 => (C::F7, Some(true)),
        Key::Escape => (C::RunStop, None),
        Key::Home => (C::ClrHome, None),
        Key::Tab => (C::Ctrl, None),
        _ => return None,
    })
}

/// Held letter, digit or space; digits without SHIFT (on BEPO and AZERTY,
/// the PC needs SHIFT for digits).
fn held_char(key: Key) -> Option<(C64Key, Option<bool>)> {
    let name = key.name();
    let c = name.chars().next()?;
    if key == Key::Space {
        return Some((C64Key::Space, None));
    }
    if name.len() == 1 && c.is_ascii_alphabetic() {
        return C64Key::for_char(c).map(|(k, _)| (k, None));
    }
    if name.len() == 1 && c.is_ascii_digit() {
        return C64Key::for_char(c).map(|(k, _)| (k, Some(false)));
    }
    None
}

/// Is the text that follows the press (before the next key event) another
/// character than the key's? On QWERTY, Shift + 9 gives "(" but egui reports
/// the 9 key: the text is then what counts. Without text (Ctrl + letter),
/// the key is kept.
fn text_contradicts(key: Key, rest: &[Event]) -> bool {
    let expected = if key == Key::Space {
        ' '
    } else {
        key.name()
            .chars()
            .next()
            .unwrap_or(' ')
            .to_ascii_lowercase()
    };
    for e in rest {
        match e {
            Event::Text(t) => return !t.to_lowercase().contains(expected),
            Event::Key { .. } => return false,
            _ => {}
        }
    }
    false
}

/// Typed characters handled by the held keys (no double typing).
fn handled_as_held(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == ' '
}

#[derive(Default)]
pub struct KeyCapture {
    /// Physical key (or logical key if missing) → C64 key and forced SHIFT,
    /// in press order.
    held: BTreeMap<Key, (u64, C64Key, Option<bool>)>,
    order: u64,
    modifiers: Modifiers,
    restore: bool,
    last_sent: Option<(Vec<C64Key>, Option<bool>)>,
    /// Keys of the keyboard-emulated joystick (up, down, left, right, fire, second
    /// button if it has one); `None`: no joystick, the keys keep their role.
    joystick_keys: Option<Vec<Key>>,
    /// Held joystick keys: physical key → bit.
    joystick_held: BTreeMap<Key, u8>,
    /// The machine waits in its screen editor: the joystick keys keep their role.
    editing: bool,
    /// The text that follows a joystick key must not be typed.
    skip_text: bool,
    /// The machine: the extra keys of a C128, C16 or Plus/4 are mapped.
    machine: Machine,
    /// Positional mode and the keys chosen by the user.
    layout: KeyboardSettings,
}

impl KeyCapture {
    /// Handles the events of a frame; returns the commands to send, in event
    /// order (the typing order is kept).
    pub fn update(&mut self, events: &[Event], modifiers: Modifiers) -> Vec<KeyCommand> {
        let mut out = Vec::new();
        for (i, event) in events.iter().enumerate() {
            match event {
                Event::Key {
                    key,
                    physical_key,
                    pressed,
                    repeat,
                    modifiers: m,
                } => {
                    self.modifiers = *m;
                    self.skip_text = false;
                    let id = physical_key.unwrap_or(*key);
                    // A key held since before the joystick had it stays a C64 key until released.
                    if *pressed
                        && !self.held.contains_key(&id)
                        && let Some(bit) = self.joystick_bit(*key)
                    {
                        self.joystick_held.insert(id, bit);
                        self.skip_text = true;
                        continue;
                    }
                    if !*pressed && self.joystick_held.remove(&id).is_some() {
                        self.push_state(&mut out);
                        continue;
                    }
                    if *key == Key::PageUp {
                        if self.restore != *pressed {
                            self.restore = *pressed;
                            out.push(KeyCommand::Restore(*pressed));
                        }
                        continue;
                    }
                    if !*pressed {
                        self.held.remove(&id);
                    } else if *repeat {
                    } else if let Some(&k) = self.layout.keys.get(&id) {
                        self.order += 1;
                        self.held.insert(id, (self.order, k, None));
                        self.skip_text = true;
                    } else if self.layout.positional {
                        let place = positional(id)
                            .map(|k| (k, None))
                            .or_else(|| special(*key, self.machine));
                        if let Some((k, shift)) = place {
                            self.order += 1;
                            self.held.insert(id, (self.order, k, shift));
                        }
                    } else {
                        let as_char = held_char(*key);
                        if let Some((k, shift)) = special(*key, self.machine).or(as_char)
                            && !(as_char.is_some() && text_contradicts(*key, &events[i + 1..]))
                        {
                            self.order += 1;
                            self.held.insert(id, (self.order, k, shift));
                        }
                    }
                    self.push_state(&mut out);
                }
                Event::Text(_) if self.skip_text => self.skip_text = false,
                Event::Text(_) if self.layout.positional => {}
                Event::Text(text) => {
                    let taps: Vec<Tap> = text
                        .chars()
                        .filter(|&c| !handled_as_held(c))
                        .filter_map(C64Key::for_char)
                        .map(|(k, shift)| Tap::new(k, shift))
                        .collect();
                    if !taps.is_empty() {
                        out.push(KeyCommand::Taps(taps));
                    }
                }
                _ => {}
            }
        }
        // Modifiers changed without a key (Shift alone).
        self.modifiers = modifiers;
        self.push_state(&mut out);
        out
    }

    /// Sends the state of the held keys if it changed.
    fn push_state(&mut self, out: &mut Vec<KeyCommand>) {
        let mut entries: Vec<_> = self.held.values().copied().collect();
        entries.sort_unstable_by_key(|e| e.0);
        let mut keys: Vec<C64Key> = entries.iter().map(|e| e.1).collect();
        // A modifier held as a joystick key does not count.
        let joy = |a, b| self.joystick_held.keys().any(|k| *k == a || *k == b);
        if self.modifiers.shift && !joy(Key::ShiftLeft, Key::ShiftRight) {
            keys.push(C64Key::LeftShift);
        }
        // Ctrl gives C=.
        if self.modifiers.ctrl && !joy(Key::ControlLeft, Key::ControlRight) {
            keys.push(C64Key::Commodore);
        }
        // Alt gives the ALT key of a C128.
        if self.machine == Machine::C128 && self.modifiers.alt {
            keys.push(C64Key::Alt);
        }
        // The last pressed key that forces SHIFT wins.
        let shift = entries.iter().rev().find_map(|e| e.2);
        let state = (keys, shift);
        if self.last_sent.as_ref() != Some(&state) {
            out.push(KeyCommand::Held {
                keys: state.0.clone(),
                shift: state.1,
            });
            self.last_sent = Some(state);
        }
    }

    /// Joystick bit of a key, if the joystick is plugged in and not left aside for typing.
    fn joystick_bit(&self, key: Key) -> Option<u8> {
        if self.editing {
            return None;
        }
        let keys = self.joystick_keys.as_ref()?;
        let i = keys.iter().position(|&k| k == key)?;
        Some(crate::joystick::ACTIONS[i].0)
    }

    /// Plugs in the keyboard-emulated joystick with its keys (up, down, left,
    /// right, fire, second button), or unplugs it (`None`); held directions are released.
    pub fn set_joystick_keys(&mut self, keys: Option<&[Key]>) {
        if keys != self.joystick_keys.as_deref() {
            self.joystick_keys = keys.map(<[Key]>::to_vec);
            self.joystick_held.clear();
        }
    }

    /// Whether the machine waits for a line in its screen editor: the joystick keys then type.
    /// Those held at that moment are released.
    pub fn set_editing(&mut self, editing: bool) {
        if editing && !self.editing {
            self.joystick_held.clear();
        }
        self.editing = editing;
    }

    /// The machine whose extra keys are mapped.
    pub fn set_machine(&mut self, machine: Machine) {
        self.machine = machine;
    }

    /// Positional mode and keys chosen by the user; held keys are released.
    pub fn set_layout(&mut self, layout: KeyboardSettings) {
        if layout != self.layout {
            self.layout = layout;
            self.held.clear();
        }
    }

    /// Keyboard-emulated joystick: bits in the order of
    /// [`crate::joystick::ACTIONS`].
    pub fn joystick_bits(&self) -> u8 {
        self.joystick_held.values().fold(0, |a, b| a | b)
    }

    /// The C64 no longer has the keyboard: release everything.
    pub fn release_all(&mut self) -> Vec<KeyCommand> {
        let was_restore = self.restore;
        let had_keys = self.last_sent.as_ref().is_some_and(|(k, _)| !k.is_empty());
        *self = Self {
            joystick_keys: self.joystick_keys.take(),
            machine: self.machine,
            editing: self.editing,
            layout: std::mem::take(&mut self.layout),
            ..Self::default()
        };
        let mut out = Vec::new();
        if had_keys {
            out.push(KeyCommand::Held {
                keys: Vec::new(),
                shift: None,
            });
        }
        if was_restore {
            out.push(KeyCommand::Restore(false));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positional_mode_follows_the_place_of_the_keys() {
        let mut kc = KeyCapture::default();
        kc.set_layout(KeyboardSettings {
            positional: true,
            ..Default::default()
        });
        // BEPO: the physical key "E" gives P, the physical "-" gives "=";
        // shifted "2" types nothing: SHIFT and the key 2 are held.
        let cmds = kc.update(
            &[
                key(Key::P, Key::E, true),
                Event::Text("p".into()),
                key(Key::Equals, Key::Minus, true),
                key_mods(Key::Num2, Key::Num2, true, shift()),
                Event::Text("\"".into()),
            ],
            shift(),
        );
        assert_eq!(
            cmds.last(),
            Some(&KeyCommand::Held {
                keys: vec![C64Key::E, C64Key::Plus, C64Key::Num2, C64Key::LeftShift],
                shift: None
            })
        );
        assert!(!cmds.iter().any(|c| matches!(c, KeyCommand::Taps(_))));
        // Special keys keep their role.
        let cmds = kc.update(&[key(Key::Escape, Key::Escape, true)], Modifiers::NONE);
        assert!(
            matches!(&cmds[..], [KeyCommand::Held { keys, .. }] if keys.contains(&C64Key::RunStop))
        );
    }

    #[test]
    fn keys_chosen_by_the_user_come_first() {
        let mut kc = KeyCapture::default();
        kc.set_layout(KeyboardSettings {
            positional: false,
            keys: [(Key::Q, C64Key::RunStop), (Key::F9, C64Key::Pound)].into(),
        });
        // AZERTY: the physical Q gives A, typed as "a": RUN/STOP only.
        let cmds = kc.update(
            &[key(Key::A, Key::Q, true), Event::Text("a".into())],
            Modifiers::NONE,
        );
        assert_eq!(
            cmds,
            vec![KeyCommand::Held {
                keys: vec![C64Key::RunStop],
                shift: None
            }]
        );
        // The other keys are unchanged.
        let cmds = kc.update(
            &[key(Key::A, Key::Q, false), key(Key::Z, Key::W, true)],
            Modifiers::NONE,
        );
        assert_eq!(
            cmds.last(),
            Some(&KeyCommand::Held {
                keys: vec![C64Key::Z],
                shift: None
            })
        );
    }

    #[test]
    fn every_c64_key_has_a_label() {
        let labels: std::collections::BTreeSet<_> = C64Key::all().map(c64_key_label).collect();
        assert_eq!(labels.len(), C64Key::all().count());
        assert_eq!(c64_key_label(C64Key::Num3), "3");
        assert_eq!(c64_key_label(C64Key::Keypad7), "7 (keypad)");
    }

    #[test]
    fn extra_keys_follow_the_machine() {
        let held = |machine: Machine, k: Key, mods: Modifiers| {
            let mut kc = KeyCapture::default();
            kc.set_machine(machine);
            kc.update(&[key_mods(k, k, true, mods)], mods)
        };
        let alt = Modifiers {
            alt: true,
            ..Modifiers::NONE
        };
        let none = Modifiers::NONE;
        let expect = |keys: Vec<C64Key>| vec![KeyCommand::Held { keys, shift: None }];
        for m in [Machine::C128, Machine::Plus4, Machine::C16] {
            assert_eq!(held(m, Key::End, none), expect(vec![C64Key::Help]), "{m:?}");
            assert_eq!(
                held(m, Key::F9, none),
                expect(vec![C64Key::Escape]),
                "{m:?}"
            );
        }
        assert_eq!(
            held(Machine::C128, Key::PageDown, none),
            expect(vec![C64Key::NoScroll])
        );
        assert_eq!(
            held(Machine::C128, Key::Space, alt),
            expect(vec![C64Key::Space, C64Key::Alt])
        );
        assert_eq!(held(Machine::Plus4, Key::PageDown, none), expect(vec![]));
        assert_eq!(
            held(Machine::Plus4, Key::Space, alt),
            expect(vec![C64Key::Space])
        );
        assert_eq!(held(Machine::C64, Key::End, none), expect(vec![]));
        assert_eq!(held(Machine::C64, Key::F9, none), expect(vec![]));
        assert_eq!(
            held(Machine::C64, Key::Space, alt),
            expect(vec![C64Key::Space])
        );
    }

    fn key(key: Key, physical: Key, pressed: bool) -> Event {
        key_mods(key, physical, pressed, Modifiers::NONE)
    }

    fn key_mods(key: Key, physical: Key, pressed: bool, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: Some(physical),
            pressed,
            repeat: false,
            modifiers,
        }
    }

    fn shift() -> Modifiers {
        Modifiers {
            shift: true,
            ..Modifiers::NONE
        }
    }

    #[test]
    fn letters_are_held_and_released_by_physical_key() {
        let mut kc = KeyCapture::default();
        // BEPO: the QWERTY physical key "E" gives P.
        let cmds = kc.update(
            &[key(Key::P, Key::E, true), Event::Text("p".into())],
            Modifiers::NONE,
        );
        assert_eq!(
            cmds,
            vec![KeyCommand::Held {
                keys: vec![C64Key::P],
                shift: None
            }]
        );
        let cmds = kc.update(&[key(Key::P, Key::E, false)], Modifiers::NONE);
        assert_eq!(
            cmds,
            vec![KeyCommand::Held {
                keys: vec![],
                shift: None
            }]
        );
    }

    #[test]
    fn commands_follow_event_order() {
        let mut kc = KeyCapture::default();
        // "t" typed and released, then space pressed, in the same frame.
        let cmds = kc.update(
            &[
                key(Key::T, Key::T, true),
                Event::Text("t".into()),
                key(Key::T, Key::T, false),
                key(Key::Space, Key::Space, true),
                Event::Text(" ".into()),
            ],
            Modifiers::NONE,
        );
        assert_eq!(
            cmds,
            vec![
                KeyCommand::Held {
                    keys: vec![C64Key::T],
                    shift: None
                },
                KeyCommand::Held {
                    keys: vec![],
                    shift: None
                },
                KeyCommand::Held {
                    keys: vec![C64Key::Space],
                    shift: None
                },
            ]
        );
    }

    #[test]
    fn bepo_digit_with_shift_gives_plain_digit() {
        let mut kc = KeyCapture::default();
        // BEPO: Shift + physical key "1" gives 1.
        let cmds = kc.update(
            &[
                key_mods(Key::Num1, Key::Num1, true, shift()),
                Event::Text("1".into()),
            ],
            shift(),
        );
        assert_eq!(
            cmds,
            vec![KeyCommand::Held {
                keys: vec![C64Key::Num1, C64Key::LeftShift],
                shift: Some(false)
            }]
        );
        // Released after Shift: the logical key changed ("\""), the physical one did not.
        let cmds = kc.update(&[key(Key::Quote, Key::Num1, false)], Modifiers::NONE);
        assert_eq!(
            cmds,
            vec![KeyCommand::Held {
                keys: vec![],
                shift: None
            }]
        );
    }

    #[test]
    fn punctuation_becomes_taps_with_c64_shift() {
        let mut kc = KeyCapture::default();
        let cmds = kc.update(&[Event::Text("\":(".into())], shift());
        assert_eq!(
            cmds,
            vec![
                KeyCommand::Taps(vec![
                    Tap::new(C64Key::Num2, true),
                    Tap::new(C64Key::Colon, false),
                    Tap::new(C64Key::Num8, true),
                ]),
                KeyCommand::Held {
                    keys: vec![C64Key::LeftShift],
                    shift: None
                },
            ]
        );
    }

    #[test]
    fn special_keys_restore_and_release_all() {
        let mut kc = KeyCapture::default();
        let cmds = kc.update(
            &[
                key(Key::ArrowLeft, Key::ArrowLeft, true),
                key(Key::PageUp, Key::PageUp, true),
            ],
            Modifiers::NONE,
        );
        assert_eq!(
            cmds,
            vec![
                KeyCommand::Held {
                    keys: vec![C64Key::CursorRight],
                    shift: Some(true)
                },
                KeyCommand::Restore(true),
            ]
        );
        assert_eq!(
            kc.release_all(),
            vec![
                KeyCommand::Held {
                    keys: vec![],
                    shift: None
                },
                KeyCommand::Restore(false)
            ]
        );
        // Nothing changes: nothing to send.
        assert!(
            kc.update(&[], Modifiers::NONE)
                .iter()
                .all(|c| matches!(c, KeyCommand::Held { keys, .. } if keys.is_empty()))
        );
    }

    #[test]
    fn qwerty_shift_digit_punctuation_is_text_only() {
        let mut kc = KeyCapture::default();
        // QWERTY: Shift + 9 gives "(", but egui reports the Num9 key.
        let cmds = kc.update(
            &[
                key_mods(Key::Num9, Key::Num9, true, shift()),
                Event::Text("(".into()),
                key_mods(Key::Num9, Key::Num9, false, shift()),
            ],
            shift(),
        );
        assert_eq!(
            cmds,
            vec![
                KeyCommand::Held {
                    keys: vec![C64Key::LeftShift],
                    shift: None
                },
                KeyCommand::Taps(vec![Tap::new(C64Key::Num8, true)])
            ]
        );
    }

    #[test]
    fn joystick_keys_drive_the_joystick_when_plugged() {
        use crate::joystick::{DEFAULT_KEYS, FIRE, UP};
        let fire = DEFAULT_KEYS[4];
        let mods = match fire {
            Key::ControlRight => Modifiers::CTRL,
            _ => Modifiers::ALT,
        };
        let mut kc = KeyCapture::default();
        kc.set_joystick_keys(Some(&DEFAULT_KEYS));
        let cmds = kc.update(
            &[
                key(Key::ArrowUp, Key::ArrowUp, true),
                key_mods(fire, fire, true, mods),
            ],
            mods,
        );
        assert_eq!(kc.joystick_bits(), UP | FIRE);
        // Neither cursor nor C=: right Ctrl is fire.
        assert!(
            cmds.iter()
                .all(|c| matches!(c, KeyCommand::Held { keys, .. } if keys.is_empty()))
        );
        kc.update(&[key(Key::ArrowUp, Key::ArrowUp, false)], mods);
        assert_eq!(kc.joystick_bits(), FIRE);
        kc.release_all();
        assert_eq!(kc.joystick_bits(), 0);
        // Unplugged: the arrows are the cursor keys again.
        kc.set_joystick_keys(None);
        let cmds = kc.update(
            &[key(Key::ArrowDown, Key::ArrowDown, true)],
            Modifiers::NONE,
        );
        assert!(matches!(&cmds[0], KeyCommand::Held { keys, .. } if keys == &[C64Key::CursorDown]));
    }

    #[test]
    fn joystick_keys_move_the_cursor_in_the_screen_editor() {
        use crate::joystick::{DEFAULT_KEYS, UP};
        let up = |pressed| [key(Key::ArrowUp, Key::ArrowUp, pressed)];
        let cursor = |cmds: &[KeyCommand]| {
            matches!(cmds, [KeyCommand::Held { keys, shift: Some(true) }]
                if keys == &[C64Key::CursorDown])
        };
        let mut kc = KeyCapture::default();
        kc.set_joystick_keys(Some(&DEFAULT_KEYS));
        kc.set_editing(true);
        assert!(cursor(&kc.update(&up(true), Modifiers::NONE)));
        assert_eq!(kc.joystick_bits(), 0);
        // A program starts while the key is held, and the PC repeats it: still the cursor.
        kc.set_editing(false);
        assert!(kc.update(&up(true), Modifiers::NONE).is_empty());
        assert_eq!(kc.joystick_bits(), 0);
        let cmds = kc.update(&up(false), Modifiers::NONE);
        assert!(matches!(&cmds[..], [KeyCommand::Held { keys, .. }] if keys.is_empty()));
        // The next press is for the joystick, released when the program ends.
        kc.update(&up(true), Modifiers::NONE);
        assert_eq!(kc.joystick_bits(), UP);
        kc.set_editing(true);
        assert_eq!(kc.joystick_bits(), 0);
    }

    #[test]
    fn custom_joystick_keys_are_not_typed() {
        use crate::joystick::{FIRE, LEFT};
        let mut kc = KeyCapture::default();
        // BEPO, QWERTY physical "A" gives A; fire on the comma.
        kc.set_joystick_keys(Some(&[Key::W, Key::S, Key::A, Key::D, Key::Comma]));
        let cmds = kc.update(
            &[
                key(Key::A, Key::A, true),
                Event::Text("a".into()),
                key(Key::Comma, Key::M, true),
                Event::Text(",".into()),
            ],
            Modifiers::NONE,
        );
        assert_eq!(kc.joystick_bits(), LEFT | FIRE);
        assert!(cmds.iter().all(|c| !matches!(c, KeyCommand::Taps(_))));
        assert!(
            cmds.iter()
                .all(|c| matches!(c, KeyCommand::Held { keys, .. } if keys.is_empty()))
        );
        // Released by the physical key.
        kc.update(&[key(Key::Semicolon, Key::M, false)], Modifiers::NONE);
        assert_eq!(kc.joystick_bits(), LEFT);
    }
}
