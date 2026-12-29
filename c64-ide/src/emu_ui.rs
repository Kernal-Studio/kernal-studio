//! Emulator panels: 6510 CPU state and memory view.

mod full_screen;

use std::path::{Path, PathBuf};

use c64_core::Region;
use c64_core::cpu::flags;
use c64_core::memory::{CHAREN, HIRAM, LORAM};
use c64_docs::memory::{Bank, MemoryIndex};
use c64_i18n::tr;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId, RichText, Sense, Ui};

use crate::config::Config;
use crate::emulator::{AccessKind, Command, Emulator, PokeTarget, Register, Snapshot};
use crate::icons::Symbol;
use crate::memory_edit::{self, EditKey, MemoryEdit};
use crate::memory_zones::{self, RowZones, ZoneColors};
use crate::theme;
use crate::video::Format;

/// Extension of snapshot files.
pub const SNAPSHOT_EXT: &str = "c64snap";
/// Extension of VICE snapshots, also read and written (decision 0014).
pub const VSF_EXT: &str = "vsf";

/// How long a byte changed while running stays highlighted.
const CHANGE_FADE_SECS: f64 = 1.5;
const BYTES_PER_ROW: usize = 16;
const ROWS: usize = 0x10000 / BYTES_PER_ROW;
/// Characters before the text column of a memory row: address, bytes, gap.
const TEXT_START: usize = 6 + BYTES_PER_ROW * 3 + 1 + 1;

/// What the text column of the memory view shows (decision 0031).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MemText {
    Screen,
    Petscii,
    Ascii,
}

impl MemText {
    const ALL: [MemText; 3] = [MemText::Screen, MemText::Petscii, MemText::Ascii];

    /// Name in `c64.toml`.
    fn key(self) -> &'static str {
        match self {
            MemText::Screen => "screen",
            MemText::Petscii => "petscii",
            MemText::Ascii => "ascii",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.key() == key)
    }

    fn label(self) -> &'static str {
        match self {
            MemText::Screen => tr!("Screen codes"),
            MemText::Petscii => "PETSCII",
            MemText::Ascii => "ASCII",
        }
    }

    /// Screen code drawn for `byte`; `None`: a dot. ASCII has none.
    fn screen_code(self, byte: u8) -> Option<u8> {
        match self {
            MemText::Screen => Some(byte),
            MemText::Petscii => c64_debug::petscii_to_screen_code(byte),
            MemText::Ascii => None,
        }
    }
}

/// The 256 characters of the upper case set of CHARGEN (128 and their
/// reverse), 16 by 16, white on transparent.
pub(crate) fn glyph_texture(ctx: &egui::Context, chargen: &[u8]) -> egui::TextureHandle {
    let mut image = egui::ColorImage::filled([128, 128], Color32::TRANSPARENT);
    for code in 0..256 {
        let (x0, y0) = ((code % 16) * 8, (code / 16) * 8);
        for row in 0..8 {
            let bits = chargen[code * 8 + row];
            for col in 0..8 {
                if bits & (0x80 >> col) != 0 {
                    image[(x0 + col, y0 + row)] = Color32::WHITE;
                }
            }
        }
    }
    ctx.load_texture("memory-glyphs", image, egui::TextureOptions::NEAREST)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MemView {
    Cpu,
    Ram,
    /// RAM bank 1 of a C128.
    Ram1,
}

/// The two screens of a C128; the other machines only have the first one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScreenId {
    /// Picture of the VIC-II or of the TED.
    Main,
    /// 80-column picture of the VDC.
    Vdc,
}

pub struct EmuView {
    emulator: Emulator,
    snap: Snapshot,
    config_path: PathBuf,
    /// ROM loading problems, shown in the CPU panel.
    rom_errors: Vec<String>,
    /// For each byte of each view: (version, instant) of the last change.
    changed_cpu: Vec<(u64, f64)>,
    changed_ram: Vec<(u64, f64)>,
    changed_ram1: Vec<(u64, f64)>,
    mem_view: MemView,
    /// Show the zones and locations described by the documentation.
    show_zones: bool,
    /// Register being typed in the CPU panel.
    reg_edit: Option<(Register, String)>,
    mem_text: MemText,
    /// CHARGEN ROM, to draw the text column with the C64 characters.
    chargen: Option<Vec<u8>>,
    glyphs: Option<egui::TextureHandle>,
    /// State of the "VIC-II memory" window.
    vic_ui: crate::vic_ui::VicUiState,
    goto_text: String,
    /// Tape counter: the tape it belongs to and the position (seconds)
    /// shown as 0:00, set by "Reset the counter".
    counter_tape: Option<String>,
    counter_zero: f32,
    /// The "Go to" text names no address.
    goto_error: bool,
    scroll_to_row: Option<usize>,
    /// Byte framed in the memory view (click, or address of the editor).
    selected: Option<u16>,
    /// The selected byte must also be visible horizontally.
    reveal_selected: bool,
    /// Virtual C64 keyboard, and the keys held on the PC keyboard (sent
    /// together).
    virtual_keys: crate::keyboard_ui::VirtualKeyboard,
    pc_keys: std::cell::RefCell<Vec<c64_core::keyboard::C64Key>>,
    /// Other end of a range selected with Shift+click (from `selected`).
    range_end: Option<u16>,
    /// Range of the memory view's context menu.
    menu_range: Option<(u16, u16)>,
    /// Byte being typed in the memory view.
    mem_edit: MemoryEdit,
    /// Rows of the memory view shown in the previous frame.
    visible_rows: std::ops::Range<usize>,
    /// Symbols of the last successful build.
    symbols: c64_debug::SymbolTable,
    /// Show the full raster and the beam position (raster line, cycle in
    /// the line).
    show_beam: bool,
    /// An execution was requested (launch, step…): the IDE switches to
    /// debug mode.
    debug_requested: std::cell::Cell<bool>,
    /// Launch requested (continuous execution, not a step): the screen must
    /// be visible.
    launch_requested: std::cell::Cell<bool>,
    /// The screen had the keyboard during the current frame.
    frame_captured: bool,
    /// Panels of the 1541 (decision 0033), and whether the emulator
    /// publishes its state.
    drive_panels: crate::drive_ui::DrivePanels,
    drive_debug_on: bool,
    /// Is the SID oscilloscope enabled in the emulator?
    sid_scope_on: bool,
    /// Is the 80-column screen drawn by the emulator?
    vdc_screen_on: bool,
    /// Picture of the 80-column screen, and the publication it comes from.
    vdc_picture: crate::crt::Picture,
    vdc_version: u64,
    /// Folder where the emulator also writes the quick slots.
    snapshot_dir: Option<std::path::PathBuf>,
    history_on: bool,
    screen_picture: crate::crt::Picture,
    /// What the picture shows: (frame, snapshot version, beam).
    screen_key: Option<(u64, u64, bool)>,
    /// CRT effect on the two screens (decision 0051).
    crt: crate::crt::Crt,
    /// A screen fills the monitor (decision 0051).
    full_screen: Option<full_screen::FullScreen>,
    /// Screen that last had the keyboard.
    last_screen: ScreenId,
    /// Screen whose panel takes the keyboard as soon as it is drawn.
    focus_screen: Option<ScreenId>,
    keys: crate::keymap::KeyCapture,
    /// The keyboard went to the C64 in the previous frame.
    keyboard_captured: bool,
    /// Open audio output (kept here: the stream stops when dropped).
    audio: Option<crate::audio::Audio>,
    /// Why there is no sound.
    pub audio_error: Option<String>,
    muted: bool,
    /// Master volume in percent.
    volume: u8,
    sid_model: c64_core::sid::SidModel,
    /// Joystick ports and keys (`[joystick]` section).
    joystick: crate::joystick::JoystickSettings,
    /// Project whose ports are shown; without one, they are those of
    /// `c64.toml`.
    joystick_project: Option<PathBuf>,
    joy_mixer: crate::joystick::Mixer,
    gamepads: crate::joystick::Gamepads,
    screen_joy: [crate::joystick::ScreenJoystick; 2],
    /// On-screen joystick: state produced by the mouse in this frame.
    screen_joy_bits: [u8; 2],
    /// PC mouse over the C64 screen this frame, with its left and right
    /// buttons (mouse and paddles, decision 0016).
    pointer: Option<(crate::joystick::Pointer, [bool; 2])>,
    pointer_devices: crate::joystick::PointerDevices,
    /// Pixel of the image the light pen last sent to the emulator sees.
    light_pen: Option<(usize, usize)>,
    screen_paddle: [crate::joystick::ScreenPaddle; 2],
    /// Fire of the on-screen paddle, and whether it was drawn this frame.
    paddle_fire: [bool; 2],
    paddle_shown: [bool; 2],
    /// Video recording; `true` once the stop is requested, while
    /// waiting for the file to be completed. After `emulator`: on close, the
    /// emulator drops the channel before the writing is waited for.
    recording: Option<(crate::video::Recording, bool)>,
}

/// No byte of a view has changed yet.
fn never_changed() -> Vec<(u64, f64)> {
    vec![(0, f64::NEG_INFINITY); 0x10000]
}

/// Loads `c64.toml` and its ROMs. Without a file, the machine starts without ROMs.
fn load_roms(config_path: &std::path::Path) -> (c64_core::Roms, Vec<String>) {
    match Config::load(config_path) {
        Ok(cfg) => cfg.load_roms(),
        Err(e) => (
            c64_core::Roms::default(),
            vec![
                e,
                tr!(
                    "The machine starts without ROMs. They are set in File ▸ Settings ▸ \
                     Emulator."
                )
                .into(),
            ],
        ),
    }
}

/// A new machine, stopped, with the sound output and the settings of `c64.toml`.
fn start_emulator(
    ctx: &egui::Context,
    config_path: &Path,
    roms: c64_core::Roms,
    audio: Option<&crate::audio::Audio>,
    muted: bool,
) -> Emulator {
    let repaint_ctx = ctx.clone();
    let emulator = Emulator::start(roms, move || repaint_ctx.request_repaint());
    if let Some(a) = audio {
        emulator.send(Command::Audio(Some(a.sink.clone())));
    }
    emulator.send(Command::Mute(muted));
    emulator.send(Command::VicModel(crate::config::read_vic_model(
        config_path,
    )));
    emulator
}

impl EmuView {
    pub fn new(ctx: &egui::Context, config_path: PathBuf) -> Self {
        let (roms, rom_errors) = load_roms(&config_path);
        let joystick = crate::config::read_joystick(&config_path);
        let show_zones = crate::config::read_memory_zones(&config_path);
        let mem_text = crate::config::read_memory_text(&config_path)
            .and_then(|k| MemText::from_key(&k))
            .unwrap_or(MemText::Screen);
        let mut keys = crate::keymap::KeyCapture::default();
        keys.set_joystick_keys(joystick.active_keys());
        keys.set_layout(crate::config::read_keyboard(&config_path));
        // The tests make no sound.
        let opened = if cfg!(test) {
            Err(String::new())
        } else {
            crate::audio::Audio::open()
        };
        let (audio, audio_error) = match opened {
            Ok(a) => (Some(a), None),
            Err(e) => (None, Some(e)),
        };
        // Sound settings kept in c64.toml (decision 0010).
        let muted = crate::config::read_muted(&config_path);
        let volume = crate::config::read_volume(&config_path);
        if let Some(a) = &audio {
            a.set_volume(f32::from(volume) / 100.0);
        }
        let emulator = start_emulator(ctx, &config_path, roms, audio.as_ref(), muted);
        let snap = emulator.snapshot();
        Self {
            emulator,
            snap,
            config_path,
            rom_errors,
            changed_cpu: never_changed(),
            changed_ram: never_changed(),
            changed_ram1: never_changed(),
            mem_view: MemView::Cpu,
            show_zones,
            reg_edit: None,
            mem_text,
            chargen: None,
            glyphs: None,
            vic_ui: Default::default(),
            goto_text: String::new(),
            counter_tape: None,
            counter_zero: 0.0,
            goto_error: false,
            scroll_to_row: None,
            selected: None,
            reveal_selected: false,
            virtual_keys: Default::default(),
            pc_keys: Default::default(),
            range_end: None,
            menu_range: None,
            mem_edit: Default::default(),
            drive_panels: Default::default(),
            drive_debug_on: false,
            visible_rows: 0..0,
            symbols: Default::default(),
            screen_picture: crate::crt::Picture::new("c64-screen", 0),
            show_beam: false,
            debug_requested: Default::default(),
            launch_requested: Default::default(),
            frame_captured: false,
            sid_scope_on: false,
            vdc_screen_on: false,
            vdc_picture: crate::crt::Picture::new("vdc-screen", 1),
            vdc_version: 0,
            snapshot_dir: None,
            history_on: false,
            screen_key: None,
            crt: Default::default(),
            full_screen: None,
            last_screen: ScreenId::Main,
            focus_screen: None,
            keys,
            keyboard_captured: false,
            audio,
            audio_error,
            muted,
            volume,
            sid_model: Default::default(),
            joystick,
            joystick_project: None,
            joy_mixer: Default::default(),
            gamepads: Default::default(),
            screen_joy: Default::default(),
            screen_joy_bits: [0; 2],
            pointer: None,
            pointer_devices: Default::default(),
            light_pen: None,
            screen_paddle: Default::default(),
            paddle_fire: [false; 2],
            paddle_shown: [false; 2],
            recording: None,
        }
    }

    pub fn joystick_settings(&self) -> &crate::joystick::JoystickSettings {
        &self.joystick
    }

    /// PC gamepads, as read in the last frame.
    pub fn gamepads(&self) -> &crate::joystick::Gamepads {
        &self.gamepads
    }

    /// Applies new joystick settings (without saving them).
    pub fn apply_joystick(&mut self, settings: crate::joystick::JoystickSettings) {
        self.keys.set_joystick_keys(settings.active_keys());
        self.joystick = settings;
    }

