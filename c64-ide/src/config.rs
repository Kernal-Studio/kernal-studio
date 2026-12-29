//! Local configuration `c64.toml`: paths of the ROMs, KickAss, 64tass, ACME and tests.

use c64_docs::model::Target;
use std::path::{Path, PathBuf};

use crate::fonts::{Fonts, TextFont};
use c64_i18n::{tr, tr_noop};
use c64_toolchain::system::find_program;

use serde::Deserialize;

#[derive(Debug, Default, Clone, Deserialize)]
pub struct RomPaths {
    pub kernal: Option<PathBuf>,
    pub basic: Option<PathBuf>,
    pub chargen: Option<PathBuf>,
    /// DOS of the 1541; optional: without it, no disk drive.
    pub drive1541: Option<PathBuf>,
    /// ROMs of the C128 mode; optional: without them, no C128 projects
    /// (decision 0021).
    pub c128_kernal: Option<PathBuf>,
    pub c128_basic_lo: Option<PathBuf>,
    pub c128_basic_hi: Option<PathBuf>,
    pub c128_chargen: Option<PathBuf>,
    /// ROMs of the C16 and Plus/4; optional: without them, no projects for
    /// these machines (decision 0022).
    pub plus4_kernal: Option<PathBuf>,
    pub plus4_kernal_ntsc: Option<PathBuf>,
    pub plus4_basic: Option<PathBuf>,
    pub plus4_function_lo: Option<PathBuf>,
    pub plus4_function_hi: Option<PathBuf>,
    /// DOS of the 1551, the parallel drive of the C16 and Plus/4
    /// (decision 0023); optional.
    pub dos1551: Option<PathBuf>,
}

/// Section `[kickass]`: the JAR and the Java command (`java` by default).
#[derive(Debug, Default, Clone, Deserialize)]
pub struct KickAssPaths {
    pub jar: Option<PathBuf>,
    pub java: Option<PathBuf>,
}

/// Section `[64tass]`: the program (`64tass` of the PATH by default).
#[derive(Debug, Default, Clone, Deserialize)]
pub struct TassPaths {
    pub program: Option<PathBuf>,
}

/// Section `[acme]`: the program (`acme` of the PATH by default).
#[derive(Debug, Default, Clone, Deserialize)]
pub struct AcmePaths {
    pub program: Option<PathBuf>,
}

/// Section `[ide]`: state of the IDE kept from one session to the next.
#[derive(Debug, Default, Clone, Deserialize)]
pub struct IdeState {
    /// Recently opened projects, most recent first.
    #[serde(default)]
    pub recent_projects: Vec<PathBuf>,
    /// Documentation pages seen last (`manual#anchor`), most recent first.
    #[serde(default)]
    pub recent_docs: Vec<String>,
    /// The two layout profiles of the interface (`[[ide.profiles]]`; none:
    /// the defaults).
    #[serde(default)]
    pub profiles: Vec<crate::layout::SavedProfile>,
    /// Id of the profile shown when the IDE was closed.
    pub profile: Option<u64>,
    /// Language of the interface (`en`, `fr`); absent: the system language.
    pub language: Option<String>,
    /// Show the documented zones in the memory view; absent: yes.
    pub memory_zones: Option<bool>,
    /// Text column of the memory view: "screen" (default), "petscii" or
    /// "ascii" (decision 0031).
    pub memory_text: Option<String>,
    /// Groups of toolbar icons hidden (keys of
    /// [`crate::toolbar::ToolbarGroup`]); absent: all shown.
    pub toolbar_hidden: Option<Vec<String>>,
    /// Toolbar groups hidden by default that are shown.
    pub toolbar_shown: Option<Vec<String>>,
    /// Palette of the interface (`dark`, `light`); absent: dark.
    pub appearance: Option<String>,
    /// Accent colour of the interface (`#rrggbb`); absent: the default.
    pub accent: Option<String>,
    /// Title bar of the system instead of the one of the IDE; absent: false.
    pub system_title_bar: Option<bool>,
    /// Menus inside the hamburger of the title bar of the IDE; absent: false.
    pub hamburger_menu: Option<bool>,
    /// Look for a newer version when the IDE starts; absent: false.
    pub check_updates: Option<bool>,
    /// Offer to add the AppImage to the applications menu; absent: true.
    pub offer_launcher: Option<bool>,
}

/// Section `[editor]`: settings of the code editor.
#[derive(Debug, Default, Clone, Deserialize)]
pub struct EditorSettings {
    /// Width of a tab in spaces (4 by default).
    pub tab_width: Option<usize>,
    /// Suggestions while typing; absent: true.
    pub completion: Option<bool>,
    /// Font family; absent: the built-in one.
    pub font: Option<String>,
    /// Size of the text ([`crate::fonts::DEFAULT_EDITOR_SIZE`] by default).
    pub font_size: Option<f32>,
}

/// Section `[docs]`: text of the documentation pages.
#[derive(Debug, Default, Clone, Deserialize)]
pub struct DocsSettings {
    /// Font family; absent: the built-in one.
    pub font: Option<String>,
    /// Size of the text ([`crate::fonts::DEFAULT_DOCS_SIZE`] by default).
    pub font_size: Option<f32>,
}

impl EditorSettings {
    pub fn tab_width(&self) -> usize {
        crate::indent::clamp_width(self.tab_width.unwrap_or(crate::indent::DEFAULT_TAB_WIDTH))
    }
}

/// Section `[joystick]`: ports and keys of the joysticks (see
/// [`crate::joystick`]). Keys: egui names
/// (`ArrowUp`, `ControlRight`, `W`…); gamepad controls: lists of the names of
/// [`crate::joystick::PAD_INPUTS`].
#[derive(Debug, Default, Clone, Deserialize)]
pub struct JoystickSection {
    /// What drives the joystick of each port ([`crate::joystick::Input`]).
    pub port1_input: Option<String>,
    pub port2_input: Option<String>,
    pub up: Option<String>,
    pub down: Option<String>,
    pub left: Option<String>,
    pub right: Option<String>,
    pub fire: Option<String>,
    pub fire2: Option<String>,
    pub gamepad_up: Option<Vec<String>>,
    pub gamepad_down: Option<Vec<String>>,
    pub gamepad_left: Option<Vec<String>>,
    pub gamepad_right: Option<Vec<String>>,
    pub gamepad_fire: Option<Vec<String>>,
    pub gamepad_fire2: Option<Vec<String>>,
    /// Devices on the control ports (decision 0016).
    pub port1_device: Option<String>,
    pub port2_device: Option<String>,
    pub port1_autofire: Option<bool>,
    pub port2_autofire: Option<bool>,
    pub autofire_rate: Option<i64>,
    /// Joysticks with a second fire button (decision 0016).
    pub port1_second_button: Option<bool>,
    pub port2_second_button: Option<bool>,
}

impl JoystickSection {
    pub fn settings(&self) -> crate::joystick::JoystickSettings {
        use crate::joystick::{Input, JoystickSettings, PadInput};
        let d = JoystickSettings::default();
        let names = [
            &self.up,
            &self.down,
            &self.left,
            &self.right,
            &self.fire,
            &self.fire2,
        ];
        let mut keys = d.keys;
        for (k, name) in keys.iter_mut().zip(names) {
            if let Some(key) = name.as_deref().and_then(egui::Key::from_name) {
                *k = key;
            }
        }
        // The default key of the second button may be taken by another action.
        if self.fire2.is_none() {
            let free = [d.keys[5], egui::Key::ShiftLeft, egui::Key::Enter]
                .into_iter()
                .find(|k| !keys[..5].contains(k));
            keys[5] = free.unwrap_or(d.keys[5]);
        }
        let lists = [
            &self.gamepad_up,
            &self.gamepad_down,
            &self.gamepad_left,
            &self.gamepad_right,
            &self.gamepad_fire,
            &self.gamepad_fire2,
        ];
        let mut pad = d.pad;
        for (inputs, names) in pad.0.iter_mut().zip(lists) {
            if let Some(names) = names {
                *inputs = names
                    .iter()
                    .filter_map(|n| PadInput::from_name(n))
                    .collect();
            }
        }
        // Same for its default gamepad control.
        if self.gamepad_fire2.is_none() {
            let (others, second) = pad.0.split_at_mut(5);
            second[0].retain(|i| !others.iter().any(|o| o.contains(i)));
        }
        let device = |name: &Option<String>| {
            name.as_deref()
                .and_then(crate::joystick::Device::from_key)
                .unwrap_or_default()
        };
        let rates = crate::joystick::AUTOFIRE_RATES;
        let input = |name: &Option<String>, default| {
            name.as_deref().and_then(Input::from_key).unwrap_or(default)
        };
        let mut settings = JoystickSettings {
            inputs: [
                input(&self.port1_input, d.inputs[0]),
                input(&self.port2_input, d.inputs[1]),
            ],
            keys,
            pad,
            devices: [device(&self.port1_device), device(&self.port2_device)],
            autofire: [
                self.port1_autofire.unwrap_or(d.autofire[0]),
                self.port2_autofire.unwrap_or(d.autofire[1]),
            ],
            second_button: [
                self.port1_second_button.unwrap_or(d.second_button[0]),
                self.port2_second_button.unwrap_or(d.second_button[1]),
            ],
            autofire_rate: self.autofire_rate.map_or(d.autofire_rate, |r| {
                r.clamp(i64::from(*rates.start()), i64::from(*rates.end())) as u8
            }),
        };
        settings.check_ports();
        settings
    }
}

#[derive(Debug, Default, Clone, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub roms: RomPaths,
    #[serde(default)]
    pub kickass: KickAssPaths,
    #[serde(default, rename = "64tass")]
    pub tass: TassPaths,
    #[serde(default)]
    pub acme: AcmePaths,
    #[serde(default)]
    pub ide: IdeState,
    #[serde(default)]
    pub editor: EditorSettings,
    #[serde(default)]
    pub joystick: JoystickSection,
    #[serde(default)]
    pub emulator: EmulatorSection,
    #[serde(default)]
    pub crt: CrtSection,
    #[serde(default)]
    pub keyboard: KeyboardSection,
    #[serde(default)]
    pub docs: DocsSettings,
}

/// Section `[keyboard]`: how the PC keys reach the C64 keys (decision 0015).
#[derive(Debug, Default, Clone, Deserialize)]
pub struct KeyboardSection {
    /// `"positional"`, or absent: keys by their characters.
    pub mode: Option<String>,
    /// PC key name (egui) → C64 key name ([`C64Key::name`]).
    pub keys: Option<std::collections::BTreeMap<String, String>>,
}

impl KeyboardSection {
    /// The settings; unknown key names are left out.
    pub fn settings(&self) -> crate::keymap::KeyboardSettings {
        let keys = self.keys.iter().flatten().filter_map(|(pc, c64)| {
            Some((
                egui::Key::from_name(pc)?,
                c64_core::keyboard::C64Key::from_name(c64)?,
            ))
        });
        crate::keymap::KeyboardSettings {
            positional: self.mode.as_deref() == Some("positional"),
            keys: keys.collect(),
        }
    }
}

