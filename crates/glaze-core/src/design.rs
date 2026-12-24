//! Offline, deterministic prompt-to-graph recipe engine (v3.2.0).
//!
//! This is a local recipe engine, not a language model: it parses material nouns,
//! finish adjectives, scale words and wear words, then maps them to a built-in
//! graph recipe. No network call and no API key are used. Unknown prompts fall
//! back to a stated closest recipe and never produce an empty graph.

use crate::error::{GlazeError, Result};
use crate::graph::{Connection, Layer, Node, PortRef, Project};
use crate::presets::load_preset;
use crate::recipe_spec::{self, BindingContext, RecipeCatalog, RecipeSpec};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Noise families used to make variants visually and structurally distinct.
pub const NOISE_FAMILIES: [&str; 3] = ["fbm", "turbulence", "voronoi"];

/// One built-in material recipe: a palette, PBR ranges and pattern settings.
#[derive(Debug, Clone, Copy)]
pub struct Recipe {
    /// Short identifier for manifests and MCP results.
    pub id: &'static str,
    /// Human readable recipe name.
    pub name: &'static str,
    /// One-line summary of the base material.
    pub summary: &'static str,
    /// Noun keywords and synonyms that select this recipe.
    pub keywords: &'static [&'static str],
    /// Base colour ramp stops.
    pub palette: &'static str,
    /// Paint coat palette used by the `painted` finish.
    pub paint: &'static str,
    /// Base metallic value, 0..=1.
    pub metallic: f32,
    /// Low roughness end for the base material.
    pub rough_lo: f32,
    /// High roughness end for the base material.
    pub rough_hi: f32,
    /// Base pattern scale at medium prompt scale.
    pub base_scale: f32,
    /// Normal map strength on the material node.
    pub normal_strength: f32,
    /// Quick example prompt for this recipe.
    pub example: &'static str,
}

/// All built-in recipes in matching order.
pub const RECIPES: &[Recipe] = &[
    Recipe {
        id: "iron",
        name: "Iron & Steel",
        summary: "Dark ferrous metal with fine pitting and a satin-to-brushed finish.",
        keywords: &[
            "iron", "steel", "metal", "plate", "sheet", "alloy", "ferrous", "stainless",
            "cast iron", "steel plate", "iron plate", "metal plate",
        ],
        palette: "0:#171a1e;0.3:#333940;0.55:#56606a;0.78:#85909a;1:#c3cbd2",
        paint: "0:#0b3a44;0.45:#12616f;0.8:#2b8794;1:#69b6c0",
        metallic: 0.92,
        rough_lo: 0.28,
        rough_hi: 0.62,
        base_scale: 6.0,
        normal_strength: 5.0,
        example: "rusty iron plate",
    },
    Recipe {
        id: "brass",
        name: "Brass",
        summary: "Warm yellow-gold metal with soft tarnish variation.",
        keywords: &["brass", "bronze", "gold", "golden"],
        palette: "0:#2b1d0a;0.3:#6d4b18;0.55:#a77a2a;0.78:#d4a64a;1:#f2d58c",
        paint: "0:#1d3540;0.45:#35616d;0.8:#5b95a0;1:#a8d2d8",
        metallic: 1.0,
        rough_lo: 0.18,
        rough_hi: 0.46,
        base_scale: 7.0,
        normal_strength: 4.0,
        example: "worn brass",
    },
    Recipe {
        id: "copper",
        name: "Copper",
        summary: "Red-orange metal with aged patina variation.",
        keywords: &["copper", "patina", "verdigris"],
        palette: "0:#30140c;0.3:#6e3018;0.55:#a6522a;0.78:#ce7b45;1:#e9b284",
        paint: "0:#153b34;0.45:#2c6e5e;0.8:#55a08a;1:#a5d4c1",
        metallic: 0.96,
        rough_lo: 0.22,
        rough_hi: 0.52,
        base_scale: 7.0,
        normal_strength: 4.5,
        example: "polished copper",
    },
    Recipe {
        id: "slate",
        name: "Slate",
        summary: "Blue-grey layered stone for roofs and cladding.",
        keywords: &["slate", "roof", "shingle", "shingles", "cladding"],
        palette: "0:#141b20;0.3:#2a3740;0.55:#445661;0.78:#6c7f89;1:#a8b6bd",
        paint: "0:#5a1f18;0.45:#8b3327;0.8:#b95443;1:#e09b8b",
        metallic: 0.0,
        rough_lo: 0.5,
        rough_hi: 0.82,
        base_scale: 5.0,
        normal_strength: 6.0,
        example: "wet slate roof",
    },
    Recipe {
        id: "stone",
        name: "Stone",
        summary: "Neutral grey stone with mottled mineral variation.",
        keywords: &[
            "stone", "rock", "granite", "sandstone", "cobble", "cobblestone", "flagstone",
            "pavement", "pebble", "mineral",
        ],
        palette: "0:#302e2a;0.3:#57534c;0.55:#7b766c;0.78:#a19b8f;1:#cbc4b6",
        paint: "0:#4a3a18;0.45:#7d642a;0.8:#b39343;1:#e0c98d",
        metallic: 0.0,
        rough_lo: 0.62,
        rough_hi: 0.92,
        base_scale: 5.0,
        normal_strength: 6.0,
        example: "worn stone",
    },
    Recipe {
        id: "brick",
        name: "Brick",
        summary: "Red clay masonry with mortar joints and tonal variation.",
        keywords: &["brick", "bricks", "masonry", "wall", "terracotta"],
        palette: "0:#4b2a22;0.3:#70463a;0.55:#8f4f3e;0.78:#b06a55;1:#d19b85",
        paint: "0:#4b4520;0.45:#7b7332;0.8:#b0a54c;1:#ded59a",
        metallic: 0.0,
        rough_lo: 0.68,
        rough_hi: 0.95,
        base_scale: 8.0,
        normal_strength: 7.0,
        example: "weathered brick wall",
    },
    Recipe {
        id: "wood",
        name: "Wood",
        summary: "Grain-lined timber with warm brown tone variation.",
        keywords: &[
            "wood", "timber", "plank", "planks", "oak", "log", "lumber", "floor", "floorboards", "trim",
        ],
        palette: "0:#1a120c;0.25:#3b2718;0.5:#6a4528;0.72:#9a6a42;1:#d7b086",
        paint: "0:#173c36;0.45:#2e6b5f;0.8:#58a08f;1:#a9d6ca",
        metallic: 0.0,
        rough_lo: 0.5,
        rough_hi: 0.82,
        base_scale: 4.0,
        normal_strength: 5.0,
        example: "painted wood",
    },
    Recipe {
        id: "fabric",
        name: "Fabric",
        summary: "Woven cloth with crossing threads and soft fibre fuzz.",
        keywords: &[
            "fabric", "cloth", "textile", "woven", "weave", "canvas", "burlap", "velvet",
            "cotton", "linen", "denim",
        ],
        palette: "0:#141d2b;0.25:#26374d;0.5:#3c5574;0.78:#6a86a8;1:#a9bdd4",
        paint: "0:#3a1f37;0.45:#6a3a63;0.8:#9c5d92;1:#d2aacb",
        metallic: 0.0,
        rough_lo: 0.84,
        rough_hi: 0.97,
        base_scale: 6.0,
        normal_strength: 3.5,
        example: "worn fabric",
    },
    Recipe {
        id: "concrete",
        name: "Concrete",
        summary: "Cast grey concrete with pores, mottling and soft stains.",
        keywords: &["concrete", "cement", "plaster", "stucco", "mortar"],
        palette: "0:#3a3834;0.3:#625e58;0.55:#847f77;0.78:#a29c92;1:#c2bcb1",
        paint: "0:#3c2418;0.45:#6e4228;0.8:#a56a3f;1:#d6a77d",
        metallic: 0.0,
        rough_lo: 0.8,
        rough_hi: 0.96,
        base_scale: 5.0,
        normal_strength: 3.5,
        example: "worn concrete",
    },
    Recipe {
        id: "marble",
        name: "Marble",
        summary: "Pale polished stone with dark winding veins.",
        keywords: &["marble", "vein", "veined", "quartz"],
        palette: "0:#4b4f55;0.25:#888d94;0.45:#d9d6cf;0.72:#f4f1ea;1:#ffffff",
        paint: "0:#2c2940;0.45:#514b76;0.8:#8378ad;1:#c2bbdf",
        metallic: 0.0,
        rough_lo: 0.12,
        rough_hi: 0.35,
        base_scale: 4.0,
        normal_strength: 2.0,
        example: "polished marble",
    },
    Recipe {
        id: "leather",
        name: "Leather",
        summary: "Tanned hide with fine pebbled grain and warm brown tone.",
        keywords: &["leather", "hide", "suede"],
        palette: "0:#1f120b;0.3:#442715;0.55:#6f4424;0.78:#9a6a3f;1:#c89a6d",
        paint: "0:#261e3a;0.45:#46386a;0.8:#7360a0;1:#b5a6d6",
        metallic: 0.0,
        rough_lo: 0.48,
        rough_hi: 0.72,
        base_scale: 9.0,
        normal_strength: 4.0,
        example: "worn leather",
    },
    Recipe {
        id: "asphalt",
        name: "Asphalt",
        summary: "Dark aggregate road surface with fine pores.",
        keywords: &["asphalt", "tarmac", "road", "bitumen"],
        palette: "0:#0e0f10;0.3:#222426;0.55:#3c3f42;0.78:#5d6165;1:#8b9095",
        paint: "0:#4a3c14;0.45:#7d6720;0.8:#b59a3a;1:#e4d189",
        metallic: 0.0,
        rough_lo: 0.82,
        rough_hi: 0.98,
        base_scale: 8.0,
        normal_strength: 6.0,
        example: "wet asphalt",
    },
];

/// Look up a built-in recipe by id.
pub fn recipe(id: &str) -> Option<&'static Recipe> {
    RECIPES.iter().find(|r| r.id == id)
}

