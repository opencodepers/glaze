//! v1.0.0 format stability: v1, v2 and v3 fixtures migrate losslessly and
//! render to byte-identical map sets.

use glaze_core::eval::evaluate;
use glaze_core::export::{export_map_set, fnv1a64, NormalConvention};
use glaze_core::graph::{migrate_project_str, parse_project_str, project_to_json, CURRENT_VERSION};
use std::path::PathBuf;

fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/migrations")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn render_hash(project: &glaze_core::graph::Project, label: &str) -> String {
    let ev = evaluate(project, Some(64)).unwrap();
    let dir = std::env::temp_dir().join(format!(
        "glaze-v100-migration-{}-{}",
        label,
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    export_map_set(
        &ev.material,
        label,
        project.seed,
        &dir,
        8,
        NormalConvention::OpenGl,
    )
    .unwrap();
    let mut all = Vec::new();
    for name in [
        "basecolor",
        "height",
        "normal",
        "roughness",
        "metallic",
        "ao",
        "orm",
    ] {
        all.extend(std::fs::read(dir.join(format!("{name}.png"))).unwrap());
    }
    let _ = std::fs::remove_dir_all(&dir);
    format!("{:016x}", fnv1a64(&all))
}

#[test]
fn v1_fixture_migrates_losslessly_to_v3_and_renders_identically() {
    let v1 = fixture("brick_wall_v1.glaze");
    let v3 = fixture("brick_wall_v3.glaze");
    let (project, from) = migrate_project_str(&v1).unwrap();
    assert_eq!(from, 1);
    assert_eq!(project.version, CURRENT_VERSION);
    project.validate_strict().unwrap();
    let migrated_text = project_to_json(&project).unwrap();
    assert!(migrated_text.contains("\"version\": 6"));
    assert!(!migrated_text.contains("\"layers\""));
    let migrated = parse_project_str(&migrated_text).unwrap();
    let baseline = parse_project_str(&v3).unwrap();
    assert_eq!(migrated.nodes, baseline.nodes);
    assert_eq!(migrated.connections, baseline.connections);
    assert_eq!(migrated.layers, baseline.layers);
    assert_eq!(migrated.groups, baseline.groups);
    assert_eq!(migrated.seed, baseline.seed);
    let raw_hash = render_hash(&parse_project_str(&v1).unwrap(), "brick-v1-raw");
    let migrated_hash = render_hash(&migrated, "brick-v1-migrated");
    let baseline_hash = render_hash(&baseline, "brick-v3-baseline");
    assert_eq!(raw_hash, migrated_hash);
    assert_eq!(migrated_hash, baseline_hash);
}

#[test]
fn v2_fixture_keeps_layers_and_migrates_losslessly_to_v3() {
    let v2 = fixture("painted_metal_v2.glaze");
    let v3 = fixture("painted_metal_v3.glaze");
    let (project, from) = migrate_project_str(&v2).unwrap();
    assert_eq!(from, 2);
    assert_eq!(project.version, CURRENT_VERSION);
    assert!(
        !project.layers.is_empty(),
        "v2 fixture keeps its layer stack"
    );
    assert!(project.groups.is_empty(), "v2 fixture has no groups");
    project.validate_strict().unwrap();
    let migrated_text = project_to_json(&project).unwrap();
    assert!(migrated_text.contains("\"version\": 6"));
    assert!(!migrated_text.contains("\"groups\""));
    let migrated = parse_project_str(&migrated_text).unwrap();
    let baseline = parse_project_str(&v3).unwrap();
    assert_eq!(migrated.layers, baseline.layers);
    assert_eq!(migrated.nodes, baseline.nodes);
    assert_eq!(migrated.connections, baseline.connections);
    assert_eq!(migrated.groups, baseline.groups);
    let raw_hash = render_hash(&parse_project_str(&v2).unwrap(), "paint-v2-raw");
    let migrated_hash = render_hash(&migrated, "paint-v2-migrated");
    let baseline_hash = render_hash(&baseline, "paint-v3-baseline");
    assert_eq!(raw_hash, migrated_hash);
    assert_eq!(migrated_hash, baseline_hash);
}

#[test]
fn v3_fixture_migrates_to_current_and_newer_versions_are_rejected() {
    let v3 = fixture("brick_wall_v3.glaze");
    let (project, from) = migrate_project_str(&v3).unwrap();
    assert_eq!(from, 3);
    assert_eq!(project.version, CURRENT_VERSION);
    let canonical = project_to_json(&project).unwrap();
    let expected = v3
        .replace("\r\n", "\n")
        .replace("\"version\": 3", "\"version\": 6");
    assert_eq!(canonical, expected, "v3 fixture lifts to current canonical form");
    let future = v3.replace("\"version\": 3", "\"version\": 7");
    let err = parse_project_str(&future).unwrap_err();
    assert!(err.message.contains("upgrade Glaze"), "{}", err.message);
}
