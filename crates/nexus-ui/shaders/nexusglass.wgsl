// Nexus System Monitor WGSL Shader (`nexusglassVertex`, `nexusglassDown`, `nexusglassFragment`)
// Unified NexusGlass optical shader ported from RustyFiles `rf-glass/src/glass.hlsl`:
// - 13-tap Jimenez mip-pyramid downsample (`nexusglassDown`)
// - Squircle SDF rounded-rect distance & smooth corner normal
// - Snell edge refraction normal (IOR = 1.5)
// - Rec.709 saturation + luminance/contrast transfer + theme tint
// - Directional -135 deg top-left specular rim hairline, soft inner glow, and opposite-edge inner shade
// - Mode flag `flags.z`: 0.0 = overlay rim + wash over native glass, 1.0 = sample bound behind-window capture texture

struct NexusGlassUniforms {
    // xy: viewport CSS px (or down-pass 1/src_w, 1/src_h), z: corner radius CSS px (or dst_w), w: scale (or dst_h)
    shape: vec4<f32>,
    // x: depth (refraction), y: blur sigma CSS px (frost), z: saturation, w: lum
    optics: vec4<f32>,
    // x: contrast, y: rim gain, z: rim width CSS px, w: shade gain
    grade: vec4<f32>,
    // x: light angle deg (-135.0), y: dark mode (1.0 / 0.0), z: has_backdrop_tex (0.0 / 1.0), w: surface_wash (0.0..1.0)
    flags: vec4<f32>,
    // rgb + a: NexusGlass tint
    tint: vec4<f32>,
    // rgb + a: surface_wash tint layer
    surface_tint: vec4<f32>,
    // [u0, v0, u_scale, v_scale] mapping client UV [0..1] into padded capture texture
    uv_rect: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u: NexusGlassUniforms;

@group(0) @binding(1)
var backdrop_tex: texture_2d<f32>;

@group(0) @binding(2)
var backdrop_samp: sampler;

const IOR: f32 = 1.5;
const MAX_LOD: f32 = 8.0;
const LUMA_W: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn nexusglassVertex(@builtin(vertex_index) vertex_id: u32) -> VertexOut {
    let cx = select(-1.0, 3.0, vertex_id == 2u);
    let cy = select(-1.0, 3.0, vertex_id == 1u);
    let corner = vec2<f32>(cx, cy);
    var out: VertexOut;
    out.position = vec4<f32>(corner, 0.0, 1.0);
    out.uv = corner * 0.5 + vec2<f32>(0.5, 0.5);
    return out;
}

// Signed distance to rounded box (negative inside).
fn shape_dist(p: vec2<f32>, h: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - (h - vec2<f32>(r, r));
    return length(max(q, vec2<f32>(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// Outward unit normal of rounded box.
fn shape_normal(p: vec2<f32>, h: vec2<f32>, r: f32) -> vec2<f32> {
    let q = abs(p) - (h - vec2<f32>(r, r));
    let sg = vec2<f32>(select(-1.0, 1.0, p.x >= 0.0), select(-1.0, 1.0, p.y >= 0.0));
    if (q.x > 0.0 && q.y > 0.0) {
        let l = max(length(q), 1e-5);
        return (q / l) * sg;
    }
    if (q.x > q.y) {
        return vec2<f32>(sg.x, 0.0);
    }
    return vec2<f32>(0.0, sg.y);
}

// Squircle height profile: vertical at edge (t = 0), flat on top (t = 1).
fn height_profile(t: f32) -> f32 {
    let q = t * (4.0 - t * (6.0 - t * (4.0 - t)));
    return pow(max(q, 0.0), 0.25);
}

// Snell's law rim displacement in CSS px.
fn rim_shift_fn(t: f32, B: f32, T: f32) -> f32 {
    if (t >= 1.0 || T <= 0.0) {
        return 0.0;
    }
    let t0 = max(t, 0.001);
    let t1 = min(t0 + 0.001, 1.0);
    let slope = (height_profile(t1) - height_profile(t0)) / 0.001 * T / max(B, 1.0);
    let inc = atan(slope);
    let refr = asin(clamp(sin(inc) / IOR, -1.0, 1.0));
    return T * tan(inc - refr);
}

fn sigma_to_lod(sigma_device: f32) -> f32 {
    return min(log2(max(1.0, 1.2 * sigma_device)), MAX_LOD);
}

// 13-tap Jimenez mip-pyramid downsample (`u.shape.xy = 1/src_size`, `u.shape.zw = dst_size`).
@fragment
fn nexusglassDown(in: VertexOut) -> @location(0) vec4<f32> {
    let uv = in.position.xy / max(u.shape.zw, vec2<f32>(1.0, 1.0));
    let t = u.shape.xy;
    let e = textureSampleLevel(backdrop_tex, backdrop_samp, uv, 0.0);
    let a = textureSampleLevel(backdrop_tex, backdrop_samp, uv + t * vec2<f32>(-2.0, 2.0), 0.0);
    let b = textureSampleLevel(backdrop_tex, backdrop_samp, uv + t * vec2<f32>(0.0, 2.0), 0.0);
    let c = textureSampleLevel(backdrop_tex, backdrop_samp, uv + t * vec2<f32>(2.0, 2.0), 0.0);
    let d = textureSampleLevel(backdrop_tex, backdrop_samp, uv + t * vec2<f32>(-2.0, 0.0), 0.0);
    let f = textureSampleLevel(backdrop_tex, backdrop_samp, uv + t * vec2<f32>(2.0, 0.0), 0.0);
    let g = textureSampleLevel(backdrop_tex, backdrop_samp, uv + t * vec2<f32>(-2.0, -2.0), 0.0);
    let h = textureSampleLevel(backdrop_tex, backdrop_samp, uv + t * vec2<f32>(0.0, -2.0), 0.0);
    let i = textureSampleLevel(backdrop_tex, backdrop_samp, uv + t * vec2<f32>(2.0, -2.0), 0.0);
    let j = textureSampleLevel(backdrop_tex, backdrop_samp, uv + t * vec2<f32>(-1.0, 1.0), 0.0);
    let k = textureSampleLevel(backdrop_tex, backdrop_samp, uv + t * vec2<f32>(1.0, 1.0), 0.0);
    let l = textureSampleLevel(backdrop_tex, backdrop_samp, uv + t * vec2<f32>(-1.0, -1.0), 0.0);
    let m = textureSampleLevel(backdrop_tex, backdrop_samp, uv + t * vec2<f32>(1.0, -1.0), 0.0);
    return e * 0.125
        + (a + c + g + i) * 0.03125
        + (b + d + f + h) * 0.0625
        + (j + k + l + m) * 0.125;
}

@fragment
fn nexusglassFragment(in: VertexOut) -> @location(0) vec4<f32> {
    let s = max(u.shape.w, 1.0);
    let vp_css = max(u.shape.xy, vec2<f32>(1.0, 1.0));
    let h = vp_css * 0.5;
    let p = (in.position.xy / s) - h;
    let r = min(u.shape.z, min(h.x, h.y));

    let B = max(4.0, min(44.0, min(2.0 * h.x, 2.0 * h.y) * 0.421));
    let rO = min(max(r, B), min(h.x, h.y));
    let n = shape_normal(p, h, rO);
    let D = max(0.0, -shape_dist(p, h, r));
    let t = clamp(D / B, 0.0, 1.0);

    let depth = max(u.optics.x, 0.0);
    let T = B * depth;
    let rim_shift = rim_shift_fn(t, B, T);

    // Directional -135 deg top-left specular rim hairline + soft inner glow + opposite-edge inner shade.
    let ang = radians(u.flags.x);
    let L = vec2<f32>(cos(ang), sin(ang));
    let facing = dot(n, L);
    let lit = pow(max(0.0, facing), 1.6);
    let back = pow(max(0.0, -facing), 2.2) * 0.55;
    let Dd = D * s;
    let rw = max(u.grade.z * s, 1.0);
    let glow = 0.55 * B * s;
    let aa = clamp(Dd + 1.0, 0.0, 1.0);
    let ln = exp(-(Dd / rw) * (Dd / rw)) * (0.22 + 0.78 * (lit + back));
    let soft = exp(-Dd / glow) * 0.22 * (lit + 0.6 * back);
    let refr_scale = 0.35 + 0.65 * clamp(depth / 1.6, 0.0, 1.5);
    let rim_alpha = clamp((ln + soft) * aa * u.grade.y * refr_scale, 0.0, 1.0);
    let dz = (Dd - 1.6 * rw) / (0.9 * rw);
    let shade_alpha = clamp(exp(-dz * dz) * u.grade.w * aa * (1.0 - lit), 0.0, 1.0);

    if (u.flags.z > 0.5) {
        // Capture mode (Phase 2 Windows DXGI behind-window texture).
        let v = -n * rim_shift;
        let vp_px = max(vp_css * s, vec2<f32>(1.0, 1.0));
        let client_uv = (in.position.xy + v * s) / vp_px;
        let uv = clamp(
            u.uv_rect.xy + client_uv * u.uv_rect.zw,
            vec2<f32>(0.001),
            vec2<f32>(0.999)
        );
        let edge_lod = sigma_to_lod(u.optics.y * s * 0.12);
        let body_lod = sigma_to_lod(u.optics.y * s);
        let lod = mix(edge_lod, body_lod, smoothstep(0.0, 1.0, t));
        var c = textureSampleLevel(backdrop_tex, backdrop_samp, uv, lod).rgb;

        // Rec.709 saturation + luminance/contrast transfer + tint.
        let luma = dot(c, LUMA_W);
        c = clamp(mix(vec3<f32>(luma, luma, luma), c, u.optics.z), vec3<f32>(0.0), vec3<f32>(1.0));
        c = clamp(
            c * (u.optics.w * u.grade.x) + vec3<f32>(0.5 * (1.0 - u.grade.x)),
            vec3<f32>(0.0),
            vec3<f32>(1.0)
        );
        c = mix(c, u.tint.rgb, u.tint.a);
        c = mix(c, u.surface_tint.rgb, u.surface_tint.a * 0.25);
        c = mix(c, vec3<f32>(1.0, 1.0, 1.0), rim_alpha);
        c = mix(c, vec3<f32>(0.0, 0.0, 0.0), shade_alpha);
        return vec4<f32>(c, 1.0);
    }

    // Overlay mode (`has_backdrop_tex == 0`): subtle tint + frost veil + surface wash + rim optics
    // composited over the native OS glass (macOS Vibrancy / Liquid Glass, Windows DWM Acrylic, Linux).
    let frost_norm = clamp(u.optics.y / 20.0, 0.0, 1.0);
    let tint_a = clamp(u.tint.a * (0.25 + 0.35 * frost_norm), 0.0, 0.45);
    let wash_a = clamp(u.surface_tint.a * 0.22, 0.0, 0.30);

    var a = clamp(tint_a + wash_a * (1.0 - tint_a), 0.0, 0.60);
    var col = u.tint.rgb;
    if (a > 0.001) {
        col = mix(u.tint.rgb, u.surface_tint.rgb, wash_a / a);
    }

    let refr_sheen = clamp(abs(rim_shift) / max(B, 1.0), 0.0, 1.0)
        * 0.08
        * clamp(u.optics.z / 2.252, 0.4, 1.4);
    let spec_a = clamp(rim_alpha + refr_sheen, 0.0, 1.0);
    if (spec_a > 0.0001) {
        let next_a = spec_a + a * (1.0 - spec_a);
        col = (vec3<f32>(1.0, 1.0, 1.0) * spec_a + col * a * (1.0 - spec_a)) / max(next_a, 0.0001);
        a = next_a;
    }
    if (shade_alpha > 0.0001) {
        let next_a = shade_alpha + a * (1.0 - shade_alpha);
        col = (col * a * (1.0 - shade_alpha)) / max(next_a, 0.0001);
        a = next_a;
    }

    return vec4<f32>(
        clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)),
        clamp(a, 0.0, 1.0)
    );
}