/// Keyboard settings of `c64.toml` (default if missing or unreadable).
pub fn read_keyboard(path: &Path) -> crate::keymap::KeyboardSettings {
    Config::load(path)
        .map(|c| c.keyboard.settings())
        .unwrap_or_default()
}

/// Writes the `[keyboard]` section of `c64.toml`, keeping the rest of the
/// file; the default values are removed.
pub fn write_keyboard(
    path: &Path,
    settings: &crate::keymap::KeyboardSettings,
) -> Result<(), String> {
    if read_keyboard(path) == *settings {
        return Ok(());
    }
    let mode = settings.positional.then(|| toml_edit::value("positional"));
    write_key(path, "keyboard", "mode", mode)?;
    let keys = (!settings.keys.is_empty()).then(|| {
        let mut table = toml_edit::Table::new();
        for (pc, c64) in &settings.keys {
            table.insert(pc.name(), toml_edit::value(c64.name()));
        }
        toml_edit::Item::Table(table)
    });
    write_key(path, "keyboard", "keys", keys)
}

/// Section `[emulator]`: the emulated machine.
#[derive(Debug, Default, Clone, Deserialize)]
pub struct EmulatorSection {
    /// Default video standard (`pal`, `ntsc`; absent or unknown: PAL), for
    /// the machine without a project and the projects that do not choose
    /// (decision 0011).
    pub video: Option<String>,
    /// Default SID model (`6581`, `8580`; absent or unknown: 6581), for
    /// the machine without a project and the projects that do not choose
    /// (decision 0010).
    pub sid_model: Option<String>,
    /// Generation of the VIC-II (`old`: 6569/6567R8, `new`: 8565/8562;
    /// absent or unknown: old), kept for the person (decision 0008).
    pub vic_model: Option<String>,
    /// Emulator sound muted (absent: false).
    pub muted: Option<bool>,
    /// Master volume in percent (absent: 100).
    pub volume: Option<i64>,
}

/// Section `[crt]`: CRT effect of the emulated screens, in percent (absent:
/// the values of `Crt::default`).
#[derive(Debug, Default, Clone, Deserialize)]
pub struct CrtSection {
    pub enabled: Option<bool>,
    pub scanlines: Option<i64>,
    pub beam_width: Option<i64>,
    pub curvature: Option<i64>,
    pub color_bleed: Option<i64>,
}

impl Config {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| {
            tr!(
                "Cannot read {path}: {error}",
                path = path.display(),
                error = e
            )
        })?;
        toml::from_str(&text).map_err(|e| {
            tr!(
                "{path} is invalid: {error}",
                path = path.display(),
                error = e
            )
        })
    }

    /// KickAss as configured, or a message explaining what to set.
    pub fn kickass(&self) -> Result<c64_toolchain::KickAss, String> {
        let jar = self.kickass.jar.clone().ok_or(tr!(
            "KickAss is not configured: set KickAss.jar in File ▸ Settings ▸ Tools ▸ \
             Assembler."
        ))?;
        let ka = c64_toolchain::KickAss::new(jar);
        Ok(match &self.kickass.java {
            Some(java) => ka.with_java(java),
            None => ka,
        })
    }

    /// Is there a program to run for 64tass?
    pub fn has_tass(&self) -> bool {
        is_program(&self.tass().program)
    }

    /// Is there a program to run for ACME?
    pub fn has_acme(&self) -> bool {
        is_program(&self.acme().program)
    }

    /// 64tass as configured, or the one of the PATH.
    pub fn tass(&self) -> c64_toolchain::tass::Tass {
        c64_toolchain::tass::Tass::new(program_or(
            self.tass.program.as_deref(),
            c64_toolchain::tass::PROGRAM,
        ))
    }

    /// ACME as configured, or the one of the PATH.
    pub fn acme(&self) -> c64_toolchain::acme::Acme {
        c64_toolchain::acme::Acme::new(program_or(
            self.acme.program.as_deref(),
            c64_toolchain::acme::PROGRAM,
        ))
    }

    /// Loads the configured ROMs. Errors (missing file, wrong size) are
    /// returned one by one; valid ROMs are kept.
    pub fn load_roms(&self) -> (c64_core::Roms, Vec<String>) {
        let mut roms = c64_core::Roms::default();
        let mut errors = Vec::new();
        type Setter = fn(&mut c64_core::Roms, Vec<u8>) -> Result<(), c64_core::memory::RomError>;
        let entries: [(&str, &Option<PathBuf>, Setter); 3] = [
            ("KERNAL", &self.roms.kernal, c64_core::Roms::set_kernal),
            ("BASIC", &self.roms.basic, c64_core::Roms::set_basic),
            ("CHARGEN", &self.roms.chargen, c64_core::Roms::set_chargen),
        ];
        for (name, path, set) in entries {
            let Some(path) = path else {
                errors.push(tr!(
                    "The {name} ROM is not configured: see File ▸ Settings ▸ Emulator.",
                    name = name
                ));
                continue;
            };
            match std::fs::read(path) {
                Ok(data) => {
                    if let Err(e) = set(&mut roms, data) {
                        errors.push(e.to_string());
                    }
                }
                Err(e) => errors.push(tr!(
                    "ROM {name}: {path} ({error})",
                    name = name,
                    path = path.display(),
                    error = e
                )),
            }
        }
        // Optional: an error only if it is set and cannot be loaded.
        let optional: [(&str, &Option<PathBuf>, Setter); 11] = [
            ("1541", &self.roms.drive1541, c64_core::Roms::set_drive),
            (
                "C128 KERNAL",
                &self.roms.c128_kernal,
                c64_core::Roms::set_c128_kernal,
            ),
            (
                "C128 BASIC LO",
                &self.roms.c128_basic_lo,
                c64_core::Roms::set_c128_basic_lo,
            ),
            (
                "C128 BASIC HI",
                &self.roms.c128_basic_hi,
                c64_core::Roms::set_c128_basic_hi,
            ),
            (
                "C128 CHARGEN",
                &self.roms.c128_chargen,
                c64_core::Roms::set_c128_chargen,
            ),
            (
                "Plus/4 KERNAL",
                &self.roms.plus4_kernal,
                c64_core::Roms::set_plus4_kernal,
            ),
            (
                "Plus/4 KERNAL NTSC",
                &self.roms.plus4_kernal_ntsc,
                c64_core::Roms::set_plus4_kernal_ntsc,
            ),
            (
                "Plus/4 BASIC",
                &self.roms.plus4_basic,
                c64_core::Roms::set_plus4_basic,
            ),
            (
                "Plus/4 3-plus-1 LO",
                &self.roms.plus4_function_lo,
                c64_core::Roms::set_plus4_function_lo,
            ),
            (
                "Plus/4 3-plus-1 HI",
                &self.roms.plus4_function_hi,
                c64_core::Roms::set_plus4_function_hi,
            ),
            ("1551", &self.roms.dos1551, c64_core::Roms::set_dos1551),
        ];
        for (name, path, set) in optional {
            let Some(path) = path else { continue };
            match std::fs::read(path) {
                Ok(data) => {
                    if let Err(e) = set(&mut roms, data) {
                        errors.push(e.to_string());
                    }
                }
                Err(e) => errors.push(tr!(
                    "ROM {name}: {path} ({error})",
                    name = name,
                    path = path.display(),
                    error = e
                )),
            }
        }
        (roms, errors)
    }
}

fn is_program(program: &Path) -> bool {
    program.is_file() || find_program(&program.to_string_lossy()).is_some()
}

/// Program to run: the one set, or `name` in the PATH.
fn program_or(set: Option<&Path>, name: &str) -> PathBuf {
    set.map(Path::to_path_buf)
        .or_else(|| find_program(name))
        .unwrap_or_else(|| PathBuf::from(name))
}

/// Kind of a path setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathKind {
    /// File of fixed size (ROM, test binary), in bytes.
    Sized(usize),
    /// Any file, with its accepted extensions (empty: all).
    File(&'static [&'static str]),
    /// Program to run; empty = the name looked up in the PATH.
    Program(&'static str),
    Dir,
}

/// A setting of `c64.toml` editable from the IDE. `label` and `help` are
/// marked with `tr_noop!`: translate them where they are shown.
#[derive(Debug, Clone, Copy)]
pub struct Field {
    pub section: &'static str,
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub kind: PathKind,
}

