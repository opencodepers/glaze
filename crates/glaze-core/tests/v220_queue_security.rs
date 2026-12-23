//! v2.2.0 queue security: shared secret and optional TLS.
use glaze_core::queue_dist::{self, QueueSecurity};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v220-qsec-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn tiny_queue(dir: &Path) -> PathBuf {
    let marble = workspace_root().join("examples/materials/marble.glaze");
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    std::fs::copy(&marble, dir.join("docs/marble.glaze")).unwrap();
    let mut entries = Vec::new();
    for i in 0..4 {
        entries.push(format!(
            r#"{{"id":"job{}","document":"docs/marble.glaze","out":"out/job{}","target":"generic","format":"png8","size":64,"maps":["basecolor","normal"]}}"#,
            i + 1,
            i + 1
        ));
    }
    let queue_path = dir.join("jobs.json");
    std::fs::write(
        &queue_path,
        format!(
            r#"{{"format":"glaze-queue","version":1,"jobs":[{}]}}"#,
            entries.join(",")
        ),
    )
    .unwrap();
    queue_path
}

fn coordinator_security(secret: &str, cert: Option<(PathBuf, PathBuf)>) -> QueueSecurity {
    QueueSecurity {
        secret: Some(secret.to_string()),
        tls_cert: cert.as_ref().map(|c| c.0.clone()),
        tls_key: cert.as_ref().map(|c| c.1.clone()),
        tls_ca: None,
        tls_server_name: None,
        ..QueueSecurity::default()
    }
}

#[test]
fn wrong_secret_is_refused_and_correct_secret_runs_all_tiles() {
    let dir = temp_dir("secret");
    let queue_path = tiny_queue(&dir);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let addr_bad = addr.clone();
    let bad = std::thread::spawn(move || {
        queue_dist::run_worker_with_options(
            &addr_bad,
            "intruder",
            None,
            &QueueSecurity::plain_worker(Some("wrong".to_string())),
        )
        .unwrap_err()
        .one_line()
    });
    // Let the intruder connect first so coordinator shutdown cannot race it.
    std::thread::sleep(Duration::from_millis(100));
    let addr_good = addr.clone();
    let good = std::thread::spawn(move || {
        queue_dist::run_worker_with_options(
            &addr_good,
            "trusted",
            None,
            &QueueSecurity::plain_worker(Some("correct horse".to_string())),
        )
        .unwrap()
    });
    let summary = queue_dist::run_queue_on_listener_with_security(
        listener,
        &queue_path,
        Some(&dir.join("state.json")),
        false,
        None,
        None,
        &coordinator_security("correct horse", None),
    )
    .unwrap();
    assert_eq!(summary.ok, 4, "{summary:?}");
    assert_eq!(summary.tiles_total, 16);
    assert_eq!(summary.tiles_done, 16);
    assert_eq!(summary.workers, vec!["trusted".to_string()]);
    let bad_error = bad.join().unwrap();
    assert!(
        bad_error.contains("invalid shared secret"),
        "wrong secret error: {bad_error}"
    );
    good.join().unwrap();
}

#[test]
fn tls_with_shared_secret_runs_and_wrong_secret_is_refused() {
    let dir = temp_dir("tls");
    let queue_path = tiny_queue(&dir);
    let tls_dir = dir.join("tls");
    let (cert, key) = queue_dist::generate_self_signed_cert(&tls_dir, "localhost").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let worker_ok = |_id: &str, secret: &str| QueueSecurity {
        secret: Some(secret.to_string()),
        tls_cert: None,
        tls_key: None,
        tls_ca: Some(cert.clone()),
        tls_server_name: Some("localhost".to_string()),
        ..QueueSecurity::default()
    };
    let addr_bad = addr.clone();
    let sec_bad = worker_ok("intruder", "wrong");
    let bad = std::thread::spawn(move || {
        queue_dist::run_worker_with_options(&addr_bad, "intruder", None, &sec_bad)
            .unwrap_err()
            .one_line()
    });
    // Let the wrong-secret worker connect first so coordinator shutdown cannot race it.
    std::thread::sleep(Duration::from_millis(100));
    let addr_good = addr.clone();
    let sec_good = worker_ok("trusted", "s3cret");
    let good = std::thread::spawn(move || {
        // Retry until the coordinator accepts TLS: the listener is already bound.
        let mut last = None;
        for _ in 0..40 {
            match queue_dist::run_worker_with_options(&addr_good, "trusted", None, &sec_good) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    last = Some(e.one_line());
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
        }
        Err(last.unwrap_or_else(|| "worker did not connect".to_string()))
    });
    let summary = queue_dist::run_queue_on_listener_with_security(
        listener,
        &queue_path,
        Some(&dir.join("state.json")),
        false,
        None,
        None,
        &coordinator_security("s3cret", Some((cert.clone(), key))),
    )
    .unwrap();
    assert_eq!(summary.ok, 4, "{summary:?}");
    assert_eq!(summary.workers, vec!["trusted".to_string()]);
    let bad_error = bad.join().unwrap();
    assert!(
        bad_error.contains("invalid shared secret"),
        "wrong TLS secret error: {bad_error}"
    );
    good.join().unwrap().unwrap();
}

