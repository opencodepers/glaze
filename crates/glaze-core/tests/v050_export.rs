//! v0.5.0 export interchange tests: formats, colour space, target packing,
//! material round trip, determinism and unchanged v0.4.0 PNG output.

use exr::prelude::FlatSamples;
use glaze_core::eval::evaluate;
use glaze_core::export::{export_map_set, fnv1a64, NormalConvention};
use glaze_core::graph::load_project;
use glaze_core::interchange::{
    export_target, import_material, linear_to_srgb, planned_file_names, raster_for_map,
    read_material_description, srgb_to_linear, ColorSpaceMode, ExportRequest, ExportTarget,
    ImageFormat, MapEncoding,
};
use glaze_core::presets::load_preset;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let p = std::env::temp_dir().join(format!("glaze-v050-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn decode_png(bytes: &[u8]) -> (png::ColorType, u8, u32, Vec<u8>) {
    let mut dec = png::Decoder::new(Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND);
    let mut reader = dec.read_info().unwrap();
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    (info.color_type, info.bit_depth as u8, info.width, buf)
}

fn request<'a>(
    target: ExportTarget,
    format: ImageFormat,
    selected: &'a [&'a str],
    material: bool,
) -> ExportRequest<'a> {
    ExportRequest {
        target,
        format,
        color_space: ColorSpaceMode::Auto,
        normal_convention: NormalConvention::OpenGl,
        selected,
        material,
        glb: false,
    }
}

#[test]
fn colour_space_conversion_values() {
    assert_eq!(linear_to_srgb(0.0), 0.0);
    assert_eq!(linear_to_srgb(1.0), 1.0);
    assert_eq!(srgb_to_linear(0.0), 0.0);
    assert_eq!(srgb_to_linear(1.0), 1.0);
    assert!((linear_to_srgb(0.5) - 0.735_356_9).abs() < 1e-5);
    assert!((srgb_to_linear(0.5) - 0.214_041_14).abs() < 1e-5);
    assert!((srgb_to_linear(0.04045) - 0.04045 / 12.92).abs() < 1e-7);
    for v in [0.01f32, 0.1, 0.25, 0.5, 0.9, 0.99] {
        assert!((srgb_to_linear(linear_to_srgb(v)) - v).abs() < 1e-5);
    }
    // Default per-map encoding choice.
    assert_eq!(glaze_core::default_encoding("basecolor"), MapEncoding::Srgb);
    assert_eq!(glaze_core::default_encoding("ao"), MapEncoding::Srgb);
    for k in ["height", "normal", "roughness", "metallic", "orm"] {
        assert_eq!(glaze_core::default_encoding(k), MapEncoding::Linear);
    }
}

#[test]
fn colour_space_is_applied_per_map_on_export() {
    let project = load_preset("painted_metal").unwrap();
    let ev = evaluate(&project, Some(64)).unwrap();
    let maps = &ev.material;
    let idx = 5 * 64 + 7;
    // Auto: basecolour stays sRGB-encoded (no conversion), AO is encoded to sRGB.
    let (base, enc) = raster_for_map(
        maps,
        "basecolor",
        NormalConvention::OpenGl,
        ColorSpaceMode::Auto,
    )
    .unwrap();
    assert_eq!(enc, MapEncoding::Srgb);
    assert!((base.data[idx * 3] - maps.base_color.rgba_data()[idx][0]).abs() < 1e-6);
    let (ao, enc) =
        raster_for_map(maps, "ao", NormalConvention::OpenGl, ColorSpaceMode::Auto).unwrap();
    assert_eq!(enc, MapEncoding::Srgb);
    assert!((ao.data[idx] - linear_to_srgb(maps.ao.gray_data()[idx])).abs() < 1e-6);
    let (height, enc) = raster_for_map(
        maps,
        "height",
        NormalConvention::OpenGl,
        ColorSpaceMode::Auto,
    )
    .unwrap();
    assert_eq!(enc, MapEncoding::Linear);
    assert!((height.data[idx] - maps.height.gray_data()[idx]).abs() < 1e-6);
    // Explicit linear decodes basecolour; explicit sRGB encodes height.
    let (base_lin, enc) = raster_for_map(
        maps,
        "basecolor",
        NormalConvention::OpenGl,
        ColorSpaceMode::Linear,
    )
    .unwrap();
    assert_eq!(enc, MapEncoding::Linear);
    assert!(
        (base_lin.data[idx * 3] - srgb_to_linear(maps.base_color.rgba_data()[idx][0])).abs() < 1e-6
    );
    let (height_srgb, enc) = raster_for_map(
        maps,
        "height",
        NormalConvention::OpenGl,
        ColorSpaceMode::Srgb,
    )
    .unwrap();
    assert_eq!(enc, MapEncoding::Srgb);
    assert!((height_srgb.data[idx] - linear_to_srgb(maps.height.gray_data()[idx])).abs() < 1e-6);
}

