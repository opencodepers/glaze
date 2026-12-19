//! Deterministic graph evaluation and node implementations.
//!
//! Evaluation proceeds in deterministic topological order (ready nodes visited by
//! ascending id). Every node reads its inputs through wrapping samplers, every
//! generator is periodic on the unit tile, and the final [`Evaluation::material`]
//! holds the complete PBR map set.

use crate::color::{hsv_to_rgb, rgb_to_hsv, sample_curve, sample_stops, sample_stops_linear};
use crate::error::{GlazeError, Result};
use crate::graph::Project;
use crate::image::Image;
use crate::nodes::{node_spec, DataType, NodeCategory, NodeSpec, Params};
use crate::noise::{
    billow, fbm, hash_cell, perlin01, perlin_signed, ridged, simplex01, turbulence, value01,
    worley,
};
use std::collections::BTreeMap;
use std::f32::consts::TAU;

/// Canonical map keys of an exported material.
pub const MAP_KEYS: [&str; 7] = ["basecolor", "height", "normal", "roughness", "metallic", "ao", "orm"];

/// The complete PBR map set resolved from a graph.
#[derive(Debug, Clone)]
pub struct MaterialMaps {
    /// Base colour (sRGB-encoded RGB, alpha 1).
    pub base_color: Image,
    /// Linear height field.
    pub height: Image,
    /// Tangent-space normal map in the OpenGL convention (green = up), RGB encoded.
    pub normal: Image,
    /// Linear roughness.
    pub roughness: Image,
    /// Linear metallic mask.
    pub metallic: Image,
    /// Linear ambient occlusion.
    pub ao: Image,
    /// Packed ORM: R = AO, G = roughness, B = metallic.
    pub orm: Image,
}

impl MaterialMaps {
    /// Look up a map by export key (`basecolor`, `height`, `normal`, `roughness`, `metallic`, `ao`, `orm`).
    pub fn map(&self, key: &str) -> Option<&Image> {
        match key {
            "basecolor" | "base_color" => Some(&self.base_color),
            "height" => Some(&self.height),
            "normal" => Some(&self.normal),
            "roughness" => Some(&self.roughness),
            "metallic" => Some(&self.metallic),
            "ao" => Some(&self.ao),
            "orm" => Some(&self.orm),
            _ => None,
        }
    }

