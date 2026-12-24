//! C64 keyboard: 8 × 8 key matrix read by CIA 1, and RESTORE.
//!
//! Port A of CIA 1 ($DC00) selects columns (bit at 0), port B ($DC01) reads
//! the rows: a pressed key connects its column to its row, and pulls the
//! row to 0 if the column is at 0. Scanning also works the other way round
//! (port B as output, port A as input).
//!
//! RESTORE is not in the matrix: it is wired to the NMI.
//!
//! Two ways to press keys, which go through the same queue of taps (each
//! held long enough for the KERNAL's 60 Hz scan; time is counted in cycles,
//! so typing is deterministic):
//! - [`Keyboard::set_held`]: mirror of the PC keyboard; a key stays pressed
//!   as long as it is held, SHIFT, C= and CTRL are modifiers. A key held
//!   beyond its minimum duration stays pressed while the next ones are
//!   tapped: several keys can be pressed together (games);
//! - [`Keyboard::type_taps`]: taps of a text, one after the other.
//!
//! Port levels follow the electrical connections: a row or a column pulled
//! to 0 pulls to 0 everything connected to it through pressed keys, step by
//! step. Three keys at the corners of a rectangle thus make the fourth one
//! appear (ghosting), as on the real machine.
//!
//! The joysticks are wired to the same lines: port 2 to port A (columns),
//! port 1 to port B (rows); a direction or the fire button pulls its pin
//! to 0.

use std::collections::VecDeque;

/// Press duration of a tap: about 40 ms (two PAL frames). The KERNAL scans
/// the keyboard every 1/60 s on both standards, so it suits NTSC too.
pub const TAP_HOLD_CYCLES: u32 = 2 * 19_656;
/// Released pause between two taps: one frame.
pub const TAP_GAP_CYCLES: u32 = 19_656;

/// Matrix keys. The `(column, row)` position is given by
/// [`C64Key::matrix`]: column = port A bit, row = port B bit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum C64Key {
    InstDel,
    Return,
    CursorRight,
    F7,
    F1,
    F3,
    F5,
    CursorDown,
    Num3,
    W,
    A,
    Num4,
    Z,
    S,
    E,
    LeftShift,
    Num5,
    R,
    D,
    Num6,
    C,
    F,
    T,
    X,
    Num7,
    Y,
    G,
    Num8,
    B,
    H,
    U,
    V,
    Num9,
    I,
    J,
    Num0,
    M,
    K,
    O,
    N,
    Plus,
    P,
    L,
    Minus,
    Period,
    Colon,
    At,
    Comma,
    Pound,
    Asterisk,
    Semicolon,
    ClrHome,
    RightShift,
    Equals,
    UpArrow,
    Slash,
    Num1,
    LeftArrow,
    Ctrl,
    Num2,
    Space,
    Commodore,
    Q,
    RunStop,
    // Extra keys of the C128, on the lines its $D02F drives (decision 0021).
    Help,
    Keypad8,
    Keypad5,
    Tab,
    Keypad2,
    Keypad4,
    Keypad7,
    Keypad1,
    Escape,
    KeypadPlus,
    KeypadMinus,
    LineFeed,
    KeypadEnter,
    Keypad6,
    Keypad9,
    Keypad3,
    Alt,
    Keypad0,
    KeypadPeriod,
    Up,
    Down,
    Left,
    Right,
    NoScroll,
}

/// Columns of the matrix: the 8 lines of CIA 1 port A, then the 3 of the
/// C128 ($D02F bits 0-2).
pub const MATRIX_COLUMNS: usize = 11;

/// Extra lines of the C128 keyboard, rows in the order of the port B bits.
const EXTENDED: [[C64Key; 8]; 3] = {
    use C64Key::*;
    [
        [
            Help, Keypad8, Keypad5, Tab, Keypad2, Keypad4, Keypad7, Keypad1,
        ],
        [
            Escape,
            KeypadPlus,
            KeypadMinus,
            LineFeed,
            KeypadEnter,
            Keypad6,
            Keypad9,
            Keypad3,
        ],
        [Alt, Keypad0, KeypadPeriod, Up, Down, Left, Right, NoScroll],
    ]
};

