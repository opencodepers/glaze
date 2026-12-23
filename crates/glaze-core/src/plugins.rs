//! Declarative, JSON-only plugins and deterministic template expansion.
//!
//! A plugin is plain data. It may only compose built-in nodes and evaluate a small
//! arithmetic expression language over its declared parameters. No native code is
//! loaded or executed.

use crate::error::{GlazeError, Result};
use crate::graph::{Connection, Node, Project, CURRENT_VERSION};
use crate::nodes::{
    node_spec, validate_param_json, DataType, NodeCategory, NodeSpec, ParamInfo, ParamKind, Params,
    PortInfo,
};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};

pub const PLUGIN_FORMAT: &str = "glaze-plugin";
pub const PLUGIN_VERSION: u32 = 1;

/// One port declared by a plugin node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginPort {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
    #[serde(default)]
    pub optional: bool,
    #[serde(default)]
    pub doc: String,
}

/// One typed parameter declared by a plugin node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginParam {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    pub default: Json,
    #[serde(default)]
    pub variants: Option<Vec<String>>,
    #[serde(default)]
    pub doc: String,
}

/// One built-in node inside a plugin template graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginGraphNode {
    pub id: String,
    #[serde(rename = "type")]
    pub node_type: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub params: BTreeMap<String, Json>,
    #[serde(default)]
    pub position: Option<[f32; 2]>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginGraphConnection {
    pub from_node: String,
    pub from_port: String,
    pub to_node: String,
    pub to_port: String,
}

/// Bind one plugin input to an input port of a template graph node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginInputBinding {
    pub input: String,
    pub node: String,
    pub port: String,
}

/// Publish one output port of a template graph node as a plugin output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginOutput {
    pub name: String,
    pub node: String,
    pub port: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginGraph {
    pub nodes: Vec<PluginGraphNode>,
    #[serde(default)]
    pub connections: Vec<PluginGraphConnection>,
    #[serde(default)]
    pub inputs: Vec<PluginInputBinding>,
    pub outputs: Vec<PluginOutput>,
}

/// One plugin node definition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginNodeSpec {
    pub id: String,
    pub display_name: String,
    pub category: String,
    pub description: String,
    #[serde(default)]
    pub inputs: Vec<PluginPort>,
    #[serde(default)]
    pub params: Vec<PluginParam>,
    pub graph: PluginGraph,
}

/// Top-level plugin spec file (`*.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginSpec {
    pub format: String,
    pub version: u32,
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub nodes: Vec<PluginNodeSpec>,
}

/// A validated plugin node, ready for lookup and expansion.
#[derive(Debug, Clone)]
pub struct PluginNode {
    pub plugin_id: String,
    pub id: String,
    pub display_name: String,
    pub category: NodeCategory,
    pub description: String,
    pub inputs: Vec<PluginPort>,
    pub params: Vec<PluginParam>,
    pub graph: PluginGraph,
}

/// Information about an installed, valid plugin.
#[derive(Debug, Clone)]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub source: PathBuf,
    pub node_ids: Vec<String>,
}

/// A rejected plugin file or node with a human-readable reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginIssue {
    pub path: String,
    pub message: String,
}

/// Result of loading a plugins directory.
#[derive(Debug, Clone, Default)]
pub struct PluginRegistry {
    pub plugins: Vec<PluginInfo>,
    pub nodes: Vec<PluginNode>,
    pub issues: Vec<PluginIssue>,
}

impl PluginRegistry {
    pub fn empty() -> Self {
        Self::default()
    }

    pub fn node(&self, id: &str) -> Option<&PluginNode> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn is_plugin_node(&self, id: &str) -> bool {
        self.node(id).is_some()
    }

    /// Load every `*.json` file in a directory in deterministic filename order.
    /// A bad file is recorded in `issues` and skipped; loading never panics or fails.
    pub fn load_dir(dir: &Path) -> Self {
        let mut registry = PluginRegistry::empty();
        let entries = match std::fs::read_dir(dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return registry,
            Err(e) => {
                registry.issues.push(PluginIssue {
                    path: dir.display().to_string(),
                    message: format!("cannot read plugins directory: {e}"),
                });
                return registry;
            }
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("json"))
            .collect();
        files.sort();
        for file in files {
            match load_spec_file(&file) {
                Ok(spec) => registry.add_spec(spec, &file),
                Err(err) => registry.issues.push(PluginIssue {
                    path: file.display().to_string(),
                    message: err,
                }),
            }
        }
        registry
    }

    fn add_spec(&mut self, spec: PluginSpec, source: &Path) {
        let mut errors = Vec::new();
        if self.plugins.iter().any(|p| p.id == spec.id) {
            errors.push(format!("plugin id '{}' is already installed", spec.id));
        }
        for node in &spec.nodes {
            if self.node(&node.id).is_some() {
                errors.push(format!(
                    "node id '{}' is already supplied by another plugin",
                    node.id
                ));
            }
        }
        errors.extend(semantic_errors(&spec));
        if !errors.is_empty() {
            self.issues.push(PluginIssue {
                path: source.display().to_string(),
                message: errors.join("; "),
            });
            return;
        }
        let mut node_ids = Vec::new();
        for raw in &spec.nodes {
            node_ids.push(raw.id.clone());
            self.nodes.push(compile_node(&spec, raw));
        }
        self.plugins.push(PluginInfo {
            id: spec.id.clone(),
            name: if spec.name.is_empty() {
                spec.id.clone()
            } else {
                spec.name.clone()
            },
            description: spec.description.clone(),
            source: source.to_path_buf(),
            node_ids,
        });
    }
}

/// Load and validate one plugin spec file. Unknown fields, wrong types, bad
/// expressions and unsafe graph structures are all rejected with clear messages.
pub fn validate_plugin_file(path: &Path) -> std::result::Result<PluginSpec, String> {
    let spec = load_spec_file(path)?;
    let errors = semantic_errors(&spec);
    if errors.is_empty() {
        Ok(spec)
    } else {
        Err(errors.join("; "))
    }
}

