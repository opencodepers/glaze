//! Material layer stack helpers: editing operations shared by the CLI, MCP tools and
//! the editor, plus deterministic layer blending over the base material.
//!
//! Each layer references a `material` node; the nodes upstream of that material are the
//! layer content. The base material is the `material` node no layer references. Layers
//! blend in array order (first layer over the base, then the next over the result).

use crate::error::{GlazeError, Result};
use crate::eval::MaterialMaps;
use crate::graph::{Connection, Layer, Node, PortRef, Project};
use crate::image::Image;
use crate::nodes::node_spec;

/// Blend modes accepted on layers. `height` derives its per-pixel weight from the
/// height difference between the layer and the accumulated result, then mixes normally.
pub const LAYER_BLEND_MODES: [&str; 8] = [
    "normal", "add", "multiply", "overlay", "screen", "max", "min", "height",
];

pub fn default_mode() -> String {
    "normal".to_string()
}

pub fn default_opacity() -> f32 {
    1.0
}

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
}

/// Parse a mask reference in `node.port` form.
pub fn parse_mask(text: &str) -> Result<PortRef> {
    let text = text.trim();
    let Some((node, port)) = text.rsplit_once('.') else {
        return Err(GlazeError::usage(format!(
            "mask '{text}' must use node.port form, for example wear.out"
        )));
    };
    if node.is_empty() || port.is_empty() {
        return Err(GlazeError::usage(format!(
            "mask '{text}' must use node.port form, for example wear.out"
        )));
    }
    Ok(PortRef::new(node, port))
}

fn check_mask(project: &Project, mask: &PortRef) -> Result<()> {
    let node = project.node(&mask.from_node).ok_or_else(|| {
        GlazeError::not_found(format!("mask node '{}' does not exist", mask.from_node))
    })?;
    let spec = node_spec(&node.node_type)
        .ok_or_else(|| GlazeError::validation(format!("unknown node type '{}'", node.node_type)))?;
    let Some(port) = spec.output(&mask.from_port) else {
        return Err(GlazeError::validation(format!(
            "node '{}' ({}) has no output port '{}'",
            mask.from_node, spec.id, mask.from_port
        )));
    };
    if port.ty != crate::nodes::DataType::Gray {
        return Err(GlazeError::validation(format!(
            "mask '{}.{}' must be a gray output, got color",
            mask.from_node, mask.from_port
        )));
    }
    Ok(())
}

fn check_mode(mode: &str) -> Result<()> {
    if LAYER_BLEND_MODES.contains(&mode) {
        Ok(())
    } else {
        Err(GlazeError::usage(format!(
            "unknown blend mode '{mode}'; valid modes: {}",
            LAYER_BLEND_MODES.join(", ")
        )))
    }
}

fn check_opacity(opacity: f32) -> Result<()> {
    if opacity.is_finite() && (0.0..=1.0).contains(&opacity) {
        Ok(())
    } else {
        Err(GlazeError::usage(format!(
            "layer opacity must be in 0..=1, got {opacity}"
        )))
    }
}

fn unique_node_id(project: &Project, base: &str) -> String {
    if project.node(base).is_none() {
        return base.to_string();
    }
    let mut n = 2;
    loop {
        let id = format!("{base}_{n}");
        if project.node(&id).is_none() {
            return id;
        }
        n += 1;
    }
}

/// Add a layer that uses an existing `material` node.
pub fn add_layer(
    project: &mut Project,
    id: &str,
    name: &str,
    material: &str,
    mode: &str,
    opacity: f32,
    mask: Option<PortRef>,
) -> Result<Layer> {
    if !valid_id(id) {
        return Err(GlazeError::usage(
            "layer id may only contain letters, digits, '_', '-' and '.' (max 64 characters)",
        ));
    }
    if project.layer(id).is_some() {
        return Err(GlazeError::validation(format!(
            "layer '{id}' already exists"
        )));
    }
    let node = project.node(material).ok_or_else(|| {
        GlazeError::not_found(format!("material node '{material}' does not exist"))
    })?;
    if node.node_type != "material" {
        return Err(GlazeError::validation(format!(
            "layer material '{material}' must reference a material node, got '{}'",
            node.node_type
        )));
    }
    if project.layers.iter().any(|l| l.material == material) {
        return Err(GlazeError::validation(format!(
            "material node '{material}' is already referenced by another layer"
        )));
    }
    if project.base_material_node().is_none() {
        return Err(GlazeError::validation(
            "cannot add a layer: there is no unreferenced base material node",
        ));
    }
    check_mode(mode)?;
    check_opacity(opacity)?;
    if let Some(mask) = &mask {
        check_mask(project, mask)?;
    }
    if project.layer(id).is_some() {
        return Err(GlazeError::validation(format!(
            "layer '{id}' already exists"
        )));
    }
    let layer = Layer {
        id: id.to_string(),
        name: name.to_string(),
        material: material.to_string(),
        mode: mode.to_string(),
        opacity,
        muted: false,
        solo: false,
        mask,
    };
    project.layers.push(layer.clone());
    Ok(layer)
}

