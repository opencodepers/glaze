//! v2.3.0 export preset tests: Unreal packed ORM, Unity URP/HDRP
//! metallic-smoothness packing, glTF metallic-roughness packing and manifests.

use glaze_core::eval::MaterialMaps;
use glaze_core::export::{
    attach_preset_mesh, export_preset, preset_file_names, ExportPreset, NormalConvention,
    PresetMeshInfo,
};
use glaze_core::image::Image;
use std::io::Cursor;
use std::path::{Path, PathBuf};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glaze-v230-export-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn maps() -> MaterialMaps {
    let base = Image::new_rgba(2, 2, [0.7, 0.3, 0.15, 1.0]);
    let height = Image::new_gray(2, 2, 0.4);
    let normal = Image::new_rgba(2, 2, [0.25, 0.75, 0.9, 1.0]);
    let roughness = Image::new_gray(2, 2, 0.35);
    let metallic = Image::new_gray(2, 2, 0.2);
    let ao = Image::new_gray(2, 2, 0.85);
    let orm = Image::new_rgba(2, 2, [0.85, 0.35, 0.2, 1.0]);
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

fn decode_png(path: &Path) -> (u32, u32, Vec<u8>) {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let decoder = png::Decoder::new(Cursor::new(bytes));
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    (info.width, info.height, buf)
}

fn close(a: u8, expected: f32) -> bool {
    let expected_u8 = (expected.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as i32;
    (a as i32 - expected_u8).abs() <= 1
}

#[test]
fn unreal_preset_writes_directx_normal_and_packed_orm() {
    let dir = temp_dir("unreal");
    let report = export_preset(&maps(), "Hero Rock", ExportPreset::Unreal, &dir).unwrap();
    assert_eq!(report.preset, "unreal");
    assert_eq!(report.engine, "unreal");
    assert_eq!(report.normal_convention, NormalConvention::DirectX);
    assert!(report.normal_flips_green);
    assert!(report.packing.contains("R=AO,G=roughness,B=metallic"));
    let expected = preset_file_names("Hero Rock", ExportPreset::Unreal);
    assert_eq!(
        expected,
        vec![
            "T_Hero_Rock_BC.png",
            "T_Hero_Rock_N.png",
            "T_Hero_Rock_ORM.png",
            "preset.json"
        ]
    );
    for name in &expected {
        assert!(dir.join(name).is_file(), "missing {name}");
    }
    assert_eq!(report.files.len(), 3);
    assert_eq!(report.files[0].role, "basecolor");
    assert_eq!(report.files[1].role, "normal");
    assert_eq!(report.files[2].role, "orm");

    // Base colour is 8-bit sRGB RGB.
    let (w, h, base) = decode_png(&dir.join("T_Hero_Rock_BC.png"));
    assert_eq!((w, h), (2, 2));
    assert_eq!(base.len(), 2 * 2 * 3);
    assert!(close(base[0], 0.7) && close(base[1], 0.3) && close(base[2], 0.15));

    // DirectX normal: green is inverted compared with the internal OpenGL map.
    let (_, _, n) = decode_png(&dir.join("T_Hero_Rock_N.png"));
    assert_eq!(n.len(), 2 * 2 * 3);
    assert!(close(n[0], 0.25));
    assert!(close(n[1], 0.25), "DirectX green must be 1 - 0.75");
    assert!(close(n[2], 0.9));

    // Packed ORM: R=AO, G=roughness, B=metallic.
    let (_, _, orm) = decode_png(&dir.join("T_Hero_Rock_ORM.png"));
    assert_eq!(orm.len(), 2 * 2 * 3);
    assert!(close(orm[0], 0.85), "ORM R is AO");
    assert!(close(orm[1], 0.35), "ORM G is roughness");
    assert!(close(orm[2], 0.2), "ORM B is metallic");

    // Manifest records roles, conventions and packing.
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("preset.json")).unwrap()).unwrap();
    assert_eq!(manifest["preset"], "unreal");
    assert_eq!(manifest["engine"], "unreal");
    assert_eq!(manifest["normal_convention"], "directx");
    assert_eq!(manifest["normal_flips_green"], true);
    assert_eq!(manifest["manifest"], "preset.json");
    assert_eq!(manifest["files"][2]["role"], "orm");
    assert_eq!(
        manifest["files"][2]["channels"],
        "R=AO,G=roughness,B=metallic"
    );
    assert!(report.notes.contains("Unreal"));
    assert!(!report.notes.to_ascii_lowercase().contains("by hand"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unity_preset_writes_metallic_smoothness_and_opengl_normal() {
    let dir = temp_dir("unity");
    let report = export_preset(&maps(), "Hero Rock", ExportPreset::Unity, &dir).unwrap();
    assert_eq!(report.preset, "unity");
    assert_eq!(report.engine, "unity");
    assert_eq!(report.normal_convention, NormalConvention::OpenGl);
    assert!(!report.normal_flips_green);
    let expected = preset_file_names("Hero Rock", ExportPreset::Unity);
    assert_eq!(
        expected,
        vec![
            "T_Hero_Rock_BaseColor.png",
            "T_Hero_Rock_Normal.png",
            "T_Hero_Rock_MetallicSmoothness.png",
            "T_Hero_Rock_AO.png",
            "preset.json"
        ]
    );
    for name in &expected {
        assert!(dir.join(name).is_file(), "missing {name}");
    }
    assert_eq!(report.files.len(), 4);
    assert_eq!(report.files[2].role, "metallic_smoothness");
    assert_eq!(report.files[3].role, "ao");

    // OpenGL normal: green is not flipped.
    let (_, _, n) = decode_png(&dir.join("T_Hero_Rock_Normal.png"));
    assert_eq!(n.len(), 2 * 2 * 3);
    assert!(close(n[0], 0.25));
    assert!(close(n[1], 0.75), "Unity normal is OpenGL green up");
    assert!(close(n[2], 0.9));

    // Real RGBA metallic-smoothness packing for URP (R/A) and HDRP MaskMap (R/G/B/A).
    let (w, h, ms) = decode_png(&dir.join("T_Hero_Rock_MetallicSmoothness.png"));
    assert_eq!((w, h), (2, 2));
    assert_eq!(ms.len(), 2 * 2 * 4, "metallic-smoothness must keep alpha");
    assert!(close(ms[0], 0.2), "R is metallic");
    assert!(close(ms[1], 0.85), "G is AO");
    assert!(close(ms[2], 0.5), "B is detail");
    assert!(close(ms[3], 0.65), "A is smoothness = 1 - roughness");
    // Check the last pixel too, so alpha is present in every pixel.
    assert!(close(ms[15], 0.65));

    // Separate linear grayscale AO map.
    let (_, _, ao) = decode_png(&dir.join("T_Hero_Rock_AO.png"));
    assert_eq!(ao.len(), 2 * 2, "AO is a single-channel grayscale PNG");
    assert!(close(ao[0], 0.85));

    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("preset.json")).unwrap()).unwrap();
    assert_eq!(manifest["preset"], "unity");
    assert_eq!(manifest["normal_convention"], "opengl");
    assert_eq!(manifest["normal_flips_green"], false);
    assert_eq!(manifest["files"][2]["role"], "metallic_smoothness");
    assert!(manifest["packing"]
        .as_str()
        .unwrap()
        .contains("MetallicSmoothness"));
    assert!(report.notes.contains("MaskMap"));
    assert!(!report.notes.to_ascii_lowercase().contains("by hand"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn gltf_preset_writes_metallic_roughness_packing() {
    let dir = temp_dir("gltf");
    let report = export_preset(&maps(), "Hero Rock", ExportPreset::Gltf, &dir).unwrap();
    assert_eq!(report.preset, "gltf");
    assert_eq!(report.engine, "gltf");
    assert_eq!(report.normal_convention, NormalConvention::OpenGl);
    assert!(!report.normal_flips_green);
    let expected = preset_file_names("Hero Rock", ExportPreset::Gltf);
    assert_eq!(
        expected,
        vec![
            "Hero_Rock_baseColor.png",
            "Hero_Rock_normal.png",
            "Hero_Rock_orm.png",
            "preset.json"
        ]
    );
    for name in &expected {
        assert!(dir.join(name).is_file(), "missing {name}");
    }
    let (_, _, n) = decode_png(&dir.join("Hero_Rock_normal.png"));
    assert!(close(n[1], 0.75), "glTF normal is OpenGL");
    let (_, _, orm) = decode_png(&dir.join("Hero_Rock_orm.png"));
    assert!(close(orm[0], 0.85));
    assert!(close(orm[1], 0.35));
    assert!(close(orm[2], 0.2));
    assert_eq!(
        report.files[2].channels,
        "R=occlusion,G=roughness,B=metallic"
    );
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("preset.json")).unwrap()).unwrap();
    assert_eq!(manifest["preset"], "gltf");
    assert_eq!(manifest["normal_convention"], "opengl");
    assert_eq!(manifest["files"][2]["role"], "orm");
    assert!(manifest["packing"]
        .as_str()
        .unwrap()
        .contains("metallicRoughness"));
    assert!(!report.notes.to_ascii_lowercase().contains("by hand"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn preset_manifest_records_displaced_mesh_when_attached() {
    let dir = temp_dir("mesh");
    let mut report = export_preset(&maps(), "Hero Rock", ExportPreset::Unreal, &dir).unwrap();
    let info = PresetMeshInfo {
        obj: "T_Hero_Rock.obj".to_string(),
        mtl: "T_Hero_Rock.mtl".to_string(),
        vertices: 1024,
        triangles: 2048,
        displaced: true,
        files: vec![
            "T_Hero_Rock.obj".to_string(),
            "T_Hero_Rock.mtl".to_string(),
            "basecolor.png".to_string(),
            "normal.png".to_string(),
            "orm.png".to_string(),
        ],
    };
    attach_preset_mesh(&mut report, &dir, info).unwrap();
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("preset.json")).unwrap()).unwrap();
    assert_eq!(manifest["mesh"]["obj"], "T_Hero_Rock.obj");
    assert_eq!(manifest["mesh"]["triangles"], 2048);
    assert_eq!(manifest["mesh"]["displaced"], true);
    assert!(manifest["notes"]
        .as_str()
        .unwrap()
        .contains("Displaced mesh"));
    assert_eq!(report.mesh.as_ref().unwrap().vertices, 1024);
    let _ = std::fs::remove_dir_all(&dir);
}
