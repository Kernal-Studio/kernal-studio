//! Programmer's calculator, a much lighter take on the HP-16C: one value
//! shown at once in hexadecimal, decimal, octal and binary, and integer
//! operations on a fixed word size (8, 16, 32 or 64 bits), signed (two's
//! complement) or not.
//!
//! Input is infix, like a pocket calculator: `12 + $0F =`. Operations chain
//! from left to right, without precedence.
//!
//! Floating window, never docked: it is not one of the panels.

use c64_i18n::tr;
use egui::{Event, Key, RichText};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base {
    Hex,
    Dec,
    Oct,
    Bin,
}

impl Base {
    pub const ALL: [Base; 4] = [Base::Hex, Base::Dec, Base::Oct, Base::Bin];

    pub fn radix(self) -> u32 {
        match self {
            Base::Hex => 16,
            Base::Dec => 10,
            Base::Oct => 8,
            Base::Bin => 2,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Base::Hex => "HEX",
            Base::Dec => "DEC",
            Base::Oct => "OCT",
            Base::Bin => "BIN",
        }
    }
}

/// Two-operand operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    And,
    Or,
    Xor,
}

impl BinOp {
    fn symbol(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "−",
            BinOp::Mul => "×",
            BinOp::Div => "÷",
            BinOp::Mod => "MOD",
            BinOp::And => "AND",
            BinOp::Or => "OR",
            BinOp::Xor => "XOR",
        }
    }
}

/// Operation on the displayed value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    /// One's complement.
    Not,
    /// Two's complement (sign change).
    Neg,
    /// One-bit shift left; the bit shifted out goes to the carry.
    Shl,
    /// One-bit shift right (arithmetic in signed mode).
    Shr,
    /// One-bit rotation left, within the word size.
    Rol,
    /// One-bit rotation right, within the word size.
    Ror,
}

/// The engine, without interface.
#[derive(Debug, Clone)]
pub struct Calc {
    bits: u32,
    signed: bool,
    base: Base,
    x: u64,
    pending: Option<(u64, BinOp)>,
    /// An entry is in progress: a digit is appended to the value.
    entering: bool,
    /// Bit shifted out by the last shift or rotation.
    pub carry: bool,
    /// The last result did not fit in the word.
    pub overflow: bool,
    pub error: Option<String>,
}

impl Default for Calc {
    fn default() -> Self {
        Calc {
            bits: 16,
            signed: false,
            base: Base::Hex,
            x: 0,
            pending: None,
            entering: false,
            carry: false,
            overflow: false,
            error: None,
        }
    }
}

impl Calc {
    pub const WORD_SIZES: [u32; 4] = [8, 16, 32, 64];

    pub fn value(&self) -> u64 {
        self.x
    }

    pub fn bits(&self) -> u32 {
        self.bits
    }

    pub fn signed(&self) -> bool {
        self.signed
    }

    pub fn base(&self) -> Base {
        self.base
    }

    pub fn pending(&self) -> Option<(u64, BinOp)> {
        self.pending
    }

    fn mask(&self) -> u64 {
        if self.bits >= 64 {
            u64::MAX
        } else {
            (1u64 << self.bits) - 1
        }
    }

    /// Value according to the mode: signed (extended) or not.
    fn as_int(&self, v: u64) -> i128 {
        if self.signed {
            let shift = 64 - self.bits;
            (((v << shift) as i64) >> shift) as i128
        } else {
            v as i128
        }
    }

    fn range(&self) -> (i128, i128) {
        if self.signed {
            let max = (self.mask() >> 1) as i128;
            (-max - 1, max)
        } else {
            (0, self.mask() as i128)
        }
    }

    /// Wraps an integer into the word; also returns whether it overflowed.
    fn wrap(&self, r: i128) -> (u64, bool) {
        let (min, max) = self.range();
        ((r as u64) & self.mask(), r < min || r > max)
    }

    fn reset_flags(&mut self) {
        self.carry = false;
        self.overflow = false;
        self.error = None;
    }

