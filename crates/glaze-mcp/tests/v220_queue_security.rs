//! v2.2.0 MCP queue security pass-through: secret and TLS options.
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
fn mcp_queue_run_with_secret_and_tls_workers() {
    let dir = std::env::temp_dir().join(format!("glaze-v220-mcp-qsec-{}", std::process::id()));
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
    let (cert, key) =
        glaze_core::queue_dist::generate_self_signed_cert(&dir.join("tls"), "localhost").unwrap();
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
            "secret": "mcp-secret",
            "tls_cert": cert.to_string_lossy(),
            "tls_key": key.to_string_lossy(),
            "tls_server_name": "localhost"
        }),
    );
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    let v: Value = serde_json::from_str(text).unwrap();
    assert_eq!(v["ok"], 1, "{v}");
    assert_eq!(v["workers"].as_array().unwrap().len(), 2, "{v}");
    assert_eq!(v["tiles_total"], 4);
    assert_eq!(v["tiles_done"], 4);
    let _ = server.kill();
    let _ = std::fs::remove_dir_all(&dir);
}
