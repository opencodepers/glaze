//! Real 3D mesh import and BVH ray-traced ambient occlusion baking (v2.3.0).
//!
//! The importer reads Wavefront OBJ geometry (`v`, `vt`, `vn`, `f`, including
//! negative indices and polygon faces). The baker builds a bounding volume
//! hierarchy over the triangles and shoots deterministic low-discrepancy
//! hemisphere rays from every vertex, counting hits closer than `distance` and
//! farther than `bias`. Per-vertex visibility is rasterised into UV space to
//! produce a grayscale ambient-occlusion map that can be used like any other
//! Glaze map and displayed on the imported mesh in the 3D viewport.

use crate::error::{GlazeError, Result};
use crate::image::Image;
use std::collections::BTreeMap;
use std::path::Path;

/// Heightfield-free imported triangle mesh in model space.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedMesh {
    /// Vertex positions.
    pub positions: Vec<[f32; 3]>,
    /// Unit vertex normals (computed when the OBJ has none).
    pub normals: Vec<[f32; 3]>,
    /// Texture coordinates in 0..1 (planar fallback when the OBJ has none).
    pub uvs: Vec<[f32; 2]>,
    /// Triangle vertex indices (length is a multiple of 3).
    pub indices: Vec<u32>,
}

/// Statistics of one mesh AO bake.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MeshAoStats {
    pub vertices: usize,
    pub triangles: usize,
    pub samples: u32,
    pub distance: f32,
    pub bias: f32,
    pub size: usize,
    pub occluded_vertices: usize,
    pub min_vertex_ao: f32,
    pub max_vertex_ao: f32,
    pub mean_vertex_ao: f32,
}

