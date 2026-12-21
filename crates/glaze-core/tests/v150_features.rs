//! v1.5.0 acceptance tests: Curve shape node, Flood Fill, Flood Fill Random,
//! Tile Generator per-tile offset, golden images and incremental evaluation.

use glaze_core::eval::{evaluate, IncrementalEvaluator};
use glaze_core::export::encode_png;
use glaze_core::graph::{Node, Project};
use glaze_core::image::Image;
use glaze_core::nodes::node_spec;

fn finish(mut p: Project, resolution: usize) -> Project {
    p.resolution = resolution as u32;
    p.add_node(Node::new("fill", "uniform").with_param("value", 0.5));
    p.add_node(Node::new("mat", "material"));
    p.connect("fill", "out", "mat", "base_color");
    p.connect("fill", "out", "mat", "height");
    p.connect("fill", "out", "mat", "roughness");
    p.connect("fill", "out", "mat", "metallic");
    p.connect("fill", "out", "mat", "ao");
    p
}

fn color_source(p: &mut Project) {
    p.add_node(Node::new("wave", "wave"));
    p.add_node(
        Node::new("ramp", "color_ramp")
            .with_param("stops", "0:#1a2a3a;0.35:#d9a15b;0.7:#3c7a89;1:#e8d9c0"),
    );
    p.connect("wave", "out", "ramp", "in");
}

fn image_for_eval(p: &Project, node: &str, port: &str) -> Image {
    let ev = evaluate(p, Some(p.resolution as usize)).expect("evaluation");
    ev.outputs
        .get(&(node.to_string(), port.to_string()))
        .expect("output port")
        .clone()
}

fn golden(name: &str, image: &Image) {
    let png = encode_png(image, 8, false).expect("encode png");
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join("v150");
    let path = dir.join(name);
    if std::env::var("UPDATE_GOLDEN").is_ok() {
        std::fs::create_dir_all(&dir).expect("create golden folder");
        std::fs::write(&path, &png).expect("write golden");
        return;
    }
    let expected = std::fs::read(&path).unwrap_or_else(|e| {
        panic!(
            "missing golden image {}: {e}. Run with UPDATE_GOLDEN=1 to create it.",
            path.display()
        )
    });
    assert_eq!(
        png,
        expected,
        "golden image mismatch for {name}; rendered {} bytes, golden {} bytes",
        png.len(),
        expected.len()
    );
}

#[test]
fn new_shape_nodes_are_in_the_library_with_full_parameters() {
    for id in [
        "shape_curve",
        "flood_fill",
        "flood_fill_random",
        "tile_generator",
    ] {
        let spec = node_spec(id).unwrap_or_else(|| panic!("missing node {id}"));
        assert!(!spec.params.is_empty(), "{id} must have parameters");
        assert!(
            !spec.inputs.is_empty() || !spec.outputs.is_empty(),
            "{id} needs ports"
        );
    }
    let curve = node_spec("shape_curve").unwrap();
    for name in ["shapes", "threshold", "softness"] {
        assert!(
            curve.param(name).is_some(),
            "shape_curve missing param {name}"
        );
    }
    let fill = node_spec("flood_fill").unwrap();
    for name in ["seeds", "tolerance", "color", "opacity"] {
        assert!(
            fill.param(name).is_some(),
            "flood_fill missing param {name}"
        );
    }
    let random = node_spec("flood_fill_random").unwrap();
    for name in [
        "count",
        "jitter",
        "tolerance",
        "color_a",
        "color_b",
        "variation",
        "opacity",
        "seed",
    ] {
        assert!(
            random.param(name).is_some(),
            "flood_fill_random missing param {name}"
        );
    }
    let tile = node_spec("tile_generator").unwrap();
    for name in ["rotation", "scale_variation", "offset_variation"] {
        assert!(
            tile.param(name).is_some(),
            "tile_generator missing param {name}"
        );
    }
}

