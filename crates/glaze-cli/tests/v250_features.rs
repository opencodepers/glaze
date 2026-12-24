//! v2.5.0 CLI tests: channel-pack, bake-mesh, packed export, image node evaluation and import.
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
        "glaze-v250-cli-{tag}-{}-{}",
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
    let out = Command::new(bin())
        .current_dir(root())
        .args(args)
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}
fn png_info(path: &Path) -> (u32, u32, u8, u8) {
    let data = std::fs::read(path).unwrap();
    assert_eq!(&data[..8], b"\x89PNG\r\n\x1a\n");
    (
        u32::from_be_bytes([data[16], data[17], data[18], data[19]]),
        u32::from_be_bytes([data[20], data[21], data[22], data[23]]),
        data[24],
        data[25],
    )
}

#[test]
fn channel_pack_command_renders_8_and_16_bit_and_overrides_channels() {
    let dir = temp_dir("pack");
    let project = root().join("examples/materials/v250_channel_pack.glaze");
    let out16 = dir.join("packed16.png");
    let (ok, stdout, stderr) = run(&[
        "channel-pack",
        project.to_str().unwrap(),
        "--out",
        out16.to_str().unwrap(),
        "--size",
        "64",
        "--json",
    ]);
    assert!(ok, "channel-pack failed: {stderr}");
    let v: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(v["bit_depth"], 16);
    assert_eq!(v["resolution"], 64);
    assert_eq!(v["bytes"].as_u64().unwrap(), std::fs::metadata(&out16).unwrap().len());
    let (w, h, depth, color) = png_info(&out16);
    assert_eq!((w, h, depth, color), (64, 64, 16, 6), "16-bit RGBA PNG");
    // Override channels and bit depth; invert blue.
    let out8 = dir.join("packed8.png");
    let (ok, stdout, stderr) = run(&[
        "channel-pack",
        project.to_str().unwrap(),
        "--out",
        out8.to_str().unwrap(),
        "--size",
        "64",
        "--bit-depth",
        "8",
        "--r",
        "roughness",
        "--g",
        "height",
        "--b",
        "metallic",
        "--invert-b",
        "--a",
        "",
        "--json",
    ]);
    assert!(ok, "channel-pack override failed: {stderr}");
    let v: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(v["bit_depth"], 8);
    assert_eq!(v["channels"][0]["source"], "roughness");
    assert_eq!(v["channels"][1]["source"], "height");
    assert_eq!(v["channels"][2]["invert"], true);
    assert_eq!(v["channels"][3]["source"], "");
    let (w, h, depth, color) = png_info(&out8);
    assert_eq!((w, h, depth, color), (64, 64, 8, 6), "8-bit RGBA PNG");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bake_mesh_command_writes_five_maps_and_coverage_report() {
    let dir = temp_dir("meshbake");
    let project = root().join("examples/materials/brick_wall.glaze");
    let mesh = root().join("examples/meshes/v230_notched_block.obj");
    let out_dir = dir.join("uv");
    let (ok, stdout, stderr) = run(&[
        "bake-mesh",
        project.to_str().unwrap(),
        "--mesh",
        mesh.to_str().unwrap(),
        "--out",
        out_dir.to_str().unwrap(),
        "--size",
        "256",
        "--padding",
        "4",
        "--json",
    ]);
    assert!(ok, "bake-mesh failed: {stderr}");
    let v: Value = serde_json::from_str(&stdout).unwrap();
    let r = &v["report"];
    assert_eq!(r["format"], "glaze-mesh-bake");
    assert_eq!(r["layout"], "mesh");
    assert_eq!(r["size"], 256);
    assert_eq!(r["padding"], 4);
    assert_eq!(r["triangles"], 128);
    assert!(r["coverage_percent"].as_f64().unwrap() > 10.0, "coverage: {r}");
    assert!(r["coverage_percent"].as_f64().unwrap() <= 100.0);
    assert!(r["rasterised_pixels"].as_u64().unwrap() > 0);
    assert!(r["dilated_pixels"].as_u64().unwrap() > 0);
    assert_eq!(r["files"].as_array().unwrap().len(), 5);
    for map in ["basecolor", "normal", "roughness", "metalness", "ao"] {
        let p = out_dir.join(format!("{map}.png"));
        assert!(p.is_file(), "missing {}", p.display());
        let (w, h, depth, _) = png_info(&p);
        assert_eq!((w, h, depth), (256, 256, 8));
    }
    assert!(out_dir.join("mesh-bake.json").is_file());
    let manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(out_dir.join("mesh-bake.json")).unwrap()).unwrap();
    assert_eq!(manifest["size"], 256);
    assert_eq!(manifest["maps"].as_array().unwrap().len(), 5);
    // Cage projection through the low-poly cage path (same mesh as the cage target here).
    let cage_out = dir.join("cage");
    let (ok, stdout, stderr) = run(&[
        "bake-mesh",
        project.to_str().unwrap(),
        "--mesh",
        mesh.to_str().unwrap(),
        "--cage",
        mesh.to_str().unwrap(),
        "--cage-offset",
        "0.01",
        "--out",
        cage_out.to_str().unwrap(),
        "--size",
        "128",
        "--format",
        "png16",
        "--json",
    ]);
    assert!(ok, "bake-mesh cage failed: {stderr}");
    let v: Value = serde_json::from_str(&stdout).unwrap();
    let r = &v["report"];
    assert_eq!(r["layout"], "cage");
    assert_eq!(r["cage_triangles"], 128);
    assert!(r["cage_hits"].as_u64().unwrap() > 0, "{r}");
    assert_eq!(r["format"], "glaze-mesh-bake");
    let (_, _, depth, _) = png_info(&cage_out.join("basecolor.png"));
    assert_eq!(depth, 16);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_includes_packed_map_and_image_project_evaluates() {
    let dir = temp_dir("export");
    let project = root().join("examples/materials/v250_channel_pack.glaze");
    let out_dir = dir.join("out");
    let (ok, _, stderr) = run(&[
        "export",
        project.to_str().unwrap(),
        "--out",
        out_dir.to_str().unwrap(),
        "--target",
        "generic",
        "--format",
        "png8",
        "--size",
        "64",
    ]);
    assert!(ok, "export failed: {stderr}");
    assert!(out_dir.join("packed.png").is_file(), "packed map exported");
    let manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(out_dir.join("manifest.json")).unwrap()).unwrap();
    assert!(
        manifest["files"].as_array().unwrap().iter().any(|f| f["role"] == "packed"),
        "{manifest}"
    );
    // Image node project renders end to end through the CLI.
    let image_project = root().join("examples/materials/v250_image_input.glaze");
    let rendered = dir.join("image-render");
    let (ok, stdout, stderr) = run(&[
        "eval",
        image_project.to_str().unwrap(),
        "--size",
        "64",
        "--device",
        "cpu",
        "--json",
    ]);
    assert!(ok, "eval image project failed: {stderr}");
    let v: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(v["device"]["used"], "cpu");
    let (ok, _, stderr) = run(&[
        "render",
        image_project.to_str().unwrap(),
        "--out",
        rendered.to_str().unwrap(),
        "--size",
        "64",
        "--no-previews",
    ]);
    assert!(ok, "render image project failed: {stderr}");
    assert!(rendered.join("basecolor.png").is_file());
    // Import a material description and validate + evaluate the wired image graph.
    let engine = dir.join("engine");
    let (ok, _, stderr) = run(&[
        "export",
        root().join("examples/materials/enamel_paint.glaze").to_str().unwrap(),
        "--out",
        engine.to_str().unwrap(),
        "--target",
        "gltf",
        "--format",
        "png8",
        "--size",
        "64",
        "--material",
    ]);
    assert!(ok, "export gltf failed: {stderr}");
    let gltf = engine.join("Enamel_Paint.gltf");
    let imported = dir.join("imported.glaze");
    let (ok, stdout, stderr) = run(&[
        "import",
        gltf.to_str().unwrap(),
        "--out",
        imported.to_str().unwrap(),
        "--json",
    ]);
    assert!(ok, "import failed: {stderr}");
    let desc: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(desc["source_format"], "gltf");
    let (ok, _, stderr) = run(&["validate", imported.to_str().unwrap()]);
    assert!(ok, "imported project invalid: {stderr}");
    let (ok, stdout, stderr) = run(&["info", imported.to_str().unwrap(), "--json"]);
    assert!(ok, "info failed: {stderr}");
    let info: Value = serde_json::from_str(&stdout).unwrap();
    assert!(info["node_count"].as_u64().unwrap() >= 6, "{info}");
    assert_eq!(info["version"], 6);
    assert_eq!(info["valid"], true);
    let (ok, stdout, stderr) = run(&[
        "eval",
        imported.to_str().unwrap(),
        "--size",
        "64",
        "--device",
        "cpu",
        "--json",
    ]);
    assert!(ok, "imported material must evaluate: {stderr}");
    let v: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(v["device"]["used"], "cpu");
    let (ok, stdout, _) = run(&["mcp-docs"]);
    assert!(ok);
    assert_eq!(stdout.matches("### `glaze_").count(), 102);
    let _ = std::fs::remove_dir_all(&dir);
}
