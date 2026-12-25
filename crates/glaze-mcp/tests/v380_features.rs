//! v3.8.0 MCP tests: glaze_flatten_stack returns plain node ids and refuses clearly.
use serde_json::json;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn work_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glaze-mcp-v380-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
fn copy_example(dir: &Path, name: &str, dest_name: &str) -> PathBuf {
    let dest = dir.join(dest_name);
    std::fs::copy(root().join("examples/materials").join(name), &dest).unwrap();
    dest
}

#[test]
fn v380_tool_definitions_include_flatten_stack() {
    let defs = glaze_mcp::tool_definitions();
    assert_eq!(defs.len(), glaze_mcp::TOOL_COUNT);
    assert_eq!(glaze_mcp::TOOL_COUNT, 103);
    let def = defs
        .iter()
        .find(|d| d["name"] == "glaze_flatten_stack")
        .expect("glaze_flatten_stack definition");
    let desc = def["description"].as_str().unwrap();
    assert!(desc.contains("layer_blend") && desc.contains("byte-identical"), "{desc}");
    // The legacy baked-material flatten stays available.
    assert!(defs.iter().any(|d| d["name"] == "glaze_flatten_layers"));
}

#[test]
fn mcp_flatten_stack_writes_plain_nodes_and_refuses_cleanly() {
    let work = work_dir("flatten");
    let live = copy_example(&work, "engine_trim.glaze", "engine.glaze");
    let flat = work.join("flat.glaze");
    let report = glaze_mcp::call_tool(
        "glaze_flatten_stack",
        &json!({
            "path": live.to_string_lossy(),
            "out_path": flat.to_string_lossy()
        }),
    )
    .unwrap();
    assert_eq!(report["report"]["layer_count"], 2);
    assert_eq!(report["report"]["active_layers"], 2);
    let ids = report["new_node_ids"].as_array().unwrap();
    assert!(ids.len() >= 3, "helper + blend nodes + final material: {report}");
    let material_id = report["report"]["material_node_id"].as_str().unwrap();
    assert!(ids.iter().any(|id| id.as_str() == Some(material_id)));
    let nodes = report["nodes"].as_array().unwrap();
    assert!(nodes.iter().any(|n| n["type"] == "layer_blend"), "{report}");
    assert!(nodes.iter().all(|n| n["type"] != "baked_material"));
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&flat).unwrap()).unwrap();
    assert!(
        saved
            .get("layers")
            .and_then(|l| l.as_array())
            .map(|l| l.is_empty())
            .unwrap_or(true),
        "flattened file has no layer stack: {saved}"
    );
    assert!(live.exists(), "input kept when out_path is given");

    // Existing output is protected unless overwrite is set.
    let err = glaze_mcp::call_tool(
        "glaze_flatten_stack",
        &json!({
            "path": live.to_string_lossy(),
            "out_path": flat.to_string_lossy()
        }),
    )
    .unwrap_err();
    assert!(err.message.contains("overwrite=true"), "{}", err.message);

    // Stack with no layers: clear refusal and no file mutation.
    let marble = copy_example(&work, "marble.glaze", "marble.glaze");
    let before = std::fs::read(&marble).unwrap();
    let err = glaze_mcp::call_tool(
        "glaze_flatten_stack",
        &json!({ "path": marble.to_string_lossy() }),
    )
    .unwrap_err();
    assert!(err.message.contains("no layer stack"), "{}", err.message);
    assert_eq!(std::fs::read(&marble).unwrap(), before);
}
