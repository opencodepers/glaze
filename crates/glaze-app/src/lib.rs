#![allow(
    clippy::collapsible_if,
    clippy::too_many_arguments,
    clippy::bool_assert_comparison,
    clippy::needless_borrow
)]
#![allow(clippy::result_large_err)]
//! # glaze-app
//!
//! Interactive editor for Glaze. The library holds the document model ([`Editor`]) and
//! the native editor shell: a node canvas with pan/zoom and connection editing
//! (`canvas`), the egui/wgpu application window with previews, inspector and error list
//! (`app`), and the export dialog that mirrors the CLI options (`export`).
//!
//! The window is native Rust (wgpu + egui via `eframe`) on Linux, macOS and Windows.
//! Document editing is headless and unit tested; the UI smoke tests and screenshots
//! run under Xvfb with the Mesa llvmpipe software Vulkan adapter.

use glaze_core::error::{GlazeError, Result};
use glaze_core::graph::{Connection, Node, PortRef, Project};
use glaze_core::layers::{self, LayerPatch};
use glaze_core::nodes::node_spec;
use serde_json::Value as Json;
use std::collections::BTreeMap;

pub mod app;
pub mod canvas;
pub mod export;

pub use app::{run_app, run_native_window, AppOptions, AppView, RunStatus};
pub use canvas::{CanvasState, PendingLink};
pub use export::{run_export, ExportSettings, ExportSummary};

/// A validation or evaluation error paired with the node, port and parameter it
/// belongs to, so the editor can link the error list to the graph.
#[derive(Debug, Clone)]
pub struct Problem {
    pub error: GlazeError,
    pub node: Option<String>,
    pub port: Option<String>,
    pub param: Option<String>,
}

impl Problem {
    /// Build a problem from an error, using structured location fields when present
    /// and falling back to parsing the subject (`node '<id>' (...)`) and the
    /// `parameter '<name>'` prefix of the message.
    pub fn from_error(error: GlazeError) -> Self {
        let mut node = error.node.clone();
        let port = error.port.clone();
        let mut param = error.param.clone();
        if node.is_none() {
            if let Some(subject) = &error.subject {
                if let Some(rest) = subject.strip_prefix("node '") {
                    if let Some(end) = rest.find('\'') {
                        node = Some(rest[..end].to_string());
                    }
                }
            }
        }
        if param.is_none() {
            if let Some(rest) = error.message.strip_prefix("parameter '") {
                if let Some(end) = rest.find('\'') {
                    param = Some(rest[..end].to_string());
                }
            }
        }
        Self {
            error,
            node,
            port,
            param,
        }
    }

    /// Short one-line form for the error list.
    pub fn one_line(&self) -> String {
        let mut text = self.error.one_line();
        if let Some(node) = &self.node {
            match &self.port {
                Some(port) => text.push_str(&format!("  ->  {node}.{port}")),
                None => match &self.param {
                    Some(param) => text.push_str(&format!("  ->  {node}.{param}")),
                    None => text.push_str(&format!("  ->  {node}")),
                },
            }
        }
        text
    }

    /// True when the error can be located on a node in the current graph.
    pub fn has_location(&self) -> bool {
        self.node.is_some()
    }
}

/// One open material with undo/redo history and selection.
#[derive(Debug, Clone)]
pub struct Editor {
    project: Project,
    undo_stack: Vec<Project>,
    redo_stack: Vec<Project>,
    saved: Project,
    selected: Option<String>,
    selected_layer: Option<String>,
    max_history: usize,
}

impl Editor {
    /// Open a project for editing. `saved` is the last persisted state; edits mark the
    /// editor dirty until [`Editor::mark_saved`] is called.
    pub fn new(project: Project) -> Self {
        Self {
            saved: project.clone(),
            project,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            selected: None,
            selected_layer: None,
            max_history: 200,
        }
    }

    /// Replace the open project with a fresh one (new/open). Clears history and dirty state.
    pub fn replace_project(&mut self, project: Project) {
        self.saved = project.clone();
        self.project = project;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.selected = None;
        self.selected_layer = None;
    }

