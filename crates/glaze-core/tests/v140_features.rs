//! v1.4.0 core checks: nested group flatten keeps maps identical, on-disk packs
//! install/list/remove/apply, and the headless worker report path is atomic.

use glaze_core::batch::{run_batch_file_with_options, BatchRunOptions};
use glaze_core::eval::evaluate_with_threads;
use glaze_core::graph::{load_validated, save_project};
use glaze_core::groups::{create_group, expand_groups, flatten_group, GROUP_NODE_TYPE};
use glaze_core::packs::{
    self, apply_node_preset, install_bundled_pack, install_pack, list_packs, material_project,
    remove_pack, validate_pack_dir,
};
use glaze_core::presets::{load_preset, starter_project};
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glaze-v140-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn nested_project() -> glaze_core::graph::Project {
    let mut project = load_preset("terrain_material").unwrap();
    // Inner group holds two group instances (each nests stone_base).
    let inner = create_group(
        &mut project,
        &["lower_stone".to_string(), "upper_stone".to_string()],
        "Stone Pair",
    )
    .unwrap();
    // Outer group nests the inner group plus a plain top-level node.
    let outer = create_group(
        &mut project,
        &[inner.node_id.clone(), "blend_mask".to_string()],
        "Stone Pair Blend",
    )
    .unwrap();
    assert!(project
        .nodes
        .iter()
        .any(|n| n.id == outer.node_id && n.node_type == GROUP_NODE_TYPE));
    assert!(project.groups.len() >= 3);
    project
}

#[test]
fn flatten_nested_groups_keeps_rendered_maps_identical() {
    let mut project = nested_project();
    let before = evaluate_with_threads(&project, Some(64), 2).unwrap();
    let outer_id = project
        .nodes
        .iter()
        .find(|n| n.node_type == GROUP_NODE_TYPE && n.group.as_deref() == Some("stone_pair_blend"))
        .map(|n| n.id.clone())
        .expect("outer group instance");
    let plain = flatten_group(&mut project, &outer_id).unwrap();
    assert!(
        plain.len() >= 5,
        "flatten should bake nested nodes: {plain:?}"
    );
    assert!(project.validate_strict().is_ok());
    assert!(project.nodes.iter().all(|n| n.node_type != GROUP_NODE_TYPE));
    assert!(
        project.groups.is_empty(),
        "unused group definitions are pruned: {:?}",
        project.groups.iter().map(|g| &g.id).collect::<Vec<_>>()
    );

    let after = evaluate_with_threads(&project, Some(64), 2).unwrap();
    let before_maps: Vec<_> = before.material.maps().into_iter().collect();
    let after_maps: Vec<_> = after.material.maps().into_iter().collect();
    assert_eq!(before_maps.len(), after_maps.len());
    for ((key, a), (key2, b)) in before_maps.iter().zip(after_maps.iter()) {
        assert_eq!(key, key2, "map key order changed");
        assert_eq!(**a, **b, "map {key} changed after flatten");
    }

    // The fully expanded view is also identical, proving flatten and expand agree.
    let expanded = expand_groups(&nested_project()).unwrap();
    let expanded_maps = evaluate_with_threads(&expanded, Some(64), 2).unwrap();
    for ((key, a), (_, b)) in after_maps.iter().zip(expanded_maps.material.maps().iter()) {
        assert_eq!(**a, **b, "flatten vs expand map {key}");
    }
}

#[test]
fn flatten_single_inner_group_and_saved_file_reloads() {
    let dir = temp_dir("flatten-save");
    let mut project = nested_project();
    let outer_id = project
        .nodes
        .iter()
        .find(|n| n.node_type == GROUP_NODE_TYPE)
        .map(|n| n.id.clone())
        .expect("outer group instance");
    let before = evaluate_with_threads(&project, Some(64), 1).unwrap();
    let ids = flatten_group(&mut project, &outer_id).unwrap();
    assert!(ids.iter().any(|id| project.node(id).is_some()));
    let path = dir.join("flattened.glaze");
    save_project(&path, &project).unwrap();
    let reloaded = load_validated(&path).unwrap();
    let after = evaluate_with_threads(&reloaded, Some(64), 1).unwrap();
    for ((key, a), (_, b)) in before
        .material
        .maps()
        .iter()
        .zip(after.material.maps().iter())
    {
        assert_eq!(**a, **b, "reloaded flatten map {key}");
    }
    let err = flatten_group(&mut project, "missing-node").unwrap_err();
    assert!(err.message.contains("missing-node"), "{}", err.message);
}

