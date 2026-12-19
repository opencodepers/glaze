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
    assert!(out.contains("glaze 0.6.0"), "version output: {out}");
    let (ok, out, _) = run(&["--help"]);
    assert!(ok);
    for cmd in [
        "new",
        "info",
        "validate",
        "graph",
        "nodes",
        "layer",
        "render",
        "export",
        "import",
        "preview",
        "tile-check",
        "batch",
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
    assert_eq!(doc["count"], 74, "node type count");
    let nodes = doc["nodes"].as_array().expect("nodes array");
    assert_eq!(nodes.len(), 74);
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
        30,
        "30 documented MCP tools"
    );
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
    assert_eq!(list["count"], 14);
    let arr = list["presets"].as_array().expect("preset array");
    assert_eq!(arr.len(), 14);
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
    assert_eq!(doc["total"], 75, "74 built-in + 1 plugin node: {out}");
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
