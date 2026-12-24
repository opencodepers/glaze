//! Declarative custom recipe specs (`glaze-recipe` v1).
//!
//! A recipe spec uses the same offline prompt-to-graph engine as the built-ins:
//! keywords per slot select the recipe and template graph, and parameter bindings
//! fill seed, scale, wear and resolution values. Specs are JSON, strictly
//! validated, and bad specs are reported with a reason and skipped.

use crate::error::{GlazeError, Result};
use crate::graph::{Connection, Node, Project};
use crate::nodes::{node_spec, ParamKind};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map as JsonMap, Value as Json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Format identifier for a recipe spec file.
pub const RECIPE_FORMAT: &str = "glaze-recipe";
/// Recipe spec format version understood by this build.
pub const RECIPE_VERSION: u32 = 1;
/// Default folder for recipe specs, relative to the working folder.
pub const RECIPES_DIR: &str = "recipes";

fn default_base_scale() -> f32 {
    6.0
}

fn default_summary() -> String {
    "User-supplied recipe template graph.".to_string()
}

/// Keyword slots for a recipe. Material keywords select the recipe; finish, scale
/// and wear keywords map prompt words to the matching engine slot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeywordSlots {
    /// Material nouns and phrases. At least one is required.
    pub material: Vec<String>,
    /// Prompt words mapped to one of the six engine finishes.
    #[serde(default)]
    pub finish: BTreeMap<String, String>,
    /// Prompt words mapped to a scale multiplier in 0.25..=4.
    #[serde(default)]
    pub scale: BTreeMap<String, f32>,
    /// Prompt words mapped to a wear intensity in 0.25..=2.
    #[serde(default)]
    pub wear: BTreeMap<String, f32>,
}

/// One node in a recipe template graph.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateNode {
    /// Unique id inside the template.
    pub id: String,
    /// Real built-in node type, for example `fbm` or `material`.
    #[serde(rename = "type")]
    pub node_type: String,
    /// Parameter values. String values of the form `${seed}`, `${seed+11}`,
    /// `${scale}`, `${scale*3.8}`, `${wear}` or `${resolution}` bind to the
    /// variant values.
    #[serde(default)]
    pub params: BTreeMap<String, Json>,
}

/// One connection in a recipe template graph.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateConnection {
    pub from: String,
    pub from_port: String,
    pub to: String,
    pub to_port: String,
}

/// Declarative template graph.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateGraph {
    pub nodes: Vec<TemplateNode>,
    pub connections: Vec<TemplateConnection>,
}

/// A complete `glaze-recipe` v1 specification.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipeSpec {
    /// Always `glaze-recipe`.
    pub format: String,
    /// Spec version. Must be 1.
    pub version: u32,
    /// Stable recipe id (lowercase letters, digits, `_` or `-`).
    pub id: String,
    /// Display name.
    pub name: String,
    /// One-line summary.
    #[serde(default = "default_summary")]
    pub summary: String,
    /// Base pattern scale; `${scale}` multiplies it by the prompt scale.
    #[serde(default = "default_base_scale")]
    pub base_scale: f32,
    /// Optional example prompt. Filled from a material keyword when empty.
    #[serde(default)]
    pub example: String,
    /// Keywords per slot.
    pub keywords: KeywordSlots,
    /// Template graph of built-in nodes.
    pub template: TemplateGraph,
}

/// A recipe spec that failed to load or validate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipeIssue {
    /// File path or source label.
    pub path: String,
    /// Recipe id when it could be read.
    pub id: Option<String>,
    /// Plain reason the spec was skipped.
    pub reason: String,
}

/// Result of reading a recipe folder.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RecipeCatalog {
    /// Valid user-supplied recipes in deterministic id order.
    pub recipes: Vec<RecipeSpec>,
    /// Invalid specs and the reason each was skipped.
    pub skipped: Vec<RecipeIssue>,
}

/// Values bound into template parameters.
#[derive(Debug, Clone, Copy)]
pub struct BindingContext {
    pub seed: u64,
    pub scale: f32,
    pub wear: f32,
    pub resolution: u32,
}

