//! Built-in example materials and the starter graph.
//!
//! The twenty-six presets are complete `.glaze` projects shipped in `examples/materials/`.
//! They are embedded at compile time so installed binaries can list and write them
//! without needing the source tree.

use crate::error::Result;
use crate::graph::{parse_project_str, Node, Project};
use crate::nodes::node_count;

/// One built-in example material.
#[derive(Debug, Clone, Copy)]
pub struct Preset {
    /// Short identifier used on the CLI and in MCP tools.
    pub id: &'static str,
    /// Human readable material name stored in the project.
    pub name: &'static str,
    /// One-line summary for listings and the gallery.
    pub summary: &'static str,
    /// File name under `examples/materials/`.
    pub file: &'static str,
    /// Embedded project JSON.
    pub source: &'static str,
}

/// All built-in material presets in gallery order.
pub const PRESETS: &[Preset] = &[
    Preset {
        id: "brick_wall",
        name: "Brick Wall",
        summary: "Running-bond clay bricks with worn mortar, per-brick colour variation and grime.",
        file: "brick_wall.glaze",
        source: include_str!("../../../examples/materials/brick_wall.glaze"),
    },
    Preset {
        id: "wood_planks",
        name: "Wood Planks",
        summary: "Six weathered timber planks with wavy ring grain and per-plank tone variation.",
        file: "wood_planks.glaze",
        source: include_str!("../../../examples/materials/wood_planks.glaze"),
    },
    Preset {
        id: "rusted_metal",
        name: "Rusted Metal",
        summary: "Riveted steel plates with brushed scratches and spreading matte orange corrosion.",
        file: "rusted_metal.glaze",
        source: include_str!("../../../examples/materials/rusted_metal.glaze"),
    },
    Preset {
        id: "concrete",
        name: "Concrete",
        summary: "Cast concrete with multi-scale mottling, pores, hairline cracks and soft stains.",
        file: "concrete.glaze",
        source: include_str!("../../../examples/materials/concrete.glaze"),
    },
    Preset {
        id: "fabric_weave",
        name: "Fabric Weave",
        summary: "Indigo cloth with alternating warp and weft threads, fibre fuzz and slubs.",
        file: "fabric_weave.glaze",
        source: include_str!("../../../examples/materials/fabric_weave.glaze"),
    },
    Preset {
        id: "cobblestone",
        name: "Cobblestone",
        summary: "Worn round cobbles from jittered Voronoi cells with mossy joints and deep AO.",
        file: "cobblestone.glaze",
        source: include_str!("../../../examples/materials/cobblestone.glaze"),
    },
    Preset {
        id: "worn_pavement",
        name: "Worn Pavement",
        summary: "Flagstone pavement with edge wear, cavity dirt and gradient-driven scuffs from mask nodes.",
        file: "worn_pavement.glaze",
        source: include_str!("../../../examples/materials/worn_pavement.glaze"),
    },
    Preset {
        id: "terrazzo_tiles",
        name: "Terrazzo Tiles",
        summary: "Per-tile varied terrazzo tiles with scattered diamond chips and fBm speckle.",
        file: "terrazzo_tiles.glaze",
        source: include_str!("../../../examples/materials/terrazzo_tiles.glaze"),
    },
    Preset {
        id: "deco_starburst",
        name: "Deco Starburst",
        summary: "Gold starbursts on a teal field, with gradient masks steering metal, roughness and height.",
        file: "deco_starburst.glaze",
        source: include_str!("../../../examples/materials/deco_starburst.glaze"),
    },
    Preset {
        id: "painted_metal",
        name: "Painted Metal",
        summary: "Layered painted steel: brushed steel base, a chipped teal paint coat masked by edge wear, and cavity grime multiplied on top, finished with post nodes and a map splitter.",
        file: "painted_metal.glaze",
        source: include_str!("../../../examples/materials/painted_metal.glaze"),
    },
    Preset {
        id: "engine_trim",
        name: "Engine Trim",
        summary: "Game-engine trim: layered alloy base, burnt-orange chipped paint, cavity grime and post grade, built to exercise every export target.",
        file: "engine_trim.glaze",
        source: include_str!("../../../examples/materials/engine_trim.glaze"),
    },
    Preset {
        id: "layered_stone_wall",
        name: "Layered Stone Wall",
        summary: "Two-layer stone wall: worn flagstone base with edge-wear dust and a lapped layer of smaller stones blended by height mode through a band mask.",
        file: "layered_stone_wall.glaze",
        source: include_str!("../../../examples/materials/layered_stone_wall.glaze"),
    },
    Preset {
        id: "terrain_material",
        name: "Terrain Material",
        summary: "Grouped terrain stone built from one reusable 'Stone Base' group used twice with different parameters, blended by a gradient mask.",
        file: "terrain_material.glaze",
        source: include_str!("../../../examples/materials/terrain_material.glaze"),
    },
    Preset {
        id: "laminated_floor",
        name: "Laminated Floor",
        summary: "Plank and grain timber base with a semi-gloss lacquer layer softened by box blur and a sheen overlay band, shaped by traffic and gradient masks.",
        file: "laminated_floor.glaze",
        source: include_str!("../../../examples/materials/laminated_floor.glaze"),
    },
    Preset {
        id: "brushed_steel",
        name: "Brushed Steel",
        summary: "Directional brushed stainless steel with fine streaks, bright metallic response and low roughness.",
        file: "brushed_steel.glaze",
        source: include_str!("../../../examples/materials/brushed_steel.glaze"),
    },
    Preset {
        id: "cast_iron",
        name: "Cast Iron",
        summary: "Dark cast iron with pitted cellular grain, high metallic value and satin roughness.",
        file: "cast_iron.glaze",
        source: include_str!("../../../examples/materials/cast_iron.glaze"),
    },
    Preset {
        id: "copper_patina",
        name: "Copper Patina",
        summary: "Aged copper with warm metal highlights and irregular verdigris patches.",
        file: "copper_patina.glaze",
        source: include_str!("../../../examples/materials/copper_patina.glaze"),
    },
    Preset {
        id: "sandstone",
        name: "Sandstone",
        summary: "Layered warm sandstone with fine sediment bands and soft pores.",
        file: "sandstone.glaze",
        source: include_str!("../../../examples/materials/sandstone.glaze"),
    },
    Preset {
        id: "marble",
        name: "Marble",
        summary: "Polished marble with soft white body and dark winding veins.",
        file: "marble.glaze",
        source: include_str!("../../../examples/materials/marble.glaze"),
    },
    Preset {
        id: "oak_parquet",
        name: "Oak Parquet",
        summary: "Warm oak parquet panels with linear grain, subtle gaps and satin finish.",
        file: "oak_parquet.glaze",
        source: include_str!("../../../examples/materials/oak_parquet.glaze"),
    },
    Preset {
        id: "burlap",
        name: "Burlap",
        summary: "Woven burlap cloth with coarse crossing threads and fibrous variation.",
        file: "burlap.glaze",
        source: include_str!("../../../examples/materials/burlap.glaze"),
    },
    Preset {
        id: "velvet",
        name: "Velvet",
        summary: "Deep burgundy velvet with soft folded texture and high roughness.",
        file: "velvet.glaze",
        source: include_str!("../../../examples/materials/velvet.glaze"),
    },
    Preset {
        id: "asphalt",
        name: "Asphalt",
        summary: "Dark rough asphalt with aggregate stones, fine pores and matte surface.",
        file: "asphalt.glaze",
        source: include_str!("../../../examples/materials/asphalt.glaze"),
    },
    Preset {
        id: "mossy_ground",
        name: "Mossy Ground",
        summary: "Forest floor with moss patches over dark damp earth.",
        file: "mossy_ground.glaze",
        source: include_str!("../../../examples/materials/mossy_ground.glaze"),
    },
    Preset {
        id: "enamel_paint",
        name: "Enamel Paint",
        summary: "Glossy enamel paint with subtle orange-peel texture and clean bright colour.",
        file: "enamel_paint.glaze",
        source: include_str!("../../../examples/materials/enamel_paint.glaze"),
    },
    Preset {
        id: "comic_ink",
        name: "Comic Ink",
        summary: "Stylised bold ink and halftone dots on a bright comic-book yellow.",
        file: "comic_ink.glaze",
        source: include_str!("../../../examples/materials/comic_ink.glaze"),
    },
];

