//! v3.4.0 MCP tests: recipe packs and N-way blended design.
use serde_json::json;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn work_dir() -> PathBuf {
    let work = std::env::temp_dir().join(format!(
        "glaze-mcp-v340-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&work).unwrap();
    work
}

#[test]
fn recipe_pack_tools_export_install_and_reject() {
    let defs = glaze_mcp::tool_definitions();
    assert_eq!(defs.len(), glaze_mcp::TOOL_COUNT);
    for name in [
        "glaze_export_recipe_pack",
        "glaze_install_recipe_pack",
        "glaze_design",
    ] {
        assert!(defs.iter().any(|d| d["name"] == name), "missing {name}");
    }
    let work = work_dir();
    let moss = root().join("recipes/moss.json");
    let terracotta = root().join("recipes/terracotta.json");
    let pack = work.join("set.zip");
    let exported = glaze_mcp::call_tool(
        "glaze_export_recipe_pack",
        &json!({
            "files": [moss.to_string_lossy(), terracotta.to_string_lossy()],
            "out": pack.to_string_lossy(),
            "name": "MCP Set"
        }),
    )
    .unwrap();
    assert_eq!(exported["count"], 2);
    assert_eq!(exported["name"], "MCP Set");
    assert!(pack.is_file());

    let dir = work.join("installed");
    let installed = glaze_mcp::call_tool(
        "glaze_install_recipe_pack",
        &json!({"path": pack.to_string_lossy(), "dir": dir.to_string_lossy()}),
    )
    .unwrap();
    assert_eq!(installed["count"], 2);
    assert!(dir.join("moss.json").is_file());
    assert!(dir.join("terracotta.json").is_file());

    // Invalid recipe in export names the file.
    let bad = work.join("bad.json");
    let mut spec: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&moss).unwrap()).unwrap();
    spec["id"] = json!("iron");
    std::fs::write(&bad, serde_json::to_string_pretty(&spec).unwrap()).unwrap();
    let err = glaze_mcp::call_tool(
        "glaze_export_recipe_pack",
        &json!({"files": [bad.to_string_lossy()], "out": work.join("bad.zip").to_string_lossy()}),
    )
    .unwrap_err();
    assert!(err.one_line().contains("bad.json"), "{}", err.one_line());
    assert!(!work.join("bad.zip").exists());

    // Missing pack is rejected with a plain message.
    let err = glaze_mcp::call_tool(
        "glaze_install_recipe_pack",
        &json!({"path": work.join("missing.zip").to_string_lossy(), "dir": dir.to_string_lossy()}),
    )
    .unwrap_err();
    assert!(err.one_line().contains("missing.zip"), "{}", err.one_line());
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn design_tool_builds_four_material_blend_and_lists_layers() {
    let work = work_dir();
    let out = work.join("out");
    let blended = glaze_mcp::call_tool(
        "glaze_design",
        &json!({
            "prompt": "rusty iron with brass rivets, wet slate and copper trim",
            "variants": 1,
            "seed": 5,
            "out": out.to_string_lossy(),
            "render": true,
            "size": 64
        }),
    )
    .unwrap();
    let blend = &blended["parsed"]["blend"];
    assert_eq!(blend["material_count"], 4);
    assert_eq!(blend["layers"].as_array().unwrap().len(), 3);
    let project: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(out.join("variant-1.glaze")).unwrap(),
    )
    .unwrap();
    assert_eq!(project["layers"].as_array().unwrap().len(), 3);
    assert!(out.join("variant-1/basecolor.png").is_file());

    let fallback_out = work.join("fallback");
    let fallback = glaze_mcp::call_tool(
        "glaze_design",
        &json!({
            "prompt": "rusty iron with blorptastic rivets",
            "variants": 1,
            "out": fallback_out.to_string_lossy()
        }),
    )
    .unwrap();
    assert!(fallback["parsed"]["blend"].is_null());
    assert!(fallback["parsed"]["blend_note"]
        .as_str()
        .unwrap_or("")
        .contains("Cannot blend"));
    let _ = std::fs::remove_dir_all(&work);
}
