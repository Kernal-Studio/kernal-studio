//! C64 joysticks: settings, mixing of the sources and PC gamepads.
//!
//! Three sources can drive a C64 joystick:
//!
//! - the **PC keyboard**, when the C64 screen has the keyboard: five
//!   configurable keys (the arrows and right Ctrl by default,
//!   right Option on macOS);
//! - the **on-screen joystick** (🕹 Joystick panel), with the mouse;
//! - the **PC gamepads** (USB, Bluetooth…), read by `gilrs`: D-pad, left
//!   stick, face buttons and triggers for fire by default; each action can be
//!   given other controls ([`PadMapping`]).
//!
//! Each port has its own on-screen joystick, and one PC input at most
//! ([`Input`]): the keys or a gamepad, never both, and never the same one on
//! both ports.

use c64_i18n::{tr, tr_noop};
use egui::Key;
use gilrs::{Axis as PadAxis, Button as PadButton};
use std::collections::{BTreeSet, HashMap};

pub const UP: u8 = 0x01;
pub const DOWN: u8 = 0x02;
pub const LEFT: u8 = 0x04;
pub const RIGHT: u8 = 0x08;
pub const FIRE: u8 = 0x10;
/// Second fire button ([`JoystickSettings::second_button`]). Not a line of the
/// joystick: it pulls POTX of its port ([`PointerDevices::update`]).
pub const FIRE2: u8 = 0x20;

/// The six actions of a joystick, in bit order. The names are marked for
/// translation: show them with `c64_i18n::translate`.
pub const ACTIONS: [(u8, &str); 6] = [
    (UP, tr_noop!("Up")),
    (DOWN, tr_noop!("Down")),
    (LEFT, tr_noop!("Left")),
    (RIGHT, tr_noop!("Right")),
    (FIRE, tr_noop!("Fire")),
    (FIRE2, tr_noop!("Second button")),
];

/// Keys of the `[joystick]` section of `c64.toml`, in the order of
/// [`ACTIONS`].
pub const KEY_NAMES: [&str; 6] = ["up", "down", "left", "right", "fire", "fire2"];

/// The same for the controls of the PC gamepads.
pub const PAD_KEY_NAMES: [&str; 6] = [
    "gamepad_up",
    "gamepad_down",
    "gamepad_left",
    "gamepad_right",
    "gamepad_fire",
    "gamepad_fire2",
];

/// Fire: right Ctrl, which most Mac keyboards do not have.
const DEFAULT_FIRE: Key = if cfg!(target_os = "macos") {
    Key::AltRight
} else {
    Key::ControlRight
};

pub const DEFAULT_KEYS: [Key; 6] = [
    Key::ArrowUp,
    Key::ArrowDown,
    Key::ArrowLeft,
    Key::ArrowRight,
    DEFAULT_FIRE,
    Key::ShiftRight,
];

/// What is plugged into a control port (decision 0016).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Device {
    #[default]
    Joystick,
    /// 1351 mouse, proportional mode, driven by the PC mouse over the screen.
    Mouse,
    /// Paddles: the first one follows the PC mouse over the screen.
    Paddles,
    /// Light pen, on port 1 only: the PC mouse over the screen is the pen,
    /// its left button the pen's button (decision 0016).
    LightPen,
    None,
}

impl Device {
    pub const ALL: [Device; 5] = [
        Device::Joystick,
        Device::Mouse,
        Device::Paddles,
        Device::LightPen,
        Device::None,
    ];

    /// Can it be plugged into this port (1 or 2)? The VIC-II light pen
    /// input is wired to port 1 only.
    pub fn fits(self, port: u8) -> bool {
        self != Device::LightPen || port == 1
    }

    /// Does it work on this machine? Mice and paddles are read by the SID,
    /// the light pen by the VIC-II: a C16 or Plus/4 only has joysticks.
    pub fn exists_on(self, machine: c64_core::Machine) -> bool {
        matches!(self, Device::Joystick | Device::None) || !machine.has_ted()
    }

    /// Name in `c64.toml`.
    pub fn key(self) -> &'static str {
        match self {
            Device::Joystick => "joystick",
            Device::Mouse => "mouse",
            Device::Paddles => "paddles",
            Device::LightPen => "lightpen",
            Device::None => "none",
        }
    }

    pub fn from_key(key: &str) -> Option<Device> {
        Self::ALL.into_iter().find(|d| d.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            Device::Joystick => tr!("Joystick"),
            Device::Mouse => tr!("1351 mouse"),
            Device::Paddles => tr!("Paddles"),
            Device::LightPen => tr!("Light pen"),
            Device::None => tr!("Nothing"),
        }
    }

    /// Driven by the PC mouse over the C64 screen.
    pub fn uses_pointer(self) -> bool {
        matches!(self, Device::Mouse | Device::Paddles | Device::LightPen)
    }
}

/// Autofire rates, in shots a second.
pub const AUTOFIRE_RATES: std::ops::RangeInclusive<u8> = 2..=20;
pub const DEFAULT_AUTOFIRE_RATE: u8 = 10;

/// What drives the joystick of a port, besides the on-screen one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// On-screen joystick only.
    None,
    /// Joystick keys of the PC keyboard.
    Keys,
    /// PC gamepad, by its place in the list of gamepads (0 = the first one).
    Gamepad(u8),
}

impl Input {
    /// Choices of the Joystick panel; the gamepads are offered even when they
    /// are not connected.
    pub const ALL: [Input; 4] = [
        Input::Keys,
        Input::Gamepad(0),
        Input::Gamepad(1),
        Input::None,
    ];

    /// Name in `c64.toml`.
    pub fn key(self) -> &'static str {
        match self {
            Input::None => "none",
            Input::Keys => "keys",
            Input::Gamepad(0) => "gamepad1",
            Input::Gamepad(_) => "gamepad2",
        }
    }

    pub fn from_key(key: &str) -> Option<Input> {
        Self::ALL.into_iter().find(|i| i.key() == key)
    }
}

/// Joystick settings (`[joystick]` section).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoystickSettings {
    /// What drives the joystick of ports 1 and 2. Without [`Input::Keys`],
    /// the arrows stay the cursor keys.
    pub inputs: [Input; 2],
    /// PC keys: up, down, left, right, fire, second button.
    pub keys: [Key; 6],
    /// Controls of the PC gamepads, the same for all of them.
    pub pad: PadMapping,
    /// Devices on ports 1 and 2.
    pub devices: [Device; 2],
    /// Autofire of the joysticks on ports 1 and 2: fire held = repeated
    /// shots.
    pub autofire: [bool; 2],
    /// The joysticks on ports 1 and 2 have a second fire button.
    pub second_button: [bool; 2],
    /// Shots a second, in [`AUTOFIRE_RATES`].
    pub autofire_rate: u8,
}

impl Default for JoystickSettings {
    fn default() -> Self {
        Self {
            // Port 2, that of most games, works without a gamepad.
            inputs: [Input::Gamepad(0), Input::Keys],
            keys: DEFAULT_KEYS,
            pad: PadMapping::default(),
            devices: [Device::Joystick; 2],
            autofire: [false; 2],
            second_button: [false; 2],
            autofire_rate: DEFAULT_AUTOFIRE_RATE,
        }
    }
}

