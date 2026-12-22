//! v2.0.0 features: cross-project plugin packs, free-form nested group editing,
//! and the resumable render queue.

use glaze_core::eval::evaluate;
use glaze_core::graph::{load_project, save_project};
use glaze_core::groups;
use glaze_core::packs::{self, PACK_VERSION};
use glaze_core::queue;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v200-{}-{}-{}",
        label,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn copy_dir_all(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            copy_dir_all(&path, &dst.join(entry.file_name()));
        } else {
            std::fs::copy(&path, dst.join(entry.file_name())).unwrap();
        }
    }
}

#[test]
fn studio_example_pack_installs_lists_enables_disables_and_removes() {
    let lib = temp_dir("pack-lib");
    let studio = workspace_root().join("examples/packs/studio");
    let pack = packs::install_pack(&studio, &lib).unwrap();
    assert_eq!(pack.id, "studio");
    assert!(pack.enabled);
    assert_eq!(pack.materials.len(), 2);
    assert_eq!(pack.groups.len(), 1);
    assert_eq!(pack.node_presets.len(), 1);
    assert_eq!(pack.plugins.len(), 1);
    assert_eq!(pack.plugins[0].id, "studio_tiles");
    assert_eq!(packs::PACK_VERSION, PACK_VERSION);
    assert_eq!(PACK_VERSION, 2);

    let listed = packs::list_packs(&lib).unwrap();
    assert_eq!(listed.len(), 1);
    assert!(listed[0].enabled);
    assert_eq!(listed[0].plugins.len(), 1);
    let entries = packs::pack_entries(&listed[0]);
    assert!(entries.iter().any(|e| e.contains("studio_tiles")));

    // Enabled pack plugin specs are handed to the plugin loader.
    let specs = packs::enabled_pack_plugin_specs(&lib);
    assert_eq!(specs.len(), 1);
    assert!(specs[0].ends_with("plugins/studio_tiles.json"));
    let spec = glaze_core::plugins::validate_plugin_file(&specs[0]).unwrap();
    assert_eq!(spec.id, "studio_tiles");
    assert_eq!(spec.nodes.len(), 1);
    assert_eq!(spec.nodes[0].id, "plugin_studio_tiles");

    // Disable keeps the pack installed but stops loading its plugins.
    let disabled = packs::set_pack_enabled(&lib, "studio", false).unwrap();
    assert!(!disabled.enabled);
    assert!(!packs::list_packs(&lib).unwrap()[0].enabled);
    assert!(packs::enabled_pack_plugin_specs(&lib).is_empty());
    let state = std::fs::read_to_string(lib.join("pack-state.json")).unwrap();
    assert!(state.contains("studio"));

    // Enable loads the specs again.
    let enabled = packs::set_pack_enabled(&lib, "studio", true).unwrap();
    assert!(enabled.enabled);
    assert_eq!(packs::enabled_pack_plugin_specs(&lib).len(), 1);

    // Unknown pack fails cleanly.
    assert!(packs::set_pack_enabled(&lib, "missing", false).is_err());

    let removed = packs::remove_pack(&lib, "studio").unwrap();
    assert_eq!(removed.id, "studio");
    assert!(packs::list_packs(&lib).unwrap().is_empty());
    assert!(packs::enabled_pack_plugin_specs(&lib).is_empty());
    let state = std::fs::read_to_string(lib.join("pack-state.json")).unwrap();
    assert!(!state.contains("studio"));
}

