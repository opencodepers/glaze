//! Material library scanning, metadata, thumbnail caching and export (v0.7.0).
//!
//! The library indexes every built-in preset, every valid `.glaze` project in a
//! chosen folder (recursively) and every saved group found in those projects.
//! Source files are only read. Thumbnails are real renders of the material base
//! colour map, cached under `.glaze-library/` and invalidated by content hash.

use crate::error::{GlazeError, Result};
use crate::eval::evaluate;
use crate::export::{encode_png, fnv1a64, write_bytes};
use crate::graph::{load_project, load_validated, parse_project_str, save_project, Node, Project};
use crate::groups::{node_ports, GROUP_NODE_TYPE};
use crate::image::Image;
use crate::nodes::DataType;
use crate::plugins::active_registry;
use crate::presets::{load_preset, PRESETS};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Default library cache and index folder, relative to the working directory.
pub const DEFAULT_LIBRARY_DIR: &str = ".glaze-library";
/// Default thumbnail edge size in pixels.
pub const DEFAULT_THUMB_SIZE: u32 = 128;

/// Kind of a library entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LibraryKind {
    Preset,
    Project,
    Group,
}

impl LibraryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            LibraryKind::Preset => "preset",
            LibraryKind::Project => "project",
            LibraryKind::Group => "group",
        }
    }

    fn sort_rank(self) -> u8 {
        match self {
            LibraryKind::Preset => 0,
            LibraryKind::Project => 1,
            LibraryKind::Group => 2,
        }
    }
}

/// One indexed material, preset or saved group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryEntry {
    /// Stable deterministic identifier used by CLI/MCP/editor.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Plain description from the project or group.
    #[serde(default)]
    pub description: String,
    /// Preset, project file or saved group.
    pub kind: LibraryKind,
    /// `builtin`, the project file path, or the group source (`preset:<id>` / file path).
    pub source: String,
    /// Source `.glaze` path for file-backed entries.
    #[serde(default)]
    pub file: Option<String>,
    /// Preset identifier when this entry comes from a built-in preset.
    #[serde(default)]
    pub preset: Option<String>,
    /// Group identifier for a group entry.
    #[serde(default)]
    pub group_id: Option<String>,
    /// Where the saved group came from: `preset:<id>` or a file path.
    #[serde(default)]
    pub group_source: Option<String>,
    /// Plain category: `preset`, `material` or `group`.
    pub category: String,
    /// Deterministic lowercase tags for searching.
    #[serde(default)]
    pub tags: Vec<String>,
    /// FNV-1a 64-bit content hash (hex) of the source bytes. Used for thumbnail invalidation.
    pub source_hash: String,
    /// Top-level node count for projects/presets, internal node count for groups.
    #[serde(default)]
    pub node_count: usize,
    /// Saved group count in the source project.
    #[serde(default)]
    pub group_count: usize,
    /// Preferred project resolution.
    #[serde(default)]
    pub resolution: u32,
    /// User star rating, 0 (unrated) to 5. Stored in the library folder, never in source files.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub stars: u8,
    /// User favourite flag. Stored in the library folder, never in source files.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub favourite: bool,
}

fn is_zero(v: &u8) -> bool {
    *v == 0
}

/// Result of saving one design variant into the library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedDesignVariant {
    /// Library entry id created by the scan.
    pub entry_id: String,
    /// Project file written under `<library>/saved/`.
    pub path: String,
    /// Cached thumbnail PNG path.
    pub thumbnail_path: String,
    /// Star rating applied (0 = unrated).
    pub stars: u8,
    /// Library folder used.
    pub library_dir: String,
}

/// User rating and favourite flag for one library entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryRating {
    #[serde(default)]
    pub stars: u8,
    #[serde(default)]
    pub favourite: bool,
}

/// A file skipped during a scan and the reason why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedFile {
    pub path: String,
    pub reason: String,
}

/// Serialized library index stored as `index.json` in the library folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryIndex {
    #[serde(default = "default_index_version")]
    pub version: u32,
    #[serde(default)]
    pub entries: Vec<LibraryEntry>,
    #[serde(default)]
    pub skipped: Vec<SkippedFile>,
    #[serde(default)]
    pub scanned_roots: Vec<String>,
}

fn default_index_version() -> u32 {
    1
}

/// Cache record for one thumbnail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThumbnailCacheRecord {
    pub source_hash: String,
    pub thumb_path: String,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub rendered: bool,
}

/// Result of a thumbnail refresh.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThumbnailReport {
    pub generated: Vec<String>,
    pub reused: Vec<String>,
    pub failed: Vec<(String, String)>,
}

/// Resolve the library folder: explicit argument, then `GLAZE_LIBRARY_DIR`, then default.
pub fn resolve_library_dir(arg: Option<&Path>) -> PathBuf {
    if let Some(p) = arg {
        return p.to_path_buf();
    }
    if let Ok(v) = std::env::var("GLAZE_LIBRARY_DIR") {
        if !v.trim().is_empty() {
            return PathBuf::from(v);
        }
    }
    PathBuf::from(DEFAULT_LIBRARY_DIR)
}

fn hash_hex(bytes: &[u8]) -> String {
    format!("{:016x}", fnv1a64(bytes))
}

fn short_hash(text: &str) -> String {
    hash_hex(text.as_bytes()).chars().take(8).collect()
}

fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('_') {
            out.push('_');
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        out.push_str("material");
    }
    out
}

/// File-system-safe slug for a name or id.
pub fn slugify_id(text: &str) -> String {
    slug(text)
}

fn safe_cache_name(id: &str) -> String {
    format!("{}-{}", slug(id), short_hash(id))
}

fn normalize_tags(mut tags: Vec<String>) -> Vec<String> {
    tags.retain(|t| !t.trim().is_empty());
    for t in &mut tags {
        *t = t.trim().to_lowercase().replace(' ', "-");
    }
    let set: BTreeSet<String> = tags.into_iter().collect();
    set.into_iter().collect()
}

fn project_tags(project: &Project, kind: LibraryKind, preset: Option<&str>) -> Vec<String> {
    let mut tags = vec![kind.as_str().to_string()];
    if let Some(p) = preset {
        tags.push(p.to_string());
    }
    for node in &project.nodes {
        if node.node_type != "material" {
            tags.push(node.node_type.clone());
        }
    }
    for g in &project.groups {
        tags.push(g.id.clone());
    }
    normalize_tags(tags)
}

fn parse_preset_entry(preset: &crate::presets::Preset) -> Result<(LibraryEntry, Project)> {
    let project = parse_project_str(preset.source)?;
    project.validate_strict()?;
    let entry = LibraryEntry {
        id: format!("preset:{}", preset.id),
        name: preset.name.to_string(),
        description: if project.description.is_empty() {
            preset.summary.to_string()
        } else {
            project.description.clone()
        },
        kind: LibraryKind::Preset,
        source: "builtin".to_string(),
        file: None,
        preset: Some(preset.id.to_string()),
        group_id: None,
        group_source: None,
        category: "preset".to_string(),
        tags: {
            let mut tags = project_tags(&project, LibraryKind::Preset, Some(preset.id));
            tags.push(crate::presets::preset_family(preset.id).to_string());
            normalize_tags(tags)
        },
        source_hash: hash_hex(preset.source.as_bytes()),
        node_count: project.nodes.len(),
        group_count: project.groups.len(),
        resolution: project.resolution,
        stars: 0,
        favourite: false,
    };
    Ok((entry, project))
}

fn group_entries(
    project: &Project,
    project_source_hash: &str,
    preset: Option<&str>,
    file: Option<&str>,
    group_source: &str,
) -> Vec<LibraryEntry> {
    let mut out = Vec::new();
    for def in &project.groups {
        let mut tags = vec!["group".to_string(), def.id.clone()];
        if let Some(p) = preset {
            tags.push(p.to_string());
        }
        for n in &def.nodes {
            if n.node_type != GROUP_NODE_TYPE {
                tags.push(n.node_type.clone());
            }
        }
        out.push(LibraryEntry {
            id: format!("group:{}-{}", def.id, short_hash(group_source)),
            name: def.name.clone(),
            description: if def.description.is_empty() {
                format!("Saved group '{}' from {}.", def.name, project.name)
            } else {
                def.description.clone()
            },
            kind: LibraryKind::Group,
            source: group_source.to_string(),
            file: file.map(|s| s.to_string()),
            preset: preset.map(|s| s.to_string()),
            group_id: Some(def.id.clone()),
            group_source: Some(group_source.to_string()),
            category: "group".to_string(),
            tags: normalize_tags(tags),
            source_hash: project_source_hash.to_string(),
            node_count: def.nodes.len(),
            group_count: project.groups.len(),
            resolution: project.resolution,
            stars: 0,
            favourite: false,
        });
    }
    out
}

fn collect_glaze_files(dir: &Path, out: &mut Vec<PathBuf>, skipped: &mut Vec<SkippedFile>) {
    let read = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(e) => {
            skipped.push(SkippedFile {
                path: dir.display().to_string(),
                reason: format!("cannot read directory: {e}"),
            });
            return;
        }
    };
    let mut entries: Vec<_> = read.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let ft = match entry.file_type() {
            Ok(t) => t,
            Err(e) => {
                skipped.push(SkippedFile {
                    path: path.display().to_string(),
                    reason: format!("cannot read file type: {e}"),
                });
                continue;
            }
        };
        if ft.is_dir() {
            collect_glaze_files(&path, out, skipped);
        } else if ft.is_file() && path.extension().and_then(|s| s.to_str()) == Some("glaze") {
            out.push(path);
        }
    }
}

fn validate_reason(project: &Project) -> Option<String> {
    let errors = project.validate();
    if errors.is_empty() {
        None
    } else {
        let mut text = errors
            .iter()
            .take(3)
            .map(|e| e.one_line())
            .collect::<Vec<_>>()
            .join("; ");
        if errors.len() > 3 {
            text.push_str(&format!("; (+{} more)", errors.len() - 3));
        }
        Some(format!("validation failed: {text}"))
    }
}

