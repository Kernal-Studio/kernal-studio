//! Virtual C64 keyboard (decision 0015): the real layout, drawn in a panel,
//! clicked with the mouse; the keys down in the C64's matrix are drawn
//! pressed.

use c64_core::keyboard::C64Key;
use egui::{Color32, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};

/// A key of the drawn keyboard: a matrix key, or one of the two that are not
/// in the matrix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VKey {
    Key(C64Key),
    /// RESTORE: the NMI line.
    Restore,
    /// SHIFT LOCK: a mechanical lock of the left SHIFT.
    ShiftLock,
    /// Locking keys of the C128 outside the matrix (decision 0015).
    CapsLock,
    Display80,
}

/// One key cap: place and size in key units, legends.
struct Cap {
    key: VKey,
    x: f32,
    row: f32,
    width: f32,
    /// Height in key units (2 for the ENTER of the keypad).
    height: f32,
    /// Main legend (lines separated by `\n`).
    label: &'static str,
    /// Legend above it (the shifted character of the number keys).
    upper: &'static str,
    function: bool,
}

/// Width and height of a layout in key units: on a C64, 16 keys, a gap, the
/// F-keys, five rows; a C128 adds a row on top and the keypad on the right.
fn extent(caps: &[Cap]) -> (f32, f32) {
    caps.iter().fold((0.0, 0.0), |(w, h), c| {
        (f32::max(w, c.x + c.width), f32::max(h, c.row + c.height))
    })
}

/// Keys of the keyboard: the C64's, or with `c128` the C128's (its extra
/// keys on top and the keypad on the right).
fn layout(c128: bool) -> Vec<Cap> {
    let mut caps = c64_layout();
    if c128 {
        use C64Key::*;
        for cap in &mut caps {
            cap.row += 1.0;
        }
        let mut add = |key: VKey, x: f32, row: f32, width: f32, height: f32, label| {
            caps.push(Cap {
                key,
                x,
                row,
                width,
                height,
                label,
                upper: "",
                function: false,
            });
        };
        let k = VKey::Key;
        for (i, (key, label)) in [
            (k(Escape), "ESC"),
            (k(Tab), "TAB"),
            (k(Alt), "ALT"),
            (VKey::CapsLock, "CAPS\nLOCK"),
        ]
        .into_iter()
        .enumerate()
        {
            add(key, i as f32, 0.0, 1.0, 1.0, label);
        }
        for (i, (key, label)) in [
            (k(Help), "HELP"),
            (k(LineFeed), "LINE\nFEED"),
            (VKey::Display80, "40/80\nDISP"),
            (k(NoScroll), "NO\nSCRL"),
        ]
        .into_iter()
        .enumerate()
        {
            add(key, 4.5 + i as f32, 0.0, 1.0, 1.0, label);
        }
        for (i, (key, label)) in [
            (k(Up), "↑"),
            (k(Down), "↓"),
            (k(Left), "←"),
            (k(Right), "→"),
        ]
        .into_iter()
        .enumerate()
        {
            add(key, 9.0 + i as f32, 0.0, 1.0, 1.0, label);
        }
        let x = 18.5;
        for (row, keys) in [
            [
                (Keypad7, "7"),
                (Keypad8, "8"),
                (Keypad9, "9"),
                (KeypadPlus, "+"),
            ],
            [
                (Keypad4, "4"),
                (Keypad5, "5"),
                (Keypad6, "6"),
                (KeypadMinus, "-"),
            ],
        ]
        .into_iter()
        .enumerate()
        {
            for (i, (key, label)) in keys.into_iter().enumerate() {
                add(k(key), x + i as f32, 1.0 + row as f32, 1.0, 1.0, label);
            }
        }
        for (i, (key, label)) in [(Keypad1, "1"), (Keypad2, "2"), (Keypad3, "3")]
            .into_iter()
            .enumerate()
        {
            add(k(key), x + i as f32, 3.0, 1.0, 1.0, label);
        }
        add(k(KeypadEnter), x + 3.0, 3.0, 1.0, 2.0, "EN\nTER");
        add(k(Keypad0), x, 4.0, 2.0, 1.0, "0");
        add(k(KeypadPeriod), x + 2.0, 4.0, 1.0, 1.0, ".");
    }
    caps
}

