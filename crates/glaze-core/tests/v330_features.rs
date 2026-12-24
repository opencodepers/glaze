//! v3.3.0 core tests: custom recipe specs, strict validation, material blends,
//! library saving and determinism.

use glaze_core::design::{
    builtin_recipe_spec, catalog_json, design, parse_prompt, recipe_json,
    save_variant_to_library,
};
use glaze_core::recipe_spec::{
    install_recipe_file, parse_recipe_str, parse_recipe_value, remove_recipe, validate_recipe,
    validate_recipe_file, RecipeIssue,
};
use serde_json::Value;
use std::path::PathBuf;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v330-core-{}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn moss_text() -> String {
    std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../recipes/moss.json"),
    )
    .expect("recipes/moss.json ships with the repo")
}

#[test]
fn example_recipes_are_valid_and_loadable() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../recipes");
    let moss = validate_recipe_file(&root.join("moss.json")).unwrap();
    assert_eq!(moss.id, "moss");
    let terra = validate_recipe_file(&root.join("terracotta.json")).unwrap();
    assert_eq!(terra.id, "terracotta");
    let catalog = glaze_core::recipe_spec::load_recipe_catalog(&root);
    assert!(catalog.skipped.is_empty(), "skipped: {:?}", catalog.skipped);
    assert_eq!(catalog.recipes.len(), 2);
    let listed = recipe_json();
    let arr = listed.as_array().unwrap();
    assert_eq!(arr.len(), 14);
    assert!(arr.iter().any(|r| r["id"] == "moss" && r["user_supplied"] == true));
    assert!(arr
        .iter()
        .any(|r| r["id"] == "iron" && r["source"] == "builtin"));
    let cat = catalog_json();
    assert_eq!(cat["builtin_count"], 12);
    assert_eq!(cat["user_supplied_count"], 2);
}

#[test]
fn recipe_validation_rejects_bad_specs_with_reasons() {
    let base: Value = serde_json::from_str(&moss_text()).unwrap();

    let mut unknown_field = base.clone();
    unknown_field["surprise"] = Value::Bool(true);
    let err = parse_recipe_value(&unknown_field).unwrap_err();
    assert!(err.one_line().contains("invalid recipe spec"), "{}", err.one_line());

    let mut shadow = base.clone();
    shadow["id"] = Value::String("iron".to_string());
    let err = parse_recipe_value(&shadow).unwrap_err();
    assert!(err.one_line().contains("shadows a built-in"), "{}", err.one_line());

    let mut unknown_node = base.clone();
    unknown_node["template"]["nodes"][0]["type"] = Value::String("not_a_node".to_string());
    let err = parse_recipe_value(&unknown_node).unwrap_err();
    assert!(err.one_line().contains("unknown node type"), "{}", err.one_line());

    let mut unknown_id = base.clone();
    unknown_id["template"]["connections"][0]["from"] = Value::String("ghost".to_string());
    let err = parse_recipe_value(&unknown_id).unwrap_err();
    assert!(err.one_line().contains("unknown node id"), "{}", err.one_line());

    let mut bad_range = base.clone();
    bad_range["template"]["nodes"][0]["params"]["octaves"] = Value::from(99);
    let err = parse_recipe_value(&bad_range).unwrap_err();
    assert!(err.one_line().contains("outside the allowed range"), "{}", err.one_line());

    let mut cycle = base.clone();
    cycle["template"]["connections"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"from":"palette","from_port":"out","to":"height","to_port":"seed"}));
    let err = parse_recipe_value(&cycle).unwrap_err();
    assert!(err.one_line().to_lowercase().contains("cycle"), "{}", err.one_line());

    let mut no_terminal = base.clone();
    no_terminal["template"]["nodes"] = serde_json::json!([
        {"id":"height","type":"fbm","params":{"scale":5,"seed":1}},
        {"id":"palette","type":"color_ramp","params":{"stops":"0:#000000;1:#ffffff","mode":"smooth"}}
    ]);
    no_terminal["template"]["connections"] =
        serde_json::json!([{"from":"height","from_port":"out","to":"palette","to_port":"in"}]);
    let err = parse_recipe_value(&no_terminal).unwrap_err();
    assert!(err.one_line().contains("terminal"), "{}", err.one_line());

    let mut bad_binding = base.clone();
    bad_binding["template"]["nodes"][0]["params"]["seed"] = Value::String("${unknown}".to_string());
    let err = parse_recipe_value(&bad_binding).unwrap_err();
    assert!(err.one_line().contains("unknown binding"), "{}", err.one_line());
}

#[test]
fn install_validate_remove_round_trip_and_bad_specs_skip() {
    let dir = temp_dir("recipes");
    let src = temp_dir("source").join("moss.json");
    std::fs::write(&src, moss_text()).unwrap();
    let (spec, installed) = install_recipe_file(&src, &dir).unwrap();
    assert_eq!(spec.id, "moss");
    assert!(installed.is_file());
    assert!(remove_recipe("iron", &dir).is_err());
    // Write a bad spec file next to the good one: the loader reports and skips it.
    std::fs::write(dir.join("broken.json"), "{ not json").unwrap();
    let catalog = glaze_core::recipe_spec::load_recipe_catalog(&dir);
    assert_eq!(catalog.recipes.len(), 1);
    assert_eq!(catalog.skipped.len(), 1);
    let issue: &RecipeIssue = &catalog.skipped[0];
    assert!(issue.reason.contains("invalid recipe JSON"), "{}", issue.reason);
    let removed = remove_recipe("moss", &dir).unwrap();
    assert_eq!(removed, installed);
    assert!(remove_recipe("moss", &dir).is_err());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(src.parent().unwrap());
}

