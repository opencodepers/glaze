#!/usr/bin/env bash
# Documentation checks used by CI: required files, local Markdown links,
# tutorial count and API coverage of key public entry points.
set -euo pipefail
cd "$(dirname "$0")/.."

required=(
  README.md docs/README.md docs/USER_GUIDE.md docs/FORMAT.md docs/API.md
  docs/MIGRATION.md docs/TUTORIALS.md docs/PARITY.md docs/NODES.md docs/MCP.md docs/CACHE.md
  docs/CLI.md docs/LIBRARY.md docs/BATCH.md docs/EXPORT.md docs/GROUPS.md docs/LAYERS.md
  docs/PLUGINS.md docs/PACKS.md docs/EVALUATION.md docs/DESIGN.md docs/PROMPTS.md docs/RECIPES.md docs/ROADMAP.md docs/CHANGELOG.md docs/PERFORMANCE.md
  docs/PROGRESS.md docs/ANIMATION.md docs/REUSE.md docs/PROFILING.md docs/releases/v1.6.0.md docs/releases/v1.7.0.md docs/releases/v1.8.0.md docs/releases/v1.9.0.md docs/releases/v2.0.0.md docs/releases/v2.1.0.md docs/releases/v2.2.0.md docs/releases/v2.3.0.md docs/releases/v2.4.0.md docs/releases/v2.5.0.md docs/releases/v2.6.0.md docs/releases/v2.7.0.md docs/releases/v2.8.0.md docs/releases/v2.9.0.md docs/releases/v3.0.0.md docs/releases/v3.1.0.md docs/releases/v3.2.0.md docs/releases/v3.3.0.md docs/releases/v3.4.0.md docs/releases/v3.5.0.md docs/releases/v3.6.0.md docs/releases/v3.7.0.md docs/releases/v3.8.0.md docs/releases/v3.9.0.md docs/BENCHMARKS.md benchmarks/baseline.json benchmarks/4k.json
  benchmarks/preview3d-v1.6.0.json benchmarks/v170.json benchmarks/v180.json benchmarks/v190.json benchmarks/v200.json benchmarks/v210.json benchmarks/v220.json benchmarks/v230.json benchmarks/v240.json benchmarks/v250.json benchmarks/v260.json benchmarks/v270.json benchmarks/v280.json benchmarks/v290.json benchmarks/v300.json benchmarks/v310.json benchmarks/v320.json benchmarks/v330.json benchmarks/v340.json benchmarks/v350.json benchmarks/v360.json benchmarks/v370.json benchmarks/v380.json benchmarks/v390.json
)
for f in "${required[@]}"; do
  test -s "$f" || { echo "missing required doc or benchmark file: $f"; exit 1; }
done

for f in docs/USER_GUIDE.md docs/FORMAT.md docs/API.md docs/MIGRATION.md docs/TUTORIALS.md docs/PARITY.md docs/REUSE.md README.md docs/README.md; do
  grep -q 'Glaze' "$f" || { echo "$f does not look like a Glaze document"; exit 1; }
done

python3 - <<'PY'
import re, os, pathlib, sys
files = [pathlib.Path('README.md')] + sorted(pathlib.Path('docs').glob('*.md'))
bad = []
for f in files:
    text = f.read_text(encoding='utf-8')
    for m in re.finditer(r'\[[^\]]*\]\(([^)]+)\)', text):
        target = m.group(1).strip()
        if target.startswith(('http://', 'https://', 'mailto:', '#')):
            continue
        target = target.split('#', 1)[0]
        if not target or '<' in target or '{' in target:
            continue
        if target.startswith('/'):
            p = pathlib.Path('.' + target)
        else:
            p = (f.parent / target).resolve()
        if not p.exists():
            bad.append(f"{f}: {target}")
if bad:
    print('Broken local Markdown links:')
    for b in bad:
        print(' ', b)
    sys.exit(1)
tutorials = pathlib.Path('docs/TUTORIALS.md').read_text(encoding='utf-8')
count = len(re.findall(r'^## Tutorial \d+', tutorials, re.M))
if count < 4:
    print(f'docs/TUTORIALS.md needs at least 4 tutorials, found {count}')
    sys.exit(1)
