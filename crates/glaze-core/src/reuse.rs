//! Reusable material and graph presets (`glaze-preset` version 1).
//!
//! A reusable preset is a portable JSON fragment that carries either a complete
//! material (the `material` node and every node upstream of it) or a graph branch
//! (a node and everything upstream of it, without a terminal material) so it can be
//! saved from one `.glaze` document and applied to another. Presets live as
//! `<slug>.glazepreset` files in the presets folder (`GLAZE_REUSE_DIR`, else the
//! `reuse-presets` folder inside the library directory) and can be exported and
//! imported as plain files.

use crate::batch::write_text_atomic;
use crate::error::{GlazeError, Result};
use crate::graph::{load_validated, save_project, Connection, Layer, Node, Project};
use crate::nodes::{node_spec, Params};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Format identifier in every reusable preset file.
pub const REUSE_FORMAT: &str = "glaze-preset";
/// Supported reusable preset version.
pub const REUSE_VERSION: u32 = 1;
/// File extension of reusable preset files.
pub const REUSE_EXTENSION: &str = "glazepreset";
/// Folder under the library directory that holds reusable presets.
pub const REUSE_DIR: &str = "reuse-presets";

/// What a reusable preset carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PresetKind {
    /// A complete material: one `material` node plus all nodes upstream of it.
    Material,
    /// A graph branch: one or more nodes plus their upstream nodes, without a `material` node.
    Graph,
}

impl PresetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            PresetKind::Material => "material",
            PresetKind::Graph => "graph",
        }
    }

    pub fn parse(text: &str) -> Result<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "material" | "mat" => Ok(PresetKind::Material),
            "graph" | "branch" | "nodes" => Ok(PresetKind::Graph),
            other => Err(GlazeError::usage(format!(
                "preset kind must be 'material' or 'graph', got '{other}'"
            ))),
        }
    }
}

/// One portable reusable preset file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReusePreset {
    /// Always `glaze-preset`.
    pub format: String,
    /// Always 1 for this version.
    pub version: u32,
    /// Material or graph.
    pub kind: PresetKind,
    /// Display name.
    pub name: String,
    /// Optional notes.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Glaze version that wrote the preset.
    pub created_with: String,
    /// Nodes of the fragment, in project order.
    pub nodes: Vec<Node>,
    /// Connections between nodes of the fragment.
    #[serde(default)]
    pub connections: Vec<Connection>,
}

/// Summary of one stored preset, used by listings and the editor panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetSummary {
    pub file: String,
    pub name: String,
    pub kind: PresetKind,
    pub description: String,
    pub created_with: String,
    pub nodes: usize,
    pub connections: usize,
}

/// What [`apply_preset`] changed in the target project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyReport {
    pub name: String,
    pub kind: PresetKind,
    pub replaced: bool,
    pub inserted_nodes: Vec<String>,
    pub inserted_connections: usize,
    pub material_node: Option<String>,
    pub layer: Option<String>,
    pub warnings: Vec<String>,
}

