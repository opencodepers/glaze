//! v3.2.0 prompt-to-graph CLI tests: parser, deterministic variants, fallback
//! and byte-identical rendered output.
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
        "glaze-v320-design-{tag}-{}-{}",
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

#[test]
fn design_builds_valid_deterministic_variants_and_byte_identical_renders() {
    let a = temp_dir("a");
    let b = temp_dir("b");
    let mut manifests = Vec::new();
    for dir in [&a, &b] {
        let (ok, stdout, stderr) = run(&[
            "design",
            "rusty iron plate",
            "--variants",
            "3",
            "--seed",
            "42",
            "--out",
            dir.to_str().unwrap(),
            "--render",
            "--size",
            "64",
            "--json",
        ]);
        assert!(ok, "design failed: {stderr}");
        let manifest: Value = serde_json::from_str(&stdout).expect("design JSON");
        assert_eq!(manifest["parsed"]["recipe_id"], "iron");
        assert_eq!(manifest["parsed"]["matched"], true);
        assert!(manifest["parsed"]["finishes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "rusty"));
        let variants = manifest["variants"].as_array().unwrap();
        assert_eq!(variants.len(), 3);
        let families: Vec<&str> = variants
            .iter()
            .map(|v| v["noise_family"].as_str().unwrap())
            .collect();
        assert_eq!(families, vec!["fbm", "turbulence", "voronoi"]);
        let seeds: std::collections::BTreeSet<u64> = variants
            .iter()
            .map(|v| v["seed"].as_u64().unwrap())
            .collect();
        assert_eq!(seeds.len(), 3);
        let wears: std::collections::BTreeSet<String> = variants
            .iter()
            .map(|v| format!("{:.3}", v["wear"].as_f64().unwrap()))
            .collect();
        assert_eq!(wears.len(), 3);
        for n in 1..=3 {
            let file = dir.join(format!("variant-{n}.glaze"));
            assert!(file.is_file(), "missing {}", file.display());
            let (ok, _, err) = run(&["validate", file.to_str().unwrap()]);
            assert!(ok, "variant {n} invalid: {err}");
            for map in [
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
                assert!(
                    dir.join(format!("variant-{n}")).join(map).is_file(),
                    "missing {map} for variant {n}"
                );
            }
        }
        manifests.push(manifest);
    }
    // Same prompt + seed => byte-identical project files and rendered maps.
    for n in 1..=3 {
        let file = format!("variant-{n}.glaze");
        assert_eq!(
            std::fs::read(a.join(&file)).unwrap(),
            std::fs::read(b.join(&file)).unwrap(),
            "{file} differs between runs"
        );
        for map in [
            "basecolor.png",
            "height.png",
            "normal.png",
            "roughness.png",
            "metallic.png",
            "ao.png",
            "orm.png",
            "preview_tiled.png",
        ] {
            let rel = format!("variant-{n}/{map}");
            assert_eq!(
                std::fs::read(a.join(&rel)).unwrap(),
                std::fs::read(b.join(&rel)).unwrap(),
                "{rel} differs between runs"
            );
        }
    }
    // A different seed changes the output.
    let c = temp_dir("c");
    let (ok, _, stderr) = run(&[
        "design",
        "rusty iron plate",
        "--seed",
        "43",
        "--out",
        c.to_str().unwrap(),
        "--json",
    ]);
    assert!(ok, "design seed 43 failed: {stderr}");
    assert_ne!(
        std::fs::read(a.join("variant-1.glaze")).unwrap(),
        std::fs::read(c.join("variant-1.glaze")).unwrap()
    );
    let _ = std::fs::remove_dir_all(&a);
    let _ = std::fs::remove_dir_all(&b);
    let _ = std::fs::remove_dir_all(&c);
}

#[test]
fn design_unknown_prompt_states_closest_match_and_never_writes_a_blank_graph() {
    let dir = temp_dir("fallback");
    let (ok, stdout, stderr) = run(&[
        "design",
        "blorptastic surface",
        "--out",
        dir.to_str().unwrap(),
        "--json",
    ]);
    assert!(ok, "fallback design failed: {stderr}");
    let manifest: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(manifest["parsed"]["matched"], false);
    let note = manifest["parsed"]["fallback"].as_str().unwrap_or("");
    assert!(note.contains("Closest match:"), "fallback note: {note}");
    let nodes = manifest["variants"][0]["node_count"].as_u64().unwrap();
    assert!(nodes >= 10, "fallback graph must contain real nodes");
    let file = dir.join("variant-1.glaze");
    let (ok, _, err) = run(&["validate", file.to_str().unwrap()]);
    assert!(ok, "fallback graph invalid: {err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn design_rejects_empty_prompt_and_bad_variant_count() {
    let (ok, _, stderr) = run(&["design", "   "]);
    assert!(!ok, "empty prompt must fail");
    assert!(stderr.contains("prompt is empty"), "{stderr}");
    let dir = temp_dir("badcount");
    let (ok, _, stderr) = run(&[
        "design",
        "worn brass",
        "--variants",
        "0",
        "--out",
        dir.to_str().unwrap(),
    ]);
    assert!(!ok, "zero variants must fail");
    assert!(stderr.contains("between 1 and 8"), "{stderr}");
    let _ = std::fs::remove_dir_all(&dir);
}