/// Material family used for library tags and browsing. Families: metal, stone,
/// wood, fabric, ground, paint and stylised.
pub fn preset_family(id: &str) -> &'static str {
    match id {
        "rusted_metal" | "painted_metal" | "engine_trim" | "brushed_steel" | "cast_iron"
        | "copper_patina" => "metal",
        "brick_wall" | "cobblestone" | "worn_pavement" | "terrazzo_tiles"
        | "layered_stone_wall" | "terrain_material" | "sandstone" | "marble" => "stone",
        "wood_planks" | "laminated_floor" | "oak_parquet" => "wood",
        "fabric_weave" | "burlap" | "velvet" => "fabric",
        "concrete" | "asphalt" | "mossy_ground" => "ground",
        "enamel_paint" => "paint",
        "deco_starburst" | "comic_ink" => "stylised",
        _ => "stone",
    }
}

/// All preset families in display order.
pub const PRESET_FAMILIES: [&str; 7] = [
    "metal", "stone", "wood", "fabric", "ground", "paint", "stylised",
];

/// Look up a preset by id.
pub fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

/// Parse a built-in preset into a project.
pub fn load_preset(id: &str) -> Option<Project> {
    let p = preset(id)?;
    parse_project_str(p.source).ok()
}

/// Parse every built-in preset. Panics only if an embedded file is broken.
pub fn all_presets() -> Vec<Project> {
    PRESETS
        .iter()
        .map(|p| parse_project_str(p.source).expect("embedded preset must parse"))
        .collect()
}

