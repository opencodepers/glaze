//! v2.6.0 core tests: plugin pack registry, deterministic pack export/import,
//! strict pack validation, image node portability with per-run decode cache and
//! byte-identical layer flatten proof through saved files.
use glaze_core::eval::{evaluate, evaluate_auto, evaluate_with_image_stats, MAP_KEYS};
use glaze_core::export::encode_png;
use glaze_core::graph::{
    load_project, migrate_project_str, project_to_json, save_project, Node, Project,
};
use glaze_core::image_input::{load_image_file, relativize_image_path, resolve_image_path};
use glaze_core::interchange::{encode_raster, ImageFormat, Raster};
use glaze_core::layers::{add_starter_layer, flatten_layer_stack, LayerPatch};
use glaze_core::packs::{
    export_installed_pack, install_pack, list_packs, pack_registry, set_pack_enabled,
    PackRegistry,
};
use glaze_core::presets::load_preset;
use serde_json::Value;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v260-core-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let src = entry.path();
        let dst = to.join(entry.file_name());
        if src.is_dir() {
            copy_dir(&src, &dst);
        } else {
            std::fs::copy(&src, &dst).unwrap();
        }
    }
}

fn write_pattern(path: &Path) {
    let w = 8usize;
    let h = 8usize;
    let mut data = Vec::new();
    for y in 0..h {
        for x in 0..w {
            data.extend_from_slice(&[x as f32 / 7.0, y as f32 / 7.0, 0.25]);
        }
    }
    let bytes = encode_raster(&Raster::new(w, h, 3, data), ImageFormat::Png8).unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn image_project(paths: &[(&str, &str, &str, &str)]) -> Project {
    // (node id, image path, material input port, source output port)
    let mut p = Project::empty("image portability test");
    p.resolution = 64;
    for (id, path, _, _) in paths {
        p.add_node(
            Node::new(*id, "image")
                .with_param("path", *path)
                .with_param("color_space", "srgb")
                .with_param("wrap", "tile"),
        );
    }
    p.add_node(Node::new("rough", "uniform").with_param("value", 0.5));
    p.add_node(Node::new("metal", "uniform").with_param("value", 0.0));
    p.add_node(Node::new("ao", "uniform").with_param("value", 1.0));
    p.add_node(Node::new("material", "material"));
    let mut has_height = false;
    for (id, _, port, source) in paths {
        p.connect(id, source, "material", port);
        if *port == "height" {
            has_height = true;
        }
    }
    if !has_height {
        p.connect(paths[0].0, "gray", "material", "height");
    }
    p.connect("rough", "out", "material", "roughness");
    p.connect("metal", "out", "material", "metallic");
    p.connect("ao", "out", "material", "ao");
    p
}

fn assert_same_maps(a: &Project, b: &Project, size: usize, label: &str) {
    let ea = evaluate(a, Some(size)).unwrap();
    let eb = evaluate(b, Some(size)).unwrap();
    for key in MAP_KEYS {
        let ma = ea.material.map(key).unwrap();
        let mb = eb.material.map(key).unwrap();
        assert_eq!(ma, mb, "{label}: map '{key}' differs");
        let rgb_only = key == "basecolor";
        assert_eq!(
            encode_png(ma, 8, rgb_only).unwrap(),
            encode_png(mb, 8, rgb_only).unwrap(),
            "{label}: encoded PNG for '{key}' differs"
        );
    }
}

// ---------------------------------------------------------------------------
// 1. Plugin packs and registry
// ---------------------------------------------------------------------------

#[test]
fn plugin_pack_registry_reports_source_version_and_skip_reasons() {
    let lib = temp_dir("registry");
    let studio = root().join("examples/packs/studio");
    let installed = install_pack(&studio, &lib).unwrap();
    assert_eq!(installed.id, "studio");
    assert_eq!(installed.version, "1.0.0");
    let canonical = std::fs::canonicalize(&studio).unwrap().display().to_string();
    assert_eq!(installed.source, canonical);
    assert_eq!(installed.plugins.len(), 1);

    let reg: PackRegistry = pack_registry(&lib).unwrap();
    assert_eq!(reg.pack_count, 1);
    let entry = &reg.packs[0];
    assert_eq!(entry.id, "studio");
    assert_eq!(entry.version, "1.0.0");
    assert_eq!(entry.source, canonical);
    assert!(entry.enabled);
    assert!(entry.plugins[0].loaded);
    assert_eq!(entry.plugins[0].id, "studio_tiles");
    assert_eq!(entry.plugins[0].nodes, vec!["plugin_studio_tiles".to_string()]);
    assert!(entry.plugins[0].skip_reason.is_none());
    assert!(reg.skipped.is_empty());

    // A disabled pack stays installed and listed; its plugin spec is reported
    // with a clear skip reason instead of being silently dropped.
    set_pack_enabled(&lib, "studio", false).unwrap();
    let reg = pack_registry(&lib).unwrap();
    let entry = &reg.packs[0];
    assert!(!entry.enabled);
    assert!(!entry.plugins[0].loaded);
    let reason = entry.plugins[0].skip_reason.as_deref().unwrap();
    assert!(reason.contains("disabled"), "skip reason: {reason}");
    assert_eq!(reg.skipped.len(), 1);
    assert_eq!(reg.skipped[0].pack, "studio");
    assert_eq!(reg.skipped[0].plugin, "studio_tiles");
    assert_eq!(reg.skipped[0].reason, reason);

    // Re-enabling restores the plugin to the registry.
    set_pack_enabled(&lib, "studio", true).unwrap();
    let reg = pack_registry(&lib).unwrap();
    assert!(reg.packs[0].plugins[0].loaded);
    assert!(reg.skipped.is_empty());

    // Bundled installs record source `bundled` and the bundled pack version.
    let lib2 = temp_dir("registry-bundled");
    let starter = glaze_core::packs::install_bundled_pack(&lib2).unwrap();
    assert_eq!(starter.source, "bundled");
    assert_eq!(starter.version, "1.0.0");
    let reg = pack_registry(&lib2).unwrap();
    assert_eq!(reg.packs[0].source, "bundled");
    assert_eq!(reg.packs[0].version, "1.0.0");
    assert!(reg.packs[0].plugins[0].loaded);
}

#[test]
fn pack_export_is_deterministic_and_reimports_on_another_library() {
    let lib = temp_dir("export-lib");
    let studio = root().join("examples/packs/studio");
    install_pack(&studio, &lib).unwrap();
    let out1 = temp_dir("export-a").join("studio-pack");
    let out2 = temp_dir("export-b").join("studio-pack");
    let r1 = export_installed_pack(&lib, "studio", &out1).unwrap();
    let r2 = export_installed_pack(&lib, "studio", &out2).unwrap();
    assert!(r1.valid);
    assert_eq!(r1.files, r2.files);
    assert_eq!(r1.total_bytes, r2.total_bytes);
    assert_eq!(r1.manifest_bytes, r2.manifest_bytes);
    assert_eq!(r1.version, "1.0.0");
    assert_eq!(r1.files.last().unwrap(), "pack.json");
    let mut sorted = r1.files[..r1.files.len() - 1].to_vec();
    let before = sorted.clone();
    sorted.sort();
    assert_eq!(before, sorted, "data files are written in sorted order");
    for rel in &r1.files {
        let a = std::fs::read(out1.join(rel)).unwrap();
        let b = std::fs::read(out2.join(rel)).unwrap();
        assert_eq!(a, b, "exported file '{rel}' differs between runs");
    }
    // Exported manifest entries are sorted by id.
    let manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(out1.join("pack.json")).unwrap()).unwrap();
    for key in ["materials", "groups", "node_presets", "plugins"] {
        if let Some(arr) = manifest[key].as_array() {
            let ids: Vec<&str> = arr.iter().map(|e| e["id"].as_str().unwrap()).collect();
            let mut sorted = ids.clone();
            sorted.sort();
            assert_eq!(ids, sorted, "{key} entries must be sorted by id");
        }
    }
    // Exporting into a folder that already has pack.json is refused.
    assert!(export_installed_pack(&lib, "studio", &out1).is_err());

    // Import the exported folder into a fresh library: same content, source is
    // the exported folder, plugin loads again.
    let lib2 = temp_dir("export-import");
    let imported = install_pack(&out1, &lib2).unwrap();
    assert_eq!(imported.id, "studio");
    assert_eq!(imported.version, "1.0.0");
    assert_eq!(imported.source, std::fs::canonicalize(&out1).unwrap().display().to_string());
    let reg = pack_registry(&lib2).unwrap();
    assert!(reg.packs[0].plugins[0].loaded);
    assert_eq!(reg.packs[0].plugins[0].nodes, vec!["plugin_studio_tiles".to_string()]);
    // Exported files resolve to the same bytes as the original pack.
    for file in ["materials/brushed_steel.glaze", "plugins/studio_tiles.json"] {
        assert_eq!(
            std::fs::read(out1.join(file)).unwrap(),
            std::fs::read(studio.join(file)).unwrap(),
            "exported '{file}' differs from the source pack"
        );
    }
}