/// Matrix, column by column (port A, bits 0 to 7), rows in the order of the
/// port B bits.
const MATRIX: [[C64Key; 8]; 8] = {
    use C64Key::*;
    [
        [InstDel, Return, CursorRight, F7, F1, F3, F5, CursorDown],
        [Num3, W, A, Num4, Z, S, E, LeftShift],
        [Num5, R, D, Num6, C, F, T, X],
        [Num7, Y, G, Num8, B, H, U, V],
        [Num9, I, J, Num0, M, K, O, N],
        [Plus, P, L, Minus, Period, Colon, At, Comma],
        [
            Pound, Asterisk, Semicolon, ClrHome, RightShift, Equals, UpArrow, Slash,
        ],
        [Num1, LeftArrow, Ctrl, Num2, Space, Commodore, Q, RunStop],
    ]
};

impl C64Key {
    /// Every key: those of the C64 matrix, then the extra keys of the C128.
    pub fn all() -> impl Iterator<Item = C64Key> {
        MATRIX.iter().chain(&EXTENDED).flatten().copied()
    }

    /// Stable name of the key (its identifier: `RunStop`, `Num3`), used in
    /// configuration files.
    pub fn name(self) -> String {
        format!("{self:?}")
    }

    /// Key of a [`C64Key::name`].
    pub fn from_name(name: &str) -> Option<C64Key> {
        Self::all().find(|k| k.name() == name)
    }

    /// (column = port A bit, or 8-10 for the $D02F lines of the C128;
    /// row = port B bit).
    pub fn matrix(self) -> (u8, u8) {
        for (col, keys) in MATRIX.iter().chain(&EXTENDED).enumerate() {
            if let Some(row) = keys.iter().position(|&k| k == self) {
                return (col as u8, row as u8);
            }
        }
        unreachable!("all keys are in the matrix")
    }

    /// Key (and shift) that produces an ASCII character on the C64 in
    /// uppercase/graphics mode. Lowercase and uppercase letters give the same
    /// key, without SHIFT. `None` for a character without a key.
    pub fn for_char(c: char) -> Option<(C64Key, bool)> {
        use C64Key::*;
        let plain = |k| Some((k, false));
        let shifted = |k| Some((k, true));
        match c.to_ascii_uppercase() {
            'A' => plain(A),
            'B' => plain(B),
            'C' => plain(C),
            'D' => plain(D),
            'E' => plain(E),
            'F' => plain(F),
            'G' => plain(G),
            'H' => plain(H),
            'I' => plain(I),
            'J' => plain(J),
            'K' => plain(K),
            'L' => plain(L),
            'M' => plain(M),
            'N' => plain(N),
            'O' => plain(O),
            'P' => plain(P),
            'Q' => plain(Q),
            'R' => plain(R),
            'S' => plain(S),
            'T' => plain(T),
            'U' => plain(U),
            'V' => plain(V),
            'W' => plain(W),
            'X' => plain(X),
            'Y' => plain(Y),
            'Z' => plain(Z),
            '0' => plain(Num0),
            '1' => plain(Num1),
            '2' => plain(Num2),
            '3' => plain(Num3),
            '4' => plain(Num4),
            '5' => plain(Num5),
            '6' => plain(Num6),
            '7' => plain(Num7),
            '8' => plain(Num8),
            '9' => plain(Num9),
            ' ' => plain(Space),
            '\n' | '\r' => plain(Return),
            '+' => plain(Plus),
            '-' => plain(Minus),
            '.' => plain(Period),
            ':' => plain(Colon),
            '@' => plain(At),
            ',' => plain(Comma),
            '£' => plain(Pound),
            '*' => plain(Asterisk),
            ';' => plain(Semicolon),
            '=' => plain(Equals),
            '^' | '↑' => plain(UpArrow),
            '_' | '←' => plain(LeftArrow),
            '/' => plain(Slash),
            '!' => shifted(Num1),
            '"' => shifted(Num2),
            '#' => shifted(Num3),
            '$' => shifted(Num4),
            '%' => shifted(Num5),
            '&' => shifted(Num6),
            '\'' => shifted(Num7),
            '(' => shifted(Num8),
            ')' => shifted(Num9),
            '[' => shifted(Colon),
            ']' => shifted(Semicolon),
            '<' => shifted(Comma),
            '>' => shifted(Period),
            '?' => shifted(Slash),
            _ => None,
        }
    }
}