    /// Applies new keyboard settings (positional mode, keys chosen by the
    /// user); held keys are released.
    pub fn apply_keyboard(&mut self, settings: crate::keymap::KeyboardSettings) {
        let release = self.keys.release_all();
        self.keys.set_layout(settings);
        self.send_keys(release);
    }

    /// Takes the control ports of the open project, or those of `c64.toml`
    /// (no project, or one without its own).
    pub fn set_joystick_project(&mut self, root: Option<&Path>) -> Result<(), String> {
        self.joystick_project = root.map(Path::to_path_buf);
        let global = crate::config::read_joystick(&self.config_path);
        let (settings, result) = match root {
            Some(root) => match crate::project_joystick::load(root, global.clone()) {
                Ok(settings) => (settings, Ok(())),
                Err(e) => (global, Err(e)),
            },
            None => (global, Ok(())),
        };
        self.apply_joystick(settings);
        result
    }

    /// Changes the settings of the panel and saves them in the project, or in
    /// `c64.toml` without a project.
    fn change_joystick(
        &mut self,
        settings: crate::joystick::JoystickSettings,
    ) -> Option<(String, bool)> {
        if settings == self.joystick {
            return None;
        }
        let written = match &self.joystick_project {
            Some(root) => crate::project_joystick::save(root, &settings),
            None => crate::config::write_joystick(&self.config_path, &settings),
        };
        self.apply_joystick(settings);
        written.err().map(|e| (e, true))
    }

    /// What is plugged into the ports, without what the machine cannot read.
    fn plugged_devices(&self) -> [crate::joystick::Device; 2] {
        self.joystick.devices.map(|d| {
            if d.exists_on(self.snap.machine) {
                d
            } else {
                crate::joystick::Device::None
            }
        })
    }

    /// Ports whose joystick has a second button. The SID reads it: there is
    /// none on a C16 or Plus/4.
    fn second_buttons(&self) -> [bool; 2] {
        self.joystick
            .second_button
            .map(|on| on && !self.snap.machine.has_ted())
    }

    /// On each frame: reads the PC gamepads and sends the emulator the state
    /// of the ports that changed.
    fn update_joysticks(&mut self, ctx: &egui::Context) {
        let pads: Vec<u8> = self
            .gamepads
            .poll(&self.joystick.pad)
            .iter()
            .map(|p| p.bits)
            .collect();
        let src = crate::joystick::Sources {
            keyboard: self.keys.joystick_bits(),
            screen: self.screen_joy_bits,
            gamepads: &pads,
            pointer: self.pointer.map_or([false; 2], |(_, b)| b),
            paddle_fire: self.paddle_fire,
        };
        let now = ctx.input(|i| i.time);
        let devices = self.plugged_devices();
        let settings = crate::joystick::JoystickSettings {
            devices,
            second_button: self.second_buttons(),
            ..self.joystick.clone()
        };
        for (port, bits) in self.joy_mixer.update(&settings, src, now) {
            self.send(Command::Joystick(port, bits));
        }
        if self.joy_mixer.autofiring() {
            ctx.request_repaint_after(std::time::Duration::from_millis(10));
        }
        let pointer = self.pointer.take().map(|(p, _)| p);
        // The light pen sees the picture, not the beam view.
        let pen = pointer
            .filter(|_| devices[0] == crate::joystick::Device::LightPen)
            .filter(|_| !self.show_beam)
            .and_then(crate::joystick::light_pen_at);
        if pen != self.light_pen {
            self.light_pen = pen;
            self.send(Command::LightPen(pen));
        }
        let second = [1, 2].map(|p| self.joy_mixer.port_state(p) & crate::joystick::FIRE2 != 0);
        for (port, pots) in self.pointer_devices.update(devices, second, pointer) {
            self.send(Command::Pots(port, pots));
        }
    }

