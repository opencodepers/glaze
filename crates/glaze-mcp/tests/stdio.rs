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
    assert_eq!(tools.len(), 26, "MCP tool count");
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
        "glaze_preview",
        "glaze_tile_check",
        "glaze_export",
        "glaze_list_export_targets",
        "glaze_export_interchange",
        "glaze_read_material",
        "glaze_import_material",
    ] {
        assert!(names.contains(&required), "missing tool {required}");
    }

    let nodes = tool_result_text(by_id(3));
    assert_eq!(nodes["nodes"].as_array().unwrap().len(), 74);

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
    assert_eq!(presets["presets"].as_array().unwrap().len(), 13);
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
