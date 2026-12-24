//! v2.8.0 MCP tests: glaze_cache tool reports and clears the on-disk image cache.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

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
    assert_ne!(resp["result"]["isError"].as_bool(), Some(true), "tool failed: {resp}");
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    serde_json::from_str(text).unwrap_or_else(|e| panic!("bad tool JSON ({e}): {text}"))
}

#[test]
fn mcp_cache_tool_info_and_clear() {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v280-mcp-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let cache = dir.join("image-cache");
    std::fs::create_dir_all(&cache).unwrap();
    let entry = cache.join(format!("{}.gzc", "a".repeat(64)));
    std::fs::write(&entry, b"fake entry bytes").unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let project = root.join("examples/materials/v260_image_relative.glaze");
    let mut server = Command::new(env!("CARGO_BIN_EXE_glaze-mcp"))
        .env("GLAZE_IMAGE_CACHE_DIR", &cache)
        .env("GLAZE_INCREMENTAL_CACHE_DIR", dir.join("incremental"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let info = payload(&call(&mut server, 1, "glaze_cache", json!({"action": "info"})));
    assert_eq!(info["dir"].as_str(), Some(cache.to_string_lossy().as_ref()));
    assert_eq!(info["files"].as_u64(), Some(1));
    assert!(info["bytes"].as_u64().unwrap() >= 16);
    assert!(info["max_bytes"].as_u64().unwrap() > 0);
    // Evaluate through MCP to populate the real cache entry.
    let ev = payload(&call(
        &mut server,
        2,
        "glaze_eval_device",
        json!({"path": project.to_string_lossy(), "size": 64, "device": "cpu"}),
    ));
    assert!(ev["resolution"].as_u64().is_some(), "{ev}");
    let info = payload(&call(&mut server, 3, "glaze_cache", json!({"action": "info"})));
    assert!(info["files"].as_u64().unwrap() >= 1);
    let cleared = payload(&call(&mut server, 4, "glaze_cache", json!({"action": "clear"})));
    assert_eq!(cleared["action"].as_str(), Some("clear"));
    assert!(cleared["cleared"]["files_removed"].as_u64().unwrap() >= 1);
    assert!(cleared["cleared"]["bytes_removed"].as_u64().unwrap() >= 16);
    assert_eq!(cleared["info"]["files"].as_u64(), Some(0));
    assert_eq!(cleared["info"]["bytes"].as_u64(), Some(0));
    let bad = call(&mut server, 5, "glaze_cache", json!({"action": "nope"}));
    assert_eq!(bad["result"]["isError"].as_bool(), Some(true));
    let _ = server.kill();
    let _ = std::fs::remove_dir_all(&dir);
}
