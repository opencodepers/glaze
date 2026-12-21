//! v1.0.0 CLI checks: migration, ratings, library packs and resumable batch runs.

use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_glaze")
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glaze-v100-cli-{tag}-{}", std::process::id()));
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
fn migrate_cli_migrates_v1_fixture_and_keeps_project_valid() {
    let dir = temp_dir("migrate");
    let out_path = dir.join("brick_v3.glaze");
    let input = root().join("examples/migrations/brick_wall_v1.glaze");
    let (ok, out, err) = run(&[
        "migrate",
        input.to_str().unwrap(),
        "--out",
        out_path.to_str().unwrap(),
        "--json",
    ]);
    assert!(ok, "stdout={out} stderr={err}");
    let text = std::fs::read_to_string(&out_path).unwrap();
    assert!(text.contains("\"version\": 3"));
    let summary: serde_json::Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(summary["from_version"], 1);
    assert_eq!(summary["to_version"], 3);
    assert_eq!(summary["migrated"], true);
    let (ok, out, err) = run(&["validate", out_path.to_str().unwrap()]);
    assert!(ok, "stdout={out} stderr={err}");
}

#[test]
fn library_rate_pack_and_batch_flags_work_from_cli() {
    let dir = temp_dir("library");
    let lib = dir.join("lib");
    let source = root().join("examples/library");
    let (ok, _, err) = run(&[
        "library",
        "scan",
        source.to_str().unwrap(),
        "--library",
        lib.to_str().unwrap(),
    ]);
    assert!(ok, "stderr={err}");
    let (ok, out, err) = run(&[
        "library",
        "rate",
        "preset:marble",
        "--stars",
        "4",
        "--favourite",
        "--library",
        lib.to_str().unwrap(),
        "--json",
    ]);
    assert!(ok, "stdout={out} stderr={err}");
    let rating: serde_json::Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(rating["stars"], 4);
    assert_eq!(rating["favourite"], true);
    let (ok, out, err) = run(&[
        "library",
        "list",
        "--library",
        lib.to_str().unwrap(),
        "--favourite",
        "--json",
    ]);
    assert!(ok, "stdout={out} stderr={err}");
    assert!(out.contains("preset:marble"));
    let pack_dir = dir.join("pack");
    let (ok, out, err) = run(&[
        "library",
        "pack-export",
        "preset:marble",
        "--out",
        pack_dir.to_str().unwrap(),
        "--library",
        lib.to_str().unwrap(),
    ]);
    assert!(ok, "stdout={out} stderr={err}");
    assert!(pack_dir.join("pack.json").exists());
    let into = dir.join("imported");
    let (ok, out, err) = run(&[
        "library",
        "pack-import",
        pack_dir.to_str().unwrap(),
        "--into",
        into.to_str().unwrap(),
    ]);
    assert!(ok, "stdout={out} stderr={err}");
    assert!(into.join("marble.glaze").exists());

    let jobs_path = dir.join("jobs.json");
    let project = root().join("examples/materials/brick_wall.glaze");
    let jobs = serde_json::json!({
        "jobs": [
            {"id": "cli_a", "project": project.display().to_string(), "out": "out/a", "target": "generic", "format": "png8", "size": 64, "maps": ["basecolor"]}
        ]
    });
    std::fs::write(&jobs_path, serde_json::to_string_pretty(&jobs).unwrap()).unwrap();
    let logs = dir.join("logs");
    let (ok, out, err) = run(&[
        "batch",
        "run",
        jobs_path.to_str().unwrap(),
        "--jobs",
        "2",
        "--progress",
        "--logs",
        logs.to_str().unwrap(),
    ]);
    assert!(ok, "stdout={out} stderr={err}");
    assert!(out.contains("[start 1/1] cli_a"));
    assert!(logs.join("cli_a.log").exists());
    let (ok, out, err) = run(&[
        "batch",
        "run",
        jobs_path.to_str().unwrap(),
        "--resume",
        "--no-logs",
    ]);
    assert!(ok, "stdout={out} stderr={err}");
    assert!(out.contains("[ok/resumed] cli_a"), "stdout={out}");
}
