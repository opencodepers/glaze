//! v1.7.0 Substance Designer parity nodes: spline, polygon, fx_map,
//! normal_to_height, thickness and bent_normals.

use glaze_core::eval::evaluate;
use glaze_core::graph::{Node, Project};
use glaze_core::image::Image;
use glaze_core::nodes::{node_count, node_spec};

fn base_project() -> Project {
    let mut p = Project::empty("parity");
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

fn eval_output(node: Node, port: &str, input_port: Option<(&str, &str)>) -> Image {
    let mut p = base_project();
    let gray =
        node_spec(&node.node_type).unwrap().outputs[0].ty == glaze_core::nodes::DataType::Gray;
    if let Some((from, fp)) = input_port {
        p.add_node(node.clone());
        p.connect(from, fp, &node.id, "in");
    } else {
        p.add_node(node.clone());
    }
    if gray {
        // Replace the material height connection with the node output.
        p.connections
            .retain(|c| !(c.to_node == "mat" && c.to_port == "height"));
        p.connect(&node.id, port, "mat", "height");
    } else {
        p.connections
            .retain(|c| !(c.to_node == "mat" && c.to_port == "base_color"));
        p.connect(&node.id, port, "mat", "base_color");
    }
    let ev = evaluate(&p, Some(96)).expect("evaluation");
    ev.outputs
        .get(&(node.id.clone(), port.to_string()))
        .cloned()
        .expect("node output")
}

#[test]
fn new_nodes_are_registered_and_documented() {
    assert_eq!(node_count(), 116);
    for id in [
        "spline",
        "polygon",
        "fx_map",
        "normal_to_height",
        "thickness",
        "bent_normals",
    ] {
        let spec = node_spec(id).unwrap_or_else(|| panic!("missing node {id}"));
        assert!(spec.doc.len() > 20);
    }
}

#[test]
fn spline_draws_tiling_stroke_and_rejects_bad_points() {
    let img = eval_output(
        Node::new("sp", "spline")
            .with_param("points", "0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42")
            .with_param("width", 0.05)
            .with_param("softness", 0.03),
        "out",
        None,
    );
    assert!(non_constant(&img));
    assert!(img.gray_data().iter().any(|v| *v > 0.95));
    assert!(img.gray_data().iter().any(|v| *v < 0.05));
    tiles("spline", &img);

    let mut p = base_project();
    p.add_node(Node::new("sp", "spline").with_param("points", "0.1,0.2"));
    p.connect("sp", "out", "mat", "height");
    p.connections
        .retain(|c| !(c.to_node == "mat" && c.to_port == "height" && c.from_node == "base"));
    let err = evaluate(&p, Some(64)).unwrap_err();
    assert!(err.to_string().contains("spline"), "{err}");
}

#[test]
fn polygon_tiles_and_varies_per_cell() {
    let img = eval_output(
        Node::new("poly", "polygon")
            .with_param("cols", 4)
            .with_param("rows", 4)
            .with_param("sides", 6)
            .with_param("variation", 0.25)
            .with_param("seed", 7),
        "out",
        None,
    );
    assert!(non_constant(&img));
    assert!(img.gray_data().iter().any(|v| *v > 0.9));
    assert!(img.gray_data().iter().any(|v| *v < 0.1));
    tiles("polygon", &img);
}

#[test]
fn fx_map_is_tiling_and_outputs_coverage_mask() {
    let mut p = base_project();
    p.add_node(
        Node::new("noise", "fbm")
            .with_param("scale", 3)
            .with_param("seed", 5),
    );
    p.add_node(
        Node::new("fx", "fx_map")
            .with_param("iterations", 4)
            .with_param("scale", 0.7)
            .with_param("rotation", 40)
            .with_param("offset_x", 0.09)
            .with_param("offset_y", 0.04)
            .with_param("mode", "average"),
    );
    p.add_node(Node::new("ramp", "color_ramp"));
    p.connect("noise", "out", "fx", "in");
    p.connect("fx", "out", "mat", "base_color");
    p.connections
        .retain(|c| !(c.to_node == "mat" && c.to_port == "base_color" && c.from_node == "base"));
    p.connect("fx", "mask", "ramp", "in");
    let ev = evaluate(&p, Some(96)).unwrap();
    let color = ev
        .outputs
        .get(&("fx".to_string(), "out".to_string()))
        .unwrap();
    let mask = ev
        .outputs
        .get(&("fx".to_string(), "mask".to_string()))
        .unwrap();
    assert!(non_constant(color));
    assert!(non_constant(mask));
    let min = mask.gray_data().iter().cloned().fold(f32::MAX, f32::min);
    let max = mask.gray_data().iter().cloned().fold(f32::MIN, f32::max);
    assert!(min >= 0.2 && max <= 1.0 && max > min);
    tiles("fx_map", color);
    tiles("fx_map mask", mask);
}

#[test]
fn normal_to_height_reconstructs_relief_and_tiles() {
    let mut p = base_project();
    p.add_node(
        Node::new("noise", "fbm")
            .with_param("scale", 3)
            .with_param("seed", 11),
    );
    p.add_node(Node::new("n", "normal_from_height").with_param("strength", 4));
    p.add_node(
        Node::new("h", "normal_to_height")
            .with_param("strength", 1.0)
            .with_param("iterations", 80),
    );
    p.connect("noise", "out", "n", "height");
    p.connect("n", "normal", "h", "normal");
    p.connect("h", "out", "mat", "height");
    p.connections
        .retain(|c| !(c.to_node == "mat" && c.to_port == "height" && c.from_node == "base"));
    let ev = evaluate(&p, Some(96)).unwrap();
    let h = ev
        .outputs
        .get(&("h".to_string(), "out".to_string()))
        .unwrap();
    let orig = ev
        .outputs
        .get(&("noise".to_string(), "out".to_string()))
        .unwrap();
    assert!(non_constant(h));
    tiles("normal_to_height", h);
    // Reconstructed relief correlates with the source height.
    let mut dot = 0.0f32;
    let mut na = 0.0f32;
    let mut nb = 0.0f32;
    let ma = orig.gray_data().iter().sum::<f32>() / orig.gray_data().len() as f32;
    let mb = h.gray_data().iter().sum::<f32>() / h.gray_data().len() as f32;
    for (a, b) in orig.gray_data().iter().zip(h.gray_data()) {
        dot += (a - ma) * (b - mb);
        na += (a - ma) * (a - ma);
        nb += (b - mb) * (b - mb);
    }
    let corr = dot / (na.sqrt() * nb.sqrt()).max(1e-6);
    assert!(corr > 0.5, "reconstruction correlation too low: {corr}");
    assert!(h.gray_data().iter().any(|v| *v > 0.9));
    assert!(h.gray_data().iter().any(|v| *v < 0.1));
}

#[test]
fn thickness_and_bent_normals_respond_to_height() {
    let mut p = base_project();
    p.add_node(
        Node::new("noise", "fbm")
            .with_param("scale", 3)
            .with_param("seed", 3),
    );
    p.add_node(
        Node::new("t", "thickness")
            .with_param("radius", 12)
            .with_param("depth", 1.0),
    );
    p.add_node(
        Node::new("b", "bent_normals")
            .with_param("strength", 4)
            .with_param("blur", 6),
    );
    p.connect("noise", "out", "t", "height");
    p.connect("noise", "out", "b", "height");
    p.connect("t", "out", "mat", "height");
    p.connect("b", "out", "mat", "base_color");
    p.connections
        .retain(|c| !(c.to_node == "mat" && c.to_port == "height" && c.from_node == "base"));
    p.connections
        .retain(|c| !(c.to_node == "mat" && c.to_port == "base_color" && c.from_node == "base"));
    let ev = evaluate(&p, Some(96)).unwrap();
    let t = ev
        .outputs
        .get(&("t".to_string(), "out".to_string()))
        .unwrap();
    let b = ev
        .outputs
        .get(&("b".to_string(), "out".to_string()))
        .unwrap();
    assert!(non_constant(t));
    assert!(non_constant(b));
    tiles("thickness", t);
    tiles("bent_normals", b);
    // Bent normals are unit-ish encoded normals with blue dominant on average.
    let mean_b = b.rgba_data().iter().map(|c| c[2]).sum::<f32>() / b.rgba_data().len() as f32;
    assert!(mean_b > 0.55, "bent normals blue mean {mean_b}");
}