    /// 🕹 Joystick panel: what is plugged into each port, then a box per
    /// device with what drives it.
    pub fn joystick_panel(&mut self, ui: &mut Ui) -> Option<(String, bool)> {
        use crate::joystick::Device;
        let mut settings = self.joystick.clone();
        let plugged = self.plugged_devices();
        let machine = self.snap.machine;
        ui.horizontal(|ui| {
            for (i, device) in settings.devices.iter_mut().enumerate() {
                if i > 0 {
                    ui.add_space(8.0);
                }
                ui.label(tr!("Port {n}:", n = i + 1))
                    .on_hover_text(tr!("Device connected to this control port"));
                // A device kept for another machine shows as nothing,
                // and stays until another one is chosen.
                let mut choice = plugged[i];
                egui::ComboBox::from_id_salt(("port-device", i))
                    .selected_text(choice.label())
                    .show_ui(ui, |ui| {
                        for d in Device::ALL
                            .into_iter()
                            .filter(|d| d.fits(i as u8 + 1) && d.exists_on(machine))
                        {
                            ui.selectable_value(&mut choice, d, d.label());
                        }
                    });
                if choice != plugged[i] {
                    *device = choice;
                }
            }
        });
        let message = self.change_joystick(settings);
        let mut settings = self.joystick.clone();
        for (i, device) in self.plugged_devices().into_iter().enumerate() {
            if device != Device::Joystick {
                self.screen_joy_bits[i] = 0;
            }
            if device == Device::None {
                continue;
            }
            ui.add_space(6.0);
            egui::Frame::group(ui.style()).show(ui, |ui| {
                // Room for the scroll bar, drawn over the content.
                ui.set_width(ui.available_width() - 8.0);
                self.port_device(ui, i, device, &mut settings);
            });
        }
        // The PC gamepads are read continuously.
        if !self.gamepads.pads().is_empty() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(20));
        }
        message.or(self.change_joystick(settings))
    }

    /// Settings of the joystick of port `i` (0 or 1), what drives it,
    /// and the toggles of its autofire and second button.
    fn joystick_mapping(
        &self,
        ui: &mut Ui,
        i: usize,
        settings: &mut crate::joystick::JoystickSettings,
    ) {
        use crate::joystick::{Input, key_label};
        let pads = self.gamepads.pads();
        let label = |input| match input {
            Input::None => tr!("On-screen only").to_string(),
            Input::Keys => tr!("PC keys").to_string(),
            Input::Gamepad(p) => match pads.get(p as usize) {
                Some(info) => format!("{} — {}", p + 1, info.name),
                None => tr!("Gamepad {n}", n = p + 1),
            },
        };
        let mut input = settings.inputs[i];
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!("Controlled by:"));
            let combo = egui::ComboBox::from_id_salt("mapping")
                .width(130.0)
                .truncate()
                .selected_text(label(input))
                .show_ui(ui, |ui| {
                    for choice in Input::ALL {
                        ui.selectable_value(&mut input, choice, label(choice));
                    }
                })
                .response;
            let keys = settings.keys.map(key_label);
            combo.on_hover_text(match settings.inputs[i] {
                Input::None => tr!("Controlled only by the on-screen joystick below.").to_string(),
                Input::Keys => tr!(
                    "Keyboard, when the C64 screen is active: {up} / {down} / {left} / \
                     {right}, fire: {fire}. Keys are set in File ▸ Settings.",
                    up = keys[0],
                    down = keys[1],
                    left = keys[2],
                    right = keys[3],
                    fire = keys[4]
                ),
                Input::Gamepad(_) => {
                    tr!("PC gamepad (USB, Bluetooth…). Controls are set in File ▸ Settings.")
                        .to_string()
                }
            });
            crate::icons::symbol_toggle(
                ui,
                Symbol::Autofire,
                &mut settings.autofire[i],
                tr!("Autofire"),
                tr!(
                    "Repeats the shots while the fire button is held. The rate is set in File \
                     ▸ Settings."
                ),
            );
            if !self.snap.machine.has_ted() {
                crate::icons::symbol_toggle(
                    ui,
                    Symbol::SecondButton,
                    &mut settings.second_button[i],
                    tr!("Second button"),
                    &tr!(
                        "Second fire button, for compatible games. Keyboard: {key}. Controls \
                         are set in File ▸ Settings.",
                        key = key_label(settings.keys[5])
                    ),
                );
            }
        });
        if let Input::Gamepad(p) = input
            && pads.get(p as usize).is_none()
        {
            let text = match self.gamepads.error() {
                Some(e) => e.to_string(),
                None => tr!("Gamepad {n} is not connected.", n = p + 1),
            };
            ui.label(RichText::new(text).small().weak());
        }
        if input != settings.inputs[i] {
            settings.set_input(i, input);
        }
    }

    /// Box of the device plugged into port `i` (0 or 1).
    fn port_device(
        &mut self,
        ui: &mut Ui,
        i: usize,
        device: crate::joystick::Device,
        settings: &mut crate::joystick::JoystickSettings,
    ) {
        use crate::joystick::Device;
        let n = i as u8 + 1;
        ui.label(RichText::new(tr!("Port {n}: {device}", n = n, device = device.label())).strong());
        let shown = self.joy_mixer.port_state(n);
        ui.push_id(("port-section", i), |ui| match device {
            Device::Joystick => {
                self.joystick_mapping(ui, i, settings);
                let second = self.second_buttons()[i];
                self.screen_joy_bits[i] =
                    crate::joystick::screen_joystick(ui, &mut self.screen_joy[i], second, shown);
            }
            Device::Mouse => {
                ui.label(
                    RichText::new(tr!(
                        "The 1351 follows the mouse over the C64 screen. Left button: fire. \
                         Right button: up."
                    ))
                    .small()
                    .weak(),
                );
            }
            Device::Paddles => {
                self.paddle_fire[i] = crate::joystick::screen_paddle(
                    ui,
                    &mut self.screen_paddle[i],
                    self.pointer_devices.paddle_mut(n),
                    shown & crate::joystick::LEFT != 0,
                );
                self.paddle_shown[i] = true;
                ui.label(
                    RichText::new(tr!(
                        "Paddle 1 also follows the mouse over the C64 screen. Left button: \
                         fire."
                    ))
                    .small()
                    .weak(),
                );
            }
            Device::LightPen => {
                ui.label(
                    RichText::new(tr!(
                        "The light pen follows the mouse over the C64 screen. Left button: \
                         button of the pen."
                    ))
                    .small()
                    .weak(),
                );
            }
            Device::None => {}
        });
    }

    /// Where the music editor sends its sound.
    pub fn music_sink(&self) -> Option<&crate::audio::AudioSink> {
        self.audio.as_ref().map(|a| &a.music)
    }

    pub fn has_audio(&self) -> bool {
        self.audio.is_some()
    }

    pub fn muted(&self) -> bool {
        self.muted
    }

    /// Mutes or unmutes the emulator, and keeps the choice in `c64.toml`.
    pub fn set_muted(&mut self, muted: bool) -> Result<(), String> {
        self.muted = muted;
        self.send(Command::Mute(muted));
        crate::config::write_muted(&self.config_path, muted)
    }

    /// Master volume in percent.
    pub fn volume(&self) -> u8 {
        self.volume
    }

    /// Changes the master volume (emulator and music editor); `save` also
    /// writes it to `c64.toml`.
    pub fn set_volume(&mut self, volume: u8, save: bool) -> Result<(), String> {
        self.volume = volume.min(100);
        if let Some(a) = &self.audio {
            a.set_volume(f32::from(self.volume) / 100.0);
        }
        if save {
            crate::config::write_volume(&self.config_path, self.volume)
        } else {
            Ok(())
        }
    }

    /// Generation of the VIC-II of the machine (a snapshot may change it).
    pub fn vic_model(&self) -> c64_core::VicModel {
        self.snap.vic_model
    }

    /// Emulator ▸ VIC-II: the machine changes at once, and the choice is
    /// kept in `c64.toml`.
    pub fn set_vic_model(&mut self, model: c64_core::VicModel) -> Result<(), String> {
        self.send(Command::VicModel(model));
        crate::config::write_vic_model(&self.config_path, model)
    }

    pub fn sid_model(&self) -> c64_core::sid::SidModel {
        self.sid_model
    }

    pub fn set_sid_model(&mut self, model: c64_core::sid::SidModel) {
        self.sid_model = model;
        self.send(Command::SidModel(model));
    }

    /// Symbols shown in the disassembly and the memory view.
    pub fn set_symbols(&mut self, symbols: c64_debug::SymbolTable) {
        self.symbols = symbols;
    }

    pub fn symbols(&self) -> &c64_debug::SymbolTable {
        &self.symbols
    }

    pub fn send(&self, cmd: Command) {
        if matches!(
            cmd,
            Command::Run
                | Command::Restart
                | Command::RunPrg(_)
                | Command::RunDisk(_)
                | Command::RunTape(..)
                | Command::Step
                | Command::StepOver
                | Command::StepOut
                | Command::RunTo(_)
                | Command::BasicStep(_)
                | Command::RunToBasic(_)
        ) {
            self.debug_requested.set(true);
        }
        if matches!(
            cmd,
            Command::Run
                | Command::Restart
                | Command::RunPrg(_)
                | Command::RunDisk(_)
                | Command::RunTape(..)
        ) {
            self.launch_requested.set(true);
        }
        self.emulator.send(cmd);
    }

    /// True once after an execution request (launch, step, restart…).
    pub fn take_debug_request(&self) -> bool {
        self.debug_requested.take()
    }

    /// True once after a launch (continuous execution).
    pub fn take_launch_request(&self) -> bool {
        self.launch_requested.take()
    }

    /// Does the PC keyboard go to the C64 (screen clicked)?
    pub fn keyboard_captured(&self) -> bool {
        self.keyboard_captured
    }

    fn send_keys(&self, cmds: Vec<crate::keymap::KeyCommand>) {
        use crate::keymap::KeyCommand;
        for cmd in cmds {
            match cmd {
                KeyCommand::Held { keys, shift } => {
                    *self.pc_keys.borrow_mut() = keys;
                    self.send_held_keys(shift);
                }
                KeyCommand::Taps(taps) => self.send(Command::TypeTaps(taps)),
                KeyCommand::Restore(down) => self.send(Command::Restore(down)),
            }
        }
    }

    pub fn snapshot(&self) -> &Snapshot {
        &self.snap
    }

    pub fn is_running(&self) -> bool {
        self.snap.running
    }

    /// Idle machine: never launched, or stopped.
    pub fn is_idle(&self) -> bool {
        self.snap.idle
    }

    /// Stops the emulation (the machine is reset).
    pub fn stop(&mut self) {
        self.send(Command::Stop);
    }

    /// Restarts the C64 (reset then run).
    pub fn restart(&mut self) {
        self.send(Command::Restart);
    }

    pub fn toggle_run(&mut self) {
        if self.snap.running {
            self.send(Command::Pause);
        } else {
            self.send(Command::Run);
        }
    }

    pub fn reload_roms(&mut self) -> Option<(String, bool)> {
        let (roms, errors) = load_roms(&self.config_path);
        self.rom_errors = errors;
        self.send(Command::SetRoms(roms));
        Some(if self.rom_errors.is_empty() {
            (tr!("ROMs reloaded, machine reset.").into(), false)
        } else {
            (self.rom_errors.join(" "), true)
        })
    }

    pub fn config_path(&self) -> &std::path::Path {
        &self.config_path
    }

    /// Is there a drive 8, switched on or not (the ROM of the 1541, or of the
    /// 1551 the project asks for, is set)?
    pub fn has_drive(&self) -> bool {
        self.snap.drive.is_some()
    }

    /// Is drive 8 a 1551? It cannot be switched off, nor debugged.
    pub fn has_1551(&self) -> bool {
        self.snap.drive_1551
    }

    /// The hardware there is now, for the panels (decision 0041).
    pub fn context(&self) -> crate::layout::Context {
        crate::layout::Context {
            machine: self.snap.machine,
            drive_1541: self.has_drive() && self.drive_on() && !self.has_1551(),
        }
    }

    pub fn drive_on(&self) -> bool {
        self.snap.drive_on
    }

    pub fn has_disk(&self) -> bool {
        self.snap.drive.is_some_and(|d| d.has_disk)
    }

    pub fn warp(&self) -> bool {
        self.snap.warp
    }

    pub fn set_warp(&self, on: bool) {
        self.send(Command::Warp(on));
    }

    /// State of drive 8 (LED, motor, track, disk), if it has a ROM.
    pub fn drive_view(&self) -> Option<c64_core::drive::DriveView> {
        self.snap.drive
    }

    /// Toolbar drop-down of drive 8, while it is switched on: the track
    /// under the head; opened, the disk and the state of the drive.
    pub fn drive_dropdown(&self, ui: &mut Ui) {
        let Some(d) = self.snap.drive.filter(|_| self.snap.drive_on) else {
            return;
        };
        let track = if d.track.fract() == 0.0 {
            format!("{:.0}", d.track)
        } else {
            format!("{:.1}", d.track)
        };
        let label = RichText::new(tr!("Track {track}", track = track.clone())).monospace();
        let disk = match &self.snap.disk_name {
            Some(name) if d.has_disk => name.clone(),
            _ if d.has_disk => tr!("disk").into(),
            _ => tr!("no disk").into(),
        };
        dropdown(ui, label, tr!("Drive 8: disk, track, motor"), |ui| {
            theme::menu_heading(ui, RichText::new(tr!("Drive 8")).strong());
            theme::menu_heading(ui, disk);
            theme::menu_heading(ui, tr!("Track {track}", track = track));
            theme::menu_heading(
                ui,
                if d.motor {
                    tr!("Motor on")
                } else {
                    tr!("Motor off")
                },
            );
            if d.modified {
                theme::menu_heading(
                    ui,
                    RichText::new(tr!("Disk modified, not saved"))
                        .color(ui.visuals().warn_fg_color),
                );
            }
        });
    }

    pub fn datasette(&self) -> c64_core::tape::DatasetteView {
        self.snap.datasette
    }

    /// Toolbar drop-down of the datasette, while a tape is in: the counter;
    /// opened, the tape, its length, the motor and "Reset the counter".
    pub fn tape_dropdown(&mut self, ui: &mut Ui) {
        let d = self.snap.datasette;
        if !d.has_tape {
            return;
        }
        // A new tape starts with its counter at 0:00.
        if self.counter_tape != self.snap.tape_name {
            self.counter_tape = self.snap.tape_name.clone();
            self.counter_zero = 0.0;
        }
        let clock = |s: f32| {
            let sign = if s < -0.5 { "-" } else { "" };
            let s = s.abs().round() as u32;
            format!("{sign}{}:{:02}", s / 60, s % 60)
        };
        let counter = clock(d.position - self.counter_zero);
        let name = self
            .snap
            .tape_name
            .clone()
            .unwrap_or_else(|| tr!("tape").into());
        let label = RichText::new(counter.clone()).monospace();
        let mut reset = false;
        dropdown(ui, label, tr!("Datasette: tape counter"), |ui| {
            theme::menu_heading(ui, RichText::new(tr!("Datasette")).strong());
            theme::menu_heading(ui, name);
            theme::menu_heading(
                ui,
                tr!(
                    "Counter {counter}, position {position} / {length}",
                    counter = counter,
                    position = clock(d.position),
                    length = clock(d.length)
                ),
            );
            theme::menu_heading(
                ui,
                if d.motor {
                    tr!("Motor on")
                } else {
                    tr!("Motor off")
                },
            );
            if d.modified {
                theme::menu_heading(
                    ui,
                    RichText::new(tr!("Tape modified, not saved"))
                        .color(ui.visuals().warn_fg_color),
                );
            }
            ui.separator();
            if ui
                .button(tr!("Reset the counter"))
                .on_hover_text(tr!("Show 0:00 at the current position of the tape"))
                .clicked()
            {
                reset = true;
            }
        });
        if reset {
            self.counter_zero = d.position;
        }
    }

    /// Chooses a TAP or a T64 and puts it in the datasette.
    pub fn insert_tape_dialog(&self) -> Option<(String, bool)> {
        let path = crate::centering::file_dialog()
            .set_title(tr!("Insert a tape in the datasette"))
            .add_filter(tr!("Tape"), &["tap", "TAP", "t64", "T64"])
            .pick_file()?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let read = std::fs::read(&path)
            .map_err(|e| {
                tr!(
                    "Cannot read {path}: {error}",
                    path = path.display(),
                    error = e
                )
            })
            .and_then(|bytes| {
                let t64 = path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("t64"));
                if t64 {
                    let image = c64_core::image::parse_t64(&bytes)?;
                    Ok(crate::program_ui::t64_tape(&image).0)
                } else {
                    c64_core::tape::Tape::from_tap(&bytes)
                }
            });
        match read {
            Ok(tape) => {
                self.send(Command::InsertTape(Some((tape, name, 0))));
                None
            }
            Err(e) => Some((e, true)),
        }
    }

    pub fn has_cartridge(&self) -> bool {
        self.snap.cartridge.is_some()
    }

    /// The cartridge plugged in has a freeze button, and a reset button.
    pub fn can_freeze_cartridge(&self) -> bool {
        self.snap.cartridge.as_ref().is_some_and(|c| c.can_freeze)
    }

    /// The cartridge plugged in has a flash that can be saved; `Some(true)`
    /// when it was written since.
    pub fn cartridge_flash(&self) -> Option<bool> {
        let c = self.snap.cartridge.as_ref()?;
        c.writable.then_some(c.modified)
    }

    /// Writes the cartridge (and its flash) to a chosen CRT file.
    pub fn save_cartridge_dialog(&self) {
        let name = self
            .cartridge_name()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "cartridge.crt".into());
        if let Some(path) = crate::centering::file_dialog()
            .set_title(tr!("Save the cartridge"))
            .add_filter(tr!("CRT cartridge"), &["crt", "CRT"])
            .set_file_name(name)
            .save_file()
        {
            let path = if path.extension().is_none() {
                path.with_extension("crt")
            } else {
                path
            };
            self.send(Command::SaveCartridge(path));
        }
    }

    /// File name of the cartridge plugged in.
    pub fn cartridge_name(&self) -> Option<String> {
        self.snap.cartridge.as_ref().map(|c| c.name.clone())
    }

    /// Chooses a CRT file, plugs it in and restarts the C64.
    pub fn insert_cartridge_dialog(&self) -> Option<(String, bool)> {
        let path = crate::centering::file_dialog()
            .set_title(tr!("Plug a cartridge in"))
            .add_filter(tr!("CRT cartridge"), &["crt", "CRT"])
            .pick_file()?;
        match crate::program_ui::read(&path) {
            Ok(crate::program_ui::Loaded::Cartridge(cart, name)) => {
                self.send(Command::InsertCartridge(Some((cart, name))));
                None
            }
            Ok(_) => Some((tr!("not a CRT cartridge file").into(), true)),
            Err(e) => Some((e, true)),
        }
    }

    /// Cartridge plugged in: name, type, bank (for the toolbar tooltip).
    pub fn cartridge_details(&self) -> Option<String> {
        let c = self.snap.cartridge.as_ref()?;
        let mut text = tr!("Cartridge: {name} ({kind})", name = c.name, kind = c.kind);
        if c.banks > 1 {
            text.push_str(&tr!(
                ", bank {bank} of {banks}",
                bank = c.bank,
                banks = c.banks
            ));
        }
        if self.snap.cart_lines == c64_core::CartLines::NONE {
            text.push_str(tr!(", switched off"));
        }
        if c.modified {
            text.push_str(tr!(", flash memory modified (not saved)"));
        }
        Some(text)
    }

    /// Writes the tape of the datasette to a chosen TAP file.
    pub fn save_tape_dialog(&self) {
        let name = self
            .snap
            .tape_name
            .as_deref()
            .map(|n| {
                std::path::Path::new(n)
                    .with_extension("tap")
                    .to_string_lossy()
                    .into_owned()
            })
            .unwrap_or_else(|| "tape.tap".into());
        if let Some(path) = crate::centering::file_dialog()
            .set_title(tr!("Save the tape"))
            .add_filter(tr!("TAP tape image"), &["tap", "TAP"])
            .set_file_name(name)
            .save_file()
        {
            let path = if path.extension().is_none() {
                path.with_extension("tap")
            } else {
                path
            };
            self.send(Command::SaveTape(path));
        }
    }

    /// Chooses a D64 or a G64 and puts it in drive 8.
    pub fn insert_disk_dialog(&self) -> Option<(String, bool)> {
        let path = crate::centering::file_dialog()
            .set_title(tr!("Insert a disk in drive 8"))
            .add_filter(tr!("Disk image"), &["d64", "D64", "g64", "G64"])
            .pick_file()?;
        match std::fs::read(&path) {
            Ok(bytes) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.send(Command::InsertDisk(Some((bytes, name))));
                None
            }
            Err(e) => Some((
                tr!(
                    "Cannot read {path}: {error}",
                    path = path.display(),
                    error = e
                ),
                true,
            )),
        }
    }

    /// Writes the disk of drive 8 to a chosen D64 or G64 file (decision
    /// 0018): G64 is proposed for a disk that came from a G64.
    pub fn save_disk_dialog(&self) {
        let name = self
            .snap
            .disk_name
            .clone()
            .unwrap_or_else(|| "disk.d64".into());
        let g64 = name.to_ascii_lowercase().ends_with(".g64");
        let d64_filter = (tr!("D64 disk image"), ["d64", "D64"]);
        let g64_filter = (tr!("G64 disk image"), ["g64", "G64"]);
        let (first, second) = if g64 {
            (g64_filter, d64_filter)
        } else {
            (d64_filter, g64_filter)
        };
        if let Some(path) = crate::centering::file_dialog()
            .set_title(tr!("Save the disk of drive 8"))
            .add_filter(first.0, &first.1)
            .add_filter(second.0, &second.1)
            .set_file_name(name)
            .save_file()
        {
            let path = if path.extension().is_none() {
                path.with_extension(if g64 { "g64" } else { "d64" })
            } else {
                path
            };
            self.send(Command::SaveDisk(path));
        }
    }

    /// Chooses a program file and reads it; `None` if the user cancels.
    pub fn load_program_dialog(&self) -> Option<Result<crate::program_ui::Loaded, String>> {
        let path = crate::centering::file_dialog()
            .set_title(tr!("Load a program into memory"))
            .add_filter(
                tr!("C64 program"),
                &[
                    "prg", "PRG", "d64", "D64", "g64", "G64", "t64", "T64", "tap", "TAP", "crt",
                    "CRT",
                ],
            )
            .pick_file()?;
        Some(crate::program_ui::read(&path))
    }

    /// Saves a snapshot of the machine to a chosen file.
    pub fn save_state_dialog(&self) {
        if let Some(path) = crate::centering::file_dialog()
            .set_title(tr!("Save a snapshot of the machine"))
            .add_filter(tr!("Kernal Studio snapshot"), &[SNAPSHOT_EXT])
            .add_filter(tr!("VICE snapshot (x64sc)"), &[VSF_EXT])
            .set_file_name(format!("snapshot.{SNAPSHOT_EXT}"))
            .save_file()
        {
            let path = if path.extension().is_none() {
                path.with_extension(SNAPSHOT_EXT)
            } else {
                path
            };
            self.send(Command::SaveState(path));
        }
    }

    /// Restores a snapshot from a chosen file.
    pub fn load_state_dialog(&self) -> Option<(String, bool)> {
        let path = crate::centering::file_dialog()
            .set_title(tr!("Load a snapshot of the machine"))
            .add_filter(tr!("Snapshots"), &[SNAPSHOT_EXT, VSF_EXT])
            .add_filter(tr!("Kernal Studio snapshot"), &[SNAPSHOT_EXT])
            .add_filter(tr!("VICE snapshot (x64sc)"), &[VSF_EXT])
            .pick_file()?;
        self.load_state_file(&path)
    }

    /// Restores a snapshot file.
    pub fn load_state_file(&self, path: &std::path::Path) -> Option<(String, bool)> {
        match std::fs::read(path) {
            Ok(bytes) => {
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                self.send(Command::LoadState(bytes, name));
                None
            }
            Err(e) => Some((
                tr!(
                    "Cannot read {path}: {error}",
                    path = path.display(),
                    error = e
                ),
                true,
            )),
        }
    }

    /// Fetches the last snapshot and notes the changed bytes. Returns the
    /// emulator thread's message, if any.
    pub fn update(&mut self, now: f64) -> Option<(String, bool)> {
        let message = self.fetch(now);
        if self.has_crashed() {
            // The last state stays on screen, but nothing runs any more.
            self.snap.running = false;
            self.snap.rewinding = false;
        }
        message
    }

    /// The emulator thread crashed: commands are lost until
    /// [`Self::start_again`].
    pub fn has_crashed(&self) -> bool {
        self.emulator.has_crashed()
    }

    /// Replaces the machine of a crashed thread with a new one, stopped, and
    /// gives it what this view had sent to the other. The project's settings
    /// and the breakpoints are sent by the application.
    pub fn start_again(&mut self, ctx: &egui::Context) {
        let (roms, rom_errors) = load_roms(&self.config_path);
        self.rom_errors = rom_errors;
        if let Some(a) = &self.audio {
            a.sink.clear();
        }
        self.emulator = start_emulator(
            ctx,
            &self.config_path,
            roms,
            self.audio.as_ref(),
            self.muted,
        );
        self.snap = self.emulator.snapshot();
        self.send(Command::SidModel(self.sid_model));
        // The pictures and the marks of the changed bytes go by the numbers
        // of the publications, which start again.
        self.changed_cpu = never_changed();
        self.changed_ram = never_changed();
        self.changed_ram1 = never_changed();
        self.screen_key = None;
        self.vdc_version = 0;
        // What was being typed was for the other machine.
        self.reg_edit = None;
        self.mem_edit = Default::default();
        // Sent again by the next frame, as it is only sent when it changes.
        self.sid_scope_on = false;
        self.vdc_screen_on = false;
        self.drive_debug_on = false;
        self.history_on = false;
        self.snapshot_dir = None;
        self.light_pen = None;
        self.joy_mixer = Default::default();
        self.pointer_devices.forget_sent();
        self.send_held_keys(None);
    }

    /// Fetches the last snapshot, see [`Self::update`].
    fn fetch(&mut self, now: f64) -> Option<(String, bool)> {
        if self.emulator.version() == self.snap.version {
            return None;
        }
        let new = self.emulator.snapshot();
        self.keys.set_machine(new.machine);
        self.keys.set_editing(new.editing);
        for (i, changed) in self.changed_cpu.iter_mut().enumerate() {
            if new.cpu_view[i] != self.snap.cpu_view[i] {
                *changed = (new.version, now);
            }
        }
        for (i, changed) in self.changed_ram.iter_mut().enumerate() {
            if new.ram[i] != self.snap.ram[i] {
                *changed = (new.version, now);
            }
        }
        if let (Some(new1), Some(old1)) = (&new.ram1, &self.snap.ram1) {
            for (i, changed) in self.changed_ram1.iter_mut().enumerate() {
                if new1[i] != old1[i] {
                    *changed = (new.version, now);
                }
            }
        }
        let fresh = new.message_id != self.snap.message_id;
        self.snap = new;
        if fresh {
            self.snap.message.clone()
        } else {
            None
        }
    }

    // ------------------------------------------------------------------
    // Processor panels

    /// Registers, raster and cycles. The commands (run, step, reset…) are
    /// in the toolbar and the Emulator menu only.
    /// CPU panel; a click on a value or a flag changes it while paused
    /// (decision 0029). Returns a message for the status bar.
    pub fn cpu_section(&mut self, ui: &mut Ui) -> Option<(String, bool)> {
        let cpu = self.snap.cpu;
        let paused = !self.snap.running && !self.snap.idle;
        if !paused {
            self.reg_edit = None;
        }
        let mut message = None;
        if cpu.jammed {
            ui.colored_label(
                ui.visuals().error_fg_color,
                tr!("Processor halted (JAM opcode): reset the machine"),
            );
            ui.separator();
        }
        let refused = || {
            (
                tr!("Pause the program to change a register.").to_owned(),
                false,
            )
        };

        let mono = |t: String| RichText::new(t).monospace();
        egui::Grid::new("cpu-registers")
            .num_columns(3)
            .spacing([12.0, 2.0])
            .show(ui, |ui| {
                let rows = [
                    (Register::Pc, "PC", cpu.pc),
                    (Register::A, "A", u16::from(cpu.a)),
                    (Register::X, "X", u16::from(cpu.x)),
                    (Register::Y, "Y", u16::from(cpu.y)),
                    (Register::Sp, "SP", u16::from(cpu.sp)),
                    (Register::P, "P", u16::from(cpu.p)),
                ];
                for (register, name, value) in rows {
                    ui.label(name);
                    let digits = if register == Register::Pc { 4 } else { 2 };
                    match self.reg_edit.as_mut().filter(|(r, _)| *r == register) {
                        Some((_, text)) => {
                            let field = ui.add(
                                egui::TextEdit::singleline(text)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(if digits == 4 { 48.0 } else { 32.0 })
                                    .char_limit(5),
                            );
                            if !field.has_focus() && !field.lost_focus() {
                                field.request_focus();
                            }
                            let (enter, escape) = ui.input(|i| {
                                (
                                    i.key_pressed(egui::Key::Enter),
                                    i.key_pressed(egui::Key::Escape),
                                )
                            });
                            if field.lost_focus() && enter {
                                match parse_register(text, register.max()) {
                                    Ok(v) => {
                                        self.emulator.send(Command::SetRegister(register, v));
                                        self.reg_edit = None;
                                    }
                                    Err(e) => {
                                        message = Some((e, true));
                                        field.request_focus();
                                    }
                                }
                            } else if escape || field.lost_focus() {
                                self.reg_edit = None;
                            }
                        }
                        None => {
                            let text = format!("${value:0digits$X}");
                            let r = ui
                                .add(egui::Label::new(mono(text).strong()).sense(Sense::click()))
                                .on_hover_text(tr!("Click to change the value (program paused)"));
                            if r.hovered() && paused {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
                            }
                            if r.clicked() {
                                if paused {
                                    self.reg_edit = Some((register, format!("{value:0digits$X}")));
                                } else {
                                    message = Some(refused());
                                }
                            }
                        }
                    }
                    let v = value as u8;
                    match register {
                        Register::Pc => {
                            ui.label(
                                mono(self.symbols.name_for(cpu.pc).unwrap_or_default()).weak(),
                            );
                        }
                        Register::Sp => {
                            ui.label(
                                mono(tr!(
                                    "stack at {addr}",
                                    addr = format!("${:04X}", 0x0100 | u16::from(cpu.sp))
                                ))
                                .weak(),
                            );
                        }
                        Register::P => {
                            if let Some(flag) = flags_row(ui, cpu.p) {
                                if paused {
                                    self.emulator.send(Command::SetRegister(
                                        Register::P,
                                        u16::from(cpu.p ^ flag),
                                    ));
                                } else {
                                    message = Some(refused());
                                }
                            }
                        }
                        _ => {
                            ui.label(mono(format!("{v:3}  %{v:08b}")).weak());
                        }
                    }
                    ui.end_row();
                }
            });
        let s = &self.snap;
        ui.label(tr!(
            "Raster: line {line}, cycle {cycle}",
            line = s.raster_line,
            cycle = s.raster_cycle
        ));
        let clock_hz = s.timing.clock_hz;
        let seconds = cpu.cycles as f64 / f64::from(clock_hz);
        ui.label(tr!(
            "Cycles: {cycles}  ({seconds} s at {khz} kHz)",
            cycles = group_digits(cpu.cycles),
            seconds = format!("{seconds:.3}"),
            khz = clock_hz / 1000
        ));
        message
    }

    pub fn port_section(&self, ui: &mut Ui) {
        let s = &self.snap;
        let mono = |t: String| RichText::new(t).monospace();
        egui::Grid::new("cpu-port")
            .num_columns(3)
            .spacing([12.0, 2.0])
            .show(ui, |ui| {
                ui.label(tr!("$00 direction"));
                ui.label(mono(format!("${:02X}", s.port_ddr)));
                ui.label(mono(format!("%{:08b}", s.port_ddr)).weak());
                ui.end_row();
                ui.label(tr!("$01 data"));
                ui.label(mono(format!("${:02X}", s.port_data)));
                ui.label(mono(tr!("read {value}", value = format!("${:02X}", s.port_read))).weak());
                ui.end_row();
            });
        if let Some(ted) = &s.ted {
            self.ted_port_section(ui, ted);
            return;
        }
        ui.horizontal(|ui| {
            for (name, bit) in [("LORAM", LORAM), ("HIRAM", HIRAM), ("CHAREN", CHAREN)] {
                bit_box(
                    ui,
                    name,
                    s.banking & bit != 0,
                    tr!("Banking line (port pin)"),
                );
            }
        });
        if s.cartridge.is_some() {
            ui.horizontal(|ui| {
                for (name, high) in [("EXROM", s.cart_lines.exrom), ("GAME", s.cart_lines.game)] {
                    bit_box(ui, name, high, tr!("Cartridge line (active at 0)"));
                }
            });
        }
        let region = |addr| s.regions.at(addr).label();
        egui::Grid::new("cpu-map")
            .num_columns(2)
            .spacing([12.0, 0.0])
            .show(ui, |ui| {
                for (range, addr) in [
                    ("$8000-$9FFF", 0x8000),
                    ("$A000-$BFFF", 0xa000),
                    ("$D000-$DFFF", 0xd000),
                    ("$E000-$FFFF", 0xe000),
                ] {
                    ui.label(mono(range.into()));
                    ui.label(region(addr));
                    ui.end_row();
                }
            });
        ui.horizontal(|ui| {
            ui.label(tr!("ROM:"));
            for (name, ok) in [
                ("KERNAL", s.roms.kernal),
                ("BASIC", s.roms.basic),
                ("CHARGEN", s.roms.chargen),
            ] {
                let (mark, color) = if ok {
                    (Symbol::Check, crate::theme::success_color())
                } else {
                    (Symbol::Cross, ui.visuals().error_fg_color)
                };
                crate::icons::symbol_label(ui, mark, color, name, false);
            }
            // Optional: without it, simply no drive.
            let (mark, color) = if s.roms.drive {
                (Symbol::Check, crate::theme::success_color())
            } else {
                (Symbol::Minus, ui.visuals().weak_text_color())
            };
            crate::icons::symbol_label(ui, mark, color, "1541", false)
                .on_hover_text(tr!("1541 drive ROM, optional"));
        });
        for e in &self.rom_errors {
            ui.label(RichText::new(e).small().color(ui.visuals().warn_fg_color));
        }
    }

    /// Rest of the processor port panel on a C16 or Plus/4: the lines of the
    /// 7501/8501 port, the ROM map and the ROMs.
    fn ted_port_section(&self, ui: &mut Ui, ted: &c64_core::ted::TedView) {
        let s = &self.snap;
        let port = s.port_read;
        ui.horizontal(|ui| {
            let out = tr!("Serial bus output (line low when the bit is set)");
            bit_box(ui, "DATA", port & 0x01 != 0, out);
            bit_box(ui, "CLK", port & 0x02 != 0, out);
            bit_box(ui, "ATN", port & 0x04 != 0, out);
            bit_box(
                ui,
                "MOTOR",
                port & 0x08 == 0,
                tr!("Datasette motor (on when the bit is 0)"),
            );
        });
        ui.horizontal(|ui| {
            bit_box(ui, "TAPE", port & 0x10 != 0, tr!("Datasette read line"));
            let input = tr!("Serial bus input (1 when the line is free)");
            bit_box(ui, "CLK IN", port & 0x40 != 0, input);
            bit_box(ui, "DATA IN", port & 0x80 != 0, input);
        });
        crate::ted_ui::rom_map(ui, ted, s.machine == c64_core::Machine::Plus4);
        ui.horizontal(|ui| {
            ui.label(tr!("ROM:"));
            let (mark, color) = if s.roms.ted {
                (Symbol::Check, crate::theme::success_color())
            } else {
                (Symbol::Cross, ui.visuals().error_fg_color)
            };
            crate::icons::symbol_label(ui, mark, color, "KERNAL, BASIC 3.5", false);
        });
    }

    /// Disassembly from the PC; a click on a line sets or clears a
    /// breakpoint at that address.
    pub fn disasm_section(
        &self,
        ui: &mut Ui,
        breakpoints: &std::collections::HashSet<u16>,
        actions: &mut Vec<EmuAction>,
    ) {
        let view = &self.snap.cpu_view;
        let mut addr = self.snap.cpu.pc;
        let bp_color = Color32::from_rgb(0xe0, 0x40, 0x40);
        let label_color = ui.visuals().warn_fg_color;
        for i in 0..12 {
            let ins = c64_debug::disassemble(addr, |a| view[a as usize]);
            for name in self.symbols.labels_at(addr) {
                ui.label(
                    RichText::new(format!("   {name}:"))
                        .monospace()
                        .color(label_color),
                );
            }
            let has_bp = breakpoints.contains(&addr);
            let mut text = RichText::new(format!(
                "{addr:04X}  {:<8}  {}",
                ins.hex(),
                ins.text_with(&self.symbols)
            ))
            .monospace();
            if i == 0 {
                text = text.strong().color(ui.visuals().hyperlink_color);
            } else if ins.illegal {
                text = text.color(ui.visuals().warn_fg_color);
            }
            let clicked = ui
                .horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let size = egui::TextStyle::Monospace.resolve(ui.style()).size;
                    let bp = if has_bp {
                        bp_color
                    } else {
                        Color32::TRANSPARENT
                    };
                    let dot = crate::icons::symbol_image_sized(ui, Symbol::Dot, bp, size);
                    let a = ui.add(dot.sense(egui::Sense::click()));
                    let pc = if i == 0 {
                        ui.visuals().hyperlink_color
                    } else {
                        Color32::TRANSPARENT
                    };
                    let marker = crate::icons::symbol_image_sized(ui, Symbol::Play, pc, size);
                    let m = ui.add(marker.sense(egui::Sense::click()));
                    let b = ui.add(egui::Label::new(text).sense(egui::Sense::click()));
                    (a | m | b)
                        .on_hover_text(tr!("Click: set or clear a breakpoint"))
                        .clicked()
                })
                .inner;
            if clicked {
                actions.push(EmuAction::ToggleBreakpoint(addr));
            }
            addr = addr.wrapping_add(ins.len());
        }
    }

    pub fn stack_section(&self, ui: &mut Ui) {
        let sp = self.snap.cpu.sp;
        let used = 0xff - sp as usize;
        if used == 0 {
            ui.label(RichText::new(tr!("Empty stack.")).weak());
            return;
        }
        for i in 1..=used.min(16) {
            let addr = 0x0100 + sp as usize + i;
            ui.label(
                RichText::new(format!("${addr:04X}  ${:02X}", self.snap.ram[addr])).monospace(),
            );
        }
    }

    // ------------------------------------------------------------------
    // C64 screen

    /// VIC-II frame in RGB colors (384 × 272 on PAL).
    fn frame_image(&self) -> egui::ColorImage {
        let t = self.snap.timing;
        let ted = self.snap.machine.has_ted();
        let pixels = self
            .snap
            .frame
            .iter()
            .map(|&i| screen_rgb(ted, i))
            .collect();
        egui::ColorImage::new([t.frame_width, t.frame_height], pixels)
    }

    /// Full raster (504 × 312 on PAL): one raster line per row, cycle 0 on the left
    /// (8 pixels per cycle). The line and frame blanking, which the frame
    /// does not show, are gray. When stopped, the frame is the one being
    /// drawn.
    fn raster_image(&self) -> egui::ColorImage {
        let frame = self
            .snap
            .frame_in_progress
            .as_ref()
            .unwrap_or(&self.snap.frame);
        let t = self.snap.timing;
        let (line_pixels, frame_left, width) = (t.line_pixels(), t.frame_left(), t.frame_width);
        let lines = t.lines_per_frame as usize;
        let ted = self.snap.machine.has_ted();
        let mut pixels = Vec::with_capacity(line_pixels * lines);
        for y in 0..lines {
            // On NTSC the image goes on into the first lines of the frame.
            let row = t.frame_row(y as u16);
            for x in 0..line_pixels {
                let column = (frame_left..frame_left + width).contains(&x);
                pixels.push(if let (Some(row), true) = (row, column) {
                    screen_rgb(ted, frame[row * width + x - frame_left])
                } else if (x / 8 + y / 8) % 2 == 0 {
                    Color32::from_gray(38)
                } else {
                    Color32::from_gray(46)
                });
            }
        }
        egui::ColorImage::new([line_pixels, lines], pixels)
    }

    /// Updates the picture of the screen (normal frame or full raster).
    fn update_screen_picture(&mut self) {
        let beam = self.show_beam;
        let key = (
            self.snap.frame_count,
            if beam { self.snap.version } else { 0 },
            beam,
        );
        if self.screen_key != Some(key) {
            let image = if beam {
                self.raster_image()
            } else {
                self.frame_image()
            };
            self.screen_picture.set(image);
            self.screen_key = Some(key);
        }
    }

    /// Updates the picture of the 80-column screen, if the emulator publishes it.
    fn update_vdc_picture(&mut self) {
        let Some(frame) = &self.snap.vdc_frame else {
            return;
        };
        if self.vdc_picture.is_empty() || self.vdc_version != self.snap.version {
            let rgba: Vec<u8> = frame
                .pixels
                .iter()
                .flat_map(|&i| {
                    let [r, g, b] = c64_core::vdc::RGBI[usize::from(i & 15)];
                    [r, g, b, 255]
                })
                .collect();
            self.vdc_picture
                .set(egui::ColorImage::from_rgba_unmultiplied(
                    [frame.width, frame.height],
                    &rgba,
                ));
            self.vdc_version = self.snap.version;
        }
    }

    /// Size of the picture of the 80-column screen: pixels twice as high as
    /// wide, as on the monitor.
    fn vdc_size(&self) -> Option<egui::Vec2> {
        let frame = self.snap.vdc_frame.as_ref()?;
        Some(egui::vec2(frame.width as f32, 2.0 * frame.height as f32))
    }

    /// CRT effect shown from now on.
    pub fn set_crt(&mut self, crt: crate::crt::Crt) {
        self.crt = crt;
    }

    /// Picture of a screen, `size` large: a click gives it the PC keyboard,
    /// whose keys are added to `keys`, and the PC mouse over it drives the
    /// pointer devices. Returns its response.
    fn screen_image(
        &mut self,
        ui: &mut Ui,
        screen: ScreenId,
        size: egui::Vec2,
        keys: &mut Vec<crate::keymap::KeyCommand>,
    ) -> egui::Response {
        let (rect, r) = ui.allocate_exact_size(size, Sense::click());
        let main = screen == ScreenId::Main;
        let beam = main && self.show_beam;
        // The beam is placed on the exact pixels: no effect on the full raster.
        let crt = crate::crt::Crt {
            enabled: self.crt.enabled && !beam,
            // The 80 columns go to the monitor as RGBI, not as a composite signal.
            color_bleed: if main { self.crt.color_bleed } else { 0 },
            ..self.crt
        };
        let picture = if main {
            &mut self.screen_picture
        } else {
            &mut self.vdc_picture
        };
        picture.paint(ui.painter(), rect, &crt);
        if r.clicked() || self.focus_screen.take_if(|s| *s == screen).is_some() {
            r.request_focus();
        }
        let devices = self.plugged_devices();
        if main
            && devices.iter().any(|d| d.uses_pointer())
            && let Some(pos) = r.hover_pos()
        {
            let buttons = ui.input(|i| [i.pointer.primary_down(), i.pointer.secondary_down()]);
            let (width, height) = self.screen_size();
            let picture = egui::vec2(width, height);
            let pointer = crate::joystick::Pointer {
                pos: (crt.picture_pos(rect, pos) * picture).to_pos2(),
                size: picture,
            };
            self.pointer = Some((pointer, buttons));
            // The C64 draws its own pointer.
            if devices.contains(&crate::joystick::Device::Mouse) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::None);
            }
            if devices[0] == crate::joystick::Device::LightPen && !beam {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
        }
        if beam {
            draw_beam(
                ui,
                rect,
                self.snap.timing.line_pixels(),
                self.snap.raster_line,
                self.snap.raster_cycle,
            );
        }
        if r.has_focus() {
            self.frame_captured = true;
            self.last_screen = screen;
            // Tab, arrows and Escape go to the C64, not to navigation.
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    r.id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                )
            });
            let (events, modifiers) = ui.input(|i| (i.events.clone(), i.modifiers));
            keys.extend(self.keys.update(&events, modifiers));
        }
        r
    }

    /// Frame around the screen that has the keyboard, in its panel.
    fn outline_focused(ui: &Ui, r: &egui::Response) {
        if r.has_focus() {
            ui.painter().rect_stroke(
                r.rect,
                0.0,
                (2.0, ui.visuals().warn_fg_color),
                egui::StrokeKind::Outside,
            );
        }
    }

    /// Size of the picture in pixels of the machine.
    fn screen_size(&self) -> (f32, f32) {
        let t = self.snap.timing;
        if self.show_beam {
            (t.line_pixels() as f32, t.lines_per_frame as f32)
        } else {
            (t.frame_width as f32, t.frame_height as f32)
        }
    }

    /// Proportions of the picture on the display: those of a television set, but square pixels
    /// for the full raster.
    fn screen_shape(&self) -> egui::Vec2 {
        let (width, height) = self.screen_size();
        let aspect = if self.show_beam {
            1.0
        } else {
            self.snap.timing.pixel_aspect()
        };
        egui::vec2(width * aspect, height)
    }

    /// C64 screen (in a panel or a window): the frame keeps its proportions
    /// and sharp pixels, whatever the size. Returns a status message.
    pub fn screen_panel(&mut self, ui: &mut Ui) -> Option<(String, bool)> {
        self.update_screen_picture();
        self.screen_body(ui)
    }

    /// To call once per frame, after the screen (docked, floating or
    /// hidden): releases the C64 keyboard if the screen lost the focus.
    pub fn finish_screen(&mut self, ctx: &egui::Context) -> Option<(String, bool)> {
        let captured = std::mem::take(&mut self.frame_captured);
        self.set_keyboard_captured(captured);
        // The on-screen paddle was not drawn: it gives the pointer back.
        let shown = std::mem::take(&mut self.paddle_shown);
        for ((shown, paddle), fire) in shown
            .into_iter()
            .zip(&mut self.screen_paddle)
            .zip(&mut self.paddle_fire)
        {
            if !shown {
                paddle.unlock(ctx);
                *fire = false;
            }
        }
        self.update_joysticks(ctx);
        self.poll_recording(ctx)
    }

    // ------------------------------------------------------------------
    // Video recording

    /// A video recording is in progress (stop not requested).
    pub fn is_recording(&self) -> bool {
        matches!(self.recording, Some((_, false)))
    }

    /// Stops the recording: the file is then finished, see `poll_recording`.
    pub fn stop_recording(&mut self) {
        if let Some((_, stopping @ false)) = &mut self.recording {
            *stopping = true;
            self.send(Command::Record(None));
        }
    }

    /// Kinds of video, with the text of their menu item.
    pub fn video_formats(&self) -> [(Format, String); 3] {
        Format::ALL.map(|f| (f, f.label(self.snap.timing)))
    }

    /// Starts a recording, after choosing the file.
    pub fn start_recording(&mut self, format: Format) -> Option<(String, bool)> {
        // A file is being finished.
        if self.recording.is_some() {
            return None;
        }
        let extension = format.extension();
        let kind = match format {
            Format::Mp4 { .. } => tr!("MP4 video"),
            Format::Gif => tr!("Animated GIF"),
        };
        let path = crate::centering::file_dialog()
            .set_title(tr!("Record a video of the screen"))
            .set_file_name(format!("c64-screen.{extension}"))
            .add_filter(kind, &[extension])
            .save_file()?;
        let (machine, timing) = (self.snap.machine, self.snap.timing);
        Some(
            match crate::video::Recording::start(&path, format, machine, timing) {
                Ok((rec, sink)) => {
                    self.emulator.send(Command::Record(Some(sink)));
                    self.recording = Some((rec, false));
                    (
                        tr!(
                            "Recording video to {path}. Pausing the emulation also pauses \
                             the recording.",
                            path = path.display()
                        ),
                        false,
                    )
                }
                Err(e) => (tr!("Cannot record: {error}", error = e), true),
            },
        )
    }

    /// Ends the recording when the file is completed (or the writing
    /// failed).
    fn poll_recording(&mut self, ctx: &egui::Context) -> Option<(String, bool)> {
        let (rec, stopping) = self.recording.as_ref()?;
        if !rec.is_finished() {
            if *stopping {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
            return None;
        }
        let stopping = *stopping;
        let (rec, _) = self.recording.take()?;
        if !stopping {
            // Write error during the recording.
            self.send(Command::Record(None));
        }
        let path = rec.path().to_owned();
        let seconds = rec.seconds();
        Some(match rec.join() {
            Ok(()) => {
                let size = std::fs::metadata(&path).map_or(0, |m| m.len());
                (
                    tr!(
                        "Video saved: {path} ({seconds} s, {size} KB).",
                        path = path.display(),
                        seconds = format!("{seconds:.1}"),
                        size = size.div_ceil(1024)
                    ),
                    false,
                )
            }
            Err(e) => (
                tr!(
                    "Recording of {path} interrupted: {error}",
                    path = path.display(),
                    error = e
                ),
                true,
            ),
        })
    }

    /// The joystick panel is not shown: the mouse no longer holds anything.
    pub fn hide_joystick_panel(&mut self) {
        self.screen_joy_bits = [0; 2];
    }

    fn screen_body(&mut self, ui: &mut Ui) -> Option<(String, bool)> {
        let beam = self.show_beam;
        let picture = self.screen_shape();
        let mut message = None;
        let mut key_cmds = Vec::new();
        let mut show_beam = self.show_beam;
        let (raster_line, raster_cycle) = (self.snap.raster_line, self.snap.raster_cycle);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(tr!("Frame {n}", n = self.snap.frame_count))
                    .small()
                    .weak(),
            );
            // One capture button: PNG screenshot, videos in its drop-down;
            // while recording, the button stops the video.
            match &self.recording {
                Some((rec, false)) => {
                    let color = ui.visuals().error_fg_color;
                    let text = RichText::new(tr!(
                        "Stop the video ({seconds} s)",
                        seconds = format!("{:.1}", rec.seconds())
                    ))
                    .color(color);
                    let image = crate::icons::symbol_image(ui, Symbol::Stop, color);
                    if ui
                        .button((image, text))
                        .on_hover_text(tr!("Recording to {path}", path = rec.path().display()))
                        .clicked()
                    {
                        self.stop_recording();
                    }
                    // Duration counter.
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(200));
                }
                Some((_, true)) => {
                    ui.add_enabled(false, egui::Button::new(tr!("Finalising the video…")));
                }
                None => {
                    let mut png = false;
                    let mut video = None;
                    ui.scope(|ui| {
                        // The two halves of a split button.
                        ui.spacing_mut().item_spacing.x = 1.0;
                        let height = egui::vec2(0.0, ui.spacing().interact_size.y);
                        png = ui
                            .add(egui::Button::new(tr!("Save a PNG screenshot…")).min_size(height))
                            .clicked();
                        let arrow = egui::Button::new(crate::icons::symbol(ui, Symbol::DropDown))
                            .min_size(height);
                        egui::containers::menu::MenuButton::from_button(arrow)
                            .config(theme::menu_config())
                            .ui(ui, |ui| {
                                ui.set_min_width(220.0);
                                ui.weak(tr!("Record a video"));
                                for (format, label) in self.video_formats() {
                                    let color = ui.visuals().error_fg_color;
                                    let dot = crate::icons::symbol_image(ui, Symbol::Dot, color);
                                    if ui.button((dot, label)).clicked() {
                                        video = Some(format);
                                    }
                                }
                            })
                            .0
                            .on_hover_text(tr!("Other captures"));
                    });
                    if png {
                        message = self.save_screenshot();
                    }
                    if let Some(format) = video {
                        message = self.start_recording(format);
                    }
                }
            }
        });
        let mut port = self.joystick.keys_port();
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!("Joystick:"));
            port_combo(ui, "joystick-port", &mut port).on_hover_text(tr!(
                "Joystick controlled by the keyboard when the screen is active: {up} / {down} \
                 / {left} / {right}, fire: {fire}. Most games use port 2. Other controls: \
                 Joystick panel.",
                up = crate::joystick::key_label(self.joystick.keys[0]),
                down = crate::joystick::key_label(self.joystick.keys[1]),
                left = crate::joystick::key_label(self.joystick.keys[2]),
                right = crate::joystick::key_label(self.joystick.keys[3]),
                fire = crate::joystick::key_label(self.joystick.keys[4]),
            ));
            ui.separator();
            ui.checkbox(&mut show_beam, tr!("Show the beam position"))
                .on_hover_text(tr!(
                    "Shows the full raster with the current line and cycle. When stopped: \
                     current frame above the beam, previous frame below."
                ));
            if beam {
                ui.label(
                    RichText::new(tr!(
                        "Raster line {line} ({hex}), cycle {cycle}",
                        line = raster_line,
                        hex = format!("${raster_line:03X}"),
                        cycle = raster_cycle
                    ))
                    .monospace(),
                );
            }
        });
        // Under the screen, centered: where the keyboard goes.
        let hint = if self.keyboard_captured {
            RichText::new(tr!(
                "Keyboard connected to the {machine} — click outside the screen to release it",
                machine = self.snap.machine.name()
            ))
            .small()
            .color(ui.visuals().warn_fg_color)
        } else {
            RichText::new(tr!(
                "Click the screen to use the {machine} keyboard",
                machine = self.snap.machine.name()
            ))
            .small()
            .weak()
        };
        let hint_height =
            ui.text_style_height(&egui::TextStyle::Small) + ui.spacing().item_spacing.y;
        // The screen takes all the room left, as the panel sized it: taking
        // only the picture would let the panel shrink a little each frame.
        let area = ui.available_rect_before_wrap();
        let avail = area.size() - egui::vec2(0.0, hint_height);
        let size = picture * (avail / picture).min_elem().max(0.1);
        let builder = egui::UiBuilder::new()
            .max_rect(area)
            .layout(egui::Layout::top_down(egui::Align::Center));
        ui.scope_builder(builder, |ui| {
            ui.set_min_size(area.size());
            // Picture and hint centered together in the height.
            ui.add_space(((avail.y - size.y) / 2.0).max(0.0));
            let r = self.screen_image(ui, ScreenId::Main, size, &mut key_cmds);
            Self::outline_focused(ui, &r);
            if self.keyboard_captured {
                let color = ui.visuals().warn_fg_color;
                let size = egui::TextStyle::Small.resolve(ui.style()).size;
                let image = crate::icons::symbol_image_sized(ui, Symbol::Keyboard, color, size);
                ui.add(egui::WidgetAtom::new((image, hint)));
            } else {
                ui.label(hint);
            }
        });

        self.show_beam = show_beam;
        if port != self.joystick.keys_port() {
            let mut settings = self.joystick.clone();
            settings.set_keys_port(port);
            message = self.change_joystick(settings).or(message);
        }
        self.send_keys(key_cmds);
        message
    }

    /// The 80-column screen is drawn by the emulator only while its panel
    /// is shown.
    pub fn set_vdc_screen(&mut self, on: bool) {
        if on != self.vdc_screen_on {
            self.vdc_screen_on = on;
            self.send(Command::VdcScreen(on));
        }
    }

    /// The emulated machine is a C128.
    pub fn is_c128(&self) -> bool {
        self.snap.machine == c64_core::Machine::C128
    }

    /// Panel of the 80-column screen of a C128 (VDC 8563, decision 0021):
    /// its picture, which takes the keyboard when clicked, as the C64 screen
    /// does.
    pub fn vdc_panel(&mut self, ui: &mut Ui) {
        let Some(picture) = self.vdc_size() else {
            ui.label(tr!(
                "The 80-column screen is shown while the emulation is running."
            ));
            return;
        };
        self.update_vdc_picture();
        let hint_height =
            ui.text_style_height(&egui::TextStyle::Small) + ui.spacing().item_spacing.y;
        let avail = ui.available_size() - egui::vec2(0.0, hint_height);
        let scale = (avail / picture).min_elem().max(0.1);
        let size = picture * scale;
        let mut key_cmds = Vec::new();
        ui.vertical_centered(|ui| {
            let r = self.screen_image(ui, ScreenId::Vdc, size, &mut key_cmds);
            Self::outline_focused(ui, &r);
            let hint = if r.has_focus() {
                RichText::new(tr!(
                    "Keyboard connected to the {machine} — click outside the screen to \
                     release it",
                    machine = self.snap.machine.name()
                ))
                .small()
                .color(ui.visuals().warn_fg_color)
            } else {
                RichText::new(tr!(
                    "Click the screen to use the {machine} keyboard",
                    machine = self.snap.machine.name()
                ))
                .small()
                .weak()
            };
            ui.label(hint);
        });
        self.send_keys(key_cmds);
    }

    /// The SID oscilloscope only runs in the emulator while its voices are
    /// shown.
    /// The 1541's processor and memory are published while one of its
    /// panels is open.
    pub fn set_drive_debug(&mut self, on: bool) {
        if on != self.drive_debug_on {
            self.drive_debug_on = on;
            self.send(Command::DriveDebug(on));
        }
    }

    pub fn drive_cpu_panel(&self, ui: &mut Ui) {
        self.drive_panels.cpu(ui, &self.snap, &self.symbols);
    }

    pub fn drive_disasm_panel(
        &self,
        ui: &mut Ui,
        breakpoints: &std::collections::HashSet<u16>,
        actions: &mut Vec<EmuAction>,
    ) {
        self.drive_panels
            .disasm(ui, &self.snap, &self.symbols, breakpoints, actions);
    }

    pub fn drive_memory_panel(&mut self, ui: &mut Ui) -> Option<(String, bool)> {
        let emulator = &self.emulator;
        self.drive_panels
            .memory(ui, &self.snap, &self.symbols, &|c| emulator.send(c))
    }

    pub fn set_sid_scope(&mut self, on: bool) {
        if on != self.sid_scope_on {
            self.sid_scope_on = on;
            self.send(Command::SidScope(on));
        }
    }

    /// Quick slots kept in this folder (the project's), or only in memory.
    pub fn set_snapshot_folder(&mut self, dir: Option<std::path::PathBuf>) {
        if dir != self.snapshot_dir {
            self.snapshot_dir = dir.clone();
            self.send(Command::SnapshotFolder(dir));
        }
    }

    /// The execution history is recorded only while it is shown (decision
    /// 0029).
    pub fn set_history(&mut self, on: bool) {
        if on != self.history_on {
            self.history_on = on;
            self.send(Command::History(on));
        }
    }

    /// SID voices (in a panel or a window).
    pub fn sid_panel(&self, ui: &mut Ui) {
        crate::sid_ui::show(ui, &self.snap);
    }

    /// Registers, timers, sound and ROM map of the TED (C16, Plus/4).
    pub fn ted_panel(&self, ui: &mut Ui) {
        crate::ted_ui::show(ui, &self.snap);
    }

    /// VIC-II memory (in a panel or a window). True when the user clicked
    /// an address: it is selected in the memory view, which must be opened.
    pub fn vic_panel(&mut self, ui: &mut Ui) -> bool {
        let chargen = self.chargen.as_deref();
        let Some(addr) = crate::vic_ui::show(ui, &self.snap, chargen, &mut self.vic_ui) else {
            return false;
        };
        // The VIC-II always reads the RAM: show it even under a ROM or I/O.
        if self.cpu_region(addr) != Region::Ram {
            self.mem_view = MemView::Ram;
        }
        self.show_address(addr);
        true
    }

    fn set_keyboard_captured(&mut self, captured: bool) {
        if self.keyboard_captured && !captured {
            let cmds = self.keys.release_all();
            self.send_keys(cmds);
        }
        self.keyboard_captured = captured;
    }

    /// PNG screenshot of the current frame, in 384 × 272, to compare with VICE.
    fn save_screenshot(&self) -> Option<(String, bool)> {
        let path = crate::centering::file_dialog()
            .set_title(tr!("Save a screenshot"))
            .set_file_name("c64-screen.png")
            .add_filter(tr!("PNG image"), &["png"])
            .save_file()?;
        let rgb: Vec<u8> = self
            .snap
            .frame
            .iter()
            .flat_map(|&i| screen_rgb(self.snap.machine.has_ted(), i).to_array()[..3].to_vec())
            .collect();
        let result = (|| -> Result<(), String> {
            let file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
            let mut encoder = png::Encoder::new(
                std::io::BufWriter::new(file),
                self.snap.timing.frame_width as u32,
                self.snap.timing.frame_height as u32,
            );
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
            writer.write_image_data(&rgb).map_err(|e| e.to_string())
        })();
        Some(match result {
            Ok(()) => (
                tr!("Screenshot saved: {path}", path = path.display()),
                false,
            ),
            Err(e) => (tr!("Cannot take the screenshot: {error}", error = e), true),
        })
    }

    // ------------------------------------------------------------------
    // Memory panel

    /// Selects the byte at `addr` and scrolls the memory view to it.
    pub fn show_address(&mut self, addr: u16) {
        self.selected = Some(addr);
        // One row above it: the edge of the scroll area is faded.
        self.scroll_to_row = Some((usize::from(addr) / BYTES_PER_ROW).saturating_sub(1));
        self.reveal_selected = true;
    }

    fn cpu_region(&self, addr: u16) -> Region {
        self.snap.regions.at(addr)
    }

    /// Bank shown at `addr` in the current view.
    fn mem_bank(&self, addr: u16) -> Bank {
        match self.mem_view {
            MemView::Ram | MemView::Ram1 => Bank::Ram,
            MemView::Cpu => match self.cpu_region(addr) {
                // The documentation describes the C64 alone: under a
                // cartridge, the RAM zones.
                Region::Ram | Region::RomL | Region::RomH | Region::Open => Bank::Ram,
                Region::Basic => Bank::Basic,
                Region::Kernal => Bank::Kernal,
                Region::Chargen => Bank::Chargen,
                Region::Io => Bank::Io,
            },
        }
    }

    /// Memory that an edit of the byte shown at `addr` writes to, or why it
    /// cannot be edited.
    fn poke_target(&self, addr: u16) -> Result<PokeTarget, String> {
        if self.snap.running || self.snap.idle {
            return Err(tr!("The memory can only be edited while the emulation is paused.").into());
        }
        let cart = matches!(
            self.cpu_region(addr),
            Region::RomL | Region::RomH | Region::Open
        );
        match (self.mem_view, self.mem_bank(addr)) {
            (MemView::Ram, _) => Ok(PokeTarget::Ram),
            (MemView::Ram1, _) => Ok(PokeTarget::Ram1),
            (MemView::Cpu, _) if cart => Err(tr!(
                "{addr} is not RAM in the CPU view. Use the RAM view to edit it.",
                addr = format!("${addr:04X}")
            )),
            // $00 and $01 are the port of the processor.
            (MemView::Cpu, Bank::Ram) if addr > 1 => Ok(PokeTarget::CpuRam),
            (MemView::Cpu, Bank::Io) if (0xd800..=0xdbff).contains(&addr) => {
                Ok(PokeTarget::ColorRam)
            }
            _ => Err(tr!(
                "{addr} is not RAM in the CPU view. Use the RAM view to edit it.",
                addr = format!("${addr:04X}")
            )),
        }
    }

    /// Keyboard of the memory view: arrows, and hexadecimal digits typed
    /// over the selected byte.
    fn edit_memory(&mut self, ui: &Ui) -> Option<(String, bool)> {
        let mut message = None;
        let keys = ui.input(|i| memory_edit::edit_keys(&i.events, BYTES_PER_ROW as i32));
        for key in keys {
            let Some(addr) = self.selected else { break };
            let value = match key {
                EditKey::Move(delta) => {
                    self.mem_edit.cancel();
                    self.select_visible(memory_edit::moved(addr, delta));
                    continue;
                }
                EditKey::Erase => {
                    self.mem_edit.cancel();
                    continue;
                }
                EditKey::Digit(digit) => match self.poke_target(addr) {
                    Ok(_) => self.mem_edit.digit(addr, digit),
                    Err(e) => {
                        self.mem_edit.cancel();
                        message = Some((e, true));
                        None
                    }
                },
                EditKey::Confirm => self.mem_edit.confirm(addr),
            };
            if let Some(value) = value
                && let Ok(target) = self.poke_target(addr)
            {
                self.send(Command::Poke(target, addr, value));
                self.select_visible(memory_edit::moved(addr, 1));
            }
        }
        message
    }

    /// Selects the byte at `addr`, scrolling only if it is not visible.
    fn select_visible(&mut self, addr: u16) {
        self.selected = Some(addr);
        self.reveal_selected = true;
        let row = usize::from(addr) / BYTES_PER_ROW;
        if let Some(first) = memory_edit::scroll_target(row, &self.visible_rows) {
            self.scroll_to_row = Some(first);
        }
    }

    /// CHARGEN ROM for the text column of the memory view (`None`: Unicode
    /// characters instead).
    pub fn set_chargen(&mut self, chargen: Option<Vec<u8>>) {
        self.chargen = chargen;
        self.glyphs = None;
        self.virtual_keys.forget_glyphs();
    }

    /// KERNAL image, for the graphics drawn on the virtual keyboard.
    pub fn set_kernal(&mut self, kernal: Option<&[u8]>) {
        self.virtual_keys.tables = kernal.and_then(crate::keyboard_ui::KeyTables::from_kernal);
    }

    /// The virtual C64 keyboard (panel, decision 0015).
    pub fn keyboard_panel(&mut self, ui: &mut Ui) {
        let locks = self.is_c128().then_some(self.snap.c128_locks);
        let changes = self.virtual_keys.show(
            ui,
            self.snap.key_matrix,
            self.snap.restore,
            locks,
            self.chargen.as_deref(),
        );
        if let Some(down) = changes.restore {
            self.send(Command::Restore(down));
        }
        if let Some((caps_lock, display_80)) = changes.locks {
            self.send(Command::C128Locks {
                caps_lock,
                display_80,
            });
        }
        if changes.keys.is_some() {
            self.send_held_keys(None);
        }
    }

    /// Sends the keys held on the PC and on the virtual keyboard together
    /// (the emulator takes the whole set at once).
    fn send_held_keys(&self, shift: Option<bool>) {
        let mut keys = self.pc_keys.borrow().clone();
        for k in self.virtual_keys.held() {
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
        self.send(Command::HeldKeys { keys, shift });
    }

    /// `docs`: what the documentation packs say about memory, the only
    /// source of the zones and tooltips.
    /// Range selected in the memory view: one byte, or a Shift+click range.
    fn selected_range(&self) -> Option<(u16, u16)> {
        let start = self.selected?;
        let end = self.range_end.unwrap_or(start);
        Some((start.min(end), start.max(end)))
    }

    /// `watched`: memory breakpoints, underlined; the context menu of a byte
    /// adds or removes them through `actions` (decision 0029).
    pub fn memory_panel(
        &mut self,
        ui: &mut Ui,
        now: f64,
        docs: &MemoryIndex,
        watched: &[(u16, u16, AccessKind)],
        actions: &mut Vec<EmuAction>,
    ) -> Option<(String, bool)> {
        let mut message = None;
        // The memory packs describe the C64 (and the C128's C64 part): their
        // zones would be wrong on a C16 or Plus/4, whose map is in the
        // prose of its own document.
        let ted = self.snap.machine.has_ted();
        let documented = !docs.is_empty() && !ted;
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut self.mem_view, MemView::Cpu, tr!("CPU view"))
                .on_hover_text(tr!(
                    "Memory as seen by the processor, with banking (ROM, I/O)"
                ));
            if self.snap.ram1.is_some() {
                ui.radio_value(&mut self.mem_view, MemView::Ram, "RAM 0")
                    .on_hover_text(tr!("RAM content, including under the ROMs"));
                ui.radio_value(&mut self.mem_view, MemView::Ram1, "RAM 1")
                    .on_hover_text(tr!("Second RAM bank of the C128"));
            } else {
                if self.mem_view == MemView::Ram1 {
                    self.mem_view = MemView::Ram;
                }
                ui.radio_value(&mut self.mem_view, MemView::Ram, "RAM")
                    .on_hover_text(tr!("RAM content, including under the ROMs"));
            }
            ui.separator();
            // Without documentation: unticked and disabled, the preference
            // is kept.
            let mut zones = self.show_zones && documented;
            let toggle = ui
                .add_enabled(documented, egui::Checkbox::new(&mut zones, tr!("Zones")))
                .on_hover_text(tr!(
                    "Shows the memory zones, and the description of the known addresses on \
                     hover"
                ))
                .on_disabled_hover_text(if ted {
                    tr!(
                        "Not available for the C16 and the Plus/4. Their memory map is in \
                         Help ▸ Documentation."
                    )
                } else {
                    tr!(
                        "Requires a documentation pack with a memory map: see File ▸ Settings \
                         ▸ Tools ▸ Documentation."
                    )
                });
            if toggle.changed() {
                self.show_zones = zones;
                if let Err(e) = crate::config::write_memory_zones(&self.config_path, zones) {
                    message = Some((e, true));
                }
            }
            ui.separator();
            ui.label(tr!("Text"));
            let before = self.mem_text;
            egui::ComboBox::from_id_salt("memory-text")
                .selected_text(self.mem_text.label())
                .show_ui(ui, |ui| {
                    for t in MemText::ALL {
                        ui.selectable_value(&mut self.mem_text, t, t.label());
                    }
                })
                .response
                .on_hover_text(tr!(
                    "Encoding of the characters at the end of each row: screen codes, PETSCII \
                     or ASCII"
                ));
            if self.mem_text != before
                && let Err(e) =
                    crate::config::write_memory_text(&self.config_path, self.mem_text.key())
            {
                message = Some((e, true));
            }
            ui.separator();
            ui.label(tr!("Go to"));
            let mut edit = egui::TextEdit::singleline(&mut self.goto_text)
                .desired_width(110.0)
                .hint_text(tr!("$0810, label"))
                .font(egui::TextStyle::Monospace);
            if self.goto_error {
                edit = edit.text_color(ui.visuals().error_fg_color);
            }
            let edit = ui.add(edit).on_hover_text(tr!(
                "Address in hexadecimal ($C000 or C000) or decimal (#49152), or label or \
                 constant, with an optional offset (table+8). On a C128, 1:$4000 shows RAM \
                 bank 1."
            ));
            if edit.changed() {
                self.goto_error = false;
            }
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("OK").clicked() || enter {
                // On a C128, "0:" or "1:" before the address chooses a RAM
                // bank (decision 0021).
                let text = self.goto_text.trim();
                let (bank, text) = match text.split_once(':') {
                    Some((b @ ("0" | "1"), rest)) if self.snap.ram1.is_some() => {
                        (Some(b == "1"), rest.trim())
                    }
                    _ => (None, text),
                };
                match self.symbols.resolve(text) {
                    Some(addr) => {
                        if let Some(one) = bank {
                            self.mem_view = if one { MemView::Ram1 } else { MemView::Ram };
                        }
                        self.scroll_to_row = Some(addr as usize / BYTES_PER_ROW);
                    }
                    None => self.goto_error = true,
                }
            }
            if self.goto_error {
                ui.colored_label(ui.visuals().error_fg_color, tr!("unknown"));
            }
            let basic = self.snap.machine.rom().basic_start;
            // Text screen after a start.
            let screen = if ted { 0x0c00 } else { 0x0400 };
            for (label, addr) in [
                (tr!("Zero page"), 0x0000u16),
                (tr!("Stack"), 0x0100),
                (tr!("Screen"), screen),
                ("BASIC", basic),
            ] {
                if ui.button(label).clicked() {
                    self.scroll_to_row = Some(addr as usize / BYTES_PER_ROW);
                }
            }
            if ui.button("PC").clicked() {
                self.scroll_to_row = Some(self.snap.cpu.pc as usize / BYTES_PER_ROW);
            }
        });
        ui.separator();

        // The rows are only laid out when visible: the keyboard focus belongs
        // to an invisible widget that is always there.
        let focus = ui.interact(
            egui::Rect::from_min_size(ui.cursor().min, egui::Vec2::ZERO),
            ui.scope_id().with("memory-edit"),
            Sense::focusable_noninteractive(),
        );
        if focus.has_focus() {
            // The arrows move the selection, not the focus.
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    focus.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                )
            });
            message = self.edit_memory(ui).or(message);
        } else {
            self.mem_edit.cancel();
        }

        let font = FontId::monospace(12.5);
        let row_height = ui.fonts_mut(|f| f.row_height(&font));
        let spacing = ui.spacing().item_spacing.y;
        // Horizontal scrolling too: symbol names at the end of a row must not
        // widen the side bar.
        let mut area = egui::ScrollArea::both()
            .id_salt("memory")
            .auto_shrink(false);
        if let Some(row) = self.scroll_to_row.take() {
            area = area.vertical_scroll_offset(row as f32 * (row_height + spacing));
        }
        let dark = ui.visuals().dark_mode;
        let colors = MemColors::new(ui);
        let zones = (self.show_zones && documented).then(|| ZoneColors::new(docs, dark));
        if self.glyphs.is_none()
            && let Some(rom) = &self.chargen
        {
            self.glyphs = Some(glyph_texture(ui.ctx(), rom));
        }
        let glyphs = self
            .glyphs
            .as_ref()
            .filter(|_| self.mem_text != MemText::Ascii)
            .map(|t| t.id());
        let gutter = if zones.is_some() {
            memory_zones::GUTTER
        } else {
            0.0
        };
        area.show_rows(ui, row_height, ROWS, |ui, range| {
            // The first row entirely visible always names its zone.
            let mut named = false;
            self.visible_rows = range.clone();
            for row in range {
                let job = self.memory_row(row, gutter, &font, &colors, now, glyphs.is_some());
                let base = (row * BYTES_PER_ROW) as u16;
                let top = ui.cursor().min.y;
                // The zones are painted under the text, once it is placed.
                let under = ui.painter().add(egui::Shape::Noop);
                let galley = ui.painter().layout_job(job);
                let response = ui.add(egui::Label::new(galley.clone()).extend());
                let cells = memory_zones::cell_rects(&galley, response.rect, spacing);
                if let Some(texture) = glyphs {
                    self.paint_glyphs(ui, &galley, response.rect, row, texture, colors.address);
                }
                let shift = ui.input(|i| i.modifiers.shift);
                if response.clicked()
                    && shift
                    && self.selected.is_some()
                    && let Some(p) = response.interact_pointer_pos()
                    && let Some(i) = memory_zones::cell_at(&cells, p)
                {
                    // A range, for a memory breakpoint.
                    self.range_end = Some(base + i as u16);
                    self.mem_edit.cancel();
                } else if response.secondary_clicked()
                    && let Some(p) = response.interact_pointer_pos()
                    && let Some(i) = memory_zones::cell_at(&cells, p)
                {
                    let addr = base + i as u16;
                    let in_range = self
                        .selected_range()
                        .is_some_and(|(a, b)| (a..=b).contains(&addr));
                    if !in_range {
                        self.selected = Some(addr);
                        self.range_end = None;
                    }
                    self.mem_edit.cancel();
                    self.menu_range = self.selected_range();
                } else if response.clicked()
                    && let Some(p) = response.interact_pointer_pos()
                    && let Some(i) = memory_zones::cell_at(&cells, p)
                {
                    let addr = base + i as u16;
                    self.selected = Some(addr);
                    self.range_end = None;
                    self.mem_edit.cancel();
                    focus.request_focus();
                    if !self.snap.running && !self.snap.idle {
                        message = Some(match self.poke_target(addr) {
                            Ok(_) => (
                                tr!(
                                    "{addr}: enter the new value in hexadecimal.",
                                    addr = format!("${addr:04X}")
                                ),
                                false,
                            ),
                            Err(e) => (e, false),
                        });
                    }
                }
                let row_end = base.saturating_add(BYTES_PER_ROW as u16 - 1);
                // Memory breakpoints: underlined in red.
                for &(start, end, _) in watched {
                    for addr in start.max(base)..=end.min(row_end) {
                        if let Some(cell) = cells.get(usize::from(addr - base)) {
                            ui.painter().hline(
                                cell.x_range().shrink(3.0),
                                cell.bottom() - 3.0,
                                egui::Stroke::new(2.0, ui.visuals().error_fg_color),
                            );
                        }
                    }
                }
                if let Some((start, end)) = self.selected_range().filter(|(a, b)| a != b) {
                    for addr in start.max(base)..=end.min(row_end) {
                        if let Some(cell) = cells.get(usize::from(addr - base)) {
                            ui.painter().rect_filled(
                                *cell,
                                0.0,
                                ui.visuals().selection.bg_fill.gamma_multiply(0.35),
                            );
                        }
                    }
                }
                theme::context_menu(&response, |ui| {
                    let Some((start, end)) = self.menu_range else {
                        return;
                    };
                    let range = if start == end {
                        format!("${start:04X}")
                    } else {
                        format!("${start:04X}-${end:04X}")
                    };
                    theme::menu_heading(ui, &range);
                    let current = watched
                        .iter()
                        .find(|w| w.0 == start && w.1 == end)
                        .map(|w| w.2);
                    for (label, kind) in [
                        (tr!("Stop on write"), AccessKind::Write),
                        (tr!("Stop on read"), AccessKind::Read),
                        (tr!("Stop on read or write"), AccessKind::Both),
                    ] {
                        let r = ui.button(label);
                        theme::tick(ui, &r, theme::Mark::Dot, current == Some(kind));
                        if r.clicked() {
                            actions.push(EmuAction::MemoryBreak(start, end, Some(kind)));
                        }
                    }
                    if current.is_some() && ui.button(tr!("Remove the memory breakpoint")).clicked()
                    {
                        actions.push(EmuAction::MemoryBreak(start, end, None));
                    }
                });
                if let Some(cell) = self
                    .selected
                    .and_then(|addr| addr.checked_sub(base))
                    .and_then(|i| cells.get(usize::from(i)))
                {
                    ui.painter().rect_stroke(
                        *cell,
                        2.0,
                        egui::Stroke::new(
                            1.5,
                            if focus.has_focus() {
                                colors.focused
                            } else {
                                colors.selected
                            },
                        ),
                        egui::StrokeKind::Inside,
                    );
                    if std::mem::take(&mut self.reveal_selected) {
                        ui.scroll_to_rect(*cell, None);
                    }
                }
                let Some(zones) = &zones else {
                    continue;
                };
                let first = !named && top + row_height / 2.0 >= ui.clip_rect().min.y;
                named |= first;
                let bank = |addr| self.mem_bank(addr);
                let info = RowZones::new(docs, base, bank, first);
                ui.painter()
                    .set(under, egui::Shape::Vec(info.backgrounds(&cells, zones)));
                info.paint_name(ui, response.rect, zones);
                let bytes = self.view_bytes();
                info.tooltip(response, &cells, zones, |addr| bytes[usize::from(addr)]);
            }
        });
        message
    }

    /// Bytes shown by the memory view.
    fn view_bytes(&self) -> &[u8; 0x10000] {
        match (self.mem_view, &self.snap.ram1) {
            (MemView::Cpu, _) => &self.snap.cpu_view,
            (MemView::Ram1, Some(ram1)) => ram1,
            _ => &self.snap.ram,
        }
    }

    fn memory_row(
        &self,
        row: usize,
        gutter: f32,
        font: &FontId,
        c: &MemColors,
        now: f64,
        glyphs: bool,
    ) -> LayoutJob {
        let base = row * BYTES_PER_ROW;
        let bytes = self.view_bytes();
        let changed = match self.mem_view {
            MemView::Cpu => &self.changed_cpu,
            MemView::Ram => &self.changed_ram,
            MemView::Ram1 => &self.changed_ram1,
        };
        let mut job = LayoutJob::default();
        let fmt = |color: Color32| TextFormat::simple(font.clone(), color);
        job.append(&format!("{base:04X}  "), gutter, fmt(c.address));
        let pc = self.snap.cpu.pc as usize;
        for i in 0..BYTES_PER_ROW {
            let addr = base + i;
            let region = match self.mem_view {
                MemView::Cpu => self.cpu_region(addr as u16),
                MemView::Ram | MemView::Ram1 => Region::Ram,
            };
            let mut f = fmt(match region {
                Region::Ram => c.ram,
                Region::Io => c.io,
                _ => c.rom,
            });
            let (version, time) = changed[addr];
            let highlight = if self.snap.running {
                (1.0 - (now - time) / CHANGE_FADE_SECS).clamp(0.0, 1.0) as f32
            } else if version == self.snap.version && version > 0 {
                1.0
            } else {
                0.0
            };
            if highlight > 0.0 {
                f.background = c.changed.gamma_multiply(highlight);
                f.color = if c.dark {
                    Color32::WHITE
                } else {
                    Color32::BLACK
                };
            }
            if addr == pc {
                f.background = c.pc;
                f.color = Color32::BLACK;
            }
            // Byte marked by a label: underlined.
            if self.symbols.label_at(addr as u16).is_some() {
                f.underline = egui::Stroke::new(1.0, c.label);
            }
            let text = match self.mem_edit.pending_at(addr as u16) {
                Some(digit) => format!("{digit:X}_"),
                None => format!("{:02X}", bytes[addr]),
            };
            job.append(&text, 0.0, f);
            job.append(if i == 7 { "  " } else { " " }, 0.0, fmt(c.ram));
        }
        job.append(" ", 0.0, fmt(c.ram));
        let row_bytes = &bytes[base..base + BYTES_PER_ROW];
        let text: String = match self.mem_text {
            // Drawn over two columns per byte, once the row is placed.
            _ if glyphs => " ".repeat(2 * BYTES_PER_ROW),
            MemText::Ascii => row_bytes
                .iter()
                .map(|b| {
                    if (0x20..0x7f).contains(b) {
                        *b as char
                    } else {
                        '·'
                    }
                })
                .collect(),
            text => row_bytes
                .iter()
                .map(|&b| match text.screen_code(b) {
                    Some(code) => c64_debug::screen_code_to_char(code).0,
                    None => '·',
                })
                .collect(),
        };
        job.append(&text, 0.0, fmt(c.address));
        if let Some(names) = row_labels(&self.symbols, base as u16) {
            job.append(&format!("  {names}"), 0.0, fmt(c.label));
        }
        job
    }
}

