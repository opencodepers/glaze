//! v3.8.0 CLI tests: `glaze layers flatten` and plain-node stack flatten.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_glaze")
}
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v380-cli-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
fn run(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(bin())
        .current_dir(root())
        .env("GLAZE_INCREMENTAL_CACHE", "0")
        .args(args)
        .output()
        .expect("spawn glaze");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}
fn example_copy(dir: &Path, name: &str, dest_name: &str) -> PathBuf {
    let dest = dir.join(dest_name);
    std::fs::copy(root().join("examples/materials").join(name), &dest).unwrap();
    dest
}
fn export_maps(project: &Path, out: &Path, size: u32) {
    let (ok, stdout, stderr) = run(&[
        "export",
        &project.to_string_lossy(),
        "--out",
        &out.to_string_lossy(),
        "--size",
        &size.to_string(),
        "--json",
    ]);
    assert!(ok, "export failed: {stdout} {stderr}");
}
fn compare_exports(a: &Path, b: &Path) {
    let mut names: Vec<String> = std::fs::read_dir(a)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".png"))
        .collect();
    names.sort();
    assert_eq!(names.len(), 7, "seven maps exported: {names:?}");
    for name in names {
        let fa = std::fs::read(a.join(&name)).unwrap();
        let fb = std::fs::read(b.join(&name)).unwrap_or_else(|e| panic!("missing {name}: {e}"));
        assert_eq!(fa, fb, "map {name} must be byte-identical before and after flatten");
    }
}

#[test]
fn cli_layers_flatten_writes_plain_nodes_with_json_report_and_identical_maps() {
    let dir = temp_dir("flatten");
    let live = example_copy(&dir, "layered_stone_wall.glaze", "live.glaze");
    let flat = dir.join("flat.glaze");
    let (ok, stdout, stderr) = run(&[
        "layers",
        "flatten",
        &live.to_string_lossy(),
        "--out",
        &flat.to_string_lossy(),
        "--json",
    ]);
    assert!(ok, "layers flatten failed: {stdout} {stderr}");
    let report: Value = serde_json::from_str(&stdout).expect("valid JSON report");
    assert_eq!(report["report"]["layer_count"], 1);
    assert_eq!(report["report"]["active_layers"], 1);
    let new_ids = report["report"]["new_node_ids"].as_array().unwrap();
    assert!(!new_ids.is_empty(), "new node ids returned");
    let material_id = report["report"]["material_node_id"].as_str().unwrap();
    assert!(
        new_ids.iter().any(|id| id.as_str() == Some(material_id)),
        "final material id is in new_node_ids: {report}"
    );
    assert!(report["report"]["nodes_pruned"].as_u64().unwrap() > 0);
    let after: Value =
        serde_json::from_str(&std::fs::read_to_string(&flat).unwrap()).unwrap();
    assert!(after["layers"].as_array().map(|l| l.is_empty()).unwrap_or(true));
    let types: Vec<String> = after["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["type"].as_str().unwrap().to_string())
        .collect();
    assert!(types.iter().any(|t| t == "layer_blend"), "{types:?}");
    assert!(types.iter().all(|t| t != "baked_material"), "{types:?}");
    assert!(types.iter().any(|t| t == "material"), "{types:?}");

    for size in [64u32, 128] {
        let out_live = dir.join(format!("live-{size}"));
        let out_flat = dir.join(format!("flat-{size}"));
        export_maps(&live, &out_live, size);
        export_maps(&flat, &out_flat, size);
        compare_exports(&out_live, &out_flat);
    }

    // Human-readable mode works on another layered preset too.
    let painted = example_copy(&dir, "painted_metal.glaze", "painted.glaze");
    let (ok, stdout, stderr) = run(&["layers", "flatten", &painted.to_string_lossy()]);
    assert!(ok, "flatten in place failed: {stdout} {stderr}");
    assert!(stdout.contains("Flattened 2 layer(s)"), "{stdout}");
    assert!(stdout.contains("layer_blend"), "lists new nodes: {stdout}");
}

#[test]
fn cli_layers_flatten_refuses_unlayered_project_without_writing() {
    let dir = temp_dir("refuse");
    let marble = example_copy(&dir, "marble.glaze", "marble.glaze");
    let before = std::fs::read(&marble).unwrap();
    let (ok, stdout, stderr) = run(&["layers", "flatten", &marble.to_string_lossy()]);
    assert!(!ok, "unlayered project must be refused: {stdout}");
    let combined = format!("{stdout}{stderr}");
    assert!(combined.contains("no layer stack"), "{combined}");
    assert_eq!(std::fs::read(&marble).unwrap(), before, "input untouched on refusal");
}