/// Validate the shape of a preset without touching the filesystem.
pub fn validate_preset(preset: &ReusePreset) -> Result<()> {
    if preset.format != REUSE_FORMAT {
        return Err(GlazeError::validation(format!(
            "preset format must be '{REUSE_FORMAT}', got '{}'",
            preset.format
        )));
    }
    if preset.version != REUSE_VERSION {
        return Err(GlazeError::validation(format!(
            "unsupported preset version {} (this Glaze reads version {REUSE_VERSION})",
            preset.version
        )));
    }
    if preset.name.trim().is_empty() {
        return Err(GlazeError::validation("preset name must not be empty"));
    }
    if preset.nodes.is_empty() {
        return Err(GlazeError::validation("preset has no nodes"));
    }
    let mut ids: BTreeSet<&str> = BTreeSet::new();
    let mut materials = 0usize;
    for node in &preset.nodes {
        if node.id.trim().is_empty() || node.id.chars().any(|c| c.is_whitespace()) {
            return Err(GlazeError::validation(format!(
                "preset node id '{}' must be non-empty and contain no whitespace",
                node.id
            )));
        }
        if !ids.insert(node.id.as_str()) {
            return Err(GlazeError::validation(format!(
                "duplicate node id '{}' in preset",
                node.id
            )));
        }
        if node.node_type == "group" || node.group.is_some() {
            return Err(GlazeError::validation(format!(
                "node '{}' is a group; reusable presets carry built-in nodes only",
                node.id
            )));
        }
        let Some(spec) = node_spec(&node.node_type) else {
            return Err(GlazeError::validation(format!(
                "node '{}' has unknown or plugin type '{}'; reusable presets carry built-in nodes only",
                node.id, node.node_type
            )));
        };
        Params::compile(spec, &node.id, &node.params)?;
        if node.node_type == "material" {
            materials += 1;
        }
    }
    match preset.kind {
        PresetKind::Material => {
            if materials != 1 {
                return Err(GlazeError::validation(format!(
                    "a material preset needs exactly one material node, found {materials}"
                )));
            }
        }
        PresetKind::Graph => {
            if materials > 0 {
                return Err(GlazeError::validation(
                    "a graph preset must not contain a material node; save it as a material preset instead",
                ));
            }
        }
    }
    let mut targets: BTreeSet<(&str, &str)> = BTreeSet::new();
    for conn in &preset.connections {
        let Some(from) = preset.nodes.iter().find(|n| n.id == conn.from_node) else {
            return Err(GlazeError::validation(format!(
                "connection references node '{}' outside the preset",
                conn.from_node
            )));
        };
        let Some(to) = preset.nodes.iter().find(|n| n.id == conn.to_node) else {
            return Err(GlazeError::validation(format!(
                "connection references node '{}' outside the preset",
                conn.to_node
            )));
        };
        if !targets.insert((conn.to_node.as_str(), conn.to_port.as_str())) {
            return Err(GlazeError::validation(format!(
                "input {}.{} has more than one connection in the preset",
                conn.to_node, conn.to_port
            )));
        }
        let from_spec = node_spec(&from.node_type).expect("node type checked above");
        let to_spec = node_spec(&to.node_type).expect("node type checked above");
        if from_spec.output(&conn.from_port).is_none() {
            return Err(GlazeError::validation(format!(
                "node '{}' ({}) has no output '{}'",
                from.id, from.node_type, conn.from_port
            )));
        }
        if to_spec.input(&conn.to_port).is_none() {
            return Err(GlazeError::validation(format!(
                "node '{}' ({}) has no input '{}'",
                to.id, to.node_type, conn.to_port
            )));
        }
    }
    if preset.kind == PresetKind::Material {
        let mut probe = Project::empty(&preset.name);
        probe.nodes = preset.nodes.clone();
        probe.connections = preset.connections.clone();
        probe.validate_strict()?;
    } else {
        // Reject cycles inside graph presets by running a topological sort on the fragment.
        let mut indegree: BTreeMap<&str, usize> = ids.iter().map(|id| (*id, 0usize)).collect();
        for conn in &preset.connections {
            if let Some(v) = indegree.get_mut(conn.to_node.as_str()) {
                *v += 1;
            }
        }
        let mut ready: Vec<&str> = indegree
            .iter()
            .filter(|(_, d)| **d == 0)
            .map(|(id, _)| *id)
            .collect();
        let mut visited = 0usize;
        while let Some(id) = ready.pop() {
            visited += 1;
            for conn in &preset.connections {
                if conn.from_node == id {
                    if let Some(d) = indegree.get_mut(conn.to_node.as_str()) {
                        *d -= 1;
                        if *d == 0 {
                            ready.push(conn.to_node.as_str());
                        }
                    }
                }
            }
        }
        if visited != ids.len() {
            return Err(GlazeError::validation("graph preset contains a cycle"));
        }
    }
    Ok(())
}

/// Collect `node_id` and every node upstream of it.
fn upstream_node_ids(project: &Project, node_id: &str) -> Result<Vec<String>> {
    if project.node(node_id).is_none() {
        return Err(GlazeError::usage(format!(
            "node '{node_id}' does not exist in the project"
        )));
    }
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut stack = vec![node_id.to_string()];
    while let Some(id) = stack.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        for conn in &project.connections {
            if conn.to_node == id {
                stack.push(conn.from_node.clone());
            }
        }
    }
    Ok(project
        .nodes
        .iter()
        .filter(|n| seen.contains(&n.id))
        .map(|n| n.id.clone())
        .collect())
}

