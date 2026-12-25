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
    billow, fbm, hash01, hash_cell, hash_u32, perlin01, perlin_signed, ridged, simplex01,
    turbulence, value01, worley,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Progress report for a long evaluation (v3.1.0 editor live render).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EvalProgress {
    /// Finished nodes (waves or rows).
    pub done: usize,
    /// Total nodes (waves or rows).
    pub total: usize,
    /// Phase label, for example `waves` or `rows`.
    pub phase: String,
    /// Elapsed time since the controlled evaluation started, in milliseconds.
    pub elapsed_ms: f64,
}

struct EvalControl {
    cancel: Arc<AtomicBool>,
    progress: Option<Arc<dyn Fn(EvalProgress) + Send + Sync>>,
    started: std::time::Instant,
}

thread_local! {
    static CONTROL: std::cell::RefCell<Option<Arc<EvalControl>>> = const { std::cell::RefCell::new(None) };
}

struct ControlGuard;
impl Drop for ControlGuard {
    fn drop(&mut self) {
        CONTROL.with(|slot| {
            slot.borrow_mut().take();
        });
    }
}

/// Run an evaluation with a cancellation token and an optional progress callback.
/// Cancel checks run between graph waves and before each ready node; a cancelled
/// evaluation returns an error with the message `evaluation cancelled`.
pub fn with_eval_control<T>(
    cancel: Arc<AtomicBool>,
    progress: Option<Arc<dyn Fn(EvalProgress) + Send + Sync>>,
    f: impl FnOnce() -> Result<T>,
) -> Result<T> {
    let control = Arc::new(EvalControl {
        cancel,
        progress,
        started: std::time::Instant::now(),
    });
    CONTROL.with(|slot| {
        slot.borrow_mut().replace(control);
    });
    let _guard = ControlGuard;
    f()
}

/// True when the active controlled evaluation has been asked to cancel.
pub fn cancel_requested() -> bool {
    CONTROL.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|c| c.cancel.load(Ordering::Relaxed))
            .unwrap_or(false)
    })
}

fn active_cancel_token() -> Option<Arc<AtomicBool>> {
    CONTROL.with(|slot| slot.borrow().as_ref().map(|c| c.cancel.clone()))
}

fn check_cancel() -> Result<()> {
    if cancel_requested() {
        Err(GlazeError::evaluation("evaluation cancelled"))
    } else {
        Ok(())
    }
}

fn report_progress(done: usize, total: usize, phase: &str) {
    CONTROL.with(|slot| {
        if let Some(control) = slot.borrow().as_ref() {
            if let Some(cb) = &control.progress {
                cb(EvalProgress {
                    done,
                    total,
                    phase: phase.to_string(),
                    elapsed_ms: control.started.elapsed().as_secs_f64() * 1000.0,
                });
            }
        }
    });
}

/// Canonical map keys of an exported material.
pub const MAP_KEYS: [&str; 7] = [
    "basecolor",
    "height",
    "normal",
    "roughness",
    "metallic",
    "ao",
    "orm",
];

/// Named output channels that a graph can produce.
pub const CHANNEL_NAMES: [&str; 5] = ["basecolor", "roughness", "metallic", "height", "normal"];

/// Description of one resolved channel and where it came from.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChannelInfo {
    /// Canonical channel name: basecolor, roughness, metallic, height or normal.
    pub name: String,
    /// Source description, for example `channel node 'rough'`.
    pub source: String,
    /// True when a Channel node wrote this channel explicitly.
    pub explicit: bool,
}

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
    /// Custom packed map from the project's `channel_pack` when it is present and
    /// enabled; `None` otherwise (v2.5.0).
    pub packed: Option<Image>,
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

/// Memory report for one evaluation (v2.7.0, extended in v2.8.0).
///
/// `mode` is `streaming+tiled` for the memory-aware path (intermediates released
/// after their last consumer and the 2x2 tiled preview written row by row),
/// `standard` for the retained-output path, or `gpu-compute` for the optional GPU
/// node path. `streamed_maps` is true when the final maps and packed map are
/// composed one row at a time and no whole final f32 map buffers exist.
/// `peak_rss_kb` is the process high-water RSS: `VmHWM` from `/proc/self/status`
/// on Linux (falling back to `getrusage` when `/proc` is unavailable),
/// `getrusage(RUSAGE_SELF).ru_maxrss` on macOS (bytes converted to KiB), and
/// `PeakWorkingSetSize` from `GetProcessMemoryInfo` on Windows (bytes converted
/// to KiB). It is a process-wide high-water mark, not per-evaluation counter.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MemoryReport {
    /// Evaluation memory mode: `streaming+tiled`, `standard` or `gpu-compute`.
    pub mode: String,
    /// True when intermediate node outputs were released during evaluation.
    pub streaming: bool,
    /// True when output maps are encoded with row-streamed tiled preview output.
    pub tiled_output: bool,
    /// True when final maps and the packed map are encoded from streamed rows and
    /// never materialise as whole f32 buffers (v2.8.0).
    #[serde(default)]
    pub streamed_maps: bool,
    /// Number of node output buffers released before the material was resolved.
    pub intermediates_released: u64,
    /// Node output buffers kept in `Evaluation::outputs` when evaluation returned.
    pub outputs_retained: usize,
    /// Node output buffers produced in this run (released plus retained).
    pub outputs_total: usize,
    /// Sum of the final material map sample buffers in bytes (0 for streamed maps).
    pub material_map_bytes: u64,
    /// Process high-water RSS in KiB (OS specific; see the struct docs).
    pub peak_rss_kb: Option<u64>,
    /// Total bytes written to streamed spill files in this evaluation (v2.9.0).
    #[serde(default)]
    pub spill_bytes_written: u64,
    /// Peak live spill file size in bytes during this evaluation (v2.9.0).
    #[serde(default)]
    pub peak_spill_bytes: u64,
    /// Effective CPU threads used for graph evaluation in this job (v3.0.0).
    #[serde(default)]
    pub threads_used: usize,
    /// Node output sets reused from the in-memory or on-disk incremental cache (v3.0.0).
    #[serde(default)]
    pub cache_hits: usize,
    /// Node output sets evaluated because no cached entry existed (v3.0.0).
    #[serde(default)]
    pub cache_misses: usize,
    /// Total time spent loading cache hits in milliseconds (v3.0.0).
    #[serde(default)]
    pub cache_hit_ms: f64,
    /// Total time spent storing evaluated node outputs in milliseconds (v3.0.0).
    #[serde(default)]
    pub cache_store_ms: f64,
}

impl MemoryReport {
    /// Report for the GPU compute path.
    pub fn gpu_compute(outputs_retained: usize, material_map_bytes: u64) -> Self {
        Self {
            mode: "gpu-compute".to_string(),
            streaming: false,
            tiled_output: false,
            streamed_maps: false,
            intermediates_released: 0,
            outputs_retained,
            outputs_total: outputs_retained,
            material_map_bytes,
            peak_rss_kb: process_peak_rss_kb(),
            spill_bytes_written: 0,
            peak_spill_bytes: 0,
            threads_used: 1,
            cache_hits: 0,
            cache_misses: 0,
            cache_hit_ms: 0.0,
            cache_store_ms: 0.0,
        }
    }
}

/// Totals for one incremental node cache run (v3.0.0).
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CacheRunStats {
    pub hits: usize,
    pub misses: usize,
    pub hit_ms: f64,
    pub store_ms: f64,
    pub bytes_written: u64,
}

fn apply_cache_stats(memory: &mut MemoryReport, cache: CacheRunStats) {
    memory.cache_hits = cache.hits;
    memory.cache_misses = cache.misses;
    memory.cache_hit_ms = (cache.hit_ms * 1000.0).round() / 1000.0;
    memory.cache_store_ms = (cache.store_ms * 1000.0).round() / 1000.0;
}

/// Process high-water RSS in KiB.
///
/// Linux reads `VmHWM` from `/proc/self/status` and falls back to
/// `getrusage(RUSAGE_SELF)` (`ru_maxrss`, already KiB) when `/proc` is not
/// readable. macOS reads `getrusage(RUSAGE_SELF).ru_maxrss` (bytes, converted to
/// KiB). Windows reads `PeakWorkingSetSize` from `GetProcessMemoryInfo` on the
/// current process (bytes, converted to KiB). `None` is returned only when the
/// OS call fails or reports no value.
pub fn process_peak_rss_kb() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        if let Ok(text) = std::fs::read_to_string("/proc/self/status") {
            for line in text.lines() {
                if let Some(rest) = line.strip_prefix("VmHWM:") {
                    if let Some(kb) = rest
                        .split_whitespace()
                        .next()
                        .and_then(|v| v.parse::<u64>().ok())
                    {
                        return Some(kb);
                    }
                }
            }
        }
    }
    #[cfg(unix)]
    {
        return unix_peak_rss_kb();
    }
    #[cfg(windows)]
    {
        return windows_peak_rss_kb();
    }
    #[allow(unreachable_code)]
    None
}

#[cfg(unix)]
fn unix_peak_rss_kb() -> Option<u64> {
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) };
    if rc != 0 || usage.ru_maxrss <= 0 {
        return None;
    }
    let raw = usage.ru_maxrss as u64;
    // macOS reports bytes; Linux and the BSDs report KiB.
    Some(if cfg!(target_os = "macos") { raw / 1024 } else { raw })
}

#[cfg(windows)]
fn windows_peak_rss_kb() -> Option<u64> {
    use core::ffi::c_void;
    #[repr(C)]
    struct ProcessMemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn K32GetProcessMemoryInfo(
            process: *mut c_void,
            counters: *mut ProcessMemoryCounters,
            cb: u32,
        ) -> i32;
    }
    let mut counters: ProcessMemoryCounters = unsafe { std::mem::zeroed() };
    counters.cb = std::mem::size_of::<ProcessMemoryCounters>() as u32;
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    if ok == 0 || counters.peak_working_set_size == 0 {
        return None;
    }
    Some((counters.peak_working_set_size / 1024) as u64)
}

/// Sum of the final material map sample buffers in bytes.
pub fn material_map_bytes(maps: &MaterialMaps) -> u64 {
    maps.maps().iter().map(|(_, img)| img.byte_len()).sum::<u64>()
        + maps.packed.as_ref().map(|img| img.byte_len()).unwrap_or(0)
}

/// Result of the row-streamed map evaluation (v2.8.0).
///
/// `maps` holds the pinned material and layer node outputs and composes final
/// canonical maps and the packed map one row at a time. No whole final map
/// buffer exists; use [`crate::export::export_streamed_map_set`] or
/// [`crate::export::export_streamed_map_set_selected`] to write PNGs directly
/// from the row generator.
#[derive(Debug, Clone)]
pub struct StreamedEvaluation {
    /// Size of the square maps in pixels.
    pub resolution: usize,
    /// Row-streamed map composer holding pinned node outputs.
    pub maps: crate::stream_maps::StreamedMaps,
    /// Resolved channel list in canonical order, with the source of each channel.
    pub channels: Vec<ChannelInfo>,
    /// Node ids in the deterministic order they were evaluated.
    pub order: Vec<String>,
    /// Memory report for this evaluation.
    pub memory: MemoryReport,
}

/// Result of evaluating a project at a given resolution.
#[derive(Debug, Clone)]
pub struct Evaluation {
    /// Size of the square maps in pixels.
    pub resolution: usize,
    /// Output images of every evaluated node, keyed by `(node id, output port)`.
    pub outputs: BTreeMap<(String, String), Image>,
    /// Final PBR map set resolved from the material node, Channel nodes or output markers.
    pub material: MaterialMaps,
    /// Resolved channel list in canonical order, with the source of each channel.
    pub channels: Vec<ChannelInfo>,
    /// Node ids in the deterministic order they were evaluated.
    pub order: Vec<String>,
    /// Memory report for this evaluation (v2.7.0).
    pub memory: MemoryReport,
}

/// Evaluation device selection for the optional GPU compute path.
///
/// `Auto` uses the GPU path only when a hardware compute adapter exists and the
/// graph uses only GPU-supported nodes; otherwise it uses the CPU path.
/// `Cpu` always uses the CPU path. `Gpu` requests the GPU path and falls back to
/// the CPU path with a reported reason when no suitable adapter exists or the
/// graph is not supported by the GPU path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EvalDevice {
    #[default]
    Auto,
    Cpu,
    Gpu,
}

impl EvalDevice {
    /// Parse `auto`, `cpu` or `gpu` (case-insensitive).
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(EvalDevice::Auto),
            "cpu" => Some(EvalDevice::Cpu),
            "gpu" => Some(EvalDevice::Gpu),
            _ => None,
        }
    }

    /// Lowercase name used in CLI flags, JSON and settings files.
    pub fn as_str(self) -> &'static str {
        match self {
            EvalDevice::Auto => "auto",
            EvalDevice::Cpu => "cpu",
            EvalDevice::Gpu => "gpu",
        }
    }

    /// Device from `GLAZE_EVAL_DEVICE` (`auto`, `cpu` or `gpu`); defaults to `auto`.
    pub fn from_env() -> Self {
        std::env::var("GLAZE_EVAL_DEVICE")
            .ok()
            .and_then(|v| Self::parse(&v))
            .unwrap_or(EvalDevice::Auto)
    }
}

/// Counts for one evaluation pass. Cached nodes reuse stored outputs from an
/// earlier pass; evaluated nodes ran their node code.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EvalStats {
    /// Nodes whose outputs were computed in this pass.
    pub evaluated: usize,
    /// Nodes whose outputs came from the cache in this pass.
    pub cached: usize,
    /// Total nodes in the expanded graph.
    pub total: usize,
    /// Incremental cache hits (in-memory or on-disk) in this pass (v3.0.0).
    pub cache_hits: usize,
    /// Incremental cache misses in this pass (v3.0.0).
    pub cache_misses: usize,
    /// Time loading cache hits in milliseconds (v3.0.0).
    pub cache_hit_ms: f64,
    /// Time storing evaluated outputs in milliseconds (v3.0.0).
    pub cache_store_ms: f64,
}

/// Incremental evaluator that caches node outputs across edits.
///
/// Each node gets a content key: resolution, project seed, node id, node type,
/// parameters and the content keys of its inputs. When one node changes, only that
/// node and the nodes downstream of it get a new key, so their outputs are computed
/// again. All other nodes reuse cached outputs and their images are bit-identical to
/// a full [`evaluate`] call.
#[derive(Debug)]
pub struct IncrementalEvaluator {
    cache: HashMap<u64, Vec<Image>>,
    order: Vec<u64>,
    max_entries: usize,
    stats: EvalStats,
}

impl Default for IncrementalEvaluator {
    fn default() -> Self {
        Self::new()
    }
}

impl IncrementalEvaluator {
    /// Create an empty incremental evaluator.
    pub fn new() -> Self {
        Self {
            cache: HashMap::new(),
            order: Vec::new(),
            max_entries: 2048,
            stats: EvalStats::default(),
        }
    }

    /// Limit how many node output sets stay in memory. Least recently used entries
    /// are dropped first. The default is 2048 entries.
    pub fn with_capacity(max_entries: usize) -> Self {
        let mut ev = Self::new();
        ev.max_entries = max_entries.max(1);
        ev
    }

    /// Evaluate a project and reuse cached outputs for nodes whose inputs did not
    /// change since an earlier call on this evaluator.
    pub fn evaluate(&mut self, project: &Project, resolution: Option<usize>) -> Result<Evaluation> {
        let reg = crate::plugins::active_registry();
        project.validate_strict_with_registry(&reg)?;
        let grouped = crate::groups::expand_groups_with_registry(project, &reg)?;
        let flat = crate::plugins::expand_plugins(&grouped, &reg)?;
        flat.validate_strict_with_registry(&reg)?;
        let mut stats = EvalStats::default();
        crate::eval_cache::begin_run_for("standard", &project.name);
        let result = evaluate_flat(
            &flat,
            resolution,
            default_eval_threads(),
            false,
            Some(&mut self.cache),
            Some(&mut self.order),
            &mut stats,
            None,
            None,
        );
        let cache = crate::eval_cache::end_run();
        let mut ev = result?;
        stats.cache_hits = stats.cached.max(cache.hits);
        stats.cache_misses = cache.misses;
        stats.cache_hit_ms = (cache.hit_ms * 1000.0).round() / 1000.0;
        stats.cache_store_ms = (cache.store_ms * 1000.0).round() / 1000.0;
        apply_cache_stats(&mut ev.memory, cache);
        ev.memory.cache_hits = stats.cache_hits;
        ev.memory.threads_used = default_eval_threads().max(1);
        self.stats = stats;
        self.prune();
        Ok(ev)
    }

    /// Statistics for the last [`IncrementalEvaluator::evaluate`] call.
    pub fn stats(&self) -> EvalStats {
        self.stats
    }

    /// Number of node output sets currently held in the cache.
    pub fn cached_entries(&self) -> usize {
        self.cache.len()
    }

    /// Drop all cached outputs.
    pub fn clear(&mut self) {
        self.cache.clear();
        self.order.clear();
    }

    fn prune(&mut self) {
        if self.cache.len() <= self.max_entries {
            return;
        }
        let mut seen: BTreeSet<u64> = BTreeSet::new();
        let mut keep: Vec<u64> = Vec::with_capacity(self.max_entries);
        for key in self.order.iter().rev() {
            if keep.len() >= self.max_entries {
                break;
            }
            if self.cache.contains_key(key) && seen.insert(*key) {
                keep.push(*key);
            }
        }
        self.cache.retain(|k, _| seen.contains(k));
        self.order = keep;
    }
}

static THREADS_OVERRIDE: std::sync::Mutex<Option<usize>> = std::sync::Mutex::new(None);

/// Set or clear the process-wide CPU thread override used by every evaluation.
pub fn set_threads_override(threads: Option<usize>) {
    if let Ok(mut guard) = THREADS_OVERRIDE.lock() {
        *guard = threads.map(|n| n.max(1));
    }
}

/// Current CPU thread override, if set.
pub fn threads_override() -> Option<usize> {
    THREADS_OVERRIDE.lock().ok().and_then(|g| *g)
}

/// Default number of CPU threads for evaluating independent graph nodes in one job.
/// Precedence: explicit `--threads`/MCP override, `GLAZE_THREADS`, legacy
/// `GLAZE_EVAL_THREADS`, then available CPU parallelism. `1` disables parallel
/// evaluation; `0` or an invalid value is ignored.
pub fn default_eval_threads() -> usize {
    if let Some(n) = threads_override() {
        return n.max(1);
    }
    if let Ok(value) = std::env::var("GLAZE_THREADS") {
        if let Ok(n) = value.trim().parse::<usize>() {
            if n > 0 {
                return n;
            }
        }
    }
    if let Ok(value) = std::env::var("GLAZE_EVAL_THREADS") {
        if let Ok(n) = value.trim().parse::<usize>() {
            if n > 0 {
                return n;
            }
        }
    }
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
}

/// Evaluate a validated project. `resolution` overrides the project resolution when set.
/// Same project + same seed + same resolution = bit-identical images.
/// Independent graph nodes run on up to [`default_eval_threads`] CPU threads; the
/// deterministic node order and every output image stay identical to a serial run.
pub fn evaluate(project: &Project, resolution: Option<usize>) -> Result<Evaluation> {
    evaluate_with_threads(project, resolution, default_eval_threads())
}

/// Output resolutions at or above this edge use memory-aware evaluation by default.
pub const STREAMING_RESOLUTION_THRESHOLD: usize = 2048;

/// Evaluate and drop each intermediate image as soon as its last consumer has run.
/// The material maps are bit-identical to [`evaluate`]; the output map keeps only
/// terminal outputs and the nodes pinned by the material and layer stack.
pub fn evaluate_streaming(project: &Project, resolution: Option<usize>) -> Result<Evaluation> {
    evaluate_with_threads_mode(project, resolution, default_eval_threads(), true)
}

/// Low-memory evaluation with an explicit CPU thread count.
pub fn evaluate_streaming_with_threads(
    project: &Project,
    resolution: Option<usize>,
    threads: usize,
) -> Result<Evaluation> {
    evaluate_with_threads_mode(project, resolution, threads, true)
}

/// Pick the evaluator for an output render: memory-aware at 2048 px and above,
/// or when `GLAZE_EVAL_STREAMING=1`; `GLAZE_EVAL_STREAMING=0` forces the full
/// retained-output evaluator at any size.
pub fn evaluate_auto(project: &Project, resolution: Option<usize>) -> Result<Evaluation> {
    evaluate_auto_with_threads(project, resolution, default_eval_threads())
}

/// Automatic evaluator choice with an explicit CPU thread count, for batch workers.
pub fn evaluate_auto_with_threads(
    project: &Project,
    resolution: Option<usize>,
    threads: usize,
) -> Result<Evaluation> {
    let size = resolution.unwrap_or(project.resolution as usize);
    let streaming = streaming_for_resolution(size);
    evaluate_with_threads_mode(project, resolution, threads, streaming)
}

/// True when the automatic evaluator uses the memory-aware streaming path for
/// this output edge (`GLAZE_EVAL_STREAMING=0/1` overrides the size threshold).
pub fn streaming_for_resolution(resolution: usize) -> bool {
    match std::env::var("GLAZE_EVAL_STREAMING").ok().as_deref() {
        Some("1") | Some("true") => true,
        Some("0") | Some("false") => false,
        _ => resolution >= STREAMING_RESOLUTION_THRESHOLD,
    }
}

/// Evaluate a project and return the number of real image decodes and cache hits
/// made by its per-evaluation image decode cache. Two image nodes that read the
/// same file in one run report one decode and one hit.
pub fn evaluate_with_image_stats(
    project: &Project,
    resolution: Option<usize>,
) -> Result<(Evaluation, u64, u64)> {
    let reg = crate::plugins::active_registry();
    project.validate_strict_with_registry(&reg)?;
    let grouped = crate::groups::expand_groups_with_registry(project, &reg)?;
    let flat = crate::plugins::expand_plugins(&grouped, &reg)?;
    flat.validate_strict_with_registry(&reg)?;
    let cache = crate::image_input::new_image_cache();
    let mut stats = EvalStats::default();
    let ev = evaluate_flat(
        &flat,
        resolution,
        default_eval_threads(),
        false,
        None,
        None,
        &mut stats,
        Some(&cache),
        None,
    )?;
    let (decodes, hits) = cache
        .lock()
        .map(|guard| (guard.decodes, guard.hits))
        .unwrap_or((0, 0));
    Ok((ev, decodes, hits))
}

/// Evaluate a validated project with an explicit CPU thread count for independent
/// graph nodes (`threads` is clamped to at least 1). Results are bit-identical for
/// every thread count and match the serial evaluator.
pub fn evaluate_with_threads(
    project: &Project,
    resolution: Option<usize>,
    threads: usize,
) -> Result<Evaluation> {
    evaluate_with_threads_mode(project, resolution, threads, false)
}

fn evaluate_with_threads_mode(
    project: &Project,
    resolution: Option<usize>,
    threads: usize,
    release_intermediates: bool,
) -> Result<Evaluation> {
    let reg = crate::plugins::active_registry();
    project.validate_strict_with_registry(&reg)?;
    let grouped = crate::groups::expand_groups_with_registry(project, &reg)?;
    let flat = crate::plugins::expand_plugins(&grouped, &reg)?;
    flat.validate_strict_with_registry(&reg)?;
    let mut stats = EvalStats::default();
    crate::eval_cache::begin_run_for("standard", &project.name);
    let result = evaluate_flat(
        &flat,
        resolution,
        threads.max(1),
        release_intermediates,
        None,
        None,
        &mut stats,
        None,
        None,
    );
    let cache = crate::eval_cache::end_run();
    let mut ev = result?;
    ev.memory.threads_used = threads.max(1);
    apply_cache_stats(&mut ev.memory, cache);
    Ok(ev)
}

/// Evaluate a validated project and return a row-streamed map plan. Pinned
/// material and layer node outputs are moved (not cloned); final canonical maps
/// and the packed map are composed one row at a time by the returned plan, so
/// no whole final f32 map buffer is allocated. Use the streamed export writers
/// in [`crate::export`] to encode PNG rows directly from the plan.
pub fn evaluate_streamed_maps(
    project: &Project,
    resolution: Option<usize>,
) -> Result<StreamedEvaluation> {
    evaluate_streamed_maps_with_threads(project, resolution, default_eval_threads())
}

/// Row-streamed map evaluation with an explicit CPU thread count.
pub fn evaluate_streamed_maps_with_threads(
    project: &Project,
    resolution: Option<usize>,
    threads: usize,
) -> Result<StreamedEvaluation> {
    crate::eval_cache::begin_run_for("stream", &project.name);
    let result = evaluate_streamed_maps_inner(project, resolution, threads);
    let cache = crate::eval_cache::end_run();
    let mut ev = result?;
    ev.memory.threads_used = threads.max(1);
    apply_cache_stats(&mut ev.memory, cache);
    Ok(ev)
}