    /// Current project state.
    pub fn project(&self) -> &Project {
        &self.project
    }

    /// Selected node id, if any.
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// Selected layer id, if any.
    pub fn selected_layer(&self) -> Option<&str> {
        self.selected_layer.as_deref()
    }

    /// Select a layer (or clear the selection). Selecting a layer also selects its
    /// material node so the canvas and inspector show the layer graph.
    pub fn select_layer(&mut self, id: Option<&str>) -> Result<()> {
        if let Some(id) = id {
            let layer = self
                .project
                .layer(id)
                .ok_or_else(|| GlazeError::not_found(format!("layer '{id}' does not exist")))?;
            let material = layer.material.clone();
            self.selected_layer = Some(id.to_string());
            self.selected = Some(material);
        } else {
            self.selected_layer = None;
        }
        Ok(())
    }

    /// Unique layer id (`layer`, `layer_2`, ...).
    pub fn unique_layer_id(&self) -> String {
        if self.project.layer("layer").is_none() {
            return "layer".to_string();
        }
        let mut n = 2;
        loop {
            let id = format!("layer_{n}");
            if self.project.layer(&id).is_none() {
                return id;
            }
            n += 1;
        }
    }

    /// Add a starter layer (fBm height, colour ramp, uniform channels, material node).
    pub fn add_layer(&mut self) -> Result<String> {
        let id = self.unique_layer_id();
        let name = format!("Layer {}", self.project.layers.len() + 1);
        let before = self.project.clone();
        let layer = layers::add_starter_layer(&mut self.project, &id, &name, "normal", 1.0, None)?;
        self.commit_snapshot(before);
        self.selected_layer = Some(layer.id.clone());
        self.selected = Some(layer.material);
        Ok(id)
    }

    /// Remove a layer and prune its exclusive nodes.
    pub fn remove_layer(&mut self, id: &str) -> Result<()> {
        let before = self.project.clone();
        layers::remove_layer(&mut self.project, id)?;
        self.commit_snapshot(before);
        self.repair_selection();
        Ok(())
    }

    /// Move a layer to a new stack index.
    pub fn reorder_layer(&mut self, id: &str, index: usize) -> Result<()> {
        let before = self.project.clone();
        layers::reorder_layer(&mut self.project, id, index)?;
        self.commit_snapshot(before);
        Ok(())
    }

    /// Rename a layer. Empty text falls back to the layer id.
    pub fn rename_layer(&mut self, id: &str, name: &str) -> Result<()> {
        let before = self.project.clone();
        let patch = LayerPatch {
            name: Some(name.trim().to_string()),
            ..Default::default()
        };
        layers::set_layer(&mut self.project, id, patch)?;
        self.commit_snapshot(before);
        Ok(())
    }

    /// Set a layer blend mode.
    pub fn set_layer_mode(&mut self, id: &str, mode: &str) -> Result<()> {
        let before = self.project.clone();
        layers::set_layer(
            &mut self.project,
            id,
            LayerPatch {
                mode: Some(mode.to_string()),
                ..Default::default()
            },
        )?;
        self.commit_snapshot(before);
        Ok(())
    }

    /// Set a layer opacity 0..=1.
    pub fn set_layer_opacity(&mut self, id: &str, opacity: f32) -> Result<()> {
        let before = self.project.clone();
        layers::set_layer(
            &mut self.project,
            id,
            LayerPatch {
                opacity: Some(opacity),
                ..Default::default()
            },
        )?;
        self.commit_snapshot(before);
        Ok(())
    }

    /// Set or clear a layer blend mask.
    pub fn set_layer_mask(&mut self, id: &str, mask: Option<PortRef>) -> Result<()> {
        let before = self.project.clone();
        layers::set_layer(
            &mut self.project,
            id,
            LayerPatch {
                mask: Some(mask),
                ..Default::default()
            },
        )?;
        self.commit_snapshot(before);
        Ok(())
    }

