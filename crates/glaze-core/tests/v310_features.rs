//! v3.1.0: project namespaces in the shared disk cache, serial equality,
//! cancellation and progress control.

use glaze_core::eval::{evaluate_with_threads, set_threads_override, with_eval_control};
use glaze_core::eval_cache::{
    clear_incremental_cache_for, clear_project_incremental_cache_for,
    incremental_cache_info_for, prune_incremental_cache_for, IncrementalCacheConfig,
};
use glaze_core::graph::load_project;
use glaze_core::presets::load_preset;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v310-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn with_pack(project: &mut glaze_core::graph::Project) {
    let pack: glaze_core::channel_pack::ChannelPack = serde_json::from_value(serde_json::json!({
        "enabled": true,
        "bit_depth": 8,
        "r": {"source": "basecolor", "invert": false},
        "g": {"source": "roughness", "invert": false},
        "b": {"source": "metallic", "invert": false},
        "a": {"source": "ao", "invert": false}
    }))
    .unwrap();
    project.channel_pack = Some(pack);
}

#[test]
fn project_namespaces_are_isolated_and_cached_outputs_match_serial() {
    let _guard = ENV_LOCK.lock().unwrap();
    let cache_dir = temp_dir("cache");
    std::env::remove_var("GLAZE_INCREMENTAL_CACHE");
    std::env::set_var("GLAZE_INCREMENTAL_CACHE_DIR", &cache_dir);
    std::env::set_var("GLAZE_INCREMENTAL_CACHE_MAX_MB", "64");
    std::env::set_var("GLAZE_EVAL_STREAMING", "0");
    let config = IncrementalCacheConfig::from_env();
    clear_incremental_cache_for(&config).unwrap();
    set_threads_override(Some(4));

    let mut painted = load_preset("painted_metal").unwrap();
    with_pack(&mut painted);
    let cold = evaluate_with_threads(&painted, Some(64), 4).unwrap();
    assert!(cold.memory.cache_misses > 0);
    let warm = evaluate_with_threads(&painted, Some(64), 4).unwrap();
    assert!(warm.memory.cache_hits > 0, "{:?}", warm.memory);
    assert_eq!(warm.outputs, cold.outputs);

    // Fresh serial reference with the cache off must match every map including packed.
    std::env::set_var("GLAZE_INCREMENTAL_CACHE", "0");
    let fresh = evaluate_with_threads(&painted, Some(64), 1).unwrap();
    std::env::remove_var("GLAZE_INCREMENTAL_CACHE");
    assert_eq!(warm.material.maps(), fresh.material.maps());
    assert_eq!(warm.material.packed, fresh.material.packed);
    assert_eq!(warm.outputs, fresh.outputs);

    // A second project writes its own namespace and cannot evict the first.
    let engine = load_preset("engine_trim").unwrap();
    let engine_ev = evaluate_with_threads(&engine, Some(64), 4).unwrap();
    assert!(engine_ev.memory.cache_misses > 0);
    let info = incremental_cache_info_for(&config);
    assert_eq!(info.total_projects, 2, "{info:?}");
    let painted_ns = info
        .namespaces
        .iter()
        .find(|n| n.project == "Painted Metal")
        .unwrap_or_else(|| info.namespaces.iter().find(|n| n.project.contains("Painted")).unwrap());
    let engine_ns = info
        .namespaces
        .iter()
        .find(|n| n.project == "Engine Trim")
        .unwrap_or_else(|| info.namespaces.iter().find(|n| n.project.contains("Engine")).unwrap());
    assert!(painted_ns.files > 0 && engine_ns.files > 0);
    let painted_hits_before = warm.memory.cache_hits;
    let warm_after = evaluate_with_threads(&painted, Some(64), 4).unwrap();
    assert_eq!(
        warm_after.memory.cache_hits, painted_hits_before,
        "second project must not remove or change the first project's entries"
    );
    assert!(warm_after.memory.cache_misses == 0, "{:?}", warm_after.memory);
    assert!(warm_after.material.maps() == fresh.material.maps());

    // Prune removes the oldest quarter of one selected project only.
    let prune = prune_incremental_cache_for(&config, Some(&painted_ns.project)).unwrap();
    assert!(prune.files_removed >= 1);
    assert!(prune.bytes_removed > 0);
    let info_after_prune = incremental_cache_info_for(&config);
    let engine_after = info_after_prune
        .namespaces
        .iter()
        .find(|n| n.id == engine_ns.id)
        .unwrap();
    assert_eq!(engine_after.files, engine_ns.files);

    // Clear one project keeps the other namespace.
    let cleared = clear_project_incremental_cache_for(&config, &painted_ns.project).unwrap();
    assert!(cleared.files_removed > 0);
    let info_after_clear = incremental_cache_info_for(&config);
    assert_eq!(info_after_clear.total_projects, 1);
    assert!(info_after_clear
        .namespaces
        .iter()
        .any(|n| n.id == engine_ns.id && n.files > 0));

    clear_incremental_cache_for(&config).unwrap();
    assert_eq!(incremental_cache_info_for(&config).files, 0);
    set_threads_override(None);
    std::env::remove_var("GLAZE_INCREMENTAL_CACHE_DIR");
    std::env::remove_var("GLAZE_INCREMENTAL_CACHE_MAX_MB");
    std::env::remove_var("GLAZE_EVAL_STREAMING");
    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
fn evaluator_control_reports_wave_progress_and_cancels() {
    let _guard = ENV_LOCK.lock().unwrap();
    std::env::set_var("GLAZE_INCREMENTAL_CACHE", "0");
    set_threads_override(Some(1));
    let project = load_project(std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/materials/painted_metal.glaze"
    )))
    .unwrap();

    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_cb = seen.clone();
    let ok = with_eval_control(
        Arc::new(AtomicBool::new(false)),
        Some(Arc::new(move |p: glaze_core::eval::EvalProgress| {
            seen_cb.lock().unwrap().push((p.done, p.total, p.phase));
        })),
        || evaluate_with_threads(&project, Some(64), 1),
    )
    .unwrap();
    let records = seen.lock().unwrap().clone();
    assert!(!records.is_empty(), "progress callback must fire");
    let last = records.last().unwrap();
    assert_eq!(last.0, last.1, "final progress reports all waves: {records:?}");
    assert!(records.windows(2).all(|w| w[0].0 <= w[1].0));
    assert_eq!(ok.resolution, 64);

    // A cancelled token stops before work starts and reports the cancel message.
    let err = with_eval_control(
        Arc::new(AtomicBool::new(true)),
        None,
        || evaluate_with_threads(&project, Some(64), 1),
    )
    .unwrap_err();
    assert!(err.one_line().contains("evaluation cancelled"), "{}", err.one_line());

    set_threads_override(None);
    std::env::remove_var("GLAZE_INCREMENTAL_CACHE");
}

