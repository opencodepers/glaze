//! v3.9.0 MCP tests: glaze_profile_graph schema, report and stable reruns.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn strip_timings(mut v: Value) -> Value {
    fn strip(v: &mut Value) {
        match v {
            Value::Object(map) => {
                for key in [
                    "graph_total_ms",
                    "node_total_ms",
                    "parallel_share_percent",
                    "cache_hit_ms",
                    "cache_store_ms",
                    "time_ms",
                    "share_percent",
                    "suggestion",
                    "suggestions",
                    "hotspots",
                ] {
                    map.remove(key);
                }
                for value in map.values_mut() {
                    strip(value);
                }
            }
            Value::Array(items) => {
                for item in items {
                    strip(item);
                }
            }
            _ => {}
        }
    }
    strip(&mut v);
    v
}

#[test]
fn v390_tool_definitions_include_profile_graph_with_documented_schema() {
    let defs = glaze_mcp::tool_definitions();
    assert_eq!(defs.len(), glaze_mcp::TOOL_COUNT);
    assert_eq!(glaze_mcp::TOOL_COUNT, 104);
    let def = defs
        .iter()
        .find(|d| d["name"] == "glaze_profile_graph")
        .expect("glaze_profile_graph definition");
    let desc = def["description"].as_str().unwrap();
    assert!(
        desc.contains("wall time per node") && desc.contains("byte") && desc.contains("hotspot"),
        "{desc}"
    );
    let props = &def["inputSchema"]["properties"];
    let required: Vec<&str> = def["inputSchema"]["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(required, vec!["path"]);
    assert!(props["path"].is_object());
    assert_eq!(props["size"]["minimum"], 64);
    assert_eq!(props["size"]["maximum"], 4096);
    assert_eq!(props["top"]["default"], 8);
    assert_eq!(props["top"]["minimum"], 1);
    assert!(props["map"]["description"]
        .as_str()
        .unwrap()
        .contains("basecolor"));

    let docs = glaze_mcp::tools_markdown();
    assert!(docs.contains("`glaze_profile_graph`"), "docs list the tool");
    assert!(docs.contains("## Node profiler (v3.9.0)"), "docs have v3.9 section");
    assert!(docs.contains("104 tools"), "docs header has the tool count");
}

#[test]
fn mcp_profile_graph_returns_stable_report_and_validates_maps() {
    std::env::set_var("GLAZE_INCREMENTAL_CACHE", "0");
    let file = root().join("examples/materials/painted_metal.glaze");
    let path = file.to_string_lossy().to_string();
    let first = glaze_mcp::call_tool(
        "glaze_profile_graph",
        &json!({
            "path": path,
            "size": 64,
            "map": "height",
            "top": 4
        }),
    )
    .unwrap();
    assert_eq!(first["path"], path);
    assert_eq!(first["project"], "Painted Metal");
    assert_eq!(first["resolution"], 64);
    assert!(first["graph_total_ms"].as_f64().unwrap() > 0.0);
    assert!(first["node_total_ms"].as_f64().unwrap() > 0.0);
    let nodes = first["nodes"].as_array().unwrap();
    assert_eq!(first["total_nodes"].as_u64().unwrap() as usize, nodes.len());
    assert_eq!(first["evaluated_nodes"].as_u64().unwrap() as usize, nodes.len());
    assert_eq!(first["cached_nodes"], 0);
    assert_eq!(first["cache_hits"], 0);
    for (i, n) in nodes.iter().enumerate() {
        assert_eq!(n["order"].as_u64().unwrap() as usize, i);
        assert!(n["time_ms"].as_f64().unwrap() >= 0.0);
        assert!(n["inputs"].is_array());
    }
    let hotspots = first["hotspots"].as_array().unwrap();
    assert_eq!(hotspots.len(), 4);
    assert_eq!(first["suggestions"].as_array().unwrap().len(), 4);
    assert!(hotspots
        .iter()
        .all(|h| h["suggestion"].as_str().unwrap().contains("Node '")
            || h["suggestion"].as_str().unwrap().contains("Heavy node '")));
    let maps = first["map_hashes"].as_array().unwrap();
    assert_eq!(maps.len(), 1);
    assert_eq!(maps[0]["map"], "height");
    assert_eq!(maps[0]["sha256"].as_str().unwrap().len(), 64);

    // A second call is identical apart from timings and map hashes stay pinned.
    let second = glaze_mcp::call_tool(
        "glaze_profile_graph",
        &json!({
            "path": path,
            "size": 64,
            "map": "height",
            "top": 4
        }),
    )
    .unwrap();
    assert_eq!(strip_timings(first.clone()), strip_timings(second.clone()));
    assert_eq!(first["map_hashes"], second["map_hashes"]);

    // The profiled map hash matches a normal evaluation's samples.
    let project = glaze_core::graph::load_project(&file).unwrap();
    let ev = glaze_core::eval::evaluate_with_threads(&project, Some(64), 1).unwrap();
    let hash = glaze_core::profile::map_sample_sha256(ev.material.map("height").unwrap());
    assert_eq!(first["map_hashes"][0]["sha256"], hash);

    let err = glaze_mcp::call_tool(
        "glaze_profile_graph",
        &json!({"path": path, "map": "bogus"}),
    )
    .unwrap_err();
    assert!(err.message.contains("unknown map"), "{}", err.message);
    let err = glaze_mcp::call_tool(
        "glaze_profile_graph",
        &json!({"path": path, "map": "packed"}),
    )
    .unwrap_err();
    assert!(err.message.contains("not produced"), "{}", err.message);
}
