//! v1.6.0 feature tests: Channel nodes and channel sets, export presets, packed
//! channel archives and the new Designer-parity nodes.

use glaze_core::error::GlazeError;
use glaze_core::eval::{evaluate, CHANNEL_NAMES};
use glaze_core::export::{
    export_channel_set, export_preset, normal_for_convention, ExportPreset, NormalConvention,
};
use glaze_core::graph::{Node, Project};
use glaze_core::nodes::node_spec;
use glaze_core::presets::load_preset;

fn project_with_expression(expression: &str) -> Project {
    let mut p = Project::empty("expr");
    p.resolution = 64;
    p.add_node(Node::new("u", "uniform").with_param("value", 0.25));
    p.add_node(Node::new("cf", "custom_function").with_param("expression", expression));
    p.add_node(Node::new("outch", "channel").with_param("channel", "height"));
    p.connect("u", "out", "cf", "in");
    p.connect("cf", "out", "outch", "in");
    p
}

#[test]
fn new_parity_nodes_are_registered_with_docs_and_categories() {
    for (id, category) in [
        ("slope_blur", "filter"),
        ("non_uniform_blur", "filter"),
        ("quantize", "adjustment"),
        ("custom_function", "adjustment"),
        ("channel", "pbr"),
    ] {
        let spec = node_spec(id).unwrap_or_else(|| panic!("missing node {id}"));
        assert_eq!(spec.category.as_str(), category, "{id} category");
        assert!(!spec.doc.is_empty(), "{id} doc");
        assert!(!spec.params.is_empty(), "{id} params");
    }
    let channel = node_spec("channel").unwrap();
    assert_eq!(channel.outputs.len(), 0);
    assert!(channel.input("in").is_some());
}

#[test]
fn custom_function_evaluates_expression_with_variables_and_functions() {
    let p = project_with_expression("clamp(x*2 + y*0.5 + 0*sin(u*pi), 0, 1)");
    let ev = evaluate(&p, Some(64)).unwrap();
    let out = ev
        .outputs
        .get(&("cf".to_string(), "out".to_string()))
        .unwrap();
    for &v in out.gray_data() {
        assert!((v - 0.75).abs() < 1e-4, "expected 0.75, got {v}");
    }
    let mut bad = project_with_expression("x + * 2");
    assert!(evaluate(&bad, Some(64)).is_err());
    bad.nodes.retain(|n| n.id != "cf");
    let err = evaluate(&bad, Some(64)).unwrap_err();
    assert!(matches!(err, GlazeError { .. }));
}

#[test]
fn quantize_produces_discrete_levels_and_slope_blur_smears() {
    let mut p = Project::empty("quant");
    p.resolution = 64;
    p.add_node(Node::new("g", "gradient").with_param("repeat", 1));
    p.add_node(
        Node::new("q", "quantize")
            .with_param("steps", 4)
            .with_param("dither", 0.0),
    );
    p.add_node(
        Node::new("s", "non_uniform_blur")
            .with_param("radius", 16.0)
            .with_param("samples", 16),
    );
    p.add_node(Node::new("m", "gradient_mask"));
    p.add_node(
        Node::new("sb", "slope_blur")
            .with_param("radius", 64.0)
            .with_param("samples", 12),
    );
    p.add_node(Node::new("outch", "channel").with_param("channel", "height"));
    p.connect("g", "out", "q", "in");
    p.connect("g", "out", "s", "in");
    p.connect("m", "out", "s", "mask");
    p.connect("s", "out", "sb", "in");
    p.connect("sb", "out", "outch", "in");
    let ev = evaluate(&p, Some(64)).unwrap();
    let q = ev
        .outputs
        .get(&("q".to_string(), "out".to_string()))
        .unwrap();
    let levels: std::collections::BTreeSet<i32> =
        q.gray_data().iter().map(|v| (v * 1e4) as i32).collect();
    assert!(
        levels.len() <= 4,
        "quantize produced {} levels",
        levels.len()
    );
    assert!(levels.len() >= 2);
    let sb = ev
        .outputs
        .get(&("sb".to_string(), "out".to_string()))
        .unwrap();
    assert!(sb.gray_data().iter().all(|v| (0.0..=1.0).contains(v)));
    let src = ev
        .outputs
        .get(&("g".to_string(), "out".to_string()))
        .unwrap();
    assert!(
        sb.gray_data()
            .iter()
            .zip(src.gray_data().iter())
            .any(|(a, b)| (a - b).abs() > 1e-3),
        "slope blur did not change the image"
    );
}