fn load_spec_file(path: &Path) -> std::result::Result<PluginSpec, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read '{}': {e}", path.display()))?;
    let json: Json = serde_json::from_str(&text)
        .map_err(|e| format!("invalid JSON in '{}': {e}", path.display()))?;
    let obj = json
        .as_object()
        .ok_or_else(|| "plugin spec must be a JSON object".to_string())?;
    for key in obj.keys() {
        if !["format", "version", "id", "name", "description", "nodes"].contains(&key.as_str()) {
            return Err(format!("unknown spec field '{key}'"));
        }
    }
    serde_json::from_value::<PluginSpec>(json).map_err(|e| format!("invalid plugin spec: {e}"))
}

fn compile_node(spec: &PluginSpec, raw: &PluginNodeSpec) -> PluginNode {
    PluginNode {
        plugin_id: spec.id.clone(),
        id: raw.id.clone(),
        display_name: raw.display_name.clone(),
        category: NodeCategory::parse(&raw.category).unwrap_or(NodeCategory::Operation),
        description: raw.description.clone(),
        inputs: raw.inputs.clone(),
        params: raw.params.clone(),
        graph: raw.graph.clone(),
    }
}

fn valid_ident(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        && s.chars()
            .next()
            .map(|c| c.is_ascii_alphabetic() || c == '_')
            .unwrap_or(false)
}

fn parse_port_type(s: &str) -> Option<DataType> {
    match s {
        "gray" => Some(DataType::Gray),
        "color" => Some(DataType::Color),
        _ => None,
    }
}

