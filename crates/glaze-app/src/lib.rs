//! # glaze-app
//!
//! Editor document model for Glaze. This crate is the foundation for the interactive
//! editor planned for v0.2.0. It owns the open project, the selected node, dirty
//! tracking and a snapshot based undo/redo stack, and exposes every graph edit as a
//! small, testable method.
//!
//! v0.1.0 ships this crate as a library only. There is no GUI window yet; the native
//! editor shell (live preview, node canvas, parameter inspector) is the v0.2.0
//! milestone. All editing today goes through `.glaze` files, the CLI or the MCP server.

use glaze_core::error::{GlazeError, Result};
use glaze_core::graph::{Connection, Node, Project};
use glaze_core::nodes::node_spec;
use std::collections::BTreeMap;
use serde_json::Value as Json;

/// One open material with undo/redo history and selection.
#[derive(Debug, Clone)]
pub struct Editor {
    project: Project,
    undo_stack: Vec<Project>,
    redo_stack: Vec<Project>,
    saved: Project,
    selected: Option<String>,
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
            max_history: 200,
        }
    }

    /// Current project state.
    pub fn project(&self) -> &Project {
        &self.project
    }

    /// Selected node id, if any.
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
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

    /// Undo the last graph edit. Returns false when there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else { return false };
        self.redo_stack.push(std::mem::replace(&mut self.project, prev));
        self.repair_selection();
        true
    }

    /// Redo the last undone edit. Returns false when there is nothing to redo.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else { return false };
        self.undo_stack.push(std::mem::replace(&mut self.project, next));
        self.repair_selection();
        true
    }

    fn repair_selection(&mut self) {
        if let Some(id) = &self.selected {
            if self.project.node(id).is_none() {
                self.selected = None;
            }
        }
    }

    /// Add a node. Fails if the id is already used or the node type is unknown.
    pub fn add_node(&mut self, node: Node) -> Result<()> {
        if self.project.node(&node.id).is_some() {
            return Err(GlazeError::validation(format!("node '{}' already exists", node.id))
                .with_subject("graph"));
        }
        if node_spec(&node.node_type).is_none() {
            return Err(GlazeError::validation(format!("unknown node type '{}'", node.node_type)));
        }
        self.checkpoint();
        self.project.nodes.push(node);
        Ok(())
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

    /// Set (or add) one parameter value. The value is range and type checked later by
    /// graph validation; this method only requires the node and parameter to exist.
    pub fn set_param(&mut self, node_id: &str, param: &str, value: Json) -> Result<()> {
        let node = self.project.node(node_id).ok_or_else(|| GlazeError::not_found(format!("node '{node_id}' does not exist")))?;
        let spec = node_spec(&node.node_type).ok_or_else(|| GlazeError::validation(format!("unknown node type '{}'", node.node_type)))?;
        if spec.param(param).is_none() {
            return Err(GlazeError::validation(format!(
                "node type '{}' has no parameter '{param}'",
                spec.id
            )));
        }
        self.checkpoint();
        if let Some(node) = self.project.nodes.iter_mut().find(|n| n.id == node_id) {
            node.params.insert(param.to_string(), value);
        }
        Ok(())
    }

    /// Remove an explicit parameter value so the node falls back to its default.
    pub fn reset_param(&mut self, node_id: &str, param: &str) -> Result<()> {
        let node = self.project.node(node_id).ok_or_else(|| GlazeError::not_found(format!("node '{node_id}' does not exist")))?;
        let spec = node_spec(&node.node_type).ok_or_else(|| GlazeError::validation("unknown node type"))?;
        if spec.param(param).is_none() {
            return Err(GlazeError::validation(format!("node type '{}' has no parameter '{param}'", spec.id)));
        }
        if node.params.contains_key(param) {
            self.checkpoint();
            if let Some(node) = self.project.nodes.iter_mut().find(|n| n.id == node_id) {
                node.params.remove(param);
            }
        }
        Ok(())
    }

    /// Rename a node's display label. `None` falls back to the node id.
    pub fn set_label(&mut self, node_id: &str, label: Option<String>) -> Result<()> {
        if self.project.node(node_id).is_none() {
            return Err(GlazeError::not_found(format!("node '{node_id}' does not exist")));
        }
        self.checkpoint();
        if let Some(node) = self.project.nodes.iter_mut().find(|n| n.id == node_id) {
            node.name = label.filter(|s| !s.trim().is_empty());
        }
        Ok(())
    }

    /// Connect an output to an input. Replaces any existing connection into that input.
    pub fn connect(&mut self, from_node: &str, from_port: &str, to_node: &str, to_port: &str) -> Result<()> {
        for (id, _port) in [(from_node, from_port), (to_node, to_port)] {
            if self.project.node(id).is_none() {
                return Err(GlazeError::not_found(format!("node '{id}' does not exist")));
            }
        }
        let from_spec = node_spec(&self.project.node(from_node).unwrap().node_type).unwrap();
        let to_spec = node_spec(&self.project.node(to_node).unwrap().node_type).unwrap();
        if from_spec.output(from_port).is_none() {
            return Err(GlazeError::validation(format!("node '{from_node}' has no output '{from_port}'")));
        }
        if to_spec.input(to_port).is_none() {
            return Err(GlazeError::validation(format!("node '{to_node}' has no input '{to_port}'")));
        }
        self.checkpoint();
        self.project
            .connections
            .retain(|c| !(c.to_node == to_node && c.to_port == to_port));
        self.project.connections.push(Connection::new(from_node, from_port, to_node, to_port));
        Ok(())
    }

    /// Remove the connection feeding an input, if one exists.
    pub fn disconnect(&mut self, to_node: &str, to_port: &str) -> Result<bool> {
        let before = self.project.connections.len();
        let exists = before != 0
            && self.project.connections.iter().any(|c| c.to_node == to_node && c.to_port == to_port);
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
        ed.set_param("roughness_value", "value", json!(0.4)).unwrap();
        assert!(ed.is_dirty());
        assert_eq!(ed.undo_depth(), 1);
        ed.undo();
        assert!(!ed.is_dirty());
        assert_eq!(ed.redo_depth(), 1);
        ed.redo();
        assert!(ed.is_dirty());
        assert_eq!(ed.raw_params("roughness_value").unwrap()["value"], json!(0.4));
        ed.mark_saved();
        assert!(!ed.is_dirty());
    }

    #[test]
    fn edits_validate_and_connect_replaces_input() {
        let mut ed = Editor::new(starter_project("Starter", 128));
        assert!(ed.validate().is_empty());
        ed.add_node(Node::new("extra", "uniform").with_param("value", 0.2)).unwrap();
        ed.connect("extra", "out", "material", "roughness").unwrap();
        assert_eq!(ed.project().connections.iter().filter(|c| c.to_node == "material" && c.to_port == "roughness").count(), 1);
        assert!(ed.validate().is_empty());
        ed.disconnect("material", "roughness").unwrap();
        assert!(!ed.validate().is_empty(), "missing roughness must fail validation");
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
}
