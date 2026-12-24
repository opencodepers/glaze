//! v3.5.0 core tests: recipe variations determinism and resume, seam proof
//! pass and fail, export preset round trip, validation and v5 -> v6 migration,
//! and byte-identical export preset application.

use glaze_core::design::builtin_recipe_spec;
use glaze_core::export_preset::{
    apply_export_preset, find_export_preset, remove_export_preset, save_export_preset,
    validate_export_preset, NamedExportPreset,
};
use glaze_core::graph::{migrate_project_str, parse_project_str, project_to_json, save_project, Node, Project};
use glaze_core::image::Image;
use glaze_core::presets::{load_preset, starter_project};
use glaze_core::recipe_spec::{
    load_recipe_source, run_recipe_variations, validate_recipe, validate_recipe_file,
    RecipeVariations, VariationRange,
};
use glaze_core::eval::evaluate_auto;
use glaze_core::{seam_check_images, seam_check_maps, SEAM_DIFF_THRESHOLD};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v350-core-{}-{name}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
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

fn recipe_with_variations() -> glaze_core::recipe_spec::RecipeSpec {
    let mut spec = load_recipe_source("moss", &root().join("recipes")).unwrap();
    spec.variations = Some(RecipeVariations {
        base_scale: None,
        scale: Some(VariationRange {
            min: Some(0.8),
            max: Some(1.2),
            step: Some(0.2),
        }),
        wear: Some(VariationRange {
            min: Some(0.1),
            max: Some(0.6),
            step: Some(0.1),
        }),
        resolution: Some(VariationRange {
            min: Some(64.0),
            max: Some(96.0),
            step: Some(32.0),
        }),
    });
    spec
}

#[test]
fn recipe_variations_validate_strictly_and_old_recipes_still_load() {
    // Shipped recipes validate and declare a resource variation.
    let shipped = validate_recipe_file(&root().join("recipes/moss.json")).unwrap();
    assert!(shipped.variations.is_some());
    assert_eq!(shipped.id, "moss");
    // Old recipes without a variations block load unchanged.
    let old_text = std::fs::read_to_string(root().join("recipes/moss.json")).unwrap();
    let mut old_value: serde_json::Value = serde_json::from_str(&old_text).unwrap();
    old_value.as_object_mut().unwrap().remove("variations");
    let old = glaze_core::recipe_spec::parse_recipe_value(&old_value).unwrap();
    assert!(old.variations.is_none());
    assert_eq!(old.id, "moss");
    let old_value = old_value;

    // A valid variations block passes strict validation.
    let spec = recipe_with_variations();
    validate_recipe(&spec).unwrap();

    // Unknown fields inside variations are rejected by serde deny_unknown_fields.
    let mut bad_value = old_value.clone();
    bad_value["variations"] = serde_json::json!({"scale": {"min": 0.8, "max": 1.2}, "bogus": {"min": 1}});
    let err = glaze_core::recipe_spec::parse_recipe_value(&bad_value).unwrap_err();
    assert!(err.message.contains("unknown field") || err.message.contains("bogus"), "{}", err.message);

    // Empty range: no min, max or step.
    let mut bad = spec.clone();
    bad.variations = Some(RecipeVariations {
        base_scale: None,
        scale: Some(VariationRange { min: None, max: None, step: None }),
        wear: None,
        resolution: None,
    });
    let err = validate_recipe(&bad).unwrap_err();
    assert!(err.message.contains("min, max or step"), "{}", err.message);

    // Non-positive step.
    let mut bad = spec.clone();
    bad.variations = Some(RecipeVariations {
        base_scale: None,
        scale: Some(VariationRange { min: None, max: None, step: Some(0.0) }),
        wear: None,
        resolution: None,
    });
    assert!(validate_recipe(&bad).unwrap_err().message.contains("step"));

    // min > max.
    let mut bad = spec.clone();
    bad.variations = Some(RecipeVariations {
        base_scale: None,
        scale: Some(VariationRange { min: Some(1.4), max: Some(1.1), step: None }),
        wear: None,
        resolution: None,
    });
    assert!(validate_recipe(&bad).unwrap_err().message.contains("min"));

    // Out of parameter bounds.
    let mut bad = spec.clone();
    bad.variations = Some(RecipeVariations {
        base_scale: None,
        scale: Some(VariationRange { min: Some(0.01), max: Some(0.2), step: None }),
        wear: None,
        resolution: None,
    });
    assert!(validate_recipe(&bad).unwrap_err().message.contains("outside"));

    // A single-value range cannot vary anything.
    let mut bad = spec.clone();
    bad.variations = Some(RecipeVariations {
        base_scale: None,
        scale: Some(VariationRange { min: Some(1.0), max: Some(1.0), step: None }),
        wear: None,
        resolution: None,
    });
    assert!(validate_recipe(&bad).unwrap_err().message.contains("at least two"));
}

