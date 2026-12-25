//! Node profiling from the real evaluator (v3.9.0).
//!
//! Profiling runs the normal CPU evaluator with a timing collector. Each node in
//! a wave is timed around its own node code; cached nodes report zero node time
//! and count as cache hits. The collector does not change any node code, input
//! wiring, evaluation order or output buffer, so rendered maps stay
//! byte-identical with and without profiling.

use crate::error::{GlazeError, Result};
use crate::eval::{default_eval_threads, EvalStats, Evaluation};
use crate::graph::Project;
use crate::image::Image;
use crate::image_cache::Sha256;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Raw timing for one node recorded by the evaluator wave loop.
#[derive(Debug, Clone)]
pub(crate) struct RawNodeTiming {
    pub node_id: String,
    pub node_type: String,
    pub wave: usize,
    pub wave_size: usize,
    pub evaluated: bool,
    pub cached: bool,
    pub nanos: u64,
}

/// Collector passed to the evaluator while a profile run is active.
#[derive(Debug, Default)]
pub(crate) struct ProfileCollector {
    pub raw: Vec<RawNodeTiming>,
}

/// One node in the profile report, in deterministic evaluation order.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NodeProfile {
    /// Node id.
    pub node_id: String,
    /// Node type identifier.
    pub node_type: String,
    /// Zero-based position in the deterministic node order.
    pub order: usize,
    /// Zero-based evaluation wave.
    pub wave: usize,
    /// Number of nodes in this node's wave.
    pub wave_size: usize,
    /// True when this node ran its own node code in this pass.
    pub evaluated: bool,
    /// True when this node's outputs came from cache in this pass.
    pub cached: bool,
    /// Wall time spent in this node's own node code, in milliseconds.
    pub time_ms: f64,
    /// Share of the summed evaluated node time, in percent.
    pub share_percent: f64,
    /// Direct input node ids, sorted and unique.
    pub inputs: Vec<String>,
}

/// One hotspot entry with a plain, measured suggestion line.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Hotspot {
    /// One-based rank.
    pub rank: usize,
    /// Node id.
    pub node_id: String,
    /// Node type identifier.
    pub node_type: String,
    /// Wall time in milliseconds.
    pub time_ms: f64,
    /// Share of summed evaluated node time, in percent.
    pub share_percent: f64,
    /// Plain line built from measured times and graph connections only.
    pub suggestion: String,
}

/// SHA-256 of one canonical map's raw samples.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MapHash {
    /// Canonical map key.
    pub map: String,
    /// Lowercase hex SHA-256 of the raw sample buffer.
    pub sha256: String,
}

/// Complete node profile report.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ProfileReport {
    /// Project name.
    pub project: String,
    /// Output resolution in pixels.
    pub resolution: usize,
    /// CPU threads used by the evaluator.
    pub threads: usize,
    /// Wall time of the whole evaluation in milliseconds.
    pub graph_total_ms: f64,
    /// Sum of per-node wall times in milliseconds.
    pub node_total_ms: f64,
    /// Fraction of summed node time that overlapped in wall time, in percent.
    /// Zero when nodes ran serially or graph overhead exceeded the overlap.
    pub parallel_share_percent: f64,
    /// Number of multi-node waves that ran with more than one thread.
    pub parallel_waves: usize,
    /// Largest number of nodes in one wave, capped by the thread count.
    pub max_parallelism: usize,
    /// Total nodes in the evaluated graph.
    pub total_nodes: usize,
    /// Nodes that ran their node code in this pass.
    pub evaluated_nodes: usize,
    /// Nodes whose outputs came from cache in this pass.
    pub cached_nodes: usize,
    /// Cache hits in this pass (same as `cached_nodes`).
    pub cache_hits: usize,
    /// Time spent loading cached node outputs, in milliseconds.
    pub cache_hit_ms: f64,
    /// Time spent storing node outputs, in milliseconds.
    pub cache_store_ms: f64,
    /// Per-node rows in deterministic order.
    pub nodes: Vec<NodeProfile>,
    /// Top nodes by measured time.
    pub hotspots: Vec<Hotspot>,
    /// Suggestion lines for the hotspots, in the same order.
    pub suggestions: Vec<String>,
    /// Raw map hashes from the profiled evaluation.
    pub map_hashes: Vec<MapHash>,
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// SHA-256 of an image's raw sample buffer (dimensions and samples included).
pub fn map_sample_sha256(image: &Image) -> String {
    let mut h = Sha256::new();
    h.update(&(image.width as u64).to_le_bytes());
    h.update(&(image.height as u64).to_le_bytes());
    h.update(&[if image.color { 1 } else { 0 }]);
    if image.color {
        for px in image.rgba_data() {
            for v in px {
                h.update(&v.to_le_bytes());
            }
        }
    } else {
        for v in image.gray_data() {
            h.update(&v.to_le_bytes());
        }
    }
    h.finalize_hex()
}

