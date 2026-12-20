//! On-disk material and node preset packs (v1.4.0).
//!
//! A pack is a folder with a `pack.json` manifest, material `.glaze` projects and
//! optional thumbnails. Installed packs live under `<library>/packs/<pack-id>/`.
//! Node presets store a node type and raw parameter values; they are validated
//! against the active built-in and plugin registry before install or use.

use crate::error::{GlazeError, Result};
use crate::graph::{load_validated, Project};
use crate::plugins::{active_registry, NodeLookup};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Format identifier in every `pack.json`.
pub const PACK_FORMAT: &str = "glaze-pack";
/// Supported pack manifest version.
pub const PACK_VERSION: u32 = 1;
/// Id of the bundled starter pack.
pub const BUNDLED_PACK_ID: &str = "starter";
/// Folder under the library directory that holds installed packs.
pub const PACKS_DIR: &str = "packs";

const BUNDLED_MANIFEST: &str = include_str!("../../../packs/starter/pack.json");
const BUNDLED_MARBLE: &str = include_str!("../../../packs/starter/materials/marble.glaze");
const BUNDLED_COPPER: &str = include_str!("../../../packs/starter/materials/copper_patina.glaze");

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
}

/// An installed pack and its folder under `<library>/packs/`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstalledPack {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub path: String,
    pub materials: Vec<PackMaterial>,
    pub node_presets: Vec<PackNodePreset>,
}

impl InstalledPack {
    pub fn from_manifest(manifest: PackManifest, dir: &Path) -> Self {
        Self {
            id: manifest.id,
            name: manifest.name,
            description: manifest.description,
            path: dir.display().to_string(),
            materials: manifest.materials,
            node_presets: manifest.node_presets,
        }
    }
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
    let path = Path::new(text);
    !path.is_absolute() && path.components().all(|c| matches!(c, Component::Normal(_)))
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
    if manifest.version != PACK_VERSION {
        return Err(GlazeError::parse(format!(
            "unsupported pack version {} (supported: {PACK_VERSION})",
            manifest.version
        )));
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
    if manifest.materials.is_empty() && manifest.node_presets.is_empty() {
        return Err(GlazeError::parse(
            "a pack must contain at least one material preset or node preset",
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
    Ok(manifest)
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
    let manifest = validate_pack_dir(pack_dir)?;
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
        packs.push(InstalledPack::from_manifest(manifest, &dir));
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
    for p in &pack.node_presets {
        out.push(format!(
            "node {}:{} ({}) -> {}",
            pack.id, p.id, p.name, p.node_type
        ));
    }
    out
}