impl EmuView {
    /// Text column of a row drawn with the C64 characters: two columns of
    /// the row text per byte.
    fn paint_glyphs(
        &self,
        ui: &Ui,
        galley: &egui::Galley,
        rect: egui::Rect,
        row: usize,
        texture: egui::TextureId,
        color: Color32,
    ) {
        let Some(line) = galley.rows.first() else {
            return;
        };
        let x = |i: usize| {
            line.glyphs
                .get(i)
                .map(|g| rect.min.x + line.pos.x + g.pos.x)
        };
        let (Some(start), Some(next)) = (x(TEXT_START), x(TEXT_START + 1)) else {
            return;
        };
        let cell = 2.0 * (next - start);
        let size = cell.min(rect.height()).floor();
        let bytes = self.view_bytes();
        let painter = ui.painter();
        for i in 0..BYTES_PER_ROW {
            let center = egui::pos2(start + cell * (i as f32 + 0.5), rect.center().y);
            match self.mem_text.screen_code(bytes[row * BYTES_PER_ROW + i]) {
                Some(code) => {
                    let (u, v) = (f32::from(code % 16) / 16.0, f32::from(code / 16) / 16.0);
                    let uv =
                        egui::Rect::from_min_size(egui::pos2(u, v), egui::vec2(1.0, 1.0) / 16.0);
                    let at = egui::Rect::from_center_size(center, egui::Vec2::splat(size));
                    painter.image(texture, at, uv, color);
                }
                None => {
                    painter.circle_filled(center, 1.0, color);
                }
            }
        }
    }
}

