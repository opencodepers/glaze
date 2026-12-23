//! v1.8.0 features: curve and path nodes, tile sampler offsets, reusable material
//! and graph presets, and the exported map set used by the 2D preview.

use glaze_core::eval::{evaluate, MAP_KEYS};
use glaze_core::graph::{load_project, load_validated, Node, Project};
use glaze_core::reuse::{
    apply_preset, extract_graph_preset, extract_material_preset, find_preset, import_preset,
    list_presets, load_preset_file, parse_preset_str, preset_to_json, remove_preset, save_preset,
    validate_preset, PresetKind, REUSE_FORMAT,
};
use glaze_core::tile::tile_check_image;
use std::path::PathBuf;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v180-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn new_nodes_are_registered_with_docs_and_examples() {
    for id in [
        "curve_gradient",
        "shape_path",
        "spline_warp",
        "tile_sampler",
    ] {
        let spec = glaze_core::node_spec(id).unwrap_or_else(|| panic!("{id} missing"));
        assert!(spec.doc.len() > 40);
        assert!(
            glaze_core::nodes::node_example(id).is_some(),
            "{id} needs an example"
        );
    }
    let count = glaze_core::node_count();
    assert_eq!(
        count, 122,
        "built-in node library including v2.2.0 iterator, scatter, shape, scripting, mesh AO and volumetric nodes"
    );
}

#[test]
fn curve_gradient_is_driven_by_the_curve_and_tiles() {
    let mut p = Project::empty("Curve");
    p.nodes
        .push(Node::new("ramp", "curve_gradient").with_param("mode", "mirror"));
    p.nodes.push(
        Node::new("ramp_loop", "curve_gradient")
            .with_param("mode", "repeat")
            .with_param("curve", "0,0.2;0.5,0.9;1,0.2"),
    );
    p.add_node(Node::new("mix", "blend_gray").with_param("mode", "mix"));
    p.add_node(Node::new("col", "color_ramp").with_param("stops", "0:#102030;1:#f0e0c0"));
    p.add_node(Node::new("mat", "material"));
    p.connect("ramp", "out", "col", "in");
    p.connect("ramp_loop", "out", "mix", "a");
    p.connect("ramp", "out", "mix", "b");
    p.connect("mix", "out", "mat", "height");
    p.connect("col", "out", "mat", "base_color");
    p.connect("ramp", "out", "mat", "roughness");
    p.connect("ramp_loop", "out", "mat", "metallic");
    p.connect("ramp", "out", "mat", "ao");
    let ev = evaluate(&p, Some(64)).unwrap();
    let img = ev.material.height.clone();
    let data = img.gray_data();
    let min = data.iter().cloned().fold(f32::MAX, f32::min);
    let max = data.iter().cloned().fold(f32::MIN, f32::max);
    assert!(
        max - min > 0.2,
        "curve gradient should vary across the tile"
    );
    assert!(
        tile_check_image("ramp", &img).seamless,
        "curve gradient should tile"
    );
    // A steeper curve changes the result: compare against the default curve.
    let mut p2 = p.clone();
    p2.nodes
        .iter_mut()
        .find(|n| n.id == "ramp")
        .unwrap()
        .params
        .insert("curve".into(), serde_json::json!("0,1;0.5,0;1,1"));
    let ev2 = evaluate(&p2, Some(64)).unwrap();
    assert_ne!(
        img.gray_data()
            .iter()
            .map(|v| v.to_bits())
            .collect::<Vec<_>>(),
        ev2.material
            .height
            .gray_data()
            .iter()
            .map(|v| v.to_bits())
            .collect::<Vec<_>>()
    );
}

