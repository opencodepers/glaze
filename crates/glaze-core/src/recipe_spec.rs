//! Declarative custom recipe specs (`glaze-recipe` v1).
//!
//! A recipe spec uses the same offline prompt-to-graph engine as the built-ins:
//! keywords per slot select the recipe and template graph, and parameter bindings
//! fill seed, scale, wear and resolution values. Specs are JSON, strictly
//! validated, and bad specs are reported with a reason and skipped.

use crate::error::{GlazeError, Result};
use crate::graph::{Connection, Layer, Node, PortRef, Project};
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

fn default_seed() -> u64 {
    1
}

fn default_scale() -> f32 {
    1.0
}

fn default_wear() -> f32 {
    0.25
}

fn default_resolution() -> u32 {
    1024
}

/// Default values for a recipe: used by prompt generation and by saved-graph
/// round trips. Literal template parameters take priority over these values.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipeParams {
    /// Base pattern scale; `${scale}` multiplies it by the prompt scale.
    #[serde(default = "default_base_scale")]
    pub base_scale: f32,
    /// Default seed for bindings and for saved graph round trips.
    #[serde(default = "default_seed")]
    pub seed: u64,
    /// Default scale multiplier.
    #[serde(default = "default_scale")]
    pub scale: f32,
    /// Default wear amount 0..=1.
    #[serde(default = "default_wear")]
    pub wear: f32,
    /// Default render resolution in pixels.
    #[serde(default = "default_resolution")]
    pub resolution: u32,
}

impl Default for RecipeParams {
    fn default() -> Self {
        Self {
            base_scale: default_base_scale(),
            seed: default_seed(),
            scale: default_scale(),
            wear: default_wear(),
            resolution: default_resolution(),
        }
    }
}

