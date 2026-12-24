//! Fonts of the code editor and of the documentation pages (decision 0043):
//! family and size chosen in the Settings, among the fonts of the system.
//!
//! egui knows two families of our own, [`editor_family`] and [`docs_family`],
//! always declared: the chosen font first, then the fonts built into egui, for
//! a font not installed or a character it lacks.

use std::sync::{Arc, Mutex, OnceLock};

use egui::{FontData, FontDefinitions, FontFamily, FontId, TextStyle};
use fontique::{Collection, FontStyle, FontWeight, FontWidth};
use skrifa::MetadataProvider;

/// Sizes accepted in the settings and reached by the zoom of the editor.
pub const MIN_SIZE: u8 = 8;
pub const MAX_SIZE: u8 = 40;
pub const DEFAULT_EDITOR_SIZE: u8 = 14;
/// Size of the body text of the interface.
pub const DEFAULT_DOCS_SIZE: u8 = 13;

/// Fonts built into egui, used by default.
pub const DEFAULT_EDITOR_FONT: &str = "Hack";
pub const DEFAULT_DOCS_FONT: &str = "Ubuntu";

/// Font of a kind of text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextFont {
    /// Family name; `None`: the font built into egui.
    pub family: Option<String>,
    pub size: u8,
}

/// Fonts chosen in the settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fonts {
    pub editor: TextFont,
    pub docs: TextFont,
}

impl Default for Fonts {
    fn default() -> Self {
        let font = |size| TextFont { family: None, size };
        Self {
            editor: font(DEFAULT_EDITOR_SIZE),
            docs: font(DEFAULT_DOCS_SIZE),
        }
    }
}

/// Text of the editor, and code in the documentation.
pub fn editor_family() -> FontFamily {
    FontFamily::Name("editor".into())
}

/// Text of the documentation pages.
pub fn docs_family() -> FontFamily {
    FontFamily::Name("docs".into())
}

/// Declares the families to egui.
pub fn install(ctx: &egui::Context, fonts: &Fonts) {
    let mut definitions = FontDefinitions::default();
    for (family, fallback, chosen) in [
        (editor_family(), FontFamily::Monospace, &fonts.editor.family),
        (docs_family(), FontFamily::Proportional, &fonts.docs.family),
    ] {
        let mut names = definitions.families[&fallback].clone();
        if let Some(name) = chosen {
            match load(name) {
                Some(data) => {
                    let key = format!("system: {name}");
                    definitions.font_data.insert(key.clone(), Arc::new(data));
                    names.insert(0, key);
                }
                None => eprintln!("font {name:?} not found: the default one is used"),
            }
        }
        definitions.families.insert(family, names);
    }
    ctx.set_fonts(definitions);
}

/// Text styles of a documentation page, `size` being that of its body.
pub fn set_docs_style(ui: &mut egui::Ui, size: u8) {
    let styles = &mut ui.style_mut().text_styles;
    let scale = f32::from(size) / styles[&TextStyle::Body].size;
    for (style, font) in styles.iter_mut() {
        let family = match style {
            TextStyle::Monospace => editor_family(),
            _ => docs_family(),
        };
        *font = FontId::new(font.size * scale, family);
    }
}

/// Fonts of the system: their names are read once.
fn system() -> Collection {
    static SYSTEM: Mutex<Option<Collection>> = Mutex::new(None);
    let mut system = SYSTEM.lock().unwrap_or_else(|e| e.into_inner());
    system.get_or_insert_with(Collection::default).clone()
}

/// Regular font of a family of the system, if it can show Latin text.
fn load(family: &str) -> Option<FontData> {
    let family = system().family_by_name(family)?;
    let font = family.match_font(
        FontWidth::NORMAL,
        FontStyle::Normal,
        FontWeight::NORMAL,
        false,
    )?;
    let (blob, _) = font.load(None)?.into_raw_parts();
    let mut data = FontData::from_blob(blob, font.index());
    advances(&data)?;
    if font.has_weight_axis() {
        // The default of a variable font may be its thinnest weight.
        data.tweak.coords.push(b"wght", 400.0);
    }
    Some(data)
}

/// Widths of a narrow and of a wide letter; `None` if the font is unreadable
/// or lacks them (symbols, emojis).
fn advances(data: &FontData) -> Option<(f32, f32)> {
    let font = skrifa::FontRef::from_index(data.bytes(), data.index).ok()?;
    let metrics = font.glyph_metrics(
        skrifa::instance::Size::unscaled(),
        skrifa::instance::LocationRef::default(),
    );
    let width = |c| metrics.advance_width(font.charmap().map(c)?);
    Some((width('i')?, width('M')?))
}

/// Font family offered in the settings.
pub struct Family {
    pub name: String,
    pub monospace: bool,
}

/// Families of the system that can show Latin text, by name. `None` while a
/// thread reads them, started by the first call.
pub fn families(ctx: &egui::Context) -> Option<&'static [Family]> {
    static FAMILIES: OnceLock<Vec<Family>> = OnceLock::new();
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            FAMILIES.get_or_init(read_families);
            ctx.request_repaint();
        });
    });
    FAMILIES.get().map(Vec::as_slice)
}

fn read_families() -> Vec<Family> {
    let mut names: Vec<String> = system().family_names().map(str::to_owned).collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
        .into_iter()
        // macOS hides its interface fonts behind a dot.
        .filter(|name| !name.starts_with('.'))
        .filter_map(|name| {
            let (narrow, wide) = advances(&load(&name)?)?;
            Some(Family {
                name,
                monospace: narrow == wide,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_sizes_are_those_of_the_interface() {
        let style = egui::Style::default();
        let body = style.text_styles[&TextStyle::Body].size;
        assert_eq!(body, f32::from(DEFAULT_DOCS_SIZE));
    }

    #[test]
    fn built_in_fonts_are_measured() {
        let fonts = FontDefinitions::default();
        let monospace = |family| {
            let name = &fonts.families[&family][0];
            let (narrow, wide) = advances(&fonts.font_data[name]).unwrap();
            narrow == wide
        };
        assert!(monospace(FontFamily::Monospace));
        assert!(!monospace(FontFamily::Proportional));
        assert!(advances(&FontData::from_static(b"not a font")).is_none());
    }

    /// Whatever the fonts of the machine: what is listed can be loaded, and
    /// an unknown font leaves the families usable.
    #[test]
    fn listed_fonts_load_and_unknown_ones_fall_back() {
        for family in read_families().iter().take(5) {
            assert!(load(&family.name).is_some(), "{}", family.name);
        }
        assert!(load("No such font 6510").is_none());

        let ctx = egui::Context::default();
        let mut fonts = Fonts::default();
        fonts.editor.family = Some("No such font 6510".into());
        install(&ctx, &fonts);
        let mut widths = Vec::new();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            set_docs_style(ui, 26);
            let body = TextStyle::Body.resolve(ui.style());
            assert_eq!(body, FontId::new(26.0, docs_family()));
            for family in [editor_family(), FontFamily::Monospace] {
                let id = FontId::new(14.0, family);
                widths.push(ui.fonts_mut(|f| f.glyph_width(&id, 'M')));
            }
        });
        output.textures_delta.clear();
        assert!(widths[0] > 0.0);
        assert_eq!(widths[0], widths[1]);
    }
}
