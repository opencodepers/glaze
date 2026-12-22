//! On-disk material and node preset packs (v1.4.0).
//!
//! A pack is a folder with a `pack.json` manifest, material `.glaze` projects and
//! optional thumbnails. Installed packs live under `<library>/packs/<pack-id>/`.
//! Node presets store a node type and raw parameter values; they are validated
//! against the active built-in and plugin registry before install or use.

use crate::error::{GlazeError, Result};
use crate::graph::{load_validated, save_project, Node, Project};
use crate::plugins::{active_registry, NodeLookup};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Format identifier in every `pack.json`.
pub const PACK_FORMAT: &str = "glaze-pack";
/// Current pack manifest version (v2 adds plugin specs to the manifest).
pub const PACK_VERSION: u32 = 2;
/// Manifest versions this build accepts (v1 packs carry no plugins).
pub const SUPPORTED_PACK_VERSIONS: [u32; 2] = [1, 2];
/// Library-relative state file that records enabled/disabled packs.
pub const PACK_STATE_FILE: &str = "pack-state.json";
/// Id of the bundled starter pack.
pub const BUNDLED_PACK_ID: &str = "starter";
/// Folder under the library directory that holds installed packs.
pub const PACKS_DIR: &str = "packs";
/// Largest single file accepted inside a pack, in bytes (8 MiB).
pub const PACK_MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
/// Largest total size accepted for a pack folder, in bytes (64 MiB).
pub const PACK_MAX_TOTAL_BYTES: u64 = 64 * 1024 * 1024;
/// Largest number of files accepted in one pack folder.
pub const PACK_MAX_FILES: usize = 512;

/// Result of verifying a pack folder before install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackVerifyReport {
    /// True when the pack passed every check and can be installed.
    pub valid: bool,
    /// Pack id from the manifest when the manifest parsed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_id: Option<String>,
    /// Pack name from the manifest when the manifest parsed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Number of files found in the pack folder.
    pub files: usize,
    /// Total size of those files in bytes.
    pub total_bytes: u64,
    /// Names of the checks that were run, in order.
    pub checks: Vec<String>,
    /// Human-readable reasons the pack was refused; empty when valid.
    pub errors: Vec<String>,
}

impl PackVerifyReport {
    fn new() -> Self {
        Self {
            valid: false,
            pack_id: None,
            name: None,
            files: 0,
            total_bytes: 0,
            checks: Vec::new(),
            errors: Vec::new(),
        }
    }

    fn finish(mut self) -> Self {
        self.valid = self.errors.is_empty();
        self
    }
}

const BUNDLED_MANIFEST: &str = include_str!("../../../packs/starter/pack.json");
const BUNDLED_MARBLE: &str = include_str!("../../../packs/starter/materials/marble.glaze");
const BUNDLED_COPPER: &str = include_str!("../../../packs/starter/materials/copper_patina.glaze");
const BUNDLED_STONE_GROUP: &str = include_str!("../../../packs/starter/groups/stone_base.glaze");
const BUNDLED_STONE_THUMB: &[u8] = include_bytes!("../../../packs/starter/thumbs/stone_base.png");
const BUNDLED_TILES_PLUGIN: &str =
    include_str!("../../../packs/starter/plugins/starter_tiles.json");

/// One material preset inside a pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackMaterial {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Relative path to a valid `.glaze` project inside the pack folder.
    pub project: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
}

/// One reusable node preset (node type plus raw parameter values) inside a pack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackNodePreset {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub node_type: String,
    #[serde(default)]
    pub params: BTreeMap<String, Json>,
}

/// One reusable saved group preset inside a pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackGroupPreset {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Group definition id inside the referenced project.
    pub group: String,
    /// Relative path to a valid `.glaze` project that contains the group.
    pub project: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
}

/// One declarative plugin spec bundled in a pack (`glaze-plugin` JSON file).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackPlugin {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Relative path to a `glaze-plugin` JSON file inside the pack folder.
    pub spec: String,
}

/// `pack.json` manifest for a pack folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackManifest {
    pub format: String,
    pub version: u32,
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default)]
    pub materials: Vec<PackMaterial>,
    #[serde(default)]
    pub node_presets: Vec<PackNodePreset>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<PackGroupPreset>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugins: Vec<PackPlugin>,
}

/// An installed pack and its folder under `<library>/packs/`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstalledPack {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub path: String,
    /// Enabled state: disabled packs stay installed but their plugins do not load.
    pub enabled: bool,
    pub materials: Vec<PackMaterial>,
    pub node_presets: Vec<PackNodePreset>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<PackGroupPreset>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugins: Vec<PackPlugin>,
}

impl InstalledPack {
    pub fn from_manifest(manifest: PackManifest, dir: &Path) -> Self {
        Self {
            id: manifest.id,
            name: manifest.name,
            description: manifest.description,
            path: dir.display().to_string(),
            enabled: true,
            materials: manifest.materials,
            node_presets: manifest.node_presets,
            groups: manifest.groups,
            plugins: manifest.plugins,
        }
    }
}

/// Enabled/disabled state of installed packs, stored in `<library>/pack-state.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackState {
    #[serde(default)]
    pub disabled: Vec<String>,
}

fn valid_id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
        && text
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
}

fn safe_relative(text: &str) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    // Reject absolute paths, parent traversal, separators that differ by platform,
    // NUL bytes, drive prefixes and percent-encoded traversal tricks.
    if text.contains('\\') || text.contains('\0') || text.contains(':') || text.contains('%') {
        return false;
    }
    let path = Path::new(text);
    !path.is_absolute() && path.components().all(|c| matches!(c, Component::Normal(_)))
}