fn evaluate_streamed_maps_inner(
    project: &Project,
    resolution: Option<usize>,
    threads: usize,
) -> Result<StreamedEvaluation> {
    let reg = crate::plugins::active_registry();
    project.validate_strict_with_registry(&reg)?;
    let grouped = crate::groups::expand_groups_with_registry(project, &reg)?;
    let flat = crate::plugins::expand_plugins(&grouped, &reg)?;
    flat.validate_strict_with_registry(&reg)?;
    let mut stats = EvalStats::default();
    let pack_enabled = flat
        .channel_pack
        .as_ref()
        .map(|p| p.enabled)
        .unwrap_or(false);
    let base_material_node = flat.base_material_node().or_else(|| {
        flat.nodes
            .iter()
            .find(|n| crate::nodes::is_material_node_type(&n.node_type))
    });
    let has_channel_nodes = flat.nodes.iter().any(|n| n.node_type == "channel");
    let has_markers = flat.nodes.iter().any(|n| {
        [
            "pbr_base_color",
            "pbr_height",
            "pbr_roughness",
            "pbr_metallic",
            "pbr_ao",
        ]
        .contains(&n.node_type.as_str())
    });
    let mut spill_session = crate::stream_maps::SpillSession::new()?;
    let any_solo = flat.layers.iter().any(|l| l.solo);
    // v2.8.0: when the graph is a plain material + layer stack, evaluate each
    // material subgraph on its own and spill its outputs to row files before
    // the next one starts. This keeps only one material subgraph live in RAM.
    let masks_ok = flat.layers.iter().all(|l| {
        l.mask
            .as_ref()
            .map(|m| {
                flat.nodes.iter().any(|n| {
                    n.id == m.from_node && !crate::nodes::is_material_node_type(&n.node_type)
                })
            })
            .unwrap_or(true)
    });
    let layered_materials_ok = flat.layers.iter().all(|l| {
        flat.nodes
            .iter()
            .any(|n| n.id == l.material && crate::nodes::is_material_node_type(&n.node_type))
    });
    let fast = !pack_enabled
        && !has_channel_nodes
        && !has_markers
        && base_material_node.is_some()
        && layered_materials_ok
        && masks_ok;
    let (base, mut channels, prebuilt, order, released_outputs);
    if fast {
        let bm = base_material_node.as_ref().unwrap();
        let (base_src, _extra, base_order, rel) = evaluate_focused_material(
            &flat,
            &bm.id,
            &[],
            resolution,
            threads.max(1),
            &mut stats,
            &mut spill_session,
            &[],
        )?;
        let mut rel_total = rel;
        let mut order_all = base_order;
        let mut layers_fast = Vec::new();
        for layer in &flat.layers {
            if layer.muted || (any_solo && !layer.solo) {
                continue;
            }
            let mut extras: Vec<String> = Vec::new();
            let mut keep_out: Vec<(String, String)> = Vec::new();
            if let Some(m) = &layer.mask {
                extras.push(m.from_node.clone());
                keep_out.push((m.from_node.clone(), m.from_port.clone()));
            }
            let (top, extra_out, layer_order, rel_layer) = evaluate_focused_material(
                &flat,
                &layer.material,
                &extras,
                resolution,
                threads.max(1),
                &mut stats,
                &mut spill_session,
                &keep_out,
            )?;
            rel_total += rel_layer;
            for id in layer_order {
                if !order_all.contains(&id) {
                    order_all.push(id);
                }
            }
            let mask = match &layer.mask {
                Some(m) => Some(
                    extra_out
                        .get(&(m.from_node.clone(), m.from_port.clone()))
                        .cloned()
                        .ok_or_else(|| {
                            GlazeError::evaluation(format!(
                                "missing evaluated mask output '{}.{}'",
                                m.from_node, m.from_port
                            ))
                            .with_node(m.from_node.clone())
                            .with_port(m.from_port.clone())
                        })?,
                ),
                None => None,
            };
            layers_fast.push(crate::stream_maps::StreamedLayer::from_source(
                top,
                layer.mode.clone(),
                layer.opacity,
                mask,
            ));
        }
        let source = format!("material node '{}'", bm.id);
        let infos = CHANNEL_NAMES
            .iter()
            .map(|name| channel_info(name, source.clone(), false))
            .collect::<Vec<_>>();
        base = base_src;
        channels = infos;
        prebuilt = false;
        order = order_all;
        released_outputs = rel_total;
        let layers = layers_fast;
        if !layers.is_empty() {
            for info in &mut channels {
                if info.name != "normal" {
                    info.source = "layers over base material".to_string();
                    info.explicit = false;
                }
            }
        }
        let size = resolution.unwrap_or(flat.resolution as usize);
        let (spill_bytes_written, peak_spill_bytes) = spill_session.spill_totals();
        let memory = MemoryReport {
            mode: "streaming+tiled".to_string(),
            streaming: true,
            tiled_output: true,
            streamed_maps: true,
            intermediates_released: released_outputs,
            outputs_retained: 0,
            outputs_total: released_outputs as usize,
            material_map_bytes: 0,
            peak_rss_kb: process_peak_rss_kb(),
            spill_bytes_written,
            peak_spill_bytes,
            threads_used: threads.max(1),
            cache_hits: 0,
            cache_misses: 0,
            cache_hit_ms: 0.0,
            cache_store_ms: 0.0,
        };
        let maps = crate::stream_maps::StreamedMaps {
            width: size,
            height: size,
            base,
            layers,
            extra_outputs: BTreeMap::new(),
            channel_pack: None,
            prebuilt,
        };
        return Ok(StreamedEvaluation {
            resolution: size,
            maps,
            channels,
            order,
            memory,
        });
    }
    let GraphEvalOutputs {
        size,
        mut outputs,
        order: order_full,
        released_outputs: rel_full,
        mut spilled_materials,
    } = evaluate_graph_outputs(
        &flat,
        resolution,
        threads.max(1),
        true,
        None,
        None,
        &mut stats,
        None,
        &[],
        Some(&mut spill_session),
        None,
    )?;
    order = order_full;
    released_outputs = rel_full;
    let base_res = if !has_channel_nodes && !has_markers {
        if let Some(m) = base_material_node {
            let source = format!("material node '{}'", m.id);
            let infos = CHANNEL_NAMES
                .iter()
                .map(|name| channel_info(name, source.clone(), false))
                .collect::<Vec<_>>();
            let base = match spilled_materials.remove(&m.id) {
                Some(src) => src,
                None => crate::stream_maps::StreamedSource::from_maps(
                    resolve_material_node_take(&mut outputs, &m.id)?,
                ),
            };
            (base, infos, false)
        } else {
            let (maps, infos) = resolve_material(&flat, &outputs)?;
            (crate::stream_maps::StreamedSource::from_maps(maps), infos, true)
        }
    } else {
        let (maps, infos) = resolve_material(&flat, &outputs)?;
        (crate::stream_maps::StreamedSource::from_maps(maps), infos, true)
    };
    base = base_res.0;
    channels = base_res.1;
    prebuilt = base_res.2;
    let mut layers = Vec::new();
    for layer in &flat.layers {
        if layer.muted || (any_solo && !layer.solo) {
            continue;
        }
        let top = match spilled_materials.remove(&layer.material) {
            Some(src) => src,
            None => crate::stream_maps::StreamedSource::from_maps(
                resolve_material_node_take(&mut outputs, &layer.material)?,
            ),
        };
        let mask = match &layer.mask {
            Some(m) => Some(
                outputs
                    .get(&(m.from_node.clone(), m.from_port.clone()))
                    .cloned()
                    .ok_or_else(|| {
                        GlazeError::evaluation(format!(
                            "missing evaluated mask output '{}.{}'",
                            m.from_node, m.from_port
                        ))
                        .with_node(m.from_node.clone())
                        .with_port(m.from_port.clone())
                    })?,
            ),
            None => None,
        };
        layers.push(crate::stream_maps::StreamedLayer::from_source(
            top,
            layer.mode.clone(),
            layer.opacity,
            mask,
        ));
    }
    if !layers.is_empty() {
        for info in &mut channels {
            if info.name != "normal" {
                info.source = "layers over base material".to_string();
                info.explicit = false;
            }
        }
    }
    let mut extra_outputs: BTreeMap<(String, String), Image> = BTreeMap::new();
    if let Some(pack) = &flat.channel_pack {
        if pack.enabled {
            for entry in pack.channels() {
                if let Some((node_id, port)) = entry.source.trim().split_once(':') {
                    let key = (node_id.trim().to_string(), port.trim().to_string());
                    if !extra_outputs.contains_key(&key) {
                        if let Some(img) = outputs.remove(&key) {
                            extra_outputs.insert(key, img);
                        }
                    }
                }
            }
        }
    }
    outputs.clear();
    let outputs_retained = 0usize;
    let (spill_bytes_written, peak_spill_bytes) = spill_session.spill_totals();
    let memory = MemoryReport {
        mode: "streaming+tiled".to_string(),
        streaming: true,
        tiled_output: true,
        streamed_maps: true,
        intermediates_released: released_outputs,
        outputs_retained,
        outputs_total: released_outputs as usize + outputs_retained,
        material_map_bytes: 0,
        peak_rss_kb: process_peak_rss_kb(),
        spill_bytes_written,
        peak_spill_bytes,
        threads_used: threads.max(1),
        cache_hits: 0,
        cache_misses: 0,
        cache_hit_ms: 0.0,
        cache_store_ms: 0.0,
    };
    let width = size;
    let maps = crate::stream_maps::StreamedMaps {
        width,
        height: size,
        base,
        layers,
        extra_outputs,
        channel_pack: if pack_enabled {
            flat.channel_pack.clone()
        } else {
            None
        },
        prebuilt,
    };
    Ok(StreamedEvaluation {
        resolution: size,
        maps,
        channels,
        order,
        memory,
    })
}

struct ReadyJob<'a> {
    node_id: &'a str,
    spec: &'a NodeSpec,
    params: &'a Params,
    inputs: BTreeMap<String, Image>,
    cancel: Option<Arc<AtomicBool>>,
}

fn eval_ready_job(
    job: &ReadyJob<'_>,
    size: usize,
    scale: f32,
    project_seed: u32,
    image_cache: &crate::image_input::SharedImageCache,
    image_base: Option<&std::path::Path>,
) -> Result<Vec<Image>> {
    if job
        .cancel
        .as_ref()
        .is_some_and(|c| c.load(Ordering::Relaxed))
    {
        return Err(GlazeError::evaluation("evaluation cancelled"));
    }
    let get = |port: &str| -> Option<&Image> { job.inputs.get(port) };
    let produced = eval_node(
        job.spec,
        job.node_id,
        job.params,
        &get,
        size,
        size,
        scale,
        project_seed,
        image_cache,
        image_base,
    )
    .map_err(|e| e.with_node(job.node_id.to_string()))?;
    if produced.len() != job.spec.outputs.len() {
        return Err(GlazeError::evaluation(format!(
            "internal error: node '{}' ({}) returned {} outputs, expected {}",
            job.node_id,
            job.spec.id,
            produced.len(),
            job.spec.outputs.len()
        ))
        .with_node(job.node_id.to_string()));
    }
    Ok(produced)
}

/// Evaluate one material node's ancestor subgraph (plus optional extra source
/// nodes such as a layer mask), spill the material outputs to row files, and
/// return the spilled source and any extra kept outputs.
fn evaluate_focused_material(
    flat: &Project,
    target: &str,
    extra_nodes: &[String],
    resolution: Option<usize>,
    threads: usize,
    stats: &mut EvalStats,
    spill: &mut crate::stream_maps::SpillSession,
    keep_outputs: &[(String, String)],
) -> Result<(
    crate::stream_maps::StreamedSource,
    BTreeMap<(String, String), Image>,
    Vec<String>,
    u64,
)> {
    let mut keep: BTreeSet<String> = BTreeSet::new();
    let mut stack: Vec<String> = Vec::new();
    stack.push(target.to_string());
    stack.extend(extra_nodes.iter().cloned());
    while let Some(id) = stack.pop() {
        if !keep.insert(id.clone()) {
            continue;
        }
        for c in &flat.connections {
            if c.to_node == id && flat.nodes.iter().any(|n| n.id == c.from_node) {
                stack.push(c.from_node.clone());
            }
        }
    }
    let mut sub = flat.clone();
    sub.nodes.retain(|n| keep.contains(&n.id));
    sub.connections
        .retain(|c| keep.contains(&c.from_node) && keep.contains(&c.to_node));
    sub.layers.clear();
    sub.groups.clear();
    sub.channel_pack = None;
    let GraphEvalOutputs {
        mut outputs,
        order,
        released_outputs,
        mut spilled_materials,
        ..
    } = evaluate_graph_outputs(
        &sub,
        resolution,
        threads,
        true,
        None,
        None,
        stats,
        None,
        keep_outputs,
        Some(spill),
        None,
    )?;
    let source = match spilled_materials.remove(target) {
        Some(src) => src,
        None => crate::stream_maps::StreamedSource::from_maps(resolve_material_node_take(
            &mut outputs,
            target,
        )?),
    };
    // Drop outputs of the material node itself if any remain.
    outputs.retain(|(node, _), _| node != target);
    Ok((source, outputs, order, released_outputs))
}

struct GraphEvalOutputs {
    size: usize,
    outputs: BTreeMap<(String, String), Image>,
    order: Vec<String>,
    released_outputs: u64,
    spilled_materials: BTreeMap<String, crate::stream_maps::StreamedSource>,
}