    pub fn set_bits(&mut self, bits: u32) {
        self.bits = bits.clamp(1, 64);
        let m = self.mask();
        self.x &= m;
        if let Some((a, _)) = &mut self.pending {
            *a &= m;
        }
    }

    pub fn set_signed(&mut self, signed: bool) {
        self.signed = signed;
    }

    pub fn set_base(&mut self, base: Base) {
        self.base = base;
    }

    /// Replaces the displayed value (paste, flipped bit…).
    pub fn set_value(&mut self, v: u64) {
        self.x = v & self.mask();
        self.entering = true;
        self.error = None;
    }

    pub fn toggle_bit(&mut self, bit: u32) {
        if bit < self.bits {
            self.set_value(self.x ^ (1u64 << bit));
        }
    }

    /// Appends a digit in the current base. Refused if it does not belong to
    /// the base or if the value would no longer fit in the word.
    pub fn digit(&mut self, d: u32) -> bool {
        let radix = self.base.radix();
        if d >= radix {
            return false;
        }
        let current = if self.entering { self.x } else { 0 };
        let new = current as u128 * radix as u128 + d as u128;
        let limit = if self.base == Base::Dec && self.signed {
            (self.mask() >> 1) as u128
        } else {
            self.mask() as u128
        };
        if new > limit {
            return false;
        }
        if !self.entering {
            self.reset_flags();
        }
        self.x = new as u64;
        self.entering = true;
        true
    }

    /// Erases the last digit entered.
    pub fn backspace(&mut self) {
        if self.entering {
            self.x /= self.base.radix() as u64;
        }
    }

    /// Clears the displayed value, keeps the pending operation.
    pub fn clear_entry(&mut self) {
        self.x = 0;
        self.entering = true;
        self.error = None;
    }

    /// Resets everything (size, sign and base are kept).
    pub fn clear_all(&mut self) {
        self.x = 0;
        self.pending = None;
        self.entering = false;
        self.reset_flags();
    }

    pub fn binary(&mut self, op: BinOp) {
        match self.pending {
            // Two operators in a row: the second replaces the first.
            Some((a, _)) if !self.entering => {
                self.pending = Some((a, op));
                return;
            }
            Some(_) => {
                if !self.equals() {
                    return;
                }
            }
            None => self.reset_flags(),
        }
        self.pending = Some((self.x, op));
        self.entering = false;
    }

    /// Completes the pending operation; `false` on error (division by
    /// zero), the operation then stays pending.
    pub fn equals(&mut self) -> bool {
        let Some((a, op)) = self.pending else {
            self.entering = false;
            return true;
        };
        self.reset_flags();
        match self.apply(a, op, self.x) {
            Ok((v, overflow)) => {
                self.x = v;
                self.overflow = overflow;
                self.pending = None;
                self.entering = false;
                true
            }
            Err(e) => {
                self.error = Some(e);
                false
            }
        }
    }

    fn apply(&self, a: u64, op: BinOp, b: u64) -> Result<(u64, bool), String> {
        let m = self.mask();
        let (ia, ib) = (self.as_int(a), self.as_int(b));
        Ok(match op {
            BinOp::Add => self.wrap(ia + ib),
            BinOp::Sub => self.wrap(ia - ib),
            BinOp::Mul => self.wrap(ia * ib),
            BinOp::Div | BinOp::Mod if ib == 0 => return Err(tr!("division by zero").into()),
            BinOp::Div => self.wrap(ia / ib),
            BinOp::Mod => self.wrap(ia % ib),
            BinOp::And => (a & b & m, false),
            BinOp::Or => ((a | b) & m, false),
            BinOp::Xor => ((a ^ b) & m, false),
        })
    }

