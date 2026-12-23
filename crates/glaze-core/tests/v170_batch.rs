//! v1.7.0 batch manifests: TOML input, folder expansion, presets, channels
//! and resolution aliases.

use glaze_core::batch::{
    load_batch_file, parse_batch_str, run_batch_file, validate_batch_file, BatchJobStatus,
};
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn project(name: &str) -> PathBuf {
    workspace_root()
        .join("examples/materials")
        .join(format!("{name}.glaze"))
}

fn toml_path(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glaze-v170-batch-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn toml_manifest_parses_comments_escapes_arrays_and_multiple_jobs() {
    let text = r#"
# top-level comment
description = "Two \"quoted\" jobs"
workers = 2

[[jobs]]
id = "unity"
project = "a.glaze"
out = "out/unity"
preset = "unity"
resolution = 64

[[jobs]]
id = "channels"
project = "b.glaze" # trailing comment
out = "out/channels"
target = "generic"
format = "png8"
size = 64
channels = [
  "basecolor",
  "normal",
]
"#;
    let model = parse_batch_str(text, Some("toml")).unwrap();
    assert_eq!(model.description.as_deref(), Some("Two \"quoted\" jobs"));
    assert_eq!(model.workers, Some(2));
    assert_eq!(model.jobs.len(), 2);
    assert_eq!(model.jobs[0].preset.as_deref(), Some("unity"));
    assert_eq!(model.jobs[0].effective_size(), 64);
    assert_eq!(model.jobs[0].effective_target(), "unity");
    assert_eq!(model.jobs[0].effective_format(), "png8");
    assert_eq!(
        model.jobs[1].effective_maps(),
        vec!["basecolor".to_string(), "normal".to_string()]
    );
}

#[test]
fn toml_parser_reports_line_context_and_rejects_unknown_fields() {
    let bad = "[[jobs]]\nproject = \"x.glaze\"\nout =\n";
    let err = parse_batch_str(bad, Some("toml")).unwrap_err().one_line();
    assert!(err.contains("line 3"), "{err}");
    let unknown = "[[jobs]]\nproject = \"x.glaze\"\nout = \"o\"\npreset = \"unity\"\nbogus = 1\n";
    let err = parse_batch_str(unknown, Some("toml"))
        .unwrap_err()
        .one_line();
    assert!(err.contains("unknown field"), "{err}");
    assert!(err.contains("bogus"), "{err}");
    let unknown_top = "bogus = true\n[[jobs]]\nproject = \"x.glaze\"\n";
    let err = parse_batch_str(unknown_top, Some("toml"))
        .unwrap_err()
        .one_line();
    assert!(err.contains("unknown field"), "{err}");
    let other_table = "[jobs]\nproject = \"x.glaze\"\n";
    let err = parse_batch_str(other_table, Some("toml"))
        .unwrap_err()
        .one_line();
    assert!(err.contains("[[jobs]]"), "{err}");
}

#[test]
fn folder_entries_expand_sorted_and_validate() {
    let dir = temp_dir("folder");
    let mats = dir.join("materials");
    std::fs::create_dir_all(&mats).unwrap();
    for name in ["b.glaze", "a.glaze", "note.txt"] {
        std::fs::copy(project("brick_wall"), mats.join(name)).unwrap();
    }
    let text = r#"
[[jobs]]
id = "wall"
project = "materials"
out = "out"
preset = "unity"
resolution = 64
channels = ["basecolor", "normal", "orm"]
"#;
    let path = dir.join("batch.toml");
    std::fs::write(&path, text).unwrap();
    let model = load_batch_file(&path).unwrap();
    assert_eq!(model.jobs.len(), 2);
    assert_eq!(model.jobs[0].id.as_deref(), Some("wall__a"));
    assert_eq!(model.jobs[1].id.as_deref(), Some("wall__b"));
    assert!(
        model.jobs[0].project.ends_with("a.glaze"),
        "{}",
        model.jobs[0].project
    );
    assert_eq!(model.jobs[0].out, "out/a");
    assert_eq!(model.jobs[1].out, "out/b");
    let validation = validate_batch_file(&path).unwrap();
    assert!(validation.valid, "{:?}", validation.issues);
    assert_eq!(validation.job_count, 2);

    // Empty folder is an error.
    let empty = dir.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    std::fs::write(
        dir.join("empty.toml"),
        "[[jobs]]\nproject = \"empty\"\nout = \"o\"\ntarget = \"generic\"\nformat = \"png8\"\nresolution = 64\n",
    )
    .unwrap();
    let v = validate_batch_file(&dir.join("empty.toml")).unwrap();
    assert!(!v.valid);
    assert!(v.issues[0].message.contains("no .glaze files"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn validation_rejects_conflicts_bad_channels_and_bad_presets() {
    let dir = temp_dir("validation");
    std::fs::copy(project("brick_wall"), dir.join("p.glaze")).unwrap();
    let text = r#"
[[jobs]]
id = "conflict"
project = "p.glaze"
out = "o1"
target = "generic"
format = "png8"
size = 64
maps = ["basecolor"]
channels = ["normal"]

[[jobs]]
id = "preset_channels"
project = "p.glaze"
out = "o2"
preset = "unity"
resolution = 64
channels = ["roughness"]

[[jobs]]
id = "bad_preset"
project = "p.glaze"
out = "o3"
preset = "cryengine"
resolution = 64

[[jobs]]
id = "differing_size"
project = "p.glaze"
out = "o4"
target = "generic"
format = "png8"
size = 64
resolution = 128
"#;
    let path = dir.join("bad.toml");
    std::fs::write(&path, text).unwrap();
    let v = validate_batch_file(&path).unwrap();
    assert!(!v.valid);
    assert!(v
        .issues
        .iter()
        .any(|i| i.job == "conflict" && i.field == "channels" && i.message.contains("not both")));
    assert!(v.issues.iter().any(|i| i.job == "preset_channels"
        && i.field == "channels"
        && i.message.contains("roughness")));
    assert!(v
        .issues
        .iter()
        .any(|i| i.job == "bad_preset" && i.field == "preset"));
    assert!(v
        .issues
        .iter()
        .any(|i| i.job == "differing_size" && i.field == "size"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn toml_manifest_runs_preset_and_channel_jobs_in_parallel() {
    let dir = temp_dir("run");
    let p = project("brick_wall");
    let text = format!(
        r#"
workers = 2

[[jobs]]
id = "unity_brick"
project = "{}"
out = "out/unity"
preset = "unity"
resolution = 64

[[jobs]]
id = "channels_brick"
project = "{}"
out = "out/channels"
target = "generic"
format = "png8"
size = 64
channels = ["basecolor", "roughness", "metallic", "normal", "height"]
"#,
        toml_path(&p),
        toml_path(&p)
    );
    let path = dir.join("batch.toml");
    std::fs::write(&path, text).unwrap();
    // workers = 0 asks the runner to use the manifest's workers hint.
    let report = run_batch_file(&path, 0, None).unwrap();
    assert_eq!(report.workers, 2);
    assert_eq!(report.ok, 2, "{:?}", report.jobs);
    assert_eq!(report.failed, 0);
    assert!(report.jobs.iter().all(|j| j.status == BatchJobStatus::Ok));
    let unity = &report.jobs[0];
    assert_eq!(unity.target, "unity");
    assert_eq!(unity.format, "png8");
    assert_eq!(unity.size, 64);
    assert!(dir.join("out/unity/T_Brick_Wall_BaseColor.png").is_file());
    assert!(dir.join("out/unity/T_Brick_Wall_Normal.png").is_file());
    assert!(dir
        .join("out/unity/T_Brick_Wall_MetallicSmoothness.png")
        .is_file());
    assert!(dir.join("out/unity/T_Brick_Wall_AO.png").is_file());
    assert!(dir.join("out/unity/preset.json").is_file());
    let files: Vec<&str> = unity.files.iter().map(|f| f.name.as_str()).collect();
    assert!(files.contains(&"preset.json"), "{files:?}");
    assert!(
        files.contains(&"T_Brick_Wall_MetallicSmoothness.png"),
        "{files:?}"
    );
    let channels = &report.jobs[1];
    assert_eq!(channels.files.len(), 6, "{:?}", channels.files);
    let channel_names: Vec<&str> = channels.files.iter().map(|f| f.name.as_str()).collect();
    assert!(channel_names.contains(&"manifest.json"));
    assert!(!channel_names.contains(&"orm.png"));
    for f in &channels.files {
        assert!(dir.join("out/channels").join(&f.name).is_file());
        assert!(!f.fnv1a64.is_empty());
    }
    assert!(dir.join("batch-report.json").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn old_json_manifest_still_validates_and_runs() {
    let dir = temp_dir("json");
    let p = project("brick_wall");
    let text = format!(
        r#"{{
  "jobs": [{{
    "id": "legacy",
    "project": "{}",
    "out": "out/legacy",
    "target": "generic",
    "format": "png8",
    "size": 64,
    "maps": ["basecolor", "height"]
  }}]
}}"#,
        toml_path(&p)
    );
    let path = dir.join("jobs.json");
    std::fs::write(&path, text).unwrap();
    let model = load_batch_file(&path).unwrap();
    assert_eq!(model.jobs.len(), 1);
    assert_eq!(model.jobs[0].effective_size(), 64);
    let report = run_batch_file(&path, 1, None).unwrap();
    assert_eq!(report.ok, 1);
    assert!(!report.jobs[0].resumed);
    assert!(dir.join("out/legacy/basecolor.png").is_file());
    assert!(!dir.join("out/legacy/roughness.png").exists());
    let _ = std::fs::remove_dir_all(&dir);
}