/// Clamp and validate AO bake parameters. `distance` is in mesh units, `bias`
/// is in mesh units and `samples` is the ray count per vertex.
pub fn validate_ao_params(samples: u32, distance: f32, bias: f32, size: usize) -> Result<()> {
    if !(4..=256).contains(&samples) {
        return Err(GlazeError::validation(format!(
            "AO samples must be in 4..=256, got {samples}"
        )));
    }
    if !distance.is_finite() || distance <= 0.0 || distance > 100.0 {
        return Err(GlazeError::validation(format!(
            "AO distance must be greater than 0 and at most 100, got {distance}"
        )));
    }
    if !bias.is_finite() || !(0.0..=1.0).contains(&bias) {
        return Err(GlazeError::validation(format!(
            "AO bias must be in 0..=1, got {bias}"
        )));
    }
    if !(32..=2048).contains(&size) {
        return Err(GlazeError::validation(format!(
            "AO map size must be in 32..=2048, got {size}"
        )));
    }
    Ok(())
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

fn parse_index(token: &str, len: usize, what: &str, line: usize) -> Result<usize> {
    let value: i64 = token.parse().map_err(|_| {
        GlazeError::parse(format!("OBJ line {line}: invalid {what} index '{token}'"))
    })?;
    if value == 0 {
        return Err(GlazeError::parse(format!(
            "OBJ line {line}: {what} index 0 is not valid (indices are 1-based)"
        )));
    }
    let resolved = if value > 0 {
        value - 1
    } else {
        len as i64 + value
    };
    if resolved < 0 || resolved >= len as i64 {
        return Err(GlazeError::parse(format!(
            "OBJ line {line}: {what} index {value} is out of range for {len} entries"
        )));
    }
    Ok(resolved as usize)
}

/// Parse Wavefront OBJ text into an [`ImportedMesh`].
///
/// Supported records: `v x y z`, `vt u v`, `vn x y z`, `f` corners in the forms
/// `v`, `v/vt`, `v//vn`, `v/vt/vn` with positive or negative indices. Faces with
/// more than three corners are triangulated as a fan. Other records are ignored.
pub fn parse_obj(text: &str) -> Result<ImportedMesh> {
    let mut raw_positions: Vec<[f32; 3]> = Vec::new();
    let mut raw_uvs: Vec<[f32; 2]> = Vec::new();
    let mut raw_normals: Vec<[f32; 3]> = Vec::new();
    let mut corners: Vec<((usize, Option<usize>, Option<usize>), usize)> = Vec::new();
    // (corner key, source line number) so error messages stay useful after triangulation.
    let mut face_tris: Vec<(
        (usize, Option<usize>, Option<usize>),
        (usize, Option<usize>, Option<usize>),
        (usize, Option<usize>, Option<usize>),
    )> = Vec::new();

    for (line_idx, raw_line) in text.lines().enumerate() {
        let line_no = line_idx + 1;
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let tag = parts.next().unwrap_or("");
        match tag {
            "v" => {
                let nums: Vec<&str> = parts.take(3).collect();
                if nums.len() != 3 {
                    return Err(GlazeError::parse(format!(
                        "OBJ line {line_no}: vertex needs 3 coordinates"
                    )));
                }
                let mut p = [0.0f32; 3];
                for (i, tok) in nums.iter().enumerate() {
                    let v: f32 = tok.parse().map_err(|_| {
                        GlazeError::parse(format!(
                            "OBJ line {line_no}: invalid vertex coordinate '{tok}'"
                        ))
                    })?;
                    if !v.is_finite() {
                        return Err(GlazeError::parse(format!(
                            "OBJ line {line_no}: vertex coordinate must be finite"
                        )));
                    }
                    p[i] = v;
                }
                if raw_positions.len() >= 1_000_000 {
                    return Err(GlazeError::parse(
                        "OBJ has too many vertices (limit 1000000)",
                    ));
                }
                raw_positions.push(p);
            }
            "vt" => {
                let nums: Vec<&str> = parts.take(2).collect();
                if nums.len() != 2 {
                    return Err(GlazeError::parse(format!(
                        "OBJ line {line_no}: texture coordinate needs 2 values"
                    )));
                }
                let mut uv = [0.0f32; 2];
                for (i, tok) in nums.iter().enumerate() {
                    let v: f32 = tok.parse().map_err(|_| {
                        GlazeError::parse(format!(
                            "OBJ line {line_no}: invalid texture coordinate '{tok}'"
                        ))
                    })?;
                    if !v.is_finite() {
                        return Err(GlazeError::parse(format!(
                            "OBJ line {line_no}: texture coordinate must be finite"
                        )));
                    }
                    uv[i] = v;
                }
                raw_uvs.push(uv);
            }
            "vn" => {
                let nums: Vec<&str> = parts.take(3).collect();
                if nums.len() != 3 {
                    return Err(GlazeError::parse(format!(
                        "OBJ line {line_no}: normal needs 3 components"
                    )));
                }
                let mut n = [0.0f32; 3];
                for (i, tok) in nums.iter().enumerate() {
                    let v: f32 = tok.parse().map_err(|_| {
                        GlazeError::parse(format!(
                            "OBJ line {line_no}: invalid normal component '{tok}'"
                        ))
                    })?;
                    if !v.is_finite() {
                        return Err(GlazeError::parse(format!(
                            "OBJ line {line_no}: normal component must be finite"
                        )));
                    }
                    n[i] = v;
                }
                raw_normals.push(normalize(n));
            }
            "f" => {
                let tokens: Vec<&str> = parts.collect();
                if tokens.len() < 3 {
                    return Err(GlazeError::parse(format!(
                        "OBJ line {line_no}: face needs at least 3 corners"
                    )));
                }
                let mut face: Vec<(usize, Option<usize>, Option<usize>)> =
                    Vec::with_capacity(tokens.len());
                for tok in tokens {
                    let pieces: Vec<&str> = tok.split('/').collect();
                    if pieces.len() > 3 {
                        return Err(GlazeError::parse(format!(
                            "OBJ line {line_no}: invalid face corner '{tok}'"
                        )));
                    }
                    let v = parse_index(pieces[0], raw_positions.len(), "vertex", line_no)?;
                    let vt = if pieces.len() >= 2 && !pieces[1].is_empty() {
                        Some(parse_index(
                            pieces[1],
                            raw_uvs.len(),
                            "texture coordinate",
                            line_no,
                        )?)
                    } else {
                        None
                    };
                    let vn = if pieces.len() == 3 && !pieces[2].is_empty() {
                        Some(parse_index(
                            pieces[2],
                            raw_normals.len(),
                            "normal",
                            line_no,
                        )?)
                    } else {
                        None
                    };
                    face.push((v, vt, vn));
                }
                for i in 1..face.len() - 1 {
                    face_tris.push((face[0], face[i], face[i + 1]));
                    let _ = &mut corners;
                }
                if face_tris.len() > 2_000_000 {
                    return Err(GlazeError::parse(
                        "OBJ has too many triangles (limit 2000000)",
                    ));
                }
            }
            _ => {}
        }
    }
    if raw_positions.is_empty() {
        return Err(GlazeError::parse("OBJ contains no vertices"));
    }
    if face_tris.is_empty() {
        return Err(GlazeError::parse("OBJ contains no faces"));
    }
    let _ = corners;

    // Build indexed mesh, deduplicating equal (v, vt, vn) tuples.
    let mut key_to_vertex: BTreeMap<(usize, Option<usize>, Option<usize>), u32> = BTreeMap::new();
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut had_normals: Vec<bool> = Vec::new();
    let mut indices: Vec<u32> = Vec::with_capacity(face_tris.len() * 3);
    let all_corners_have_vn = face_tris
        .iter()
        .all(|(a, b, c)| a.2.is_some() && b.2.is_some() && c.2.is_some());

    let mut push_corner = |key: (usize, Option<usize>, Option<usize>)| -> u32 {
        if let Some(&idx) = key_to_vertex.get(&key) {
            return idx;
        }
        let idx = positions.len() as u32;
        positions.push(raw_positions[key.0]);
        uvs.push(match key.1 {
            Some(i) => raw_uvs[i],
            None => [0.0, 0.0],
        });
        let n = key.2.map(|i| raw_normals[i]).unwrap_or([0.0, 0.0, 0.0]);
        normals.push(n);
        had_normals.push(key.2.is_some());
        key_to_vertex.insert(key, idx);
        idx
    };

    for (a, b, c) in &face_tris {
        let ia = push_corner(*a);
        let ib = push_corner(*b);
        let ic = push_corner(*c);
        // Skip degenerate triangles (repeated vertex index).
        if ia == ib || ib == ic || ia == ic {
            continue;
        }
        indices.push(ia);
        indices.push(ib);
        indices.push(ic);
    }
    drop(push_corner);
    if indices.is_empty() {
        return Err(GlazeError::parse(
            "OBJ contains only degenerate triangles (zero area)",
        ));
    }

    // Planar UV fallback for meshes with no texture coordinates at all, or for
    // individual vertices that did not carry one.
    if !uvs.iter().any(|uv| uv[0] != 0.0 || uv[1] != 0.0) && raw_uvs.is_empty() {
        let (mut minx, mut maxx) = (f32::INFINITY, f32::NEG_INFINITY);
        let (mut miny, mut maxy) = (f32::INFINITY, f32::NEG_INFINITY);
        for p in &positions {
            minx = minx.min(p[0]);
            maxx = maxx.max(p[0]);
            miny = miny.min(p[1]);
            maxy = maxy.max(p[1]);
        }
        let dx = (maxx - minx).max(1e-6);
        let dy = (maxy - miny).max(1e-6);
        for (uv, p) in uvs.iter_mut().zip(positions.iter()) {
            *uv = [(p[0] - minx) / dx, (p[1] - miny) / dy];
        }
    } else {
        let (mut minx, mut maxx) = (f32::INFINITY, f32::NEG_INFINITY);
        let (mut miny, mut maxy) = (f32::INFINITY, f32::NEG_INFINITY);
        for p in &positions {
            minx = minx.min(p[0]);
            maxx = maxx.max(p[0]);
            miny = miny.min(p[1]);
            maxy = maxy.max(p[1]);
        }
        let dx = (maxx - minx).max(1e-6);
        let dy = (maxy - miny).max(1e-6);
        // Vertices with no vt key are recorded as (0,0); if the OBJ has some UVs
        // but not for every corner, give missing vertices a planar coordinate.
        let mut seen_uv: Vec<bool> = vec![false; positions.len()];
        for (a, b, c) in &face_tris {
            for key in [a, b, c] {
                if let Some(&idx) = key_to_vertex.get(key) {
                    if key.1.is_some() {
                        seen_uv[idx as usize] = true;
                    }
                }
            }
        }
        for i in 0..positions.len() {
            if !seen_uv[i] {
                let p = positions[i];
                uvs[i] = [(p[0] - minx) / dx, (p[1] - miny) / dy];
            }
        }
    }

    // Compute smooth area-weighted normals when the OBJ did not provide them
    // for every corner, or when provided normals are zero-length.
    let need_compute = !all_corners_have_vn
        || normals
            .iter()
            .any(|n| n[0] * n[0] + n[1] * n[1] + n[2] * n[2] < 1e-12);
    if need_compute {
        let mut accum = vec![[0.0f32; 3]; positions.len()];
        for tri in indices.as_chunks::<3>().0 {
            let a = positions[tri[0] as usize];
            let b = positions[tri[1] as usize];
            let c = positions[tri[2] as usize];
            let n = cross(sub(b, a), sub(c, a));
            for &i in tri {
                let acc = &mut accum[i as usize];
                acc[0] += n[0];
                acc[1] += n[1];
                acc[2] += n[2];
            }
        }
        for (i, n) in normals.iter_mut().enumerate() {
            *n = normalize(accum[i]);
        }
    }
    let _ = had_normals;

    Ok(ImportedMesh {
        positions,
        normals,
        uvs,
        indices,
    })
}

/// Load and parse an OBJ file.
pub fn load_obj(path: &Path) -> Result<ImportedMesh> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| GlazeError::io(format!("cannot read OBJ '{}': {e}", path.display())))?;
    parse_obj(&text).map_err(|e| {
        GlazeError::parse(format!(
            "cannot parse OBJ '{}': {}",
            path.display(),
            e.message
        ))
    })
}

