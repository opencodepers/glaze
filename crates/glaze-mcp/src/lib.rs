#![allow(clippy::result_large_err)]
//! # glaze-mcp
//!
//! Model Context Protocol (MCP) server for Glaze. It speaks newline-delimited JSON-RPC
//! 2.0 on stdin/stdout and exposes 58 tools for browsing the node library, creating and
//! editing projects and layer stacks, validating graphs, rendering maps and previews,
//! checking tiling, listing presets, exporting map sets and engine interchange materials,
//! working with groups/plugins and scanning and using the material library.
//!
//! Stdout carries protocol messages only. Diagnostics go to stderr. The server is
//! stateless: every tool reads and writes `.glaze` files by path, so it is safe to call
//! tools in any order and to restart the server at any time.

use glaze_core::animation::apply_animation;
use glaze_core::builtin_library;
use glaze_core::error::{GlazeError, Result};
use glaze_core::eval::{evaluate_auto, EvalDevice, MaterialMaps};
use glaze_core::export::{self, ExportPreset, NormalConvention};
use glaze_core::graph::{load_project, load_validated, save_project, Node, Project};
use glaze_core::groups::{
    create_group, expand_groups, node_inputs, node_outputs, ungroup, GROUP_NODE_TYPE,
};
use glaze_core::interchange::{self, ColorSpaceMode, ExportRequest, ExportTarget, ImageFormat};
use glaze_core::layers::{self, LayerPatch};
use glaze_core::library::{self, LibraryEntry, LibraryIndex, LibraryKind};
use glaze_core::nodes::{node_reference_markdown, node_spec, node_specs, node_to_json};
use glaze_core::plugins::{
    active_registry, default_plugins_dir, validate_plugin_file, NodeLookup, PluginRegistry,
};
use glaze_core::presets::{load_preset, starter_project, PRESETS};
use glaze_core::tile::{all_seamless, tile_check_maps};
use glaze_render::mesh::{export_mesh_gltf, export_mesh_obj};
use glaze_render::{Preview3dSettings, PreviewEnvironment, PreviewMesh};
use serde_json::{json, Value as Json};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

/// MCP protocol revision implemented by this server.
pub const PROTOCOL_VERSION: &str = "2024-11-05";
/// Server name reported in `initialize`.
pub const SERVER_NAME: &str = "glaze";
/// Number of tools exposed through `tools/list`.
pub const TOOL_COUNT: usize = 104;

/// Stack size for the stdio server thread. Windows gives the main thread a
/// 1 MiB stack, and a debug-build tools/call frame for the baking tools can
/// exceed it; a dedicated thread with a fixed 16 MiB stack keeps every
/// platform on the same footing.
const SERVE_STACK_BYTES: usize = 16 * 1024 * 1024;

/// Run the stdio JSON-RPC loop until stdin closes.
pub fn serve_stdio() -> std::io::Result<()> {
    let worker = std::thread::Builder::new()
        .name("glaze-mcp-stdio".to_string())
        .stack_size(SERVE_STACK_BYTES)
        .spawn(serve_stdio_loop)?;
    match worker.join() {
        Ok(result) => result,
        Err(_) => Err(std::io::Error::other("glaze-mcp stdio worker panicked")),
    }
}

fn serve_stdio_loop() -> std::io::Result<()> {
    let _ = glaze_core::plugins::reload_active_plugins();
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if let Some(response) = handle_line(&line) {
            writeln!(out, "{response}")?;
            out.flush()?;
        }
    }
    Ok(())
}

/// Handle one input line. Returns `None` for notifications, blank lines and responses.
pub fn handle_line(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let msg: Json = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(e) => {
            return Some(
                error_response(Json::Null, -32700, &format!("Parse error: {e}")).to_string(),
            );
        }
    };
    let is_notification = msg.get("id").is_none();
    if !msg.is_object() || msg.get("method").and_then(|m| m.as_str()).is_none() {
        if is_notification {
            return None;
        }
        let id = msg.get("id").cloned().unwrap_or(Json::Null);
        return Some(
            error_response(
                id,
                -32600,
                "Invalid Request: expected a JSON-RPC object with method",
            )
            .to_string(),
        );
    }
    let response = handle_request(&msg);
    if is_notification {
        None
    } else {
        Some(response.to_string())
    }
}

fn ok_response(id: Json, result: Json) -> Json {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn error_response(id: Json, code: i64, message: &str) -> Json {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// Dispatch a single JSON-RPC request object.
pub fn handle_request(msg: &Json) -> Json {
    let id = msg.get("id").cloned().unwrap_or(Json::Null);
    let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
    match method {
        "initialize" => {
            let result = json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION")},
                "instructions": "Glaze is a procedural PBR material studio. Use glaze_list_nodes and glaze_list_presets to explore, glaze_create_project to start, glaze_add_node / glaze_set_param / glaze_connect to edit, glaze_validate_project to check, glaze_tile_check or glaze_check_seam to verify seamless tiling, glaze_recipe_variations for recipe variations, export preset tools for saved export settings, glaze_preview for a lit wgpu render glaze_export for the v0.4 map set, or glaze_export_interchange for engine-ready targets (Unity, Unreal, glTF, USD, generic), glaze_read_material and glaze_import_material for portable material round trips. Use glaze_scan_library, glaze_list_library, glaze_get_library_entry and glaze_create_project_from_library to find a library material and build on it."
            });
            ok_response(id, result)
        }
        "ping" => ok_response(id, json!({})),
        "tools/list" => ok_response(id, json!({"tools": tool_definitions()})),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(|v| v.as_str()) else {
                return error_response(
                    id,
                    -32602,
                    "Invalid params: tools/call needs a string 'name'",
                );
            };
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            if !args.is_object() {
                return error_response(id, -32602, "Invalid params: 'arguments' must be an object");
            }
            if !tool_definitions()
                .iter()
                .any(|t| t["name"].as_str() == Some(name))
            {
                return error_response(id, -32602, &format!("Unknown tool: {name}"));
            }
            match call_tool(name, &args) {
                Ok(value) => {
                    let text =
                        serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_string());
                    ok_response(
                        id,
                        json!({
                            "content": [{"type": "text", "text": text}],
                            "structuredContent": value,
                            "isError": false
                        }),
                    )
                }
                Err(e) => {
                    let payload =
                        json!({"error": e.code(), "message": e.message, "subject": e.subject});
                    ok_response(
                        id,
                        json!({
                            "content": [{"type": "text", "text": e.one_line()}],
                            "structuredContent": payload,
                            "isError": true
                        }),
                    )
                }
            }
        }
        "resources/list" => ok_response(id, json!({"resources": []})),
        "prompts/list" => ok_response(id, json!({"prompts": []})),
        "notifications/initialized" | "notifications/cancelled" => Json::Null,
        other => error_response(id, -32601, &format!("Method not found: {other}")),
    }
}

fn schema(properties: Json, required: &[&str]) -> Json {
    json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
}