fn evaluate_graph_outputs(
    project: &Project,
    resolution: Option<usize>,
    threads: usize,
    release_intermediates: bool,
    mut cache: Option<&mut HashMap<u64, Vec<Image>>>,
    mut cache_order: Option<&mut Vec<u64>>,
    stats: &mut EvalStats,
    image_cache: Option<&crate::image_input::SharedImageCache>,
    keep_outputs: &[(String, String)],
    mut spill: Option<&mut crate::stream_maps::SpillSession>,
    mut profile: Option<&mut crate::profile::ProfileCollector>,
) -> Result<GraphEvalOutputs> {
    // One decode cache per evaluation run: every image node in this run (including
    // nodes inside baked material stacks and graph_iterate subgraphs) shares it.
    let decode_cache = image_cache
        .cloned()
        .unwrap_or_else(crate::image_input::new_image_cache);
    let image_base = project.base_dir.as_deref();
    let size = resolution.unwrap_or(project.resolution as usize);
    if !(crate::graph::MIN_RESOLUTION as usize..=crate::graph::MAX_RESOLUTION as usize)
        .contains(&size)
    {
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
    stats.total = order.len();
    stats.evaluated = 0;
    stats.cached = 0;

    // Content keys for incremental caching. A key covers the node definition, its
    // compiled parameters, the output size, the project seed and the keys of every
    // connected input. A changed node changes its own key and the keys of all nodes
    // downstream of it; unrelated branches keep their old keys.
    let mut node_keys: BTreeMap<String, u64> = BTreeMap::new();
    if cache.is_some() || crate::eval_cache::disk_cache_allowed() {
        for node_id in &order {
            let (spec, params) = compiled.get(node_id).ok_or_else(|| {
                GlazeError::evaluation(format!("no compiled params for '{node_id}'"))
            })?;
            let mut key = FNV_OFFSET;
            hash_bytes(&mut key, &(size as u64).to_le_bytes());
            hash_bytes(&mut key, &(project_seed as u64).to_le_bytes());
            hash_bytes(&mut key, crate::eval_cache::mode_tag().as_bytes());
            // Salt with the engine version and key scheme so cached entries from
            // another evaluator version can never be served for this build.
            hash_bytes(
                &mut key,
                concat!("glaze-node-key/", env!("CARGO_PKG_VERSION"), "/3").as_bytes(),
            );
            hash_bytes(&mut key, node_id.as_bytes());
            hash_bytes(&mut key, spec.id.as_bytes());
            hash_bytes(&mut key, params.fingerprint(spec).as_bytes());
            if spec.id == "image" {
                // Image node output depends on the resolved file identity, not only
                // the raw path parameter. Hash the canonical path and file content so
                // a moved project or an edited texture never reuses stale samples.
                let raw = params.text("path").trim();
                if !raw.is_empty() {
                    let resolved = crate::image_input::resolve_image_path(image_base, raw);
                    let canonical = std::fs::canonicalize(&resolved).unwrap_or(resolved);
                    hash_bytes(&mut key, canonical.to_string_lossy().as_bytes());
                    match crate::image_cache::sha256_file_hex(&canonical) {
                        Ok(hash) => hash_bytes(&mut key, hash.as_bytes()),
                        Err(_) => hash_bytes(&mut key, b"<unreadable>"),
                    }
                } else {
                    hash_bytes(&mut key, b"<empty-image-path>");
                }
            }
            for port in spec.inputs {
                hash_bytes(&mut key, port.name.as_bytes());
                if let Some(conn) = project.input_connection(node_id, port.name) {
                    hash_bytes(&mut key, conn.from_port.as_bytes());
                    hash_bytes(
                        &mut key,
                        &node_keys
                            .get(&conn.from_node)
                            .copied()
                            .unwrap_or(0)
                            .to_le_bytes(),
                    );
                } else {
                    hash_bytes(&mut key, b"<none>");
                }
            }
            node_keys.insert(node_id.clone(), key);
        }
    }

    // Dependency counts for wave-based evaluation: every node whose inputs are all
    // ready evaluates in the same wave. Ready nodes are visited in id order, so the
    // produced images and reported node order do not depend on thread timing.
    let mut indegree: BTreeMap<String, usize> = order.iter().map(|id| (id.clone(), 0)).collect();
    let mut adj: BTreeMap<String, Vec<String>> =
        order.iter().map(|id| (id.clone(), Vec::new())).collect();
    for c in &project.connections {
        if indegree.contains_key(&c.from_node) && indegree.contains_key(&c.to_node) {
            if let Some(nexts) = adj.get_mut(&c.from_node) {
                nexts.push(c.to_node.clone());
            }
            if let Some(d) = indegree.get_mut(&c.to_node) {
                *d += 1;
            }
        }
    }
    let mut ready: BTreeSet<String> = indegree
        .iter()
        .filter(|(_, d)| **d == 0)
        .map(|(id, _)| id.clone())
        .collect();
    let mut evaluated = 0usize;
    let mut released_outputs: u64 = 0;
    let mut outputs: BTreeMap<(String, String), Image> = BTreeMap::new();
    // Streaming mode: count consumers per source output and pin the nodes that the
    // material and layer stack read after graph evaluation. Other outputs are
    // dropped after the wave that consumes them last.
    let mut consumers: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut pinned_nodes: BTreeSet<String> = BTreeSet::new();
    let mut spilled_materials: BTreeMap<String, crate::stream_maps::StreamedSource> = BTreeMap::new();
    if release_intermediates {
        for c in &project.connections {
            if order.contains(&c.from_node) && order.contains(&c.to_node) {
                *consumers
                    .entry((c.from_node.clone(), c.from_port.clone()))
                    .or_insert(0) += 1;
            }
        }
        for node in &project.nodes {
            if crate::nodes::is_material_node_type(&node.node_type) {
                pinned_nodes.insert(node.id.clone());
            }
            if node.node_type == "channel" {
                if let Some(c) = project.input_connection(&node.id, "in") {
                    pinned_nodes.insert(c.from_node.clone());
                }
            }
        }
        for layer in &project.layers {
            pinned_nodes.insert(layer.material.clone());
            if let Some(mask) = &layer.mask {
                pinned_nodes.insert(mask.from_node.clone());
            }
        }
        if let Some(pack) = &project.channel_pack {
            if pack.enabled {
                for entry in pack.channels() {
                    if let Some((node_id, _)) = entry.source.trim().split_once(':') {
                        pinned_nodes.insert(node_id.trim().to_string());
                    }
                }
            }
        }
    }
    let mut waves_done = 0usize;
    let mut wave_number = 0usize;
    while !ready.is_empty() {
        check_cancel()?;
        let wave: Vec<String> = ready.iter().cloned().collect();
        let wave_size = wave.len();
        ready.clear();
        let mut jobs: Vec<ReadyJob<'_>> = Vec::with_capacity(wave.len());
        let mut job_indices: Vec<usize> = Vec::with_capacity(wave.len());
        let job_nanos: Vec<std::sync::atomic::AtomicU64> = (0..wave.len())
            .map(|_| std::sync::atomic::AtomicU64::new(0))
            .collect();
        let mut produced_slots: Vec<Option<Result<Vec<Image>>>> =
            (0..wave.len()).map(|_| None).collect();
        for (wave_index, node_id) in wave.iter().enumerate() {
            let (spec, params) = compiled.get(node_id).ok_or_else(|| {
                GlazeError::evaluation(format!("no compiled params for '{node_id}'"))
            })?;
            if let (Some(cache_ref), Some(key)) = (cache.as_deref(), node_keys.get(node_id)) {
                if let Some(cached) = cache_ref.get(key) {
                    if cached.len() == spec.outputs.len() {
                        produced_slots[wave_index] = Some(Ok(cached.clone()));
                        stats.cached += 1;
                        stats.cache_hits += 1;
                        continue;
                    }
                }
            }
            // Image nodes always run so the image decode cache reports real decode
            // work; their outputs feed downstream keys, which still use the disk cache.
            if spec.id != "image" && crate::eval_cache::disk_cache_allowed() {
                if let Some(key) = node_keys.get(node_id) {
                    if let Some(cached) = crate::eval_cache::lookup(*key, spec.outputs.len(), size) {
                        produced_slots[wave_index] = Some(Ok(cached));
                        stats.cached += 1;
                        stats.cache_hits += 1;
                        continue;
                    }
                }
            }
            // Snapshot this node's inputs into an owned map. Cloning an input buffer is
            // much cheaper than self-referential borrows across worker threads.
            let mut inputs: BTreeMap<String, Image> = BTreeMap::new();
            for port in spec.inputs {
                if let Some(conn) = project.input_connection(node_id, port.name) {
                    if let Some(img) =
                        outputs.get(&(conn.from_node.clone(), conn.from_port.clone()))
                    {
                        inputs.insert(port.name.to_string(), img.clone());
                    }
                }
            }
            job_indices.push(wave_index);
            jobs.push(ReadyJob {
                node_id: node_id.as_str(),
                spec,
                params,
                inputs,
                cancel: active_cancel_token(),
            });
        }
        let job_results: Vec<Result<Vec<Image>>> = if jobs.len() <= 1 || threads <= 1 {
            jobs.iter()
                .zip(job_indices.iter())
                .map(|(job, wave_index)| {
                    let started = std::time::Instant::now();
                    let result = eval_ready_job(
                        job,
                        size,
                        scale,
                        project_seed,
                        &decode_cache,
                        image_base,
                    );
                    job_nanos[*wave_index]
                        .store(started.elapsed().as_nanos() as u64, Ordering::Relaxed);
                    result
                })
                .collect()
        } else {
            let worker_count = threads.min(jobs.len()).max(1);
            let next = std::sync::atomic::AtomicUsize::new(0);
            let slots: std::sync::Mutex<Vec<Option<Result<Vec<Image>>>>> =
                std::sync::Mutex::new((0..jobs.len()).map(|_| None).collect());
            std::thread::scope(|scope| {
                for _ in 0..worker_count {
                    let jobs = &jobs;
                    let job_indices = &job_indices;
                    let job_nanos = &job_nanos;
                    let next = &next;
                    let slots = &slots;
                    let decode_cache = &decode_cache;
                    scope.spawn(move || loop {
                        let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if index >= jobs.len() {
                            break;
                        }
                        if jobs[index]
                            .cancel
                            .as_ref()
                            .is_some_and(|c| c.load(Ordering::Relaxed))
                        {
                            if let Ok(mut guard) = slots.lock() {
                                guard[index] =
                                    Some(Err(GlazeError::evaluation("evaluation cancelled")));
                            }
                            continue;
                        }
                        let started = std::time::Instant::now();
                        let result = eval_ready_job(
                            &jobs[index],
                            size,
                            scale,
                            project_seed,
                            &decode_cache,
                            image_base,
                        );
                        job_nanos[job_indices[index]]
                            .store(started.elapsed().as_nanos() as u64, Ordering::Relaxed);
                        if let Ok(mut guard) = slots.lock() {
                            guard[index] = Some(result);
                        }
                    });
                }
            });
            let collected = slots
                .into_inner()
                .map_err(|_| GlazeError::evaluation("evaluation worker state lock was poisoned"))?;
            collected
                .into_iter()
                .map(|slot| {
                    slot.unwrap_or_else(|| {
                        Err(GlazeError::evaluation("evaluation worker did not return"))
                    })
                })
                .collect()
        };
        let mut job_iter = job_indices.into_iter().zip(job_results);
        for (wave_index, node_id) in wave.iter().enumerate() {
            let evaluated_now = produced_slots[wave_index].is_none();
            let (spec, _) = compiled.get(node_id).ok_or_else(|| {
                GlazeError::evaluation(format!("no compiled params for '{node_id}'"))
            })?;
            let result = if let Some(slot) = produced_slots[wave_index].take() {
                slot
            } else if let Some((index, result)) = job_iter.next() {
                debug_assert_eq!(index, wave_index);
                result
            } else {
                Err(GlazeError::evaluation("evaluation produced no node result"))
            };
            let produced = result?;
            if let Some(collector) = profile.as_deref_mut() {
                collector.raw.push(crate::profile::RawNodeTiming {
                    node_id: node_id.clone(),
                    node_type: spec.id.to_string(),
                    wave: wave_number,
                    wave_size,
                    evaluated: evaluated_now,
                    cached: !evaluated_now,
                    nanos: if evaluated_now {
                        job_nanos[wave_index].load(Ordering::Relaxed)
                    } else {
                        0
                    },
                });
            }
            if evaluated_now && spec.id != "image" && crate::eval_cache::disk_cache_allowed() {
                if let Some(key) = node_keys.get(node_id) {
                    crate::eval_cache::store(*key, &produced);
                }
            }
            if let (Some(cache_ref), Some(key)) = (cache.as_deref_mut(), node_keys.get(node_id)) {
                if !cache_ref.contains_key(key) {
                    cache_ref.insert(*key, produced.clone());
                }
                if let Some(order) = cache_order.as_deref_mut() {
                    order.push(*key);
                }
            }
            // Cached nodes were counted when their cached outputs were placed in
            // `produced_slots`; all other nodes ran their node code in this pass.
            let _ = wave_index;
            for (pspec, image) in spec.outputs.iter().zip(produced) {
                outputs.insert((node_id.clone(), pspec.name.to_string()), image);
            }
            evaluated += 1;
            waves_done += 1;
            if let Some(nexts) = adj.get(node_id) {
                for next in nexts {
                    if let Some(d) = indegree.get_mut(next) {
                        *d = d.saturating_sub(1);
                        if *d == 0 {
                            ready.insert(next.clone());
                        }
                    }
                }
            }
        }
        wave_number += 1;
        report_progress(waves_done, order.len(), "waves");
        check_cancel()?;
        if release_intermediates {
            for node_id in &wave {
                for c in project.connections.iter().filter(|c| &c.to_node == node_id) {
                    if pinned_nodes.contains(&c.from_node) {
                        continue;
                    }
                    let key = (c.from_node.clone(), c.from_port.clone());
                    let remaining = consumers.entry(key.clone()).or_insert(0);
                    *remaining = remaining.saturating_sub(1);
                    let keep = keep_outputs
                        .iter()
                        .any(|(n, p)| n == &key.0 && p == &key.1);
                    if *remaining == 0 && !keep && outputs.remove(&key).is_some() {
                        released_outputs += 1;
                    }
                }
            }
            // v2.8.0: pinned material node outputs that have no remaining graph
            // consumers are spilled to temporary row files right away, so the
            // streamed plan does not keep several whole f32 material sets in RAM.
            if let Some(session) = spill.as_deref_mut() {
                let material_nodes: Vec<String> = pinned_nodes
                    .iter()
                    .filter(|id| {
                        !spilled_materials.contains_key(*id)
                            && project
                                .nodes
                                .iter()
                                .any(|n| &n.id == *id && crate::nodes::is_material_node_type(&n.node_type))
                    })
                    .cloned()
                    .collect();
                for id in material_nodes {
                    let ports = [
                        "base_color",
                        "height",
                        "normal",
                        "roughness",
                        "metallic",
                        "ao",
                        "packed_orm",
                    ];
                    let ready = ports.iter().all(|port| {
                        let key = (id.clone(), port.to_string());
                        outputs.contains_key(&key)
                            && consumers.get(&key).copied().unwrap_or(0) == 0
                    });
                    if ready {
                        let maps = resolve_material_node_take(&mut outputs, &id)?;
                        let source = session.spill_material(maps, &id)?;
                        spilled_materials.insert(id, source);
                    }
                }
            }
        }
    }
    if evaluated != order.len() {
        return Err(GlazeError::evaluation("graph contains a cycle"));
    }
    stats.evaluated = order.len().saturating_sub(stats.cached);

    Ok(GraphEvalOutputs {
        size,
        outputs,
        order,
        released_outputs,
        spilled_materials,
    })
}

pub(crate) fn evaluate_flat(
    project: &Project,
    resolution: Option<usize>,
    threads: usize,
    release_intermediates: bool,
    cache: Option<&mut HashMap<u64, Vec<Image>>>,
    cache_order: Option<&mut Vec<u64>>,
    stats: &mut EvalStats,
    image_cache: Option<&crate::image_input::SharedImageCache>,
    profile: Option<&mut crate::profile::ProfileCollector>,
) -> Result<Evaluation> {
    let GraphEvalOutputs {
        size,
        mut outputs,
        order,
        mut released_outputs,
        spilled_materials: _,
    } = evaluate_graph_outputs(
        project,
        resolution,
        threads,
        release_intermediates,
        cache,
        cache_order,
        stats,
        image_cache,
        &[],
        None,
        profile,
    )?;
    let pack_enabled = project
        .channel_pack
        .as_ref()
        .map(|p| p.enabled)
        .unwrap_or(false);
    // Memory-aware mode takes the material and layer outputs out of the output map
    // instead of cloning them, so each map has one live buffer. The clone path stays
    // for the full-retained evaluator, GPU reports and projects with channel nodes,
    // output markers or an enabled channel pack.
    let base_material_node = project.base_material_node().or_else(|| {
        project
            .nodes
            .iter()
            .find(|n| crate::nodes::is_material_node_type(&n.node_type))
    });
    let has_channel_nodes = project.nodes.iter().any(|n| n.node_type == "channel");
    let has_markers = project.nodes.iter().any(|n| {
        [
            "pbr_base_color",
            "pbr_height",
            "pbr_roughness",
            "pbr_metallic",
            "pbr_ao",
        ]
        .contains(&n.node_type.as_str())
    });
    let (mut material, mut channels) =
        if release_intermediates && !pack_enabled && !has_channel_nodes && !has_markers {
            if let Some(m) = base_material_node {
                let maps = resolve_material_node_take(&mut outputs, &m.id)?;
                let source = format!("material node '{}'", m.id);
                let infos = CHANNEL_NAMES
                    .iter()
                    .map(|name| channel_info(name, source.clone(), false))
                    .collect::<Vec<_>>();
                (maps, infos)
            } else {
                resolve_material(project, &outputs)?
            }
        } else {
            resolve_material(project, &outputs)?
        };

    // Blend active layers over the base material in stack order.
    if !project.layers.is_empty() {
        let any_solo = project.layers.iter().any(|l| l.solo);
        for layer in &project.layers {
            if layer.muted || (any_solo && !layer.solo) {
                continue;
            }
            let top = if release_intermediates && !pack_enabled {
                resolve_material_node_take(&mut outputs, &layer.material)?
            } else {
                resolve_material_node(project, &outputs, &layer.material)?
            };
            let mask = match &layer.mask {
                Some(m) => Some(
                    outputs
                        .get(&(m.from_node.clone(), m.from_port.clone()))
                        .cloned()
                        .ok_or_else(|| {
                            GlazeError::evaluation(format!(
                                "missing evaluated mask output '{}.{}'",
                                m.from_node, m.from_port
                            ))
                            .with_node(m.from_node.clone())
                            .with_port(m.from_port.clone())
                        })?,
                ),
                None => None,
            };
            crate::layers::blend_layer_into(
                &mut material,
                &top,
                &layer.mode,
                layer.opacity,
                mask.as_ref(),
            )?;
        }
    }
    if !project.layers.is_empty() {
        for info in &mut channels {
            if info.name != "normal" {
                info.source = "layers over base material".to_string();
                info.explicit = false;
            }
        }
    }
    if let Some(pack) = &project.channel_pack {
        if pack.enabled {
            let packed = crate::channel_pack::render_channel_pack(
                pack, &outputs, &material, size, size,
            )?;
            material.packed = Some(packed);
        }
    }
    // Drop any remaining pinned material/layer outputs before the caller encodes
    // maps: in streaming mode the final maps are the only large buffers kept.
    if release_intermediates && !outputs.is_empty() {
        released_outputs += outputs.len() as u64;
        outputs.clear();
    }
    let outputs_retained = outputs.len();
    let memory = MemoryReport {
        mode: if release_intermediates {
            "streaming+tiled".to_string()
        } else {
            "standard".to_string()
        },
        streaming: release_intermediates,
        tiled_output: release_intermediates,
        streamed_maps: false,
        intermediates_released: released_outputs,
        outputs_retained,
        outputs_total: released_outputs as usize + outputs_retained,
        material_map_bytes: material_map_bytes(&material),
        peak_rss_kb: process_peak_rss_kb(),
        spill_bytes_written: 0,
        peak_spill_bytes: 0,
        threads_used: threads.max(1),
        cache_hits: 0,
        cache_misses: 0,
        cache_hit_ms: 0.0,
        cache_store_ms: 0.0,
    };
    Ok(Evaluation {
        resolution: size,
        outputs,
        material,
        channels,
        order,
        memory,
    })
}

/// Resolve a material node by removing its output buffers from `outputs` (no clone).
fn resolve_material_node_take(
    outputs: &mut BTreeMap<(String, String), Image>,
    material_id: &str,
) -> Result<MaterialMaps> {
    let mut take = |port: &str| -> Result<Image> {
        outputs
            .remove(&(material_id.to_string(), port.to_string()))
            .ok_or_else(|| {
                GlazeError::evaluation(format!("missing evaluated output '{material_id}.{port}'"))
                    .with_node(material_id.to_string())
                    .with_port(port.to_string())
            })
    };
    Ok(MaterialMaps {
        base_color: take("base_color")?,
        height: take("height")?,
        normal: take("normal")?,
        roughness: take("roughness")?,
        metallic: take("metallic")?,
        ao: take("ao")?,
        orm: take("packed_orm")?,
        packed: None,
    })
}

fn resolve_material_node(
    project: &Project,
    outputs: &BTreeMap<(String, String), Image>,
    material_id: &str,
) -> Result<MaterialMaps> {
    let _ = project;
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
    Ok(MaterialMaps {
        base_color: get_output(material_id, "base_color")?,
        height: get_output(material_id, "height")?,
        normal: get_output(material_id, "normal")?,
        roughness: get_output(material_id, "roughness")?,
        metallic: get_output(material_id, "metallic")?,
        ao: get_output(material_id, "ao")?,
        orm: get_output(material_id, "packed_orm")?,
        packed: None,
    })
}

fn channel_info(name: &str, source: String, explicit: bool) -> ChannelInfo {
    ChannelInfo {
        name: name.to_string(),
        source,
        explicit,
    }
}

fn resolve_material(
    project: &Project,
    outputs: &BTreeMap<(String, String), Image>,
) -> Result<(MaterialMaps, Vec<ChannelInfo>)> {
    let material_node = project.base_material_node().or_else(|| {
        project
            .nodes
            .iter()
            .find(|n| crate::nodes::is_material_node_type(&n.node_type))
    });
    let channel_nodes: Vec<_> = project
        .nodes
        .iter()
        .filter(|n| n.node_type == "channel")
        .collect();
    let marker_types = [
        "pbr_base_color",
        "pbr_height",
        "pbr_roughness",
        "pbr_metallic",
        "pbr_ao",
    ];
    let has_markers = project
        .nodes
        .iter()
        .any(|n| marker_types.contains(&n.node_type.as_str()));

    let (mut maps, mut infos) = if let Some(m) = material_node {
        let maps = resolve_material_node(project, outputs, &m.id)?;
        let source = format!("material node '{}'", m.id);
        let infos = CHANNEL_NAMES
            .iter()
            .map(|name| channel_info(name, source.clone(), false))
            .collect::<Vec<_>>();
        (maps, infos)
    } else if has_markers {
        resolve_material_markers(project, outputs)?
    } else if !channel_nodes.is_empty() {
        let size = project.resolution as usize;
        let base = Image::new_rgba(size, size, [0.5, 0.5, 0.5, 1.0]);
        let height = Image::new_gray(size, size, 0.5);
        let roughness = Image::new_gray(size, size, 0.5);
        let metallic = Image::new_gray(size, size, 0.0);
        let ao = Image::new_gray(size, size, 1.0);
        let normal = compute_normal(&height, 4.0);
        let orm = pack_orm(&ao, &roughness, &metallic, size, size);
        let maps = MaterialMaps {
            base_color: base,
            height,
            normal,
            roughness,
            metallic,
            ao,
            orm,
            packed: None,
        };
        let infos = CHANNEL_NAMES
            .iter()
            .map(|name| channel_info(name, "default".to_string(), false))
            .collect::<Vec<_>>();
        (maps, infos)
    } else {
        return Err(GlazeError::evaluation(
            "missing material node or channel output nodes".to_string(),
        ));
    };

    // Channel nodes override named channels over the base material.
    let mut height_overridden = false;
    let mut normal_overridden = false;
    for node in &channel_nodes {
        let spec = node_spec("channel")
            .ok_or_else(|| GlazeError::evaluation("channel node specification is missing"))?;
        let params = Params::compile(spec, &node.id, &node.params)?;
        let channel = params.text("channel").to_string();
        let conn = project.input_connection(&node.id, "in").ok_or_else(|| {
            GlazeError::evaluation(format!("channel node '{}' has no input image", node.id))
                .with_node(node.id.clone())
                .with_port("in")
        })?;
        let input = outputs
            .get(&(conn.from_node.clone(), conn.from_port.clone()))
            .ok_or_else(|| {
                GlazeError::evaluation(format!(
                    "missing evaluated input for channel node '{}'",
                    node.id
                ))
                .with_node(conn.from_node.clone())
                .with_port(conn.from_port.clone())
            })?;
        let source = format!("channel node '{}'", node.id);
        match channel.as_str() {
            "basecolor" => maps.base_color = input.to_rgba(),
            "roughness" => maps.roughness = input.to_gray(),
            "metallic" => maps.metallic = input.to_gray(),
            "height" => {
                maps.height = input.to_gray();
                height_overridden = true;
            }
            "normal" => {
                maps.normal = input.to_rgba();
                normal_overridden = true;
            }
            other => {
                return Err(GlazeError::evaluation(format!(
                    "unknown channel '{other}'; choose basecolor, roughness, metallic, height or normal"
                ))
                .with_node(node.id.clone()));
            }
        }
        if let Some(info) = infos.iter_mut().find(|i| i.name == channel) {
            info.source = source;
            info.explicit = true;
        }
    }
    if height_overridden && !normal_overridden {
        maps.normal = compute_normal(&maps.height, 4.0);
        if let Some(info) = infos.iter_mut().find(|i| i.name == "normal") {
            info.source = "generated from height".to_string();
            info.explicit = false;
        }
    }
    maps.orm = pack_orm(
        &maps.ao,
        &maps.roughness,
        &maps.metallic,
        maps.ao.width,
        maps.ao.height,
    );
    Ok((maps, infos))
}

fn resolve_material_markers(
    project: &Project,
    outputs: &BTreeMap<(String, String), Image>,
) -> Result<(MaterialMaps, Vec<ChannelInfo>)> {
    // Fallback: output marker nodes.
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
    let _ = &get_output;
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
    let infos = vec![
        channel_info("basecolor", "pbr_base_color output".to_string(), false),
        channel_info("roughness", "pbr_roughness output".to_string(), false),
        channel_info("metallic", "pbr_metallic output".to_string(), false),
        channel_info("height", "pbr_height output".to_string(), false),
        channel_info("normal", "generated from height".to_string(), false),
    ];
    Ok((
        MaterialMaps {
            base_color,
            height,
            normal,
            roughness,
            metallic,
            ao,
            orm,
            packed: None,
        },
        infos,
    ))
}

pub(crate) fn pack_orm(
    ao: &Image,
    roughness: &Image,
    metallic: &Image,
    w: usize,
    h: usize,
) -> Image {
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

thread_local! {
    static BAKED_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static ITERATE_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static ITERATE_FEEDBACK: std::cell::RefCell<Option<(Image, Image)>> =
        const { std::cell::RefCell::new(None) };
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

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

fn hash_bytes(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *hash ^= *byte as u64;
        *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

#[inline]
fn frac(v: f32) -> f32 {
    v - v.floor()
}

fn parse_pair(text: &str) -> Option<(f32, f32)> {
    let mut it = text.trim().split(',');
    let a = it.next()?.trim().parse::<f32>().ok()?;
    let b = it.next()?.trim().parse::<f32>().ok()?;
    if a.is_finite() && b.is_finite() {
        Some((a, b))
    } else {
        None
    }
}

/// Parse spline control points `x,y;x,y;...`. Returns an evaluation error when fewer
/// than two points are present or a pair is malformed.
fn parse_spline_points(text: &str) -> Result<Vec<(f32, f32)>> {
    let mut pts = Vec::new();
    for part in text.split(';') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((x, y)) = parse_pair(trimmed) else {
            return Err(GlazeError::evaluation(format!(
                "spline points must be x,y pairs separated by ';', got '{trimmed}'"
            )));
        };
        pts.push((x, y));
    }
    if pts.len() < 2 {
        return Err(GlazeError::evaluation(
            "spline needs at least two control points in 'points' (format x,y;x,y)".to_string(),
        ));
    }
    Ok(pts)
}

/// Like [`parse_spline_points`] but caps the curve at eight control points.
fn parse_curve_points(text: &str) -> Result<Vec<(f32, f32)>> {
    let pts = parse_spline_points(text)?;
    if pts.len() > 8 {
        return Err(GlazeError::evaluation(format!(
            "curve supports at most eight control points, got {}",
            pts.len()
        )));
    }
    Ok(pts)
}

/// Parse one `x,y` point for the Bezier control handles.
fn parse_control_point(label: &str, text: &str) -> Result<(f32, f32)> {
    parse_pair(text.trim()).ok_or_else(|| {
        GlazeError::evaluation(format!(
            "Bezier control point '{label}' must be an x,y pair, got '{text}'"
        ))
    })
}

/// Approximate a periodic Catmull-Rom spline through `pts` as a wrapped polyline.
fn spline_polyline(pts: &[(f32, f32)], samples: usize) -> Vec<(f32, f32)> {
    let segs = pts.len() - 1;
    let steps = (samples / segs).max(2);
    let mut poly = Vec::with_capacity(segs * steps + 1);
    for i in 0..segs {
        let p0 = if i == 0 { pts[0] } else { pts[i - 1] };
        let p1 = pts[i];
        let p2 = pts[i + 1];
        let p3 = if i + 2 < pts.len() {
            pts[i + 2]
        } else {
            pts[segs]
        };
        for s_i in 0..steps {
            let t = s_i as f32 / steps as f32;
            let t2 = t * t;
            let t3 = t2 * t;
            let x = 0.5
                * ((2.0 * p1.0)
                    + (-p0.0 + p2.0) * t
                    + (2.0 * p0.0 - 5.0 * p1.0 + 4.0 * p2.0 - p3.0) * t2
                    + (-p0.0 + 3.0 * p1.0 - 3.0 * p2.0 + p3.0) * t3);
            let y = 0.5
                * ((2.0 * p1.1)
                    + (-p0.1 + p2.1) * t
                    + (2.0 * p0.1 - 5.0 * p1.1 + 4.0 * p2.1 - p3.1) * t2
                    + (-p0.1 + 3.0 * p1.1 - 3.0 * p2.1 + p3.1) * t3);
            poly.push((x.rem_euclid(1.0), y.rem_euclid(1.0)));
        }
    }
    poly.push((pts[segs].0.rem_euclid(1.0), pts[segs].1.rem_euclid(1.0)));
    poly
}

/// Wrapped segment vectors and lengths of a polyline.
fn wrapped_segments(poly: &[(f32, f32)]) -> (Vec<(f32, f32, f32, f32, f32)>, f32) {
    let mut segs = Vec::with_capacity(poly.len());
    let mut total = 0.0f32;
    for seg in poly.windows(2) {
        let mut bx = seg[1].0 - seg[0].0;
        let mut by = seg[1].1 - seg[0].1;
        bx -= bx.round();
        by -= by.round();
        let len = bx.hypot(by);
        total += len;
        segs.push((seg[0].0, seg[0].1, bx, by, len));
    }
    (segs, total)
}

/// Point at normalised arc-length position `t` on a wrapped polyline.
fn point_along_polyline(poly: &[(f32, f32)], t: f32) -> (f32, f32) {
    let (segs, total) = wrapped_segments(poly);
    if segs.is_empty() || total <= 1e-9 {
        return poly.first().copied().unwrap_or((0.0, 0.0));
    }
    let target = t.rem_euclid(1.0) * total;
    let mut acc = 0.0f32;
    for (ax, ay, bx, by, len) in segs {
        if acc + len >= target {
            let k = if len > 1e-9 {
                ((target - acc) / len).clamp(0.0, 1.0)
            } else {
                0.0
            };
            return ((ax + bx * k).rem_euclid(1.0), (ay + by * k).rem_euclid(1.0));
        }
        acc += len;
    }
    poly[poly.len() - 1]
}

/// Nearest point on a wrapped polyline to tile position (u, v).
/// Returns the wrapped vector from the query point to the nearest point, the
/// distance and the normalised arc-length position of the nearest point.
fn nearest_on_polyline(poly: &[(f32, f32)], u: f32, v: f32) -> (f32, f32, f32, f32) {
    let (segs, total) = wrapped_segments(poly);
    let mut best = f32::MAX;
    let mut out = (0.0f32, 0.0f32, f32::MAX, 0.0f32);
    let mut acc = 0.0f32;
    for (ax, ay, bx, by, len) in segs {
        let mut px = u - ax;
        let mut py = v - ay;
        px -= px.round();
        py -= py.round();
        let len2 = bx * bx + by * by;
        let t = if len2 > 1e-12 {
            ((px * bx + py * by) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let dx = px - bx * t;
        let dy = py - by * t;
        let d = dx.hypot(dy);
        if d < best {
            best = d;
            let pos = if total > 1e-9 {
                (acc + len * t) / total
            } else {
                0.0
            };
            out = (-dx, -dy, d, pos);
        }
        acc += len;
    }
    if best == f32::MAX {
        out.2 = 1.0e9;
    }
    out
}

/// Parse closed cubic bezier shapes and flatten them into polygons.
/// Shapes are separated by `|`; each shape is a loop of `x,y` anchors separated by `;`.
/// Every segment is a cubic bezier with Catmull-Rom style tangents.
fn parse_bezier_shapes(text: &str) -> Vec<Vec<(f32, f32)>> {
    let mut result = Vec::new();
    for part in text.split('|') {
        let anchors: Vec<(f32, f32)> = part
            .split(';')
            .filter_map(parse_pair)
            .filter(|(x, y)| (0.0..=1.0).contains(x) && (0.0..=1.0).contains(y))
            .collect();
        let n = anchors.len();
        if n < 3 {
            continue;
        }
        let mut poly: Vec<(f32, f32)> = Vec::new();
        const STEPS: usize = 14;
        for i in 0..n {
            let p0 = anchors[(i + n - 1) % n];
            let p1 = anchors[i];
            let p2 = anchors[(i + 1) % n];
            let p3 = anchors[(i + 2) % n];
            let c1 = (p1.0 + (p2.0 - p0.0) / 6.0, p1.1 + (p2.1 - p0.1) / 6.0);
            let c2 = (p2.0 - (p3.0 - p1.0) / 6.0, p2.1 - (p3.1 - p1.1) / 6.0);
            for s in 0..STEPS {
                let t = s as f32 / STEPS as f32;
                let mt = 1.0 - t;
                let x = mt * mt * mt * p1.0
                    + 3.0 * mt * mt * t * c1.0
                    + 3.0 * mt * t * t * c2.0
                    + t * t * t * p2.0;
                let y = mt * mt * mt * p1.1
                    + 3.0 * mt * mt * t * c1.1
                    + 3.0 * mt * t * t * c2.1
                    + t * t * t * p2.1;
                poly.push((x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)));
            }
        }
        result.push(poly);
    }
    result
}

fn point_in_polygon(poly: &[(f32, f32)], x: f32, y: f32) -> bool {
    let mut inside = false;
    let mut j = poly.len().saturating_sub(1);
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / (yj - yi) + xi) {
            inside = !inside;
        }
        j = i;
    }
    inside
}

#[derive(Clone)]
struct ShapeEdges {
    edges: Vec<(f32, f32, f32, f32)>,
    max_r: f32,
}

fn build_shape_edges(mut verts: Vec<(f32, f32)>) -> ShapeEdges {
    let area: f32 = (0..verts.len())
        .map(|i| {
            let (x1, y1) = verts[i];
            let (x2, y2) = verts[(i + 1) % verts.len()];
            x1 * y2 - x2 * y1
        })
        .sum();
    if area < 0.0 {
        verts.reverse();
    }
    let max_r = verts
        .iter()
        .map(|(x, y)| x.hypot(*y))
        .fold(0.0f32, f32::max)
        .max(1e-4);
    let mut edges = Vec::with_capacity(verts.len());
    for i in 0..verts.len() {
        let (ax, ay) = verts[i];
        let (bx, by) = verts[(i + 1) % verts.len()];
        let dx = bx - ax;
        let dy = by - ay;
        let len = dx.hypot(dy).max(1e-6);
        // Outward normal of a counter-clockwise polygon.
        let nx = dy / len;
        let ny = -dx / len;
        edges.push((ax, ay, nx, ny));
    }
    ShapeEdges { edges, max_r }
}

fn shape_edge_ratio(px: f32, py: f32, shape: &ShapeEdges) -> f32 {
    let mut dmax = f32::MIN;
    for &(ax, ay, nx, ny) in &shape.edges {
        dmax = dmax.max((px - ax) * nx + (py - ay) * ny);
    }
    1.0 + dmax / shape.max_r
}

fn star_ratio(lx: f32, ly: f32, points: f32, inner: f32) -> f32 {
    let rr = lx.hypot(ly);
    if rr < 1e-6 {
        return 0.0;
    }
    let a = ly.atan2(lx);
    let lobe = inner + (1.0 - inner) * (0.5 + 0.5 * (points * a).cos());
    rr / lobe.max(1e-4)
}

fn eval_shape_primitive(kind: &str, p: &Params, w: usize, h: usize) -> (Image, Image) {
    let rx = p.int("repeat_x") as f32;
    let ry = p.int("repeat_y") as f32;
    let size = p.float("size");
    let soft = p.float("softness");
    let rot = p.float("rotation").to_radians();
    let edge_width = p.float("edge_width");
    let r = (size * 0.5).max(1e-4);
    let (sa, ca) = rot.sin_cos();
    let aspect = match kind {
        "shape_ellipse" | "shape_rectangle" | "shape_rhombus" => p.float("aspect"),
        _ => 1.0,
    };
    let points = if kind == "shape_star" {
        p.int("points") as f32
    } else {
        5.0
    };
    let inner = if kind == "shape_star" {
        p.float("inner")
    } else {
        0.45
    };
    let thickness = if kind == "shape_cross" {
        p.float("thickness")
    } else {
        0.35
    };
    let sweep = if kind == "shape_pie" {
        p.float("sweep")
    } else {
        360.0
    };
    let start = if kind == "shape_pie" {
        p.float("start_angle")
    } else {
        0.0
    };
    let point_length = if kind == "shape_teardrop" {
        p.float("point_length")
    } else {
        0.6
    };
    let sharpness = if kind == "shape_petal" {
        p.float("sharpness")
    } else {
        0.6
    };
    let fullness = if kind == "shape_heart" {
        p.float("fullness")
    } else {
        0.6
    };

    let poly: Option<ShapeEdges> = match kind {
        "shape_triangle" => {
            let apex = (p.float("apex") * 2.0 - 1.0) * r;
            Some(build_shape_edges(vec![
                (-r, r * 0.9),
                (r, r * 0.9),
                (apex, -r * 0.9),
            ]))
        }
        "shape_trapezoid" => {
            let tw = p.float("top_width");
            Some(build_shape_edges(vec![
                (-r, r),
                (r, r),
                (r * tw, -r),
                (-r * tw, -r),
            ]))
        }
        "shape_parallelogram" => {
            let sk = p.float("skew") * r;
            Some(build_shape_edges(vec![
                (-r + sk, -r),
                (r + sk, -r),
                (r - sk, r),
                (-r - sk, r),
            ]))
        }
        "shape_heart" => {
            let mut verts = Vec::with_capacity(28);
            let width = 0.55 + fullness * 0.6;
            for i in 0..28 {
                let t = i as f32 / 28.0 * std::f32::consts::TAU;
                let st = t.sin();
                let x = 16.0 * st * st * st / 17.0 * width;
                let y = -(13.0 * t.cos()
                    - 5.0 * (2.0 * t).cos()
                    - 2.0 * (3.0 * t).cos()
                    - (4.0 * t).cos())
                    / 17.0;
                verts.push((x * r, y * r));
            }
            Some(build_shape_edges(verts))
        }
        _ => None,
    };
    let circle_ratio = r * aspect;
    let rect_hw = r * aspect.sqrt();
    let rect_hh = r / aspect.sqrt();
    let corner = if kind == "shape_rectangle" {
        p.float("corner").min(0.5) * rect_hw.min(rect_hh)
    } else {
        0.0
    };
    let rhomb_hw = r * aspect;
    // Petal circles.
    let petal_h = r * sharpness.clamp(0.05, 1.0);
    let petal_big_r = (r * r + petal_h * petal_h) / (2.0 * petal_h.max(1e-4));
    let petal_cy = petal_big_r - petal_h;
    // Teardrop tip triangle edges.
    let tip_edges = build_shape_edges(vec![
        (-r * 0.62, 0.0),
        (r * 0.62, 0.0),
        (0.0, r * (1.0 + point_length)),
    ]);
    let ratio_for = |lx: f32, ly: f32| -> f32 {
        match kind {
            "shape_ellipse" => (lx / circle_ratio).hypot(ly / r),
            "shape_rectangle" => {
                let qx = lx.abs() - (rect_hw - corner).max(0.0);
                let qy = ly.abs() - (rect_hh - corner).max(0.0);
                let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - corner;
                1.0 + d / rect_hw.max(rect_hh)
            }
            "shape_rhombus" => lx.abs() / rhomb_hw + ly.abs() / r,
            "shape_star" => star_ratio(lx, ly, points, inner),
            "shape_cross" => {
                let t = thickness;
                let d1 = (lx.abs() / (r * t)).max(ly.abs() / r);
                let d2 = (lx.abs() / r).max(ly.abs() / (r * t));
                d1.min(d2)
            }
            "shape_pie" => {
                let rr = lx.hypot(ly);
                if rr < 1e-4 {
                    return 0.0;
                }
                let d_rad = rr / r;
                if sweep >= 359.5 {
                    return d_rad;
                }
                let a = (ly.atan2(lx).to_degrees() - start).rem_euclid(360.0);
                let ang = if a <= sweep {
                    1.0 - (a.min(sweep - a) / (sweep * 0.5).max(0.5)).min(1.0)
                } else {
                    1.0 + ((a - sweep) / sweep.max(1.0)).min(1.0)
                };
                d_rad.max(ang)
            }
            "shape_teardrop" => {
                let body = lx.hypot(ly) / r;
                let tip = shape_edge_ratio(lx, ly, &tip_edges);
                body.min(tip)
            }
            "shape_petal" => {
                let d1 = lx.hypot(ly - petal_cy) / petal_big_r;
                let d2 = lx.hypot(ly + petal_cy) / petal_big_r;
                d1.max(d2)
            }
            _ => match &poly {
                Some(edges) => shape_edge_ratio(lx, ly, edges),
                None => lx.hypot(ly) / r,
            },
        }
    };

    let mut out = Image::new_gray(w, h, 0.0);
    let mut edge = Image::new_gray(w, h, 0.0);
    let soft_r = soft / r.max(1e-4);
    let mut idx = 0usize;
    for y in 0..h {
        let cy = frac((y as f32 + 0.5) / h as f32 * ry) - 0.5;
        for x in 0..w {
            let cx = frac((x as f32 + 0.5) / w as f32 * rx) - 0.5;
            let lx = cx * ca - cy * sa;
            let ly = cx * sa + cy * ca;
            let d = ratio_for(lx, ly);
            let m = if soft <= 1e-5 {
                if d <= 1.0 {
                    1.0
                } else {
                    0.0
                }
            } else {
                smoothstep(1.0 + soft_r, 1.0 - soft_r, d)
            };
            let e = if edge_width <= 1e-5 {
                0.0
            } else {
                let inner = 1.0 - edge_width;
                let band = if soft <= 1e-5 {
                    if d <= 1.0 && d >= inner {
                        1.0
                    } else {
                        0.0
                    }
                } else {
                    smoothstep(inner - soft_r, inner + soft_r, d)
                        * smoothstep(1.0 + soft_r, 1.0 - soft_r, d)
                };
                band.clamp(0.0, 1.0)
            };
            out.gray_data_mut()[idx] = m;
            edge.gray_data_mut()[idx] = e;
            idx += 1;
        }
    }
    (out, edge)
}

fn scatter_kind_ratio(kind: &str, lx: f32, ly: f32, tri: &ShapeEdges) -> f32 {
    match kind {
        "square" => lx.abs().max(ly.abs()),
        "diamond" => lx.abs() + ly.abs(),
        "star" => star_ratio(lx, ly, 5.0, 0.5),
        "triangle" => shape_edge_ratio(lx, ly, tri),
        "hexagon" => {
            let ax = lx.abs();
            let ay = ly.abs();
            ax.max(ax * 0.5 + ay * 0.866_025_4)
        }
        _ => lx.hypot(ly),
    }
}

fn hash3(ix: i32, iy: i32, iz: i32, period: i32, seed: u32) -> f32 {
    let p = period.max(1);
    let x = ix.rem_euclid(p) as u32;
    let y = iy.rem_euclid(p) as u32;
    let z = iz.rem_euclid(p) as u32;
    let h = x
        .wrapping_mul(0x9e37_79b1)
        .wrapping_add(y.wrapping_mul(0x85eb_ca6b))
        .wrapping_add(z.wrapping_mul(0xc2b2_ae35))
        .wrapping_add(seed.wrapping_mul(0x27d4_eb2d));
    (hash_u32(h) >> 8) as f32 / 16_777_216.0
}

#[inline]
fn fade3(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn value3(u: f32, v: f32, z: f32, period: i32, seed: u32) -> f32 {
    let p = period.max(1);
    let x = u * p as f32;
    let y = v * p as f32;
    let zz = z * p as f32;
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let zi = zz.floor() as i32;
    let xf = fade3(x - xi as f32);
    let yf = fade3(y - yi as f32);
    let zf = fade3(zz - zi as f32);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let c000 = hash3(xi, yi, zi, p, seed);
    let c100 = hash3(xi + 1, yi, zi, p, seed);
    let c010 = hash3(xi, yi + 1, zi, p, seed);
    let c110 = hash3(xi + 1, yi + 1, zi, p, seed);
    let c001 = hash3(xi, yi, zi + 1, p, seed);
    let c101 = hash3(xi + 1, yi, zi + 1, p, seed);
    let c011 = hash3(xi, yi + 1, zi + 1, p, seed);
    let c111 = hash3(xi + 1, yi + 1, zi + 1, p, seed);
    let x00 = lerp(c000, c100, xf);
    let x10 = lerp(c010, c110, xf);
    let x01 = lerp(c001, c101, xf);
    let x11 = lerp(c011, c111, xf);
    let y0 = lerp(x00, x10, yf);
    let y1 = lerp(x01, x11, yf);
    lerp(y0, y1, zf)
}

fn fbm3(u: f32, v: f32, z: f32, scale: i32, octaves: i32, seed: u32) -> f32 {
    let mut sum = 0.0f32;
    let mut amp = 1.0f32;
    let mut norm = 0.0f32;
    let mut p = scale.max(1);
    for o in 0..octaves.max(1) {
        sum += value3(u, v, z, p, seed.wrapping_add(o as u32 * 101)) * amp;
        norm += amp;
        amp *= 0.5;
        p = (p * 2).min(256);
    }
    if norm > 0.0 {
        clamp01(sum / norm)
    } else {
        0.5
    }
}

fn eval_mesh_ao(height: &Image, p: &Params, scale: f32) -> Image {
    let w = height.width;
    let h = height.height;
    let radius = (p.float("radius") * scale).round().max(1.0) as isize;
    let strength = p.float("strength");
    let depth = p.float("depth");
    let samples = p.int("samples").max(4) as usize;
    let steps = p.int("steps").max(2) as usize;
    let src = height.gray_data();
    let mut out = Image::new_gray(w, h, 1.0);
    for y in 0..h {
        for x in 0..w {
            let hc = src[y * w + x];
            let mut occ_sum = 0.0f32;
            for s in 0..samples {
                let a = (s as f32 + 0.5) / samples as f32 * TAU;
                let dx = a.cos();
                let dy = a.sin();
                let mut max_slope = 0.0f32;
                for k in 1..=steps {
                    let t = k as f32 / steps as f32;
                    let dist = radius as f32 * t;
                    let xi =
                        (x as isize + (dx * dist).round() as isize).rem_euclid(w as isize) as usize;
                    let yi =
                        (y as isize + (dy * dist).round() as isize).rem_euclid(h as isize) as usize;
                    let hs = src[yi * w + xi];
                    let slope = (hs - hc) * depth * 2.0 / t.max(1e-3);
                    if slope > max_slope {
                        max_slope = slope;
                    }
                }
                occ_sum += clamp01(max_slope);
            }
            let ao = 1.0 - strength * 0.5 * (occ_sum / samples as f32);
            out.gray_data_mut()[y * w + x] = clamp01(ao);
        }
    }
    out
}

fn eval_volume_sphere(p: &Params, w: usize, h: usize) -> (Image, Image) {
    let kind = p.text("shape").to_string();
    let rx = p.int("repeat_x") as f32;
    let ry = p.int("repeat_y") as f32;
    let radius = p.float("radius") * 0.5;
    let dz_scale = p.float("depth_radius").max(0.02);
    let center_z = p.float("center_z");
    let steps = p.int("steps").max(8) as usize;
    let density = p.float("density");
    let softness = p.float("softness");
    let mut out = Image::new_gray(w, h, 0.0);
    let mut depth_img = Image::new_gray(w, h, 0.5);
    let mut idx = 0usize;
    let soft_r = softness / radius.max(1e-4);
    for y in 0..h {
        let fy = frac((y as f32 + 0.5) / h as f32 * ry) - 0.5;
        for x in 0..w {
            let fx = frac((x as f32 + 0.5) / w as f32 * rx) - 0.5;
            let mut trans = 1.0f32;
            let mut weight_sum = 0.0f32;
            let mut depth_sum = 0.0f32;
            for k in 0..steps {
                let z = (k as f32 + 0.5) / steps as f32;
                let dz = (z - center_z) / dz_scale;
                let d = match kind.as_str() {
                    "torus" => {
                        let ring = radius * 0.62;
                        let tube = radius * 0.34;
                        let d2 = ((fx.hypot(fy) - ring) / tube).powi(2) + (dz / 0.9).powi(2);
                        d2.sqrt()
                    }
                    "cube" => (fx.abs() / radius)
                        .max(fy.abs() / radius)
                        .max((dz).abs().max(0.0)),
                    _ => ((fx / radius).powi(2) + (fy / radius).powi(2) + dz * dz).sqrt(),
                };
                let inside = if softness <= 1e-5 {
                    if d <= 1.0 {
                        1.0
                    } else {
                        0.0
                    }
                } else {
                    smoothstep(1.0 + soft_r, 1.0 - soft_r, d)
                };
                if inside > 0.0 {
                    let alpha = 1.0 - (-density * 4.0 * inside / steps as f32).exp();
                    let wgt = trans * alpha;
                    depth_sum += wgt * z;
                    weight_sum += wgt;
                    trans *= 1.0 - alpha;
                }
            }
            out.gray_data_mut()[idx] = clamp01(1.0 - trans);
            depth_img.gray_data_mut()[idx] = if weight_sum > 1e-6 {
                clamp01(depth_sum / weight_sum)
            } else {
                0.5
            };
            idx += 1;
        }
    }
    (out, depth_img)
}

fn eval_volume_fog(p: &Params, dens: Option<&Image>, w: usize, h: usize) -> (Image, Image) {
    let sc = p.int("scale") as i32;
    let threshold = p.float("threshold");
    let absorption = p.float("absorption");
    let depth = p.float("depth").max(0.05);
    let steps = p.int("steps").max(8) as usize;
    let ca = p.color("color_a");
    let cb = p.color("color_b");
    let s0 = 0x4f47_1a2b;
    let mut out = Image::new_gray(w, h, 0.0);
    let mut color = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
    let mut idx = 0usize;
    for y in 0..h {
        let v = (y as f32 + 0.5) / h as f32;
        for x in 0..w {
            let u = (x as f32 + 0.5) / w as f32;
            let mod_d = dens.map(|im| im.gray_data()[idx]).unwrap_or(1.0);
            let mut trans = 1.0f32;
            let mut acc = [0.0f32; 3];
            for k in 0..steps {
                let z = ((k as f32 + 0.5) / steps as f32) * depth;
                let n = fbm3(u, v, z, sc, 3, s0);
                let d = smoothstep(threshold, (threshold + 0.25).min(1.0), n) * mod_d;
                if d > 1e-5 {
                    let alpha = 1.0 - (-absorption * d / steps as f32).exp();
                    let wgt = trans * alpha;
                    let t = (k as f32 + 0.5) / steps as f32;
                    for j in 0..3 {
                        acc[j] += wgt * (ca[j] + (cb[j] - ca[j]) * t);
                    }
                    trans *= 1.0 - alpha;
                }
            }
            let opacity = clamp01(1.0 - trans);
            out.gray_data_mut()[idx] = opacity;
            color.rgba_data_mut()[idx] = [clamp01(acc[0]), clamp01(acc[1]), clamp01(acc[2]), 1.0];
            idx += 1;
        }
    }
    (out, color)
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
    image_cache: &crate::image_input::SharedImageCache,
    image_base: Option<&std::path::Path>,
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
        "image" => {
            let path_text = p.text("path").trim();
            if path_text.is_empty() {
                return Ok(vec![
                    Image::new_rgba(w, h, [0.5, 0.5, 0.5, 1.0]),
                    Image::new_gray(w, h, 0.5),
                    Image::new_gray(w, h, 1.0),
                ]);
            }
            let loaded = match crate::image_input::load_image_cached(
                image_base,
                path_text,
                image_cache,
            ) {
                Ok((loaded, _resolved)) => loaded,
                Err(e) => {
                    let resolved = crate::image_input::resolve_image_path(image_base, path_text);
                    let is_absolute = std::path::Path::new(path_text).is_absolute();
                    let missing = !resolved.exists();
                    let message = if missing {
                        match (image_base, is_absolute) {
                            (Some(base), false) => format!(
                                "image node '{node_id}' is missing image file '{path_text}': not found at '{}' (resolved against project folder '{}' with current-directory fallback)",
                                resolved.display(),
                                base.display()
                            ),
                            _ => format!(
                                "image node '{node_id}' is missing image file '{path_text}': not found at '{}'",
                                resolved.display()
                            ),
                        }
                    } else {
                        format!(
                            "image node '{node_id}' cannot load image '{path_text}' (resolved to '{}'): {}",
                            resolved.display(),
                            e.message
                        )
                    };
                    return Err(GlazeError::evaluation(message)
                        .with_node(node_id)
                        .with_param("path"));
                }
            };
            let color_space = crate::image_input::ImageColorSpace::parse(p.text("color_space"))
                .unwrap_or(crate::image_input::ImageColorSpace::Srgb);
            let wrap = crate::image_input::ImageWrap::parse(p.text("wrap"))
                .unwrap_or(crate::image_input::ImageWrap::Tile);
            let color = crate::image_input::evaluate_image_node(&loaded, w, h, color_space, wrap);
            let gray = crate::image_input::linear_gray_from_rgba(&color);
            let alpha = crate::image_input::alpha_from_rgba(&color);
            return Ok(vec![color, gray, alpha]);
        }
        "channel_split" => {
            let src = req("in")?;
            let mut r = Image::new_gray(w, h, 0.0);
            let mut g = Image::new_gray(w, h, 0.0);
            let mut b = Image::new_gray(w, h, 0.0);
            let mut a = Image::new_gray(w, h, 1.0);
            for y in 0..h {
                for x in 0..w {
                    let px = src.pixel(x as isize, y as isize);
                    let idx = y * w + x;
                    r.gray_data_mut()[idx] = if src.color { px[0] } else { px[0] };
                    g.gray_data_mut()[idx] = if src.color { px[1] } else { px[0] };
                    b.gray_data_mut()[idx] = if src.color { px[2] } else { px[0] };
                    a.gray_data_mut()[idx] = if src.color { px[3] } else { 1.0 };
                }
            }
            return Ok(vec![r, g, b, a]);
        }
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
                    if d <= 1.0 {
                        1.0
                    } else {
                        0.0
                    }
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
                if flip {
                    1.0 - val
                } else {
                    val
                }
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
        "slope_blur" => {
            let img = req("in")?;
            let radius = p.float("radius") * scale;
            let samples = p.int("samples").max(2) as usize;
            let direction = p.text("direction").to_string();
            let strength = p.float("strength");
            let inv_w = 1.0 / w as f32;
            let inv_h = 1.0 / h as f32;
            let mut out = Image::new_gray(w, h, 0.0);
            for y in 0..h {
                for x in 0..w {
                    let (gx, gy) = sobel_gray(img, x as isize, y as isize);
                    let (dx, dy) = match direction.as_str() {
                        "horizontal" => (1.0, 0.0),
                        "vertical" => (0.0, 1.0),
                        _ => {
                            let mag = gx.hypot(gy);
                            let gain = (mag * strength * 8.0).clamp(0.05, 1.0);
                            if mag > 1e-6 {
                                (gx / mag * gain, gy / mag * gain)
                            } else {
                                (1.0, 0.0)
                            }
                        }
                    };
                    let u = (x as f32 + 0.5) / w as f32;
                    let v = (y as f32 + 0.5) / h as f32;
                    let mut sum = 0.0;
                    for i in 0..samples {
                        let t = (i as f32 / (samples - 1) as f32 - 0.5) * 2.0 * radius;
                        sum += img.sample_channel(u + t * dx * inv_w, v + t * dy * inv_h, 0);
                    }
                    out.gray_data_mut()[y * w + x] = clamp01(sum / samples as f32);
                }
            }
            out
        }
        "non_uniform_blur" => {
            let img = req("in")?;
            let mask = input("mask");
            let radius = p.float("radius") * scale;
            let samples = p.int("samples").max(4) as usize;
            let min_radius = p.float("min_radius");
            let inv_w = 1.0 / w as f32;
            let inv_h = 1.0 / h as f32;
            const GOLDEN_ANGLE: f32 = 2.399_963_2;
            let mut out = Image::new_gray(w, h, 0.0);
            for y in 0..h {
                for x in 0..w {
                    let i = y * w + x;
                    let m = mask
                        .map(|im| im.gray_data()[i])
                        .unwrap_or(1.0)
                        .clamp(0.0, 1.0);
                    let eff = radius * (min_radius + (1.0 - min_radius) * m);
                    let u = (x as f32 + 0.5) / w as f32;
                    let v = (y as f32 + 0.5) / h as f32;
                    let mut sum = img.gray_data()[i];
                    for s in 0..samples {
                        let a = s as f32 * GOLDEN_ANGLE;
                        let rr = ((s as f32 + 0.5) / samples as f32).sqrt() * eff;
                        sum += img.sample_channel(
                            u + rr * a.cos() * inv_w,
                            v + rr * a.sin() * inv_h,
                            0,
                        );
                    }
                    out.gray_data_mut()[i] = clamp01(sum / (samples + 1) as f32);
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
        "auto_levels" => {
            let img = req("in")?;
            let data = img.gray_data();
            let n = w * h;
            let bins = 4096usize;
            let mut hist = vec![0u32; bins];
            for &v in data {
                let b = ((clamp01(v) * (bins - 1) as f32).round() as usize).min(bins - 1);
                hist[b] += 1;
            }
            let percentile_value = |pct: f32| -> f32 {
                let target = (pct.clamp(0.0, 100.0) / 100.0) * n as f32;
                let mut acc = 0u32;
                for (b, &count) in hist.iter().enumerate() {
                    acc += count;
                    if acc as f32 >= target {
                        return b as f32 / (bins - 1) as f32;
                    }
                }
                1.0
            };
            let low = percentile_value(p.float("low_percentile"));
            let high = percentile_value(p.float("high_percentile")).max(low + 1e-4);
            let strength = p.float("strength").clamp(0.0, 1.0);
            let inv = p.bool("invert");
            let mut out = Image::new_gray(w, h, 0.0);
            for i in 0..n {
                let x = clamp01(data[i]);
                let normalized = clamp01((x - low) / (high - low));
                let v = clamp01(x + (normalized - x) * strength);
                out.gray_data_mut()[i] = if inv { 1.0 - v } else { v };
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
                    if x >= in_high {
                        1.0
                    } else {
                        0.0
                    }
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
                    if x >= t {
                        1.0
                    } else {
                        0.0
                    }
                } else {
                    smoothstep(t - soft, t + soft, x)
                };
            }
            out
        }
        "curve_gradient" => {
            let curve = p.curve("curve");
            let (dx, dy) = lattice_direction(p.float("angle"), p.int("repeat") as i32);
            let phase = p.float("phase");
            let mode = p.text("mode").to_string();
            gray(&|u, v| {
                let t = dx as f32 * u + dy as f32 * v + phase;
                let pos = match mode.as_str() {
                    "repeat" => frac(t),
                    _ => 1.0 - (2.0 * frac(t) - 1.0).abs(),
                };
                sample_curve(&curve, pos)
            })
        }
        "value_processor" => {
            let img = req("in")?;
            let cr = p.curve("curve_r");
            let cg = p.curve("curve_g");
            let cb = p.curve("curve_b");
            let ca = p.curve("curve_a");
            let src = img.to_rgba();
            let mut out = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
            for i in 0..w * h {
                let px = src.rgba_data()[i];
                out.rgba_data_mut()[i] = [
                    clamp01(sample_curve(&cr, clamp01(px[0]))),
                    clamp01(sample_curve(&cg, clamp01(px[1]))),
                    clamp01(sample_curve(&cb, clamp01(px[2]))),
                    clamp01(sample_curve(&ca, clamp01(px[3]))),
                ];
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
        "quantize" => {
            let img = req("in")?;
            let steps = p.int("steps").max(2) as f32;
            let dither = p.float("dither");
            const BAYER: [f32; 16] = [
                0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0,
                5.0,
            ];
            let mut out = Image::new_gray(w, h, 0.0);
            for y in 0..h {
                for x in 0..w {
                    let i = y * w + x;
                    let b = BAYER[(y & 3) * 4 + (x & 3)] / 16.0 - 0.5;
                    let t = img.gray_data()[i] * (steps - 1.0) + b * dither;
                    out.gray_data_mut()[i] = (t.round() / (steps - 1.0)).clamp(0.0, 1.0);
                }
            }
            out
        }
        "custom_function" => {
            let img = req("in")?;
            let second = input("b");
            let ast = parse_expression(p.text("expression"))
                .map_err(|msg| GlazeError::evaluation(format!("custom function: {msg}")))?;
            let mut out = Image::new_gray(w, h, 0.0);
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let i = y * w + x;
                    let xv = img.gray_data()[i];
                    let yv = second.map(|im| im.gray_data()[i]).unwrap_or(0.5);
                    let value = eval_expression(&ast, xv, yv, u, v);
                    out.gray_data_mut()[i] = if value.is_finite() {
                        clamp01(value)
                    } else {
                        0.0
                    };
                }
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
        "layer_blend" => {
            let mut base = MaterialMaps {
                base_color: req("base_color")?.to_rgba(),
                height: req("base_height")?.clone(),
                normal: req("base_normal")?.to_rgba(),
                roughness: req("base_roughness")?.clone(),
                metallic: req("base_metallic")?.clone(),
                ao: req("base_ao")?.clone(),
                orm: Image::new_gray(w, h, 0.0),
                packed: None,
            };
            let top = MaterialMaps {
                base_color: req("top_color")?.to_rgba(),
                height: req("top_height")?.clone(),
                normal: req("top_normal")?.to_rgba(),
                roughness: req("top_roughness")?.clone(),
                metallic: req("top_metallic")?.clone(),
                ao: req("top_ao")?.clone(),
                orm: Image::new_gray(w, h, 0.0),
                packed: None,
            };
            let mode = p.text("mode").to_string();
            let opacity = p.float("opacity");
            crate::layers::blend_layer_maps(&mut base, &top, &mode, opacity, input("mask"))?;
            return Ok(vec![
                base.base_color,
                base.height,
                base.normal,
                base.roughness,
                base.metallic,
                base.ao,
            ]);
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
                    out.gray_data_mut()[idx] =
                        clamp01(img.sample_channel(u + off * ca, v + off * sa, 0));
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
            let stagger = p.float("stagger");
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
                    let row_shift = if ty.rem_euclid(2) == 1 { stagger } else { 0.0 };
                    let su = (lx + 0.5 + ox + row_shift).rem_euclid(1.0);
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
                    out.rgba_data_mut()[idx] =
                        [clamp01(rgb[0]), clamp01(rgb[1]), clamp01(rgb[2]), 1.0];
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

        // ---- v0.3.0: masks, generators and shapes ----
        "tile_generator" => {
            let rx = p.int("rows") as f32;
            let ry = p.int("cols") as f32;
            let gap = p.float("gap");
            let roundness = p.float("roundness");
            let rotation = p.float("rotation").to_radians();
            let scale_var = p.float("scale_variation");
            let offset_var = p.float("offset_variation");
            let ca = p.color("color_a");
            let cb = p.color("color_b");
            let variation = p.float("variation");
            let s0 = seed(p.int("seed"));
            let mut cmask = Image::new_gray(w, h, 0.0);
            let mut ccol = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
            let mut idx = 0;
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let cx = (u * rx).floor() as i32;
                    let cy = (v * ry).floor() as i32;
                    let fx = frac(u * rx) - 0.5;
                    let fy = frac(v * ry) - 0.5;
                    let h1 = hash_cell(cx, cy, 4096, s0);
                    let h2 = hash_cell(cx, cy, 4096, s0 ^ 0x9e37);
                    let h3 = hash_cell(cx, cy, 4096, s0 ^ 0x51ed);
                    let r1 = (h1 & 0xffff) as f32 / 65535.0;
                    let r2 = ((h1 >> 16) & 0xffff) as f32 / 65535.0;
                    let r3 = (h2 & 0xffff) as f32 / 65535.0;
                    let r4 = ((h2 >> 16) & 0xffff) as f32 / 65535.0;
                    let r5 = (h3 & 0xffff) as f32 / 65535.0;
                    let ox = (r1 - 0.5) * 2.0 * offset_var;
                    let oy = (hash_cell(cx, cy, 4096, s0 ^ 0x7f4a) as f32 / 4294967295.0 - 0.5)
                        * 2.0
                        * offset_var;
                    let fx = fx - ox;
                    let fy = fy - oy;
                    let ang = (r2 - 0.5) * 2.0 * rotation;
                    let (sa, ca_rot) = ang.sin_cos();
                    let sc = (1.0 - scale_var * r3).max(1e-3);
                    let lx = (fx * ca_rot - fy * sa) / sc;
                    let ly = (fx * sa + fy * ca_rot) / sc;
                    let half = (0.5 - gap * 0.5).max(1e-4);
                    let r = roundness.min(half * 0.9).max(0.0);
                    let qx = lx.abs() - (half - r);
                    let qy = ly.abs() - (half - r);
                    let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
                    let m = sdf_mask(d, 0.01);
                    cmask.gray_data_mut()[idx] = m;
                    let mut c = [0.0f32; 3];
                    for k in 0..3 {
                        c[k] = ca[k] + (cb[k] - ca[k]) * r4;
                    }
                    let bright = 1.0 + variation * (r5 - 0.5);
                    let mortar = (ca[0] + cb[0]) * 0.125;
                    let mortar_g = (ca[1] + cb[1]) * 0.125;
                    let mortar_b = (ca[2] + cb[2]) * 0.125;
                    ccol.rgba_data_mut()[idx] = [
                        clamp01(mortar + (clamp01(c[0] * bright) - mortar) * m),
                        clamp01(mortar_g + (clamp01(c[1] * bright) - mortar_g) * m),
                        clamp01(mortar_b + (clamp01(c[2] * bright) - mortar_b) * m),
                        1.0,
                    ];
                    idx += 1;
                }
            }
            return Ok(vec![ccol, cmask]);
        }
        "shape_curve" => {
            let polys = parse_bezier_shapes(p.text("shapes"));
            let threshold = p.float("threshold");
            let softness = p.float("softness");
            let mut img = Image::new_gray(w, h, 0.0);
            let data = img.gray_data_mut();
            let mut idx = 0usize;
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let mut sum = 0.0f32;
                    for poly in &polys {
                        if point_in_polygon(poly, u, v) {
                            sum += 1.0;
                        }
                    }
                    let m = if softness <= 1e-6 {
                        if sum >= threshold {
                            1.0
                        } else {
                            0.0
                        }
                    } else {
                        let t = ((sum - threshold + softness) / (2.0 * softness)).clamp(0.0, 1.0);
                        t * t * (3.0 - 2.0 * t)
                    };
                    data[idx] = m;
                    idx += 1;
                }
            }
            return Ok(vec![img]);
        }
        "flood_fill_random_grayscale" => {
            let img = req("in")?;
            let data = img.gray_data();
            let n = w * h;
            let threshold = p.float("threshold");
            let min = p.float("min").min(p.float("max"));
            let max = p.float("min").max(p.float("max"));
            let s0 = seed(p.int("seed"));
            let mut out = Image::new_gray(w, h, 0.0);
            let mut visited = vec![false; n];
            let mut comp = 0i32;
            for start in 0..n {
                if visited[start] || data[start] < threshold {
                    continue;
                }
                let value = min + (max - min) * hash01(comp, 13, 4096, s0);
                let mut stack = vec![start];
                visited[start] = true;
                while let Some(i) = stack.pop() {
                    out.gray_data_mut()[i] = value;
                    let x = i % w;
                    let y = i / w;
                    let neighbors = [
                        (x + w - 1) % w + y * w,
                        (x + 1) % w + y * w,
                        x + ((y + h - 1) % h) * w,
                        x + ((y + 1) % h) * w,
                    ];
                    for nb in neighbors {
                        if !visited[nb] && data[nb] >= threshold {
                            visited[nb] = true;
                            stack.push(nb);
                        }
                    }
                }
                comp += 1;
            }
            return Ok(vec![out]);
        }
        "flood_fill" | "flood_fill_random" => {
            let src = req("in")?.to_rgba();
            let sw = src.width;
            let sh = src.height;
            let tolerance = p.float("tolerance");
            let opacity = p.float("opacity");
            let random = spec.id == "flood_fill_random";
            let mut seeds: Vec<(f32, f32, [f32; 3], f32)> = Vec::new();
            if random {
                let count = p.int("count").max(1) as usize;
                let jitter = p.float("jitter");
                let ca = p.color("color_a");
                let cb = p.color("color_b");
                let variation = p.float("variation");
                let s0 = seed(p.int("seed"));
                let cols = (count as f32).sqrt().ceil().max(1.0) as usize;
                let rows = count.div_ceil(cols);
                for i in 0..count {
                    let gx = (i % cols) as i32;
                    let gy = (i / cols) as i32;
                    let jx = (hash01(gx, gy, cols as i32, s0) - 0.5) * jitter;
                    let jy = (hash01(gx, gy, rows as i32, s0 ^ 0x51ed) - 0.5) * jitter;
                    let u = (gx as f32 + 0.5 + jx) / cols as f32;
                    let v = (gy as f32 + 0.5 + jy) / rows as f32;
                    let t = hash01(gx, gy, cols as i32, s0 ^ 0x9e37);
                    let mut col = [0.0f32; 3];
                    for k in 0..3 {
                        col[k] = ca[k] + (cb[k] - ca[k]) * t;
                    }
                    let bright = 1.0 + variation * (hash01(gx, gy, rows as i32, s0 ^ 0x2545) - 0.5);
                    for k in 0..3 {
                        col[k] = clamp01(col[k] * bright);
                    }
                    seeds.push((u.rem_euclid(1.0), v.rem_euclid(1.0), col, t));
                }
            } else {
                let fill = p.color("color");
                for part in p.text("seeds").split(';') {
                    if let Some((u, v)) = parse_pair(part) {
                        seeds.push((u.rem_euclid(1.0), v.rem_euclid(1.0), fill, 0.0));
                    }
                }
            }
            let mut out = src.clone();
            let mut mask = Image::new_gray(sw, sh, 0.0);
            let mut visited = vec![false; sw * sh];
            let src_px = src.rgba_data();
            for (su, sv, fill, _) in seeds {
                let sx = ((su * sw as f32).floor() as isize).clamp(0, sw as isize - 1) as usize;
                let sy = ((sv * sh as f32).floor() as isize).clamp(0, sh as isize - 1) as usize;
                let start = sy * sw + sx;
                if visited[start] {
                    continue;
                }
                let seed_col = src_px[start];
                let mut stack = vec![start];
                visited[start] = true;
                while let Some(i) = stack.pop() {
                    let pcol = src_px[i];
                    let d = (pcol[0] - seed_col[0])
                        .abs()
                        .max((pcol[1] - seed_col[1]).abs())
                        .max((pcol[2] - seed_col[2]).abs());
                    if d > tolerance {
                        continue;
                    }
                    out.rgba_data_mut()[i] = [
                        clamp01(pcol[0] + (fill[0] - pcol[0]) * opacity),
                        clamp01(pcol[1] + (fill[1] - pcol[1]) * opacity),
                        clamp01(pcol[2] + (fill[2] - pcol[2]) * opacity),
                        pcol[3],
                    ];
                    mask.gray_data_mut()[i] = 1.0;
                    let x = i % sw;
                    let y = i / sw;
                    if x > 0 && !visited[i - 1] {
                        visited[i - 1] = true;
                        stack.push(i - 1);
                    }
                    if x + 1 < sw && !visited[i + 1] {
                        visited[i + 1] = true;
                        stack.push(i + 1);
                    }
                    if y > 0 && !visited[i - sw] {
                        visited[i - sw] = true;
                        stack.push(i - sw);
                    }
                    if y + 1 < sh && !visited[i + sw] {
                        visited[i + sw] = true;
                        stack.push(i + sw);
                    }
                }
            }
            return Ok(vec![out, mask]);
        }
        "scatter_points" => {
            let n = p.int("scale") as f32;
            let ni = p.int("scale") as i32;
            let jitter = p.float("jitter");
            let radius = p.float("radius");
            let radius_var = p.float("radius_variation");
            let softness = p.float("softness");
            let shape = p.text("shape").to_string();
            let ca = p.color("color_a");
            let cb = p.color("color_b");
            let variation = p.float("variation");
            let s0 = seed(p.int("seed"));
            let mut cmask = Image::new_gray(w, h, 0.0);
            let mut ccol = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
            let mut idx = 0;
            let bg = [
                (ca[0] + cb[0]) * 0.125,
                (ca[1] + cb[1]) * 0.125,
                (ca[2] + cb[2]) * 0.125,
            ];
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let gx = (u * n).floor() as i32;
                    let gy = (v * n).floor() as i32;
                    let mut best = f32::MAX;
                    let mut best_h = 0u32;
                    let mut best_r = 1.0f32;
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            let nx = gx + dx;
                            let ny = gy + dy;
                            let h = hash_cell(nx, ny, ni, s0);
                            let r1 = (h & 0xffff) as f32 / 65535.0;
                            let r2 = ((h >> 16) & 0xffff) as f32 / 65535.0;
                            let hh = hash_cell(nx, ny, ni, s0 ^ 0x3c6e);
                            let r3 = (hh & 0xffff) as f32 / 65535.0;
                            let _r4 = ((hh >> 16) & 0xffff) as f32 / 65535.0;
                            let px = (nx as f32 + 0.5 + jitter * (r1 - 0.5)) / n;
                            let py = (ny as f32 + 0.5 + jitter * (r2 - 0.5)) / n;
                            let mut ddx = u - px;
                            let mut ddy = v - py;
                            ddx -= ddx.round();
                            ddy -= ddy.round();
                            let cx = ddx * n;
                            let cy = ddy * n;
                            let r = radius * (1.0 - radius_var * 0.6 * (1.0 - r3)).max(0.01);
                            let metric = match shape.as_str() {
                                "square" => cx.abs().max(cy.abs()),
                                "diamond" => cx.abs() + cy.abs(),
                                "star" => {
                                    let ang = cy.atan2(cx);
                                    let rr = cx.hypot(cy);
                                    rr * (1.0 - 0.45 * (5.0 * ang).cos().max(0.0))
                                }
                                _ => cx.hypot(cy),
                            };
                            let d = metric - r;
                            if d < best {
                                best = d;
                                best_h = hh ^ h;
                                best_r = r3;
                            }
                        }
                    }
                    let dt = best / n;
                    let soft = (softness * radius / n).max(1e-5);
                    let m = sdf_mask(dt, soft);
                    cmask.gray_data_mut()[idx] = m;
                    let r4 = (best_h & 0xffff) as f32 / 65535.0;
                    let mut c = [0.0f32; 3];
                    let bright = 1.0 + variation * (best_r - 0.5);
                    for k in 0..3 {
                        let tile = clamp01((ca[k] + (cb[k] - ca[k]) * r4) * bright);
                        c[k] = clamp01(bg[k] + (tile - bg[k]) * m);
                    }
                    ccol.rgba_data_mut()[idx] = [c[0], c[1], c[2], 1.0];
                    idx += 1;
                }
            }
            return Ok(vec![ccol, cmask]);
        }
        "scatter_splines" => {
            let lines = p.int("lines").max(1) as i32;
            let amplitude = p.float("amplitude");
            let frequency = p.int("frequency") as f32;
            let spacing = p.float("spacing");
            let nslots = (1.0 / spacing).round().max(1.0) as i32;
            let sp = 1.0 / nslots as f32;
            let width = p.float("width");
            let jitter = p.float("jitter");
            let density = p.float("density");
            let ca = p.color("color_a");
            let cb = p.color("color_b");
            let variation = p.float("variation");
            let s0 = seed(p.int("seed"));
            let mut phases = Vec::with_capacity(lines as usize);
            for i in 0..lines {
                phases.push((hash_cell(i, 0, 4096, s0) & 0xffff) as f32 / 65535.0);
            }
            let bg = [
                (ca[0] + cb[0]) * 0.125,
                (ca[1] + cb[1]) * 0.125,
                (ca[2] + cb[2]) * 0.125,
            ];
            let mut cmask = Image::new_gray(w, h, 0.0);
            let mut ccol = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
            let mut idx = 0;
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let mut best = f32::MAX;
                    let mut best_r = 0.5f32;
                    let mut best_h = 0u32;
                    for li in 0..lines {
                        let base = (li as f32 + 0.5) / lines as f32;
                        let k0 = (u / sp).floor() as i32;
                        for dj in -1..=1 {
                            let j = k0 + dj;
                            let jj = j.rem_euclid(nslots);
                            let hh = hash_cell(li, jj, 4096, s0 ^ 0x77aa);
                            let r1 = (hh & 0xffff) as f32 / 65535.0;
                            let r2 = ((hh >> 16) & 0xffff) as f32 / 65535.0;
                            let hd = hash_cell(li, jj, 4096, s0 ^ 0x1b2c);
                            let rd = (hd & 0xffff) as f32 / 65535.0;
                            if rd > density {
                                continue;
                            }
                            let u0 = (j as f32 + 0.5 + jitter * (r1 - 0.5)) * sp;
                            let wave =
                                amplitude * (TAU * (frequency * u0 + phases[li as usize])).sin();
                            let v0 = base + wave;
                            let mut ddx = u - u0;
                            let mut ddy = v - v0;
                            ddx -= ddx.round();
                            ddy -= ddy.round();
                            let hw = hash_cell(li, jj, 4096, s0 ^ 0x55cc);
                            let r3 = (hw & 0xffff) as f32 / 65535.0;
                            let rad = width * (1.0 - 0.5 * jitter + 0.5 * jitter * r3).max(0.2);
                            let d = ddx.hypot(ddy) - rad;
                            if d < best {
                                best = d;
                                best_r = r2;
                                best_h = hw;
                            }
                        }
                    }
                    let m = if best == f32::MAX {
                        0.0
                    } else {
                        sdf_mask(best, (width * 0.35).max(1e-5))
                    };
                    cmask.gray_data_mut()[idx] = m;
                    let r4 = (best_h & 0xffff) as f32 / 65535.0;
                    let bright = 1.0 + variation * (best_r - 0.5);
                    let mut c = [0.0f32; 3];
                    for k in 0..3 {
                        let tile = clamp01((ca[k] + (cb[k] - ca[k]) * r4) * bright);
                        c[k] = clamp01(bg[k] + (tile - bg[k]) * m);
                    }
                    ccol.rgba_data_mut()[idx] = [c[0], c[1], c[2], 1.0];
                    idx += 1;
                }
            }
            return Ok(vec![ccol, cmask]);
        }
        "splatter_circular" => {
            let count = p.int("count").max(1) as usize;
            let rings = p.int("rings").max(1) as f32;
            let radius = p.float("radius");
            let shape = p.text("shape").to_string();
            let size = p.float("size");
            let jitter = p.float("jitter");
            let softness = p.float("softness");
            let ca = p.color("color_a");
            let cb = p.color("color_b");
            let variation = p.float("variation");
            let s0 = seed(p.int("seed"));
            let mut pts: Vec<(f32, f32, f32, f32, f32)> = Vec::with_capacity(count);
            let ring_count = p.int("rings").max(1) as usize;
            for i in 0..count {
                let ring = i % ring_count;
                let slot = i / ring_count;
                let slots = (count - ring).div_ceil(ring_count).max(1);
                let base_ang = TAU * slot as f32 / slots as f32;
                let j_ang = (hash01(i as i32, 1, 4096, s0) - 0.5) * jitter * (TAU / slots as f32);
                let ang = base_ang + j_ang;
                let base_rad = radius * (ring as f32 + 1.0) / rings;
                let j_rad = (hash01(i as i32, 2, 4096, s0) - 0.5) * jitter * (radius / rings) * 0.8;
                let rr = (base_rad + j_rad).clamp(0.005, 0.49);
                let x = (0.5 + rr * ang.cos()).rem_euclid(1.0);
                let y = (0.5 + rr * ang.sin()).rem_euclid(1.0);
                let sz =
                    size * (1.0 + jitter * (hash01(i as i32, 3, 4096, s0) - 0.5) * 0.8).max(0.05);
                let rot = hash01(i as i32, 4, 4096, s0) * TAU;
                let t = hash01(i as i32, 5, 4096, s0);
                pts.push((x, y, sz, rot, t));
            }
            let bg = [
                (ca[0] + cb[0]) * 0.1,
                (ca[1] + cb[1]) * 0.1,
                (ca[2] + cb[2]) * 0.1,
            ];
            let mut cmask = Image::new_gray(w, h, 0.0);
            let mut ccol = Image::new_rgba(w, h, [bg[0], bg[1], bg[2], 1.0]);
            let pixel = 1.0 / w.max(h) as f32;
            let mut idx = 0usize;
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let mut best_d = f32::MAX;
                    let mut best_t = 0.0f32;
                    for &(px, py, sz, rot, t) in &pts {
                        let mut dx = u - px;
                        let mut dy = v - py;
                        dx -= dx.round();
                        dy -= dy.round();
                        let reach = sz * 1.8 + softness * sz + pixel;
                        if dx.abs() > reach || dy.abs() > reach {
                            continue;
                        }
                        let (sa, cang) = rot.sin_cos();
                        let lx = dx * cang - dy * sa;
                        let ly = dx * sa + dy * cang;
                        let metric = match shape.as_str() {
                            "square" => lx.abs().max(ly.abs()),
                            "diamond" => lx.abs() + ly.abs(),
                            "star" => {
                                let rr = lx.hypot(ly);
                                let a = ly.atan2(lx);
                                rr / (0.55 + 0.45 * (5.0 * a).cos().abs())
                            }
                            _ => lx.hypot(ly),
                        };
                        let d = metric / sz - 1.0;
                        let sd = d * sz;
                        if sd < best_d {
                            best_d = sd;
                            best_t = t;
                        }
                    }
                    let soft = (softness * size).max(pixel * 0.75);
                    let m = if best_d == f32::MAX {
                        0.0
                    } else {
                        sdf_mask(best_d, soft)
                    };
                    cmask.gray_data_mut()[idx] = m;
                    let bright = 1.0 + variation * (best_t - 0.5);
                    let mut c = [0.0f32; 3];
                    for k in 0..3 {
                        let tile = clamp01((ca[k] + (cb[k] - ca[k]) * best_t) * bright);
                        c[k] = clamp01(bg[k] + (tile - bg[k]) * m);
                    }
                    ccol.rgba_data_mut()[idx] = [c[0], c[1], c[2], 1.0];
                    idx += 1;
                }
            }
            return Ok(vec![ccol, cmask]);
        }
        "splatter" => {
            let n = p.int("scale") as f32;
            let ni = p.int("scale") as i32;
            let jitter = p.float("jitter");
            let radius = p.float("radius");
            let softness = p.float("softness");
            let stretch = p.float("stretch");
            let ca = p.color("color_a");
            let cb = p.color("color_b");
            let variation = p.float("variation");
            let s0 = seed(p.int("seed"));
            let bg = [
                (ca[0] + cb[0]) * 0.1,
                (ca[1] + cb[1]) * 0.1,
                (ca[2] + cb[2]) * 0.1,
            ];
            let mut cmask = Image::new_gray(w, h, 0.0);
            let mut ccol = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
            let mut idx = 0;
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let gx = (u * n).floor() as i32;
                    let gy = (v * n).floor() as i32;
                    let mut field = 0.0f32;
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            let nx = gx + dx;
                            let ny = gy + dy;
                            let h = hash_cell(nx, ny, ni, s0);
                            let r1 = (h & 0xffff) as f32 / 65535.0;
                            let r2 = ((h >> 16) & 0xffff) as f32 / 65535.0;
                            let hb = hash_cell(nx, ny, ni, s0 ^ 0x6a09);
                            let r3 = (hb & 0xffff) as f32 / 65535.0;
                            let r4 = ((hb >> 16) & 0xffff) as f32 / 65535.0;
                            let blobs: [(f32, f32, f32, f32); 3] = {
                                let cx = (nx as f32 + 0.5 + jitter * (r1 - 0.5)) / n;
                                let cy = (ny as f32 + 0.5 + jitter * (r2 - 0.5)) / n;
                                let ang = r3 * TAU;
                                let el = 1.0 + stretch * r4;
                                let sat1x = (0.25 + 0.35 * r2).cos() * ang;
                                let sat2x = (0.2 + 0.3 * r1).sin() * ang;
                                [
                                    (cx, cy, radius * (0.75 + 0.35 * r3), el),
                                    (
                                        cx + sat1x * radius / n,
                                        cy + sat1x * radius / n,
                                        radius * 0.42,
                                        1.0,
                                    ),
                                    (
                                        cx - sat2x * radius / n,
                                        cy + sat2x * radius / n,
                                        radius * 0.3,
                                        1.0,
                                    ),
                                ]
                            };
                            for (bi, (bx, by, br, el)) in blobs.iter().enumerate() {
                                let mut ddx = u - bx;
                                let mut ddy = v - by;
                                ddx -= ddx.round();
                                ddy -= ddy.round();
                                let ang = r3 * TAU;
                                let (sa, ca_r) = ang.sin_cos();
                                let ax = ddx * ca_r + ddy * sa;
                                let ay = -ddx * sa + ddy * ca_r;
                                let q = (ax / el).hypot(ay) * n;
                                let rr = *br;
                                if q < rr {
                                    let f = 1.0 - q / rr;
                                    field += if bi == 0 { f } else { f * 0.7 };
                                }
                            }
                        }
                    }
                    let f = clamp01(field);
                    let soft = softness.max(1e-4);
                    let m = smoothstep(0.45 - soft * 0.5, 0.45 + soft * 0.5, f);
                    cmask.gray_data_mut()[idx] = m;
                    let hc = hash_cell(gx, gy, ni, s0 ^ 0x2f1d);
                    let r5 = (hc & 0xffff) as f32 / 65535.0;
                    let r6 = ((hc >> 16) & 0xffff) as f32 / 65535.0;
                    let bright = 1.0 + variation * (r6 - 0.5);
                    let mut c = [0.0f32; 3];
                    for k in 0..3 {
                        let tile = clamp01((ca[k] + (cb[k] - ca[k]) * r5) * bright);
                        c[k] = clamp01(bg[k] + (tile - bg[k]) * m);
                    }
                    ccol.rgba_data_mut()[idx] = [c[0], c[1], c[2], 1.0];
                    idx += 1;
                }
            }
            return Ok(vec![ccol, cmask]);
        }
        "starburst" => {
            let rx = p.int("repeat_x") as f32;
            let ry = p.int("repeat_y") as f32;
            let points = p.int("points") as f32;
            let size = p.float("size");
            let inner = p.float("inner");
            let rotation = p.float("rotation").to_radians();
            let softness = p.float("softness");
            let ca = p.color("color_a");
            let cb = p.color("color_b");
            let variation = p.float("variation");
            let s0 = seed(p.int("seed"));
            let bg = [
                (ca[0] + cb[0]) * 0.125,
                (ca[1] + cb[1]) * 0.125,
                (ca[2] + cb[2]) * 0.125,
            ];
            let mut cmask = Image::new_gray(w, h, 0.0);
            let mut ccol = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
            let mut idx = 0;
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let cx = (u * rx).floor() as i32;
                    let cy = (v * ry).floor() as i32;
                    let fx = frac(u * rx) - 0.5;
                    let fy = frac(v * ry) - 0.5;
                    let h = hash_cell(cx, cy, 4096, s0);
                    let h2 = hash_cell(cx, cy, 4096, s0 ^ 0x4f1b);
                    let r1 = (h & 0xffff) as f32 / 65535.0;
                    let _r2 = ((h >> 16) & 0xffff) as f32 / 65535.0;
                    let r3 = (h2 & 0xffff) as f32 / 65535.0;
                    let r4 = ((h2 >> 16) & 0xffff) as f32 / 65535.0;
                    let ang = rotation * (r1 * 2.0 - 1.0);
                    let (sa, ca_r) = ang.sin_cos();
                    let lx = fx * ca_r - fy * sa;
                    let ly = fx * sa + fy * ca_r;
                    let r = lx.hypot(ly);
                    let theta = ly.atan2(lx);
                    let lobe = ((points * theta) * 0.5).cos().abs().powf(1.5);
                    let rr = size * 0.5;
                    let r_edge = rr * (inner + (1.0 - inner) * lobe);
                    let d = r - r_edge;
                    let m = sdf_mask(d, (softness * rr).max(1e-5));
                    cmask.gray_data_mut()[idx] = m;
                    let bright = 1.0 + variation * (r4 - 0.5);
                    let mut c = [0.0f32; 3];
                    for k in 0..3 {
                        let tile = clamp01((ca[k] + (cb[k] - ca[k]) * r3) * bright);
                        c[k] = clamp01(bg[k] + (tile - bg[k]) * m);
                    }
                    ccol.rgba_data_mut()[idx] = [c[0], c[1], c[2], 1.0];
                    idx += 1;
                }
            }
            return Ok(vec![ccol, cmask]);
        }
        "pavement" => {
            let n = p.int("scale") as f32;
            let ni = p.int("scale") as i32;
            let jitter = p.float("jitter");
            let squareness = p.float("squareness");
            let gap = p.float("gap");
            let bevel = p.float("bevel").max(1e-4);
            let variation = p.float("variation");
            let ca = p.color("color_a");
            let cb = p.color("color_b");
            let color_var = p.float("color_variation");
            let s0 = seed(p.int("seed"));
            let mortar = [
                (ca[0] + cb[0]) * 0.125,
                (ca[1] + cb[1]) * 0.125,
                (ca[2] + cb[2]) * 0.125,
            ];
            let mut hout = Image::new_gray(w, h, 0.0);
            let mut cmask = Image::new_gray(w, h, 0.0);
            let mut ccol = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
            let mut idx = 0;
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let gx = (u * n).floor() as i32;
                    let gy = (v * n).floor() as i32;
                    let mut d1 = f32::MAX;
                    let mut d2 = f32::MAX;
                    let mut best_h = 0u32;
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            let nx = gx + dx;
                            let ny = gy + dy;
                            let h = hash_cell(nx, ny, ni, s0);
                            let r1 = (h & 0xffff) as f32 / 65535.0;
                            let r2 = ((h >> 16) & 0xffff) as f32 / 65535.0;
                            let px = (nx as f32 + 0.5 + jitter * (r1 - 0.5)) / n;
                            let py = (ny as f32 + 0.5 + jitter * (r2 - 0.5)) / n;
                            let mut ddx = u - px;
                            let mut ddy = v - py;
                            ddx -= ddx.round();
                            ddy -= ddy.round();
                            let cx = ddx * n;
                            let cy = ddy * n;
                            let d = (1.0 - squareness) * cx.hypot(cy)
                                + squareness * cx.abs().max(cy.abs());
                            if d < d1 {
                                d2 = d1;
                                d1 = d;
                                best_h = h;
                            } else if d < d2 {
                                d2 = d;
                            }
                        }
                    }
                    let edge = d2 - d1;
                    let m = smoothstep(gap, gap + bevel, edge);
                    let hh = hash_cell((gx + 1000) as i32, (gy + 1000) as i32, 4096, s0 ^ 0x2b1d);
                    let r3 = (best_h & 0xffff) as f32 / 65535.0;
                    let r4 = ((best_h >> 16) & 0xffff) as f32 / 65535.0;
                    let r5 = (hh & 0xffff) as f32 / 65535.0;
                    let hgt = m * (1.0 - variation * 0.5 * r5).clamp(0.05, 1.0);
                    hout.gray_data_mut()[idx] = clamp01(hgt);
                    cmask.gray_data_mut()[idx] = m;
                    let bright = 1.0 + variation * (r4 - 0.5);
                    let mut c = [0.0f32; 3];
                    for k in 0..3 {
                        let t = ((r3 * 0.6 + color_var * r4 * 0.4) * color_var
                            + r3 * (1.0 - color_var))
                            .clamp(0.0, 1.0);
                        let stone = clamp01((ca[k] + (cb[k] - ca[k]) * t) * bright);
                        c[k] = clamp01(mortar[k] + (stone - mortar[k]) * m);
                    }
                    ccol.rgba_data_mut()[idx] = [c[0], c[1], c[2], 1.0];
                    idx += 1;
                }
            }
            return Ok(vec![hout, ccol, cmask]);
        }
        "brick_variants" => {
            let rows = p.int("rows").max(1) as usize;
            let cols = p.int("cols").max(1) as usize;
            let offset = p.float("offset");
            let row_var = p.float("row_variation");
            let col_var = p.float("col_variation");
            let gap = p.float("gap");
            let bevel = p.float("bevel").max(1e-4);
            let variation = p.float("variation");
            let ca = p.color("color_a");
            let cb = p.color("color_b");
            let color_var = p.float("color_variation");
            let s0 = seed(p.int("seed"));
            let mut row_y = vec![0.0f32; rows + 1];
            {
                let mut acc = vec![0.0f32; rows];
                let mut total = 0.0f32;
                for r in 0..rows {
                    let h = hash_cell(r as i32, 7, 4096, s0 ^ 0x11ab);
                    let rv = (h & 0xffff) as f32 / 65535.0;
                    let wgt = (1.0 + row_var * (rv * 2.0 - 1.0)).max(0.1);
                    acc[r] = wgt;
                    total += wgt;
                }
                let mut y = 0.0f32;
                row_y[0] = 0.0;
                for r in 0..rows {
                    y += acc[r] / total;
                    row_y[r + 1] = y;
                }
                row_y[rows] = 1.0;
            }
            let mut col_x: Vec<Vec<f32>> = Vec::with_capacity(rows);
            for r in 0..rows {
                let mut acc = vec![0.0f32; cols];
                let mut total = 0.0f32;
                for c in 0..cols {
                    let h = hash_cell(r as i32, c as i32, 4096, s0 ^ 0x22bc);
                    let rv = (h & 0xffff) as f32 / 65535.0;
                    let wgt = (1.0 + col_var * (rv * 2.0 - 1.0)).max(0.1);
                    acc[c] = wgt;
                    total += wgt;
                }
                let mut xs = vec![0.0f32; cols + 1];
                let mut x = 0.0f32;
                for c in 0..cols {
                    x += acc[c] / total;
                    xs[c + 1] = x;
                }
                xs[cols] = 1.0;
                col_x.push(xs);
            }
            let mortar = [
                (ca[0] + cb[0]) * 0.125,
                (ca[1] + cb[1]) * 0.125,
                (ca[2] + cb[2]) * 0.125,
            ];
            let mut hout = Image::new_gray(w, h, 0.0);
            let mut ccol = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
            let mut idx = 0;
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                let mut r = 0usize;
                while r + 1 < rows && v >= row_y[r + 1] {
                    r += 1;
                }
                let ly = ((v - row_y[r]) / (row_y[r + 1] - row_y[r]).max(1e-6)).clamp(0.0, 1.0);
                let shift = if r % 2 == 1 {
                    offset / cols as f32
                } else {
                    0.0
                };
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let u2 = (u - shift).rem_euclid(1.0);
                    let xs = &col_x[r];
                    let mut c = 0usize;
                    while c + 1 < cols && u2 >= xs[c + 1] {
                        c += 1;
                    }
                    let lx = ((u2 - xs[c]) / (xs[c + 1] - xs[c]).max(1e-6)).clamp(0.0, 1.0);
                    let edge = lx.min(1.0 - lx).min(ly.min(1.0 - ly));
                    let m = smoothstep(gap, gap + bevel, edge);
                    let hh = hash_cell(r as i32, c as i32, 4096, s0 ^ 0x33cd);
                    let r3 = (hh & 0xffff) as f32 / 65535.0;
                    let r4 = ((hh >> 16) & 0xffff) as f32 / 65535.0;
                    let hgt = m * (1.0 - variation * 0.5 * r3).clamp(0.05, 1.0);
                    hout.gray_data_mut()[idx] = clamp01(hgt);
                    let bright = 1.0 + variation * (r4 - 0.5);
                    for k in 0..3 {
                        let stone = clamp01(
                            (ca[k] + (cb[k] - ca[k]) * (r3 * color_var + r3 * (1.0 - color_var)))
                                * bright,
                        );
                        ccol.rgba_data_mut()[idx][k] = clamp01(mortar[k] + (stone - mortar[k]) * m);
                    }
                    ccol.rgba_data_mut()[idx][3] = 1.0;
                    idx += 1;
                }
            }
            return Ok(vec![hout, ccol]);
        }
        "rounded_polygon" => {
            let sides = p.int("sides").max(3);
            let rx = p.int("repeat_x") as f32;
            let ry = p.int("repeat_y") as f32;
            let size = p.float("size");
            let roundness = p.float("roundness");
            let edge_w = p.float("edge_width");
            let soft = p.float("softness");
            let ang = p.float("rotation").to_radians();
            let (sa, ca_r) = ang.sin_cos();
            let rr = size * 0.5;
            let apothem = rr * (std::f32::consts::PI / sides as f32).cos();
            let r = roundness.min(apothem * 0.9).max(0.0);
            let mut mask_img = Image::new_gray(w, h, 0.0);
            let mut edge_img = Image::new_gray(w, h, 0.0);
            let mut idx = 0;
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let fx = frac(u * rx) - 0.5;
                    let fy = frac(v * ry) - 0.5;
                    let px = fx * ca_r - fy * sa;
                    let py = fx * sa + fy * ca_r;
                    let mut d = f32::MIN;
                    for k in 0..sides {
                        let a = k as f32 / sides as f32 * TAU;
                        d = d.max(px * a.cos() + py * a.sin() - (apothem - r));
                    }
                    d -= r;
                    let m = sdf_mask(d, soft.max(1e-5));
                    let ew = edge_w * rr;
                    let e = m * sdf_mask(-(d + ew), soft.max(1e-5));
                    mask_img.gray_data_mut()[idx] = m;
                    edge_img.gray_data_mut()[idx] = e;
                    idx += 1;
                }
            }
            return Ok(vec![mask_img, edge_img]);
        }
        "arcs" => {
            let rx = p.int("repeat_x") as f32;
            let ry = p.int("repeat_y") as f32;
            let size = p.float("size");
            let thickness = p.float("thickness");
            let start = p.float("start_angle");
            let sweep = p.float("sweep");
            let edge_w = p.float("edge_width");
            let soft = p.float("softness");
            let ang = p.float("rotation").to_radians();
            let (sa, ca_r) = ang.sin_cos();
            let rr = size * 0.5;
            let half_t = rr * thickness * 0.5;
            let mid = start + sweep * 0.5;
            let full = sweep >= 359.9;
            let mut mask_img = Image::new_gray(w, h, 0.0);
            let mut edge_img = Image::new_gray(w, h, 0.0);
            let mut idx = 0;
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let fx = frac(u * rx) - 0.5;
                    let fy = frac(v * ry) - 0.5;
                    let px = fx * ca_r - fy * sa;
                    let py = fx * sa + fy * ca_r;
                    let r = px.hypot(py).max(1e-6);
                    let dr = (r - rr).abs() - half_t;
                    let d = if full {
                        dr
                    } else {
                        let mut delta = py.atan2(px).to_degrees() - mid;
                        delta -= (delta / 360.0).round() * 360.0;
                        let da = (delta.abs() - sweep * 0.5).to_radians() * r;
                        dr.max(da)
                    };
                    let m = sdf_mask(d, soft.max(1e-5));
                    let ew = edge_w * half_t * 2.0;
                    let e = m * sdf_mask(-(d + ew), soft.max(1e-5));
                    mask_img.gray_data_mut()[idx] = m;
                    edge_img.gray_data_mut()[idx] = e;
                    idx += 1;
                }
            }
            return Ok(vec![mask_img, edge_img]);
        }
        "rings" => {
            let rx = p.int("repeat_x") as f32;
            let ry = p.int("repeat_y") as f32;
            let rings = p.int("rings").max(1);
            let size = p.float("size");
            let thickness = p.float("thickness");
            let soft = p.float("softness");
            let ang = p.float("rotation").to_radians();
            let (sa, ca_r) = ang.sin_cos();
            let rr = size * 0.5;
            let spacing = rr / rings as f32;
            let half_t = thickness * spacing * 0.5;
            let mut all_img = Image::new_gray(w, h, 0.0);
            let mut even_img = Image::new_gray(w, h, 0.0);
            let mut odd_img = Image::new_gray(w, h, 0.0);
            let mut idx = 0;
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let fx = frac(u * rx) - 0.5;
                    let fy = frac(v * ry) - 0.5;
                    let px = fx * ca_r - fy * sa;
                    let py = fx * sa + fy * ca_r;
                    let r = px.hypot(py);
                    let k = (r / spacing).floor().clamp(0.0, (rings - 1) as f32) as i32;
                    let center = (k as f32 + 0.5) * spacing;
                    let d = (r - center).abs() - half_t;
                    let m = sdf_mask(d, soft.max(1e-5));
                    all_img.gray_data_mut()[idx] = m;
                    if k % 2 == 0 {
                        even_img.gray_data_mut()[idx] = m;
                    } else {
                        odd_img.gray_data_mut()[idx] = m;
                    }
                    idx += 1;
                }
            }
            return Ok(vec![all_img, even_img, odd_img]);
        }
        "curve_remap" => {
            let img = req("in")?;
            let pts = p.curve("points");
            let lo = p.float("out_low");
            let hi = p.float("out_high");
            let inv = p.bool("invert");
            let mut out = Image::new_gray(w, h, 0.0);
            for i in 0..w * h {
                let y = sample_curve(&pts, clamp01(img.gray_data()[i]));
                let v = clamp01(lo + (hi - lo) * y);
                out.gray_data_mut()[i] = if inv { 1.0 - v } else { v };
            }
            out
        }
        "histogram_scan" => {
            let img = req("in")?;
            let pos = p.float("position");
            let contrast_v = p.float("contrast");
            let inv = p.bool("invert");
            let data = img.gray_data();
            let n = w * h;
            let bins = 512usize;
            let mut hist = vec![0u32; bins];
            for &v in data {
                let b = ((clamp01(v) * (bins - 1) as f32).round() as usize).min(bins - 1);
                hist[b] += 1;
            }
            let mut cdf = vec![0.0f32; bins];
            let mut acc = 0u32;
            for b in 0..bins {
                let rank = (acc as f32 + hist[b] as f32 * 0.5) / n as f32;
                cdf[b] = rank;
                acc += hist[b];
            }
            let soft = (contrast_v * 0.5).max(1e-4);
            let mut out = Image::new_gray(w, h, 0.0);
            for i in 0..n {
                let b = ((clamp01(data[i]) * (bins - 1) as f32).round() as usize).min(bins - 1);
                let m = smoothstep(pos - soft, pos + soft, cdf[b]);
                out.gray_data_mut()[i] = if inv { 1.0 - m } else { m };
            }
            out
        }
        "distance" => {
            let img = req("in")?;
            let threshold = p.float("threshold");
            let radius = p.float("radius").max(1e-4);
            let mode = p.text("mode").to_string();
            let data = img.gray_data();
            let mut inside = vec![false; w * h];
            for i in 0..w * h {
                inside[i] = data[i] >= threshold;
            }
            let mut dist = vec![f32::INFINITY; w * h];
            let mut vx = vec![0.0f32; w * h];
            let mut vy = vec![0.0f32; w * h];
            for y in 0..h {
                for x in 0..w {
                    let i = y * w + x;
                    let c = inside[i];
                    let l = inside[y * w + (x + w - 1) % w];
                    let r = inside[y * w + (x + 1) % w];
                    let up = inside[((y + h - 1) % h) * w + x];
                    let dn = inside[((y + 1) % h) * w + x];
                    if c != l || c != r || c != up || c != dn {
                        dist[i] = 0.0;
                    }
                }
            }
            let mut k = (w.max(h) / 2).max(1) as isize;
            while k >= 1 {
                let kk = k as f32;
                let mut next = dist.clone();
                let mut next_vx = vx.clone();
                let mut next_vy = vy.clone();
                for y in 0..h {
                    for x in 0..w {
                        let i = y * w + x;
                        let mut best = dist[i];
                        let mut best_vx = vx[i];
                        let mut best_vy = vy[i];
                        for dy in -1..=1isize {
                            for dx in -1..=1isize {
                                if dx == 0 && dy == 0 {
                                    continue;
                                }
                                let nx = (x as isize + dx * k).rem_euclid(w as isize) as usize;
                                let ny = (y as isize + dy * k).rem_euclid(h as isize) as usize;
                                let j = ny * w + nx;
                                let d0 = dist[j];
                                if d0.is_finite() {
                                    let offx = dx as f32 * kk;
                                    let offy = dy as f32 * kk;
                                    let cand = d0 + (offx * offx + offy * offy).sqrt() / 2.0;
                                    if cand < best {
                                        best = cand;
                                        best_vx = vx[j] + offx;
                                        best_vy = vy[j] + offy;
                                    }
                                }
                            }
                        }
                        next[i] = best;
                        next_vx[i] = best_vx;
                        next_vy[i] = best_vy;
                    }
                }
                dist = next;
                vx = next_vx;
                vy = next_vy;
                k /= 2;
            }
            let mut out = Image::new_gray(w, h, 0.0);
            let mut angle_img = Image::new_gray(w, h, 0.5);
            for i in 0..w * h {
                let g = 1.0 - (dist[i] / (radius * w as f32)).clamp(0.0, 1.0);
                let keep = match mode.as_str() {
                    "inside" => inside[i],
                    "outside" => !inside[i],
                    _ => true,
                };
                out.gray_data_mut()[i] = if keep { g } else { 0.0 };
                let ang = if dist[i].is_finite() && (vx[i] != 0.0 || vy[i] != 0.0) {
                    (vy[i].atan2(vx[i]) / TAU + 0.5).clamp(0.0, 1.0)
                } else {
                    0.5
                };
                angle_img.gray_data_mut()[i] = ang;
            }
            return Ok(vec![out, angle_img]);
        }
        "slope" => {
            let img = req("in")?;
            let low = p.float("low");
            let high = p.float("high");
            let inv = p.bool("invert");
            let mut out = Image::new_gray(w, h, 0.0);
            let rs = w as f32 / 512.0;
            for y in 0..h {
                for x in 0..w {
                    let (gx, gy) = sobel_gray(img, x as isize, y as isize);
                    let slope = gx.hypot(gy) * rs * 8.0;
                    let m = smoothstep(low, high, slope);
                    out.gray_data_mut()[y * w + x] = if inv { 1.0 - m } else { m };
                }
            }
            out
        }
        "cavity" => {
            let img = req("in")?;
            let blurred = blur_gray(img, p.float("radius") * scale);
            let intensity = p.float("intensity");
            let inv = p.bool("invert");
            let mut out = Image::new_gray(w, h, 0.0);
            for i in 0..w * h {
                let m = clamp01((blurred.gray_data()[i] - img.gray_data()[i]) * intensity);
                out.gray_data_mut()[i] = if inv { 1.0 - m } else { m };
            }
            out
        }
        "curvature" => {
            let img = req("in")?;
            let blurred = blur_gray(img, p.float("radius") * scale);
            let intensity = p.float("intensity");
            let mode = p.text("mode").to_string();
            let k = intensity * (w as f32 / 512.0) * 4.0;
            let mut out = Image::new_gray(w, h, 0.0);
            for y in 0..h {
                for x in 0..w {
                    let xi = x as isize;
                    let yi = y as isize;
                    let lap = 4.0 * blurred.channel(xi, yi, 0)
                        - blurred.channel(xi - 1, yi, 0)
                        - blurred.channel(xi + 1, yi, 0)
                        - blurred.channel(xi, yi - 1, 0)
                        - blurred.channel(xi, yi + 1, 0);
                    let v = match mode.as_str() {
                        "convex" => clamp01(lap * k),
                        "concave" => clamp01(-lap * k),
                        _ => clamp01(0.5 + lap * k * 0.5),
                    };
                    out.gray_data_mut()[y * w + x] = v;
                }
            }
            out
        }
        "edge_wear" => {
            let img = req("in")?;
            let noise = input("noise");
            let blurred = blur_gray(img, p.float("radius") * scale);
            let wear = p.float("wear");
            let noise_amount = p.float("noise_amount");
            let rs = w as f32 / 512.0;
            let mut out = Image::new_gray(w, h, 0.0);
            for y in 0..h {
                for x in 0..w {
                    let xi = x as isize;
                    let yi = y as isize;
                    let lap = 4.0 * blurred.channel(xi, yi, 0)
                        - blurred.channel(xi - 1, yi, 0)
                        - blurred.channel(xi + 1, yi, 0)
                        - blurred.channel(xi, yi - 1, 0)
                        - blurred.channel(xi, yi + 1, 0);
                    let convex = clamp01(lap * rs * 8.0);
                    let i = y * w + x;
                    let nv = noise.map(|n| n.gray_data()[i]).unwrap_or(0.5);
                    out.gray_data_mut()[i] =
                        clamp01(convex * (0.5 + wear) * (1.0 - noise_amount * nv));
                }
            }
            out
        }
        "position_mask" => {
            let axis = p.text("axis").to_string();
            let cx = p.float("center_x");
            let cy = p.float("center_y");
            let sc = p.float("scale");
            let off = p.float("offset");
            let inv = p.bool("invert");
            gray(&|u, v| {
                let raw = match axis.as_str() {
                    "y" => 0.5 - 0.5 * (TAU * frac(v * sc + off)).cos(),
                    "radial" => {
                        let mut dx = u - cx;
                        let mut dy = v - cy;
                        dx -= dx.round();
                        dy -= dy.round();
                        (dx.hypot(dy) * sc * 2.0).clamp(0.0, 1.0)
                    }
                    "angle" => {
                        let dx = (TAU * (u - cx)).sin();
                        let dy = (TAU * (v - cy)).sin();
                        let ang = dy.atan2(dx) + TAU * off;
                        0.5 - 0.5 * ang.cos()
                    }
                    "mirror_x" => {
                        let t = frac(u * sc + off);
                        1.0 - (2.0 * t - 1.0).abs()
                    }
                    "mirror_y" => {
                        let t = frac(v * sc + off);
                        1.0 - (2.0 * t - 1.0).abs()
                    }
                    _ => 0.5 - 0.5 * (TAU * frac(u * sc + off)).cos(),
                };
                if inv {
                    1.0 - raw
                } else {
                    raw
                }
            })
        }
        "gradient_mask" => {
            let (dx, dy) = lattice_direction(p.float("angle"), p.int("repeat") as i32);
            let off = p.float("offset");
            let profile = p.text("profile").to_string();
            let inv = p.bool("invert");
            gray(&|u, v| {
                let t = frac(dx as f32 * u + dy as f32 * v + off);
                let raw = match profile.as_str() {
                    "linear" => 1.0 - (2.0 * t - 1.0).abs(),
                    "sine" => 0.5 - 0.5 * (TAU * t).cos(),
                    _ => smoothstep(0.0, 1.0, 1.0 - (2.0 * t - 1.0).abs()),
                };
                if inv {
                    1.0 - raw
                } else {
                    raw
                }
            })
        }
        "post_levels" => {
            let img = req("in")?;
            let in_low = p.float("in_low");
            let in_high = p.float("in_high");
            let gamma = p.float("gamma").max(1e-4);
            let contrast_v = p.float("contrast");
            let out_low = p.float("out_low");
            let out_high = p.float("out_high");
            let denom = in_high - in_low;
            let mut out = Image::new_gray(w, h, 0.0);
            for i in 0..w * h {
                let x = img.gray_data()[i];
                let t = if denom.abs() < 1e-6 {
                    if x >= in_high {
                        1.0
                    } else {
                        0.0
                    }
                } else {
                    ((x - in_low) / denom).clamp(0.0, 1.0)
                };
                let t = t.powf(1.0 / gamma);
                let t = clamp01((t - 0.5) * contrast_v + 0.5);
                out.gray_data_mut()[i] = clamp01(out_low + (out_high - out_low) * t);
            }
            out
        }
        "box_blur" => {
            let img = req("in")?;
            box_blur_gray(img, p.float("radius") * scale)
        }
        "finish_sharpen" => {
            let img = req("in")?;
            let blurred = blur_gray(img, p.float("radius") * scale);
            let amount = p.float("amount");
            let threshold = p.float("threshold");
            let mut out = Image::new_gray(w, h, 0.0);
            for i in 0..w * h {
                let x = img.gray_data()[i];
                let d = x - blurred.gray_data()[i];
                let gate = if threshold <= 1e-6 {
                    1.0
                } else {
                    smoothstep(threshold, threshold * 2.0, d.abs())
                };
                out.gray_data_mut()[i] = clamp01(x + amount * d * gate);
            }
            out
        }
        "normal_from_height" => {
            let height_img = req("height")?.clone();
            let detail_blend = p.float("detail_blend");
            let combined = if let Some(detail) = input("detail") {
                let mut img = Image::new_gray(w, h, 0.0);
                for i in 0..w * h {
                    let a = height_img.gray_data()[i];
                    let b = detail.gray_data()[i];
                    img.gray_data_mut()[i] = clamp01(a + (b - a) * detail_blend);
                }
                img
            } else {
                height_img
            };
            compute_normal(&combined, p.float("strength"))
        }
        "ao_from_height" => {
            let img = req("height")?;
            let blurred = blur_gray(img, p.float("radius") * scale);
            let intensity = p.float("intensity");
            let mut out = Image::new_gray(w, h, 0.0);
            for i in 0..w * h {
                let occ = clamp01((blurred.gray_data()[i] - img.gray_data()[i]) * intensity);
                out.gray_data_mut()[i] = 1.0 - occ;
            }
            out
        }
        "color_grade" => {
            let img = req("in")?.to_rgba();
            let temperature = p.float("temperature");
            let tint = p.float("tint");
            let saturation = p.float("saturation");
            let contrast_v = p.float("contrast");
            let lift = p.float("lift");
            let gain = p.float("gain");
            let mut out = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
            for i in 0..w * h {
                let c = img.rgba_data()[i];
                let mut rgb = [
                    clamp01(c[0] * (1.0 + 0.3 * temperature)),
                    clamp01(c[1] * (1.0 + 0.25 * tint)),
                    clamp01(c[2] * (1.0 - 0.3 * temperature)),
                ];
                for v in &mut rgb {
                    *v = clamp01((*v - 0.5) * contrast_v + 0.5);
                }
                let luma = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
                for v in &mut rgb {
                    *v = clamp01((luma + (*v - luma) * saturation + lift) * gain);
                }
                out.rgba_data_mut()[i] = [rgb[0], rgb[1], rgb[2], 1.0];
            }
            out
        }
        "tonemap" => {
            let img = req("in")?.to_rgba();
            let exposure = 2.0f32.powf(p.float("exposure"));
            let mode = p.text("mode").to_string();
            let saturation = p.float("saturation");
            let curve = |x: f32| -> f32 {
                let x = x.max(0.0);
                match mode.as_str() {
                    "reinhard" => x / (1.0 + x),
                    "filmic" => ((x * (x + 0.0245786) - 0.000090537)
                        / (x * (0.983729 * x + 0.432951) + 0.238081))
                        .clamp(0.0, 1.0),
                    _ => {
                        let a = 2.51f32;
                        let b = 0.03f32;
                        let c = 2.43f32;
                        let d = 0.59f32;
                        let e = 0.14f32;
                        clamp01((x * (a * x + b)) / (x * (c * x + d) + e))
                    }
                }
            };
            let mut out = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
            for i in 0..w * h {
                let c = img.rgba_data()[i];
                let rgb = [
                    curve(c[0] * exposure),
                    curve(c[1] * exposure),
                    curve(c[2] * exposure),
                ];
                let luma = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
                let rgb = rgb.map(|v| clamp01(luma + (v - luma) * saturation));
                out.rgba_data_mut()[i] = [rgb[0], rgb[1], rgb[2], 1.0];
            }
            out
        }
        id if matches!(
            id,
            "shape_ellipse"
                | "shape_rectangle"
                | "shape_triangle"
                | "shape_trapezoid"
                | "shape_parallelogram"
                | "shape_rhombus"
                | "shape_star"
                | "shape_pie"
                | "shape_teardrop"
                | "shape_cross"
                | "shape_petal"
                | "shape_heart"
        ) =>
        {
            let (out, edge) = eval_shape_primitive(id, p, w, h);
            return Ok(vec![out, edge]);
        }
        "graph_input" => {
            if let Some((color, gray)) = ITERATE_FEEDBACK.with(|cell| cell.borrow().clone()) {
                return Ok(vec![color, gray]);
            }
            let color = Image::new_rgba(w, h, [0.5, 0.5, 0.5, 1.0]);
            let gray = Image::new_gray(w, h, 0.5);
            return Ok(vec![color, gray]);
        }
        "graph_iterate" => {
            let graph_text = p.text("graph").to_string();
            let iterations = p.int("iterations").max(1) as usize;
            let mut color = input("in")
                .map(|im| im.to_rgba())
                .unwrap_or_else(|| Image::new_rgba(w, h, [0.5, 0.5, 0.5, 1.0]));
            if graph_text.trim().is_empty() {
                let gray = color.to_gray();
                return Ok(vec![gray, color]);
            }
            let mut inner: Project = serde_json::from_str(&graph_text).map_err(|e| {
                GlazeError::evaluation(format!(
                    "graph_iterate embedded graph is not valid JSON: {e}"
                ))
                .with_param("graph")
            })?;
            if inner.base_dir.is_none() {
                inner.base_dir = image_base.map(|p| p.to_path_buf());
            }
            let depth = ITERATE_DEPTH.with(|d| {
                let n = d.get() + 1;
                d.set(n);
                n
            });
            if depth > 8 {
                ITERATE_DEPTH.with(|d| d.set(d.get() - 1));
                return Err(GlazeError::evaluation(
                    "graph_iterate is nested more than 8 levels deep",
                )
                .with_param("graph"));
            }
            let result = (|| -> Result<()> {
                inner.validate_strict()?;
                for _ in 0..iterations {
                    let gray = color.to_gray();
                    let prev =
                        ITERATE_FEEDBACK.with(|cell| cell.replace(Some((color.clone(), gray))));
                    let mut stats = EvalStats::default();
                    let guard = crate::eval_cache::suspend();
                    let evaluated = evaluate_flat(
                        &inner,
                        Some(w),
                        1,
                        false,
                        None,
                        None,
                        &mut stats,
                        Some(image_cache),
                        None,
                    );
                    drop(guard);
                    ITERATE_FEEDBACK.with(|cell| {
                        cell.replace(prev);
                    });
                    let ev = evaluated.map_err(|e| {
                        GlazeError::evaluation(format!(
                            "graph_iterate subgraph failed: {}",
                            e.one_line()
                        ))
                        .with_param("graph")
                    })?;
                    color = ev.material.base_color.to_rgba();
                }
                Ok(())
            })();
            ITERATE_DEPTH.with(|d| d.set(d.get() - 1));
            result?;
            let gray = color.to_gray();
            return Ok(vec![gray, color]);
        }
        "scatter_shape" => {
            let mask = req("shape")?;
            let kind = p.text("shape").to_string();
            let count = p.int("count").max(1) as usize;
            let size = p.float("size");
            let soft = p.float("softness");
            let jitter = p.float("jitter");
            let base_rot = p.float("rotation");
            let ca = p.color("color_a");
            let cb = p.color("color_b");
            let variation = p.float("variation");
            let s0 = seed(p.int("seed"));
            let cols = (count as f32).sqrt().ceil().max(1.0) as usize;
            let rows = count.div_ceil(cols);
            let mw = mask.width as f32;
            let mh = mask.height as f32;
            let mut shapes: Vec<(f32, f32, f32, f32, [f32; 3])> = Vec::new();
            for i in 0..count {
                let gx = (i % cols) as f32;
                let gy = (i / cols) as f32;
                let mut accepted: Option<(f32, f32)> = None;
                for attempt in 0..16 {
                    let jx = hash01(i as i32, attempt * 2 + 1, 4096, s0) - 0.5;
                    let jy = hash01(i as i32, attempt * 2 + 2, 4096, s0) - 0.5;
                    let cx = ((gx + 0.5 + jx * jitter) / cols as f32).rem_euclid(1.0);
                    let cy = ((gy + 0.5 + jy * jitter) / rows as f32).rem_euclid(1.0);
                    let xi = ((cx * mw).floor() as isize).rem_euclid(mask.width as isize) as usize;
                    let yi = ((cy * mh).floor() as isize).rem_euclid(mask.height as isize) as usize;
                    if mask.gray_data()[yi * mask.width + xi] > 0.5 {
                        accepted = Some((cx, cy));
                        break;
                    }
                }
                let Some((cx, cy)) = accepted else { continue };
                let js = hash01(i as i32, 7, 4096, s0) - 0.5;
                let jr = hash01(i as i32, 8, 4096, s0) - 0.5;
                let r = size * (1.0 + js * jitter * 0.8).max(0.05);
                let ang = (base_rot + jr * jitter * 360.0).to_radians();
                let ct = hash01(i as i32, 9, 4096, s0);
                let br = 1.0 - variation * 0.5 + variation * hash01(i as i32, 10, 4096, s0);
                let mut c = [0.0f32; 3];
                for j in 0..3 {
                    c[j] = clamp01((ca[j] + (cb[j] - ca[j]) * ct) * br);
                }
                shapes.push((cx, cy, r, ang, c));
            }
            let tri = build_shape_edges(vec![(-1.0, 1.0), (1.0, 1.0), (0.0, -1.0)]);
            let mut out = Image::new_gray(w, h, 0.0);
            let mut color_img = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
            let mut idx = 0usize;
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let mut best = 1.0e9f32;
                    let mut best_color = [0.0f32; 3];
                    for &(cx, cy, r, ang, c) in &shapes {
                        let mut dx = u - cx;
                        let mut dy = v - cy;
                        dx -= dx.round();
                        dy -= dy.round();
                        if dx.abs() > r * 1.6 + soft || dy.abs() > r * 1.6 + soft {
                            continue;
                        }
                        let (sa, ca) = ang.sin_cos();
                        let lx = (dx * ca - dy * sa) / r;
                        let ly = (dx * sa + dy * ca) / r;
                        let d = scatter_kind_ratio(&kind, lx, ly, &tri);
                        if d < best {
                            best = d;
                            best_color = c;
                        }
                    }
                    let m = if soft <= 1e-5 {
                        if best <= 1.0 {
                            1.0
                        } else {
                            0.0
                        }
                    } else {
                        let e = soft / size.max(1e-4);
                        smoothstep(1.0 + e, 1.0 - e, best)
                    };
                    out.gray_data_mut()[idx] = m;
                    color_img.rgba_data_mut()[idx] = [
                        clamp01(best_color[0] * m),
                        clamp01(best_color[1] * m),
                        clamp01(best_color[2] * m),
                        1.0,
                    ];
                    idx += 1;
                }
            }
            return Ok(vec![out, color_img]);
        }
        "pixel_script" => {
            let a = req("in_a")?;
            let b = input("in_b");
            let program = crate::script::parse_script(p.text("script")).map_err(|msg| {
                GlazeError::validation(format!("pixel script: {msg}")).with_param("script")
            })?;
            let mut out = Image::new_gray(w, h, 0.0);
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let i = y * w + x;
                    let in_a = a.gray_data()[i];
                    let in_b = b.map(|im| im.gray_data()[i]).unwrap_or(0.5);
                    let sample_a = |dx: f32, dy: f32| -> f32 {
                        let xi = (x as isize + dx.round() as isize).rem_euclid(w as isize) as usize;
                        let yi = (y as isize + dy.round() as isize).rem_euclid(h as isize) as usize;
                        a.gray_data()[yi * w + xi]
                    };
                    let sample_b = |dx: f32, dy: f32| -> f32 {
                        match b {
                            Some(im) => {
                                let xi = (x as isize + dx.round() as isize).rem_euclid(w as isize)
                                    as usize;
                                let yi = (y as isize + dy.round() as isize).rem_euclid(h as isize)
                                    as usize;
                                im.gray_data()[yi * w + xi]
                            }
                            None => 0.5,
                        }
                    };
                    let ctx = crate::script::PixelContext {
                        in_a,
                        in_b,
                        u,
                        v,
                        x: x as f32,
                        y: y as f32,
                        size: w as f32,
                        sample_a: &sample_a,
                        sample_b: &sample_b,
                    };
                    let value = crate::script::eval_script(&program, &ctx).map_err(|msg| {
                        GlazeError::evaluation(format!("pixel script: {msg}"))
                            .with_node(node_id)
                            .with_param("script")
                    })?;
                    out.gray_data_mut()[i] = clamp01(value);
                }
            }
            return Ok(vec![out]);
        }
        "mesh_ao" => {
            let mode = p.text("mode").to_string();
            if mode == "mesh" {
                let path = p.text("mesh_path").trim();
                if path.is_empty() {
                    return Err(GlazeError::evaluation(
                        "mesh_ao in mesh mode needs a Wavefront OBJ path in parameter 'mesh_path'",
                    )
                    .with_node(node_id)
                    .with_param("mesh_path"));
                }
                let mesh = crate::mesh_bake::load_obj(std::path::Path::new(path)).map_err(|e| {
                    GlazeError::evaluation(format!(
                        "mesh_ao cannot load OBJ '{path}': {}",
                        e.message
                    ))
                    .with_node(node_id)
                    .with_param("mesh_path")
                })?;
                let samples = p.int("samples").clamp(4, 256) as u32;
                let distance = p.float("distance");
                let bias = p.float("bias");
                let size = w.clamp(32, 2048);
                let ao = crate::mesh_bake::bake_mesh_ao(&mesh, samples, distance, bias, size)
                    .map_err(|e| {
                        GlazeError::evaluation(format!("mesh_ao bake failed: {}", e.message))
                            .with_node(node_id)
                            .with_param("mesh_path")
                    })?;
                if size == w && size == h {
                    return Ok(vec![ao]);
                }
                let mut out = Image::new_gray(w, h, 1.0);
                for y in 0..h {
                    for x in 0..w {
                        let sx = (x * size / w.max(1)).min(size - 1);
                        let sy = (y * size / h.max(1)).min(size - 1);
                        out.gray_data_mut()[y * w + x] = ao.gray_data()[sy * size + sx];
                    }
                }
                return Ok(vec![out]);
            }
            let Some(height) = input("height") else {
                // No height input: a flat surface is fully open.
                return Ok(vec![gray(&|_, _| 1.0)]);
            };
            let ao = eval_mesh_ao(height, p, scale);
            return Ok(vec![ao]);
        }
        "volume_noise" => {
            let sc = p.int("scale") as i32;
            let oc = p.int("octaves") as i32;
            let dep = p.float("depth");
            let c = p.float("contrast");
            let s = seed(p.int("seed"));
            gray(&|u, v| contrast(fbm3(u, v, dep, sc, oc, s), c))
        }
        "volume_sphere" => {
            let (out, depth_img) = eval_volume_sphere(p, w, h);
            return Ok(vec![out, depth_img]);
        }
        "volume_fog" => {
            let dens = input("density");
            let (out, color_img) = eval_volume_fog(p, dens, w, h);
            return Ok(vec![out, color_img]);
        }
        "shape_path" => {
            let pts = parse_spline_points(p.text("path"))?;
            let poly = spline_polyline(&pts, p.int("samples").max(8) as usize);
            let kind = p.text("shape").to_string();
            let count = p.int("count").max(1) as i32;
            let size = p.float("size");
            let soft = p.float("softness");
            let jitter = p.float("jitter");
            let base_rot = p.float("rotation");
            let start = p.float("start");
            let s0 = seed(p.int("seed"));
            let mut shapes: Vec<(f32, f32, f32, f32)> = Vec::with_capacity(count as usize);
            for i in 0..count {
                let t = start + i as f32 / count as f32;
                let (mut cx, mut cy) = point_along_polyline(&poly, t);
                let jx = hash01(i, 1, 4096, s0) - 0.5;
                let jy = hash01(i, 2, 4096, s0) - 0.5;
                let js = hash01(i, 3, 4096, s0) - 0.5;
                let jr = hash01(i, 4, 4096, s0) - 0.5;
                cx = (cx + jx * jitter * 0.15).rem_euclid(1.0);
                cy = (cy + jy * jitter * 0.15).rem_euclid(1.0);
                let r = size * (1.0 + js * jitter * 0.8).max(0.05);
                let ang = (base_rot + jr * jitter * 360.0).to_radians();
                shapes.push((cx, cy, r, ang));
            }
            let mut img = Image::new_gray(w, h, 0.0);
            let data = img.gray_data_mut();
            let mut idx = 0usize;
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let mut best = 1.0e9f32;
                    for &(cx, cy, r, ang) in &shapes {
                        let mut dx = u - cx;
                        let mut dy = v - cy;
                        dx -= dx.round();
                        dy -= dy.round();
                        if dx.abs() > r * 1.6 + soft || dy.abs() > r * 1.6 + soft {
                            continue;
                        }
                        let (sa, ca) = ang.sin_cos();
                        let lx = dx * ca - dy * sa;
                        let ly = dx * sa + dy * ca;
                        let d = match kind.as_str() {
                            "square" => lx.abs().max(ly.abs()) / r,
                            "diamond" => (lx.abs() + ly.abs()) / r,
                            "star" => {
                                let rr = lx.hypot(ly);
                                let a = ly.atan2(lx);
                                let lobe = 0.58 + 0.42 * (5.0 * a).cos().abs();
                                rr / (r * lobe)
                            }
                            _ => lx.hypot(ly) / r,
                        };
                        if d < best {
                            best = d;
                        }
                    }
                    let m = if soft <= 1e-5 {
                        if best <= 1.0 {
                            1.0
                        } else {
                            0.0
                        }
                    } else {
                        let e = soft / size.max(1e-4);
                        smoothstep(1.0 + e, 1.0 - e, best)
                    };
                    data[idx] = m;
                    idx += 1;
                }
            }
            return Ok(vec![img]);
        }
        "spline_warp" => {
            let img = req("image")?;
            let pts = parse_spline_points(p.text("path"))?;
            let poly = spline_polyline(&pts, p.int("samples").max(8) as usize);
            let strength = p.float("strength");
            let radius = p.float("radius").max(1e-4);
            let mut out = Image::new_gray(w, h, 0.0);
            let data = out.gray_data_mut();
            let mut idx = 0usize;
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let (ox, oy, d, _) = nearest_on_polyline(&poly, u, v);
                    let fade = if d >= radius {
                        0.0
                    } else {
                        let t = 1.0 - d / radius;
                        t * t * (3.0 - 2.0 * t)
                    };
                    let su = u + ox * strength * fade;
                    let sv = v + oy * strength * fade;
                    data[idx] = clamp01(img.sample_channel(su, sv, 0));
                    idx += 1;
                }
            }
            return Ok(vec![out]);
        }
        "bezier_curve" => {
            let p0 = parse_control_point("p0", p.text("p0"))?;
            let p1 = parse_control_point("p1", p.text("p1"))?;
            let p2 = parse_control_point("p2", p.text("p2"))?;
            let p3 = parse_control_point("p3", p.text("p3"))?;
            let samples = p.int("samples").max(8) as usize;
            let thickness = p.float("thickness");
            let soft = p.float("softness");
            let mut poly: Vec<(f32, f32)> = Vec::with_capacity(samples + 1);
            for i in 0..=samples {
                let t = i as f32 / samples as f32;
                let mt = 1.0 - t;
                let w0 = mt * mt * mt;
                let w1 = 3.0 * mt * mt * t;
                let w2 = 3.0 * mt * t * t;
                let w3 = t * t * t;
                let x = w0 * p0.0 + w1 * p1.0 + w2 * p2.0 + w3 * p3.0;
                let y = w0 * p0.1 + w1 * p1.1 + w2 * p2.1 + w3 * p3.1;
                poly.push((x.rem_euclid(1.0), y.rem_euclid(1.0)));
            }
            gray(&|u, v| {
                let d = nearest_on_polyline(&poly, u, v).2;
                if d <= thickness {
                    1.0
                } else if d >= thickness + soft {
                    0.0
                } else {
                    smoothstep(thickness + soft, thickness, d)
                }
            })
        }
        "curve_spline" => {
            let pts = parse_curve_points(p.text("points"))?;
            let poly = spline_polyline(&pts, p.int("samples").max(8) as usize);
            let thickness = p.float("thickness");
            let soft = p.float("softness");
            gray(&|u, v| {
                let d = nearest_on_polyline(&poly, u, v).2;
                if d <= thickness {
                    1.0
                } else if d >= thickness + soft {
                    0.0
                } else {
                    smoothstep(thickness + soft, thickness, d)
                }
            })
        }
        "path_gradient" => {
            let pts = parse_curve_points(p.text("points"))?;
            let poly = spline_polyline(&pts, p.int("samples").max(8) as usize);
            let mode = p.text("mode").to_string();
            let phase = p.float("phase");
            let repeat = p.int("repeat").max(1) as f32;
            gray(&|u, v| {
                let t = match mode.as_str() {
                    "distance" => nearest_on_polyline(&poly, u, v).2 * repeat * 2.0 + phase,
                    "x" => (u - 0.5).abs() * repeat * 2.0 + phase,
                    "y" => (v - 0.5).abs() * repeat * 2.0 + phase,
                    _ => nearest_on_polyline(&poly, u, v).3 * repeat + phase,
                };
                let folded = 1.0 - (2.0 * frac(t) - 1.0).abs();
                clamp01(folded)
            })
        }
        "path_scatter" => {
            let pts = parse_curve_points(p.text("points"))?;
            let poly = spline_polyline(&pts, p.int("samples").max(8) as usize);
            let kind = p.text("shape").to_string();
            let count = p.int("count").max(1) as i32;
            let size = p.float("size");
            let soft = p.float("softness");
            let jitter = p.float("jitter");
            let base_rot = p.float("rotation");
            let start = p.float("start");
            let s0 = seed(p.int("seed"));
            let mut shapes: Vec<(f32, f32, f32, f32)> = Vec::with_capacity(count as usize);
            for i in 0..count {
                let t = start + i as f32 / count as f32;
                let (mut cx, mut cy) = point_along_polyline(&poly, t);
                let jx = hash01(i, 1, 4096, s0) - 0.5;
                let jy = hash01(i, 2, 4096, s0) - 0.5;
                let js = hash01(i, 3, 4096, s0) - 0.5;
                let jr = hash01(i, 4, 4096, s0) - 0.5;
                cx = (cx + jx * jitter * 0.15).rem_euclid(1.0);
                cy = (cy + jy * jitter * 0.15).rem_euclid(1.0);
                let r = size * (1.0 + js * jitter * 0.8).max(0.05);
                let ang = (base_rot + jr * jitter * 360.0).to_radians();
                shapes.push((cx, cy, r, ang));
            }
            let mut img = Image::new_gray(w, h, 0.0);
            let data = img.gray_data_mut();
            let mut idx = 0usize;
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let mut best = 1.0e9f32;
                    for &(cx, cy, r, ang) in &shapes {
                        let mut dx = u - cx;
                        let mut dy = v - cy;
                        dx -= dx.round();
                        dy -= dy.round();
                        if dx.abs() > r * 1.6 + soft || dy.abs() > r * 1.6 + soft {
                            continue;
                        }
                        let (sa, ca) = ang.sin_cos();
                        let lx = dx * ca - dy * sa;
                        let ly = dx * sa + dy * ca;
                        let d = match kind.as_str() {
                            "square" => lx.abs().max(ly.abs()) / r,
                            "diamond" => (lx.abs() + ly.abs()) / r,
                            "star" => {
                                let rr = lx.hypot(ly);
                                let a = ly.atan2(lx);
                                let lobe = 0.58 + 0.42 * (5.0 * a).cos().abs();
                                rr / (r * lobe)
                            }
                            _ => lx.hypot(ly) / r,
                        };
                        if d < best {
                            best = d;
                        }
                    }
                    data[idx] = if soft <= 1e-5 {
                        if best <= 1.0 {
                            1.0
                        } else {
                            0.0
                        }
                    } else {
                        let e = soft / size.max(1e-4);
                        smoothstep(1.0 + e, 1.0 - e, best)
                    };
                    idx += 1;
                }
            }
            return Ok(vec![img]);
        }
        "spline" => {
            let pts = parse_spline_points(p.text("points"))?;
            let width = p.float("width");
            let soft = p.float("softness");
            let samples = p.int("samples").max(2) as usize;
            let segs = pts.len() - 1;
            let steps = (samples / segs).max(2);
            let mut poly: Vec<(f32, f32)> = Vec::with_capacity(segs * steps + 1);
            for i in 0..segs {
                let p0 = if i == 0 { pts[0] } else { pts[i - 1] };
                let p1 = pts[i];
                let p2 = pts[i + 1];
                let p3 = if i + 2 < pts.len() {
                    pts[i + 2]
                } else {
                    pts[segs]
                };
                for s_i in 0..steps {
                    let t = s_i as f32 / steps as f32;
                    let t2 = t * t;
                    let t3 = t2 * t;
                    let x = 0.5
                        * ((2.0 * p1.0)
                            + (-p0.0 + p2.0) * t
                            + (2.0 * p0.0 - 5.0 * p1.0 + 4.0 * p2.0 - p3.0) * t2
                            + (-p0.0 + 3.0 * p1.0 - 3.0 * p2.0 + p3.0) * t3);
                    let y = 0.5
                        * ((2.0 * p1.1)
                            + (-p0.1 + p2.1) * t
                            + (2.0 * p0.1 - 5.0 * p1.1 + 4.0 * p2.1 - p3.1) * t2
                            + (-p0.1 + 3.0 * p1.1 - 3.0 * p2.1 + p3.1) * t3);
                    poly.push((x.rem_euclid(1.0), y.rem_euclid(1.0)));
                }
            }
            poly.push(pts[segs]);
            let mut img = Image::new_gray(w, h, 0.0);
            let data = img.gray_data_mut();
            let mut idx = 0usize;
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let mut best = f32::MAX;
                    for seg in poly.windows(2) {
                        let ax = seg[0].0;
                        let ay = seg[0].1;
                        let mut bx = seg[1].0 - ax;
                        let mut by = seg[1].1 - ay;
                        bx -= bx.round();
                        by -= by.round();
                        let mut px = u - ax;
                        let mut py = v - ay;
                        px -= px.round();
                        py -= py.round();
                        let len2 = bx * bx + by * by;
                        let t = if len2 > 1e-12 {
                            ((px * bx + py * by) / len2).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let dx = px - bx * t;
                        let dy = py - by * t;
                        let d = dx.hypot(dy);
                        if d < best {
                            best = d;
                        }
                    }
                    let m = if best <= width {
                        1.0
                    } else if best >= width + soft {
                        0.0
                    } else {
                        smoothstep(width + soft, width, best)
                    };
                    data[idx] = m;
                    idx += 1;
                }
            }
            return Ok(vec![img]);
        }
        "polygon" => {
            let cols = p.int("cols") as f32;
            let rows = p.int("rows") as f32;
            let sides = p.int("sides") as i32;
            let radius = p.float("radius");
            let base_rot = p.float("rotation").to_radians();
            let soft = p.float("softness");
            let variation = p.float("variation");
            let s0 = seed(p.int("seed"));
            let apothem = radius * (std::f32::consts::PI / sides as f32).cos();
            let sector = TAU / sides as f32;
            gray(&|u, v| {
                let cx = (u * cols).floor() as i32;
                let cy = (v * rows).floor() as i32;
                let fx = frac(u * cols) - 0.5;
                let fy = frac(v * rows) - 0.5;
                let r1 = (hash_cell(cx, cy, 4096, s0) & 0xffff) as f32 / 65535.0;
                let r2 = ((hash_cell(cx, cy, 4096, s0 ^ 0x51ed) >> 16) & 0xffff) as f32 / 65535.0;
                let rot = base_rot + variation * (r1 - 0.5) * TAU;
                let sc = 1.0 - variation * 0.5 * r2;
                let (sr, cr) = rot.sin_cos();
                let rx = fx * cr - fy * sr;
                let ry = fx * sr + fy * cr;
                let ang = ry.atan2(rx);
                let local = (ang + sector * 0.5).rem_euclid(sector) - sector * 0.5;
                let d = (rx.hypot(ry) * local.cos() - apothem * sc) / cols.max(rows);
                let sft = soft.max(1e-5);
                smoothstep(sft, -sft, d)
            })
        }
        "normal_to_height" => {
            let normal = req("normal")?.to_rgba();
            let strength = p.float("strength");
            let iterations = p.int("iterations").max(1) as usize;
            let n = w * h;
            let mut gx = vec![0.0f32; n];
            let mut gy = vec![0.0f32; n];
            for i in 0..n {
                let c = normal.rgba_data()[i];
                let nx = c[0] * 2.0 - 1.0;
                let ny = c[1] * 2.0 - 1.0;
                let nz = (c[2] * 2.0 - 1.0).max(0.05);
                gx[i] = -nx / nz;
                gy[i] = ny / nz;
            }
            let mut div = vec![0.0f32; n];
            for y in 0..h {
                for x in 0..w {
                    let xm = (x + w - 1) % w;
                    let xp = (x + 1) % w;
                    let ym = (y + h - 1) % h;
                    let yp = (y + 1) % h;
                    let ddx = (gx[y * w + xp] - gx[y * w + xm]) * 0.5;
                    let ddy = (gy[yp * w + x] - gy[ym * w + x]) * 0.5;
                    div[y * w + x] = ddx + ddy;
                }
            }
            let mut cur = vec![0.0f32; n];
            let mut next = vec![0.0f32; n];
            for _ in 0..iterations {
                for y in 0..h {
                    let ym = (y + h - 1) % h;
                    let yp = (y + 1) % h;
                    for x in 0..w {
                        let xm = (x + w - 1) % w;
                        let xp = (x + 1) % w;
                        let sum =
                            cur[y * w + xm] + cur[y * w + xp] + cur[ym * w + x] + cur[yp * w + x];
                        next[y * w + x] = (sum - div[y * w + x]) * 0.25;
                    }
                }
                std::mem::swap(&mut cur, &mut next);
            }
            let mut min = f32::MAX;
            let mut max = f32::MIN;
            for v in &cur {
                min = min.min(*v);
                max = max.max(*v);
            }
            let span = (max - min).max(1e-6);
            let mut img = Image::new_gray(w, h, 0.5);
            for i in 0..n {
                let norm = (cur[i] - min) / span;
                img.gray_data_mut()[i] = clamp01(0.5 + (norm - 0.5) * strength);
            }
            img
        }
        "thickness" => {
            let img = req("height")?;
            let radius = (p.int("radius") as f32 * scale).round().max(1.0) as isize;
            let depth = p.float("depth");
            let mut offsets: Vec<(isize, isize)> = Vec::new();
            let stride = ((radius as f32 / 10.0).ceil().max(1.0)) as isize;
            for dy in (-radius..=radius).step_by(stride as usize) {
                for dx in (-radius..=radius).step_by(stride as usize) {
                    if dx * dx + dy * dy <= radius * radius {
                        offsets.push((dx, dy));
                    }
                }
            }
            let mut out = Image::new_gray(w, h, 0.0);
            for y in 0..h {
                for x in 0..w {
                    let mut lo = 1.0f32;
                    for (dx, dy) in &offsets {
                        let nx = (x as isize + dx).rem_euclid(w as isize) as usize;
                        let ny = (y as isize + dy).rem_euclid(h as isize) as usize;
                        let inv = 1.0 - img.gray_data()[ny * w + nx];
                        if inv < lo {
                            lo = inv;
                        }
                    }
                    out.gray_data_mut()[y * w + x] = clamp01(lo * depth);
                }
            }
            out
        }
        "bent_normals" => {
            let height_img = req("height")?.clone();
            let strength = p.float("strength");
            let blur = p.int("blur") as f32 * scale;
            let normal = compute_normal(&height_img, strength);
            let mut chans: [Image; 3] = [
                Image::new_gray(w, h, 0.5),
                Image::new_gray(w, h, 0.5),
                Image::new_gray(w, h, 1.0),
            ];
            for i in 0..w * h {
                let c = normal.rgba_data()[i];
                for k in 0..3 {
                    chans[k].gray_data_mut()[i] = c[k];
                }
            }
            let blurred: Vec<Image> = chans.iter().map(|c| blur_gray(c, blur)).collect();
            let hblur = blur_gray(&height_img, blur);
            let mut out = Image::new_rgba(w, h, [0.5, 0.5, 1.0, 1.0]);
            for i in 0..w * h {
                let nx = blurred[0].gray_data()[i] * 2.0 - 1.0;
                let ny = blurred[1].gray_data()[i] * 2.0 - 1.0;
                let nz = (blurred[2].gray_data()[i] * 2.0 - 1.0).max(0.05);
                let inv = 1.0 / (nx * nx + ny * ny + nz * nz).sqrt();
                let (mut bx, mut by, mut bz) = (nx * inv, ny * inv, nz * inv);
                let cavity = clamp01((hblur.gray_data()[i] - height_img.gray_data()[i]) * 4.0);
                let bend = 0.75 * cavity;
                bx *= 1.0 - bend;
                by *= 1.0 - bend;
                bz = bz * (1.0 - bend) + bend;
                let inv2 = 1.0 / (bx * bx + by * by + bz * bz).sqrt();
                out.rgba_data_mut()[i] = [
                    clamp01(bx * inv2 * 0.5 + 0.5),
                    clamp01(by * inv2 * 0.5 + 0.5),
                    clamp01(bz * inv2 * 0.5 + 0.5),
                    1.0,
                ];
            }
            out
        }
        "fx_map" => {
            let src = req("in")?.to_rgba();
            let iterations = p.int("iterations").max(2) as usize;
            let scale_f = p.float("scale");
            let rot = p.float("rotation").to_radians();
            let ox = p.float("offset_x");
            let oy = p.float("offset_y");
            let mode = p.text("mode").to_string();
            let mut out = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
            let mut mask = Image::new_gray(w, h, 0.0);
            for y in 0..h {
                let v = (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / w as f32;
                    let mut acc = [0.0f32; 3];
                    let mut covered = 0usize;
                    let mut last = [0.0f32; 3];
                    for k in 0..iterations {
                        let sk = scale_f.powi(k as i32);
                        let ang = -rot * k as f32;
                        let (sa, ca) = ang.sin_cos();
                        let dx = u - 0.5 - ox * k as f32;
                        let dy = v - 0.5 - oy * k as f32;
                        let qx = (dx * ca - dy * sa) / sk;
                        let qy = (dx * sa + dy * ca) / sk;
                        if qx.abs() <= 0.5 && qy.abs() <= 0.5 {
                            let c = src.sample(qx + 0.5, qy + 0.5);
                            let rgb = [c[0], c[1], c[2]];
                            last = rgb;
                            match mode.as_str() {
                                "max" => {
                                    for j in 0..3 {
                                        acc[j] = acc[j].max(rgb[j]);
                                    }
                                }
                                "sum" => {
                                    for j in 0..3 {
                                        acc[j] += rgb[j];
                                    }
                                }
                                _ => {
                                    for j in 0..3 {
                                        acc[j] += rgb[j];
                                    }
                                }
                            }
                            covered += 1;
                        }
                    }
                    let rgb = if covered == 0 {
                        [0.0, 0.0, 0.0]
                    } else {
                        match mode.as_str() {
                            "max" => acc,
                            "sum" => [clamp01(acc[0]), clamp01(acc[1]), clamp01(acc[2])],
                            "last" => last,
                            _ => [
                                acc[0] / covered as f32,
                                acc[1] / covered as f32,
                                acc[2] / covered as f32,
                            ],
                        }
                    };
                    let i = y * w + x;
                    out.rgba_data_mut()[i] =
                        [clamp01(rgb[0]), clamp01(rgb[1]), clamp01(rgb[2]), 1.0];
                    mask.gray_data_mut()[i] = covered as f32 / iterations as f32;
                }
            }
            return Ok(vec![out, mask]);
        }
        "map_splitter" => {
            let base_color = req("base_color")?.to_rgba();
            let height_img = req("height")?.clone();
            let roughness = match input("roughness") {
                Some(im) => im.clone(),
                None => Image::new_gray(w, h, 0.5),
            };
            let metallic = match input("metallic") {
                Some(im) => im.clone(),
                None => Image::new_gray(w, h, 0.0),
            };
            let ao = match input("ao") {
                Some(im) => im.clone(),
                None => Image::new_gray(w, h, 1.0),
            };
            let normal = compute_normal(&height_img, p.float("normal_strength"));
            let orm = pack_orm(&ao, &roughness, &metallic, w, h);
            return Ok(vec![
                base_color, height_img, normal, roughness, metallic, ao, orm,
            ]);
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
        "baked_material" => {
            let text = p.text("stack").to_string();
            if text.trim().is_empty() {
                let base = Image::new_rgba(w, h, [0.5, 0.5, 0.5, 1.0]);
                let height_img = Image::new_gray(w, h, 0.5);
                let normal = compute_normal(&height_img, 4.0);
                let roughness = Image::new_gray(w, h, 0.5);
                let metallic = Image::new_gray(w, h, 0.0);
                let ao = Image::new_gray(w, h, 1.0);
                let orm = pack_orm(&ao, &roughness, &metallic, w, h);
                return Ok(vec![base, height_img, normal, roughness, metallic, ao, orm]);
            }
            let mut inner: Project = serde_json::from_str(&text).map_err(|e| {
                GlazeError::evaluation(format!("baked material stack is not valid JSON: {e}"))
            })?;
            // A baked stack has no file of its own; resolve its image nodes against
            // the project folder of the outer project, like a layer would.
            if inner.base_dir.is_none() {
                inner.base_dir = image_base.map(|p| p.to_path_buf());
            }
            BAKED_DEPTH.with(|depth| {
                let next = depth.get() + 1;
                depth.set(next);
                next
            });
            if BAKED_DEPTH.with(|depth| depth.get()) > 8 {
                BAKED_DEPTH.with(|depth| depth.set(depth.get() - 1));
                return Err(GlazeError::evaluation(
                    "baked material stacks are nested more than 8 levels deep",
                ));
            }
            let result = (|| -> Result<Vec<Image>> {
                inner.validate_strict()?;
                let mut inner_stats = EvalStats::default();
                let ev = evaluate_flat(
                    &inner,
                    Some(w),
                    1,
                    false,
                    None,
                    None,
                    &mut inner_stats,
                    Some(image_cache),
                    None,
                )?;
                Ok(vec![
                    ev.material.base_color,
                    ev.material.height,
                    ev.material.normal,
                    ev.material.roughness,
                    ev.material.metallic,
                    ev.material.ao,
                    ev.material.orm,
                ])
            })();
            BAKED_DEPTH.with(|depth| depth.set(depth.get() - 1));
            return result;
        }
        "pbr_base_color" | "pbr_height" | "pbr_roughness" | "pbr_metallic" | "pbr_ao"
        | "channel" => {
            // Terminal markers and Channel nodes: inputs are evaluated and read by resolve_material.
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

/// Edge mask from a signed distance: 1 when `d <= 0` (inside), 0 outside, with an
/// anti-aliased `soft` band centred on the boundary.
fn sdf_mask(d: f32, soft: f32) -> f32 {
    if soft <= 1e-5 {
        if d <= 0.0 {
            1.0
        } else {
            0.0
        }
    } else {
        smoothstep(soft, -soft, d)
    }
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

/// Normalised Gaussian blur kernel used by `blur`, `ambient_occlusion` and the GPU path.
pub fn gaussian_kernel(radius_px: f32) -> Vec<f32> {
    let sigma = (radius_px * 0.5).max(0.35);
    let k = (sigma * 3.0).ceil().clamp(1.0, 256.0) as i32;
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

/// Separable box blur with wrapping coordinates. The integer radius is
/// `round(radius_px)`, so a radius of 0 returns the input unchanged.
pub fn box_blur_gray(img: &Image, radius_px: f32) -> Image {
    let k = radius_px.max(0.0).round() as isize;
    if k == 0 {
        return img.clone();
    }
    let w = img.width;
    let h = img.height;
    let win = (2 * k + 1) as f32;
    let src = img.gray_data();
    let mut tmp = vec![0.0f32; w * h];
    for y in 0..h {
        let mut sum = 0.0f32;
        for dx in -k..=k {
            sum += src[y * w + (dx.rem_euclid(w as isize)) as usize];
        }
        for x in 0..w {
            tmp[y * w + x] = sum / win;
            let out_i = (x as isize - k).rem_euclid(w as isize) as usize;
            let in_i = (x as isize + k + 1).rem_euclid(w as isize) as usize;
            sum += src[y * w + in_i] - src[y * w + out_i];
        }
    }
    let mut out = Image::new_gray(w, h, 0.0);
    let dst = out.gray_data_mut();
    for x in 0..w {
        let mut sum = 0.0f32;
        for dy in -k..=k {
            sum += tmp[(dy.rem_euclid(h as isize)) as usize * w + x];
        }
        for y in 0..h {
            dst[y * w + x] = (sum / win).clamp(0.0, 1.0);
            let out_i = (y as isize - k).rem_euclid(h as isize) as usize;
            let in_i = (y as isize + k + 1).rem_euclid(h as isize) as usize;
            sum += tmp[in_i * w + x] - tmp[out_i * w + x];
        }
    }
    out
}

#[derive(Debug, Clone)]
enum Expr {
    Num(f32),
    Var(char),
    Unary(char, Box<Expr>),
    Binary(char, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

struct ExprParser {
    chars: Vec<char>,
    pos: usize,
}

impl ExprParser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }
    fn bump(&mut self) -> Option<char> {
        let c = self.peek();
        if c.is_some() {
            self.pos += 1;
        }
        c
    }
    fn skip_space(&mut self) {
        while matches!(self.peek(), Some(c) if c.is_whitespace()) {
            self.pos += 1;
        }
    }
    fn expr(&mut self) -> std::result::Result<Expr, String> {
        let mut left = self.term()?;
        loop {
            self.skip_space();
            match self.peek() {
                Some(c @ ('+' | '-')) => {
                    self.bump();
                    let right = self.term()?;
                    left = Expr::Binary(c, Box::new(left), Box::new(right));
                }
                _ => return Ok(left),
            }
        }
    }
    fn term(&mut self) -> std::result::Result<Expr, String> {
        let mut left = self.power()?;
        loop {
            self.skip_space();
            match self.peek() {
                Some(c @ ('*' | '/' | '%')) => {
                    self.bump();
                    let right = self.power()?;
                    left = Expr::Binary(c, Box::new(left), Box::new(right));
                }
                _ => return Ok(left),
            }
        }
    }
    fn power(&mut self) -> std::result::Result<Expr, String> {
        let left = self.unary()?;
        self.skip_space();
        if self.peek() == Some('^') {
            self.bump();
            let right = self.power()?;
            return Ok(Expr::Binary('^', Box::new(left), Box::new(right)));
        }
        Ok(left)
    }
    fn unary(&mut self) -> std::result::Result<Expr, String> {
        self.skip_space();
        match self.peek() {
            Some(c @ ('-' | '+')) => {
                self.bump();
                let inner = self.unary()?;
                Ok(if c == '-' {
                    Expr::Unary('-', Box::new(inner))
                } else {
                    inner
                })
            }
            _ => self.primary(),
        }
    }
    fn primary(&mut self) -> std::result::Result<Expr, String> {
        self.skip_space();
        let c = self
            .peek()
            .ok_or_else(|| "unexpected end of expression".to_string())?;
        if c.is_ascii_digit() || c == '.' {
            let start = self.pos;
            while matches!(self.peek(), Some(d) if d.is_ascii_digit() || d == '.') {
                self.pos += 1;
            }
            let text: String = self.chars[start..self.pos].iter().collect();
            let n = text
                .parse::<f32>()
                .map_err(|_| format!("invalid number '{text}'"))?;
            return Ok(Expr::Num(n));
        }
        if c == '(' {
            self.bump();
            let inner = self.expr()?;
            self.skip_space();
            if self.bump() != Some(')') {
                return Err("missing ')'".to_string());
            }
            return Ok(inner);
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let start = self.pos;
            while matches!(self.peek(), Some(d) if d.is_ascii_alphanumeric() || d == '_') {
                self.pos += 1;
            }
            let name: String = self.chars[start..self.pos].iter().collect();
            self.skip_space();
            if self.peek() == Some('(') {
                self.bump();
                let mut args = Vec::new();
                self.skip_space();
                if self.peek() != Some(')') {
                    loop {
                        args.push(self.expr()?);
                        self.skip_space();
                        if self.peek() == Some(',') {
                            self.bump();
                        } else {
                            break;
                        }
                    }
                }
                if self.bump() != Some(')') {
                    return Err(format!("missing ')' after {name}"));
                }
                return Ok(Expr::Call(name, args));
            }
            return match name.as_str() {
                "x" => Ok(Expr::Var('x')),
                "y" => Ok(Expr::Var('y')),
                "u" => Ok(Expr::Var('u')),
                "v" => Ok(Expr::Var('v')),
                "pi" => Ok(Expr::Num(std::f32::consts::PI)),
                other => Err(format!("unknown name '{other}'")),
            };
        }
        Err(format!("unexpected character '{c}'"))
    }
}

fn parse_expression(text: &str) -> std::result::Result<Expr, String> {
    if text.trim().is_empty() {
        return Err("expression is empty".to_string());
    }
    let mut parser = ExprParser {
        chars: text.chars().collect(),
        pos: 0,
    };
    let ast = parser.expr()?;
    parser.skip_space();
    if parser.peek().is_some() {
        return Err(format!("unexpected text at character {}", parser.pos + 1));
    }
    Ok(ast)
}

fn eval_expression(ast: &Expr, x: f32, y: f32, u: f32, v: f32) -> f32 {
    match ast {
        Expr::Num(n) => *n,
        Expr::Var('x') => x,
        Expr::Var('y') => y,
        Expr::Var('u') => u,
        Expr::Var('v') => v,
        Expr::Var(_) => 0.0,
        Expr::Unary(op, inner) => {
            let v = eval_expression(inner, x, y, u, v);
            if *op == '-' {
                -v
            } else {
                v
            }
        }
        Expr::Binary(op, a, b) => {
            let av = eval_expression(a, x, y, u, v);
            let bv = eval_expression(b, x, y, u, v);
            match op {
                '+' => av + bv,
                '-' => av - bv,
                '*' => av * bv,
                '/' => av / bv,
                '%' => av % bv,
                '^' => av.powf(bv),
                _ => 0.0,
            }
        }
        Expr::Call(name, args) => {
            let a = |i: usize| -> f32 {
                args.get(i)
                    .map(|e| eval_expression(e, x, y, u, v))
                    .unwrap_or(0.0)
            };
            match name.as_str() {
                "sin" => a(0).sin(),
                "cos" => a(0).cos(),
                "tan" => a(0).tan(),
                "abs" => a(0).abs(),
                "sqrt" => a(0).max(0.0).sqrt(),
                "floor" => a(0).floor(),
                "ceil" => a(0).ceil(),
                "frac" => frac(a(0)),
                "log" => a(0).max(1e-6).ln(),
                "exp" => a(0).exp(),
                "min" => a(0).min(a(1)),
                "max" => a(0).max(a(1)),
                "pow" => a(0).powf(a(1)),
                "step" => {
                    if a(1) >= a(0) {
                        1.0
                    } else {
                        0.0
                    }
                }
                "smoothstep" => smoothstep(a(0), a(1), a(2)),
                "clamp" => a(0).clamp(a(1), a(2)),
                _ => 0.0,
            }
        }
    }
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
        p.add_node(
            Node::new("h", "fbm")
                .with_param("scale", 3)
                .with_param("seed", 7),
        );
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
        p.add_node(
            Node::new("l", "levels")
                .with_param("in_low", 0.25)
                .with_param("in_high", 0.75)
                .with_param("out_low", 0.2)
                .with_param("out_high", 0.9),
        );
        p.add_node(
            Node::new("t", "threshold")
                .with_param("threshold", 0.5)
                .with_param("softness", 0.0),
        );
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
        let lv = ev
            .outputs
            .get(&("l".to_string(), "out".to_string()))
            .unwrap();
        let th = ev
            .outputs
            .get(&("t".to_string(), "out".to_string()))
            .unwrap();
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
            assert!(
                (px[0] - 0.5).abs() < 1e-4
                    && (px[1] - 0.5).abs() < 1e-4
                    && (px[2] - 1.0).abs() < 1e-3
            );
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
        assert!(ev.material.base_color.color);
        assert_eq!(ev.material.height.width, 64);
        assert_eq!(ev.channels.len(), 5);
        assert!(ev.channels.iter().all(|c| !c.explicit));
        let _ = Connection::new("a", "out", "b", "in");
    }

    #[test]
    fn new_parity_nodes_evaluate() {
        let mut p = Project::empty("parity");
        p.resolution = 64;
        p.add_node(Node::new("src", "gradient").with_param("repeat", 1));
        p.add_node(
            Node::new("sblur", "slope_blur")
                .with_param("radius", 4.0)
                .with_param("samples", 9)
                .with_param("direction", "slope")
                .with_param("strength", 1.0),
        );
        p.add_node(
            Node::new("nub", "non_uniform_blur")
                .with_param("radius", 4.0)
                .with_param("samples", 16)
                .with_param("min_radius", 0.25),
        );
        p.add_node(
            Node::new("q", "quantize")
                .with_param("steps", 5)
                .with_param("dither", 0.4),
        );
        p.add_node(
            Node::new("cf", "custom_function")
                .with_param("expression", "x*0.5 + y*0.25 + sin(u*pi)*0.05"),
        );
        p.add_node(Node::new("b", "uniform").with_param("value", 0.6));
        p.connect("src", "out", "sblur", "in");
        p.connect("sblur", "out", "nub", "in");
        p.connect("nub", "out", "q", "in");
        p.add_node(Node::new("outch", "channel").with_param("channel", "height"));
        p.connect("q", "out", "cf", "in");
        p.connect("b", "out", "cf", "b");
        p.connect("cf", "out", "outch", "in");
        let ev = evaluate(&p, Some(64)).unwrap();
        let q = ev
            .outputs
            .get(&("q".to_string(), "out".to_string()))
            .unwrap();
        let cf = ev
            .outputs
            .get(&("cf".to_string(), "out".to_string()))
            .unwrap();
        assert!(q.gray_data().iter().all(|v| (0.0..=1.0).contains(v)));
        assert!(cf.gray_data().iter().all(|v| (0.0..=1.0).contains(v)));
        let distinct: std::collections::BTreeSet<i32> =
            q.gray_data().iter().map(|v| (v * 1e4) as i32).collect();
        assert!(distinct.len() >= 2, "quantize produced a flat image");
    }

    #[test]
    fn custom_function_reports_expression_errors() {
        let mut p = Project::empty("bad-expr");
        p.resolution = 64;
        p.add_node(Node::new("u", "uniform").with_param("value", 0.5));
        p.add_node(Node::new("cf", "custom_function").with_param("expression", "x + ("));
        p.add_node(Node::new("outch", "channel").with_param("channel", "height"));
        p.connect("u", "out", "cf", "in");
        p.connect("cf", "out", "outch", "in");
        let err = evaluate(&p, Some(64)).unwrap_err();
        assert!(err.to_string().contains("custom function"), "{}", err);
    }

    #[test]
    fn channel_nodes_build_a_channel_set_without_a_material_node() {
        let mut p = Project::empty("channels");
        p.resolution = 64;
        p.add_node(Node::new("g", "gradient").with_param("repeat", 1));
        p.add_node(Node::new("height", "channel").with_param("channel", "height"));
        p.add_node(Node::new("rough", "channel").with_param("channel", "roughness"));
        p.connect("g", "out", "height", "in");
        p.connect("g", "out", "rough", "in");
        let ev = evaluate(&p, Some(64)).unwrap();
        let names: Vec<&str> = ev.channels.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["basecolor", "roughness", "metallic", "height", "normal"]
        );
        let height = ev.channels.iter().find(|c| c.name == "height").unwrap();
        let normal = ev.channels.iter().find(|c| c.name == "normal").unwrap();
        let rough = ev.channels.iter().find(|c| c.name == "roughness").unwrap();
        assert!(height.explicit);
        assert!(rough.explicit);
        assert_eq!(normal.source, "generated from height");
        assert!(!normal.explicit);
        let g = ev
            .outputs
            .get(&("g".to_string(), "out".to_string()))
            .unwrap();
        assert_eq!(ev.material.height.gray_data(), g.gray_data());
        assert_eq!(ev.material.roughness.gray_data(), g.gray_data());
        assert_eq!(ev.material.base_color.rgba_data()[0], [0.5, 0.5, 0.5, 1.0]);
        // Normal differs from flat because height is a gradient; channels resolve without a material node.
        assert_eq!(ev.channels.len(), 5);
        assert_eq!(ev.material.height.width, 64);
    }

    #[test]
    fn channel_nodes_override_material_channels_in_order() {
        let mut p = Project::empty("override");
        p.resolution = 64;
        p.add_node(Node::new("g", "gradient").with_param("repeat", 1));
        p.add_node(Node::new("c", "color_ramp"));
        p.add_node(Node::new("q", "uniform").with_param("value", 0.25));
        p.add_node(Node::new("mat", "material"));
        p.add_node(Node::new("r1", "channel").with_param("channel", "roughness"));
        p.add_node(Node::new("m1", "channel").with_param("channel", "metallic"));
        p.add_node(Node::new("m2", "channel").with_param("channel", "metallic"));
        p.connect("g", "out", "c", "in");
        p.connect("c", "out", "mat", "base_color");
        p.connect("g", "out", "mat", "height");
        p.connect("q", "out", "mat", "roughness");
        p.connect("q", "out", "mat", "metallic");
        p.connect("q", "out", "mat", "ao");
        p.connect("g", "out", "r1", "in");
        p.connect("q", "out", "m1", "in");
        p.connect("g", "out", "m2", "in");
        let ev = evaluate(&p, Some(64)).unwrap();
        let g = ev
            .outputs
            .get(&("g".to_string(), "out".to_string()))
            .unwrap();
        assert_eq!(ev.material.roughness.gray_data(), g.gray_data());
        assert_eq!(ev.material.metallic.gray_data(), g.gray_data());
        let rough = ev.channels.iter().find(|c| c.name == "roughness").unwrap();
        assert_eq!(rough.source, "channel node 'r1'");
        let base = ev.channels.iter().find(|c| c.name == "basecolor").unwrap();
        assert_eq!(base.source, "material node 'mat'");
    }
}
