//! Optional GPU compute path for material evaluation.
//!
//! The CPU evaluator in `glaze-core` is the reference and the default. This module
//! adds a wgpu compute implementation of the per-pixel node set used by the simpler
//! material presets (`uniform`, `fbm`, `ridged`, `turbulence`, `clouds`,
//! `color_ramp`, `levels`, `invert`, `brightness_contrast`, `threshold`,
//! `blend_gray`, `blend`, `ambient_occlusion` and `material`). Each node is one
//! WGSL compute shader over full images; graphs that use any other node, layer
//! stacks, groups with material outputs or a connected material normal fall back to
//! the CPU evaluator with a reported reason.
//!
//! The WGSL noise primitives port the integer hash and float maths of
//! `glaze-core::noise` one to one, so maps match the CPU render to 8-bit rounding;
//! the measured tolerance is in the tests and in `docs/PERFORMANCE.md`.

use crate::RenderInfo;
use glaze_core::error::{GlazeError, Result};
use glaze_core::eval::{self, EvalDevice, Evaluation, MaterialMaps, CHANNEL_NAMES};
use glaze_core::graph::Project;
use glaze_core::image::Image;
use glaze_core::nodes::Params;
use std::collections::{BTreeMap, HashMap};
use std::sync::mpsc;
use std::time::Instant;

/// Highest map edge in pixels supported by the GPU compute path.
pub const GPU_MAX_RESOLUTION: usize = 2048;

/// Built-in node types implemented by the GPU compute path.
pub const GPU_NODE_TYPES: [&str; 14] = [
    "uniform",
    "fbm",
    "ridged",
    "turbulence",
    "clouds",
    "color_ramp",
    "levels",
    "invert",
    "brightness_contrast",
    "threshold",
    "blend_gray",
    "blend",
    "ambient_occlusion",
    "material",
];

/// Which evaluator ran, with adapter details and a fallback reason when relevant.
#[derive(Debug, Clone)]
pub struct EvaluationBackend {
    /// Device the caller asked for: auto, cpu or gpu.
    pub requested: EvalDevice,
    /// Device that actually evaluated the project: cpu or gpu.
    pub used: EvalDevice,
    /// wgpu adapter name when the GPU path ran.
    pub adapter: Option<String>,
    /// wgpu backend name when the GPU path ran, for example `Vulkan`.
    pub backend: Option<String>,
    /// wgpu device type when the GPU path ran, for example `DiscreteGpu` or `Cpu`.
    pub device_type: Option<String>,
    /// wgpu driver name when the GPU path ran.
    pub driver: Option<String>,
    /// wgpu driver info when the GPU path ran.
    pub driver_info: Option<String>,
    /// True when the GPU adapter is a software rasteriser or CPU device.
    pub software: bool,
    /// Why the GPU path was not used (unsupported graph, no adapter, software adapter in Auto mode).
    pub fallback_reason: Option<String>,
}

impl EvaluationBackend {
    /// CPU-only backend record for a requested device.
    pub fn cpu(requested: EvalDevice, fallback_reason: Option<String>) -> Self {
        Self {
            requested,
            used: EvalDevice::Cpu,
            adapter: None,
            backend: None,
            device_type: None,
            driver: None,
            driver_info: None,
            software: false,
            fallback_reason,
        }
    }

    /// One-line adapter description, for example `llvmpipe (LLVM 17, 256 bits) (Vulkan, Cpu)`.
    pub fn adapter_summary(&self) -> Option<String> {
        let adapter = self.adapter.as_ref()?;
        Some(format!(
            "{} ({}, {})",
            adapter,
            self.backend.as_deref().unwrap_or("?"),
            self.device_type.as_deref().unwrap_or("?")
        ))
    }

    /// JSON form for CLI and MCP output.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "requested": self.requested.as_str(),
            "used": self.used.as_str(),
            "adapter": self.adapter,
            "backend": self.backend,
            "device_type": self.device_type,
            "driver": self.driver,
            "driver_info": self.driver_info,
            "software": self.software,
            "fallback_reason": self.fallback_reason,
        })
    }
}

/// Evaluation result together with backend details.
#[derive(Debug, Clone)]
pub struct DeviceEvaluation {
    /// Evaluated maps and node outputs.
    pub evaluation: Evaluation,
    /// Which evaluator ran and on which adapter.
    pub backend: EvaluationBackend,
    /// Wall-clock seconds for the complete evaluation including GPU setup and read-back.
    pub eval_seconds: f64,
}

/// Explain why a project cannot run on the GPU path, or return `None` when it can.
/// Returns `Some(reason)` for unsupported graphs.
pub fn gpu_unsupported_reason(project: &Project, resolution: usize) -> Option<String> {
    if resolution > GPU_MAX_RESOLUTION {
        return Some(format!(
            "resolution {resolution} is above the GPU path limit of {GPU_MAX_RESOLUTION} px"
        ));
    }
    if !project.layers.is_empty() {
        return Some("layer stacks are evaluated on the CPU path".to_string());
    }
    let materials: Vec<&glaze_core::graph::Node> = project
        .nodes
        .iter()
        .filter(|n| glaze_core::nodes::is_material_node_type(&n.node_type))
        .collect();
    let Some(material) = materials.first() else {
        return Some("no material node".to_string());
    };
    if material.node_type != "material" {
        return Some(format!(
            "node type '{}' is not supported on the GPU path",
            material.node_type
        ));
    }
    if project.input_connection(&material.id, "normal").is_some() {
        return Some("a connected material normal input is evaluated on the CPU path".to_string());
    }
    if project.nodes.iter().any(|n| n.node_type == "channel") {
        return Some("channel nodes are evaluated on the CPU path".to_string());
    }
    for node in &project.nodes {
        if !GPU_NODE_TYPES.contains(&node.node_type.as_str()) {
            return Some(format!(
                "node '{}' ({}) is not supported on the GPU path",
                node.id, node.node_type
            ));
        }
    }
    None
}

