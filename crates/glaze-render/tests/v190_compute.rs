//! v1.9.0 GPU compute path: kernel validation and GPU vs CPU map comparison.

use glaze_core::eval::{evaluate, EvalDevice};
use glaze_core::image::Image;
use glaze_core::presets::load_preset;
use glaze_render::compute::{evaluate_project, shader_source, GPU_NODE_TYPES};

fn max_float_diff(a: &Image, b: &Image) -> f32 {
    assert_eq!((a.width, a.height, a.color), (b.width, b.height, b.color));
    let mut worst = 0.0f32;
    if a.color {
        for (pa, pb) in a.rgba_data().iter().zip(b.rgba_data().iter()) {
            for k in 0..3 {
                worst = worst.max((pa[k] - pb[k]).abs());
            }
        }
    } else {
        for (x, y) in a.gray_data().iter().zip(b.gray_data().iter()) {
            worst = worst.max((x - y).abs());
        }
    }
    worst
}

fn max_byte_diff(a: &Image, b: &Image) -> u8 {
    let mut worst = 0u8;
    let (ga, gb) = (a.to_rgba(), b.to_rgba());
    for (pa, pb) in ga.rgba_data().iter().zip(gb.rgba_data().iter()) {
        for k in 0..3 {
            let x = (pa[k].clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8;
            let y = (pb[k].clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8;
            worst = worst.max(x.abs_diff(y));
        }
    }
    worst
}

#[test]
fn all_gpu_kernels_parse_and_validate_as_wgsl() {
    let mut kinds: Vec<&str> = GPU_NODE_TYPES.to_vec();
    kinds.push("blur");
    for kind in kinds {
        let source = shader_source(kind).unwrap_or_else(|| panic!("missing shader for {kind}"));
        let module = naga::front::wgsl::parse_str(&source)
            .unwrap_or_else(|e| panic!("WGSL parse failed for {kind}: {e}"));
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        validator
            .validate(&module)
            .unwrap_or_else(|e| panic!("WGSL validation failed for {kind}: {e}"));
    }
}

#[test]
fn gpu_maps_match_cpu_maps_for_supported_presets() {
    // Supported presets: uniform/fbm/ridged/turbulence/clouds, color_ramp, levels,
    // ambient_occlusion and material only.
    let mut ran = 0usize;
    for preset in ["enamel_paint", "marble", "velvet", "animated_ceramic"] {
        let project = load_preset(preset).unwrap_or_else(|| {
            glaze_core::graph::parse_project_str(include_str!(
                "../../../examples/materials/animated_ceramic.glaze"
            ))
            .unwrap()
        });
        for size in [96usize, 192] {
            let cpu = evaluate(&project, Some(size)).unwrap();
            let gpu = evaluate_project(&project, Some(size), EvalDevice::Gpu).unwrap();
            if gpu.backend.used != EvalDevice::Gpu {
                let reason = gpu.backend.fallback_reason.unwrap_or_default();
                if reason.contains("no wgpu compute adapter") {
                    // Headless hosts without Vulkan/Metal/DX12 still validate the kernels.
                    return;
                }
                panic!("GPU path fell back for {preset}: {reason}");
            }
            ran += 1;
            let mut worst_float = 0.0f32;
            let mut worst_byte = 0u8;
            for (name, cpu_map) in cpu.material.maps() {
                let gpu_map = gpu.evaluation.material.map(name).unwrap();
                worst_float = worst_float.max(max_float_diff(cpu_map, gpu_map));
                worst_byte = worst_byte.max(max_byte_diff(cpu_map, gpu_map));
            }
            eprintln!(
                "{preset}@{size}: {} max float diff {worst_float:.3e}, max 8-bit diff {worst_byte}/255",
                gpu.backend.adapter_summary().unwrap_or_default()
            );
            // Written tolerance: float maps within 1e-5 absolute (f32 rounding of pow/sqrt),
            // 8-bit maps within 1/255 per channel (tested sizes measure 0).
            assert!(
                worst_float <= 1.0e-5,
                "{preset}@{size}: float difference {worst_float} above 1e-5"
            );
            assert!(
                worst_byte <= 1,
                "{preset}@{size}: 8-bit difference {worst_byte} above 1/255"
            );
        }
    }
    assert!(ran > 0, "no preset ran on the GPU path");
}

#[test]
fn gpu_path_falls_back_to_cpu_for_unsupported_graphs() {
    let project = load_preset("brick_wall").unwrap();
    let out = evaluate_project(&project, Some(64), EvalDevice::Gpu).unwrap();
    assert_eq!(out.backend.used, EvalDevice::Cpu);
    let reason = out.backend.fallback_reason.unwrap_or_default();
    assert!(reason.contains("not supported on the GPU path"), "{reason}");
    let cpu = evaluate(&project, Some(64)).unwrap();
    for (name, map) in cpu.material.maps() {
        assert_eq!(map, out.evaluation.material.map(name).unwrap());
    }

    // Layered materials also use the CPU path with an explicit reason.
    let layered = load_preset("painted_metal").unwrap();
    let out = evaluate_project(&layered, Some(64), EvalDevice::Auto).unwrap();
    assert_eq!(out.backend.used, EvalDevice::Cpu);
    assert!(out
        .backend
        .fallback_reason
        .unwrap_or_default()
        .contains("layer stacks"));
}

#[test]
fn cpu_device_never_touches_the_gpu() {
    let project = load_preset("enamel_paint").unwrap();
    let out = evaluate_project(&project, Some(64), EvalDevice::Cpu).unwrap();
    assert_eq!(out.backend.used, EvalDevice::Cpu);
    assert!(out.backend.adapter.is_none());
    assert!(out.backend.fallback_reason.is_none());
}
