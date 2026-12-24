//! v3.0.0 CLI checks: --threads and GLAZE_THREADS, eval JSON cache reporting,
//! cache info/clear, and threads/cache fields in batch and queue reports.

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
        "glaze-v300-cli-{tag}-{}-{}",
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
fn run_env(args: &[String], envs: &[(&str, &str)]) -> (bool, String, String) {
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
fn eval_threads_env_cache_json_and_cache_commands() {
    let dir = temp_dir("eval");
    let cache = dir.join("inc-cache");
    let cache_s = cache.to_string_lossy().to_string();
    let envs = [("GLAZE_INCREMENTAL_CACHE_DIR", cache_s.as_str())];

    let args: Vec<String> = [
        "eval",
        "examples/materials/painted_metal.glaze",
        "--size",
        "64",
        "--threads",
        "2",
        "--json",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let (ok, out, err) = run_env(&args, &envs);
    assert!(ok, "eval failed: {err}");
    let cold: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(cold["memory"]["threads_used"], 2, "{cold}");
    assert!(cold["memory"]["cache_misses"].as_u64().unwrap() > 0, "{cold}");
    assert_eq!(cold["memory"]["cache_hits"], 0, "{cold}");
    assert!(cold["memory"]["cache_store_ms"].as_f64().unwrap() >= 0.0);
    assert_eq!(cold["passes"][0]["threads_used"], 2, "{cold}");

    // GLAZE_THREADS supplies the count when --threads is absent; the warm run hits disk.
    let args: Vec<String> = [
        "eval",
        "examples/materials/painted_metal.glaze",
        "--size",
        "64",
        "--json",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let (ok, out, err) = run_env(
        &args,
        &[
            ("GLAZE_INCREMENTAL_CACHE_DIR", cache_s.as_str()),
            ("GLAZE_THREADS", "3"),
        ],
    );
    assert!(ok, "warm eval failed: {err}");
    let warm: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(warm["memory"]["threads_used"], 3, "{warm}");
    assert!(warm["memory"]["cache_hits"].as_u64().unwrap() > 0, "{warm}");
    assert_eq!(warm["memory"]["cache_misses"], 0, "{warm}");
    assert!(warm["passes"][0]["cache_hits"].as_u64().unwrap() > 0, "{warm}");

    // --threads wins over GLAZE_THREADS; invalid values fail with usage error.
    let args: Vec<String> = [
        "eval",
        "examples/materials/painted_metal.glaze",
        "--size",
        "64",
        "--threads",
        "1",
        "--json",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let (ok, out, err) = run_env(
        &args,
        &[
            ("GLAZE_INCREMENTAL_CACHE_DIR", cache_s.as_str()),
            ("GLAZE_THREADS", "3"),
        ],
    );
    assert!(ok, "single-thread eval failed: {err}");
    let single: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(single["memory"]["threads_used"], 1, "{single}");
    assert_eq!(single["memory"]["cache_misses"], 0, "{single}");
    let (ok, _out, err) = run_env(
        &["--threads".to_string(), "0".to_string(), "eval".to_string(), "examples/materials/painted_metal.glaze".to_string()],
        &envs,
    );
    assert!(!ok, "threads 0 must fail");
    assert!(err.contains("--threads"), "{err}");

    // Cache info shows real entries and cap; clear removes the entries.
    let args: Vec<String> = ["cache", "info", "--json"].iter().map(|s| s.to_string()).collect();
    let (ok, out, err) = run_env(&args, &envs);
    assert!(ok, "cache info failed: {err}");
    let info: Value = serde_json::from_str(&out).unwrap();
    assert!(info["incremental"]["files"].as_u64().unwrap() > 0, "{info}");
    assert!(info["incremental"]["bytes"].as_u64().unwrap() > 0, "{info}");
    assert_eq!(info["incremental"]["max_mb"], 1024, "{info}");
    let args: Vec<String> = ["cache", "clear", "--json"].iter().map(|s| s.to_string()).collect();
    let (ok, out, err) = run_env(&args, &envs);
    assert!(ok, "cache clear failed: {err}");
    let cleared: Value = serde_json::from_str(&out).unwrap();
    assert!(cleared["incremental"]["files_removed"].as_u64().unwrap() > 0, "{cleared}");
    let (ok, out, err) = run_env(
        &["cache".to_string(), "info".to_string(), "--json".to_string()],
        &envs,
    );
    assert!(ok, "cache info after clear failed: {err}");
    let info2: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(info2["incremental"]["files"], 0, "{info2}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn batch_and_queue_reports_carry_threads_and_cache_reuse() {
    let dir = temp_dir("reports");
    let cache = dir.join("inc-cache");
    let cache_s = cache.to_string_lossy().to_string();
    let project = root().join("examples/materials/painted_metal.glaze");
    let manifest = dir.join("jobs.json");
    std::fs::write(
        &manifest,
        serde_json::to_string_pretty(&serde_json::json!({
            "jobs": [{
                "id": "cache_job",
                "project": project.display().to_string(),
                "out": dir.join("out").display().to_string(),
                "target": "generic",
                "format": "png8",
                "size": 64,
                "maps": ["basecolor", "normal"]
            }]
        }))
        .unwrap(),
    )
    .unwrap();
    let logs = dir.join("logs");
    let run_batch = || -> Value {
        let args: Vec<String> = [
            "batch".to_string(),
            "run".to_string(),
            manifest.display().to_string(),
            "--threads".to_string(),
            "2".to_string(),
            "--logs".to_string(),
            logs.display().to_string(),
        ]
        .to_vec();
        let (ok, out, err) = run_env(&args, &[("GLAZE_INCREMENTAL_CACHE_DIR", cache_s.as_str())]);
        assert!(ok, "batch run failed: {err}\n{out}");
        let report_path = manifest.parent().unwrap().join("batch-report.json");
        serde_json::from_str(&std::fs::read_to_string(report_path).unwrap()).unwrap()
    };
    let cold = run_batch();
    let m = &cold["jobs"][0]["memory"];
    assert_eq!(m["threads_used"], 2, "{cold}");
    assert!(m["cache_misses"].as_u64().unwrap() > 0, "{cold}");
    let warm = run_batch();
    let m = &warm["jobs"][0]["memory"];
    assert_eq!(m["threads_used"], 2, "{warm}");
    assert!(m["cache_hits"].as_u64().unwrap() > 0, "{warm}");
    assert_eq!(m["cache_misses"], 0, "{warm}");
    assert!(m["cache_hit_ms"].as_f64().unwrap() >= 0.0, "{warm}");

    // Queue runs sequentially, so each job uses the configured thread pool.
    let queue = dir.join("queue.json");
    std::fs::write(
        &queue,
        serde_json::to_string_pretty(&serde_json::json!({
            "format": "glaze-queue",
            "version": 1,
            "jobs": [{
                "id": "cache_queue_job",
                "document": project.display().to_string(),
                "out": dir.join("qout").display().to_string(),
                "target": "generic",
                "format": "png8",
                "size": 80,
                "maps": ["basecolor"]
            }]
        }))
        .unwrap(),
    )
    .unwrap();
    let qlog = dir.join("qlogs");
    let run_queue = || -> Value {
        let args: Vec<String> = [
            "queue".to_string(),
            "run".to_string(),
            queue.display().to_string(),
            "--threads".to_string(),
            "2".to_string(),
            "--queue-log-dir".to_string(),
            qlog.display().to_string(),
            "--json".to_string(),
        ]
        .to_vec();
        let (ok, out, err) = run_env(&args, &[("GLAZE_INCREMENTAL_CACHE_DIR", cache_s.as_str())]);
        assert!(ok, "queue run failed: {err}\n{out}");
        let state = dir.join("queue.state.json");
        serde_json::from_str(&std::fs::read_to_string(state).unwrap()).unwrap()
    };
    let qcold = run_queue();
    let m = &qcold["jobs"][0]["memory"];
    assert_eq!(m["threads_used"], 2, "{qcold}");
    assert!(m["cache_misses"].as_u64().unwrap() > 0, "{qcold}");
    let qwarm = run_queue();
    let m = &qwarm["jobs"][0]["memory"];
    assert_eq!(m["threads_used"], 2, "{qwarm}");
    assert!(m["cache_hits"].as_u64().unwrap() > 0, "{qwarm}");
    assert_eq!(m["cache_misses"], 0, "{qwarm}");
    let _ = std::fs::remove_dir_all(&dir);
}
