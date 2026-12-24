//! End-to-end CLI tests. Everything here runs without a GPU: lit previews are only
//! exercised through the wgpu unit tests in `glaze-render` and the manual showcase.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_glaze")
}

fn preset(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/materials")
        .join(format!("{name}.glaze"))
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glaze-cli-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(bin())
        .args(args)
        .output()
        .expect("spawn glaze");
    let code = out.status.success();
    (
        code,
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn run_env(args: &[&str], envs: &[(&str, &str)]) -> (bool, String, String) {
    let mut cmd = Command::new(bin());
    cmd.args(args);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let out = cmd.output().expect("spawn glaze");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn png_header(bytes: &[u8]) -> (u8, u8) {
    (bytes[24], bytes[25])
}

#[test]
fn version_and_help_cover_the_cli() {
    let (ok, out, _) = run(&["--version"]);
    assert!(ok);
    assert!(
        out.contains(&format!("glaze {}", env!("CARGO_PKG_VERSION"))),
        "version output: {out}"
    );
    let (ok, out, _) = run(&["--help"]);
    assert!(ok);
    for cmd in [
        "new",
        "info",
        "validate",
        "migrate",
        "graph",
        "nodes",
        "layer",
        "render",
        "export",
        "import",
        "preview",
        "tile-check",
        "batch",
        "library",
        "mcp",
        "mcp-docs",
        "presets",
        "bench",
    ] {
        assert!(out.contains(cmd), "help must list {cmd}");
    }
}

#[test]
fn node_library_is_complete_and_documented() {
    let (ok, out, _) = run(&["nodes", "--json"]);
    assert!(ok, "nodes --json failed");
    let doc: Value = serde_json::from_str(&out).expect("valid node JSON");
    assert_eq!(doc["count"], 122, "node type count");
    let nodes = doc["nodes"].as_array().expect("nodes array");
    assert_eq!(nodes.len(), 122);
    for n in nodes {
        assert!(!n["id"].as_str().unwrap_or("").is_empty());
        assert!(
            !n["doc"].as_str().unwrap_or("").is_empty(),
            "node {} needs a doc string",
            n["id"]
        );
        assert!(
            n["params"].is_array(),
            "node {} needs param metadata",
            n["id"]
        );
    }
    let (ok, out, _) = run(&["nodes", "voronoi", "--full"]);
    assert!(ok);
    assert!(out.contains("voronoi"));
    let (ok, out, _) = run(&["nodes", "--category", "pbr"]);
    assert!(ok);
    assert!(out.contains("material"));
    let (ok, out, _) = run(&["nodes", "--category", "mask", "--json"]);
    assert!(ok, "mask category list failed");
    let masks: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(masks["count"], 9, "nine mask nodes");
    for id in [
        "curve_remap",
        "histogram_scan",
        "distance",
        "slope",
        "cavity",
        "curvature",
        "edge_wear",
        "position_mask",
        "gradient_mask",
    ] {
        assert!(out.contains(id), "mask node {id} missing from CLI listing");
    }
    let (ok, out, _) = run(&["nodes", "tile_generator", "--full"]);
    assert!(ok);
    assert!(
        out.contains("example:"),
        "node detail should show the example: {out}"
    );
    let (ok, out, _) = run(&["nodes", "--category", "post", "--json"]);
    assert!(ok, "post category list failed");
    let post: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(post["count"], 8, "eight post nodes");
    for id in [
        "post_levels",
        "box_blur",
        "finish_sharpen",
        "normal_from_height",
        "ao_from_height",
        "color_grade",
        "tonemap",
        "map_splitter",
    ] {
        assert!(out.contains(id), "post node {id} missing from CLI listing");
    }
    for id in [
        "tile_generator",
        "scatter_points",
        "scatter_splines",
        "splatter",
        "starburst",
        "pavement",
        "brick_variants",
        "rounded_polygon",
        "arcs",
        "rings",
    ] {
        let (ok, out, _) = run(&["nodes", id, "--full"]);
        assert!(ok, "nodes {id} failed");
        assert!(out.contains(id), "node detail for {id}: {out}");
    }
    let (ok, out, _) = run(&["nodes", "--markdown"]);
    assert!(ok);
    assert!(out.contains("| `bricks`") || out.contains("### `bricks`") || out.contains("## "));
    let (ok, out, _) = run(&["mcp-docs"]);
    assert!(ok);
    assert_eq!(
        out.matches("### `glaze_").count(),
        102,
        "102 documented MCP tools"
    );
    for tool in [
        "glaze_flatten_group",
        "glaze_list_packs",
        "glaze_install_pack",
        "glaze_remove_pack",
        "glaze_apply_node_preset",
        "glaze_pack_material",
        "glaze_export_pack",
        "glaze_cache_list",
        "glaze_cache_prune",
        "glaze_cache_clear",
        "glaze_insert_group_preset",
        "glaze_verify_pack",
        "glaze_queue_run",
    ] {
        assert!(out.contains(tool), "missing MCP tool {tool} in mcp-docs");
    }
}

#[test]
fn project_lifecycle_and_validation_errors() {
    let dir = temp_dir("lifecycle");
    let path = dir.join("demo.glaze");
    let path_s = path.to_str().unwrap();
    let (ok, out, _) = run(&[
        "new",
        path_s,
        "--preset",
        "wood_planks",
        "--resolution",
        "128",
    ]);
    assert!(ok, "new failed: {out}");
    assert!(path.exists());
    let (ok, out, _) = run(&["validate", path_s]);
    assert!(ok);
    assert!(out.to_lowercase().contains("valid"));
    let (ok, out, _) = run(&["info", path_s, "--json"]);
    assert!(ok);
    let info: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(info["node_count"], 20);
    assert_eq!(info["resolution"], 128);

    // Break the graph by removing the material node's required input connection.
    let mut doc: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let conns = doc["connections"].as_array_mut().unwrap();
    let before = conns.len();
    conns.retain(|c| !(c["to_node"] == "material" && c["to_port"] == "base_color"));
    assert_eq!(conns.len(), before - 1);
    let broken = dir.join("broken.glaze");
    std::fs::write(&broken, serde_json::to_string_pretty(&doc).unwrap()).unwrap();
    let (ok, out, err) = run(&["validate", broken.to_str().unwrap()]);
    assert!(!ok, "broken graph must fail validation");
    let text = format!("{out}{err}");
    assert!(
        text.contains("E_VALIDATION"),
        "error must carry a stable code: {text}"
    );
    assert!(
        text.contains("base_color"),
        "error must name the missing input: {text}"
    );

    // A future format version gets an upgrade message, not a field error.
    let mut future = doc.clone();
    future["version"] = Value::from(99);
    let future_path = dir.join("future.glaze");
    std::fs::write(&future_path, serde_json::to_string_pretty(&future).unwrap()).unwrap();
    let (ok, out, err) = run(&["validate", future_path.to_str().unwrap()]);
    assert!(!ok);
    let text = format!("{out}{err}");
    assert!(text.contains("upgrade"), "newer version message: {text}");

    // Malformed JSON is reported cleanly.
    let bad = dir.join("bad.glaze");
    std::fs::write(&bad, "{ not json").unwrap();
    let (ok, out, err) = run(&["info", bad.to_str().unwrap()]);
    assert!(!ok);
    assert!(format!("{out}{err}").contains("E_PARSE"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn presets_list_and_write_all_fourteen() {
    let (ok, out, _) = run(&["presets", "--json"]);
    assert!(ok);
    let list: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(list["count"], 26);
    let arr = list["presets"].as_array().expect("preset array");
    assert_eq!(arr.len(), 26);
    let ids: Vec<&str> = arr.iter().filter_map(|p| p["id"].as_str()).collect();
    for id in [
        "brick_wall",
        "wood_planks",
        "rusted_metal",
        "concrete",
        "fabric_weave",
        "cobblestone",
        "worn_pavement",
        "terrazzo_tiles",
        "deco_starburst",
        "painted_metal",
        "engine_trim",
        "layered_stone_wall",
        "laminated_floor",
        "terrain_material",
    ] {
        assert!(ids.contains(&id), "missing preset {id}");
    }
    let dir = temp_dir("presets");
    let (ok, _, _) = run(&["presets", "--write", dir.to_str().unwrap()]);
    assert!(ok);
    for id in ids {
        assert!(
            dir.join(format!("{id}.glaze")).exists(),
            "written preset {id}"
        );
    }
    // New v0.4.0 layered presets render from the CLI without previews.
    for id in ["painted_metal", "layered_stone_wall", "laminated_floor"] {
        let out_dir = dir.join(format!("maps_{id}"));
        let (ok, out, err) = run(&[
            "render",
            dir.join(format!("{id}.glaze")).to_str().unwrap(),
            "--out",
            out_dir.to_str().unwrap(),
            "--size",
            "64",
            "--no-previews",
        ]);
        assert!(ok, "render preset {id} failed: {out}{err}");
        assert!(out_dir.join("manifest.json").exists());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn layer_commands_edit_stack_and_post_nodes() {
    let dir = temp_dir("layers");
    let path = dir.join("wall.glaze");
    let path_s = path.to_str().unwrap();
    let (ok, out, err) = run(&[
        "new",
        path_s,
        "--preset",
        "layered_stone_wall",
        "--resolution",
        "96",
    ]);
    assert!(ok, "new layered preset failed: {out}{err}");

    let (ok, out, _) = run(&["layer", "list", path_s, "--json"]);
    assert!(ok);
    let list: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(list["count"], 1);
    assert_eq!(list["layers"][0]["id"], "lapped");

    let (ok, out, err) = run(&[
        "layer",
        "add",
        path_s,
        "dust",
        "--name",
        "Dust",
        "--mode",
        "overlay",
        "--opacity",
        "0.4",
    ]);
    assert!(ok, "layer add failed: {out}{err}");
    let (ok, out, err) = run(&[
        "layer",
        "set",
        path_s,
        "dust",
        "--mask",
        "lapped_band.out",
        "--muted",
        "true",
    ]);
    assert!(ok, "layer set failed: {out}{err}");
    let (ok, _, _) = run(&["layer", "reorder", path_s, "dust", "0"]);
    assert!(ok);
    let (ok, out, _) = run(&["layer", "list", path_s, "--json"]);
    assert!(ok);
    let list: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(list["count"], 2);
    assert_eq!(list["layers"][0]["id"], "dust");
    assert_eq!(list["layers"][0]["mode"], "overlay");
    assert_eq!(list["layers"][0]["muted"], true);
    assert_eq!(list["layers"][0]["mask"]["from_node"], "lapped_band");
    assert_eq!(list["layers"][1]["id"], "lapped");
    let (ok, out, err) = run(&["validate", path_s]);
    assert!(ok, "layered project must validate after edits: {out}{err}");
    let (ok, out, err) = run(&["tile-check", path_s, "--size", "96"]);
    assert!(ok, "layered project must tile: {out}{err}");
    // Whiteout the dust layer and clear its mask, then remove it.
    let (ok, out, err) = run(&[
        "layer",
        "set",
        path_s,
        "dust",
        "--mode",
        "screen",
        "--opacity",
        "0.6",
        "--mask",
        "none",
        "--muted",
        "false",
    ]);
    assert!(ok, "layer set clear failed: {out}{err}");
    let (ok, _, _) = run(&["layer", "remove", path_s, "dust"]);
    assert!(ok);
    let (ok, out, _) = run(&["validate", path_s]);
    assert!(ok, "project validates after removing layer: {out}");
    let (ok, out, _) = run(&["layer", "list", path_s, "--json"]);
    assert!(ok);
    let list: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(list["count"], 1);

    // Invalid blend modes are rejected with a usage error and leave the file usable.
    let (ok, out, err) = run(&["layer", "set", path_s, "lapped", "--mode", "nope"]);
    assert!(!ok);
    assert!(
        format!("{out}{err}").contains("unknown blend mode"),
        "{out}{err}"
    );
    let (ok, _, _) = run(&["validate", path_s]);
    assert!(ok);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn render_tilecheck_graph_and_tiled_preview() {
    let dir = temp_dir("render");
    let brick = preset("brick_wall");
    let brick_s = brick.to_str().unwrap();
    let maps = dir.join("maps");
    let (ok, out, err) = run(&[
        "render",
        brick_s,
        "--out",
        maps.to_str().unwrap(),
        "--size",
        "64",
        "--bit-depth",
        "16",
        "--normal",
        "directx",
        "--no-previews",
    ]);
    assert!(ok, "render failed: {out}{err}");
    for f in [
        "basecolor.png",
        "height.png",
        "normal.png",
        "roughness.png",
        "metallic.png",
        "ao.png",
        "orm.png",
        "preview_tiled.png",
        "manifest.json",
    ] {
        assert!(maps.join(f).exists(), "missing export file {f}");
    }
    assert_eq!(
        png_header(&std::fs::read(maps.join("basecolor.png")).unwrap()),
        (8, 2)
    );
    assert_eq!(
        png_header(&std::fs::read(maps.join("height.png")).unwrap()),
        (16, 0)
    );
    assert_eq!(
        png_header(&std::fs::read(maps.join("normal.png")).unwrap()),
        (16, 2)
    );
    let manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(maps.join("manifest.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["normal_convention"], "directx");
    assert_eq!(manifest["data_bit_depth"], 16);

    let (ok, out, err) = run(&["tile-check", brick_s, "--size", "128", "--json"]);
    assert!(ok, "tile-check failed: {err}");
    let report: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report["seamless"], true);
    assert_eq!(report["maps"].as_array().unwrap().len(), 7);

    let graph_png = dir.join("graph.png");
    let (ok, out, err) = run(&[
        "graph",
        brick_s,
        "--format",
        "png",
        "--output",
        graph_png.to_str().unwrap(),
    ]);
    assert!(ok, "graph png failed: {out}{err}");
    assert_eq!(
        &std::fs::read(&graph_png).unwrap()[..8],
        b"\x89PNG\r\n\x1a\n"
    );
    let (ok, out, _) = run(&["graph", brick_s, "--format", "svg"]);
    assert!(ok);
    assert!(out.contains("<svg"));
    let (ok, out, _) = run(&["graph", brick_s, "--format", "dot"]);
    assert!(ok);
    assert!(out.contains("digraph"));
    let (ok, out, _) = run(&["graph", brick_s, "--format", "mermaid"]);
    assert!(ok);
    assert!(out.contains("flowchart"));

    let tiled = dir.join("height_tiled.png");
    let (ok, out, err) = run(&[
        "preview",
        brick_s,
        "--out",
        tiled.to_str().unwrap(),
        "--mode",
        "tiled",
        "--map",
        "height",
        "--size",
        "64",
    ]);
    assert!(ok, "tiled preview failed: {out}{err}");
    let bytes = std::fs::read(&tiled).unwrap();
    // 2x2 of 64px = 128px, written as 8-bit RGB. Width lives big-endian at bytes 16..20.
    assert_eq!(
        u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]),
        128
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn batch_runs_jobs_and_reports_failures() {
    let dir = temp_dir("batch");
    let jobs = dir.join("jobs.json");
    let doc = serde_json::json!({
        "jobs": [
            {"op": "tile-check", "project": preset("concrete").to_str().unwrap(), "size": 96},
            {"op": "render", "project": preset("fabric_weave").to_str().unwrap(), "out": "out/fabric", "size": 64, "previews": false},
            {"op": "graph", "project": preset("cobblestone").to_str().unwrap(), "out": "out/cobble_graph.png"}
        ]
    });
    std::fs::write(&jobs, serde_json::to_string_pretty(&doc).unwrap()).unwrap();
    let (ok, out, err) = run(&["batch", jobs.to_str().unwrap()]);
    assert!(ok, "batch failed: {out}{err}");
    assert!(out.contains("3 ok, 0 failed"), "batch summary: {out}");
    assert!(dir.join("out/fabric/manifest.json").exists());
    assert!(dir.join("out/cobble_graph.png").exists());

    let bad = dir.join("bad_jobs.json");
    std::fs::write(&bad, r#"{"jobs":[{"op":"nope"}]}"#).unwrap();
    let (ok, out, err) = run(&["batch", bad.to_str().unwrap()]);
    assert!(!ok);
    assert!(format!("{out}{err}").contains("0 ok, 1 failed"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_interchange_and_import_material_round_trip() {
    let dir = temp_dir("interchange");
    let out = dir.join("gltf");
    let (ok, stdout, stderr) = run(&[
        "export",
        preset("engine_trim").to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--target",
        "gltf",
        "--format",
        "png16",
        "--size",
        "64",
        "--maps",
        "basecolor,height,normal,roughness,metallic,ao,orm",
        "--material",
        "--json",
    ]);
    assert!(ok, "export failed: {stdout}\n{stderr}");
    let json: Value = serde_json::from_str(&stdout).unwrap();
    let report = &json["report"];
    assert_eq!(report["target"], "gltf");
    assert_eq!(report["image_format"], "png16");
    assert_eq!(report["material_file"], "Engine_Trim.gltf");
    let gltf = out.join("Engine_Trim.gltf");
    assert!(gltf.is_file());
    for name in [
        "Engine_Trim_baseColor.png",
        "Engine_Trim_normal.png",
        "Engine_Trim_orm.png",
        "Engine_Trim_height.png",
    ] {
        let bytes = std::fs::read(out.join(name)).unwrap();
        assert_eq!(
            png_header(&bytes),
            (16, if name.contains("height") { 0 } else { 2 }),
            "{name}"
        );
    }
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&gltf).unwrap()).unwrap();
    assert_eq!(doc["materials"][0]["name"], "Engine Trim");
    let starter = dir.join("imported.glaze");
    let (ok, stdout, stderr) = run(&[
        "import",
        gltf.to_str().unwrap(),
        "--out",
        starter.to_str().unwrap(),
        "--json",
    ]);
    assert!(ok, "import failed: {stdout}\n{stderr}");
    let desc: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(desc["name"], "Engine Trim");
    assert_eq!(desc["base_color"], "Engine_Trim_baseColor.png");
    let (ok, _, _) = run(&["validate", starter.to_str().unwrap()]);
    assert!(ok, "imported starter project must validate");

    // USD target writes a UsdPreviewSurface USDA that imports back too.
    let usd_out = dir.join("usd");
    let (ok, stdout, stderr) = run(&[
        "export",
        preset("engine_trim").to_str().unwrap(),
        "--out",
        usd_out.to_str().unwrap(),
        "--target",
        "usd",
        "--format",
        "png8",
        "--size",
        "64",
        "--material",
    ]);
    assert!(ok, "usd export failed: {stdout}\n{stderr}");
    let usda = usd_out.join("Engine_Trim.usda");
    assert!(usda.is_file());
    assert!(std::fs::read_to_string(&usda)
        .unwrap()
        .contains("UsdPreviewSurface"));
    let starter_usd = dir.join("imported_usd.glaze");
    let (ok, _, stderr) = run(&[
        "import",
        usda.to_str().unwrap(),
        "--out",
        starter_usd.to_str().unwrap(),
        "--name",
        "USD Starter",
    ]);
    assert!(ok, "usd import failed: {stderr}");
    let (ok, out, _) = run(&["info", starter_usd.to_str().unwrap(), "--json"]);
    assert!(ok);
    let info: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(info["name"], "USD Starter");

    // EXR alias and colour-space option parse and write an EXR map.
    let exr_out = dir.join("exr");
    let (ok, _, stderr) = run(&[
        "export",
        preset("engine_trim").to_str().unwrap(),
        "--out",
        exr_out.to_str().unwrap(),
        "--target",
        "generic",
        "--format",
        "exr",
        "--color-space",
        "linear",
        "--maps",
        "height",
        "--size",
        "64",
    ]);
    assert!(ok, "exr export failed: {stderr}");
    let bytes = std::fs::read(exr_out.join("height.exr")).unwrap();
    assert_eq!(&bytes[..4], &[0x76, 0x2f, 0x31, 0x01]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn plugin_commands_validate_install_list_remove_and_example() {
    let dir = temp_dir("plugins");
    let plugins_dir = dir.join("plugins");
    let example_dir = dir.join("example");
    let plugins_s = plugins_dir.to_str().unwrap();
    let example_s = example_dir.to_str().unwrap();
    let envs = [("GLAZE_PLUGINS_DIR", plugins_s)];

    // Example extraction.
    let (ok, out, err) = run(&["plugins", "example", "--out", example_s]);
    assert!(ok, "plugins example failed: {out} {err}");
    let example = example_dir.join("plugin_checker_tile.json");
    assert!(example.exists());
    assert!(out.contains("plugin_checker_tile.json"), "{out}");
    let example_s = example.to_str().unwrap();

    // Validate good and bad specs.
    let (ok, out, _) = run(&["plugins", "validate", example_s]);
    assert!(ok, "validate example failed: {out}");
    assert!(out.contains("VALID plugin 'cudic_checker_tile'"), "{out}");
    assert!(out.contains("plugin_checker_tile"), "{out}");
    let bad = dir.join("bad_plugin.json");
    std::fs::write(
        &bad,
        r#"{"format":"glaze-plugin","version":1,"id":"bad_plugin","bogus":true,"nodes":[]}"#,
    )
    .unwrap();
    let (ok, out, err) = run(&["plugins", "validate", bad.to_str().unwrap()]);
    assert!(!ok, "bad spec must exit non-zero");
    assert!(err.contains("unknown spec field 'bogus'"), "stderr: {err}");
    assert!(!out.contains("VALID"), "{out}");

    // Empty folder listing.
    let (ok, out, err) = run_env(&["plugins", "list"], &envs);
    assert!(ok, "plugins list failed: {out} {err}");
    assert!(out.contains("No valid plugins installed"), "{out}");

    // Bad install is rejected and exits non-zero.
    let (ok, _, err) = run_env(&["plugins", "install", bad.to_str().unwrap()], &envs);
    assert!(!ok, "bad install must exit non-zero");
    assert!(
        err.contains("INVALID plugin spec") || err.contains("unknown spec field"),
        "{err}"
    );
    assert!(!plugins_dir.join("bad_plugin.json").exists());

    // Good install, list, nodes listing with plugin-supplied marker, remove.
    let (ok, out, err) = run_env(&["plugins", "install", example_s], &envs);
    assert!(ok, "install example failed: {out} {err}");
    assert!(
        out.contains("Installed plugin 'cudic_checker_tile'"),
        "{out}"
    );
    assert!(plugins_dir.join("plugin_checker_tile.json").exists());
    let (ok, out, _) = run_env(&["plugins", "list"], &envs);
    assert!(ok);
    assert!(out.contains("cudic_checker_tile"), "{out}");
    assert!(out.contains("plugin_checker_tile"), "{out}");
    assert!(out.contains("plugin-supplied"), "{out}");
    let (ok, out, _) = run_env(&["nodes", "--json"], &envs);
    assert!(ok);
    let doc: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(doc["total"], 123, "122 built-in + 1 plugin node: {out}");
    let plugin_node = doc["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "plugin_checker_tile")
        .expect("plugin node listed");
    assert_eq!(plugin_node["plugin"], true);
    assert_eq!(plugin_node["plugin_id"], "cudic_checker_tile");
    assert_eq!(plugin_node["category"], "generator");
    assert_eq!(plugin_node["params"].as_array().unwrap().len(), 4);
    let (ok, out, _) = run_env(&["nodes", "plugin_checker_tile", "--full"], &envs);
    assert!(ok);
    assert!(
        out.contains("plugin-supplied by cudic_checker_tile"),
        "{out}"
    );
    assert!(out.contains("cells"), "{out}");
    let (ok, out, _) = run_env(&["nodes", "--category", "generator"], &envs);
    assert!(ok);
    assert!(out.contains("plugin_checker_tile"), "{out}");
    let (ok, out, _) = run_env(&["nodes", "--markdown"], &envs);
    assert!(ok);
    assert!(out.contains("Plugin-supplied nodes"), "{out}");

    let (ok, out, err) = run_env(&["plugins", "remove", "cudic_checker_tile"], &envs);
    assert!(ok, "remove failed: {out} {err}");
    assert!(out.contains("Removed plugin 'cudic_checker_tile'"), "{out}");
    assert!(!plugins_dir.join("plugin_checker_tile.json").exists());
    let (ok, _, _) = run_env(&["plugins", "remove", "cudic_checker_tile"], &envs);
    assert!(!ok, "removing a missing plugin must exit non-zero");
    let (ok, out, _) = run_env(&["plugins", "list"], &envs);
    assert!(ok);
    assert!(out.contains("No valid plugins installed"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn group_commands_list_create_and_expand() {
    let dir = temp_dir("groups");
    // Built-in preset list without a project.
    let (ok, out, err) = run(&["groups", "list"]);
    assert!(ok, "groups list failed: {out} {err}");
    assert!(out.contains("terrain_material"), "{out}");
    assert!(out.contains("stone_base"), "{out}");

    // Preset with a group: list JSON and expand.
    let terrain = preset("terrain_material");
    let terrain_s = terrain.to_str().unwrap();
    let (ok, out, err) = run(&["groups", "list", terrain_s, "--json"]);
    assert!(ok, "groups list preset failed: {out} {err}");
    let doc: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(doc["group_count"], 1);
    assert_eq!(doc["instance_count"], 2);
    assert_eq!(doc["groups"][0]["id"], "stone_base");
    let expanded = dir.join("terrain_flat.glaze");
    let (ok, out, err) = run(&[
        "groups",
        "expand",
        terrain_s,
        "--out",
        expanded.to_str().unwrap(),
    ]);
    assert!(ok, "groups expand failed: {out} {err}");
    assert!(out.contains("Expanded 2 group instance(s)"), "{out}");
    assert!(expanded.exists());
    let (ok, out, _) = run(&["groups", "list", expanded.to_str().unwrap(), "--json"]);
    assert!(ok);
    let flat_doc: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(flat_doc["group_count"], 0);
    assert_eq!(flat_doc["instance_count"], 0);
    let (ok, out, err) = run(&["validate", expanded.to_str().unwrap()]);
    assert!(ok, "expanded project must validate: {out} {err}");
    // Expand without --out prints a summary and does not overwrite input.
    let before = std::fs::read_to_string(&terrain).unwrap();
    let (ok, out, err) = run(&["groups", "expand", terrain_s]);
    assert!(ok, "groups expand summary failed: {out} {err}");
    assert!(out.contains("Flat node ids:"), "{out}");
    assert_eq!(std::fs::read_to_string(&terrain).unwrap(), before);

    // Create a group from a selection in a fresh project.
    let project = dir.join("bricks.glaze");
    let project_s = project.to_str().unwrap();
    let (ok, out, err) = run(&[
        "new",
        project_s,
        "--preset",
        "brick_wall",
        "--resolution",
        "128",
    ]);
    assert!(ok, "new failed: {out} {err}");
    let grouped = dir.join("bricks_grouped.glaze");
    let (ok, out, err) = run(&[
        "groups",
        "create",
        project_s,
        "--select",
        "brick_raw,bricks",
        "--name",
        "Brick Core",
        "--out",
        grouped.to_str().unwrap(),
    ]);
    assert!(ok, "groups create failed: {out} {err}");
    assert!(out.contains("Created group 'brick_core'"), "{out}");
    assert!(out.contains("brick_core_node"), "{out}");
    assert!(grouped.exists());
    let (ok, out, err) = run(&["validate", grouped.to_str().unwrap()]);
    assert!(ok, "grouped project must validate: {out} {err}");
    let (ok, out, _) = run(&["groups", "list", grouped.to_str().unwrap(), "--json"]);
    assert!(ok);
    let gdoc: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(gdoc["group_count"], 1);
    assert_eq!(gdoc["instance_count"], 1);
    assert_eq!(gdoc["groups"][0]["id"], "brick_core");
    let (ok, out, _) = run(&["groups", "expand", grouped.to_str().unwrap()]);
    assert!(ok);
    assert!(out.contains("Expanded 1 group instance(s)"), "{out}");
    // Bad selection exits non-zero.
    let (ok, _, err) = run(&[
        "groups",
        "create",
        project_s,
        "--select",
        "no_such_node",
        "--name",
        "Broken",
    ]);
    assert!(!ok, "bad selection must exit non-zero");
    assert!(err.contains("does not exist"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn library_scan_list_thumbnails_and_export() {
    let dir = temp_dir("library");
    let source = dir.join("source");
    std::fs::create_dir_all(source.join("nested")).unwrap();
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/library");
    for name in [
        "brick_sample.glaze",
        "painted_metal_sample.glaze",
        "wood_sample.glaze",
        "terrain_sample.glaze",
    ] {
        std::fs::copy(examples.join(name), source.join(name)).unwrap();
    }
    std::fs::copy(
        examples.join("wood_sample.glaze"),
        source.join("nested/wood_nested.glaze"),
    )
    .unwrap();
    std::fs::write(source.join("bad.glaze"), "{ not json").unwrap();
    let source_files: Vec<PathBuf> = vec![
        source.join("brick_sample.glaze"),
        source.join("terrain_sample.glaze"),
        source.join("nested/wood_nested.glaze"),
    ];
    let before: Vec<Vec<u8>> = source_files
        .iter()
        .map(|p| std::fs::read(p).unwrap())
        .collect();

    let lib = dir.join("lib");
    let lib_s = lib.to_str().unwrap();
    let source_s = source.to_str().unwrap();
    let (ok, out, err) = run(&["library", "scan", source_s, "--library", lib_s, "--json"]);
    assert!(ok, "library scan failed: {out} {err}");
    let scan: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(scan["counts"]["presets"], 26);
    assert_eq!(
        scan["counts"]["projects"], 5,
        "four flat + one nested project"
    );
    assert_eq!(
        scan["counts"]["groups"], 2,
        "preset and file stone_base groups"
    );
    let skipped = scan["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 1);
    assert!(skipped[0]["path"].as_str().unwrap().ends_with("bad.glaze"));
    let reason = skipped[0]["reason"].as_str().unwrap();
    assert!(
        reason.contains("E_PARSE") || reason.to_lowercase().contains("parse"),
        "skip reason: {reason}"
    );
    let entries = scan["entries"].as_array().unwrap();
    let ids: Vec<&str> = entries.iter().filter_map(|e| e["id"].as_str()).collect();
    let mut unique = ids.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), ids.len(), "ids are unique");
    let group_id = entries
        .iter()
        .find(|e| {
            e["kind"] == "group" && e["group_source"].as_str() == Some("preset:terrain_material")
        })
        .expect("preset group entry")["id"]
        .as_str()
        .unwrap()
        .to_string();
    let project_id = entries
        .iter()
        .find(|e| {
            e["kind"] == "project"
                && e["file"]
                    .as_str()
                    .map(|f| f.ends_with("brick_sample.glaze"))
                    .unwrap_or(false)
        })
        .expect("project entry")["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Deterministic output across two scans.
    let (ok, out2, _) = run(&["library", "scan", source_s, "--library", lib_s]);
    assert!(ok, "{out2}");
    assert!(out2.contains("26 presets, 5 projects, 2 groups"), "{out2}");
    assert!(out2.contains("bad.glaze"), "{out2}");
    let (ok, out3, _) = run(&["library", "scan", source_s, "--library", lib_s]);
    assert!(ok);
    assert_eq!(out2, out3, "scan output must be deterministic");

    // Source files are never modified by scan, list or thumbnails.
    for (path, bytes) in source_files.iter().zip(before.iter()) {
        assert_eq!(
            &std::fs::read(path).unwrap(),
            bytes,
            "source file changed: {}",
            path.display()
        );
    }

    // List and filters.
    let (ok, out, err) = run(&["library", "list", "--library", lib_s, "--json"]);
    assert!(ok, "library list failed: {out} {err}");
    let list: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(list["count"].as_u64().unwrap() as usize, entries.len());
    let (ok, out, _) = run(&[
        "library",
        "list",
        "--library",
        lib_s,
        "--preset",
        "brick_wall",
        "--json",
    ]);
    assert!(ok);
    let filtered: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(filtered["count"], 1);
    assert_eq!(filtered["entries"][0]["id"], "preset:brick_wall");
    let (ok, out, _) = run(&[
        "library",
        "list",
        "--library",
        lib_s,
        "--category",
        "group",
        "--json",
    ]);
    assert!(ok);
    let groups: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(groups["count"], 2);
    let (ok, out, _) = run(&[
        "library",
        "list",
        "--library",
        lib_s,
        "--group-source",
        "preset:terrain_material",
        "--json",
    ]);
    assert!(ok);
    let by_group: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(by_group["count"], 1);
    assert_eq!(by_group["entries"][0]["id"], group_id);
    let (ok, out, _) = run(&[
        "library",
        "list",
        "--library",
        lib_s,
        "--query",
        "terrain",
        "--json",
    ]);
    assert!(ok);
    let query: Value = serde_json::from_str(&out).unwrap();
    assert!(query["count"].as_u64().unwrap() >= 2, "{out}");
    let (ok, out, _) = run(&[
        "library",
        "list",
        "--library",
        lib_s,
        "--tag",
        "stone_base",
        "--json",
    ]);
    assert!(ok);
    let tagged: Value = serde_json::from_str(&out).unwrap();
    assert!(tagged["count"].as_u64().unwrap() >= 1, "{out}");

    // Thumbnails: real renders cached, then reused; env var selects the library folder.
    let (ok, out, err) = run_env(
        &[
            "library",
            "thumbnails",
            "--library",
            lib_s,
            "--size",
            "64",
            "--json",
        ],
        &[],
    );
    assert!(ok, "thumbnails failed: {out} {err}");
    let thumbs: Value = serde_json::from_str(&out).unwrap();
    let generated = thumbs["generated"].as_array().unwrap();
    assert!(!generated.is_empty(), "{out}");
    assert!(thumbs["failed"].as_array().unwrap().is_empty(), "{out}");
    let thumb_dir = lib.join("thumbnails");
    let pngs: Vec<PathBuf> = std::fs::read_dir(&thumb_dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("png"))
        .collect();
    assert!(!pngs.is_empty());
    for png in &pngs {
        let bytes = std::fs::read(png).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "{}", png.display());
    }
    let envs = [("GLAZE_LIBRARY_DIR", lib_s)];
    let (ok, out, err) = run_env(&["library", "thumbnails", "--size", "64", "--json"], &envs);
    assert!(ok, "second thumbnails failed: {out} {err}");
    let thumbs2: Value = serde_json::from_str(&out).unwrap();
    assert!(thumbs2["generated"].as_array().unwrap().is_empty(), "{out}");
    assert_eq!(
        thumbs2["reused"].as_array().unwrap().len() as usize,
        entries.len(),
        "all entries reused"
    );
    let (ok, out, _) = run_env(
        &["library", "list", "--query", "Brick Wall", "--json"],
        &envs,
    );
    assert!(ok);
    let env_list: Value = serde_json::from_str(&out).unwrap();
    assert!(env_list["count"].as_u64().unwrap() >= 1, "{out}");

    // Export preset, project and group entries and validate the written projects.
    for id in ["preset:brick_wall", project_id.as_str(), group_id.as_str()] {
        let out_dir = dir.join(format!("export_{}", id.replace([':', '/'], "_")));
        let (ok, out, err) = run(&[
            "library",
            "export",
            id,
            "--out",
            out_dir.to_str().unwrap(),
            "--library",
            lib_s,
        ]);
        assert!(ok, "export {id} failed: {out} {err}");
        assert!(out.contains("Exported library entry"), "{out}");
        let glaze_file = std::fs::read_dir(&out_dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .find(|p| p.extension().and_then(|s| s.to_str()) == Some("glaze"))
            .unwrap_or_else(|| panic!("no .glaze exported for {id}"));
        let (ok, out, err) = run(&["validate", glaze_file.to_str().unwrap()]);
        assert!(ok, "exported project for {id} must validate: {out} {err}");
    }
    let (ok, _, err) = run(&[
        "library",
        "export",
        "preset:does_not_exist",
        "--out",
        dir.join("missing").to_str().unwrap(),
        "--library",
        lib_s,
    ]);
    assert!(!ok);
    assert!(err.contains("does not exist"), "{err}");

    for (path, bytes) in source_files.iter().zip(before.iter()) {
        assert_eq!(
            &std::fs::read(path).unwrap(),
            bytes,
            "source file changed after thumbnail/export: {}",
            path.display()
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn batch_farm_validate_run_parallel_and_failures() {
    let dir = temp_dir("batch_farm");
    let project = dir.join("project.glaze");
    std::fs::copy(preset("brick_wall"), &project).unwrap();
    let project_s = project.to_str().unwrap().to_string();

    // Example job file validates without rendering.
    let example_jobs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/batch/jobs.json");
    let (ok, out, err) = run(&["batch", "validate", example_jobs.to_str().unwrap()]);
    assert!(ok, "example batch validate failed: {out} {err}");
    assert!(out.contains("VALID batch job file"), "{out}");
    assert!(out.contains("3 job(s)"), "{out}");

    // Validation errors cover missing paths, target, format and duplicate ids.
    let bad = dir.join("bad_jobs.json");
    let bad_doc = serde_json::json!({"jobs": [
        {"id": "dup", "project": "missing.glaze", "out": "out/a", "target": "generic", "format": "png8", "size": 64},
        {"id": "dup", "project": "project.glaze", "out": "out/b", "target": "bogus", "format": "png8", "size": 64},
        {"id": "third", "project": "project.glaze", "out": "out/c", "target": "generic", "format": "bogus", "size": 64}
    ]});
    std::fs::write(&bad, serde_json::to_string_pretty(&bad_doc).unwrap()).unwrap();
    let (ok, out, err) = run(&["batch", "validate", bad.to_str().unwrap()]);
    assert!(!ok, "bad batch must exit non-zero");
    let text = format!("{out}{err}");
    assert!(text.contains("INVALID batch job file"), "{text}");
    assert!(
        text.contains("missing.glaze") || text.contains("does not exist"),
        "{text}"
    );
    assert!(text.contains("target"), "{text}");
    assert!(text.contains("format"), "{text}");
    assert!(
        text.contains("duplicate") || text.contains("unique"),
        "{text}"
    );
    assert!(
        !dir.join("out").exists(),
        "validate must not create output directories"
    );
    let (ok, _, err) = run(&["batch", "run", bad.to_str().unwrap()]);
    assert!(!ok);
    assert!(
        err.contains("validation") || err.contains("INVALID"),
        "{err}"
    );
    assert!(
        !dir.join("out").exists(),
        "failed validation must not render"
    );

    // One deliberately failing job: other jobs still run and the report marks the failure.
    std::fs::write(dir.join("blocked"), "a file blocks this output path").unwrap();
    let fail_jobs = dir.join("fail_jobs.json");
    let fail_doc = serde_json::json!({"jobs": [
        {"id": "first", "project": project_s, "out": "out/first", "target": "generic", "format": "png8", "size": 64},
        {"id": "blocked-job", "project": project_s, "out": "blocked/child", "target": "generic", "format": "png8", "size": 64},
        {"id": "third", "project": project_s, "out": "out/third", "target": "generic", "format": "png8", "size": 64}
    ]});
    std::fs::write(&fail_jobs, serde_json::to_string_pretty(&fail_doc).unwrap()).unwrap();
    let (ok, out, err) = run(&["batch", "run", fail_jobs.to_str().unwrap()]);
    assert!(!ok, "a failed job must make the command exit non-zero");
    assert!(out.contains("[ok] first"), "{out} {err}");
    assert!(out.contains("[failed] blocked-job"), "{out} {err}");
    assert!(out.contains("[ok] third"), "{out} {err}");
    assert!(
        out.contains("2 ok, 1 failed, 0 cancelled, 3 total"),
        "{out}"
    );
    let report_path = dir.join("batch-report.json");
    assert!(report_path.exists(), "batch-report.json must exist");
    let report: Value =
        serde_json::from_str(&std::fs::read_to_string(&report_path).unwrap()).unwrap();
    assert_eq!(report["ok"], 2);
    assert_eq!(report["failed"], 1);
    assert_eq!(report["jobs"][1]["id"], "blocked-job");
    assert_eq!(report["jobs"][1]["status"], "failed");
    assert!(report["jobs"][1]["error"]
        .as_str()
        .unwrap()
        .contains("blocked"));
    assert_eq!(report["jobs"][0]["status"], "ok");
    assert_eq!(report["jobs"][2]["status"], "ok");
    assert!(report["jobs"][0]["files"].as_array().unwrap().len() >= 7);
    assert!(report["jobs"][0]["wall_ms"].as_u64().is_some());
    assert!(report["jobs"][0]["export_ms"].as_u64().is_some());

    // Parallel --jobs 2 gives identical per-job hashes to --jobs 1.
    let ok_jobs = dir.join("ok_jobs.json");
    let ok_doc = serde_json::json!({"jobs": [
        {"id": "a", "project": project_s, "out": "par1/a", "target": "gltf", "format": "png16", "size": 64, "material": true},
        {"id": "b", "project": project_s, "out": "par1/b", "target": "generic", "format": "png8", "size": 64}
    ]});
    std::fs::write(&ok_jobs, serde_json::to_string_pretty(&ok_doc).unwrap()).unwrap();
    let (ok, out, err) = run(&["batch", "run", ok_jobs.to_str().unwrap(), "--jobs", "1"]);
    assert!(ok, "jobs 1 failed: {out} {err}");
    assert!(out.contains("1 worker(s)"), "{out}");
    let report1: Value =
        serde_json::from_str(&std::fs::read_to_string(&report_path).unwrap()).unwrap();
    let (ok, out, err) = run(&["batch", "run", ok_jobs.to_str().unwrap(), "--jobs", "2"]);
    assert!(ok, "jobs 2 failed: {out} {err}");
    assert!(out.contains("2 worker(s)"), "{out}");
    let report2: Value =
        serde_json::from_str(&std::fs::read_to_string(&report_path).unwrap()).unwrap();
    for i in 0..2 {
        let f1 = report1["jobs"][i]["files"].as_array().unwrap();
        let f2 = report2["jobs"][i]["files"].as_array().unwrap();
        assert_eq!(
            f1, f2,
            "per-job hashes differ between --jobs 1 and --jobs 2 for job {i}"
        );
        assert_eq!(
            report1["jobs"][i]["output_bytes"],
            report2["jobs"][i]["output_bytes"]
        );
    }
    let (ok, _, err) = run(&["batch", "run", ok_jobs.to_str().unwrap(), "--jobs", "0"]);
    assert!(!ok);
    assert!(err.contains("at least 1"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn v190_layer_flatten_command_keeps_maps_byte_identical() {
    let dir = temp_dir("v190-flatten");
    let src = dir.join("wall.glaze");
    let flat = dir.join("wall_flat.glaze");
    let (ok, out, err) = run(&[
        "new",
        src.to_str().unwrap(),
        "--preset",
        "layered_stone_wall",
        "--resolution",
        "64",
    ]);
    assert!(ok, "new failed: {out}{err}");
    let (ok, out, err) = run(&[
        "render",
        src.to_str().unwrap(),
        "--out",
        dir.join("live").to_str().unwrap(),
        "--size",
        "64",
        "--no-previews",
    ]);
    assert!(ok, "render live failed: {out}{err}");
    let (ok, out, err) = run(&[
        "layer",
        "flatten",
        src.to_str().unwrap(),
        "--out",
        flat.to_str().unwrap(),
        "--json",
    ]);
    assert!(ok, "layer flatten failed: {out}{err}");
    let report: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report["report"]["nodes_after"], 1);
    assert_eq!(report["report"]["connections_after"], 0);
    assert!(report["report"]["layer_count"].as_u64().unwrap() >= 1);
    let (ok, out, err) = run(&["validate", flat.to_str().unwrap()]);
    assert!(ok, "flattened project must validate: {out}{err}");
    let (ok, out, err) = run(&[
        "render",
        flat.to_str().unwrap(),
        "--out",
        dir.join("flat").to_str().unwrap(),
        "--size",
        "64",
        "--no-previews",
    ]);
    assert!(ok, "render flat failed: {out}{err}");
    let mut names: Vec<String> = std::fs::read_dir(dir.join("live"))
        .unwrap()
        .filter_map(|e| Some(e.ok()?.file_name().to_string_lossy().to_string()))
        .filter(|n| n.ends_with(".png"))
        .collect();
    names.sort();
    assert!(names.len() >= 5, "expected rendered maps, got {names:?}");
    for name in &names {
        let live = std::fs::read(dir.join("live").join(name)).unwrap();
        let baked = std::fs::read(dir.join("flat").join(name)).unwrap();
        assert_eq!(live, baked, "{name} must be byte-identical after flatten");
    }
    // Flattening again reports there are no layers to flatten and fails cleanly.
    let (ok, _, err) = run(&["layer", "flatten", flat.to_str().unwrap()]);
    assert!(!ok);
    assert!(err.contains("no layers to flatten"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn v190_eval_device_switch_auto_cpu_gpu() {
    let dir = temp_dir("v190-device");
    let marble = dir.join("marble.glaze");
    let (ok, out, err) = run(&[
        "new",
        marble.to_str().unwrap(),
        "--preset",
        "marble",
        "--resolution",
        "64",
    ]);
    assert!(ok, "new failed: {out}{err}");
    let (ok, out, err) = run(&[
        "eval",
        marble.to_str().unwrap(),
        "--size",
        "64",
        "--device",
        "cpu",
        "--json",
    ]);
    assert!(ok, "eval cpu failed: {out}{err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["device"]["requested"], "cpu");
    assert_eq!(v["device"]["used"], "cpu");
    assert!(v["device"]["fallback_reason"].is_null());
    let (ok, out, err) = run(&[
        "eval",
        marble.to_str().unwrap(),
        "--size",
        "64",
        "--device",
        "gpu",
        "--json",
    ]);
    assert!(ok, "eval gpu failed: {out}{err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["device"]["requested"], "gpu");
    assert!(matches!(v["device"]["used"].as_str(), Some("cpu" | "gpu")));
    if v["device"]["used"] == "cpu" {
        assert!(
            !v["device"]["fallback_reason"].is_null(),
            "CPU fallback must state a reason: {out}"
        );
    } else {
        assert!(v["device"]["adapter"].is_string(), "{out}");
    }
    let (ok, out, err) = run(&[
        "eval",
        marble.to_str().unwrap(),
        "--incremental",
        "--device",
        "gpu",
    ]);
    assert!(!ok, "incremental + gpu must be rejected: {out}{err}");
    assert!(format!("{out}{err}").contains("incremental"), "{out}{err}");
    let (ok, _, _) = run(&["eval", marble.to_str().unwrap(), "--device", "nope"]);
    assert!(!ok, "unknown device must be rejected");
    let _ = std::fs::remove_dir_all(&dir);
}
