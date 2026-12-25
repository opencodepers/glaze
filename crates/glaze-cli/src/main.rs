#![allow(
    clippy::print_literal,
    clippy::if_same_then_else,
    clippy::useless_format
)]
#![allow(clippy::result_large_err)]
//! `glaze`: command line interface for the Glaze procedural material studio.

use clap::{Args, Parser, Subcommand, ValueEnum};
use glaze_core::animation::apply_animation;
use glaze_core::batch::{self, BatchJobStatus};
use glaze_core::builtin_library;
use glaze_core::error::{GlazeError, Result};
use glaze_core::eval::{evaluate_auto, EvalDevice, IncrementalEvaluator};
use glaze_core::export::{self, ExportPreset, NormalConvention};
use glaze_core::graph::{
    load_project, load_validated, project_to_json, save_project, Layer, Project,
};
use glaze_core::graphviz::{graph_svg, write_graph_png};
use glaze_core::groups::{create_group, expand_groups, GROUP_NODE_TYPE};
use glaze_core::interchange::{self, ColorSpaceMode, ExportRequest, ExportTarget, ImageFormat};
use glaze_core::layers::{self, LayerPatch};
use glaze_core::library::{self, LibraryKind};
use glaze_core::nodes::{
    node_reference_markdown, node_spec, node_specs, node_to_json, NodeCategory, ParamInfo, PortInfo,
};
use glaze_core::plugins::{
    active_registry, default_plugins_dir, validate_plugin_file, NodeLookup, PluginRegistry,
    PluginSpec,
};
use glaze_core::presets::{load_preset, starter_project, PRESETS};
use glaze_core::reuse::{self, PresetKind};
use glaze_core::tile::{all_seamless, tile_check_maps};
use glaze_render::mesh::{export_mesh_gltf, export_mesh_obj, MeshExportReport};
use glaze_render::{Preview3dSettings, PreviewEnvironment, PreviewMesh};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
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
    /// Folder for streamed evaluation spill files at 2048 px and above on CPU
    /// (fallback: GLAZE_SPILL_DIR, then the system temp folder)
    #[arg(long, global = true, value_name = "DIR")]
    spill_dir: Option<PathBuf>,
    /// CPU threads for parallel graph evaluation inside one job (fallback: GLAZE_THREADS, then CPU count)
    #[arg(long, global = true, value_name = "N")]
    threads: Option<usize>,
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
    /// Migrate a v1, v2, v3, v4 or v5 .glaze project losslessly to format v6
    Migrate {
        /// Project file (.glaze)
        file: PathBuf,
        /// Write the migrated format v6 project here
        #[arg(long)]
        out: Option<PathBuf>,
        /// Overwrite the input file with format v6
        #[arg(long)]
        in_place: bool,
        /// Print JSON summary
        #[arg(long)]
        json: bool,
    },
    /// Show or draw the node graph, tidy it, list unused nodes or collapse a selection
    Graph(GraphArgs),
    /// Browse or search the node library, or print the node reference
    Nodes(NodesArgs),
    /// Inspect or edit the material layer stack (add, remove, reorder, blend mode, opacity, mask)
    Layer(LayerArgs),
    /// Flatten a whole layer stack into plain wired graph nodes (v3.8.0)
    Layers(LayersArgs),
    /// Render a full PBR map set (PNG + manifest + previews)
    Render(RenderArgs),
    /// Export engine-ready maps and an optional portable material (Unity, Unreal, glTF, USD, generic)
    Export(ExportArgs),
    /// Read a Glaze glTF or USD material description back into a .glaze project wired with image nodes
    Import(ImportArgs),
    /// Render a preview PNG: lit PBR preview (wgpu), 2x2 tiled map or real 3D PBR mesh preview
    Preview(PreviewArgs),
    /// Export the graph channel set (base colour, roughness, metallic, height, normal) as loose PNGs or one packed ZIP
    Channels(ChannelsArgs),
    /// One-click engine preset export: unity, unreal or gltf with base colour, normal and packed ORM (1024/2048/4096)
    Preset(PresetArgs),
    /// Bake a PBR texture set (basecolor, normal, roughness, metalness, ao) at 256/512/1024/2048 px as PNG and tiled EXR
    Bake(BakeArgs),
    /// Render the project's custom packed RGBA map (or override channels) to a PNG
    ChannelPack(ChannelPackArgs),
    /// Bake the five PBR maps into an OBJ mesh UV layout with padding, island dilation and optional cage projection
    BakeMesh(BakeMeshArgs),
    /// Save, list, apply, export and import reusable material and graph presets
    Reuse(ReuseArgs),
    /// Render the channel set on a 3D mesh (sphere, plane, cube) with wgpu PBR shading and displacement
    Preview3d(Preview3dArgs),
    /// Export a displaced 3D mesh (OBJ + MTL or glTF 2.0) with its PBR material and textures
    Mesh(MeshArgs),
    /// Bake real 3D mesh ambient occlusion from a Wavefront OBJ with a BVH ray test
    MeshAo(MeshAoArgs),
    /// Render a keyframed timeline animation to a PNG sequence, MP4 and looping GIF, or play frames in 3D
    Animate(AnimateArgs),
    /// Check that all PBR maps tile seamlessly across their edges
    TileCheck(TileCheckArgs),
    /// Seam proof: real edge continuity error for exported maps
    Check(CheckArgs),
    /// Histogram and summary statistics for rendered PBR maps
    Histogram(HistogramArgs),
    /// List, save, apply and remove named export presets stored in a .glaze project
    #[command(name = "export-preset")]
    ExportPresetCmd(ExportPresetArgs),
    /// Scan, list, search, render thumbnails and export material library entries
    Library(LibraryArgs),
    /// Run a batch of jobs: `batch run <jobs.json> [--jobs N]`, `batch validate <jobs.json>`, or legacy `<jobs.json>`
    Batch(BatchArgs),
    /// Run a job file as a headless worker with a stable report for remote farms
    Worker(WorkerArgs),
    /// Run the MCP server on stdio
    Mcp,
    /// Print the MCP tool reference (docs/MCP.md)
    McpDocs {
        /// Write to a file instead of stdout
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Inspect, validate, install, remove and create declarative plugins
    Plugins(PluginsArgs),
    /// List, create and expand saved node groups
    Groups(GroupsArgs),
    /// Install, list and remove material/node preset packs, and apply node or material presets
    Pack(PacksArgs),
    /// Install, list, enable, disable and remove cross-project plugin packs
    Packs(PacksAltArgs),
    /// Run, inspect and validate a resumable batch render queue
    Queue(QueueArgs),
    /// Inspect or clear the on-disk image decode and incremental node caches
    Cache(CacheArgs),
    /// Turn material prompts into valid editable graphs and variants (offline local recipe engine)
    Design(DesignArgs),
    /// List, validate, install, remove, export, save and pack declarative design recipes
    Recipes(RecipesArgs),
    /// List built-in material presets or write them to a folder
    Presets {
        /// Write every preset .glaze file into this folder
        #[arg(long)]
        write: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Profile every node with the real CPU evaluator and report hotspots (v3.9.0)
    Profile(ProfileArgs),
    /// Evaluate a project once or across repeated passes with the incremental cache
    Eval {
        /// Project file (.glaze)
        file: PathBuf,
        /// Output resolution override (64..=4096)
        #[arg(long)]
        size: Option<usize>,
        /// Reuse cached node outputs across repeated passes and report cache hits
        #[arg(long)]
        incremental: bool,
        /// Evaluation device: auto (GPU when a hardware adapter and supported graph exist), cpu or gpu
        #[arg(long)]
        device: Option<String>,
        /// Number of passes with the incremental cache (default 2: cold + warm)
        #[arg(long, default_value_t = 2)]
        repeat: u32,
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
struct DesignArgs {
    /// Material prompt, for example "rusty iron plate", "rusty iron with brass rivets" or "wet slate with moss"
    prompt: Option<String>,
    /// Batch design: read one prompt per line (blank lines and # comments are skipped)
    #[arg(long)]
    file: Option<PathBuf>,
    /// Number of variants to generate (1..=8)
    #[arg(long, default_value_t = 3)]
    variants: usize,
    /// Master seed for deterministic variants
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// Output folder (default: out/design/<prompt-slug> for one prompt, out/design for --file)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Render each generated variant map set on CPU
    #[arg(long)]
    render: bool,
    /// Square render size for --render (default: project resolution)
    #[arg(long)]
    size: Option<usize>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct RecipesArgs {
    #[command(subcommand)]
    command: RecipesCommand,
}

#[derive(Subcommand)]
#[command(rename_all = "kebab-case")]
enum RecipesCommand {
    /// List built-in and user-supplied recipes, plus skipped bad specs with reasons
    List {
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Validate one glaze-recipe v1 JSON file strictly
    Validate {
        /// Recipe JSON file
        path: PathBuf,
    },
    /// Validate and install one recipe into the active recipes folder
    Install {
        /// Recipe JSON file
        path: PathBuf,
    },
    /// Remove one installed user recipe (built-ins cannot be removed)
    Remove {
        /// Recipe id
        id: String,
    },
    /// Export a built-in template or installed user recipe to a folder
    Export {
        /// Recipe id
        id: String,
        /// Output folder
        #[arg(long)]
        out: PathBuf,
    },
    /// Save a .glaze graph as a validated glaze-recipe v1 JSON file
    Save {
        /// Project file to save as a recipe
        project: PathBuf,
        /// Recipe display name (default: project name)
        #[arg(long)]
        name: Option<String>,
        /// Explicit recipe id (default: derived from the name)
        #[arg(long)]
        id: Option<String>,
        /// Material keywords, comma separated (default: words from the name)
        #[arg(long)]
        keywords: Option<String>,
        /// One-line recipe summary
        #[arg(long)]
        summary: Option<String>,
        /// Recipe folder (default: active recipes folder)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Generate N deterministic variations of a recipe, perturbing only declared parameters
    Vary {
        /// Recipe JSON file, built-in id or installed recipe id
        file: String,
        /// Number of variations (1..=64)
        #[arg(long)]
        count: usize,
        /// Base seed; each variation derives a deterministic seed from it
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Output folder for variation-NN folders and variations.json
        #[arg(long)]
        out: PathBuf,
        /// Also render all PBR maps and tiled preview for each variation
        #[arg(long)]
        render: bool,
        /// Skip variations whose output exists and matches its recorded hash
        #[arg(long)]
        resume: bool,
        /// Print JSON report
        #[arg(long)]
        json: bool,
    },
    /// Export recipe JSON files as one recipe pack zip with a pack.json manifest
    Pack {
        /// Recipe JSON files to include
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Destination pack zip
        #[arg(long)]
        out: PathBuf,
        /// Pack display name (default: output file stem)
        #[arg(long)]
        name: Option<String>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Validate and install every recipe from a recipe pack zip
    Unpack {
        /// Recipe pack zip
        pack: PathBuf,
        /// Target recipe folder (default: active recipes folder)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args)]
struct LibraryArgs {
    #[command(subcommand)]
    command: LibraryCommand,
}

#[derive(Subcommand)]
#[command(rename_all = "kebab-case")]
enum LibraryCommand {
    /// Scan a folder recursively and index presets, projects and saved groups
    Scan {
        /// Folder to scan recursively for .glaze projects
        dir: PathBuf,
        /// Library cache folder (default: --library, GLAZE_LIBRARY_DIR, .glaze-library)
        #[arg(long)]
        library: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// List or search indexed library entries in deterministic order
    List {
        /// Library cache folder
        #[arg(long)]
        library: Option<PathBuf>,
        /// Search text over name, description, tags, preset and group source
        #[arg(long)]
        query: Option<String>,
        /// Filter by tag
        #[arg(long)]
        tag: Option<String>,
        /// Filter by category: preset, material or group
        #[arg(long)]
        category: Option<String>,
        /// Filter by preset id
        #[arg(long)]
        preset: Option<String>,
        /// Filter by group source (for example preset:terrain_material or a project path)
        #[arg(long)]
        group_source: Option<String>,
        /// Show only favourites
        #[arg(long)]
        favourite: bool,
        /// Show only entries with at least this many stars (1..=5)
        #[arg(long)]
        min_stars: Option<u8>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Rate (0..=5 stars) or favourite a library entry
    Rate {
        /// Library entry id
        id: String,
        /// Star rating 1..=5; 0 clears the rating
        #[arg(long)]
        stars: Option<u8>,
        /// Mark as favourite
        #[arg(long)]
        favourite: bool,
        /// Remove from favourites
        #[arg(long)]
        unfavourite: bool,
        /// Library cache folder
        #[arg(long)]
        library: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Export library entries as a portable folder pack
    PackExport {
        /// Library entry ids to include
        #[arg(required = true)]
        ids: Vec<String>,
        /// Destination pack folder
        #[arg(long)]
        out: PathBuf,
        /// Library cache folder
        #[arg(long)]
        library: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Import a library pack folder into a materials folder
    PackImport {
        /// Pack folder containing pack.json
        pack: PathBuf,
        /// Folder to write imported .glaze projects into
        #[arg(long)]
        into: PathBuf,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Watch a folder for .glaze changes, rescan and refresh thumbnails
    Watch {
        /// Source folder to watch recursively for .glaze projects
        dir: PathBuf,
        /// Library cache folder (default: --library, GLAZE_LIBRARY_DIR, .glaze-library)
        #[arg(long)]
        library: Option<PathBuf>,
        /// Poll interval in milliseconds (default 2000)
        #[arg(long, default_value_t = 2000)]
        interval_ms: u64,
        /// Scan once, print the result and exit (useful for scripts and tests)
        #[arg(long)]
        once: bool,
        /// Thumbnail edge size in pixels (minimum 64)
        #[arg(long)]
        size: Option<u32>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Render and cache real thumbnails for every indexed entry
    Thumbnails {
        /// Library cache folder
        #[arg(long)]
        library: Option<PathBuf>,
        /// Thumbnail edge size in pixels (minimum 64)
        #[arg(long)]
        size: Option<u32>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Browse, search and export the built-in v1.7.0 material library (26 finished graphs)
    Builtin {
        /// Search text over name, description, tags, category and id
        #[arg(long)]
        query: Option<String>,
        /// Filter by category: metals, wood, stone, fabric, terrain, glass, ceramic or organic
        #[arg(long)]
        category: Option<String>,
        /// Export one material id, or all matched materials when used without --id
        #[arg(long)]
        id: Option<String>,
        /// Write editable .glaze files into this folder
        #[arg(long)]
        out: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Export a library entry as a valid .glaze project into an output folder
    Export {
        /// Library entry id, for example preset:brick_wall or group:stone_base-...
        id: String,
        /// Destination folder
        #[arg(long)]
        out: PathBuf,
        /// Library cache folder
        #[arg(long)]
        library: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args)]
struct BatchArgs {
    /// `run <jobs.json> [--jobs N]`, `validate <jobs.json>`, or a legacy jobs JSON path
    #[arg(value_name = "ARGS", num_args = 0.., allow_hyphen_values = true, trailing_var_arg = true)]
    args: Vec<String>,
}

#[derive(Args)]
struct WorkerArgs {
    #[command(subcommand)]
    command: WorkerCommand,
}

#[derive(Subcommand)]
#[command(rename_all = "kebab-case")]
enum WorkerCommand {
    /// Run one job file headlessly, write a stable report and return a farm exit code
    Run {
        /// Batch job file (docs/BATCH.md schema)
        jobs: PathBuf,
        /// Parallel jobs to run at once (1..=64)
        #[arg(long = "jobs", default_value_t = 1)]
        workers: usize,
        /// Reuse ok jobs from the previous report when outputs still match
        #[arg(long)]
        resume: bool,
        /// Print [start]/[done] progress lines (suppressed with --json)
        #[arg(long)]
        progress: bool,
        /// Log folder (default: batch-logs/ next to the job file)
        #[arg(long)]
        logs: Option<PathBuf>,
        /// Disable per-job log files
        #[arg(long)]
        no_logs: bool,
        /// Write the report to this path instead of batch-report.json next to the job file
        #[arg(long)]
        report: Option<PathBuf>,
        /// Stable worker id echoed in the JSON summary and log prefix
        #[arg(long)]
        worker_id: Option<String>,
        /// Print a machine-readable JSON summary to stdout
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args)]
struct PluginsArgs {
    #[command(subcommand)]
    command: PluginsCommand,
}

#[derive(Subcommand)]
#[command(rename_all = "kebab-case")]
enum PluginsCommand {
    /// List installed plugins and plugin-supplied node types
    List {
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Strictly validate one plugin spec file
    Validate {
        /// Plugin spec JSON file
        path: PathBuf,
    },
    /// Validate a plugin spec and copy it into the plugins folder
    Install {
        /// Plugin spec JSON file
        path: PathBuf,
    },
    /// Remove an installed plugin by plugin id
    Remove {
        /// Plugin id, for example cudic_checker_tile
        id: String,
    },
    /// Write the shipped example plugin into a folder
    Example {
        /// Destination folder
        #[arg(long)]
        out: PathBuf,
    },
    /// List installed packs in the plugin registry with source, version and plugin load state
    PackList {
        /// Library folder (default: --library, GLAZE_LIBRARY_DIR, .glaze-library)
        #[arg(long)]
        library: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Strictly validate and install a pack folder (materials, groups, node presets and plugin specs)
    PackImport {
        /// Pack folder containing pack.json
        pack: PathBuf,
        /// Library folder (default: --library, GLAZE_LIBRARY_DIR, .glaze-library)
        #[arg(long)]
        library: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Export an installed pack to a portable folder with deterministic sorted files
    PackExport {
        /// Installed pack id, for example starter
        id: String,
        /// Empty output folder for the exported pack
        out: PathBuf,
        /// Library folder (default: --library, GLAZE_LIBRARY_DIR, .glaze-library)
        #[arg(long)]
        library: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args)]
struct GroupsArgs {
    #[command(subcommand)]
    command: GroupsCommand,
}

#[derive(Subcommand)]
#[command(rename_all = "kebab-case")]
enum GroupsCommand {
    /// List saved group definitions and group instances
    List {
        /// Project file (.glaze); omitted lists built-in presets that contain groups
        file: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Create a saved group from selected top-level nodes
    Create {
        /// Project file (.glaze)
        file: PathBuf,
        /// Comma separated or repeated top-level node ids to group
        #[arg(long = "select", value_delimiter = ',', required = true)]
        select: Vec<String>,
        /// Human readable group name
        #[arg(long)]
        name: String,
        /// Output .glaze file (default: overwrite the input file)
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Deterministically expand every group into a flat graph
    Expand {
        /// Project file (.glaze)
        file: PathBuf,
        /// Output .glaze file for the expanded graph
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Flatten group instances into plain nodes (nested groups included), keeping output identical
    Flatten {
        /// Project file (.glaze)
        file: PathBuf,
        /// Top-level group instance id to flatten; repeat for several. Omit to flatten every instance.
        #[arg(long = "node")]
        nodes: Vec<String>,
        /// Output .glaze file (default: overwrite the input file)
        #[arg(long)]
        out: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Rename a group definition
    Rename {
        /// Project file (.glaze)
        file: PathBuf,
        /// Group definition id
        group: String,
        /// New display name
        #[arg(long)]
        name: String,
        /// New description
        #[arg(long)]
        description: Option<String>,
        /// Output .glaze file (default: overwrite the input file)
        #[arg(long)]
        out: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Expose an internal port of a group definition as an input or output
    Expose {
        /// Project file (.glaze)
        file: PathBuf,
        /// Group definition id
        group: String,
        /// Internal node id inside the group
        #[arg(long)]
        node: String,
        /// Internal port name
        #[arg(long)]
        port: String,
        /// Expose as an output instead of an input
        #[arg(long)]
        output: bool,
        /// Exposed port name (default: internal port name, made unique)
        #[arg(long)]
        name: Option<String>,
        /// Output .glaze file (default: overwrite the input file)
        #[arg(long)]
        out: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Remove an exposed input or output from a group definition
    Unexpose {
        /// Project file (.glaze)
        file: PathBuf,
        /// Group definition id
        group: String,
        /// Exposed port name
        #[arg(long)]
        name: String,
        /// Target the exposed outputs instead of inputs
        #[arg(long)]
        output: bool,
        /// Output .glaze file (default: overwrite the input file)
        #[arg(long)]
        out: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Move an exposed input or output to a new position in its list
    Reorder {
        /// Project file (.glaze)
        file: PathBuf,
        /// Group definition id
        group: String,
        /// Exposed port name
        #[arg(long)]
        name: String,
        /// New zero-based position
        #[arg(long)]
        index: usize,
        /// Target the exposed outputs instead of inputs
        #[arg(long)]
        output: bool,
        /// Output .glaze file (default: overwrite the input file)
        #[arg(long)]
        out: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Dissolve a group definition: flatten its instances and remove the definition
    Dissolve {
        /// Project file (.glaze)
        file: PathBuf,
        /// Group definition id
        group: String,
        /// Output .glaze file (default: overwrite the input file)
        #[arg(long)]
        out: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args)]
struct PacksArgs {
    #[command(subcommand)]
    command: PacksCommand,
}

#[derive(Subcommand)]
#[command(rename_all = "kebab-case")]
enum PacksCommand {
    /// List installed packs and their material/node presets
    List {
        /// Library cache folder (default: --library, GLAZE_LIBRARY_DIR, .glaze-library)
        #[arg(long)]
        library: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Install a pack folder (pack.json plus projects) into the library
    Install {
        /// Pack folder containing pack.json
        pack: PathBuf,
        /// Library cache folder
        #[arg(long)]
        library: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Install the bundled starter pack (two material presets and two node presets)
    InstallStarter {
        /// Library cache folder
        #[arg(long)]
        library: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Remove an installed pack by id
    Remove {
        /// Pack id, for example starter
        id: String,
        /// Library cache folder
        #[arg(long)]
        library: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Apply a node preset (`pack-id/preset-id`) to a node in a project
    Apply {
        /// Preset reference, for example starter/fine_value_noise
        preset: String,
        /// Project file (.glaze)
        file: PathBuf,
        /// Node id to update; the node type must match the preset
        #[arg(long)]
        node: String,
        /// Output .glaze file (default: overwrite the input file)
        #[arg(long)]
        out: Option<PathBuf>,
        /// Library cache folder
        #[arg(long)]
        library: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Save the current graph (or one saved group) as a new pack folder with optional thumbnail
    Export {
        /// Project file (.glaze) to save as a pack
        project: PathBuf,
        /// New pack folder (must not already contain pack.json)
        #[arg(long)]
        out: PathBuf,
        /// Pack and entry id (default: sanitised project file stem)
        #[arg(long)]
        id: Option<String>,
        /// Display name (default: project name)
        #[arg(long)]
        name: Option<String>,
        /// Description
        #[arg(long, default_value = "")]
        description: String,
        /// Save one saved group from the project as a group preset instead of the whole graph
        #[arg(long)]
        group: Option<String>,
        /// Preview thumbnail image (png, jpg or webp) copied into the pack
        #[arg(long)]
        thumbnail: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Insert a group preset (`pack-id/group-preset-id`) as a group instance into a project
    Insert {
        /// Group preset reference, for example groups/stone_base
        preset: String,
        /// Project file (.glaze)
        file: PathBuf,
        /// Output .glaze file (default: overwrite the input file)
        #[arg(long)]
        out: Option<PathBuf>,
        /// Library cache folder
        #[arg(long)]
        library: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Write a material preset (`pack-id/material-id`) as a .glaze project
    Material {
        /// Material reference, for example starter/marble
        material: String,
        /// Output .glaze file
        #[arg(long)]
        out: PathBuf,
        /// Library cache folder
        #[arg(long)]
        library: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args)]
struct PacksAltArgs {
    #[command(subcommand)]
    command: PacksAltCommand,
}

#[derive(Subcommand)]
#[command(rename_all = "kebab-case")]
enum PacksAltCommand {
    /// Install a pack folder (materials, groups, node presets and plugin specs)
    Install {
        /// Pack folder containing pack.json
        pack: PathBuf,
        /// Library cache folder (default: --library, GLAZE_LIBRARY_DIR, .glaze-library)
        #[arg(long)]
        library: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Verify a pack folder against every safety check without installing it
    Verify {
        /// Pack folder containing pack.json
        pack: PathBuf,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// List installed packs with their enabled state and entries
    List {
        /// Library cache folder
        #[arg(long)]
        library: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Enable an installed pack (its plugin specs load into the registry)
    Enable {
        /// Pack id
        id: String,
        /// Library cache folder
        #[arg(long)]
        library: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Disable an installed pack without removing it
    Disable {
        /// Pack id
        id: String,
        /// Library cache folder
        #[arg(long)]
        library: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Remove an installed pack by id
    Remove {
        /// Pack id
        id: String,
        /// Library cache folder
        #[arg(long)]
        library: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args)]
struct QueueArgs {
    #[command(subcommand)]
    command: QueueCommand,
}

#[derive(Subcommand)]
#[command(rename_all = "kebab-case")]
enum QueueCommand {
    /// Run a queue file headlessly (resumable with --resume)
    Run {
        /// Queue file (.json)
        file: PathBuf,
        /// Reuse ok jobs from the recorded state file when their outputs are intact
        #[arg(long)]
        resume: bool,
        /// Print start/done progress lines for each job
        #[arg(long)]
        progress: bool,
        /// State file path (default: <queue stem>.state.json next to the queue file)
        #[arg(long)]
        state: Option<PathBuf>,
        /// Folder for one queue job log per job (default: batch-logs/ next to the queue file)
        #[arg(long, value_name = "DIR")]
        queue_log_dir: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
        /// Run as a distributed queue with N local worker processes over a socket (0 waits for remote workers)
        #[arg(long)]
        workers: Option<usize>,
        /// Coordinator listen address for --workers (default: 127.0.0.1:0)
        #[arg(long, default_value = "127.0.0.1:0")]
        listen: String,
        /// Shared secret required from workers (fallback: GLAZE_QUEUE_SECRET)
        #[arg(long)]
        secret: Option<String>,
        /// Auth token required from workers (fallback: GLAZE_QUEUE_AUTH_TOKEN)
        #[arg(long)]
        auth_token: Option<String>,
        /// Reconnect attempts per worker before giving up (default: GLAZE_QUEUE_RETRY_ATTEMPTS or 5)
        #[arg(long)]
        retry_attempts: Option<u32>,
        /// Base delay in milliseconds for exponential worker reconnect backoff (default: GLAZE_QUEUE_RETRY_BASE_MS or 100)
        #[arg(long)]
        retry_base_ms: Option<u64>,
        /// TLS certificate PEM for the coordinator (requires --tls-key)
        #[arg(long)]
        tls_cert: Option<PathBuf>,
        /// TLS private key PEM for the coordinator (requires --tls-cert)
        #[arg(long)]
        tls_key: Option<PathBuf>,
        /// CA/certificate PEM local workers use to verify the coordinator (default: --tls-cert)
        #[arg(long)]
        tls_ca: Option<PathBuf>,
        /// TLS server name checked against the coordinator certificate
        #[arg(long)]
        tls_server_name: Option<String>,
        /// Stale-worker heartbeat timeout in milliseconds (default: GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS or 5000)
        #[arg(long)]
        stale_timeout_ms: Option<u64>,
    },
    /// Finish the remaining jobs in a queue and stop workers when the queue is empty
    Drain {
        /// Queue file (.json)
        file: PathBuf,
        /// State file path (default: <queue stem>.state.json next to the queue file)
        #[arg(long)]
        state: Option<PathBuf>,
        /// Run local worker threads over loopback sockets (omitted runs sequentially)
        #[arg(long)]
        workers: Option<usize>,
        /// Stale-worker heartbeat timeout in milliseconds
        #[arg(long)]
        stale_timeout_ms: Option<u64>,
        /// Shared secret required from workers (fallback: GLAZE_QUEUE_SECRET)
        #[arg(long)]
        secret: Option<String>,
        /// Auth token required from workers (fallback: GLAZE_QUEUE_AUTH_TOKEN)
        #[arg(long)]
        auth_token: Option<String>,
        /// Reconnect attempts per worker before giving up (fallback: GLAZE_QUEUE_RETRY_ATTEMPTS or 5)
        #[arg(long)]
        retry_attempts: Option<u32>,
        /// Base delay in milliseconds for exponential worker reconnect backoff (fallback: GLAZE_QUEUE_RETRY_BASE_MS or 100)
        #[arg(long)]
        retry_base_ms: Option<u64>,
        /// TLS certificate PEM for the coordinator (requires --tls-key)
        #[arg(long)]
        tls_cert: Option<PathBuf>,
        /// TLS private key PEM for the coordinator (requires --tls-cert)
        #[arg(long)]
        tls_key: Option<PathBuf>,
        /// CA/certificate PEM local workers use to verify the coordinator (default: --tls-cert)
        #[arg(long)]
        tls_ca: Option<PathBuf>,
        /// TLS server name checked against the coordinator certificate
        #[arg(long)]
        tls_server_name: Option<String>,
        /// Print JSON
        #[arg(long)]
        /// Folder for one queue job log per job (default: batch-logs/ next to the queue file)
        #[arg(long, value_name = "DIR")]
        queue_log_dir: Option<PathBuf>,
        json: bool,
    },
    /// Join a distributed queue coordinator as a worker over a TCP socket
    Worker {
        /// Coordinator address, for example 127.0.0.1:47800
        #[arg(long)]
        coordinator: String,
        /// Worker id shown in the coordinator worker registry
        #[arg(long)]
        id: Option<String>,
        /// Shared secret required by the coordinator (fallback: GLAZE_QUEUE_SECRET)
        #[arg(long)]
        secret: Option<String>,
        /// Auth token required by the coordinator (fallback: GLAZE_QUEUE_AUTH_TOKEN)
        #[arg(long)]
        auth_token: Option<String>,
        /// Reconnect attempts with backoff before giving up (fallback: GLAZE_QUEUE_RETRY_ATTEMPTS or 5)
        #[arg(long)]
        retry_attempts: Option<u32>,
        /// Base delay in milliseconds for exponential reconnect backoff (fallback: GLAZE_QUEUE_RETRY_BASE_MS or 100)
        #[arg(long)]
        retry_base_ms: Option<u64>,
        /// CA/certificate PEM to verify the coordinator and enable TLS (fallback: GLAZE_QUEUE_TLS_CA)
        #[arg(long)]
        tls_ca: Option<PathBuf>,
        /// TLS server name checked against the coordinator certificate (fallback: GLAZE_QUEUE_TLS_SERVER_NAME)
        #[arg(long)]
        tls_server_name: Option<String>,
    },
    /// Generate a self-signed certificate and key for queue TLS
    Cert {
        /// Output directory for cert.pem and key.pem
        #[arg(long)]
        out: PathBuf,
        /// Subject/host name for the certificate (localhost and 127.0.0.1 are included)
        #[arg(long, default_value = "localhost")]
        host: String,
    },
    /// Show recorded job states of a queue file
    Status {
        /// Queue file (.json)
        file: PathBuf,
        /// State file path
        #[arg(long)]
        state: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Validate a queue file without rendering
    Validate {
        /// Queue file (.json)
        file: PathBuf,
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
#[command(args_conflicts_with_subcommands = true)]
struct GraphArgs {
    #[command(subcommand)]
    command: Option<GraphCommand>,
    #[command(flatten)]
    render: GraphRenderArgs,
}

#[derive(Args)]
struct GraphRenderArgs {
    /// Project file (.glaze)
    file: Option<PathBuf>,
    /// Output format
    #[arg(long, value_enum, default_value_t = GraphFormat::Text)]
    format: GraphFormat,
    /// Output file (required for PNG, optional for SVG)
    #[arg(long)]
    output: Option<PathBuf>,
}

#[derive(Subcommand)]
#[command(rename_all = "kebab-case")]
enum GraphCommand {
    /// Lay out nodes by dependency depth with even spacing and no overlaps
    Tidy {
        /// Project file (.glaze)
        file: PathBuf,
        /// Write the tidy layout back to the input project (default)
        #[arg(long, conflicts_with = "out")]
        in_place: bool,
        /// Write the tidy layout to a new project file
        #[arg(long, conflicts_with = "in_place")]
        out: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// List nodes that feed no material or channel output
    Unused {
        /// Project file (.glaze)
        file: PathBuf,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Wrap selected nodes into one group with external links reconnected
    Collapse {
        /// Project file (.glaze)
        file: PathBuf,
        /// Comma separated node ids to collapse
        #[arg(long)]
        nodes: String,
        /// Group name
        #[arg(long)]
        name: String,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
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

#[derive(Args)]
struct LayersArgs {
    #[command(subcommand)]
    command: LayersCommand,
}

#[derive(Subcommand)]
enum LayersCommand {
    /// Merge the layer stack into plain layer_blend nodes and one material node
    Flatten {
        /// Project file (.glaze)
        file: PathBuf,
        /// Write the flattened project here instead of replacing the input
        #[arg(long)]
        out: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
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
    /// Bake the whole layer stack into one baked material node
    Flatten {
        /// Project file (.glaze)
        file: PathBuf,
        /// Write the flattened project here instead of replacing the input
        #[arg(long)]
        out: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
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
    /// Evaluation device: auto (GPU when a hardware adapter and supported graph exist), cpu or gpu
    #[arg(long)]
    device: Option<String>,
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
struct ChannelsArgs {
    /// Project file (.glaze)
    file: PathBuf,
    /// Output folder
    #[arg(long)]
    out: PathBuf,
    /// Pack all channel files into one <name>_channels.zip instead of separate files
    #[arg(long)]
    packed: bool,
    /// Bit depth of data channels (8 or 16)
    #[arg(long, default_value_t = 8)]
    bit_depth: u8,
    /// Normal map convention: opengl or directx
    #[arg(long, default_value = "opengl")]
    normal: String,
    /// Square map size in pixels (default: project resolution; 4096 uses streaming evaluation)
    #[arg(long)]
    size: Option<usize>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct PresetArgs {
    /// Project file (.glaze)
    file: PathBuf,
    /// Output folder
    #[arg(long)]
    out: PathBuf,
    /// Engine preset: unity, unreal or gltf
    #[arg(long)]
    preset: String,
    /// Square map size in pixels (default: project resolution; use 1024, 2048 or 4096)
    #[arg(long)]
    size: Option<usize>,
    /// Material name used for file names (default: project name)
    #[arg(long)]
    name: Option<String>,
    /// Skip writing the displaced mesh OBJ next to the maps
    #[arg(long)]
    no_mesh: bool,
    /// Mesh for the displaced OBJ: sphere, plane or cube
    #[arg(long, default_value = "sphere")]
    mesh: String,
    /// Displacement strength of the exported OBJ mesh
    #[arg(long, default_value_t = 0.08)]
    displacement: f32,
    /// Mesh density (segments per side) of the exported OBJ
    #[arg(long, default_value_t = 48)]
    density: u32,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct BakeArgs {
    /// Project file (.glaze)
    file: PathBuf,
    /// Output folder for the texture set and bake.json
    #[arg(long)]
    out: PathBuf,
    /// Bake preset: draft (256), game (512), hero (1024) or film (2048)
    #[arg(long)]
    preset: Option<String>,
    /// Square bake size in pixels: 256, 512, 1024 or 2048 (overrides the preset size)
    #[arg(long)]
    size: Option<usize>,
    /// File formats: png, exr (half-float tiled OpenEXR) or both (default: both)
    #[arg(long)]
    format: Option<String>,
    /// Normal map convention: opengl or directx (default: opengl)
    #[arg(long)]
    normal: Option<String>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct ChannelPackArgs {
    /// Project file (.glaze)
    file: PathBuf,
    /// Output packed RGBA PNG path
    #[arg(long)]
    out: PathBuf,
    /// Square output size in pixels (default: project resolution)
    #[arg(long)]
    size: Option<usize>,
    /// Bit depth: 8 or 16 (default: saved channel pack or 8)
    #[arg(long)]
    bit_depth: Option<u8>,
    /// Red source: map name (basecolor, height, normal, roughness, metallic, ao, orm) or node:port; empty clears
    #[arg(long)]
    r: Option<String>,
    /// Green source: map name or node:port; empty clears
    #[arg(long)]
    g: Option<String>,
    /// Blue source: map name or node:port; empty clears
    #[arg(long)]
    b: Option<String>,
    /// Alpha source: map name or node:port; empty clears
    #[arg(long)]
    a: Option<String>,
    /// Invert the red channel
    #[arg(long)]
    invert_r: bool,
    /// Invert the green channel
    #[arg(long)]
    invert_g: bool,
    /// Invert the blue channel
    #[arg(long)]
    invert_b: bool,
    /// Invert the alpha channel
    #[arg(long)]
    invert_a: bool,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct BakeMeshArgs {
    /// Project file (.glaze)
    file: PathBuf,
    /// Wavefront OBJ mesh with UVs that receives the bake
    #[arg(long)]
    mesh: PathBuf,
    /// Output folder for the five baked maps and mesh-bake.json
    #[arg(long)]
    out: PathBuf,
    /// Atlas size in pixels (64..=2048)
    #[arg(long, default_value_t = 1024)]
    size: usize,
    /// Padding in pixels around UV islands (0..=32)
    #[arg(long, default_value_t = 4)]
    padding: u32,
    /// Image format: png8, png16 or exr-half
    #[arg(long, default_value = "png8")]
    format: String,
    /// Optional low-poly cage OBJ for simple high-to-low projection
    #[arg(long)]
    cage: Option<PathBuf>,
    /// Cage ray offset in mesh units (0..=10)
    #[arg(long, default_value_t = 0.05)]
    cage_offset: f32,
    /// Normal map convention: opengl or directx
    #[arg(long, default_value = "opengl")]
    normal: String,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct MeshAoArgs {
    /// Wavefront OBJ mesh with UVs
    mesh: PathBuf,
    /// Output AO PNG path
    #[arg(long)]
    out: PathBuf,
    /// Hemisphere ray samples per vertex (4..=256)
    #[arg(long, default_value_t = 64)]
    samples: u32,
    /// Maximum ray distance in mesh units
    #[arg(long, default_value_t = 0.5)]
    distance: f32,
    /// Ray start bias in mesh units
    #[arg(long, default_value_t = 0.001)]
    bias: f32,
    /// Output AO map size in pixels (32..=2048)
    #[arg(long, default_value_t = 512)]
    size: usize,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct Preview3dArgs {
    /// Project file (.glaze)
    file: PathBuf,
    /// Output PNG path
    #[arg(long)]
    out: PathBuf,
    /// Mesh: sphere, plane or cube
    #[arg(long, default_value = "sphere")]
    mesh: String,
    /// Environment: studio or outdoor
    #[arg(long, default_value = "studio")]
    env: String,
    /// Light yaw around the vertical axis in degrees
    #[arg(long, default_value_t = -35.0)]
    light_yaw: f32,
    /// Light height above the horizon in degrees
    #[arg(long, default_value_t = 40.0)]
    light_pitch: f32,
    /// Output size of the 3D preview PNG
    #[arg(long, default_value_t = 768)]
    preview_size: u32,
    /// Normal map convention: opengl or directx
    #[arg(long, default_value = "opengl")]
    normal: String,
    /// Displacement strength in model units (0 disables displacement)
    #[arg(long, default_value_t = 0.0)]
    displacement: f32,
    /// Displacement midlevel in 0..=1 (height value that stays on the base surface)
    #[arg(long, default_value_t = 0.5)]
    midlevel: f32,
    /// Mesh density: segments per side (8..=160)
    #[arg(long, default_value_t = 32)]
    density: u32,
    /// Square map size in pixels (default: project resolution)
    #[arg(long)]
    size: Option<usize>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct MeshArgs {
    /// Project file (.glaze)
    file: PathBuf,
    /// Output folder for the mesh, material and texture files
    #[arg(long)]
    out: PathBuf,
    /// Mesh format: obj, gltf or both
    #[arg(long, default_value = "both")]
    format: String,
    /// Material name used for file names (default: project name)
    #[arg(long)]
    name: Option<String>,
    /// Mesh: sphere, plane or cube
    #[arg(long, default_value = "sphere")]
    mesh: String,
    /// Displacement strength in model units (0 disables displacement)
    #[arg(long, default_value_t = 0.08)]
    displacement: f32,
    /// Displacement midlevel in 0..=1
    #[arg(long, default_value_t = 0.5)]
    midlevel: f32,
    /// Mesh density: segments per side (8..=160)
    #[arg(long, default_value_t = 48)]
    density: u32,
    /// Normal map convention: opengl or directx (glTF output always converts to OpenGL)
    #[arg(long, default_value = "opengl")]
    normal: String,
    /// Square map size in pixels (default: project resolution)
    #[arg(long)]
    size: Option<usize>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct AnimateArgs {
    /// Project file (.glaze) with an animation timeline
    file: PathBuf,
    /// Output folder for frames, MP4 and GIF
    #[arg(long)]
    out: PathBuf,
    /// Output: png (sequence only), mp4, gif or all (default: all; mp4/gif need ffmpeg)
    #[arg(long, default_value = "all")]
    format: String,
    /// Frame rate override (default: timeline fps)
    #[arg(long)]
    fps: Option<u32>,
    /// Frame count override (default: duration * fps)
    #[arg(long)]
    frames: Option<usize>,
    /// 3D preview image size in pixels
    #[arg(long, default_value_t = 512)]
    preview_size: u32,
    /// Mesh: sphere, plane or cube
    #[arg(long, default_value = "sphere")]
    mesh: String,
    /// Environment: studio or outdoor
    #[arg(long, default_value = "studio")]
    env: String,
    /// Light yaw around the vertical axis in degrees
    #[arg(long, default_value_t = -35.0)]
    light_yaw: f32,
    /// Light height above the horizon in degrees
    #[arg(long, default_value_t = 40.0)]
    light_pitch: f32,
    /// Displacement strength in model units (0 disables displacement)
    #[arg(long, default_value_t = 0.0)]
    displacement: f32,
    /// Displacement midlevel in 0..=1
    #[arg(long, default_value_t = 0.5)]
    midlevel: f32,
    /// Mesh density: segments per side (8..=160)
    #[arg(long, default_value_t = 32)]
    density: u32,
    /// Normal map convention: opengl or directx
    #[arg(long, default_value = "opengl")]
    normal: String,
    /// Square map size in pixels (default: project resolution)
    #[arg(long)]
    size: Option<usize>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct ProfileArgs {
    /// Project file (.glaze)
    file: PathBuf,
    /// Output resolution override (64..=4096)
    #[arg(long)]
    size: Option<usize>,
    /// Map key or comma-separated keys to hash from the profiled evaluation: basecolor, height, normal, roughness, metallic, ao, orm, packed (default: all seven canonical maps)
    #[arg(long)]
    map: Option<String>,
    /// Number of hotspot nodes to report
    #[arg(long, default_value_t = 8)]
    top: usize,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct HistogramArgs {
    /// Project file (.glaze)
    file: PathBuf,
    /// Map key or comma-separated keys: basecolor, height, normal, roughness, metallic, ao, orm, packed (default: all seven canonical maps)
    #[arg(long)]
    map: Option<String>,
    /// Number of histogram bins (2..=1024)
    #[arg(long, default_value_t = glaze_core::HISTOGRAM_DEFAULT_BINS)]
    bins: usize,
    /// Square map size in pixels (default: project resolution)
    #[arg(long)]
    size: Option<usize>,
    /// Print JSON report
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct CheckArgs {
    #[command(subcommand)]
    command: CheckCommand,
}

#[derive(Subcommand)]
#[command(rename_all = "kebab-case")]
enum CheckCommand {
    /// Compute edge continuity error for every exported map (wrap seam proof)
    Seam {
        /// Project file (.glaze)
        file: PathBuf,
        /// Square map size in pixels (default: project resolution)
        #[arg(long)]
        size: Option<usize>,
        /// Comma-separated maps to check (default: all seven canonical maps)
        #[arg(long, value_delimiter = ',')]
        maps: Option<Vec<String>>,
        /// Per-pixel absolute difference threshold (default: 0.06)
        #[arg(long)]
        threshold: Option<f32>,
        /// Print JSON report
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args)]
struct ExportPresetArgs {
    #[command(subcommand)]
    command: ExportPresetCommand,
}

#[derive(Subcommand)]
#[command(rename_all = "kebab-case")]
enum ExportPresetCommand {
    /// List named export presets stored in a project
    List {
        /// Project file (.glaze)
        project: PathBuf,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Save or replace a named export preset inside the project
    Save {
        /// Project file (.glaze)
        project: PathBuf,
        /// Preset name (1..=60 characters, unique in the project)
        #[arg(long)]
        name: String,
        /// Export target: generic, unity, unreal, gltf or usd
        #[arg(long)]
        target: String,
        /// Image format: png8, png16, exr-half, exr-float, tiff8 or tiff16
        #[arg(long)]
        format: String,
        /// Square export size in pixels (64..=4096)
        #[arg(long)]
        size: u32,
        /// Comma-separated maps (default: all seven canonical maps)
        #[arg(long)]
        maps: Option<String>,
        /// Normal map convention: opengl or directx (default: opengl)
        #[arg(long, default_value = "opengl")]
        normal: String,
        /// Bit depth; must match the format (optional, defaults to the format depth)
        #[arg(long)]
        bit_depth: Option<u8>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Apply a named export preset to a project and run the real target export
    Apply {
        /// Project file (.glaze)
        project: PathBuf,
        /// Preset name
        #[arg(long)]
        name: String,
        /// Output folder (default: out/export-preset/<preset-slug>)
        #[arg(long)]
        out: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Remove a named export preset from the project
    Remove {
        /// Project file (.glaze)
        project: PathBuf,
        /// Preset name
        #[arg(long)]
        name: String,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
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

#[derive(Args)]
struct CacheArgs {
    #[command(subcommand)]
    command: CacheCommand,
}

#[derive(Subcommand)]
#[command(rename_all = "kebab-case")]
enum CacheCommand {
    /// Show the cache folder, entry count, current size and size cap
    Info {
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// List project namespaces with entry count, size, hit rate and last used time
    List {
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Remove the oldest quarter of entries from one project or every project
    Prune {
        /// Project name or namespace id (default: all projects)
        #[arg(long)]
        project: Option<String>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Remove every cached decoded image and node entry, or one project namespace
    Clear {
        /// Clear only this project name or namespace id
        #[arg(long)]
        project: Option<String>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
}

fn main() {
    let cli = Cli::parse();
    if let Some(n) = cli.threads {
        if n == 0 || n > 256 {
            eprintln!("error: --threads must be between 1 and 256");
            std::process::exit(2);
        }
        glaze_core::eval::set_threads_override(Some(n));
    }
    if let Some(dir) = &cli.spill_dir {
        if let Err(e) = glaze_core::stream_maps::check_spill_dir(dir) {
            eprintln!("error: {}", e.one_line());
            std::process::exit(2);
        }
        glaze_core::stream_maps::set_spill_dir_override(Some(dir.clone()));
    }
    // Load declarative plugins from GLAZE_PLUGINS_DIR or ./plugins at startup.
    let _ = glaze_core::plugins::reload_active_plugins();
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
        Command::Migrate {
            file,
            out,
            in_place,
            json,
        } => cmd_migrate(&file, out.as_deref(), in_place, json),
        Command::Graph(args) => cmd_graph(args),
        Command::Nodes(args) => cmd_nodes(args),
        Command::Layer(args) => cmd_layer(args),
        Command::Layers(args) => cmd_layers(args),
        Command::Render(args) => cmd_render(args),
        Command::Export(args) => cmd_export(args),
        Command::Import(args) => cmd_import(args),
        Command::Preview(args) => cmd_preview(args),
        Command::Channels(args) => cmd_channels(args),
        Command::Preset(args) => cmd_preset(args),
        Command::Bake(args) => cmd_bake(args),
        Command::ChannelPack(args) => cmd_channel_pack(args),
        Command::BakeMesh(args) => cmd_bake_mesh(args),
        Command::Reuse(args) => cmd_reuse(args),
        Command::Preview3d(args) => cmd_preview3d(args),
        Command::Mesh(args) => cmd_mesh(args),
        Command::MeshAo(args) => cmd_mesh_ao(args),
        Command::Animate(args) => cmd_animate(args),
        Command::TileCheck(args) => cmd_tile_check(args),
        Command::Check(args) => cmd_check(args),
        Command::Histogram(args) => cmd_histogram(args),
        Command::ExportPresetCmd(args) => cmd_export_preset(args),
        Command::Library(args) => cmd_library(args),
        Command::Batch(args) => cmd_batch_command(&args),
        Command::Worker(args) => cmd_worker(args),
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
        Command::Plugins(args) => cmd_plugins(args),
        Command::Groups(args) => cmd_groups(args),
        Command::Pack(args) => cmd_packs(args),
        Command::Packs(args) => cmd_packs_alt(args),
        Command::Queue(args) => cmd_queue(args),
        Command::Cache(args) => cmd_cache(args),
        Command::Design(args) => cmd_design(args),
        Command::Recipes(args) => cmd_recipes(args),
        Command::Presets { write, json } => cmd_presets(write, json),
        Command::Profile(args) => cmd_profile(args),
        Command::Eval {
            file,
            size,
            incremental,
            device,
            repeat,
            json,
        } => cmd_eval(&file, size, incremental, device.as_deref(), repeat, json),
        Command::Bench {
            size,
            presets,
            preview_size,
            json,
        } => cmd_bench(&size, presets.as_deref(), preview_size, json),
    }
}

fn cmd_migrate(file: &Path, out: Option<&Path>, in_place: bool, json: bool) -> Result<i32> {
    if out.is_some() && in_place {
        return Err(GlazeError::usage(
            "use either --out or --in-place, not both",
        ));
    }
    if out.is_none() && !in_place {
        return Err(GlazeError::usage("give --out <file> or --in-place"));
    }
    let text = std::fs::read_to_string(file)
        .map_err(|e| GlazeError::io(format!("cannot read '{}': {e}", file.display())))?;
    let (project, from) = glaze_core::graph::migrate_project_str(&text)?;
    project.validate_strict()?;
    let target = if in_place { file } else { out.unwrap() };
    glaze_core::graph::save_project(target, &project)?;
    let migrated = from < glaze_core::graph::CURRENT_VERSION;
    if json {
        println!(
            "{}",
            serde_json::json!({
                "file": file.display().to_string(),
                "out": target.display().to_string(),
                "from_version": from,
                "to_version": glaze_core::graph::CURRENT_VERSION,
                "migrated": migrated,
                "nodes": project.nodes.len(),
                "connections": project.connections.len(),
                "layers": project.layers.len(),
                "groups": project.groups.len(),
            })
        );
    } else if migrated {
        println!(
            "Migrated '{}' from format v{} to stable format v{} -> {}",
            file.display(),
            from,
            glaze_core::graph::CURRENT_VERSION,
            target.display()
        );
    } else {
        println!(
            "'{}' is already format v{}; wrote canonical copy to {}",
            file.display(),
            from,
            target.display()
        );
    }
    Ok(0)
}

fn cmd_library(args: LibraryArgs) -> Result<i32> {
    match args.command {
        LibraryCommand::Scan { dir, library, json } => {
            cmd_library_scan(&dir, library.as_deref(), json)
        }
        LibraryCommand::List {
            library,
            query,
            tag,
            category,
            preset,
            group_source,
            favourite,
            min_stars,
            json,
        } => cmd_library_list(
            library.as_deref(),
            query.as_deref(),
            tag.as_deref(),
            category.as_deref(),
            preset.as_deref(),
            group_source.as_deref(),
            favourite,
            min_stars,
            json,
        ),
        LibraryCommand::Watch {
            dir,
            library,
            interval_ms,
            once,
            size,
            json,
        } => cmd_library_watch(&dir, library.as_deref(), interval_ms, once, size, json),
        LibraryCommand::Thumbnails {
            library,
            size,
            json,
        } => cmd_library_thumbnails(library.as_deref(), size, json),
        LibraryCommand::Builtin {
            query,
            category,
            id,
            out,
            json,
        } => cmd_library_builtin(
            query.as_deref(),
            category.as_deref(),
            id.as_deref(),
            out.as_deref(),
            json,
        ),
        LibraryCommand::Export {
            id,
            out,
            library,
            json,
        } => cmd_library_export(library.as_deref(), &id, &out, json),
        LibraryCommand::Rate {
            id,
            stars,
            favourite,
            unfavourite,
            library,
            json,
        } => {
            if favourite && unfavourite {
                return Err(GlazeError::usage(
                    "use either --favourite or --unfavourite, not both",
                ));
            }
            if stars.is_none() && !favourite && !unfavourite {
                return Err(GlazeError::usage(
                    "give --stars N, --favourite or --unfavourite",
                ));
            }
            let flag = if favourite {
                Some(true)
            } else if unfavourite {
                Some(false)
            } else {
                None
            };
            let dir = library::resolve_library_dir(library.as_deref());
            let rating = library::rate_entry(&dir, &id, stars, flag)?;
            if json {
                println!(
                    "{}",
                    serde_json::json!({"id": id, "stars": rating.stars, "favourite": rating.favourite})
                );
            } else {
                println!(
                    "Rated '{}': {} star(s), favourite: {}.",
                    id, rating.stars, rating.favourite
                );
            }
            Ok(0)
        }
        LibraryCommand::PackExport {
            ids,
            out,
            library,
            json,
        } => {
            let dir = library::resolve_library_dir(library.as_deref());
            let index = library::load_library_index(&dir)?;
            let pack = library::export_library_pack(&dir, &index, &ids, &out)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&pack).unwrap());
            } else {
                println!(
                    "Exported {} library entr{} into pack '{}' (pack.json).",
                    pack.entries.len(),
                    if pack.entries.len() == 1 { "y" } else { "ies" },
                    out.display()
                );
            }
            Ok(0)
        }
        LibraryCommand::PackImport { pack, into, json } => {
            let written = library::import_library_pack(&pack, &into)?;
            if json {
                println!(
                    "{}",
                    serde_json::json!({"imported": written.len(), "files": written.iter().map(|p| p.display().to_string()).collect::<Vec<_>>()})
                );
            } else {
                println!(
                    "Imported {} project(s) from '{}' into '{}'.",
                    written.len(),
                    pack.display(),
                    into.display()
                );
                for p in &written {
                    println!("  {}", p.display());
                }
            }
            Ok(0)
        }
    }
}

fn cmd_library_scan(dir: &Path, library_arg: Option<&Path>, json: bool) -> Result<i32> {
    let library_dir = library::resolve_library_dir(library_arg);
    let index = library::scan_library(dir, &library_dir)?;
    let presets = index
        .entries
        .iter()
        .filter(|e| e.kind == LibraryKind::Preset)
        .count();
    let projects = index
        .entries
        .iter()
        .filter(|e| e.kind == LibraryKind::Project)
        .count();
    let groups = index
        .entries
        .iter()
        .filter(|e| e.kind == LibraryKind::Group)
        .count();
    let index_path = library_dir.join("index.json");
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "source_dir": dir.display().to_string(),
                "library_dir": library_dir.display().to_string(),
                "index": index_path.display().to_string(),
                "counts": {"presets": presets, "projects": projects, "groups": groups, "total": index.entries.len()},
                "skipped_count": index.skipped.len(),
                "skipped": index.skipped,
                "entries": index.entries,
            }))
            .unwrap()
        );
    } else {
        println!(
            "Scanned {} into {}: {} entries ({} presets, {} projects, {} groups).",
            dir.display(),
            index_path.display(),
            index.entries.len(),
            presets,
            projects,
            groups
        );
        if index.skipped.is_empty() {
            println!("Skipped 0 files.");
        } else {
            println!("Skipped {} file(s):", index.skipped.len());
            for s in &index.skipped {
                println!("  {}: {}", s.path, s.reason);
            }
        }
    }
    Ok(0)
}

#[allow(clippy::too_many_arguments)]
fn cmd_library_list(
    library_arg: Option<&Path>,
    query: Option<&str>,
    tag: Option<&str>,
    category: Option<&str>,
    preset: Option<&str>,
    group_source: Option<&str>,
    favourite_only: bool,
    min_stars: Option<u8>,
    json: bool,
) -> Result<i32> {
    let library_dir = library::resolve_library_dir(library_arg);
    let index = library::load_library_index(&library_dir)?;
    let mut entries = library::search_library(&index, query, tag, category, preset, group_source);
    if let Some(min) = min_stars {
        entries.retain(|e| e.stars >= min);
    }
    if favourite_only {
        entries.retain(|e| e.favourite);
    }
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "library_dir": library_dir.display().to_string(),
                "count": entries.len(),
                "entries": entries,
            }))
            .unwrap()
        );
    } else {
        println!("Library: {}", library_dir.display());
        println!(
            "{:<26} {:<8} {:<9} {:<24} {:<20} {:<6}",
            "ID", "KIND", "CATEGORY", "NAME", "PRESET/GROUP SOURCE", "THUMB"
        );
        for e in &entries {
            let source = e
                .group_source
                .as_deref()
                .or(e.preset.as_deref())
                .unwrap_or("-");
            let thumb = if library::thumbnail_path(&library_dir, e).exists() {
                "yes"
            } else {
                "no"
            };
            println!(
                "{:<26} {:<8} {:<9} {:<24} {:<20} {:<6}",
                e.id,
                e.kind.as_str(),
                e.category,
                e.name,
                source,
                thumb
            );
        }
        println!("{} entries.", entries.len());
    }
    Ok(0)
}

fn print_library_watch_state(
    dir: &Path,
    library_dir: &Path,
    snapshot: &str,
    index: &library::LibraryIndex,
    generated: usize,
    json: bool,
    event: &str,
) {
    use std::io::Write;
    let _ = std::io::stdout().flush();
    if json {
        println!(
            "{}",
            serde_json::to_string(&serde_json::json!({
                "event": event,
                "source_dir": dir.display().to_string(),
                "library_dir": library_dir.display().to_string(),
                "snapshot": snapshot,
                "entries": index.entries.len(),
                "skipped": index.skipped.len(),
                "thumbnails_generated": generated,
            }))
            .unwrap()
        );
    } else {
        println!(
            "{} '{}': {} entries, {} skipped, {} thumbnail(s) rendered, snapshot {}.",
            event,
            dir.display(),
            index.entries.len(),
            index.skipped.len(),
            generated,
            snapshot
        );
    }
}

fn cmd_library_watch(
    dir: &Path,
    library_arg: Option<&Path>,
    interval_ms: u64,
    once: bool,
    size: Option<u32>,
    json: bool,
) -> Result<i32> {
    let library_dir = library::resolve_library_dir(library_arg);
    let size = size.unwrap_or(library::DEFAULT_THUMB_SIZE).max(64);
    let mut snapshot = library::source_snapshot(dir)?;
    let mut index = library::scan_library(dir, &library_dir)?;
    let mut report = library::refresh_thumbnails(&library_dir, &index, size)?;
    print_library_watch_state(
        dir,
        &library_dir,
        &snapshot,
        &index,
        report.generated.len(),
        json,
        "Watching",
    );
    if once {
        return Ok(0);
    }
    let interval = std::time::Duration::from_millis(interval_ms.max(10));
    loop {
        std::thread::sleep(interval);
        let next = library::source_snapshot(dir)?;
        if next == snapshot {
            continue;
        }
        snapshot = next;
        index = library::scan_library(dir, &library_dir)?;
        report = library::refresh_thumbnails(&library_dir, &index, size)?;
        print_library_watch_state(
            dir,
            &library_dir,
            &snapshot,
            &index,
            report.generated.len(),
            json,
            "Rescanned",
        );
    }
}

fn cmd_library_thumbnails(
    library_arg: Option<&Path>,
    size: Option<u32>,
    json: bool,
) -> Result<i32> {
    let library_dir = library::resolve_library_dir(library_arg);
    let index = library::load_library_index(&library_dir)?;
    let size = size.unwrap_or(library::DEFAULT_THUMB_SIZE);
    let report = library::refresh_thumbnails(&library_dir, &index, size)?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "library_dir": library_dir.display().to_string(),
                "size": size,
                "generated": report.generated,
                "reused": report.reused,
                "failed": report.failed,
            }))
            .unwrap()
        );
    } else {
        println!(
            "Thumbnails in {} ({}x{}): {} generated, {} reused, {} failed.",
            library_dir.display(),
            size,
            size,
            report.generated.len(),
            report.reused.len(),
            report.failed.len()
        );
        for id in &report.generated {
            println!("  generated: {id}");
        }
        for id in &report.reused {
            println!("  reused: {id}");
        }
        for (id, msg) in &report.failed {
            eprintln!("  failed: {id}: {msg}");
        }
    }
    Ok(if report.failed.is_empty() { 0 } else { 1 })
}

fn cmd_library_export(library_arg: Option<&Path>, id: &str, out: &Path, json: bool) -> Result<i32> {
    let library_dir = library::resolve_library_dir(library_arg);
    let index = library::load_library_index(&library_dir)?;
    let entry = library::find_entry(&index, id)
        .ok_or_else(|| GlazeError::not_found(format!("library entry '{id}' does not exist")))?;
    let kind = entry.kind.as_str().to_string();
    let source = entry.source.clone();
    let name = entry.name.clone();
    let project_path = library::export_library_entry(&library_dir, &index, id, out)?;
    let stem = project_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("material");
    let thumb_path = out.join(format!("{stem}_thumb.png"));
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "id": id,
                "name": name,
                "kind": kind,
                "source": source,
                "project": project_path.display().to_string(),
                "thumbnail": if thumb_path.exists() { Some(thumb_path.display().to_string()) } else { None },
            }))
            .unwrap()
        );
    } else {
        println!(
            "Exported library entry '{id}' ({kind}, {name}) from {source} to {}.",
            project_path.display()
        );
        if thumb_path.exists() {
            println!("Copied thumbnail to {}.", thumb_path.display());
        } else {
            println!("No cached thumbnail yet; run `glaze library thumbnails` to render it.");
        }
    }
    Ok(0)
}

fn cmd_worker(args: WorkerArgs) -> Result<i32> {
    match args.command {
        WorkerCommand::Run {
            jobs,
            workers,
            resume,
            progress,
            logs,
            no_logs,
            report,
            worker_id,
            json,
        } => {
            if workers == 0 || workers > 64 {
                return Err(GlazeError::usage("--jobs must be between 1 and 64"));
            }
            if no_logs && logs.is_some() {
                return Err(GlazeError::usage(
                    "use either --logs or --no-logs, not both",
                ));
            }
            let validation = batch::validate_batch_file(&jobs)?;
            if !validation.valid {
                if json {
                    println!(
                        "{}",
                        serde_json::json!({
                            "worker_id": worker_id.unwrap_or_else(default_worker_id),
                            "jobs": jobs.display().to_string(),
                            "valid": false,
                            "issues": validation.issues,
                            "exit_code": 1
                        })
                    );
                } else {
                    eprintln!(
                        "INVALID batch job file '{}': {} validation problem(s):",
                        jobs.display(),
                        validation.issues.len()
                    );
                    print_batch_issues(&validation);
                }
                return Ok(1);
            }
            let worker = worker_id.unwrap_or_else(default_worker_id);
            let log_dir = if no_logs {
                None
            } else {
                Some(logs.unwrap_or_else(|| batch::default_log_dir(&jobs)))
            };
            let report_path = report.unwrap_or_else(|| batch::batch_report_path(&jobs));
            let mut options = batch::BatchRunOptions {
                resume,
                log_dir,
                progress: None,
                report_path: Some(report_path.clone()),
            };
            if progress && !json {
                options.progress = Some(Arc::new(|event: batch::BatchProgress| match event {
                    batch::BatchProgress::Started { index, total, id } => {
                        println!("[start {index}/{total}] {id}");
                    }
                    batch::BatchProgress::Finished {
                        index,
                        total,
                        id,
                        status,
                    } => {
                        println!("[done {index}/{total}] {id}: {}", status.as_str());
                    }
                }));
            }
            let report = batch::run_batch_file_with_options(&jobs, workers, None, &options)?;
            let exit_code = if report.failed == 0 && report.cancelled == 0 {
                0
            } else {
                2
            };
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "worker_id": worker,
                        "jobs": jobs.display().to_string(),
                        "report": report_path.display().to_string(),
                        "total_jobs": report.total_jobs,
                        "ok": report.ok,
                        "failed": report.failed,
                        "cancelled": report.cancelled,
                        "total_wall_ms": report.total_wall_ms,
                        "total_export_ms": report.total_export_ms,
                        "total_output_bytes": report.total_output_bytes,
                        "exit_code": exit_code
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Worker '{}' finished: {} ok, {} failed, {} cancelled, {} total; {} worker(s); wall {} ms.",
                    worker,
                    report.ok,
                    report.failed,
                    report.cancelled,
                    report.total_jobs,
                    report.workers,
                    report.total_wall_ms
                );
                println!("Report: {}", report_path.display());
            }
            Ok(exit_code)
        }
    }
}

fn default_worker_id() -> String {
    std::env::var("GLAZE_WORKER_ID")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| {
            std::env::var("HOSTNAME")
                .ok()
                .filter(|v| !v.trim().is_empty())
        })
        .unwrap_or_else(|| "worker".to_string())
}

fn batch_help_text() -> &'static str {
    "Run and validate batch farm job files.\n\nUSAGE:\n  glaze batch run <manifest.json|manifest.toml> [--jobs N] [--resume] [--progress] [--logs DIR|--no-logs]\n  glaze batch render <manifest.json|manifest.toml>   (alias of run)\n  glaze batch validate <manifest.json|manifest.toml>\n  glaze batch <legacy-jobs.json>\n\nThe farm commands use the JSON or TOML schema in docs/BATCH.md; a job can export\nchannels/maps, target/format, resolution, or a unity/unreal/gltf preset, and a\nfolder project entry expands to one job per .glaze file. `--jobs N` runs up to N\nindependent jobs at once (default 1). With one worker a job evaluates independent\ngraph nodes on available CPU threads (GLAZE_EVAL_THREADS overrides); with more\nthan one worker each job stays on one thread so workers do not oversubscribe. `run`\nwrites batch-report.json next to the job file and one log file per job under\nbatch-logs/ unless --no-logs or --logs DIR is given. `--resume` reuses jobs that\nwere ok in the previous report when their output files still match. The legacy\nform runs op-based tile-check/render/preview/graph jobs."
}

#[derive(Debug, Clone)]
struct BatchRunArgs {
    jobs_path: PathBuf,
    workers: usize,
    resume: bool,
    progress: bool,
    logs: Option<PathBuf>,
}

fn cmd_batch_command(args: &BatchArgs) -> Result<i32> {
    let items = &args.args;
    match items.first().map(String::as_str) {
        None => {
            eprintln!("{}", batch_help_text());
            Err(GlazeError::usage(
                "batch needs a job file or `run`/`validate`",
            ))
        }
        Some("--help") | Some("-h") => {
            println!("{}", batch_help_text());
            Ok(0)
        }
        Some("run") | Some("render") => cmd_batch_run(&items[1..]),
        Some("validate") => cmd_batch_validate(&items[1..]),
        Some(_) => {
            if items.len() != 1 {
                return Err(GlazeError::usage(
                    "legacy batch takes one jobs JSON path; use `glaze batch run <jobs.json>` for farm jobs",
                ));
            }
            cmd_batch(Path::new(&items[0]))
        }
    }
}

fn parse_batch_run_args(rest: &[String]) -> Result<Option<BatchRunArgs>> {
    let mut jobs_path: Option<PathBuf> = None;
    let mut workers = 1usize;
    let mut resume = false;
    let mut progress = false;
    let mut logs_override: Option<PathBuf> = None;
    let mut no_logs = false;
    let mut i = 0;
    while i < rest.len() {
        let arg = rest[i].as_str();
        if arg == "--help" || arg == "-h" {
            println!("{}", batch_help_text());
            return Ok(None);
        }
        if arg == "--jobs" || arg == "--logs" || arg == "--threads" {
            i += 1;
            let value = rest
                .get(i)
                .ok_or_else(|| GlazeError::usage(format!("{arg} needs a value")))?;
            if arg == "--jobs" {
                workers = value
                    .parse::<usize>()
                    .map_err(|_| GlazeError::usage(format!("invalid --jobs value '{value}'")))?;
                if workers == 0 {
                    return Err(GlazeError::usage("--jobs must be at least 1"));
                }
            } else if arg == "--threads" {
                let n = value
                    .parse::<usize>()
                    .map_err(|_| GlazeError::usage(format!("invalid --threads value '{value}'")))?;
                if n == 0 || n > 256 {
                    return Err(GlazeError::usage("--threads must be between 1 and 256"));
                }
                glaze_core::eval::set_threads_override(Some(n));
            } else {
                logs_override = Some(PathBuf::from(value));
            }
        } else if let Some(value) = arg.strip_prefix("--jobs=") {
            workers = value
                .parse::<usize>()
                .map_err(|_| GlazeError::usage(format!("invalid --jobs value '{value}'")))?;
            if workers == 0 {
                return Err(GlazeError::usage("--jobs must be at least 1"));
            }
        } else if let Some(value) = arg.strip_prefix("--logs=") {
            logs_override = Some(PathBuf::from(value));
        } else if let Some(value) = arg.strip_prefix("--threads=") {
            let n = value
                .parse::<usize>()
                .map_err(|_| GlazeError::usage(format!("invalid --threads value '{value}'")))?;
            if n == 0 || n > 256 {
                return Err(GlazeError::usage("--threads must be between 1 and 256"));
            }
            glaze_core::eval::set_threads_override(Some(n));
        } else if arg == "--resume" {
            resume = true;
        } else if arg == "--progress" {
            progress = true;
        } else if arg == "--no-logs" {
            no_logs = true;
        } else if arg.starts_with('-') {
            return Err(GlazeError::usage(format!(
                "unknown option '{arg}' for `glaze batch run`"
            )));
        } else {
            if jobs_path.is_some() {
                return Err(GlazeError::usage(
                    "`glaze batch run` accepts one job file path",
                ));
            }
            jobs_path = Some(PathBuf::from(arg));
        }
        i += 1;
    }
    let jobs_path = jobs_path
        .ok_or_else(|| GlazeError::usage("`glaze batch run` needs a manifest JSON or TOML path"))?;
    let logs = if no_logs {
        None
    } else if let Some(dir) = logs_override {
        Some(dir)
    } else {
        Some(batch::default_log_dir(&jobs_path))
    };
    Ok(Some(BatchRunArgs {
        jobs_path,
        workers,
        resume,
        progress,
        logs,
    }))
}

fn print_batch_issues(validation: &batch::BatchValidation) {
    for issue in &validation.issues {
        eprintln!("  job {}: {}: {}", issue.job, issue.field, issue.message);
    }
}

fn cmd_batch_run(rest: &[String]) -> Result<i32> {
    let Some(args) = parse_batch_run_args(rest)? else {
        return Ok(0);
    };
    let jobs_path = args.jobs_path;
    let validation = batch::validate_batch_file(&jobs_path)?;
    if !validation.valid {
        eprintln!(
            "INVALID batch job file '{}': {} validation problem(s):",
            jobs_path.display(),
            validation.issues.len()
        );
        print_batch_issues(&validation);
        return Ok(1);
    }
    let mut options = batch::BatchRunOptions {
        resume: args.resume,
        log_dir: args.logs.clone(),
        progress: None,
        report_path: None,
    };
    if args.progress {
        options.progress = Some(Arc::new(|event: batch::BatchProgress| match event {
            batch::BatchProgress::Started { index, total, id } => {
                println!("[start {index}/{total}] {id}");
            }
            batch::BatchProgress::Finished {
                index,
                total,
                id,
                status,
            } => {
                println!("[done {index}/{total}] {id}: {}", status.as_str());
            }
        }));
    }
    let report = batch::run_batch_file_with_options(&jobs_path, args.workers, None, &options)?;
    for job in &report.jobs {
        match job.status {
            BatchJobStatus::Ok if job.resumed => println!(
                "[ok/resumed] {}: wall {} ms, export {} ms, {} file(s), {} bytes -> {}",
                job.id,
                job.wall_ms,
                job.export_ms,
                job.files.len(),
                job.output_bytes,
                job.out
            ),
            BatchJobStatus::Ok => println!(
                "[ok] {}: wall {} ms, export {} ms, {} file(s), {} bytes -> {}",
                job.id,
                job.wall_ms,
                job.export_ms,
                job.files.len(),
                job.output_bytes,
                job.out
            ),
            BatchJobStatus::Failed => println!(
                "[failed] {}: wall {} ms, export {} ms, {} bytes; error: {}",
                job.id,
                job.wall_ms,
                job.export_ms,
                job.output_bytes,
                job.error.as_deref().unwrap_or("unknown error")
            ),
            BatchJobStatus::Cancelled => println!(
                "[cancelled] {}: {}",
                job.id,
                job.error.as_deref().unwrap_or("cancelled")
            ),
        }
    }
    println!(
        "Batch finished: {} ok, {} failed, {} cancelled, {} total; {} worker(s); wall {} ms; output {} bytes.",
        report.ok,
        report.failed,
        report.cancelled,
        report.total_jobs,
        report.workers,
        report.total_wall_ms,
        report.total_output_bytes
    );
    println!("Report: {}", batch::batch_report_path(&jobs_path).display());
    if let Some(dir) = &args.logs {
        println!("Job logs: {}", dir.display());
    }
    Ok(if report.failed == 0 && report.cancelled == 0 {
        0
    } else {
        1
    })
}

fn cmd_batch_validate(rest: &[String]) -> Result<i32> {
    if rest.iter().any(|a| a == "--help" || a == "-h") {
        println!("{}", batch_help_text());
        return Ok(0);
    }
    if rest.len() != 1 || rest[0].starts_with('-') {
        return Err(GlazeError::usage(
            "`glaze batch validate` needs one jobs JSON path",
        ));
    }
    let jobs_path = Path::new(&rest[0]);
    let validation = batch::validate_batch_file(jobs_path)?;
    if validation.valid {
        println!(
            "VALID batch job file '{}': {} job(s), no issues.",
            jobs_path.display(),
            validation.job_count
        );
        Ok(0)
    } else {
        eprintln!(
            "INVALID batch job file '{}': {} validation problem(s):",
            jobs_path.display(),
            validation.issues.len()
        );
        print_batch_issues(&validation);
        Ok(1)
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
    if let Some(command) = args.command {
        return cmd_graph_ops(command);
    }
    let args = args.render;
    let file = args.file.clone().ok_or_else(|| {
        GlazeError::usage("`glaze graph` needs a project file or a subcommand: tidy, unused or collapse")
    })?;
    let project = load_validated(&file)?;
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

fn cmd_graph_ops(command: GraphCommand) -> Result<i32> {
    match command {
        GraphCommand::Tidy {
            file,
            in_place: _,
            out,
            json,
        } => {
            let mut project = load_validated(&file)?;
            let report = glaze_core::graphops::tidy_project(&mut project)?;
            let dest = out.unwrap_or(file);
            save_project(&dest, &project)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report)
                        .map_err(|e| GlazeError::validation(e.to_string()))?
                );
            } else {
                println!(
                    "Tidied '{}': {} nodes in {} layers, {} moved, {}x{}; wrote {}",
                    report.project,
                    report.nodes,
                    report.layers,
                    report.moved,
                    report.width,
                    report.height,
                    dest.display()
                );
            }
            Ok(0)
        }
        GraphCommand::Unused { file, json } => {
            let project = load_validated(&file)?;
            let report = glaze_core::graphops::unused_nodes(&project)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report)
                        .map_err(|e| GlazeError::validation(e.to_string()))?
                );
            } else if report.nodes.is_empty() {
                println!("No unused nodes in '{}'.", report.project);
            } else {
                println!(
                    "{} unused node(s) in '{}':",
                    report.count, report.project
                );
                for n in &report.nodes {
                    println!("  {:<20} {:<22} {}", n.id, n.node_type, n.label);
                }
            }
            Ok(0)
        }
        GraphCommand::Collapse {
            file,
            nodes,
            name,
            json,
        } => {
            let mut project = load_validated(&file)?;
            let selected: Vec<String> = nodes
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            if selected.is_empty() {
                return Err(GlazeError::usage(
                    "--nodes needs at least one comma separated node id",
                ));
            }
            let report = glaze_core::graphops::collapse_nodes(&mut project, &selected, &name)?;
            save_project(&file, &project)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report)
                        .map_err(|e| GlazeError::validation(e.to_string()))?
                );
            } else {
                println!(
                    "Collapsed {} node(s) into group '{}' ({}), instance '{}': {} input(s), {} output(s), {} internal link(s); {} node(s) remain in {}",
                    report.collapsed_nodes,
                    report.name,
                    report.group_id,
                    report.node_id,
                    report.exposed_inputs,
                    report.exposed_outputs,
                    report.internal_connections,
                    report.remaining_nodes,
                    file.display()
                );
            }
            Ok(0)
        }
    }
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

#[derive(Clone)]
struct CliNode {
    id: String,
    category: String,
    doc: String,
    inputs: Vec<PortInfo>,
    outputs: Vec<PortInfo>,
    params: Vec<ParamInfo>,
    plugin: Option<String>,
}

fn cli_nodes(reg: &PluginRegistry) -> Vec<CliNode> {
    let mut out = Vec::new();
    for spec in node_specs() {
        let lookup = NodeLookup::Builtin(spec);
        out.push(CliNode {
            id: lookup.id().to_string(),
            category: lookup.category().as_str().to_string(),
            doc: lookup.doc().to_string(),
            inputs: lookup.inputs(),
            outputs: lookup.outputs(),
            params: lookup.params(),
            plugin: None,
        });
    }
    for p in &reg.nodes {
        let lookup = NodeLookup::Plugin(p);
        out.push(CliNode {
            id: lookup.id().to_string(),
            category: lookup.category().as_str().to_string(),
            doc: lookup.doc().to_string(),
            inputs: lookup.inputs(),
            outputs: lookup.outputs(),
            params: lookup.params(),
            plugin: Some(p.plugin_id.clone()),
        });
    }
    out
}

fn plugin_node_json(p: &glaze_core::plugins::PluginNode) -> serde_json::Value {
    let lookup = NodeLookup::Plugin(p);
    let ports = |ports: Vec<PortInfo>| -> Vec<serde_json::Value> {
        ports
            .into_iter()
            .map(|port| {
                serde_json::json!({
                    "name": port.name,
                    "type": port.ty.as_str(),
                    "optional": port.optional,
                    "doc": port.doc
                })
            })
            .collect()
    };
    let params: Vec<serde_json::Value> = lookup
        .params()
        .into_iter()
        .map(|param| {
            let mut obj = serde_json::json!({
                "name": param.name,
                "type": param.type_name,
                "default": param.default,
                "doc": param.doc
            });
            if let Some(min) = param.min {
                obj["min"] = serde_json::json!(min);
            }
            if let Some(max) = param.max {
                obj["max"] = serde_json::json!(max);
            }
            if !param.variants.is_empty() {
                obj["variants"] = serde_json::json!(param.variants);
            }
            obj
        })
        .collect();
    serde_json::json!({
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

fn plugin_nodes_markdown(reg: &PluginRegistry, version: &str) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "\n## Plugin-supplied nodes\n\nPlugin nodes come from the plain JSON specs in the plugins folder (see `docs/PLUGINS.md`). Active registry for this reference: **{} plugin node type(s)** from **{} plugin(s)**. Plugin nodes are expanded to their template before evaluation and are marked `[plugin]` in `glaze nodes`.\n",
        reg.nodes.len(),
        reg.plugins.len()
    ));
    for p in &reg.nodes {
        out.push_str(&format!(
            "\n### `{}` (plugin: `{}`)\n\n{}\n\n**Category:** {} · **Plugin:** `{}`\n",
            p.id,
            p.display_name,
            p.description,
            p.category.as_str(),
            p.plugin_id
        ));
        if p.inputs.is_empty() {
            out.push_str("\n**Inputs:** none\n");
        } else {
            out.push_str("\n**Inputs:**\n\n");
            for i in &p.inputs {
                out.push_str(&format!(
                    "- `{}` (`{}`{}) - {}\n",
                    i.name,
                    i.ty,
                    if i.optional { ", optional" } else { "" },
                    i.doc
                ));
            }
        }
        out.push_str("\n**Outputs:**\n\n");
        for o in NodeLookup::Plugin(p).outputs() {
            out.push_str(&format!(
                "- `{}` (`{}`) - {}\n",
                o.name,
                o.ty.as_str(),
                o.doc
            ));
        }
        if p.params.is_empty() {
            out.push_str("\n**Parameters:** none\n");
        } else {
            out.push_str("\n**Parameters:**\n\n| Name | Type | Default | Range / values | Description |\n|---|---|---|---|---|\n");
            for param in NodeLookup::Plugin(p).params() {
                let range = if !param.variants.is_empty() {
                    param.variants.join(", ")
                } else if let (Some(min), Some(max)) = (param.min, param.max) {
                    format!("{min}..={max}")
                } else {
                    "value".to_string()
                };
                out.push_str(&format!(
                    "| `{}` | {} | {} | {} | {} |\n",
                    param.name, param.type_name, param.default, range, param.doc
                ));
            }
        }
    }
    out.push_str(&format!(
        "\nGenerated from the active registry for Glaze v{version}.\n"
    ));
    out
}

fn cmd_nodes(args: NodesArgs) -> Result<i32> {
    let reg = active_registry();
    if args.markdown {
        print!("{}", node_reference_markdown(glaze_core::VERSION));
        if !reg.nodes.is_empty() {
            print!("{}", plugin_nodes_markdown(&reg, glaze_core::VERSION));
        }
        return Ok(0);
    }
    let all = cli_nodes(&reg);
    if let Some(c) = &args.category {
        if NodeCategory::parse(c).is_none() {
            return Err(GlazeError::usage(format!(
                "unknown category '{c}'; use generator, mask, filter, adjustment, operation, color, post or pbr"
            )));
        }
    }
    let q = args.query.as_ref().map(|s| s.to_ascii_lowercase());
    let matched: Vec<_> = all
        .iter()
        .filter(|s| {
            args.category
                .as_deref()
                .map(|c| s.category == c)
                .unwrap_or(true)
        })
        .filter(|s| match &q {
            None => true,
            Some(q) => {
                s.id.to_ascii_lowercase().contains(q)
                    || s.category.contains(q)
                    || s.doc.to_ascii_lowercase().contains(q)
                    || s.params
                        .iter()
                        .any(|p| p.name.to_ascii_lowercase().contains(q))
                    || s.plugin
                        .as_ref()
                        .map(|p| p.to_ascii_lowercase().contains(q))
                        .unwrap_or(false)
            }
        })
        .collect();
    if args.json {
        let arr: Vec<serde_json::Value> = matched
            .iter()
            .map(|entry| {
                if let Some(spec) = node_spec(&entry.id) {
                    let mut obj = node_to_json(spec);
                    obj["plugin"] = serde_json::json!(false);
                    obj
                } else {
                    reg.node(&entry.id)
                        .map(plugin_node_json)
                        .unwrap_or_else(|| serde_json::json!({"id": entry.id}))
                }
            })
            .collect();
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
            "No nodes match. The library has {} node types ({} built-in, {} plugin-supplied); run `glaze nodes` to list them.",
            all.len(),
            node_specs().len(),
            reg.nodes.len()
        );
        return Ok(0);
    }
    if args.full || q.is_some() || args.category.is_some() {
        for (i, entry) in matched.iter().enumerate() {
            if i > 0 {
                println!();
            }
            match &entry.plugin {
                Some(plugin) => println!(
                    "{}  [{}]  (plugin-supplied by {})",
                    entry.id, entry.category, plugin
                ),
                None => println!("{}  [{}]", entry.id, entry.category),
            }
            println!("  {}", entry.doc);
            if !entry.inputs.is_empty() {
                let ins: Vec<String> = entry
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
            if !entry.outputs.is_empty() {
                let outs: Vec<String> = entry
                    .outputs
                    .iter()
                    .map(|p| format!("{}:{}", p.name, p.ty.as_str()))
                    .collect();
                println!("  outputs: {}", outs.join(", "));
            }
            if !entry.params.is_empty() {
                println!("  params:");
                for p in &entry.params {
                    let range = match p.type_name.as_str() {
                        "float" | "int" => match (p.min, p.max) {
                            (Some(min), Some(max)) => {
                                format!("{} {min}..={max}, default {}", p.type_name, p.default)
                            }
                            _ => format!("{}, default {}", p.type_name, p.default),
                        },
                        "bool" => format!("bool, default {}", p.default),
                        "color" => format!("color #rrggbb, default {}", p.default),
                        "enum" => format!("enum [{}], default {}", p.variants.join("|"), p.default),
                        _ => format!("text, default \"{}\"", p.default),
                    };
                    println!("    {:<14} {:<48} {}", p.name, range, p.doc);
                }
            }
            if let Some(example) = glaze_core::nodes::node_example(&entry.id) {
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
        println!(
            "{:<22} {:<11} {:<24} {}",
            "ID", "CATEGORY", "SOURCE", "DESCRIPTION"
        );
        for entry in &matched {
            let mut doc: String = entry.doc.chars().take(78).collect();
            if entry.doc.chars().count() > 78 {
                doc.push_str("...");
            }
            let source = match &entry.plugin {
                Some(p) => format!("plugin:{p}"),
                None => "built-in".to_string(),
            };
            println!(
                "{:<22} {:<11} {:<24} {}",
                entry.id, entry.category, source, doc
            );
        }
        println!(
            "\n{} node types ({} built-in, {} plugin-supplied). Run `glaze nodes <query> --full` for parameters, or `glaze nodes --markdown` for the full reference.",
            all.len(),
            node_specs().len(),
            reg.nodes.len()
        );
    }
    Ok(0)
}

fn cmd_plugins(args: PluginsArgs) -> Result<i32> {
    match args.command {
        PluginsCommand::List { json } => {
            let dir = default_plugins_dir();
            let library = library::resolve_library_dir(None);
            let reg = glaze_core::plugins::load_registry_for_library(&dir, &library);
            if json {
                let plugins: Vec<serde_json::Value> = reg
                    .plugins
                    .iter()
                    .map(|p| {
                        serde_json::json!({
                            "id": p.id,
                            "name": p.name,
                            "description": p.description,
                            "source": p.source.display().to_string(),
                            "nodes": p.node_ids
                        })
                    })
                    .collect();
                let issues: Vec<serde_json::Value> = reg
                    .issues
                    .iter()
                    .map(|i| serde_json::json!({"path": i.path, "message": i.message}))
                    .collect();
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "plugins_dir": dir.display().to_string(),
                        "plugin_count": reg.plugins.len(),
                        "node_count": reg.nodes.len(),
                        "issue_count": reg.issues.len(),
                        "plugins": plugins,
                        "issues": issues
                    }))
                    .unwrap()
                );
                return Ok(0);
            }
            println!("Plugins folder: {}", dir.display());
            if reg.plugins.is_empty() {
                println!("No valid plugins installed.");
            } else {
                for p in &reg.plugins {
                    println!("  {} ({}) - {}", p.id, p.name, p.source.display());
                    for nid in &p.node_ids {
                        if let Some(n) = reg.node(nid) {
                            println!(
                                "      node {} [{}] (plugin-supplied by {}) - {}",
                                n.id,
                                n.category.as_str(),
                                p.id,
                                n.display_name
                            );
                        }
                    }
                }
            }
            for issue in &reg.issues {
                eprintln!("  invalid: {}: {} (skipped)", issue.path, issue.message);
            }
            println!(
                "Loaded {} plugin(s) supplying {} node type(s); {} invalid spec(s) reported and skipped.",
                reg.plugins.len(),
                reg.nodes.len(),
                reg.issues.len()
            );
            Ok(0)
        }
        PluginsCommand::Validate { path } => match validate_plugin_file(&path) {
            Ok(spec) => {
                println!(
                    "VALID plugin '{}' ({}): {} node type(s): {}",
                    spec.id,
                    spec.name,
                    spec.nodes.len(),
                    spec.nodes
                        .iter()
                        .map(|n| n.id.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                Ok(0)
            }
            Err(err) => {
                eprintln!("INVALID plugin spec {}: {err}", path.display());
                Ok(1)
            }
        },
        PluginsCommand::Install { path } => {
            let spec = match validate_plugin_file(&path) {
                Ok(spec) => spec,
                Err(err) => {
                    eprintln!("INVALID plugin spec {}: {err}", path.display());
                    return Ok(1);
                }
            };
            let dir = default_plugins_dir();
            let reg = PluginRegistry::load_dir(&dir);
            if reg.plugins.iter().any(|p| p.id == spec.id) {
                let existing = reg.plugins.iter().find(|p| p.id == spec.id).unwrap();
                if same_file(&existing.source, &path)? {
                    println!(
                        "Plugin '{}' is already installed at {}",
                        spec.id,
                        existing.source.display()
                    );
                    return Ok(0);
                }
                return Err(GlazeError::validation(format!(
                    "plugin id '{}' is already installed from {}; remove it first",
                    spec.id,
                    existing.source.display()
                )));
            }
            for node in &spec.nodes {
                if let Some(existing) = reg.node(&node.id) {
                    return Err(GlazeError::validation(format!(
                        "node id '{}' is already supplied by installed plugin '{}'",
                        node.id, existing.plugin_id
                    )));
                }
            }
            std::fs::create_dir_all(&dir)
                .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", dir.display())))?;
            let base = path
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| s.ends_with(".json"))
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("{}.json", spec.id));
            let mut dest = dir.join(&base);
            if dest.exists() && !same_file(&dest, &path)? {
                if let Ok(existing) = validate_plugin_file(&dest) {
                    if existing.id != spec.id {
                        dest = dir.join(format!("{}.json", spec.id.replace('.', "_")));
                    }
                }
            }
            if same_file(&dest, &path)? {
                println!(
                    "Plugin '{}' is already in the plugins folder at {}",
                    spec.id,
                    dest.display()
                );
                return Ok(0);
            }
            std::fs::copy(&path, &dest).map_err(|e| {
                GlazeError::io(format!(
                    "cannot install '{}' to '{}': {e}",
                    path.display(),
                    dest.display()
                ))
            })?;
            println!(
                "Installed plugin '{}' ({}) at {}; node types: {}",
                spec.id,
                spec.name,
                dest.display(),
                spec.nodes
                    .iter()
                    .map(|n| n.id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            Ok(0)
        }
        PluginsCommand::Remove { id } => {
            let dir = default_plugins_dir();
            if !dir.exists() {
                return Err(GlazeError::not_found(format!(
                    "plugin '{}' is not installed (plugins folder '{}' does not exist)",
                    id,
                    dir.display()
                )));
            }
            let mut found = None;
            let entries = std::fs::read_dir(&dir)
                .map_err(|e| GlazeError::io(format!("cannot read '{}': {e}", dir.display())))?;
            let mut files: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("json"))
                .collect();
            files.sort();
            for file in files {
                let Ok(text) = std::fs::read_to_string(&file) else {
                    continue;
                };
                let Ok(spec) = serde_json::from_str::<PluginSpec>(&text) else {
                    continue;
                };
                if spec.id == id {
                    found = Some(file);
                    break;
                }
            }
            let Some(file) = found else {
                return Err(GlazeError::not_found(format!(
                    "plugin '{}' is not installed in {}",
                    id,
                    dir.display()
                )));
            };
            std::fs::remove_file(&file)
                .map_err(|e| GlazeError::io(format!("cannot remove '{}': {e}", file.display())))?;
            println!("Removed plugin '{}' from {}", id, file.display());
            Ok(0)
        }
        PluginsCommand::PackList { library, json } => {
            let dir = library::resolve_library_dir(library.as_deref());
            let reg = glaze_core::packs::pack_registry(&dir)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&reg).unwrap());
                return Ok(0);
            }
            println!("Pack registry: {}", dir.display());
            if reg.packs.is_empty() {
                println!("No packs installed. Import one with `glaze plugins pack-import <folder>`.");
            }
            for pack in &reg.packs {
                println!(
                    "  {} ({}) v{} [{}] - {}",
                    pack.id,
                    pack.name,
                    pack.version,
                    if pack.enabled { "enabled" } else { "disabled" },
                    pack.source
                );
                println!(
                    "      {} material(s), {} group(s), {} node preset(s), {} plugin spec(s)",
                    pack.material_count,
                    pack.group_count,
                    pack.node_preset_count,
                    pack.plugins.len()
                );
                for p in &pack.plugins {
                    if p.loaded {
                        println!(
                            "      plugin {} [{}] loaded (nodes: {})",
                            p.id,
                            p.spec,
                            p.nodes.join(", ")
                        );
                    } else {
                        println!(
                            "      plugin {} [{}] skipped: {}",
                            p.id,
                            p.spec,
                            p.skip_reason.as_deref().unwrap_or("not loaded")
                        );
                    }
                }
            }
            for sk in &reg.skipped {
                eprintln!(
                    "  skipped plugin '{}' from pack '{}': {} ({})",
                    sk.plugin, sk.pack, sk.reason, sk.path
                );
            }
            println!(
                "{} pack(s), {} plugin spec(s) skipped.",
                reg.pack_count,
                reg.skipped.len()
            );
            Ok(0)
        }
        PluginsCommand::PackImport {
            pack,
            library,
            json,
        } => {
            let dir = library::resolve_library_dir(library.as_deref());
            let installed = glaze_core::packs::install_pack(&pack, &dir)?;
            glaze_core::plugins::reload_active_plugins_for_library(&dir);
            let reg = glaze_core::packs::pack_registry(&dir)?;
            let entry = reg.packs.iter().find(|p| p.id == installed.id).cloned();
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "installed": true,
                        "library_dir": dir.display().to_string(),
                        "pack": installed,
                        "registry_entry": entry,
                        "skipped": entry.as_ref().map(|p| p.skipped.clone()).unwrap_or_default()
                    }))
                    .unwrap()
                );
                return Ok(0);
            }
            println!(
                "Imported pack '{}' ({}) v{} from {} into {}",
                installed.id,
                installed.name,
                installed.version,
                pack.display(),
                dir.display()
            );
            println!(
                "  {} material(s), {} group(s), {} node preset(s), {} plugin spec(s)",
                installed.materials.len(),
                installed.groups.len(),
                installed.node_presets.len(),
                installed.plugins.len()
            );
            if let Some(entry) = &entry {
                for p in &entry.plugins {
                    if p.loaded {
                        println!(
                            "  plugin {} loaded (nodes: {})",
                            p.id,
                            p.nodes.join(", ")
                        );
                    } else {
                        println!(
                            "  plugin {} skipped: {}",
                            p.id,
                            p.skip_reason.as_deref().unwrap_or("not loaded")
                        );
                    }
                }
            }
            Ok(0)
        }
        PluginsCommand::PackExport {
            id,
            out,
            library,
            json,
        } => {
            let dir = library::resolve_library_dir(library.as_deref());
            let report = glaze_core::packs::export_installed_pack(&dir, &id, &out)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report).unwrap());
                return Ok(0);
            }
            println!(
                "Exported pack '{}' v{} to {} ({} file(s), {} bytes, deterministic sorted pack.json)",
                report.id,
                report.version,
                report.output,
                report.files.len(),
                report.total_bytes
            );
            Ok(0)
        }
        PluginsCommand::Example { out } => {
            let example: &str = include_str!("../../../plugins/plugin_checker_tile.json");
            std::fs::create_dir_all(&out)
                .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", out.display())))?;
            let dest = out.join("plugin_checker_tile.json");
            std::fs::write(&dest, example)
                .map_err(|e| GlazeError::io(format!("cannot write '{}': {e}", dest.display())))?;
            println!(
                "Wrote example plugin spec to {} ({} bytes); validate it with `glaze plugins validate {}`",
                dest.display(),
                example.len(),
                dest.display()
            );
            Ok(0)
        }
    }
}

fn same_file(a: &Path, b: &Path) -> Result<bool> {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => Ok(a == b),
        _ => Ok(a == b),
    }
}

fn group_port_list(ports: &[glaze_core::groups::GroupPort]) -> String {
    if ports.is_empty() {
        "(none)".to_string()
    } else {
        ports
            .iter()
            .map(|p| format!("{} <- {}.{}", p.name, p.node, p.port))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn cmd_groups(args: GroupsArgs) -> Result<i32> {
    match args.command {
        GroupsCommand::List { file, json } => {
            if let Some(file) = file {
                let project = load_validated(&file)?;
                let instances: Vec<_> = project
                    .nodes
                    .iter()
                    .filter(|n| n.node_type == GROUP_NODE_TYPE)
                    .collect();
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "path": file.display().to_string(),
                            "project": project.name,
                            "group_count": project.groups.len(),
                            "instance_count": instances.len(),
                            "groups": project.groups,
                            "instances": instances.iter().map(|n| serde_json::json!({
                                "id": n.id,
                                "group": n.group,
                                "name": n.label(),
                                "params": n.params
                            })).collect::<Vec<_>>()
                        }))
                        .unwrap()
                    );
                    return Ok(0);
                }
                println!(
                    "{}: {} saved group definition(s), {} group instance(s)",
                    file.display(),
                    project.groups.len(),
                    instances.len()
                );
                if project.groups.is_empty() {
                    println!("No groups in this project.");
                }
                for g in &project.groups {
                    println!(
                        "  group '{}' ({}) - {} node(s), {} internal connection(s)",
                        g.id,
                        g.name,
                        g.nodes.len(),
                        g.connections.len()
                    );
                    println!("    inputs:  {}", group_port_list(&g.inputs));
                    println!("    outputs: {}", group_port_list(&g.outputs));
                    if g.params.is_empty() {
                        println!("    params:  (none)");
                    } else {
                        println!(
                            "    params:  {}",
                            g.params
                                .iter()
                                .map(|p| format!("{} -> {}.{}", p.name, p.node, p.param))
                                .collect::<Vec<_>>()
                                .join(", ")
                        );
                    }
                }
                for n in instances {
                    println!(
                        "  instance '{}' -> group '{}' ({}){}",
                        n.id,
                        n.group.as_deref().unwrap_or("?"),
                        n.label(),
                        if n.params.is_empty() {
                            String::new()
                        } else {
                            format!(" params: {:?}", n.params)
                        }
                    );
                }
                Ok(0)
            } else {
                let mut entries = Vec::new();
                for preset in PRESETS {
                    if let Some(project) = load_preset(preset.id) {
                        if !project.groups.is_empty() {
                            entries.push((preset.id, preset.name, project));
                        }
                    }
                }
                if json {
                    let arr: Vec<_> = entries
                        .iter()
                        .map(|(id, name, p)| {
                            serde_json::json!({
                                "preset": id,
                                "preset_name": name,
                                "groups": p.groups,
                                "instances": p.nodes.iter().filter(|n| n.node_type == GROUP_NODE_TYPE).map(|n| serde_json::json!({"id": n.id, "group": n.group})).collect::<Vec<_>>()
                            })
                        })
                        .collect();
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({"presets": arr})).unwrap()
                    );
                    return Ok(0);
                }
                println!("No project file given; built-in presets that contain saved groups:");
                for (id, name, p) in &entries {
                    println!(
                        "  {} ({}) - group(s): {}, instance(s): {}",
                        id,
                        name,
                        p.groups
                            .iter()
                            .map(|g| g.id.as_str())
                            .collect::<Vec<_>>()
                            .join(", "),
                        p.nodes
                            .iter()
                            .filter(|n| n.node_type == GROUP_NODE_TYPE)
                            .count()
                    );
                }
                println!("Run `glaze groups list <in.glaze>` to inspect a project's groups.");
                Ok(0)
            }
        }
        GroupsCommand::Create {
            file,
            select,
            name,
            out,
        } => {
            let mut project = load_validated(&file)?;
            let selected: Vec<String> = select
                .iter()
                .flat_map(|s| s.split(','))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            if selected.is_empty() {
                return Err(GlazeError::usage("--select needs at least one node id"));
            }
            let created = create_group(&mut project, &selected, &name)?;
            let def = project
                .groups
                .iter()
                .find(|g| g.id == created.group_id)
                .expect("new group exists");
            let dest = out.unwrap_or_else(|| file.clone());
            save_project(&dest, &project)?;
            println!(
                "Created group '{}' ({}) from {} node(s); instance node id '{}'",
                created.group_id,
                def.name,
                selected.len(),
                created.node_id
            );
            println!("  exposed inputs:  {}", group_port_list(&def.inputs));
            println!("  exposed outputs: {}", group_port_list(&def.outputs));
            println!(
                "Saved {} (format v{}, {} nodes, {} connections)",
                dest.display(),
                project.version,
                project.nodes.len(),
                project.connections.len()
            );
            Ok(0)
        }
        GroupsCommand::Expand { file, out } => {
            let project = load_validated(&file)?;
            let group_instances = project
                .nodes
                .iter()
                .filter(|n| n.node_type == GROUP_NODE_TYPE)
                .count();
            let flat = expand_groups(&project)?;
            let node_ids: Vec<&str> = flat.nodes.iter().map(|n| n.id.as_str()).collect();
            match out {
                Some(dest) => {
                    save_project(&dest, &flat)?;
                    println!(
                        "Expanded {} group instance(s) from {} into {} flat node(s) and {} connection(s); saved {}",
                        group_instances,
                        file.display(),
                        flat.nodes.len(),
                        flat.connections.len(),
                        dest.display()
                    );
                }
                None => {
                    println!(
                        "Expanded {} group instance(s) from {} into {} flat node(s), {} connection(s) ({} group definition(s) removed from the flat view). No output file written; use --out PATH to save.",
                        group_instances,
                        file.display(),
                        flat.nodes.len(),
                        flat.connections.len(),
                        project.groups.len()
                    );
                    println!("Flat node ids: {}", node_ids.join(", "));
                }
            }
            if flat.nodes.iter().any(|n| n.node_type == GROUP_NODE_TYPE) {
                return Err(GlazeError::validation(
                    "internal error: expanded graph still contains a group node",
                ));
            }
            Ok(0)
        }
        GroupsCommand::Flatten {
            file,
            nodes,
            out,
            json,
        } => {
            let mut project = load_validated(&file)?;
            let targets: Vec<String> = if nodes.is_empty() {
                project
                    .nodes
                    .iter()
                    .filter(|n| n.node_type == GROUP_NODE_TYPE)
                    .map(|n| n.id.clone())
                    .collect()
            } else {
                nodes
            };
            if targets.is_empty() {
                return Err(GlazeError::usage(
                    "no group instances to flatten; pass --node <id> or use a project with groups",
                ));
            }
            let groups_before = project.groups.len();
            let mut flattened = Vec::new();
            for id in &targets {
                let ids = glaze_core::groups::flatten_group(&mut project, id)?;
                flattened.push(serde_json::json!({
                    "group_node": id,
                    "plain_nodes": ids
                }));
            }
            let remaining_instances = project
                .nodes
                .iter()
                .filter(|n| n.node_type == GROUP_NODE_TYPE)
                .count();
            let dest = out.clone().unwrap_or_else(|| file.clone());
            save_project(&dest, &project)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "path": file.display().to_string(),
                        "out": dest.display().to_string(),
                        "flattened": flattened,
                        "nodes": project.nodes.len(),
                        "connections": project.connections.len(),
                        "groups_before": groups_before,
                        "groups_after": project.groups.len(),
                        "group_instances_remaining": remaining_instances
                    }))
                    .unwrap()
                );
                return Ok(0);
            }
            println!(
                "Flattened {} group instance(s) in {} into plain nodes ({} nodes, {} connections, {} group instance(s) remaining); saved {}",
                targets.len(),
                file.display(),
                project.nodes.len(),
                project.connections.len(),
                remaining_instances,
                dest.display()
            );
            Ok(0)
        }
        GroupsCommand::Rename {
            file,
            group,
            name,
            description,
            out,
            json,
        } => {
            let mut project = load_validated(&file)?;
            glaze_core::groups::rename_group(&mut project, &group, &name, description.as_deref())?;
            let dest = out.unwrap_or_else(|| file.clone());
            save_project(&dest, &project)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "group": group,
                        "name": name,
                        "out": dest.display().to_string()
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Renamed group '{}' to '{}'; saved {}",
                    group,
                    name,
                    dest.display()
                );
            }
            Ok(0)
        }
        GroupsCommand::Expose {
            file,
            group,
            node,
            port,
            output,
            name,
            out,
            json,
        } => {
            let mut project = load_validated(&file)?;
            let exposed = glaze_core::groups::expose_port(
                &mut project,
                &group,
                !output,
                &node,
                &port,
                name.as_deref(),
            )?;
            let dest = out.unwrap_or_else(|| file.clone());
            save_project(&dest, &project)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "group": group,
                        "node": node,
                        "port": port,
                        "direction": if output { "output" } else { "input" },
                        "exposed_as": exposed,
                        "out": dest.display().to_string()
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Exposed {} port '{}.{}' on group '{}' as '{}'; saved {}",
                    if output { "output" } else { "input" },
                    node,
                    port,
                    group,
                    exposed,
                    dest.display()
                );
            }
            Ok(0)
        }
        GroupsCommand::Unexpose {
            file,
            group,
            name,
            output,
            out,
            json,
        } => {
            let mut project = load_validated(&file)?;
            glaze_core::groups::unexpose_port(&mut project, &group, !output, &name)?;
            let dest = out.unwrap_or_else(|| file.clone());
            save_project(&dest, &project)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "group": group,
                        "direction": if output { "output" } else { "input" },
                        "exposed_as": name,
                        "out": dest.display().to_string()
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Removed exposed {} '{}' from group '{}'; saved {}",
                    if output { "output" } else { "input" },
                    name,
                    group,
                    dest.display()
                );
            }
            Ok(0)
        }
        GroupsCommand::Reorder {
            file,
            group,
            name,
            index,
            output,
            out,
            json,
        } => {
            let mut project = load_validated(&file)?;
            glaze_core::groups::reorder_exposed_ports(&mut project, &group, !output, &name, index)?;
            let dest = out.unwrap_or_else(|| file.clone());
            save_project(&dest, &project)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "group": group,
                        "direction": if output { "output" } else { "input" },
                        "exposed_as": name,
                        "index": index,
                        "out": dest.display().to_string()
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Moved exposed {} '{}' to index {} on group '{}'; saved {}",
                    if output { "output" } else { "input" },
                    name,
                    index,
                    group,
                    dest.display()
                );
            }
            Ok(0)
        }
        GroupsCommand::Dissolve {
            file,
            group,
            out,
            json,
        } => {
            let mut project = load_validated(&file)?;
            let ids = glaze_core::groups::dissolve_group(&mut project, &group)?;
            let dest = out.unwrap_or_else(|| file.clone());
            save_project(&dest, &project)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "group": group,
                        "plain_nodes": ids,
                        "groups_remaining": project.groups.len(),
                        "out": dest.display().to_string()
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Dissolved group '{}': {} plain node(s), {} group definition(s) remaining; saved {}",
                    group,
                    ids.len(),
                    project.groups.len(),
                    dest.display()
                );
            }
            Ok(0)
        }
    }
}

fn split_pack_ref(text: &str) -> Result<(String, String)> {
    let (pack, entry) = text
        .split_once('/')
        .ok_or_else(|| GlazeError::usage(format!("expected <pack-id>/<entry-id>, got '{text}'")))?;
    if pack.trim().is_empty() || entry.trim().is_empty() {
        return Err(GlazeError::usage(format!(
            "expected <pack-id>/<entry-id>, got '{text}'"
        )));
    }
    Ok((pack.trim().to_string(), entry.trim().to_string()))
}

fn cmd_packs(args: PacksArgs) -> Result<i32> {
    match args.command {
        PacksCommand::List { library, json } => {
            let dir = library::resolve_library_dir(library.as_deref());
            let packs = glaze_core::packs::list_packs(&dir)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "library": dir.display().to_string(),
                        "packs": packs
                    }))
                    .unwrap()
                );
                return Ok(0);
            }
            if packs.is_empty() {
                println!(
                    "No packs installed in {}. Install one with `glaze pack install <dir>` or `glaze pack install-starter`.",
                    dir.display()
                );
                return Ok(0);
            }
            for pack in &packs {
                println!(
                    "{}  {}  - {} material(s), {} node preset(s)  ({})",
                    pack.id,
                    pack.name,
                    pack.materials.len(),
                    pack.node_presets.len(),
                    pack.path
                );
                for line in glaze_core::packs::pack_entries(pack) {
                    println!("  {line}");
                }
            }
            Ok(0)
        }
        PacksCommand::Install {
            pack,
            library,
            json,
        } => {
            let dir = library::resolve_library_dir(library.as_deref());
            let installed = glaze_core::packs::install_pack(&pack, &dir)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "installed": true,
                        "library": dir.display().to_string(),
                        "pack": installed
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Installed pack '{}' ({} material(s), {} node preset(s)) into {}",
                    installed.id,
                    installed.materials.len(),
                    installed.node_presets.len(),
                    installed.path
                );
            }
            Ok(0)
        }
        PacksCommand::InstallStarter { library, json } => {
            let dir = library::resolve_library_dir(library.as_deref());
            let installed = glaze_core::packs::install_bundled_pack(&dir)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "installed": true,
                        "library": dir.display().to_string(),
                        "pack": installed
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Installed bundled starter pack '{}' ({} material(s), {} node preset(s)) into {}",
                    installed.id,
                    installed.materials.len(),
                    installed.node_presets.len(),
                    installed.path
                );
            }
            Ok(0)
        }
        PacksCommand::Remove { id, library, json } => {
            let dir = library::resolve_library_dir(library.as_deref());
            let removed = glaze_core::packs::remove_pack(&dir, &id)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "removed": true,
                        "pack": removed.id
                    }))
                    .unwrap()
                );
            } else {
                println!("Removed pack '{}' from {}", removed.id, dir.display());
            }
            Ok(0)
        }
        PacksCommand::Apply {
            preset,
            file,
            node,
            out,
            library,
            json,
        } => {
            let (pack_id, preset_id) = split_pack_ref(&preset)?;
            let dir = library::resolve_library_dir(library.as_deref());
            let pack = glaze_core::packs::find_pack(&dir, &pack_id)?;
            let mut project = load_validated(&file)?;
            glaze_core::packs::apply_node_preset(&mut project, &pack, &preset_id, &node)?;
            let dest = out.unwrap_or_else(|| file.clone());
            save_project(&dest, &project)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "pack": pack_id,
                        "preset": preset_id,
                        "node": node,
                        "out": dest.display().to_string()
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Applied node preset '{}:{}' to node '{}' and saved {}",
                    pack_id,
                    preset_id,
                    node,
                    dest.display()
                );
            }
            Ok(0)
        }
        PacksCommand::Export {
            project,
            out,
            id,
            name,
            description,
            group,
            thumbnail,
            json,
        } => {
            let loaded = load_validated(&project)?;
            let id = id.unwrap_or_else(|| {
                let stem = project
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
            });
            let name = name.unwrap_or_else(|| loaded.name.clone());
            let exported = glaze_core::packs::export_pack_from_project(
                &loaded,
                &out,
                &id,
                &name,
                &description,
                group.as_deref(),
                thumbnail.as_deref(),
            )?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "exported": true,
                        "path": out.display().to_string(),
                        "pack": exported
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Saved pack '{}' ({} material(s), {} group preset(s), {} node preset(s)) to {}",
                    exported.id,
                    exported.materials.len(),
                    exported.groups.len(),
                    exported.node_presets.len(),
                    out.display()
                );
            }
            Ok(0)
        }
        PacksCommand::Insert {
            preset,
            file,
            out,
            library,
            json,
        } => {
            let (pack_id, preset_id) = split_pack_ref(&preset)?;
            let dir = library::resolve_library_dir(library.as_deref());
            let pack = glaze_core::packs::find_pack(&dir, &pack_id)?;
            let mut project = load_validated(&file)?;
            let (group_id, node_id) =
                glaze_core::packs::insert_group_preset(&mut project, &pack, &preset_id, None)?;
            let dest = out.unwrap_or_else(|| file.clone());
            save_project(&dest, &project)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "pack": pack_id,
                        "preset": preset_id,
                        "group_id": group_id,
                        "node_id": node_id,
                        "out": dest.display().to_string()
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Inserted group preset '{}:{}' as group '{}' instance '{}' and saved {}",
                    pack_id,
                    preset_id,
                    group_id,
                    node_id,
                    dest.display()
                );
            }
            Ok(0)
        }
        PacksCommand::Material {
            material,
            out,
            library,
            json,
        } => {
            let (pack_id, material_id) = split_pack_ref(&material)?;
            let dir = library::resolve_library_dir(library.as_deref());
            let pack = glaze_core::packs::find_pack(&dir, &pack_id)?;
            let project = glaze_core::packs::material_project(&pack, &material_id)?;
            save_project(&out, &project)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "pack": pack_id,
                        "material": material_id,
                        "out": out.display().to_string(),
                        "nodes": project.nodes.len(),
                        "resolution": project.resolution
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Wrote material preset '{}:{}' to {}",
                    pack_id,
                    material_id,
                    out.display()
                );
            }
            Ok(0)
        }
    }
}

