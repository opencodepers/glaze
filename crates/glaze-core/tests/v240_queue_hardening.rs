#![allow(clippy::result_large_err)]
//! Remote queue hardening tests (v2.4.0): auth token, retry with backoff and
//! resume after a coordinator restart.
use glaze_core::queue_dist::{self, QueueSecurity};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

static TEST_LOCK: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v240-qhard-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn tiny_queue(dir: &Path, jobs: usize) -> PathBuf {
    let marble = workspace_root().join("examples/materials/marble.glaze");
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    std::fs::copy(&marble, dir.join("docs/marble.glaze")).unwrap();
    let mut entries = Vec::new();
    for i in 0..jobs {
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

fn read_line_from(stream: &mut TcpStream) -> String {
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        match std::io::Read::read(stream, &mut byte) {
            Ok(0) => break,
            Ok(_) => {
                line.push(byte[0]);
                if byte[0] == b'\n' {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&line).to_string()
}

#[test]
fn retry_backoff_is_exponential_and_capped() {
    assert_eq!(queue_dist::retry_backoff_delay(0, 50), Duration::from_millis(50));
    assert_eq!(queue_dist::retry_backoff_delay(1, 50), Duration::from_millis(100));
    assert_eq!(queue_dist::retry_backoff_delay(2, 50), Duration::from_millis(200));
    assert_eq!(queue_dist::retry_backoff_delay(3, 50), Duration::from_millis(400));
    assert_eq!(queue_dist::retry_backoff_delay(5, 50), Duration::from_millis(1600));
    // Capped at 2000 ms even for large attempt numbers or base values.
    assert_eq!(queue_dist::retry_backoff_delay(6, 50), Duration::from_millis(2000));
    assert_eq!(queue_dist::retry_backoff_delay(40, 5000), Duration::from_millis(2000));
    assert_eq!(queue_dist::retry_backoff_delay(0, 0), Duration::from_millis(0));
    let defaults = QueueSecurity::default();
    assert_eq!(defaults.retry_attempts, 5);
    assert_eq!(defaults.retry_base_ms, 100);
}

#[test]
fn auth_token_is_required_and_wrong_token_is_refused() {
    let _guard = serial();
    let dir = temp_dir("auth-token");
    let queue_path = tiny_queue(&dir, 4);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    // Start the coordinator with no workers connected: it waits for work, so
    // the intruder is refused before any trusted worker can finish the queue.
    let coordinator = QueueSecurity::default().with_auth_token(Some("correct-token".to_string()));
    let state_path = dir.join("state.json");
    let queue_path_coord = queue_path.clone();
    let coordinator_thread = std::thread::spawn(move || {
        queue_dist::run_queue_on_listener_with_security(
            listener,
            &queue_path_coord,
            Some(&state_path),
            false,
            None,
            None,
            &coordinator,
        )
        .unwrap()
    });
    let addr_bad = addr.clone();
    let bad_error = std::thread::spawn(move || {
        queue_dist::run_worker_with_options(
            &addr_bad,
            "intruder",
            None,
            &QueueSecurity::plain_worker_token(None, Some("wrong-token".to_string())),
        )
        .unwrap_err()
        .one_line()
    })
    .join()
    .unwrap();
    assert!(
        bad_error.contains("invalid auth token"),
        "wrong token error: {bad_error}"
    );
    // A trusted worker with the right token then finishes every job.
    let addr_good = addr.clone();
    let good = std::thread::spawn(move || {
        queue_dist::run_worker_with_options(
            &addr_good,
            "trusted",
            None,
            &QueueSecurity::plain_worker_token(None, Some("correct-token".to_string())),
        )
        .unwrap()
    });
    let summary = coordinator_thread.join().unwrap();
    assert_eq!(summary.ok, 4, "{summary:?}");
    assert_eq!(summary.tiles_done, 16, "{summary:?}");
    assert_eq!(summary.workers, vec!["trusted".to_string()]);
    good.join().unwrap();
}

#[test]
fn local_run_with_auth_token_and_tls_completes() {
    let _guard = serial();
    let dir = temp_dir("local-token-tls");
    let queue_path = tiny_queue(&dir, 2);
    let (cert, key) = queue_dist::generate_self_signed_cert(&dir.join("tls"), "localhost").unwrap();
    let security = QueueSecurity {
        secret: Some("shared".to_string()),
        auth_token: Some("token".to_string()),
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
    assert_eq!(summary.ok, 2, "{summary:?}");
    assert_eq!(summary.tiles_done, 8, "{summary:?}");
    assert!(!summary.workers.is_empty(), "{summary:?}");
}

#[test]
fn worker_retries_with_backoff_until_coordinator_starts() {
    let _guard = serial();
    let dir = temp_dir("delayed-start");
    let queue_path = tiny_queue(&dir, 2);
    // Reserve an address, release it, start the worker first, then bind the
    // coordinator on the same address so the worker must retry with backoff.
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = probe.local_addr().unwrap();
    drop(probe);
    let addr_text = addr.to_string();
    let worker_security = QueueSecurity {
        retry_attempts: 60,
        retry_base_ms: 10,
        ..QueueSecurity::default()
    };
    let worker = std::thread::spawn(move || {
        queue_dist::run_worker_with_options(&addr_text, "late", None, &worker_security)
    });
    std::thread::sleep(Duration::from_millis(250));
    let listener = TcpListener::bind(addr).unwrap();
    let summary = queue_dist::run_queue_on_listener_with_security(
        listener,
        &queue_path,
        Some(&dir.join("state.json")),
        false,
        None,
        None,
        &QueueSecurity::default(),
    )
    .unwrap();
    assert_eq!(summary.ok, 2, "{summary:?}");
    assert_eq!(summary.tiles_done, 8, "{summary:?}");
    assert_eq!(summary.workers, vec!["late".to_string()]);
    worker.join().unwrap().unwrap();
}

#[test]
fn worker_reconnects_with_backoff_after_socket_loss() {
    let _guard = serial();
    let dir = temp_dir("reconnect");
    let queue_path = tiny_queue(&dir, 2);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();

    // Fake coordinator: accept the first connection, welcome the worker, then
    // drop the socket abruptly so the worker must reconnect with backoff.
    let dropper = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let hello = read_line_from(&mut stream);
        assert!(hello.contains("hello"), "expected hello, got {hello}");
        std::io::Write::write_all(
            &mut stream,
            b"{\"type\":\"welcome\",\"worker_id\":\"dropped\",\"cols\":2,\"rows\":2}\n",
        )
        .unwrap();
        std::io::Write::flush(&mut stream).unwrap();
        drop(stream);
        listener
    });
    let worker_security = QueueSecurity {
        retry_attempts: 40,
        retry_base_ms: 20,
        ..QueueSecurity::default()
    };
    let worker_addr = addr.clone();
    let worker = std::thread::spawn(move || {
        queue_dist::run_worker_with_options(&worker_addr, "reconnector", None, &worker_security)
    });
    let listener = dropper.join().unwrap();
    let summary = queue_dist::run_queue_on_listener_with_security(
        listener,
        &queue_path,
        Some(&dir.join("state.json")),
        false,
        None,
        None,
        &QueueSecurity::default(),
    )
    .unwrap();
    assert_eq!(summary.ok, 2, "{summary:?}");
    assert_eq!(summary.tiles_done, 8, "{summary:?}");
    assert!(
        summary.workers.iter().any(|w| w.starts_with("reconnector")),
        "reconnected worker must appear in the registry: {:?}",
        summary.workers
    );
    worker.join().unwrap().unwrap();
}

#[test]
fn resume_after_coordinator_restart_reuses_ok_jobs() {
    let _guard = serial();
    let dir = temp_dir("resume-restart");
    let queue_path = tiny_queue(&dir, 4);
    let state_path = dir.join("state.json");

    // First coordinator run finishes every job with two workers.
    let first = queue_dist::run_queue_distributed_local_with_security(
        &queue_path,
        Some(&state_path),
        false,
        None,
        None,
        2,
        &QueueSecurity::default(),
    )
    .unwrap();
    assert_eq!(first.ok, 4, "{first:?}");
    assert_eq!(first.resumed, 0, "{first:?}");
    assert!(state_path.is_file());

    // Simulate a stop that lost the last two outputs; restart with resume.
    std::fs::remove_dir_all(dir.join("out/job3")).unwrap();
    std::fs::remove_dir_all(dir.join("out/job4")).unwrap();
    let second = queue_dist::run_queue_distributed_local_with_security(
        &queue_path,
        Some(&state_path),
        true,
        None,
        None,
        2,
        &QueueSecurity::default(),
    )
    .unwrap();
    assert_eq!(second.ok, 4, "{second:?}");
    assert_eq!(second.pending, 0, "{second:?}");
    assert_eq!(second.resumed, 2, "{second:?}");
    assert!(second.jobs[0].resumed);
    assert!(second.jobs[1].resumed);
    assert!(!second.jobs[2].resumed);
    assert!(!second.jobs[3].resumed);
    assert!(dir.join("out/job3/basecolor.png").is_file());
    assert!(dir.join("out/job4/basecolor.png").is_file());
    let state = glaze_core::queue::load_queue_state(&state_path).unwrap();
    assert_eq!(state.ok, 4);
    let _ = std::fs::remove_dir_all(&dir);
}