/// Finish adjectives understood by the prompt parser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finish {
    Rusty,
    Wet,
    Worn,
    Polished,
    Painted,
    Fabric,
}

impl Finish {
    /// Canonical name used in manifests, docs and UI tags.
    pub fn as_str(self) -> &'static str {
        match self {
            Finish::Rusty => "rusty",
            Finish::Wet => "wet",
            Finish::Worn => "worn",
            Finish::Polished => "polished",
            Finish::Painted => "painted",
            Finish::Fabric => "fabric",
        }
    }
}

/// Parsed prompt: the user text plus parsed noun, finishes, scale and wear.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParsedPrompt {
    /// Original prompt text as given.
    pub raw: String,
    /// Matched noun keyword, if any.
    pub subject: Option<String>,
    /// Selected recipe id.
    pub recipe_id: String,
    /// Selected recipe display name.
    pub recipe_name: String,
    /// True when a noun keyword matched exactly; false for closest-match fallback.
    pub matched: bool,
    /// Human readable fallback note when no noun matched.
    pub fallback: Option<String>,
    /// Parsed finish adjectives in canonical order.
    pub finishes: Vec<String>,
    /// Scale multiplier from small/fine vs large/coarse words.
    pub scale: f32,
    /// Base wear amount 0..=1 before variant offsets.
    pub wear: f64,
    /// Words the parser did not use as a noun, finish, scale or wear term.
    pub ignored_terms: Vec<String>,
    /// True when the selected recipe comes from the user recipe folder.
    #[serde(default)]
    pub user_supplied: bool,
    /// Blend selection when the prompt names two different materials.
    #[serde(default)]
    pub blend: Option<BlendInfo>,
    /// Plain note when a blend was requested but could not be built.
    #[serde(default)]
    pub blend_note: Option<String>,
}

/// One additional material layer in an N-way blend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlendLayerInfo {
    /// Layer material recipe id.
    pub recipe_id: String,
    /// Layer material display name.
    pub recipe_name: String,
    /// Layer material keyword that matched in the prompt.
    pub keyword: String,
    /// True when the layer recipe comes from the user recipe folder.
    #[serde(default)]
    pub user_supplied: bool,
}

/// A two-, three- or four-material blend chosen from one prompt. The legacy
/// `base_*` and `layer_*` fields describe the first two materials; `layers`
/// lists every material above the base in stack order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlendInfo {
    /// Base material recipe id.
    pub base_recipe_id: String,
    /// Base material display name.
    pub base_recipe_name: String,
    /// First layer material recipe id.
    pub layer_recipe_id: String,
    /// First layer material display name.
    pub layer_recipe_name: String,
    /// First layer material keyword that matched in the prompt.
    pub layer_keyword: String,
    /// True when the first layer recipe comes from the user recipe folder.
    #[serde(default)]
    pub layer_user_supplied: bool,
    /// Every material above the base, in layer stack order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<BlendLayerInfo>,
    /// Material count including the base (2, 3, 4, ...).
    #[serde(default)]
    pub material_count: usize,
}

/// One generated variant: a complete editable project plus metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesignVariant {
    /// Zero-based variant index.
    pub index: usize,
    /// One-based display number.
    pub number: usize,
    /// Variant display name.
    pub name: String,
    /// Master seed for this variant.
    pub seed: u64,
    /// Primary height noise family (`fbm`, `turbulence` or `voronoi`).
    pub noise_family: String,
    /// Wear amount 0..=1 used in this variant.
    pub wear: f64,
    /// Complete valid editable project.
    pub project: Project,
}

/// Result of prompt-to-graph generation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesignResult {
    /// Parsed prompt and match metadata.
    pub parsed: ParsedPrompt,
    /// Base seed used to derive variant seeds.
    pub seed: u64,
    /// Generated variants in display order.
    pub variants: Vec<DesignVariant>,
    /// One-line honesty note for UI and manifests.
    pub engine_note: String,
}

/// Summary of a design result without the project graphs (for JSON manifests).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesignSummary {
    pub parsed: ParsedPrompt,
    pub seed: u64,
    pub variants: Vec<VariantSummary>,
    pub engine_note: String,
}

/// Metadata for one generated variant without its graph.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VariantSummary {
    pub index: usize,
    pub number: usize,
    pub name: String,
    pub seed: u64,
    pub noise_family: String,
    pub wear: f64,
    pub file: String,
    pub node_count: usize,
    pub connection_count: usize,
    pub resolution: u32,
}

impl DesignResult {
    /// Summary suitable for `design.json` manifests.
    pub fn summary(&self) -> DesignSummary {
        DesignSummary {
            parsed: self.parsed.clone(),
            seed: self.seed,
            variants: self
                .variants
                .iter()
                .enumerate()
                .map(|(i, v)| VariantSummary {
                    index: v.index,
                    number: v.number,
                    name: v.name.clone(),
                    seed: v.seed,
                    noise_family: v.noise_family.clone(),
                    wear: v.wear,
                    file: variant_file_name(i + 1),
                    node_count: v.project.nodes.len(),
                    connection_count: v.project.connections.len(),
                    resolution: v.project.resolution,
                })
                .collect(),
            engine_note: self.engine_note.clone(),
        }
    }
}

/// File name used for a variant number (one-based).
pub fn variant_file_name(number: usize) -> String {
    format!("variant-{number}.glaze")
}

fn tokenize(text: &str) -> Vec<String> {
    text.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| t.to_string())
        .collect()
}

fn contains_phrase(tokens: &[String], phrase: &str) -> Option<(usize, usize)> {
    let words: Vec<&str> = phrase.split_whitespace().collect();
    if words.is_empty() || words.len() > tokens.len() {
        return None;
    }
    (0..=tokens.len() - words.len()).find_map(|start| {
        words
            .iter()
            .enumerate()
            .all(|(i, w)| tokens[start + i] == *w)
            .then_some((start, start + words.len()))
    })
}

fn finish_for_word(word: &str) -> Option<Finish> {
    match word {
        "rusty" | "rusted" | "rust" | "corroded" | "corrosion" | "oxidised" | "oxidized" => {
            Some(Finish::Rusty)
        }
        "wet" | "damp" | "soaked" | "rainy" | "rained" | "moist" => Some(Finish::Wet),
        "worn" | "weathered" | "aged" | "old" | "battered" | "scratched" | "scuffed"
        | "chipped" | "eroded" | "distressed" => Some(Finish::Worn),
        "polished" | "glossy" | "shiny" | "burnished" | "lacquered" | "smooth" => {
            Some(Finish::Polished)
        }
        "painted" | "paint" | "enamel" | "coated" | "varnished" => Some(Finish::Painted),
        "fabric" | "woven" | "weave" | "woven-fabric" | "knitted" | "textile" => {
            Some(Finish::Fabric)
        }
        _ => None,
    }
}

fn bigram_similarity(a: &str, b: &str) -> f32 {
    let ga: Vec<(char, char)> = a
        .chars()
        .collect::<Vec<_>>()
        .windows(2)
        .map(|w| (w[0], w[1]))
        .collect();
    let gb: Vec<(char, char)> = b
        .chars()
        .collect::<Vec<_>>()
        .windows(2)
        .map(|w| (w[0], w[1]))
        .collect();
    if ga.is_empty() || gb.is_empty() {
        return if a == b { 1.0 } else { 0.0 };
    }
    let mut hits = 0usize;
    for g in &ga {
        if gb.contains(g) {
            hits += 1;
        }
    }
    (2.0 * hits as f32) / (ga.len() + gb.len()) as f32
}

fn fallback_recipe(tokens: &[String], finishes: &[Finish]) -> &'static Recipe {
    // If the prompt has a finish that strongly implies a base material, prefer it.
    if finishes.contains(&Finish::Rusty) {
        return recipe("iron").unwrap();
    }
    if finishes.contains(&Finish::Fabric) {
        return recipe("fabric").unwrap();
    }
    if finishes.contains(&Finish::Painted) {
        return recipe("wood").unwrap();
    }
    let joined = tokens.join(" ");
    let mut best = &RECIPES[0];
    let mut best_score = -1.0f32;
    for r in RECIPES {
        let mut score = bigram_similarity(&joined, r.id) * 0.6;
        for k in r.keywords {
            score = score.max(bigram_similarity(&joined, k));
            for t in tokens {
                score = score.max(bigram_similarity(t, k) * 0.75);
            }
        }
        if score > best_score {
            best_score = score;
            best = r;
        }
    }
    best
}