fn cmd_packs_alt(args: PacksAltArgs) -> Result<i32> {
    match args.command {
        PacksAltCommand::List { library, json } => {
            let dir = library::resolve_library_dir(library.as_deref());
            let packs = glaze_core::packs::list_packs(&dir)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "library": dir.display().to_string(),
                        "packs": packs
                    }))
                    .unwrap()
                );
                return Ok(0);
            }
            if packs.is_empty() {
                println!(
                    "No packs installed in {}. Install one with `glaze packs install <dir>`.",
                    dir.display()
                );
                return Ok(0);
            }
            for pack in &packs {
                println!(
                    "{}  {}  [{}]  - {} material(s), {} group preset(s), {} node preset(s), {} plugin(s)  ({})",
                    pack.id,
                    pack.name,
                    if pack.enabled { "enabled" } else { "disabled" },
                    pack.materials.len(),
                    pack.groups.len(),
                    pack.node_presets.len(),
                    pack.plugins.len(),
                    pack.path
                );
                for line in glaze_core::packs::pack_entries(pack) {
                    println!("  {line}");
                }
            }
            Ok(0)
        }
        PacksAltCommand::Install {
            pack,
            library,
            json,
        } => {
            let dir = library::resolve_library_dir(library.as_deref());
            let installed = glaze_core::packs::install_pack(&pack, &dir)?;
            glaze_core::plugins::reload_active_plugins_for_library(&dir);
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "installed": true,
                        "library": dir.display().to_string(),
                        "pack": installed
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Installed pack '{}' ({} material(s), {} group preset(s), {} node preset(s), {} plugin(s)) into {}",
                    installed.id,
                    installed.materials.len(),
                    installed.groups.len(),
                    installed.node_presets.len(),
                    installed.plugins.len(),
                    installed.path
                );
            }
            Ok(0)
        }
        PacksAltCommand::Verify { pack, json } => {
            let report = glaze_core::packs::verify_pack_folder(&pack)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report).unwrap());
            } else if report.valid {
                println!(
                    "VALID pack '{}' ({}): {} file(s), {} bytes; checks: {}.",
                    report.pack_id.as_deref().unwrap_or("?"),
                    report.name.as_deref().unwrap_or("?"),
                    report.files,
                    report.total_bytes,
                    report.checks.join(", ")
                );
            } else {
                println!(
                    "REFUSED pack '{}': {} file(s), {} bytes.",
                    pack.display(),
                    report.files,
                    report.total_bytes
                );
                for err in &report.errors {
                    println!("  - {err}");
                }
            }
            Ok(if report.valid { 0 } else { 2 })
        }
        PacksAltCommand::Enable { id, library, json } => {
            let dir = library::resolve_library_dir(library.as_deref());
            let pack = glaze_core::packs::set_pack_enabled(&dir, &id, true)?;
            glaze_core::plugins::reload_active_plugins_for_library(&dir);
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "enabled": true,
                        "pack": pack
                    }))
                    .unwrap()
                );
            } else {
                println!("Enabled pack '{}'", pack.id);
            }
            Ok(0)
        }
        PacksAltCommand::Disable { id, library, json } => {
            let dir = library::resolve_library_dir(library.as_deref());
            let pack = glaze_core::packs::set_pack_enabled(&dir, &id, false)?;
            glaze_core::plugins::reload_active_plugins_for_library(&dir);
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "enabled": false,
                        "pack": pack
                    }))
                    .unwrap()
                );
            } else {
                println!("Disabled pack '{}'", pack.id);
            }
            Ok(0)
        }
        PacksAltCommand::Remove { id, library, json } => {
            let dir = library::resolve_library_dir(library.as_deref());
            let removed = glaze_core::packs::remove_pack(&dir, &id)?;
            glaze_core::plugins::reload_active_plugins_for_library(&dir);
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "removed": true,
                        "pack": removed.id
                    }))
                    .unwrap()
                );
            } else {
                println!("Removed pack '{}' from {}", removed.id, dir.display());
            }
            Ok(0)
        }
    }
}