/// A small valid starter graph used by `glaze new` and `glaze_create_project` when no
/// preset is selected. It builds a neutral rocky material from fBm, a colour ramp,
/// generated AO and a generated normal map.
pub fn starter_project(name: &str, resolution: u32) -> Project {
    let mut p = Project::empty(name);
    p.resolution = resolution;
    p.seed = 1;
    p.description = format!(
        "Starter material created by Glaze {}. Edit the fBm, colour ramp and uniform nodes, or add nodes from the {} in the library.",
        env!("CARGO_PKG_VERSION"),
        node_count()
    );
    p.add_node(
        Node::new("height_noise", "fbm")
            .with_param("scale", 4)
            .with_param("octaves", 5)
            .with_param("seed", 7),
    );
    p.add_node(
        Node::new("base_color", "color_ramp")
            .with_param("stops", "0:#222019;0.45:#6b5c47;0.75:#a08d70;1:#d6c7ab")
            .with_param("mode", "smooth"),
    );
    p.add_node(Node::new("roughness_value", "uniform").with_param("value", 0.7));
    p.add_node(Node::new("metallic_value", "uniform").with_param("value", 0.0));
    p.add_node(
        Node::new("ao", "ambient_occlusion")
            .with_param("radius", 8)
            .with_param("intensity", 3.0),
    );
    p.add_node(Node::new("material", "material").with_param("normal_strength", 4.0));
    p.connect("height_noise", "out", "base_color", "in");
    p.connect("base_color", "out", "material", "base_color");
    p.connect("height_noise", "out", "material", "height");
    p.connect("roughness_value", "out", "material", "roughness");
    p.connect("metallic_value", "out", "material", "metallic");
    p.connect("height_noise", "out", "ao", "height");
    p.connect("ao", "out", "material", "ao");
    p
}

/// Validate every embedded preset; used by tests and `glaze presets --check`.
pub fn validate_builtin_presets() -> Result<()> {
    for p in PRESETS {
        let project = parse_project_str(p.source)?;
        project.validate_strict()?;
    }
    starter_project("Starter", 512).validate_strict()?;
    Ok(())
}
