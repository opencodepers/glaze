use glaze_core::export::fnv1a64;
use glaze_core::graph::load_validated;
use glaze_core::library::{
    create_project_from_entry, export_library_entry, find_entry, insert_group_into_project,
    load_entry_project, load_library_index, refresh_thumbnails, scan_library, search_library,
    thumbnail_path, LibraryKind,
};
use glaze_core::presets::load_preset;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TMP: AtomicU64 = AtomicU64::new(1);

fn temp_dir(tag: &str) -> PathBuf {
    let n = NEXT_TMP.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "glaze-v070-library-{tag}-{}-{n}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn copy_material(root: &Path, name: &str, dest_rel: &str) -> PathBuf {
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/materials")
        .join(format!("{name}.glaze"));
    let dest = root.join(dest_rel);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::copy(&src, &dest).unwrap();
    dest
}

fn hash_file(path: &Path) -> String {
    format!("{:016x}", fnv1a64(&fs::read(path).unwrap()))
}

fn find_project_id(index: &glaze_core::library::LibraryIndex, file: &Path) -> String {
    let file_s = file.display().to_string();
    let target = fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    index
        .entries
        .iter()
        .find(|e| {
            e.kind == LibraryKind::Project
                && e.file
                    .as_deref()
                    .map(|f| {
                        let p = Path::new(f);
                        fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()) == target
                    })
                    .unwrap_or(false)
        })
        .unwrap_or_else(|| panic!("no project entry for {file_s}"))
        .id
        .clone()
}