/// Parse a prompt into recipe, finishes, scale and wear. Empty prompts are a
/// usage error; unknown prompts fall back to a stated closest recipe.
///
/// Material keywords from built-in recipes and valid user recipe specs rank
/// together by longest keyword phrase. A prompt that names two different
/// materials selects a blended material stack; if a blend word is present but no
/// second material matches, the prompt says so and uses the single recipe.
pub fn parse_prompt(text: &str) -> Result<ParsedPrompt> {
    let raw = text.trim().to_string();
    if raw.is_empty() {
        return Err(GlazeError::usage(
            "prompt is empty; try a material description such as \"rusty iron plate\"",
        ));
    }
    let tokens = tokenize(&raw);
    if tokens.is_empty() {
        return Err(GlazeError::usage(
            "prompt has no words; try a material description such as \"wet slate roof\"",
        ));
    }
    let catalog = recipe_spec::load_custom_recipes();

    #[derive(Clone)]
    struct Matcher {
        id: String,
        name: String,
        user: bool,
        keyword: String,
    }
    let mut matchers: Vec<Matcher> = Vec::new();
    for r in RECIPES {
        for k in r.keywords {
            matchers.push(Matcher {
                id: r.id.to_string(),
                name: r.name.to_string(),
                user: false,
                keyword: (*k).to_string(),
            });
        }
    }
    for spec in &catalog.recipes {
        for k in &spec.keywords.material {
            matchers.push(Matcher {
                id: spec.id.clone(),
                name: spec.name.clone(),
                user: true,
                keyword: k.clone(),
            });
        }
    }
    #[derive(Clone)]
    struct Found {
        start: usize,
        end: usize,
        id: String,
        name: String,
        user: bool,
        keyword: String,
    }
    let mut found: Vec<Found> = Vec::new();
    for m in &matchers {
        if let Some((start, end)) = contains_phrase(&tokens, &m.keyword) {
            found.push(Found {
                start,
                end,
                id: m.id.clone(),
                name: m.name.clone(),
                user: m.user,
                keyword: m.keyword.clone(),
            });
        }
    }
    // Longest keyword wins at the same start; built-ins win exact ties.
    found.sort_by(|a, b| {
        a.start
            .cmp(&b.start)
            .then_with(|| b.end.cmp(&a.end))
            .then_with(|| a.user.cmp(&b.user))
            .then_with(|| a.id.cmp(&b.id))
    });
    let mut selected: Vec<Found> = Vec::new();
    for f in found {
        if selected
            .iter()
            .any(|s| f.start < s.end && s.start < f.end)
        {
            continue;
        }
        // A generic trim/finish word after a material name qualifies that
        // material ("copper trim"), it does not add another material.
        if matches!(
            f.keyword.as_str(),
            "trim" | "trimmed" | "finish" | "surface" | "accent" | "detail"
        ) && selected.iter().any(|s| s.end == f.start)
        {
            continue;
        }
        selected.push(f);
    }
    let mut groups: Vec<Found> = Vec::new();
    for f in &selected {
        if !groups.iter().any(|g| g.id == f.id) {
            groups.push(f.clone());
        }
    }
    // Detect a blend request even when only one material matches.
    let blend_requested = tokens
        .iter()
        .any(|t| matches!(t.as_str(), "with" | "and" | "plus" | "over" | "onto" | "blend" | "mixed"))
        || raw.contains(" + ");

    let mut used = vec![false; tokens.len()];
    for f in &selected {
        for u in used.iter_mut().take(f.end).skip(f.start) {
            *u = true;
        }
    }

    // Custom slot keywords from valid user recipes.
    let mut custom_finish: std::collections::BTreeMap<String, Finish> =
        std::collections::BTreeMap::new();
    let mut custom_scale: std::collections::BTreeMap<String, f32> =
        std::collections::BTreeMap::new();
    let mut custom_wear: std::collections::BTreeMap<String, f32> =
        std::collections::BTreeMap::new();
    for spec in &catalog.recipes {
        for (word, target) in &spec.keywords.finish {
            let finish = match target.as_str() {
                "rusty" => Finish::Rusty,
                "wet" => Finish::Wet,
                "worn" => Finish::Worn,
                "polished" => Finish::Polished,
                "painted" => Finish::Painted,
                "fabric" => Finish::Fabric,
                _ => continue,
            };
            custom_finish.entry(word.clone()).or_insert(finish);
        }
        for (word, mult) in &spec.keywords.scale {
            custom_scale.entry(word.clone()).or_insert(*mult);
        }
        for (word, intensity) in &spec.keywords.wear {
            custom_wear.entry(word.clone()).or_insert(*intensity);
        }
    }

    let mut finishes: Vec<Finish> = Vec::new();
    let mut scale = 1.0f32;
    let mut intensity = 1.0f32;
    let mut ignored = Vec::new();

    // Finish words are recognised even when the same token also named the noun
    // (for example "fabric" or "weathered brick wall").
    for (idx, token) in tokens.iter().enumerate() {
        if let Some(f) = finish_for_word(token).or_else(|| custom_finish.get(token).copied()) {
            if !finishes.contains(&f) {
                finishes.push(f);
            }
            used[idx] = true;
        }
    }

    let mut i = 0usize;
    while i < tokens.len() {
        let w = tokens[i].as_str();
        if used[i] {
            i += 1;
            continue;
        }
        if let Some(mult) = custom_scale.get(w) {
            scale = *mult;
            used[i] = true;
            i += 1;
            continue;
        }
        if let Some(value) = custom_wear.get(w) {
            intensity = *value;
            used[i] = true;
            i += 1;
            continue;
        }
        match w {
            "fine" | "small" | "tiny" | "micro" | "detailed" | "detail" | "mini" => {
                scale = 1.6;
                used[i] = true;
            }
            "large" | "big" | "macro" | "coarse" | "chunky" | "huge" | "giant" => {
                scale = 0.58;
                used[i] = true;
            }
            "medium" | "normal" | "standard" => {
                scale = 1.0;
                used[i] = true;
            }
            "light" | "lightly" | "slight" | "slightly" | "subtle" | "mild" | "mildly" => {
                intensity = 0.5;
                used[i] = true;
            }
            "heavy" | "heavily" | "severe" | "severely" | "extreme" | "badly" | "very" => {
                intensity = 1.45;
                used[i] = true;
            }
            _ => {}
        }
        i += 1;
    }

    let mut blend: Option<BlendInfo> = None;
    let (selected_recipe, matched, subject, fallback, user_supplied, blend_note) = match groups.first() {
        Some(base) => {
            let mut note: Option<String> = None;
            if let Some(layer) = groups.get(1) {
                let layers: Vec<BlendLayerInfo> = groups[1..]
                    .iter()
                    .map(|g| BlendLayerInfo {
                        recipe_id: g.id.clone(),
                        recipe_name: g.name.clone(),
                        keyword: g.keyword.clone(),
                        user_supplied: g.user,
                    })
                    .collect();
                blend = Some(BlendInfo {
                    base_recipe_id: base.id.clone(),
                    base_recipe_name: base.name.clone(),
                    layer_recipe_id: layer.id.clone(),
                    layer_recipe_name: layer.name.clone(),
                    layer_keyword: layer.keyword.clone(),
                    layer_user_supplied: layer.user,
                    material_count: layers.len() + 1,
                    layers,
                });
            } else if blend_requested {
                note = Some(format!(
                    "Cannot blend \"{raw}\": no second material recipe matched. Using the closest single recipe {} ({}).",
                    base.name, base.id
                ));
            }
            (
                (base.id.clone(), base.name.clone(), base.user, base.keyword.clone()),
                true,
                Some(if groups.len() > 1 {
                    groups
                        .iter()
                        .map(|g| g.keyword.clone())
                        .collect::<Vec<_>>()
                        .join(" + ")
                } else {
                    base.keyword.clone()
                }),
                None,
                base.user,
                note,
            )
        }
        None => {
            let r = fallback_recipe(&tokens, &finishes);
            let mut note = format!(
                "No recipe matched \"{raw}\". Closest match: {} ({}). The local recipe engine uses keyword similarity, not a language model.",
                r.name, r.id
            );
            let mut blend_text: Option<String> = None;
            if blend_requested {
                let text = format!(
                    "Cannot blend \"{raw}\": no material recipe matched. Using the closest single recipe {} ({}).",
                    r.name, r.id
                );
                blend_text = Some(text.clone());
                note.push(' ');
                note.push_str(&text);
            }
            (
                (r.id.to_string(), r.name.to_string(), false, String::new()),
                false,
                None,
                Some(note),
                false,
                blend_text,
            )
        }
    };
    let (recipe_id, recipe_name, _base_matched_kind, base_keyword) = selected_recipe;

    for (idx, t) in tokens.iter().enumerate() {
        if !used[idx] {
            ignored.push(t.clone());
        }
    }
    if !base_keyword.is_empty() {
        let words: Vec<&str> = base_keyword.split_whitespace().collect();
        ignored.retain(|t| !words.contains(&t.as_str()));
    }
    // Remove custom keyword words that matched from ignored.
    if let Some(subject) = &subject {
        for part in subject.split('+') {
            for w in part.split_whitespace() {
                let wl = w.to_ascii_lowercase();
                ignored.retain(|t| t != &wl);
            }
        }
    }

    let mut wear = 0.25f32;
    let mut any_finish = false;
    for f in &finishes {
        any_finish = true;
        let base = match f {
            Finish::Rusty => 0.7,
            Finish::Wet => 0.22,
            Finish::Worn => 0.62,
            Finish::Polished => 0.05,
            Finish::Painted => 0.32,
            Finish::Fabric => 0.18,
        };
        wear = wear.max(base);
    }
    if !any_finish {
        wear = 0.25;
        if !custom_wear.is_empty() {
            wear *= intensity;
        }
    }
    wear = (wear * intensity).clamp(0.02, 1.0);

    Ok(ParsedPrompt {
        raw,
        subject,
        recipe_id,
        recipe_name,
        matched,
        fallback,
        finishes: finishes.iter().map(|f| f.as_str().to_string()).collect(),
        scale,
        wear: ((wear * 1000.0).round() / 1000.0) as f64,
        ignored_terms: ignored,
        user_supplied,
        blend,
        blend_note,
    })
}

struct Builder {
    project: Project,
    col: f32,
    row: f32,
}

impl Builder {
    fn new(name: &str, seed: u64, resolution: u32, description: String) -> Self {
        let mut project = Project::empty(name);
        project.resolution = resolution;
        project.seed = seed;
        project.description = description;
        Self {
            project,
            col: 0.0,
            row: 0.0,
        }
    }

    fn place(&mut self) -> (f32, f32) {
        let pos = (40.0 + self.col * 250.0, 40.0 + self.row * 120.0);
        self.row += 1.0;
        if self.row > 7.0 {
            self.row = 0.0;
            self.col += 1.0;
        }
        pos
    }

    fn add(&mut self, mut node: Node) -> String {
        let (x, y) = self.place();
        node.position = Some([x, y]);
        let id = node.id.clone();
        self.project.add_node(node);
        id
    }

    fn link(&mut self, from: &str, from_port: &str, to: &str, to_port: &str) {
        self.project
            .connect(from, from_port, to, to_port);
    }
}