/// Scan built-in presets plus every `.glaze` file recursively under `source_dir`.
/// Writes `<library_dir>/index.json`. Source files are never modified.
pub fn scan_library(source_dir: &Path, library_dir: &Path) -> Result<LibraryIndex> {
    if !source_dir.exists() {
        return Err(GlazeError::not_found(format!(
            "library source folder '{}' does not exist",
            source_dir.display()
        )));
    }
    if !source_dir.is_dir() {
        return Err(GlazeError::usage(format!(
            "library source path '{}' is not a folder",
            source_dir.display()
        )));
    }
    let mut entries: Vec<LibraryEntry> = Vec::new();
    let mut skipped: Vec<SkippedFile> = Vec::new();
    let mut preset_groups: Vec<LibraryEntry> = Vec::new();

    // Built-in presets are always indexed.
    for preset in PRESETS {
        match parse_preset_entry(preset) {
            Ok((entry, project)) => {
                let source = format!("preset:{}", preset.id);
                preset_groups.extend(group_entries(
                    &project,
                    &entry.source_hash,
                    Some(preset.id),
                    None,
                    &source,
                ));
                entries.push(entry);
            }
            Err(e) => skipped.push(SkippedFile {
                path: format!("builtin:{}", preset.id),
                reason: format!("embedded preset failed: {}", e.one_line()),
            }),
        }
    }

    let mut files = Vec::new();
    collect_glaze_files(source_dir, &mut files, &mut skipped);
    files.sort_by_key(|p| p.display().to_string());

    for path in files {
        let path_text = path.display().to_string();
        let bytes = match fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                skipped.push(SkippedFile {
                    path: path_text,
                    reason: format!("cannot read file: {e}"),
                });
                continue;
            }
        };
        let text = match String::from_utf8(bytes.clone()) {
            Ok(t) => t,
            Err(e) => {
                skipped.push(SkippedFile {
                    path: path_text,
                    reason: format!("not valid UTF-8: {e}"),
                });
                continue;
            }
        };
        let project = match parse_project_str(&text) {
            Ok(p) => p,
            Err(e) => {
                skipped.push(SkippedFile {
                    path: path_text,
                    reason: e.one_line(),
                });
                continue;
            }
        };
        if let Some(reason) = validate_reason(&project) {
            skipped.push(SkippedFile {
                path: path_text,
                reason,
            });
            continue;
        }
        let source_hash = hash_hex(&bytes);
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("project");
        let id = format!("project:{}-{}", slug(stem), short_hash(&path_text));
        let mut project_tag_list = project_tags(&project, LibraryKind::Project, None);
        project_tag_list.push(stem.to_string());
        project_tag_list.push(project.name.clone());
        let entry = LibraryEntry {
            id,
            name: project.name.clone(),
            description: project.description.clone(),
            kind: LibraryKind::Project,
            source: path_text.clone(),
            file: Some(path_text.clone()),
            preset: None,
            group_id: None,
            group_source: None,
            category: "material".to_string(),
            tags: normalize_tags(project_tag_list),
            source_hash: source_hash.clone(),
            node_count: project.nodes.len(),
            group_count: project.groups.len(),
            resolution: project.resolution,
            stars: 0,
            favourite: false,
        };
        entries.extend(group_entries(
            &project,
            &source_hash,
            None,
            Some(&path_text),
            &path_text,
        ));
        entries.push(entry);
    }

    entries.extend(preset_groups);
    apply_ratings(&mut entries, library_dir);
    entries.sort_by(|a, b| {
        a.kind
            .sort_rank()
            .cmp(&b.kind.sort_rank())
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
    });
    skipped.sort_by(|a, b| a.path.cmp(&b.path).then_with(|| a.reason.cmp(&b.reason)));

    let index = LibraryIndex {
        version: 1,
        entries,
        skipped,
        scanned_roots: vec![source_dir.display().to_string(), "builtin".to_string()],
    };
    fs::create_dir_all(library_dir).map_err(|e| {
        GlazeError::io(format!(
            "cannot create library folder '{}': {e}",
            library_dir.display()
        ))
    })?;
    let text = serde_json::to_string_pretty(&index)
        .map_err(|e| GlazeError::io(format!("cannot serialize library index: {e}")))?;
    fs::write(library_dir.join("index.json"), format!("{text}\n")).map_err(|e| {
        GlazeError::io(format!(
            "cannot write library index in '{}': {e}",
            library_dir.display()
        ))
    })?;
    Ok(index)
}

fn ratings_path(library_dir: &Path) -> PathBuf {
    library_dir.join("ratings.json")
}

/// Load star ratings and favourites stored in the library folder.
pub fn load_ratings(library_dir: &Path) -> BTreeMap<String, LibraryRating> {
    match fs::read_to_string(ratings_path(library_dir)) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => BTreeMap::new(),
    }
}

/// Apply stored ratings to entries in memory (source files and index stay unchanged).
pub fn apply_ratings(entries: &mut [LibraryEntry], library_dir: &Path) {
    let ratings = load_ratings(library_dir);
    for entry in entries {
        if let Some(r) = ratings.get(&entry.id) {
            entry.stars = r.stars;
            entry.favourite = r.favourite;
        }
    }
}

fn save_ratings(library_dir: &Path, ratings: &BTreeMap<String, LibraryRating>) -> Result<()> {
    fs::create_dir_all(library_dir).map_err(|e| {
        GlazeError::io(format!(
            "cannot create library folder '{}': {e}",
            library_dir.display()
        ))
    })?;
    let text = serde_json::to_string_pretty(ratings)
        .map_err(|e| GlazeError::io(format!("cannot serialize ratings: {e}")))?;
    fs::write(ratings_path(library_dir), format!("{text}\n")).map_err(|e| {
        GlazeError::io(format!(
            "cannot write ratings in '{}': {e}",
            library_dir.display()
        ))
    })
}