/// Labels of a memory view row starting at `base`, with their position in
/// the row: `start (+E), loop (+F)`.
pub fn row_labels(symbols: &c64_debug::SymbolTable, base: u16) -> Option<String> {
    let last = base.saturating_add(BYTES_PER_ROW as u16 - 1);
    let names: Vec<String> = symbols
        .labels_in(base..=last)
        .map(|(a, name)| format!("{name} (+{:X})", a - base))
        .collect();
    (!names.is_empty()).then(|| names.join(", "))
}

/// Actions that need the application (dialogs, messages).
pub enum EmuAction {
    /// PRG file, or D64 or T64 image (dialogs).
    LoadProgram,
    /// Drive 8 (dialogs).
    InsertDisk,
    SaveDisk,
    /// Datasette (dialogs).
    InsertTape,
    SaveTape,
    /// Expansion port (dialog).
    InsertCartridge,
    SaveCartridge,
    /// Machine snapshots in a file (dialogs).
    SaveState,
    LoadState,
    /// Click on a disassembly line.
    ToggleBreakpoint(u16),
    /// Click on a line of the 1541 disassembly.
    ToggleDriveBreakpoint(u16),
    /// Memory view: memory breakpoint on a range set (accesses) or removed
    /// (`None`).
    MemoryBreak(u16, u16, Option<AccessKind>),
}

