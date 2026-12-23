#![allow(unused_mut, clippy::redundant_locals, clippy::bool_assert_comparison)]
//! Focused tests for the v0.3.0 mask, generator and shape nodes.

use glaze_core::eval::evaluate;
use glaze_core::graph::{Node, Project};
use glaze_core::image::Image;
use glaze_core::nodes::{node_specs, NodeCategory};
use glaze_core::tile::{all_seamless, tile_check_image, tile_check_maps};

fn project_with(node_type: &str) -> Project {
    let mut p = Project::empty(node_type);
    p.resolution = 64;
    p.add_node(Node::new("src", "wave"));
    p.add_node(Node::new("n", node_type));
    if let Some(spec) = glaze_core::nodes::node_spec(node_type) {
        for port in spec.inputs {
            if port.optional {
                continue;
            }
            let src = match port.ty {
                glaze_core::nodes::DataType::Gray => "src",
                glaze_core::nodes::DataType::Color => "src",
            };
            p.connect(src, "out", "n", port.name);
        }
    }
    p
}

fn eval_output(p: &Project, port: &str) -> Image {
    let mut q = p.clone();
    if !q.nodes.iter().any(|n| n.id == "mat") {
        q.add_node(Node::new("eval_flat", "uniform").with_param("value", 0.5));
        q.add_node(Node::new("mat", "material"));
        for port in ["base_color", "height", "roughness", "metallic", "ao"] {
            q.connect("eval_flat", "out", "mat", port);
        }
    }
    q.validate_strict().unwrap();
    let ev = evaluate(&q, Some(p.resolution as usize)).unwrap();
    ev.outputs
        .get(&("n".to_string(), port.to_string()))
        .expect("output port")
        .clone()
}

fn set_param(p: &Project, id: &str, param: &str, value: serde_json::Value) -> Project {
    let mut q = p.clone();
    let n = q.nodes.iter_mut().find(|n| n.id == id).expect("node id");
    n.params.insert(param.to_string(), value);
    q
}

fn mean(img: &Image) -> f32 {
    img.gray_data().iter().sum::<f32>() / img.gray_data().len() as f32
}

#[test]
fn new_nodes_are_registered_in_the_mask_category() {
    let specs = node_specs();
    let masks: Vec<&str> = specs
        .iter()
        .filter(|s| s.category == NodeCategory::Mask)
        .map(|s| s.id)
        .collect();
    assert_eq!(masks.len(), 9, "mask nodes: {masks:?}");
    for id in [
        "curve_remap",
        "histogram_scan",
        "distance",
        "slope",
        "cavity",
        "curvature",
        "edge_wear",
        "position_mask",
        "gradient_mask",
    ] {
        assert!(masks.contains(&id), "missing mask node {id}");
    }
    let count = specs
        .iter()
        .filter(|s| s.category == NodeCategory::Generator)
        .count();
    assert_eq!(
        count, 57,
        "generator count (27 + 3 v1.5 shape nodes + 2 v1.7.0 shape nodes + 2 v1.8.0 curve nodes + 4 v2.1.0 curve/path nodes + 17 v2.2.0 iterator, scatter, shape and volumetric nodes + 1 v2.3.0 circular splatter generator + 1 v2.5.0 image input node)"
    );
    for spec in specs.iter().filter(|s| s.category == NodeCategory::Mask) {
        assert_eq!(
            spec.outputs[0].ty,
            glaze_core::nodes::DataType::Gray,
            "{} should output gray",
            spec.id
        );
    }
}