/// Set the star rating (0 clears) and/or favourite flag of a library entry.
/// Ratings live in `<library>/ratings.json`; source `.glaze` files are untouched.
pub fn rate_entry(
    library_dir: &Path,
    id: &str,
    stars: Option<u8>,
    favourite: Option<bool>,
) -> Result<LibraryRating> {
    let index = load_library_index(library_dir)?;
    if find_entry(&index, id).is_none() {
        return Err(GlazeError::not_found(format!(
            "library entry '{id}' does not exist"
        )));
    }
    if let Some(s) = stars {
        if s > 5 {
            return Err(GlazeError::usage(format!("stars must be 0..=5, got {s}")));
        }
    }
    let mut ratings = load_ratings(library_dir);
    let r = ratings.entry(id.to_string()).or_default();
    if let Some(s) = stars {
        r.stars = s;
    }
    if let Some(f) = favourite {
        r.favourite = f;
    }
    let out = r.clone();
    save_ratings(library_dir, &ratings)?;
    Ok(out)
}

/// Load the saved library index and merge user ratings/favourites.
/// Snapshot the source folder for watch-folder change detection. The snapshot is a
/// deterministic hex hash of every `.glaze` file path, size and modification time
/// (recursive, sorted). It changes when a project file is added, removed, resized or
/// touched; source files are never modified.
pub fn source_snapshot(source_dir: &Path) -> Result<String> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, u64, u128)>) -> Result<()> {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => {
                return Err(GlazeError::io(format!(
                    "cannot read library source folder '{}': {e}",
                    dir.display()
                )))
            }
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path
                    .file_name()
                    .map(|n| n.to_string_lossy().starts_with('.'))
                    .unwrap_or(false)
                {
                    continue;
                }
                walk(&path, root, out)?;
            } else if path.extension().and_then(|s| s.to_str()) == Some("glaze") {
                let rel = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                let meta = match fs::metadata(&path) {
                    Ok(meta) => meta,
                    Err(_) => continue,
                };
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                out.push((rel, meta.len(), modified));
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(source_dir, source_dir, &mut files)?;
    files.sort();
    let mut text = String::new();
    for (path, len, modified) in files {
        text.push_str(&format!("{path}\t{len}\t{modified}\n"));
    }
    Ok(format!("{:016x}", fnv1a64(text.as_bytes())))
}

/// Load the saved library index and merge user ratings/favourites.
pub fn load_library_index(library_dir: &Path) -> Result<LibraryIndex> {
    let path = library_dir.join("index.json");
    let text = fs::read_to_string(&path).map_err(|e| {
        GlazeError::io(format!(
            "cannot read library index '{}': {e}; run `glaze library scan <dir>` first",
            path.display()
        ))
    })?;
    let mut index: LibraryIndex = serde_json::from_str(&text).map_err(|e| {
        GlazeError::parse(format!(
            "library index '{}' is not valid JSON: {e}",
            path.display()
        ))
    })?;
    apply_ratings(&mut index.entries, library_dir);
    Ok(index)
}

/// Find one entry by id.
pub fn find_entry<'a>(index: &'a LibraryIndex, id: &str) -> Option<&'a LibraryEntry> {
    index.entries.iter().find(|e| e.id == id)
}

/// Search and filter entries. Results keep the index's deterministic order.
pub fn search_library(
    index: &LibraryIndex,
    query: Option<&str>,
    tag: Option<&str>,
    category: Option<&str>,
    preset: Option<&str>,
    group_source: Option<&str>,
) -> Vec<LibraryEntry> {
    let q = query
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());
    index
        .entries
        .iter()
        .filter(|e| {
            if let Some(t) = tag {
                let t = t.trim();
                if !e.tags.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                    return false;
                }
            }
            if let Some(c) = category {
                if !e.category.eq_ignore_ascii_case(c.trim()) {
                    return false;
                }
            }
            if let Some(p) = preset {
                if !e
                    .preset
                    .as_deref()
                    .map(|x| x.eq_ignore_ascii_case(p.trim()))
                    .unwrap_or(false)
                {
                    return false;
                }
            }
            if let Some(gs) = group_source {
                if !e
                    .group_source
                    .as_deref()
                    .map(|x| x.eq_ignore_ascii_case(gs.trim()))
                    .unwrap_or(false)
                {
                    return false;
                }
            }
            if let Some(q) = &q {
                let hit = e.name.to_lowercase().contains(q)
                    || e.description.to_lowercase().contains(q)
                    || e.id.to_lowercase().contains(q)
                    || e.category.to_lowercase().contains(q)
                    || e.preset
                        .as_deref()
                        .map(|x| x.to_lowercase().contains(q))
                        .unwrap_or(false)
                    || e.group_source
                        .as_deref()
                        .map(|x| x.to_lowercase().contains(q))
                        .unwrap_or(false)
                    || e.tags.iter().any(|t| t.to_lowercase().contains(q));
                if !hit {
                    return false;
                }
            }
            true
        })
        .cloned()
        .collect()
}

/// Path of the cached thumbnail for an entry.
pub fn thumbnail_path(library_dir: &Path, entry: &LibraryEntry) -> PathBuf {
    library_dir
        .join("thumbnails")
        .join(format!("{}.png", safe_cache_name(&entry.id)))
}