fn noise_node(id: &str, family: &str, scale: f32, seed: u64, contrast: f32) -> Node {
    let scale = (scale.round() as i64).max(1);
    match family {
        "turbulence" => Node::new(id, "turbulence")
            .with_param("scale", scale)
            .with_param("octaves", 4u64)
            .with_param("gain", 0.55)
            .with_param("contrast", contrast)
            .with_param("seed", seed),
        "voronoi" => Node::new(id, "voronoi")
            .with_param("scale", scale)
            .with_param("jitter", 0.92)
            .with_param("mode", "f1")
            .with_param("contrast", contrast)
            .with_param("seed", seed),
        _ => Node::new(id, "fbm")
            .with_param("scale", scale)
            .with_param("octaves", 5u64)
            .with_param("gain", 0.55)
            .with_param("contrast", contrast)
            .with_param("seed", seed),
    }
}

fn waves_node(id: &str, angle: f32, frequency: f32, seed: u64) -> Node {
    Node::new(id, "wave")
        .with_param("angle", angle)
        .with_param("frequency", (frequency.round() as i64).clamp(1, 32))
        .with_param("phase", 0.0)
        .with_param("seed", seed)
        .with_param("warp", 0.25)
        .with_param("warp_scale", 4u64)
        .with_param("wave_type", "sine")
}

