//! v2.8.0 CLI tests: streamed map output and the on-disk image decode cache
//! (glaze cache info|clear, measured hit/miss counters in eval JSON).

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_glaze")
}
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v280-cli-{tag}-{}-{}",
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
fn run_env(args: &[&str], envs: &[(&str, &str)]) -> (bool, String, String) {
    let mut cmd = Command::new(bin());
    cmd.current_dir(root()).args(args);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let out = cmd.output().unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

#[test]
fn render_streamed_maps_match_standard_bytes_and_report_streamed_rows() {
    let dir = temp_dir("render");
    let a = dir.join("a");
    let b = dir.join("b");
    let (ok, out_a, err_a) = run_env(
        &[
            "render",
            "examples/materials/laminated_floor.glaze",
            "--size",
            "128",
            "--no-previews",
            "--out",
            a.to_str().unwrap(),
        ],
        &[("GLAZE_EVAL_STREAMING", "0")],
    );
    assert!(ok, "standard render failed: {err_a}");
    let (ok, out_b, err_b) = run_env(
        &[
            "render",
            "examples/materials/laminated_floor.glaze",
            "--size",
            "128",
            "--no-previews",
            "--out",
            b.to_str().unwrap(),
        ],
        &[("GLAZE_EVAL_STREAMING", "1")],
    );
    assert!(ok, "streamed render failed: {err_b}");
    assert!(out_b.contains("Memory: streaming+tiled mode:"), "{out_b}");
    assert!(
        out_b.contains("final maps encoded from streamed rows"),
        "{out_b}"
    );
    assert!(out_b.contains("peak process RSS"), "{out_b}");
    assert!(out_a.contains("final maps"), "{out_a}");
    for name in [
        "basecolor.png",
        "height.png",
        "normal.png",
        "roughness.png",
        "metallic.png",
        "ao.png",
        "orm.png",
        "preview_tiled.png",
        "manifest.json",
    ] {
        let fa = std::fs::read(a.join(name)).unwrap();
        let fb = std::fs::read(b.join(name)).unwrap();
        assert_eq!(fa, fb, "{name} differs between standard and streamed render");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cache_info_clear_and_eval_disk_cache_hit_miss_timings() {
    let dir = temp_dir("cache");
    let cache = dir.join("image-cache");
    let cache_s = cache.to_str().unwrap();
    let incremental = dir.join("incremental-nodes");
    let incremental_s = incremental.to_str().unwrap();
    let project = "examples/materials/v260_image_relative.glaze";
    // This test covers the image decode cache in isolation; keep the v3.0.0
    // incremental node cache off and pointed at a private folder so a
    // namespace-wide clear cannot touch the cache other tests are using.
    let env = [
        ("GLAZE_IMAGE_CACHE_DIR", cache_s),
        ("GLAZE_INCREMENTAL_CACHE", "0"),
        ("GLAZE_INCREMENTAL_CACHE_DIR", incremental_s),
    ];

    let (ok, stdout, stderr) = run_env(&["cache", "info", "--json"], &env);
    assert!(ok, "cache info failed: {stderr}");
    let info: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(info["files"].as_u64(), Some(0));
    assert_eq!(info["dir"].as_str(), Some(cache_s));
    assert!(info["max_bytes"].as_u64().unwrap() > 0);

    // First evaluation: cold cache -> one decode miss, JSON reports timings.
    let (ok, stdout, stderr) = run_env(&["eval", project, "--size", "64", "--json"], &env);
    assert!(ok, "cold eval failed: {stderr}");
    let cold: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(cold["image_disk_cache"]["misses"].as_u64(), Some(1));
    assert_eq!(cold["image_disk_cache"]["hits"].as_u64(), Some(0));
    assert!(cold["image_disk_cache"]["miss_ms"].as_f64().unwrap() > 0.0);
    assert_eq!(cold["passes"][0]["image_decodes"].as_u64(), Some(1));
    assert_eq!(cold["passes"][0]["image_cache_hits"].as_u64(), Some(0));

    // Cache now has one entry with a real size.
    let (ok, stdout, stderr) = run_env(&["cache", "info", "--json"], &env);
    assert!(ok, "cache info failed: {stderr}");
    let info: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(info["files"].as_u64(), Some(1));
    assert!(info["bytes"].as_u64().unwrap() > 0);

    // Second evaluation: warm cache -> disk hit, no decode miss, faster hit timing.
    let (ok, stdout, stderr) = run_env(&["eval", project, "--size", "64", "--json"], &env);
    assert!(ok, "warm eval failed: {stderr}");
    let warm: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(warm["image_disk_cache"]["hits"].as_u64(), Some(1));
    assert_eq!(warm["image_disk_cache"]["misses"].as_u64(), Some(0));
    assert!(warm["image_disk_cache"]["hit_ms"].as_f64().unwrap() > 0.0);

    // Human-readable cache info mentions entries, size and cap.
    let (ok, stdout, stderr) = run_env(&["cache", "info"], &env);
    assert!(ok, "cache info failed: {stderr}");
    assert!(stdout.contains("Image decode cache:"), "{stdout}");
    assert!(stdout.contains("entries: 1"), "{stdout}");

    // Clear removes the entry; the next eval misses again.
    let (ok, stdout, stderr) = run_env(&["cache", "clear", "--json"], &env);
    assert!(ok, "cache clear failed: {stderr}");
    let cleared: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(cleared["files_removed"].as_u64(), Some(1));
    assert!(cleared["bytes_removed"].as_u64().unwrap() > 0);
    let (ok, stdout, _) = run_env(&["cache", "info", "--json"], &env);
    assert!(ok);
    let info: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(info["files"].as_u64(), Some(0));
    assert_eq!(info["bytes"].as_u64(), Some(0));

    // Read-only / disabled cap: GLAZE_IMAGE_CACHE_MAX_MB=0 disables the disk cache.
    let (ok, stdout, stderr) = run_env(
        &["eval", project, "--size", "64", "--json"],
        &[
            ("GLAZE_IMAGE_CACHE_DIR", dir.join("off").to_str().unwrap()),
            ("GLAZE_IMAGE_CACHE_MAX_MB", "0"),
        ],
    );
    assert!(ok, "disabled cache eval failed: {stderr}");
    let off: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(off["image_disk_cache"]["misses"].as_u64(), Some(0));
    assert_eq!(off["image_disk_cache"]["hits"].as_u64(), Some(0));
    assert!(!dir.join("off").exists());
    let _ = std::fs::remove_dir_all(&dir);
}