/// Groups of settings, in the order of the window.
pub const GROUPS: &[(&str, &[Field])] = &[
    (
        tr_noop!("C64 ROMs"),
        &[
            Field {
                section: "roms",
                key: "kernal",
                label: "KERNAL",
                help: tr_noop!("kernal-901227-03.bin, 8 KB"),
                kind: PathKind::Sized(c64_core::memory::KERNAL_SIZE),
            },
            Field {
                section: "roms",
                key: "basic",
                label: "BASIC",
                help: tr_noop!("basic-901226-01.bin, 8 KB"),
                kind: PathKind::Sized(c64_core::memory::BASIC_SIZE),
            },
            Field {
                section: "roms",
                key: "chargen",
                label: "CHARGEN",
                help: tr_noop!("chargen-901225-01.bin, 4 KB"),
                kind: PathKind::Sized(c64_core::memory::CHARGEN_SIZE),
            },
            Field {
                section: "roms",
                key: "drive1541",
                label: "1541",
                help: tr_noop!("dos1541ii-251968-03.bin, 16 KB; optional: disk drive"),
                kind: PathKind::Sized(c64_core::drive::DRIVE_ROM_SIZE),
            },
        ],
    ),
    (
        tr_noop!("Assembler"),
        &[
            Field {
                section: "kickass",
                key: "jar",
                label: "KickAss",
                help: tr_noop!("KickAss.jar, recommended version: 5.25"),
                kind: PathKind::File(&["jar"]),
            },
            Field {
                section: "kickass",
                key: "java",
                label: "Java",
                help: tr_noop!("if empty: java command of the system"),
                kind: PathKind::Program("java"),
            },
            Field {
                section: "64tass",
                key: "program",
                label: "64tass",
                help: tr_noop!("if empty: 64tass command of the system; recommended version: 1.60"),
                kind: PathKind::Program(c64_toolchain::tass::PROGRAM),
            },
            Field {
                section: "acme",
                key: "program",
                label: "ACME",
                help: tr_noop!("if empty: acme command of the system; recommended version: 0.97"),
                kind: PathKind::Program(c64_toolchain::acme::PROGRAM),
            },
        ],
    ),
    (
        tr_noop!("VICE and tests"),
        &[
            Field {
                section: "tests",
                key: "vice",
                label: "VICE (x64sc)",
                help: tr_noop!("x64sc program, used by the tests"),
                kind: PathKind::Program("x64sc"),
            },
            Field {
                section: "tests",
                key: "vice_references",
                label: tr_noop!("VICE screenshots"),
                help: tr_noop!("folder of the screenshots of the test programs"),
                kind: PathKind::Dir,
            },
            Field {
                section: "tests",
                key: "vice_drive",
                label: tr_noop!("VICE drive tests"),
                help: tr_noop!("folder of the 1541 test programs of VICE (G64 and D64 images)"),
                kind: PathKind::Dir,
            },
            Field {
                section: "tests",
                key: "vice_carts",
                label: tr_noop!("VICE cartridge tests"),
                help: tr_noop!("folder of the cartridge test programs of VICE (CRT files)"),
                kind: PathKind::Dir,
            },
            Field {
                section: "tests",
                key: "vice_boot_screen",
                label: tr_noop!("Boot screen"),
                help: tr_noop!("PNG screenshot of VICE after READY."),
                kind: PathKind::File(&["png"]),
            },
            Field {
                section: "tests",
                key: "dormann",
                label: tr_noop!("Dormann test"),
                help: tr_noop!("6502_functional_test.bin, 64 KB"),
                kind: PathKind::Sized(65536),
            },
        ],
    ),
    (
        tr_noop!("C128 ROMs"),
        &[
            Field {
                section: "roms",
                key: "c128_kernal",
                label: "KERNAL",
                help: tr_noop!("kernal-318020-05.bin, 16 KB"),
                kind: PathKind::Sized(c64_core::memory::C128_ROM_SIZE),
            },
            Field {
                section: "roms",
                key: "c128_basic_lo",
                label: "BASIC LO",
                help: tr_noop!("basiclo-318018-04.bin, 16 KB"),
                kind: PathKind::Sized(c64_core::memory::C128_ROM_SIZE),
            },
            Field {
                section: "roms",
                key: "c128_basic_hi",
                label: "BASIC HI",
                help: tr_noop!("basichi-318019-04.bin, 16 KB"),
                kind: PathKind::Sized(c64_core::memory::C128_ROM_SIZE),
            },
            Field {
                section: "roms",
                key: "c128_chargen",
                label: "CHARGEN",
                help: tr_noop!("chargen-390059-01.bin, 8 KB"),
                kind: PathKind::Sized(c64_core::memory::C128_CHARGEN_SIZE),
            },
        ],
    ),
    (
        tr_noop!("C16 and Plus/4 ROMs"),
        &[
            Field {
                section: "roms",
                key: "plus4_kernal",
                label: "KERNAL",
                help: tr_noop!("kernal-318004-05.bin, 16 KB; PAL machines"),
                kind: PathKind::Sized(c64_core::memory::TED_ROM_SIZE),
            },
            Field {
                section: "roms",
                key: "plus4_kernal_ntsc",
                label: "KERNAL NTSC",
                help: tr_noop!("kernal-318005-05.bin, 16 KB; optional: NTSC machines"),
                kind: PathKind::Sized(c64_core::memory::TED_ROM_SIZE),
            },
            Field {
                section: "roms",
                key: "plus4_basic",
                label: "BASIC",
                help: tr_noop!("basic-318006-01.bin, 16 KB; BASIC 3.5"),
                kind: PathKind::Sized(c64_core::memory::TED_ROM_SIZE),
            },
            Field {
                section: "roms",
                key: "plus4_function_lo",
                label: "3-PLUS-1 LO",
                help: tr_noop!(
                    "3plus1-317053-01.bin, 16 KB; optional: built-in programs of the Plus/4"
                ),
                kind: PathKind::Sized(c64_core::memory::TED_ROM_SIZE),
            },
            Field {
                section: "roms",
                key: "plus4_function_hi",
                label: "3-PLUS-1 HI",
                help: tr_noop!(
                    "3plus1-317054-01.bin, 16 KB; optional: built-in programs of the Plus/4"
                ),
                kind: PathKind::Sized(c64_core::memory::TED_ROM_SIZE),
            },
            Field {
                section: "roms",
                key: "dos1551",
                label: "1551",
                help: tr_noop!("dos1551-318008-01.bin, 16 KB; optional: 1551 drive"),
                kind: PathKind::Sized(c64_core::drive::DRIVE_ROM_SIZE),
            },
        ],
    ),
];

/// All the values, in the order of [`GROUPS`].
pub fn fields() -> impl Iterator<Item = &'static Field> {
    GROUPS.iter().flat_map(|(_, f)| f.iter())
}

/// Reads the paths of `c64.toml` (empty strings for missing ones). A
/// missing file gives empty values.
pub fn read_fields(path: &Path) -> Result<Vec<String>, String> {
    let doc = ConfigFile::open(path, "")?.doc;
    Ok(fields()
        .map(|f| {
            doc.get(f.section)
                .and_then(|t| t.get(f.key))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string()
        })
        .collect())
}

/// Saves the paths in `c64.toml`, keeping the rest of the file (comments,
/// other keys). An empty value removes the key. The file is created if it
/// does not exist.
pub fn write_fields(path: &Path, values: &[String]) -> Result<(), String> {
    let mut file = ConfigFile::open(path, HEADER)?;
    let doc = &mut file.doc;
    for (f, value) in fields().zip(values) {
        let value = value.trim();
        if value.is_empty() {
            if let Some(t) = doc.get_mut(f.section).and_then(|t| t.as_table_like_mut()) {
                t.remove(f.key);
            }
            continue;
        }
        let table = doc
            .entry(f.section)
            .or_insert_with(toml_edit::table)
            .as_table_like_mut()
            .ok_or_else(|| {
                tr!(
                    "[{section}] is not a table in {path}",
                    section = f.section,
                    path = path.display()
                )
            })?;
        match table.get_mut(f.key).and_then(|i| i.as_value_mut()) {
            // Keeps the end-of-line comment and the alignment.
            Some(old) => {
                let decor = old.decor().clone();
                *old = value.into();
                *old.decor_mut() = decor;
            }
            None => {
                table.insert(f.key, toml_edit::value(value));
            }
        }
    }
    file.save()
}

/// Sets some paths of `c64.toml` (by index in [`fields`]), keeping the
/// others as they are in the file.
pub fn update_fields(path: &Path, changes: &[(usize, String)]) -> Result<(), String> {
    let mut values = read_fields(path)?;
    for (index, value) in changes {
        values[*index] = value.clone();
    }
    write_fields(path, &values)
}

/// Result of the check of a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    Ok(String),
    /// Not set (optional or to be set).
    Empty(String),
    /// Accepted, but probably a mistake.
    Warning(String),
    Bad(String),
}

/// Checks a path without running anything (fast, at each change).
pub fn check(field: &Field, value: &str) -> Check {
    let value = value.trim();
    if value.is_empty() {
        return match field.kind {
            PathKind::Program(name) => match find_program(name) {
                Some(p) => Check::Ok(format!("{} (PATH)", p.display())),
                None if field.key == "java" => {
                    Check::Bad(tr!("{name} not found in the PATH", name = name))
                }
                None => Check::Empty(tr!("{name} not found in the PATH", name = name)),
            },
            _ if field.section == "tests" => Check::Empty(tr!("optional").into()),
            _ => Check::Bad(tr!("not set").into()),
        };
    }
    let path = Path::new(value);
    match field.kind {
        PathKind::Dir => {
            if path.is_dir() {
                Check::Ok(tr!("folder found").into())
            } else {
                Check::Bad(tr!("folder not found").into())
            }
        }
        _ if !path.exists() => Check::Bad(tr!("file not found").into()),
        _ if !path.is_file() => Check::Bad(tr!("not a file").into()),
        PathKind::Sized(size) => match std::fs::metadata(path).map(|m| m.len()) {
            Ok(len) if len == size as u64 && field.section == "roms" => {
                check_rom(field.key, path, size)
            }
            Ok(len) if len == size as u64 => Check::Ok(tr!("{size} KB", size = size / 1024)),
            Ok(len) => Check::Bad(tr!("{len} bytes instead of {size}", len = len, size = size)),
            Err(e) => Check::Bad(e.to_string()),
        },
        PathKind::File(exts) => {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if exts.is_empty() || exts.iter().any(|e| e.eq_ignore_ascii_case(ext)) {
                Check::Ok(tr!("file found").into())
            } else {
                Check::Bad(tr!(
                    "expected extension: .{extensions}",
                    extensions = exts.join(", .")
                ))
            }
        }
        PathKind::Program(_) => Check::Ok(tr!("program found").into()),
    }
}

/// Recognizes a ROM of the right size. An unknown one is accepted: modified
/// ROMs are legitimate.
fn check_rom(key: &str, path: &Path, size: usize) -> Check {
    use crate::rom_id::{Identity, identify};
    let data = match std::fs::read(path) {
        Ok(data) => data,
        Err(e) => return Check::Bad(e.to_string()),
    };
    let size = size / 1024;
    match identify(key, &data) {
        Identity::Expected(name) => Check::Ok(tr!("{size} KB, {name}", size = size, name = name)),
        Identity::Misplaced(name) => Check::Warning(tr!("wrong ROM: this is {name}", name = name)),
        Identity::Unknown => Check::Ok(tr!(
            "{size} KB, unknown ROM (modified or damaged)",
            size = size
        )),
    }
}

/// Runs the tools to read their version (slow: outside the interface
/// thread). `values` in the order of [`fields`]; returns a message per
/// tool.
pub fn probe_tools(values: &[String]) -> Vec<(&'static str, Result<String, String>)> {
    let get = |section: &str, key: &str| {
        fields()
            .zip(values)
            .find(|(f, _)| f.section == section && f.key == key)
            .map(|(_, v)| v.trim().to_string())
            .unwrap_or_default()
    };
    let java = match get("kickass", "java") {
        j if j.is_empty() => PathBuf::from("java"),
        j => PathBuf::from(j),
    };
    let first_line = |prog: &Path, arg: &str| -> Result<String, String> {
        let out = c64_toolchain::system::command(prog)
            .arg(arg)
            .output()
            .map_err(|e| tr!("cannot launch: {error}", error = e))?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned()
            + &String::from_utf8_lossy(&out.stderr);
        text.lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .map(str::to_string)
            .ok_or_else(|| tr!("no answer").into())
    };
    let mut out = vec![("Java", first_line(&java, "-version"))];
    let jar = get("kickass", "jar");
    out.push((
        "KickAss",
        if jar.is_empty() {
            Err(tr!("not set").into())
        } else {
            c64_toolchain::KickAss::new(jar).with_java(&java).version()
        },
    ));
    // Installed by those who use it: nothing to say about it otherwise.
    let program = |section: &str, name: &str| {
        let set = Some(get(section, "program")).filter(|p| !p.is_empty());
        let known = set.is_some() || find_program(name).is_some();
        known.then(|| program_or(set.as_deref().map(Path::new), name))
    };
    if let Some(tass) = program("64tass", c64_toolchain::tass::PROGRAM) {
        out.push(("64tass", c64_toolchain::tass::Tass::new(tass).version()));
    }
    if let Some(acme) = program("acme", c64_toolchain::acme::PROGRAM) {
        out.push(("ACME", c64_toolchain::acme::Acme::new(acme).version()));
    }
    let vice = match get("tests", "vice") {
        v if v.is_empty() => find_program("x64sc"),
        v => Some(PathBuf::from(v)),
    };
    if let Some(vice) = vice {
        out.push(("VICE", first_line(&vice, "--version")));
    }
    out
}

/// Number of projects kept in "Recent projects".
pub const MAX_RECENT: usize = 10;

/// Tab width of `c64.toml` (default if missing or unreadable).
pub fn read_tab_width(path: &Path) -> usize {
    Config::load(path)
        .map(|c| c.editor.tab_width())
        .unwrap_or(crate::indent::DEFAULT_TAB_WIDTH)
}