impl JoystickSettings {
    /// Port driven by the joystick keys (1 or 2).
    pub fn keys_port(&self) -> Option<u8> {
        let i = self.inputs.iter().position(|&i| i == Input::Keys)?;
        Some(i as u8 + 1)
    }

    /// Keys taken from the C64 keyboard, in the order of [`ACTIONS`]: none
    /// when the port they drive does not hold a joystick, and not that of the
    /// second button when the joystick has none.
    pub fn active_keys(&self) -> Option<&[Key]> {
        let i = self.keys_port()? as usize - 1;
        let actions = if self.second_button[i] { 6 } else { 5 };
        (self.devices[i] == Device::Joystick).then(|| &self.keys[..actions])
    }

    /// Corrects what a settings file may ask for and the panel does not
    /// offer: a device on a port it does not fit, one input on both ports.
    pub fn check_ports(&mut self) {
        for (i, device) in self.devices.iter_mut().enumerate() {
            if !device.fits(i as u8 + 1) {
                *device = Device::default();
            }
        }
        if self.inputs[0] == self.inputs[1] {
            self.inputs[0] = Input::None;
        }
    }

    /// Chooses the input of a port (0 or 1). If the other port had it, the
    /// two ports swap theirs.
    pub fn set_input(&mut self, port: usize, input: Input) {
        let before = std::mem::replace(&mut self.inputs[port], input);
        let other = &mut self.inputs[1 - port];
        if input != Input::None && *other == input {
            *other = before;
        }
    }

    /// Gives the joystick keys to a port (1 or 2), or to none.
    pub fn set_keys_port(&mut self, port: Option<u8>) {
        if let Some(p) = port {
            self.set_input(p as usize - 1, Input::Keys);
        } else if let Some(p) = self.keys_port() {
            self.set_input(p as usize - 1, Input::None);
        }
    }
}

/// Control of a PC gamepad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PadInput {
    Button(PadButton),
    /// Direction of a stick: axis, and `true` for up or right.
    Stick(PadAxis, bool),
    /// Button that `gilrs` does not recognize (many USB joysticks), by its
    /// system code. The code depends on the operating system.
    Raw(u32),
}

/// Recognized controls: name in `c64.toml` and name for the user (marked for
/// translation). The buttons are named by their position, as the letters
/// change from one brand to another.
#[rustfmt::skip]
pub const PAD_INPUTS: [(PadInput, &str, &str); 27] = {
    use gilrs::{Axis::*, Button::*};
    use PadInput::{Button, Stick};
    [
        (Button(DPadUp), "DPadUp", tr_noop!("D-pad up")),
        (Button(DPadDown), "DPadDown", tr_noop!("D-pad down")),
        (Button(DPadLeft), "DPadLeft", tr_noop!("D-pad left")),
        (Button(DPadRight), "DPadRight", tr_noop!("D-pad right")),
        (Stick(LeftStickY, true), "LeftStickUp", tr_noop!("Left stick up")),
        (Stick(LeftStickY, false), "LeftStickDown", tr_noop!("Left stick down")),
        (Stick(LeftStickX, false), "LeftStickLeft", tr_noop!("Left stick left")),
        (Stick(LeftStickX, true), "LeftStickRight", tr_noop!("Left stick right")),
        (Stick(RightStickY, true), "RightStickUp", tr_noop!("Right stick up")),
        (Stick(RightStickY, false), "RightStickDown", tr_noop!("Right stick down")),
        (Stick(RightStickX, false), "RightStickLeft", tr_noop!("Right stick left")),
        (Stick(RightStickX, true), "RightStickRight", tr_noop!("Right stick right")),
        (Button(South), "South", tr_noop!("Bottom button")),
        (Button(East), "East", tr_noop!("Right button")),
        (Button(West), "West", tr_noop!("Left button")),
        (Button(North), "North", tr_noop!("Top button")),
        (Button(C), "C", tr_noop!("Button C")),
        (Button(Z), "Z", tr_noop!("Button Z")),
        (Button(LeftTrigger), "LeftShoulder", tr_noop!("Left shoulder button")),
        (Button(RightTrigger), "RightShoulder", tr_noop!("Right shoulder button")),
        (Button(LeftTrigger2), "LeftTrigger", tr_noop!("Left trigger")),
        (Button(RightTrigger2), "RightTrigger", tr_noop!("Right trigger")),
        (Button(Select), "Select", tr_noop!("Select button")),
        (Button(Start), "Start", tr_noop!("Start button")),
        (Button(Mode), "Guide", tr_noop!("Guide button")),
        (Button(LeftThumb), "LeftStickClick", tr_noop!("Left stick click")),
        (Button(RightThumb), "RightStickClick", tr_noop!("Right stick click")),
    ]
};

/// Start of the name of an unrecognized button in `c64.toml`, before its code.
const RAW_PREFIX: &str = "Button";

impl PadInput {
    /// Name in `c64.toml`.
    pub fn name(self) -> String {
        match self {
            PadInput::Raw(code) => format!("{RAW_PREFIX}{code}"),
            _ => self.entry().map_or("", |e| e.1).to_owned(),
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        if let Some(code) = name.strip_prefix(RAW_PREFIX) {
            return code.parse().ok().map(PadInput::Raw);
        }
        PAD_INPUTS.iter().find(|e| e.1 == name).map(|e| e.0)
    }

    /// Name for the user.
    pub fn label(self) -> String {
        match self {
            // The upper half of the code is the kind of event.
            PadInput::Raw(code) => tr!("Button {n}", n = code & 0xFFFF),
            _ => self
                .entry()
                .map_or("", |e| c64_i18n::translate(e.2))
                .to_owned(),
        }
    }

    fn entry(self) -> Option<&'static (PadInput, &'static str, &'static str)> {
        PAD_INPUTS.iter().find(|e| e.0 == self)
    }
}

/// Controls of a PC gamepad for each action, in the order of [`ACTIONS`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PadMapping(pub [Vec<PadInput>; 6]);

impl Default for PadMapping {
    fn default() -> Self {
        use PadInput::{Button, Stick};
        use gilrs::{Axis::*, Button::*};
        Self([
            vec![Button(DPadUp), Stick(LeftStickY, true)],
            vec![Button(DPadDown), Stick(LeftStickY, false)],
            vec![Button(DPadLeft), Stick(LeftStickX, false)],
            vec![Button(DPadRight), Stick(LeftStickX, true)],
            [
                South,
                West,
                North,
                LeftTrigger,
                RightTrigger,
                LeftTrigger2,
                RightTrigger2,
            ]
            .map(Button)
            .to_vec(),
            // Fires like the others without a second button.
            vec![Button(East)],
        ])
    }
}

impl PadMapping {
    /// Joystick state for the controls held.
    pub fn bits(&self, held: &[PadInput]) -> u8 {
        self.0
            .iter()
            .zip(ACTIONS)
            .filter(|(inputs, _)| inputs.iter().any(|i| held.contains(i)))
            .fold(0, |bits, (_, (bit, _))| bits | bit)
    }