fn safe_join(pack_dir: &Path, rel: &str) -> Option<PathBuf> {
    if !safe_relative(rel) {
        return None;
    }
    let root = fs::canonicalize(pack_dir).ok()?;
    let candidate = pack_dir.join(rel);
    if fs::symlink_metadata(&candidate).is_err() {
        return None;
    }
    let real = fs::canonicalize(&candidate).ok()?;
    if !real.starts_with(&root) {
        return None;
    }
    Some(candidate)
}

fn collect_pack_files(
    dir: &Path,
    root: &Path,
    rel_prefix: &str,
    report: &mut PackVerifyReport,
    files: &mut Vec<(String, PathBuf)>,
) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            report.errors.push(format!(
                "cannot read folder '{}': {e}",
                if rel_prefix.is_empty() {
                    ".".to_string()
                } else {
                    rel_prefix.to_string()
                }
            ));
            return;
        }
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for path in paths {
        let rel = match path.strip_prefix(root) {
            Ok(r) => r.to_string_lossy().replace('\\', "/"),
            Err(_) => path.to_string_lossy().to_string(),
        };
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) => {
                report.errors.push(format!("cannot stat '{rel}': {e}"));
                continue;
            }
        };
        if meta.file_type().is_symlink() {
            report
                .errors
                .push(format!("symbolic link '{rel}' is not allowed in a pack"));
            continue;
        }
        if meta.is_dir() {
            collect_pack_files(&path, root, &rel, report, files);
            continue;
        }
        if !meta.is_file() {
            report.errors.push(format!("'{rel}' is not a regular file"));
            continue;
        }
        report.files += 1;
        let len = meta.len();
        report.total_bytes = report.total_bytes.saturating_add(len);
        if len > PACK_MAX_FILE_BYTES {
            report.errors.push(format!(
                "file '{rel}' is {len} bytes; the single-file limit is {PACK_MAX_FILE_BYTES} bytes"
            ));
        }
        if report.total_bytes > PACK_MAX_TOTAL_BYTES {
            if !report
                .errors
                .iter()
                .any(|e| e.starts_with("pack total size"))
            {
                report.errors.push(format!(
                    "pack total size exceeds the limit of {PACK_MAX_TOTAL_BYTES} bytes"
                ));
            }
        }
        if report.files > PACK_MAX_FILES {
            if !report
                .errors
                .iter()
                .any(|e| e.starts_with("pack file count"))
            {
                report.errors.push(format!(
                    "pack file count exceeds the limit of {PACK_MAX_FILES} files"
                ));
            }
        }
        files.push((rel, path));
    }
}

fn check_file_content(rel: &str, path: &Path, len: u64, report: &mut PackVerifyReport) {
    let ext = Path::new(rel)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    let text_ext = matches!(
        ext.as_str(),
        "json" | "glaze" | "glazepreset" | "md" | "txt"
    );
    let image_ext = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp");
    if !text_ext && !image_ext {
        report.errors.push(format!(
            "unsupported or binary file '{rel}': packs allow only .json, .glaze, .glazepreset, .png, .jpg, .jpeg, .webp, .md and .txt files"
        ));
        return;
    }
    if len > PACK_MAX_FILE_BYTES {
        return;
    }
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) => {
            report.errors.push(format!("cannot read '{rel}': {e}"));
            return;
        }
    };
    if text_ext {
        if bytes.contains(&0) {
            report.errors.push(format!(
                "binary content in text file '{rel}': NUL bytes are not allowed"
            ));
        } else if std::str::from_utf8(&bytes).is_err() {
            report.errors.push(format!(
                "binary content in text file '{rel}': file is not valid UTF-8"
            ));
        }
        return;
    }
    let ok = match ext.as_str() {
        "png" => bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]),
        "jpg" | "jpeg" => bytes.starts_with(&[0xff, 0xd8, 0xff]),
        "webp" => bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP",
        _ => false,
    };
    if !ok {
        report.errors.push(format!(
            "image file '{rel}' is not a valid {ext} file (bad signature)"
        ));
    }
}

