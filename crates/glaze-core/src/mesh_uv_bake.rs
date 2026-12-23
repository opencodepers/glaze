//! Bake the five standard PBR maps into an OBJ mesh UV layout (v2.5.0).
//!
//! The baker rasterises an OBJ mesh's UV triangles into a square atlas and
//! samples the evaluated material maps at each covered texel: `basecolor`,
//! `normal`, `roughness`, `metalness` and `ao`. Texture coordinates follow the
//! OBJ convention (`vt` v = 0 at the bottom), so image row `y` samples at
//! `v = 1 - (y + 0.5) / size`. Padding pixels around UV islands are filled by
//! iterative island dilation so seams do not sample background colours, and the
//! report records the measured coverage.
//!
//! Normal maps are written in the mesh's per-face tangent frame: for every UV
//! triangle the tangent `T = normalize(dP/du)` and bitangent `B = normalize(dP/dv)`
//! come from the triangle's position and UV derivatives, `N` is the geometric
//! face normal from the winding, and the orthonormal frame is `(T, cross(N, T), N)`.
//! A material normal `n = (2r-1, 2g-1, 2b-1)` perturbs the face normal as
//! `P = normalize(n.x * T + n.y * B_uv + n.z * N)` and is re-encoded in the
//! right-handed frame as `(P·T, P·B, P·N) * 0.5 + 0.5`. Unmirrored UV islands keep
//! the material normal; mirrored UV islands (negative UV determinant) flip green.
//!
//! An optional low-poly cage OBJ adds a simple high-to-low projection: the cage
//! UV layout is rasterised, a ray starts at each cage surface point offset by
//! `cage_offset` along the cage face normal and travels inward (`-N`), the nearest
//! hit on the target `mesh` OBJ selects the material UV and tangent frame, and
//! misses count toward the coverage report. FBX is not supported (OBJ only).

use crate::error::{GlazeError, Result};
use crate::eval::MaterialMaps;
use crate::export::{fnv1a64, write_bytes};
use crate::image::Image;
use crate::interchange::{encode_raster, image_to_raster, ImageFormat, MapEncoding};
use crate::mesh_bake::ImportedMesh;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Instant;

/// Canonical baked map names. `metalness` is the exported name of the core
/// `metallic` map.
pub const MESH_BAKE_MAPS: [&str; 5] = ["basecolor", "normal", "roughness", "metalness", "ao"];

/// Suggested atlas sizes in pixels (any size in 64..=2048 is accepted).
pub const MESH_BAKE_SIZES: [usize; 4] = [256, 512, 1024, 2048];

/// Request for one bake-to-mesh-UVs job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeshUvBakeRequest {
    /// Square atlas size in pixels (64..=2048).
    pub size: usize,
    /// Padding pixels around UV islands (0..=32).
    pub padding: u32,
    /// Output image format: `Png8`, `Png16` or `ExrHalf`.
    pub format: ImageFormat,
    /// Ray start offset along the cage normal in mesh units (0..=10).
    pub cage_offset: f32,
}

impl Default for MeshUvBakeRequest {
    fn default() -> Self {
        Self {
            size: 1024,
            padding: 4,
            format: ImageFormat::Png8,
            cage_offset: 0.05,
        }
    }
}

impl MeshUvBakeRequest {
    /// Validate the request parameters and format.
    pub fn validate(&self) -> Result<()> {
        validate_mesh_bake_params(self.size, self.padding, self.cage_offset)?;
        if !matches!(
            self.format,
            ImageFormat::Png8 | ImageFormat::Png16 | ImageFormat::ExrHalf
        ) {
            return Err(GlazeError::validation(format!(
                "mesh UV bake format must be png8, png16 or exr-half, got {}",
                self.format.as_str()
            )));
        }
        Ok(())
    }
}

/// Validate size, padding and cage offset.
pub fn validate_mesh_bake_params(size: usize, padding: u32, cage_offset: f32) -> Result<()> {
    if !(64..=2048).contains(&size) {
        return Err(GlazeError::validation(format!(
            "mesh UV bake size must be in 64..=2048, got {size}"
        )));
    }
    if padding > 32 {
        return Err(GlazeError::validation(format!(
            "mesh UV bake padding must be in 0..=32, got {padding}"
        )));
    }
    if !cage_offset.is_finite() || !(0.0..=10.0).contains(&cage_offset) {
        return Err(GlazeError::validation(format!(
            "cage offset must be a finite number in 0..=10, got {cage_offset}"
        )));
    }
    Ok(())
}

/// One file written by a mesh UV bake.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeshUvBakeFile {
    pub map: String,
    pub file: String,
    pub format: String,
    pub channels: String,
    pub color_space: String,
    pub width: usize,
    pub height: usize,
    pub bytes: u64,
    pub fnv1a64: String,
}

