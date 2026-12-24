//! v2.7.0 MCP tests: glaze_batch resume and log_dir options.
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
    assert_ne!(resp["result"]["isError"].as_bool(), Some(true), "tool failed: {resp}");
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
fn mcp_batch_exposes_resume_and_log_dir() {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v270-mcp-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let project = root().join("examples/materials/brick_wall.glaze");
    let out = dir.join("out");
    let logs = dir.join("logs");
    let manifest = dir.join("jobs.json");
    std::fs::write(
        &manifest,
        json!({"jobs":[{"id":"brick","project":project.display().to_string(),"out":out.display().to_string(),"target":"generic","format":"png8","size":64}]}).to_string(),
    )
    .unwrap();
    let mut server = spawn();
    let base = json!({"manifest": manifest.display().to_string(), "log_dir": logs.display().to_string()});
    let first = payload(&call(&mut server, 1, "glaze_batch", base.clone()));
    assert_eq!(first["report"]["ok"].as_u64(), Some(1));
    assert_eq!(first["report"]["jobs"][0]["resumed"].as_bool().unwrap_or(false), false);
    assert!(logs.is_dir(), "log_dir was not created");
    assert_eq!(std::fs::read_dir(&logs).unwrap().count(), 1);
    let mut resumed = base;
    resumed["resume"] = json!(true);
    let second = payload(&call(&mut server, 2, "glaze_batch", resumed));
    assert_eq!(second["report"]["ok"].as_u64(), Some(1));
    assert_eq!(second["report"]["jobs"][0]["resumed"].as_bool(), Some(true));
    let _ = server.kill();
    let _ = server.wait();
    let _ = std::fs::remove_dir_all(&dir);
}