    /// Mute or unmute a layer.
    pub fn set_layer_muted(&mut self, id: &str, muted: bool) -> Result<()> {
        let before = self.project.clone();
        layers::set_layer(
            &mut self.project,
            id,
            LayerPatch {
                muted: Some(muted),
                ..Default::default()
            },
        )?;
        self.commit_snapshot(before);
        Ok(())
    }

    /// Solo or unsolo a layer.
    pub fn set_layer_solo(&mut self, id: &str, solo: bool) -> Result<()> {
        let before = self.project.clone();
        layers::set_layer(
            &mut self.project,
            id,
            LayerPatch {
                solo: Some(solo),
                ..Default::default()
            },
        )?;
        self.commit_snapshot(before);
        Ok(())
    }

    /// True when the project differs from the last saved state.
    pub fn is_dirty(&self) -> bool {
        self.project != self.saved
    }

    /// Record the current state as saved and clear the dirty flag.
    pub fn mark_saved(&mut self) {
        self.saved = self.project.clone();
    }

    /// Number of undo steps available.
    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    /// Number of redo steps available.
    pub fn redo_depth(&self) -> usize {
        self.redo_stack.len()
    }

    /// Validation errors of the current graph, linked to nodes, ports and parameters.
    pub fn problems(&self) -> Vec<Problem> {
        self.project
            .validate()
            .into_iter()
            .map(Problem::from_error)
            .collect()
    }

    /// Validation errors of the current graph.
    pub fn validate(&self) -> Vec<GlazeError> {
        self.project.validate()
    }

    /// Select a node. Selecting `None` clears the selection.
    pub fn select(&mut self, id: Option<&str>) -> Result<()> {
        if let Some(id) = id {
            if self.project.node(id).is_none() {
                return Err(GlazeError::not_found(format!("node '{id}' does not exist")));
            }
        }
        self.selected = id.map(|s| s.to_string());
        Ok(())
    }

    fn checkpoint(&mut self) {
        self.undo_stack.push(self.project.clone());
        if self.undo_stack.len() > self.max_history {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    /// Push a snapshot taken before a continuous interaction (for example a canvas
    /// drag or a slider drag) onto the undo stack, but only if the project changed.
    pub fn commit_snapshot(&mut self, before: Project) {
        if before != self.project {
            self.undo_stack.push(before);
            if self.undo_stack.len() > self.max_history {
                self.undo_stack.remove(0);
            }
            self.redo_stack.clear();
        }
    }

    /// Undo the last graph edit. Returns false when there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack
            .push(std::mem::replace(&mut self.project, prev));
        self.repair_selection();
        true
    }

    /// Redo the last undone edit. Returns false when there is nothing to redo.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack
            .push(std::mem::replace(&mut self.project, next));
        self.repair_selection();
        true
    }

    fn repair_selection(&mut self) {
        if let Some(id) = &self.selected {
            if self.project.node(id).is_none() {
                self.selected = None;
            }
        }
        if let Some(id) = &self.selected_layer {
            if self.project.layer(id).is_none() {
                self.selected_layer = None;
            }
        }
    }

    /// Add a node. Fails if the id is already used or the node type is unknown.
    pub fn add_node(&mut self, node: Node) -> Result<()> {
        if self.project.node(&node.id).is_some() {
            return Err(
                GlazeError::validation(format!("node '{}' already exists", node.id))
                    .with_subject("graph"),
            );
        }
        if node_spec(&node.node_type).is_none() {
            return Err(GlazeError::validation(format!(
                "unknown node type '{}'",
                node.node_type
            )));
        }
        self.checkpoint();
        self.project.nodes.push(node);
        Ok(())
    }

    /// Generate a unique node id for a node type (`<type>`, `<type>_2`, ...).
    pub fn unique_node_id(&self, node_type: &str) -> String {
        let base = node_type.replace('-', "_");
        if self.project.node(&base).is_none() {
            return base;
        }
        let mut n = 2;
        loop {
            let id = format!("{base}_{n}");
            if self.project.node(&id).is_none() {
                return id;
            }
            n += 1;
        }
    }

