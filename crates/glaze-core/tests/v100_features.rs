//! v1.0.0 library and batch extras: 26 presets/families, ratings, library packs,
//! resumable batches, per-job logs and progress events.

use glaze_core::batch::{
    load_batch_report, run_batch_file_with_options, BatchJobStatus, BatchProgress, BatchRunOptions,
};
use glaze_core::eval::evaluate;
use glaze_core::graph::load_validated;
use glaze_core::library::{
    export_library_pack, find_entry, import_library_pack, load_entry_project, load_library_index,
    rate_entry, refresh_thumbnails, scan_library, search_library,
};
use glaze_core::presets::{preset_family, PRESETS, PRESET_FAMILIES};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glaze-v100-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn twenty_six_presets_cover_all_seven_families_and_enter_the_library() {
    assert_eq!(PRESETS.len(), 26);
    for family in PRESET_FAMILIES {
        let ids: Vec<_> = PRESETS
            .iter()
            .filter(|p| preset_family(p.id) == family)
            .collect();
        assert!(!ids.is_empty(), "family {family} needs presets");
        for p in ids {
            let project = load_validated(workspace_root().join("examples/materials").join(p.file))
                .unwrap_or_else(|e| panic!("{}: {}", p.id, e.one_line()));
            evaluate(&project, Some(64))
                .unwrap_or_else(|e| panic!("evaluate {}: {}", p.id, e.one_line()));
        }
    }
    let lib = temp_dir("family-lib");
    let index = scan_library(&workspace_root().join("examples/library"), &lib).unwrap();
    let presets: Vec<_> = index
        .entries
        .iter()
        .filter(|e| e.kind == glaze_core::library::LibraryKind::Preset)
        .collect();
    assert_eq!(presets.len(), 26);
    for family in PRESET_FAMILIES {
        let hits = search_library(&index, None, Some(family), None, None, None);
        assert!(!hits.is_empty(), "family tag {family} should match presets");
    }
}

#[test]
fn ratings_and_favourites_live_in_the_library_not_in_sources() {
    let lib = temp_dir("ratings-lib");
    let source = workspace_root().join("examples/library");
    let index = scan_library(&source, &lib).unwrap();
    let before = find_entry(&index, "preset:brick_wall")
        .unwrap()
        .source_hash
        .clone();
    let rating = rate_entry(&lib, "preset:brick_wall", Some(5), Some(true)).unwrap();
    assert_eq!(rating.stars, 5);
    assert!(rating.favourite);
    let index = load_library_index(&lib).unwrap();
    let entry = find_entry(&index, "preset:brick_wall").unwrap();
    assert_eq!(entry.stars, 5);
    assert!(entry.favourite);
    assert_eq!(entry.source_hash, before);
    assert!(lib.join("ratings.json").exists());
    let favourites = search_library(&index, None, None, None, None, None)
        .into_iter()
        .filter(|e| e.favourite)
        .count();
    assert_eq!(favourites, 1);
    assert!(rate_entry(&lib, "preset:brick_wall", Some(6), None).is_err());
    assert!(rate_entry(&lib, "missing:id", Some(3), None).is_err());
    let reset = rate_entry(&lib, "preset:brick_wall", Some(0), Some(false)).unwrap();
    assert_eq!(reset.stars, 0);
    assert!(!reset.favourite);
}

#[test]
fn library_pack_round_trips_real_projects_and_thumbnails() {
    let lib = temp_dir("pack-lib");
    let source = workspace_root().join("examples/library");
    let index = scan_library(&source, &lib).unwrap();
    let _ = refresh_thumbnails(&lib, &index, 64).unwrap();
    let pack_dir = temp_dir("pack-out");
    let pack = export_library_pack(
        &lib,
        &index,
        &["preset:brick_wall".to_string(), "preset:marble".to_string()],
        &pack_dir,
    )
    .unwrap();
    assert_eq!(pack.format, "glaze-library-pack");
    assert_eq!(pack.entries.len(), 2);
    assert!(pack.entries.iter().all(|e| e.thumbnail_file.is_some()));
    let into = temp_dir("pack-import");
    let written = import_library_pack(&pack_dir, &into).unwrap();
    assert_eq!(written.len(), 2);
    for path in &written {
        load_validated(path).unwrap();
    }
    let imported = load_validated(&written[0]).unwrap();
    let original = load_entry_project(find_entry(&index, "preset:brick_wall").unwrap()).unwrap();
    assert_eq!(imported.name, original.name);
    assert_eq!(imported.nodes.len(), original.nodes.len());
    assert!(into.join("brick_wall_thumb.png").exists());
    assert!(import_library_pack(&into, &temp_dir("bad-import")).is_err());
}

#[test]
fn batch_resume_logs_and_progress_work_by_job_id() {
    let dir = temp_dir("batch-resume");
    let project = workspace_root().join("examples/materials/brick_wall.glaze");
    let jobs_path = dir.join("jobs.json");
    let jobs = serde_json::json!({
        "jobs": [
            {"id": "one", "project": project.display().to_string(), "out": "out/one", "target": "generic", "format": "png8", "size": 64, "maps": ["basecolor"]},
            {"id": "two", "project": project.display().to_string(), "out": "out/two", "target": "generic", "format": "png8", "size": 64, "maps": ["basecolor"]}
        ]
    });
    std::fs::write(&jobs_path, serde_json::to_string_pretty(&jobs).unwrap()).unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let events_cb = events.clone();
    let log_dir = dir.join("logs");
    let opts = BatchRunOptions {
        resume: false,
        log_dir: Some(log_dir.clone()),
        progress: Some(Arc::new(move |event: BatchProgress| {
            events_cb.lock().unwrap().push(event);
        })),
        report_path: None,
    };
    let first = run_batch_file_with_options(&jobs_path, 2, None, &opts).unwrap();
    assert_eq!(first.ok, 2);
    assert!(first.jobs.iter().all(|j| !j.resumed));
    assert_eq!(events.lock().unwrap().len(), 4);
    assert!(log_dir.join("one.log").exists());
    assert!(log_dir.join("two.log").exists());
    let log = std::fs::read_to_string(log_dir.join("one.log")).unwrap();
    assert!(log.contains("status: ok"));
    assert!(log.contains("file: basecolor.png"));

    let resume_opts = BatchRunOptions {
        resume: true,
        log_dir: Some(log_dir.clone()),
        progress: None,
        report_path: None,
    };
    let second = run_batch_file_with_options(&jobs_path, 2, None, &resume_opts).unwrap();
    assert_eq!(second.ok, 2);
    assert!(second.jobs.iter().all(|j| j.resumed));
    assert_eq!(second.jobs[0].files, first.jobs[0].files);
    let log = std::fs::read_to_string(log_dir.join("two.log")).unwrap();
    assert!(log.contains("resumed: true"));

    // Delete one output: only that job re-runs on the next resume.
    std::fs::remove_file(dir.join("out/one/basecolor.png")).unwrap();
    let third = run_batch_file_with_options(&jobs_path, 2, None, &resume_opts).unwrap();
    assert!(!third.jobs[0].resumed);
    assert!(third.jobs[1].resumed);
    assert_eq!(third.jobs[0].status, BatchJobStatus::Ok);
    let loaded = load_batch_report(&jobs_path).unwrap();
    assert_eq!(loaded.ok, 2);
}
