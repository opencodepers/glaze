# Glaze node reference

Generated from the `glaze-core` node registry for Glaze v3.9.0. Do not edit by hand; run `scripts/gen-nodes-doc.sh`.

The library has **123 node types** in eight categories. Port types are `gray` (single channel linear data) and `color` (RGB). A `gray` output can connect to a `color` input (it is promoted by replication); a `color` output cannot connect to a `gray` input.

All generators tile on the unit square. Pixel-sized parameters (blur radii, AO radius) are specified at 512 px and scaled to the render resolution.

## Contents

- [Generators](#generators)
- [Masks](#masks)
- [Filters](#filters)
- [Adjustments](#adjustments)
- [Operations](#operations)
- [Color](#color)
- [Post](#post)
- [PBR and output](#pbr-and-output)

## Generators

### `image`

Image input: loads a PNG, TIFF or EXR file from disk and samples it as a tileable colour or grayscale source. Reads 8-bit and 16-bit PNG and TIFF files (grayscale, RGB or RGBA) and half-float or float OpenEXR files. color_space=srgb (default) treats the stored RGB values as sRGB-encoded colour; color_space=linear treats them as linear light and converts them into the sRGB-encoded colour space Glaze colour nodes use. The gray output is always linear. wrap=tile (default) repeats the image seamlessly outside 0..1; wrap=clamp holds the edge pixels. Since v2.6.0 a relative path resolves against the folder of the project file first, then falls back to the current working directory; saving a project rewrites absolute paths inside the project folder to relative paths, and existing absolute paths migrate losslessly. One decode cache is shared by every image node in an evaluation run, so repeated use of the same file decodes it once per run. An empty path renders a neutral grey placeholder; a missing file is an evaluation error that names the node and the path (resolved and raw) (FBX is not an image format and is not supported).

**Inputs:** none

**Outputs:**

- `color` (`color`) - Colour image (sRGB-encoded RGB, alpha preserved).
- `gray` (`gray`) - Linear grayscale version (Rec. 709 luma of the linear colour).
- `alpha` (`gray`) - Alpha channel; 1.0 for files without alpha.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `path` | text | `` | text | Path to a PNG, TIFF or EXR image file. Empty renders a neutral grey placeholder. |
| `color_space` | enum | srgb | srgb, linear | How to interpret RGB values read from the file: srgb (default) or linear light. |
| `wrap` | enum | tile | tile, clamp | Sampling outside 0..1: tile wraps seamlessly (default), clamp holds edge pixels. |

**Example:** `{"id":"tex","type":"image","params":{"path":"images/albedo.png","color_space":"srgb","wrap":"tile"}}`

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

### `tile_generator`

Tile generator: a seamless grid of tiles where every tile gets its own colour between two colours, its own random rotation, scale and optional position offset, with gaps and rounded corners. Outputs both the coloured tile surface and the tile mask.

**Inputs:** none

**Outputs:**

- `color` (`color`) - Coloured tiles over a dark mortar background.
- `mask` (`gray`) - Tile mask, 1 on a tile and 0 in the gap.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `rows` | int | 6 | 1..=32 | Tile rows. |
| `cols` | int | 6 | 1..=32 | Tile columns. |
| `gap` | float | 0.08 | 0..=0.5 | Mortar gap as a fraction of the tile cell. |
| `roundness` | float | 0.12 | 0..=0.5 | Corner radius as a fraction of the tile cell. |
| `rotation` | float | 25 | 0..=180 | Maximum random rotation per tile in degrees. |
| `scale_variation` | float | 0.2 | 0..=0.8 | Random size reduction per tile. |
| `offset_variation` | float | 0 | 0..=0.5 | Maximum random position offset per tile as a fraction of the tile cell. |
| `color_a` | color | #d8c6a4 | #rrggbb | First tile colour. |
| `color_b` | color | #5f7f86 | #rrggbb | Second tile colour. |
| `variation` | float | 0.35 | 0..=1 | Per-tile brightness and hue variation. |
| `seed` | int | 1 | 0..=1000000 | Seed for per-tile randomness. |

**Example:** `{"id":"tiles","type":"tile_generator","params":{"rows":6,"cols":6,"rotation":25,"offset_variation":0.08,"color_a":"#d8c6a4","color_b":"#5f7f86"}}`

### `shape_curve`

Curve shape node: sums one or more closed cubic bezier shapes and thresholds the sum into a mask. Shapes use editable control points. Format: one or more shapes separated by '|', each shape is a closed loop of x,y anchor points separated by ';'. Anchors are joined by smooth cubic bezier segments.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Thresholded shape mask, 1 inside the summed shapes.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `shapes` | text | `0.24,0.5;0.24,0.28;0.52,0.28;0.52,0.5;0.52,0.72;0.24,0.72|0.44,0.56;0.44,0.34;0.80,0.34;0.80,0.56;0.80,0.78;0.44,0.78` | text | Closed bezier shapes as anchor points: shapes separated by '|', anchors as x,y pairs separated by ';'. |
| `threshold` | float | 0.5 | 0..=4 | Sum level where the output switches on. Overlapping shapes add up. |
| `softness` | float | 0.02 | 0..=0.5 | Half-width of the smooth transition around the threshold. |

**Example:** `{"id":"curve_shape","type":"shape_curve","params":{"shapes":"0.24,0.5;0.24,0.28;0.52,0.28;0.52,0.5;0.52,0.72;0.24,0.72|0.44,0.56;0.44,0.34;0.80,0.34;0.80,0.56;0.80,0.78;0.44,0.78","threshold":0.5,"softness":0.02}}`

### `flood_fill`

Flood fill: grows regions from seed points across connected pixels inside a colour tolerance and fills each region with one colour. Seeds use tile coordinates as x,y pairs separated by semicolons. Outputs the filled colour image and a region mask.

**Inputs:**

- `in` (`color`) - Source image to fill.

**Outputs:**

- `color` (`color`) - Source image with filled regions.
- `mask` (`gray`) - Region mask, 1 where a seed filled the pixel.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `seeds` | text | `0.2,0.2;0.8,0.3;0.3,0.8;0.75,0.75` | text | Seed positions as x,y pairs separated by semicolons. |
| `tolerance` | float | 0.12 | 0..=1 | Maximum per-channel colour difference from the seed colour. |
| `color` | color | #b8503a | #rrggbb | Fill colour. |
| `opacity` | float | 0.85 | 0..=1 | Blend amount between the source colour and the fill colour. |

**Example:** `{"id":"flood","type":"flood_fill","params":{"seeds":"0.2,0.2;0.8,0.3;0.3,0.8;0.75,0.75","tolerance":0.12,"color":"#b8503a","opacity":0.85}}`

### `flood_fill_random`

Flood fill random: places random seed points on a jittered grid, grows each region inside a colour tolerance, and fills regions with colours mixed between two colours plus brightness variation. Outputs the filled colour image and a region mask.

**Inputs:**

- `in` (`color`) - Source image to fill.

**Outputs:**

- `color` (`color`) - Source image with filled regions.
- `mask` (`gray`) - Region mask, 1 where a seed filled the pixel.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `count` | int | 8 | 1..=64 | Number of random seeds. |
| `jitter` | float | 0.8 | 0..=1 | Random position variation of each seed inside its grid cell. |
| `tolerance` | float | 0.12 | 0..=1 | Maximum per-channel colour difference from the seed colour. |
| `color_a` | color | #d9a15b | #rrggbb | First fill colour. |
| `color_b` | color | #3c7a89 | #rrggbb | Second fill colour. |
| `variation` | float | 0.35 | 0..=1 | Per-region colour blend and brightness variation. |
| `opacity` | float | 0.85 | 0..=1 | Blend amount between the source colour and the fill colour. |
| `seed` | int | 1 | 0..=1000000 | Seed for random seed positions and colours. |

**Example:** `{"id":"flood_random","type":"flood_fill_random","params":{"count":8,"jitter":0.8,"tolerance":0.12,"color_a":"#d9a15b","color_b":"#3c7a89","variation":0.35,"opacity":0.85,"seed":1}}`

### `scatter_points`

Scatters coloured dots, squares, diamonds or stars on a periodic jittered grid of points. Each point gets its own colour, size and shape orientation. Outputs colour and a gray point mask.

**Inputs:** none

**Outputs:**

- `color` (`color`) - Scattered points on a dark background.
- `mask` (`gray`) - Point mask, 1 inside a point.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `scale` | int | 8 | 1..=64 | Grid cells per tile. |
| `jitter` | float | 0.9 | 0..=1 | Point jitter inside each cell. |
| `radius` | float | 0.12 | 0.01..=0.5 | Point radius in cell units. |
| `radius_variation` | float | 0.5 | 0..=1 | Random radius variation per point. |
| `softness` | float | 0.08 | 0..=0.5 | Edge softness as a fraction of the point radius. |
| `shape` | enum | circle | circle, square, diamond, star | Point shape. |
| `color_a` | color | #f0e2c0 | #rrggbb | First point colour. |
| `color_b` | color | #8a6a44 | #rrggbb | Second point colour. |
| `variation` | float | 0.4 | 0..=1 | Per-point colour and brightness variation. |
| `seed` | int | 1 | 0..=1000000 | Seed for point placement and colour. |

**Example:** `{"id":"dots","type":"scatter_points","params":{"scale":8,"radius":0.12,"shape":"circle","seed":3}}`

### `scatter_splines`

Scatters coloured dots along a family of wrapped wavy splines. Each spline is a periodic sine curve; dots are placed at jittered spacing along it and kept or dropped by density. Outputs colour and a gray dot mask.

**Inputs:** none

**Outputs:**

- `color` (`color`) - Dots scattered along the splines.
- `mask` (`gray`) - Dot mask, 1 inside a dot.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `lines` | int | 3 | 1..=16 | Number of horizontal wavy splines. |
| `amplitude` | float | 0.14 | 0..=0.45 | Wave amplitude of each spline in tile units. |
| `frequency` | int | 1 | 1..=8 | Wave cycles across the tile. |
| `spacing` | float | 0.14 | 0.02..=0.5 | Dot spacing along the spline in tile units. |
| `width` | float | 0.018 | 0.002..=0.1 | Dot radius in tile units. |
| `jitter` | float | 0.5 | 0..=1 | Random jitter of dot position and size. |
| `density` | float | 0.75 | 0..=1 | Fraction of spacing slots that keep a dot. |
| `color_a` | color | #e6d8b8 | #rrggbb | First dot colour. |
| `color_b` | color | #7a8e6a | #rrggbb | Second dot colour. |
| `variation` | float | 0.4 | 0..=1 | Per-dot colour and brightness variation. |
| `seed` | int | 1 | 0..=1000000 | Seed for spline phase and dots. |

**Example:** `{"id":"drops","type":"scatter_splines","params":{"lines":3,"amplitude":0.14,"spacing":0.14,"density":0.75}}`

### `splatter_circular`

Splatter circular: scatters coloured shapes in concentric rings around the tile centre, like a radial splatter pattern. Count, rings, radius, shape, size, jitter, softness, colours and variation control the layout. Shapes wrap across the tile edges, so the output tiles exactly. Outputs colour and a gray shape mask.

**Inputs:** none

**Outputs:**

- `color` (`color`) - Circular splatter shapes on a dark background.
- `mask` (`gray`) - Shape mask, 1 inside a shape.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `count` | int | 24 | 1..=256 | Total number of shapes placed on the rings. |
| `rings` | int | 3 | 1..=8 | Number of concentric rings. |
| `radius` | float | 0.42 | 0.05..=0.5 | Outer radius of the rings in tile units. |
| `shape` | enum | circle | circle, square, diamond, star | Shape placed at each ring point. |
| `size` | float | 0.035 | 0.005..=0.2 | Shape radius in tile units. |
| `jitter` | float | 0.35 | 0..=1 | Random angle, radius and size jitter per shape. |
| `softness` | float | 0.1 | 0..=0.5 | Edge softness as a fraction of the shape radius. |
| `color_a` | color | #f0e2c0 | #rrggbb | First shape colour. |
| `color_b` | color | #8a6a44 | #rrggbb | Second shape colour. |
| `variation` | float | 0.4 | 0..=1 | Per-shape colour blend and brightness variation. |
| `seed` | int | 1 | 0..=1000000 | Seed for ring placement and colour. |

**Example:** `{"id":"rings","type":"splatter_circular","params":{"count":24,"rings":3,"radius":0.42,"shape":"circle","size":0.035,"jitter":0.35,"seed":1}}`

### `splatter`

Organic paint or mud splatter: every periodic cell holds one stretched main blob and two small satellite drops that merge smoothly. Outputs colour and a gray splatter mask.

**Inputs:** none

**Outputs:**

- `color` (`color`) - Splatter blobs on a dark background.
- `mask` (`gray`) - Splatter mask, 1 inside a blob.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `scale` | int | 5 | 1..=32 | Cells per tile. |
| `jitter` | float | 0.8 | 0..=1 | Blob centre jitter inside each cell. |
| `radius` | float | 0.28 | 0.05..=0.6 | Main blob radius in cell units. |
| `softness` | float | 0.12 | 0..=0.5 | Edge softness. |
| `stretch` | float | 0.3 | 0..=0.8 | Random elongation of blobs. |
| `color_a` | color | #d8c8a8 | #rrggbb | First splatter colour. |
| `color_b` | color | #6e5a40 | #rrggbb | Second splatter colour. |
| `variation` | float | 0.5 | 0..=1 | Per-blob colour and brightness variation. |
| `seed` | int | 1 | 0..=1000000 | Seed for blob placement. |

**Example:** `{"id":"mud","type":"splatter","params":{"scale":5,"radius":0.28,"stretch":0.3,"seed":7}}`

### `starburst`

Seamless grid of pointed starbursts. Each cell gets a random rotation and colour; the star radius follows a cosine lobe pattern with a configurable inner radius and point count. Outputs colour and a gray star mask.

**Inputs:** none

**Outputs:**

- `color` (`color`) - Starbursts on a dark background.
- `mask` (`gray`) - Star mask, 1 inside a star.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `repeat_x` | int | 4 | 1..=12 | Stars per row. |
| `repeat_y` | int | 4 | 1..=12 | Stars per column. |
| `points` | int | 8 | 3..=16 | Number of star points. |
| `size` | float | 0.8 | 0.1..=1 | Star radius as a fraction of the cell. |
| `inner` | float | 0.35 | 0..=0.9 | Inner radius ratio between the points. |
| `rotation` | float | 0 | 0..=180 | Maximum random rotation per star in degrees. |
| `softness` | float | 0.05 | 0..=0.5 | Edge softness as a fraction of the star radius. |
| `color_a` | color | #f4e2a8 | #rrggbb | First star colour. |
| `color_b` | color | #c8903c | #rrggbb | Second star colour. |
| `variation` | float | 0.4 | 0..=1 | Per-star colour and brightness variation. |
| `seed` | int | 1 | 0..=1000000 | Seed for star rotation and colour. |

**Example:** `{"id":"stars","type":"starburst","params":{"repeat_x":4,"repeat_y":4,"points":8,"size":0.8}}`

### `pavement`

Irregular flagstone pavement from jittered periodic cells. Squareness blends round Voronoi cobbles with boxy flagstones; joints sit at height 0 with a soft bevel and per-stone height and colour variation. Outputs height, colour and stone mask.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Stone height mask with joints at 0.
- `color` (`color`) - Per-stone colour with dark joints.
- `mask` (`gray`) - Stone mask, 1 on a stone.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `scale` | int | 6 | 1..=32 | Stone cells per tile. |
| `jitter` | float | 0.65 | 0..=1 | Feature point jitter inside each cell. |
| `squareness` | float | 0.6 | 0..=1 | Blend between round (0) and boxy (1) stones. |
| `gap` | float | 0.05 | 0..=0.5 | Joint half-width. |
| `bevel` | float | 0.08 | 0.001..=0.5 | Bevel width from joint to stone top. |
| `variation` | float | 0.3 | 0..=1 | Per-stone height variation. |
| `color_a` | color | #9a9284 | #rrggbb | First stone colour. |
| `color_b` | color | #6a6258 | #rrggbb | Second stone colour. |
| `color_variation` | float | 0.4 | 0..=1 | Per-stone colour variation. |
| `seed` | int | 1 | 0..=1000000 | Seed for stone layout. |

**Example:** `{"id":"slabs","type":"pavement","params":{"scale":6,"squareness":0.6,"gap":0.05,"seed":2}}`

### `brick_variants`

Brick bond with irregular row heights and brick widths: every row gets a random height and every brick a random width, with per-brick colour and height variation. Offsets odd rows for a running bond. Outputs height and colour.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Brick height mask with mortar at 0.
- `color` (`color`) - Per-brick colour with dark mortar.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `rows` | int | 8 | 1..=32 | Brick rows. |
| `cols` | int | 4 | 1..=32 | Average bricks per row. |
| `offset` | float | 0.5 | 0..=1 | Horizontal shift of odd rows as a fraction of the tile. |
| `row_variation` | float | 0.25 | 0..=0.5 | Random row height variation. |
| `col_variation` | float | 0.35 | 0..=0.5 | Random brick width variation. |
| `gap` | float | 0.07 | 0..=0.5 | Mortar half-gap. |
| `bevel` | float | 0.08 | 0.001..=0.5 | Bevel width from mortar to brick top. |
| `variation` | float | 0.25 | 0..=1 | Per-brick height variation. |
| `color_a` | color | #b5674a | #rrggbb | First brick colour. |
| `color_b` | color | #7a4a3e | #rrggbb | Second brick colour. |
| `color_variation` | float | 0.5 | 0..=1 | Per-brick colour variation. |
| `seed` | int | 1 | 0..=1000000 | Seed for brick layout and colour. |

**Example:** `{"id":"bricks_irregular","type":"brick_variants","params":{"rows":8,"cols":4,"row_variation":0.25,"col_variation":0.35}}`

### `rounded_polygon`

Repeating grid of regular rounded polygons with a configurable side count. Outputs the filled shape mask and an outline band channel for borders and inlays.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Filled polygon mask, 1 inside.
- `edge` (`gray`) - Outline band inside the polygon edge.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `sides` | int | 6 | 3..=12 | Number of polygon sides. |
| `repeat_x` | int | 3 | 1..=16 | Polygons per row. |
| `repeat_y` | int | 3 | 1..=16 | Polygons per column. |
| `size` | float | 0.85 | 0.05..=1 | Polygon radius as a fraction of the cell. |
| `roundness` | float | 0.2 | 0..=0.45 | Corner rounding as a fraction of the cell. |
| `edge_width` | float | 0.12 | 0..=0.5 | Outline band width as a fraction of the polygon radius. |
| `softness` | float | 0.04 | 0..=0.5 | Edge softness as a fraction of the cell. |
| `rotation` | float | 0 | 0..=360 | Rotation in degrees inside each cell. |

**Example:** `{"id":"hexes","type":"rounded_polygon","params":{"sides":6,"repeat_x":3,"repeat_y":3,"roundness":0.2}}`

### `arcs`

Repeating grid of circular arcs with a start angle and sweep, thickness and soft ends. Outputs the arc fill mask and an outline band channel.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Arc fill mask, 1 inside the arc.
- `edge` (`gray`) - Outline band inside the arc edge.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `repeat_x` | int | 4 | 1..=16 | Arcs per row. |
| `repeat_y` | int | 4 | 1..=16 | Arcs per column. |
| `size` | float | 0.85 | 0.05..=1 | Arc radius as a fraction of the cell. |
| `thickness` | float | 0.22 | 0.02..=0.9 | Arc thickness as a fraction of the arc radius. |
| `start_angle` | float | 0 | 0..=360 | Start angle in degrees. |
| `sweep` | float | 240 | 1..=360 | Sweep angle in degrees. |
| `edge_width` | float | 0.2 | 0..=0.5 | Outline band width as a fraction of the arc thickness. |
| `softness` | float | 0.04 | 0..=0.5 | Edge softness as a fraction of the cell. |
| `rotation` | float | 0 | 0..=360 | Rotation in degrees inside each cell. |

**Example:** `{"id":"arcs","type":"arcs","params":{"repeat_x":4,"repeat_y":4,"sweep":240,"thickness":0.22}}`

### `rings`

Repeating grid of concentric rings. Outputs all rings, and splits them into even and odd ring channels so each set can feed a different colour, height or mask.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - All rings mask.
- `even` (`gray`) - Even ring index channel.
- `odd` (`gray`) - Odd ring index channel.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `repeat_x` | int | 3 | 1..=16 | Ring groups per row. |
| `repeat_y` | int | 3 | 1..=16 | Ring groups per column. |
| `rings` | int | 3 | 1..=8 | Number of concentric rings. |
| `size` | float | 0.9 | 0.05..=1 | Outer radius as a fraction of the cell. |
| `thickness` | float | 0.42 | 0.02..=0.95 | Ring thickness as a fraction of the ring spacing. |
| `softness` | float | 0.04 | 0..=0.5 | Edge softness as a fraction of the cell. |
| `rotation` | float | 0 | 0..=360 | Rotation in degrees inside each cell. |

**Example:** `{"id":"rings","type":"rings","params":{"repeat_x":3,"repeat_y":3,"rings":3,"thickness":0.42}}`

### `spline`

Spline stroke generator: draws a smooth periodic Catmull-Rom curve through the given points and outputs a soft grayscale stroke mask. Distance wraps in both axes, so the stroke tiles seamlessly across the edges.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Spline stroke mask, 1 on the stroke.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `points` | text | `0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42` | text | Curve control points as x,y pairs separated by semicolons (at least two points). |
| `width` | float | 0.06 | 0.005..=0.5 | Stroke half-width in tile units. |
| `softness` | float | 0.03 | 0.001..=0.5 | Soft edge falloff beyond the stroke half-width. |
| `samples` | int | 64 | 8..=256 | Polyline samples used to approximate the curve. |

**Example:** `{"id":"stroke","type":"spline","params":{"points":"0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42","width":0.06,"softness":0.03,"samples":64}}`

### `polygon`

Repeating grid of regular n-gon shapes with per-cell random rotation and scale variation. Outputs a soft filled polygon mask and tiles seamlessly.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Filled polygon mask, 1 inside.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `cols` | int | 4 | 1..=32 | Polygon columns per tile. |
| `rows` | int | 4 | 1..=32 | Polygon rows per tile. |
| `sides` | int | 6 | 3..=16 | Number of polygon sides. |
| `radius` | float | 0.38 | 0.05..=0.5 | Polygon radius as a fraction of the cell. |
| `rotation` | float | 0 | 0..=360 | Base rotation in degrees. |
| `softness` | float | 0.02 | 0.001..=0.5 | Edge softness in tile units. |
| `variation` | float | 0 | 0..=0.5 | Per-cell random rotation and scale variation. |
| `seed` | int | 1 | 0..=1000000 | Seed for per-cell random rotation and scale. |

**Example:** `{"id":"hexes","type":"polygon","params":{"cols":4,"rows":4,"sides":6,"radius":0.38,"rotation":0,"softness":0.02,"variation":0.15}}`

### `curve_gradient`

Curve gradient: a seamless gradient along an integer lattice direction whose profile comes from an editable curve. The curve maps gradient position (x) to output value (y). Mirror mode folds the gradient into a smooth triangle so the tile stays seamless with any curve; repeat mode wraps the curve directly and is seamless when both endpoints match.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Curve-driven gradient value.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `curve` | text | `0,0;0.25,0.12;0.5,0.5;0.75,0.88;1,1` | text | Curve control points as x,y pairs in 0..1 separated by semicolons. |
| `angle` | float | 0 | 0..=360 | Direction in degrees. It is rounded to the nearest lattice direction for the chosen repeat. |
| `repeat` | int | 1 | 1..=16 | Number of full gradient cycles across the tile. |
| `phase` | float | 0 | 0..=1 | Phase offset in cycles. |
| `mode` | enum | mirror | mirror, repeat | How the curve is applied: mirror folds the gradient into a triangle, repeat wraps it. |

**Example:** `{"id":"ramp","type":"curve_gradient","params":{"curve":"0,0;0.25,0.12;0.5,0.5;0.75,0.88;1,1","angle":0,"repeat":1,"mode":"mirror"}}`

### `shape_path`

Shape path: places evenly spaced copies of a circle, square, diamond or star along a smooth periodic Catmull-Rom spline path. Shapes wrap across the tile edges and can be jittered in position, size and rotation.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Shape mask, 1 inside a shape.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `path` | text | `0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42` | text | Path control points as x,y pairs separated by semicolons (at least two points). |
| `shape` | enum | circle | circle, square, diamond, star | Shape placed along the path. |
| `count` | int | 8 | 1..=64 | Number of shapes placed along the path. |
| `size` | float | 0.09 | 0.02..=0.5 | Shape radius in tile units. |
| `softness` | float | 0.02 | 0.001..=0.25 | Edge softness in tile units. |
| `jitter` | float | 0 | 0..=1 | Random position, size and rotation jitter per shape. |
| `rotation` | float | 0 | 0..=360 | Base shape rotation in degrees. |
| `start` | float | 0 | 0..=1 | Start position along the path as a fraction of the path length. |
| `seed` | int | 1 | 0..=1000000 | Seed for per-shape jitter. |
| `samples` | int | 96 | 8..=256 | Polyline samples used to approximate the path. |

**Example:** `{"id":"beads","type":"shape_path","params":{"path":"0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42","shape":"circle","count":8,"size":0.09,"jitter":0.2}}`

### `bezier_curve`

Cubic Bezier curve stroke generator: draws one cubic Bezier segment from four control points p0 to p3 and outputs a soft grayscale stroke mask. Distance wraps in both axes, so the stroke and its ends tile seamlessly across the edges.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Bezier stroke mask, 1 on the stroke.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `p0` | text | `0.10,0.50` | text | Start point as x,y in 0..1. |
| `p1` | text | `0.32,0.12` | text | First cubic Bezier control handle as x,y in 0..1. |
| `p2` | text | `0.68,0.88` | text | Second cubic Bezier control handle as x,y in 0..1. |
| `p3` | text | `0.90,0.50` | text | End point as x,y in 0..1. |
| `thickness` | float | 0.06 | 0.005..=0.5 | Stroke half-width in tile units. |
| `softness` | float | 0.03 | 0.001..=0.5 | Soft edge falloff beyond the stroke half-width. |
| `samples` | int | 64 | 8..=256 | Polyline samples used to approximate the Bezier curve. |

**Example:** `{"id":"bezier","type":"bezier_curve","params":{"p0":"0.10,0.50","p1":"0.32,0.12","p2":"0.68,0.88","p3":"0.90,0.50","thickness":0.05,"softness":0.03,"samples":64}}`

### `curve_spline`

Curve spline stroke generator: draws a smooth periodic Catmull-Rom curve through two to eight control points and outputs a soft grayscale stroke mask. Distance wraps in both axes, so the curve tiles seamlessly across the edges.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Curve stroke mask, 1 on the stroke.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `points` | text | `0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42` | text | Curve control points as x,y pairs separated by semicolons (two to eight points). |
| `thickness` | float | 0.06 | 0.005..=0.5 | Stroke half-width in tile units. |
| `softness` | float | 0.03 | 0.001..=0.5 | Soft edge falloff beyond the stroke half-width. |
| `samples` | int | 96 | 8..=256 | Polyline samples used to approximate the curve. |

**Example:** `{"id":"curve_stroke","type":"curve_spline","params":{"points":"0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42","thickness":0.05,"softness":0.03,"samples":96}}`

### `path_gradient`

Path gradient: a seamless grayscale gradient driven by a smooth path through control points. Modes: along grades by arc-length position on the path, distance grades by shortest distance to the path, x and y grade along the tile axes. A mirror fold keeps every mode seamless when the tile repeats.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Path-driven gradient value.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `points` | text | `0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42` | text | Path control points as x,y pairs separated by semicolons (two to eight points). |
| `mode` | enum | along | along, distance, x, y | Gradient mode: arc-length along the path, distance to the path, or tile axis x or y. |
| `phase` | float | 0 | 0..=1 | Phase offset in cycles. |
| `repeat` | int | 1 | 1..=8 | Number of gradient cycles across the tile or path. |
| `samples` | int | 128 | 8..=256 | Polyline samples used to approximate the path. |

**Example:** `{"id":"path_ramp","type":"path_gradient","params":{"points":"0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42","mode":"along","phase":0,"repeat":1,"samples":128}}`

### `path_scatter`

Path scatter: places evenly spaced circles, squares, diamonds or stars along a smooth periodic Catmull-Rom path through control points. Shapes wrap across the tile edges and can be jittered in position, size and rotation.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Scattered shape mask, 1 inside a shape.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `points` | text | `0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42` | text | Path control points as x,y pairs separated by semicolons (two to eight points). |
| `shape` | enum | circle | circle, square, diamond, star | Shape placed along the path. |
| `count` | int | 8 | 1..=64 | Number of shapes placed along the path. |
| `size` | float | 0.07 | 0.02..=0.5 | Shape radius in tile units. |
| `softness` | float | 0.02 | 0.001..=0.25 | Edge softness in tile units. |
| `jitter` | float | 0 | 0..=1 | Random position, size and rotation jitter per shape. |
| `rotation` | float | 0 | 0..=360 | Base shape rotation in degrees. |
| `start` | float | 0 | 0..=1 | Start position along the path as a fraction of the path length. |
| `seed` | int | 1 | 0..=1000000 | Seed for per-shape jitter. |
| `samples` | int | 96 | 8..=256 | Polyline samples used to approximate the path. |

**Example:** `{"id":"path_dots","type":"path_scatter","params":{"points":"0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42","shape":"circle","count":8,"size":0.07,"softness":0.02,"jitter":0.2,"seed":1}}`

### `graph_iterate`

Graph iterator: evaluates an embedded .glaze subgraph a fixed number of times and feeds each result into the next pass through the subgraph's `graph_input` node. The subgraph must contain one material node whose base colour is the iteration result. Outputs the final colour and its luminance. Use it for repeated feedback, cellular growth and recursive blending.

**Inputs:**

- `in` (`color`, optional) - Initial image fed into the first pass (optional; mid grey when unconnected).

**Outputs:**

- `out` (`gray`) - Luminance of the final iteration result.
- `color` (`color`) - Colour of the final iteration result.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `graph` | text | `` | text | Serialized .glaze project that holds the iterated subgraph; include a `graph_input` node for the previous result and one material node for the output. |
| `iterations` | int | 3 | 1..=32 | Number of times the embedded subgraph runs. |

**Example:** `{"id":"iterate","type":"graph_iterate","params":{"iterations":4,"graph":"<serialized .glaze project with a graph_input node>"}}`

### `scatter_shape`

Scatter over shape: places a chosen number of deterministic shapes inside the filled area of an input shape or mask. Candidate points are accepted only where the input mask is on; shapes wrap across the tile edges and can be jittered in position, size and rotation. Outputs the scattered shape mask and a per-shape coloured image.

**Inputs:**

- `shape` (`gray`) - Shape or mask that limits where shapes may be placed.

**Outputs:**

- `out` (`gray`) - Scattered shape mask, 1 inside a shape.
- `color` (`color`) - Per-shape colour over a dark background.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `count` | int | 24 | 1..=256 | Number of shapes to place inside the input mask. |
| `shape` | enum | circle | circle, square, diamond, star, triangle, hexagon | Shape kind to scatter. |
| `size` | float | 0.07 | 0.01..=0.4 | Shape radius in tile units. |
| `softness` | float | 0.02 | 0.001..=0.25 | Edge softness in tile units. |
| `jitter` | float | 0.45 | 0..=1 | Random position, size and rotation jitter per shape. |
| `rotation` | float | 0 | 0..=360 | Base shape rotation in degrees. |
| `color_a` | color | #f0d9a8 | #rrggbb | First shape colour. |
| `color_b` | color | #4f8a8b | #rrggbb | Second shape colour. |
| `variation` | float | 0.4 | 0..=1 | Per-shape colour blend and brightness variation. |
| `seed` | int | 1 | 0..=1000000 | Seed for placement, size, rotation and colour. |

**Example:** `{"id":"scatter","type":"scatter_shape","params":{"count":24,"shape":"circle","size":0.07,"jitter":0.45,"seed":1}}`

### `shape_ellipse`

Shape ellipse: repeating grid of etched ellipse primitives with configurable aspect ratio, rotation, edge softness and an outline band channel. Tiles seamlessly.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Filled ellipse mask, 1 inside.
- `edge` (`gray`) - Outline band inside the ellipse edge.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `repeat_x` | int | 3 | 1..=16 | Ellipses per row. |
| `repeat_y` | int | 3 | 1..=16 | Ellipses per column. |
| `size` | float | 0.8 | 0.05..=1 | Ellipse radius as a fraction of the cell. |
| `aspect` | float | 1 | 0.2..=5 | Width divided by height. |
| `softness` | float | 0.04 | 0..=0.5 | Edge softness as a fraction of the cell. |
| `edge_width` | float | 0.12 | 0..=0.5 | Outline band width as a fraction of the radius. |
| `rotation` | float | 0 | 0..=360 | Rotation in degrees inside each cell. |

**Example:** `{"id":"ellipses","type":"shape_ellipse","params":{"repeat_x":3,"repeat_y":3,"aspect":1.6,"rotation":25}}`

### `shape_rectangle`

Shape rectangle: repeating grid of rounded rectangle primitives with aspect ratio, corner radius, rotation, edge softness and an outline band channel. Tiles seamlessly.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Filled rectangle mask, 1 inside.
- `edge` (`gray`) - Outline band inside the rectangle edge.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `repeat_x` | int | 3 | 1..=16 | Rectangles per row. |
| `repeat_y` | int | 3 | 1..=16 | Rectangles per column. |
| `size` | float | 0.8 | 0.05..=1 | Rectangle half-size as a fraction of the cell. |
| `aspect` | float | 1 | 0.2..=5 | Width divided by height. |
| `corner` | float | 0.12 | 0..=0.5 | Corner radius as a fraction of the smaller half-size. |
| `softness` | float | 0.04 | 0..=0.5 | Edge softness as a fraction of the cell. |
| `edge_width` | float | 0.12 | 0..=0.5 | Outline band width as a fraction of the radius. |
| `rotation` | float | 0 | 0..=360 | Rotation in degrees inside each cell. |

**Example:** `{"id":"rects","type":"shape_rectangle","params":{"repeat_x":3,"repeat_y":3,"aspect":1.5,"corner":0.15}}`

### `shape_triangle`

Shape triangle: repeating grid of isosceles triangle primitives with apex position, rotation, edge softness and an outline band channel. Tiles seamlessly.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Filled triangle mask, 1 inside.
- `edge` (`gray`) - Outline band inside the triangle edge.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `repeat_x` | int | 3 | 1..=16 | Triangles per row. |
| `repeat_y` | int | 3 | 1..=16 | Triangles per column. |
| `size` | float | 0.85 | 0.05..=1 | Triangle radius as a fraction of the cell. |
| `apex` | float | 0.5 | 0..=1 | Horizontal apex position between the base corners. |
| `softness` | float | 0.04 | 0..=0.5 | Edge softness as a fraction of the cell. |
| `edge_width` | float | 0.12 | 0..=0.5 | Outline band width as a fraction of the radius. |
| `rotation` | float | 0 | 0..=360 | Rotation in degrees inside each cell. |

**Example:** `{"id":"triangles","type":"shape_triangle","params":{"repeat_x":3,"repeat_y":3,"rotation":15}}`

### `shape_trapezoid`

Shape trapezoid: repeating grid of trapezoid primitives with configurable top width, rotation, edge softness and an outline band channel. Tiles seamlessly.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Filled trapezoid mask, 1 inside.
- `edge` (`gray`) - Outline band inside the trapezoid edge.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `repeat_x` | int | 3 | 1..=16 | Trapezoids per row. |
| `repeat_y` | int | 3 | 1..=16 | Trapezoids per column. |
| `size` | float | 0.85 | 0.05..=1 | Trapezoid half-size as a fraction of the cell. |
| `top_width` | float | 0.45 | 0..=1 | Top edge width relative to the bottom edge. |
| `softness` | float | 0.04 | 0..=0.5 | Edge softness as a fraction of the cell. |
| `edge_width` | float | 0.12 | 0..=0.5 | Outline band width as a fraction of the size. |
| `rotation` | float | 0 | 0..=360 | Rotation in degrees inside each cell. |

**Example:** `{"id":"trapezoids","type":"shape_trapezoid","params":{"repeat_x":3,"repeat_y":3,"top_width":0.4}}`

### `shape_parallelogram`

Shape parallelogram: repeating grid of slanted parallelogram primitives with configurable skew, rotation, edge softness and an outline band channel. Tiles seamlessly.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Filled parallelogram mask, 1 inside.
- `edge` (`gray`) - Outline band inside the parallelogram edge.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `repeat_x` | int | 3 | 1..=16 | Parallelograms per row. |
| `repeat_y` | int | 3 | 1..=16 | Parallelograms per column. |
| `size` | float | 0.8 | 0.05..=1 | Parallelogram half-size as a fraction of the cell. |
| `skew` | float | 0.35 | 0..=0.9 | Horizontal slant as a fraction of the height. |
| `softness` | float | 0.04 | 0..=0.5 | Edge softness as a fraction of the cell. |
| `edge_width` | float | 0.12 | 0..=0.5 | Outline band width as a fraction of the size. |
| `rotation` | float | 0 | 0..=360 | Rotation in degrees inside each cell. |

**Example:** `{"id":"slants","type":"shape_parallelogram","params":{"repeat_x":3,"repeat_y":3,"skew":0.35}}`

### `shape_rhombus`

Shape rhombus: repeating grid of diamond or rhombus primitives with aspect ratio, rotation, edge softness and an outline band channel. Tiles seamlessly.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Filled rhombus mask, 1 inside.
- `edge` (`gray`) - Outline band inside the rhombus edge.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `repeat_x` | int | 3 | 1..=16 | Rhombuses per row. |
| `repeat_y` | int | 3 | 1..=16 | Rhombuses per column. |
| `size` | float | 0.85 | 0.05..=1 | Rhombus half-size as a fraction of the cell. |
| `aspect` | float | 1 | 0.2..=5 | Width divided by height. |
| `softness` | float | 0.04 | 0..=0.5 | Edge softness as a fraction of the cell. |
| `edge_width` | float | 0.12 | 0..=0.5 | Outline band width as a fraction of the size. |
| `rotation` | float | 0 | 0..=360 | Rotation in degrees inside each cell. |

**Example:** `{"id":"rhombs","type":"shape_rhombus","params":{"repeat_x":3,"repeat_y":3,"aspect":0.7}}`

### `shape_star`

Shape star: repeating grid of pointed star primitives with configurable point count, inner radius, rotation, edge softness and an outline band channel. Tiles seamlessly.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Filled star mask, 1 inside.
- `edge` (`gray`) - Outline band inside the star edge.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `repeat_x` | int | 3 | 1..=16 | Stars per row. |
| `repeat_y` | int | 3 | 1..=16 | Stars per column. |
| `points` | int | 5 | 3..=16 | Number of star points. |
| `size` | float | 0.85 | 0.05..=1 | Outer star radius as a fraction of the cell. |
| `inner` | float | 0.45 | 0.05..=0.95 | Inner radius ratio between the points. |
| `softness` | float | 0.04 | 0..=0.5 | Edge softness as a fraction of the cell. |
| `edge_width` | float | 0.12 | 0..=0.5 | Outline band width as a fraction of the radius. |
| `rotation` | float | 0 | 0..=360 | Rotation in degrees inside each cell. |

**Example:** `{"id":"stars","type":"shape_star","params":{"repeat_x":3,"repeat_y":3,"points":5,"inner":0.45}}`

### `shape_pie`

Shape pie: repeating grid of filled circle sectors with start angle, sweep angle, rotation, edge softness and an outline band channel. Tiles seamlessly.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Filled pie sector mask, 1 inside.
- `edge` (`gray`) - Outline band inside the pie edge.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `repeat_x` | int | 3 | 1..=16 | Pie sectors per row. |
| `repeat_y` | int | 3 | 1..=16 | Pie sectors per column. |
| `size` | float | 0.85 | 0.05..=1 | Circle radius as a fraction of the cell. |
| `start_angle` | float | 0 | 0..=360 | Start angle in degrees. |
| `sweep` | float | 240 | 1..=360 | Sweep angle in degrees. |
| `softness` | float | 0.04 | 0..=0.5 | Edge softness as a fraction of the cell. |
| `edge_width` | float | 0.12 | 0..=0.5 | Outline band width as a fraction of the radius. |
| `rotation` | float | 0 | 0..=360 | Rotation in degrees inside each cell. |

**Example:** `{"id":"pies","type":"shape_pie","params":{"repeat_x":3,"repeat_y":3,"sweep":240}}`

### `shape_teardrop`

Shape teardrop: repeating grid of teardrop primitives with a round body and a pointed tip, controllable point length, rotation, edge softness and an outline band channel. Tiles seamlessly.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Filled teardrop mask, 1 inside.
- `edge` (`gray`) - Outline band inside the teardrop edge.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `repeat_x` | int | 3 | 1..=16 | Teardrops per row. |
| `repeat_y` | int | 3 | 1..=16 | Teardrops per column. |
| `size` | float | 0.8 | 0.05..=1 | Teardrop radius as a fraction of the cell. |
| `point_length` | float | 0.6 | 0..=1 | Length of the pointed tip relative to the radius. |
| `softness` | float | 0.04 | 0..=0.5 | Edge softness as a fraction of the cell. |
| `edge_width` | float | 0.12 | 0..=0.5 | Outline band width as a fraction of the radius. |
| `rotation` | float | 0 | 0..=360 | Rotation in degrees inside each cell. |

**Example:** `{"id":"drops","type":"shape_teardrop","params":{"repeat_x":3,"repeat_y":3,"point_length":0.6}}`

### `shape_cross`

Shape cross: repeating grid of plus-sign cross primitives with configurable arm thickness and length, rotation, edge softness and an outline band channel. Tiles seamlessly.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Filled cross mask, 1 inside.
- `edge` (`gray`) - Outline band inside the cross edge.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `repeat_x` | int | 3 | 1..=16 | Crosses per row. |
| `repeat_y` | int | 3 | 1..=16 | Crosses per column. |
| `size` | float | 0.85 | 0.05..=1 | Cross arm half-length as a fraction of the cell. |
| `thickness` | float | 0.35 | 0.05..=0.9 | Arm thickness relative to the arm length. |
| `softness` | float | 0.04 | 0..=0.5 | Edge softness as a fraction of the cell. |
| `edge_width` | float | 0.12 | 0..=0.5 | Outline band width as a fraction of the radius. |
| `rotation` | float | 0 | 0..=360 | Rotation in degrees inside each cell. |

**Example:** `{"id":"crosses","type":"shape_cross","params":{"repeat_x":3,"repeat_y":3,"thickness":0.35}}`

### `shape_petal`

Shape petal: repeating grid of lens-shaped petal primitives formed by two circular arcs, with sharpness control, rotation, edge softness and an outline band channel. Tiles seamlessly.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Filled petal mask, 1 inside.
- `edge` (`gray`) - Outline band inside the petal edge.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `repeat_x` | int | 3 | 1..=16 | Petals per row. |
| `repeat_y` | int | 3 | 1..=16 | Petals per column. |
| `size` | float | 0.85 | 0.05..=1 | Petal half-length as a fraction of the cell. |
| `sharpness` | float | 0.6 | 0.1..=1 | Petal curvature; larger values make a fuller shape. |
| `softness` | float | 0.04 | 0..=0.5 | Edge softness as a fraction of the cell. |
| `edge_width` | float | 0.12 | 0..=0.5 | Outline band width as a fraction of the radius. |
| `rotation` | float | 0 | 0..=360 | Rotation in degrees inside each cell. |

**Example:** `{"id":"petals","type":"shape_petal","params":{"repeat_x":3,"repeat_y":3,"sharpness":0.6}}`

### `shape_heart`

Shape heart: repeating grid of heart primitives with configurable fullness, rotation, edge softness and an outline band channel. Tiles seamlessly.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Filled heart mask, 1 inside.
- `edge` (`gray`) - Outline band inside the heart edge.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `repeat_x` | int | 3 | 1..=16 | Hearts per row. |
| `repeat_y` | int | 3 | 1..=16 | Hearts per column. |
| `size` | float | 0.8 | 0.05..=1 | Heart radius as a fraction of the cell. |
| `fullness` | float | 0.6 | 0.2..=1 | Heart width and lobe fullness. |
| `softness` | float | 0.04 | 0..=0.5 | Edge softness as a fraction of the cell. |
| `edge_width` | float | 0.12 | 0..=0.5 | Outline band width as a fraction of the radius. |
| `rotation` | float | 0 | 0..=360 | Rotation in degrees inside each cell. |

**Example:** `{"id":"hearts","type":"shape_heart","params":{"repeat_x":3,"repeat_y":3,"fullness":0.6}}`

### `volume_noise`

Volumetric noise: seamless 3D fractal value noise sampled on a sliced volume and projected to a grayscale map. Change depth to move the slice through the volume; use several slices for animated or stacked 3D patterns.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Projected 3D noise value.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `scale` | int | 4 | 1..=32 | Noise cells per tile in 3D. |
| `octaves` | int | 3 | 1..=6 | Number of 3D noise octaves. |
| `depth` | float | 0.5 | 0..=1 | Depth slice through the 3D noise volume. |
| `contrast` | float | 1.3 | 0.1..=4 | Contrast around 0.5. |
| `seed` | int | 1 | 0..=1000000 | Random seed. |

**Example:** `{"id":"vnoise","type":"volume_noise","params":{"scale":4,"octaves":3,"depth":0.5,"seed":1}}`

### `volume_sphere`

Volumetric primitive: repeats a 3D sphere, torus or cube solid through the volume depth and integrates its density along each pixel's depth ray. Outputs the accumulated density mask and the weighted mean depth, so the solid reads as a 3D shape in the material and viewport.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Integrated density along the depth ray.
- `depth` (`gray`) - Density-weighted mean depth in 0..1.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `shape` | enum | sphere | sphere, torus, cube | 3D solid primitive. |
| `repeat_x` | int | 2 | 1..=8 | Solids per row. |
| `repeat_y` | int | 2 | 1..=8 | Solids per column. |
| `radius` | float | 0.42 | 0.05..=0.9 | Solid radius as a fraction of the cell. |
| `depth_radius` | float | 0.35 | 0.05..=1 | Solid extent along the depth axis. |
| `center_z` | float | 0.5 | 0..=1 | Centre of the solid along the depth axis. |
| `steps` | int | 32 | 8..=64 | Depth integration steps. |
| `density` | float | 2 | 0.1..=8 | Absorption density of the solid. |
| `softness` | float | 0.05 | 0..=0.5 | Edge softness in tile units. |

**Example:** `{"id":"solid","type":"volume_sphere","params":{"shape":"sphere","repeat_x":2,"repeat_y":2,"radius":0.42,"depth_radius":0.35,"steps":32}}`

### `volume_fog`

Volumetric fog: integrates a thresholded 3D noise density field along the depth axis with Beer-Lambert absorption and tints the result between two colours. Outputs the fog opacity mask and coloured fog image for volumetric looks in the graph and 3D viewport.

**Inputs:**

- `density` (`gray`, optional) - Optional density field; when connected it modulates the 3D noise density.

**Outputs:**

- `out` (`gray`) - Integrated fog opacity, 0 clear to 1 dense.
- `color` (`color`) - Coloured fog between the two fog colours.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `scale` | int | 3 | 1..=16 | Fog noise cells per tile in 3D. |
| `threshold` | float | 0.45 | 0..=1 | Noise level where fog starts to form. |
| `absorption` | float | 2.5 | 0.1..=16 | Beer-Lambert absorption strength. |
| `depth` | float | 0.6 | 0..=1 | Depth extent of the fog volume along the view ray. |
| `steps` | int | 32 | 8..=64 | Depth integration steps. |
| `color_a` | color | #cfe3f0 | #rrggbb | Fog colour near the front. |
| `color_b` | color | #36506b | #rrggbb | Fog colour deeper in the volume. |
| `seed` | int | 1 | 0..=1000000 | Seed for the 3D fog noise. |

**Example:** `{"id":"fog","type":"volume_fog","params":{"scale":3,"threshold":0.45,"absorption":2.5,"depth":0.6,"steps":32}}`

## Masks

### `curve_remap`

Curve remap mask: remaps an input value through a smooth multi-point curve and optional output range. Use it to shape any gray value into a blend weight or a height input for a normal map.

**Inputs:**

- `in` (`gray`) - Input value to remap.

**Outputs:**

- `out` (`gray`) - Remapped gray mask.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `points` | text | `0,0;0.3,0.12;0.7,0.88;1,1` | text | Control points as x,y pairs in 0..1 separated by semicolons. |
| `out_low` | float | 0 | 0..=1 | Output value for curve y = 0. |
| `out_high` | float | 1 | 0..=1 | Output value for curve y = 1. |
| `invert` | bool | false | true or false | Invert the result. |

**Example:** `{"id":"wear_mask","type":"curve_remap","params":{"in":"...","points":"0,0;0.3,0.12;0.7,0.88;1,1"}}`

### `histogram_scan`

Histogram scan mask: ranks every pixel against the input histogram (the cumulative distribution) and thresholds around a scan position with a contrast window. Makes evenly distributed masks from uneven noise; deterministic and resolution independent.

**Inputs:**

- `in` (`gray`) - Input value.

**Outputs:**

- `out` (`gray`) - Scanned gray mask.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `position` | float | 0.5 | 0..=1 | Scan position in the input histogram (0 dark, 1 bright). |
| `contrast` | float | 0.3 | 0..=1 | Width of the smooth transition window. |
| `invert` | bool | false | true or false | Invert the result. |

**Example:** `{"id":"even_mask","type":"histogram_scan","params":{"position":0.5,"contrast":0.3}}`

### `distance`

Distance mask: measures the wrapped distance from every pixel to the nearest threshold boundary and fades from 1 at the boundary to 0 at the chosen radius. Uses a periodic jump-flooding distance transform so it tiles exactly. Works as a blend weight or a height input for rounded bevel normals.

**Inputs:**

- `in` (`gray`) - Input mask or value.

**Outputs:**

- `out` (`gray`) - Distance falloff mask, 1 at the boundary and 0 at the radius.
- `angle` (`gray`) - Direction to the nearest boundary encoded 0..1: atan2(vy, vx) / 2pi + 0.5.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `threshold` | float | 0.5 | 0..=1 | Threshold that splits the input into inside and outside. |
| `radius` | float | 0.1 | 0.01..=0.5 | Falloff distance in tile units. |
| `mode` | enum | inside | inside, outside, both | Which side of the boundary to fade. |

**Example:** `{"id":"edge_fade","type":"distance","params":{"threshold":0.5,"radius":0.1,"mode":"inside"}}`

### `slope`

Slope mask: derives a gray mask from the height gradient magnitude using wrapped Sobel slopes measured at the 512 px reference resolution. Bright where the height changes quickly; suitable as a blend weight or normal input.

**Inputs:**

- `in` (`gray`) - Height field.

**Outputs:**

- `out` (`gray`) - Slope mask, 0 flat, 1 steep.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `low` | float | 0.03 | 0..=1 | Slope value where the mask starts to rise. |
| `high` | float | 0.25 | 0..=1 | Slope value where the mask reaches 1. |
| `invert` | bool | false | true or false | Invert the result. |

**Example:** `{"id":"steep","type":"slope","params":{"low":0.03,"high":0.25}}`

### `cavity`

Cavity mask: compares the height with a wrapped Gaussian blur and returns a mask that is bright in pits and creases and dark on flats and peaks. Good for dirt masks, roughness changes and height inputs for normals.

**Inputs:**

- `in` (`gray`) - Height field.

**Outputs:**

- `out` (`gray`) - Cavity mask, bright in concave areas.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `radius` | float | 6 | 0.5..=64 | Blur radius in pixels at 512 px. |
| `intensity` | float | 3 | 0.1..=16 | Mask gain for height differences. |
| `invert` | bool | false | true or false | Invert the result. |

**Example:** `{"id":"dirt_mask","type":"cavity","params":{"radius":6,"intensity":3.0}}`

### `curvature`

Curvature mask: computes the wrapped Laplacian of a blurred height field. Modes pick convex edges and peaks, concave valleys or a signed view centred at 0.5. Output is a gray mask usable as a blend weight or normal input.

**Inputs:**

- `in` (`gray`) - Height field.

**Outputs:**

- `out` (`gray`) - Curvature mask.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `radius` | float | 4 | 1..=64 | Smoothing blur radius in pixels at 512 px. |
| `intensity` | float | 3 | 0.1..=16 | Curvature gain. |
| `mode` | enum | both | convex, concave, both | Which curvature sign to output. |

**Example:** `{"id":"peaks","type":"curvature","params":{"radius":4,"intensity":3.0,"mode":"convex"}}`

### `edge_wear`

Edge wear mask: detects convex edges of a height field with a wrapped Laplacian and wears them down, optionally broken up by a noise input. Outputs a gray wear mask for blending worn colour, roughness or height onto exposed edges.

**Inputs:**

- `in` (`gray`) - Height field.
- `noise` (`gray`, optional) - Optional noise that breaks up the wear; unconnected uses mid-grey.

**Outputs:**

- `out` (`gray`) - Wear mask, bright on worn convex edges.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `radius` | float | 5 | 1..=64 | Radius in pixels at 512 px. |
| `wear` | float | 0.5 | 0..=1 | Wear strength. |
| `noise_amount` | float | 0.35 | 0..=1 | How much the noise input removes wear. |

**Example:** `{"id":"worn_edges","type":"edge_wear","params":{"radius":5,"wear":0.5,"noise_amount":0.35}}`

### `position_mask`

Position mask: builds a seamless gray mask from the tile coordinates. Axes: x and y (smooth cosine ramp along the axis), radial (wrapped distance from a centre), angle (smooth cosine of the polar angle around the centre, evaluated on a periodic vector field), mirror_x and mirror_y (triangle waves). Always tiles.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Position mask.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `axis` | enum | x | x, y, radial, angle, mirror_x, mirror_y | Coordinate axis or pattern. |
| `center_x` | float | 0.5 | 0..=1 | Centre U coordinate for radial and angle masks. |
| `center_y` | float | 0.5 | 0..=1 | Centre V coordinate for radial and angle masks. |
| `scale` | float | 1 | 0.25..=8 | Repeat scale. |
| `offset` | float | 0 | 0..=1 | Phase offset in cycles. |
| `invert` | bool | false | true or false | Invert the result. |

**Example:** `{"id":"centre_fade","type":"position_mask","params":{"axis":"radial","scale":1,"invert":false}}`

### `gradient_mask`

Gradient mask: a seamless mask along an integer lattice direction. Profiles are periodic: linear (triangle), sine and smooth (smoothed triangle). The direction is quantised to the tile lattice so the mask wraps exactly.

**Inputs:** none

**Outputs:**

- `out` (`gray`) - Gradient mask.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `angle` | float | 0 | 0..=360 | Direction in degrees. |
| `repeat` | int | 1 | 1..=16 | Gradient cycles across the tile. |
| `offset` | float | 0 | 0..=1 | Phase offset in cycles. |
| `profile` | enum | smooth | linear, sine, smooth | Gradient profile: triangle, sine or smoothed triangle. |
| `invert` | bool | false | true or false | Invert the result. |

**Example:** `{"id":"left_to_right","type":"gradient_mask","params":{"angle":0,"repeat":1,"profile":"smooth"}}`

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

### `slope_blur`

Slope blur: smears pixels along the wrapped slope of the input height, so soft transitions follow ridges and valleys. Direction can follow the slope, the horizontal axis or the vertical axis. Uses wrap-around sampling so the result tiles.

**Inputs:**

- `in` (`gray`) - Height or mask to blur along its slope.

**Outputs:**

- `out` (`gray`) - Slope-blurred value.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `radius` | float | 8 | 0.1..=64 | Streak half-length in pixels at 512 px. |
| `samples` | int | 9 | 2..=33 | Number of taps along the slope. |
| `direction` | enum | slope | slope, horizontal, vertical | Direction to smear along. |
| `strength` | float | 1 | 0..=4 | Multiplier for the measured slope before normalising. |

**Example:** `{"id":"slope_soft","type":"slope_blur","params":{"radius":8,"samples":9,"direction":"slope","strength":1.0}}`

### `auto_levels`

Auto levels: stretches the input histogram so the chosen low and high percentiles map to 0 and 1, like an automatic levels adjustment. Low and high percentiles ignore outliers, strength blends between the original and normalised result, and invert flips the output. Deterministic and tile-safe.

**Inputs:**

- `in` (`gray`) - Input grayscale value.

**Outputs:**

- `out` (`gray`) - Auto-levelled value, clamped to 0..1.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `low_percentile` | float | 2 | 0..=50 | Histogram percentile mapped to black (0). |
| `high_percentile` | float | 98 | 50..=100 | Histogram percentile mapped to white (1). |
| `strength` | float | 1 | 0..=1 | Blend between the input (0) and the auto-levelled result (1). |
| `invert` | bool | false | true or false | Invert the result. |

**Example:** `{"id":"auto","type":"auto_levels","params":{"low_percentile":2,"high_percentile":98,"strength":1.0,"invert":false}}`

### `flood_fill_random_grayscale`

Flood fill to random grayscale: finds connected regions of pixels above the threshold, wraps at the tile edges, and fills each region with one deterministic random gray value between min and max. Pixels below the threshold stay black.

**Inputs:**

- `in` (`gray`) - Input mask or grayscale image.

**Outputs:**

- `out` (`gray`) - Random grayscale value per connected region.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `threshold` | float | 0.5 | 0..=1 | Pixels at or above this value belong to a region. |
| `seed` | int | 1 | 0..=1000000 | Seed for the per-region random gray values. |
| `min` | float | 0.2 | 0..=1 | Lowest gray value assigned to a region. |
| `max` | float | 1 | 0..=1 | Highest gray value assigned to a region. |

**Example:** `{"id":"regions","type":"flood_fill_random_grayscale","params":{"threshold":0.5,"seed":1,"min":0.2,"max":1.0}}`

### `value_processor`

Value processor: maps the red, green, blue and alpha channels of a colour input through separate editable curves. Each curve is a list of x,y control points in 0..1 separated by semicolons and maps one input channel value to one output channel value. Grayscale inputs are promoted to colour before processing. Outputs a colour image.

**Inputs:**

- `in` (`color`) - Source colour; grayscale inputs are promoted to colour.

**Outputs:**

- `out` (`color`) - Colour with each channel processed by its curve.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `curve_r` | text | `0,0;0.25,0.25;0.5,0.5;0.75,0.75;1,1` | text | Red channel curve as x,y control points in 0..1 separated by semicolons. |
| `curve_g` | text | `0,0;0.25,0.25;0.5,0.5;0.75,0.75;1,1` | text | Green channel curve as x,y control points in 0..1 separated by semicolons. |
| `curve_b` | text | `0,0;0.25,0.25;0.5,0.5;0.75,0.75;1,1` | text | Blue channel curve as x,y control points in 0..1 separated by semicolons. |
| `curve_a` | text | `0,0;0.25,0.25;0.5,0.5;0.75,0.75;1,1` | text | Alpha channel curve as x,y control points in 0..1 separated by semicolons. |

**Example:** `{"id":"values","type":"value_processor","params":{"curve_r":"0,0;0.5,0.5;1,1","curve_g":"0,0;0.5,0.5;1,1","curve_b":"0,0;0.5,0.5;1,1","curve_a":"0,0;1,1"}}`

### `non_uniform_blur`

Non-uniform blur: a wrapped disc blur whose radius follows an optional mask, so some areas stay sharp while others blur. Without a mask every pixel uses the full radius. Deterministic disc taps keep the result tileable.

**Inputs:**

- `in` (`gray`) - Image to blur.
- `mask` (`gray`, optional) - Optional blur amount field; 0 keeps the input sharp, 1 uses the full radius.

**Outputs:**

- `out` (`gray`) - Non-uniformly blurred value.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `radius` | float | 6 | 0.1..=64 | Maximum blur radius in pixels at 512 px. |
| `samples` | int | 16 | 4..=64 | Number of disc taps inside the radius. |
| `min_radius` | float | 0 | 0..=1 | Blur fraction kept where the mask is zero. |

**Example:** `{"id":"variable_soft","type":"non_uniform_blur","params":{"radius":6,"samples":16,"min_radius":0.0}}`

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

### `quantize`

Quantize: reduces a grayscale value to a chosen number of evenly spaced levels with optional ordered dithering. Use it for stepped masks, pixel-art looks and controlled height bands.

**Inputs:**

- `in` (`gray`) - Input value.

**Outputs:**

- `out` (`gray`) - Quantized value.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `steps` | int | 8 | 2..=64 | Number of output levels. |
| `dither` | float | 0 | 0..=1 | Ordered dither strength in level units; 0 gives clean bands. |

**Example:** `{"id":"bands","type":"quantize","params":{"steps":8,"dither":0.0}}`

### `custom_function`

Custom function: evaluates a small arithmetic expression per pixel. Variables: x (input), y (optional second input, default 0.5), u and v (tile coordinates), pi. Operators: + - * / % ^ and parentheses. Functions: sin, cos, tan, abs, sqrt, floor, ceil, frac, clamp(a,b,c), min(a,b), max(a,b), pow(a,b), smoothstep(a,b,c), step(a,b), log, exp. The result is clamped to 0..1.

**Inputs:**

- `in` (`gray`) - Input value bound to x.
- `b` (`gray`, optional) - Optional second value bound to y; unconnected uses 0.5.

**Outputs:**

- `out` (`gray`) - Expression result, clamped to 0..1.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `expression` | text | `clamp(x * 1.15 + 0.1 * sin(x * 12.566), 0, 1)` | text | Expression using x, y, u, v and pi. |

**Example:** `{"id":"custom","type":"custom_function","params":{"expression":"clamp(x * 1.15 + 0.1 * sin(x * 12.566), 0, 1)"}}`

### `pixel_script`

Pixel scripting: runs a short script for every pixel with a documented API. Inputs are in_a (required) and in_b (optional), coordinates u/v (0..1), x/y (pixel index), size, math functions and wrapped neighbour sampling sample_a(dx,dy)/sample_b(dx,dy). Supports let, assignment, if/else, while, return and out. Syntax errors are validation errors on parameter 'script'; runtime errors are evaluation errors attached to this node and parameter 'script'. The result is clamped to 0..1. API reference: inputs in_a, in_b; builtins u, v, x, y, size, pi, tau; functions sin cos tan asin acos atan atan2 abs sqrt floor ceil round fract frac log exp sign min max pow step smoothstep clamp mix lerp hypot sample_a sample_b.

**Inputs:**

- `in_a` (`gray`) - Primary grayscale input, available as in_a and sample_a.
- `in_b` (`gray`, optional) - Optional secondary grayscale input, available as in_b and sample_b (0.5 when unconnected).

**Outputs:**

- `out` (`gray`) - Script result per pixel, clamped to 0..1.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `script` | text | `return in_a * 0.5 + 0.5;` | text | Per-pixel script source. Use return or assign out. See the node description for the full API. |

**Example:** `{"id":"script","type":"pixel_script","params":{"script":"return clamp(in_a * 0.7 + 0.2 * sin(u * tau) + 0.1, 0, 1);"}}`

## Operations

### `channel_split`

Split a colour image into its R, G, B and A channels as four grayscale outputs. Useful for unpacking packed maps such as ORM (R = AO, G = roughness, B = metallic) into separate material inputs.

**Inputs:**

- `in` (`color`) - Colour image to split.

**Outputs:**

- `r` (`gray`) - Red channel.
- `g` (`gray`) - Green channel.
- `b` (`gray`) - Blue channel.
- `a` (`gray`) - Alpha channel.

**Parameters:** none

**Example:** `{"id":"orm_split","type":"channel_split","params":{}}`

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

### `layer_blend`

Layer stack blend: combines the six source maps of a base material with the six source maps of one layer using the layer blend modes (normal, add, multiply, overlay, screen, max, min, height), opacity and optional gray mask, with decoded-vector normal mixing and renormalisation. Used by plain-node layer stack flattening so the merged graph matches the live stack byte for byte.

**Inputs:**

- `base_color` (`color`) - Base accumulated base colour.
- `base_height` (`gray`) - Base accumulated height.
- `base_normal` (`color`) - Base accumulated tangent-space normal.
- `base_roughness` (`gray`) - Base accumulated roughness.
- `base_metallic` (`gray`) - Base accumulated metallic.
- `base_ao` (`gray`) - Base accumulated ambient occlusion.
- `top_color` (`color`) - Layer base colour.
- `top_height` (`gray`) - Layer height.
- `top_normal` (`color`) - Layer tangent-space normal.
- `top_roughness` (`gray`) - Layer roughness.
- `top_metallic` (`gray`) - Layer metallic.
- `top_ao` (`gray`) - Layer ambient occlusion.
- `mask` (`gray`, optional) - Optional per-pixel layer mask; unconnected means full strength.

**Outputs:**

- `base_color` (`color`) - Blended base colour.
- `height` (`gray`) - Blended height; in height mode it also drives the per-pixel weight.
- `normal` (`color`) - Blended and renormalised tangent-space normal.
- `roughness` (`gray`) - Blended roughness.
- `metallic` (`gray`) - Blended metallic.
- `ao` (`gray`) - Blended ambient occlusion.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `mode` | enum | normal | normal, add, multiply, overlay, screen, max, min, height | Layer blend mode. |
| `opacity` | float | 1 | 0..=1 | Layer opacity before the mask. |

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

Repeats a tileable colour or grayscale image over a grid and optionally rotates, flips, shifts and staggers copies. Offsets move the source tile inside each copy; stagger shifts every other row for brick-like repetition. Every transform is a wrap-preserving symmetry of the tile, so the result stays seamless.

**Inputs:**

- `image` (`color`) - Tileable colour or grayscale image to repeat.

**Outputs:**

- `out` (`color`) - Tiled and varied colour.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `repeat_x` | int | 2 | 1..=16 | Copies across. |
| `repeat_y` | int | 2 | 1..=16 | Copies down. |
| `offset_x` | float | 0 | 0..=1 | Shared offset of the source tile. |
| `offset_y` | float | 0 | 0..=1 | Shared offset of the source tile. |
| `stagger` | float | 0 | 0..=1 | Row offset: shifts every other row by this fraction of one copy. |
| `variation` | float | 0.2 | 0..=1 | Per-copy brightness and hue variation. |
| `rotate` | bool | true | true or false | Allow random 90 degree rotations. |
| `flip` | bool | true | true or false | Allow random mirroring. |
| `seed` | int | 1 | 0..=1000000 | Seed for per-copy variation. |

**Example:** `{"id":"tiled","type":"tile_sampler","params":{"repeat_x":2,"repeat_y":2,"offset_x":0.0,"offset_y":0.0,"stagger":0.5,"variation":0.2}}`

### `spline_warp`

Spline warp: pulls a grayscale image toward a periodic Catmull-Rom spline path. Pixels near the path move toward it, the pull fades smoothly to zero at the falloff radius, and sampling wraps, so patterns bend along a curve while staying seamless.

**Inputs:**

- `image` (`gray`) - Image to warp.

**Outputs:**

- `out` (`gray`) - Image warped along the path.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `path` | text | `0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42` | text | Warp path control points as x,y pairs separated by semicolons (at least two points). |
| `strength` | float | 0.12 | 0..=0.5 | Maximum displacement toward the path in tile units. |
| `radius` | float | 0.2 | 0.02..=0.5 | Distance from the path where the pull fades to zero. |
| `samples` | int | 96 | 8..=256 | Polyline samples used to approximate the path. |

**Example:** `{"id":"bent_stripes","type":"spline_warp","params":{"path":"0.10,0.50;0.35,0.18;0.66,0.80;0.90,0.42","strength":0.12,"radius":0.2}}`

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

### `fx_map`

FX-Map-style iterator: repeatedly transforms the input (scale, rotate around the centre, translate), samples it periodically and combines the iterations. Modes: average, max, sum or last. Outputs the combined colour and an average coverage mask.

**Inputs:**

- `in` (`color`) - Input colour or grayscale image to iterate.

**Outputs:**

- `out` (`color`) - Combined colour of the iterated transforms.
- `mask` (`gray`) - Average coverage of the transformed copies.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `iterations` | int | 4 | 2..=8 | Number of transformed copies (iterations). |
| `scale` | float | 0.75 | 0.1..=1 | Scale factor of each successive iteration. |
| `rotation` | float | 35 | -360..=360 | Rotation in degrees of each successive iteration. |
| `offset_x` | float | 0.08 | -0.5..=0.5 | Horizontal offset of each successive iteration in tile units. |
| `offset_y` | float | 0.04 | -0.5..=0.5 | Vertical offset of each successive iteration in tile units. |
| `mode` | enum | average | average, max, sum, last | How iteration colours are combined. |

**Example:** `{"id":"echo","type":"fx_map","params":{"iterations":4,"scale":0.75,"rotation":35,"offset_x":0.08,"offset_y":0.04,"mode":"average"}}`

### `graph_input`

Graph iterator input: inside a graph_iterate subgraph, outputs the previous iteration result as colour and luminance. Outside an embedded iterated graph it returns a neutral mid-grey value. This node has no parameters.

**Inputs:** none

**Outputs:**

- `color` (`color`) - Previous iteration result as colour.
- `gray` (`gray`) - Previous iteration result as luminance.

**Parameters:** none

**Example:** `{"id":"input","type":"graph_input","params":{}}`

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

## Post

### `post_levels`

Finishing levels with gamma and contrast around mid-grey. Maps an input range to an output range, then applies gamma and contrast. Per-pixel, so it keeps tiling unchanged.

**Inputs:**

- `in` (`gray`) - Input value.

**Outputs:**

- `out` (`gray`) - Finished value.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `in_low` | float | 0 | 0..=1 | Input black point. |
| `in_high` | float | 1 | 0..=1 | Input white point. |
| `gamma` | float | 1 | 0.1..=4 | Gamma applied to the normalised value. |
| `contrast` | float | 1 | 0..=4 | Contrast multiplier around 0.5. |
| `out_low` | float | 0 | 0..=1 | Output black level. |
| `out_high` | float | 1 | 0..=1 | Output white level. |

**Example:** `{"id":"final_levels","type":"post_levels","params":{"in_low":0.05,"in_high":0.95,"gamma":1.0,"contrast":1.1}}`

### `box_blur`

Separable box blur with wrapping coordinates. The radius is rounded to whole pixels at the render resolution, so the result tiles seamlessly.

**Inputs:**

- `in` (`gray`) - Input value.

**Outputs:**

- `out` (`gray`) - Box-blurred value.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `radius` | float | 4 | 0.5..=64 | Box radius in pixels at 512 px. |

**Example:** `{"id":"soft_height","type":"box_blur","params":{"radius":4}}`

### `finish_sharpen`

Finishing unsharp mask with an optional threshold. Sharpens detail against a wrapped Gaussian blur and ignores differences smaller than the threshold.

**Inputs:**

- `in` (`gray`) - Input value.

**Outputs:**

- `out` (`gray`) - Sharpened value.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `amount` | float | 1.5 | 0..=4 | Sharpening strength. |
| `radius` | float | 2 | 0.1..=32 | Blur radius in pixels at 512 px. |
| `threshold` | float | 0 | 0..=0.5 | Minimum detail difference to sharpen. |

**Example:** `{"id":"crisp","type":"finish_sharpen","params":{"amount":1.4,"radius":2,"threshold":0.01}}`

### `normal_from_height`

Builds a tangent-space normal map from height in the OpenGL convention (+Y up). An optional detail height can be mixed in before the wrapped Sobel slope is taken.

**Inputs:**

- `height` (`gray`) - Base height field.
- `detail` (`gray`, optional) - Optional detail height mixed into the base height.

**Outputs:**

- `normal` (`color`) - Tangent-space normal map in RGB 0..1.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `strength` | float | 3 | 0.1..=16 | Normal strength from height slope. |
| `detail_blend` | float | 0 | 0..=1 | Mix amount of the optional detail height. |

**Example:** `{"id":"normal","type":"normal_from_height","params":{"strength":3.5}}`

### `ao_from_height`

Finishing ambient occlusion from height: concave areas where a wrapped blur is higher than the height are darkened. Wrapping blur keeps the AO tileable.

**Inputs:**

- `height` (`gray`) - Height field.

**Outputs:**

- `out` (`gray`) - Ambient occlusion, 1 = open, darker = occluded.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `radius` | float | 8 | 1..=128 | Blur radius in pixels at 512 px. |
| `intensity` | float | 3 | 0.1..=16 | Darkening strength in concave areas. |

**Example:** `{"id":"ao","type":"ao_from_height","params":{"radius":8,"intensity":3}}`

### `color_grade`

Colour grading for colour inputs: temperature (warm/cool), tint (green/magenta), contrast, saturation, lift and gain. Per-pixel, so tiling is preserved.

**Inputs:**

- `in` (`color`) - Input colour.

**Outputs:**

- `out` (`color`) - Graded colour.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `temperature` | float | 0 | -1..=1 | Negative cools, positive warms. |
| `tint` | float | 0 | -1..=1 | Negative shifts magenta, positive shifts green. |
| `saturation` | float | 1 | 0..=2 | Saturation multiplier around luma. |
| `contrast` | float | 1 | 0..=2 | Contrast multiplier around 0.5. |
| `lift` | float | 0 | -0.5..=0.5 | Additive offset after saturation. |
| `gain` | float | 1 | 0.2..=3 | Multiplicative gain. |

**Example:** `{"id":"grade","type":"color_grade","params":{"temperature":0.15,"saturation":1.1,"contrast":1.05}}`

### `tonemap`

Tonemaps a colour input after exposure, with Reinhard, ACES or filmic curves and an optional saturation pass. Useful as the last step of a finishing chain.

**Inputs:**

- `in` (`color`) - Input colour.

**Outputs:**

- `out` (`color`) - Tonemapped colour.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `exposure` | float | 0 | -4..=4 | Exposure in stops (multiplies by 2^exposure). |
| `mode` | enum | aces | reinhard, aces, filmic | Tone curve. |
| `saturation` | float | 1 | 0..=2 | Saturation multiplier after tonemapping. |

**Example:** `{"id":"finish","type":"tonemap","params":{"exposure":0.2,"mode":"aces","saturation":0.95}}`

### `map_splitter`

Final map splitter: takes base colour, height and optional roughness, metallic and AO channels and outputs the complete consistent map set (basecolor, height, normal, roughness, metallic, ao, orm) in canonical export order. The normal is generated from height with wrapped Sobel slopes; ORM packs R = AO, G = roughness, B = metallic.

**Inputs:**

- `base_color` (`color`) - Base colour (sRGB).
- `height` (`gray`) - Height field.
- `roughness` (`gray`, optional) - Optional roughness; defaults to 0.5.
- `metallic` (`gray`, optional) - Optional metallic; defaults to 0.
- `ao` (`gray`, optional) - Optional ambient occlusion; defaults to 1.

**Outputs:**

- `basecolor` (`color`) - Base colour.
- `height` (`gray`) - Height.
- `normal` (`color`) - Tangent-space normal (OpenGL convention).
- `roughness` (`gray`) - Roughness.
- `metallic` (`gray`) - Metallic.
- `ao` (`gray`) - Ambient occlusion.
- `orm` (`color`) - Packed map: R = AO, G = roughness, B = metallic.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `normal_strength` | float | 4 | 0.1..=16 | Strength used for the generated normal map. |

**Example:** `{"id":"maps","type":"map_splitter","params":{"normal_strength":4}}`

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

### `normal_to_height`

Reconstructs a periodic height field from a tangent-space normal map (OpenGL convention) by solving the periodic Poisson equation with Jacobi integration. Strength scales the reconstructed relief around mid-grey.

**Inputs:**

- `normal` (`color`) - Tangent-space normal map encoded in RGB 0..1 (OpenGL convention).

**Outputs:**

- `out` (`gray`) - Reconstructed height field normalised to 0..1.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `strength` | float | 1 | 0.1..=8 | Relief contrast multiplier around 0.5. |
| `iterations` | int | 64 | 1..=256 | Number of periodic Jacobi integration iterations. |

**Example:** `{"id":"height_from_normal","type":"normal_to_height","params":{"strength":1.0,"iterations":64}}`

### `thickness`

Thickness map from height: inverts height, takes the minimum over a periodic radial neighbourhood and scales by depth, so high peaks read thin and cavities read thick.

**Inputs:**

- `height` (`gray`) - Height field.

**Outputs:**

- `out` (`gray`) - Thickness map, thin at peaks and thick in cavities.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `radius` | int | 16 | 1..=128 | Neighbourhood radius in pixels at 512 px. |
| `depth` | float | 1 | 0.1..=8 | Thickness contrast multiplier. |

**Example:** `{"id":"thin","type":"thickness","params":{"radius":16,"depth":1.0}}`

### `bent_normals`

Bent normal map from height: builds a normal from height, blurs it periodically and bends normals in cavities toward world up. Output is RGB 0.5+0.5*n in the OpenGL convention.

**Inputs:**

- `height` (`gray`) - Height field.

**Outputs:**

- `out` (`color`) - Bent tangent-space normal map encoded in RGB 0..1.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `strength` | float | 4 | 0.1..=16 | Normal strength from height slope. |
| `blur` | int | 8 | 1..=64 | Normal blur radius in pixels at 512 px. |

**Example:** `{"id":"bent","type":"bent_normals","params":{"strength":4.0,"blur":8}}`

### `channel`

Channel output: writes its input into a named material channel (base colour, roughness, metallic, height or normal). Use several Channel nodes to build a multi-channel graph without a material node. An explicit material node still supplies channels that no Channel node overrides. Missing normal is generated from the final height.

**Inputs:**

- `in` (`color`) - Value written into the selected channel. Gray inputs are promoted.

**Outputs:** none (terminal output node)

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `channel` | enum | basecolor | basecolor, roughness, metallic, height, normal | Target material channel. |

**Example:** `{"id":"base_channel","type":"channel","params":{"channel":"basecolor"}}`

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

### `baked_material`

Flattened material. Carries a complete layer stack that was baked into one node by layer stack flattening: base material, every active layer with its mask, opacity and blend mode, and the nodes that feed them. It outputs the same seven maps as a material node and renders byte-identical maps to the live stack. An empty stack renders a neutral grey material.

**Inputs:** none

**Outputs:**

- `base_color` (`color`) - Base colour of the baked stack.
- `height` (`gray`) - Height of the baked stack.
- `normal` (`color`) - Tangent-space normal (OpenGL convention) of the baked stack.
- `roughness` (`gray`) - Roughness of the baked stack.
- `metallic` (`gray`) - Metallic of the baked stack.
- `ao` (`gray`) - Ambient occlusion of the baked stack.
- `packed_orm` (`color`) - Packed map: R = AO, G = roughness, B = metallic.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `stack` | text | `` | text | Serialized .glaze project that holds the baked layer stack; written by layer stack flattening. |

**Example:** `{"id":"material","type":"baked_material","params":{"stack":"<serialized .glaze project with layers>"}}`

### `mesh_ao`

Mesh ambient occlusion: in mesh mode imports a Wavefront OBJ file, builds a bounding volume hierarchy over its triangles and bakes ambient occlusion with deterministic hemisphere ray tests on the real 3D mesh, rasterised into a UV-space AO map. Sample count, distance and bias are configurable. In height_field mode (the fast path) builds a tile-wrapped height-field mesh from the height input and bakes horizon ambient occlusion. Crevices darken and open areas stay bright. Relative mesh paths resolve from the current working directory; FBX is not supported (OBJ only).

**Inputs:**

- `height` (`gray`, optional) - Height field used as mesh displacement in height_field mode; optional and ignored in mesh mode, where the OBJ supplies the geometry.

**Outputs:**

- `out` (`gray`) - Baked ambient occlusion in UV space, 1 = open, darker = occluded.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `mode` | enum | height_field | height_field, mesh | Bake source: height_field is the fast tile-wrapped height-field horizon path; mesh imports an OBJ and ray-traces its real 3D geometry with a BVH. |
| `mesh_path` | text | `` | text | Path to a Wavefront OBJ file (used when mode = mesh). Relative paths resolve from the current working directory. |
| `radius` | float | 12 | 1..=64 | Horizon search radius in pixels at 512 px (height_field mode). |
| `strength` | float | 1 | 0.1..=4 | Darkening strength (height_field mode). |
| `depth` | float | 1.5 | 0.1..=8 | Mesh height scale relative to the search radius (height_field mode). |
| `samples` | int | 12 | 4..=256 | Horizon march directions (height_field mode, clamped to 32) or hemisphere ray samples per vertex (mesh mode, 4..=256). |
| `steps` | int | 8 | 2..=16 | Samples along each march direction (height_field mode). |
| `distance` | float | 0.5 | 0.01..=100 | Maximum ray distance in mesh units (mesh mode). |
| `bias` | float | 0.001 | 0..=1 | Ray start offset in mesh units to avoid self-occlusion (mesh mode). |

**Example:** `{"id":"mesh_ao","type":"mesh_ao","params":{"mode":"height_field","radius":12,"strength":1.0,"depth":1.5,"samples":12,"steps":8,"distance":0.5,"bias":0.001}}`

## Substance Designer parity and remaining gaps

This section is generated with the node reference so the gaps stay next to the library. It compares the built-in node set with Adobe Substance 3D Designer's node list using published documentation only; no Substance graph format or `.sbs` file is imported.

Delivered Designer-style nodes in this library: `curve`, `warp` and `warp_color`, `slope_blur`, `non_uniform_blur`, `histogram_scan`, `quantize`, `custom_function`, `normal_from_height`, `normal_to_height`, `thickness`, `bent_normals`, `spline`, `polygon`, `fx_map`, `blur`, `directional_blur`, `sharpen`, `levels`, `threshold`, `gradient_map`, `blend`, `invert`, `transform`, `tile_generator`, `shape_curve`, `flood_fill`, `flood_fill_random`, `map_splitter` and the PBR outputs including `channel`.

Closed in v1.7.0: `spline` and `polygon` cover curve-stroke and regular-polygon shape primitives; `fx_map` covers FX-Map-style iterated transforms; `normal_to_height`, `thickness` and `bent_normals` cover the core PBR utility gaps alongside the existing `curvature` and `ambient_occlusion` nodes.

Closed in v1.8.0: `curve_gradient`, `shape_path` and `spline_warp` cover curve-driven gradients, shape placement along a path and spline warps, with an editable curve editor in the editor; `tile_sampler` repeats and offsets patterns inside the graph.

Closed in v2.1.0: `bezier_curve` covers cubic Bezier strokes with explicit p0-p3 control handles; `curve_spline` covers up to eight control-point curve strokes; `path_gradient` covers path-driven gradients; `path_scatter` covers shape scatter along a path. These close the curve and path gaps.

Closed in v2.2.0: `graph_iterate` runs an embedded subgraph N times with feedback through `graph_input`; `scatter_shape` scatters shapes over the filled area of an input mask or shape. The remaining basic shape primitives are delivered as `shape_ellipse`, `shape_rectangle`, `shape_triangle`, `shape_trapezoid`, `shape_parallelogram`, `shape_rhombus`, `shape_star`, `shape_pie`, `shape_teardrop`, `shape_cross`, `shape_petal` and `shape_heart`, all in the Generator tab. `mesh_ao` bakes horizon ambient occlusion on a tile-wrapped height-field mesh. `pixel_script` runs a documented per-pixel script language with variables, `let`, `if`/`else`, `while`, `return`, math functions and wrapped neighbour sampling, with errors attached to the node. 3D/volumetric generators `volume_noise`, `volume_sphere` and `volume_fog` are authored in the graph and preview in the 3D viewport.

Closed in v2.3.0: `mesh_ao` now imports real Wavefront OBJ meshes and bakes ambient occlusion with a BVH ray test, with sample count, distance and bias controls, and the height-field path stays as the fast mode. `auto_levels`, `flood_fill_random_grayscale`, `value_processor` (curve-driven multi-channel), `splatter_circular` join `histogram_scan`, `distance` (now with distance and angle outputs), `flood_fill` and `warp` to close the requested filter gaps. Engine export presets write real Unreal ORM, Unity URP/HDRP metallic-smoothness and glTF metallic-roughness maps with manifests and optional displaced OBJ. Queue jobs have priority, workers send heartbeats with a stale-worker timeout, and `glaze queue drain` finishes the queue and stops workers.

Remaining gaps after v2.3.0 (open, not stubs):

- FBX import is not supported (no FBX importer exists); `mesh_ao` mesh mode accepts Wavefront OBJ only. Substance's built-in graph/asset library is not bundled; Glaze ships its own built-in material library and preset packs.
- Pixel scripting is a small bounded scalar language; it has no vector/matrix types, texture file sampling or derivatives. `graph_iterate` runs bounded fixed-count subgraphs, not unbounded while graphs.
- Substance's `.sbs`/`.sbsar` formats are proprietary and not supported; Glaze uses its documented `.glaze` v5 format.

## Plugin-supplied nodes

Plugin nodes come from the plain JSON specs in the plugins folder (see `docs/PLUGINS.md`). Active registry for this reference: **1 plugin node type(s)** from **1 plugin(s)**. Plugin nodes are expanded to their template before evaluation and are marked `[plugin]` in `glaze nodes`.

### `plugin_checker_tile` (plugin: `Checker Tile`)

Seamless checker-style tile height and mask. Composes the built-in tiles generator with a small parameter expression form; useful for quick checker tests and layered grout overrides.

**Category:** generator · **Plugin:** `cudic_checker_tile`

**Inputs:** none

**Outputs:**

- `height` (`gray`) - Output from template node 'tiles:out'.
- `mask` (`gray`) - Output from template node 'tiles:out'.

**Parameters:**

| Name | Type | Default | Range / values | Description |
|---|---|---|---|---|
| `cells` | int | 6 | 2..=16 | Tiles per side of the checker grid. |
| `gap` | float | 0.06 | 0..=0.3 | Mortar gap as a fraction of one tile cell. |
| `bevel` | float | 0.06 | 0.01..=0.25 | Bevel width from the mortar edge to the tile top. |
| `variation` | float | 0.25 | 0..=0.8 | Per-tile height variation. |

Generated from the active registry for Glaze v3.9.0.
