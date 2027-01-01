// Screen-mapping shader for the live wallpaper.
//
// The GPU renders the tile pattern into a torus source texture; this shader
// computes the source coordinate for each output pixel according to the
// ordered mapping chain, wraps it over the torus period, and samples the
// source texture (with its mip chain selected automatically from the
// coordinate derivatives).
//
// The mapping list is in visual pipeline order: specs[0] is applied to the
// tiles, specs[1] to that output, and so on. Because this is a pullback
// sampling coordinate, the chain is evaluated from the end of the list to the
// start: source = M_0(M_1(...M_n(p))).

const MAX_MAPPINGS: u32 = 8u;
const GRAVITY_SAMPLES: u32 = 4097u;
const MAX_R: f32 = 0.999;

struct MappingSpec {
    mapping: u32,
    hyperbolic_scale: f32,
    gravity_rt: f32,
    gravity_swirl: f32,
    gravity_step: f32,
    spin_rate: f32,
    zoom_amplitude: f32,
    zoom_rate: f32,
    sinusoidal_amplitude: f32,
    sinusoidal_scale: f32,
    sinusoidal_angle: f32,
    sinusoidal_cycle: f32,
    perlin_octaves: u32,
    perlin_amplitude: f32,
    perlin_scale: f32,
    perlin_rate: f32,
    _padding0: f32,
    _padding1: f32,
    _padding2: f32,
    _padding3: f32,
};

struct Params {
    screen_size: vec2<f32>,
    period: vec2<f32>,
    view: vec2<f32>,
    base: f32,
    radius: f32,
    k: f32,
    animation_time: f32,
    mapping_count: u32,
    _padding: f32,
    specs: array<MappingSpec, 8>,
};

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var source_tex: texture_2d<f32>;
@group(0) @binding(2) var source_sampler: sampler;
@group(0) @binding(3) var<storage, read> gravity_rho: array<f32>;
@group(0) @binding(4) var<storage, read> perlin_perm: array<u32>;

fn perlin_fade(t: f32) -> f32 {
    return t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
}

fn perlin_grad(hash: u32, x: f32, y: f32, z: f32) -> f32 {
    let h = hash & 15u;
    let u = select(y, x, h < 8u);
    let v = select(select(z, x, h == 12u || h == 14u), y, h < 4u);
    return select(-u, u, (h & 1u) == 0u) + select(-v, v, (h & 2u) == 0u);
}

fn perlin3(x: f32, y: f32, z: f32, offset: u32) -> f32 {
    let x0 = floor(x);
    let y0 = floor(y);
    let z0 = floor(z);
    let xf = x - x0;
    let yf = y - y0;
    let zf = z - z0;
    let xi = u32(i32(x0) & 255);
    let yi = u32(i32(y0) & 255);
    let zi = u32(i32(z0) & 255);
    let u = perlin_fade(xf);
    let v = perlin_fade(yf);
    let w = perlin_fade(zf);

    let a = perlin_perm[offset + xi] + yi;
    let aa = perlin_perm[offset + a] + zi;
    let ab = perlin_perm[offset + a + 1u] + zi;
    let b = perlin_perm[offset + xi + 1u] + yi;
    let ba = perlin_perm[offset + b] + zi;
    let bb = perlin_perm[offset + b + 1u] + zi;

    let n000 = perlin_grad(perlin_perm[offset + aa], xf, yf, zf);
    let n100 = perlin_grad(perlin_perm[offset + ba], xf - 1.0, yf, zf);
    let n010 = perlin_grad(perlin_perm[offset + ab], xf, yf - 1.0, zf);
    let n110 = perlin_grad(perlin_perm[offset + bb], xf - 1.0, yf - 1.0, zf);
    let n001 = perlin_grad(perlin_perm[offset + aa + 1u], xf, yf, zf - 1.0);
    let n101 = perlin_grad(perlin_perm[offset + ba + 1u], xf - 1.0, yf, zf - 1.0);
    let n011 = perlin_grad(perlin_perm[offset + ab + 1u], xf, yf - 1.0, zf - 1.0);
    let n111 = perlin_grad(perlin_perm[offset + bb + 1u], xf - 1.0, yf - 1.0, zf - 1.0);

    let x00 = mix(n000, n100, u);
    let x10 = mix(n010, n110, u);
    let x01 = mix(n001, n101, u);
    let x11 = mix(n011, n111, u);
    let y00 = mix(x00, x10, v);
    let y01 = mix(x01, x11, v);
    return mix(y00, y01, w);
}

fn perlin_fbm(pos: vec3<f32>, offset: u32, octaves: u32) -> f32 {
    var sum = 0.0;
    var norm = 0.0;
    var freq = 1.0;
    var amp = 1.0;
    let n = clamp(octaves, 1u, 8u);
    for (var i = 0u; i < n; i = i + 1u) {
        sum = sum + amp * perlin3(pos.x * freq, pos.y * freq, pos.z * freq, offset);
        norm = norm + amp;
        amp = amp * 0.5;
        freq = freq * 2.0;
    }
    return sum / norm;
}

