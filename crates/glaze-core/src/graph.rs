//! `.glaze` project format, loading/saving, strict validation and deterministic
//! topological ordering.

use crate::error::{ErrorKind, GlazeError, Result};
use crate::groups::Group;
use crate::nodes::{node_spec, DataType, NodeSpec, Params};
use crate::plugins::{active_registry, NodeLookup, PluginRegistry};
use serde::{Deserialize, Serialize};
use serde_json::{Map as JsonMap, Value as Json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Format identifier stored in every project file.
pub const FORMAT_NAME: &str = "glaze";
/// Highest project format version understood by this build.
pub const CURRENT_VERSION: u32 = 6;
/// Lowest allowed project resolution.
pub const MIN_RESOLUTION: u32 = 64;
/// Highest allowed project resolution.
pub const MAX_RESOLUTION: u32 = 4096;

/// A node instance in a project graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    /// Unique identifier inside the project. Used in connections and error messages.
    pub id: String,
    /// Node type identifier from the node library, for example `fbm` or `material`.
    #[serde(rename = "type")]
    pub node_type: String,
    /// Optional display label for editors and graph illustrations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Raw parameter values. Missing parameters use their defaults.
    #[serde(default)]
    pub params: BTreeMap<String, Json>,
    /// Optional editor canvas position. Has no effect on evaluation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<[f32; 2]>,
    /// For `type: "group"` nodes, the id of the saved group definition (format v3+).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

impl Node {
    /// Construct a node with the given id, type and parameters.
    pub fn new(id: impl Into<String>, node_type: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            node_type: node_type.into(),
            name: None,
            params: BTreeMap::new(),
            position: None,
            group: None,
        }
    }

    /// Set the group definition reference for a `group` node.
    pub fn with_group(mut self, group: impl Into<String>) -> Self {
        self.group = Some(group.into());
        self
    }

    /// Set one parameter value.
    pub fn with_param(mut self, name: &str, value: impl Into<Json>) -> Self {
        self.params.insert(name.to_string(), value.into());
        self
    }

    /// Set the display label.
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Set an editor canvas position.
    pub fn with_position(mut self, x: f32, y: f32) -> Self {
        self.position = Some([x, y]);
        self
    }

    /// Display label, falling back to the node id.
    pub fn label(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.id)
    }
}

/// A directed connection from one node output to one node input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    pub from_node: String,
    pub from_port: String,
    pub to_node: String,
    pub to_port: String,
}

impl Connection {
    pub fn new(
        from_node: impl Into<String>,
        from_port: impl Into<String>,
        to_node: impl Into<String>,
        to_port: impl Into<String>,
    ) -> Self {
        Self {
            from_node: from_node.into(),
            from_port: from_port.into(),
            to_node: to_node.into(),
            to_port: to_port.into(),
        }
    }
}

/// Reference to one node output, used by layer blend masks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortRef {
    pub from_node: String,
    pub from_port: String,
}

impl PortRef {
    pub fn new(from_node: impl Into<String>, from_port: impl Into<String>) -> Self {
        Self {
            from_node: from_node.into(),
            from_port: from_port.into(),
        }
    }
}

/// One material layer in the layer stack. A layer references its own `material` node;
/// the node graph upstream of that material forms the layer content. The base material
/// is the `material` node that no layer references.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    /// Stable layer identifier, unique in the project.
    pub id: String,
    /// Display name. Empty means the id is used in listings.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Id of the `material` node that produces this layer's map set.
    pub material: String,
    /// Blend mode: normal, add, multiply, overlay, screen, max, min or height.
    #[serde(default = "crate::layers::default_mode")]
    pub mode: String,
    /// Layer opacity 0..=1.
    #[serde(default = "crate::layers::default_opacity")]
    pub opacity: f32,
    /// Muted layers are skipped during evaluation.
    #[serde(default)]
    pub muted: bool,
    /// When any layer is solo, only solo layers are blended over the base.
    #[serde(default)]
    pub solo: bool,
    /// Optional grayscale output used as the per-pixel blend mask.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<PortRef>,
}

impl Layer {
    pub fn new(id: impl Into<String>, material: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: String::new(),
            material: material.into(),
            mode: crate::layers::default_mode(),
            opacity: 1.0,
            muted: false,
            solo: false,
            mask: None,
        }
    }

    /// Display label, falling back to the id.
    pub fn label(&self) -> &str {
        if self.name.is_empty() {
            &self.id
        } else {
            &self.name
        }
    }
}

