# Glaze node reference

Generated from the `glaze-core` node registry for Glaze v0.1.0. Do not edit by hand; run `scripts/gen-nodes-doc.sh`.

The library has **47 node types** in six categories. Port types are `gray` (single channel linear data) and `color` (RGB). A `gray` output can connect to a `color` input (it is promoted by replication); a `color` output cannot connect to a `gray` input.

All generators tile on the unit square. Pixel-sized parameters (blur radii, AO radius) are specified at 512 px and scaled to the render resolution.

## Contents

- [Generators](#generators)
- [Filters](#filters)
- [Adjustments](#adjustments)
- [Operations](#operations)
- [Color](#color)
- [PBR and output](#pbr-and-output)

## Generators

### `uniform`

Fills the tile with one constant grayscale value. Useful for constant metallic, roughness floors and layer fills.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Constant grayscale value.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `value` | float | 0.5 | 0..=1 | Constant value written to every pixel. |

### `gradient`

Seamless cosine gradient along a quantised direction on the tile lattice. Always tiles because direction components are integers.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Gradient value.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `angle` | float | 0 | 0..=360 | Direction in degrees. It is rounded to the nearest lattice direction for the chosen repeat. |
| `repeat` | int | 1 | 1..=16 | Number of full gradient cycles across the tile. |
| `phase` | float | 0 | 0..=1 | Phase offset in cycles. |

### `radial`

Tile-wrapped radial falloff around a centre point. Distance wraps on the torus, so the tile stays seamless even when the centre is near an edge.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Radial shape.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `center_x` | float | 0.5 | 0..=1 | Centre U coordinate. |
| `center_y` | float | 0.5 | 0..=1 | Centre V coordinate. |
| `radius` | float | 0.45 | 0.01..=1 | Radius of the shape in tile units. |
| `falloff` | float | 1.5 | 0.1..=8 | Falloff exponent. Larger values make a tighter core. |
| `mode` | enum | smooth | smooth, linear, ring | Falloff curve. |

### `shape`

Repeating grid of simple vector-like shapes with soft edges: circles, squares, diamonds, rings, crosses or triangles. Each cell is identical and wraps at the tile edge.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Shape mask, 1 inside the shape.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `shape` | enum | circle | circle, square, diamond, ring, cross, triangle | Shape family. |
| `repeat_x` | int | 4 | 1..=16 | Shapes per row. |
| `repeat_y` | int | 4 | 1..=16 | Shapes per column. |
| `size` | float | 0.8 | 0.05..=1 | Shape size as a fraction of the cell. |
| `softness` | float | 0.06 | 0..=0.5 | Edge softness as a fraction of the cell. |
| `rotation` | float | 0 | 0..=360 | Rotation in degrees inside each cell. |

### `bricks`

Seamless brick bond. Mortar sits at value 0, bricks rise to 1 with a bevel and per-brick random height variation. Use offset 0.5 for running bond and 0 for stacked planks.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Brick height mask with mortar at 0.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `rows` | int | 8 | 1..=64 | Brick rows. |
| `cols` | int | 4 | 1..=64 | Bricks per row. |
| `offset` | float | 0.5 | 0..=1 | Horizontal shift of odd rows in brick widths. |
| `gap` | float | 0.08 | 0..=0.5 | Mortar half-gap as a fraction of the brick cell. |
| `bevel` | float | 0.08 | 0.001..=0.5 | Bevel width from mortar edge to brick top. |
| `variation` | float | 0.25 | 0..=1 | Per-brick height variation. |
| `seed` | int | 1 | 0..=1000000 | Seed for per-brick variation. |

### `tiles`

Seamless grid of rounded square tiles with mortar gaps, bevels and per-tile random variation.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Tile height mask with mortar at 0.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `rows` | int | 8 | 1..=64 | Tile rows. |
| `cols` | int | 8 | 1..=64 | Tile columns. |
| `gap` | float | 0.08 | 0..=0.5 | Mortar half-gap. |
| `bevel` | float | 0.06 | 0.001..=0.5 | Bevel width. |
| `roundness` | float | 0.12 | 0..=0.5 | Corner radius as a fraction of the tile cell. |
| `variation` | float | 0.25 | 0..=1 | Per-tile height variation. |
| `seed` | int | 1 | 0..=1000000 | Seed for per-tile variation. |

### `hex`

Seamless staggered hexagonal cell tiles. An even number of rows is used so the stagger wraps. Choose columns near 0.866 x rows for regular hexagons.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Hex tile height mask with gaps at 0.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `rows` | int | 8 | 2..=64 | Rows of hexagons. Odd values are rounded up to the next even number. |
| `columns` | int | 7 | 2..=64 | Hexagons per row. Use about 0.866 x rows for regular hexagons. |
| `gap` | float | 0.06 | 0..=0.5 | Gap from the cell border as a fraction of the nearest-edge distance. |
| `bevel` | float | 0.08 | 0.001..=0.5 | Bevel width. |
| `variation` | float | 0.2 | 0..=1 | Per-tile height variation. |
| `seed` | int | 1 | 0..=1000000 | Seed for per-tile variation. |

### `checker`

Seamless checkerboard of 0 and 1 cells. Handy as a weave selector or a hard mask.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Checker value, 0 or 1.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `cols` | int | 8 | 2..=64 | Checker columns. |
| `rows` | int | 8 | 2..=64 | Checker rows. |
| `phase` | float | 0 | 0..=1 | 0 keeps the top-left cell dark; 1 inverts the checker. |

### `perlin`

Single octave of periodic Perlin gradient noise. Exactly tiles on the unit square.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Perlin noise, centred near 0.5.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `scale` | int | 4 | 1..=64 | Noise cells per tile. |
| `seed` | int | 1 | 0..=1000000 | Random seed. |
| `contrast` | float | 1.4 | 0.1..=4 | Contrast around 0.5. |

### `simplex`

Periodic triangular gradient noise in the simplex family. Each square cell is split into two triangles with fade-weighted corner gradients; it tiles the square exactly.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Simplex-style noise.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `scale` | int | 6 | 1..=64 | Noise cells per tile. |
| `seed` | int | 1 | 0..=1000000 | Random seed. |
| `contrast` | float | 1.4 | 0.1..=4 | Contrast around 0.5. |

### `value_noise`

Periodic smooth value noise. Good for soft stains, warp fields and organic variation.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Value noise.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `scale` | int | 8 | 1..=64 | Noise cells per tile. |
| `seed` | int | 1 | 0..=1000000 | Random seed. |
| `contrast` | float | 1.2 | 0.1..=4 | Contrast around 0.5. |

### `voronoi`

Periodic Worley/cellular noise. Modes: f1 gives distance to the nearest feature point, f2-f1 gives bright cell borders, cell gives one random value per cell.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Cellular noise.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `scale` | int | 6 | 1..=64 | Cells per tile. |
| `seed` | int | 1 | 0..=1000000 | Random seed. |
| `jitter` | float | 0.9 | 0..=1 | Feature point jitter inside each cell. |
| `mode` | enum | f1 | f1, f2-f1, cell | Cellular output mode. |
| `contrast` | float | 1.2 | 0.1..=4 | Contrast around 0.5. |

### `fbm`

Fractal Brownian motion from periodic Perlin octaves. Each octave doubles the period, so the sum stays seamless.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - fBm noise.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `scale` | int | 4 | 1..=64 | Base period in cells per tile. |
| `octaves` | int | 5 | 1..=10 | Number of octaves. |
| `gain` | float | 0.5 | 0..=1 | Amplitude gain per octave. |
| `seed` | int | 1 | 0..=1000000 | Random seed. |
| `contrast` | float | 1.4 | 0.1..=4 | Contrast around 0.5. |

### `ridged`

Ridged multifractal noise built from periodic Perlin octaves. Produces sharp crests useful for rock cracks and veins.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Ridged noise.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `scale` | int | 4 | 1..=64 | Base period in cells per tile. |
| `octaves` | int | 5 | 1..=10 | Number of octaves. |
| `gain` | float | 0.5 | 0..=1 | Amplitude gain per octave. |
| `seed` | int | 1 | 0..=1000000 | Random seed. |
| `contrast` | float | 1.4 | 0.1..=4 | Contrast around 0.5. |

### `turbulence`

Turbulence noise: sum of absolute periodic Perlin octaves. Softer and cloudier than ridged noise.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Turbulence noise.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `scale` | int | 4 | 1..=64 | Base period in cells per tile. |
| `octaves` | int | 5 | 1..=10 | Number of octaves. |
| `gain` | float | 0.5 | 0..=1 | Amplitude gain per octave. |
| `seed` | int | 1 | 0..=1000000 | Random seed. |
| `contrast` | float | 1.4 | 0.1..=4 | Contrast around 0.5. |

### `clouds`

Soft billowy fractal clouds from absolute periodic Perlin octaves.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Cloud noise.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `scale` | int | 3 | 1..=64 | Base period in cells per tile. |
| `octaves` | int | 6 | 1..=10 | Number of octaves. |
| `gain` | float | 0.55 | 0..=1 | Amplitude gain per octave. |
| `seed` | int | 1 | 0..=1000000 | Random seed. |
| `contrast` | float | 1.3 | 0.1..=4 | Contrast around 0.5. |

### `wave`

Seamless directional wave with optional periodic Perlin distortion. The direction is quantised to an integer lattice vector so the stripe pattern tiles exactly.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Wave value.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `frequency` | int | 8 | 1..=32 | Wave cycles per tile. |
| `angle` | float | 0 | 0..=360 | Wave direction in degrees. |
| `phase` | float | 0 | 0..=1 | Phase offset in cycles. |
| `wave_type` | enum | sine | sine, triangle, saw | Wave shape. |
| `warp` | float | 0 | 0..=1 | Distortion amount from periodic Perlin noise. |
| `warp_scale` | int | 4 | 1..=32 | Period of the distortion noise. |
| `seed` | int | 1 | 0..=1000000 | Seed for distortion noise. |

## Filters

### `blur`

Gaussian blur with wrap-around sampling. Radius is measured in pixels at 512 px and scales with the render resolution.

**Inputs:**

- `in` (`gray`) - Image to blur.

**Outputs:**

- `out` (`gray`) - Blurred image.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `radius` | float | 4 | 0.1..=128 | Blur radius in pixels at 512 px. |

### `directional_blur`

Directional blur along an angle with wrap-around sampling. Useful for brushed metal and motion streaks.

**Inputs:**

- `in` (`gray`) - Image to blur.

**Outputs:**

- `out` (`gray`) - Streaked image.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `radius` | float | 8 | 0.1..=128 | Half-length of the blur streak in pixels at 512 px. |
| `angle` | float | 0 | 0..=360 | Streak direction in degrees. |
| `samples` | int | 17 | 2..=65 | Number of taps along the streak. |

### `sharpen`

Unsharp mask: adds a scaled high-pass signal to the input. Wraps at the edges.

**Inputs:**

- `in` (`gray`) - Image to sharpen.

**Outputs:**

- `out` (`gray`) - Sharpened image.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `amount` | float | 1 | 0..=4 | Sharpening strength. |
| `radius` | float | 2 | 0.1..=64 | Radius of the blur used for the unsharp mask, in pixels at 512 px. |

### `high_pass`

High-pass filter: input minus a wrapped Gaussian blur, centred at 0.5. Good for extracting detail or building cavity masks.

**Inputs:**

- `in` (`gray`) - Image to filter.

**Outputs:**

- `out` (`gray`) - High-pass result centred at 0.5.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `radius` | float | 8 | 0.1..=128 | Blur radius in pixels at 512 px. |
| `intensity` | float | 1 | 0..=4 | Gain of the extracted detail. |

### `emboss`

Directional emboss: lights the slopes of the input from an angle using wrapped Sobel derivatives.

**Inputs:**

- `in` (`gray`) - Height or mask to emboss.

**Outputs:**

- `out` (`gray`) - Lit slope map.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `angle` | float | 315 | 0..=360 | Light direction in degrees (0 = from the right, 90 = from below). |
| `strength` | float | 2 | 0.1..=8 | Slope gain. |

### `edge_detect`

Edge detection with wrapped Sobel gradient magnitude or a Laplacian. Bright where the input changes quickly.

**Inputs:**

- `in` (`gray`) - Image to inspect.

**Outputs:**

- `out` (`gray`) - Edge strength.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `mode` | enum | sobel | sobel, laplacian | Edge detector. |
| `strength` | float | 2 | 0.1..=8 | Edge gain. |

## Adjustments

### `levels`

Remaps input levels with gamma and output range, like a classic levels adjustment.

**Inputs:**

- `in` (`gray`) - Input value.

**Outputs:**

- `out` (`gray`) - Remapped value.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `in_low` | float | 0 | 0..=1 | Input black point. |
| `in_high` | float | 1 | 0..=1 | Input white point. |
| `gamma` | float | 1 | 0.1..=10 | Gamma. Values above 1 brighten midtones. |
| `out_low` | float | 0 | 0..=1 | Output black point. |
| `out_high` | float | 1 | 0..=1 | Output white point. |

### `brightness_contrast`

Adjusts brightness and contrast around mid-grey.

**Inputs:**

- `in` (`gray`) - Input value.

**Outputs:**

- `out` (`gray`) - Adjusted value.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `brightness` | float | 0 | -1..=1 | Brightness offset. |
| `contrast` | float | 1 | 0..=4 | Contrast multiplier around 0.5. |

### `invert`

Inverts grayscale values: output = 1 - input.

**Inputs:**

- `in` (`gray`) - Input value.

**Outputs:**

- `out` (`gray`) - Inverted value.

**Parameters:** none

### `threshold`

Hard or soft threshold. Inputs above the threshold become 1, below become 0.

**Inputs:**

- `in` (`gray`) - Input value.

**Outputs:**

- `out` (`gray`) - Thresholded mask.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `threshold` | float | 0.5 | 0..=1 | Threshold level. |
| `softness` | float | 0.02 | 0..=0.5 | Half-width of the smooth transition; 0 gives a hard step. |

### `curve`

Maps input through a smooth curve defined by control points in 0..1. Format: x,y;x,y;...

**Inputs:**

- `in` (`gray`) - Input value.

**Outputs:**

- `out` (`gray`) - Curve-mapped value.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `points` | text | `0,0;0.25,0.2;0.5,0.5;0.75,0.8;1,1` | text | Control points as x,y pairs separated by semicolons. |
| `strength` | float | 1 | 0..=1 | Blend between the input (0) and the curve (1). |

### `gradient_map`

Maps grayscale luminance to colour through a multi-stop gradient. Stops use position:#rrggbb separated by semicolons; interpolation is linear.

**Inputs:**

- `in` (`gray`) - Input value.

**Outputs:**

- `out` (`color`) - Mapped colour.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `stops` | text | `0:#000000;1:#ffffff` | text | Gradient stops as position:#rrggbb pairs separated by semicolons. |

### `posterize`

Quantises grayscale into a fixed number of evenly spaced steps.

**Inputs:**

- `in` (`gray`) - Input value.

**Outputs:**

- `out` (`gray`) - Posterised value.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `steps` | int | 6 | 2..=64 | Number of output levels. |

## Operations

### `blend`

Colour blend of two colour inputs with an optional grayscale mask. Modes: mix, add, multiply, screen, overlay, subtract, difference, min, max, darken, lighten, soft_light, hard_light. Gray inputs are promoted.

**Inputs:**

- `a` (`color`) - Base colour.
- `b` (`color`) - Blend colour.
- `mask` (`gray`, optional) - Optional per-pixel blend amount; unconnected means full strength.

**Outputs:**

- `out` (`color`) - Blended colour.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `mode` | enum | mix | mix, add, multiply, screen, overlay, subtract, difference, min, max, darken, lighten, soft_light, hard_light | Blend mode. |
| `opacity` | float | 1 | 0..=1 | Blend strength before the mask. |

### `blend_gray`

Grayscale blend with an optional mask, using the same modes as the colour blend. Use it to combine heights, masks and PBR channels.

**Inputs:**

- `a` (`gray`) - Base value.
- `b` (`gray`) - Blend value.
- `mask` (`gray`, optional) - Optional per-pixel blend amount; unconnected means full strength.

**Outputs:**

- `out` (`gray`) - Blended value.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `mode` | enum | mix | mix, add, multiply, screen, overlay, subtract, difference, min, max, darken, lighten, soft_light, hard_light | Blend mode. |
| `opacity` | float | 1 | 0..=1 | Blend strength before the mask. |

### `warp`

Warp a grayscale image using one or two wrapped displacement maps. Displacement is (map - 0.5) * amount * 2 in tile units. Without warp_y the warp_x map is sampled transposed as the vertical field.

**Inputs:**

- `image` (`gray`) - Image to warp.
- `warp_x` (`gray`) - Horizontal displacement field.
- `warp_y` (`gray`, optional) - Optional vertical displacement field.

**Outputs:**

- `out` (`gray`) - Warped image.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `amount` | float | 0.05 | 0..=0.5 | Displacement amount in tile units. |

### `warp_color`

Colour version of the warp operation. Uses the same wrapped displacement fields as the grayscale warp.

**Inputs:**

- `image` (`color`) - Colour image to warp.
- `warp_x` (`gray`) - Horizontal displacement field.
- `warp_y` (`gray`, optional) - Optional vertical displacement field.

**Outputs:**

- `out` (`color`) - Warped colour.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `amount` | float | 0.05 | 0..=0.5 | Displacement amount in tile units. |

### `directional_warp`

Displaces a grayscale image along one direction by an amount taken from a grayscale field. Wraps at the tile edges.

**Inputs:**

- `image` (`gray`) - Image to warp.
- `warp_map` (`gray`) - Displacement field.

**Outputs:**

- `out` (`gray`) - Warped image.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `strength` | float | 0.1 | 0..=1 | Maximum displacement in tile units. |
| `angle` | float | 0 | 0..=360 | Direction of displacement in degrees. |

### `tile_sampler`

Repeats a tileable colour image over a grid and randomly rotates, flips and shifts each copy. Because every transform is a wrap-preserving symmetry of the tile, the result stays seamless.

**Inputs:**

- `image` (`color`) - Tileable colour image to repeat.

**Outputs:**

- `out` (`color`) - Tiled and varied colour.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `repeat_x` | int | 2 | 1..=8 | Copies across. |
| `repeat_y` | int | 2 | 1..=8 | Copies down. |
| `offset_x` | float | 0 | 0..=1 | Shared offset of the source tile. |
| `offset_y` | float | 0 | 0..=1 | Shared offset of the source tile. |
| `variation` | float | 0.2 | 0..=1 | Per-copy brightness and hue variation. |
| `rotate` | bool | true | true or false | Allow random 90 degree rotations. |
| `flip` | bool | true | true or false | Allow random mirroring. |
| `seed` | int | 1 | 0..=1000000 | Seed for per-copy variation. |

### `transform`

Colour image transform with wrapped sampling: scale, rotate and offset. Because sampling wraps in both axes, any transform of a seamless image stays seamless.

**Inputs:**

- `image` (`color`) - Colour image.

**Outputs:**

- `out` (`color`) - Transformed colour.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `scale_x` | float | 1 | 0.1..=8 | Horizontal scale. |
| `scale_y` | float | 1 | 0.1..=8 | Vertical scale. |
| `offset_x` | float | 0 | 0..=1 | Horizontal offset in tile units. |
| `offset_y` | float | 0 | 0..=1 | Vertical offset in tile units. |
| `angle` | float | 0 | -180..=180 | Rotation in degrees. |

## Color

### `hsv`

Shifts hue and scales saturation and value in HSV space. Gray inputs are promoted to colour.

**Inputs:**

- `in` (`color`) - Input colour.

**Outputs:**

- `out` (`color`) - Adjusted colour.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `hue` | float | 0 | -180..=180 | Hue rotation in degrees. |
| `saturation` | float | 1 | 0..=3 | Saturation multiplier. |
| `value` | float | 1 | 0..=3 | Value multiplier. |

### `color_ramp`

Maps grayscale to colour through a multi-stop gradient with linear, smooth or stepped interpolation.

**Inputs:**

- `in` (`gray`) - Input value.

**Outputs:**

- `out` (`color`) - Ramped colour.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `stops` | text | `0:#000000;1:#ffffff` | text | Gradient stops as position:#rrggbb pairs separated by semicolons. |
| `mode` | enum | smooth | linear, smooth, step | Interpolation between stops. |

## PBR and output

### `pbr_base_color`

Output marker for a base colour map in a graph that does not use a material node. Prefer the material node, which gathers the full set.

**Inputs:**

- `in` (`color`) - Final base colour.

**Outputs:** none (terminal output node)

**Parameters:** none

### `pbr_height`

Output marker for the height map in a graph without a material node.

**Inputs:**

- `in` (`gray`) - Final height.

**Outputs:** none (terminal output node)

**Parameters:** none

### `pbr_normal`

Builds a tangent-space normal map from a height map. Output uses the OpenGL convention (green points up, +Y). Export flips green for DirectX.

**Inputs:**

- `height` (`gray`) - Height field.

**Outputs:**

- `normal` (`color`) - Tangent-space normal map encoded in RGB 0..1.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `strength` | float | 3 | 0.1..=16 | Normal strength from height slope. |

### `pbr_roughness`

Output marker for the roughness map in a graph without a material node.

**Inputs:**

- `in` (`gray`) - Final roughness.

**Outputs:** none (terminal output node)

**Parameters:** none

### `pbr_metallic`

Output marker for the metallic map in a graph without a material node.

**Inputs:**

- `in` (`gray`) - Final metallic mask.

**Outputs:** none (terminal output node)

**Parameters:** none

### `pbr_ao`

Output marker for the ambient occlusion map in a graph without a material node.

**Inputs:**

- `in` (`gray`) - Final ambient occlusion.

**Outputs:** none (terminal output node)

**Parameters:** none

### `ambient_occlusion`

Derives ambient occlusion from a height field: concave areas where a wrapped blur is higher than the height are darkened. A cheap, effective cavity AO.

**Inputs:**

- `height` (`gray`) - Height field.

**Outputs:**

- `out` (`gray`) - Ambient occlusion, 1 = open, darker = occluded.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `radius` | float | 8 | 1..=128 | Blur radius in pixels at 512 px. |
| `intensity` | float | 3 | 0.1..=16 | Darkening strength in concave areas. |

### `material`

Master PBR output. Gathers base colour, height, roughness, metallic and ambient occlusion; if normal is left unconnected it is generated from height. Also packs ORM: R = AO, G = roughness, B = metallic. When present it is the map set used for export.

**Inputs:**

- `base_color` (`color`) - Base colour (sRGB).
- `height` (`gray`) - Height field.
- `normal` (`color`, optional) - Optional tangent-space normal (OpenGL convention). Generated from height when omitted.
- `roughness` (`gray`) - Roughness 0..1.
- `metallic` (`gray`) - Metallic 0..1.
- `ao` (`gray`) - Ambient occlusion 0..1.

**Outputs:**

- `base_color` (`color`) - Base colour.
- `height` (`gray`) - Height.
- `normal` (`color`) - Tangent-space normal (OpenGL convention).
- `roughness` (`gray`) - Roughness.
- `metallic` (`gray`) - Metallic.
- `ao` (`gray`) - Ambient occlusion.
- `packed_orm` (`color`) - Packed map: R = AO, G = roughness, B = metallic.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `normal_strength` | float | 4 | 0.1..=16 | Strength used when the normal is generated from height. |