#[test]
fn spline_warp_and_shape_path_follow_the_path_and_tile() {
    let mut p = Project::empty("Paths");
    p.nodes
        .push(Node::new("stripes", "wave").with_param("frequency", 6));
    p.nodes.push(
        Node::new("bend", "spline_warp")
            .with_param("strength", 0.15)
            .with_param("radius", 0.25),
    );
    p.nodes.push(
        Node::new("beads", "shape_path")
            .with_param("count", 6)
            .with_param("size", 0.08),
    );
    p.nodes
        .push(Node::new("mix", "blend_gray").with_param("mode", "max"));
    p.add_node(Node::new("col", "color_ramp"));
    p.add_node(Node::new("mat", "material"));
    p.connect("stripes", "out", "bend", "image");
    p.connect("bend", "out", "mix", "a");
    p.connect("beads", "out", "mix", "b");
    p.connect("mix", "out", "mat", "height");
    p.connect("beads", "out", "col", "in");
    p.connect("col", "out", "mat", "base_color");
    p.connect("bend", "out", "mat", "roughness");
    p.connect("beads", "out", "mat", "metallic");
    p.connect("bend", "out", "mat", "ao");
    let ev = evaluate(&p, Some(64)).unwrap();
    let bend = ev
        .outputs
        .get(&("bend".to_string(), "out".to_string()))
        .unwrap();
    let stripes = ev
        .outputs
        .get(&("stripes".to_string(), "out".to_string()))
        .unwrap();
    assert_ne!(
        bend.gray_data()
            .iter()
            .map(|v| v.to_bits())
            .collect::<Vec<_>>(),
        stripes
            .gray_data()
            .iter()
            .map(|v| v.to_bits())
            .collect::<Vec<_>>(),
        "spline warp must change the image"
    );
    assert!(tile_check_image("bend", bend).seamless, "spline warp tiles");
    let beads = ev
        .outputs
        .get(&("beads".to_string(), "out".to_string()))
        .unwrap();
    assert!(
        beads.gray_data().iter().any(|v| *v > 0.9),
        "shape path places shapes"
    );
    assert!(
        tile_check_image("beads", beads).seamless,
        "shape path tiles"
    );

    // Moving the path changes where the warp pulls.
    let mut p2 = p.clone();
    p2.nodes
        .iter_mut()
        .find(|n| n.id == "bend")
        .unwrap()
        .params
        .insert("path".into(), serde_json::json!("0.1,0.1;0.9,0.1;0.9,0.9"));
    let ev2 = evaluate(&p2, Some(64)).unwrap();
    let bend2 = ev2
        .outputs
        .get(&("bend".to_string(), "out".to_string()))
        .unwrap();
    assert_ne!(
        bend.gray_data()
            .iter()
            .map(|v| v.to_bits())
            .collect::<Vec<_>>(),
        bend2
            .gray_data()
            .iter()
            .map(|v| v.to_bits())
            .collect::<Vec<_>>()
    );
}

#[test]
fn tile_sampler_repeats_offsets_and_staggers_without_breaking_tiling() {
    let mut p = Project::empty("Tiles");
    p.nodes
        .push(Node::new("noise", "fbm").with_param("scale", 4));
    p.nodes
        .push(Node::new("col", "color_ramp").with_param("stops", "0:#203040;1:#e0c090"));
    p.nodes.push(
        Node::new("tiles", "tile_sampler")
            .with_param("repeat_x", 3)
            .with_param("repeat_y", 2)
            .with_param("offset_x", 0.25)
            .with_param("offset_y", 0.1)
            .with_param("stagger", 0.5)
            .with_param("rotate", false)
            .with_param("variation", 0.0),
    );
    p.add_node(Node::new("mat", "material"));
    p.connect("noise", "out", "col", "in");
    p.connect("col", "out", "tiles", "image");
    p.connect("tiles", "out", "mat", "base_color");
    p.connect("noise", "out", "mat", "height");
    p.connect("noise", "out", "mat", "roughness");
    p.connect("noise", "out", "mat", "metallic");
    p.connect("noise", "out", "mat", "ao");
    let ev = evaluate(&p, Some(96)).unwrap();
    let tiled = ev
        .outputs
        .get(&("tiles".to_string(), "out".to_string()))
        .unwrap();
    assert!(
        tile_check_image("tiled", tiled).seamless,
        "tile sampler output tiles"
    );
    // With stagger the top and bottom rows are shifted, so the image is not simply periodic in y with period 1/2.
    let mut p2 = p.clone();
    p2.nodes
        .iter_mut()
        .find(|n| n.id == "tiles")
        .unwrap()
        .params
        .insert("stagger".into(), serde_json::json!(0.0));
    let ev2 = evaluate(&p2, Some(96)).unwrap();
    let plain = ev2
        .outputs
        .get(&("tiles".to_string(), "out".to_string()))
        .unwrap();
    let probe = 48 * 96 + 5; // second row of copies, where stagger shifts the source
    assert_ne!(tiled.rgba_data()[probe], plain.rgba_data()[probe]);
}