/// Verify a pack folder without changing anything on disk. Checks the manifest
/// schema, relative paths (no escapes, symlinks or platform tricks), file types
/// and encodings (text must be UTF-8 with no NUL; images need a valid signature),
/// size and file-count limits, duplicate entry ids across all entry kinds,
/// referenced projects/groups and plugin specs.
pub fn verify_pack_folder(pack_dir: &Path) -> Result<PackVerifyReport> {
    let mut report = PackVerifyReport::new();
    report
        .checks
        .push("pack folder exists and has no symbolic links".to_string());
    report
        .checks
        .push("manifest schema and supported version".to_string());
    report
        .checks
        .push("relative paths stay inside the pack folder".to_string());
    report
        .checks
        .push("allowed file types, UTF-8 text and image signatures".to_string());
    report
        .checks
        .push("file size and file count limits".to_string());
    report.changes_none_check();
    if !pack_dir.is_dir() {
        report.errors.push(format!(
            "pack folder '{}' does not exist or is not a directory",
            pack_dir.display()
        ));
        return Ok(report.finish());
    }
    let root = pack_dir.to_path_buf();
    let mut files = Vec::new();
    collect_pack_files(&root, &root, "", &mut report, &mut files);
    for (rel, path) in &files {
        let len = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        check_file_content(rel, path, len, &mut report);
    }
    let has_manifest = files.iter().any(|(rel, _)| rel == "pack.json");
    if !has_manifest {
        report
            .errors
            .push("missing pack.json at the pack folder root".to_string());
        return Ok(report.finish());
    }
    if files
        .iter()
        .any(|(rel, _)| rel.split('/').any(|c| c == ".." || c == "."))
    {
        report
            .errors
            .push("pack contains a path with traversal segments".to_string());
    }
    let manifest = match read_pack_dir(&root) {
        Ok(m) => m,
        Err(e) => {
            report.errors.push(e.one_line());
            return Ok(report.finish());
        }
    };
    report.pack_id = Some(manifest.id.clone());
    report.name = Some(manifest.name.clone());
    // Duplicate ids across every entry kind.
    let mut all_ids: BTreeMap<String, &'static str> = BTreeMap::new();
    let mut add_id = |id: &str, kind: &'static str, errors: &mut Vec<String>| {
        if let Some(prev) = all_ids.insert(id.to_string(), kind) {
            if prev != kind {
                errors.push(format!(
                    "duplicate id '{id}': used by both a {prev} and a {kind}"
                ));
            }
        }
    };
    for m in &manifest.materials {
        add_id(&m.id, "material preset", &mut report.errors);
    }
    for g in &manifest.groups {
        add_id(&g.id, "group preset", &mut report.errors);
    }
    for p in &manifest.node_presets {
        add_id(&p.id, "node preset", &mut report.errors);
    }
    for p in &manifest.plugins {
        add_id(&p.id, "plugin", &mut report.errors);
    }
    // Every referenced path must stay inside the folder and exist as a file.
    let mut refs: Vec<(&str, &str, Option<&str>)> = Vec::new();
    for m in &manifest.materials {
        refs.push(("material preset", &m.project, m.thumbnail.as_deref()));
    }
    for g in &manifest.groups {
        refs.push(("group preset", &g.project, g.thumbnail.as_deref()));
    }
    for p in &manifest.plugins {
        refs.push(("plugin", &p.spec, None));
    }
    for (kind, rel, thumb) in refs {
        if safe_join(&root, rel).is_none() {
            report.errors.push(format!(
                "{kind} path '{rel}' is missing, escapes the pack folder or is a symbolic link"
            ));
        }
        if let Some(thumb) = thumb {
            if safe_join(&root, thumb).is_none() {
                report.errors.push(format!(
                    "{kind} thumbnail '{thumb}' is missing, escapes the pack folder or is a symbolic link"
                ));
            }
        }
    }
    match validate_pack_dir(&root) {
        Ok(_) => {}
        Err(e) => report.errors.push(e.one_line()),
    }
    report
        .checks
        .push("entries, projects, groups and plugin specs are valid".to_string());
    report
        .checks
        .push("duplicate ids across all entry kinds".to_string());
    Ok(report.finish())
}

impl PackVerifyReport {
    fn changes_none_check(&mut self) {
        self.checks.push("no files are changed on disk".to_string());
    }
}

/// Root folder where installed packs live for a library directory.
pub fn packs_root(library_dir: &Path) -> PathBuf {
    library_dir.join(PACKS_DIR)
}

/// Parse and validate a `pack.json` manifest. Relative file paths are checked,
/// but files on disk are only checked by [`validate_pack_dir`].
pub fn parse_manifest_text(text: &str) -> Result<PackManifest> {
    let manifest: PackManifest = serde_json::from_str(text)
        .map_err(|e| GlazeError::parse(format!("invalid pack.json: {e}")))?;
    validate_manifest_shape(&manifest)?;
    Ok(manifest)
}

