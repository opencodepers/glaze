//! v3.6.0 CLI tests: graph tidy/unused/collapse commands, strict curve
//! validation on validate, and byte-identical graph render after a curve edit.
use serde_json::Value;
use std::collections::BTreeMap;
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
        "glaze-v360-cli-{tag}-{}-{}",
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
        .args(args)
        .output()
        .expect("spawn glaze");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}
fn json_out(stdout: &str) -> Value {
    serde_json::from_str(stdout).unwrap_or_else(|e| panic!("invalid JSON: {e}\n{stdout}"))
}
fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap()).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        if p.is_file() {
            out.insert(e.file_name().to_string_lossy().to_string(), std::fs::read(&p).unwrap());
        }
    }
    out
}
fn example_copy(dir: &Path, name: &str) -> PathBuf {
    let src = root().join("examples/nodes/curve_gradient.glaze");
    let dest = dir.join(name);
    std::fs::copy(&src, &dest).unwrap();
    dest
}

#[test]
fn cli_graph_tidy_unused_collapse_end_to_end() {
    let dir = temp_dir("ops");
    let a = example_copy(&dir, "a.glaze");
    let b = example_copy(&dir, "b.glaze");
    let a_s = a.to_string_lossy().to_string();
    let b_s = b.to_string_lossy().to_string();

    let (ok, stdout, stderr) = run(&["graph", "tidy", &a_s, "--in-place", "--json"]);
    assert!(ok, "tidy failed: {stderr}");
    let report = json_out(&stdout);
    assert_eq!(report["moved"], report["nodes"], "first tidy moves every node");
    assert_eq!(report["layers"].as_u64().unwrap() > 0, true);
    let (ok, stdout2, stderr2) = run(&["graph", "tidy", &a_s, "--json"]);
    assert!(ok, "second tidy failed: {stderr2}");
    assert_eq!(json_out(&stdout2)["moved"], 0, "tidy is idempotent");

    // Two fresh copies produce byte-identical tidy output.
    assert!(run(&["graph", "tidy", &a_s, "--in-place"]).0);
    assert!(run(&["graph", "tidy", &b_s, "--in-place"]).0);
    assert_eq!(std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());

    let (ok, stdout, stderr) = run(&["graph", "unused", &a_s, "--json"]);
    assert!(ok, "unused failed: {stderr}");
    let unused = json_out(&stdout);
    assert_eq!(unused["count"], 0, "clean example has no unused nodes");

    let (ok, stdout, stderr) = run(&["graph", "unused", &a_s]);
    assert!(ok, "text unused failed: {stderr}");
    assert!(stdout.contains("No unused nodes"), "{stdout}");

    let project = glaze_core::graph::load_project(&a).unwrap();
    let selected: Vec<String> = project
        .nodes
        .iter()
        .filter(|n| matches!(n.node_type.as_str(), "curve_gradient" | "color_ramp"))
        .map(|n| n.id.clone())
        .collect();
    let ids = selected.join(",");
    let (ok, stdout, stderr) = run(&["graph", "collapse", &a_s, "--nodes", &ids, "--name", "Pair"]);
    assert!(ok, "collapse failed: {stderr}");
    assert!(stdout.contains("Pair") || stdout.contains("pair"), "{stdout}");
    let (ok, _, stderr) = run(&["validate", &a_s]);
    assert!(ok, "collapsed project must validate: {stderr}");
    let collapsed = glaze_core::graph::load_project(&a).unwrap();
    assert!(!collapsed.groups.is_empty());
}

#[test]
fn cli_rejects_invalid_curve_with_index_and_graph_ops_fail() {
    let dir = temp_dir("badcurve");
    let path = example_copy(&dir, "bad.glaze");
    let text = std::fs::read_to_string(&path).unwrap();
    let mut value: Value = serde_json::from_str(&text).unwrap();
    let nodes = value["nodes"].as_array_mut().unwrap();
    let ramp = nodes
        .iter_mut()
        .find(|n| n["type"] == "curve_gradient")
        .expect("curve_gradient node");
    ramp["params"]["curve"] = Value::String("0,0;1,1;0.5,0.5".to_string());
    std::fs::write(&path, serde_json::to_string_pretty(&value).unwrap()).unwrap();
    let p = path.to_string_lossy().to_string();

    let (ok, stdout, stderr) = run(&["validate", &p]);
    let combined = format!("{stdout}\n{stderr}");
    assert!(!ok, "unsorted curve must fail validation");
    assert!(combined.contains("index 2"), "message names failing index: {combined}");
    assert!(combined.contains("unsorted"), "{combined}");

    let (ok, _, _) = run(&["graph", "unused", &p, "--json"]);
    assert!(!ok, "unused must reject an invalid project");

    let mut value: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let ramp = value["nodes"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|n| n["type"] == "curve_gradient")
        .unwrap();
    ramp["params"]["curve"] = Value::String("0,0;0.5,1.4;1,1".to_string());
    std::fs::write(&path, serde_json::to_string_pretty(&value).unwrap()).unwrap();
    let (ok, stdout, stderr) = run(&["validate", &p]);
    let combined = format!("{stdout}\n{stderr}");
    assert!(!ok);
    assert!(combined.contains("index 1") && combined.contains("outside 0..1"), "{combined}");
}

#[test]
fn curve_edited_render_is_byte_identical_on_rerun() {
    let dir = temp_dir("render");
    let path = example_copy(&dir, "edited.glaze");
    let text = std::fs::read_to_string(&path).unwrap();
    let mut value: Value = serde_json::from_str(&text).unwrap();
    let ramp = value["nodes"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|n| n["type"] == "curve_gradient")
        .unwrap();
    ramp["params"]["curve"] = Value::String("0,0;0.25,0.08;0.75,0.92;1,1".to_string());
    std::fs::write(&path, serde_json::to_string_pretty(&value).unwrap()).unwrap();
    let p = path.to_string_lossy().to_string();
    let out_a = dir.join("a");
    let out_b = dir.join("b");
    for out in [&out_a, &out_b] {
        let os = out.to_string_lossy().to_string();
        let (ok, _, stderr) = run(&["render", &p, "--out", &os, "--size", "64", "--no-previews"]);
        assert!(ok, "render failed: {stderr}");
    }
    let a = snapshot(&out_a);
    let b = snapshot(&out_b);
    assert!(a.contains_key("basecolor.png"), "render wrote maps: {:?}", a.keys());
    assert_eq!(a, b, "rerun byte-identical PNG output");
}
