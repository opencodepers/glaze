//! v2.5.0 MCP tests: image node path tool, channel pack tools and bake-to-mesh-UVs tool.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn call(server: &mut std::process::Child, id: u64, name: &str, args: Value) -> Value {
    let stdin = server.stdin.as_mut().unwrap();
    writeln!(
        stdin,
        "{}",
        json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":args}})
    )
    .unwrap();
    stdin.flush().unwrap();
    let stdout = server.stdout.as_mut().unwrap();
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    loop {
        line.clear();
        reader.read_line(&mut line).unwrap();
        let v: Value = serde_json::from_str(&line).unwrap();
        if v.get("id").and_then(|i| i.as_u64()) == Some(id) {
            return v;
        }
    }
}

fn payload(resp: &Value) -> Value {
    assert_ne!(
        resp["result"]["isError"].as_bool(),
        Some(true),
        "tool failed: {resp}"
    );
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    serde_json::from_str(text).unwrap_or_else(|e| panic!("bad tool JSON ({e}): {text}"))
}

fn spawn() -> std::process::Child {
    Command::new(env!("CARGO_BIN_EXE_glaze-mcp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

#[test]
fn mcp_tools_cover_image_channel_pack_and_bake_mesh_uv() {
    let dir = std::env::temp_dir().join(format!("glaze-v250-mcp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut server = spawn();
    let (count, names) = {
        let stdin = server.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            "{}",
            json!({"jsonrpc":"2.0","id":1,"method":"tools/list"})
        )
        .unwrap();
        stdin.flush().unwrap();
        let stdout = server.stdout.as_mut().unwrap();
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let v: Value = serde_json::from_str(&line).unwrap();
        let tools = v["result"]["tools"].as_array().unwrap();
        let names: Vec<String> = tools
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect();
        (tools.len(), names)
    };
    assert_eq!(count, 104, "tool count");
    for want in [
        "glaze_set_image_path",
        "glaze_render_channel_pack",
        "glaze_set_channel_pack",
        "glaze_bake_mesh_uv",
    ] {
        assert!(names.iter().any(|n| n == want), "missing tool {want}");
    }

    // Image node path set and clear.
    let project = dir.join("image.glaze");
    std::fs::copy(root().join("examples/materials/v250_image_input.glaze"), &project).unwrap();
    let resp = call(
        &mut server,
        2,
        "glaze_set_image_path",
        json!({
            "path": project.to_string_lossy(),
            "node": "tex_base",
            "image_path": root().join("examples/textures/v250_pattern.png").to_string_lossy(),
            "color_space": "linear",
            "wrap": "clamp"
        }),
    );
    let v = payload(&resp);
    assert_eq!(v["node"], "tex_base");
    assert_eq!(v["cleared"], false);
    assert_eq!(v["color_space"], "linear");
    assert_eq!(v["wrap"], "clamp");
    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(&project).unwrap()).unwrap();
    let tex = saved["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "tex_base")
        .unwrap();
    assert_eq!(tex["params"]["color_space"], "linear");
    assert_eq!(tex["params"]["wrap"], "clamp");
    let resp = call(
        &mut server,
        3,
        "glaze_set_image_path",
        json!({"path": project.to_string_lossy(), "node": "tex_base", "image_path": ""}),
    );
    let v = payload(&resp);
    assert_eq!(v["cleared"], true);
    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(&project).unwrap()).unwrap();
    let tex = saved["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "tex_base")
        .unwrap();
    assert_eq!(tex["params"]["path"], "");
    // Non-image nodes are refused.
    let resp = call(
        &mut server,
        4,
        "glaze_set_image_path",
        json!({"path": project.to_string_lossy(), "node": "material", "image_path": "x.png"}),
    );
    assert_eq!(resp["result"]["isError"].as_bool(), Some(true), "{resp}");

    // Channel pack: save a pack in the document, then render it.
    let pack_project = dir.join("pack.glaze");
    std::fs::copy(
        root().join("examples/materials/v250_channel_pack.glaze"),
        &pack_project,
    )
    .unwrap();
    let resp = call(
        &mut server,
        5,
        "glaze_set_channel_pack",
        json!({
            "path": pack_project.to_string_lossy(),
            "r": "basecolor",
            "g": "roughness",
            "b": "metallic",
            "a": "ao",
            "invert_b": true,
            "bit_depth": 16,
            "enabled": true
        }),
    );
    let v = payload(&resp);
    assert_eq!(v["channel_pack"]["bit_depth"], 16);
    assert_eq!(v["channel_pack"]["b"]["invert"], true);
    assert_eq!(v["channel_pack"]["a"]["source"], "ao");
    let packed = dir.join("packed.png");
    let resp = call(
        &mut server,
        6,
        "glaze_render_channel_pack",
        json!({
            "path": pack_project.to_string_lossy(),
            "out": packed.to_string_lossy(),
            "size": 64
        }),
    );
    let v = payload(&resp);
    assert_eq!(v["resolution"], 64);
    assert_eq!(v["bit_depth"], 16);
    assert_eq!(v["bytes"].as_u64().unwrap(), std::fs::metadata(&packed).unwrap().len());
    let png = std::fs::read(&packed).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(png[24], 16, "16-bit PNG");
    // Render-time overrides without saving.
    let packed8 = dir.join("packed8.png");
    let resp = call(
        &mut server,
        7,
        "glaze_render_channel_pack",
        json!({
            "path": pack_project.to_string_lossy(),
            "out": packed8.to_string_lossy(),
            "size": 64,
            "bit_depth": 8,
            "r": "height",
            "g": "",
            "b": "",
            "a": ""
        }),
    );
    let v = payload(&resp);
    assert_eq!(v["bit_depth"], 8);
    assert_eq!(v["channels"][0]["source"], "height");
    assert_eq!(v["channels"][3]["constant"], 1.0);
    let png = std::fs::read(&packed8).unwrap();
    assert_eq!(png[24], 8);
    // A bad source is rejected by validation.
    let resp = call(
        &mut server,
        8,
        "glaze_set_channel_pack",
        json!({"path": pack_project.to_string_lossy(), "r": "not_a_map"}),
    );
    assert_eq!(resp["result"]["isError"].as_bool(), Some(true), "{resp}");

    // Bake to mesh UVs with coverage report, then with a cage.
    let mesh = root().join("examples/meshes/v230_notched_block.obj");
    let uv_out = dir.join("uv");
    let resp = call(
        &mut server,
        9,
        "glaze_bake_mesh_uv",
        json!({
            "path": root().join("examples/materials/brick_wall.glaze").to_string_lossy(),
            "mesh": mesh.to_string_lossy(),
            "out_dir": uv_out.to_string_lossy(),
            "size": 128,
            "padding": 3
        }),
    );
    let v = payload(&resp);
    let report = &v["report"];
    assert_eq!(report["format"], "glaze-mesh-bake");
    assert_eq!(report["layout"], "mesh");
    assert_eq!(report["size"], 128);
    assert_eq!(report["triangles"], 128);
    assert!(report["coverage_percent"].as_f64().unwrap() > 10.0, "{report}");
    assert_eq!(report["files"].as_array().unwrap().len(), 5);
    for map in ["basecolor", "normal", "roughness", "metalness", "ao"] {
        assert!(uv_out.join(format!("{map}.png")).is_file(), "missing {map}.png");
    }
    assert!(uv_out.join("mesh-bake.json").is_file());
    let cage_out = dir.join("cage");
    let resp = call(
        &mut server,
        10,
        "glaze_bake_mesh_uv",
        json!({
            "path": root().join("examples/materials/brick_wall.glaze").to_string_lossy(),
            "mesh": mesh.to_string_lossy(),
            "cage": mesh.to_string_lossy(),
            "cage_offset": 0.01,
            "out_dir": cage_out.to_string_lossy(),
            "size": 64
        }),
    );
    let v = payload(&resp);
    assert_eq!(v["report"]["layout"], "cage");
    assert!(v["report"]["cage_hits"].as_u64().unwrap() > 0, "{v}");
    let _ = server.kill();
    let _ = std::fs::remove_dir_all(&dir);
}
