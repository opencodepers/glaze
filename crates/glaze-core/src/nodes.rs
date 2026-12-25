//! Node library: node specifications, parameter types, port types and validation.
//!
//! Every node in Glaze is declared once in this file. The same declarations drive
//! editor help, parameter validation, `glaze nodes`, `docs/NODES.md` and the MCP tools.

use crate::color::{parse_curve, parse_hex, parse_point, parse_stops};
use crate::error::{GlazeError, Result};
use serde_json::Value as Json;
use std::collections::BTreeMap;

/// The value type carried by a port.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataType {
    /// Single channel linear data: height, masks, roughness, metallic, AO.
    Gray,
    /// RGB colour. Gray outputs can connect to Color inputs and are promoted by replication.
    Color,
}

impl DataType {
    pub fn as_str(self) -> &'static str {
        match self {
            DataType::Gray => "gray",
            DataType::Color => "color",
        }
    }
}

/// Category used for grouping in the node browser and documentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeCategory {
    Generator,
    Mask,
    Filter,
    Adjustment,
    Operation,
    Color,
    Post,
    Pbr,
}

impl NodeCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            NodeCategory::Generator => "generator",
            NodeCategory::Mask => "mask",
            NodeCategory::Filter => "filter",
            NodeCategory::Adjustment => "adjustment",
            NodeCategory::Operation => "operation",
            NodeCategory::Color => "color",
            NodeCategory::Post => "post",
            NodeCategory::Pbr => "pbr",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "generator" => NodeCategory::Generator,
            "mask" => NodeCategory::Mask,
            "filter" => NodeCategory::Filter,
            "adjustment" => NodeCategory::Adjustment,
            "operation" => NodeCategory::Operation,
            "color" => NodeCategory::Color,
            "post" => NodeCategory::Post,
            "pbr" => NodeCategory::Pbr,
            _ => return None,
        })
    }
}

/// Owned port description used by dynamic node types (groups and plugins).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortInfo {
    pub name: String,
    pub ty: DataType,
    pub optional: bool,
    pub doc: String,
}

/// Owned parameter description used by dynamic node types and docs.
#[derive(Debug, Clone, PartialEq)]
pub struct ParamInfo {
    pub name: String,
    pub type_name: String,
    pub default: Json,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub variants: Vec<String>,
    pub doc: String,
}

/// Input or output port declaration.
#[derive(Debug, Clone, Copy)]
pub struct PortSpec {
    pub name: &'static str,
    pub ty: DataType,
    /// Optional inputs may stay unconnected; required inputs must have a connection.
    pub optional: bool,
    pub doc: &'static str,
}

const fn input(name: &'static str, ty: DataType, optional: bool, doc: &'static str) -> PortSpec {
    PortSpec {
        name,
        ty,
        optional,
        doc,
    }
}
const fn output(name: &'static str, ty: DataType, doc: &'static str) -> PortSpec {
    PortSpec {
        name,
        ty,
        optional: false,
        doc,
    }
}

/// Parameter type and constraints.
#[derive(Debug, Clone, Copy)]
pub enum ParamKind {
    Float {
        min: f32,
        max: f32,
        default: f32,
    },
    Int {
        min: i64,
        max: i64,
        default: i64,
    },
    Bool {
        default: bool,
    },
    Color {
        default: &'static str,
    },
    Enum {
        variants: &'static [&'static str],
        default: &'static str,
    },
    Text {
        default: &'static str,
    },
}

impl ParamKind {
    pub fn type_name(&self) -> &'static str {
        match self {
            ParamKind::Float { .. } => "float",
            ParamKind::Int { .. } => "int",
            ParamKind::Bool { .. } => "bool",
            ParamKind::Color { .. } => "color",
            ParamKind::Enum { .. } => "enum",
            ParamKind::Text { .. } => "text",
        }
    }

    /// Default value in the JSON representation used by `.glaze` files.
    pub fn default_json(&self) -> Json {
        match self {
            ParamKind::Float { default, .. } => Json::from(*default as f64),
            ParamKind::Int { default, .. } => Json::from(*default),
            ParamKind::Bool { default } => Json::from(*default),
            ParamKind::Color { default } => Json::from(*default),
            ParamKind::Enum { default, .. } => Json::from(*default),
            ParamKind::Text { default } => Json::from(*default),
        }
    }
}

/// Parameter declaration with documentation.
#[derive(Debug, Clone, Copy)]
pub struct ParamSpec {
    pub name: &'static str,
    pub kind: ParamKind,
    pub doc: &'static str,
}

const fn pf(name: &'static str, min: f32, max: f32, default: f32, doc: &'static str) -> ParamSpec {
    ParamSpec {
        name,
        kind: ParamKind::Float { min, max, default },
        doc,
    }
}
const fn pi(name: &'static str, min: i64, max: i64, default: i64, doc: &'static str) -> ParamSpec {
    ParamSpec {
        name,
        kind: ParamKind::Int { min, max, default },
        doc,
    }
}
const fn pb(name: &'static str, default: bool, doc: &'static str) -> ParamSpec {
    ParamSpec {
        name,
        kind: ParamKind::Bool { default },
        doc,
    }
}
const fn pe(
    name: &'static str,
    variants: &'static [&'static str],
    default: &'static str,
    doc: &'static str,
) -> ParamSpec {
    ParamSpec {
        name,
        kind: ParamKind::Enum { variants, default },
        doc,
    }
}
const fn pt(name: &'static str, default: &'static str, doc: &'static str) -> ParamSpec {
    ParamSpec {
        name,
        kind: ParamKind::Text { default },
        doc,
    }
}

/// Complete declaration of one node type.
#[derive(Debug, Clone, Copy)]
pub struct NodeSpec {
    /// Stable identifier used in `.glaze` files.
    pub id: &'static str,
    pub category: NodeCategory,
    pub doc: &'static str,
    pub inputs: &'static [PortSpec],
    pub outputs: &'static [PortSpec],
    pub params: &'static [ParamSpec],
}

impl NodeSpec {
    pub fn param(&self, name: &str) -> Option<&'static ParamSpec> {
        self.params.iter().find(|p| p.name == name)
    }
    pub fn input(&self, name: &str) -> Option<&'static PortSpec> {
        self.inputs.iter().find(|p| p.name == name)
    }
    pub fn output(&self, name: &str) -> Option<&'static PortSpec> {
        self.outputs.iter().find(|p| p.name == name)
    }

    pub fn input_infos(&self) -> Vec<PortInfo> {
        self.inputs
            .iter()
            .map(|p| PortInfo {
                name: p.name.to_string(),
                ty: p.ty,
                optional: p.optional,
                doc: p.doc.to_string(),
            })
            .collect()
    }

    pub fn output_infos(&self) -> Vec<PortInfo> {
        self.outputs
            .iter()
            .map(|p| PortInfo {
                name: p.name.to_string(),
                ty: p.ty,
                optional: false,
                doc: p.doc.to_string(),
            })
            .collect()
    }

    pub fn param_infos(&self) -> Vec<ParamInfo> {
        self.params
            .iter()
            .map(|p| {
                let (min, max) = match p.kind {
                    ParamKind::Float { min, max, .. } => (Some(min as f64), Some(max as f64)),
                    ParamKind::Int { min, max, .. } => (Some(min as f64), Some(max as f64)),
                    _ => (None, None),
                };
                let variants = match p.kind {
                    ParamKind::Enum { variants, .. } => {
                        variants.iter().map(|s| s.to_string()).collect()
                    }
                    _ => Vec::new(),
                };
                ParamInfo {
                    name: p.name.to_string(),
                    type_name: p.kind.type_name().to_string(),
                    default: p.kind.default_json(),
                    min,
                    max,
                    variants,
                    doc: p.doc.to_string(),
                }
            })
            .collect()
    }
}

/// Validate one JSON parameter value against a built-in parameter kind.
pub fn validate_param_json(kind: &ParamKind, name: &str, value: &Json) -> Result<()> {
    match (kind, value) {
        (ParamKind::Float { min, max, .. }, Json::Number(n)) => {
            let v = n.as_f64().unwrap_or(f64::NAN) as f32;
            if !v.is_finite() || v < *min - 1e-6 || v > *max + 1e-6 {
                return Err(GlazeError::validation(format!(
                    "parameter '{name}' = {v} is outside the allowed range {min}..={max}"
                )));
            }
            Ok(())
        }
        (ParamKind::Float { .. }, _) => Err(GlazeError::validation(format!(
            "parameter '{name}' must be a number"
        ))),
        (ParamKind::Int { min, max, .. }, Json::Number(n)) => {
            let f = n.as_f64().unwrap_or(f64::NAN);
            if !f.is_finite() || f.fract().abs() > 1e-6 {
                return Err(GlazeError::validation(format!(
                    "parameter '{name}' must be an integer, got {n}"
                )));
            }
            let v = f.round() as i64;
            if v < *min || v > *max {
                return Err(GlazeError::validation(format!(
                    "parameter '{name}' = {v} is outside the allowed range {min}..={max}"
                )));
            }
            Ok(())
        }
        (ParamKind::Int { .. }, _) => Err(GlazeError::validation(format!(
            "parameter '{name}' must be an integer"
        ))),
        (ParamKind::Bool { .. }, Json::Bool(_)) => Ok(()),
        (ParamKind::Bool { .. }, _) => Err(GlazeError::validation(format!(
            "parameter '{name}' must be true or false"
        ))),
        (ParamKind::Color { .. }, Json::String(s)) => {
            parse_hex(s)?;
            Ok(())
        }
        (ParamKind::Color { .. }, _) => Err(GlazeError::validation(format!(
            "parameter '{name}' must be a #rrggbb colour string"
        ))),
        (ParamKind::Enum { variants, .. }, Json::String(s)) => {
            if variants.contains(&s.as_str()) {
                Ok(())
            } else {
                Err(GlazeError::validation(format!(
                    "parameter '{name}' must be one of: {}",
                    variants.join(", ")
                )))
            }
        }
        (ParamKind::Enum { .. }, _) => Err(GlazeError::validation(format!(
            "parameter '{name}' must be a string"
        ))),
        (ParamKind::Text { .. }, Json::String(_)) => Ok(()),
        (ParamKind::Text { .. }, _) => Err(GlazeError::validation(format!(
            "parameter '{name}' must be a string"
        ))),
    }
}

const BLEND_MODES: &[&str] = &[
    "mix",
    "add",
    "multiply",
    "screen",
    "overlay",
    "subtract",
    "difference",
    "min",
    "max",
    "darken",
    "lighten",
    "soft_light",
    "hard_light",
];

