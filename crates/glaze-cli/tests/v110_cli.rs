//! v1.1.0 CLI checks: library watch folders (once and live change detection).

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_glaze")
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glaze-v110-cli-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn library_watch_once_scans_and_prints_snapshot() {
    let dir = temp_dir("watch-once");
    let source = dir.join("source");
    let lib = dir.join("lib");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::copy(
        root().join("examples/library/brick_sample.glaze"),
        source.join("brick_sample.glaze"),
    )
    .unwrap();
    let out = Command::new(bin())
        .args([
            "library",
            "watch",
            source.to_str().unwrap(),
            "--library",
            lib.to_str().unwrap(),
            "--once",
            "--size",
            "64",
            "--json",
        ])
        .output()
        .expect("spawn glaze library watch");
    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().last().expect("watch output line");
    let value: serde_json::Value = serde_json::from_str(line).unwrap();
    assert_eq!(value["event"], "Watching");
    // 26 presets plus the saved group indexed from terrain_material, plus one project.
    assert_eq!(value["entries"], 28);
    assert_eq!(value["skipped"], 0);
    assert!(value["snapshot"].as_str().unwrap().len() == 16);
    assert!(lib.join("index.json").exists());
    assert!(source.join("brick_sample.glaze").exists());
}

#[test]
fn library_watch_rescans_when_a_project_is_added() {
    let dir = temp_dir("watch-live");
    let source = dir.join("source");
    let lib = dir.join("lib");
    std::fs::create_dir_all(&source).unwrap();
    let mut child = Command::new(bin())
        .args([
            "library",
            "watch",
            source.to_str().unwrap(),
            "--library",
            lib.to_str().unwrap(),
            "--interval-ms",
            "50",
            "--size",
            "64",
            "--json",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn glaze library watch");
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel::<String>();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let first = rx
        .recv_timeout(Duration::from_secs(15))
        .expect("initial watch line");
    let first: serde_json::Value = serde_json::from_str(&first).unwrap();
    assert_eq!(first["event"], "Watching");
    // 26 presets plus the saved group indexed from terrain_material.
    assert_eq!(first["entries"], 27);

    std::fs::copy(
        root().join("examples/library/brick_sample.glaze"),
        source.join("brick_sample.glaze"),
    )
    .unwrap();
    let second = rx
        .recv_timeout(Duration::from_secs(15))
        .expect("rescan line after adding a project");
    let second: serde_json::Value = serde_json::from_str(&second).unwrap();
    assert_eq!(second["event"], "Rescanned");
    assert_eq!(second["entries"], 28);
    assert_ne!(first["snapshot"], second["snapshot"]);

    let _ = child.kill();
    let _ = child.wait();
    let _ = reader.join();
}