fn cache_file_path(library_dir: &Path) -> PathBuf {
    library_dir.join("thumbnails.json")
}

fn load_cache(library_dir: &Path) -> BTreeMap<String, ThumbnailCacheRecord> {
    match fs::read_to_string(cache_file_path(library_dir)) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => BTreeMap::new(),
    }
}

fn save_cache(library_dir: &Path, cache: &BTreeMap<String, ThumbnailCacheRecord>) -> Result<()> {
    fs::create_dir_all(library_dir).map_err(|e| {
        GlazeError::io(format!(
            "cannot create library folder '{}': {e}",
            library_dir.display()
        ))
    })?;
    let text = serde_json::to_string_pretty(cache)
        .map_err(|e| GlazeError::io(format!("cannot serialize thumbnail cache: {e}")))?;
    fs::write(cache_file_path(library_dir), format!("{text}\n")).map_err(|e| {
        GlazeError::io(format!(
            "cannot write thumbnail cache in '{}': {e}",
            library_dir.display()
        ))
    })
}

fn unique_node_id(project: &Project, base: &str) -> String {
    let used: BTreeSet<&str> = project.nodes.iter().map(|n| n.id.as_str()).collect();
    let base = if base.trim().is_empty() { "node" } else { base };
    if !used.contains(base) {
        return base.to_string();
    }
    let mut i = 2;
    loop {
        let candidate = format!("{base}_{i}");
        if !used.contains(candidate.as_str()) {
            return candidate;
        }
        i += 1;
    }
}

fn unique_group_id(project: &Project, base: &str, extra: &BTreeSet<String>) -> String {
    let used: BTreeSet<&str> = project
        .groups
        .iter()
        .map(|g| g.id.as_str())
        .chain(extra.iter().map(|s| s.as_str()))
        .collect();
    let base = if base.trim().is_empty() {
        "group"
    } else {
        base
    };
    if !used.contains(base) {
        return base.to_string();
    }
    let mut i = 2;
    loop {
        let candidate = format!("{base}_{i}");
        if !used.contains(candidate.as_str()) {
            return candidate;
        }
        i += 1;
    }
}

fn needed_group_ids(source: &Project, root: &str) -> Vec<String> {
    let mut needed: BTreeSet<String> = BTreeSet::new();
    fn visit(source: &Project, id: &str, needed: &mut BTreeSet<String>) {
        if !needed.insert(id.to_string()) {
            return;
        }
        if let Some(def) = source.groups.iter().find(|g| g.id == id) {
            for n in &def.nodes {
                if n.node_type == GROUP_NODE_TYPE {
                    if let Some(child) = &n.group {
                        visit(source, child, needed);
                    }
                }
            }
        }
    }
    visit(source, root, &mut needed);
    source
        .groups
        .iter()
        .filter(|g| needed.contains(&g.id))
        .map(|g| g.id.clone())
        .collect()
}

/// Build a real, valid preview project around one saved group.
pub fn project_from_group(source: &Project, group_id: &str, name: &str) -> Result<Project> {
    let def = source
        .groups
        .iter()
        .find(|g| g.id == group_id)
        .ok_or_else(|| {
            GlazeError::not_found(format!(
                "saved group '{group_id}' was not found in '{}'",
                source.name
            ))
        })?;
    let mut project = Project::empty(name);
    project.description = if def.description.is_empty() {
        format!("Preview project for saved group '{}'.", def.name)
    } else {
        def.description.clone()
    };
    project.resolution = 256;
    project.seed = source.seed;
    let needed = needed_group_ids(source, group_id);
    for gid in &needed {
        if let Some(g) = source.groups.iter().find(|g| &g.id == gid) {
            project.groups.push(g.clone());
        }
    }
    let reg = active_registry();
    let instance_id = "group_preview".to_string();
    let mut instance = Node::new(instance_id.clone(), GROUP_NODE_TYPE);
    instance.group = Some(group_id.to_string());
    instance.name = Some(def.name.clone());
    let (inputs, outputs) = node_ports(&project, &instance, &reg).ok_or_else(|| {
        GlazeError::validation(format!(
            "cannot resolve ports of saved group '{}' in '{}'",
            def.name, source.name
        ))
    })?;
    project.nodes.push(instance);

    for port in &inputs {
        let uid = unique_node_id(&project, &format!("input_{}", port.name));
        project.add_node(Node::new(uid.clone(), "uniform").with_param("value", 0.5));
        project.connect(&uid, "out", &instance_id, &port.name);
    }

    project.add_node(Node::new("material", "material"));
    let mut connected: BTreeMap<&str, String> = BTreeMap::new();
    let mut used_output: BTreeSet<String> = BTreeSet::new();

    for out in &outputs {
        let lname = out.name.to_lowercase();
        let target =
            if lname.contains("base") || lname.contains("color") || lname.contains("colour") {
                Some("base_color")
            } else if lname.contains("height") {
                Some("height")
            } else if lname.contains("rough") {
                Some("roughness")
            } else if lname.contains("metal") {
                Some("metallic")
            } else if lname.contains("ao") || lname.contains("occl") || lname.contains("ambient") {
                Some("ao")
            } else {
                None
            };
        let Some(target) = target else { continue };
        if connected.contains_key(target) {
            continue;
        }
        let compatible = match target {
            "base_color" => out.ty == DataType::Color || out.ty == DataType::Gray,
            "height" | "roughness" | "metallic" | "ao" => out.ty == DataType::Gray,
            _ => false,
        };
        if compatible {
            project.connect(&instance_id, &out.name, "material", target);
            connected.insert(target, out.name.clone());
            used_output.insert(out.name.clone());
        }
    }

    // Ensure the two main visual maps are always present when any output exists.
    if !connected.contains_key("base_color") {
        if let Some(out) = outputs
            .iter()
            .find(|o| o.ty == DataType::Color)
            .or_else(|| outputs.iter().find(|o| o.ty == DataType::Gray))
        {
            project.connect(&instance_id, &out.name, "material", "base_color");
            connected.insert("base_color", out.name.clone());
            used_output.insert(out.name.clone());
        } else {
            let uid = unique_node_id(&project, "fallback_basecolor");
            project.add_node(Node::new(uid.clone(), "uniform").with_param("value", 0.5));
            project.connect(&uid, "out", "material", "base_color");
        }
    }
    if !connected.contains_key("height") {
        if let Some(out) = outputs.iter().find(|o| o.ty == DataType::Gray) {
            project.connect(&instance_id, &out.name, "material", "height");
            connected.insert("height", out.name.clone());
            used_output.insert(out.name.clone());
        } else {
            let uid = unique_node_id(&project, "fallback_height");
            project.add_node(Node::new(uid.clone(), "uniform").with_param("value", 0.5));
            project.connect(&uid, "out", "material", "height");
        }
    }
    for (target, default) in [("roughness", 0.6), ("metallic", 0.0), ("ao", 1.0)] {
        if !connected.contains_key(target) {
            let uid = unique_node_id(&project, &format!("fallback_{target}"));
            project.add_node(Node::new(uid.clone(), "uniform").with_param("value", default));
            project.connect(&uid, "out", "material", target);
        }
    }
    project.validate_strict()?;
    let _ = used_output;
    Ok(project)
}