/// A complete Glaze material project. This is the in-memory form of a `.glaze` file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    /// Always `glaze`.
    pub format: String,
    /// Project format version. Newer versions produce a clear "upgrade Glaze" error.
    pub version: u32,
    /// Human readable material name.
    pub name: String,
    /// Optional notes about the material.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Preferred render resolution in pixels (square).
    pub resolution: u32,
    /// Master random seed for all noise nodes.
    #[serde(default)]
    pub seed: u64,
    /// Nodes in the graph. File order is preserved for editing, but evaluation order is deterministic.
    #[serde(default)]
    pub nodes: Vec<Node>,
    /// Connections between node ports.
    #[serde(default)]
    pub connections: Vec<Connection>,
    /// Optional layer stack (format version 2+). Layers blend over the base material
    /// in array order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<Layer>,
    /// Saved group definitions (format version 3+).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Group>,
    /// Optional timeline animation of numeric node parameters (v1.7.0+).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation: Option<crate::animation::Animation>,
    /// Optional custom packed-map output (format version 5+).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_pack: Option<crate::channel_pack::ChannelPack>,
    /// Named export presets saved inside the project (format version 6+).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub export_presets: Vec<crate::export_preset::NamedExportPreset>,
    /// Folder of the `.glaze` file this project was loaded from. Relative image
    /// node paths resolve against it (with a current-directory fallback).
    /// Runtime-only: never serialized into a project file.
    #[serde(skip)]
    pub base_dir: Option<PathBuf>,
}

impl Project {
    /// Create an empty project with the current format version and no nodes.
    pub fn empty(name: impl Into<String>) -> Self {
        Self {
            format: FORMAT_NAME.to_string(),
            version: CURRENT_VERSION,
            name: name.into(),
            description: String::new(),
            resolution: 512,
            seed: 0,
            nodes: Vec::new(),
            connections: Vec::new(),
            layers: Vec::new(),
            groups: Vec::new(),
            animation: None,
            channel_pack: None,
            export_presets: Vec::new(),
            base_dir: None,
        }
    }

    /// The base `material` node: the one that no layer references.
    pub fn base_material_node(&self) -> Option<&Node> {
        let referenced: BTreeSet<&str> = self.layers.iter().map(|l| l.material.as_str()).collect();
        self.nodes.iter().find(|n| {
            crate::nodes::is_material_node_type(&n.node_type) && !referenced.contains(n.id.as_str())
        })
    }

    /// Find a layer by id.
    pub fn layer(&self, id: &str) -> Option<&Layer> {
        self.layers.iter().find(|l| l.id == id)
    }

    /// Add a node and return a mutable reference to it.
    pub fn add_node(&mut self, node: Node) -> &mut Node {
        self.nodes.push(node);
        self.nodes.last_mut().expect("node was just pushed")
    }

    /// Add a connection.
    pub fn connect(
        &mut self,
        from_node: &str,
        from_port: &str,
        to_node: &str,
        to_port: &str,
    ) -> &mut Self {
        self.connections
            .push(Connection::new(from_node, from_port, to_node, to_port));
        self
    }

    /// Find a node by id.
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// Find the connection feeding a given input port, if any.
    pub fn input_connection(&self, node: &str, port: &str) -> Option<&Connection> {
        self.connections
            .iter()
            .find(|c| c.to_node == node && c.to_port == port)
    }

    /// Validate the project and return every problem found, in a stable order.
    pub fn validate(&self) -> Vec<GlazeError> {
        let reg = active_registry();
        self.validate_with_registry(&reg)
    }