    /// All maps in canonical export order.
    pub fn maps(&self) -> [(&'static str, &Image); 7] {
        [
            ("basecolor", &self.base_color),
            ("height", &self.height),
            ("normal", &self.normal),
            ("roughness", &self.roughness),
            ("metallic", &self.metallic),
            ("ao", &self.ao),
            ("orm", &self.orm),
        ]
    }
}

/// Result of evaluating a project at a given resolution.
#[derive(Debug, Clone)]
pub struct Evaluation {
    /// Size of the square maps in pixels.
    pub resolution: usize,
    /// Output images of every evaluated node, keyed by `(node id, output port)`.
    pub outputs: BTreeMap<(String, String), Image>,
    /// Final PBR map set resolved from the material node or output markers.
    pub material: MaterialMaps,
    /// Node ids in the deterministic order they were evaluated.
    pub order: Vec<String>,
}

/// Evaluate a validated project. `resolution` overrides the project resolution when set.
/// Same project + same seed + same resolution = bit-identical images.
pub fn evaluate(project: &Project, resolution: Option<usize>) -> Result<Evaluation> {
    project.validate_strict()?;
    let size = resolution.unwrap_or(project.resolution as usize);
    if !(crate::graph::MIN_RESOLUTION as usize..=crate::graph::MAX_RESOLUTION as usize).contains(&size) {
        return Err(GlazeError::usage(format!(
            "resolution {size} is outside the allowed range {}..={}",
            crate::graph::MIN_RESOLUTION,
            crate::graph::MAX_RESOLUTION
        )));
    }
    let order = project.topological_order()?;
    let compiled = project.compiled_params()?;
    let scale = size as f32 / 512.0;
    let project_seed = fold_seed(project.seed);

    let mut outputs: BTreeMap<(String, String), Image> = BTreeMap::new();
    for node_id in &order {
        let (spec, params) = compiled
            .get(node_id)
            .ok_or_else(|| GlazeError::evaluation(format!("no compiled params for '{node_id}'")))?;
        // Snapshot this node's inputs into an owned map. Cloning an input buffer is much
        // cheaper than the complexity of self-referential borrows across the cache.
        let mut inputs: BTreeMap<String, Image> = BTreeMap::new();
        for port in spec.inputs {
            if let Some(conn) = project.input_connection(node_id, port.name) {
                if let Some(img) = outputs.get(&(conn.from_node.clone(), conn.from_port.clone())) {
                    inputs.insert(port.name.to_string(), img.clone());
                }
            }
        }
        let produced = {
            let get = |port: &str| -> Option<&Image> { inputs.get(port) };
            eval_node(spec, node_id, params, &get, size, size, scale, project_seed)
                .map_err(|e| e.with_node(node_id.clone()))?
        };
        if produced.len() != spec.outputs.len() {
            return Err(GlazeError::evaluation(format!(
                "internal error: node '{}' ({}) returned {} outputs, expected {}",
                node_id,
                spec.id,
                produced.len(),
                spec.outputs.len()
            ))
            .with_node(node_id.clone()));
        }
        for (pspec, image) in spec.outputs.iter().zip(produced) {
            outputs.insert((node_id.clone(), pspec.name.to_string()), image);
        }
    }

    let material = resolve_material(project, &outputs)?;
    Ok(Evaluation { resolution: size, outputs, material, order })
}

fn resolve_material(
    project: &Project,
    outputs: &BTreeMap<(String, String), Image>,
) -> Result<MaterialMaps> {
    let get_output = |id: &str, port: &str| -> Result<Image> {
        outputs
            .get(&(id.to_string(), port.to_string()))
            .cloned()
            .ok_or_else(|| {
                GlazeError::evaluation(format!("missing evaluated output '{id}.{port}'"))
                    .with_node(id)
                    .with_port(port)
            })
    };
    let material_node = project.nodes.iter().find(|n| n.node_type == "material");
    if let Some(m) = material_node {
        return Ok(MaterialMaps {
            base_color: get_output(&m.id, "base_color")?,
            height: get_output(&m.id, "height")?,
            normal: get_output(&m.id, "normal")?,
            roughness: get_output(&m.id, "roughness")?,
            metallic: get_output(&m.id, "metallic")?,
            ao: get_output(&m.id, "ao")?,
            orm: get_output(&m.id, "packed_orm")?,
        });
    }

    // Fallback: output marker nodes.
    let marker_input = |node_type: &str| -> Result<Image> {
        let node = project
            .nodes
            .iter()
            .find(|n| n.node_type == node_type)
            .ok_or_else(|| GlazeError::evaluation(format!("missing output node '{node_type}'")))?;
        let conn = project.input_connection(&node.id, "in").ok_or_else(|| {
            GlazeError::evaluation(format!("output node '{}' has no input image", node.id))
                .with_node(node.id.clone())
                .with_port("in")
        })?;
        outputs
            .get(&(conn.from_node.clone(), conn.from_port.clone()))
            .cloned()
            .ok_or_else(|| {
                GlazeError::evaluation(format!("missing evaluated input for '{node_type}'"))
                    .with_node(conn.from_node.clone())
                    .with_port(conn.from_port.clone())
            })
    };
    let base_color = marker_input("pbr_base_color")?.to_rgba();
    let height = marker_input("pbr_height")?.to_gray();
    let roughness = marker_input("pbr_roughness")?.to_gray();
    let metallic = marker_input("pbr_metallic")?.to_gray();
    let ao = marker_input("pbr_ao")?.to_gray();
    let normal = compute_normal(&height, 4.0);
    let orm = pack_orm(&ao, &roughness, &metallic, ao.width, ao.height);
    Ok(MaterialMaps { base_color, height, normal, roughness, metallic, ao, orm })
}

fn pack_orm(ao: &Image, roughness: &Image, metallic: &Image, w: usize, h: usize) -> Image {
    let mut out = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
    for i in 0..w * h {
        out.rgba_data_mut()[i] = [
            ao.gray_data()[i].clamp(0.0, 1.0),
            roughness.gray_data()[i].clamp(0.0, 1.0),
            metallic.gray_data()[i].clamp(0.0, 1.0),
            1.0,
        ];
    }
    out
}

fn fold_seed(seed: u64) -> u32 {
    (seed ^ (seed >> 32)) as u32
}

fn node_seed(project_seed: u32, node_id: &str, param_seed: i64) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in node_id.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h ^ project_seed.rotate_left(13) ^ (param_seed as u32).wrapping_mul(0x9e37_79b1)
}

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn contrast(v: f32, c: f32) -> f32 {
    clamp01((v - 0.5) * c + 0.5)
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    if (e1 - e0).abs() < 1e-8 {
        return if x >= e1 { 1.0 } else { 0.0 };
    }
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn frac(v: f32) -> f32 {
    v - v.floor()
}

#[allow(clippy::too_many_arguments)]
fn eval_node<'a>(
    spec: &NodeSpec,
    node_id: &str,
    p: &Params,
    input: &dyn Fn(&str) -> Option<&'a Image>,
    width: usize,
    height: usize,
    scale: f32,
    project_seed: u32,
) -> Result<Vec<Image>> {
    let req = |port: &str| -> Result<&Image> {
        input(port).ok_or_else(|| {
            GlazeError::evaluation(format!(
                "node '{node_id}' ({}) is missing required input '{port}'",
                spec.id
            ))
        })
    };
    let seed = |salt: i64| node_seed(project_seed, node_id, salt);
    let w = width;
    let h = height;

    let gray = |f: &dyn Fn(f32, f32) -> f32| -> Image {
        let mut img = Image::new_gray(w, h, 0.0);
        let data = img.gray_data_mut();
        let mut idx = 0;
        for y in 0..h {
            let v = (y as f32 + 0.5) / h as f32;
            for x in 0..w {
                let u = (x as f32 + 0.5) / w as f32;
                data[idx] = f(u, v).clamp(0.0, 1.0);
                idx += 1;
            }
        }
        img
    };
    let _color = |f: &dyn Fn(f32, f32) -> [f32; 3]| -> Image {
        let mut img = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
        let data = img.rgba_data_mut();
        let mut idx = 0;
        for y in 0..h {
            let v = (y as f32 + 0.5) / h as f32;
            for x in 0..w {
                let u = (x as f32 + 0.5) / w as f32;
                let c = f(u, v);
                data[idx] = [clamp01(c[0]), clamp01(c[1]), clamp01(c[2]), 1.0];
                idx += 1;
            }
        }
        img
    };

    let out: Image = match spec.id {
        "uniform" => Image::new_gray(w, h, p.float("value")),
        "gradient" => {
            let (dx, dy) = lattice_direction(p.float("angle"), p.int("repeat") as i32);
            let phase = p.float("phase");
            gray(&|u, v| {
                let t = dx as f32 * u + dy as f32 * v + phase;
                0.5 - 0.5 * (TAU * t).cos()
            })
        }
        "radial" => {
            let cx = p.float("center_x");
            let cy = p.float("center_y");
            let radius = p.float("radius");
            let falloff = p.float("falloff");
            let mode = p.text("mode").to_string();
            gray(&|u, v| {
                let dx = u - cx - (u - cx).round();
                let dy = v - cy - (v - cy).round();
                let d = (dx * dx + dy * dy).sqrt();
                match mode.as_str() {
                    "linear" => (1.0 - d / radius).clamp(0.0, 1.0),
                    "ring" => {
                        let t = (1.0 - ((d / radius - 0.55).abs() * 2.2)).clamp(0.0, 1.0);
                        t.powf(falloff)
                    }
                    _ => (1.0 - d / radius).clamp(0.0, 1.0).powf(falloff),
                }
            })
        }
        "shape" => {
            let kind = p.text("shape").to_string();
            let rx = p.int("repeat_x") as f32;
            let ry = p.int("repeat_y") as f32;
            let size = p.float("size");
            let soft = p.float("softness");
            let ang = p.float("rotation").to_radians();
            let (sa, ca) = ang.sin_cos();
            gray(&|u, v| {
                let fx = frac(u * rx) - 0.5;
                let fy = frac(v * ry) - 0.5;
                let x = fx * ca - fy * sa;
                let y = fx * sa + fy * ca;
                let r = (size * 0.5).max(1e-4);
                let d = match kind.as_str() {
                    "square" => x.abs().max(y.abs()) / r,
                    "diamond" => (x.abs() + y.abs()) / r,
                    "ring" => (x.hypot(y) - 0.72 * r).abs() / (0.28 * r),
                    "cross" => {
                        let d1 = x.abs().max(y.abs() / 0.35);
                        let d2 = (x.abs() / 0.35).max(y.abs());
                        d1.min(d2) / r
                    }
                    "triangle" => {
                        let yy = y.clamp(-r, r);
                        let half = (yy + r) * 0.5 / r * r * 1.08;
                        let dx = if half > 1e-5 { x.abs() / half } else { 10.0 };
                        dx.max(-yy / r).max(yy / r)
                    }
                    _ => x.hypot(y) / r,
                };
                if soft <= 1e-5 {
                    if d <= 1.0 { 1.0 } else { 0.0 }
                } else {
                    let e = (soft / r).max(1e-4);
                    smoothstep(1.0 + e * 0.5, 1.0 - e * 0.5, d)
                }
            })
        }
        "bricks" => {
            let rows = p.int("rows") as i32;
            let cols = p.int("cols") as i32;
            let offset = p.float("offset");
            let gap = p.float("gap");
            let bevel = p.float("bevel");
            let variation = p.float("variation");
            let s = seed(p.int("seed"));
            gray(&|u, v| {
                let rowf = v * rows as f32;
                let row = rowf.floor() as i32;
                let fy = rowf - row as f32;
                let shift = if row.rem_euclid(2) == 1 { offset } else { 0.0 };
                let colf = u * cols as f32 + shift;
                let col = colf.floor() as i32;
                let fx = colf - col as f32;
                let dx = fx.min(1.0 - fx);
                let dy = fy.min(1.0 - fy);
                let edge = dx.min(dy) - gap * 0.5;
                let mask = smoothstep(0.0, bevel, edge);
                if mask <= 0.0 {
                    0.0
                } else {
                    let rnd = hash_cell(col, row, 4096, s) as f32 / 4_294_967_296.0;
                    clamp01(mask * (1.0 - variation * 0.5 + variation * rnd))
                }
            })
        }
        "tiles" => {
            let rows = p.int("rows") as i32;
            let cols = p.int("cols") as i32;
            let gap = p.float("gap");
            let bevel = p.float("bevel");
            let round = p.float("roundness");
            let variation = p.float("variation");
            let s = seed(p.int("seed"));
            gray(&|u, v| {
                let cf = u * cols as f32;
                let rf = v * rows as f32;
                let col = cf.floor() as i32;
                let row = rf.floor() as i32;
                let fx = cf - col as f32;
                let fy = rf - row as f32;
                let qx = (fx - 0.5).abs() - (0.5 - round);
                let qy = (fy - 0.5).abs() - (0.5 - round);
                let dist = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - round;
                let mask = smoothstep(0.0, bevel, -(dist + gap * 0.5));
                if mask <= 0.0 {
                    0.0
                } else {
                    let rnd = hash_cell(col, row, 4096, s ^ 0x51ed) as f32 / 4_294_967_296.0;
                    clamp01(mask * (1.0 - variation * 0.5 + variation * rnd))
                }
            })
        }
        "hex" => {
            let rows = (p.int("rows") as i32).max(2);
            let rows = if rows % 2 == 1 { rows + 1 } else { rows };
            let cols = p.int("columns") as i32;
            let gap = p.float("gap");
            let bevel = p.float("bevel");
            let variation = p.float("variation");
            let s = seed(p.int("seed"));
            gray(&|u, v| {
                let x = u * cols as f32;
                let y = v * rows as f32;
                let base_row = y.floor() as i32;
                let mut d1 = f32::MAX;
                let mut d2 = f32::MAX;
                let mut best = (0i32, 0i32);
                for rr in (base_row - 1)..=(base_row + 1) {
                    let rw = rr.rem_euclid(rows);
                    let odd = (rw & 1) as f32;
                    let col_est = (x - 0.5 * odd).floor() as i32;
                    for cc in (col_est - 1)..=(col_est + 2) {
                        let cx = cc as f32 + 0.5 + 0.5 * odd;
                        let cy = rr as f32 + 0.5;
                        let d = (x - cx).hypot(y - cy);
                        if d < d1 {
                            d2 = d1;
                            d1 = d;
                            best = (cc, rr);
                        } else if d < d2 {
                            d2 = d;
                        }
                    }
                }
                let edge = d2 - d1;
                let mask = smoothstep(gap, gap + bevel, edge);
                if mask <= 0.0 {
                    0.0
                } else {
                    let rnd = hash_cell(best.0, best.1, 4096, s ^ 0x9e37) as f32 / 4_294_967_296.0;
                    clamp01(mask * (1.0 - variation * 0.5 + variation * rnd))
                }
            })
        }
        "checker" => {
            let cols = p.int("cols") as f32;
            let rows = p.int("rows") as f32;
            let flip = p.float("phase") > 0.5;
            gray(&|u, v| {
                let c = ((u * cols).floor() as i64 + (v * rows).floor() as i64).rem_euclid(2);
                let val = if c == 1 { 1.0 } else { 0.0 };
                if flip { 1.0 - val } else { val }
            })
        }
        "perlin" => {
            let sc = p.int("scale") as i32;
            let c = p.float("contrast");
            let s = seed(p.int("seed"));
            gray(&|u, v| contrast(perlin01(u, v, sc, s), c))
        }
        "simplex" => {
            let sc = p.int("scale") as i32;
            let c = p.float("contrast");
            let s = seed(p.int("seed"));
            gray(&|u, v| contrast(simplex01(u, v, sc, s), c))
        }
        "value_noise" => {
            let sc = p.int("scale") as i32;
            let c = p.float("contrast");
            let s = seed(p.int("seed"));
            gray(&|u, v| contrast(value01(u, v, sc, s), c))
        }
        "voronoi" => {
            let sc = p.int("scale") as i32;
            let jitter = p.float("jitter");
            let c = p.float("contrast");
            let s = seed(p.int("seed"));
            let mode = p.text("mode").to_string();
            gray(&|u, v| {
                let cell = worley(u, v, sc, jitter, s);
                let raw = match mode.as_str() {
                    "f2-f1" => clamp01((cell.d2 - cell.d1) * 1.8),
                    "cell" => cell.cell,
                    _ => clamp01(cell.d1 * 1.4),
                };
                contrast(raw, c)
            })
        }
        "fbm" => {
            let sc = p.int("scale") as i32;
            let oc = p.int("octaves") as i32;
            let gain = p.float("gain");
            let s = seed(p.int("seed"));
            let c = p.float("contrast");
            gray(&|u, v| contrast(fbm(u, v, sc, oc, gain, s), c))
        }
        "ridged" => {
            let sc = p.int("scale") as i32;
            let oc = p.int("octaves") as i32;
            let gain = p.float("gain");
            let s = seed(p.int("seed"));
            let c = p.float("contrast");
            gray(&|u, v| contrast(ridged(u, v, sc, oc, gain, s), c))
        }
        "turbulence" => {
            let sc = p.int("scale") as i32;
            let oc = p.int("octaves") as i32;
            let gain = p.float("gain");
            let s = seed(p.int("seed"));
            let c = p.float("contrast");
            gray(&|u, v| contrast(turbulence(u, v, sc, oc, gain, s), c))
        }
        "clouds" => {
            let sc = p.int("scale") as i32;
            let oc = p.int("octaves") as i32;
            let gain = p.float("gain");
            let s = seed(p.int("seed"));
            let c = p.float("contrast");
            gray(&|u, v| contrast(billow(u, v, sc, oc, gain, s), c))
        }
        "wave" => {
            let (dx, dy) = lattice_direction(p.float("angle"), p.int("frequency") as i32);
            let phase = p.float("phase");
            let kind = p.text("wave_type").to_string();
            let warp = p.float("warp");
            let wsc = p.int("warp_scale") as i32;
            let s = seed(p.int("seed"));
            gray(&|u, v| {
                let mut t = dx as f32 * u + dy as f32 * v + phase;
                if warp > 0.0 {
                    t += warp * 0.5 * perlin_signed(u, v, wsc, s) * 1.6;
                }
                match kind.as_str() {
                    "triangle" => 1.0 - (2.0 * frac(t) - 1.0).abs(),
                    "saw" => frac(t),
                    _ => 0.5 - 0.5 * (TAU * t).cos(),
                }
            })
        }
        "blur" => {
            let img = req("in")?;
            blur_gray(img, p.float("radius") * scale)
        }
        "directional_blur" => {
            let img = req("in")?;
            let radius = p.float("radius") * scale;
            let angle = p.float("angle").to_radians();
            let samples = p.int("samples").max(2) as usize;
            let (sa, ca) = angle.sin_cos();
            let mut out = Image::new_gray(w, h, 0.0);
            let data = out.gray_data_mut();
            let inv_w = 1.0 / w as f32;
            let inv_h = 1.0 / h as f32;
            let mut idx = 0;
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let mut sum = 0.0;
                    for i in 0..samples {
                        let t = (i as f32 / (samples - 1) as f32 - 0.5) * 2.0 * radius;
                        sum += img.sample_channel(u + t * ca * inv_w, v + t * sa * inv_h, 0);
                    }
                    data[idx] = (sum / samples as f32).clamp(0.0, 1.0);
                    idx += 1;
                }
            }
            out
        }
        "sharpen" => {
            let img = req("in")?;
            let blurred = blur_gray(img, p.float("radius") * scale);
            let amount = p.float("amount");
            let mut out = Image::new_gray(w, h, 0.0);
            for i in 0..w * h {
                let x = img.gray_data()[i];
                let b = blurred.gray_data()[i];
                out.gray_data_mut()[i] = clamp01(x + amount * (x - b));
            }
            out
        }
        "high_pass" => {
            let img = req("in")?;
            let blurred = blur_gray(img, p.float("radius") * scale);
            let intensity = p.float("intensity");
            let mut out = Image::new_gray(w, h, 0.0);
            for i in 0..w * h {
                let x = img.gray_data()[i];
                let b = blurred.gray_data()[i];
                out.gray_data_mut()[i] = clamp01(0.5 + (x - b) * intensity);
            }
            out
        }
        "emboss" => {
            let img = req("in")?;
            let ang = p.float("angle").to_radians();
            let strength = p.float("strength");
            let (lx, ly) = (ang.cos(), ang.sin());
            let mut out = Image::new_gray(w, h, 0.0);
            for y in 0..h {
                for x in 0..w {
                    let (gx, gy) = sobel_gray(img, x as isize, y as isize);
                    // gx, gy are normalised by 8 so a 0..1 step across two pixels gives ~0.5.
                    let lit = 0.5 - strength * 0.5 * (gx * lx + gy * ly) * 2.0;
                    out.gray_data_mut()[y * w + x] = clamp01(lit);
                }
            }
            out
        }
        "edge_detect" => {
            let img = req("in")?;
            let strength = p.float("strength");
            let mode = p.text("mode").to_string();
            let mut out = Image::new_gray(w, h, 0.0);
            for y in 0..h {
                for x in 0..w {
                    let (xi, yi) = (x as isize, y as isize);
                    let val = if mode == "laplacian" {
                        let c = img.channel(xi, yi, 0);
                        let n = img.channel(xi, yi - 1, 0);
                        let s = img.channel(xi, yi + 1, 0);
                        let e = img.channel(xi + 1, yi, 0);
                        let wv = img.channel(xi - 1, yi, 0);
                        ((4.0 * c - n - s - e - wv).abs() / 4.0) * strength * 2.0
                    } else {
                        let (gx, gy) = sobel_gray(img, xi, yi);
                        gx.hypot(gy) * strength * 2.0
                    };
                    out.gray_data_mut()[y * w + x] = clamp01(val);
                }
            }
            out
        }
        "levels" => {
            let img = req("in")?;
            let in_low = p.float("in_low");
            let in_high = p.float("in_high");
            let gamma = p.float("gamma");
            let out_low = p.float("out_low");
            let out_high = p.float("out_high");
            let denom = in_high - in_low;
            let mut out = Image::new_gray(w, h, 0.0);
            for i in 0..w * h {
                let x = img.gray_data()[i];
                let t = if denom.abs() < 1e-6 {
                    if x >= in_high { 1.0 } else { 0.0 }
                } else {
                    ((x - in_low) / denom).clamp(0.0, 1.0)
                };
                let t = t.powf(1.0 / gamma);
                out.gray_data_mut()[i] = clamp01(out_low + (out_high - out_low) * t);
            }
            out
        }
        "brightness_contrast" => {
            let img = req("in")?;
            let b = p.float("brightness");
            let c = p.float("contrast");
            let mut out = Image::new_gray(w, h, 0.0);
            for i in 0..w * h {
                out.gray_data_mut()[i] = clamp01((img.gray_data()[i] - 0.5) * c + 0.5 + b);
            }
            out
        }
        "invert" => {
            let img = req("in")?;
            let mut out = Image::new_gray(w, h, 0.0);
            for i in 0..w * h {
                out.gray_data_mut()[i] = 1.0 - img.gray_data()[i];
            }
            out
        }
        "threshold" => {
            let img = req("in")?;
            let t = p.float("threshold");
            let soft = p.float("softness");
            let mut out = Image::new_gray(w, h, 0.0);
            for i in 0..w * h {
                let x = img.gray_data()[i];
                out.gray_data_mut()[i] = if soft <= 1e-6 {
                    if x >= t { 1.0 } else { 0.0 }
                } else {
                    smoothstep(t - soft, t + soft, x)
                };
            }
            out
        }
        "curve" => {
            let img = req("in")?;
            let pts = p.curve("points");
            let strength = p.float("strength");
            let mut out = Image::new_gray(w, h, 0.0);
            for i in 0..w * h {
                let x = img.gray_data()[i];
                let y = sample_curve(&pts, x);
                out.gray_data_mut()[i] = clamp01(x + (y - x) * strength);
            }
            out
        }
        "gradient_map" => {
            let img = req("in")?;
            let stops = p.stops("stops");
            let mut out = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
            for i in 0..w * h {
                let c = sample_stops_linear(&stops, img.gray_data()[i]);
                out.rgba_data_mut()[i] = [c[0], c[1], c[2], 1.0];
            }
            out
        }
        "posterize" => {
            let img = req("in")?;
            let steps = p.int("steps").max(2) as f32;
            let mut out = Image::new_gray(w, h, 0.0);
            for i in 0..w * h {
                let x = img.gray_data()[i];
                let q = ((x * (steps - 1.0) + 0.5).floor() / (steps - 1.0)).clamp(0.0, 1.0);
                out.gray_data_mut()[i] = q;
            }
            out
        }
        "blend" => {
            let a = req("a")?.to_rgba();
            let b = req("b")?.to_rgba();
            let mask = input("mask");
            let mode = p.text("mode").to_string();
            let opacity = p.float("opacity");
            let mut out = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
            for i in 0..w * h {
                let m = mask.map(|im| im.gray_data()[i]).unwrap_or(1.0);
                let eff = opacity * m;
                let ca = a.rgba_data()[i];
                let cb = b.rgba_data()[i];
                let mut c = [0.0f32; 4];
                for k in 0..3 {
                    let (r, _) = blend_channel(ca[k], cb[k], m, eff, &mode);
                    c[k] = clamp01(r);
                }
                c[3] = 1.0;
                out.rgba_data_mut()[i] = c;
            }
            out
        }
        "blend_gray" => {
            let a = req("a")?;
            let b = req("b")?;
            let mask = input("mask");
            let mode = p.text("mode").to_string();
            let opacity = p.float("opacity");
            let mut out = Image::new_gray(w, h, 0.0);
            for i in 0..w * h {
                let m = mask.map(|im| im.gray_data()[i]).unwrap_or(1.0);
                let eff = opacity * m;
                let (r, _) = blend_channel(a.gray_data()[i], b.gray_data()[i], m, eff, &mode);
                out.gray_data_mut()[i] = clamp01(r);
            }
            out
        }
        "warp" | "warp_color" => {
            let is_color = spec.id == "warp_color";
            let img = req("image")?.to_rgba();
            let wx = req("warp_x")?;
            let wy = input("warp_y");
            let amount = p.float("amount");
            let mut out = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
            let mut idx = 0;
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let dx = (wx.sample_channel(u, v, 0) - 0.5) * 2.0 * amount;
                    let dy = match wy {
                        Some(map) => (map.sample_channel(u, v, 0) - 0.5) * 2.0 * amount,
                        None => (wx.sample_channel(v, u, 0) - 0.5) * 2.0 * amount,
                    };
                    let c = img.sample(u + dx, v + dy);
                    out.rgba_data_mut()[idx] = [clamp01(c[0]), clamp01(c[1]), clamp01(c[2]), 1.0];
                    idx += 1;
                }
            }
            if is_color {
                out
            } else {
                out.to_gray()
            }
        }
        "directional_warp" => {
            let img = req("image")?;
            let map = req("warp_map")?;
            let strength = p.float("strength");
            let ang = p.float("angle").to_radians();
            let (sa, ca) = ang.sin_cos();
            let mut out = Image::new_gray(w, h, 0.0);
            let mut idx = 0;
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let off = (map.sample_channel(u, v, 0) - 0.5) * 2.0 * strength;
                    out.gray_data_mut()[idx] = clamp01(img.sample_channel(u + off * ca, v + off * sa, 0));
                    idx += 1;
                }
            }
            out
        }
        "tile_sampler" => {
            let img = req("image")?.to_rgba();
            let rx = p.int("repeat_x") as f32;
            let ry = p.int("repeat_y") as f32;
            let ox = p.float("offset_x");
            let oy = p.float("offset_y");
            let variation = p.float("variation");
            let allow_rotate = p.bool("rotate");
            let allow_flip = p.bool("flip");
            let s0 = seed(p.int("seed"));
            let mut out = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
            let mut idx = 0;
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let tx = (u * rx).floor() as i32;
                    let ty = (v * ry).floor() as i32;
                    let mut lx = frac(u * rx) - 0.5;
                    let mut ly = frac(v * ry) - 0.5;
                    let hsh = hash_cell(tx, ty, 4096, s0);
                    let rot = if allow_rotate { (hsh >> 4) & 3 } else { 0 };
                    let flip = allow_flip && ((hsh >> 8) & 1 == 1);
                    if flip {
                        lx = -lx;
                    }
                    for _ in 0..rot {
                        let nx = -ly;
                        let ny = lx;
                        lx = nx;
                        ly = ny;
                    }
                    let su = (lx + 0.5 + ox).rem_euclid(1.0);
                    let sv = (ly + 0.5 + oy).rem_euclid(1.0);
                    let c = img.sample(su, sv);
                    let v1 = (hsh >> 16) as f32 / 65536.0 - 0.5;
                    let v2 = (hash_cell(tx, ty, 4096, s0 ^ 0xa5a5) >> 16) as f32 / 65536.0 - 0.5;
                    let mut rgb = [c[0], c[1], c[2]];
                    if variation > 0.0 {
                        let mut hsv = rgb_to_hsv(rgb);
                        hsv[0] = (hsv[0] + v2 * variation * 40.0).rem_euclid(360.0);
                        hsv[2] = clamp01(hsv[2] * (1.0 + v1 * variation * 0.8));
                        rgb = hsv_to_rgb(hsv);
                    }
                    out.rgba_data_mut()[idx] = [clamp01(rgb[0]), clamp01(rgb[1]), clamp01(rgb[2]), 1.0];
                    idx += 1;
                }
            }
            out
        }
        "transform" => {
            let img = req("image")?.to_rgba();
            let sx = p.float("scale_x");
            let sy = p.float("scale_y");
            let ox = p.float("offset_x");
            let oy = p.float("offset_y");
            let ang = -p.float("angle").to_radians();
            let (sa, ca) = ang.sin_cos();
            let mut out = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
            let mut idx = 0;
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let px = (u - 0.5 - ox) / sx;
                    let py = (v - 0.5 - oy) / sy;
                    let rx = px * ca - py * sa + 0.5;
                    let ry = px * sa + py * ca + 0.5;
                    let c = img.sample(rx, ry);
                    out.rgba_data_mut()[idx] = [clamp01(c[0]), clamp01(c[1]), clamp01(c[2]), 1.0];
                    idx += 1;
                }
            }
            out
        }
        "hsv" => {
            let img = req("in")?.to_rgba();
            let hd = p.float("hue");
            let sm = p.float("saturation");
            let vm = p.float("value");
            let mut out = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
            for i in 0..w * h {
                let c = img.rgba_data()[i];
                let mut hsv = rgb_to_hsv([c[0], c[1], c[2]]);
                hsv[0] = (hsv[0] + hd).rem_euclid(360.0);
                hsv[1] = clamp01(hsv[1] * sm);
                hsv[2] = clamp01(hsv[2] * vm);
                let rgb = hsv_to_rgb(hsv);
                out.rgba_data_mut()[i] = [rgb[0], rgb[1], rgb[2], 1.0];
            }
            out
        }
        "color_ramp" => {
            let img = req("in")?;
            let stops = p.stops("stops");
            let mode = p.text("mode").to_string();
            let mut out = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
            for i in 0..w * h {
                let c = sample_stops(&stops, img.gray_data()[i], &mode);
                out.rgba_data_mut()[i] = [c[0], c[1], c[2], 1.0];
            }
            out
        }
        "pbr_normal" => {
            let height_img = req("height")?;
            compute_normal(height_img, p.float("strength"))
        }
        "ambient_occlusion" => {
            let height_img = req("height")?;
            let blurred = blur_gray(height_img, p.float("radius") * scale);
            let intensity = p.float("intensity");
            let mut out = Image::new_gray(w, h, 0.0);
            for i in 0..w * h {
                let hgt = height_img.gray_data()[i];
                let avg = blurred.gray_data()[i];
                let cavity = (avg - hgt).max(0.0);
                out.gray_data_mut()[i] = clamp01(1.0 - cavity * intensity);
            }
            out
        }
        "material" => {
            let base = req("base_color")?.to_rgba();
            let height_img = req("height")?.clone();
            let normal = match input("normal") {
                Some(n) => n.to_rgba(),
                None => compute_normal(&height_img, p.float("normal_strength")),
            };
            let roughness = req("roughness")?.clone();
            let metallic = req("metallic")?.clone();
            let ao = req("ao")?.clone();
            let orm = pack_orm(&ao, &roughness, &metallic, w, h);
            return Ok(vec![base, height_img, normal, roughness, metallic, ao, orm]);
        }
        "pbr_base_color" | "pbr_height" | "pbr_roughness" | "pbr_metallic" | "pbr_ao" => {
            // Terminal markers: inputs are validated, evaluated and then read by resolve_material.
            let _ = req("in")?;
            return Ok(vec![]);
        }
        other => {
            return Err(GlazeError::evaluation(format!(
                "node type '{other}' is declared but has no implementation"
            )));
        }
    };
    Ok(vec![out])
}