/// Add a layer with a fresh starter graph (fBm height, colour ramp, uniform roughness,
/// metallic and AO) ending in a new `material` node.
pub fn add_starter_layer(
    project: &mut Project,
    id: &str,
    name: &str,
    mode: &str,
    opacity: f32,
    mask: Option<PortRef>,
) -> Result<Layer> {
    if !valid_id(id) {
        return Err(GlazeError::usage(
            "layer id may only contain letters, digits, '_', '-' and '.' (max 64 characters)",
        ));
    }
    if project.layer(id).is_some() {
        return Err(GlazeError::validation(format!(
            "layer '{id}' already exists"
        )));
    }
    if project.base_material_node().is_none() && project.layers.is_empty() {
        return Err(GlazeError::validation(
            "cannot add a layer: add a base material node first",
        ));
    }
    check_mode(mode)?;
    check_opacity(opacity)?;
    if let Some(mask) = &mask {
        check_mask(project, mask)?;
    }
    let height = unique_node_id(project, &format!("{id}_height"));
    let color = unique_node_id(project, &format!("{id}_base"));
    let rough = unique_node_id(project, &format!("{id}_rough"));
    let metal = unique_node_id(project, &format!("{id}_metal"));
    let ao = unique_node_id(project, &format!("{id}_ao"));
    let material = unique_node_id(project, &format!("{id}_material"));
    project.nodes.push(
        Node::new(&height, "fbm")
            .with_param("scale", 6)
            .with_param("octaves", 4)
            .with_param("seed", 3),
    );
    project.nodes.push(
        Node::new(&color, "color_ramp")
            .with_param("stops", "0:#2a2f38;1:#aeb6c2")
            .with_param("mode", "smooth"),
    );
    project
        .nodes
        .push(Node::new(&rough, "uniform").with_param("value", 0.55));
    project
        .nodes
        .push(Node::new(&metal, "uniform").with_param("value", 0.0));
    project
        .nodes
        .push(Node::new(&ao, "uniform").with_param("value", 1.0));
    project.nodes.push(Node::new(&material, "material"));
    project
        .connections
        .push(Connection::new(&height, "out", &color, "in"));
    project
        .connections
        .push(Connection::new(&height, "out", &material, "height"));
    project
        .connections
        .push(Connection::new(&color, "out", &material, "base_color"));
    project
        .connections
        .push(Connection::new(&rough, "out", &material, "roughness"));
    project
        .connections
        .push(Connection::new(&metal, "out", &material, "metallic"));
    project
        .connections
        .push(Connection::new(&ao, "out", &material, "ao"));
    let layer = Layer {
        id: id.to_string(),
        name: name.to_string(),
        material,
        mode: mode.to_string(),
        opacity,
        muted: false,
        solo: false,
        mask,
    };
    project.layers.push(layer.clone());
    Ok(layer)
}

/// Remove a layer and prune its material node and the nodes used only by that layer graph.
pub fn remove_layer(project: &mut Project, id: &str) -> Result<Layer> {
    let Some(pos) = project.layers.iter().position(|l| l.id == id) else {
        return Err(GlazeError::not_found(format!(
            "layer '{id}' does not exist"
        )));
    };
    let base_id = project.base_material_node().map(|n| n.id.clone());
    let removed = project.layers.remove(pos);

    let reachable = |roots: &[String]| -> std::collections::BTreeSet<String> {
        let mut seen = std::collections::BTreeSet::new();
        let mut stack: Vec<String> = roots.to_vec();
        while let Some(cur) = stack.pop() {
            if !seen.insert(cur.clone()) {
                continue;
            }
            for c in &project.connections {
                if c.to_node == cur {
                    stack.push(c.from_node.clone());
                }
            }
        }
        seen
    };
    let mut keep_roots: Vec<String> = Vec::new();
    if let Some(base) = base_id {
        keep_roots.push(base);
    }
    for l in &project.layers {
        keep_roots.push(l.material.clone());
    }
    for n in &project.nodes {
        if n.node_type.starts_with("pbr_") {
            keep_roots.push(n.id.clone());
        }
    }
    let keep = reachable(&keep_roots);
    let removed_nodes = reachable(std::slice::from_ref(&removed.material));
    let drop: std::collections::BTreeSet<String> =
        removed_nodes.difference(&keep).cloned().collect();
    project.nodes.retain(|n| !drop.contains(&n.id));
    project
        .connections
        .retain(|c| !drop.contains(&c.from_node) && !drop.contains(&c.to_node));
    Ok(removed)
}