const GENERATORS: &[NodeSpec] = &[
    NodeSpec {
        id: "image",
        category: NodeCategory::Generator,
        doc: "Image input: loads a PNG, TIFF or EXR file from disk and samples it as a tileable colour or grayscale source. Reads 8-bit and 16-bit PNG and TIFF files (grayscale, RGB or RGBA) and half-float or float OpenEXR files. color_space=srgb (default) treats the stored RGB values as sRGB-encoded colour; color_space=linear treats them as linear light and converts them into the sRGB-encoded colour space Glaze colour nodes use. The gray output is always linear. wrap=tile (default) repeats the image seamlessly outside 0..1; wrap=clamp holds the edge pixels. Since v2.6.0 a relative path resolves against the folder of the project file first, then falls back to the current working directory; saving a project rewrites absolute paths inside the project folder to relative paths, and existing absolute paths migrate losslessly. One decode cache is shared by every image node in an evaluation run, so repeated use of the same file decodes it once per run. An empty path renders a neutral grey placeholder; a missing file is an evaluation error that names the node and the path (resolved and raw) (FBX is not an image format and is not supported).",
        inputs: &[],
        outputs: &[
            output("color", DataType::Color, "Colour image (sRGB-encoded RGB, alpha preserved)."),
            output("gray", DataType::Gray, "Linear grayscale version (Rec. 709 luma of the linear colour)."),
            output("alpha", DataType::Gray, "Alpha channel; 1.0 for files without alpha."),
        ],
        params: &[
            pt("path", "", "Path to a PNG, TIFF or EXR image file. Empty renders a neutral grey placeholder."),
            pe("color_space", &["srgb", "linear"], "srgb", "How to interpret RGB values read from the file: srgb (default) or linear light."),
            pe("wrap", &["tile", "clamp"], "tile", "Sampling outside 0..1: tile wraps seamlessly (default), clamp holds edge pixels."),
        ],
    },
    NodeSpec {
        id: "uniform",
        category: NodeCategory::Generator,
        doc: "Fills the tile with one constant grayscale value. Useful for constant metallic, roughness floors and layer fills.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Constant grayscale value.")],
        params: &[pf("value", 0.0, 1.0, 0.5, "Constant value written to every pixel.")],
    },
    NodeSpec {
        id: "gradient",
        category: NodeCategory::Generator,
        doc: "Seamless cosine gradient along a quantised direction on the tile lattice. Always tiles because direction components are integers.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Gradient value.")],
        params: &[
            pf("angle", 0.0, 360.0, 0.0, "Direction in degrees. It is rounded to the nearest lattice direction for the chosen repeat."),
            pi("repeat", 1, 16, 1, "Number of full gradient cycles across the tile."),
            pf("phase", 0.0, 1.0, 0.0, "Phase offset in cycles."),
        ],
    },
    NodeSpec {
        id: "radial",
        category: NodeCategory::Generator,
        doc: "Tile-wrapped radial falloff around a centre point. Distance wraps on the torus, so the tile stays seamless even when the centre is near an edge.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Radial shape.")],
        params: &[
            pf("center_x", 0.0, 1.0, 0.5, "Centre U coordinate."),
            pf("center_y", 0.0, 1.0, 0.5, "Centre V coordinate."),
            pf("radius", 0.01, 1.0, 0.45, "Radius of the shape in tile units."),
            pf("falloff", 0.1, 8.0, 1.5, "Falloff exponent. Larger values make a tighter core."),
            pe("mode", &["smooth", "linear", "ring"], "smooth", "Falloff curve."),
        ],
    },
    NodeSpec {
        id: "shape",
        category: NodeCategory::Generator,
        doc: "Repeating grid of simple vector-like shapes with soft edges: circles, squares, diamonds, rings, crosses or triangles. Each cell is identical and wraps at the tile edge.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Shape mask, 1 inside the shape.")],
        params: &[
            pe("shape", &["circle", "square", "diamond", "ring", "cross", "triangle"], "circle", "Shape family."),
            pi("repeat_x", 1, 16, 4, "Shapes per row."),
            pi("repeat_y", 1, 16, 4, "Shapes per column."),
            pf("size", 0.05, 1.0, 0.8, "Shape size as a fraction of the cell."),
            pf("softness", 0.0, 0.5, 0.06, "Edge softness as a fraction of the cell."),
            pf("rotation", 0.0, 360.0, 0.0, "Rotation in degrees inside each cell."),
        ],
    },
    NodeSpec {
        id: "bricks",
        category: NodeCategory::Generator,
        doc: "Seamless brick bond. Mortar sits at value 0, bricks rise to 1 with a bevel and per-brick random height variation. Use offset 0.5 for running bond and 0 for stacked planks.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Brick height mask with mortar at 0.")],
        params: &[
            pi("rows", 1, 64, 8, "Brick rows."),
            pi("cols", 1, 64, 4, "Bricks per row."),
            pf("offset", 0.0, 1.0, 0.5, "Horizontal shift of odd rows in brick widths."),
            pf("gap", 0.0, 0.5, 0.08, "Mortar half-gap as a fraction of the brick cell."),
            pf("bevel", 0.001, 0.5, 0.08, "Bevel width from mortar edge to brick top."),
            pf("variation", 0.0, 1.0, 0.25, "Per-brick height variation."),
            pi("seed", 0, 1_000_000, 1, "Seed for per-brick variation."),
        ],
    },
    NodeSpec {
        id: "tiles",
        category: NodeCategory::Generator,
        doc: "Seamless grid of rounded square tiles with mortar gaps, bevels and per-tile random variation.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Tile height mask with mortar at 0.")],
        params: &[
            pi("rows", 1, 64, 8, "Tile rows."),
            pi("cols", 1, 64, 8, "Tile columns."),
            pf("gap", 0.0, 0.5, 0.08, "Mortar half-gap."),
            pf("bevel", 0.001, 0.5, 0.06, "Bevel width."),
            pf("roundness", 0.0, 0.5, 0.12, "Corner radius as a fraction of the tile cell."),
            pf("variation", 0.0, 1.0, 0.25, "Per-tile height variation."),
            pi("seed", 0, 1_000_000, 1, "Seed for per-tile variation."),
        ],
    },
    NodeSpec {
        id: "hex",
        category: NodeCategory::Generator,
        doc: "Seamless staggered hexagonal cell tiles. An even number of rows is used so the stagger wraps. Choose columns near 0.866 x rows for regular hexagons.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Hex tile height mask with gaps at 0.")],
        params: &[
            pi("rows", 2, 64, 8, "Rows of hexagons. Odd values are rounded up to the next even number."),
            pi("columns", 2, 64, 7, "Hexagons per row. Use about 0.866 x rows for regular hexagons."),
            pf("gap", 0.0, 0.5, 0.06, "Gap from the cell border as a fraction of the nearest-edge distance."),
            pf("bevel", 0.001, 0.5, 0.08, "Bevel width."),
            pf("variation", 0.0, 1.0, 0.2, "Per-tile height variation."),
            pi("seed", 0, 1_000_000, 1, "Seed for per-tile variation."),
        ],
    },
    NodeSpec {
        id: "checker",
        category: NodeCategory::Generator,
        doc: "Seamless checkerboard of 0 and 1 cells. Handy as a weave selector or a hard mask.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Checker value, 0 or 1.")],
        params: &[
            pi("cols", 2, 64, 8, "Checker columns."),
            pi("rows", 2, 64, 8, "Checker rows."),
            pf("phase", 0.0, 1.0, 0.0, "0 keeps the top-left cell dark; 1 inverts the checker."),
        ],
    },
    NodeSpec {
        id: "perlin",
        category: NodeCategory::Generator,
        doc: "Single octave of periodic Perlin gradient noise. Exactly tiles on the unit square.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Perlin noise, centred near 0.5.")],
        params: &[
            pi("scale", 1, 64, 4, "Noise cells per tile."),
            pi("seed", 0, 1_000_000, 1, "Random seed."),
            pf("contrast", 0.1, 4.0, 1.4, "Contrast around 0.5."),
        ],
    },
    NodeSpec {
        id: "simplex",
        category: NodeCategory::Generator,
        doc: "Periodic triangular gradient noise in the simplex family. Each square cell is split into two triangles with fade-weighted corner gradients; it tiles the square exactly.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Simplex-style noise.")],
        params: &[
            pi("scale", 1, 64, 6, "Noise cells per tile."),
            pi("seed", 0, 1_000_000, 1, "Random seed."),
            pf("contrast", 0.1, 4.0, 1.4, "Contrast around 0.5."),
        ],
    },
    NodeSpec {
        id: "value_noise",
        category: NodeCategory::Generator,
        doc: "Periodic smooth value noise. Good for soft stains, warp fields and organic variation.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Value noise.")],
        params: &[
            pi("scale", 1, 64, 8, "Noise cells per tile."),
            pi("seed", 0, 1_000_000, 1, "Random seed."),
            pf("contrast", 0.1, 4.0, 1.2, "Contrast around 0.5."),
        ],
    },
    NodeSpec {
        id: "voronoi",
        category: NodeCategory::Generator,
        doc: "Periodic Worley/cellular noise. Modes: f1 gives distance to the nearest feature point, f2-f1 gives bright cell borders, cell gives one random value per cell.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Cellular noise.")],
        params: &[
            pi("scale", 1, 64, 6, "Cells per tile."),
            pi("seed", 0, 1_000_000, 1, "Random seed."),
            pf("jitter", 0.0, 1.0, 0.9, "Feature point jitter inside each cell."),
            pe("mode", &["f1", "f2-f1", "cell"], "f1", "Cellular output mode."),
            pf("contrast", 0.1, 4.0, 1.2, "Contrast around 0.5."),
        ],
    },
    NodeSpec {
        id: "fbm",
        category: NodeCategory::Generator,
        doc: "Fractal Brownian motion from periodic Perlin octaves. Each octave doubles the period, so the sum stays seamless.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "fBm noise.")],
        params: &[
            pi("scale", 1, 64, 4, "Base period in cells per tile."),
            pi("octaves", 1, 10, 5, "Number of octaves."),
            pf("gain", 0.0, 1.0, 0.5, "Amplitude gain per octave."),
            pi("seed", 0, 1_000_000, 1, "Random seed."),
            pf("contrast", 0.1, 4.0, 1.4, "Contrast around 0.5."),
        ],
    },
    NodeSpec {
        id: "ridged",
        category: NodeCategory::Generator,
        doc: "Ridged multifractal noise built from periodic Perlin octaves. Produces sharp crests useful for rock cracks and veins.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Ridged noise.")],
        params: &[
            pi("scale", 1, 64, 4, "Base period in cells per tile."),
            pi("octaves", 1, 10, 5, "Number of octaves."),
            pf("gain", 0.0, 1.0, 0.5, "Amplitude gain per octave."),
            pi("seed", 0, 1_000_000, 1, "Random seed."),
            pf("contrast", 0.1, 4.0, 1.4, "Contrast around 0.5."),
        ],
    },
    NodeSpec {
        id: "turbulence",
        category: NodeCategory::Generator,
        doc: "Turbulence noise: sum of absolute periodic Perlin octaves. Softer and cloudier than ridged noise.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Turbulence noise.")],
        params: &[
            pi("scale", 1, 64, 4, "Base period in cells per tile."),
            pi("octaves", 1, 10, 5, "Number of octaves."),
            pf("gain", 0.0, 1.0, 0.5, "Amplitude gain per octave."),
            pi("seed", 0, 1_000_000, 1, "Random seed."),
            pf("contrast", 0.1, 4.0, 1.4, "Contrast around 0.5."),
        ],
    },
    NodeSpec {
        id: "clouds",
        category: NodeCategory::Generator,
        doc: "Soft billowy fractal clouds from absolute periodic Perlin octaves.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Cloud noise.")],
        params: &[
            pi("scale", 1, 64, 3, "Base period in cells per tile."),
            pi("octaves", 1, 10, 6, "Number of octaves."),
            pf("gain", 0.0, 1.0, 0.55, "Amplitude gain per octave."),
            pi("seed", 0, 1_000_000, 1, "Random seed."),
            pf("contrast", 0.1, 4.0, 1.3, "Contrast around 0.5."),
        ],
    },
    NodeSpec {
        id: "wave",
        category: NodeCategory::Generator,
        doc: "Seamless directional wave with optional periodic Perlin distortion. The direction is quantised to an integer lattice vector so the stripe pattern tiles exactly.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Wave value.")],
        params: &[
            pi("frequency", 1, 32, 8, "Wave cycles per tile."),
            pf("angle", 0.0, 360.0, 0.0, "Wave direction in degrees."),
            pf("phase", 0.0, 1.0, 0.0, "Phase offset in cycles."),
            pe("wave_type", &["sine", "triangle", "saw"], "sine", "Wave shape."),
            pf("warp", 0.0, 1.0, 0.0, "Distortion amount from periodic Perlin noise."),
            pi("warp_scale", 1, 32, 4, "Period of the distortion noise."),
            pi("seed", 0, 1_000_000, 1, "Seed for distortion noise."),
        ],
    },

    NodeSpec {
        id: "tile_generator",
        category: NodeCategory::Generator,
        doc: "Tile generator: a seamless grid of tiles where every tile gets its own colour between two colours, its own random rotation, scale and optional position offset, with gaps and rounded corners. Outputs both the coloured tile surface and the tile mask.",
        inputs: &[],
        outputs: &[
            output("color", DataType::Color, "Coloured tiles over a dark mortar background."),
            output("mask", DataType::Gray, "Tile mask, 1 on a tile and 0 in the gap."),
        ],
        params: &[
            pi("rows", 1, 32, 6, "Tile rows."),
            pi("cols", 1, 32, 6, "Tile columns."),
            pf("gap", 0.0, 0.5, 0.08, "Mortar gap as a fraction of the tile cell."),
            pf("roundness", 0.0, 0.5, 0.12, "Corner radius as a fraction of the tile cell."),
            pf("rotation", 0.0, 180.0, 25.0, "Maximum random rotation per tile in degrees."),
            pf("scale_variation", 0.0, 0.8, 0.2, "Random size reduction per tile."),
            pf("offset_variation", 0.0, 0.5, 0.0, "Maximum random position offset per tile as a fraction of the tile cell."),
            ParamSpec { name: "color_a", kind: ParamKind::Color { default: "#d8c6a4" }, doc: "First tile colour." },
            ParamSpec { name: "color_b", kind: ParamKind::Color { default: "#5f7f86" }, doc: "Second tile colour." },
            pf("variation", 0.0, 1.0, 0.35, "Per-tile brightness and hue variation."),
            pi("seed", 0, 1_000_000, 1, "Seed for per-tile randomness."),
        ],
    },
    NodeSpec {
        id: "shape_curve",
        category: NodeCategory::Generator,
        doc: "Curve shape node: sums one or more closed cubic bezier shapes and thresholds the sum into a mask. Shapes use editable control points. Format: one or more shapes separated by '|', each shape is a closed loop of x,y anchor points separated by ';'. Anchors are joined by smooth cubic bezier segments.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Thresholded shape mask, 1 inside the summed shapes.")],
        params: &[
            pt("shapes", "0.24,0.5;0.24,0.28;0.52,0.28;0.52,0.5;0.52,0.72;0.24,0.72|0.44,0.56;0.44,0.34;0.80,0.34;0.80,0.56;0.80,0.78;0.44,0.78", "Closed bezier shapes as anchor points: shapes separated by '|', anchors as x,y pairs separated by ';'."),
            pf("threshold", 0.0, 4.0, 0.5, "Sum level where the output switches on. Overlapping shapes add up."),
            pf("softness", 0.0, 0.5, 0.02, "Half-width of the smooth transition around the threshold."),
        ],
    },
    NodeSpec {
        id: "flood_fill",
        category: NodeCategory::Generator,
        doc: "Flood fill: grows regions from seed points across connected pixels inside a colour tolerance and fills each region with one colour. Seeds use tile coordinates as x,y pairs separated by semicolons. Outputs the filled colour image and a region mask.",
        inputs: &[input("in", DataType::Color, false, "Source image to fill.")],
        outputs: &[
            output("color", DataType::Color, "Source image with filled regions."),
            output("mask", DataType::Gray, "Region mask, 1 where a seed filled the pixel."),
        ],
        params: &[
            pt("seeds", "0.2,0.2;0.8,0.3;0.3,0.8;0.75,0.75", "Seed positions as x,y pairs separated by semicolons."),
            pf("tolerance", 0.0, 1.0, 0.12, "Maximum per-channel colour difference from the seed colour."),
            ParamSpec { name: "color", kind: ParamKind::Color { default: "#b8503a" }, doc: "Fill colour." },
            pf("opacity", 0.0, 1.0, 0.85, "Blend amount between the source colour and the fill colour."),
        ],
    },
    NodeSpec {
        id: "flood_fill_random",
        category: NodeCategory::Generator,
        doc: "Flood fill random: places random seed points on a jittered grid, grows each region inside a colour tolerance, and fills regions with colours mixed between two colours plus brightness variation. Outputs the filled colour image and a region mask.",
        inputs: &[input("in", DataType::Color, false, "Source image to fill.")],
        outputs: &[
            output("color", DataType::Color, "Source image with filled regions."),
            output("mask", DataType::Gray, "Region mask, 1 where a seed filled the pixel."),
        ],
        params: &[
            pi("count", 1, 64, 8, "Number of random seeds."),
            pf("jitter", 0.0, 1.0, 0.8, "Random position variation of each seed inside its grid cell."),
            pf("tolerance", 0.0, 1.0, 0.12, "Maximum per-channel colour difference from the seed colour."),
            ParamSpec { name: "color_a", kind: ParamKind::Color { default: "#d9a15b" }, doc: "First fill colour." },
            ParamSpec { name: "color_b", kind: ParamKind::Color { default: "#3c7a89" }, doc: "Second fill colour." },
            pf("variation", 0.0, 1.0, 0.35, "Per-region colour blend and brightness variation."),
            pf("opacity", 0.0, 1.0, 0.85, "Blend amount between the source colour and the fill colour."),
            pi("seed", 0, 1_000_000, 1, "Seed for random seed positions and colours."),
        ],
    },
    NodeSpec {
        id: "scatter_points",
        category: NodeCategory::Generator,
        doc: "Scatters coloured dots, squares, diamonds or stars on a periodic jittered grid of points. Each point gets its own colour, size and shape orientation. Outputs colour and a gray point mask.",
        inputs: &[],
        outputs: &[
            output("color", DataType::Color, "Scattered points on a dark background."),
            output("mask", DataType::Gray, "Point mask, 1 inside a point."),
        ],
        params: &[
            pi("scale", 1, 64, 8, "Grid cells per tile."),
            pf("jitter", 0.0, 1.0, 0.9, "Point jitter inside each cell."),
            pf("radius", 0.01, 0.5, 0.12, "Point radius in cell units."),
            pf("radius_variation", 0.0, 1.0, 0.5, "Random radius variation per point."),
            pf("softness", 0.0, 0.5, 0.08, "Edge softness as a fraction of the point radius."),
            pe("shape", &["circle", "square", "diamond", "star"], "circle", "Point shape."),
            ParamSpec { name: "color_a", kind: ParamKind::Color { default: "#f0e2c0" }, doc: "First point colour." },
            ParamSpec { name: "color_b", kind: ParamKind::Color { default: "#8a6a44" }, doc: "Second point colour." },
            pf("variation", 0.0, 1.0, 0.4, "Per-point colour and brightness variation."),
            pi("seed", 0, 1_000_000, 1, "Seed for point placement and colour."),
        ],
    },
    NodeSpec {
        id: "scatter_splines",
        category: NodeCategory::Generator,
        doc: "Scatters coloured dots along a family of wrapped wavy splines. Each spline is a periodic sine curve; dots are placed at jittered spacing along it and kept or dropped by density. Outputs colour and a gray dot mask.",
        inputs: &[],
        outputs: &[
            output("color", DataType::Color, "Dots scattered along the splines."),
            output("mask", DataType::Gray, "Dot mask, 1 inside a dot."),
        ],
        params: &[
            pi("lines", 1, 16, 3, "Number of horizontal wavy splines."),
            pf("amplitude", 0.0, 0.45, 0.14, "Wave amplitude of each spline in tile units."),
            pi("frequency", 1, 8, 1, "Wave cycles across the tile."),
            pf("spacing", 0.02, 0.5, 0.14, "Dot spacing along the spline in tile units."),
            pf("width", 0.002, 0.1, 0.018, "Dot radius in tile units."),
            pf("jitter", 0.0, 1.0, 0.5, "Random jitter of dot position and size."),
            pf("density", 0.0, 1.0, 0.75, "Fraction of spacing slots that keep a dot."),
            ParamSpec { name: "color_a", kind: ParamKind::Color { default: "#e6d8b8" }, doc: "First dot colour." },
            ParamSpec { name: "color_b", kind: ParamKind::Color { default: "#7a8e6a" }, doc: "Second dot colour." },
            pf("variation", 0.0, 1.0, 0.4, "Per-dot colour and brightness variation."),
            pi("seed", 0, 1_000_000, 1, "Seed for spline phase and dots."),
        ],
    },
    NodeSpec {
        id: "splatter_circular",
        category: NodeCategory::Generator,
        doc: "Splatter circular: scatters coloured shapes in concentric rings around the tile centre, like a radial splatter pattern. Count, rings, radius, shape, size, jitter, softness, colours and variation control the layout. Shapes wrap across the tile edges, so the output tiles exactly. Outputs colour and a gray shape mask.",
        inputs: &[],
        outputs: &[
            output("color", DataType::Color, "Circular splatter shapes on a dark background."),
            output("mask", DataType::Gray, "Shape mask, 1 inside a shape."),
        ],
        params: &[
            pi("count", 1, 256, 24, "Total number of shapes placed on the rings."),
            pi("rings", 1, 8, 3, "Number of concentric rings."),
            pf("radius", 0.05, 0.5, 0.42, "Outer radius of the rings in tile units."),
            pe("shape", &["circle", "square", "diamond", "star"], "circle", "Shape placed at each ring point."),
            pf("size", 0.005, 0.2, 0.035, "Shape radius in tile units."),
            pf("jitter", 0.0, 1.0, 0.35, "Random angle, radius and size jitter per shape."),
            pf("softness", 0.0, 0.5, 0.1, "Edge softness as a fraction of the shape radius."),
            ParamSpec { name: "color_a", kind: ParamKind::Color { default: "#f0e2c0" }, doc: "First shape colour." },
            ParamSpec { name: "color_b", kind: ParamKind::Color { default: "#8a6a44" }, doc: "Second shape colour." },
            pf("variation", 0.0, 1.0, 0.4, "Per-shape colour blend and brightness variation."),
            pi("seed", 0, 1_000_000, 1, "Seed for ring placement and colour."),
        ],
    },
    NodeSpec {
        id: "splatter",
        category: NodeCategory::Generator,
        doc: "Organic paint or mud splatter: every periodic cell holds one stretched main blob and two small satellite drops that merge smoothly. Outputs colour and a gray splatter mask.",
        inputs: &[],
        outputs: &[
            output("color", DataType::Color, "Splatter blobs on a dark background."),
            output("mask", DataType::Gray, "Splatter mask, 1 inside a blob."),
        ],
        params: &[
            pi("scale", 1, 32, 5, "Cells per tile."),
            pf("jitter", 0.0, 1.0, 0.8, "Blob centre jitter inside each cell."),
            pf("radius", 0.05, 0.6, 0.28, "Main blob radius in cell units."),
            pf("softness", 0.0, 0.5, 0.12, "Edge softness."),
            pf("stretch", 0.0, 0.8, 0.3, "Random elongation of blobs."),
            ParamSpec { name: "color_a", kind: ParamKind::Color { default: "#d8c8a8" }, doc: "First splatter colour." },
            ParamSpec { name: "color_b", kind: ParamKind::Color { default: "#6e5a40" }, doc: "Second splatter colour." },
            pf("variation", 0.0, 1.0, 0.5, "Per-blob colour and brightness variation."),
            pi("seed", 0, 1_000_000, 1, "Seed for blob placement."),
        ],
    },
    NodeSpec {
        id: "starburst",
        category: NodeCategory::Generator,
        doc: "Seamless grid of pointed starbursts. Each cell gets a random rotation and colour; the star radius follows a cosine lobe pattern with a configurable inner radius and point count. Outputs colour and a gray star mask.",
        inputs: &[],
        outputs: &[
            output("color", DataType::Color, "Starbursts on a dark background."),
            output("mask", DataType::Gray, "Star mask, 1 inside a star."),
        ],
        params: &[
            pi("repeat_x", 1, 12, 4, "Stars per row."),
            pi("repeat_y", 1, 12, 4, "Stars per column."),
            pi("points", 3, 16, 8, "Number of star points."),
            pf("size", 0.1, 1.0, 0.8, "Star radius as a fraction of the cell."),
            pf("inner", 0.0, 0.9, 0.35, "Inner radius ratio between the points."),
            pf("rotation", 0.0, 180.0, 0.0, "Maximum random rotation per star in degrees."),
            pf("softness", 0.0, 0.5, 0.05, "Edge softness as a fraction of the star radius."),
            ParamSpec { name: "color_a", kind: ParamKind::Color { default: "#f4e2a8" }, doc: "First star colour." },
            ParamSpec { name: "color_b", kind: ParamKind::Color { default: "#c8903c" }, doc: "Second star colour." },
            pf("variation", 0.0, 1.0, 0.4, "Per-star colour and brightness variation."),
            pi("seed", 0, 1_000_000, 1, "Seed for star rotation and colour."),
        ],
    },
    NodeSpec {
        id: "pavement",
        category: NodeCategory::Generator,
        doc: "Irregular flagstone pavement from jittered periodic cells. Squareness blends round Voronoi cobbles with boxy flagstones; joints sit at height 0 with a soft bevel and per-stone height and colour variation. Outputs height, colour and stone mask.",
        inputs: &[],
        outputs: &[
            output("out", DataType::Gray, "Stone height mask with joints at 0."),
            output("color", DataType::Color, "Per-stone colour with dark joints."),
            output("mask", DataType::Gray, "Stone mask, 1 on a stone."),
        ],
        params: &[
            pi("scale", 1, 32, 6, "Stone cells per tile."),
            pf("jitter", 0.0, 1.0, 0.65, "Feature point jitter inside each cell."),
            pf("squareness", 0.0, 1.0, 0.6, "Blend between round (0) and boxy (1) stones."),
            pf("gap", 0.0, 0.5, 0.05, "Joint half-width."),
            pf("bevel", 0.001, 0.5, 0.08, "Bevel width from joint to stone top."),
            pf("variation", 0.0, 1.0, 0.3, "Per-stone height variation."),
            ParamSpec { name: "color_a", kind: ParamKind::Color { default: "#9a9284" }, doc: "First stone colour." },
            ParamSpec { name: "color_b", kind: ParamKind::Color { default: "#6a6258" }, doc: "Second stone colour." },
            pf("color_variation", 0.0, 1.0, 0.4, "Per-stone colour variation."),
            pi("seed", 0, 1_000_000, 1, "Seed for stone layout."),
        ],
    },
    NodeSpec {
        id: "brick_variants",
        category: NodeCategory::Generator,
        doc: "Brick bond with irregular row heights and brick widths: every row gets a random height and every brick a random width, with per-brick colour and height variation. Offsets odd rows for a running bond. Outputs height and colour.",
        inputs: &[],
        outputs: &[
            output("out", DataType::Gray, "Brick height mask with mortar at 0."),
            output("color", DataType::Color, "Per-brick colour with dark mortar."),
        ],
        params: &[
            pi("rows", 1, 32, 8, "Brick rows."),
            pi("cols", 1, 32, 4, "Average bricks per row."),
            pf("offset", 0.0, 1.0, 0.5, "Horizontal shift of odd rows as a fraction of the tile."),
            pf("row_variation", 0.0, 0.5, 0.25, "Random row height variation."),
            pf("col_variation", 0.0, 0.5, 0.35, "Random brick width variation."),
            pf("gap", 0.0, 0.5, 0.07, "Mortar half-gap."),
            pf("bevel", 0.001, 0.5, 0.08, "Bevel width from mortar to brick top."),
            pf("variation", 0.0, 1.0, 0.25, "Per-brick height variation."),
            ParamSpec { name: "color_a", kind: ParamKind::Color { default: "#b5674a" }, doc: "First brick colour." },
            ParamSpec { name: "color_b", kind: ParamKind::Color { default: "#7a4a3e" }, doc: "Second brick colour." },
            pf("color_variation", 0.0, 1.0, 0.5, "Per-brick colour variation."),
            pi("seed", 0, 1_000_000, 1, "Seed for brick layout and colour."),
        ],
    },
    NodeSpec {
        id: "rounded_polygon",
        category: NodeCategory::Generator,
        doc: "Repeating grid of regular rounded polygons with a configurable side count. Outputs the filled shape mask and an outline band channel for borders and inlays.",
        inputs: &[],
        outputs: &[
            output("out", DataType::Gray, "Filled polygon mask, 1 inside."),
            output("edge", DataType::Gray, "Outline band inside the polygon edge."),
        ],
        params: &[
            pi("sides", 3, 12, 6, "Number of polygon sides."),
            pi("repeat_x", 1, 16, 3, "Polygons per row."),
            pi("repeat_y", 1, 16, 3, "Polygons per column."),
            pf("size", 0.05, 1.0, 0.85, "Polygon radius as a fraction of the cell."),
            pf("roundness", 0.0, 0.45, 0.2, "Corner rounding as a fraction of the cell."),
            pf("edge_width", 0.0, 0.5, 0.12, "Outline band width as a fraction of the polygon radius."),
            pf("softness", 0.0, 0.5, 0.04, "Edge softness as a fraction of the cell."),
            pf("rotation", 0.0, 360.0, 0.0, "Rotation in degrees inside each cell."),
        ],
    },
    NodeSpec {
        id: "arcs",
        category: NodeCategory::Generator,
        doc: "Repeating grid of circular arcs with a start angle and sweep, thickness and soft ends. Outputs the arc fill mask and an outline band channel.",
        inputs: &[],
        outputs: &[
            output("out", DataType::Gray, "Arc fill mask, 1 inside the arc."),
            output("edge", DataType::Gray, "Outline band inside the arc edge."),
        ],
        params: &[
            pi("repeat_x", 1, 16, 4, "Arcs per row."),
            pi("repeat_y", 1, 16, 4, "Arcs per column."),
            pf("size", 0.05, 1.0, 0.85, "Arc radius as a fraction of the cell."),
            pf("thickness", 0.02, 0.9, 0.22, "Arc thickness as a fraction of the arc radius."),
            pf("start_angle", 0.0, 360.0, 0.0, "Start angle in degrees."),
            pf("sweep", 1.0, 360.0, 240.0, "Sweep angle in degrees."),
            pf("edge_width", 0.0, 0.5, 0.2, "Outline band width as a fraction of the arc thickness."),
            pf("softness", 0.0, 0.5, 0.04, "Edge softness as a fraction of the cell."),
            pf("rotation", 0.0, 360.0, 0.0, "Rotation in degrees inside each cell."),
        ],
    },
    NodeSpec {
        id: "rings",
        category: NodeCategory::Generator,
        doc: "Repeating grid of concentric rings. Outputs all rings, and splits them into even and odd ring channels so each set can feed a different colour, height or mask.",
        inputs: &[],
        outputs: &[
            output("out", DataType::Gray, "All rings mask."),
            output("even", DataType::Gray, "Even ring index channel."),
            output("odd", DataType::Gray, "Odd ring index channel."),
        ],
        params: &[
            pi("repeat_x", 1, 16, 3, "Ring groups per row."),
            pi("repeat_y", 1, 16, 3, "Ring groups per column."),
            pi("rings", 1, 8, 3, "Number of concentric rings."),
            pf("size", 0.05, 1.0, 0.9, "Outer radius as a fraction of the cell."),
            pf("thickness", 0.02, 0.95, 0.42, "Ring thickness as a fraction of the ring spacing."),
            pf("softness", 0.0, 0.5, 0.04, "Edge softness as a fraction of the cell."),
            pf("rotation", 0.0, 360.0, 0.0, "Rotation in degrees inside each cell."),
        ],
    },
    NodeSpec {
        id: "spline",
        category: NodeCategory::Generator,
        doc: "Spline stroke generator: draws a smooth periodic Catmull-Rom curve through the given points and outputs a soft grayscale stroke mask. Distance wraps in both axes, so the stroke tiles seamlessly across the edges.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Spline stroke mask, 1 on the stroke.")],
        params: &[
            pt("points", "0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42", "Curve control points as x,y pairs separated by semicolons (at least two points)."),
            pf("width", 0.005, 0.5, 0.06, "Stroke half-width in tile units."),
            pf("softness", 0.001, 0.5, 0.03, "Soft edge falloff beyond the stroke half-width."),
            pi("samples", 8, 256, 64, "Polyline samples used to approximate the curve."),
        ],
    },
    NodeSpec {
        id: "polygon",
        category: NodeCategory::Generator,
        doc: "Repeating grid of regular n-gon shapes with per-cell random rotation and scale variation. Outputs a soft filled polygon mask and tiles seamlessly.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Filled polygon mask, 1 inside.")],
        params: &[
            pi("cols", 1, 32, 4, "Polygon columns per tile."),
            pi("rows", 1, 32, 4, "Polygon rows per tile."),
            pi("sides", 3, 16, 6, "Number of polygon sides."),
            pf("radius", 0.05, 0.5, 0.38, "Polygon radius as a fraction of the cell."),
            pf("rotation", 0.0, 360.0, 0.0, "Base rotation in degrees."),
            pf("softness", 0.001, 0.5, 0.02, "Edge softness in tile units."),
            pf("variation", 0.0, 0.5, 0.0, "Per-cell random rotation and scale variation."),
            pi("seed", 0, 1_000_000, 1, "Seed for per-cell random rotation and scale."),
        ],
    },
    NodeSpec {
        id: "curve_gradient",
        category: NodeCategory::Generator,
        doc: "Curve gradient: a seamless gradient along an integer lattice direction whose profile comes from an editable curve. The curve maps gradient position (x) to output value (y). Mirror mode folds the gradient into a smooth triangle so the tile stays seamless with any curve; repeat mode wraps the curve directly and is seamless when both endpoints match.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Curve-driven gradient value.")],
        params: &[
            pt("curve", "0,0;0.25,0.12;0.5,0.5;0.75,0.88;1,1", "Curve control points as x,y pairs in 0..1 separated by semicolons."),
            pf("angle", 0.0, 360.0, 0.0, "Direction in degrees. It is rounded to the nearest lattice direction for the chosen repeat."),
            pi("repeat", 1, 16, 1, "Number of full gradient cycles across the tile."),
            pf("phase", 0.0, 1.0, 0.0, "Phase offset in cycles."),
            pe("mode", &["mirror", "repeat"], "mirror", "How the curve is applied: mirror folds the gradient into a triangle, repeat wraps it."),
        ],
    },
    NodeSpec {
        id: "shape_path",
        category: NodeCategory::Generator,
        doc: "Shape path: places evenly spaced copies of a circle, square, diamond or star along a smooth periodic Catmull-Rom spline path. Shapes wrap across the tile edges and can be jittered in position, size and rotation.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Shape mask, 1 inside a shape.")],
        params: &[
            pt("path", "0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42", "Path control points as x,y pairs separated by semicolons (at least two points)."),
            pe("shape", &["circle", "square", "diamond", "star"], "circle", "Shape placed along the path."),
            pi("count", 1, 64, 8, "Number of shapes placed along the path."),
            pf("size", 0.02, 0.5, 0.09, "Shape radius in tile units."),
            pf("softness", 0.001, 0.25, 0.02, "Edge softness in tile units."),
            pf("jitter", 0.0, 1.0, 0.0, "Random position, size and rotation jitter per shape."),
            pf("rotation", 0.0, 360.0, 0.0, "Base shape rotation in degrees."),
            pf("start", 0.0, 1.0, 0.0, "Start position along the path as a fraction of the path length."),
            pi("seed", 0, 1_000_000, 1, "Seed for per-shape jitter."),
            pi("samples", 8, 256, 96, "Polyline samples used to approximate the path."),
        ],
    },
    NodeSpec {
        id: "bezier_curve",
        category: NodeCategory::Generator,
        doc: "Cubic Bezier curve stroke generator: draws one cubic Bezier segment from four control points p0 to p3 and outputs a soft grayscale stroke mask. Distance wraps in both axes, so the stroke and its ends tile seamlessly across the edges.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Bezier stroke mask, 1 on the stroke.")],
        params: &[
            pt("p0", "0.10,0.50", "Start point as x,y in 0..1."),
            pt("p1", "0.32,0.12", "First cubic Bezier control handle as x,y in 0..1."),
            pt("p2", "0.68,0.88", "Second cubic Bezier control handle as x,y in 0..1."),
            pt("p3", "0.90,0.50", "End point as x,y in 0..1."),
            pf("thickness", 0.005, 0.5, 0.06, "Stroke half-width in tile units."),
            pf("softness", 0.001, 0.5, 0.03, "Soft edge falloff beyond the stroke half-width."),
            pi("samples", 8, 256, 64, "Polyline samples used to approximate the Bezier curve."),
        ],
    },
    NodeSpec {
        id: "curve_spline",
        category: NodeCategory::Generator,
        doc: "Curve spline stroke generator: draws a smooth periodic Catmull-Rom curve through two to eight control points and outputs a soft grayscale stroke mask. Distance wraps in both axes, so the curve tiles seamlessly across the edges.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Curve stroke mask, 1 on the stroke.")],
        params: &[
            pt("points", "0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42", "Curve control points as x,y pairs separated by semicolons (two to eight points)."),
            pf("thickness", 0.005, 0.5, 0.06, "Stroke half-width in tile units."),
            pf("softness", 0.001, 0.5, 0.03, "Soft edge falloff beyond the stroke half-width."),
            pi("samples", 8, 256, 96, "Polyline samples used to approximate the curve."),
        ],
    },
    NodeSpec {
        id: "path_gradient",
        category: NodeCategory::Generator,
        doc: "Path gradient: a seamless grayscale gradient driven by a smooth path through control points. Modes: along grades by arc-length position on the path, distance grades by shortest distance to the path, x and y grade along the tile axes. A mirror fold keeps every mode seamless when the tile repeats.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Path-driven gradient value.")],
        params: &[
            pt("points", "0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42", "Path control points as x,y pairs separated by semicolons (two to eight points)."),
            pe("mode", &["along", "distance", "x", "y"], "along", "Gradient mode: arc-length along the path, distance to the path, or tile axis x or y."),
            pf("phase", 0.0, 1.0, 0.0, "Phase offset in cycles."),
            pi("repeat", 1, 8, 1, "Number of gradient cycles across the tile or path."),
            pi("samples", 8, 256, 128, "Polyline samples used to approximate the path."),
        ],
    },
    NodeSpec {
        id: "path_scatter",
        category: NodeCategory::Generator,
        doc: "Path scatter: places evenly spaced circles, squares, diamonds or stars along a smooth periodic Catmull-Rom path through control points. Shapes wrap across the tile edges and can be jittered in position, size and rotation.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Scattered shape mask, 1 inside a shape.")],
        params: &[
            pt("points", "0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42", "Path control points as x,y pairs separated by semicolons (two to eight points)."),
            pe("shape", &["circle", "square", "diamond", "star"], "circle", "Shape placed along the path."),
            pi("count", 1, 64, 8, "Number of shapes placed along the path."),
            pf("size", 0.02, 0.5, 0.07, "Shape radius in tile units."),
            pf("softness", 0.001, 0.25, 0.02, "Edge softness in tile units."),
            pf("jitter", 0.0, 1.0, 0.0, "Random position, size and rotation jitter per shape."),
            pf("rotation", 0.0, 360.0, 0.0, "Base shape rotation in degrees."),
            pf("start", 0.0, 1.0, 0.0, "Start position along the path as a fraction of the path length."),
            pi("seed", 0, 1_000_000, 1, "Seed for per-shape jitter."),
            pi("samples", 8, 256, 96, "Polyline samples used to approximate the path."),
        ],
    },

    NodeSpec {
        id: "graph_iterate",
        category: NodeCategory::Generator,
        doc: "Graph iterator: evaluates an embedded .glaze subgraph a fixed number of times and feeds each result into the next pass through the subgraph's `graph_input` node. The subgraph must contain one material node whose base colour is the iteration result. Outputs the final colour and its luminance. Use it for repeated feedback, cellular growth and recursive blending.",
        inputs: &[input("in", DataType::Color, true, "Initial image fed into the first pass (optional; mid grey when unconnected).")],
        outputs: &[
            output("out", DataType::Gray, "Luminance of the final iteration result."),
            output("color", DataType::Color, "Colour of the final iteration result."),
        ],
        params: &[
            pt("graph", "", "Serialized .glaze project that holds the iterated subgraph; include a `graph_input` node for the previous result and one material node for the output."),
            pi("iterations", 1, 32, 3, "Number of times the embedded subgraph runs."),
        ],
    },
    NodeSpec {
        id: "scatter_shape",
        category: NodeCategory::Generator,
        doc: "Scatter over shape: places a chosen number of deterministic shapes inside the filled area of an input shape or mask. Candidate points are accepted only where the input mask is on; shapes wrap across the tile edges and can be jittered in position, size and rotation. Outputs the scattered shape mask and a per-shape coloured image.",
        inputs: &[input("shape", DataType::Gray, false, "Shape or mask that limits where shapes may be placed.")],
        outputs: &[
            output("out", DataType::Gray, "Scattered shape mask, 1 inside a shape."),
            output("color", DataType::Color, "Per-shape colour over a dark background."),
        ],
        params: &[
            pi("count", 1, 256, 24, "Number of shapes to place inside the input mask."),
            pe("shape", &["circle", "square", "diamond", "star", "triangle", "hexagon"], "circle", "Shape kind to scatter."),
            pf("size", 0.01, 0.4, 0.07, "Shape radius in tile units."),
            pf("softness", 0.001, 0.25, 0.02, "Edge softness in tile units."),
            pf("jitter", 0.0, 1.0, 0.45, "Random position, size and rotation jitter per shape."),
            pf("rotation", 0.0, 360.0, 0.0, "Base shape rotation in degrees."),
            ParamSpec { name: "color_a", kind: ParamKind::Color { default: "#f0d9a8" }, doc: "First shape colour." },
            ParamSpec { name: "color_b", kind: ParamKind::Color { default: "#4f8a8b" }, doc: "Second shape colour." },
            pf("variation", 0.0, 1.0, 0.4, "Per-shape colour blend and brightness variation."),
            pi("seed", 0, 1_000_000, 1, "Seed for placement, size, rotation and colour."),
        ],
    },
    NodeSpec {
        id: "shape_ellipse",
        category: NodeCategory::Generator,
        doc: "Shape ellipse: repeating grid of etched ellipse primitives with configurable aspect ratio, rotation, edge softness and an outline band channel. Tiles seamlessly.",
        inputs: &[],
        outputs: &[
            output("out", DataType::Gray, "Filled ellipse mask, 1 inside."),
            output("edge", DataType::Gray, "Outline band inside the ellipse edge."),
        ],
        params: &[
            pi("repeat_x", 1, 16, 3, "Ellipses per row."),
            pi("repeat_y", 1, 16, 3, "Ellipses per column."),
            pf("size", 0.05, 1.0, 0.8, "Ellipse radius as a fraction of the cell."),
            pf("aspect", 0.2, 5.0, 1.0, "Width divided by height."),
            pf("softness", 0.0, 0.5, 0.04, "Edge softness as a fraction of the cell."),
            pf("edge_width", 0.0, 0.5, 0.12, "Outline band width as a fraction of the radius."),
            pf("rotation", 0.0, 360.0, 0.0, "Rotation in degrees inside each cell."),
        ],
    },
    NodeSpec {
        id: "shape_rectangle",
        category: NodeCategory::Generator,
        doc: "Shape rectangle: repeating grid of rounded rectangle primitives with aspect ratio, corner radius, rotation, edge softness and an outline band channel. Tiles seamlessly.",
        inputs: &[],
        outputs: &[
            output("out", DataType::Gray, "Filled rectangle mask, 1 inside."),
            output("edge", DataType::Gray, "Outline band inside the rectangle edge."),
        ],
        params: &[
            pi("repeat_x", 1, 16, 3, "Rectangles per row."),
            pi("repeat_y", 1, 16, 3, "Rectangles per column."),
            pf("size", 0.05, 1.0, 0.8, "Rectangle half-size as a fraction of the cell."),
            pf("aspect", 0.2, 5.0, 1.0, "Width divided by height."),
            pf("corner", 0.0, 0.5, 0.12, "Corner radius as a fraction of the smaller half-size."),
            pf("softness", 0.0, 0.5, 0.04, "Edge softness as a fraction of the cell."),
            pf("edge_width", 0.0, 0.5, 0.12, "Outline band width as a fraction of the radius."),
            pf("rotation", 0.0, 360.0, 0.0, "Rotation in degrees inside each cell."),
        ],
    },
    NodeSpec {
        id: "shape_triangle",
        category: NodeCategory::Generator,
        doc: "Shape triangle: repeating grid of isosceles triangle primitives with apex position, rotation, edge softness and an outline band channel. Tiles seamlessly.",
        inputs: &[],
        outputs: &[
            output("out", DataType::Gray, "Filled triangle mask, 1 inside."),
            output("edge", DataType::Gray, "Outline band inside the triangle edge."),
        ],
        params: &[
            pi("repeat_x", 1, 16, 3, "Triangles per row."),
            pi("repeat_y", 1, 16, 3, "Triangles per column."),
            pf("size", 0.05, 1.0, 0.85, "Triangle radius as a fraction of the cell."),
            pf("apex", 0.0, 1.0, 0.5, "Horizontal apex position between the base corners."),
            pf("softness", 0.0, 0.5, 0.04, "Edge softness as a fraction of the cell."),
            pf("edge_width", 0.0, 0.5, 0.12, "Outline band width as a fraction of the radius."),
            pf("rotation", 0.0, 360.0, 0.0, "Rotation in degrees inside each cell."),
        ],
    },
    NodeSpec {
        id: "shape_trapezoid",
        category: NodeCategory::Generator,
        doc: "Shape trapezoid: repeating grid of trapezoid primitives with configurable top width, rotation, edge softness and an outline band channel. Tiles seamlessly.",
        inputs: &[],
        outputs: &[
            output("out", DataType::Gray, "Filled trapezoid mask, 1 inside."),
            output("edge", DataType::Gray, "Outline band inside the trapezoid edge."),
        ],
        params: &[
            pi("repeat_x", 1, 16, 3, "Trapezoids per row."),
            pi("repeat_y", 1, 16, 3, "Trapezoids per column."),
            pf("size", 0.05, 1.0, 0.85, "Trapezoid half-size as a fraction of the cell."),
            pf("top_width", 0.0, 1.0, 0.45, "Top edge width relative to the bottom edge."),
            pf("softness", 0.0, 0.5, 0.04, "Edge softness as a fraction of the cell."),
            pf("edge_width", 0.0, 0.5, 0.12, "Outline band width as a fraction of the size."),
            pf("rotation", 0.0, 360.0, 0.0, "Rotation in degrees inside each cell."),
        ],
    },
    NodeSpec {
        id: "shape_parallelogram",
        category: NodeCategory::Generator,
        doc: "Shape parallelogram: repeating grid of slanted parallelogram primitives with configurable skew, rotation, edge softness and an outline band channel. Tiles seamlessly.",
        inputs: &[],
        outputs: &[
            output("out", DataType::Gray, "Filled parallelogram mask, 1 inside."),
            output("edge", DataType::Gray, "Outline band inside the parallelogram edge."),
        ],
        params: &[
            pi("repeat_x", 1, 16, 3, "Parallelograms per row."),
            pi("repeat_y", 1, 16, 3, "Parallelograms per column."),
            pf("size", 0.05, 1.0, 0.8, "Parallelogram half-size as a fraction of the cell."),
            pf("skew", 0.0, 0.9, 0.35, "Horizontal slant as a fraction of the height."),
            pf("softness", 0.0, 0.5, 0.04, "Edge softness as a fraction of the cell."),
            pf("edge_width", 0.0, 0.5, 0.12, "Outline band width as a fraction of the size."),
            pf("rotation", 0.0, 360.0, 0.0, "Rotation in degrees inside each cell."),
        ],
    },
    NodeSpec {
        id: "shape_rhombus",
        category: NodeCategory::Generator,
        doc: "Shape rhombus: repeating grid of diamond or rhombus primitives with aspect ratio, rotation, edge softness and an outline band channel. Tiles seamlessly.",
        inputs: &[],
        outputs: &[
            output("out", DataType::Gray, "Filled rhombus mask, 1 inside."),
            output("edge", DataType::Gray, "Outline band inside the rhombus edge."),
        ],
        params: &[
            pi("repeat_x", 1, 16, 3, "Rhombuses per row."),
            pi("repeat_y", 1, 16, 3, "Rhombuses per column."),
            pf("size", 0.05, 1.0, 0.85, "Rhombus half-size as a fraction of the cell."),
            pf("aspect", 0.2, 5.0, 1.0, "Width divided by height."),
            pf("softness", 0.0, 0.5, 0.04, "Edge softness as a fraction of the cell."),
            pf("edge_width", 0.0, 0.5, 0.12, "Outline band width as a fraction of the size."),
            pf("rotation", 0.0, 360.0, 0.0, "Rotation in degrees inside each cell."),
        ],
    },
    NodeSpec {
        id: "shape_star",
        category: NodeCategory::Generator,
        doc: "Shape star: repeating grid of pointed star primitives with configurable point count, inner radius, rotation, edge softness and an outline band channel. Tiles seamlessly.",
        inputs: &[],
        outputs: &[
            output("out", DataType::Gray, "Filled star mask, 1 inside."),
            output("edge", DataType::Gray, "Outline band inside the star edge."),
        ],
        params: &[
            pi("repeat_x", 1, 16, 3, "Stars per row."),
            pi("repeat_y", 1, 16, 3, "Stars per column."),
            pi("points", 3, 16, 5, "Number of star points."),
            pf("size", 0.05, 1.0, 0.85, "Outer star radius as a fraction of the cell."),
            pf("inner", 0.05, 0.95, 0.45, "Inner radius ratio between the points."),
            pf("softness", 0.0, 0.5, 0.04, "Edge softness as a fraction of the cell."),
            pf("edge_width", 0.0, 0.5, 0.12, "Outline band width as a fraction of the radius."),
            pf("rotation", 0.0, 360.0, 0.0, "Rotation in degrees inside each cell."),
        ],
    },
    NodeSpec {
        id: "shape_pie",
        category: NodeCategory::Generator,
        doc: "Shape pie: repeating grid of filled circle sectors with start angle, sweep angle, rotation, edge softness and an outline band channel. Tiles seamlessly.",
        inputs: &[],
        outputs: &[
            output("out", DataType::Gray, "Filled pie sector mask, 1 inside."),
            output("edge", DataType::Gray, "Outline band inside the pie edge."),
        ],
        params: &[
            pi("repeat_x", 1, 16, 3, "Pie sectors per row."),
            pi("repeat_y", 1, 16, 3, "Pie sectors per column."),
            pf("size", 0.05, 1.0, 0.85, "Circle radius as a fraction of the cell."),
            pf("start_angle", 0.0, 360.0, 0.0, "Start angle in degrees."),
            pf("sweep", 1.0, 360.0, 240.0, "Sweep angle in degrees."),
            pf("softness", 0.0, 0.5, 0.04, "Edge softness as a fraction of the cell."),
            pf("edge_width", 0.0, 0.5, 0.12, "Outline band width as a fraction of the radius."),
            pf("rotation", 0.0, 360.0, 0.0, "Rotation in degrees inside each cell."),
        ],
    },
    NodeSpec {
        id: "shape_teardrop",
        category: NodeCategory::Generator,
        doc: "Shape teardrop: repeating grid of teardrop primitives with a round body and a pointed tip, controllable point length, rotation, edge softness and an outline band channel. Tiles seamlessly.",
        inputs: &[],
        outputs: &[
            output("out", DataType::Gray, "Filled teardrop mask, 1 inside."),
            output("edge", DataType::Gray, "Outline band inside the teardrop edge."),
        ],
        params: &[
            pi("repeat_x", 1, 16, 3, "Teardrops per row."),
            pi("repeat_y", 1, 16, 3, "Teardrops per column."),
            pf("size", 0.05, 1.0, 0.8, "Teardrop radius as a fraction of the cell."),
            pf("point_length", 0.0, 1.0, 0.6, "Length of the pointed tip relative to the radius."),
            pf("softness", 0.0, 0.5, 0.04, "Edge softness as a fraction of the cell."),
            pf("edge_width", 0.0, 0.5, 0.12, "Outline band width as a fraction of the radius."),
            pf("rotation", 0.0, 360.0, 0.0, "Rotation in degrees inside each cell."),
        ],
    },
    NodeSpec {
        id: "shape_cross",
        category: NodeCategory::Generator,
        doc: "Shape cross: repeating grid of plus-sign cross primitives with configurable arm thickness and length, rotation, edge softness and an outline band channel. Tiles seamlessly.",
        inputs: &[],
        outputs: &[
            output("out", DataType::Gray, "Filled cross mask, 1 inside."),
            output("edge", DataType::Gray, "Outline band inside the cross edge."),
        ],
        params: &[
            pi("repeat_x", 1, 16, 3, "Crosses per row."),
            pi("repeat_y", 1, 16, 3, "Crosses per column."),
            pf("size", 0.05, 1.0, 0.85, "Cross arm half-length as a fraction of the cell."),
            pf("thickness", 0.05, 0.9, 0.35, "Arm thickness relative to the arm length."),
            pf("softness", 0.0, 0.5, 0.04, "Edge softness as a fraction of the cell."),
            pf("edge_width", 0.0, 0.5, 0.12, "Outline band width as a fraction of the radius."),
            pf("rotation", 0.0, 360.0, 0.0, "Rotation in degrees inside each cell."),
        ],
    },
    NodeSpec {
        id: "shape_petal",
        category: NodeCategory::Generator,
        doc: "Shape petal: repeating grid of lens-shaped petal primitives formed by two circular arcs, with sharpness control, rotation, edge softness and an outline band channel. Tiles seamlessly.",
        inputs: &[],
        outputs: &[
            output("out", DataType::Gray, "Filled petal mask, 1 inside."),
            output("edge", DataType::Gray, "Outline band inside the petal edge."),
        ],
        params: &[
            pi("repeat_x", 1, 16, 3, "Petals per row."),
            pi("repeat_y", 1, 16, 3, "Petals per column."),
            pf("size", 0.05, 1.0, 0.85, "Petal half-length as a fraction of the cell."),
            pf("sharpness", 0.1, 1.0, 0.6, "Petal curvature; larger values make a fuller shape."),
            pf("softness", 0.0, 0.5, 0.04, "Edge softness as a fraction of the cell."),
            pf("edge_width", 0.0, 0.5, 0.12, "Outline band width as a fraction of the radius."),
            pf("rotation", 0.0, 360.0, 0.0, "Rotation in degrees inside each cell."),
        ],
    },
    NodeSpec {
        id: "shape_heart",
        category: NodeCategory::Generator,
        doc: "Shape heart: repeating grid of heart primitives with configurable fullness, rotation, edge softness and an outline band channel. Tiles seamlessly.",
        inputs: &[],
        outputs: &[
            output("out", DataType::Gray, "Filled heart mask, 1 inside."),
            output("edge", DataType::Gray, "Outline band inside the heart edge."),
        ],
        params: &[
            pi("repeat_x", 1, 16, 3, "Hearts per row."),
            pi("repeat_y", 1, 16, 3, "Hearts per column."),
            pf("size", 0.05, 1.0, 0.8, "Heart radius as a fraction of the cell."),
            pf("fullness", 0.2, 1.0, 0.6, "Heart width and lobe fullness."),
            pf("softness", 0.0, 0.5, 0.04, "Edge softness as a fraction of the cell."),
            pf("edge_width", 0.0, 0.5, 0.12, "Outline band width as a fraction of the radius."),
            pf("rotation", 0.0, 360.0, 0.0, "Rotation in degrees inside each cell."),
        ],
    },
    NodeSpec {
        id: "volume_noise",
        category: NodeCategory::Generator,
        doc: "Volumetric noise: seamless 3D fractal value noise sampled on a sliced volume and projected to a grayscale map. Change depth to move the slice through the volume; use several slices for animated or stacked 3D patterns.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Projected 3D noise value.")],
        params: &[
            pi("scale", 1, 32, 4, "Noise cells per tile in 3D."),
            pi("octaves", 1, 6, 3, "Number of 3D noise octaves."),
            pf("depth", 0.0, 1.0, 0.5, "Depth slice through the 3D noise volume."),
            pf("contrast", 0.1, 4.0, 1.3, "Contrast around 0.5."),
            pi("seed", 0, 1_000_000, 1, "Random seed."),
        ],
    },
    NodeSpec {
        id: "volume_sphere",
        category: NodeCategory::Generator,
        doc: "Volumetric primitive: repeats a 3D sphere, torus or cube solid through the volume depth and integrates its density along each pixel's depth ray. Outputs the accumulated density mask and the weighted mean depth, so the solid reads as a 3D shape in the material and viewport.",
        inputs: &[],
        outputs: &[
            output("out", DataType::Gray, "Integrated density along the depth ray."),
            output("depth", DataType::Gray, "Density-weighted mean depth in 0..1."),
        ],
        params: &[
            pe("shape", &["sphere", "torus", "cube"], "sphere", "3D solid primitive."),
            pi("repeat_x", 1, 8, 2, "Solids per row."),
            pi("repeat_y", 1, 8, 2, "Solids per column."),
            pf("radius", 0.05, 0.9, 0.42, "Solid radius as a fraction of the cell."),
            pf("depth_radius", 0.05, 1.0, 0.35, "Solid extent along the depth axis."),
            pf("center_z", 0.0, 1.0, 0.5, "Centre of the solid along the depth axis."),
            pi("steps", 8, 64, 32, "Depth integration steps."),
            pf("density", 0.1, 8.0, 2.0, "Absorption density of the solid."),
            pf("softness", 0.0, 0.5, 0.05, "Edge softness in tile units."),
        ],
    },
    NodeSpec {
        id: "volume_fog",
        category: NodeCategory::Generator,
        doc: "Volumetric fog: integrates a thresholded 3D noise density field along the depth axis with Beer-Lambert absorption and tints the result between two colours. Outputs the fog opacity mask and coloured fog image for volumetric looks in the graph and 3D viewport.",
        inputs: &[input("density", DataType::Gray, true, "Optional density field; when connected it modulates the 3D noise density.")],
        outputs: &[
            output("out", DataType::Gray, "Integrated fog opacity, 0 clear to 1 dense."),
            output("color", DataType::Color, "Coloured fog between the two fog colours."),
        ],
        params: &[
            pi("scale", 1, 16, 3, "Fog noise cells per tile in 3D."),
            pf("threshold", 0.0, 1.0, 0.45, "Noise level where fog starts to form."),
            pf("absorption", 0.1, 16.0, 2.5, "Beer-Lambert absorption strength."),
            pf("depth", 0.0, 1.0, 0.6, "Depth extent of the fog volume along the view ray."),
            pi("steps", 8, 64, 32, "Depth integration steps."),
            ParamSpec { name: "color_a", kind: ParamKind::Color { default: "#cfe3f0" }, doc: "Fog colour near the front." },
            ParamSpec { name: "color_b", kind: ParamKind::Color { default: "#36506b" }, doc: "Fog colour deeper in the volume." },
            pi("seed", 0, 1_000_000, 1, "Seed for the 3D fog noise."),
        ],
    },
];