/// Quantise a direction to an integer lattice vector for the given cycle count.
fn lattice_direction(angle_deg: f32, repeat: i32) -> (i32, i32) {
    let a = angle_deg.to_radians();
    let r = repeat.max(1);
    let mut dx = (a.cos() * r as f32).round() as i32;
    let dy = (a.sin() * r as f32).round() as i32;
    if dx == 0 && dy == 0 {
        dx = r;
    }
    (dx, dy)
}

fn blend_channel(a: f32, b: f32, _mask: f32, eff: f32, mode: &str) -> (f32, f32) {
    let f = match mode {
        "mix" => return (a + (b - a) * eff, 0.0),
        "add" => clamp01(a + b),
        "multiply" => a * b,
        "screen" => 1.0 - (1.0 - a) * (1.0 - b),
        "overlay" => {
            if a < 0.5 {
                2.0 * a * b
            } else {
                1.0 - 2.0 * (1.0 - a) * (1.0 - b)
            }
        }
        "subtract" => clamp01(a - b),
        "difference" => (a - b).abs(),
        "min" | "darken" => a.min(b),
        "max" | "lighten" => a.max(b),
        "soft_light" => {
            if b <= 0.5 {
                a - (1.0 - 2.0 * b) * a * (1.0 - a)
            } else {
                let d = if a <= 0.25 {
                    ((16.0 * a - 12.0) * a + 4.0) * a
                } else {
                    a.sqrt()
                };
                a + (2.0 * b - 1.0) * (d - a)
            }
        }
        "hard_light" => {
            if b < 0.5 {
                2.0 * a * b
            } else {
                1.0 - 2.0 * (1.0 - a) * (1.0 - b)
            }
        }
        _ => b,
    };
    (a + (clamp01(f) - a) * eff.clamp(0.0, 1.0), 0.0)
}