/// Load the project represented by an entry. Groups get a real preview project.
pub fn load_entry_project(entry: &LibraryEntry) -> Result<Project> {
    match entry.kind {
        LibraryKind::Preset => {
            let preset_id = entry.preset.as_deref().ok_or_else(|| {
                GlazeError::validation(format!("preset entry '{}' has no preset id", entry.id))
            })?;
            load_preset(preset_id).ok_or_else(|| {
                GlazeError::not_found(format!("preset '{preset_id}' does not exist"))
            })
        }
        LibraryKind::Project => {
            let file = entry.file.as_deref().ok_or_else(|| {
                GlazeError::validation(format!("project entry '{}' has no source file", entry.id))
            })?;
            load_project(file)
        }
        LibraryKind::Group => {
            let gid = entry.group_id.as_deref().ok_or_else(|| {
                GlazeError::validation(format!("group entry '{}' has no group id", entry.id))
            })?;
            let source = if let Some(preset_id) = entry.preset.as_deref() {
                load_preset(preset_id).ok_or_else(|| {
                    GlazeError::not_found(format!("preset '{preset_id}' does not exist"))
                })?
            } else {
                let file = entry
                    .file
                    .as_deref()
                    .or(entry.group_source.as_deref())
                    .ok_or_else(|| {
                        GlazeError::validation(format!(
                            "group entry '{}' has no source project",
                            entry.id
                        ))
                    })?;
                load_project(file)?
            };
            project_from_group(&source, gid, &entry.name)
        }
    }
}

/// Render one real base-colour thumbnail PNG at `size` pixels.
pub fn render_entry_thumbnail(entry: &LibraryEntry, size: u32) -> Result<Vec<u8>> {
    if size < 64 {
        return Err(GlazeError::usage(format!(
            "thumbnail size must be at least 64 pixels, got {size}"
        )));
    }
    let project = load_entry_project(entry)?;
    let ev = evaluate(&project, Some(size as usize))?;
    let img: &Image = &ev.material.base_color;
    encode_png(img, 8, true)
}