/// Resolve the recipe folder: `GLAZE_RECIPES_DIR`, then `recipes`.
pub fn recipes_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("GLAZE_RECIPES_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    let local = PathBuf::from(RECIPES_DIR);
    if local.is_dir() {
        return local;
    }
    // Repo/source-tree fallback: shipped examples next to the workspace root.
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(RECIPES_DIR);
    if manifest.is_dir() {
        return manifest;
    }
    local
}

fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 40
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
        && id.chars().next().map(|c| c.is_ascii_alphanumeric()).unwrap_or(false)
}

fn valid_phrase(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() || text.len() > 48 {
        return false;
    }
    text.chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == ' ' || c == '-' || c == '_')
        && text.split_whitespace().count() <= 3
}

/// Parse and strictly validate one recipe JSON value.
pub fn parse_recipe_value(value: &Json) -> Result<RecipeSpec> {
    let spec: RecipeSpec = serde_json::from_value(value.clone())
        .map_err(|e| GlazeError::validation(format!("invalid recipe spec: {e}")))?;
    validate_recipe(&spec)?;
    Ok(spec)
}

/// Parse and strictly validate one recipe JSON text.
pub fn parse_recipe_str(text: &str) -> Result<RecipeSpec> {
    let value: Json = serde_json::from_str(text)
        .map_err(|e| GlazeError::validation(format!("invalid recipe JSON: {e}")))?;
    parse_recipe_value(&value)
}

/// Validate one recipe spec and report the first clear reason it is invalid.
pub fn validate_recipe(spec: &RecipeSpec) -> Result<()> {
    if spec.format != RECIPE_FORMAT {
        return Err(GlazeError::validation(format!(
            "format must be \"{RECIPE_FORMAT}\", got \"{}\"",
            spec.format
        )));
    }
    if spec.version != RECIPE_VERSION {
        return Err(GlazeError::validation(format!(
            "version must be {RECIPE_VERSION}, got {}",
            spec.version
        )));
    }
    if !is_valid_id(&spec.id) {
        return Err(GlazeError::validation(format!(
            "id \"{}\" must be 1..=40 lowercase letters, digits, '_' or '-' and start with a letter or digit",
            spec.id
        )));
    }
    if crate::design::recipe(&spec.id).is_some() {
        return Err(GlazeError::validation(format!(
            "recipe id \"{}\" shadows a built-in recipe; choose a different id",
            spec.id
        )));
    }
    let name = spec.name.trim();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(GlazeError::validation(
            "name must be 1..=80 characters",
        ));
    }
    if !spec.base_scale.is_finite() || !(0.5..=32.0).contains(&spec.base_scale) {
        return Err(GlazeError::validation(format!(
            "base_scale must be in 0.5..=32, got {}",
            spec.base_scale
        )));
    }
    if spec.keywords.material.is_empty() {
        return Err(GlazeError::validation(
            "keywords.material must contain at least one keyword",
        ));
    }
    if spec.keywords.material.len() > 24 {
        return Err(GlazeError::validation(
            "keywords.material may contain at most 24 keywords",
        ));
    }
    let mut seen = BTreeSet::new();
    for kw in &spec.keywords.material {
        if !valid_phrase(kw) {
            return Err(GlazeError::validation(format!(
                "material keyword \"{kw}\" must be lowercase words (1..=3 words, 48 characters max)"
            )));
        }
        if !seen.insert(kw.clone()) {
            return Err(GlazeError::validation(format!(
                "duplicate material keyword \"{kw}\""
            )));
        }
    }
    if spec.keywords.material.iter().all(|k| !k.split_whitespace().next().unwrap_or("").eq_ignore_ascii_case(&spec.id)) {
        // The id does not need to be a keyword; only check other slots.
    }
    for (word, finish) in &spec.keywords.finish {
        if !valid_phrase(word) {
            return Err(GlazeError::validation(format!(
                "finish keyword \"{word}\" must be lowercase words (1..=3 words)"
            )));
        }
        if !matches!(
            finish.as_str(),
            "rusty" | "wet" | "worn" | "polished" | "painted" | "fabric"
        ) {
            return Err(GlazeError::validation(format!(
                "finish keyword \"{word}\" maps to unknown finish \"{finish}\"; use rusty, wet, worn, polished, painted or fabric"
            )));
        }
    }
    for (word, mult) in &spec.keywords.scale {
        if !valid_phrase(word) {
            return Err(GlazeError::validation(format!(
                "scale keyword \"{word}\" must be lowercase words (1..=3 words)"
            )));
        }
        if !mult.is_finite() || !(0.25..=4.0).contains(mult) {
            return Err(GlazeError::validation(format!(
                "scale keyword \"{word}\" multiplier must be in 0.25..=4, got {mult}"
            )));
        }
    }
    for (word, intensity) in &spec.keywords.wear {
        if !valid_phrase(word) {
            return Err(GlazeError::validation(format!(
                "wear keyword \"{word}\" must be lowercase words (1..=3 words)"
            )));
        }
        if !intensity.is_finite() || !(0.25..=2.0).contains(intensity) {
            return Err(GlazeError::validation(format!(
                "wear keyword \"{word}\" intensity must be in 0.25..=2, got {intensity}"
            )));
        }
    }
    validate_template(spec)?;
    // Build a sample project: this checks node parameters, port types, inputs,
    // cycles and the terminal material with the real project validator.
    build_spec_project(
        spec,
        "Validation Sample",
        &BindingContext {
            seed: 1,
            scale: 1.0,
            wear: 0.25,
            resolution: 512,
        },
        "validation sample",
    )
    .map(|_| ())
}

