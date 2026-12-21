//! v1.1.0 core checks: multi-threaded inside-job evaluation and library watch snapshots.

use glaze_core::eval::{default_eval_threads, evaluate_with_threads};
use glaze_core::graph::save_project;
use glaze_core::library::{scan_library, source_snapshot};
use glaze_core::presets::{load_preset, PRESETS};
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glaze-v110-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn parallel_evaluation_matches_serial_evaluation_bit_for_bit() {
    assert!(default_eval_threads() >= 1);
    for preset in [
        "brick_wall",
        "engine_trim",
        "terrain_material",
        "painted_metal",
    ] {
        let project = load_preset(preset).unwrap_or_else(|| panic!("missing preset {preset}"));
        let serial = evaluate_with_threads(&project, Some(96), 1).unwrap();
        for threads in [2usize, 4, 8] {
            let parallel = evaluate_with_threads(&project, Some(96), threads).unwrap();
            assert_eq!(
                serial.order, parallel.order,
                "{preset}: node order must not depend on thread count"
            );
            assert_eq!(
                serial.outputs, parallel.outputs,
                "{preset}: every node output must be bit-identical with {threads} threads"
            );
            for ((key, a), (_, b)) in serial.material.maps().iter().zip(parallel.material.maps()) {
                assert_eq!(
                    **a, *b,
                    "{preset}: map {key} must be bit-identical with {threads} threads"
                );
            }
        }
    }
}

#[test]
fn every_preset_evaluates_identically_with_one_and_four_threads() {
    for preset in PRESETS {
        let project = load_preset(preset.id).unwrap();
        let serial = evaluate_with_threads(&project, Some(64), 1).unwrap();
        let parallel = evaluate_with_threads(&project, Some(64), 4).unwrap();
        assert_eq!(serial.outputs, parallel.outputs, "preset {}", preset.id);
    }
}

#[test]
fn library_source_snapshot_tracks_add_modify_remove() {
    let dir = temp_dir("watch");
    let out = dir.join("watched");
    std::fs::create_dir_all(&out).unwrap();
    let project = load_preset("brick_wall").unwrap();
    let a = out.join("a.glaze");
    save_project(&a, &project).unwrap();

    let s1 = source_snapshot(&out).unwrap();
    assert_eq!(
        s1,
        source_snapshot(&out).unwrap(),
        "snapshot must be deterministic"
    );

    let b = out.join("sub").join("b.glaze");
    std::fs::create_dir_all(b.parent().unwrap()).unwrap();
    save_project(&b, &project).unwrap();
    let s2 = source_snapshot(&out).unwrap();
    assert_ne!(s1, s2, "adding a project must change the snapshot");

    let mut edited = project.clone();
    edited.resolution = 1024;
    save_project(&a, &edited).unwrap();
    let s3 = source_snapshot(&out).unwrap();
    assert_ne!(s2, s3, "editing a project must change the snapshot");

    std::fs::remove_file(&b).unwrap();
    let s4 = source_snapshot(&out).unwrap();
    assert_ne!(s3, s4, "removing a project must change the snapshot");

    // Missing source folders are an empty snapshot, not an error.
    assert_eq!(
        source_snapshot(&dir.join("missing")).unwrap(),
        source_snapshot(&dir.join("also_missing")).unwrap()
    );
}

#[test]
fn source_snapshot_ignores_non_project_files_and_hidden_folders() {
    let dir = temp_dir("watch-ignore");
    let out = dir.join("watched");
    std::fs::create_dir_all(&out).unwrap();
    let project = load_preset("brick_wall").unwrap();
    save_project(out.join("a.glaze"), &project).unwrap();
    let before = source_snapshot(&out).unwrap();
    std::fs::write(out.join("notes.txt"), "not a project").unwrap();
    std::fs::create_dir_all(out.join(".cache")).unwrap();
    save_project(out.join(".cache").join("hidden.glaze"), &project).unwrap();
    assert_eq!(before, source_snapshot(&out).unwrap());

    // Scan still returns presets plus the one project in an empty folder.
    let lib = temp_dir("watch-lib");
    let index = scan_library(&out, &lib).unwrap();
    let projects = index
        .entries
        .iter()
        .filter(|e| e.kind == glaze_core::library::LibraryKind::Project)
        .count();
    assert_eq!(projects, 1);
    let _ = workspace_root();
}
