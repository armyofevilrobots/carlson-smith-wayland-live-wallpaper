// Screen-mapping shader for the live wallpaper.
//
// The CPU renders the tile pattern into a torus source texture; this shader
// computes the source coordinate for each output pixel according to the
// selected mapping, wraps it over the torus period, and samples the source
// texture (with its mip chain selected automatically from the coordinate
// derivatives).

struct Params {
    screen_size: vec2<f32>,
    period: vec2<f32>,
    view: vec2<f32>,
    base: f32,
    radius: f32,
    k: f32,
    gravity_rt: f32,
    gravity_swirl: f32,
    gravity_step: f32,
    sinusoidal_amplitude: f32,
    sinusoidal_scale: f32,
    sinusoidal_angle: f32,
    mapping: u32,
    perlin_octaves: u32,
    perlin_amplitude: f32,
    perlin_scale: f32,
    sinusoidal_phase: f32,
};

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var source_tex: texture_2d<f32>;
@group(0) @binding(2) var source_sampler: sampler;
@group(0) @binding(3) var<storage, read> gravity_rho: array<f32>;
@group(0) @binding(4) var<storage, read> perlin_perm: array<u32>;

const MAX_R: f32 = 0.999;

fn perlin_fade(t: f32) -> f32 {
    return t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
}

fn perlin_grad(hash: u32, x: f32, y: f32) -> f32 {
    switch hash & 7u {
        case 0u: { return x; }
        case 1u: { return -x; }
        case 2u: { return y; }
        case 3u: { return -y; }
        case 4u: { return 0.70710678 * (x + y); }
        case 5u: { return 0.70710678 * (-x + y); }
        case 6u: { return 0.70710678 * (x - y); }
        default: { return 0.70710678 * (-x - y); }
    }
}

// Permutation lookup: `offset` is 0 for the x-displacement table and 512 for
// the y-displacement table (each 512 entries, values 0..=255).
fn perlin_hash(x: i32, y: i32, offset: u32) -> u32 {
    let xi = u32(x & 255);
    let yi = u32(y & 255);
    let px = perlin_perm[offset + xi];
    return perlin_perm[offset + px + yi];
}

fn perlin2(x: f32, y: f32, offset: u32) -> f32 {
    let x0 = floor(x);
    let y0 = floor(y);
    let xf = x - x0;
    let yf = y - y0;
    let xi = i32(x0);
    let yi = i32(y0);
    let u = perlin_fade(xf);
    let v = perlin_fade(yf);
    let n00 = perlin_grad(perlin_hash(xi, yi, offset), xf, yf);
    let n10 = perlin_grad(perlin_hash(xi + 1, yi, offset), xf - 1.0, yf);
    let n01 = perlin_grad(perlin_hash(xi, yi + 1, offset), xf, yf - 1.0);
    let n11 = perlin_grad(perlin_hash(xi + 1, yi + 1, offset), xf - 1.0, yf - 1.0);
    let a = mix(n00, n10, u);
    let b = mix(n01, n11, u);
    return mix(a, b, v);
}

fn perlin_fbm(pos: vec2<f32>, offset: u32, octaves: u32) -> f32 {
    var sum = 0.0;
    var norm = 0.0;
    var freq = 1.0;
    var amp = 1.0;
    let n = clamp(octaves, 1u, 8u);
    for (var i = 0u; i < n; i = i + 1u) {
        sum = sum + amp * perlin2(pos.x * freq, pos.y * freq, offset);
        norm = norm + amp;
        amp = amp * 0.5;
        freq = freq * 2.0;
    }
    return sum / norm;
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    // Fullscreen triangle covering clip space.
    let x = f32((index << 1u) & 2u);
    let y = f32(index & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    // Fragment centres are at half-integers; the CPU mappings work in
    // integer output-pixel coordinates.
    let p = pos.xy - vec2<f32>(0.5, 0.5);
    let center = params.screen_size * 0.5;
    let delta = p - center;
    let center_src = params.period * 0.5;
    var src: vec2<f32>;

    switch params.mapping {
        // Hyperbolic: conformal strip model of H^2 (matches hyperbolic_source).
        case 1u: {
            var w = delta / params.radius;
            let rr = length(w);
            if (rr > MAX_R) {
                w = w * (MAX_R / rr);
            }
            let den = (1.0 - w.x) * (1.0 - w.x) + w.y * w.y;
            let qx = ((1.0 + w.x) * (1.0 - w.x) - w.y * w.y) / den;
            let qy = 2.0 * w.y / den;
            let a = log(length(vec2<f32>(qx, qy)));
            let b = atan2(qy, qx);
            src = center_src + vec2<f32>(a * params.k, b * params.k);
        }
        // Gravity well: arc-length table + swirl (matches gravity_source).
        case 2u: {
            let r = min(length(delta), params.radius);
            let fx = clamp(r / params.gravity_step, 0.0, 4096.0);
            let i = min(u32(floor(fx)), 4095u);
            let frac = fx - f32(i);
            let rho = gravity_rho[i] + (gravity_rho[i + 1u] - gravity_rho[i]) * frac;
            let rt2 = params.gravity_rt * params.gravity_rt;
            let dd = r * r + rt2;
            let omega = params.gravity_swirl * rt2 / dd;
            let theta = atan2(delta.y, delta.x) + omega;
            src = center_src + rho * vec2<f32>(cos(theta), sin(theta));
        }
        // Sinusoidal: radial ripple.
        case 3u: {
            let r = length(delta);
            let f = 1.0 + params.sinusoidal_amplitude * sin((r / params.base) * params.sinusoidal_scale - params.sinusoidal_phase);
            src = center_src + delta * f;
        }
        // Sinusoidal-angle: 1-D ripple along `sinusoidal_angle`.
        case 4u: {
            let u = delta.x * cos(params.sinusoidal_angle) + delta.y * sin(params.sinusoidal_angle);
            let d = abs(u);
            let f = 1.0 + params.sinusoidal_amplitude * sin((d / params.base) * params.sinusoidal_scale - params.sinusoidal_phase);
            src = center_src + delta * f;
        }
        // Perlin displacement: independent x and y Perlin noise fields.
        case 5u: {
            let sample = (delta / params.base) * params.perlin_scale;
            let nx = perlin_fbm(sample, 0u, params.perlin_octaves);
            let ny = perlin_fbm(sample, 512u, params.perlin_octaves);
            let displacement = vec2<f32>(nx, ny) * params.perlin_amplitude * params.base;
            src = center_src + delta + displacement;
        }
        // Linear.
        default: {
            src = p + params.view;
        }
    }

    // Level 0 of the source texture is 2x the output resolution, so the centre
    // of the 2x2 block for output-pixel coordinate `src` is at
    // `(src * 2 + 1) / (period * 2) = (src + 0.5) / period`.
    let uv = (src + vec2<f32>(0.5, 0.5)) / params.period;
    return textureSample(source_tex, source_sampler, uv);
}