/// One material layer stored in a saved recipe template graph.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateLayer {
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub material: String,
    #[serde(default = "crate::layers::default_mode")]
    pub mode: String,
    #[serde(default = "crate::layers::default_opacity")]
    pub opacity: f32,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub solo: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<PortRef>,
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
    /// Optional layer stack for saved graphs. Older two-field templates omit it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<TemplateLayer>,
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
    /// Longer description written by "Save as recipe". Older recipes omit it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Base pattern scale; `${scale}` multiplies it by the prompt scale.
    #[serde(default = "default_base_scale")]
    pub base_scale: f32,
    /// Default values block written by "Save as recipe". Older recipes may omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<RecipeParams>,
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
    if let Some(params) = &spec.params {
        if !params.base_scale.is_finite() || !(0.5..=32.0).contains(&params.base_scale) {
            return Err(GlazeError::validation(format!(
                "params.base_scale must be in 0.5..=32, got {}",
                params.base_scale
            )));
        }
        if !params.scale.is_finite() || !(0.25..=4.0).contains(&params.scale) {
            return Err(GlazeError::validation(format!(
                "params.scale must be in 0.25..=4, got {}",
                params.scale
            )));
        }
        if !params.wear.is_finite() || !(0.02..=2.0).contains(&params.wear) {
            return Err(GlazeError::validation(format!(
                "params.wear must be in 0.02..=2, got {}",
                params.wear
            )));
        }
        if !(64..=4096).contains(&params.resolution) {
            return Err(GlazeError::validation(format!(
                "params.resolution must be in 64..=4096, got {}",
                params.resolution
            )));
        }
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
    if template.nodes.len() > 512 {
        return Err(GlazeError::validation(
            "template.nodes may contain at most 512 nodes",
        ));
    }
    if template.connections.len() > 2048 {
        return Err(GlazeError::validation(
            "template.connections may contain at most 2048 links",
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
            "template has no terminal node: add at least one \"material\" node",
        ));
    }
    if template.layers.is_empty() && terminals.len() > 1 {
        return Err(GlazeError::validation(format!(
            "template has {} terminal material nodes; only one is allowed without layers",
            terminals.len()
        )));
    }
    if !template.layers.is_empty() {
        let mut layer_ids = BTreeSet::new();
        let mut referenced = BTreeSet::new();
        for layer in &template.layers {
            if !is_valid_id(&layer.id) {
                return Err(GlazeError::validation(format!(
                    "template layer id \"{}\" is invalid",
                    layer.id
                )));
            }
            if !layer_ids.insert(layer.id.clone()) {
                return Err(GlazeError::validation(format!(
                    "duplicate template layer id \"{}\"",
                    layer.id
                )));
            }
            if !terminals.contains(&layer.material) {
                return Err(GlazeError::validation(format!(
                    "template layer \"{}\" references missing material node \"{}\"",
                    layer.id, layer.material
                )));
            }
            if !referenced.insert(layer.material.clone()) {
                return Err(GlazeError::validation(format!(
                    "material node \"{}\" is referenced by more than one template layer",
                    layer.material
                )));
            }
        }
        if terminals.iter().all(|t| referenced.contains(t)) {
            return Err(GlazeError::validation(
                "template has no base material node: one unreferenced \"material\" node is required under layers",
            ));
        }
    }
    let mut inputs = BTreeSet::new();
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
    }
    // Unreferenced helper nodes are allowed: the design engine leaves
    // pre-finish value nodes in graphs, and a saved graph must round-trip
    // exactly. Node types, params, ids and connection targets are all
    // validated above and below.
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
    for l in &spec.template.layers {
        project.layers.push(Layer {
            id: l.id.clone(),
            name: l.name.clone(),
            material: l.material.clone(),
            mode: l.mode.clone(),
            opacity: l.opacity,
            muted: l.muted,
            solo: l.solo,
            mask: l.mask.clone(),
        });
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

/// Input for "Save as recipe": names, description and material keywords.
#[derive(Debug, Clone, Default)]
pub struct SaveRecipeInput {
    /// Optional explicit id; derived from the name when empty.
    pub id: Option<String>,
    /// Recipe display name. `None` uses the project name; an explicit empty
    /// string is refused as an unnamed recipe.
    pub name: Option<String>,
    /// Optional one-line summary.
    pub summary: Option<String>,
    /// Material keywords. When empty, words from the name are used.
    pub keywords: Vec<String>,
}

fn slug_id(text: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for c in text.trim().to_ascii_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    let out = out.trim_matches('-').to_string();
    out.chars().take(40).collect::<String>()
}

fn clean_keyword(text: &str) -> Option<String> {
    let words: Vec<String> = text
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .filter(|w| !w.is_empty())
        .take(3)
        .map(|w| w.to_string())
        .collect();
    if words.is_empty() {
        return None;
    }
    let phrase = words.join(" ");
    valid_phrase(&phrase).then_some(phrase)
}

/// Convert a project graph into a strictly valid `glaze-recipe` v1 spec.
/// The graph must be named, valid, and contain at least one node. Nodes keep
/// their ids, types and stored parameter values; links keep both ports and
/// order; layers keep mask, weight and mode. The `params` block records the
/// project seed, resolution, scale and wear used for the round trip.
pub fn project_to_recipe_spec(project: &Project, input: &SaveRecipeInput) -> Result<RecipeSpec> {
    if project.nodes.is_empty() {
        return Err(GlazeError::usage(
            "Cannot save an empty graph as a recipe. Add nodes first, then choose Save as recipe.",
        ));
    }
    let name = match input.name.as_deref() {
        Some(text) => text.trim(),
        None => project.name.trim(),
    };
    if name.is_empty() {
        return Err(GlazeError::usage(
            "Recipe name is required. Enter a recipe name before saving.",
        ));
    }
    if name.chars().count() > 80 {
        return Err(GlazeError::usage(
            "Recipe name must be 80 characters or fewer.",
        ));
    }
    project.validate_strict().map_err(|e| {
        GlazeError::validation(format!(
            "Cannot save this graph as a recipe: {}",
            e.one_line()
        ))
    })?;
    let id = match input.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(explicit) => explicit.to_string(),
        None => slug_id(name),
    };
    if id.is_empty() {
        return Err(GlazeError::usage(
            "Recipe id is required. Use letters or digits in the recipe name, or give an explicit id.",
        ));
    }
    let mut keywords: Vec<String> = Vec::new();
    for kw in &input.keywords {
        for part in kw.split(',') {
            if let Some(clean) = clean_keyword(part) {
                if !keywords.contains(&clean) {
                    keywords.push(clean);
                }
            }
        }
    }
    if keywords.is_empty() {
        for word in name.split_whitespace() {
            if let Some(clean) = clean_keyword(word) {
                if !keywords.contains(&clean) {
                    keywords.push(clean);
                }
            }
        }
    }
    if keywords.is_empty() {
        keywords.push("saved material".to_string());
    }
    keywords.truncate(24);
    let summary = input
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            format!(
                "Saved graph recipe with {} nodes, {} links and {} layer(s).",
                project.nodes.len(),
                project.connections.len(),
                project.layers.len()
            )
        });
    let nodes = project
        .nodes
        .iter()
        .map(|n| TemplateNode {
            id: n.id.clone(),
            node_type: n.node_type.clone(),
            params: n.params.clone().into_iter().collect(),
        })
        .collect();
    let connections = project
        .connections
        .iter()
        .map(|c| TemplateConnection {
            from: c.from_node.clone(),
            from_port: c.from_port.clone(),
            to: c.to_node.clone(),
            to_port: c.to_port.clone(),
        })
        .collect();
    let layers = project
        .layers
        .iter()
        .map(|l| TemplateLayer {
            id: l.id.clone(),
            name: l.name.clone(),
            material: l.material.clone(),
            mode: l.mode.clone(),
            opacity: l.opacity,
            muted: l.muted,
            solo: l.solo,
            mask: l.mask.clone(),
        })
        .collect();
    let description = if project.description.trim().is_empty() {
        summary.clone()
    } else {
        project.description.clone()
    };
    let params = RecipeParams {
        base_scale: default_base_scale(),
        seed: project.seed,
        scale: default_scale(),
        wear: default_wear(),
        resolution: project.resolution,
    };
    let spec = RecipeSpec {
        format: RECIPE_FORMAT.to_string(),
        version: RECIPE_VERSION,
        id,
        name: name.to_string(),
        summary,
        description,
        base_scale: params.base_scale,
        params: Some(params),
        example: keywords.first().cloned().unwrap_or_else(|| name.to_ascii_lowercase()),
        keywords: KeywordSlots {
            material: keywords,
            finish: Default::default(),
            scale: Default::default(),
            wear: Default::default(),
        },
        template: TemplateGraph {
            nodes,
            connections,
            layers,
        },
    };
    validate_recipe(&spec)?;
    Ok(spec)
}