    /// Validate using an explicit plugin registry.
    pub fn validate_with_registry(&self, reg: &PluginRegistry) -> Vec<GlazeError> {
        let mut errors: Vec<GlazeError> = Vec::new();
        if !self.groups.is_empty() {
            if self.version < 3 {
                errors.push(
                    GlazeError::validation("groups require project format version 3")
                        .with_subject("project"),
                );
            }
            errors.extend(crate::groups::validate_groups(self, reg));
        } else {
            errors.extend(crate::groups::validate_groups(self, reg));
        }
        if self.version == 3 {
            for def in &self.groups {
                for gp in &def.params {
                    if def
                        .nodes
                        .iter()
                        .any(|n| n.id == gp.node && n.node_type == crate::groups::GROUP_NODE_TYPE)
                    {
                        errors.push(
                            GlazeError::validation(format!(
                                "exposed parameter '{}' of group '{}' targets a nested group; nested exposed parameters require project format version 4",
                                gp.name, def.id
                            ))
                            .with_subject(format!("group '{}'", def.id)),
                        );
                    }
                }
            }
        }

        if self.format != FORMAT_NAME {
            errors.push(
                GlazeError::new(
                    ErrorKind::Format,
                    format!("format must be \"{FORMAT_NAME}\", got \"{}\"", self.format),
                )
                .with_subject("project"),
            );
        }
        if self.version == 0 || self.version > CURRENT_VERSION {
            errors.push(
                GlazeError::new(
                    ErrorKind::Version,
                    format!(
                        "project format version {} is not supported by this build (supported: 1..={CURRENT_VERSION}); upgrade Glaze",
                        self.version
                    ),
                )
                .with_subject("project"),
            );
        }

        // Channel pack (format v5+).
        if let Some(pack) = &self.channel_pack {
            if self.version < 5 {
                errors.push(
                    GlazeError::validation("channel_pack requires project format version 5")
                        .with_subject("channel_pack"),
                );
            }
            errors.extend(pack.validate(self));
        }
        // Named export presets (format v6+).
        if !self.export_presets.is_empty() {
            if self.version < 6 {
                errors.push(
                    GlazeError::validation("export_presets requires project format version 6")
                        .with_subject("export_presets"),
                );
            }
            if let Err(e) = crate::export_preset::validate_export_presets(&self.export_presets) {
                errors.push(
                    GlazeError::validation(e.one_line()).with_subject("export_presets"),
                );
            }
        }
        if self.name.trim().is_empty() {
            errors.push(GlazeError::validation("name must not be empty").with_subject("project"));
        } else if self.name.chars().count() > 128 {
            errors.push(
                GlazeError::validation("name must be 128 characters or fewer")
                    .with_subject("project"),
            );
        }
        if self.description.chars().count() > 4096 {
            errors.push(
                GlazeError::validation("description must be 4096 characters or fewer")
                    .with_subject("project"),
            );
        }
        if !(MIN_RESOLUTION..=MAX_RESOLUTION).contains(&self.resolution) {
            errors.push(
                GlazeError::validation(format!(
                    "resolution {} is outside the allowed range {MIN_RESOLUTION}..={MAX_RESOLUTION}",
                    self.resolution
                ))
                .with_subject("project"),
            );
        }

        // Node ids and types.
        let mut seen_ids: BTreeSet<&str> = BTreeSet::new();
        for node in &self.nodes {
            let subject = format!("node '{}'", node.id);
            if node.id.is_empty() {
                errors
                    .push(GlazeError::validation("node id must not be empty").with_subject("node"));
            } else if node.id.len() > 64
                || !node
                    .id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
            {
                errors.push(
                    GlazeError::validation(
                        "node id may only contain letters, digits, '_', '-' and '.' (max 64 characters)",
                    )
                    .with_subject(subject.clone())
                    .with_node(node.id.clone()),
                );
            }
            if !seen_ids.insert(node.id.as_str()) && !node.id.is_empty() {
                errors.push(
                    GlazeError::validation("duplicate node id; every node needs a unique id")
                        .with_subject(subject.clone())
                        .with_node(node.id.clone()),
                );
            }
            if node.node_type == crate::groups::GROUP_NODE_TYPE {
                if node.node_type.is_empty() {
                    // unreachable, group is non-empty
                }
            } else {
                match NodeLookup::get(reg, &node.node_type) {
                    None => {
                        let hint = if node.node_type.is_empty() {
                            "node type must not be empty".to_string()
                        } else if let Some(plugin) = reg.node(&node.node_type) {
                            format!("plugin node '{}' is invalid", plugin.id)
                        } else {
                            format!(
                                "unknown node type '{}'; run `glaze nodes` to list the {} available types",
                                node.node_type,
                                crate::nodes::node_count() + reg.nodes.len()
                            )
                        };
                        errors.push(
                            GlazeError::validation(hint)
                                .with_subject(subject.clone())
                                .with_node(node.id.clone()),
                        );
                    }
                    Some(lookup) => {
                        if let Err(e) = lookup.validate_params(&node.id, &node.params) {
                            errors.push(with_param_from_message(e.with_node(node.id.clone())));
                        }
                    }
                }
            }
            if let Some([x, y]) = node.position {
                if !x.is_finite() || !y.is_finite() {
                    errors.push(
                        GlazeError::validation("position must contain finite numbers")
                            .with_subject(subject.clone())
                            .with_node(node.id.clone()),
                    );
                }
            }
        }

        // Connections.
        let mut occupied_inputs: BTreeSet<(String, String)> = BTreeSet::new();
        let mut edges: Vec<(String, String)> = Vec::new();
        for (idx, c) in self.connections.iter().enumerate() {
            let subject = format!("connection {}", idx + 1);
            let mut ok = true;
            let from_node = self.node(&c.from_node);
            let to_node = self.node(&c.to_node);
            if from_node.is_none() {
                errors.push(
                    GlazeError::validation(format!("source node '{}' does not exist", c.from_node))
                        .with_subject(subject.clone())
                        .with_node(c.from_node.clone()),
                );
                ok = false;
            }
            if to_node.is_none() {
                errors.push(
                    GlazeError::validation(format!("target node '{}' does not exist", c.to_node))
                        .with_subject(subject.clone())
                        .with_node(c.to_node.clone()),
                );
                ok = false;
            }
            if !ok {
                continue;
            }
            let from_node = from_node.unwrap();
            let to_node = to_node.unwrap();
            let from_ports = crate::groups::node_outputs(self, from_node, reg);
            let to_ports = crate::groups::node_inputs(self, to_node, reg);
            let from_port = from_ports
                .as_ref()
                .and_then(|ports| ports.iter().find(|p| p.name == c.from_port).cloned());
            let to_port = to_ports
                .as_ref()
                .and_then(|ports| ports.iter().find(|p| p.name == c.to_port).cloned());
            let from_known = from_node.node_type == crate::groups::GROUP_NODE_TYPE
                || NodeLookup::get(reg, &from_node.node_type).is_some();
            let to_known = to_node.node_type == crate::groups::GROUP_NODE_TYPE
                || NodeLookup::get(reg, &to_node.node_type).is_some();
            if from_port.is_none() && from_known {
                let valid = from_ports
                    .unwrap_or_default()
                    .iter()
                    .map(|p| p.name.clone())
                    .collect::<Vec<_>>()
                    .join(", ");
                errors.push(
                    GlazeError::validation(format!(
                        "node '{}' ({}) has no output port '{}'. Outputs: {}",
                        from_node.id,
                        from_node.node_type,
                        c.from_port,
                        if valid.is_empty() { "(none)" } else { &valid }
                    ))
                    .with_subject(subject.clone())
                    .with_node(from_node.id.clone())
                    .with_port(c.from_port.clone()),
                );
            }
            if to_port.is_none() && to_known {
                let valid = to_ports
                    .unwrap_or_default()
                    .iter()
                    .map(|p| p.name.clone())
                    .collect::<Vec<_>>()
                    .join(", ");
                errors.push(
                    GlazeError::validation(format!(
                        "node '{}' ({}) has no input port '{}'. Inputs: {}",
                        to_node.id,
                        to_node.node_type,
                        c.to_port,
                        if valid.is_empty() { "(none)" } else { &valid }
                    ))
                    .with_subject(subject.clone())
                    .with_node(to_node.id.clone())
                    .with_port(c.to_port.clone()),
                );
            }
            if let (Some(fp), Some(tp)) = (from_port, to_port) {
                let compatible =
                    fp.ty == tp.ty || (fp.ty == DataType::Gray && tp.ty == DataType::Color);
                if !compatible {
                    errors.push(
                        GlazeError::validation(format!(
                            "type mismatch: {} output '{}.{}' cannot connect to {} input '{}.{}'",
                            fp.ty.as_str(),
                            c.from_node,
                            c.from_port,
                            tp.ty.as_str(),
                            c.to_node,
                            c.to_port
                        ))
                        .with_subject(subject.clone())
                        .with_node(c.to_node.clone())
                        .with_port(c.to_port.clone()),
                    );
                }
                if c.from_node == c.to_node {
                    // Self connection is reported by cycle detection too; skip adding a duplicate edge.
                }
            }
            let key = (c.to_node.clone(), c.to_port.clone());
            if !occupied_inputs.insert(key) {
                errors.push(
                    GlazeError::validation(format!(
                        "input '{}.{}' already has a connection; each input accepts one connection",
                        c.to_node, c.to_port
                    ))
                    .with_subject(subject.clone())
                    .with_node(c.to_node.clone())
                    .with_port(c.to_port.clone()),
                );
            }
            edges.push((c.from_node.clone(), c.to_node.clone()));
        }

        // Required inputs.
        for node in &self.nodes {
            let Some(ports) = crate::groups::node_inputs(self, node, reg) else {
                continue;
            };
            for port in ports {
                if port.optional {
                    continue;
                }
                if !occupied_inputs.contains(&(node.id.clone(), port.name.clone())) {
                    errors.push(
                        GlazeError::validation(format!(
                            "missing input '{}' ({}): connect a {} output to '{}.{}'",
                            port.name,
                            port.ty.as_str(),
                            port.ty.as_str(),
                            node.id,
                            port.name
                        ))
                        .with_subject(format!("node '{}' ({})", node.id, node.node_type))
                        .with_node(node.id.clone())
                        .with_port(port.name),
                    );
                }
            }
        }

        // Layers (format version 2+).
        if !self.layers.is_empty() && self.version < 2 {
            errors.push(
                GlazeError::validation("layers require project format version 2")
                    .with_subject("project"),
            );
        }
        let mut seen_layers: BTreeSet<&str> = BTreeSet::new();
        let mut layer_materials: BTreeSet<&str> = BTreeSet::new();
        for layer in &self.layers {
            let subject = format!("layer '{}'", layer.id);
            if layer.id.is_empty() {
                errors.push(
                    GlazeError::validation("layer id must not be empty").with_subject("layer"),
                );
            } else if layer.id.len() > 64
                || !layer
                    .id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
            {
                errors.push(
                    GlazeError::validation(
                        "layer id may only contain letters, digits, '_', '-' and '.' (max 64 characters)",
                    )
                    .with_subject(subject.clone()),
                );
            }
            if !seen_layers.insert(layer.id.as_str()) && !layer.id.is_empty() {
                errors.push(
                    GlazeError::validation("duplicate layer id; every layer needs a unique id")
                        .with_subject(subject.clone()),
                );
            }
            if layer.name.chars().count() > 128 {
                errors.push(
                    GlazeError::validation("layer name must be 128 characters or fewer")
                        .with_subject(subject.clone()),
                );
            }
            if !crate::layers::LAYER_BLEND_MODES.contains(&layer.mode.as_str()) {
                errors.push(
                    GlazeError::validation(format!(
                        "unknown blend mode '{}'; valid modes: {}",
                        layer.mode,
                        crate::layers::LAYER_BLEND_MODES.join(", ")
                    ))
                    .with_subject(subject.clone()),
                );
            }
            if !layer.opacity.is_finite() || !(0.0..=1.0).contains(&layer.opacity) {
                errors.push(
                    GlazeError::validation("layer opacity must be a finite number in 0..=1")
                        .with_subject(subject.clone()),
                );
            }
            match self.node(&layer.material) {
                None => errors.push(
                    GlazeError::validation(format!(
                        "layer material node '{}' does not exist",
                        layer.material
                    ))
                    .with_subject(subject.clone())
                    .with_node(layer.material.clone()),
                ),
                Some(n) if !crate::nodes::is_material_node_type(&n.node_type) => errors.push(
                    GlazeError::validation(format!(
                        "layer material '{}' must reference a material node, got '{}'",
                        layer.material, n.node_type
                    ))
                    .with_subject(subject.clone())
                    .with_node(layer.material.clone()),
                ),
                Some(_) => {
                    if !layer_materials.insert(layer.material.as_str()) {
                        errors.push(
                            GlazeError::validation(format!(
                                "material node '{}' is referenced by more than one layer",
                                layer.material
                            ))
                            .with_subject(subject.clone())
                            .with_node(layer.material.clone()),
                        );
                    }
                }
            }
            if let Some(mask) = &layer.mask {
                match self.node(&mask.from_node) {
                    None => errors.push(
                        GlazeError::validation(format!(
                            "mask node '{}' does not exist",
                            mask.from_node
                        ))
                        .with_subject(subject.clone())
                        .with_node(mask.from_node.clone()),
                    ),
                    Some(node) => {
                        match crate::groups::node_outputs(self, node, reg)
                            .and_then(|ports| ports.into_iter().find(|p| p.name == mask.from_port))
                        {
                            None => errors.push(
                                GlazeError::validation(format!(
                                    "mask output '{}.{}' does not exist",
                                    mask.from_node, mask.from_port
                                ))
                                .with_subject(subject.clone())
                                .with_node(mask.from_node.clone())
                                .with_port(mask.from_port.clone()),
                            ),
                            Some(port) if port.ty != DataType::Gray => errors.push(
                                GlazeError::validation(format!(
                                    "mask '{}.{}' must be a gray output, got color",
                                    mask.from_node, mask.from_port
                                ))
                                .with_subject(subject.clone())
                                .with_node(mask.from_node.clone())
                                .with_port(mask.from_port.clone()),
                            ),
                            Some(_) => {}
                        }
                    }
                }
            }
        }

        // Terminal nodes: one base material, layer material nodes, or output markers.
        let materials: Vec<&Node> = self
            .nodes
            .iter()
            .filter(|n| crate::nodes::is_material_node_type(&n.node_type))
            .collect();
        if !self.layers.is_empty() {
            let base: Vec<&Node> = materials
                .iter()
                .copied()
                .filter(|n| !layer_materials.contains(n.id.as_str()))
                .collect();
            if base.is_empty() {
                errors.push(
                    GlazeError::validation(
                        "no base material node: every material node is referenced by a layer; add an unreferenced material node for the base",
                    )
                    .with_subject("graph"),
                );
            } else if base.len() > 1 {
                errors.push(
                    GlazeError::validation(format!(
                        "found {} base material nodes not referenced by layers; only one base material is allowed",
                        base.len()
                    ))
                    .with_subject("graph")
                    .with_node(base[1].id.clone()),
                );
            }
        } else {
            if materials.len() > 1 {
                errors.push(
                    GlazeError::validation(format!(
                        "found {} material nodes; only one is allowed (use layers to stack extra material nodes)",
                        materials.len()
                    ))
                    .with_subject("graph")
                    .with_node(materials[1].id.clone()),
                );
            }
            let has_channel_nodes = self.nodes.iter().any(|n| n.node_type == "channel");
            if materials.is_empty() && !has_channel_nodes {
                let markers = [
                    "pbr_base_color",
                    "pbr_height",
                    "pbr_roughness",
                    "pbr_metallic",
                    "pbr_ao",
                ];
                let present: Vec<&str> = markers
                    .iter()
                    .copied()
                    .filter(|m| self.nodes.iter().any(|n| n.node_type == *m))
                    .collect();
                if present.is_empty() {
                    errors.push(GlazeError::validation(
                        "no output node found: add a material node, Channel nodes, or pbr_base_color/pbr_height/pbr_roughness/pbr_metallic/pbr_ao markers",
                    ).with_subject("graph"));
                } else {
                    for m in markers {
                        if !present.contains(&m) {
                            errors.push(
                                GlazeError::validation(format!(
                                    "missing '{m}' output marker (or use a single material node)"
                                ))
                                .with_subject("graph"),
                            );
                        }
                    }
                }
            }
        }

        // Cycle detection, reported per cycle found by a deterministic DFS.
        let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for n in &self.nodes {
            adj.entry(n.id.as_str()).or_default();
        }
        for (from, to) in &edges {
            if let Some(list) = adj.get_mut(from.as_str()) {
                if !list.contains(&to.as_str()) {
                    list.push(to.as_str());
                }
            }
        }
        for list in adj.values_mut() {
            list.sort_unstable();
        }
        let mut state: BTreeMap<&str, u8> = BTreeMap::new();
        let mut stack: Vec<&str> = Vec::new();
        let mut cycles: BTreeSet<String> = BTreeSet::new();
        let mut cycle_errors: Vec<GlazeError> = Vec::new();
        for start in adj.keys().copied() {
            if state.get(start).copied().unwrap_or(0) == 0 {
                dfs_cycles(
                    start,
                    &adj,
                    &mut state,
                    &mut stack,
                    &mut cycles,
                    &mut cycle_errors,
                );
            }
        }
        errors.extend(cycle_errors);

        if let Some(animation) = &self.animation {
            errors.extend(animation.validate(self));
        }

        errors
    }