const MASKS: &[NodeSpec] = &[
    NodeSpec {
        id: "curve_remap",
        category: NodeCategory::Mask,
        doc: "Curve remap mask: remaps an input value through a smooth multi-point curve and optional output range. Use it to shape any gray value into a blend weight or a height input for a normal map.",
        inputs: &[input("in", DataType::Gray, false, "Input value to remap.")],
        outputs: &[output("out", DataType::Gray, "Remapped gray mask.")],
        params: &[
            pt("points", "0,0;0.3,0.12;0.7,0.88;1,1", "Control points as x,y pairs in 0..1 separated by semicolons."),
            pf("out_low", 0.0, 1.0, 0.0, "Output value for curve y = 0."),
            pf("out_high", 0.0, 1.0, 1.0, "Output value for curve y = 1."),
            pb("invert", false, "Invert the result."),
        ],
    },
    NodeSpec {
        id: "histogram_scan",
        category: NodeCategory::Mask,
        doc: "Histogram scan mask: ranks every pixel against the input histogram (the cumulative distribution) and thresholds around a scan position with a contrast window. Makes evenly distributed masks from uneven noise; deterministic and resolution independent.",
        inputs: &[input("in", DataType::Gray, false, "Input value.")],
        outputs: &[output("out", DataType::Gray, "Scanned gray mask.")],
        params: &[
            pf("position", 0.0, 1.0, 0.5, "Scan position in the input histogram (0 dark, 1 bright)."),
            pf("contrast", 0.0, 1.0, 0.3, "Width of the smooth transition window."),
            pb("invert", false, "Invert the result."),
        ],
    },
    NodeSpec {
        id: "distance",
        category: NodeCategory::Mask,
        doc: "Distance mask: measures the wrapped distance from every pixel to the nearest threshold boundary and fades from 1 at the boundary to 0 at the chosen radius. Uses a periodic jump-flooding distance transform so it tiles exactly. Works as a blend weight or a height input for rounded bevel normals.",
        inputs: &[input("in", DataType::Gray, false, "Input mask or value.")],
        outputs: &[
            output("out", DataType::Gray, "Distance falloff mask, 1 at the boundary and 0 at the radius."),
            output("angle", DataType::Gray, "Direction to the nearest boundary encoded 0..1: atan2(vy, vx) / 2pi + 0.5."),
        ],
        params: &[
            pf("threshold", 0.0, 1.0, 0.5, "Threshold that splits the input into inside and outside."),
            pf("radius", 0.01, 0.5, 0.1, "Falloff distance in tile units."),
            pe("mode", &["inside", "outside", "both"], "inside", "Which side of the boundary to fade."),
        ],
    },
    NodeSpec {
        id: "slope",
        category: NodeCategory::Mask,
        doc: "Slope mask: derives a gray mask from the height gradient magnitude using wrapped Sobel slopes measured at the 512 px reference resolution. Bright where the height changes quickly; suitable as a blend weight or normal input.",
        inputs: &[input("in", DataType::Gray, false, "Height field.")],
        outputs: &[output("out", DataType::Gray, "Slope mask, 0 flat, 1 steep.")],
        params: &[
            pf("low", 0.0, 1.0, 0.03, "Slope value where the mask starts to rise."),
            pf("high", 0.0, 1.0, 0.25, "Slope value where the mask reaches 1."),
            pb("invert", false, "Invert the result."),
        ],
    },
    NodeSpec {
        id: "cavity",
        category: NodeCategory::Mask,
        doc: "Cavity mask: compares the height with a wrapped Gaussian blur and returns a mask that is bright in pits and creases and dark on flats and peaks. Good for dirt masks, roughness changes and height inputs for normals.",
        inputs: &[input("in", DataType::Gray, false, "Height field.")],
        outputs: &[output("out", DataType::Gray, "Cavity mask, bright in concave areas.")],
        params: &[
            pf("radius", 0.5, 64.0, 6.0, "Blur radius in pixels at 512 px."),
            pf("intensity", 0.1, 16.0, 3.0, "Mask gain for height differences."),
            pb("invert", false, "Invert the result."),
        ],
    },
    NodeSpec {
        id: "curvature",
        category: NodeCategory::Mask,
        doc: "Curvature mask: computes the wrapped Laplacian of a blurred height field. Modes pick convex edges and peaks, concave valleys or a signed view centred at 0.5. Output is a gray mask usable as a blend weight or normal input.",
        inputs: &[input("in", DataType::Gray, false, "Height field.")],
        outputs: &[output("out", DataType::Gray, "Curvature mask.")],
        params: &[
            pf("radius", 1.0, 64.0, 4.0, "Smoothing blur radius in pixels at 512 px."),
            pf("intensity", 0.1, 16.0, 3.0, "Curvature gain."),
            pe("mode", &["convex", "concave", "both"], "both", "Which curvature sign to output."),
        ],
    },
    NodeSpec {
        id: "edge_wear",
        category: NodeCategory::Mask,
        doc: "Edge wear mask: detects convex edges of a height field with a wrapped Laplacian and wears them down, optionally broken up by a noise input. Outputs a gray wear mask for blending worn colour, roughness or height onto exposed edges.",
        inputs: &[
            input("in", DataType::Gray, false, "Height field."),
            input("noise", DataType::Gray, true, "Optional noise that breaks up the wear; unconnected uses mid-grey."),
        ],
        outputs: &[output("out", DataType::Gray, "Wear mask, bright on worn convex edges.")],
        params: &[
            pf("radius", 1.0, 64.0, 5.0, "Radius in pixels at 512 px."),
            pf("wear", 0.0, 1.0, 0.5, "Wear strength."),
            pf("noise_amount", 0.0, 1.0, 0.35, "How much the noise input removes wear."),
        ],
    },
    NodeSpec {
        id: "position_mask",
        category: NodeCategory::Mask,
        doc: "Position mask: builds a seamless gray mask from the tile coordinates. Axes: x and y (smooth cosine ramp along the axis), radial (wrapped distance from a centre), angle (smooth cosine of the polar angle around the centre, evaluated on a periodic vector field), mirror_x and mirror_y (triangle waves). Always tiles.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Position mask.")],
        params: &[
            pe("axis", &["x", "y", "radial", "angle", "mirror_x", "mirror_y"], "x", "Coordinate axis or pattern."),
            pf("center_x", 0.0, 1.0, 0.5, "Centre U coordinate for radial and angle masks."),
            pf("center_y", 0.0, 1.0, 0.5, "Centre V coordinate for radial and angle masks."),
            pf("scale", 0.25, 8.0, 1.0, "Repeat scale."),
            pf("offset", 0.0, 1.0, 0.0, "Phase offset in cycles."),
            pb("invert", false, "Invert the result."),
        ],
    },
    NodeSpec {
        id: "gradient_mask",
        category: NodeCategory::Mask,
        doc: "Gradient mask: a seamless mask along an integer lattice direction. Profiles are periodic: linear (triangle), sine and smooth (smoothed triangle). The direction is quantised to the tile lattice so the mask wraps exactly.",
        inputs: &[],
        outputs: &[output("out", DataType::Gray, "Gradient mask.")],
        params: &[
            pf("angle", 0.0, 360.0, 0.0, "Direction in degrees."),
            pi("repeat", 1, 16, 1, "Gradient cycles across the tile."),
            pf("offset", 0.0, 1.0, 0.0, "Phase offset in cycles."),
            pe("profile", &["linear", "sine", "smooth"], "smooth", "Gradient profile: triangle, sine or smoothed triangle."),
            pb("invert", false, "Invert the result."),
        ],
    },
];

