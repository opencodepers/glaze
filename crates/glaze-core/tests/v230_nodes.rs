//! v2.3.0 Designer-style filter tests: auto levels, distance angle, flood fill
//! to random grayscale, value processor and circular splatter.

use glaze_core::eval::evaluate;
use glaze_core::graph::{Node, Project};
use glaze_core::image::Image;
use glaze_core::nodes::{node_spec, DataType};

fn base_project() -> Project {
    let mut p = Project::empty("v230");
    p.resolution = 96;
    p.add_node(Node::new("base", "uniform").with_param("value", 0.6));
    p.add_node(Node::new("rough", "uniform").with_param("value", 0.5));
    p.add_node(Node::new("metal", "uniform").with_param("value", 0.0));
    p.add_node(Node::new("ao", "uniform").with_param("value", 1.0));
    p.add_node(Node::new("mat", "material"));
    p.connect("base", "out", "mat", "base_color");
    p.connect("base", "out", "mat", "height");
    p.connect("rough", "out", "mat", "roughness");
    p.connect("metal", "out", "mat", "metallic");
    p.connect("ao", "out", "mat", "ao");
    p
}

fn non_constant(img: &Image) -> bool {
    let first = img.pixel(0, 0);
    (0..img.height).any(|y| {
        (0..img.width).any(|x| {
            let p = img.pixel(x as isize, y as isize);
            (p[0] - first[0]).abs() > 1e-4 || (p[1] - first[1]).abs() > 1e-4
        })
    })
}

fn tiles(name: &str, img: &Image) {
    let seam = img.max_seam_dx().max(img.max_seam_dy());
    let interior = img.max_interior_dx().max(img.max_interior_dy());
    assert!(
        seam <= interior * 1.35 + 0.01,
        "{name} does not tile: seam {seam} > interior {interior}"
    );
}

fn eval_output(node: Node, port: &str, input_port: &str, input: Node) -> Image {
    let mut p = base_project();
    let input_id = format!("{}_src", node.id);
    p.add_node(with_id(input, &input_id));
    p.add_node(node.clone());
    p.connect(&input_id, "out", &node.id, input_port);
    p.connections
        .retain(|c| !(c.to_node == "mat" && (c.to_port == "height" || c.to_port == "base_color")));
    let ty = node_spec(&node.node_type)
        .unwrap()
        .outputs
        .iter()
        .find(|o| o.name == port)
        .map(|o| o.ty)
        .unwrap_or_else(|| panic!("missing port {port} on {}", node.node_type));
    if ty == DataType::Color {
        p.connect(&node.id, port, "mat", "base_color");
        p.connect("base", "out", "mat", "height");
    } else {
        p.connect("base", "out", "mat", "base_color");
        p.connect(&node.id, port, "mat", "height");
    }
    let ev = evaluate(&p, Some(96)).expect("evaluation");
    ev.outputs
        .get(&(node.id.clone(), port.to_string()))
        .cloned()
        .expect("node output")
}

fn with_id(mut node: Node, id: &str) -> Node {
    node.id = id.to_string();
    node
}

#[test]
fn registry_has_v230_nodes_and_distance_angle_output() {
    for id in [
        "auto_levels",
        "histogram_scan",
        "distance",
        "flood_fill",
        "flood_fill_random_grayscale",
        "warp",
        "value_processor",
        "splatter_circular",
    ] {
        let spec = node_spec(id).unwrap_or_else(|| panic!("missing node {id}"));
        assert!(spec.doc.len() > 30, "{id} doc");
    }
    let dist = node_spec("distance").unwrap();
    let names: Vec<&str> = dist.outputs.iter().map(|o| o.name).collect();
    assert_eq!(names, vec!["out", "angle"]);
    let circ = node_spec("splatter_circular").unwrap();
    assert_eq!(circ.outputs.len(), 2);
}