fn validate_manifest_shape(manifest: &PackManifest) -> Result<()> {
    if manifest.format != PACK_FORMAT {
        return Err(GlazeError::parse(format!(
            "pack format must be '{PACK_FORMAT}', got '{}'",
            manifest.format
        )));
    }
    if !SUPPORTED_PACK_VERSIONS.contains(&manifest.version) {
        return Err(GlazeError::parse(format!(
            "unsupported pack version {} (supported: 1, {PACK_VERSION})",
            manifest.version
        )));
    }
    if manifest.version < 2 && !manifest.plugins.is_empty() {
        return Err(GlazeError::parse(
            "plugin specs in a pack require manifest version 2",
        ));
    }
    if !valid_id(&manifest.id) {
        return Err(GlazeError::parse(format!(
            "invalid pack id '{}': use lowercase letters, digits, '_' or '-'",
            manifest.id
        )));
    }
    if manifest.name.trim().is_empty() {
        return Err(GlazeError::parse("pack name must not be empty"));
    }
    if manifest.materials.is_empty()
        && manifest.node_presets.is_empty()
        && manifest.groups.is_empty()
        && manifest.plugins.is_empty()
    {
        return Err(GlazeError::parse(
            "a pack must contain at least one material, group, node preset or plugin",
        ));
    }
    let reg = active_registry();
    let mut material_ids = BTreeSet::new();
    for m in &manifest.materials {
        if !valid_id(&m.id) {
            return Err(GlazeError::parse(format!(
                "invalid material id '{}': use lowercase letters, digits, '_' or '-'",
                m.id
            )));
        }
        if !material_ids.insert(m.id.clone()) {
            return Err(GlazeError::parse(format!(
                "duplicate material preset id '{}'",
                m.id
            )));
        }
        if m.name.trim().is_empty() {
            return Err(GlazeError::parse(format!(
                "material preset '{}' needs a name",
                m.id
            )));
        }
        if !safe_relative(&m.project) {
            return Err(GlazeError::parse(format!(
                "material preset '{}' project path '{}' must be a relative path inside the pack",
                m.id, m.project
            )));
        }
        if let Some(thumb) = &m.thumbnail {
            if !safe_relative(thumb) {
                return Err(GlazeError::parse(format!(
                    "material preset '{}' thumbnail '{}' must be a relative path inside the pack",
                    m.id, thumb
                )));
            }
        }
    }
    let mut group_ids = BTreeSet::new();
    for g in &manifest.groups {
        if !valid_id(&g.id) {
            return Err(GlazeError::parse(format!(
                "invalid group preset id '{}': use lowercase letters, digits, '_' or '-'",
                g.id
            )));
        }
        if !group_ids.insert(g.id.clone()) {
            return Err(GlazeError::parse(format!(
                "duplicate group preset id '{}'",
                g.id
            )));
        }
        if g.name.trim().is_empty() {
            return Err(GlazeError::parse(format!(
                "group preset '{}' needs a name",
                g.id
            )));
        }
        if g.group.trim().is_empty() {
            return Err(GlazeError::parse(format!(
                "group preset '{}' needs a group id",
                g.id
            )));
        }
        if !safe_relative(&g.project) {
            return Err(GlazeError::parse(format!(
                "group preset '{}' project path '{}' must be a relative path inside the pack",
                g.id, g.project
            )));
        }
        if let Some(thumb) = &g.thumbnail {
            if !safe_relative(thumb) {
                return Err(GlazeError::parse(format!(
                    "group preset '{}' thumbnail '{}' must be a relative path inside the pack",
                    g.id, thumb
                )));
            }
        }
    }
    let mut preset_ids = BTreeSet::new();
    for p in &manifest.node_presets {
        if !valid_id(&p.id) {
            return Err(GlazeError::parse(format!(
                "invalid node preset id '{}': use lowercase letters, digits, '_' or '-'",
                p.id
            )));
        }
        if !preset_ids.insert(p.id.clone()) {
            return Err(GlazeError::parse(format!(
                "duplicate node preset id '{}'",
                p.id
            )));
        }
        if p.name.trim().is_empty() {
            return Err(GlazeError::parse(format!(
                "node preset '{}' needs a name",
                p.id
            )));
        }
        let Some(lookup) = NodeLookup::get(&reg, &p.node_type) else {
            return Err(GlazeError::parse(format!(
                "node preset '{}' uses unknown node type '{}'",
                p.id, p.node_type
            )));
        };
        lookup
            .validate_params(&format!("node preset '{}'", p.id), &p.params)
            .map_err(|e| GlazeError::parse(e.one_line()))?;
    }
    let mut plugin_ids = BTreeSet::new();
    for p in &manifest.plugins {
        if !valid_id(&p.id) {
            return Err(GlazeError::parse(format!(
                "invalid plugin id '{}': use lowercase letters, digits, '_' or '-'",
                p.id
            )));
        }
        if !plugin_ids.insert(p.id.clone()) {
            return Err(GlazeError::parse(format!("duplicate plugin id '{}'", p.id)));
        }
        if p.name.trim().is_empty() {
            return Err(GlazeError::parse(format!("plugin '{}' needs a name", p.id)));
        }
        if !safe_relative(&p.spec) {
            return Err(GlazeError::parse(format!(
                "plugin '{}' spec path '{}' must be a relative path inside the pack",
                p.id, p.spec
            )));
        }
    }
    Ok(())
}

/// Load a pack manifest from a folder.
pub fn read_pack_dir(pack_dir: &Path) -> Result<PackManifest> {
    let path = pack_dir.join("pack.json");
    let text = fs::read_to_string(&path)
        .map_err(|e| GlazeError::io(format!("cannot read '{}': {e}", path.display())))?;
    parse_manifest_text(&text)
        .map_err(|e| GlazeError::parse(format!("'{}': {}", path.display(), e.one_line())))
}

/// Validate every material project and node preset in a pack folder.
pub fn validate_pack_dir(pack_dir: &Path) -> Result<PackManifest> {
    let manifest = read_pack_dir(pack_dir)?;
    for m in &manifest.materials {
        let project_path = pack_dir.join(&m.project);
        load_validated(&project_path).map_err(|e| {
            GlazeError::validation(format!(
                "material preset '{}' ({}) is invalid: {}",
                m.id,
                m.project,
                e.one_line()
            ))
        })?;
        if let Some(thumb) = &m.thumbnail {
            let path = pack_dir.join(thumb);
            if !path.is_file() {
                return Err(GlazeError::parse(format!(
                    "material preset '{}' thumbnail '{}' is missing",
                    m.id, thumb
                )));
            }
        }
    }
    for g in &manifest.groups {
        let project_path = pack_dir.join(&g.project);
        let project = load_validated(&project_path).map_err(|e| {
            GlazeError::validation(format!(
                "group preset '{}' ({}) is invalid: {}",
                g.id,
                g.project,
                e.one_line()
            ))
        })?;
        if !project.groups.iter().any(|def| def.id == g.group) {
            return Err(GlazeError::parse(format!(
                "group preset '{}' references group '{}' which is not in '{}'",
                g.id, g.group, g.project
            )));
        }
        if let Some(thumb) = &g.thumbnail {
            let path = pack_dir.join(thumb);
            if !path.is_file() {
                return Err(GlazeError::parse(format!(
                    "group preset '{}' thumbnail '{}' is missing",
                    g.id, thumb
                )));
            }
        }
    }
    validate_pack_plugins(pack_dir, &manifest)?;
    Ok(manifest)
}