#[test]
fn local_tls_run_with_two_workers_completes() {
    let dir = temp_dir("local-tls");
    let queue_path = tiny_queue(&dir);
    let (cert, key) = queue_dist::generate_self_signed_cert(&dir.join("tls"), "localhost").unwrap();
    let security = QueueSecurity {
        secret: Some("local-secret".to_string()),
        tls_cert: Some(cert),
        tls_key: Some(key),
        tls_ca: None,
        tls_server_name: Some("localhost".to_string()),
        ..QueueSecurity::default()
    };
    let summary = queue_dist::run_queue_distributed_local_with_security(
        &queue_path,
        Some(&dir.join("state.json")),
        false,
        None,
        None,
        2,
        &security,
    )
    .unwrap();
    assert_eq!(summary.ok, 4, "{summary:?}");
    assert_eq!(summary.tiles_total, 16);
    assert_eq!(summary.tiles_done, 16);
    assert_eq!(summary.workers.len(), 2);
}

#[test]
fn tls_wrong_ca_is_rejected_with_clear_error() {
    let dir = temp_dir("wrong-ca");
    let queue_path = tiny_queue(&dir);
    let (cert, key) =
        queue_dist::generate_self_signed_cert(&dir.join("server"), "localhost").unwrap();
    let (other_cert, _other_key) =
        queue_dist::generate_self_signed_cert(&dir.join("other"), "localhost").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let addr_good = addr.clone();
    let good_sec = QueueSecurity {
        secret: Some("s".to_string()),
        tls_cert: None,
        tls_key: None,
        tls_ca: Some(cert.clone()),
        tls_server_name: Some("localhost".to_string()),
        ..QueueSecurity::default()
    };
    let addr_bad = addr.clone();
    let bad_sec = QueueSecurity {
        secret: Some("s".to_string()),
        tls_cert: None,
        tls_key: None,
        tls_ca: Some(other_cert),
        tls_server_name: Some("localhost".to_string()),
        ..QueueSecurity::default()
    };
    // Connect the wrong-CA worker first so its TCP connection sits in the
    // listener backlog before the coordinator accepts. Then start the trusted
    // worker; this keeps the wrong-CA attempt from racing coordinator shutdown.
    let bad = std::thread::spawn(move || {
        queue_dist::run_worker_with_options(&addr_bad, "wrong-ca", None, &bad_sec)
            .unwrap_err()
            .one_line()
    });
    std::thread::sleep(Duration::from_millis(100));
    let good = std::thread::spawn(move || {
        let mut last = None;
        for _ in 0..40 {
            match queue_dist::run_worker_with_options(&addr_good, "trusted", None, &good_sec) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    last = Some(e.one_line());
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
        }
        Err(last.unwrap_or_else(|| "worker did not connect".to_string()))
    });
    let summary = queue_dist::run_queue_on_listener_with_security(
        listener,
        &queue_path,
        Some(&dir.join("state.json")),
        false,
        None,
        None,
        &coordinator_security("s", Some((cert, key))),
    )
    .unwrap();
    assert_eq!(summary.ok, 4, "{summary:?}");
    assert_eq!(summary.workers, vec!["trusted".to_string()]);
    let bad_error = bad.join().unwrap();
    assert!(
        bad_error.contains("TLS handshake") || bad_error.contains("certificate"),
        "wrong CA error: {bad_error}"
    );
    good.join().unwrap().unwrap();
}