const FILTERS: &[NodeSpec] = &[
    NodeSpec {
        id: "blur",
        category: NodeCategory::Filter,
        doc: "Gaussian blur with wrap-around sampling. Radius is measured in pixels at 512 px and scales with the render resolution.",
        inputs: &[input("in", DataType::Gray, false, "Image to blur.")],
        outputs: &[output("out", DataType::Gray, "Blurred image.")],
        params: &[pf("radius", 0.1, 128.0, 4.0, "Blur radius in pixels at 512 px.")],
    },
    NodeSpec {
        id: "directional_blur",
        category: NodeCategory::Filter,
        doc: "Directional blur along an angle with wrap-around sampling. Useful for brushed metal and motion streaks.",
        inputs: &[input("in", DataType::Gray, false, "Image to blur.")],
        outputs: &[output("out", DataType::Gray, "Streaked image.")],
        params: &[
            pf("radius", 0.1, 128.0, 8.0, "Half-length of the blur streak in pixels at 512 px."),
            pf("angle", 0.0, 360.0, 0.0, "Streak direction in degrees."),
            pi("samples", 2, 65, 17, "Number of taps along the streak."),
        ],
    },
    NodeSpec {
        id: "sharpen",
        category: NodeCategory::Filter,
        doc: "Unsharp mask: adds a scaled high-pass signal to the input. Wraps at the edges.",
        inputs: &[input("in", DataType::Gray, false, "Image to sharpen.")],
        outputs: &[output("out", DataType::Gray, "Sharpened image.")],
        params: &[
            pf("amount", 0.0, 4.0, 1.0, "Sharpening strength."),
            pf("radius", 0.1, 64.0, 2.0, "Radius of the blur used for the unsharp mask, in pixels at 512 px."),
        ],
    },
    NodeSpec {
        id: "high_pass",
        category: NodeCategory::Filter,
        doc: "High-pass filter: input minus a wrapped Gaussian blur, centred at 0.5. Good for extracting detail or building cavity masks.",
        inputs: &[input("in", DataType::Gray, false, "Image to filter.")],
        outputs: &[output("out", DataType::Gray, "High-pass result centred at 0.5.")],
        params: &[
            pf("radius", 0.1, 128.0, 8.0, "Blur radius in pixels at 512 px."),
            pf("intensity", 0.0, 4.0, 1.0, "Gain of the extracted detail."),
        ],
    },
    NodeSpec {
        id: "emboss",
        category: NodeCategory::Filter,
        doc: "Directional emboss: lights the slopes of the input from an angle using wrapped Sobel derivatives.",
        inputs: &[input("in", DataType::Gray, false, "Height or mask to emboss.")],
        outputs: &[output("out", DataType::Gray, "Lit slope map.")],
        params: &[
            pf("angle", 0.0, 360.0, 315.0, "Light direction in degrees (0 = from the right, 90 = from below)."),
            pf("strength", 0.1, 8.0, 2.0, "Slope gain."),
        ],
    },
    NodeSpec {
        id: "edge_detect",
        category: NodeCategory::Filter,
        doc: "Edge detection with wrapped Sobel gradient magnitude or a Laplacian. Bright where the input changes quickly.",
        inputs: &[input("in", DataType::Gray, false, "Image to inspect.")],
        outputs: &[output("out", DataType::Gray, "Edge strength.")],
        params: &[
            pe("mode", &["sobel", "laplacian"], "sobel", "Edge detector."),
            pf("strength", 0.1, 8.0, 2.0, "Edge gain."),
        ],
    },
    NodeSpec {
        id: "slope_blur",
        category: NodeCategory::Filter,
        doc: "Slope blur: smears pixels along the wrapped slope of the input height, so soft transitions follow ridges and valleys. Direction can follow the slope, the horizontal axis or the vertical axis. Uses wrap-around sampling so the result tiles.",
        inputs: &[input("in", DataType::Gray, false, "Height or mask to blur along its slope.")],
        outputs: &[output("out", DataType::Gray, "Slope-blurred value.")],
        params: &[
            pf("radius", 0.1, 64.0, 8.0, "Streak half-length in pixels at 512 px."),
            pi("samples", 2, 33, 9, "Number of taps along the slope."),
            pe("direction", &["slope", "horizontal", "vertical"], "slope", "Direction to smear along."),
            pf("strength", 0.0, 4.0, 1.0, "Multiplier for the measured slope before normalising."),
        ],
    },
    NodeSpec {
        id: "auto_levels",
        category: NodeCategory::Filter,
        doc: "Auto levels: stretches the input histogram so the chosen low and high percentiles map to 0 and 1, like an automatic levels adjustment. Low and high percentiles ignore outliers, strength blends between the original and normalised result, and invert flips the output. Deterministic and tile-safe.",
        inputs: &[input("in", DataType::Gray, false, "Input grayscale value.")],
        outputs: &[output("out", DataType::Gray, "Auto-levelled value, clamped to 0..1.")],
        params: &[
            pf("low_percentile", 0.0, 50.0, 2.0, "Histogram percentile mapped to black (0)."),
            pf("high_percentile", 50.0, 100.0, 98.0, "Histogram percentile mapped to white (1)."),
            pf("strength", 0.0, 1.0, 1.0, "Blend between the input (0) and the auto-levelled result (1)."),
            pb("invert", false, "Invert the result."),
        ],
    },
    NodeSpec {
        id: "flood_fill_random_grayscale",
        category: NodeCategory::Filter,
        doc: "Flood fill to random grayscale: finds connected regions of pixels above the threshold, wraps at the tile edges, and fills each region with one deterministic random gray value between min and max. Pixels below the threshold stay black.",
        inputs: &[input("in", DataType::Gray, false, "Input mask or grayscale image.")],
        outputs: &[output("out", DataType::Gray, "Random grayscale value per connected region.")],
        params: &[
            pf("threshold", 0.0, 1.0, 0.5, "Pixels at or above this value belong to a region."),
            pi("seed", 0, 1_000_000, 1, "Seed for the per-region random gray values."),
            pf("min", 0.0, 1.0, 0.2, "Lowest gray value assigned to a region."),
            pf("max", 0.0, 1.0, 1.0, "Highest gray value assigned to a region."),
        ],
    },
    NodeSpec {
        id: "value_processor",
        category: NodeCategory::Filter,
        doc: "Value processor: maps the red, green, blue and alpha channels of a colour input through separate editable curves. Each curve is a list of x,y control points in 0..1 separated by semicolons and maps one input channel value to one output channel value. Grayscale inputs are promoted to colour before processing. Outputs a colour image.",
        inputs: &[input("in", DataType::Color, false, "Source colour; grayscale inputs are promoted to colour.")],
        outputs: &[output("out", DataType::Color, "Colour with each channel processed by its curve.")],
        params: &[
            pt("curve_r", "0,0;0.25,0.25;0.5,0.5;0.75,0.75;1,1", "Red channel curve as x,y control points in 0..1 separated by semicolons."),
            pt("curve_g", "0,0;0.25,0.25;0.5,0.5;0.75,0.75;1,1", "Green channel curve as x,y control points in 0..1 separated by semicolons."),
            pt("curve_b", "0,0;0.25,0.25;0.5,0.5;0.75,0.75;1,1", "Blue channel curve as x,y control points in 0..1 separated by semicolons."),
            pt("curve_a", "0,0;0.25,0.25;0.5,0.5;0.75,0.75;1,1", "Alpha channel curve as x,y control points in 0..1 separated by semicolons."),
        ],
    },
    NodeSpec {
        id: "non_uniform_blur",
        category: NodeCategory::Filter,
        doc: "Non-uniform blur: a wrapped disc blur whose radius follows an optional mask, so some areas stay sharp while others blur. Without a mask every pixel uses the full radius. Deterministic disc taps keep the result tileable.",
        inputs: &[
            input("in", DataType::Gray, false, "Image to blur."),
            input("mask", DataType::Gray, true, "Optional blur amount field; 0 keeps the input sharp, 1 uses the full radius."),
        ],
        outputs: &[output("out", DataType::Gray, "Non-uniformly blurred value.")],
        params: &[
            pf("radius", 0.1, 64.0, 6.0, "Maximum blur radius in pixels at 512 px."),
            pi("samples", 4, 64, 16, "Number of disc taps inside the radius."),
            pf("min_radius", 0.0, 1.0, 0.0, "Blur fraction kept where the mask is zero."),
        ],
    },
];