/// MCP tool descriptors returned by `tools/list`.
pub fn tool_definitions() -> Vec<Json> {
    let path = json!({"type": "string", "description": "Path to a .glaze project file."});
    let mut out = Vec::new();
    let mut add = |name: &str, description: &str, input: Json| {
        out.push(json!({"name": name, "description": description, "inputSchema": input}));
    };
    add(
        "glaze_list_nodes",
        "List or search the node library. Returns id, category, doc and parameters for each matching node type.",
        schema(json!({
            "category": {"type": "string", "enum": ["generator", "mask", "filter", "adjustment", "operation", "color", "post", "pbr"]},
            "search": {"type": "string", "description": "Case-insensitive text matched against id, doc and params."},
            "full": {"type": "boolean", "description": "Include ports and parameter metadata. Default true."}
        }), &[]),
    );
    add(
        "glaze_get_node",
        "Get the full documentation, ports and parameters of one node type.",
        schema(
            json!({"id": {"type": "string", "description": "Node type id, for example 'bricks'."}}),
            &["id"],
        ),
    );
    add(
        "glaze_list_presets",
        "List the built-in example materials that ship with Glaze.",
        schema(json!({}), &[]),
    );
    add(
        "glaze_list_design_recipes",
        "List built-in and user-supplied prompt-to-graph recipes with source badges, finish words, noise families, skipped bad recipe files with reasons, and the local recipe engine note. This is a deterministic offline recipe library, not a language model.",
        schema(json!({}), &[]),
    );
    add(
        "glaze_validate_design_recipe",
        "Strictly validate one glaze-recipe v1 JSON recipe file. Checks unknown fields, built-in shadowing, unknown node types and ids, parameter ranges, cycles, dangling terminal nodes and bindings. Returns the id, name, keyword slots and template size when valid.",
        schema(json!({
            "path": {"type": "string", "description": "Path to a glaze-recipe v1 JSON file."}
        }), &["path"]),
    );
    add(
        "glaze_install_design_recipe",
        "Validate one glaze-recipe v1 JSON file and install it into the active recipes folder (default recipes/ or GLAZE_RECIPES_DIR). Invalid recipes are rejected with the reason and nothing is written.",
        schema(json!({
            "path": {"type": "string", "description": "Path to a glaze-recipe v1 JSON file."},
            "dir": {"type": "string", "description": "Optional recipe folder override; defaults to GLAZE_RECIPES_DIR or recipes/."}
        }), &["path"]),
    );
    add(
        "glaze_export_recipe_pack",
        "Validate recipe JSON files and export them as one recipe pack zip with a pack.json manifest. Rejects an invalid recipe or duplicate id and names the failing entry.",
        schema(json!({
            "files": {"type": "array", "items": {"type": "string"}, "description": "Recipe JSON file paths to include."},
            "out": {"type": "string", "description": "Destination pack zip path."},
            "name": {"type": "string", "description": "Optional pack display name; defaults to the output file stem."}
        }), &["files", "out"]),
    );
    add(
        "glaze_install_recipe_pack",
        "Strictly validate a recipe pack zip (manifest plus every recipe) and install all recipes into the active recipes folder. A bad manifest or invalid recipe is rejected with the failing entry named and nothing is written.",
        schema(json!({
            "path": {"type": "string", "description": "Path to the recipe pack zip."},
            "dir": {"type": "string", "description": "Optional recipe folder override; defaults to GLAZE_RECIPES_DIR or recipes/."}
        }), &["path"]),
    );
    add(
        "glaze_design",
        "Turn a material prompt such as 'rusty iron plate' into a valid editable graph plus variants (default 3) using the offline deterministic local recipe engine. No network call and no API key. Unknown prompts fall back to a stated closest recipe. Prompts can name two to four materials for a masked layered blend. Saves variant-1.glaze ... and design.json into out; with render=true also renders each variant map set on CPU.",
        schema(json!({
            "prompt": {"type": "string", "description": "Material name or short description, for example 'rusty iron plate', 'wet slate roof' or 'worn brass'."},
            "variants": {"type": "integer", "minimum": 1, "maximum": 8, "default": 3, "description": "Number of variants; each differs by seed, noise family and wear amount."},
            "seed": {"type": "integer", "minimum": 0, "default": 1, "description": "Master seed for deterministic variants."},
            "out": {"type": "string", "description": "Output folder for variant .glaze files and design.json; defaults to out/design/<prompt-slug>."},
            "render": {"type": "boolean", "default": false, "description": "Render each generated variant map set on CPU into variant-N/ folders."},
            "size": {"type": "integer", "minimum": 64, "maximum": 4096, "description": "Square render size when render=true (default: project resolution)."}
        }), &["prompt"]),
    );
    add(
        "glaze_create_project",
        "Create a new .glaze project. Uses the starter graph or a built-in preset. Fails if the file exists unless overwrite is true.",
        schema(json!({
            "path": path,
            "name": {"type": "string"},
            "preset": {"type": "string", "enum": PRESETS.iter().map(|p| p.id).collect::<Vec<_>>()},
            "resolution": {"type": "integer", "minimum": 64, "maximum": 4096, "default": 512},
            "seed": {"type": "integer", "minimum": 0},
            "overwrite": {"type": "boolean", "default": false}
        }), &["path"]),
    );
    add(
        "glaze_read_project",
        "Read a .glaze project file. Returns the project JSON plus validation status.",
        schema(json!({"path": path}), &["path"]),
    );
    add(
        "glaze_project_info",
        "Summarise a project: metadata, node list, connections, output node and validation errors.",
        schema(json!({"path": path}), &["path"]),
    );
    add(
        "glaze_validate_project",
        "Validate a .glaze project strictly: format, parameters, ports, type compatibility, missing inputs, cycles and output nodes.",
        schema(json!({"path": path}), &["path"]),
    );
    add(
        "glaze_add_node",
        "Add a node to a project file. Fails on duplicate id or unknown type. The file is saved; the result reports validation status.",
        schema(json!({
            "path": path,
            "id": {"type": "string"},
            "type": {"type": "string"},
            "name": {"type": "string"},
            "params": {"type": "object"}
        }), &["path", "id", "type"]),
    );
    add(
        "glaze_remove_node",
        "Remove a node and its connections from a project file, then validate.",
        schema(
            json!({"path": path, "id": {"type": "string"}}),
            &["path", "id"],
        ),
    );
    add(
        "glaze_set_param",
        "Set a parameter value on a node in a project file, then validate and save.",
        schema(
            json!({
                "path": path,
                "node": {"type": "string"},
                "param": {"type": "string"},
                "value": {"description": "JSON value: number, bool, enum string, hex colour, or stops/points text."}
            }),
            &["path", "node", "param", "value"],
        ),
    );
    add(
        "glaze_connect",
        "Connect an output port to an input port in a project file. An existing connection into that input is replaced. Validates and saves.",
        schema(json!({
            "path": path,
            "from_node": {"type": "string"},
            "from_port": {"type": "string"},
            "to_node": {"type": "string"},
            "to_port": {"type": "string"}
        }), &["path", "from_node", "from_port", "to_node", "to_port"]),
    );
    add(
        "glaze_disconnect",
        "Remove the connection feeding an input port in a project file. Validates and saves.",
        schema(
            json!({"path": path, "to_node": {"type": "string"}, "to_port": {"type": "string"}}),
            &["path", "to_node", "to_port"],
        ),
    );
    add(
        "glaze_update_project",
        "Update project metadata: name, description, resolution or seed. Validates and saves.",
        schema(
            json!({
                "path": path,
                "name": {"type": "string"},
                "description": {"type": "string"},
                "resolution": {"type": "integer", "minimum": 64, "maximum": 4096},
                "seed": {"type": "integer", "minimum": 0}
            }),
            &["path"],
        ),
    );
    add(
        "glaze_list_layers",
        "List the material layer stack of a project, including blend mode, opacity, mask, mute and solo flags.",
        schema(json!({"path": path}), &["path"]),
    );
    add(
        "glaze_add_layer",
        "Add a layer to a project. Without material, a starter layer graph is created with a new material node; with material, an existing material node is used. Validates and saves.",
        schema(json!({
            "path": path,
            "id": {"type": "string"},
            "name": {"type": "string"},
            "material": {"type": "string"},
            "mode": {"type": "string", "enum": layers::LAYER_BLEND_MODES, "default": "normal"},
            "opacity": {"type": "number", "minimum": 0, "maximum": 1, "default": 1},
            "mask": {"type": "string", "description": "Gray output as node.port."}
        }), &["path", "id"]),
    );
    add(
        "glaze_remove_layer",
        "Remove a layer and prune the nodes used only by that layer graph. Validates and saves.",
        schema(
            json!({"path": path, "id": {"type": "string"}}),
            &["path", "id"],
        ),
    );
    add(
        "glaze_reorder_layer",
        "Move a layer to a new stack index (0 = first layer over the base). Validates and saves.",
        schema(
            json!({
                "path": path,
                "id": {"type": "string"},
                "index": {"type": "integer", "minimum": 0}
            }),
            &["path", "id", "index"],
        ),
    );
    add(
        "glaze_set_layer",
        "Change layer properties: name, blend mode, opacity, mask (node.port, or 'none' to clear), muted or solo. Validates and saves.",
        schema(json!({
            "path": path,
            "id": {"type": "string"},
            "name": {"type": "string"},
            "mode": {"type": "string", "enum": layers::LAYER_BLEND_MODES},
            "opacity": {"type": "number", "minimum": 0, "maximum": 1},
            "mask": {"type": "string", "description": "Gray output as node.port, or 'none' to clear."},
            "muted": {"type": "boolean"},
            "solo": {"type": "boolean"}
        }), &["path", "id"]),
    );
    add(
        "glaze_render",
        "Evaluate a project and render one map to PNG. Set tiled=true for a 2x2 tiled image. Base colour is 8-bit sRGB RGB; data maps accept bit_depth 8 or 16.",
        schema(json!({
            "path": path,
            "out": {"type": "string", "description": "Output PNG path."},
            "map": {"type": "string", "enum": ["basecolor", "height", "normal", "roughness", "metallic", "ao", "orm"], "default": "basecolor"},
            "size": {"type": "integer", "minimum": 64, "maximum": 4096, "description": "Override project resolution."},
            "tiled": {"type": "boolean", "default": false},
            "bit_depth": {"type": "integer", "enum": [8, 16], "default": 8},
            "normal_convention": {"type": "string", "enum": ["opengl", "directx"], "default": "opengl"},
            "device": {"type": "string", "enum": ["auto", "cpu", "gpu"], "description": "Evaluation device: auto (GPU when a hardware adapter and supported graph exist), cpu or gpu. Defaults to GLAZE_EVAL_DEVICE or auto."}
        }), &["path", "out"]),
    );
    add(
        "glaze_eval_device",
        "Evaluate a project with the optional GPU compute path or the CPU path and report which device ran, the wgpu adapter details, any fallback reason and the wall time. Auto uses the GPU only on a hardware adapter and a GPU-supported graph; cpu always uses the CPU evaluator.",
        schema(json!({
            "path": path,
            "size": {"type": "integer", "minimum": 64, "maximum": 4096, "description": "Override project resolution."},
            "device": {"type": "string", "enum": ["auto", "cpu", "gpu"], "default": "auto", "description": "Evaluation device: auto, cpu or gpu."}
        }), &["path"]),
    );
    add(
        "glaze_preview",
        "Render a lit PBR preview PNG with wgpu using the material maps (2x2 tiles, PBR shader).",
        schema(
            json!({
                "path": path,
                "out": {"type": "string", "description": "Output PNG path."},
                "size": {"type": "integer", "minimum": 64, "maximum": 4096, "description": "Map resolution to evaluate at."},
                "preview_size": {"type": "integer", "minimum": 64, "maximum": 2048, "default": 768},
                "normal_convention": {"type": "string", "enum": ["opengl", "directx"], "default": "opengl"}
            }),
            &["path", "out"],
        ),
    );
    add(
        "glaze_export_channels",
        "Export the resolved graph channel set (basecolor, roughness, metallic, height, normal, plus ao and orm) at the chosen resolution as separate PNG files with channels.json, or as one packed <name>_channels.zip archive.",
        schema(json!({
            "path": path,
            "out_dir": {"type": "string"},
            "packed": {"type": "boolean", "default": false, "description": "Write one <name>_channels.zip instead of separate files."},
            "bit_depth": {"type": "integer", "enum": [8, 16], "default": 8},
            "normal_convention": {"type": "string", "enum": ["opengl", "directx"], "default": "opengl"},
            "size": {"type": "integer", "minimum": 64, "maximum": 4096, "description": "Override project resolution; 2048 and 4096 use streaming evaluation."}
        }), &["path", "out_dir"]),
    );
    add(
        "glaze_export_preset",
        "One-click engine preset export for unity, unreal or gltf. Writes base colour (sRGB), normal in the preset convention (OpenGL for Unity/glTF, DirectX for Unreal) and packed ORM (R=AO, G=roughness, B=metallic) plus preset.json. Use 1024, 2048 or 4096.",
        schema(json!({
            "path": path,
            "out_dir": {"type": "string"},
            "preset": {"type": "string", "enum": ["unity", "unreal", "gltf"]},
            "size": {"type": "integer", "enum": [1024, 2048, 4096], "description": "Output resolution (default: project resolution)."},
            "name": {"type": "string", "description": "Material name used for file names (default: project name)."},
            "mesh": {"type": "boolean", "default": true, "description": "Also export the displaced mesh as OBJ + MTL next to the maps and record it in preset.json."},
            "mesh_kind": {"type": "string", "enum": ["sphere", "plane", "cube"], "default": "sphere"},
            "displacement": {"type": "number", "minimum": 0, "maximum": 2, "default": 0.08},
            "midlevel": {"type": "number", "minimum": 0, "maximum": 1, "default": 0.5},
            "density": {"type": "integer", "minimum": 8, "maximum": 160, "default": 48},
            "normal_convention": {"type": "string", "enum": ["opengl", "directx"], "description": "Optional normal convention override for the OBJ textures (default: preset convention)."}
        }), &["path", "out_dir", "preset"]),
    );
    add(
        "glaze_bake_texture_set",
        "Bake a PBR texture set from the material graph at 256, 512, 1024 or 2048 px: basecolor, normal, roughness, metalness and AO written as lossless PNG and half-float tiled OpenEXR (64x64 tile blocks), plus bake.json with real byte sizes and measured eval/encode/total milliseconds. Optional bake preset draft (256), game (512), hero (1024) or film (2048).",
        schema(json!({
            "path": path,
            "out_dir": {"type": "string", "description": "Output folder for the texture set and bake.json."},
            "preset": {"type": "string", "enum": ["draft", "game", "hero", "film"], "description": "Optional bake preset selecting 256, 512, 1024 or 2048 px."},
            "size": {"type": "integer", "enum": [256, 512, 1024, 2048], "description": "Square bake size in pixels (default: preset size or 512)."},
            "format": {"type": "string", "enum": ["png", "exr", "both"], "default": "both", "description": "Write PNG, tiled EXR or both."},
            "normal_convention": {"type": "string", "enum": ["opengl", "directx"], "default": "opengl"}
        }), &["path", "out_dir"]),
    );
    add(
        "glaze_render_3d",
        "Render the channel set on a 3D mesh (sphere, plane, cube) with the wgpu PBR shader: GGX lighting, tangent-space normal mapping, roughness, metallic, AO and a studio or outdoor environment. Light direction is draggable in the editor and set by light_yaw/light_pitch here.",
        schema(json!({
            "path": path,
            "out": {"type": "string", "description": "Output PNG path."},
            "mesh": {"type": "string", "enum": ["sphere", "plane", "cube"], "default": "sphere"},
            "environment": {"type": "string", "enum": ["studio", "outdoor"], "default": "studio"},
            "light_yaw": {"type": "number", "default": -35.0},
            "light_pitch": {"type": "number", "default": 40.0},
            "preview_size": {"type": "integer", "minimum": 64, "maximum": 2048, "default": 768},
            "normal_convention": {"type": "string", "enum": ["opengl", "directx"], "default": "opengl"},
            "size": {"type": "integer", "minimum": 64, "maximum": 4096, "description": "Map resolution to evaluate at."}
        }), &["path", "out"]),
    );
    add(
        "glaze_export_mesh",
        "Export a displaced 3D mesh with its PBR material: OBJ + MTL or glTF 2.0 + BIN, plus basecolor.png, normal.png and orm.png. Sphere, plane or cube; displacement comes from the height channel with strength, midlevel and mesh density controls.",
        schema(json!({
            "path": path,
            "out_dir": {"type": "string", "description": "Output folder for mesh, material and texture files."},
            "format": {"type": "string", "enum": ["obj", "gltf", "both"], "default": "both"},
            "mesh": {"type": "string", "enum": ["sphere", "plane", "cube"], "default": "sphere"},
            "name": {"type": "string", "description": "Material name used for file names (default: project name)."},
            "displacement": {"type": "number", "minimum": 0, "maximum": 2, "default": 0.08},
            "midlevel": {"type": "number", "minimum": 0, "maximum": 1, "default": 0.5},
            "density": {"type": "integer", "minimum": 8, "maximum": 160, "default": 48},
            "normal_convention": {"type": "string", "enum": ["opengl", "directx"], "default": "opengl"},
            "size": {"type": "integer", "minimum": 64, "maximum": 4096, "description": "Map resolution to evaluate at."}
        }), &["path", "out_dir"]),
    );
    add(
        "glaze_animate",
        "Render a project's keyframed animation timeline to a PNG sequence and optionally MP4 (H.264 via ffmpeg) and a looping GIF. Animation tracks live in the project's optional `animation` object; see docs/ANIMATION.md.",
        schema(json!({
            "path": path,
            "out_dir": {"type": "string", "description": "Output folder for frames/, MP4 and GIF."},
            "format": {"type": "string", "enum": ["png", "mp4", "gif", "all"], "default": "all"},
            "fps": {"type": "integer", "minimum": 1, "maximum": 120, "description": "Frame rate override (default: timeline fps)."},
            "frames": {"type": "integer", "minimum": 1, "maximum": 2000, "description": "Frame count override."},
            "preview_size": {"type": "integer", "minimum": 64, "maximum": 2048, "default": 512},
            "mesh": {"type": "string", "enum": ["sphere", "plane", "cube"], "default": "sphere"},
            "environment": {"type": "string", "enum": ["studio", "outdoor"], "default": "studio"},
            "light_yaw": {"type": "number", "default": -35.0},
            "light_pitch": {"type": "number", "default": 40.0},
            "displacement": {"type": "number", "minimum": 0, "maximum": 2, "default": 0.0},
            "midlevel": {"type": "number", "minimum": 0, "maximum": 1, "default": 0.5},
            "density": {"type": "integer", "minimum": 8, "maximum": 160, "default": 32},
            "normal_convention": {"type": "string", "enum": ["opengl", "directx"], "default": "opengl"},
            "size": {"type": "integer", "minimum": 64, "maximum": 4096, "description": "Map resolution to evaluate at."}
        }), &["path", "out_dir"]),
    );
    add(
        "glaze_library",
        "Browse and export the built-in v1.7.0 material library (26 finished material graphs across metals, wood, stone, fabric, terrain, glass, ceramic and organic). List or search by text/category, or export editable .glaze files to a folder.",
        schema(json!({
            "action": {"type": "string", "enum": ["list", "search", "export"], "default": "list"},
            "query": {"type": "string", "description": "Case-insensitive text over name, description, tags, category and id."},
            "category": {"type": "string", "description": "Optional category filter: metals, wood, stone, fabric, terrain, glass, ceramic or organic."},
            "id": {"type": "string", "description": "Material id to export (default: all matched materials)."},
            "out_dir": {"type": "string", "description": "Folder for exported editable .glaze files (export action)."}
        }), &[]),
    );
    add(
        "glaze_batch",
        "Validate or run a Glaze batch manifest (JSON or TOML) that renders .glaze projects, folders of projects, channel/map sets or unity/unreal/gltf presets with per-entry resolution and channels, parallel workers and a progress report written to batch-report.json.",
        schema(json!({
            "manifest": {"type": "string", "description": "Path to batch manifest .json or .toml."},
            "mode": {"type": "string", "enum": ["run", "validate"], "default": "run"},
            "workers": {"type": "integer", "minimum": 1, "maximum": 64, "default": 1, "description": "Parallel jobs (0 uses the manifest workers field)."},
            "resume": {"type": "boolean", "default": false, "description": "Skip jobs already finished in the previous report."},
            "log_dir": {"type": "string", "description": "Folder for per-job logs (default: batch-logs next to the manifest)."},
            "report_path": {"type": "string", "description": "Optional report path instead of batch-report.json next to the manifest."}
        }), &["manifest"]),
    );
    add(
        "glaze_tile_check",
        "Check seamless tiling of all PBR maps by comparing wrap-seam jumps with the worst interior neighbour jumps.",
        schema(json!({"path": path, "size": {"type": "integer", "minimum": 64, "maximum": 4096}}), &["path"]),
    );
    add(
        "glaze_recipe_variations",
        "Generate N deterministic variations of a glaze-recipe v1 by perturbing only the parameters declared in its optional variations block. Variation 0 uses the base seed; each later variation derives its seed with a fixed odd stride. Writes one variation-NN folder per variation (.glaze, optional rendered maps and variation.json with per-file SHA-256) plus variations.json. resume=true skips variations whose files exist and match their recorded hashes, giving byte-identical output for the same seed and count.",
        schema(json!({
            "file": {"type": "string", "description": "Recipe JSON path, built-in recipe id, or installed recipe id."},
            "count": {"type": "integer", "minimum": 1, "maximum": 64, "description": "Number of variations."},
            "seed": {"type": "integer", "minimum": 0, "default": 1, "description": "Base seed; each variation derives a deterministic seed from it."},
            "out_dir": {"type": "string", "description": "Output folder for variation-NN folders and variations.json."},
            "render": {"type": "boolean", "default": false, "description": "Also render all PBR maps and tiled preview for each variation."},
            "resume": {"type": "boolean", "default": false, "description": "Skip variations whose output exists and matches its recorded hash."}
        }), &["file", "count", "out_dir"]),
    );
    add(
        "glaze_check_seam",
        "Seam proof: compute real edge continuity error for every selected exported map by wrapping the map and comparing the last column with the first column and the last row with the first row. Reports per-map and overall mean absolute error, max absolute error and percentage of boundary pixels over the threshold, with pass/fail. Default threshold 0.06; a map passes when mean absolute error is at or below the threshold.",
        schema(json!({
            "path": path,
            "size": {"type": "integer", "minimum": 64, "maximum": 4096, "description": "Square map size in pixels (default: project resolution)."},
            "maps": {"type": "array", "items": {"type": "string", "enum": ["basecolor", "height", "normal", "roughness", "metallic", "ao", "orm", "packed"]}, "description": "Maps to check (default: all seven canonical maps, plus packed when defined)."},
            "threshold": {"type": "number", "minimum": 0.000001, "default": 0.06, "description": "Per-pixel absolute RGB difference threshold."}
        }), &["path"]),
    );
    add(
        "glaze_map_histogram",
        "Compute a real pixel histogram over rendered PBR maps and return bin counts, min, max, mean, median and pixel count per map. Grayscale maps use their channel; colour maps use Rec. 709 luma. Values are clamped to 0..1 and each pixel lands in one of the equal-width bins from 0 to 1. Defaults to all seven canonical maps and 32 bins.",
        schema(json!({
            "path": path,
            "map": {"type": "string", "description": "Single map key (or comma-separated keys): basecolor, height, normal, roughness, metallic, ao, orm, packed."},
            "maps": {"type": "array", "items": {"type": "string", "enum": ["basecolor", "height", "normal", "roughness", "metallic", "ao", "orm", "packed"]}, "description": "Maps to histogram (default: all seven canonical maps)."},
            "bins": {"type": "integer", "minimum": 2, "maximum": 1024, "default": 32, "description": "Number of equal-width bins per map."},
            "size": {"type": "integer", "minimum": 64, "maximum": 4096, "description": "Square map size in pixels (default: project resolution)."}
        }), &["path"]),
    );
    add(
        "glaze_graph_tidy",
        "Lay out every node in a .glaze project by dependency depth with even spacing and no overlaps. The layout is deterministic; positions are saved to the project (or to out when given). Returns the layer count, moved node count, canvas size and positions.",
        schema(json!({
            "path": path,
            "out": {"type": "string", "description": "Optional output .glaze path; when omitted the input project is saved in place."}
        }), &["path"]),
    );
    add(
        "glaze_graph_unused",
        "List nodes in a .glaze project that feed no material or channel output (nodes outside every path to an output node). Returns the count and sorted node ids with type and label.",
        schema(json!({"path": path}), &["path"]),
    );
    add(
        "glaze_graph_collapse",
        "Wrap selected top-level nodes of a .glaze project into one saved group, reconnect external links through exposed input and output ports, validate and save the project. Returns group id, instance node id, exposed port counts and remaining node count.",
        schema(json!({
            "path": path,
            "nodes": {"type": "array", "items": {"type": "string"}, "description": "Node ids to collapse into one group."},
            "name": {"type": "string", "description": "Group name (1..=128 characters)."}
        }), &["path", "nodes", "name"]),
    );
    add(
        "glaze_list_export_presets",
        "List named export presets stored inside a .glaze project (format v6). Each preset records target, format, bit depth, size, map selection and normal convention.",
        schema(json!({"path": path}), &["path"]),
    );
    add(
        "glaze_save_export_preset",
        "Save or replace a named export preset inside a .glaze project (format v6). Validates target, format, bit depth matching the format, size 64..=4096, non-empty unique maps and normal convention, then saves the project.",
        schema(json!({
            "path": path,
            "name": {"type": "string", "description": "Unique preset name, 1..=60 characters."},
            "target": {"type": "string", "enum": ["generic", "unity", "unreal", "gltf", "usd"]},
            "format": {"type": "string", "enum": ["png8", "png16", "exr-half", "exr-float", "tiff8", "tiff16"]},
            "size": {"type": "integer", "minimum": 64, "maximum": 4096},
            "maps": {"type": "array", "items": {"type": "string", "enum": ["basecolor", "height", "normal", "roughness", "metallic", "ao", "orm"]}, "description": "Selected maps (default: all seven)."},
            "normal_convention": {"type": "string", "enum": ["opengl", "directx"], "default": "opengl"},
            "bit_depth": {"type": "integer", "enum": [8, 16, 32], "description": "Optional; must match the format bit depth (default: format depth)."}
        }), &["path", "name", "target", "format", "size"]),
    );
    add(
        "glaze_apply_export_preset",
        "Apply a named export preset stored in a .glaze project: evaluate at the saved size and run a real export through its target layout, image format and bit depth, selected maps and normal convention. Writes the target files and manifest.json, and returns the report.",
        schema(json!({
            "path": path,
            "name": {"type": "string", "description": "Preset name."},
            "out_dir": {"type": "string", "description": "Output folder for the target export."}
        }), &["path", "name", "out_dir"]),
    );
    add(
        "glaze_remove_export_preset",
        "Remove a named export preset from a .glaze project and save the project. Returns the removed preset and remaining count.",
        schema(json!({
            "path": path,
            "name": {"type": "string", "description": "Preset name."}
        }), &["path", "name"]),
    );
    add(
        "glaze_export",
        "Export the full PBR map set (basecolor, height, normal, roughness, metallic, ao, orm as PNG, plus preview_tiled.png and manifest.json) and, unless previews=false, preview_lit.png rendered with wgpu.",
        schema(json!({
            "path": path,
            "out_dir": {"type": "string"},
            "size": {"type": "integer", "minimum": 64, "maximum": 4096},
            "bit_depth": {"type": "integer", "enum": [8, 16], "default": 8},
            "normal_convention": {"type": "string", "enum": ["opengl", "directx"], "default": "opengl"},
            "previews": {"type": "boolean", "default": true},
            "preview_size": {"type": "integer", "minimum": 64, "maximum": 2048, "default": 768}
        }), &["path", "out_dir"]),
    );
    add(
        "glaze_list_export_targets",
        "List export targets (generic, unity, unreal, gltf, usd) with their normal convention, naming and channel-packing notes.",
        schema(json!({}), &[]),
    );
    add(
        "glaze_export_interchange",
        "Export engine-ready PBR maps for a target (generic, unity, unreal, gltf, usd) as png8, png16, exr-half, exr-float, tiff8 or tiff16 with per-map colour-space conversion (auto, linear, srgb), optional map selection and optional portable material description (glTF .gltf or USD .usda), plus manifest.json.",
        schema(json!({
            "path": path,
            "out_dir": {"type": "string"},
            "target": {"type": "string", "enum": ["generic", "unity", "unreal", "gltf", "usd"], "default": "generic"},
            "format": {"type": "string", "enum": ["png8", "png16", "exr-half", "exr-float", "tiff8", "tiff16"], "default": "png8"},
            "color_space": {"type": "string", "enum": ["auto", "linear", "srgb"], "default": "auto"},
            "maps": {"type": "array", "items": {"type": "string"}, "description": "Subset of basecolor, height, normal, roughness, metallic, ao, orm (default all)."},
            "size": {"type": "integer", "minimum": 64, "maximum": 4096},
            "material": {"type": "boolean", "default": false},
            "glb": {"type": "boolean", "default": false, "description": "glTF target: embed PNG maps and a swatch quad in a self-contained .glb"},
            "normal_convention": {"type": "string", "enum": ["opengl", "directx"], "default": "opengl"}
        }), &["path", "out_dir"]),
    );
    add(
        "glaze_read_material",
        "Read a portable Glaze material description (.gltf JSON or .usda ASCII) and return name, texture references and factors.",
        schema(json!({"path": {"type": "string", "description": "Path to a Glaze .gltf or .usda material description."}}), &["path"]),
    );
    add(
        "glaze_import_material",
        "Read a Glaze glTF or USD material description back as a valid starter .glaze project (starting point with the imported name and texture references recorded; the graph is the neutral starter graph).",
        schema(json!({
            "path": {"type": "string"},
            "out": {"type": "string", "description": "Output .glaze project path."},
            "name": {"type": "string", "description": "Optional material name override."}
        }), &["path", "out"]),
    );
    add(
        "glaze_list_plugins",
        "List installed declarative plugins from the plugins folder (or an explicit plugins_dir), including plugin-supplied node ids and any rejected spec files with their validation errors.",
        schema(json!({
            "plugins_dir": {"type": "string", "description": "Optional plugins folder; defaults to GLAZE_PLUGINS_DIR or ./plugins."}
        }), &[]),
    );
    add(
        "glaze_plugin_pack_list",
        "List the installed plugin pack registry: every installed pack with its id, name, version, source (bundled or install folder), enabled state, entry counts and each plugin spec with its loaded state, node ids and skip reason. Skipped plugin specs are also returned in a flat list with reasons.",
        schema(json!({"library_dir": {"type": "string", "description": "Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library."}}), &[]),
    );
    add(
        "glaze_plugin_pack_import",
        "Strictly validate and import a pack folder carrying materials, groups, node presets and declarative plugin specs into <library_dir>/packs/<pack-id>, then reload the plugin registry. Rejects unknown fields, bad parameter ranges, duplicate ids, built-in node shadowing and conflicting plugin ids with a clear reason; reports every skipped plugin spec with its reason.",
        schema(json!({
            "path": {"type": "string", "description": "Pack folder containing pack.json."},
            "library_dir": {"type": "string", "description": "Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library."}
        }), &["path"]),
    );
    add(
        "glaze_plugin_pack_export",
        "Export an installed pack to a portable folder with deterministic sorted files: every data file is copied in sorted relative path order and pack.json is rewritten with material, group, node preset and plugin entries sorted by id. The exported folder passes the same strict validation as an install source and can be imported on another project or machine.",
        schema(json!({
            "id": {"type": "string", "description": "Installed pack id, for example starter."},
            "out_dir": {"type": "string", "description": "Empty output folder for the exported pack."},
            "library_dir": {"type": "string", "description": "Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library."}
        }), &["id", "out_dir"]),
    );
    add(
        "glaze_validate_plugin",
        "Validate one declarative plugin JSON spec strictly. Returns valid=true with plugin id and node ids, or valid=false with the full error message; unknown fields, bad expressions and attempts to shadow built-in node ids are rejected.",
        schema(json!({"path": {"type": "string", "description": "Path to a plugin JSON spec file."}}), &["path"]),
    );
    add(
        "glaze_create_group",
        "Create a saved node group from a set of top-level node ids in a .glaze project. Boundary connections become exposed ports; writes v3 format to the project (or out_path) and returns the group id, instance node id and exposed ports.",
        schema(json!({
            "path": {"type": "string", "description": "Path to a .glaze project file."},
            "select": {"type": "array", "items": {"type": "string"}, "description": "Top-level node ids to group."},
            "name": {"type": "string", "description": "Group name."},
            "out_path": {"type": "string", "description": "Optional output .glaze path (default: overwrite the input)."},
            "overwrite": {"type": "boolean", "default": false, "description": "Allow replacing an existing out_path."}
        }), &["path", "select", "name"]),
    );
    add(
        "glaze_expand_group",
        "Deterministically expand groups into a flat graph. By default expands every group instance and can save to out_path; with node it ungroups that one group instance and saves the edited project. Returns node/connection counts and flat node ids.",
        schema(json!({
            "path": {"type": "string", "description": "Path to a .glaze project file."},
            "out_path": {"type": "string", "description": "Optional output .glaze path for the expanded graph."},
            "node": {"type": "string", "description": "Optional group node id to ungroup in place instead of expanding all groups to a flat view."},
            "overwrite": {"type": "boolean", "default": false, "description": "Allow replacing an existing out_path."}
        }), &["path"]),
    );
    add(
        "glaze_flatten_group",
        "Flatten one group instance (or every group instance when node is omitted) into plain built-in/plugin nodes, recursively expanding nested groups, pruning unused group definitions and validating the result. Material maps evaluate identically before and after flatten. Writes the project (or out_path) and returns flattened group -> plain node ids.",
        schema(json!({
            "path": {"type": "string", "description": "Path to a .glaze project file."},
            "node": {"type": "string", "description": "Optional top-level group instance node id; omitted flattens every group instance."},
            "out_path": {"type": "string", "description": "Optional output .glaze path (default: overwrite the input)."},
            "overwrite": {"type": "boolean", "default": false, "description": "Allow replacing an existing out_path."}
        }), &["path"]),
    );
    add(
        "glaze_list_packs",
        "List installed packs under <library_dir>/packs with their enabled state, material presets, group presets, node presets and plugin specs. Packs are installed with glaze_install_pack; the bundled starter pack can be installed without a path.",
        schema(json!({"library_dir": {"type": "string", "description": "Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library."}}), &[]),
    );
    add(
        "glaze_install_pack",
        "Install a pack folder (pack.json plus material projects, group presets, node presets and plugin specs) into <library_dir>/packs/<pack-id>, or install the bundled starter pack when path is omitted. Validates every entry, rejects bad or conflicting packs with a reason and replaces an existing pack with the same id.",
        schema(json!({
            "path": {"type": "string", "description": "Pack folder containing pack.json; omit to install the bundled starter pack."},
            "library_dir": {"type": "string", "description": "Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library."}
        }), &[]),
    );
    add(
        "glaze_verify_pack",
        "Verify a pack folder before install without changing anything on disk. Checks the manifest schema, relative paths that could escape the pack folder, oversized or binary files, allowed image signatures and duplicate ids across materials, node presets, groups and plugins. Returns a report with valid, file count, total bytes, checks and clear refusal reasons.",
        schema(json!({
            "path": {"type": "string", "description": "Pack folder containing pack.json."}
        }), &["path"]),
    );
    add(
        "glaze_export_pack",
        "Save a .glaze project, or one saved group inside it, as a new pack folder (materials/, groups/ and pack.json) with an optional preview thumbnail copied into thumbs/. Fails if the output folder already contains pack.json. The new pack can then be installed with glaze_install_pack.",
        schema(json!({
            "path": {"type": "string", "description": "Source .glaze project file."},
            "out_dir": path,
            "id": {"type": "string", "description": "Pack and entry id (lowercase letters, digits, '_' or '-'); defaults to the sanitised project file stem."},
            "name": {"type": "string", "description": "Display name; defaults to the project name."},
            "description": {"type": "string", "description": "Optional description."},
            "group": {"type": "string", "description": "Optional saved group id to export as a group preset instead of the whole graph as a material preset."},
            "thumbnail": {"type": "string", "description": "Optional preview image (png, jpg or webp) copied into the pack."}
        }), &["path", "out_dir"]),
    );
    add(
        "glaze_insert_group_preset",
        "Insert a group preset from an installed pack into a .glaze project as a new group instance. Copies the needed group definitions (reusing identical ones), adds an unattached group node, validates and saves the project, and returns the group id and new node id.",
        schema(json!({
            "pack": {"type": "string", "description": "Installed pack id."},
            "preset": {"type": "string", "description": "Group preset id inside the pack."},
            "path": {"type": "string", "description": "Target .glaze project file."},
            "out_path": {"type": "string", "description": "Optional output .glaze path (default: overwrite the input)."},
            "overwrite": {"type": "boolean", "default": false, "description": "Allow replacing an existing out_path."},
            "x": {"type": "number", "description": "Optional canvas x position for the new group node."},
            "y": {"type": "number", "description": "Optional canvas y position for the new group node."},
            "library_dir": {"type": "string", "description": "Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library."}
        }), &["pack", "preset", "path"]),
    );
    add(
        "glaze_remove_pack",
        "Remove an installed pack by id from <library_dir>/packs. Returns the removed pack id.",
        schema(
            json!({
                "id": {"type": "string", "description": "Installed pack id, for example starter."},
                "library_dir": {"type": "string", "description": "Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library."}
            }),
            &["id"],
        ),
    );
    add(
        "glaze_apply_node_preset",
        "Apply a node preset from an installed pack to a node in a .glaze project. The node type must match the preset; all preset parameters replace the node's parameters and the project is validated and saved.",
        schema(json!({
            "pack": {"type": "string", "description": "Installed pack id, for example starter."},
            "preset": {"type": "string", "description": "Node preset id inside the pack, for example fine_value_noise."},
            "path": {"type": "string", "description": "Path to a .glaze project file."},
            "node": {"type": "string", "description": "Node id whose type matches the preset node type."},
            "out_path": {"type": "string", "description": "Optional output .glaze path (default: overwrite the input)."},
            "overwrite": {"type": "boolean", "default": false, "description": "Allow replacing an existing out_path."},
            "library_dir": {"type": "string", "description": "Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library."}
        }), &["pack", "preset", "path", "node"]),
    );
    add(
        "glaze_pack_material",
        "Write a material preset from an installed pack as a standalone .glaze project after validating it. Fails if the output exists unless overwrite is true.",
        schema(json!({
            "pack": {"type": "string", "description": "Installed pack id, for example starter."},
            "material": {"type": "string", "description": "Material preset id inside the pack, for example marble."},
            "path": path,
            "overwrite": {"type": "boolean", "default": false, "description": "Allow replacing an existing output file."},
            "library_dir": {"type": "string", "description": "Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library."}
        }), &["pack", "material", "path"]),
    );
    add(
        "glaze_scan_library",
        "Scan the material library: index all built-in presets, every .glaze project under source_dir recursively, and every saved group. Reads metadata without changing source files and writes the library index under library_dir. Returns counts by source kind, entries and skipped files with reasons.",
        schema(json!({
            "source_dir": {"type": "string", "description": "Folder to scan recursively for .glaze projects; defaults to examples/library when present, otherwise the working directory."},
            "library_dir": {"type": "string", "description": "Library cache/index folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library."}
        }), &[]),
    );
    add(
        "glaze_list_library",
        "List and search material library entries in deterministic order. Scans first when the index is missing or scan=true. Filters by name/description/tag text, tag, category, preset id or group source.",
        schema(json!({
            "source_dir": {"type": "string", "description": "Folder scanned when the index is missing or scan=true."},
            "library_dir": {"type": "string", "description": "Library cache/index folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library."},
            "query": {"type": "string", "description": "Case-insensitive text matched against name, description, id, tags, preset and group source."},
            "tag": {"type": "string", "description": "Exact tag filter."},
            "category": {"type": "string", "description": "Category filter: preset, material or group."},
            "preset": {"type": "string", "description": "Preset id filter."},
            "group_source": {"type": "string", "description": "Group source filter, for example preset:terrain_material or a project path."},
            "scan": {"type": "boolean", "default": false, "description": "Scan source_dir before listing."}
        }), &[]),
    );
    add(
        "glaze_get_library_entry",
        "Get one material library entry's metadata by id, including source hash, tags, group source, node counts and cached thumbnail path when present. Scans automatically when the index is missing.",
        schema(json!({
            "id": {"type": "string", "description": "Library entry id, for example preset:brick_wall or project:brick_sample-..."},
            "source_dir": {"type": "string", "description": "Folder scanned when the index is missing or scan=true."},
            "library_dir": {"type": "string", "description": "Library cache/index folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library."},
            "scan": {"type": "boolean", "default": false, "description": "Scan source_dir before reading the entry."}
        }), &["id"]),
    );
    add(
        "glaze_create_project_from_library",
        "Create a new .glaze project from a library entry (preset, project file or saved group rendered as a standalone project). Loads the entry, validates it and saves it to path; fails if path exists unless overwrite is true.",
        schema(json!({
            "id": {"type": "string", "description": "Library entry id to build on."},
            "path": path,
            "source_dir": {"type": "string", "description": "Folder scanned when the index is missing or scan=true."},
            "library_dir": {"type": "string", "description": "Library cache/index folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library."},
            "scan": {"type": "boolean", "default": false, "description": "Scan source_dir before creating the project."},
            "overwrite": {"type": "boolean", "default": false, "description": "Allow replacing an existing output file."}
        }), &["id", "path"]),
    );
    add(
        "glaze_eval_incremental",
        "Evaluate a project with the incremental evaluator. Run one or more passes over the same graph: the first fills the cache, later passes reuse cached node outputs and report evaluated and cached node counts with timings. Returns the cache statistics and output resolution.",
        schema(json!({
            "path": path,
            "size": {"type": "integer", "minimum": 64, "maximum": 4096, "description": "Optional output resolution override."},
            "passes": {"type": "integer", "minimum": 1, "maximum": 20, "default": 2, "description": "Number of evaluation passes on the same graph."}
        }), &["path"]),
    );
    add(
        "glaze_profile_graph",
        "Profile every node of a project with the real CPU evaluator. Returns wall time per node, cache hits vs nodes actually evaluated, graph total, parallel share, deterministic node order, hotspot nodes with share of node time and a plain suggestion line, and SHA-256 hashes of the rendered map samples. Optional map selects which map hashes to include (basecolor, height, normal, roughness, metallic, ao, orm, packed). Profiling does not change rendered bytes.",
        schema(json!({
            "path": path,
            "size": {"type": "integer", "minimum": 64, "maximum": 4096, "description": "Optional output resolution override."},
            "map": {"type": "string", "description": "Map key or comma-separated keys to hash: basecolor, height, normal, roughness, metallic, ao, orm, packed (default: all seven canonical maps)."},
            "top": {"type": "integer", "minimum": 1, "maximum": 100, "default": 8, "description": "Number of hotspot nodes to report."}
        }), &["path"]),
    );
    add(
        "glaze_list_reuse_presets",
        "List reusable material and graph presets stored in the presets folder. Returns kind, name, description, node count and file for each preset.",
        schema(json!({
            "dir": {"type": "string", "description": "Presets folder; defaults to GLAZE_REUSE_DIR or <library>/reuse-presets."}
        }), &[]),
    );
    add(
        "glaze_save_reuse_preset",
        "Save a reusable preset from a project: pass a material node id to save the complete material (material preset), or one or more other node ids to save their upstream graph branch (graph preset). The preset is stored in the presets folder and can be applied to other documents.",
        schema(json!({
            "path": path,
            "node": {"type": "string", "description": "Node id to save, or comma separated node ids."},
            "nodes": {"type": "array", "items": {"type": "string"}, "description": "Node ids to save (alternative to node)."},
            "name": {"type": "string", "description": "Preset display name."},
            "kind": {"type": "string", "enum": ["auto", "material", "graph"], "default": "auto"},
            "description": {"type": "string", "default": ""},
            "dir": {"type": "string", "description": "Presets folder; defaults to GLAZE_REUSE_DIR or <library>/reuse-presets."},
            "out": {"type": "string", "description": "Also write the portable preset file to this path."}
        }), &["path", "name"]),
    );
    add(
        "glaze_apply_reuse_preset",
        "Apply a stored reusable preset to a project. Material presets replace the project graph by default, or are inserted as a new top layer when replace is false; graph presets are inserted as a new branch with fresh ids. Validates the result and writes the project to path or out.",
        schema(json!({
            "path": path,
            "name": {"type": "string", "description": "Preset name or file slug."},
            "replace": {"type": "boolean", "default": true, "description": "Material presets replace the graph when true and are inserted as a top layer when false."},
            "out": {"type": "string", "description": "Output project path; defaults to path."},
            "dir": {"type": "string", "description": "Presets folder; defaults to GLAZE_REUSE_DIR or <library>/reuse-presets."}
        }), &["path", "name"]),
    );
    add(
        "glaze_export_reuse_preset",
        "Export a stored reusable preset to a portable .glazepreset file that can be imported on another machine or document set.",
        schema(json!({
            "name": {"type": "string", "description": "Preset name or file slug."},
            "out": {"type": "string", "description": "Output preset file path."},
            "dir": {"type": "string", "description": "Presets folder; defaults to GLAZE_REUSE_DIR or <library>/reuse-presets."}
        }), &["name", "out"]),
    );
    add(
        "glaze_import_reuse_preset",
        "Import a .glazepreset file into the presets folder. The file is validated strictly (format, version, node types, parameters, ports, cycles).",
        schema(json!({
            "path": {"type": "string", "description": "Preset file (.glazepreset) to import."},
            "dir": {"type": "string", "description": "Presets folder; defaults to GLAZE_REUSE_DIR or <library>/reuse-presets."}
        }), &["path"]),
    );
    add(
        "glaze_remove_reuse_preset",
        "Remove a stored reusable preset from the presets folder.",
        schema(
            json!({
                "name": {"type": "string", "description": "Preset name or file slug."},
                "dir": {"type": "string", "description": "Presets folder; defaults to GLAZE_REUSE_DIR or <library>/reuse-presets."}
            }),
            &["name"],
        ),
    );
    add(
        "glaze_flatten_stack",
        "Flatten a layered .glaze project into plain wired graph nodes: one final material node, one layer_blend node per active layer (with normal helpers when a layer material has no explicit normal), unused layer nodes pruned, groups expanded and the graph validated strictly. Every map renders byte-identical to the live layer stack at 64 and 512 px. Returns the new node ids, final material id, blend node ids and before/after counts. Refuses stacks with no layers or baked_material layers.",
        schema(json!({
            "path": path,
            "out_path": {"type": "string", "description": "Optional output .glaze path (default: overwrite the input)."},
            "overwrite": {"type": "boolean", "default": false, "description": "Allow replacing an existing out_path."}
        }), &["path"]),
    );
    add(
        "glaze_flatten_layers",
        "Flatten a layered .glaze project into one baked material node. The base material, every layer with its mask, opacity and blend mode and the nodes that feed them are baked into a single baked_material node; layers, connections, groups and timeline animation are removed. The flattened project renders byte-identical maps to the live stack.",
        schema(json!({
            "path": path,
            "out_path": {"type": "string", "description": "Optional output .glaze path (default: overwrite the input)."},
            "overwrite": {"type": "boolean", "default": false, "description": "Allow replacing an existing out_path."}
        }), &["path"]),
    );
    add(
        "glaze_enable_pack",
        "Enable an installed pack. Its plugin specs load into the active plugin registry; disabled packs stay installed but their plugins do not load.",
        schema(json!({
            "id": {"type": "string", "description": "Installed pack id."},
            "library_dir": {"type": "string", "description": "Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library."}
        }), &["id"]),
    );
    add(
        "glaze_disable_pack",
        "Disable an installed pack without removing it. Its plugin specs stop loading into the active plugin registry; materials, groups and node presets stay on disk.",
        schema(json!({
            "id": {"type": "string", "description": "Installed pack id."},
            "library_dir": {"type": "string", "description": "Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library."}
        }), &["id"]),
    );
    add(
        "glaze_edit_group",
        "Free-form group editing: rename a group definition, expose or unexpose an internal port as a group input or output, reorder an exposed port, or dissolve the group (flatten its instances and remove the definition). Writes the project (or out_path) and returns the updated group.",
        schema(json!({
            "path": path,
            "group": {"type": "string", "description": "Group definition id."},
            "action": {"type": "string", "enum": ["rename", "expose", "unexpose", "reorder", "dissolve"], "description": "Edit action."},
            "name": {"type": "string", "description": "New group name for rename."},
            "description": {"type": "string", "description": "Optional new description for rename."},
            "node": {"type": "string", "description": "Internal node id for expose."},
            "port": {"type": "string", "description": "Internal port name for expose."},
            "output": {"type": "boolean", "default": false, "description": "Target exposed outputs instead of inputs (expose/unexpose/reorder)."},
            "exposed_name": {"type": "string", "description": "Exposed port name for unexpose/reorder, or the desired name for expose."},
            "index": {"type": "integer", "minimum": 0, "description": "New zero-based position for reorder."},
            "out_path": {"type": "string", "description": "Optional output .glaze path (default: overwrite the input)."},
            "overwrite": {"type": "boolean", "default": false, "description": "Allow replacing an existing out_path."}
        }), &["path", "group", "action"]),
    );
    add(
        "glaze_queue_run",
        "Run a resumable render queue file headlessly. Each job names a document, out folder, size, maps and target. The state file is written after every job; with resume=true, ok jobs whose outputs are intact are skipped. Returns a summary with per-job status, timings and output bytes.",
        schema(json!({
            "path": {"type": "string", "description": "Queue file (.json)."},
            "resume": {"type": "boolean", "default": false, "description": "Reuse ok jobs from the recorded state file when their outputs are intact."},
            "state_path": {"type": "string", "description": "Optional state file path (default: <queue stem>.state.json next to the queue file)."},
            "log_dir": {"type": "string", "description": "Optional folder for one log file per job (default: batch-logs next to the queue file)."},
            "workers": {"type": "integer", "minimum": 1, "maximum": 16, "description": "Optional number of local workers for a distributed run over loopback sockets; omitted runs sequentially."},
            "secret": {"type": "string", "description": "Optional shared secret required by workers when workers is set."},
            "auth_token": {"type": "string", "description": "Optional auth token required from workers (constant-time check)."},
            "retry_attempts": {"type": "integer", "minimum": 1, "maximum": 100, "description": "Optional worker reconnect attempts with exponential backoff (default 5)."},
            "retry_base_ms": {"type": "integer", "minimum": 1, "maximum": 60000, "description": "Optional base delay in milliseconds for exponential reconnect backoff (default 100)."},
            "tls_cert": {"type": "string", "description": "Optional TLS certificate PEM path for the local coordinator (requires tls_key)."},
            "tls_key": {"type": "string", "description": "Optional TLS private key PEM path for the local coordinator (requires tls_cert)."},
            "tls_ca": {"type": "string", "description": "Optional CA/certificate PEM path local workers use to verify the coordinator (default: tls_cert)."},
            "tls_server_name": {"type": "string", "description": "Optional TLS server name checked against the coordinator certificate."},
            "stale_timeout_ms": {"type": "integer", "minimum": 100, "maximum": 600000, "description": "Optional stale-worker timeout in milliseconds (default: GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS or 5000)."}
        }), &["path"]),
    );
    add(
        "glaze_queue_status",
        "Show recorded job states of a render queue file without rendering anything. Returns counts, timings and one record per job.",
        schema(json!({
            "path": {"type": "string", "description": "Queue file (.json)."},
            "state_path": {"type": "string", "description": "Optional state file path."}
        }), &["path"]),
    );
    add(
        "glaze_cache",
        "Inspect, list, prune or clear the on-disk Glaze caches. action=info reports the image decode cache and incremental node cache; action=list lists project cache namespaces with entries, bytes, hit rate and last used time; action=prune removes the oldest quarter of entries from one project or all projects; action=clear removes cached decoded images (and with project set, that project's node namespace).",
        schema(json!({
            "action": {"type": "string", "enum": ["info", "list", "prune", "clear"], "default": "info", "description": "info, list, prune or clear."},
            "project": {"type": "string", "description": "Optional project name or namespace id for prune; with action=clear removes that project namespace."}
        }), &[]),
    );
    add(
        "glaze_cache_list",
        "List the on-disk incremental node cache project namespaces: project name, namespace id, entry count, bytes on disk, hit rate, hits, misses and last used time.",
        schema(json!({}), &[]),
    );
    add(
        "glaze_cache_prune",
        "Remove the oldest quarter of cached node entries from one project namespace (project name or id) or from every project when project is omitted. Returns files and bytes removed per project.",
        schema(json!({
            "project": {"type": "string", "description": "Optional project name or namespace id; omitted prunes every namespace."}
        }), &[]),
    );
    add(
        "glaze_cache_clear",
        "Clear one project's incremental node cache namespace when project is set, or clear both the incremental node cache and the image decode cache when project is omitted. Returns removed files and bytes.",
        schema(json!({
            "project": {"type": "string", "description": "Optional project name or namespace id to clear only that namespace."}
        }), &[]),
    );
    add(
        "glaze_queue_drain",
        "Drain a render queue: finish every remaining job (reusing intact ok jobs), write the state file, and stop workers when the queue is empty. Set workers to run local worker threads over loopback sockets; omitted runs sequentially. Returns the queue summary with stopped workers.",
        schema(json!({
            "path": {"type": "string", "description": "Queue file (.json)."},
            "state_path": {"type": "string", "description": "Optional state file path."},
            "log_dir": {"type": "string", "description": "Optional folder for one log file per job (default: batch-logs next to the queue file)."},
            "workers": {"type": "integer", "minimum": 1, "maximum": 16, "description": "Optional number of local workers; omitted runs sequentially."},
            "stale_timeout_ms": {"type": "integer", "minimum": 100, "maximum": 600000, "description": "Optional stale-worker timeout in milliseconds (default: GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS or 5000)."},
            "secret": {"type": "string", "description": "Optional shared secret required by local workers."},
            "auth_token": {"type": "string", "description": "Optional auth token required from local workers."},
            "tls_cert": {"type": "string", "description": "Optional TLS certificate PEM path for the local coordinator (requires tls_key)."},
            "tls_key": {"type": "string", "description": "Optional TLS private key PEM path for the local coordinator (requires tls_cert)."},
            "tls_ca": {"type": "string", "description": "Optional CA/certificate PEM path local workers use to verify the coordinator (default: tls_cert)."},
            "tls_server_name": {"type": "string", "description": "Optional TLS server name checked against the coordinator certificate."}
        }), &["path"]),
    );
    for (name, _node_type, description) in [
        ("glaze_filter_auto_levels", "auto_levels", "Auto Levels filter preview: stretches a gray input using low/high percentiles with strength and optional invert."),
        ("glaze_filter_histogram_scan", "histogram_scan", "Histogram Scan filter preview: ranks pixels by cumulative histogram and thresholds around a scan position with a contrast window."),
        ("glaze_filter_distance", "distance", "Distance and Angle filter preview: outputs the wrapped distance falloff (`out`) and/or nearest-edge direction angle (`angle`) from a thresholded gray input."),
        ("glaze_filter_flood_fill", "flood_fill", "Flood Fill preview: grows seeded regions inside a colour tolerance on a generated colour source and returns the filled colour or mask preview."),
        ("glaze_filter_flood_fill_random_grayscale", "flood_fill_random_grayscale", "Flood Fill to Random Grayscale preview: fills every connected region of a thresholded mask with a deterministic random gray value."),
        ("glaze_filter_warp", "warp", "Warp filter preview: displaces a gray source by wrapped displacement maps and returns the warped result."),
        ("glaze_filter_value_processor", "value_processor", "Value Processor preview: applies separate editable curves to the R, G, B and A channels of an input and returns the processed colour."),
        ("glaze_filter_splatter_circular", "splatter_circular", "Splatter Circular preview: scatters deterministic shapes on concentric rings and returns the colour or mask preview."),
    ] {
        add(
            name,
            description,
            schema(json!({
                "out": {"type": "string", "description": "Output PNG preview path."},
                "size": {"type": "integer", "minimum": 64, "maximum": 1024, "default": 512},
                "output": {"type": "string", "description": "Output port to preview when the node has several outputs (default: first output)."},
                "params": {"type": "object", "description": "Node parameter overrides validated against the node spec."}
            }), &["out"]),
        );
    }
    add(
        "glaze_bake_mesh_ao",
        "Bake real 3D mesh ambient occlusion from a Wavefront OBJ file with a BVH ray test. Writes a UV-space AO PNG and returns bake statistics; sample count, distance and bias are configurable. FBX is not supported.",
        schema(json!({
            "mesh": {"type": "string", "description": "Path to a Wavefront OBJ mesh with UVs (planar fallback if none)."},
            "out": {"type": "string", "description": "Output AO PNG path."},
            "samples": {"type": "integer", "minimum": 4, "maximum": 256, "default": 64},
            "distance": {"type": "number", "minimum": 0.01, "maximum": 100, "default": 0.5},
            "bias": {"type": "number", "minimum": 0, "maximum": 1, "default": 0.001},
            "size": {"type": "integer", "minimum": 32, "maximum": 2048, "default": 512}
        }), &["mesh", "out"]),
    );
    add(
        "glaze_set_image_path",
        "Set or clear the file path of an `image` node in a project, and optionally its color_space and wrap parameters. Pass an empty image_path to clear the path back to the neutral grey placeholder. The image node reads PNG (8/16-bit), TIFF (8/16-bit) and EXR (half/float) files. Saves and validates the project.",
        schema(json!({
            "path": path,
            "node": {"type": "string", "description": "Id of an existing image node."},
            "image_path": {"type": "string", "description": "Path to a PNG, TIFF or EXR file; empty clears the path."},
            "color_space": {"type": "string", "enum": ["srgb", "linear"], "description": "Optional colour space override: srgb (default) or linear."},
            "wrap": {"type": "string", "enum": ["tile", "clamp"], "description": "Optional wrap override: tile (default) or clamp."},
            "out_path": {"type": "string", "description": "Optional output project path (default: overwrite the input path)."},
            "overwrite": {"type": "boolean", "default": false}
        }), &["path", "node", "image_path"]),
    );
    add(
        "glaze_render_channel_pack",
        "Render the project's custom packed RGBA map (or override the four channel sources, invert flags and bit depth) to a PNG. Sources are canonical map names (basecolor, height, normal, roughness, metallic, ao, orm) or node:port graph outputs; empty sources use constants (0 in R/G/B, 1 in A).",
        schema(json!({
            "path": path,
            "out": {"type": "string", "description": "Output RGBA PNG path."},
            "size": {"type": "integer", "minimum": 64, "maximum": 4096, "description": "Square output size in pixels (default: project resolution)."},
            "bit_depth": {"type": "integer", "enum": [8, 16], "description": "Bit depth override: 8 or 16."},
            "r": {"type": "string", "description": "Optional red channel source override."},
            "g": {"type": "string", "description": "Optional green channel source override."},
            "b": {"type": "string", "description": "Optional blue channel source override."},
            "a": {"type": "string", "description": "Optional alpha channel source override."},
            "invert_r": {"type": "boolean", "default": false},
            "invert_g": {"type": "boolean", "default": false},
            "invert_b": {"type": "boolean", "default": false},
            "invert_a": {"type": "boolean", "default": false}
        }), &["path", "out"]),
    );
    add(
        "glaze_set_channel_pack",
        "Save a custom packed-map channel pack in the project document: up to four sources into R, G, B and A, per-channel invert and 8/16-bit choice. Enabled packs render during evaluation and export through the existing export targets as the `packed` map. Saves and validates the project.",
        schema(json!({
            "path": path,
            "r": {"type": "string", "description": "Red source: map name or node:port; empty for constant."},
            "g": {"type": "string", "description": "Green source: map name or node:port; empty for constant."},
            "b": {"type": "string", "description": "Blue source: map name or node:port; empty for constant."},
            "a": {"type": "string", "description": "Alpha source: map name or node:port; empty for constant 1."},
            "invert_r": {"type": "boolean", "default": false},
            "invert_g": {"type": "boolean", "default": false},
            "invert_b": {"type": "boolean", "default": false},
            "invert_a": {"type": "boolean", "default": false},
            "bit_depth": {"type": "integer", "enum": [8, 16], "default": 8},
            "enabled": {"type": "boolean", "default": true},
            "out_path": {"type": "string", "description": "Optional output project path (default: overwrite the input path)."},
            "overwrite": {"type": "boolean", "default": false}
        }), &["path"]),
    );
    add(
        "glaze_bake_mesh_uv",
        "Bake the five standard PBR maps (basecolor, normal, roughness, metalness, ao) into an existing OBJ mesh UV layout by rasterising its UV triangles, with padding, UV island dilation, per-face tangent normals and measured coverage in the report. An optional low-poly cage OBJ adds simple high-to-low projection with a ray offset. FBX is not supported.",
        schema(json!({
            "path": path,
            "mesh": {"type": "string", "description": "Wavefront OBJ mesh with UVs that receives the bake."},
            "out_dir": {"type": "string", "description": "Output folder for the five maps and mesh-bake.json."},
            "size": {"type": "integer", "minimum": 64, "maximum": 2048, "default": 1024},
            "padding": {"type": "integer", "minimum": 0, "maximum": 32, "default": 4},
            "format": {"type": "string", "enum": ["png8", "png16", "exr-half"], "default": "png8"},
            "cage": {"type": "string", "description": "Optional low-poly cage OBJ path for high-to-low projection."},
            "cage_offset": {"type": "number", "minimum": 0, "maximum": 10, "default": 0.05},
            "normal_convention": {"type": "string", "enum": ["opengl", "directx"], "default": "opengl"}
        }), &["path", "mesh", "out_dir"]),
    );
    // v3.0.0: every tool accepts an optional CPU thread count for parallel
    // evaluation inside one job. The call wrapper applies it for the call only.
    for tool in &mut out {
        if let Some(props) = tool
            .get_mut("inputSchema")
            .and_then(|s| s.get_mut("properties"))
            .and_then(|p| p.as_object_mut())
        {
            props.insert(
                "threads".to_string(),
                json!({
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 256,
                    "description": "Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count)."
                }),
            );
        }
    }
    out
}

