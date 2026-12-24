//! v3.5.0 MCP tests: recipe variations, seam proof and export preset tools.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn work_dir() -> PathBuf {
    let work = std::env::temp_dir().join(format!(
        "glaze-mcp-v350-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&work).unwrap();
    work
}

fn write_preset(work: &Path, name: &str) -> PathBuf {
    let project = glaze_core::presets::load_preset(name).unwrap();
    let path = work.join(format!("{name}.glaze"));
    glaze_core::graph::save_project(&path, &project).unwrap();
    path
}

#[test]
fn v350_tool_definitions_and_recipe_variations_tool() {
    let defs = glaze_mcp::tool_definitions();
    assert_eq!(defs.len(), glaze_mcp::TOOL_COUNT);
    assert_eq!(glaze_mcp::TOOL_COUNT, 102);
    for name in [
        "glaze_recipe_variations",
        "glaze_check_seam",
        "glaze_list_export_presets",
        "glaze_save_export_preset",
        "glaze_apply_export_preset",
        "glaze_remove_export_preset",
    ] {
        assert!(defs.iter().any(|d| d["name"] == name), "missing {name}");
    }
    let work = work_dir();
    let mut recipe: Value =
        serde_json::from_str(&std::fs::read_to_string(root().join("recipes/moss.json")).unwrap()).unwrap();
    recipe["variations"] = json!({
        "scale": {"min": 0.8, "max": 1.2, "step": 0.2},
        "resolution": {"min": 64, "max": 96, "step": 32}
    });
    let recipe_path = work.join("moss_variations.json");
    std::fs::write(&recipe_path, serde_json::to_string_pretty(&recipe).unwrap()).unwrap();

    let out_a = work.join("a");
    let out_b = work.join("b");
    let report = glaze_mcp::call_tool(
        "glaze_recipe_variations",
        &json!({
            "file": recipe_path.to_string_lossy(),
            "count": 2,
            "seed": 11,
            "out_dir": out_a.to_string_lossy()
        }),
    )
    .unwrap();
    assert_eq!(report["count"], 2);
    assert_eq!(report["seed"], 11);
    assert_eq!(report["generated_count"], 2);
    let entries = report["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["seed"], 11);
    assert!(entries[0]["changed_parameters"].as_array().unwrap().iter().all(|c| c["name"] != "base_scale"));
    assert!(Path::new(entries[0]["output"].as_str().unwrap()).join("variation.json").is_file());
    assert_eq!(entries[0]["sha256"].as_str().unwrap().len(), 64);

    // Same seed and count -> identical per-variation hashes and files.
    let report_b = glaze_mcp::call_tool(
        "glaze_recipe_variations",
        &json!({
            "file": recipe_path.to_string_lossy(),
            "count": 2,
            "seed": 11,
            "out_dir": out_b.to_string_lossy()
        }),
    )
    .unwrap();
    for i in 0..2 {
        assert_eq!(report["entries"][i]["seed"], report_b["entries"][i]["seed"]);
        assert_eq!(report["entries"][i]["sha256"], report_b["entries"][i]["sha256"]);
        assert_eq!(report["entries"][i]["files"], report_b["entries"][i]["files"]);
    }

    // Resume skips matching outputs.
    let resumed = glaze_mcp::call_tool(
        "glaze_recipe_variations",
        &json!({
            "file": recipe_path.to_string_lossy(),
            "count": 2,
            "seed": 11,
            "out_dir": out_a.to_string_lossy(),
            "resume": true
        }),
    )
    .unwrap();
    assert_eq!(resumed["generated_count"], 0);
    assert_eq!(resumed["resumed_count"], 2);

    // Validation errors surface.
    let err = glaze_mcp::call_tool(
        "glaze_recipe_variations",
        &json!({
            "file": recipe_path.to_string_lossy(),
            "count": 0,
            "out_dir": out_a.to_string_lossy()
        }),
    );
    assert!(err.is_err());
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn v350_seam_proof_tool_passes_and_fails() {
    let work = work_dir();
    let deco = write_preset(&work, "deco_starburst");
    let pass = glaze_mcp::call_tool(
        "glaze_check_seam",
        &json!({"path": deco.to_string_lossy(), "size": 64}),
    )
    .unwrap();
    assert_eq!(pass["passed"], true);
    assert_eq!(pass["overall"]["maps"], 7);
    assert!(pass["overall"]["mean_abs_error"].as_f64().unwrap() <= 0.06);
    assert!(pass["maps"][0].get("percent_over_threshold").is_some());

    let selected = glaze_mcp::call_tool(
        "glaze_check_seam",
        &json!({
            "path": deco.to_string_lossy(),
            "size": 64,
            "maps": ["basecolor", "normal"],
            "threshold": 0.06
        }),
    )
    .unwrap();
    assert_eq!(selected["maps"].as_array().unwrap().len(), 2);

    let comic = write_preset(&work, "comic_ink");
    let fail = glaze_mcp::call_tool(
        "glaze_check_seam",
        &json!({"path": comic.to_string_lossy(), "size": 64}),
    )
    .unwrap();
    assert_eq!(fail["passed"], false);
    assert_eq!(fail["overall"]["passed"], false);
    assert!(fail["overall"]["max_abs_error"].as_f64().unwrap() > 0.6);
    let err = glaze_mcp::call_tool(
        "glaze_check_seam",
        &json!({"path": deco.to_string_lossy(), "maps": ["albedo"]}),
    );
    assert!(err.is_err());
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn v350_export_preset_tools_round_trip() {
    let work = work_dir();
    let project = write_preset(&work, "cast_iron");
    let path = project.to_string_lossy().to_string();

    let empty = glaze_mcp::call_tool("glaze_list_export_presets", &json!({"path": path})).unwrap();
    assert_eq!(empty["count"], 0);

    let saved = glaze_mcp::call_tool(
        "glaze_save_export_preset",
        &json!({
            "path": path,
            "name": "Unreal 1K",
            "target": "unreal",
            "format": "png16",
            "size": 64,
            "maps": ["normal", "basecolor", "orm"],
            "normal_convention": "directx"
        }),
    )
    .unwrap();
    assert_eq!(saved["saved"], true);
    assert_eq!(saved["preset"]["bit_depth"], 16);
    assert_eq!(saved["preset"]["maps"], json!(["basecolor", "normal", "orm"]));
    assert_eq!(saved["count"], 1);

    let listed = glaze_mcp::call_tool("glaze_list_export_presets", &json!({"path": path})).unwrap();
    assert_eq!(listed["count"], 1);
    assert_eq!(listed["presets"][0]["target"], "unreal");

    let out = work.join("applied");
    let applied = glaze_mcp::call_tool(
        "glaze_apply_export_preset",
        &json!({"path": path, "name": "Unreal 1K", "out_dir": out.to_string_lossy()}),
    )
    .unwrap();
    assert_eq!(applied["target"], "unreal");
    assert_eq!(applied["format"], "png16");
    assert_eq!(applied["bit_depth"], 16);
    assert!(out.join("manifest.json").is_file());
    for f in applied["files"].as_array().unwrap() {
        assert!(out.join(f.as_str().unwrap()).is_file(), "missing {}", f);
    }

    let removed = glaze_mcp::call_tool(
        "glaze_remove_export_preset",
        &json!({"path": path, "name": "Unreal 1K"}),
    )
    .unwrap();
    assert_eq!(removed["removed"]["name"], "Unreal 1K");
    assert_eq!(removed["remaining"], 0);
    let missing = glaze_mcp::call_tool(
        "glaze_remove_export_preset",
        &json!({"path": path, "name": "Unreal 1K"}),
    );
    assert!(missing.is_err());
    let _ = std::fs::remove_dir_all(&work);
}