fn collect_preset(project: &Project, ids: &[String]) -> (Vec<Node>, Vec<Connection>) {
    let set: BTreeSet<&str> = ids.iter().map(|s| s.as_str()).collect();
    let nodes: Vec<Node> = project
        .nodes
        .iter()
        .filter(|n| set.contains(n.id.as_str()))
        .cloned()
        .collect();
    let connections: Vec<Connection> = project
        .connections
        .iter()
        .filter(|c| set.contains(c.from_node.as_str()) && set.contains(c.to_node.as_str()))
        .cloned()
        .collect();
    (nodes, connections)
}

/// Save the base or layer material `node_id` (with all its upstream nodes) as a preset.
pub fn extract_material_preset(
    project: &Project,
    node_id: &str,
    name: &str,
    description: &str,
) -> Result<ReusePreset> {
    let node = project
        .node(node_id)
        .ok_or_else(|| GlazeError::usage(format!("node '{node_id}' does not exist")))?;
    if node.node_type != "material" {
        return Err(GlazeError::usage(format!(
            "node '{node_id}' is a '{}' node; a material preset needs a material node",
            node.node_type
        )));
    }
    let ids = upstream_node_ids(project, node_id)?;
    let (nodes, connections) = collect_preset(project, &ids);
    let preset = ReusePreset {
        format: REUSE_FORMAT.to_string(),
        version: REUSE_VERSION,
        kind: PresetKind::Material,
        name: name.to_string(),
        description: description.to_string(),
        created_with: env!("CARGO_PKG_VERSION").to_string(),
        nodes,
        connections,
    };
    validate_preset(&preset)?;
    Ok(preset)
}

/// Save the branch that ends at the given node ids as a graph preset.
pub fn extract_graph_preset(
    project: &Project,
    node_ids: &[String],
    name: &str,
    description: &str,
) -> Result<ReusePreset> {
    if node_ids.is_empty() {
        return Err(GlazeError::usage(
            "a graph preset needs at least one node id",
        ));
    }
    let mut all: BTreeSet<String> = BTreeSet::new();
    for id in node_ids {
        let node = project
            .node(id)
            .ok_or_else(|| GlazeError::usage(format!("node '{id}' does not exist")))?;
        if node.node_type == "material" {
            return Err(GlazeError::usage(format!(
                "node '{id}' is a material node; save it as a material preset instead of a graph preset"
            )));
        }
        for upstream in upstream_node_ids(project, id)? {
            all.insert(upstream);
        }
    }
    let ordered: Vec<String> = project
        .nodes
        .iter()
        .filter(|n| all.contains(&n.id))
        .map(|n| n.id.clone())
        .collect();
    let (nodes, connections) = collect_preset(project, &ordered);
    let preset = ReusePreset {
        format: REUSE_FORMAT.to_string(),
        version: REUSE_VERSION,
        kind: PresetKind::Graph,
        name: name.to_string(),
        description: description.to_string(),
        created_with: env!("CARGO_PKG_VERSION").to_string(),
        nodes,
        connections,
    };
    validate_preset(&preset)?;
    Ok(preset)
}

/// Describe a preset without applying it.
pub fn summary_of(preset: &ReusePreset) -> PresetSummary {
    PresetSummary {
        file: String::new(),
        name: preset.name.clone(),
        kind: preset.kind,
        description: preset.description.clone(),
        created_with: preset.created_with.clone(),
        nodes: preset.nodes.len(),
        connections: preset.connections.len(),
    }
}

