#![allow(clippy::result_large_err)]
//! Regenerates the built-in example projects in `examples/materials/`.
//!
//! Run with: `cargo run -p glaze-core --example make_presets`
//! The written `.glaze` files are the shipped source of truth and are embedded into
//! `glaze presets` at compile time.

use glaze_core::graph::{save_project, Node, Project};
use serde_json::json;
use std::path::PathBuf;

struct G {
    p: Project,
}

impl G {
    fn new(name: &str, description: &str, seed: u64, resolution: u32) -> Self {
        let mut p = Project::empty(name);
        p.description = description.to_string();
        p.seed = seed;
        p.resolution = resolution;
        Self { p }
    }
    fn n(&mut self, id: &str, ty: &str, params: serde_json::Value) -> &mut Self {
        let mut node = Node::new(id, ty);
        if let serde_json::Value::Object(map) = params {
            for (k, v) in map {
                node.params.insert(k, v);
            }
        }
        self.p.add_node(node);
        self
    }
    fn c(&mut self, from: &str, fp: &str, to: &str, tp: &str) -> &mut Self {
        self.p.connect(from, fp, to, tp);
        self
    }
    fn material(
        &mut self,
        base: &str,
        height: &str,
        rough: &str,
        metal: &str,
        ao: &str,
        normal_strength: f32,
    ) {
        self.n(
            "material",
            "material",
            json!({"normal_strength": normal_strength}),
        );
        self.c(base, "out", "material", "base_color");
        self.c(height, "out", "material", "height");
        self.c(rough, "out", "material", "roughness");
        self.c(metal, "out", "material", "metallic");
        self.c(ao, "out", "material", "ao");
    }
    fn finish(self) -> Project {
        let errors = self.p.validate();
        assert!(
            errors.is_empty(),
            "invalid preset {}: {:?}",
            self.p.name,
            errors.iter().map(|e| e.one_line()).collect::<Vec<_>>()
        );
        self.p
    }
}