fn cmd_queue(args: QueueArgs) -> Result<i32> {
    match args.command {
        QueueCommand::Run {
            file,
            resume,
            progress,
            state,
            queue_log_dir,
            json,
            workers,
            listen,
            secret,
            auth_token,
            retry_attempts,
            retry_base_ms,
            tls_cert,
            tls_key,
            tls_ca,
            tls_server_name,
            stale_timeout_ms,
        } => {
            glaze_core::queue::set_queue_log_dir_override(queue_log_dir.clone());
            let prev_stale = if let Some(ms) = stale_timeout_ms {
                let prev = std::env::var("GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS").ok();
                std::env::set_var("GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS", ms.to_string());
                Some(prev)
            } else {
                None
            };
            let secret = secret.or_else(|| std::env::var("GLAZE_QUEUE_SECRET").ok());
            let auth_token = auth_token.or_else(|| std::env::var("GLAZE_QUEUE_AUTH_TOKEN").ok());
            let retry_attempts = retry_attempts
                .or_else(|| {
                    std::env::var("GLAZE_QUEUE_RETRY_ATTEMPTS")
                        .ok()
                        .and_then(|v| v.parse().ok())
                })
                .unwrap_or(5);
            let retry_base_ms = retry_base_ms
                .or_else(|| {
                    std::env::var("GLAZE_QUEUE_RETRY_BASE_MS")
                        .ok()
                        .and_then(|v| v.parse().ok())
                })
                .unwrap_or(100);
            let tls_server_name =
                tls_server_name.or_else(|| std::env::var("GLAZE_QUEUE_TLS_SERVER_NAME").ok());
            let cb: Option<Arc<dyn Fn(glaze_core::queue::QueueProgress) + Send + Sync>> =
                if progress {
                    let json_progress = json;
                    Some(Arc::new(move |event| match event {
                        glaze_core::queue::QueueProgress::Started { index, total, id } => {
                            if json_progress {
                                eprintln!("[start {}/{total}] {id}", index + 1);
                            } else {
                                println!("[start {}/{total}] {id}", index + 1);
                            }
                        }
                        glaze_core::queue::QueueProgress::Finished {
                            index,
                            total,
                            id,
                            status,
                        } => {
                            if json_progress {
                                eprintln!("[done {}/{total}] {id} ({status})", index + 1);
                            } else {
                                println!("[done {}/{total}] {id} ({status})", index + 1);
                            }
                        }
                        glaze_core::queue::QueueProgress::WorkerJoined { worker_id } => {
                            if progress {
                                if json_progress {
                                    eprintln!("[worker] {worker_id} joined");
                                } else {
                                    println!("[worker] {worker_id} joined");
                                }
                            }
                        }
                        glaze_core::queue::QueueProgress::TileStarted { .. }
                        | glaze_core::queue::QueueProgress::TileFinished { .. } => {}
                    }))
                } else {
                    None
                };
            let summary = match workers {
                None => glaze_core::queue::run_queue_file_with_options(
                    &file,
                    state.as_deref(),
                    resume,
                    None,
                    cb,
                    &glaze_core::queue::QueueRunOptions {
                        log_dir: queue_log_dir.clone(),
                    },
                )?,
                Some(n) => {
                    let listener = std::net::TcpListener::bind(&listen).map_err(|e| {
                        GlazeError::io(format!("cannot bind coordinator listener '{listen}': {e}"))
                    })?;
                    let addr = listener.local_addr().map_err(|e| {
                        GlazeError::io(format!("cannot read coordinator address: {e}"))
                    })?;
                    if progress {
                        eprintln!("Coordinator listening on {addr} with {n} local worker(s)");
                    }
                    let exe = std::env::current_exe().map_err(|e| {
                        GlazeError::io(format!("cannot find glaze executable: {e}"))
                    })?;
                    let worker_ca = tls_ca.clone().or_else(|| tls_cert.clone());
                    let security = glaze_core::queue_dist::QueueSecurity {
                        secret: secret.clone(),
                        auth_token: auth_token.clone(),
                        tls_cert: tls_cert.clone(),
                        tls_key: tls_key.clone(),
                        tls_ca: worker_ca.clone(),
                        tls_server_name: tls_server_name.clone(),
                        retry_attempts,
                        retry_base_ms,
                    };
                    let mut children = Vec::new();
                    for i in 0..n {
                        let mut cmd = std::process::Command::new(&exe);
                        if let Some(t) = glaze_core::eval::threads_override() {
                            cmd.arg("--threads").arg(t.to_string());
                        }
                        cmd.arg("queue")
                            .arg("worker")
                            .arg("--coordinator")
                            .arg(addr.to_string())
                            .arg("--id")
                            .arg(format!("local-{}", i + 1))
                            .stdin(std::process::Stdio::null())
                            .stdout(std::process::Stdio::null())
                            .stderr(std::process::Stdio::null());
                        if let Some(secret) = &secret {
                            cmd.env("GLAZE_QUEUE_SECRET", secret);
                        } else {
                            cmd.env_remove("GLAZE_QUEUE_SECRET");
                        }
                        if let Some(token) = &auth_token {
                            cmd.env("GLAZE_QUEUE_AUTH_TOKEN", token);
                        } else {
                            cmd.env_remove("GLAZE_QUEUE_AUTH_TOKEN");
                        }
                        cmd.env("GLAZE_QUEUE_RETRY_ATTEMPTS", retry_attempts.to_string());
                        cmd.env("GLAZE_QUEUE_RETRY_BASE_MS", retry_base_ms.to_string());
                        if let Some(ca) = &worker_ca {
                            cmd.env("GLAZE_QUEUE_TLS_CA", ca);
                        } else {
                            cmd.env_remove("GLAZE_QUEUE_TLS_CA");
                        }
                        if let Some(name) = &tls_server_name {
                            cmd.env("GLAZE_QUEUE_TLS_SERVER_NAME", name);
                        } else {
                            cmd.env_remove("GLAZE_QUEUE_TLS_SERVER_NAME");
                        }
                        let child = cmd.spawn().map_err(|e| {
                            GlazeError::io(format!("cannot start local worker: {e}"))
                        })?;
                        children.push(child);
                    }
                    let result = glaze_core::queue_dist::run_queue_on_listener_with_security(
                        listener,
                        &file,
                        state.as_deref(),
                        resume,
                        None,
                        cb,
                        &security,
                    );
                    // Workers normally exit on the coordinator Shutdown message.
                    // Give them a short grace period, then kill any stragglers
                    // (for example workers still connecting during an all-resumed run).
                    let workers_joined =
                        matches!(&result, Ok(summary) if !summary.workers.is_empty());
                    for child in &mut children {
                        if !workers_joined {
                            let _ = child.kill();
                            let _ = child.wait();
                            continue;
                        }
                        let mut exited = false;
                        for _ in 0..40 {
                            if child.try_wait().ok().flatten().is_some() {
                                exited = true;
                                break;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(5));
                        }
                        if !exited {
                            let _ = child.kill();
                            let _ = child.wait();
                        }
                    }
                    result?
                }
            };
            if let Some(prev) = prev_stale {
                match prev {
                    Some(v) => std::env::set_var("GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS", v),
                    None => std::env::remove_var("GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS"),
                }
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&summary).unwrap());
                return Ok(summary.exit_code());
            }
            for job in &summary.jobs {
                match job.status.as_str() {
                    "ok" => println!(
                        "[ok{}] {}: {} {} at {} px, {} file(s), {} bytes -> {}",
                        if job.resumed { "/resumed" } else { "" },
                        job.id,
                        job.target,
                        job.format,
                        job.size,
                        job.files.len(),
                        job.output_bytes,
                        job.out
                    ),
                    "failed" => println!(
                        "[failed] {}: {}",
                        job.id,
                        job.error.as_deref().unwrap_or("unknown error")
                    ),
                    other => println!(
                        "[{other}] {}: {}",
                        job.id,
                        job.error.as_deref().unwrap_or("not run")
                    ),
                }
            }
            println!(
                "Queue finished: {} ok, {} failed, {} cancelled, {} pending, {} total; {} resumed; wall {} ms; output {} bytes.",
                summary.ok,
                summary.failed,
                summary.cancelled,
                summary.pending,
                summary.total_jobs,
                summary.resumed,
                summary.total_wall_ms,
                summary.total_output_bytes
            );
            if !summary.workers.is_empty() {
                println!(
                    "Workers: {}; tiles: {}/{}; requeues: {}.",
                    summary.workers.join(", "),
                    summary.tiles_done,
                    summary.tiles_total,
                    summary.requeues
                );
            }
            println!("State: {}", summary.state_file);
            Ok(summary.exit_code())
        }
        QueueCommand::Drain {
            file,
            state,
            queue_log_dir,
            workers,
            stale_timeout_ms,
            secret,
            auth_token,
            retry_attempts,
            retry_base_ms,
            tls_cert,
            tls_key,
            tls_ca,
            tls_server_name,
            json,
        } => {
            glaze_core::queue::set_queue_log_dir_override(queue_log_dir.clone());
            let prev_stale = if let Some(ms) = stale_timeout_ms {
                let prev = std::env::var("GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS").ok();
                std::env::set_var("GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS", ms.to_string());
                Some(prev)
            } else {
                None
            };
            let secret = secret.or_else(|| std::env::var("GLAZE_QUEUE_SECRET").ok());
            let auth_token = auth_token.or_else(|| std::env::var("GLAZE_QUEUE_AUTH_TOKEN").ok());
            let tls_server_name = tls_server_name
                .or_else(|| std::env::var("GLAZE_QUEUE_TLS_SERVER_NAME").ok());
            let worker_ca = tls_ca.clone().or_else(|| tls_cert.clone());
            let retry_attempts = retry_attempts
                .or_else(|| {
                    std::env::var("GLAZE_QUEUE_RETRY_ATTEMPTS")
                        .ok()
                        .and_then(|v| v.parse().ok())
                })
                .unwrap_or(5);
            let retry_base_ms = retry_base_ms
                .or_else(|| {
                    std::env::var("GLAZE_QUEUE_RETRY_BASE_MS")
                        .ok()
                        .and_then(|v| v.parse().ok())
                })
                .unwrap_or(100);
            let drain_security = glaze_core::queue_dist::QueueSecurity {
                secret,
                auth_token,
                tls_cert,
                tls_key,
                tls_ca: worker_ca,
                tls_server_name,
                retry_attempts,
                retry_base_ms,
            };
            let result = match workers {
                Some(n) => glaze_core::queue_dist::drain_queue_distributed_local(
                    &file,
                    state.as_deref(),
                    None,
                    n,
                    &drain_security,
                ),
                None => glaze_core::queue::drain_queue_file(&file, state.as_deref(), None),
            };
            if let Some(prev) = prev_stale {
                match prev {
                    Some(v) => std::env::set_var("GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS", v),
                    None => std::env::remove_var("GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS"),
                }
            }
            let summary = result?;
            if json {
                let mut value = serde_json::to_value(&summary).unwrap_or(serde_json::Value::Null);
                if let Some(obj) = value.as_object_mut() {
                    obj.insert("drained".to_string(), serde_json::json!(true));
                    obj.insert(
                        "exit_code".to_string(),
                        serde_json::json!(summary.exit_code()),
                    );
                    obj.insert(
                        "workers_stopped".to_string(),
                        serde_json::json!(summary.workers.len()),
                    );
                }
                println!("{}", serde_json::to_string_pretty(&value).unwrap());
                return Ok(summary.exit_code());
            }
            println!(
                "Queue drained: {} ok, {} failed, {} cancelled, {} pending, {} total; {} worker(s) stopped; state {}.",
                summary.ok,
                summary.failed,
                summary.cancelled,
                summary.pending,
                summary.total_jobs,
                summary.workers.len(),
                summary.state_file
            );
            Ok(summary.exit_code())
        }
        QueueCommand::Worker {
            coordinator,
            id,
            secret,
            auth_token,
            retry_attempts,
            retry_base_ms,
            tls_ca,
            tls_server_name,
        } => {
            let worker_id = id.unwrap_or_else(|| format!("worker-{}", std::process::id()));
            let retry_attempts = retry_attempts
                .or_else(|| {
                    std::env::var("GLAZE_QUEUE_RETRY_ATTEMPTS")
                        .ok()
                        .and_then(|v| v.parse().ok())
                })
                .unwrap_or(5);
            let retry_base_ms = retry_base_ms
                .or_else(|| {
                    std::env::var("GLAZE_QUEUE_RETRY_BASE_MS")
                        .ok()
                        .and_then(|v| v.parse().ok())
                })
                .unwrap_or(100);
            let security = glaze_core::queue_dist::QueueSecurity {
                secret: secret.or_else(|| std::env::var("GLAZE_QUEUE_SECRET").ok()),
                auth_token: auth_token
                    .or_else(|| std::env::var("GLAZE_QUEUE_AUTH_TOKEN").ok()),
                tls_cert: None,
                tls_key: None,
                tls_ca: tls_ca
                    .or_else(|| std::env::var("GLAZE_QUEUE_TLS_CA").ok().map(PathBuf::from)),
                tls_server_name: tls_server_name
                    .or_else(|| std::env::var("GLAZE_QUEUE_TLS_SERVER_NAME").ok()),
                retry_attempts,
                retry_base_ms,
            };
            eprintln!(
                "Worker {worker_id} joining {coordinator}{}",
                if security.tls_ca.is_some() {
                    " over TLS"
                } else {
                    ""
                }
            );
            glaze_core::queue_dist::run_worker_with_options(
                &coordinator,
                &worker_id,
                None,
                &security,
            )?;
            eprintln!("Worker {worker_id} stopped");
            Ok(0)
        }
        QueueCommand::Cert { out, host } => {
            let (cert, key) = glaze_core::queue_dist::generate_self_signed_cert(&out, &host)?;
            println!("certificate: {}", cert.display());
            println!("key: {}", key.display());
            Ok(0)
        }
        QueueCommand::Status { file, state, json } => {
            let status = glaze_core::queue::queue_status(&file, state.as_deref())?;
            if json {
                println!("{}", serde_json::to_string_pretty(&status).unwrap());
                return Ok(0);
            }
            println!(
                "Queue {}: {} job(s), {} ok, {} failed, {} cancelled, {} pending; state {}",
                status.queue_file,
                status.total_jobs,
                status.ok,
                status.failed,
                status.cancelled,
                status.pending,
                if status.has_state {
                    status.state_file.as_str()
                } else {
                    "(not run yet)"
                }
            );
            for job in &status.jobs {
                println!(
                    "  [{}] {}: {} {} at {} px{} -> {}",
                    job.status,
                    job.id,
                    job.target,
                    job.format,
                    job.size,
                    if job.priority != 0 {
                        format!(" priority {}", job.priority)
                    } else {
                        String::new()
                    },
                    job.out
                );
            }
            Ok(0)
        }
        QueueCommand::Validate { file, json } => {
            let queue = glaze_core::queue::load_queue_file(&file)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "valid": true,
                        "queue_file": file.display().to_string(),
                        "jobs": queue.jobs.len()
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "VALID queue file '{}': {} job(s), no issues.",
                    file.display(),
                    queue.jobs.len()
                );
            }
            Ok(0)
        }
    }
}

