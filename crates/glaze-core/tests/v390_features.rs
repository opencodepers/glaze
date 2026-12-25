//! v3.9.0 core checks: per-node profiling from the real evaluator, hotspot
//! suggestions, deterministic order, cache hits, parallel share and byte-identical
//! maps with and without profiling.
use glaze_core::eval::{evaluate_with_threads, set_threads_override};
use glaze_core::eval_cache::{clear_incremental_cache_for, IncrementalCacheConfig};
use glaze_core::export::encode_png;
use glaze_core::presets::load_preset;
use glaze_core::profile::{
    map_sample_sha256, profile_project_with_evaluation_and_threads, select_map_hashes,
};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn env_lock() -> MutexGuard<'static, ()> {
    ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v390-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn disable_cache() {
    std::env::set_var("GLAZE_INCREMENTAL_CACHE", "0");
}

fn map_hashes(ev: &glaze_core::Evaluation) -> BTreeMap<String, String> {
    ev.material
        .maps()
        .iter()
        .map(|(key, img)| ((*key).to_string(), map_sample_sha256(img)))
        .collect()
}

#[test]
fn profiling_does_not_change_a_single_rendered_byte_at_64_and_512() {
    let _guard = env_lock();
    disable_cache();
    set_threads_override(None);
    for preset in ["painted_metal", "engine_trim", "layered_stone_wall"] {
        let project = load_preset(preset).unwrap();
        for size in [64usize, 512] {
            let plain = evaluate_with_threads(&project, Some(size), 4).unwrap();
            let before = map_hashes(&plain);
            let (profiled, report) =
                profile_project_with_evaluation_and_threads(&project, Some(size), 8, 4).unwrap();
            let after = map_hashes(&profiled);
            assert_eq!(
                before, after,
                "{preset} {size}px map hashes must be identical with profiling"
            );
            for (key, hash) in &before {
                let reported = report
                    .map_hashes
                    .iter()
                    .find(|m| &m.map == key)
                    .unwrap_or_else(|| panic!("{preset} {size}px missing map hash {key}"));
                assert_eq!(&reported.sha256, hash, "{preset} {size}px {key} report hash");
            }
            // Compare real PNG bytes too: every canonical map stays byte-identical.
            for key in glaze_core::MAP_KEYS {
                let a = encode_png(plain.material.map(key).unwrap(), 8, true).unwrap();
                let b = encode_png(profiled.material.map(key).unwrap(), 8, true).unwrap();
                assert_eq!(a, b, "{preset} {size}px map {key} PNG bytes differ");
            }
            // A normal evaluation after profiling still renders the same maps.
            let again = evaluate_with_threads(&project, Some(size), 4).unwrap();
            assert_eq!(before, map_hashes(&again));
        }
    }
}

