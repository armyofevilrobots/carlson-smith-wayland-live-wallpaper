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
};

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var source_tex: texture_2d<f32>;
@group(0) @binding(2) var source_sampler: sampler;
@group(0) @binding(3) var<storage, read> gravity_rho: array<f32>;

const MAX_R: f32 = 0.999;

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
            let f = 1.0 + params.sinusoidal_amplitude * sin((r / params.base) * params.sinusoidal_scale);
            src = center_src + delta * f;
        }
        // Sinusoidal-angle: 1-D ripple along `sinusoidal_angle`.
        case 4u: {
            let u = delta.x * cos(params.sinusoidal_angle) + delta.y * sin(params.sinusoidal_angle);
            let d = abs(u);
            let f = 1.0 + params.sinusoidal_amplitude * sin((d / params.base) * params.sinusoidal_scale);
            src = center_src + delta * f;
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