/// Evaluate a project with the requested device.
///
/// `Cpu` always uses the CPU evaluator. `Auto` uses the GPU path only when a
/// hardware compute adapter exists and the graph is supported. `Gpu` requests the
/// GPU path (a software adapter is accepted and reported) and falls back to the
/// CPU path with a reason when no adapter is available or the graph is unsupported.
pub fn evaluate_project(
    project: &Project,
    resolution: Option<usize>,
    device: EvalDevice,
) -> Result<DeviceEvaluation> {
    let started = Instant::now();
    let size = resolution.unwrap_or(project.resolution as usize);
    if device == EvalDevice::Cpu {
        let evaluation = eval::evaluate_auto(project, resolution)?;
        return Ok(DeviceEvaluation {
            evaluation,
            backend: EvaluationBackend::cpu(device, None),
            eval_seconds: started.elapsed().as_secs_f64(),
        });
    }

    let fallback: Option<String>;
    match prepare_flat(project, size) {
        Err(reason) => fallback = Some(reason),
        Ok(flat) => match run_gpu(&flat, size, device == EvalDevice::Gpu) {
            Ok((evaluation, info)) => {
                let software = info.is_software();
                return Ok(DeviceEvaluation {
                    evaluation,
                    backend: EvaluationBackend {
                        requested: device,
                        used: EvalDevice::Gpu,
                        adapter: Some(info.adapter),
                        backend: Some(info.backend),
                        device_type: Some(info.device_type),
                        driver: Some(info.driver),
                        driver_info: Some(info.driver_info),
                        software,
                        fallback_reason: None,
                    },
                    eval_seconds: started.elapsed().as_secs_f64(),
                });
            }
            Err(GpuAttempt::Unavailable(reason)) => fallback = Some(reason),
            Err(GpuAttempt::Failed(err)) => return Err(err),
        },
    }
    let evaluation = eval::evaluate_auto(project, resolution)?;
    Ok(DeviceEvaluation {
        evaluation,
        backend: EvaluationBackend::cpu(device, fallback),
        eval_seconds: started.elapsed().as_secs_f64(),
    })
}

fn prepare_flat(project: &Project, size: usize) -> std::result::Result<Project, String> {
    let reg = glaze_core::plugins::active_registry();
    project
        .validate_strict_with_registry(&reg)
        .map_err(|e| format!("project is not valid: {}", e.one_line()))?;
    let grouped = glaze_core::groups::expand_groups_with_registry(project, &reg)
        .map_err(|e| format!("cannot expand groups: {}", e.one_line()))?;
    let flat = glaze_core::plugins::expand_plugins(&grouped, &reg)
        .map_err(|e| format!("cannot expand plugins: {}", e.one_line()))?;
    if let Some(reason) = gpu_unsupported_reason(&flat, size) {
        return Err(reason);
    }
    Ok(flat)
}

enum GpuAttempt {
    Unavailable(String),
    Failed(GlazeError),
}

fn request_adapter(
    allow_software: bool,
) -> std::result::Result<(wgpu::Adapter, RenderInfo), String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        ..Default::default()
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .ok_or_else(|| {
        "no wgpu compute adapter found (install Vulkan/Mesa on Linux, DX12 on Windows or Metal on macOS)"
            .to_string()
    })?;
    let raw = adapter.get_info();
    let info = RenderInfo {
        adapter: raw.name.clone(),
        backend: format!("{:?}", raw.backend),
        device_type: format!("{:?}", raw.device_type),
        driver: raw.driver.clone(),
        driver_info: raw.driver_info.clone(),
    };
    if !allow_software && info.is_software() {
        return Err(format!(
            "no hardware GPU compute adapter; best available adapter is the software device '{}'",
            info.summary()
        ));
    }
    Ok((adapter, info))
}

const STD_WGSL_HEADER: &str = r#"
@group(0) @binding(0) var<uniform> dims: vec4<u32>;
@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var<storage, read> in0: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> in1: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read> in2: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read_write> out0: array<vec4<f32>>;
"#;

const WGSL_LIB: &str = r#"
const PI: f32 = 3.141592653589793;

fn hash_u32(x0: u32) -> u32 {
    var x = x0;
    x = x ^ (x >> 16u);
    x = x * 0x7feb352du;
    x = x ^ (x >> 15u);
    x = x * 0x846ca68bu;
    x = x ^ (x >> 16u);
    return x;
}

fn rem_euclid_i(a: i32, p: i32) -> i32 {
    let m = a % p;
    if (m < 0) { return m + p; }
    return m;
}

fn hash_cell(ix: i32, iy: i32, period: i32, seed: u32) -> u32 {
    let p = max(period, 1);
    let x = bitcast<u32>(rem_euclid_i(ix, p));
    let y = bitcast<u32>(rem_euclid_i(iy, p));
    let h = x * 0x9e3779b1u + y * 0x85ebca6bu + seed * 0xc2b2ae35u;
    return hash_u32(h);
}

fn hash01(ix: i32, iy: i32, period: i32, seed: u32) -> f32 {
    return f32(hash_cell(ix, iy, period, seed) >> 8u) / 16777216.0;
}

fn fade(t: f32) -> f32 {
    return t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    return a + (b - a) * t;
}

fn grad_dot(hash: u32, x: f32, y: f32) -> f32 {
    let h = hash & 7u;
    if (h == 0u) { return x; }
    if (h == 1u) { return -x; }
    if (h == 2u) { return y; }
    if (h == 3u) { return -y; }
    if (h == 4u) { return (x + y) * 0.70710678; }
    if (h == 5u) { return (-x + y) * 0.70710678; }
    if (h == 6u) { return (x - y) * 0.70710678; }
    return (-x - y) * 0.70710678;
}

fn perlin_signed(u: f32, v: f32, period: i32, seed: u32) -> f32 {
    let p = max(period, 1);
    let x = u * f32(p);
    let y = v * f32(p);
    let xi = i32(floor(x));
    let yi = i32(floor(y));
    let xf = x - f32(xi);
    let yf = y - f32(yi);
    let uf = fade(xf);
    let vf = fade(yf);
    let g00 = grad_dot(hash_cell(xi, yi, p, seed), xf, yf);
    let g10 = grad_dot(hash_cell(xi + 1, yi, p, seed), xf - 1.0, yf);
    let g01 = grad_dot(hash_cell(xi, yi + 1, p, seed), xf, yf - 1.0);
    let g11 = grad_dot(hash_cell(xi + 1, yi + 1, p, seed), xf - 1.0, yf - 1.0);
    return lerp(lerp(g00, g10, uf), lerp(g01, g11, uf), vf);
}

fn perlin01(u: f32, v: f32, period: i32, seed: u32) -> f32 {
    return clamp(perlin_signed(u, v, period, seed) * 1.15 + 0.5, 0.0, 1.0);
}

fn fbm_k(u: f32, v: f32, period: i32, octaves: i32, gain: f32, seed: u32) -> f32 {
    var sum = 0.0;
    var amp = 1.0;
    var norm = 0.0;
    var p = max(period, 1);
    let oc = max(octaves, 1);
    for (var o: i32 = 0; o < oc; o = o + 1) {
        let n = perlin_signed(u, v, p, seed + u32(o) * 7919u);
        sum = sum + n * amp;
        norm = norm + amp;
        amp = amp * gain;
        p = min(p * 2, 1048576);
    }
    return clamp((sum / max(norm, 1e-6)) * 1.15 + 0.5, 0.0, 1.0);
}