    /// Remove a node and all connections that touch it.
    pub fn remove_node(&mut self, id: &str) -> Result<()> {
        if self.project.node(id).is_none() {
            return Err(GlazeError::not_found(format!("node '{id}' does not exist")));
        }
        self.checkpoint();
        self.project.nodes.retain(|n| n.id != id);
        self.project
            .connections
            .retain(|c| c.from_node != id && c.to_node != id);
        self.repair_selection();
        Ok(())
    }

    fn check_param_target(&self, node_id: &str, param: &str) -> Result<()> {
        let node = self
            .project
            .node(node_id)
            .ok_or_else(|| GlazeError::not_found(format!("node '{node_id}' does not exist")))?;
        let spec = node_spec(&node.node_type).ok_or_else(|| {
            GlazeError::validation(format!("unknown node type '{}'", node.node_type))
        })?;
        if spec.param(param).is_none() {
            return Err(GlazeError::validation(format!(
                "node type '{}' has no parameter '{param}'",
                spec.id
            )));
        }
        Ok(())
    }

    /// Set (or add) one parameter value and record an undo checkpoint. The value is
    /// range and type checked later by graph validation; this method only requires the
    /// node and parameter to exist.
    pub fn set_param(&mut self, node_id: &str, param: &str, value: Json) -> Result<()> {
        self.check_param_target(node_id, param)?;
        self.checkpoint();
        if let Some(node) = self.project.nodes.iter_mut().find(|n| n.id == node_id) {
            node.params.insert(param.to_string(), value);
        }
        Ok(())
    }

    /// Set one parameter value without recording history. Used for live dragging; pair
    /// it with [`Editor::commit_snapshot`] when the interaction ends.
    pub fn set_param_live(&mut self, node_id: &str, param: &str, value: Json) -> Result<()> {
        self.check_param_target(node_id, param)?;
        if let Some(node) = self.project.nodes.iter_mut().find(|n| n.id == node_id) {
            node.params.insert(param.to_string(), value);
        }
        Ok(())
    }

    /// Remove an explicit parameter value so the node falls back to its default.
    pub fn reset_param(&mut self, node_id: &str, param: &str) -> Result<()> {
        self.check_param_target(node_id, param)?;
        let has = self
            .project
            .node(node_id)
            .map(|n| n.params.contains_key(param))
            .unwrap_or(false);
        if has {
            self.checkpoint();
            if let Some(node) = self.project.nodes.iter_mut().find(|n| n.id == node_id) {
                node.params.remove(param);
            }
        }
        Ok(())
    }

    /// Change a node's display label. `None` falls back to the node id.
    pub fn set_label(&mut self, node_id: &str, label: Option<String>) -> Result<()> {
        if self.project.node(node_id).is_none() {
            return Err(GlazeError::not_found(format!(
                "node '{node_id}' does not exist"
            )));
        }
        self.checkpoint();
        if let Some(node) = self.project.nodes.iter_mut().find(|n| n.id == node_id) {
            node.name = label.filter(|s| !s.trim().is_empty());
        }
        Ok(())
    }

    /// Move a node on the editor canvas (records an undo checkpoint).
    pub fn move_node(&mut self, node_id: &str, x: f32, y: f32) -> Result<()> {
        if self.project.node(node_id).is_none() {
            return Err(GlazeError::not_found(format!(
                "node '{node_id}' does not exist"
            )));
        }
        if !x.is_finite() || !y.is_finite() {
            return Err(GlazeError::validation(
                "position must contain finite numbers",
            ));
        }
        self.checkpoint();
        if let Some(node) = self.project.nodes.iter_mut().find(|n| n.id == node_id) {
            node.position = Some([x, y]);
        }
        Ok(())
    }

    /// Move a node without recording history (canvas drag in progress).
    pub fn set_node_position_live(&mut self, node_id: &str, x: f32, y: f32) {
        if x.is_finite() && y.is_finite() {
            if let Some(node) = self.project.nodes.iter_mut().find(|n| n.id == node_id) {
                node.position = Some([x, y]);
            }
        }
    }

