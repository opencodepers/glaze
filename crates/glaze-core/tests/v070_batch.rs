//! v0.7.0 batch farm tests: validation, failing-job continuation, deterministic
//! parallel hashes and valid partial reports on cancellation.

use glaze_core::batch::{
    batch_report_path, load_batch_report, run_batch_file, validate_batch_file, BatchIssue,
    BatchJobStatus, BatchValidation, REPORT_FILE_NAME,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn preset(name: &str) -> PathBuf {
    workspace_root()
        .join("examples/materials")
        .join(format!("{name}.glaze"))
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glaze-v070-batch-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn copy_project(dir: &Path, name: &str, dest: &str) {
    std::fs::copy(preset(name), dir.join(dest)).unwrap();
}

fn write_jobs(dir: &Path, name: &str, value: serde_json::Value) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, serde_json::to_string_pretty(&value).unwrap()).unwrap();
    path
}

fn job(
    id: &str,
    project: &str,
    out: &str,
    target: &str,
    format: &str,
    size: u32,
) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "project": project,
        "out": out,
        "target": target,
        "format": format,
        "size": size,
        "maps": ["basecolor", "height"]
    })
}

fn issue<'a>(v: &'a BatchValidation, job_id: &str, field: &str) -> &'a BatchIssue {
    v.issues
        .iter()
        .find(|i| i.job == job_id && i.field == field)
        .unwrap_or_else(|| panic!("missing issue {job_id}/{field} in {:?}", v.issues))
}