/// A tap: keys pressed together, SHIFT forced or not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tap {
    pub keys: Vec<C64Key>,
    pub shift: bool,
    /// Stay pressed as long as the key is held on the PC side.
    pub sticky: bool,
}

impl Tap {
    pub fn new(key: C64Key, shift: bool) -> Self {
        Self {
            keys: vec![key],
            shift,
            sticky: false,
        }
    }

    /// Taps for a text; characters without a key are ignored.
    pub fn for_text(text: &str) -> Vec<Tap> {
        text.chars()
            .filter_map(C64Key::for_char)
            .map(|(k, s)| Tap::new(k, s))
            .collect()
    }
}

#[derive(Debug, Default, Clone)]
pub struct Keyboard {
    /// Held modifiers (SHIFT, C=, CTRL), column by column.
    modifiers: [u8; MATRIX_COLUMNS],
    /// Other keys held on the PC side: each one was put in the queue and stays
    /// pressed as long as it is held.
    down: Vec<C64Key>,
    queue: VecDeque<Tap>,
    /// Current tap, remaining cycles, press phase (pause otherwise).
    current: Option<(Tap, u32, bool)>,
    /// Keys held beyond their minimum duration, still pressed during the next
    /// tap (released with the PC key).
    held: Vec<C64Key>,
    /// Joysticks on ports 1 and 2: bits 0-4 = up, down, left, right, fire
    /// (1 = active).
    joysticks: [u8; 2],
    restore: bool,
    /// The matrix changed since the last [`Keyboard::take_changed`].
    changed: bool,
    /// Potentiometers (POTX, POTY) of the devices on ports 1 and 2 (paddles,
    /// 1351 mouse); `None`: nothing there, the SID reads $FF.
    pots: [Option<[u8; 2]>; 2],
    /// Values the SID read at its last sampling (`None`: $FF).
    pot_sample: Option<[u8; 2]>,
    /// Cycles since the last sampling.
    pot_cycles: u16,
    /// Locking keys of the C128 outside the matrix (decision 0015): CAPS
    /// LOCK (read on processor port bit 6) and 40/80 DISPLAY (MMU MCR bit 7),
    /// `true` when locked down. Mechanical: kept when everything is released.
    pub caps_lock: bool,
    pub display_80: bool,
}

/// Cycles of one charge and discharge cycle of the SID potentiometer inputs.
pub const POT_PERIOD: u16 = 512;

fn set_key(m: &mut [u8; MATRIX_COLUMNS], key: C64Key, down: bool) {
    let (col, row) = key.matrix();
    if down {
        m[col as usize] |= 1 << row;
    } else {
        m[col as usize] &= !(1 << row);
    }
}

fn is_modifier(key: C64Key) -> bool {
    matches!(
        key,
        C64Key::LeftShift | C64Key::RightShift | C64Key::Commodore | C64Key::Ctrl
    )
}

