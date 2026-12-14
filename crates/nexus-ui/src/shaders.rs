use std::mem::size_of;
use thiserror::Error;

/// WGSL compute & fragment benchmark shader (`benchmarkCompute`, `benchmarkVertex`, `benchmarkFragment`).
pub const SHADER_BENCHMARK_WGSL: &str = include_str!("../shaders/benchmark.wgsl");

/// WGSL disk visualizer shader (`diskVertex`, `diskFragment`, Ocean metaballs & 48x26 Defrag Blocks).
pub const SHADER_DISK_SPACE_WGSL: &str = include_str!("../shaders/disk_space.wgsl");

/// WGSL VFD vector tunnel shader (`tunnelVertex`, `tunnelFragment`, Vector Tunnel & EDR scaling).
pub const SHADER_VECTOR_TUNNEL_WGSL: &str = include_str!("../shaders/vector_tunnel.wgsl");

/// WGSL unified NexusGlass shader (`nexusglassVertex`, `nexusglassDown`, `nexusglassFragment`).
pub const SHADER_NEXUSGLASS_WGSL: &str = include_str!("../shaders/nexusglass.wgsl");

/// 48-byte `#[repr(C)]` GPU storage struct matching `struct Blob` in `shaders/disk_space.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpuDiskBlob {
    /// `xy = position`, `z = radius`, `w = seed`
    pub pos_rad_seed: [f32; 4],
    /// `xyz = colour`, `w = share`
    pub colour_share: [f32; 4],
    /// `x = fraction`, `y = pattern (1..6)`, `zw = pad`
    pub frac_pat_pad: [f32; 4],
}

const _: () = assert!(size_of::<GpuDiskBlob>() == 48);

impl GpuDiskBlob {
    /// Safely serializes this 48-byte struct into little-endian bytes (`#![forbid(unsafe_code)]`).
    pub fn to_le_bytes(&self) -> [u8; 48] {
        let mut out = [0u8; 48];
        let floats = [
            self.pos_rad_seed[0],
            self.pos_rad_seed[1],
            self.pos_rad_seed[2],
            self.pos_rad_seed[3],
            self.colour_share[0],
            self.colour_share[1],
            self.colour_share[2],
            self.colour_share[3],
            self.frac_pat_pad[0],
            self.frac_pat_pad[1],
            self.frac_pat_pad[2],
            self.frac_pat_pad[3],
        ];
        for (i, f) in floats.into_iter().enumerate() {
            out[i * 4..(i + 1) * 4].copy_from_slice(&f.to_le_bytes());
        }
        out
    }
}

/// 80-byte `#[repr(C)]` GPU uniform struct matching `struct Uniforms` in `shaders/disk_space.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpuDiskUniforms {
    pub viewport: [f32; 2],
    pub time: f32,
    pub progress: f32,
    pub completion: f32,
    pub blob_count: i32,
    pub mode: i32,
    pub water_level: f32,
    pub patterned: i32,
    pub flat: i32,
    pub _pad0: [f32; 2],
    pub ground: [f32; 4],
    pub empty: [f32; 4],
}

const _: () = assert!(size_of::<GpuDiskUniforms>() == 80);

impl GpuDiskUniforms {
    /// Safely serializes this 80-byte uniform struct into little-endian bytes (`#![forbid(unsafe_code)]`).
    pub fn to_le_bytes(&self) -> [u8; 80] {
        let mut out = [0u8; 80];
        let words: [[u8; 4]; 20] = [
            self.viewport[0].to_le_bytes(),
            self.viewport[1].to_le_bytes(),
            self.time.to_le_bytes(),
            self.progress.to_le_bytes(),
            self.completion.to_le_bytes(),
            self.blob_count.to_le_bytes(),
            self.mode.to_le_bytes(),
            self.water_level.to_le_bytes(),
            self.patterned.to_le_bytes(),
            self.flat.to_le_bytes(),
            self._pad0[0].to_le_bytes(),
            self._pad0[1].to_le_bytes(),
            self.ground[0].to_le_bytes(),
            self.ground[1].to_le_bytes(),
            self.ground[2].to_le_bytes(),
            self.ground[3].to_le_bytes(),
            self.empty[0].to_le_bytes(),
            self.empty[1].to_le_bytes(),
            self.empty[2].to_le_bytes(),
            self.empty[3].to_le_bytes(),
        ];
        for (i, w) in words.into_iter().enumerate() {
            out[i * 4..(i + 1) * 4].copy_from_slice(&w);
        }
        out
    }
}

/// 48-byte `#[repr(C)]` GPU storage struct matching `struct Segment` in `shaders/vector_tunnel.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpuTunnelSegment {
    /// `[x0, y0, x1, y1]`
    pub endpoints: [f32; 4],
    /// `[red, green, blue, alpha]`
    pub color: [f32; 4],
    /// `[width, 0.0, 0.0, 0.0]`
    pub width_pad: [f32; 4],
}

const _: () = assert!(size_of::<GpuTunnelSegment>() == 48);