#[test]
fn channel_nodes_generate_normal_from_height_and_override_material() {
    let mut p = load_preset("brick_wall").expect("brick_wall preset");
    p.resolution = 64;
    let height_src = p
        .connections
        .iter()
        .find(|c| c.to_node == "material" && c.to_port == "height")
        .cloned()
        .expect("material height connection");
    let rough_src = p
        .connections
        .iter()
        .find(|c| c.to_node == "material" && c.to_port == "roughness")
        .cloned()
        .expect("material roughness connection");
    p.add_node(Node::new("ch_height", "channel").with_param("channel", "height"));
    p.add_node(Node::new("ch_rough", "channel").with_param("channel", "roughness"));
    p.add_node(Node::new("ch_base", "channel").with_param("channel", "basecolor"));
    p.connect(
        &height_src.from_node,
        &height_src.from_port,
        "ch_height",
        "in",
    );
    p.connect(&rough_src.from_node, &rough_src.from_port, "ch_rough", "in");
    let base_src = p
        .connections
        .iter()
        .find(|c| c.to_node == "material" && c.to_port == "base_color")
        .cloned()
        .unwrap();
    p.connect(&base_src.from_node, &base_src.from_port, "ch_base", "in");
    let ev = evaluate(&p, Some(64)).unwrap();
    assert_eq!(ev.channels.len(), CHANNEL_NAMES.len());
    assert_eq!(
        ev.channels
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        CHANNEL_NAMES.to_vec()
    );
    let height = ev.channels.iter().find(|c| c.name == "height").unwrap();
    assert_eq!(height.source, "channel node 'ch_height'");
    assert!(height.explicit);
    let rough = ev.channels.iter().find(|c| c.name == "roughness").unwrap();
    assert_eq!(rough.source, "channel node 'ch_rough'");
    let base = ev.channels.iter().find(|c| c.name == "basecolor").unwrap();
    assert_eq!(base.source, "channel node 'ch_base'");
    let normal = ev.channels.iter().find(|c| c.name == "normal").unwrap();
    assert_eq!(normal.source, "generated from height");
    assert!(!normal.explicit);
    assert_eq!(ev.material.height.width, 64);
    // The generated normal is not flat for the brick height source.
    assert!(ev
        .material
        .normal
        .rgba_data()
        .iter()
        .any(|px| (px[0] - 0.5).abs() > 0.005 || (px[1] - 0.5).abs() > 0.005));
}

