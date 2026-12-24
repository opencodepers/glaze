//! v3.5.0 CLI tests: recipes vary, check seam, export-preset lifecycle and migration.
use serde_json::Value;
use std::collections::BTreeMap;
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
        "glaze-v350-cli-{tag}-{}-{}",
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
fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap()).collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                let rel = p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
                out.insert(rel, std::fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

fn write_variation_recipe(dir: &Path) -> PathBuf {
    let text = std::fs::read_to_string(root().join("recipes/moss.json")).unwrap();
    let mut value: Value = serde_json::from_str(&text).unwrap();
    value["variations"] = serde_json::json!({
        "scale": {"min": 0.8, "max": 1.2, "step": 0.2},
        "resolution": {"min": 64, "max": 96, "step": 32}
    });
    let path = dir.join("moss_variations.json");
    std::fs::write(&path, serde_json::to_string_pretty(&value).unwrap()).unwrap();
    path
}

#[test]
fn recipes_vary_is_deterministic_and_resume_skips_matching_outputs() {
    let dir = temp_dir("vary");
    let recipe = write_variation_recipe(&dir);
    let recipe_s = recipe.to_string_lossy().to_string();
    let (ok, stdout, stderr) = run(&["recipes", "validate", &recipe_s]);
    assert!(ok, "validate should pass: {stderr}{stdout}");

    // Strict validation rejects bad variations.
    let mut bad: Value = serde_json::from_str(&std::fs::read_to_string(&recipe).unwrap()).unwrap();
    bad["variations"]["scale"]["step"] = serde_json::json!(0.0);
    let bad_path = dir.join("bad_recipe.json");
    std::fs::write(&bad_path, serde_json::to_string_pretty(&bad).unwrap()).unwrap();
    let (ok, _, stderr) = run(&["recipes", "validate", bad_path.to_str().unwrap()]);
    assert!(!ok, "zero step must be rejected");
    assert!(stderr.contains("step"), "{stderr}");

    let out1 = dir.join("out1");
    let out2 = dir.join("out2");
    let out1_s = out1.to_string_lossy().to_string();
    let out2_s = out2.to_string_lossy().to_string();
    let (ok, stdout, stderr) = run(&[
        "recipes", "vary", &recipe_s, "--count", "3", "--seed", "7", "--out", &out1_s, "--render", "--json",
    ]);
    assert!(ok, "vary should pass: {stderr}{stdout}");
    let report = json_out(&stdout);
    assert_eq!(report["count"], 3);
    assert_eq!(report["seed"], 7);
    assert_eq!(report["generated_count"], 3);
    assert_eq!(report["resumed_count"], 0);
    let entries = report["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0]["seed"], 7);
    for (i, e) in entries.iter().enumerate() {
        assert_eq!(e["variation"], i + 1);
        assert!(e["sha256"].as_str().unwrap().len() == 64);
        assert!(e["changed_parameters"].as_array().unwrap().iter().all(|c| c["name"] != "base_scale"));
        let out = PathBuf::from(e["output"].as_str().unwrap());
        assert!(out.join("variation.json").is_file());
        assert!(out.join(e["project"].as_str().unwrap().rsplit('/').next().unwrap()).is_file());
        assert!(e["files"].as_array().unwrap().iter().any(|f| f["file"].as_str().unwrap().ends_with(".png")));
    }
    assert!(out1.join("variations.json").is_file());
    let snap1 = snapshot(&out1);
    assert!(snap1.contains_key("variation-01/variation.json"));
    assert!(snap1.contains_key("variation-01/manifest.json"));

    // Same seed and count -> byte-identical output (per-variation files; paths in JSON differ by folder).
    let (ok, stdout2, stderr) = run(&[
        "recipes", "vary", &recipe_s, "--count", "3", "--seed", "7", "--out", &out2_s, "--render", "--json",
    ]);
    assert!(ok, "second vary should pass: {stderr}");
    let report2 = json_out(&stdout2);
    let entries2 = report2["entries"].as_array().unwrap();
    for i in 0..3 {
        assert_eq!(entries[i]["seed"], entries2[i]["seed"]);
        assert_eq!(entries[i]["changed_parameters"], entries2[i]["changed_parameters"]);
        assert_eq!(entries[i]["sha256"], entries2[i]["sha256"]);
        assert_eq!(entries[i]["files"], entries2[i]["files"]);
    }
    for i in 1..=3 {
        let a = snapshot(&out1.join(format!("variation-{i:02}")));
        let b = snapshot(&out2.join(format!("variation-{i:02}")));
        assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>());
        for (k, va) in &a {
            assert_eq!(va, &b[k], "file {k} must be byte-identical");
        }
    }

    // Resume skips every matching variation.
    let (ok, stdout, stderr) = run(&[
        "recipes", "vary", &recipe_s, "--count", "3", "--seed", "7", "--out", &out1_s, "--render", "--resume", "--json",
    ]);
    assert!(ok, "resume should pass: {stderr}");
    let resumed = json_out(&stdout);
    assert_eq!(resumed["generated_count"], 0);
    assert_eq!(resumed["resumed_count"], 3);
    assert!(resumed["entries"].as_array().unwrap().iter().all(|e| e["resumed"] == true));

    // Corrupt one recorded file -> resume regenerates only that variation.
    let first_project = out1.join("variation-01").join(
        entries[0]["project"].as_str().unwrap().rsplit('/').next().unwrap(),
    );
    let mut bytes = std::fs::read(&first_project).unwrap();
    bytes.push(b'\n');
    std::fs::write(&first_project, bytes).unwrap();
    let (ok, stdout, stderr) = run(&[
        "recipes", "vary", &recipe_s, "--count", "3", "--seed", "7", "--out", &out1_s, "--render", "--resume", "--json",
    ]);
    assert!(ok, "resume repair should pass: {stderr}");
    let repaired = json_out(&stdout);
    assert_eq!(repaired["generated_count"], 1);
    assert_eq!(repaired["resumed_count"], 2);
    assert_eq!(repaired["entries"][0]["resumed"], false);
    assert_eq!(repaired["entries"][1]["resumed"], true);

    // Built-in recipe id works as the file argument.
    let builtin_out = dir.join("builtin");
    let (ok, _, stderr) = run(&[
        "recipes", "vary", "brick", "--count", "1", "--seed", "3", "--out", builtin_out.to_str().unwrap(), "--json",
    ]);
    assert!(ok, "built-in recipe vary should pass: {stderr}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn check_seam_passes_seamless_and_fails_non_tiling_project() {
    let dir = temp_dir("seam");
    let presets = dir.join("presets");
    let (ok, _, stderr) = run(&["presets", "--write", presets.to_str().unwrap()]);
    assert!(ok, "write presets: {stderr}");
    let deco = presets.join("deco_starburst.glaze");
    let comic = presets.join("comic_ink.glaze");

    let (ok, stdout, stderr) = run(&[
        "check", "seam", deco.to_str().unwrap(), "--size", "64", "--json",
    ]);
    assert!(ok, "seamless seam check should pass: {stderr}{stdout}");
    let report = json_out(&stdout);
    assert_eq!(report["passed"], true);
    assert_eq!(report["resolution"], 64);
    assert_eq!(report["overall"]["maps"], 7);
    assert_eq!(report["maps"].as_array().unwrap().len(), 7);
    let base = report["maps"].as_array().unwrap().iter().find(|m| m["map"] == "basecolor").unwrap();
    for key in ["mean_abs_error", "max_abs_error", "percent_over_threshold", "threshold", "passed", "samples"] {
        assert!(base.get(key).is_some(), "missing {key}");
    }
    assert!(report["overall"]["mean_abs_error"].as_f64().unwrap() <= 0.06);

    // Tight threshold and explicit map list.
    let (ok, stdout, stderr) = run(&[
        "check", "seam", deco.to_str().unwrap(), "--size", "64", "--maps", "basecolor", "--threshold", "0.06", "--json",
    ]);
    assert!(ok, "single map seam check should pass: {stderr}");
    let report = json_out(&stdout);
    assert_eq!(report["maps"].as_array().unwrap().len(), 1);
    assert_eq!(report["maps"][0]["map"], "basecolor");

    // Deliberately non-tiling preset fails.
    let (ok, stdout, stderr) = run(&[
        "check", "seam", comic.to_str().unwrap(), "--size", "64", "--json",
    ]);
    assert!(!ok, "non-tiling seam check must exit non-zero: {stderr}{stdout}");
    let report = json_out(&stdout);
    assert_eq!(report["passed"], false);
    assert_eq!(report["overall"]["passed"], false);
    assert!(report["overall"]["max_abs_error"].as_f64().unwrap() > 0.6);

    // Unknown map is a usage error.
    let (ok, _, stderr) = run(&[
        "check", "seam", deco.to_str().unwrap(), "--maps", "albedo",
    ]);
    assert!(!ok);
    assert!(stderr.contains("unknown map"), "{stderr}");

    // Human-readable output too.
    let (ok, stdout, _) = run(&["check", "seam", deco.to_str().unwrap(), "--size", "64"]);
    assert!(ok);
    assert!(stdout.contains("Seam proof"), "{stdout}");
    assert!(stdout.contains("Overall:"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_preset_cli_lifecycle_and_migration() {
    let dir = temp_dir("export-preset");
    let presets = dir.join("presets");
    let (ok, _, stderr) = run(&["presets", "--write", presets.to_str().unwrap()]);
    assert!(ok, "write presets: {stderr}");
    let project = presets.join("cast_iron.glaze");
    let project_s = project.to_string_lossy().to_string();

    // Migration: turn a current file into v5, migrate losslessly to v6.
    let original = std::fs::read_to_string(&project).unwrap();
    let v5 = original.replacen("\"version\": 6", "\"version\": 5", 1);
    assert_ne!(v5, original);
    let v5_path = dir.join("cast_iron_v5.glaze");
    std::fs::write(&v5_path, v5).unwrap();
    let migrated_path = dir.join("cast_iron_v6.glaze");
    let (ok, stdout, stderr) = run(&[
        "migrate", v5_path.to_str().unwrap(), "--out", migrated_path.to_str().unwrap(), "--json",
    ]);
    assert!(ok, "migrate should pass: {stderr}{stdout}");
    let migrated = json_out(&stdout);
    assert_eq!(migrated["from_version"], 5);
    assert_eq!(migrated["to_version"], 6);
    let migrated_text = std::fs::read_to_string(&migrated_path).unwrap();
    assert!(migrated_text.contains("\"version\": 6"));

    // Empty list.
    let (ok, stdout, stderr) = run(&["export-preset", "list", &project_s, "--json"]);
    assert!(ok, "list: {stderr}");
    assert_eq!(json_out(&stdout)["count"], 0);

    // Invalid bit depth rejected.
    let (ok, _, stderr) = run(&[
        "export-preset", "save", &project_s, "--name", "Bad", "--target", "unity",
        "--format", "png16", "--size", "64", "--bit-depth", "8",
    ]);
    assert!(!ok);
    assert!(stderr.contains("bit_depth"), "{stderr}");

    // Save.
    let (ok, stdout, stderr) = run(&[
        "export-preset", "save", &project_s, "--name", "Game 2K", "--target", "unity",
        "--format", "png16", "--size", "64", "--maps", "normal,basecolor", "--normal", "directx", "--json",
    ]);
    assert!(ok, "save preset: {stderr}{stdout}");
    let saved = json_out(&stdout);
    assert_eq!(saved["saved"], true);
    assert_eq!(saved["preset"]["name"], "Game 2K");
    assert_eq!(saved["preset"]["bit_depth"], 16);
    assert_eq!(saved["preset"]["maps"], serde_json::json!(["basecolor", "normal"]));
    assert_eq!(saved["preset"]["normal_convention"], "directx");

    // List shows it.
    let (ok, stdout, _) = run(&["export-preset", "list", &project_s, "--json"]);
    assert!(ok);
    let listed = json_out(&stdout);
    assert_eq!(listed["count"], 1);
    assert_eq!(listed["presets"][0]["target"], "unity");

    // Project can still be validated after preset save.
    let (ok, _, stderr) = run(&["validate", &project_s]);
    assert!(ok, "validate after save: {stderr}");

    // Apply runs a real target export.
    let out = dir.join("applied");
    let (ok, stdout, stderr) = run(&[
        "export-preset", "apply", &project_s, "--name", "Game 2K", "--out", out.to_str().unwrap(), "--json",
    ]);
    assert!(ok, "apply preset: {stderr}{stdout}");
    let applied = json_out(&stdout);
    assert_eq!(applied["report"]["target"], "unity");
    assert_eq!(applied["report"]["format"], "png16");
    assert_eq!(applied["report"]["bit_depth"], 16);
    assert!(out.join("manifest.json").is_file());
    for f in applied["report"]["files"].as_array().unwrap() {
        assert!(out.join(f.as_str().unwrap()).is_file(), "missing {}", f);
    }
    // Byte-identical rerun.
    let out2 = dir.join("applied2");
    let (ok, _, stderr) = run(&[
        "export-preset", "apply", &project_s, "--name", "Game 2K", "--out", out2.to_str().unwrap(),
    ]);
    assert!(ok, "second apply: {stderr}");
    for f in applied["report"]["files"].as_array().unwrap() {
        let name = f.as_str().unwrap();
        assert_eq!(std::fs::read(out.join(name)).unwrap(), std::fs::read(out2.join(name)).unwrap());
    }

    // Remove.
    let (ok, stdout, stderr) = run(&["export-preset", "remove", &project_s, "--name", "Game 2K", "--json"]);
    assert!(ok, "remove: {stderr}{stdout}");
    let removed = json_out(&stdout);
    assert_eq!(removed["removed"], "Game 2K");
    assert_eq!(removed["remaining"], 0);
    let (_, stdout, _) = run(&["export-preset", "list", &project_s, "--json"]);
    assert_eq!(json_out(&stdout)["count"], 0);
    let (ok, _, stderr) = run(&["export-preset", "remove", &project_s, "--name", "Game 2K"]);
    assert!(!ok);
    assert!(stderr.contains("does not exist"), "{stderr}");
    let _ = std::fs::remove_dir_all(&dir);
}