const ADJUSTMENTS: &[NodeSpec] = &[
    NodeSpec {
        id: "levels",
        category: NodeCategory::Adjustment,
        doc: "Remaps input levels with gamma and output range, like a classic levels adjustment.",
        inputs: &[input("in", DataType::Gray, false, "Input value.")],
        outputs: &[output("out", DataType::Gray, "Remapped value.")],
        params: &[
            pf("in_low", 0.0, 1.0, 0.0, "Input black point."),
            pf("in_high", 0.0, 1.0, 1.0, "Input white point."),
            pf("gamma", 0.1, 10.0, 1.0, "Gamma. Values above 1 brighten midtones."),
            pf("out_low", 0.0, 1.0, 0.0, "Output black point."),
            pf("out_high", 0.0, 1.0, 1.0, "Output white point."),
        ],
    },
    NodeSpec {
        id: "brightness_contrast",
        category: NodeCategory::Adjustment,
        doc: "Adjusts brightness and contrast around mid-grey.",
        inputs: &[input("in", DataType::Gray, false, "Input value.")],
        outputs: &[output("out", DataType::Gray, "Adjusted value.")],
        params: &[
            pf("brightness", -1.0, 1.0, 0.0, "Brightness offset."),
            pf("contrast", 0.0, 4.0, 1.0, "Contrast multiplier around 0.5."),
        ],
    },
    NodeSpec {
        id: "invert",
        category: NodeCategory::Adjustment,
        doc: "Inverts grayscale values: output = 1 - input.",
        inputs: &[input("in", DataType::Gray, false, "Input value.")],
        outputs: &[output("out", DataType::Gray, "Inverted value.")],
        params: &[],
    },
    NodeSpec {
        id: "threshold",
        category: NodeCategory::Adjustment,
        doc: "Hard or soft threshold. Inputs above the threshold become 1, below become 0.",
        inputs: &[input("in", DataType::Gray, false, "Input value.")],
        outputs: &[output("out", DataType::Gray, "Thresholded mask.")],
        params: &[
            pf("threshold", 0.0, 1.0, 0.5, "Threshold level."),
            pf("softness", 0.0, 0.5, 0.02, "Half-width of the smooth transition; 0 gives a hard step."),
        ],
    },
    NodeSpec {
        id: "curve",
        category: NodeCategory::Adjustment,
        doc: "Maps input through a smooth curve defined by control points in 0..1. Format: x,y;x,y;...",
        inputs: &[input("in", DataType::Gray, false, "Input value.")],
        outputs: &[output("out", DataType::Gray, "Curve-mapped value.")],
        params: &[
            pt("points", "0,0;0.25,0.2;0.5,0.5;0.75,0.8;1,1", "Control points as x,y pairs separated by semicolons."),
            pf("strength", 0.0, 1.0, 1.0, "Blend between the input (0) and the curve (1)."),
        ],
    },
    NodeSpec {
        id: "gradient_map",
        category: NodeCategory::Adjustment,
        doc: "Maps grayscale luminance to colour through a multi-stop gradient. Stops use position:#rrggbb separated by semicolons; interpolation is linear.",
        inputs: &[input("in", DataType::Gray, false, "Input value.")],
        outputs: &[output("out", DataType::Color, "Mapped colour.")],
        params: &[pt("stops", "0:#000000;1:#ffffff", "Gradient stops as position:#rrggbb pairs separated by semicolons.")],
    },
    NodeSpec {
        id: "posterize",
        category: NodeCategory::Adjustment,
        doc: "Quantises grayscale into a fixed number of evenly spaced steps.",
        inputs: &[input("in", DataType::Gray, false, "Input value.")],
        outputs: &[output("out", DataType::Gray, "Posterised value.")],
        params: &[pi("steps", 2, 64, 6, "Number of output levels.")],
    },
    NodeSpec {
        id: "quantize",
        category: NodeCategory::Adjustment,
        doc: "Quantize: reduces a grayscale value to a chosen number of evenly spaced levels with optional ordered dithering. Use it for stepped masks, pixel-art looks and controlled height bands.",
        inputs: &[input("in", DataType::Gray, false, "Input value.")],
        outputs: &[output("out", DataType::Gray, "Quantized value.")],
        params: &[
            pi("steps", 2, 64, 8, "Number of output levels."),
            pf("dither", 0.0, 1.0, 0.0, "Ordered dither strength in level units; 0 gives clean bands."),
        ],
    },
    NodeSpec {
        id: "custom_function",
        category: NodeCategory::Adjustment,
        doc: "Custom function: evaluates a small arithmetic expression per pixel. Variables: x (input), y (optional second input, default 0.5), u and v (tile coordinates), pi. Operators: + - * / % ^ and parentheses. Functions: sin, cos, tan, abs, sqrt, floor, ceil, frac, clamp(a,b,c), min(a,b), max(a,b), pow(a,b), smoothstep(a,b,c), step(a,b), log, exp. The result is clamped to 0..1.",
        inputs: &[
            input("in", DataType::Gray, false, "Input value bound to x."),
            input("b", DataType::Gray, true, "Optional second value bound to y; unconnected uses 0.5."),
        ],
        outputs: &[output("out", DataType::Gray, "Expression result, clamped to 0..1.")],
        params: &[pt("expression", "clamp(x * 1.15 + 0.1 * sin(x * 12.566), 0, 1)", "Expression using x, y, u, v and pi.")],
    },
    NodeSpec {
        id: "pixel_script",
        category: NodeCategory::Adjustment,
        doc: "Pixel scripting: runs a short script for every pixel with a documented API. Inputs are in_a (required) and in_b (optional), coordinates u/v (0..1), x/y (pixel index), size, math functions and wrapped neighbour sampling sample_a(dx,dy)/sample_b(dx,dy). Supports let, assignment, if/else, while, return and out. Syntax errors are validation errors on parameter 'script'; runtime errors are evaluation errors attached to this node and parameter 'script'. The result is clamped to 0..1. API reference: inputs in_a, in_b; builtins u, v, x, y, size, pi, tau; functions sin cos tan asin acos atan atan2 abs sqrt floor ceil round fract frac log exp sign min max pow step smoothstep clamp mix lerp hypot sample_a sample_b.",
        inputs: &[
            input("in_a", DataType::Gray, false, "Primary grayscale input, available as in_a and sample_a."),
            input("in_b", DataType::Gray, true, "Optional secondary grayscale input, available as in_b and sample_b (0.5 when unconnected)."),
        ],
        outputs: &[output("out", DataType::Gray, "Script result per pixel, clamped to 0..1.")],
        params: &[pt("script", "return in_a * 0.5 + 0.5;", "Per-pixel script source. Use return or assign out. See the node description for the full API.")],
    },
];

const OPERATIONS: &[NodeSpec] = &[
    NodeSpec {
        id: "channel_split",
        category: NodeCategory::Operation,
        doc: "Split a colour image into its R, G, B and A channels as four grayscale outputs. Useful for unpacking packed maps such as ORM (R = AO, G = roughness, B = metallic) into separate material inputs.",
        inputs: &[input("in", DataType::Color, false, "Colour image to split.")],
        outputs: &[
            output("r", DataType::Gray, "Red channel."),
            output("g", DataType::Gray, "Green channel."),
            output("b", DataType::Gray, "Blue channel."),
            output("a", DataType::Gray, "Alpha channel."),
        ],
        params: &[],
    },
    NodeSpec {
        id: "blend",
        category: NodeCategory::Operation,
        doc: "Colour blend of two colour inputs with an optional grayscale mask. Modes: mix, add, multiply, screen, overlay, subtract, difference, min, max, darken, lighten, soft_light, hard_light. Gray inputs are promoted.",
        inputs: &[
            input("a", DataType::Color, false, "Base colour."),
            input("b", DataType::Color, false, "Blend colour."),
            input("mask", DataType::Gray, true, "Optional per-pixel blend amount; unconnected means full strength."),
        ],
        outputs: &[output("out", DataType::Color, "Blended colour.")],
        params: &[
            pe("mode", BLEND_MODES, "mix", "Blend mode."),
            pf("opacity", 0.0, 1.0, 1.0, "Blend strength before the mask."),
        ],
    },
    NodeSpec {
        id: "blend_gray",
        category: NodeCategory::Operation,
        doc: "Grayscale blend with an optional mask, using the same modes as the colour blend. Use it to combine heights, masks and PBR channels.",
        inputs: &[
            input("a", DataType::Gray, false, "Base value."),
            input("b", DataType::Gray, false, "Blend value."),
            input("mask", DataType::Gray, true, "Optional per-pixel blend amount; unconnected means full strength."),
        ],
        outputs: &[output("out", DataType::Gray, "Blended value.")],
        params: &[
            pe("mode", BLEND_MODES, "mix", "Blend mode."),
            pf("opacity", 0.0, 1.0, 1.0, "Blend strength before the mask."),
        ],
    },
    NodeSpec {
        id: "layer_blend",
        category: NodeCategory::Operation,
        doc: "Layer stack blend: combines the six source maps of a base material with the six source maps of one layer using the layer blend modes (normal, add, multiply, overlay, screen, max, min, height), opacity and optional gray mask, with decoded-vector normal mixing and renormalisation. Used by plain-node layer stack flattening so the merged graph matches the live stack byte for byte.",
        inputs: &[
            input("base_color", DataType::Color, false, "Base accumulated base colour."),
            input("base_height", DataType::Gray, false, "Base accumulated height."),
            input("base_normal", DataType::Color, false, "Base accumulated tangent-space normal."),
            input("base_roughness", DataType::Gray, false, "Base accumulated roughness."),
            input("base_metallic", DataType::Gray, false, "Base accumulated metallic."),
            input("base_ao", DataType::Gray, false, "Base accumulated ambient occlusion."),
            input("top_color", DataType::Color, false, "Layer base colour."),
            input("top_height", DataType::Gray, false, "Layer height."),
            input("top_normal", DataType::Color, false, "Layer tangent-space normal."),
            input("top_roughness", DataType::Gray, false, "Layer roughness."),
            input("top_metallic", DataType::Gray, false, "Layer metallic."),
            input("top_ao", DataType::Gray, false, "Layer ambient occlusion."),
            input("mask", DataType::Gray, true, "Optional per-pixel layer mask; unconnected means full strength."),
        ],
        outputs: &[
            output("base_color", DataType::Color, "Blended base colour."),
            output("height", DataType::Gray, "Blended height; in height mode it also drives the per-pixel weight."),
            output("normal", DataType::Color, "Blended and renormalised tangent-space normal."),
            output("roughness", DataType::Gray, "Blended roughness."),
            output("metallic", DataType::Gray, "Blended metallic."),
            output("ao", DataType::Gray, "Blended ambient occlusion."),
        ],
        params: &[
            pe("mode", &["normal", "add", "multiply", "overlay", "screen", "max", "min", "height"], "normal", "Layer blend mode."),
            pf("opacity", 0.0, 1.0, 1.0, "Layer opacity before the mask."),
        ],
    },
    NodeSpec {
        id: "warp",
        category: NodeCategory::Operation,
        doc: "Warp a grayscale image using one or two wrapped displacement maps. Displacement is (map - 0.5) * amount * 2 in tile units. Without warp_y the warp_x map is sampled transposed as the vertical field.",
        inputs: &[
            input("image", DataType::Gray, false, "Image to warp."),
            input("warp_x", DataType::Gray, false, "Horizontal displacement field."),
            input("warp_y", DataType::Gray, true, "Optional vertical displacement field."),
        ],
        outputs: &[output("out", DataType::Gray, "Warped image.")],
        params: &[pf("amount", 0.0, 0.5, 0.05, "Displacement amount in tile units.")],
    },
    NodeSpec {
        id: "warp_color",
        category: NodeCategory::Operation,
        doc: "Colour version of the warp operation. Uses the same wrapped displacement fields as the grayscale warp.",
        inputs: &[
            input("image", DataType::Color, false, "Colour image to warp."),
            input("warp_x", DataType::Gray, false, "Horizontal displacement field."),
            input("warp_y", DataType::Gray, true, "Optional vertical displacement field."),
        ],
        outputs: &[output("out", DataType::Color, "Warped colour.")],
        params: &[pf("amount", 0.0, 0.5, 0.05, "Displacement amount in tile units.")],
    },
    NodeSpec {
        id: "directional_warp",
        category: NodeCategory::Operation,
        doc: "Displaces a grayscale image along one direction by an amount taken from a grayscale field. Wraps at the tile edges.",
        inputs: &[
            input("image", DataType::Gray, false, "Image to warp."),
            input("warp_map", DataType::Gray, false, "Displacement field."),
        ],
        outputs: &[output("out", DataType::Gray, "Warped image.")],
        params: &[
            pf("strength", 0.0, 1.0, 0.1, "Maximum displacement in tile units."),
            pf("angle", 0.0, 360.0, 0.0, "Direction of displacement in degrees."),
        ],
    },
    NodeSpec {
        id: "tile_sampler",
        category: NodeCategory::Operation,
        doc: "Repeats a tileable colour or grayscale image over a grid and optionally rotates, flips, shifts and staggers copies. Offsets move the source tile inside each copy; stagger shifts every other row for brick-like repetition. Every transform is a wrap-preserving symmetry of the tile, so the result stays seamless.",
        inputs: &[input("image", DataType::Color, false, "Tileable colour or grayscale image to repeat.")],
        outputs: &[output("out", DataType::Color, "Tiled and varied colour.")],
        params: &[
            pi("repeat_x", 1, 16, 2, "Copies across."),
            pi("repeat_y", 1, 16, 2, "Copies down."),
            pf("offset_x", 0.0, 1.0, 0.0, "Shared offset of the source tile."),
            pf("offset_y", 0.0, 1.0, 0.0, "Shared offset of the source tile."),
            pf("stagger", 0.0, 1.0, 0.0, "Row offset: shifts every other row by this fraction of one copy."),
            pf("variation", 0.0, 1.0, 0.2, "Per-copy brightness and hue variation."),
            pb("rotate", true, "Allow random 90 degree rotations."),
            pb("flip", true, "Allow random mirroring."),
            pi("seed", 0, 1_000_000, 1, "Seed for per-copy variation."),
        ],
    },
    NodeSpec {
        id: "spline_warp",
        category: NodeCategory::Operation,
        doc: "Spline warp: pulls a grayscale image toward a periodic Catmull-Rom spline path. Pixels near the path move toward it, the pull fades smoothly to zero at the falloff radius, and sampling wraps, so patterns bend along a curve while staying seamless.",
        inputs: &[input("image", DataType::Gray, false, "Image to warp.")],
        outputs: &[output("out", DataType::Gray, "Image warped along the path.")],
        params: &[
            pt("path", "0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42", "Warp path control points as x,y pairs separated by semicolons (at least two points)."),
            pf("strength", 0.0, 0.5, 0.12, "Maximum displacement toward the path in tile units."),
            pf("radius", 0.02, 0.5, 0.2, "Distance from the path where the pull fades to zero."),
            pi("samples", 8, 256, 96, "Polyline samples used to approximate the path."),
        ],
    },
    NodeSpec {
        id: "transform",
        category: NodeCategory::Operation,
        doc: "Colour image transform with wrapped sampling: scale, rotate and offset. Because sampling wraps in both axes, any transform of a seamless image stays seamless.",
        inputs: &[input("image", DataType::Color, false, "Colour image.")],
        outputs: &[output("out", DataType::Color, "Transformed colour.")],
        params: &[
            pf("scale_x", 0.1, 8.0, 1.0, "Horizontal scale."),
            pf("scale_y", 0.1, 8.0, 1.0, "Vertical scale."),
            pf("offset_x", 0.0, 1.0, 0.0, "Horizontal offset in tile units."),
            pf("offset_y", 0.0, 1.0, 0.0, "Vertical offset in tile units."),
            pf("angle", -180.0, 180.0, 0.0, "Rotation in degrees."),
        ],
    },
    NodeSpec {
        id: "fx_map",
        category: NodeCategory::Operation,
        doc: "FX-Map-style iterator: repeatedly transforms the input (scale, rotate around the centre, translate), samples it periodically and combines the iterations. Modes: average, max, sum or last. Outputs the combined colour and an average coverage mask.",
        inputs: &[input("in", DataType::Color, false, "Input colour or grayscale image to iterate.")],
        outputs: &[
            output("out", DataType::Color, "Combined colour of the iterated transforms."),
            output("mask", DataType::Gray, "Average coverage of the transformed copies."),
        ],
        params: &[
            pi("iterations", 2, 8, 4, "Number of transformed copies (iterations)."),
            pf("scale", 0.1, 1.0, 0.75, "Scale factor of each successive iteration."),
            pf("rotation", -360.0, 360.0, 35.0, "Rotation in degrees of each successive iteration."),
            pf("offset_x", -0.5, 0.5, 0.08, "Horizontal offset of each successive iteration in tile units."),
            pf("offset_y", -0.5, 0.5, 0.04, "Vertical offset of each successive iteration in tile units."),
            pe("mode", &["average", "max", "sum", "last"], "average", "How iteration colours are combined."),
        ],
    },
    NodeSpec {
        id: "graph_input",
        category: NodeCategory::Operation,
        doc: "Graph iterator input: inside a graph_iterate subgraph, outputs the previous iteration result as colour and luminance. Outside an embedded iterated graph it returns a neutral mid-grey value. This node has no parameters.",
        inputs: &[],
        outputs: &[
            output("color", DataType::Color, "Previous iteration result as colour."),
            output("gray", DataType::Gray, "Previous iteration result as luminance."),
        ],
        params: &[],
    },
];

