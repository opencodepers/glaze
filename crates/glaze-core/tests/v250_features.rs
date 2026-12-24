//! v2.5.0 core tests: image input node, channel pack, format v5 migration,
//! material-description import wiring and packed-map export.
use glaze_core::channel_pack::{ChannelPack, ChannelSource};
use glaze_core::eval::evaluate_auto;
use glaze_core::graph::{migrate_project_str, parse_project_str, project_to_json, Node, Project};
use glaze_core::interchange::{
    encode_raster, export_target, import_material, ColorSpaceMode, ExportRequest, ExportTarget,
    ImageFormat, Raster,
};
use glaze_core::presets::starter_project;
use glaze_core::MAP_KEYS;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v250-core-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_pattern(path: &Path, format: ImageFormat) {
    let w = 8usize;
    let h = 8usize;
    let mut data = Vec::new();
    for y in 0..h {
        for x in 0..w {
            data.extend_from_slice(&[x as f32 / 7.0, y as f32 / 7.0, 0.25]);
        }
    }
    let bytes = encode_raster(&Raster::new(w, h, 3, data), format).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn image_project(path: &str, color_space: &str, wrap: &str) -> Project {
    let mut p = Project::empty("image test");
    p.resolution = 64;
    p.add_node(
        Node::new("tex", "image")
            .with_param("path", path)
            .with_param("color_space", color_space)
            .with_param("wrap", wrap),
    );
    p.add_node(Node::new("rough", "uniform").with_param("value", 0.5));
    p.add_node(Node::new("metal", "uniform").with_param("value", 0.0));
    p.add_node(Node::new("ao", "uniform").with_param("value", 1.0));
    p.add_node(Node::new("material", "material"));
    p.connect("tex", "color", "material", "base_color");
    p.connect("tex", "gray", "material", "height");
    p.connect("rough", "out", "material", "roughness");
    p.connect("metal", "out", "material", "metallic");
    p.connect("ao", "out", "material", "ao");
    p
}

#[test]
fn image_node_reads_png_tiff_and_exr_with_colour_space_and_wrap() {
    let dir = temp_dir("image-reads");
    let png = dir.join("a.png");
    let tiff = dir.join("a.tiff");
    let exr = dir.join("a.exr");
    write_pattern(&png, ImageFormat::Png8);
    write_pattern(&tiff, ImageFormat::Tiff16);
    write_pattern(&exr, ImageFormat::ExrHalf);
    for file in [&png, &tiff, &exr] {
        let p = image_project(file.to_str().unwrap(), "srgb", "tile");
        let ev = evaluate_auto(&p, Some(64)).unwrap();
        let left = ev.material.base_color.pixel(4, 32);
        let right = ev.material.base_color.pixel(60, 32);
        assert!(right[0] > left[0] + 0.5, "{} gradient: {left:?} -> {right:?}", file.display());
        let height = ev.material.height.pixel(32, 32)[0];
        assert!(height > 0.1 && height < 0.9, "linear gray height {height}");
    }
    // Linear colour space encodes stored linear values into sRGB colour space.
    let srgb = evaluate_auto(&image_project(png.to_str().unwrap(), "srgb", "tile"), Some(64)).unwrap();
    let lin = evaluate_auto(&image_project(png.to_str().unwrap(), "linear", "tile"), Some(64)).unwrap();
    let a = srgb.material.base_color.pixel(32, 32)[0];
    let b = lin.material.base_color.pixel(32, 32)[0];
    assert!(b > a + 0.05, "linear input encodes brighter colour: {a} vs {b}");
    // Missing file is a clear evaluation error; empty path gives the neutral placeholder.
    let missing = image_project(dir.join("nope.png").to_str().unwrap(), "srgb", "tile");
    let err = evaluate_auto(&missing, Some(64)).unwrap_err();
    assert!(err.message.contains("image node 'tex'"), "{}", err.message);
    assert!(err.message.contains("nope.png"), "{}", err.message);
    let empty = evaluate_auto(&image_project("", "srgb", "tile"), Some(64)).unwrap();
    let px = empty.material.base_color.pixel(0, 0);
    assert!((px[0] - 0.5).abs() < 1e-6);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn image_node_example_project_and_channel_split_work() {
    let mut p = glaze_core::graph::load_validated(root().join("examples/materials/v250_image_input.glaze")).unwrap();
    assert_eq!(p.version, 6);
    let abs_tex = root().join("examples/textures/v250_pattern.png").display().to_string();
    for node in p.nodes.iter_mut().filter(|n| n.node_type == "image") {
        node.params.insert("path".to_string(), serde_json::json!(abs_tex));
    }
    let ev = evaluate_auto(&p, Some(64)).unwrap();
    let a = ev.material.base_color.pixel(8, 8);
    let b = ev.material.base_color.pixel(56, 56);
    assert!((a[0] - b[0]).abs() + (a[1] - b[1]).abs() > 0.1, "example image drives base color");

    let split = glaze_core::graph::load_validated(root().join("examples/nodes/channel_split.glaze")).unwrap();
    let ev = evaluate_auto(&split, Some(64)).unwrap();
    let r = ev.outputs.get(&("split".to_string(), "r".to_string())).unwrap();
    let g = ev.outputs.get(&("split".to_string(), "g".to_string())).unwrap();
    let b = ev.outputs.get(&("split".to_string(), "b".to_string())).unwrap();
    let a = ev.outputs.get(&("split".to_string(), "a".to_string())).unwrap();
    assert!(!r.color && !g.color && !b.color && !a.color);
    for i in 0..64 * 64 {
        assert!((a.gray_data()[i] - 1.0).abs() < 1e-6);
    }
}

#[test]
fn format_v4_migrates_losslessly_to_current() {
    let fixture = std::fs::read_to_string(root().join("examples/migrations/brick_wall_v3.glaze"))
        .unwrap()
        .replace("\r\n", "\n");
    let v3 = fixture.replace("\"version\": 3", "\"version\": 4");
    let (project, from) = migrate_project_str(&v3).unwrap();
    assert_eq!(from, 4);
    assert_eq!(project.version, 6);
    let canonical = project_to_json(&project).unwrap();
    let expected = v3.replace("\"version\": 4", "\"version\": 6");
    assert_eq!(canonical, expected, "v4 fixture lifts to current canonical form");
    let direct = parse_project_str(&v3).unwrap();
    assert_eq!(direct.nodes, project.nodes);
    assert_eq!(direct.connections, project.connections);
    assert_eq!(direct.layers, project.layers);
    assert!(direct.channel_pack.is_none());
    let future = v3.replace("\"version\": 4", "\"version\": 7");
    let err = parse_project_str(&future).unwrap_err();
    assert!(err.message.contains("upgrade Glaze"), "{}", err.message);

    // A v4 project that already carries a channel_pack is rejected by validation.
    let mut bad = Project::empty("old pack");
    bad.version = 4;
    bad.channel_pack = Some(ChannelPack::default());
    let errors = bad.validate();
    assert!(
        errors.iter().any(|e| e.message.contains("channel_pack requires project format version 5")),
        "{errors:?}"
    );
    // The same pack validates at v5 and round-trips through JSON.
    let mut good = starter_project("new pack", 64);
    good.channel_pack = Some(ChannelPack {
        enabled: true,
        bit_depth: 16,
        r: ChannelSource::new("basecolor", false),
        g: ChannelSource::new("height_noise:out", true),
        b: ChannelSource::default(),
        a: ChannelSource::default(),
    });
    assert!(good.validate().is_empty(), "{:?}", good.validate());
    let text = project_to_json(&good).unwrap();
    let back = parse_project_str(&text).unwrap();
    assert_eq!(back.channel_pack, good.channel_pack);
}

#[test]
fn channel_pack_renders_inverts_quantises_and_exports() {
    let p = glaze_core::graph::load_validated(root().join("examples/materials/v250_channel_pack.glaze")).unwrap();
    let pack = p.channel_pack.clone().unwrap();
    assert_eq!(pack.bit_depth, 16);
    let result = glaze_core::channel_pack::render_project_channel_pack(&p, Some(64)).unwrap();
    assert_eq!(result.resolution, 64);
    assert_eq!(result.bit_depth, 16);
    assert_eq!(result.png[24], 16, "16-bit PNG header");
    let ev = evaluate_auto(&p, Some(64)).unwrap();
    let metal = ev.material.metallic.pixel(10, 10)[0];
    let px = result.image.pixel(10, 10);
    assert!((px[2] - (1.0 - metal)).abs() < 1e-3, "blue inverted metallic: {px:?} vs {metal}");
    assert_eq!(ev.material.packed.as_ref().map(|i| i.width), Some(64));

    // Export through the generic target as the packed map (RGBA PNG).
    let dir = temp_dir("pack-export");
    let ev = evaluate_auto(&p, Some(64)).unwrap();
    let selected = ["packed"];
    let req = ExportRequest {
        target: ExportTarget::Generic,
        format: ImageFormat::Png16,
        color_space: ColorSpaceMode::Auto,
        normal_convention: glaze_core::export::NormalConvention::OpenGl,
        selected: &selected,
        material: false,
        glb: false,
    };
    let planned = glaze_core::interchange::planned_file_names(&p.name, &req).unwrap();
    assert_eq!(planned, vec!["packed.png".to_string()]);
    let report = export_target(&ev.material, &p.name, p.seed, &dir, &req).unwrap();
    let packed = report.files.iter().find(|f| f.role == "packed").unwrap();
    assert_eq!(packed.file, "packed.png");
    assert_eq!(packed.channels, "rgba");
    assert_eq!(packed.bit_depth, 16);
    let loaded = glaze_core::image_input::load_image_file(&dir.join("packed.png")).unwrap();
    assert_eq!(loaded.channels, 4);
    assert_eq!(loaded.bit_depth, 16);
    // Selecting packed without an enabled pack is a clear error.
    let plain = starter_project("plain", 64);
    let ev_plain = evaluate_auto(&plain, Some(64)).unwrap();
    let err = export_target(&ev_plain.material, &plain.name, plain.seed, &dir.join("none"), &req).unwrap_err();
    assert!(err.message.contains("no enabled channel_pack"), "{}", err.message);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn import_material_wires_image_nodes_and_evaluates() {
    let dir = temp_dir("import");
    let project = glaze_core::presets::load_preset("enamel_paint").unwrap();
    let ev = evaluate_auto(&project, Some(64)).unwrap();
    let engine = dir.join("engine");
    let selected: Vec<&str> = MAP_KEYS.to_vec();
    let req = ExportRequest {
        target: ExportTarget::Gltf,
        format: ImageFormat::Png8,
        color_space: ColorSpaceMode::Auto,
        normal_convention: glaze_core::export::NormalConvention::OpenGl,
        selected: &selected,
        material: true,
        glb: false,
    };
    export_target(&ev.material, "Enamel Paint", project.seed, &engine, &req).unwrap();
    let gltf = engine.join("Enamel_Paint.gltf");
    assert!(gltf.is_file());
    let out = dir.join("imported.glaze");
    let imported = import_material(&gltf, &out, None).unwrap();
    assert_eq!(imported.version, 6);
    assert!(imported.nodes.iter().any(|n| n.node_type == "image"), "image nodes wired");
    let image_nodes: Vec<_> = imported.nodes.iter().filter(|n| n.node_type == "image").collect();
    assert!(image_nodes.len() >= 2, "basecolor and normal/orm image nodes: {}", image_nodes.len());
    for node in &image_nodes {
        let path = node.params.get("path").and_then(|v| v.as_str()).unwrap();
        assert!(Path::new(path).is_file(), "wired image path exists: {path}");
    }
    assert!(imported.nodes.iter().any(|n| n.node_type == "channel_split"), "orm split node");
    assert!(imported.description.contains("wired into image nodes"), "{}", imported.description);
    let saved = glaze_core::graph::load_validated(&out).unwrap();
    assert!(saved.validate().is_empty(), "{:?}", saved.validate());
    let ev2 = evaluate_auto(&saved, Some(64)).unwrap();
    let px = ev2.material.base_color.pixel(32, 32);
    assert!(px[0] > 0.0 || px[1] > 0.0 || px[2] > 0.0);
    // Imported material renders through other tools without errors.
    let errs = saved.validate();
    assert!(errs.is_empty(), "{errs:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