/// Collect raw map hashes for all canonical maps and an optional packed map.
pub fn evaluation_map_hashes(ev: &Evaluation) -> Vec<MapHash> {
    let mut out = Vec::new();
    for (key, image) in ev.material.maps() {
        out.push(MapHash {
            map: key.to_string(),
            sha256: map_sample_sha256(image),
        });
    }
    if let Some(packed) = &ev.material.packed {
        out.push(MapHash {
            map: "packed".to_string(),
            sha256: map_sample_sha256(packed),
        });
    }
    out
}

fn build_report(
    project: &Project,
    flat: &Project,
    resolution: usize,
    threads: usize,
    graph_total_ms: f64,
    raw: &[RawNodeTiming],
    stats: &EvalStats,
    map_hashes: Vec<MapHash>,
    top: usize,
) -> ProfileReport {
    let raw_by_id: HashMap<&str, &RawNodeTiming> =
        raw.iter().map(|r| (r.node_id.as_str(), r)).collect();
    let node_total_ns: u64 = raw
        .iter()
        .filter(|r| r.evaluated)
        .map(|r| r.nanos)
        .sum();
    let node_total_ms = round3(node_total_ns as f64 / 1_000_000.0);
    let serial = threads.max(1) == 1;
    let parallel = if !serial && node_total_ms > graph_total_ms && node_total_ms > 0.0 {
        ((1.0 - graph_total_ms / node_total_ms) * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    let mut wave_sizes: BTreeMap<usize, usize> = BTreeMap::new();
    for r in raw {
        let entry = wave_sizes.entry(r.wave).or_insert(0);
        *entry = (*entry).max(r.wave_size);
    }
    let parallel_waves = if serial {
        0
    } else {
        wave_sizes.values().filter(|s| **s > 1).count()
    };
    let max_parallelism = if serial {
        if wave_sizes.is_empty() { 0 } else { 1 }
    } else {
        wave_sizes
            .values()
            .map(|s| (*s).min(threads.max(1)))
            .max()
            .unwrap_or(0)
    };

    let mut nodes: Vec<NodeProfile> = Vec::with_capacity(raw.len());
    for (order, id) in flat.topological_order().unwrap_or_default().iter().enumerate() {
        let Some(r) = raw_by_id.get(id.as_str()) else {
            continue;
        };
        let time_ms = if r.evaluated {
            round3(r.nanos as f64 / 1_000_000.0)
        } else {
            0.0
        };
        let share = if node_total_ns > 0 && r.evaluated {
            round2(r.nanos as f64 / node_total_ns as f64 * 100.0)
        } else {
            0.0
        };
        let inputs: Vec<String> = flat
            .connections
            .iter()
            .filter(|c| &c.to_node == id)
            .map(|c| c.from_node.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        nodes.push(NodeProfile {
            node_id: id.clone(),
            node_type: r.node_type.clone(),
            order,
            wave: r.wave,
            wave_size: r.wave_size,
            evaluated: r.evaluated,
            cached: r.cached,
            time_ms,
            share_percent: share,
            inputs,
        });
    }
    let evaluated_nodes = nodes.iter().filter(|n| n.evaluated).count();
    let cached_nodes = nodes.iter().filter(|n| n.cached).count();

    let by_id: HashMap<&str, &NodeProfile> =
        nodes.iter().map(|n| (n.node_id.as_str(), n)).collect();
    let mut ranked: Vec<&NodeProfile> = nodes.iter().filter(|n| n.evaluated).collect();
    ranked.sort_by(|a, b| {
        b.time_ms
            .partial_cmp(&a.time_ms)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.order.cmp(&b.order))
    });
    let mut hotspots = Vec::new();
    let mut suggestions = Vec::new();
    for (index, node) in ranked.into_iter().take(top).enumerate() {
        let suggestion = hotspot_suggestion(node, &by_id, evaluated_nodes);
        suggestions.push(suggestion.clone());
        hotspots.push(Hotspot {
            rank: index + 1,
            node_id: node.node_id.clone(),
            node_type: node.node_type.clone(),
            time_ms: node.time_ms,
            share_percent: node.share_percent,
            suggestion,
        });
    }

    ProfileReport {
        project: project.name.clone(),
        resolution,
        threads: threads.max(1),
        graph_total_ms: round3(graph_total_ms),
        node_total_ms,
        parallel_share_percent: round2(parallel),
        parallel_waves,
        max_parallelism,
        total_nodes: nodes.len(),
        evaluated_nodes,
        cached_nodes,
        cache_hits: cached_nodes,
        cache_hit_ms: round3(stats.cache_hit_ms),
        cache_store_ms: round3(stats.cache_store_ms),
        nodes,
        hotspots,
        suggestions,
        map_hashes,
    }
}

fn hotspot_suggestion(
    node: &NodeProfile,
    by_id: &HashMap<&str, &NodeProfile>,
    evaluated_nodes: usize,
) -> String {
    if evaluated_nodes == 0 {
        return "All nodes came from cache in this pass; no node code ran.".to_string();
    }
    let mut line = if node.inputs.is_empty() {
        format!(
            "Node '{}' has no graph inputs; {:.3} ms ({:.2}% of node time) is its own work.",
            node.node_id, node.time_ms, node.share_percent
        )
    } else {
        let mut evaluated_inputs: Vec<&NodeProfile> = node
            .inputs
            .iter()
            .filter_map(|id| by_id.get(id.as_str()).copied())
            .filter(|n| n.evaluated)
            .collect();
        evaluated_inputs.sort_by(|a, b| {
            a.time_ms
                .partial_cmp(&b.time_ms)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.order.cmp(&b.order))
        });
        let cached_inputs = node
            .inputs
            .iter()
            .filter_map(|id| by_id.get(id.as_str()).copied())
            .filter(|n| n.cached)
            .count();
        let input_total: f64 = evaluated_inputs.iter().map(|n| n.time_ms).sum();
        let input_share = if node.share_percent > 0.0 {
            // Share of the summed node time is additive across nodes.
            evaluated_inputs.iter().map(|n| n.share_percent).sum::<f64>()
        } else {
            0.0
        };
        if let Some(cheap) = evaluated_inputs.first() {
            if cheap.time_ms <= node.time_ms * 0.1 && cached_inputs > 0 {
                format!(
                    "Heavy node '{}' takes {:.2}% of node time and reads cheap input '{}' ({:.2}%) plus {} cached input(s); the time is in this node.",
                    node.node_id, node.share_percent, cheap.node_id, cheap.share_percent, cached_inputs
                )
            } else if cheap.time_ms <= node.time_ms * 0.1 {
                format!(
                    "Heavy node '{}' takes {:.2}% of node time and reads cheap input '{}' ({:.2}%); the time is in this node, not in that input.",
                    node.node_id, node.share_percent, cheap.node_id, cheap.share_percent
                )
            } else if input_total >= node.time_ms * 0.5 {
                format!(
                    "Node '{}' takes {:.2}% of node time; its direct evaluated inputs add {:.2}% ({:.3} ms), so look upstream as well.",
                    node.node_id, node.share_percent, input_share, input_total
                )
            } else {
                format!(
                    "Node '{}' takes {:.2}% of node time; its direct evaluated inputs add {:.2}% ({:.3} ms).",
                    node.node_id, node.share_percent, input_share, input_total
                )
            }
        } else if cached_inputs > 0 {
            format!(
                "Heavy node '{}' takes {:.2}% of node time and all {} direct input(s) came from cache; the time is in this node.",
                node.node_id, node.share_percent, cached_inputs
            )
        } else {
            format!(
                "Node '{}' takes {:.2}% of node time; direct inputs were not evaluated in this pass.",
                node.node_id, node.share_percent
            )
        }
    };
    if node.wave_size == 1 && node.share_percent >= 20.0 {
        line.push_str(" It runs alone in its wave, so other nodes cannot overlap with it.");
    }
    line
}

/// Profile a project with the default CPU thread count.
pub fn profile_project(project: &Project, resolution: Option<usize>, top: usize) -> Result<ProfileReport> {
    profile_project_with_threads(project, resolution, top, default_eval_threads())
}

/// Profile a project with an explicit CPU thread count.
pub fn profile_project_with_threads(
    project: &Project,
    resolution: Option<usize>,
    top: usize,
    threads: usize,
) -> Result<ProfileReport> {
    let (_, report) = profile_project_with_evaluation_and_threads(project, resolution, top, threads)?;
    Ok(report)
}

/// Profile a project and return the profiled evaluation as well as the report.
pub fn profile_project_with_evaluation(
    project: &Project,
    resolution: Option<usize>,
) -> Result<(Evaluation, ProfileReport)> {
    profile_project_with_evaluation_and_threads(project, resolution, 8, default_eval_threads())
}

/// Profile a project with an explicit thread count and return the evaluation too.
pub fn profile_project_with_evaluation_and_threads(
    project: &Project,
    resolution: Option<usize>,
    top: usize,
    threads: usize,
) -> Result<(Evaluation, ProfileReport)> {
    let reg = crate::plugins::active_registry();
    project.validate_strict_with_registry(&reg)?;
    let grouped = crate::groups::expand_groups_with_registry(project, &reg)?;
    let flat = crate::plugins::expand_plugins(&grouped, &reg)?;
    flat.validate_strict_with_registry(&reg)?;
    let threads = threads.max(1);
    let mut stats = EvalStats::default();
    let mut collector = ProfileCollector::default();
    crate::eval_cache::begin_run_for("standard", &project.name);
    let started = std::time::Instant::now();
    let result = crate::eval::evaluate_flat(
        &flat,
        resolution,
        threads,
        false,
        None,
        None,
        &mut stats,
        None,
        Some(&mut collector),
    );
    let graph_total_ms = started.elapsed().as_secs_f64() * 1000.0;
    let cache = crate::eval_cache::end_run();
    let ev = result?;
    stats.cache_hit_ms = cache.hit_ms;
    stats.cache_store_ms = cache.store_ms;
    let size = resolution.unwrap_or(flat.resolution as usize);
    let map_hashes = evaluation_map_hashes(&ev);
    let report = build_report(
        project,
        &flat,
        size,
        threads,
        graph_total_ms,
        &collector.raw,
        &stats,
        map_hashes,
        top,
    );
    Ok((ev, report))
}

/// Validate a `--map` selection against the seven canonical keys plus `packed`.
pub fn validate_map_keys(keys: &[String]) -> Result<()> {
    if keys.is_empty() {
        return Err(GlazeError::usage("--map must name at least one map"));
    }
    for key in keys {
        if !crate::eval::MAP_KEYS.contains(&key.as_str()) && key != "packed" {
            return Err(GlazeError::usage(format!(
                "unknown map '{key}'; use basecolor, height, normal, roughness, metallic, ao, orm or packed"
            )));
        }
    }
    Ok(())
}

/// Filter a report's map hashes to the selected keys, keeping canonical order.
/// Returns a clear error when a selected map is not produced by the project.
pub fn select_map_hashes(report: &mut ProfileReport, keys: &[String]) -> Result<()> {
    validate_map_keys(keys)?;
    let all = report.map_hashes.clone();
    let mut selected = Vec::new();
    for key in crate::eval::MAP_KEYS {
        if keys.iter().any(|k| k == key) {
            let found = all
                .iter()
                .find(|m| m.map == key)
                .ok_or_else(|| GlazeError::usage(format!("map '{key}' is not produced by this project")))?;
            selected.push(found.clone());
        }
    }
    if keys.iter().any(|k| k == "packed") {
        let found = all
            .iter()
            .find(|m| m.map == "packed")
            .ok_or_else(|| GlazeError::usage("map 'packed' is not produced by this project"))?;
        selected.push(found.clone());
    }
    report.map_hashes = selected;
    Ok(())
}