/// Wrapped Sobel derivatives for a grayscale image, normalised by 8.
fn sobel_gray(img: &Image, x: isize, y: isize) -> (f32, f32) {
    let g = |dx: isize, dy: isize| img.channel(x + dx, y + dy, 0);
    let gx = (g(1, -1) + 2.0 * g(1, 0) + g(1, 1) - g(-1, -1) - 2.0 * g(-1, 0) - g(-1, 1)) / 8.0;
    let gy = (g(-1, 1) + 2.0 * g(0, 1) + g(1, 1) - g(-1, -1) - 2.0 * g(0, -1) - g(1, -1)) / 8.0;
    (gx, gy)
}

fn gaussian_kernel(radius_px: f32) -> Vec<f32> {
    let sigma = (radius_px * 0.5).max(0.35);
    let k = (sigma * 3.0).ceil().max(1.0).min(256.0) as i32;
    let mut kernel = Vec::with_capacity((2 * k + 1) as usize);
    let mut sum = 0.0f32;
    for i in -k..=k {
        let x = i as f32;
        let v = (-(x * x) / (2.0 * sigma * sigma)).exp();
        kernel.push(v);
        sum += v;
    }
    for v in &mut kernel {
        *v /= sum;
    }
    kernel
}

/// Separable Gaussian blur with wrapping coordinates.
pub fn blur_gray(img: &Image, radius_px: f32) -> Image {
    let w = img.width;
    let h = img.height;
    let kernel = gaussian_kernel(radius_px);
    let k = (kernel.len() / 2) as isize;
    let src = img.gray_data();
    let mut tmp = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut sum = 0.0;
            for (j, weight) in kernel.iter().enumerate() {
                let xi = (x as isize + j as isize - k).rem_euclid(w as isize) as usize;
                sum += src[y * w + xi] * weight;
            }
            tmp[y * w + x] = sum;
        }
    }
    let mut out = Image::new_gray(w, h, 0.0);
    let dst = out.gray_data_mut();
    for y in 0..h {
        for x in 0..w {
            let mut sum = 0.0;
            for (j, weight) in kernel.iter().enumerate() {
                let yi = (y as isize + j as isize - k).rem_euclid(h as isize) as usize;
                sum += tmp[yi * w + x] * weight;
            }
            dst[y * w + x] = sum.clamp(0.0, 1.0);
        }
    }
    out
}

