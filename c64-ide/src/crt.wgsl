// Look of a cathode-ray tube (crt.rs, decision 0051).

struct Uniforms {
    // Where the picture is drawn, in pixels of the display: corner, size.
    origin: vec2<f32>,
    size: vec2<f32>,
    // Size of the picture of the machine, in its pixels.
    source: vec2<f32>,
    // Darkness of the gaps between the lines, from 0 to 1.
    scanlines: f32,
    // Half thickness of the beam, in raster lines.
    beam: f32,
    curve: f32,
    // 1 when the target takes sRGB values, 0 when it takes linear light.
    gamma_target: f32,
    // How far the colors bleed, in pixels of the machine; 0 without bleeding.
    bleed: f32,
    unused: f32,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var linear: sampler;

// One triangle over the whole viewport.
@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
}

// The same formula as `curved` in crt.rs, which places the pointer.
fn curved(c: vec2<f32>) -> vec2<f32> {
    return c * (vec2<f32>(1.0) + u.curve * c.yx * c.yx);
}

// Part of the next pixel seen at `f`, from 0 to 1 between the centers of two pixels: the
// beam goes from one color to the next over half a pixel, or a pixel of the display.
fn transition(f: f32, scale: f32) -> f32 {
    return clamp((f - 0.5) * clamp(scale, 1.0, 2.0) + 0.5, 0.0, 1.0);
}

// Color of the line `y` at the column `x`: the card mixes the two pixels around.
fn sharp(x: f32, y: i32) -> vec3<f32> {
    let left = floor(x - 0.5);
    let t = transition(x - 0.5 - left, u.size.x / u.source.x);
    let at = vec2<f32>(left + 0.5 + t, f32(y) + 0.5) / u.source;
    return textureSampleLevel(picture, linear, at, 0.0).rgb;
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

// The same with the colors of a composite signal: it carries much less detail for the color than
// for the brightness, which stays sharp, and the color comes a little late, to the right.
fn on_line(x: f32, y: i32) -> vec3<f32> {
    let color = sharp(x, y);
    if u.bleed <= 0.0 {
        return color;
    }
    // The signal carries values close to the square root of the light.
    var smeared = vec3<f32>(0.0);
    for (var k = 0; k < 6; k++) {
        let from_x = x + (f32(k) - 3.0) * 0.4 * u.bleed;
        let at = vec2<f32>(from_x, f32(y) + 0.5) / u.source;
        let weight = min(f32(k) + 1.0, 6.0 - f32(k)) / 12.0;
        smeared += weight * sqrt(textureSampleLevel(picture, linear, at, 0.0).rgb);
    }
    let signal = max(smeared + luma(sqrt(color)) - luma(smeared), vec3<f32>(0.0));
    return signal * signal;
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let high = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(high, c * 12.92, c < vec3<f32>(0.0031308));
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let c = (position.xy - u.origin) / u.size * 2.0 - 1.0;
    let at = curved(c) * 0.5 + 0.5;
    // Smooth edge, one pixel of the display wide.
    let inside = clamp((0.5 - abs(at - 0.5)) * u.size + 0.5, vec2<f32>(0.0), vec2<f32>(1.0));
    let coverage = inside.x * inside.y;
    let x = at.x * u.source.x;
    let y = at.y * u.source.y;

    // Two pictures from the same lines around the point. Flat: without gaps between them.
    // Lines: the light of the beam, thicker for a brighter color. What a pixel of the display
    // covers is added to its thickness: too small to be seen, the lines melt into a plain
    // picture instead of making a moire pattern.
    let above = floor(y - 0.5);
    let t = transition(y - 0.5 - above, u.size.y / u.source.y);
    let row = i32(floor(y));
    let cover = 0.45 * u.source.y / u.size.y;
    // Lines that reach the point: one on each side, two when they are thick or small.
    let reach = select(1, 2, u.beam * 1.2 + cover > 0.6);
    var flat_color = vec3<f32>(0.0);
    var lines = vec3<f32>(0.0);
    for (var i = row - reach; i <= row + reach; i++) {
        let color = on_line(x, i);
        if i == i32(above) {
            flat_color += color * (1.0 - t);
        } else if i == i32(above) + 1 {
            flat_color += color * t;
        }
        if i < 0 || i >= i32(u.source.y) {
            continue;
        }
        let light = sqrt(dot(color, vec3<f32>(0.2126, 0.7152, 0.0722)));
        let beam = u.beam * mix(0.8, 1.2, light);
        let sigma = sqrt(beam * beam + cover * cover);
        let d = (y - f32(i) - 0.5) / sigma;
        lines += color * exp(-0.5 * d * d) / (2.5066 * sigma);
    }
    // The middle of the lines gives back a part of the light the gaps lose.
    let peak = 1.0 / (2.5066 * sqrt(u.beam * u.beam + cover * cover));
    lines /= sqrt(max(peak, 1.0));

    var color = min(mix(flat_color, lines, u.scanlines), vec3<f32>(1.0));
    if u.gamma_target > 0.5 {
        color = to_srgb(color);
    }
    return vec4<f32>(color * coverage, coverage);
}