const COLOR_NODES: &[NodeSpec] = &[
    NodeSpec {
        id: "hsv",
        category: NodeCategory::Color,
        doc: "Shifts hue and scales saturation and value in HSV space. Gray inputs are promoted to colour.",
        inputs: &[input("in", DataType::Color, false, "Input colour.")],
        outputs: &[output("out", DataType::Color, "Adjusted colour.")],
        params: &[
            pf("hue", -180.0, 180.0, 0.0, "Hue rotation in degrees."),
            pf("saturation", 0.0, 3.0, 1.0, "Saturation multiplier."),
            pf("value", 0.0, 3.0, 1.0, "Value multiplier."),
        ],
    },
    NodeSpec {
        id: "color_ramp",
        category: NodeCategory::Color,
        doc: "Maps grayscale to colour through a multi-stop gradient with linear, smooth or stepped interpolation.",
        inputs: &[input("in", DataType::Gray, false, "Input value.")],
        outputs: &[output("out", DataType::Color, "Ramped colour.")],
        params: &[
            pt("stops", "0:#000000;1:#ffffff", "Gradient stops as position:#rrggbb pairs separated by semicolons."),
            pe("mode", &["linear", "smooth", "step"], "smooth", "Interpolation between stops."),
        ],
    },
];

const POST: &[NodeSpec] = &[
    NodeSpec {
        id: "post_levels",
        category: NodeCategory::Post,
        doc: "Finishing levels with gamma and contrast around mid-grey. Maps an input range to an output range, then applies gamma and contrast. Per-pixel, so it keeps tiling unchanged.",
        inputs: &[input("in", DataType::Gray, false, "Input value.")],
        outputs: &[output("out", DataType::Gray, "Finished value.")],
        params: &[
            pf("in_low", 0.0, 1.0, 0.0, "Input black point."),
            pf("in_high", 0.0, 1.0, 1.0, "Input white point."),
            pf("gamma", 0.1, 4.0, 1.0, "Gamma applied to the normalised value."),
            pf("contrast", 0.0, 4.0, 1.0, "Contrast multiplier around 0.5."),
            pf("out_low", 0.0, 1.0, 0.0, "Output black level."),
            pf("out_high", 0.0, 1.0, 1.0, "Output white level."),
        ],
    },
    NodeSpec {
        id: "box_blur",
        category: NodeCategory::Post,
        doc: "Separable box blur with wrapping coordinates. The radius is rounded to whole pixels at the render resolution, so the result tiles seamlessly.",
        inputs: &[input("in", DataType::Gray, false, "Input value.")],
        outputs: &[output("out", DataType::Gray, "Box-blurred value.")],
        params: &[pf("radius", 0.5, 64.0, 4.0, "Box radius in pixels at 512 px.")],
    },
    NodeSpec {
        id: "finish_sharpen",
        category: NodeCategory::Post,
        doc: "Finishing unsharp mask with an optional threshold. Sharpens detail against a wrapped Gaussian blur and ignores differences smaller than the threshold.",
        inputs: &[input("in", DataType::Gray, false, "Input value.")],
        outputs: &[output("out", DataType::Gray, "Sharpened value.")],
        params: &[
            pf("amount", 0.0, 4.0, 1.5, "Sharpening strength."),
            pf("radius", 0.1, 32.0, 2.0, "Blur radius in pixels at 512 px."),
            pf("threshold", 0.0, 0.5, 0.0, "Minimum detail difference to sharpen."),
        ],
    },
    NodeSpec {
        id: "normal_from_height",
        category: NodeCategory::Post,
        doc: "Builds a tangent-space normal map from height in the OpenGL convention (+Y up). An optional detail height can be mixed in before the wrapped Sobel slope is taken.",
        inputs: &[
            input("height", DataType::Gray, false, "Base height field."),
            input("detail", DataType::Gray, true, "Optional detail height mixed into the base height."),
        ],
        outputs: &[output("normal", DataType::Color, "Tangent-space normal map in RGB 0..1.")],
        params: &[
            pf("strength", 0.1, 16.0, 3.0, "Normal strength from height slope."),
            pf("detail_blend", 0.0, 1.0, 0.0, "Mix amount of the optional detail height."),
        ],
    },
    NodeSpec {
        id: "ao_from_height",
        category: NodeCategory::Post,
        doc: "Finishing ambient occlusion from height: concave areas where a wrapped blur is higher than the height are darkened. Wrapping blur keeps the AO tileable.",
        inputs: &[input("height", DataType::Gray, false, "Height field.")],
        outputs: &[output("out", DataType::Gray, "Ambient occlusion, 1 = open, darker = occluded.")],
        params: &[
            pf("radius", 1.0, 128.0, 8.0, "Blur radius in pixels at 512 px."),
            pf("intensity", 0.1, 16.0, 3.0, "Darkening strength in concave areas."),
        ],
    },
    NodeSpec {
        id: "color_grade",
        category: NodeCategory::Post,
        doc: "Colour grading for colour inputs: temperature (warm/cool), tint (green/magenta), contrast, saturation, lift and gain. Per-pixel, so tiling is preserved.",
        inputs: &[input("in", DataType::Color, false, "Input colour.")],
        outputs: &[output("out", DataType::Color, "Graded colour.")],
        params: &[
            pf("temperature", -1.0, 1.0, 0.0, "Negative cools, positive warms."),
            pf("tint", -1.0, 1.0, 0.0, "Negative shifts magenta, positive shifts green."),
            pf("saturation", 0.0, 2.0, 1.0, "Saturation multiplier around luma."),
            pf("contrast", 0.0, 2.0, 1.0, "Contrast multiplier around 0.5."),
            pf("lift", -0.5, 0.5, 0.0, "Additive offset after saturation."),
            pf("gain", 0.2, 3.0, 1.0, "Multiplicative gain."),
        ],
    },
    NodeSpec {
        id: "tonemap",
        category: NodeCategory::Post,
        doc: "Tonemaps a colour input after exposure, with Reinhard, ACES or filmic curves and an optional saturation pass. Useful as the last step of a finishing chain.",
        inputs: &[input("in", DataType::Color, false, "Input colour.")],
        outputs: &[output("out", DataType::Color, "Tonemapped colour.")],
        params: &[
            pf("exposure", -4.0, 4.0, 0.0, "Exposure in stops (multiplies by 2^exposure)."),
            pe("mode", &["reinhard", "aces", "filmic"], "aces", "Tone curve."),
            pf("saturation", 0.0, 2.0, 1.0, "Saturation multiplier after tonemapping."),
        ],
    },
    NodeSpec {
        id: "map_splitter",
        category: NodeCategory::Post,
        doc: "Final map splitter: takes base colour, height and optional roughness, metallic and AO channels and outputs the complete consistent map set (basecolor, height, normal, roughness, metallic, ao, orm) in canonical export order. The normal is generated from height with wrapped Sobel slopes; ORM packs R = AO, G = roughness, B = metallic.",
        inputs: &[
            input("base_color", DataType::Color, false, "Base colour (sRGB)."),
            input("height", DataType::Gray, false, "Height field."),
            input("roughness", DataType::Gray, true, "Optional roughness; defaults to 0.5."),
            input("metallic", DataType::Gray, true, "Optional metallic; defaults to 0."),
            input("ao", DataType::Gray, true, "Optional ambient occlusion; defaults to 1."),
        ],
        outputs: &[
            output("basecolor", DataType::Color, "Base colour."),
            output("height", DataType::Gray, "Height."),
            output("normal", DataType::Color, "Tangent-space normal (OpenGL convention)."),
            output("roughness", DataType::Gray, "Roughness."),
            output("metallic", DataType::Gray, "Metallic."),
            output("ao", DataType::Gray, "Ambient occlusion."),
            output("orm", DataType::Color, "Packed map: R = AO, G = roughness, B = metallic."),
        ],
        params: &[pf("normal_strength", 0.1, 16.0, 4.0, "Strength used for the generated normal map.")],
    },
];

const PBR: &[NodeSpec] = &[
    NodeSpec {
        id: "pbr_base_color",
        category: NodeCategory::Pbr,
        doc: "Output marker for a base colour map in a graph that does not use a material node. Prefer the material node, which gathers the full set.",
        inputs: &[input("in", DataType::Color, false, "Final base colour.")],
        outputs: &[],
        params: &[],
    },
    NodeSpec {
        id: "pbr_height",
        category: NodeCategory::Pbr,
        doc: "Output marker for the height map in a graph without a material node.",
        inputs: &[input("in", DataType::Gray, false, "Final height.")],
        outputs: &[],
        params: &[],
    },
    NodeSpec {
        id: "pbr_normal",
        category: NodeCategory::Pbr,
        doc: "Builds a tangent-space normal map from a height map. Output uses the OpenGL convention (green points up, +Y). Export flips green for DirectX.",
        inputs: &[input("height", DataType::Gray, false, "Height field.")],
        outputs: &[output("normal", DataType::Color, "Tangent-space normal map encoded in RGB 0..1.")],
        params: &[pf("strength", 0.1, 16.0, 3.0, "Normal strength from height slope.")],
    },
    NodeSpec {
        id: "pbr_roughness",
        category: NodeCategory::Pbr,
        doc: "Output marker for the roughness map in a graph without a material node.",
        inputs: &[input("in", DataType::Gray, false, "Final roughness.")],
        outputs: &[],
        params: &[],
    },
    NodeSpec {
        id: "pbr_metallic",
        category: NodeCategory::Pbr,
        doc: "Output marker for the metallic map in a graph without a material node.",
        inputs: &[input("in", DataType::Gray, false, "Final metallic mask.")],
        outputs: &[],
        params: &[],
    },
    NodeSpec {
        id: "pbr_ao",
        category: NodeCategory::Pbr,
        doc: "Output marker for the ambient occlusion map in a graph without a material node.",
        inputs: &[input("in", DataType::Gray, false, "Final ambient occlusion.")],
        outputs: &[],
        params: &[],
    },
    NodeSpec {
        id: "ambient_occlusion",
        category: NodeCategory::Pbr,
        doc: "Derives ambient occlusion from a height field: concave areas where a wrapped blur is higher than the height are darkened. A cheap, effective cavity AO.",
        inputs: &[input("height", DataType::Gray, false, "Height field.")],
        outputs: &[output("out", DataType::Gray, "Ambient occlusion, 1 = open, darker = occluded.")],
        params: &[
            pf("radius", 1.0, 128.0, 8.0, "Blur radius in pixels at 512 px."),
            pf("intensity", 0.1, 16.0, 3.0, "Darkening strength in concave areas."),
        ],
    },
    NodeSpec {
        id: "normal_to_height",
        category: NodeCategory::Pbr,
        doc: "Reconstructs a periodic height field from a tangent-space normal map (OpenGL convention) by solving the periodic Poisson equation with Jacobi integration. Strength scales the reconstructed relief around mid-grey.",
        inputs: &[input("normal", DataType::Color, false, "Tangent-space normal map encoded in RGB 0..1 (OpenGL convention).")],
        outputs: &[output("out", DataType::Gray, "Reconstructed height field normalised to 0..1.")],
        params: &[
            pf("strength", 0.1, 8.0, 1.0, "Relief contrast multiplier around 0.5."),
            pi("iterations", 1, 256, 64, "Number of periodic Jacobi integration iterations."),
        ],
    },
    NodeSpec {
        id: "thickness",
        category: NodeCategory::Pbr,
        doc: "Thickness map from height: inverts height, takes the minimum over a periodic radial neighbourhood and scales by depth, so high peaks read thin and cavities read thick.",
        inputs: &[input("height", DataType::Gray, false, "Height field.")],
        outputs: &[output("out", DataType::Gray, "Thickness map, thin at peaks and thick in cavities.")],
        params: &[
            pi("radius", 1, 128, 16, "Neighbourhood radius in pixels at 512 px."),
            pf("depth", 0.1, 8.0, 1.0, "Thickness contrast multiplier."),
        ],
    },
    NodeSpec {
        id: "bent_normals",
        category: NodeCategory::Pbr,
        doc: "Bent normal map from height: builds a normal from height, blurs it periodically and bends normals in cavities toward world up. Output is RGB 0.5+0.5*n in the OpenGL convention.",
        inputs: &[input("height", DataType::Gray, false, "Height field.")],
        outputs: &[output("out", DataType::Color, "Bent tangent-space normal map encoded in RGB 0..1.")],
        params: &[
            pf("strength", 0.1, 16.0, 4.0, "Normal strength from height slope."),
            pi("blur", 1, 64, 8, "Normal blur radius in pixels at 512 px."),
        ],
    },
    NodeSpec {
        id: "channel",
        category: NodeCategory::Pbr,
        doc: "Channel output: writes its input into a named material channel (base colour, roughness, metallic, height or normal). Use several Channel nodes to build a multi-channel graph without a material node. An explicit material node still supplies channels that no Channel node overrides. Missing normal is generated from the final height.",
        inputs: &[input("in", DataType::Color, false, "Value written into the selected channel. Gray inputs are promoted.")],
        outputs: &[],
        params: &[pe("channel", &["basecolor", "roughness", "metallic", "height", "normal"], "basecolor", "Target material channel.")],
    },
    NodeSpec {
        id: "material",
        category: NodeCategory::Pbr,
        doc: "Master PBR output. Gathers base colour, height, roughness, metallic and ambient occlusion; if normal is left unconnected it is generated from height. Also packs ORM: R = AO, G = roughness, B = metallic. When present it is the map set used for export.",
        inputs: &[
            input("base_color", DataType::Color, false, "Base colour (sRGB)."),
            input("height", DataType::Gray, false, "Height field."),
            input("normal", DataType::Color, true, "Optional tangent-space normal (OpenGL convention). Generated from height when omitted."),
            input("roughness", DataType::Gray, false, "Roughness 0..1."),
            input("metallic", DataType::Gray, false, "Metallic 0..1."),
            input("ao", DataType::Gray, false, "Ambient occlusion 0..1."),
        ],
        outputs: &[
            output("base_color", DataType::Color, "Base colour."),
            output("height", DataType::Gray, "Height."),
            output("normal", DataType::Color, "Tangent-space normal (OpenGL convention)."),
            output("roughness", DataType::Gray, "Roughness."),
            output("metallic", DataType::Gray, "Metallic."),
            output("ao", DataType::Gray, "Ambient occlusion."),
            output("packed_orm", DataType::Color, "Packed map: R = AO, G = roughness, B = metallic."),
        ],
        params: &[pf("normal_strength", 0.1, 16.0, 4.0, "Strength used when the normal is generated from height.")],
    },
    NodeSpec {
        id: "baked_material",
        category: NodeCategory::Pbr,
        doc: "Flattened material. Carries a complete layer stack that was baked into one node by layer stack flattening: base material, every active layer with its mask, opacity and blend mode, and the nodes that feed them. It outputs the same seven maps as a material node and renders byte-identical maps to the live stack. An empty stack renders a neutral grey material.",
        inputs: &[],
        outputs: &[
            output("base_color", DataType::Color, "Base colour of the baked stack."),
            output("height", DataType::Gray, "Height of the baked stack."),
            output("normal", DataType::Color, "Tangent-space normal (OpenGL convention) of the baked stack."),
            output("roughness", DataType::Gray, "Roughness of the baked stack."),
            output("metallic", DataType::Gray, "Metallic of the baked stack."),
            output("ao", DataType::Gray, "Ambient occlusion of the baked stack."),
            output("packed_orm", DataType::Color, "Packed map: R = AO, G = roughness, B = metallic."),
        ],
        params: &[pt("stack", "", "Serialized .glaze project that holds the baked layer stack; written by layer stack flattening.")],
    },
    NodeSpec {
        id: "mesh_ao",
        category: NodeCategory::Pbr,
        doc: "Mesh ambient occlusion: in mesh mode imports a Wavefront OBJ file, builds a bounding volume hierarchy over its triangles and bakes ambient occlusion with deterministic hemisphere ray tests on the real 3D mesh, rasterised into a UV-space AO map. Sample count, distance and bias are configurable. In height_field mode (the fast path) builds a tile-wrapped height-field mesh from the height input and bakes horizon ambient occlusion. Crevices darken and open areas stay bright. Relative mesh paths resolve from the current working directory; FBX is not supported (OBJ only).",
        inputs: &[input("height", DataType::Gray, true, "Height field used as mesh displacement in height_field mode; optional and ignored in mesh mode, where the OBJ supplies the geometry.")],
        outputs: &[output("out", DataType::Gray, "Baked ambient occlusion in UV space, 1 = open, darker = occluded.")],
        params: &[
            pe("mode", &["height_field", "mesh"], "height_field", "Bake source: height_field is the fast tile-wrapped height-field horizon path; mesh imports an OBJ and ray-traces its real 3D geometry with a BVH."),
            pt("mesh_path", "", "Path to a Wavefront OBJ file (used when mode = mesh). Relative paths resolve from the current working directory."),
            pf("radius", 1.0, 64.0, 12.0, "Horizon search radius in pixels at 512 px (height_field mode)."),
            pf("strength", 0.1, 4.0, 1.0, "Darkening strength (height_field mode)."),
            pf("depth", 0.1, 8.0, 1.5, "Mesh height scale relative to the search radius (height_field mode)."),
            pi("samples", 4, 256, 12, "Horizon march directions (height_field mode, clamped to 32) or hemisphere ray samples per vertex (mesh mode, 4..=256)."),
            pi("steps", 2, 16, 8, "Samples along each march direction (height_field mode)."),
            pf("distance", 0.01, 100.0, 0.5, "Maximum ray distance in mesh units (mesh mode)."),
            pf("bias", 0.0, 1.0, 0.001, "Ray start offset in mesh units to avoid self-occlusion (mesh mode)."),
        ],
    },
];

/// True for node types that act as a material output (`material` and `baked_material`).
pub fn is_material_node_type(node_type: &str) -> bool {
    node_type == "material" || node_type == "baked_material"
}

/// All node families in documentation order.
pub fn node_groups() -> [&'static [NodeSpec]; 8] {
    [
        GENERATORS,
        MASKS,
        FILTERS,
        ADJUSTMENTS,
        OPERATIONS,
        COLOR_NODES,
        POST,
        PBR,
    ]
}

/// All node specs in documentation order.
pub fn node_specs() -> Vec<&'static NodeSpec> {
    node_groups().iter().flat_map(|g| g.iter()).collect()
}

/// Look up a node specification by its stable identifier.
pub fn node_spec(id: &str) -> Option<&'static NodeSpec> {
    node_groups()
        .iter()
        .flat_map(|g| g.iter())
        .find(|s| s.id == id)
}

/// Number of node types in the library.
pub fn node_count() -> usize {
    node_specs().len()
}

/// Runtime parameter value after validation.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Float(f32),
    Int(i64),
    Bool(bool),
    Color([f32; 3]),
    Enum(String),
    Text(String),
}

impl Value {
    pub fn to_json(&self) -> Json {
        match self {
            Value::Float(v) => Json::from(*v as f64),
            Value::Int(v) => Json::from(*v),
            Value::Bool(v) => Json::from(*v),
            Value::Color(c) => Json::from(crate::color::to_hex(*c)),
            Value::Enum(s) | Value::Text(s) => Json::from(s.clone()),
        }
    }
}

/// Validated parameter map for one node instance.
#[derive(Debug, Clone, PartialEq)]
pub struct Params {
    values: BTreeMap<String, Value>,
}