/// Refresh cached thumbnails for every entry. Fresh entries are reused; changed or
/// missing sources are rendered again. A failure is recorded and does not stop others.
pub fn refresh_thumbnails(
    library_dir: &Path,
    index: &LibraryIndex,
    size: u32,
) -> Result<ThumbnailReport> {
    if size < 64 {
        return Err(GlazeError::usage(format!(
            "thumbnail size must be at least 64 pixels, got {size}"
        )));
    }
    let thumb_dir = library_dir.join("thumbnails");
    fs::create_dir_all(&thumb_dir).map_err(|e| {
        GlazeError::io(format!(
            "cannot create thumbnail folder '{}': {e}",
            thumb_dir.display()
        ))
    })?;
    let mut cache = load_cache(library_dir);
    let mut report = ThumbnailReport::default();
    let ids: BTreeSet<String> = index.entries.iter().map(|e| e.id.clone()).collect();

    // Remove stale cached files for entries that are no longer indexed.
    let stale: Vec<String> = cache
        .keys()
        .filter(|id| !ids.contains(*id))
        .cloned()
        .collect();
    for id in stale {
        if let Some(rec) = cache.remove(&id) {
            let p = library_dir.join(&rec.thumb_path);
            if p.starts_with(&thumb_dir) && p.exists() {
                let _ = fs::remove_file(p);
            }
        }
    }

    for entry in &index.entries {
        let path = thumbnail_path(library_dir, entry);
        let fresh = cache
            .get(&entry.id)
            .map(|r| {
                r.source_hash == entry.source_hash
                    && r.width == size
                    && r.height == size
                    && path.exists()
                    && fs::metadata(&path).map(|m| m.len() > 8).unwrap_or(false)
            })
            .unwrap_or(false);
        if fresh {
            report.reused.push(entry.id.clone());
            continue;
        }
        match render_entry_thumbnail(entry, size) {
            Ok(bytes) => match write_bytes(&path, &bytes) {
                Ok(()) => {
                    let rel = format!(
                        "thumbnails/{}",
                        path.file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("thumbnail.png")
                    );
                    cache.insert(
                        entry.id.clone(),
                        ThumbnailCacheRecord {
                            source_hash: entry.source_hash.clone(),
                            thumb_path: rel,
                            width: size,
                            height: size,
                            rendered: true,
                        },
                    );
                    report.generated.push(entry.id.clone());
                }
                Err(e) => {
                    let _ = fs::remove_file(&path);
                    cache.remove(&entry.id);
                    report.failed.push((entry.id.clone(), e.one_line()));
                }
            },
            Err(e) => {
                if path.exists() {
                    let _ = fs::remove_file(&path);
                }
                cache.remove(&entry.id);
                report.failed.push((entry.id.clone(), e.one_line()));
            }
        }
    }
    save_cache(library_dir, &cache)?;
    Ok(report)
}

fn unique_export_stem(entry: &LibraryEntry) -> String {
    let base = slug(&entry.name);
    if base == "material" {
        slug(entry.id.split(':').next_back().unwrap_or(&entry.id))
    } else {
        base
    }
}

/// Write a valid `.glaze` project for an entry into `out_dir`, plus its thumbnail
/// beside it when one is cached. Returns the project file path.
pub fn export_library_entry(
    library_dir: &Path,
    index: &LibraryIndex,
    id: &str,
    out_dir: &Path,
) -> Result<PathBuf> {
    let entry = find_entry(index, id)
        .ok_or_else(|| GlazeError::not_found(format!("library entry '{id}' does not exist")))?;
    let project = load_entry_project(entry)?;
    project.validate_strict()?;
    fs::create_dir_all(out_dir).map_err(|e| {
        GlazeError::io(format!(
            "cannot create output folder '{}': {e}",
            out_dir.display()
        ))
    })?;
    let stem = unique_export_stem(entry);
    let project_path = out_dir.join(format!("{stem}.glaze"));
    save_project(&project_path, &project)?;
    let thumb = thumbnail_path(library_dir, entry);
    if thumb.exists() {
        fs::copy(&thumb, out_dir.join(format!("{stem}_thumb.png"))).map_err(|e| {
            GlazeError::io(format!(
                "cannot copy thumbnail '{}' to '{}': {e}",
                thumb.display(),
                out_dir.display()
            ))
        })?;
    }
    Ok(project_path)
}

/// One entry in a portable library pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryPackEntry {
    pub id: String,
    pub name: String,
    pub project_file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_file: Option<String>,
}

/// Manifest of a portable library pack folder (`pack.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryPack {
    pub format: String,
    pub version: u32,
    pub entries: Vec<LibraryPackEntry>,
}

/// Export selected library entries as a portable folder: `pack.json` plus one
/// valid `.glaze` file and optional cached thumbnail per entry.
pub fn export_library_pack(
    library_dir: &Path,
    index: &LibraryIndex,
    ids: &[String],
    out_dir: &Path,
) -> Result<LibraryPack> {
    if ids.is_empty() {
        return Err(GlazeError::usage(
            "a library pack needs at least one entry id",
        ));
    }
    fs::create_dir_all(out_dir).map_err(|e| {
        GlazeError::io(format!(
            "cannot create pack folder '{}': {e}",
            out_dir.display()
        ))
    })?;
    let mut entries = Vec::new();
    let mut used = BTreeSet::new();
    for id in ids {
        let entry = find_entry(index, id)
            .ok_or_else(|| GlazeError::not_found(format!("library entry '{id}' does not exist")))?;
        let project = load_entry_project(entry)?;
        project.validate_strict()?;
        let base = slug(id);
        let mut stem = base.clone();
        let mut n = 2;
        while !used.insert(stem.clone()) {
            stem = format!("{base}_{n}");
            n += 1;
        }
        let project_file = format!("{stem}.glaze");
        save_project(out_dir.join(&project_file), &project)?;
        let thumb = thumbnail_path(library_dir, entry);
        let thumbnail_file = if thumb.exists() {
            let name = format!("{stem}_thumb.png");
            fs::copy(&thumb, out_dir.join(&name)).map_err(|e| {
                GlazeError::io(format!(
                    "cannot copy thumbnail '{}' into pack: {e}",
                    thumb.display()
                ))
            })?;
            Some(name)
        } else {
            None
        };
        entries.push(LibraryPackEntry {
            id: entry.id.clone(),
            name: entry.name.clone(),
            project_file,
            thumbnail_file,
        });
    }
    let pack = LibraryPack {
        format: "glaze-library-pack".to_string(),
        version: 1,
        entries,
    };
    let text = serde_json::to_string_pretty(&pack)
        .map_err(|e| GlazeError::io(format!("cannot serialize library pack: {e}")))?;
    fs::write(out_dir.join("pack.json"), format!("{text}\n")).map_err(|e| {
        GlazeError::io(format!(
            "cannot write pack.json in '{}': {e}",
            out_dir.display()
        ))
    })?;
    Ok(pack)
}