fn c64_layout() -> Vec<Cap> {
    use C64Key::*;
    let mut caps = Vec::new();
    let mut row = |y: f32, start: f32, keys: &[(VKey, f32, &'static str, &'static str)]| {
        let mut x = start;
        for &(key, width, label, upper) in keys {
            caps.push(Cap {
                key,
                x,
                row: y,
                width,
                height: 1.0,
                label,
                upper,
                function: false,
            });
            x += width;
        }
    };
    let k = VKey::Key;
    row(
        0.0,
        0.0,
        &[
            (k(LeftArrow), 1.0, "←", ""),
            (k(Num1), 1.0, "1", "!"),
            (k(Num2), 1.0, "2", "\""),
            (k(Num3), 1.0, "3", "#"),
            (k(Num4), 1.0, "4", "$"),
            (k(Num5), 1.0, "5", "%"),
            (k(Num6), 1.0, "6", "&"),
            (k(Num7), 1.0, "7", "'"),
            (k(Num8), 1.0, "8", "("),
            (k(Num9), 1.0, "9", ")"),
            (k(Num0), 1.0, "0", ""),
            (k(Plus), 1.0, "+", ""),
            (k(Minus), 1.0, "-", ""),
            (k(Pound), 1.0, "£", ""),
            (k(ClrHome), 1.0, "CLR\nHOME", ""),
            (k(InstDel), 1.0, "INST\nDEL", ""),
        ],
    );
    row(
        1.0,
        0.0,
        &[
            (k(Ctrl), 1.5, "CTRL", ""),
            (k(Q), 1.0, "Q", ""),
            (k(W), 1.0, "W", ""),
            (k(E), 1.0, "E", ""),
            (k(R), 1.0, "R", ""),
            (k(T), 1.0, "T", ""),
            (k(Y), 1.0, "Y", ""),
            (k(U), 1.0, "U", ""),
            (k(I), 1.0, "I", ""),
            (k(O), 1.0, "O", ""),
            (k(P), 1.0, "P", ""),
            (k(At), 1.0, "@", ""),
            (k(Asterisk), 1.0, "*", ""),
            (k(UpArrow), 1.0, "↑", ""),
            (VKey::Restore, 1.5, "RESTORE", ""),
        ],
    );
    row(
        2.0,
        0.0,
        &[
            (k(RunStop), 1.0, "RUN\nSTOP", ""),
            (VKey::ShiftLock, 1.0, "SHIFT\nLOCK", ""),
            (k(A), 1.0, "A", ""),
            (k(S), 1.0, "S", ""),
            (k(D), 1.0, "D", ""),
            (k(F), 1.0, "F", ""),
            (k(G), 1.0, "G", ""),
            (k(H), 1.0, "H", ""),
            (k(J), 1.0, "J", ""),
            (k(K), 1.0, "K", ""),
            (k(L), 1.0, "L", ""),
            (k(Colon), 1.0, ":", "["),
            (k(Semicolon), 1.0, ";", "]"),
            (k(Equals), 1.0, "=", ""),
            (k(Return), 2.0, "RETURN", ""),
        ],
    );
    row(
        3.0,
        0.0,
        &[
            (k(Commodore), 1.0, "C=", ""),
            (k(LeftShift), 1.5, "SHIFT", ""),
            (k(Z), 1.0, "Z", ""),
            (k(X), 1.0, "X", ""),
            (k(C), 1.0, "C", ""),
            (k(V), 1.0, "V", ""),
            (k(B), 1.0, "B", ""),
            (k(N), 1.0, "N", ""),
            (k(M), 1.0, "M", ""),
            (k(Comma), 1.0, ",", "<"),
            (k(Period), 1.0, ".", ">"),
            (k(Slash), 1.0, "/", "?"),
            (k(RightShift), 1.5, "SHIFT", ""),
            (k(CursorDown), 1.0, "CRSR\n↑↓", ""),
            (k(CursorRight), 1.0, "CRSR\n←→", ""),
        ],
    );
    row(4.0, 3.0, &[(k(Space), 9.0, "", "")]);
    for (n, (key, label)) in [
        (F1, "f1\nf2"),
        (F3, "f3\nf4"),
        (F5, "f5\nf6"),
        (F7, "f7\nf8"),
    ]
    .into_iter()
    .enumerate()
    {
        caps.push(Cap {
            key: k(key),
            x: 16.5,
            row: n as f32,
            width: 1.5,
            height: 1.0,
            label,
            upper: "",
            function: true,
        });
    }
    caps
}

/// PETSCII codes of each matrix key (index = column × 8 + row), read from the
/// decode tables of the KERNAL.
pub struct KeyTables {
    shift: [u8; 64],
    commodore: [u8; 64],
}