#[test]
fn cache_namespace_metadata_tracks_project_and_usage() {
    let _guard = ENV_LOCK.lock().unwrap();
    let cache_dir = temp_dir("meta");
    std::env::remove_var("GLAZE_INCREMENTAL_CACHE");
    std::env::set_var("GLAZE_INCREMENTAL_CACHE_DIR", &cache_dir);
    std::env::set_var("GLAZE_INCREMENTAL_CACHE_MAX_MB", "32");
    std::env::set_var("GLAZE_EVAL_STREAMING", "0");
    let config = IncrementalCacheConfig::from_env();
    clear_incremental_cache_for(&config).unwrap();
    set_threads_override(Some(2));
    let project = load_preset("brick_wall").unwrap();
    let _ = evaluate_with_threads(&project, Some(64), 2).unwrap();
    let _ = evaluate_with_threads(&project, Some(64), 2).unwrap();
    let info = incremental_cache_info_for(&config);
    let ns = info.namespaces.first().expect("one namespace");
    assert_eq!(ns.project, project.name);
    assert!(ns.files > 0 && ns.bytes > 0);
    assert!(ns.hits > 0, "warm run records hits: {ns:?}");
    assert!(ns.hit_rate > 0.0 && ns.hit_rate <= 1.0);
    assert!(ns.last_used_unix > 0 && ns.last_used.ends_with("UTC"));
    assert_eq!(ns.max_bytes, 32 * 1024 * 1024);
    let _ = std::fs::remove_dir_all(&cache_dir);
    set_threads_override(None);
    std::env::remove_var("GLAZE_INCREMENTAL_CACHE_DIR");
    std::env::remove_var("GLAZE_INCREMENTAL_CACHE_MAX_MB");
    std::env::remove_var("GLAZE_EVAL_STREAMING");
}
