#![allow(
    clippy::print_literal,
    clippy::if_same_then_else,
    clippy::useless_format
)]
#![allow(clippy::result_large_err)]
//! `glaze`: command line interface for the Glaze procedural material studio.

use clap::{Args, Parser, Subcommand, ValueEnum};
use glaze_core::error::{GlazeError, Result};
use glaze_core::eval::evaluate;
use glaze_core::export::{self, NormalConvention};
use glaze_core::graph::{load_project, load_validated, save_project, Layer, Project};
use glaze_core::graphviz::{graph_svg, write_graph_png};
use glaze_core::interchange::{self, ColorSpaceMode, ExportRequest, ExportTarget, ImageFormat};
use glaze_core::layers::{self, LayerPatch};
use glaze_core::nodes::{node_reference_markdown, node_specs, node_to_json, ParamKind};
use glaze_core::presets::{load_preset, starter_project, PRESETS};
use glaze_core::tile::{all_seamless, tile_check_maps};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Parser)]
#[command(
    name = "glaze",
    version,
    about = "Glaze: procedural PBR material authoring from a node graph",
    long_about = "Glaze is a procedural material studio. Author tileable PBR materials as a node graph in a .glaze project, validate it, render seamless maps, and judge them with lit wgpu previews. The same engine is available through this CLI and through the built-in MCP server (`glaze mcp`).",
    propagate_version = true
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
#[command(rename_all = "kebab-case")]
enum Command {
    /// Create a new .glaze project (starter graph or built-in preset)
    New(NewArgs),
    /// Show project metadata, graph size, output and validation status
    Info {
        /// Project file (.glaze)
        file: PathBuf,
        /// Print JSON instead of text
        #[arg(long)]
        json: bool,
    },
    /// Validate a project strictly and report every problem
    Validate {
        /// Project file (.glaze)
        file: PathBuf,
    },
    /// Show or draw the node graph (text, DOT, Mermaid, SVG or PNG)
    Graph(GraphArgs),
    /// Browse or search the node library, or print the node reference
    Nodes(NodesArgs),
    /// Inspect or edit the material layer stack (add, remove, reorder, blend mode, opacity, mask)
    Layer(LayerArgs),
    /// Render a full PBR map set (PNG + manifest + previews)
    Render(RenderArgs),
    /// Export engine-ready maps and an optional portable material (Unity, Unreal, glTF, USD, generic)
    Export(ExportArgs),
    /// Read a Glaze glTF or USD material description back into a starter .glaze project
    Import(ImportArgs),
    /// Render a preview PNG: lit PBR preview (wgpu) or 2x2 tiled map
    Preview(PreviewArgs),
    /// Check that all PBR maps tile seamlessly across their edges
    TileCheck(TileCheckArgs),
    /// Run a batch of jobs from a JSON job file
    Batch {
        /// JSON job file
        jobs: PathBuf,
    },
    /// Run the MCP server on stdio
    Mcp,
    /// Print the MCP tool reference (docs/MCP.md)
    McpDocs {
        /// Write to a file instead of stdout
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// List built-in material presets or write them to a folder
    Presets {
        /// Write every preset .glaze file into this folder
        #[arg(long)]
        write: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Benchmark evaluation and lit preview for the built-in presets
    Bench {
        /// Comma separated sizes, for example 512,1024
        #[arg(long, default_value = "512,1024")]
        size: String,
        /// Comma separated preset ids (default: all presets)
        #[arg(long)]
        presets: Option<String>,
        /// Lit preview size
        #[arg(long, default_value_t = 768)]
        preview_size: u32,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args)]
struct NewArgs {
    /// Output .glaze file (or a folder to write `<name>.glaze` into)
    path: PathBuf,
    /// Material name
    #[arg(long)]
    name: Option<String>,
    /// Start from a built-in preset instead of the starter graph
    #[arg(long)]
    preset: Option<String>,
    /// Preferred render resolution (default 512 for starter, preset value for presets)
    #[arg(long)]
    resolution: Option<u32>,
    /// Overwrite an existing file
    #[arg(long)]
    force: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum GraphFormat {
    Text,
    Dot,
    Mermaid,
    Svg,
    Png,
}

#[derive(Args)]
struct GraphArgs {
    /// Project file (.glaze)
    file: PathBuf,
    /// Output format
    #[arg(long, value_enum, default_value_t = GraphFormat::Text)]
    format: GraphFormat,
    /// Output file (required for PNG, optional for SVG)
    #[arg(long)]
    output: Option<PathBuf>,
}

#[derive(Args)]
struct NodesArgs {
    /// Search text matched against id, category, docs and parameter names
    query: Option<String>,
    /// Filter by category
    #[arg(long)]
    category: Option<String>,
    /// Show full docs, ports and parameters
    #[arg(long)]
    full: bool,
    /// Print JSON
    #[arg(long)]
    json: bool,
    /// Print the Markdown node reference (docs/NODES.md)
    #[arg(long)]
    markdown: bool,
}

#[derive(Args)]
struct LayerArgs {
    #[command(subcommand)]
    command: LayerCommand,
}

#[derive(Subcommand)]
#[command(rename_all = "kebab-case")]
enum LayerCommand {
    /// List the layer stack of a project
    List {
        /// Project file (.glaze)
        file: PathBuf,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Add a layer (creates a starter layer graph unless --material names an existing material node)
    Add {
        /// Project file (.glaze)
        file: PathBuf,
        /// New layer id
        id: String,
        /// Display name (defaults to the id)
        #[arg(long)]
        name: Option<String>,
        /// Existing material node to use for the layer
        #[arg(long)]
        material: Option<String>,
        /// Blend mode: normal, add, multiply, overlay, screen, max, min or height
        #[arg(long, default_value = "normal")]
        mode: String,
        /// Opacity 0..=1
        #[arg(long, default_value_t = 1.0)]
        opacity: f32,
        /// Blend mask as node.port (must be a gray output)
        #[arg(long)]
        mask: Option<String>,
    },
    /// Remove a layer and prune nodes used only by that layer
    Remove {
        /// Project file (.glaze)
        file: PathBuf,
        /// Layer id
        id: String,
    },
    /// Move a layer to a new stack index (0 = first layer over the base)
    Reorder {
        /// Project file (.glaze)
        file: PathBuf,
        /// Layer id
        id: String,
        /// New index in the stack
        index: usize,
    },
    /// Change layer blend mode, opacity, mask, name, mute or solo
    Set {
        /// Project file (.glaze)
        file: PathBuf,
        /// Layer id
        id: String,
        /// Display name
        #[arg(long)]
        name: Option<String>,
        /// Blend mode: normal, add, multiply, overlay, screen, max, min or height
        #[arg(long)]
        mode: Option<String>,
        /// Opacity 0..=1
        #[arg(long)]
        opacity: Option<f32>,
        /// Blend mask as node.port, or "none" to clear
        #[arg(long)]
        mask: Option<String>,
        /// Mute or unmute the layer
        #[arg(long)]
        muted: Option<bool>,
        /// Solo or unsolo the layer
        #[arg(long)]
        solo: Option<bool>,
    },
}

#[derive(Args)]
struct RenderArgs {
    /// Project file (.glaze)
    file: PathBuf,
    /// Output folder for the map set
    #[arg(long)]
    out: PathBuf,
    /// Square map size in pixels (default: project resolution)
    #[arg(long)]
    size: Option<usize>,
    /// Bit depth for linear data maps: 8 or 16 (base colour is always 8-bit sRGB)
    #[arg(long, default_value_t = 8)]
    bit_depth: u8,
    /// Normal map convention: opengl or directx
    #[arg(long, default_value = "opengl")]
    normal: String,
    /// Skip the wgpu lit preview (map set, manifest and 2x2 tiled preview are still written)
    #[arg(long)]
    no_previews: bool,
    /// Size of the lit preview PNG
    #[arg(long, default_value_t = 768)]
    preview_size: u32,
}

#[derive(Clone, Copy, ValueEnum)]
enum PreviewMode {
    Lit,
    Tiled,
}

#[derive(Args)]
struct PreviewArgs {
    /// Project file (.glaze)
    file: PathBuf,
    /// Output PNG path
    #[arg(long)]
    out: PathBuf,
    /// lit: wgpu PBR preview; tiled: 2x2 wrapped repetition of one map
    #[arg(long, value_enum, default_value_t = PreviewMode::Lit)]
    mode: PreviewMode,
    /// Map used by --mode tiled
    #[arg(long, default_value = "basecolor")]
    map: String,
    /// Square map size in pixels (default: project resolution)
    #[arg(long)]
    size: Option<usize>,
    /// Output size of the lit preview PNG
    #[arg(long, default_value_t = 768)]
    preview_size: u32,
    /// Normal map convention: opengl or directx
    #[arg(long, default_value = "opengl")]
    normal: String,
}

#[derive(Args)]
struct TileCheckArgs {
    /// Project file (.glaze)
    file: PathBuf,
    /// Square map size in pixels (default: project resolution)
    #[arg(long)]
    size: Option<usize>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

fn main() {
    let cli = Cli::parse();
    let code = match run(cli.command) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {}", e.one_line());
            if e.message.contains('\n') {
                for line in e.message.lines().skip(1) {
                    eprintln!("  {line}");
                }
            }
            1
        }
    };
    std::process::exit(code);
}

fn run(command: Command) -> Result<i32> {
    match command {
        Command::New(args) => cmd_new(args),
        Command::Info { file, json } => cmd_info(&file, json),
        Command::Validate { file } => cmd_validate(&file),
        Command::Graph(args) => cmd_graph(args),
        Command::Nodes(args) => cmd_nodes(args),
        Command::Layer(args) => cmd_layer(args),
        Command::Render(args) => cmd_render(args),
        Command::Export(args) => cmd_export(args),
        Command::Import(args) => cmd_import(args),
        Command::Preview(args) => cmd_preview(args),
        Command::TileCheck(args) => cmd_tile_check(args),
        Command::Batch { jobs } => cmd_batch(&jobs),
        Command::Mcp => {
            glaze_mcp::serve_stdio()
                .map_err(|e| GlazeError::io(format!("MCP stdio failed: {e}")))?;
            Ok(0)
        }
        Command::McpDocs { output } => {
            let text = glaze_mcp::tools_markdown();
            match output {
                Some(path) => {
                    export::write_bytes(&path, text.as_bytes())?;
                    println!("wrote {} ({} bytes)", path.display(), text.len());
                }
                None => print!("{text}"),
            }
            Ok(0)
        }
        Command::Presets { write, json } => cmd_presets(write, json),
        Command::Bench {
            size,
            presets,
            preview_size,
            json,
        } => cmd_bench(&size, presets.as_deref(), preview_size, json),
    }
}

fn check_bit_depth(depth: u8) -> Result<u8> {
    if depth == 8 || depth == 16 {
        Ok(depth)
    } else {
        Err(GlazeError::usage(format!(
            "--bit-depth must be 8 or 16, got {depth}"
        )))
    }
}

fn cmd_new(args: NewArgs) -> Result<i32> {
    let mut path = args.path.clone();
    if path.is_dir() {
        let stem = args
            .name
            .clone()
            .or_else(|| args.preset.clone())
            .unwrap_or_else(|| "material".to_string());
        path = path.join(format!(
            "{}.glaze",
            stem.to_ascii_lowercase().replace(' ', "_")
        ));
    }
    if path.exists() && !args.force {
        return Err(GlazeError::io(format!(
            "'{}' already exists; pass --force to overwrite",
            path.display()
        )));
    }
    let mut project = match &args.preset {
        Some(id) => load_preset(id).ok_or_else(|| {
            GlazeError::not_found(format!(
                "unknown preset '{id}'; built-in presets: {}",
                PRESETS.iter().map(|p| p.id).collect::<Vec<_>>().join(", ")
            ))
        })?,
        None => {
            let name = args.name.clone().unwrap_or_else(|| {
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Untitled")
                    .replace('_', " ")
            });
            starter_project(&name, 512)
        }
    };
    if let Some(name) = &args.name {
        project.name = name.clone();
    }
    if let Some(res) = args.resolution {
        project.resolution = res;
    }
    project.validate_strict()?;
    save_project(&path, &project)?;
    println!(
        "Created {} (\"{}\", {} nodes, resolution {}).",
        path.display(),
        project.name,
        project.nodes.len(),
        project.resolution
    );
    Ok(0)
}

fn cmd_info(file: &Path, json: bool) -> Result<i32> {
    let project = load_project(file)?;
    let errors = project.validate();
    if json {
        let mut obj = serde_json::Map::new();
        obj.insert("path".into(), serde_json::json!(file.display().to_string()));
        obj.insert("name".into(), serde_json::json!(project.name));
        obj.insert("description".into(), serde_json::json!(project.description));
        obj.insert("format".into(), serde_json::json!(project.format));
        obj.insert("version".into(), serde_json::json!(project.version));
        obj.insert("resolution".into(), serde_json::json!(project.resolution));
        obj.insert("seed".into(), serde_json::json!(project.seed));
        obj.insert("node_count".into(), serde_json::json!(project.nodes.len()));
        obj.insert(
            "connection_count".into(),
            serde_json::json!(project.connections.len()),
        );
        obj.insert("valid".into(), serde_json::json!(errors.is_empty()));
        obj.insert(
            "errors".into(),
            serde_json::json!(errors.iter().map(|e| serde_json::json!({"code": e.code(), "subject": e.subject, "message": e.message})).collect::<Vec<_>>()),
        );
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::Value::Object(obj)).unwrap()
        );
        return Ok(0);
    }
    println!("Name:        {}", project.name);
    if !project.description.is_empty() {
        println!("Description: {}", project.description);
    }
    println!("File:        {}", file.display());
    println!(
        "Format:      {} v{} (this build supports up to v{})",
        project.format,
        project.version,
        glaze_core::graph::CURRENT_VERSION
    );
    println!(
        "Resolution:  {} x {}",
        project.resolution, project.resolution
    );
    println!("Seed:        {}", project.seed);
    println!("Nodes:       {}", project.nodes.len());
    println!("Connections: {}", project.connections.len());
    let material = project.nodes.iter().find(|n| n.node_type == "material");
    match material {
        Some(m) => println!("Output:      material node '{}'", m.id),
        None => println!("Output:      pbr_* marker nodes"),
    }
    if !project.layers.is_empty() {
        println!(
            "Layers:      {} ({})",
            project.layers.len(),
            project
                .layers
                .iter()
                .map(|l| l.id.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    if errors.is_empty() {
        println!("Status:      valid");
    } else {
        println!("Status:      INVALID ({} problems)", errors.len());
        for e in &errors {
            println!("  - {}", e.one_line());
        }
    }
    Ok(0)
}

fn cmd_validate(file: &Path) -> Result<i32> {
    let project = load_project(file)?;
    let errors = project.validate();
    if errors.is_empty() {
        println!(
            "OK: {} is valid ({} nodes, {} connections, resolution {}).",
            file.display(),
            project.nodes.len(),
            project.connections.len(),
            project.resolution
        );
        Ok(0)
    } else {
        eprintln!("INVALID: {} has {} problems:", file.display(), errors.len());
        for e in &errors {
            eprintln!("  - {}", e.one_line());
        }
        Ok(1)
    }
}

fn cmd_graph(args: GraphArgs) -> Result<i32> {
    let project = load_validated(&args.file)?;
    match args.format {
        GraphFormat::Text => {
            println!(
                "{}: {} nodes, {} connections",
                project.name,
                project.nodes.len(),
                project.connections.len()
            );
            let order = project.topological_order()?;
            println!("\nEvaluation order (deterministic):");
            for (i, id) in order.iter().enumerate() {
                let n = project.node(id).unwrap();
                println!(
                    "  {:>2}. {:<20} {:<22} {}",
                    i + 1,
                    n.id,
                    n.node_type,
                    n.label()
                );
            }
            println!("\nConnections:");
            for c in &project.connections {
                println!(
                    "  {}.{} -> {}.{}",
                    c.from_node, c.from_port, c.to_node, c.to_port
                );
            }
        }
        GraphFormat::Dot => {
            let mut s = String::from("digraph glaze {\n  rankdir=LR;\n  graph [fontname=\"monospace\", bgcolor=\"#11141b\"];\n  node [shape=box, style=\"rounded,filled\", fillcolor=\"#1a2130\", color=\"#3c4a62\", fontcolor=\"#e8edf5\", fontname=\"monospace\"];\n  edge [color=\"#8fa0bb\", fontname=\"monospace\", fontsize=9, fontcolor=\"#9aa8bf\"];\n");
            for n in &project.nodes {
                s.push_str(&format!(
                    "  \"{}\" [label=\"{}\\n{}\"];\n",
                    n.id,
                    n.label().replace('"', "'"),
                    n.node_type
                ));
            }
            for c in &project.connections {
                s.push_str(&format!(
                    "  \"{}\" -> \"{}\" [label=\"{} > {}\"];\n",
                    c.from_node, c.to_node, c.from_port, c.to_port
                ));
            }
            s.push_str("}\n");
            write_text_or_stdout(args.output.as_deref(), &s)?;
        }
        GraphFormat::Mermaid => {
            let s = glaze_core::graphviz::graph_mermaid(&project);
            write_text_or_stdout(args.output.as_deref(), &s)?;
        }
        GraphFormat::Svg => {
            let s = graph_svg(&project)?;
            write_text_or_stdout(args.output.as_deref(), &s)?;
        }
        GraphFormat::Png => {
            let out = args.output.ok_or_else(|| {
                GlazeError::usage("`glaze graph --format png` needs --output <file.png>")
            })?;
            let (w, h) = write_graph_png(&project, &out)?;
            println!("wrote {} ({w}x{h})", out.display());
        }
    }
    Ok(0)
}

fn write_text_or_stdout(output: Option<&Path>, text: &str) -> Result<()> {
    match output {
        Some(path) => {
            export::write_bytes(path, text.as_bytes())?;
            println!("wrote {} ({} bytes)", path.display(), text.len());
        }
        None => {
            print!("{text}");
            let _ = std::io::stdout().flush();
        }
    }
    Ok(())
}

fn cmd_nodes(args: NodesArgs) -> Result<i32> {
    if args.markdown {
        print!("{}", node_reference_markdown(glaze_core::VERSION));
        return Ok(0);
    }
    let all = node_specs();
    if let Some(c) = &args.category {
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
        .contains(&c.as_str())
        {
            return Err(GlazeError::usage(format!("unknown category '{c}'; use generator, mask, filter, adjustment, operation, color, post or pbr")));
        }
    }
    let q = args.query.as_ref().map(|s| s.to_ascii_lowercase());
    let matched: Vec<_> = all
        .iter()
        .copied()
        .filter(|s| {
            args.category
                .as_deref()
                .map(|c| s.category.as_str() == c)
                .unwrap_or(true)
        })
        .filter(|s| match &q {
            None => true,
            Some(q) => {
                s.id.to_ascii_lowercase().contains(q)
                    || s.category.as_str().contains(q)
                    || s.doc.to_ascii_lowercase().contains(q)
                    || s.params
                        .iter()
                        .any(|p| p.name.to_ascii_lowercase().contains(q))
            }
        })
        .collect();
    if args.json {
        let arr = matched.iter().map(|s| node_to_json(s)).collect::<Vec<_>>();
        println!(
            "{}",
            serde_json::to_string_pretty(
                &serde_json::json!({"total": all.len(), "count": arr.len(), "nodes": arr})
            )
            .unwrap()
        );
        return Ok(0);
    }
    if matched.is_empty() {
        println!(
            "No nodes match. The library has {} node types; run `glaze nodes` to list them.",
            all.len()
        );
        return Ok(0);
    }
    if args.full || q.is_some() || args.category.is_some() {
        for (i, spec) in matched.iter().enumerate() {
            if i > 0 {
                println!();
            }
            println!("{}  [{}]", spec.id, spec.category.as_str());
            println!("  {}", spec.doc);
            if !spec.inputs.is_empty() {
                let ins: Vec<String> = spec
                    .inputs
                    .iter()
                    .map(|p| {
                        format!(
                            "{}:{}{}",
                            p.name,
                            p.ty.as_str(),
                            if p.optional { "?" } else { "" }
                        )
                    })
                    .collect();
                println!("  inputs:  {}", ins.join(", "));
            }
            if !spec.outputs.is_empty() {
                let outs: Vec<String> = spec
                    .outputs
                    .iter()
                    .map(|p| format!("{}:{}", p.name, p.ty.as_str()))
                    .collect();
                println!("  outputs: {}", outs.join(", "));
            }
            if !spec.params.is_empty() {
                println!("  params:");
                for p in spec.params {
                    let range = match p.kind {
                        ParamKind::Float { min, max, default } => {
                            format!("float {min}..={max}, default {default}")
                        }
                        ParamKind::Int { min, max, default } => {
                            format!("int {min}..={max}, default {default}")
                        }
                        ParamKind::Bool { default } => format!("bool, default {default}"),
                        ParamKind::Color { default } => format!("color #rrggbb, default {default}"),
                        ParamKind::Enum { variants, default } => {
                            format!("enum [{}], default {default}", variants.join("|"))
                        }
                        ParamKind::Text { default } => format!("text, default \"{default}\""),
                    };
                    println!("    {:<14} {:<48} {}", p.name, range, p.doc);
                }
            }
            if let Some(example) = glaze_core::nodes::node_example(spec.id) {
                println!("  example: {example}");
            }
        }
        if matched.len() > 1 {
            println!(
                "\n{} of {} node types shown. Use --json for machine readable output.",
                matched.len(),
                all.len()
            );
        }
    } else {
        println!("{:<16} {:<11} {}", "ID", "CATEGORY", "DESCRIPTION");
        for spec in &matched {
            let mut doc: String = spec.doc.chars().take(88).collect();
            if spec.doc.chars().count() > 88 {
                doc.push_str("...");
            }
            println!("{:<16} {:<11} {}", spec.id, spec.category.as_str(), doc);
        }
        println!("\n{} node types. Run `glaze nodes <query> --full` for parameters, or `glaze nodes --markdown` for the full reference.", all.len());
    }
    Ok(0)
}

fn layer_mask_arg(text: Option<&str>) -> Result<Option<Option<glaze_core::graph::PortRef>>> {
    match text {
        None => Ok(None),
        Some(t) if t.trim().eq_ignore_ascii_case("none") => Ok(Some(None)),
        Some(t) => Ok(Some(Some(layers::parse_mask(t)?))),
    }
}

fn cmd_layer(args: LayerArgs) -> Result<i32> {
    match args.command {
        LayerCommand::List { file, json } => {
            let project = load_project(&file)?;
            if json {
                let value = serde_json::to_value(&project.layers)
                    .map_err(|e| GlazeError::io(format!("cannot serialize layers: {e}")))?;
                println!("{}", serde_json::to_string_pretty(&serde_json::json!({"path": file.display().to_string(), "count": project.layers.len(), "layers": value})).unwrap());
                return Ok(0);
            }
            if project.layers.is_empty() {
                println!("{}: no layers (base material only).", file.display());
                return Ok(0);
            }
            println!(
                "{}: {} layer(s), base material '{}'",
                file.display(),
                project.layers.len(),
                project
                    .base_material_node()
                    .map(|n| n.id.as_str())
                    .unwrap_or("-")
            );
            for (i, l) in project.layers.iter().enumerate() {
                let flags = [
                    if l.muted { "muted" } else { "" },
                    if l.solo { "solo" } else { "" },
                ]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(",");
                let mask = l
                    .mask
                    .as_ref()
                    .map(|m| format!("{}.{}", m.from_node, m.from_port))
                    .unwrap_or_else(|| "-".to_string());
                println!(
                    "{:>2}. {:<14} {:<16} material={} mode={} opacity={:.2} mask={}{}",
                    i,
                    l.id,
                    l.label(),
                    l.material,
                    l.mode,
                    l.opacity,
                    mask,
                    if flags.is_empty() {
                        String::new()
                    } else {
                        format!(" [{flags}]")
                    }
                );
            }
            Ok(0)
        }
        LayerCommand::Add {
            file,
            id,
            name,
            material,
            mode,
            opacity,
            mask,
        } => {
            let mut project = load_project(&file)?;
            let mask = layer_mask_arg(mask.as_deref())?.flatten();
            let name = name.unwrap_or_else(|| id.clone());
            let layer: Layer = match &material {
                Some(mat) => {
                    layers::add_layer(&mut project, &id, &name, mat, &mode, opacity, mask)?
                }
                None => layers::add_starter_layer(&mut project, &id, &name, &mode, opacity, mask)?,
            };
            project.validate_strict()?;
            save_project(&file, &project)?;
            let json = serde_json::to_value(&layer)
                .map_err(|e| GlazeError::io(format!("cannot serialize layer: {e}")))?;
            println!(
                "Added layer '{}' (material '{}', mode {}, opacity {:.2}) to {}; saved {}",
                layer.id,
                layer.material,
                layer.mode,
                layer.opacity,
                file.display(),
                json
            );
            Ok(0)
        }
        LayerCommand::Remove { file, id } => {
            let mut project = load_project(&file)?;
            let removed = layers::remove_layer(&mut project, &id)?;
            project.validate_strict()?;
            save_project(&file, &project)?;
            println!(
                "Removed layer '{}' (material '{}') from {}; {} layer(s) remain.",
                removed.id,
                removed.material,
                file.display(),
                project.layers.len()
            );
            Ok(0)
        }
        LayerCommand::Reorder { file, id, index } => {
            let mut project = load_project(&file)?;
            layers::reorder_layer(&mut project, &id, index)?;
            project.validate_strict()?;
            save_project(&file, &project)?;
            println!(
                "Moved layer '{}' to index {} in {} (stack: {}).",
                id,
                index,
                file.display(),
                project
                    .layers
                    .iter()
                    .map(|l| l.id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            Ok(0)
        }
        LayerCommand::Set {
            file,
            id,
            name,
            mode,
            opacity,
            mask,
            muted,
            solo,
        } => {
            let mut project = load_project(&file)?;
            let mask = layer_mask_arg(mask.as_deref())?;
            let patch = LayerPatch {
                name,
                mode,
                opacity,
                mask,
                muted,
                solo,
            };
            let layer = layers::set_layer(&mut project, &id, patch)?;
            project.validate_strict()?;
            save_project(&file, &project)?;
            println!(
                "Updated layer '{}' (mode {}, opacity {:.2}, muted {}, solo {}) in {}.",
                layer.id,
                layer.mode,
                layer.opacity,
                layer.muted,
                layer.solo,
                file.display()
            );
            Ok(0)
        }
    }
}

#[derive(Args)]
struct ExportArgs {
    /// Project file (.glaze)
    file: PathBuf,
    /// Output folder for exported maps and manifest.json
    #[arg(long)]
    out: PathBuf,
    /// Target layout: generic, unity, unreal, gltf or usd
    #[arg(long, default_value = "generic")]
    target: String,
    /// Image format: png8, png16, exr-half, exr-float, tiff8 or tiff16 (exr = exr-half, tiff = tiff8)
    #[arg(long, default_value = "png8")]
    format: String,
    /// Colour space: auto (basecolor and ao sRGB, data linear), linear or srgb
    #[arg(long, default_value = "auto")]
    color_space: String,
    /// Square map size in pixels (default: project resolution)
    #[arg(long)]
    size: Option<usize>,
    /// Comma separated maps: basecolor,height,normal,roughness,metallic,ao,orm (default: all)
    #[arg(long)]
    maps: Option<String>,
    /// Write a portable material description (glTF .gltf JSON or USD .usda); USD always writes .usda
    #[arg(long)]
    material: bool,
    /// Normal convention for the generic target: opengl or directx (engine targets override this)
    #[arg(long, default_value = "opengl")]
    normal: String,
    /// Print the export manifest as JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct ImportArgs {
    /// Material description written by Glaze (.gltf or .usda)
    file: PathBuf,
    /// Output .glaze starter project
    #[arg(long)]
    out: PathBuf,
    /// Override the imported material name
    #[arg(long)]
    name: Option<String>,
    /// Print the parsed material description as JSON
    #[arg(long)]
    json: bool,
}

fn cmd_export(args: ExportArgs) -> Result<i32> {
    let target = ExportTarget::parse(&args.target)?;
    let format = ImageFormat::parse(&args.format)?;
    let color_space = ColorSpaceMode::parse(&args.color_space)?;
    let normal = NormalConvention::parse(&args.normal)?;
    let selected: Vec<String> = match &args.maps {
        Some(list) => list
            .split(',')
            .map(|m| m.trim().to_ascii_lowercase())
            .filter(|m| !m.is_empty())
            .collect(),
        None => glaze_core::MAP_KEYS.iter().map(|k| k.to_string()).collect(),
    };
    if selected.is_empty() {
        return Err(GlazeError::usage("select at least one map with --maps"));
    }
    let selected_refs: Vec<&str> = selected.iter().map(|s| s.as_str()).collect();
    let project = load_validated(&args.file)?;
    let t0 = Instant::now();
    let ev = evaluate(&project, args.size)?;
    let t_eval = t0.elapsed();
    let req = ExportRequest {
        target,
        format,
        color_space,
        normal_convention: normal,
        selected: &selected_refs,
        material: args.material,
    };
    let t1 = Instant::now();
    let report =
        interchange::export_target(&ev.material, &project.name, project.seed, &args.out, &req)?;
    let t_export = t1.elapsed();
    if args.json {
        let out = serde_json::json!({
            "out_dir": args.out.display().to_string(),
            "eval_seconds": t_eval.as_secs_f64(),
            "export_seconds": t_export.as_secs_f64(),
            "report": report,
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        return Ok(0);
    }
    println!(
        "Exported \"{}\" at {}x{} to {} in {:.2}s (eval) + {:.2}s (export).",
        project.name,
        ev.resolution,
        ev.resolution,
        args.out.display(),
        t_eval.as_secs_f32(),
        t_export.as_secs_f32()
    );
    println!(
        "Target: {}   format: {}   colour space: {}   normal: {}",
        report.target, report.image_format, report.color_space, report.normal_convention
    );
    for f in &report.files {
        println!(
            "  {:<34} {:<6} {}-bit {:<7} {}x{}",
            f.file, f.channels, f.bit_depth, f.color_space, f.width, f.height
        );
    }
    if !report.material_file.is_empty() {
        println!("  {}", report.material_file);
    }
    println!("  manifest.json");
    Ok(0)
}

fn cmd_import(args: ImportArgs) -> Result<i32> {
    let project = interchange::import_material(&args.file, &args.out, args.name.as_deref())?;
    if args.json {
        let desc = interchange::read_material_description(&args.file)?;
        println!("{}", serde_json::to_string_pretty(&desc).unwrap());
    } else {
        println!(
            "Imported material \"{}\" from {} as starter project {} ({} nodes, {} layers).",
            project.name,
            args.file.display(),
            args.out.display(),
            project.nodes.len(),
            project.layers.len()
        );
    }
    Ok(0)
}

fn cmd_render(args: RenderArgs) -> Result<i32> {
    let depth = check_bit_depth(args.bit_depth)?;
    let conv = NormalConvention::parse(&args.normal)?;
    let project = load_validated(&args.file)?;
    let t0 = Instant::now();
    let ev = evaluate(&project, args.size)?;
    let t_eval = t0.elapsed();
    let manifest = export::export_map_set(
        &ev.material,
        &project.name,
        project.seed,
        &args.out,
        depth,
        conv,
    )?;
    let mut lit_info = None;
    if !args.no_previews {
        let t1 = Instant::now();
        let preview = glaze_render::write_preview_png(
            &args.out.join("preview_lit.png"),
            &ev.material,
            conv,
            args.preview_size,
            args.preview_size,
        )?;
        lit_info = Some((preview.info, t1.elapsed()));
    }
    println!(
        "Rendered \"{}\" at {}x{} in {:.2}s (eval).",
        project.name,
        ev.resolution,
        ev.resolution,
        t_eval.as_secs_f32()
    );
    println!("Output: {}", args.out.display());
    println!(
        "Normal convention: {}   data bit depth: {}",
        conv.as_str(),
        depth
    );
    for m in &manifest.files {
        println!(
            "  {:<12} {:<10} {}-bit {:<6} {}x{}",
            m.file, m.color_space, m.bit_depth, m.channels, m.width, m.height
        );
    }
    println!(
        "  preview_tiled.png  2x2 tiled base colour ({}x{})",
        ev.resolution * 2,
        ev.resolution * 2
    );
    if let Some((info, dt)) = lit_info {
        println!(
            "  preview_lit.png    {}x{} lit PBR preview via wgpu in {:.2}s ({})",
            args.preview_size,
            args.preview_size,
            dt.as_secs_f32(),
            info.summary()
        );
        if info.is_software() {
            println!("  note: the wgpu adapter is a software rasteriser; no hardware GPU acceleration was used.");
        }
    }
    println!("  manifest.json");
    Ok(0)
}

fn cmd_preview(args: PreviewArgs) -> Result<i32> {
    let conv = NormalConvention::parse(&args.normal)?;
    let project = load_validated(&args.file)?;
    match args.mode {
        PreviewMode::Lit => {
            let ev = evaluate(&project, args.size)?;
            let preview = glaze_render::write_preview_png(
                &args.out,
                &ev.material,
                conv,
                args.preview_size,
                args.preview_size,
            )?;
            println!(
                "wrote {} ({}x{}, lit PBR preview, {})",
                args.out.display(),
                args.preview_size,
                args.preview_size,
                preview.info.summary()
            );
            if preview.info.is_software() {
                println!("note: the wgpu adapter is a software rasteriser; no hardware GPU acceleration was used.");
            }
        }
        PreviewMode::Tiled => {
            let map = args.map.as_str();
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
                return Err(GlazeError::usage(format!("unknown map '{map}'; choose basecolor, height, normal, roughness, metallic, ao or orm")));
            }
            let ev = evaluate(&project, args.size)?;
            let normal;
            let img = if map == "normal" {
                normal = export::normal_for_convention(&ev.material, conv);
                &normal
            } else {
                ev.material.map(map).unwrap()
            };
            let tiled = img.tiled(2);
            let force_rgb8 = map == "basecolor";
            let bytes = export::encode_png(&tiled, if force_rgb8 { 8 } else { 8 }, force_rgb8)?;
            export::write_bytes(&args.out, &bytes)?;
            println!(
                "wrote {} ({}x{}, 2x2 tiled {}, 8-bit)",
                args.out.display(),
                tiled.width,
                tiled.height,
                map
            );
        }
    }
    Ok(0)
}

fn cmd_tile_check(args: TileCheckArgs) -> Result<i32> {
    let project = load_validated(&args.file)?;
    let ev = evaluate(&project, args.size)?;
    let reports = tile_check_maps(&ev.material);
    let seamless = all_seamless(&reports);
    if args.json {
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({"path": args.file.display().to_string(), "map_resolution": ev.resolution, "seamless": seamless, "maps": reports})).unwrap());
    } else {
        println!(
            "Tile check: \"{}\" at {}x{}",
            project.name, ev.resolution, ev.resolution
        );
        println!(
            "{:<10} {:>9} {:>9} {:>9} {:>9} {:>7} {:>7}  {}",
            "map", "seam_x", "seam_y", "inner_x", "inner_y", "ratio_x", "ratio_y", "result"
        );
        for r in &reports {
            println!(
                "{:<10} {:>9.5} {:>9.5} {:>9.5} {:>9.5} {:>7.2} {:>7.2}  {}",
                r.name,
                r.seam_x,
                r.seam_y,
                r.interior_x,
                r.interior_y,
                r.ratio_x,
                r.ratio_y,
                if r.seamless { "PASS" } else { "SEAM" }
            );
        }
        println!(
            "{}",
            if seamless {
                "PASS: all maps tile seamlessly."
            } else {
                "FAIL: at least one map has a seam."
            }
        );
    }
    Ok(if seamless { 0 } else { 1 })
}

fn cmd_presets(write: Option<PathBuf>, json: bool) -> Result<i32> {
    if let Some(dir) = write {
        std::fs::create_dir_all(&dir)
            .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", dir.display())))?;
        for p in PRESETS {
            let project = load_preset(p.id).expect("embedded preset parses");
            let path = dir.join(p.file);
            save_project(&path, &project)?;
            println!("wrote {} ({} nodes)", path.display(), project.nodes.len());
        }
        return Ok(0);
    }
    if json {
        let arr: Vec<_> = PRESETS
            .iter()
            .map(|p| {
                let project = load_preset(p.id).expect("embedded preset parses");
                serde_json::json!({"id": p.id, "name": p.name, "summary": p.summary, "file": p.file, "resolution": project.resolution, "seed": project.seed, "nodes": project.nodes.len(), "connections": project.connections.len()})
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({"count": arr.len(), "presets": arr}))
                .unwrap()
        );
        return Ok(0);
    }
    println!(
        "{:<14} {:<15} {:>5} {:>5}  {}",
        "ID", "NAME", "NODES", "CONNS", "SUMMARY"
    );
    for p in PRESETS {
        let project = load_preset(p.id).expect("embedded preset parses");
        println!(
            "{:<14} {:<15} {:>5} {:>5}  {}",
            p.id,
            p.name,
            project.nodes.len(),
            project.connections.len(),
            p.summary
        );
    }
    println!("\n{} built-in presets. `glaze presets --write DIR` exports the .glaze files; `glaze new out.glaze --preset ID` starts from one.", PRESETS.len());
    Ok(0)
}

#[derive(Default)]
struct BatchSummary {
    ok: usize,
    failed: usize,
}

fn cmd_batch(jobs_path: &Path) -> Result<i32> {
    let text = std::fs::read_to_string(jobs_path)
        .map_err(|e| GlazeError::io(format!("cannot read '{}': {e}", jobs_path.display())))?;
    let doc: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| GlazeError::parse(format!("batch job file is not valid JSON: {e}")))?;
    let jobs = doc.get("jobs").and_then(|v| v.as_array()).ok_or_else(|| {
        GlazeError::validation("batch job file must be an object with a 'jobs' array")
    })?;
    if jobs.is_empty() {
        return Err(GlazeError::validation("batch job file has no jobs"));
    }
    let base = jobs_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let resolve = |p: &str| -> PathBuf {
        let pb = PathBuf::from(p);
        if pb.is_absolute() {
            pb
        } else {
            base.join(pb)
        }
    };
    let mut summary = BatchSummary::default();
    for (i, job) in jobs.iter().enumerate() {
        let op = job.get("op").and_then(|v| v.as_str()).unwrap_or("");
        let label = format!("job {} ({})", i + 1, op);
        let outcome = run_batch_job(job, op, &resolve);
        match outcome {
            Ok(msg) => {
                summary.ok += 1;
                println!("[ok] {label}: {msg}");
            }
            Err(e) => {
                summary.failed += 1;
                eprintln!("[fail] {label}: {}", e.one_line());
            }
        }
    }
    println!(
        "Batch finished: {} ok, {} failed, {} total.",
        summary.ok,
        summary.failed,
        summary.ok + summary.failed
    );
    Ok(if summary.failed == 0 { 0 } else { 1 })
}

fn job_str<'a>(job: &'a serde_json::Value, key: &str) -> Result<&'a str> {
    job.get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| GlazeError::usage(format!("missing string field '{key}'")))
}

fn job_opt_usize(job: &serde_json::Value, key: &str) -> Result<Option<usize>> {
    match job.get(key) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(v) => v.as_u64().map(|n| Some(n as usize)).ok_or_else(|| {
            GlazeError::usage(format!("field '{key}' must be a non-negative integer"))
        }),
    }
}