/// Writes `tab_width` in the `[editor]` section of `c64.toml`, keeping the
/// rest of the file. The default value removes the key.
pub fn write_tab_width(path: &Path, width: usize) -> Result<(), String> {
    let width = crate::indent::clamp_width(width);
    let value = (width != crate::indent::DEFAULT_TAB_WIDTH).then(|| toml_edit::value(width as i64));
    write_key(path, "editor", "tab_width", value)
}

/// Whether the editor suggests words while typing (true if not said).
pub fn read_completion(path: &Path) -> bool {
    Config::load(path)
        .ok()
        .and_then(|c| c.editor.completion)
        .unwrap_or(true)
}

/// Writes `completion` in the `[editor]` section; true removes the key.
pub fn write_completion(path: &Path, on: bool) -> Result<(), String> {
    write_key(
        path,
        "editor",
        "completion",
        (!on).then(|| toml_edit::value(false)),
    )
}

/// Fonts of the editor and of the documentation (defaults if missing or
/// unreadable).
pub fn read_fonts(path: &Path) -> Fonts {
    let Ok(config) = Config::load(path) else {
        return Fonts::default();
    };
    let font = |family: Option<String>, size: Option<f32>, default: u8| TextFont {
        family: family
            .map(|f| f.trim().to_owned())
            .filter(|f| !f.is_empty()),
        size: size.map_or(default, |s| {
            s.round()
                .clamp(crate::fonts::MIN_SIZE.into(), crate::fonts::MAX_SIZE.into())
                as u8
        }),
    };
    let (editor, docs) = (config.editor, config.docs);
    Fonts {
        editor: font(
            editor.font,
            editor.font_size,
            crate::fonts::DEFAULT_EDITOR_SIZE,
        ),
        docs: font(docs.font, docs.font_size, crate::fonts::DEFAULT_DOCS_SIZE),
    }
}

/// Writes `font` and `font_size` in the `[editor]` and `[docs]` sections of
/// `c64.toml`, keeping the rest of the file. A default value removes its key.
pub fn write_fonts(path: &Path, fonts: &Fonts) -> Result<(), String> {
    let default = Fonts::default();
    for (section, font, default) in [
        ("editor", &fonts.editor, default.editor),
        ("docs", &fonts.docs, default.docs),
    ] {
        let family = font.family.as_deref().map(toml_edit::value);
        write_key(path, section, "font", family)?;
        let size = (font.size != default.size).then(|| toml_edit::value(i64::from(font.size)));
        write_key(path, section, "font_size", size)?;
    }
    Ok(())
}

/// Default video standard (`[emulator] video`); PAL when absent or unknown.
pub fn read_video(path: &Path) -> c64_core::VideoStandard {
    Config::load(path)
        .ok()
        .and_then(|c| c.emulator.video)
        .and_then(|v| c64_core::VideoStandard::from_key(&v))
        .unwrap_or_default()
}

/// Writes the default video standard; PAL removes the key.
pub fn write_video(path: &Path, standard: c64_core::VideoStandard) -> Result<(), String> {
    let value =
        (standard != c64_core::VideoStandard::Pal).then(|| toml_edit::value(standard.key()));
    write_key(path, "emulator", "video", value)
}

/// Default SID model (`[emulator] sid_model`); 6581 when absent or unknown.
pub fn read_sid_model(path: &Path) -> c64_core::sid::SidModel {
    Config::load(path)
        .ok()
        .and_then(|c| c.emulator.sid_model)
        .and_then(|m| c64_core::sid::SidModel::from_key(&m))
        .unwrap_or_default()
}

/// Writes the default SID model; 6581 removes the key.
pub fn write_sid_model(path: &Path, model: c64_core::sid::SidModel) -> Result<(), String> {
    let value =
        (model != c64_core::sid::SidModel::default()).then(|| toml_edit::value(model.key()));
    write_key(path, "emulator", "sid_model", value)
}

/// Generation of the VIC-II (`[emulator] vic_model`); the old one when
/// absent or unknown.
pub fn read_vic_model(path: &Path) -> c64_core::VicModel {
    Config::load(path)
        .ok()
        .and_then(|c| c.emulator.vic_model)
        .and_then(|m| c64_core::VicModel::from_key(&m))
        .unwrap_or_default()
}

/// Writes the generation of the VIC-II; the old one removes the key.
pub fn write_vic_model(path: &Path, model: c64_core::VicModel) -> Result<(), String> {
    let value = (model != c64_core::VicModel::default()).then(|| toml_edit::value(model.key()));
    write_key(path, "emulator", "vic_model", value)
}

/// CRT effect of the emulated screens (section `[crt]`, decision 0051).
pub fn read_crt(path: &Path) -> crate::crt::Crt {
    let section = Config::load(path).map(|c| c.crt).unwrap_or_default();
    let default = crate::crt::Crt::default();
    let percent = |value: Option<i64>, default| value.map_or(default, |v| v.clamp(0, 100) as u8);
    crate::crt::Crt {
        enabled: section.enabled.unwrap_or(default.enabled),
        scanlines: percent(section.scanlines, default.scanlines),
        beam_width: percent(section.beam_width, default.beam_width),
        curvature: percent(section.curvature, default.curvature),
        color_bleed: percent(section.color_bleed, default.color_bleed),
    }
}

/// Writes the CRT effect; default values remove their keys.
pub fn write_crt(path: &Path, crt: &crate::crt::Crt) -> Result<(), String> {
    if read_crt(path) == *crt {
        return Ok(());
    }
    let default = crate::crt::Crt::default();
    let enabled = (crt.enabled != default.enabled).then(|| toml_edit::value(crt.enabled));
    write_key(path, "crt", "enabled", enabled)?;
    for (key, value, default) in [
        ("scanlines", crt.scanlines, default.scanlines),
        ("beam_width", crt.beam_width, default.beam_width),
        ("curvature", crt.curvature, default.curvature),
        ("color_bleed", crt.color_bleed, default.color_bleed),
    ] {
        let value = (value != default).then(|| toml_edit::value(i64::from(value)));
        write_key(path, "crt", key, value)?;
    }
    Ok(())
}

/// Is the emulator's sound muted (`[emulator] muted`)?
pub fn read_muted(path: &Path) -> bool {
    Config::load(path)
        .ok()
        .and_then(|c| c.emulator.muted)
        .unwrap_or(false)
}

/// Writes "sound muted"; false removes the key.
pub fn write_muted(path: &Path, muted: bool) -> Result<(), String> {
    write_key(
        path,
        "emulator",
        "muted",
        muted.then(|| toml_edit::value(true)),
    )
}

/// Master volume in percent (`[emulator] volume`, 0 to 100; absent: 100).
pub fn read_volume(path: &Path) -> u8 {
    Config::load(path)
        .ok()
        .and_then(|c| c.emulator.volume)
        .map_or(100, |v| v.clamp(0, 100) as u8)
}

/// Writes the master volume; 100 removes the key.
pub fn write_volume(path: &Path, volume: u8) -> Result<(), String> {
    let volume = volume.min(100);
    let value = (volume != 100).then(|| toml_edit::value(i64::from(volume)));
    write_key(path, "emulator", "volume", value)
}

/// Sets `key` of `[section]` in `c64.toml`, keeping the rest of the file and
/// the comment of the value it replaces. `None` removes the key, and the
/// section once empty. Nothing is written if nothing changes.
fn write_key(
    path: &Path,
    section: &str,
    key: &str,
    value: Option<toml_edit::Item>,
) -> Result<(), String> {
    let mut file = ConfigFile::open(path, "")?;
    let doc = &mut file.doc;
    match value {
        None => {
            if let Some(t) = doc.get_mut(section).and_then(|t| t.as_table_like_mut()) {
                t.remove(key);
                if t.is_empty() {
                    // The comment above the section stays if it was the
                    // file's header (nothing else left).
                    let prefix = doc
                        .get(section)
                        .and_then(|t| t.as_table())
                        .and_then(|t| t.decor().prefix())
                        .and_then(|p| p.as_str())
                        .unwrap_or_default()
                        .to_owned();
                    doc.remove(section);
                    if doc.is_empty() && doc.trailing().as_str() == Some("") {
                        doc.set_trailing(prefix);
                    }
                }
            }
        }
        Some(mut value) => {
            let table = doc
                .entry(section)
                .or_insert_with(toml_edit::table)
                .as_table_like_mut()
                .ok_or_else(|| {
                    tr!(
                        "[{section}] is not a table in {path}",
                        section = section,
                        path = path.display()
                    )
                })?;
            if let (Some(old), Some(new)) = (
                table.get(key).and_then(|i| i.as_value()),
                value.as_value_mut(),
            ) {
                *new.decor_mut() = old.decor().clone();
            }
            table.insert(key, value);
        }
    }
    file.save()
}

/// Current editor theme (section `[editor_theme]` of `c64.toml`); the
/// built-in dark theme if the section is missing.
pub fn read_theme(path: &Path) -> crate::theme::Theme {
    let fallback = crate::theme::default_theme();
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| t.parse::<toml::Table>().ok())
        .and_then(|t| t.get(crate::theme::SECTION)?.as_table().cloned())
        .map_or(fallback.clone(), |t| {
            crate::theme::Theme::from_table(&t, &fallback)
        })
}

/// Look of the interface (`[ide] appearance`, `accent`,
/// `system_title_bar` and `hamburger_menu`); unknown or missing values take the defaults.
pub fn read_look(path: &Path) -> crate::theme::Look {
    let ide = Config::load(path).map(|c| c.ide).unwrap_or_default();
    let default = crate::theme::Look::default();
    crate::theme::Look {
        mode: ide
            .appearance
            .as_deref()
            .and_then(crate::theme::Mode::from_key)
            .unwrap_or(default.mode),
        accent: ide
            .accent
            .as_deref()
            .and_then(crate::theme::parse_hex)
            .map(|c| egui::Color32::from_rgb(c.r(), c.g(), c.b()))
            .unwrap_or(default.accent),
        integrated_title_bar: crate::title_bar::AVAILABLE && ide.system_title_bar != Some(true),
        hamburger_menu: ide.hamburger_menu.unwrap_or(default.hamburger_menu),
    }
}

/// Writes the look of the interface in `[ide]`; default values remove
/// their key.
pub fn write_look(path: &Path, look: &crate::theme::Look) -> Result<(), String> {
    if read_look(path) == *look {
        return Ok(());
    }
    let default = crate::theme::Look::default();
    edit_ide_table(path, |table| {
        if look.mode == default.mode {
            table.remove("appearance");
        } else {
            table.insert("appearance", toml_edit::value(look.mode.key()));
        }
        if look.accent == default.accent {
            table.remove("accent");
        } else {
            table.insert(
                "accent",
                toml_edit::value(crate::theme::to_hex(look.accent)),
            );
        }
        if look.integrated_title_bar == default.integrated_title_bar {
            table.remove("system_title_bar");
        } else {
            table.insert(
                "system_title_bar",
                toml_edit::value(!look.integrated_title_bar),
            );
        }
        if look.hamburger_menu == default.hamburger_menu {
            table.remove("hamburger_menu");
        } else {
            table.insert("hamburger_menu", toml_edit::value(look.hamburger_menu));
        }
    })
}