fn fresh_id(existing: &BTreeSet<String>, base: &str) -> String {
    if !existing.contains(base) {
        return base.to_string();
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("{base}_{n}");
        if !existing.contains(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

/// Apply a reusable preset to a project.
///
/// Material presets replace the project graph unless `replace` is false, in which
/// case the material is inserted and added as a new top layer. Graph presets are
/// always inserted as an additional branch with fresh node ids where needed.
pub fn apply_preset(
    project: &mut Project,
    preset: &ReusePreset,
    replace: bool,
) -> Result<ApplyReport> {
    validate_preset(preset)?;
    let replaced = replace && preset.kind == PresetKind::Material;
    let mut warnings = Vec::new();
    if replaced {
        if !project.layers.is_empty() {
            warnings.push(format!(
                "replaced {} layer(s) with the preset material",
                project.layers.len()
            ));
        }
        if project.animation.is_some() {
            warnings.push(
                "removed the project animation because its tracks targeted replaced nodes"
                    .to_string(),
            );
        }
        project.nodes.clear();
        project.connections.clear();
        project.layers.clear();
        project.animation = None;
    }
    let existing: BTreeSet<String> = project.nodes.iter().map(|n| n.id.clone()).collect();
    let mut used = existing.clone();
    let mut mapping: BTreeMap<String, String> = BTreeMap::new();
    let mut inserted_nodes = Vec::new();
    for node in &preset.nodes {
        let new_id = fresh_id(&used, &node.id);
        used.insert(new_id.clone());
        mapping.insert(node.id.clone(), new_id.clone());
        inserted_nodes.push(new_id.clone());
        let mut cloned = node.clone();
        cloned.id = new_id;
        if !replaced {
            if let Some(pos) = cloned.position.as_mut() {
                pos[0] += 60.0;
                pos[1] += 40.0;
            }
        }
        project.nodes.push(cloned);
    }
    let mut inserted_connections = 0usize;
    for conn in &preset.connections {
        let from = mapping
            .get(&conn.from_node)
            .ok_or_else(|| GlazeError::validation("preset connection source was not mapped"))?
            .clone();
        let to = mapping
            .get(&conn.to_node)
            .ok_or_else(|| GlazeError::validation("preset connection target was not mapped"))?
            .clone();
        project.connections.push(Connection {
            from_node: from,
            from_port: conn.from_port.clone(),
            to_node: to,
            to_port: conn.to_port.clone(),
        });
        inserted_connections += 1;
    }
    let mut material_node = None;
    let mut layer = None;
    if preset.kind == PresetKind::Material {
        let new_mat = preset
            .nodes
            .iter()
            .find(|n| n.node_type == "material")
            .and_then(|n| mapping.get(&n.id))
            .cloned()
            .ok_or_else(|| GlazeError::validation("material preset has no material node"))?;
        material_node = Some(new_mat.clone());
        let had_material = existing.iter().any(|id| {
            project
                .node(id)
                .map(|n| n.node_type == "material")
                .unwrap_or(false)
        });
        if !replaced && had_material {
            let mut layer_ids: BTreeSet<String> =
                project.layers.iter().map(|l| l.id.clone()).collect();
            let id = fresh_id(&layer_ids, "layer");
            layer_ids.insert(id.clone());
            let mut new_layer = Layer::new(id.clone(), new_mat);
            new_layer.name = preset.name.clone();
            project.layers.push(new_layer);
            layer = Some(id);
        }
    }
    project.validate_strict()?;
    Ok(ApplyReport {
        name: preset.name.clone(),
        kind: preset.kind,
        replaced,
        inserted_nodes,
        inserted_connections,
        material_node,
        layer,
        warnings,
    })
}

/// File-safe identifier derived from a preset name.
pub fn preset_slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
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
        "preset".to_string()
    } else {
        out
    }
}

/// Resolve the reusable presets folder: explicit argument, then `GLAZE_REUSE_DIR`,
/// then the `reuse-presets` folder inside the resolved library folder.
pub fn resolve_reuse_dir(arg: Option<&Path>) -> PathBuf {
    if let Some(p) = arg {
        return p.to_path_buf();
    }
    if let Ok(v) = std::env::var("GLAZE_REUSE_DIR") {
        if !v.trim().is_empty() {
            return PathBuf::from(v);
        }
    }
    crate::library::resolve_library_dir(None).join(REUSE_DIR)
}

/// Parse a preset file strictly and validate it.
pub fn parse_preset_str(text: &str) -> Result<ReusePreset> {
    let preset: ReusePreset = serde_json::from_str(text)
        .map_err(|e| GlazeError::parse(format!("invalid glaze-preset file: {e}")))?;
    validate_preset(&preset)?;
    Ok(preset)
}

/// Serialise a preset as canonical pretty JSON with a trailing newline.
pub fn preset_to_json(preset: &ReusePreset) -> Result<String> {
    validate_preset(preset)?;
    let mut text = serde_json::to_string_pretty(preset)
        .map_err(|e| GlazeError::parse(format!("cannot serialise preset: {e}")))?;
    text.push('\n');
    Ok(text)
}

/// Load and validate a preset file.
pub fn load_preset_file(path: &Path) -> Result<ReusePreset> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| GlazeError::io(format!("cannot read '{}': {e}", path.display())))?;
    parse_preset_str(&text)
}