/// Result of one bake-to-mesh-UVs job, also written as `mesh-bake.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeshUvBakeReport {
    pub format: String,
    pub version: u32,
    pub mesh: String,
    pub cage: Option<String>,
    pub cage_offset: f32,
    /// `mesh` for direct UV sampling or `cage` for high-to-low cage projection.
    pub layout: String,
    pub size: usize,
    pub padding: u32,
    pub triangles: usize,
    pub cage_triangles: usize,
    pub rasterised_pixels: usize,
    pub dilated_pixels: usize,
    pub coverage: f32,
    pub coverage_percent: f32,
    pub cage_hits: usize,
    pub cage_misses: usize,
    pub eval_ms: f64,
    pub raster_ms: f64,
    pub encode_ms: f64,
    pub total_ms: f64,
    pub tangent_mode: String,
    pub maps: Vec<String>,
    pub files: Vec<MeshUvBakeFile>,
    pub manifest_bytes: u64,
    pub output_bytes: u64,
}

/// Bake result: report plus the baked basecolor atlas for previews.
#[derive(Debug, Clone)]
pub struct MeshUvBakeOutput {
    pub report: MeshUvBakeReport,
    pub preview: Image,
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn normalize(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-20 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 0.0, 1.0]
    }
}

/// Orthonormal-ish per-face tangent frame from a triangle's positions and UVs.
struct FaceFrame {
    /// Tangent along +u in UV space.
    t: [f32; 3],
    /// Raw bitangent direction of increasing v (may be opposite to `b_ortho`).
    b_uv: [f32; 3],
    /// Right-handed orthonormal bitangent `cross(n, t)`.
    b_ortho: [f32; 3],
    /// Geometric face normal from the winding.
    n: [f32; 3],
}

