//! Node library: node specifications, parameter types, port types and validation.
//!
//! Every node in Glaze is declared once in this file. The same declarations drive
//! editor help, parameter validation, `glaze nodes`, `docs/NODES.md` and the MCP tools.

use crate::color::{parse_hex, parse_stops, parse_curve};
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
    Filter,
    Adjustment,
    Operation,
    Color,
    Pbr,
}

impl NodeCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            NodeCategory::Generator => "generator",
            NodeCategory::Filter => "filter",
            NodeCategory::Adjustment => "adjustment",
            NodeCategory::Operation => "operation",
            NodeCategory::Color => "color",
            NodeCategory::Pbr => "pbr",
        }
    }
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
    PortSpec { name, ty, optional, doc }
}
const fn output(name: &'static str, ty: DataType, doc: &'static str) -> PortSpec {
    PortSpec { name, ty, optional: false, doc }
}

/// Parameter type and constraints.
#[derive(Debug, Clone, Copy)]
pub enum ParamKind {
    Float { min: f32, max: f32, default: f32 },
    Int { min: i64, max: i64, default: i64 },
    Bool { default: bool },
    Color { default: &'static str },
    Enum { variants: &'static [&'static str], default: &'static str },
    Text { default: &'static str },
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
    ParamSpec { name, kind: ParamKind::Float { min, max, default }, doc }
}
const fn pi(name: &'static str, min: i64, max: i64, default: i64, doc: &'static str) -> ParamSpec {
    ParamSpec { name, kind: ParamKind::Int { min, max, default }, doc }
}
const fn pb(name: &'static str, default: bool, doc: &'static str) -> ParamSpec {
    ParamSpec { name, kind: ParamKind::Bool { default }, doc }
}
const fn pe(
    name: &'static str,
    variants: &'static [&'static str],
    default: &'static str,
    doc: &'static str,
) -> ParamSpec {
    ParamSpec { name, kind: ParamKind::Enum { variants, default }, doc }
}
const fn pt(name: &'static str, default: &'static str, doc: &'static str) -> ParamSpec {
    ParamSpec { name, kind: ParamKind::Text { default }, doc }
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
}

const BLEND_MODES: &[&str] = &[
    "mix", "add", "multiply", "screen", "overlay", "subtract", "difference", "min", "max",
    "darken", "lighten", "soft_light", "hard_light",
];

const GENERATORS: &[NodeSpec] = &[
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
];

const OPERATIONS: &[NodeSpec] = &[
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
        doc: "Repeats a tileable colour image over a grid and randomly rotates, flips and shifts each copy. Because every transform is a wrap-preserving symmetry of the tile, the result stays seamless.",
        inputs: &[input("image", DataType::Color, false, "Tileable colour image to repeat.")],
        outputs: &[output("out", DataType::Color, "Tiled and varied colour.")],
        params: &[
            pi("repeat_x", 1, 8, 2, "Copies across."),
            pi("repeat_y", 1, 8, 2, "Copies down."),
            pf("offset_x", 0.0, 1.0, 0.0, "Shared offset of the source tile."),
            pf("offset_y", 0.0, 1.0, 0.0, "Shared offset of the source tile."),
            pf("variation", 0.0, 1.0, 0.2, "Per-copy brightness and hue variation."),
            pb("rotate", true, "Allow random 90 degree rotations."),
            pb("flip", true, "Allow random mirroring."),
            pi("seed", 0, 1_000_000, 1, "Seed for per-copy variation."),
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
];

/// All node families in documentation order.
pub fn node_groups() -> [&'static [NodeSpec]; 6] {
    [GENERATORS, FILTERS, ADJUSTMENTS, OPERATIONS, COLOR_NODES, PBR]
}

/// All node specs in documentation order.
pub fn node_specs() -> Vec<&'static NodeSpec> {
    node_groups().iter().flat_map(|g| g.iter()).collect()
}

/// Look up a node specification by its stable identifier.
pub fn node_spec(id: &str) -> Option<&'static NodeSpec> {
    node_groups().iter().flat_map(|g| g.iter()).find(|s| s.id == id)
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
                let valid = spec.params.iter().map(|p| p.name).collect::<Vec<_>>().join(", ");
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
                    validate_text_param(p, s).map_err(|m| GlazeError::validation(m).with_subject(subject.clone()))?;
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
                let _ = variants_used(p);
            }
            values.insert(p.name.to_string(), value);
        }
        Ok(Self { values })
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.values.get(name)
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

