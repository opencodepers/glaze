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

/// One perturbable numeric parameter range in a recipe `variations` block.
/// At least one of `min`, `max` or `step` must be set. When only `step` is set,
/// the range spans one step below and above the recipe base value.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct VariationRange {
    /// Lower bound (inclusive). Defaults to the base value, or base - step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f32>,
    /// Upper bound (inclusive). Defaults to the base value, or base + step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f32>,
    /// Optional quantisation step; sampled values snap to the base value plus a
    /// whole number of steps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<f32>,
}

/// Optional `variations` block on a recipe spec. Only listed parameters are
/// perturbed by recipe variations; every other parameter stays at its base value.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RecipeVariations {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_scale: Option<VariationRange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<VariationRange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wear: Option<VariationRange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<VariationRange>,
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
    /// Optional perturbable parameter ranges for recipe variations (v3.5.0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variations: Option<RecipeVariations>,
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
    if let Some(variations) = &spec.variations {
        let base = spec.params.clone().unwrap_or_else(|| RecipeParams {
            base_scale: spec.base_scale,
            ..RecipeParams::default()
        });
        validate_variations(variations, &base)?;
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

fn validate_variation_range(
    name: &str,
    range: &VariationRange,
    base: f32,
    lo: f32,
    hi: f32,
) -> Result<()> {
    if range.min.is_none() && range.max.is_none() && range.step.is_none() {
        return Err(GlazeError::validation(format!(
            "variations.{name} must set min, max or step"
        )));
    }
    if let Some(step) = range.step {
        if !step.is_finite() || step <= 0.0 {
            return Err(GlazeError::validation(format!(
                "variations.{name}.step must be a finite number > 0, got {step}"
            )));
        }
    }
    let (min, max) = effective_range(range, base);
    if !min.is_finite() || !max.is_finite() {
        return Err(GlazeError::validation(format!(
            "variations.{name} bounds must be finite"
        )));
    }
    if min > max {
        return Err(GlazeError::validation(format!(
            "variations.{name}.min {min} must not exceed max {max}"
        )));
    }
    if min < lo || max > hi {
        return Err(GlazeError::validation(format!(
            "variations.{name} range {min}..={max} is outside the allowed range {lo}..={hi}"
        )));
    }
    if max <= min {
        return Err(GlazeError::validation(format!(
            "variations.{name} range must allow at least two values (min < max or a positive step)"
        )));
    }
    Ok(())
}

fn effective_range(range: &VariationRange, base: f32) -> (f32, f32) {
    match (range.min, range.max, range.step) {
        (Some(min), Some(max), _) => (min, max),
        (Some(min), None, Some(_)) => (min, base),
        (None, Some(max), Some(_)) => (base, max),
        (Some(min), None, None) => (min, base),
        (None, Some(max), None) => (base, max),
        (None, None, Some(step)) => (base - step, base + step),
        (None, None, None) => (base, base),
    }
}

fn validate_variations(variations: &RecipeVariations, base: &RecipeParams) -> Result<()> {
    if let Some(range) = &variations.base_scale {
        validate_variation_range("base_scale", range, base.base_scale, 0.5, 32.0)?;
    }
    if let Some(range) = &variations.scale {
        validate_variation_range("scale", range, base.scale, 0.25, 4.0)?;
    }
    if let Some(range) = &variations.wear {
        validate_variation_range("wear", range, base.wear, 0.02, 2.0)?;
    }
    if let Some(range) = &variations.resolution {
        validate_variation_range("resolution", range, base.resolution as f32, 64.0, 4096.0)?;
    }
    Ok(())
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
        variations: None,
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

/// The deterministic seed for variation `index` (0-based) from the base seed.
/// Variation 0 uses the base seed; each later variation adds a fixed odd stride.
/// Seeds stay in `0..=1_000_000`, the range accepted by every built-in noise node.
pub fn variation_seed(seed: u64, index: usize) -> u64 {
    const SEED_RANGE: u64 = 1_000_001;
    if index == 0 {
        return seed % SEED_RANGE;
    }
    (seed % SEED_RANGE).wrapping_add((index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)) % SEED_RANGE
}

fn variation_unit(seed: u64, index: usize, name: &str) -> f64 {
    // FNV-1a over the parameter name, mixed with the variation seed and index.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in name.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h ^= seed;
    h = h.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= index as u64;
    h ^= h >> 30;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    // 53 bits of mantissa -> [0, 1).
    (h >> 11) as f64 / ((1u64 << 53) as f64)
}

fn sample_variation_range(
    name: &str,
    range: &VariationRange,
    base: f32,
    seed: u64,
    index: usize,
) -> f32 {
    let (min, max) = effective_range(range, base);
    let unit = variation_unit(seed, index, name);
    let raw = min as f64 + unit * (max - min) as f64;
    let value = if let Some(step) = range.step {
        let step = step as f64;
        let snapped = base as f64 + ((raw - base as f64) / step).round() * step;
        snapped.clamp(min as f64, max as f64)
    } else {
        raw
    };
    (value as f32).clamp(min, max)
}

/// One changed parameter in a recipe variation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecipeVariationChange {
    pub name: String,
    pub from: Json,
    pub to: Json,
}

/// One hashed file in a variation output folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipeVariationFile {
    pub file: String,
    pub sha256: String,
}