/// Save a project graph as a validated `<id>.json` recipe file in `dir`.
pub fn save_project_as_recipe(
    project: &Project,
    input: &SaveRecipeInput,
    dir: &Path,
) -> Result<(RecipeSpec, PathBuf)> {
    let spec = project_to_recipe_spec(project, input)?;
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

/// Rebuild a project from a saved graph recipe with its recorded params.
pub fn build_recipe_round_trip(spec: &RecipeSpec) -> Result<Project> {
    let p = spec.params.clone().unwrap_or_default();
    let ctx = BindingContext {
        seed: p.seed,
        scale: p.base_scale * p.scale,
        wear: p.wear,
        resolution: p.resolution,
    };
    build_spec_project(spec, &spec.name, &ctx, &spec.description)
}

/// Format identifier in every recipe pack manifest.
pub const PACK_FORMAT: &str = "glaze-recipe-pack";
/// Recipe pack manifest version understood by this build.
pub const PACK_VERSION: u32 = 1;

/// One recipe entry inside a recipe pack manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipePackEntry {
    /// Zip entry path, for example `recipes/moss.json`.
    pub file: String,
    /// Recipe id; must match the recipe inside the file.
    pub id: String,
    /// Display name echoed for listings.
    pub name: String,
}

/// Manifest stored as `pack.json` in a recipe pack zip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipePackManifest {
    pub format: String,
    pub version: u32,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub recipes: Vec<RecipePackEntry>,
}

/// Summary of an exported or installed recipe pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipePackReport {
    pub pack: String,
    pub name: String,
    pub count: usize,
    pub recipes: Vec<RecipePackEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
}