#[derive(Debug, Clone, Copy)]
struct Aabb {
    min: [f32; 3],
    max: [f32; 3],
}

impl Aabb {
    fn empty() -> Self {
        Self {
            min: [f32::INFINITY; 3],
            max: [f32::NEG_INFINITY; 3],
        }
    }
    fn grow(&mut self, p: [f32; 3]) {
        for i in 0..3 {
            self.min[i] = self.min[i].min(p[i]);
            self.max[i] = self.max[i].max(p[i]);
        }
    }
    fn merge(&mut self, other: &Aabb) {
        for i in 0..3 {
            self.min[i] = self.min[i].min(other.min[i]);
            self.max[i] = self.max[i].max(other.max[i]);
        }
    }
    #[inline]
    fn hit(&self, origin: [f32; 3], inv_dir: [f32; 3], t_max: f32) -> bool {
        let mut t_min = 0.0f32;
        let mut t_hi = t_max;
        for i in 0..3 {
            let t0 = (self.min[i] - origin[i]) * inv_dir[i];
            let t1 = (self.max[i] - origin[i]) * inv_dir[i];
            let (near, far) = if t0 <= t1 { (t0, t1) } else { (t1, t0) };
            t_min = t_min.max(near);
            t_hi = t_hi.min(far);
            if t_min > t_hi {
                return false;
            }
        }
        true
    }
}