fn build_project(
    parsed: &ParsedPrompt,
    base_recipe: &Recipe,
    variant_index: usize,
    variant_count: usize,
    variant_seed: u64,
    family: &str,
    wear: f32,
    resolution: u32,
) -> Project {
    let seed = variant_seed;
    let scale_word = parsed.scale;
    let finishes: Vec<Finish> = parsed
        .finishes
        .iter()
        .filter_map(|f| match f.as_str() {
            "rusty" => Some(Finish::Rusty),
            "wet" => Some(Finish::Wet),
            "worn" => Some(Finish::Worn),
            "polished" => Some(Finish::Polished),
            "painted" => Some(Finish::Painted),
            "fabric" => Some(Finish::Fabric),
            _ => None,
        })
        .collect();

    let title_prompt = parsed
        .raw
        .split_whitespace()
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let name = format!(
        "{} - Variant {} ({})",
        title_prompt,
        variant_index + 1,
        family
    );
    let description = format!(
        "Prompt: \"{}\"\nRecipe: {} ({}). Finish: {}. Noise family: {}. Variant seed: {}. Wear: {:.2}. Scale: {:.2}.\nBuilt offline by the Glaze local recipe engine (not a language model).{}{}",
        parsed.raw,
        base_recipe.name,
        base_recipe.id,
        if finishes.is_empty() {
            "none".to_string()
        } else {
            finishes
                .iter()
                .map(|f| f.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        },
        family,
        seed,
        wear,
        scale_word,
        parsed
            .fallback
            .as_ref()
            .map(|f| format!("\nNote: {f}"))
            .unwrap_or_default(),
        ""
    );
    let mut b = Builder::new(&name, seed, resolution, description);

    let has_fabric = finishes.contains(&Finish::Fabric) || base_recipe.id == "fabric";
    let has_rust = finishes.contains(&Finish::Rusty);
    let has_wet = finishes.contains(&Finish::Wet);
    let has_worn = finishes.contains(&Finish::Worn);
    let has_polished = finishes.contains(&Finish::Polished);
    let has_painted = finishes.contains(&Finish::Painted);

    // --- Height field -------------------------------------------------------
    let primary_scale = base_recipe.base_scale * scale_word;
    let h_a = b.add(noise_node(
        "height_noise",
        family,
        primary_scale,
        seed + 11,
        1.45,
    ));
    let secondary_family = if family == "fbm" {
        "turbulence"
    } else {
        "fbm"
    };
    let h_b = b.add(noise_node(
        "height_detail",
        secondary_family,
        primary_scale * 3.8,
        seed + 23,
        1.5,
    ));
    let h_mix = b.add(
        Node::new("height_blend", "blend_gray")
            .with_param("mode", "overlay")
            .with_param("opacity", 0.42),
    );
    b.link(&h_a, "out", &h_mix, "a");
    b.link(&h_b, "out", &h_mix, "b");
    let mut height = h_mix;

    if has_fabric {
        let nx = b.add(waves_node("weave_warp", 0.0, 24.0 * scale_word, seed + 31));
        let ny = b.add(waves_node("weave_weft", 90.0, 24.0 * scale_word, seed + 37));
        let nt = b.add(waves_node("weave_twill", 45.0, 16.0 * scale_word, seed + 41));
        let ribs = b.add(
            Node::new("weave_ribs", "blend_gray")
                .with_param("mode", "add")
                .with_param("opacity", 0.55),
        );
        b.link(&nx, "out", &ribs, "a");
        b.link(&ny, "out", &ribs, "b");
        let twill = b.add(
            Node::new("weave_mix", "blend_gray")
                .with_param("mode", "overlay")
                .with_param("opacity", 0.38),
        );
        b.link(&nt, "out", &twill, "a");
        b.link(&ribs, "out", &twill, "b");
        let woven = b.add(
            Node::new("weave_height", "blend_gray")
                .with_param("mode", "overlay")
                .with_param("opacity", 0.65),
        );
        b.link(&height, "out", &woven, "a");
        b.link(&twill, "out", &woven, "b");
        height = woven;
    }

    // --- Base colour --------------------------------------------------------
    let base_ramp = b.add(
        Node::new("base_palette", "color_ramp")
            .with_param("stops", base_recipe.palette)
            .with_param("mode", "smooth"),
    );
    b.link(&height, "out", &base_ramp, "in");
    let mut basecolor = base_ramp;

    // --- Base roughness and metallic ---------------------------------------
    let mut metallic = b.add(
        Node::new("metallic_value", "uniform").with_param("value", base_recipe.metallic),
    );
    let roughness_src = b.add(
        Node::new("roughness_base", "levels")
            .with_param("in_low", 0.1)
            .with_param("in_high", 0.9)
            .with_param("gamma", 1.0)
            .with_param("out_low", base_recipe.rough_hi)
            .with_param("out_high", base_recipe.rough_lo),
    );
    b.link(&height, "out", &roughness_src, "in");
    let mut roughness = roughness_src;

    // --- Finish: rusty ------------------------------------------------------
    if has_rust {
        let rust_noise = b.add(noise_node(
            "rust_field",
            secondary_family,
            primary_scale * 0.6,
            seed + 53,
            1.6,
        ));
        let rust_threshold = 0.68 - 0.28 * wear;
        let rust_mask = b.add(
            Node::new("rust_mask", "levels")
                .with_param("in_low", rust_threshold)
                .with_param("in_high", (rust_threshold + 0.16).min(0.98))
                .with_param("gamma", 1.25)
                .with_param("out_low", 0.0)
                .with_param("out_high", 1.0),
        );
        b.link(&rust_noise, "out", &rust_mask, "in");
        let rust_fine = b.add(noise_node(
            "rust_detail",
            "turbulence",
            primary_scale * 4.2,
            seed + 59,
            1.7,
        ));
        let rust_color = b.add(
            Node::new("rust_palette", "color_ramp")
                .with_param(
                    "stops",
                    "0:#2a140c;0.25:#542813;0.45:#7c3b1c;0.65:#9a4b23;0.82:#b15f30;1:#cc8851",
                )
                .with_param("mode", "smooth"),
        );
        b.link(&rust_fine, "out", &rust_color, "in");
        let rust_mix = b.add(
            Node::new("rust_mix", "blend")
                .with_param("mode", "mix")
                .with_param("opacity", 0.92),
        );
        b.link(&basecolor, "out", &rust_mix, "a");
        b.link(&rust_color, "out", &rust_mix, "b");
        b.link(&rust_mask, "out", &rust_mix, "mask");
        basecolor = rust_mix;
        let rust_rough = b.add(
            Node::new("rust_roughness", "levels")
                .with_param("in_low", 0.0)
                .with_param("in_high", 1.0)
                .with_param("out_low", base_recipe.rough_lo)
                .with_param("out_high", 0.94),
        );
        b.link(&rust_mask, "out", &rust_rough, "in");
        let rough_mix = b.add(
            Node::new("rust_rough_mix", "blend_gray")
                .with_param("mode", "mix")
                .with_param("opacity", 1.0),
        );
        b.link(&roughness, "out", &rough_mix, "a");
        b.link(&rust_rough, "out", &rough_mix, "b");
        b.link(&rust_mask, "out", &rough_mix, "mask");
        roughness = rough_mix;
        let rust_metal = b.add(
            Node::new("rust_metallic", "levels")
                .with_param("in_low", 0.0)
                .with_param("in_high", 1.0)
                .with_param("out_low", base_recipe.metallic)
                .with_param("out_high", 0.04),
        );
        b.link(&rust_mask, "out", &rust_metal, "in");
        metallic = rust_metal;
        let rust_height = b.add(
            Node::new("rust_height", "blend_gray")
                .with_param("mode", "add")
                .with_param("opacity", (0.06 + 0.12 * wear).min(0.3)),
        );
        b.link(&height, "out", &rust_height, "a");
        b.link(&rust_mask, "out", &rust_height, "b");
        height = rust_height;
    }

    // --- Finish: wet --------------------------------------------------------
    if has_wet {
        let wet_field = b.add(noise_node(
            "wet_field",
            "fbm",
            primary_scale * 0.9,
            seed + 67,
            1.4,
        ));
        let wet_threshold = 0.58 - 0.2 * wear;
        let wet_mask = b.add(
            Node::new("wet_mask", "levels")
                .with_param("in_low", wet_threshold)
                .with_param("in_high", (wet_threshold + 0.2).min(0.97))
                .with_param("gamma", 1.0)
                .with_param("out_low", 0.0)
                .with_param("out_high", 1.0),
        );
        b.link(&wet_field, "out", &wet_mask, "in");
        let wet_dark = b.add(
            Node::new("wet_dark_palette", "color_ramp")
                .with_param("stops", "0:#666666;0.5:#3c3c3c;1:#1a1a1a")
                .with_param("mode", "linear"),
        );
        b.link(&wet_field, "out", &wet_dark, "in");
        let wet_mix = b.add(
            Node::new("wet_darken", "blend")
                .with_param("mode", "multiply")
                .with_param("opacity", 0.5),
        );
        b.link(&basecolor, "out", &wet_mix, "a");
        b.link(&wet_dark, "out", &wet_mix, "b");
        b.link(&wet_mask, "out", &wet_mix, "mask");
        basecolor = wet_mix;
        let wet_rough = b.add(
            Node::new("wet_roughness", "levels")
                .with_param("in_low", 0.0)
                .with_param("in_high", 1.0)
                .with_param("out_low", base_recipe.rough_hi.min(0.85))
                .with_param("out_high", 0.08),
        );
        b.link(&wet_mask, "out", &wet_rough, "in");
        let rough_mix = b.add(
            Node::new("wet_rough_mix", "blend_gray")
                .with_param("mode", "mix")
                .with_param("opacity", 1.0),
        );
        b.link(&roughness, "out", &rough_mix, "a");
        b.link(&wet_rough, "out", &rough_mix, "b");
        b.link(&wet_mask, "out", &rough_mix, "mask");
        roughness = rough_mix;
    }

    // --- Finish: worn -------------------------------------------------------
    if has_worn {
        let worn_field = b.add(noise_node(
            "wear_field",
            secondary_family,
            primary_scale * 1.3,
            seed + 71,
            1.5,
        ));
        let worn_threshold = 0.55 - 0.22 * wear;
        let worn_mask = b.add(
            Node::new("wear_mask", "levels")
                .with_param("in_low", worn_threshold)
                .with_param("in_high", (worn_threshold + 0.2).min(0.98))
                .with_param("gamma", 1.0)
                .with_param("out_low", 0.0)
                .with_param("out_high", 1.0),
        );
        b.link(&worn_field, "out", &worn_mask, "in");
        let worn_color = b.add(
            Node::new("wear_palette", "color_ramp")
                .with_param("stops", "0:#6d665d;0.45:#a39a8c;0.8:#cfc6b7;1:#efe8da")
                .with_param("mode", "linear"),
        );
        b.link(&worn_field, "out", &worn_color, "in");
        let worn_mix = b.add(
            Node::new("wear_color_mix", "blend")
                .with_param("mode", "soft_light")
                .with_param("opacity", 0.55),
        );
        b.link(&basecolor, "out", &worn_mix, "a");
        b.link(&worn_color, "out", &worn_mix, "b");
        b.link(&worn_mask, "out", &worn_mix, "mask");
        basecolor = worn_mix;
        let worn_rough = b.add(
            Node::new("wear_roughness", "levels")
                .with_param("in_low", 0.0)
                .with_param("in_high", 1.0)
                .with_param("out_low", base_recipe.rough_lo)
                .with_param("out_high", (base_recipe.rough_hi + 0.14).min(0.98)),
        );
        b.link(&worn_mask, "out", &worn_rough, "in");
        let rough_mix = b.add(
            Node::new("wear_rough_mix", "blend_gray")
                .with_param("mode", "mix")
                .with_param("opacity", 1.0),
        );
        b.link(&roughness, "out", &rough_mix, "a");
        b.link(&worn_rough, "out", &rough_mix, "b");
        b.link(&worn_mask, "out", &rough_mix, "mask");
        roughness = rough_mix;
        let worn_height = b.add(
            Node::new("wear_height", "blend_gray")
                .with_param("mode", "subtract")
                .with_param("opacity", (0.1 + 0.22 * wear).min(0.4)),
        );
        b.link(&height, "out", &worn_height, "a");
        b.link(&worn_mask, "out", &worn_height, "b");
        height = worn_height;
    }

    // --- Finish: polished ---------------------------------------------------
    if has_polished {
        let polish_rough = b.add(
            Node::new("polish_roughness", "levels")
                .with_param("in_low", 0.0)
                .with_param("in_high", 1.0)
                .with_param("gamma", 0.9)
                .with_param("out_low", (base_recipe.rough_lo * 0.85).max(0.06))
                .with_param("out_high", (base_recipe.rough_lo + 0.12).min(0.42)),
        );
        b.link(&height, "out", &polish_rough, "in");
        roughness = polish_rough;
        let sheen = b.add(
            Node::new("polish_sheen", "levels")
                .with_param("in_low", 0.15)
                .with_param("in_high", 0.85)
                .with_param("gamma", 1.1)
                .with_param("out_low", 0.48)
                .with_param("out_high", 0.64),
        );
        b.link(&height, "out", &sheen, "in");
        let sheen_mix = b.add(
            Node::new("polish_color_mix", "blend")
                .with_param("mode", "soft_light")
                .with_param("opacity", 0.35),
        );
        b.link(&basecolor, "out", &sheen_mix, "a");
        b.link(&sheen, "out", &sheen_mix, "b");
        basecolor = sheen_mix;
    }

    // --- Finish: painted ----------------------------------------------------
    if has_painted {
        let chip_field = b.add(noise_node(
            "paint_chip_field",
            "fbm",
            primary_scale * 0.8,
            seed + 79,
            1.55,
        ));
        let chip_threshold = 0.38 - 0.2 * wear;
        let paint_mask = b.add(
            Node::new("paint_mask", "levels")
                .with_param("in_low", chip_threshold)
                .with_param("in_high", (chip_threshold + 0.2).min(0.97))
                .with_param("gamma", 1.1)
                .with_param("out_low", 0.0)
                .with_param("out_high", 1.0),
        );
        b.link(&chip_field, "out", &paint_mask, "in");
        let paint_detail = b.add(noise_node(
            "paint_detail",
            "turbulence",
            primary_scale * 3.2,
            seed + 83,
            1.35,
        ));
        let paint_color = b.add(
            Node::new("paint_palette", "color_ramp")
                .with_param("stops", base_recipe.paint)
                .with_param("mode", "smooth"),
        );
        b.link(&paint_detail, "out", &paint_color, "in");
        let paint_mix = b.add(
            Node::new("paint_color_mix", "blend")
                .with_param("mode", "mix")
                .with_param("opacity", 0.95),
        );
        b.link(&basecolor, "out", &paint_mix, "a");
        b.link(&paint_color, "out", &paint_mix, "b");
        b.link(&paint_mask, "out", &paint_mix, "mask");
        basecolor = paint_mix;
        let paint_rough = b.add(
            Node::new("paint_roughness", "levels")
                .with_param("in_low", 0.0)
                .with_param("in_high", 1.0)
                .with_param("out_low", base_recipe.rough_lo)
                .with_param("out_high", 0.5),
        );
        b.link(&paint_mask, "out", &paint_rough, "in");
        let rough_mix = b.add(
            Node::new("paint_rough_mix", "blend_gray")
                .with_param("mode", "mix")
                .with_param("opacity", 1.0),
        );
        b.link(&roughness, "out", &rough_mix, "a");
        b.link(&paint_rough, "out", &rough_mix, "b");
        b.link(&paint_mask, "out", &rough_mix, "mask");
        roughness = rough_mix;
        let paint_metal = b.add(
            Node::new("paint_metallic", "levels")
                .with_param("in_low", 0.0)
                .with_param("in_high", 1.0)
                .with_param("out_low", base_recipe.metallic)
                .with_param("out_high", 0.02),
        );
        b.link(&paint_mask, "out", &paint_metal, "in");
        metallic = paint_metal;
        let paint_height = b.add(
            Node::new("paint_height", "blend_gray")
                .with_param("mode", "overlay")
                .with_param("opacity", 0.18),
        );
        b.link(&height, "out", &paint_height, "a");
        b.link(&paint_detail, "out", &paint_height, "b");
        height = paint_height;
    }

    // --- Wear grime layer (always present when wear > 0) --------------------
    if wear > 0.04 {
        let grime_field = b.add(noise_node(
            "grime_field",
            if family == "voronoi" { "fbm" } else { family },
            primary_scale * 1.7,
            seed + 97,
            1.5,
        ));
        let grime_threshold = (0.62 - 0.32 * wear).clamp(0.1, 0.82);
        let grime_mask = b.add(
            Node::new("grime_mask", "levels")
                .with_param("in_low", grime_threshold)
                .with_param("in_high", (grime_threshold + 0.24).min(0.99))
                .with_param("gamma", 1.0)
                .with_param("out_low", 0.0)
                .with_param("out_high", 1.0),
        );
        b.link(&grime_field, "out", &grime_mask, "in");
        let grime_color = b.add(
            Node::new("grime_palette", "color_ramp")
                .with_param("stops", "0:#2b2622;0.5:#5a4d3f;1:#a3917a")
                .with_param("mode", "linear"),
        );
        b.link(&grime_field, "out", &grime_color, "in");
        let grime_mix = b.add(
            Node::new("grime_color_mix", "blend")
                .with_param("mode", "multiply")
                .with_param("opacity", (0.25 + 0.45 * wear).min(0.7)),
        );
        b.link(&basecolor, "out", &grime_mix, "a");
        b.link(&grime_color, "out", &grime_mix, "b");
        b.link(&grime_mask, "out", &grime_mix, "mask");
        basecolor = grime_mix;
        let grime_rough = b.add(
            Node::new("grime_roughness", "levels")
                .with_param("in_low", 0.0)
                .with_param("in_high", 1.0)
                .with_param("out_low", base_recipe.rough_lo)
                .with_param("out_high", 0.96),
        );
        b.link(&grime_mask, "out", &grime_rough, "in");
        let rough_mix = b.add(
            Node::new("grime_rough_mix", "blend_gray")
                .with_param("mode", "mix")
                .with_param("opacity", (0.35 + 0.5 * wear).min(0.85)),
        );
        b.link(&roughness, "out", &rough_mix, "a");
        b.link(&grime_rough, "out", &rough_mix, "b");
        b.link(&grime_mask, "out", &rough_mix, "mask");
        roughness = rough_mix;
        let grime_height = b.add(
            Node::new("grime_height", "blend_gray")
                .with_param("mode", "subtract")
                .with_param("opacity", (0.05 + 0.2 * wear).min(0.3)),
        );
        b.link(&height, "out", &grime_height, "a");
        b.link(&grime_mask, "out", &grime_height, "b");
        height = grime_height;
    }

    // --- Ambient occlusion and material output ------------------------------
    let ao = b.add(
        Node::new("ao", "ambient_occlusion")
            .with_param("radius", 6.0)
            .with_param("intensity", 2.2),
    );
    b.link(&height, "out", &ao, "height");
    let material = b.add(
        Node::new("material", "material").with_param("normal_strength", base_recipe.normal_strength),
    );
    b.link(&basecolor, "out", &material, "base_color");
    b.link(&height, "out", &material, "height");
    b.link(&roughness, "out", &material, "roughness");
    b.link(&metallic, "out", &material, "metallic");
    b.link(&ao, "out", &material, "ao");

    let _ = variant_count;
    b.project
}

fn title_prompt(raw: &str) -> String {
    raw.split_whitespace()
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn build_for_recipe(
    parsed: &ParsedPrompt,
    catalog: &RecipeCatalog,
    recipe_id: &str,
    variant_index: usize,
    variant_seed: u64,
    family: &str,
    wear: f32,
    resolution: u32,
) -> Result<Project> {
    if let Some(base_recipe) = recipe(recipe_id) {
        return Ok(build_project(
            parsed,
            base_recipe,
            variant_index,
            3,
            variant_seed,
            family,
            wear,
            resolution,
        ));
    }
    let spec = catalog
        .recipes
        .iter()
        .find(|s| s.id == recipe_id)
        .ok_or_else(|| GlazeError::not_found(format!("recipe '{recipe_id}' does not exist")))?;
    let title = title_prompt(&parsed.raw);
    let name = format!("{} - Variant {} ({})", title, variant_index + 1, family);
    let description = format!(
        "Prompt: \"{}\"\nRecipe: {} ({}) [user-supplied recipe spec, glaze-recipe v1]. Noise family: {}. Variant seed: {}. Wear: {:.2}. Scale: {:.2}.\nBuilt offline by the Glaze local recipe engine (not a language model).",
        parsed.raw,
        spec.name,
        spec.id,
        family,
        variant_seed,
        wear,
        parsed.scale
    );
    let ctx = BindingContext {
        seed: variant_seed,
        scale: spec.base_scale * parsed.scale,
        wear,
        resolution,
    };
    recipe_spec::build_spec_project(spec, &name, &ctx, &description)
}

fn build_blended_project(
    parsed: &ParsedPrompt,
    catalog: &RecipeCatalog,
    blend: &BlendInfo,
    variant_index: usize,
    variant_seed: u64,
    family: &str,
    wear: f32,
    resolution: u32,
) -> Result<Project> {
    let mut base = build_for_recipe(
        parsed,
        catalog,
        &blend.base_recipe_id,
        variant_index,
        variant_seed,
        family,
        wear,
        resolution,
    )?;
    let base_scale = recipe(&blend.base_recipe_id)
        .map(|r| r.base_scale)
        .or_else(|| {
            catalog
                .recipes
                .iter()
                .find(|s| s.id == blend.base_recipe_id)
                .map(|s| s.base_scale)
        })
        .unwrap_or(6.0);
    // Build the layer list, falling back to the legacy first-layer fields when
    // an older serialized BlendInfo has no `layers` array.
    let layers: Vec<BlendLayerInfo> = if blend.layers.is_empty() {
        vec![BlendLayerInfo {
            recipe_id: blend.layer_recipe_id.clone(),
            recipe_name: blend.layer_recipe_name.clone(),
            keyword: blend.layer_keyword.clone(),
            user_supplied: blend.layer_user_supplied,
        }]
    } else {
        blend.layers.clone()
    };
    let mut blend_lines: Vec<String> = Vec::new();
    let mut used_layer_ids: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for (li, layer_info) in layers.iter().enumerate() {
        let prefix = if li == 0 {
            "layer".to_string()
        } else {
            format!("layer{}", li + 1)
        };
        let layer_seed = variant_seed.wrapping_add(7001u64.wrapping_mul((li + 1) as u64));
        let layer = build_for_recipe(
            parsed,
            catalog,
            &layer_info.recipe_id,
            variant_index,
            layer_seed,
            family,
            wear,
            resolution,
        )?;
        for mut n in layer.nodes {
            n.id = format!("{prefix}_{}", n.id);
            n.position = None;
            base.nodes.push(n);
        }
        for c in &layer.connections {
            base.connections.push(Connection::new(
                format!("{prefix}_{}", c.from_node),
                &c.from_port,
                format!("{prefix}_{}", c.to_node),
                &c.to_port,
            ));
        }
        let suffix = if li == 0 {
            String::new()
        } else {
            format!("_{}", li + 1)
        };
        let noise_id = format!("blend_mask_noise{suffix}");
        let levels_id = format!("blend_mask{suffix}");
        // A real per-pixel blend mask per layer: noise field shaped by wear,
        // wired into the layer stack mask (same system as hand-authored layers).
        base.nodes.push(noise_node(
            &noise_id,
            family,
            base_scale * parsed.scale * (1.6 + 0.35 * li as f32),
            layer_seed.wrapping_add(131),
            1.45,
        ));
        let threshold =
            (0.56 - 0.30 * wear + 0.06 * li as f32).clamp(0.16, 0.78);
        base.nodes.push(
            Node::new(&levels_id, "levels")
                .with_param("in_low", threshold)
                .with_param("in_high", (threshold + 0.18).min(0.97))
                .with_param("gamma", 1.1)
                .with_param("out_low", 0.0)
                .with_param("out_high", 1.0),
        );
        base.connections.push(Connection::new(
            &noise_id,
            "out",
            &levels_id,
            "in",
        ));
        let mut layer_id = format!("blend_{}", layer_info.recipe_id);
        let mut dup = 2;
        while !used_layer_ids.insert(layer_id.clone()) {
            layer_id = format!("blend_{}_{}", layer_info.recipe_id, dup);
            dup += 1;
        }
        let opacity = (0.88 - 0.07 * li as f32).clamp(0.4, 0.95);
        let mode = "normal".to_string();
        base.layers.push(Layer {
            id: layer_id.clone(),
            name: if li == 0 {
                format!("{} accents", layer_info.recipe_name)
            } else {
                format!("{} accents {}", layer_info.recipe_name, li + 1)
            },
            material: format!("{prefix}_material"),
            mode: mode.clone(),
            opacity,
            muted: false,
            solo: false,
            mask: Some(PortRef::new(&levels_id, "out")),
        });
        blend_lines.push(format!(
            "layer '{}' = {} ({}) via mask '{}' ({} mode, weight {:.2}, seed {})",
            layer_id,
            layer_info.recipe_name,
            layer_info.recipe_id,
            levels_id,
            mode,
            opacity,
            layer_seed
        ));
    }
    for (idx, node) in base.nodes.iter_mut().enumerate() {
        let col = (idx / 8) as f32;
        let row = (idx % 8) as f32;
        node.position = Some([40.0 + col * 250.0, 40.0 + row * 120.0]);
    }
    let blend_line = format!(
        "Blend: {} ({}) base, then {} real per-pixel gray mask(s) over a layered stack ({} materials). Mask noise family: {}. Base seed: {}.",
        layers.len() + 1,
        blend.base_recipe_name,
        blend.base_recipe_id,
        blend_lines.join("; "),
        family,
        variant_seed
    );
    if base.description.is_empty() {
        base.description = blend_line;
    } else {
        base.description.push('\n');
        base.description.push_str(&blend_line);
    }
    if let Some(note) = &parsed.blend_note {
        base.description.push_str("\nNote: ");
        base.description.push_str(note);
    }
    Ok(base)
}

fn variant_wear(base: f32, index: usize, count: usize) -> f64 {
    if count <= 1 {
        return base.clamp(0.02, 1.0) as f64;
    }
    let spread = 0.24f32;
    let pos = index as f32 / (count - 1) as f32 - 0.5;
    (((base + pos * spread).clamp(0.02, 1.0) * 1000.0).round() / 1000.0) as f64
}

fn derive_seed(base: u64, index: usize) -> u64 {
    base.wrapping_add((index as u64).wrapping_mul(1009))
}

/// Generate a prompt-to-graph result with `variants` variants (1..=8).
///
/// Results are fully deterministic: the same prompt, seed and variant count
/// produce byte-identical projects. Every variant validates strictly and is
/// designed to render. User recipe specs from `recipes/` rank with built-ins.
/// Two-material prompts build a layered blend with a real mask; a blend that
/// cannot be built falls back to the closest single recipe with a plain note.
pub fn design(text: &str, seed: u64, variants: usize) -> Result<DesignResult> {
    if variants == 0 || variants > 8 {
        return Err(GlazeError::usage("variants must be between 1 and 8"));
    }
    let parsed = parse_prompt(text)?;
    let catalog = recipe_spec::load_custom_recipes();
    if recipe(&parsed.recipe_id).is_none()
        && !catalog.recipes.iter().any(|s| s.id == parsed.recipe_id)
    {
        return Err(GlazeError::not_found(format!(
            "recipe '{}' missing",
            parsed.recipe_id
        )));
    }
    let mut out = Vec::with_capacity(variants);
    for i in 0..variants {
        let family = NOISE_FAMILIES[i % NOISE_FAMILIES.len()];
        let vseed = derive_seed(seed, i);
        let wear = variant_wear(parsed.wear as f32, i, variants);
        let project = if let Some(blend) = &parsed.blend {
            build_blended_project(
                &parsed,
                &catalog,
                blend,
                i,
                vseed,
                family,
                wear as f32,
                1024,
            )?
        } else {
            build_for_recipe(
                &parsed,
                &catalog,
                &parsed.recipe_id,
                i,
                vseed,
                family,
                wear as f32,
                1024,
            )?
        };
        project.validate_strict().map_err(|e| {
            GlazeError::validation(format!(
                "generated variant {} failed validation: {}",
                i + 1,
                e.one_line()
            ))
        })?;
        out.push(DesignVariant {
            index: i,
            number: i + 1,
            name: project.name.clone(),
            seed: vseed,
            noise_family: family.to_string(),
            wear,
            project,
        });
    }
    Ok(DesignResult {
        parsed,
        seed,
        variants: out,
        engine_note: "Offline local recipe engine, not a language model. No network call and no API key."
            .to_string(),
    })
}

/// Generate one variant by index (0-based) with the same metadata as [`design`].
pub fn design_variant(text: &str, seed: u64, index: usize) -> Result<DesignVariant> {
    let result = design(text, seed, index + 1)?;
    result
        .variants
        .into_iter()
        .nth(index)
        .ok_or_else(|| GlazeError::not_found(format!("variant {index} does not exist")))
}

/// Recipe list for docs, UI hints and MCP discovery: 12 built-ins plus valid
/// user-supplied recipes from the active `recipes/` folder.
pub fn recipe_json() -> serde_json::Value {
    let catalog = recipe_spec::load_custom_recipes();
    let mut entries: Vec<serde_json::Value> = RECIPES
        .iter()
        .map(|r| {
            json!({
                "id": r.id,
                "name": r.name,
                "summary": r.summary,
                "source": "builtin",
                "user_supplied": false,
                "keywords": {
                    "material": r.keywords,
                    "finish": {},
                    "scale": {},
                    "wear": {}
                },
                "example": r.example
            })
        })
        .collect();
    for spec in &catalog.recipes {
        entries.push(recipe_spec::spec_json(spec));
    }
    json!(entries)
}

/// Full catalog response including skipped recipe files and their reasons.
pub fn catalog_json() -> serde_json::Value {
    let catalog = recipe_spec::load_custom_recipes();
    let recipes = recipe_json();
    json!({
        "recipes": recipes,
        "builtin_count": RECIPES.len(),
        "user_supplied_count": catalog.recipes.len(),
        "skipped": catalog.skipped,
        "finishes": ["rusty", "wet", "worn", "polished", "painted", "fabric"],
        "noise_families": NOISE_FAMILIES,
        "engine_note": "Offline local recipe engine, not a language model. No network call and no API key."
    })
}

/// Export a built-in recipe as a valid `glaze-recipe` v1 spec. The exported id
/// is `<builtin>-template` so it never shadows the built-in when installed.
pub fn builtin_recipe_spec(id: &str) -> Result<RecipeSpec> {
    let r = recipe(id)
        .ok_or_else(|| GlazeError::not_found(format!("built-in recipe '{id}' does not exist")))?;
    let parsed = ParsedPrompt {
        raw: r.example.to_string(),
        subject: Some(r.keywords[0].to_string()),
        recipe_id: r.id.to_string(),
        recipe_name: r.name.to_string(),
        matched: true,
        fallback: None,
        finishes: vec![],
        scale: 1.0,
        wear: 0.25,
        ignored_terms: vec![],
        user_supplied: false,
        blend: None,
        blend_note: None,
    };
    let mut project = build_project(&parsed, r, 0, 1, 1, "fbm", 0.25, 512);
    let mut nodes = Vec::new();
    for node in project.nodes.drain(..) {
        nodes.push(recipe_spec::TemplateNode {
            id: node.id,
            node_type: node.node_type,
            params: node.params.into_iter().collect(),
        });
    }
    let connections = project
        .connections
        .iter()
        .map(|c| recipe_spec::TemplateConnection {
            from: c.from_node.clone(),
            from_port: c.from_port.clone(),
            to: c.to_node.clone(),
            to_port: c.to_port.clone(),
        })
        .collect::<Vec<_>>();
    let material_keywords = r
        .keywords
        .iter()
        .take(4)
        .map(|k| k.to_string())
        .collect::<Vec<_>>();
    let spec = RecipeSpec {
        format: recipe_spec::RECIPE_FORMAT.to_string(),
        version: recipe_spec::RECIPE_VERSION,
        id: format!("{}-template", r.id),
        name: format!("{} (template)", r.name),
        summary: format!(
            "Exported template graph for the built-in recipe {} ({}).",
            r.name, r.id
        ),
        description: String::new(),
        base_scale: r.base_scale,
        params: None,
        example: r.example.to_string(),
        keywords: recipe_spec::KeywordSlots {
            material: material_keywords,
            finish: Default::default(),
            scale: Default::default(),
            wear: Default::default(),
        },
        template: recipe_spec::TemplateGraph {
            nodes,
            connections,
            layers: Vec::new(),
        },
        variations: Some(recipe_spec::RecipeVariations {
            base_scale: None,
            scale: None,
            wear: None,
            resolution: Some(recipe_spec::VariationRange {
                min: Some(384.0),
                max: Some(512.0),
                step: Some(128.0),
            }),
        }),
    };
    recipe_spec::validate_recipe(&spec)?;
    Ok(spec)
}

/// Save one design variant into the material library: write the project file,
/// scan it into the library index, render its cached thumbnail and apply an
/// optional star rating (0 = unrated).
pub fn save_variant_to_library(
    project: &Project,
    library_dir: &std::path::Path,
    stars: u8,
) -> Result<crate::library::SavedDesignVariant> {
    if stars > 5 {
        return Err(GlazeError::usage(format!(
            "stars must be 0..=5, got {stars}"
        )));
    }
    project.validate_strict()?;
    let saved_dir = library_dir.join("saved");
    std::fs::create_dir_all(&saved_dir).map_err(|e| {
        GlazeError::io(format!(
            "cannot create library folder '{}': {e}",
            saved_dir.display()
        ))
    })?;
    let base = project.name.trim().to_ascii_lowercase();
    let mut slug = String::new();
    let mut last_dash = false;
    for c in base.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
            last_dash = false;
        } else if !last_dash && !slug.is_empty() {
            slug.push('-');
            last_dash = true;
        }
    }
    let slug = slug.trim_matches('-').to_string();
    let slug = if slug.is_empty() {
        "design-variant".to_string()
    } else {
        slug.chars().take(48).collect::<String>()
    };
    let path = saved_dir.join(format!("{slug}.glaze"));
    crate::graph::save_project(&path, project)?;
    let index = crate::library::scan_library(library_dir, library_dir)?;
    let entry = index
        .entries
        .iter()
        .find(|e| e.file.as_deref() == Some(path.to_string_lossy().as_ref()))
        .cloned()
        .ok_or_else(|| GlazeError::io("saved variant did not appear in the library index"))?;
    crate::library::refresh_thumbnails(library_dir, &index, crate::library::DEFAULT_THUMB_SIZE)?;
    if stars > 0 {
        crate::library::rate_entry(library_dir, &entry.id, Some(stars), None)?;
    }
    let thumb = crate::library::thumbnail_path(library_dir, &entry);
    Ok(crate::library::SavedDesignVariant {
        entry_id: entry.id,
        path: path.display().to_string(),
        thumbnail_path: thumb.display().to_string(),
        stars,
        library_dir: library_dir.display().to_string(),
    })
}