#[test]
fn curve_shape_sums_shapes_and_thresholds() {
    let mut p = finish(Project::empty("curve"), 64);
    p.add_node(Node::new("n", "shape_curve"));
    let mask = image_for_eval(&p, "n", "out");
    assert!(
        mask.gray_data().iter().any(|&v| v > 0.9),
        "shape interior must be full"
    );
    assert!(
        mask.gray_data().iter().any(|&v| v < 0.1),
        "shape exterior must be empty"
    );

    // With threshold 1.5, only the overlap of the two shapes stays on.
    let mut q = p.clone();
    q.nodes
        .iter_mut()
        .find(|n| n.id == "n")
        .unwrap()
        .params
        .insert("threshold".to_string(), serde_json::json!(1.5));
    let overlap = image_for_eval(&q, "n", "out");
    let on_a = mask.gray_data().iter().filter(|&&v| v > 0.9).count();
    let on_b = overlap.gray_data().iter().filter(|&&v| v > 0.9).count();
    assert!(on_b > 0, "overlap must exist");
    assert!(on_b < on_a, "higher threshold must keep only the overlap");

    // Edit an anchor point: the rendered shape changes.
    let mut r = p.clone();
    let shapes = "0.2,0.5;0.2,0.2;0.5,0.2;0.5,0.5;0.5,0.8;0.2,0.8";
    r.nodes
        .iter_mut()
        .find(|n| n.id == "n")
        .unwrap()
        .params
        .insert("shapes".to_string(), serde_json::json!(shapes));
    let edited = image_for_eval(&r, "n", "out");
    assert_ne!(
        mask, edited,
        "editing control points must change the output"
    );
}

#[test]
fn flood_fill_and_random_fill_regions() {
    let mut p = Project::empty("flood");
    color_source(&mut p);
    p.add_node(Node::new("filln", "flood_fill"));
    p.connect("ramp", "out", "filln", "in");
    let p = finish(p, 64);
    let color = image_for_eval(&p, "filln", "color");
    let mask = image_for_eval(&p, "filln", "mask");
    assert!(mask.gray_data().iter().all(|&v| v == 0.0 || v == 1.0));
    assert!(
        mask.gray_data().iter().any(|&v| v > 0.5),
        "seeds must fill pixels"
    );
    assert!(
        mask.gray_data().iter().any(|&v| v < 0.5),
        "some pixels stay unfilled"
    );
    assert!(
        color.rgba_data().iter().any(|p| p[0] > p[2] + 0.1),
        "fill colour must show"
    );

    let mut q = Project::empty("flood_random");
    color_source(&mut q);
    q.add_node(Node::new("fillr", "flood_fill_random"));
    q.connect("ramp", "out", "fillr", "in");
    let q = finish(q, 64);
    let rc = image_for_eval(&q, "fillr", "color");
    let rm = image_for_eval(&q, "fillr", "mask");
    assert!(rm.gray_data().iter().any(|&v| v > 0.5));
    assert_ne!(color, rc, "random fill must differ from fixed fill");

    // Seed changes position and colour variation; count changes coverage.
    let mut s = q.clone();
    s.nodes
        .iter_mut()
        .find(|n| n.id == "fillr")
        .unwrap()
        .params
        .insert("seed".to_string(), serde_json::json!(99));
    let other = image_for_eval(&s, "fillr", "color");
    assert_ne!(rc, other, "seed must change random fill");
}

#[test]
fn tile_generator_offset_rotation_and_scale_all_change_output() {
    let mut p = finish(Project::empty("tiles"), 64);
    p.add_node(Node::new("tiles", "tile_generator"));
    let base = image_for_eval(&p, "tiles", "mask");
    for (param, value) in [
        ("offset_variation", serde_json::json!(0.25)),
        ("rotation", serde_json::json!(60.0)),
        ("scale_variation", serde_json::json!(0.5)),
    ] {
        let mut q = p.clone();
        q.nodes
            .iter_mut()
            .find(|n| n.id == "tiles")
            .unwrap()
            .params
            .insert(param.to_string(), value);
        let img = image_for_eval(&q, "tiles", "mask");
        assert_ne!(base, img, "tile_generator {param} must change the mask");
    }
    assert!(base.gray_data().iter().any(|&v| v > 0.9));
    assert!(base.gray_data().iter().any(|&v| v < 0.1));
}

