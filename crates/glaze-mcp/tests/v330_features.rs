//! v3.3.0 MCP tests: recipe catalog, validation, install and blended design.
use serde_json::json;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn recipe_tools_list_validate_install_and_blend() {
    let defs = glaze_mcp::tool_definitions();
    for name in [
        "glaze_list_design_recipes",
        "glaze_validate_design_recipe",
        "glaze_install_design_recipe",
        "glaze_design",
    ] {
        assert!(defs.iter().any(|d| d["name"] == name), "missing {name}");
    }
    let catalog = glaze_mcp::call_tool("glaze_list_design_recipes", &json!({})).unwrap();
    assert_eq!(catalog["builtin_count"], 12);
    assert_eq!(catalog["user_supplied_count"], 2);
    assert!(catalog["recipes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "moss" && r["user_supplied"] == true));
    assert!(catalog["engine_note"]
        .as_str()
        .unwrap()
        .contains("not a language model"));

    let moss = root().join("recipes/moss.json");
    let valid = glaze_mcp::call_tool(
        "glaze_validate_design_recipe",
        &json!({"path": moss.to_string_lossy()}),
    )
    .unwrap();
    assert_eq!(valid["valid"], true);
    assert_eq!(valid["id"], "moss");

    let work = std::env::temp_dir().join(format!(
        "glaze-mcp-v330-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let bad = work.join("bad.json");
    let mut spec: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&moss).unwrap()).unwrap();
    spec["id"] = json!("iron");
    std::fs::write(&bad, serde_json::to_string_pretty(&spec).unwrap()).unwrap();
    let err = glaze_mcp::call_tool(
        "glaze_validate_design_recipe",
        &json!({"path": bad.to_string_lossy()}),
    )
    .unwrap_err();
    assert!(err.one_line().contains("shadows a built-in"), "{}", err.one_line());
    let err = glaze_mcp::call_tool(
        "glaze_install_design_recipe",
        &json!({"path": bad.to_string_lossy(), "dir": work.join("recipes").to_string_lossy()}),
    )
    .unwrap_err();
    assert!(err.one_line().contains("shadows a built-in"), "{}", err.one_line());
    assert!(!work.join("recipes/moss.json").is_file());

    let installed = glaze_mcp::call_tool(
        "glaze_install_design_recipe",
        &json!({"path": moss.to_string_lossy(), "dir": work.join("recipes").to_string_lossy()}),
    )
    .unwrap();
    assert_eq!(installed["installed"], true);
    assert_eq!(installed["id"], "moss");
    assert!(PathBuf::from(installed["path"].as_str().unwrap()).is_file());

    let out = work.join("out");
    let blended = glaze_mcp::call_tool(
        "glaze_design",
        &json!({
            "prompt": "rusty iron with brass rivets",
            "variants": 2,
            "seed": 4,
            "out": out.to_string_lossy(),
            "render": true,
            "size": 64
        }),
    )
    .unwrap();
    assert_eq!(blended["parsed"]["blend"]["layer_recipe_id"], "brass");
    for n in 1..=2 {
        assert!(out.join(format!("variant-{n}.glaze")).is_file());
        assert!(out.join(format!("variant-{n}/basecolor.png")).is_file());
    }
    let project: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(out.join("variant-1.glaze")).unwrap(),
    )
    .unwrap();
    assert_eq!(project["layers"].as_array().unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(&work);
}