/// Validate the plugin specs of a pack folder: every spec file must exist, pass
/// strict plugin validation, match its manifest id, and not collide with another
/// plugin file in the same pack.
fn validate_pack_plugins(pack_dir: &Path, manifest: &PackManifest) -> Result<Vec<String>> {
    let mut plugin_ids = BTreeSet::new();
    let mut node_ids = BTreeSet::new();
    for p in &manifest.plugins {
        let path = pack_dir.join(&p.spec);
        if !path.is_file() {
            return Err(GlazeError::parse(format!(
                "plugin '{}' spec '{}' is missing",
                p.id, p.spec
            )));
        }
        let spec = crate::plugins::validate_plugin_file(&path).map_err(|e| {
            GlazeError::parse(format!("plugin '{}' ({}) is not valid: {e}", p.id, p.spec))
        })?;
        if spec.id != p.id {
            return Err(GlazeError::parse(format!(
                "plugin '{}' spec file declares id '{}'; they must match",
                p.id, spec.id
            )));
        }
        if !plugin_ids.insert(spec.id.clone()) {
            return Err(GlazeError::parse(format!(
                "duplicate plugin id '{}' in pack",
                spec.id
            )));
        }
        for node in &spec.nodes {
            if !node_ids.insert(node.id.clone()) {
                return Err(GlazeError::parse(format!(
                    "plugin node id '{}' is supplied by more than one plugin in the pack",
                    node.id
                )));
            }
        }
    }
    Ok(plugin_ids.into_iter().collect())
}

fn load_pack_state(library_dir: &Path) -> PackState {
    let path = library_dir.join(PACK_STATE_FILE);
    match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => PackState::default(),
    }
}

fn save_pack_state(library_dir: &Path, state: &PackState) -> Result<()> {
    let path = library_dir.join(PACK_STATE_FILE);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            GlazeError::io(format!(
                "cannot create library folder '{}': {e}",
                parent.display()
            ))
        })?;
    }
    let mut disabled = state.disabled.clone();
    disabled.sort();
    disabled.dedup();
    let clean = PackState { disabled };
    let text = serde_json::to_string_pretty(&clean)
        .map_err(|e| GlazeError::io(format!("cannot serialise pack state: {e}")))?;
    fs::write(&path, format!("{text}\n"))
        .map_err(|e| GlazeError::io(format!("cannot write '{}': {e}", path.display())))
}