fn run_batch_job(
    job: &serde_json::Value,
    op: &str,
    resolve: &dyn Fn(&str) -> PathBuf,
) -> Result<String> {
    match op {
        "render" | "export" => {
            let project_path = resolve(job_str(job, "project")?);
            let out = resolve(job_str(job, "out")?);
            let depth =
                check_bit_depth(job.get("bit_depth").and_then(|v| v.as_u64()).unwrap_or(8) as u8)?;
            let conv = NormalConvention::parse(
                job.get("normal")
                    .and_then(|v| v.as_str())
                    .unwrap_or("opengl"),
            )?;
            let no_previews = job
                .get("previews")
                .and_then(|v| v.as_bool())
                .map(|b| !b)
                .unwrap_or(false);
            let preview_size = job
                .get("preview_size")
                .and_then(|v| v.as_u64())
                .unwrap_or(768) as u32;
            let project = load_validated(&project_path)?;
            let ev = evaluate(&project, job_opt_usize(job, "size")?)?;
            let manifest = export::export_map_set(
                &ev.material,
                &project.name,
                project.seed,
                &out,
                depth,
                conv,
            )?;
            let mut msg = format!(
                "{} maps -> {} ({}x{}, {} normal)",
                manifest.files.len(),
                out.display(),
                ev.resolution,
                ev.resolution,
                conv.as_str()
            );
            if !no_previews {
                let preview = glaze_render::write_preview_png(
                    &out.join("preview_lit.png"),
                    &ev.material,
                    conv,
                    preview_size,
                    preview_size,
                )?;
                msg.push_str(&format!(", lit preview {}", preview.info.summary()));
            }
            Ok(msg)
        }
        "preview" => {
            let project_path = resolve(job_str(job, "project")?);
            let out = resolve(job_str(job, "out")?);
            let conv = NormalConvention::parse(
                job.get("normal")
                    .and_then(|v| v.as_str())
                    .unwrap_or("opengl"),
            )?;
            let psize = job
                .get("preview_size")
                .and_then(|v| v.as_u64())
                .unwrap_or(768) as u32;
            let project = load_validated(&project_path)?;
            let ev = evaluate(&project, job_opt_usize(job, "size")?)?;
            let preview = glaze_render::write_preview_png(&out, &ev.material, conv, psize, psize)?;
            Ok(format!(
                "{}x{} lit preview -> {} ({})",
                psize,
                psize,
                out.display(),
                preview.info.summary()
            ))
        }
        "tile-check" => {
            let project_path = resolve(job_str(job, "project")?);
            let project = load_validated(&project_path)?;
            let ev = evaluate(&project, job_opt_usize(job, "size")?)?;
            let reports = tile_check_maps(&ev.material);
            if all_seamless(&reports) {
                Ok(format!(
                    "all {} maps seamless at {}x{}",
                    reports.len(),
                    ev.resolution,
                    ev.resolution
                ))
            } else {
                let bad: Vec<&str> = reports
                    .iter()
                    .filter(|r| !r.seamless)
                    .map(|r| r.name.as_str())
                    .collect();
                Err(GlazeError::validation(format!(
                    "seam detected in maps: {}",
                    bad.join(", ")
                )))
            }
        }
        "graph" => {
            let project_path = resolve(job_str(job, "project")?);
            let out = resolve(job_str(job, "out")?);
            let project = load_validated(&project_path)?;
            let (w, h) = write_graph_png(&project, &out)?;
            Ok(format!("graph illustration {w}x{h} -> {}", out.display()))
        }
        other => Err(GlazeError::usage(format!(
            "unknown op '{other}'; supported ops: render, export, preview, tile-check, graph"
        ))),
    }
}