fn semantic_errors(spec: &PluginSpec) -> Vec<String> {
    let mut errors = Vec::new();
    let mut push = |e: String| errors.push(e);
    if spec.format != PLUGIN_FORMAT {
        push(format!(
            "format must be '{PLUGIN_FORMAT}', got '{}'",
            spec.format
        ));
    }
    if spec.version != PLUGIN_VERSION {
        push(format!(
            "unsupported plugin version {}; this build supports version {PLUGIN_VERSION}",
            spec.version
        ));
    }
    if !valid_ident(&spec.id) {
        push(format!(
            "plugin id '{}' must start with a letter or underscore and use letters, digits, '_' or '-' (max 64 chars)",
            spec.id
        ));
    }
    if spec.nodes.is_empty() {
        push("plugin must define at least one node".to_string());
    }
    let mut seen_nodes = BTreeSet::new();
    for raw in &spec.nodes {
        let subject = format!("node '{}'", raw.id);
        if !valid_ident(&raw.id) {
            push(format!("{subject}: invalid node id (letters, digits, '_' or '-', starting with a letter or '_')"));
        }
        if raw.id == "group" {
            push(format!("{subject}: 'group' is reserved for node groups"));
        }
        if node_spec(&raw.id).is_some() {
            push(format!(
                "{subject}: cannot shadow built-in node id '{}'",
                raw.id
            ));
        }
        if !seen_nodes.insert(raw.id.clone()) {
            push(format!("{subject}: duplicate node id in plugin"));
        }
        if raw.display_name.trim().is_empty() {
            push(format!("{subject}: display_name must not be empty"));
        }
        if raw.description.trim().is_empty() {
            push(format!("{subject}: description must not be empty"));
        }
        if NodeCategory::parse(&raw.category).is_none() {
            push(format!(
                "{subject}: unknown category '{}' (use generator, mask, filter, adjustment, operation, color, post or pbr)",
                raw.category
            ));
        }
        let mut seen_inputs = BTreeSet::new();
        for input in &raw.inputs {
            if !valid_ident(&input.name) {
                push(format!(
                    "{subject}: invalid input port name '{}'",
                    input.name
                ));
            }
            if !seen_inputs.insert(input.name.clone()) {
                push(format!("{subject}: duplicate input port '{}'", input.name));
            }
            if parse_port_type(&input.ty).is_none() {
                push(format!(
                    "{subject}: input '{}' has unknown type '{}' (use gray or color)",
                    input.name, input.ty
                ));
            }
        }
        let mut seen_params = BTreeSet::new();
        let mut param_env = BTreeMap::new();
        for param in &raw.params {
            if !valid_ident(&param.name) {
                push(format!(
                    "{subject}: invalid parameter name '{}'",
                    param.name
                ));
            }
            if !seen_params.insert(param.name.clone()) {
                push(format!("{subject}: duplicate parameter '{}'", param.name));
            }
            if let Err(e) = validate_declared_param(param, &subject) {
                push(e);
                continue;
            }
            let numeric = match param.ty.as_str() {
                "float" | "int" => param.default.as_f64().unwrap_or(0.0),
                "bool" => {
                    if param.default.as_bool() == Some(true) {
                        1.0
                    } else {
                        0.0
                    }
                }
                _ => f64::NAN,
            };
            param_env.insert(param.name.clone(), numeric);
        }
        let mut seen_graph_nodes = BTreeSet::new();
        let mut graph_specs: BTreeMap<String, &'static NodeSpec> = BTreeMap::new();
        if raw.graph.nodes.is_empty() {
            push(format!("{subject}: graph.nodes must not be empty"));
        }
        for gn in &raw.graph.nodes {
            let gsubject = format!("{subject} template node '{}'", gn.id);
            if !valid_ident(&gn.id) {
                push(format!("{gsubject}: invalid template node id"));
            }
            if !seen_graph_nodes.insert(gn.id.clone()) {
                push(format!("{gsubject}: duplicate template node id"));
                continue;
            }
            let Some(bspec) = node_spec(&gn.node_type) else {
                push(format!(
                    "{gsubject}: unknown built-in node type '{}' (plugin graphs may only use built-in nodes)",
                    gn.node_type
                ));
                continue;
            };
            if crate::nodes::is_material_node_type(&gn.node_type)
                || gn.node_type.starts_with("pbr_")
                || gn.node_type == "map_splitter"
            {
                push(format!(
                    "{gsubject}: terminal material and output marker nodes are not allowed inside a plugin"
                ));
            }
            graph_specs.insert(gn.id.clone(), bspec);
            // Validate every parameter value. `{"expr":"..."}` is checked and evaluated
            // with default values so range/type errors are caught at load time.
            for (pname, pval) in &gn.params {
                let Some(pp) = bspec.param(pname) else {
                    let valid = bspec
                        .params
                        .iter()
                        .map(|p| p.name)
                        .collect::<Vec<_>>()
                        .join(", ");
                    push(format!(
                        "{gsubject}: unknown parameter '{pname}'. Valid parameters: {}",
                        if valid.is_empty() { "(none)" } else { &valid }
                    ));
                    continue;
                };
                let value = match expression_source(pval) {
                    Ok(Some(expr)) => {
                        if !matches!(pp.kind, ParamKind::Float { .. } | ParamKind::Int { .. }) {
                            push(format!(
                                "{gsubject}: expression for parameter '{pname}' is only allowed on numeric parameters"
                            ));
                            continue;
                        }
                        match eval_expression(expr, &param_env) {
                            Ok(v) => {
                                if matches!(pp.kind, ParamKind::Int { .. }) {
                                    if !v.is_finite() || (v - v.round()).abs() > 1e-6 {
                                        push(format!(
                                            "{gsubject}: expression for integer parameter '{pname}' evaluated to {v}"
                                        ));
                                        continue;
                                    }
                                    Json::from(v.round() as i64)
                                } else {
                                    if !v.is_finite() {
                                        push(format!(
                                            "{gsubject}: expression for '{pname}' is not finite"
                                        ));
                                        continue;
                                    }
                                    Json::from(v)
                                }
                            }
                            Err(e) => {
                                push(format!("{gsubject}: parameter '{pname}' expression: {e}"));
                                continue;
                            }
                        }
                    }
                    Ok(None) => {
                        if matches!(pp.kind, ParamKind::Int { .. }) {
                            // JSON numbers are fine for ints, but make sure fractions are caught below.
                        }
                        pval.clone()
                    }
                    Err(e) => {
                        push(format!("{gsubject}: parameter '{pname}': {e}"));
                        continue;
                    }
                };
                if let Err(e) = validate_param_json(&pp.kind, pname, &value) {
                    push(format!("{gsubject}: {e}"));
                }
            }
            let concrete: BTreeMap<String, Json> = gn
                .params
                .iter()
                .filter_map(|(k, v)| {
                    if matches!(expression_source(v), Ok(Some(_))) {
                        None
                    } else {
                        Some((k.clone(), v.clone()))
                    }
                })
                .collect();
            if concrete.len() == bspec.params.len() {
                if let Err(e) = Params::compile(bspec, &gn.id, &concrete) {
                    if !e.message.contains("is outside") && !e.message.contains("must be") {
                        push(format!("{gsubject}: {}", e.message));
                    }
                }
            }
        }
        // Template connections.
        for c in &raw.graph.connections {
            let cs = format!(
                "{subject} connection {}:{} -> {}:{}",
                c.from_node, c.from_port, c.to_node, c.to_port
            );
            let Some(fs) = graph_specs.get(&c.from_node) else {
                push(format!(
                    "{cs}: unknown source template node '{}'",
                    c.from_node
                ));
                continue;
            };
            let Some(ts) = graph_specs.get(&c.to_node) else {
                push(format!(
                    "{cs}: unknown target template node '{}'",
                    c.to_node
                ));
                continue;
            };
            let Some(op) = fs.output(&c.from_port) else {
                push(format!(
                    "{cs}: node type '{}' has no output '{}'",
                    fs.id, c.from_port
                ));
                continue;
            };
            let Some(ip) = ts.input(&c.to_port) else {
                push(format!(
                    "{cs}: node type '{}' has no input '{}'",
                    ts.id, c.to_port
                ));
                continue;
            };
            if op.ty == DataType::Color && ip.ty == DataType::Gray {
                push(format!("{cs}: color output cannot connect to gray input"));
            }
        }
        if has_cycle(&raw.graph.nodes, &raw.graph.connections) {
            push(format!("{subject}: template graph contains a cycle"));
        }
        // Input bindings.
        let mut bound_inputs = BTreeSet::new();
        let mut bound_targets = BTreeSet::new();
        for binding in &raw.graph.inputs {
            let bs = format!("{subject} input binding '{}'", binding.input);
            let Some(pport) = raw.inputs.iter().find(|p| p.name == binding.input) else {
                push(format!("{bs}: no plugin input named '{}'", binding.input));
                continue;
            };
            if !bound_inputs.insert(binding.input.clone()) {
                push(format!("{bs}: input is bound more than once"));
            }
            let Some(ts) = graph_specs.get(&binding.node) else {
                push(format!("{bs}: unknown template node '{}'", binding.node));
                continue;
            };
            let Some(tport) = ts.input(&binding.port) else {
                push(format!(
                    "{bs}: node type '{}' has no input '{}'",
                    ts.id, binding.port
                ));
                continue;
            };
            if bound_targets.contains(&(binding.node.clone(), binding.port.clone())) {
                push(format!(
                    "{bs}: target {}:{} is bound more than once",
                    binding.node, binding.port
                ));
            }
            let pty = parse_port_type(&pport.ty);
            if let Some(pty) = pty {
                if pty == DataType::Color && tport.ty == DataType::Gray {
                    push(format!(
                        "{bs}: color input cannot bind to gray input '{}:{}'",
                        ts.id, binding.port
                    ));
                }
            }
            if raw
                .graph
                .connections
                .iter()
                .any(|c| c.to_node == binding.node && c.to_port == binding.port)
            {
                push(format!(
                    "{bs}: target {}:{} already has an internal connection",
                    binding.node, binding.port
                ));
            }
            if pport.optional && !tport.optional {
                push(format!(
                    "{bs}: optional plugin input cannot bind to required template input {}:{}",
                    ts.id, binding.port
                ));
            }
            bound_targets.insert((binding.node.clone(), binding.port.clone()));
        }
        for pport in &raw.inputs {
            if !bound_inputs.contains(&pport.name) {
                push(format!(
                    "{subject}: input '{}' has no binding in graph.inputs",
                    pport.name
                ));
            }
        }
        // Required template inputs must be connected internally or bound to an input.
        for c in &raw.graph.connections {
            if c.to_node == c.from_node {
                // self-loop already caught by cycle check, still a clear error.
                push(format!(
                    "{subject}: template node '{}' cannot connect to itself",
                    c.to_node
                ));
            }
        }
        for gn in &raw.graph.nodes {
            if let Some(bspec) = graph_specs.get(&gn.id) {
                for ip in bspec.inputs {
                    if ip.optional {
                        continue;
                    }
                    let connected = raw
                        .graph
                        .connections
                        .iter()
                        .any(|c| c.to_node == gn.id && c.to_port == ip.name);
                    let bound = bound_targets.contains(&(gn.id.clone(), ip.name.to_string()));
                    if !connected && !bound {
                        push(format!(
                            "{subject}: template input '{}:{}' is required but not connected or bound",
                            gn.id, ip.name
                        ));
                    }
                }
            }
        }
        // Outputs.
        let mut seen_outputs = BTreeSet::new();
        if raw.graph.outputs.is_empty() {
            push(format!("{subject}: graph.outputs must not be empty"));
        }
        for out in &raw.graph.outputs {
            let os = format!("{subject} output '{}'", out.name);
            if !valid_ident(&out.name) {
                push(format!("{os}: invalid output port name"));
            }
            if !seen_outputs.insert(out.name.clone()) {
                push(format!("{os}: duplicate output port name"));
            }
            let Some(ss) = graph_specs.get(&out.node) else {
                push(format!("{os}: unknown template node '{}'", out.node));
                continue;
            };
            let Some(port) = ss.output(&out.port) else {
                push(format!(
                    "{os}: node type '{}' has no output '{}'",
                    ss.id, out.port
                ));
                continue;
            };
            if port.ty == DataType::Gray {
                // A gray output may be exposed as gray only; color output can be exposed as either.
            }
        }
    }
    errors
}