#[test]
fn bad_or_conflicting_packs_are_rejected_and_change_nothing() {
    let lib = temp_dir("pack-errors");
    let studio = workspace_root().join("examples/packs/studio");
    packs::install_pack(&studio, &lib).unwrap();
    let before: Vec<String> = std::fs::read_dir(lib.join("packs"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();

    // Bad pack: manifest references a missing plugin spec.
    let bad = temp_dir("bad-pack");
    copy_dir_all(&studio, &bad);
    std::fs::remove_file(bad.join("plugins/studio_tiles.json")).unwrap();
    let err = packs::install_pack(&bad, &lib).unwrap_err();
    assert!(
        err.message.contains("studio_tiles.json") || err.message.contains("plugin"),
        "unexpected error: {}",
        err.message
    );

    // Bad pack: unknown manifest field.
    let unknown = temp_dir("unknown-field");
    copy_dir_all(&studio, &unknown);
    let manifest = std::fs::read_to_string(unknown.join("pack.json")).unwrap();
    std::fs::write(
        unknown.join("pack.json"),
        manifest.replace(
            "\"format\": \"glaze-pack\",",
            "\"format\": \"glaze-pack\", \"mystery\": 1,",
        ),
    )
    .unwrap();
    assert!(packs::install_pack(&unknown, &lib).is_err());

    // Conflicting pack: different pack id, same plugin id.
    let rival = temp_dir("rival-pack");
    copy_dir_all(&studio, &rival);
    let manifest = std::fs::read_to_string(rival.join("pack.json")).unwrap();
    std::fs::write(
        rival.join("pack.json"),
        manifest.replace("\"id\": \"studio\",", "\"id\": \"rival\","),
    )
    .unwrap();
    let err = packs::install_pack(&rival, &lib).unwrap_err();
    assert!(
        err.message.contains("studio_tiles") || err.message.contains("conflict"),
        "unexpected error: {}",
        err.message
    );

    // Nothing changed on disk.
    let after: Vec<String> = std::fs::read_dir(lib.join("packs"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    let mut a = before.clone();
    let mut b = after.clone();
    a.sort();
    b.sort();
    assert_eq!(a, b);
    assert_eq!(packs::list_packs(&lib).unwrap().len(), 1);
    assert!(packs::list_packs(&lib).unwrap()[0].enabled);

    // v1 manifests cannot carry plugins.
    let v1 = temp_dir("v1-pack");
    copy_dir_all(&studio, &v1);
    let manifest = std::fs::read_to_string(v1.join("pack.json")).unwrap();
    std::fs::write(
        v1.join("pack.json"),
        manifest.replace("\"version\": 2,", "\"version\": 1,"),
    )
    .unwrap();
    let err = packs::install_pack(&v1, &lib).unwrap_err();
    assert!(
        err.message.contains("plugin") || err.message.contains("version"),
        "{}",
        err.message
    );
}

#[test]
fn nested_group_free_form_editing_round_trips_losslessly() {
    let mut project = glaze_core::presets::load_preset("terrain_material").unwrap();
    assert_eq!(project.version, 4);
    let stone = project
        .groups
        .iter()
        .find(|g| g.id == "stone_base")
        .unwrap()
        .clone();
    let selected: Vec<String> = stone.nodes.iter().map(|n| n.id.clone()).collect();
    let created =
        groups::create_group_in_definition(&mut project, "stone_base", &selected, "Inner Core")
            .unwrap();
    assert!(project.groups.iter().any(|g| g.id == created.group_id));
    let parent = project
        .groups
        .iter()
        .find(|g| g.id == "stone_base")
        .unwrap();
    assert!(parent
        .nodes
        .iter()
        .any(|n| n.id == created.node_id && n.node_type == "group"));
    assert!(project.validate().is_empty(), "{:?}", project.validate());
    let expanded = groups::expand_groups(&project).unwrap();
    assert!(expanded.nodes.iter().all(|n| n.node_type != "group"));
    assert!(expanded.validate().is_empty(), "{:?}", expanded.validate());
    evaluate(&expanded, Some(64)).unwrap();

    // Rename the nested group definition.
    groups::rename_group(
        &mut project,
        &created.group_id,
        "Core Inner",
        Some("nested core"),
    )
    .unwrap();
    let def = project
        .groups
        .iter()
        .find(|g| g.id == created.group_id)
        .unwrap()
        .clone();
    assert_eq!(def.name, "Core Inner");
    assert_eq!(def.description, "nested core");
    assert!(groups::rename_group(&mut project, &created.group_id, "  ", None).is_err());

    // Expose a new output port that is not exposed yet, reorder it, then unexpose it.
    let reg = glaze_core::plugins::active_registry();
    let mut candidate: Option<(String, String)> = None;
    for n in &def.nodes {
        if let Some(ports) = glaze_core::groups::node_inputs(&project, n, &reg) {
            for port in ports {
                let already = def
                    .inputs
                    .iter()
                    .any(|gp| gp.node == n.id && gp.port == port.name);
                if !already {
                    candidate = Some((n.id.clone(), port.name));
                    break;
                }
            }
        }
        if candidate.is_some() {
            break;
        }
    }
    let (out_node, out_port) = candidate.expect("nested group has an unexposed input port");
    let name = groups::expose_port(
        &mut project,
        &created.group_id,
        true,
        &out_node,
        &out_port,
        Some("extra_out"),
    )
    .unwrap();
    assert_eq!(name, "extra_out");
    let def = project
        .groups
        .iter()
        .find(|g| g.id == created.group_id)
        .unwrap()
        .clone();
    let names: Vec<String> = def.inputs.iter().map(|p| p.name.clone()).collect();
    let pos = names.iter().position(|n| n == "extra_out").unwrap();
    let _ = pos;
    groups::reorder_exposed_ports(&mut project, &created.group_id, true, "extra_out", 0).unwrap();
    let def = project
        .groups
        .iter()
        .find(|g| g.id == created.group_id)
        .unwrap();
    assert_eq!(def.inputs[0].name, "extra_out");
    // Moving outside the list is rejected and changes nothing.
    assert!(
        groups::reorder_exposed_ports(&mut project, &created.group_id, true, "extra_out", 99)
            .is_err()
    );
    groups::unexpose_port(&mut project, &created.group_id, true, "extra_out").unwrap();
    let def = project
        .groups
        .iter()
        .find(|g| g.id == created.group_id)
        .unwrap();
    assert!(!def.inputs.iter().any(|p| p.name == "extra_out"));
    assert!(project.validate().is_empty(), "{:?}", project.validate());

    // Save and reopen with no loss.
    let dir = temp_dir("nested-save");
    let path = dir.join("nested.glaze");
    save_project(&path, &project).unwrap();
    let reopened = load_project(&path).unwrap();
    assert_eq!(reopened.version, 4);
    assert_eq!(reopened.groups, project.groups);
    assert_eq!(reopened.nodes, project.nodes);
    assert_eq!(reopened.connections, project.connections);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"version\": 4"));

    // Dissolve the nested group: instances flatten into the parent definition.
    let ids = groups::dissolve_group(&mut project, &created.group_id).unwrap();
    assert!(!ids.is_empty());
    assert!(!project.groups.iter().any(|g| g.id == created.group_id));
    assert!(project.validate().is_empty(), "{:?}", project.validate());
    let expanded = groups::expand_groups(&project).unwrap();
    assert!(evaluate(&expanded, Some(64)).is_ok());
    // Dissolving a missing group is an error and changes nothing.
    let snapshot = project.clone();
    assert!(groups::dissolve_group(&mut project, "no_such_group").is_err());
    assert_eq!(project.groups, snapshot.groups);
}

fn tiny_queue(dir: &Path) -> PathBuf {
    let marble = workspace_root().join("examples/materials/marble.glaze");
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    std::fs::copy(&marble, dir.join("docs/marble.glaze")).unwrap();
    let queue_text = r#"{
      "format": "glaze-queue",
      "version": 1,
      "jobs": [
        {"id": "first", "document": "docs/marble.glaze", "out": "out/first", "target": "generic", "format": "png8", "size": 64, "maps": ["basecolor", "normal"]},
        {"id": "second", "document": "docs/marble.glaze", "out": "out/second", "target": "unity", "format": "png8", "size": 64, "maps": ["basecolor"]}
      ]
    }"#;
    let queue_path = dir.join("jobs.json");
    std::fs::write(&queue_path, queue_text).unwrap();
    queue_path
}

#[test]
fn queue_runs_progresses_stops_and_resumes_with_real_summary() {
    let dir = temp_dir("queue");
    let queue_path = tiny_queue(&dir);
    let state_path = queue::default_state_path(&queue_path);
    assert!(state_path.ends_with("jobs.state.json"));

    // Bad queue files are rejected with a clear reason.
    let bad = dir.join("bad.json");
    std::fs::write(&bad, r#"{"format":"glaze-queue","version":1,"jobs":[]}"#).unwrap();
    assert!(queue::load_queue_file(&bad).is_err());
    let missing = dir.join("missing.json");
    std::fs::write(
        &missing,
        r#"{"format":"glaze-queue","version":1,"jobs":[{"id":"x","document":"nope.glaze","out":"out/x","target":"generic","format":"png8","size":64}]}"#,
    )
    .unwrap();
    let err = queue::load_queue_file(&missing).unwrap_err();
    assert!(err.message.contains("does not exist"), "{}", err.message);

    // First run: stop after the first job using the cancel flag.
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_in_cb = cancel.clone();
    let progress = Arc::new(move |ev: queue::QueueProgress| {
        if let queue::QueueProgress::Finished { index, .. } = ev {
            if index == 0 {
                cancel_in_cb.store(true, Ordering::SeqCst);
            }
        }
    });
    let first =
        queue::run_queue_file(&queue_path, None, false, Some(cancel), Some(progress)).unwrap();
    assert_eq!(first.total_jobs, 2);
    assert_eq!(first.ok, 1);
    assert_eq!(first.cancelled, 1, "second job cancelled after stop");
    assert_eq!(first.exit_code(), 2);
    assert!(first.jobs[0].output_bytes > 0);
    assert!(!first.jobs[0].files.is_empty());
    assert_eq!(first.jobs[1].status, "cancelled");
    assert!(state_path.is_file());

    let status = queue::queue_status(&queue_path, None).unwrap();
    assert_eq!(status.jobs.len(), 2);
    assert_eq!(status.jobs[0].status, "ok");
    assert_eq!(status.jobs[1].status, "cancelled");

    // Resume: the ok job is reused (resumed) and the cancelled job now runs.
    let second = queue::run_queue_file(&queue_path, None, true, None, None).unwrap();
    assert_eq!(second.total_jobs, 2);
    assert_eq!(second.ok, 2);
    assert_eq!(second.failed, 0);
    assert_eq!(second.exit_code(), 0);
    assert!(second.jobs[0].resumed, "first job reused on resume");
    assert!(!second.jobs[1].resumed);
    assert!(second.total_output_bytes > 0);
    assert!(second.total_export_ms <= second.total_wall_ms);
    for job in &second.jobs {
        assert!(!job.files.is_empty());
        assert!(job
            .files
            .iter()
            .all(|f| dir.join(&job.out).join(&f.name).is_file()));
    }

    // A fresh run (no resume) reruns both jobs.
    let third = queue::run_queue_file(&queue_path, None, false, None, None).unwrap();
    assert_eq!(third.ok, 2);
    assert!(!third.jobs[0].resumed);
    assert_eq!(third.exit_code(), 0);
}