    /// Gives a control to an action, in place of its controls or in addition
    /// to them (`add`). Another action that had this control loses it.
    pub fn bind(&mut self, action: usize, input: PadInput, add: bool) {
        for inputs in &mut self.0 {
            inputs.retain(|i| *i != input);
        }
        if !add {
            self.0[action].clear();
        }
        self.0[action].push(input);
    }
}

pub fn port_label(port: Option<u8>) -> String {
    match port {
        None => tr!("none").into(),
        Some(n) => tr!("port {n}", n = n),
    }
}

/// Name of a key for the user.
pub fn key_label(key: Key) -> String {
    match key {
        Key::ArrowUp => tr!("Up arrow").into(),
        Key::ArrowDown => tr!("Down arrow").into(),
        Key::ArrowLeft => tr!("Left arrow").into(),
        Key::ArrowRight => tr!("Right arrow").into(),
        Key::ControlLeft => tr!("Left Ctrl").into(),
        Key::ControlRight => tr!("Right Ctrl").into(),
        Key::ShiftLeft => tr!("Left Shift").into(),
        Key::ShiftRight => tr!("Right Shift").into(),
        Key::AltLeft if cfg!(target_os = "macos") => tr!("Left Option").into(),
        Key::AltRight if cfg!(target_os = "macos") => tr!("Right Option").into(),
        Key::AltLeft => "Alt".into(),
        Key::AltRight => "Alt Gr".into(),
        Key::Space => tr!("Space").into(),
        Key::Enter => tr!("Enter").into(),
        Key::Tab => "Tab".into(),
        Key::Escape => tr!("Escape").into(),
        Key::Comma => ",".into(),
        Key::Quote => "'".into(),
        Key::Backspace => tr!("Backspace").into(),
        Key::Insert => tr!("Insert").into(),
        Key::Delete => tr!("Delete").into(),
        Key::Home => tr!("Home").into(),
        Key::End => tr!("End").into(),
        Key::PageUp => tr!("Page Up").into(),
        Key::PageDown => tr!("Page Down").into(),
        k => k.symbol_or_name().to_string(),
    }
}

/// Keys the C64 cannot receive or that the IDE keeps: Escape cancels the
/// capture of a key, F10 and F11 are for stepping, F12 for the IDE.
pub fn reserved_key(key: Key) -> bool {
    matches!(key, Key::Escape | Key::F10 | Key::F11 | Key::F12)
}

/// Problems of a key set: key reserved or used twice.
pub fn key_problems(keys: &[Key; 6]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, &k) in keys.iter().enumerate() {
        if reserved_key(k) {
            out.push(tr!("{key} is reserved for the IDE.", key = key_label(k)));
        }
        if keys[..i].contains(&k) {
            out.push(tr!("{key} is used twice.", key = key_label(k)));
        }
    }
    out
}

/// Adds up the sources and tells which ports changed.
#[derive(Debug, Default)]
pub struct Mixer {
    sent: [u8; 2],
    /// Time fire has been held since, per port (autofire).
    fire_since: [Option<f64>; 2],
}

/// State of the sources for one frame.
#[derive(Debug, Default, Clone, Copy)]
pub struct Sources<'a> {
    pub keyboard: u8,
    /// On-screen joysticks of ports 1 and 2.
    pub screen: [u8; 2],
    /// PC gamepads, in plug-in order.
    pub gamepads: &'a [u8],
    /// Left and right buttons of the PC mouse held over the C64 screen.
    pub pointer: [bool; 2],
    /// Fire of the on-screen paddles of ports 1 and 2.
    pub paddle_fire: [bool; 2],
}

impl Mixer {
    /// State of the two ports from the sources.
    pub fn combine(settings: &JoystickSettings, src: Sources) -> [u8; 2] {
        let mut ports = src.screen;
        for (bits, input) in ports.iter_mut().zip(settings.inputs) {
            *bits |= match input {
                Input::None => 0,
                Input::Keys => src.keyboard,
                Input::Gamepad(i) => src.gamepads.get(i as usize).copied().unwrap_or(0),
            };
        }
        // On a joystick with one button, the gamepad controls of the second
        // one fire too.
        for (bits, second) in ports.iter_mut().zip(settings.second_button) {
            if !second && *bits & FIRE2 != 0 {
                *bits = *bits & !FIRE2 | FIRE;
            }
        }
        // A mouse or paddles take the place of the joystick: their buttons
        // use the joystick lines.
        let [left, right] = src.pointer;
        for ((bits, device), paddle_fire) in
            ports.iter_mut().zip(settings.devices).zip(src.paddle_fire)
        {
            *bits = match device {
                Device::Joystick => *bits,
                Device::Mouse => (if left { FIRE } else { 0 }) | (if right { UP } else { 0 }),
                Device::Paddles => {
                    (if left || paddle_fire { LEFT } else { 0 }) | (if right { RIGHT } else { 0 })
                }
                // The pen's button is on the joystick up line.
                Device::LightPen => {
                    if left {
                        UP
                    } else {
                        0
                    }
                }
                Device::None => 0,
            };
        }
        ports
    }

    /// Autofire: fire held on a joystick is down for the first half of each
    /// period, up for the second half, from the moment it was pressed.
    fn autofire(&mut self, settings: &JoystickSettings, ports: &mut [u8; 2], now: f64) {
        for (((bits, since), device), autofire) in ports
            .iter_mut()
            .zip(&mut self.fire_since)
            .zip(settings.devices)
            .zip(settings.autofire)
        {
            if !autofire || device != Device::Joystick || *bits & FIRE == 0 {
                *since = None;
                continue;
            }
            let held = now - *since.get_or_insert(now);
            let rate = f64::from(
                settings
                    .autofire_rate
                    .clamp(*AUTOFIRE_RATES.start(), *AUTOFIRE_RATES.end()),
            );
            if (held * rate).fract() >= 0.5 {
                *bits &= !FIRE;
            }
        }
    }

    /// Autofire is repeating a shot: the frames must go on.
    pub fn autofiring(&self) -> bool {
        self.fire_since.iter().any(Option::is_some)
    }

    /// Ports to update: `(port, bits)` for those that changed; `now` in
    /// seconds, for the autofire.
    pub fn update(&mut self, settings: &JoystickSettings, src: Sources, now: f64) -> Vec<(u8, u8)> {
        let mut ports = Self::combine(settings, src);
        self.autofire(settings, &mut ports, now);
        let mut out = Vec::new();
        for (i, (&now, sent)) in ports.iter().zip(&mut self.sent).enumerate() {
            if now != *sent {
                *sent = now;
                out.push((i as u8 + 1, now));
            }
        }
        out
    }

    /// State sent to the emulator for a port (1 or 2).
    pub fn port_state(&self, port: u8) -> u8 {
        self.sent[(port.clamp(1, 2) - 1) as usize]
    }
}