fn validate_declared_param(param: &PluginParam, subject: &str) -> std::result::Result<(), String> {
    match param.ty.as_str() {
        "float" => {
            let (Some(min), Some(max)) = (param.min, param.max) else {
                return Err(format!(
                    "{subject}: float parameter '{}' needs min and max",
                    param.name
                ));
            };
            if !min.is_finite() || !max.is_finite() || min > max {
                return Err(format!(
                    "{subject}: float parameter '{}' has invalid range {min}..={max}",
                    param.name
                ));
            }
            let Some(def) = param.default.as_f64() else {
                return Err(format!(
                    "{subject}: float parameter '{}' needs a numeric default",
                    param.name
                ));
            };
            if !def.is_finite() || def < min - 1e-9 || def > max + 1e-9 {
                return Err(format!(
                    "{subject}: default {def} for '{}' is outside {min}..={max}",
                    param.name
                ));
            }
        }
        "int" => {
            let (Some(min), Some(max)) = (param.min, param.max) else {
                return Err(format!(
                    "{subject}: int parameter '{}' needs min and max",
                    param.name
                ));
            };
            if !min.is_finite()
                || !max.is_finite()
                || min > max
                || min.fract() != 0.0
                || max.fract() != 0.0
            {
                return Err(format!(
                    "{subject}: int parameter '{}' needs integer min and max, got {min}..={max}",
                    param.name
                ));
            }
            let Some(def) = param.default.as_i64() else {
                return Err(format!(
                    "{subject}: int parameter '{}' needs an integer default",
                    param.name
                ));
            };
            if (def as f64) < min || (def as f64) > max {
                return Err(format!(
                    "{subject}: default {def} for '{}' is outside {min}..={max}",
                    param.name
                ));
            }
        }
        "bool" => {
            if param.default.as_bool().is_none() {
                return Err(format!(
                    "{subject}: bool parameter '{}' needs a true/false default",
                    param.name
                ));
            }
        }
        "enum" => {
            let Some(variants) = &param.variants else {
                return Err(format!(
                    "{subject}: enum parameter '{}' needs a variants list",
                    param.name
                ));
            };
            if variants.is_empty() {
                return Err(format!(
                    "{subject}: enum parameter '{}' has no variants",
                    param.name
                ));
            }
            let Some(def) = param.default.as_str() else {
                return Err(format!(
                    "{subject}: enum parameter '{}' needs a string default",
                    param.name
                ));
            };
            if !variants.iter().any(|v| v == def) {
                return Err(format!(
                    "{subject}: default '{def}' for '{}' is not one of {}",
                    param.name,
                    variants.join(", ")
                ));
            }
        }
        other => {
            return Err(format!(
                "{subject}: parameter '{}' has unsupported type '{other}' (use float, int, bool or enum)",
                param.name
            ));
        }
    }
    Ok(())
}

fn has_cycle(nodes: &[PluginGraphNode], connections: &[PluginGraphConnection]) -> bool {
    let mut indeg: BTreeMap<&str, usize> = nodes.iter().map(|n| (n.id.as_str(), 0)).collect();
    let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for c in connections {
        if indeg.contains_key(c.from_node.as_str()) && indeg.contains_key(c.to_node.as_str()) {
            adj.entry(c.from_node.as_str())
                .or_default()
                .push(c.to_node.as_str());
            *indeg.get_mut(c.to_node.as_str()).unwrap() += 1;
        }
    }
    let mut q: Vec<&str> = indeg
        .iter()
        .filter(|(_, &d)| d == 0)
        .map(|(k, _)| *k)
        .collect();
    let mut seen = 0;
    while let Some(n) = q.pop() {
        seen += 1;
        for m in adj.get(n).into_iter().flatten() {
            let d = indeg.get_mut(m).unwrap();
            *d -= 1;
            if *d == 0 {
                q.push(m);
            }
        }
    }
    seen != nodes.len()
}