/// Preset-backed fallback project for prompts that parse to an unknown term.
/// Kept for API compatibility with callers that only need a valid starter;
/// normal prompt processing always returns a generated recipe graph instead.
pub fn closest_starter() -> Project {
    load_preset("cast_iron").unwrap_or_else(|| crate::presets::starter_project("Design", 512))
}

/// One hashed output file in a batch report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchFileHash {
    /// Path relative to the batch output folder.
    pub file: String,
    /// SHA-256 hex digest of the file bytes.
    pub sha256: String,
}

/// Per-variant entry in a batch report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatchVariantReport {
    pub number: usize,
    pub file: String,
    pub sha256: String,
    pub node_count: usize,
    pub connection_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub render_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub render_hashes: Vec<BatchFileHash>,
}

/// Per-prompt entry in a batch design report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatchPromptReport {
    pub index: usize,
    pub prompt: String,
    pub folder: String,
    /// `done`, `fallback` or `failed`.
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipe_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipe_name: Option<String>,
    #[serde(default)]
    pub user_supplied: bool,
    pub fallback: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blend: Option<BlendInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub variants: Vec<BatchVariantReport>,
    #[serde(default)]
    pub hashes: Vec<BatchFileHash>,
    pub wall_seconds: f64,
}