#[test]
fn every_node_is_deterministic_across_two_evaluations() {
    let specs = node_specs();
    let mut project = Project::empty("determinism");
    project.resolution = 64;
    project.add_node(Node::new("src_gray", "wave"));
    project.add_node(
        Node::new("src_color", "color_ramp").with_param("stops", "0:#102040;0.5:#c08040;1:#f0e0c0"),
    );
    project.connect("src_gray", "out", "src_color", "in");
    project.add_node(Node::new("u", "uniform").with_param("value", 0.5));
    project.add_node(Node::new("mat", "material"));
    project.connect("src_color", "out", "mat", "base_color");
    project.connect("src_gray", "out", "mat", "height");
    project.connect("u", "out", "mat", "roughness");
    project.connect("u", "out", "mat", "metallic");
    project.connect("u", "out", "mat", "ao");
    for spec in &specs {
        if spec.id == "material" || spec.category == NodeCategory::Pbr {
            continue;
        }
        let id = format!("t_{}", spec.id);
        project.add_node(Node::new(&id, spec.id));
        for port in spec.inputs {
            if port.optional {
                continue;
            }
            let src = match port.ty {
                glaze_core::nodes::DataType::Color => "src_color",
                glaze_core::nodes::DataType::Gray => "src_gray",
            };
            project.connect(src, "out", &id, port.name);
        }
    }
    project.validate_strict().unwrap();
    let a = evaluate(&project, Some(64)).unwrap();
    let b = evaluate(&project, Some(64)).unwrap();
    assert_eq!(a.outputs.len(), b.outputs.len());
    for (key, img) in &a.outputs {
        assert_eq!(
            img,
            b.outputs.get(key).unwrap(),
            "node output {key:?} is not deterministic"
        );
    }
    let reports = tile_check_maps(&a.material);
    assert!(all_seamless(&reports));
}

#[test]
fn presets_use_the_new_mask_and_scatter_nodes() {
    for id in ["worn_pavement", "terrazzo_tiles", "deco_starburst"] {
        let p = glaze_core::presets::load_preset(id).unwrap_or_else(|| panic!("preset {id}"));
        let p = p;
        p.validate_strict().unwrap();
        let ev = evaluate(&p, Some(96)).unwrap();
        let reports = tile_check_maps(&ev.material);
        assert!(all_seamless(&reports), "preset {id} does not tile");
    }
    let worn = glaze_core::presets::load_preset("worn_pavement").unwrap();
    assert!(worn.nodes.iter().any(|n| n.node_type == "edge_wear"));
    assert!(worn.nodes.iter().any(|n| n.node_type == "cavity"));
    let terrazzo = glaze_core::presets::load_preset("terrazzo_tiles").unwrap();
    assert!(terrazzo
        .nodes
        .iter()
        .any(|n| n.node_type == "tile_generator"));
    assert!(terrazzo
        .nodes
        .iter()
        .any(|n| n.node_type == "scatter_points"));
    let deco = glaze_core::presets::load_preset("deco_starburst").unwrap();
    assert!(deco.nodes.iter().any(|n| n.node_type == "starburst"));
    assert!(deco.nodes.iter().any(|n| n.node_type == "gradient_mask"));
}

fn gen_nodes() -> Vec<&'static str> {
    vec![
        "tile_generator",
        "scatter_points",
        "scatter_splines",
        "splatter",
        "starburst",
        "pavement",
        "brick_variants",
        "rounded_polygon",
        "arcs",
        "rings",
    ]
}

#[test]
fn new_generators_produce_non_trivial_tiling_outputs() {
    let mut unique: Vec<Image> = Vec::new();
    for id in gen_nodes() {
        let p = project_with(id);
        let spec = glaze_core::nodes::node_spec(id).unwrap();
        for port in spec.outputs {
            let img = eval_output(&p, port.name);
            assert_eq!(img.width, 64);
            let report = tile_check_image(&format!("{id}.{}", port.name), &img);
            assert!(report.seamless, "{id}.{} has a seam: {report:?}", port.name);
            if port.ty == glaze_core::nodes::DataType::Gray {
                let m = mean(&img);
                assert!(
                    m > 0.01 && m < 0.99,
                    "{id}.{} looks empty or saturated (mean {m})",
                    port.name
                );
            }
            if !unique.contains(&img) {
                unique.push(img);
            }
        }
    }
    // Distinct nodes must not all collapse to the same image.
    let total: usize = gen_nodes()
        .iter()
        .map(|id| glaze_core::nodes::node_spec(id).unwrap().outputs.len())
        .sum();
    assert!(
        unique.len() > total / 2,
        "generator outputs look duplicated"
    );
}

