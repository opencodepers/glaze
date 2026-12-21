//! v1.3.0 core checks: memory-aware streaming evaluation and embedded GLB export.

use glaze_core::batch::default_log_dir;
use glaze_core::eval::{
    evaluate_auto_with_threads, evaluate_streaming_with_threads, evaluate_with_threads,
    streaming_for_resolution, STREAMING_RESOLUTION_THRESHOLD,
};
use glaze_core::interchange::{self, ColorSpaceMode, ExportRequest, ExportTarget, ImageFormat};
use glaze_core::presets::{load_preset, PRESETS};

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("glaze-v130-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn streaming_evaluation_matches_full_evaluation_and_drops_intermediates() {
    for preset in PRESETS {
        let project = load_preset(preset.id).unwrap();
        let full = evaluate_with_threads(&project, Some(64), 2).unwrap();
        let streamed = evaluate_streaming_with_threads(&project, Some(64), 2).unwrap();
        assert_eq!(full.order, streamed.order, "preset {}", preset.id);
        for ((key, a), (_, b)) in full.material.maps().iter().zip(streamed.material.maps()) {
            assert_eq!(**a, *b, "preset {} map {key}", preset.id);
        }
        assert!(
            streamed.outputs.len() <= full.outputs.len(),
            "preset {} retained more outputs",
            preset.id
        );
        for (key, value) in &streamed.outputs {
            assert_eq!(
                full.outputs.get(key),
                Some(value),
                "preset {} retained output {}.{} differs",
                preset.id,
                key.0,
                key.1
            );
        }
    }
    let project = load_preset("brick_wall").unwrap();
    let full = evaluate_with_threads(&project, Some(64), 2).unwrap();
    let streamed = evaluate_streaming_with_threads(&project, Some(64), 2).unwrap();
    assert!(
        streamed.outputs.len() < full.outputs.len(),
        "brick_wall should release intermediate node outputs ({} vs {})",
        streamed.outputs.len(),
        full.outputs.len()
    );
}

#[test]
fn auto_evaluator_selects_memory_aware_mode_at_large_sizes() {
    if std::env::var("GLAZE_EVAL_STREAMING").is_err() {
        assert!(streaming_for_resolution(STREAMING_RESOLUTION_THRESHOLD));
        assert!(streaming_for_resolution(4096));
        assert!(!streaming_for_resolution(
            STREAMING_RESOLUTION_THRESHOLD - 1
        ));
    }
    let project = load_preset("brick_wall").unwrap();
    let full = evaluate_with_threads(&project, Some(64), 1).unwrap();
    let auto = evaluate_auto_with_threads(&project, Some(64), 1).unwrap();
    assert_eq!(full.material.base_color, auto.material.base_color);
    assert_eq!(full.material.normal, auto.material.normal);
    assert_eq!(full.material.orm, auto.material.orm);
}

#[test]
fn default_batch_log_dir_sits_next_to_the_job_file() {
    assert_eq!(
        default_log_dir(std::path::Path::new("/tmp/jobs/jobs.json")),
        std::path::PathBuf::from("/tmp/jobs/batch-logs")
    );
    assert_eq!(
        default_log_dir(std::path::Path::new("jobs.json")),
        std::path::PathBuf::from("batch-logs")
    );
}