fn layer_mask_arg(text: Option<&str>) -> Result<Option<Option<glaze_core::graph::PortRef>>> {
    match text {
        None => Ok(None),
        Some(t) if t.trim().eq_ignore_ascii_case("none") => Ok(Some(None)),
        Some(t) => Ok(Some(Some(layers::parse_mask(t)?))),
    }
}

fn cmd_layers(args: LayersArgs) -> Result<i32> {
    match args.command {
        LayersCommand::Flatten { file, out, json } => {
            let mut project = load_validated(&file)?;
            let report = layers::flatten_stack(&mut project)?;
            let dest = out.unwrap_or_else(|| file.clone());
            save_project(&dest, &project)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "path": dest.display().to_string(),
                        "project": project.name,
                        "report": report
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Flattened {} layer(s) ({} active) into {} plain node(s) in {}: {} -> {} node(s), {} -> {} connection(s), {} node(s) pruned.",
                    report.layer_count,
                    report.active_layers,
                    report.new_node_ids.len(),
                    dest.display(),
                    report.nodes_before,
                    report.nodes_after,
                    report.connections_before,
                    report.connections_after,
                    report.nodes_pruned
                );
                println!(
                    "  new nodes: {}; final material '{}'.",
                    report.new_node_ids.join(", "),
                    report.material_node_id
                );
                if report.groups_expanded {
                    println!("  note: group instances were expanded into plain nodes first.");
                }
                if report.animation_cleared {
                    println!("  note: the timeline animation was cleared because its tracks referred to replaced nodes.");
                }
            }
            Ok(0)
        }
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
        LayerCommand::Flatten { file, out, json } => {
            let mut project = load_validated(&file)?;
            let report = layers::flatten_layer_stack(&mut project)?;
            let dest = out.unwrap_or_else(|| file.clone());
            save_project(&dest, &project)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "path": dest.display().to_string(),
                        "project": project.name,
                        "report": report
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Flattened {} layer(s) ({} active) into baked material node '{}' in {}: {} -> {} node(s), {} -> {} connection(s), {} byte stack.",
                    report.layer_count,
                    report.active_layers,
                    report.node_id,
                    dest.display(),
                    report.nodes_before,
                    report.nodes_after,
                    report.connections_before,
                    report.connections_after,
                    report.stack_bytes
                );
                if report.animation_cleared {
                    println!("  note: the timeline animation was cleared because its tracks referred to replaced nodes.");
                }
            }
            Ok(0)
        }
    }
}