/// The PC mouse over the C64 screen: position in C64 pixels (border
/// included) and size of the picture in C64 pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pointer {
    pub pos: egui::Pos2,
    pub size: egui::Vec2,
}

/// Potentiometers of the mouse and paddles, from the PC mouse.
#[derive(Debug)]
pub struct PointerDevices {
    /// Counters of the 1351 (X, Y), in C64 pixels; Y grows upwards.
    mouse: [f32; 2],
    /// Last position over the screen (None: the pointer was elsewhere).
    last: Option<egui::Pos2>,
    /// Paddle 1 of ports 1 and 2.
    paddle: [u8; 2],
    sent: [Option<[u8; 2]>; 2],
}

impl Default for PointerDevices {
    fn default() -> Self {
        Self {
            mouse: [0.0; 2],
            last: None,
            // Knob in the middle.
            paddle: [128; 2],
            sent: [None; 2],
        }
    }
}

impl PointerDevices {
    /// A new machine, with nothing plugged in: everything is sent again.
    pub fn forget_sent(&mut self) {
        self.sent = [None; 2];
    }

    /// Value of paddle 1 of a port (1 or 2), also turned by its on-screen
    /// paddle.
    pub fn paddle_mut(&mut self, port: u8) -> &mut u8 {
        &mut self.paddle[(port.clamp(1, 2) - 1) as usize]
    }

    /// Potentiometers of the ports that changed: `(port, pots)`; `second`:
    /// second button of the joysticks held.
    pub fn update(
        &mut self,
        devices: [Device; 2],
        second: [bool; 2],
        pointer: Option<Pointer>,
    ) -> Vec<(u8, Option<[u8; 2]>)> {
        if let Some(p) = pointer {
            if let Some(last) = self.last {
                let d = p.pos - last;
                self.mouse[0] += d.x;
                self.mouse[1] -= d.y;
            }
            let x = (p.pos.x / p.size.x.max(1.0)).clamp(0.0, 1.0);
            // Turned clockwise (to the right), a paddle reads lower.
            self.paddle = [(255.0 - x * 255.0).round() as u8; 2];
        }
        self.last = pointer.map(|p| p.pos);
        let mut out = Vec::new();
        for (i, device) in devices.into_iter().enumerate() {
            let pots = match device {
                Device::Mouse => Some(self.mouse.map(mouse_pot)),
                Device::Paddles => Some([self.paddle[i], 0xff]),
                // The button ties POTX to +5 V: the lowest value.
                Device::Joystick if second[i] => Some([0, 0xff]),
                Device::Joystick | Device::LightPen | Device::None => None,
            };
            if pots != self.sent[i] {
                self.sent[i] = pots;
                out.push((i as u8 + 1, pots));
            }
        }
        out
    }
}

/// Pixel of the C64 image (column, row) the light pen sees, for the PC
/// mouse over the screen; None outside the image.
pub fn light_pen_at(pointer: Pointer) -> Option<(usize, usize)> {
    let (x, y) = (pointer.pos.x.floor(), pointer.pos.y.floor());
    (x >= 0.0 && y >= 0.0 && x < pointer.size.x && y < pointer.size.y)
        .then_some((x as usize, y as usize))
}

/// Value a 1351 gives on POTX or POTY: bits 1-6 hold the counter (modulo 64).
fn mouse_pot(counter: f32) -> u8 {
    ((counter.floor() as i32 & 0x3f) << 1) as u8
}

/// A detected PC gamepad.
#[derive(Debug, Clone)]
pub struct PadInfo {
    pub name: String,
    /// Controls held.
    pub held: Vec<PadInput>,
    /// State of the C64 joystick it drives.
    pub bits: u8,
}

/// PC gamepads, read by `gilrs`.
pub struct Gamepads {
    gilrs: Result<gilrs::Gilrs, String>,
    pads: Vec<PadInfo>,
    /// Unrecognized buttons held, by gamepad: `gilrs` gives them only in its
    /// events.
    raw_held: HashMap<gilrs::GamepadId, BTreeSet<u32>>,
}

/// Stick tilt threshold for a direction.
const STICK_THRESHOLD: f32 = 0.5;

impl Gamepads {
    pub fn new() -> Self {
        Self {
            gilrs: gilrs::Gilrs::new()
                .map_err(|e| tr!("PC gamepads unavailable: {error}", error = e)),
            pads: Vec::new(),
            raw_held: HashMap::new(),
        }
    }

    /// Why the PC gamepads are not read.
    pub fn error(&self) -> Option<&str> {
        self.gilrs.as_ref().err().map(String::as_str)
    }

    /// Reads the pending events and the state of each connected gamepad.
    pub fn poll(&mut self, mapping: &PadMapping) -> &[PadInfo] {
        let Ok(gilrs) = &mut self.gilrs else {
            return &[];
        };
        while let Some(gilrs::Event { id, event, .. }) = gilrs.next_event() {
            use gilrs::EventType::*;
            match event {
                ButtonPressed(PadButton::Unknown, code) => {
                    self.raw_held.entry(id).or_default().insert(code.into_u32());
                }
                ButtonReleased(PadButton::Unknown, code) => {
                    if let Some(held) = self.raw_held.get_mut(&id) {
                        held.remove(&code.into_u32());
                    }
                }
                Connected | Disconnected => {
                    self.raw_held.remove(&id);
                }
                _ => {}
            }
        }
        self.pads = gilrs
            .gamepads()
            .filter(|(_, g)| g.is_connected() && looks_like_gamepad(g))
            .map(|(id, g)| {
                let mut held = held_inputs(&g);
                let raw = self.raw_held.get(&id).into_iter().flatten();
                held.extend(raw.map(|&code| PadInput::Raw(code)));
                PadInfo {
                    name: g.name().to_owned(),
                    bits: mapping.bits(&held),
                    held,
                }
            })
            .collect();
        &self.pads
    }

    pub fn pads(&self) -> &[PadInfo] {
        &self.pads
    }

    /// Controls held on any gamepad.
    pub fn held(&self) -> Vec<PadInput> {
        self.pads.iter().flat_map(|p| p.held.clone()).collect()
    }
}

impl Default for Gamepads {
    fn default() -> Self {
        Self::new()
    }
}

/// Rules out the side interfaces of keyboards and mice that the kernel
/// sometimes presents as gamepads ("… System Control" of a keyboard: a lone
/// button and axis). A gamepad has a main button, a stick or a D-pad.
fn looks_like_gamepad(g: &gilrs::Gamepad) -> bool {
    use gilrs::{Axis, Button};
    let name = g.name();
    let annex = ["System Control", "Consumer Control", "Keyboard", "Mouse"]
        .iter()
        .any(|s| name.ends_with(s));
    let has_controls = g.button_code(Button::South).is_some()
        || g.axis_code(Axis::LeftStickX).is_some()
        || g.button_code(Button::DPadUp).is_some()
        || g.axis_code(Axis::DPadX).is_some();
    !annex && has_controls
}