    /// Connect an output to an input. Replaces any existing connection into that input.
    pub fn connect(
        &mut self,
        from_node: &str,
        from_port: &str,
        to_node: &str,
        to_port: &str,
    ) -> Result<()> {
        for (id, _port) in [(from_node, from_port), (to_node, to_port)] {
            if self.project.node(id).is_none() {
                return Err(GlazeError::not_found(format!("node '{id}' does not exist")));
            }
        }
        let from_spec = node_spec(&self.project.node(from_node).unwrap().node_type).unwrap();
        let to_spec = node_spec(&self.project.node(to_node).unwrap().node_type).unwrap();
        if from_spec.output(from_port).is_none() {
            return Err(GlazeError::validation(format!(
                "node '{from_node}' has no output '{from_port}'"
            )));
        }
        if to_spec.input(to_port).is_none() {
            return Err(GlazeError::validation(format!(
                "node '{to_node}' has no input '{to_port}'"
            )));
        }
        self.checkpoint();
        self.project
            .connections
            .retain(|c| !(c.to_node == to_node && c.to_port == to_port));
        self.project
            .connections
            .push(Connection::new(from_node, from_port, to_node, to_port));
        Ok(())
    }

    /// Remove the connection feeding an input, if one exists.
    pub fn disconnect(&mut self, to_node: &str, to_port: &str) -> Result<bool> {
        let before = self.project.connections.len();
        let exists = before != 0
            && self
                .project
                .connections
                .iter()
                .any(|c| c.to_node == to_node && c.to_port == to_port);
        if !exists {
            return Ok(false);
        }
        self.checkpoint();
        self.project
            .connections
            .retain(|c| !(c.to_node == to_node && c.to_port == to_port));
        Ok(true)
    }

    /// Change the preferred render resolution.
    pub fn set_resolution(&mut self, resolution: u32) -> Result<()> {
        if self.project.resolution == resolution {
            return Ok(());
        }
        self.checkpoint();
        self.project.resolution = resolution;
        Ok(())
    }

    /// Change the master seed.
    pub fn set_seed(&mut self, seed: u64) -> Result<()> {
        if self.project.seed == seed {
            return Ok(());
        }
        self.checkpoint();
        self.project.seed = seed;
        Ok(())
    }

    /// Rename the material.
    pub fn set_name(&mut self, name: &str) -> Result<()> {
        if name.trim().is_empty() {
            return Err(GlazeError::validation("name must not be empty"));
        }
        if self.project.name == name {
            return Ok(());
        }
        self.checkpoint();
        self.project.name = name.to_string();
        Ok(())
    }