fn validate_text_param(p: &ParamSpec, s: &str) -> std::result::Result<(), String> {
    if s.len() > 4096 {
        return Err(format!("parameter '{}' is too long (limit 4096 characters)", p.name));
    }
    match p.name {
        "stops" => parse_stops(s).map(|_| ()).map_err(|e| format!("parameter '{}': {}", p.name, e.message)),
        "points" => parse_curve(s).map(|_| ()).map_err(|e| format!("parameter '{}': {}", p.name, e.message)),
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
                    obj.insert("variants".into(), Json::from(variants.iter().map(|s| s.to_string()).collect::<Vec<_>>()));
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
    out.insert("inputs".into(), Json::Array(spec.inputs.iter().map(port).collect()));
    out.insert("outputs".into(), Json::Array(spec.outputs.iter().map(port).collect()));
    out.insert("params".into(), Json::Array(params));
    Json::Object(out)
}

/// Markdown node reference, used to generate `docs/NODES.md`.
pub fn node_reference_markdown(version: &str) -> String {
    let mut out = String::new();
    out.push_str("# Glaze node reference\n\n");
    out.push_str(&format!(
        "Generated from the `glaze-core` node registry for Glaze v{version}. Do not edit by hand; run `scripts/gen-nodes-doc.sh`.\n\n"
    ));
    out.push_str(&format!(
        "The library has **{} node types** in six categories. Port types are `gray` (single channel linear data) and `color` (RGB). A `gray` output can connect to a `color` input (it is promoted by replication); a `color` output cannot connect to a `gray` input.\n\n",
        node_count()
    ));
    out.push_str("All generators tile on the unit square. Pixel-sized parameters (blur radii, AO radius) are specified at 512 px and scaled to the render resolution.\n\n");
    out.push_str("## Contents\n\n");
    for (title, _group) in [
        ("Generators", GENERATORS),
        ("Filters", FILTERS),
        ("Adjustments", ADJUSTMENTS),
        ("Operations", OPERATIONS),
        ("Color", COLOR_NODES),
        ("PBR and output", PBR),
    ] {
        out.push_str(&format!("- [{title}](#{})\n", title.to_lowercase().replace(' ', "-")));
    }
    for (title, group) in [
        ("Generators", GENERATORS),
        ("Filters", FILTERS),
        ("Adjustments", ADJUSTMENTS),
        ("Operations", OPERATIONS),
        ("Color", COLOR_NODES),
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
                    out.push_str(&format!("- `{}` (`{}`) - {}\n", p.name, p.ty.as_str(), p.doc));
                }
                out.push('\n');
            }
            if spec.params.is_empty() {
                out.push_str("**Parameters:** none\n");
            } else {
                out.push_str("**Parameters:**\n\n| Name | Type | Default | Range / values | Description |\n|---|---|---|---|---|\n");
                for p in spec.params {
                    let (range, default) = match p.kind {
                        ParamKind::Float { min, max, default } => (format!("{min}..={max}"), format!("{default}")),
                        ParamKind::Int { min, max, default } => (format!("{min}..={max}"), format!("{default}")),
                        ParamKind::Bool { default } => ("true or false".to_string(), format!("{default}")),
                        ParamKind::Color { default } => ("#rrggbb".to_string(), default.to_string()),
                        ParamKind::Enum { variants, default } => (variants.join(", "), default.to_string()),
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
        }
    }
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
                assert!(port.doc.len() > 5, "port {} of {} needs a doc", port.name, s.id);
            }
        }
    }

    #[test]
    fn required_categories_and_names_exist() {
        for id in [
            "uniform", "gradient", "radial", "shape", "bricks", "tiles", "hex", "perlin",
            "simplex", "value_noise", "voronoi", "fbm", "ridged", "turbulence", "wave", "clouds",
            "blur", "directional_blur", "sharpen", "high_pass", "emboss", "edge_detect", "levels",
            "brightness_contrast", "invert", "threshold", "curve", "gradient_map", "posterize",
            "blend", "blend_gray", "warp", "directional_warp", "tile_sampler", "transform", "hsv",
            "color_ramp", "pbr_base_color", "pbr_height", "pbr_normal", "pbr_roughness",
            "pbr_metallic", "pbr_ao", "material",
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
        assert!(err.message.contains("unknown parameter 'bogus'"), "{}", err.message);
        raw.remove("bogus");
        raw.insert("rows".to_string(), Json::from(4.5));
        let err = Params::compile(spec, "bricks1", &raw).unwrap_err();
        assert!(err.message.contains("must be an integer"), "{}", err.message);
        raw.insert("rows".to_string(), Json::from(6));
        raw.insert("gap".to_string(), Json::from(0.9));
        let err = Params::compile(spec, "bricks1", &raw).unwrap_err();
        assert!(err.message.contains("outside the allowed range"), "{}", err.message);
        raw.remove("gap");
        let params = Params::compile(spec, "bricks1", &raw).unwrap();
        assert_eq!(params.int("rows"), 6);
        assert_eq!(params.float("gap"), 0.08);
    }
}
