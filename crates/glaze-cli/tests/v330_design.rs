//! v3.3.0 CLI tests: declarative recipes, two-material blends and batch design.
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
        "glaze-v330-design-{tag}-{}-{}",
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
    run_env(args, &[])
}
fn run_env(args: &[&str], envs: &[(&str, String)]) -> (bool, String, String) {
    let mut cmd = Command::new(bin());
    cmd.current_dir(root()).args(args);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let out = cmd.output().expect("spawn glaze");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

#[test]
fn recipes_list_validate_install_remove_export_and_skip_bad_specs() {
    let (ok, out, err) = run(&["recipes", "list", "--json"]);
    assert!(ok, "recipes list failed: {err}");
    let catalog: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(catalog["builtin_count"], 12);
    assert_eq!(catalog["user_supplied_count"], 2);
    let recipes = catalog["recipes"].as_array().unwrap();
    assert_eq!(recipes.len(), 14);
    assert!(recipes
        .iter()
        .any(|r| r["id"] == "moss" && r["user_supplied"] == true));
    assert!(recipes
        .iter()
        .any(|r| r["id"] == "iron" && r["source"] == "builtin"));

    let moss = root().join("recipes/moss.json");
    let (ok, out, err) = run(&["recipes", "validate", moss.to_str().unwrap()]);
    assert!(ok, "validate moss failed: {err}");
    assert!(out.contains("valid recipe: moss"), "{out}");

    // A bad spec is rejected with a clear reason.
    let work = temp_dir("recipes");
    let bad = work.join("bad.json");
    let mut spec: Value = serde_json::from_str(&std::fs::read_to_string(&moss).unwrap()).unwrap();
    spec["surprise"] = Value::Bool(true);
    std::fs::write(&bad, serde_json::to_string_pretty(&spec).unwrap()).unwrap();
    let (ok, _, err) = run(&["recipes", "validate", bad.to_str().unwrap()]);
    assert!(!ok, "bad recipe must fail validation");
    assert!(err.contains("invalid recipe spec"), "{err}");

    // Use an isolated recipe folder for install/remove/list.
    let dir = work.join("recipes");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(&bad, dir.join("bad.json")).unwrap();
    let src = work.join("moss-source.json");
    std::fs::copy(&moss, &src).unwrap();
    let env = vec![("GLAZE_RECIPES_DIR", dir.to_string_lossy().to_string())];
    let (ok, out, err) = run_env(&["recipes", "install", src.to_str().unwrap()], &env);
    assert!(ok, "install failed: {err}");
    assert!(out.contains("Installed recipe moss"), "{out}");
    let (ok, out, err) = run_env(&["recipes", "list"], &env);
    assert!(ok, "list failed: {err}");
    assert!(out.contains("moss"), "{out}");
    assert!(out.contains("[user-supplied]"), "{out}");
    assert!(out.contains("Skipped recipe files (1):"), "{out}");
    assert!(out.contains("invalid recipe spec"), "{out}");
    let (ok, _, err) = run_env(&["recipes", "remove", "moss"], &env);
    assert!(ok, "remove failed: {err}");
    let (ok, _, err) = run_env(&["recipes", "remove", "iron"], &env);
    assert!(!ok, "built-ins cannot be removed");
    assert!(err.contains("built in"), "{err}");
    let (ok, _, _) = run_env(&["recipes", "remove", "moss"], &env);
    assert!(!ok, "second remove must fail");

    // Export a built-in template and a user recipe; both validate when loaded.
    let out_dir = work.join("exported");
    let (ok, out, err) = run(&[
        "recipes",
        "export",
        "iron",
        "--out",
        out_dir.to_str().unwrap(),
    ]);
    assert!(ok, "export iron failed: {err}");
    assert!(out.contains("iron-template"), "{out}");
    let exported = out_dir.join("iron-template.json");
    let (ok, _, err) = run(&["recipes", "validate", exported.to_str().unwrap()]);
    assert!(ok, "exported built-in template must validate: {err}");
    let (ok, _, err) = run_env(&["recipes", "install", src.to_str().unwrap()], &env);
    assert!(ok, "re-install failed: {err}");
    let (ok, _, err) = run_env(
        &[
            "recipes",
            "export",
            "moss",
            "--out",
            out_dir.to_str().unwrap(),
        ],
        &env,
    );
    assert!(ok, "export moss failed: {err}");
    assert!(out_dir.join("moss.json").is_file());
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn design_blend_builds_layered_project_and_falls_back_plainly() {
    let blend_dir = temp_dir("blend");
    let (ok, out, err) = run(&[
        "design",
        "rusty iron with brass rivets",
        "--variants",
        "2",
        "--seed",
        "7",
        "--out",
        blend_dir.to_str().unwrap(),
        "--render",
        "--size",
        "64",
        "--json",
    ]);
    assert!(ok, "blend design failed: {err}");
    let manifest: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(manifest["parsed"]["recipe_id"], "iron");
    assert_eq!(manifest["parsed"]["blend"]["layer_recipe_id"], "brass");
    let project: Value =
        serde_json::from_str(&std::fs::read_to_string(blend_dir.join("variant-1.glaze")).unwrap())
            .unwrap();
    let layers = project["layers"].as_array().expect("layers");
    assert_eq!(layers.len(), 1);
    assert_eq!(layers[0]["material"], "layer_material");
    assert!(layers[0]["mask"]["from_node"].is_string());
    assert!(project["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["id"] == "blend_mask" && n["type"] == "levels"));
    assert!(blend_dir.join("variant-1/basecolor.png").is_file());
    let (ok, _, err) = run(&["validate", blend_dir.join("variant-1.glaze").to_str().unwrap()]);
    assert!(ok, "blend project invalid: {err}");

    // User recipe as the layer: "wet slate with moss".
    let moss_dir = temp_dir("mossblend");
    let (ok, out, err) = run(&[
        "design",
        "wet slate with moss",
        "--variants",
        "1",
        "--out",
        moss_dir.to_str().unwrap(),
        "--json",
    ]);
    assert!(ok, "moss blend failed: {err}");
    let manifest: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(manifest["parsed"]["blend"]["base_recipe_id"], "slate");
    assert_eq!(manifest["parsed"]["blend"]["layer_recipe_id"], "moss");
    assert_eq!(manifest["parsed"]["blend"]["layer_user_supplied"], true);

    let single_dir = temp_dir("single");
    let (ok, out, err) = run(&[
        "design",
        "worn leather with painted trim",
        "--variants",
        "1",
        "--out",
        single_dir.to_str().unwrap(),
        "--json",
    ]);
    assert!(ok, "leather blend failed: {err}");
    let manifest: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(manifest["parsed"]["blend"]["base_recipe_id"], "leather");
    assert_eq!(manifest["parsed"]["blend"]["layer_recipe_id"], "wood");

    // A blend request with no second material falls back plainly.
    let fallback_dir = temp_dir("blendfallback");
    let (ok, out, err) = run(&[
        "design",
        "rusty iron with blorptastic rivets",
        "--variants",
        "1",
        "--out",
        fallback_dir.to_str().unwrap(),
        "--json",
    ]);
    assert!(ok, "blend fallback failed: {err}");
    let manifest: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(manifest["parsed"]["recipe_id"], "iron");
    assert!(manifest["parsed"]["blend"].is_null());
    let note = manifest["parsed"]["blend_note"].as_str().unwrap_or("");
    assert!(note.contains("Cannot blend"), "{note}");
    let project: Value = serde_json::from_str(
        &std::fs::read_to_string(fallback_dir.join("variant-1.glaze")).unwrap(),
    )
    .unwrap();
    assert!(project.get("layers").is_none());

    let (ok, _, err) = run(&["design"]);
    assert!(!ok, "no prompt and no file must fail");
    assert!(err.contains("--file") || err.contains("prompt"), "{err}");
    let _ = std::fs::remove_dir_all(&blend_dir);
    let _ = std::fs::remove_dir_all(&moss_dir);
    let _ = std::fs::remove_dir_all(&single_dir);
    let _ = std::fs::remove_dir_all(&fallback_dir);
}

#[test]
fn batch_design_writes_report_and_byte_identical_project_renders_and_manifests() {
    let work = temp_dir("batch");
    let prompts = work.join("prompts.txt");
    std::fs::write(
        &prompts,
        "# batch test\nrusty iron with brass rivets\n\nblorptastic surface\nwet moss\nworn leather with painted trim\n",
    )
    .unwrap();
    let out_a = work.join("a");
    let out_b = work.join("b");
    for out_dir in [&out_a, &out_b] {
        let (ok, stdout, err) = run(&[
            "design",
            "--file",
            prompts.to_str().unwrap(),
            "--out",
            out_dir.to_str().unwrap(),
            "--variants",
            "2",
            "--seed",
            "5",
            "--render",
            "--size",
            "64",
            "--json",
        ]);
        assert!(ok, "batch design failed: {err}");
        let report: Value = serde_json::from_str(&stdout).unwrap();
        let entries = report["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0]["status"], "done");
        assert!(entries[0]["blend"].is_object());
        assert_eq!(entries[1]["status"], "fallback");
        assert_eq!(entries[1]["fallback"], true);
        assert_eq!(entries[2]["status"], "done");
        assert_eq!(entries[2]["user_supplied"], true);
        assert_eq!(entries[3]["status"], "done");
        assert_eq!(entries[3]["blend"]["base_recipe_id"], "leather");
        for e in entries {
            assert_eq!(e["variants"].as_array().unwrap().len(), 2);
            assert!(e["wall_seconds"].as_f64().unwrap() >= 0.0);
            assert!(!e["hashes"].as_array().unwrap().is_empty());
            for h in e["hashes"].as_array().unwrap() {
                let rel = h["file"].as_str().unwrap();
                let sha = h["sha256"].as_str().unwrap();
                let path = out_dir.join(rel);
                let hex = glaze_core::sha256_file_hex(&path).unwrap();
                assert_eq!(hex, sha, "hash mismatch for {rel}");
            }
            for v in e["variants"].as_array().unwrap() {
                let rel = v["file"].as_str().unwrap();
                let (ok, _, err) = run(&["validate", out_dir.join(rel).to_str().unwrap()]);
                assert!(ok, "batch variant invalid: {err}");
            }
        }
        assert!(out_dir.join("design-report.json").is_file());
        for n in 1..=2 {
            assert!(out_dir
                .join(format!(
                    "p01-rusty-iron-with-brass-rivets/variant-{n}/basecolor.png"
                ))
                .is_file());
        }
    }
    // Every produced file that the report hashes (projects, renders, design.json)
    // is byte-identical between the two runs.
    let report_a: Value = serde_json::from_str(
        &std::fs::read_to_string(out_a.join("design-report.json")).unwrap(),
    )
    .unwrap();
    for e in report_a["entries"].as_array().unwrap() {
        for h in e["hashes"].as_array().unwrap() {
            let rel = h["file"].as_str().unwrap();
            assert_eq!(
                std::fs::read(out_a.join(rel)).unwrap(),
                std::fs::read(out_b.join(rel)).unwrap(),
                "{rel} differs between batch runs"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&work);
}
