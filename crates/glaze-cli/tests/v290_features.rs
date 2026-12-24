//! v2.9.0 CLI tests: streamed export/eval, spill control flags and cleanup,
//! queue log files with --queue-log-dir, default folder and resume.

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
        "glaze-v290-cli-{tag}-{}-{}",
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
fn export_streamed_matches_standard_and_reports_spill_with_cleanup() {
    let dir = temp_dir("export");
    let spill = dir.join("spill-root");
    let std_out = dir.join("std");
    let stream_out = dir.join("stream");
    let (ok, _o, e) = run_env(
        &[
            "export",
            "examples/materials/v250_channel_pack.glaze",
            "--target",
            "generic",
            "--format",
            "png8",
            "--size",
            "128",
            "--maps",
            "basecolor,height,normal,roughness,metallic,ao,orm,packed",
            "--out",
            std_out.to_str().unwrap(),
        ],
        &[("GLAZE_EVAL_STREAMING", "0")],
    );
    assert!(ok, "standard export failed: {e}");
    let (ok, out, err) = run_env(
        &[
            "export",
            "examples/materials/v250_channel_pack.glaze",
            "--target",
            "generic",
            "--format",
            "png8",
            "--size",
            "128",
            "--maps",
            "basecolor,height,normal,roughness,metallic,ao,orm,packed",
            "--out",
            stream_out.to_str().unwrap(),
            "--spill-dir",
            spill.to_str().unwrap(),
            "--json",
        ],
        &[("GLAZE_EVAL_STREAMING", "1")],
    );
    assert!(ok, "streamed export failed: {err}");
    let value: Value = serde_json::from_str(&out).unwrap();
    let memory = &value["memory"];
    assert_eq!(memory["streamed_maps"], true, "{memory}");
    assert!(memory["spill_bytes_written"].as_u64().unwrap() > 0, "{memory}");
    let peak = memory["peak_spill_bytes"].as_u64().unwrap();
    assert!(peak > 0 && peak <= memory["spill_bytes_written"].as_u64().unwrap());
    for name in [
        "basecolor.png",
        "height.png",
        "normal.png",
        "roughness.png",
        "metallic.png",
        "ao.png",
        "orm.png",
        "packed.png",
        "manifest.json",
    ] {
        assert_eq!(
            std::fs::read(std_out.join(name)).unwrap(),
            std::fs::read(stream_out.join(name)).unwrap(),
            "{name} must stay byte-identical"
        );
    }
    // Spill folder is created for the run, then removed after evaluation/export.
    assert!(spill.is_dir());
    let leftovers: Vec<_> = std::fs::read_dir(&spill)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with("glaze-stream-"))
        .collect();
    assert!(leftovers.is_empty(), "spill subfolder must be removed after export");
    // A file path is refused up front.
    let file = dir.join("not-a-dir");
    std::fs::write(&file, b"x").unwrap();
    let (ok, _o, err) = run_env(
        &[
            "export",
            "examples/materials/v250_channel_pack.glaze",
            "--size",
            "64",
            "--out",
            dir.join("refused").to_str().unwrap(),
            "--spill-dir",
            file.to_str().unwrap(),
        ],
        &[],
    );
    assert!(!ok);
    assert!(err.contains("is a file"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn eval_json_reports_spill_bytes_and_peak_from_env_spill_dir() {
    let dir = temp_dir("eval");
    let spill = dir.join("env-spill");
    let (ok, out, err) = run_env(
        &[
            "eval",
            "examples/materials/painted_metal.glaze",
            "--size",
            "128",
            "--device",
            "cpu",
            "--json",
        ],
        &[
            ("GLAZE_EVAL_STREAMING", "1"),
            ("GLAZE_SPILL_DIR", spill.to_str().unwrap()),
        ],
    );
    assert!(ok, "eval failed: {err}");
    let value: Value = serde_json::from_str(&out).unwrap();
    let memory = &value["memory"];
    assert_eq!(memory["streamed_maps"], true, "{memory}");
    let written = memory["spill_bytes_written"].as_u64().unwrap();
    let peak = memory["peak_spill_bytes"].as_u64().unwrap();
    assert!(written > 0 && peak > 0 && peak <= written, "{memory}");
    assert!(spill.is_dir());
    let leftovers: Vec<_> = std::fs::read_dir(&spill)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with("glaze-stream-"))
        .collect();
    assert!(leftovers.is_empty(), "eval must leave no spill folder");
    let _ = std::fs::remove_dir_all(&dir);
}

fn queue_file(dir: &Path) -> PathBuf {
    let project = root().join("examples/materials/marble.glaze");
    let path = dir.join("jobs.json");
    let jobs = serde_json::json!({
        "format": "glaze-queue",
        "version": 1,
        "jobs": [
            {"id": "a", "document": project.display().to_string(), "out": "out/a", "target": "generic", "format": "png8", "size": 64, "maps": ["basecolor"]},
            {"id": "b", "document": project.display().to_string(), "out": "out/b", "target": "generic", "format": "png8", "size": 64, "maps": ["basecolor"]}
        ]
    });
    std::fs::write(&path, serde_json::to_string_pretty(&jobs).unwrap()).unwrap();
    path
}

#[test]
fn queue_cli_log_dir_default_folder_and_resume() {
    let dir = temp_dir("queue");
    let file = queue_file(&dir);
    let custom = dir.join("custom-logs");
    let (ok, out, err) = run_env(
        &[
            "queue",
            "run",
            file.to_str().unwrap(),
            "--queue-log-dir",
            custom.to_str().unwrap(),
            "--json",
        ],
        &[],
    );
    assert!(ok, "queue run failed: {err}");
    let summary: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(summary["ok"], 2, "{summary}");
    for job in summary["jobs"].as_array().unwrap() {
        let log = job["log"].as_str().expect("job log path");
        assert!(Path::new(log).is_file(), "missing {log}");
        assert!(Path::new(log).starts_with(&custom));
        assert!(job["memory"].is_object(), "MemoryReport missing: {job}");
        assert!(job["peak_rss_kb"].is_u64());
    }
    // Resume into another custom log folder.
    let custom2 = dir.join("custom-logs-2");
    let (ok, out, err) = run_env(
        &[
            "queue",
            "run",
            file.to_str().unwrap(),
            "--resume",
            "--queue-log-dir",
            custom2.to_str().unwrap(),
            "--json",
        ],
        &[],
    );
    assert!(ok, "queue resume failed: {err}");
    let summary: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(summary["resumed"], 2, "{summary}");
    for job in summary["jobs"].as_array().unwrap() {
        let log = job["log"].as_str().expect("resumed job log path");
        assert!(Path::new(log).is_file(), "missing {log}");
        assert!(Path::new(log).starts_with(&custom2));
    }
    // No flag: default folder is batch-logs next to the queue file.
    let dir2 = temp_dir("queue-default");
    let file2 = queue_file(&dir2);
    let (ok, out, err) = run_env(
        &["queue", "run", file2.to_str().unwrap(), "--json"],
        &[("GLAZE_QUEUE_LOG_DIR", "")],
    );
    assert!(ok, "default queue run failed: {err}");
    let summary: Value = serde_json::from_str(&out).unwrap();
    let default_logs = dir2.join("batch-logs");
    for job in summary["jobs"].as_array().unwrap() {
        let log = job["log"].as_str().expect("default job log path");
        assert!(Path::new(log).is_file(), "missing {log}");
        assert!(Path::new(log).starts_with(&default_logs), "{log}");
    }
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

#[test]
fn queue_cli_workers_streamed_path_reports_memory_and_logs() {
    let dir = temp_dir("queue-stream");
    let file = queue_file(&dir);
    let logs = dir.join("worker-logs");
    let (ok, out, err) = run_env(
        &[
            "queue",
            "run",
            file.to_str().unwrap(),
            "--workers",
            "1",
            "--queue-log-dir",
            logs.to_str().unwrap(),
            "--json",
        ],
        &[("GLAZE_EVAL_STREAMING", "1")],
    );
    assert!(ok, "distributed queue run failed: {err}");
    let summary: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(summary["ok"], 2, "{summary}");
    for job in summary["jobs"].as_array().unwrap() {
        assert_eq!(job["memory"]["streamed_maps"], true, "{job}");
        assert!(job["memory"]["spill_bytes_written"].as_u64().unwrap() > 0, "{job}");
        let log = job["log"].as_str().expect("worker job log path");
        assert!(Path::new(log).is_file());
        assert!(Path::new(log).starts_with(&logs));
    }
    let _ = std::fs::remove_dir_all(&dir);
}