#[test]
fn profile_reports_deterministic_per_node_timings_parallel_share_and_hotspots() {
    let _guard = env_lock();
    disable_cache();
    set_threads_override(None);
    let project = load_preset("painted_metal").unwrap();
    let (ev, report) =
        profile_project_with_evaluation_and_threads(&project, Some(64), 8, 4).unwrap();
    assert_eq!(report.project, "Painted Metal");
    assert_eq!(report.resolution, 64);
    assert_eq!(report.threads, 4);
    assert!(report.graph_total_ms > 0.0);
    assert!(report.node_total_ms > 0.0);
    assert!(report.parallel_share_percent >= 0.0 && report.parallel_share_percent <= 100.0);
    assert!(report.parallel_waves > 0, "painted_metal has independent waves");
    assert!(
        report.max_parallelism >= 2 && report.max_parallelism <= 4,
        "max parallelism {}",
        report.max_parallelism
    );
    assert_eq!(report.total_nodes, ev.order.len());
    assert_eq!(report.nodes.len(), ev.order.len());
    let ids: Vec<&str> = report.nodes.iter().map(|n| n.node_id.as_str()).collect();
    let eval_ids: Vec<&str> = ev.order.iter().map(|s| s.as_str()).collect();
    assert_eq!(ids, eval_ids, "node order is the deterministic evaluation order");
    for (index, node) in report.nodes.iter().enumerate() {
        assert_eq!(node.order, index);
        assert!(node.evaluated, "cold run evaluates every node: {node:?}");
        assert!(!node.cached);
        assert!(node.time_ms >= 0.0);
        assert!(node.wave_size >= 1);
        assert!(node.inputs.windows(2).all(|w| w[0] < w[1]), "inputs sorted unique");
    }
    let sum: f64 = report.nodes.iter().map(|n| n.time_ms).sum();
    assert!((sum - report.node_total_ms).abs() <= 0.01, "node total {sum} vs {}", report.node_total_ms);
    assert_eq!(report.evaluated_nodes, report.total_nodes);
    assert_eq!(report.cached_nodes, 0);
    assert_eq!(report.cache_hits, 0);

    assert!(!report.hotspots.is_empty());
    assert!(report.hotspots.len() <= 8);
    assert_eq!(report.suggestions.len(), report.hotspots.len());
    for (i, hotspot) in report.hotspots.iter().enumerate() {
        assert_eq!(hotspot.rank, i + 1);
        let row = report
            .nodes
            .iter()
            .find(|n| n.node_id == hotspot.node_id)
            .unwrap_or_else(|| panic!("hotspot node {} missing from table", hotspot.node_id));
        assert_eq!(row.node_type, hotspot.node_type);
        assert_eq!(row.time_ms, hotspot.time_ms);
        assert_eq!(row.share_percent, hotspot.share_percent);
        assert!(!hotspot.suggestion.is_empty());
        assert!(
            hotspot.suggestion.contains(&hotspot.node_id)
                || hotspot.suggestion.contains("All nodes came from cache"),
            "suggestion names the measured node: {}",
            hotspot.suggestion
        );
        assert_eq!(&report.suggestions[i], &hotspot.suggestion);
        if i > 0 {
            assert!(
                report.hotspots[i - 1].time_ms >= hotspot.time_ms,
                "hotspots sorted by descending time"
            );
        }
    }

    // Top N limits hotspots without changing the node table.
    let (_, three) = profile_project_with_evaluation_and_threads(&project, Some(64), 3, 4).unwrap();
    assert_eq!(three.hotspots.len(), 3);
    assert_eq!(three.nodes.len(), report.nodes.len());
    assert_eq!(
        three.nodes.iter().map(|n| n.node_id.as_str()).collect::<Vec<_>>(),
        ids
    );
    let (_, one) = profile_project_with_evaluation_and_threads(&project, Some(64), 1, 4).unwrap();
    assert_eq!(one.hotspots.len(), 1);

    // Serial profiling reports no parallel overlap and max parallelism one.
    let (_, serial) =
        profile_project_with_evaluation_and_threads(&project, Some(64), 8, 1).unwrap();
    assert_eq!(serial.threads, 1);
    assert_eq!(serial.parallel_waves, 0);
    assert_eq!(serial.max_parallelism, 1);
    assert_eq!(serial.parallel_share_percent, 0.0);
    assert_eq!(serial.nodes.len(), report.nodes.len());
    assert_eq!(
        serial.nodes.iter().map(|n| n.node_id.as_str()).collect::<Vec<_>>(),
        ids
    );

    // Reruns keep the same structure, order and ids apart from timings.
    let (_, rerun) =
        profile_project_with_evaluation_and_threads(&project, Some(64), 8, 4).unwrap();
    assert_eq!(rerun.total_nodes, report.total_nodes);
    assert_eq!(rerun.evaluated_nodes, report.evaluated_nodes);
    assert_eq!(rerun.cached_nodes, report.cached_nodes);
    assert_eq!(rerun.nodes.len(), report.nodes.len());
    for (a, b) in report.nodes.iter().zip(rerun.nodes.iter()) {
        assert_eq!(a.node_id, b.node_id);
        assert_eq!(a.node_type, b.node_type);
        assert_eq!(a.order, b.order);
        assert_eq!(a.wave, b.wave);
        assert_eq!(a.wave_size, b.wave_size);
        assert_eq!(a.inputs, b.inputs);
        assert_eq!(a.evaluated, b.evaluated);
        assert_eq!(a.cached, b.cached);
    }
    assert_eq!(report.map_hashes, rerun.map_hashes);
}