/// Build a tangent-space normal map from a grayscale height field.
/// Uses wrapped Sobel slopes, normalised to a 512 px reference so strength is
/// resolution independent. The result follows the OpenGL convention (+Y green up).
pub fn compute_normal(height_img: &Image, strength: f32) -> Image {
    let w = height_img.width;
    let h = height_img.height;
    let mut out = Image::new_rgba(w, h, [0.5, 0.5, 1.0, 1.0]);
    let ref_scale = 512.0;
    for y in 0..h {
        for x in 0..w {
            let (gx, gy) = sobel_gray(height_img, x as isize, y as isize);
            // Sobel per-pixel slope -> slope at the 512 px reference resolution.
            let dx = gx * (w as f32 / ref_scale) * 2.0;
            let dy = gy * (h as f32 / ref_scale) * 2.0;
            let nx = -dx * strength;
            // Image v grows downward; OpenGL tangent space has +Y up, so ny = +dy.
            let ny = dy * strength;
            let nz = 1.0;
            let inv = 1.0 / (nx * nx + ny * ny + nz * nz).sqrt();
            let (nx, ny, nz) = (nx * inv, ny * inv, nz * inv);
            out.rgba_data_mut()[y * w + x] = [
                clamp01(nx * 0.5 + 0.5),
                clamp01(ny * 0.5 + 0.5),
                clamp01(nz * 0.5 + 0.5),
                1.0,
            ];
        }
    }
    out
}