fn eval_device_arg(device: Option<&str>) -> Result<EvalDevice> {
    match device {
        Some(text) => EvalDevice::parse(text).ok_or_else(|| {
            GlazeError::usage(format!("unknown --device '{text}': use auto, cpu or gpu"))
        }),
        None => Ok(EvalDevice::from_env()),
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
    /// For the glTF target: also embed the PNG maps and a swatch quad in a self-contained <name>.glb
    #[arg(long)]
    glb: bool,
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
    let mut selected: Vec<String> = selected;
    let project = load_validated(&args.file)?;
    if project
        .channel_pack
        .as_ref()
        .map(|p| p.enabled)
        .unwrap_or(false)
        && !selected.iter().any(|m| m == "packed")
    {
        selected.push("packed".to_string());
    }
    let selected_refs: Vec<&str> = selected.iter().map(|s| s.as_str()).collect();
    let req = ExportRequest {
        target,
        format,
        color_space,
        normal_convention: normal,
        selected: &selected_refs,
        material: args.material,
        glb: args.glb,
    };
    let resolution = args.size.unwrap_or(project.resolution as usize);
    let t0 = Instant::now();
    let (resolution, memory, report, t_eval, t_export) =
        if glaze_core::eval::streaming_for_resolution(resolution) {
            // v2.9.0: streamed evaluation and row-streamed export at 2048 px and above.
            let streamed = glaze_core::eval::evaluate_streamed_maps_with_threads(
                &project,
                args.size.map(|s| s as usize),
                glaze_core::eval::default_eval_threads(),
            )?;
            let resolution = streamed.resolution;
            let memory = streamed.memory.clone();
            let t_eval = t0.elapsed();
            let maps = streamed.maps;
            let t1 = Instant::now();
            let report = match interchange::export_target_streamed(
                &maps,
                &project.name,
                project.seed,
                &args.out,
                &req,
            )? {
                Some(report) => report,
                None => {
                    let material = maps.materialize()?;
                    interchange::export_target(
                        &material,
                        &project.name,
                        project.seed,
                        &args.out,
                        &req,
                    )?
                }
            };
            let t_export = t1.elapsed();
            (resolution, memory, report, t_eval, t_export)
        } else {
            let ev = evaluate_auto(&project, args.size)?;
            let t_eval = t0.elapsed();
            let memory = ev.memory.clone();
            let resolution = ev.resolution;
            let t1 = Instant::now();
            let report = interchange::export_target(
                &ev.material,
                &project.name,
                project.seed,
                &args.out,
                &req,
            )?;
            let t_export = t1.elapsed();
            (resolution, memory, report, t_eval, t_export)
        };
    if args.json {
        let out = serde_json::json!({
            "out_dir": args.out.display().to_string(),
            "eval_seconds": t_eval.as_secs_f64(),
            "export_seconds": t_export.as_secs_f64(),
            "memory": memory,
            "report": report,
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        return Ok(0);
    }
    println!(
        "Exported \"{}\" at {}x{} to {} in {:.2}s (eval) + {:.2}s (export).",
        project.name,
        resolution,
        resolution,
        args.out.display(),
        t_eval.as_secs_f32(),
        t_export.as_secs_f32()
    );
    println!("Memory: {}", memory_report_line(&memory));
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

fn cmd_cache(args: CacheArgs) -> Result<i32> {
    match args.command {
        CacheCommand::Info { json } => {
            let info = glaze_core::image_cache::image_cache_info()?;
            let incremental = glaze_core::eval_cache::incremental_cache_info()?;
            if json {
                let mut value = serde_json::to_value(&info).unwrap();
                if let Some(obj) = value.as_object_mut() {
                    obj.insert("image_decode".to_string(), serde_json::to_value(&info).unwrap());
                    obj.insert("incremental".to_string(), serde_json::to_value(&incremental).unwrap());
                }
                println!("{}", serde_json::to_string_pretty(&value).unwrap());
                return Ok(0);
            }
            println!("Image decode cache: {}", info.dir);
            println!(
                "  entries: {}   size: {} ({:.1} MiB)   cap: {} ({:.0} MiB)",
                info.files,
                info.bytes,
                info.bytes as f64 / (1024.0 * 1024.0),
                info.max_bytes,
                info.max_mb
            );
            println!(
                "  key: SHA-256 of the source file content   clear: glaze cache clear   env: GLAZE_IMAGE_CACHE_DIR, GLAZE_IMAGE_CACHE_MAX_MB"
            );
            println!("Incremental node cache: {}", incremental.dir);
            println!(
                "  entries: {}   size: {} ({:.1} MiB)   cap: {} ({:.0} MiB)",
                incremental.files,
                incremental.bytes,
                incremental.bytes as f64 / (1024.0 * 1024.0),
                incremental.max_bytes,
                incremental.max_mb
            );
            println!(
                "  key: node graph hash + parameters + resolution + evaluation mode   env: GLAZE_INCREMENTAL_CACHE_DIR, GLAZE_INCREMENTAL_CACHE_MAX_MB, GLAZE_INCREMENTAL_CACHE=0 disables"
            );
            Ok(0)
        }
        CacheCommand::List { json } => {
            let report = glaze_core::eval_cache::incremental_cache_info()?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report).unwrap());
                return Ok(0);
            }
            println!(
                "Incremental node cache namespaces: {} ({} file(s), {} ({:.1} MiB), cap {} MiB per project)",
                report.dir,
                report.files,
                report.bytes,
                report.bytes as f64 / (1024.0 * 1024.0),
                report.max_mb
            );
            if report.namespaces.is_empty() {
                println!("  no project namespaces yet");
            }
            for ns in &report.namespaces {
                println!(
                    "  {:<28} project=\"{}\" entries={} size={} ({:.1} MiB) hit_rate={:.1}% ({} hit / {} miss) last_used={}",
                    ns.id,
                    ns.project,
                    ns.files,
                    ns.bytes,
                    ns.bytes as f64 / (1024.0 * 1024.0),
                    ns.hit_rate * 100.0,
                    ns.hits,
                    ns.misses,
                    ns.last_used
                );
            }
            Ok(0)
        }
        CacheCommand::Prune { project, json } => {
            let report = glaze_core::eval_cache::prune_incremental_cache(project.as_deref())?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report).unwrap());
                return Ok(0);
            }
            println!(
                "Pruned oldest entries in {} ({} file(s), {:.1} MiB removed)",
                report.dir,
                report.files_removed,
                report.bytes_removed as f64 / (1024.0 * 1024.0)
            );
            for p in &report.projects {
                println!(
                    "  {:<28} project=\"{}\" removed={} ({:.1} MiB)",
                    p.id,
                    p.project,
                    p.files_removed,
                    p.bytes_removed as f64 / (1024.0 * 1024.0)
                );
            }
            Ok(0)
        }
        CacheCommand::Clear { project, json } => {
            if let Some(project) = project {
                let cleared =
                    glaze_core::eval_cache::clear_project_incremental_cache(&project)?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&cleared).unwrap());
                    return Ok(0);
                }
                println!(
                    "Cleared project cache namespace \"{}\" ({}) {} ({} file(s), {:.1} MiB removed)",
                    cleared.project,
                    cleared.id,
                    cleared.dir,
                    cleared.files_removed,
                    cleared.bytes_removed as f64 / (1024.0 * 1024.0)
                );
                return Ok(0);
            }
            let cleared = glaze_core::image_cache::clear_image_cache()?;
            let incremental = glaze_core::eval_cache::clear_incremental_cache()?;
            if json {
                let mut value = serde_json::to_value(&cleared).unwrap();
                if let Some(obj) = value.as_object_mut() {
                    obj.insert("image_decode".to_string(), serde_json::to_value(&cleared).unwrap());
                    obj.insert("incremental".to_string(), serde_json::to_value(&incremental).unwrap());
                }
                println!("{}", serde_json::to_string_pretty(&value).unwrap());
                return Ok(0);
            }
            println!(
                "Cleared image decode cache {} ({} file(s), {:.1} MiB removed)",
                cleared.dir,
                cleared.files_removed,
                cleared.bytes_removed as f64 / (1024.0 * 1024.0)
            );
            println!(
                "Cleared incremental node cache {} ({} file(s), {:.1} MiB removed, {} project namespace(s))",
                incremental.dir,
                incremental.files_removed,
                incremental.bytes_removed as f64 / (1024.0 * 1024.0),
                incremental.projects_cleared.len()
            );
            Ok(0)
        }
    }
}