/// Import a portable library pack folder into a materials folder. Every project
/// is validated and written as a loadable `.glaze` file; thumbnails are copied
/// beside the project when present. Returns the written project paths.
pub fn import_library_pack(pack_dir: &Path, into_dir: &Path) -> Result<Vec<PathBuf>> {
    let text = fs::read_to_string(pack_dir.join("pack.json")).map_err(|e| {
        GlazeError::io(format!(
            "cannot read '{}/pack.json': {e}",
            pack_dir.display()
        ))
    })?;
    let pack: LibraryPack = serde_json::from_str(&text).map_err(|e| {
        GlazeError::parse(format!(
            "'{}' is not a valid library pack: {e}",
            pack_dir.join("pack.json").display()
        ))
    })?;
    if pack.format != "glaze-library-pack" {
        return Err(GlazeError::parse(format!(
            "pack format must be 'glaze-library-pack', got '{}'",
            pack.format
        )));
    }
    if pack.version != 1 {
        return Err(GlazeError::parse(format!(
            "unsupported library pack version {} (supported: 1)",
            pack.version
        )));
    }
    fs::create_dir_all(into_dir).map_err(|e| {
        GlazeError::io(format!(
            "cannot create import folder '{}': {e}",
            into_dir.display()
        ))
    })?;
    let mut written = Vec::new();
    let mut used = BTreeSet::new();
    for entry in &pack.entries {
        let source = load_validated(pack_dir.join(&entry.project_file))?;
        let base = slug(&entry.name);
        let mut stem = base.clone();
        let mut n = 2;
        while !used.insert(stem.clone()) {
            stem = format!("{base}_{n}");
            n += 1;
        }
        let dest = into_dir.join(format!("{stem}.glaze"));
        save_project(&dest, &source)?;
        if let Some(thumb) = &entry.thumbnail_file {
            let from = pack_dir.join(thumb);
            if from.exists() {
                let _ = fs::copy(&from, into_dir.join(format!("{stem}_thumb.png")));
            }
        }
        written.push(dest);
    }
    Ok(written)
}

/// Create a new project from a library entry without writing files.
pub fn create_project_from_entry(index: &LibraryIndex, id: &str) -> Result<Project> {
    let entry = find_entry(index, id)
        .ok_or_else(|| GlazeError::not_found(format!("library entry '{id}' does not exist")))?;
    let project = load_entry_project(entry)?;
    project.validate_strict()?;
    Ok(project)
}

/// Insert a saved group (and any nested groups it needs) from `source` into `target`.
/// Returns the new group instance node id. Exposed inputs are wired to uniform
/// defaults so the inserted instance starts valid; outputs stay free for the user.
pub fn insert_group_into_project(
    target: &mut Project,
    source: &Project,
    group_id: &str,
) -> Result<String> {
    let root = source
        .groups
        .iter()
        .find(|g| g.id == group_id)
        .ok_or_else(|| {
            GlazeError::not_found(format!(
                "saved group '{group_id}' was not found in '{}'",
                source.name
            ))
        })?;
    let needed = needed_group_ids(source, group_id);
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    let mut used: BTreeSet<String> = BTreeSet::new();
    for old_id in &needed {
        let new_id = unique_group_id(target, old_id, &used);
        used.insert(new_id.clone());
        map.insert(old_id.clone(), new_id);
    }
    for old_id in &needed {
        let Some(def) = source.groups.iter().find(|g| &g.id == old_id) else {
            continue;
        };
        let mut clone = def.clone();
        clone.id = map[old_id].clone();
        for n in &mut clone.nodes {
            if n.node_type == GROUP_NODE_TYPE {
                if let Some(child) = &n.group {
                    if let Some(new_child) = map.get(child) {
                        n.group = Some(new_child.clone());
                    }
                }
            }
        }
        target.groups.push(clone);
    }
    let new_group_id = map[group_id].to_string();
    let base_node = format!("{new_group_id}_node");
    let node_id = unique_node_id(target, &base_node);
    let mut instance = Node::new(node_id.clone(), GROUP_NODE_TYPE);
    instance.group = Some(new_group_id.clone());
    instance.name = Some(root.name.clone());
    let reg = active_registry();
    let inputs = node_ports(target, &instance, &reg)
        .map(|(i, _)| i)
        .unwrap_or_default();
    target.nodes.push(instance);
    for port in inputs {
        let uid = unique_node_id(target, &format!("{new_group_id}_{}", port.name));
        target.add_node(Node::new(uid.clone(), "uniform").with_param("value", 0.5));
        target.connect(&uid, "out", &node_id, &port.name);
    }
    Ok(node_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_and_hash_are_deterministic() {
        assert_eq!(slugify_id("Brick Wall #1"), "brick_wall_1");
        assert_eq!(slugify_id("!!!"), "material");
        assert_eq!(
            short_hash("preset:brick_wall"),
            short_hash("preset:brick_wall")
        );
    }
}
