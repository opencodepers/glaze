use glaze_core::mesh_bake::{
    bake_mesh_ao, bake_mesh_ao_with_stats, compute_vertex_ao, load_obj, parse_obj,
    validate_ao_params,
};
use std::path::PathBuf;

fn example_obj() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/meshes/v230_notched_block.obj")
}

/// Two perpendicular quads forming a floor and a back wall that meet along z=0, y=0.
const CORNER_OBJ: &str = r#"
o corner
# floor at y=0, x 0..2, z 0..2, normal +Y, with a vertex close to the wall at (1,0,0.2)
v 0 0 0
v 2 0 0
v 2 0 2
v 0 0 2
v 1 0 0.2
vn 0 1 0
# wall at z=0, x 0..2, y 0..2, normal +Z
v 0 0 0
v 2 0 0
v 2 2 0
v 0 2 0
vn 0 0 1
vt 0 0
vt 1 0
vt 1 1
vt 0 1
f 1/1/1 5/2/1 2/3/1
f 2/3/1 5/2/1 3/4/1
f 3/4/1 5/2/1 4/1/1
f 4/1/1 5/2/1 1/3/1
f 6/1/2 7/2/2 8/3/2 9/4/2
"#;

#[test]
fn parses_example_obj_with_uvs_and_normals() {
    let mesh = load_obj(&example_obj()).unwrap();
    assert!(mesh.positions.len() >= 24);
    assert_eq!(mesh.positions.len(), mesh.normals.len());
    assert_eq!(mesh.positions.len(), mesh.uvs.len());
    assert_eq!(mesh.indices.len() % 3, 0);
    assert!(mesh.indices.len() >= 30);
    for n in &mesh.normals {
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        assert!((len - 1.0).abs() < 1e-3, "normal not unit: {len}");
    }
    for uv in &mesh.uvs {
        assert!(uv[0].is_finite() && uv[1].is_finite());
        assert!(uv[0] >= -1.0 && uv[0] <= 2.0 && uv[1] >= -1.0 && uv[1] <= 2.0);
    }
}

#[test]
fn supports_negative_indices_and_polygon_faces_and_falls_back_uvs_normals() {
    let obj = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf -4 -3 -2 -1\n";
    let mesh = parse_obj(obj).unwrap();
    assert_eq!(
        mesh.indices.len(),
        6,
        "quad should triangulate to two triangles"
    );
    assert_eq!(mesh.uvs.len(), mesh.positions.len());
    // Planar fallback UVs span the bounding box.
    let (mut minx, mut maxx) = (f32::INFINITY, f32::NEG_INFINITY);
    for uv in &mesh.uvs {
        minx = minx.min(uv[0]);
        maxx = maxx.max(uv[0]);
    }
    assert!(minx.abs() < 1e-5 && (maxx - 1.0).abs() < 1e-5);
    for n in &mesh.normals {
        assert!(
            (n[2].abs() - 1.0).abs() < 1e-5,
            "planar normal should be +/-Z: {n:?}"
        );
    }
}

#[test]
fn rejects_bad_obj_input_with_clear_errors() {
    assert!(parse_obj("").is_err());
    assert!(
        parse_obj("v 0 0 0\nv 1 0 0\nv 1 1 0\n").is_err()
            && parse_obj("v 0 0 0\nv 1 0 0\nv 1 1 0\n")
                .unwrap_err()
                .message
                .contains("no faces")
    );
    let out_of_range = parse_obj("v 0 0 0\nv 1 0 0\nv 1 1 0\nf 1 2 9\n").unwrap_err();
    assert!(
        out_of_range.message.contains("out of range"),
        "{}",
        out_of_range.message
    );
    let nan = parse_obj("v 0 0 0\nv NaN 0 0\nv 1 1 0\nf 1 2 3\n").unwrap_err();
    assert!(nan.message.contains("finite"), "{}", nan.message);
    let zero = parse_obj("v 0 0 0\nv 1 0 0\nv 1 1 0\nf 1 2 0\n").unwrap_err();
    assert!(zero.message.contains("1-based"), "{}", zero.message);
}

#[test]
fn bvh_ao_darkens_inside_corner_and_leaves_open_side_bright() {
    let mesh = parse_obj(CORNER_OBJ).unwrap();
    let ao = compute_vertex_ao(&mesh, 64, 2.0, 0.002).unwrap();
    // Find the floor vertex at the shared corner (0,0,0) and the far floor vertex (0,0,2)
    // plus the open point on the floor near z=2.
    let near_corner = mesh
        .positions
        .iter()
        .position(|p| p[1].abs() < 1e-6 && (p[0] - 1.0).abs() < 1e-6 && (p[2] - 0.2).abs() < 1e-6)
        .expect("near floor wall vertex");
    let open = mesh
        .positions
        .iter()
        .position(|p| p[1].abs() < 1e-6 && (p[0] - 2.0).abs() < 1e-6 && (p[2] - 2.0).abs() < 1e-6)
        .expect("open floor vertex");
    assert!(
        ao[near_corner] < ao[open] - 0.05,
        "corner AO {} should be darker than open AO {}",
        ao[near_corner],
        ao[open]
    );
    assert!(
        ao[open] > 0.85,
        "open floor vertex should be mostly unoccluded: {}",
        ao[open]
    );
    assert!(ao.iter().all(|v| (0.0..=1.0).contains(v)));
    // Deterministic: the same bake produces identical per-vertex values.
    let again = compute_vertex_ao(&mesh, 64, 2.0, 0.002).unwrap();
    assert_eq!(ao, again);
}

#[test]
fn bakes_the_notched_block_into_a_uv_map_with_deterministic_stats() {
    let mesh = load_obj(&example_obj()).unwrap();
    let (image, stats) = bake_mesh_ao_with_stats(&mesh, 32, 0.45, 0.003, 64).unwrap();
    assert_eq!(image.width, 64);
    assert_eq!(image.height, 64);
    assert!(!image.color);
    assert_eq!(stats.vertices, mesh.positions.len());
    assert_eq!(stats.triangles, mesh.indices.len() / 3);
    assert_eq!(stats.samples, 32);
    assert!(stats.min_vertex_ao < stats.max_vertex_ao);
    assert!(
        stats.occluded_vertices > 0,
        "notch should occlude some vertices"
    );
    let data = image.gray_data();
    assert!(data.iter().all(|v| (0.0..=1.0).contains(v)));
    assert!(
        data.iter().any(|&v| v < 0.98),
        "bake should darken covered cavity texels"
    );
    assert!(
        data.iter().any(|&v| v > 0.5),
        "open faces should stay bright"
    );
    let again = bake_mesh_ao(&mesh, 32, 0.45, 0.003, 64).unwrap();
    assert_eq!(image, again);
}

#[test]
fn ao_parameter_validation_rejects_out_of_range_values() {
    assert!(validate_ao_params(32, 0.5, 0.01, 128).is_ok());
    assert!(validate_ao_params(1, 0.5, 0.01, 128).is_err());
    assert!(validate_ao_params(500, 0.5, 0.01, 128).is_err());
    assert!(validate_ao_params(32, 0.0, 0.01, 128).is_err());
    assert!(validate_ao_params(32, 0.5, -0.1, 128).is_err());
    assert!(validate_ao_params(32, 0.5, 0.01, 8).is_err());
    let mesh = parse_obj(CORNER_OBJ).unwrap();
    assert!(bake_mesh_ao(&mesh, 32, 0.5, 0.01, 16).is_err());
}