impl KeyTables {
    /// Tables of a KERNAL image ($E000-$FFFF): normal at $EB81, SHIFT at
    /// $EBC2, C= at $EC03. `None` if the image does not have them there.
    pub fn from_kernal(kernal: &[u8]) -> Option<Self> {
        let table = |addr: usize| -> Option<[u8; 64]> {
            let start = addr.checked_sub(0xe000)?;
            kernal.get(start..start + 64)?.try_into().ok()
        };
        let normal = table(0xeb81)?;
        let index = |key: C64Key| {
            let (col, row) = key.matrix();
            usize::from(col) * 8 + usize::from(row)
        };
        // RETURN gives $0D and A gives "A": these are the tables.
        if normal[index(C64Key::Return)] != 0x0d || normal[index(C64Key::A)] != 0x41 {
            return None;
        }
        Some(Self {
            shift: table(0xebc2)?,
            commodore: table(0xec03)?,
        })
    }

    /// Screen codes of the graphics printed on the front of a key: (C=,
    /// SHIFT), when they are graphics. The extra keys of a C128 (columns 8 to
    /// 10) are not in these tables and have none.
    fn front(&self, key: C64Key) -> (Option<u8>, Option<u8>) {
        let (col, row) = key.matrix();
        let i = usize::from(col) * 8 + usize::from(row);
        let graphic = |code: Option<&u8>| {
            code.filter(|c| matches!(c, 0x60..=0x7f | 0xa0..=0xff))
                .and_then(|&c| c64_debug::petscii_to_screen_code(c))
        };
        (graphic(self.commodore.get(i)), graphic(self.shift.get(i)))
    }
}

/// State of the mouse on the virtual keyboard.
#[derive(Default)]
pub struct VirtualKeyboard {
    caps: Vec<Cap>,
    /// The caps are those of a C128.
    c128: bool,
    /// Key held with the mouse.
    pressed: Option<VKey>,
    /// Key of a click shorter than a frame: released on the next frame (the
    /// emulator still holds it long enough for the KERNAL).
    release_next: Option<VKey>,
    /// Modifiers latched for the next key.
    latched: Vec<C64Key>,
    /// Modifiers locked by a double click.
    locked: Vec<C64Key>,
    shift_lock: bool,
    /// Glyphs of CHARGEN, and the key tables of the KERNAL.
    glyphs: Option<egui::TextureHandle>,
    pub tables: Option<KeyTables>,
}

/// What changed on the virtual keyboard this frame.
#[derive(Debug, Default, PartialEq)]
pub struct Changes {
    /// New set of keys held by the virtual keyboard.
    pub keys: Option<Vec<C64Key>>,
    /// RESTORE pressed or released.
    pub restore: Option<bool>,
    /// New state of the C128 locking keys: CAPS LOCK, 40/80 DISPLAY.
    pub locks: Option<(bool, bool)>,
}

fn is_modifier(key: C64Key) -> bool {
    matches!(
        key,
        C64Key::LeftShift | C64Key::RightShift | C64Key::Commodore | C64Key::Ctrl
    )
}

impl VirtualKeyboard {
    /// The glyphs must be built again (CHARGEN changed).
    pub fn forget_glyphs(&mut self) {
        self.glyphs = None;
    }

    /// Keys held by the virtual keyboard.
    pub fn held(&self) -> Vec<C64Key> {
        let mut keys: Vec<C64Key> = self.latched.iter().chain(&self.locked).copied().collect();
        if self.shift_lock {
            keys.push(C64Key::LeftShift);
        }
        if let Some(VKey::Key(k)) = self.pressed {
            keys.push(k);
        }
        keys.sort_by_key(|k| k.matrix());
        keys.dedup();
        keys
    }

    /// A click (not a hold) on a modifier: latch, release, or lock it.
    fn click_modifier(&mut self, key: C64Key, double: bool) {
        if double {
            self.latched.retain(|&k| k != key);
            self.locked.push(key);
        } else if let Some(i) = self.locked.iter().position(|&k| k == key) {
            self.locked.remove(i);
        } else if let Some(i) = self.latched.iter().position(|&k| k == key) {
            self.latched.remove(i);
        } else {
            self.latched.push(key);
        }
    }