/// Controls of [`PAD_INPUTS`] held on a gamepad.
fn held_inputs(g: &gilrs::Gamepad) -> Vec<PadInput> {
    use gilrs::{Axis, Button};
    PAD_INPUTS
        .iter()
        .map(|(input, ..)| *input)
        .filter(|input| match *input {
            PadInput::Button(b) => {
                // Some drivers give the D-pad as two axes.
                let hat = match b {
                    Button::DPadUp => g.value(Axis::DPadY),
                    Button::DPadDown => -g.value(Axis::DPadY),
                    Button::DPadLeft => -g.value(Axis::DPadX),
                    Button::DPadRight => g.value(Axis::DPadX),
                    _ => 0.0,
                };
                g.is_pressed(b) || hat > STICK_THRESHOLD
            }
            PadInput::Stick(axis, true) => g.value(axis) > STICK_THRESHOLD,
            PadInput::Stick(axis, false) => g.value(axis) < -STICK_THRESHOLD,
            PadInput::Raw(_) => false,
        })
        .collect()
}

/// Waits for the next control pressed on a gamepad. The controls already
/// held when the wait starts count only once released.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PadCapture {
    /// Index of the action in [`ACTIONS`].
    pub action: usize,
    /// Add the control to those of the action instead of replacing them.
    pub add: bool,
    ignored: Vec<PadInput>,
}

impl PadCapture {
    pub fn new(action: usize, add: bool, held: Vec<PadInput>) -> Self {
        Self {
            action,
            add,
            ignored: held,
        }
    }

    /// The new control, from those held in this frame.
    pub fn update(&mut self, held: &[PadInput]) -> Option<PadInput> {
        self.ignored.retain(|i| held.contains(i));
        held.iter().find(|i| !self.ignored.contains(i)).copied()
    }
}

/// Place of an on-screen joystick or paddle: centered in the width of the
/// panel, as large as it allows up to a limit.
fn control_rect(ui: &mut egui::Ui, sense: egui::Sense) -> (egui::Rect, egui::Response) {
    let room = ui.available_width();
    let width = room.clamp(120.0, 360.0);
    let size = egui::vec2(width, width * 0.55);
    let (row, _) =
        ui.allocate_exact_size(egui::vec2(room.max(width), size.y), egui::Sense::hover());
    let rect = egui::Rect::from_center_size(row.center(), size);
    let response = ui.interact(rect, ui.scope_id().with("on-screen-control"), sense);
    (rect, response)
}

/// On-screen joystick, with the mouse: a fire button, the second one if
/// `second`, and the stick. `shown` is the state of the port (all sources) to
/// light the directions; returns the state produced by the mouse.
pub fn screen_joystick(
    ui: &mut egui::Ui,
    state: &mut ScreenJoystick,
    second: bool,
    shown: u8,
) -> u8 {
    use egui::{Color32, Sense, Stroke, Vec2, pos2, vec2};
    let (rect, _) = control_rect(ui, Sense::hover());
    let (width, height) = (rect.width(), rect.height());
    let painter = ui.painter_at(rect);

    // Stick, on the right of the button: square sensitive area around its
    // center.
    let center = pos2(rect.left() + width * 0.685, rect.center().y);
    let radius = height * 0.36;
    let stick_rect = egui::Rect::from_center_size(center, Vec2::splat(radius * 2.4));
    let stick = ui.interact(
        stick_rect,
        ui.scope_id().with("joystick-stick"),
        Sense::drag(),
    );
    let mut bits = 0;
    let mut knob = center;
    if stick.is_pointer_button_down_on()
        && let Some(p) = stick.interact_pointer_pos()
    {
        let d = p - center;
        let len = d.length();
        knob = center + if len > radius { d * (radius / len) } else { d };
        bits |= direction_bits(d, radius * 0.3);
    } else {
        // Without the mouse, the stick shows the port state (keyboard, PC gamepad).
        let mut d = Vec2::ZERO;
        if shown & UP != 0 {
            d.y -= 1.0;
        }
        if shown & DOWN != 0 {
            d.y += 1.0;
        }
        if shown & LEFT != 0 {
            d.x -= 1.0;
        }
        if shown & RIGHT != 0 {
            d.x += 1.0;
        }
        if d != Vec2::ZERO {
            knob = center + d.normalized() * radius * 0.8;
        }
    }
    let lit = shown | bits;

    // Direction arrows around the stick.
    painter.circle(
        center,
        radius * 1.05,
        Color32::from_gray(15),
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    for (bit, dir) in [
        (UP, vec2(0.0, -1.0)),
        (DOWN, vec2(0.0, 1.0)),
        (LEFT, vec2(-1.0, 0.0)),
        (RIGHT, vec2(1.0, 0.0)),
    ] {
        let tip = center + dir * radius * 1.0;
        let back = center + dir * radius * 0.72;
        let side = vec2(-dir.y, dir.x) * radius * 0.16;
        let color = if lit & bit != 0 {
            Color32::from_rgb(255, 200, 60)
        } else {
            Color32::from_gray(90)
        };
        painter.add(egui::Shape::convex_polygon(
            vec![tip, back + side, back - side],
            color,
            Stroke::NONE,
        ));
    }
    // Shaft and ball.
    painter.line_segment(
        [center, knob],
        Stroke::new(radius * 0.16, Color32::from_gray(30)),
    );
    painter.circle_filled(center, radius * 0.18, Color32::from_gray(50));
    painter.circle_filled(knob, radius * 0.32, Color32::from_rgb(200, 30, 30));
    painter.circle_filled(
        knob + vec2(-radius * 0.1, -radius * 0.1),
        radius * 0.1,
        Color32::from_rgba_unmultiplied(255, 255, 255, 90),
    );

    let x = rect.left() + width * 0.2;
    let y = rect.center().y;
    if second {
        let buttons = [
            (FIRE, y + height * 0.2, tr!("FIRE"), &mut state.fire_locked),
            (FIRE2, y - height * 0.2, "2", &mut state.fire2_locked),
        ];
        for (bit, y, label, locked) in buttons {
            bits |= fire_button(
                ui,
                &painter,
                pos2(x, y),
                height * 0.16,
                label,
                bit,
                locked,
                shown,
            );
        }
    } else {
        state.fire2_locked = false;
        let center = pos2(x, y);
        let locked = &mut state.fire_locked;
        bits |= fire_button(
            ui,
            &painter,
            center,
            height * 0.17,
            tr!("FIRE"),
            FIRE,
            locked,
            shown,
        );
    }
    stick.on_hover_text(tr!("Drag to tilt the stick (eight directions)."));
    bits
}

/// Button of the on-screen joystick: held while the mouse button is down, or
/// locked by a right click. Returns `bit` when it is held.
#[expect(clippy::too_many_arguments)]
fn fire_button(
    ui: &egui::Ui,
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    label: &str,
    bit: u8,
    locked: &mut bool,
    shown: u8,
) -> u8 {
    use egui::{Color32, Sense, Stroke, Vec2, vec2};
    let r = ui.interact(
        egui::Rect::from_center_size(center, Vec2::splat(radius * 2.0)),
        ui.scope_id().with(("joystick-fire", bit)),
        Sense::click(),
    );
    if r.secondary_clicked() {
        *locked = !*locked;
    }
    let held = r.is_pointer_button_down_on() || *locked;
    r.on_hover_text(tr!("Hold the button: fire. Right click: lock fire."));
    let (color, offset) = if held || shown & bit != 0 {
        (Color32::from_rgb(255, 90, 60), vec2(0.0, 2.0))
    } else {
        (Color32::from_rgb(170, 25, 25), Vec2::ZERO)
    };
    let c = center + offset;
    painter.circle_filled(center + vec2(0.0, 3.0), radius, Color32::from_gray(10));
    painter.circle_filled(c, radius, color);
    if *locked {
        painter.circle_stroke(
            c,
            radius + 3.0,
            Stroke::new(2.0, Color32::from_rgb(255, 200, 60)),
        );
    }
    painter.text(
        c,
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(radius * 0.5),
        Color32::WHITE,
    );
    if held { bit } else { 0 }
}

/// Directions of a stick movement; nothing below `dead`. The diagonals
/// cover a 45° sector like the straight directions.
pub fn direction_bits(d: egui::Vec2, dead: f32) -> u8 {
    if d.length() < dead {
        return 0;
    }
    // 45° sectors: an axis is kept if the angle with it is < 67.5°.
    let tan = (67.5f32).to_radians().tan();
    let mut bits = 0;
    if d.y < 0.0 && d.x.abs() < -d.y * tan {
        bits |= UP;
    }
    if d.y > 0.0 && d.x.abs() < d.y * tan {
        bits |= DOWN;
    }
    if d.x < 0.0 && d.y.abs() < -d.x * tan {
        bits |= LEFT;
    }
    if d.x > 0.0 && d.y.abs() < d.x * tan {
        bits |= RIGHT;
    }
    bits
}

/// State kept from one frame to the next by the on-screen joystick.
#[derive(Debug, Default)]
pub struct ScreenJoystick {
    pub fire_locked: bool,
    pub fire2_locked: bool,
}

/// State of the on-screen paddle (decision 0016).
#[derive(Debug, Default)]
pub struct ScreenPaddle {
    /// The pointer drives the knob: hidden, held in the window, every
    /// horizontal motion turns the knob and a click fires.
    pub locked: bool,
    /// Motion not yet turned into a step of the knob.
    remainder: f32,
}

/// Knob steps for one unit of pointer motion.
const PADDLE_SENSITIVITY: f32 = 0.5;

/// Turns a paddle by a horizontal motion: to the right (clockwise) its
/// value goes down, as the resistance does.
pub fn turn_paddle(value: u8, dx: f32, remainder: &mut f32) -> u8 {
    let total = *remainder - dx * PADDLE_SENSITIVITY;
    let steps = total.trunc();
    *remainder = total - steps;
    let turned = (f32::from(value) + steps).clamp(0.0, 255.0);
    if turned == 0.0 || turned == 255.0 {
        *remainder = 0.0;
    }
    turned as u8
}

/// Holds the pointer for the paddle, or gives it back.
fn grab_pointer(ctx: &egui::Context, on: bool) {
    use egui::{CursorGrab, ViewportCommand, ViewportId};
    // A locked pointer stays put on macOS and Wayland; elsewhere it is kept
    // in the window, and the raw motion turns the knob anyway.
    let grab = match (on, cfg!(target_os = "macos")) {
        (false, _) => CursorGrab::None,
        (true, true) => CursorGrab::Locked,
        (true, false) => CursorGrab::Confined,
    };
    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::CursorGrab(grab));
    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::CursorVisible(!on));
}

