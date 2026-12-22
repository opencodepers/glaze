//! v2.2.0 CLI queue security end-to-end: cert generation, TLS, shared secret.
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_glaze")
}
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glaze-v220-cli-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
fn tiny_queue(dir: &Path, jobs: usize) -> PathBuf {
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    std::fs::copy(
        root().join("examples/materials/marble.glaze"),
        dir.join("docs/marble.glaze"),
    )
    .unwrap();
    let entries: Vec<String> = (1..=jobs)
        .map(|i| {
            format!(
                r#"{{"id":"job{i}","document":"docs/marble.glaze","out":"out/job{i}","target":"generic","format":"png8","size":64,"maps":["basecolor"]}}"#
            )
        })
        .collect();
    let path = dir.join("jobs.json");
    std::fs::write(
        &path,
        format!(
            r#"{{"format":"glaze-queue","version":1,"jobs":[{}]}}"#,
            entries.join(",")
        ),
    )
    .unwrap();
    path
}

#[test]
fn remote_worker_wrong_secret_is_refused_over_tls_and_correct_secret_runs() {
    let dir = temp_dir("remote-tls");
    let q = tiny_queue(&dir, 1);
    let tls_dir = dir.join("tls");
    let out = Command::new(bin())
        .args([
            "queue",
            "cert",
            "--out",
            tls_dir.to_str().unwrap(),
            "--host",
            "localhost",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let cert = tls_dir.join("cert.pem");
    let key = tls_dir.join("key.pem");
    assert!(cert.is_file() && key.is_file());

    let mut child = Command::new(bin())
        .args([
            "queue",
            "run",
            q.to_str().unwrap(),
            "--workers",
            "0",
            "--listen",
            "127.0.0.1:0",
            "--secret",
            "correct-secret",
            "--tls-cert",
            cert.to_str().unwrap(),
            "--tls-key",
            key.to_str().unwrap(),
            "--state",
            dir.join("state.json").to_str().unwrap(),
            "--progress",
            "--json",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stderr = child.stderr.take().unwrap();
    let mut reader = BufReader::new(stderr);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert!(
        line.contains("Coordinator listening on"),
        "first stderr line: {line}"
    );
    let addr = line
        .split("Coordinator listening on ")
        .nth(1)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .to_string();

    let wrong = Command::new(bin())
        .args([
            "queue",
            "worker",
            "--coordinator",
            &addr,
            "--id",
            "intruder",
            "--secret",
            "wrong-secret",
            "--tls-ca",
            cert.to_str().unwrap(),
            "--tls-server-name",
            "localhost",
        ])
        .output()
        .unwrap();
    assert!(!wrong.status.success(), "wrong secret worker must fail");
    let wrong_text = format!(
        "{}{}",
        String::from_utf8_lossy(&wrong.stdout),
        String::from_utf8_lossy(&wrong.stderr)
    );
    assert!(
        wrong_text.contains("invalid shared secret"),
        "wrong secret message: {wrong_text}"
    );

    let good = Command::new(bin())
        .args([
            "queue",
            "worker",
            "--coordinator",
            &addr,
            "--id",
            "remote",
            "--secret",
            "correct-secret",
            "--tls-ca",
            cert.to_str().unwrap(),
            "--tls-server-name",
            "localhost",
        ])
        .output()
        .unwrap();
    assert!(
        good.status.success(),
        "correct secret worker failed: {}",
        String::from_utf8_lossy(&good.stderr)
    );

    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "coordinator failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let v: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(v["ok"], 1, "{v}");
    assert_eq!(v["workers"], serde_json::json!(["remote"]), "{v}");
    assert_eq!(v["tiles_total"], 4);
    assert_eq!(v["tiles_done"], 4);
}

#[test]
fn local_workers_inherit_secret_and_tls_from_run() {
    let dir = temp_dir("local-tls");
    let q = tiny_queue(&dir, 2);
    let tls_dir = dir.join("tls");
    let out = Command::new(bin())
        .args(["queue", "cert", "--out", tls_dir.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success());
    let cert = tls_dir.join("cert.pem");
    let key = tls_dir.join("key.pem");
    let out = Command::new(bin())
        .args([
            "queue",
            "run",
            q.to_str().unwrap(),
            "--workers",
            "2",
            "--listen",
            "127.0.0.1:0",
            "--secret",
            "local-secret",
            "--tls-cert",
            cert.to_str().unwrap(),
            "--tls-key",
            key.to_str().unwrap(),
            "--tls-server-name",
            "localhost",
            "--state",
            dir.join("state.json").to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "local TLS run failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], 2, "{v}");
    assert_eq!(v["workers"].as_array().unwrap().len(), 2, "{v}");
    assert_eq!(v["tiles_total"], 8);
    assert_eq!(v["tiles_done"], 8);
}