// ---------------------------------------------------------------------------
// Expression language
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Expr {
    Num(f64),
    Var(String),
    Neg(Box<Expr>),
    Bin(char, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

fn expression_source(value: &Json) -> std::result::Result<Option<&str>, String> {
    match value {
        Json::Object(obj) => {
            if obj.len() != 1 || !obj.contains_key("expr") {
                return Err("object parameter values must have exactly one key: 'expr'".to_string());
            }
            match obj.get("expr") {
                Some(Json::String(s)) => Ok(Some(s)),
                _ => Err("'expr' must be a string".to_string()),
            }
        }
        _ => Ok(None),
    }
}

fn eval_expression(source: &str, env: &BTreeMap<String, f64>) -> std::result::Result<f64, String> {
    let mut p = ExprParser {
        chars: source.chars().collect(),
        pos: 0,
    };
    let expr = p
        .parse_expr()
        .map_err(|e| format!("{e} in expression '{source}'"))?;
    p.skip_ws();
    if p.pos != p.chars.len() {
        return Err(format!(
            "unexpected trailing input in expression '{source}'"
        ));
    }
    eval_expr(&expr, env).map_err(|e| format!("{e} in expression '{source}'"))
}

struct ExprParser {
    chars: Vec<char>,
    pos: usize,
}

impl ExprParser {
    fn skip_ws(&mut self) {
        while self.pos < self.chars.len() && self.chars[self.pos].is_whitespace() {
            self.pos += 1;
        }
    }
    fn peek(&mut self) -> Option<char> {
        self.skip_ws();
        self.chars.get(self.pos).copied()
    }
    fn parse_expr(&mut self) -> std::result::Result<Expr, String> {
        let mut lhs = self.parse_term()?;
        while let Some(op @ ('+' | '-')) = self.peek() {
            self.pos += 1;
            let rhs = self.parse_term()?;
            lhs = Expr::Bin(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }
    fn parse_term(&mut self) -> std::result::Result<Expr, String> {
        let mut lhs = self.parse_unary()?;
        while let Some(op @ ('*' | '/' | '%')) = self.peek() {
            self.pos += 1;
            let rhs = self.parse_unary()?;
            lhs = Expr::Bin(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }
    fn parse_unary(&mut self) -> std::result::Result<Expr, String> {
        if self.peek() == Some('-') {
            self.pos += 1;
            return Ok(Expr::Neg(Box::new(self.parse_unary()?)));
        }
        if self.peek() == Some('+') {
            self.pos += 1;
            return self.parse_unary();
        }
        self.parse_primary()
    }
    fn parse_primary(&mut self) -> std::result::Result<Expr, String> {
        let Some(c) = self.peek() else {
            return Err("expected value".to_string());
        };
        if c == '(' {
            self.pos += 1;
            let e = self.parse_expr()?;
            if self.peek() != Some(')') {
                return Err("missing ')'".to_string());
            }
            self.pos += 1;
            return Ok(e);
        }
        if c.is_ascii_digit() || c == '.' {
            let start = self.pos;
            while let Some(ch) = self.chars.get(self.pos).copied() {
                if ch.is_ascii_digit() || ch == '.' {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            let text: String = self.chars[start..self.pos].iter().collect();
            let n: f64 = text
                .parse()
                .map_err(|_| format!("invalid number '{text}'"))?;
            return Ok(Expr::Num(n));
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let start = self.pos;
            while let Some(ch) = self.chars.get(self.pos).copied() {
                if ch.is_ascii_alphanumeric() || ch == '_' {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            let name: String = self.chars[start..self.pos].iter().collect();
            if self.peek() == Some('(') {
                self.pos += 1;
                let mut args = Vec::new();
                if self.peek() != Some(')') {
                    loop {
                        args.push(self.parse_expr()?);
                        match self.peek() {
                            Some(',') => {
                                self.pos += 1;
                            }
                            Some(')') => break,
                            _ => return Err(format!("missing ',' or ')' in call to '{name}'")),
                        }
                    }
                }
                if self.peek() != Some(')') {
                    return Err(format!("missing ')' in call to '{name}'"));
                }
                self.pos += 1;
                if ![
                    "min", "max", "clamp", "abs", "floor", "ceil", "round", "sin", "cos", "sqrt",
                    "pow",
                ]
                .contains(&name.as_str())
                {
                    return Err(format!("unknown function '{name}'"));
                }
                return Ok(Expr::Call(name, args));
            }
            return Ok(Expr::Var(name));
        }
        Err(format!("unexpected character '{c}'"))
    }
}

fn eval_expr(expr: &Expr, env: &BTreeMap<String, f64>) -> std::result::Result<f64, String> {
    let value = match expr {
        Expr::Num(n) => *n,
        Expr::Var(name) => *env
            .get(name)
            .ok_or_else(|| format!("unknown parameter '{name}' in expression (only float, int and bool parameters can be used)"))?,
        Expr::Neg(e) => -eval_expr(e, env)?,
        Expr::Bin(op, a, b) => {
            let (a, b) = (eval_expr(a, env)?, eval_expr(b, env)?);
            match op {
                '+' => a + b,
                '-' => a - b,
                '*' => a * b,
                '/' => {
                    if b == 0.0 {
                        return Err("division by zero".to_string());
                    }
                    a / b
                }
                '%' => {
                    if b == 0.0 {
                        return Err("modulo by zero".to_string());
                    }
                    a % b
                }
                _ => unreachable!(),
            }
        }
        Expr::Call(name, args) => {
            let vals: Vec<f64> = args
                .iter()
                .map(|a| eval_expr(a, env))
                .collect::<std::result::Result<_, _>>()?;
            let need = |n: usize| -> std::result::Result<(), String> {
                if vals.len() == n {
                    Ok(())
                } else {
                    Err(format!("function '{name}' expects {n} argument(s)"))
                }
            };
            match name.as_str() {
                "min" => {
                    need(2)?;
                    vals[0].min(vals[1])
                }
                "max" => {
                    need(2)?;
                    vals[0].max(vals[1])
                }
                "clamp" => {
                    need(3)?;
                    vals[0].clamp(vals[1], vals[2])
                }
                "pow" => {
                    need(2)?;
                    vals[0].powf(vals[1])
                }
                "abs" => {
                    need(1)?;
                    vals[0].abs()
                }
                "floor" => {
                    need(1)?;
                    vals[0].floor()
                }
                "ceil" => {
                    need(1)?;
                    vals[0].ceil()
                }
                "round" => {
                    need(1)?;
                    vals[0].round()
                }
                "sin" => {
                    need(1)?;
                    vals[0].sin()
                }
                "cos" => {
                    need(1)?;
                    vals[0].cos()
                }
                "sqrt" => {
                    need(1)?;
                    if vals[0] < 0.0 {
                        return Err("sqrt of a negative value".to_string());
                    }
                    vals[0].sqrt()
                }
                _ => return Err(format!("unknown function '{name}'")),
            }
        }
    };
    if !value.is_finite() {
        return Err("expression result is not finite".to_string());
    }
    Ok(value)
}

// ---------------------------------------------------------------------------
// Node lookup and parameter resolution
// ---------------------------------------------------------------------------

/// A dynamic lookup over built-in and plugin node types.
#[derive(Debug, Clone, Copy)]
pub enum NodeLookup<'a> {
    Builtin(&'static NodeSpec),
    Plugin(&'a PluginNode),
}

impl<'a> NodeLookup<'a> {
    pub fn get(reg: &'a PluginRegistry, node_type: &str) -> Option<Self> {
        if let Some(spec) = node_spec(node_type) {
            return Some(NodeLookup::Builtin(spec));
        }
        reg.node(node_type).map(NodeLookup::Plugin)
    }

    pub fn id(&self) -> &str {
        match self {
            NodeLookup::Builtin(s) => s.id,
            NodeLookup::Plugin(p) => &p.id,
        }
    }

    pub fn category(&self) -> NodeCategory {
        match self {
            NodeLookup::Builtin(s) => s.category,
            NodeLookup::Plugin(p) => p.category,
        }
    }

    pub fn doc(&self) -> &str {
        match self {
            NodeLookup::Builtin(s) => s.doc,
            NodeLookup::Plugin(p) => &p.description,
        }
    }

    pub fn display_name(&self) -> &str {
        match self {
            NodeLookup::Builtin(s) => s.id,
            NodeLookup::Plugin(p) => &p.display_name,
        }
    }

    pub fn is_plugin(&self) -> bool {
        matches!(self, NodeLookup::Plugin(_))
    }

    pub fn inputs(&self) -> Vec<PortInfo> {
        match self {
            NodeLookup::Builtin(s) => s.input_infos(),
            NodeLookup::Plugin(p) => p
                .inputs
                .iter()
                .map(|i| PortInfo {
                    name: i.name.clone(),
                    ty: parse_port_type(&i.ty).unwrap_or(DataType::Gray),
                    optional: i.optional,
                    doc: i.doc.clone(),
                })
                .collect(),
        }
    }

    pub fn outputs(&self) -> Vec<PortInfo> {
        match self {
            NodeLookup::Builtin(s) => s.output_infos(),
            NodeLookup::Plugin(p) => p
                .graph
                .outputs
                .iter()
                .map(|o| {
                    let ty = p
                        .graph
                        .nodes
                        .iter()
                        .find(|n| n.id == o.node)
                        .and_then(|gn| node_spec(&gn.node_type))
                        .and_then(|s| s.output(&o.port))
                        .map(|port| port.ty)
                        .unwrap_or(DataType::Gray);
                    PortInfo {
                        name: o.name.clone(),
                        ty,
                        optional: false,
                        doc: {
                            let node = &o.node;
                            let port = &o.port;
                            format!("Output from template node '{node}:{port}'.")
                        },
                    }
                })
                .collect(),
        }
    }

    pub fn input(&self, name: &str) -> Option<PortInfo> {
        self.inputs().into_iter().find(|p| p.name == name)
    }

    pub fn output(&self, name: &str) -> Option<PortInfo> {
        self.outputs().into_iter().find(|p| p.name == name)
    }

    pub fn params(&self) -> Vec<ParamInfo> {
        match self {
            NodeLookup::Builtin(s) => s.param_infos(),
            NodeLookup::Plugin(p) => p
                .params
                .iter()
                .map(|param| ParamInfo {
                    name: param.name.clone(),
                    type_name: param.ty.clone(),
                    default: param.default.clone(),
                    min: param.min,
                    max: param.max,
                    variants: param.variants.clone().unwrap_or_default(),
                    doc: param.doc.clone(),
                })
                .collect(),
        }
    }

    pub fn validate_params(&self, node_id: &str, raw: &BTreeMap<String, Json>) -> Result<()> {
        match self {
            NodeLookup::Builtin(spec) => Params::compile(spec, node_id, raw).map(|_| ()),
            NodeLookup::Plugin(p) => {
                resolve_plugin_params(p, node_id, raw)?;
                Ok(())
            }
        }
    }

    /// Validate one value for one named parameter of this node type (used for
    /// group parameter overrides).
    pub fn validate_param_value(&self, param: &str, value: &Json) -> Result<()> {
        match self {
            NodeLookup::Builtin(spec) => {
                let Some(p) = spec.param(param) else {
                    return Err(GlazeError::validation(format!(
                        "node type '{}' has no parameter '{param}'",
                        spec.id
                    )));
                };
                validate_param_json(&p.kind, param, value)
            }
            NodeLookup::Plugin(p) => {
                let Some(spec) = p.params.iter().find(|p| p.name == param) else {
                    return Err(GlazeError::validation(format!(
                        "node type '{}' has no parameter '{param}'",
                        p.id
                    )));
                };
                validate_declared_param(spec, &format!("plugin node '{}'", p.id))
                    .map_err(GlazeError::validation)?;
                validate_plugin_param_value(spec, value)
            }
        }
    }
}

fn validate_plugin_param_value(param: &PluginParam, value: &Json) -> Result<()> {
    let name = &param.name;
    match param.ty.as_str() {
        "float" => {
            let Some(n) = value.as_f64() else {
                return Err(GlazeError::validation(format!(
                    "parameter '{name}' must be a number"
                )));
            };
            if !n.is_finite() {
                return Err(GlazeError::validation(format!(
                    "parameter '{name}' must be finite"
                )));
            }
            let (min, max) = (param.min.unwrap_or(-1e9), param.max.unwrap_or(1e9));
            if n < min - 1e-9 || n > max + 1e-9 {
                return Err(GlazeError::validation(format!(
                    "parameter '{name}' = {n} is outside the allowed range {min}..={max}"
                )));
            }
            Ok(())
        }
        "int" => {
            let Some(n) = value.as_i64() else {
                return Err(GlazeError::validation(format!(
                    "parameter '{name}' must be an integer"
                )));
            };
            let (min, max) = (
                param.min.map(|v| v as i64).unwrap_or(i64::MIN),
                param.max.map(|v| v as i64).unwrap_or(i64::MAX),
            );
            if n < min || n > max {
                return Err(GlazeError::validation(format!(
                    "parameter '{name}' = {n} is outside the allowed range {min}..={max}"
                )));
            }
            Ok(())
        }
        "bool" => {
            if value.as_bool().is_some() {
                Ok(())
            } else {
                Err(GlazeError::validation(format!(
                    "parameter '{name}' must be true or false"
                )))
            }
        }
        "enum" => {
            let Some(s) = value.as_str() else {
                return Err(GlazeError::validation(format!(
                    "parameter '{name}' must be one of: {}",
                    param.variants.clone().unwrap_or_default().join(", ")
                )));
            };
            let variants = param.variants.clone().unwrap_or_default();
            if variants.iter().any(|v| v == s) {
                Ok(())
            } else {
                Err(GlazeError::validation(format!(
                    "parameter '{name}' must be one of: {}",
                    variants.join(", ")
                )))
            }
        }
        _ => Err(GlazeError::validation(format!(
            "parameter '{name}' has an unsupported type"
        ))),
    }
}

fn resolve_plugin_params(
    plugin: &PluginNode,
    node_id: &str,
    raw: &BTreeMap<String, Json>,
) -> Result<BTreeMap<String, Json>> {
    let subject = format!("node '{node_id}' ({})", plugin.id);
    for key in raw.keys() {
        if !plugin.params.iter().any(|p| p.name == *key) {
            let valid = plugin
                .params
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            return Err(GlazeError::validation(format!(
                "unknown parameter '{key}'. Valid parameters: {}",
                if valid.is_empty() { "(none)" } else { &valid }
            ))
            .with_subject(subject));
        }
    }
    let mut values = BTreeMap::new();
    for param in &plugin.params {
        let value = raw
            .get(&param.name)
            .cloned()
            .unwrap_or_else(|| param.default.clone());
        validate_plugin_param_value(param, &value).map_err(|e| e.with_subject(subject.clone()))?;
        values.insert(param.name.clone(), value);
    }
    Ok(values)
}

fn numeric_env(p: &PluginNode, resolved: &BTreeMap<String, Json>) -> BTreeMap<String, f64> {
    let mut env = BTreeMap::new();
    for param in &p.params {
        let v = match param.ty.as_str() {
            "float" | "int" => resolved
                .get(&param.name)
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0),
            "bool" => {
                if resolved
                    .get(&param.name)
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
                {
                    1.0
                } else {
                    0.0
                }
            }
            _ => continue,
        };
        env.insert(param.name.clone(), v);
    }
    env
}

// ---------------------------------------------------------------------------
// Active registry
// ---------------------------------------------------------------------------

static ACTIVE: OnceLock<RwLock<Arc<PluginRegistry>>> = OnceLock::new();

fn active_lock() -> &'static RwLock<Arc<PluginRegistry>> {
    ACTIVE.get_or_init(|| RwLock::new(Arc::new(PluginRegistry::empty())))
}

/// The registry used by default evaluation and validation.
pub fn active_registry() -> Arc<PluginRegistry> {
    active_lock().read().unwrap().clone()
}

/// Replace the active registry and return it.
pub fn set_active_registry(registry: PluginRegistry) -> Arc<PluginRegistry> {
    let arc = Arc::new(registry);
    *active_lock().write().unwrap() = arc.clone();
    arc
}

/// Default plugins folder: `GLAZE_PLUGINS_DIR`, or `plugins` next to the working directory.
pub fn default_plugins_dir() -> PathBuf {
    std::env::var_os("GLAZE_PLUGINS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("plugins"))
}

/// Load the active registry from the default plugins folder plus the plugin specs
/// of every enabled installed pack in the library. Pack specs are loaded after
/// folder-local specs; duplicate ids are reported as issues and skipped.
pub fn reload_active_plugins() -> Arc<PluginRegistry> {
    let library = std::env::var_os("GLAZE_LIBRARY_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(".glaze-library"));
    reload_active_plugins_for_library(&library)
}

/// Build a plugin registry from an explicit plugins folder plus the enabled pack
/// specs of a library folder, without changing the active registry.
pub fn load_registry_for_library(plugins_dir: &Path, library_dir: &Path) -> PluginRegistry {
    let mut registry = PluginRegistry::load_dir(plugins_dir);
    load_pack_specs(&mut registry, library_dir);
    registry
}

/// Load the active registry from the default plugins folder plus the enabled pack
/// specs of an explicit library folder.
pub fn reload_active_plugins_for_library(library_dir: &Path) -> Arc<PluginRegistry> {
    let registry = load_registry_for_library(&default_plugins_dir(), library_dir);
    set_active_registry(registry)
}

fn load_pack_specs(registry: &mut PluginRegistry, library_dir: &Path) {
    for path in crate::packs::enabled_pack_plugin_specs(library_dir) {
        match load_spec_file(&path) {
            Ok(spec) => registry.add_spec(spec, &path),
            Err(err) => registry.issues.push(PluginIssue {
                path: path.display().to_string(),
                message: err,
            }),
        }
    }
}

// ---------------------------------------------------------------------------
// Deterministic expansion
// ---------------------------------------------------------------------------

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn stable_id(prefix: &str, path: &str, orig: &str) -> String {
    format!(
        "{prefix}{:016x}",
        fnv1a(format!("{path}/{orig}").as_bytes())
    )
}

/// Expand every plugin node in a project into its declared built-in template graph.
/// Expansion is deterministic: ids and connections depend only on node ids and params.
pub fn expand_plugins(project: &Project, reg: &PluginRegistry) -> Result<Project> {
    let has_plugin = project
        .nodes
        .iter()
        .any(|n| reg.is_plugin_node(&n.node_type))
        || project
            .layers
            .iter()
            .any(|l| reg.is_plugin_node(&l.material));
    let mut out = project.clone();
    out.version = CURRENT_VERSION;
    out.groups.clear();
    if !has_plugin {
        return Ok(out);
    }
    let mut flat_nodes: Vec<Node> = Vec::new();
    let mut emitted_connections: Vec<Connection> = Vec::new();
    let mut output_map: BTreeMap<(String, String), (String, String)> = BTreeMap::new();
    let mut input_map: BTreeMap<(String, String), (String, String)> = BTreeMap::new();
    let mut incoming_to_plugin: BTreeMap<(String, String), Vec<(String, String)>> = BTreeMap::new();
    for c in &project.connections {
        if reg.is_plugin_node(
            project
                .node(&c.to_node)
                .map(|n| n.node_type.as_str())
                .unwrap_or(""),
        ) {
            incoming_to_plugin
                .entry((c.to_node.clone(), c.to_port.clone()))
                .or_default()
                .push((c.from_node.clone(), c.from_port.clone()));
        }
    }
    for node in &project.nodes {
        let Some(plugin) = reg.node(&node.node_type) else {
            flat_nodes.push(node.clone());
            continue;
        };
        let raw = resolve_plugin_params(plugin, &node.id, &node.params)?;
        let env = numeric_env(plugin, &raw);
        let mut local: BTreeMap<String, String> = BTreeMap::new();
        for gn in &plugin.graph.nodes {
            let flat_id = stable_id("p", &node.id, &gn.id);
            local.insert(gn.id.clone(), flat_id.clone());
            let bspec = node_spec(&gn.node_type).ok_or_else(|| {
                GlazeError::validation(format!(
                    "plugin '{}' references unknown built-in node '{}'",
                    plugin.id, gn.node_type
                ))
            })?;
            let mut params = BTreeMap::new();
            for (pname, pval) in &gn.params {
                let value = match expression_source(pval).map_err(GlazeError::validation)? {
                    Some(expr) => {
                        let v = eval_expression(expr, &env).map_err(|e| {
                            GlazeError::validation(format!(
                                "plugin node '{}' parameter '{pname}': {e}",
                                node.id
                            ))
                        })?;
                        let target = bspec.param(pname).ok_or_else(|| {
                            GlazeError::validation(format!(
                                "plugin template node '{}' has unknown parameter '{pname}'",
                                gn.id
                            ))
                        })?;
                        match target.kind {
                            ParamKind::Int { .. } => Json::from(v.round() as i64),
                            ParamKind::Float { .. } => Json::from(v),
                            _ => {
                                return Err(GlazeError::validation(format!(
                                    "plugin node '{}': expression is not allowed for non-numeric parameter '{pname}'",
                                    node.id
                                )))
                            }
                        }
                    }
                    None => pval.clone(),
                };
                params.insert(pname.clone(), value);
            }
            let mut inner = Node::new(flat_id, gn.node_type.clone());
            inner.name = gn.name.clone();
            inner.params = params;
            inner.position = gn.position;
            inner.group = None;
            // Validate the concrete parameters now for clear errors.
            NodeLookup::Builtin(bspec).validate_params(&inner.id, &inner.params)?;
            flat_nodes.push(inner);
        }
        for c in &plugin.graph.connections {
            let from = local.get(&c.from_node).ok_or_else(|| {
                GlazeError::validation(format!("plugin template source '{}' missing", c.from_node))
            })?;
            let to = local.get(&c.to_node).ok_or_else(|| {
                GlazeError::validation(format!("plugin template target '{}' missing", c.to_node))
            })?;
            emitted_connections.push(Connection::new(
                from.clone(),
                c.from_port.clone(),
                to.clone(),
                c.to_port.clone(),
            ));
        }
        for binding in &plugin.graph.inputs {
            let target = local.get(&binding.node).ok_or_else(|| {
                GlazeError::validation(format!(
                    "plugin template binding node '{}' missing",
                    binding.node
                ))
            })?;
            input_map.insert(
                (node.id.clone(), binding.input.clone()),
                (target.clone(), binding.port.clone()),
            );
            if let Some(sources) = incoming_to_plugin.get(&(node.id.clone(), binding.input.clone()))
            {
                for (from_node, from_port) in sources {
                    if let Some((mapped_node, mapped_port)) = output_map
                        .get(&(from_node.clone(), from_port.clone()))
                        .cloned()
                    {
                        emitted_connections.push(Connection::new(
                            mapped_node,
                            mapped_port,
                            target.clone(),
                            binding.port.clone(),
                        ));
                    } else {
                        emitted_connections.push(Connection::new(
                            from_node.clone(),
                            from_port.clone(),
                            target.clone(),
                            binding.port.clone(),
                        ));
                    }
                }
            }
        }
        for output in &plugin.graph.outputs {
            let source = local.get(&output.node).ok_or_else(|| {
                GlazeError::validation(format!(
                    "plugin template output node '{}' missing",
                    output.node
                ))
            })?;
            output_map.insert(
                (node.id.clone(), output.name.clone()),
                (source.clone(), output.port.clone()),
            );
        }
    }
    // Rebuild original connections, remapping plugin endpoints and dropping old plugin-to-X
    // connections that were already re-emitted through bindings.
    let mut rebuilt = Vec::new();
    for c in &project.connections {
        let from_is_plugin = reg.is_plugin_node(
            project
                .node(&c.from_node)
                .map(|n| n.node_type.as_str())
                .unwrap_or(""),
        );
        let to_is_plugin = reg.is_plugin_node(
            project
                .node(&c.to_node)
                .map(|n| n.node_type.as_str())
                .unwrap_or(""),
        );
        if to_is_plugin {
            continue;
        }
        let (from_node, from_port) = if from_is_plugin {
            output_map
                .get(&(c.from_node.clone(), c.from_port.clone()))
                .cloned()
                .ok_or_else(|| {
                    GlazeError::validation(format!(
                        "connection references unknown output '{}.{}' of plugin node '{}'",
                        c.from_node, c.from_port, c.from_node
                    ))
                })?
        } else {
            (c.from_node.clone(), c.from_port.clone())
        };
        rebuilt.push(Connection::new(
            from_node,
            from_port,
            c.to_node.clone(),
            c.to_port.clone(),
        ));
    }
    // Append the internal and binding connections emitted during expansion.
    for c in &emitted_connections {
        if !rebuilt.contains(c) {
            rebuilt.push(c.clone());
        }
    }
    out.nodes = flat_nodes;
    out.connections = rebuilt;
    out.layers = project
        .layers
        .iter()
        .map(|l| {
            let mut l = l.clone();
            if let Some(mask) = &mut l.mask {
                if let Some((n, p)) =
                    output_map.get(&(mask.from_node.clone(), mask.from_port.clone()))
                {
                    mask.from_node = n.clone();
                    mask.from_port = p.clone();
                }
            }
            l
        })
        .collect();
    let _ = &input_map;
    out.version = CURRENT_VERSION;
    Ok(out)
}
