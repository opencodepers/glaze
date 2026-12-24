//! v3.0.0 MCP checks: the threads argument, tool schema exposure, and cache
//! hit/miss/threads reporting from glaze_eval_incremental.

use serde_json::json;
use std::path::PathBuf;

#[test]
fn mcp_tools_accept_threads_and_report_cache_stats() {
    let dir: PathBuf = std::env::temp_dir().join(format!(
        "glaze-mcp-v300-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cache = dir.join("cache");
    std::env::set_var("GLAZE_INCREMENTAL_CACHE_DIR", &cache);
    let project = dir.join("demo.glaze");
    let project_s = project.to_string_lossy().to_string();

    // Every tool schema exposes the optional threads argument.
    let defs = glaze_mcp::tool_definitions();
    for def in &defs {
        assert!(
            def["inputSchema"]["properties"].get("threads").is_some(),
            "tool {} must accept threads: {def}",
            def["name"]
        );
    }

    let created = glaze_mcp::call_tool(
        "glaze_create_project",
        &json!({"path": project_s, "preset": "painted_metal", "resolution": 64}),
    );
    assert!(created.is_ok(), "{created:?}");

    let cold = glaze_mcp::call_tool(
        "glaze_eval_incremental",
        &json!({"path": project_s, "size": 64, "passes": 1, "threads": 2}),
    )
    .expect("cold eval_incremental");
    assert_eq!(cold["threads_used"], 2, "{cold}");
    assert_eq!(cold["passes"][0]["threads_used"], 2, "{cold}");
    assert!(cold["passes"][0]["cache_misses"].as_u64().unwrap() > 0, "{cold}");
    assert_eq!(cold["memory"]["threads_used"], 2, "{cold}");

    let warm = glaze_mcp::call_tool(
        "glaze_eval_incremental",
        &json!({"path": project_s, "size": 64, "passes": 1, "threads": 3}),
    )
    .expect("warm eval_incremental");
    assert_eq!(warm["threads_used"], 3, "{warm}");
    assert_eq!(warm["passes"][0]["threads_used"], 3, "{warm}");
    assert!(warm["passes"][0]["cache_hits"].as_u64().unwrap() > 0, "{warm}");
    assert_eq!(warm["memory"]["threads_used"], 3, "{warm}");

    // An invalid thread count is rejected.
    let bad = glaze_mcp::call_tool(
        "glaze_eval_incremental",
        &json!({"path": project_s, "size": 64, "passes": 1, "threads": 0}),
    );
    assert!(bad.is_err(), "threads 0 must be rejected: {bad:?}");

    // The per-call override is restored afterwards.
    assert_eq!(glaze_core::eval::threads_override(), None);
    std::env::remove_var("GLAZE_INCREMENTAL_CACHE_DIR");
    let _ = std::fs::remove_dir_all(&dir);
}