fn expect_install_error(pack: &Path, lib: &Path, needle: &str) {
    let err = install_pack(pack, lib).unwrap_err();
    let text = format!("{} {}", err.message, err.subject.clone().unwrap_or_default());
    assert!(
        text.to_lowercase().contains(&needle.to_lowercase()),
        "expected error to mention '{needle}', got: {text}"
    );
}

#[test]
fn pack_install_rejects_unknown_fields_bad_ranges_duplicates_and_shadowing() {
    let studio = root().join("examples/packs/studio");
    let lib = temp_dir("reject-lib");

    // Unknown field in pack.json.
    let bad = temp_dir("bad-unknown");
    copy_dir(&studio, &bad);
    let manifest_path = bad.join("pack.json");
    let mut manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
    manifest["bogus"] = Value::String("nope".to_string());
    std::fs::write(&manifest_path, serde_json::to_string_pretty(&manifest).unwrap()).unwrap();
    expect_install_error(&bad, &lib, "unknown field");

    // Unknown field in a plugin spec.
    let bad = temp_dir("bad-plugin-unknown");
    copy_dir(&studio, &bad);
    let spec_path = bad.join("plugins/studio_tiles.json");
    let mut spec: Value =
        serde_json::from_str(&std::fs::read_to_string(&spec_path).unwrap()).unwrap();
    spec["extra_field"] = Value::Bool(true);
    std::fs::write(&spec_path, serde_json::to_string_pretty(&spec).unwrap()).unwrap();
    expect_install_error(&bad, &lib, "unknown spec field");

    // Bad parameter range in a plugin spec (min > max).
    let bad = temp_dir("bad-range");
    copy_dir(&studio, &bad);
    let spec_path = bad.join("plugins/studio_tiles.json");
    let text = std::fs::read_to_string(&spec_path).unwrap();
    let broken = text.replacen("\"min\": 0.0,\n          \"max\": 0.3", "\"min\": 0.9,\n          \"max\": 0.3", 1);
    assert_ne!(text, broken, "fixture range must change");
    std::fs::write(&spec_path, broken).unwrap();
    expect_install_error(&bad, &lib, "invalid range");

    // Duplicate plugin id in the pack manifest.
    let bad = temp_dir("bad-duplicate");
    copy_dir(&studio, &bad);
    let manifest_path = bad.join("pack.json");
    let mut manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
    let dup = manifest["plugins"][0].clone();
    manifest["plugins"].as_array_mut().unwrap().push(dup);
    std::fs::write(&manifest_path, serde_json::to_string_pretty(&manifest).unwrap()).unwrap();
    expect_install_error(&bad, &lib, "duplicate");

    // Built-in node shadowing in a plugin spec.
    let bad = temp_dir("bad-shadow");
    copy_dir(&studio, &bad);
    let spec_path = bad.join("plugins/studio_tiles.json");
    let text = std::fs::read_to_string(&spec_path).unwrap();
    let broken = text.replacen(
        "\"id\": \"plugin_studio_tiles\"",
        "\"id\": \"fbm\"",
        1,
    );
    assert_ne!(text, broken, "fixture node id must change");
    std::fs::write(&spec_path, broken).unwrap();
    expect_install_error(&bad, &lib, "cannot shadow built-in");
}