/// One variation report entry (also stored in each output folder as `variation.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecipeVariationOutput {
    pub variation: usize,
    pub seed: u64,
    pub changed_parameters: Vec<RecipeVariationChange>,
    pub output: String,
    pub project: String,
    pub sha256: String,
    pub files: Vec<RecipeVariationFile>,
    pub render: bool,
    pub resolution: u32,
    #[serde(default)]
    pub resumed: bool,
}

/// Complete report for a recipe variation run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecipeVariationsReport {
    pub recipe: String,
    pub name: String,
    pub count: usize,
    pub seed: u64,
    pub out: String,
    pub render: bool,
    pub entries: Vec<RecipeVariationOutput>,
    pub generated_count: usize,
    pub resumed_count: usize,
    pub total_wall_seconds: f64,
}

/// Build the parameters for variation `index` (0-based) of a recipe. Only the
/// declared `variations` parameters change; the variation seed is always set.
pub fn variation_params(
    spec: &RecipeSpec,
    seed: u64,
    index: usize,
) -> (RecipeParams, Vec<RecipeVariationChange>) {
    let base = spec.params.clone().unwrap_or_else(|| RecipeParams {
        base_scale: spec.base_scale,
        ..RecipeParams::default()
    });
    let var_seed = variation_seed(seed, index);
    let mut out = base.clone();
    let mut changes: Vec<RecipeVariationChange> = Vec::new();
    if var_seed != base.seed {
        changes.push(RecipeVariationChange {
            name: "seed".to_string(),
            from: json!(base.seed),
            to: json!(var_seed),
        });
    }
    out.seed = var_seed;
    if let Some(v) = &spec.variations {
        if let Some(range) = &v.base_scale {
            let value = sample_variation_range("base_scale", range, base.base_scale, seed, index);
            if (value - base.base_scale).abs() > 1e-6 {
                changes.push(RecipeVariationChange {
                    name: "base_scale".to_string(),
                    from: json!(base.base_scale),
                    to: json!(value),
                });
            }
            out.base_scale = value;
        }
        if let Some(range) = &v.scale {
            let value = sample_variation_range("scale", range, base.scale, seed, index);
            if (value - base.scale).abs() > 1e-6 {
                changes.push(RecipeVariationChange {
                    name: "scale".to_string(),
                    from: json!(base.scale),
                    to: json!(value),
                });
            }
            out.scale = value;
        }
        if let Some(range) = &v.wear {
            let value = sample_variation_range("wear", range, base.wear, seed, index);
            if (value - base.wear).abs() > 1e-6 {
                changes.push(RecipeVariationChange {
                    name: "wear".to_string(),
                    from: json!(base.wear),
                    to: json!(value),
                });
            }
            out.wear = value;
        }
        if let Some(range) = &v.resolution {
            let base_res = base.resolution as f32;
            let value = sample_variation_range("resolution", range, base_res, seed, index);
            let value = (value.round() as i64).clamp(64, 4096) as u32;
            if value != base.resolution {
                changes.push(RecipeVariationChange {
                    name: "resolution".to_string(),
                    from: json!(base.resolution),
                    to: json!(value),
                });
            }
            out.resolution = value;
        }
    }
    (out, changes)
}