fn arg_str<'a>(args: &'a Json, key: &str) -> Result<&'a str> {
    args.get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| GlazeError::usage(format!("missing required string argument '{key}'")))
}

fn opt_str<'a>(args: &'a Json, key: &str) -> Option<&'a str> {
    args.get(key).and_then(|v| v.as_str())
}

fn opt_u64(args: &Json, key: &str) -> Result<Option<u64>> {
    match args.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(v) => v.as_u64().map(Some).ok_or_else(|| {
            GlazeError::usage(format!("argument '{key}' must be a non-negative integer"))
        }),
    }
}

fn opt_bool(args: &Json, key: &str, default: bool) -> Result<bool> {
    match args.get(key) {
        None | Some(Json::Null) => Ok(default),
        Some(Json::Bool(b)) => Ok(*b),
        Some(_) => Err(GlazeError::usage(format!(
            "argument '{key}' must be true or false"
        ))),
    }
}

fn eval_device_arg(args: &Json) -> Result<EvalDevice> {
    match opt_str(args, "device") {
        Some(text) => EvalDevice::parse(text).ok_or_else(|| {
            GlazeError::usage(format!("unknown device '{text}': use auto, cpu or gpu"))
        }),
        None => Ok(EvalDevice::from_env()),
    }
}

fn opt_size(args: &Json, key: &str) -> Result<Option<usize>> {
    match opt_u64(args, key)? {
        None => Ok(None),
        Some(v) if (64..=4096).contains(&v) => Ok(Some(v as usize)),
        Some(v) => Err(GlazeError::usage(format!(
            "argument '{key}' = {v} is outside 64..=4096"
        ))),
    }
}

fn bit_depth(args: &Json) -> Result<u8> {
    match opt_u64(args, "bit_depth")? {
        None => Ok(8),
        Some(8) => Ok(8),
        Some(16) => Ok(16),
        Some(v) => Err(GlazeError::usage(format!(
            "bit_depth must be 8 or 16, got {v}"
        ))),
    }
}

fn convention(args: &Json) -> Result<NormalConvention> {
    match opt_str(args, "normal_convention") {
        None => Ok(NormalConvention::OpenGl),
        Some(s) => NormalConvention::parse(s),
    }
}

fn preview_size(args: &Json) -> Result<u32> {
    match opt_u64(args, "preview_size")? {
        None => Ok(768),
        Some(v) if (64..=2048).contains(&v) => Ok(v as u32),
        Some(v) => Err(GlazeError::usage(format!(
            "preview_size = {v} is outside 64..=2048"
        ))),
    }
}

fn err_summary(errors: &[GlazeError]) -> Vec<Json> {
    errors
        .iter()
        .map(|e| json!({"code": e.code(), "subject": e.subject, "message": e.message}))
        .collect()
}

fn edit_result(project: &Project) -> Json {
    let errors = project.validate();
    json!({
        "saved": true,
        "node_count": project.nodes.len(),
        "connection_count": project.connections.len(),
        "layer_count": project.layers.len(),
        "valid": errors.is_empty(),
        "errors": err_summary(&errors)
    })
}

fn summary_json(path: &Path, project: &Project) -> Json {
    let errors = project.validate();
    let output = project
        .nodes
        .iter()
        .find(|n| n.node_type == "material")
        .map(|n| format!("material:{}", n.id))
        .unwrap_or_else(|| "pbr_* markers".to_string());
    json!({
        "path": path.display().to_string(),
        "name": project.name,
        "description": project.description,
        "format": project.format,
        "version": project.version,
        "resolution": project.resolution,
        "seed": project.seed,
        "node_count": project.nodes.len(),
        "connection_count": project.connections.len(),
        "output": output,
        "base_material": project.base_material_node().map(|n| n.id.clone()),
        "layer_count": project.layers.len(),
        "layers": project.layers,
        "valid": errors.is_empty(),
        "errors": err_summary(&errors),
        "nodes": project.nodes.iter().map(|n| json!({"id": n.id, "type": n.node_type, "label": n.label()})).collect::<Vec<_>>(),
        "connections": project.connections,
    })
}

fn evaluate_at(path: &Path, size: Option<usize>) -> Result<(Project, MaterialMaps, usize)> {
    let project = load_validated(path)?;
    let ev = evaluate_auto(&project, size)?;
    let res = ev.resolution;
    Ok((project, ev.material, res))
}

fn plugin_node_json_mcp(p: &glaze_core::plugins::PluginNode) -> Json {
    let lookup = NodeLookup::Plugin(p);
    let ports = |ports: Vec<glaze_core::nodes::PortInfo>| -> Vec<Json> {
        ports
            .into_iter()
            .map(|port| {
                json!({
                    "name": port.name,
                    "type": port.ty.as_str(),
                    "optional": port.optional,
                    "doc": port.doc
                })
            })
            .collect()
    };
    let params: Vec<Json> = lookup
        .params()
        .into_iter()
        .map(|param| {
            let mut obj = json!({
                "name": param.name,
                "type": param.type_name,
                "default": param.default,
                "doc": param.doc
            });
            if let Some(min) = param.min {
                obj["min"] = json!(min);
            }
            if let Some(max) = param.max {
                obj["max"] = json!(max);
            }
            if !param.variants.is_empty() {
                obj["variants"] = json!(param.variants);
            }
            obj
        })
        .collect();
    json!({
        "id": p.id,
        "category": p.category.as_str(),
        "doc": p.description,
        "display_name": p.display_name,
        "inputs": ports(lookup.inputs()),
        "outputs": ports(lookup.outputs()),
        "params": params,
        "plugin": true,
        "source": "plugin",
        "plugin_id": p.plugin_id
    })
}

/// Build a small self-contained source -> filter graph, evaluate it and write a PNG preview.
fn filter_preview(args: &Json, node_type: &str) -> Result<Json> {
    use glaze_core::eval::evaluate;
    let out = PathBuf::from(arg_str(args, "out")?);
    let size = args
        .get("size")
        .and_then(|v| v.as_u64())
        .unwrap_or(512)
        .clamp(64, 1024) as usize;
    let mut project = Project::empty(format!("Filter preview: {node_type}"));
    project.resolution = size as u32;
    project.add_node(Node::new("base", "uniform").with_param("value", 0.6));
    project.add_node(Node::new("rough", "uniform").with_param("value", 0.5));
    project.add_node(Node::new("metal", "uniform").with_param("value", 0.0));
    project.add_node(Node::new("ao", "uniform").with_param("value", 1.0));
    project.add_node(Node::new("mat", "material"));
    project.connect("base", "out", "mat", "base_color");
    project.connect("base", "out", "mat", "height");
    project.connect("rough", "out", "mat", "roughness");
    project.connect("metal", "out", "mat", "metallic");
    project.connect("ao", "out", "mat", "ao");
    let mut node = Node::new("filter", node_type);
    if let Some(params) = args.get("params") {
        let Some(map) = params.as_object() else {
            return Err(GlazeError::usage("argument 'params' must be an object"));
        };
        for (k, v) in map {
            node.params.insert(k.clone(), v.clone());
        }
    }
    let spec = node_spec(node_type)
        .ok_or_else(|| GlazeError::validation(format!("unknown filter node '{node_type}'")))?;
    match node_type {
        "splatter_circular" => {
            project.add_node(node.clone());
        }
        "flood_fill" => {
            project.add_node(Node::new("src", "tile_generator"));
            project.add_node(node.clone());
            project.connect("src", "color", "filter", "in");
        }
        "warp" => {
            project.add_node(Node::new("src", "value_noise"));
            project.add_node(Node::new("src2", "perlin"));
            project.add_node(node.clone());
            project.connect("src", "out", "filter", "image");
            project.connect("src2", "out", "filter", "warp_x");
        }
        _ => {
            project.add_node(Node::new("src", "value_noise"));
            project.add_node(node.clone());
            let port = spec.inputs.first().map(|i| i.name).unwrap_or("in");
            project.connect("src", "out", "filter", port);
        }
    }
    let output_port = match opt_str(args, "output") {
        Some(p) => {
            if spec.outputs.iter().all(|o| o.name != p) {
                return Err(GlazeError::usage(format!(
                    "node '{node_type}' has no output port '{p}'; outputs: {}",
                    spec.outputs
                        .iter()
                        .map(|o| o.name)
                        .collect::<Vec<_>>()
                        .join(", ")
                )));
            }
            p.to_string()
        }
        None => spec
            .outputs
            .first()
            .map(|o| o.name)
            .unwrap_or("out")
            .to_string(),
    };
    let ty = spec
        .outputs
        .iter()
        .find(|o| o.name == output_port)
        .map(|o| o.ty);
    if ty == Some(glaze_core::nodes::DataType::Color) {
        project.connect("filter", &output_port, "mat", "base_color");
    } else {
        project.connect("filter", &output_port, "mat", "height");
    }
    let ev = evaluate(&project, Some(size))?;
    let image = ev
        .outputs
        .get(&("filter".to_string(), output_port.clone()))
        .ok_or_else(|| {
            GlazeError::evaluation(format!(
                "filter '{node_type}' produced no '{output_port}' output"
            ))
        })?;
    let color = image.color;
    let bytes = export::encode_png(image, 8, color)?;
    export::write_bytes(&out, &bytes)?;
    let (min, max, mean) = if color {
        let mut mn = f32::INFINITY;
        let mut mx = f32::NEG_INFINITY;
        let mut sum = 0.0f32;
        for px in image.rgba_data() {
            let v = (px[0] + px[1] + px[2]) / 3.0;
            mn = mn.min(v);
            mx = mx.max(v);
            sum += v;
        }
        let n = image.rgba_data().len().max(1) as f32;
        (mn, mx, sum / n)
    } else {
        let data = image.gray_data();
        let mut mn = f32::INFINITY;
        let mut mx = f32::NEG_INFINITY;
        let mut sum = 0.0f32;
        for &v in data {
            mn = mn.min(v);
            mx = mx.max(v);
            sum += v;
        }
        (mn, mx, sum / data.len().max(1) as f32)
    };
    Ok(json!({
        "out": out.display().to_string(),
        "node_type": node_type,
        "output": output_port,
        "outputs": spec.outputs.iter().map(|o| o.name).collect::<Vec<_>>(),
        "size": size,
        "color": color,
        "min": min,
        "max": max,
        "mean": mean,
        "bytes": bytes.len()
    }))
}
/// Execute one tool by name with JSON arguments. Errors become `isError: true` results
/// in the JSON-RPC layer. An optional `threads` argument overrides the CPU thread
/// count for this call only.
pub fn call_tool(name: &str, args: &Json) -> Result<Json> {
    let prev = glaze_core::eval::threads_override();
    let mut changed = false;
    if let Some(v) = args.get("threads") {
        let n = v
            .as_u64()
            .ok_or_else(|| GlazeError::usage("threads must be an integer between 1 and 256"))?;
        if n == 0 || n > 256 {
            return Err(GlazeError::usage("threads must be an integer between 1 and 256"));
        }
        glaze_core::eval::set_threads_override(Some(n as usize));
        changed = true;
    }
    let result = call_tool_inner(name, args);
    if changed {
        glaze_core::eval::set_threads_override(prev);
    }
    result
}