fn brick_wall() -> Project {
    let mut g = G::new(
        "Brick Wall",
        "Running-bond clay bricks with worn mortar, per-brick colour variation, coarse surface relief, grime stains and a subtle hand-made wobble. Height, roughness, metallic and AO are driven from the same brick mask.",
        101,
        1024,
    );
    g.n(
        "brick_warp",
        "value_noise",
        json!({"scale": 8, "seed": 3, "contrast": 1.3}),
    );
    g.n("brick_raw", "bricks", json!({"rows": 8, "cols": 4, "offset": 0.5, "gap": 0.05, "bevel": 0.06, "variation": 0.5, "seed": 11}));
    g.n("bricks", "warp", json!({"amount": 0.004}));
    g.c("brick_raw", "out", "bricks", "image")
        .c("brick_warp", "out", "bricks", "warp_x");
    g.n(
        "grit",
        "fbm",
        json!({"scale": 56, "octaves": 4, "gain": 0.55, "seed": 5, "contrast": 1.5}),
    );
    g.n(
        "grit_coarse",
        "fbm",
        json!({"scale": 20, "octaves": 4, "gain": 0.55, "seed": 9, "contrast": 1.6}),
    );
    g.n(
        "height0",
        "blend_gray",
        json!({"mode": "add", "opacity": 0.14}),
    );
    g.c("bricks", "out", "height0", "a")
        .c("grit", "out", "height0", "b")
        .c("bricks", "out", "height0", "mask");
    g.n(
        "height",
        "blend_gray",
        json!({"mode": "overlay", "opacity": 0.46}),
    );
    g.c("height0", "out", "height", "a")
        .c("grit_coarse", "out", "height", "b")
        .c("bricks", "out", "height", "mask");
    g.n("base", "color_ramp", json!({"mode": "smooth", "stops": "0:#5e574f;0.1:#6a5a4b;0.26:#70473b;0.46:#834c3e;0.66:#97594a;0.82:#a86b59;0.92:#b67b69;1:#c18a78"}));
    g.c("bricks", "out", "base", "in");
    g.n(
        "dirt",
        "fbm",
        json!({"scale": 10, "octaves": 5, "gain": 0.55, "seed": 17, "contrast": 1.7}),
    );
    g.n(
        "dirt_color",
        "color_ramp",
        json!({"mode": "linear", "stops": "0:#2e2620;0.4:#7a6a59;0.7:#c9b79f;1:#efe3cf"}),
    );
    g.c("dirt", "out", "dirt_color", "in");
    g.n(
        "basecolor_mul",
        "blend",
        json!({"mode": "multiply", "opacity": 0.5}),
    );
    g.c("base", "out", "basecolor_mul", "a")
        .c("dirt_color", "out", "basecolor_mul", "b")
        .c("dirt", "out", "basecolor_mul", "mask");
    g.n(
        "grit_color",
        "color_ramp",
        json!({"mode": "linear", "stops": "0:#3a3632;0.5:#b0a69a;1:#f2ece2"}),
    );
    g.c("grit_coarse", "out", "grit_color", "in");
    g.n(
        "basecolor_grit",
        "blend",
        json!({"mode": "soft_light", "opacity": 0.25}),
    );
    g.c("basecolor_mul", "out", "basecolor_grit", "a").c(
        "grit_color",
        "out",
        "basecolor_grit",
        "b",
    );
    g.n(
        "grunge",
        "fbm",
        json!({"scale": 5, "octaves": 5, "gain": 0.55, "seed": 21, "contrast": 1.9}),
    );
    g.n(
        "grunge_color",
        "color_ramp",
        json!({"mode": "linear", "stops": "0:#463a31;0.5:#9a8875;1:#eadbc6"}),
    );
    g.c("grunge", "out", "grunge_color", "in");
    g.n(
        "basecolor",
        "blend",
        json!({"mode": "multiply", "opacity": 0.38}),
    );
    g.c("basecolor_grit", "out", "basecolor", "a")
        .c("grunge_color", "out", "basecolor", "b")
        .c("grunge", "out", "basecolor", "mask");
    g.n(
        "rough_base",
        "levels",
        json!({"in_low": 0.0, "in_high": 0.85, "gamma": 0.8, "out_low": 0.97, "out_high": 0.64}),
    );
    g.c("bricks", "out", "rough_base", "in");
    g.n(
        "roughness",
        "blend_gray",
        json!({"mode": "add", "opacity": 0.2}),
    );
    g.c("rough_base", "out", "roughness", "a")
        .c("grit", "out", "roughness", "b");
    g.n("metallic", "uniform", json!({"value": 0.0}));
    g.n(
        "ao",
        "ambient_occlusion",
        json!({"radius": 6, "intensity": 2.3}),
    );
    g.c("height", "out", "ao", "height");
    g.material("basecolor", "height", "roughness", "metallic", "ao", 7.0);
    g.finish()
}

