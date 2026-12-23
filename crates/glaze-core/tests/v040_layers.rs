//! v0.4.0 acceptance tests: layer stack evaluation, blend modes, format migration,
//! determinism, preset layers and tiling for every new post node output.

use glaze_core::eval::{evaluate, MAP_KEYS};
use glaze_core::graph::{
    parse_project_str, project_to_json, save_project, Layer, Node, PortRef, Project,
    CURRENT_VERSION,
};
use glaze_core::layers::{self, LayerPatch};
use glaze_core::nodes::{node_spec, node_specs, NodeCategory};
use glaze_core::presets::{load_preset, PRESETS};
use glaze_core::tile::{all_seamless, tile_check_maps};

fn simple_material(id: &str, color: &str, height: f64, rough: f64, metal: f64) -> Vec<Node> {
    vec![
        Node::new(format!("{id}_h"), "uniform").with_param("value", height),
        Node::new(format!("{id}_c"), "color_ramp")
            .with_param("stops", format!("0:{color};1:{color}")),
        Node::new(format!("{id}_r"), "uniform").with_param("value", rough),
        Node::new(format!("{id}_m"), "uniform").with_param("value", metal),
        Node::new(format!("{id}_a"), "uniform").with_param("value", 0.9),
        Node::new(format!("{id}_mat"), "material"),
    ]
}

fn connect_material(p: &mut Project, id: &str) {
    p.connect(&format!("{id}_h"), "out", &format!("{id}_c"), "in");
    p.connect(
        &format!("{id}_c"),
        "out",
        &format!("{id}_mat"),
        "base_color",
    );
    p.connect(&format!("{id}_h"), "out", &format!("{id}_mat"), "height");
    p.connect(&format!("{id}_r"), "out", &format!("{id}_mat"), "roughness");
    p.connect(&format!("{id}_m"), "out", &format!("{id}_mat"), "metallic");
    p.connect(&format!("{id}_a"), "out", &format!("{id}_mat"), "ao");
}

fn two_layer_project(mode: &str, opacity: f32, mask: Option<PortRef>) -> Project {
    let mut p = Project::empty("layers");
    p.resolution = 64;
    p.nodes
        .extend(simple_material("base", "#202020", 0.25, 0.8, 0.0));
    p.nodes
        .extend(simple_material("top", "#e0e0e0", 0.75, 0.2, 1.0));
    connect_material(&mut p, "base");
    connect_material(&mut p, "top");
    layers::add_layer(&mut p, "top", "Top", "top_mat", mode, opacity, mask).unwrap();
    p
}

#[test]
fn layer_stack_blends_base_and_top_deterministically() {
    let p = two_layer_project("normal", 1.0, None);
    assert!(p.validate().is_empty(), "{:?}", p.validate());
    let a = evaluate(&p, Some(64)).unwrap();
    let b = evaluate(&p, Some(64)).unwrap();
    assert_eq!(a.material.base_color, b.material.base_color);
    assert_eq!(a.material.height, b.material.height);
    assert_eq!(a.material.normal, b.material.normal);
    assert_eq!(a.material.roughness, b.material.roughness);
    assert_eq!(a.material.orm, b.material.orm);
    // Normal at opacity 1 is the top layer completely.
    let c = a.material.base_color.rgba_data()[0];
    assert!(
        (c[0] - (0xe0 as f32 / 255.0)).abs() < 0.01,
        "top layer should replace base: {c:?}"
    );
    assert!((a.material.height.gray_data()[0] - 0.75).abs() < 1e-6);
}

