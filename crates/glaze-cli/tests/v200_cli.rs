//! v2.0.0 CLI end-to-end tests: `glaze packs ...` and `glaze queue ...`.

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
    let dir = std::env::temp_dir().join(format!("glaze-v200-cli-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(bin())
        .args(args)
        .output()
        .expect("spawn glaze");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn packs_cli_installs_lists_toggles_removes_and_rejects_bad_packs() {
    let lib = temp_dir("lib");
    let lib_s = lib.to_str().unwrap();
    let studio = root().join("examples/packs/studio");
    let studio_s = studio.to_str().unwrap();

    let (ok, out, err) = run(&["packs", "install", studio_s, "--library", lib_s, "--json"]);
    assert!(ok, "stdout={out} stderr={err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["pack"]["id"], "studio");
    assert_eq!(v["pack"]["enabled"], true);
    assert_eq!(v["pack"]["plugins"][0]["id"], "studio_tiles");

    let (ok, out, err) = run(&["packs", "list", "--library", lib_s]);
    assert!(ok, "stdout={out} stderr={err}");
    assert!(out.contains("studio"), "{out}");
    assert!(out.contains("[enabled]"), "{out}");
    assert!(out.contains("studio_tiles"), "{out}");

    let (ok, out, err) = run(&["packs", "disable", "studio", "--library", lib_s, "--json"]);
    assert!(ok, "stdout={out} stderr={err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["enabled"], false);
    let (_, out, _) = run(&["packs", "list", "--library", lib_s, "--json"]);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["packs"][0]["enabled"], false);

    let (ok, _, err) = run(&["packs", "enable", "studio", "--library", lib_s]);
    assert!(ok, "{err}");
    let (_, out, _) = run(&["packs", "list", "--library", lib_s, "--json"]);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["packs"][0]["enabled"], true);

    // Bad pack: install fails, exits non-zero, lists nothing new and keeps studio.
    let bad = temp_dir("bad");
    std::fs::write(
        bad.join("pack.json"),
        "{ \"format\": \"glaze-pack\", \"version\": 2 }",
    )
    .unwrap();
    let (ok, out, err) = run(&[
        "packs",
        "install",
        bad.to_str().unwrap(),
        "--library",
        lib_s,
    ]);
    assert!(!ok, "bad pack must fail: {out} {err}");
    assert!(!err.trim().is_empty() || !out.trim().is_empty());
    let (_, out, _) = run(&["packs", "list", "--library", lib_s, "--json"]);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["packs"].as_array().unwrap().len(), 1);

    let (ok, _, err) = run(&["packs", "remove", "studio", "--library", lib_s]);
    assert!(ok, "{err}");
    let (_, out, _) = run(&["packs", "list", "--library", lib_s, "--json"]);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert!(v["packs"].as_array().unwrap().is_empty());
    let (ok, _, _) = run(&["packs", "remove", "studio", "--library", lib_s]);
    assert!(!ok, "removing a missing pack fails");
}

#[test]
fn queue_cli_runs_status_resumes_and_reports_progress() {
    let dir = temp_dir("queue");
    let docs = dir.join("docs");
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::copy(
        root().join("examples/materials/marble.glaze"),
        docs.join("marble.glaze"),
    )
    .unwrap();
    let queue_path = dir.join("jobs.json");
    std::fs::write(
        &queue_path,
        r#"{
          "format": "glaze-queue",
          "version": 1,
          "jobs": [
            {"id": "a", "document": "docs/marble.glaze", "out": "out/a", "target": "generic", "format": "png8", "size": 64, "maps": ["basecolor"]},
            {"id": "b", "document": "docs/marble.glaze", "out": "out/b", "target": "generic", "format": "png8", "size": 64, "maps": ["normal"]}
          ]
        }"#,
    )
    .unwrap();
    let q = queue_path.to_str().unwrap();

    let (ok, out, err) = run(&["queue", "run", q, "--progress", "--json"]);
    assert!(ok, "stdout={out} stderr={err}");
    assert!(
        err.contains("start 1/2") && err.contains("done 2/2"),
        "progress on stderr: {err}"
    );
    let v: Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("json: {e}\n{out}"));
    assert_eq!(v["ok"], 2);
    assert_eq!(v["failed"], 0);
    assert_eq!(v["total_jobs"], 2);
    assert!(v["total_output_bytes"].as_u64().unwrap() > 0);
    assert!(dir.join("jobs.state.json").is_file());

    let (ok, out, err) = run(&["queue", "status", q, "--json"]);
    assert!(ok, "stdout={out} stderr={err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["jobs"].as_array().unwrap().len(), 2);
    assert_eq!(v["jobs"][0]["status"], "ok");

    // Resume reuses ok jobs whose outputs still exist.
    let (ok, out, err) = run(&["queue", "run", q, "--resume", "--json"]);
    assert!(ok, "stdout={out} stderr={err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["ok"], 2);
    assert_eq!(v["jobs"][0]["resumed"], true);

    // A missing queue file is a usage/validation error with exit code 1.
    let (ok, _, _) = run(&["queue", "run", dir.join("nope.json").to_str().unwrap()]);
    assert!(!ok);
    let (ok, _, _) = run(&["queue", "status", dir.join("nope.json").to_str().unwrap()]);
    assert!(!ok);
}