impl ScreenPaddle {
    /// Gives the pointer back (panel closed, paddles unplugged).
    pub fn unlock(&mut self, ctx: &egui::Context) {
        if self.locked {
            self.locked = false;
            grab_pointer(ctx, false);
        }
    }
}

/// On-screen paddle: a fire button and a big knob. A drag turns the knob; a
/// double click locks the pointer on the paddle (horizontal motion turns the
/// knob, a click fires) until another double click, Escape or leaving the
/// window. Returns whether fire is held.
pub fn screen_paddle(
    ui: &mut egui::Ui,
    state: &mut ScreenPaddle,
    value: &mut u8,
    fire_shown: bool,
) -> bool {
    use egui::{Color32, Sense, Stroke, Vec2, pos2, vec2};
    let ctx = ui.ctx().clone();
    let (rect, base) = control_rect(ui, Sense::click());
    let (width, height) = (rect.width(), rect.height());
    let painter = ui.painter_at(rect);
    let accent = ui.visuals().selection.bg_fill;

    let center = pos2(rect.left() + width * 0.65, rect.center().y);
    let radius = height * 0.36;
    let knob_rect = egui::Rect::from_center_size(center, Vec2::splat(radius * 2.3));
    let knob = ui.interact(
        knob_rect,
        ui.scope_id().with("paddle-knob"),
        Sense::click_and_drag(),
    );
    let fire_radius = height * 0.17;
    let fire_center = pos2(rect.left() + width * 0.2, rect.center().y);
    let fire_rect = egui::Rect::from_center_size(fire_center, Vec2::splat(fire_radius * 2.0));
    let fire_button = ui.interact(fire_rect, ui.scope_id().with("paddle-fire"), Sense::click());

    let mut fire;
    if state.locked {
        // Over the whole window: the clicks go to the paddle, nowhere else.
        let screen = ctx.content_rect();
        let overlay = egui::Area::new(ui.scope_id().with("paddle-lock"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(&ctx, |ui| {
                ui.allocate_exact_size(screen.size(), Sense::click_and_drag())
                    .1
            })
            .inner;
        let (motion, escape, focused) = ui.input(|i| {
            (
                i.pointer.motion().unwrap_or(i.pointer.delta()),
                i.key_pressed(egui::Key::Escape),
                i.focused,
            )
        });
        *value = turn_paddle(*value, motion.x, &mut state.remainder);
        fire = overlay.is_pointer_button_down_on();
        if overlay.double_clicked() || escape || !focused {
            state.unlock(&ctx);
            fire = false;
        }
        ctx.request_repaint();
    } else {
        if knob.dragged() {
            *value = turn_paddle(*value, knob.drag_delta().x, &mut state.remainder);
        }
        fire = fire_button.is_pointer_button_down_on();
        if base.double_clicked() || knob.double_clicked() {
            state.locked = true;
            state.remainder = 0.0;
            grab_pointer(&ctx, true);
        }
    }

    // Ring in the accent colour while it holds the pointer.
    if state.locked {
        painter.circle_stroke(center, radius * 1.32, Stroke::new(3.0, accent));
    }

    // Knob: scale around it, ridged cap, pointer line. 255 (left stop) is
    // at -135°, 0 (right stop) at +135°.
    let angle_of = |v: f32| ((255.0 - v) / 255.0 * 270.0 - 135.0).to_radians();
    let dir = |a: f32| vec2(a.sin(), -a.cos());
    for step in 0..=10 {
        let d = dir(angle_of(step as f32 * 25.5));
        painter.line_segment(
            [center + d * radius * 1.08, center + d * radius * 1.22],
            Stroke::new(2.0, Color32::from_gray(120)),
        );
    }
    painter.circle_filled(center + vec2(0.0, 3.0), radius, Color32::from_gray(10));
    painter.circle_filled(center, radius, Color32::from_gray(45));
    for ridge in 0..24 {
        let d = dir(ridge as f32 * std::f32::consts::TAU / 24.0);
        painter.line_segment(
            [center + d * radius * 0.86, center + d * radius * 0.98],
            Stroke::new(2.0, Color32::from_gray(30)),
        );
    }
    painter.circle_filled(center, radius * 0.8, Color32::from_gray(60));
    let d = dir(angle_of(f32::from(*value)));
    painter.line_segment(
        [center + d * radius * 0.2, center + d * radius * 0.78],
        Stroke::new(radius * 0.1, Color32::from_rgb(240, 240, 230)),
    );
    painter.text(
        center + vec2(0.0, radius * 0.45),
        egui::Align2::CENTER_CENTER,
        format!("{:3}", *value),
        egui::FontId::monospace(radius * 0.22),
        Color32::from_gray(200),
    );

    // Fire button, as on the joystick.
    let fire_on = fire || fire_shown;
    let (fire_color, offset) = if fire_on {
        (Color32::from_rgb(255, 90, 60), vec2(0.0, 2.0))
    } else {
        (Color32::from_rgb(170, 25, 25), Vec2::ZERO)
    };
    let c = fire_center + offset;
    painter.circle_filled(
        fire_center + vec2(0.0, 3.0),
        fire_radius,
        Color32::from_gray(10),
    );
    painter.circle_filled(c, fire_radius, fire_color);
    painter.text(
        c,
        egui::Align2::CENTER_CENTER,
        tr!("FIRE"),
        egui::FontId::proportional(fire_radius * 0.5),
        Color32::WHITE,
    );
    if state.locked {
        ui.label(
            egui::RichText::new(tr!(
                "Paddle controlled by the mouse. Click: fire. Double click or Escape: release \
                 the mouse."
            ))
            .color(accent),
        );
    } else {
        fire_button.on_hover_text(tr!("Hold the button: fire."));
        knob.on_hover_text(tr!(
            "Drag left or right to turn the knob. Double click: control the paddle with the \
             mouse."
        ));
        base.on_hover_text(tr!("Double click: control the paddle with the mouse."));
    }
    fire
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_add_up_on_their_ports() {
        let s = JoystickSettings::default(); // first gamepad, keys
        let src = Sources {
            keyboard: UP,
            screen: [0, FIRE],
            gamepads: &[LEFT, RIGHT],
            pointer: [false; 2],
            paddle_fire: [false; 2],
        };
        assert_eq!(Mixer::combine(&s, src), [LEFT, UP | FIRE]);
        let s = JoystickSettings {
            inputs: [Input::None, Input::Gamepad(1)],
            ..s
        };
        // One input per port; each on-screen joystick stays on its own port.
        assert_eq!(Mixer::combine(&s, src), [0, RIGHT | FIRE]);
        // A mouse on port 1, paddles on port 2: the joysticks are unplugged.
        let s = JoystickSettings {
            devices: [Device::Mouse, Device::Paddles],
            ..JoystickSettings::default()
        };
        let src = Sources {
            pointer: [true, true],
            ..src
        };
        assert_eq!(Mixer::combine(&s, src), [FIRE | UP, LEFT | RIGHT]);
    }

    #[test]
    fn an_input_drives_one_port() {
        use Input::{Gamepad, Keys};
        let mut s = JoystickSettings::default();
        s.set_input(0, Keys);
        assert_eq!(s.inputs, [Keys, Gamepad(0)], "swapped");
        s.set_input(1, Input::None);
        s.set_input(0, Input::None);
        assert_eq!(s.inputs, [Input::None; 2]);
        s.set_input(0, Gamepad(1));
        s.set_input(1, Gamepad(1));
        assert_eq!(s.inputs, [Input::None, Gamepad(1)]);
        s.set_keys_port(Some(1));
        assert_eq!(s.inputs, [Keys, Gamepad(1)]);
        s.set_keys_port(None);
        assert_eq!(s.inputs, [Input::None, Gamepad(1)]);
        for i in Input::ALL {
            assert_eq!(Input::from_key(i.key()), Some(i));
        }
    }

    #[test]
    fn keys_are_free_without_a_joystick_on_their_port() {
        let mut s = JoystickSettings::default(); // keys on port 2
        assert_eq!(s.active_keys(), Some(&DEFAULT_KEYS[..5]));
        s.devices[1] = Device::Mouse;
        assert_eq!(s.active_keys(), None);
        s.set_keys_port(Some(1));
        assert_eq!(s.active_keys(), Some(&DEFAULT_KEYS[..5]));
        s.set_keys_port(None);
        assert_eq!(s.active_keys(), None);
    }

    #[test]
    fn autofire_repeats_fire_at_its_rate() {
        // Autofire on port 2 only; the on-screen joystick of port 1 fires too.
        let s = JoystickSettings {
            autofire: [false, true],
            autofire_rate: 10,
            ..JoystickSettings::default()
        };
        let mut m = Mixer::default();
        let fire = |f| Sources {
            keyboard: if f { FIRE | UP } else { 0 },
            screen: [if f { FIRE } else { 0 }, 0],
            ..Default::default()
        };
        assert_eq!(
            Mixer::default().update(&s, fire(true), 1.06),
            [(1, FIRE), (2, FIRE | UP)]
        );
        assert_eq!(m.update(&s, fire(true), 1.0), [(1, FIRE), (2, FIRE | UP)]);
        assert!(m.autofiring());
        assert_eq!(m.update(&s, fire(true), 1.06), [(2, UP)], "second half");
        assert_eq!(
            m.update(&s, fire(true), 1.11),
            [(2, FIRE | UP)],
            "next shot"
        );
        assert_eq!(m.update(&s, fire(false), 1.12), [(1, 0), (2, 0)]);
        assert!(!m.autofiring());
        // Pressed again: fires at once.
        assert_eq!(m.update(&s, fire(true), 1.16), [(1, FIRE), (2, FIRE | UP)]);
    }

    #[test]
    fn light_pen_on_port_1() {
        assert!(Device::LightPen.fits(1) && !Device::LightPen.fits(2));
        assert_eq!(Device::from_key("lightpen"), Some(Device::LightPen));
        let s = JoystickSettings {
            devices: [Device::LightPen, Device::Joystick],
            ..Default::default()
        };
        let src = |left| Sources {
            pointer: [left, true],
            ..Default::default()
        };
        // The pen's button is joystick up; the right button does nothing.
        assert_eq!(Mixer::combine(&s, src(true)), [UP, 0]);
        assert_eq!(Mixer::combine(&s, src(false)), [0, 0]);
        let p = |x, y| Pointer {
            pos: egui::pos2(x, y),
            size: egui::vec2(384.0, 272.0),
        };
        assert_eq!(light_pen_at(p(200.7, 84.2)), Some((200, 84)));
        assert_eq!(light_pen_at(p(384.0, 10.0)), None);
        assert_eq!(light_pen_at(p(-0.5, 10.0)), None);
    }

    #[test]
    fn paddle_knob_turns_with_the_motion() {
        let mut rem = 0.0;
        // To the right, the value goes down; half a step per unit of motion.
        assert_eq!(turn_paddle(128, 10.0, &mut rem), 123);
        assert_eq!(turn_paddle(123, 1.0, &mut rem), 123, "half a step kept");
        assert_eq!(turn_paddle(123, 1.0, &mut rem), 122);
        assert_eq!(turn_paddle(122, -4.0, &mut rem), 124);
        // Stops at both ends, without storing motion past them.
        assert_eq!(turn_paddle(2, 100.0, &mut rem), 0);
        assert_eq!(turn_paddle(0, -2.0, &mut rem), 1);
        assert_eq!(turn_paddle(250, -100.0, &mut rem), 255);
    }

    #[test]
    fn mouse_and_paddles_follow_the_pointer() {
        let mut d = PointerDevices::default();
        let devices = [Device::Mouse, Device::Paddles];
        let at = |x, y| {
            Some(Pointer {
                pos: egui::pos2(x, y),
                size: egui::vec2(400.0, 300.0),
            })
        };
        assert_eq!(
            d.update(devices, [false; 2], at(0.0, 0.0)),
            [(1, Some([0, 0])), (2, Some([255, 0xff]))]
        );
        // Right 3 pixels and up 2: X +3, Y +2 (bits 1-6).
        assert_eq!(
            d.update(devices, [false; 2], at(3.0, -2.0)),
            [(1, Some([6, 4])), (2, Some([253, 0xff]))]
        );
        // Off the screen: nothing moves; back elsewhere: no jump.
        assert!(d.update(devices, [false; 2], None).is_empty());
        assert_eq!(
            d.update(devices, [false; 2], at(400.0, 10.0)),
            [(2, Some([0, 0xff]))]
        );
        // Left 4 pixels: the counter wraps around modulo 64.
        assert_eq!(
            d.update(devices, [false; 2], at(396.0, 10.0))[0],
            (1, Some([((64 - 1) << 1) as u8, 4]))
        );
        // Unplugged.
        assert_eq!(
            d.update([Device::Joystick, Device::None], [false; 2], None),
            [(1, None), (2, None)]
        );
    }

    #[test]
    fn second_button() {
        let mut s = JoystickSettings::default(); // first gamepad, keys
        let src = Sources {
            gamepads: &[FIRE2],
            keyboard: FIRE2,
            ..Default::default()
        };
        // One button: the control of the second one fires.
        assert_eq!(Mixer::combine(&s, src), [FIRE, FIRE]);
        s.second_button = [true, false];
        assert_eq!(Mixer::combine(&s, src), [FIRE2, FIRE]);
        // Its key is taken only by a joystick that has it.
        assert_eq!(s.active_keys(), Some(&DEFAULT_KEYS[..5]));
        s.second_button = [false, true];
        assert_eq!(s.active_keys(), Some(&DEFAULT_KEYS[..]));
        // A program reads it on POTX.
        let mut d = PointerDevices::default();
        let devices = [Device::Joystick; 2];
        assert_eq!(
            d.update(devices, [false, true], None),
            [(2, Some([0, 0xff]))]
        );
        assert!(d.update(devices, [false, true], None).is_empty());
        assert_eq!(d.update(devices, [false; 2], None), [(2, None)]);
    }

    #[test]
    fn mixer_sends_only_changes() {
        let s = JoystickSettings::default();
        let mut m = Mixer::default();
        let src = |k| Sources {
            keyboard: k,
            ..Default::default()
        };
        assert_eq!(m.update(&s, src(UP), 0.0), [(2, UP)]);
        assert!(m.update(&s, src(UP), 0.0).is_empty());
        assert_eq!(m.port_state(2), UP);
        // Port changed: the old one is released.
        let s1 = JoystickSettings {
            inputs: [Input::Keys, Input::None],
            ..s.clone()
        };
        assert_eq!(m.update(&s1, src(UP), 0.0), [(1, UP), (2, 0)]);
    }

    #[test]
    fn eight_directions() {
        use egui::vec2;
        assert_eq!(direction_bits(vec2(0.0, -10.0), 2.0), UP);
        assert_eq!(direction_bits(vec2(10.0, -10.0), 2.0), UP | RIGHT);
        assert_eq!(direction_bits(vec2(-10.0, 2.0), 2.0), LEFT);
        assert_eq!(direction_bits(vec2(-8.0, 9.0), 2.0), LEFT | DOWN);
        assert_eq!(direction_bits(vec2(1.0, 1.0), 2.0), 0, "dead zone");
    }

    #[test]
    fn gamepad_controls_drive_their_action() {
        use PadInput::*;
        let mut m = PadMapping::default();
        let (south, jump) = (Button(PadButton::South), Button(PadButton::North));
        assert_eq!(m.bits(&[]), 0);
        assert_eq!(
            m.bits(&[Stick(PadAxis::LeftStickX, false), south]),
            LEFT | FIRE
        );
        // Added to "up": it no longer fires, the D-pad stays.
        m.bind(0, jump, true);
        assert_eq!(m.bits(&[jump]), UP);
        assert_eq!(m.bits(&[Button(PadButton::DPadUp)]), UP);
        // Replaced: the other fire buttons are free.
        m.bind(4, Raw(0x1_0120), false);
        assert_eq!(m.bits(&[Raw(0x1_0120)]), FIRE);
        assert_eq!(m.bits(&[south]), 0);
    }

    #[test]
    fn gamepad_control_names_are_read_back() {
        for (input, name, _) in PAD_INPUTS {
            assert_eq!(input.name(), name);
            assert_eq!(PadInput::from_name(name), Some(input));
        }
        let raw = PadInput::Raw(0x1_0120);
        assert_eq!(PadInput::from_name(&raw.name()), Some(raw));
        assert_eq!(PadInput::from_name("Nothing"), None);
        assert_eq!(PadInput::from_name("ButtonX"), None);
    }

    #[test]
    fn capture_ignores_what_was_already_held() {
        let (a, b) = (
            PadInput::Button(PadButton::South),
            PadInput::Button(PadButton::East),
        );
        let mut c = PadCapture::new(4, false, vec![a]);
        assert_eq!(c.update(&[a]), None);
        assert_eq!(c.clone().update(&[a, b]), Some(b));
        assert_eq!(c.update(&[]), None);
        assert_eq!(c.update(&[a]), Some(a), "released, then pressed again");
    }

    #[test]
    fn duplicated_or_reserved_keys_are_reported() {
        assert!(key_problems(&DEFAULT_KEYS).is_empty());
        let mut keys = DEFAULT_KEYS;
        keys[4] = Key::ArrowUp;
        assert_eq!(key_problems(&keys).len(), 1);
        keys[4] = Key::F11;
        assert_eq!(key_problems(&keys).len(), 1);
    }
}
