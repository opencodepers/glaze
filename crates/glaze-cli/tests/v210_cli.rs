//! v2.1.0 CLI end-to-end tests: distributed queue workers and pack verify.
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
    let dir = std::env::temp_dir().join(format!("glaze-v210-cli-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn tiny_queue(dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    std::fs::copy(
        root().join("examples/materials/marble.glaze"),
        dir.join("docs/marble.glaze"),
    )
    .unwrap();
    let jobs: Vec<String> = (1..=4)
        .map(|i| {
            format!(
                r#"{{"id":"job{i}","document":"docs/marble.glaze","out":"out/job{i}","target":"generic","format":"png8","size":64,"maps":["basecolor","normal"]}}"#
            )
        })
        .collect();
    let path = dir.join("jobs.json");
    std::fs::write(
        &path,
        format!(
            r#"{{"format":"glaze-queue","version":1,"jobs":[{}]}}"#,
            jobs.join(",")
        ),
    )
    .unwrap();
    path
}

#[test]
fn queue_workers_one_and_two_run_all_tiles_and_status_records_workers() {
    let dir = temp_dir("queue-workers");
    let q = tiny_queue(&dir);
    let qs = q.to_str().unwrap();
    for n in ["1", "2"] {
        let _ = std::fs::remove_dir_all(dir.join("out"));
        let _ = std::fs::remove_file(dir.join("jobs.state.json"));
        let out = Command::new(bin())
            .args(["queue", "run", qs, "--workers", n, "--json"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["ok"], 4, "{v}");
        assert_eq!(v["tiles_total"], 16);
        assert_eq!(v["tiles_done"], 16);
        assert_eq!(
            v["workers"].as_array().unwrap().len(),
            n.parse::<usize>().unwrap()
        );
        assert!(dir.join("out/job4/basecolor.png").is_file());
    }
    let out = Command::new(bin())
        .args(["queue", "status", qs, "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["workers"].as_array().unwrap().len(), 2);
    assert_eq!(v["tiles_done"], 16);
}

#[test]
fn packs_verify_accepts_good_pack_and_refuses_unsafe_pack() {
    let good = root().join("examples/packs/studio");
    let out = Command::new(bin())
        .args(["packs", "verify", good.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["valid"], true, "{v}");
    assert_eq!(v["pack_id"], "studio");
    assert!(v["files"].as_u64().unwrap() > 0);

    let bad = temp_dir("bad-pack");
    std::fs::write(
        bad.join("pack.json"),
        "{\"format\":\"glaze-pack\",\"version\":2,\"id\":\"bad\",\"name\":\"Bad\"}",
    )
    .unwrap();
    std::fs::write(bad.join("evil.bin"), b"\x00\x01\x02\xff").unwrap();
    let out = Command::new(bin())
        .args(["packs", "verify", bad.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "unsafe pack exits 2");
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["valid"], false, "{v}");
    assert!(!v["errors"].as_array().unwrap().is_empty());
    let lib = temp_dir("bad-lib");
    let out = Command::new(bin())
        .args([
            "packs",
            "install",
            bad.to_str().unwrap(),
            "--library",
            lib.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        !out.status.success(),
        "unsafe pack must be refused on install"
    );
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(text.contains("pack refused"), "{text}");
    assert!(
        !lib.join("packs").exists()
            || std::fs::read_dir(lib.join("packs"))
                .unwrap()
                .next()
                .is_none()
    );
}