/// Move a layer to a new stack index (0 = first layer over the base).
pub fn reorder_layer(project: &mut Project, id: &str, index: usize) -> Result<()> {
    let Some(pos) = project.layers.iter().position(|l| l.id == id) else {
        return Err(GlazeError::not_found(format!(
            "layer '{id}' does not exist"
        )));
    };
    if index >= project.layers.len() {
        return Err(GlazeError::usage(format!(
            "layer index {index} is out of range 0..={}",
            project.layers.len().saturating_sub(1)
        )));
    }
    let layer = project.layers.remove(pos);
    project.layers.insert(index, layer);
    Ok(())
}

/// Partial update of layer properties. `mask = Some(None)` clears the mask.
#[derive(Debug, Default, Clone)]
pub struct LayerPatch {
    pub name: Option<String>,
    pub mode: Option<String>,
    pub opacity: Option<f32>,
    pub mask: Option<Option<PortRef>>,
    pub muted: Option<bool>,
    pub solo: Option<bool>,
}

/// Apply a partial update to one layer.
pub fn set_layer(project: &mut Project, id: &str, patch: LayerPatch) -> Result<Layer> {
    {
        if project.layer(id).is_none() {
            return Err(GlazeError::not_found(format!(
                "layer '{id}' does not exist"
            )));
        }
        if let Some(mode) = &patch.mode {
            check_mode(mode)?;
        }
        if let Some(opacity) = patch.opacity {
            check_opacity(opacity)?;
        }
        if let Some(Some(mask)) = &patch.mask {
            check_mask(project, mask)?;
        }
        if let Some(name) = &patch.name {
            if name.chars().count() > 128 {
                return Err(GlazeError::validation(
                    "layer name must be 128 characters or fewer",
                ));
            }
        }
    }
    let layer = project
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .expect("checked above");
    if let Some(name) = patch.name {
        layer.name = name;
    }
    if let Some(mode) = patch.mode {
        layer.mode = mode;
    }
    if let Some(opacity) = patch.opacity {
        layer.opacity = opacity;
    }
    if let Some(mask) = patch.mask {
        layer.mask = mask;
    }
    if let Some(muted) = patch.muted {
        layer.muted = muted;
    }
    if let Some(solo) = patch.solo {
        layer.solo = solo;
    }
    Ok(layer.clone())
}

fn blend_channel(a: f32, b: f32, mode: &str, eff: f32) -> f32 {
    let f = match mode {
        "normal" => b,
        "add" => (a + b).min(1.0),
        "multiply" => a * b,
        "screen" => 1.0 - (1.0 - a) * (1.0 - b),
        "overlay" => {
            if a < 0.5 {
                2.0 * a * b
            } else {
                1.0 - 2.0 * (1.0 - a) * (1.0 - b)
            }
        }
        "max" => a.max(b),
        "min" => a.min(b),
        _ => b,
    };
    a + (clamp01(f) - a) * eff
}

