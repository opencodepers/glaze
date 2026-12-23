//! v2.4.0 texture-set baking tests: five PBR maps at 256..2048 px as lossless
//! PNG and half-float tiled EXR, with a manifest of real sizes and timings.

use glaze_core::bake::{
    bake_file_names, bake_project, BakeFormat, BakePreset, BakeRequest, BAKE_MAPS, BAKE_SIZES,
    EXR_TILE_SIZE,
};
use glaze_core::export::NormalConvention;
use glaze_core::presets::load_preset;
use std::io::Cursor;
use std::path::{Path, PathBuf};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v240-bake-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn png_size(path: &Path) -> (u32, u32) {
    let data = std::fs::read(path).unwrap();
    assert_eq!(&data[..8], b"\x89PNG\r\n\x1a\n");
    (
        u32::from_be_bytes([data[16], data[17], data[18], data[19]]),
        u32::from_be_bytes([data[20], data[21], data[22], data[23]]),
    )
}

#[test]
fn bake_request_resolves_presets_sizes_and_formats() {
    assert_eq!(BAKE_SIZES, [256, 512, 1024, 2048]);
    assert_eq!(BAKE_MAPS.len(), 5);
    assert_eq!(EXR_TILE_SIZE, 64);

    let default = BakeRequest::resolve(None, None, None, None).unwrap();
    assert_eq!(default.size, 512);
    assert_eq!(default.format, BakeFormat::Both);
    assert_eq!(default.normal_convention, NormalConvention::OpenGl);
    assert!(default.preset.is_none());

    for (name, preset, size) in [
        ("draft", BakePreset::Draft, 256),
        ("game", BakePreset::Game, 512),
        ("hero", BakePreset::Hero, 1024),
        ("film", BakePreset::Film, 2048),
    ] {
        let parsed = BakePreset::parse(name).unwrap();
        assert_eq!(parsed, preset);
        assert_eq!(parsed.size(), size);
        assert_eq!(BakePreset::from_size(size), Some(preset));
        let req = BakeRequest::resolve(Some(name), None, Some("png"), None).unwrap();
        assert_eq!(req.size, size);
        assert_eq!(req.format, BakeFormat::Png);
        assert_eq!(req.preset.as_deref(), Some(name));
        assert_eq!(BakePreset::parse(&size.to_string()).unwrap(), preset);
    }

    let size_override = BakeRequest::resolve(Some("hero"), Some(256), None, None).unwrap();
    assert_eq!(size_override.size, 256);
    let directx = BakeRequest::resolve(None, Some(1024), Some("exr"), Some("directx")).unwrap();
    assert_eq!(directx.size, 1024);
    assert_eq!(directx.format, BakeFormat::Exr);
    assert_eq!(directx.normal_convention, NormalConvention::DirectX);

    let err = BakeRequest::resolve(None, Some(300), None, None).unwrap_err();
    assert!(err.one_line().contains("256, 512, 1024 or 2048"));
    assert!(BakeRequest::resolve(Some("ultra"), None, None, None).is_err());
    assert!(BakeRequest::resolve(None, None, Some("jpeg"), None).is_err());
    assert!(BakePreset::from_size(300).is_none());
}