#[test]
fn bundled_starter_pack_installs_lists_applies_and_removes() {
    let dir = temp_dir("packs");
    let library = dir.join("library");
    assert!(list_packs(&library).unwrap().is_empty());

    let installed = install_bundled_pack(&library).unwrap();
    assert_eq!(installed.id, "starter");
    assert_eq!(installed.materials.len(), 2);
    assert_eq!(installed.groups.len(), 1);
    assert_eq!(installed.node_presets.len(), 2);
    assert!(library.join("packs/starter/pack.json").is_file());

    let listed = list_packs(&library).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, "starter");
    let found = packs::find_pack(&library, "starter").unwrap();
    assert_eq!(found.name, "Glaze Starter Pack");

    // Both material presets load, validate and evaluate.
    for material_id in ["marble", "copper_patina"] {
        let project = material_project(&found, material_id).unwrap();
        assert!(project.validate_strict().is_ok());
        let evaluated = evaluate_with_threads(&project, Some(64), 1).unwrap();
        assert_eq!(evaluated.material.base_color.width, 64);
    }
    assert!(material_project(&found, "nope").is_err());
    assert!(library
        .join("packs/starter/groups/stone_base.glaze")
        .is_file());
    assert!(library
        .join("packs/starter/thumbs/stone_base.png")
        .is_file());

    // Apply both node presets to matching nodes and reject a mismatched type.
    let mut project = load_preset("brick_wall").unwrap();
    let noise_id = project
        .nodes
        .iter()
        .find(|n| n.node_type == "value_noise")
        .map(|n| n.id.clone())
        .expect("brick_wall has value_noise");
    let bricks_id = project
        .nodes
        .iter()
        .find(|n| n.node_type == "bricks")
        .map(|n| n.id.clone())
        .expect("brick_wall has bricks");
    apply_node_preset(&mut project, &found, "fine_value_noise", &noise_id).unwrap();
    assert_eq!(
        project.node(&noise_id).unwrap().params.get("scale"),
        Some(&serde_json::json!(24))
    );
    apply_node_preset(&mut project, &found, "shallow_bricks", &bricks_id).unwrap();
    assert_eq!(
        project.node(&bricks_id).unwrap().params.get("rows"),
        Some(&serde_json::json!(6))
    );
    assert!(project.validate_strict().is_ok());
    let err = apply_node_preset(&mut project, &found, "fine_value_noise", &bricks_id).unwrap_err();
    assert!(err.message.contains("value_noise"), "{}", err.message);
    assert!(apply_node_preset(&mut project, &found, "nope", &bricks_id).is_err());
    assert!(apply_node_preset(&mut project, &found, "shallow_bricks", "no_node").is_err());

    // Insert the bundled group preset and check the instance validates.
    let mut target = starter_project("Group Insert", 64);
    let (gid, nid) = packs::insert_group_preset(&mut target, &found, "stone_base", None).unwrap();
    assert_eq!(gid, "stone_base");
    assert!(target.node(&nid).is_some());
    assert!(target.validate_strict().is_ok());
    let (_, nid2) = packs::insert_group_preset(&mut target, &found, "stone_base", None).unwrap();
    assert_ne!(nid, nid2);
    assert_eq!(
        target.groups.len(),
        1,
        "identical group definition is reused"
    );
    assert!(target.validate_strict().is_ok());

    // Reinstall from the repository folder, then remove.
    let source = workspace_root().join("packs/starter");
    validate_pack_dir(&source).unwrap();
    let again = install_pack(&source, &library).unwrap();
    assert_eq!(again.id, "starter");
    assert_eq!(list_packs(&library).unwrap().len(), 1);
    let removed = remove_pack(&library, "starter").unwrap();
    assert_eq!(removed.id, "starter");
    assert!(!library.join("packs/starter").exists());
    assert!(list_packs(&library).unwrap().is_empty());
    assert!(remove_pack(&library, "starter").is_err());
    assert!(remove_pack(&library, "../bad").is_err());
}