#[test]
fn scan_indexes_presets_projects_and_groups_and_skips_bad_files() {
    let root = temp_dir("scan");
    let mats = root.join("materials");
    let nested = mats.join("nested");
    fs::create_dir_all(&nested).unwrap();
    let brick = copy_material(&mats, "brick_wall", "brick_wall.glaze");
    let terrain = copy_material(&mats, "terrain_material", "terrain_material.glaze");
    let wood = copy_material(&mats, "wood_planks", "nested/wood_planks.glaze");

    // Malformed JSON, future version and valid JSON with an invalid graph.
    let bad = mats.join("bad.glaze");
    fs::write(&bad, "{ not json").unwrap();
    let future = mats.join("future.glaze");
    let mut doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&brick).unwrap()).unwrap();
    doc["version"] = serde_json::json!(99);
    fs::write(&future, serde_json::to_string_pretty(&doc).unwrap()).unwrap();
    let invalid = mats.join("invalid.glaze");
    fs::write(
        &invalid,
        r#"{"format":"glaze","version":3,"name":"Unknown Node","resolution":64,"nodes":[{"id":"m","type":"does_not_exist"}],"connections":[]}"#,
    )
    .unwrap();

    let before: Vec<Vec<u8>> = [&brick, &terrain, &wood, &bad, &future, &invalid]
        .iter()
        .map(|p| fs::read(p).unwrap())
        .collect();

    let lib = root.join("library");
    let index = scan_library(&mats, &lib).unwrap();

    let presets = index
        .entries
        .iter()
        .filter(|e| e.kind == LibraryKind::Preset)
        .count();
    let projects = index
        .entries
        .iter()
        .filter(|e| e.kind == LibraryKind::Project)
        .count();
    let groups: Vec<_> = index
        .entries
        .iter()
        .filter(|e| e.kind == LibraryKind::Group)
        .collect();
    assert_eq!(presets, 26, "26 built-in presets");
    assert_eq!(projects, 3, "three recursive project files");
    assert_eq!(groups.len(), 2, "saved groups from preset and file project");
    assert!(groups.iter().any(|g| {
        g.group_id.as_deref() == Some("stone_base")
            && g.group_source.as_deref() == Some("preset:terrain_material")
            && g.preset.as_deref() == Some("terrain_material")
    }));
    assert!(groups.iter().any(|g| {
        g.group_id.as_deref() == Some("stone_base")
            && g.group_source.as_deref() == Some(terrain.display().to_string().as_str())
    }));

    assert_eq!(index.skipped.len(), 3, "bad + future + invalid skipped");
    assert!(index.skipped.iter().any(|s| s.path.ends_with("bad.glaze")
        && (s.reason.contains("E_PARSE") || s.reason.contains("parse"))));
    assert!(index
        .skipped
        .iter()
        .any(|s| s.path.ends_with("future.glaze")
            && (s.reason.contains("E_VERSION") || s.reason.contains("upgrade"))));
    assert!(index
        .skipped
        .iter()
        .any(|s| s.path.ends_with("invalid.glaze") && s.reason.contains("validation failed")));
    let skipped_paths: Vec<_> = index.skipped.iter().map(|s| s.path.clone()).collect();
    let mut sorted_paths = skipped_paths.clone();
    sorted_paths.sort();
    assert_eq!(skipped_paths, sorted_paths, "skipped files sorted by path");

    // Deterministic ordering across scans and saved index reload.
    let lib2 = root.join("library2");
    let index2 = scan_library(&mats, &lib2).unwrap();
    assert_eq!(index.entries, index2.entries);
    assert_eq!(index.skipped, index2.skipped);
    let loaded = load_library_index(&lib).unwrap();
    assert_eq!(loaded, index);
    for pair in index.entries.windows(2) {
        let a = &pair[0];
        let b = &pair[1];
        let rank = |k: LibraryKind| match k {
            LibraryKind::Preset => 0,
            LibraryKind::Project => 1,
            LibraryKind::Group => 2,
        };
        let ord = (rank(a.kind), a.name.to_lowercase(), a.id.clone()).cmp(&(
            rank(b.kind),
            b.name.to_lowercase(),
            b.id.clone(),
        ));
        assert!(
            ord != std::cmp::Ordering::Greater,
            "entries not sorted: {} vs {}",
            a.id,
            b.id
        );
    }

    // Metadata is plain and tags/category are populated.
    let brick_entry = index
        .entries
        .iter()
        .find(|e| e.id == "preset:brick_wall")
        .unwrap();
    assert_eq!(brick_entry.kind, LibraryKind::Preset);
    assert_eq!(brick_entry.category, "preset");
    assert!(brick_entry.tags.iter().any(|t| t == "brick_wall"));
    assert_eq!(
        brick_entry.source_hash,
        hash_file(&brick),
        "preset hash equals copied project bytes"
    );
    let w = find_project_id(&index, &wood);
    let wood_entry = find_entry(&index, &w).unwrap();
    assert_eq!(wood_entry.category, "material");
    assert!(wood_entry.tags.iter().any(|t| t == "wood_planks"));
    assert_eq!(wood_entry.source_hash, hash_file(&wood));

    // Scanning and saving the index never touched a source file.
    for (path, bytes) in [&brick, &terrain, &wood, &bad, &future, &invalid]
        .iter()
        .zip(before.iter())
    {
        assert_eq!(
            &fs::read(path).unwrap(),
            bytes,
            "source file changed: {}",
            path.display()
        );
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn search_filters_by_name_tag_category_preset_and_group_source() {
    let root = temp_dir("search");
    let mats = root.join("materials");
    fs::create_dir_all(&mats).unwrap();
    copy_material(&mats, "terrain_material", "terrain_material.glaze");
    let lib = root.join("library");
    let index = scan_library(&mats, &lib).unwrap();

    let by_name = search_library(&index, Some("terrain"), None, None, None, None);
    assert!(by_name.iter().any(|e| e.id == "preset:terrain_material"));
    assert!(by_name.iter().all(|e| {
        e.name.to_lowercase().contains("terrain")
            || e.description.to_lowercase().contains("terrain")
            || e.tags.iter().any(|t| t.contains("terrain"))
            || e.group_source
                .as_deref()
                .map(|s| s.contains("terrain"))
                .unwrap_or(false)
            || e.id.contains("terrain")
    }));

    let by_tag = search_library(&index, None, Some("stone_base"), None, None, None);
    assert_eq!(
        by_tag
            .iter()
            .filter(|e| e.kind == LibraryKind::Group)
            .count(),
        2
    );
    assert!(by_tag
        .iter()
        .all(|e| e.tags.iter().any(|t| t == "stone_base")));

    let by_category = search_library(&index, None, None, Some("material"), None, None);
    assert_eq!(by_category.len(), 1);
    assert_eq!(by_category[0].kind, LibraryKind::Project);

    let by_preset = search_library(&index, None, None, None, Some("terrain_material"), None);
    assert!(by_preset.iter().any(|e| e.id == "preset:terrain_material"));
    assert!(by_preset.iter().any(|e| e.kind == LibraryKind::Group
        && e.group_source.as_deref() == Some("preset:terrain_material")));
    assert!(by_preset
        .iter()
        .all(|e| e.preset.as_deref() == Some("terrain_material")));

    let by_group_source = search_library(
        &index,
        None,
        None,
        None,
        None,
        Some("preset:terrain_material"),
    );
    assert_eq!(by_group_source.len(), 1);
    assert_eq!(by_group_source[0].group_id.as_deref(), Some("stone_base"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn thumbnails_are_real_cached_and_invalidated_by_source_change() {
    let root = temp_dir("thumbs");
    let mats = root.join("materials");
    let nested = mats.join("nested");
    fs::create_dir_all(&nested).unwrap();
    let brick = copy_material(&mats, "brick_wall", "brick_wall.glaze");
    let terrain = copy_material(&mats, "terrain_material", "terrain_material.glaze");
    let wood = copy_material(&mats, "wood_planks", "nested/wood_planks.glaze");
    let brick_before = fs::read(&brick).unwrap();
    let terrain_before = fs::read(&terrain).unwrap();
    let wood_before = fs::read(&wood).unwrap();

    let lib = root.join("library");
    let index = scan_library(&mats, &lib).unwrap();
    let report = refresh_thumbnails(&lib, &index, 64).unwrap();
    assert!(
        report.failed.is_empty(),
        "thumbnail failures: {:?}",
        report.failed
    );
    assert_eq!(report.generated.len(), index.entries.len());
    assert!(report.reused.is_empty());
    for entry in &index.entries {
        let p = thumbnail_path(&lib, entry);
        assert!(p.exists(), "missing thumbnail for {}", entry.id);
        let bytes = fs::read(&p).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "not a PNG: {}", entry.id);
        assert!(bytes.len() > 32);
    }
    // Source files are read-only for thumbnails too.
    assert_eq!(fs::read(&brick).unwrap(), brick_before);
    assert_eq!(fs::read(&terrain).unwrap(), terrain_before);
    assert_eq!(fs::read(&wood).unwrap(), wood_before);
    let cache: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(lib.join("thumbnails.json")).unwrap()).unwrap();
    assert!(cache.is_object());
    assert_eq!(cache.as_object().unwrap().len(), index.entries.len());
    let brick_entry = find_entry(&index, "preset:brick_wall").unwrap();
    assert_eq!(
        cache[&brick_entry.id]["source_hash"],
        serde_json::json!(brick_entry.source_hash)
    );

    // Second refresh reuses everything without rendering again.
    let report2 = refresh_thumbnails(&lib, &index, 64).unwrap();
    assert!(report2.generated.is_empty());
    assert_eq!(report2.reused.len(), index.entries.len());
    assert!(report2.failed.is_empty());

    // Change one nested source file: only that entry regenerates and its thumbnail changes.
    let wood_id = find_project_id(&index, &wood);
    let old_hash = find_entry(&index, &wood_id).unwrap().source_hash.clone();
    let old_thumb = fs::read(thumbnail_path(&lib, find_entry(&index, &wood_id).unwrap())).unwrap();
    let mut doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&wood).unwrap()).unwrap();
    let seed = doc["nodes"][0]["params"]["seed"].as_i64().unwrap_or(3);
    doc["nodes"][0]["params"]["seed"] = serde_json::json!(seed + 7);
    fs::write(&wood, serde_json::to_string_pretty(&doc).unwrap()).unwrap();

    let index3 = scan_library(&mats, &lib).unwrap();
    let new_hash = find_entry(&index3, &wood_id).unwrap().source_hash.clone();
    assert_ne!(old_hash, new_hash, "source hash tracks file change");
    let report3 = refresh_thumbnails(&lib, &index3, 64).unwrap();
    assert!(report3.failed.is_empty(), "{:?}", report3.failed);
    assert_eq!(report3.generated, vec![wood_id.clone()]);
    assert_eq!(report3.reused.len(), index3.entries.len() - 1);
    let new_thumb = fs::read(thumbnail_path(&lib, find_entry(&index3, &wood_id).unwrap())).unwrap();
    assert_ne!(
        old_thumb, new_thumb,
        "thumbnail must be rebuilt from the changed render"
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn export_and_insert_work_for_preset_project_and_group() {
    let root = temp_dir("export");
    let mats = root.join("materials");
    fs::create_dir_all(&mats).unwrap();
    copy_material(&mats, "brick_wall", "brick_wall.glaze");
    copy_material(&mats, "terrain_material", "terrain_material.glaze");
    let lib = root.join("library");
    let index = scan_library(&mats, &lib).unwrap();
    let report = refresh_thumbnails(&lib, &index, 64).unwrap();
    assert!(report.failed.is_empty(), "{:?}", report.failed);

    // Preset export includes project + cached thumbnail.
    let out = root.join("out-preview");
    let preset_path = export_library_entry(&lib, &index, "preset:brick_wall", &out).unwrap();
    assert_eq!(preset_path.file_name().unwrap(), "brick_wall.glaze");
    assert!(load_validated(&preset_path).is_ok());
    assert!(out.join("brick_wall_thumb.png").exists());
    let created = create_project_from_entry(&index, "preset:brick_wall").unwrap();
    assert_eq!(created.name, "Brick Wall");

    // Project export reads and saves a valid project.
    let project_entry = index
        .entries
        .iter()
        .find(|e| e.kind == LibraryKind::Project)
        .unwrap();
    let out_proj = root.join("out-proj");
    let proj_path = export_library_entry(&lib, &index, &project_entry.id, &out_proj).unwrap();
    assert!(load_validated(&proj_path).is_ok());

    // Group export builds a real preview project embedding the saved group.
    let group_entry = index
        .entries
        .iter()
        .find(|e| {
            e.kind == LibraryKind::Group
                && e.group_id.as_deref() == Some("stone_base")
                && e.preset.as_deref() == Some("terrain_material")
        })
        .unwrap();
    let group_project = load_entry_project(group_entry).unwrap();
    assert!(group_project.groups.iter().any(|g| g.id == "stone_base"));
    assert!(group_project.nodes.iter().any(|n| n.node_type == "group"));
    let out_group = root.join("out-group");
    let group_path = export_library_entry(&lib, &index, &group_entry.id, &out_group).unwrap();
    let exported_group = load_validated(&group_path).unwrap();
    assert!(exported_group.groups.iter().any(|g| g.id == "stone_base"));
    assert!(out_group.join("stone_base_thumb.png").exists());

    // Inserting a saved group twice into an open graph stays valid and allocates unique ids.
    let mut target = load_preset("brick_wall").unwrap();
    let source = load_preset("terrain_material").unwrap();
    let node1 = insert_group_into_project(&mut target, &source, "stone_base").unwrap();
    assert_eq!(target.node(&node1).unwrap().node_type, "group");
    assert!(target.groups.iter().any(|g| g.id == "stone_base"));
    assert!(target.validate().is_empty(), "{:?}", target.validate());
    let node2 = insert_group_into_project(&mut target, &source, "stone_base").unwrap();
    assert_ne!(node1, node2);
    assert!(target.groups.iter().any(|g| g.id == "stone_base_2"));
    assert!(target.validate().is_empty(), "{:?}", target.validate());
    let _ = fs::remove_dir_all(&root);
}
