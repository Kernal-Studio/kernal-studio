//! Documented zones in the memory view: colors, names in the left margin
//! and tooltips. Everything shown comes from the installed documentation
//! packs ([`MemoryIndex`]); the IDE only knows a color for each kind of zone.

use c64_docs::memory::{Bank, Location, MemoryIndex, Region};
use c64_docs::model::{Block, plain};
use c64_i18n::tr;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Color32, FontId, Galley, Pos2, Rect, Response, RichText, Shape, Ui, pos2, vec2};

/// Width of the margin with the names of the zones.
pub const GUTTER: f32 = 170.0;
const BYTES_PER_ROW: usize = 16;
/// Characters before the first byte of a row (`D020  `).
const ADDRESS_CHARS: usize = 6;

/// Color of a kind of zone (see `Region::kind`).
fn kind_color(kind: &str) -> Color32 {
    let [r, g, b] = match kind {
        "zero-page" => [0xd9, 0xa4, 0x41],
        "stack" => [0x9d, 0xb5, 0x3c],
        "system" => [0x3f, 0xa8, 0xa0],
        "basic-program" => [0x3f, 0xa3, 0x5f],
        "basic" => [0x4a, 0x7f, 0xd0],
        "kernal" => [0x8a, 0x68, 0xd0],
        "io" => [0xd2, 0x7a, 0x38],
        "video" => [0x3f, 0xa7, 0xd6],
        "color" => [0xd6, 0x5c, 0xb0],
        "cartridge" => [0xa6, 0x7c, 0x52],
        "free" => [0x8a, 0x8f, 0x98],
        // Kind unknown to this version of the IDE.
        _ => [0x7c, 0x8c, 0xa8],
    };
    Color32::from_rgb(r, g, b)
}

/// Colors of the zones of a map, for a dark or light theme.
pub struct ZoneColors {
    /// One color per region of the map.
    regions: Vec<Color32>,
    /// What the names are mixed with to stay readable.
    contrast: Color32,
}

impl ZoneColors {
    pub fn new(docs: &MemoryIndex, dark: bool) -> Self {
        let regions = docs.regions();
        let colors = regions
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let color = kind_color(&r.kind);
                // Neighbors of the same kind (VIC-II, SID, CIA…) get
                // different shades.
                let rank = regions[..i].iter().filter(|o| o.kind == r.kind).count();
                match rank % 3 {
                    0 => color,
                    1 => color.lerp_to_gamma(Color32::WHITE, 0.3),
                    _ => color.lerp_to_gamma(Color32::BLACK, 0.3),
                }
            })
            .collect();
        Self {
            regions: colors,
            contrast: if dark { Color32::WHITE } else { Color32::BLACK },
        }
    }

    fn name(&self, region: usize) -> Color32 {
        self.regions[region].lerp_to_gamma(self.contrast, 0.35)
    }
}

/// What the documentation says about a row of the memory view.
pub struct RowZones<'a> {
    docs: &'a MemoryIndex,
    base: u16,
    banks: [Bank; BYTES_PER_ROW],
    regions: [Option<usize>; BYTES_PER_ROW],
    /// Zone named in the margin.
    title: Option<usize>,
    show_title: bool,
}

/// Zone a row is named after: the last one that starts in the row,
/// otherwise the one of its first byte.
fn title_of(
    docs: &MemoryIndex,
    base: u16,
    regions: &[Option<usize>; BYTES_PER_ROW],
) -> Option<usize> {
    (0..BYTES_PER_ROW)
        .rev()
        .find_map(|i| regions[i].filter(|r| docs.regions()[*r].start == base + i as u16))
        .or(regions[0])
}

impl<'a> RowZones<'a> {
    /// Row starting at `base`. Its zone is named if it is not the one of the
    /// previous row, or if `first` (first visible row).
    pub fn new(docs: &'a MemoryIndex, base: u16, bank: impl Fn(u16) -> Bank, first: bool) -> Self {
        let regions_at = |base: u16| {
            std::array::from_fn(|i| {
                let addr = base + i as u16;
                docs.region_at(addr, bank(addr))
            })
        };
        let regions = regions_at(base);
        let title = title_of(docs, base, &regions);
        let show_title = first
            || base
                .checked_sub(BYTES_PER_ROW as u16)
                .is_none_or(|prev| title_of(docs, prev, &regions_at(prev)) != title);
        Self {
            docs,
            base,
            banks: std::array::from_fn(|i| bank(base + i as u16)),
            regions,
            title,
            show_title,
        }
    }