#[test]
fn pack_validation_rejects_bad_manifests_and_bad_material_projects() {
    let dir = temp_dir("pack-bad");
    let make = |name: &str, pack_json: serde_json::Value, material: Option<&str>| {
        let pack = dir.join(name);
        std::fs::create_dir_all(pack.join("materials")).unwrap();
        std::fs::write(
            pack.join("pack.json"),
            serde_json::to_string_pretty(&pack_json).unwrap(),
        )
        .unwrap();
        if let Some(m) = material {
            std::fs::write(pack.join("materials/m.glaze"), m).unwrap();
        }
        pack
    };
    let base = serde_json::json!({
        "format": "glaze-pack",
        "version": 1,
        "id": "demo",
        "name": "Demo",
        "materials": [{"id": "mat", "name": "Mat", "project": "materials/m.glaze"}]
    });

    let mut bad = base.clone();
    bad["format"] = serde_json::json!("other");
    assert!(validate_pack_dir(&make("bad-format", bad, None)).is_err());

    let mut bad = base.clone();
    bad["version"] = serde_json::json!(2);
    assert!(validate_pack_dir(&make("bad-version", bad, None)).is_err());

    let mut bad = base.clone();
    bad["id"] = serde_json::json!("Bad Id");
    assert!(validate_pack_dir(&make("bad-id", bad, None)).is_err());

    let mut bad = base.clone();
    bad["materials"][0]["project"] = serde_json::json!("../escape.glaze");
    assert!(validate_pack_dir(&make("traversal", bad, None)).is_err());

    let mut bad = base.clone();
    bad["node_presets"] = serde_json::json!([{
        "id": "p", "name": "P", "node_type": "not_a_node", "params": {}
    }]);
    assert!(validate_pack_dir(&make("unknown-node", bad, None)).is_err());

    let mut bad = base.clone();
    bad["node_presets"] = serde_json::json!([{
        "id": "p", "name": "P", "node_type": "bricks", "params": {"no_such_param": 1}
    }]);
    assert!(validate_pack_dir(&make("unknown-param", bad, None)).is_err());

    let mut bad = base.clone();
    bad["materials"] = serde_json::json!([]);
    assert!(validate_pack_dir(&make("empty", bad, None)).is_err());

    let mut extra = base.clone();
    extra["unexpected"] = serde_json::json!(true);
    assert!(validate_pack_dir(&make("unknown-field", extra, None)).is_err());

    // Missing material file and invalid material project both fail validation.
    assert!(validate_pack_dir(&make("missing-material", base.clone(), None)).is_err());
    assert!(validate_pack_dir(&make(
        "invalid-material",
        base.clone(),
        Some("{\"format\":\"glaze\",\"version\":3,\"name\":\"Bad\"}")
    ))
    .is_err());

    // A folder without pack.json fails clearly.
    let empty = dir.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    assert!(validate_pack_dir(&empty).is_err());
}