    /// Validate with an explicit plugin registry and combine errors.
    pub fn validate_strict_with_registry(&self, reg: &PluginRegistry) -> Result<()> {
        let errors = self.validate_with_registry(reg);
        if errors.is_empty() {
            Ok(())
        } else {
            Err(GlazeError::combine(errors))
        }
    }

    /// Validate and return `Ok(())` or one combined error containing every problem.
    pub fn validate_strict(&self) -> Result<()> {
        let errors = self.validate();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(GlazeError::combine(errors))
        }
    }

    /// Deterministic topological order of all nodes. Ready nodes are visited in
    /// lexicographic id order, so the order depends only on graph structure and ids.
    pub fn topological_order(&self) -> Result<Vec<String>> {
        self.validate_strict()?;
        let mut indegree: BTreeMap<&str, usize> =
            self.nodes.iter().map(|n| (n.id.as_str(), 0)).collect();
        let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for c in &self.connections {
            let from = self.node(&c.from_node).map(|n| n.id.as_str()).unwrap_or("");
            let to = self.node(&c.to_node).map(|n| n.id.as_str()).unwrap_or("");
            if !from.is_empty() && !to.is_empty() {
                adj.entry(from).or_default().push(to);
                *indegree.entry(to).or_insert(0) += 1;
            }
        }
        let mut ready: BTreeSet<&str> = indegree
            .iter()
            .filter(|(_, d)| **d == 0)
            .map(|(id, _)| *id)
            .collect();
        let mut order = Vec::with_capacity(self.nodes.len());
        while let Some(id) = ready.iter().next().copied() {
            ready.remove(id);
            order.push(id.to_string());
            if let Some(nexts) = adj.get(id) {
                for next in nexts {
                    if let Some(d) = indegree.get_mut(next) {
                        *d = d.saturating_sub(1);
                        if *d == 0 {
                            ready.insert(next);
                        }
                    }
                }
            }
        }
        if order.len() != self.nodes.len() {
            return Err(GlazeError::validation("graph contains a cycle").with_subject("graph"));
        }
        Ok(order)
    }

    /// Compile validated params for every node, keyed by node id.
    pub fn compiled_params(&self) -> Result<BTreeMap<String, (NodeSpec, Params)>> {
        let mut out = BTreeMap::new();
        for node in &self.nodes {
            let spec = node_spec(&node.node_type).ok_or_else(|| {
                GlazeError::validation(format!("unknown node type '{}'", node.node_type))
            })?;
            let params = Params::compile(spec, &node.id, &node.params)?;
            out.insert(node.id.clone(), (*spec, params));
        }
        Ok(out)
    }
}