#[derive(Debug, Clone)]
struct Tri {
    a: [f32; 3],
    b: [f32; 3],
    c: [f32; 3],
    bounds: Aabb,
    centroid: [f32; 3],
}

impl Tri {
    fn hit(&self, origin: [f32; 3], dir: [f32; 3], t_min: f32, t_max: f32) -> bool {
        // Moller-Trumbore ray/triangle intersection, two-sided.
        let e1 = sub(self.b, self.a);
        let e2 = sub(self.c, self.a);
        let pvec = cross(dir, e2);
        let det = dot(e1, pvec);
        if det.abs() < 1e-12 {
            return false;
        }
        let inv_det = 1.0 / det;
        let tvec = sub(origin, self.a);
        let u = dot(tvec, pvec) * inv_det;
        if u < 0.0 || u > 1.0 {
            return false;
        }
        let qvec = cross(tvec, e1);
        let v = dot(dir, qvec) * inv_det;
        if v < 0.0 || u + v > 1.0 {
            return false;
        }
        let t = dot(e2, qvec) * inv_det;
        t > t_min && t < t_max
    }
}

#[derive(Debug, Clone, Copy)]
struct BvhNode {
    bounds: Aabb,
    left: u32,
    right: u32,
    start: u32,
    count: u32,
}

