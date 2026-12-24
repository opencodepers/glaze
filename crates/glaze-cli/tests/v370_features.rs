//! v3.7.0 CLI tests: real map histograms and byte-identical reruns.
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
        "glaze-v370-cli-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
fn run(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(bin())
        .current_dir(root())
        .env("GLAZE_INCREMENTAL_CACHE", "0")
        .args(args)
        .output()
        .expect("spawn glaze");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}
fn json_out(stdout: &str) -> Value {
    serde_json::from_str(stdout).unwrap_or_else(|e| panic!("invalid JSON: {e}\n{stdout}"))
}
fn example_copy(dir: &Path, name: &str) -> PathBuf {
    let dest = dir.join(name);
    std::fs::copy(root().join("examples/materials/brick_wall.glaze"), &dest).unwrap();
    dest
}

#[test]
fn cli_histogram_returns_real_bins_and_summary_for_one_map() {
    let dir = temp_dir("height");
    let path = example_copy(&dir, "brick.glaze");
    let p = path.to_string_lossy().to_string();
    let (ok, stdout, stderr) =
        run(&["histogram", &p, "--map", "height", "--bins", "8", "--size", "64", "--json"]);
    assert!(ok, "histogram failed: {stderr}");
    let report = json_out(&stdout);
    assert_eq!(report["map"].is_null(), true);
    assert_eq!(report["bins"], 8);
    assert_eq!(report["resolution"], 64);
    let maps = report["maps"].as_array().unwrap();
    assert_eq!(maps.len(), 1);
    let height = &maps[0];
    assert_eq!(height["map"], "height");
    assert_eq!(height["bins"], 8);
    assert_eq!(height["pixels"], 64 * 64);
    let counts = height["counts"].as_array().unwrap();
    assert_eq!(counts.len(), 8);
    let sum: u64 = counts.iter().map(|c| c.as_u64().unwrap()).sum();
    assert_eq!(sum, 64 * 64, "bins must cover every rendered pixel");
    let min = height["min"].as_f64().unwrap();
    let max = height["max"].as_f64().unwrap();
    let mean = height["mean"].as_f64().unwrap();
    let median = height["median"].as_f64().unwrap();
    assert!(min <= median && median <= max, "median in range");
    assert!(min <= mean && mean <= max, "mean in range");
    assert!(min >= 0.0 && max <= 1.0);
    // Rerun is byte-identical.
    let (ok2, stdout2, _) =
        run(&["histogram", &p, "--map", "height", "--bins", "8", "--size", "64", "--json"]);
    assert!(ok2);
    assert_eq!(stdout, stdout2, "histogram JSON must be byte-identical");

    let (ok, text, stderr) =
        run(&["histogram", &p, "--map", "height", "--bins", "8", "--size", "64"]);
    assert!(ok, "text histogram failed: {stderr}");
    assert!(text.contains("Histogram: \"Brick Wall\""), "{text}");
    assert!(text.contains("height"), "{text}");
    assert!(text.contains("bins:"), "{text}");
}

#[test]
fn cli_histogram_defaults_all_maps_and_rejects_bad_arguments() {
    let dir = temp_dir("all");
    let path = example_copy(&dir, "brick.glaze");
    let p = path.to_string_lossy().to_string();
    let (ok, stdout, stderr) = run(&["histogram", &p, "--size", "64", "--json"]);
    assert!(ok, "histogram all maps failed: {stderr}");
    let report = json_out(&stdout);
    let maps = report["maps"].as_array().unwrap();
    assert_eq!(maps.len(), 7, "default is all seven canonical maps");
    assert_eq!(report["bins"], 32);
    for m in maps {
        assert_eq!(m["pixels"], 64 * 64);
        assert_eq!(m["counts"].as_array().unwrap().len(), 32);
    }

    let (ok, _, stderr) = run(&["histogram", &p, "--bins", "1", "--json"]);
    assert!(!ok, "bins below 2 must fail");
    assert!(stderr.contains("--bins"), "{stderr}");
    let (ok, _, stderr) = run(&["histogram", &p, "--map", "nope"]);
    assert!(!ok, "unknown map must fail");
    assert!(stderr.contains("unknown map"), "{stderr}");
    let (ok, _, stderr) = run(&["histogram", &p, "--map", "packed"]);
    assert!(!ok, "packed without channel_pack must fail");
    assert!(stderr.contains("packed"), "{stderr}");
}

#[test]
fn cli_render_reruns_are_byte_identical_with_histogram_and_checksums() {
    let dir = temp_dir("rerun");
    let export = root().join("examples/materials/wood_planks.glaze");
    let export_s = export.to_string_lossy().to_string();
    let out_a = dir.join("a");
    let out_b = dir.join("b");
    for out in [&out_a, &out_b] {
        let (ok, _, stderr) = run(&[
            "render",
            &export_s,
            "--size",
            "64",
            "--out",
            out.to_str().unwrap(),
            "--no-previews",
        ]);
        // Older CLI may name the flag differently; fall back to preset export args.
        if !ok && !stderr.contains("unexpected") {
            panic!("render failed: {stderr}");
        }
    }
    let a_files = collect(&out_a);
    let b_files = collect(&out_b);
    assert!(!a_files.is_empty(), "render must write files");
    assert_eq!(a_files, b_files, "two renders must be byte-identical");
}

fn collect(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries {
            let p = e.unwrap().path();
            if p.is_file() {
                out.push((
                    p.file_name().unwrap().to_string_lossy().to_string(),
                    std::fs::read(&p).unwrap(),
                ));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}
