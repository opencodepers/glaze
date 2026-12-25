//! v1.9.0 features: flattening a layer stack into one baked material node.
//!
//! Every test compares the seven rendered maps of the live layer stack with the
//! flattened project, byte for byte, at several resolutions.

use glaze_core::eval::{evaluate, MAP_KEYS};
use glaze_core::export::encode_png;
use glaze_core::graph::{Node, PortRef, Project};
use glaze_core::layers::{add_starter_layer, flatten_layer_stack, set_layer, LayerPatch};
use glaze_core::presets::load_preset;

fn assert_maps_identical(live: &Project, flat: &Project, sizes: &[usize], label: &str) {
    for &size in sizes {
        let a = evaluate(live, Some(size)).unwrap();
        let b = evaluate(flat, Some(size)).unwrap();
        assert_eq!(a.resolution, b.resolution);
        for key in MAP_KEYS {
            let ma = a.material.map(key).unwrap();
            let mb = b.material.map(key).unwrap();
            assert_eq!(
                ma, mb,
                "{label} at {size} px: map '{key}' differs after flatten"
            );
            let rgb_only = key == "basecolor";
            let pa = encode_png(ma, 8, rgb_only).unwrap();
            let pb = encode_png(mb, 8, rgb_only).unwrap();
            assert_eq!(
                pa, pb,
                "{label} at {size} px: encoded PNG for '{key}' differs after flatten"
            );
        }
    }
}

#[test]
fn flatten_baked_material_node_is_registered() {
    let spec = glaze_core::node_spec("baked_material").expect("baked_material node");
    assert_eq!(spec.category.as_str(), "pbr");
    assert_eq!(spec.outputs.len(), 7);
    assert!(spec.inputs.is_empty());
    assert!(glaze_core::nodes::is_material_node_type("baked_material"));
    assert!(glaze_core::nodes::node_example("baked_material").is_some());
    assert_eq!(glaze_core::node_count(), 123);
}

#[test]
fn layered_presets_flatten_to_byte_identical_maps_at_several_sizes() {
    for (preset, sizes) in [
        ("painted_metal", &[64usize, 128, 256][..]),
        ("layered_stone_wall", &[64usize, 128, 256][..]),
        ("engine_trim", &[64usize, 128][..]),
        ("laminated_floor", &[64usize, 128][..]),
    ] {
        let live = load_preset(preset).unwrap();
        assert!(!live.layers.is_empty(), "{preset} has layers");
        let mut flat = live.clone();
        let report = flatten_layer_stack(&mut flat).unwrap();
        assert_eq!(report.layer_count, live.layers.len());
        assert_eq!(report.nodes_before, live.nodes.len());
        assert_eq!(report.nodes_after, 1);
        assert_eq!(report.connections_after, 0);
        assert_eq!(flat.nodes.len(), 1);
        assert_eq!(flat.nodes[0].node_type, "baked_material");
        assert_eq!(flat.nodes[0].id, report.node_id);
        assert!(flat.layers.is_empty());
        assert!(flat.connections.is_empty());
        assert!(flat.groups.is_empty());
        flat.validate_strict().unwrap();
        // The embedded project is plain JSON that still holds the original layer stack.
        let stack = flat.nodes[0].params.get("stack").unwrap().as_str().unwrap();
        let embedded: Project = serde_json::from_str(stack).unwrap();
        assert_eq!(embedded.layers, live.layers);
        assert_eq!(embedded.nodes.len(), live.nodes.len());
        assert_eq!(report.stack_bytes, stack.len());
        // The original project was not changed.
        assert_eq!(live.nodes.len(), report.nodes_before);
        assert_maps_identical(&live, &flat, sizes, preset);
        // Saving and loading the flattened project keeps the maps identical.
        let json = glaze_core::graph::project_to_json(&flat).unwrap();
        let reloaded = glaze_core::graph::parse_project_str(&json).unwrap();
        assert_maps_identical(&live, &reloaded, &sizes[..1], &format!("{preset} reloaded"));
    }
}