fn wood_planks() -> Project {
    let mut g = G::new(
        "Wood Planks",
        "Weathered timber boards with staggered butt joints, wavy ring grain, elongated pores, per-board tone variation and a soft oiled roughness.",
        202,
        1024,
    );
    g.n(
        "plank_warp",
        "value_noise",
        json!({"scale": 4, "seed": 3, "contrast": 1.2}),
    );
    g.n("planks_raw", "bricks", json!({"rows": 4, "cols": 2, "offset": 0.5, "gap": 0.018, "bevel": 0.035, "variation": 0.45, "seed": 31}));
    g.n("planks", "warp", json!({"amount": 0.004}));
    g.c("planks_raw", "out", "planks", "image")
        .c("plank_warp", "out", "planks", "warp_x");
    g.n("rings", "wave", json!({"frequency": 16, "angle": 90, "phase": 0.0, "wave_type": "sine", "warp": 0.55, "warp_scale": 3, "seed": 33}));
    g.n(
        "fine",
        "fbm",
        json!({"scale": 44, "octaves": 4, "gain": 0.55, "seed": 35, "contrast": 1.6}),
    );
    g.n(
        "grain",
        "blend_gray",
        json!({"mode": "overlay", "opacity": 0.6}),
    );
    g.c("rings", "out", "grain", "a")
        .c("fine", "out", "grain", "b");
    g.n(
        "pores_raw",
        "turbulence",
        json!({"scale": 28, "octaves": 3, "gain": 0.55, "seed": 38, "contrast": 1.8}),
    );
    g.n(
        "streak",
        "directional_blur",
        json!({"radius": 10, "angle": 0, "samples": 21}),
    );
    g.c("pores_raw", "out", "streak", "in");
    // Overlay takes the grain as base and the plank mask as the modulation, so every
    // board keeps its grain while gaps and per-board variation still show through.
    g.n(
        "tone",
        "blend_gray",
        json!({"mode": "overlay", "opacity": 0.7}),
    );
    g.c("grain", "out", "tone", "a")
        .c("planks", "out", "tone", "b");
    g.n(
        "tone2",
        "blend_gray",
        json!({"mode": "overlay", "opacity": 0.3}),
    );
    g.c("tone", "out", "tone2", "a")
        .c("streak", "out", "tone2", "b");
    g.n(
        "height",
        "blend_gray",
        json!({"mode": "add", "opacity": 0.22}),
    );
    g.c("planks", "out", "height", "a")
        .c("grain", "out", "height", "b")
        .c("planks", "out", "height", "mask");
    g.n("wood_base", "color_ramp", json!({"mode": "smooth", "stops": "0:#1a120c;0.2:#3b2718;0.4:#6a4528;0.58:#8d5f3b;0.75:#ad7b52;0.9:#c79a6d;1:#d7b086"}));
    g.c("tone2", "out", "wood_base", "in");
    g.n(
        "tint",
        "fbm",
        json!({"scale": 3, "octaves": 4, "gain": 0.5, "seed": 39, "contrast": 1.6}),
    );
    g.n(
        "tint_color",
        "color_ramp",
        json!({"mode": "linear", "stops": "0:#3a281b;0.5:#7c5d40;1:#d0b08a"}),
    );
    g.c("tint", "out", "tint_color", "in");
    g.n(
        "basecolor",
        "blend",
        json!({"mode": "soft_light", "opacity": 0.3}),
    );
    g.c("wood_base", "out", "basecolor", "a")
        .c("tint_color", "out", "basecolor", "b");
    g.n(
        "rough_base",
        "levels",
        json!({"in_low": 0.1, "in_high": 0.9, "gamma": 1.0, "out_low": 0.9, "out_high": 0.52}),
    );
    g.c("tone2", "out", "rough_base", "in");
    g.n(
        "roughness",
        "blend_gray",
        json!({"mode": "add", "opacity": 0.15}),
    );
    g.c("rough_base", "out", "roughness", "a")
        .c("fine", "out", "roughness", "b");
    g.n("metallic", "uniform", json!({"value": 0.0}));
    g.n(
        "ao",
        "ambient_occlusion",
        json!({"radius": 6, "intensity": 3.0}),
    );
    g.c("height", "out", "ao", "height");
    g.material("basecolor", "height", "roughness", "metallic", "ao", 5.0);
    g.finish()
}