impl BvhNode {
    fn is_leaf(&self) -> bool {
        self.count > 0
    }
}

struct Bvh {
    nodes: Vec<BvhNode>,
    order: Vec<u32>,
    tris: Vec<Tri>,
}

const LEAF_SIZE: usize = 4;

impl Bvh {
    fn build(tris: Vec<Tri>) -> Self {
        let mut bvh = Self {
            nodes: Vec::new(),
            order: (0..tris.len() as u32).collect(),
            tris,
        };
        if !bvh.tris.is_empty() {
            bvh.build_node(0, bvh.tris.len());
        }
        bvh
    }

    fn build_node(&mut self, start: usize, end: usize) -> u32 {
        let mut bounds = Aabb::empty();
        for i in start..end {
            let tri = &self.tris[self.order[i] as usize];
            bounds.merge(&tri.bounds);
        }
        let node_index = self.nodes.len() as u32;
        self.nodes.push(BvhNode {
            bounds,
            left: 0,
            right: 0,
            start: start as u32,
            count: (end - start) as u32,
        });
        if end - start <= LEAF_SIZE {
            return node_index;
        }
        // Split on the longest centroid axis at the median.
        let mut cmin = [f32::INFINITY; 3];
        let mut cmax = [f32::NEG_INFINITY; 3];
        for i in start..end {
            let c = self.tris[self.order[i] as usize].centroid;
            for k in 0..3 {
                cmin[k] = cmin[k].min(c[k]);
                cmax[k] = cmax[k].max(c[k]);
            }
        }
        let mut axis = 0usize;
        let mut extent = cmax[0] - cmin[0];
        for k in 1..3 {
            let e = cmax[k] - cmin[k];
            if e > extent {
                extent = e;
                axis = k;
            }
        }
        if extent <= 1e-9 {
            return node_index;
        }
        let mid = (start + end) / 2;
        let slice = &mut self.order[start..end];
        slice.select_nth_unstable_by(mid - start, |&a, &b| {
            let ca = self.tris[a as usize].centroid[axis];
            let cb = self.tris[b as usize].centroid[axis];
            ca.partial_cmp(&cb).unwrap_or(std::cmp::Ordering::Equal)
        });
        let left = self.build_node(start, mid);
        let right = self.build_node(mid, end);
        self.nodes[node_index as usize].left = left;
        self.nodes[node_index as usize].right = right;
        self.nodes[node_index as usize].count = 0;
        node_index
    }

    fn occluded(&self, origin: [f32; 3], dir: [f32; 3], t_min: f32, t_max: f32) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        let inv = [1.0 / dir[0], 1.0 / dir[1], 1.0 / dir[2]];
        let mut stack = [0u32; 64];
        let mut sp = 0usize;
        stack[sp] = 0;
        sp += 1;
        while sp > 0 {
            sp -= 1;
            let node = self.nodes[stack[sp] as usize];
            if !node.bounds.hit(origin, inv, t_max) {
                continue;
            }
            if node.is_leaf() {
                let start = node.start as usize;
                let end = start + node.count as usize;
                for i in start..end {
                    let tri = &self.tris[self.order[i] as usize];
                    if tri.hit(origin, dir, t_min, t_max) {
                        return true;
                    }
                }
            } else {
                if sp + 2 <= stack.len() {
                    stack[sp] = node.left;
                    sp += 1;
                    stack[sp] = node.right;
                    sp += 1;
                }
            }
        }
        false
    }
}