/// Save a preset into `dir` atomically and return the written path.
pub fn save_preset(dir: &Path, preset: &ReusePreset) -> Result<PathBuf> {
    validate_preset(preset)?;
    std::fs::create_dir_all(dir)
        .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", dir.display())))?;
    let path = dir.join(format!("{}.{REUSE_EXTENSION}", preset_slug(&preset.name)));
    let text = preset_to_json(preset)?;
    write_text_atomic(&path, &text)?;
    Ok(path)
}

/// List stored presets in deterministic name order. Invalid files are reported as errors.
pub fn list_presets(dir: &Path) -> Result<Vec<PresetSummary>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    let entries = std::fs::read_dir(dir)
        .map_err(|e| GlazeError::io(format!("cannot read '{}': {e}", dir.display())))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some(REUSE_EXTENSION) {
            continue;
        }
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        match load_preset_file(&path) {
            Ok(preset) => {
                let mut summary = summary_of(&preset);
                summary.file = file;
                out.push(summary);
            }
            Err(e) => {
                out.push(PresetSummary {
                    file: file.clone(),
                    name: file,
                    kind: PresetKind::Graph,
                    description: format!("invalid preset: {}", e.one_line()),
                    created_with: String::new(),
                    nodes: 0,
                    connections: 0,
                });
            }
        }
    }
    out.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.file.cmp(&b.file))
    });
    Ok(out)
}

/// Find a stored preset by file slug or display name (case-insensitive).
pub fn find_preset(dir: &Path, name: &str) -> Result<(PathBuf, ReusePreset)> {
    let wanted = name.trim();
    if wanted.is_empty() {
        return Err(GlazeError::usage("preset name must not be empty"));
    }
    let direct = dir.join(format!("{}.{REUSE_EXTENSION}", preset_slug(wanted)));
    if direct.is_file() {
        let preset = load_preset_file(&direct)?;
        return Ok((direct, preset));
    }
    if !dir.exists() {
        return Err(GlazeError::usage(format!(
            "no preset named '{wanted}' in '{}'",
            dir.display()
        )));
    }
    let entries = std::fs::read_dir(dir)
        .map_err(|e| GlazeError::io(format!("cannot read '{}': {e}", dir.display())))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some(REUSE_EXTENSION) {
            continue;
        }
        if let Ok(preset) = load_preset_file(&path) {
            if preset.name.eq_ignore_ascii_case(wanted)
                || path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .map(|s| s.eq_ignore_ascii_case(wanted))
                    .unwrap_or(false)
            {
                return Ok((path, preset));
            }
        }
    }
    Err(GlazeError::usage(format!(
        "no preset named '{wanted}' in '{}'",
        dir.display()
    )))
}

/// Remove a stored preset and return the removed path.
pub fn remove_preset(dir: &Path, name: &str) -> Result<PathBuf> {
    let (path, _) = find_preset(dir, name)?;
    std::fs::remove_file(&path)
        .map_err(|e| GlazeError::io(format!("cannot remove '{}': {e}", path.display())))?;
    Ok(path)
}

/// Copy a preset file into the presets folder.
pub fn import_preset(dir: &Path, file: &Path) -> Result<PathBuf> {
    let preset = load_preset_file(file)?;
    save_preset(dir, &preset)
}

/// Write a stored preset to an explicit file path.
pub fn export_preset_file(dir: &Path, name: &str, out: &Path) -> Result<PathBuf> {
    let (_, preset) = find_preset(dir, name)?;
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| {
                GlazeError::io(format!("cannot create '{}': {e}", parent.display()))
            })?;
        }
    }
    write_text_atomic(out, &preset_to_json(&preset)?)?;
    Ok(out.to_path_buf())
}

/// Load a project, apply a preset, optionally save the result and return the report.
pub fn apply_preset_to_file(
    project_file: &Path,
    preset: &ReusePreset,
    replace: bool,
    out: Option<&Path>,
) -> Result<ApplyReport> {
    let mut project = load_validated(project_file)?;
    let report = apply_preset(&mut project, preset, replace)?;
    if let Some(path) = out {
        save_project(path, &project)?;
    }
    Ok(report)
}
