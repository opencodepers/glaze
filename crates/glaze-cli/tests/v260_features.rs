//! v2.6.0 CLI tests: plugin pack registry commands, layer flatten proof through
//! rendered PNG files, relative image node paths and missing-file errors.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_glaze")
}
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v260-cli-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
fn run(args: &[&str]) -> (bool, String, String) {
    run_in(None::<&Path>, args)
}
fn run_in(cwd: Option<&Path>, args: &[&str]) -> (bool, String, String) {
    let default_cwd = root();
    let out = Command::new(bin())
        .current_dir(cwd.unwrap_or(default_cwd.as_path()))
        .args(args)
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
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

#[test]
fn plugins_pack_import_export_list_end_to_end() {
    let lib = temp_dir("pack-lib");
    let lib2 = temp_dir("pack-lib2");
    let studio = root().join("examples/packs/studio");
    let export_a = temp_dir("pack-export-a").join("studio");
    let export_b = temp_dir("pack-export-b").join("studio");
    let lib_s = lib.to_str().unwrap();
    let lib2_s = lib2.to_str().unwrap();
    let studio_s = studio.to_str().unwrap();
    let export_a_s = export_a.to_str().unwrap();
    let export_b_s = export_b.to_str().unwrap();

    // pack-import: strict validation, install, registry reload.
    let (ok, stdout, stderr) = run(&[
        "plugins",
        "pack-import",
        studio_s,
        "--library",
        lib_s,
        "--json",
    ]);
    assert!(ok, "pack-import failed: {stderr}");
    let v: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(v["installed"], true);
    assert_eq!(v["pack"]["id"], "studio");
    assert_eq!(v["pack"]["version"], "1.0.0");
    let source = std::fs::canonicalize(&studio).unwrap().display().to_string();
    assert_eq!(v["pack"]["source"], source);
    assert_eq!(v["registry_entry"]["plugins"][0]["loaded"], true);
    assert_eq!(
        v["registry_entry"]["plugins"][0]["nodes"][0],
        "plugin_studio_tiles"
    );
    assert!(v["skipped"].as_array().unwrap().is_empty());

    // pack-list: registry entry with source, version, plugin load state.
    let (ok, stdout, stderr) = run(&["plugins", "pack-list", "--library", lib_s, "--json"]);
    assert!(ok, "pack-list failed: {stderr}");
    let reg: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(reg["pack_count"], 1);
    assert_eq!(reg["packs"][0]["id"], "studio");
    assert_eq!(reg["packs"][0]["version"], "1.0.0");
    assert_eq!(reg["packs"][0]["source"], source);
    assert_eq!(reg["packs"][0]["enabled"], true);
    assert_eq!(reg["packs"][0]["material_count"], 2);
    assert_eq!(reg["packs"][0]["group_count"], 1);
    assert_eq!(reg["packs"][0]["node_preset_count"], 1);
    assert_eq!(reg["packs"][0]["plugins"][0]["loaded"], true);
    assert!(reg["skipped"].as_array().unwrap().is_empty());

    // Disable the pack: the registry reports the plugin spec as skipped with a reason.
    let (ok, _, stderr) = run(&["packs", "disable", "studio", "--library", lib_s]);
    assert!(ok, "packs disable failed: {stderr}");
    let (ok, stdout, _) = run(&["plugins", "pack-list", "--library", lib_s, "--json"]);
    assert!(ok);
    let reg: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(reg["packs"][0]["enabled"], false);
    assert_eq!(reg["packs"][0]["plugins"][0]["loaded"], false);
    let reason = reg["packs"][0]["plugins"][0]["skip_reason"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(reason.contains("disabled"), "reason: {reason}");
    assert_eq!(reg["skipped"][0]["plugin"], "studio_tiles");
    assert_eq!(reg["skipped"][0]["reason"], reason);
    let (ok, _, stderr) = run(&["packs", "enable", "studio", "--library", lib_s]);
    assert!(ok, "packs enable failed: {stderr}");

    // pack-export twice: deterministic byte-identical folders.
    let (ok, stdout, stderr) = run(&[
        "plugins",
        "pack-export",
        "studio",
        export_a_s,
        "--library",
        lib_s,
        "--json",
    ]);
    assert!(ok, "pack-export failed: {stderr}");
    let ra: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(ra["valid"], true);
    assert_eq!(ra["version"], "1.0.0");
    assert_eq!(ra["files"].as_array().unwrap().last().unwrap(), "pack.json");
    let (ok, stdout, stderr) = run(&[
        "plugins",
        "pack-export",
        "studio",
        export_b_s,
        "--library",
        lib_s,
        "--json",
    ]);
    assert!(ok, "second pack-export failed: {stderr}");
    let rb: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(ra["files"], rb["files"]);
    assert_eq!(ra["total_bytes"], rb["total_bytes"]);
    for rel in ra["files"].as_array().unwrap() {
        let rel = rel.as_str().unwrap();
        assert_eq!(
            std::fs::read(export_a.join(rel)).unwrap(),
            std::fs::read(export_b.join(rel)).unwrap(),
            "exported '{rel}' differs between runs"
        );
    }
    // Exporting into an existing pack folder is refused.
    let (ok, _, _) = run(&[
        "plugins",
        "pack-export",
        "studio",
        export_a_s,
        "--library",
        lib_s,
    ]);
    assert!(!ok, "export into an existing pack folder must fail");

    // Import the exported pack into another library and list it.
    let (ok, stdout, stderr) = run(&[
        "plugins",
        "pack-import",
        export_a_s,
        "--library",
        lib2_s,
        "--json",
    ]);
    assert!(ok, "import of exported pack failed: {stderr}");
    let v: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(v["pack"]["version"], "1.0.0");
    assert_eq!(
        v["pack"]["source"],
        std::fs::canonicalize(&export_a).unwrap().display().to_string()
    );
    let (ok, stdout, _) = run(&["plugins", "pack-list", "--library", lib2_s]);
    assert!(ok);
    assert!(stdout.contains("studio (Studio Pack) v1.0.0 [enabled]"), "{stdout}");
    assert!(stdout.contains("plugin studio_tiles"), "{stdout}");

    // Text output of pack-import reports the registry entry too.
    let lib3 = temp_dir("pack-lib3");
    let (ok, stdout, stderr) = run(&[
        "plugins",
        "pack-import",
        studio_s,
        "--library",
        lib3.to_str().unwrap(),
    ]);
    assert!(ok, "{stderr}");
    assert!(stdout.contains("Imported pack 'studio' (Studio Pack) v1.0.0"), "{stdout}");
    assert!(stdout.contains("plugin studio_tiles loaded (nodes: plugin_studio_tiles)"), "{stdout}");
}

#[test]
fn plugins_pack_import_strictly_rejects_invalid_pack_with_reason() {
    let lib = temp_dir("bad-pack-lib");
    let bad = temp_dir("bad-pack");
    copy_dir(&root().join("examples/packs/studio"), &bad);
    let spec = bad.join("plugins/studio_tiles.json");
    let text = std::fs::read_to_string(&spec).unwrap();
    let broken = text.replacen("\"min\": 0.0,\n          \"max\": 0.3", "\"min\": 0.9,\n          \"max\": 0.3", 1);
    assert_ne!(text, broken);
    std::fs::write(&spec, broken).unwrap();
    let (ok, _, stderr) = run(&[
        "plugins",
        "pack-import",
        bad.to_str().unwrap(),
        "--library",
        lib.to_str().unwrap(),
    ]);
    assert!(!ok, "invalid pack must be rejected");
    let combined = format!("{stderr}");
    assert!(
        combined.to_lowercase().contains("invalid range"),
        "error must name the reason: {combined}"
    );
    let packs_dir = lib.join("packs").join("studio");
    assert!(!packs_dir.exists(), "rejected pack must not be installed");
}

#[test]
fn layer_flatten_cli_renders_byte_identical_maps() {
    let dir = temp_dir("flatten-cli");
    let live_path = root().join("examples/materials/layered_stone_wall.glaze");
    assert!(live_path.is_file(), "layered example project exists");
    let flat_path = dir.join("flat.glaze");
    let (ok, stdout, stderr) = run(&[
        "layer",
        "flatten",
        live_path.to_str().unwrap(),
        "--out",
        flat_path.to_str().unwrap(),
        "--json",
    ]);
    assert!(ok, "layer flatten failed: {stderr}");
    let v: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(v["report"]["nodes_after"], 1);
    assert_eq!(v["report"]["connections_after"], 0);
    assert!(v["report"]["layer_count"].as_u64().unwrap() >= 1);

    let before = dir.join("before");
    let after = dir.join("after");
    let (ok, _, stderr) = run(&[
        "export",
        live_path.to_str().unwrap(),
        "--out",
        before.to_str().unwrap(),
        "--size",
        "64",
        "--format",
        "png8",
    ]);
    assert!(ok, "export before failed: {stderr}");
    let (ok, _, stderr) = run(&[
        "export",
        flat_path.to_str().unwrap(),
        "--out",
        after.to_str().unwrap(),
        "--size",
        "64",
        "--format",
        "png8",
    ]);
    assert!(ok, "export after failed: {stderr}");
    let mut map_files: Vec<String> = std::fs::read_dir(&before)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().to_string()))
        .filter(|n| n.ends_with(".png") && !n.contains("preview"))
        .collect();
    map_files.sort();
    assert!(!map_files.is_empty(), "render produced PNG maps");
    let mut compared = 0;
    for name in &map_files {
        let a = before.join(name);
        let b = after.join(name);
        if b.is_file() {
            let ba = std::fs::read(&a).unwrap();
            let bb = std::fs::read(&b).unwrap();
            assert_eq!(ba, bb, "rendered map '{name}' differs after flatten");
            compared += 1;
        }
    }
    assert!(compared >= 5, "compared {compared} rendered maps");
}