/// Writes the current editor theme in its section of `c64.toml`, keeping
/// the rest of the file.
pub fn write_theme(path: &Path, theme: &crate::theme::Theme) -> Result<(), String> {
    let mut file = ConfigFile::open(path, "")?;
    let doc = &mut file.doc;
    let section = crate::theme::SECTION;
    let table = doc
        .entry(section)
        .or_insert_with(toml_edit::table)
        .as_table_like_mut()
        .ok_or_else(|| {
            tr!(
                "[{section}] is not a table in {path}",
                section = section,
                path = path.display()
            )
        })?;
    theme.write_into(table);
    file.save()
}

/// Operating system, for the location of the files.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum System {
    /// Linux and the other systems that follow the freedesktop standard.
    Freedesktop,
    Windows,
    MacOs,
}

impl System {
    pub const CURRENT: Self = if cfg!(windows) {
        Self::Windows
    } else if cfg!(target_os = "macos") {
        Self::MacOs
    } else {
        Self::Freedesktop
    };
}

/// Path held by an environment variable.
fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from)
}

/// Configuration folder of the user, whatever `c64.toml` is used:
///
/// - Linux: `$XDG_CONFIG_HOME/kernal-studio` (`~/.config/kernal-studio` by
///   default);
/// - Windows: `%APPDATA%\kernal-studio`;
/// - macOS: `~/Library/Application Support/kernal-studio`.
///
/// None in the tests: they neither read nor write what belongs to the user.
fn user_config_dir() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    config_dir_from(System::CURRENT, env_path)
}

/// Folder of the user's themes.
pub fn themes_dir() -> Option<PathBuf> {
    user_config_dir().map(|d| d.join("themes"))
}

/// Folder of the downloaded test files.
pub fn test_resources_dir() -> Option<PathBuf> {
    user_config_dir().map(|d| d.join("test-resources"))
}

/// Folder of the unsaved work, for after a crash (decision 0050).
pub fn recovery_dir() -> Option<PathBuf> {
    user_config_dir().map(|d| d.join("recovery"))
}

/// Log of the crashes.
pub fn crash_log() -> Option<PathBuf> {
    user_config_dir().map(|d| d.join("crash.log"))
}

/// Folder of the user's documentation packs. Packs generated in the Settings
/// and imported ones go there.
pub fn doc_dir() -> Option<PathBuf> {
    user_config_dir().map(|d| d.join("doc"))
}

/// Folder of the packs installed with the IDE.
pub fn installed_doc_dir() -> Option<PathBuf> {
    installed_doc_dir_from(System::CURRENT, &std::env::current_exe().ok()?)
}

/// - Linux: `<prefix>/share/kernal-studio/doc`, for `<prefix>/bin/kernal-studio`;
/// - Windows: `doc`, next to the program;
/// - macOS: `Contents/Resources/doc`, for `Contents/MacOS/kernal-studio`.
fn installed_doc_dir_from(os: System, exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    Some(match os {
        System::Freedesktop => dir.parent()?.join("share/kernal-studio/doc"),
        System::Windows => dir.join("doc"),
        System::MacOs => dir.parent()?.join("Resources/doc"),
    })
}

/// Folders searched for documentation packs, in order.
pub fn doc_dirs() -> Vec<(PathBuf, c64_docs::catalog::Origin)> {
    use c64_docs::catalog::Origin;
    let mut dirs = Vec::new();
    if let Some(d) = doc_dir() {
        dirs.push((d, Origin::User));
    }
    if let Some(d) = installed_doc_dir() {
        dirs.push((d, Origin::Installed));
    }
    dirs
}

/// Joystick settings of `c64.toml` (defaults if missing or unreadable).
pub fn read_joystick(path: &Path) -> crate::joystick::JoystickSettings {
    Config::load(path)
        .map(|c| c.joystick.settings())
        .unwrap_or_default()
}

/// Writes the joystick settings in the `[joystick]` section of `c64.toml`,
/// keeping the rest of the file. Default values are removed (the section is
/// deleted if empty).
pub fn write_joystick(
    path: &Path,
    settings: &crate::joystick::JoystickSettings,
) -> Result<(), String> {
    use crate::joystick::{JoystickSettings, KEY_NAMES, PAD_KEY_NAMES};
    let mut file = ConfigFile::open(path, "")?;
    let doc = &mut file.doc;
    let d = JoystickSettings::default();
    let mut entries: Vec<(&str, Option<toml_edit::Item>)> = Vec::new();
    for (name, input, default) in [
        ("port1_input", settings.inputs[0], d.inputs[0]),
        ("port2_input", settings.inputs[1], d.inputs[1]),
    ] {
        entries.push((
            name,
            (input != default).then(|| toml_edit::value(input.key())),
        ));
    }
    for ((name, key), default) in KEY_NAMES.iter().zip(settings.keys).zip(d.keys) {
        entries.push((name, (key != default).then(|| toml_edit::value(key.name()))));
    }
    for ((name, inputs), default) in PAD_KEY_NAMES.iter().zip(&settings.pad.0).zip(&d.pad.0) {
        let list = || {
            inputs
                .iter()
                .map(|i| i.name())
                .collect::<toml_edit::Array>()
        };
        entries.push((name, (inputs != default).then(|| toml_edit::value(list()))));
    }
    for (name, device, default) in [
        ("port1_device", settings.devices[0], d.devices[0]),
        ("port2_device", settings.devices[1], d.devices[1]),
    ] {
        entries.push((
            name,
            (device != default).then(|| toml_edit::value(device.key())),
        ));
    }
    for (name, on, default) in [
        ("port1_autofire", settings.autofire[0], d.autofire[0]),
        ("port2_autofire", settings.autofire[1], d.autofire[1]),
        (
            "port1_second_button",
            settings.second_button[0],
            d.second_button[0],
        ),
        (
            "port2_second_button",
            settings.second_button[1],
            d.second_button[1],
        ),
    ] {
        entries.push((name, (on != default).then(|| toml_edit::value(on))));
    }
    entries.push((
        "autofire_rate",
        (settings.autofire_rate != d.autofire_rate)
            .then(|| toml_edit::value(i64::from(settings.autofire_rate))),
    ));
    let table = doc
        .entry("joystick")
        .or_insert_with(toml_edit::table)
        .as_table_like_mut()
        .ok_or_else(|| {
            tr!(
                "[{section}] is not a table in {path}",
                section = "joystick",
                path = path.display()
            )
        })?;
    for (name, item) in entries {
        match item {
            Some(item) => {
                table.insert(name, item);
            }
            None => {
                table.remove(name);
            }
        }
    }
    if table.is_empty() {
        doc.remove("joystick");
    }
    file.save()
}

/// Writes the joystick keys, gamepad controls and autofire rate, keeping the
/// ports, devices, autofire and second button switches of the file.
pub fn write_joystick_controls(
    path: &Path,
    keys: [egui::Key; 6],
    pad: &crate::joystick::PadMapping,
    autofire_rate: u8,
) -> Result<(), String> {
    let settings = crate::joystick::JoystickSettings {
        keys,
        pad: pad.clone(),
        autofire_rate,
        ..read_joystick(path)
    };
    write_joystick(path, &settings)
}

/// List of recent projects after opening `root`: first, without
/// duplicates, limited to [`MAX_RECENT`].
pub fn push_recent(list: &[PathBuf], root: &Path) -> Vec<PathBuf> {
    let mut out = vec![root.to_path_buf()];
    out.extend(list.iter().filter(|p| p.as_path() != root).cloned());
    out.truncate(MAX_RECENT);
    out
}

/// Language chosen in `c64.toml` (`[ide] language`); `None`: follow the
/// system language.
pub fn read_language(path: &Path) -> Option<c64_i18n::Lang> {
    Config::load(path)
        .ok()?
        .ide
        .language
        .and_then(|code| c64_i18n::Lang::from_code(&code))
}

/// Language of the interface: the one chosen in `c64.toml`, otherwise the
/// system language.
pub fn effective_language(choice: Option<c64_i18n::Lang>) -> c64_i18n::Lang {
    choice.unwrap_or_else(c64_i18n::system_lang)
}

/// Writes the language in the `[ide]` section; `None` removes the key
/// (system language).
pub fn write_language(path: &Path, choice: Option<c64_i18n::Lang>) -> Result<(), String> {
    if read_language(path) == choice {
        return Ok(());
    }
    edit_ide_table(path, |table| match choice {
        Some(lang) => {
            table.insert("language", toml_edit::value(lang.code()));
        }
        None => {
            table.remove("language");
        }
    })
}

/// Does the IDE look for a newer version when it starts (`[ide] check_updates`, no by
/// default)?
pub fn read_check_updates(path: &Path) -> bool {
    Config::load(path)
        .ok()
        .and_then(|c| c.ide.check_updates)
        .unwrap_or(false)
}

pub fn write_check_updates(path: &Path, on: bool) -> Result<(), String> {
    edit_ide_table(path, |table| {
        if on {
            table.insert("check_updates", toml_edit::value(true));
        } else {
            table.remove("check_updates");
        }
    })
}

/// May the AppImage offer to add itself to the applications menu (`[ide]
/// offer_launcher`, yes until the user answers)?
pub fn read_offer_launcher(path: &Path) -> bool {
    Config::load(path)
        .ok()
        .and_then(|c| c.ide.offer_launcher)
        .unwrap_or(true)
}

/// The user answered, or removed the launcher: the question is not asked again.
pub fn stop_offering_launcher(path: &Path) -> Result<(), String> {
    edit_ide_table(path, |table| {
        table.insert("offer_launcher", toml_edit::value(false));
    })
}

/// Are the documented zones shown in the memory view (`[ide]
/// memory_zones`, yes by default)?
pub fn read_memory_zones(path: &Path) -> bool {
    Config::load(path)
        .ok()
        .and_then(|c| c.ide.memory_zones)
        .unwrap_or(true)
}

pub fn write_memory_zones(path: &Path, on: bool) -> Result<(), String> {
    edit_ide_table(path, |table| {
        table.insert("memory_zones", toml_edit::value(on));
    })
}

/// Text column of the memory view (`[ide] memory_text`), as written there;
/// `None` when absent.
pub fn read_memory_text(path: &Path) -> Option<String> {
    Config::load(path).ok().and_then(|c| c.ide.memory_text)
}

pub fn write_memory_text(path: &Path, key: &str) -> Result<(), String> {
    edit_ide_table(path, |table| {
        table.insert("memory_text", toml_edit::value(key));
    })
}

/// Groups of toolbar icons hidden: those of `[ide] toolbar_hidden` among
/// the groups shown by default, and the groups hidden by default that
/// `[ide] toolbar_shown` does not list. Unknown names are ignored.
pub fn read_toolbar_hidden(path: &Path) -> Vec<crate::toolbar::ToolbarGroup> {
    use crate::toolbar::ToolbarGroup;
    let ide = Config::load(path).map(|c| c.ide).unwrap_or_default();
    let listed = |list: &Option<Vec<String>>, g: ToolbarGroup| {
        list.as_ref()
            .is_some_and(|l| l.iter().any(|k| k == g.key()))
    };
    ToolbarGroup::ALL
        .into_iter()
        .filter(|&g| match g.shown_by_default() {
            true => listed(&ide.toolbar_hidden, g),
            false => !listed(&ide.toolbar_shown, g),
        })
        .collect()
}