fn cmd_bench(sizes: &str, presets: Option<&str>, preview_size: u32, json: bool) -> Result<i32> {
    let sizes: Vec<usize> = sizes
        .split(',')
        .map(|s| {
            s.trim()
                .parse::<usize>()
                .map_err(|_| GlazeError::usage(format!("invalid size '{s}'")))
        })
        .collect::<Result<Vec<_>>>()?;
    let projects: Vec<(String, Project)> = match presets {
        Some(list) => list
            .split(',')
            .map(|id| {
                let id = id.trim();
                load_preset(id)
                    .map(|p| (id.to_string(), p))
                    .ok_or_else(|| GlazeError::not_found(format!("unknown preset '{id}'")))
            })
            .collect::<Result<Vec<_>>>()?,
        None => PRESETS
            .iter()
            .map(|p| (p.id.to_string(), load_preset(p.id).unwrap()))
            .collect(),
    };
    // Warm up wgpu once so shader/pipeline setup is not charged to the first preview.
    let warm = evaluate(&projects[0].1, Some(64))?;
    let warm_info =
        glaze_render::render_lit_preview(&warm.material, NormalConvention::OpenGl, 64, 64)?.info;

    let mut rows = Vec::new();
    for (id, project) in &projects {
        for &size in &sizes {
            let t0 = Instant::now();
            let ev = evaluate(project, Some(size))?;
            let eval_s = t0.elapsed().as_secs_f64();
            let t1 = Instant::now();
            let _ = glaze_render::render_lit_preview(
                &ev.material,
                NormalConvention::OpenGl,
                preview_size,
                preview_size,
            )?;
            let preview_s = t1.elapsed().as_secs_f64();
            rows.push(serde_json::json!({
                "preset": id,
                "resolution": size,
                "evaluate_seconds": (eval_s * 1000.0).round() / 1000.0,
                "lit_preview_seconds": (preview_s * 1000.0).round() / 1000.0,
                "preview_size": preview_size,
                "nodes": project.nodes.len(),
                "connections": project.connections.len()
            }));
        }
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({
            "renderer": {"adapter": warm_info.adapter, "backend": warm_info.backend, "device_type": warm_info.device_type, "software": warm_info.is_software()},
            "rows": rows
        })).unwrap());
    } else {
        println!(
            "Glaze {} benchmark (single-threaded CPU evaluation + wgpu lit preview)",
            glaze_core::VERSION
        );
        println!(
            "wgpu adapter: {} (backend {}, device type {})",
            warm_info.adapter, warm_info.backend, warm_info.device_type
        );
        if warm_info.is_software() {
            println!("NOTE: this is a software rasteriser, not hardware GPU acceleration.");
        }
        println!();
        println!(
            "{:<14} {:>6} {:>12} {:>16}  {}",
            "preset", "size", "eval (ms)", "lit preview (ms)", "nodes/conns"
        );
        for (id, project) in &projects {
            for &size in &sizes {
                let row = rows
                    .iter()
                    .find(|r| r["preset"] == *id && r["resolution"] == size as u64)
                    .unwrap();
                println!(
                    "{:<14} {:>6} {:>12.1} {:>16.1}  {} / {}",
                    id,
                    size,
                    row["evaluate_seconds"].as_f64().unwrap() * 1000.0,
                    row["lit_preview_seconds"].as_f64().unwrap() * 1000.0,
                    project.nodes.len(),
                    project.connections.len()
                );
            }
        }
        println!("\nLit preview size: {preview_size}x{preview_size}. Timings are single runs on this machine; see docs/PERFORMANCE.md for the benchmark VM and limits.");
    }
    Ok(0)
}
