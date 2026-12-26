//! Look of a cathode-ray tube for the emulated screens (decision 0051): scanlines, thickness
//! of the beam and curvature, computed by the graphics card (`crt.wgsl`). Only what is
//! displayed changes: the picture given here stays the machine's, pixel for pixel.

use std::num::NonZeroU64;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::{egui_wgpu, wgpu};
use egui::{ColorImage, Pos2, Rect, Vec2};

/// Curvature at 100 %: how far a corner goes past the edge of the picture, as a part of half
/// its size.
const MAX_CURVE: f32 = 0.12;
/// Half thickness (standard deviation of its light) of the thinnest and thickest beam, in
/// raster lines.
const BEAM: std::ops::RangeInclusive<f32> = 0.16..=0.40;

/// How far the colors bleed at 100 %, in pixels of the machine.
const MAX_BLEED: f32 = 5.0;

/// The pipeline of the effect was created: always, unless the interface is not drawn with wgpu.
static READY: AtomicBool = AtomicBool::new(false);

/// Settings of the effect (section `[crt]` of `c64.toml`), in percent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Crt {
    pub enabled: bool,
    /// How dark the gaps between the raster lines are.
    pub scanlines: u8,
    /// Thickness of the line drawn by the beam.
    pub beam_width: u8,
    pub curvature: u8,
    /// How far the colors spread over the pixels beside them, as with a composite signal.
    pub color_bleed: u8,
}

impl Default for Crt {
    fn default() -> Self {
        Self {
            enabled: false,
            scanlines: 75,
            beam_width: 30,
            curvature: 30,
            color_bleed: 30,
        }
    }
}

impl Crt {
    /// The effect is asked for and can be drawn.
    fn active(&self) -> bool {
        self.enabled && READY.load(Ordering::Relaxed)
    }

    fn curve(&self) -> f32 {
        if self.active() {
            MAX_CURVE * f32::from(self.curvature.min(100)) / 100.0
        } else {
            0.0
        }
    }

    fn beam(&self) -> f32 {
        egui::lerp(BEAM, f32::from(self.beam_width.min(100)) / 100.0)
    }

    /// Place in the picture (0 to 1 inside it) of a point of the display, where the picture is
    /// drawn in `rect`.
    pub fn picture_pos(&self, rect: Rect, pos: Pos2) -> Vec2 {
        let centered = (pos - rect.center()) / (rect.size() / 2.0);
        (curved(centered, self.curve()) + Vec2::splat(1.0)) / 2.0
    }
}

/// Point of the picture seen at `c`, both from -1 to 1 from the center. The same formula as
/// `curved` in `crt.wgsl`.
fn curved(c: Vec2, curve: f32) -> Vec2 {
    c * (Vec2::splat(1.0) + curve * egui::vec2(c.y * c.y, c.x * c.x))
}

/// Picture of an emulated screen, drawn with or without the effect.
pub struct Picture {
    name: &'static str,
    /// Its place among the resources of the graphics card: one per screen.
    slot: usize,
    image: Option<Arc<ColorImage>>,
    /// Changes with the image.
    version: u64,
    /// Texture of the plain picture, and the version it holds.
    texture: Option<(egui::TextureHandle, u64)>,
}