/// Blend one layer's map set over `base` in place. Normals are mixed as decoded vectors
/// and renormalised; ORM is repacked after the blend.
pub fn blend_layer_into(
    base: &mut MaterialMaps,
    top: &MaterialMaps,
    mode: &str,
    opacity: f32,
    mask: Option<&Image>,
) -> Result<()> {
    let w = base.base_color.width;
    let h = base.base_color.height;
    if top.base_color.width != w || top.base_color.height != h {
        return Err(GlazeError::evaluation(
            "layer maps have a different resolution than the base",
        ));
    }
    if let Some(m) = mask {
        if m.width != w || m.height != h || m.color {
            return Err(GlazeError::evaluation(
                "layer mask must be a gray image at the render resolution",
            ));
        }
    }
    let mode_is_height = mode == "height";
    let mode_name = if mode_is_height { "normal" } else { mode };
    for i in 0..w * h {
        let m = mask.map(|im| im.gray_data()[i]).unwrap_or(1.0);
        let base_h = base.height.gray_data()[i];
        let top_h = top.height.gray_data()[i];
        let mut eff = (opacity * m).clamp(0.0, 1.0);
        if mode_is_height {
            eff = (eff * clamp01(0.5 + (top_h - base_h) * 2.0)).clamp(0.0, 1.0);
        }
        if eff <= 0.0 {
            continue;
        }
        for k in 0..3 {
            let a = base.base_color.rgba_data()[i][k];
            let b = top.base_color.rgba_data()[i][k];
            base.base_color.rgba_data_mut()[i][k] = clamp01(blend_channel(a, b, mode_name, eff));
        }
        for (dst, src) in [
            (&mut base.height, &top.height),
            (&mut base.roughness, &top.roughness),
            (&mut base.metallic, &top.metallic),
            (&mut base.ao, &top.ao),
        ] {
            let a = dst.gray_data()[i];
            let b = src.gray_data()[i];
            dst.gray_data_mut()[i] = clamp01(blend_channel(a, b, mode_name, eff));
        }
        // Normals: mix decoded vectors and renormalise.
        let bn = base.normal.rgba_data()[i];
        let tn = top.normal.rgba_data()[i];
        let mut n = [0.0f32; 3];
        for k in 0..3 {
            let a = bn[k] * 2.0 - 1.0;
            let b = tn[k] * 2.0 - 1.0;
            n[k] = a + (b - a) * eff;
        }
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if len > 1e-8 {
            for k in 0..3 {
                n[k] /= len;
            }
        } else {
            n = [0.0, 0.0, 1.0];
        }
        base.normal.rgba_data_mut()[i] = [
            clamp01(n[0] * 0.5 + 0.5),
            clamp01(n[1] * 0.5 + 0.5),
            clamp01(n[2] * 0.5 + 0.5),
            1.0,
        ];
    }
    base.orm = crate::eval::pack_orm(&base.ao, &base.roughness, &base.metallic, w, h);
    Ok(())
}

/// Result of flattening a layer stack into one baked material node.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FlattenLayersReport {
    /// Id of the new `baked_material` node.
    pub node_id: String,
    /// Number of layers baked into the node.
    pub layer_count: usize,
    /// Number of active (unmuted, and solo when any layer is solo) layers that affect the result.
    pub active_layers: usize,
    /// Graph node count before flattening.
    pub nodes_before: usize,
    /// Graph node count after flattening.
    pub nodes_after: usize,
    /// Connection count before flattening.
    pub connections_before: usize,
    /// Connection count after flattening.
    pub connections_after: usize,
    /// Size of the embedded stack in bytes.
    pub stack_bytes: usize,
    /// True when the project had a timeline animation that was cleared by the bake.
    pub animation_cleared: bool,
}

/// Flatten the whole layer stack into one `baked_material` node.
///
/// The base material, every layer, its mask, opacity and blend mode and every node
/// that feeds them are baked into a single self-contained material node. The
/// project then has one node and no connections or layers. Evaluating the flattened
/// project renders byte-identical maps to the live stack at every resolution.
/// The timeline animation, if any, is cleared because its tracks refer to the
/// replaced nodes; the baked stack keeps the current parameter values.
pub fn flatten_layer_stack(project: &mut Project) -> Result<FlattenLayersReport> {
    if project.layers.is_empty() {
        return Err(GlazeError::validation(
            "project has no layers to flatten; add a layer with `glaze layer add` first",
        ));
    }
    project.validate_strict()?;
    let nodes_before = project.nodes.len();
    let connections_before = project.connections.len();
    let layer_count = project.layers.len();
    let any_solo = project.layers.iter().any(|l| l.solo);
    let active_layers = project
        .layers
        .iter()
        .filter(|l| !l.muted && (!any_solo || l.solo))
        .count();
    let base = project.base_material_node().cloned().ok_or_else(|| {
        GlazeError::validation("no base material node to bake into a flattened material")
    })?;
    let embedded = project.clone();
    let stack_json = serde_json::to_string(&embedded)
        .map_err(|e| GlazeError::evaluation(format!("cannot serialize the layer stack: {e}")))?;
    if stack_json.len() > 4_000_000 {
        return Err(GlazeError::validation(
            "layer stack is too large to bake (limit 4000000 bytes of embedded project JSON)",
        ));
    }
    let animation_cleared = project.animation.is_some();
    let mut node =
        Node::new(base.id.clone(), "baked_material").with_param("stack", stack_json.clone());
    if let Some([x, y]) = base.position {
        node = node.with_position(x, y);
    }
    if let Some(name) = base.name {
        node = node.with_name(name);
    }
    project.nodes = vec![node];
    project.connections.clear();
    project.layers.clear();
    project.groups.clear();
    project.animation = None;
    project.version = crate::graph::CURRENT_VERSION;
    project.validate_strict()?;
    Ok(FlattenLayersReport {
        node_id: base.id,
        layer_count,
        active_layers,
        nodes_before,
        nodes_after: project.nodes.len(),
        connections_before,
        connections_after: project.connections.len(),
        stack_bytes: stack_json.len(),
        animation_cleared,
    })
}
