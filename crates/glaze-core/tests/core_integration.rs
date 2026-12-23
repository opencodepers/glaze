#![allow(clippy::if_same_then_else)]
//! Integration tests for the engine: determinism golden hash, every node type,
//! preset materials, seamless wrapping and PNG export layout.

use glaze_core::eval::evaluate;
use glaze_core::export::{export_map_set, material_fingerprint, NormalConvention};
use glaze_core::graph::{Node, Project};
use glaze_core::nodes::{node_specs, DataType};
use glaze_core::presets::{load_preset, PRESETS};
use glaze_core::tile::{all_seamless, tile_check_image};

fn png_header(bytes: &[u8]) -> (u8, u8) {
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "not a PNG");
    // IHDR chunk: length(4) type(4) width(4) height(4) bit depth(1) colour type(1)
    (bytes[24], bytes[25])
}

fn golden_project() -> Project {
    let mut p = Project::empty("golden");
    p.seed = 42;
    p.resolution = 128;
    p.add_node(
        Node::new("bricks", "bricks")
            .with_param("rows", 6)
            .with_param("cols", 3),
    );
    p.add_node(Node::new("noise", "fbm").with_param("scale", 12));
    p.add_node(Node::new("warp", "warp").with_param("amount", 0.02));
    p.add_node(
        Node::new("height", "blend_gray")
            .with_param("mode", "overlay")
            .with_param("opacity", 0.6),
    );
    p.add_node(
        Node::new("base", "color_ramp")
            .with_param("mode", "smooth")
            .with_param("stops", "0:#2a160e;0.5:#b5653c;1:#e8d2b4"),
    );
    p.add_node(
        Node::new("dirt", "turbulence")
            .with_param("scale", 8)
            .with_param("seed", 3),
    );
    p.add_node(
        Node::new("color", "blend")
            .with_param("mode", "soft_light")
            .with_param("opacity", 0.4),
    );
    p.add_node(Node::new("metal", "uniform").with_param("value", 0.0));
    p.add_node(
        Node::new("ao", "ambient_occlusion")
            .with_param("radius", 5)
            .with_param("intensity", 2.5),
    );
    p.add_node(Node::new("material", "material").with_param("normal_strength", 5.0));
    p.connect("bricks", "out", "warp", "image");
    p.connect("noise", "out", "warp", "warp_x");
    p.connect("warp", "out", "height", "a");
    p.connect("noise", "out", "height", "b");
    p.connect("warp", "out", "height", "mask");
    p.connect("bricks", "out", "base", "in");
    p.connect("base", "out", "color", "a");
    p.connect("dirt", "out", "color", "b");
    p.connect("dirt", "out", "color", "mask");
    p.connect("color", "out", "material", "base_color");
    p.connect("height", "out", "material", "height");
    p.connect("dirt", "out", "material", "roughness");
    p.connect("metal", "out", "material", "metallic");
    p.connect("height", "out", "ao", "height");
    p.connect("ao", "out", "material", "ao");
    p
}

#[test]
fn golden_fingerprint_is_deterministic() {
    let project = golden_project();
    project.validate_strict().expect("golden graph is valid");
    let a = evaluate(&project, Some(128)).expect("evaluate a");
    let b = evaluate(&project, Some(128)).expect("evaluate b");
    let fa = material_fingerprint(&a.material);
    let fb = material_fingerprint(&b.material);
    assert_eq!(
        fa, fb,
        "two evaluations of the same graph must be bit-identical"
    );
    // Stored golden value for the 128x128 graph above. If node math changes on purpose,
    // bump the project format / changelog and update this constant deliberately.
    assert_eq!(
        fa, 0xdf8d1a0d845ce2a6,
        "golden material fingerprint changed"
    );
}

#[test]
fn evaluation_does_not_depend_on_node_insertion_order() {
    let project = golden_project();
    let a = evaluate(&project, Some(96)).expect("evaluate a");
    let mut reversed = project.clone();
    reversed.nodes.reverse();
    reversed.connections.reverse();
    let b = evaluate(&reversed, Some(96)).expect("evaluate b");
    assert_eq!(
        material_fingerprint(&a.material),
        material_fingerprint(&b.material)
    );
}