/// Radical inverse in base 2 (van der Corput), used for low-discrepancy sampling.
fn radical_inverse_2(mut i: u32) -> f32 {
    i = i.rotate_left(16);
    i = ((i & 0x5555_5555) << 1) | ((i & 0xaaaa_aaaa) >> 1);
    i = ((i & 0x3333_3333) << 2) | ((i & 0xcccc_cccc) >> 2);
    i = ((i & 0x0f0f_0f0f) << 4) | ((i & 0xf0f0_f0f0) >> 4);
    i = ((i & 0x00ff_00ff) << 8) | ((i & 0xff00_ff00) >> 8);
    i as f32 * 2.328_306_4e-10
}

/// Compute per-vertex ambient occlusion in 0..1 (1 = open, 0 = fully occluded).
pub fn compute_vertex_ao(
    mesh: &ImportedMesh,
    samples: u32,
    distance: f32,
    bias: f32,
) -> Result<Vec<f32>> {
    if mesh.indices.is_empty() || !mesh.indices.len().is_multiple_of(3) {
        return Err(GlazeError::validation(
            "mesh has no complete triangles for AO baking",
        ));
    }
    validate_ao_params(samples, distance, bias, 32)?;
    if mesh.normals.len() != mesh.positions.len() {
        return Err(GlazeError::validation(
            "mesh normal count does not match vertex count",
        ));
    }
    let tris: Vec<Tri> = mesh
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|tri| {
            let a = mesh.positions[tri[0] as usize];
            let b = mesh.positions[tri[1] as usize];
            let c = mesh.positions[tri[2] as usize];
            let mut bounds = Aabb::empty();
            bounds.grow(a);
            bounds.grow(b);
            bounds.grow(c);
            let centroid = [
                (a[0] + b[0] + c[0]) / 3.0,
                (a[1] + b[1] + c[1]) / 3.0,
                (a[2] + b[2] + c[2]) / 3.0,
            ];
            Tri {
                a,
                b,
                c,
                bounds,
                centroid,
            }
        })
        .collect();
    let bvh = Bvh::build(tris);
    let n = samples as usize;
    let mut out = Vec::with_capacity(mesh.positions.len());
    for (vi, &pos) in mesh.positions.iter().enumerate() {
        let normal = normalize(mesh.normals[vi]);
        // Orthonormal basis around the normal.
        let up = if normal[1].abs() < 0.999 {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let tangent = normalize(cross(up, normal));
        let bitangent = cross(normal, tangent);
        let origin = [
            pos[0] + normal[0] * bias,
            pos[1] + normal[1] * bias,
            pos[2] + normal[2] * bias,
        ];
        let phase = (vi as f32) * 2.399_963_2; // golden angle per vertex decorrelates rays
        let mut visible = 0usize;
        for i in 0..n {
            let u = (i as f32 + 0.5) / n as f32;
            let v = (radical_inverse_2(i as u32) + phase / std::f32::consts::TAU).fract();
            // Cosine-weighted hemisphere sample in tangent space.
            let r = u.sqrt();
            let phi = std::f32::consts::TAU * v;
            let lx = r * phi.cos();
            let ly = r * phi.sin();
            let lz = (1.0 - u).max(0.0).sqrt();
            let dir = normalize([
                tangent[0] * lx + bitangent[0] * ly + normal[0] * lz,
                tangent[1] * lx + bitangent[1] * ly + normal[1] * lz,
                tangent[2] * lx + bitangent[2] * ly + normal[2] * lz,
            ]);
            let t_max = distance;
            let t_min = bias.max(1e-5);
            if !bvh.occluded(origin, dir, t_min, t_max) {
                visible += 1;
            }
        }
        out.push(visible as f32 / n as f32);
    }
    Ok(out)
}