impl Params {
    /// Validate raw JSON parameters against a spec and fill in defaults.
    pub fn compile(spec: &NodeSpec, node_id: &str, raw: &BTreeMap<String, Json>) -> Result<Self> {
        let subject = format!("node '{node_id}' ({})", spec.id);
        for key in raw.keys() {
            if spec.param(key).is_none() {
                let valid = spec
                    .params
                    .iter()
                    .map(|p| p.name)
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(GlazeError::validation(format!(
                    "unknown parameter '{key}'. Valid parameters: {}",
                    if valid.is_empty() { "(none)" } else { &valid }
                ))
                .with_subject(subject));
            }
        }
        let mut values = BTreeMap::new();
        for p in spec.params {
            let json = raw.get(p.name);
            let value = match (&p.kind, json) {
                (ParamKind::Float { default, .. }, None) => Value::Float(*default),
                (ParamKind::Float { min, max, .. }, Some(Json::Number(n))) => {
                    let v = n.as_f64().unwrap_or(f64::NAN) as f32;
                    if !v.is_finite() || v < *min - 1e-6 || v > *max + 1e-6 {
                        return Err(GlazeError::validation(format!(
                            "parameter '{}' = {v} is outside the allowed range {min}..={max}",
                            p.name
                        ))
                        .with_subject(subject));
                    }
                    Value::Float(v.clamp(*min, *max))
                }
                (ParamKind::Float { .. }, Some(_)) => {
                    return Err(GlazeError::validation(format!(
                        "parameter '{}' must be a number",
                        p.name
                    ))
                    .with_subject(subject))
                }
                (ParamKind::Int { default, .. }, None) => Value::Int(*default),
                (ParamKind::Int { min, max, .. }, Some(Json::Number(n))) => {
                    let Some(v) = n.as_i64() else {
                        return Err(GlazeError::validation(format!(
                            "parameter '{}' must be an integer, got {n}",
                            p.name
                        ))
                        .with_subject(subject));
                    };
                    if v < *min || v > *max {
                        return Err(GlazeError::validation(format!(
                            "parameter '{}' = {v} is outside the allowed range {min}..={max}",
                            p.name
                        ))
                        .with_subject(subject));
                    }
                    Value::Int(v)
                }
                (ParamKind::Int { .. }, Some(_)) => {
                    return Err(GlazeError::validation(format!(
                        "parameter '{}' must be an integer",
                        p.name
                    ))
                    .with_subject(subject))
                }
                (ParamKind::Bool { default }, None) => Value::Bool(*default),
                (ParamKind::Bool { .. }, Some(Json::Bool(b))) => Value::Bool(*b),
                (ParamKind::Bool { .. }, Some(_)) => {
                    return Err(GlazeError::validation(format!(
                        "parameter '{}' must be true or false",
                        p.name
                    ))
                    .with_subject(subject))
                }
                (ParamKind::Color { default }, None) => {
                    let c = parse_hex(default).map_err(|e| e.with_subject(subject.clone()))?;
                    Value::Color(c)
                }
                (ParamKind::Color { .. }, Some(Json::String(s))) => match parse_hex(s) {
                    Ok(c) => Value::Color(c),
                    Err(e) => {
                        return Err(GlazeError::validation(format!(
                            "parameter '{}': {}",
                            p.name, e.message
                        ))
                        .with_subject(subject))
                    }
                },
                (ParamKind::Color { .. }, Some(_)) => {
                    return Err(GlazeError::validation(format!(
                        "parameter '{}' must be a hex colour string like \"#b5532c\"",
                        p.name
                    ))
                    .with_subject(subject))
                }
                (ParamKind::Enum { default, .. }, None) => Value::Enum(default.to_string()),
                (ParamKind::Enum { variants, .. }, Some(Json::String(s))) => {
                    if !variants.contains(&s.as_str()) {
                        return Err(GlazeError::validation(format!(
                            "parameter '{}' = '{s}' is not valid. Allowed values: {}",
                            p.name,
                            variants.join(", ")
                        ))
                        .with_subject(subject));
                    }
                    Value::Enum(s.clone())
                }
                (ParamKind::Enum { .. }, Some(_)) => {
                    return Err(GlazeError::validation(format!(
                        "parameter '{}' must be a string",
                        p.name
                    ))
                    .with_subject(subject))
                }
                (ParamKind::Text { default }, None) => Value::Text(default.to_string()),
                (ParamKind::Text { .. }, Some(Json::String(s))) => {
                    validate_text_param(spec.id, p, s)
                        .map_err(|m| GlazeError::validation(m).with_subject(subject.clone()))?;
                    Value::Text(s.clone())
                }
                (ParamKind::Text { .. }, Some(_)) => {
                    return Err(GlazeError::validation(format!(
                        "parameter '{}' must be a string",
                        p.name
                    ))
                    .with_subject(subject))
                }
            };
            if matches!(p.kind, ParamKind::Text { .. } | ParamKind::Enum { .. }) {
                variants_used(p);
            }
            values.insert(p.name.to_string(), value);
        }
        Ok(Self { values })
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.values.get(name)
    }

    /// Stable text form of every compiled parameter, in declaration order. Used
    /// for incremental evaluation cache keys and change detection.
    pub fn fingerprint(&self, spec: &NodeSpec) -> String {
        let mut out = String::new();
        for param in spec.params {
            out.push_str(param.name);
            out.push('=');
            match &param.kind {
                ParamKind::Float { .. } => out.push_str(&format!("{:.9};", self.float(param.name))),
                ParamKind::Int { .. } => out.push_str(&format!("{};", self.int(param.name))),
                ParamKind::Bool { .. } => out.push_str(&format!("{};", self.bool(param.name))),
                ParamKind::Color { .. } => {
                    let c = self.color(param.name);
                    out.push_str(&format!("{:.6},{:.6},{:.6};", c[0], c[1], c[2]));
                }
                ParamKind::Enum { .. } | ParamKind::Text { .. } => {
                    out.push_str(self.text(param.name));
                    out.push(';');
                }
            }
        }
        out
    }

    pub fn float(&self, name: &str) -> f32 {
        match self.values.get(name) {
            Some(Value::Float(v)) => *v,
            _ => panic!("missing float parameter '{name}'"),
        }
    }

    pub fn int(&self, name: &str) -> i64 {
        match self.values.get(name) {
            Some(Value::Int(v)) => *v,
            _ => panic!("missing int parameter '{name}'"),
        }
    }

    pub fn bool(&self, name: &str) -> bool {
        match self.values.get(name) {
            Some(Value::Bool(v)) => *v,
            _ => panic!("missing bool parameter '{name}'"),
        }
    }

    pub fn color(&self, name: &str) -> [f32; 3] {
        match self.values.get(name) {
            Some(Value::Color(c)) => *c,
            _ => panic!("missing color parameter '{name}'"),
        }
    }

    pub fn text(&self, name: &str) -> &str {
        match self.values.get(name) {
            Some(Value::Text(s)) | Some(Value::Enum(s)) => s,
            _ => panic!("missing text parameter '{name}'"),
        }
    }

    /// Validated gradient stops for a text parameter.
    pub fn stops(&self, name: &str) -> Vec<crate::color::Stop> {
        parse_stops(self.text(name)).expect("stops were validated during compilation")
    }

    /// Validated curve points for a text parameter.
    pub fn curve(&self, name: &str) -> Vec<[f32; 2]> {
        parse_curve(self.text(name)).expect("curve was validated during compilation")
    }
}

fn variants_used(_p: &ParamSpec) {}

/// Kind of editable control-point parameter shared by validation and the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurveParamKind {
    /// Strict monotone x/y curve (at least two points).
    Curve,
    /// Periodic spline/path point list (strict monotone x/y, at least two points).
    Path,
    /// One x,y Bezier handle.
    BezierHandle,
}

/// Control-point parameter metadata for a built-in node type and parameter name.
pub fn curve_param_kind(node_type: &str, param: &str) -> Option<CurveParamKind> {
    Some(match (node_type, param) {
        ("curve_gradient", "curve")
        | ("curve_remap", "points")
        | ("curve", "points")
        | ("value_processor", "curve_r" | "curve_g" | "curve_b" | "curve_a") => {
            CurveParamKind::Curve
        }
        ("spline", "points")
        | ("shape_path", "path")
        | ("curve_spline", "points")
        | ("path_gradient", "points")
        | ("path_scatter", "points")
        | ("spline_warp", "path") => CurveParamKind::Path,
        ("bezier_curve", "p0" | "p1" | "p2" | "p3") => CurveParamKind::BezierHandle,
        _ => return None,
    })
}

/// All control-point parameters of a built-in node type, in declaration order.
pub fn node_curve_params(node_type: &str) -> Vec<(&'static str, CurveParamKind)> {
    let names: &[&'static str] = match node_type {
        "curve_gradient" => &["curve"],
        "curve_remap" | "curve" => &["points"],
        "value_processor" => &["curve_r", "curve_g", "curve_b", "curve_a"],
        "spline" | "curve_spline" | "path_gradient" | "path_scatter" => &["points"],
        "shape_path" | "spline_warp" => &["path"],
        "bezier_curve" => &["p0", "p1", "p2", "p3"],
        _ => &[],
    };
    names
        .iter()
        .filter_map(|n| curve_param_kind(node_type, n).map(|k| (*n, k)))
        .collect()
}

fn validate_text_param(
    node_type: &str,
    p: &ParamSpec,
    s: &str,
) -> std::result::Result<(), String> {
    if p.name == "stack" {
        // Baked layer stacks hold a complete embedded .glaze project.
        if s.len() > 4_000_000 {
            return Err("parameter 'stack' is too long (limit 4000000 characters)".to_string());
        }
        if !s.trim().is_empty() {
            let inner: crate::graph::Project = serde_json::from_str(s)
                .map_err(|e| format!("parameter 'stack': invalid baked project: {e}"))?;
            if inner.nodes.is_empty() {
                return Err("parameter 'stack': baked project has no nodes".to_string());
            }
            if inner.format != crate::graph::FORMAT_NAME {
                return Err(format!(
                    "parameter 'stack': baked project format must be '{}'",
                    crate::graph::FORMAT_NAME
                ));
            }
        }
        return Ok(());
    }
    if p.name == "graph" {
        if s.len() > 2_000_000 {
            return Err("parameter 'graph' is too long (limit 2000000 characters)".to_string());
        }
        if !s.trim().is_empty() {
            let inner: crate::graph::Project = serde_json::from_str(s)
                .map_err(|e| format!("parameter 'graph': invalid embedded project: {e}"))?;
            if inner.format != crate::graph::FORMAT_NAME {
                return Err(format!(
                    "parameter 'graph': embedded project format must be '{}'",
                    crate::graph::FORMAT_NAME
                ));
            }
            if inner.nodes.is_empty() {
                return Err("parameter 'graph': embedded project has no nodes".to_string());
            }
        }
        return Ok(());
    }
    if p.name == "script" {
        if s.len() > 4096 {
            return Err("parameter 'script' is too long (limit 4096 characters)".to_string());
        }
        crate::script::parse_script(s).map_err(|e| format!("parameter 'script': {e}"))?;
        return Ok(());
    }
    if s.len() > 4096 {
        return Err(format!(
            "parameter '{}' is too long (limit 4096 characters)",
            p.name
        ));
    }
    if let Some(kind) = curve_param_kind(node_type, &p.name) {
        return match kind {
            CurveParamKind::Curve | CurveParamKind::Path => parse_curve(s)
                .map(|_| ())
                .map_err(|e| format!("parameter '{}': {}", p.name, e.message)),
            CurveParamKind::BezierHandle => parse_point(s)
                .map(|_| ())
                .map_err(|e| format!("parameter '{}': {}", p.name, e.message)),
        };
    }
    match p.name {
        "stops" => parse_stops(s)
            .map(|_| ())
            .map_err(|e| format!("parameter '{}': {}", p.name, e.message)),
        "points" => parse_curve(s)
            .map(|_| ())
            .map_err(|e| format!("parameter '{}': {}", p.name, e.message)),
        _ => Ok(()),
    }
}

/// Machine readable node reference used by `glaze nodes --json` and the MCP server.
pub fn node_to_json(spec: &NodeSpec) -> Json {
    let params = spec
        .params
        .iter()
        .map(|p| {
            let mut obj = serde_json::Map::new();
            obj.insert("name".into(), Json::from(p.name));
            obj.insert("type".into(), Json::from(p.kind.type_name()));
            obj.insert("default".into(), p.kind.default_json());
            match p.kind {
                ParamKind::Float { min, max, .. } => {
                    obj.insert("min".into(), Json::from(min as f64));
                    obj.insert("max".into(), Json::from(max as f64));
                }
                ParamKind::Int { min, max, .. } => {
                    obj.insert("min".into(), Json::from(min));
                    obj.insert("max".into(), Json::from(max));
                }
                ParamKind::Enum { variants, .. } => {
                    obj.insert(
                        "variants".into(),
                        Json::from(variants.iter().map(|s| s.to_string()).collect::<Vec<_>>()),
                    );
                }
                _ => {}
            }
            obj.insert("doc".into(), Json::from(p.doc));
            Json::Object(obj)
        })
        .collect::<Vec<_>>();
    let port = |p: &PortSpec| {
        let mut obj = serde_json::Map::new();
        obj.insert("name".into(), Json::from(p.name));
        obj.insert("type".into(), Json::from(p.ty.as_str()));
        obj.insert("optional".into(), Json::from(p.optional));
        obj.insert("doc".into(), Json::from(p.doc));
        Json::Object(obj)
    };
    let mut out = serde_json::Map::new();
    out.insert("id".into(), Json::from(spec.id));
    out.insert("category".into(), Json::from(spec.category.as_str()));
    out.insert("doc".into(), Json::from(spec.doc));
    out.insert(
        "inputs".into(),
        Json::Array(spec.inputs.iter().map(port).collect()),
    );
    out.insert(
        "outputs".into(),
        Json::Array(spec.outputs.iter().map(port).collect()),
    );
    out.insert("params".into(), Json::Array(params));
    if let Some(example) = node_example(spec.id) {
        out.insert("example".into(), Json::from(example));
    }
    Json::Object(out)
}