#[test]
fn exported_map_set_contains_all_seven_maps_from_example_material() {
    let project = load_validated("../../examples/materials/curve_paths.glaze").unwrap();
    let ev = evaluate(&project, Some(64)).unwrap();
    for key in MAP_KEYS {
        let map = ev
            .material
            .map(key)
            .unwrap_or_else(|| panic!("missing map {key}"));
        assert_eq!((map.width, map.height), (64, 64));
    }
    assert!(project
        .nodes
        .iter()
        .any(|n| n.node_type == "curve_gradient"));
    assert!(project.nodes.iter().any(|n| n.node_type == "spline_warp"));
    assert!(project.nodes.iter().any(|n| n.node_type == "shape_path"));
    assert!(project.nodes.iter().any(|n| n.node_type == "tile_sampler"));
}

#[test]
fn material_preset_round_trips_and_applies_to_another_document() {
    let source = load_validated("../../examples/materials/curve_paths.glaze").unwrap();
    let preset =
        extract_material_preset(&source, "material", "Curve Paths", "Curve node demo").unwrap();
    assert_eq!(preset.kind, PresetKind::Material);
    assert_eq!(preset.format, REUSE_FORMAT);
    assert!(preset.nodes.iter().any(|n| n.id == "ramp"));
    assert!(preset.nodes.iter().any(|n| n.id == "material"));
    validate_preset(&preset).unwrap();
    let json = preset_to_json(&preset).unwrap();
    let parsed = parse_preset_str(&json).unwrap();
    assert_eq!(parsed, preset);

    // A fresh starter document receives the material by replacing its graph.
    let mut target = load_project("../../examples/materials/enamel_paint.glaze").unwrap();
    target.seed = source.seed;
    let report = apply_preset(&mut target, &preset, true).unwrap();
    assert!(report.replaced);
    assert_eq!(report.material_node.as_deref(), Some("material"));
    target.validate_strict().unwrap();
    let a = evaluate(&target, Some(64)).unwrap().material;
    let b = evaluate(&source, Some(64)).unwrap().material;
    assert_eq!(a.height.gray_data(), b.height.gray_data());
    assert_eq!(a.base_color.rgba_data(), b.base_color.rgba_data());

    // Inserting the material into a layered document adds it as a top layer.
    let layered = load_validated("../../examples/materials/painted_metal.glaze").unwrap();
    assert!(!layered.layers.is_empty());
    let mut target2 = layered.clone();
    let report2 = apply_preset(&mut target2, &preset, false).unwrap();
    assert!(!report2.replaced);
    assert!(report2.layer.is_some());
    assert_eq!(target2.layers.len(), layered.layers.len() + 1);
    target2.validate_strict().unwrap();
    let new_mat = report2.material_node.unwrap();
    assert_eq!(target2.layers.last().unwrap().material, new_mat);
}