// ---------------------------------------------------------------------------
// 2. Image node portability and decode cache
// ---------------------------------------------------------------------------

#[test]
fn image_paths_resolve_relative_to_project_file_and_survive_folder_move() {
    let dir = temp_dir("img-relative");
    let png = dir.join("images/tex.png");
    write_pattern(&png);
    let abs = png.to_str().unwrap().to_string();
    assert_eq!(
        relativize_image_path(&dir.join("scene.glaze"), &abs).as_deref(),
        Some("images/tex.png")
    );

    // Save a project that has an absolute image path inside the project folder:
    // the saved JSON rewrites it to a relative path.
    let abs_project = image_project(&[("tex", &abs, "base_color", "color")]);
    let project_path = dir.join("scene.glaze");
    save_project(&project_path, &abs_project).unwrap();
    let text = std::fs::read_to_string(&project_path).unwrap();
    assert!(
        text.contains("\"images/tex.png\""),
        "saved project must keep the image path relative: {text}"
    );
    assert!(!text.contains(&abs), "absolute path must not remain in the saved file");

    // Loading records the project folder and renders byte-identical maps to the
    // absolute-path project.
    let loaded = load_project(&project_path).unwrap();
    assert_eq!(loaded.base_dir.as_deref(), Some(dir.as_path()));
    assert_same_maps(&abs_project, &loaded, 64, "relative vs absolute");

    // Move the whole folder: the relative path still resolves inside the new place.
    let moved = temp_dir("img-moved").join("moved-project");
    copy_dir(&dir, &moved);
    let moved_project = load_project(&moved.join("scene.glaze")).unwrap();
    // Run from the workspace root so the cwd fallback cannot mask a failure: the
    // relative image resolves against the moved project folder.
    assert_same_maps(&abs_project, &moved_project, 64, "moved folder");

    // Resolution order: project folder first, then cwd fallback.
    let resolved = resolve_image_path(Some(&dir), "images/tex.png");
    assert_eq!(resolved, dir.join("images/tex.png"));
    let fallback = resolve_image_path(Some(&dir), "examples/textures/v250_pattern.png");
    if Path::new("examples/textures/v250_pattern.png").is_file() {
        assert_eq!(fallback, PathBuf::from("examples/textures/v250_pattern.png"));
    }
}

