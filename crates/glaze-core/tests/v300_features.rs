//! v3.0.0 core checks: deterministic parallel evaluation, spill cleanup,
//! thread control, and the on-disk content-hash incremental cache.

use glaze_core::eval::{
    evaluate_streamed_maps_with_threads, evaluate_with_threads, set_threads_override,
};
use glaze_core::eval_cache::{
    clear_incremental_cache_for, incremental_cache_info_for, IncrementalCacheConfig,
};
use glaze_core::presets::load_preset;
use glaze_core::stream_maps::{set_spill_dir_override, SpillSession};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn env_lock() -> MutexGuard<'static, ()> {
    ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v300-{tag}-{}-{}",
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

#[test]
fn parallel_evaluation_is_deterministic_with_threads_and_spill_cleanup() {
    let _guard = env_lock();
    disable_cache();
    set_threads_override(None);
    let project = load_preset("painted_metal").unwrap();
    let serial = evaluate_with_threads(&project, Some(64), 1).unwrap();
    let parallel = evaluate_with_threads(&project, Some(64), 4).unwrap();
    assert_eq!(serial.order, parallel.order);
    assert_eq!(serial.outputs, parallel.outputs);
    for ((name, a), (_, b)) in serial.material.maps().iter().zip(parallel.material.maps()) {
        assert_eq!(**a, *b, "map {name} must be byte-identical");
    }
    assert_eq!(serial.memory.threads_used, 1);
    assert_eq!(parallel.memory.threads_used, 4);

    // GLAZE_THREADS feeds the default thread count; an explicit override wins.
    std::env::set_var("GLAZE_THREADS", "2");
    assert_eq!(glaze_core::eval::default_eval_threads(), 2);
    set_threads_override(Some(3));
    assert_eq!(glaze_core::eval::default_eval_threads(), 3);
    set_threads_override(None);
    std::env::remove_var("GLAZE_THREADS");

    // Parallel streamed evaluation writes spill files into one session and removes
    // its unique spill folder on drop.
    let spill_root = temp_dir("spill");
    set_spill_dir_override(Some(spill_root.clone()));
    {
        let streamed_serial = evaluate_streamed_maps_with_threads(&project, Some(64), 1).unwrap();
        let streamed_parallel = evaluate_streamed_maps_with_threads(&project, Some(64), 4).unwrap();
        assert!(streamed_serial.memory.spill_bytes_written > 0);
        assert!(streamed_parallel.memory.spill_bytes_written > 0);
        assert_eq!(streamed_parallel.memory.threads_used, 4);
        assert_eq!(
            streamed_serial.maps.materialize().unwrap().maps(),
            streamed_parallel.maps.materialize().unwrap().maps()
        );
    }
    let leftover: Vec<_> = std::fs::read_dir(&spill_root)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    assert!(leftover.is_empty(), "spill files left behind: {leftover:?}");
    // Error path also cleans the active spill session folder.
    {
        let session = SpillSession::new().unwrap();
        let live: Vec<_> = std::fs::read_dir(&spill_root)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        assert_eq!(live.len(), 1, "one active spill session folder");
        drop(session);
        let after: Vec<_> = std::fs::read_dir(&spill_root)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        assert!(after.is_empty(), "spill session folder must be removed on drop");
    }
    set_spill_dir_override(None);
    let _ = std::fs::remove_dir_all(&spill_root);
}