impl Picture {
    pub fn new(name: &'static str, slot: usize) -> Self {
        Self {
            name,
            slot,
            image: None,
            version: 0,
            texture: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.image.is_none()
    }

    pub fn set(&mut self, image: ColorImage) {
        self.image = Some(Arc::new(image));
        self.version += 1;
    }

    /// Draws the picture in `rect`.
    pub fn paint(&mut self, painter: &egui::Painter, rect: Rect, crt: &Crt) {
        let Some(image) = &self.image else {
            return;
        };
        if crt.active() {
            painter.add(egui_wgpu::Callback::new_paint_callback(
                rect,
                Tube {
                    slot: self.slot,
                    image: image.clone(),
                    version: self.version,
                    rect,
                    crt: *crt,
                },
            ));
            return;
        }
        let options = egui::TextureOptions::NEAREST;
        let (texture, version) = self.texture.get_or_insert_with(|| {
            let texture = painter
                .ctx()
                .load_texture(self.name, image.clone(), options);
            (texture, self.version)
        });
        if *version != self.version {
            texture.set(image.clone(), options);
            *version = self.version;
        }
        let whole = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        painter.image(texture.id(), rect, whole, egui::Color32::WHITE);
    }
}

/// Resources on the graphics card, kept by the renderer of egui.
struct Gpu {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    /// The target stores colors as they are, without the sRGB conversion by the card.
    gamma_target: bool,
    screens: Vec<Option<Screen>>,
}

struct Screen {
    texture: wgpu::Texture,
    uniforms: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    version: u64,
}

/// Size of `Uniforms` in `crt.wgsl`.
const UNIFORMS: usize = 12 * 4;

/// Creates the pipeline of the effect, once at the start.
pub fn init(state: Option<&egui_wgpu::RenderState>) {
    let Some(state) = state else {
        return;
    };
    let gpu = Gpu::new(&state.device, state.target_format);
    state.renderer.write().callback_resources.insert(gpu);
    READY.store(true, Ordering::Relaxed);
}

impl Gpu {
    fn new(device: &wgpu::Device, target: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("crt"),
            source: wgpu::ShaderSource::Wgsl(include_str!("crt.wgsl").into()),
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("crt"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(UNIFORMS as u64),
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    2,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("crt"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("crt"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: Default::default(),
            // As eframe draws the interface: no depth, no multisampling (main.rs keeps its defaults).
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            pipeline,
            layout,
            gamma_target: !target.is_srgb(),
            screens: Vec::new(),
        }
    }
}

/// A picture to draw with the effect in this frame of the interface.
struct Tube {
    slot: usize,
    image: Arc<ColorImage>,
    version: u64,
    rect: Rect,
    crt: Crt,
}

impl Tube {
    fn uniforms(&self, pixels_per_point: f32, gamma_target: bool) -> Vec<u8> {
        let min = self.rect.min * pixels_per_point;
        let size = self.rect.size() * pixels_per_point;
        let [width, height] = self.image.resolution();
        [
            min.x,
            min.y,
            size.x,
            size.y,
            width as f32,
            height as f32,
            f32::from(self.crt.scanlines.min(100)) / 100.0,
            self.crt.beam(),
            self.crt.curve(),
            if gamma_target { 1.0 } else { 0.0 },
            MAX_BLEED * f32::from(self.crt.color_bleed.min(100)) / 100.0,
            0.0,
        ]
        .into_iter()
        .flat_map(f32::to_ne_bytes)
        .collect()
    }
}

impl egui_wgpu::CallbackTrait for Tube {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(gpu) = resources.get_mut::<Gpu>() else {
            return Vec::new();
        };
        let [width, height] = self.image.resolution().map(|n| n as u32);
        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        if gpu.screens.len() <= self.slot {
            gpu.screens.resize_with(self.slot + 1, || None);
        }
        let kept = &mut gpu.screens[self.slot];
        // Another machine or video standard: a picture of another size.
        if kept.as_ref().is_some_and(|s| s.texture.size() != extent) {
            *kept = None;
        }
        let kept = kept.get_or_insert_with(|| Screen::new(device, &gpu.layout, extent));
        if kept.version != self.version {
            kept.version = self.version;
            queue.write_texture(
                kept.texture.as_image_copy(),
                self.image.as_raw(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * width),
                    rows_per_image: None,
                },
                extent,
            );
        }
        let uniforms = self.uniforms(screen.pixels_per_point, gpu.gamma_target);
        queue.write_buffer(&kept.uniforms, 0, &uniforms);
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        if let Some(gpu) = resources.get::<Gpu>()
            && let Some(Some(screen)) = gpu.screens.get(self.slot)
        {
            pass.set_pipeline(&gpu.pipeline);
            pass.set_bind_group(0, &screen.bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

impl Screen {
    fn new(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, size: wgpu::Extent3d) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("crt"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            // Read as linear light, in which lines are mixed.
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("crt"),
            size: UNIFORMS as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // Clamped to the edges of the picture, as is the default.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("crt"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("crt"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &texture.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        Self {
            texture,
            uniforms,
            bind_group,
            // Versions start at 1: the first picture is always sent.
            version: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    #[test]
    fn the_shader_is_valid() {
        use wgpu::naga;
        let module = naga::front::wgsl::parse_str(include_str!("crt.wgsl")).unwrap();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap();
        let (_, uniforms) = module
            .types
            .iter()
            .find(|(_, t)| t.name.as_deref() == Some("Uniforms"))
            .unwrap();
        let naga::TypeInner::Struct { span, .. } = uniforms.inner else {
            panic!("Uniforms is not a structure");
        };
        assert_eq!(span as usize, UNIFORMS);
    }

    #[test]
    fn the_curvature_keeps_the_center_and_the_middle_of_the_edges() {
        for curve in [0.0, 0.05, MAX_CURVE] {
            for c in [
                vec2(0.0, 0.0),
                vec2(1.0, 0.0),
                vec2(0.0, -1.0),
                vec2(0.5, 0.0),
            ] {
                assert_eq!(curved(c, curve), c);
            }
        }
        // A corner of the display is outside the picture: nothing is drawn there.
        let corner = curved(vec2(1.0, 1.0), MAX_CURVE);
        assert!(corner.x > 1.0 && corner.y > 1.0);
        // Along a row, the picture never folds back.
        let mut last = -2.0;
        for x in -10..=10 {
            let at = curved(vec2(x as f32 / 10.0, 0.9), MAX_CURVE).x;
            assert!(at > last);
            last = at;
        }
    }

    #[test]
    fn without_the_effect_the_pointer_is_where_the_pixel_is() {
        let rect = Rect::from_min_size(pos2(100.0, 50.0), vec2(768.0, 544.0));
        let off = Crt {
            curvature: 100,
            ..Crt::default()
        };
        assert_eq!(off.picture_pos(rect, rect.min), vec2(0.0, 0.0));
        assert_eq!(off.picture_pos(rect, rect.max), vec2(1.0, 1.0));
        assert_eq!(off.picture_pos(rect, pos2(292.0, 186.0)), vec2(0.25, 0.25));
    }

    /// Draws `image` over a whole display of `size` pixels, `times` times, on the graphics card
    /// of the computer. `None` without one.
    fn draw(image: ColorImage, size: [u32; 2], crt: Crt, times: u32) -> Option<Vec<[u8; 4]>> {
        use egui_wgpu::CallbackTrait as _;
        let instance = wgpu::Instance::default();
        let adapter = match pollster::block_on(instance.request_adapter(&Default::default())) {
            Ok(adapter) => adapter,
            Err(e) => {
                println!("SKIPPED: no graphics card ({e})");
                return None;
            }
        };
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut resources = egui_wgpu::CallbackResources::default();
        resources.insert(Gpu::new(&device, format));
        let extent = wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        };
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(size[0] as f32, size[1] as f32));
        let image = Arc::new(image);
        let finish = || device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let start = std::time::Instant::now();
        for version in 1..=u64::from(times) {
            let tube = Tube {
                slot: 0,
                image: image.clone(),
                version,
                rect,
                crt,
            };
            let screen = egui_wgpu::ScreenDescriptor {
                size_in_pixels: size,
                pixels_per_point: 1.0,
            };
            let mut encoder = device.create_command_encoder(&Default::default());
            tube.prepare(&device, &queue, &screen, &mut encoder, &mut resources);
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: Default::default(),
                    })],
                    ..Default::default()
                })
                .forget_lifetime();
            let info = egui::PaintCallbackInfo {
                viewport: rect,
                clip_rect: rect,
                pixels_per_point: 1.0,
                screen_size_px: size,
            };
            tube.paint(info, &mut pass, &resources);
            drop(pass);
            queue.submit([encoder.finish()]);
            finish();
        }
        println!(
            "{}: {:.2} ms a frame in {} x {}",
            adapter.get_info().name,
            start.elapsed().as_secs_f64() * 1000.0 / f64::from(times),
            size[0],
            size[1]
        );
        // Rows of a multiple of 256 bytes, as a copy requires.
        assert_eq!(size[0] % 64, 0);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(size[0] * size[1] * 4),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(size[0] * 4),
                    rows_per_image: None,
                },
            },
            extent,
        );
        queue.submit([encoder.finish()]);
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, |r| r.unwrap());
        finish();
        let bytes = buffer.slice(..).get_mapped_range().unwrap();
        Some(bytes.as_chunks::<4>().0.to_vec())
    }

    /// Two pixels, red then blue, on four lines.
    fn sample() -> ColorImage {
        let line = [egui::Color32::RED, egui::Color32::BLUE];
        ColorImage::new([2, 4], line.repeat(4))
    }

    #[test]
    fn a_flat_screen_without_scanlines_shows_the_plain_colors() {
        let crt = Crt {
            enabled: true,
            scanlines: 0,
            beam_width: 50,
            curvature: 0,
            color_bleed: 0,
        };
        let Some(pixels) = draw(sample(), [64, 64], crt, 1) else {
            return;
        };
        for y in [0, 20, 63] {
            assert_eq!(pixels[y * 64], [255, 0, 0, 255]);
            assert_eq!(pixels[y * 64 + 63], [0, 0, 255, 255]);
        }
    }

    #[test]
    fn the_lines_have_dark_gaps_and_the_corners_are_empty() {
        READY.store(true, Ordering::Relaxed);
        let crt = Crt {
            enabled: true,
            scanlines: 100,
            beam_width: 0,
            curvature: 100,
            color_bleed: 0,
        };
        let Some(pixels) = draw(sample(), [64, 64], crt, 1) else {
            return;
        };
        let red = |y: usize| pixels[y * 64 + 16][0];
        // 16 rows of the display for each line: its middle, then the gap after it.
        assert!(red(24) > 200 && red(32) < 100, "{} {}", red(24), red(32));
        assert_eq!(pixels[0], [0; 4], "outside the tube");
    }

    #[test]
    fn colors_bleed_but_the_brightness_stays_sharp() {
        let crt = Crt {
            enabled: true,
            scanlines: 0,
            beam_width: 50,
            curvature: 0,
            color_bleed: 100,
        };
        // Half a line of a color, half a line of black; 4 pixels of the display for each.
        let edge = |color| {
            let line = [[color; 8], [egui::Color32::BLACK; 8]].concat();
            draw(ColorImage::new([16, 1], line), [64, 64], crt, 1)
        };
        let (Some(red), Some(white)) = (edge(egui::Color32::RED), edge(egui::Color32::WHITE))
        else {
            return;
        };
        let after = 32 * 64 + 32 + 6;
        assert!(red[after][0] > 40, "{:?}", red[after]);
        assert_eq!(red[32 * 64 + 63], [0, 0, 0, 255], "far from the edge");
        assert_eq!(white[after], [0, 0, 0, 255], "white has no color to spread");
        assert_eq!(white[after - 12], [255; 4]);
    }

    /// `cargo test -p c64-ide -- --ignored --nocapture crt_speed`: time of a frame.
    #[test]
    #[ignore = "measure"]
    fn crt_speed() {
        READY.store(true, Ordering::Relaxed);
        let crt = Crt {
            enabled: true,
            ..Crt::default()
        };
        for size in [[1920, 1080], [3840, 2160]] {
            let image = ColorImage::new([384, 272], vec![egui::Color32::GRAY; 384 * 272]);
            draw(image, size, crt, 200);
        }
    }
}