#[test]
fn exr_read_back_every_map_half_and_float() {
    let project = load_preset("brick_wall").unwrap();
    let ev = evaluate(&project, Some(64)).unwrap();
    let dir = temp_dir("exr");
    let keys = [
        "basecolor",
        "height",
        "normal",
        "roughness",
        "metallic",
        "ao",
        "orm",
    ];
    let expected_channels = [3usize, 1, 3, 1, 1, 1, 3];
    for (key, n_ch) in keys.iter().zip(expected_channels) {
        let (raster, _) = raster_for_map(
            &ev.material,
            key,
            NormalConvention::OpenGl,
            ColorSpaceMode::Auto,
        )
        .unwrap();
        assert_eq!(raster.channels as usize, n_ch, "raster channels for {key}");
        for (format, half) in [(ImageFormat::ExrHalf, true), (ImageFormat::ExrFloat, false)] {
            let bytes = glaze_core::encode_raster(&raster, format).unwrap();
            let path = dir.join(format!("{key}-{}.exr", format.as_str()));
            std::fs::write(&path, &bytes).unwrap();
            let img = exr::prelude::read_first_flat_layer_from_file(&path).unwrap();
            let layer = img.layer_data;
            assert_eq!(layer.size.x(), 64);
            assert_eq!(layer.size.y(), 64);
            assert_eq!(
                layer.channel_data.list.len(),
                n_ch,
                "{key} {} channel count",
                format.as_str()
            );
            for ch in &layer.channel_data.list {
                let name = ch.name.to_string();
                let raster_channel = match name.as_str() {
                    "R" => 0,
                    "G" => 1,
                    "B" => 2,
                    "Y" => 0,
                    other => panic!("unexpected channel {other}"),
                };
                match (&ch.sample_data, half) {
                    (FlatSamples::F16(samples), true) => {
                        for (i, s) in samples.iter().enumerate() {
                            let got: f32 = s.to_f32();
                            let want = raster.data[i * n_ch + raster_channel];
                            assert!(
                                (got - want).abs() < 2e-3,
                                "{key} {} ch {name} sample {i}: {got} vs {want}",
                                format.as_str()
                            );
                        }
                    }
                    (FlatSamples::F32(samples), false) => {
                        for (i, s) in samples.iter().enumerate() {
                            let want = raster.data[i * n_ch + raster_channel];
                            assert!((*s - want).abs() < 1e-6, "{key} ch {name} sample {i}");
                        }
                    }
                    _ => panic!("wrong EXR sample type for {key} {}", format.as_str()),
                }
            }
        }
    }
}

#[test]
fn unity_channel_packing_and_names() {
    let project = load_preset("painted_metal").unwrap();
    let ev = evaluate(&project, Some(64)).unwrap();
    let dir = temp_dir("unity");
    let keys = [
        "basecolor",
        "height",
        "normal",
        "roughness",
        "metallic",
        "ao",
        "orm",
    ];
    let report = export_target(
        &ev.material,
        "Painted Metal",
        project.seed,
        &dir,
        &request(ExportTarget::Unity, ImageFormat::Png8, &keys, false),
    )
    .unwrap();
    let names: Vec<&str> = report.files.iter().map(|f| f.file.as_str()).collect();
    for want in [
        "T_Painted_Metal_BaseColor.png",
        "T_Painted_Metal_MaskMap.png",
        "T_Painted_Metal_Normal.png",
        "T_Painted_Metal_Height.png",
        "T_Painted_Metal_ORM.png",
    ] {
        assert!(names.contains(&want), "missing {want} in {names:?}");
    }
    let (ct, depth, _, bytes) =
        decode_png(&std::fs::read(dir.join("T_Painted_Metal_MaskMap.png")).unwrap());
    assert_eq!(ct, png::ColorType::Rgba);
    assert_eq!(depth, 8);
    let maps = &ev.material;
    for i in 0..64 * 64 {
        let spare = byte(maps.metallic.gray_data()[i]);
        let ao = byte(maps.ao.gray_data()[i]);
        let smooth = byte(1.0 - maps.roughness.gray_data()[i]);
        assert_eq!(bytes[i * 4], spare, "mask R metallic at {i}");
        assert_eq!(bytes[i * 4 + 1], ao, "mask G ao at {i}");
        assert_eq!(bytes[i * 4 + 2], 0, "mask B detail at {i}");
        assert_eq!(bytes[i * 4 + 3], smooth, "mask A smoothness at {i}");
    }
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8
}