fn billow_k(u: f32, v: f32, period: i32, octaves: i32, gain: f32, seed: u32) -> f32 {
    var sum = 0.0;
    var amp = 1.0;
    var norm = 0.0;
    var p = max(period, 1);
    let oc = max(octaves, 1);
    for (var o: i32 = 0; o < oc; o = o + 1) {
        let n = min(abs(perlin_signed(u, v, p, seed + u32(o) * 7919u) * 1.6), 1.0);
        sum = sum + n * amp;
        norm = norm + amp;
        amp = amp * gain;
        p = min(p * 2, 1048576);
    }
    return clamp(sum / max(norm, 1e-6), 0.0, 1.0);
}

fn ridged_k(u: f32, v: f32, period: i32, octaves: i32, gain: f32, seed: u32) -> f32 {
    var sum = 0.0;
    var amp = 1.0;
    var norm = 0.0;
    var p = max(period, 1);
    let oc = max(octaves, 1);
    for (var o: i32 = 0; o < oc; o = o + 1) {
        let n = perlin_signed(u, v, p, seed + u32(o) * 7919u);
        let r = 1.0 - min(abs(n * 1.6), 1.0);
        sum = sum + r * r * amp;
        norm = norm + amp;
        amp = amp * gain;
        p = min(p * 2, 1048576);
    }
    return clamp(sum / max(norm, 1e-6), 0.0, 1.0);
}

fn turbulence_k(u: f32, v: f32, period: i32, octaves: i32, gain: f32, seed: u32) -> f32 {
    var sum = 0.0;
    var amp = 1.0;
    var norm = 0.0;
    var p = max(period, 1);
    let oc = max(octaves, 1);
    for (var o: i32 = 0; o < oc; o = o + 1) {
        let n = perlin_signed(u, v, p, seed + u32(o) * 7919u);
        sum = sum + min(abs(n * 1.6), 1.0) * amp;
        norm = norm + amp;
        amp = amp * gain;
        p = min(p * 2, 1048576);
    }
    return clamp(sum / max(norm, 1e-6), 0.0, 1.0);
}

fn contrast(v: f32, c: f32) -> f32 {
    return clamp((v - 0.5) * c + 0.5, 0.0, 1.0);
}