#[test]
fn profile_reports_cache_hits_and_keeps_maps_identical_when_warm() {
    let _guard = env_lock();
    let cache_dir = temp_dir("cache");
    std::env::remove_var("GLAZE_INCREMENTAL_CACHE");
    std::env::set_var("GLAZE_INCREMENTAL_CACHE_DIR", &cache_dir);
    std::env::set_var("GLAZE_INCREMENTAL_CACHE_MAX_MB", "64");
    set_threads_override(None);
    let config = IncrementalCacheConfig::from_env();
    clear_incremental_cache_for(&config).unwrap();

    let project = load_preset("painted_metal").unwrap();
    let (cold_ev, cold) =
        profile_project_with_evaluation_and_threads(&project, Some(64), 8, 2).unwrap();
    assert_eq!(cold.cached_nodes, 0);
    assert_eq!(cold.evaluated_nodes, cold.total_nodes);
    assert_eq!(cold.cache_hits, 0);

    let (warm_ev, warm) =
        profile_project_with_evaluation_and_threads(&project, Some(64), 8, 2).unwrap();
    assert!(warm.cached_nodes > 0, "warm run must hit cached node outputs");
    assert_eq!(warm.cache_hits, warm.cached_nodes);
    assert_eq!(warm.evaluated_nodes + warm.cached_nodes, warm.total_nodes);
    assert!(warm.cache_hit_ms > 0.0);
    for node in &warm.nodes {
        assert!(node.evaluated ^ node.cached, "each node is either evaluated or cached");
        if node.cached {
            assert_eq!(node.time_ms, 0.0, "cached node reports zero node time");
            assert_eq!(node.share_percent, 0.0);
        }
    }
    assert_eq!(cold.map_hashes, warm.map_hashes);
    assert_eq!(map_hashes(&cold_ev), map_hashes(&warm_ev));
    assert_eq!(
        cold.nodes.iter().map(|n| n.node_id.as_str()).collect::<Vec<_>>(),
        warm.nodes.iter().map(|n| n.node_id.as_str()).collect::<Vec<_>>()
    );

    // Fresh and profiled evaluations match byte for byte.
    disable_cache();
    let fresh = evaluate_with_threads(&project, Some(64), 2).unwrap();
    assert_eq!(map_hashes(&fresh), map_hashes(&warm_ev));

    set_threads_override(None);
    std::env::remove_var("GLAZE_INCREMENTAL_CACHE");
    std::env::remove_var("GLAZE_INCREMENTAL_CACHE_DIR");
    std::env::remove_var("GLAZE_INCREMENTAL_CACHE_MAX_MB");
    let _ = clear_incremental_cache_for(&config);
    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
fn profile_map_selection_is_stable_and_validated() {
    let _guard = env_lock();
    disable_cache();
    let project = load_preset("layered_stone_wall").unwrap();
    let (_, mut report) =
        profile_project_with_evaluation_and_threads(&project, Some(64), 4, 2).unwrap();
    assert_eq!(report.map_hashes.len(), 7);
    let selected = vec!["height".to_string(), "normal".to_string()];
    select_map_hashes(&mut report, &selected).unwrap();
    let keys: Vec<&str> = report.map_hashes.iter().map(|m| m.map.as_str()).collect();
    assert_eq!(keys, vec!["height", "normal"], "canonical map order kept");
    assert_eq!(report.map_hashes.len(), 2);
    let err = select_map_hashes(&mut report, &["not_a_map".to_string()]).unwrap_err();
    assert!(err.message.contains("unknown map"), "{}", err.message);
    let err = select_map_hashes(&mut report, &["packed".to_string()]).unwrap_err();
    assert!(err.message.contains("not produced"), "{}", err.message);
    let err = select_map_hashes(&mut report, &[]).unwrap_err();
    assert!(err.message.contains("at least one map"), "{}", err.message);
}
