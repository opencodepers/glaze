//! v3.1.0 CLI checks: project cache namespaces, cache list/prune/clear --project,
//! and the shared cache across eval and batch.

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
        "glaze-v310-cli-{tag}-{}-{}",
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
fn run(args: &[&str], envs: &[(&str, &str)]) -> (bool, Value, String, String) {
    let mut cmd = Command::new(bin());
    cmd.current_dir(root()).args(args);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let out = cmd.output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    let json = serde_json::from_str(&stdout).unwrap_or(Value::Null);
    (out.status.success(), json, stdout, stderr)
}

#[test]
fn cache_namespaces_list_prune_clear_by_project_and_shared_batch_cache() {
    let dir = temp_dir("cache");
    let cache = dir.join("inc-cache");
    let cache_s = cache.to_string_lossy().to_string();
    let envs = [("GLAZE_INCREMENTAL_CACHE_DIR", cache_s.as_str())];

    let (ok, _j, _o, err) = run(
        &["eval", "examples/materials/painted_metal.glaze", "--size", "64", "--device", "cpu", "--json"],
        &envs,
    );
    assert!(ok, "painted eval failed: {err}");
    let (ok, _j, _o, err) = run(
        &["eval", "examples/materials/engine_trim.glaze", "--size", "64", "--device", "cpu", "--json"],
        &envs,
    );
    assert!(ok, "engine eval failed: {err}");

    let (ok, list, _o, err) = run(&["cache", "list", "--json"], &envs);
    assert!(ok, "cache list failed: {err}");
    let namespaces = list["namespaces"].as_array().unwrap();
    assert_eq!(namespaces.len(), 2, "{list}");
    assert!(namespaces.iter().any(|n| n["project"].as_str().unwrap().contains("Painted")), "{list}");
    assert!(namespaces.iter().any(|n| n["project"].as_str().unwrap().contains("Engine")), "{list}");
    for ns in namespaces {
        assert!(ns["files"].as_u64().unwrap() > 0, "{ns}");
        assert!(ns["bytes"].as_u64().unwrap() > 0, "{ns}");
        assert!(ns["hit_rate"].as_f64().is_some(), "{ns}");
        assert!(ns["last_used"].as_str().unwrap().ends_with("UTC"), "{ns}");
    }
    let painted_project = namespaces
        .iter()
        .find(|n| n["project"].as_str().unwrap().contains("Painted"))
        .unwrap()["project"]
        .as_str()
        .unwrap()
        .to_string();
    let engine_project = namespaces
        .iter()
        .find(|n| n["project"].as_str().unwrap().contains("Engine"))
        .unwrap()["project"]
        .as_str()
        .unwrap()
        .to_string();
    let painted_files = namespaces
        .iter()
        .find(|n| n["project"].as_str().unwrap().contains("Painted"))
        .unwrap()["files"]
        .as_u64()
        .unwrap();
    let engine_files = namespaces
        .iter()
        .find(|n| n["project"].as_str().unwrap().contains("Engine"))
        .unwrap()["files"]
        .as_u64()
        .unwrap();

    // Prune one project; the other namespace keeps every entry.
    let (ok, prune, _o, err) = run(&["cache", "prune", "--project", &painted_project, "--json"], &envs);
    assert!(ok, "cache prune failed: {err}");
    assert!(prune["files_removed"].as_u64().unwrap() >= 1, "{prune}");
    let (ok, after_prune, _o, _e) = run(&["cache", "list", "--json"], &envs);
    assert!(ok);
    let engine_after = after_prune["namespaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["project"].as_str() == Some(engine_project.as_str()))
        .unwrap();
    assert_eq!(engine_after["files"].as_u64().unwrap(), engine_files);

    // Clear one project; the other stays populated.
    let (ok, cleared, _o, err) = run(&["cache", "clear", "--project", &painted_project, "--json"], &envs);
    assert!(ok, "cache clear --project failed: {err}");
    assert!(cleared["files_removed"].as_u64().unwrap() > 0, "{cleared}");
    assert_eq!(cleared["project"], painted_project, "{cleared}");
    let (ok, after_clear, _o, _e) = run(&["cache", "list", "--json"], &envs);
    assert!(ok);
    let ns_after = after_clear["namespaces"].as_array().unwrap();
    assert_eq!(ns_after.len(), 1, "{after_clear}");
    assert_eq!(ns_after[0]["project"], engine_project);
    assert_eq!(ns_after[0]["files"].as_u64().unwrap(), engine_files);

    // Batch writes into the same project namespace and hits the existing entries.
    let manifest = dir.join("jobs.json");
    std::fs::write(
        &manifest,
        serde_json::to_string_pretty(&serde_json::json!({
            "jobs": [{
                "id": "ns_job",
                "project": root().join("examples/materials/engine_trim.glaze").display().to_string(),
                "out": dir.join("out").display().to_string(),
                "target": "generic",
                "format": "png8",
                "size": 64,
                "maps": ["basecolor"]
            }]
        }))
        .unwrap(),
    )
    .unwrap();
    let manifest_s = manifest.to_string_lossy().to_string();
    let log_s = dir.join("logs").to_string_lossy().to_string();
    let (ok, _b, _o, err) = run(
        &["batch", "run", &manifest_s, "--jobs", "1", "--logs", &log_s],
        &envs,
    );
    assert!(ok, "batch failed: {err}");
    let report_path = manifest.parent().unwrap().join("batch-report.json");
    let batch: Value =
        serde_json::from_str(&std::fs::read_to_string(&report_path).unwrap()).unwrap();
    assert!(batch["jobs"][0]["memory"]["cache_hits"].as_u64().unwrap_or(0) > 0, "{batch}");

    // Unknown project name is a usage error.
    let (ok, _j, _o, err) = run(&["cache", "clear", "--project", "no-such-project", "--json"], &envs);
    assert!(!ok && err.contains("no cache namespace"), "{err}");

    let (ok, cleared_all, _o, err) = run(&["cache", "clear", "--json"], &envs);
    assert!(ok, "cache clear all failed: {err}");
    assert!(cleared_all["incremental"]["files_removed"].as_u64().unwrap() > 0, "{cleared_all}");
    let (ok, final_list, _o, _e) = run(&["cache", "list", "--json"], &envs);
    assert!(ok);
    assert_eq!(final_list["namespaces"].as_array().unwrap().len(), 0, "{final_list}");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = painted_files;
}