#[test]
fn custom_recipe_matches_ranks_and_builds_user_supplied_graphs() {
    let parsed = parse_prompt("wet moss").unwrap();
    assert_eq!(parsed.recipe_id, "moss");
    assert!(parsed.matched);
    assert!(parsed.user_supplied);
    assert!(parsed.finishes.contains(&"wet".to_string()));
    let result = design("wet moss", 9, 3).unwrap();
    assert_eq!(result.variants.len(), 3);
    for v in &result.variants {
        assert_eq!(v.project.nodes.len(), 6);
        assert_eq!(v.project.connections.len(), 8);
        assert!(v.project.description.contains("user-supplied recipe spec"));
        v.project.validate_strict().unwrap();
        let ev = glaze_core::eval::evaluate_auto(&v.project, Some(64)).unwrap();
        assert_eq!(ev.material.base_color.width, 64);
    }
    let again = design("wet moss", 9, 3).unwrap();
    assert_eq!(
        serde_json::to_string(&result.variants).unwrap(),
        serde_json::to_string(&again.variants).unwrap()
    );
    // Custom slot keywords: scale and wear parse into engine slots.
    let scaled = parse_prompt("fine moss").unwrap();
    assert!(scaled.scale > 1.0);
    let heavy = parse_prompt("heavy moss").unwrap();
    assert!(heavy.wear > 0.25);
}

#[test]
fn two_material_prompts_build_real_masked_layers_and_fall_back_plainly() {
    for prompt in [
        "rusty iron with brass rivets",
        "wet slate with moss",
        "worn leather with painted trim",
    ] {
        let parsed = parse_prompt(prompt).unwrap();
        assert!(parsed.blend.is_some(), "prompt should blend: {prompt}");
        let result = design(prompt, 21, 3).unwrap();
        for v in &result.variants {
            assert_eq!(v.project.layers.len(), 1, "{prompt}");
            let layer = &v.project.layers[0];
            assert!(v.project.node(&layer.material).is_some());
            assert_eq!(
                v.project.node(&layer.material).unwrap().node_type,
                "material"
            );
            assert!(layer.mask.is_some(), "real blend mask required");
            let mask = layer.mask.as_ref().unwrap();
            assert!(v.project.node(&mask.from_node).is_some());
            assert!(layer.opacity > 0.0 && layer.opacity <= 1.0);
            v.project.validate_strict().unwrap();
            assert!(v.project.description.contains("Blend:"));
        }
        // Byte-identical rerun.
        let a = design(prompt, 21, 3).unwrap();
        let b = design(prompt, 21, 3).unwrap();
        assert_eq!(
            serde_json::to_string(&a.variants).unwrap(),
            serde_json::to_string(&b.variants).unwrap()
        );
        let ev = glaze_core::eval::evaluate_auto(&a.variants[0].project, Some(64)).unwrap();
        assert_eq!(ev.material.base_color.width, 64);
    }

    let parsed = parse_prompt("rusty iron with blorptastic rivets").unwrap();
    assert!(parsed.blend.is_none());
    let note = parsed.blend_note.expect("plain blend note");
    assert!(note.contains("Cannot blend"), "{note}");
    assert_eq!(parsed.recipe_id, "iron");
    let result = design("rusty iron with blorptastic rivets", 5, 2).unwrap();
    assert!(result.variants.iter().all(|v| v.project.layers.is_empty()));
    assert!(result
        .variants
        .iter()
        .all(|v| v.project.validate_strict().is_ok()));
}

#[test]
fn builtin_recipe_export_specs_are_valid_and_do_not_shadow() {
    for r in glaze_core::design::RECIPES {
        let spec = builtin_recipe_spec(r.id).unwrap();
        assert_eq!(spec.id, format!("{}-template", r.id));
        validate_recipe(&spec).unwrap();
        let json = serde_json::to_string(&spec).unwrap();
        let parsed = parse_recipe_str(&json).unwrap();
        assert_eq!(parsed.id, spec.id);
        assert!(parse_recipe_str(&json).is_ok());
    }
    assert!(builtin_recipe_spec("does-not-exist").is_err());
}

#[test]
fn variant_saves_to_library_with_project_thumbnail_and_stars() {
    let lib = temp_dir("library");
    let result = design("rusty iron plate", 3, 1).unwrap();
    let project = &result.variants[0].project;
    let saved = save_variant_to_library(project, &lib, 4).unwrap();
    assert!(PathBuf::from(&saved.path).is_file());
    assert!(PathBuf::from(&saved.thumbnail_path).is_file());
    assert_eq!(saved.stars, 4);
    let index = glaze_core::library::load_library_index(&lib).unwrap();
    let entry = glaze_core::library::find_entry(&index, &saved.entry_id).unwrap();
    assert_eq!(entry.stars, 4);
    assert!(entry.file.as_ref().unwrap().ends_with(".glaze"));
    assert!(save_variant_to_library(project, &lib, 9).is_err());
    let _ = std::fs::remove_dir_all(&lib);
}
