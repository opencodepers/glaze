//! v2.7.0 CLI tests: memory report in render and eval, and the streaming/tiled
//! path selected through GLAZE_EVAL_STREAMING.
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
        "glaze-v270-cli-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
fn run_env(args: &[&str], envs: &[(&str, &str)]) -> (bool, String, String) {
    let mut cmd = Command::new(bin());
    cmd.current_dir(root()).args(args);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let out = cmd.output().unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

#[test]
fn render_reports_streaming_tiled_memory_and_writes_maps() {
    let out = temp_dir("render");
    let (ok, stdout, stderr) = run_env(
        &[
            "render",
            "examples/materials/painted_metal.glaze",
            "--size",
            "512",
            "--no-previews",
            "--out",
            out.to_str().unwrap(),
        ],
        &[("GLAZE_EVAL_STREAMING", "1")],
    );
    assert!(ok, "render failed: {stderr}");
    assert!(
        stdout.contains("Memory: streaming+tiled mode:"),
        "missing streaming memory line:\n{stdout}"
    );
    assert!(
        stdout.contains("0 retained of"),
        "streaming memory report should retain no node outputs:\n{stdout}"
    );
    assert!(
        stdout.contains("peak process RSS") || stdout.contains("peak RSS"),
        "missing peak RSS:\n{stdout}"
    );
    for name in [
        "basecolor.png",
        "height.png",
        "normal.png",
        "roughness.png",
        "metallic.png",
        "ao.png",
        "orm.png",
        "preview_tiled.png",
        "manifest.json",
    ] {
        assert!(out.join(name).is_file(), "missing {name}");
    }
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn eval_json_reports_memory_mode_for_streaming_and_standard() {
    for (env, expected_mode, expect_streaming) in
        [("1", "streaming+tiled", true), ("0", "standard", false)]
    {
        let (ok, stdout, stderr) = run_env(
            &[
                "eval",
                "examples/materials/brick_wall.glaze",
                "--size",
                "128",
                "--json",
            ],
            &[("GLAZE_EVAL_STREAMING", env)],
        );
        assert!(ok, "eval failed: {stderr}");
        let v: Value = serde_json::from_str(&stdout).expect("eval JSON");
        let m = &v["memory"];
        assert_eq!(m["mode"].as_str(), Some(expected_mode), "{stdout}");
        assert_eq!(m["streaming"].as_bool(), Some(expect_streaming), "{stdout}");
        assert_eq!(m["tiled_output"].as_bool(), Some(expect_streaming), "{stdout}");
        assert!(m["material_map_bytes"].as_u64().unwrap() > 0);
        if expect_streaming {
            assert_eq!(m["outputs_retained"].as_u64(), Some(0));
            assert!(m["intermediates_released"].as_u64().unwrap() > 0);
        } else {
            assert!(m["outputs_retained"].as_u64().unwrap() > 0);
        }
        assert_eq!(v["passes"][0]["pass"].as_u64(), Some(0));
    }
}

#[test]
fn batch_logs_and_resume_report_resumed_jobs() {
    let dir = temp_dir("batch");
    let project = root().join("examples/materials/brick_wall.glaze");
    let manifest = dir.join("jobs.json");
    let out = dir.join("out");
    let logs = dir.join("logs");
    let job_json = serde_json::json!({
        "jobs": [{
            "id": "brick",
            "project": project.display().to_string(),
            "out": out.display().to_string(),
            "target": "generic",
            "format": "png8",
            "size": 64
        }]
    })
    .to_string();
    std::fs::write(&manifest, job_json).unwrap();
    let args = [
        "batch",
        "run",
        manifest.to_str().unwrap(),
        "--logs",
        logs.to_str().unwrap(),
    ];
    let (ok, stdout, stderr) = run_env(&args, &[]);
    assert!(ok, "batch run failed: {stderr}\n{stdout}");
    assert!(logs.is_dir(), "log folder missing");
    assert_eq!(std::fs::read_dir(&logs).unwrap().count(), 1);
    let report_path = dir.join("batch-report.json");
    let first: Value = serde_json::from_str(&std::fs::read_to_string(&report_path).unwrap()).unwrap();
    assert_eq!(first["ok"].as_u64(), Some(1));
    assert_eq!(first["jobs"][0]["resumed"].as_bool().unwrap_or(false), false);
    let mut resumed_args = args.to_vec();
    resumed_args.push("--resume");
    let (ok, stdout, stderr) = run_env(&resumed_args, &[]);
    assert!(ok, "batch resume failed: {stderr}\n{stdout}");
    let second: Value = serde_json::from_str(&std::fs::read_to_string(&report_path).unwrap()).unwrap();
    assert_eq!(second["ok"].as_u64(), Some(1));
    assert_eq!(second["jobs"][0]["resumed"].as_bool(), Some(true));
    let _ = std::fs::remove_dir_all(&dir);
}