fn validate_template(spec: &RecipeSpec) -> Result<()> {
    let template = &spec.template;
    if template.nodes.is_empty() {
        return Err(GlazeError::validation(
            "template.nodes must contain at least one node",
        ));
    }
    if template.nodes.len() > 64 {
        return Err(GlazeError::validation(
            "template.nodes may contain at most 64 nodes",
        ));
    }
    let mut ids = BTreeSet::new();
    let mut terminals = Vec::new();
    for node in &template.nodes {
        if !is_valid_id(&node.id) {
            return Err(GlazeError::validation(format!(
                "template node id \"{}\" is invalid",
                node.id
            )));
        }
        if !ids.insert(node.id.clone()) {
            return Err(GlazeError::validation(format!(
                "duplicate template node id \"{}\"",
                node.id
            )));
        }
        let Some(ns) = node_spec(&node.node_type) else {
            return Err(GlazeError::validation(format!(
                "unknown node type \"{}\" on template node \"{}\"",
                node.node_type, node.id
            )));
        };
        if crate::nodes::is_material_node_type(&node.node_type) {
            if node.node_type != "material" {
                return Err(GlazeError::validation(format!(
                    "template node \"{}\" uses terminal type \"{}\"; custom recipes must end in one \"material\" node",
                    node.id, node.node_type
                )));
            }
            terminals.push(node.id.clone());
        }
        for (param, value) in &node.params {
            let Some(ps) = ns.param(param) else {
                return Err(GlazeError::validation(format!(
                    "unknown parameter \"{}\" on template node \"{}\" ({})",
                    param, node.id, node.node_type
                )));
            };
            if let Json::String(text) = value {
                if text.starts_with("${") {
                    match ps.kind {
                        ParamKind::Float { .. } | ParamKind::Int { .. } => {}
                        _ => {
                            return Err(GlazeError::validation(format!(
                                "binding on \"{}.{}\" requires a numeric parameter",
                                node.id, param
                            )));
                        }
                    }
                    parse_binding(text)?;
                }
            }
        }
    }
    if terminals.is_empty() {
        return Err(GlazeError::validation(
            "template has no terminal node: add exactly one \"material\" node",
        ));
    }
    if terminals.len() > 1 {
        return Err(GlazeError::validation(format!(
            "template has {} terminal material nodes; only one is allowed",
            terminals.len()
        )));
    }
    let terminal = &terminals[0];
    let mut inputs = BTreeSet::new();
    let mut outgoing: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for c in &template.connections {
        if !ids.contains(&c.from) {
            return Err(GlazeError::validation(format!(
                "connection references unknown node id \"{}\"",
                c.from
            )));
        }
        if !ids.contains(&c.to) {
            return Err(GlazeError::validation(format!(
                "connection references unknown node id \"{}\"",
                c.to
            )));
        }
        if c.from_port.trim().is_empty() || c.to_port.trim().is_empty() {
            return Err(GlazeError::validation(
                "connection ports must not be empty",
            ));
        }
        if !inputs.insert((c.to.clone(), c.to_port.clone())) {
            return Err(GlazeError::validation(format!(
                "input \"{}.{}\" receives more than one connection",
                c.to, c.to_port
            )));
        }
        outgoing
            .entry(c.from.clone())
            .or_default()
            .push(c.to.clone());
    }
    // Every node must lead to the terminal material. This rejects dangling
    // terminal branches and disconnected nodes before real evaluation.
    for node in &template.nodes {
        let mut seen = BTreeSet::new();
        let mut stack = vec![node.id.clone()];
        let mut reaches = false;
        while let Some(cur) = stack.pop() {
            if !seen.insert(cur.clone()) {
                continue;
            }
            if &cur == terminal {
                reaches = true;
                break;
            }
            if let Some(next) = outgoing.get(&cur) {
                stack.extend(next.iter().cloned());
            }
        }
        if !reaches {
            return Err(GlazeError::validation(format!(
                "template node \"{}\" is a dangling terminal node: it does not lead to the terminal material",
                node.id
            )));
        }
    }
    Ok(())
}

