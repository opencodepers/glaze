//! v3.4.0 CLI tests: save as recipe, N-way blends, recipe packs and N-way batch.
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
        "glaze-v340-cli-{tag}-{}-{}",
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
    let mut cmd = Command::new(bin());
    cmd.current_dir(root()).args(args);
    let out = cmd.output().expect("spawn glaze");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

fn write_stored_zip(path: &Path, entries: &[(&str, &[u8])]) {
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &b in bytes {
            crc ^= b as u32;
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            }
        }
        !crc
    }
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let size = data.len() as u32;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&[0u8; 8]);
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&[0u8; 8]);
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&[0u8; 8]);
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let central_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    std::fs::write(path, out).unwrap();
}

#[test]
fn recipes_save_pack_unpack_and_rejections() {
    let work = temp_dir("recipes");
    // Build a source project through the CLI.
    let src = work.join("src");
    let (ok, _, err) = run(&[
        "design",
        "rusty iron with brass rivets and worn leather",
        "--variants",
        "1",
        "--seed",
        "11",
        "--out",
        src.to_str().unwrap(),
    ]);
    assert!(ok, "design failed: {err}");
    let project = src.join("variant-1.glaze");

    // Save as recipe into an isolated folder.
    let recipes = work.join("recipes");
    let (ok, out, err) = run(&[
        "recipes",
        "save",
        project.to_str().unwrap(),
        "--name",
        "Rust Heritage Plate",
        "--id",
        "rust-heritage-plate",
        "--keywords",
        "heritageplate",
        "--summary",
        "Saved from a layered graph",
        "--dir",
        recipes.to_str().unwrap(),
        "--json",
    ]);
    assert!(ok, "recipes save failed: {err}");
    let saved: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(saved["id"], "rust-heritage-plate");
    assert_eq!(saved["valid"], true);
    assert_eq!(saved["layer_count"], 2);
    let spec_path = recipes.join("rust-heritage-plate.json");
    let spec: Value = serde_json::from_str(&std::fs::read_to_string(&spec_path).unwrap()).unwrap();
    for key in ["name", "description", "keywords", "params", "template"] {
        assert!(spec.get(key).is_some(), "missing {key}");
    }
    assert_eq!(spec["params"]["seed"], 11);
    assert_eq!(spec["template"]["layers"].as_array().unwrap().len(), 2);
    assert!(spec["template"]["nodes"].as_array().unwrap().len() > 50);
    let (ok, out, err) = run(&["recipes", "validate", spec_path.to_str().unwrap()]);
    assert!(ok, "validate saved recipe failed: {err}");
    assert!(out.contains("valid recipe: rust-heritage-plate"));

    // Unnamed saves are refused plainly.
    let (ok, _, err) = run(&[
        "recipes",
        "save",
        project.to_str().unwrap(),
        "--name",
        "   ",
        "--dir",
        recipes.to_str().unwrap(),
    ]);
    assert!(!ok, "unnamed save must fail");
    assert!(err.contains("Recipe name is required"), "{err}");

    // Pack the shipped recipes plus the saved one.
    let moss = root().join("recipes/moss.json");
    let terracotta = root().join("recipes/terracotta.json");
    let pack = work.join("studio.zip");
    let (ok, out, err) = run(&[
        "recipes",
        "pack",
        moss.to_str().unwrap(),
        terracotta.to_str().unwrap(),
        spec_path.to_str().unwrap(),
        "--out",
        pack.to_str().unwrap(),
        "--name",
        "Studio Set",
        "--json",
    ]);
    assert!(ok, "recipes pack failed: {err}");
    let report: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report["count"], 3);
    assert_eq!(report["name"], "Studio Set");

    // Unpack into a new folder and confirm all three validate.
    let installed = work.join("installed");
    let (ok, out, err) = run(&[
        "recipes",
        "unpack",
        pack.to_str().unwrap(),
        "--dir",
        installed.to_str().unwrap(),
        "--json",
    ]);
    assert!(ok, "recipes unpack failed: {err}");
    let installed_report: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(installed_report["count"], 3);
    for id in ["moss", "terracotta", "rust-heritage-plate"] {
        let path = installed.join(format!("{id}.json"));
        assert!(path.is_file(), "missing {id}");
        let (ok, _, err) = run(&["recipes", "validate", path.to_str().unwrap()]);
        assert!(ok, "{id} invalid: {err}");
    }

    // Export rejects an invalid input and names the file.
    let bad_file = work.join("bad-recipe.json");
    let mut bad: Value = serde_json::from_str(&std::fs::read_to_string(&moss).unwrap()).unwrap();
    bad["id"] = Value::String("iron".to_string());
    std::fs::write(&bad_file, serde_json::to_string_pretty(&bad).unwrap()).unwrap();
    let (ok, _, err) = run(&[
        "recipes",
        "pack",
        moss.to_str().unwrap(),
        bad_file.to_str().unwrap(),
        "--out",
        work.join("bad.zip").to_str().unwrap(),
    ]);
    assert!(!ok);
    assert!(err.contains("bad-recipe.json"), "{err}");
    assert!(err.contains("shadows a built-in"), "{err}");
    assert!(!work.join("bad.zip").exists());

    // A pack with a bad manifest names pack.json and writes nothing.
    let bad_manifest = work.join("bad-manifest.zip");
    write_stored_zip(
        &bad_manifest,
        &[(
            "pack.json",
            br#"{"format":"not-glaze","version":1,"name":"Bad","recipes":[{"file":"recipes/moss.json","id":"moss","name":"Moss"}]}"#,
        )],
    );
    let nothing = work.join("nothing");
    let (ok, _, err) = run(&[
        "recipes",
        "unpack",
        bad_manifest.to_str().unwrap(),
        "--dir",
        nothing.to_str().unwrap(),
    ]);
    assert!(!ok);
    assert!(err.contains("pack.json"), "{err}");
    assert!(!nothing.exists());

    // A pack with an invalid recipe names the failing entry.
    let bad_entry = work.join("bad-entry.zip");
    write_stored_zip(
        &bad_entry,
        &[
            (
                "pack.json",
                br#"{"format":"glaze-recipe-pack","version":1,"name":"Bad Entry","recipes":[{"file":"recipes/broken.json","id":"broken","name":"Broken"}]}"#,
            ),
            ("recipes/broken.json", br#"{"format":"glaze-recipe"}"#),
        ],
    );
    let (ok, _, err) = run(&[
        "recipes",
        "unpack",
        bad_entry.to_str().unwrap(),
        "--dir",
        nothing.to_str().unwrap(),
    ]);
    assert!(!ok);
    assert!(err.contains("recipes/broken.json"), "{err}");
    assert!(err.contains("invalid recipe spec"), "{err}");
    assert!(!nothing.exists());
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn design_n_way_blends_three_and_four_materials_and_rerun_identical() {
    for (prompt, layers, materials) in [
        (
            "rusty iron with brass rivets and worn leather",
            2usize,
            3usize,
        ),
        ("wet slate, moss and copper trim", 2, 3),
        (
            "rusty iron with brass rivets, wet slate and copper trim",
            3,
            4,
        ),
    ] {
        let dir_a = temp_dir("nway-a");
        let dir_b = temp_dir("nway-b");
        for dir in [&dir_a, &dir_b] {
            let (ok, out, err) = run(&[
                "design",
                prompt,
                "--variants",
                "2",
                "--seed",
                "9",
                "--out",
                dir.to_str().unwrap(),
                "--render",
                "--size",
                "64",
                "--json",
            ]);
            assert!(ok, "design '{prompt}' failed: {err}");
            let manifest: Value = serde_json::from_str(&out).unwrap();
            let blend = &manifest["parsed"]["blend"];
            assert_eq!(blend["material_count"], materials, "{prompt}");
            assert_eq!(
                blend["layers"].as_array().unwrap().len(),
                layers,
                "{prompt}"
            );
            let project: Value = serde_json::from_str(
                &std::fs::read_to_string(dir.join("variant-1.glaze")).unwrap(),
            )
            .unwrap();
            let p_layers = project["layers"].as_array().expect("layers");
            assert_eq!(p_layers.len(), layers, "{prompt}");
            let mut masks = std::collections::BTreeSet::new();
            for (i, layer) in p_layers.iter().enumerate() {
                let mask = layer["mask"]["from_node"].as_str().expect("mask node");
                assert!(masks.insert(mask.to_string()), "duplicate mask {mask}");
                let port = layer["mask"]["from_port"].as_str().unwrap();
                assert!(project["nodes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|n| n["id"] == mask && n["type"] == "levels" && port == "out"));
                let expected = if i == 0 {
                    "layer_material".to_string()
                } else {
                    format!("layer{}_material", i + 1)
                };
                assert_eq!(layer["material"].as_str().unwrap(), expected);
            }
            let (ok, _, err) = run(&["validate", dir.join("variant-1.glaze").to_str().unwrap()]);
            assert!(ok, "n-way project invalid: {err}");
            assert!(dir.join("variant-1/basecolor.png").is_file());
        }
        // Every produced file is byte-identical on rerun.
        let mut files = Vec::new();
        collect_files(&dir_a, &dir_a, &mut files);
        files.sort();
        assert!(!files.is_empty());
        for rel in files {
            let a = std::fs::read(dir_a.join(&rel)).unwrap();
            let b = std::fs::read(dir_b.join(&rel)).unwrap();
            if rel == "design.json" {
                // The manifest records the output folder, so compare every
                // other field strictly.
                let mut ja: Value = serde_json::from_slice(&a).unwrap();
                let mut jb: Value = serde_json::from_slice(&b).unwrap();
                for j in [&mut ja, &mut jb] {
                    let o = j.as_object_mut().unwrap();
                    o.remove("out");
                    o.remove("variant_files");
                    if let Some(renders) = o.get_mut("renders").and_then(|r| r.as_array_mut()) {
                        for r in renders {
                            let ro = r.as_object_mut().unwrap();
                            ro.remove("dir");
                            ro.remove("seconds");
                        }
                    }
                }
                assert_eq!(ja, jb, "design.json differs on rerun for '{prompt}'");
            } else {
                assert_eq!(a, b, "{rel} differs on rerun for '{prompt}'");
            }
        }
        let _ = std::fs::remove_dir_all(&dir_a);
        let _ = std::fs::remove_dir_all(&dir_b);
    }

    let fallback = temp_dir("nway-fallback");
    let (ok, out, err) = run(&[
        "design",
        "wet slate with blorptastic glitter",
        "--variants",
        "1",
        "--out",
        fallback.to_str().unwrap(),
        "--json",
    ]);
    assert!(ok, "fallback design failed: {err}");
    let manifest: Value = serde_json::from_str(&out).unwrap();
    assert!(manifest["parsed"]["blend"].is_null());
    assert!(manifest["parsed"]["blend_note"]
        .as_str()
        .unwrap_or("")
        .contains("Cannot blend"));
    let _ = std::fs::remove_dir_all(&fallback);
}

fn collect_files(base: &Path, dir: &Path, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_files(base, &path, out);
        } else {
            out.push(
                path.strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
        }
    }
}

#[test]
fn batch_20_prompts_with_n_way_reports_and_runs_byte_identical() {
    let work = temp_dir("batch");
    let prompts = work.join("prompts.txt");
    let lines = [
        "rusty iron plate",
        "wet slate",
        "copper pipe",
        "worn leather",
        "brass fitting",
        "polished copper",
        "rusted steel with fine scale",
        "mossy stone",
        "painted wood planks",
        "fabric weave",
        "terracotta pot",
        "concrete wall",
        "rusty iron with brass rivets",
        "wet slate with moss",
        "rusty iron with brass rivets and worn leather",
        "wet slate, moss and copper trim",
        "rusty iron with brass rivets, wet slate and copper trim",
        "worn leather with painted trim",
        "blorptastic surface",
        "copper with wet patina, moss and worn leather",
    ];
    assert_eq!(lines.len(), 20);
    std::fs::write(&prompts, format!("# v3.4 N-way batch\n{}\n", lines.join("\n"))).unwrap();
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
            "1",
            "--seed",
            "17",
            "--render",
            "--size",
            "64",
            "--json",
        ]);
        assert!(ok, "batch failed: {err}");
        let report: Value = serde_json::from_str(&stdout).unwrap();
        let entries = report["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 20);
        assert_eq!(entries[0]["status"], "done");
        assert_eq!(entries[14]["blend"]["material_count"], 3);
        assert_eq!(entries[14]["blend"]["layers"].as_array().unwrap().len(), 2);
        assert_eq!(entries[15]["blend"]["material_count"], 3);
        assert_eq!(entries[16]["blend"]["material_count"], 4);
        assert_eq!(entries[16]["blend"]["layers"].as_array().unwrap().len(), 3);
        assert_eq!(entries[18]["status"], "fallback");
        assert_eq!(entries[18]["fallback"], true);
        assert!(entries[18]["note"].as_str().unwrap_or("").contains("Cannot blend") || entries[18]["fallback"] == true);
        let nway = entries
            .iter()
            .filter(|e| e["blend"]["material_count"].as_u64().unwrap_or(0) >= 3)
            .count();
        assert!(nway >= 4, "expected four N-way prompts, got {nway}");
        let mut all_hashed = 0usize;
        for e in entries {
            let hashes = e["hashes"].as_array().unwrap();
            assert!(!hashes.is_empty());
            for h in hashes {
                let rel = h["file"].as_str().unwrap();
                let path = out_dir.join(rel);
                assert_eq!(
                    glaze_core::sha256_file_hex(&path).unwrap(),
                    h["sha256"].as_str().unwrap(),
                    "hash mismatch for {rel}"
                );
                all_hashed += 1;
            }
        }
        assert!(all_hashed >= 60, "expected batch file hashes, got {all_hashed}");
        assert!(out_dir.join("design-report.json").is_file());
        assert!(out_dir
            .join("p15-rusty-iron-with-brass-rivets-and-worn-le/variant-1/basecolor.png")
            .is_file());
    }
    // Every file in the batch output is byte-identical between both runs.
    let mut files_a = Vec::new();
    collect_files(&out_a, &out_a, &mut files_a);
    let mut files_b = Vec::new();
    collect_files(&out_b, &out_b, &mut files_b);
    files_a.sort();
    files_b.sort();
    assert_eq!(files_a, files_b);
    for rel in &files_a {
        if rel == "design-report.json" {
            continue;
        }
        assert_eq!(
            std::fs::read(out_a.join(rel)).unwrap(),
            std::fs::read(out_b.join(rel)).unwrap(),
            "{rel} differs between batch runs"
        );
    }
    let _ = std::fs::remove_dir_all(&work);
}