struct MemColors {
    address: Color32,
    ram: Color32,
    rom: Color32,
    io: Color32,
    changed: Color32,
    pc: Color32,
    /// Frame of the selected byte.
    selected: Color32,
    /// The same, when the memory view has the keyboard.
    focused: Color32,
    label: Color32,
    dark: bool,
}

impl MemColors {
    fn new(ui: &Ui) -> Self {
        let v = ui.visuals();
        Self {
            address: v.weak_text_color(),
            ram: v.text_color(),
            rom: if v.dark_mode {
                Color32::from_rgb(0x7d, 0xb8, 0xff)
            } else {
                Color32::from_rgb(0x1f, 0x5f, 0xe0)
            },
            io: if v.dark_mode {
                Color32::from_rgb(0xc7, 0x92, 0xff)
            } else {
                Color32::from_rgb(0x8a, 0x1f, 0xd6)
            },
            changed: v.error_fg_color,
            pc: Color32::from_rgb(0xe5, 0xc0, 0x7b),
            selected: v.strong_text_color(),
            focused: v.selection.stroke.color,
            label: v.warn_fg_color,
            dark: v.dark_mode,
        }
    }
}

/// One box per flag: N V - B D I Z C.
/// Flags of P; returns the bit of a flag that was clicked (not U nor B,
/// fixed in the processor).
fn flags_row(ui: &mut Ui, p: u8) -> Option<u8> {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let names = [
            ("N", flags::N, tr!("Negative")),
            ("V", flags::V, tr!("Overflow")),
            ("-", flags::U, tr!("Unused (always 1)")),
            ("B", flags::B, tr!("Break (only in the pushed copy)")),
            ("D", flags::D, tr!("Decimal mode")),
            ("I", flags::I, tr!("IRQ interrupts masked")),
            ("Z", flags::Z, tr!("Zero")),
            ("C", flags::C, tr!("Carry")),
        ];
        let mut clicked = None;
        for (name, bit, hint) in names {
            let r = bit_box(ui, name, p & bit != 0, hint);
            if bit != flags::U && bit != flags::B {
                let r = r.interact(Sense::click());
                if r.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if r.clicked() {
                    clicked = Some(bit);
                }
            }
        }
        clicked
    })
    .inner
}