fn parse_binding(text: &str) -> Result<(String, Option<char>, f64)> {
    let inner = text
        .strip_prefix("${")
        .and_then(|s| s.strip_suffix('}'))
        .ok_or_else(|| {
            GlazeError::validation(format!(
                "binding \"{text}\" must use the form ${{seed}}, ${{scale}}, ${{wear}} or ${{resolution}} with an optional +N or *N"
            ))
        })?;
    let inner = inner.trim();
    let (name, op, operand) = if let Some((name, rest)) = inner.split_once('+') {
        (name.trim(), Some('+'), rest.trim())
    } else if let Some((name, rest)) = inner.split_once('*') {
        (name.trim(), Some('*'), rest.trim())
    } else {
        (inner, None, "")
    };
    if !matches!(name, "seed" | "scale" | "wear" | "resolution") {
        return Err(GlazeError::validation(format!(
            "unknown binding \"${{{inner}}}\"; use seed, scale, wear or resolution"
        )));
    }
    let operand_value = if let Some(op) = op {
        let v = operand.parse::<f64>().map_err(|_| {
            GlazeError::validation(format!(
                "binding \"{text}\" has a non-numeric operand \"{operand}\""
            ))
        })?;
        if !v.is_finite() || v < 0.0 {
            return Err(GlazeError::validation(format!(
                "binding \"{text}\" operand must be a finite number >= 0"
            )));
        }
        if op == '*' && name == "seed" {
            return Err(GlazeError::validation(
                "seed bindings support +N, not *N",
            ));
        }
        v
    } else {
        0.0
    };
    Ok((name.to_string(), op, operand_value))
}

fn resolve_binding(text: &str, ctx: &BindingContext, kind: &ParamKind, node: &str, param: &str) -> Result<Json> {
    let (name, op, operand) = parse_binding(text)?;
    let value = match name.as_str() {
        "seed" => {
            let base = ctx.seed as f64;
            if op == Some('+') {
                base + operand.round()
            } else {
                base
            }
        }
        "scale" => {
            let base = (ctx.scale as f64).max(0.0);
            match op {
                Some('+') => base + operand,
                Some('*') => base * operand,
                _ => base,
            }
        }
        "wear" => {
            let base = (ctx.wear as f64).clamp(0.0, 1.0);
            match op {
                Some('+') => base + operand,
                Some('*') => base * operand,
                _ => base,
            }
        }
        "resolution" => {
            let base = ctx.resolution as f64;
            match op {
                Some('+') => base + operand,
                Some('*') => base * operand,
                _ => base,
            }
        }
        _ => unreachable!("validated above"),
    };
    if !value.is_finite() {
        return Err(GlazeError::validation(format!(
            "binding on \"{node}.{param}\" resolved to a non-finite number"
        )));
    }
    match kind {
        ParamKind::Int { .. } => {
            if value.fract().abs() > 1e-6 {
                return Err(GlazeError::validation(format!(
                    "binding on integer parameter \"{node}.{param}\" resolved to non-integer {value}"
                )));
            }
            Ok(Json::from(value.round() as i64))
        }
        ParamKind::Float { .. } => Ok(Json::from(value)),
        _ => Err(GlazeError::validation(format!(
            "binding on \"{node}.{param}\" requires a numeric parameter"
        ))),
    }
}