fn rusted_metal() -> Project {
    let mut g = G::new(
        "Rusted Metal",
        "Dark steel plates with brushed scratches and spreading ragged corrosion. Rust is textured, matte and non-metallic; clean steel stays metallic with low roughness.",
        303,
        1024,
    );
    g.n(
        "dent_warp",
        "value_noise",
        json!({"scale": 2, "seed": 41, "contrast": 1.2}),
    );
    g.n("panel_raw", "tiles", json!({"rows": 2, "cols": 2, "gap": 0.008, "bevel": 0.018, "roundness": 0.035, "variation": 0.05, "seed": 43}));
    g.n("panels", "warp", json!({"amount": 0.003}));
    g.c("panel_raw", "out", "panels", "image")
        .c("dent_warp", "out", "panels", "warp_x");
    g.n(
        "rust_field",
        "fbm",
        json!({"scale": 3, "octaves": 6, "gain": 0.58, "seed": 45, "contrast": 1.7}),
    );
    g.n(
        "rust_warp_raw",
        "turbulence",
        json!({"scale": 8, "octaves": 4, "gain": 0.55, "seed": 46, "contrast": 1.6}),
    );
    g.n("rust_field_warped", "warp", json!({"amount": 0.03}));
    g.c("rust_field", "out", "rust_field_warped", "image").c(
        "rust_warp_raw",
        "out",
        "rust_field_warped",
        "warp_x",
    );
    g.n(
        "rust_mask",
        "levels",
        json!({"in_low": 0.55, "in_high": 0.69, "gamma": 1.3, "out_low": 0.0, "out_high": 1.0}),
    );
    g.c("rust_field_warped", "out", "rust_mask", "in");
    g.n(
        "rust_fine",
        "turbulence",
        json!({"scale": 20, "octaves": 4, "gain": 0.55, "seed": 47, "contrast": 1.6}),
    );
    g.n(
        "rust_texture",
        "voronoi",
        json!({"scale": 14, "seed": 49, "jitter": 1.0, "mode": "f2-f1", "contrast": 1.3}),
    );
    g.n(
        "rust_blend",
        "blend_gray",
        json!({"mode": "overlay", "opacity": 0.35}),
    );
    g.c("rust_fine", "out", "rust_blend", "a")
        .c("rust_texture", "out", "rust_blend", "b");
    g.n(
        "height_rust",
        "blend_gray",
        json!({"mode": "add", "opacity": 0.1}),
    );
    g.c("panels", "out", "height_rust", "a")
        .c("rust_mask", "out", "height_rust", "b")
        .c("rust_mask", "out", "height_rust", "mask");
    g.n(
        "height",
        "blend_gray",
        json!({"mode": "overlay", "opacity": 0.45}),
    );
    g.c("height_rust", "out", "height", "a")
        .c("rust_blend", "out", "height", "b")
        .c("rust_mask", "out", "height", "mask");
    g.n("steel_base", "color_ramp", json!({"mode": "smooth", "stops": "0:#1b1e22;0.45:#343a41;0.72:#566069;0.9:#7b858f;1:#939da7"}));
    g.c("panels", "out", "steel_base", "in");
    g.n(
        "brush_raw",
        "turbulence",
        json!({"scale": 26, "octaves": 3, "gain": 0.5, "seed": 51, "contrast": 2.0}),
    );
    g.n(
        "brush",
        "directional_blur",
        json!({"radius": 8, "angle": 0, "samples": 21}),
    );
    g.c("brush_raw", "out", "brush", "in");
    g.n(
        "brush_color",
        "color_ramp",
        json!({"mode": "linear", "stops": "0:#2a3036;0.5:#77818b;1:#d3dae0"}),
    );
    g.c("brush", "out", "brush_color", "in");
    g.n(
        "steel_final",
        "blend",
        json!({"mode": "soft_light", "opacity": 0.5}),
    );
    g.c("steel_base", "out", "steel_final", "a")
        .c("brush_color", "out", "steel_final", "b");
    g.n("rust_color", "color_ramp", json!({"mode": "smooth", "stops": "0:#2a140c;0.25:#542813;0.45:#7c3b1c;0.62:#9a4b23;0.78:#b15f30;0.9:#bf7441;1:#cc8851"}));
    g.c("rust_fine", "out", "rust_color", "in");
    g.n("rust_rim", "color_ramp", json!({"mode": "smooth", "stops": "0:#2a130c;0.35:#5c2815;0.65:#8a421f;0.85:#aa572b;1:#c4733b"}));
    g.c("rust_mask", "out", "rust_rim", "in");
    g.n(
        "rust_mix",
        "blend",
        json!({"mode": "soft_light", "opacity": 0.5}),
    );
    g.c("rust_color", "out", "rust_mix", "a")
        .c("rust_rim", "out", "rust_mix", "b")
        .c("rust_mask", "out", "rust_mix", "mask");
    g.n("basecolor", "blend", json!({"mode": "mix", "opacity": 1.0}));
    g.c("steel_final", "out", "basecolor", "a")
        .c("rust_mix", "out", "basecolor", "b")
        .c("rust_mask", "out", "basecolor", "mask");
    g.n(
        "steel_rough0",
        "levels",
        json!({"in_low": 0.2, "in_high": 0.9, "gamma": 0.9, "out_low": 0.58, "out_high": 0.28}),
    );
    g.c("panels", "out", "steel_rough0", "in");
    g.n(
        "steel_rough",
        "blend_gray",
        json!({"mode": "add", "opacity": 0.12}),
    );
    g.c("steel_rough0", "out", "steel_rough", "a")
        .c("brush", "out", "steel_rough", "b")
        .c("panels", "out", "steel_rough", "mask");
    g.n(
        "rust_rough",
        "levels",
        json!({"in_low": 0.15, "in_high": 0.85, "gamma": 1.0, "out_low": 0.78, "out_high": 0.97}),
    );
    g.c("rust_fine", "out", "rust_rough", "in");
    g.n(
        "roughness",
        "blend_gray",
        json!({"mode": "mix", "opacity": 1.0}),
    );
    g.c("steel_rough", "out", "roughness", "a")
        .c("rust_rough", "out", "roughness", "b")
        .c("rust_mask", "out", "roughness", "mask");
    g.n("metallic", "invert", json!({}));
    g.c("rust_mask", "out", "metallic", "in");
    g.n(
        "ao",
        "ambient_occlusion",
        json!({"radius": 8, "intensity": 3.0}),
    );
    g.c("height", "out", "ao", "height");
    g.material("basecolor", "height", "roughness", "metallic", "ao", 7.0);
    g.finish()
}