    /// A key pressed with the mouse (`down`) or released.
    fn press(&mut self, key: VKey, down: bool) {
        if down {
            self.pressed = Some(key);
        } else if self.pressed == Some(key) {
            self.pressed = None;
            // A latched modifier serves one key.
            if matches!(key, VKey::Key(k) if !is_modifier(k)) {
                self.latched.clear();
            }
        }
    }

    /// Draws the keyboard. `matrix`: keys down in the C64 (column by column),
    /// `restore`: the RESTORE line, `locks`: the C128 locking keys (CAPS
    /// LOCK, 40/80 DISPLAY) on a C128, `None` on a C64.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        matrix: [u8; c64_core::keyboard::MATRIX_COLUMNS],
        restore: bool,
        locks: Option<(bool, bool)>,
        chargen: Option<&[u8]>,
    ) -> Changes {
        if self.caps.is_empty() || self.c128 != locks.is_some() {
            self.c128 = locks.is_some();
            self.caps = layout(self.c128);
        }
        let (units_wide, units_high) = extent(&self.caps);
        if self.glyphs.is_none()
            && let Some(rom) = chargen
        {
            self.glyphs = Some(crate::emu_ui::glyph_texture(ui.ctx(), rom));
        }
        let before = (self.held(), self.pressed);
        let mut changes = Changes::default();
        if let Some(key) = self.release_next.take()
            && self.pressed == Some(key)
        {
            self.press(key, false);
            if key == VKey::Restore {
                changes.restore = Some(false);
            }
        }
        let avail = ui.available_size();
        let gap = 3.0;
        let unit = (avail.x / units_wide)
            .min((avail.y - 4.0) / units_high)
            .clamp(22.0, 56.0);
        let size = vec2(unit * units_wide, unit * units_high);
        let (rect, _) = ui.allocate_exact_size(vec2(avail.x.max(size.x), size.y), Sense::hover());
        // Centred in the width of the panel.
        let origin = pos2(rect.center().x - size.x / 2.0, rect.top());
        let dark = ui.visuals().dark_mode;
        let accent = ui.visuals().selection.bg_fill;
        for i in 0..self.caps.len() {
            let (key, x, row, width, height) = {
                let c = &self.caps[i];
                (c.key, c.x, c.row, c.width, c.height)
            };
            let r = Rect::from_min_size(
                origin + vec2(x * unit, row * unit),
                vec2(width * unit, height * unit),
            )
            .shrink(gap / 2.0);
            let id = ui.make_persistent_id(("c64-key", i));
            let response = ui.interact(r, id, Sense::click_and_drag());
            let held = response.is_pointer_button_down_on();
            let modifier = matches!(key, VKey::Key(k) if is_modifier(k));
            match key {
                VKey::ShiftLock => {
                    if response.clicked() {
                        self.shift_lock = !self.shift_lock;
                    }
                }
                VKey::CapsLock | VKey::Display80 => {
                    if response.clicked()
                        && let Some((caps, display)) = locks
                    {
                        changes.locks = Some(if key == VKey::CapsLock {
                            (!caps, display)
                        } else {
                            (caps, !display)
                        });
                    }
                }
                VKey::Key(k) if modifier => {
                    if response.clicked() || response.double_clicked() {
                        self.click_modifier(k, response.double_clicked());
                    }
                }
                _ => {
                    if held && self.pressed != Some(key) {
                        self.press(key, true);
                        if key == VKey::Restore {
                            changes.restore = Some(true);
                        }
                    } else if !held && self.pressed == Some(key) {
                        self.press(key, false);
                        if key == VKey::Restore {
                            changes.restore = Some(false);
                        }
                    } else if response.clicked() && self.pressed != Some(key) {
                        // Pressed and released within one frame.
                        self.press(key, true);
                        self.release_next = Some(key);
                        if key == VKey::Restore {
                            changes.restore = Some(true);
                        }
                        ui.ctx().request_repaint();
                    }
                }
            }
            let down = match key {
                VKey::Key(k) => {
                    let (col, row) = k.matrix();
                    matrix[usize::from(col)] & (1 << row) != 0
                }
                VKey::Restore => restore,
                VKey::ShiftLock => self.shift_lock,
                VKey::CapsLock => locks.is_some_and(|l| l.0),
                VKey::Display80 => locks.is_some_and(|l| l.1),
            } || (held && !modifier && !matches!(key, VKey::CapsLock | VKey::Display80));
            let lock_key = matches!(key, VKey::ShiftLock | VKey::CapsLock | VKey::Display80);
            let locked = matches!(key, VKey::Key(k) if self.locked.contains(&k));
            let latched = matches!(key, VKey::Key(k) if self.latched.contains(&k));
            let lit = lock_key && down;
            self.paint(
                ui,
                i,
                r,
                down,
                latched || locked,
                locked || lit,
                dark,
                accent,
            );
        }
        let after = (self.held(), self.pressed);
        if after.0 != before.0 {
            changes.keys = Some(after.0);
        }
        changes
    }

    #[allow(clippy::too_many_arguments)]
    fn paint(
        &self,
        ui: &Ui,
        index: usize,
        r: Rect,
        down: bool,
        marked: bool,
        locked: bool,
        dark: bool,
        accent: Color32,
    ) {
        let cap = &self.caps[index];
        let painter = ui.painter();
        let (face, text) = if cap.function {
            (
                Color32::from_rgb(0xb4, 0xb0, 0xa8),
                Color32::from_rgb(0x30, 0x2c, 0x28),
            )
        } else {
            (
                Color32::from_rgb(0x5a, 0x48, 0x3c),
                Color32::from_rgb(0xf0, 0xe8, 0xdc),
            )
        };
        let shadow = if dark {
            Color32::from_black_alpha(160)
        } else {
            Color32::from_black_alpha(90)
        };
        let lift = if down { 0.0 } else { 2.0 };
        let top = r.translate(vec2(0.0, -lift));
        painter.rect_filled(r.translate(vec2(0.0, 1.0)), 4.0, shadow);
        let fill = if down { accent } else { face };
        let text = if down {
            ui.visuals().selection.stroke.color
        } else {
            text
        };
        painter.rect_filled(top, 4.0, fill);
        if marked && !down {
            painter.rect_stroke(
                top,
                4.0,
                egui::Stroke::new(2.0, accent),
                egui::StrokeKind::Inside,
            );
        }
        if locked {
            // Like the light of a lock key.
            let r = (r.height() * 0.06).max(2.0);
            painter.circle_filled(top.right_top() + vec2(-2.5 * r, 2.5 * r), r, text);
        }
        let unit = r.height().min(r.width());
        let small = (unit * 0.2).clamp(8.0, 13.0);
        let big = (unit * 0.32).clamp(10.0, 20.0);
        let multi = cap.label.contains('\n') || cap.label.len() > 2;
        let font = egui::FontId::proportional(if multi { small } else { big });
        let label_pos = if cap.upper.is_empty() {
            top.center() - vec2(0.0, unit * 0.08)
        } else {
            top.center() + vec2(0.0, unit * 0.06)
        };
        painter.text(
            label_pos,
            egui::Align2::CENTER_CENTER,
            cap.label,
            font,
            text,
        );
        if !cap.upper.is_empty() {
            painter.text(
                top.center_top() + vec2(0.0, unit * 0.18),
                egui::Align2::CENTER_CENTER,
                cap.upper,
                egui::FontId::proportional(small),
                text,
            );
        }
        // Graphics of the front: C= on the left, SHIFT on the right.
        if let (VKey::Key(k), Some(tables), Some(glyphs)) = (cap.key, &self.tables, &self.glyphs)
            && cap.upper.is_empty()
            && !cap.function
        {
            let (commodore, shift) = tables.front(k);
            let side = (unit * 0.26).floor().max(6.0);
            let y = top.bottom() - side - unit * 0.06;
            for (code, x) in [
                (commodore, top.left() + unit * 0.1),
                (shift, top.right() - unit * 0.1 - side),
            ] {
                if let Some(code) = code {
                    paint_glyph(
                        ui,
                        glyphs.id(),
                        code,
                        Rect::from_min_size(pos2(x, y), Vec2::splat(side)),
                        text,
                    );
                }
            }
        }
    }
}

