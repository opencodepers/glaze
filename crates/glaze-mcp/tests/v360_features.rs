//! v3.6.0 MCP tests: graph tidy, unused scan, collapse and strict validation.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn work_dir(tag: &str) -> PathBuf {
    let work = std::env::temp_dir().join(format!(
        "glaze-mcp-v360-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&work).unwrap();
    work
}
fn copy_example(dir: &Path, name: &str) -> PathBuf {
    let dest = dir.join(name);
    std::fs::copy(root().join("examples/nodes/curve_gradient.glaze"), &dest).unwrap();
    dest
}

#[test]
fn v360_tool_definitions_include_graph_ops() {
    let defs = glaze_mcp::tool_definitions();
    assert_eq!(defs.len(), glaze_mcp::TOOL_COUNT);
    assert_eq!(glaze_mcp::TOOL_COUNT, 104);
    for name in ["glaze_graph_tidy", "glaze_graph_unused", "glaze_graph_collapse"] {
        assert!(defs.iter().any(|d| d["name"] == name), "missing {name}");
    }
}

#[test]
fn mcp_graph_tools_tidy_scan_and_collapse() {
    let work = work_dir("ops");
    let path = copy_example(&work, "project.glaze");
    let p = path.to_string_lossy().to_string();

    let report = glaze_mcp::call_tool("glaze_graph_tidy", &json!({ "path": p })).unwrap();
    assert!(report["report"]["layers"].as_u64().unwrap() > 0);
    let again = glaze_mcp::call_tool("glaze_graph_tidy", &json!({ "path": p })).unwrap();
    assert_eq!(again["report"]["moved"], 0);

    let unused = glaze_mcp::call_tool("glaze_graph_unused", &json!({ "path": p })).unwrap();
    assert_eq!(unused["report"]["count"], 0);

    let project = glaze_core::graph::load_project(&path).unwrap();
    let selected: Vec<String> = project
        .nodes
        .iter()
        .filter(|n| matches!(n.node_type.as_str(), "curve_gradient" | "color_ramp"))
        .map(|n| n.id.clone())
        .collect();
    let collapsed = glaze_mcp::call_tool(
        "glaze_graph_collapse",
        &json!({ "path": p, "nodes": selected, "name": "MCP group" }),
    )
    .unwrap();
    assert_eq!(collapsed["report"]["collapsed_nodes"], 2);
    let reloaded = glaze_core::graph::load_project(&path).unwrap();
    assert!(reloaded.groups.iter().any(|g| g.name == "MCP group"));
}

#[test]
fn mcp_rejects_bad_curve_projects_with_failing_index() {
    let work = work_dir("bad");
    let path = copy_example(&work, "bad.glaze");
    let mut value: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let ramp = value["nodes"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|n| n["type"] == "curve_gradient")
        .unwrap();
    ramp["params"]["curve"] = Value::String("0,0;0.5,0.5;0.5,0.8;1,1".to_string());
    std::fs::write(&path, serde_json::to_string_pretty(&value).unwrap()).unwrap();
    let p = path.to_string_lossy().to_string();
    let err = glaze_mcp::call_tool("glaze_graph_unused", &json!({ "path": p }))
        .expect_err("duplicate x must be rejected");
    let msg = err.one_line();
    assert!(msg.contains("index 2") && msg.contains("duplicate"), "{msg}");
}