fn pack_error(entry: &str, reason: impl std::fmt::Display) -> GlazeError {
    GlazeError::validation(format!(
        "invalid recipe pack entry \"{entry}\": {reason}"
    ))
}

fn validate_manifest(manifest: &RecipePackManifest) -> Result<()> {
    if manifest.format != PACK_FORMAT {
        return Err(GlazeError::validation(format!(
            "invalid recipe pack manifest: format must be \"{PACK_FORMAT}\", got \"{}\"",
            manifest.format
        )));
    }
    if manifest.version != PACK_VERSION {
        return Err(GlazeError::validation(format!(
            "invalid recipe pack manifest: version must be {PACK_VERSION}, got {}",
            manifest.version
        )));
    }
    if manifest.name.trim().is_empty() || manifest.name.chars().count() > 80 {
        return Err(GlazeError::validation(
            "invalid recipe pack manifest: name must be 1..=80 characters",
        ));
    }
    if manifest.recipes.is_empty() {
        return Err(GlazeError::validation(
            "invalid recipe pack manifest: recipes must list at least one recipe",
        ));
    }
    if manifest.recipes.len() > 64 {
        return Err(GlazeError::validation(
            "invalid recipe pack manifest: recipes may list at most 64 recipes",
        ));
    }
    Ok(())
}

/// Export recipe JSON files into one deterministic recipe pack zip with a
/// `pack.json` manifest. Every input file is validated first; an invalid file is
/// rejected with its name and reason.
pub fn export_recipe_pack(
    files: &[PathBuf],
    out: &Path,
    name: Option<&str>,
) -> Result<RecipePackReport> {
    if files.is_empty() {
        return Err(GlazeError::usage(
            "recipe pack needs at least one recipe file",
        ));
    }
    let mut specs: Vec<(PathBuf, RecipeSpec)> = Vec::new();
    for path in files {
        let label = path.display().to_string();
        let text = std::fs::read_to_string(path)
            .map_err(|e| pack_error(&label, format!("cannot read file: {e}")))?;
        let spec = parse_recipe_str(&text).map_err(|e| pack_error(&label, e.one_line()))?;
        specs.push((path.clone(), spec));
    }
    specs.sort_by(|a, b| a.1.id.cmp(&b.1.id));
    for i in 1..specs.len() {
        if specs[i].1.id == specs[i - 1].1.id {
            return Err(GlazeError::validation(format!(
                "recipe pack entry \"{}\": duplicate recipe id \"{}\"",
                specs[i].0.display(),
                specs[i].1.id
            )));
        }
    }
    let pack_name = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            out.file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("recipe-pack")
                .to_string()
        });
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    let mut manifest_entries = Vec::new();
    for (_, spec) in &specs {
        let file = format!("recipes/{}.json", spec.id);
        let text = serde_json::to_string_pretty(spec)
            .map_err(|e| GlazeError::validation(format!("cannot serialize recipe: {e}")))?;
        entries.push((file.clone(), format!("{text}\n").into_bytes()));
        manifest_entries.push(RecipePackEntry {
            file,
            id: spec.id.clone(),
            name: spec.name.clone(),
        });
    }
    let manifest = RecipePackManifest {
        format: PACK_FORMAT.to_string(),
        version: PACK_VERSION,
        name: pack_name.clone(),
        description: format!("Recipe pack with {} recipe(s).", manifest_entries.len()),
        recipes: manifest_entries.clone(),
    };
    validate_manifest(&manifest)?;
    let manifest_text = serde_json::to_string_pretty(&manifest)
        .map_err(|e| GlazeError::validation(format!("cannot serialize pack manifest: {e}")))?;
    entries.insert(
        0,
        (
            "pack.json".to_string(),
            format!("{manifest_text}\n").into_bytes(),
        ),
    );
    let zip = crate::export::zip_stored(&entries);
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| {
                GlazeError::io(format!(
                    "cannot create output folder '{}': {e}",
                    parent.display()
                ))
            })?;
        }
    }
    std::fs::write(out, &zip).map_err(|e| {
        GlazeError::io(format!(
            "cannot write recipe pack '{}': {e}",
            out.display()
        ))
    })?;
    Ok(RecipePackReport {
        pack: out.display().to_string(),
        name: pack_name,
        count: manifest_entries.len(),
        recipes: manifest_entries,
        path: Some(out.display().to_string()),
        dir: None,
    })
}