#[test]
fn auto_levels_stretches_histogram_and_is_deterministic() {
    let mut p = base_project();
    p.add_node(Node::new("noise", "value_noise").with_param("scale", 4));
    p.add_node(Node::new("al", "auto_levels"));
    p.connect("noise", "out", "al", "in");
    p.connections
        .retain(|c| !(c.to_node == "mat" && c.to_port == "height"));
    p.connect("al", "out", "mat", "height");
    let a = evaluate(&p, Some(96)).unwrap().outputs[&("al".to_string(), "out".to_string())].clone();
    let b = evaluate(&p, Some(96)).unwrap().outputs[&("al".to_string(), "out".to_string())].clone();
    assert_eq!(a, b, "auto_levels deterministic");
    let data = a.gray_data();
    let min = data.iter().cloned().fold(f32::INFINITY, f32::min);
    let max = data.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
    assert!(
        max - min > 0.6,
        "auto levels should stretch the range: {min}..{max}"
    );
    assert!(
        min < 0.15 && max > 0.85,
        "percentiles should reach near 0 and 1: {min}..{max}"
    );
    tiles("auto_levels", &a);

    // Strength 0 leaves the input unchanged.
    let mut off = p.clone();
    off.nodes
        .iter_mut()
        .find(|n| n.id == "al")
        .unwrap()
        .params
        .insert("strength".to_string(), serde_json::json!(0.0));
    let off_ev = evaluate(&off, Some(96)).unwrap();
    let off_img = &off_ev.outputs[&("al".to_string(), "out".to_string())];
    let src_img = &off_ev.outputs[&("noise".to_string(), "out".to_string())];
    for (x, y) in off_img.gray_data().iter().zip(src_img.gray_data().iter()) {
        assert!((x - y).abs() < 1e-5);
    }
}

#[test]
fn distance_outputs_distance_and_consistent_angle() {
    let node = Node::new("dist", "distance")
        .with_param("threshold", 0.5)
        .with_param("radius", 0.2)
        .with_param("mode", "both");
    let src = Node::new("shape_src", "shape")
        .with_param("shape", "circle")
        .with_param("repeat_x", 1)
        .with_param("repeat_y", 1)
        .with_param("size", 0.5);
    let out = eval_output(node.clone(), "out", "in", src.clone());
    let angle = eval_output(node, "angle", "in", src);
    assert!(non_constant(&out), "distance falloff varies");
    assert!(non_constant(&angle), "angle varies");
    assert!(angle.gray_data().iter().all(|v| (0.0..=1.0).contains(v)));
    // Across the circle edge the angle points to nearest boundary in different
    // directions on the left and right of the shape.
    let n = 96usize;
    let left = (n / 2) * n + (n / 2 - 12);
    let right = (n / 2) * n + (n / 2 + 12);
    assert!((angle.gray_data()[left] - angle.gray_data()[right]).abs() > 0.2);
    tiles("distance_out", &out);
}

#[test]
fn flood_fill_random_grayscale_assigns_one_value_per_region() {
    let node = Node::new("ff", "flood_fill_random_grayscale")
        .with_param("threshold", 0.5)
        .with_param("min", 0.2)
        .with_param("max", 1.0)
        .with_param("seed", 3);
    let src = Node::new("shapes", "shape")
        .with_param("shape", "square")
        .with_param("repeat_x", 2)
        .with_param("repeat_y", 2)
        .with_param("size", 0.5)
        .with_param("softness", 0.0);
    let img = eval_output(node.clone(), "out", "in", src.clone());
    assert!(non_constant(&img));
    let mut unique: Vec<i32> = img
        .gray_data()
        .iter()
        .map(|v| (*v * 1000.0).round() as i32)
        .collect();
    unique.sort_unstable();
    unique.dedup();
    assert!(
        unique.len() >= 3,
        "multiple regions should get distinct values: {unique:?}"
    );
    assert!(
        unique.contains(&0),
        "background below threshold stays black"
    );
    assert!(img.gray_data().iter().all(|v| (0.0..=1.0).contains(v)));
    let again = eval_output(node, "out", "in", src);
    assert_eq!(img, again, "flood fill deterministic");
    tiles("flood_fill_random_grayscale", &img);
}