#[test]
fn shape_nodes_have_multiple_channels_that_differ() {
    for id in ["rounded_polygon", "arcs", "rings"] {
        let p = project_with(id);
        let spec = glaze_core::nodes::node_spec(id).unwrap();
        assert!(
            spec.outputs.len() >= 2,
            "{id} must expose multiple channels"
        );
        let imgs: Vec<Image> = spec
            .outputs
            .iter()
            .map(|o| eval_output(&p, o.name))
            .collect();
        for img in &imgs {
            assert!(
                img.gray_data().iter().any(|&v| v > 0.05),
                "{id} channel is empty"
            );
        }
        assert_ne!(imgs[0], imgs[1], "{id} channels must differ");
        if spec.outputs.len() == 3 {
            assert_ne!(imgs[1], imgs[2], "{id} even and odd channels must differ");
        }
    }
}

#[test]
fn mask_nodes_respond_to_inputs_and_parameters() {
    // curve_remap maps 0..1 through the curve, and invert flips it.
    let p = project_with("curve_remap");
    let out = eval_output(&p, "out");
    assert!(
        mean(&out) > 0.35 && mean(&out) < 0.65,
        "default S-curve keeps mid-grey mean"
    );
    let mut pinv = p.clone();
    let pinv = set_param(&pinv, "n", "invert", serde_json::json!(true));
    let inv = eval_output(&pinv, "out");
    for (a, b) in out.gray_data().iter().zip(inv.gray_data()) {
        assert!(((*a + *b) - 1.0).abs() < 1e-5);
    }

    // histogram_scan gives an even rank distribution around the scan position.
    let mut ph = project_with("histogram_scan");
    let scan = eval_output(&ph, "out");
    assert!(mean(&scan) > 0.3 && mean(&scan) < 0.7);
    let ph = set_param(&ph, "n", "position", serde_json::json!(0.75));
    let scan_hi = eval_output(&ph, "out");
    assert!(
        mean(&scan_hi) < mean(&scan) - 0.15,
        "higher scan position keeps fewer pixels bright"
    );

    // slope is zero on a flat input and positive on a wave.
    let mut ps = Project::empty("slope");
    ps.resolution = 64;
    ps.add_node(Node::new("flat", "uniform").with_param("value", 0.5));
    ps.add_node(Node::new("n", "slope"));
    ps.connect("flat", "out", "n", "in");
    let flat = eval_output(&ps, "out");
    assert!(
        flat.gray_data().iter().all(|&v| v < 1e-4),
        "flat slope must be zero"
    );
    let mut pw = Project::empty("slope-wave");
    pw.resolution = 64;
    pw.add_node(Node::new("wave", "wave"));
    pw.add_node(Node::new("n", "slope"));
    pw.connect("wave", "out", "n", "in");
    let sloped = eval_output(&pw, "out");
    assert!(mean(&sloped) > 0.1, "wave must have nonzero slope");

    // distance is 1 at the boundary and fades to 0 at the radius, respects mode.
    let mut pd = Project::empty("distance");
    pd.resolution = 64;
    pd.add_node(
        Node::new("shape", "shape")
            .with_param("repeat_x", 2)
            .with_param("repeat_y", 2)
            .with_param("size", 0.7),
    );
    pd.add_node(
        Node::new("n", "distance")
            .with_param("radius", 0.08)
            .with_param("mode", "inside"),
    );
    pd.connect("shape", "out", "n", "in");
    let din = eval_output(&pd, "out");
    assert!(mean(&din) > 0.01 && mean(&din) < 0.6);
    assert!(din.gray_data().iter().all(|&v| (0.0..=1.0).contains(&v)));

    // cavity and curvature are 0.5-ish on flat input.
    for id in ["cavity", "curvature"] {
        let mut pf = Project::empty(id);
        pf.resolution = 64;
        pf.add_node(Node::new("flat", "uniform").with_param("value", 0.5));
        pf.add_node(Node::new("n", id));
        pf.connect("flat", "out", "n", "in");
        let o = eval_output(&pf, "out");
        if id == "cavity" {
            assert!(
                o.gray_data().iter().all(|&v| v < 1e-4),
                "flat cavity must be zero"
            );
        } else {
            assert!(
                o.gray_data().iter().all(|&v| (v - 0.5).abs() < 1e-4),
                "flat curvature must be 0.5"
            );
        }
    }

    // edge_wear finds edges of a height field and is reduced by noise.
    let mut pe = Project::empty("wear");
    pe.resolution = 64;
    pe.add_node(Node::new("shape", "shape").with_param("size", 0.7));
    pe.add_node(Node::new("n", "edge_wear"));
    pe.connect("shape", "out", "n", "in");
    let wear = eval_output(&pe, "out");
    assert!(
        wear.gray_data().iter().any(|&v| v > 0.1),
        "edge wear must react to edges"
    );
    pe.add_node(Node::new("white", "uniform").with_param("value", 1.0));
    pe.connect("white", "out", "n", "noise");
    let pe = set_param(&pe, "n", "noise_amount", serde_json::json!(1.0));
    let worn = eval_output(&pe, "out");
    for (w, n) in wear.gray_data().iter().zip(worn.gray_data()) {
        assert!(*n <= *w + 1e-5, "full noise must not add wear");
    }
    assert!(mean(&worn) < mean(&wear));

    // position and gradient masks stay in 0..1 and invert cleanly.
    for (id, param, value) in [
        ("position_mask", "axis", "radial"),
        ("position_mask", "axis", "angle"),
        ("gradient_mask", "profile", "sine"),
    ] {
        let mut pm = project_with(id);
        let pm = set_param(&pm, "n", param, serde_json::json!(value));
        let a = eval_output(&pm, "out");
        let report = tile_check_image(&format!("{id}.{value}"), &a);
        assert!(report.seamless, "{id} {value} must tile");
        assert!(mean(&a) > 0.1 && mean(&a) < 0.9);
        let pm = set_param(&pm, "n", "invert", serde_json::json!(true));
        let b = eval_output(&pm, "out");
        for (x, y) in a.gray_data().iter().zip(b.gray_data()) {
            assert!(((*x + *y) - 1.0).abs() < 1e-5);
        }
    }
}