    pub fn unary(&mut self, op: UnOp) {
        self.reset_flags();
        let m = self.mask();
        let top = 1u64 << (self.bits - 1);
        let x = self.x;
        self.x = match op {
            UnOp::Not => !x & m,
            UnOp::Neg => {
                let (v, overflow) = self.wrap(-self.as_int(x));
                // Unsigned, -x is the two's complement: not an overflow.
                self.overflow = overflow && self.signed;
                v
            }
            UnOp::Shl => {
                self.carry = x & top != 0;
                (x << 1) & m
            }
            UnOp::Shr => {
                self.carry = x & 1 != 0;
                let sign = if self.signed { x & top } else { 0 };
                (x >> 1) | sign
            }
            UnOp::Rol => {
                self.carry = x & top != 0;
                ((x << 1) | self.carry as u64) & m
            }
            UnOp::Ror => {
                self.carry = x & 1 != 0;
                (x >> 1) | if self.carry { top } else { 0 }
            }
        };
        self.entering = false;
    }

    /// Value written in a base: hexadecimal and binary over the full word
    /// width, grouped by four digits if `grouped`.
    pub fn format(&self, v: u64, base: Base, grouped: bool) -> String {
        let digits = match base {
            Base::Dec if self.signed => return self.as_int(v).to_string(),
            Base::Dec => return v.to_string(),
            Base::Oct => return format!("{v:o}"),
            Base::Hex => format!("{v:0w$X}", w = self.bits.div_ceil(4) as usize),
            Base::Bin => format!("{v:0w$b}", w = self.bits as usize),
        };
        if !grouped {
            return digits;
        }
        let n = digits.len();
        let mut out = String::with_capacity(n + n / 4);
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (n - i) % 4 == 0 {
                out.push(' ');
            }
            out.push(c);
        }
        out
    }

    /// Literal to copy, in KickAss syntax: `$00FF`, `%1010`, `255`.
    pub fn literal(&self, base: Base) -> String {
        let s = self.format(self.x, base, false);
        match base {
            Base::Hex => format!("${s}"),
            Base::Bin => format!("%{s}"),
            Base::Dec | Base::Oct => s,
        }
    }
}

/// Reads a pasted number. Recognized prefixes: `$` or `0x` (hexadecimal),
/// `%` or `0b` (binary), `0o` or `&` (octal), `#` (decimal); without a
/// prefix, the current base. Spaces and `_` are ignored; a leading `-` is
/// accepted.
pub fn parse_number(text: &str, base: Base) -> Option<i128> {
    let s: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '_')
        .collect();
    let (neg, s) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.as_str()),
    };
    let lower = s.to_ascii_lowercase();
    let (radix, digits) = if let Some(d) = lower.strip_prefix('$').or(lower.strip_prefix("0x")) {
        (16, d)
    } else if let Some(d) = lower.strip_prefix('%').or(lower.strip_prefix("0b")) {
        (2, d)
    } else if let Some(d) = lower.strip_prefix("0o").or(lower.strip_prefix('&')) {
        (8, d)
    } else if let Some(d) = lower.strip_prefix('#') {
        (10, d)
    } else {
        (base.radix(), lower.as_str())
    };
    let v = u64::from_str_radix(digits, radix).ok()? as i128;
    Some(if neg { -v } else { v })
}

// --------------------------------------------------------------------------
// Window

#[derive(Default)]
pub struct CalcWindow {
    pub open: bool,
    calc: Calc,
    /// The keyboard goes to the calculator: last click in its window.
    active: bool,
}

const KEY_W: f32 = 46.0;
const KEY_H: f32 = 26.0;