fn write_project_with_relative_image(dir: &Path) -> (PathBuf, String) {
    // Copy an existing texture into the project folder, then write a .glaze
    // project that references it by a relative path.
    let tex_src = root().join("examples/textures/v250_pattern.png");
    let tex_dir = dir.join("images");
    std::fs::create_dir_all(&tex_dir).unwrap();
    std::fs::copy(&tex_src, tex_dir.join("pattern.png")).unwrap();
    let project = serde_json::json!({
        "format": "glaze",
        "version": 5,
        "name": "Relative Image",
        "resolution": 64,
        "nodes": [
            {"id": "tex", "type": "image", "params": {"path": "images/pattern.png", "color_space": "srgb", "wrap": "tile"}},
            {"id": "rough", "type": "uniform", "params": {"value": 0.5}},
            {"id": "metal", "type": "uniform", "params": {"value": 0.0}},
            {"id": "material", "type": "material"}
        ],
        "connections": [
            {"from_node": "tex", "from_port": "color", "to_node": "material", "to_port": "base_color"},
            {"from_node": "tex", "from_port": "gray", "to_node": "material", "to_port": "height"},
            {"from_node": "rough", "from_port": "out", "to_node": "material", "to_port": "roughness"},
            {"from_node": "metal", "from_port": "out", "to_node": "material", "to_port": "metallic"},
            {"from_node": "tex", "from_port": "gray", "to_node": "material", "to_port": "ao"}
        ]
    });
    let path = dir.join("scene.glaze");
    std::fs::write(&path, serde_json::to_string_pretty(&project).unwrap()).unwrap();
    (path, tex_src.display().to_string())
}