/// Copy the parameter name out of a `parameter '<name>' ...` validation message so the
/// editor can highlight the exact parameter row.
fn with_param_from_message(e: GlazeError) -> GlazeError {
    if e.param.is_some() {
        return e;
    }
    let param = e
        .message
        .strip_prefix("parameter '")
        .and_then(|rest| rest.find('\'').map(|end| rest[..end].to_string()));
    match param {
        Some(param) => e.with_param(param),
        None => e,
    }
}

fn dfs_cycles<'a>(
    node: &'a str,
    adj: &BTreeMap<&'a str, Vec<&'a str>>,
    state: &mut BTreeMap<&'a str, u8>,
    stack: &mut Vec<&'a str>,
    seen: &mut BTreeSet<String>,
    errors: &mut Vec<GlazeError>,
) {
    state.insert(node, 1);
    stack.push(node);
    if let Some(nexts) = adj.get(node) {
        for &next in nexts {
            match state.get(next).copied().unwrap_or(0) {
                0 => dfs_cycles(next, adj, state, stack, seen, errors),
                1 => {
                    let pos = stack.iter().position(|n| *n == next).unwrap_or(0);
                    let mut path: Vec<&str> = stack[pos..].to_vec();
                    path.push(next);
                    let key = path.join(" -> ");
                    if seen.insert(key.clone()) {
                        errors.push(
                            GlazeError::validation(format!("cycle detected: {key}"))
                                .with_subject("graph")
                                .with_node(path[0].to_string()),
                        );
                    }
                }
                _ => {}
            }
        }
    }
    stack.pop();
    state.insert(node, 2);
}