impl CalcWindow {
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.active = self.open;
    }

    /// Shows the window; `keyboard_free`: neither a text editor nor the C64
    /// takes the keyboard.
    pub fn show(&mut self, ctx: &egui::Context, keyboard_free: bool) {
        if !self.open {
            return;
        }
        let mut open = true;
        let id = egui::Id::unique("calc-window");
        let opening = !crate::centering::was_shown(ctx, id);
        let shown =
            crate::centering::window(ctx, id, opening, egui::Window::new(tr!("Calculator")))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| self.contents(ui));
        self.open = open;
        if let Some(r) = shown {
            let rect = r.response.rect;
            if let Some(pos) = ctx.input(|i| {
                i.pointer
                    .any_pressed()
                    .then(|| i.pointer.interact_pos())
                    .flatten()
            }) {
                self.active = rect.contains(pos);
            }
        }
        if self.open && self.active && keyboard_free {
            self.keyboard(ctx);
        }
    }

    fn keyboard(&mut self, ctx: &egui::Context) {
        let c = &mut self.calc;
        let mut copy = None;
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                match e {
                    Event::Text(t) => {
                        for ch in t.chars() {
                            if let Some(d) = ch.to_digit(16) {
                                c.digit(d);
                                continue;
                            }
                            match ch {
                                '+' => c.binary(BinOp::Add),
                                '-' => c.binary(BinOp::Sub),
                                '*' => c.binary(BinOp::Mul),
                                '/' => c.binary(BinOp::Div),
                                '%' => c.binary(BinOp::Mod),
                                '&' => c.binary(BinOp::And),
                                '|' => c.binary(BinOp::Or),
                                '^' => c.binary(BinOp::Xor),
                                '~' => c.unary(UnOp::Not),
                                '<' => c.unary(UnOp::Shl),
                                '>' => c.unary(UnOp::Shr),
                                '=' => {
                                    c.equals();
                                }
                                _ => {}
                            }
                        }
                    }
                    Event::Key {
                        key, pressed: true, ..
                    } => match key {
                        Key::Enter => {
                            c.equals();
                        }
                        Key::Backspace => c.backspace(),
                        Key::Delete => c.clear_entry(),
                        Key::Escape => c.clear_all(),
                        _ => return true,
                    },
                    Event::Paste(t) => paste(c, t),
                    Event::Copy => copy = Some(c.literal(c.base())),
                    _ => return true,
                }
                false
            });
        });
        if let Some(text) = copy {
            ctx.copy_text(text);
        }
    }

    fn contents(&mut self, ui: &mut egui::Ui) {
        let c = &mut self.calc;
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);

        // The four bases: a click picks the input base.
        egui::Grid::new("calc-bases")
            .num_columns(3)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                for base in Base::ALL {
                    if ui
                        .selectable_label(c.base() == base, RichText::new(base.label()).monospace())
                        .on_hover_text(tr!("Enter in this base"))
                        .clicked()
                    {
                        c.set_base(base);
                    }
                    if base == Base::Bin {
                        bits_row(ui, c);
                    } else {
                        ui.label(
                            RichText::new(c.format(c.value(), base, true))
                                .monospace()
                                .size(16.0),
                        );
                    }
                    let tip = match base {
                        Base::Hex | Base::Bin => tr!("Copy (KickAss syntax: $… or %…)"),
                        _ => tr!("Copy"),
                    };
                    if crate::icons::symbol_button(ui, crate::icons::Symbol::Copy)
                        .on_hover_text(tip)
                        .clicked()
                    {
                        ui.ctx().copy_text(c.literal(base));
                    }
                    ui.end_row();
                }
            });

        ui.separator();
        ui.horizontal(|ui| {
            for bits in Calc::WORD_SIZES {
                if ui
                    .selectable_label(c.bits() == bits, format!("{bits} bits"))
                    .clicked()
                {
                    c.set_bits(bits);
                }
            }
            ui.separator();
            let mut signed = c.signed();
            if ui
                .checkbox(&mut signed, tr!("Signed"))
                .on_hover_text(tr!("Two's complement"))
                .changed()
            {
                c.set_signed(signed);
            }
        });
        ui.horizontal(|ui| {
            let weak = ui.visuals().weak_text_color();
            let on = ui.visuals().warn_fg_color;
            ui.label(
                RichText::new("C")
                    .monospace()
                    .color(if c.carry { on } else { weak }),
            )
            .on_hover_text(tr!("Carry: bit shifted out by the last shift or rotation"));
            ui.label(
                RichText::new("V")
                    .monospace()
                    .color(if c.overflow { on } else { weak }),
            )
            .on_hover_text(tr!(
                "Overflow: the last result exceeds the size of the word"
            ));
            if let Some((a, op)) = c.pending() {
                ui.label(
                    RichText::new(format!("{} {}", c.format(a, c.base(), false), op.symbol()))
                        .monospace(),
                );
            }
            if let Some(e) = &c.error {
                ui.colored_label(crate::theme::error_color(), e);
            }
        });
        ui.separator();
        keypad(ui, c);
        ui.label(
            RichText::new(tr!(
                "Keyboard: digits, + - * / % & | ^ ~ < >, Enter, Backspace, Delete (CE), \
                     Escape (C); {paste} pastes $ff, %1010, 0x1F…",
                paste = crate::menu::shortcut_text(
                    ui.ctx(),
                    &egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::V)
                )
            ))
            .small()
            .weak(),
        );
    }
}