#[test]
fn export_graph_and_group_packs_with_thumbnails_and_install_examples() {
    let dir = temp_dir("pack-export");
    let library = dir.join("library");
    let thumb = workspace_root().join("examples/renders/terrain_material_tiled.png");
    let terrain = load_preset("terrain_material").unwrap();

    // Save a whole graph as a material pack with a real thumbnail.
    let graph_dir = dir.join("graph-pack");
    let graph_pack = packs::export_pack_from_project(
        &terrain,
        &graph_dir,
        "terrain_export",
        "Terrain Export",
        "Exported graph",
        None,
        Some(&thumb),
    )
    .unwrap();
    assert_eq!(graph_pack.materials.len(), 1);
    assert_eq!(
        graph_pack.materials[0].thumbnail.as_deref(),
        Some("thumbs/terrain_export.png")
    );
    assert!(graph_dir.join("thumbs/terrain_export.png").is_file());
    assert!(packs::export_pack_from_project(
        &terrain, &graph_dir, "again", "Again", "", None, None
    )
    .is_err());
    let installed = install_pack(&graph_dir, &library).unwrap();
    assert_eq!(installed.id, "terrain_export");
    let loaded = material_project(&installed, "terrain_export").unwrap();
    assert_eq!(loaded.groups.len(), 1);

    // Save one saved group as a group preset pack, install it and insert it.
    let group_dir = dir.join("group-pack");
    let group_pack = packs::export_pack_from_project(
        &terrain,
        &group_dir,
        "stone_group",
        "Stone Group",
        "Saved stone_base group",
        Some("stone_base"),
        Some(&thumb),
    )
    .unwrap();
    assert_eq!(group_pack.groups.len(), 1);
    assert_eq!(group_pack.groups[0].group, "stone_base");
    assert!(packs::export_pack_from_project(
        &terrain,
        &dir.join("bad-group"),
        "bad",
        "Bad",
        "",
        Some("nope"),
        None
    )
    .is_err());
    let installed_group = install_pack(&group_dir, &library).unwrap();
    let mut target = starter_project("Insert Target", 64);
    let before = evaluate_with_threads(&target, Some(64), 1).unwrap();
    let (gid, node_id) = packs::insert_group_preset(
        &mut target,
        &installed_group,
        "stone_group",
        Some([10.0, 20.0]),
    )
    .unwrap();
    assert_eq!(gid, "stone_base");
    assert_eq!(target.node(&node_id).unwrap().position, Some([10.0, 20.0]));
    assert!(target.validate_strict().is_ok());
    let after = evaluate_with_threads(&target, Some(64), 1).unwrap();
    assert_eq!(before.material.base_color, after.material.base_color);
    assert!(packs::insert_group_preset(&mut target, &installed_group, "missing", None).is_err());
    assert_eq!(list_packs(&library).unwrap().len(), 2);
    assert!(packs::export_pack_from_project(
        &terrain,
        &dir.join("bad-id"),
        "Bad Id",
        "Bad",
        "",
        None,
        None
    )
    .is_err());

    // The repository ships two additional example packs beside the bundled starter pack.
    for name in ["metals", "groups"] {
        let source = workspace_root().join("examples/packs").join(name);
        let manifest = validate_pack_dir(&source).unwrap();
        assert!(
            manifest.materials.len() + manifest.groups.len() + manifest.node_presets.len() >= 1
        );
        let installed = install_pack(&source, &library).unwrap();
        assert_eq!(installed.id, name);
    }
    assert_eq!(list_packs(&library).unwrap().len(), 4);
}

#[test]
fn worker_report_path_is_atomic_reusable_and_resume_skips_ok_jobs() {
    let dir = temp_dir("worker");
    let project = dir.join("project.glaze");
    std::fs::copy(
        workspace_root().join("examples/materials/brick_wall.glaze"),
        &project,
    )
    .unwrap();
    let jobs = dir.join("jobs.json");
    let job_file = serde_json::json!({
        "jobs": [
            {
                "id": "one",
                "project": "project.glaze",
                "out": "out_one",
                "target": "generic",
                "format": "png8",
                "size": 64,
                "maps": ["basecolor", "height"]
            },
            {
                "id": "two",
                "project": "project.glaze",
                "out": "out_two",
                "target": "generic",
                "format": "png8",
                "size": 64,
                "maps": ["normal"]
            }
        ]
    });
    std::fs::write(&jobs, serde_json::to_string_pretty(&job_file).unwrap()).unwrap();

    let report_path = dir.join("reports/farm-report.json");
    let logs = dir.join("worker-logs");
    let options = BatchRunOptions {
        resume: false,
        log_dir: Some(logs.clone()),
        progress: None,
        report_path: Some(report_path.clone()),
    };
    let first = run_batch_file_with_options(&jobs, 2, None, &options).unwrap();
    assert_eq!(first.ok, 2);
    assert_eq!(first.failed, 0);
    assert_eq!(first.total_jobs, 2);
    assert!(report_path.is_file());
    assert!(!dir.join("batch-report.json").exists());
    let text = std::fs::read_to_string(&report_path).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(parsed["total_jobs"], 2);
    assert_eq!(parsed["ok"], 2);
    assert_eq!(parsed["jobs"][0]["status"], "ok");
    assert!(logs.join("one.log").is_file());
    assert!(dir.join("out_one").is_dir());
    // No leftover atomic temp files.
    let leftovers: Vec<_> = std::fs::read_dir(report_path.parent().unwrap())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.contains(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "temp files left: {leftovers:?}");

    // Resume reuses both ok jobs from the previous report at the custom path.
    let resumed = run_batch_file_with_options(
        &jobs,
        2,
        None,
        &BatchRunOptions {
            resume: true,
            log_dir: None,
            progress: None,
            report_path: Some(report_path.clone()),
        },
    )
    .unwrap();
    assert_eq!(resumed.ok, 2);
    assert!(
        resumed.jobs.iter().all(|j| j.resumed),
        "resume should reuse ok jobs"
    );
    assert_eq!(resumed.ok, 2);
    assert_eq!(resumed.failed, 0);
}