impl GpuTunnelSegment {
    /// Safely serializes this 48-byte struct into little-endian bytes (`#![forbid(unsafe_code)]`).
    pub fn to_le_bytes(&self) -> [u8; 48] {
        let mut out = [0u8; 48];
        let floats = [
            self.endpoints[0],
            self.endpoints[1],
            self.endpoints[2],
            self.endpoints[3],
            self.color[0],
            self.color[1],
            self.color[2],
            self.color[3],
            self.width_pad[0],
            self.width_pad[1],
            self.width_pad[2],
            self.width_pad[3],
        ];
        for (i, f) in floats.into_iter().enumerate() {
            out[i * 4..(i + 1) * 4].copy_from_slice(&f.to_le_bytes());
        }
        out
    }
}

/// 16-byte `#[repr(C)]` GPU uniform struct matching `struct TunnelUniforms` in `shaders/vector_tunnel.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpuTunnelUniforms {
    pub viewport: [f32; 2],
    pub dynamic_range: [f32; 2],
}

const _: () = assert!(size_of::<GpuTunnelUniforms>() == 16);

impl GpuTunnelUniforms {
    /// Safely serializes this 16-byte uniform struct into little-endian bytes (`#![forbid(unsafe_code)]`).
    pub fn to_le_bytes(&self) -> [u8; 16] {
        let mut out = [0u8; 16];
        let floats = [
            self.viewport[0],
            self.viewport[1],
            self.dynamic_range[0],
            self.dynamic_range[1],
        ];
        for (i, f) in floats.into_iter().enumerate() {
            out[i * 4..(i + 1) * 4].copy_from_slice(&f.to_le_bytes());
        }
        out
    }
}

/// 112-byte `#[repr(C)]` GPU uniform struct matching `struct NexusGlassUniforms` in `shaders/nexusglass.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpuNexusGlassUniforms {
    /// `[viewport_css_w, viewport_css_h, corner_radius_css, scale]`
    pub shape: [f32; 4],
    /// `[depth, blur_sigma_css, saturation, lum]`
    pub optics: [f32; 4],
    /// `[contrast, rim_gain, rim_width_css, shade_gain]`
    pub grade: [f32; 4],
    /// `[light_angle_deg, dark_mode, has_backdrop_tex, surface_wash]`
    pub flags: [f32; 4],
    /// `[r, g, b, a]`
    pub tint: [f32; 4],
    /// `[r, g, b, a]`
    pub surface_tint: [f32; 4],
    /// `[u0, v0, u_scale, v_scale]` mapping client UV `[0..1]` into padded capture texture.
    pub uv_rect: [f32; 4],
}

const _: () = assert!(size_of::<GpuNexusGlassUniforms>() == 112);

impl GpuNexusGlassUniforms {
    /// Safely serializes this 112-byte uniform struct into little-endian bytes (`#![forbid(unsafe_code)]`).
    pub fn to_le_bytes(&self) -> [u8; 112] {
        let mut out = [0u8; 112];
        let floats = [
            self.shape[0],
            self.shape[1],
            self.shape[2],
            self.shape[3],
            self.optics[0],
            self.optics[1],
            self.optics[2],
            self.optics[3],
            self.grade[0],
            self.grade[1],
            self.grade[2],
            self.grade[3],
            self.flags[0],
            self.flags[1],
            self.flags[2],
            self.flags[3],
            self.tint[0],
            self.tint[1],
            self.tint[2],
            self.tint[3],
            self.surface_tint[0],
            self.surface_tint[1],
            self.surface_tint[2],
            self.surface_tint[3],
            self.uv_rect[0],
            self.uv_rect[1],
            self.uv_rect[2],
            self.uv_rect[3],
        ];
        for (i, f) in floats.into_iter().enumerate() {
            out[i * 4..(i + 1) * 4].copy_from_slice(&f.to_le_bytes());
        }
        out
    }

