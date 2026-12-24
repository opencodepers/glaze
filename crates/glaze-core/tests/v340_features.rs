//! v3.4.0 core tests: Save as recipe round trip, N-way blends, recipe packs
//! and N-way batch byte-identical output.

use glaze_core::design::{design, parse_prompt};
use glaze_core::graph::Project;
use glaze_core::recipe_spec::{
    build_recipe_round_trip, export_recipe_pack, install_recipe_file, install_recipe_pack,
    parse_recipe_str, project_to_recipe_spec, read_recipe_pack, save_project_as_recipe,
    validate_recipe_file, SaveRecipeInput,
};
use serde_json::Value;
use std::path::{Path, PathBuf};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v340-core-{}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn write_stored_zip(path: &Path, entries: &[(&str, &[u8])]) {
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &b in bytes {
            crc ^= b as u32;
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            }
        }
        !crc
    }
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let size = data.len() as u32;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&[0u8; 8]);
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&[0u8; 8]);
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&[0u8; 8]);
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let central_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    std::fs::write(path, out).unwrap();
}

fn assert_same_graph(source: &Project, built: &Project) {
    assert_eq!(built.nodes.len(), source.nodes.len(), "node count");
    for (a, b) in source.nodes.iter().zip(built.nodes.iter()) {
        assert_eq!(a.id, b.id, "node id");
        assert_eq!(a.node_type, b.node_type, "node type for {}", a.id);
        assert_eq!(a.params, b.params, "params for {}", a.id);
    }
    assert_eq!(built.connections, source.connections, "links");
    assert_eq!(built.layers, source.layers, "layers");
    assert_eq!(built.seed, source.seed, "seed");
    assert_eq!(built.resolution, source.resolution, "resolution");
}

