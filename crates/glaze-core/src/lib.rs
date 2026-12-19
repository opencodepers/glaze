//! # glaze-core
//!
//! Core library for **Glaze**, a procedural PBR material authoring studio.
//!
//! - [`graph`]: `.glaze` project format, strict validation and topological ordering.
//! - [`nodes`]: the node library (ports, parameters, docs, validation).
//! - [`eval`]: deterministic graph evaluation to floating point images.
//! - [`image`], [`noise`], [`color`]: image buffers, periodic noise and colour math.
//! - [`tile`]: seamless tiling checks.
//! - [`export`]: PNG map set export, normal conventions and manifest.
//! - [`graphviz`]: deterministic graph illustrations (PNG and SVG).
//! - [`presets`]: built-in example materials and the starter graph.
//!
//! Everything in this crate is CPU only and deterministic: the same project, seed and
//! resolution always produce bit-identical buffers. GPU preview rendering lives in
//! `glaze-render`.

pub mod color;
pub mod error;
pub mod eval;
pub mod export;
pub mod graph;
pub mod graphviz;
pub mod image;
pub mod nodes;
pub mod noise;
pub mod presets;
pub mod tile;

/// Glaze version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Convenience re-exports of the most used types.
pub use error::{ErrorKind, GlazeError, Result};
pub use eval::{evaluate, Evaluation, MaterialMaps, MAP_KEYS};
pub use graph::{load_project, load_validated, parse_project_str, save_project, Connection, Node, Project};
pub use image::Image;
pub use nodes::{node_count, node_spec, node_specs, NodeSpec};