    /// Creates a `GpuNexusGlassUniforms` configured for the `nexusglassDown` 13-tap mip downsample pass.
    pub fn for_downsample(src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> Self {
        Self {
            shape: [
                1.0 / (src_w.max(1) as f32),
                1.0 / (src_h.max(1) as f32),
                dst_w.max(1) as f32,
                dst_h.max(1) as f32,
            ],
            optics: [0.0; 4],
            grade: [0.0; 4],
            flags: [0.0; 4],
            tint: [0.0; 4],
            surface_tint: [0.0; 4],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
        }
    }

    /// Maps `NexusGlassParams` + theme tone into `GpuNexusGlassUniforms` using RustyFiles' piecewise curves.
    pub fn from_params(
        viewport_css: [f32; 2],
        scale: f32,
        corner_radius_css: f32,
        dark_mode: bool,
        has_backdrop_tex: bool,
        params: nexus_glass::NexusGlassParams,
        surface_rgb: [f32; 3],
    ) -> Self {
        fn piece(v: f32, at: f32, lo: f32, def: f32, hi: f32) -> f32 {
            if v <= at {
                def + (def - lo) * (v / at - 1.0)
            } else {
                def + (hi - def) * ((v - at) / (100.0 - at))
            }
        }
        let p = params.clamped();
        let d = nexus_glass::NexusGlassParams::default();
        let frost = f32::from(p.frost);
        let tint_v = f32::from(p.tint);
        let refr = f32::from(p.refraction);
        let sat_v = f32::from(p.saturation);
        let wash_v = f32::from(p.surface_wash);

        let (tint_alpha, lum) = if dark_mode {
            (
                piece(tint_v, f32::from(d.tint), 0.0, 0.10, 0.20),
                piece(tint_v, f32::from(d.tint), 1.0, 0.80, 0.60),
            )
        } else {
            (piece(tint_v, f32::from(d.tint), 0.0, 0.70, 0.92), 1.0)
        };
        let tint_rgb = if dark_mode {
            [20.0 / 255.0, 20.0 / 255.0, 24.0 / 255.0]
        } else {
            [1.0, 1.0, 1.0]
        };

        Self {
            shape: [
                viewport_css[0].max(1.0),
                viewport_css[1].max(1.0),
                corner_radius_css.max(0.0),
                scale.max(1.0),
            ],
            optics: [
                piece(refr, f32::from(d.refraction), 0.0, 1.6, 2.4),
                piece(frost, f32::from(d.frost), 0.0, 10.351, 20.0),
                piece(sat_v, f32::from(d.saturation), 1.0, 2.252, 3.0),
                lum,
            ],
            grade: [
                if dark_mode { 1.0 } else { 0.9 },
                0.25,
                0.3,
                0.03,
            ],
            flags: [
                -135.0,
                if dark_mode { 1.0 } else { 0.0 },
                if has_backdrop_tex { 1.0 } else { 0.0 },
                (wash_v / 100.0).clamp(0.0, 1.0),
            ],
            tint: [tint_rgb[0], tint_rgb[1], tint_rgb[2], tint_alpha],
            surface_tint: [
                surface_rgb[0],
                surface_rgb[1],
                surface_rgb[2],
                (wash_v / 100.0).clamp(0.0, 1.0),
            ],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
        }
    }
}

#[derive(Debug, Error)]
pub enum ShaderError {
    #[error("WGSL parse error in {shader}: {details}")]
    Parse {
        shader: &'static str,
        details: String,
    },
    #[error("WGSL validation error in {shader}: {details}")]
    Validation {
        shader: &'static str,
        details: String,
    },
}

/// Parses and validates a WGSL shader string using `wgpu::naga`.
pub fn validate_wgsl_shader(
    name: &'static str,
    source: &str,
) -> Result<wgpu::naga::Module, ShaderError> {
    let module = wgpu::naga::front::wgsl::parse_str(source).map_err(|e| ShaderError::Parse {
        shader: name,
        details: e.emit_to_string(source),
    })?;
    let mut validator = wgpu::naga::valid::Validator::new(
        wgpu::naga::valid::ValidationFlags::all(),
        wgpu::naga::valid::Capabilities::default(),
    );
    validator
        .validate(&module)
        .map_err(|e| ShaderError::Validation {
            shader: name,
            details: format!("{e:?}"),
        })?;
    Ok(module)
}

/// Validates all 4 embedded WGSL shaders (`benchmark.wgsl`, `disk_space.wgsl`, `vector_tunnel.wgsl`, `nexusglass.wgsl`).
pub fn validate_all_embedded_shaders() -> Result<(), ShaderError> {
    let _ = validate_wgsl_shader("benchmark.wgsl", SHADER_BENCHMARK_WGSL)?;
    let _ = validate_wgsl_shader("disk_space.wgsl", SHADER_DISK_SPACE_WGSL)?;
    let _ = validate_wgsl_shader("vector_tunnel.wgsl", SHADER_VECTOR_TUNNEL_WGSL)?;
    let _ = validate_wgsl_shader("nexusglass.wgsl", SHADER_NEXUSGLASS_WGSL)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nexusglass_wgsl_shader_parses_and_validates_via_naga() {
        validate_wgsl_shader("nexusglass.wgsl", SHADER_NEXUSGLASS_WGSL)
            .expect("nexusglass.wgsl must pass naga validation");
    }

    #[test]
    fn nexusglass_uniforms_map_defaults_accurately() {
        let u = GpuNexusGlassUniforms::from_params(
            [1280.0, 820.0],
            2.0,
            10.0,
            true,
            false,
            nexus_glass::NexusGlassParams::default(),
            [0.07, 0.09, 0.13],
        );
        assert!((u.optics[0] - 1.6).abs() < 1e-4);
        assert!((u.optics[1] - 10.351).abs() < 1e-4);
        assert!((u.optics[2] - 2.252).abs() < 1e-4);
        assert!((u.optics[3] - 0.80).abs() < 1e-4);
        assert!((u.tint[3] - 0.10).abs() < 1e-4);
        assert_eq!(u.uv_rect, [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(u.to_le_bytes().len(), 112);
    }
}