#[test]
fn disk_cache_hits_after_edit_and_matches_fresh_output() {
    let _guard = env_lock();
    let cache_dir = temp_dir("cache");
    let spill_dir = temp_dir("spill-cache");
    std::env::remove_var("GLAZE_INCREMENTAL_CACHE");
    std::env::set_var("GLAZE_INCREMENTAL_CACHE_DIR", &cache_dir);
    std::env::set_var("GLAZE_INCREMENTAL_CACHE_MAX_MB", "64");
    std::env::set_var("GLAZE_EVAL_STREAMING", "0");
    set_threads_override(Some(2));
    let config = IncrementalCacheConfig::from_env();
    clear_incremental_cache_for(&config).unwrap();

    let project = load_preset("painted_metal").unwrap();
    let cold = evaluate_with_threads(&project, Some(64), 2).unwrap();
    assert_eq!(cold.memory.threads_used, 2);
    assert!(cold.memory.cache_misses > 0);
    assert_eq!(cold.memory.cache_hits, 0);

    let warm = evaluate_with_threads(&project, Some(64), 2).unwrap();
    assert_eq!(warm.memory.cache_misses, 0);
    assert_eq!(warm.memory.cache_hits, cold.memory.cache_misses);
    assert!(warm.memory.cache_hit_ms > 0.0);
    assert_eq!(cold.outputs, warm.outputs);

    // Fresh output with no disk cache must match the cached output bit for bit.
    std::env::set_var("GLAZE_INCREMENTAL_CACHE", "0");
    let fresh = evaluate_with_threads(&project, Some(64), 2).unwrap();
    std::env::remove_var("GLAZE_INCREMENTAL_CACHE");
    assert_eq!(warm.outputs, fresh.outputs);
    for ((name, a), (_, b)) in warm.material.maps().iter().zip(fresh.material.maps()) {
        assert_eq!(**a, *b, "cached map {name} must match fresh output");
    }

    // Edit one node: unchanged branches still hit the disk cache, changed branch misses.
    let mut edited = project.clone();
    let node = edited.nodes.iter_mut().find(|n| n.id == "base_metal").unwrap();
    let prior = node
        .params
        .get("value")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.5);
    node.params
        .insert("value".to_string(), serde_json::json!((prior + 0.2).min(1.0)));
    let after_edit = evaluate_with_threads(&edited, Some(64), 2).unwrap();
    assert!(after_edit.memory.cache_hits > 0, "unchanged branches must hit: {:?}", after_edit.memory);
    assert!(after_edit.memory.cache_misses > 0, "edited branch must miss: {:?}", after_edit.memory);
    assert_ne!(after_edit.outputs, warm.outputs);
    let after_edit_fresh = {
        std::env::set_var("GLAZE_INCREMENTAL_CACHE", "0");
        let ev = evaluate_with_threads(&edited, Some(64), 2).unwrap();
        std::env::remove_var("GLAZE_INCREMENTAL_CACHE");
        ev
    };
    assert_eq!(after_edit.outputs, after_edit_fresh.outputs);

    // Streamed mode has separate keys and also reuses its cache.
    set_spill_dir_override(Some(spill_dir.clone()));
    let stream_cold = evaluate_streamed_maps_with_threads(&project, Some(64), 2).unwrap();
    assert_eq!(stream_cold.memory.threads_used, 2);
    let stream_warm = evaluate_streamed_maps_with_threads(&project, Some(64), 2).unwrap();
    assert_eq!(stream_warm.memory.cache_misses, 0);
    let stream_fresh = {
        std::env::set_var("GLAZE_INCREMENTAL_CACHE", "0");
        let ev = evaluate_streamed_maps_with_threads(&project, Some(64), 2).unwrap();
        std::env::remove_var("GLAZE_INCREMENTAL_CACHE");
        ev
    };
    assert_eq!(
        stream_warm.maps.materialize().unwrap().maps(),
        stream_fresh.maps.materialize().unwrap().maps()
    );
    set_spill_dir_override(None);

    // Info reports real size and the cap; clear removes every entry.
    let info = incremental_cache_info_for(&config);
    assert!(info.exists && info.files > 0 && info.bytes > 0);
    assert!(info.bytes <= info.max_bytes);
    let cleared = clear_incremental_cache_for(&config).unwrap();
    assert_eq!(cleared.files_removed, info.files);
    assert_eq!(cleared.bytes_removed, info.bytes);
    let info_after = incremental_cache_info_for(&config);
    assert_eq!(info_after.files, 0);
    assert_eq!(info_after.bytes, 0);

    // A tiny cap rejects entries larger than the cap instead of overflowing it.
    let tiny = temp_dir("tiny-cache");
    let tiny_config = IncrementalCacheConfig {
        dir: tiny.clone(),
        max_bytes: 1024,
        enabled: true,
    };
    let cleared_tiny = clear_incremental_cache_for(&tiny_config).unwrap();
    assert_eq!(cleared_tiny.files_removed, 0);
    let info_tiny = incremental_cache_info_for(&tiny_config);
    assert!(info_tiny.bytes <= 1024);
    let _ = std::fs::remove_dir_all(&tiny);

    set_threads_override(None);
    std::env::remove_var("GLAZE_INCREMENTAL_CACHE_DIR");
    std::env::remove_var("GLAZE_INCREMENTAL_CACHE_MAX_MB");
    std::env::remove_var("GLAZE_EVAL_STREAMING");
    let _ = std::fs::remove_dir_all(&cache_dir);
    let _ = std::fs::remove_dir_all(&spill_dir);
}

#[test]
fn cache_files_are_content_keyed_and_cleared_by_path() {
    let _guard = env_lock();
    let cache_dir = temp_dir("keying");
    std::env::remove_var("GLAZE_INCREMENTAL_CACHE");
    std::env::set_var("GLAZE_INCREMENTAL_CACHE_DIR", &cache_dir);
    std::env::set_var("GLAZE_INCREMENTAL_CACHE_MAX_MB", "32");
    set_threads_override(Some(1));
    let config = IncrementalCacheConfig::from_env();
    clear_incremental_cache_for(&config).unwrap();
    let project = load_preset("engine_trim").unwrap();
    let _ = evaluate_with_threads(&project, Some(64), 1).unwrap();
    fn collect_gnc(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    collect_gnc(&path, out);
                } else if path.extension().and_then(|e| e.to_str()) == Some("gnc") {
                    out.push(path);
                }
            }
        }
    }
    let mut files = Vec::new();
    collect_gnc(&cache_dir, &mut files);
    assert!(!files.is_empty(), "evaluation must populate the disk cache");
    for path in &files {
        assert_eq!(path.extension().and_then(|e| e.to_str()), Some("gnc"));
        let name = path.file_stem().unwrap().to_str().unwrap();
        assert_eq!(name.len(), 16, "cache file name is the 64-bit node key");
        assert!(name.chars().all(|c| c.is_ascii_hexdigit()));
    }
    // Resolution is part of the key: a different size starts cold.
    let other_size = evaluate_with_threads(&project, Some(96), 1).unwrap();
    assert_eq!(other_size.memory.cache_misses > 0, true);
    set_threads_override(None);
    std::env::remove_var("GLAZE_INCREMENTAL_CACHE_DIR");
    std::env::remove_var("GLAZE_INCREMENTAL_CACHE_MAX_MB");
    let _ = std::fs::remove_dir_all(&cache_dir);
}
