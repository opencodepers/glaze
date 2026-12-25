//! Saved node groups (subgraphs) stored inside a `.glaze` document (format v3).

use crate::error::{GlazeError, Result};
use crate::graph::{Connection, Node, Project, CURRENT_VERSION};
use crate::nodes::{DataType, PortInfo};
use crate::plugins::{active_registry, NodeLookup, PluginRegistry};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Node type used by a group instance on the canvas.
pub const GROUP_NODE_TYPE: &str = "group";

/// One exposed input or output port of a group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupPort {
    pub name: String,
    pub node: String,
    pub port: String,
}

impl GroupPort {
    pub fn new(name: impl Into<String>, node: impl Into<String>, port: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            node: node.into(),
            port: port.into(),
        }
    }
}

/// One internal built-in/plugin parameter exposed on every group instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupParam {
    pub name: String,
    pub node: String,
    pub param: String,
}

impl GroupParam {
    pub fn new(name: impl Into<String>, node: impl Into<String>, param: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            node: node.into(),
            param: param.into(),
        }
    }
}

/// A saved group definition. Internal nodes may themselves be group nodes (nested groups).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default)]
    pub inputs: Vec<GroupPort>,
    #[serde(default)]
    pub outputs: Vec<GroupPort>,
    #[serde(default)]
    pub params: Vec<GroupParam>,
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub connections: Vec<Connection>,
}

/// Result of creating a group from a selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateGroupResult {
    pub group_id: String,
    pub node_id: String,
}

fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        && s.chars()
            .next()
            .map(|c| c.is_ascii_alphabetic() || c == '_')
            .unwrap_or(false)
}

fn slugify(name: &str) -> String {
    let mut s = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c.to_ascii_lowercase());
        } else if !s.ends_with('_') && !s.is_empty() {
            s.push('_');
        }
    }
    while s.ends_with('_') {
        s.pop();
    }
    if s.is_empty() || !s.chars().next().unwrap().is_ascii_alphabetic() {
        s.insert_str(0, "group_");
    }
    s.truncate(48);
    s
}

fn unique_name(base: &str, used: &BTreeSet<String>) -> String {
    if !used.contains(base) {
        return base.to_string();
    }
    let mut i = 2;
    loop {
        let candidate = format!("{base}_{i}");
        if !used.contains(&candidate) {
            return candidate;
        }
        i += 1;
    }
}

/// Resolve the input and output ports of any node, including plugin and group nodes.
/// Returns `None` for an unknown node type or broken group reference.
pub fn node_ports(
    project: &Project,
    node: &Node,
    reg: &PluginRegistry,
) -> Option<(Vec<PortInfo>, Vec<PortInfo>)> {
    node_ports_depth(project, node, reg, 0)
}

fn node_ports_depth(
    project: &Project,
    node: &Node,
    reg: &PluginRegistry,
    depth: usize,
) -> Option<(Vec<PortInfo>, Vec<PortInfo>)> {
    if depth > 32 {
        return None;
    }
    if node.node_type == GROUP_NODE_TYPE {
        let gid = node.group.as_deref()?;
        let def = project.groups.iter().find(|g| g.id == gid)?;
        let mut inputs = Vec::new();
        for gp in &def.inputs {
            let target = def.nodes.iter().find(|n| n.id == gp.node)?;
            let (target_inputs, _) = node_ports_depth(project, target, reg, depth + 1)?;
            let port = target_inputs.into_iter().find(|p| p.name == gp.port)?;
            inputs.push(PortInfo {
                name: gp.name.clone(),
                ty: port.ty,
                optional: port.optional,
                doc: format!(
                    "Exposed from group '{}' internal {}.{}.",
                    def.name, gp.node, gp.port
                ),
            });
        }
        let mut outputs = Vec::new();
        for gp in &def.outputs {
            let source = def.nodes.iter().find(|n| n.id == gp.node)?;
            let (_, target_outputs) = node_ports_depth(project, source, reg, depth + 1)?;
            let port = target_outputs.into_iter().find(|p| p.name == gp.port)?;
            outputs.push(PortInfo {
                name: gp.name.clone(),
                ty: port.ty,
                optional: false,
                doc: format!(
                    "Exposed from group '{}' internal {}.{}.",
                    def.name, gp.node, gp.port
                ),
            });
        }
        return Some((inputs, outputs));
    }
    let lookup = NodeLookup::get(reg, &node.node_type)?;
    Some((lookup.inputs(), lookup.outputs()))
}

pub fn node_inputs(project: &Project, node: &Node, reg: &PluginRegistry) -> Option<Vec<PortInfo>> {
    node_ports(project, node, reg).map(|(i, _)| i)
}

pub fn node_outputs(project: &Project, node: &Node, reg: &PluginRegistry) -> Option<Vec<PortInfo>> {
    node_ports(project, node, reg).map(|(_, o)| o)
}

fn ports_compatible(from: DataType, to: DataType) -> bool {
    from == to || (from == DataType::Gray && to == DataType::Color)
}

/// True for output/terminal node types that a group definition may not contain.
pub fn is_forbidden_group_member(node_type: &str) -> bool {
    crate::nodes::is_material_node_type(node_type)
        || node_type.starts_with("pbr_")
        || node_type == "map_splitter"
}

/// Resolve an exposed parameter of `def` to the built-in/plugin node type and
/// parameter name it forwards to, following nested group instances (format v4+).
fn exposed_param_spec(
    project: &Project,
    def: &Group,
    name: &str,
    depth: usize,
) -> Option<(String, String)> {
    if depth > 16 {
        return None;
    }
    let gp = def.params.iter().find(|p| p.name == name)?;
    let target = def.nodes.iter().find(|n| n.id == gp.node)?;
    if target.node_type == GROUP_NODE_TYPE {
        let nested = project
            .groups
            .iter()
            .find(|g| Some(&g.id) == target.group.as_ref())?;
        exposed_param_spec(project, nested, &gp.param, depth + 1)
    } else {
        Some((target.node_type.clone(), gp.param.clone()))
    }
}

fn nested_exposed_param_exists(project: &Project, def: &Group, node_id: &str, param: &str) -> bool {
    let Some(target) = def.nodes.iter().find(|n| n.id == node_id) else {
        return false;
    };
    if target.node_type != GROUP_NODE_TYPE {
        return false;
    }
    let Some(nested) = project
        .groups
        .iter()
        .find(|g| Some(&g.id) == target.group.as_ref())
    else {
        return false;
    };
    nested.params.iter().any(|p| p.name == param)
}

fn group_refs_in(def: &Group) -> Vec<String> {
    def.nodes
        .iter()
        .filter(|n| n.node_type == GROUP_NODE_TYPE)
        .filter_map(|n| n.group.clone())
        .collect()
}