/// Complete report written to `design-report.json` by a batch design run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignBatchReport {
    pub prompts: usize,
    pub variants: usize,
    pub seed: u64,
    pub out: String,
    pub rendered: bool,
    pub render_size: Option<usize>,
    pub engine: String,
    pub entries: Vec<BatchPromptReport>,
    pub total_wall_seconds: f64,
}

fn round_secs(d: std::time::Duration) -> f64 {
    (d.as_secs_f64() * 1000.0).round() / 1000.0
}

fn hash_file(path: &std::path::Path) -> Result<String> {
    crate::image_cache::sha256_file_hex(path)
}

/// Run prompt-to-graph for a list of prompts and write one folder per prompt
/// plus `design-report.json`. Empty lines and `#` comment lines are skipped.
/// Every prompt gets `variant-N.glaze`, `design.json` and optional CPU renders.
pub fn run_design_batch(
    prompts: &[String],
    out_dir: &std::path::Path,
    seed: u64,
    variants: usize,
    render: bool,
    render_size: Option<usize>,
) -> Result<DesignBatchReport> {
    if variants == 0 || variants > 8 {
        return Err(GlazeError::usage("variants must be between 1 and 8"));
    }
    if let Some(size) = render_size {
        if !(64..=4096).contains(&size) {
            return Err(GlazeError::usage("--size must be between 64 and 4096"));
        }
    }
    let cleaned: Vec<String> = prompts
        .iter()
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty() && !p.starts_with('#'))
        .collect();
    if cleaned.is_empty() {
        return Err(GlazeError::usage(
            "prompt file has no prompts; add one material prompt per line",
        ));
    }
    std::fs::create_dir_all(out_dir).map_err(|e| {
        GlazeError::io(format!(
            "cannot create output folder '{}': {e}",
            out_dir.display()
        ))
    })?;
    let total_start = std::time::Instant::now();
    let mut entries = Vec::with_capacity(cleaned.len());
    for (idx, prompt) in cleaned.iter().enumerate() {
        let started = std::time::Instant::now();
        let folder_name = format!("p{:02}-{}", idx + 1, design_slug_for_batch(prompt));
        let folder = out_dir.join(&folder_name);
        let mut hashes: Vec<BatchFileHash> = Vec::new();
        let mut variant_reports: Vec<BatchVariantReport> = Vec::new();
        let result = design(prompt, seed, variants);
        match result {
            Ok(result) => {
                std::fs::create_dir_all(&folder).map_err(|e| {
                    GlazeError::io(format!(
                        "cannot create output folder '{}': {e}",
                        folder.display()
                    ))
                })?;
                let mut variant_files = Vec::new();
                let mut renders = Vec::new();
                for (i, variant) in result.variants.iter().enumerate() {
                    let file = variant_file_name(i + 1);
                    let path = folder.join(&file);
                    crate::graph::save_project(&path, &variant.project)?;
                    let sha256 = hash_file(&path)?;
                    hashes.push(BatchFileHash {
                        file: format!("{folder_name}/{file}"),
                        sha256: sha256.clone(),
                    });
                    variant_files.push(file.clone());
                    let mut render_dir_rel = None;
                    let mut render_hashes = Vec::new();
                    if render {
                        let size = render_size.unwrap_or(variant.project.resolution as usize);
                        let ev = crate::eval::evaluate_auto(&variant.project, Some(size))?;
                        let render_dir = folder.join(format!("variant-{}", i + 1));
                        let manifest = crate::export::export_map_set(
                            &ev.material,
                            &variant.project.name,
                            variant.project.seed,
                            &render_dir,
                            8,
                            crate::export::NormalConvention::OpenGl,
                        )?;
                        let mut maps: Vec<String> = manifest
                            .files
                            .iter()
                            .map(|m| m.file.clone())
                            .collect();
                        if !manifest.preview_tiled.is_empty() {
                            maps.push(manifest.preview_tiled.clone());
                        }
                        for map in &maps {
                            let p = render_dir.join(map);
                            let h = hash_file(&p)?;
                            let rel = format!("{folder_name}/variant-{}/{}", i + 1, map);
                            render_hashes.push(BatchFileHash {
                                file: rel.clone(),
                                sha256: h.clone(),
                            });
                            hashes.push(BatchFileHash {
                                file: rel,
                                sha256: h,
                            });
                        }
                        render_dir_rel = Some(format!("{folder_name}/variant-{}", i + 1));
                        renders.push(json!({
                            "variant": variant.number,
                            "dir": format!("variant-{}", i + 1),
                            "size": ev.resolution,
                            "device": "cpu",
                            "maps": manifest.files.iter().map(|m| m.file.clone()).collect::<Vec<_>>(),
                            "preview_tiled": manifest.preview_tiled
                        }));
                    }
                    variant_reports.push(BatchVariantReport {
                        number: variant.number,
                        file: format!("{folder_name}/{file}"),
                        sha256,
                        node_count: variant.project.nodes.len(),
                        connection_count: variant.project.connections.len(),
                        render_dir: render_dir_rel,
                        render_hashes,
                    });
                }
                let mut manifest = serde_json::to_value(result.summary()).unwrap();
                manifest["prompt"] = json!(result.parsed.raw);
                manifest["engine"] = json!("offline local recipe engine (not a language model)");
                manifest["out"] = json!(folder_name);
                manifest["rendered"] = json!(render);
                manifest["renders"] = json!(renders);
                manifest["variant_files"] = json!(variant_files);
                let manifest_path = folder.join("design.json");
                let manifest_text = serde_json::to_string_pretty(&manifest).unwrap();
                crate::export::write_bytes(
                    &manifest_path,
                    format!("{manifest_text}\n").as_bytes(),
                )?;
                let manifest_sha = hash_file(&manifest_path)?;
                hashes.push(BatchFileHash {
                    file: format!("{folder_name}/design.json"),
                    sha256: manifest_sha,
                });
                let blend_fallback = result.parsed.blend_note.is_some();
                let is_fallback = !result.parsed.matched || blend_fallback;
                let wall_seconds = round_secs(started.elapsed());
                entries.push(BatchPromptReport {
                    index: idx + 1,
                    prompt: prompt.clone(),
                    folder: folder_name,
                    status: if is_fallback { "fallback" } else { "done" }.to_string(),
                    recipe_id: Some(result.parsed.recipe_id.clone()),
                    recipe_name: Some(result.parsed.recipe_name.clone()),
                    user_supplied: result.parsed.user_supplied,
                    fallback: is_fallback,
                    fallback_note: result
                        .parsed
                        .fallback
                        .clone()
                        .or_else(|| result.parsed.blend_note.clone()),
                    blend: result.parsed.blend.clone(),
                    error: None,
                    variants: variant_reports,
                    hashes,
                    wall_seconds,
                });
            }
            Err(e) => {
                entries.push(BatchPromptReport {
                    index: idx + 1,
                    prompt: prompt.clone(),
                    folder: folder_name,
                    status: "failed".to_string(),
                    recipe_id: None,
                    recipe_name: None,
                    user_supplied: false,
                    fallback: false,
                    fallback_note: None,
                    blend: None,
                    error: Some(e.one_line()),
                    variants: Vec::new(),
                    hashes: Vec::new(),
                    wall_seconds: round_secs(started.elapsed()),
                });
            }
        }
    }
    let report = DesignBatchReport {
        prompts: entries.len(),
        variants,
        seed,
        out: out_dir.display().to_string(),
        rendered: render,
        render_size,
        engine: "offline local recipe engine (not a language model)".to_string(),
        entries,
        total_wall_seconds: round_secs(total_start.elapsed()),
    };
    let report_text = serde_json::to_string_pretty(&report).unwrap();
    crate::export::write_bytes(
        &out_dir.join("design-report.json"),
        format!("{report_text}\n").as_bytes(),
    )?;
    Ok(report)
}