    fn location(&self, i: usize) -> Option<&'a Location> {
        self.docs.at(self.base + i as u16, self.banks[i]).location
    }

    /// Colored background of each byte, stronger for the known addresses.
    pub fn backgrounds(&self, cells: &[Rect], colors: &ZoneColors) -> Vec<Shape> {
        let mut shapes = Vec::new();
        for (i, rect) in cells.iter().enumerate() {
            let known = self.location(i).is_some();
            let color = match self.regions[i] {
                Some(r) => colors.regions[r],
                None if known => kind_color(""),
                None => continue,
            };
            let strength = if known { 0.42 } else { 0.2 };
            shapes.push(Shape::rect_filled(
                *rect,
                0.0,
                color.gamma_multiply(strength),
            ));
        }
        shapes
    }

    /// Margin: a colored bar, and the name of the zone where it changes.
    pub fn paint_name(&self, ui: &Ui, row: Rect, colors: &ZoneColors) {
        let Some(region) = self.title else {
            return;
        };
        let gap = ui.spacing().item_spacing.y / 2.0;
        let right = row.min.x + GUTTER - 8.0;
        ui.painter().rect_filled(
            Rect::from_min_max(
                pos2(right - 4.0, row.min.y - gap),
                pos2(right, row.max.y + gap),
            ),
            0.0,
            colors.regions[region],
        );
        if !self.show_title {
            return;
        }
        let mut job = LayoutJob::single_section(
            self.docs.regions()[region].name.clone(),
            TextFormat::simple(FontId::proportional(11.5), colors.name(region)),
        );
        job.wrap = TextWrapping::truncate_at_width(GUTTER - 20.0);
        let galley = ui.painter().layout_job(job);
        let pos = pos2(
            right - 8.0 - galley.size().x,
            row.center().y - galley.size().y / 2.0,
        );
        ui.painter().galley(pos, galley, colors.name(region));
    }

    /// Tooltip of the known address under the pointer, or of the zones of
    /// the row in the margin.
    pub fn tooltip(
        &self,
        response: Response,
        cells: &[Rect],
        colors: &ZoneColors,
        read: impl Fn(u16) -> u8,
    ) {
        let Some(pointer) = response.hover_pos() else {
            return;
        };
        if pointer.x < response.rect.min.x + GUTTER {
            let mut regions: Vec<usize> = self.regions.iter().flatten().copied().collect();
            regions.dedup();
            if !regions.is_empty() {
                response.on_hover_ui_at_pointer(|ui| {
                    ui.set_max_width(380.0);
                    for r in regions {
                        zone_header(ui, &self.docs.regions()[r], colors.regions[r]);
                        if let Some(summary) = &self.docs.regions()[r].summary {
                            ui.label(summary);
                        }
                    }
                });
            }
            return;
        }
        let Some(i) = cell_at(cells, pointer) else {
            return;
        };
        let Some(location) = self.location(i) else {
            return;
        };
        let addr = self.base + i as u16;
        response.on_hover_ui_at_pointer(|ui| {
            ui.set_max_width(420.0);
            location_tooltip(ui, location, addr, read(addr));
            if let Some(r) = self.regions[i] {
                ui.separator();
                zone_header(ui, &self.docs.regions()[r], colors.regions[r]);
            }
        });
    }
}

/// Byte of the row under the pointer.
pub fn cell_at(cells: &[Rect], pointer: Pos2) -> Option<usize> {
    cells
        .iter()
        .position(|r| (r.min.x..r.max.x).contains(&pointer.x))
}