#[test]
fn every_node_type_evaluates_and_tiles() {
    let specs = node_specs();
    assert_eq!(specs.len(), 122, "documented node count");
    let mut project = Project::empty("all-nodes");
    project.resolution = 128;
    project.add_node(Node::new("src_gray", "wave"));
    project.add_node(
        Node::new("src_color", "color_ramp").with_param("stops", "0:#102040;0.5:#c08040;1:#f0e0c0"),
    );
    project.connect("src_gray", "out", "src_color", "in");
    project.add_node(Node::new("base", "uniform").with_param("value", 0.5));
    project.add_node(Node::new("metal", "uniform").with_param("value", 0.2));
    project.add_node(Node::new("material", "material"));
    project.connect("src_color", "out", "material", "base_color");
    project.connect("src_gray", "out", "material", "height");
    project.connect("src_gray", "out", "material", "roughness");
    project.connect("metal", "out", "material", "metallic");
    project.connect("base", "out", "material", "ao");

    for spec in &specs {
        // Material-type nodes (material, baked_material) cannot share a graph; the
        // synthetic graph already has one material node.
        if glaze_core::nodes::is_material_node_type(spec.id) {
            continue;
        }
        let id = format!("t_{}", spec.id);
        project.add_node(Node::new(&id, spec.id));
        for port in spec.inputs {
            if port.optional {
                continue;
            }
            let src = match port.ty {
                DataType::Color => "src_color",
                DataType::Gray => "src_gray",
            };
            project.connect(src, "out", &id, port.name);
        }
    }
    project
        .validate_strict()
        .expect("synthetic all-node graph validates");
    let ev = evaluate(&project, Some(128)).expect("all node types evaluate");
    assert_eq!(
        ev.outputs.len(),
        project
            .nodes
            .iter()
            .map(|n| {
                let spec = glaze_core::nodes::node_spec(&n.node_type).unwrap();
                spec.outputs.len()
            })
            .sum::<usize>()
    );

    let mut failures = Vec::new();
    for spec in &specs {
        // Material-type nodes (material, baked_material) cannot share a graph; the
        // synthetic graph already has one material node.
        if glaze_core::nodes::is_material_node_type(spec.id) {
            continue;
        }
        let id = format!("t_{}", spec.id);
        for port in spec.outputs {
            let img = ev
                .outputs
                .get(&(id.clone(), port.name.to_string()))
                .expect("output exists");
            let report = tile_check_image(&format!("{}.{}", spec.id, port.name), img);
            if !report.seamless {
                failures.push(format!(
                    "{}.{} seam_x {:.3}",
                    spec.id, port.name, report.seam_x
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "non-seamless node outputs: {failures:?}"
    );

    // Every material map from the all-node graph must be seamless too.
    let reports = glaze_core::tile::tile_check_maps(&ev.material);
    assert!(
        all_seamless(&reports),
        "material maps must tile: {reports:?}"
    );
}

#[test]
fn presets_all_validate_evaluate_and_tile() {
    assert!(PRESETS.len() >= 12, "at least twelve presets");
    let mut fingerprints = std::collections::BTreeSet::new();
    for p in PRESETS {
        let project = load_preset(p.id).expect("preset loads");
        project
            .validate_strict()
            .unwrap_or_else(|e| panic!("preset {} invalid: {e}", p.id));
        let ev =
            evaluate(&project, Some(160)).unwrap_or_else(|e| panic!("preset {} failed: {e}", p.id));
        let reports = glaze_core::tile::tile_check_maps(&ev.material);
        assert!(
            all_seamless(&reports),
            "preset {} has seams: {:?}",
            p.id,
            reports.iter().filter(|r| !r.seamless).collect::<Vec<_>>()
        );
        let fp = material_fingerprint(&ev.material);
        assert!(
            fingerprints.insert(fp),
            "preset {} output duplicates another preset",
            p.id
        );
        assert!(ev.material.height.width == 160 && ev.material.height.height == 160);
    }
}

#[test]
fn png_exports_have_declared_depths_and_conventions() {
    let project = load_preset("brick_wall").expect("preset");
    let ev = evaluate(&project, Some(64)).expect("evaluate");
    let dir = std::env::temp_dir().join(format!("glaze-core-export-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    let manifest = export_map_set(
        &ev.material,
        "brick_wall",
        project.seed,
        &dir,
        16,
        NormalConvention::DirectX,
    )
    .expect("export 16-bit directx");
    assert_eq!(manifest.files.len(), 7);
    assert_eq!(manifest.data_bit_depth, 16);
    assert_eq!(manifest.normal_convention, NormalConvention::DirectX);
    // 16-bit export is not byte-identical to OpenGL, and DirectX flips the green channel.
    let dx = std::fs::read(dir.join("normal.png")).unwrap();
    export_map_set(
        &ev.material,
        "brick_wall",
        project.seed,
        &dir,
        16,
        NormalConvention::OpenGl,
    )
    .unwrap();
    let gl = std::fs::read(dir.join("normal.png")).unwrap();
    assert_ne!(dx, gl, "DirectX and OpenGL normal maps must differ");
    // Re-export DirectX for header assertions.
    export_map_set(
        &ev.material,
        "brick_wall",
        project.seed,
        &dir,
        16,
        NormalConvention::DirectX,
    )
    .unwrap();

    assert_eq!(
        png_header(&std::fs::read(dir.join("basecolor.png")).unwrap()),
        (8, 2),
        "base colour is 8-bit RGB"
    );
    assert_eq!(
        png_header(&std::fs::read(dir.join("height.png")).unwrap()),
        (16, 0),
        "height is 16-bit grayscale"
    );
    assert_eq!(
        png_header(&std::fs::read(dir.join("roughness.png")).unwrap()),
        (16, 0)
    );
    assert_eq!(
        png_header(&std::fs::read(dir.join("metallic.png")).unwrap()),
        (16, 0)
    );
    assert_eq!(
        png_header(&std::fs::read(dir.join("ao.png")).unwrap()),
        (16, 0)
    );
    assert_eq!(
        png_header(&std::fs::read(dir.join("normal.png")).unwrap()),
        (16, 2),
        "normal is 16-bit RGB"
    );
    assert_eq!(
        png_header(&std::fs::read(dir.join("orm.png")).unwrap()),
        (16, 2),
        "orm is 16-bit RGB"
    );
    assert_eq!(
        png_header(&std::fs::read(dir.join("preview_tiled.png")).unwrap()),
        (8, 2)
    );
    assert!(dir.join("manifest.json").exists());
    let text = std::fs::read_to_string(dir.join("manifest.json")).unwrap();
    assert!(text.contains("\"format\": \"glaze-maps\""));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn changing_seed_changes_material() {
    let p = golden_project();
    let a = evaluate(&p, Some(96)).unwrap();
    let mut q = p.clone();
    q.seed = 43;
    let b = evaluate(&q, Some(96)).unwrap();
    assert_ne!(
        material_fingerprint(&a.material),
        material_fingerprint(&b.material)
    );
}