/// Value typed for a register: hexadecimal, `$` optional, at most `max`.
fn parse_register(text: &str, max: u16) -> Result<u16, String> {
    let digits = text.trim();
    let digits = digits.strip_prefix('$').unwrap_or(digits);
    match u32::from_str_radix(digits, 16) {
        Ok(v) if v <= u32::from(max) => Ok(v as u16),
        Ok(_) => Err(tr!(
            "Value too large. Maximum: {max}.",
            max = format!("${max:X}")
        )),
        Err(_) => Err(tr!(
            "Invalid hexadecimal number: {text}",
            text = text.trim()
        )),
    }
}

fn bit_box(ui: &mut Ui, name: &str, on: bool, hint: &str) -> egui::Response {
    let visuals = ui.visuals();
    let (bg, fg) = if on {
        (visuals.selection.bg_fill, visuals.selection.stroke.color)
    } else {
        (visuals.extreme_bg_color, visuals.weak_text_color())
    };
    let text = RichText::new(name).monospace().color(fg);
    egui::Frame::new()
        .fill(bg)
        .corner_radius(3.0)
        .inner_margin(egui::Margin::symmetric(4, 1))
        .show(ui, |ui| ui.label(text))
        .response
        .interact(Sense::hover())
        .on_hover_text(tr!("{hint}: {value}", hint = hint, value = on as u8))
}

