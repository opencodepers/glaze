#![allow(
    clippy::result_large_err,
    clippy::too_many_arguments,
    clippy::needless_range_loop,
    clippy::type_complexity,
    clippy::excessive_precision,
    clippy::let_unit_value,
    clippy::bool_assert_comparison,
    clippy::unnecessary_cast,
    clippy::manual_clamp,
    clippy::manual_range_contains,
    clippy::needless_return,
    clippy::collapsible_if,
    clippy::collapsible_else_if,
    clippy::redundant_closure,
    clippy::map_clone
)]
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

pub mod animation;
pub mod bake;
pub mod batch;
pub mod builtin_library;
pub mod channel_pack;
pub mod color;
pub mod design;
pub mod error;
pub mod eval;
pub mod eval_cache;
pub mod export;
pub mod export_preset;
pub mod graph;
pub mod graphops;
pub mod graphviz;
pub mod histogram;
pub mod groups;
pub mod image;
pub mod image_cache;
pub mod image_input;
pub mod layers;
pub mod library;
pub mod mesh_bake;
pub mod mesh_uv_bake;
pub mod nodes;
pub mod noise;
pub mod packs;
pub mod plugins;
pub mod presets;
pub mod profile;
pub mod queue;
pub mod queue_dist;
pub mod recipe_spec;
pub mod reuse;
pub mod script;
pub mod stream_maps;
pub mod tile;

/// Glaze version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Convenience re-exports of the most used types.
pub use animation::{
    apply_animation, evaluate_animated, sample_track, Animation, AnimationTrack, Keyframe,
    INTERPOLATIONS,
};
pub use bake::{
    bake_file, bake_file_names, bake_maps, bake_project, BakeFile, BakeFormat, BakeMapInfo,
    BakePreset, BakeReport, BakeRequest, BAKE_MAPS, BAKE_SIZES, EXR_TILE_SIZE,
};
pub use design::{
    builtin_recipe_spec, catalog_json, design, design_variant, parse_prompt, recipe, recipe_json,
    run_design_batch, save_variant_to_library, BatchFileHash, BatchPromptReport,
    BatchVariantReport, BlendInfo, DesignBatchReport, DesignResult, DesignSummary, DesignVariant,
    Finish, ParsedPrompt, Recipe, RECIPES, NOISE_FAMILIES,
};
pub use recipe_spec::{
    build_spec_project, export_recipe_spec, install_recipe_file, load_custom_recipes,
    load_recipe_catalog, parse_recipe_str, parse_recipe_value, recipes_dir, remove_recipe,
    spec_json, validate_recipe, validate_recipe_file, BindingContext, KeywordSlots, RecipeCatalog,
    RecipeIssue, RecipeSpec, TemplateConnection, TemplateGraph, TemplateNode, RECIPES_DIR,
    RECIPE_FORMAT, RECIPE_VERSION,
};
pub use recipe_spec::{
    build_recipe_variation, load_recipe_source, run_recipe_variations, variation_params,
    variation_seed, RecipeVariationChange, RecipeVariationFile, RecipeVariationOutput,
    RecipeVariations, RecipeVariationsReport, VariationRange,
};
pub use tile::{seam_check_images, seam_check_maps, seam_check_selected, SeamMapReport, SeamOverall, SeamReport, SEAM_DIFF_THRESHOLD};
pub use histogram::{
    auto_levels_points, histogram_image, histogram_report, image_percentile, map_histogram,
    map_histograms, material_map_image, validate_histogram_bins, HistogramReport, MapHistogram,
    HISTOGRAM_DEFAULT_BINS, HISTOGRAM_MAX_BINS,
};

pub use export_preset::{
    apply_export_preset, find_export_preset, list_export_presets, remove_export_preset,
    save_export_preset, validate_export_preset, validate_export_presets, ExportPresetApplyReport,
    NamedExportPreset,
};
pub use channel_pack::{
    encode_channel_pack_png, render_channel_pack, render_project_channel_pack, ChannelPack,
    ChannelPackResult, ChannelSource, PackedChannelInfo, CHANNEL_PACK_CHANNELS, CHANNEL_PACK_MAPS,
};
pub use error::{ErrorKind, GlazeError, Result};
pub use eval::{
    evaluate, evaluate_streamed_maps, ChannelInfo, Evaluation, MaterialMaps, StreamedEvaluation,
    CHANNEL_NAMES, MAP_KEYS,
};
pub use export::{
    export_channel_set, export_preset, export_streamed_map_set, preset_file_names,
    write_streamed_packed_png, ChannelExportReport, ChannelFile, ExportPreset, PresetFile,
    PresetReport,
};
pub use graph::{
    load_project, load_validated, parse_project_str, save_project, Connection, Layer, Node,
    PortRef, Project,
};
pub use groups::{create_group, expand_groups, ungroup, Group, GroupParam, GroupPort};
pub use graphops::{
    collapse_nodes, tidy_project, unused_nodes, CollapseReport, TidyReport, UnusedNode,
    UnusedReport,
};
pub use image::Image;
pub use profile::{
    evaluation_map_hashes, map_sample_sha256, profile_project, profile_project_with_evaluation,
    profile_project_with_evaluation_and_threads, profile_project_with_threads, select_map_hashes,
    validate_map_keys, Hotspot, MapHash, NodeProfile, ProfileReport,
};
pub use image_cache::{
    cached_image_bytes, clear_image_cache, default_image_cache_dir, default_image_cache_max_bytes,
    image_cache_info, load_cached_image, sha256_file_hex, store_cached_image, ImageCacheCleared,
    ImageCacheConfig, ImageCacheInfo,
};
pub use mesh_bake::{
    bake_mesh_ao, bake_mesh_ao_with_stats, compute_vertex_ao, load_obj, parse_obj,
    validate_ao_params, ImportedMesh, MeshAoStats,
};
pub use plugins::{
    active_registry, expand_plugins, validate_plugin_file, PluginRegistry, PluginSpec,
};
pub mod interchange;
pub use builtin_library::{
    builtin_library_dir, builtin_materials, builtin_pack_dir, export_builtin_project,
    load_builtin_project, search_builtin, validate_builtin_pack, BuiltinMaterial,
    BUILTIN_LIBRARY_ID,
};
pub use interchange::{
    default_encoding, encode_raster, export_target, image_to_raster, import_material,
    linear_to_srgb, pack_raster, planned_file_names, raster_for_map, read_material_description,
    resolve_encoding, srgb_to_linear, ColorSpaceMode, ExportReport, ExportRequest, ExportTarget,
    ExportedFile, ImageFormat, MapEncoding, MaterialDescription, Raster,
};
pub use layers::LAYER_BLEND_MODES;
pub use library::SavedDesignVariant;
pub use nodes::{node_count, node_spec, node_specs, NodeSpec};
pub use reuse::{
    apply_preset, apply_preset_to_file, export_preset_file, extract_graph_preset,
    extract_material_preset, find_preset, import_preset, list_presets, load_preset_file,
    parse_preset_str, preset_slug, preset_to_json, remove_preset, resolve_reuse_dir, save_preset,
    summary_of, validate_preset, ApplyReport, PresetKind, PresetSummary, ReusePreset, REUSE_DIR,
    REUSE_EXTENSION, REUSE_FORMAT, REUSE_VERSION,
};
pub use script::{parse_script, ScriptProgram, SCRIPT_API};