fn face_frame(
    p0: [f32; 3],
    p1: [f32; 3],
    p2: [f32; 3],
    uv0: [f32; 2],
    uv1: [f32; 2],
    uv2: [f32; 2],
) -> FaceFrame {
    let e1 = sub(p1, p0);
    let e2 = sub(p2, p0);
    let mut n = normalize(cross(e1, e2));
    let d1 = [uv1[0] - uv0[0], uv1[1] - uv0[1]];
    let d2 = [uv2[0] - uv0[0], uv2[1] - uv0[1]];
    let det = d1[0] * d2[1] - d2[0] * d1[1];
    let (mut t, mut b_uv) = if det.abs() < 1e-20 {
        let up = if n[1].abs() < 0.999 {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        (normalize(cross(up, n)), normalize(cross(n, cross(up, n))))
    } else {
        let inv = 1.0 / det;
        let t = [
            (e1[0] * d2[1] - e2[0] * d1[1]) * inv,
            (e1[1] * d2[1] - e2[1] * d1[1]) * inv,
            (e1[2] * d2[1] - e2[2] * d1[1]) * inv,
        ];
        let b = [
            (e2[0] * d1[0] - e1[0] * d2[0]) * inv,
            (e2[1] * d1[0] - e1[1] * d2[0]) * inv,
            (e2[2] * d1[0] - e1[2] * d2[0]) * inv,
        ];
        (normalize(t), normalize(b))
    };
    if t[0] * t[0] + t[1] * t[1] + t[2] * t[2] < 1e-12 {
        let up = if n[1].abs() < 0.999 {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        t = normalize(cross(up, n));
    }
    if b_uv[0] * b_uv[0] + b_uv[1] * b_uv[1] + b_uv[2] * b_uv[2] < 1e-12 {
        b_uv = normalize(cross(n, t));
    }
    let _ = &mut n;
    let b_ortho = cross(n, t);
    FaceFrame {
        t,
        b_uv,
        b_ortho,
        n,
    }
}

#[derive(Clone, Copy)]
struct SamplePoint {
    /// Material map sampling coordinate (wrapped bilinear).
    uv: [f32; 2],
    frame: FaceFrame,
}

impl Clone for FaceFrame {
    fn clone(&self) -> Self {
        Self {
            t: self.t,
            b_uv: self.b_uv,
            b_ortho: self.b_ortho,
            n: self.n,
        }
    }
}
impl Copy for FaceFrame {}

/// Nearest ray/triangle hit with barycentric weights of the hit point.
fn ray_tri(
    origin: [f32; 3],
    dir: [f32; 3],
    a: [f32; 3],
    b: [f32; 3],
    c: [f32; 3],
) -> Option<(f32, f32, f32, f32)> {
    let e1 = sub(b, a);
    let e2 = sub(c, a);
    let pvec = cross(dir, e2);
    let det = dot(e1, pvec);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let tvec = sub(origin, a);
    let u = dot(tvec, pvec) * inv;
    if u < -1e-6 || u > 1.0 + 1e-6 {
        return None;
    }
    let qvec = cross(tvec, e1);
    let v = dot(dir, qvec) * inv;
    if v < -1e-6 || u + v > 1.0 + 1e-6 {
        return None;
    }
    let t = dot(e2, qvec) * inv;
    if t > 1e-6 && t < 1.0e6 {
        Some((t, u, v, t))
    } else {
        None
    }
}

fn barycentric(uv0: [f32; 2], uv1: [f32; 2], uv2: [f32; 2], u: f32, v: f32) -> Option<(f32, f32, f32)> {
    let denom = (uv1[1] - uv2[1]) * (uv0[0] - uv2[0]) + (uv2[0] - uv1[0]) * (uv0[1] - uv2[1]);
    if denom.abs() < 1e-14 {
        return None;
    }
    let inv = 1.0 / denom;
    let w0 = ((uv1[1] - uv2[1]) * (u - uv2[0]) + (uv2[0] - uv1[0]) * (v - uv2[1])) * inv;
    let w1 = ((uv2[1] - uv0[1]) * (u - uv2[0]) + (uv0[0] - uv2[0]) * (v - uv2[1])) * inv;
    let w2 = 1.0 - w0 - w1;
    if w0 >= -1e-5 && w1 >= -1e-5 && w2 >= -1e-5 {
        Some((w0, w1, w2))
    } else {
        None
    }
}

fn check_uv(mesh: &ImportedMesh, what: &str) -> Result<()> {
    if mesh.indices.is_empty() || !mesh.indices.len().is_multiple_of(3) {
        return Err(GlazeError::validation(format!(
            "{what} has no complete triangles for UV baking"
        )));
    }
    if mesh.uvs.len() != mesh.positions.len() {
        return Err(GlazeError::validation(format!(
            "{what} UV count ({}) does not match vertex count ({})",
            mesh.uvs.len(),
            mesh.positions.len()
        )));
    }
    Ok(())
}

/// Rasterise the target mesh UV layout directly (no cage).
fn rasterise_mesh(mesh: &ImportedMesh, size: usize) -> (Vec<Option<SamplePoint>>, usize) {
    let mut pixels: Vec<Option<SamplePoint>> = vec![None; size * size];
    let size_f = size as f32;
    let mut covered = 0usize;
    for tri in mesh.indices.as_chunks::<3>().0 {
        let i0 = tri[0] as usize;
        let i1 = tri[1] as usize;
        let i2 = tri[2] as usize;
        let uv0 = mesh.uvs[i0];
        let uv1 = mesh.uvs[i1];
        let uv2 = mesh.uvs[i2];
        let frame = face_frame(
            mesh.positions[i0],
            mesh.positions[i1],
            mesh.positions[i2],
            uv0,
            uv1,
            uv2,
        );
        let min_u = uv0[0].min(uv1[0]).min(uv2[0]).floor() as i32 - 1;
        let max_u = uv0[0].max(uv1[0]).max(uv2[0]).ceil() as i32 + 1;
        let min_v = uv0[1].min(uv1[1]).min(uv2[1]).floor() as i32 - 1;
        let max_v = uv0[1].max(uv1[1]).max(uv2[1]).ceil() as i32 + 1;
        let px0 = (min_u * size as i32).max(0);
        let px1 = (max_u * size as i32).min(size as i32 - 1);
        let py0 = (min_v * size as i32).max(0);
        let py1 = (max_v * size as i32).min(size as i32 - 1);
        if px0 > px1 || py0 > py1 {
            continue;
        }
        for py in py0..=py1 {
            let v = 1.0 - (py as f32 + 0.5) / size_f;
            for px in px0..=px1 {
                let u = (px as f32 + 0.5) / size_f;
                if let Some(_w) = barycentric(uv0, uv1, uv2, u, v) {
                    let idx = py as usize * size + px as usize;
                    if pixels[idx].is_none() {
                        covered += 1;
                    }
                    pixels[idx] = Some(SamplePoint {
                        uv: [u.rem_euclid(1.0), v.rem_euclid(1.0)],
                        frame,
                    });
                }
            }
        }
    }
    (pixels, covered)
}

/// Rasterise a low-poly cage and project each covered texel onto the target mesh.
fn rasterise_cage(
    mesh: &ImportedMesh,
    cage: &ImportedMesh,
    size: usize,
    offset: f32,
) -> (Vec<Option<SamplePoint>>, usize, usize) {
    let mut pixels: Vec<Option<SamplePoint>> = vec![None; size * size];
    let size_f = size as f32;
    let mut hits = 0usize;
    let mut misses = 0usize;
    for tri in cage.indices.as_chunks::<3>().0 {
        let c0 = tri[0] as usize;
        let c1 = tri[1] as usize;
        let c2 = tri[2] as usize;
        let cuv0 = cage.uvs[c0];
        let cuv1 = cage.uvs[c1];
        let cuv2 = cage.uvs[c2];
        let cp0 = cage.positions[c0];
        let cp1 = cage.positions[c1];
        let cp2 = cage.positions[c2];
        let cn = normalize(cross(sub(cp1, cp0), sub(cp2, cp0)));
        let min_u = cuv0[0].min(cuv1[0]).min(cuv2[0]).floor() as i32 - 1;
        let max_u = cuv0[0].max(cuv1[0]).max(cuv2[0]).ceil() as i32 + 1;
        let min_v = cuv0[1].min(cuv1[1]).min(cuv2[1]).floor() as i32 - 1;
        let max_v = cuv0[1].max(cuv1[1]).max(cuv2[1]).ceil() as i32 + 1;
        let px0 = (min_u * size as i32).max(0);
        let px1 = (max_u * size as i32).min(size as i32 - 1);
        let py0 = (min_v * size as i32).max(0);
        let py1 = (max_v * size as i32).min(size as i32 - 1);
        if px0 > px1 || py0 > py1 {
            continue;
        }
        for py in py0..=py1 {
            let v = 1.0 - (py as f32 + 0.5) / size_f;
            for px in px0..=px1 {
                let u = (px as f32 + 0.5) / size_f;
                let Some((w0, w1, w2)) = barycentric(cuv0, cuv1, cuv2, u, v) else {
                    continue;
                };
                let pc = [
                    cp0[0] * w0 + cp1[0] * w1 + cp2[0] * w2,
                    cp0[1] * w0 + cp1[1] * w1 + cp2[1] * w2,
                    cp0[2] * w0 + cp1[2] * w1 + cp2[2] * w2,
                ];
                let origin = [
                    pc[0] + cn[0] * offset,
                    pc[1] + cn[1] * offset,
                    pc[2] + cn[2] * offset,
                ];
                let dir = [-cn[0], -cn[1], -cn[2]];
                let mut best: Option<(f32, usize, f32, f32, f32)> = None;
                for (ti, ttri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
                    let a = mesh.positions[ttri[0] as usize];
                    let b = mesh.positions[ttri[1] as usize];
                    let c = mesh.positions[ttri[2] as usize];
                    if let Some((t, hu, hv, _)) = ray_tri(origin, dir, a, b, c) {
                        if best.map(|(bt, ..)| t < bt).unwrap_or(true) {
                            best = Some((t, ti, hu, hv, 0.0));
                        }
                    }
                }
                let idx = py as usize * size + px as usize;
                match best {
                    Some((_t, ti, hu, hv, _)) => {
                        let ttri = &mesh.indices.as_chunks::<3>().0[ti];
                        let i0 = ttri[0] as usize;
                        let i1 = ttri[1] as usize;
                        let i2 = ttri[2] as usize;
                        let w = [1.0 - hu - hv, hu, hv];
                        let uv = [
                            mesh.uvs[i0][0] * w[0] + mesh.uvs[i1][0] * w[1] + mesh.uvs[i2][0] * w[2],
                            mesh.uvs[i0][1] * w[0] + mesh.uvs[i1][1] * w[1] + mesh.uvs[i2][1] * w[2],
                        ];
                        let frame = face_frame(
                            mesh.positions[i0],
                            mesh.positions[i1],
                            mesh.positions[i2],
                            mesh.uvs[i0],
                            mesh.uvs[i1],
                            mesh.uvs[i2],
                        );
                        if pixels[idx].is_none() {
                            hits += 1;
                        }
                        pixels[idx] = Some(SamplePoint {
                            uv: [uv[0].rem_euclid(1.0), uv[1].rem_euclid(1.0)],
                            frame,
                        });
                    }
                    None => {
                        misses += 1;
                    }
                }
            }
        }
    }
    (pixels, hits, misses)
}

/// Iterative 8-neighbour island dilation: returns the source covered pixel for
/// every pixel (itself when covered) and the count of pixels filled by dilation.
fn dilate(pixels: &[Option<SamplePoint>], size: usize, padding: u32) -> (Vec<Option<usize>>, usize) {
    let mut source: Vec<Option<usize>> = (0..size * size)
        .map(|i| if pixels[i].is_some() { Some(i) } else { None })
        .collect();
    let mut filled = 0usize;
    for _ in 0..padding {
        let prev = source.clone();
        let mut changed = false;
        for y in 0..size {
            for x in 0..size {
                let idx = y * size + x;
                if prev[idx].is_some() {
                    continue;
                }
                for (dx, dy) in [
                    (-1isize, -1isize),
                    (0, -1),
                    (1, -1),
                    (-1, 0),
                    (1, 0),
                    (-1, 1),
                    (0, 1),
                    (1, 1),
                ] {
                    let nx = x as isize + dx;
                    let ny = y as isize + dy;
                    if nx < 0 || ny < 0 || nx >= size as isize || ny >= size as isize {
                        continue;
                    }
                    let n = ny as usize * size + nx as usize;
                    if let Some(src) = prev[n] {
                        source[idx] = Some(src);
                        filled += 1;
                        changed = true;
                        break;
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
    (source, filled)
}

fn sample_map(img: &Image, uv: [f32; 2], channel: usize) -> f32 {
    let p = img.sample(uv[0], uv[1]);
    if img.color && channel != 3 {
        p[channel]
    } else if img.color {
        p[3]
    } else {
        p[0]
    }
}

/// Build the atlas buffers for the five maps.
fn build_maps(
    maps: &MaterialMaps,
    pixels: &[Option<SamplePoint>],
    source: &[Option<usize>],
    size: usize,
) -> [Vec<[f32; 4]>; 5] {
    let defaults: [[f32; 4]; 5] = [
        [0.5, 0.5, 0.5, 1.0],
        [0.5, 0.5, 1.0, 1.0],
        [0.5, 0.5, 0.5, 1.0],
        [0.0, 0.0, 0.0, 1.0],
        [1.0, 1.0, 1.0, 1.0],
    ];
    let mut buffers: [Vec<[f32; 4]>; 5] = std::array::from_fn(|i| vec![defaults[i]; size * size]);
    for idx in 0..size * size {
        let Some(src) = source[idx] else {
            continue;
        };
        let Some(sp) = pixels.get(src).and_then(|p| *p) else {
            continue;
        };
        let uv = sp.uv;
        let base = maps.base_color.sample(uv[0], uv[1]);
        buffers[0][idx] = [
            base[0].clamp(0.0, 1.0),
            base[1].clamp(0.0, 1.0),
            base[2].clamp(0.0, 1.0),
            1.0,
        ];
        // Normal: material normal in UV space re-encoded in the per-face frame.
        let nrm = maps.normal.sample(uv[0], uv[1]);
        let mut n = if maps.normal.color {
            [
                nrm[0] * 2.0 - 1.0,
                nrm[1] * 2.0 - 1.0,
                nrm[2] * 2.0 - 1.0,
            ]
        } else {
            [0.0, 0.0, 1.0]
        };
        n = normalize(n);
        let f = &sp.frame;
        let perturbed = normalize([
            n[0] * f.t[0] + n[1] * f.b_uv[0] + n[2] * f.n[0],
            n[0] * f.t[1] + n[1] * f.b_uv[1] + n[2] * f.n[1],
            n[0] * f.t[2] + n[1] * f.b_uv[2] + n[2] * f.n[2],
        ]);
        let enc = [
            dot(perturbed, f.t) * 0.5 + 0.5,
            dot(perturbed, f.b_ortho) * 0.5 + 0.5,
            dot(perturbed, f.n) * 0.5 + 0.5,
        ];
        buffers[1][idx] = [enc[0].clamp(0.0, 1.0), enc[1].clamp(0.0, 1.0), enc[2].clamp(0.0, 1.0), 1.0];
        buffers[2][idx] = [sample_map(&maps.roughness, uv, 0).clamp(0.0, 1.0); 4];
        buffers[3][idx] = [sample_map(&maps.metallic, uv, 0).clamp(0.0, 1.0); 4];
        buffers[4][idx] = [sample_map(&maps.ao, uv, 0).clamp(0.0, 1.0); 4];
    }
    buffers
}

fn rgba_image(buffer: &[[f32; 4]], size: usize) -> Image {
    let mut img = Image::new_rgba(size, size, [0.0, 0.0, 0.0, 1.0]);
    img.rgba_data_mut().copy_from_slice(buffer);
    img
}

fn gray_image(buffer: &[[f32; 4]], size: usize, channel: usize) -> Image {
    let mut img = Image::new_gray(size, size, 0.0);
    for (dst, px) in img.gray_data_mut().iter_mut().zip(buffer.iter()) {
        *dst = px[channel];
    }
    img
}

fn encode_map(image: &Image, is_color: bool, encoding: MapEncoding, format: ImageFormat) -> Result<Vec<u8>> {
    let raster = if is_color {
        image_to_raster(image, encoding == MapEncoding::Srgb, encoding, 3)
    } else {
        image_to_raster(image, false, encoding, 1)
    };
    encode_raster(&raster, format)
}

/// Bake PBR maps into an OBJ mesh UV layout and write the five maps plus
/// `mesh-bake.json` into `out_dir`. Mesh and cage path strings stay empty in the
/// report; use [`bake_mesh_uv_with_paths`] to record them.
pub fn bake_mesh_uv(
    maps: &MaterialMaps,
    mesh: &ImportedMesh,
    cage: Option<&ImportedMesh>,
    out_dir: &Path,
    req: &MeshUvBakeRequest,
) -> Result<MeshUvBakeOutput> {
    bake_mesh_uv_with_paths(maps, mesh, "", cage, None, out_dir, req)
}

/// Bake PBR maps into an OBJ mesh UV layout with recorded mesh and cage paths.
#[allow(clippy::too_many_arguments)]
pub fn bake_mesh_uv_with_paths(
    maps: &MaterialMaps,
    mesh: &ImportedMesh,
    mesh_path: &str,
    cage: Option<&ImportedMesh>,
    cage_path: Option<&str>,
    out_dir: &Path,
    req: &MeshUvBakeRequest,
) -> Result<MeshUvBakeOutput> {
    req.validate()?;
    check_uv(mesh, "mesh")?;
    if let Some(c) = cage {
        check_uv(c, "cage mesh")?;
    }
    let total_started = Instant::now();
    let raster_started = Instant::now();
    let size = req.size;
    let (pixels, rasterised_pixels, cage_hits, cage_misses, layout) = match cage {
        Some(c) => {
            let (p, hits, misses) = rasterise_cage(mesh, c, size, req.cage_offset);
            (p, hits, hits, misses, "cage")
        }
        None => {
            let (p, covered) = rasterise_mesh(mesh, size);
            (p, covered, 0, 0, "mesh")
        }
    };
    let (source, dilated_pixels) = dilate(&pixels, size, req.padding);
    let buffers = build_maps(maps, &pixels, &source, size);
    let raster_ms = raster_started.elapsed().as_secs_f64() * 1000.0;
    let coverage = if layout == "cage" {
        let total = cage_hits + cage_misses;
        if total == 0 {
            0.0
        } else {
            cage_hits as f32 / total as f32
        }
    } else {
        rasterised_pixels as f32 / (size * size) as f32
    };

    let encode_started = Instant::now();
    std::fs::create_dir_all(out_dir)
        .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", out_dir.display())))?;
    let ext = req.format.extension();
    let format_name = req.format.as_str();
    let mut files: Vec<MeshUvBakeFile> = Vec::new();
    let mut write_one = |map: &str, file: String, bytes: Vec<u8>, channels: &str, color_space: &str| -> Result<()> {
        write_bytes(&out_dir.join(&file), &bytes)?;
        files.push(MeshUvBakeFile {
            map: map.to_string(),
            file,
            format: format_name.to_string(),
            channels: channels.to_string(),
            color_space: color_space.to_string(),
            width: size,
            height: size,
            bytes: bytes.len() as u64,
            fnv1a64: format!("{:016x}", fnv1a64(&bytes)),
        });
        Ok(())
    };
    let base_img = rgba_image(&buffers[0], size);
    let base_bytes = encode_map(&base_img, true, MapEncoding::Srgb, req.format)?;
    write_one("basecolor", format!("basecolor.{ext}"), base_bytes, "rgb", "srgb")?;
    let normal_img = rgba_image(&buffers[1], size);
    let normal_bytes = encode_map(&normal_img, true, MapEncoding::Linear, req.format)?;
    write_one("normal", format!("normal.{ext}"), normal_bytes, "rgb", "linear")?;
    let rough_img = gray_image(&buffers[2], size, 0);
    let rough_bytes = encode_map(&rough_img, false, MapEncoding::Linear, req.format)?;
    write_one("roughness", format!("roughness.{ext}"), rough_bytes, "gray", "linear")?;
    let metal_img = gray_image(&buffers[3], size, 0);
    let metal_bytes = encode_map(&metal_img, false, MapEncoding::Linear, req.format)?;
    write_one("metalness", format!("metalness.{ext}"), metal_bytes, "gray", "linear")?;
    let ao_img = gray_image(&buffers[4], size, 0);
    let ao_bytes = encode_map(&ao_img, false, MapEncoding::Linear, req.format)?;
    write_one("ao", format!("ao.{ext}"), ao_bytes, "gray", "linear")?;
    let encode_ms = encode_started.elapsed().as_secs_f64() * 1000.0;

    let triangles = mesh.indices.len() / 3;
    let cage_triangles = cage.map(|c| c.indices.len() / 3).unwrap_or(0);
    let map_bytes: u64 = files.iter().map(|f| f.bytes).sum();
    let mut report = MeshUvBakeReport {
        format: "glaze-mesh-bake".to_string(),
        version: 1,
        mesh: mesh_path.to_string(),
        cage: cage_path.map(str::to_string),
        cage_offset: req.cage_offset,
        layout: layout.to_string(),
        size,
        padding: req.padding,
        triangles,
        cage_triangles,
        rasterised_pixels,
        dilated_pixels,
        coverage,
        coverage_percent: coverage * 100.0,
        cage_hits,
        cage_misses,
        eval_ms: 0.0,
        raster_ms,
        encode_ms,
        total_ms: total_started.elapsed().as_secs_f64() * 1000.0,
        tangent_mode: "per-face tangent (T = dP/du, B = cross(N, T), N from face winding)".to_string(),
        maps: MESH_BAKE_MAPS.iter().map(|s| s.to_string()).collect(),
        files,
        manifest_bytes: 0,
        output_bytes: 0,
    };
    let mut manifest = serde_json::to_string_pretty(&report)
        .map_err(|e| GlazeError::io(format!("cannot serialize mesh bake report: {e}")))?;
    manifest.push('\n');
    write_bytes(&out_dir.join("mesh-bake.json"), manifest.as_bytes())?;
    report.manifest_bytes = manifest.len() as u64;
    report.output_bytes = map_bytes + report.manifest_bytes;
    // Rewrite the manifest with the final byte totals filled in.
    let mut manifest = serde_json::to_string_pretty(&report)
        .map_err(|e| GlazeError::io(format!("cannot serialize mesh bake report: {e}")))?;
    manifest.push('\n');
    write_bytes(&out_dir.join("mesh-bake.json"), manifest.as_bytes())?;
    report.manifest_bytes = manifest.len() as u64;
    report.output_bytes = map_bytes + report.manifest_bytes;
    report.total_ms = total_started.elapsed().as_secs_f64() * 1000.0;
    Ok(MeshUvBakeOutput {
        report,
        preview: base_img,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eval::MaterialMaps;
    use crate::mesh_bake::parse_obj;

    fn test_maps() -> MaterialMaps {
        let n = 8;
        let mut base = Image::new_rgba(n, n, [0.5, 0.5, 0.5, 1.0]);
        for y in 0..n {
            for x in 0..n {
                base.rgba_data_mut()[y * n + x] = [x as f32 / 7.0, y as f32 / 7.0, 0.25, 1.0];
            }
        }
        let height = Image::new_gray(n, n, 0.5);
        let normal = Image::new_rgba(n, n, [0.75, 0.75, 0.85, 1.0]);
        let roughness = Image::new_gray(n, n, 0.4);
        let metallic = Image::new_gray(n, n, 0.1);
        let ao = Image::new_gray(n, n, 0.9);
        let orm = Image::new_rgba(n, n, [0.9, 0.4, 0.1, 1.0]);
        MaterialMaps {
            base_color: base,
            height,
            normal,
            roughness,
            metallic,
            ao,
            orm,
            packed: None,
        }
    }

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "glaze-v250-meshbake-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const QUAD_FULL: &str = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3\nf 1/1 3/3 4/4\n";
    const QUAD_HALF: &str = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvt 0 0\nvt 0.5 0\nvt 0.5 1\nvt 0 1\nf 1/1 2/2 3/3\nf 1/1 3/3 4/4\n";
    const QUAD_MIRROR: &str = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvt 1 0\nvt 0 0\nvt 0 1\nvt 1 1\nf 1/1 2/2 3/3\nf 1/1 3/3 4/4\n";

    #[test]
    fn full_and_half_coverage_are_measured() {
        let maps = test_maps();
        let dir = temp_dir("coverage");
        let req = MeshUvBakeRequest::default();
        let full = parse_obj(QUAD_FULL).unwrap();
        let out = bake_mesh_uv(&maps, &full, None, &dir.join("full"), &req).unwrap();
        assert_eq!(out.report.layout, "mesh");
        assert!(
            (out.report.coverage_percent - 100.0).abs() < 1.0,
            "full quad coverage {}",
            out.report.coverage_percent
        );
        assert_eq!(out.report.triangles, 2);
        assert_eq!(out.report.maps, MESH_BAKE_MAPS.to_vec());
        for f in &out.report.files {
            assert!(dir.join("full").join(&f.file).is_file(), "missing {}", f.file);
            assert!(f.bytes > 0);
        }
        assert!(dir.join("full").join("mesh-bake.json").is_file());
        let half = parse_obj(QUAD_HALF).unwrap();
        let out_half = bake_mesh_uv(&maps, &half, None, &dir.join("half"), &req).unwrap();
        assert!(
            (out_half.report.coverage_percent - 50.0).abs() < 1.5,
            "half quad coverage {}",
            out_half.report.coverage_percent
        );
        assert!(out_half.report.dilated_pixels > 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn padding_dilates_uncovered_pixels_and_zero_padding_does_not() {
        let mut maps = test_maps();
        maps.base_color = Image::new_rgba(8, 8, [0.8, 0.2, 0.1, 1.0]);
        let dir = temp_dir("padding");
        let half = parse_obj(QUAD_HALF).unwrap();
        let req0 = MeshUvBakeRequest { padding: 0, ..MeshUvBakeRequest::default() };
        let req4 = MeshUvBakeRequest { padding: 4, ..MeshUvBakeRequest::default() };
        let out0 = bake_mesh_uv(&maps, &half, None, &dir.join("p0"), &req0).unwrap();
        let out4 = bake_mesh_uv(&maps, &half, None, &dir.join("p4"), &req4).unwrap();
        assert_eq!(out0.report.dilated_pixels, 0);
        assert!(out4.report.dilated_pixels > out0.report.dilated_pixels);
        // The pixel just right of the UV island (u ~ 0.52) gets the island edge colour when padded.
        let size = req4.size;
        let px = out4.preview.pixel((size / 2 + 3) as isize, (size / 4) as isize);
        let default_px = out0.preview.pixel((size / 2 + 3) as isize, (size / 4) as isize);
        assert!((default_px[0] - 0.5).abs() < 1e-3, "without padding stays neutral: {default_px:?}");
        assert!((px[0] - 0.8).abs() < 0.05, "dilated pixel takes island edge colour: {px:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mirrored_uv_flips_green_in_normal_map() {
        let maps = test_maps();
        let dir = temp_dir("mirror");
        let req = MeshUvBakeRequest {
            size: 64,
            padding: 0,
            format: ImageFormat::Png8,
            cage_offset: 0.05,
        };
        let plain_img = parse_obj(QUAD_FULL).unwrap();
        let mirror_img = parse_obj(QUAD_MIRROR).unwrap();
        let _plain = bake_mesh_uv(&maps, &plain_img, None, &dir.join("plain"), &req).unwrap();
        let _mirror = bake_mesh_uv(&maps, &mirror_img, None, &dir.join("mirror"), &req).unwrap();
        // Decode both normal PNGs back through the image node loader.
        let n1 = crate::image_input::load_image_file(&dir.join("plain").join("normal.png")).unwrap();
        let n2 = crate::image_input::load_image_file(&dir.join("mirror").join("normal.png")).unwrap();
        let p1 = n1.image.pixel(24, 24);
        let p2 = n2.image.pixel(24, 24);
        assert!((p1[0] - 0.75).abs() < 0.05, "plain normal x {p1:?}");
        assert!((p2[0] - 0.75).abs() < 0.06, "mirrored normal x keeps red {p2:?}");
        assert!((p1[1] - 0.75).abs() < 0.05, "plain normal y {p1:?}");
        assert!((p2[1] - 0.25).abs() < 0.06, "mirrored normal flips green: {p2:?} vs {p1:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cage_projection_counts_hits_and_misses() {
        let maps = test_maps();
        let dir = temp_dir("cage");
        // Target: a larger plane with full UVs.
        let target = parse_obj(
            "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3\nf 1/1 3/3 4/4\n",
        )
        .unwrap();
        // Cage: a small quad over the centre with full UVs, offset above the target.
        let cage = parse_obj(
            "v -0.25 -0.25 0.2\nv 0.25 -0.25 0.2\nv 0.25 0.25 0.2\nv -0.25 0.25 0.2\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3\nf 1/1 3/3 4/4\n",
        )
        .unwrap();
        let req = MeshUvBakeRequest {
            size: 64,
            padding: 0,
            format: ImageFormat::Png8,
            cage_offset: 0.1,
        };
        let out = bake_mesh_uv_with_paths(
            &maps,
            &target,
            "target.obj",
            Some(&cage),
            Some("cage.obj"),
            &dir.join("out"),
            &req,
        )
        .unwrap();
        assert_eq!(out.report.layout, "cage");
        assert_eq!(out.report.cage.as_deref(), Some("cage.obj"));
        assert_eq!(out.report.cage_triangles, 2);
        assert!(out.report.cage_hits > 0, "{:?}", out.report);
        assert_eq!(out.report.cage_misses, 0);
        assert!((out.report.coverage_percent - 100.0).abs() < 0.5);
        // A raised cage above the target with a huge offset misses everything.
        let raised = parse_obj(
            "v -0.25 -0.25 0.2\nv 0.25 -0.25 0.2\nv 0.25 0.25 0.2\nv -0.25 0.25 0.2\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3\nf 1/1 3/3 4/4\n",
        )
        .unwrap();
        let req_miss = MeshUvBakeRequest {
            size: 32,
            padding: 0,
            format: ImageFormat::Png8,
            cage_offset: 0.0,
        };
        // Flip the cage winding so the normal points away from the target: rays go up and miss.
        let flipped = parse_obj(
            "v -0.25 -0.25 0.2\nv 0.25 -0.25 0.2\nv 0.25 0.25 0.2\nv -0.25 0.25 0.2\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 3/3 2/2\nf 1/1 4/4 3/3\n",
        )
        .unwrap();
        let req_miss = MeshUvBakeRequest { size: 64, ..req_miss };
        let out_miss = bake_mesh_uv(&maps, &target, Some(&flipped), &dir.join("miss"), &req_miss).unwrap();
        assert_eq!(out_miss.report.cage_hits, 0);
        assert!(out_miss.report.cage_misses > 0);
        assert_eq!(out_miss.report.coverage_percent, 0.0);
        let _ = raised;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bake_is_deterministic_and_report_roundtrips() {
        let maps = test_maps();
        let dir = temp_dir("determinism");
        let quad = parse_obj(QUAD_FULL).unwrap();
        let req = MeshUvBakeRequest {
            size: 128,
            padding: 3,
            format: ImageFormat::Png16,
            cage_offset: 0.05,
        };
        let a = bake_mesh_uv(&maps, &quad, None, &dir.join("a"), &req).unwrap();
        let b = bake_mesh_uv(&maps, &quad, None, &dir.join("b"), &req).unwrap();
        assert_eq!(a.report.files, b.report.files);
        assert_eq!(a.preview, b.preview);
        let text = std::fs::read_to_string(dir.join("a").join("mesh-bake.json")).unwrap();
        let parsed: MeshUvBakeReport = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed.size, 128);
        assert_eq!(parsed.padding, 3);
        assert_eq!(parsed.files.len(), 5);
        assert!(parsed.manifest_bytes > 0);
        assert!(parsed.output_bytes > parsed.manifest_bytes);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parameter_validation_rejects_bad_values() {
        assert!(validate_mesh_bake_params(32, 0, 0.0).is_err());
        assert!(validate_mesh_bake_params(64, 33, 0.0).is_err());
        assert!(validate_mesh_bake_params(64, 0, -1.0).is_err());
        assert!(validate_mesh_bake_params(1024, 4, 0.05).is_ok());
        let bad = MeshUvBakeRequest { format: ImageFormat::ExrFloat, ..MeshUvBakeRequest::default() };
        assert!(bad.validate().is_err());
    }
}