/// Parse project JSON, giving version errors before strict field deserialization so
/// projects from newer Glaze builds report "upgrade Glaze" instead of a field error.
pub fn parse_project_str(text: &str) -> Result<Project> {
    let value: Json = serde_json::from_str(text).map_err(|e| {
        GlazeError::parse(format!(
            "invalid JSON at line {}, column {}: {}",
            e.line(),
            e.column(),
            e
        ))
    })?;
    let obj: &JsonMap<String, Json> = value
        .as_object()
        .ok_or_else(|| GlazeError::new(ErrorKind::Format, "project root must be a JSON object"))?;
    let format = obj.get("format").and_then(|v| v.as_str()).ok_or_else(|| {
        GlazeError::new(
            ErrorKind::Format,
            "missing string field 'format' (expected \"glaze\")",
        )
    })?;
    if format != FORMAT_NAME {
        return Err(GlazeError::new(
            ErrorKind::Format,
            format!("format must be \"{FORMAT_NAME}\", got \"{format}\""),
        ));
    }
    let version = obj
        .get("version")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| GlazeError::new(ErrorKind::Format, "missing integer field 'version'"))?;
    if version == 0 {
        return Err(GlazeError::new(
            ErrorKind::Version,
            "project format version 0 is invalid",
        ));
    }
    if version > CURRENT_VERSION as u64 {
        return Err(GlazeError::new(
            ErrorKind::Version,
            format!(
                "project uses format version {version}, but this build supports up to version {CURRENT_VERSION}; upgrade Glaze"
            ),
        ));
    }
    let mut project: Project = serde_json::from_value(value).map_err(|e| {
        GlazeError::new(
            ErrorKind::Format,
            format!("project does not match the .glaze format: {e}"),
        )
    })?;
    // v1 to v5 are migrated losslessly in memory; saving writes v6.
    if project.version < CURRENT_VERSION {
        project.version = CURRENT_VERSION;
    }
    Ok(project)
}