#[test]
fn graph_preset_extracts_a_branch_and_inserts_with_fresh_ids() {
    let source = load_validated("../../examples/materials/curve_paths.glaze").unwrap();
    let preset = extract_graph_preset(
        &source,
        &["tiled".to_string()],
        "Tiled ramp branch",
        "Curve ramp through the tile sampler",
    )
    .unwrap();
    assert_eq!(preset.kind, PresetKind::Graph);
    let ids: Vec<&str> = preset.nodes.iter().map(|n| n.id.as_str()).collect();
    assert!(ids.contains(&"tiled"));
    assert!(ids.contains(&"ramp"));
    assert!(ids.contains(&"ramp_col"));
    assert!(!ids.contains(&"material"));
    assert!(!ids.contains(&"beads"));
    validate_preset(&preset).unwrap();

    let mut target = load_validated("../../examples/materials/brick_wall.glaze").unwrap();
    let before: std::collections::BTreeSet<String> =
        target.nodes.iter().map(|n| n.id.clone()).collect();
    let report = apply_preset(&mut target, &preset, false).unwrap();
    assert!(!report.replaced);
    assert_eq!(report.inserted_nodes.len(), preset.nodes.len());
    for id in &report.inserted_nodes {
        assert!(
            !before.contains(id),
            "inserted id {id} collides with existing nodes"
        );
    }
    target.validate_strict().unwrap();
    assert!(target.nodes.iter().any(|n| n.node_type == "tile_sampler"));
    // Applying the same preset twice keeps ids unique.
    let report2 = apply_preset(&mut target, &preset, false).unwrap();
    target.validate_strict().unwrap();
    let mut all: Vec<&str> = target.nodes.iter().map(|n| n.id.as_str()).collect();
    let total = all.len();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), total, "node ids stay unique after two inserts");
    assert_eq!(report2.inserted_nodes.len(), preset.nodes.len());
}

#[test]
fn invalid_presets_are_rejected() {
    let source = load_validated("../../examples/materials/curve_paths.glaze").unwrap();
    let mut preset = extract_material_preset(&source, "material", "Bad", "").unwrap();
    preset.format = "other".into();
    assert!(validate_preset(&preset).is_err());
    let mut bad = extract_graph_preset(&source, &["tiled".to_string()], "Bad graph", "").unwrap();
    bad.connections[0].to_port = "nope".into();
    assert!(validate_preset(&bad).is_err());
    // A material node is refused in a graph preset and a non-material node in a material preset.
    assert!(extract_graph_preset(&source, &["material".to_string()], "x", "").is_err());
    assert!(extract_material_preset(&source, "ramp", "x", "").is_err());
    // Unknown JSON fields are refused.
    let good = extract_material_preset(&source, "material", "Good", "").unwrap();
    let text = preset_to_json(&good).unwrap();
    let extra = text.replacen("\"version\": 1,", "\"version\": 1,\n  \"extra\": true,", 1);
    assert!(parse_preset_str(&extra).is_err());
}

#[test]
fn preset_store_lists_finds_imports_exports_and_removes() {
    let dir = temp_dir("store");
    let source = load_validated("../../examples/materials/curve_paths.glaze").unwrap();
    let material =
        extract_material_preset(&source, "material", "Curve Paths", "Store test").unwrap();
    let graph = extract_graph_preset(&source, &["beads".to_string()], "Bead branch", "").unwrap();
    let p1 = save_preset(&dir, &material).unwrap();
    assert!(p1.ends_with("curve_paths.glazepreset"));
    let p2 = save_preset(&dir, &graph).unwrap();
    assert!(p2.exists());
    let list = list_presets(&dir).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].name, "Bead branch");
    assert_eq!(list[1].kind, PresetKind::Material);
    let (path, found) = find_preset(&dir, "curve paths").unwrap();
    assert_eq!(path, p1);
    assert_eq!(found, material);
    let export = dir.join("out/exported.glazepreset");
    let written = glaze_core::reuse::export_preset_file(&dir, "Curve Paths", &export).unwrap();
    assert!(written.is_file());
    assert_eq!(load_preset_file(&written).unwrap(), material);
    // Import into a second store.
    let dir2 = temp_dir("store2");
    let imported = import_preset(&dir2, &written).unwrap();
    assert!(imported.ends_with("curve_paths.glazepreset"));
    assert_eq!(list_presets(&dir2).unwrap().len(), 1);
    remove_preset(&dir2, "Curve Paths").unwrap();
    assert!(list_presets(&dir2).unwrap().is_empty());
    assert!(find_preset(&dir2, "Curve Paths").is_err());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}
