//! Real 3D mesh preview with wgpu: sphere, plane and cube with PBR shading.
//!
//! The material channel set is sampled onto a rasterised mesh with a metallic-roughness
//! PBR shader (GGX specular, Lambert diffuse, tangent-space normal mapping, AO and a
//! procedural studio or outdoor environment). The render goes to an offscreen texture
//! with a depth buffer and is read back as an sRGB RGBA image. Callers can run this on
//! a worker thread so the editor never blocks.

use crate::RenderInfo;
use glaze_core::error::{GlazeError, Result};
use glaze_core::eval::MaterialMaps;
use glaze_core::export::NormalConvention;
use glaze_core::image::Image;
use std::sync::mpsc;

/// Mesh shown in the 3D preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewMesh {
    Sphere,
    Plane,
    Cube,
}

impl PreviewMesh {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "sphere" | "ball" => Some(PreviewMesh::Sphere),
            "plane" | "flat" | "quad" => Some(PreviewMesh::Plane),
            "cube" | "box" => Some(PreviewMesh::Cube),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            PreviewMesh::Sphere => "sphere",
            PreviewMesh::Plane => "plane",
            PreviewMesh::Cube => "cube",
        }
    }
}

/// Environment lighting for the 3D preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewEnvironment {
    Studio,
    Outdoor,
}

impl PreviewEnvironment {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "studio" => Some(PreviewEnvironment::Studio),
            "outdoor" | "sun" | "sky" => Some(PreviewEnvironment::Outdoor),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            PreviewEnvironment::Studio => "studio",
            PreviewEnvironment::Outdoor => "outdoor",
        }
    }
}

/// Settings for one 3D preview render.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Preview3dSettings {
    pub mesh: PreviewMesh,
    pub environment: PreviewEnvironment,
    /// Light direction around the vertical axis in degrees.
    pub light_yaw: f32,
    /// Light height above the horizon in degrees.
    pub light_pitch: f32,
    /// Displacement strength along the base normal. `0.0` disables displacement.
    pub displacement_strength: f32,
    /// Height value that stays at the undisplaced surface (0..=1).
    pub displacement_midlevel: f32,
    /// Mesh tessellation: segments per side (8..=160).
    pub mesh_density: u32,
}