/// Migrate project JSON from v1, v2, v3, v4 or v5 to the current stable format v6 and
/// return the migrated project plus the source format version. The migration is
/// lossless: existing nodes, connections, layers, groups and animations are preserved;
/// a v5 file keeps its channel pack; export presets are added by v6 files.
pub fn migrate_project_str(text: &str) -> Result<(Project, u32)> {
    let value: Json = serde_json::from_str(text).map_err(|e| {
        GlazeError::parse(format!(
            "invalid JSON at line {}, column {}: {}",
            e.line(),
            e.column(),
            e
        ))
    })?;
    let from = value
        .get("version")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| GlazeError::new(ErrorKind::Format, "missing integer field 'version'"))?;
    let project = parse_project_str(text)?;
    Ok((project, from as u32))
}

/// Load a `.glaze` file from disk. Does not run graph validation.
///
/// The project folder is recorded in [`Project::base_dir`] so relative image node
/// paths resolve against the project file, with a current-directory fallback.
pub fn load_project(path: impl AsRef<Path>) -> Result<Project> {
    let path = path.as_ref();
    let text = std::fs::read_to_string(path)
        .map_err(|e| GlazeError::io(format!("cannot read '{}': {e}", path.display())))?;
    let mut project = parse_project_str(&text).map_err(|e| match e.subject {
        Some(_) => e,
        None => GlazeError {
            subject: Some(path.display().to_string()),
            ..e
        },
    })?;
    project.base_dir = Some(match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    });
    Ok(project)
}

/// Load and fully validate a `.glaze` file.
pub fn load_validated(path: impl AsRef<Path>) -> Result<Project> {
    let project = load_project(path)?;
    project.validate_strict()?;
    Ok(project)
}

/// Serialize a project as canonical pretty-printed JSON with a trailing newline.
pub fn project_to_json(project: &Project) -> Result<String> {
    let mut text = serde_json::to_string_pretty(project)
        .map_err(|e| GlazeError::io(format!("cannot serialize project: {e}")))?;
    text.push('\n');
    Ok(text)
}

