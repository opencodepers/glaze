use glaze_core::eval::MaterialMaps;
use glaze_core::export::NormalConvention;
use glaze_core::image::Image;
use glaze_core::mesh_bake::{bake_mesh_ao, load_obj};
use glaze_render::render_imported_mesh_preview;
use std::path::PathBuf;

fn example_obj() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/meshes/v230_notched_block.obj")
}

fn test_maps(ao: Image) -> MaterialMaps {
    let n = ao.width;
    let base = Image::new_rgba(n, n, [0.72, 0.42, 0.2, 1.0]);
    let height = Image::new_gray(n, n, 0.5);
    let normal = Image::new_rgba(n, n, [0.5, 0.5, 1.0, 1.0]);
    let roughness = Image::new_gray(n, n, 0.42);
    let metallic = Image::new_gray(n, n, 0.1);
    let orm = Image::new_rgba(n, n, [0.8, 0.42, 0.1, 1.0]);
    MaterialMaps {
        base_color: base,
        height,
        normal,
        roughness,
        metallic,
        ao,
        orm,
        packed: None,
    }
}

#[test]
fn imported_mesh_preview_renders_baked_ao_on_the_notched_block() {
    let mesh = load_obj(&example_obj()).unwrap();
    let ao = bake_mesh_ao(&mesh, 32, 0.45, 0.003, 96).unwrap();
    let maps = test_maps(ao);
    let out = match render_imported_mesh_preview(&maps, &mesh, NormalConvention::OpenGl, 128, 128) {
        Ok(out) => out,
        Err(err) if err.to_string().contains("no wgpu adapter") => {
            // Headless test hosts without Vulkan/Metal/DX12 cannot run wgpu.
            return;
        }
        Err(err) => panic!("imported mesh preview failed: {err}"),
    };
    assert_eq!(out.image.width, 128);
    assert_eq!(out.image.height, 128);
    assert!(!out.info.adapter.is_empty());
    // The mesh fills the frame: the centre pixel differs from the dark background corner.
    let center = out.image.rgba_data()[64 * 128 + 64];
    let corner = out.image.rgba_data()[0];
    let diff = (center[0] - corner[0]).abs()
        + (center[1] - corner[1]).abs()
        + (center[2] - corner[2]).abs();
    assert!(diff > 0.04, "imported mesh preview rendered an empty frame");
    // The image is not a flat fill.
    let varied = out
        .image
        .rgba_data()
        .iter()
        .any(|p| (p[0] - center[0]).abs() > 0.08);
    assert!(varied, "imported mesh preview has no shading variation");
}

#[test]
fn imported_mesh_preview_rejects_empty_mesh() {
    let ao = Image::new_gray(8, 8, 1.0);
    let maps = test_maps(ao);
    let empty = glaze_core::mesh_bake::ImportedMesh {
        positions: Vec::new(),
        normals: Vec::new(),
        uvs: Vec::new(),
        indices: Vec::new(),
    };
    let err =
        render_imported_mesh_preview(&maps, &empty, NormalConvention::OpenGl, 64, 64).unwrap_err();
    assert!(err.message.contains("no triangles"), "{}", err.message);
}
