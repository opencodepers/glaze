//! v2.6.0 MCP tests: plugin pack registry tools (import, list, export) and
//! layer flatten / image portability tool coverage.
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
fn mcp_plugin_pack_tools_import_list_export() {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v260-mcp-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let lib = dir.join("library");
    let lib2 = dir.join("library2");
    let export_a = dir.join("export-a");
    let export_b = dir.join("export-b");
    std::fs::create_dir_all(&dir).unwrap();
    let mut server = spawn();
    {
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
            (names.len(), names)
        };
        assert_eq!(count, 104, "v2.8.0 MCP tool count");
        for name in [
            "glaze_plugin_pack_list",
            "glaze_plugin_pack_import",
            "glaze_plugin_pack_export",
            "glaze_flatten_layers",
            "glaze_eval_incremental",
        ] {
            assert!(names.iter().any(|n| n == name), "missing tool {name}");
        }
        let studio = root().join("examples/packs/studio");
        let studio_s = studio.to_str().unwrap();
        let lib_s = lib.to_str().unwrap();
        let lib2_s = lib2.to_str().unwrap();
        let export_a_s = export_a.to_str().unwrap();
        let export_b_s = export_b.to_str().unwrap();

        // Import.
        let imported = payload(&call(
            &mut server,
            2,
            "glaze_plugin_pack_import",
            json!({"path": studio_s, "library_dir": lib_s}),
        ));
        assert_eq!(imported["imported"], true);
        assert_eq!(imported["pack"]["id"], "studio");
        assert_eq!(imported["pack"]["version"], "1.0.0");
        assert_eq!(
            imported["pack"]["source"],
            std::fs::canonicalize(&studio).unwrap().display().to_string()
        );
        assert_eq!(imported["registry_entry"]["plugins"][0]["loaded"], true);
        assert!(imported["skipped"].as_array().unwrap().is_empty());

        // List registry.
        let reg = payload(&call(
            &mut server,
            3,
            "glaze_plugin_pack_list",
            json!({"library_dir": lib_s}),
        ));
        assert_eq!(reg["pack_count"], 1);
        assert_eq!(reg["packs"][0]["id"], "studio");
        assert_eq!(reg["packs"][0]["version"], "1.0.0");
        assert_eq!(
            reg["packs"][0]["source"],
            std::fs::canonicalize(&studio).unwrap().display().to_string()
        );
        assert_eq!(reg["packs"][0]["plugins"][0]["nodes"][0], "plugin_studio_tiles");

        // Disable → registry reports skip reason.
        let disabled = call(
            &mut server,
            4,
            "glaze_disable_pack",
            json!({"id": "studio", "library_dir": lib_s}),
        );
        assert_ne!(disabled["result"]["isError"].as_bool(), Some(true));
        let reg = payload(&call(
            &mut server,
            5,
            "glaze_plugin_pack_list",
            json!({"library_dir": lib_s}),
        ));
        assert_eq!(reg["packs"][0]["enabled"], false);
        assert_eq!(reg["packs"][0]["plugins"][0]["loaded"], false);
        assert!(reg["packs"][0]["plugins"][0]["skip_reason"]
            .as_str()
            .unwrap()
            .contains("disabled"));
        assert_eq!(reg["skipped"][0]["plugin"], "studio_tiles");
        let enabled = call(
            &mut server,
            6,
            "glaze_enable_pack",
            json!({"id": "studio", "library_dir": lib_s}),
        );
        assert_ne!(enabled["result"]["isError"].as_bool(), Some(true));

        // Export twice: deterministic.
        let ea = payload(&call(
            &mut server,
            7,
            "glaze_plugin_pack_export",
            json!({"id": "studio", "out_dir": export_a_s, "library_dir": lib_s}),
        ));
        let eb = payload(&call(
            &mut server,
            8,
            "glaze_plugin_pack_export",
            json!({"id": "studio", "out_dir": export_b_s, "library_dir": lib_s}),
        ));
        assert_eq!(ea["valid"], true);
        assert_eq!(ea["version"], "1.0.0");
        assert_eq!(ea["files"], eb["files"]);
        for rel in ea["files"].as_array().unwrap() {
            let rel = rel.as_str().unwrap();
            assert_eq!(
                std::fs::read(export_a.join(rel)).unwrap(),
                std::fs::read(export_b.join(rel)).unwrap(),
                "exported '{rel}' differs"
            );
        }
        // Export into the same folder again is an error result.
        let again = call(
            &mut server,
            9,
            "glaze_plugin_pack_export",
            json!({"id": "studio", "out_dir": export_a_s, "library_dir": lib_s}),
        );
        assert_eq!(again["result"]["isError"].as_bool(), Some(true));

        // Import the exported folder into another library.
        let imported2 = payload(&call(
            &mut server,
            10,
            "glaze_plugin_pack_import",
            json!({"path": export_a_s, "library_dir": lib2_s}),
        ));
        assert_eq!(imported2["pack"]["id"], "studio");
        assert_eq!(imported2["pack"]["version"], "1.0.0");
        assert_eq!(
            imported2["pack"]["source"],
            std::fs::canonicalize(&export_a).unwrap().display().to_string()
        );

        // Invalid pack import is rejected with the reason.
        let bad = dir.join("bad-pack");
        let src = root().join("examples/packs/studio");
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
        copy_dir(&src, &bad);
        let manifest = bad.join("pack.json");
        let mut v: Value =
            serde_json::from_str(&std::fs::read_to_string(&manifest).unwrap()).unwrap();
        v["unknown_thing"] = json!(1);
        std::fs::write(&manifest, serde_json::to_string_pretty(&v).unwrap()).unwrap();
        let rejected = call(
            &mut server,
            11,
            "glaze_plugin_pack_import",
            json!({"path": bad.to_str().unwrap(), "library_dir": lib2_s}),
        );
        assert_eq!(rejected["result"]["isError"].as_bool(), Some(true));
        let txt = serde_json::to_string(&rejected).unwrap().to_lowercase();
        assert!(txt.contains("unknown"), "rejection reason: {txt}");
    }
    let _ = server.kill();
    let _ = server.wait();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mcp_flatten_layers_tool_produces_baked_material() {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v260-mcp-flatten-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let live = dir.join("live.glaze");
    std::fs::copy(root().join("examples/materials/layered_stone_wall.glaze"), &live).unwrap();
    let flat = dir.join("flat.glaze");
    let mut server = spawn();
    {
        let resp = call(
            &mut server,
            2,
            "glaze_flatten_layers",
            json!({"path": live.to_str().unwrap(), "out_path": flat.to_str().unwrap()}),
        );
        let v = payload(&resp);
        assert_eq!(v["report"]["nodes_after"], 1);
        assert_eq!(v["report"]["connections_after"], 0);
        let text = std::fs::read_to_string(&flat).unwrap();
        let parsed: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed["nodes"].as_array().unwrap().len(), 1);
        assert_eq!(parsed["nodes"][0]["type"], "baked_material");
    }
    let _ = server.kill();
    let _ = server.wait();
    let _ = std::fs::remove_dir_all(&dir);
}