#[test]
fn absolute_paths_outside_project_folder_stay_absolute_and_are_lossless() {
    let dir = temp_dir("img-outside");
    let other = temp_dir("img-other");
    let png = other.join("tex.png");
    write_pattern(&png);
    let abs = png.to_str().unwrap().to_string();
    assert!(relativize_image_path(&dir.join("scene.glaze"), &abs).is_none());
    let project = image_project(&[("tex", &abs, "base_color", "color")]);
    let path = dir.join("scene.glaze");
    save_project(&path, &project).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let saved: serde_json::Value = serde_json::from_str(&text).unwrap();
    let node = saved["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "tex")
        .unwrap();
    assert_eq!(
        node["params"]["path"].as_str(),
        Some(abs.as_str()),
        "outside path must stay absolute: {text}"
    );
    let loaded = load_project(&path).unwrap();
    assert_same_maps(&project, &loaded, 64, "outside absolute path");
}

#[test]
fn migrate_rewrites_absolute_image_paths_losslessly() {
    let dir = temp_dir("img-migrate");
    let png = dir.join("images/tex.png");
    write_pattern(&png);
    let abs = png.to_str().unwrap().to_string();
    let project = image_project(&[("tex", &abs, "base_color", "color")]);
    let old_text = project_to_json(&project).unwrap();
    let old_json: serde_json::Value = serde_json::from_str(&old_text).unwrap();
    assert_eq!(old_json["nodes"][0]["params"]["path"].as_str(), Some(abs.as_str()));
    assert_eq!(old_json["version"], 6);
    let old_text = old_text.replacen("\"version\": 6", "\"version\": 5", 1);
    // Migration in memory keeps the project valid and unchanged in output.
    let (migrated, from) = migrate_project_str(&old_text).unwrap();
    assert_eq!(from, 5);
    assert_eq!(migrated.nodes.len(), project.nodes.len());
    assert_same_maps(&project, &migrated, 64, "migration in memory");
    // Saving the migrated copy next to the images writes relative paths and the
    // reloaded project renders byte-identical maps.
    let out = dir.join("migrated.glaze");
    save_project(&out, &migrated).unwrap();
    let saved = std::fs::read_to_string(&out).unwrap();
    assert!(saved.contains("\"images/tex.png\""), "migrated save: {saved}");
    let reloaded = load_project(&out).unwrap();
    assert_same_maps(&project, &reloaded, 64, "migration round trip");
}

#[test]
fn missing_image_file_error_names_node_and_both_paths() {
    let dir = temp_dir("img-missing");
    let mut project = image_project(&[("tex_missing", "images/not_here.png", "base_color", "color")]);
    project.base_dir = Some(dir.clone());
    let err = evaluate_auto(&project, Some(64)).unwrap_err();
    let msg = err.message.clone();
    assert!(msg.contains("image node 'tex_missing'"), "message: {msg}");
    assert!(msg.contains("images/not_here.png"), "message: {msg}");
    assert!(msg.contains("missing image file"), "message: {msg}");
    let resolved = dir.join("images/not_here.png").display().to_string();
    assert!(msg.contains(&resolved), "message must name resolved path: {msg}");
    assert_eq!(err.node.as_deref(), Some("tex_missing"));
    assert_eq!(err.param.as_deref(), Some("path"));
}

#[test]
fn image_decode_cache_reuses_one_decode_across_nodes_in_one_run() {
    let dir = temp_dir("img-cache");
    let png = dir.join("tex.png");
    write_pattern(&png);
    let abs = png.to_str().unwrap().to_string();
    // Three image nodes read the same file in one evaluation run.
    let mut project = Project::empty("image cache");
    project.resolution = 64;
    project.add_node(
        Node::new("tex_a", "image")
            .with_param("path", abs.as_str())
            .with_param("color_space", "srgb")
            .with_param("wrap", "tile"),
    );
    project.add_node(
        Node::new("tex_b", "image")
            .with_param("path", abs.as_str())
            .with_param("color_space", "srgb")
            .with_param("wrap", "tile"),
    );
    project.add_node(
        Node::new("tex_c", "image")
            .with_param("path", abs.as_str())
            .with_param("color_space", "srgb")
            .with_param("wrap", "tile"),
    );
    project.add_node(Node::new("metal", "uniform").with_param("value", 0.0));
    project.add_node(Node::new("material", "material"));
    project.connect("tex_a", "color", "material", "base_color");
    project.connect("tex_b", "gray", "material", "height");
    project.connect("tex_c", "alpha", "material", "roughness");
    project.connect("metal", "out", "material", "metallic");
    project.connect("tex_c", "alpha", "material", "ao");
    let (ev, decodes, hits) = evaluate_with_image_stats(&project, Some(64)).unwrap();
    assert_eq!(decodes, 1, "the image file decodes once per evaluation run");
    assert_eq!(hits, 2, "the other two nodes reuse the decoded image");
    assert_ne!(
        ev.material.height.pixel(16, 32)[0],
        ev.material.height.pixel(48, 32)[0],
        "cached image is resampled into the height map"
    );
    // The decoded cache does not change results: one node reading the same file
    // produces the same maps.
    let single = image_project(&[("tex_a", &abs, "base_color", "color")]);
    let ev_single = evaluate(&single, Some(64)).unwrap();
    assert_eq!(
        encode_png(&ev.material.base_color, 8, true).unwrap(),
        encode_png(&ev_single.material.base_color, 8, true).unwrap()
    );
    // A second evaluation run decodes once again (the cache is per run).
    let (_, decodes2, hits2) = evaluate_with_image_stats(&project, Some(64)).unwrap();
    assert_eq!((decodes2, hits2), (1, 2));
    // load_image_file itself is unaffected.
    assert_eq!(load_image_file(&png).unwrap().width, 8);
}

#[test]
fn baked_material_stack_resolves_image_nodes_against_project_folder() {
    let dir = temp_dir("img-baked");
    let png = dir.join("images/tex.png");
    write_pattern(&png);
    let inner = image_project(&[("tex", "images/tex.png", "base_color", "color")]);
    let mut project = Project::empty("baked image stack");
    project.resolution = 64;
    project.add_node(
        Node::new("baked", "baked_material").with_param("stack", project_to_json(&inner).unwrap()),
    );
    let path = dir.join("baked.glaze");
    save_project(&path, &project).unwrap();
    let loaded = load_project(&path).unwrap();
    let (ev, decodes, _hits) = evaluate_with_image_stats(&loaded, Some(64)).unwrap();
    assert_eq!(decodes, 1);
    let direct = image_project(&[("tex", png.to_str().unwrap(), "base_color", "color")]);
    let ev_direct = evaluate(&direct, Some(64)).unwrap();
    assert_eq!(
        encode_png(&ev.material.base_color, 8, true).unwrap(),
        encode_png(&ev_direct.material.base_color, 8, true).unwrap()
    );
}

// ---------------------------------------------------------------------------
// 3. Layer flatten: byte-identical output before and after, via saved files
// ---------------------------------------------------------------------------

#[test]
fn layer_flatten_via_saved_project_files_is_byte_identical() {
    let dir = temp_dir("flatten");
    let mut live = load_preset("painted_metal").unwrap();
    live.resolution = 128;
    add_starter_layer(&mut live, "top_wear", "Top Wear", "normal", 1.0, None).unwrap();
    glaze_core::layers::set_layer(
        &mut live,
        "top_wear",
        LayerPatch {
            mode: Some("overlay".to_string()),
            opacity: Some(0.7),
            ..Default::default()
        },
    )
    .unwrap();
    let live_path = dir.join("live.glaze");
    save_project(&live_path, &live).unwrap();
    let live_loaded = load_project(&live_path).unwrap();
    let mut flat = live_loaded.clone();
    let report = flatten_layer_stack(&mut flat).unwrap();
    assert_eq!(report.nodes_after, 1);
    assert_eq!(flat.nodes[0].node_type, "baked_material");
    let flat_path = dir.join("flat.glaze");
    save_project(&flat_path, &flat).unwrap();
    let flat_loaded = load_project(&flat_path).unwrap();
    // Byte-for-byte render proof from the saved files at two resolutions.
    assert_same_maps(&live_loaded, &flat_loaded, 64, "flatten saved 64");
    assert_same_maps(&live_loaded, &flat_loaded, 128, "flatten saved 128");
    // The flat JSON has one material node and no layers.
    let flat_text = std::fs::read_to_string(&flat_path).unwrap();
    let value: Value = serde_json::from_str(&flat_text).unwrap();
    assert_eq!(value["nodes"].as_array().unwrap().len(), 1);
    assert!(value.get("layers").is_none());
}

#[test]
fn list_packs_reports_installed_source_and_version() {
    let lib = temp_dir("list-packs");
    let studio = root().join("examples/packs/studio");
    install_pack(&studio, &lib).unwrap();
    let packs = list_packs(&lib).unwrap();
    assert_eq!(packs.len(), 1);
    assert_eq!(packs[0].version, "1.0.0");
    assert!(!packs[0].source.is_empty());
    assert_ne!(packs[0].source, "unknown");
}