fn concrete() -> Project {
    let mut g = G::new(
        "Concrete",
        "Cast concrete slab with layered fBm mottling, trowel grain, small pores and soft water stains. Rough neutral dielectric.",
        404,
        1024,
    );
    g.n(
        "macro",
        "fbm",
        json!({"scale": 3, "octaves": 6, "gain": 0.55, "seed": 61, "contrast": 1.25}),
    );
    g.n(
        "mid",
        "fbm",
        json!({"scale": 9, "octaves": 5, "gain": 0.5, "seed": 62, "contrast": 1.15}),
    );
    g.n(
        "fine",
        "fbm",
        json!({"scale": 34, "octaves": 4, "gain": 0.45, "seed": 63, "contrast": 1.05}),
    );
    g.n(
        "pores_raw",
        "voronoi",
        json!({"scale": 40, "seed": 65, "jitter": 1.0, "mode": "f1", "contrast": 1.0}),
    );
    g.n(
        "pores",
        "levels",
        json!({"in_low": 0.01, "in_high": 0.07, "gamma": 1.0, "out_low": 1.0, "out_high": 0.0}),
    );
    g.c("pores_raw", "out", "pores", "in");
    g.n(
        "speck",
        "turbulence",
        json!({"scale": 46, "octaves": 3, "gain": 0.5, "seed": 67, "contrast": 1.3}),
    );
    g.n(
        "tone0",
        "blend_gray",
        json!({"mode": "overlay", "opacity": 0.55}),
    );
    g.c("macro", "out", "tone0", "a")
        .c("mid", "out", "tone0", "b");
    g.n(
        "tone",
        "blend_gray",
        json!({"mode": "overlay", "opacity": 0.45}),
    );
    g.c("tone0", "out", "tone", "a")
        .c("fine", "out", "tone", "b");
    g.n(
        "height0",
        "blend_gray",
        json!({"mode": "subtract", "opacity": 0.32}),
    );
    g.c("tone", "out", "height0", "a")
        .c("pores", "out", "height0", "b");
    g.n(
        "height",
        "blend_gray",
        json!({"mode": "overlay", "opacity": 0.14}),
    );
    g.c("height0", "out", "height", "a")
        .c("speck", "out", "height", "b");
    g.n("concrete_ramp", "color_ramp", json!({"mode": "smooth", "stops": "0:#3f3d39;0.3:#67635d;0.55:#87837b;0.78:#a29d94;1:#bab5ab"}));
    g.c("tone", "out", "concrete_ramp", "in");
    g.n(
        "stain",
        "fbm",
        json!({"scale": 2, "octaves": 4, "gain": 0.5, "seed": 69, "contrast": 1.4}),
    );
    g.n(
        "stain_color",
        "color_ramp",
        json!({"mode": "linear", "stops": "0:#24221f;0.45:#6a6258;1:#c9c0b2"}),
    );
    g.c("stain", "out", "stain_color", "in");
    g.n(
        "base_mix",
        "blend",
        json!({"mode": "soft_light", "opacity": 0.3}),
    );
    g.c("concrete_ramp", "out", "base_mix", "a")
        .c("stain_color", "out", "base_mix", "b");
    g.n("dark_uniform", "uniform", json!({"value": 0.1}));
    g.n(
        "dark_color",
        "gradient_map",
        json!({"stops": "0:#161514;1:#2c2a27"}),
    );
    g.c("dark_uniform", "out", "dark_color", "in");
    g.n(
        "basecolor",
        "blend",
        json!({"mode": "mix", "opacity": 0.45}),
    );
    g.c("base_mix", "out", "basecolor", "a")
        .c("dark_color", "out", "basecolor", "b")
        .c("pores", "out", "basecolor", "mask");
    g.n(
        "roughness",
        "levels",
        json!({"in_low": 0.1, "in_high": 0.9, "gamma": 1.0, "out_low": 0.84, "out_high": 0.96}),
    );
    g.c("tone", "out", "roughness", "in");
    g.n("metallic", "uniform", json!({"value": 0.0}));
    g.n(
        "ao",
        "ambient_occlusion",
        json!({"radius": 4, "intensity": 1.8}),
    );
    g.c("height", "out", "ao", "height");
    g.material("basecolor", "height", "roughness", "metallic", "ao", 3.0);
    g.finish()
}