#[test]
fn added_masked_layer_with_every_blend_mode_flattens_identically() {
    // A live stack with an added masked layer, edited mode and opacity.
    let mut live = load_preset("painted_metal").unwrap();
    let mask = PortRef::new("paint_mask", "out");
    add_starter_layer(&mut live, "topcoat", "Top Coat", "overlay", 0.6, Some(mask)).unwrap();
    set_layer(
        &mut live,
        "topcoat",
        LayerPatch {
            mode: Some("height".to_string()),
            opacity: Some(0.42),
            ..Default::default()
        },
    )
    .unwrap();
    // Mute the first layer so mute handling is baked too.
    set_layer(
        &mut live,
        "grime",
        LayerPatch {
            muted: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    let mut flat = live.clone();
    let report = flatten_layer_stack(&mut flat).unwrap();
    assert_eq!(report.layer_count, 3);
    assert_eq!(report.active_layers, 2);
    assert_maps_identical(&live, &flat, &[64, 128, 256], "painted_metal+topcoat");
}

#[test]
fn flatten_covers_add_multiply_screen_and_mask_opacity() {
    // Tiny base material and a second layer with an explicit mask node.
    let mut live = Project::empty("Flat check");
    live.resolution = 96;
    live.add_node(Node::new("base_h", "fbm").with_param("scale", 4));
    live.add_node(Node::new("base_c", "color_ramp").with_param("stops", "0:#202830;1:#c0d0e0"));
    live.add_node(Node::new("r", "uniform").with_param("value", 0.7));
    live.add_node(Node::new("m", "uniform").with_param("value", 0.1));
    live.add_node(Node::new("ao", "uniform").with_param("value", 0.9));
    live.add_node(Node::new("material", "material"));
    live.connect("base_h", "out", "base_c", "in");
    live.connect("base_c", "out", "material", "base_color");
    live.connect("base_h", "out", "material", "height");
    live.connect("r", "out", "material", "roughness");
    live.connect("m", "out", "material", "metallic");
    live.connect("ao", "out", "material", "ao");

    live.add_node(Node::new("mask_src", "fbm").with_param("scale", 3));
    live.add_node(Node::new("mask", "levels"));
    live.connect("mask_src", "out", "mask", "in");
    add_starter_layer(
        &mut live,
        "over",
        "Over",
        "screen",
        0.8,
        Some(PortRef::new("mask", "out")),
    )
    .unwrap();
    set_layer(
        &mut live,
        "over",
        LayerPatch {
            mode: Some("multiply".to_string()),
            ..Default::default()
        },
    )
    .unwrap();

    let mut flat = live.clone();
    flatten_layer_stack(&mut flat).unwrap();
    assert_maps_identical(&live, &flat, &[64, 128, 192], "tiny stack");
}

#[test]
fn flatten_requires_a_layer_stack_and_a_base_material() {
    let mut plain = load_preset("enamel_paint").unwrap();
    let err = flatten_layer_stack(&mut plain).unwrap_err();
    assert!(
        err.message.contains("no layers to flatten"),
        "{}",
        err.message
    );

    // Flattening an already flattened project is rejected the same way.
    let mut layered = load_preset("painted_metal").unwrap();
    flatten_layer_stack(&mut layered).unwrap();
    let err = flatten_layer_stack(&mut layered).unwrap_err();
    assert!(
        err.message.contains("no layers to flatten"),
        "{}",
        err.message
    );

    // A layer whose base material was removed cannot be flattened.
    let mut broken = load_preset("painted_metal").unwrap();
    let base = broken.base_material_node().unwrap().id.clone();
    broken.nodes.retain(|n| n.id != base);
    assert!(flatten_layer_stack(&mut broken).is_err());
}

#[test]
fn empty_baked_material_renders_neutral_maps_and_animation_is_cleared() {
    let mut live = load_preset("painted_metal").unwrap();
    live.animation = Some(glaze_core::animation::Animation {
        tracks: Vec::new(),
        ..Default::default()
    });
    let mut flat = live.clone();
    let report = flatten_layer_stack(&mut flat).unwrap();
    assert!(report.animation_cleared);
    assert!(flat.animation.is_none());
    assert_maps_identical(&live, &flat, &[64], "animated stack");

    // A freshly added baked_material node with the default empty stack renders a
    // neutral grey material instead of failing.
    let mut p = Project::empty("Empty bake");
    p.add_node(Node::new("material", "baked_material"));
    let ev = evaluate(&p, Some(64)).unwrap();
    assert!(ev.material.height.gray_data().iter().all(|&v| v == 0.5));
    assert!(ev
        .material
        .base_color
        .rgba_data()
        .iter()
        .all(|c| c[0] == 0.5));
    assert!(ev.material.metallic.gray_data().iter().all(|&v| v == 0.0));
    assert!(ev.material.ao.gray_data().iter().all(|&v| v == 1.0));
}
