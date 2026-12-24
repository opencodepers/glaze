//! v3.1.0 MCP checks: namespace-aware cache list, prune and clear tools.

use serde_json::json;
use std::path::PathBuf;

#[test]
fn mcp_cache_namespace_tools_list_prune_and_clear() {
    let dir: PathBuf = std::env::temp_dir().join(format!(
        "glaze-mcp-v310-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cache = dir.join("cache");
    std::env::set_var("GLAZE_INCREMENTAL_CACHE_DIR", &cache);

    let defs = glaze_mcp::tool_definitions();
    for name in ["glaze_cache_list", "glaze_cache_prune", "glaze_cache_clear"] {
        assert!(defs.iter().any(|d| d["name"] == name), "missing {name}");
    }
    let cache_tool = defs
        .iter()
        .find(|d| d["name"] == "glaze_cache")
        .expect("glaze_cache");
    let actions = serde_json::to_string(&cache_tool["inputSchema"]["properties"]["action"]).unwrap();
    for action in ["info", "list", "prune", "clear"] {
        assert!(actions.contains(action), "{actions}");
    }

    let painted = dir.join("painted.glaze");
    let engine = dir.join("engine.glaze");
    for (path, preset) in [(&painted, "painted_metal"), (&engine, "engine_trim")] {
        glaze_mcp::call_tool(
            "glaze_create_project",
            &json!({"path": path.to_string_lossy(), "preset": preset, "resolution": 64}),
        )
        .expect("create project");
        glaze_mcp::call_tool(
            "glaze_eval_incremental",
            &json!({"path": path.to_string_lossy(), "size": 64, "passes": 1, "threads": 2}),
        )
        .expect("warm project cache");
    }

    let list = glaze_mcp::call_tool("glaze_cache_list", &json!({})).expect("cache list");
    let namespaces = list["namespaces"].as_array().unwrap();
    assert_eq!(namespaces.len(), 2, "{list}");
    let painted_ns = namespaces
        .iter()
        .find(|n| n["project"].as_str().unwrap().contains("Painted"))
        .expect("painted namespace");
    let engine_ns = namespaces
        .iter()
        .find(|n| n["project"].as_str().unwrap().contains("Engine"))
        .expect("engine namespace");
    let painted_name = painted_ns["project"].as_str().unwrap().to_string();
    let engine_files = engine_ns["files"].as_u64().unwrap();
    let painted_files = painted_ns["files"].as_u64().unwrap();

    // glaze_cache action=list matches list tool.
    let via_action = glaze_mcp::call_tool("glaze_cache", &json!({"action": "list"})).unwrap();
    assert_eq!(via_action["namespaces"].as_array().unwrap().len(), 2);

    let pruned =
        glaze_mcp::call_tool("glaze_cache_prune", &json!({"project": painted_name})).unwrap();
    assert!(pruned["files_removed"].as_u64().unwrap() >= 1, "{pruned}");

    let after_prune = glaze_mcp::call_tool("glaze_cache_list", &json!({})).unwrap();
    let engine_after = after_prune["namespaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["project"].as_str().unwrap().contains("Engine"))
        .unwrap();
    assert_eq!(engine_after["files"].as_u64().unwrap(), engine_files);

    let selected = glaze_mcp::call_tool(
        "glaze_cache_clear",
        &json!({"project": painted_name}),
    )
    .unwrap();
    assert!(selected["files_removed"].as_u64().unwrap() > 0, "{selected}");
    assert!(painted_files > 0);
    let after_clear = glaze_mcp::call_tool("glaze_cache_list", &json!({})).unwrap();
    let remaining = after_clear["namespaces"].as_array().unwrap();
    assert_eq!(remaining.len(), 1, "{after_clear}");
    assert_eq!(remaining[0]["project"].as_str().unwrap(), engine_ns["project"].as_str().unwrap());

    let all = glaze_mcp::call_tool("glaze_cache_clear", &json!({})).unwrap();
    assert!(all["incremental"]["files_removed"].as_u64().unwrap() > 0, "{all}");
    let empty = glaze_mcp::call_tool("glaze_cache_list", &json!({})).unwrap();
    assert_eq!(empty["namespaces"].as_array().unwrap().len(), 0, "{empty}");

    let err = glaze_mcp::call_tool("glaze_cache_clear", &json!({"project": "nope"})).unwrap_err();
    let msg = err.one_line();
    assert!(msg.contains("namespace") || msg.contains("no cache"), "{msg}");

    std::env::remove_var("GLAZE_INCREMENTAL_CACHE_DIR");
    let _ = std::fs::remove_dir_all(&dir);
}
