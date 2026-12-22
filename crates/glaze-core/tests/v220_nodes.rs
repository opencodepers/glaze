//! v2.2.0 node library tests: iteration, scatter over shape, shape library,
//! mesh AO, pixel scripting and 3D/volumetric generators.

use glaze_core::eval::evaluate;
use glaze_core::graph::{Node, Project};
use glaze_core::image::Image;
use glaze_core::nodes::{node_count, node_spec, NodeCategory};

fn base_project() -> Project {
    let mut p = Project::empty("v220");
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

fn eval_output(node: Node, port: &str) -> Image {
    let mut p = base_project();
    p.add_node(node.clone());
    p.connections
        .retain(|c| !(c.to_node == "mat" && (c.to_port == "height" || c.to_port == "base_color")));
    let ty = node_spec(&node.node_type)
        .unwrap()
        .outputs
        .iter()
        .find(|o| o.name == port)
        .map(|o| o.ty)
        .unwrap_or_else(|| panic!("missing port {port} on {}", node.node_type));
    if ty == glaze_core::nodes::DataType::Color {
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

fn solid_name(name: &str, img: &Image) {
    assert!(non_constant(img), "{name} should not be constant");
    assert!(
        img.gray_data().iter().any(|v| *v > 0.8),
        "{name} should have bright pixels"
    );
    assert!(
        img.gray_data().iter().any(|v| *v < 0.2),
        "{name} should have dark pixels"
    );
}

#[test]
fn registry_lists_v220_nodes_and_closes_parity_rows() {
    assert_eq!(node_count(), 116);
    let shape_ids = [
        "shape_ellipse",
        "shape_rectangle",
        "shape_triangle",
        "shape_trapezoid",
        "shape_parallelogram",
        "shape_rhombus",
        "shape_star",
        "shape_pie",
        "shape_teardrop",
        "shape_cross",
        "shape_petal",
        "shape_heart",
    ];
    let generators: Vec<&str> = glaze_core::nodes::node_specs()
        .iter()
        .filter(|s| s.category == NodeCategory::Generator)
        .map(|s| s.id)
        .collect();
    for id in shape_ids.iter().chain(
        [
            "graph_iterate",
            "scatter_shape",
            "volume_noise",
            "volume_sphere",
            "volume_fog",
        ]
        .iter(),
    ) {
        let spec = node_spec(id).unwrap_or_else(|| panic!("missing node {id}"));
        assert_eq!(spec.category, NodeCategory::Generator, "{id} category");
        assert!(generators.contains(id), "{id} in generator tab");
        assert!(spec.doc.len() > 30, "{id} needs a real doc");
    }
    for id in ["pixel_script", "mesh_ao", "graph_input"] {
        assert!(node_spec(id).is_some(), "missing node {id}");
    }
    let md = glaze_core::nodes::node_reference_markdown("2.2.0");
    assert!(md.contains("Closed in v2.2.0"), "parity text");
    assert!(md.contains("shape_heart"), "shape list in parity text");
    assert!(md.contains("Remaining gaps after v2.2.0"));
    assert!(md.contains(".sbs"), ".sbs remains open");
}

#[test]
fn basic_shape_primitives_evaluate_deterministically_and_tile() {
    let ids = [
        "shape_ellipse",
        "shape_rectangle",
        "shape_triangle",
        "shape_trapezoid",
        "shape_parallelogram",
        "shape_rhombus",
        "shape_star",
        "shape_pie",
        "shape_teardrop",
        "shape_cross",
        "shape_petal",
        "shape_heart",
    ];
    for id in ids {
        let node = Node::new("s", id)
            .with_param("repeat_x", 2)
            .with_param("repeat_y", 2);
        let img = eval_output(node.clone(), "out");
        solid_name(id, &img);
        tiles(id, &img);
        let edge = eval_output(node.clone(), "edge");
        assert!(non_constant(&edge), "{id} edge should not be constant");
        let again = eval_output(node, "out");
        assert_eq!(img, again, "{id} must be deterministic");
    }
}

#[test]
fn graph_iterate_feeds_previous_result_into_embedded_subgraph() {
    // Embedded subgraph: graph_input gray -> invert -> color_ramp, plus uniforms
    // for the other material inputs.
    let mut inner = Project::empty("iterate-step");
    inner.resolution = 64;
    inner.add_node(Node::new("input", "graph_input"));
    inner.add_node(Node::new("inv", "invert"));
    inner.add_node(Node::new("ramp", "color_ramp"));
    inner.add_node(Node::new("rough", "uniform").with_param("value", 0.5));
    inner.add_node(Node::new("metal", "uniform").with_param("value", 0.0));
    inner.add_node(Node::new("ao", "uniform").with_param("value", 1.0));
    inner.add_node(Node::new("material", "material"));
    inner.connect("input", "gray", "inv", "in");
    inner.connect("inv", "out", "ramp", "in");
    inner.connect("ramp", "out", "material", "base_color");
    inner.connect("inv", "out", "material", "height");
    inner.connect("rough", "out", "material", "roughness");
    inner.connect("metal", "out", "material", "metallic");
    inner.connect("ao", "out", "material", "ao");
    let graph = serde_json::to_string(&inner).unwrap();
    let output_for = |iterations: i64| {
        let mut p = base_project();
        p.add_node(Node::new("start", "gradient"));
        p.add_node(
            Node::new("iterate", "graph_iterate")
                .with_param("graph", graph.clone())
                .with_param("iterations", iterations),
        );
        p.connect("start", "out", "iterate", "in");
        p.connections
            .retain(|c| !(c.to_node == "mat" && c.to_port == "base_color"));
        p.connect("iterate", "color", "mat", "base_color");
        let ev = evaluate(&p, Some(64)).expect("iterate evaluation");
        ev.outputs
            .get(&("iterate".to_string(), "color".to_string()))
            .cloned()
            .unwrap()
    };
    let one = output_for(1);
    let two = output_for(2);
    assert!(non_constant(&one), "iterate color one pass");
    assert_ne!(
        one.rgba_data(),
        two.rgba_data(),
        "feedback must change pass 2"
    );

    // Malformed embedded graph is refused on validation.
    let mut p = base_project();
    p.add_node(Node::new("iterate", "graph_iterate").with_param("graph", "{not json"));
    let err = evaluate(&p, Some(64)).unwrap_err();
    assert!(
        err.one_line().contains("invalid embedded project"),
        "{}",
        err.one_line()
    );

    // graph_input outside an iteration is neutral mid grey.
    let neutral = eval_output(Node::new("gi", "graph_input"), "gray");
    assert!(neutral.gray_data().iter().all(|v| (*v - 0.5).abs() < 1e-5));
}

#[test]
fn scatter_shape_places_shapes_inside_input_mask() {
    let make = |mask_node: Node| {
        let mut p = base_project();
        p.add_node(mask_node);
        p.add_node(
            Node::new("scatter", "scatter_shape")
                .with_param("count", 28)
                .with_param("shape", "star")
                .with_param("size", 0.06)
                .with_param("jitter", 0.6)
                .with_param("seed", 7),
        );
        p.connect("mask", "out", "scatter", "shape");
        p.connections
            .retain(|c| !(c.to_node == "mat" && c.to_port == "height"));
        p.connect("scatter", "out", "mat", "height");
        evaluate(&p, Some(96)).expect("scatter evaluation")
    };
    let ev = make(
        Node::new("mask", "shape")
            .with_param("repeat_x", 1)
            .with_param("repeat_y", 1),
    );
    let out = ev
        .outputs
        .get(&("scatter".to_string(), "out".to_string()))
        .unwrap()
        .clone();
    let color = ev
        .outputs
        .get(&("scatter".to_string(), "color".to_string()))
        .unwrap()
        .clone();
    solid_name("scatter_shape", &out);
    tiles("scatter_shape", &out);
    assert!(non_constant(&color), "scatter colour image");
    let bright = out.gray_data().iter().filter(|v| **v > 0.5).count();
    assert!(bright > 10, "scatter should draw shapes: {bright}");

    // A fully dark mask accepts no candidates, so the scatter mask stays empty.
    let dark = make(Node::new("mask", "uniform").with_param("value", 0.0));
    let out = dark
        .outputs
        .get(&("scatter".to_string(), "out".to_string()))
        .unwrap();
    assert!(
        out.gray_data().iter().all(|v| *v == 0.0),
        "dark mask must yield empty scatter"
    );
}

#[test]
fn pixel_script_runs_neighbour_sampling_and_reports_errors_on_node() {
    let node = Node::new("script", "pixel_script")
        .with_param("in_a", "unused")
        .with_param(
            "script",
            "let n = sample_a(1, 0); return clamp(in_a * 0.5 + n * 0.5 + 0.1 * sin(u * tau), 0, 1);",
        );
    // `in_a` is a port, not a parameter: node must not take it as a param.
    assert!(evaluate(
        &{
            let mut p = base_project();
            p.add_node(node.clone());
            p
        },
        Some(64)
    )
    .unwrap_err()
    .one_line()
    .contains("unknown parameter"));
    let script_node = Node::new("script", "pixel_script").with_param(
        "script",
        "let n = sample_a(1, 0); return clamp(in_a * 0.5 + n * 0.5 + 0.1 * sin(u * tau), 0, 1);",
    );
    let mut p = base_project();
    p.add_node(Node::new("src", "value_noise").with_param("scale", 4));
    p.add_node(script_node.clone());
    p.connect("src", "out", "script", "in_a");
    p.connections
        .retain(|c| !(c.to_node == "mat" && c.to_port == "height"));
    p.connect("script", "out", "mat", "height");
    let ev = evaluate(&p, Some(64)).expect("script evaluation");
    let img = ev
        .outputs
        .get(&("script".to_string(), "out".to_string()))
        .unwrap()
        .clone();
    solid_name("pixel_script", &img);
    tiles("pixel_script", &img);

    // Syntax error is a validation error attached to the node and parameter.
    let mut p = base_project();
    p.add_node(Node::new("script", "pixel_script").with_param("script", "return (1;"));
    p.connect("base", "out", "script", "in_a");
    p.connections
        .retain(|c| !(c.to_node == "mat" && c.to_port == "height"));
    p.connect("script", "out", "mat", "height");
    let err = evaluate(&p, Some(64)).unwrap_err();
    assert_eq!(err.code(), "E_VALIDATION");
    assert_eq!(err.node.as_deref(), Some("script"), "{err:?}");
    assert_eq!(err.param.as_deref(), Some("script"), "{err:?}");

    // Runtime error is an evaluation error attached to the node and parameter.
    let mut p = base_project();
    p.add_node(Node::new("src", "uniform").with_param("value", 0.5));
    p.add_node(Node::new("script", "pixel_script").with_param("script", "return 1 / 0;"));
    p.connect("src", "out", "script", "in_a");
    p.connections
        .retain(|c| !(c.to_node == "mat" && c.to_port == "height"));
    p.connect("script", "out", "mat", "height");
    let err = evaluate(&p, Some(64)).unwrap_err();
    assert_eq!(err.code(), "E_EVALUATION");
    assert_eq!(err.node.as_deref(), Some("script"));
    assert_eq!(err.param.as_deref(), Some("script"));
    assert!(
        err.one_line().contains("division by zero"),
        "{}",
        err.one_line()
    );
}

#[test]
fn mesh_ao_darkens_crevices_and_leaves_flat_height_open() {
    let mut flat_p = base_project();
    flat_p.add_node(Node::new("flat_h", "uniform").with_param("value", 0.5));
    flat_p.add_node(Node::new("mao_flat", "mesh_ao").with_param("radius", 8.0));
    flat_p.connect("flat_h", "out", "mao_flat", "height");
    let flat_ev = evaluate(&flat_p, Some(96)).expect("flat mesh AO");
    let flat = flat_ev
        .outputs
        .get(&("mao_flat".to_string(), "out".to_string()))
        .unwrap();
    assert!(
        flat.gray_data().iter().all(|v| (*v - 1.0).abs() < 1e-4),
        "flat height mesh must stay fully open"
    );
    let mut p = base_project();
    p.add_node(
        Node::new("h", "bricks")
            .with_param("rows", 3)
            .with_param("cols", 3),
    );
    p.add_node(
        Node::new("mao", "mesh_ao")
            .with_param("radius", 10.0)
            .with_param("samples", 8),
    );
    p.connect("h", "out", "mao", "height");
    p.connections
        .retain(|c| !(c.to_node == "mat" && c.to_port == "ao"));
    p.connect("mao", "out", "mat", "ao");
    let ev = evaluate(&p, Some(96)).expect("mesh AO evaluation");
    let img = ev
        .outputs
        .get(&("mao".to_string(), "out".to_string()))
        .unwrap();
    assert!(non_constant(img), "mesh AO should vary");
    assert!(
        img.gray_data().iter().any(|v| *v < 0.95),
        "mesh AO should darken crevices"
    );
    assert!(img.gray_data().iter().all(|v| (0.0..=1.0).contains(v)));
    tiles("mesh_ao", img);
}

#[test]
fn volumetric_nodes_are_authored_in_graph_and_deterministic() {
    for id in ["volume_noise", "volume_sphere", "volume_fog"] {
        let node = Node::new("v", id);
        let img = eval_output(node.clone(), "out");
        solid_name(id, &img);
        tiles(id, &img);
        let again = eval_output(node, "out");
        assert_eq!(img, again, "{id} must be deterministic");
    }
    for shape in ["sphere", "torus", "cube"] {
        let node = Node::new("v", "volume_sphere").with_param("shape", shape);
        let img = eval_output(node, "out");
        solid_name(&format!("volume_sphere/{shape}"), &img);
    }
    let depth = eval_output(Node::new("v", "volume_sphere"), "depth");
    assert!(non_constant(&depth), "volume depth output should vary");
    let fog = eval_output(Node::new("v", "volume_fog"), "color");
    assert!(non_constant(&fog), "volume fog colour output");
}

#[test]
fn example_v220_materials_validate_and_evaluate() {
    for name in ["v220_scripted_cells", "v220_volumetric"] {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/materials")
            .join(format!("{name}.glaze"));
        let project = glaze_core::graph::load_validated(&path).expect("example validates");
        let ev = evaluate(&project, Some(64)).expect("example evaluates");
        assert!(non_constant(&ev.material.base_color), "{name} base colour");
        assert!(non_constant(&ev.material.height), "{name} height");
    }
}
