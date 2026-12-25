//! v3.9.0 benchmark helper (CPU only, no hardware GPU claim).
//!
//! Run through `scripts/bench_v390.py`; prints one JSON object with timings
//! measured on the host VM for:
//!   * per-node profiling from the real evaluator on layered presets at 128 and 512 px;
//!   * thread scaling (1 vs 4 CPU threads) and parallel share;
//!   * byte-identical maps with and without profiling at 64 and 512 px.

use glaze_core::eval::{evaluate_with_threads, set_threads_override};
use glaze_core::profile::{
    evaluation_map_hashes, profile_project_with_evaluation_and_threads, ProfileReport,
};
use serde_json::json;
use std::collections::BTreeMap;
use std::time::Instant;

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn hash_map(hashes: &[glaze_core::profile::MapHash]) -> BTreeMap<String, String> {
    hashes
        .iter()
        .map(|m| (m.map.clone(), m.sha256.clone()))
        .collect()
}

fn maps_identical_bytes(
    a: &glaze_core::Evaluation,
    b: &glaze_core::Evaluation,
) -> bool {
    for key in glaze_core::MAP_KEYS {
        let (Some(ia), Some(ib)) = (a.material.map(key), b.material.map(key)) else {
            return false;
        };
        if glaze_core::export::encode_png(ia, 8, true).unwrap()
            != glaze_core::export::encode_png(ib, 8, true).unwrap()
        {
            return false;
        }
    }
    a.material.packed.is_some() == b.material.packed.is_some()
}

fn profile_row(report: &ProfileReport, elapsed_ms: f64) -> serde_json::Value {
    json!({
        "elapsed_ms": round3(elapsed_ms),
        "graph_total_ms": round3(report.graph_total_ms),
        "node_total_ms": round3(report.node_total_ms),
        "parallel_share_percent": round3(report.parallel_share_percent),
        "parallel_waves": report.parallel_waves,
        "max_parallelism": report.max_parallelism,
        "total_nodes": report.total_nodes,
        "evaluated_nodes": report.evaluated_nodes,
        "cached_nodes": report.cached_nodes,
        "cache_hits": report.cache_hits,
        "top_hotspot": report.hotspots.first().map(|h| json!({
            "node_id": h.node_id,
            "node_type": h.node_type,
            "time_ms": round3(h.time_ms),
            "share_percent": round3(h.share_percent),
            "suggestion": h.suggestion,
        })),
        "hotspots": report.hotspots.iter().take(5).map(|h| json!({
            "rank": h.rank,
            "node_id": h.node_id,
            "node_type": h.node_type,
            "time_ms": round3(h.time_ms),
            "share_percent": round3(h.share_percent),
            "suggestion": h.suggestion,
        })).collect::<Vec<_>>(),
    })
}

fn main() {
    std::env::set_var("GLAZE_INCREMENTAL_CACHE", "0");
    set_threads_override(None);
    let presets = ["painted_metal", "engine_trim", "layered_stone_wall"];
    let mut profiles = Vec::new();
    for preset in presets {
        let project = glaze_core::presets::load_preset(preset).expect("preset");
        let mut runs = Vec::new();
        for size in [128usize, 512] {
            for threads in [1usize, 4] {
                for _ in 0..3 {
                    let started = Instant::now();
                    let (_, report) = profile_project_with_evaluation_and_threads(
                        &project,
                        Some(size),
                        8,
                        threads,
                    )
                    .expect("profile");
                    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
                    let mut row = profile_row(&report, elapsed_ms);
                    row["resolution"] = json!(size);
                    row["threads"] = json!(threads);
                    runs.push(row);
                }
            }
        }
        // Raw map equality with and without profiling at 64 and 512 px.
        let mut identical_64 = true;
        let mut identical_512 = true;
        let mut baseline_512_ms = 0.0;
        let mut profiled_512_ms = 0.0;
        let mut baseline_hashes = Vec::new();
        for size in [64usize, 512] {
            let started = Instant::now();
            let plain = evaluate_with_threads(&project, Some(size), 4).expect("plain eval");
            if size == 512 {
                baseline_512_ms = started.elapsed().as_secs_f64() * 1000.0;
            }
            let started = Instant::now();
            let (profiled, report) = profile_project_with_evaluation_and_threads(
                &project,
                Some(size),
                8,
                4,
            )
            .expect("profiled eval");
            if size == 512 {
                profiled_512_ms = started.elapsed().as_secs_f64() * 1000.0;
            }
            let plain_hashes = hash_map(&evaluation_map_hashes(&plain));
            let report_hashes = hash_map(&report.map_hashes);
            let bytes_ok = maps_identical_bytes(&plain, &profiled);
            let hashes_ok = plain_hashes == report_hashes && bytes_ok;
            if size == 64 {
                identical_64 = hashes_ok;
            } else {
                identical_512 = hashes_ok;
                baseline_hashes = report.map_hashes.iter().take(2).map(|m| m.sha256.clone()).collect();
            }
        }
        profiles.push(json!({
            "preset": preset,
            "project": project.name,
            "runs": runs,
            "baseline_eval_512_ms": round3(baseline_512_ms),
            "profiled_eval_512_ms": round3(profiled_512_ms),
            "maps_identical_64": identical_64,
            "maps_identical_512": identical_512,
            "sample_map_hashes_512": baseline_hashes,
        }));
    }
    let doc = json!({
        "profiles": profiles,
        "all_profiled_maps_identical_64": profiles.iter().all(|p| p["maps_identical_64"] == true),
        "all_profiled_maps_identical_512": profiles.iter().all(|p| p["maps_identical_512"] == true),
    });
    println!("{}", serde_json::to_string_pretty(&doc).unwrap());
}
