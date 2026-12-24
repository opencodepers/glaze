//! v3.7.0 MCP tests: glaze_map_histogram returns real bins and statistics.
use serde_json::json;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn work_dir(tag: &str) -> PathBuf {
    let work = std::env::temp_dir().join(format!(
        "glaze-mcp-v370-{tag}-{}-{}",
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
    std::fs::copy(root().join("examples/materials/brick_wall.glaze"), &dest).unwrap();
    dest
}

#[test]
fn v370_tool_definitions_include_map_histogram() {
    let defs = glaze_mcp::tool_definitions();
    assert_eq!(defs.len(), glaze_mcp::TOOL_COUNT);
    assert_eq!(glaze_mcp::TOOL_COUNT, 102);
    let def = defs
        .iter()
        .find(|d| d["name"] == "glaze_map_histogram")
        .expect("glaze_map_histogram definition");
    let desc = def["description"].as_str().unwrap();
    assert!(desc.contains("bin counts") && desc.contains("median"), "{desc}");
}

#[test]
fn mcp_map_histogram_matches_rendered_pixels() {
    let work = work_dir("hist");
    let path = copy_example(&work, "brick.glaze");
    let p = path.to_string_lossy().to_string();

    let report = glaze_mcp::call_tool(
        "glaze_map_histogram",
        &json!({ "path": p, "map": "height", "bins": 8, "size": 64 }),
    )
    .unwrap();
    assert_eq!(report["bins"], 8);
    assert_eq!(report["resolution"], 64);
    let maps = report["maps"].as_array().unwrap();
    assert_eq!(maps.len(), 1);
    let m = &maps[0];
    assert_eq!(m["map"], "height");
    assert_eq!(m["pixels"], 64 * 64);
    let counts = m["counts"].as_array().unwrap();
    assert_eq!(counts.len(), 8);
    let sum: u64 = counts.iter().map(|c| c.as_u64().unwrap()).sum();
    assert_eq!(sum, 64 * 64);
    let min = m["min"].as_f64().unwrap();
    let max = m["max"].as_f64().unwrap();
    let mean = m["mean"].as_f64().unwrap();
    let median = m["median"].as_f64().unwrap();
    assert!(min >= 0.0 && max <= 1.0 && min <= max);
    assert!(mean >= min && mean <= max);
    assert!(median >= min && median <= max);

    // Same request is byte-identical.
    let again = glaze_mcp::call_tool(
        "glaze_map_histogram",
        &json!({ "path": p, "map": "height", "bins": 8, "size": 64 }),
    )
    .unwrap();
    assert_eq!(report, again);

    // Defaults: all seven maps with 32 bins.
    let all = glaze_mcp::call_tool("glaze_map_histogram", &json!({ "path": p, "size": 64 })).unwrap();
    let all_maps = all["maps"].as_array().unwrap();
    assert_eq!(all_maps.len(), 7);
    assert_eq!(all["bins"], 32);
    for entry in all_maps {
        assert_eq!(entry["pixels"], 64 * 64);
        assert_eq!(entry["counts"].as_array().unwrap().len(), 32);
    }

    // Errors.
    assert!(glaze_mcp::call_tool(
        "glaze_map_histogram",
        &json!({ "path": p, "bins": 1 })
    )
    .is_err());
    assert!(glaze_mcp::call_tool(
        "glaze_map_histogram",
        &json!({ "path": p, "map": "nope" })
    )
    .is_err());
    assert!(glaze_mcp::call_tool(
        "glaze_map_histogram",
        &json!({ "path": p, "maps": [] })
    )
    .is_err());
    assert!(glaze_mcp::call_tool(
        "glaze_map_histogram",
        &json!({ "path": p, "map": "packed" })
    )
    .is_err());
}