#[test]
fn opacity_mask_mute_and_solo_work() {
    let p = two_layer_project("normal", 0.5, None);
    let ev = evaluate(&p, Some(64)).unwrap();
    let base = 0x20 as f32 / 255.0;
    let top = 0xe0 as f32 / 255.0;
    let expected = base + (top - base) * 0.5;
    let got = ev.material.base_color.rgba_data()[0][0];
    assert!(
        (got - expected).abs() < 1e-3,
        "half opacity mix: {got} vs {expected}"
    );

    // Mask comes from a gray output and scales the blend.
    let mut masked = p.clone();
    masked.add_node(Node::new("half_mask", "uniform").with_param("value", 0.25));
    masked.layers[0].mask = Some(PortRef::new("half_mask", "out"));
    let ev = evaluate(&masked, Some(64)).unwrap();
    let expected = base + (top - base) * 0.5 * 0.25;
    assert!((ev.material.base_color.rgba_data()[0][0] - expected).abs() < 1e-3);

    // Muted layer leaves the base untouched.
    let mut muted = p.clone();
    muted.layers[0].muted = true;
    let ev = evaluate(&muted, Some(64)).unwrap();
    assert!((ev.material.base_color.rgba_data()[0][0] - base).abs() < 1e-3);

    // Solo on another layer hides non-solo layers.
    let mut solo = two_layer_project("normal", 1.0, None);
    solo.nodes
        .extend(simple_material("third", "#404040", 0.5, 0.5, 0.0));
    connect_material(&mut solo, "third");
    layers::add_layer(
        &mut solo,
        "third",
        "Third",
        "third_mat",
        "normal",
        1.0,
        None,
    )
    .unwrap();
    solo.layers[0].solo = true;
    let ev = evaluate(&solo, Some(64)).unwrap();
    assert!(
        (ev.material.base_color.rgba_data()[0][0] - top).abs() < 0.01,
        "solo top only"
    );
    solo.layers[0].solo = false;
    solo.layers[1].solo = true;
    let ev = evaluate(&solo, Some(64)).unwrap();
    assert!(
        (ev.material.base_color.rgba_data()[0][0] - 0x40 as f32 / 255.0).abs() < 0.01,
        "solo third only"
    );
}

#[test]
fn every_blend_mode_matches_its_defined_math() {
    let base = 0x20 as f32 / 255.0;
    let top = 0xe0 as f32 / 255.0;
    let expect = |mode: &str| -> f32 {
        match mode {
            "normal" => top,
            "add" => (base + top).min(1.0),
            "multiply" => base * top,
            "screen" => 1.0 - (1.0 - base) * (1.0 - top),
            "overlay" => {
                if base < 0.5 {
                    2.0 * base * top
                } else {
                    1.0 - 2.0 * (1.0 - base) * (1.0 - top)
                }
            }
            "max" => base.max(top),
            "min" => base.min(top),
            // Height mode uses height difference as weight: top height 0.75 vs base 0.25 -> weight 1.
            "height" => top,
            _ => unreachable!(),
        }
    };
    for mode in layers::LAYER_BLEND_MODES {
        let p = two_layer_project(mode, 1.0, None);
        let ev = evaluate(&p, Some(64)).unwrap();
        let got = ev.material.base_color.rgba_data()[0][0];
        assert!(
            (got - expect(mode)).abs() < 1e-3,
            "mode {mode}: got {got}, expected {}",
            expect(mode)
        );
    }
    // Height mode weight drops when the layer height is lower than the base.
    let mut low = two_layer_project("height", 1.0, None);
    for n in &mut low.nodes {
        if n.id == "top_h" {
            n.params.insert("value".to_string(), 0.15.into());
        }
    }
    let ev = evaluate(&low, Some(64)).unwrap();
    let w = (0.5f32 + (0.15f32 - 0.25) * 2.0).clamp(0.0, 1.0);
    let expected = base + (top - base) * w;
    let got = ev.material.base_color.rgba_data()[0][0];
    assert!(
        (got - expected).abs() < 1e-3,
        "height weight: {got} vs {expected}"
    );
}

