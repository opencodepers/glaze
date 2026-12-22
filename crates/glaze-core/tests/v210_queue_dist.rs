//! Distributed render queue tests (v2.1.0).
use glaze_core::queue;
use glaze_core::queue_dist;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v210-{name}-{}-{}",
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
    let queue_text = format!(
        r#"{{"format":"glaze-queue","version":1,"jobs":[{}]}}"#,
        entries.join(",")
    );
    let queue_path = dir.join("jobs.json");
    std::fs::write(&queue_path, queue_text).unwrap();
    queue_path
}

#[test]
fn distributed_one_and_two_workers_match_sequential_outputs() {
    let dir = temp_dir("dist-match");
    let queue_path = tiny_queue(&dir, 4);
    let seq = queue::run_queue_file(
        &queue_path,
        Some(&dir.join("state-seq.json")),
        false,
        None,
        None,
    )
    .unwrap();
    assert_eq!(seq.ok, 4, "{:?}", seq);

    let one = queue_dist::run_queue_distributed_local(
        &queue_path,
        Some(&dir.join("state-one.json")),
        false,
        None,
        None,
        1,
    )
    .unwrap();
    assert_eq!(one.ok, 4, "{:?}", one);
    assert_eq!(one.tiles_total, 16);
    assert_eq!(one.tiles_done, 16);
    assert_eq!(one.workers.len(), 1);
    assert_eq!(one.jobs[0].files, seq.jobs[0].files);

    let two = queue_dist::run_queue_distributed_local(
        &queue_path,
        Some(&dir.join("state-two.json")),
        false,
        None,
        None,
        2,
    )
    .unwrap();
    assert_eq!(two.ok, 4, "{:?}", two);
    assert_eq!(two.tiles_total, 16);
    assert_eq!(two.tiles_done, 16);
    assert_eq!(two.workers.len(), 2);
    assert_eq!(two.jobs[0].files, seq.jobs[0].files);
    assert_eq!(two.total_output_bytes, seq.total_output_bytes);
}

#[test]
fn dropped_worker_gives_tile_back_and_resume_works_after_stop() {
    let dir = temp_dir("dist-drop");
    let queue_path = tiny_queue(&dir, 4);
    let state_path = dir.join("state.json");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    // Worker 1 registers and drops on its first tile; worker 2 must finish it.
    let drop_addr = addr.clone();
    let dropper = std::thread::spawn(move || {
        queue_dist::run_worker_with_drop(&drop_addr, "dropper", Some(1)).unwrap();
    });
    let good_addr = addr.clone();
    let good = std::thread::spawn(move || {
        queue_dist::run_worker(&good_addr, "steady").unwrap();
    });
    let events = Arc::new(std::sync::Mutex::new(Vec::new()));
    let events_cb = events.clone();
    let progress = Arc::new(move |ev: queue::QueueProgress| {
        if let queue::QueueProgress::WorkerJoined { worker_id } = &ev {
            events_cb
                .lock()
                .unwrap()
                .push(format!("joined:{worker_id}"));
        }
    });
    let summary = queue_dist::run_queue_on_listener(
        listener,
        &queue_path,
        Some(&state_path),
        false,
        None,
        Some(progress),
    )
    .unwrap();
    assert_eq!(summary.ok, 4, "{:?}", summary);
    assert!(
        summary.requeues >= 1,
        "dropped tile is requeued: {:?}",
        summary
    );
    assert_eq!(summary.tiles_done, 16);
    assert!(summary.workers.contains(&"steady".to_string()));
    let joined = events.lock().unwrap();
    assert!(joined.iter().any(|e| e == "joined:dropper"), "{joined:?}");
    assert!(joined.iter().any(|e| e == "joined:steady"), "{joined:?}");
    drop(joined);
    dropper.join().unwrap();
    good.join().unwrap();

    // Resume after a stop: finished jobs are reused when their files are intact,
    // and a job whose output is missing runs again on workers.
    let stop_state = dir.join("state-stop.json");
    let full = queue_dist::run_queue_distributed_local(
        &queue_path,
        Some(&stop_state),
        false,
        None,
        None,
        2,
    )
    .unwrap();
    assert_eq!(full.ok, 4, "{:?}", full);
    std::fs::remove_file(dir.join("out/job2/basecolor.png")).unwrap();
    let resumed = queue_dist::run_queue_distributed_local(
        &queue_path,
        Some(&stop_state),
        true,
        None,
        None,
        2,
    )
    .unwrap();
    assert_eq!(resumed.ok, 4, "{:?}", resumed);
    assert_eq!(resumed.resumed, 3, "{:?}", resumed);
    assert!(resumed.jobs[0].resumed);
    assert!(!resumed.jobs[1].resumed);
    assert!(resumed.jobs[2].resumed);
    assert!(dir.join("out/job2/basecolor.png").is_file());
}

#[test]
fn worker_registry_survives_missing_coordinator_error() {
    // A worker that cannot connect reports a clear error instead of hanging.
    let started = std::time::Instant::now();
    let err = queue_dist::run_worker("127.0.0.1:1", "orphan").unwrap_err();
    assert!(
        err.message.contains("cannot connect worker"),
        "{}",
        err.message
    );
    // Windows connect retries can wait up to a few seconds before the OS reports refusal.
    assert!(started.elapsed() < Duration::from_secs(8));
}