fn assert_same_render(source: &Project, built: &Project, tag: &str) {
    let dir = temp_dir(tag);
    let ev_a = glaze_core::eval::evaluate_auto(source, Some(96)).unwrap();
    let ev_b = glaze_core::eval::evaluate_auto(built, Some(96)).unwrap();
    let ra = glaze_core::export::export_map_set(
        &ev_a.material,
        "roundtrip-a",
        1,
        &dir.join("a"),
        8,
        glaze_core::export::NormalConvention::OpenGl,
    )
    .unwrap();
    let rb = glaze_core::export::export_map_set(
        &ev_b.material,
        "roundtrip-a",
        1,
        &dir.join("b"),
        8,
        glaze_core::export::NormalConvention::OpenGl,
    )
    .unwrap();
    assert_eq!(ra.files.len(), rb.files.len());
    for (fa, fb) in ra.files.iter().zip(rb.files.iter()) {
        assert_eq!(fa.file, fb.file);
        assert_eq!(
            std::fs::read(dir.join("a").join(&fa.file)).unwrap(),
            std::fs::read(dir.join("b").join(&fa.file)).unwrap(),
            "render differs for {}",
            fa.file
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn save_graph_as_recipe_round_trips_nodes_links_params_and_renders() {
    for (prompt, tag) in [
        ("rusty iron plate", "simple"),
        ("rusty iron with brass rivets and worn leather", "layered"),
    ] {
        let design = design(prompt, 7, 1).unwrap();
        let source = design.variants[0].project.clone();
        source.validate_strict().unwrap();
        let work = temp_dir(tag);
        let recipes = work.join("recipes");
        let input = SaveRecipeInput {
            id: Some(format!("saved-{tag}")),
            name: Some(format!("Saved {tag} graph")),
            summary: Some("Saved by test".to_string()),
            keywords: vec![format!("saved{tag}")],
        };
        let (spec, path) = save_project_as_recipe(&source, &input, &recipes).unwrap();
        assert_eq!(spec.id, format!("saved-{tag}"));
        assert!(path.is_file());
        let json: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        for key in ["name", "description", "keywords", "params"] {
            assert!(json.get(key).is_some(), "saved recipe missing {key}");
        }
        assert!(json["template"]["nodes"].is_array());
        assert!(json["template"]["connections"].is_array());
        assert_eq!(json["params"]["seed"], source.seed);
        assert_eq!(json["params"]["resolution"], source.resolution);
        validate_recipe_file(&path).unwrap();

        // Install the saved recipe, then build it from the installed file.
        let installed_dir = work.join("installed");
        let (installed_spec, installed_path) = install_recipe_file(&path, &installed_dir).unwrap();
        assert!(installed_path.is_file());
        let reloaded = validate_recipe_file(&installed_path).unwrap();
        let built = build_recipe_round_trip(&reloaded).unwrap();
        assert_same_graph(&source, &built);
        assert_same_render(&source, &built, &format!("render-{tag}"));

        assert_eq!(installed_spec.id, reloaded.id);
        let _ = std::fs::remove_dir_all(&work);
    }
}

#[test]
fn save_as_recipe_refuses_unnamed_empty_and_invalid_graphs() {
    let dir = temp_dir("refuse");
    let unnamed = Project::empty("   ");
    let err = project_to_recipe_spec(
        &unnamed,
        &SaveRecipeInput {
            name: Some("  ".to_string()),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(err.one_line().contains("empty graph"), "{}", err.one_line());

    let mut graph = design("rusty iron plate", 1, 1).unwrap().variants[0]
        .project
        .clone();
    // An explicit empty name is refused even when the graph has a name.
    let err = save_project_as_recipe(
        &graph,
        &SaveRecipeInput {
            name: Some("   ".to_string()),
            ..Default::default()
        },
        &dir,
    )
    .unwrap_err();
    assert!(
        err.one_line().contains("Recipe name is required"),
        "{}",
        err.one_line()
    );
    graph.name.clear();
    let err = save_project_as_recipe(
        &graph,
        &SaveRecipeInput {
            name: None,
            ..Default::default()
        },
        &dir,
    )
    .unwrap_err();
    assert!(
        err.one_line().contains("Recipe name is required"),
        "{}",
        err.one_line()
    );

    let mut invalid = design("rusty iron plate", 1, 1).unwrap().variants[0]
        .project
        .clone();
    invalid.name = "Broken Graph".to_string();
    invalid
        .nodes
        .push(glaze_core::graph::Node::new("height_noise", "fbm"));
    let err = save_project_as_recipe(
        &invalid,
        &SaveRecipeInput {
            name: Some("Broken Graph".to_string()),
            ..Default::default()
        },
        &dir,
    )
    .unwrap_err();
    assert!(
        err.one_line().contains("Cannot save this graph"),
        "{}",
        err.one_line()
    );
    let shadow = design("rusty iron plate", 1, 1).unwrap().variants[0]
        .project
        .clone();
    let err = save_project_as_recipe(
        &shadow,
        &SaveRecipeInput {
            id: Some("iron".to_string()),
            name: Some("Iron Again".to_string()),
            ..Default::default()
        },
        &dir,
    )
    .unwrap_err();
    assert!(err.one_line().contains("shadows a built-in"), "{}", err.one_line());
    assert!(std::fs::read_dir(&dir).unwrap().next().is_none(), "nothing written");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn n_way_blend_prompts_build_three_and_four_material_masked_stacks() {
    let three_a = parse_prompt("rusty iron with brass rivets and worn leather").unwrap();
    assert_eq!(three_a.recipe_id, "iron");
    let blend = three_a.blend.as_ref().expect("three-way blend");
    assert_eq!(blend.material_count, 3);
    assert_eq!(blend.layers.len(), 2);
    assert_eq!(blend.layers[0].recipe_id, "brass");
    assert_eq!(blend.layers[1].recipe_id, "leather");

    let three_b = parse_prompt("wet slate, moss and copper trim").unwrap();
    let blend_b = three_b.blend.as_ref().expect("three-way slate blend");
    assert_eq!(blend_b.material_count, 3);
    let ids_b: Vec<&str> = blend_b.layers.iter().map(|l| l.recipe_id.as_str()).collect();
    assert_eq!(ids_b, vec!["moss", "copper"]);

    let four = parse_prompt("rusty iron with brass rivets, wet slate and copper trim").unwrap();
    let blend_4 = four.blend.as_ref().expect("four-way blend");
    assert_eq!(blend_4.material_count, 4);
    assert_eq!(blend_4.layers.len(), 3);

    for (prompt, expected_layers, expected_masks) in [
        ("rusty iron with brass rivets and worn leather", 2usize, 2usize),
        ("wet slate, moss and copper trim", 2, 2),
        (
            "rusty iron with brass rivets, wet slate and copper trim",
            3,
            3,
        ),
    ] {
        let a = design(prompt, 23, 3).unwrap();
        let b = design(prompt, 23, 3).unwrap();
        assert_eq!(
            serde_json::to_string(&a.variants).unwrap(),
            serde_json::to_string(&b.variants).unwrap(),
            "determinism for {prompt}"
        );
        for v in &a.variants {
            assert_eq!(v.project.layers.len(), expected_layers, "{prompt}");
            let mask_nodes = v
                .project
                .nodes
                .iter()
                .filter(|n| n.id.starts_with("blend_mask") && n.node_type == "levels")
                .count();
            assert_eq!(mask_nodes, expected_masks, "{prompt}");
            let mut seen_masks = std::collections::BTreeSet::new();
            for (i, layer) in v.project.layers.iter().enumerate() {
                let node = v.project.node(&layer.material).expect("layer material");
                assert_eq!(node.node_type, "material");
                assert!(layer.mask.is_some(), "missing mask on layer {i}");
                let mask = layer.mask.as_ref().unwrap();
                assert!(v.project.node(&mask.from_node).is_some());
                assert!(seen_masks.insert(mask.from_node.clone()), "reused mask");
                assert!(layer.opacity > 0.0 && layer.opacity <= 1.0);
                assert!(layer.mode == "normal");
            }
            v.project.validate_strict().unwrap();
            assert!(v.project.description.contains("Blend:"));
            let ev = glaze_core::eval::evaluate_auto(&v.project, Some(64)).unwrap();
            assert_eq!(ev.material.base_color.width, 64);
        }
    }

    let fallback = parse_prompt("rusty iron with blorptastic rivets").unwrap();
    assert!(fallback.blend.is_none());
    let note = fallback.blend_note.expect("plain reason");
    assert!(note.contains("Cannot blend"), "{note}");
    let result = design("rusty iron with blorptastic rivets", 2, 1).unwrap();
    assert!(result.variants[0].project.layers.is_empty());
}

#[test]
fn recipe_pack_export_install_and_rejections_name_the_failed_entry() {
    let work = temp_dir("pack");
    let moss = root().join("recipes/moss.json");
    let terracotta = root().join("recipes/terracotta.json");
    let pack = work.join("studio-pack.zip");
    let report = export_recipe_pack(&[moss.clone(), terracotta.clone()], &pack, Some("Studio")).unwrap();
    assert_eq!(report.count, 2);
    assert!(pack.is_file());
    assert_eq!(&std::fs::read(&pack).unwrap()[..2], b"PK");
    let pack2 = work.join("studio-pack-2.zip");
    export_recipe_pack(&[terracotta.clone(), moss.clone()], &pack2, Some("Studio")).unwrap();
    assert_eq!(
        std::fs::read(&pack).unwrap(),
        std::fs::read(&pack2).unwrap(),
        "pack bytes must be deterministic regardless of input order"
    );
    let (manifest, recipes) = read_recipe_pack(&pack).unwrap();
    assert_eq!(manifest.format, "glaze-recipe-pack");
    assert_eq!(manifest.version, 1);
    assert_eq!(manifest.name, "Studio");
    assert_eq!(manifest.recipes.len(), 2);
    assert_eq!(recipes.len(), 2);
    let manifest_text = String::from_utf8_lossy(&std::fs::read(&pack).unwrap()).into_owned();
    assert!(manifest_text.contains("pack.json"));
    assert!(manifest_text.contains("recipes/moss.json"));

    let install_dir = work.join("installed");
    let installed = install_recipe_pack(&pack, &install_dir).unwrap();
    assert_eq!(installed.count, 2);
    assert!(install_dir.join("moss.json").is_file());
    assert!(install_dir.join("terracotta.json").is_file());
    validate_recipe_file(&install_dir.join("moss.json")).unwrap();

    // Export rejects a bad input recipe and names the file.
    let bad_file = work.join("bad-recipe.json");
    let mut bad_spec: Value = serde_json::from_str(&std::fs::read_to_string(&moss).unwrap()).unwrap();
    bad_spec["id"] = Value::String("iron".to_string());
    std::fs::write(&bad_file, serde_json::to_string_pretty(&bad_spec).unwrap()).unwrap();
    let err = export_recipe_pack(&[moss.clone(), bad_file.clone()], &work.join("bad.zip"), None)
        .unwrap_err();
    let msg = err.one_line();
    assert!(msg.contains("bad-recipe.json"), "{msg}");
    assert!(msg.contains("shadows a built-in"), "{msg}");
    assert!(!work.join("bad.zip").exists());

    // Bad manifest in the zip names pack.json.
    let bad_manifest_pack = work.join("bad-manifest.zip");
    write_stored_zip(
        &bad_manifest_pack,
        &[(
            "pack.json",
            br#"{"format":"not-glaze","version":1,"name":"Bad","recipes":[{"file":"recipes/moss.json","id":"moss","name":"Moss"}]}"#,
        )],
    );
    let err = install_recipe_pack(&bad_manifest_pack, &work.join("none")).unwrap_err();
    let msg = err.one_line();
    assert!(msg.contains("pack.json"), "{msg}");
    assert!(msg.contains("format must be"), "{msg}");

    // Invalid recipe inside the zip names the failing entry and writes nothing.
    let bad_recipe_pack = work.join("bad-entry.zip");
    write_stored_zip(
        &bad_recipe_pack,
        &[
            (
                "pack.json",
                br#"{"format":"glaze-recipe-pack","version":1,"name":"Bad Entry","recipes":[{"file":"recipes/broken.json","id":"broken","name":"Broken"}]}"#,
            ),
            ("recipes/broken.json", br#"{ "format": "glaze-recipe" }"#),
        ],
    );
    let target = work.join("nothing");
    let err = install_recipe_pack(&bad_recipe_pack, &target).unwrap_err();
    let msg = err.one_line();
    assert!(msg.contains("recipes/broken.json"), "{msg}");
    assert!(msg.contains("invalid recipe spec"), "{msg}");
    assert!(!target.exists(), "nothing may be written for an invalid pack");
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn parse_saved_recipe_json_is_strict_about_block_fields() {
    let work = temp_dir("strict");
    let source = design("rusty iron plate", 1, 1).unwrap().variants[0]
        .project
        .clone();
    let spec = project_to_recipe_spec(
        &source,
        &SaveRecipeInput {
            id: Some("strict-test".to_string()),
            name: Some("Strict Test".to_string()),
            ..Default::default()
        },
    )
    .unwrap();
    let mut value = serde_json::to_value(&spec).unwrap();
    value["params"]["seed"] = Value::from("nope");
    let text = serde_json::to_string(&value).unwrap();
    assert!(parse_recipe_str(&text).is_err());
    let mut value = serde_json::to_value(&spec).unwrap();
    value["params"]["resolution"] = Value::from(1);
    let err = parse_recipe_str(&serde_json::to_string(&value).unwrap()).unwrap_err();
    assert!(err.one_line().contains("params.resolution"), "{}", err.one_line());
    let _ = std::fs::remove_dir_all(&work);
}