#[test]
fn format_v1_loads_without_layers_and_saves_as_current() {
    assert_eq!(CURRENT_VERSION, 5);
    let mut v1 = Project::empty("old");
    v1.version = 1;
    v1.layers.clear();
    v1.nodes
        .extend(simple_material("base", "#404040", 0.5, 0.5, 0.0));
    connect_material(&mut v1, "base");
    let json = project_to_json(&v1).unwrap();
    assert!(
        !json.contains("\"layers\""),
        "v1-style project has no layers field: {json}"
    );
    let parsed = parse_project_str(&json).unwrap();
    assert_eq!(parsed.version, CURRENT_VERSION);
    assert!(parsed.layers.is_empty());
    assert!(parsed.validate().is_empty(), "{:?}", parsed.validate());

    // Saving writes the current format version (v3).
    let dir = std::env::temp_dir().join(format!("glaze-v040-migrate-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("old.glaze");
    save_project(&path, &parsed).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let saved = parse_project_str(&text).unwrap();
    assert_eq!(saved.version, CURRENT_VERSION);
    assert!(saved.layers.is_empty());

    // A v1 project that declares layers is rejected within validation.
    let mut bad = v1.clone();
    bad.layers.push(Layer::new("oops", "base_mat"));
    let errors = bad.validate();
    assert!(
        errors.iter().any(|e| e
            .message
            .contains("layers require project format version 2")),
        "{:?}",
        errors
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn layer_validation_rejects_bad_layers() {
    let mut p = two_layer_project("normal", 1.0, None);
    p.layers[0].mode = "bogus".to_string();
    p.layers[0].opacity = 2.0;
    p.layers[0].mask = Some(PortRef::new("base_c", "out"));
    let text = p
        .validate()
        .iter()
        .map(|e| e.one_line())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("unknown blend mode 'bogus'"), "{text}");
    assert!(
        text.contains("layer opacity must be a finite number"),
        "{text}"
    );
    assert!(text.contains("must be a gray output"), "{text}");

    let mut dup = two_layer_project("normal", 1.0, None);
    dup.layers.push(dup.layers[0].clone());
    let text = dup
        .validate()
        .iter()
        .map(|e| e.one_line())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("duplicate layer id"), "{text}");
    assert!(
        text.contains("duplicate")
            || text.contains("more than one layer")
            || text.contains("referenced by more than one layer"),
        "{text}"
    );
}

#[test]
fn layer_editing_helpers_add_reorder_patch_and_remove() {
    let mut p = Project::empty("edit");
    p.resolution = 64;
    p.nodes
        .extend(simple_material("base", "#202020", 0.25, 0.8, 0.0));
    connect_material(&mut p, "base");
    let l1 = layers::add_starter_layer(&mut p, "paint", "Paint", "normal", 0.8, None).unwrap();
    assert_eq!(p.layers.len(), 1);
    assert!(p.node(&l1.material).is_some());
    layers::add_layer(
        &mut p,
        "second",
        "Second",
        &l1.material,
        "normal",
        1.0,
        None,
    )
    .unwrap_err();
    layers::add_starter_layer(&mut p, "second", "Second", "overlay", 0.5, None).unwrap();
    assert!(p.validate().is_empty(), "{:?}", p.validate());
    layers::set_layer(
        &mut p,
        "paint",
        LayerPatch {
            mode: Some("multiply".to_string()),
            opacity: Some(0.4),
            mask: Some(Some(PortRef::new("paint_height", "out"))),
            muted: Some(true),
            solo: Some(true),
            name: Some("Paint coat".to_string()),
        },
    )
    .unwrap();
    let l = p.layer("paint").unwrap();
    assert_eq!(l.mode, "multiply");
    assert_eq!(l.opacity, 0.4);
    assert_eq!(l.name, "Paint coat");
    assert!(l.muted && l.solo);
    assert_eq!(l.mask.as_ref().unwrap().from_port, "out");
    layers::set_layer(
        &mut p,
        "paint",
        LayerPatch {
            mask: Some(None),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(p.layer("paint").unwrap().mask.is_none());
    layers::reorder_layer(&mut p, "second", 0).unwrap();
    assert_eq!(
        p.layers.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(),
        vec!["second", "paint"]
    );
    let nodes_before = p.nodes.len();
    layers::remove_layer(&mut p, "second").unwrap();
    assert_eq!(p.layers.len(), 1);
    assert!(
        p.nodes.len() < nodes_before,
        "exclusive layer nodes are pruned"
    );
    assert!(p.node("second_material").is_none());
    assert!(p.validate().is_empty(), "{:?}", p.validate());
}

#[test]
fn new_post_nodes_exist_in_post_category_and_tile() {
    let post: Vec<_> = node_specs()
        .into_iter()
        .filter(|s| s.category == NodeCategory::Post)
        .collect();
    assert_eq!(post.len(), 8);
    assert_eq!(node_specs().len(), 122);
    for id in [
        "post_levels",
        "box_blur",
        "finish_sharpen",
        "normal_from_height",
        "ao_from_height",
        "color_grade",
        "tonemap",
        "map_splitter",
    ] {
        assert!(post.iter().any(|s| s.id == id), "post node {id} missing");
        assert!(node_spec(id).is_some());
    }
}

#[test]
fn every_post_node_output_tiles_and_is_deterministic() {
    // Build one graph that drives every post node from tileable noise generators.
    let mut p = Project::empty("post");
    p.resolution = 64;
    p.seed = 9;
    p.add_node(
        Node::new("h", "fbm")
            .with_param("scale", 5)
            .with_param("seed", 7),
    );
    p.add_node(
        Node::new("d", "turbulence")
            .with_param("scale", 9)
            .with_param("seed", 3),
    );
    p.add_node(
        Node::new("col", "color_ramp").with_param("stops", "0:#203040;0.5:#b07040;1:#f0e0c0"),
    );
    p.connect("h", "out", "col", "in");
    p.add_node(
        Node::new("levels", "post_levels")
            .with_param("in_low", 0.1)
            .with_param("in_high", 0.9)
            .with_param("contrast", 1.1),
    );
    p.connect("h", "out", "levels", "in");
    p.add_node(Node::new("box", "box_blur").with_param("radius", 5.0));
    p.connect("h", "out", "box", "in");
    p.add_node(
        Node::new("sharp", "finish_sharpen")
            .with_param("amount", 1.2)
            .with_param("radius", 2.0)
            .with_param("threshold", 0.01),
    );
    p.connect("h", "out", "sharp", "in");
    p.add_node(
        Node::new("nrm", "normal_from_height")
            .with_param("strength", 3.0)
            .with_param("detail_blend", 0.4),
    );
    p.connect("h", "out", "nrm", "height");
    p.connect("d", "out", "nrm", "detail");
    p.add_node(
        Node::new("ao", "ao_from_height")
            .with_param("radius", 6.0)
            .with_param("intensity", 2.5),
    );
    p.connect("h", "out", "ao", "height");
    p.add_node(
        Node::new("grade", "color_grade")
            .with_param("temperature", 0.2)
            .with_param("saturation", 1.1)
            .with_param("contrast", 1.05),
    );
    p.connect("col", "out", "grade", "in");
    p.add_node(
        Node::new("tone", "tonemap")
            .with_param("exposure", 0.3)
            .with_param("mode", "aces"),
    );
    p.connect("grade", "out", "tone", "in");
    p.add_node(Node::new("tone_f", "tonemap").with_param("mode", "filmic"));
    p.connect("grade", "out", "tone_f", "in");
    p.add_node(Node::new("tone_r", "tonemap").with_param("mode", "reinhard"));
    p.connect("grade", "out", "tone_r", "in");
    p.add_node(Node::new("split", "map_splitter").with_param("normal_strength", 4.0));
    p.connect("tone", "out", "split", "base_color");
    p.connect("h", "out", "split", "height");
    p.connect("levels", "out", "split", "roughness");
    p.connect("d", "out", "split", "metallic");
    p.connect("ao", "out", "split", "ao");
    // A material so the graph is a valid project; the post outputs are what we check.
    p.add_node(Node::new("r", "uniform").with_param("value", 0.5));
    p.add_node(Node::new("m", "uniform").with_param("value", 0.0));
    p.add_node(Node::new("a", "uniform").with_param("value", 1.0));
    p.add_node(Node::new("mat", "material"));
    p.connect("tone", "out", "mat", "base_color");
    p.connect("h", "out", "mat", "height");
    p.connect("r", "out", "mat", "roughness");
    p.connect("m", "out", "mat", "metallic");
    p.connect("a", "out", "mat", "ao");
    assert!(p.validate().is_empty(), "{:?}", p.validate());

    let a = evaluate(&p, Some(64)).unwrap();
    let b = evaluate(&p, Some(64)).unwrap();
    let check_ports: &[(&str, &str)] = &[
        ("levels", "out"),
        ("box", "out"),
        ("sharp", "out"),
        ("nrm", "normal"),
        ("ao", "out"),
        ("grade", "out"),
        ("tone", "out"),
        ("tone_f", "out"),
        ("tone_r", "out"),
        ("split", "basecolor"),
        ("split", "height"),
        ("split", "normal"),
        ("split", "roughness"),
        ("split", "metallic"),
        ("split", "ao"),
        ("split", "orm"),
    ];
    for (node, port) in check_ports {
        let key = (node.to_string(), port.to_string());
        let img = a
            .outputs
            .get(&key)
            .unwrap_or_else(|| panic!("missing output {node}.{port}"));
        assert_eq!(
            img,
            b.outputs.get(&key).unwrap(),
            "output {node}.{port} must be deterministic"
        );
        let report = glaze_core::tile::tile_check_image(&key.0, img);
        assert!(
            report.seamless,
            "output {node}.{port} has a seam: {report:?}"
        );
        // Non-degenerate: everything is not a single flat value.
        let mut min = f32::MAX;
        let mut max = f32::MIN;
        for px in img.to_rgba().rgba_data() {
            for &v in &px[0..3] {
                min = min.min(v);
                max = max.max(v);
            }
        }
        assert!(max - min > 0.01, "output {node}.{port} is flat");
    }
    // The splitter's outputs match the canonical map-key order and its ORM packs AO/rough/metal.
    let split_norm = a
        .outputs
        .get(&("split".to_string(), "normal".to_string()))
        .unwrap();
    assert!(split_norm.color);
    let orm = a
        .outputs
        .get(&("split".to_string(), "orm".to_string()))
        .unwrap();
    let level = a
        .outputs
        .get(&("levels".to_string(), "out".to_string()))
        .unwrap();
    let ao = a
        .outputs
        .get(&("ao".to_string(), "out".to_string()))
        .unwrap();
    let metal = a
        .outputs
        .get(&("d".to_string(), "out".to_string()))
        .unwrap();
    for i in 0..64 * 64 {
        let px = orm.rgba_data()[i];
        assert!((px[0] - ao.gray_data()[i]).abs() < 1e-5);
        assert!((px[1] - level.gray_data()[i]).abs() < 1e-5);
        assert!((px[2] - metal.gray_data()[i]).abs() < 1e-5);
    }
    // Material maps of the graph still pack ORM and tile.
    let reports = tile_check_maps(&a.material);
    assert!(all_seamless(&reports), "{reports:?}");
    assert_eq!(MAP_KEYS.len(), 7);
}

#[test]
fn new_presets_use_layers_post_nodes_validate_and_tile() {
    assert_eq!(PRESETS.len(), 26);
    for id in [
        "painted_metal",
        "layered_stone_wall",
        "laminated_floor",
        "engine_trim",
    ] {
        let project = load_preset(id).unwrap_or_else(|| panic!("preset {id} missing"));
        assert!(!project.layers.is_empty(), "preset {id} must use layers");
        assert_eq!(project.version, CURRENT_VERSION, "preset {id} uses the current format");
        assert!(
            project.validate().is_empty(),
            "preset {id}: {:?}",
            project.validate()
        );
        assert!(
            project.nodes.iter().any(|n| node_spec(&n.node_type)
                .map(|s| s.category == NodeCategory::Post)
                .unwrap_or(false)),
            "preset {id} must use at least one post node"
        );
        let ev = evaluate(&project, Some(96)).unwrap();
        let reports = tile_check_maps(&ev.material);
        assert!(
            all_seamless(&reports),
            "preset {id} maps must tile: {reports:?}"
        );
    }
}
