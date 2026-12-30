//! Uniforms and CPU-side parameters for the GPU mapping shader.

use bytemuck::{Pod, Zeroable};

use crate::truchet::config::{
    MAX_PERLIN_AMPLITUDE, MAX_PERLIN_OCTAVES, MAX_PERLIN_SCALE, MAX_SINUSOIDAL_AMPLITUDE,
    MIN_PERLIN_AMPLITUDE, MIN_PERLIN_OCTAVES, MIN_PERLIN_SCALE, MIN_SINUSOIDAL_AMPLITUDE,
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

/// Uniform block matching `Params` in `mapping.wgsl`. Field order and types
/// must match the WGSL struct exactly (80 bytes including WGSL alignment).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Params {
    pub screen_size: [f32; 2],
    pub period: [f32; 2],
    pub view: [f32; 2],
    pub base: f32,
    pub radius: f32,
    pub k: f32,
    pub gravity_rt: f32,
    pub gravity_swirl: f32,
    pub gravity_step: f32,
    pub sinusoidal_amplitude: f32,
    pub sinusoidal_scale: f32,
    pub sinusoidal_angle: f32,
    pub mapping: u32,
    pub perlin_octaves: u32,
    pub perlin_amplitude: f32,
    pub perlin_scale: f32,
    pub sinusoidal_phase: f32,
}

/// The uniform block plus the gravity arc-length table for one surface.
pub struct MappingUniforms {
    pub params: Params,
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
        let gravity = GravityProfile::new(
            radius,
            cfg.gravity_radius,
            cfg.gravity_depth,
            cfg.gravity_swirl,
            w.min(h) as f64,
        );
        let params = Params {
            screen_size: [w as f32, h as f32],
            period: [period.0 as f32, period.1 as f32],
            view: [view.0 as f32, view.1 as f32],
            base: cfg.base.max(1) as f32,
            radius: radius as f32,
            k: (radius / 2.0) as f32,
            gravity_rt: gravity.throat_radius() as f32,
            gravity_swirl: gravity.swirl() as f32,
            gravity_step: gravity.step() as f32,
            sinusoidal_amplitude: cfg
                .sinusoidal_amplitude
                .clamp(MIN_SINUSOIDAL_AMPLITUDE, MAX_SINUSOIDAL_AMPLITUDE) as f32,
            sinusoidal_scale: cfg.sinusoidal_scale.clamp(0.0, 100.0) as f32,
            sinusoidal_angle: cfg.sinusoidal_angle.to_radians() as f32,
            mapping: match cfg.mapping {
                Mapping::Linear => MAPPING_LINEAR,
                Mapping::Hyperbolic => MAPPING_HYPERBOLIC,
                Mapping::Gravity => MAPPING_GRAVITY,
                Mapping::Sinusoidal => MAPPING_SINUSOIDAL,
                Mapping::SinusoidalAngle => MAPPING_SINUSOIDAL_ANGLE,
                Mapping::PerlinDisplacement => MAPPING_PERLIN_DISPLACEMENT,
            },
            perlin_octaves: cfg
                .perlin_octaves
                .clamp(MIN_PERLIN_OCTAVES, MAX_PERLIN_OCTAVES) as u32,
            perlin_amplitude: cfg
                .perlin_amplitude
                .clamp(MIN_PERLIN_AMPLITUDE, MAX_PERLIN_AMPLITUDE) as f32,
            perlin_scale: cfg.perlin_scale.clamp(MIN_PERLIN_SCALE, MAX_PERLIN_SCALE) as f32,
            sinusoidal_phase: 0.0,
        };
        let samples: Vec<f32> = gravity.table().iter().map(|&v| v as f32).collect();
        let mut table = vec![0.0f32; GravityProfile::SAMPLES + 1];
        table[..samples.len()].copy_from_slice(&samples);
        Self {
            params,
            gravity: table,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn params_layout_matches_the_shader() {
        assert_eq!(std::mem::size_of::<Params>(), 80);
    }

    #[test]
    fn mapping_discriminants_and_defaults() {
        let cfg = Config::default();
        let u = MappingUniforms::new(1920, 1080, (1920, 1152), (0, 0), &cfg);
        assert_eq!(u.params.mapping, MAPPING_LINEAR);
        assert_eq!(u.params.screen_size, [1920.0, 1080.0]);
        assert_eq!(u.params.period, [1920.0, 1152.0]);
        assert_eq!(u.params.base, 180.0);
        assert_eq!(u.params.sinusoidal_amplitude, 0.25);
        assert_eq!(u.params.sinusoidal_phase, 0.0);
        assert_eq!(u.params.perlin_octaves, 4);
        assert_eq!(u.params.perlin_amplitude, 0.5);
        assert_eq!(u.params.perlin_scale, 1.0);
        assert_eq!(u.gravity.len(), GravityProfile::SAMPLES + 1);
        assert_eq!(u.gravity[0], 0.0);
        for (mapping, code) in [
            (Mapping::Hyperbolic, MAPPING_HYPERBOLIC),
            (Mapping::Gravity, MAPPING_GRAVITY),
            (Mapping::Sinusoidal, MAPPING_SINUSOIDAL),
            (Mapping::SinusoidalAngle, MAPPING_SINUSOIDAL_ANGLE),
            (Mapping::PerlinDisplacement, MAPPING_PERLIN_DISPLACEMENT),
        ] {
            let cfg = Config { mapping, ..Config::default() };
            let u = MappingUniforms::new(640, 480, (640, 480), (0, 0), &cfg);
            assert_eq!(u.params.mapping, code);
        }
    }
}