#[test]
fn glb_export_embeds_png_maps_and_swatch_mesh() {
    let project = load_preset("brick_wall").unwrap();
    let ev = evaluate_with_threads(&project, Some(64), 1).unwrap();
    let dir = temp_dir("glb");
    let selected = ["basecolor", "normal", "orm", "height"];
    let req = ExportRequest {
        target: ExportTarget::Gltf,
        format: ImageFormat::Png8,
        color_space: ColorSpaceMode::Auto,
        normal_convention: glaze_core::export::NormalConvention::OpenGl,
        selected: &selected,
        material: true,
        glb: true,
    };
    let planned = interchange::planned_file_names(&project.name, &req).unwrap();
    assert!(planned.iter().any(|f| f.ends_with(".glb")));
    assert!(planned.iter().any(|f| f.ends_with(".gltf")));
    let report = interchange::export_target(&ev.material, &project.name, project.seed, &dir, &req)
        .expect("glb export succeeds");
    let glb_entry = report
        .files
        .iter()
        .find(|f| f.role == "glb")
        .expect("manifest lists glb");
    assert!(glb_entry.file.ends_with(".glb"));
    let bytes = std::fs::read(dir.join(&glb_entry.file)).unwrap();
    assert_eq!(&bytes[0..4], b"glTF");
    let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    let total = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    assert_eq!(version, 2);
    assert_eq!(total, bytes.len());
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    assert_eq!(&bytes[16..20], b"JSON");
    let json: serde_json::Value =
        serde_json::from_slice(&bytes[20..20 + json_len]).expect("valid GLB JSON chunk");
    assert_eq!(json["asset"]["version"], "2.0");
    let images = json["images"].as_array().unwrap();
    assert_eq!(images.len(), 4, "all four selected maps are embedded");
    for image in images {
        assert_eq!(image["mimeType"], "image/png");
        assert!(image["bufferView"].is_number());
        assert!(image["uri"].is_null());
    }
    let textures = json["textures"].as_array().unwrap();
    assert_eq!(textures.len(), 4);
    let prim = &json["meshes"][0]["primitives"][0];
    assert_eq!(prim["mode"], 4);
    assert_eq!(json["accessors"][0]["count"], 6);
    assert_eq!(json["accessors"][1]["count"], 4);
    let material = &json["materials"][0];
    assert!(material["pbrMetallicRoughness"]["baseColorTexture"].is_object());
    assert!(material["normalTexture"].is_object());
    assert!(material["occlusionTexture"].is_object());
    let bin_len =
        u32::from_le_bytes(bytes[20 + json_len..24 + json_len].try_into().unwrap()) as usize;
    assert_eq!(&bytes[24 + json_len..28 + json_len], b"BIN\0");
    assert_eq!(28 + json_len + bin_len, bytes.len());
    let report_text = std::fs::read_to_string(dir.join("manifest.json")).unwrap();
    assert!(report_text.contains("\"role\": \"glb\""));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn glb_export_rejects_non_png_formats() {
    let project = load_preset("brick_wall").unwrap();
    let ev = evaluate_with_threads(&project, Some(64), 1).unwrap();
    let dir = temp_dir("glb-bad-format");
    let selected = ["basecolor", "normal", "orm"];
    let req = ExportRequest {
        target: ExportTarget::Gltf,
        format: ImageFormat::Png16,
        color_space: ColorSpaceMode::Auto,
        normal_convention: glaze_core::export::NormalConvention::OpenGl,
        selected: &selected,
        material: false,
        glb: true,
    };
    // PNG16 is allowed; EXR is not.
    let ok_req = ExportRequest {
        format: ImageFormat::ExrHalf,
        ..req.clone()
    };
    let err = interchange::export_target(&ev.material, &project.name, project.seed, &dir, &ok_req)
        .expect_err("EXR cannot be embedded in GLB");
    assert!(err.one_line().contains("PNG"));
    assert!(!dir
        .join(format!("{}.glb", project.name.replace(' ', "_")))
        .exists());
    let report = interchange::export_target(&ev.material, &project.name, project.seed, &dir, &req)
        .expect("PNG16 glb succeeds");
    assert!(
        report.material_file.is_empty(),
        "glb alone does not write a gltf"
    );
    assert!(!dir
        .join(format!("{}.gltf", project.name.replace(' ', "_")))
        .exists());
    assert!(dir
        .join(format!("{}.glb", project.name.replace(' ', "_")))
        .exists());
    let _ = std::fs::remove_dir_all(&dir);
}