#[test]
fn value_processor_maps_each_channel_through_its_curve() {
    let node = Node::new("vp", "value_processor")
        .with_param("curve_r", "0,1;1,0")
        .with_param("curve_g", "0,0;1,1")
        .with_param("curve_b", "0,0;1,0.5")
        .with_param("curve_a", "0,1;1,1");
    let src = Node::new("color_src", "gradient");
    let out = eval_output(node.clone(), "out", "in", src);
    assert!(non_constant(&out));
    for px in out.rgba_data() {
        // Red is inverted relative to the source, green is identity, blue slopes to 0.5.
        assert!(
            (px[0] - (1.0 - px[1])).abs() < 0.02,
            "red curve inverse: {px:?}"
        );
        assert!(
            (px[2] - (px[1] * 0.5)).abs() < 0.08,
            "blue curve half: {px:?}"
        );
        assert!((px[3] - 1.0).abs() < 1e-4);
    }
    let again = eval_output(node, "out", "in", Node::new("color_src", "gradient"));
    assert_eq!(out, again, "value processor deterministic");
}

#[test]
fn splatter_circular_draws_shapes_in_rings_and_tiles() {
    let node = Node::new("sc", "splatter_circular")
        .with_param("count", 30)
        .with_param("rings", 3)
        .with_param("shape", "star")
        .with_param("size", 0.05)
        .with_param("jitter", 0.4)
        .with_param("seed", 7);
    let eval_both = |node: Node| {
        let mut p = base_project();
        p.add_node(node);
        p.connections
            .retain(|c| !(c.to_node == "mat" && c.to_port == "base_color"));
        p.connect("sc", "color", "mat", "base_color");
        let ev = evaluate(&p, Some(96)).unwrap();
        (
            ev.outputs[&("sc".to_string(), "mask".to_string())].clone(),
            ev.outputs[&("sc".to_string(), "color".to_string())].clone(),
        )
    };
    let (mask, color) = eval_both(with_id(node.clone(), "sc"));
    assert!(non_constant(&mask));
    assert!(mask.gray_data().iter().filter(|v| **v > 0.5).count() > 20);
    assert!(mask.gray_data().iter().any(|v| *v < 0.1));
    assert!(non_constant(&color));
    tiles("splatter_circular_mask", &mask);
    tiles("splatter_circular_color", &color);
    let (again, _) = eval_both(with_id(node, "sc"));
    assert_eq!(mask, again, "splatter_circular deterministic");
}

#[test]
fn mesh_ao_node_bakes_imported_obj_and_height_field_fast_mode() {
    use glaze_core::eval::evaluate;
    use glaze_core::graph::Node;
    let mesh_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/meshes/v230_notched_block.obj");
    let mut p = base_project();
    p.add_node(
        Node::new("mesh_bake", "mesh_ao")
            .with_param("mode", "mesh")
            .with_param("mesh_path", mesh_path.to_string_lossy().to_string())
            .with_param("samples", 24)
            .with_param("distance", 0.4)
            .with_param("bias", 0.002),
    );
    let ev = evaluate(&p, Some(64)).expect("mesh mode evaluates");
    let img = ev
        .outputs
        .get(&("mesh_bake".to_string(), "out".to_string()))
        .expect("ao output");
    assert_eq!((img.width, img.height), (64, 64));
    assert!(
        img.gray_data().iter().any(|v| *v < 0.95),
        "cavity should darken AO"
    );
    let mut pf = base_project();
    pf.add_node(Node::new("h", "gradient"));
    pf.add_node(Node::new("fast_bake", "mesh_ao"));
    pf.connect("h", "out", "fast_bake", "height");
    let ev2 = evaluate(&pf, Some(64)).expect("height field mode evaluates");
    let img2 = ev2
        .outputs
        .get(&("fast_bake".to_string(), "out".to_string()))
        .expect("ao output");
    assert_eq!((img2.width, img2.height), (64, 64));
}