fn smoothstep_h(e0: f32, e1: f32, x: f32) -> f32 {
    if (abs(e1 - e0) < 1e-8) {
        if (x >= e1) { return 1.0; }
        return 0.0;
    }
    let t = clamp((x - e0) / (e1 - e0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn blend_channel(a: f32, b: f32, mode: u32, eff: f32) -> f32 {
    if (mode == 0u) { return a + (b - a) * eff; }
    var f = b;
    if (mode == 1u) {
        f = clamp(a + b, 0.0, 1.0);
    } else if (mode == 2u) {
        f = a * b;
    } else if (mode == 3u) {
        f = 1.0 - (1.0 - a) * (1.0 - b);
    } else if (mode == 4u) {
        if (a < 0.5) { f = 2.0 * a * b; } else { f = 1.0 - 2.0 * (1.0 - a) * (1.0 - b); }
    } else if (mode == 5u) {
        f = clamp(a - b, 0.0, 1.0);
    } else if (mode == 6u) {
        f = abs(a - b);
    } else if (mode == 7u) {
        f = min(a, b);
    } else if (mode == 8u) {
        f = max(a, b);
    } else if (mode == 9u) {
        if (b <= 0.5) {
            f = a - (1.0 - 2.0 * b) * a * (1.0 - a);
        } else {
            var d = sqrt(a);
            if (a <= 0.25) { d = ((16.0 * a - 12.0) * a + 4.0) * a; }
            f = a + (2.0 * b - 1.0) * (d - a);
        }
    } else if (mode == 10u) {
        if (b < 0.5) { f = 2.0 * a * b; } else { f = 1.0 - 2.0 * (1.0 - a) * (1.0 - b); }
    }
    return a + (clamp(f, 0.0, 1.0) - a) * clamp(eff, 0.0, 1.0);
}
"#;

fn blend_mode_id(mode: &str) -> u32 {
    match mode {
        "mix" => 0,
        "add" => 1,
        "multiply" => 2,
        "screen" => 3,
        "overlay" => 4,
        "subtract" => 5,
        "difference" => 6,
        "min" | "darken" => 7,
        "max" | "lighten" => 8,
        "soft_light" => 9,
        "hard_light" => 10,
        _ => 11,
    }
}

fn shader_body(kind: &str) -> Option<String> {
    let (decls, body): (String, String) = match kind {
        "blur" => (
            r#"
struct Params { a: vec4<f32> };
@group(0) @binding(0) var<uniform> dims: vec4<u32>;
@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var<storage, read> in0: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> kernel: array<f32>;
@group(0) @binding(4) var<storage, read> unused_in2: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read_write> out0: array<vec4<f32>>;
"#
            .to_string(),
            r#"
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = dims.x;
    let h = dims.y;
    if (gid.x >= w || gid.y >= h) { return; }
    let i = gid.y * w + gid.x;
    let radius = i32(params.a.x);
    let horizontal = params.a.y > 0.5;
    let xx = i32(gid.x);
    let yy = i32(gid.y);
    var sum = 0.0;
    for (var j: i32 = -radius; j <= radius; j = j + 1) {
        var sx = xx;
        var sy = yy;
        if (horizontal) { sx = xx + j; } else { sy = yy + j; }
        let xi = rem_euclid_i(sx, i32(w));
        let yi = rem_euclid_i(sy, i32(h));
        sum = sum + in0[yi * i32(w) + xi].x * kernel[j + radius];
    }
    if (params.a.z > 0.5) { sum = clamp(sum, 0.0, 1.0); }
    out0[i] = vec4<f32>(sum, sum, sum, 1.0);
}
"#
            .to_string(),
        ),
        "uniform" => (
            "struct Params { a: vec4<f32> };\n".to_string(),
            r#"
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = dims.x;
    let h = dims.y;
    if (gid.x >= w || gid.y >= h) { return; }
    let i = gid.y * w + gid.x;
    let v = params.a.x;
    out0[i] = vec4<f32>(v, v, v, 1.0);
}
"#
            .to_string(),
        ),
        "fbm" | "ridged" | "turbulence" | "clouds" => {
            let call = match kind {
                "fbm" => "fbm_k",
                "ridged" => "ridged_k",
                "turbulence" => "turbulence_k",
                _ => "billow_k",
            };
            (
                "struct Params { a: vec4<f32>, b: vec4<u32> };\n".to_string(),
                format!(
                    r#"
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {{
    let w = dims.x;
    let h = dims.y;
    if (gid.x >= w || gid.y >= h) {{ return; }}
    let i = gid.y * w + gid.x;
    let u = (f32(gid.x) + 0.5) / f32(w);
    let v = (f32(gid.y) + 0.5) / f32(h);
    let val = contrast({call}(u, v, i32(params.a.x), i32(params.a.y), params.a.z, params.b.x), params.a.w);
    out0[i] = vec4<f32>(val, val, val, 1.0);
}}
"#
                ),
            )
        }
        "color_ramp" => (
            r#"
struct Params { a: vec4<f32> };
@group(0) @binding(0) var<uniform> dims: vec4<u32>;
@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var<storage, read> in0: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> stops: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read> in2: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read_write> out0: array<vec4<f32>>;
"#
            .to_string(),
            r#"
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = dims.x;
    let h = dims.y;
    if (gid.x >= w || gid.y >= h) { return; }
    let i = gid.y * w + gid.x;
    let t = clamp(in0[i].x, 0.0, 1.0);
    let n = i32(params.a.x);
    let mode = i32(params.a.y);
    if (mode == 2) {
        var cstep = stops[0].yzw;
        for (var k: i32 = 0; k < n; k = k + 1) {
            if (t >= stops[k].x) { cstep = stops[k].yzw; }
        }
        out0[i] = vec4<f32>(cstep, 1.0);
        return;
    }
    if (t <= stops[0].x) {
        out0[i] = vec4<f32>(stops[0].yzw, 1.0);
        return;
    }
    let last = stops[n - 1];
    if (t >= last.x) {
        out0[i] = vec4<f32>(last.yzw, 1.0);
        return;
    }
    for (var k: i32 = 0; k < n - 1; k = k + 1) {
        let sa = stops[k];
        let sb = stops[k + 1];
        if (t >= sa.x && t <= sb.x) {
            let span = max(sb.x - sa.x, 1e-8);
            var kk = (t - sa.x) / span;
            if (mode == 1) { kk = kk * kk * (3.0 - 2.0 * kk); }
            let c = sa.yzw + (sb.yzw - sa.yzw) * kk;
            out0[i] = vec4<f32>(c, 1.0);
            return;
        }
    }
    out0[i] = vec4<f32>(last.yzw, 1.0);
}
"#
            .to_string(),
        ),
        "levels" => (
            "struct Params { a: vec4<f32>, b: vec4<f32> };\n".to_string(),
            r#"
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = dims.x;
    let h = dims.y;
    if (gid.x >= w || gid.y >= h) { return; }
    let i = gid.y * w + gid.x;
    let x = in0[i].x;
    let denom = params.a.y - params.a.x;
    var t: f32;
    if (abs(denom) < 1e-6) {
        if (x >= params.a.y) { t = 1.0; } else { t = 0.0; }
    } else {
        t = clamp((x - params.a.x) / denom, 0.0, 1.0);
    }
    t = pow(t, 1.0 / params.a.z);
    let o = clamp(params.a.w + (params.b.x - params.a.w) * t, 0.0, 1.0);
    out0[i] = vec4<f32>(o, o, o, 1.0);
}
"#
            .to_string(),
        ),
        "invert" => (
            "struct Params { a: vec4<f32> };\n".to_string(),
            r#"
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = dims.x;
    let h = dims.y;
    if (gid.x >= w || gid.y >= h) { return; }
    let i = gid.y * w + gid.x;
    let o = 1.0 - in0[i].x;
    out0[i] = vec4<f32>(o, o, o, 1.0);
}
"#
            .to_string(),
        ),
        "brightness_contrast" => (
            "struct Params { a: vec4<f32> };\n".to_string(),
            r#"
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = dims.x;
    let h = dims.y;
    if (gid.x >= w || gid.y >= h) { return; }
    let i = gid.y * w + gid.x;
    let o = clamp((in0[i].x - 0.5) * params.a.y + 0.5 + params.a.x, 0.0, 1.0);
    out0[i] = vec4<f32>(o, o, o, 1.0);
}
"#
            .to_string(),
        ),
        "threshold" => (
            "struct Params { a: vec4<f32> };\n".to_string(),
            r#"
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = dims.x;
    let h = dims.y;
    if (gid.x >= w || gid.y >= h) { return; }
    let i = gid.y * w + gid.x;
    let x = in0[i].x;
    let t = params.a.x;
    let soft = params.a.y;
    var o: f32;
    if (soft <= 1e-6) {
        if (x >= t) { o = 1.0; } else { o = 0.0; }
    } else {
        o = smoothstep_h(t - soft, t + soft, x);
    }
    out0[i] = vec4<f32>(o, o, o, 1.0);
}
"#
            .to_string(),
        ),
        "blend_gray" => (
            "struct Params { a: vec4<f32> };\n".to_string(),
            r#"
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = dims.x;
    let h = dims.y;
    if (gid.x >= w || gid.y >= h) { return; }
    let i = gid.y * w + gid.x;
    var m = 1.0;
    if (params.a.y > 0.5) { m = in2[i].x; }
    let eff = params.a.x * m;
    let o = clamp(blend_channel(in0[i].x, in1[i].x, u32(params.a.z), eff), 0.0, 1.0);
    out0[i] = vec4<f32>(o, o, o, 1.0);
}
"#
            .to_string(),
        ),
        "blend" => (
            "struct Params { a: vec4<f32> };\n".to_string(),
            r#"
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = dims.x;
    let h = dims.y;
    if (gid.x >= w || gid.y >= h) { return; }
    let i = gid.y * w + gid.x;
    var m = 1.0;
    if (params.a.y > 0.5) { m = in2[i].x; }
    let eff = params.a.x * m;
    let mode = u32(params.a.z);
    let ca = in0[i];
    let cb = in1[i];
    let r = clamp(blend_channel(ca.x, cb.x, mode, eff), 0.0, 1.0);
    let g = clamp(blend_channel(ca.y, cb.y, mode, eff), 0.0, 1.0);
    let b = clamp(blend_channel(ca.z, cb.z, mode, eff), 0.0, 1.0);
    out0[i] = vec4<f32>(r, g, b, 1.0);
}
"#
            .to_string(),
        ),
        "ambient_occlusion" => (
            "struct Params { a: vec4<f32> };\n".to_string(),
            r#"
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = dims.x;
    let h = dims.y;
    if (gid.x >= w || gid.y >= h) { return; }
    let i = gid.y * w + gid.x;
    let hgt = in0[i].x;
    let avg = in1[i].x;
    let cavity = max(avg - hgt, 0.0);
    let o = clamp(1.0 - cavity * params.a.x, 0.0, 1.0);
    out0[i] = vec4<f32>(o, o, o, 1.0);
}
"#
            .to_string(),
        ),
        "material" => (
            r#"
struct Params { a: vec4<f32> };
@group(0) @binding(0) var<uniform> dims: vec4<u32>;
@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var<storage, read> in_base: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> in_height: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read> in_rough: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read> in_metal: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read> in_ao: array<vec4<f32>>;
@group(0) @binding(7) var<storage, read_write> out_base: array<vec4<f32>>;
@group(0) @binding(8) var<storage, read_write> out_height: array<vec4<f32>>;
@group(0) @binding(9) var<storage, read_write> out_normal: array<vec4<f32>>;
@group(0) @binding(10) var<storage, read_write> out_rough: array<vec4<f32>>;
@group(0) @binding(11) var<storage, read_write> out_metal: array<vec4<f32>>;
@group(0) @binding(12) var<storage, read_write> out_ao: array<vec4<f32>>;
@group(0) @binding(13) var<storage, read_write> out_orm: array<vec4<f32>>;
"#
            .to_string(),
            r#"
fn height_at(x: i32, y: i32, w: i32, h: i32) -> f32 {
    let xi = rem_euclid_i(x, w);
    let yi = rem_euclid_i(y, h);
    return in_height[yi * w + xi].x;
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = dims.x;
    let h = dims.y;
    if (gid.x >= w || gid.y >= h) { return; }
    let i = gid.y * w + gid.x;
    let wi = i32(w);
    let hi = i32(h);
    let xx = i32(gid.x);
    let yy = i32(gid.y);
    let base = in_base[i];
    let hgt = in_height[i].x;
    let rough = clamp(in_rough[i].x, 0.0, 1.0);
    let metal = clamp(in_metal[i].x, 0.0, 1.0);
    let ao = clamp(in_ao[i].x, 0.0, 1.0);

    let gx = (height_at(xx + 1, yy - 1, wi, hi) + 2.0 * height_at(xx + 1, yy, wi, hi) + height_at(xx + 1, yy + 1, wi, hi)
        - height_at(xx - 1, yy - 1, wi, hi) - 2.0 * height_at(xx - 1, yy, wi, hi) - height_at(xx - 1, yy + 1, wi, hi)) / 8.0;
    let gy = (height_at(xx - 1, yy + 1, wi, hi) + 2.0 * height_at(xx, yy + 1, wi, hi) + height_at(xx + 1, yy + 1, wi, hi)
        - height_at(xx - 1, yy - 1, wi, hi) - 2.0 * height_at(xx, yy - 1, wi, hi) - height_at(xx + 1, yy - 1, wi, hi)) / 8.0;
    let dx = gx * (f32(w) / 512.0) * 2.0;
    let dy = gy * (f32(h) / 512.0) * 2.0;
    let nx = -dx * params.a.x;
    let ny = dy * params.a.x;
    let nz = 1.0;
    let inv = 1.0 / sqrt(nx * nx + ny * ny + nz * nz);
    let enc = vec3<f32>(clamp(nx * inv * 0.5 + 0.5, 0.0, 1.0), clamp(ny * inv * 0.5 + 0.5, 0.0, 1.0), clamp(nz * inv * 0.5 + 0.5, 0.0, 1.0));

    out_base[i] = vec4<f32>(clamp(base.x, 0.0, 1.0), clamp(base.y, 0.0, 1.0), clamp(base.z, 0.0, 1.0), 1.0);
    out_height[i] = vec4<f32>(hgt, hgt, hgt, 1.0);
    out_normal[i] = vec4<f32>(enc, 1.0);
    out_rough[i] = vec4<f32>(rough, rough, rough, 1.0);
    out_metal[i] = vec4<f32>(metal, metal, metal, 1.0);
    out_ao[i] = vec4<f32>(ao, ao, ao, 1.0);
    out_orm[i] = vec4<f32>(ao, rough, metal, 1.0);
}
"#
            .to_string(),
        ),
        _ => return None,
    };
    let header = if kind == "material" || kind == "blur" || kind == "color_ramp" {
        ""
    } else {
        STD_WGSL_HEADER
    };
    Some(format!("{WGSL_LIB}\n{decls}\n{header}\n{body}"))
}