fn cmd_import(args: ImportArgs) -> Result<i32> {
    let project = interchange::import_material(&args.file, &args.out, args.name.as_deref())?;
    if args.json {
        let desc = interchange::read_material_description(&args.file)?;
        println!("{}", serde_json::to_string_pretty(&desc).unwrap());
    } else {
        println!(
            "Imported material \"{}\" from {} into {} ({} nodes, {} layers).",
            project.name,
            args.file.display(),
            args.out.display(),
            project.nodes.len(),
            project.layers.len()
        );
    }
    Ok(0)
}

fn memory_mib(bytes: u64) -> String {
    format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
}

fn memory_report_line(m: &glaze_core::eval::MemoryReport) -> String {
    let rss = match m.peak_rss_kb {
        Some(kb) => format!("{:.1} MiB peak process RSS", kb as f64 / 1024.0),
        None => "peak RSS unavailable on this platform".to_string(),
    };
    let maps = if m.streamed_maps {
        "final maps encoded from streamed rows (no whole f32 map buffers)".to_string()
    } else {
        format!("final maps {}", memory_mib(m.material_map_bytes))
    };
    format!(
        "{} mode: {} intermediate buffer(s) released, {} retained of {} output(s), {}, {}, spill {} written ({} peak)",
        m.mode,
        m.intermediates_released,
        m.outputs_retained,
        m.outputs_total,
        maps,
        rss,
        memory_mib(m.spill_bytes_written),
        memory_mib(m.peak_spill_bytes)
    )
}

fn cmd_render(args: RenderArgs) -> Result<i32> {
    let depth = check_bit_depth(args.bit_depth)?;
    let conv = NormalConvention::parse(&args.normal)?;
    let device = eval_device_arg(args.device.as_deref())?;
    let project = load_validated(&args.file)?;
    let output_size = args.size.unwrap_or(project.resolution as usize);
    let streamed = device != EvalDevice::Gpu
        && glaze_core::eval::streaming_for_resolution(output_size);
    if streamed {
        let t0 = Instant::now();
        let ev = glaze_core::eval::evaluate_streamed_maps(&project, args.size)?;
        let t_eval = t0.elapsed();
        let depth = if depth == 16 { 16 } else { 8 };
        let manifest = export::export_streamed_map_set(
            &ev.maps,
            &project.name,
            project.seed,
            &args.out,
            depth,
            conv,
        )?;
        let mut lit_info = None;
        if !args.no_previews {
            let t1 = Instant::now();
            let preview_eval_size = output_size.min(args.preview_size as usize).max(1);
            let preview_ev = evaluate_auto(&project, Some(preview_eval_size))?;
            let preview = glaze_render::write_preview_png(
                &args.out.join("preview_lit.png"),
                &preview_ev.material,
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
            "Evaluation: CPU (row-streamed map output; final maps never materialised as whole f32 buffers)"
        );
        println!(
            "Normal convention: {}   data bit depth: {}",
            conv.as_str(),
            depth
        );
        println!("Memory: {}", memory_report_line(&ev.memory));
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
                println!(
                    "  note: the wgpu adapter is a software rasteriser; no hardware GPU acceleration was used."
                );
            }
        }
        println!("  manifest.json");
        return Ok(0);
    }
    let t0 = Instant::now();
    let out = glaze_render::evaluate_project(&project, args.size, device)?;
    let backend = &out.backend;
    let ev = &out.evaluation;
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
    if backend.used == EvalDevice::Gpu {
        println!(
            "Evaluation: GPU compute ({})",
            backend.adapter_summary().unwrap_or_default()
        );
        if backend.software {
            println!("  note: the GPU adapter is a software rasteriser or CPU device; no hardware GPU acceleration was used.");
        }
    } else {
        match &backend.fallback_reason {
            Some(reason) => println!("Evaluation: CPU (GPU path not used: {reason})"),
            None => println!("Evaluation: CPU"),
        }
    }
    println!(
        "Normal convention: {}   data bit depth: {}",
        conv.as_str(),
        depth
    );
    println!("Memory: {}", memory_report_line(&ev.memory));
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
            println!(
                "  note: the wgpu adapter is a software rasteriser; no hardware GPU acceleration was used."
            );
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
            let ev = evaluate_auto(&project, args.size)?;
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
            let ev = evaluate_auto(&project, args.size)?;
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

fn cmd_channels(args: ChannelsArgs) -> Result<i32> {
    let conv = NormalConvention::parse(&args.normal)?;
    if args.bit_depth != 8 && args.bit_depth != 16 {
        return Err(GlazeError::usage("bit depth must be 8 or 16"));
    }
    let project = load_validated(&args.file)?;
    let t0 = Instant::now();
    let ev = evaluate_auto(&project, args.size)?;
    let t_eval = t0.elapsed();
    let t1 = Instant::now();
    let report = export::export_channel_set(
        &ev.material,
        &project.name,
        &args.out,
        args.packed,
        args.bit_depth,
        conv,
    )?;
    let t_export = t1.elapsed();
    if args.json {
        let out = serde_json::json!({
            "out_dir": args.out.display().to_string(),
            "eval_seconds": t_eval.as_secs_f64(),
            "export_seconds": t_export.as_secs_f64(),
            "channels": ev.channels,
            "report": report,
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        return Ok(0);
    }
    println!(
        "Exported channel set for \"{}\" at {}x{} to {} in {:.2}s (eval) + {:.2}s (export).",
        project.name,
        ev.resolution,
        ev.resolution,
        args.out.display(),
        t_eval.as_secs_f32(),
        t_export.as_secs_f32()
    );
    for c in &ev.channels {
        println!("  channel {:<10} source: {}", c.name, c.source);
    }
    if let Some(archive) = &report.archive {
        println!(
            "  {archive}  packed ZIP with {} channel PNGs + channels.json",
            report.files.len()
        );
    } else {
        for f in &report.files {
            println!(
                "  {:<14} {:<6} {:<7} {}x{}",
                f.file, f.channels, f.color_space, f.size, f.size
            );
        }
        println!("  channels.json");
    }
    Ok(0)
}

#[derive(Args)]
struct ReuseArgs {
    #[command(subcommand)]
    command: ReuseCommand,
}

#[derive(Subcommand)]
#[command(rename_all = "kebab-case")]
enum ReuseCommand {
    /// Save a material node (with its upstream graph) or a node branch as a reusable preset
    Save {
        /// Project file (.glaze)
        file: PathBuf,
        /// Node id(s) to save; a material node saves a material preset, other nodes save their upstream branch
        #[arg(long = "node", value_delimiter = ',', required = true)]
        nodes: Vec<String>,
        /// Preset display name
        #[arg(long)]
        name: String,
        /// Preset kind: material, graph or auto (default)
        #[arg(long, default_value = "auto")]
        kind: String,
        /// Optional description
        #[arg(long, default_value = "")]
        description: String,
        /// Also write the portable preset file to this path
        #[arg(long)]
        out: Option<PathBuf>,
        /// Presets folder (default: GLAZE_REUSE_DIR or <library>/reuse-presets)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// List saved reusable presets
    List {
        /// Presets folder (default: GLAZE_REUSE_DIR or <library>/reuse-presets)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Print one saved reusable preset as JSON
    Show {
        /// Preset name or file slug
        name: String,
        /// Presets folder
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Print JSON (the preset file is always JSON)
        #[arg(long)]
        json: bool,
    },
    /// Apply a reusable preset to a project
    Apply {
        /// Preset name or file slug
        name: String,
        /// Project file (.glaze)
        file: PathBuf,
        /// Insert the material as a new top layer or the graph as a new branch instead of replacing material graphs
        #[arg(long)]
        insert: bool,
        /// Write the updated project here (default: overwrite the input file)
        #[arg(long)]
        out: Option<PathBuf>,
        /// Presets folder
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Export a saved preset to a portable .glazepreset file
    Export {
        /// Preset name or file slug
        name: String,
        /// Output file path
        #[arg(long)]
        out: PathBuf,
        /// Presets folder
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Import a .glazepreset file into the presets folder
    Import {
        /// Preset file (.glazepreset)
        file: PathBuf,
        /// Presets folder
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Remove a saved preset from the presets folder
    Remove {
        /// Preset name or file slug
        name: String,
        /// Presets folder
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
}

fn cmd_reuse(args: ReuseArgs) -> Result<i32> {
    let default_dir = reuse::resolve_reuse_dir(None);
    match args.command {
        ReuseCommand::Save {
            file,
            nodes,
            name,
            kind,
            description,
            out,
            dir: explicit,
            json,
        } => {
            let store = explicit.unwrap_or(default_dir);
            let project = load_validated(&file)?;
            let kind_text = kind.trim().to_ascii_lowercase();
            let is_material_node = nodes.len() == 1
                && project
                    .node(&nodes[0])
                    .map(|n| n.node_type == "material")
                    .unwrap_or(false);
            let resolved = match kind_text.as_str() {
                "auto" => {
                    if is_material_node {
                        PresetKind::Material
                    } else {
                        PresetKind::Graph
                    }
                }
                _ => PresetKind::parse(&kind_text)?,
            };
            let preset = match resolved {
                PresetKind::Material => {
                    if nodes.len() != 1 {
                        return Err(GlazeError::usage(
                            "a material preset takes exactly one --node (a material node)",
                        ));
                    }
                    reuse::extract_material_preset(&project, &nodes[0], &name, &description)?
                }
                PresetKind::Graph => {
                    reuse::extract_graph_preset(&project, &nodes, &name, &description)?
                }
            };
            let stored = reuse::save_preset(&store, &preset)?;
            let extra = match &out {
                Some(path) => {
                    if let Some(parent) = path.parent() {
                        if !parent.as_os_str().is_empty() {
                            std::fs::create_dir_all(parent).map_err(|e| {
                                GlazeError::io(format!("cannot create '{}': {e}", parent.display()))
                            })?;
                        }
                    }
                    glaze_core::batch::write_text_atomic(path, &reuse::preset_to_json(&preset)?)?;
                    Some(path.display().to_string())
                }
                None => None,
            };
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "stored": stored.display().to_string(),
                        "out": extra,
                        "dir": store.display().to_string(),
                        "preset": reuse::summary_of(&preset),
                        "nodes": preset.nodes.iter().map(|n| n.id.clone()).collect::<Vec<_>>(),
                        "connections": preset.connections.len()
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Saved {} preset \"{}\" ({} nodes, {} connections) to {}",
                    preset.kind.as_str(),
                    preset.name,
                    preset.nodes.len(),
                    preset.connections.len(),
                    stored.display()
                );
                if let Some(path) = extra {
                    println!("Wrote portable preset file {path}");
                }
            }
            Ok(0)
        }
        ReuseCommand::List {
            dir: explicit,
            json,
        } => {
            let store = explicit.unwrap_or(default_dir);
            let presets = reuse::list_presets(&store)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "dir": store.display().to_string(),
                        "count": presets.len(),
                        "presets": presets
                    }))
                    .unwrap()
                );
            } else if presets.is_empty() {
                println!("No reusable presets in {}", store.display());
            } else {
                println!(
                    "{:<10} {:<24} {:>5} {:>5}  {:<28} {}",
                    "KIND", "NAME", "NODES", "CONNS", "FILE", "DESCRIPTION"
                );
                for p in &presets {
                    println!(
                        "{:<10} {:<24} {:>5} {:>5}  {:<28} {}",
                        p.kind.as_str(),
                        p.name,
                        p.nodes,
                        p.connections,
                        p.file,
                        p.description
                    );
                }
            }
            Ok(0)
        }
        ReuseCommand::Show {
            name,
            dir: explicit,
            json: _,
        } => {
            let store = explicit.unwrap_or(default_dir);
            let (path, preset) = reuse::find_preset(&store, &name)?;
            eprintln!("Preset: {} ({})", path.display(), preset.kind.as_str());
            println!("{}", serde_json::to_string_pretty(&preset).unwrap());
            Ok(0)
        }
        ReuseCommand::Apply {
            name,
            file,
            insert,
            out,
            dir: explicit,
            json,
        } => {
            let store = explicit.unwrap_or(default_dir);
            let (_, preset) = reuse::find_preset(&store, &name)?;
            let t0 = Instant::now();
            let mut project = load_validated(&file)?;
            let report = reuse::apply_preset(&mut project, &preset, !insert)?;
            let t_apply = t0.elapsed();
            let target = out.clone().unwrap_or_else(|| file.clone());
            let t1 = Instant::now();
            save_project(&target, &project)?;
            let t_save = t1.elapsed();
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "out": target.display().to_string(),
                        "apply_seconds": t_apply.as_secs_f64(),
                        "save_seconds": t_save.as_secs_f64(),
                        "report": report
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Applied {} preset \"{}\" to '{}' -> {} ({} nodes, {} connections{}).",
                    report.kind.as_str(),
                    report.name,
                    file.display(),
                    target.display(),
                    report.inserted_nodes.len(),
                    report.inserted_connections,
                    if report.replaced {
                        ", replaced graph"
                    } else {
                        ""
                    }
                );
                for warning in &report.warnings {
                    println!("note: {warning}");
                }
            }
            Ok(0)
        }
        ReuseCommand::Export {
            name,
            out,
            dir: explicit,
            json,
        } => {
            let store = explicit.unwrap_or(default_dir);
            let written = reuse::export_preset_file(&store, &name, &out)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "out": written.display().to_string()
                    }))
                    .unwrap()
                );
            } else {
                println!("Exported preset to {}", written.display());
            }
            Ok(0)
        }
        ReuseCommand::Import {
            file,
            dir: explicit,
            json,
        } => {
            let store = explicit.unwrap_or(default_dir);
            let stored = reuse::import_preset(&store, &file)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "stored": stored.display().to_string(),
                        "dir": store.display().to_string()
                    }))
                    .unwrap()
                );
            } else {
                println!("Imported preset into {}", stored.display());
            }
            Ok(0)
        }
        ReuseCommand::Remove {
            name,
            dir: explicit,
            json,
        } => {
            let store = explicit.unwrap_or(default_dir);
            let removed = reuse::remove_preset(&store, &name)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "removed": removed.display().to_string()
                    }))
                    .unwrap()
                );
            } else {
                println!("Removed preset {}", removed.display());
            }
            Ok(0)
        }
    }
}

fn cmd_preset(args: PresetArgs) -> Result<i32> {
    let preset = ExportPreset::parse(&args.preset)?;
    let project = load_validated(&args.file)?;
    let t0 = Instant::now();
    let ev = evaluate_auto(&project, args.size)?;
    let t_eval = t0.elapsed();
    let name = args.name.clone().unwrap_or_else(|| project.name.clone());
    let t1 = Instant::now();
    let mut report = export::export_preset(&ev.material, &name, preset, &args.out)?;
    if !args.no_mesh {
        let mesh_kind = PreviewMesh::parse(&args.mesh).ok_or_else(|| {
            GlazeError::usage(format!(
                "unknown mesh '{}': use sphere, plane or cube",
                args.mesh
            ))
        })?;
        let settings = Preview3dSettings {
            mesh: mesh_kind,
            environment: PreviewEnvironment::Studio,
            light_yaw: -35.0,
            light_pitch: 40.0,
            displacement_strength: args.displacement,
            displacement_midlevel: 0.5,
            mesh_density: args.density,
        };
        let mesh_report = export_mesh_obj(
            &ev.material,
            preset.normal_convention(),
            settings,
            &args.out,
            &name,
        )?;
        let info = export::PresetMeshInfo {
            obj: mesh_report.files.first().cloned().unwrap_or_default(),
            mtl: mesh_report.files.get(1).cloned().unwrap_or_default(),
            vertices: mesh_report.vertices,
            triangles: mesh_report.triangles,
            displaced: mesh_report.displaced,
            files: mesh_report.files,
        };
        export::attach_preset_mesh(&mut report, &args.out, info)?;
    }
    let t_export = t1.elapsed();
    if args.json {
        let out = serde_json::json!({
            "out_dir": args.out.display().to_string(),
            "eval_seconds": t_eval.as_secs_f64(),
            "export_seconds": t_export.as_secs_f64(),
            "channels": ev.channels,
            "report": report,
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        return Ok(0);
    }
    println!(
        "Exported {} preset for \"{}\" at {}x{} to {} in {:.2}s (eval) + {:.2}s (export).",
        preset.as_str(),
        name,
        ev.resolution,
        ev.resolution,
        args.out.display(),
        t_eval.as_secs_f32(),
        t_export.as_secs_f32()
    );
    println!("  memory path: {}", report.memory_path);
    println!("  Memory: {}", memory_report_line(&ev.memory));
    for f in &report.files {
        println!(
            "  {:<32} {:<22} {:<6} {}x{}",
            f.file, f.channels, f.color_space, f.size, f.size
        );
    }
    println!("  preset.json");
    if let Some(mesh) = &report.mesh {
        println!(
            "  {} (+ {}, {} vertices, {} triangles)",
            mesh.obj, mesh.mtl, mesh.vertices, mesh.triangles
        );
    }
    println!("  {}", report.notes);
    Ok(0)
}

fn cmd_bake(args: BakeArgs) -> Result<i32> {
    let request = glaze_core::bake::BakeRequest::resolve(
        args.preset.as_deref(),
        args.size,
        args.format.as_deref(),
        args.normal.as_deref(),
    )?;
    let project = load_validated(&args.file)?;
    let report = glaze_core::bake::bake_project(&project, &args.out, &request)?;
    if args.json {
        let out = serde_json::json!({
            "out_dir": args.out.display().to_string(),
            "report": report,
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        return Ok(0);
    }
    println!(
        "Baked \"{}\" at {}x{} to {} in {:.1} ms (eval {:.1} ms + encode {:.1} ms), {} files, {} bytes.",
        project.name,
        report.resolution,
        report.resolution,
        args.out.display(),
        report.total_ms,
        report.eval_ms,
        report.encode_ms,
        report.files.len() + 1,
        report.output_bytes
    );
    if let Some(preset) = &report.preset {
        println!("  preset: {preset}");
    }
    println!(
        "  format: {}   normal: {}   EXR: tiled {}x{} half-float",
        report.image_format,
        report.normal_convention.as_str(),
        report.exr_tile_size,
        report.exr_tile_size
    );
    for f in &report.files {
        println!(
            "  {:<20} {:<6} {:<5} {:<6} {}x{}  {} bytes",
            f.file,
            f.format,
            f.channels,
            f.color_space,
            f.width,
            f.height,
            f.bytes
        );
    }
    println!(
        "  bake.json            {} bytes",
        report.manifest_bytes
    );
    Ok(0)
}

fn cmd_channel_pack(args: ChannelPackArgs) -> Result<i32> {
    let project = load_validated(&args.file)?;
    let base = project
        .channel_pack
        .clone()
        .unwrap_or_else(glaze_core::channel_pack::ChannelPack::default);
    let mut channels = [
        base.r.clone(),
        base.g.clone(),
        base.b.clone(),
        base.a.clone(),
    ];
    let mut any = false;
    let overrides = [
        (&args.r, args.invert_r),
        (&args.g, args.invert_g),
        (&args.b, args.invert_b),
        (&args.a, args.invert_a),
    ];
    for (i, (src, invert)) in overrides.iter().enumerate() {
        if let Some(s) = src {
            channels[i].source = s.clone();
            any = true;
        }
        if *invert {
            channels[i].invert = true;
            any = true;
        }
    }
    let result = glaze_core::channel_pack::render_channel_pack_with_overrides(
        &project,
        args.size,
        if any { Some(channels) } else { None },
        args.bit_depth,
    )?;
    export::write_bytes(&args.out, &result.png)?;
    if args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "out": args.out.display().to_string(),
                "resolution": result.resolution,
                "bit_depth": result.bit_depth,
                "bytes": result.png.len(),
                "fnv1a64": format!("{:016x}", export::fnv1a64(&result.png)),
                "channels": result.channels,
            }))
            .unwrap()
        );
        return Ok(0);
    }
    println!(
        "Packed \"{}\" at {}x{} ({} bit RGBA PNG, {} bytes) to {}.",
        project.name,
        result.resolution,
        result.resolution,
        result.bit_depth,
        result.png.len(),
        args.out.display()
    );
    for ch in &result.channels {
        println!(
            "  {} <- {}{}",
            ch.channel,
            if ch.source.is_empty() {
                format!("constant {}", ch.constant)
            } else {
                ch.source.clone()
            },
            if ch.invert { " (inverted)" } else { "" }
        );
    }
    Ok(0)
}