impl Keyboard {
    /// Keys held on the PC side (replaces the previous state).
    ///
    /// SHIFT, C= and CTRL are held as is. Any other key that has just been
    /// pressed goes through the tap queue: it is held for at least
    /// [`TAP_HOLD_CYCLES`] and as long as it stays pressed, then released. A key
    /// held for a very short time is thus always seen by the KERNAL, and the
    /// typing order is kept. `shift` forces SHIFT for the keys that have just
    /// been pressed (otherwise, the one of the held modifiers).
    pub fn set_held(&mut self, keys: &[C64Key], shift: Option<bool>) {
        let mut m = [0u8; MATRIX_COLUMNS];
        for &k in keys.iter().filter(|&&k| is_modifier(k)) {
            set_key(&mut m, k, true);
        }
        let shift_held = keys.contains(&C64Key::LeftShift) || keys.contains(&C64Key::RightShift);
        for &k in keys.iter().filter(|&&k| !is_modifier(k)) {
            if !self.down.contains(&k) {
                self.queue.push_back(Tap {
                    keys: vec![k],
                    shift: shift.unwrap_or(shift_held),
                    sticky: true,
                });
            }
        }
        self.down = keys.iter().copied().filter(|&k| !is_modifier(k)).collect();
        let before = self.held.len();
        let down = &self.down;
        self.held.retain(|k| down.contains(k));
        if m != self.modifiers || self.held.len() != before {
            self.modifiers = m;
            self.changed = true;
        }
    }

    /// State of a joystick (`port` 1 or 2): bits 0-4 = up, down, left, right,
    /// fire.
    pub fn set_joystick(&mut self, port: usize, bits: u8) {
        let j = &mut self.joysticks[port.clamp(1, 2) - 1];
        if *j != bits & 0x1f {
            *j = bits & 0x1f;
            self.changed = true;
        }
    }

    /// Adds taps to the queue.
    pub fn type_taps(&mut self, taps: impl IntoIterator<Item = Tap>) {
        self.queue.extend(taps);
    }

    /// Taps pending or in progress.
    pub fn is_typing(&self) -> bool {
        self.current.is_some() || !self.queue.is_empty()
    }

    /// Releases everything (joysticks included) and empties the queue.
    pub fn release_all(&mut self) {
        *self = Self {
            changed: true,
            pots: self.pots,
            pot_sample: self.pot_sample,
            caps_lock: self.caps_lock,
            display_80: self.display_80,
            ..Self::default()
        };
    }

    /// Potentiometers of the device on a port (1 or 2): POTX, POTY.
    pub fn set_pots(&mut self, port: usize, pots: Option<[u8; 2]>) {
        self.pots[port.clamp(1, 2) - 1] = pots;
    }