/// Bake ambient occlusion for an imported mesh and return the UV-space grayscale
/// map plus bake statistics.
///
/// Each triangle is rasterised into UV space (with wrapping copies at -1/0/+1
/// tile offsets so seams stay continuous) and vertex visibility is interpolated
/// with barycentric weights. Texels not covered by any triangle stay 1.0 (open).
pub fn bake_mesh_ao_with_stats(
    mesh: &ImportedMesh,
    samples: u32,
    distance: f32,
    bias: f32,
    size: usize,
) -> Result<(Image, MeshAoStats)> {
    validate_ao_params(samples, distance, bias, size)?;
    if mesh.uvs.len() != mesh.positions.len() {
        return Err(GlazeError::validation(
            "mesh UV count does not match vertex count",
        ));
    }
    let vertex_ao = compute_vertex_ao(mesh, samples, distance, bias)?;
    let mut image = Image::new_gray(size, size, 1.0);
    let data = image.gray_data_mut();
    let size_f = size as f32;
    for tri in mesh.indices.as_chunks::<3>().0 {
        let i0 = tri[0] as usize;
        let i1 = tri[1] as usize;
        let i2 = tri[2] as usize;
        let uv0 = mesh.uvs[i0];
        let uv1 = mesh.uvs[i1];
        let uv2 = mesh.uvs[i2];
        let a0 = vertex_ao[i0];
        let a1 = vertex_ao[i1];
        let a2 = vertex_ao[i2];
        let denom = (uv1[1] - uv2[1]) * (uv0[0] - uv2[0]) + (uv2[0] - uv1[0]) * (uv0[1] - uv2[1]);
        if denom.abs() < 1e-12 {
            continue;
        }
        let inv = 1.0 / denom;
        let min_u = uv0[0].min(uv1[0]).min(uv2[0]).floor() as i32;
        let max_u = uv0[0].max(uv1[0]).max(uv2[0]).ceil() as i32;
        let min_v = uv0[1].min(uv1[1]).min(uv2[1]).floor() as i32;
        let max_v = uv0[1].max(uv1[1]).max(uv2[1]).ceil() as i32;
        for shift_v in -1..=1 {
            for shift_u in -1..=1 {
                let px0 = ((min_u + shift_u) * size as i32).max(0);
                let px1 = ((max_u + shift_u) * size as i32).min(size as i32 - 1);
                let py0 = ((min_v + shift_v) * size as i32).max(0);
                let py1 = ((max_v + shift_v) * size as i32).min(size as i32 - 1);
                if px0 > px1 || py0 > py1 {
                    continue;
                }
                for py in py0..=py1 {
                    let v = (py as f32 + 0.5) / size_f - shift_v as f32;
                    for px in px0..=px1 {
                        let u = (px as f32 + 0.5) / size_f - shift_u as f32;
                        let w0 = ((uv1[1] - uv2[1]) * (u - uv2[0])
                            + (uv2[0] - uv1[0]) * (v - uv2[1]))
                            * inv;
                        let w1 = ((uv2[1] - uv0[1]) * (u - uv2[0])
                            + (uv0[0] - uv2[0]) * (v - uv2[1]))
                            * inv;
                        let w2 = 1.0 - w0 - w1;
                        if w0 >= -1e-5 && w1 >= -1e-5 && w2 >= -1e-5 {
                            let ao = (w0 * a0 + w1 * a1 + w2 * a2).clamp(0.0, 1.0);
                            data[(py as usize) * size + px as usize] = ao;
                        }
                    }
                }
            }
        }
    }
    let (min_ao, max_ao, mean_ao) = if vertex_ao.is_empty() {
        (1.0, 1.0, 1.0)
    } else {
        let mut min = f32::INFINITY;
        let mut max = f32::NEG_INFINITY;
        let mut sum = 0.0f32;
        for &v in &vertex_ao {
            min = min.min(v);
            max = max.max(v);
            sum += v;
        }
        (min, max, sum / vertex_ao.len() as f32)
    };
    let occluded_vertices = vertex_ao.iter().filter(|&&v| v < 0.98).count();
    let stats = MeshAoStats {
        vertices: mesh.positions.len(),
        triangles: mesh.indices.len() / 3,
        samples,
        distance,
        bias,
        size,
        occluded_vertices,
        min_vertex_ao: min_ao,
        max_vertex_ao: max_ao,
        mean_vertex_ao: mean_ao,
    };
    Ok((image, stats))
}

/// Bake ambient occlusion for an imported mesh into a UV-space grayscale map.
pub fn bake_mesh_ao(
    mesh: &ImportedMesh,
    samples: u32,
    distance: f32,
    bias: f32,
    size: usize,
) -> Result<Image> {
    Ok(bake_mesh_ao_with_stats(mesh, samples, distance, bias, size)?.0)
}