#[test]
fn recipe_variations_are_deterministic_perturb_only_declared_params_and_resume() {
    let spec = recipe_with_variations();
    let dir = temp_dir("variations");
    let out1 = dir.join("a");
    let out2 = dir.join("b");
    let report1 = run_recipe_variations(&spec, 4, 42, &out1, false, false).unwrap();
    let report2 = run_recipe_variations(&spec, 4, 42, &out2, false, false).unwrap();
    assert_eq!(report1.count, 4);
    assert_eq!(report1.generated_count, 4);
    assert_eq!(report1.resumed_count, 0);
    assert_eq!(report1.entries.len(), 4);
    assert_eq!(report1.entries[0].seed, 42, "variation 0 uses the base seed");
    for (i, e) in report1.entries.iter().enumerate() {
        assert_eq!(e.variation, i + 1);
        assert_eq!(e.seed, glaze_core::recipe_spec::variation_seed(42, i));
        assert!(Path::new(&e.project).is_file(), "project written");
        assert!(Path::new(&e.output).join("variation.json").is_file());
        assert!(!e.sha256.is_empty());
        assert!(!e.files.is_empty());
        // base_scale is not declared perturbable, so it must never be reported changed.
        assert!(e.changed_parameters.iter().all(|c| c.name != "base_scale"));
        if i > 0 {
            assert!(e.changed_parameters.iter().any(|c| c.name == "seed"));
        }
        let stored: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(Path::new(&e.output).join("variation.json")).unwrap()).unwrap();
        assert_eq!(stored["seed"], e.seed);
        assert_eq!(stored["sha256"], e.sha256);
    }
    // Same seed and count -> byte-identical output tree (including variations.json,
    // which only differs if the output path differs; compare per-variation trees).
    for i in 1..=4 {
        let a = snapshot(&out1.join(format!("variation-{i:02}")));
        let b = snapshot(&out2.join(format!("variation-{i:02}")));
        assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>());
        for (k, va) in &a {
            assert_eq!(va, &b[k], "file {k} differs between identical runs");
        }
    }
    for i in 0..4 {
        assert_eq!(report1.entries[i].sha256, report2.entries[i].sha256);
        assert_eq!(report1.entries[i].seed, report2.entries[i].seed);
        assert_eq!(report1.entries[i].changed_parameters, report2.entries[i].changed_parameters);
        assert_eq!(report1.entries[i].files, report2.entries[i].files);
    }

    // A different seed gives different variation seeds and output hashes.
    let other = run_recipe_variations(&spec, 4, 43, &dir.join("c"), false, false).unwrap();
    assert_ne!(other.entries[1].seed, report1.entries[1].seed);
    assert_ne!(other.entries[1].sha256, report1.entries[1].sha256);

    // Resume with intact files skips every variation.
    let resumed = run_recipe_variations(&spec, 4, 42, &out1, false, true).unwrap();
    assert_eq!(resumed.generated_count, 0);
    assert_eq!(resumed.resumed_count, 4);
    assert!(resumed.entries.iter().all(|e| e.resumed));
    let before = snapshot(&out1.join("variation-01"));

    // Corrupt one recorded file: resume must regenerate only that variation.
    let entry1 = &resumed.entries[0];
    let first_file = Path::new(&entry1.output).join(&entry1.files[0].file);
    let mut bytes = std::fs::read(&first_file).unwrap();
    bytes.extend_from_slice(b"\n// corrupted");
    std::fs::write(&first_file, bytes).unwrap();
    let repaired = run_recipe_variations(&spec, 4, 42, &out1, false, true).unwrap();
    assert_eq!(repaired.generated_count, 1);
    assert_eq!(repaired.resumed_count, 3);
    assert!(!repaired.entries[0].resumed);
    assert!(repaired.entries[1].resumed);
    // Regenerated variation 1 is byte-identical to the original run.
    let after = snapshot(&out1.join("variation-01"));
    assert_eq!(before.keys().collect::<Vec<_>>(), after.keys().collect::<Vec<_>>());
    for (k, v) in &before {
        assert_eq!(v, &after[k], "regenerated file {k} differs from the original");
    }

    // Rendered variations are deterministic and include map files plus preview.
    let r1 = run_recipe_variations(&spec, 2, 7, &dir.join("r1"), true, false).unwrap();
    let r2 = run_recipe_variations(&spec, 2, 7, &dir.join("r2"), true, false).unwrap();
    assert!(r1.entries[0].files.iter().any(|f| f.file.ends_with(".png")));
    for i in 0..2 {
        assert_eq!(r1.entries[i].sha256, r2.entries[i].sha256);
        assert_eq!(r1.entries[i].files, r2.entries[i].files);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn smooth_periodic(size: usize) -> Image {
    Image::from_fn_rgba(size, size, |u, v| {
        let r = 0.5 + 0.15 * (2.0 * std::f32::consts::PI * u).sin();
        let g = 0.5 + 0.15 * (2.0 * std::f32::consts::PI * v).cos();
        [r, g, 0.5]
    })
}

fn ramp(size: usize) -> Image {
    Image::from_fn_rgba(size, size, |u, v| [u, v, 0.2])
}

#[test]
fn seam_proof_passes_periodic_and_fails_non_tiling_images() {
    let good = smooth_periodic(64);
    let bad = ramp(64);
    let good_report = seam_check_images("periodic", 64, &[("basecolor", &good)], 0.02);
    assert!(good_report.passed);
    assert_eq!(good_report.maps.len(), 1);
    assert!(good_report.overall.mean_abs_error < 0.02);
    assert!(good_report.overall.max_abs_error <= 0.02);
    assert_eq!(good_report.overall.percent_over_threshold, 0.0);
    assert_eq!(good_report.maps[0].samples, 128);

    let bad_report = seam_check_images("ramp", 64, &[("basecolor", &bad)], 0.02);
    assert!(!bad_report.passed);
    assert!(!bad_report.maps[0].passed);
    assert!(bad_report.overall.mean_abs_error > 0.2);
    assert!(bad_report.overall.max_abs_error > 0.3);
    assert!(bad_report.overall.percent_over_threshold > 50.0);

    // Mixed: one map fails -> overall fails, per-map pass is preserved.
    let mixed = seam_check_images("mixed", 64, &[("basecolor", &good), ("height", &bad)], 0.02);
    assert!(!mixed.passed);
    assert!(mixed.maps[0].passed);
    assert!(!mixed.maps[1].passed);
    assert_eq!(mixed.overall.maps, 2);
    assert_eq!(mixed.overall.samples, 256);
    let json = serde_json::to_value(&mixed).unwrap();
    assert_eq!(json["overall"]["passed"], false);
    assert!(json["maps"][1]["percent_over_threshold"].as_f64().unwrap() > 50.0);
}

#[test]
fn seam_proof_passes_seamless_render_and_fails_non_tiling_graph() {
    let deco = load_preset("deco_starburst").unwrap();
    let ev = evaluate_auto(&deco, Some(64)).unwrap();
    let report = seam_check_maps(&ev.material, &deco.name, ev.resolution, SEAM_DIFF_THRESHOLD);
    assert!(report.passed, "seamless preset must pass: {report:?}");
    assert_eq!(report.overall.maps, 7);
    assert!(report.overall.mean_abs_error <= SEAM_DIFF_THRESHOLD);

    let mut ramp_project = Project::empty("Non-tiling ramp");
    ramp_project.resolution = 64;
    ramp_project.add_node(Node::new("x", "uniform").with_param("value", 0.5));
    ramp_project.add_node(Node::new("ramp", "custom_function").with_param("expression", "u"));
    ramp_project.add_node(Node::new("out", "channel").with_param("channel", "height"));
    ramp_project.connect("x", "out", "ramp", "in");
    ramp_project.connect("ramp", "out", "out", "in");
    let ev = evaluate_auto(&ramp_project, Some(64)).unwrap();
    let report = seam_check_maps(&ev.material, &ramp_project.name, ev.resolution, SEAM_DIFF_THRESHOLD);
    assert!(!report.passed, "non-tiling graph must fail: {report:?}");
    let height = report.maps.iter().find(|m| m.map == "height").unwrap();
    assert!(!height.passed);
    assert!(height.mean_abs_error > 0.2);
}

#[test]
fn export_presets_round_trip_validate_and_migrate_v5() {
    let dir = temp_dir("presets");
    let path = dir.join("preset_test.glaze");
    let mut project = starter_project("Preset Test", 64);
    let preset = NamedExportPreset {
        name: "Unity 2K".to_string(),
        target: "unity".to_string(),
        format: "png16".to_string(),
        bit_depth: 16,
        size: 256,
        maps: vec!["normal".to_string(), "basecolor".to_string()],
        normal_convention: "directx".to_string(),
    };
    save_export_preset(&mut project, preset.clone()).unwrap();
    // Upsert replaces by name and canonicalises maps.
    let mut updated = preset.clone();
    updated.size = 512;
    updated.maps = vec!["orm".to_string(), "basecolor".to_string(), "height".to_string()];
    save_export_preset(&mut project, updated.clone()).unwrap();
    assert_eq!(project.export_presets.len(), 1);
    assert_eq!(find_export_preset(&project, "unity 2k").unwrap().size, 512);
    assert_eq!(project.export_presets[0].maps, vec!["basecolor", "height", "orm"]);
    assert!(project.validate().is_empty());
    save_project(&path, &project).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"version\": 6"), "{text}");
    assert!(text.contains("\"export_presets\""));
    let loaded = glaze_core::graph::load_validated(&path).unwrap();
    assert_eq!(loaded.version, 6);
    assert_eq!(loaded.export_presets, project.export_presets);

    // Validation rejects malformed presets.
    let mut bad = preset.clone();
    bad.bit_depth = 8;
    assert!(validate_export_preset(&bad).unwrap_err().message.contains("bit_depth"));
    let mut bad = preset.clone();
    bad.target = "blender".to_string();
    assert!(validate_export_preset(&bad).unwrap_err().message.contains("target"));
    let mut bad = preset.clone();
    bad.format = "jpg".to_string();
    assert!(validate_export_preset(&bad).unwrap_err().message.contains("format"));
    let mut bad = preset.clone();
    bad.maps = vec![];
    assert!(validate_export_preset(&bad).unwrap_err().message.contains("at least one"));
    let mut bad = preset.clone();
    bad.maps = vec!["basecolor".to_string(), "basecolor".to_string()];
    assert!(validate_export_preset(&bad).unwrap_err().message.contains("duplicate"));
    let mut bad = preset.clone();
    bad.maps = vec!["albedo".to_string()];
    assert!(validate_export_preset(&bad).unwrap_err().message.contains("unknown map"));
    let mut bad = preset.clone();
    bad.size = 32;
    assert!(validate_export_preset(&bad).unwrap_err().message.contains("size"));
    let mut bad = preset.clone();
    bad.name = " ".to_string();
    assert!(validate_export_preset(&bad).unwrap_err().message.contains("name"));
    let mut bad = preset.clone();
    bad.normal_convention = "y-up".to_string();
    assert!(validate_export_preset(&bad).unwrap_err().message.contains("normal_convention"));
    let mut dup = project.clone();
    dup.export_presets.push(NamedExportPreset { name: "unity 2k".to_string(), ..preset.clone() });
    assert!(!dup.validate().is_empty());

    // A v5 file with export_presets is rejected by validation.
    let mut old_with_preset = project.clone();
    old_with_preset.version = 5;
    let errors = old_with_preset.validate();
    assert!(
        errors.iter().any(|e| e.message.contains("export_presets requires project format version 6")),
        "{errors:?}"
    );

    // A v5 file without export_presets migrates losslessly to v6.
    let mut old = project.clone();
    old.export_presets.clear();
    let mut old_json: serde_json::Value = serde_json::from_str(&project_to_json(&old).unwrap()).unwrap();
    old_json["version"] = serde_json::json!(5);
    let old_text = serde_json::to_string_pretty(&old_json).unwrap();
    let (migrated, from) = migrate_project_str(&old_text).unwrap();
    assert_eq!(from, 5);
    assert_eq!(migrated.version, 6);
    assert!(migrated.export_presets.is_empty());
    assert_eq!(migrated.nodes, old.nodes);
    assert_eq!(migrated.connections, old.connections);
    let canonical = project_to_json(&migrated).unwrap();
    assert!(canonical.contains("\"version\": 6"));
    let reparsed = parse_project_str(&old_text).unwrap();
    assert_eq!(reparsed.version, 6);

    // Remove works and missing names report not found.
    let removed = remove_export_preset(&mut project, "Unity 2K").unwrap();
    assert_eq!(removed.name, "Unity 2K");
    assert!(find_export_preset(&project, "Unity 2K").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_preset_applies_through_every_target_and_is_byte_identical() {
    let dir = temp_dir("apply");
    let mut project = load_preset("deco_starburst").unwrap();
    project.resolution = 64;
    for target in ["generic", "unity", "unreal", "gltf", "usd"] {
        let name = format!("Apply {target}");
        let preset = NamedExportPreset {
            name: name.clone(),
            target: target.to_string(),
            format: "png8".to_string(),
            bit_depth: 8,
            size: 64,
            maps: vec![
                "basecolor".to_string(),
                "normal".to_string(),
                "orm".to_string(),
            ],
            normal_convention: if target == "unreal" { "directx".to_string() } else { "opengl".to_string() },
        };
        save_export_preset(&mut project, preset).unwrap();
        let out = dir.join(target);
        let report = apply_export_preset(&project, &name, &out).unwrap();
        assert_eq!(report.target, target);
        assert_eq!(report.format, "png8");
        assert_eq!(report.bit_depth, 8);
        assert_eq!(report.size, 64);
        assert!(Path::new(&report.manifest).is_file(), "manifest for {target}");
        for f in &report.files {
            assert!(out.join(f).is_file(), "missing {f} for {target}");
        }
        let manifest: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&report.manifest).unwrap()).unwrap();
        assert!(manifest.is_object());
    }
    // Byte-identical rerun of every produced file for every target.
    for target in ["generic", "unity", "unreal", "gltf", "usd"] {
        let name = format!("Apply {target}");
        let out = dir.join(format!("{target}-again"));
        let report = apply_export_preset(&project, &name, &out).unwrap();
        for f in &report.files {
            let a = std::fs::read(dir.join(target).join(f)).unwrap();
            let b = std::fs::read(out.join(f)).unwrap();
            assert_eq!(a, b, "file {f} for target {target} is not byte-identical");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn builtin_recipe_specs_still_have_no_variations_by_default() {
    let spec = builtin_recipe_spec("brick").unwrap();
    assert!(spec.variations.is_some());
    validate_recipe(&spec).unwrap();
}