#[test]
fn golden_images_for_v150_shape_nodes() {
    let mut curve = finish(Project::empty("golden_curve"), 64);
    curve.add_node(Node::new("n", "shape_curve"));
    golden("shape_curve.png", &image_for_eval(&curve, "n", "out"));

    let mut fill = Project::empty("golden_fill");
    color_source(&mut fill);
    fill.add_node(Node::new("n", "flood_fill"));
    fill.connect("ramp", "out", "n", "in");
    let fill = finish(fill, 64);
    golden("flood_fill.png", &image_for_eval(&fill, "n", "color"));

    let mut random = Project::empty("golden_random");
    color_source(&mut random);
    random.add_node(Node::new("n", "flood_fill_random"));
    random.connect("ramp", "out", "n", "in");
    let random = finish(random, 64);
    golden(
        "flood_fill_random.png",
        &image_for_eval(&random, "n", "color"),
    );

    let mut tile = finish(Project::empty("golden_tile"), 64);
    tile.add_node(
        Node::new("n", "tile_generator")
            .with_param("rotation", 35.0)
            .with_param("scale_variation", 0.3)
            .with_param("offset_variation", 0.2),
    );
    golden("tile_generator.png", &image_for_eval(&tile, "n", "color"));
}

#[test]
fn incremental_evaluation_reuses_unrelated_nodes_and_matches_full_eval() {
    let mut p = Project::empty("incremental");
    p.resolution = 96;
    // Two independent branches feed the material: branch A is cheap, branch B is heavy.
    p.add_node(Node::new("a_noise", "perlin").with_param("scale", 4));
    p.add_node(Node::new("a_finish", "levels"));
    p.connect("a_noise", "out", "a_finish", "in");
    p.add_node(Node::new("b_noise", "voronoi").with_param("scale", 12));
    p.add_node(Node::new("b_finish", "levels"));
    p.connect("b_noise", "out", "b_finish", "in");
    p.add_node(Node::new("mat", "material"));
    p.add_node(Node::new("tint", "uniform").with_param("value", 0.5));
    p.connect("a_finish", "out", "mat", "height");
    p.connect("b_finish", "out", "mat", "roughness");
    p.connect("a_finish", "out", "mat", "base_color");
    p.connect("tint", "out", "mat", "metallic");
    p.connect("tint", "out", "mat", "ao");
    p.validate_strict().unwrap();

    let mut inc = IncrementalEvaluator::new();
    let first = inc.evaluate(&p, None).unwrap();
    let s1 = inc.stats();
    assert_eq!(s1.cached, 0, "cold cache must evaluate every node");
    assert_eq!(s1.evaluated, s1.total);

    // Same graph again: every node is a cache hit.
    let second = inc.evaluate(&p, None).unwrap();
    assert_eq!(inc.stats().cached, inc.stats().total);
    assert_eq!(inc.stats().evaluated, 0);
    assert_eq!(first.material.height, second.material.height);
    assert_eq!(first.material.roughness, second.material.roughness);

    // Change the cheap branch A. Only a_noise, a_finish and mat rerun; branch B is cached.
    let mut q = p.clone();
    q.nodes
        .iter_mut()
        .find(|n| n.id == "a_noise")
        .unwrap()
        .params
        .insert("scale".to_string(), serde_json::json!(6));
    let third = inc.evaluate(&q, None).unwrap();
    let s3 = inc.stats();
    assert_eq!(s3.total, 6);
    assert_eq!(
        s3.cached, 3,
        "b_noise, b_finish and tint must reuse cached outputs"
    );
    assert_eq!(s3.evaluated, 3);
    let full = evaluate(&q, None).unwrap();
    assert_eq!(third.material.height, full.material.height);
    assert_eq!(third.material.roughness, full.material.roughness);
    assert_eq!(third.material.base_color, full.material.base_color);

    // Resolution is part of the key: a new size must recompute.
    let resized = inc.evaluate(&q, Some(64)).unwrap();
    assert_eq!(inc.stats().cached, 0);
    assert_eq!(resized.material.height.width, 64);

    // Small cache capacity stays bounded.
    let mut small = IncrementalEvaluator::with_capacity(2);
    small.evaluate(&p, None).unwrap();
    assert!(small.cached_entries() <= 2);
}