// Apply one mapping to an offset from the screen centre, returning the new
// offset. Linear (0) is the identity in centered coordinates.
fn map_offset(spec: MappingSpec, q: vec2<f32>, index: u32) -> vec2<f32> {
    switch spec.mapping {
        // Hyperbolic: conformal strip model of H^2. `hyperbolic_scale` scales
        // the disk radius (the distance between the two ideal poles).
        case 1u: {
            let hr = params.radius * spec.hyperbolic_scale;
            let hk = params.k * spec.hyperbolic_scale;
            var w = q / hr;
            let rr = length(w);
            if (rr > MAX_R) {
                w = w * (MAX_R / rr);
            }
            let den = (1.0 - w.x) * (1.0 - w.x) + w.y * w.y;
            let qx = ((1.0 + w.x) * (1.0 - w.x) - w.y * w.y) / den;
            let qy = 2.0 * w.y / den;
            let a = log(length(vec2<f32>(qx, qy)));
            let b = atan2(qy, qx);
            return vec2<f32>(a * hk, b * hk);
        }
        // Gravity well: arc-length table + swirl.
        case 2u: {
            let r = min(length(q), params.radius);
            let fx = clamp(r / spec.gravity_step, 0.0, 4096.0);
            let i = min(u32(floor(fx)), 4095u);
            let frac = fx - f32(i);
            let table = index * GRAVITY_SAMPLES;
            let rho = gravity_rho[table + i] + (gravity_rho[table + i + 1u] - gravity_rho[table + i]) * frac;
            let rt2 = spec.gravity_rt * spec.gravity_rt;
            let dd = r * r + rt2;
            let omega = spec.gravity_swirl * rt2 / dd;
            let theta = atan2(q.y, q.x) + omega;
            return rho * vec2<f32>(cos(theta), sin(theta));
        }
        // Sinusoidal: radial ripple.
        case 3u: {
            let r = length(q);
            let phase = 6.283185307179586 * spec.sinusoidal_cycle * params.animation_time;
            let f = 1.0 + spec.sinusoidal_amplitude * sin((r / params.base) * spec.sinusoidal_scale - phase);
            return q * f;
        }
        // Sinusoidal-angle: 1-D ripple along `sinusoidal_angle`.
        case 4u: {
            let u = q.x * cos(spec.sinusoidal_angle) + q.y * sin(spec.sinusoidal_angle);
            let d = abs(u);
            let phase = 6.283185307179586 * spec.sinusoidal_cycle * params.animation_time;
            let f = 1.0 + spec.sinusoidal_amplitude * sin((d / params.base) * spec.sinusoidal_scale - phase);
            return q * f;
        }
        // Perlin displacement: independent x and y 3D Perlin noise fields;
        // `perlin_rate` moves the sampling plane through z over time.
        case 5u: {
            let sample = (q / params.base) * spec.perlin_scale;
            let z = spec.perlin_rate * params.animation_time;
            let pos = vec3<f32>(sample.x, sample.y, z);
            let nx = perlin_fbm(pos, 0u, spec.perlin_octaves);
            let ny = perlin_fbm(pos, 512u, spec.perlin_octaves);
            let displacement = vec2<f32>(nx, ny) * spec.perlin_amplitude * params.base;
            return q + displacement;
        }
        // Pure spin: rotate coordinates around the centre, no other distortion.
        case 6u: {
            let angle = 6.283185307179586 * spec.spin_rate * params.animation_time;
            let s = sin(angle);
            let c = cos(angle);
            return vec2<f32>(q.x * c - q.y * s, q.x * s + q.y * c);
        }
        // Zoom: scale coordinates about the centre, fixed or oscillating
        // between 1.0 and the amplitude.
        case 7u: {
            let factor = select(
                spec.zoom_amplitude,
                1.0 + (spec.zoom_amplitude - 1.0) * 0.5 * (1.0 - cos(6.283185307179586 * spec.zoom_rate * params.animation_time)),
                spec.zoom_rate > 0.0,
            );
            return q / factor;
        }
        // Linear is the identity in centered coordinates.
        default: {
            return q;
        }
    }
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
    let count = min(params.mapping_count, MAX_MAPPINGS);
    var q = delta;
    var warped = false;
    // Visual pipeline order: specs[0] is applied to the tiles first, so the
    // pullback sampling coordinate composes the list from the end backwards.
    for (var i = 0u; i < count; i = i + 1u) {
        let idx = count - 1u - i;
        let spec = params.specs[idx];
        if (spec.mapping != 0u) {
            q = map_offset(spec, q, idx);
            warped = true;
        }
    }
    var src: vec2<f32>;
    if (warped) {
        src = center_src + q;
    } else {
        src = p + params.view;
    }
    // Level 0 of the source texture is 2x the output resolution, so the centre
    // of the 2x2 block for output-pixel coordinate `src` is at
    // `(src * 2 + 1) / (period * 2) = (src + 0.5) / period`.
    let uv = (src + vec2<f32>(0.5, 0.5)) / params.period;
    return textureSample(source_tex, source_sampler, uv);
}