/// Strictly read and validate a recipe pack zip. Every manifest entry is checked;
/// a bad manifest or invalid recipe names the entry that failed.
pub fn read_recipe_pack(
    path: &Path,
) -> Result<(RecipePackManifest, Vec<(RecipePackEntry, RecipeSpec)>)> {
    let bytes = std::fs::read(path).map_err(|e| {
        GlazeError::io(format!(
            "cannot read recipe pack '{}': {e}",
            path.display()
        ))
    })?;
    let entries = crate::export::zip_read_stored(&bytes)?;
    let mut map: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (name, data) in entries {
        if name != "pack.json"
            && (name.starts_with('/')
                || name.contains("..")
                || name.contains('\\')
                || name.trim().is_empty())
        {
            return Err(pack_error(&name, "unsafe entry path"));
        }
        map.insert(name, data);
    }
    let manifest_bytes = map
        .remove("pack.json")
        .ok_or_else(|| pack_error("pack.json", "missing manifest"))?;
    let manifest: RecipePackManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|e| pack_error("pack.json", format!("bad manifest: {e}")))?;
    validate_manifest(&manifest).map_err(|e| pack_error("pack.json", e.one_line()))?;
    let mut listed = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let mut out = Vec::new();
    for entry in &manifest.recipes {
        if !listed.insert(entry.file.clone()) {
            return Err(pack_error(
                &entry.file,
                "manifest lists this entry more than once",
            ));
        }
        let Some(data) = map.remove(&entry.file) else {
            return Err(pack_error(
                &entry.file,
                "listed in pack.json but missing from the zip",
            ));
        };
        let text = std::str::from_utf8(&data)
            .map_err(|e| pack_error(&entry.file, format!("not UTF-8: {e}")))?;
        let spec = parse_recipe_str(text).map_err(|e| pack_error(&entry.file, e.one_line()))?;
        if spec.id != entry.id {
            return Err(pack_error(
                &entry.file,
                format!(
                    "manifest id \"{}\" does not match recipe id \"{}\"",
                    entry.id, spec.id
                ),
            ));
        }
        if !ids.insert(spec.id.clone()) {
            return Err(pack_error(
                &entry.file,
                format!("duplicate recipe id \"{}\"", spec.id),
            ));
        }
        out.push((entry.clone(), spec));
    }
    if let Some(extra) = map.keys().next() {
        return Err(pack_error(extra, "zip entry is not listed in pack.json"));
    }
    Ok((manifest, out))
}

/// Validate a recipe pack and install its recipes into `dir` as `<id>.json`.
/// Nothing is written when any manifest or recipe entry is invalid.
pub fn install_recipe_pack(path: &Path, dir: &Path) -> Result<RecipePackReport> {
    let (manifest, recipes) = read_recipe_pack(path)?;
    std::fs::create_dir_all(dir).map_err(|e| {
        GlazeError::io(format!(
            "cannot create recipe folder '{}': {e}",
            dir.display()
        ))
    })?;
    for (entry, spec) in &recipes {
        let target = dir.join(format!("{}.json", spec.id));
        let text = serde_json::to_string_pretty(spec)
            .map_err(|e| pack_error(&entry.file, format!("cannot serialize recipe: {e}")))?;
        std::fs::write(&target, format!("{text}\n")).map_err(|e| {
            GlazeError::io(format!(
                "cannot write recipe '{}': {e}",
                target.display()
            ))
        })?;
    }
    Ok(RecipePackReport {
        pack: path.display().to_string(),
        name: manifest.name,
        count: recipes.len(),
        recipes: manifest.recipes,
        path: None,
        dir: Some(dir.display().to_string()),
    })
}

/// Make a JSON object for API responses.
pub fn json_object(entries: Vec<(&str, Json)>) -> Json {
    let mut map = JsonMap::new();
    for (k, v) in entries {
        map.insert(k.to_string(), v);
    }
    Json::Object(map)
}
