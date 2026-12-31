//! Uniforms and CPU-side parameters for the GPU mapping shader.

use bytemuck::{Pod, Zeroable};

use crate::truchet::config::{
    clamp_spin_rate, clamp_zoom_amplitude, clamp_zoom_rate, MAX_HYPERBOLIC_SCALE, MAX_MAPPINGS,
    MAX_PERLIN_AMPLITUDE, MAX_PERLIN_OCTAVES, MAX_PERLIN_RATE, MAX_PERLIN_SCALE,
    MAX_SINUSOIDAL_AMPLITUDE, MAX_SINUSOIDAL_CYCLE, MIN_HYPERBOLIC_SCALE, MIN_PERLIN_AMPLITUDE,
    MIN_PERLIN_OCTAVES, MIN_PERLIN_RATE, MIN_PERLIN_SCALE, MIN_SINUSOIDAL_AMPLITUDE,
    MIN_SINUSOIDAL_CYCLE,
};
use crate::truchet::warp::GravityProfile;
use crate::truchet::{Config, Mapping};

/// Mapping discriminants shared with `mapping.wgsl`.
pub const MAPPING_LINEAR: u32 = 0;
pub const MAPPING_HYPERBOLIC: u32 = 1;
pub const MAPPING_GRAVITY: u32 = 2;
pub const MAPPING_SINUSOIDAL: u32 = 3;
pub const MAPPING_SINUSOIDAL_ANGLE: u32 = 4;
pub const MAPPING_PERLIN_DISPLACEMENT: u32 = 5;
pub const MAPPING_SPIN: u32 = 6;
pub const MAPPING_ZOOM: u32 = 7;

fn mapping_discriminant(mapping: Mapping) -> u32 {
    match mapping {
        Mapping::Linear => MAPPING_LINEAR,
        Mapping::Hyperbolic => MAPPING_HYPERBOLIC,
        Mapping::Gravity => MAPPING_GRAVITY,
        Mapping::Sinusoidal => MAPPING_SINUSOIDAL,
        Mapping::SinusoidalAngle => MAPPING_SINUSOIDAL_ANGLE,
        Mapping::PerlinDisplacement => MAPPING_PERLIN_DISPLACEMENT,
        Mapping::Spin => MAPPING_SPIN,
        Mapping::Zoom => MAPPING_ZOOM,
    }
}

/// One mapping in the GPU chain (80 bytes, matches `MappingSpec` in
/// `mapping.wgsl`; uniform array elements must be 16-byte aligned).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct GpuMappingSpec {
    pub mapping: u32,
    pub hyperbolic_scale: f32,
    pub gravity_rt: f32,
    pub gravity_swirl: f32,
    pub gravity_step: f32,
    pub spin_rate: f32,
    pub zoom_amplitude: f32,
    pub zoom_rate: f32,
    pub sinusoidal_amplitude: f32,
    pub sinusoidal_scale: f32,
    pub sinusoidal_angle: f32,
    pub sinusoidal_cycle: f32,
    pub perlin_octaves: u32,
    pub perlin_amplitude: f32,
    pub perlin_scale: f32,
    pub perlin_rate: f32,
    pub _padding: [f32; 4],
}

/// Uniform block matching `Params` in `mapping.wgsl` (688 bytes including
/// WGSL alignment).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Params {
    pub screen_size: [f32; 2],
    pub period: [f32; 2],
    pub view: [f32; 2],
    pub base: f32,
    pub radius: f32,
    pub k: f32,
    /// Elapsed animation time in seconds (per-spec sinusoidal cycle / gravity spin).
    pub animation_time: f32,
    pub mapping_count: u32,
    pub _padding: f32,
    pub specs: [GpuMappingSpec; MAX_MAPPINGS],
}

/// The uniform block plus the gravity arc-length tables for one surface.
pub struct MappingUniforms {
    pub params: Params,
    /// `MAX_MAPPINGS` gravity tables, each `GravityProfile::SAMPLES + 1` floats.
    pub gravity: Vec<f32>,
}