/// Complete WGSL source for one GPU compute kernel (`blur`, `uniform`, `fbm`,
/// `ridged`, `turbulence`, `clouds`, `color_ramp`, `levels`, `invert`,
/// `brightness_contrast`, `threshold`, `blend_gray`, `blend`,
/// `ambient_occlusion`, `material`). Used by tests and documentation checks.
pub fn shader_source(kind: &str) -> Option<String> {
    shader_body(kind)
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn storage_entry(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

struct GpuCtx {
    device: wgpu::Device,
    queue: wgpu::Queue,
    std_layout: wgpu::BindGroupLayout,
    std_pipeline_layout: wgpu::PipelineLayout,
    mat_layout: wgpu::BindGroupLayout,
    mat_pipeline_layout: wgpu::PipelineLayout,
    pipelines: HashMap<String, wgpu::ComputePipeline>,
    dummy: wgpu::Buffer,
}

impl GpuCtx {
    fn new(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        let std_entries = [
            uniform_entry(0),
            uniform_entry(1),
            storage_entry(2, true),
            storage_entry(3, true),
            storage_entry(4, true),
            storage_entry(5, false),
        ];
        let std_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glaze-compute-std-layout"),
            entries: &std_entries,
        });
        let std_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("glaze-compute-std-pipeline-layout"),
            bind_group_layouts: &[&std_layout],
            push_constant_ranges: &[],
        });
        let mut mat_entries = vec![uniform_entry(0), uniform_entry(1)];
        for b in 2..=6 {
            mat_entries.push(storage_entry(b, true));
        }
        for b in 7..=13 {
            mat_entries.push(storage_entry(b, false));
        }
        let mat_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glaze-compute-material-layout"),
            entries: &mat_entries,
        });
        let mat_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("glaze-compute-material-pipeline-layout"),
            bind_group_layouts: &[&mat_layout],
            push_constant_ranges: &[],
        });
        let dummy = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glaze-compute-dummy"),
            size: 16,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            device,
            queue,
            std_layout,
            std_pipeline_layout,
            mat_layout,
            mat_pipeline_layout,
            pipelines: HashMap::new(),
            dummy,
        }
    }

    fn ensure_pipeline(&mut self, kind: &str) -> Result<()> {
        if self.pipelines.contains_key(kind) {
            return Ok(());
        }
        let source = shader_body(kind)
            .ok_or_else(|| GlazeError::render(format!("no GPU compute shader for '{kind}'")))?;
        let module = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(&format!("glaze-compute-{kind}")),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });
        let layout = if kind == "material" {
            &self.mat_pipeline_layout
        } else {
            &self.std_pipeline_layout
        };
        let pipeline = self
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(&format!("glaze-compute-{kind}-pipeline")),
                layout: Some(layout),
                module: &module,
                entry_point: "main",
                compilation_options: Default::default(),
                cache: None,
            });
        self.pipelines.insert(kind.to_string(), pipeline);
        Ok(())
    }

    fn image_buffer(&self, label: &str, pixels: usize) -> wgpu::Buffer {
        self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: (pixels * 16) as u64,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn dims_buffer(&self, w: u32, h: u32) -> wgpu::Buffer {
        let mut bytes = Vec::with_capacity(16);
        for v in [w, h, 0, 0] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glaze-compute-dims"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&buffer, 0, &bytes);
        buffer
    }

    fn params_buffer(&self, bytes: &[u8]) -> wgpu::Buffer {
        let size = bytes.len().max(16);
        let rounded = size.div_ceil(16) * 16;
        let mut data = bytes.to_vec();
        data.resize(rounded, 0);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glaze-compute-params"),
            size: rounded as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&buffer, 0, &data);
        buffer
    }

    fn submit(&self, encoder: wgpu::CommandEncoder) {
        self.queue.submit(Some(encoder.finish()));
    }

    #[allow(clippy::too_many_arguments)]
    fn dispatch_std(
        &mut self,
        kind: &str,
        params: &[u8],
        inputs: [Option<&wgpu::Buffer>; 3],
        out: &wgpu::Buffer,
        w: u32,
        h: u32,
    ) -> Result<()> {
        self.ensure_pipeline(kind)?;
        let pipeline = &self.pipelines[kind];
        let dims = self.dims_buffer(w, h);
        let params_buf = self.params_buffer(params);
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glaze-compute-std-bind-group"),
            layout: &self.std_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: dims.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: params_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: inputs[0].unwrap_or(&self.dummy).as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: inputs[1].unwrap_or(&self.dummy).as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: inputs[2].unwrap_or(&self.dummy).as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: out.as_entire_binding(),
                },
            ],
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("glaze-compute-std-encoder"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("glaze-compute-std-pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        self.submit(encoder);
        Ok(())
    }

    /// Blur shader: binding 2 = input image, binding 3 = kernel (f32 storage buffer).
    #[allow(clippy::too_many_arguments)]
    fn dispatch_blur(
        &mut self,
        params: &[u8],
        input: &wgpu::Buffer,
        kernel: &wgpu::Buffer,
        out: &wgpu::Buffer,
        w: u32,
        h: u32,
    ) -> Result<()> {
        self.ensure_pipeline("blur")?;
        let pipeline = &self.pipelines["blur"];
        let dims = self.dims_buffer(w, h);
        let params_buf = self.params_buffer(params);
        let kernel_len = (kernel.size() / 4) as u32;
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glaze-compute-blur-bind-group"),
            layout: &self.std_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: dims.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: params_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: input.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: kernel,
                        offset: 0,
                        size: wgpu::BufferSize::new((kernel_len * 4) as u64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: self.dummy.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: out.as_entire_binding(),
                },
            ],
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("glaze-compute-blur-encoder"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("glaze-compute-blur-pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        self.submit(encoder);
        Ok(())
    }

    /// Color ramp shader: binding 2 = input image, binding 3 = stops (vec4: position, r, g, b).
    #[allow(clippy::too_many_arguments)]
    fn dispatch_color_ramp(
        &mut self,
        params: &[u8],
        input: Option<&wgpu::Buffer>,
        stops: &wgpu::Buffer,
        out: &wgpu::Buffer,
        w: u32,
        h: u32,
    ) -> Result<()> {
        self.ensure_pipeline("color_ramp")?;
        let pipeline = &self.pipelines["color_ramp"];
        let dims = self.dims_buffer(w, h);
        let params_buf = self.params_buffer(params);
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glaze-compute-ramp-bind-group"),
            layout: &self.std_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: dims.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: params_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: input.unwrap_or(&self.dummy).as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: stops.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: self.dummy.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: out.as_entire_binding(),
                },
            ],
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("glaze-compute-ramp-encoder"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("glaze-compute-ramp-pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        self.submit(encoder);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn dispatch_material(
        &mut self,
        params: &[u8],
        inputs: [&wgpu::Buffer; 5],
        outputs: [&wgpu::Buffer; 7],
        w: u32,
        h: u32,
    ) -> Result<()> {
        self.ensure_pipeline("material")?;
        let pipeline = &self.pipelines["material"];
        let dims = self.dims_buffer(w, h);
        let params_buf = self.params_buffer(params);
        let mut entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: dims.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: params_buf.as_entire_binding(),
            },
        ];
        for (k, buffer) in inputs.iter().enumerate() {
            entries.push(wgpu::BindGroupEntry {
                binding: 2 + k as u32,
                resource: buffer.as_entire_binding(),
            });
        }
        for (k, buffer) in outputs.iter().enumerate() {
            entries.push(wgpu::BindGroupEntry {
                binding: 7 + k as u32,
                resource: buffer.as_entire_binding(),
            });
        }
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glaze-compute-material-bind-group"),
            layout: &self.mat_layout,
            entries: &entries,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("glaze-compute-material-encoder"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("glaze-compute-material-pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        self.submit(encoder);
        Ok(())
    }
}

fn f32_bytes(values: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(values.len() * 4);
    for v in values {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

fn u32_bytes(values: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(values.len() * 4);
    for v in values {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

fn seed_for(project_seed: u32, node_id: &str, param_seed: i64) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in node_id.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h ^ project_seed.rotate_left(13) ^ (param_seed as u32).wrapping_mul(0x9e37_79b1)
}

fn node_param_bytes(
    kind: &str,
    node_id: &str,
    params: &Params,
    project_seed: u32,
    w: usize,
    project: &Project,
) -> Vec<u8> {
    match kind {
        "uniform" => f32_bytes(&[params.float("value"), 0.0, 0.0, 0.0]),
        "fbm" | "ridged" | "turbulence" | "clouds" => {
            let mut out = f32_bytes(&[
                params.int("scale") as f32,
                params.int("octaves") as f32,
                params.float("gain"),
                params.float("contrast"),
            ]);
            let seed = seed_for(project_seed, node_id, params.int("seed"));
            out.extend_from_slice(&u32_bytes(&[seed, 0, 0, 0]));
            out
        }
        "color_ramp" => {
            let stops = params.stops("stops");
            let mode = match params.text("mode") {
                "smooth" => 1.0,
                "step" => 2.0,
                _ => 0.0,
            };
            f32_bytes(&[stops.len() as f32, mode, 0.0, 0.0])
        }
        "levels" => {
            let mut out = f32_bytes(&[
                params.float("in_low"),
                params.float("in_high"),
                params.float("gamma"),
                params.float("out_low"),
            ]);
            out.extend_from_slice(&f32_bytes(&[params.float("out_high"), 0.0, 0.0, 0.0]));
            out
        }
        "invert" => f32_bytes(&[0.0; 4]),
        "brightness_contrast" => f32_bytes(&[
            params.float("brightness"),
            params.float("contrast"),
            0.0,
            0.0,
        ]),
        "threshold" => f32_bytes(&[
            params.float("threshold"),
            params.float("softness"),
            0.0,
            0.0,
        ]),
        "blend_gray" | "blend" => {
            let has_mask = if project.input_connection(node_id, "mask").is_some() {
                1.0
            } else {
                0.0
            };
            f32_bytes(&[
                params.float("opacity"),
                has_mask,
                blend_mode_id(params.text("mode")) as f32,
                0.0,
            ])
        }
        "ambient_occlusion" => f32_bytes(&[params.float("intensity"), 0.0, 0.0, 0.0]),
        "material" => f32_bytes(&[params.float("normal_strength"), w as f32, 0.0, 0.0]),
        _ => Vec::new(),
    }
}

fn run_gpu(
    flat: &Project,
    size: usize,
    allow_software: bool,
) -> std::result::Result<(Evaluation, RenderInfo), GpuAttempt> {
    let (adapter, info) = request_adapter(allow_software).map_err(GpuAttempt::Unavailable)?;
    let required = (size * size * 16) as u64;
    let adapter_limits = adapter.limits();
    if adapter_limits.max_storage_buffers_per_shader_stage < 12 {
        return Err(GpuAttempt::Unavailable(format!(
            "adapter '{}' supports only {} storage buffers per compute stage; the material kernel needs 12",
            info.adapter, adapter_limits.max_storage_buffers_per_shader_stage
        )));
    }
    let limits = wgpu::Limits {
        max_storage_buffers_per_shader_stage: 12,
        ..wgpu::Limits::downlevel_defaults().using_resolution(adapter_limits)
    };
    if limits.max_storage_buffer_binding_size < required as u32 || limits.max_buffer_size < required
    {
        return Err(GpuAttempt::Unavailable(format!(
            "adapter '{}' cannot bind a {size} px image ({} bytes per buffer)",
            info.adapter, required
        )));
    }
    let (device, queue) = pollster::block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            label: Some("glaze-compute-device"),
            required_features: wgpu::Features::empty(),
            required_limits: limits.clone(),
            memory_hints: Default::default(),
        },
        None,
    ))
    .map_err(|e| GpuAttempt::Unavailable(format!("cannot create wgpu compute device: {e}")))?;
    let mut ctx = GpuCtx::new(device, queue);

    let w = size as u32;
    let h = size as u32;
    let order = flat.topological_order().map_err(GpuAttempt::Failed)?;
    let compiled = flat.compiled_params().map_err(GpuAttempt::Failed)?;
    let scale = size as f32 / 512.0;
    let project_seed = (flat.seed ^ (flat.seed >> 32)) as u32;
    let material_node = flat
        .nodes
        .iter()
        .find(|n| n.node_type == "material")
        .ok_or_else(|| GpuAttempt::Unavailable("no material node".to_string()))?;
    let material_id = material_node.id.clone();

    // Consumer counts so intermediate buffers are released after their last use.
    let mut remaining: HashMap<(String, String), usize> = HashMap::new();
    for c in &flat.connections {
        *remaining
            .entry((c.from_node.clone(), c.from_port.clone()))
            .or_insert(0) += 1;
    }
    let mut buffers: HashMap<(String, String), wgpu::Buffer> = HashMap::new();

    for node_id in &order {
        let (spec, params) = compiled.get(node_id).ok_or_else(|| {
            GpuAttempt::Unavailable(format!("missing compiled params for {node_id}"))
        })?;
        let kind = spec.id;
        let params_bytes = node_param_bytes(kind, node_id, params, project_seed, size, flat);
        let input = |port: &str| -> Option<&wgpu::Buffer> {
            flat.input_connection(node_id, port)
                .and_then(|c| buffers.get(&(c.from_node.clone(), c.from_port.clone())))
        };
        let mut outputs: Vec<(String, wgpu::Buffer)> = Vec::new();
        if kind == "material" {
            let base = input("base_color").ok_or_else(|| {
                GpuAttempt::Failed(GlazeError::render("material: missing base_color"))
            })?;
            let height = input("height").ok_or_else(|| {
                GpuAttempt::Failed(GlazeError::render("material: missing height"))
            })?;
            let rough = input("roughness").ok_or_else(|| {
                GpuAttempt::Failed(GlazeError::render("material: missing roughness"))
            })?;
            let metal = input("metallic").ok_or_else(|| {
                GpuAttempt::Failed(GlazeError::render("material: missing metallic"))
            })?;
            let ao = input("ao")
                .ok_or_else(|| GpuAttempt::Failed(GlazeError::render("material: missing ao")))?;
            let mut outs = Vec::with_capacity(7);
            for port in spec.outputs {
                outs.push((
                    port.name.to_string(),
                    ctx.image_buffer(port.name, size * size),
                ));
            }
            let out_refs: [&wgpu::Buffer; 7] = [
                &outs[0].1, &outs[1].1, &outs[2].1, &outs[3].1, &outs[4].1, &outs[5].1, &outs[6].1,
            ];
            ctx.dispatch_material(
                &params_bytes,
                [base, height, rough, metal, ao],
                out_refs,
                w,
                h,
            )
            .map_err(GpuAttempt::Failed)?;
            outputs = outs;
        } else if kind == "ambient_occlusion" {
            let height = input("height").ok_or_else(|| {
                GpuAttempt::Failed(GlazeError::render("ambient_occlusion: missing height"))
            })?;
            let kernel_cpu = eval::gaussian_kernel(params.float("radius") * scale);
            let radius = (kernel_cpu.len() / 2) as i32;
            let mut kernel_data = Vec::with_capacity(kernel_cpu.len() * 4);
            for v in &kernel_cpu {
                kernel_data.extend_from_slice(&v.to_le_bytes());
            }
            while kernel_data.len() % 16 != 0 {
                kernel_data.push(0);
            }
            let kernel_buf = ctx.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("glaze-compute-ao-kernel"),
                size: kernel_data.len() as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            ctx.queue.write_buffer(&kernel_buf, 0, &kernel_data);
            let tmp1 = ctx.image_buffer("ao-tmp1", size * size);
            let tmp2 = ctx.image_buffer("ao-tmp2", size * size);
            let out = ctx.image_buffer("ao-out", size * size);
            let hparams = f32_bytes(&[radius as f32, 1.0, 0.0, 0.0]);
            ctx.dispatch_blur(&hparams, height, &kernel_buf, &tmp1, w, h)
                .map_err(GpuAttempt::Failed)?;
            let vparams = f32_bytes(&[radius as f32, 0.0, 1.0, 0.0]);
            ctx.dispatch_blur(&vparams, &tmp1, &kernel_buf, &tmp2, w, h)
                .map_err(GpuAttempt::Failed)?;
            let ao_params = f32_bytes(&[params.float("intensity"), 0.0, 0.0, 0.0]);
            ctx.dispatch_std(
                "ambient_occlusion",
                &ao_params,
                [Some(height), Some(&tmp2), None],
                &out,
                w,
                h,
            )
            .map_err(GpuAttempt::Failed)?;
            outputs.push((spec.outputs[0].name.to_string(), out));
        } else {
            let in_bufs = match kind {
                "color_ramp" | "levels" | "invert" | "brightness_contrast" | "threshold" => {
                    [input("in"), None, None]
                }
                "blend_gray" | "blend" => [input("a"), input("b"), input("mask")],
                _ => [None, None, None],
            };
            let out = ctx.image_buffer(spec.outputs[0].name, size * size);
            if kind == "color_ramp" {
                let stops = params.stops("stops");
                let mut stop_bytes = Vec::with_capacity(stops.len() * 16);
                for stop in &stops {
                    stop_bytes.extend_from_slice(&f32_bytes(&[
                        stop.pos,
                        stop.color[0],
                        stop.color[1],
                        stop.color[2],
                    ]));
                }
                let stops_buf = ctx.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("glaze-compute-stops"),
                    size: (stops.len() * 16) as u64,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                ctx.queue.write_buffer(&stops_buf, 0, &stop_bytes);
                ctx.dispatch_color_ramp(&params_bytes, in_bufs[0], &stops_buf, &out, w, h)
                    .map_err(GpuAttempt::Failed)?;
            } else {
                ctx.dispatch_std(kind, &params_bytes, in_bufs, &out, w, h)
                    .map_err(GpuAttempt::Failed)?;
            }
            outputs.push((spec.outputs[0].name.to_string(), out));
        }
        // Insert outputs first so the node's own consumers can find them.
        for (port, buffer) in outputs {
            buffers.insert((node_id.clone(), port), buffer);
        }
        // Release intermediate inputs whose last consumer was this node.
        for c in flat.connections.iter().filter(|c| &c.to_node == node_id) {
            let key = (c.from_node.clone(), c.from_port.clone());
            if let Some(count) = remaining.get_mut(&key) {
                *count = count.saturating_sub(1);
                if *count == 0 && c.from_node != material_id {
                    buffers.remove(&key);
                }
            }
        }
    }

    // Read back the material node's seven maps.
    let read = |ctx: &GpuCtx, port: &str| -> std::result::Result<Vec<u8>, GlazeError> {
        let source = buffers
            .get(&(material_id.clone(), port.to_string()))
            .ok_or_else(|| {
                GlazeError::render(format!("GPU evaluation produced no '{port}' output"))
            })?;
        let bytes = (size * size * 16) as u64;
        let staging = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glaze-compute-readback"),
            size: bytes,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("glaze-compute-readback-encoder"),
            });
        encoder.copy_buffer_to_buffer(source, 0, &staging, 0, bytes);
        ctx.submit(encoder);
        let slice = staging.slice(..);
        let (tx, rx) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = ctx.device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|e| GlazeError::render(format!("GPU readback channel failed: {e}")))?
            .map_err(|e| GlazeError::render(format!("GPU readback failed: {e}")))?;
        let mapped = slice.get_mapped_range();
        let data = mapped.to_vec();
        drop(mapped);
        staging.unmap();
        Ok(data)
    };

    let base_bytes = read(&ctx, "base_color").map_err(GpuAttempt::Failed)?;
    let height_bytes = read(&ctx, "height").map_err(GpuAttempt::Failed)?;
    let normal_bytes = read(&ctx, "normal").map_err(GpuAttempt::Failed)?;
    let rough_bytes = read(&ctx, "roughness").map_err(GpuAttempt::Failed)?;
    let metal_bytes = read(&ctx, "metallic").map_err(GpuAttempt::Failed)?;
    let ao_bytes = read(&ctx, "ao").map_err(GpuAttempt::Failed)?;
    let orm_bytes = read(&ctx, "packed_orm").map_err(GpuAttempt::Failed)?;

    let base_color = image_from_rgba(size, &base_bytes);
    let height = image_from_gray(size, &height_bytes);
    let normal = image_from_rgba(size, &normal_bytes);
    let roughness = image_from_gray(size, &rough_bytes);
    let metallic = image_from_gray(size, &metal_bytes);
    let ao = image_from_gray(size, &ao_bytes);
    let orm = image_from_rgba(size, &orm_bytes);

    let material = MaterialMaps {
        base_color: base_color.clone(),
        height: height.clone(),
        normal: normal.clone(),
        roughness: roughness.clone(),
        metallic: metallic.clone(),
        ao: ao.clone(),
        orm: orm.clone(),
        packed: None,
    };
    let source = format!("material node '{material_id}'");
    let channels = CHANNEL_NAMES
        .iter()
        .map(|name| glaze_core::eval::ChannelInfo {
            name: name.to_string(),
            source: source.clone(),
            explicit: false,
        })
        .collect();
    let mut outputs = BTreeMap::new();
    for (port, image) in [
        ("base_color", base_color),
        ("height", height),
        ("normal", normal),
        ("roughness", roughness),
        ("metallic", metallic),
        ("ao", ao),
        ("packed_orm", orm),
    ] {
        outputs.insert((material_id.clone(), port.to_string()), image);
    }
    Ok((
        Evaluation {
            resolution: size,
            memory: glaze_core::eval::MemoryReport::gpu_compute(
                outputs.len(),
                glaze_core::eval::material_map_bytes(&material),
            ),
            outputs,
            material,
            channels,
            order,
        },
        info,
    ))
}

fn read_f32(data: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ])
}

fn image_from_rgba(size: usize, data: &[u8]) -> Image {
    let mut idx = 0usize;
    Image::from_fn_rgba(size, size, |_, _| {
        let offset = idx * 16;
        let c = [
            read_f32(data, offset),
            read_f32(data, offset + 4),
            read_f32(data, offset + 8),
        ];
        idx += 1;
        c
    })
}

fn image_from_gray(size: usize, data: &[u8]) -> Image {
    let mut idx = 0usize;
    Image::from_fn_gray(size, size, |_, _| {
        let v = read_f32(data, idx * 16);
        idx += 1;
        v
    })
}