/// Installed packs whose id conflicts with `manifest` (plugin id or plugin node id
/// already supplied by another installed pack).
fn plugin_conflicts(
    library_dir: &Path,
    manifest: &PackManifest,
    own_plugin_ids: &BTreeSet<String>,
    own_node_ids: &BTreeSet<String>,
) -> Result<()> {
    let root = packs_root(library_dir);
    if !root.is_dir() {
        return Ok(());
    }
    let mut dirs: Vec<PathBuf> = fs::read_dir(&root)
        .map_err(|e| GlazeError::io(format!("cannot read '{}': {e}", root.display())))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    for dir in dirs {
        let Some(name) = dir.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if name.starts_with('.') || name == manifest.id {
            continue;
        }
        let Ok(other) = read_pack_dir(&dir) else {
            continue;
        };
        for p in &other.plugins {
            if own_plugin_ids.contains(&p.id) {
                return Err(GlazeError::parse(format!(
                    "pack conflicts with installed pack '{}': plugin id '{}' is already installed",
                    other.id, p.id
                )));
            }
            if let Ok(spec) = crate::plugins::validate_plugin_file(&dir.join(&p.spec)) {
                for node in &spec.nodes {
                    if own_node_ids.contains(&node.id) {
                        return Err(GlazeError::parse(format!(
                            "pack conflicts with installed pack '{}': plugin node '{}' is already supplied",
                            other.id, node.id
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}

fn manifest_plugin_ids(
    manifest: &PackManifest,
    pack_dir: &Path,
) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut plugin_ids = BTreeSet::new();
    let mut node_ids = BTreeSet::new();
    for p in &manifest.plugins {
        plugin_ids.insert(p.id.clone());
        if let Ok(spec) = crate::plugins::validate_plugin_file(&pack_dir.join(&p.spec)) {
            for node in &spec.nodes {
                node_ids.insert(node.id.clone());
            }
        }
    }
    (plugin_ids, node_ids)
}

/// Plugin spec files from every enabled installed pack, in deterministic pack order.
pub fn enabled_pack_plugin_specs(library_dir: &Path) -> Vec<PathBuf> {
    let state = load_pack_state(library_dir);
    let root = packs_root(library_dir);
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(&root) else {
        return out;
    };
    let mut dirs: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    dirs.sort();
    for dir in dirs {
        if !dir.is_dir() {
            continue;
        }
        let name = dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if name.starts_with('.') || state.disabled.iter().any(|d| d == name) {
            continue;
        }
        let Ok(manifest) = read_pack_dir(&dir) else {
            continue;
        };
        for p in &manifest.plugins {
            let path = dir.join(&p.spec);
            if path.is_file() {
                out.push(path);
            }
        }
    }
    out
}

/// Enable or disable an installed pack. A disabled pack stays installed and listed,
/// but its plugin specs are not loaded into the active plugin registry.
pub fn set_pack_enabled(library_dir: &Path, id: &str, enabled: bool) -> Result<InstalledPack> {
    if !valid_id(id) {
        return Err(GlazeError::validation(format!("invalid pack id '{id}'")));
    }
    if !packs_root(library_dir).join(id).is_dir() {
        return Err(GlazeError::not_found(format!(
            "pack '{id}' is not installed (use `glaze packs list` or `glaze packs install`)"
        )));
    }
    let mut state = load_pack_state(library_dir);
    state.disabled.retain(|d| d != id);
    if !enabled {
        state.disabled.push(id.to_string());
    }
    save_pack_state(library_dir, &state)?;
    let mut pack = find_pack(library_dir, id)?;
    pack.enabled = enabled;
    Ok(pack)
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to).map_err(|e| {
        GlazeError::io(format!("cannot create pack folder '{}': {e}", to.display()))
    })?;
    for entry in fs::read_dir(from)
        .map_err(|e| GlazeError::io(format!("cannot read pack folder '{}': {e}", from.display())))?
    {
        let entry = entry.map_err(|e| GlazeError::io(format!("cannot read pack entry: {e}")))?;
        let src = entry.path();
        let dst = to.join(entry.file_name());
        let meta = fs::symlink_metadata(&src)
            .map_err(|e| GlazeError::io(format!("cannot stat '{}': {e}", src.display())))?;
        if meta.file_type().is_symlink() {
            return Err(GlazeError::parse(format!(
                "pack '{}' contains a symbolic link '{}'; symlinks are not allowed",
                from.display(),
                src.display()
            )));
        }
        if meta.is_dir() {
            copy_dir(&src, &dst)?;
        } else if meta.is_file() {
            fs::copy(&src, &dst).map_err(|e| {
                GlazeError::io(format!(
                    "cannot copy '{}' to '{}': {e}",
                    src.display(),
                    dst.display()
                ))
            })?;
        }
    }
    Ok(())
}

fn temp_pack_dir(library_dir: &Path, id: &str) -> PathBuf {
    let root = packs_root(library_dir);
    let _ = fs::create_dir_all(&root);
    root.join(format!(".tmp-{id}-{}", std::process::id()))
}

fn place_pack(library_dir: &Path, temp: &Path, id: &str) -> Result<PathBuf> {
    let dest = packs_root(library_dir).join(id);
    if dest.exists() {
        fs::remove_dir_all(&dest).map_err(|e| {
            GlazeError::io(format!(
                "cannot replace installed pack '{}': {e}",
                dest.display()
            ))
        })?;
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", parent.display())))?;
    }
    fs::rename(temp, &dest).map_err(|e| {
        GlazeError::io(format!(
            "cannot install pack into '{}': {e}",
            dest.display()
        ))
    })?;
    Ok(dest)
}

/// Install a pack folder into `<library>/packs/<pack-id>/`. Reinstalling an id
/// replaces the previous copy after the new copy validates.
pub fn install_pack(pack_dir: &Path, library_dir: &Path) -> Result<InstalledPack> {
    let report = verify_pack_folder(pack_dir)?;
    if !report.valid {
        let reasons = report.errors.join("; ");
        return Err(GlazeError::validation(format!("pack refused: {reasons}")));
    }
    let manifest = validate_pack_dir(pack_dir)?;
    let (own_plugin_ids, own_node_ids) = manifest_plugin_ids(&manifest, pack_dir);
    plugin_conflicts(library_dir, &manifest, &own_plugin_ids, &own_node_ids)?;
    let temp = temp_pack_dir(library_dir, &manifest.id);
    let _ = fs::remove_dir_all(&temp);
    if let Err(e) = copy_dir(pack_dir, &temp) {
        let _ = fs::remove_dir_all(&temp);
        return Err(e);
    }
    if let Err(e) = validate_pack_dir(&temp) {
        let _ = fs::remove_dir_all(&temp);
        return Err(e);
    }
    let dest = match place_pack(library_dir, &temp, &manifest.id) {
        Ok(dest) => dest,
        Err(e) => {
            let _ = fs::remove_dir_all(&temp);
            return Err(e);
        }
    };
    Ok(InstalledPack::from_manifest(manifest, &dest))
}

/// Install the bundled starter pack, embedded in the binary.
pub fn install_bundled_pack(library_dir: &Path) -> Result<InstalledPack> {
    let manifest = parse_manifest_text(BUNDLED_MANIFEST)?;
    let temp = temp_pack_dir(library_dir, &manifest.id);
    let _ = fs::remove_dir_all(&temp);
    let write = || -> Result<()> {
        let materials = temp.join("materials");
        fs::create_dir_all(&materials)
            .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", materials.display())))?;
        fs::write(materials.join("marble.glaze"), BUNDLED_MARBLE)
            .map_err(|e| GlazeError::io(format!("cannot write bundled material: {e}")))?;
        fs::write(materials.join("copper_patina.glaze"), BUNDLED_COPPER)
            .map_err(|e| GlazeError::io(format!("cannot write bundled material: {e}")))?;
        let groups = temp.join("groups");
        fs::create_dir_all(&groups)
            .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", groups.display())))?;
        fs::write(groups.join("stone_base.glaze"), BUNDLED_STONE_GROUP)
            .map_err(|e| GlazeError::io(format!("cannot write bundled group preset: {e}")))?;
        let thumbs = temp.join("thumbs");
        fs::create_dir_all(&thumbs)
            .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", thumbs.display())))?;
        fs::write(thumbs.join("stone_base.png"), BUNDLED_STONE_THUMB)
            .map_err(|e| GlazeError::io(format!("cannot write bundled thumbnail: {e}")))?;
        let plugins = temp.join("plugins");
        fs::create_dir_all(&plugins)
            .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", plugins.display())))?;
        fs::write(plugins.join("starter_tiles.json"), BUNDLED_TILES_PLUGIN)
            .map_err(|e| GlazeError::io(format!("cannot write bundled plugin spec: {e}")))?;
        fs::write(temp.join("pack.json"), BUNDLED_MANIFEST)
            .map_err(|e| GlazeError::io(format!("cannot write bundled pack.json: {e}")))?;
        Ok(())
    };
    if let Err(e) = write().and_then(|_| validate_pack_dir(&temp)) {
        let _ = fs::remove_dir_all(&temp);
        return Err(e);
    }
    let dest = match place_pack(library_dir, &temp, &manifest.id) {
        Ok(dest) => dest,
        Err(e) => {
            let _ = fs::remove_dir_all(&temp);
            return Err(e);
        }
    };
    Ok(InstalledPack::from_manifest(manifest, &dest))
}

/// List installed packs in deterministic id order.
pub fn list_packs(library_dir: &Path) -> Result<Vec<InstalledPack>> {
    let root = packs_root(library_dir);
    let state = load_pack_state(library_dir);
    let mut packs = Vec::new();
    if !root.exists() {
        return Ok(packs);
    }
    let mut dirs: Vec<PathBuf> = fs::read_dir(&root)
        .map_err(|e| GlazeError::io(format!("cannot read '{}': {e}", root.display())))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    for dir in dirs {
        let name = dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if name.starts_with('.') {
            continue;
        }
        let manifest = read_pack_dir(&dir)?;
        let mut pack = InstalledPack::from_manifest(manifest, &dir);
        pack.enabled = !state.disabled.iter().any(|d| d == &pack.id);
        packs.push(pack);
    }
    packs.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(packs)
}

/// Find an installed pack by id.
pub fn find_pack(library_dir: &Path, id: &str) -> Result<InstalledPack> {
    list_packs(library_dir)?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| {
            GlazeError::not_found(format!(
                "pack '{id}' is not installed (use `glaze pack list` or `glaze pack install`)"
            ))
        })
}

/// Remove an installed pack and return its manifest summary.
pub fn remove_pack(library_dir: &Path, id: &str) -> Result<InstalledPack> {
    if !valid_id(id) {
        return Err(GlazeError::usage(format!("invalid pack id '{id}'")));
    }
    let pack = find_pack(library_dir, id)?;
    let dir = packs_root(library_dir).join(&pack.id);
    fs::remove_dir_all(&dir).map_err(|e| {
        GlazeError::io(format!(
            "cannot remove pack folder '{}': {e}",
            dir.display()
        ))
    })?;
    let mut state = load_pack_state(library_dir);
    if state.disabled.iter().any(|d| d == id) {
        state.disabled.retain(|d| d != id);
        save_pack_state(library_dir, &state)?;
    }
    Ok(pack)
}

/// Load a material preset project from an installed pack.
pub fn material_project(pack: &InstalledPack, material_id: &str) -> Result<Project> {
    let material = pack
        .materials
        .iter()
        .find(|m| m.id == material_id)
        .ok_or_else(|| {
            GlazeError::not_found(format!(
                "pack '{}' has no material preset '{}'",
                pack.id, material_id
            ))
        })?;
    let dir = PathBuf::from(&pack.path);
    load_validated(dir.join(&material.project)).map_err(|e| {
        GlazeError::validation(format!(
            "material preset '{}:{}' is invalid: {}",
            pack.id,
            material.id,
            e.one_line()
        ))
    })
}

/// Apply a node preset from an installed pack to a node in `project`. The node
/// type must match; parameter keys and values are validated strictly.
pub fn apply_node_preset(
    project: &mut Project,
    pack: &InstalledPack,
    preset_id: &str,
    node_id: &str,
) -> Result<()> {
    let preset = pack
        .node_presets
        .iter()
        .find(|p| p.id == preset_id)
        .ok_or_else(|| {
            GlazeError::not_found(format!(
                "pack '{}' has no node preset '{}'",
                pack.id, preset_id
            ))
        })?;
    let node = project
        .node(node_id)
        .ok_or_else(|| GlazeError::not_found(format!("node '{node_id}' does not exist")))?;
    if node.node_type != preset.node_type {
        return Err(GlazeError::validation(format!(
            "node preset '{}/{}' is for node type '{}', but node '{}' is '{}'",
            pack.id, preset.id, preset.node_type, node_id, node.node_type
        )));
    }
    let node = project
        .nodes
        .iter_mut()
        .find(|n| n.id == node_id)
        .ok_or_else(|| GlazeError::not_found(format!("node '{node_id}' does not exist")))?;
    node.params = preset.params.clone();
    project.validate_strict()?;
    Ok(())
}

/// Installed pack entries as JSON-friendly lines for CLI display.
pub fn pack_entries(pack: &InstalledPack) -> Vec<String> {
    let mut out = Vec::new();
    for m in &pack.materials {
        out.push(format!("material {}:{} ({})", pack.id, m.id, m.name));
    }
    for g in &pack.groups {
        out.push(format!(
            "group {}:{} ({}) <- {}",
            pack.id, g.id, g.name, g.group
        ));
    }
    for p in &pack.node_presets {
        out.push(format!(
            "node {}:{} ({}) -> {}",
            pack.id, p.id, p.name, p.node_type
        ));
    }
    for p in &pack.plugins {
        out.push(format!(
            "plugin {}:{} ({}) <- {}",
            pack.id, p.id, p.name, p.spec
        ));
    }
    out
}

/// Insert the group definitions needed by a group preset from a pack into
/// `project` and add a group instance node. Returns `(group_id, node_id)`.
/// Existing identical definitions are reused; conflicting ids get a suffix.
pub fn insert_group_preset(
    project: &mut Project,
    pack: &InstalledPack,
    preset_id: &str,
    position: Option<[f32; 2]>,
) -> Result<(String, String)> {
    let preset = pack
        .groups
        .iter()
        .find(|g| g.id == preset_id)
        .ok_or_else(|| {
            GlazeError::not_found(format!(
                "pack '{}' has no group preset '{}'",
                pack.id, preset_id
            ))
        })?;
    let source = load_validated(PathBuf::from(&pack.path).join(&preset.project)).map_err(|e| {
        GlazeError::validation(format!(
            "group preset '{}:{}' is invalid: {}",
            pack.id,
            preset.id,
            e.one_line()
        ))
    })?;
    if !source.groups.iter().any(|g| g.id == preset.group) {
        return Err(GlazeError::validation(format!(
            "group preset '{}:{}' references missing group '{}'",
            pack.id, preset.id, preset.group
        )));
    }
    let before = project.clone();
    let result = (|| -> Result<(String, String)> {
        let mut map: BTreeMap<String, String> = BTreeMap::new();
        let mut used: BTreeSet<String> = project.groups.iter().map(|g| g.id.clone()).collect();
        for sg in &source.groups {
            if let Some(existing) = project.groups.iter().find(|g| g.id == sg.id) {
                if existing == sg {
                    map.insert(sg.id.clone(), sg.id.clone());
                    continue;
                }
            }
            let mut target_id = sg.id.clone();
            let mut n = 2;
            while used.contains(&target_id) {
                target_id = format!("{}_{}", sg.id, n);
                n += 1;
            }
            used.insert(target_id.clone());
            map.insert(sg.id.clone(), target_id);
        }
        for sg in &source.groups {
            let target_id = map.get(&sg.id).cloned().unwrap_or_else(|| sg.id.clone());
            if project.groups.iter().any(|g| g.id == target_id) {
                continue;
            }
            let mut copy = sg.clone();
            copy.id = target_id.clone();
            for node in &mut copy.nodes {
                if let Some(gid) = &node.group {
                    if let Some(mapped) = map.get(gid) {
                        node.group = Some(mapped.clone());
                    }
                }
            }
            project.groups.push(copy);
        }
        let target_group = map
            .get(&preset.group)
            .cloned()
            .unwrap_or_else(|| preset.group.clone());
        let mut node_id = "group".to_string();
        let mut n = 2;
        while project.node(&node_id).is_some() {
            node_id = format!("group_{}", n);
            n += 1;
        }
        let mut node = Node::new(node_id.clone(), crate::groups::GROUP_NODE_TYPE)
            .with_group(target_group.clone())
            .with_name(preset.name.clone());
        if let Some(pos) = position {
            node = node.with_position(pos[0], pos[1]);
        }
        project.nodes.push(node);
        project.validate_strict()?;
        Ok((target_group, node_id))
    })();
    match result {
        Ok(v) => Ok(v),
        Err(e) => {
            *project = before;
            Err(e)
        }
    }
}

/// Save a project (or one saved group inside it) as a new pack folder.
/// `thumbnail` is copied into the pack under `thumbs/` and recorded in the manifest.
pub fn export_pack_from_project(
    project: &Project,
    out_dir: &Path,
    id: &str,
    name: &str,
    description: &str,
    group: Option<&str>,
    thumbnail: Option<&Path>,
) -> Result<InstalledPack> {
    if out_dir.join("pack.json").exists() {
        return Err(GlazeError::usage(format!(
            "'{}' already contains pack.json; choose an empty folder",
            out_dir.display()
        )));
    }
    if let Some(thumb) = thumbnail {
        if !thumb.is_file() {
            return Err(GlazeError::io(format!(
                "thumbnail '{}' does not exist",
                thumb.display()
            )));
        }
    }
    let mut manifest = PackManifest {
        format: PACK_FORMAT.to_string(),
        version: PACK_VERSION,
        id: id.to_string(),
        name: name.to_string(),
        description: description.to_string(),
        materials: Vec::new(),
        node_presets: Vec::new(),
        groups: Vec::new(),
        plugins: Vec::new(),
    };
    let project = project.clone();
    if let Some(gid) = group {
        if !project.groups.iter().any(|g| g.id == gid) {
            return Err(GlazeError::not_found(format!(
                "project has no group named '{gid}'"
            )));
        }
        manifest.groups.push(PackGroupPreset {
            id: id.to_string(),
            name: name.to_string(),
            description: description.to_string(),
            group: gid.to_string(),
            project: format!("groups/{id}.glaze"),
            thumbnail: None,
        });
    } else {
        manifest.materials.push(PackMaterial {
            id: id.to_string(),
            name: name.to_string(),
            description: description.to_string(),
            project: format!("materials/{id}.glaze"),
            thumbnail: None,
        });
    }
    let mut thumb_rel = None;
    if let Some(thumb) = thumbnail {
        let ext = thumb
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .filter(|e| matches!(e.as_str(), "png" | "jpg" | "jpeg" | "webp"))
            .unwrap_or_else(|| "png".to_string());
        let rel = format!("thumbs/{id}.{ext}");
        let thumb_dir = out_dir.join("thumbs");
        std::fs::create_dir_all(&thumb_dir)
            .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", thumb_dir.display())))?;
        let dest = out_dir.join(&rel);
        std::fs::copy(thumb, &dest).map_err(|e| {
            GlazeError::io(format!(
                "cannot copy thumbnail '{}' to '{}': {e}",
                thumb.display(),
                dest.display()
            ))
        })?;
        thumb_rel = Some(rel);
    }
    if let Some(m) = manifest.materials.first_mut() {
        m.thumbnail = thumb_rel.clone();
    }
    if let Some(g) = manifest.groups.first_mut() {
        g.thumbnail = thumb_rel;
    }
    // Normalise group preset top-level project so it contains the saved group.
    if group.is_some() && project.groups.is_empty() {
        return Err(GlazeError::validation("group preset project has no groups"));
    }
    let project_rel = if group.is_some() {
        format!("groups/{id}.glaze")
    } else {
        format!("materials/{id}.glaze")
    };
    save_project(out_dir.join(&project_rel), &project)?;
    let manifest_text = serde_json::to_string_pretty(&manifest)
        .map_err(|e| GlazeError::io(format!("cannot serialise pack.json: {e}")))?;
    std::fs::write(out_dir.join("pack.json"), format!("{manifest_text}\n"))
        .map_err(|e| GlazeError::io(format!("cannot write pack.json: {e}")))?;
    let validated = validate_pack_dir(out_dir)?;
    Ok(InstalledPack::from_manifest(validated, out_dir))
}