fn paste(c: &mut Calc, text: &str) {
    match parse_number(text, c.base()) {
        Some(v) => c.set_value(v as u64),
        None => c.error = Some(tr!("invalid number: {text}", text = text.trim())),
    }
}

/// The bits, each clickable to flip it; two lines in 64 bits.
fn bits_row(ui: &mut egui::Ui, c: &mut Calc) {
    let bits = c.bits();
    let v = c.value();
    ui.vertical(|ui| {
        let per_line = bits.min(32);
        for line in (0..bits / per_line).rev() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for i in (line * per_line..(line + 1) * per_line).rev() {
                    let set = v >> i & 1 != 0;
                    let text = RichText::new(if set { "1" } else { "0" })
                        .monospace()
                        .size(16.0);
                    let r = ui
                        .add(egui::Label::new(text).sense(egui::Sense::click()))
                        .on_hover_text(tr!("bit {i} (click: flip)", i = i));
                    if r.clicked() {
                        c.toggle_bit(i);
                    }
                    if i % 4 == 0 && i % per_line != 0 {
                        ui.add_space(7.0);
                    }
                }
            });
        }
    });
}

fn keypad(ui: &mut egui::Ui, c: &mut Calc) {
    enum K {
        D(u32),
        B(BinOp),
        U(UnOp),
        Back,
        Ce,
        Clear,
        Eq,
    }
    let rows: [&[(&str, K, &str)]; 6] = [
        &[
            ("A", K::D(10), ""),
            ("B", K::D(11), ""),
            ("C", K::D(12), ""),
            ("D", K::D(13), ""),
            ("E", K::D(14), ""),
            ("F", K::D(15), ""),
        ],
        &[
            ("7", K::D(7), ""),
            ("8", K::D(8), ""),
            ("9", K::D(9), ""),
            ("÷", K::B(BinOp::Div), tr!("Integer division ( / )")),
            (
                "MOD",
                K::B(BinOp::Mod),
                tr!("Remainder of the division ( % )"),
            ),
            ("AND", K::B(BinOp::And), tr!("Bitwise and ( & )")),
        ],
        &[
            ("4", K::D(4), ""),
            ("5", K::D(5), ""),
            ("6", K::D(6), ""),
            ("×", K::B(BinOp::Mul), tr!("Multiplication ( * )")),
            ("NOT", K::U(UnOp::Not), tr!("One's complement ( ~ )")),
            ("OR", K::B(BinOp::Or), tr!("Bitwise or ( | )")),
        ],
        &[
            ("1", K::D(1), ""),
            ("2", K::D(2), ""),
            ("3", K::D(3), ""),
            ("−", K::B(BinOp::Sub), tr!("Subtraction ( - )")),
            (
                "NEG",
                K::U(UnOp::Neg),
                tr!("Two's complement (sign change)"),
            ),
            ("XOR", K::B(BinOp::Xor), tr!("Exclusive or ( ^ )")),
        ],
        &[
            ("0", K::D(0), ""),
            ("", K::Back, tr!("Erase the last digit (Backspace)")),
            ("CE", K::Ce, tr!("Clear the value (Delete)")),
            ("+", K::B(BinOp::Add), tr!("Addition ( + )")),
            (
                "SL",
                K::U(UnOp::Shl),
                tr!("One-bit shift left ( < ); bit shifted out into C"),
            ),
            (
                "SR",
                K::U(UnOp::Shr),
                tr!("One-bit shift right ( > ), arithmetic if signed"),
            ),
        ],
        &[
            ("C", K::Clear, tr!("Clear all (Escape)")),
            ("=", K::Eq, tr!("Result (Enter)")),
            ("RL", K::U(UnOp::Rol), tr!("One-bit rotation left")),
            ("RR", K::U(UnOp::Ror), tr!("One-bit rotation right")),
        ],
    ];
    let gap = ui.spacing().item_spacing.x;
    for row in rows {
        ui.horizontal(|ui| {
            for (label, key, tip) in row {
                // "=" takes the room of three keys.
                let w = if matches!(key, K::Eq) {
                    3.0 * KEY_W + 2.0 * gap
                } else {
                    KEY_W
                };
                let enabled = match key {
                    K::D(d) => *d < c.base().radix(),
                    _ => true,
                };
                let mut text = RichText::new(*label).monospace();
                if matches!(key, K::Clear) {
                    text = text.color(crate::theme::warning_color());
                }
                let mut r = ui
                    .add_enabled_ui(enabled, |ui| {
                        let button = if matches!(key, K::Back) {
                            egui::Button::new(crate::icons::symbol(
                                ui,
                                crate::icons::Symbol::Backspace,
                            ))
                        } else {
                            egui::Button::new(text)
                        };
                        ui.add_sized([w, KEY_H], button)
                    })
                    .inner;
                if !tip.is_empty() {
                    r = r.on_hover_text(*tip);
                }
                if r.clicked() {
                    match key {
                        K::D(d) => {
                            c.digit(*d);
                        }
                        K::B(op) => c.binary(*op),
                        K::U(op) => c.unary(*op),
                        K::Back => c.backspace(),
                        K::Ce => c.clear_entry(),
                        K::Clear => c.clear_all(),
                        K::Eq => {
                            c.equals();
                        }
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(c: &mut Calc, digits: &str) {
        for ch in digits.chars() {
            assert!(c.digit(ch.to_digit(16).unwrap()), "digit {ch} refused");
        }
    }

    #[test]
    fn shows_the_four_bases() {
        let mut c = Calc::default();
        typed(&mut c, "FF");
        assert_eq!(c.format(c.value(), Base::Hex, true), "00FF");
        assert_eq!(c.format(c.value(), Base::Dec, true), "255");
        assert_eq!(c.format(c.value(), Base::Oct, true), "377");
        assert_eq!(c.format(c.value(), Base::Bin, true), "0000 0000 1111 1111");
        assert_eq!(c.literal(Base::Hex), "$00FF");
        assert_eq!(c.literal(Base::Bin), "%0000000011111111");
    }

    #[test]
    fn operations_across_bases() {
        let mut c = Calc::default();
        typed(&mut c, "D000"); // hexadecimal
        c.binary(BinOp::Add);
        c.set_base(Base::Dec);
        typed(&mut c, "32");
        c.equals();
        assert_eq!(c.value(), 0xD020);
        c.binary(BinOp::And);
        c.set_base(Base::Bin);
        typed(&mut c, "11110000");
        c.equals();
        assert_eq!(c.value(), 0x20);
    }

    #[test]
    fn chaining_and_changing_operator() {
        let mut c = Calc::default();
        c.set_base(Base::Dec);
        typed(&mut c, "2");
        c.binary(BinOp::Add);
        typed(&mut c, "3");
        c.binary(BinOp::Mul); // computes 2 + 3
        assert_eq!(c.value(), 5);
        c.binary(BinOp::Sub); // replaces × with −
        typed(&mut c, "1");
        c.equals();
        assert_eq!(c.value(), 4);
        // A digit after "=" starts a new value.
        typed(&mut c, "7");
        assert_eq!(c.value(), 7);
    }

    #[test]
    fn input_limited_to_the_word() {
        let mut c = Calc::default();
        c.set_bits(8);
        typed(&mut c, "FF");
        assert!(!c.digit(0));
        assert_eq!(c.value(), 0xFF);
        c.clear_all();
        c.set_base(Base::Dec);
        c.set_signed(true);
        typed(&mut c, "12");
        assert!(!c.digit(8)); // 128 > 127
        typed(&mut c, "7");
        assert_eq!(c.value(), 127);
        // Binary and octal refuse digits outside the base.
        c.set_base(Base::Bin);
        assert!(!c.digit(2));
    }

    #[test]
    fn overflow_and_twos_complement() {
        let mut c = Calc::default();
        c.set_bits(8);
        typed(&mut c, "FF");
        c.binary(BinOp::Add);
        typed(&mut c, "1");
        c.equals();
        assert_eq!(c.value(), 0);
        assert!(c.overflow);

        c.clear_all();
        c.set_signed(true);
        typed(&mut c, "1");
        c.unary(UnOp::Neg);
        assert_eq!(c.value(), 0xFF);
        assert_eq!(c.format(c.value(), Base::Dec, true), "-1");
        assert!(!c.overflow);
        // −128 has no opposite on 8 bits.
        c.set_value(0x80);
        c.unary(UnOp::Neg);
        assert!(c.overflow);
    }

    #[test]
    fn signed_division_and_by_zero() {
        let mut c = Calc::default();
        c.set_bits(8);
        c.set_signed(true);
        c.set_value(0xF9); // -7
        c.binary(BinOp::Div);
        typed(&mut c, "2");
        c.equals();
        assert_eq!(c.format(c.value(), Base::Dec, false), "-3");
        c.binary(BinOp::Div);
        typed(&mut c, "0");
        assert!(!c.equals());
        assert!(c.error.is_some());
        assert!(c.pending().is_some());
    }

    #[test]
    fn shifts_and_rotations() {
        let mut c = Calc::default();
        c.set_bits(8);
        c.set_value(0x81);
        c.unary(UnOp::Shl);
        assert_eq!((c.value(), c.carry), (0x02, true));
        c.set_value(0x81);
        c.unary(UnOp::Rol);
        assert_eq!((c.value(), c.carry), (0x03, true));
        c.set_value(0x81);
        c.unary(UnOp::Ror);
        assert_eq!((c.value(), c.carry), (0xC0, true));
        c.set_value(0x80);
        c.unary(UnOp::Shr);
        assert_eq!(c.value(), 0x40);
        c.set_signed(true);
        c.set_value(0x80);
        c.unary(UnOp::Shr);
        assert_eq!(c.value(), 0xC0);
        c.unary(UnOp::Not);
        assert_eq!(c.value(), 0x3F);
    }

    #[test]
    fn word_size() {
        let mut c = Calc::default();
        c.set_bits(64);
        c.set_value(u64::MAX);
        assert_eq!(c.format(c.value(), Base::Hex, false), "FFFFFFFFFFFFFFFF");
        c.set_bits(16);
        assert_eq!(c.value(), 0xFFFF);
        c.toggle_bit(15);
        assert_eq!(c.value(), 0x7FFF);
    }

    #[test]
    fn pasted_numbers() {
        assert_eq!(parse_number("$d020", Base::Dec), Some(0xD020));
        assert_eq!(parse_number("0x1F", Base::Dec), Some(0x1F));
        assert_eq!(parse_number("%1010_0101", Base::Hex), Some(0xA5));
        assert_eq!(parse_number("0b11", Base::Hex), Some(3));
        assert_eq!(parse_number("&17", Base::Hex), Some(15));
        assert_eq!(parse_number("#10", Base::Hex), Some(10));
        assert_eq!(parse_number("-5", Base::Dec), Some(-5));
        assert_eq!(parse_number("ff", Base::Hex), Some(255));
        assert_eq!(parse_number("ff", Base::Dec), None);
        let mut c = Calc::default();
        c.set_bits(8);
        paste(&mut c, "-1");
        assert_eq!(c.value(), 0xFF);
    }
}