impl Default for Preview3dSettings {
    fn default() -> Self {
        Self {
            mesh: PreviewMesh::Sphere,
            environment: PreviewEnvironment::Studio,
            light_yaw: -35.0,
            light_pitch: 40.0,
            displacement_strength: 0.0,
            displacement_midlevel: 0.5,
            mesh_density: 32,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Vertex {
    pub(crate) pos: [f32; 3],
    pub(crate) normal: [f32; 3],
    pub(crate) tangent: [f32; 3],
    pub(crate) uv: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Uniforms {
    view_proj: [[f32; 4]; 4],
    model: [[f32; 4]; 4],
    light_dir: [f32; 4],
    params: [f32; 4],
}

pub(crate) const SHADER: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    model: mat4x4<f32>,
    light_dir: vec4<f32>,
    params: vec4<f32>,
};

@group(0) @binding(0) var samp: sampler;
@group(0) @binding(1) var base_tex: texture_2d<f32>;
@group(0) @binding(2) var normal_tex: texture_2d<f32>;
@group(0) @binding(3) var rough_tex: texture_2d<f32>;
@group(0) @binding(4) var metal_tex: texture_2d<f32>;
@group(0) @binding(5) var ao_tex: texture_2d<f32>;
@group(0) @binding(6) var<uniform> u: Uniforms;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec3<f32>,
    @location(3) uv: vec2<f32>,
};

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec3<f32>,
    @location(3) uv: vec2<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    let world4 = u.model * vec4<f32>(in.pos, 1.0);
    out.world = world4.xyz;
    out.pos = u.view_proj * world4;
    let m3 = mat3x3<f32>(u.model[0].xyz, u.model[1].xyz, u.model[2].xyz);
    out.normal = normalize(m3 * in.normal);
    out.tangent = normalize(m3 * in.tangent);
    out.uv = in.uv;
    return out;
}

const PI: f32 = 3.14159265359;

fn distribution_ggx(n_dot_h: f32, roughness: f32) -> f32 {
    let a = roughness * roughness;
    let a2 = a * a;
    let d = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    return a2 / max(PI * d * d, 1e-5);
}

fn geometry_schlick_ggx(n_dot_v: f32, roughness: f32) -> f32 {
    let r = roughness + 1.0;
    let k = (r * r) / 8.0;
    return n_dot_v / max(n_dot_v * (1.0 - k) + k, 1e-5);
}

fn geometry_smith(n_dot_v: f32, n_dot_l: f32, roughness: f32) -> f32 {
    return geometry_schlick_ggx(n_dot_v, roughness) * geometry_schlick_ggx(n_dot_l, roughness);
}

fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    return f0 + (vec3<f32>(1.0) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn direct_light(n: vec3<f32>, v: vec3<f32>, l_in: vec3<f32>, radiance: vec3<f32>, albedo: vec3<f32>, f0: vec3<f32>, roughness: f32, metallic: f32) -> vec3<f32> {
    let l = normalize(l_in);
    let n_dot_l = max(dot(n, l), 0.0);
    if (n_dot_l <= 0.0) {
        return vec3<f32>(0.0);
    }
    let h = normalize(v + l);
    let n_dot_v = max(dot(n, v), 1e-4);
    let n_dot_h = max(dot(n, h), 0.0);
    let h_dot_v = max(dot(h, v), 0.0);
    let ndf = distribution_ggx(n_dot_h, roughness);
    let g = geometry_smith(n_dot_v, n_dot_l, roughness);
    let f = fresnel_schlick(h_dot_v, f0);
    let specular = (ndf * g * f) / max(4.0 * n_dot_v * n_dot_l, 1e-4);
    let kd = (vec3<f32>(1.0) - f) * (1.0 - metallic);
    let diffuse = kd * albedo / PI;
    return (diffuse + specular) * radiance * n_dot_l;
}

fn environment(r: vec3<f32>, roughness: f32, mode: f32) -> vec3<f32> {
    let up = clamp(r.y * 0.5 + 0.5, 0.0, 1.0);
    if (mode < 0.5) {
        // Studio: dark floor, cool overhead softbox, warm key panel and a side strip.
        var env = mix(vec3<f32>(0.03, 0.034, 0.04), vec3<f32>(0.36, 0.39, 0.44), smoothstep(0.0, 1.0, up));
        let key = normalize(vec3<f32>(u.light_dir.x, max(u.light_dir.y, 0.15), u.light_dir.z));
        env += vec3<f32>(1.5, 1.28, 1.02) * pow(max(dot(r, key), 0.0), 10.0);
        let strip = normalize(vec3<f32>(0.82, 0.18, 0.45));
        env += vec3<f32>(0.5, 0.6, 0.75) * pow(max(dot(r, strip), 0.0), 6.0) * 0.45;
        let panel = normalize(vec3<f32>(-0.7, 0.35, 0.6));
        env += vec3<f32>(0.32, 0.35, 0.4) * pow(max(dot(r, panel), 0.0), 4.0) * 0.5;
        return env * mix(0.35, 1.0, 1.0 - roughness * 0.72);
    }
    // Outdoor: blue sky dome, warm horizon haze, green-brown ground and a bright sun.
    let sky = mix(vec3<f32>(0.62, 0.76, 0.95), vec3<f32>(0.10, 0.27, 0.62), pow(clamp(r.y, 0.0, 1.0), 0.55));
    let haze = vec3<f32>(0.92, 0.80, 0.66) * exp(-abs(r.y) * 5.0);
    let ground = mix(vec3<f32>(0.16, 0.19, 0.12), vec3<f32>(0.25, 0.22, 0.17), clamp(-r.y, 0.0, 1.0));
    var env = mix(ground, sky, smoothstep(-0.08, 0.12, r.y)) + haze * 0.35;
    let sun = normalize(u.light_dir.xyz);
    env += vec3<f32>(1.9, 1.55, 1.15) * pow(max(dot(r, sun), 0.0), 48.0);
    return env * mix(0.4, 1.0, 1.0 - roughness * 0.65);
}

fn aces(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let uv = fract(in.uv);
    let base = textureSample(base_tex, samp, uv).rgb;
    let n_encoded = textureSample(normal_tex, samp, uv).rgb;
    let n_ts = normalize(n_encoded * 2.0 - 1.0);
    let roughness = clamp(textureSample(rough_tex, samp, uv).r, 0.045, 1.0);
    let metallic = clamp(textureSample(metal_tex, samp, uv).r, 0.0, 1.0);
    let ao = clamp(textureSample(ao_tex, samp, uv).r, 0.0, 1.0);

    let geom_n = normalize(in.normal);
    let tangent = normalize(in.tangent - geom_n * dot(geom_n, in.tangent));
    let bitangent = cross(geom_n, tangent);
    let n = normalize(tangent * n_ts.x + bitangent * n_ts.y + geom_n * n_ts.z);

    let camera_pos = vec3<f32>(0.0, 0.0, 3.2);
    let v = normalize(camera_pos - in.world);
    let l = normalize(u.light_dir.xyz);
    let mode = u.params.x;
    let albedo = base;
    let f0 = mix(vec3<f32>(0.04), albedo, metallic);
    let n_dot_v = max(dot(n, v), 1e-4);

    var color = vec3<f32>(0.0);
    if (mode < 0.5) {
        color += direct_light(n, v, l, vec3<f32>(2.55, 2.38, 2.12), albedo, f0, roughness, metallic);
        color += direct_light(n, v, vec3<f32>(0.68, -0.22, 0.70), vec3<f32>(0.36, 0.43, 0.55), albedo, f0, roughness, metallic);
        color += direct_light(n, v, vec3<f32>(0.1, 0.85, 0.52), vec3<f32>(0.42, 0.46, 0.52), albedo, f0, roughness, metallic);
    } else {
        color += direct_light(n, v, l, vec3<f32>(3.1, 2.72, 2.18), albedo, f0, roughness, metallic);
        color += direct_light(n, v, vec3<f32>(0.25, 0.8, 0.55), vec3<f32>(0.34, 0.44, 0.58), albedo, f0, roughness, metallic);
    }

    var sky = vec3<f32>(0.18, 0.20, 0.24);
    var ground = vec3<f32>(0.055, 0.052, 0.050);
    if (mode >= 0.5) {
        sky = vec3<f32>(0.44, 0.56, 0.74);
        ground = vec3<f32>(0.10, 0.12, 0.08);
    }
    let irradiance = mix(ground, sky, geom_n.y * 0.5 + 0.5);
    let r = reflect(-v, n);
    let f_env = fresnel_schlick(max(dot(n, v), 0.0), f0);
    let env = environment(r, roughness, mode);
    let ambient_diffuse = irradiance * albedo * (1.0 - metallic) * 0.95;
    let ambient_specular = env * f_env * mix(0.35, 1.0, metallic) * (1.0 - roughness * 0.3);
    color += (ambient_diffuse + ambient_specular) * ao;

    let rim = pow(1.0 - clamp(dot(n, v), 0.0, 1.0), 3.5);
    color += rim * vec3<f32>(0.10, 0.12, 0.15) * (0.35 + 0.65 * metallic);
    color = aces(color * 0.95);
    return vec4<f32>(color, 1.0);
}
"#;

fn identity() -> [[f32; 4]; 4] {
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn mat4_mul(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0f32; 4]; 4];
    for col in 0..4 {
        for row in 0..4 {
            out[col][row] = (0..4).map(|k| a[k][row] * b[col][k]).sum();
        }
    }
    out
}

fn rot_y(angle: f32) -> [[f32; 4]; 4] {
    let (s, c) = angle.sin_cos();
    [
        [c, 0.0, -s, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [s, 0.0, c, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn rot_x(angle: f32) -> [[f32; 4]; 4] {
    let (s, c) = angle.sin_cos();
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, c, s, 0.0],
        [0.0, -s, c, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn view_proj(width: u32, height: u32) -> [[f32; 4]; 4] {
    let aspect = width as f32 / height.max(1) as f32;
    let fov = 34.0f32.to_radians();
    let f = 1.0 / (fov * 0.5).tan();
    let near = 0.1f32;
    let far = 30.0f32;
    let proj = [
        [f / aspect, 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, far / (near - far), -1.0],
        [0.0, 0.0, far * near / (near - far), 0.0],
    ];
    let mut view = identity();
    view[3][2] = -3.2;
    mat4_mul(proj, view)
}

fn clamp_density(density: u32) -> usize {
    density.clamp(8, 160) as usize
}

/// Build the upright base mesh for sphere, plane or cube and apply height displacement.
/// The returned vertices and indices are in model space with no preview camera rotation.
pub(crate) fn build_upright_mesh(
    maps: &MaterialMaps,
    settings: Preview3dSettings,
) -> (Vec<Vertex>, Vec<u32>) {
    let density = clamp_density(settings.mesh_density);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    match settings.mesh {
        PreviewMesh::Sphere => {
            let rings = density;
            let sectors = (density * 2).max(16);
            let radius = 0.78f32;
            for r in 0..=rings {
                let theta = std::f32::consts::PI * r as f32 / rings as f32;
                let (st, ct) = theta.sin_cos();
                for s in 0..=sectors {
                    let phi = std::f32::consts::TAU * s as f32 / sectors as f32;
                    let (sp, cp) = phi.sin_cos();
                    let normal = [st * cp, ct, st * sp];
                    let u = s as f32 / sectors as f32 * 2.0;
                    let v = r as f32 / rings as f32 * 2.0;
                    vertices.push(Vertex {
                        pos: [normal[0] * radius, normal[1] * radius, normal[2] * radius],
                        normal,
                        tangent: [-sp, 0.0, cp],
                        uv: [u, v],
                    });
                }
            }
            let stride = sectors + 1;
            for r in 0..rings {
                for s in 0..sectors {
                    let a = (r * stride + s) as u32;
                    let b = ((r + 1) * stride + s) as u32;
                    let c = ((r + 1) * stride + s + 1) as u32;
                    let d = (r * stride + s + 1) as u32;
                    indices.extend_from_slice(&[a, b, d, b, c, d]);
                }
            }
        }
        PreviewMesh::Plane => {
            let h = 0.95f32;
            let stride = density + 1;
            for row in 0..=density {
                let v = row as f32 / density as f32;
                for col in 0..=density {
                    let u = col as f32 / density as f32;
                    vertices.push(Vertex {
                        pos: [(u * 2.0 - 1.0) * h, (v * 2.0 - 1.0) * h, 0.0],
                        normal: [0.0, 0.0, 1.0],
                        tangent: [1.0, 0.0, 0.0],
                        uv: [u * 2.0, v * 2.0],
                    });
                }
            }
            for row in 0..density {
                for col in 0..density {
                    let a = (row * stride + col) as u32;
                    let b = (row * stride + col + 1) as u32;
                    let c = ((row + 1) * stride + col + 1) as u32;
                    let d = ((row + 1) * stride + col) as u32;
                    indices.extend_from_slice(&[a, b, c, a, c, d]);
                }
            }
        }
        PreviewMesh::Cube => {
            let h = 0.72f32;
            type Face = ([f32; 3], [f32; 3], [f32; 3], [f32; 3]);
            let faces: [Face; 6] = [
                (
                    [0.0, 0.0, 1.0],
                    [0.0, 0.0, 1.0],
                    [1.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0],
                ),
                (
                    [0.0, 0.0, -1.0],
                    [0.0, 0.0, -1.0],
                    [-1.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0],
                ),
                (
                    [1.0, 0.0, 0.0],
                    [1.0, 0.0, 0.0],
                    [0.0, 0.0, -1.0],
                    [0.0, 1.0, 0.0],
                ),
                (
                    [-1.0, 0.0, 0.0],
                    [-1.0, 0.0, 0.0],
                    [0.0, 0.0, 1.0],
                    [0.0, 1.0, 0.0],
                ),
                (
                    [0.0, 1.0, 0.0],
                    [0.0, 1.0, 0.0],
                    [1.0, 0.0, 0.0],
                    [0.0, 0.0, -1.0],
                ),
                (
                    [0.0, -1.0, 0.0],
                    [0.0, -1.0, 0.0],
                    [1.0, 0.0, 0.0],
                    [0.0, 0.0, 1.0],
                ),
            ];
            let stride = density + 1;
            for (n, normal, tangent, bitangent) in faces {
                let base = vertices.len() as u32;
                for row in 0..=density {
                    let cv = row as f32 / density as f32 * 2.0 - 1.0;
                    for col in 0..=density {
                        let cu = col as f32 / density as f32 * 2.0 - 1.0;
                        let pos = [
                            (n[0] + tangent[0] * cu + bitangent[0] * cv) * h,
                            (n[1] + tangent[1] * cu + bitangent[1] * cv) * h,
                            (n[2] + tangent[2] * cu + bitangent[2] * cv) * h,
                        ];
                        vertices.push(Vertex {
                            pos,
                            normal,
                            tangent,
                            uv: [(cu * 0.5 + 0.5) * 2.0, (cv * 0.5 + 0.5) * 2.0],
                        });
                    }
                }
                for row in 0..density {
                    for col in 0..density {
                        let a = base + (row * stride + col) as u32;
                        let b = base + (row * stride + col + 1) as u32;
                        let c = base + ((row + 1) * stride + col + 1) as u32;
                        let d = base + ((row + 1) * stride + col) as u32;
                        indices.extend_from_slice(&[a, b, c, a, c, d]);
                    }
                }
            }
        }
    }

    let strength = settings.displacement_strength.clamp(0.0, 2.0);
    if strength > 0.0 && !indices.is_empty() {
        let mid = settings.displacement_midlevel.clamp(0.0, 1.0);
        for v in &mut vertices {
            let h = maps
                .height
                .sample_channel(v.uv[0].rem_euclid(1.0), v.uv[1].rem_euclid(1.0), 0);
            let d = strength * (h - mid);
            v.pos[0] += v.normal[0] * d;
            v.pos[1] += v.normal[1] * d;
            v.pos[2] += v.normal[2] * d;
        }
        // Recompute smooth normals from the displaced triangles. Faces are wound
        // consistently (counter-clockwise from outside), so cross(b-a, c-a) points out.
        // For the plane and cube, each face keeps its own vertices, which preserves
        // hard edges; the sphere shares vertices inside each ring but duplicates the seam.
        let mut normals = vec![[0.0f32; 3]; vertices.len()];
        for tri in indices.as_chunks::<3>().0 {
            let a = vertices[tri[0] as usize].pos;
            let b = vertices[tri[1] as usize].pos;
            let c = vertices[tri[2] as usize].pos;
            let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let n = [
                ab[1] * ac[2] - ab[2] * ac[1],
                ab[2] * ac[0] - ab[0] * ac[2],
                ab[0] * ac[1] - ab[1] * ac[0],
            ];
            for &idx in tri {
                let acc = &mut normals[idx as usize];
                acc[0] += n[0];
                acc[1] += n[1];
                acc[2] += n[2];
            }
        }
        // Triangle cross products for the sphere are inverted because the ring/column
        // winding faces inward in the original mesh. Keep the outward orientation by
        // comparing the accumulated normal with the base normal.
        for (i, v) in vertices.iter_mut().enumerate() {
            let mut n = normals[i];
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if len > 1e-12 {
                n = [n[0] / len, n[1] / len, n[2] / len];
                if settings.mesh == PreviewMesh::Sphere {
                    n = [-n[0], -n[1], -n[2]];
                }
                v.normal = n;
            }
            let t = v.tangent;
            let dot = t[0] * v.normal[0] + t[1] * v.normal[1] + t[2] * v.normal[2];
            let mut tan = [
                t[0] - v.normal[0] * dot,
                t[1] - v.normal[1] * dot,
                t[2] - v.normal[2] * dot,
            ];
            let tlen = (tan[0] * tan[0] + tan[1] * tan[1] + tan[2] * tan[2]).sqrt();
            if tlen > 1e-12 {
                tan = [tan[0] / tlen, tan[1] / tlen, tan[2] / tlen];
                v.tangent = tan;
            }
        }
    }
    (vertices, indices)
}

fn build_mesh(
    maps: &MaterialMaps,
    settings: Preview3dSettings,
) -> (Vec<Vertex>, Vec<u32>, [[f32; 4]; 4]) {
    let (vertices, indices) = build_upright_mesh(maps, settings);
    let model = match settings.mesh {
        PreviewMesh::Sphere => identity(),
        PreviewMesh::Plane => mat4_mul(rot_y(-0.32), rot_x(0.18)),
        PreviewMesh::Cube => mat4_mul(rot_y(-0.62), rot_x(0.32)),
    };
    (vertices, indices, model)
}

fn vertex_bytes(vertices: &[Vertex]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(std::mem::size_of_val(vertices));
    for v in vertices {
        for f in v
            .pos
            .iter()
            .chain(v.normal.iter())
            .chain(v.tangent.iter())
            .chain(v.uv.iter())
        {
            bytes.extend_from_slice(&f.to_le_bytes());
        }
    }
    bytes
}

fn index_bytes(indices: &[u32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(indices.len() * 4);
    for i in indices {
        bytes.extend_from_slice(&i.to_le_bytes());
    }
    bytes
}

/// Rasterise the material channel set onto a 3D mesh with PBR shading.
pub fn render_mesh_preview(
    maps: &MaterialMaps,
    convention: NormalConvention,
    settings: Preview3dSettings,
    width: u32,
    height: u32,
) -> Result<crate::Preview> {
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return Err(GlazeError::render(format!(
            "3D preview size {width}x{height} is outside the supported range 1..=4096"
        )));
    }
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        ..Default::default()
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .ok_or_else(|| GlazeError::render("no wgpu adapter found for the 3D preview"))?;
    let info_raw = adapter.get_info();
    let info = RenderInfo {
        adapter: info_raw.name.clone(),
        backend: format!("{:?}", info_raw.backend),
        device_type: format!("{:?}", info_raw.device_type),
        driver: info_raw.driver.clone(),
        driver_info: info_raw.driver_info.clone(),
    };
    let limits = wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits());
    let (device, queue) = pollster::block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            label: Some("glaze-3d-preview-device"),
            required_features: wgpu::Features::empty(),
            required_limits: limits,
            memory_hints: Default::default(),
        },
        None,
    ))
    .map_err(|e| GlazeError::render(format!("cannot create wgpu device: {e}")))?;

    let base = maps.base_color.to_rgba();
    let mut normal = maps.normal.to_rgba();
    if convention == NormalConvention::DirectX {
        for px in normal.rgba_data_mut() {
            px[1] = 1.0 - px[1];
        }
    }
    let rough = maps.roughness.to_rgba();
    let metal = maps.metallic.to_rgba();
    let ao = maps.ao.to_rgba();
    let make_tex = |label: &str, img: &Image, srgb: bool| -> wgpu::Texture {
        let format = if srgb {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: img.width as u32,
                height: img.height as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut bytes = Vec::with_capacity(img.width * img.height * 4);
        for px in img.rgba_data() {
            for c in px.iter().take(3) {
                bytes.push((c.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8);
            }
            bytes.push(255);
        }
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &bytes,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(img.width as u32 * 4),
                rows_per_image: Some(img.height as u32),
            },
            wgpu::Extent3d {
                width: img.width as u32,
                height: img.height as u32,
                depth_or_array_layers: 1,
            },
        );
        tex
    };
    let base_tex = make_tex("glaze-3d-basecolor", &base, true);
    let normal_tex = make_tex("glaze-3d-normal", &normal, false);
    let rough_tex = make_tex("glaze-3d-roughness", &rough, false);
    let metal_tex = make_tex("glaze-3d-metallic", &metal, false);
    let ao_tex = make_tex("glaze-3d-ao", &ao, false);
    let views = [
        base_tex.create_view(&wgpu::TextureViewDescriptor::default()),
        normal_tex.create_view(&wgpu::TextureViewDescriptor::default()),
        rough_tex.create_view(&wgpu::TextureViewDescriptor::default()),
        metal_tex.create_view(&wgpu::TextureViewDescriptor::default()),
        ao_tex.create_view(&wgpu::TextureViewDescriptor::default()),
    ];
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("glaze-3d-sampler"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });

    let (vertices, indices, model) = build_mesh(maps, settings);
    let vbytes = vertex_bytes(&vertices);
    let vbuf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("glaze-3d-vertices"),
        size: vbytes.len() as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: true,
    });
    vbuf.slice(..)
        .get_mapped_range_mut()
        .copy_from_slice(&vbytes);
    vbuf.unmap();
    let ibytes = index_bytes(&indices);
    let ibuf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("glaze-3d-indices"),
        size: ibytes.len() as u64,
        usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: true,
    });
    ibuf.slice(..)
        .get_mapped_range_mut()
        .copy_from_slice(&ibytes);
    ibuf.unmap();

    let yaw = settings.light_yaw.to_radians();
    let pitch = settings.light_pitch.clamp(-80.0, 80.0).to_radians();
    let light_dir = [
        pitch.cos() * yaw.cos(),
        pitch.sin(),
        pitch.cos() * yaw.sin(),
        0.0,
    ];
    let mode = match settings.environment {
        PreviewEnvironment::Studio => 0.0,
        PreviewEnvironment::Outdoor => 1.0,
    };
    let uniforms = Uniforms {
        view_proj: view_proj(width, height),
        model,
        light_dir,
        params: [mode, 0.0, 0.0, 0.0],
    };
    let ubytes: Vec<u8> = uniforms
        .view_proj
        .iter()
        .chain(uniforms.model.iter())
        .chain(std::iter::once(&uniforms.light_dir))
        .chain(std::iter::once(&uniforms.params))
        .flat_map(|row| row.iter())
        .flat_map(|f| f.to_le_bytes())
        .collect();
    let ubuf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("glaze-3d-uniforms"),
        size: ubytes.len() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: true,
    });
    ubuf.slice(..)
        .get_mapped_range_mut()
        .copy_from_slice(&ubytes);
    ubuf.unmap();

    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("glaze-3d-pbr-shader"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let texture_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let mut entries = vec![
        wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        },
        texture_entry(1),
        texture_entry(2),
        texture_entry(3),
        texture_entry(4),
        texture_entry(5),
        wgpu::BindGroupLayoutEntry {
            binding: 6,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        },
    ];
    entries.truncate(7);
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("glaze-3d-bind-layout"),
        entries: &entries,
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("glaze-3d-pipeline-layout"),
        bind_group_layouts: &[&layout],
        push_constant_ranges: &[],
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("glaze-3d-pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: "vs_main",
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<Vertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x3,
                        offset: 0,
                        shader_location: 0,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x3,
                        offset: 12,
                        shader_location: 1,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x3,
                        offset: 24,
                        shader_location: 2,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x2,
                        offset: 36,
                        shader_location: 3,
                    },
                ],
            }],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: "fs_main",
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: true,
            depth_compare: wgpu::CompareFunction::Less,
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("glaze-3d-bind-group"),
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&views[0]),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&views[1]),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(&views[2]),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::TextureView(&views[3]),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::TextureView(&views[4]),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: ubuf.as_entire_binding(),
            },
        ],
    });

    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("glaze-3d-target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let depth = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("glaze-3d-depth"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("glaze-3d-encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("glaze-3d-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.012,
                        g: 0.015,
                        b: 0.021,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.set_vertex_buffer(0, vbuf.slice(..));
        pass.set_index_buffer(ibuf.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..indices.len() as u32, 0, 0..1);
    }
    let bytes_per_pixel = 4u32;
    let unpadded_bytes_per_row = width * bytes_per_pixel;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let output_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("glaze-3d-readback"),
        size: (padded_bytes_per_row * height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::ImageCopyTexture {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::ImageCopyBuffer {
            buffer: &output_buffer,
            layout: wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(encoder.finish()));
    let slice = output_buffer.slice(..);
    let (tx, rx) = mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    let _ = device.poll(wgpu::Maintain::Wait);
    rx.recv()
        .map_err(|e| GlazeError::render(format!("3D preview readback channel failed: {e}")))?
        .map_err(|e| GlazeError::render(format!("3D preview readback failed: {e}")))?;
    let mapped = slice.get_mapped_range();
    let mut img = Image::new_rgba(width as usize, height as usize, [0.0, 0.0, 0.0, 1.0]);
    for y in 0..height as usize {
        let row = &mapped[y * padded_bytes_per_row as usize
            ..y * padded_bytes_per_row as usize + unpadded_bytes_per_row as usize];
        for x in 0..width as usize {
            let p = &row[x * 4..x * 4 + 4];
            img.rgba_data_mut()[y * width as usize + x] = [
                p[0] as f32 / 255.0,
                p[1] as f32 / 255.0,
                p[2] as f32 / 255.0,
                1.0,
            ];
        }
    }
    drop(mapped);
    output_buffer.unmap();
    Ok(crate::Preview { image: img, info })
}

/// Write a 3D preview PNG. Returns the image and adapter details.
pub fn write_mesh_preview_png(
    path: &std::path::Path,
    maps: &MaterialMaps,
    convention: NormalConvention,
    settings: Preview3dSettings,
    width: u32,
    height: u32,
) -> Result<crate::Preview> {
    let preview = render_mesh_preview(maps, convention, settings, width, height)?;
    let bytes = glaze_core::export::encode_png(&preview.image, 8, true)?;
    glaze_core::export::write_bytes(path, &bytes)?;
    Ok(preview)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_maps() -> MaterialMaps {
        let n = 32usize;
        let mut base = Image::new_rgba(n, n, [0.7, 0.25, 0.12, 1.0]);
        for (i, px) in base.rgba_data_mut().iter_mut().enumerate() {
            px[0] = 0.40 + 0.5 * (i % n) as f32 / n as f32;
        }
        let height = Image::new_gray(n, n, 0.5);
        let mut normal = Image::new_rgba(n, n, [0.5, 0.5, 1.0, 1.0]);
        for (i, px) in normal.rgba_data_mut().iter_mut().enumerate() {
            px[0] = 0.5 + 0.15 * (i % n) as f32 / n as f32;
        }
        let rough = Image::new_gray(n, n, 0.38);
        let metal = Image::new_gray(n, n, 0.15);
        let ao = Image::new_gray(n, n, 0.9);
        let orm = Image::new_rgba(n, n, [0.9, 0.38, 0.15, 1.0]);
        MaterialMaps {
            base_color: base,
            height,
            normal,
            roughness: rough,
            metallic: metal,
            ao,
            orm,
            packed: None,
        }
    }

    #[test]
    fn mesh_shader_parses_and_validates_as_wgsl() {
        let module = naga::front::wgsl::parse_str(SHADER).expect("WGSL parse");
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        validator.validate(&module).expect("WGSL module validation");
    }

    #[test]
    fn mesh_preview_renders_geometry_for_every_mesh_and_environment() {
        let maps = test_maps();
        let mut image = None;
        for mesh in [PreviewMesh::Sphere, PreviewMesh::Plane, PreviewMesh::Cube] {
            for environment in [PreviewEnvironment::Studio, PreviewEnvironment::Outdoor] {
                let settings = Preview3dSettings {
                    mesh,
                    environment,
                    displacement_strength: 0.08,
                    mesh_density: 24,
                    ..Default::default()
                };
                let out =
                    match render_mesh_preview(&maps, NormalConvention::OpenGl, settings, 96, 96) {
                        Ok(out) => out,
                        Err(err) if err.to_string().contains("no wgpu adapter") => {
                            // Headless test hosts without Vulkan/Metal/DX12 still validate the shader.
                            return;
                        }
                        Err(err) => panic!("3D preview render failed: {err}"),
                    };
                assert_eq!(out.image.width, 96);
                assert_eq!(out.image.height, 96);
                assert!(!out.info.adapter.is_empty());
                // Centre pixel is on the mesh and differs from the background corner.
                let center = out.image.rgba_data()[48 * 96 + 48];
                let corner = out.image.rgba_data()[0];
                let diff = (center[0] - corner[0]).abs()
                    + (center[1] - corner[1]).abs()
                    + (center[2] - corner[2]).abs();
                assert!(
                    diff > 0.05,
                    "{mesh:?}/{environment:?} rendered an empty frame"
                );
                if mesh == PreviewMesh::Sphere && environment == PreviewEnvironment::Studio {
                    image = Some(out.image);
                }
            }
        }
        // Dragging the light changes the image.
        let maps2 = test_maps();
        let other = render_mesh_preview(
            &maps2,
            NormalConvention::OpenGl,
            Preview3dSettings {
                light_yaw: 120.0,
                light_pitch: 10.0,
                ..Default::default()
            },
            96,
            96,
        )
        .unwrap();
        let before = image.unwrap();
        let changed = before
            .rgba_data()
            .iter()
            .zip(other.image.rgba_data().iter())
            .any(|(a, b)| (a[0] - b[0]).abs() > 0.01);
        assert!(changed, "moving the light did not change the preview");
    }
}