/// 1234567 -> "1 234 567".
pub(crate) fn group_digits(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// Color of a pixel of the machine's picture: a VIC-II color, or a TED one
/// (luminance × 16 + hue) on a C16 or Plus/4.
fn screen_rgb(ted: bool, index: u8) -> Color32 {
    if ted {
        let [r, g, b] = c64_core::ted::PALETTE[usize::from(index & 0x7f)];
        return Color32::from_rgb(r, g, b);
    }
    c64_rgb(index)
}

fn c64_rgb(index: u8) -> Color32 {
    let [r, g, b] = c64_debug::PALETTE[(index & 0x0f) as usize];
    Color32::from_rgb(r, g, b)
}

/// Beam position on the full raster shown in `rect`: a horizontal line for
/// the raster line, a vertical one in the middle of the cycle, and the 8
/// pixels of the cycle framed.
fn draw_beam(ui: &Ui, rect: egui::Rect, line_pixels: usize, line: u16, cycle: u8) {
    let scale = rect.width() / line_pixels as f32;
    let painter = ui.painter_at(rect);
    let y = rect.min.y + (line as f32 + 0.5) * scale;
    let x0 = rect.min.x + cycle as f32 * 8.0 * scale;
    let x = x0 + 4.0 * scale;
    let halo = egui::Stroke::new(4.0, Color32::from_black_alpha(140));
    let beam = egui::Stroke::new(2.0, Color32::from_rgb(255, 48, 48));
    for stroke in [halo, beam] {
        painter.line_segment(
            [egui::pos2(rect.min.x, y), egui::pos2(rect.max.x, y)],
            stroke,
        );
        painter.line_segment(
            [egui::pos2(x, rect.min.y), egui::pos2(x, rect.max.y)],
            stroke,
        );
    }
    let cell = egui::Rect::from_min_size(
        egui::pos2(x0, rect.min.y + line as f32 * scale),
        egui::vec2(8.0 * scale, scale.max(1.0)),
    );
    painter.rect_stroke(
        cell.expand(2.0),
        0.0,
        egui::Stroke::new(2.0, Color32::YELLOW),
        egui::StrokeKind::Outside,
    );
}

/// Choice of a joystick port (none, 1, 2).
fn port_combo(ui: &mut Ui, id: &str, port: &mut Option<u8>) -> egui::Response {
    use crate::joystick::port_label;
    egui::ComboBox::from_id_salt(id)
        .width(80.0)
        .selected_text(port_label(*port))
        .show_ui(ui, |ui| {
            for p in [None, Some(1), Some(2)] {
                ui.selectable_value(port, p, port_label(p));
            }
        })
        .response
}

/// Drop-down of the toolbar: a flat button showing `label`, opening a menu.
fn dropdown(ui: &mut Ui, label: RichText, hint: &str, add: impl FnOnce(&mut Ui)) {
    let button = egui::Button::new(label)
        .right_text(crate::icons::symbol_image_sized(
            ui,
            Symbol::DropDown,
            ui.visuals().widgets.inactive.fg_stroke.color,
            egui::TextStyle::Small.resolve(ui.style()).size,
        ))
        .frame_when_inactive(false)
        .min_size(egui::vec2(0.0, crate::icons::BUTTON_SIZE));
    egui::containers::menu::MenuButton::from_button(button)
        .config(theme::menu_config())
        .ui(ui, |ui| {
            ui.set_min_width(200.0);
            add(ui)
        })
        .0
        .on_hover_text(hint);
}

#[cfg(test)]
mod tests {
    use super::{group_digits, parse_register};

    #[test]
    fn register_values() {
        assert_eq!(parse_register("c000", 0xffff), Ok(0xc000));
        assert_eq!(parse_register(" $1F ", 0xff), Ok(0x1f));
        assert!(parse_register("100", 0xff).is_err());
        assert!(parse_register("12G", 0xff).is_err());
        assert!(parse_register("", 0xff).is_err());
    }

    #[test]
    fn digits() {
        assert_eq!(group_digits(0), "0");
        assert_eq!(group_digits(1234), "1 234");
        assert_eq!(group_digits(1234567), "1 234 567");
    }
}