#[test]
fn unreal_channel_packing_and_names() {
    let project = load_preset("painted_metal").unwrap();
    let ev = evaluate(&project, Some(64)).unwrap();
    let dir = temp_dir("unreal");
    let keys = [
        "basecolor",
        "height",
        "normal",
        "roughness",
        "metallic",
        "ao",
        "orm",
    ];
    let report = export_target(
        &ev.material,
        "Painted Metal",
        project.seed,
        &dir,
        &request(ExportTarget::Unreal, ImageFormat::Png8, &keys, false),
    )
    .unwrap();
    let names: Vec<&str> = report.files.iter().map(|f| f.file.as_str()).collect();
    for want in [
        "T_Painted_Metal_BC.png",
        "T_Painted_Metal_N.png",
        "T_Painted_Metal_ORM.png",
        "T_Painted_Metal_H.png",
    ] {
        assert!(names.contains(&want), "missing {want} in {names:?}");
    }
    let (ct, _, _, bytes) =
        decode_png(&std::fs::read(dir.join("T_Painted_Metal_ORM.png")).unwrap());
    assert_eq!(ct, png::ColorType::Rgb);
    let maps = &ev.material;
    for i in 0..64 * 64 {
        assert_eq!(
            bytes[i * 3],
            byte(maps.ao.gray_data()[i]),
            "ORM R ao at {i}"
        );
        assert_eq!(
            bytes[i * 3 + 1],
            byte(maps.roughness.gray_data()[i]),
            "ORM G roughness at {i}"
        );
        assert_eq!(
            bytes[i * 3 + 2],
            byte(maps.metallic.gray_data()[i]),
            "ORM B metallic at {i}"
        );
    }
    // Unreal normals use DirectX: green is flipped relative to the OpenGL normal map.
    let (ct, _, _, dx_bytes) =
        decode_png(&std::fs::read(dir.join("T_Painted_Metal_N.png")).unwrap());
    assert_eq!(ct, png::ColorType::Rgb);
    let gl = maps.normal.rgba_data();
    for i in 0..64 * 64 {
        assert_eq!(dx_bytes[i * 3], byte(gl[i][0]));
        assert_eq!(
            dx_bytes[i * 3 + 1],
            byte(1.0 - gl[i][1]),
            "DirectX green flip at {i}"
        );
        assert_eq!(dx_bytes[i * 3 + 2], byte(gl[i][2]));
    }
}