#[test]
fn image_node_relative_path_evaluates_from_another_working_directory() {
    let dir = temp_dir("img-cwd");
    let (project, _) = write_project_with_relative_image(&dir);
    // Run from a completely different working directory: only the project folder
    // can resolve `images/pattern.png`.
    let (ok, stdout, stderr) = run_in(
        Some(&dir),
        &["eval", project.to_str().unwrap(), "--size", "64", "--json"],
    );
    assert!(ok, "eval with relative image failed: {stderr}");
    let v: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(v["passes"][0]["image_decodes"], 1);
    assert_eq!(v["passes"][0]["image_cache_hits"], 0);

    // Move the project folder and evaluate again from yet another cwd.
    let moved = temp_dir("img-cwd-moved").join("project");
    copy_dir(&dir, &moved);
    let other_cwd = temp_dir("img-cwd-other");
    let (ok, _, stderr) = run_in(
        Some(&other_cwd),
        &[
            "eval",
            moved.join("scene.glaze").to_str().unwrap(),
            "--size",
            "64",
            "--json",
        ],
    );
    assert!(ok, "eval after moving the project folder failed: {stderr}");
}

#[test]
fn image_node_save_rewrites_absolute_path_relative_and_reports_missing_file() {
    let dir = temp_dir("img-save");
    let (project_path, _) = write_project_with_relative_image(&dir);
    // Build a copy with an absolute path inside the project folder and save it
    // through `glaze migrate --out`: the saved file gets a relative path.
    let abs_tex = dir.join("images/pattern.png").display().to_string();
    let mut value: Value =
        serde_json::from_str(&std::fs::read_to_string(&project_path).unwrap()).unwrap();
    value["nodes"][0]["params"]["path"] = Value::String(abs_tex.clone());
    let abs_project = dir.join("abs.glaze");
    std::fs::write(&abs_project, serde_json::to_string_pretty(&value).unwrap()).unwrap();
    let migrated = dir.join("migrated.glaze");
    let (ok, _, stderr) = run(&[
        "migrate",
        abs_project.to_str().unwrap(),
        "--out",
        migrated.to_str().unwrap(),
        "--json",
    ]);
    assert!(ok, "migrate failed: {stderr}");
    let saved = std::fs::read_to_string(&migrated).unwrap();
    assert!(saved.contains("\"images/pattern.png\""), "saved: {saved}");
    assert!(!saved.contains(&abs_tex), "absolute path must be rewritten");

    // Missing image: the error names the node and both the raw and resolved path.
    value["nodes"][0]["params"]["path"] = Value::String("images/does_not_exist.png".to_string());
    let missing = dir.join("missing.glaze");
    std::fs::write(&missing, serde_json::to_string_pretty(&value).unwrap()).unwrap();
    let (ok, _, stderr) = run_in(
        Some(&dir),
        &["eval", missing.to_str().unwrap(), "--size", "64"],
    );
    assert!(!ok, "missing image must fail");
    assert!(stderr.contains("image node 'tex'"), "stderr: {stderr}");
    assert!(stderr.contains("images/does_not_exist.png"), "stderr: {stderr}");
    assert!(
        stderr.contains(&dir.join("images/does_not_exist.png").display().to_string()),
        "stderr must name the resolved path: {stderr}"
    );
}