impl MappingUniforms {
    /// Build the GPU parameters for a surface of `w` x `h` output pixels
    /// showing the torus `period` at offset `view`.
    pub fn new(
        w: usize,
        h: usize,
        period: (usize, usize),
        view: (usize, usize),
        cfg: &Config,
    ) -> Self {
        let cx = w as f64 / 2.0;
        let cy = h as f64 / 2.0;
        let radius = (cx * cx + cy * cy).sqrt();
        let chain = cfg.mappings.as_slice();
        let count = chain.len().min(MAX_MAPPINGS);
        let mut specs = [GpuMappingSpec::zeroed(); MAX_MAPPINGS];
        let block = GravityProfile::SAMPLES + 1;
        let mut gravity = vec![0.0f32; block * MAX_MAPPINGS];
        for (i, spec) in chain.iter().take(count).enumerate() {
            let profile = GravityProfile::new(
                radius,
                spec.gravity_radius,
                spec.gravity_depth,
                spec.gravity_swirl,
                w.min(h) as f64,
            );
            specs[i] = GpuMappingSpec {
                mapping: mapping_discriminant(spec.mapping),
                hyperbolic_scale: spec
                    .hyperbolic_scale
                    .clamp(MIN_HYPERBOLIC_SCALE, MAX_HYPERBOLIC_SCALE) as f32,
                gravity_rt: profile.throat_radius() as f32,
                gravity_swirl: profile.swirl() as f32,
                gravity_step: profile.step() as f32,
                spin_rate: clamp_spin_rate(spec.spin_rate) as f32,
                zoom_amplitude: clamp_zoom_amplitude(spec.zoom_amplitude) as f32,
                zoom_rate: clamp_zoom_rate(spec.zoom_rate) as f32,
                sinusoidal_amplitude: spec
                    .sinusoidal_amplitude
                    .clamp(MIN_SINUSOIDAL_AMPLITUDE, MAX_SINUSOIDAL_AMPLITUDE)
                    as f32,
                sinusoidal_scale: spec.sinusoidal_scale.clamp(0.0, 100.0) as f32,
                sinusoidal_angle: spec.sinusoidal_angle.to_radians() as f32,
                sinusoidal_cycle: spec
                    .sinusoidal_cycle
                    .clamp(MIN_SINUSOIDAL_CYCLE, MAX_SINUSOIDAL_CYCLE) as f32,
                perlin_octaves: spec
                    .perlin_octaves
                    .clamp(MIN_PERLIN_OCTAVES, MAX_PERLIN_OCTAVES)
                    as u32,
                perlin_amplitude: spec
                    .perlin_amplitude
                    .clamp(MIN_PERLIN_AMPLITUDE, MAX_PERLIN_AMPLITUDE)
                    as f32,
                perlin_scale: spec
                    .perlin_scale
                    .clamp(MIN_PERLIN_SCALE, MAX_PERLIN_SCALE)
                    as f32,
                perlin_rate: spec
                    .perlin_rate
                    .clamp(MIN_PERLIN_RATE, MAX_PERLIN_RATE)
                    as f32,
                _padding: [0.0; 4],
            };
            let start = i * block;
            for (j, &v) in profile.table().iter().enumerate() {
                gravity[start + j] = v as f32;
            }
        }
        let params = Params {
            screen_size: [w as f32, h as f32],
            period: [period.0 as f32, period.1 as f32],
            view: [view.0 as f32, view.1 as f32],
            base: cfg.base.max(1) as f32,
            radius: radius as f32,
            k: (radius / 2.0) as f32,
            animation_time: 0.0,
            mapping_count: count as u32,
            _padding: 0.0,
            specs,
        };
        Self { params, gravity }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::truchet::MappingSpec;

    #[test]
    fn params_layout_matches_the_shader() {
        assert_eq!(std::mem::size_of::<GpuMappingSpec>(), 80);
        assert_eq!(std::mem::size_of::<Params>(), 688);
    }

    #[test]
    fn mapping_discriminants_and_defaults() {
        let cfg = Config::default();
        let u = MappingUniforms::new(1920, 1080, (1920, 1152), (0, 0), &cfg);
        assert_eq!(u.params.mapping_count, 1);
        assert_eq!(u.params.specs[0].mapping, MAPPING_LINEAR);
        assert_eq!(u.params.screen_size, [1920.0, 1080.0]);
        assert_eq!(u.params.period, [1920.0, 1152.0]);
        assert_eq!(u.params.base, 180.0);
        assert_eq!(u.params.specs[0].sinusoidal_amplitude, 0.25);
        assert_eq!(u.params.animation_time, 0.0);
        assert_eq!(u.params.specs[0].hyperbolic_scale, 1.0);
        assert_eq!(u.params.specs[0].spin_rate, 0.0);
        assert_eq!(u.params.specs[0].zoom_amplitude, 1.5);
        assert_eq!(u.params.specs[0].zoom_rate, 0.0);
        assert_eq!(u.params.specs[0].sinusoidal_cycle, 0.0);
        assert_eq!(u.params.specs[0].perlin_rate, 0.0);
        assert_eq!(u.gravity.len(), (GravityProfile::SAMPLES + 1) * MAX_MAPPINGS);
        assert_eq!(u.gravity[0], 0.0);
        for (mapping, code) in [
            (Mapping::Hyperbolic, MAPPING_HYPERBOLIC),
            (Mapping::Gravity, MAPPING_GRAVITY),
            (Mapping::Spin, MAPPING_SPIN),
            (Mapping::Zoom, MAPPING_ZOOM),
            (Mapping::Sinusoidal, MAPPING_SINUSOIDAL),
            (Mapping::SinusoidalAngle, MAPPING_SINUSOIDAL_ANGLE),
            (Mapping::PerlinDisplacement, MAPPING_PERLIN_DISPLACEMENT),
        ] {
            let cfg = Config {
                mappings: crate::truchet::MappingChain::single(MappingSpec {
                    mapping,
                    ..MappingSpec::default()
                }),
                ..Config::default()
            };
            let u = MappingUniforms::new(640, 480, (640, 480), (0, 0), &cfg);
            assert_eq!(u.params.mapping_count, 1);
            assert_eq!(u.params.specs[0].mapping, code);
        }
    }

    #[test]
    fn params_encode_a_multi_mapping_chain() {
        let cfg = Config {
            mappings: crate::truchet::MappingChain::try_from_slice(&[
                MappingSpec {
                    mapping: Mapping::Hyperbolic,
                    ..MappingSpec::default()
                },
                MappingSpec {
                    mapping: Mapping::PerlinDisplacement,
                    perlin_octaves: 5,
                    perlin_amplitude: 0.6,
                    perlin_scale: 2.0,
                    ..MappingSpec::default()
                },
                MappingSpec {
                    mapping: Mapping::Sinusoidal,
                    sinusoidal_amplitude: 0.2,
                    sinusoidal_scale: 1.5,
                    ..MappingSpec::default()
                },
            ])
            .unwrap(),
            ..Config::default()
        };
        let u = MappingUniforms::new(1920, 1080, (1920, 1152), (0, 0), &cfg);
        assert_eq!(u.params.mapping_count, 3);
        assert_eq!(u.params.specs[0].mapping, MAPPING_HYPERBOLIC);
        assert_eq!(u.params.specs[1].mapping, MAPPING_PERLIN_DISPLACEMENT);
        assert_eq!(u.params.specs[1].perlin_octaves, 5);
        assert_eq!(u.params.specs[1].perlin_amplitude, 0.6);
        assert_eq!(u.params.specs[1].perlin_scale, 2.0);
        assert_eq!(u.params.specs[2].mapping, MAPPING_SINUSOIDAL);
        assert_eq!(u.params.specs[2].sinusoidal_amplitude, 0.2);
        assert_eq!(u.params.specs[2].sinusoidal_scale, 1.5);
    }
}