#[test]
fn seeded_generators_change_with_seed_but_tile() {
    for id in [
        "tile_generator",
        "scatter_points",
        "scatter_splines",
        "splatter",
        "starburst",
        "pavement",
        "brick_variants",
    ] {
        let p = project_with(id);
        let spec = glaze_core::nodes::node_spec(id).unwrap();
        let first = spec.outputs[0].name;
        let a = eval_output(&p, first);
        let q = set_param(&p, "n", "seed", serde_json::json!(99));
        let b = eval_output(&q, first);
        assert_ne!(a, b, "{id} should change with seed");
        // Seeded generators with a default seed of 1 already vary between seeds.
    }
    for id in [
        "tile_generator",
        "scatter_points",
        "scatter_splines",
        "splatter",
        "starburst",
        "pavement",
    ] {
        let p = project_with(id);
        let spec = glaze_core::nodes::node_spec(id).unwrap();
        for port in spec.outputs {
            let img = eval_output(&p, port.name);
            let report = tile_check_image(&format!("{id}.{}", port.name), &img);
            assert!(report.seamless, "{id}.{} must tile", port.name);
        }
    }
}

#[test]
fn brick_variants_rows_and_colour_channels_work() {
    let p = project_with("brick_variants");
    let h = eval_output(&p, "out");
    let c = eval_output(&p, "color");
    assert_eq!(h.color, false);
    assert_eq!(c.color, true);
    assert!(
        h.gray_data().iter().any(|&v| v < 0.05),
        "mortar should reach near 0"
    );
    assert!(h.gray_data().iter().any(|&v| v > 0.6), "bricks should rise");
    let report = tile_check_image("brick_variants.out", &h);
    assert!(report.seamless);
    let p = set_param(&p, "n", "row_variation", serde_json::json!(0.0));
    let regular = eval_output(&p, "out");
    assert_ne!(h, regular, "row variation must change the layout");
}

#[test]
fn tile_generator_per_tile_rotation_and_scale_change_output() {
    let p = project_with("tile_generator");
    let base = eval_output(&p, "mask");
    let mut q = p.clone();
    let q = set_param(&q, "n", "rotation", serde_json::json!(0.0));
    let q = set_param(&q, "n", "scale_variation", serde_json::json!(0.0));
    let q = set_param(&q, "n", "roundness", serde_json::json!(0.0));
    let flat = eval_output(&q, "mask");
    assert_ne!(base, flat);
    let report = tile_check_image("tile_generator.mask", &base);
    assert!(report.seamless);
}
