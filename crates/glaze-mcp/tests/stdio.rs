#![allow(clippy::bool_assert_comparison)]
//! Drives the standalone `glaze-mcp` binary over stdio exactly as an MCP client would.
//! Export is run with previews disabled so the test needs no GPU.

use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn send(stdin: &mut impl Write, msg: &Value) {
    writeln!(stdin, "{msg}").unwrap();
}

fn tool_result_text(resp: &Value) -> Value {
    resp["result"]["structuredContent"].clone()
}

#[test]
fn stdio_server_speaks_jsonrpc_and_runs_tools() {
    let dir: PathBuf = std::env::temp_dir().join(format!("glaze-mcp-stdio-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let project = dir.join("demo.glaze");
    let out_dir = dir.join("maps");
    let project_s = project.to_str().unwrap();
    let out_s = out_dir.to_str().unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_glaze-mcp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn glaze-mcp");
    {
        let stdin = child.stdin.as_mut().unwrap();
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"glaze_list_nodes","arguments":{}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"glaze_create_project","arguments":{"path":project_s,"preset":"cobblestone","resolution":128}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"glaze_validate_project","arguments":{"path":project_s}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"glaze_add_node","arguments":{"path":project_s,"id":"extra","type":"uniform","params":{"value":0.25}}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"glaze_set_param","arguments":{"path":project_s,"node":"extra","param":"value","value":0.5}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"glaze_tile_check","arguments":{"path":project_s,"size":96}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"glaze_export","arguments":{"path":project_s,"out_dir":out_s,"size":64,"previews":false}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"glaze_connect","arguments":{"path":project_s,"from_node":"extra","from_port":"out","to_node":"material","to_port":"does_not_exist"}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"glaze_missing","arguments":{}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":12,"method":"no/such/method"}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"glaze_project_info","arguments":{"path":project_s}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"glaze_list_presets","arguments":{}}}),
        );
    }
    let output = child.wait_with_output().expect("wait for server");
    assert!(
        output.status.success(),
        "server exited non-zero: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let responses: Vec<Value> = stdout
        .lines()
        .map(|l| serde_json::from_str(l).expect("each stdout line is JSON"))
        .collect();
    assert_eq!(
        responses.len(),
        14,
        "initialize + 14 requests, one notification has no reply: {stdout}"
    );
    let by_id = |id: u64| {
        responses
            .iter()
            .find(|r| r["id"] == id)
            .unwrap_or_else(|| panic!("no response id {id}"))
    };

    let init = by_id(1);
    assert_eq!(init["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(init["result"]["serverInfo"]["name"], "glaze");
    assert!(init["result"]["capabilities"]["tools"].is_object());

    let tools = by_id(2)["result"]["tools"].as_array().unwrap().clone();
    assert_eq!(tools.len(), 103, "MCP tool count");
    let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    for required in [
        "glaze_list_nodes",
        "glaze_get_node",
        "glaze_list_presets",
        "glaze_create_project",
        "glaze_read_project",
        "glaze_project_info",
        "glaze_validate_project",
        "glaze_add_node",
        "glaze_remove_node",
        "glaze_set_param",
        "glaze_connect",
        "glaze_disconnect",
        "glaze_update_project",
        "glaze_list_layers",
        "glaze_add_layer",
        "glaze_remove_layer",
        "glaze_reorder_layer",
        "glaze_set_layer",
        "glaze_render",
        "glaze_eval_device",
        "glaze_flatten_layers",
        "glaze_preview",
        "glaze_tile_check",
        "glaze_export",
        "glaze_list_export_targets",
        "glaze_export_interchange",
        "glaze_read_material",
        "glaze_import_material",
        "glaze_list_plugins",
        "glaze_validate_plugin",
        "glaze_create_group",
        "glaze_expand_group",
        "glaze_scan_library",
        "glaze_list_library",
        "glaze_get_library_entry",
        "glaze_create_project_from_library",
        "glaze_export_mesh",
        "glaze_animate",
        "glaze_library",
        "glaze_batch",
        "glaze_verify_pack",
        "glaze_queue_run",
    ] {
        assert!(names.contains(&required), "missing tool {required}");
    }

    let nodes = tool_result_text(by_id(3));
    assert_eq!(nodes["nodes"].as_array().unwrap().len(), 123);

    assert_ne!(by_id(4)["result"]["isError"], true);
    let validation = tool_result_text(by_id(5));
    assert_eq!(validation["valid"], true, "preset validates: {validation}");
    assert_ne!(by_id(6)["result"]["isError"], true);
    assert_ne!(by_id(7)["result"]["isError"], true);
    let tiled = tool_result_text(by_id(8));
    assert_eq!(tiled["seamless"], true);
    let exported = tool_result_text(by_id(9));
    assert_eq!(
        exported["manifest"]["files"].as_array().unwrap().len(),
        7,
        "export result: {exported}"
    );
    assert!(exported["preview_lit"].is_null());
    assert!(out_dir.join("manifest.json").exists());
    assert!(out_dir.join("height.png").exists());
    assert_eq!(
        by_id(10)["result"]["isError"],
        true,
        "bad port must be a tool error"
    );
    let bad_connect = by_id(10)["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        bad_connect.contains("E_VALIDATION"),
        "tool error text carries code: {bad_connect}"
    );
    assert_eq!(by_id(11)["error"]["code"], -32602, "unknown tool");
    assert_eq!(by_id(12)["error"]["code"], -32601, "unknown method");
    let info = tool_result_text(by_id(13));
    assert_eq!(info["node_count"], project_nodes(&project));
    let presets = tool_result_text(by_id(14));
    assert_eq!(presets["presets"].as_array().unwrap().len(), 26);
    let _ = std::fs::remove_dir_all(&dir);
}

fn project_nodes(path: &std::path::Path) -> u64 {
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    doc["nodes"].as_array().unwrap().len() as u64
}

#[test]
fn mcp_drives_new_mask_and_scatter_nodes() {
    let dir: PathBuf = std::env::temp_dir().join(format!("glaze-mcp-v030-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let project = dir.join("new.glaze");
    let out_dir = dir.join("maps");
    let project_s = project.to_str().unwrap();
    let out_s = out_dir.to_str().unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_glaze-mcp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn glaze-mcp");
    {
        let stdin = child.stdin.as_mut().unwrap();
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"glaze_list_nodes","arguments":{"category":"mask"}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"glaze_get_node","arguments":{"id":"tile_generator"}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"glaze_create_project","arguments":{"path":project_s,"preset":"terrazzo_tiles","resolution":96}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"glaze_add_node","arguments":{"path":project_s,"id":"scatter2","type":"scatter_points","params":{"scale":9,"radius":0.14,"shape":"star","seed":5}}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"glaze_add_node","arguments":{"path":project_s,"id":"scan","type":"histogram_scan","params":{"position":0.4,"contrast":0.3}}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"glaze_connect","arguments":{"path":project_s,"from_node":"chips","from_port":"mask","to_node":"scan","to_port":"in"}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"glaze_add_node","arguments":{"path":project_s,"id":"wear","type":"edge_wear","params":{"radius":5,"wear":0.6}}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"glaze_connect","arguments":{"path":project_s,"from_node":"chips","from_port":"mask","to_node":"wear","to_port":"in"}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"glaze_connect","arguments":{"path":project_s,"from_node":"wear","from_port":"out","to_node":"scan","to_port":"in"}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"glaze_tile_check","arguments":{"path":project_s,"size":96}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"glaze_export","arguments":{"path":project_s,"out_dir":out_s,"size":64,"previews":false}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"glaze_project_info","arguments":{"path":project_s}}}),
        );
    }
    let output = child.wait_with_output().expect("wait for server");
    assert!(
        output.status.success(),
        "server exited non-zero: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let responses: Vec<Value> = stdout
        .lines()
        .map(|l| serde_json::from_str(l).expect("json line"))
        .collect();
    let by_id = |id: u64| {
        responses
            .iter()
            .find(|r| r["id"] == id)
            .unwrap_or_else(|| panic!("no response id {id}"))
    };

    let masks = tool_result_text(by_id(2));
    assert_eq!(
        masks["nodes"].as_array().unwrap().len(),
        9,
        "MCP mask category listing"
    );
    let tile = tool_result_text(by_id(3));
    assert_eq!(tile["id"], "tile_generator");
    assert_eq!(
        tile["example"].is_string(),
        true,
        "new nodes expose an example through MCP"
    );
    for id in 4..=10u64 {
        assert_ne!(
            by_id(id)["result"]["isError"],
            true,
            "request {id} failed: {}",
            by_id(id)
        );
    }
    let tiled = tool_result_text(by_id(11));
    assert_eq!(
        tiled["seamless"], true,
        "project with new nodes tiles: {tiled}"
    );
    let exported = tool_result_text(by_id(12));
    assert_eq!(exported["manifest"]["files"].as_array().unwrap().len(), 7);
    assert!(out_dir.join("height.png").exists());
    let info = tool_result_text(by_id(13));
    assert_eq!(info["node_count"], project_nodes(&project));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mcp_validates_plugins_and_creates_and_expands_groups() {
    let dir: PathBuf = std::env::temp_dir().join(format!("glaze-mcp-v060-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let plugins_dir = dir.join("plugins");
    std::fs::create_dir_all(&plugins_dir).unwrap();
    let workspace_plugin =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/plugin_checker_tile.json");
    let plugin_s = workspace_plugin.to_str().unwrap();
    let project = dir.join("group_source.glaze");
    let preset =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/materials/brick_wall.glaze");
    let source_text = std::fs::read_to_string(&preset).unwrap();
    std::fs::write(&project, source_text).unwrap();
    let project_s = project.to_str().unwrap();
    let out_flat = dir.join("flat.glaze");
    let out_flat_s = out_flat.to_str().unwrap();
    let grouped = dir.join("grouped.glaze");
    let grouped_s = grouped.to_str().unwrap();
    let bad = dir.join("bad.json");
    std::fs::write(
        &bad,
        r#"{"format":"glaze-plugin","version":1,"id":"bad_one","unknown":1,"nodes":[]}"#,
    )
    .unwrap();
    let bad_s = bad.to_str().unwrap();
    std::fs::copy(&workspace_plugin, plugins_dir.join("good.json")).unwrap();
    std::fs::copy(&bad, plugins_dir.join("bad.json")).unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_glaze-mcp"))
        .env("GLAZE_PLUGINS_DIR", &plugins_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn glaze-mcp");
    {
        let stdin = child.stdin.as_mut().unwrap();
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        );
        // 2: validate good plugin
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"glaze_validate_plugin","arguments":{"path":plugin_s}}}),
        );
        // 3: validate bad plugin
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"glaze_validate_plugin","arguments":{"path":bad_s}}}),
        );
        // 4: list plugins with an installed good file plus a bad file in the folder
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"glaze_list_plugins","arguments":{}}}),
        );
        // 5: create group from brick_raw/bricks into grouped.glaze
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"glaze_create_group","arguments":{"path":project_s,"select":["brick_raw","bricks"],"name":"Brick Core","out_path":grouped_s}}}),
        );
        // 6: list groups in grouped project via read_project
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"glaze_read_project","arguments":{"path":grouped_s}}}),
        );
        // 7: expand groups to flat file
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"glaze_expand_group","arguments":{"path":grouped_s,"out_path":out_flat_s}}}),
        );
        // 8: validate expanded flat project
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"glaze_validate_project","arguments":{"path":out_flat_s}}}),
        );
        // 9: add plugin node to grouped project via glaze_add_node
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"glaze_add_node","arguments":{"path":project_s,"id":"checker","type":"plugin_checker_tile","params":{"cells":5}}}}),
        );
    }
    let output = child.wait_with_output().expect("wait for server");
    assert!(
        output.status.success(),
        "server exited non-zero: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let responses: Vec<Value> = stdout
        .lines()
        .map(|l| serde_json::from_str(l).expect("json line"))
        .collect();
    let by_id = |id: u64| {
        responses
            .iter()
            .find(|r| r["id"] == id)
            .unwrap_or_else(|| panic!("no response id {id}: {stdout}"))
    };
    let good = tool_result_text(by_id(2));
    assert_eq!(good["valid"], true, "{good}");
    assert_eq!(good["plugin_id"], "cudic_checker_tile");
    assert_eq!(good["nodes"][0]["id"], "plugin_checker_tile");
    let bad_result = tool_result_text(by_id(3));
    assert_eq!(bad_result["valid"], false, "{bad_result}");
    assert!(
        bad_result["errors"][0]
            .as_str()
            .unwrap()
            .contains("unknown spec field 'unknown'"),
        "{bad_result}"
    );
    let listed = tool_result_text(by_id(4));
    assert_eq!(listed["plugin_count"], 1, "{listed}");
    assert_eq!(listed["node_count"], 1);
    assert_eq!(listed["issue_count"], 1);
    assert!(listed["issues"][0]["message"]
        .as_str()
        .unwrap()
        .contains("unknown spec field 'unknown'"));
    let created = tool_result_text(by_id(5));
    assert_eq!(created["valid"], true, "{created}");
    assert_eq!(created["group_id"], "brick_core");
    assert_eq!(created["node_id"], "brick_core_node");
    assert!(!created["outputs"].as_array().unwrap().is_empty());
    assert!(grouped.exists());
    let read = tool_result_text(by_id(6));
    assert_eq!(read["valid"], true, "{read}");
    assert_eq!(read["project"]["version"], 6);
    assert_eq!(read["project"]["groups"].as_array().unwrap().len(), 1);
    let expanded = tool_result_text(by_id(7));
    assert_eq!(expanded["saved"], true, "{expanded}");
    assert_eq!(expanded["group_instances"], 1);
    assert!(expanded["node_ids"].as_array().unwrap().len() > 5);
    assert!(out_flat.exists());
    let flat_valid = tool_result_text(by_id(8));
    assert_eq!(flat_valid["valid"], true, "{flat_valid}");
    let added = tool_result_text(by_id(9));
    assert_eq!(added["valid"], true, "{added}");
    assert_eq!(added["type"], "plugin_checker_tile");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mcp_scans_lists_gets_and_creates_from_library() {
    let dir: PathBuf = std::env::temp_dir().join(format!("glaze-mcp-v070-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let source_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/library")
        .canonicalize()
        .expect("examples/library exists");
    let source_s = source_dir.to_str().unwrap();
    let library_dir = dir.join("library");
    let library_s = library_dir.to_str().unwrap();
    let out_project = dir.join("from_library.glaze");
    let out_s = out_project.to_str().unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_glaze-mcp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn glaze-mcp");
    {
        let stdin = child.stdin.as_mut().unwrap();
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        );
        // 2: scan built-in presets plus examples/library into a temp library folder.
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"glaze_scan_library","arguments":{"source_dir":source_s,"library_dir":library_s}}}),
        );
        // 3: search by text.
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"glaze_list_library","arguments":{"library_dir":library_s,"query":"brick"}}}),
        );
        // 4: filter saved groups.
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"glaze_list_library","arguments":{"library_dir":library_s,"category":"group"}}}),
        );
        // 5: get one entry's metadata.
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"glaze_get_library_entry","arguments":{"library_dir":library_s,"id":"preset:brick_wall"}}}),
        );
        // 6: create a new project from that library entry.
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"glaze_create_project_from_library","arguments":{"library_dir":library_s,"id":"preset:brick_wall","path":out_s}}}),
        );
        // 7: get a missing entry is a clean tool error.
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"glaze_get_library_entry","arguments":{"library_dir":library_s,"id":"preset:does_not_exist"}}}),
        );
    }
    let output = child.wait_with_output().expect("wait for server");
    assert!(
        output.status.success(),
        "server exited non-zero: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let responses: Vec<Value> = stdout
        .lines()
        .map(|l| serde_json::from_str(l).expect("json line"))
        .collect();
    let by_id = |id: u64| {
        responses
            .iter()
            .find(|r| r["id"] == id)
            .unwrap_or_else(|| panic!("no response id {id}: {stdout}"))
    };

    let scanned = tool_result_text(by_id(2));
    assert_eq!(scanned["counts"]["preset"], 26, "{scanned}");
    assert_eq!(scanned["counts"]["project"], 4, "{scanned}");
    assert!(
        scanned["counts"]["group"].as_u64().unwrap() >= 1,
        "{scanned}"
    );
    assert_eq!(scanned["skipped"].as_array().unwrap().len(), 0, "{scanned}");
    assert!(scanned["entries"].as_array().unwrap().len() >= 19);
    assert!(library_dir.join("index.json").is_file());

    let found = tool_result_text(by_id(3));
    assert!(found["count"].as_u64().unwrap() >= 2, "{found}");
    let ids: Vec<&str> = found["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["id"].as_str())
        .collect();
    assert!(ids.contains(&"preset:brick_wall"), "{ids:?}");
    assert!(
        ids.iter().any(|id| id.starts_with("project:brick_sample-")),
        "{ids:?}"
    );

    let groups = tool_result_text(by_id(4));
    assert!(groups["count"].as_u64().unwrap() >= 2, "{groups}");
    let group_entry = &groups["entries"][0];
    assert_eq!(group_entry["kind"], "group", "{group_entry}");
    assert_eq!(group_entry["category"], "group");
    assert!(group_entry["group_id"].is_string(), "{group_entry}");
    assert!(group_entry["group_source"].is_string(), "{group_entry}");

    let got = tool_result_text(by_id(5));
    assert_eq!(got["entry"]["id"], "preset:brick_wall", "{got}");
    assert_eq!(got["entry"]["kind"], "preset");
    assert_eq!(got["entry"]["preset"], "brick_wall");
    assert_eq!(got["entry"]["category"], "preset");
    assert!(got["entry"]["tags"].as_array().unwrap().len() > 1);
    assert!(!got["entry"]["source_hash"].as_str().unwrap().is_empty());
    assert!(got["entry"]["thumbnail_path"]
        .as_str()
        .unwrap()
        .contains("thumbnails"));

    let created = tool_result_text(by_id(6));
    assert_eq!(created["valid"], true, "{created}");
    assert_eq!(created["id"], "preset:brick_wall");
    assert_eq!(created["name"], "Brick Wall");
    assert_eq!(created["kind"], "preset");
    assert!(created["node_count"].as_u64().unwrap() > 5);
    assert!(out_project.is_file());
    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(&out_project).unwrap()).unwrap();
    assert_eq!(saved["version"], 6);
    assert!(!saved["nodes"].as_array().unwrap().is_empty());

    assert_eq!(
        by_id(7)["result"]["isError"],
        true,
        "missing entry is a tool error"
    );
    let missing_text = by_id(7)["result"]["content"][0]["text"].as_str().unwrap();
    assert!(missing_text.contains("does not exist"), "{missing_text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mcp_v200_pack_group_and_queue_tools_work_end_to_end() {
    let dir: PathBuf = std::env::temp_dir().join(format!("glaze-mcp-v200-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let studio = root.join("examples/packs/studio");
    let lib = dir.join("lib");
    let project = dir.join("terrain.glaze");
    std::fs::copy(
        root.join("examples/materials/marble.glaze"),
        dir.join("docs/marble.glaze"),
    )
    .unwrap();
    let queue_path = dir.join("jobs.json");
    std::fs::write(
        &queue_path,
        r#"{"format":"glaze-queue","version":1,"jobs":[{"id":"one","document":"docs/marble.glaze","out":"out/one","target":"generic","format":"png8","size":64,"maps":["basecolor"]}]}"#,
    )
    .unwrap();
    let s = |p: &PathBuf| p.to_string_lossy().to_string();
    let mut child = Command::new(env!("CARGO_BIN_EXE_glaze-mcp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn glaze-mcp");
    {
        let stdin = child.stdin.as_mut().unwrap();
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"glaze_install_pack","arguments":{"path":s(&studio),"library_dir":s(&lib)}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"glaze_list_packs","arguments":{"library_dir":s(&lib)}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"glaze_disable_pack","arguments":{"id":"studio","library_dir":s(&lib)}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"glaze_enable_pack","arguments":{"id":"studio","library_dir":s(&lib)}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"glaze_create_project","arguments":{"path":s(&project),"preset":"terrain_material","resolution":64}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"glaze_edit_group","arguments":{"path":s(&project),"group":"stone_base","action":"rename","name":"Stone Renamed","description":"renamed via MCP"}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"glaze_queue_run","arguments":{"path":s(&queue_path)}}}),
        );
        send(
            stdin,
            &json!({"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"glaze_queue_status","arguments":{"path":s(&queue_path)}}}),
        );
    }
    let output = child.wait_with_output().expect("wait for server");
    assert!(
        output.status.success(),
        "server exited non-zero: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let responses: Vec<Value> = stdout
        .lines()
        .map(|l| serde_json::from_str(l).expect("each stdout line is JSON"))
        .collect();
    let by_id = |id: u64| {
        responses
            .iter()
            .find(|r| r["id"] == id)
            .unwrap_or_else(|| panic!("no response id {id}: {stdout}"))
    };

    let tools = by_id(2)["result"]["tools"].as_array().unwrap().clone();
    assert_eq!(tools.len(), 103, "MCP tool count");
    let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    for required in [
        "glaze_enable_pack",
        "glaze_disable_pack",
        "glaze_edit_group",
        "glaze_queue_run",
        "glaze_queue_status",
    ] {
        assert!(names.contains(&required), "missing tool {required}");
    }

    let installed = tool_result_text(by_id(3));
    assert_eq!(installed["installed"], true, "{installed}");
    assert_eq!(installed["pack"]["id"], "studio");
    assert_eq!(installed["pack"]["plugins"][0]["id"], "studio_tiles");
    let listed = tool_result_text(by_id(4));
    assert_eq!(listed["packs"].as_array().unwrap().len(), 1);
    assert_eq!(listed["packs"][0]["enabled"], true);
    let disabled = tool_result_text(by_id(5));
    assert_eq!(disabled["enabled"], false);
    assert_eq!(disabled["pack"]["enabled"], false);
    let enabled = tool_result_text(by_id(6));
    assert_eq!(enabled["enabled"], true);

    let renamed = tool_result_text(by_id(8));
    assert_eq!(renamed["valid"], true, "{renamed}");
    assert_eq!(renamed["action"], "rename");
    assert_eq!(renamed["group"]["name"], "Stone Renamed");
    assert_eq!(renamed["group"]["description"], "renamed via MCP");
    assert!(project.is_file());

    let ran = tool_result_text(by_id(9));
    assert_eq!(ran["ok"], 1, "{ran}");
    assert_eq!(ran["exit_code"], 0);
    assert!(ran["total_output_bytes"].as_u64().unwrap() > 0);
    let status = tool_result_text(by_id(10));
    assert_eq!(status["jobs"][0]["status"], "ok");
}