/// Build the project for variation `index` (0-based): project name, seed,
/// resolution and bindings come from the variation parameters.
pub fn build_recipe_variation(
    spec: &RecipeSpec,
    seed: u64,
    index: usize,
) -> Result<(Project, RecipeVariationOutput)> {
    validate_recipe(spec)?;
    let (params, changes) = variation_params(spec, seed, index);
    let name = format!("{} - Variation {:02}", spec.name, index + 1);
    let description = format!(
        "{}\nRecipe variation {} of {}: seed {}, changed parameters: {}.",
        if spec.description.trim().is_empty() {
            spec.summary.as_str()
        } else {
            spec.description.as_str()
        },
        index + 1,
        spec.id,
        params.seed,
        if changes.is_empty() {
            "none".to_string()
        } else {
            changes
                .iter()
                .map(|c| c.name.clone())
                .collect::<Vec<_>>()
                .join(", ")
        }
    );
    let ctx = BindingContext {
        seed: params.seed,
        scale: params.base_scale * params.scale,
        wear: params.wear,
        resolution: params.resolution,
    };
    let mut project = build_spec_project(spec, &name, &ctx, &description)?;
    project.seed = params.seed;
    project.resolution = params.resolution;
    Ok((
        project,
        RecipeVariationOutput {
            variation: index + 1,
            seed: params.seed,
            changed_parameters: changes,
            output: String::new(),
            project: String::new(),
            sha256: String::new(),
            files: Vec::new(),
            render: false,
            resolution: params.resolution,
            resumed: false,
        },
    ))
}

fn variation_combined_hash(files: &[RecipeVariationFile]) -> String {
    let mut h = crate::image_cache::Sha256::new();
    for f in files {
        h.update(f.file.as_bytes());
        h.update(b"\0");
        h.update(f.sha256.as_bytes());
        h.update(b"\n");
    }
    h.finalize_hex()
}

/// Load a recipe from a JSON file, or from the built-in template list when the
/// argument is a bare built-in recipe id, or from installed user recipes.
pub fn load_recipe_source(path_or_id: &str, recipes_dir: &Path) -> Result<RecipeSpec> {
    let path = Path::new(path_or_id);
    if path.is_file() {
        return validate_recipe_file(path);
    }
    if let Ok(spec) = crate::design::builtin_recipe_spec(path_or_id) {
        return Ok(spec);
    }
    let catalog = load_recipe_catalog(recipes_dir);
    if let Some(spec) = catalog.recipes.into_iter().find(|r| r.id == path_or_id) {
        return Ok(spec);
    }
    Err(GlazeError::not_found(format!(
        "recipe '{}' is neither a readable JSON file nor a built-in or installed recipe id",
        path_or_id
    )))
}

fn variation_slug(name: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for c in name.trim().to_ascii_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        "variation".to_string()
    } else {
        out
    }
}

