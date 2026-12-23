//! v2.4.0 CLI tests: `glaze bake` and batch bake fields.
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
        "glaze-v240-cli-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
fn png_size(path: &Path) -> (u32, u32) {
    let data = std::fs::read(path).unwrap();
    assert_eq!(&data[..8], b"\x89PNG\r\n\x1a\n");
    (
        u32::from_be_bytes([data[16], data[17], data[18], data[19]]),
        u32::from_be_bytes([data[20], data[21], data[22], data[23]]),
    )
}

#[test]
fn bake_command_writes_png_and_tiled_exr_at_256_and_reports_json() {
    let dir = temp_dir("bake");
    let out_dir = dir.join("set");
    let project = root().join("examples/materials/enamel_paint.glaze");
    let out = Command::new(bin())
        .args([
            "bake",
            project.to_str().unwrap(),
            "--out",
            out_dir.to_str().unwrap(),
            "--preset",
            "draft",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "bake failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let report = &v["report"];
    assert_eq!(report["format"], "glaze-bake", "{v}");
    assert_eq!(report["resolution"], 256);
    assert_eq!(report["preset"], "draft");
    assert_eq!(report["exr_tiled"], true);
    assert_eq!(report["exr_tile_size"], 64);
    assert_eq!(report["files"].as_array().unwrap().len(), 10);
    assert_eq!(
        report["maps"],
        serde_json::json!(["basecolor", "normal", "roughness", "metalness", "ao"])
    );
    assert!(report["eval_ms"].as_f64().unwrap() > 0.0);
    assert!(report["encode_ms"].as_f64().unwrap() > 0.0);
    assert!(report["total_bytes"].as_u64().unwrap() > 0);
    for map in ["basecolor", "normal", "roughness", "metalness", "ao"] {
        let png = out_dir.join(format!("{map}.png"));
        let exr = out_dir.join(format!("{map}.exr"));
        assert!(png.is_file(), "missing {}", png.display());
        assert!(exr.is_file(), "missing {}", exr.display());
        assert_eq!(png_size(&png), (256, 256));
        let bytes = std::fs::read(&exr).unwrap();
        assert_eq!(&bytes[..4], &[0x76, 0x2f, 0x31, 0x01]);
        assert!(bytes.len() > 64);
    }
    assert!(out_dir.join("bake.json").is_file());
    let total: u64 = std::fs::read_dir(&out_dir)
        .unwrap()
        .map(|e| e.unwrap().metadata().unwrap().len())
        .sum();
    assert_eq!(report["output_bytes"].as_u64().unwrap(), total);
    // Text output names the report lines.
    let text = Command::new(bin())
        .args([
            "bake",
            project.to_str().unwrap(),
            "--out",
            dir.join("text").to_str().unwrap(),
            "--size",
            "256",
            "--format",
            "png",
        ])
        .output()
        .unwrap();
    assert!(text.status.success());
    let stdout = String::from_utf8_lossy(&text.stdout);
    assert!(stdout.contains("Baked \"Enamel Paint\" at 256x256"), "{stdout}");
    assert!(stdout.contains("bake.json"), "{stdout}");
    assert!(stdout.contains("basecolor.png"), "{stdout}");
    assert!(!dir.join("text/basecolor.exr").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn batch_bake_fields_render_and_validate() {
    let dir = temp_dir("batch");
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    std::fs::copy(
        root().join("examples/materials/enamel_paint.glaze"),
        dir.join("docs/enamel_paint.glaze"),
    )
    .unwrap();
    let jobs = dir.join("jobs.json");
    std::fs::write(
        &jobs,
        r#"{
  "description": "v2.4.0 bake batch",
  "jobs": [
    {"id": "bake_png", "project": "docs/enamel_paint.glaze", "out": "out/png", "bake": true, "bake_preset": "draft", "bake_format": "png"},
    {"id": "bake_exr", "project": "docs/enamel_paint.glaze", "out": "out/exr", "bake_preset": "draft", "bake_format": "exr", "size": 256},
    {"id": "bake_both", "project": "docs/enamel_paint.glaze", "out": "out/both", "bake": true, "size": 256}
  ]
}"#,
    )
    .unwrap();
    let validate = Command::new(bin())
        .args(["batch", "validate", jobs.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        validate.status.success(),
        "validate failed: {}",
        String::from_utf8_lossy(&validate.stderr)
    );
    let run = Command::new(bin())
        .args(["batch", "run", jobs.to_str().unwrap(), "--jobs", "2"])
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "batch failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let report: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("batch-report.json")).unwrap())
            .unwrap();
    assert_eq!(report["ok"], 3, "{report}");
    assert_eq!(report["failed"], 0, "{report}");
    for job in report["jobs"].as_array().unwrap() {
        assert_eq!(job["target"], "bake", "{job}");
    }
    assert!(dir.join("out/png/basecolor.png").is_file());
    assert!(!dir.join("out/png/basecolor.exr").exists());
    assert!(dir.join("out/png/bake.json").is_file());
    assert!(dir.join("out/exr/basecolor.exr").is_file());
    assert!(!dir.join("out/exr/basecolor.png").exists());
    assert!(dir.join("out/both/basecolor.png").is_file());
    assert!(dir.join("out/both/basecolor.exr").is_file());
    assert!(dir.join("out/both/bake.json").is_file());
    assert!(report["total_output_bytes"].as_u64().unwrap() > 0);

    // A bake job with an unsupported size is rejected by validation.
    let bad = dir.join("bad.json");
    std::fs::write(
        &bad,
        r#"{"jobs":[{"id":"bad","project":"docs/enamel_paint.glaze","out":"out/bad","bake":true,"size":300}]}"#,
    )
    .unwrap();
    let out = Command::new(bin())
        .args(["batch", "validate", bad.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!out.status.success(), "unsupported bake size must fail validation");
    let _ = std::fs::remove_dir_all(&dir);
}