fn call_tool_inner(name: &str, args: &Json) -> Result<Json> {
    match name {
        "glaze_list_nodes" => {
            let cat = opt_str(args, "category");
            if let Some(c) = cat {
                if ![
                    "generator",
                    "mask",
                    "filter",
                    "adjustment",
                    "operation",
                    "color",
                    "post",
                    "pbr",
                ]
                .contains(&c)
                {
                    return Err(GlazeError::usage(format!("unknown category '{c}'")));
                }
            }
            let search = opt_str(args, "search").map(|s| s.to_ascii_lowercase());
            let full = opt_bool(args, "full", true)?;
            let reg = active_registry();
            let matches = |id: &str, category: &str, doc: &str, params: &[String]| -> bool {
                cat.map(|c| category == c).unwrap_or(true)
                    && search
                        .as_ref()
                        .map(|q| {
                            id.to_ascii_lowercase().contains(q)
                                || doc.to_ascii_lowercase().contains(q)
                                || params.iter().any(|p| p.to_ascii_lowercase().contains(q))
                        })
                        .unwrap_or(true)
            };
            let mut nodes: Vec<Json> = Vec::new();
            for spec in node_specs() {
                let names: Vec<String> = spec.params.iter().map(|p| p.name.to_string()).collect();
                if matches(spec.id, spec.category.as_str(), spec.doc, &names) {
                    if full {
                        let mut obj = node_to_json(spec);
                        obj["plugin"] = json!(false);
                        nodes.push(obj);
                    } else {
                        nodes.push(json!({"id": spec.id, "category": spec.category.as_str(), "doc": spec.doc, "plugin": false}));
                    }
                }
            }
            for p in &reg.nodes {
                let lookup = NodeLookup::Plugin(p);
                let names: Vec<String> = lookup
                    .params()
                    .into_iter()
                    .map(|param| param.name)
                    .collect();
                if matches(&p.id, p.category.as_str(), &p.description, &names) {
                    if full {
                        nodes.push(plugin_node_json_mcp(p));
                    } else {
                        nodes.push(json!({"id": p.id, "category": p.category.as_str(), "doc": p.description, "plugin": true, "plugin_id": p.plugin_id}));
                    }
                }
            }
            Ok(json!({
                "total_in_library": node_specs().len() + reg.nodes.len(),
                "builtin_count": node_specs().len(),
                "plugin_count": reg.nodes.len(),
                "count": nodes.len(),
                "nodes": nodes
            }))
        }
        "glaze_get_node" => {
            let id = arg_str(args, "id")?;
            let reg = active_registry();
            if let Some(spec) = node_spec(id) {
                let mut obj = node_to_json(spec);
                obj["plugin"] = json!(false);
                return Ok(obj);
            }
            if let Some(p) = reg.node(id) {
                return Ok(plugin_node_json_mcp(p));
            }
            Err(GlazeError::not_found(format!("unknown node type '{id}'")))
        }
        "glaze_list_plugins" => {
            let dir = match opt_str(args, "plugins_dir") {
                Some(d) => PathBuf::from(d),
                None => default_plugins_dir(),
            };
            let reg = PluginRegistry::load_dir(&dir);
            let plugins: Vec<Json> = reg
                .plugins
                .iter()
                .map(|p| {
                    json!({
                        "id": p.id,
                        "name": p.name,
                        "description": p.description,
                        "source": p.source.display().to_string(),
                        "nodes": p.node_ids
                    })
                })
                .collect();
            let nodes: Vec<Json> = reg
                .nodes
                .iter()
                .map(|p| {
                    let lookup = NodeLookup::Plugin(p);
                    json!({
                        "id": p.id,
                        "plugin_id": p.plugin_id,
                        "category": p.category.as_str(),
                        "display_name": p.display_name,
                        "doc": p.description,
                        "inputs": lookup.inputs().iter().map(|i| json!({"name": i.name, "type": i.ty.as_str(), "optional": i.optional})).collect::<Vec<_>>(),
                        "outputs": lookup.outputs().iter().map(|o| json!({"name": o.name, "type": o.ty.as_str()})).collect::<Vec<_>>(),
                        "params": lookup.params().iter().map(|x| json!({"name": x.name, "type": x.type_name, "default": x.default, "min": x.min, "max": x.max, "variants": x.variants})).collect::<Vec<_>>()
                    })
                })
                .collect();
            let issues: Vec<Json> = reg
                .issues
                .iter()
                .map(|i| json!({"path": i.path, "message": i.message}))
                .collect();
            Ok(json!({
                "plugins_dir": dir.display().to_string(),
                "plugin_count": reg.plugins.len(),
                "node_count": reg.nodes.len(),
                "issue_count": reg.issues.len(),
                "plugins": plugins,
                "nodes": nodes,
                "issues": issues
            }))
        }
        "glaze_plugin_pack_list" => {
            let dir = library_dir_from_args(args);
            let reg = glaze_core::packs::pack_registry(&dir)?;
            Ok(serde_json::to_value(reg).unwrap_or(Json::Null))
        }
        "glaze_plugin_pack_import" => {
            let dir = library_dir_from_args(args);
            let path = PathBuf::from(arg_str(args, "path")?);
            let installed = glaze_core::packs::install_pack(&path, &dir)?;
            glaze_core::plugins::reload_active_plugins_for_library(&dir);
            let reg = glaze_core::packs::pack_registry(&dir)?;
            let entry = reg.packs.into_iter().find(|p| p.id == installed.id);
            let skipped = entry
                .as_ref()
                .map(|p| p.skipped.clone())
                .unwrap_or_default();
            Ok(json!({
                "imported": true,
                "library_dir": dir.display().to_string(),
                "pack": installed,
                "registry_entry": entry,
                "skipped": skipped
            }))
        }
        "glaze_plugin_pack_export" => {
            let dir = library_dir_from_args(args);
            let id = arg_str(args, "id")?;
            let out_dir = PathBuf::from(arg_str(args, "out_dir")?);
            let report = glaze_core::packs::export_installed_pack(&dir, id, &out_dir)?;
            Ok(serde_json::to_value(report).unwrap_or(Json::Null))
        }
        "glaze_validate_plugin" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            match validate_plugin_file(&path) {
                Ok(spec) => Ok(json!({
                    "path": path.display().to_string(),
                    "valid": true,
                    "plugin_id": spec.id,
                    "name": spec.name,
                    "description": spec.description,
                    "nodes": spec.nodes.iter().map(|n| json!({"id": n.id, "display_name": n.display_name, "category": n.category, "param_count": n.params.len()})).collect::<Vec<_>>()
                })),
                Err(err) => Ok(json!({
                    "path": path.display().to_string(),
                    "valid": false,
                    "errors": [err]
                })),
            }
        }
        "glaze_create_group" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let name = arg_str(args, "name")?;
            let select: Vec<String> = match args.get("select") {
                Some(Json::Array(arr)) => arr
                    .iter()
                    .map(|v| {
                        v.as_str().map(|s| s.to_string()).ok_or_else(|| {
                            GlazeError::usage("argument 'select' must be an array of node ids")
                        })
                    })
                    .collect::<Result<Vec<_>>>()?,
                Some(Json::String(s)) => s
                    .split(',')
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty())
                    .collect(),
                _ => {
                    return Err(GlazeError::usage(
                        "argument 'select' must be an array of node ids",
                    ))
                }
            };
            let mut project = load_validated(&path)?;
            let created = create_group(&mut project, &select, name)?;
            let dest = match opt_str(args, "out_path") {
                Some(p) => PathBuf::from(p),
                None => path.clone(),
            };
            if dest != path && dest.exists() && !opt_bool(args, "overwrite", false)? {
                return Err(GlazeError::io(format!(
                    "'{}' already exists; pass overwrite=true to replace it",
                    dest.display()
                )));
            }
            save_project(&dest, &project)?;
            let def = project
                .groups
                .iter()
                .find(|g| g.id == created.group_id)
                .unwrap();
            let mut out = edit_result(&project);
            out["group_id"] = json!(created.group_id);
            out["node_id"] = json!(created.node_id);
            out["name"] = json!(def.name);
            out["inputs"] = serde_json::to_value(&def.inputs).unwrap_or(Json::Null);
            out["outputs"] = serde_json::to_value(&def.outputs).unwrap_or(Json::Null);
            out["group_count"] = json!(project.groups.len());
            out["path"] = json!(dest.display().to_string());
            Ok(out)
        }
        "glaze_expand_group" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let project = load_validated(&path)?;
            let out_path = opt_str(args, "out_path").map(PathBuf::from);
            if let Some(p) = &out_path {
                if *p != path && p.exists() && !opt_bool(args, "overwrite", false)? {
                    return Err(GlazeError::io(format!(
                        "'{}' already exists; pass overwrite=true to replace it",
                        p.display()
                    )));
                }
            }
            if let Some(node) = opt_str(args, "node") {
                let mut edited = project.clone();
                let group_instances = edited
                    .nodes
                    .iter()
                    .filter(|n| n.node_type == GROUP_NODE_TYPE)
                    .count();
                let added = ungroup(&mut edited, node)?;
                let dest = out_path.unwrap_or_else(|| path.clone());
                save_project(&dest, &edited)?;
                let mut out = edit_result(&edited);
                out["ungrouped"] = json!(node);
                out["added_node_ids"] = json!(added);
                out["group_instances_before"] = json!(group_instances);
                out["group_count"] = json!(edited.groups.len());
                out["path"] = json!(dest.display().to_string());
                return Ok(out);
            }
            let group_instances = project
                .nodes
                .iter()
                .filter(|n| n.node_type == GROUP_NODE_TYPE)
                .count();
            let flat = expand_groups(&project)?;
            let node_ids: Vec<&str> = flat.nodes.iter().map(|n| n.id.as_str()).collect();
            let saved = if let Some(dest) = &out_path {
                save_project(dest, &flat)?;
                true
            } else {
                false
            };
            Ok(json!({
                "path": path.display().to_string(),
                "out_path": out_path.as_ref().map(|p| p.display().to_string()),
                "saved": saved,
                "group_instances": group_instances,
                "group_definition_count": project.groups.len(),
                "node_count": flat.nodes.len(),
                "connection_count": flat.connections.len(),
                "node_ids": node_ids,
                "nodes": flat.nodes.iter().map(|n| json!({"id": n.id, "type": n.node_type})).collect::<Vec<_>>(),
                "connections": flat.connections
            }))
        }
        "glaze_flatten_group" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let project = load_validated(&path)?;
            let out_path = opt_str(args, "out_path").map(PathBuf::from);
            if let Some(p) = &out_path {
                if *p != path && p.exists() && !opt_bool(args, "overwrite", false)? {
                    return Err(GlazeError::io(format!(
                        "'{}' already exists; pass overwrite=true to replace it",
                        p.display()
                    )));
                }
            }
            let mut edited = project.clone();
            let targets: Vec<String> = match opt_str(args, "node") {
                Some(node) => vec![node.to_string()],
                None => edited
                    .nodes
                    .iter()
                    .filter(|n| n.node_type == GROUP_NODE_TYPE)
                    .map(|n| n.id.clone())
                    .collect(),
            };
            if targets.is_empty() {
                return Err(GlazeError::usage(
                    "no group instances to flatten; pass node or use a project with groups",
                ));
            }
            let groups_before = project.groups.len();
            let mut flattened = Vec::new();
            for id in &targets {
                let plain = glaze_core::groups::flatten_group(&mut edited, id)?;
                flattened.push(json!({"group_node": id, "plain_nodes": plain}));
            }
            let dest = out_path.unwrap_or_else(|| path.clone());
            save_project(&dest, &edited)?;
            let mut out = edit_result(&edited);
            out["flattened"] = json!(flattened);
            out["group_definitions_before"] = json!(groups_before);
            out["group_definitions_after"] = json!(edited.groups.len());
            out["path"] = json!(dest.display().to_string());
            Ok(out)
        }
        "glaze_eval_incremental" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let project = load_validated(&path)?;
            let size = opt_size(args, "size")?;
            let passes = opt_u64(args, "passes")?.unwrap_or(2).clamp(1, 20);
            let mut inc = glaze_core::eval::IncrementalEvaluator::new();
            let mut rows = Vec::new();
            let mut last_memory = None;
            for pass in 0..passes {
                let started = std::time::Instant::now();
                let ev = inc.evaluate(&project, size)?;
                let stats = inc.stats();
                last_memory = Some(ev.memory.clone());
                rows.push(json!({
                    "pass": pass,
                    "evaluated_nodes": stats.evaluated,
                    "cached_nodes": stats.cached,
                    "total_nodes": stats.total,
                    "threads_used": ev.memory.threads_used,
                    "cache_hits": stats.cache_hits,
                    "cache_misses": stats.cache_misses,
                    "cache_hit_ms": stats.cache_hit_ms,
                    "cache_store_ms": stats.cache_store_ms,
                    "ms": (started.elapsed().as_secs_f64() * 1000.0 * 1000.0).round() / 1000.0,
                    "resolution": ev.resolution
                }));
            }
            Ok(json!({
                "path": path.display().to_string(),
                "project": project.name,
                "threads_used": glaze_core::eval::default_eval_threads(),
                "passes": rows,
                "memory": last_memory,
                "cache_entries": inc.cached_entries()
            }))
        }
        "glaze_profile_graph" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let project = load_validated(&path)?;
            let size = opt_size(args, "size")?;
            let top = opt_u64(args, "top")?.unwrap_or(8).clamp(1, 100) as usize;
            let (_ev, mut report) =
                glaze_core::profile::profile_project_with_evaluation_and_threads(
                    &project,
                    size,
                    top,
                    glaze_core::eval::default_eval_threads(),
                )?;
            let selected: Vec<String> = match opt_str(args, "map") {
                Some(list) => {
                    let mut out = Vec::new();
                    for part in list.split(',') {
                        let key = part.trim();
                        if !key.is_empty() && !out.iter().any(|k: &String| k == key) {
                            out.push(key.to_string());
                        }
                    }
                    out
                }
                None => glaze_core::MAP_KEYS.iter().map(|s| s.to_string()).collect(),
            };
            glaze_core::profile::select_map_hashes(&mut report, &selected)?;
            let mut value = serde_json::to_value(&report)
                .map_err(|e| GlazeError::io(format!("cannot serialize profile report: {e}")))?;
            value["path"] = json!(path.display().to_string());
            Ok(value)
        }
        "glaze_list_reuse_presets" => {
            let dir = reuse_dir_from_args(args);
            let presets = glaze_core::reuse::list_presets(&dir)?;
            Ok(json!({
                "dir": dir.display().to_string(),
                "count": presets.len(),
                "presets": presets
            }))
        }
        "glaze_save_reuse_preset" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let project = load_validated(&path)?;
            let name = arg_str(args, "name")?.to_string();
            let description = opt_str(args, "description").unwrap_or("").to_string();
            let mut nodes: Vec<String> = Vec::new();
            if let Some(node) = opt_str(args, "node") {
                for part in node.split(',') {
                    let trimmed = part.trim();
                    if !trimmed.is_empty() {
                        nodes.push(trimmed.to_string());
                    }
                }
            }
            if let Some(arr) = args.get("nodes").and_then(|v| v.as_array()) {
                for v in arr {
                    if let Some(s) = v.as_str() {
                        nodes.push(s.to_string());
                    }
                }
            }
            if nodes.is_empty() {
                return Err(GlazeError::usage("give node or nodes to save as a preset"));
            }
            let kind_text = opt_str(args, "kind").unwrap_or("auto").to_ascii_lowercase();
            let is_material = nodes.len() == 1
                && project
                    .node(&nodes[0])
                    .map(|n| n.node_type == "material")
                    .unwrap_or(false);
            let kind = match kind_text.as_str() {
                "auto" => {
                    if is_material {
                        glaze_core::reuse::PresetKind::Material
                    } else {
                        glaze_core::reuse::PresetKind::Graph
                    }
                }
                _ => glaze_core::reuse::PresetKind::parse(&kind_text)?,
            };
            let preset = match kind {
                glaze_core::reuse::PresetKind::Material => {
                    if nodes.len() != 1 {
                        return Err(GlazeError::usage(
                            "a material preset takes exactly one material node",
                        ));
                    }
                    glaze_core::reuse::extract_material_preset(
                        &project,
                        &nodes[0],
                        &name,
                        &description,
                    )?
                }
                glaze_core::reuse::PresetKind::Graph => {
                    glaze_core::reuse::extract_graph_preset(&project, &nodes, &name, &description)?
                }
            };
            let dir = reuse_dir_from_args(args);
            let stored = glaze_core::reuse::save_preset(&dir, &preset)?;
            let extra = match opt_str(args, "out") {
                Some(out) => {
                    let out_path = PathBuf::from(out);
                    if let Some(parent) = out_path.parent() {
                        if !parent.as_os_str().is_empty() {
                            std::fs::create_dir_all(parent).map_err(|e| {
                                GlazeError::io(format!("cannot create '{}': {e}", parent.display()))
                            })?;
                        }
                    }
                    glaze_core::batch::write_text_atomic(
                        &out_path,
                        &glaze_core::reuse::preset_to_json(&preset)?,
                    )?;
                    Some(out_path.display().to_string())
                }
                None => None,
            };
            Ok(json!({
                "stored": stored.display().to_string(),
                "out": extra,
                "dir": dir.display().to_string(),
                "preset": glaze_core::reuse::summary_of(&preset),
                "nodes": preset.nodes.iter().map(|n| n.id.clone()).collect::<Vec<_>>(),
                "connections": preset.connections.len()
            }))
        }
        "glaze_apply_reuse_preset" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let name = arg_str(args, "name")?;
            let replace = opt_bool(args, "replace", true)?;
            let dir = reuse_dir_from_args(args);
            let (_, preset) = glaze_core::reuse::find_preset(&dir, name)?;
            let mut project = load_validated(&path)?;
            let report = glaze_core::reuse::apply_preset(&mut project, &preset, replace)?;
            let target = match opt_str(args, "out") {
                Some(out) => PathBuf::from(out),
                None => path.clone(),
            };
            save_project(&target, &project)?;
            Ok(json!({
                "out": target.display().to_string(),
                "report": report
            }))
        }
        "glaze_export_reuse_preset" => {
            let name = arg_str(args, "name")?;
            let out = PathBuf::from(arg_str(args, "out")?);
            let dir = reuse_dir_from_args(args);
            let written = glaze_core::reuse::export_preset_file(&dir, name, &out)?;
            Ok(json!({"out": written.display().to_string()}))
        }
        "glaze_import_reuse_preset" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let dir = reuse_dir_from_args(args);
            let stored = glaze_core::reuse::import_preset(&dir, &path)?;
            Ok(json!({
                "stored": stored.display().to_string(),
                "dir": dir.display().to_string()
            }))
        }
        "glaze_remove_reuse_preset" => {
            let name = arg_str(args, "name")?;
            let dir = reuse_dir_from_args(args);
            let removed = glaze_core::reuse::remove_preset(&dir, name)?;
            Ok(json!({"removed": removed.display().to_string()}))
        }
        "glaze_list_packs" => {
            let dir = library_dir_from_args(args);
            let packs = glaze_core::packs::list_packs(&dir)?;
            Ok(json!({
                "library_dir": dir.display().to_string(),
                "count": packs.len(),
                "packs": packs
            }))
        }
        "glaze_install_pack" => {
            let dir = library_dir_from_args(args);
            let pack = match opt_str(args, "path") {
                Some(path) => glaze_core::packs::install_pack(Path::new(path), &dir)?,
                None => glaze_core::packs::install_bundled_pack(&dir)?,
            };
            glaze_core::plugins::reload_active_plugins_for_library(&dir);
            Ok(json!({
                "installed": true,
                "library_dir": dir.display().to_string(),
                "pack": pack
            }))
        }
        "glaze_enable_pack" | "glaze_disable_pack" => {
            let dir = library_dir_from_args(args);
            let id = arg_str(args, "id")?;
            let enabled = name == "glaze_enable_pack";
            let pack = glaze_core::packs::set_pack_enabled(&dir, id, enabled)?;
            glaze_core::plugins::reload_active_plugins_for_library(&dir);
            Ok(json!({
                "enabled": enabled,
                "pack": pack,
                "library_dir": dir.display().to_string()
            }))
        }
        "glaze_verify_pack" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let report = glaze_core::packs::verify_pack_folder(&path)?;
            Ok(serde_json::to_value(report).unwrap_or(Json::Null))
        }
        "glaze_export_pack" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let project = load_validated(&path)?;
            let out_dir = PathBuf::from(arg_str(args, "out_dir")?);
            let id = match opt_str(args, "id") {
                Some(v) => v.to_string(),
                None => {
                    let stem = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("pack")
                        .to_ascii_lowercase();
                    let mut clean: String = stem
                        .chars()
                        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                        .collect();
                    while clean.starts_with('_') {
                        clean.remove(0);
                    }
                    if clean.is_empty() {
                        "pack".to_string()
                    } else {
                        clean
                    }
                }
            };
            let name = opt_str(args, "name")
                .map(|s| s.to_string())
                .unwrap_or_else(|| project.name.clone());
            let description = opt_str(args, "description").unwrap_or("");
            let thumb = opt_str(args, "thumbnail").map(PathBuf::from);
            let pack = glaze_core::packs::export_pack_from_project(
                &project,
                &out_dir,
                &id,
                &name,
                description,
                opt_str(args, "group"),
                thumb.as_deref(),
            )?;
            Ok(json!({
                "exported": true,
                "path": out_dir.display().to_string(),
                "pack": pack
            }))
        }
        "glaze_insert_group_preset" => {
            let dir = library_dir_from_args(args);
            let pack = glaze_core::packs::find_pack(&dir, arg_str(args, "pack")?)?;
            let path = PathBuf::from(arg_str(args, "path")?);
            let out_path = opt_str(args, "out_path").map(PathBuf::from);
            if let Some(p) = &out_path {
                if *p != path && p.exists() && !opt_bool(args, "overwrite", false)? {
                    return Err(GlazeError::io(format!(
                        "'{}' already exists; pass overwrite=true to replace it",
                        p.display()
                    )));
                }
            }
            let mut project = load_validated(&path)?;
            let position = match (
                args.get("x").and_then(|v| v.as_f64()),
                args.get("y").and_then(|v| v.as_f64()),
            ) {
                (Some(x), Some(y)) => Some([x as f32, y as f32]),
                _ => None,
            };
            let (group_id, node_id) = glaze_core::packs::insert_group_preset(
                &mut project,
                &pack,
                arg_str(args, "preset")?,
                position,
            )?;
            let dest = out_path.unwrap_or_else(|| path.clone());
            save_project(&dest, &project)?;
            let mut out = edit_result(&project);
            out["pack"] = json!(pack.id);
            out["group_id"] = json!(group_id);
            out["node_id"] = json!(node_id);
            out["path"] = json!(dest.display().to_string());
            Ok(out)
        }
        "glaze_remove_pack" => {
            let dir = library_dir_from_args(args);
            let removed = glaze_core::packs::remove_pack(&dir, arg_str(args, "id")?)?;
            glaze_core::plugins::reload_active_plugins_for_library(&dir);
            Ok(
                json!({"removed": true, "pack": removed.id, "library_dir": dir.display().to_string()}),
            )
        }
        "glaze_edit_group" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let group = arg_str(args, "group")?.to_string();
            let action = arg_str(args, "action")?;
            let out_path = opt_str(args, "out_path").map(PathBuf::from);
            if let Some(p) = &out_path {
                if *p != path && p.exists() && !opt_bool(args, "overwrite", false)? {
                    return Err(GlazeError::io(format!(
                        "'{}' already exists; pass overwrite=true to replace it",
                        p.display()
                    )));
                }
            }
            let mut project = load_validated(&path)?;
            let detail: Json;
            match action {
                "rename" => {
                    let name = arg_str(args, "name")?;
                    glaze_core::groups::rename_group(
                        &mut project,
                        &group,
                        name,
                        opt_str(args, "description"),
                    )?;
                    detail = json!({"name": name});
                }
                "expose" => {
                    let is_input = !opt_bool(args, "output", false)?;
                    let exposed = glaze_core::groups::expose_port(
                        &mut project,
                        &group,
                        is_input,
                        arg_str(args, "node")?,
                        arg_str(args, "port")?,
                        opt_str(args, "exposed_name"),
                    )?;
                    detail = json!({"exposed_as": exposed, "input": is_input});
                }
                "unexpose" => {
                    let is_input = !opt_bool(args, "output", false)?;
                    glaze_core::groups::unexpose_port(
                        &mut project,
                        &group,
                        is_input,
                        arg_str(args, "exposed_name")?,
                    )?;
                    detail = json!({"input": is_input});
                }
                "reorder" => {
                    let is_input = !opt_bool(args, "output", false)?;
                    let index = opt_u64(args, "index")?.ok_or_else(|| {
                        GlazeError::usage("missing required integer argument 'index'")
                    })? as usize;
                    glaze_core::groups::reorder_exposed_ports(
                        &mut project,
                        &group,
                        is_input,
                        arg_str(args, "exposed_name")?,
                        index,
                    )?;
                    detail = json!({"input": is_input, "index": index});
                }
                "dissolve" => {
                    let ids = glaze_core::groups::dissolve_group(&mut project, &group)?;
                    detail = json!({"plain_nodes": ids});
                }
                other => {
                    return Err(GlazeError::usage(format!(
                    "unknown action '{other}'; use rename, expose, unexpose, reorder or dissolve"
                )))
                }
            }
            let dest = out_path.unwrap_or_else(|| path.clone());
            save_project(&dest, &project)?;
            let def = project.groups.iter().find(|g| g.id == group);
            let mut out = edit_result(&project);
            out["action"] = json!(action);
            out["group_id"] = json!(group);
            out["detail"] = detail;
            out["group"] = serde_json::to_value(def).unwrap_or(Json::Null);
            out["group_count"] = json!(project.groups.len());
            out["path"] = json!(dest.display().to_string());
            Ok(out)
        }
        "glaze_queue_run" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let resume = opt_bool(args, "resume", false)?;
            let state = opt_str(args, "state_path").map(PathBuf::from);
            let log_dir = opt_str(args, "log_dir").map(PathBuf::from);
            glaze_core::queue::set_queue_log_dir_override(log_dir.clone());
            let security = glaze_core::queue_dist::QueueSecurity {
                secret: opt_str(args, "secret").map(str::to_string),
                auth_token: opt_str(args, "auth_token").map(str::to_string),
                tls_cert: opt_str(args, "tls_cert").map(PathBuf::from),
                tls_key: opt_str(args, "tls_key").map(PathBuf::from),
                tls_ca: opt_str(args, "tls_ca").map(PathBuf::from),
                tls_server_name: opt_str(args, "tls_server_name").map(str::to_string),
                retry_attempts: opt_u64(args, "retry_attempts")?
                    .map(|v| v as u32)
                    .unwrap_or(5),
                retry_base_ms: opt_u64(args, "retry_base_ms")?.unwrap_or(100),
            };
            let prev_stale = if let Some(ms) = opt_u64(args, "stale_timeout_ms")? {
                let prev = std::env::var("GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS").ok();
                std::env::set_var("GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS", ms.to_string());
                Some(prev)
            } else {
                None
            };
            let run_result = match opt_u64(args, "workers")? {
                Some(n) => glaze_core::queue_dist::run_queue_distributed_local_with_security(
                    &path,
                    state.as_deref(),
                    resume,
                    None,
                    None,
                    n as usize,
                    &security,
                ),
                None => glaze_core::queue::run_queue_file_with_options(
                    &path,
                    state.as_deref(),
                    resume,
                    None,
                    None,
                    &glaze_core::queue::QueueRunOptions {
                        log_dir: log_dir.clone(),
                    },
                ),
            };
            if let Some(prev) = prev_stale {
                match prev {
                    Some(v) => std::env::set_var("GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS", v),
                    None => std::env::remove_var("GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS"),
                }
            }
            let summary = run_result?;
            let mut value = serde_json::to_value(&summary).unwrap_or(Json::Null);
            if let Some(obj) = value.as_object_mut() {
                obj.insert("exit_code".to_string(), json!(summary.exit_code()));
            }
            Ok(value)
        }
        "glaze_bake_texture_set" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let out_dir = PathBuf::from(arg_str(args, "out_dir")?);
            let size = match opt_u64(args, "size")? {
                Some(v) if glaze_core::bake::BAKE_SIZES.contains(&(v as usize)) => Some(v as usize),
                Some(v) => {
                    return Err(GlazeError::usage(format!(
                        "bake size {v} is not supported: use 256, 512, 1024 or 2048"
                    )))
                }
                None => None,
            };
            let request = glaze_core::bake::BakeRequest::resolve(
                opt_str(args, "preset"),
                size,
                opt_str(args, "format"),
                opt_str(args, "normal_convention"),
            )?;
            let project = load_validated(&path)?;
            let report = glaze_core::bake::bake_project(&project, &out_dir, &request)?;
            Ok(json!({
                "path": path.display().to_string(),
                "out_dir": out_dir.display().to_string(),
                "report": report
            }))
        }
        "glaze_queue_drain" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let state = opt_str(args, "state_path").map(PathBuf::from);
            glaze_core::queue::set_queue_log_dir_override(
                opt_str(args, "log_dir").map(PathBuf::from),
            );
            let prev_stale = if let Some(ms) = opt_u64(args, "stale_timeout_ms")? {
                let prev = std::env::var("GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS").ok();
                std::env::set_var("GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS", ms.to_string());
                Some(prev)
            } else {
                None
            };
            let drain_security = glaze_core::queue_dist::QueueSecurity {
                secret: opt_str(args, "secret").map(str::to_string),
                auth_token: opt_str(args, "auth_token").map(str::to_string),
                tls_cert: opt_str(args, "tls_cert").map(PathBuf::from),
                tls_key: opt_str(args, "tls_key").map(PathBuf::from),
                tls_ca: opt_str(args, "tls_ca").map(PathBuf::from),
                tls_server_name: opt_str(args, "tls_server_name").map(str::to_string),
                ..glaze_core::queue_dist::QueueSecurity::default()
            };
            let run_result = match opt_u64(args, "workers")? {
                Some(n) => glaze_core::queue_dist::drain_queue_distributed_local(
                    &path,
                    state.as_deref(),
                    None,
                    n as usize,
                    &drain_security,
                ),
                None => glaze_core::queue::drain_queue_file(&path, state.as_deref(), None),
            };
            if let Some(prev) = prev_stale {
                match prev {
                    Some(v) => std::env::set_var("GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS", v),
                    None => std::env::remove_var("GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS"),
                }
            }
            let summary = run_result?;
            let mut value = serde_json::to_value(&summary).unwrap_or(Json::Null);
            if let Some(obj) = value.as_object_mut() {
                obj.insert("exit_code".to_string(), json!(summary.exit_code()));
                obj.insert("drained".to_string(), json!(true));
                obj.insert("workers_stopped".to_string(), json!(summary.workers.len()));
            }
            Ok(value)
        }
        "glaze_set_image_path" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let node_id = arg_str(args, "node")?.to_string();
            let image_path = arg_str(args, "image_path")?.to_string();
            let out_path = opt_str(args, "out_path").map(PathBuf::from);
            if let Some(p) = &out_path {
                if *p != path && p.exists() && !opt_bool(args, "overwrite", false)? {
                    return Err(GlazeError::io(format!(
                        "'{}' already exists; pass overwrite=true to replace it",
                        p.display()
                    )));
                }
            }
            let mut project = load_validated(&path)?;
            let node = project
                .nodes
                .iter_mut()
                .find(|n| n.id == node_id)
                .ok_or_else(|| GlazeError::not_found(format!("node '{node_id}' does not exist")))?;
            if node.node_type != "image" {
                return Err(GlazeError::usage(format!(
                    "node '{node_id}' is a {} node; glaze_set_image_path needs an image node",
                    node.node_type
                )));
            }
            node.params
                .insert("path".to_string(), Json::from(image_path.clone()));
            if let Some(cs) = opt_str(args, "color_space") {
                if cs != "srgb" && cs != "linear" {
                    return Err(GlazeError::usage(format!(
                        "color_space must be srgb or linear, got '{cs}'"
                    )));
                }
                node.params
                    .insert("color_space".to_string(), Json::from(cs.to_string()));
            }
            if let Some(wrap) = opt_str(args, "wrap") {
                if wrap != "tile" && wrap != "clamp" {
                    return Err(GlazeError::usage(format!(
                        "wrap must be tile or clamp, got '{wrap}'"
                    )));
                }
                node.params
                    .insert("wrap".to_string(), Json::from(wrap.to_string()));
            }
            project.validate_strict()?;
            let dest = out_path.unwrap_or_else(|| path.clone());
            save_project(&dest, &project)?;
            let node = project.node(&node_id).unwrap();
            Ok(json!({
                "path": dest.display().to_string(),
                "node": node_id,
                "image_path": image_path,
                "cleared": image_path.trim().is_empty(),
                "color_space": node.params.get("color_space").and_then(|v| v.as_str()).unwrap_or("srgb"),
                "wrap": node.params.get("wrap").and_then(|v| v.as_str()).unwrap_or("tile")
            }))
        }
        "glaze_render_channel_pack" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let out = PathBuf::from(arg_str(args, "out")?);
            let size = opt_size(args, "size")?;
            let project = load_validated(&path)?;
            let base = project
                .channel_pack
                .clone()
                .unwrap_or_else(glaze_core::channel_pack::ChannelPack::default);
            let mut channels = [base.r.clone(), base.g.clone(), base.b.clone(), base.a.clone()];
            let mut any = false;
            for (i, key) in ["r", "g", "b", "a"].iter().enumerate() {
                if let Some(s) = opt_str(args, key) {
                    channels[i].source = s.to_string();
                    any = true;
                }
                let inv_key = format!("invert_{key}");
                if opt_bool(args, &inv_key, false)? {
                    channels[i].invert = true;
                    any = true;
                }
            }
            let bit_depth = match opt_u64(args, "bit_depth")? {
                Some(8) => Some(8u8),
                Some(16) => Some(16u8),
                Some(v) => {
                    return Err(GlazeError::usage(format!(
                        "bit_depth must be 8 or 16, got {v}"
                    )))
                }
                None => None,
            };
            let result = glaze_core::channel_pack::render_channel_pack_with_overrides(
                &project,
                size,
                if any { Some(channels) } else { None },
                bit_depth,
            )?;
            export::write_bytes(&out, &result.png)?;
            Ok(json!({
                "path": path.display().to_string(),
                "out": out.display().to_string(),
                "resolution": result.resolution,
                "bit_depth": result.bit_depth,
                "bytes": result.png.len(),
                "fnv1a64": format!("{:016x}", export::fnv1a64(&result.png)),
                "channels": result.channels
            }))
        }
        "glaze_set_channel_pack" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let out_path = opt_str(args, "out_path").map(PathBuf::from);
            if let Some(p) = &out_path {
                if *p != path && p.exists() && !opt_bool(args, "overwrite", false)? {
                    return Err(GlazeError::io(format!(
                        "'{}' already exists; pass overwrite=true to replace it",
                        p.display()
                    )));
                }
            }
            let mut project = load_validated(&path)?;
            let mut pack = project
                .channel_pack
                .clone()
                .unwrap_or_else(glaze_core::channel_pack::ChannelPack::default);
            for (i, key) in ["r", "g", "b", "a"].iter().enumerate() {
                if let Some(s) = opt_str(args, key) {
                    pack.channel_mut(i).source = s.to_string();
                }
                let inv_key = format!("invert_{key}");
                if args.get(&inv_key).is_some() {
                    pack.channel_mut(i).invert = opt_bool(args, &inv_key, false)?;
                }
            }
            match opt_u64(args, "bit_depth")? {
                Some(8) => pack.bit_depth = 8,
                Some(16) => pack.bit_depth = 16,
                Some(v) => {
                    return Err(GlazeError::usage(format!(
                        "bit_depth must be 8 or 16, got {v}"
                    )))
                }
                None => {}
            }
            if args.get("enabled").is_some() {
                pack.enabled = opt_bool(args, "enabled", true)?;
            }
            project.channel_pack = Some(pack.clone());
            project.validate_strict()?;
            let dest = out_path.unwrap_or_else(|| path.clone());
            save_project(&dest, &project)?;
            Ok(json!({
                "path": dest.display().to_string(),
                "channel_pack": pack
            }))
        }
        "glaze_bake_mesh_uv" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let mesh_path = PathBuf::from(arg_str(args, "mesh")?);
            let out_dir = PathBuf::from(arg_str(args, "out_dir")?);
            let size = args.get("size").and_then(|v| v.as_u64()).unwrap_or(1024) as usize;
            let padding = args.get("padding").and_then(|v| v.as_u64()).unwrap_or(4) as u32;
            let cage_offset = args
                .get("cage_offset")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.05) as f32;
            let format = ImageFormat::parse(opt_str(args, "format").unwrap_or("png8"))?;
            if !matches!(
                format,
                ImageFormat::Png8 | ImageFormat::Png16 | ImageFormat::ExrHalf
            ) {
                return Err(GlazeError::usage(
                    "bake_mesh_uv format must be png8, png16 or exr-half",
                ));
            }
            let conv = convention(args)?;
            let request = glaze_core::mesh_uv_bake::MeshUvBakeRequest {
                size,
                padding,
                format,
                cage_offset,
            };
            request.validate()?;
            let project = load_validated(&path)?;
            let t0 = std::time::Instant::now();
            let ev = evaluate_auto(&project, Some(size))?;
            let eval_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let mut maps = ev.material;
            maps.normal = export::normal_for_convention(&maps, conv);
            let mesh = glaze_core::mesh_bake::load_obj(&mesh_path)?;
            let cage_path = opt_str(args, "cage").map(PathBuf::from);
            let cage = match &cage_path {
                Some(p) => Some(glaze_core::mesh_bake::load_obj(p)?),
                None => None,
            };
            let out = glaze_core::mesh_uv_bake::bake_mesh_uv_with_paths(
                &maps,
                &mesh,
                &mesh_path.display().to_string(),
                cage.as_ref(),
                cage_path.as_ref().map(|p| p.display().to_string()).as_deref(),
                &out_dir,
                &request,
            )?;
            Ok(json!({
                "path": path.display().to_string(),
                "mesh": mesh_path.display().to_string(),
                "out_dir": out_dir.display().to_string(),
                "eval_ms": eval_ms,
                "report": out.report
            }))
        }
        "glaze_bake_mesh_ao" => {
            let mesh_path = PathBuf::from(arg_str(args, "mesh")?);
            let out = PathBuf::from(arg_str(args, "out")?);
            let mesh = glaze_core::mesh_bake::load_obj(&mesh_path)?;
            let samples = args.get("samples").and_then(|v| v.as_u64()).unwrap_or(64) as u32;
            let distance = args.get("distance").and_then(|v| v.as_f64()).unwrap_or(0.5) as f32;
            let bias = args.get("bias").and_then(|v| v.as_f64()).unwrap_or(0.001) as f32;
            let size = args.get("size").and_then(|v| v.as_u64()).unwrap_or(512) as usize;
            let (image, stats) = glaze_core::mesh_bake::bake_mesh_ao_with_stats(
                &mesh, samples, distance, bias, size,
            )?;
            let bytes = export::encode_png(&image, 8, false)?;
            export::write_bytes(&out, &bytes)?;
            Ok(json!({
                "mesh": mesh_path.display().to_string(),
                "out": out.display().to_string(),
                "stats": stats,
                "bytes": bytes.len()
            }))
        }
        "glaze_filter_auto_levels"
        | "glaze_filter_histogram_scan"
        | "glaze_filter_distance"
        | "glaze_filter_flood_fill"
        | "glaze_filter_flood_fill_random_grayscale"
        | "glaze_filter_warp"
        | "glaze_filter_value_processor"
        | "glaze_filter_splatter_circular" => {
            let node_type = match name {
                "glaze_filter_auto_levels" => "auto_levels",
                "glaze_filter_histogram_scan" => "histogram_scan",
                "glaze_filter_distance" => "distance",
                "glaze_filter_flood_fill" => "flood_fill",
                "glaze_filter_flood_fill_random_grayscale" => "flood_fill_random_grayscale",
                "glaze_filter_warp" => "warp",
                "glaze_filter_value_processor" => "value_processor",
                _ => "splatter_circular",
            };
            filter_preview(args, node_type)
        }
        "glaze_cache" => {
            let action = opt_str(args, "action").unwrap_or("info").to_string();
            let project = opt_str(args, "project");
            match action.trim().to_ascii_lowercase().as_str() {
                "info" => {
                    let info = glaze_core::image_cache::image_cache_info()?;
                    let incremental = glaze_core::eval_cache::incremental_cache_info()?;
                    let mut merged = serde_json::to_value(&info).unwrap_or(Json::Null);
                    if let Some(obj) = merged.as_object_mut() {
                        obj.insert("image_decode".to_string(), serde_json::to_value(&info).unwrap_or(Json::Null));
                        obj.insert("incremental".to_string(), serde_json::to_value(&incremental).unwrap_or(Json::Null));
                    }
                    Ok(merged)
                }
                "list" => {
                    let info = glaze_core::eval_cache::incremental_cache_info()?;
                    Ok(serde_json::to_value(info).unwrap_or(Json::Null))
                }
                "prune" => {
                    let report = glaze_core::eval_cache::prune_incremental_cache(project)?;
                    Ok(serde_json::to_value(report).unwrap_or(Json::Null))
                }
                "clear" => {
                    if let Some(project) = project {
                        let cleared =
                            glaze_core::eval_cache::clear_project_incremental_cache(project)?;
                        return Ok(serde_json::to_value(cleared).unwrap_or(Json::Null));
                    }
                    let cleared = glaze_core::image_cache::clear_image_cache()?;
                    let info = glaze_core::image_cache::image_cache_info()?;
                    Ok(json!({"action": "clear", "cleared": cleared, "info": info}))
                }
                other => Err(GlazeError::usage(format!(
                    "unknown cache action '{other}': use 'info', 'list', 'prune' or 'clear'"
                ))),
            }
        }
        "glaze_cache_list" => {
            let info = glaze_core::eval_cache::incremental_cache_info()?;
            Ok(serde_json::to_value(info).unwrap_or(Json::Null))
        }
        "glaze_cache_prune" => {
            let project = opt_str(args, "project");
            let report = glaze_core::eval_cache::prune_incremental_cache(project)?;
            Ok(serde_json::to_value(report).unwrap_or(Json::Null))
        }
        "glaze_cache_clear" => {
            if let Some(project) = opt_str(args, "project") {
                let cleared = glaze_core::eval_cache::clear_project_incremental_cache(project)?;
                return Ok(serde_json::to_value(cleared).unwrap_or(Json::Null));
            }
            let image = glaze_core::image_cache::clear_image_cache()?;
            let incremental = glaze_core::eval_cache::clear_incremental_cache()?;
            Ok(json!({"image_decode": image, "incremental": incremental}))
        }
        "glaze_queue_status" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let state = opt_str(args, "state_path").map(PathBuf::from);
            let status = glaze_core::queue::queue_status(&path, state.as_deref())?;
            Ok(serde_json::to_value(&status).unwrap_or(Json::Null))
        }
        "glaze_apply_node_preset" => {
            let dir = library_dir_from_args(args);
            let pack = glaze_core::packs::find_pack(&dir, arg_str(args, "pack")?)?;
            let path = PathBuf::from(arg_str(args, "path")?);
            let node = arg_str(args, "node")?;
            let out_path = opt_str(args, "out_path").map(PathBuf::from);
            if let Some(p) = &out_path {
                if *p != path && p.exists() && !opt_bool(args, "overwrite", false)? {
                    return Err(GlazeError::io(format!(
                        "'{}' already exists; pass overwrite=true to replace it",
                        p.display()
                    )));
                }
            }
            let mut project = load_validated(&path)?;
            let preset = arg_str(args, "preset")?;
            glaze_core::packs::apply_node_preset(&mut project, &pack, preset, node)?;
            let dest = out_path.unwrap_or_else(|| path.clone());
            save_project(&dest, &project)?;
            let mut out = edit_result(&project);
            out["pack"] = json!(pack.id);
            out["preset"] = json!(preset);
            out["node"] = json!(node);
            out["path"] = json!(dest.display().to_string());
            Ok(out)
        }
        "glaze_pack_material" => {
            let dir = library_dir_from_args(args);
            let pack = glaze_core::packs::find_pack(&dir, arg_str(args, "pack")?)?;
            let material_id = arg_str(args, "material")?;
            let path = PathBuf::from(arg_str(args, "path")?);
            if path.exists() && !opt_bool(args, "overwrite", false)? {
                return Err(GlazeError::io(format!(
                    "'{}' already exists; pass overwrite=true to replace it",
                    path.display()
                )));
            }
            let project = glaze_core::packs::material_project(&pack, material_id)?;
            save_project(&path, &project)?;
            Ok(json!({
                "pack": pack.id,
                "material": material_id,
                "path": path.display().to_string(),
                "node_count": project.nodes.len(),
                "resolution": project.resolution
            }))
        }
        "glaze_list_presets" => {
            let presets: Vec<Json> = PRESETS
                .iter()
                .map(|p| {
                    let project = load_preset(p.id).expect("embedded preset parses");
                    json!({
                        "id": p.id,
                        "name": p.name,
                        "summary": p.summary,
                        "file": format!("examples/materials/{}", p.file),
                        "resolution": project.resolution,
                        "seed": project.seed,
                        "node_count": project.nodes.len(),
                        "connection_count": project.connections.len()
                    })
                })
                .collect();
            Ok(json!({"count": presets.len(), "presets": presets}))
        }
        "glaze_create_project" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let overwrite = opt_bool(args, "overwrite", false)?;
            if path.exists() && !overwrite {
                return Err(GlazeError::io(format!(
                    "'{}' already exists; pass overwrite=true to replace it",
                    path.display()
                )));
            }
            let resolution = match opt_u64(args, "resolution")? {
                Some(v) if (64..=4096).contains(&v) => v as u32,
                Some(v) => {
                    return Err(GlazeError::usage(format!(
                        "resolution = {v} is outside 64..=4096"
                    )))
                }
                None => 512,
            };
            let mut project = match opt_str(args, "preset") {
                Some(id) => load_preset(id).ok_or_else(|| {
                    GlazeError::not_found(format!(
                        "unknown preset '{id}'; valid presets: {}",
                        PRESETS.iter().map(|p| p.id).collect::<Vec<_>>().join(", ")
                    ))
                })?,
                None => starter_project(opt_str(args, "name").unwrap_or("Untitled"), resolution),
            };
            if let Some(name) = opt_str(args, "name") {
                project.name = name.to_string();
            }
            if let Some(seed) = opt_u64(args, "seed")? {
                project.seed = seed;
            }
            if args.get("resolution").is_some() || args.get("preset").is_none() {
                project.resolution = resolution;
            }
            project.validate_strict()?;
            save_project(&path, &project)?;
            let mut out = edit_result(&project);
            out["path"] = json!(path.display().to_string());
            out["name"] = json!(project.name);
            out["resolution"] = json!(project.resolution);
            Ok(out)
        }
        "glaze_read_project" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let project = load_project(&path)?;
            let errors = project.validate();
            let value = serde_json::to_value(&project)
                .map_err(|e| GlazeError::io(format!("cannot serialize project: {e}")))?;
            Ok(json!({
                "path": path.display().to_string(),
                "project": value,
                "valid": errors.is_empty(),
                "errors": err_summary(&errors)
            }))
        }
        "glaze_project_info" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let project = load_project(&path)?;
            Ok(summary_json(&path, &project))
        }
        "glaze_validate_project" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let project = load_project(&path)?;
            let errors = project.validate();
            Ok(json!({
                "path": path.display().to_string(),
                "valid": errors.is_empty(),
                "error_count": errors.len(),
                "errors": err_summary(&errors)
            }))
        }
        "glaze_add_node" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let mut project = load_project(&path)?;
            let id = arg_str(args, "id")?;
            let ty = arg_str(args, "type")?;
            let reg = active_registry();
            if NodeLookup::get(&reg, ty).is_none() {
                return Err(GlazeError::validation(format!("unknown node type '{ty}'")));
            }
            if project.node(id).is_some() {
                return Err(GlazeError::validation(format!(
                    "node '{id}' already exists"
                )));
            }
            let mut node = Node::new(id, ty);
            if let Some(label) = opt_str(args, "name") {
                node.name = Some(label.to_string());
            }
            if let Some(params) = args.get("params") {
                let Some(map) = params.as_object() else {
                    return Err(GlazeError::usage("argument 'params' must be an object"));
                };
                for (k, v) in map {
                    node.params.insert(k.clone(), v.clone());
                }
            }
            project.nodes.push(node);
            save_project(&path, &project)?;
            let mut out = edit_result(&project);
            out["id"] = json!(id);
            out["type"] = json!(ty);
            Ok(out)
        }
        "glaze_remove_node" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let mut project = load_project(&path)?;
            let id = arg_str(args, "id")?;
            if project.node(id).is_none() {
                return Err(GlazeError::not_found(format!("node '{id}' does not exist")));
            }
            project.nodes.retain(|n| n.id != id);
            project
                .connections
                .retain(|c| c.from_node != id && c.to_node != id);
            save_project(&path, &project)?;
            let mut out = edit_result(&project);
            out["removed"] = json!(id);
            Ok(out)
        }
        "glaze_set_param" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let mut project = load_project(&path)?;
            let node_id = arg_str(args, "node")?;
            let param = arg_str(args, "param")?;
            let value = args
                .get("value")
                .cloned()
                .ok_or_else(|| GlazeError::usage("missing required argument 'value'"))?;
            let node = project
                .node(node_id)
                .ok_or_else(|| GlazeError::not_found(format!("node '{node_id}' does not exist")))?;
            let reg = active_registry();
            let lookup = NodeLookup::get(&reg, &node.node_type).ok_or_else(|| {
                GlazeError::validation(format!("unknown node type '{}'", node.node_type))
            })?;
            if !lookup.params().iter().any(|p| p.name == param) {
                return Err(GlazeError::validation(format!(
                    "node type '{}' has no parameter '{param}'",
                    lookup.id()
                )));
            }
            if let Some(node) = project.nodes.iter_mut().find(|n| n.id == node_id) {
                node.params.insert(param.to_string(), value.clone());
            }
            project.validate_strict()?;
            save_project(&path, &project)?;
            let mut out = edit_result(&project);
            out["node"] = json!(node_id);
            out["param"] = json!(param);
            out["value"] = value;
            Ok(out)
        }
        "glaze_connect" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let mut project = load_project(&path)?;
            let from_node = arg_str(args, "from_node")?;
            let from_port = arg_str(args, "from_port")?;
            let to_node = arg_str(args, "to_node")?;
            let to_port = arg_str(args, "to_port")?;
            for (id, port, is_output) in [(from_node, from_port, true), (to_node, to_port, false)] {
                let node = project
                    .node(id)
                    .ok_or_else(|| GlazeError::not_found(format!("node '{id}' does not exist")))?;
                let reg = active_registry();
                let ports_ok = if is_output {
                    node_outputs(&project, node, &reg)
                } else {
                    node_inputs(&project, node, &reg)
                };
                let known = node.node_type == GROUP_NODE_TYPE
                    || NodeLookup::get(&reg, &node.node_type).is_some();
                if ports_ok.is_none() && !known {
                    return Err(GlazeError::validation(format!(
                        "unknown node type '{}'",
                        node.node_type
                    )));
                }
                let ok = ports_ok
                    .map(|ports| ports.iter().any(|p| p.name == port))
                    .unwrap_or(false);
                if !ok {
                    let valid_names: Vec<String> = if is_output {
                        node_outputs(&project, node, &reg)
                    } else {
                        node_inputs(&project, node, &reg)
                    }
                    .unwrap_or_default()
                    .into_iter()
                    .map(|p| p.name)
                    .collect();
                    return Err(GlazeError::validation(format!(
                        "node '{id}' ({}) has no {} port '{port}'. Available: {}",
                        node.node_type,
                        if is_output { "output" } else { "input" },
                        if valid_names.is_empty() {
                            "(none)".to_string()
                        } else {
                            valid_names.join(", ")
                        }
                    )));
                }
            }
            if project.connections.iter().any(|c| {
                c.from_node == from_node
                    && c.from_port == from_port
                    && c.to_node == to_node
                    && c.to_port == to_port
            }) {
                let mut out = edit_result(&project);
                out["replaced"] = json!(false);
                out["unchanged"] = json!(true);
                return Ok(out);
            }
            let replaced = project
                .connections
                .iter()
                .any(|c| c.to_node == to_node && c.to_port == to_port);
            project
                .connections
                .retain(|c| !(c.to_node == to_node && c.to_port == to_port));
            project.connect(from_node, from_port, to_node, to_port);
            project.validate_strict()?;
            save_project(&path, &project)?;
            let mut out = edit_result(&project);
            out["replaced"] = json!(replaced);
            Ok(out)
        }
        "glaze_disconnect" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let mut project = load_project(&path)?;
            let to_node = arg_str(args, "to_node")?;
            let to_port = arg_str(args, "to_port")?;
            let before = project.connections.len();
            project
                .connections
                .retain(|c| !(c.to_node == to_node && c.to_port == to_port));
            let removed = before != project.connections.len();
            save_project(&path, &project)?;
            let mut out = edit_result(&project);
            out["removed"] = json!(removed);
            Ok(out)
        }
        "glaze_update_project" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let mut project = load_project(&path)?;
            if let Some(name) = opt_str(args, "name") {
                project.name = name.to_string();
            }
            if let Some(desc) = opt_str(args, "description") {
                project.description = desc.to_string();
            }
            if let Some(res) = opt_u64(args, "resolution")? {
                if !(64..=4096).contains(&res) {
                    return Err(GlazeError::usage(format!(
                        "resolution = {res} is outside 64..=4096"
                    )));
                }
                project.resolution = res as u32;
            }
            if let Some(seed) = opt_u64(args, "seed")? {
                project.seed = seed;
            }
            project.validate_strict()?;
            save_project(&path, &project)?;
            let mut out = edit_result(&project);
            out["name"] = json!(project.name);
            out["resolution"] = json!(project.resolution);
            out["seed"] = json!(project.seed);
            Ok(out)
        }
        "glaze_list_layers" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let project = load_project(&path)?;
            let errors = project.validate();
            Ok(json!({
                "path": path.display().to_string(),
                "base_material": project.base_material_node().map(|n| n.id.clone()),
                "count": project.layers.len(),
                "layers": project.layers,
                "valid": errors.is_empty(),
                "errors": err_summary(&errors)
            }))
        }
        "glaze_add_layer" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let mut project = load_project(&path)?;
            let id = arg_str(args, "id")?;
            let name = opt_str(args, "name").unwrap_or(id);
            let mode = opt_str(args, "mode").unwrap_or("normal");
            let opacity = match args.get("opacity") {
                None | Some(Json::Null) => 1.0,
                Some(v) => v
                    .as_f64()
                    .ok_or_else(|| GlazeError::usage("argument 'opacity' must be a number"))?
                    as f32,
            };
            let mask = match opt_str(args, "mask") {
                None => None,
                Some(t) if t.eq_ignore_ascii_case("none") => None,
                Some(t) => Some(layers::parse_mask(t)?),
            };
            let layer = match opt_str(args, "material") {
                Some(mat) => layers::add_layer(&mut project, id, name, mat, mode, opacity, mask)?,
                None => layers::add_starter_layer(&mut project, id, name, mode, opacity, mask)?,
            };
            project.validate_strict()?;
            save_project(&path, &project)?;
            let mut out = edit_result(&project);
            out["layer"] = json!(layer);
            Ok(out)
        }
        "glaze_remove_layer" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let mut project = load_project(&path)?;
            let id = arg_str(args, "id")?;
            let removed = layers::remove_layer(&mut project, id)?;
            project.validate_strict()?;
            save_project(&path, &project)?;
            let mut out = edit_result(&project);
            out["removed"] = json!(removed.id);
            Ok(out)
        }
        "glaze_reorder_layer" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let mut project = load_project(&path)?;
            let id = arg_str(args, "id")?;
            let index = opt_u64(args, "index")?
                .ok_or_else(|| GlazeError::usage("missing required integer argument 'index'"))?
                as usize;
            layers::reorder_layer(&mut project, id, index)?;
            project.validate_strict()?;
            save_project(&path, &project)?;
            let mut out = edit_result(&project);
            out["stack"] = json!(project
                .layers
                .iter()
                .map(|l| l.id.clone())
                .collect::<Vec<_>>());
            Ok(out)
        }
        "glaze_set_layer" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let mut project = load_project(&path)?;
            let id = arg_str(args, "id")?;
            let mask = match opt_str(args, "mask") {
                None => None,
                Some(t) if t.eq_ignore_ascii_case("none") => Some(None),
                Some(t) => Some(Some(layers::parse_mask(t)?)),
            };
            let opacity = match args.get("opacity") {
                None | Some(Json::Null) => None,
                Some(v) => Some(
                    v.as_f64()
                        .ok_or_else(|| GlazeError::usage("argument 'opacity' must be a number"))?
                        as f32,
                ),
            };
            let patch = LayerPatch {
                name: opt_str(args, "name").map(|s| s.to_string()),
                mode: opt_str(args, "mode").map(|s| s.to_string()),
                opacity,
                mask,
                muted: if args.get("muted").is_some_and(|v| !v.is_null()) {
                    Some(opt_bool(args, "muted", false)?)
                } else {
                    None
                },
                solo: if args.get("solo").is_some_and(|v| !v.is_null()) {
                    Some(opt_bool(args, "solo", false)?)
                } else {
                    None
                },
            };
            let layer = layers::set_layer(&mut project, id, patch)?;
            project.validate_strict()?;
            save_project(&path, &project)?;
            let mut out = edit_result(&project);
            out["layer"] = json!(layer);
            Ok(out)
        }
        "glaze_render" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let out_path = PathBuf::from(arg_str(args, "out")?);
            let map = opt_str(args, "map").unwrap_or("basecolor");
            let tiled = opt_bool(args, "tiled", false)?;
            let depth = bit_depth(args)?;
            let conv = convention(args)?;
            if ![
                "basecolor",
                "height",
                "normal",
                "roughness",
                "metallic",
                "ao",
                "orm",
            ]
            .contains(&map)
            {
                return Err(GlazeError::usage(format!("unknown map '{map}'")));
            }
            let project = load_validated(&path)?;
            let device = eval_device_arg(args)?;
            let out = glaze_render::evaluate_project(&project, opt_size(args, "size")?, device)?;
            let backend = out.backend;
            let res = out.evaluation.resolution;
            let maps = out.evaluation.material;
            let normal;
            let image = if map == "normal" {
                normal = export::normal_for_convention(&maps, conv);
                &normal
            } else {
                maps.map(map).expect("map key checked")
            };
            let image = if tiled { image.tiled(2) } else { image.clone() };
            let force_rgb8 = map == "basecolor" || tiled;
            let bytes = export::encode_png(
                &image,
                if map == "basecolor" { 8 } else { depth },
                force_rgb8,
            )?;
            export::write_bytes(&out_path, &bytes)?;
            Ok(json!({
                "path": out_path.display().to_string(),
                "map": map,
                "width": image.width,
                "height": image.height,
                "tiled": tiled,
                "bit_depth": if map == "basecolor" { 8 } else { depth },
                "normal_convention": conv.as_str(),
                "map_resolution": res,
                "bytes": bytes.len(),
                "device": backend.to_json()
            }))
        }
        "glaze_eval_device" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let project = load_validated(&path)?;
            let device = eval_device_arg(args)?;
            let out = glaze_render::evaluate_project(&project, opt_size(args, "size")?, device)?;
            Ok(json!({
                "path": path.display().to_string(),
                "project": project.name,
                "resolution": out.evaluation.resolution,
                "node_order": out.evaluation.order,
                "channels": out.evaluation.channels,
                "device": out.backend.to_json(),
                "evaluation_seconds": (out.eval_seconds * 1_000_000.0).round() / 1_000_000.0
            }))
        }
        "glaze_flatten_stack" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let mut project = load_validated(&path)?;
            let out_path = opt_str(args, "out_path").map(PathBuf::from);
            if let Some(p) = &out_path {
                if *p != path && p.exists() && !opt_bool(args, "overwrite", false)? {
                    return Err(GlazeError::io(format!(
                        "'{}' already exists; pass overwrite=true to replace it",
                        p.display()
                    )));
                }
            }
            let report = layers::flatten_stack(&mut project)?;
            let dest = out_path.unwrap_or(path);
            save_project(&dest, &project)?;
            let mut out = edit_result(&project);
            out["path"] = json!(dest.display().to_string());
            out["report"] = json!(report);
            out["new_node_ids"] = json!(report.new_node_ids);
            out["nodes"] = json!(project
                .nodes
                .iter()
                .map(|n| json!({"id": n.id, "type": n.node_type}))
                .collect::<Vec<_>>());
            Ok(out)
        }
        "glaze_flatten_layers" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let mut project = load_validated(&path)?;
            let out_path = opt_str(args, "out_path").map(PathBuf::from);
            if let Some(p) = &out_path {
                if *p != path && p.exists() && !opt_bool(args, "overwrite", false)? {
                    return Err(GlazeError::io(format!(
                        "'{}' already exists; pass overwrite=true to replace it",
                        p.display()
                    )));
                }
            }
            let report = layers::flatten_layer_stack(&mut project)?;
            let dest = out_path.unwrap_or(path);
            save_project(&dest, &project)?;
            let mut out = edit_result(&project);
            out["path"] = json!(dest.display().to_string());
            out["report"] = json!(report);
            out["nodes"] = json!(project
                .nodes
                .iter()
                .map(|n| json!({"id": n.id, "type": n.node_type}))
                .collect::<Vec<_>>());
            Ok(out)
        }
        "glaze_preview" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let out_path = PathBuf::from(arg_str(args, "out")?);
            let conv = convention(args)?;
            let psize = preview_size(args)?;
            let (_, maps, res) = evaluate_at(&path, opt_size(args, "size")?)?;
            let preview = glaze_render::write_preview_png(&out_path, &maps, conv, psize, psize)?;
            Ok(json!({
                "path": out_path.display().to_string(),
                "width": psize,
                "height": psize,
                "map_resolution": res,
                "normal_convention": conv.as_str(),
                "adapter": preview.info.adapter,
                "backend": preview.info.backend,
                "device_type": preview.info.device_type,
                "software": preview.info.is_software()
            }))
        }
        "glaze_export_channels" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let out_dir = PathBuf::from(arg_str(args, "out_dir")?);
            let packed = opt_bool(args, "packed", false)?;
            let depth = bit_depth(args)?;
            let conv = convention(args)?;
            let (project, maps, res) = evaluate_at(&path, opt_size(args, "size")?)?;
            let report =
                export::export_channel_set(&maps, &project.name, &out_dir, packed, depth, conv)?;
            Ok(json!({
                "path": path.display().to_string(),
                "out_dir": out_dir.display().to_string(),
                "map_resolution": res,
                "report": report
            }))
        }
        "glaze_export_preset" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let out_dir = PathBuf::from(arg_str(args, "out_dir")?);
            let preset = ExportPreset::parse(arg_str(args, "preset")?)?;
            let (project, maps, res) = evaluate_at(&path, opt_size(args, "size")?)?;
            let name = opt_str(args, "name")
                .map(|s| s.to_string())
                .unwrap_or_else(|| project.name.clone());
            let mut report = export::export_preset(&maps, &name, preset, &out_dir)?;
            if opt_bool(args, "mesh", true)? {
                let mesh_kind = opt_str(args, "mesh_kind").unwrap_or("sphere");
                let mesh = PreviewMesh::parse(mesh_kind).ok_or_else(|| {
                    GlazeError::usage(format!(
                        "unknown mesh '{mesh_kind}': use sphere, plane or cube"
                    ))
                })?;
                let settings = Preview3dSettings {
                    mesh,
                    environment: PreviewEnvironment::Studio,
                    light_yaw: -35.0,
                    light_pitch: 40.0,
                    displacement_strength: args
                        .get("displacement")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.08) as f32,
                    displacement_midlevel: args
                        .get("midlevel")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.5) as f32,
                    mesh_density: args.get("density").and_then(|v| v.as_u64()).unwrap_or(48) as u32,
                };
                let conv = match opt_str(args, "normal_convention") {
                    Some(text) => NormalConvention::parse(text)?,
                    None => preset.normal_convention(),
                };
                let mesh_report = export_mesh_obj(&maps, conv, settings, &out_dir, &name)?;
                let info = export::PresetMeshInfo {
                    obj: mesh_report.files.first().cloned().unwrap_or_default(),
                    mtl: mesh_report.files.get(1).cloned().unwrap_or_default(),
                    vertices: mesh_report.vertices,
                    triangles: mesh_report.triangles,
                    displaced: mesh_report.displaced,
                    files: mesh_report.files,
                };
                export::attach_preset_mesh(&mut report, &out_dir, info)?;
            }
            Ok(json!({
                "path": path.display().to_string(),
                "out_dir": out_dir.display().to_string(),
                "map_resolution": res,
                "report": report
            }))
        }
        "glaze_render_3d" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let out_path = PathBuf::from(arg_str(args, "out")?);
            let conv = convention(args)?;
            let psize = preview_size(args)?;
            let mesh_text = opt_str(args, "mesh").unwrap_or("sphere");
            let env_text = opt_str(args, "environment").unwrap_or("studio");
            let mesh = PreviewMesh::parse(mesh_text).ok_or_else(|| {
                GlazeError::usage(format!(
                    "unknown mesh '{mesh_text}': use sphere, plane or cube"
                ))
            })?;
            let environment = PreviewEnvironment::parse(env_text).ok_or_else(|| {
                GlazeError::usage(format!(
                    "unknown environment '{env_text}': use studio or outdoor"
                ))
            })?;
            let yaw = args
                .get("light_yaw")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(-35.0);
            let pitch = args
                .get("light_pitch")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(40.0);
            let (_, maps, res) = evaluate_at(&path, opt_size(args, "size")?)?;
            let displacement = args
                .get("displacement")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(0.0);
            let midlevel = args
                .get("midlevel")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(0.5);
            let density = args.get("density").and_then(|v| v.as_u64()).unwrap_or(32) as u32;
            let settings = Preview3dSettings {
                mesh,
                environment,
                light_yaw: yaw,
                light_pitch: pitch,
                displacement_strength: displacement,
                displacement_midlevel: midlevel,
                mesh_density: density,
            };
            let preview = glaze_render::write_mesh_preview_png(
                &out_path, &maps, conv, settings, psize, psize,
            )?;
            Ok(json!({
                "path": out_path.display().to_string(),
                "width": psize,
                "height": psize,
                "mesh": mesh.as_str(),
                "environment": environment.as_str(),
                "light_yaw": yaw,
                "light_pitch": pitch,
                "map_resolution": res,
                "normal_convention": conv.as_str(),
                "adapter": preview.info.adapter,
                "backend": preview.info.backend,
                "device_type": preview.info.device_type,
                "software": preview.info.is_software()
            }))
        }
        "glaze_export_mesh" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let out_dir = PathBuf::from(arg_str(args, "out_dir")?);
            let conv = convention(args)?;
            let format = opt_str(args, "format")
                .unwrap_or("both")
                .to_ascii_lowercase();
            if !matches!(format.as_str(), "obj" | "gltf" | "both") {
                return Err(GlazeError::usage(format!(
                    "unknown format '{format}': use obj, gltf or both"
                )));
            }
            let mesh_text = opt_str(args, "mesh").unwrap_or("sphere");
            let mesh = PreviewMesh::parse(mesh_text).ok_or_else(|| {
                GlazeError::usage(format!(
                    "unknown mesh '{mesh_text}': use sphere, plane or cube"
                ))
            })?;
            let num = |key: &str, default: f32| -> f32 {
                args.get(key)
                    .and_then(|v| v.as_f64())
                    .map(|v| v as f32)
                    .unwrap_or(default)
            };
            let density = args.get("density").and_then(|v| v.as_u64()).unwrap_or(48) as u32;
            let (project, maps, res) = evaluate_at(&path, opt_size(args, "size")?)?;
            let name = opt_str(args, "name")
                .map(|s| s.to_string())
                .unwrap_or_else(|| project.name.clone());
            let settings = Preview3dSettings {
                mesh,
                environment: PreviewEnvironment::Studio,
                light_yaw: -35.0,
                light_pitch: 40.0,
                displacement_strength: num("displacement", 0.08),
                displacement_midlevel: num("midlevel", 0.5),
                mesh_density: density,
            };
            let mut reports = Vec::new();
            if format == "obj" || format == "both" {
                reports.push(export_mesh_obj(&maps, conv, settings, &out_dir, &name)?);
            }
            if format == "gltf" || format == "both" {
                reports.push(export_mesh_gltf(&maps, conv, settings, &out_dir, &name)?);
            }
            Ok(json!({
                "path": path.display().to_string(),
                "out_dir": out_dir.display().to_string(),
                "material": name,
                "mesh": mesh.as_str(),
                "map_resolution": res,
                "reports": reports
            }))
        }
        "glaze_animate" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let out_dir = PathBuf::from(arg_str(args, "out_dir")?);
            let format = opt_str(args, "format")
                .unwrap_or("all")
                .to_ascii_lowercase();
            if !matches!(format.as_str(), "png" | "mp4" | "gif" | "all") {
                return Err(GlazeError::usage(format!(
                    "unknown format '{format}': use png, mp4, gif or all"
                )));
            }
            let conv = convention(args)?;
            let mesh_text = opt_str(args, "mesh").unwrap_or("sphere");
            let mesh = PreviewMesh::parse(mesh_text).ok_or_else(|| {
                GlazeError::usage(format!(
                    "unknown mesh '{mesh_text}': use sphere, plane or cube"
                ))
            })?;
            let env_text = opt_str(args, "environment").unwrap_or("studio");
            let environment = PreviewEnvironment::parse(env_text).ok_or_else(|| {
                GlazeError::usage(format!(
                    "unknown environment '{env_text}': use studio or outdoor"
                ))
            })?;
            let psize = preview_size(args)?;
            let project = load_validated(&path)?;
            let anim = project.animation.as_ref().ok_or_else(|| {
                GlazeError::usage("project has no animation timeline; add keyframes to `animation`")
            })?;
            let fps = args
                .get("fps")
                .and_then(|v| v.as_u64())
                .unwrap_or(anim.fps as u64) as u32;
            if !(1..=120).contains(&fps) {
                return Err(GlazeError::usage("fps must be 1..=120"));
            }
            let default_frames = ((anim.duration * fps as f32).round() as usize).max(1);
            let frames = args
                .get("frames")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize)
                .unwrap_or(default_frames);
            if frames == 0 || frames > 2000 {
                return Err(GlazeError::usage("frames must be 1..=2000"));
            }
            let need_mp4 = format == "mp4" || format == "all";
            let need_gif = format == "gif" || format == "all";
            let ffmpeg = if need_mp4 || need_gif {
                let ok = std::process::Command::new("ffmpeg")
                    .arg("-version")
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                if !ok {
                    return Err(GlazeError::usage("ffmpeg was not found on PATH; use format png for the sequence or install ffmpeg"));
                }
                true
            } else {
                false
            };
            let frames_dir = out_dir.join("frames");
            std::fs::create_dir_all(&frames_dir).map_err(|e| {
                GlazeError::io(format!("cannot create '{}': {e}", frames_dir.display()))
            })?;
            let num = |key: &str, default: f32| -> f32 {
                args.get(key)
                    .and_then(|v| v.as_f64())
                    .map(|v| v as f32)
                    .unwrap_or(default)
            };
            let density = args.get("density").and_then(|v| v.as_u64()).unwrap_or(32) as u32;
            let settings = Preview3dSettings {
                mesh,
                environment,
                light_yaw: num("light_yaw", -35.0),
                light_pitch: num("light_pitch", 40.0),
                displacement_strength: num("displacement", 0.0),
                displacement_midlevel: num("midlevel", 0.5),
                mesh_density: density,
            };
            let mut adapter = String::new();
            let mut software = false;
            for i in 0..frames {
                let time = if anim.looped {
                    i as f32 / fps as f32
                } else if frames <= 1 {
                    0.0
                } else {
                    i as f32 / (frames - 1) as f32 * anim.duration
                };
                let frame_project = apply_animation(&project, time);
                let maps = evaluate_auto(&frame_project, opt_size(args, "size")?)?.material;
                let path = frames_dir.join(format!("frame_{i:04}.png"));
                let preview = glaze_render::write_mesh_preview_png(
                    &path, &maps, conv, settings, psize, psize,
                )?;
                adapter = preview.info.adapter.clone();
                software = preview.info.is_software();
            }
            let slug = {
                let mut out = String::new();
                for c in project.name.chars() {
                    if c.is_ascii_alphanumeric() {
                        out.push(c.to_ascii_lowercase());
                    } else if !out.ends_with('_') && !out.is_empty() {
                        out.push('_');
                    }
                }
                let out = out.trim_matches('_').to_string();
                if out.is_empty() {
                    "material".to_string()
                } else {
                    out
                }
            };
            let pattern = frames_dir.join("frame_%04d.png");
            let mut files: Vec<String> = Vec::new();
            if ffmpeg {
                if need_mp4 {
                    let mp4 = out_dir.join(format!("{slug}.mp4"));
                    let status = std::process::Command::new("ffmpeg")
                        .args([
                            "-y",
                            "-hide_banner",
                            "-loglevel",
                            "error",
                            "-framerate",
                            &fps.to_string(),
                            "-i",
                            &pattern.display().to_string(),
                            "-c:v",
                            "libx264",
                            "-pix_fmt",
                            "yuv420p",
                            "-movflags",
                            "+faststart",
                            &mp4.display().to_string(),
                        ])
                        .status()
                        .map_err(|e| GlazeError::io(format!("cannot run ffmpeg: {e}")))?;
                    if !status.success() {
                        return Err(GlazeError::io(format!(
                            "ffmpeg failed while encoding {}",
                            mp4.display()
                        )));
                    }
                    files.push(mp4.display().to_string());
                }
                if need_gif {
                    let gif = out_dir.join(format!("{slug}.gif"));
                    let vf = format!("fps={fps},scale=trunc(iw/2)*2:trunc(ih/2)*2:flags=lanczos,split[s0][s1];[s0]palettegen=max_colors=160[p];[s1][p]paletteuse=dither=bayer");
                    let status = std::process::Command::new("ffmpeg")
                        .args([
                            "-y",
                            "-hide_banner",
                            "-loglevel",
                            "error",
                            "-framerate",
                            &fps.to_string(),
                            "-i",
                            &pattern.display().to_string(),
                            "-vf",
                            &vf,
                            "-loop",
                            "0",
                            &gif.display().to_string(),
                        ])
                        .status()
                        .map_err(|e| GlazeError::io(format!("cannot run ffmpeg: {e}")))?;
                    if !status.success() {
                        return Err(GlazeError::io(format!(
                            "ffmpeg failed while encoding {}",
                            gif.display()
                        )));
                    }
                    files.push(gif.display().to_string());
                }
            }
            Ok(json!({
                "path": path.display().to_string(),
                "out_dir": out_dir.display().to_string(),
                "frames": frames,
                "fps": fps,
                "duration": anim.duration,
                "looped": anim.looped,
                "tracks": anim.tracks.len(),
                "frame_pattern": pattern.display().to_string(),
                "files": files,
                "adapter": adapter,
                "software": software
            }))
        }
        "glaze_library" => {
            let action = opt_str(args, "action")
                .unwrap_or("list")
                .to_ascii_lowercase();
            let query = opt_str(args, "query").unwrap_or("");
            let category = opt_str(args, "category");
            let items = builtin_library::search_builtin(query, category);
            match action.as_str() {
                "list" | "search" => Ok(json!({
                    "library": builtin_library::BUILTIN_LIBRARY_ID,
                    "count": items.len(),
                    "materials": items
                })),
                "export" => {
                    let out_dir = PathBuf::from(arg_str(args, "out_dir")?);
                    std::fs::create_dir_all(&out_dir).map_err(|e| {
                        GlazeError::io(format!("cannot create '{}': {e}", out_dir.display()))
                    })?;
                    let selected: Vec<_> = match opt_str(args, "id") {
                        Some(id) => {
                            let m = builtin_library::builtin_materials()
                                .into_iter()
                                .find(|m| m.id == id)
                                .ok_or_else(|| {
                                    GlazeError::usage(format!("unknown built-in material '{id}'"))
                                })?;
                            vec![m]
                        }
                        None => items,
                    };
                    let mut files = Vec::new();
                    for m in &selected {
                        files.push(
                            builtin_library::export_builtin_project(&m.id, &out_dir)?
                                .display()
                                .to_string(),
                        );
                    }
                    Ok(json!({
                        "library": builtin_library::BUILTIN_LIBRARY_ID,
                        "out_dir": out_dir.display().to_string(),
                        "count": selected.len(),
                        "files": files
                    }))
                }
                other => Err(GlazeError::usage(format!(
                    "unknown library action '{other}': use list, search or export"
                ))),
            }
        }
        "glaze_batch" => {
            let manifest = PathBuf::from(arg_str(args, "manifest")?);
            let mode = opt_str(args, "mode").unwrap_or("run").to_ascii_lowercase();
            match mode.as_str() {
                "validate" => {
                    let validation = glaze_core::batch::validate_batch_file(&manifest)?;
                    Ok(json!({
                        "manifest": manifest.display().to_string(),
                        "validation": validation
                    }))
                }
                "run" => {
                    let workers =
                        args.get("workers").and_then(|v| v.as_u64()).unwrap_or(1) as usize;
                    let resume = opt_bool(args, "resume", false)?;
                    let report_path = opt_str(args, "report_path").map(PathBuf::from);
                    let log_dir = opt_str(args, "log_dir").map(PathBuf::from);
                    let options = glaze_core::batch::BatchRunOptions {
                        resume,
                        log_dir,
                        progress: None,
                        report_path,
                    };
                    let report = glaze_core::batch::run_batch_file_with_options(
                        &manifest, workers, None, &options,
                    )?;
                    Ok(json!({
                        "manifest": manifest.display().to_string(),
                        "report": report
                    }))
                }
                other => Err(GlazeError::usage(format!(
                    "unknown batch mode '{other}': use run or validate"
                ))),
            }
        }
        "glaze_tile_check" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let (_, maps, res) = evaluate_at(&path, opt_size(args, "size")?)?;
            let reports = tile_check_maps(&maps);
            Ok(json!({
                "path": path.display().to_string(),
                "map_resolution": res,
                "seamless": all_seamless(&reports),
                "maps": reports
            }))
        }
        "glaze_recipe_variations" => {
            let file = arg_str(args, "file")?;
            let count = args
                .get("count")
                .and_then(|v| v.as_u64())
                .ok_or_else(|| GlazeError::usage("count is required (integer 1..=64)"))? as usize;
            let seed = args.get("seed").and_then(|v| v.as_u64()).unwrap_or(1);
            let out_dir = PathBuf::from(arg_str(args, "out_dir")?);
            let render = opt_bool(args, "render", false)?;
            let resume = opt_bool(args, "resume", false)?;
            let spec = glaze_core::recipe_spec::load_recipe_source(
                file,
                &glaze_core::recipe_spec::recipes_dir(),
            )?;
            let report = glaze_core::recipe_spec::run_recipe_variations(
                &spec, count, seed, &out_dir, render, resume,
            )?;
            Ok(serde_json::to_value(report)
                .map_err(|e| GlazeError::validation(format!("cannot serialize report: {e}")))?)
        }
        "glaze_check_seam" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let (project, maps, res) = evaluate_at(&path, opt_size(args, "size")?)?;
            let threshold = match args.get("threshold") {
                None => glaze_core::SEAM_DIFF_THRESHOLD,
                Some(v) => v
                    .as_f64()
                    .ok_or_else(|| GlazeError::usage("threshold must be a number"))? as f32,
            };
            if !threshold.is_finite() || threshold <= 0.0 {
                return Err(GlazeError::usage("threshold must be a finite number > 0"));
            }
            let selected: Vec<String> = match args.get("maps") {
                None => {
                    let mut out: Vec<String> =
                        glaze_core::MAP_KEYS.iter().map(|s| s.to_string()).collect();
                    if project.channel_pack.is_some() {
                        out.push("packed".to_string());
                    }
                    out
                }
                Some(v) => {
                    let arr = v
                        .as_array()
                        .ok_or_else(|| GlazeError::usage("maps must be an array of map names"))?;
                    let mut out = Vec::new();
                    for item in arr {
                        let key = item
                            .as_str()
                            .ok_or_else(|| GlazeError::usage("each map name must be a string"))?
                            .trim()
                            .to_string();
                        if !glaze_core::MAP_KEYS.contains(&key.as_str()) && key != "packed" {
                            return Err(GlazeError::usage(format!(
                                "unknown map '{key}'; choose basecolor, height, normal, roughness, metallic, ao, orm or packed"
                            )));
                        }
                        if !out.contains(&key) {
                            out.push(key);
                        }
                    }
                    if out.is_empty() {
                        return Err(GlazeError::usage("maps must name at least one map"));
                    }
                    out
                }
            };
            let refs: Vec<&str> = selected.iter().map(|s| s.as_str()).collect();
            let report =
                glaze_core::seam_check_selected(&maps, &project.name, res, &refs, threshold);
            Ok(json!({
                "path": path.display().to_string(),
                "material": report.material,
                "resolution": report.resolution,
                "threshold": report.threshold,
                "passed": report.passed,
                "overall": report.overall,
                "maps": report.maps
            }))
        }
        "glaze_map_histogram" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let bins = match opt_u64(args, "bins")? {
                Some(v) => v as usize,
                None => glaze_core::HISTOGRAM_DEFAULT_BINS,
            };
            glaze_core::validate_histogram_bins(bins)?;
            let (project, maps, res) = evaluate_at(&path, opt_size(args, "size")?)?;
            let selected: Vec<String> = match args.get("maps") {
                Some(v) if !v.is_null() => {
                    let arr = v
                        .as_array()
                        .ok_or_else(|| GlazeError::usage("maps must be an array of map names"))?;
                    let mut out = Vec::new();
                    for item in arr {
                        let key = item
                            .as_str()
                            .ok_or_else(|| GlazeError::usage("each map name must be a string"))?
                            .trim()
                            .to_string();
                        if !out.contains(&key) {
                            out.push(key);
                        }
                    }
                    if out.is_empty() {
                        return Err(GlazeError::usage("maps must name at least one map"));
                    }
                    out
                }
                _ => match opt_str(args, "map") {
                    Some(text) => {
                        let mut out = Vec::new();
                        for part in text.split(',') {
                            let key = part.trim();
                            if !key.is_empty() && !out.iter().any(|k: &String| k == key) {
                                out.push(key.to_string());
                            }
                        }
                        if out.is_empty() {
                            return Err(GlazeError::usage("map must name at least one map"));
                        }
                        out
                    }
                    None => {
                        let mut out: Vec<String> =
                            glaze_core::MAP_KEYS.iter().map(|s| s.to_string()).collect();
                        if project.channel_pack.is_some() {
                            out.push("packed".to_string());
                        }
                        out
                    }
                },
            };
            let report =
                glaze_core::histogram_report(&maps, &project.name, res, &selected, bins)?;
            Ok(json!({
                "path": path.display().to_string(),
                "material": report.material,
                "resolution": report.resolution,
                "bins": report.bins,
                "maps": report.maps
            }))
        }
        "glaze_graph_tidy" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let out = opt_str(args, "out").map(PathBuf::from);
            let mut project = load_validated(&path)?;
            let report = glaze_core::graphops::tidy_project(&mut project)?;
            let dest = out.unwrap_or_else(|| path.clone());
            save_project(&dest, &project)?;
            Ok(json!({
                "path": path.display().to_string(),
                "written": dest.display().to_string(),
                "report": report
            }))
        }
        "glaze_graph_unused" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let project = load_validated(&path)?;
            let report = glaze_core::graphops::unused_nodes(&project)?;
            Ok(json!({
                "path": path.display().to_string(),
                "report": report
            }))
        }
        "glaze_graph_collapse" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let mut project = load_validated(&path)?;
            let name = arg_str(args, "name")?;
            let arr = args
                .get("nodes")
                .and_then(|v| v.as_array())
                .ok_or_else(|| GlazeError::usage("nodes must be an array of node ids"))?;
            let mut selected = Vec::new();
            for item in arr {
                let id = item
                    .as_str()
                    .ok_or_else(|| GlazeError::usage("each node id must be a string"))?
                    .trim();
                if !id.is_empty() {
                    selected.push(id.to_string());
                }
            }
            if selected.is_empty() {
                return Err(GlazeError::usage("nodes must name at least one node id"));
            }
            let report = glaze_core::graphops::collapse_nodes(&mut project, &selected, name)?;
            save_project(&path, &project)?;
            Ok(json!({
                "path": path.display().to_string(),
                "report": report
            }))
        }
        "glaze_list_export_presets" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let project = glaze_core::graph::load_validated(&path)?;
            let presets = &project.export_presets;
            Ok(json!({
                "path": path.display().to_string(),
                "count": presets.len(),
                "presets": presets
            }))
        }
        "glaze_save_export_preset" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let mut project = glaze_core::graph::load_validated(&path)?;
            let format_name = arg_str(args, "format")?;
            let parsed_format = glaze_core::interchange::ImageFormat::parse(format_name)?;
            let size = args
                .get("size")
                .and_then(|v| v.as_u64())
                .ok_or_else(|| GlazeError::usage("size is required (integer 64..=4096)"))?
                as u32;
            let maps: Vec<String> = match args.get("maps") {
                None => glaze_core::MAP_KEYS.iter().map(|s| s.to_string()).collect(),
                Some(v) => {
                    let arr = v
                        .as_array()
                        .ok_or_else(|| GlazeError::usage("maps must be an array of map names"))?;
                    let mut out = Vec::new();
                    for item in arr {
                        let m = item
                            .as_str()
                            .ok_or_else(|| GlazeError::usage("each map name must be a string"))?
                            .trim()
                            .to_string();
                        out.push(m);
                    }
                    out
                }
            };
            let bit_depth = match args.get("bit_depth") {
                None => parsed_format.bits(),
                Some(v) => v
                    .as_u64()
                    .ok_or_else(|| GlazeError::usage("bit_depth must be an integer"))?
                    as u8,
            };
            let normal = opt_str(args, "normal_convention")
                .unwrap_or("opengl")
                .to_string();
            let preset = glaze_core::export_preset::NamedExportPreset {
                name: arg_str(args, "name")?.trim().to_string(),
                target: arg_str(args, "target")?.trim().to_string(),
                format: parsed_format.as_str().to_string(),
                bit_depth,
                size,
                maps,
                normal_convention: normal.trim().to_string(),
            };
            let index = glaze_core::export_preset::save_export_preset(&mut project, preset)?;
            glaze_core::graph::save_project(&path, &project)?;
            let stored = &project.export_presets[index];
            Ok(json!({
                "saved": true,
                "index": index,
                "path": path.display().to_string(),
                "count": project.export_presets.len(),
                "preset": stored
            }))
        }
        "glaze_apply_export_preset" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let name = arg_str(args, "name")?;
            let out_dir = PathBuf::from(arg_str(args, "out_dir")?);
            let project = glaze_core::graph::load_validated(&path)?;
            let report = glaze_core::export_preset::apply_export_preset(&project, name, &out_dir)?;
            Ok(serde_json::to_value(report)
                .map_err(|e| GlazeError::validation(format!("cannot serialize report: {e}")))?)
        }
        "glaze_remove_export_preset" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let name = arg_str(args, "name")?;
            let mut project = glaze_core::graph::load_validated(&path)?;
            let removed = glaze_core::export_preset::remove_export_preset(&mut project, name)?;
            glaze_core::graph::save_project(&path, &project)?;
            Ok(json!({
                "removed": removed,
                "path": path.display().to_string(),
                "remaining": project.export_presets.len()
            }))
        }
        "glaze_export" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let out_dir = PathBuf::from(arg_str(args, "out_dir")?);
            let depth = bit_depth(args)?;
            let conv = convention(args)?;
            let previews = opt_bool(args, "previews", true)?;
            let psize = preview_size(args)?;
            let (project, maps, res) = evaluate_at(&path, opt_size(args, "size")?)?;
            let manifest =
                export::export_map_set(&maps, &project.name, project.seed, &out_dir, depth, conv)?;
            let mut preview_lit = Json::Null;
            let mut renderer = Json::Null;
            if previews {
                let preview = glaze_render::write_preview_png(
                    &out_dir.join("preview_lit.png"),
                    &maps,
                    conv,
                    psize,
                    psize,
                )?;
                preview_lit = json!(out_dir.join("preview_lit.png").display().to_string());
                renderer = json!({"adapter": preview.info.adapter, "backend": preview.info.backend, "device_type": preview.info.device_type, "software": preview.info.is_software()});
            }
            Ok(json!({
                "path": path.display().to_string(),
                "out_dir": out_dir.display().to_string(),
                "manifest": manifest,
                "preview_lit": preview_lit,
                "renderer": renderer,
                "map_resolution": res
            }))
        }
        "glaze_list_export_targets" => Ok(json!({
            "targets": [
                {"id": "generic", "normal_convention": "opengl|directx (argument)", "outputs": "canonical map names", "notes": "basecolor and ao default sRGB, data maps linear; ORM R=AO G=roughness B=metallic"},
                {"id": "unity", "normal_convention": "opengl", "outputs": "T_<Name>_BaseColor, T_<Name>_Normal, T_<Name>_MaskMap (R=metallic G=AO B=detail(0) A=smoothness), T_<Name>_Height, T_<Name>_ORM, separate maps if selected", "notes": "URP/HDRP naming assumption; HDRP mask layout, height separate"},
                {"id": "unreal", "normal_convention": "directx", "outputs": "T_<Name>_BC, T_<Name>_N, T_<Name>_ORM (R=AO G=roughness B=metallic), T_<Name>_H, separate maps if selected", "notes": "no .uasset or material instance"},
                {"id": "gltf", "normal_convention": "opengl", "outputs": "<name>_baseColor, <name>_normal, <name>_orm, <name>_height, optional <name>.gltf, optional <name>.glb", "notes": "glTF 2.0 material JSON with material=true; self-contained GLB with embedded PNG maps and a swatch quad with glb=true"},
                {"id": "usd", "normal_convention": "opengl", "outputs": "textures plus <name>.usda UsdPreviewSurface", "notes": "USDA ASCII referencing maps in the same folder"}
            ]
        })),
        "glaze_export_interchange" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let out_dir = PathBuf::from(arg_str(args, "out_dir")?);
            let target = ExportTarget::parse(opt_str(args, "target").unwrap_or("generic"))?;
            let format = ImageFormat::parse(opt_str(args, "format").unwrap_or("png8"))?;
            let color_space =
                ColorSpaceMode::parse(opt_str(args, "color_space").unwrap_or("auto"))?;
            let material = opt_bool(args, "material", false)?;
            let glb = opt_bool(args, "glb", false)?;
            let conv = convention(args)?;
            let maps: Vec<String> = match args.get("maps") {
                None | Some(Json::Null) => {
                    glaze_core::MAP_KEYS.iter().map(|k| k.to_string()).collect()
                }
                Some(Json::Array(a)) => a
                    .iter()
                    .map(|v| {
                        v.as_str()
                            .map(|s| s.to_ascii_lowercase())
                            .ok_or_else(|| GlazeError::usage("maps must be an array of strings"))
                    })
                    .collect::<Result<Vec<_>>>()?,
                Some(Json::String(list)) => list
                    .split(',')
                    .map(|m| m.trim().to_ascii_lowercase())
                    .filter(|m| !m.is_empty())
                    .collect(),
                _ => {
                    return Err(GlazeError::usage(
                        "maps must be an array of strings or a comma separated string",
                    ))
                }
            };
            let project = load_validated(&path)?;
            let requested_size = opt_size(args, "size")?;
            let requested_res = requested_size.unwrap_or(project.resolution as usize);
            let mut maps = maps;
            if project
                .channel_pack
                .as_ref()
                .map(|p| p.enabled)
                .unwrap_or(false)
                && !maps.iter().any(|m| m == "packed")
            {
                maps.push("packed".to_string());
            }
            let refs: Vec<&str> = maps.iter().map(|s| s.as_str()).collect();
            let req = ExportRequest {
                target,
                format,
                color_space,
                normal_convention: conv,
                selected: &refs,
                material,
                glb,
            };
            let (res, report) = if glaze_core::eval::streaming_for_resolution(requested_res) {
                let streamed = glaze_core::eval::evaluate_streamed_maps_with_threads(
                    &project,
                    requested_size,
                    glaze_core::eval::default_eval_threads(),
                )?;
                let res = streamed.resolution;
                let report = match interchange::export_target_streamed(
                    &streamed.maps,
                    &project.name,
                    project.seed,
                    &out_dir,
                    &req,
                )? {
                    Some(report) => report,
                    None => {
                        let material = streamed.maps.materialize()?;
                        interchange::export_target(
                            &material,
                            &project.name,
                            project.seed,
                            &out_dir,
                            &req,
                        )?
                    }
                };
                (res, report)
            } else {
                let (_, maps_eval, res) = evaluate_at(&path, requested_size)?;
                let report = interchange::export_target(
                    &maps_eval,
                    &project.name,
                    project.seed,
                    &out_dir,
                    &req,
                )?;
                (res, report)
            };
            Ok(json!({
                "path": path.display().to_string(),
                "out_dir": out_dir.display().to_string(),
                "map_resolution": res,
                "report": report
            }))
        }
        "glaze_read_material" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let desc = interchange::read_material_description(&path)?;
            Ok(json!({"path": path.display().to_string(), "material": desc}))
        }
        "glaze_import_material" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let out = PathBuf::from(arg_str(args, "out")?);
            let desc = interchange::read_material_description(&path)?;
            let project = interchange::import_material(&path, &out, opt_str(args, "name"))?;
            Ok(json!({
                "path": path.display().to_string(),
                "out": out.display().to_string(),
                "name": project.name,
                "nodes": project.nodes.len(),
                "layers": project.layers.len(),
                "material": desc
            }))
        }
        "glaze_scan_library" => {
            let source_dir = library_source_from_args(args);
            let library_dir = library_dir_from_args(args);
            let index = library::scan_library(&source_dir, &library_dir)?;
            let entries: Vec<Json> = index
                .entries
                .iter()
                .map(|e| library_entry_json(e, &library_dir))
                .collect();
            let skipped: Vec<Json> = index
                .skipped
                .iter()
                .map(|s| json!({"path": s.path, "reason": s.reason}))
                .collect();
            Ok(json!({
                "source_dir": source_dir.display().to_string(),
                "library_dir": library_dir.display().to_string(),
                "counts": library_counts(&index),
                "scanned_roots": index.scanned_roots,
                "entries": entries,
                "skipped": skipped
            }))
        }
        "glaze_list_library" => {
            let (library_dir, index) = library_index_from_args(args, false)?;
            let query = opt_str(args, "query");
            let tag = opt_str(args, "tag");
            let category = opt_str(args, "category");
            let preset = opt_str(args, "preset");
            let group_source = opt_str(args, "group_source");
            let matches =
                library::search_library(&index, query, tag, category, preset, group_source);
            let entries: Vec<Json> = matches
                .iter()
                .map(|e| library_entry_json(e, &library_dir))
                .collect();
            Ok(json!({
                "library_dir": library_dir.display().to_string(),
                "count": entries.len(),
                "total_entries": index.entries.len(),
                "filters": {
                    "query": query,
                    "tag": tag,
                    "category": category,
                    "preset": preset,
                    "group_source": group_source
                },
                "entries": entries
            }))
        }
        "glaze_get_library_entry" => {
            let id = arg_str(args, "id")?;
            let (library_dir, index) = library_index_from_args(args, false)?;
            let entry = library::find_entry(&index, id).ok_or_else(|| {
                GlazeError::not_found(format!("library entry '{id}' does not exist"))
            })?;
            let meta = library_entry_json(entry, &library_dir);
            Ok(json!({
                "library_dir": library_dir.display().to_string(),
                "thumbnail_path": meta["thumbnail_path"],
                "thumbnail_cached": meta["thumbnail_cached"],
                "entry": meta
            }))
        }
        "glaze_list_design_recipes" => Ok(glaze_core::design::catalog_json()),
        "glaze_validate_design_recipe" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let spec = glaze_core::recipe_spec::validate_recipe_file(&path)?;
            Ok(json!({
                "valid": true,
                "path": path.display().to_string(),
                "id": spec.id,
                "name": spec.name,
                "summary": spec.summary,
                "example": if spec.example.trim().is_empty() {
                    spec.keywords.material.first().cloned().unwrap_or_default()
                } else {
                    spec.example.clone()
                },
                "keywords": spec.keywords,
                "base_scale": spec.base_scale,
                "node_count": spec.template.nodes.len(),
                "connection_count": spec.template.connections.len(),
                "engine_note": "Offline local recipe engine, not a language model."
            }))
        }
        "glaze_install_design_recipe" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let dir = match opt_str(args, "dir") {
                Some(d) => PathBuf::from(d),
                None => glaze_core::recipe_spec::recipes_dir(),
            };
            let (spec, installed) =
                glaze_core::recipe_spec::install_recipe_file(&path, &dir)?;
            Ok(json!({
                "installed": true,
                "id": spec.id,
                "name": spec.name,
                "path": installed.display().to_string(),
                "recipes_dir": dir.display().to_string(),
                "user_supplied": true
            }))
        }
        "glaze_export_recipe_pack" => {
            let files: Vec<PathBuf> = match args.get("files") {
                Some(serde_json::Value::String(v)) => vec![PathBuf::from(v)],
                Some(serde_json::Value::Array(a)) => a
                    .iter()
                    .filter_map(|x| x.as_str().map(PathBuf::from))
                    .collect(),
                _ => Vec::new(),
            };
            let out = PathBuf::from(arg_str(args, "out")?);
            let name = opt_str(args, "name");
            let report =
                glaze_core::recipe_spec::export_recipe_pack(&files, &out, name.as_deref())?;
            Ok(serde_json::to_value(report).unwrap_or_else(|_| json!({"exported": true})))
        }
        "glaze_install_recipe_pack" => {
            let path = PathBuf::from(arg_str(args, "path")?);
            let dir = match opt_str(args, "dir") {
                Some(d) => PathBuf::from(d),
                None => glaze_core::recipe_spec::recipes_dir(),
            };
            let report = glaze_core::recipe_spec::install_recipe_pack(&path, &dir)?;
            Ok(serde_json::to_value(report).unwrap_or_else(|_| json!({"installed": true})))
        }
        "glaze_design" => {
            let prompt = arg_str(args, "prompt")?;
            let variants = opt_u64(args, "variants")?.unwrap_or(3) as usize;
            let seed = opt_u64(args, "seed")?.unwrap_or(1);
            let render = opt_bool(args, "render", false)?;
            let size = opt_u64(args, "size")?;
            if let Some(s) = size {
                if !(64..=4096).contains(&s) {
                    return Err(GlazeError::usage("size must be between 64 and 4096"));
                }
            }
            let result = glaze_core::design::design(prompt, seed, variants)?;
            let out_dir = match opt_str(args, "out") {
                Some(dir) => PathBuf::from(dir),
                None => PathBuf::from("out/design").join(design_slug(prompt)),
            };
            std::fs::create_dir_all(&out_dir).map_err(|e| {
                GlazeError::io(format!(
                    "cannot create output folder '{}': {e}",
                    out_dir.display()
                ))
            })?;
            let mut files = Vec::new();
            let mut renders = Vec::new();
            for (i, variant) in result.variants.iter().enumerate() {
                let file = glaze_core::design::variant_file_name(i + 1);
                let path = out_dir.join(&file);
                save_project(&path, &variant.project)?;
                files.push(path.display().to_string());
                if render {
                    let render_size = size
                        .map(|s| s as usize)
                        .unwrap_or(variant.project.resolution as usize);
                    let ev = evaluate_auto(&variant.project, Some(render_size))?;
                    let render_dir = out_dir.join(format!("variant-{}", i + 1));
                    let manifest = export::export_map_set(
                        &ev.material,
                        &variant.project.name,
                        variant.project.seed,
                        &render_dir,
                        8,
                        NormalConvention::OpenGl,
                    )?;
                    renders.push(json!({
                        "variant": variant.number,
                        "dir": render_dir.display().to_string(),
                        "size": ev.resolution,
                        "device": "cpu",
                        "maps": manifest.files.iter().map(|m| m.file.clone()).collect::<Vec<_>>(),
                        "preview_tiled": manifest.preview_tiled
                    }));
                }
            }
            let mut manifest = serde_json::to_value(result.summary()).unwrap();
            manifest["prompt"] = json!(result.parsed.raw);
            manifest["engine"] = json!("offline local recipe engine (not a language model)");
            manifest["out"] = json!(out_dir.display().to_string());
            manifest["rendered"] = json!(render);
            manifest["renders"] = json!(renders);
            manifest["variant_files"] = json!(files);
            export::write_bytes(
                &out_dir.join("design.json"),
                serde_json::to_string_pretty(&manifest).unwrap().as_bytes(),
            )?;
            Ok(manifest)
        }
        "glaze_create_project_from_library" => {
            let id = arg_str(args, "id")?;
            let path = PathBuf::from(arg_str(args, "path")?);
            if path.exists() && !opt_bool(args, "overwrite", false)? {
                return Err(GlazeError::io(format!(
                    "'{}' already exists; pass overwrite=true to replace it",
                    path.display()
                )));
            }
            let (_library_dir, index) = library_index_from_args(args, false)?;
            let entry = library::find_entry(&index, id).ok_or_else(|| {
                GlazeError::not_found(format!("library entry '{id}' does not exist"))
            })?;
            let project = library::create_project_from_entry(&index, id)?;
            if let Some(parent) = path.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent).map_err(|e| {
                        GlazeError::io(format!(
                            "cannot create output folder '{}': {e}",
                            parent.display()
                        ))
                    })?;
                }
            }
            save_project(&path, &project)?;
            Ok(json!({
                "path": path.display().to_string(),
                "id": entry.id,
                "name": project.name,
                "kind": entry.kind.as_str(),
                "category": entry.category,
                "preset": entry.preset,
                "group_id": entry.group_id,
                "node_count": project.nodes.len(),
                "group_count": project.groups.len(),
                "resolution": project.resolution,
                "valid": true
            }))
        }
        other => Err(GlazeError::usage(format!("unknown tool '{other}'"))),
    }
}