fn cmd_bake_mesh(args: BakeMeshArgs) -> Result<i32> {
    let req_format = ImageFormat::parse(&args.format)?;
    if !matches!(
        req_format,
        ImageFormat::Png8 | ImageFormat::Png16 | ImageFormat::ExrHalf
    ) {
        return Err(GlazeError::usage(
            "bake-mesh format must be png8, png16 or exr-half",
        ));
    }
    let conv = NormalConvention::parse(&args.normal)?;
    let project = load_validated(&args.file)?;
    let request = glaze_core::mesh_uv_bake::MeshUvBakeRequest {
        size: args.size,
        padding: args.padding,
        format: req_format,
        cage_offset: args.cage_offset,
    };
    request.validate()?;
    let t0 = Instant::now();
    let ev = evaluate_auto(&project, Some(args.size))?;
    let eval_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let mut maps = ev.material;
    maps.normal = export::normal_for_convention(&maps, conv);
    let mesh = glaze_core::mesh_bake::load_obj(&args.mesh)?;
    let cage = match &args.cage {
        Some(path) => Some(glaze_core::mesh_bake::load_obj(path)?),
        None => None,
    };
    let mesh_path = args.mesh.display().to_string();
    let cage_path = args.cage.as_ref().map(|p| p.display().to_string());
    let out = glaze_core::mesh_uv_bake::bake_mesh_uv_with_paths(
        &maps,
        &mesh,
        &mesh_path,
        cage.as_ref(),
        cage_path.as_deref(),
        &args.out,
        &request,
    )?;
    if args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "out_dir": args.out.display().to_string(),
                "eval_ms": eval_ms,
                "report": out.report,
            }))
            .unwrap()
        );
        return Ok(0);
    }
    let r = &out.report;
    println!(
        "Baked \"{}\" into {} UV layout at {}x{} ({} triangles, {:.1}% coverage, {} covered px, {} dilated px, padding {}) in {:.1} ms (eval {:.1} + raster {:.1} + encode {:.1}).",
        project.name,
        r.layout,
        r.size,
        r.size,
        r.triangles,
        r.coverage_percent,
        r.rasterised_pixels,
        r.dilated_pixels,
        r.padding,
        r.total_ms + eval_ms,
        eval_ms,
        r.raster_ms,
        r.encode_ms
    );
    if r.cage.is_some() {
        println!(
            "  cage: {} triangles, offset {}, hits {}, misses {}",
            r.cage_triangles, r.cage_offset, r.cage_hits, r.cage_misses
        );
    }
    for f in &r.files {
        println!(
            "  {:<16} {:<8} {:<5} {:<6} {}x{}  {} bytes",
            f.file, f.format, f.channels, f.color_space, f.width, f.height, f.bytes
        );
    }
    println!("  mesh-bake.json   {} bytes", r.manifest_bytes);
    Ok(0)
}

fn cmd_mesh_ao(args: MeshAoArgs) -> Result<i32> {
    let t0 = Instant::now();
    let mesh = glaze_core::mesh_bake::load_obj(&args.mesh)?;
    let (image, stats) = glaze_core::mesh_bake::bake_mesh_ao_with_stats(
        &mesh,
        args.samples,
        args.distance,
        args.bias,
        args.size,
    )?;
    let bytes = export::encode_png(&image, 8, false)?;
    export::write_bytes(&args.out, &bytes)?;
    let elapsed = t0.elapsed().as_secs_f64();
    if args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "mesh": args.mesh.display().to_string(),
                "out": args.out.display().to_string(),
                "seconds": elapsed,
                "bytes": bytes.len(),
                "stats": stats
            }))
            .unwrap()
        );
        return Ok(0);
    }
    println!(
        "Baked mesh AO for '{}' -> {} in {:.3}s ({} vertices, {} triangles, {} samples, distance {}, bias {}, {}x{}).",
        args.mesh.display(),
        args.out.display(),
        elapsed,
        stats.vertices,
        stats.triangles,
        stats.samples,
        stats.distance,
        stats.bias,
        stats.size,
        stats.size
    );
    println!(
        "  vertex AO: min {:.3}, mean {:.3}, max {:.3}; {} occluded vertices",
        stats.min_vertex_ao, stats.mean_vertex_ao, stats.max_vertex_ao, stats.occluded_vertices
    );
    Ok(0)
}

fn cmd_preview3d(args: Preview3dArgs) -> Result<i32> {
    let conv = NormalConvention::parse(&args.normal)?;
    let mesh = PreviewMesh::parse(&args.mesh).ok_or_else(|| {
        GlazeError::usage(format!(
            "unknown mesh '{}': use sphere, plane or cube",
            args.mesh
        ))
    })?;
    let environment = PreviewEnvironment::parse(&args.env).ok_or_else(|| {
        GlazeError::usage(format!(
            "unknown environment '{}': use studio or outdoor",
            args.env
        ))
    })?;
    let project = load_validated(&args.file)?;
    let t0 = Instant::now();
    let ev = evaluate_auto(&project, args.size)?;
    let t_eval = t0.elapsed();
    let settings = Preview3dSettings {
        mesh,
        environment,
        light_yaw: args.light_yaw,
        light_pitch: args.light_pitch,
        displacement_strength: args.displacement,
        displacement_midlevel: args.midlevel,
        mesh_density: args.density,
    };
    let t1 = Instant::now();
    let preview = glaze_render::write_mesh_preview_png(
        &args.out,
        &ev.material,
        conv,
        settings,
        args.preview_size,
        args.preview_size,
    )?;
    let t_render = t1.elapsed();
    if args.json {
        let out = serde_json::json!({
            "out": args.out.display().to_string(),
            "mesh": mesh.as_str(),
            "environment": environment.as_str(),
            "light_yaw": args.light_yaw,
            "light_pitch": args.light_pitch,
            "eval_seconds": t_eval.as_secs_f64(),
            "render_seconds": t_render.as_secs_f64(),
            "adapter": preview.info.summary(),
            "software": preview.info.is_software(),
            "displacement": {
                "strength": settings.displacement_strength,
                "midlevel": settings.displacement_midlevel,
                "density": settings.mesh_density,
            },
            "channels": ev.channels,
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        return Ok(0);
    }
    println!(
        "wrote {} ({}x{}, 3D PBR preview: {} / {}, light yaw {:.0} pitch {:.0}, displacement {:.3} midlevel {:.2} density {}) in {:.2}s (eval) + {:.2}s (render) ({})",
        args.out.display(),
        args.preview_size,
        args.preview_size,
        mesh.as_str(),
        environment.as_str(),
        args.light_yaw,
        args.light_pitch,
        settings.displacement_strength,
        settings.displacement_midlevel,
        settings.mesh_density,
        t_eval.as_secs_f32(),
        t_render.as_secs_f32(),
        preview.info.summary()
    );
    if preview.info.is_software() {
        println!("note: the wgpu adapter is a software rasteriser; no hardware GPU acceleration was used.");
    }
    Ok(0)
}

fn cmd_library_builtin(
    query: Option<&str>,
    category: Option<&str>,
    id: Option<&str>,
    out: Option<&Path>,
    json: bool,
) -> Result<i32> {
    if let Some(id) = id {
        let project = builtin_library::load_builtin_project(id)?;
        if let Some(dir) = out {
            let path = builtin_library::export_builtin_project(id, dir)?;
            if json {
                let out = serde_json::json!({
                    "id": id,
                    "out": path.display().to_string(),
                    "nodes": project.nodes.len(),
                    "connections": project.connections.len(),
                });
                println!("{}", serde_json::to_string_pretty(&out).unwrap());
            } else {
                println!(
                    "exported built-in material '{}' ({} nodes) -> {}",
                    id,
                    project.nodes.len(),
                    path.display()
                );
            }
        } else {
            let text = project_to_json(&project)?;
            print!("{text}");
        }
        return Ok(0);
    }
    let mut items = builtin_library::search_builtin(query.unwrap_or(""), category);
    if let Some(cat) = category {
        // An explicit category with no matches is a usage error so typos are visible.
        let valid = items.iter().any(|m| m.category == cat.to_ascii_lowercase());
        let known = builtin_library::builtin_materials()
            .iter()
            .any(|m| m.category == cat.to_ascii_lowercase());
        if !valid && !known {
            return Err(GlazeError::usage(format!(
                "unknown material category '{cat}': use metals, wood, stone, fabric, terrain, glass, ceramic or organic"
            )));
        }
        items.retain(|m| m.category == cat.to_ascii_lowercase());
    }
    if let Some(dir) = out {
        std::fs::create_dir_all(dir)
            .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", dir.display())))?;
        let mut written = Vec::new();
        for m in &items {
            written.push(builtin_library::export_builtin_project(&m.id, dir)?);
        }
        if json {
            let out = serde_json::json!({
                "count": items.len(),
                "out": dir.display().to_string(),
                "files": written.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
            });
            println!("{}", serde_json::to_string_pretty(&out).unwrap());
        } else {
            for p in &written {
                println!("wrote {}", p.display());
            }
            println!(
                "Exported {} built-in material(s) to {}",
                items.len(),
                dir.display()
            );
        }
        return Ok(0);
    }
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "library": builtin_library::BUILTIN_LIBRARY_ID,
                "pack_dir": builtin_library::builtin_pack_dir().display().to_string(),
                "count": items.len(),
                "materials": items,
            }))
            .unwrap()
        );
    } else {
        println!(
            "Built-in material library: {} material(s) (pack {})",
            items.len(),
            builtin_library::BUILTIN_LIBRARY_ID
        );
        for m in &items {
            println!(
                "  {:<20} {:<8} {}  [{}]",
                m.id,
                m.category,
                m.name,
                m.tags.join(", ")
            );
            println!("      {}", m.description);
        }
        if items.is_empty() {
            println!("  no materials matched.");
        }
        println!(
            "Open with `glaze library builtin --id <id> --out DIR` to get an editable .glaze file."
        );
    }
    Ok(0)
}

fn cmd_mesh(args: MeshArgs) -> Result<i32> {
    let format = args.format.trim().to_ascii_lowercase();
    if !matches!(format.as_str(), "obj" | "gltf" | "both") {
        return Err(GlazeError::usage(format!(
            "unknown mesh format '{}': use obj, gltf or both",
            args.format
        )));
    }
    let mesh = PreviewMesh::parse(&args.mesh).ok_or_else(|| {
        GlazeError::usage(format!(
            "unknown mesh '{}': use sphere, plane or cube",
            args.mesh
        ))
    })?;
    let conv = NormalConvention::parse(&args.normal)?;
    let project = load_validated(&args.file)?;
    let ev = evaluate_auto(&project, args.size)?;
    let settings = Preview3dSettings {
        mesh,
        environment: PreviewEnvironment::Studio,
        light_yaw: -35.0,
        light_pitch: 40.0,
        displacement_strength: args.displacement,
        displacement_midlevel: args.midlevel,
        mesh_density: args.density,
    };
    let name = args.name.clone().unwrap_or_else(|| project.name.clone());
    let mut reports: Vec<MeshExportReport> = Vec::new();
    if format == "obj" || format == "both" {
        reports.push(export_mesh_obj(
            &ev.material,
            conv,
            settings,
            &args.out,
            &name,
        )?);
    }
    if format == "gltf" || format == "both" {
        reports.push(export_mesh_gltf(
            &ev.material,
            conv,
            settings,
            &args.out,
            &name,
        )?);
    }
    if args.json {
        let out = serde_json::json!({
            "out_dir": args.out.display().to_string(),
            "material": name,
            "mesh": mesh.as_str(),
            "displacement": {
                "strength": settings.displacement_strength,
                "midlevel": settings.displacement_midlevel,
                "density": settings.mesh_density,
            },
            "normal_convention": conv.as_str(),
            "reports": reports,
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        return Ok(0);
    }
    for r in &reports {
        println!(
            "wrote {} ({}, {} vertices, {} triangles, displaced: {}) -> {}",
            r.format,
            r.mesh,
            r.vertices,
            r.triangles,
            r.displaced,
            args.out.display()
        );
        println!("  files: {}", r.files.join(", "));
        println!("  {}", r.notes);
    }
    Ok(0)
}

fn ffmpeg_bin() -> Result<std::path::PathBuf> {
    let candidate = std::env::var("GLAZE_FFMPEG").unwrap_or_else(|_| "ffmpeg".to_string());
    let output = std::process::Command::new(&candidate)
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    match output {
        Ok(s) if s.success() => Ok(std::path::PathBuf::from(candidate)),
        Ok(_) => Err(GlazeError::usage(format!(
            "ffmpeg at '{candidate}' failed to run; set GLAZE_FFMPEG to a working ffmpeg binary"
        ))),
        Err(_) => Err(GlazeError::usage(
            "ffmpeg was not found on PATH; install ffmpeg (or set GLAZE_FFMPEG) to encode MP4/GIF, or use --format png for the PNG sequence",
        )),
    }
}

fn run_ffmpeg(bin: &Path, args: &[String]) -> Result<()> {
    let output = std::process::Command::new(bin)
        .args(args)
        .output()
        .map_err(|e| GlazeError::io(format!("cannot run ffmpeg: {e}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail: Vec<&str> = stderr.lines().rev().take(8).collect();
        let tail: Vec<&str> = tail.into_iter().rev().collect();
        return Err(GlazeError::io(format!(
            "ffmpeg failed ({}): {}",
            output.status,
            tail.join(" | ")
        )));
    }
    Ok(())
}

fn slug_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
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
}

fn cmd_animate(args: AnimateArgs) -> Result<i32> {
    let format = args.format.trim().to_ascii_lowercase();
    if !matches!(format.as_str(), "png" | "mp4" | "gif" | "all") {
        return Err(GlazeError::usage(format!(
            "unknown animation format '{}': use png, mp4, gif or all",
            args.format
        )));
    }
    let mesh = PreviewMesh::parse(&args.mesh).ok_or_else(|| {
        GlazeError::usage(format!(
            "unknown mesh '{}': use sphere, plane or cube",
            args.mesh
        ))
    })?;
    let environment = PreviewEnvironment::parse(&args.env).ok_or_else(|| {
        GlazeError::usage(format!(
            "unknown environment '{}': use studio or outdoor",
            args.env
        ))
    })?;
    let conv = NormalConvention::parse(&args.normal)?;
    let project = load_validated(&args.file)?;
    let anim = project.animation.as_ref().ok_or_else(|| {
        GlazeError::usage(
            "project has no animation timeline; add keyframes in the editor Timeline or the project `animation` field",
        )
    })?;
    let fps = args.fps.unwrap_or(anim.fps);
    if !(1..=120).contains(&fps) {
        return Err(GlazeError::usage(format!(
            "fps {fps} is outside the allowed range 1..=120"
        )));
    }
    let frames = args
        .frames
        .unwrap_or_else(|| ((anim.duration * fps as f32).round() as usize).max(1));
    if frames == 0 || frames > 2000 {
        return Err(GlazeError::usage(format!(
            "frame count {frames} is outside the allowed range 1..=2000"
        )));
    }
    let need_mp4 = format == "mp4" || format == "all";
    let need_gif = format == "gif" || format == "all";
    let ffmpeg = if need_mp4 || need_gif {
        Some(ffmpeg_bin()?)
    } else {
        None
    };
    let frames_dir = args.out.join("frames");
    std::fs::create_dir_all(&frames_dir)
        .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", frames_dir.display())))?;
    let settings = Preview3dSettings {
        mesh,
        environment,
        light_yaw: args.light_yaw,
        light_pitch: args.light_pitch,
        displacement_strength: args.displacement,
        displacement_midlevel: args.midlevel,
        mesh_density: args.density,
    };
    let t0 = Instant::now();
    let mut eval_total = 0.0f64;
    let mut render_total = 0.0f64;
    let mut adapter = String::new();
    let mut software = false;
    let mut frame_files = Vec::new();
    for i in 0..frames {
        let time = if anim.looped {
            i as f32 / fps as f32
        } else if frames <= 1 {
            0.0
        } else {
            i as f32 / (frames - 1) as f32 * anim.duration
        };
        let frame_project = apply_animation(&project, time);
        let te = Instant::now();
        let ev = evaluate_auto(&frame_project, args.size)?;
        eval_total += te.elapsed().as_secs_f64();
        let path = frames_dir.join(format!("frame_{i:04}.png"));
        let tr = Instant::now();
        let preview = glaze_render::write_mesh_preview_png(
            &path,
            &ev.material,
            conv,
            settings,
            args.preview_size,
            args.preview_size,
        )?;
        render_total += tr.elapsed().as_secs_f64();
        adapter = preview.info.summary();
        software = preview.info.is_software();
        frame_files.push(path.display().to_string());
    }
    let slug = slug_name(&project.name);
    let pattern = frames_dir.join("frame_%04d.png");
    let mut outputs: Vec<String> = Vec::new();
    let mut mp4_path: Option<PathBuf> = None;
    let mut gif_path: Option<PathBuf> = None;
    if let Some(bin) = &ffmpeg {
        if need_mp4 {
            let mp4 = args.out.join(format!("{slug}.mp4"));
            let ffargs = vec![
                "-y".to_string(),
                "-hide_banner".to_string(),
                "-loglevel".to_string(),
                "error".to_string(),
                "-framerate".to_string(),
                fps.to_string(),
                "-i".to_string(),
                pattern.display().to_string(),
                "-c:v".to_string(),
                "libx264".to_string(),
                "-pix_fmt".to_string(),
                "yuv420p".to_string(),
                "-movflags".to_string(),
                "+faststart".to_string(),
                mp4.display().to_string(),
            ];
            run_ffmpeg(bin, &ffargs)?;
            outputs.push(mp4.display().to_string());
            mp4_path = Some(mp4);
        }
        if need_gif {
            let gif = args.out.join(format!("{slug}.gif"));
            let vf = format!(
                "fps={fps},scale=trunc(iw/2)*2:trunc(ih/2)*2:flags=lanczos,split[s0][s1];[s0]palettegen=max_colors=160[p];[s1][p]paletteuse=dither=bayer"
            );
            let ffargs = vec![
                "-y".to_string(),
                "-hide_banner".to_string(),
                "-loglevel".to_string(),
                "error".to_string(),
                "-framerate".to_string(),
                fps.to_string(),
                "-i".to_string(),
                pattern.display().to_string(),
                "-vf".to_string(),
                vf,
                "-loop".to_string(),
                "0".to_string(),
                gif.display().to_string(),
            ];
            run_ffmpeg(bin, &ffargs)?;
            outputs.push(gif.display().to_string());
            gif_path = Some(gif);
        }
    }
    let total = t0.elapsed().as_secs_f64();
    if args.json {
        let out = serde_json::json!({
            "out_dir": args.out.display().to_string(),
            "project": args.file.display().to_string(),
            "frames": frames,
            "fps": fps,
            "duration": anim.duration,
            "looped": anim.looped,
            "tracks": anim.tracks.len(),
            "preview_size": args.preview_size,
            "frame_pattern": pattern.display().to_string(),
            "frames_dir": frames_dir.display().to_string(),
            "mp4": mp4_path.as_ref().map(|p| p.display().to_string()),
            "gif": gif_path.as_ref().map(|p| p.display().to_string()),
            "files": outputs,
            "eval_seconds": eval_total,
            "render_seconds": render_total,
            "total_seconds": total,
            "adapter": adapter,
            "software": software,
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        return Ok(0);
    }
    println!(
        "rendered {} frame(s) at {} fps to {} ({}x{}, {} tracks) in {:.2}s (eval {:.2}s, render {:.2}s)",
        frames,
        fps,
        frames_dir.display(),
        args.preview_size,
        args.preview_size,
        anim.tracks.len(),
        total,
        eval_total,
        render_total
    );
    for f in &outputs {
        println!("  wrote {f}");
    }
    println!("  adapter: {adapter}");
    if software {
        println!("note: the wgpu adapter is a software rasteriser; no hardware GPU acceleration was used.");
    }
    Ok(0)
}

fn cmd_histogram(args: HistogramArgs) -> Result<i32> {
    glaze_core::validate_histogram_bins(args.bins)?;
    let project = load_validated(&args.file)?;
    let ev = evaluate_auto(&project, args.size)?;
    let selected: Vec<String> = match &args.map {
        Some(list) => {
            let mut out = Vec::new();
            for part in list.split(',') {
                let key = part.trim();
                if !key.is_empty() && !out.iter().any(|k: &String| k == key) {
                    out.push(key.to_string());
                }
            }
            if out.is_empty() {
                return Err(GlazeError::usage("--map must name at least one map"));
            }
            out
        }
        None => glaze_core::MAP_KEYS.iter().map(|s| s.to_string()).collect(),
    };
    let report = glaze_core::histogram_report(
        &ev.material,
        &project.name,
        ev.resolution,
        &selected,
        args.bins,
    )?;
    if args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "path": args.file.display().to_string(),
                "material": report.material,
                "resolution": report.resolution,
                "bins": report.bins,
                "maps": report.maps
            }))
            .unwrap()
        );
    } else {
        println!(
            "Histogram: \"{}\" at {}x{} ({} bins per map)",
            report.material, report.resolution, report.resolution, report.bins
        );
        println!(
            "{:<10} {:>9} {:>9} {:>9} {:>9} {:>9}",
            "map", "pixels", "min", "max", "mean", "median"
        );
        for m in &report.maps {
            println!(
                "{:<10} {:>9} {:>9.4} {:>9.4} {:>9.4} {:>9.4}",
                m.map, m.pixels, m.min, m.max, m.mean, m.median
            );
            let counts: Vec<String> = m.counts.iter().map(|c| c.to_string()).collect();
            println!("  bins: {}", counts.join(" "));
        }
    }
    Ok(0)
}

fn cmd_check(args: CheckArgs) -> Result<i32> {
    match args.command {
        CheckCommand::Seam {
            file,
            size,
            maps,
            threshold,
            json,
        } => {
            let project = load_validated(&file)?;
            let threshold = threshold.unwrap_or(glaze_core::SEAM_DIFF_THRESHOLD);
            if !threshold.is_finite() || threshold <= 0.0 {
                return Err(GlazeError::usage("--threshold must be a finite number > 0"));
            }
            let ev = evaluate_auto(&project, size)?;
            let selected: Vec<String> = match maps {
                Some(list) => {
                    let mut out = Vec::new();
                    for m in list {
                        let key = m.trim().to_string();
                        if key.is_empty() {
                            continue;
                        }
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
                        return Err(GlazeError::usage("--maps must name at least one map"));
                    }
                    out
                }
                None => {
                    let mut out: Vec<String> = glaze_core::MAP_KEYS.iter().map(|s| s.to_string()).collect();
                    if project.channel_pack.is_some() {
                        out.push("packed".to_string());
                    }
                    out
                }
            };
            let refs: Vec<&str> = selected.iter().map(|s| s.as_str()).collect();
            let report = glaze_core::seam_check_selected(
                &ev.material,
                &project.name,
                ev.resolution,
                &refs,
                threshold,
            );
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "path": file.display().to_string(),
                        "material": report.material,
                        "resolution": report.resolution,
                        "threshold": report.threshold,
                        "passed": report.passed,
                        "overall": report.overall,
                        "maps": report.maps
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Seam proof: \"{}\" at {}x{} (threshold {:.4})",
                    report.material, report.resolution, report.resolution, report.threshold
                );
                println!(
                    "{:<10} {:>10} {:>10} {:>10} {:>9} {:>8}  {}",
                    "map", "mean_abs", "max_abs", "%_over", "pixels", "samples", "result"
                );
                for m in &report.maps {
                    println!(
                        "{:<10} {:>10.6} {:>10.6} {:>9.3}% {:>9} {:>8}  {}",
                        m.map,
                        m.mean_abs_error,
                        m.max_abs_error,
                        m.percent_over_threshold,
                        m.over_threshold,
                        m.samples,
                        if m.passed { "PASS" } else { "FAIL" }
                    );
                }
                println!(
                    "Overall: mean {:.6}, max {:.6}, over threshold {:.3}% ({} / {} pixels) -> {}",
                    report.overall.mean_abs_error,
                    report.overall.max_abs_error,
                    report.overall.percent_over_threshold,
                    report.overall.over_threshold,
                    report.overall.samples,
                    if report.passed { "PASS" } else { "FAIL" }
                );
            }
            Ok(if report.passed { 0 } else { 1 })
        }
    }
}

fn preset_slug(text: &str) -> String {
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
        "preset".to_string()
    } else {
        slug
    }
}