/// Save a project as `.glaze` JSON. The format version is written as the current version.
///
/// Image node paths that are absolute and point inside the output folder (or a
/// subfolder of it) are rewritten to project-relative paths, so a saved project and
/// its images stay portable together. Absolute paths outside the output folder are
/// kept unchanged, so the rewrite never changes which file a node loads. Save is
/// idempotent: saving a project that already has relative image paths changes nothing.
pub fn save_project(path: impl AsRef<Path>, project: &Project) -> Result<()> {
    let path = path.as_ref();
    let mut out = project.clone();
    out.format = FORMAT_NAME.to_string();
    out.version = CURRENT_VERSION;
    out.base_dir = None;
    for node in &mut out.nodes {
        if node.node_type != "image" {
            continue;
        }
        let raw = node
            .params
            .get("path")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        if let Some(raw) = raw {
            if Path::new(&raw).is_absolute() {
                if let Some(rel) = crate::image_input::relativize_image_path(path, &raw) {
                    node.params.insert("path".to_string(), Json::String(rel));
                }
            }
        }
    }
    let text = project_to_json(&out)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| {
                GlazeError::io(format!("cannot create '{}': {e}", parent.display()))
            })?;
        }
    }
    std::fs::write(path, text)
        .map_err(|e| GlazeError::io(format!("cannot write '{}': {e}", path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_project() -> Project {
        let mut p = Project::empty("test");
        p.resolution = 64;
        p.add_node(Node::new("height", "fbm"));
        p.add_node(Node::new("color", "color_ramp"));
        p.add_node(Node::new("rough", "uniform").with_param("value", 0.6));
        p.add_node(Node::new("metal", "uniform").with_param("value", 0.0));
        p.add_node(Node::new("ao", "uniform").with_param("value", 1.0));
        p.add_node(Node::new("material", "material"));
        p.connect("height", "out", "color", "in");
        p.connect("height", "out", "material", "height");
        p.connect("color", "out", "material", "base_color");
        p.connect("rough", "out", "material", "roughness");
        p.connect("metal", "out", "material", "metallic");
        p.connect("ao", "out", "material", "ao");
        p
    }

    #[test]
    fn valid_project_passes_and_topo_is_deterministic() {
        let p = base_project();
        assert!(p.validate().is_empty(), "{:?}", p.validate());
        let order = p.topological_order().unwrap();
        assert_eq!(order.len(), 6);
        let pos = |id: &str| order.iter().position(|x| x == id).unwrap();
        assert!(pos("height") < pos("material"));
        assert!(pos("color") < pos("material"));
    }

    #[test]
    fn detects_cycles_with_path() {
        let mut p = base_project();
        p.add_node(Node::new("a", "invert"));
        p.add_node(Node::new("b", "invert"));
        p.connect("a", "out", "b", "in");
        p.connect("b", "out", "a", "in");
        let errors = p.validate();
        let text = errors
            .iter()
            .map(|e| e.one_line())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("cycle detected: a -> b -> a"), "{text}");
    }

    #[test]
    fn detects_type_mismatch_missing_port_and_missing_input() {
        let mut p = base_project();
        // Color -> Gray is rejected.
        p.add_node(Node::new("inv", "invert"));
        p.connect("color", "out", "inv", "in");
        // Missing port.
        p.connect("height", "out", "material", "nope");
        // Remove the AO connection.
        p.connections
            .retain(|c| !(c.to_node == "material" && c.to_port == "ao"));
        let text = p
            .validate()
            .iter()
            .map(|e| e.one_line())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            text.contains(
                "type mismatch: color output 'color.out' cannot connect to gray input 'inv.in'"
            ),
            "{text}"
        );
        assert!(text.contains("has no input port 'nope'"), "{text}");
        assert!(text.contains("missing input 'ao'"), "{text}");
    }

    #[test]
    fn detects_duplicate_ids_unknown_type_and_bad_params() {
        let mut p = base_project();
        p.add_node(Node::new("height", "perlin"));
        p.add_node(Node::new("mystery", "definitely_not_a_node"));
        p.add_node(Node::new("bad", "blur").with_param("wat", 1));
        p.add_node(Node::new("bad_range", "blur").with_param("radius", 9999.0));
        let text = p
            .validate()
            .iter()
            .map(|e| e.one_line())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("duplicate node id"), "{text}");
        assert!(
            text.contains("unknown node type 'definitely_not_a_node'"),
            "{text}"
        );
        assert!(text.contains("outside the allowed range"), "{text}");
        assert!(text.contains("unknown parameter 'wat'"), "{text}");
    }

    #[test]
    fn newer_version_reports_upgrade_not_field_error() {
        let json = r#"{"format":"glaze","version":99,"name":"future","resolution":512,"new_field":true,"nodes":[]}"#;
        let err = parse_project_str(json).unwrap_err();
        assert_eq!(err.kind, ErrorKind::Version);
        assert!(err.message.contains("upgrade Glaze"), "{}", err.message);
    }

    #[test]
    fn strict_json_rejects_unknown_fields_and_bad_types() {
        let json = r#"{"format":"glaze","version":1,"name":"x","resolution":512,"nodes":[],"connections":[],"extra":1}"#;
        assert!(parse_project_str(json).is_err());
        let p = base_project();
        let text = project_to_json(&p).unwrap();
        let back = parse_project_str(&text).unwrap();
        assert_eq!(p, back);
    }
}