    /// One cycle of the SID potentiometer inputs: every [`POT_PERIOD`] cycles
    /// they take the values of the port chosen by CIA 1 port A bits 6
    /// (port 1) and 7 (port 2), as the 4066 switch connects it. With both
    /// ports connected the lower resistance wins.
    pub fn tick_pots(&mut self, pa_out: u8) {
        self.pot_cycles += 1;
        if self.pot_cycles < POT_PERIOD {
            return;
        }
        self.pot_cycles = 0;
        let selected = [pa_out & 0x40 != 0, pa_out & 0x80 != 0];
        self.pot_sample = self
            .pots
            .iter()
            .zip(selected)
            .filter_map(|(p, on)| if on { *p } else { None })
            .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1])]);
    }

    /// Value read in POTX (0) or POTY (1).
    pub fn pot(&self, which: usize) -> u8 {
        self.pot_sample.map_or(0xff, |p| p[which & 1])
    }

    pub fn set_restore(&mut self, down: bool) {
        self.restore = down;
    }

    pub fn restore(&self) -> bool {
        self.restore
    }

    /// One cycle: advances the current tap.
    pub fn tick(&mut self) {
        // Key held beyond its minimum duration and a tap pending: the key stays
        // pressed on its own, the next one starts.
        if let Some((tap, 1, true)) = &self.current
            && tap.sticky
            && !self.queue.is_empty()
            && tap.keys.iter().all(|k| self.down.contains(k))
        {
            self.held.extend(tap.keys.iter().copied());
            self.current = None;
        }
        let Some((tap, remaining, pressed)) = &mut self.current else {
            if let Some(tap) = self.queue.pop_front() {
                self.current = Some((tap, TAP_HOLD_CYCLES, true));
                self.changed = true;
            }
            return;
        };
        if *remaining > 1 {
            *remaining -= 1;
            return;
        }
        if *pressed {
            // Minimum duration elapsed: keep the key as long as it is held.
            if tap.sticky && tap.keys.iter().any(|k| self.down.contains(k)) {
                return;
            }
            *pressed = false;
            *remaining = TAP_GAP_CYCLES;
        } else {
            self.current = None;
        }
        self.changed = true;
    }

    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// Effective matrix: held modifiers plus the current tap. During a tap
    /// (pause included), SHIFT is the tap's own.
    pub fn matrix(&self) -> [u8; 8] {
        let m = self.lines();
        std::array::from_fn(|i| m[i])
    }

    /// Keys held now (typed ones included), whatever the machine reads
    /// them through.
    pub fn held_keys(&self) -> Vec<C64Key> {
        let m = self.lines();
        let mut keys = Vec::new();
        for (col, row_keys) in MATRIX.iter().chain(&EXTENDED).enumerate() {
            for (row, &k) in row_keys.iter().enumerate() {
                if m[col] & (1 << row) != 0 {
                    keys.push(k);
                }
            }
        }
        keys
    }

    /// Joysticks in ports 1 and 2 (bits: up, down, left, right, fire).
    pub fn joysticks(&self) -> [u8; 2] {
        self.joysticks
    }

    /// [`Keyboard::matrix`] with the 3 extra lines of the C128.
    pub fn lines(&self) -> [u8; MATRIX_COLUMNS] {
        let mut m = self.modifiers;
        for &k in &self.held {
            set_key(&mut m, k, true);
        }
        if let Some((tap, _, pressed)) = &self.current {
            if *pressed {
                for &k in &tap.keys {
                    set_key(&mut m, k, true);
                }
            }
            set_key(&mut m, C64Key::LeftShift, *pressed && tap.shift);
            set_key(&mut m, C64Key::RightShift, false);
        }
        m
    }

    /// Levels read on ports A and B of CIA 1, from the levels the CIA drives on
    /// its pins (`pa_out`, `pb_out`: outputs, inputs at 1).
    pub fn port_inputs(&self, pa_out: u8, pb_out: u8) -> (u8, u8) {
        self.port_inputs_with(pa_out, pb_out, 0xff)
    }

    /// [`Keyboard::port_inputs`] on a C128, whose $D02F drives three more
    /// lines (`k_out`, bits 0-2, 0 = driven low).
    pub fn port_inputs_with(&self, pa_out: u8, pb_out: u8, k_out: u8) -> (u8, u8) {
        let m = self.lines();
        // Pins pulled to 0: CIA outputs, joysticks (port 2 on the columns, port 1
        // on the rows).
        let mut cols = u16::from(!pa_out | self.joysticks[1]) | (u16::from(!k_out & 7) << 8);
        let mut rows = !pb_out | self.joysticks[0];
        // Propagation through the pressed keys until stable (at most 8 rounds:
        // each round gains at least one row or one column).
        loop {
            let mut new_rows = rows;
            let mut new_cols = cols;
            for (col, &keys) in m.iter().enumerate() {
                if cols & (1 << col) != 0 {
                    new_rows |= keys;
                }
                if rows & keys != 0 {
                    new_cols |= 1 << col;
                }
            }
            if (new_rows, new_cols) == (rows, cols) {
                break;
            }
            rows = new_rows;
            cols = new_cols;
        }
        (!cols as u8, !rows)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn pots_follow_the_port_chosen_by_cia1() {
        let mut k = Keyboard::default();
        k.set_pots(1, Some([10, 20]));
        k.set_pots(2, Some([200, 5]));
        let sample = |k: &mut Keyboard, pa: u8| {
            for _ in 0..POT_PERIOD {
                k.tick_pots(pa);
            }
            [k.pot(0), k.pot(1)]
        };
        assert_eq!([k.pot(0), k.pot(1)], [0xff, 0xff], "nothing sampled yet");
        assert_eq!(sample(&mut k, 0x40), [10, 20]);
        assert_eq!(sample(&mut k, 0x80), [200, 5]);
        assert_eq!(sample(&mut k, 0xc0), [10, 5]);
        assert_eq!(sample(&mut k, 0x00), [0xff, 0xff]);
        // Held between two samplings.
        k.tick_pots(0x40);
        assert_eq!(k.pot(0), 0xff);
        k.release_all();
        assert_eq!(sample(&mut k, 0x40), [10, 20], "host state kept");
        k.set_pots(1, None);
        assert_eq!(sample(&mut k, 0x40), [0xff, 0xff]);
    }

    use super::*;

    #[test]
    fn names_go_both_ways() {
        assert_eq!(C64Key::all().count(), 64 + 24);
        for k in C64Key::all() {
            assert_eq!(C64Key::from_name(&k.name()), Some(k));
        }
        assert_eq!(C64Key::from_name("RunStop"), Some(C64Key::RunStop));
        assert_eq!(C64Key::from_name("runstop"), None);
    }

    #[test]
    fn every_key_has_a_unique_position() {
        let mut seen = std::collections::HashSet::new();
        for col in MATRIX.iter().chain(&EXTENDED) {
            for key in col {
                assert!(seen.insert(key.matrix()));
            }
        }
        assert_eq!(seen.len(), 88);
        assert_eq!(C64Key::Help.matrix(), (8, 0));
        assert_eq!(C64Key::NoScroll.matrix(), (10, 7));
        assert_eq!(C64Key::A.matrix(), (1, 2));
        assert_eq!(C64Key::RunStop.matrix(), (7, 7));
    }

    #[test]
    fn c128_lines_are_read_on_port_b() {
        let mut kb = Keyboard::default();
        kb.set_held(&[C64Key::Keypad5], None); // line K0, row 2
        kb.tick();
        assert_eq!(kb.port_inputs_with(0xff, 0xff, !0x01).1, !0x04);
        assert_eq!(kb.port_inputs_with(0xff, 0xff, !0x02).1, 0xff);
        // A C64 never drives these lines.
        assert_eq!(kb.port_inputs(0x00, 0xff).1, 0xff);
    }

    #[test]
    fn scanning_both_directions() {
        let mut kb = Keyboard::default();
        kb.set_held(&[C64Key::A], None); // column 1, row 2
        kb.tick(); // the tap starts
        // Column 1 selected: row 2 at 0.
        assert_eq!(kb.port_inputs(!0x02, 0xff).1, !0x04);
        // Other column: nothing.
        assert_eq!(kb.port_inputs(!0x01, 0xff).1, 0xff);
        // Reverse direction: row 2 at 0 as output, column 1 responds.
        assert_eq!(kb.port_inputs(0xff, !0x04).0, !0x02);
    }

    #[test]
    fn chars_to_keys() {
        assert_eq!(C64Key::for_char('a'), Some((C64Key::A, false)));
        assert_eq!(C64Key::for_char('"'), Some((C64Key::Num2, true)));
        assert_eq!(C64Key::for_char(':'), Some((C64Key::Colon, false)));
        assert_eq!(C64Key::for_char('é'), None);
        assert_eq!(Tap::for_text("é1").len(), 1);
    }

    #[test]
    fn taps_hold_then_release_with_forced_shift() {
        let mut kb = Keyboard::default();
        // PC SHIFT held, but ':' does not want SHIFT.
        kb.set_held(&[C64Key::LeftShift], None);
        kb.type_taps([Tap::new(C64Key::Colon, false), Tap::new(C64Key::Num2, true)]);
        kb.tick();
        let (shift_col, shift_row) = C64Key::LeftShift.matrix();
        let (col, row) = C64Key::Colon.matrix();
        let m = kb.matrix();
        assert_ne!(m[col as usize] & (1 << row), 0);
        assert_eq!(m[shift_col as usize] & (1 << shift_row), 0);
        for _ in 0..TAP_HOLD_CYCLES {
            kb.tick();
        }
        assert_eq!(kb.matrix()[col as usize] & (1 << row), 0, "released");
        for _ in 0..TAP_GAP_CYCLES {
            kb.tick();
        }
        kb.tick();
        let m = kb.matrix();
        assert_ne!(
            m[shift_col as usize] & (1 << shift_row),
            0,
            "'\"': SHIFT forced"
        );
        assert!(kb.is_typing());
        for _ in 0..TAP_HOLD_CYCLES + TAP_GAP_CYCLES {
            kb.tick();
        }
        assert!(!kb.is_typing());
        // End of the taps: back to the held SHIFT.
        let m = kb.matrix();
        assert_ne!(m[shift_col as usize] & (1 << shift_row), 0);
    }

    #[test]
    fn keys_pressed_while_typing_keep_their_order() {
        let mut kb = Keyboard::default();
        kb.type_taps([Tap::new(C64Key::Num2, true)]);
        kb.tick();
        kb.set_held(&[C64Key::A], None);
        let (col, row) = C64Key::A.matrix();
        assert_eq!(
            kb.matrix()[col as usize] & (1 << row),
            0,
            "A waits for its turn"
        );
        for _ in 0..TAP_HOLD_CYCLES + TAP_GAP_CYCLES + 1 {
            kb.tick();
        }
        assert_ne!(
            kb.matrix()[col as usize] & (1 << row),
            0,
            "then A is tapped"
        );
    }

    fn pressed(kb: &Keyboard, key: C64Key) -> bool {
        let (col, row) = key.matrix();
        kb.matrix()[col as usize] & (1 << row) != 0
    }

    #[test]
    fn held_keys_stay_down_together() {
        let mut kb = Keyboard::default();
        kb.set_held(&[C64Key::A], None);
        kb.tick();
        kb.set_held(&[C64Key::A, C64Key::D], None);
        for _ in 0..TAP_HOLD_CYCLES + 1 {
            kb.tick();
        }
        assert!(
            pressed(&kb, C64Key::A) && pressed(&kb, C64Key::D),
            "A and D together"
        );
        kb.set_held(&[C64Key::D], None);
        assert!(!pressed(&kb, C64Key::A) && pressed(&kb, C64Key::D));
    }

    #[test]
    fn ghost_key_appears_on_a_rectangle() {
        let mut kb = Keyboard::default();
        // Three corners of a rectangle: A (column 1, row 2), D (column 2,
        // row 2), X (column 2, row 7).
        assert_eq!(C64Key::D.matrix(), (2, 2));
        assert_eq!(C64Key::X.matrix(), (2, 7));
        kb.held = vec![C64Key::A, C64Key::D, C64Key::X];
        // Column 1 selected: A responds (row 2), and row 7 too, through D then X
        // (the ghost corner (1, 7)).
        assert_eq!(kb.port_inputs(!0x02, 0xff).1, !0x84);
    }

    #[test]
    fn joysticks_pull_port_lines() {
        let mut kb = Keyboard::default();
        kb.set_joystick(2, 0x10 | 0x01); // fire + up on port 2
        assert_eq!(kb.port_inputs(0xff, 0xff), (!0x11, 0xff));
        kb.set_joystick(1, 0x08); // right on port 1
        assert_eq!(kb.port_inputs(0xff, 0xff), (!0x11, !0x08));
        // Port 1 on the rows: it "presses" the keys of row 3 of the scanned
        // column (as on the real machine).
        kb.set_joystick(2, 0);
        assert_eq!(kb.port_inputs(!0x01, 0xff).1, !0x08);
    }
}