/// Validate all saved group definitions and the group references on top-level nodes.
pub fn validate_groups(project: &Project, reg: &PluginRegistry) -> Vec<GlazeError> {
    let mut errors = Vec::new();
    let mut seen = BTreeSet::new();
    for def in &project.groups {
        let subject = format!("group '{}'", def.id);
        if !valid_id(&def.id) {
            errors.push(
                GlazeError::validation(
                    "group id must start with a letter or '_' and use letters, digits, '_' or '-' (max 64)",
                )
                .with_subject(subject.clone()),
            );
        }
        if !seen.insert(def.id.clone()) {
            errors.push(
                GlazeError::validation("duplicate group id; every group needs a unique id")
                    .with_subject(subject.clone()),
            );
        }
        if def.name.trim().is_empty() {
            errors.push(
                GlazeError::validation("group name must not be empty")
                    .with_subject(subject.clone()),
            );
        } else if def.name.chars().count() > 128 {
            errors.push(
                GlazeError::validation("group name must be 128 characters or fewer")
                    .with_subject(subject.clone()),
            );
        }
        if def.nodes.is_empty() {
            errors.push(
                GlazeError::validation("group must contain at least one node")
                    .with_subject(subject.clone()),
            );
        }
    }
    // Group reference cycle check.
    let mut refs: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let all_refs: Vec<(String, Vec<String>)> = project
        .groups
        .iter()
        .map(|d| (d.id.clone(), group_refs_in(d)))
        .collect();
    for (id, rs) in &all_refs {
        refs.entry(id.as_str())
            .or_default()
            .extend(rs.iter().map(|s| s.as_str()).filter(|s| !s.is_empty()));
    }
    let mut state: BTreeMap<&str, u8> = BTreeMap::new();
    fn visit<'a>(
        id: &'a str,
        refs: &BTreeMap<&'a str, Vec<&'a str>>,
        state: &mut BTreeMap<&'a str, u8>,
        errors: &mut Vec<GlazeError>,
    ) {
        state.insert(id, 1);
        for next in refs.get(id).into_iter().flatten() {
            match state.get(next).copied().unwrap_or(0) {
                0 => visit(next, refs, state, errors),
                1 => errors.push(
                    GlazeError::validation(format!(
                        "group nesting cycle detected: '{id}' references '{next}'"
                    ))
                    .with_subject(format!("group '{id}'")),
                ),
                _ => {}
            }
        }
        state.insert(id, 2);
    }
    for def in &project.groups {
        if state.get(def.id.as_str()).copied().unwrap_or(0) == 0 {
            visit(def.id.as_str(), &refs, &mut state, &mut errors);
        }
    }

    for def in &project.groups {
        let subject = format!("group '{}'", def.id);
        let mut ids = BTreeSet::new();
        for n in &def.nodes {
            let ns = format!("{} node '{}'", subject, n.id);
            if !valid_id(&n.id) {
                errors.push(GlazeError::validation("invalid node id").with_subject(ns.clone()));
            }
            if !ids.insert(n.id.clone()) {
                errors.push(
                    GlazeError::validation("duplicate node id in group").with_subject(ns.clone()),
                );
            }
            if n.node_type == GROUP_NODE_TYPE {
                match &n.group {
                    None => errors.push(
                        GlazeError::validation("group node needs a 'group' reference")
                            .with_subject(ns.clone()),
                    ),
                    Some(gid) if gid == &def.id => errors.push(
                        GlazeError::validation("a group cannot reference itself")
                            .with_subject(ns.clone()),
                    ),
                    Some(gid) if !project.groups.iter().any(|g| &g.id == gid) => errors.push(
                        GlazeError::validation(format!("unknown nested group '{gid}'"))
                            .with_subject(ns.clone()),
                    ),
                    Some(gid) => {
                        if !n.params.is_empty() {
                            let nested = project.groups.iter().find(|g| &g.id == gid).unwrap();
                            for (pname, pval) in &n.params {
                                match nested.params.iter().find(|p| &p.name == pname) {
                                    None => errors.push(
                                        GlazeError::validation(format!(
                                            "nested group '{}' has no parameter '{pname}'",
                                            nested.name
                                        ))
                                        .with_subject(ns.clone()),
                                    ),
                                    Some(_) => {
                                        if let Some((ty, pname)) =
                                            exposed_param_spec(project, nested, pname, 0)
                                        {
                                            if let Some(lookup) = NodeLookup::get(reg, &ty) {
                                                if let Err(e) =
                                                    lookup.validate_param_value(&pname, pval)
                                                {
                                                    errors.push(e.with_subject(ns.clone()));
                                                }
                                            } else {
                                                errors.push(
                                                    GlazeError::validation(format!(
                                                        "nested group parameter targets unsupported node '{}'",
                                                        ty
                                                    ))
                                                    .with_subject(ns.clone()),
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if n.group.is_none() {
                    // already reported
                }
            } else {
                if n.group.is_some() {
                    errors.push(
                        GlazeError::validation("field 'group' is only allowed on group nodes")
                            .with_subject(ns.clone()),
                    );
                }
                if is_forbidden_group_member(&n.node_type) {
                    errors.push(
                        GlazeError::validation(format!(
                            "node type '{}' is an output/terminal node and cannot be inside a group",
                            n.node_type
                        ))
                        .with_subject(ns.clone()),
                    );
                }
                match NodeLookup::get(reg, &n.node_type) {
                    None => errors.push(
                        GlazeError::validation(format!(
                            "unknown node type '{}'; run `glaze nodes` to list available types",
                            n.node_type
                        ))
                        .with_subject(ns.clone()),
                    ),
                    Some(lookup) => {
                        if let Err(e) = lookup.validate_params(&n.id, &n.params) {
                            errors.push(e.with_subject(ns.clone()));
                        }
                    }
                }
            }
        }
        // Exposed ports and parameters.
        let mut in_names = BTreeSet::new();
        for gp in &def.inputs {
            let ps = format!("{subject} input '{}'", gp.name);
            if !valid_id(&gp.name) {
                errors.push(
                    GlazeError::validation("invalid exposed input port name")
                        .with_subject(ps.clone()),
                );
            }
            if !in_names.insert(gp.name.clone()) {
                errors.push(
                    GlazeError::validation("duplicate exposed input port name")
                        .with_subject(ps.clone()),
                );
            }
            match def.nodes.iter().find(|n| n.id == gp.node) {
                None => errors.push(
                    GlazeError::validation(format!(
                        "exposed input targets unknown node '{}'",
                        gp.node
                    ))
                    .with_subject(ps.clone()),
                ),
                Some(target) => {
                    let has = node_inputs(project, target, reg)
                        .map(|ports| ports.iter().any(|p| p.name == gp.port))
                        .unwrap_or(false);
                    if !has {
                        errors.push(
                            GlazeError::validation(format!(
                                "exposed input targets missing port '{}:{}'",
                                gp.node, gp.port
                            ))
                            .with_subject(ps.clone()),
                        );
                    }
                }
            }
        }
        let mut out_names = BTreeSet::new();
        for gp in &def.outputs {
            let ps = format!("{subject} output '{}'", gp.name);
            if !valid_id(&gp.name) {
                errors.push(
                    GlazeError::validation("invalid exposed output port name")
                        .with_subject(ps.clone()),
                );
            }
            if !out_names.insert(gp.name.clone()) {
                errors.push(
                    GlazeError::validation("duplicate exposed output port name")
                        .with_subject(ps.clone()),
                );
            }
            match def.nodes.iter().find(|n| n.id == gp.node) {
                None => errors.push(
                    GlazeError::validation(format!(
                        "exposed output targets unknown node '{}'",
                        gp.node
                    ))
                    .with_subject(ps.clone()),
                ),
                Some(source) => {
                    let has = node_outputs(project, source, reg)
                        .map(|ports| ports.iter().any(|p| p.name == gp.port))
                        .unwrap_or(false);
                    if !has {
                        errors.push(
                            GlazeError::validation(format!(
                                "exposed output targets missing port '{}:{}'",
                                gp.node, gp.port
                            ))
                            .with_subject(ps.clone()),
                        );
                    }
                }
            }
        }
        let mut param_names = BTreeSet::new();
        for gp in &def.params {
            let ps = format!("{subject} parameter '{}'", gp.name);
            if !valid_id(&gp.name) {
                errors.push(
                    GlazeError::validation("invalid exposed parameter name")
                        .with_subject(ps.clone()),
                );
            }
            if !param_names.insert(gp.name.clone()) {
                errors.push(
                    GlazeError::validation("duplicate exposed parameter name")
                        .with_subject(ps.clone()),
                );
            }
            match def.nodes.iter().find(|n| n.id == gp.node) {
                None => errors.push(
                    GlazeError::validation(format!(
                        "exposed parameter targets unknown node '{}'",
                        gp.node
                    ))
                    .with_subject(ps.clone()),
                ),
                Some(target) if target.node_type == GROUP_NODE_TYPE => {
                    if project.version < 4 {
                        errors.push(
                            GlazeError::validation(
                                "exposed parameters must target a built-in or plugin node directly inside the group (nested group targets require format version 4)",
                            )
                            .with_subject(ps.clone()),
                        );
                    } else if !nested_exposed_param_exists(project, def, &gp.node, &gp.param) {
                        errors.push(
                            GlazeError::validation(format!(
                                "nested group node '{}' has no exposed parameter '{}'",
                                gp.node, gp.param
                            ))
                            .with_subject(ps.clone()),
                        );
                    }
                }
                Some(target) => {
                    if let Some(lookup) = NodeLookup::get(reg, &target.node_type) {
                        if !lookup.params().iter().any(|p| p.name == gp.param) {
                            errors.push(
                                GlazeError::validation(format!(
                                    "node '{}' ({}) has no parameter '{}'",
                                    target.id, target.node_type, gp.param
                                ))
                                .with_subject(ps.clone()),
                            );
                        }
                    }
                }
            }
        }
        // Internal connections.
        let mut occupied = BTreeSet::new();
        let mut edges: Vec<(String, String)> = Vec::new();
        for (idx, c) in def.connections.iter().enumerate() {
            let cs = format!("{subject} connection {}", idx + 1);
            let Some(from) = def.nodes.iter().find(|n| n.id == c.from_node) else {
                errors.push(
                    GlazeError::validation(format!("source node '{}' does not exist", c.from_node))
                        .with_subject(cs),
                );
                continue;
            };
            let Some(to) = def.nodes.iter().find(|n| n.id == c.to_node) else {
                errors.push(
                    GlazeError::validation(format!("target node '{}' does not exist", c.to_node))
                        .with_subject(cs),
                );
                continue;
            };
            let fp = node_outputs(project, from, reg)
                .and_then(|p| p.into_iter().find(|p| p.name == c.from_port));
            let tp = node_inputs(project, to, reg)
                .and_then(|p| p.into_iter().find(|p| p.name == c.to_port));
            if fp.is_none() {
                errors.push(
                    GlazeError::validation(format!(
                        "node '{}' ({}) has no output port '{}'",
                        from.id, from.node_type, c.from_port
                    ))
                    .with_subject(cs.clone()),
                );
            }
            if tp.is_none() {
                errors.push(
                    GlazeError::validation(format!(
                        "node '{}' ({}) has no input port '{}'",
                        to.id, to.node_type, c.to_port
                    ))
                    .with_subject(cs.clone()),
                );
            }
            if let (Some(fp), Some(tp)) = (fp, tp) {
                if !ports_compatible(fp.ty, tp.ty) {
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
                        .with_subject(cs.clone()),
                    );
                }
            }
            if !occupied.insert((c.to_node.clone(), c.to_port.clone())) {
                errors.push(
                    GlazeError::validation(format!(
                        "input '{}.{}' already has a connection",
                        c.to_node, c.to_port
                    ))
                    .with_subject(cs.clone()),
                );
            }
            edges.push((c.from_node.clone(), c.to_node.clone()));
        }
        // Required internal inputs must be connected or exposed as group inputs.
        for n in &def.nodes {
            let Some(ports) = node_inputs(project, n, reg) else {
                continue;
            };
            for port in ports {
                if port.optional {
                    continue;
                }
                let connected = occupied.contains(&(n.id.clone(), port.name.clone()));
                let exposed = def
                    .inputs
                    .iter()
                    .any(|gp| gp.node == n.id && gp.port == port.name);
                if !connected && !exposed {
                    errors.push(
                        GlazeError::validation(format!(
                            "required input '{}.{}' must be connected or exposed as a group input",
                            n.id, port.name
                        ))
                        .with_subject(subject.clone()),
                    );
                }
            }
        }
        // Internal cycle check.
        let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for n in &def.nodes {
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
        let mut st: BTreeMap<&str, u8> = BTreeMap::new();
        let mut stack: Vec<&str> = Vec::new();
        let mut paths = BTreeSet::new();
        for start in adj.keys().copied() {
            if st.get(start).copied().unwrap_or(0) == 0 {
                fn dfs<'a>(
                    node: &'a str,
                    adj: &BTreeMap<&'a str, Vec<&'a str>>,
                    st: &mut BTreeMap<&'a str, u8>,
                    stack: &mut Vec<&'a str>,
                    paths: &mut BTreeSet<String>,
                ) {
                    st.insert(node, 1);
                    stack.push(node);
                    for &next in adj.get(node).into_iter().flatten() {
                        match st.get(next).copied().unwrap_or(0) {
                            0 => dfs(next, adj, st, stack, paths),
                            1 => {
                                let pos = stack.iter().position(|n| *n == next).unwrap_or(0);
                                let mut p: Vec<&str> = stack[pos..].to_vec();
                                p.push(next);
                                paths.insert(p.join(" -> "));
                            }
                            _ => {}
                        }
                    }
                    stack.pop();
                    st.insert(node, 2);
                }
                dfs(start, &adj, &mut st, &mut stack, &mut paths);
            }
        }
        for p in paths {
            errors.push(
                GlazeError::validation(format!("cycle detected inside group: {p}"))
                    .with_subject(subject.clone()),
            );
        }
    }
    // Top-level group nodes.
    for node in &project.nodes {
        if node.node_type == GROUP_NODE_TYPE {
            let subject = format!("node '{}'", node.id);
            match &node.group {
                None => errors.push(
                    GlazeError::validation("group node needs a 'group' reference")
                        .with_subject(subject),
                ),
                Some(gid) => {
                    if !project.groups.iter().any(|g| &g.id == gid) {
                        errors.push(
                            GlazeError::validation(format!("unknown group '{gid}'"))
                                .with_subject(subject.clone()),
                        );
                    } else {
                        let def = project.groups.iter().find(|g| &g.id == gid).unwrap();
                        for (pname, pval) in &node.params {
                            match def.params.iter().find(|p| &p.name == pname) {
                                None => {
                                    let valid = def
                                        .params
                                        .iter()
                                        .map(|p| p.name.as_str())
                                        .collect::<Vec<_>>()
                                        .join(", ");
                                    errors.push(
                                        GlazeError::validation(format!(
                                            "unknown group parameter '{pname}'. Valid parameters: {}",
                                            if valid.is_empty() { "(none)" } else { &valid }
                                        ))
                                        .with_subject(subject.clone()),
                                    );
                                }
                                Some(_) => {
                                    if let Some((ty, pname)) =
                                        exposed_param_spec(project, def, pname, 0)
                                    {
                                        if let Some(lookup) = NodeLookup::get(reg, &ty) {
                                            if let Err(e) =
                                                lookup.validate_param_value(&pname, pval)
                                            {
                                                errors.push(e.with_subject(subject.clone()));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        } else if node.group.is_some() {
            errors.push(
                GlazeError::validation("field 'group' is only allowed on group nodes")
                    .with_subject(format!("node '{}'", node.id)),
            );
        }
    }
    errors
}

/// Validate an exposed-port edit before applying it.
pub fn validate_exposed_ports(
    project: &Project,
    group_id: &str,
    inputs: &[GroupPort],
    outputs: &[GroupPort],
    reg: &PluginRegistry,
) -> Result<()> {
    let def = project
        .groups
        .iter()
        .find(|g| g.id == group_id)
        .ok_or_else(|| GlazeError::not_found(format!("group '{group_id}' does not exist")))?;
    let mut seen = BTreeSet::new();
    for gp in inputs {
        if !valid_id(&gp.name) {
            return Err(GlazeError::validation(format!(
                "invalid exposed input port name '{}'",
                gp.name
            )));
        }
        if !seen.insert(gp.name.clone()) {
            return Err(GlazeError::validation(format!(
                "duplicate exposed input port name '{}'",
                gp.name
            )));
        }
        let target = def.nodes.iter().find(|n| n.id == gp.node).ok_or_else(|| {
            GlazeError::validation(format!("unknown internal node '{}'", gp.node))
        })?;
        let ok = node_inputs(project, target, reg)
            .map(|p| p.iter().any(|p| p.name == gp.port))
            .unwrap_or(false);
        if !ok {
            return Err(GlazeError::validation(format!(
                "group '{}' internal node '{}' has no input '{}'",
                def.name, gp.node, gp.port
            )));
        }
    }
    let mut seen_out = BTreeSet::new();
    for gp in outputs {
        if !valid_id(&gp.name) {
            return Err(GlazeError::validation(format!(
                "invalid exposed output port name '{}'",
                gp.name
            )));
        }
        if !seen_out.insert(gp.name.clone()) {
            return Err(GlazeError::validation(format!(
                "duplicate exposed output port name '{}'",
                gp.name
            )));
        }
        let source = def.nodes.iter().find(|n| n.id == gp.node).ok_or_else(|| {
            GlazeError::validation(format!("unknown internal node '{}'", gp.node))
        })?;
        let ok = node_outputs(project, source, reg)
            .map(|p| p.iter().any(|p| p.name == gp.port))
            .unwrap_or(false);
        if !ok {
            return Err(GlazeError::validation(format!(
                "group '{}' internal node '{}' has no output '{}'",
                def.name, gp.node, gp.port
            )));
        }
    }
    Ok(())
}

/// Replace the exposed input/output port lists of a group definition.
pub fn set_exposed_ports(
    project: &mut Project,
    group_id: &str,
    inputs: Vec<GroupPort>,
    outputs: Vec<GroupPort>,
) -> Result<()> {
    let reg = active_registry();
    validate_exposed_ports(project, group_id, &inputs, &outputs, &reg)?;
    let def = project
        .groups
        .iter_mut()
        .find(|g| g.id == group_id)
        .ok_or_else(|| GlazeError::not_found(format!("group '{group_id}' does not exist")))?;
    def.inputs = inputs;
    def.outputs = outputs;
    Ok(())
}

/// Add (or replace) an exposed parameter on a group definition.
pub fn set_group_param(project: &mut Project, group_id: &str, param: GroupParam) -> Result<()> {
    let reg = active_registry();
    let def = project
        .groups
        .iter()
        .find(|g| g.id == group_id)
        .cloned()
        .ok_or_else(|| GlazeError::not_found(format!("group '{group_id}' does not exist")))?;
    let target = def
        .nodes
        .iter()
        .find(|n| n.id == param.node)
        .cloned()
        .ok_or_else(|| GlazeError::validation(format!("unknown internal node '{}'", param.node)))?;
    if target.node_type == GROUP_NODE_TYPE {
        if project.version < 4 {
            return Err(GlazeError::validation(
                "exposed parameters must target a built-in or plugin node directly inside the group",
            ));
        }
        if !nested_exposed_param_exists(project, &def, &param.node, &param.param) {
            return Err(GlazeError::validation(format!(
                "nested group node '{}' has no exposed parameter '{}'",
                param.node, param.param
            )));
        }
    } else {
        let lookup = NodeLookup::get(&reg, &target.node_type).ok_or_else(|| {
            GlazeError::validation(format!("unknown node type '{}'", target.node_type))
        })?;
        if !lookup.params().iter().any(|p| p.name == param.param) {
            return Err(GlazeError::validation(format!(
                "node '{}' ({}) has no parameter '{}'",
                target.id, target.node_type, param.param
            )));
        }
    }
    if def
        .params
        .iter()
        .any(|p| p.name == param.name && (p.node != param.node || p.param != param.param))
    {
        return Err(GlazeError::validation(format!(
            "duplicate exposed parameter name '{}'",
            param.name
        )));
    }
    let def_mut = project
        .groups
        .iter_mut()
        .find(|g| g.id == group_id)
        .ok_or_else(|| GlazeError::not_found(format!("group '{group_id}' does not exist")))?;
    def_mut.params.retain(|p| p.name != param.name);
    def_mut.params.push(param);
    Ok(())
}

/// Create a group from a selection of top-level node ids. Boundary connections become
/// exposed ports; internal connections move into the group. Returns the new group id
/// and the id of the group instance node that replaces the selection.
fn create_group_core(
    project: &mut Project,
    selected: &[String],
    name: &str,
    validate: bool,
) -> Result<CreateGroupResult> {
    if name.trim().is_empty() {
        return Err(GlazeError::validation("group name must not be empty"));
    }
    if name.chars().count() > 128 {
        return Err(GlazeError::validation(
            "group name must be 128 characters or fewer",
        ));
    }
    let mut sel: BTreeSet<String> = BTreeSet::new();
    for id in selected {
        if !sel.insert(id.clone()) {
            continue;
        }
        let node = project
            .node(id)
            .ok_or_else(|| GlazeError::not_found(format!("selected node '{id}' does not exist")))?;
        if is_forbidden_group_member(&node.node_type) {
            return Err(GlazeError::validation(format!(
                "node '{}' ({}) is an output/terminal node and cannot be grouped; select its upstream nodes",
                node.id, node.node_type
            )));
        }
    }
    if sel.is_empty() {
        return Err(GlazeError::validation("select at least one node to group"));
    }
    // Refuse to split a layer material away from its layer reference.
    for layer in &project.layers {
        if sel.contains(&layer.material) {
            return Err(GlazeError::validation(format!(
                "node '{}' is used as a layer material and cannot be grouped",
                layer.material
            )));
        }
    }
    let existing_groups: BTreeSet<String> = project.groups.iter().map(|g| g.id.clone()).collect();
    let group_id = unique_name(&slugify(name), &existing_groups);
    let existing_nodes: BTreeSet<String> = project.nodes.iter().map(|n| n.id.clone()).collect();
    let node_id = unique_name(&format!("{group_id}_node"), &existing_nodes);

    let mut internal_conns = Vec::new();
    let mut boundary_in: Vec<(String, String, String, String)> = Vec::new(); // external node, ext port, internal node, int port
    let mut boundary_out: Vec<(String, String, String, String)> = Vec::new(); // internal node, int port, external node, ext port
    for c in &project.connections {
        let from_in = sel.contains(&c.from_node);
        let to_in = sel.contains(&c.to_node);
        if from_in && to_in {
            internal_conns.push(c.clone());
        } else if !from_in && to_in {
            boundary_in.push((
                c.from_node.clone(),
                c.from_port.clone(),
                c.to_node.clone(),
                c.to_port.clone(),
            ));
        } else if from_in && !to_in {
            boundary_out.push((
                c.from_node.clone(),
                c.from_port.clone(),
                c.to_node.clone(),
                c.to_port.clone(),
            ));
        }
    }
    // Default exposed inputs: one per distinct internal target port.
    let reg = active_registry();
    let mut inputs = Vec::new();
    let mut used_in = BTreeSet::new();
    let selected_nodes: Vec<Node> = project
        .nodes
        .iter()
        .filter(|n| sel.contains(&n.id))
        .cloned()
        .collect();
    for (_ext_node, _ext_port, int_node, int_port) in &boundary_in {
        if inputs
            .iter()
            .any(|gp: &GroupPort| &gp.node == int_node && &gp.port == int_port)
        {
            continue;
        }
        let base = if used_in.contains(int_port) {
            format!("{int_node}_{int_port}")
        } else {
            int_port.clone()
        };
        let pname = unique_name(&base, &used_in);
        used_in.insert(pname.clone());
        inputs.push(GroupPort::new(pname, int_node.clone(), int_port.clone()));
    }
    let mut outputs = Vec::new();
    let mut used_out = BTreeSet::new();
    for (int_node, int_port, _ext_node, _ext_port) in &boundary_out {
        if outputs
            .iter()
            .any(|gp: &GroupPort| &gp.node == int_node && &gp.port == int_port)
        {
            continue;
        }
        let base = if used_out.contains(int_port) {
            format!("{int_node}_{int_port}")
        } else {
            int_port.clone()
        };
        let pname = unique_name(&base, &used_out);
        used_out.insert(pname.clone());
        outputs.push(GroupPort::new(pname, int_node.clone(), int_port.clone()));
    }
    // If no boundary connections were found (e.g. a standalone node), expose its
    // unconnected required inputs and all outputs so the group remains useful.
    for n in &selected_nodes {
        if let Some(ports) = node_inputs(project, n, &reg) {
            for p in ports {
                if p.optional {
                    continue;
                }
                let connected = internal_conns
                    .iter()
                    .any(|c| c.to_node == n.id && c.to_port == p.name);
                let exposed = inputs.iter().any(|gp| gp.node == n.id && gp.port == p.name);
                if !connected && !exposed {
                    let base = if used_in.contains(&p.name) {
                        format!("{}_{}", n.id, p.name)
                    } else {
                        p.name.clone()
                    };
                    let pname = unique_name(&base, &used_in);
                    used_in.insert(pname.clone());
                    inputs.push(GroupPort::new(pname, n.id.clone(), p.name.clone()));
                }
            }
        }
        if let Some(ports) = node_outputs(project, n, &reg) {
            for p in ports {
                let existing = outputs
                    .iter()
                    .any(|gp| gp.node == n.id && gp.port == p.name);
                if !existing && boundary_out.is_empty() {
                    let base = if used_out.contains(&p.name) {
                        format!("{}_{}", n.id, p.name)
                    } else {
                        p.name.clone()
                    };
                    let pname = unique_name(&base, &used_out);
                    used_out.insert(pname.clone());
                    outputs.push(GroupPort::new(pname, n.id.clone(), p.name.clone()));
                }
            }
        }
    }
    let def = Group {
        id: group_id.clone(),
        name: name.trim().to_string(),
        description: String::new(),
        inputs: inputs.clone(),
        outputs: outputs.clone(),
        params: Vec::new(),
        nodes: selected_nodes,
        connections: internal_conns,
    };
    let avg_pos = {
        let positions: Vec<[f32; 2]> = project
            .nodes
            .iter()
            .filter(|n| sel.contains(&n.id))
            .filter_map(|n| n.position)
            .collect();
        if positions.is_empty() {
            None
        } else {
            let n = positions.len() as f32;
            Some([
                positions.iter().map(|p| p[0]).sum::<f32>() / n,
                positions.iter().map(|p| p[1]).sum::<f32>() / n,
            ])
        }
    };
    let mut instance = Node::new(node_id.clone(), GROUP_NODE_TYPE);
    instance.group = Some(group_id.clone());
    instance.name = Some(name.trim().to_string());
    instance.position = avg_pos;
    project.groups.push(def);
    project.nodes.retain(|n| !sel.contains(&n.id));
    project.nodes.push(instance);
    let mut new_conns = Vec::new();
    for c in &project.connections {
        if sel.contains(&c.from_node) || sel.contains(&c.to_node) {
            continue;
        }
        new_conns.push(c.clone());
    }
    for (ext_node, ext_port, int_node, int_port) in &boundary_in {
        let gp = inputs
            .iter()
            .find(|gp| &gp.node == int_node && &gp.port == int_port)
            .unwrap();
        new_conns.push(Connection::new(
            ext_node.clone(),
            ext_port.clone(),
            node_id.clone(),
            gp.name.clone(),
        ));
    }
    for (int_node, int_port, ext_node, ext_port) in &boundary_out {
        let gp = outputs
            .iter()
            .find(|gp| &gp.node == int_node && &gp.port == int_port)
            .unwrap();
        new_conns.push(Connection::new(
            node_id.clone(),
            gp.name.clone(),
            ext_node.clone(),
            ext_port.clone(),
        ));
    }
    project.connections = new_conns;
    if validate {
        project.validate_strict()?;
    }
    Ok(CreateGroupResult { group_id, node_id })
}

/// Create a group from a selection of top-level node ids. Boundary connections become
/// exposed ports; internal connections move into the group. Returns the new group id
/// and the id of the group instance node that replaces the selection.
pub fn create_group(
    project: &mut Project,
    selected: &[String],
    name: &str,
) -> Result<CreateGroupResult> {
    create_group_core(project, selected, name, true)
}

/// Create a group from a selection of nodes inside an existing group definition
/// (nested free-form group editing). The new definition is added to the project and
/// the selected nodes are replaced by a group instance inside the parent definition.
pub fn create_group_in_definition(
    project: &mut Project,
    parent_group_id: &str,
    selected: &[String],
    name: &str,
) -> Result<CreateGroupResult> {
    let parent = project
        .groups
        .iter()
        .find(|g| g.id == parent_group_id)
        .cloned()
        .ok_or_else(|| {
            GlazeError::not_found(format!("group '{parent_group_id}' does not exist"))
        })?;
    let mut view = project.clone();
    view.nodes = parent.nodes.clone();
    view.connections = parent.connections.clone();
    view.layers.clear();
    let result = create_group_core(&mut view, selected, name, false)?;
    let existing: BTreeSet<String> = project.groups.iter().map(|g| g.id.clone()).collect();
    let new_defs: Vec<Group> = view
        .groups
        .into_iter()
        .filter(|g| !existing.contains(&g.id))
        .collect();
    let mut inner = new_defs
        .iter()
        .find(|g| g.id == result.group_id)
        .cloned()
        .ok_or_else(|| GlazeError::validation("new nested group definition is missing"))?;
    let sel: BTreeSet<String> = selected.iter().cloned().collect();
    let def = project
        .groups
        .iter_mut()
        .find(|g| g.id == parent_group_id)
        .ok_or_else(|| {
            GlazeError::not_found(format!("group '{parent_group_id}' does not exist"))
        })?;
    def.nodes = view.nodes;
    def.connections = view.connections;
    // Exposed ports and parameters of the parent that target nodes moved into the new
    // inner group are forwarded to the inner group instance so the parent stays valid
    // and keeps its public surface unchanged.
    let mut used_in: BTreeSet<String> = inner.inputs.iter().map(|p| p.name.clone()).collect();
    for gp in &mut def.inputs {
        if !sel.contains(&gp.node) {
            continue;
        }
        let internal_node = gp.node.clone();
        let internal_port = gp.port.clone();
        let name = match inner
            .inputs
            .iter()
            .find(|p| p.node == internal_node && p.port == internal_port)
        {
            Some(p) => p.name.clone(),
            None => {
                let base = unique_name(&internal_port, &used_in);
                used_in.insert(base.clone());
                inner
                    .inputs
                    .push(GroupPort::new(base.clone(), internal_node, internal_port));
                base
            }
        };
        gp.node = result.node_id.clone();
        gp.port = name;
    }
    let mut used_out: BTreeSet<String> = inner.outputs.iter().map(|p| p.name.clone()).collect();
    for gp in &mut def.outputs {
        if !sel.contains(&gp.node) {
            continue;
        }
        let internal_node = gp.node.clone();
        let internal_port = gp.port.clone();
        let name = match inner
            .outputs
            .iter()
            .find(|p| p.node == internal_node && p.port == internal_port)
        {
            Some(p) => p.name.clone(),
            None => {
                let base = unique_name(&internal_port, &used_out);
                used_out.insert(base.clone());
                inner
                    .outputs
                    .push(GroupPort::new(base.clone(), internal_node, internal_port));
                base
            }
        };
        gp.node = result.node_id.clone();
        gp.port = name;
    }
    let mut used_params: BTreeSet<String> = inner.params.iter().map(|p| p.name.clone()).collect();
    for gp in &mut def.params {
        if !sel.contains(&gp.node) {
            continue;
        }
        let internal_node = gp.node.clone();
        let internal_param = gp.param.clone();
        let name = match inner
            .params
            .iter()
            .find(|p| p.node == internal_node && p.param == internal_param)
        {
            Some(p) => p.name.clone(),
            None => {
                let base = unique_name(&internal_param, &used_params);
                used_params.insert(base.clone());
                inner
                    .params
                    .push(GroupParam::new(base.clone(), internal_node, internal_param));
                base
            }
        };
        gp.node = result.node_id.clone();
        gp.param = name;
    }
    for g in new_defs {
        if g.id == inner.id {
            project.groups.push(inner.clone());
        } else {
            project.groups.push(g);
        }
    }
    Ok(result)
}

/// Reproducible flat internal node id for an instance at `path`.
fn flat_internal_id(path: &str, orig: &str) -> String {
    fn fnv1a(bytes: &[u8]) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        for b in bytes {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h
    }
    format!("g{:016x}", fnv1a(format!("{path}/{orig}").as_bytes()))
}

struct LevelResult {
    nodes: Vec<Node>,
    connections: Vec<Connection>,
    outputs: BTreeMap<(String, String), (String, String)>,
    inputs: BTreeMap<(String, String), (String, String)>,
    is_group: BTreeSet<String>,
}

#[allow(clippy::too_many_arguments)]
fn expand_level(
    nodes: &[Node],
    connections: &[Connection],
    path: Option<&str>,
    project: &Project,
    reg: &PluginRegistry,
    overrides: &BTreeMap<String, BTreeMap<String, Json>>,
    skip_targets: &BTreeSet<(String, String)>,
    used: &mut BTreeSet<String>,
) -> Result<LevelResult> {
    let mut result = LevelResult {
        nodes: Vec::new(),
        connections: Vec::new(),
        outputs: BTreeMap::new(),
        inputs: BTreeMap::new(),
        is_group: BTreeSet::new(),
    };
    for node in nodes {
        if node.node_type != GROUP_NODE_TYPE {
            // Keep the original internal node id whenever it is free. This preserves
            // node-id-derived seeds, so expanding a single group gives exactly the same
            // pixels as the ungrouped graph. Only genuine collisions are renamed.
            let fid = if path.is_none() || used.insert(node.id.clone()) {
                node.id.clone()
            } else {
                let mut candidate = flat_internal_id(path.unwrap_or(""), &node.id);
                let mut i = 2;
                while !used.insert(candidate.clone()) {
                    candidate = format!("{}_{}", flat_internal_id(path.unwrap_or(""), &node.id), i);
                    i += 1;
                }
                candidate
            };
            let mut clone = node.clone();
            clone.id = fid.clone();
            clone.group = None;
            if let Some(params) = overrides.get(&node.id) {
                for (k, v) in params {
                    clone.params.insert(k.clone(), v.clone());
                }
            }
            let (ins, outs) = node_ports(project, node, reg).ok_or_else(|| {
                GlazeError::validation(format!(
                    "cannot resolve ports of node '{}' ({}) while expanding groups",
                    node.id, node.node_type
                ))
            })?;
            for p in ins {
                result
                    .inputs
                    .insert((node.id.clone(), p.name.clone()), (fid.clone(), p.name));
            }
            for p in outs {
                result
                    .outputs
                    .insert((node.id.clone(), p.name.clone()), (fid.clone(), p.name));
            }
            result.nodes.push(clone);
            continue;
        }
        // Group instance.
        let gid = node.group.as_deref().ok_or_else(|| {
            GlazeError::validation(format!("group node '{}' has no group reference", node.id))
        })?;
        let def = project
            .groups
            .iter()
            .find(|g| g.id == gid)
            .ok_or_else(|| GlazeError::validation(format!("unknown group '{gid}'")))?;
        result.is_group.insert(node.id.clone());
        let child_path = match path {
            None => node.id.clone(),
            Some(p) => format!("{p}/{}", node.id),
        };
        // Map exposed parameter overrides onto internal node parameters. Overrides
        // arriving from a parent group (format v4 nested exposed parameters) merge
        // with the instance's own values.
        let mut effective_params = node.params.clone();
        if let Some(extra) = overrides.get(&node.id) {
            for (k, v) in extra {
                effective_params.insert(k.clone(), v.clone());
            }
        }
        let mut child_overrides: BTreeMap<String, BTreeMap<String, Json>> = BTreeMap::new();
        for (pname, pval) in &effective_params {
            let gp = def
                .params
                .iter()
                .find(|p| &p.name == pname)
                .ok_or_else(|| {
                    GlazeError::validation(format!(
                        "group '{}' has no exposed parameter '{pname}'",
                        def.name
                    ))
                })?;
            child_overrides
                .entry(gp.node.clone())
                .or_default()
                .insert(gp.param.clone(), pval.clone());
        }
        // Exposed inputs that receive an external connection override any internal
        // connection feeding the same internal input.
        let externally_connected: BTreeSet<String> = connections
            .iter()
            .filter(|c| c.to_node == node.id)
            .map(|c| c.to_port.clone())
            .collect();
        let mut child_skip: BTreeSet<(String, String)> = BTreeSet::new();
        for gp in &def.inputs {
            if externally_connected.contains(&gp.name) {
                child_skip.insert((gp.node.clone(), gp.port.clone()));
            }
        }
        let inner = expand_level(
            &def.nodes,
            &def.connections,
            Some(&child_path),
            project,
            reg,
            &child_overrides,
            &child_skip,
            used,
        )?;
        result.nodes.extend(inner.nodes);
        result.connections.extend(inner.connections);
        for gp in &def.inputs {
            let target = inner
                .inputs
                .get(&(gp.node.clone(), gp.port.clone()))
                .cloned()
                .ok_or_else(|| {
                    GlazeError::validation(format!(
                        "group '{}' exposed input '{}' target is missing during expansion",
                        def.name, gp.name
                    ))
                })?;
            result
                .inputs
                .insert((node.id.clone(), gp.name.clone()), target);
        }
        for gp in &def.outputs {
            let source = inner
                .outputs
                .get(&(gp.node.clone(), gp.port.clone()))
                .cloned()
                .ok_or_else(|| {
                    GlazeError::validation(format!(
                        "group '{}' exposed output '{}' source is missing during expansion",
                        def.name, gp.name
                    ))
                })?;
            result
                .outputs
                .insert((node.id.clone(), gp.name.clone()), source);
        }
    }
    // Level connections.
    for c in connections {
        if skip_targets.contains(&(c.to_node.clone(), c.to_port.clone())) {
            continue;
        }
        let source = result
            .outputs
            .get(&(c.from_node.clone(), c.from_port.clone()))
            .cloned()
            .or_else(|| {
                if result.is_group.contains(&c.from_node) {
                    None
                } else {
                    Some((
                        result
                            .nodes
                            .iter()
                            .find(|n| {
                                n.id == match path {
                                    None => c.from_node.clone(),
                                    Some(_) => c.from_node.clone(),
                                }
                            })
                            .map(|n| n.id.clone())
                            .unwrap_or_else(|| match path {
                                None => c.from_node.clone(),
                                Some(p) => {
                                    // Collision-renamed non-group node: find by original
                                    // id prefix is not reliable, so use hash fallback.
                                    flat_internal_id(p, &c.from_node)
                                }
                            }),
                        c.from_port.clone(),
                    ))
                }
            })
            .ok_or_else(|| {
                GlazeError::validation(format!(
                    "connection references unknown output '{}.{}'",
                    c.from_node, c.from_port
                ))
            })?;
        let target = result
            .inputs
            .get(&(c.to_node.clone(), c.to_port.clone()))
            .cloned()
            .or_else(|| {
                if result.is_group.contains(&c.to_node) {
                    None
                } else {
                    Some((
                        result
                            .nodes
                            .iter()
                            .find(|n| n.id == c.to_node)
                            .map(|n| n.id.clone())
                            .unwrap_or_else(|| match path {
                                None => c.to_node.clone(),
                                Some(p) => flat_internal_id(p, &c.to_node),
                            }),
                        c.to_port.clone(),
                    ))
                }
            })
            .ok_or_else(|| {
                GlazeError::validation(format!(
                    "connection references unknown input '{}.{}'",
                    c.to_node, c.to_port
                ))
            })?;
        result
            .connections
            .push(Connection::new(source.0, source.1, target.0, target.1));
    }
    Ok(result)
}

fn expand_validated(project: &Project, reg: &PluginRegistry) -> Result<Project> {
    let mut used: BTreeSet<String> = project
        .nodes
        .iter()
        .filter(|n| n.node_type != GROUP_NODE_TYPE)
        .map(|n| n.id.clone())
        .collect();
    let level = expand_level(
        &project.nodes,
        &project.connections,
        None,
        project,
        reg,
        &BTreeMap::new(),
        &BTreeSet::new(),
        &mut used,
    )?;
    let mut out = project.clone();
    out.version = CURRENT_VERSION;
    out.nodes = level.nodes;
    out.connections = level.connections;
    out.groups.clear();
    for layer in &mut out.layers {
        if let Some(mask) = &mut layer.mask {
            if let Some((n, p)) = level
                .outputs
                .get(&(mask.from_node.clone(), mask.from_port.clone()))
            {
                mask.from_node = n.clone();
                mask.from_port = p.clone();
            }
        }
    }
    Ok(out)
}

/// Expand every group instance into its internal nodes and connections, deterministically.
/// The returned project has no groups and uses only built-in and plugin node instances.
pub fn expand_groups_with_registry(project: &Project, reg: &PluginRegistry) -> Result<Project> {
    project.validate_strict_with_registry(reg)?;
    expand_validated(project, reg)
}

/// Expand groups using the active plugin registry.
pub fn expand_groups(project: &Project) -> Result<Project> {
    let reg = active_registry();
    expand_groups_with_registry(project, &reg)
}

fn prune_unused_groups(project: &mut Project) {
    loop {
        let mut used: BTreeSet<String> = project
            .nodes
            .iter()
            .filter(|n| n.node_type == GROUP_NODE_TYPE)
            .filter_map(|n| n.group.clone())
            .collect();
        for def in &project.groups {
            for gid in group_refs_in(def) {
                used.insert(gid);
            }
        }
        let before = project.groups.len();
        project.groups.retain(|g| used.contains(&g.id));
        if project.groups.len() == before {
            break;
        }
    }
}

/// Ungroup one top-level group instance, splicing its internal nodes into the top level.
/// Returns the new top-level node ids created by the expansion.
pub fn ungroup(project: &mut Project, node_id: &str) -> Result<Vec<String>> {
    let reg = active_registry();
    let node = project
        .node(node_id)
        .ok_or_else(|| GlazeError::not_found(format!("node '{node_id}' does not exist")))?;
    if node.node_type != GROUP_NODE_TYPE {
        return Err(GlazeError::validation(format!(
            "node '{node_id}' is not a group node"
        )));
    }
    let group_id = node
        .group
        .clone()
        .ok_or_else(|| GlazeError::validation("group node has no group reference"))?;
    if !project.groups.iter().any(|g| g.id == group_id) {
        return Err(GlazeError::not_found(format!(
            "group '{group_id}' does not exist"
        )));
    }
    // Expand just this instance so the new top-level nodes and port mappings are
    // available without touching other top-level nodes.
    let micro = Project {
        groups: project.groups.clone(),
        ..Project::empty(&project.name)
    };
    // Reserve existing top-level ids so spliced internal nodes never collide with
    // nodes that remain in the project.
    let mut used: BTreeSet<String> = project
        .nodes
        .iter()
        .filter(|n| n.id != node_id)
        .map(|n| n.id.clone())
        .collect();
    let expanded = expand_level(
        std::slice::from_ref(node),
        &[],
        None,
        &micro,
        &reg,
        &BTreeMap::new(),
        &BTreeSet::new(),
        &mut used,
    )?;
    let output_map: BTreeMap<(String, String), (String, String)> = expanded
        .outputs
        .iter()
        .filter(|((n, _), _)| n == node_id)
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let input_map: BTreeMap<(String, String), (String, String)> = expanded
        .inputs
        .iter()
        .filter(|((n, _), _)| n == node_id)
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    project.nodes.retain(|n| n.id != node_id);
    let new_ids: Vec<String> = expanded.nodes.iter().map(|n| n.id.clone()).collect();
    project.nodes.extend(expanded.nodes);
    let mut conns = Vec::new();
    for c in &project.connections {
        if c.from_node == node_id || c.to_node == node_id {
            continue;
        }
        conns.push(c.clone());
    }
    for c in &project.connections {
        if c.from_node != node_id && c.to_node != node_id {
            continue;
        }
        let source = if c.from_node == node_id {
            match output_map.get(&(c.from_node.clone(), c.from_port.clone())) {
                Some(m) => m.clone(),
                None => {
                    return Err(GlazeError::validation(format!(
                        "connection references unknown output '{}.{}' of group node '{}'",
                        c.from_node, c.from_port, node_id
                    )))
                }
            }
        } else {
            (c.from_node.clone(), c.from_port.clone())
        };
        let target = if c.to_node == node_id {
            match input_map.get(&(c.to_node.clone(), c.to_port.clone())) {
                Some(m) => m.clone(),
                None => {
                    return Err(GlazeError::validation(format!(
                        "connection references unknown input '{}.{}' of group node '{}'",
                        c.to_node, c.to_port, node_id
                    )))
                }
            }
        } else {
            (c.to_node.clone(), c.to_port.clone())
        };
        conns.push(Connection::new(source.0, source.1, target.0, target.1));
    }
    conns.extend(expanded.connections);
    project.connections = conns;
    for layer in &mut project.layers {
        if let Some(mask) = &mut layer.mask {
            if mask.from_node == node_id {
                if let Some((n, p)) =
                    output_map.get(&(mask.from_node.clone(), mask.from_port.clone()))
                {
                    mask.from_node = n.clone();
                    mask.from_port = p.clone();
                }
            }
        }
    }
    prune_unused_groups(project);
    project.validate_strict()?;
    Ok(new_ids)
}

/// Flatten one group instance into plain built-in/plugin nodes, recursively
/// expanding any nested groups inside it. The instance is removed, its group
/// definitions are pruned when no other instance uses them, and the graph is
/// validated again. Returns the new top-level plain node ids. The evaluated
/// material maps are identical to evaluating the project before flattening.
pub fn flatten_group(project: &mut Project, node_id: &str) -> Result<Vec<String>> {
    let mut all_ids = ungroup(project, node_id)?;
    // `ungroup` expands nested groups recursively; this loop is a safety net for
    // any group instance that could remain inside the spliced nodes.
    let mut guard = 0usize;
    loop {
        guard += 1;
        if guard > 64 {
            return Err(GlazeError::validation(
                "group nesting is too deep to flatten",
            ));
        }
        let nested: Vec<String> = project
            .nodes
            .iter()
            .filter(|n| n.node_type == GROUP_NODE_TYPE && all_ids.contains(&n.id))
            .map(|n| n.id.clone())
            .collect();
        if nested.is_empty() {
            break;
        }
        let mut next = Vec::new();
        for id in nested {
            let ids = ungroup(project, &id)?;
            next.extend(ids);
        }
        all_ids.extend(next);
    }
    all_ids.retain(|id| project.nodes.iter().any(|n| &n.id == id));
    Ok(all_ids)
}

/// Rename a group definition and optionally change its description.
pub fn rename_group(
    project: &mut Project,
    group_id: &str,
    name: &str,
    description: Option<&str>,
) -> Result<()> {
    if name.trim().is_empty() {
        return Err(GlazeError::validation("group name must not be empty"));
    }
    if name.chars().count() > 128 {
        return Err(GlazeError::validation(
            "group name must be 128 characters or fewer",
        ));
    }
    let def = project
        .groups
        .iter_mut()
        .find(|g| g.id == group_id)
        .ok_or_else(|| GlazeError::not_found(format!("group '{group_id}' does not exist")))?;
    def.name = name.trim().to_string();
    if let Some(desc) = description {
        if desc.chars().count() > 1024 {
            return Err(GlazeError::validation(
                "group description must be 1024 characters or fewer",
            ));
        }
        def.description = desc.to_string();
    }
    Ok(())
}

/// Expose one internal port of a group definition. Returns the exposed port name.
pub fn expose_port(
    project: &mut Project,
    group_id: &str,
    is_input: bool,
    node: &str,
    port: &str,
    name: Option<&str>,
) -> Result<String> {
    let reg = active_registry();
    let def = project
        .groups
        .iter()
        .find(|g| g.id == group_id)
        .cloned()
        .ok_or_else(|| GlazeError::not_found(format!("group '{group_id}' does not exist")))?;
    let target = def
        .nodes
        .iter()
        .find(|n| n.id == node)
        .ok_or_else(|| GlazeError::validation(format!("unknown internal node '{node}'")))?;
    let ports = if is_input {
        node_inputs(project, target, &reg)
    } else {
        node_outputs(project, target, &reg)
    }
    .map(|ports| ports.into_iter().map(|p| p.name).collect::<Vec<_>>())
    .unwrap_or_default();
    if !ports.iter().any(|p| p == port) {
        return Err(GlazeError::validation(format!(
            "internal node '{node}' has no {} '{}'",
            if is_input { "input" } else { "output" },
            port
        )));
    }
    let mut inputs = def.inputs.clone();
    let mut outputs = def.outputs.clone();
    let list = if is_input { &mut inputs } else { &mut outputs };
    if let Some(existing) = list.iter().find(|gp| gp.node == node && gp.port == port) {
        return Ok(existing.name.clone());
    }
    let used: BTreeSet<String> = list.iter().map(|gp| gp.name.clone()).collect();
    let base = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(port);
    let exposed_name = unique_name(base, &used);
    if let Some(name) = name {
        if name.trim() != exposed_name {
            return Err(GlazeError::validation(format!(
                "exposed port name '{}' is invalid or already used",
                name.trim()
            )));
        }
    }
    list.push(GroupPort::new(exposed_name.clone(), node, port));
    set_exposed_ports(project, group_id, inputs, outputs)?;
    Ok(exposed_name)
}

/// Remove an exposed input or output from a group definition by its exposed name.
pub fn unexpose_port(
    project: &mut Project,
    group_id: &str,
    is_input: bool,
    exposed_name: &str,
) -> Result<()> {
    let def = project
        .groups
        .iter()
        .find(|g| g.id == group_id)
        .cloned()
        .ok_or_else(|| GlazeError::not_found(format!("group '{group_id}' does not exist")))?;
    let mut inputs = def.inputs.clone();
    let mut outputs = def.outputs.clone();
    let list = if is_input { &mut inputs } else { &mut outputs };
    let before = list.len();
    list.retain(|gp| gp.name != exposed_name);
    if list.len() == before {
        return Err(GlazeError::not_found(format!(
            "group '{}' has no exposed {} '{}'",
            def.name,
            if is_input { "input" } else { "output" },
            exposed_name
        )));
    }
    set_exposed_ports(project, group_id, inputs, outputs)
}

/// Move an exposed input or output to a new position in its list.
pub fn reorder_exposed_ports(
    project: &mut Project,
    group_id: &str,
    is_input: bool,
    exposed_name: &str,
    new_index: usize,
) -> Result<()> {
    let def = project
        .groups
        .iter()
        .find(|g| g.id == group_id)
        .cloned()
        .ok_or_else(|| GlazeError::not_found(format!("group '{group_id}' does not exist")))?;
    let mut inputs = def.inputs.clone();
    let mut outputs = def.outputs.clone();
    let list = if is_input { &mut inputs } else { &mut outputs };
    let Some(pos) = list.iter().position(|gp| gp.name == exposed_name) else {
        return Err(GlazeError::not_found(format!(
            "group '{}' has no exposed {} '{}'",
            def.name,
            if is_input { "input" } else { "output" },
            exposed_name
        )));
    };
    if new_index >= list.len() {
        return Err(GlazeError::validation(format!(
            "index {new_index} is outside the exposed port list (0..{})",
            list.len()
        )));
    }
    let item = list.remove(pos);
    list.insert(new_index, item);
    set_exposed_ports(project, group_id, inputs, outputs)
}

/// Dissolve a group definition: flatten every top-level instance that uses it (or a
/// definition that nests it) into plain nodes and remove the now-unused definition.
/// Returns the new plain top-level node ids.
pub fn dissolve_group(project: &mut Project, group_id: &str) -> Result<Vec<String>> {
    if !project.groups.iter().any(|g| g.id == group_id) {
        return Err(GlazeError::not_found(format!(
            "group '{group_id}' does not exist"
        )));
    }
    // Definitions that reference the target directly or transitively.
    let mut affected: BTreeSet<String> = BTreeSet::new();
    affected.insert(group_id.to_string());
    loop {
        let mut added = false;
        for def in &project.groups {
            if affected.contains(&def.id) {
                continue;
            }
            if group_refs_in(def).iter().any(|r| affected.contains(r)) {
                affected.insert(def.id.clone());
                added = true;
            }
        }
        if !added {
            break;
        }
    }
    let mut before = project.clone();
    let instances: Vec<String> = project
        .nodes
        .iter()
        .filter(|n| n.node_type == GROUP_NODE_TYPE)
        .filter(|n| n.group.as_ref().is_some_and(|g| affected.contains(g)))
        .map(|n| n.id.clone())
        .collect();
    let mut ids = Vec::new();
    for node_id in instances {
        match flatten_group(project, &node_id) {
            Ok(mut flat) => ids.append(&mut flat),
            Err(e) => {
                *project = before;
                return Err(e);
            }
        }
    }
    before = project.clone();
    // Remove the definition and prune definitions that are no longer referenced.
    project.groups.retain(|g| g.id != group_id);
    prune_unused_groups(project);
    if let Err(e) = project.validate_strict() {
        *project = before;
        return Err(e);
    }
    Ok(ids)
}

/// Delete one node from a group definition and keep exposed interfaces consistent:
/// exposed ports and parameters that targeted the node are removed, parent definitions
/// and instance connections to the removed ports are cleaned, and removed parameter
/// overrides are dropped from instances. The group must keep at least one node.
pub fn delete_node_in_group(project: &mut Project, group_id: &str, node_id: &str) -> Result<()> {
    let (removed_inputs, removed_outputs, removed_params) = {
        let def = project
            .groups
            .iter_mut()
            .find(|g| g.id == group_id)
            .ok_or_else(|| GlazeError::not_found(format!("group '{group_id}' does not exist")))?;
        if !def.nodes.iter().any(|n| n.id == node_id) {
            return Err(GlazeError::not_found(format!(
                "node '{node_id}' does not exist in group '{}'",
                def.name
            )));
        }
        if def.nodes.len() <= 1 {
            return Err(GlazeError::validation(
                "a group must contain at least one node; dissolve the group instead",
            ));
        }
        let rin: BTreeSet<String> = def
            .inputs
            .iter()
            .filter(|p| p.node == node_id)
            .map(|p| p.name.clone())
            .collect();
        let rout: BTreeSet<String> = def
            .outputs
            .iter()
            .filter(|p| p.node == node_id)
            .map(|p| p.name.clone())
            .collect();
        let rpar: BTreeSet<String> = def
            .params
            .iter()
            .filter(|p| p.node == node_id)
            .map(|p| p.name.clone())
            .collect();
        def.inputs.retain(|p| p.node != node_id);
        def.outputs.retain(|p| p.node != node_id);
        def.params.retain(|p| p.node != node_id);
        def.nodes.retain(|n| n.id != node_id);
        def.connections
            .retain(|c| c.from_node != node_id && c.to_node != node_id);
        (rin, rout, rpar)
    };
    let mut queue: VecDeque<(String, BTreeSet<String>, BTreeSet<String>, BTreeSet<String>)> =
        VecDeque::new();
    queue.push_back((
        group_id.to_string(),
        removed_inputs,
        removed_outputs,
        removed_params,
    ));
    while let Some((gid, rin, rout, rpar)) = queue.pop_front() {
        let (nodes, connections) = (&mut project.nodes, &mut project.connections);
        for node in nodes.iter_mut() {
            if node.node_type == GROUP_NODE_TYPE && node.group.as_deref() == Some(gid.as_str()) {
                node.params.retain(|k, _| !rpar.contains(k));
            }
        }
        let top_instances: BTreeSet<String> = nodes
            .iter()
            .filter(|n| n.node_type == GROUP_NODE_TYPE && n.group.as_deref() == Some(gid.as_str()))
            .map(|n| n.id.clone())
            .collect();
        connections.retain(|c| {
            !((top_instances.contains(&c.from_node) && rout.contains(&c.from_port))
                || (top_instances.contains(&c.to_node) && rin.contains(&c.to_port)))
        });
        for i in 0..project.groups.len() {
            if project.groups[i].id == gid {
                continue;
            }
            let def = &mut project.groups[i];
            let instances: BTreeSet<String> = def
                .nodes
                .iter()
                .filter(|n| {
                    n.node_type == GROUP_NODE_TYPE && n.group.as_deref() == Some(gid.as_str())
                })
                .map(|n| n.id.clone())
                .collect();
            if instances.is_empty() {
                continue;
            }
            for node in def.nodes.iter_mut() {
                if instances.contains(&node.id) {
                    node.params.retain(|k, _| !rpar.contains(k));
                }
            }
            def.connections.retain(|c| {
                !((instances.contains(&c.from_node) && rout.contains(&c.from_port))
                    || (instances.contains(&c.to_node) && rin.contains(&c.to_port)))
            });
            let mut lost_in = BTreeSet::new();
            def.inputs.retain(|gp| {
                if instances.contains(&gp.node) && rin.contains(&gp.port) {
                    lost_in.insert(gp.name.clone());
                    false
                } else {
                    true
                }
            });
            let mut lost_out = BTreeSet::new();
            def.outputs.retain(|gp| {
                if instances.contains(&gp.node) && rout.contains(&gp.port) {
                    lost_out.insert(gp.name.clone());
                    false
                } else {
                    true
                }
            });
            let mut lost_par = BTreeSet::new();
            def.params.retain(|gp| {
                if instances.contains(&gp.node) && rpar.contains(&gp.param) {
                    lost_par.insert(gp.name.clone());
                    false
                } else {
                    true
                }
            });
            if !lost_in.is_empty() || !lost_out.is_empty() || !lost_par.is_empty() {
                let parent_id = project.groups[i].id.clone();
                queue.push_back((parent_id, lost_in, lost_out, lost_par));
            }
        }
    }
    Ok(())
}

/// List group definitions in a project.
pub fn list_groups(project: &Project) -> Vec<&Group> {
    project.groups.iter().collect()
}