fn design_slug_for_batch(text: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nouns_finishes_scale_and_wear() {
        let p = parse_prompt("large rusty iron plate").unwrap();
        assert_eq!(p.recipe_id, "iron");
        assert!(p.matched);
        assert!(p.finishes.contains(&"rusty".to_string()));
        assert!(p.scale < 1.0);
        assert!(p.wear > 0.6);
        let w = parse_prompt("wet slate roof").unwrap();
        assert_eq!(w.recipe_id, "slate");
        assert!(w.finishes.contains(&"wet".to_string()));
        let b = parse_prompt("worn brass").unwrap();
        assert_eq!(b.recipe_id, "brass");
        assert!(b.finishes.contains(&"worn".to_string()));
        let f = parse_prompt("fine painted fabric").unwrap();
        assert_eq!(f.recipe_id, "fabric");
        assert!(f.finishes.contains(&"painted".to_string()));
        assert!(f.finishes.contains(&"fabric".to_string()));
        assert!(f.scale > 1.0);
    }

    #[test]
    fn unknown_prompt_falls_back_with_a_stated_closest_match() {
        let p = parse_prompt("blorptastic surface").unwrap();
        assert!(!p.matched);
        let note = p.fallback.expect("fallback note");
        assert!(note.contains("Closest match:"));
        let d = design("blorptastic surface", 1, 3).unwrap();
        assert_eq!(d.variants.len(), 3);
        for v in &d.variants {
            assert!(!v.project.nodes.is_empty());
            v.project.validate_strict().unwrap();
        }
    }

    #[test]
    fn empty_prompt_is_a_usage_error() {
        assert!(parse_prompt("   ").is_err());
        assert!(design("", 1, 3).is_err());
        assert!(design("rusty iron", 1, 0).is_err());
    }

    #[test]
    fn variants_differ_by_seed_family_and_wear_and_are_deterministic() {
        let a = design("rusty iron plate", 42, 3).unwrap();
        let b = design("rusty iron plate", 42, 3).unwrap();
        assert_eq!(
            serde_json::to_string(&a.variants).unwrap(),
            serde_json::to_string(&b.variants).unwrap()
        );
        assert_eq!(a.variants[0].noise_family, "fbm");
        assert_eq!(a.variants[1].noise_family, "turbulence");
        assert_eq!(a.variants[2].noise_family, "voronoi");
        let seeds: std::collections::BTreeSet<u64> = a.variants.iter().map(|v| v.seed).collect();
        assert_eq!(seeds.len(), 3);
        let wears: std::collections::BTreeSet<String> = a
            .variants
            .iter()
            .map(|v| format!("{:.3}", v.wear))
            .collect();
        assert_eq!(wears.len(), 3);
        for v in &a.variants {
            v.project.validate_strict().unwrap();
        }
    }

    #[test]
    fn every_recipe_and_finish_variant_renders() {
        for r in RECIPES {
            let prompt = r.example;
            let d = design(prompt, 7, 3).unwrap();
            for v in &d.variants {
                let ev = crate::eval::evaluate_auto(&v.project, Some(64)).unwrap();
                assert_eq!(ev.material.base_color.width, 64);
            }
        }
        for finish in ["rusty", "wet", "worn", "polished", "painted", "fabric"] {
            let prompt = format!("{finish} stone");
            let d = design(&prompt, 3, 3).unwrap();
            for v in &d.variants {
                let ev = crate::eval::evaluate_auto(&v.project, Some(64)).unwrap();
                assert!(ev.material.roughness.pixel(0, 0)[0] >= 0.0);
            }
        }
    }
}