/// Areas of the bytes of a row, touching each other, from its laid out text.
/// `spacing`: space between two rows.
pub fn cell_rects(galley: &Galley, row: Rect, spacing: f32) -> Vec<Rect> {
    let Some(text) = galley.rows.first() else {
        return Vec::new();
    };
    // Two digits and a space per byte, one more space in the middle.
    let x = |char: usize| {
        text.glyphs
            .get(char)
            .map(|g| row.min.x + text.pos.x + g.pos.x)
    };
    let first = |i: usize| ADDRESS_CHARS + i * 3 + usize::from(i >= BYTES_PER_ROW / 2);
    let bytes: Vec<(f32, f32)> = (0..BYTES_PER_ROW)
        .map_while(|i| Some((x(first(i))?, x(first(i) + 2)?)))
        .collect();
    let margin = 3.0;
    (0..bytes.len())
        .map(|i| {
            let left = match i.checked_sub(1) {
                Some(p) => (bytes[p].1 + bytes[i].0) / 2.0,
                None => bytes[i].0 - margin,
            };
            let right = match bytes.get(i + 1) {
                Some(next) => (bytes[i].1 + next.0) / 2.0,
                None => bytes[i].1 + margin,
            };
            Rect::from_min_max(
                pos2(left, row.min.y - spacing / 2.0),
                pos2(right, row.max.y + spacing / 2.0),
            )
        })
        .collect()
}

fn address_range(start: u16, end: u16) -> String {
    if start == end {
        format!("${start:04X}")
    } else {
        format!("${start:04X}-${end:04X}")
    }
}

/// Colored square, name and addresses of a zone.
fn zone_header(ui: &mut Ui, region: &Region, color: Color32) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 2.0, color);
        ui.strong(&region.name);
        ui.label(
            RichText::new(address_range(region.start, region.end))
                .monospace()
                .weak(),
        );
    });
}

/// Mask and shift of a bit field written `7` or `0-3`.
fn bit_field(bits: &str) -> Option<(u8, u8)> {
    let (a, b) = bits.split_once('-').unwrap_or((bits, bits));
    let (a, b): (u8, u8) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    let (low, high) = (a.min(b), a.max(b));
    (high < 8).then(|| ((0xff >> (7 - (high - low))), low))
}

fn field_value(bits: &str, byte: u8) -> Option<u8> {
    bit_field(bits).map(|(mask, shift)| (byte >> shift) & mask)
}

/// Markdown text without its marks.
fn plain_markdown(text: &str) -> String {
    let Ok(sections) = c64_docs::authored::sections_of(&format!("# -\n\n{text}"), "") else {
        return text.into();
    };
    let paragraphs: Vec<String> = sections
        .iter()
        .flat_map(|s| &s.blocks)
        .filter_map(|b| match b {
            Block::Paragraph(content) => Some(plain(content)),
            _ => None,
        })
        .collect();
    if paragraphs.is_empty() {
        text.into()
    } else {
        paragraphs.join("\n")
    }
}