fn fabric_weave() -> Project {
    let mut g = G::new(
        "Fabric Weave",
        "Indigo denim cloth in a diagonal twill weave: wavy twill ridges cross fine warp and weft ribs, softened with fibre fuzz, slubs and a high roughness.",
        505,
        1024,
    );
    g.n("twill", "wave", json!({"frequency": 16, "angle": 45, "phase": 0.0, "wave_type": "sine", "warp": 0.4, "warp_scale": 4, "seed": 71}));
    g.n("warp_ribs", "wave", json!({"frequency": 24, "angle": 0, "phase": 0.0, "wave_type": "sine", "warp": 0.1, "warp_scale": 7, "seed": 73}));
    g.n("weft_ribs", "wave", json!({"frequency": 24, "angle": 90, "phase": 0.0, "wave_type": "sine", "warp": 0.1, "warp_scale": 7, "seed": 75}));
    g.n(
        "threads",
        "blend_gray",
        json!({"mode": "add", "opacity": 0.55}),
    );
    g.c("warp_ribs", "out", "threads", "a")
        .c("weft_ribs", "out", "threads", "b");
    g.n(
        "cloth_hard",
        "blend_gray",
        json!({"mode": "overlay", "opacity": 0.4}),
    );
    g.c("twill", "out", "cloth_hard", "a")
        .c("threads", "out", "cloth_hard", "b");
    g.n("cloth", "blur", json!({"radius": 1.2}));
    g.c("cloth_hard", "out", "cloth", "in");
    g.n(
        "fiber",
        "fbm",
        json!({"scale": 64, "octaves": 3, "gain": 0.6, "seed": 77, "contrast": 1.9}),
    );
    g.n(
        "weave_tex",
        "blend_gray",
        json!({"mode": "overlay", "opacity": 0.45}),
    );
    g.c("cloth", "out", "weave_tex", "a")
        .c("fiber", "out", "weave_tex", "b");
    g.n(
        "slub",
        "value_noise",
        json!({"scale": 3, "seed": 79, "contrast": 1.6}),
    );
    g.n(
        "height",
        "blend_gray",
        json!({"mode": "add", "opacity": 0.08}),
    );
    g.c("weave_tex", "out", "height", "a")
        .c("slub", "out", "height", "b");
    g.n("fabric_ramp", "color_ramp", json!({"mode": "smooth", "stops": "0:#1a2638;0.25:#2a3c55;0.45:#3d5372;0.62:#536b8d;0.8:#6f88aa;1:#9fb4cf"}));
    g.c("weave_tex", "out", "fabric_ramp", "in");
    g.n(
        "slub_color",
        "color_ramp",
        json!({"mode": "linear", "stops": "0:#182234;0.5:#44597a;1:#9eb1cc"}),
    );
    g.c("slub", "out", "slub_color", "in");
    g.n(
        "basecolor",
        "blend",
        json!({"mode": "soft_light", "opacity": 0.3}),
    );
    g.c("fabric_ramp", "out", "basecolor", "a")
        .c("slub_color", "out", "basecolor", "b");
    g.n(
        "roughness",
        "levels",
        json!({"in_low": 0.1, "in_high": 0.9, "gamma": 1.1, "out_low": 0.96, "out_high": 0.74}),
    );
    g.c("weave_tex", "out", "roughness", "in");
    g.n("metallic", "uniform", json!({"value": 0.0}));
    g.n(
        "ao",
        "ambient_occlusion",
        json!({"radius": 4, "intensity": 2.2}),
    );
    g.c("height", "out", "ao", "height");
    g.material("basecolor", "height", "roughness", "metallic", "ao", 3.5);
    g.finish()
}

