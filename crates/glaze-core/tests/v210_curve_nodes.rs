//! v2.1.0 curve and path node gap closure: bezier_curve, curve_spline,
//! path_gradient and path_scatter.

use glaze_core::eval::evaluate;
use glaze_core::graph::{Node, Project};
use glaze_core::image::Image;
use glaze_core::nodes::{node_count, node_spec};

fn base_project() -> Project {
    let mut p = Project::empty("curve-gaps");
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
        seam <= interior + 1e-3,
        "{name} does not tile: seam {seam} > interior {interior}"
    );
}

fn eval_output(node: Node, port: &str) -> Image {
    let mut p = base_project();
    p.add_node(node.clone());
    p.connections
        .retain(|c| !(c.to_node == "mat" && c.to_port == "height"));
    p.connect(&node.id, port, "mat", "height");
    let ev = evaluate(&p, Some(96)).expect("evaluation");
    ev.outputs
        .get(&(node.id.clone(), port.to_string()))
        .cloned()
        .expect("node output")
}

fn solid_name(name: &str, img: &Image) {
    assert!(non_constant(img), "{name} should not be constant");
    assert!(
        img.gray_data().iter().any(|v| *v > 0.85),
        "{name} should have bright pixels"
    );
    assert!(
        img.gray_data().iter().any(|v| *v < 0.15),
        "{name} should have dark pixels"
    );
}

#[test]
fn curve_gap_nodes_are_registered_with_docs() {
    assert_eq!(node_count(), 122);
    for id in [
        "bezier_curve",
        "curve_spline",
        "path_gradient",
        "path_scatter",
    ] {
        let spec = node_spec(id).unwrap_or_else(|| panic!("missing node {id}"));
        assert!(spec.doc.len() > 20);
        assert_eq!(spec.outputs[0].ty, glaze_core::nodes::DataType::Gray);
    }
    // The four new nodes sit in the generator tab in the documented order.
    let generators: Vec<&str> = glaze_core::nodes::node_specs()
        .iter()
        .filter(|s| s.category == glaze_core::nodes::NodeCategory::Generator)
        .map(|s| s.id)
        .collect();
    let pos = |id: &str| generators.iter().position(|g| *g == id).unwrap();
    assert!(pos("shape_path") < pos("bezier_curve"));
    assert!(pos("bezier_curve") < pos("curve_spline"));
    assert!(pos("curve_spline") < pos("path_gradient"));
    assert!(pos("path_gradient") < pos("path_scatter"));
}

#[test]
fn bezier_curve_draws_tiling_stroke_and_is_deterministic() {
    let node = Node::new("bz", "bezier_curve")
        .with_param("p0", "0.10,0.50")
        .with_param("p1", "0.30,0.10")
        .with_param("p2", "0.70,0.90")
        .with_param("p3", "0.90,0.50")
        .with_param("thickness", 0.05)
        .with_param("softness", 0.03)
        .with_param("samples", 64);
    let img = eval_output(node.clone(), "out");
    solid_name("bezier_curve", &img);
    tiles("bezier_curve", &img);
    let again = eval_output(node, "out");
    assert_eq!(img, again, "bezier_curve must be deterministic");
}

#[test]
fn curve_spline_accepts_two_to_eight_points_and_rejects_bad_input() {
    let img = eval_output(
        Node::new("cs", "curve_spline")
            .with_param("points", "0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42")
            .with_param("thickness", 0.05)
            .with_param("softness", 0.03),
        "out",
    );
    solid_name("curve_spline", &img);
    tiles("curve_spline", &img);

    // More than eight points is rejected with a clear reason.
    let mut p = base_project();
    let many = (0..9)
        .map(|i| format!("{:.2},{:.2}", 0.1 + i as f32 * 0.05, 0.5))
        .collect::<Vec<_>>()
        .join(";");
    p.add_node(Node::new("cs", "curve_spline").with_param("points", many));
    p.connections
        .retain(|c| !(c.to_node == "mat" && c.to_port == "height"));
    p.connect("cs", "out", "mat", "height");
    let err = evaluate(&p, Some(64)).unwrap_err();
    assert!(err.to_string().contains("eight control points"), "{err}");

    // A malformed handle is rejected for the Bezier node with the shared curve wording.
    let mut p = base_project();
    p.add_node(Node::new("bz", "bezier_curve").with_param("p1", "bad"));
    p.connections
        .retain(|c| !(c.to_node == "mat" && c.to_port == "height"));
    p.connect("bz", "out", "mat", "height");
    let err = evaluate(&p, Some(64)).unwrap_err();
    assert!(
        err.to_string().contains("parameter 'p1'") && err.to_string().contains("expected x,y"),
        "{err}"
    );
}

#[test]
fn path_gradient_tiles_in_every_mode() {
    for mode in ["along", "distance", "x", "y"] {
        let img = eval_output(
            Node::new("pg", "path_gradient")
                .with_param("mode", mode)
                .with_param("phase", 0.25)
                .with_param("repeat", 2),
            "out",
        );
        solid_name(&format!("path_gradient/{mode}"), &img);
        tiles(&format!("path_gradient/{mode}"), &img);
    }
}

#[test]
fn path_scatter_draws_tiling_shapes_and_respects_seed() {
    let image = |seed: i64, shape: &str| {
        eval_output(
            Node::new("ps", "path_scatter")
                .with_param("shape", shape)
                .with_param("count", 10)
                .with_param("size", 0.07)
                .with_param("jitter", 0.4)
                .with_param("seed", seed),
            "out",
        )
    };
    let a = image(3, "circle");
    solid_name("path_scatter", &a);
    tiles("path_scatter", &a);
    assert_eq!(a, image(3, "circle"), "same seed must be deterministic");
    assert_ne!(a, image(4, "circle"), "a new seed must move shapes");
    let star = image(3, "star");
    solid_name("path_scatter star", &star);
    assert_ne!(a, star, "shape mode must change the mask");
}