/// Run N deterministic recipe variations and write one folder per variation:
/// `variation-NN/<slug>.glaze`, optional render maps and `variation.json`.
/// With `resume`, a variation whose folder exists and whose recorded file hashes
/// all still match is skipped without re-rendering. A top-level `variations.json`
/// report is written too.
pub fn run_recipe_variations(
    spec: &RecipeSpec,
    count: usize,
    seed: u64,
    out_dir: &Path,
    render: bool,
    resume: bool,
) -> Result<RecipeVariationsReport> {
    validate_recipe(spec)?;
    if count == 0 || count > 64 {
        return Err(GlazeError::usage("variation count must be between 1 and 64"));
    }
    std::fs::create_dir_all(out_dir).map_err(|e| {
        GlazeError::io(format!(
            "cannot create output folder '{}': {e}",
            out_dir.display()
        ))
    })?;
    let started = std::time::Instant::now();
    let mut entries: Vec<RecipeVariationOutput> = Vec::with_capacity(count);
    let mut generated = 0usize;
    let mut resumed = 0usize;
    for index in 0..count {
        let folder = out_dir.join(format!("variation-{:02}", index + 1));
        let report_path = folder.join("variation.json");
        let (project, mut entry) = build_recipe_variation(spec, seed, index)?;
        entry.render = render;
        entry.output = folder.display().to_string();
        let slug = variation_slug(&project.name);
        let project_path = folder.join(format!("{slug}.glaze"));
        entry.project = project_path.display().to_string();
        if resume {
            if let Ok(previous) = std::fs::read_to_string(&report_path) {
                if let Ok(prev) = serde_json::from_str::<RecipeVariationOutput>(&previous) {
                    if prev.variation == entry.variation
                        && prev.seed == entry.seed
                        && prev.render == render
                        && prev.resolution == entry.resolution
                        && !prev.files.is_empty()
                    {
                        let mut ok = true;
                        for f in &prev.files {
                            let p = folder.join(&f.file);
                            match crate::image_cache::sha256_file_hex(&p) {
                                Ok(h) if h == f.sha256 => {}
                                _ => {
                                    ok = false;
                                    break;
                                }
                            }
                        }
                        if ok && variation_combined_hash(&prev.files) == prev.sha256 {
                            entry.files = prev.files;
                            entry.sha256 = prev.sha256;
                            entry.changed_parameters = prev.changed_parameters;
                            entry.resumed = true;
                            entries.push(entry);
                            resumed += 1;
                            continue;
                        }
                    }
                }
            }
        }
        if folder.exists() {
            let _ = std::fs::remove_dir_all(&folder);
        }
        std::fs::create_dir_all(&folder).map_err(|e| {
            GlazeError::io(format!("cannot create '{}': {e}", folder.display()))
        })?;
        crate::graph::save_project(&project_path, &project)?;
        let mut files = vec![RecipeVariationFile {
            file: project_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("variation.glaze")
                .to_string(),
            sha256: crate::image_cache::sha256_file_hex(&project_path)?,
        }];
        if render {
            let ev = crate::eval::evaluate_auto(&project, Some(entry.resolution as usize))?;
            let selected: Vec<&str> = crate::eval::MAP_KEYS.to_vec();
            let manifest = crate::export::export_map_set_selected(
                &ev.material,
                &project.name,
                project.seed,
                &folder,
                8,
                crate::export::NormalConvention::OpenGl,
                &selected,
                true,
            )?;
            for m in &manifest.files {
                let p = folder.join(&m.file);
                files.push(RecipeVariationFile {
                    file: m.file.clone(),
                    sha256: crate::image_cache::sha256_file_hex(&p)?,
                });
            }
            let tiled = folder.join(&manifest.preview_tiled);
            if tiled.is_file() {
                files.push(RecipeVariationFile {
                    file: manifest.preview_tiled.clone(),
                    sha256: crate::image_cache::sha256_file_hex(&tiled)?,
                });
            }
            files.push(RecipeVariationFile {
                file: "manifest.json".to_string(),
                sha256: crate::image_cache::sha256_file_hex(&folder.join("manifest.json"))?,
            });
        }
        files.sort_by(|a, b| a.file.cmp(&b.file));
        entry.files = files;
        entry.sha256 = variation_combined_hash(&entry.files);
        entry.resumed = false;
        // variation.json stores paths relative to the output root so that reruns
        // with the same seed and count are byte-identical even in another folder.
        let mut stored_entry = entry.clone();
        stored_entry.output = format!("variation-{:02}", index + 1);
        stored_entry.project = format!(
            "variation-{:02}/{}",
            index + 1,
            project_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("variation.glaze")
        );
        let text = serde_json::to_string_pretty(&stored_entry)
            .map_err(|e| GlazeError::validation(format!("cannot serialize variation: {e}")))?;
        std::fs::write(&report_path, format!("{text}\n")).map_err(|e| {
            GlazeError::io(format!(
                "cannot write variation report '{}': {e}",
                report_path.display()
            ))
        })?;
        entries.push(entry);
        generated += 1;
    }
    let report = RecipeVariationsReport {
        recipe: spec.id.clone(),
        name: spec.name.clone(),
        count,
        seed,
        out: out_dir.display().to_string(),
        render,
        entries,
        generated_count: generated,
        resumed_count: resumed,
        total_wall_seconds: (started.elapsed().as_secs_f64() * 1000.0).round() / 1000.0,
    };
    let text = serde_json::to_string_pretty(&report)
        .map_err(|e| GlazeError::validation(format!("cannot serialize variations report: {e}")))?;
    std::fs::write(out_dir.join("variations.json"), format!("{text}\n")).map_err(|e| {
        GlazeError::io(format!(
            "cannot write variations report '{}': {e}",
            out_dir.join("variations.json").display()
        ))
    })?;
    Ok(report)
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