/// True when a node type is an output sink or the material gatherer.
pub fn is_output_node(node_type: &str) -> bool {
    node_spec(node_type)
        .map(|s| s.category == NodeCategory::Pbr && s.outputs.is_empty() || s.id == "material")
        .unwrap_or(false)
}

/// Check that a node's gray input port really resolves to a grayscale image.
#[allow(dead_code)]
fn _assert_port_type(ty: DataType, image: &Image) -> bool {
    match ty {
        DataType::Gray => !image.color,
        DataType::Color => image.color,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Connection, Node};

    fn ramp_project() -> Project {
        let mut p = Project::empty("ramp");
        p.resolution = 64;
        p.add_node(Node::new("h", "fbm").with_param("scale", 3).with_param("seed", 7));
        p.add_node(Node::new("c", "color_ramp").with_param("stops", "0:#102030;1:#f0e0c0"));
        p.add_node(Node::new("r", "uniform").with_param("value", 0.7));
        p.add_node(Node::new("m", "uniform").with_param("value", 0.2));
        p.add_node(Node::new("ao", "uniform").with_param("value", 0.9));
        p.add_node(Node::new("mat", "material"));
        p.connect("h", "out", "c", "in");
        p.connect("h", "out", "mat", "height");
        p.connect("c", "out", "mat", "base_color");
        p.connect("r", "out", "mat", "roughness");
        p.connect("m", "out", "mat", "metallic");
        p.connect("ao", "out", "mat", "ao");
        p
    }

    #[test]
    fn evaluation_is_deterministic() {
        let p = ramp_project();
        let a = evaluate(&p, Some(64)).unwrap();
        let b = evaluate(&p, Some(64)).unwrap();
        assert_eq!(a.material.base_color, b.material.base_color);
        assert_eq!(a.material.height, b.material.height);
        assert_eq!(a.material.normal, b.material.normal);
        assert_eq!(a.material.orm, b.material.orm);
    }

    #[test]
    fn blend_modes_are_correct() {
        assert_eq!(blend_channel(0.5, 0.5, 1.0, 1.0, "multiply").0, 0.25);
        assert_eq!(blend_channel(0.5, 0.5, 1.0, 1.0, "screen").0, 0.75);
        assert_eq!(blend_channel(0.7, 0.2, 1.0, 1.0, "subtract").0, 0.5);
        assert_eq!(blend_channel(0.2, 0.7, 1.0, 1.0, "difference").0, 0.5);
        assert_eq!(blend_channel(0.2, 0.3, 1.0, 1.0, "max").0, 0.3);
        assert_eq!(blend_channel(0.2, 0.3, 1.0, 1.0, "min").0, 0.2);
        assert!((blend_channel(0.2, 0.8, 1.0, 0.5, "add").0 - 0.6).abs() < 1e-6);
        assert!((blend_channel(0.2, 0.8, 1.0, 0.5, "mix").0 - 0.5).abs() < 1e-6);
    }

    #[test]
    fn levels_and_threshold_math() {
        let mut p = Project::empty("math");
        p.resolution = 64;
        p.add_node(Node::new("g", "gradient").with_param("repeat", 1));
        p.add_node(Node::new("l", "levels").with_param("in_low", 0.25).with_param("in_high", 0.75).with_param("out_low", 0.2).with_param("out_high", 0.9));
        p.add_node(Node::new("t", "threshold").with_param("threshold", 0.5).with_param("softness", 0.0));
        p.connect("g", "out", "l", "in");
        p.connect("l", "out", "t", "in");
        p.add_node(Node::new("c", "color_ramp"));
        p.connect("g", "out", "c", "in");
        p.add_node(Node::new("r", "uniform").with_param("value", 0.5));
        p.add_node(Node::new("m", "uniform").with_param("value", 0.0));
        p.add_node(Node::new("a", "uniform").with_param("value", 1.0));
        p.add_node(Node::new("mat", "material"));
        p.connect("c", "out", "mat", "base_color");
        p.connect("g", "out", "mat", "height");
        p.connect("r", "out", "mat", "roughness");
        p.connect("m", "out", "mat", "metallic");
        p.connect("a", "out", "mat", "ao");
        let ev = evaluate(&p, Some(64)).unwrap();
        let lv = ev.outputs.get(&("l".to_string(), "out".to_string())).unwrap();
        let th = ev.outputs.get(&("t".to_string(), "out".to_string())).unwrap();
        for (i, &x) in lv.gray_data().iter().enumerate() {
            assert!((0.2..=0.9).contains(&x), "levels out of range {x}");
            let _ = i;
        }
        assert!(th.gray_data().iter().all(|&v| v == 0.0 || v == 1.0));
    }

    #[test]
    fn normal_from_flat_height_is_flat() {
        let flat = Image::new_gray(32, 32, 0.5);
        let n = compute_normal(&flat, 4.0);
        for px in n.rgba_data() {
            assert!((px[0] - 0.5).abs() < 1e-4 && (px[1] - 0.5).abs() < 1e-4 && (px[2] - 1.0).abs() < 1e-3);
        }
    }

    #[test]
    fn evaluation_accepts_legacy_output_markers() {
        let mut p = Project::empty("markers");
        p.resolution = 64;
        p.add_node(Node::new("c", "gradient_map").with_param("stops", "0:#202020;1:#e0e0e0"));
        p.add_node(Node::new("h", "perlin"));
        p.add_node(Node::new("u", "uniform").with_param("value", 0.5));
        p.add_node(Node::new("bc", "pbr_base_color"));
        p.add_node(Node::new("ph", "pbr_height"));
        p.add_node(Node::new("pr", "pbr_roughness"));
        p.add_node(Node::new("pm", "pbr_metallic"));
        p.add_node(Node::new("pa", "pbr_ao"));
        p.add_node(Node::new("gm", "gradient").with_param("repeat", 1));
        p.connect("gm", "out", "c", "in");
        p.connect("c", "out", "bc", "in");
        p.connect("h", "out", "ph", "in");
        p.connect("u", "out", "pr", "in");
        p.connect("u", "out", "pm", "in");
        p.connect("u", "out", "pa", "in");
        let ev = evaluate(&p, Some(64)).unwrap();
        assert_eq!(ev.material.base_color.color, true);
        assert_eq!(ev.material.height.width, 64);
        let _ = Connection::new("a", "out", "b", "in");
    }
}