    /// Parameter values currently stored on a node (defaults are not materialised).
    pub fn raw_params(&self, node_id: &str) -> Option<&BTreeMap<String, Json>> {
        self.project.node(node_id).map(|n| &n.params)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glaze_core::presets::starter_project;
    use serde_json::json;

    #[test]
    fn undo_redo_and_dirty_tracking() {
        let mut ed = Editor::new(starter_project("Starter", 128));
        assert!(!ed.is_dirty());
        ed.set_param("roughness_value", "value", json!(0.4))
            .unwrap();
        assert!(ed.is_dirty());
        assert_eq!(ed.undo_depth(), 1);
        ed.undo();
        assert!(!ed.is_dirty());
        assert_eq!(ed.redo_depth(), 1);
        ed.redo();
        assert!(ed.is_dirty());
        assert_eq!(
            ed.raw_params("roughness_value").unwrap()["value"],
            json!(0.4)
        );
        ed.mark_saved();
        assert!(!ed.is_dirty());
    }

    #[test]
    fn edits_validate_and_connect_replaces_input() {
        let mut ed = Editor::new(starter_project("Starter", 128));
        assert!(ed.validate().is_empty());
        ed.add_node(Node::new("extra", "uniform").with_param("value", 0.2))
            .unwrap();
        ed.connect("extra", "out", "material", "roughness").unwrap();
        assert_eq!(
            ed.project()
                .connections
                .iter()
                .filter(|c| c.to_node == "material" && c.to_port == "roughness")
                .count(),
            1
        );
        assert!(ed.validate().is_empty());
        ed.disconnect("material", "roughness").unwrap();
        assert!(
            !ed.validate().is_empty(),
            "missing roughness must fail validation"
        );
        ed.undo();
        assert!(ed.validate().is_empty());
        ed.undo();
        assert_eq!(ed.project().node("extra").is_some(), true);
        assert!(ed.remove_node("extra").is_ok());
        assert!(ed.select(Some("extra")).is_err());
    }

    #[test]
    fn duplicate_or_unknown_edits_are_rejected_without_history() {
        let mut ed = Editor::new(starter_project("Starter", 128));
        let before = ed.undo_depth();
        assert!(ed.add_node(Node::new("material", "uniform")).is_err());
        assert!(ed.add_node(Node::new("x", "not_a_node")).is_err());
        assert!(ed.set_param("missing", "value", json!(1)).is_err());
        assert_eq!(ed.undo_depth(), before);
    }

    #[test]
    fn problems_link_validation_errors_to_nodes_ports_and_params() {
        let mut ed = Editor::new(starter_project("Starter", 128));
        ed.disconnect("material", "roughness").unwrap();
        let problems = ed.problems();
        let missing = problems
            .iter()
            .find(|p| p.error.message.contains("missing input 'roughness'"))
            .expect("missing roughness problem");
        assert_eq!(missing.node.as_deref(), Some("material"));
        assert_eq!(missing.port.as_deref(), Some("roughness"));
        assert!(missing.has_location());
        assert!(missing.one_line().contains("material.roughness"));

        let mut ed = Editor::new(starter_project("Starter", 128));
        ed.set_param("roughness_value", "value", json!(9.0))
            .unwrap();
        let problems = ed.problems();
        let range = problems
            .iter()
            .find(|p| p.error.message.contains("outside the allowed range"))
            .expect("range problem");
        assert_eq!(range.node.as_deref(), Some("roughness_value"));
        assert_eq!(range.param.as_deref(), Some("value"));

        let mut ed = Editor::new(starter_project("Starter", 128));
        ed.add_node(Node::new("badport", "uniform")).unwrap();
        ed.connect("badport", "out", "material", "ao").unwrap();
        // Force a bogus connection entry to check validation location.
        let mut project = ed.project().clone();
        project
            .connections
            .push(Connection::new("badport", "nope", "material", "base_color"));
        let ed = Editor::new(project);
        let problems = ed.problems();
        let port = problems
            .iter()
            .find(|p| p.error.message.contains("has no output port 'nope'"))
            .expect("bad output port problem");
        assert_eq!(port.node.as_deref(), Some("badport"));
        assert_eq!(port.port.as_deref(), Some("nope"));
    }

    #[test]
    fn move_node_and_live_commit_coalesce_history() {
        let mut ed = Editor::new(starter_project("Starter", 128));
        let before = ed.project().clone();
        ed.set_node_position_live("material", 10.0, 20.0);
        ed.set_node_position_live("material", 30.0, 40.0);
        assert_eq!(ed.undo_depth(), 0);
        ed.commit_snapshot(before);
        assert_eq!(ed.undo_depth(), 1);
        assert_eq!(
            ed.project().node("material").unwrap().position,
            Some([30.0, 40.0])
        );
        ed.undo();
        assert_eq!(ed.project().node("material").unwrap().position, None);
        assert!(ed.move_node("material", 5.0, 6.0).is_ok());
        assert_eq!(ed.undo_depth(), 1);
        assert!(ed.move_node("material", f32::NAN, 0.0).is_err());
    }

    #[test]
    fn unique_node_id_and_replace_project_reset_state() {
        let mut ed = Editor::new(starter_project("Starter", 128));
        assert_eq!(ed.unique_node_id("uniform"), "uniform");
        ed.add_node(Node::new("uniform", "uniform")).unwrap();
        assert_eq!(ed.unique_node_id("uniform"), "uniform_2");
        ed.select(Some("uniform")).unwrap();
        ed.replace_project(starter_project("Other", 64));
        assert!(!ed.is_dirty());
        assert_eq!(ed.selected(), None);
        assert_eq!(ed.undo_depth(), 0);
    }
}