fn cmd_export_preset(args: ExportPresetArgs) -> Result<i32> {
    use glaze_core::export_preset::{
        apply_export_preset, find_export_preset, list_export_presets, remove_export_preset,
        save_export_preset, NamedExportPreset,
    };
    match args.command {
        ExportPresetCommand::List { project, json } => {
            let project = load_validated(&project)?;
            let presets = list_export_presets(&project);
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "project": project.name,
                        "count": presets.len(),
                        "presets": presets
                    }))
                    .unwrap()
                );
            } else if presets.is_empty() {
                println!("No export presets saved in \"{}\"", project.name);
            } else {
                println!("Export presets in \"{}\":", project.name);
                for p in presets {
                    println!(
                        "  {:<20} target={:<8} format={:<9} bits={:<2} size={:<4} normal={:<7} maps={}",
                        p.name,
                        p.target,
                        p.format,
                        p.bit_depth,
                        p.size,
                        p.normal_convention,
                        p.maps.join(",")
                    );
                }
            }
            Ok(0)
        }
        ExportPresetCommand::Save {
            project: path,
            name,
            target,
            format,
            size,
            maps,
            normal,
            bit_depth,
            json,
        } => {
            let mut project = load_validated(&path)?;
            let parsed_format = glaze_core::interchange::ImageFormat::parse(&format)?;
            let selected: Vec<String> = match maps {
                Some(list) => list
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect(),
                None => glaze_core::MAP_KEYS.iter().map(|s| s.to_string()).collect(),
            };
            let preset = NamedExportPreset {
                name: name.trim().to_string(),
                target: target.trim().to_string(),
                format: parsed_format.as_str().to_string(),
                bit_depth: bit_depth.unwrap_or_else(|| parsed_format.bits()),
                size,
                maps: selected,
                normal_convention: normal.trim().to_string(),
            };
            let index = save_export_preset(&mut project, preset.clone())?;
            glaze_core::graph::save_project(&path, &project)?;
            let stored = find_export_preset(&project, &preset.name)?.clone();
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "saved": true,
                        "index": index,
                        "project": path.display().to_string(),
                        "preset": stored
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Saved export preset \"{}\" in {} (target {}, format {}, {} px, normal {}, maps {})",
                    stored.name,
                    path.display(),
                    stored.target,
                    stored.format,
                    stored.size,
                    stored.normal_convention,
                    stored.maps.join(",")
                );
            }
            Ok(0)
        }
        ExportPresetCommand::Apply {
            project: path,
            name,
            out,
            json,
        } => {
            let project = load_validated(&path)?;
            let out_dir = out.unwrap_or_else(|| {
                PathBuf::from("out/export-preset").join(preset_slug(&name))
            });
            let report = apply_export_preset(&project, &name, &out_dir)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "project": path.display().to_string(),
                        "report": report
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Applied export preset \"{}\" -> {} (target {}, format {} {} bit, {} px, normal {})",
                    report.preset,
                    report.out_dir,
                    report.target,
                    report.format,
                    report.bit_depth,
                    report.size,
                    report.normal_convention
                );
                println!("Manifest: {}", report.manifest);
                for f in &report.files {
                    println!("  {f}");
                }
            }
            Ok(0)
        }
        ExportPresetCommand::Remove {
            project: path,
            name,
            json,
        } => {
            let mut project = load_validated(&path)?;
            let removed = remove_export_preset(&mut project, &name)?;
            glaze_core::graph::save_project(&path, &project)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "removed": removed.name,
                        "project": path.display().to_string(),
                        "remaining": project.export_presets.len()
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Removed export preset \"{}\" from {} ({} remaining)",
                    removed.name,
                    path.display(),
                    project.export_presets.len()
                );
            }
            Ok(0)
        }
    }
}

fn cmd_tile_check(args: TileCheckArgs) -> Result<i32> {
    let project = load_validated(&args.file)?;
    let ev = evaluate_auto(&project, args.size)?;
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

fn cmd_recipes(args: RecipesArgs) -> Result<i32> {
    let dir = glaze_core::recipe_spec::recipes_dir();
    match args.command {
        RecipesCommand::List { json } => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&glaze_core::design::catalog_json()).unwrap()
                );
                return Ok(0);
            }
            let catalog = glaze_core::recipe_spec::load_recipe_catalog(&dir);
            println!("Recipes folder: {}", dir.display());
            println!("Built-in recipes (12):");
            for r in glaze_core::design::RECIPES {
                println!("  {}  {}  [built-in]  example: {}", r.id, r.name, r.example);
            }
            println!("User-supplied recipes ({}):", catalog.recipes.len());
            for spec in &catalog.recipes {
                println!(
                    "  {}  {}  [user-supplied]  keywords: {}  nodes: {}",
                    spec.id,
                    spec.name,
                    spec.keywords.material.join(", "),
                    spec.template.nodes.len()
                );
            }
            if !catalog.skipped.is_empty() {
                println!("Skipped recipe files ({}):", catalog.skipped.len());
                for issue in &catalog.skipped {
                    println!("  {}: {}", issue.path, issue.reason);
                }
            }
            Ok(0)
        }
        RecipesCommand::Validate { path } => {
            let spec = glaze_core::recipe_spec::validate_recipe_file(&path)?;
            println!(
                "valid recipe: {} ({}) - {} template nodes, {} connections, {} material keywords",
                spec.id,
                spec.name,
                spec.template.nodes.len(),
                spec.template.connections.len(),
                spec.keywords.material.len()
            );
            Ok(0)
        }
        RecipesCommand::Install { path } => {
            let (spec, target) =
                glaze_core::recipe_spec::install_recipe_file(&path, &dir)?;
            println!(
                "Installed recipe {} ({}) into {}",
                spec.id,
                spec.name,
                target.display()
            );
            Ok(0)
        }
        RecipesCommand::Remove { id } => {
            let removed = glaze_core::recipe_spec::remove_recipe(&id, &dir)?;
            println!("Removed recipe {} ({})", id, removed.display());
            Ok(0)
        }
        RecipesCommand::Export { id, out } => {
            let spec = match glaze_core::design::builtin_recipe_spec(&id) {
                Ok(spec) => spec,
                Err(builtin_err) => {
                    let catalog = glaze_core::recipe_spec::load_recipe_catalog(&dir);
                    match catalog.recipes.iter().find(|r| r.id == id) {
                        Some(spec) => spec.clone(),
                        None => {
                            return Err(GlazeError::not_found(format!(
                                "recipe '{}' does not exist ({}; installed user recipes: {})",
                                id,
                                builtin_err.one_line(),
                                if catalog.recipes.is_empty() {
                                    "none".to_string()
                                } else {
                                    catalog
                                        .recipes
                                        .iter()
                                        .map(|r| r.id.clone())
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                }
                            )))
                        }
                    }
                }
            };
            let path = glaze_core::recipe_spec::export_recipe_spec(&spec, &out)?;
            println!(
                "Exported recipe {} ({}) to {}",
                spec.id,
                spec.name,
                path.display()
            );
            Ok(0)
        }
        RecipesCommand::Save {
            project,
            name,
            id,
            keywords,
            summary,
            dir,
            json,
        } => {
            let project = load_project(&project)?;
            let target_dir = dir.unwrap_or_else(|| dir_default_recipes());
            let input = glaze_core::recipe_spec::SaveRecipeInput {
                id,
                name,
                summary,
                keywords: keywords
                    .map(|k| k.split(',').map(|s| s.trim().to_string()).collect())
                    .unwrap_or_default(),
            };
            let (spec, path) =
                glaze_core::recipe_spec::save_project_as_recipe(&project, &input, &target_dir)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "saved": true,
                        "id": spec.id,
                        "name": spec.name,
                        "path": path.display().to_string(),
                        "recipes_dir": target_dir.display().to_string(),
                        "node_count": spec.template.nodes.len(),
                        "connection_count": spec.template.connections.len(),
                        "layer_count": spec.template.layers.len(),
                        "keywords": spec.keywords.material,
                        "valid": true
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "Saved graph as recipe {} ({}) at {} - {} nodes, {} links, {} layer(s)",
                    spec.id,
                    spec.name,
                    path.display(),
                    spec.template.nodes.len(),
                    spec.template.connections.len(),
                    spec.template.layers.len()
                );
            }
            Ok(0)
        }
        RecipesCommand::Vary {
            file,
            count,
            seed,
            out,
            render,
            resume,
            json,
        } => {
            let spec = glaze_core::recipe_spec::load_recipe_source(&file, &dir)?;
            let report = glaze_core::recipe_spec::run_recipe_variations(
                &spec, count, seed, &out, render, resume,
            )?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report).unwrap());
            } else {
                println!(
                    "Recipe variations: \"{}\" ({}), {} variation(s), seed {}, out {}",
                    report.name, report.recipe, report.count, report.seed, report.out
                );
                for e in &report.entries {
                    let changed = if e.changed_parameters.is_empty() {
                        "none".to_string()
                    } else {
                        e.changed_parameters
                            .iter()
                            .map(|c| c.name.clone())
                            .collect::<Vec<_>>()
                            .join(",")
                    };
                    println!(
                        "  variation-{:02}  seed={:<20} resolution={:<4} changed={:<26} sha256={} {}",
                        e.variation,
                        e.seed,
                        e.resolution,
                        changed,
                        e.sha256,
                        if e.resumed { "[resumed]" } else { "" }
                    );
                }
                println!(
                    "Generated {}, resumed {} in {:.3}s. Report: {}",
                    report.generated_count,
                    report.resumed_count,
                    report.total_wall_seconds,
                    out.join("variations.json").display()
                );
            }
            Ok(0)
        }
        RecipesCommand::Pack {
            files,
            out,
            name,
            json,
        } => {
            let report =
                glaze_core::recipe_spec::export_recipe_pack(&files, &out, name.as_deref())?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report).unwrap());
            } else {
                println!(
                    "Exported recipe pack {} ({}) with {} recipe(s) to {}",
                    report.name,
                    report.pack,
                    report.count,
                    out.display()
                );
                for r in &report.recipes {
                    println!("  {}  {}", r.id, r.file);
                }
            }
            Ok(0)
        }
        RecipesCommand::Unpack { pack, dir, json } => {
            let target_dir = dir.unwrap_or_else(|| dir_default_recipes());
            let report = glaze_core::recipe_spec::install_recipe_pack(&pack, &target_dir)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report).unwrap());
            } else {
                println!(
                    "Installed recipe pack {} ({}) with {} recipe(s) into {}",
                    report.name,
                    report.pack,
                    report.count,
                    target_dir.display()
                );
                for r in &report.recipes {
                    println!("  {}  {}", r.id, r.name);
                }
            }
            Ok(0)
        }
    }
}

fn dir_default_recipes() -> PathBuf {
    glaze_core::recipe_spec::recipes_dir()
}

fn cmd_design(args: DesignArgs) -> Result<i32> {
    if args.file.is_some() && args.prompt.is_some() {
        return Err(GlazeError::usage(
            "give either a prompt or --file, not both",
        ));
    }
    if args.file.is_none() && args.prompt.is_none() {
        return Err(GlazeError::usage(
            "give a material prompt or --file <prompts.txt>",
        ));
    }
    if let Some(file) = &args.file {
        let text = std::fs::read_to_string(file).map_err(|e| {
            GlazeError::io(format!("cannot read prompt file '{}': {e}", file.display()))
        })?;
        let prompts: Vec<String> = text.lines().map(|l| l.to_string()).collect();
        let out_dir = args
            .out
            .clone()
            .unwrap_or_else(|| PathBuf::from("out/design"));
        let report = glaze_core::design::run_design_batch(
            &prompts,
            &out_dir,
            args.seed,
            args.variants,
            args.render,
            args.size,
        )?;
        let report_path = out_dir.join("design-report.json");
        if args.json {
            println!("{}", serde_json::to_string_pretty(&report).unwrap());
        } else {
            println!(
                "Designed {} prompt(s) -> {} ({} variants each, seed {})",
                report.prompts, out_dir.display(), report.variants, report.seed
            );
            println!("{}", report.engine);
            for e in &report.entries {
                println!(
                    "  {:>2}. [{}] {} -> {}{}  variants={}  {:.3}s  {}",
                    e.index,
                    e.status,
                    e.prompt,
                    e.recipe_id.as_deref().unwrap_or("-"),
                    if e.fallback { " (closest single recipe)" } else { "" },
                    e.variants.len(),
                    e.wall_seconds,
                    e.folder
                );
                if let Some(note) = &e.fallback_note {
                    println!("      Note: {note}");
                }
                if let Some(err) = &e.error {
                    println!("      Error: {err}");
                }
            }
            println!("  design-report.json  ({:.3}s total)", report.total_wall_seconds);
        }
        let _ = report_path;
        let failed = report.entries.iter().any(|e| e.status == "failed");
        return Ok(if failed { 1 } else { 0 });
    }
    let prompt = args.prompt.clone().expect("checked above");
    let result = glaze_core::design::design(&prompt, args.seed, args.variants)?;
    let out_dir = args
        .out
        .clone()
        .unwrap_or_else(|| PathBuf::from("out/design").join(design_slug(&prompt)));
    std::fs::create_dir_all(&out_dir).map_err(|e| {
        GlazeError::io(format!(
            "cannot create output folder '{}': {e}",
            out_dir.display()
        ))
    })?;
    let mut variant_files = Vec::new();
    let mut rendered = Vec::new();
    for (i, variant) in result.variants.iter().enumerate() {
        let file = glaze_core::design::variant_file_name(i + 1);
        let path = out_dir.join(&file);
        save_project(&path, &variant.project)?;
        variant_files.push(path.display().to_string());
        if args.render {
            let size = args.size.unwrap_or(variant.project.resolution as usize);
            if !(64..=4096).contains(&size) {
                return Err(GlazeError::usage(
                    "--size must be between 64 and 4096",
                ));
            }
            let t0 = Instant::now();
            let ev = evaluate_auto(&variant.project, Some(size))?;
            let render_dir = out_dir.join(format!("variant-{}", i + 1));
            let manifest = export::export_map_set(
                &ev.material,
                &variant.project.name,
                variant.project.seed,
                &render_dir,
                8,
                NormalConvention::OpenGl,
            )?;
            rendered.push(serde_json::json!({
                "variant": variant.number,
                "dir": render_dir.display().to_string(),
                "size": ev.resolution,
                "device": "cpu",
                "seconds": (t0.elapsed().as_secs_f64() * 1000.0).round() / 1000.0,
                "maps": manifest.files.iter().map(|m| m.file.clone()).collect::<Vec<_>>(),
                "preview_tiled": manifest.preview_tiled
            }));
        }
    }
    let mut manifest = serde_json::to_value(result.summary()).unwrap();
    manifest["prompt"] = serde_json::json!(result.parsed.raw);
    manifest["engine"] = serde_json::json!("offline local recipe engine (not a language model)");
    manifest["out"] = serde_json::json!(out_dir.display().to_string());
    manifest["rendered"] = serde_json::json!(args.render);
    manifest["renders"] = serde_json::json!(rendered);
    manifest["variant_files"] = serde_json::json!(variant_files);
    let manifest_path = out_dir.join("design.json");
    export::write_bytes(
        &manifest_path,
        format!("{}\n", serde_json::to_string_pretty(&manifest).unwrap()).as_bytes(),
    )?;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&manifest).unwrap());
        return Ok(0);
    }
    println!(
        "Designed \"{}\" -> recipe {} ({}){}{} in {}",
        result.parsed.raw,
        result.parsed.recipe_name,
        result.parsed.recipe_id,
        if result.parsed.user_supplied {
            " [user-supplied]"
        } else {
            ""
        },
        if result.parsed.matched {
            "".to_string()
        } else {
            " [closest match fallback]".to_string()
        },
        out_dir.display()
    );
    if let Some(blend) = &result.parsed.blend {
        println!(
            "Blend: {} ({}) base + {} ({}) layer over a real masked layer stack",
            blend.base_recipe_name,
            blend.base_recipe_id,
            blend.layer_recipe_name,
            blend.layer_recipe_id
        );
    }
    if let Some(note) = &result.parsed.blend_note {
        println!("Note: {note}");
    }
    if let Some(note) = &result.parsed.fallback {
        println!("Note: {note}");
    }
    println!(
        "Finish: {}   Scale: {:.2}   Wear: {:.2}   Seed: {}",
        if result.parsed.finishes.is_empty() {
            "none".to_string()
        } else {
            result.parsed.finishes.join(", ")
        },
        result.parsed.scale,
        result.parsed.wear,
        result.seed
    );
    println!("{}", result.engine_note);
    for (i, variant) in result.variants.iter().enumerate() {
        println!(
            "  variant-{}.glaze  {}  noise={}  seed={}  wear={:.2}  nodes={}  links={}  layers={}",
            i + 1,
            variant.name,
            variant.noise_family,
            variant.seed,
            variant.wear,
            variant.project.nodes.len(),
            variant.project.connections.len(),
            variant.project.layers.len()
        );
    }
    for r in &rendered {
        println!(
            "  render variant {}: {} ({} px, CPU, {}s)",
            r["variant"], r["dir"].as_str().unwrap_or(""), r["size"], r["seconds"]
        );
    }
    println!("  design.json");
    Ok(0)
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
            let ev = evaluate_auto(&project, job_opt_usize(job, "size")?)?;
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
            let ev = evaluate_auto(&project, job_opt_usize(job, "size")?)?;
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
            let ev = evaluate_auto(&project, job_opt_usize(job, "size")?)?;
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

fn cmd_profile(args: ProfileArgs) -> Result<i32> {
    let project = load_validated(&args.file)?;
    let (_ev, mut report) = glaze_core::profile::profile_project_with_evaluation_and_threads(
        &project,
        args.size,
        args.top,
        glaze_core::eval::default_eval_threads(),
    )?;
    let selected: Vec<String> = match &args.map {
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
    if args.json {
        let mut value = serde_json::to_value(&report)
            .map_err(|e| GlazeError::io(format!("cannot serialize profile report: {e}")))?;
        value["path"] = serde_json::json!(args.file.display().to_string());
        println!("{}", serde_json::to_string_pretty(&value).unwrap());
        return Ok(0);
    }
    println!(
        "{}: {} node(s), {} px, {} thread(s)",
        report.project, report.total_nodes, report.resolution, report.threads
    );
    println!(
        "  graph total {:.3} ms; node total {:.3} ms; parallel share {:.2}% ({} parallel wave(s), max {} node(s) per wave)",
        report.graph_total_ms,
        report.node_total_ms,
        report.parallel_share_percent,
        report.parallel_waves,
        report.max_parallelism
    );
    println!(
        "  nodes: {} evaluated, {} cache hit(s) (hit {:.3} ms, store {:.3} ms)",
        report.evaluated_nodes,
        report.cache_hits,
        report.cache_hit_ms,
        report.cache_store_ms
    );
    for m in &report.map_hashes {
        println!("  map {:<9} sha256 {}", m.map, m.sha256);
    }
    println!("Hotspots:");
    for h in &report.hotspots {
        println!(
            "  {:>2}. {:<20} {:<20} {:>9.3} ms {:>6.2}%",
            h.rank, h.node_id, h.node_type, h.time_ms, h.share_percent
        );
        println!("      {}", h.suggestion);
    }
    println!("Nodes (deterministic order):");
    println!(
        "  {:>4}  {:<20} {:<20} {:>5} {:>5} {:>10} {:>7}  status",
        "#", "id", "type", "wave", "size", "ms", "share"
    );
    for n in &report.nodes {
        println!(
            "  {:>4}  {:<20} {:<20} {:>5} {:>5} {:>10.3} {:>6.2}%  {}",
            n.order,
            n.node_id,
            n.node_type,
            n.wave,
            n.wave_size,
            n.time_ms,
            n.share_percent,
            if n.cached { "cached" } else { "evaluated" }
        );
    }
    Ok(0)
}

fn cmd_eval(
    file: &Path,
    size: Option<usize>,
    incremental: bool,
    device: Option<&str>,
    repeat: u32,
    json: bool,
) -> Result<i32> {
    let requested = eval_device_arg(device)?;
    let project = load_validated(file)?;
    let passes = repeat.clamp(1, 50);
    glaze_core::image_input::reset_image_disk_cache_counters();
    let mut rows = Vec::new();
    let mut memory_report: Option<glaze_core::eval::MemoryReport> = None;
    let mut backend = glaze_render::EvaluationBackend::cpu(requested, None);
    if incremental {
        if requested == EvalDevice::Gpu {
            return Err(GlazeError::usage(
                "the incremental evaluator always runs on the CPU; use --device cpu or auto with --incremental, or drop --incremental for the GPU path",
            ));
        }
        let mut inc = IncrementalEvaluator::new();
        for pass in 0..passes {
            glaze_core::image_input::reset_image_decode_counters();
            let t = Instant::now();
            let ev = inc.evaluate(&project, size)?;
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            let stats = inc.stats();
            memory_report = Some(ev.memory.clone());
            let (image_decodes, image_cache_hits) =
                glaze_core::image_input::image_decode_counters();
            rows.push(serde_json::json!({
                "pass": pass,
                "evaluated_nodes": stats.evaluated,
                "cached_nodes": stats.cached,
                "total_nodes": stats.total,
                "threads_used": ev.memory.threads_used,
                "cache_hits": stats.cache_hits,
                "cache_misses": stats.cache_misses,
                "cache_hit_ms": stats.cache_hit_ms,
                "cache_store_ms": stats.cache_store_ms,
                "ms": (ms * 1000.0).round() / 1000.0,
                "resolution": ev.resolution,
                "cache_entries": inc.cached_entries(),
                "image_decodes": image_decodes,
                "image_cache_hits": image_cache_hits
            }));
        }
    } else if requested != EvalDevice::Gpu
        && glaze_core::eval::streaming_for_resolution(
            size.unwrap_or(project.resolution as usize) as usize,
        )
    {
        // v2.9.0: CPU evaluations at 2048 px and above use the streamed map path
        // and report spill bytes written and peak spill size.
        glaze_core::image_input::reset_image_decode_counters();
        let t = Instant::now();
        let ev = glaze_core::eval::evaluate_streamed_maps_with_threads(
            &project,
            size.map(|s| s as usize),
            glaze_core::eval::default_eval_threads(),
        )?;
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        let mut memory = ev.memory.clone();
        // Keep the eval JSON material-map byte figure populated for scripts that
        // read it, while streamed_maps reports the row-streamed evaluator.
        memory.material_map_bytes = (ev.resolution as u64) * (ev.resolution as u64) * 64;
        let cache_hits = memory.cache_hits;
        let cache_misses = memory.cache_misses;
        let cache_hit_ms = memory.cache_hit_ms;
        let cache_store_ms = memory.cache_store_ms;
        let threads_used = memory.threads_used;
        memory_report = Some(memory);
        let (image_decodes, image_cache_hits) = glaze_core::image_input::image_decode_counters();
        rows.push(serde_json::json!({
            "pass": 0,
            "evaluated_nodes": ev.order.len(),
            "cached_nodes": cache_hits,
            "total_nodes": ev.order.len(),
            "threads_used": threads_used,
            "cache_hits": cache_hits,
            "cache_misses": cache_misses,
            "cache_hit_ms": cache_hit_ms,
            "cache_store_ms": cache_store_ms,
            "ms": (ms * 1000.0).round() / 1000.0,
            "resolution": ev.resolution,
            "cache_entries": 0,
            "image_decodes": image_decodes,
            "image_cache_hits": image_cache_hits
        }));
    } else {
        glaze_core::image_input::reset_image_decode_counters();
        let t = Instant::now();
        let out = glaze_render::evaluate_project(&project, size, requested)?;
        let ev = out.evaluation;
        let cache_hits = ev.memory.cache_hits;
        let cache_misses = ev.memory.cache_misses;
        let cache_hit_ms = ev.memory.cache_hit_ms;
        let cache_store_ms = ev.memory.cache_store_ms;
        let threads_used = ev.memory.threads_used;
        memory_report = Some(ev.memory.clone());
        backend = out.backend;
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        let (image_decodes, image_cache_hits) = glaze_core::image_input::image_decode_counters();
        rows.push(serde_json::json!({
            "pass": 0,
            "evaluated_nodes": ev.order.len(),
            "cached_nodes": cache_hits,
            "total_nodes": ev.order.len(),
            "threads_used": threads_used,
            "cache_hits": cache_hits,
            "cache_misses": cache_misses,
            "cache_hit_ms": cache_hit_ms,
            "cache_store_ms": cache_store_ms,
            "ms": (ms * 1000.0).round() / 1000.0,
            "resolution": ev.resolution,
            "cache_entries": 0,
            "image_decodes": image_decodes,
            "image_cache_hits": image_cache_hits
        }));
    }
    let (disk_hits, disk_misses, disk_hit_ns, disk_miss_ns) =
        glaze_core::image_input::image_disk_cache_counters();
    let disk_cache = serde_json::json!({
        "hits": disk_hits,
        "misses": disk_misses,
        "hit_ms": disk_hit_ns as f64 / 1_000_000.0,
        "miss_ms": disk_miss_ns as f64 / 1_000_000.0
    });
    let out = serde_json::json!({
        "file": file.display().to_string(),
        "project": project.name,
        "mode": if incremental { "incremental" } else { "full" },
        "size": size,
        "image_disk_cache": disk_cache,
        "device": if incremental {
            serde_json::json!({"requested": EvalDevice::Cpu.as_str(), "used": "cpu", "adapter": null, "backend": null, "device_type": null, "driver": null, "driver_info": null, "software": false, "fallback_reason": null})
        } else {
            backend.to_json()
        },
        "memory": memory_report,
        "passes": rows
    });
    if json {
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
    } else {
        println!(
            "{}: {} ({}, {} pass(es))",
            out["project"].as_str().unwrap_or("project"),
            file.display(),
            if incremental {
                "incremental"
            } else {
                "full evaluation"
            },
            passes
        );
        if !incremental {
            if backend.used == EvalDevice::Gpu {
                println!(
                    "  device: gpu ({})",
                    backend.adapter_summary().unwrap_or_default()
                );
                if backend.software {
                    println!("  note: the GPU adapter is a software rasteriser or CPU device; no hardware GPU acceleration was used.");
                }
            } else if let Some(reason) = &backend.fallback_reason {
                println!("  device: cpu (GPU path not used: {reason})");
            } else {
                println!("  device: cpu");
            }
        }
        if let Some(m) = &memory_report {
            println!("  memory: {}", memory_report_line(m));
        }
        for row in out["passes"].as_array().unwrap() {
            println!(
                "  pass {}: {} evaluated, {} cached of {} node(s), {:.1} ms (image decodes: {}, image cache hits: {})",
                row["pass"],
                row["evaluated_nodes"],
                row["cached_nodes"],
                row["total_nodes"],
                row["ms"].as_f64().unwrap_or(0.0),
                row["image_decodes"],
                row["image_cache_hits"]
            );
        }
    }
    Ok(0)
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
    let warm = evaluate_auto(&projects[0].1, Some(64))?;
    let warm_info =
        glaze_render::render_lit_preview(&warm.material, NormalConvention::OpenGl, 64, 64)?.info;

    let mut rows = Vec::new();
    for (id, project) in &projects {
        for &size in &sizes {
            let t0 = Instant::now();
            let ev = evaluate_auto(project, Some(size))?;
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
