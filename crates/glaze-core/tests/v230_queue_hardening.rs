#![allow(clippy::result_large_err)]
//! Queue hardening tests (v2.3.0): priority, heartbeat timeout and drain.
use glaze_core::queue;
use glaze_core::queue_dist;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard};

static TEST_LOCK: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v230-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn tiny_queue_with_priorities(dir: &Path, priorities: &[i32]) -> PathBuf {
    let marble = workspace_root().join("examples/materials/marble.glaze");
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    std::fs::copy(&marble, dir.join("docs/marble.glaze")).unwrap();
    let mut entries = Vec::new();
    for (i, priority) in priorities.iter().enumerate() {
        entries.push(format!(
            r#"{{"id":"job{}","document":"docs/marble.glaze","out":"out/job{}","target":"generic","format":"png8","size":64,"maps":["basecolor"],"priority":{}}}"#,
            i + 1,
            i + 1,
            priority
        ));
    }
    let queue_text = format!(
        r#"{{"format":"glaze-queue","version":1,"jobs":[{}]}}"#,
        entries.join(",")
    );
    let queue_path = dir.join("jobs.json");
    std::fs::write(&queue_path, queue_text).unwrap();
    queue_path
}

fn tiny_queue(dir: &Path, jobs: usize) -> PathBuf {
    tiny_queue_with_priorities(dir, &vec![0; jobs])
}

#[test]
fn priority_validation_and_scheduling_order() {
    let _guard = serial();
    let dir = temp_dir("priority");
    let bad = dir.join("bad.json");
    std::fs::write(
        &bad,
        r#"{"format":"glaze-queue","version":1,"jobs":[{"document":"a.glaze","out":"o","size":64,"priority":500}]}"#,
    )
    .unwrap();
    let err = queue::parse_queue_str(&std::fs::read_to_string(&bad).unwrap()).unwrap_err();
    assert!(
        err.message.contains("priority") && err.message.contains("-100..=100"),
        "{}",
        err.message
    );

    // Default priority is 0 when omitted.
    let plain = r#"{"format":"glaze-queue","version":1,"jobs":[{"document":"a.glaze","out":"o","size":64}]}"#;
    let parsed = queue::parse_queue_str(plain).unwrap();
    assert_eq!(parsed.jobs[0].priority, 0);

    let queue_path = tiny_queue_with_priorities(&dir, &[-5, 10]);
    let events = Arc::new(Mutex::new(Vec::new()));
    let events_cb = events.clone();
    let progress = Arc::new(move |ev: queue::QueueProgress| {
        if let queue::QueueProgress::Started { id, .. } = ev {
            events_cb.lock().unwrap().push(id);
        }
    });
    let summary = queue_dist::run_queue_distributed_local(
        &queue_path,
        Some(&dir.join("state.json")),
        false,
        None,
        Some(progress),
        1,
    )
    .unwrap();
    assert_eq!(summary.ok, 2, "{summary:?}");
    assert_eq!(summary.jobs[0].priority, -5);
    assert_eq!(summary.jobs[1].priority, 10);
    let started = events.lock().unwrap();
    assert_eq!(
        started.first().map(String::as_str),
        Some("job2"),
        "higher priority job must start first: {started:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stale_worker_is_requeued_after_heartbeat_timeout() {
    let _guard = serial();
    let dir = temp_dir("stale");
    let queue_path = tiny_queue(&dir, 1);
    let state_path = dir.join("state.json");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();

    std::env::set_var("GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS", "300");
    let coord_path = queue_path.clone();
    let coord_state = state_path.clone();
    let coord = std::thread::spawn(move || {
        queue_dist::run_queue_on_listener(
            listener,
            &coord_path,
            Some(&coord_state),
            false,
            None,
            None,
        )
    });

    // Fake worker: registers and receives a task, then stops heartbeating.
    let fake_addr = addr.clone();
    let (task_tx, task_rx) = mpsc::channel();
    let fake = std::thread::spawn(move || {
        let mut stream = TcpStream::connect(&fake_addr).unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        stream
            .write_all(b"{\"type\":\"hello\",\"worker_id\":\"stalled\"}\n")
            .unwrap();
        stream.flush().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert!(line.contains("welcome"), "expected welcome, got {line}");
        loop {
            line.clear();
            reader.read_line(&mut line).unwrap();
            if line.contains("\"type\":\"task\"") {
                break;
            }
        }
        task_tx.send(()).unwrap();
        // Stall: no heartbeats, no result.
        std::thread::sleep(std::time::Duration::from_millis(1500));
    });

    task_rx
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("fake worker should receive a task");
    let good_addr = addr.clone();
    let good = std::thread::spawn(move || {
        queue_dist::run_worker(&good_addr, "steady").unwrap();
    });

    let summary = coord.join().unwrap().unwrap();
    std::env::remove_var("GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS");
    let _ = fake.join();
    let _ = good.join();
    assert_eq!(summary.ok, 1, "{summary:?}");
    assert!(
        summary.requeues >= 1,
        "stale worker's tile must be requeued: {summary:?}"
    );
    assert!(
        summary.workers.contains(&"steady".to_string()),
        "{summary:?}"
    );
    assert!(dir.join("out/job1/basecolor.png").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn drain_finishes_pending_jobs_and_stops_workers() {
    let _guard = serial();
    let dir = temp_dir("drain");
    let queue_path = tiny_queue(&dir, 2);
    let seq_state = dir.join("state-seq.json");
    let first = queue::run_queue_file(&queue_path, Some(&seq_state), false, None, None).unwrap();
    assert_eq!(first.ok, 2, "{first:?}");

    // Simulate a state where one job is done and the second was removed.
    std::fs::remove_file(dir.join("out/job2/basecolor.png")).unwrap();
    let drained = queue::drain_queue_file(&queue_path, Some(&seq_state), None).unwrap();
    assert_eq!(drained.ok, 2, "{drained:?}");
    assert_eq!(drained.resumed, 1, "{drained:?}");
    assert!(dir.join("out/job2/basecolor.png").is_file());

    // Distributed drain on fresh state: finishes every job and joins/stops workers.
    let dist_state = dir.join("state-dist.json");
    let dist = queue_dist::drain_queue_distributed_local(
        &queue_path,
        Some(&dist_state),
        None,
        2,
        &queue_dist::QueueSecurity::default(),
    )
    .unwrap();
    assert_eq!(dist.ok, 2, "{dist:?}");
    assert_eq!(dist.pending, 0, "{dist:?}");
    assert_eq!(dist.workers.len(), 2, "{dist:?}");
    assert!(dist_state.is_file());
    let state = queue::load_queue_state(&dist_state).unwrap();
    assert_eq!(state.ok, 2);
    let _ = std::fs::remove_dir_all(&dir);
}