fn cobblestone() -> Project {
    let mut g = G::new(
        "Cobblestone",
        "Worn cobbles from jittered Voronoi cells with warped outlines, compressed per-stone tone, mineral grain, mossy joints and cavity ambient occlusion.",
        606,
        1024,
    );
    g.n(
        "warp_noise",
        "value_noise",
        json!({"scale": 4, "seed": 81, "contrast": 1.3}),
    );
    g.n(
        "cells",
        "voronoi",
        json!({"scale": 5, "seed": 83, "jitter": 0.95, "mode": "f2-f1", "contrast": 1.15}),
    );
    g.n("cells_warp", "warp", json!({"amount": 0.035}));
    g.c("cells", "out", "cells_warp", "image")
        .c("warp_noise", "out", "cells_warp", "warp_x");
    g.n(
        "stones",
        "levels",
        json!({"in_low": 0.004, "in_high": 0.14, "gamma": 1.9, "out_low": 0.0, "out_high": 1.0}),
    );
    g.c("cells_warp", "out", "stones", "in");
    g.n(
        "cell_ids",
        "voronoi",
        json!({"scale": 5, "seed": 83, "jitter": 0.95, "mode": "cell", "contrast": 1.0}),
    );
    g.n(
        "cell_soft",
        "levels",
        json!({"in_low": 0.05, "in_high": 0.95, "gamma": 1.0, "out_low": 0.5, "out_high": 0.92}),
    );
    g.c("cell_ids", "out", "cell_soft", "in");
    g.n(
        "grain",
        "fbm",
        json!({"scale": 36, "octaves": 4, "gain": 0.5, "seed": 85, "contrast": 1.6}),
    );
    g.n(
        "height0",
        "blend_gray",
        json!({"mode": "overlay", "opacity": 0.7}),
    );
    g.c("cell_soft", "out", "height0", "a")
        .c("stones", "out", "height0", "b");
    g.n(
        "height",
        "blend_gray",
        json!({"mode": "overlay", "opacity": 0.3}),
    );
    g.c("height0", "out", "height", "a")
        .c("grain", "out", "height", "b");
    g.n("stone_color", "color_ramp", json!({"mode": "smooth", "stops": "0:#1e1d19;0.12:#322e27;0.28:#4d463b;0.46:#665c4e;0.64:#7f7362;0.82:#998b76;1:#b2a48d"}));
    g.c("height", "out", "stone_color", "in");
    g.n(
        "pebble",
        "color_ramp",
        json!({"mode": "linear", "stops": "0:#433c34;0.5:#716556;1:#9d8d76"}),
    );
    g.c("cell_soft", "out", "pebble", "in");
    g.n(
        "moss_field",
        "fbm",
        json!({"scale": 7, "octaves": 4, "gain": 0.55, "seed": 87, "contrast": 1.6}),
    );
    g.n(
        "moss_color",
        "color_ramp",
        json!({"mode": "smooth", "stops": "0:#182014;0.45:#2e3f21;0.72:#4b612f;1:#738444"}),
    );
    g.c("moss_field", "out", "moss_color", "in");
    g.n(
        "moss_mask",
        "levels",
        json!({"in_low": 0.02, "in_high": 0.24, "gamma": 1.8, "out_low": 1.0, "out_high": 0.0}),
    );
    g.c("stones", "out", "moss_mask", "in");
    g.n(
        "pebble_mix",
        "blend",
        json!({"mode": "soft_light", "opacity": 0.25}),
    );
    g.c("stone_color", "out", "pebble_mix", "a")
        .c("pebble", "out", "pebble_mix", "b")
        .c("stones", "out", "pebble_mix", "mask");
    g.n(
        "basecolor",
        "blend",
        json!({"mode": "mix", "opacity": 0.55}),
    );
    g.c("pebble_mix", "out", "basecolor", "a")
        .c("moss_color", "out", "basecolor", "b")
        .c("moss_mask", "out", "basecolor", "mask");
    g.n(
        "rough_stone",
        "levels",
        json!({"in_low": 0.1, "in_high": 0.9, "gamma": 1.0, "out_low": 0.95, "out_high": 0.62}),
    );
    g.c("height", "out", "rough_stone", "in");
    g.n(
        "roughness",
        "blend_gray",
        json!({"mode": "add", "opacity": 0.12}),
    );
    g.c("rough_stone", "out", "roughness", "a")
        .c("grain", "out", "roughness", "b");
    g.n("metallic", "uniform", json!({"value": 0.0}));
    g.n(
        "ao",
        "ambient_occlusion",
        json!({"radius": 6, "intensity": 2.2}),
    );
    g.c("height", "out", "ao", "height");
    g.material("basecolor", "height", "roughness", "metallic", "ao", 5.5);
    g.finish()
}

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/materials");
    std::fs::create_dir_all(&dir).expect("create examples/materials");
    for (file, project) in [
        ("brick_wall.glaze", brick_wall()),
        ("wood_planks.glaze", wood_planks()),
        ("rusted_metal.glaze", rusted_metal()),
        ("concrete.glaze", concrete()),
        ("fabric_weave.glaze", fabric_weave()),
        ("cobblestone.glaze", cobblestone()),
    ] {
        let path = dir.join(file);
        save_project(&path, &project).expect("write preset");
        println!(
            "wrote {} ({} nodes, {} connections)",
            path.display(),
            project.nodes.len(),
            project.connections.len()
        );
    }
}