#[test]
fn gltf_material_round_trip_and_import() {
    let project = load_preset("brick_wall").unwrap();
    let ev = evaluate(&project, Some(64)).unwrap();
    let dir = temp_dir("gltf");
    let keys = [
        "basecolor",
        "height",
        "normal",
        "roughness",
        "metallic",
        "ao",
        "orm",
    ];
    let report = export_target(
        &ev.material,
        "Brick Wall",
        project.seed,
        &dir,
        &request(ExportTarget::Gltf, ImageFormat::Png16, &keys, true),
    )
    .unwrap();
    let gltf_path = dir.join(&report.material_file);
    assert_eq!(report.material_file, "Brick_Wall.gltf");
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&gltf_path).unwrap()).unwrap();
    assert_eq!(json["asset"]["version"], "2.0");
    let mat = &json["materials"][0];
    assert_eq!(mat["name"], "Brick Wall");
    assert!(mat["pbrMetallicRoughness"]["baseColorTexture"]["index"].is_number());
    assert!(mat["pbrMetallicRoughness"]["metallicRoughnessTexture"]["index"].is_number());
    assert!(mat["normalTexture"]["index"].is_number());
    assert!(mat["occlusionTexture"]["index"].is_number());
    for img in json["images"].as_array().unwrap() {
        let uri = img["uri"].as_str().unwrap();
        assert!(dir.join(uri).is_file(), "missing texture {uri}");
    }
    let desc = read_material_description(&gltf_path).unwrap();
    assert_eq!(desc.name, "Brick Wall");
    assert_eq!(desc.source_format, "gltf");
    assert_eq!(desc.base_color.as_deref(), Some("Brick_Wall_baseColor.png"));
    assert_eq!(desc.normal.as_deref(), Some("Brick_Wall_normal.png"));
    assert_eq!(desc.orm.as_deref(), Some("Brick_Wall_orm.png"));
    assert_eq!(desc.height.as_deref(), Some("Brick_Wall_height.png"));
    let out = dir.join("imported.glaze");
    let imported = import_material(&gltf_path, &out, None).unwrap();
    assert_eq!(imported.name, "Brick Wall");
    assert!(imported.description.contains("Brick_Wall_baseColor.png"));
    let loaded = load_project(&out).unwrap();
    loaded.validate_strict().unwrap();
    assert_eq!(loaded.name, "Brick Wall");
}

#[test]
fn usd_material_parses_and_round_trips() {
    let project = load_preset("painted_metal").unwrap();
    let ev = evaluate(&project, Some(64)).unwrap();
    let dir = temp_dir("usd");
    let keys = [
        "basecolor",
        "height",
        "normal",
        "roughness",
        "metallic",
        "ao",
        "orm",
    ];
    let report = export_target(
        &ev.material,
        "Painted Metal",
        project.seed,
        &dir,
        &request(ExportTarget::Usd, ImageFormat::Png16, &keys, true),
    )
    .unwrap();
    let usd_path = dir.join(&report.material_file);
    assert_eq!(report.material_file, "Painted_Metal.usda");
    let text = std::fs::read_to_string(&usd_path).unwrap();
    assert!(text.starts_with("#usda 1.0"));
    assert!(text.contains("UsdPreviewSurface"));
    assert!(text.contains("def Material \"Painted Metal\""));
    assert!(text.contains("asset inputs:file = @Painted_Metal_baseColor.png@"));
    assert!(text.contains("asset inputs:file = @Painted_Metal_orm.png@"));
    assert!(text.contains("sourceColorSpace = \"sRGB\""));
    for name in [
        "Painted_Metal_baseColor.png",
        "Painted_Metal_normal.png",
        "Painted_Metal_orm.png",
        "Painted_Metal_height.png",
    ] {
        assert!(dir.join(name).is_file(), "missing {name}");
    }
    let desc = read_material_description(&usd_path).unwrap();
    assert_eq!(desc.name, "Painted Metal");
    assert_eq!(desc.source_format, "usd");
    assert_eq!(
        desc.base_color.as_deref(),
        Some("Painted_Metal_baseColor.png")
    );
    assert_eq!(desc.normal.as_deref(), Some("Painted_Metal_normal.png"));
    assert_eq!(desc.orm.as_deref(), Some("Painted_Metal_orm.png"));
    assert_eq!(desc.height.as_deref(), Some("Painted_Metal_height.png"));
    let out = dir.join("imported.glaze");
    let imported = import_material(&usd_path, &out, Some("USD Starter")).unwrap();
    assert_eq!(imported.name, "USD Starter");
    load_project(&out).unwrap().validate_strict().unwrap();
}