fn location_tooltip(ui: &mut Ui, l: &Location, addr: u16, byte: u8) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(address_range(l.addr, l.end())).monospace());
        ui.label(RichText::new(&l.name).monospace().strong());
        match l.access.as_deref() {
            Some("r") => {
                ui.weak(tr!("read only"));
            }
            Some("w") => {
                ui.weak(tr!("write only"));
            }
            _ => {}
        }
        if l.size > 1 {
            ui.weak(tr!(
                "byte {n} of {size}",
                n = addr - l.addr + 1,
                size = l.size
            ));
        }
    });
    ui.label(&l.summary);
    // What is read from a write-only register is not what it contains; bits
    // and values of a location of several bytes do not describe one byte.
    let readable = l.access.as_deref() != Some("w");
    let field = |bits: &str| {
        (readable && l.size == 1)
            .then(|| field_value(bits, byte))
            .flatten()
    };
    if readable {
        ui.label(tr!(
            "Value: {hex} ({dec})",
            hex = format!("${byte:02X}"),
            dec = byte
        ));
    }
    if let Some(text) = &l.description {
        ui.label(plain_markdown(text));
    }
    if !l.bits.is_empty() {
        egui::Grid::new("zone-bits").num_columns(3).show(ui, |ui| {
            for b in &l.bits {
                let bits = &b.bits;
                ui.weak(if bits.contains('-') {
                    tr!("bits {bits}", bits = bits)
                } else {
                    tr!("bit {bits}", bits = bits)
                });
                ui.monospace(field(bits).map(|v| format!("= {v}")).unwrap_or_default());
                ui.label(match &b.name {
                    Some(name) => format!("{name} · {}", b.summary),
                    None => b.summary.clone(),
                });
                ui.end_row();
            }
        });
    }
    if !l.values.is_empty() {
        // With a single field, the values are its own (colors: 4 bits).
        let current = match l.bits.as_slice() {
            [only] => field(&only.bits),
            _ => (readable && l.size == 1).then_some(byte),
        };
        egui::Grid::new("zone-values")
            .num_columns(2)
            .show(ui, |ui| {
                for v in &l.values {
                    let on = current.is_some_and(|c| u16::from(c) == v.value);
                    let text = |s: String| {
                        let t = RichText::new(s);
                        if on { t.strong() } else { t.weak() }
                    };
                    ui.label(text(v.value.to_string()).monospace());
                    ui.label(text(v.summary.clone()));
                    ui.end_row();
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use c64_docs::memory::MemoryMap;

    fn region(start: u16, end: u16, kind: &str) -> Region {
        Region {
            start,
            end,
            name: format!("{start:04x}"),
            kind: kind.into(),
            bank: Bank::Ram,
            summary: None,
            link: None,
        }
    }

    fn docs() -> MemoryIndex {
        MemoryIndex::new(MemoryMap {
            regions: vec![
                region(0x0000, 0x00ff, "zero-page"),
                region(0x00fb, 0x00fe, "free"),
                region(0x0200, 0x03ff, "system"),
                region(0x02a7, 0x02ff, "free"),
                region(0x0334, 0x033b, "free"),
            ],
            locations: Vec::new(),
        })
    }

    /// Name shown in the margin of the row at `base`.
    fn name(docs: &MemoryIndex, base: u16, first: bool) -> Option<String> {
        let row = RowZones::new(docs, base, |_| Bank::Ram, first);
        let title = row.title.filter(|_| row.show_title)?;
        Some(docs.regions()[title].name.clone())
    }

    #[test]
    fn a_zone_is_named_where_it_starts_or_resumes() {
        let d = docs();
        assert_eq!(name(&d, 0x0000, false).as_deref(), Some("0000"));
        assert_eq!(name(&d, 0x0010, false), None);
        assert_eq!(name(&d, 0x0010, true).as_deref(), Some("0000"));
        assert_eq!(name(&d, 0x00f0, false).as_deref(), Some("00fb"));
        assert_eq!(name(&d, 0x0100, false), None, "not documented");
        assert_eq!(name(&d, 0x02a0, false).as_deref(), Some("02a7"));
        assert_eq!(name(&d, 0x0300, false).as_deref(), Some("0200"));
        assert_eq!(name(&d, 0x0330, false).as_deref(), Some("0334"));
        assert_eq!(name(&d, 0x0340, false).as_deref(), Some("0200"));
        // Last row of memory: no overflow.
        assert_eq!(name(&d, 0xfff0, true), None);
    }

    #[test]
    fn neighbors_of_the_same_kind_have_different_colors() {
        let d = docs();
        let colors = ZoneColors::new(&d, true).regions;
        assert_ne!(colors[1], colors[3]);
        assert_ne!(colors[3], colors[4]);
    }

    #[test]
    fn bit_fields() {
        assert_eq!(field_value("0-3", 0xfe), Some(14));
        assert_eq!(field_value("7", 0x80), Some(1));
        assert_eq!(field_value("4-6", 0x50), Some(5));
        assert_eq!(field_value("0-7", 0xab), Some(0xab));
        assert_eq!(field_value("8", 0xff), None);
        assert_eq!(field_value("all", 0xff), None);
    }

    #[test]
    fn markdown_marks_are_removed() {
        assert_eq!(plain_markdown("Set `$01` to **0**."), "Set $01 to 0.");
    }
}
