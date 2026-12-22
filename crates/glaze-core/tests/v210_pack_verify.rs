//! v2.1.0 pack safety checks: manifest schema, path escapes, binary/oversized
//! files, duplicate ids and refusal without changing the library.

use glaze_core::packs::{install_pack, verify_pack_folder};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("glaze-v210-{tag}-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let src = entry.path();
        let dst = to.join(entry.file_name());
        if src.is_dir() {
            copy_tree(&src, &dst);
        } else {
            fs::copy(&src, &dst).unwrap();
        }
    }
}

fn starter_pack(tag: &str) -> PathBuf {
    let dir = temp_dir(tag).join("pack");
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/starter");
    copy_tree(&src, &dir);
    dir
}

fn edit_manifest(pack: &Path, f: impl FnOnce(&mut serde_json::Value)) {
    let path = pack.join("pack.json");
    let mut value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    f(&mut value);
    fs::write(path, serde_json::to_string_pretty(&value).unwrap()).unwrap();
}

#[test]
fn valid_pack_passes_verification() {
    let pack = starter_pack("valid");
    let report = verify_pack_folder(&pack).unwrap();
    assert!(report.valid, "errors: {:?}", report.errors);
    assert_eq!(report.pack_id.as_deref(), Some("starter"));
    assert_eq!(report.name.as_deref(), Some("Glaze Starter Pack"));
    assert!(report.files >= 6);
    assert!(report.total_bytes > 0);
    assert!(report.errors.is_empty());
    assert!(report.checks.iter().any(|c| c.contains("symbolic links")));
    assert!(report.checks.iter().any(|c| c.contains("duplicate ids")));
}

#[test]
fn bad_manifest_schema_is_refused() {
    let pack = starter_pack("schema");
    edit_manifest(&pack, |m| {
        m.as_object_mut()
            .unwrap()
            .insert("unexpected".to_string(), serde_json::json!(true));
    });
    let report = verify_pack_folder(&pack).unwrap();
    assert!(!report.valid);
    assert!(report
        .errors
        .iter()
        .any(|e| e.contains("unknown field") || e.contains("unexpected")));
    let library = temp_dir("schema-lib");
    let err = install_pack(&pack, &library).unwrap_err();
    assert!(
        err.one_line().contains("pack refused"),
        "{}",
        err.one_line()
    );
    assert!(!library.join("packs/starter").exists());
}

#[test]
fn escaping_paths_are_refused() {
    let pack = starter_pack("escape");
    edit_manifest(&pack, |m| {
        m["materials"][0]["project"] = serde_json::json!("../outside.glaze");
    });
    let report = verify_pack_folder(&pack).unwrap();
    assert!(!report.valid);
    assert!(report.errors.iter().any(|e| e.contains("relative path")));
    // Backslash and percent-encoded traversal tricks are refused too.
    let pack2 = starter_pack("escape2");
    edit_manifest(&pack2, |m| {
        m["materials"][0]["project"] = serde_json::json!("materials\\..\\..\\outside.glaze");
    });
    let report2 = verify_pack_folder(&pack2).unwrap();
    assert!(!report2.valid);
    let pack3 = starter_pack("escape3");
    edit_manifest(&pack3, |m| {
        m["materials"][0]["project"] = serde_json::json!("materials/%2e%2e/outside.glaze");
    });
    let report3 = verify_pack_folder(&pack3).unwrap();
    assert!(!report3.valid);
}

#[test]
fn binary_and_unsupported_files_are_refused() {
    let pack = starter_pack("binary");
    fs::write(pack.join("tool.exe"), b"MZ\x90\x00\x03\x00\x00\x00").unwrap();
    let report = verify_pack_folder(&pack).unwrap();
    assert!(!report.valid);
    assert!(report
        .errors
        .iter()
        .any(|e| e.contains("unsupported or binary file 'tool.exe'")));

    let pack2 = starter_pack("binary-manifest");
    let manifest = fs::read(pack2.join("pack.json")).unwrap();
    // Make the manifest invalid UTF-8 with NUL bytes.
    let mut bad = manifest.clone();
    bad.extend_from_slice(&[0u8, 0xff, 0xfe]);
    fs::write(pack2.join("pack.json"), &bad).unwrap();
    let report2 = verify_pack_folder(&pack2).unwrap();
    assert!(!report2.valid);
    assert!(report2
        .errors
        .iter()
        .any(|e| e.contains("binary content") || e.contains("invalid pack.json")));

    let pack3 = starter_pack("binary-project");
    fs::write(
        pack3.join("materials/marble.glaze"),
        b"{\"format\":\"glaze\"}\x00\xff",
    )
    .unwrap();
    let report3 = verify_pack_folder(&pack3).unwrap();
    assert!(!report3.valid);
    assert!(report3
        .errors
        .iter()
        .any(|e| e.contains("binary content in text file")));

    let pack4 = starter_pack("bad-thumb");
    fs::write(pack4.join("thumbs/stone_base.png"), b"not a png").unwrap();
    let report4 = verify_pack_folder(&pack4).unwrap();
    assert!(!report4.valid);
    assert!(report4.errors.iter().any(|e| e.contains("bad signature")));
}

#[test]
fn oversized_files_are_refused() {
    let pack = starter_pack("oversized");
    let big = vec![b'a'; glaze_core::packs::PACK_MAX_FILE_BYTES as usize + 1];
    fs::write(pack.join("notes.txt"), big).unwrap();
    let report = verify_pack_folder(&pack).unwrap();
    assert!(!report.valid);
    assert!(report
        .errors
        .iter()
        .any(|e| e.contains("single-file limit")));
}

#[test]
fn duplicate_ids_are_refused() {
    let pack = starter_pack("dup");
    edit_manifest(&pack, |m| {
        // The starter pack has a material "marble" and group "stone_base"; give
        // the material the group's id so two entry kinds share one id.
        m["materials"][0]["id"] = serde_json::json!("stone_base");
    });
    let report = verify_pack_folder(&pack).unwrap();
    assert!(!report.valid);
    assert!(report
        .errors
        .iter()
        .any(|e| e.contains("duplicate id") && e.contains("material preset")));

    // Duplicate within one kind is refused by manifest validation too.
    let pack2 = starter_pack("dup2");
    edit_manifest(&pack2, |m| {
        let first = m["materials"][0].clone();
        m["materials"].as_array_mut().unwrap().push(first);
    });
    let report2 = verify_pack_folder(&pack2).unwrap();
    assert!(!report2.valid);
    assert!(report2.errors.iter().any(|e| e.contains("duplicate")));
}

#[cfg(unix)]
#[test]
fn symlinks_are_refused_and_install_changes_nothing() {
    use std::os::unix::fs::symlink;
    let pack = starter_pack("symlink");
    let outside = temp_dir("outside").join("outside.txt");
    fs::write(&outside, "outside").unwrap();
    symlink(&outside, pack.join("link.txt")).unwrap();
    let report = verify_pack_folder(&pack).unwrap();
    assert!(!report.valid);
    assert!(report.errors.iter().any(|e| e.contains("symbolic link")));
    let library = temp_dir("symlink-lib");
    let err = install_pack(&pack, &library).unwrap_err();
    assert!(err.one_line().contains("pack refused"));
    assert!(
        !library.join("packs").exists()
            || fs::read_dir(library.join("packs"))
                .unwrap()
                .next()
                .is_none()
    );
}
