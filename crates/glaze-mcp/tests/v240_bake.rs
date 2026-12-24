//! v2.4.0 MCP tests: bake tool and queue auth token pass-through.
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

#[test]
fn mcp_bake_texture_set_writes_png_exr_and_reports_bytes_and_time() {
    let dir = std::env::temp_dir().join(format!("glaze-v240-mcp-bake-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut server = Command::new(env!("CARGO_BIN_EXE_glaze-mcp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let list = {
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
        assert_eq!(tools.len(), 101, "tool count");
        assert!(tools.iter().any(|t| t["name"] == "glaze_bake_texture_set"));
        tools.len()
    };
    assert_eq!(list, 101);

    let out_dir = dir.join("set");
    let resp = call(
        &mut server,
        2,
        "glaze_bake_texture_set",
        json!({
            "path": root().join("examples/materials/enamel_paint.glaze").to_string_lossy(),
            "out_dir": out_dir.to_string_lossy(),
            "preset": "draft",
            "format": "both"
        }),
    );
    assert_ne!(resp["result"]["isError"].as_bool(), Some(true), "bake failed: {resp}");
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    let v: Value = serde_json::from_str(text).unwrap();
    let report = &v["report"];
    assert_eq!(report["resolution"], 256);
    assert_eq!(report["exr_tiled"], true);
    assert_eq!(report["files"].as_array().unwrap().len(), 10);
    assert!(report["total_bytes"].as_u64().unwrap() > 0);
    assert!(report["total_ms"].as_f64().unwrap() > 0.0);
    for file in ["basecolor.png", "normal.png", "roughness.png", "metalness.png", "ao.png", "basecolor.exr", "normal.exr", "roughness.exr", "metalness.exr", "ao.exr", "bake.json"] {
        assert!(out_dir.join(file).is_file(), "missing {file}");
    }
    let _ = server.kill();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mcp_queue_auth_token_and_retry_args_run_local_workers() {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v240-mcp-queue-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    std::fs::copy(
        root().join("examples/materials/marble.glaze"),
        dir.join("docs/marble.glaze"),
    )
    .unwrap();
    let q = dir.join("jobs.json");
    std::fs::write(
        &q,
        r#"{"format":"glaze-queue","version":1,"jobs":[{"id":"a","document":"docs/marble.glaze","out":"out/a","target":"generic","format":"png8","size":64,"maps":["basecolor"]}]}"#,
    )
    .unwrap();
    let mut server = Command::new(env!("CARGO_BIN_EXE_glaze-mcp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let resp = call(
        &mut server,
        1,
        "glaze_queue_run",
        json!({
            "path": q.to_string_lossy(),
            "workers": 2,
            "auth_token": "mcp-token",
            "retry_attempts": 3,
            "retry_base_ms": 25
        }),
    );
    assert_ne!(resp["result"]["isError"].as_bool(), Some(true), "queue failed: {resp}");
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    let v: Value = serde_json::from_str(text).unwrap();
    assert_eq!(v["ok"], 1, "{v}");
    assert!(
        !v["workers"].as_array().unwrap().is_empty(),
        "at least one worker must register: {v}"
    );
    assert_eq!(v["tiles_total"], 4);
    assert_eq!(v["tiles_done"], 4);
    let _ = server.kill();
    let _ = std::fs::remove_dir_all(&dir);
}
