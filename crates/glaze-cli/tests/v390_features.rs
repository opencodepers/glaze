//! v3.9.0 CLI tests: `glaze profile` report, stable reruns, map selection and errors.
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
        "glaze-v390-cli-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
fn run(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(bin())
        .current_dir(root())
        .env("GLAZE_INCREMENTAL_CACHE", "0")
        .args(args)
        .output()
        .expect("spawn glaze");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}
fn strip_timings(mut v: Value) -> Value {
    fn strip(v: &mut Value) {
        match v {
            Value::Object(map) => {
                for key in [
                    "graph_total_ms",
                    "node_total_ms",
                    "parallel_share_percent",
                    "cache_hit_ms",
                    "cache_store_ms",
                    "time_ms",
                    "share_percent",
                    "suggestion",
                    "suggestions",
                    "hotspots",
                ] {
                    map.remove(key);
                }
                for value in map.values_mut() {
                    strip(value);
                }
            }
            Value::Array(items) => {
                for item in items {
                    strip(item);
                }
            }
            _ => {}
        }
    }
    strip(&mut v);
    v
}

#[test]
fn cli_profile_emits_a_stable_report_and_keeps_the_project_untouched() {
    let dir = temp_dir("stable");
    let file = dir.join("painted.glaze");
    std::fs::copy(
        root().join("examples/materials/painted_metal.glaze"),
        &file,
    )
    .unwrap();
    let before = std::fs::read(&file).unwrap();
    let path = file.to_string_lossy().to_string();
    let (ok, stdout, stderr) = run(&[
        "--threads", "1", "profile", &path, "--size", "64", "--top", "3", "--json",
    ]);
    assert!(ok, "glaze profile failed: {stdout} {stderr}");
    let report: Value = serde_json::from_str(&stdout).expect("valid JSON profile report");
    assert_eq!(report["path"], path);
    assert_eq!(report["project"], "Painted Metal");
    assert_eq!(report["resolution"], 64);
    assert_eq!(report["threads"], 1);
    assert_eq!(report["parallel_share_percent"], 0.0);
    assert_eq!(report["parallel_waves"], 0);
    assert_eq!(report["max_parallelism"], 1);
    assert!(report["graph_total_ms"].as_f64().unwrap() > 0.0);
    assert!(report["node_total_ms"].as_f64().unwrap() > 0.0);
    let nodes = report["nodes"].as_array().unwrap();
    assert_eq!(report["total_nodes"].as_u64().unwrap() as usize, nodes.len());
    assert_eq!(report["evaluated_nodes"].as_u64().unwrap() as usize, nodes.len());
    assert_eq!(report["cached_nodes"], 0);
    assert_eq!(report["cache_hits"], 0);
    for (i, node) in nodes.iter().enumerate() {
        assert_eq!(node["order"].as_u64().unwrap() as usize, i);
        assert!(node["time_ms"].as_f64().unwrap() >= 0.0);
        assert_eq!(node["evaluated"], true);
        assert_eq!(node["cached"], false);
        assert!(node["inputs"].is_array());
    }
    let hotspots = report["hotspots"].as_array().unwrap();
    assert_eq!(hotspots.len(), 3);
    let suggestions = report["suggestions"].as_array().unwrap();
    assert_eq!(suggestions.len(), 3);
    for (i, h) in hotspots.iter().enumerate() {
        assert_eq!(h["rank"].as_u64().unwrap() as usize, i + 1);
        assert!(h["suggestion"].as_str().unwrap().len() > 10);
        assert!(h["time_ms"].as_f64().unwrap() >= 0.0);
    }
    let maps = report["map_hashes"].as_array().unwrap();
    assert_eq!(maps.len(), 7);
    assert!(maps.iter().all(|m| m["sha256"].as_str().unwrap().len() == 64));

    // Rerun: identical apart from measured timings.
    let (ok, stdout2, stderr2) = run(&[
        "--threads", "1", "profile", &path, "--size", "64", "--top", "3", "--json",
    ]);
    assert!(ok, "second profile failed: {stdout2} {stderr2}");
    let report2: Value = serde_json::from_str(&stdout2).unwrap();
    assert_eq!(strip_timings(report.clone()), strip_timings(report2.clone()));
    assert_eq!(
        report["map_hashes"], report2["map_hashes"],
        "map hashes are stable across profiled runs"
    );

    // Human-readable mode names the graph, hotspots and table.
    let (ok, text, stderr) = run(&["profile", &path, "--size", "64", "--top", "2"]);
    assert!(ok, "human profile failed: {text} {stderr}");
    assert!(text.contains("Painted Metal"), "{text}");
    assert!(text.contains("graph total"), "{text}");
    assert!(text.contains("Hotspots:"), "{text}");
    assert!(text.contains("Nodes (deterministic order):"), "{text}");
    assert!(text.contains("map basecolor"), "{text}");

    assert_eq!(std::fs::read(&file).unwrap(), before, "profile never writes the project");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_profile_selects_maps_and_refuses_unknown_maps() {
    let file = root().join("examples/materials/layered_stone_wall.glaze");
    let path = file.to_string_lossy().to_string();
    let (ok, stdout, stderr) = run(&[
        "profile", &path, "--size", "64", "--map", "height,normal", "--top", "2", "--json",
    ]);
    assert!(ok, "profile --map failed: {stdout} {stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    let maps = report["map_hashes"].as_array().unwrap();
    assert_eq!(maps.len(), 2);
    assert_eq!(maps[0]["map"], "height");
    assert_eq!(maps[1]["map"], "normal");
    assert_eq!(report["hotspots"].as_array().unwrap().len(), 2);
    assert!(report["threads"].as_u64().unwrap() >= 1);

    let (ok, stdout, stderr) = run(&["profile", &path, "--map", "not_a_map"]);
    assert!(!ok, "unknown map must fail: {stdout} {stderr}");
    assert!(format!("{stdout}{stderr}").contains("unknown map"), "{stdout}{stderr}");

    let (ok, stdout, stderr) = run(&["profile", &path, "--map", "packed"]);
    assert!(!ok, "missing packed map must fail: {stdout} {stderr}");
    assert!(
        format!("{stdout}{stderr}").contains("not produced"),
        "{stdout}{stderr}"
    );
}