fn design_slug(text: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for c in text.to_ascii_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
            last_dash = false;
        } else if !last_dash && !slug.is_empty() {
            slug.push('-');
            last_dash = true;
        }
        if slug.len() >= 40 {
            break;
        }
    }
    let slug = slug.trim_matches('-').to_string();
    if slug.is_empty() {
        "material".to_string()
    } else {
        slug
    }
}

fn reuse_dir_from_args(args: &Json) -> PathBuf {
    glaze_core::reuse::resolve_reuse_dir(opt_str(args, "dir").map(Path::new))
}

fn library_dir_from_args(args: &Json) -> PathBuf {
    library::resolve_library_dir(opt_str(args, "library_dir").map(Path::new))
}

fn library_source_from_args(args: &Json) -> PathBuf {
    if let Some(dir) = opt_str(args, "source_dir") {
        return PathBuf::from(dir);
    }
    let examples = Path::new("examples/library");
    if examples.is_dir() {
        examples.to_path_buf()
    } else {
        PathBuf::from(".")
    }
}

fn library_index_from_args(args: &Json, force_scan: bool) -> Result<(PathBuf, LibraryIndex)> {
    let library_dir = library_dir_from_args(args);
    let scan = force_scan || opt_bool(args, "scan", false)?;
    if scan {
        let source_dir = library_source_from_args(args);
        let index = library::scan_library(&source_dir, &library_dir)?;
        return Ok((library_dir, index));
    }
    match library::load_library_index(&library_dir) {
        Ok(index) => Ok((library_dir, index)),
        Err(_) => {
            let source_dir = library_source_from_args(args);
            let index = library::scan_library(&source_dir, &library_dir)?;
            Ok((library_dir, index))
        }
    }
}