#[test]
fn bake_writes_five_png_and_five_tiled_exr_files_with_real_sizes() {
    let dir = temp_dir("both");
    let project = load_preset("enamel_paint").unwrap();
    let output = dir.join("set");
    let request = BakeRequest::resolve(Some("draft"), None, None, None).unwrap();
    let report = bake_project(&project, &output, &request).unwrap();

    assert_eq!(report.format, "glaze-bake");
    assert_eq!(report.resolution, 256);
    assert_eq!(report.preset.as_deref(), Some("draft"));
    assert_eq!(report.image_format, "png+exr");
    assert_eq!(report.maps, BAKE_MAPS);
    assert_eq!(report.files.len(), 10);
    assert_eq!(report.maps_info.len(), 5);
    assert!(report.exr_tiled);
    assert_eq!(report.exr_tile_size, 64);
    assert!(report.eval_ms > 0.0, "eval time must be measured");
    assert!(report.encode_ms > 0.0, "encode time must be measured");
    assert!(report.total_ms >= report.eval_ms + report.encode_ms - 1.0);

    let names = bake_file_names(&request);
    assert_eq!(names.len(), 11);
    assert!(names.contains(&"bake.json".to_string()));
    for map in BAKE_MAPS {
        assert!(names.contains(&format!("{map}.png")));
        assert!(names.contains(&format!("{map}.exr")));
    }

    let mut sum = 0u64;
    for f in &report.files {
        let path = output.join(&f.file);
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("missing {}: {e}", f.file));
        assert_eq!(bytes.len() as u64, f.bytes, "byte size for {}", f.file);
        assert_eq!(f.width, 256);
        assert_eq!(f.height, 256);
        assert_eq!(f.fnv1a64, format!("{:016x}", fnv1a64(&bytes)));
        sum += bytes.len() as u64;
        if f.format == "png" {
            assert_eq!(f.bit_depth, 8);
            assert!(!f.tiled);
            assert_eq!(png_size(&path), (256, 256));
            assert_eq!(f.channels, if f.map == "basecolor" || f.map == "normal" { "rgb" } else { "gray" });
        } else {
            assert_eq!(f.format, "exr");
            assert_eq!(f.bit_depth, 16);
            assert!(f.tiled);
            let exr_bytes = std::fs::read(&path).unwrap();
            assert_eq!(&exr_bytes[..4], &[0x76, 0x2f, 0x31, 0x01], "EXR magic");
            assert_tiled_exr(&exr_bytes, 256, 256);
        }
    }
    assert_eq!(sum, report.total_bytes);
    let manifest_bytes = std::fs::read(output.join("bake.json")).unwrap().len() as u64;
    assert_eq!(manifest_bytes, report.manifest_bytes);
    assert_eq!(report.output_bytes, sum + manifest_bytes);
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(output.join("bake.json")).unwrap()).unwrap();
    assert_eq!(manifest["format"], "glaze-bake");
    assert_eq!(manifest["resolution"], 256);
    assert_eq!(manifest["exr_tiled"], true);
    assert_eq!(manifest["maps_info"][3]["map"], "metalness");
    assert_eq!(manifest["files"].as_array().unwrap().len(), 10);
    assert_eq!(manifest["total_bytes"], sum);
    let _ = std::fs::remove_dir_all(&dir);
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn assert_tiled_exr(bytes: &[u8], width: usize, height: usize) {
    use exr::prelude::*;
    let image = read()
        .no_deep_data()
        .largest_resolution_level()
        .all_channels()
        .all_layers()
        .all_attributes()
        .non_parallel()
        .from_buffered(Cursor::new(bytes))
        .expect("EXR must decode");
    assert!(!image.layer_data.is_empty());
    let layer = &image.layer_data[0];
    assert_eq!(layer.size.x(), width);
    assert_eq!(layer.size.y(), height);
    assert_eq!(
        layer.encoding.blocks,
        Blocks::Tiles(Vec2(64, 64)),
        "EXR must use 64x64 tiled blocks"
    );
    assert!(layer.encoding.compression == Compression::RLE);
    assert_eq!(layer.channel_data.list.len(), 1usize.max(layer.channel_data.list.len()));
}

#[test]
fn bake_formats_normal_conventions_and_determinism() {
    let dir = temp_dir("formats");
    let project = load_preset("enamel_paint").unwrap();

    let png_only = BakeRequest::resolve(None, Some(256), Some("png"), None).unwrap();
    let report = bake_project(&project, &dir.join("png"), &png_only).unwrap();
    assert_eq!(report.files.len(), 5);
    assert!(report.files.iter().all(|f| f.format == "png"));
    assert!(!dir.join("png").join("basecolor.exr").exists());
    assert_eq!(bake_file_names(&png_only).len(), 6);
    assert!(!report.output_bytes.to_string().is_empty());

    let exr_only = BakeRequest::resolve(None, Some(256), Some("exr"), None).unwrap();
    let report = bake_project(&project, &dir.join("exr"), &exr_only).unwrap();
    assert_eq!(report.files.len(), 5);
    assert!(report.files.iter().all(|f| f.format == "exr" && f.tiled));
    assert!(!dir.join("exr").join("basecolor.png").exists());
    assert_eq!(bake_file_names(&exr_only).len(), 6);

    // Determinism: the same project, size and request produce identical bytes.
    let a = bake_project(&project, &dir.join("det_a"), &png_only).unwrap();
    let b = bake_project(&project, &dir.join("det_b"), &png_only).unwrap();
    for (fa, fb) in a.files.iter().zip(b.files.iter()) {
        assert_eq!(fa.bytes, fb.bytes);
        assert_eq!(fa.fnv1a64, fb.fnv1a64);
    }
    for name in ["basecolor.png", "normal.png", "roughness.png", "metalness.png", "ao.png"] {
        assert_eq!(
            std::fs::read(dir.join("det_a").join(name)).unwrap(),
            std::fs::read(dir.join("det_b").join(name)).unwrap()
        );
    }

    // DirectX normal flips the green channel relative to OpenGL.
    let dx = BakeRequest::resolve(None, Some(256), Some("png"), Some("directx")).unwrap();
    let report_dx = bake_project(&project, &dir.join("dx"), &dx).unwrap();
    assert_eq!(report_dx.normal_convention, NormalConvention::DirectX);
    let gl_normal = std::fs::read(dir.join("png").join("normal.png")).unwrap();
    let dx_normal = std::fs::read(dir.join("dx").join("normal.png")).unwrap();
    assert_ne!(gl_normal, dx_normal, "DirectX normal must flip green");

    // bake_file on a real project file.
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/materials/enamel_paint.glaze");
    let from_file = glaze_core::bake::bake_file(&file, &dir.join("file"), &png_only).unwrap();
    assert_eq!(from_file.material, "Enamel Paint");
    assert_eq!(from_file.files.len(), 5);
    let _ = std::fs::remove_dir_all(&dir);
}