/// Build a complete project from a recipe spec and binding values.
pub fn build_spec_project(
    spec: &RecipeSpec,
    name: &str,
    ctx: &BindingContext,
    description: &str,
) -> Result<Project> {
    let mut project = Project::empty(name);
    project.resolution = ctx.resolution;
    project.seed = ctx.seed;
    project.description = description.to_string();
    let mut col = 0.0f32;
    let mut row = 0.0f32;
    for tn in &spec.template.nodes {
        let Some(ns) = node_spec(&tn.node_type) else {
            return Err(GlazeError::validation(format!(
                "unknown node type \"{}\" on template node \"{}\"",
                tn.node_type, tn.id
            )));
        };
        let mut node = Node::new(&tn.id, &tn.node_type);
        for (param, value) in &tn.params {
            let resolved = match value {
                Json::String(text) if text.starts_with("${") => {
                    let Some(ps) = ns.param(param) else {
                        return Err(GlazeError::validation(format!(
                            "unknown parameter \"{param}\" on template node \"{}\"",
                            tn.id
                        )));
                    };
                    resolve_binding(text, ctx, &ps.kind, &tn.id, param)?
                }
                other => other.clone(),
            };
            node.params.insert(param.clone(), resolved);
        }
        node.position = Some([40.0 + col * 250.0, 40.0 + row * 120.0]);
        row += 1.0;
        if row > 7.0 {
            row = 0.0;
            col += 1.0;
        }
        project.nodes.push(node);
    }
    for c in &spec.template.connections {
        project.connections.push(Connection::new(
            &c.from,
            &c.from_port,
            &c.to,
            &c.to_port,
        ));
    }
    project.validate_strict()?;
    Ok(project)
}

/// Read and validate every `.json` recipe spec in a folder. Invalid specs are
/// returned in `skipped` with their reason and never abort the load.
pub fn load_recipe_catalog(dir: &Path) -> RecipeCatalog {
    let mut catalog = RecipeCatalog::default();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return catalog;
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("json"))
        .collect();
    files.sort_by_key(|p| p.display().to_string());
    let mut ids = BTreeSet::new();
    for path in files {
        let path_text = path.display().to_string();
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                catalog.skipped.push(RecipeIssue {
                    path: path_text,
                    id: None,
                    reason: format!("cannot read file: {e}"),
                });
                continue;
            }
        };
        let value: Json = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(e) => {
                catalog.skipped.push(RecipeIssue {
                    path: path_text,
                    id: None,
                    reason: format!("invalid recipe JSON: {e}"),
                });
                continue;
            }
        };
        let id_hint = value
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        match parse_recipe_value(&value) {
            Ok(spec) => {
                if !ids.insert(spec.id.clone()) {
                    catalog.skipped.push(RecipeIssue {
                        path: path_text,
                        id: Some(spec.id.clone()),
                        reason: format!("duplicate recipe id \"{}\"; skipped", spec.id),
                    });
                    continue;
                }
                catalog.recipes.push(spec);
            }
            Err(e) => catalog.skipped.push(RecipeIssue {
                path: path_text,
                id: id_hint,
                reason: e.one_line(),
            }),
        }
    }
    catalog.recipes.sort_by(|a, b| a.id.cmp(&b.id));
    catalog
}

/// Load valid user recipes from the active recipes folder.
pub fn load_custom_recipes() -> RecipeCatalog {
    load_recipe_catalog(&recipes_dir())
}

/// Validate one recipe file without installing it.
pub fn validate_recipe_file(path: &Path) -> Result<RecipeSpec> {
    let text = std::fs::read_to_string(path).map_err(|e| {
        GlazeError::io(format!("cannot read recipe '{}': {e}", path.display()))
    })?;
    parse_recipe_str(&text)
}