#[test]
fn validation_reports_paths_targets_formats_sizes_maps_ids_and_out_files() {
    let dir = temp_dir("validation");
    copy_project(&dir, "brick_wall", "project.glaze");
    std::fs::write(dir.join("blocked.txt"), "not a folder").unwrap();
    let jobs = serde_json::json!({
        "jobs": [
            job("missing", "missing.glaze", "out_missing", "generic", "png8", 64),
            job("target", "project.glaze", "out_target", "bogus", "png8", 64),
            job("format", "project.glaze", "out_format", "generic", "bmp", 64),
            job("size", "project.glaze", "out_size", "generic", "png8", 8),
            {
                "id": "maps", "project": "project.glaze", "out": "out_maps",
                "target": "generic", "format": "png8", "size": 64,
                "maps": ["basecolor", "bogus", "basecolor"]
            },
            job("outfile", "project.glaze", "blocked.txt", "generic", "png8", 64),
            job("target", "project.glaze", "out_dup", "generic", "png8", 64),
            {
                "id": "bad_project", "project": "project.glaze", "out": "out_bad_target",
                "target": "generic", "format": "png8", "size": 64,
                "maps": []
            }
        ]
    });
    let path = write_jobs(&dir, "jobs.json", jobs);
    let v = validate_batch_file(&path).unwrap();
    assert!(!v.valid);
    assert_eq!(v.job_count, 8);
    assert!(issue(&v, "missing", "project")
        .message
        .contains("does not exist"));
    assert!(issue(&v, "target", "target")
        .message
        .contains("unknown export target"));
    assert!(issue(&v, "format", "format")
        .message
        .contains("unknown image format"));
    assert!(issue(&v, "size", "size")
        .message
        .contains("outside the allowed range"));
    let map_issues: Vec<_> = v
        .issues
        .iter()
        .filter(|i| i.job == "maps" && i.field == "maps")
        .collect();
    assert!(map_issues
        .iter()
        .any(|i| i.message.contains("unknown map 'bogus'")));
    assert!(map_issues
        .iter()
        .any(|i| i.message.contains("duplicate map 'basecolor'")));
    assert!(issue(&v, "outfile", "out")
        .message
        .contains("not a directory"));
    assert!(issue(&v, "target", "id")
        .message
        .contains("duplicate job id"));
    assert!(v.issues.iter().any(|i| i.job == "bad_project"
        && i.field == "maps"
        && i.message.contains("at least one map")));
    // Validation must not create output folders or a report.
    assert!(!dir.join("out_missing").exists());
    assert!(!dir.join("out_target").exists());
    assert!(!batch_report_path(&path).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn validation_rejects_empty_jobs_and_unknown_fields_and_accepts_good_jobs() {
    let dir = temp_dir("schema");
    copy_project(&dir, "brick_wall", "project.glaze");

    let empty = write_jobs(&dir, "empty.json", serde_json::json!({"jobs": []}));
    let v = validate_batch_file(&empty).unwrap();
    assert!(!v.valid);
    assert_eq!(v.issues[0].field, "jobs");

    let unknown_top = write_jobs(
        &dir,
        "unknown_top.json",
        serde_json::json!({"jobs": [], "bogus": true}),
    );
    let err = validate_batch_file(&unknown_top).unwrap_err().one_line();
    assert!(err.contains("unknown field"), "{err}");
    assert!(err.contains("bogus"), "{err}");

    let unknown_job = write_jobs(
        &dir,
        "unknown_job.json",
        serde_json::json!({
            "jobs": [{
                "id": "a", "project": "project.glaze", "out": "out",
                "target": "png8", "format": "generic", "size": 64,
                "extra_field": 1
            }]
        }),
    );
    let err = validate_batch_file(&unknown_job).unwrap_err().one_line();
    assert!(err.contains("unknown field"), "{err}");
    assert!(err.contains("extra_field"), "{err}");

    let good = write_jobs(
        &dir,
        "good.json",
        serde_json::json!({
            "jobs": [
                job("first", "project.glaze", "out/first", "generic", "png8", 64),
                {
                    "project": "project.glaze", "out": "out/second",
                    "target": "gltf", "format": "png16", "size": 64,
                    "material": true
                }
            ]
        }),
    );
    let v = validate_batch_file(&good).unwrap();
    assert!(v.valid, "{:?}", v.issues);
    assert_eq!(v.job_count, 2);
    assert!(!dir.join("out").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn failing_job_is_reported_while_other_jobs_still_run_and_report_is_written() {
    let dir = temp_dir("failure");
    copy_project(&dir, "brick_wall", "project.glaze");
    std::fs::write(
        dir.join("blocked"),
        "this is a file, so blocked/child cannot be a folder",
    )
    .unwrap();
    let jobs = serde_json::json!({
        "jobs": [
            job("first", "project.glaze", "out/first", "generic", "png8", 64),
            job("blocked-job", "project.glaze", "blocked/child", "generic", "png8", 64),
            job("third", "project.glaze", "out/third", "generic", "png8", 64)
        ]
    });
    let path = write_jobs(&dir, "jobs.json", jobs);
    let report = run_batch_file(&path, 1, None).unwrap();
    assert_eq!(report.total_jobs, 3);
    assert_eq!(report.ok, 2);
    assert_eq!(report.failed, 1);
    assert_eq!(report.cancelled, 0);
    assert_eq!(report.workers, 1);
    let ids: Vec<_> = report.jobs.iter().map(|j| j.id.as_str()).collect();
    assert_eq!(ids, ["first", "blocked-job", "third"]);
    assert_eq!(report.jobs[0].status, BatchJobStatus::Ok);
    assert_eq!(report.jobs[1].status, BatchJobStatus::Failed);
    assert_eq!(report.jobs[2].status, BatchJobStatus::Ok);
    let failed = &report.jobs[1];
    assert!(
        failed.error.as_deref().unwrap_or("").contains("blocked"),
        "{:?}",
        failed.error
    );
    assert!(failed.files.is_empty());
    assert_eq!(failed.output_bytes, 0);
    for ok in [&report.jobs[0], &report.jobs[2]] {
        assert!(ok.error.is_none());
        assert!(ok.output_bytes > 0);
        let names: Vec<_> = ok.files.iter().map(|f| f.name.as_str()).collect();
        assert!(names.contains(&"basecolor.png"));
        assert!(names.contains(&"manifest.json"));
        assert!(ok.files.windows(2).all(|w| w[0].name <= w[1].name));
    }

    let report_path = batch_report_path(&path);
    assert_eq!(report_path.file_name().unwrap(), REPORT_FILE_NAME);
    assert!(report_path.is_file());
    let loaded = load_batch_report(&path).unwrap();
    assert_eq!(loaded, report);
    let parsed: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&report_path).unwrap()).unwrap();
    assert_eq!(parsed["jobs"][1]["status"], "failed");
    assert_eq!(parsed["ok"], 2);
    assert_eq!(parsed["failed"], 1);
    assert_eq!(parsed["cancelled"], 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn parallel_jobs_two_matches_jobs_one_per_job_hashes() {
    let dir = temp_dir("parallel");
    copy_project(&dir, "brick_wall", "brick.glaze");
    copy_project(&dir, "painted_metal", "metal.glaze");
    let jobs = serde_json::json!({
        "jobs": [
            {
                "id": "generic-a", "project": "brick.glaze", "out": "out/generic",
                "target": "generic", "format": "png8", "size": 64,
                "maps": ["basecolor", "height"]
            },
            {
                "id": "gltf-b", "project": "metal.glaze", "out": "out/gltf",
                "target": "gltf", "format": "png16", "size": 64,
                "maps": ["basecolor", "normal", "orm", "height"], "material": true
            }
        ]
    });
    let path = write_jobs(&dir, "jobs.json", jobs);

    let one = run_batch_file(&path, 1, None).unwrap();
    assert_eq!(one.workers, 1);
    assert_eq!(one.ok, 2);
    assert_eq!(one.failed, 0);
    assert_eq!(one.cancelled, 0);
    assert!(one.jobs.iter().all(|j| j.status == BatchJobStatus::Ok));
    assert!(one.jobs[0].wall_ms >= one.jobs[0].export_ms);
    // The glTF job writes its material description, manifest and maps.
    let gltf_names: Vec<_> = one.jobs[1].files.iter().map(|f| f.name.as_str()).collect();
    assert!(gltf_names.contains(&"manifest.json"), "{gltf_names:?}");
    assert!(
        gltf_names.iter().any(|n| n.ends_with(".gltf")),
        "{gltf_names:?}"
    );
    assert!(
        gltf_names.iter().any(|n| n.ends_with("_baseColor.png")),
        "{gltf_names:?}"
    );

    let two = run_batch_file(&path, 2, None).unwrap();
    assert_eq!(two.workers, 2);
    assert_eq!(two.ok, 2);
    assert_eq!(two.failed, 0);
    assert_eq!(two.total_jobs, one.total_jobs);
    for (a, b) in one.jobs.iter().zip(two.jobs.iter()) {
        assert_eq!(a.id, b.id);
        assert_eq!(a.status, b.status);
        assert_eq!(
            a.files, b.files,
            "per-job file hashes must match for 1 vs 2 workers"
        );
        assert_eq!(a.output_bytes, b.output_bytes);
    }
    // Hashes are 16 hex digits and file sizes add up.
    for j in &two.jobs {
        let total: u64 = j.files.iter().map(|f| f.size).sum();
        assert_eq!(total, j.output_bytes);
        for f in &j.files {
            assert_eq!(f.fnv1a64.len(), 16);
            assert!(f.fnv1a64.chars().all(|c| c.is_ascii_hexdigit()));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cancellation_writes_a_valid_partial_report_without_starting_jobs() {
    let dir = temp_dir("cancel");
    copy_project(&dir, "brick_wall", "project.glaze");
    let jobs = serde_json::json!({
        "jobs": [
            job("one", "project.glaze", "out/one", "generic", "png8", 64),
            job("two", "project.glaze", "out/two", "generic", "png8", 64)
        ]
    });
    let path = write_jobs(&dir, "jobs.json", jobs);
    let cancel = Arc::new(AtomicBool::new(true));
    let report = run_batch_file(&path, 2, Some(cancel)).unwrap();
    assert_eq!(report.ok, 0);
    assert_eq!(report.failed, 0);
    assert_eq!(report.cancelled, 2);
    assert!(report
        .jobs
        .iter()
        .all(|j| j.status == BatchJobStatus::Cancelled));
    assert!(report
        .jobs
        .iter()
        .all(|j| j.error.as_deref() == Some("cancelled before start")));
    assert!(!dir.join("out").exists());
    let report_path = batch_report_path(&path);
    assert!(report_path.is_file());
    let loaded = load_batch_report(&path).unwrap();
    assert_eq!(loaded, report);
    let parsed: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&report_path).unwrap()).unwrap();
    assert_eq!(parsed["cancelled"], 2);
    assert_eq!(parsed["jobs"][0]["status"], "cancelled");
    let _ = std::fs::remove_dir_all(&dir);
}