#[test]
fn channel_set_exports_separate_files_or_packed_archive() {
    let mut p = load_preset("engine_trim").expect("engine_trim preset");
    p.resolution = 64;
    let ev = evaluate(&p, Some(64)).unwrap();
    let dir = std::env::temp_dir().join(format!("glaze-v160-channels-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let loose = export_channel_set(
        &ev.material,
        "Engine Trim",
        &dir.join("loose"),
        false,
        8,
        NormalConvention::OpenGl,
    )
    .unwrap();
    assert_eq!(loose.files.len(), 7);
    for name in [
        "basecolor.png",
        "roughness.png",
        "metallic.png",
        "height.png",
        "normal.png",
        "ao.png",
        "orm.png",
        "channels.json",
    ] {
        assert!(dir.join("loose").join(name).is_file(), "missing {name}");
    }
    let manifest: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(dir.join("loose").join("channels.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(manifest["format"], "glaze-channels");
    assert_eq!(manifest["resolution"], 64);
    assert_eq!(manifest["channels"].as_array().unwrap().len(), 7);

    let packed = export_channel_set(
        &ev.material,
        "Engine Trim",
        &dir.join("packed"),
        true,
        16,
        NormalConvention::OpenGl,
    )
    .unwrap();
    let archive = packed.archive.expect("archive name");
    assert_eq!(archive, "Engine_Trim_channels.zip");
    let bytes = std::fs::read(dir.join("packed").join(&archive)).unwrap();
    assert_eq!(&bytes[..4], b"PK\x03\x04");
    let entries = bytes.windows(4).filter(|w| *w == b"PK\x03\x04").count();
    assert_eq!(entries, 8, "7 channel PNGs plus channels.json");
    assert!(!dir.join("packed").join("basecolor.png").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn engine_presets_write_base_normal_orm_with_engine_conventions() {
    let mut p = load_preset("engine_trim").expect("engine_trim preset");
    p.resolution = 64;
    let ev = evaluate(&p, Some(64)).unwrap();
    let dir = std::env::temp_dir().join(format!("glaze-v160-presets-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let unity = export_preset(
        &ev.material,
        "Engine Trim",
        ExportPreset::Unity,
        &dir.join("unity"),
    )
    .unwrap();
    let unreal = export_preset(
        &ev.material,
        "Engine Trim",
        ExportPreset::Unreal,
        &dir.join("unreal"),
    )
    .unwrap();
    let gltf = export_preset(
        &ev.material,
        "Engine Trim",
        ExportPreset::Gltf,
        &dir.join("gltf"),
    )
    .unwrap();
    for name in [
        "T_Engine_Trim_BaseColor.png",
        "T_Engine_Trim_Normal.png",
        "T_Engine_Trim_MetallicSmoothness.png",
        "T_Engine_Trim_AO.png",
    ] {
        assert!(
            dir.join("unity").join(name).is_file(),
            "unity missing {name}"
        );
    }
    for name in [
        "T_Engine_Trim_BC.png",
        "T_Engine_Trim_N.png",
        "T_Engine_Trim_ORM.png",
    ] {
        assert!(
            dir.join("unreal").join(name).is_file(),
            "unreal missing {name}"
        );
    }
    for name in [
        "Engine_Trim_baseColor.png",
        "Engine_Trim_normal.png",
        "Engine_Trim_orm.png",
    ] {
        assert!(dir.join("gltf").join(name).is_file(), "gltf missing {name}");
    }
    assert_eq!(unity.normal_convention, NormalConvention::OpenGl);
    assert_eq!(unreal.normal_convention, NormalConvention::DirectX);
    assert_eq!(gltf.normal_convention, NormalConvention::OpenGl);
    assert_eq!(unity.files.len(), 4);
    assert_eq!(unity.files[2].role, "metallic_smoothness");
    assert_eq!(
        unity.files[2].channels,
        "R=metallic,G=AO,B=detail,A=smoothness"
    );
    assert_eq!(unity.files[0].color_space, "srgb");
    assert_eq!(unity.files[1].color_space, "linear");
    assert!(dir.join("unity").join("preset.json").is_file());
    assert!(unity.notes.contains("Unity"));
    assert!(unity.notes.contains("MetallicSmoothness"));

    // DirectX normal is the OpenGL normal with green inverted; glTF matches Unity.
    let gl_normal = normal_for_convention(&ev.material, NormalConvention::OpenGl);
    let dx_normal = normal_for_convention(&ev.material, NormalConvention::DirectX);
    for (gl, dx) in gl_normal
        .rgba_data()
        .iter()
        .zip(dx_normal.rgba_data().iter())
    {
        assert!((gl[0] - dx[0]).abs() < 1e-6);
        assert!((gl[1] + dx[1] - 1.0).abs() < 1e-6);
        assert!((gl[2] - dx[2]).abs() < 1e-6);
    }
    // ORM really packs AO, roughness and metallic in that order.
    for (orm, (ao, (rough, metal))) in ev.material.orm.rgba_data().iter().zip(
        ev.material.ao.gray_data().iter().zip(
            ev.material
                .roughness
                .gray_data()
                .iter()
                .zip(ev.material.metallic.gray_data().iter()),
        ),
    ) {
        assert!((orm[0] - ao).abs() < 1e-6);
        assert!((orm[1] - rough).abs() < 1e-6);
        assert!((orm[2] - metal).abs() < 1e-6);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