/// Writes the hidden toolbar groups as the exceptions to the defaults
/// (`toolbar_hidden`, `toolbar_shown`); a key with nothing to list is
/// removed.
pub fn write_toolbar_hidden(
    path: &Path,
    hidden: &[crate::toolbar::ToolbarGroup],
) -> Result<(), String> {
    use crate::toolbar::ToolbarGroup;
    if read_toolbar_hidden(path) == hidden {
        return Ok(());
    }
    let exceptions = |shown_by_default: bool| -> toml_edit::Array {
        ToolbarGroup::ALL
            .into_iter()
            .filter(|g| g.shown_by_default() == shown_by_default)
            .filter(|g| hidden.contains(g) == shown_by_default)
            .map(|g| g.key())
            .collect()
    };
    edit_ide_table(path, |table| {
        for (key, array) in [
            ("toolbar_hidden", exceptions(true)),
            ("toolbar_shown", exceptions(false)),
        ] {
            if array.is_empty() {
                table.remove(key);
            } else {
                table.insert(key, toml_edit::value(array));
            }
        }
    })
}

/// Recent projects read from `c64.toml` (empty list if missing or unreadable).
pub fn read_recent(path: &Path) -> Vec<PathBuf> {
    Config::load(path)
        .map(|c| c.ide.recent_projects)
        .unwrap_or_default()
}

/// Writes the list of recent projects in the `[ide]` section of
/// `c64.toml`, keeping the rest of the file and its comments.
pub fn write_recent(path: &Path, list: &[PathBuf]) -> Result<(), String> {
    write_ide_list(
        path,
        "recent_projects",
        list.iter().map(|p| p.to_string_lossy().into_owned()),
    )
}

/// Documentation pages seen last, read from `c64.toml` (`manual#anchor`).
pub fn read_recent_docs(path: &Path) -> Vec<Target> {
    let list = Config::load(path)
        .map(|c| c.ide.recent_docs)
        .unwrap_or_default();
    list.iter()
        .filter(|t| t.contains('#'))
        .map(|t| Target::parse(t, ""))
        .collect()
}

/// Writes the documentation pages seen last in the `[ide]` section.
pub fn write_recent_docs(path: &Path, list: &[Target]) -> Result<(), String> {
    write_ide_list(path, "recent_docs", list.iter().map(Target::to_string))
}

/// Writes a list of texts in the `[ide]` section, one per line, readable by
/// hand; an empty list removes the key.
fn write_ide_list(
    path: &Path,
    key: &str,
    list: impl Iterator<Item = String>,
) -> Result<(), String> {
    let mut array = toml_edit::Array::new();
    for text in list {
        let mut v = toml_edit::Value::from(text);
        v.decor_mut().set_prefix("\n    ");
        array.push_formatted(v);
    }
    edit_ide_table(path, |table| {
        if array.is_empty() {
            table.remove(key);
        } else {
            array.set_trailing("\n");
            array.set_trailing_comma(true);
            table.insert(key, toml_edit::value(array));
        }
    })
}

/// Layout of the interface read from the `[ide]` section (built-in
/// profiles if the file is missing or unreadable).
pub fn read_layout(path: &Path) -> crate::layout::Layout {
    let ide = Config::load(path).map(|c| c.ide).unwrap_or_default();
    crate::layout::Layout::from_saved(&crate::layout::Saved {
        profiles: ide.profiles,
        active: ide.profile,
    })
}

/// Writes the layout profiles in the `[ide]` section: one
/// `[[ide.profiles]]` table per profile, and `profile`, the shown profile.
pub fn write_layout(path: &Path, layout: &crate::layout::Layout) -> Result<(), String> {
    let saved = layout.to_saved();
    edit_ide_table(path, |table| {
        let list = |v: &[String]| -> toml_edit::Item {
            toml_edit::value(v.iter().map(String::as_str).collect::<toml_edit::Array>())
        };
        let mut profiles = toml_edit::ArrayOfTables::new();
        for p in &saved.profiles {
            let mut t = toml_edit::Table::new();
            t.insert("id", toml_edit::value(p.id as i64));
            t.insert("open", list(&p.open));
            t.insert("left", list(&p.left));
            t.insert("right", list(&p.right));
            t.insert("bottom", list(&p.bottom));
            t.insert("floating", list(&p.floating));
            profiles.push(t);
        }
        if let Some(id) = saved.active {
            table.insert("profile", toml_edit::value(id as i64));
        }
        table.insert("profiles", toml_edit::Item::ArrayOfTables(profiles));
    })
}

/// Edits the `[ide]` section of `c64.toml` (created if needed), keeping the
/// rest of the file and its comments.
fn edit_ide_table(
    path: &Path,
    edit: impl FnOnce(&mut dyn toml_edit::TableLike),
) -> Result<(), String> {
    let mut file = ConfigFile::open(path, HEADER)?;
    let doc = &mut file.doc;
    let table = doc
        .entry("ide")
        .or_insert_with(toml_edit::table)
        .as_table_like_mut()
        .ok_or_else(|| {
            tr!(
                "[{section}] is not a table in {path}",
                section = "ide",
                path = path.display()
            )
        })?;
    edit(table);
    file.save()
}

/// Default location of `c64.toml` (without `--config`): the one of the
/// user's configuration folder if it exists, otherwise `c64.toml` of the
/// current folder if it exists (development in the repository), otherwise
/// the first one, which the Settings will create.
pub fn default_path() -> PathBuf {
    resolve_default_path(user_config_dir(), |p| p.is_file())
}

/// Configuration folder, from the environment variables. Empty and relative
/// values are ignored, as the freedesktop standard requires.
fn config_dir_from(os: System, var: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    let var = |name: &str| var(name).filter(|p| p.is_absolute());
    let base = match os {
        System::Freedesktop => {
            var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME")?.join(".config")))?
        }
        System::Windows => {
            var("APPDATA").or_else(|| Some(var("USERPROFILE")?.join("AppData/Roaming")))?
        }
        System::MacOs => var("HOME")?.join("Library/Application Support"),
    };
    Some(base.join(APP_DIR))
}

/// Name of the application folders (configuration, data, debugger state in
/// a project).
pub const APP_DIR: &str = "kernal-studio";

fn resolve_default_path(config_dir: Option<PathBuf>, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let local = PathBuf::from("c64.toml");
    let Some(user) = config_dir.map(|d| d.join("c64.toml")) else {
        return local;
    };
    if exists(&user) || !exists(&local) {
        user
    } else {
        local
    }
}

/// First line of a file created by the IDE.
const HEADER: &str =
    "# Local configuration of Kernal Studio (not versioned). See c64.example.toml.\n";

/// `c64.toml` being edited: the comments and the other keys are kept.
struct ConfigFile<'a> {
    path: &'a Path,
    /// Content on the disk, empty if there is no file.
    text: String,
    doc: toml_edit::DocumentMut,
}

impl<'a> ConfigFile<'a> {
    /// Reads the file; a missing one starts with `header`.
    fn open(path: &'a Path, header: &str) -> Result<Self, String> {
        let (text, start) = match std::fs::read_to_string(path) {
            Ok(t) => (t.clone(), t),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (String::new(), header.into()),
            Err(e) => {
                return Err(tr!(
                    "Cannot read {path}: {error}",
                    path = path.display(),
                    error = e
                ));
            }
        };
        let doc = start.parse().map_err(|e: toml_edit::TomlError| {
            tr!(
                "{path} is invalid: {error}",
                path = path.display(),
                error = e
            )
        })?;
        Ok(Self { path, text, doc })
    }

    /// Writes the file if it changed.
    fn save(self) -> Result<(), String> {
        let text = self.doc.to_string();
        if text == self.text {
            return Ok(());
        }
        create_parent(self.path)?;
        crate::safe_write::write_atomic(self.path, text.as_bytes()).map_err(|e| {
            tr!(
                "Cannot write {path}: {error}",
                path = self.path.display(),
                error = e
            )
        })
    }
}