/// Draws a screen code of the CHARGEN atlas in `rect`.
fn paint_glyph(ui: &Ui, texture: egui::TextureId, code: u8, rect: Rect, color: Color32) {
    let (col, row) = (f32::from(code % 16), f32::from(code / 16));
    let uv = Rect::from_min_size(Pos2::new(col / 16.0, row / 16.0), Vec2::splat(1.0 / 16.0));
    ui.painter().image(texture, rect, uv, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_matrix_key_is_drawn_once() {
        let caps = layout(false);
        let mut places: Vec<(u8, u8)> = caps
            .iter()
            .filter_map(|c| match c.key {
                VKey::Key(k) => Some(k.matrix()),
                _ => None,
            })
            .collect();
        let count = places.len();
        places.sort();
        places.dedup();
        assert_eq!((count, places.len()), (64, 64));
        assert!(caps.iter().any(|c| c.key == VKey::Restore));
        assert!(caps.iter().any(|c| c.key == VKey::ShiftLock));
        // Rows of 16 units, F-keys beyond.
        for row in 0..4 {
            let width: f32 = caps
                .iter()
                .filter(|c| c.row == row as f32 && !c.function)
                .map(|c| c.width)
                .sum();
            assert_eq!(width, 16.0, "row {row}");
        }
        assert_eq!(extent(&caps), (18.0, 5.0));
    }

    #[test]
    fn every_c128_key_is_drawn_once() {
        let caps = layout(true);
        let mut places: Vec<(u8, u8)> = caps
            .iter()
            .filter_map(|c| match c.key {
                VKey::Key(k) => Some(k.matrix()),
                _ => None,
            })
            .collect();
        let count = places.len();
        places.sort();
        places.dedup();
        assert_eq!((count, places.len()), (88, 88));
        assert!(caps.iter().any(|c| c.key == VKey::CapsLock));
        assert!(caps.iter().any(|c| c.key == VKey::Display80));
        assert_eq!(extent(&caps), (22.5, 6.0));
        // No two caps overlap.
        for (i, a) in caps.iter().enumerate() {
            for b in &caps[i + 1..] {
                let apart = a.x + a.width <= b.x
                    || b.x + b.width <= a.x
                    || a.row + a.height <= b.row
                    || b.row + b.height <= a.row;
                assert!(apart, "{} and {}", a.label, b.label);
            }
        }
    }

    #[test]
    fn modifiers_latch_for_one_key_and_lock_with_a_double_click() {
        let mut vk = VirtualKeyboard::default();
        vk.click_modifier(C64Key::LeftShift, false);
        assert_eq!(vk.held(), vec![C64Key::LeftShift]);
        vk.press(VKey::Key(C64Key::A), true);
        assert!(vk.held().contains(&C64Key::A) && vk.held().contains(&C64Key::LeftShift));
        vk.press(VKey::Key(C64Key::A), false);
        assert!(vk.held().is_empty(), "the latch served one key");
        // Second click: released.
        vk.click_modifier(C64Key::Commodore, false);
        vk.click_modifier(C64Key::Commodore, false);
        assert!(vk.held().is_empty());
        // Double click (two clicks, the second one double): locked.
        vk.click_modifier(C64Key::Ctrl, false);
        vk.click_modifier(C64Key::Ctrl, true);
        vk.press(VKey::Key(C64Key::Num1), true);
        vk.press(VKey::Key(C64Key::Num1), false);
        assert_eq!(vk.held(), vec![C64Key::Ctrl], "still locked");
        vk.click_modifier(C64Key::Ctrl, false);
        assert!(vk.held().is_empty());
        vk.shift_lock = true;
        assert_eq!(vk.held(), vec![C64Key::LeftShift]);
    }

    #[test]
    fn key_tables_are_read_from_the_kernal() {
        let mut kernal = vec![0u8; 0x2000];
        assert!(KeyTables::from_kernal(&kernal).is_none(), "not a KERNAL");
        let index = |k: C64Key| {
            let (c, r) = k.matrix();
            usize::from(c) * 8 + usize::from(r)
        };
        kernal[0x0b81 + index(C64Key::Return)] = 0x0d;
        kernal[0x0b81 + index(C64Key::A)] = 0x41;
        kernal[0x0bc2 + index(C64Key::A)] = 0xc1; // SHIFT+A: spade
        kernal[0x0c03 + index(C64Key::A)] = 0xb0; // C=+A
        kernal[0x0c03 + index(C64Key::Num1)] = 0x81; // C=+1: a colour
        let tables = KeyTables::from_kernal(&kernal).unwrap();
        assert_eq!(tables.front(C64Key::A), (Some(0x70), Some(0x41)));
        assert_eq!(tables.front(C64Key::Num1), (None, None));
    }

    #[test]
    fn c128_keys_have_no_front_graphics() {
        let tables = KeyTables {
            shift: [0xa0; 64],
            commodore: [0xa0; 64],
        };
        for cap in layout(true) {
            if let VKey::Key(key) = cap.key
                && key.matrix().0 >= 8
            {
                assert_eq!(tables.front(key), (None, None), "{key:?}");
            }
        }
        assert!(tables.front(C64Key::A).0.is_some());
    }
}