fn library_counts(index: &LibraryIndex) -> Json {
    let mut presets = 0usize;
    let mut projects = 0usize;
    let mut groups = 0usize;
    for e in &index.entries {
        match e.kind {
            LibraryKind::Preset => presets += 1,
            LibraryKind::Project => projects += 1,
            LibraryKind::Group => groups += 1,
        }
    }
    json!({
        "total": index.entries.len(),
        "preset": presets,
        "project": projects,
        "group": groups,
        "skipped": index.skipped.len()
    })
}

fn library_entry_json(entry: &LibraryEntry, library_dir: &Path) -> Json {
    let thumb = library::thumbnail_path(library_dir, entry);
    json!({
        "id": entry.id,
        "name": entry.name,
        "description": entry.description,
        "kind": entry.kind.as_str(),
        "category": entry.category,
        "tags": entry.tags,
        "source": entry.source,
        "file": entry.file,
        "preset": entry.preset,
        "group_id": entry.group_id,
        "group_source": entry.group_source,
        "source_hash": entry.source_hash,
        "node_count": entry.node_count,
        "group_count": entry.group_count,
        "resolution": entry.resolution,
        "thumbnail_path": thumb.display().to_string(),
        "thumbnail_cached": thumb.is_file()
    })
}

/// Render the MCP tool reference (used to generate `docs/MCP.md`).
pub fn tools_markdown() -> String {
    let mut s = String::new();
    s.push_str("# Glaze MCP server\n\n");
    s.push_str(&format!(
        "The `glaze-mcp` binary (also available as `glaze mcp`) is a Model Context Protocol server over stdio. It implements protocol revision `{PROTOCOL_VERSION}` and exposes **{TOOL_COUNT} tools**.\n\n"
    ));
    s.push_str("## Transport and startup\n\n");
    s.push_str("- Transport: newline-delimited JSON-RPC 2.0 on stdin/stdout (one JSON message per line).\n");
    s.push_str("- Stdout carries protocol messages only. Diagnostics go to stderr.\n");
    s.push_str("- Start with `glaze mcp` or run the `glaze-mcp` binary directly.\n");
    s.push_str("- Supported methods: `initialize`, `notifications/initialized`, `ping`, `tools/list`, `tools/call`, `resources/list`, `prompts/list`.\n");
    s.push_str("- Every tool is stateless and works on `.glaze` files by path. Relative paths resolve against the server process working directory.\n");
    s.push_str("- Tool failures return a normal result with `isError: true` and a text message starting with a stable code such as `E_VALIDATION`. Unknown methods return JSON-RPC error `-32601`; malformed JSON returns `-32700`.\n\n");
    s.push_str("## Client configuration\n\n");
    s.push_str("```json\n{\n  \"mcpServers\": {\n    \"glaze\": {\n      \"command\": \"/absolute/path/to/glaze\",\n      \"args\": [\"mcp\"]\n    }\n  }\n}\n```\n\n");
    s.push_str("Or use the standalone binary: `\"command\": \"/absolute/path/to/glaze-mcp\"`.\n\n");
    s.push_str("## Example exchange\n\n");
    s.push_str("```json\n");
    s.push_str("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2024-11-05\",\"capabilities\":{},\"clientInfo\":{\"name\":\"demo\",\"version\":\"1\"}}}\n");
    s.push_str("{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\"}\n");
    s.push_str("{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"glaze_create_project\",\"arguments\":{\"path\":\"out/demo.glaze\",\"preset\":\"brick_wall\"}}}\n");
    s.push_str("{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"glaze_export\",\"arguments\":{\"path\":\"out/demo.glaze\",\"out_dir\":\"out/demo_maps\",\"size\":512}}}\n");
    s.push_str("```\n\n");
    s.push_str("## Tool reference\n\n");
    for tool in tool_definitions() {
        let name = tool["name"].as_str().unwrap_or("");
        s.push_str(&format!(
            "### `{name}`\n\n{}\n\n",
            tool["description"].as_str().unwrap_or("")
        ));
        let schema = &tool["inputSchema"];
        if let Some(props) = schema["properties"].as_object() {
            if props.is_empty() {
                s.push_str("Arguments: none.\n\n");
            } else {
                let required: Vec<String> = schema["required"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                s.push_str("| Argument | Type | Required | Description |\n|---|---|---|---|\n");
                for (k, v) in props {
                    let ty = v["type"].as_str().unwrap_or("object");
                    let desc = v["description"].as_str().unwrap_or("");
                    let extra = match (v["enum"].as_array(), v["default"].clone()) {
                        (Some(e), _) => format!(
                            " Values: {}.",
                            e.iter()
                                .filter_map(|x| x.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                        (None, Json::Null) => String::new(),
                        (None, d) => format!(" Default: {d}."),
                    };
                    s.push_str(&format!(
                        "| `{k}` | {ty}{} | {} | {}{} |\n",
                        if ty == "string" && k == "path" {
                            " (.glaze)"
                        } else {
                            ""
                        },
                        if required.iter().any(|r| r == k) {
                            "yes"
                        } else {
                            "no"
                        },
                        desc,
                        extra
                    ));
                }
                s.push('\n');
            }
        }
    }
    s.push_str("## Graph editing behaviour\n\n");
    s.push_str("- `glaze_add_node`, `glaze_connect` and `glaze_remove_node` save the project and return `{valid, errors}`. Adds and connects that would make the graph structurally invalid (unknown node type, duplicate id, missing port, type mismatch, cycle, missing required input) are rejected with `isError: true` and the file is not changed.\n");
    s.push_str("- `glaze_disconnect` always saves, because removing an input legitimately makes a project incomplete until the input is reconnected; it returns `valid: false` with the missing-input error so the client can repair the graph.\n");
    s.push_str("- `glaze_set_param` validates the whole project after the change; an out-of-range value is rejected and the file is left unchanged.\n");
    s.push_str("- `glaze_update_project` validates after the change (a new resolution must stay in 64..=4096).\n");
    s.push_str("- `glaze_add_layer`, `glaze_remove_layer`, `glaze_reorder_layer` and `glaze_set_layer` edit the layer stack, validate the whole project and save; invalid changes are rejected and the file is left unchanged. Layers require format version 2; older version 1 files load with an empty stack and are upgraded on the next save.\n\n");
    s.push_str("## Groups and plugins (v0.6.0)\n\n");
    s.push_str("- `glaze_create_group` turns selected top-level nodes into a saved group in the `.glaze` v3 document and saves the project; `glaze_expand_group` expands all groups deterministically into a flat graph (`out_path` saves it) or ungroups one group instance when `node` is passed.\n");
    s.push_str("- `glaze_list_plugins` reports installed declarative plugins and rejected specs; `glaze_validate_plugin` returns `{valid, errors}` without loading code. Plugins are plain JSON specs in the plugins folder (or `GLAZE_PLUGINS_DIR`); bad specs are reported and skipped, and plugin nodes are expanded to built-in node templates before evaluation.\n\n");
    s.push_str("## Material library (v0.7.0)\n\n");
    s.push_str("- `glaze_scan_library` indexes all built-in presets, every `.glaze` file under `source_dir` recursively and every saved group, writes `index.json` under `library_dir` (default `GLAZE_LIBRARY_DIR` or `.glaze-library`) and never changes source files. Skipped files include a reason.\n");
    s.push_str("- `glaze_list_library` lists and searches entries in deterministic order by query, tag, category, preset and group source; it scans automatically when no index exists. `glaze_get_library_entry` returns one entry's metadata and cached thumbnail path.\n");
    s.push_str("- `glaze_create_project_from_library` creates a valid `.glaze` project from a preset, project or saved-group entry so an agent can build on a library material. Thumbnails are real base-colour renders cached by the CLI or editor; the MCP tools index entries and report thumbnail status without pretending a thumbnail exists.\n\n");
    s.push_str("## Channels, presets and 3D preview (v1.6.0)\n\n");
    s.push_str("- `glaze_export_channels` exports the resolved channel set (base color, roughness, metallic, height, normal plus ao and orm) as separate PNGs with `channels.json`, or as one `<name>_channels.zip` with `packed=true`. Channel nodes in the graph override the material node per channel; a missing normal is generated from height.\n");
    s.push_str("- `glaze_export_preset` writes the one-click Unity, Unreal or glTF preset at 1024, 2048 or 4096: base colour (sRGB), normal (OpenGL for Unity/glTF, DirectX for Unreal) and packed ORM (R=AO, G=roughness, B=metallic) plus `preset.json`. The material name is used for file names (`--name` equivalent: `name`).\n");
    s.push_str("- `glaze_bake_texture_set` bakes basecolor, normal, roughness, metalness and ao at 256, 512, 1024 or 2048 px as lossless PNG and half-float tiled OpenEXR (64x64 tile blocks) plus `bake.json` with real byte sizes and measured eval/encode/total ms; presets draft/game/hero/film select the four sizes.\n");
    s.push_str("- `glaze_cache` reports the on-disk content-hash image decode cache (folder, entries, bytes, size cap) and clears it on demand; the same cache is controlled by `glaze cache info|clear` and the editor Settings panel.\n");
    s.push_str("- `glaze_queue_run` and `glaze_queue_drain` accept `secret` and `auth_token` (constant-time checks), TLS certificate/key/CA paths, worker `retry_attempts`/`retry_base_ms` with exponential backoff and resume after a coordinator restart; workers reconnect to a restarted coordinator and reuse intact ok jobs.\n");
    s.push_str("- `glaze_render_3d` rasterises the channel set on a sphere, plane or cube with the wgpu PBR shader (GGX, normal mapping, AO, studio or outdoor environment) and a light direction set by `light_yaw` and `light_pitch`. Displacement uses the height channel with `displacement`, `midlevel` and `density`.\n");
    s.push_str("- `glaze_export_mesh` writes a displaced mesh as OBJ + MTL or glTF 2.0 + BIN together with `basecolor.png`, `normal.png` and `orm.png`; mesh, displacement strength, midlevel and density are arguments.\n");
    s.push_str("- `glaze_animate` renders a project's keyframed `animation` timeline to a PNG sequence and, through ffmpeg, an H.264 MP4 and a looping GIF. Timeline tracks animate numeric node parameters with linear, ease or hold interpolation; see docs/ANIMATION.md.\n");
    s.push_str("- `glaze_library` lists or searches the built-in 26-material library (metals, wood, stone, fabric, terrain, glass, ceramic, organic) and exports editable `.glaze` graphs.\n");
    s.push_str("- `glaze_batch` validates or runs a JSON or TOML batch manifest with channel/map selections, per-entry resolution, unity/unreal/gltf presets, folder expansion and parallel workers, and returns the report.\n\n");
    s.push_str(
        "## GPU compute path, layer stack flattening and reusable presets (v1.9.0 and v1.8.0)\n\n",
    );
    s.push_str("- `glaze_eval_device` evaluates a project on `auto`, `cpu` or `gpu` and reports the device that ran, the wgpu adapter details, any fallback reason and the wall time. `glaze_render` accepts the same `device` argument. `auto` uses the GPU path only when a hardware compute adapter exists and the graph uses GPU-supported nodes; otherwise the CPU evaluator runs.\n");
    s.push_str("- `glaze_flatten_layers` bakes a layer stack (base material, every layer with its mask, opacity and blend mode, and the nodes that feed them) into one `baked_material` node; the result renders byte-identical maps to the live stack.\n");
    s.push_str("- Reusable presets: `glaze_list_reuse_presets`, `glaze_save_reuse_preset`, `glaze_apply_reuse_preset`, `glaze_export_reuse_preset`, `glaze_import_reuse_preset` and `glaze_remove_reuse_preset` store and move `.glazepreset` material and graph presets.\n\n");
    s.push_str("## Recipe variations, seam proof and export presets (v3.5.0)\n\n");
    s.push_str("- `glaze_recipe_variations` generates N deterministic recipe variations by perturbing only parameters declared in the recipe\'s optional `variations` block (`base_scale`, `scale`, `wear`, `resolution` with min/max or step). Each `variation-NN` folder holds the `.glaze` file, optional rendered maps and `variation.json` with per-file SHA-256; `variations.json` lists every variation\'s seed, changed parameters, output path and SHA-256. The same seed and count give byte-identical output; `resume=true` skips variations whose files match their recorded hashes.\n");
    s.push_str("- `glaze_check_seam` wraps each exported map and compares the last column with the first column and the last row with the first row. It reports per-map and overall mean absolute error, max absolute error and percentage of boundary pixels over the threshold (default 0.06; a map passes when mean absolute error is at or below it) with a pass/fail result.\n");
    s.push_str("- Export presets are stored in `.glaze` format v6: `glaze_list_export_presets`, `glaze_save_export_preset`, `glaze_apply_export_preset` and `glaze_remove_export_preset` manage target, format, bit depth, size, map selection and normal convention inside the project. `glaze_apply_export_preset` runs a real export through the saved target. Older v1-v5 files migrate losslessly in memory and get presets when saved as v6.\n\n");
    s.push_str("## Curve validation, graph tidy and collapse (v3.6.0)\n\n");
    s.push_str("- Curve and point-list parameters (`curve`, `points`, `path`, `curve_r`..`curve_a` and Bezier handles `p0`..`p3`) are validated strictly by `glaze_set_param`, `glaze_validate_project` and every save. Unsorted x, duplicate x, fewer than two points and values outside 0..1 are rejected with the failing point index named; x values are never silently reordered. Old projects with valid curves load unchanged.\n");
    s.push_str("- `glaze_graph_tidy` places every node by dependency depth with fixed spacing and no overlaps, then saves the project. `glaze_graph_unused` lists nodes outside every path to a material or channel output. `glaze_graph_collapse` wraps selected top-level nodes into one saved group with external links reconnected and inputs exposed.\n\n");
    s.push_str("## Node previews, levels editor and histograms (v3.7.0)\n\n");
    s.push_str("- `glaze_map_histogram` evaluates the project and computes a real pixel histogram for each requested map: bin counts over equal-width 0..1 bins plus min, max, mean and median. Grayscale maps sample their channel, colour maps sample Rec. 709 luma; default is all seven canonical maps with 32 bins. The same numbers appear in `glaze histogram` and the editor preview panel.\n\n");
    s.push_str("## Layer stack flatten and free-form groups (v3.8.0)\n\n");
    s.push_str("- `glaze_flatten_stack` merges the whole layer/blend stack of a material into plain wired nodes: one `layer_blend` node per active layer (layer mode, opacity and mask wired into the blend), `normal_from_height` helpers where a layer material has no explicit normal, and one final `material` node. Unused layer nodes are pruned, groups expand first, the graph is validated strictly and the new node ids, final material id, blend ids and before/after counts are returned. Every map renders byte-identical to the live layer stack at 64 and 512 px. Stacks with no layers or `baked_material` layers are refused without writing. The older `glaze_flatten_layers` still bakes to one `baked_material` node.\n");
    s.push_str("- `glaze_edit_group` keeps its rename/expose/unexpose/reorder/dissolve actions; free-form edits inside a group definition (move, connect, disconnect, add, delete nodes) are made with the node/connection tools over the group view in the editor and change every instance at once. The editor Layers panel **Flatten stack** action is one undo step and shows a Primer notice with node counts before and after, or a clear refusal.\n\n");
    s.push_str("## Node profiler (v3.9.0)\n\n");
    s.push_str("- `glaze_profile_graph` runs the real CPU evaluator with a timing collector and reports every node in deterministic order: node id, type, wave, wave size, evaluated or cached, wall time and share of summed node time. The report includes graph total, node total, parallel share, parallel wave count, max parallelism, cache hits and evaluated count, SHA-256 hashes of the rendered map samples, and hotspot nodes by time with a plain suggestion line built from measured times and graph connections. `size`, `map` and `top` work the same as `glaze profile`. Profiling never changes a rendered byte; tests compare map hashes with and without profiling.\n\n");
    s.push_str("## Limits\n\n");
    s.push_str("- Paths only: there is no tool that returns an image inline; render tools write PNG files and return their paths.\n");
    s.push_str("- No undo history is kept by the MCP server; the client owns rollback.\n");
    s.push_str("- Rendering is CPU evaluation by default, an optional wgpu compute path for the per-pixel node set, and wgpu for the lit preview. On a machine without a Vulkan/Metal/DX12 adapter, map export and tile checks still work on the CPU path; `glaze_preview` and export with previews report `E_RENDER`.\n");
    s.push_str("- A single server process handles one request at a time in arrival order.\n");
    s.push_str("- Node reference for tool responses: see `docs/NODES.md` (generated from the same registry).\n");
    s.push_str(&format!(
        "\n<!-- Generated with `glaze mcp-docs` ({} node types, {} tools). -->\n",
        node_specs().len(),
        TOOL_COUNT
    ));
    let _ = node_reference_markdown("");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialize_and_tools_list() {
        let init =
            handle_request(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}));
        assert_eq!(init["result"]["protocolVersion"], PROTOCOL_VERSION);
        assert_eq!(init["result"]["serverInfo"]["name"], "glaze");
        let list = handle_request(&json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}));
        let tools = list["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), TOOL_COUNT);
        assert!(tools.len() >= 12);
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        for required in [
            "glaze_list_nodes",
            "glaze_create_project",
            "glaze_read_project",
            "glaze_validate_project",
            "glaze_add_node",
            "glaze_render",
            "glaze_preview",
            "glaze_tile_check",
            "glaze_list_presets",
            "glaze_list_design_recipes",
            "glaze_design",
            "glaze_export",
            "glaze_list_export_targets",
            "glaze_export_interchange",
            "glaze_export_channels",
            "glaze_export_preset",
            "glaze_render_3d",
            "glaze_read_material",
            "glaze_import_material",
            "glaze_scan_library",
            "glaze_list_library",
            "glaze_get_library_entry",
            "glaze_create_project_from_library",
        ] {
            assert!(names.contains(&required), "missing tool {required}");
        }
    }

    #[test]
    fn design_tools_build_deterministic_variants_and_fallback() {
        let recipes = call_tool("glaze_list_design_recipes", &json!({})).unwrap();
        assert!(recipes["recipes"].as_array().unwrap().len() >= 8);
        assert!(recipes["engine_note"].as_str().unwrap().contains("not a language model"));
        let dir = std::env::temp_dir().join(format!(
            "glaze-mcp-v320-design-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let out_a = dir.join("a");
        let out_b = dir.join("b");
        let a = call_tool(
            "glaze_design",
            &json!({
                "prompt": "wet slate roof",
                "variants": 3,
                "seed": 9,
                "out": out_a.to_str().unwrap(),
                "render": true,
                "size": 64
            }),
        )
        .unwrap();
        assert_eq!(a["parsed"]["recipe_id"], "slate");
        assert_eq!(a["parsed"]["matched"], true);
        assert_eq!(a["variants"].as_array().unwrap().len(), 3);
        assert_eq!(a["renders"].as_array().unwrap().len(), 3);
        for n in 1..=3 {
            let file = out_a.join(format!("variant-{n}.glaze"));
            assert!(file.is_file());
            assert!(out_a.join(format!("variant-{n}/basecolor.png")).is_file());
            let loaded = load_validated(&file).unwrap();
            assert!(!loaded.nodes.is_empty());
        }
        let b = call_tool(
            "glaze_design",
            &json!({
                "prompt": "wet slate roof",
                "variants": 3,
                "seed": 9,
                "out": out_b.to_str().unwrap(),
                "render": true,
                "size": 64
            }),
        )
        .unwrap();
        assert_eq!(a["variants"][0]["seed"], b["variants"][0]["seed"]);
        assert_eq!(
            std::fs::read(out_a.join("variant-1.glaze")).unwrap(),
            std::fs::read(out_b.join("variant-1.glaze")).unwrap()
        );
        assert_eq!(
            std::fs::read(out_a.join("variant-1/basecolor.png")).unwrap(),
            std::fs::read(out_b.join("variant-1/basecolor.png")).unwrap()
        );
        let fallback = call_tool(
            "glaze_design",
            &json!({"prompt": "blorptastic surface", "out": dir.join("fallback").to_str().unwrap()}),
        )
        .unwrap();
        assert_eq!(fallback["parsed"]["matched"], false);
        assert!(fallback["parsed"]["fallback"]
            .as_str()
            .unwrap()
            .contains("Closest match:"));
        assert!(call_tool("glaze_design", &json!({"prompt": "  "})).is_err());
        assert!(call_tool("glaze_design", &json!({"prompt": "iron", "variants": 0})).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn notifications_get_no_response_and_bad_requests_do_not_panic() {
        assert!(handle_line("").is_none());
        assert!(
            handle_line("{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}").is_none()
        );
        let p = handle_line("{not json").unwrap();
        assert!(p.contains("-32700"));
        let u = handle_line("{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"nope\"}").unwrap();
        assert!(u.contains("-32601"));
        let t = handle_line("{\"jsonrpc\":\"2.0\",\"id\":6,\"method\":\"tools/call\",\"params\":{\"name\":\"glaze_missing\",\"arguments\":{}}}").unwrap();
        assert!(t.contains("-32602"));
    }

    #[test]
    fn queue_run_and_drain_write_real_log_files_with_log_dir() {
        let dir = std::env::temp_dir().join(format!(
            "glaze-mcp-v290-queue-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let project = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/materials/marble.glaze");
        let queue = dir.join("jobs.json");
        let logs = dir.join("logs-one");
        let queue_json = serde_json::json!({
            "format": "glaze-queue",
            "version": 1,
            "jobs": [{
                "id": "mcp_job",
                "document": project.display().to_string(),
                "out": "out/mcp_job",
                "target": "generic",
                "format": "png8",
                "size": 64,
                "maps": ["basecolor"]
            }]
        });
        std::fs::write(&queue, serde_json::to_string_pretty(&queue_json).unwrap()).unwrap();
        let run = call_tool(
            "glaze_queue_run",
            &json!({"path": queue.display().to_string(), "log_dir": logs.display().to_string()}),
        )
        .unwrap();
        assert_eq!(run["ok"], 1, "{run}");
        let log = run["jobs"][0]["log"].as_str().expect("job log path");
        assert!(std::path::Path::new(log).is_file(), "missing {log}");
        assert!(std::path::Path::new(log).starts_with(&logs));
        assert!(run["jobs"][0]["memory"].is_object(), "per-job MemoryReport missing: {run}");
        let text = std::fs::read_to_string(log).unwrap();
        assert!(text.contains("status: ok"), "{text}");
        // Drain with a second log folder writes fresh logs there too.
        let logs2 = dir.join("logs-two");
        let drained = call_tool(
            "glaze_queue_drain",
            &json!({"path": queue.display().to_string(), "log_dir": logs2.display().to_string()}),
        )
        .unwrap();
        assert_eq!(drained["ok"], 1, "{drained}");
        let log2 = drained["jobs"][0]["log"].as_str().expect("drained job log path");
        assert!(std::path::Path::new(log2).is_file(), "missing {log2}");
        assert!(std::path::Path::new(log2).starts_with(&logs2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn layer_and_post_node_tools_work() {
        let dir =
            std::env::temp_dir().join(format!("glaze-mcp-layer-tools-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("layers.glaze");
        let path_s = path.to_str().unwrap();

        // Post node category listing and detail include the new post nodes.
        let post = call_tool("glaze_list_nodes", &json!({"category": "post"})).unwrap();
        assert_eq!(post["count"], 8);
        let split = call_tool("glaze_get_node", &json!({"id": "map_splitter"})).unwrap();
        assert_eq!(split["category"], "post");
        assert_eq!(split["outputs"].as_array().unwrap().len(), 7);
        let tone = call_tool("glaze_get_node", &json!({"id": "tonemap"})).unwrap();
        assert!(tone["example"].is_string());

        // Create the layered preset, then drive the layer tools.
        let created = call_tool(
            "glaze_create_project",
            &json!({"path": path_s, "preset": "painted_metal", "resolution": 96}),
        )
        .unwrap();
        assert_eq!(created["valid"], true);
        let listed = call_tool("glaze_list_layers", &json!({"path": path_s})).unwrap();
        assert_eq!(listed["count"], 2);
        assert_eq!(listed["base_material"], "base_material");

        let added = call_tool("glaze_add_layer", &json!({"path": path_s, "id": "dust", "name": "Dust", "mode": "overlay", "opacity": 0.35})).unwrap();
        assert_eq!(added["valid"], true, "{added}");
        assert_eq!(added["layer_count"], 3);
        assert_eq!(added["layer"]["material"], "dust_material");
        let updated = call_tool("glaze_set_layer", &json!({"path": path_s, "id": "dust", "mode": "screen", "opacity": 0.5, "mask": "paint_mask.out", "muted": true})).unwrap();
        assert_eq!(updated["valid"], true, "{updated}");
        assert_eq!(updated["layer"]["mask"]["from_node"], "paint_mask");
        assert_eq!(updated["layer"]["muted"], true);
        let reordered = call_tool(
            "glaze_reorder_layer",
            &json!({"path": path_s, "id": "dust", "index": 0}),
        )
        .unwrap();
        assert_eq!(reordered["valid"], true);
        assert_eq!(reordered["stack"][0], "dust");
        let cleared = call_tool(
            "glaze_set_layer",
            &json!({"path": path_s, "id": "dust", "mask": "none", "muted": false}),
        )
        .unwrap();
        assert!(cleared["layer"]["mask"].is_null());
        let removed =
            call_tool("glaze_remove_layer", &json!({"path": path_s, "id": "dust"})).unwrap();
        assert_eq!(removed["valid"], true);
        assert_eq!(removed["layer_count"], 2);
        let bad = call_tool(
            "glaze_set_layer",
            &json!({"path": path_s, "id": "paint", "mode": "bogus"}),
        );
        assert!(bad.is_err());

        // Post nodes can be added and wired through the normal node tools.
        let soft_added = call_tool(
            "glaze_add_node",
            &json!({"path": path_s, "id": "soft2", "type": "box_blur", "params": {"radius": 3.0}}),
        )
        .unwrap();
        assert_eq!(soft_added["node_count"], 41 + 1);
        let connected = call_tool("glaze_connect", &json!({"path": path_s, "from_node": "brush", "from_port": "out", "to_node": "soft2", "to_port": "in"})).unwrap();
        assert_eq!(
            connected["valid"], true,
            "wired post node validates: {connected}"
        );
        let bad_add = call_tool(
            "glaze_add_node",
            &json!({"path": path_s, "id": "soft2", "type": "box_blur"}),
        );
        assert!(bad_add.is_err(), "duplicate node id must fail");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn node_tools_cover_categories_and_search() {
        let all = call_tool("glaze_list_nodes", &json!({})).unwrap();
        assert_eq!(all["total_in_library"], node_specs().len());
        assert!(all["count"].as_u64().unwrap() >= 45);
        let noise = call_tool(
            "glaze_list_nodes",
            &json!({"category": "generator", "search": "noise"}),
        )
        .unwrap();
        assert!(noise["count"].as_u64().unwrap() >= 3);
        let vor = call_tool(
            "glaze_list_nodes",
            &json!({"search": "voronoi", "full": false}),
        )
        .unwrap();
        assert_eq!(vor["nodes"][0]["id"], "voronoi");
        let bricks = call_tool("glaze_get_node", &json!({"id": "bricks"})).unwrap();
        assert_eq!(bricks["category"], "generator");
        assert!(call_tool("glaze_get_node", &json!({"id": "nope"})).is_err());
        let presets = call_tool("glaze_list_presets", &json!({})).unwrap();
        assert!(presets["count"].as_u64().unwrap() >= 6);
    }

    #[test]
    fn interchange_tools_round_trip_material() {
        let dir =
            std::env::temp_dir().join(format!("glaze-mcp-interchange-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let project = dir.join("mat.glaze");
        let project_s = project.to_str().unwrap();
        call_tool(
            "glaze_create_project",
            &json!({"path": project_s, "preset": "engine_trim", "resolution": 64}),
        )
        .unwrap();
        let targets = call_tool("glaze_list_export_targets", &json!({})).unwrap();
        let ids: Vec<&str> = targets["targets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].as_str().unwrap())
            .collect();
        for id in ["generic", "unity", "unreal", "gltf", "usd"] {
            assert!(ids.contains(&id), "missing target {id}");
        }
        let out = dir.join("gltf");
        let exported = call_tool(
            "glaze_export_interchange",
            &json!({
                "path": project_s,
                "out_dir": out.to_str().unwrap(),
                "target": "gltf",
                "format": "png16",
                "color_space": "auto",
                "maps": ["basecolor", "height", "normal", "roughness", "metallic", "ao", "orm"],
                "size": 64,
                "material": true
            }),
        )
        .unwrap();
        assert_eq!(exported["report"]["target"], "gltf");
        assert_eq!(exported["report"]["material_file"], "Engine_Trim.gltf");
        let gltf = out.join("Engine_Trim.gltf");
        let read = call_tool(
            "glaze_read_material",
            &json!({"path": gltf.to_str().unwrap()}),
        )
        .unwrap();
        assert_eq!(read["material"]["name"], "Engine Trim");
        assert_eq!(read["material"]["base_color"], "Engine_Trim_baseColor.png");
        let starter = dir.join("imported.glaze");
        let imported = call_tool(
            "glaze_import_material",
            &json!({"path": gltf.to_str().unwrap(), "out": starter.to_str().unwrap(), "name": "MCP Import"}),
        )
        .unwrap();
        assert_eq!(imported["name"], "MCP Import");
        let validated = call_tool(
            "glaze_validate_project",
            &json!({"path": starter.to_str().unwrap()}),
        )
        .unwrap();
        assert_eq!(validated["valid"], true);
        // Error paths: unknown target and unknown map are reported.
        let bad = call_tool(
            "glaze_export_interchange",
            &json!({"path": project_s, "out_dir": dir.join("bad").to_str().unwrap(), "target": "maya"}),
        );
        assert!(bad.is_err());
        let bad_map = call_tool(
            "glaze_export_interchange",
            &json!({"path": project_s, "out_dir": dir.join("bad2").to_str().unwrap(), "maps": ["nope"]}),
        );
        assert!(bad_map.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