#[test]
fn exported_image_bytes_are_deterministic() {
    let project = load_preset("painted_metal").unwrap();
    let ev = evaluate(&project, Some(64)).unwrap();
    let keys = [
        "basecolor",
        "height",
        "normal",
        "roughness",
        "metallic",
        "ao",
        "orm",
    ];
    let formats = [
        ImageFormat::Png8,
        ImageFormat::Png16,
        ImageFormat::ExrHalf,
        ImageFormat::ExrFloat,
        ImageFormat::Tiff8,
        ImageFormat::Tiff16,
    ];
    for format in formats {
        let a = temp_dir("det-a");
        let b = temp_dir("det-b");
        let req = request(ExportTarget::Gltf, format, &keys, true);
        let ra = export_target(&ev.material, "Painted Metal", project.seed, &a, &req).unwrap();
        let rb = export_target(&ev.material, "Painted Metal", project.seed, &b, &req).unwrap();
        assert_eq!(ra.files.len(), rb.files.len());
        for (fa, fb) in ra.files.iter().zip(rb.files.iter()) {
            assert_eq!(fa.file, fb.file);
            assert_eq!(fa.fnv1a64, fb.fnv1a64, "{} not deterministic", fa.file);
            let ba = std::fs::read(a.join(&fa.file)).unwrap();
            let bb = std::fs::read(b.join(&fb.file)).unwrap();
            assert_eq!(ba, bb, "{} bytes differ", fa.file);
            assert!(!ba.is_empty());
        }
        let ma = std::fs::read(a.join("manifest.json")).unwrap();
        let mb = std::fs::read(b.join("manifest.json")).unwrap();
        assert_eq!(ma, mb, "manifest differs for {}", format.as_str());
        // Format depth/signature sanity.
        if format == ImageFormat::Png16 {
            let bytes = std::fs::read(a.join("Painted_Metal_baseColor.png")).unwrap();
            let (_, depth, _, _) = decode_png(&bytes);
            assert_eq!(depth, 16);
        }
        if format == ImageFormat::ExrHalf || format == ImageFormat::ExrFloat {
            let bytes = std::fs::read(a.join("Painted_Metal_normal.exr")).unwrap();
            assert_eq!(&bytes[..4], &[0x76, 0x2f, 0x31, 0x01]);
        }
        if format == ImageFormat::Tiff8 || format == ImageFormat::Tiff16 {
            let bytes = std::fs::read(a.join("Painted_Metal_baseColor.tif")).unwrap();
            assert!(bytes.starts_with(b"II") || bytes.starts_with(b"MM"));
        }
        let _ = std::fs::remove_dir_all(a);
        let _ = std::fs::remove_dir_all(b);
    }
}

#[test]
fn eight_bit_pngs_match_v040_for_two_presets() {
    // Baseline hashes recorded from v0.4.0 (dcb9d879) export_map_set with bit_depth 8, OpenGL.
    let cases: [(&str, &str); 2] = [
        ("brick_wall", "b5f8dba36f0c5a04"),
        ("painted_metal", "ff2b714032fb6cdc"),
    ];
    for (preset, expected) in cases {
        let project = load_preset(preset).unwrap();
        let ev = evaluate(&project, Some(64)).unwrap();
        let dir = temp_dir("v040");
        export_map_set(
            &ev.material,
            preset,
            project.seed,
            &dir,
            8,
            NormalConvention::OpenGl,
        )
        .unwrap();
        let mut all = Vec::new();
        for name in [
            "basecolor",
            "height",
            "normal",
            "roughness",
            "metallic",
            "ao",
            "orm",
        ] {
            all.extend(std::fs::read(dir.join(format!("{name}.png"))).unwrap());
        }
        let got = format!("{:016x}", fnv1a64(&all));
        println!("V040_HASH {preset} {got}");
        assert_eq!(got, expected, "8-bit PNG output changed for {preset}");
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn planned_file_names_match_written_files_for_every_target() {
    let project = load_preset("engine_trim").unwrap();
    let ev = evaluate(&project, Some(64)).unwrap();
    let keys = [
        "basecolor",
        "height",
        "normal",
        "roughness",
        "metallic",
        "ao",
        "orm",
    ];
    for target in [
        ExportTarget::Generic,
        ExportTarget::Unity,
        ExportTarget::Unreal,
        ExportTarget::Gltf,
        ExportTarget::Usd,
    ] {
        let dir = temp_dir("planned");
        let req = request(target, ImageFormat::Png8, &keys, true);
        let planned = planned_file_names(&project.name, &req).unwrap();
        let report = export_target(&ev.material, &project.name, project.seed, &dir, &req).unwrap();
        let mut written: Vec<String> = report.files.iter().map(|f| f.file.clone()).collect();
        if !report.material_file.is_empty() {
            written.push(report.material_file.clone());
        }
        assert_eq!(
            planned,
            written,
            "planned files differ for {}",
            target.as_str()
        );
        for f in &written {
            assert!(dir.join(f).is_file(), "missing {f} for {}", target.as_str());
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