/// Validate a recipe file and install it into `dir` as `<id>.json`.
pub fn install_recipe_file(path: &Path, dir: &Path) -> Result<(RecipeSpec, PathBuf)> {
    let spec = validate_recipe_file(path)?;
    std::fs::create_dir_all(dir).map_err(|e| {
        GlazeError::io(format!(
            "cannot create recipe folder '{}': {e}",
            dir.display()
        ))
    })?;
    let target = dir.join(format!("{}.json", spec.id));
    let text = serde_json::to_string_pretty(&spec)
        .map_err(|e| GlazeError::validation(format!("cannot serialize recipe: {e}")))?;
    std::fs::write(&target, format!("{text}\n")).map_err(|e| {
        GlazeError::io(format!("cannot write recipe '{}': {e}", target.display()))
    })?;
    Ok((spec, target))
}

/// Remove an installed user recipe by id. Built-ins cannot be removed.
pub fn remove_recipe(id: &str, dir: &Path) -> Result<PathBuf> {
    if crate::design::recipe(id).is_some() {
        return Err(GlazeError::usage(format!(
            "recipe \"{id}\" is built in and cannot be removed"
        )));
    }
    if !is_valid_id(id) {
        return Err(GlazeError::usage(format!("invalid recipe id \"{id}\"")));
    }
    let direct = dir.join(format!("{id}.json"));
    if direct.is_file() {
        std::fs::remove_file(&direct).map_err(|e| {
            GlazeError::io(format!("cannot remove recipe '{}': {e}", direct.display()))
        })?;
        return Ok(direct);
    }
    let catalog = load_recipe_catalog(dir);
    if let Some(spec) = catalog.recipes.iter().find(|r| r.id == id) {
        // The file name may not match the id; locate it by scanning again.
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .map_err(|e| GlazeError::io(format!("cannot read recipe folder: {e}")))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect();
        files.sort();
        for path in files {
            if let Ok(text) = std::fs::read_to_string(&path) {
                if let Ok(v) = serde_json::from_str::<Json>(&text) {
                    if v.get("id").and_then(|x| x.as_str()) == Some(spec.id.as_str()) {
                        std::fs::remove_file(&path).map_err(|e| {
                            GlazeError::io(format!(
                                "cannot remove recipe '{}': {e}",
                                path.display()
                            ))
                        })?;
                        return Ok(path);
                    }
                }
            }
        }
    }
    Err(GlazeError::not_found(format!(
        "recipe \"{id}\" is not installed in '{}'",
        dir.display()
    )))
}

/// Export a loaded recipe spec to `out_dir/<id>.json`.
pub fn export_recipe_spec(spec: &RecipeSpec, out_dir: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(out_dir).map_err(|e| {
        GlazeError::io(format!(
            "cannot create output folder '{}': {e}",
            out_dir.display()
        ))
    })?;
    let target = out_dir.join(format!("{}.json", spec.id));
    let text = serde_json::to_string_pretty(spec)
        .map_err(|e| GlazeError::validation(format!("cannot serialize recipe: {e}")))?;
    std::fs::write(&target, format!("{text}\n")).map_err(|e| {
        GlazeError::io(format!("cannot write recipe '{}': {e}", target.display()))
    })?;
    Ok(target)
}

/// JSON summary of one custom spec for listings.
pub fn spec_json(spec: &RecipeSpec) -> Json {
    json!({
        "id": spec.id,
        "name": spec.name,
        "summary": spec.summary,
        "example": if spec.example.trim().is_empty() {
            spec.keywords.material.first().cloned().unwrap_or_default()
        } else {
            spec.example.clone()
        },
        "source": "user",
        "user_supplied": true,
        "keywords": spec.keywords,
        "base_scale": spec.base_scale,
        "node_count": spec.template.nodes.len(),
        "connection_count": spec.template.connections.len()
    })
}

/// Empty keyword map helper for callers building specs.
pub fn empty_keywords() -> KeywordSlots {
    KeywordSlots {
        material: Vec::new(),
        finish: BTreeMap::new(),
        scale: BTreeMap::new(),
        wear: BTreeMap::new(),
    }
}

/// Make a JSON object for API responses.
pub fn json_object(entries: Vec<(&str, Json)>) -> Json {
    let mut map = JsonMap::new();
    for (k, v) in entries {
        map.insert(k.to_string(), v);
    }
    Json::Object(map)
}