/// Creates the folder of the configuration file if it does not exist yet.
fn create_parent(path: &Path) -> Result<(), String> {
    match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => std::fs::create_dir_all(dir).map_err(|e| {
            tr!(
                "Cannot create {path}: {error}",
                path = dir.display(),
                error = e
            )
        }),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests::TempDir;

    /// Absolute path on the system that runs the tests.
    fn abs(path: &str) -> PathBuf {
        PathBuf::from(format!("{}{path}", if cfg!(windows) { "C:" } else { "" }))
    }

    #[test]
    fn config_file_location() {
        let dir = abs("/home/u/.config/kernal-studio");
        let user = dir.join("c64.toml");
        let local = PathBuf::from("c64.toml");
        let some = || Some(dir.clone());
        // Nothing exists: the one of the user, to be created.
        assert_eq!(resolve_default_path(some(), |_| false), user);
        // Only the one in the current folder exists: it is used.
        let only_local = |q: &Path| q == Path::new("c64.toml");
        assert_eq!(resolve_default_path(some(), only_local), local);
        // Both: the one of the user wins.
        assert_eq!(resolve_default_path(some(), |_| true), user);
        // No configuration folder: current folder.
        assert_eq!(resolve_default_path(None, |_| false), local);
    }

    #[test]
    fn config_folder_of_each_system() {
        let dir = |os, vars: &[(&str, PathBuf)]| {
            config_dir_from(os, |name| {
                vars.iter().find(|v| v.0 == name).map(|v| v.1.clone())
            })
        };
        let home = ("HOME", abs("/home/u"));
        let default = Some(abs("/home/u/.config/kernal-studio"));
        assert_eq!(
            dir(System::Freedesktop, std::slice::from_ref(&home)),
            default
        );
        // Absolute XDG_CONFIG_HOME is honored, relative is ignored.
        let xdg = |p| [home.clone(), ("XDG_CONFIG_HOME", p)];
        assert_eq!(
            dir(System::Freedesktop, &xdg(abs("/x/conf"))),
            Some(abs("/x/conf/kernal-studio"))
        );
        assert_eq!(dir(System::Freedesktop, &xdg("rel".into())), default);
        assert_eq!(
            dir(System::MacOs, &[home]),
            Some(abs("/home/u/Library/Application Support/kernal-studio"))
        );
        let profile = ("USERPROFILE", abs("/Users/u"));
        let roaming = Some(abs("/Users/u/AppData/Roaming/kernal-studio"));
        assert_eq!(
            dir(System::Windows, std::slice::from_ref(&profile)),
            roaming
        );
        assert_eq!(
            dir(System::Windows, &[profile, ("APPDATA", abs("/data"))]),
            Some(abs("/data/kernal-studio"))
        );
        for os in [System::Freedesktop, System::Windows, System::MacOs] {
            assert_eq!(dir(os, &[]), None);
        }
    }

    #[test]
    fn installed_documentation_of_each_system() {
        let dir = |os, exe| installed_doc_dir_from(os, Path::new(exe));
        assert_eq!(
            dir(System::Freedesktop, "/usr/bin/kernal-studio"),
            Some("/usr/share/kernal-studio/doc".into())
        );
        assert_eq!(
            dir(System::Windows, "/ks/kernal-studio.exe"),
            Some("/ks/doc".into())
        );
        assert_eq!(
            dir(System::MacOs, "/K.app/Contents/MacOS/kernal-studio"),
            Some("/K.app/Contents/Resources/doc".into())
        );
    }

    #[test]
    fn check_at_startup_is_off_unless_asked() {
        let tmp = TempDir::new();
        let path = tmp.0.join("c64.toml");
        assert!(!read_check_updates(&path));
        std::fs::write(&path, "[ide]\nlanguage = \"fr\" # mine\n").unwrap();
        write_check_updates(&path, true).unwrap();
        assert!(read_check_updates(&path));
        write_check_updates(&path, false).unwrap();
        assert!(!read_check_updates(&path));
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, "[ide]\nlanguage = \"fr\" # mine\n");
    }

    #[test]
    fn the_launcher_is_offered_until_answered() {
        let tmp = TempDir::new();
        let path = tmp.0.join("c64.toml");
        assert!(read_offer_launcher(&path));
        stop_offering_launcher(&path).unwrap();
        assert!(!read_offer_launcher(&path));
    }

    #[test]
    fn language_is_written_to_the_ide_section() {
        let tmp = TempDir::new();
        let path = tmp.0.join("c64.toml");
        assert_eq!(read_language(&path), None);
        write_language(&path, Some(c64_i18n::Lang::Fr)).unwrap();
        assert_eq!(read_language(&path), Some(c64_i18n::Lang::Fr));
        write_language(&path, None).unwrap();
        assert_eq!(read_language(&path), None);
        assert!(!std::fs::read_to_string(&path).unwrap().contains("language"));
    }

    #[test]
    fn writing_creates_the_config_directory() {
        let tmp = TempDir::new();
        let path = tmp.0.join("kernal-studio/c64.toml");
        write_recent(&path, &[PathBuf::from("/a")]).unwrap();
        assert_eq!(read_recent(&path), [PathBuf::from("/a")]);
    }

    #[test]
    fn recent_projects_list() {
        let p = |s: &str| PathBuf::from(s);
        let list = push_recent(&[p("/a"), p("/b"), p("/c")], &p("/b"));
        assert_eq!(list, [p("/b"), p("/a"), p("/c")]);
        let many: Vec<PathBuf> = (0..12).map(|i| p(&format!("/p{i}"))).collect();
        let list = push_recent(&many, &p("/new"));
        assert_eq!(list.len(), MAX_RECENT);
        assert_eq!(list[0], p("/new"));
        assert_eq!(list[9], p("/p8"));
    }

    #[test]
    fn recent_projects_are_written_to_the_ide_section() {
        let tmp = TempDir::new();
        let path = tmp.0.join("c64.toml");
        std::fs::write(&path, "# header\n[kickass]\njar = \"/k.jar\" # 5.25\n").unwrap();
        let list = [PathBuf::from("/x/Game"), PathBuf::from("/y/Démo")];
        write_recent(&path, &list).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# header\n"), "{text}");
        assert!(text.contains("jar = \"/k.jar\" # 5.25"), "{text}");
        assert_eq!(read_recent(&path), list);
        write_recent(&path, &[]).unwrap();
        assert!(read_recent(&path).is_empty());
        // Missing file: created.
        let new = tmp.0.join("new.toml");
        write_recent(&new, &list[..1]).unwrap();
        assert_eq!(read_recent(&new), list[..1]);
    }

    #[test]
    fn recent_docs_are_written_to_the_ide_section() {
        let tmp = TempDir::new();
        let path = tmp.0.join("c64.toml");
        write_recent(&path, &[PathBuf::from("/a")]).unwrap();
        let list = [Target::new("6510", "lda"), Target::new("sid", "")];
        write_recent_docs(&path, &list).unwrap();
        assert_eq!(read_recent_docs(&path), list);
        assert_eq!(read_recent(&path), [PathBuf::from("/a")]);
        write_recent_docs(&path, &[]).unwrap();
        assert!(read_recent_docs(&path).is_empty());
    }

    #[test]
    fn layout_in_the_ide_section() {
        use crate::layout::{Layout, Pane, Place};
        let tmp = TempDir::new();
        let path = tmp.0.join("c64.toml");
        assert_eq!(read_layout(&path), Layout::default());
        write_recent(&path, &[PathBuf::from("/a")]).unwrap();
        let mut layout = Layout::default();
        layout.activate_run_profile();
        layout.toggle(Pane::Stack);
        layout.set_floating(Pane::Screen, true);
        layout.move_to(Pane::Cpu, Place::Bottom, 0);
        layout.take_dirty();
        write_layout(&path, &layout).unwrap();
        assert_eq!(read_layout(&path), layout);
        // Rewrite: the profiles are replaced, not added.
        layout.activate_edit_profile();
        layout.toggle(Pane::Git);
        layout.take_dirty();
        write_layout(&path, &layout).unwrap();
        assert_eq!(read_layout(&path), layout);
        assert_eq!(read_recent(&path), [PathBuf::from("/a")]);
    }

    #[test]
    fn joystick_section() {
        use crate::joystick::{Input, JoystickSettings};
        let dir = std::env::temp_dir().join(format!("kernal-studio-joy-{}", std::process::id()));
        let path = dir.join("c64.toml");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(read_joystick(&path), JoystickSettings::default());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "# kept\n[roms]\nkernal = \"k\"\n").unwrap();
        let mut s = JoystickSettings {
            inputs: [Input::Keys, Input::None],
            ..Default::default()
        };
        s.keys[4] = egui::Key::Space;
        s.pad.bind(0, crate::joystick::PadInput::Raw(65824), true);
        s.pad.0[1].clear();
        s.devices[0] = crate::joystick::Device::Paddles;
        s.autofire[1] = true;
        s.autofire_rate = 15;
        s.second_button[1] = true;
        s.keys[5] = egui::Key::Enter;
        write_joystick(&path, &s).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("port1_device = \"paddles\"") && !text.contains("port2_device"));
        assert!(text.contains("port2_autofire = true") && !text.contains("port1_autofire"));
        assert!(text.contains("autofire_rate = 15"));
        assert!(text.contains("port2_second_button = true") && text.contains("fire2 = \"Enter\""));
        assert!(text.starts_with("# kept"));
        assert!(text.contains("port1_input = \"keys\""));
        assert!(text.contains("port2_input = \"none\""));
        assert!(text.contains("fire = \"Space\"") && !text.contains("\nup ="));
        assert!(text.contains("gamepad_up = [\"DPadUp\", \"LeftStickUp\", \"Button65824\"]"));
        assert!(text.contains("gamepad_down = []") && !text.contains("gamepad_fire"));
        assert_eq!(read_joystick(&path), s);
        // Back to the defaults: the section disappears.
        write_joystick(&path, &JoystickSettings::default()).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("joystick"));
        // Default controls of the second button taken by the first one.
        std::fs::write(
            &path,
            "[joystick]\nfire = \"ShiftRight\"\ngamepad_fire = [\"East\"]\n",
        )
        .unwrap();
        let read = read_joystick(&path);
        assert_eq!(read.keys[5], egui::Key::ShiftLeft);
        assert!(read.pad.0[5].is_empty() && read.pad.0[4].len() == 1);
        // A light pen fits port 1 only.
        std::fs::write(
            &path,
            "[joystick]\nport1_device = \"lightpen\"\nport2_device = \"lightpen\"\n",
        )
        .unwrap();
        use crate::joystick::Device;
        assert_eq!(
            read_joystick(&path).devices,
            [Device::LightPen, Device::Joystick]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn theme_sections() {
        use crate::theme::EditorColor;
        let dir = std::env::temp_dir().join(format!("kernal-studio-theme-{}", std::process::id()));
        let path = dir.join("c64.toml");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(read_theme(&path), crate::theme::default_theme());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "# kept\n[roms]\nkernal = \"k\"\n").unwrap();
        let mut t = crate::theme::builtins().pop().unwrap();
        t.colors[EditorColor::Background as usize] = egui::Color32::from_rgb(1, 2, 3);
        write_theme(&path, &t).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# kept") && text.contains("[editor_theme]"));
        assert!(text.contains("background = \"#010203\""));
        assert_eq!(read_theme(&path), t);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn look_in_ide_section() {
        use crate::theme::{Look, Mode};
        let tmp = TempDir::new();
        let path = tmp.0.join("c64.toml");
        assert_eq!(read_look(&path), Look::default());
        std::fs::write(&path, "# kept\n[ide]\nlanguage = \"fr\"\n").unwrap();
        assert_eq!(read_look(&path), Look::default());
        let look = Look {
            mode: Mode::Light,
            accent: egui::Color32::from_rgb(1, 2, 3),
            integrated_title_bar: false,
            hamburger_menu: true,
        };
        write_look(&path, &look).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# kept") && text.contains("language = \"fr\""));
        assert!(text.contains("appearance = \"light\"") && text.contains("accent = \"#010203\""));
        assert_eq!(read_look(&path), look);
        // Back to the defaults: the keys disappear.
        write_look(&path, &Look::default()).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("appearance") && !text.contains("accent"));
        assert!(!text.contains("system_title_bar") && !text.contains("hamburger_menu"));
        // Unknown values: the defaults.
        std::fs::write(&path, "[ide]\nappearance = \"pink\"\naccent = \"blue\"\n").unwrap();
        assert_eq!(read_look(&path), Look::default());
    }

    #[test]
    fn memory_zones_preference() {
        let tmp = TempDir::new();
        let path = tmp.0.join("c64.toml");
        assert!(read_memory_zones(&path), "shown by default");
        std::fs::write(&path, "# header\n[ide]\nlanguage = \"fr\"\n").unwrap();
        write_memory_zones(&path, false).unwrap();
        assert!(!read_memory_zones(&path));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("# header") && text.contains("language = \"fr\""));
        write_memory_zones(&path, true).unwrap();
        assert_eq!(read_memory_text(&path), None);
        write_memory_text(&path, "petscii").unwrap();
        assert_eq!(read_memory_text(&path).as_deref(), Some("petscii"));
        assert!(read_memory_zones(&path));
    }

    #[test]
    fn hidden_toolbar_groups() {
        use crate::toolbar::ToolbarGroup;
        let tmp = TempDir::new();
        let path = tmp.0.join("c64.toml");
        assert_eq!(
            read_toolbar_hidden(&path),
            [ToolbarGroup::Video],
            "all shown by default, except the video standard"
        );
        std::fs::write(&path, "# header\n[ide]\nlanguage = \"fr\"\n").unwrap();
        let hidden = [ToolbarGroup::Drive, ToolbarGroup::Datasette];
        write_toolbar_hidden(&path, &hidden).unwrap();
        assert_eq!(read_toolbar_hidden(&path), hidden);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("# header"), "{text}");
        assert!(
            text.contains("toolbar_hidden = [\"drive\", \"datasette\"]"),
            "{text}"
        );
        assert!(text.contains("toolbar_shown = [\"video\"]"), "{text}");
        // An unknown group (from a later version) is ignored.
        std::fs::write(&path, "[ide]\ntoolbar_hidden = [\"files\", \"later\"]\n").unwrap();
        assert_eq!(
            read_toolbar_hidden(&path),
            [ToolbarGroup::Files, ToolbarGroup::Video]
        );
        // Back to the defaults: nothing stored.
        write_toolbar_hidden(&path, &[ToolbarGroup::Video]).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("toolbar_"), "{text}");
    }

    #[test]
    fn sound_settings() {
        use c64_core::sid::SidModel;
        let tmp = TempDir::new();
        let path = tmp.0.join("c64.toml");
        assert_eq!(read_sid_model(&path), SidModel::Mos6581);
        assert!(!read_muted(&path));
        assert_eq!(read_volume(&path), 100);
        write_sid_model(&path, SidModel::Mos8580).unwrap();
        write_vic_model(&path, c64_core::VicModel::New).unwrap();
        write_muted(&path, true).unwrap();
        write_volume(&path, 140).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("sid_model = \"8580\""), "{text}");
        assert!(text.contains("vic_model = \"new\""), "{text}");
        assert_eq!(read_vic_model(&path), c64_core::VicModel::New);
        assert!(text.contains("muted = true"), "{text}");
        assert!(!text.contains("volume"), "100 % is the default: {text}");
        write_volume(&path, 35).unwrap();
        assert_eq!(read_sid_model(&path), SidModel::Mos8580);
        assert!(read_muted(&path));
        assert_eq!(read_volume(&path), 35);
        // Defaults remove the keys, then the section.
        write_sid_model(&path, SidModel::Mos6581).unwrap();
        write_vic_model(&path, c64_core::VicModel::Old).unwrap();
        write_muted(&path, false).unwrap();
        write_volume(&path, 100).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("emulator"), "{text}");
        std::fs::write(&path, "[emulator]\nsid_model = \"6582\"\nvolume = -4\n").unwrap();
        assert_eq!(read_sid_model(&path), SidModel::Mos6581, "unknown: 6581");
        assert_eq!(read_volume(&path), 0);
    }

    #[test]
    fn crt_section() {
        use crate::crt::Crt;
        let tmp = TempDir::new();
        let path = tmp.0.join("c64.toml");
        assert_eq!(read_crt(&path), Crt::default());
        write_crt(&path, &Crt::default()).unwrap();
        assert!(!path.exists(), "the default values write nothing");
        let crt = Crt {
            enabled: true,
            curvature: 0,
            ..Crt::default()
        };
        write_crt(&path, &crt).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, "[crt]\nenabled = true\ncurvature = 0\n");
        assert_eq!(read_crt(&path), crt);
        write_crt(&path, &Crt::default()).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("crt"), "{text}");
        std::fs::write(&path, "[crt]\nscanlines = 400\nbeam_width = -1\n").unwrap();
        let read = read_crt(&path);
        assert_eq!((read.scanlines, read.beam_width), (100, 0));
    }

    #[test]
    fn default_video_standard() {
        use c64_core::VideoStandard;
        let tmp = TempDir::new();
        let path = tmp.0.join("c64.toml");
        assert_eq!(read_video(&path), VideoStandard::Pal);
        write_video(&path, VideoStandard::Pal).unwrap();
        assert!(!path.exists(), "the default value writes nothing");
        std::fs::write(&path, "# header\n[emulator]\nvideo = \"pal\" # mine\n").unwrap();
        write_video(&path, VideoStandard::Ntsc).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, "# header\n[emulator]\nvideo = \"ntsc\" # mine\n");
        assert_eq!(read_video(&path), VideoStandard::Ntsc);
        write_video(&path, VideoStandard::Pal).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "# header\n");
        std::fs::write(&path, "[emulator]\nvideo = \"secam\"\n").unwrap();
        assert_eq!(read_video(&path), VideoStandard::Pal, "unknown: PAL");
    }

    #[test]
    fn keyboard_section() {
        use c64_core::keyboard::C64Key;
        let tmp = TempDir::new();
        let path = tmp.0.join("c64.toml");
        let default = crate::keymap::KeyboardSettings::default();
        assert_eq!(read_keyboard(&path), default);
        write_keyboard(&path, &default).unwrap();
        assert!(!path.exists(), "the default writes nothing");
        std::fs::write(&path, "# header\n[kickass]\njar = \"/k.jar\"\n").unwrap();
        let settings = crate::keymap::KeyboardSettings {
            positional: true,
            keys: [
                (egui::Key::F9, C64Key::RunStop),
                (egui::Key::Q, C64Key::Pound),
            ]
            .into(),
        };
        write_keyboard(&path, &settings).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# header\n"), "{text}");
        assert!(text.contains("mode = \"positional\""), "{text}");
        assert!(text.contains("[keyboard.keys]"), "{text}");
        assert_eq!(read_keyboard(&path), settings);
        write_keyboard(&path, &default).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("keyboard"), "{text}");
        assert!(text.contains("jar"), "{text}");
        // Unknown names are left out.
        std::fs::write(&path, "[keyboard.keys]\nF9 = \"Nope\"\nF10 = \"Pound\"\n").unwrap();
        assert_eq!(
            read_keyboard(&path).keys,
            [(egui::Key::F10, C64Key::Pound)].into()
        );
    }

    #[test]
    fn fonts_in_their_sections() {
        let tmp = TempDir::new();
        let path = tmp.0.join("c64.toml");
        assert_eq!(read_fonts(&path), Fonts::default());
        write_fonts(&path, &Fonts::default()).unwrap();
        assert!(!path.exists(), "the default values write nothing");
        std::fs::write(&path, "# header\n[editor]\ntab_width = 2 # mine\n").unwrap();
        let mut fonts = Fonts::default();
        fonts.editor.family = Some("Fira Code".into());
        fonts.docs.size = 18;
        write_fonts(&path, &fonts).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("tab_width = 2 # mine\nfont = \"Fira Code\"\n"));
        assert!(text.contains("[docs]\nfont_size = 18\n"), "{text}");
        assert_eq!(read_fonts(&path), fonts);
        assert_eq!(read_tab_width(&path), 2);
        write_fonts(&path, &Fonts::default()).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, "# header\n[editor]\ntab_width = 2 # mine\n");
        std::fs::write(
            &path,
            "[editor]\nfont = \" \"\nfont_size = 500\n[docs]\nfont_size = 12.6\n",
        )
        .unwrap();
        let fonts = read_fonts(&path);
        assert_eq!(fonts.editor.family, None);
        assert_eq!((fonts.editor.size, fonts.docs.size), (40, 13));
    }

    #[test]
    fn tab_width_in_the_editor_section() {
        let tmp = TempDir::new();
        let path = tmp.0.join("c64.toml");
        assert_eq!(read_tab_width(&path), 4, "missing file: default");
        write_tab_width(&path, 4).unwrap();
        assert!(!path.exists(), "the default value writes nothing");
        std::fs::write(&path, "# header\n[kickass]\njar = \"/k.jar\"\n").unwrap();
        write_tab_width(&path, 2).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# header\n"), "{text}");
        assert!(text.contains("[editor]\ntab_width = 2"), "{text}");
        assert_eq!(read_tab_width(&path), 2);
        write_tab_width(&path, 4).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("editor"));
        assert!(read_completion(&path));
        write_completion(&path, false).unwrap();
        assert!(!read_completion(&path));
        write_completion(&path, true).unwrap();
        assert!(
            !std::fs::read_to_string(&path)
                .unwrap()
                .contains("completion")
        );
        std::fs::write(&path, "[editor]\ntab_width = 0\n").unwrap();
        assert_eq!(read_tab_width(&path), 1, "clamped");
    }

    #[test]
    fn write_fields_keeps_comments_and_other_keys() {
        let tmp = TempDir::new();
        let path = tmp.0.join("c64.toml");
        std::fs::write(
            &path,
            "# header\n\n[roms]\nkernal = \"/a/kernal.bin\"   # 8 KB\nbasic = \"/a/basic.bin\"\n\n[other]\nkey = 3\n",
        )
        .unwrap();
        let mut values = read_fields(&path).unwrap();
        assert_eq!(values[0], "/a/kernal.bin");
        assert_eq!(values[1], "/a/basic.bin");
        values[0] = "/b/kernal.bin".into();
        values[1].clear();
        let jar = fields().position(|f| f.key == "jar").unwrap();
        values[jar] = "/k/KickAss.jar".into();
        write_fields(&path, &values).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# header\n"), "{text}");
        assert!(
            text.contains("kernal = \"/b/kernal.bin\"   # 8 KB"),
            "{text}"
        );
        assert!(!text.contains("basic"), "{text}");
        assert!(text.contains("[other]\nkey = 3"), "{text}");
        let config = Config::load(&path).unwrap();
        assert_eq!(config.kickass.jar, Some(PathBuf::from("/k/KickAss.jar")));
        // Missing file: created.
        let new = tmp.0.join("new.toml");
        assert!(read_fields(&new).unwrap().iter().all(String::is_empty));
        write_fields(&new, &values).unwrap();
        assert_eq!(read_fields(&new).unwrap(), values);
    }

    #[test]
    fn check_sizes_and_kinds() {
        let tmp = TempDir::new();
        let rom = tmp.0.join("chargen.bin");
        std::fs::write(&rom, vec![0u8; 4096]).unwrap();
        let field = |key| *fields().find(|f| f.key == key).unwrap();
        let rom_s = rom.display().to_string();
        assert_eq!(
            check(&field("chargen"), &rom_s),
            Check::Ok("4 KB, unknown ROM (modified or damaged)".into())
        );
        assert!(matches!(check(&field("kernal"), &rom_s), Check::Bad(_)));
        assert!(
            matches!(check(&field("jar"), &rom_s), Check::Bad(_)),
            "not a .jar"
        );
        assert!(matches!(check(&field("kernal"), ""), Check::Bad(_)));
        assert!(matches!(check(&field("dormann"), ""), Check::Empty(_)));
        let dir = tmp.0.display().to_string();
        assert!(matches!(
            check(&field("vice_references"), &dir),
            Check::Ok(_)
        ));
        assert!(matches!(
            check(&field("vice_references"), &rom_s),
            Check::Bad(_)
        ));
    }

    #[test]
    fn load_roms_reports_errors() {
        let tmp = TempDir::new();
        let kernal = tmp.0.join("kernal.bin");
        let basic = tmp.0.join("basic.bin");
        std::fs::write(&kernal, vec![0u8; 8192]).unwrap();
        std::fs::write(&basic, vec![0u8; 100]).unwrap();
        let path = tmp.0.join("c64.toml");
        std::fs::write(
            &path,
            format!(
                "[roms]\nkernal = {:?}\nbasic = {:?}\n",
                kernal.display().to_string(),
                basic.display().to_string()
            ),
        )
        .unwrap();
        let config = Config::load(&path).unwrap();
        let (roms, errors) = config.load_roms();
        assert!(roms.presence().kernal);
        assert!(!roms.presence().basic);
        assert_eq!(errors.len(), 2, "{errors:?}");
    }
}
