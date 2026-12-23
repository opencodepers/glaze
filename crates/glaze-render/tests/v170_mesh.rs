use glaze_core::eval::MaterialMaps;
use glaze_core::export::NormalConvention;
use glaze_core::image::Image;
use glaze_render::{
    build_displaced_mesh, export_mesh_gltf, export_mesh_obj, Preview3dSettings, PreviewEnvironment,
    PreviewMesh,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "glaze-v170-mesh-{}-{}-{tag}",
        std::process::id(),
        n
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn test_maps() -> MaterialMaps {
    let n = 48usize;
    let mut base = Image::new_rgba(n, n, [0.7, 0.3, 0.14, 1.0]);
    for (i, px) in base.rgba_data_mut().iter_mut().enumerate() {
        px[0] = 0.35 + 0.5 * (i % n) as f32 / n as f32;
        px[1] = 0.2 + 0.4 * (i / n) as f32 / n as f32;
    }
    let height = Image::from_fn_gray(n, n, |u, v| {
        0.5 + 0.3 * (std::f32::consts::TAU * u).sin() * (std::f32::consts::TAU * v).cos()
    });
    let mut normal = Image::new_rgba(n, n, [0.5, 0.5, 1.0, 1.0]);
    for px in normal.rgba_data_mut() {
        px[0] = 0.58;
        px[1] = 0.46;
    }
    MaterialMaps {
        base_color: base,
        height,
        normal,
        roughness: Image::new_gray(n, n, 0.35),
        metallic: Image::new_gray(n, n, 0.6),
        ao: Image::new_gray(n, n, 0.9),
        orm: Image::new_rgba(n, n, [0.9, 0.35, 0.6, 1.0]),
        packed: None,
    }
}

fn settings(mesh: PreviewMesh, density: u32, strength: f32) -> Preview3dSettings {
    Preview3dSettings {
        mesh,
        environment: PreviewEnvironment::Studio,
        displacement_strength: strength,
        displacement_midlevel: 0.5,
        mesh_density: density,
        ..Default::default()
    }
}

#[test]
fn density_and_displacement_change_the_mesh() {
    let maps = test_maps();
    let low = build_displaced_mesh(&maps, settings(PreviewMesh::Plane, 8, 0.0)).unwrap();
    let high = build_displaced_mesh(&maps, settings(PreviewMesh::Plane, 24, 0.0)).unwrap();
    assert!(high.positions.len() > low.positions.len());
    assert!(high.indices.len() > low.indices.len());
    let flat = build_displaced_mesh(&maps, settings(PreviewMesh::Plane, 24, 0.0)).unwrap();
    let bump = build_displaced_mesh(&maps, settings(PreviewMesh::Plane, 24, 0.15)).unwrap();
    assert_eq!(flat.positions.len(), bump.positions.len());
    let changed = flat
        .positions
        .iter()
        .zip(bump.positions.iter())
        .any(|(a, b)| (a[2] - b[2]).abs() > 0.01);
    assert!(changed, "height displacement did not move any vertex");
    // Every mesh builds with displacement and has sensible normals.
    for mesh in [PreviewMesh::Sphere, PreviewMesh::Plane, PreviewMesh::Cube] {
        let data = build_displaced_mesh(&maps, settings(mesh, 16, 0.1)).unwrap();
        assert!(!data.positions.is_empty());
        assert_eq!(data.positions.len(), data.normals.len());
        assert_eq!(data.positions.len(), data.uvs.len());
        assert_eq!(data.indices.len() % 3, 0);
        for n in &data.normals {
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            assert!((len - 1.0).abs() < 0.01, "normal is not unit length: {len}");
        }
    }
}

#[test]
fn obj_export_writes_mesh_mtl_and_maps() {
    let maps = test_maps();
    let dir = temp_dir("obj");
    let report = export_mesh_obj(
        &maps,
        NormalConvention::OpenGl,
        settings(PreviewMesh::Plane, 12, 0.12),
        &dir,
        "Hero Rock!",
    )
    .unwrap();
    assert_eq!(report.format, "obj");
    assert_eq!(report.mesh, "Hero_Rock");
    assert!(report.displaced);
    assert_eq!(report.triangles * 3, 12 * 12 * 6);
    assert!(report.files.contains(&"Hero_Rock.obj".to_string()));
    assert!(report.files.contains(&"Hero_Rock.mtl".to_string()));
    let obj = std::fs::read_to_string(dir.join("Hero_Rock.obj")).unwrap();
    assert!(obj.contains("mtllib Hero_Rock.mtl"));
    assert!(obj.contains("usemtl glaze_material"));
    let v_count = obj.lines().filter(|l| l.starts_with("v ")).count();
    let f_count = obj.lines().filter(|l| l.starts_with("f ")).count();
    assert_eq!(v_count, report.vertices);
    assert_eq!(f_count, report.triangles);
    let mtl = std::fs::read_to_string(dir.join("Hero_Rock.mtl")).unwrap();
    assert!(mtl.contains("map_Kd basecolor.png"));
    assert!(mtl.contains("norm normal.png"));
    for file in ["basecolor.png", "normal.png", "orm.png"] {
        let bytes = std::fs::read(dir.join(file)).unwrap();
        assert!(bytes.len() > 32, "{file} is empty");
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn gltf_export_is_valid_json_with_material_and_buffers() {
    let maps = test_maps();
    let dir = temp_dir("gltf");
    let report = export_mesh_gltf(
        &maps,
        NormalConvention::DirectX,
        settings(PreviewMesh::Sphere, 14, 0.1),
        &dir,
        "Hero Rock",
    )
    .unwrap();
    assert_eq!(report.format, "gltf");
    assert!(report
        .notes
        .contains("DirectX normals were converted to OpenGL"));
    let text = std::fs::read_to_string(dir.join("Hero_Rock.gltf")).unwrap();
    let gltf: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(gltf["asset"]["version"], "2.0");
    let primitive = &gltf["meshes"][0]["primitives"][0];
    assert_eq!(primitive["attributes"]["POSITION"], 1);
    assert_eq!(primitive["attributes"]["NORMAL"], 2);
    assert_eq!(primitive["attributes"]["TEXCOORD_0"], 3);
    assert_eq!(primitive["indices"], 0);
    let material = &gltf["materials"][0];
    assert_eq!(
        material["pbrMetallicRoughness"]["baseColorTexture"]["index"],
        0
    );
    assert_eq!(
        material["pbrMetallicRoughness"]["metallicRoughnessTexture"]["index"],
        2
    );
    assert_eq!(material["normalTexture"]["index"], 1);
    assert_eq!(material["occlusionTexture"]["index"], 2);
    let positions = &gltf["accessors"][1];
    assert_eq!(positions["count"], report.vertices as u64);
    let min = &positions["min"];
    let span = (0..3)
        .map(|i| positions["max"][i].as_f64().unwrap() - min[i].as_f64().unwrap())
        .fold(0.0f64, f64::max);
    // Displaced sphere has radius about 0.78 plus displacement up to about 0.16.
    assert!(
        span > 1.4 && span < 2.0,
        "unexpected sphere bounds span {span}"
    );
    let bin = std::fs::read(dir.join("Hero_Rock.bin")).unwrap();
    assert_eq!(gltf["buffers"][0]["byteLength"], bin.len() as u64);
    for view in gltf["bufferViews"].as_array().unwrap() {
        let off = view["byteOffset"].as_u64().unwrap() as usize;
        let len = view["byteLength"].as_u64().unwrap() as usize;
        assert_eq!(off % 4, 0, "bufferView is not 4-byte aligned");
        assert!(off + len <= bin.len());
    }
    for img in gltf["images"].as_array().unwrap() {
        let uri = img["uri"].as_str().unwrap();
        assert!(dir.join(uri).exists(), "missing image {uri}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