api = pathlib.Path('docs/API.md').read_text(encoding='utf-8')
for symbol in ['evaluate', 'load_project', 'migrate_project_str', 'scan_library', 'export_library_pack', 'rate_entry', 'run_batch_file_with_options', 'export_target', 'serve_stdio', 'flatten_group', 'install_bundled_pack', 'apply_node_preset', 'write_text_atomic', 'IncrementalEvaluator', 'shape_curve', 'flood_fill_random', 'write_recovery', 'ChannelInfo', 'export_channel_set', 'ExportPreset', 'export_preset', 'render_mesh_preview', 'Preview3dSettings', 'custom_function', 'slope_blur', 'non_uniform_blur', 'quantize', 'apply_animation', 'evaluate_animated', 'sample_track', 'builtin_materials', 'search_builtin', 'load_builtin_project', 'export_builtin_project', 'validate_builtin_pack', 'export_mesh_obj', 'export_mesh_gltf', 'parse_batch_str', 'load_batch_file', 'displacement_strength', 'mesh_density', 'extract_material_preset', 'extract_graph_preset', 'apply_preset', 'apply_preset_to_file', 'validate_preset', 'list_presets', 'save_preset', 'import_preset', 'export_preset_file', 'resolve_reuse_dir', 'preset_slug', 'sample_curve', 'evaluate_project', 'MemoryReport', 'process_peak_rss_kb', 'material_map_bytes', 'write_tiled_preview_png', 'DeviceEvaluation', 'EvaluationBackend', 'EvalDevice', 'flatten_layer_stack', 'FlattenLayersReport', 'baked_material', 'is_material_node_type', 'gpu_unsupported_reason', 'GPU_MAX_RESOLUTION', 'run_queue_file', 'set_pack_enabled', 'enabled_pack_plugin_specs', 'dissolve_group', 'rename_group', 'expose_port', 'unexpose_port', 'reorder_exposed_ports', 'create_group_in_definition', 'verify_pack_folder', 'PackVerifyReport', 'run_queue_on_listener', 'run_queue_distributed_local', 'run_worker', 'bezier_curve', 'project_to_recipe_spec', 'save_project_as_recipe', 'build_recipe_round_trip', 'export_recipe_pack', 'read_recipe_pack', 'install_recipe_pack', 'SaveRecipeInput', 'RecipeParams', 'RecipePackManifest', 'BlendLayerInfo', 'curve_spline', 'path_gradient', 'path_scatter', 'pixel_script', 'SCRIPT_API', 'graph_iterate', 'graph_input', 'scatter_shape', 'mesh_ao', 'volume_noise', 'volume_sphere', 'volume_fog', 'QueueSecurity', 'generate_self_signed_cert', 'run_queue_on_listener_with_security', 'run_queue_distributed_local_with_security', 'run_worker_with_options', 'shape_ellipse', 'shape_heart', 'mesh_bake', 'parse_obj', 'load_obj', 'bake_mesh_ao', 'bake_mesh_ao_with_stats', 'MeshAoStats', 'render_imported_mesh_preview', 'write_imported_mesh_preview_png', 'attach_preset_mesh', 'PresetMeshInfo', 'drain_queue_file', 'drain_queue_distributed_local', 'auto_levels', 'flood_fill_random_grayscale', 'value_processor', 'splatter_circular', 'bake_project', 'bake_file', 'BakeRequest', 'BakeReport', 'BakePreset', 'BakeFormat', 'BAKE_SIZES', 'BAKE_MAPS', 'EXR_TILE_SIZE', 'retry_backoff_delay', 'bake_request', 'ChannelPack', 'ChannelSource', 'render_channel_pack', 'render_project_channel_pack', 'encode_channel_pack_png', 'ImageColorSpace', 'ImageWrap', 'LoadedImage', 'load_image_file', 'evaluate_image_node', 'linear_gray_from_rgba', 'alpha_from_rgba', 'MeshUvBakeRequest', 'MeshUvBakeReport', 'MeshUvBakeOutput', 'bake_mesh_uv', 'bake_mesh_uv_with_paths', 'validate_mesh_bake_params', 'MESH_BAKE_MAPS', 'MESH_BAKE_SIZES', 'pack_registry', 'PackRegistry', 'PackRegistryEntry', 'PackSkippedPlugin', 'export_installed_pack', 'run_recipe_variations', 'variation_params', 'NamedExportPreset', 'apply_export_preset', 'save_export_preset', 'seam_check_images', 'seam_check_maps', 'SEAM_DIFF_THRESHOLD', 'RecipeVariations', 'PackExportReport', 'canonical_manifest_json', 'sort_manifest', 'load_registry_for_library', 'resolve_image_path', 'relativize_image_path', 'ImageDecodeCache', 'SharedImageCache', 'new_image_cache', 'load_image_cached', 'image_decode_counters', 'reset_image_decode_counters', 'evaluate_with_image_stats', 'evaluate_streamed_maps', 'evaluate_streamed_maps_with_threads', 'StreamedEvaluation', 'StreamedMaps', 'StreamedLayer', 'StreamedSource', 'SpillSession', 'export_streamed_map_set', 'export_streamed_map_set_selected', 'write_streamed_packed_png', 'write_tiled_preview_streamed_png', 'write_row_stream', 'write_row_stream_mode', 'MapRow', 'ImageCacheConfig', 'ImageCacheInfo', 'ImageCacheCleared', 'image_cache_info', 'image_cache_info_for', 'clear_image_cache', 'clear_image_cache_for', 'load_cached_image', 'store_cached_image', 'prune_to_cap', 'sha256_file_hex', 'cached_image_bytes', 'image_disk_cache_counters', 'reset_image_disk_cache_counters', 'load_image_file', 'default_image_cache_dir', 'default_image_cache_max_bytes', 'export_target_streamed', 'can_stream_target', 'export_preset_streamed', 'materialize', 'write_job_log', 'QueueRunOptions', 'run_queue_file_with_options', 'queue_log_dir', 'set_queue_log_dir_override', 'set_spill_dir_override', 'spill_root', 'check_spill_dir', 'last_spill_stats', 'SpillDir', 'spill_bytes_written', 'peak_spill_bytes', 'spill_totals', 'IncrementalCacheConfig', 'IncrementalCacheInfo', 'IncrementalCacheCleared', 'CacheRunStats', 'begin_run', 'end_run', 'last_stats', 'incremental_cache_info', 'incremental_cache_info_for', 'clear_incremental_cache', 'clear_incremental_cache_for', 'set_threads_override', 'threads_override', 'GLAZE_THREADS', '--threads', 'design', 'design_variant', 'parse_prompt', 'recipe_json', 'variant_file_name', 'RECIPES', 'NOISE_FAMILIES', 'DesignResult', 'ParsedPrompt', 'RecipeSpec', 'validate_recipe', 'load_custom_recipes', 'load_recipe_catalog', 'parse_recipe_str', 'build_spec_project', 'install_recipe_file', 'remove_recipe', 'export_recipe_spec', 'builtin_recipe_spec', 'catalog_json', 'run_design_batch', 'save_variant_to_library', 'BatchPromptReport', 'DesignBatchReport', 'BlendInfo', 'RecipeIssue', 'RecipeCatalog', 'SavedDesignVariant', 'recipes_dir', 'spec_json', 'BindingContext', 'KeywordSlots', 'TemplateGraph', 'TemplateNode', 'TemplateConnection', 'RECIPE_FORMAT', 'RECIPE_VERSION', 'RECIPES_DIR', 'parse_curve', 'parse_point', 'tidy_project', 'unused_nodes', 'collapse_nodes', 'TidyReport', 'UnusedReport', 'CollapseReport', 'CurveParamKind', 'curve_param_kind', 'node_curve_params', 'MapHistogram', 'HistogramReport', 'histogram_image', 'map_histogram', 'map_histograms', 'histogram_report', 'auto_levels_points', 'image_percentile', 'validate_histogram_bins', 'flatten_stack', 'FlattenStackReport', 'blend_layer_maps', 'layer_blend', 'delete_node_in_group', 'is_forbidden_group_member', 'ProfileReport', 'NodeProfile', 'Hotspot', 'MapHash', 'map_sample_sha256', 'evaluation_map_hashes', 'profile_project', 'profile_project_with_threads', 'profile_project_with_evaluation', 'profile_project_with_evaluation_and_threads', 'validate_map_keys', 'select_map_hashes']:
    if symbol not in api:
        print(f'docs/API.md is missing documented symbol: {symbol}')
        sys.exit(1)
print(f'Documentation checks passed: {len(files)} Markdown files, {count} tutorials, links and API index valid.')
PY