/// A short `.glaze` node snippet for the nodes added in v0.3.0 (masks, generators and shapes).
pub fn node_example(id: &str) -> Option<&'static str> {
    Some(match id {
        "tile_generator" => {
            r##"{"id":"tiles","type":"tile_generator","params":{"rows":6,"cols":6,"rotation":25,"offset_variation":0.08,"color_a":"#d8c6a4","color_b":"#5f7f86"}}"##
        }
        "shape_curve" => {
            r##"{"id":"curve_shape","type":"shape_curve","params":{"shapes":"0.24,0.5;0.24,0.28;0.52,0.28;0.52,0.5;0.52,0.72;0.24,0.72|0.44,0.56;0.44,0.34;0.80,0.34;0.80,0.56;0.80,0.78;0.44,0.78","threshold":0.5,"softness":0.02}}"##
        }
        "flood_fill" => {
            r##"{"id":"flood","type":"flood_fill","params":{"seeds":"0.2,0.2;0.8,0.3;0.3,0.8;0.75,0.75","tolerance":0.12,"color":"#b8503a","opacity":0.85}}"##
        }
        "flood_fill_random" => {
            r##"{"id":"flood_random","type":"flood_fill_random","params":{"count":8,"jitter":0.8,"tolerance":0.12,"color_a":"#d9a15b","color_b":"#3c7a89","variation":0.35,"opacity":0.85,"seed":1}}"##
        }
        "scatter_points" => {
            r##"{"id":"dots","type":"scatter_points","params":{"scale":8,"radius":0.12,"shape":"circle","seed":3}}"##
        }
        "scatter_splines" => {
            r##"{"id":"drops","type":"scatter_splines","params":{"lines":3,"amplitude":0.14,"spacing":0.14,"density":0.75}}"##
        }
        "splatter" => {
            r##"{"id":"mud","type":"splatter","params":{"scale":5,"radius":0.28,"stretch":0.3,"seed":7}}"##
        }
        "starburst" => {
            r##"{"id":"stars","type":"starburst","params":{"repeat_x":4,"repeat_y":4,"points":8,"size":0.8}}"##
        }
        "pavement" => {
            r##"{"id":"slabs","type":"pavement","params":{"scale":6,"squareness":0.6,"gap":0.05,"seed":2}}"##
        }
        "brick_variants" => {
            r##"{"id":"bricks_irregular","type":"brick_variants","params":{"rows":8,"cols":4,"row_variation":0.25,"col_variation":0.35}}"##
        }
        "rounded_polygon" => {
            r##"{"id":"hexes","type":"rounded_polygon","params":{"sides":6,"repeat_x":3,"repeat_y":3,"roundness":0.2}}"##
        }
        "arcs" => {
            r##"{"id":"arcs","type":"arcs","params":{"repeat_x":4,"repeat_y":4,"sweep":240,"thickness":0.22}}"##
        }
        "rings" => {
            r##"{"id":"rings","type":"rings","params":{"repeat_x":3,"repeat_y":3,"rings":3,"thickness":0.42}}"##
        }
        "curve_remap" => {
            r##"{"id":"wear_mask","type":"curve_remap","params":{"in":"...","points":"0,0;0.3,0.12;0.7,0.88;1,1"}}"##
        }
        "histogram_scan" => {
            r##"{"id":"even_mask","type":"histogram_scan","params":{"position":0.5,"contrast":0.3}}"##
        }
        "distance" => {
            r##"{"id":"edge_fade","type":"distance","params":{"threshold":0.5,"radius":0.1,"mode":"inside"}}"##
        }
        "slope" => r##"{"id":"steep","type":"slope","params":{"low":0.03,"high":0.25}}"##,
        "cavity" => r##"{"id":"dirt_mask","type":"cavity","params":{"radius":6,"intensity":3.0}}"##,
        "curvature" => {
            r##"{"id":"peaks","type":"curvature","params":{"radius":4,"intensity":3.0,"mode":"convex"}}"##
        }
        "edge_wear" => {
            r##"{"id":"worn_edges","type":"edge_wear","params":{"radius":5,"wear":0.5,"noise_amount":0.35}}"##
        }
        "position_mask" => {
            r##"{"id":"centre_fade","type":"position_mask","params":{"axis":"radial","scale":1,"invert":false}}"##
        }
        "gradient_mask" => {
            r##"{"id":"left_to_right","type":"gradient_mask","params":{"angle":0,"repeat":1,"profile":"smooth"}}"##
        }
        "post_levels" => {
            r##"{"id":"final_levels","type":"post_levels","params":{"in_low":0.05,"in_high":0.95,"gamma":1.0,"contrast":1.1}}"##
        }
        "box_blur" => r##"{"id":"soft_height","type":"box_blur","params":{"radius":4}}"##,
        "finish_sharpen" => {
            r##"{"id":"crisp","type":"finish_sharpen","params":{"amount":1.4,"radius":2,"threshold":0.01}}"##
        }
        "normal_from_height" => {
            r##"{"id":"normal","type":"normal_from_height","params":{"strength":3.5}}"##
        }
        "ao_from_height" => {
            r##"{"id":"ao","type":"ao_from_height","params":{"radius":8,"intensity":3}}"##
        }
        "color_grade" => {
            r##"{"id":"grade","type":"color_grade","params":{"temperature":0.15,"saturation":1.1,"contrast":1.05}}"##
        }
        "tonemap" => {
            r##"{"id":"finish","type":"tonemap","params":{"exposure":0.2,"mode":"aces","saturation":0.95}}"##
        }
        "map_splitter" => r##"{"id":"maps","type":"map_splitter","params":{"normal_strength":4}}"##,
        "slope_blur" => {
            r##"{"id":"slope_soft","type":"slope_blur","params":{"radius":8,"samples":9,"direction":"slope","strength":1.0}}"##
        }
        "non_uniform_blur" => {
            r##"{"id":"variable_soft","type":"non_uniform_blur","params":{"radius":6,"samples":16,"min_radius":0.0}}"##
        }
        "quantize" => r##"{"id":"bands","type":"quantize","params":{"steps":8,"dither":0.0}}"##,
        "custom_function" => {
            r##"{"id":"custom","type":"custom_function","params":{"expression":"clamp(x * 1.15 + 0.1 * sin(x * 12.566), 0, 1)"}}"##
        }
        "channel" => r##"{"id":"base_channel","type":"channel","params":{"channel":"basecolor"}}"##,
        "image" => r##"{"id":"tex","type":"image","params":{"path":"images/albedo.png","color_space":"srgb","wrap":"tile"}}"##,
        "channel_split" => r##"{"id":"orm_split","type":"channel_split","params":{}}"##,
        "spline" => {
            r##"{"id":"stroke","type":"spline","params":{"points":"0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42","width":0.06,"softness":0.03,"samples":64}}"##
        }
        "polygon" => {
            r##"{"id":"hexes","type":"polygon","params":{"cols":4,"rows":4,"sides":6,"radius":0.38,"rotation":0,"softness":0.02,"variation":0.15}}"##
        }
        "fx_map" => {
            r##"{"id":"echo","type":"fx_map","params":{"iterations":4,"scale":0.75,"rotation":35,"offset_x":0.08,"offset_y":0.04,"mode":"average"}}"##
        }
        "normal_to_height" => {
            r##"{"id":"height_from_normal","type":"normal_to_height","params":{"strength":1.0,"iterations":64}}"##
        }
        "thickness" => r##"{"id":"thin","type":"thickness","params":{"radius":16,"depth":1.0}}"##,
        "bent_normals" => {
            r##"{"id":"bent","type":"bent_normals","params":{"strength":4.0,"blur":8}}"##
        }
        "curve_gradient" => {
            r##"{"id":"ramp","type":"curve_gradient","params":{"curve":"0,0;0.25,0.12;0.5,0.5;0.75,0.88;1,1","angle":0,"repeat":1,"mode":"mirror"}}"##
        }
        "shape_path" => {
            r##"{"id":"beads","type":"shape_path","params":{"path":"0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42","shape":"circle","count":8,"size":0.09,"jitter":0.2}}"##
        }
        "spline_warp" => {
            r##"{"id":"bent_stripes","type":"spline_warp","params":{"path":"0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42","strength":0.12,"radius":0.2}}"##
        }
        "bezier_curve" => {
            r##"{"id":"bezier","type":"bezier_curve","params":{"p0":"0.10,0.50","p1":"0.32,0.12","p2":"0.68,0.88","p3":"0.90,0.50","thickness":0.05,"softness":0.03,"samples":64}}"##
        }
        "curve_spline" => {
            r##"{"id":"curve_stroke","type":"curve_spline","params":{"points":"0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42","thickness":0.05,"softness":0.03,"samples":96}}"##
        }
        "path_gradient" => {
            r##"{"id":"path_ramp","type":"path_gradient","params":{"points":"0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42","mode":"along","phase":0,"repeat":1,"samples":128}}"##
        }
        "path_scatter" => {
            r##"{"id":"path_dots","type":"path_scatter","params":{"points":"0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42","shape":"circle","count":8,"size":0.07,"softness":0.02,"jitter":0.2,"seed":1}}"##
        }
        "tile_sampler" => {
            r##"{"id":"tiled","type":"tile_sampler","params":{"repeat_x":2,"repeat_y":2,"offset_x":0.0,"offset_y":0.0,"stagger":0.5,"variation":0.2}}"##
        }
        "baked_material" => {
            r##"{"id":"material","type":"baked_material","params":{"stack":"<serialized .glaze project with layers>"}}"##
        }
        "graph_iterate" => {
            r##"{"id":"iterate","type":"graph_iterate","params":{"iterations":4,"graph":"<serialized .glaze project with a graph_input node>"}}"##
        }
        "graph_input" => r##"{"id":"input","type":"graph_input","params":{}}"##,
        "scatter_shape" => {
            r##"{"id":"scatter","type":"scatter_shape","params":{"count":24,"shape":"circle","size":0.07,"jitter":0.45,"seed":1}}"##
        }
        "shape_ellipse" => {
            r##"{"id":"ellipses","type":"shape_ellipse","params":{"repeat_x":3,"repeat_y":3,"aspect":1.6,"rotation":25}}"##
        }
        "shape_rectangle" => {
            r##"{"id":"rects","type":"shape_rectangle","params":{"repeat_x":3,"repeat_y":3,"aspect":1.5,"corner":0.15}}"##
        }
        "shape_triangle" => {
            r##"{"id":"triangles","type":"shape_triangle","params":{"repeat_x":3,"repeat_y":3,"rotation":15}}"##
        }
        "shape_trapezoid" => {
            r##"{"id":"trapezoids","type":"shape_trapezoid","params":{"repeat_x":3,"repeat_y":3,"top_width":0.4}}"##
        }
        "shape_parallelogram" => {
            r##"{"id":"slants","type":"shape_parallelogram","params":{"repeat_x":3,"repeat_y":3,"skew":0.35}}"##
        }
        "shape_rhombus" => {
            r##"{"id":"rhombs","type":"shape_rhombus","params":{"repeat_x":3,"repeat_y":3,"aspect":0.7}}"##
        }
        "shape_star" => {
            r##"{"id":"stars","type":"shape_star","params":{"repeat_x":3,"repeat_y":3,"points":5,"inner":0.45}}"##
        }
        "shape_pie" => {
            r##"{"id":"pies","type":"shape_pie","params":{"repeat_x":3,"repeat_y":3,"sweep":240}}"##
        }
        "shape_teardrop" => {
            r##"{"id":"drops","type":"shape_teardrop","params":{"repeat_x":3,"repeat_y":3,"point_length":0.6}}"##
        }
        "shape_cross" => {
            r##"{"id":"crosses","type":"shape_cross","params":{"repeat_x":3,"repeat_y":3,"thickness":0.35}}"##
        }
        "shape_petal" => {
            r##"{"id":"petals","type":"shape_petal","params":{"repeat_x":3,"repeat_y":3,"sharpness":0.6}}"##
        }
        "shape_heart" => {
            r##"{"id":"hearts","type":"shape_heart","params":{"repeat_x":3,"repeat_y":3,"fullness":0.6}}"##
        }
        "volume_noise" => {
            r##"{"id":"vnoise","type":"volume_noise","params":{"scale":4,"octaves":3,"depth":0.5,"seed":1}}"##
        }
        "volume_sphere" => {
            r##"{"id":"solid","type":"volume_sphere","params":{"shape":"sphere","repeat_x":2,"repeat_y":2,"radius":0.42,"depth_radius":0.35,"steps":32}}"##
        }
        "volume_fog" => {
            r##"{"id":"fog","type":"volume_fog","params":{"scale":3,"threshold":0.45,"absorption":2.5,"depth":0.6,"steps":32}}"##
        }
        "mesh_ao" => {
            r##"{"id":"mesh_ao","type":"mesh_ao","params":{"mode":"height_field","radius":12,"strength":1.0,"depth":1.5,"samples":12,"steps":8,"distance":0.5,"bias":0.001}}"##
        }
        "auto_levels" => {
            r##"{"id":"auto","type":"auto_levels","params":{"low_percentile":2,"high_percentile":98,"strength":1.0,"invert":false}}"##
        }
        "flood_fill_random_grayscale" => {
            r##"{"id":"regions","type":"flood_fill_random_grayscale","params":{"threshold":0.5,"seed":1,"min":0.2,"max":1.0}}"##
        }
        "value_processor" => {
            r##"{"id":"values","type":"value_processor","params":{"curve_r":"0,0;0.5,0.5;1,1","curve_g":"0,0;0.5,0.5;1,1","curve_b":"0,0;0.5,0.5;1,1","curve_a":"0,0;1,1"}}"##
        }
        "splatter_circular" => {
            r##"{"id":"rings","type":"splatter_circular","params":{"count":24,"rings":3,"radius":0.42,"shape":"circle","size":0.035,"jitter":0.35,"seed":1}}"##
        }
        "pixel_script" => {
            r##"{"id":"script","type":"pixel_script","params":{"script":"return clamp(in_a * 0.7 + 0.2 * sin(u * tau) + 0.1, 0, 1);"}}"##
        }
        _ => return None,
    })
}

/// Markdown node reference, used to generate `docs/NODES.md`.
pub fn node_reference_markdown(version: &str) -> String {
    let mut out = String::new();
    out.push_str("# Glaze node reference\n\n");
    out.push_str(&format!(
        "Generated from the `glaze-core` node registry for Glaze v{version}. Do not edit by hand; run `scripts/gen-nodes-doc.sh`.\n\n"
    ));
    out.push_str(&format!(
        "The library has **{} node types** in eight categories. Port types are `gray` (single channel linear data) and `color` (RGB). A `gray` output can connect to a `color` input (it is promoted by replication); a `color` output cannot connect to a `gray` input.\n\n",
        node_count()
    ));
    out.push_str("All generators tile on the unit square. Pixel-sized parameters (blur radii, AO radius) are specified at 512 px and scaled to the render resolution.\n\n");
    out.push_str("## Contents\n\n");
    for (title, _group) in [
        ("Generators", GENERATORS),
        ("Masks", MASKS),
        ("Filters", FILTERS),
        ("Adjustments", ADJUSTMENTS),
        ("Operations", OPERATIONS),
        ("Color", COLOR_NODES),
        ("Post", POST),
        ("PBR and output", PBR),
    ] {
        out.push_str(&format!(
            "- [{title}](#{})\n",
            title.to_lowercase().replace(' ', "-")
        ));
    }
    for (title, group) in [
        ("Generators", GENERATORS),
        ("Masks", MASKS),
        ("Filters", FILTERS),
        ("Adjustments", ADJUSTMENTS),
        ("Operations", OPERATIONS),
        ("Color", COLOR_NODES),
        ("Post", POST),
        ("PBR and output", PBR),
    ] {
        out.push_str(&format!("\n## {title}\n"));
        for spec in group {
            out.push_str(&format!("\n### `{}`\n\n{}\n\n", spec.id, spec.doc));
            if spec.inputs.is_empty() {
                out.push_str("**Inputs:** none\n\n");
            } else {
                out.push_str("**Inputs:**\n\n");
                for p in spec.inputs {
                    out.push_str(&format!(
                        "- `{}` (`{}`{}) - {}\n",
                        p.name,
                        p.ty.as_str(),
                        if p.optional { ", optional" } else { "" },
                        p.doc
                    ));
                }
                out.push('\n');
            }
            if spec.outputs.is_empty() {
                out.push_str("**Outputs:** none (terminal output node)\n\n");
            } else {
                out.push_str("**Outputs:**\n\n");
                for p in spec.outputs {
                    out.push_str(&format!(
                        "- `{}` (`{}`) - {}\n",
                        p.name,
                        p.ty.as_str(),
                        p.doc
                    ));
                }
                out.push('\n');
            }
            if spec.params.is_empty() {
                out.push_str("**Parameters:** none\n");
            } else {
                out.push_str("**Parameters:**\n\n| Name | Type | Default | Range / values | Description |\n|---|---|---|---|---|\n");
                for p in spec.params {
                    let (range, default) = match p.kind {
                        ParamKind::Float { min, max, default } => {
                            (format!("{min}..={max}"), format!("{default}"))
                        }
                        ParamKind::Int { min, max, default } => {
                            (format!("{min}..={max}"), format!("{default}"))
                        }
                        ParamKind::Bool { default } => {
                            ("true or false".to_string(), format!("{default}"))
                        }
                        ParamKind::Color { default } => {
                            ("#rrggbb".to_string(), default.to_string())
                        }
                        ParamKind::Enum { variants, default } => {
                            (variants.join(", "), default.to_string())
                        }
                        ParamKind::Text { default } => ("text".to_string(), format!("`{default}`")),
                    };
                    out.push_str(&format!(
                        "| `{}` | {} | {} | {} | {} |\n",
                        p.name,
                        p.kind.type_name(),
                        default,
                        range,
                        p.doc
                    ));
                }
            }
            if let Some(example) = node_example(spec.id) {
                out.push_str(&format!("\n**Example:** `{example}`\n"));
            }
        }
    }
    out.push_str("\n## Substance Designer parity and remaining gaps\n\n");
    out.push_str("This section is generated with the node reference so the gaps stay next to the library. It compares the built-in node set with Adobe Substance 3D Designer's node list using published documentation only; no Substance graph format or `.sbs` file is imported.\n\n");
    out.push_str("Delivered Designer-style nodes in this library: `curve`, `warp` and `warp_color`, `slope_blur`, `non_uniform_blur`, `histogram_scan`, `quantize`, `custom_function`, `normal_from_height`, `normal_to_height`, `thickness`, `bent_normals`, `spline`, `polygon`, `fx_map`, `blur`, `directional_blur`, `sharpen`, `levels`, `threshold`, `gradient_map`, `blend`, `invert`, `transform`, `tile_generator`, `shape_curve`, `flood_fill`, `flood_fill_random`, `map_splitter` and the PBR outputs including `channel`.\n\n");
    out.push_str("Closed in v1.7.0: `spline` and `polygon` cover curve-stroke and regular-polygon shape primitives; `fx_map` covers FX-Map-style iterated transforms; `normal_to_height`, `thickness` and `bent_normals` cover the core PBR utility gaps alongside the existing `curvature` and `ambient_occlusion` nodes.\n\n");
    out.push_str("Closed in v1.8.0: `curve_gradient`, `shape_path` and `spline_warp` cover curve-driven gradients, shape placement along a path and spline warps, with an editable curve editor in the editor; `tile_sampler` repeats and offsets patterns inside the graph.\n\n");
    out.push_str("Closed in v2.1.0: `bezier_curve` covers cubic Bezier strokes with explicit p0-p3 control handles; `curve_spline` covers up to eight control-point curve strokes; `path_gradient` covers path-driven gradients; `path_scatter` covers shape scatter along a path. These close the curve and path gaps.\n\n");
    out.push_str("Closed in v2.2.0: `graph_iterate` runs an embedded subgraph N times with feedback through `graph_input`; `scatter_shape` scatters shapes over the filled area of an input mask or shape. The remaining basic shape primitives are delivered as `shape_ellipse`, `shape_rectangle`, `shape_triangle`, `shape_trapezoid`, `shape_parallelogram`, `shape_rhombus`, `shape_star`, `shape_pie`, `shape_teardrop`, `shape_cross`, `shape_petal` and `shape_heart`, all in the Generator tab. `mesh_ao` bakes horizon ambient occlusion on a tile-wrapped height-field mesh. `pixel_script` runs a documented per-pixel script language with variables, `let`, `if`/`else`, `while`, `return`, math functions and wrapped neighbour sampling, with errors attached to the node. 3D/volumetric generators `volume_noise`, `volume_sphere` and `volume_fog` are authored in the graph and preview in the 3D viewport.\n\n");
    out.push_str("Closed in v2.3.0: `mesh_ao` now imports real Wavefront OBJ meshes and bakes ambient occlusion with a BVH ray test, with sample count, distance and bias controls, and the height-field path stays as the fast mode. `auto_levels`, `flood_fill_random_grayscale`, `value_processor` (curve-driven multi-channel), `splatter_circular` join `histogram_scan`, `distance` (now with distance and angle outputs), `flood_fill` and `warp` to close the requested filter gaps. Engine export presets write real Unreal ORM, Unity URP/HDRP metallic-smoothness and glTF metallic-roughness maps with manifests and optional displaced OBJ. Queue jobs have priority, workers send heartbeats with a stale-worker timeout, and `glaze queue drain` finishes the queue and stops workers.\n\n");
    out.push_str("Remaining gaps after v2.3.0 (open, not stubs):\n\n");
    out.push_str("- FBX import is not supported (no FBX importer exists); `mesh_ao` mesh mode accepts Wavefront OBJ only. Substance's built-in graph/asset library is not bundled; Glaze ships its own built-in material library and preset packs.\n");
    out.push_str("- Pixel scripting is a small bounded scalar language; it has no vector/matrix types, texture file sampling or derivatives. `graph_iterate` runs bounded fixed-count subgraphs, not unbounded while graphs.\n");
    out.push_str("- Substance's `.sbs`/`.sbsar` formats are proprietary and not supported; Glaze uses its documented `.glaze` v5 format.\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_ids_are_unique_and_documented() {
        let specs = node_specs();
        assert!(specs.len() >= 45, "only {} nodes", specs.len());
        let mut ids = std::collections::BTreeSet::new();
        for s in &specs {
            assert!(ids.insert(s.id), "duplicate node id {}", s.id);
            assert!(s.doc.len() > 20, "node {} needs a real doc string", s.id);
            for p in s.params {
                assert!(p.doc.len() > 5, "param {} of {} needs a doc", p.name, s.id);
            }
            for port in s.inputs.iter().chain(s.outputs.iter()) {
                assert!(
                    port.doc.len() > 5,
                    "port {} of {} needs a doc",
                    port.name,
                    s.id
                );
            }
            if [
                "tile_generator",
                "scatter_points",
                "scatter_splines",
                "splatter",
                "starburst",
                "pavement",
                "brick_variants",
                "rounded_polygon",
                "arcs",
                "rings",
                "curve_remap",
                "histogram_scan",
                "distance",
                "slope",
                "cavity",
                "curvature",
                "edge_wear",
                "position_mask",
                "gradient_mask",
                "post_levels",
                "box_blur",
                "finish_sharpen",
                "normal_from_height",
                "ao_from_height",
                "color_grade",
                "tonemap",
                "map_splitter",
                "slope_blur",
                "non_uniform_blur",
                "quantize",
                "custom_function",
                "channel",
                "spline",
                "polygon",
                "fx_map",
                "normal_to_height",
                "thickness",
                "bent_normals",
                "curve_gradient",
                "shape_path",
                "spline_warp",
                "baked_material",
                "bezier_curve",
                "curve_spline",
                "path_gradient",
                "path_scatter",
                "auto_levels",
                "flood_fill_random_grayscale",
                "value_processor",
                "splatter_circular",
            ]
            .contains(&s.id)
            {
                assert!(
                    node_example(s.id).is_some(),
                    "node {} needs an example",
                    s.id
                );
            }
        }
        assert_eq!(specs.len(), 123, "node count");
        assert!(node_spec("image").is_some());
        assert!(node_spec("channel_split").is_some());
    }

    #[test]
    fn required_categories_and_names_exist() {
        for id in [
            "uniform",
            "gradient",
            "radial",
            "shape",
            "bricks",
            "tiles",
            "hex",
            "perlin",
            "simplex",
            "value_noise",
            "voronoi",
            "fbm",
            "ridged",
            "turbulence",
            "wave",
            "clouds",
            "blur",
            "directional_blur",
            "sharpen",
            "high_pass",
            "emboss",
            "edge_detect",
            "levels",
            "brightness_contrast",
            "invert",
            "threshold",
            "curve",
            "gradient_map",
            "posterize",
            "blend",
            "blend_gray",
            "warp",
            "directional_warp",
            "tile_sampler",
            "transform",
            "hsv",
            "color_ramp",
            "pbr_base_color",
            "pbr_height",
            "pbr_normal",
            "pbr_roughness",
            "pbr_metallic",
            "pbr_ao",
            "material",
            "tile_generator",
            "shape_curve",
            "flood_fill",
            "flood_fill_random",
            "scatter_points",
            "scatter_splines",
            "splatter",
            "starburst",
            "pavement",
            "brick_variants",
            "rounded_polygon",
            "arcs",
            "rings",
            "curve_remap",
            "histogram_scan",
            "distance",
            "slope",
            "cavity",
            "curvature",
            "edge_wear",
            "position_mask",
            "gradient_mask",
            "post_levels",
            "box_blur",
            "finish_sharpen",
            "normal_from_height",
            "ao_from_height",
            "color_grade",
            "tonemap",
            "map_splitter",
            "slope_blur",
            "non_uniform_blur",
            "quantize",
            "custom_function",
            "channel",
            "spline",
            "polygon",
            "fx_map",
            "normal_to_height",
            "thickness",
            "bent_normals",
            "auto_levels",
            "flood_fill_random_grayscale",
            "value_processor",
            "splatter_circular",
        ] {
            assert!(node_spec(id).is_some(), "missing node type {id}");
        }
    }

    #[test]
    fn param_validation_is_strict_and_helpful() {
        let spec = node_spec("bricks").unwrap();
        let mut raw = BTreeMap::new();
        raw.insert("rows".to_string(), Json::from(6));
        raw.insert("bogus".to_string(), Json::from(1));
        let err = Params::compile(spec, "bricks1", &raw).unwrap_err();
        assert!(
            err.message.contains("unknown parameter 'bogus'"),
            "{}",
            err.message
        );
        raw.remove("bogus");
        raw.insert("rows".to_string(), Json::from(4.5));
        let err = Params::compile(spec, "bricks1", &raw).unwrap_err();
        assert!(
            err.message.contains("must be an integer"),
            "{}",
            err.message
        );
        raw.insert("rows".to_string(), Json::from(6));
        raw.insert("gap".to_string(), Json::from(0.9));
        let err = Params::compile(spec, "bricks1", &raw).unwrap_err();
        assert!(
            err.message.contains("outside the allowed range"),
            "{}",
            err.message
        );
        raw.remove("gap");
        let params = Params::compile(spec, "bricks1", &raw).unwrap();
        assert_eq!(params.int("rows"), 6);
        assert_eq!(params.float("gap"), 0.08);
    }
}
