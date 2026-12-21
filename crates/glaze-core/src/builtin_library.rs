//! Built-in material library (v1.7.0).
//!
//! Ships a curated pack of 26 finished, editable PBR materials in
//! `packs/material-library/`. Every material is a plain `.glaze` graph with a full
//! channel set, plus a short description and tags for search. Users can list or
//! search the library, and export any entry as an editable `.glaze` project.

use crate::error::{GlazeError, Result};
use crate::graph::{load_validated, parse_project_str, Project};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

mod embedded;

/// Id of the built-in material library pack.
pub const BUILTIN_LIBRARY_ID: &str = "material-library";
/// Folder name of the built-in pack inside the repository.
pub const BUILTIN_LIBRARY_FOLDER: &str = "material-library";
/// Minimum number of finished materials required in the built-in library.
pub const MIN_BUILTIN_MATERIALS: usize = 24;

/// One material in the built-in library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuiltinMaterial {
    /// Stable lowercase id, also the `.glaze` file stem.
    pub id: String,
    /// Human readable material name.
    pub name: String,
    /// Category: metals, wood, stone, fabric, terrain, glass, ceramic or organic.
    pub category: String,
    /// Short description of the finished surface.
    pub description: String,
    /// Search tags.
    pub tags: Vec<String>,
    /// Path to the pack folder that contains the material.
    pub pack_path: String,
    /// Full path to the editable `.glaze` project.
    pub project_path: PathBuf,
}

/// Metadata table for every built-in material: id, name, category, tags, description.
const BUILTIN_METADATA: [(&str, &str, &str, &[&str], &str); 26] = [
    ("brushed_steel", "Brushed Steel", "metals", &["metal", "steel", "brushed", "polished", "industrial"], "Directional brushed stainless steel with fine streaks, bright metallic response and low roughness."),
    ("cast_iron", "Cast Iron", "metals", &["metal", "iron", "cast", "dark", "rough"], "Dark cast iron with pitted cellular grain, high metallic value and satin roughness."),
    ("copper_patina", "Copper Patina", "metals", &["metal", "copper", "patina", "verdigris", "aged"], "Aged copper with warm metal highlights and irregular verdigris patches."),
    ("rusted_metal", "Rusted Metal", "metals", &["metal", "rust", "corrosion", "steel", "aged"], "Dark steel plates with brushed scratches and spreading ragged corrosion."),
    ("painted_metal", "Painted Metal", "metals", &["metal", "paint", "chipped", "steel", "teal"], "Layered painted steel: brushed dark steel base, a teal paint coat chipped at edges."),
    ("oak_parquet", "Oak Parquet", "wood", &["wood", "oak", "parquet", "floor", "satin"], "Warm oak parquet panels with linear grain, subtle gaps and satin finish."),
    ("wood_planks", "Wood Planks", "wood", &["wood", "planks", "timber", "boards", "weathered"], "Weathered timber boards with staggered butt joints and wavy ring grain."),
    ("laminated_floor", "Laminated Floor", "wood", &["wood", "floor", "laminated", "planks", "lacquer"], "Laminated timber floor with semi-gloss lacquer and soft grain variation."),
    ("marble", "Marble", "stone", &["stone", "marble", "polished", "veins", "white"], "Polished marble with soft white body and dark winding veins."),
    ("sandstone", "Sandstone", "stone", &["stone", "sandstone", "layered", "sediment", "warm"], "Layered warm sandstone with fine sediment bands and soft pores."),
    ("cobblestone", "Cobblestone", "stone", &["stone", "cobble", "pavement", "outdoor", "worn"], "Worn cobbles from jittered Voronoi cells with warped outlines and compressed tone."),
    ("concrete", "Concrete", "stone", &["stone", "concrete", "slab", "neutral", "matte"], "Cast concrete slab with layered fBm mottling, trowel grain and small pores."),
    ("terrazzo_tiles", "Terrazzo Tiles", "stone", &["stone", "terrazzo", "tiles", "floor", "chips"], "Terrazzo tile floor with per-tile colour, rotation and scale variation."),
    ("brick_wall", "Brick Wall", "stone", &["stone", "brick", "wall", "mortar", "clay"], "Running-bond clay bricks with worn mortar and per-brick colour variation."),
    ("fabric_weave", "Fabric Weave", "fabric", &["fabric", "cloth", "denim", "twill", "weave"], "Indigo denim cloth in a diagonal twill weave with fibre fuzz."),
    ("burlap", "Burlap", "fabric", &["fabric", "burlap", "coarse", "woven", "fibre"], "Woven burlap cloth with coarse crossing threads and fibrous variation."),
    ("velvet", "Velvet", "fabric", &["fabric", "velvet", "soft", "burgundy", "cloth"], "Deep burgundy velvet with soft folded texture and high roughness."),
    ("mossy_ground", "Mossy Ground", "terrain", &["terrain", "moss", "ground", "forest", "earth"], "Forest floor with moss patches over dark damp earth."),
    ("terrain_material", "Terrain Material", "terrain", &["terrain", "group", "stone", "ground", "layered"], "Terrain material built from one reusable Stone Base group used twice."),
    ("asphalt", "Asphalt", "terrain", &["terrain", "asphalt", "road", "aggregate", "matte"], "Dark rough asphalt with aggregate stones, fine pores and matte surface."),
    ("frosted_glass", "Frosted Glass", "glass", &["glass", "frosted", "translucent", "ice", "blue"], "Etched frosted glass with cool blue-white body, fine sandblasted micro-roughness and soft cloud variation."),
    ("stained_glass", "Stained Glass", "glass", &["glass", "stained", "leaded", "colorful", "jewel"], "Leaded stained glass with jewel-toned panes and dark came lines between the pieces."),
    ("glazed_ceramic", "Glazed Ceramic", "ceramic", &["ceramic", "glaze", "porcelain", "glossy", "tile"], "Glossy glazed ceramic with a soft celadon body, pooled glaze variation and low roughness."),
    ("terracotta", "Terracotta", "ceramic", &["ceramic", "clay", "terracotta", "unglazed", "warm"], "Warm unglazed terracotta clay with matte granular surface, mottled firing colour and fine pores."),
    ("tree_bark", "Tree Bark", "organic", &["organic", "bark", "tree", "wood", "outdoor"], "Deeply furrowed tree bark with vertical ridges, mossy crevices and a dry matte surface."),
    ("cork", "Cork", "organic", &["organic", "cork", "granular", "warm", "light"], "Natural cork with warm tan granules, small lenticel pores and a soft matte surface."),
];

/// Locate the built-in material library pack folder.
///
/// Search order:
/// 1. `GLAZE_MATERIAL_LIBRARY` environment variable, when set.
/// 2. `<workspace>/packs/material-library` next to the crate source
///    (`CARGO_MANIFEST_DIR/../../packs/material-library`).
/// 3. `packs/material-library` under the current working directory.
/// 4. `packs/material-library` under an ancestor of the running executable.
pub fn builtin_library_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("GLAZE_MATERIAL_LIBRARY") {
        let path = PathBuf::from(custom);
        if path.is_dir() {
            return path;
        }
    }
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source_relative = manifest_dir
        .join("..")
        .join("..")
        .join("packs")
        .join(BUILTIN_LIBRARY_FOLDER);
    if source_relative.is_dir() {
        return source_relative;
    }
    let cwd_relative = Path::new("packs").join(BUILTIN_LIBRARY_FOLDER);
    if cwd_relative.is_dir() {
        return cwd_relative;
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut dir = exe.parent().map(|p| p.to_path_buf());
        while let Some(current) = dir {
            let candidate = current.join("packs").join(BUILTIN_LIBRARY_FOLDER);
            if candidate.is_dir() {
                return candidate;
            }
            dir = current.parent().map(|p| p.to_path_buf());
        }
    }
    cwd_relative
}

/// Path to the built-in pack folder (alias of [`builtin_library_dir`]).
pub fn builtin_pack_dir() -> PathBuf {
    builtin_library_dir()
}

/// All built-in materials in deterministic manifest order.
///
/// `project_path` is resolved against the located pack folder. Metadata count is
/// checked against [`MIN_BUILTIN_MATERIALS`]; use [`validate_builtin_pack`] for a
/// fallible check that every `.glaze` file exists and validates.
pub fn builtin_materials() -> Vec<BuiltinMaterial> {
    let pack = builtin_library_dir();
    let pack_path = pack.display().to_string();
    BUILTIN_METADATA
        .iter()
        .map(|(id, name, category, tags, description)| BuiltinMaterial {
            id: (*id).to_string(),
            name: (*name).to_string(),
            category: (*category).to_string(),
            description: (*description).to_string(),
            tags: tags.iter().map(|t| (*t).to_string()).collect(),
            pack_path: pack_path.clone(),
            project_path: pack.join("materials").join(format!("{id}.glaze")),
        })
        .collect()
}

/// Search built-in materials by free text and optional category.
///
/// The query is matched case-insensitively against id, name, description,
/// category and every tag. An empty query returns every material in the category
/// (or all materials when no category is given).
pub fn search_builtin(query: &str, category: Option<&str>) -> Vec<BuiltinMaterial> {
    let needle = query.trim().to_lowercase();
    let wanted_category = category
        .map(|c| c.trim().to_lowercase())
        .filter(|c| !c.is_empty());
    builtin_materials()
        .into_iter()
        .filter(|m| {
            if let Some(cat) = &wanted_category {
                if m.category.to_lowercase() != *cat {
                    return false;
                }
            }
            if needle.is_empty() {
                return true;
            }
            m.id.to_lowercase().contains(&needle)
                || m.name.to_lowercase().contains(&needle)
                || m.description.to_lowercase().contains(&needle)
                || m.category.to_lowercase().contains(&needle)
                || m.tags.iter().any(|t| t.to_lowercase().contains(&needle))
        })
        .collect()
}

fn find_builtin(id: &str) -> Result<BuiltinMaterial> {
    let key = id.trim().to_lowercase();
    builtin_materials()
        .into_iter()
        .find(|m| m.id == key)
        .ok_or_else(|| {
            let available: Vec<String> = builtin_materials().into_iter().map(|m| m.id).collect();
            GlazeError::usage(format!(
                "unknown built-in material '{id}'; available materials: {}",
                available.join(", ")
            ))
        })
}

/// Load and strictly validate one built-in material project.
///
/// Uses the pack file when it is present, and falls back to the copy embedded in
/// the binary when the `packs/material-library/` folder is not next to the
/// executable (for example a binary copied out of a release archive).
pub fn load_builtin_project(id: &str) -> Result<Project> {
    let material = find_builtin(id)?;
    load_builtin_source(&material)
}

fn load_builtin_source(material: &BuiltinMaterial) -> Result<Project> {
    if material.project_path.is_file() {
        return load_validated(&material.project_path);
    }
    let text = embedded::project_json(&material.id).ok_or_else(|| {
        GlazeError::io(format!(
            "built-in material '{}' is missing from '{}' and from the embedded library",
            material.id,
            material.project_path.display()
        ))
    })?;
    let project = parse_project_str(text)?;
    project.validate_strict()?;
    Ok(project)
}

/// Write one built-in material as an editable `.glaze` project.
///
/// When `out` ends in `.glaze` it is used as the exact destination file;
/// otherwise `out` is treated as a folder and `<id>.glaze` is written inside it.
/// Parent folders are created when needed. Returns the written path.
pub fn export_builtin_project(id: &str, out: &Path) -> Result<PathBuf> {
    let material = find_builtin(id)?;
    let destination = if out
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("glaze"))
    {
        out.to_path_buf()
    } else {
        out.join(format!("{}.glaze", material.id))
    };
    if let Some(parent) = destination.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| {
                GlazeError::io(format!("cannot create '{}': {e}", parent.display()))
            })?;
        }
    }
    let project = load_builtin_source(&material)?;
    crate::graph::save_project(&destination, &project)?;
    Ok(destination)
}

/// Validate the built-in pack folder, its manifest and every material project.
///
/// Also checks that the metadata table covers every manifest material (and no
/// extras), has at least [`MIN_BUILTIN_MATERIALS`] entries, and uses unique ids.
pub fn validate_builtin_pack() -> Result<()> {
    let pack = builtin_library_dir();
    if !pack.is_dir() {
        return Err(GlazeError::io(format!(
            "built-in material library folder not found at '{}'",
            pack.display()
        )));
    }
    let manifest = crate::packs::validate_pack_dir(&pack)?;
    let metadata = builtin_materials();
    if metadata.len() < MIN_BUILTIN_MATERIALS {
        return Err(GlazeError::validation(format!(
            "built-in material library must contain at least {MIN_BUILTIN_MATERIALS} materials, got {}",
            metadata.len()
        )));
    }
    let mut ids = std::collections::BTreeSet::new();
    for material in &metadata {
        if !ids.insert(material.id.clone()) {
            return Err(GlazeError::validation(format!(
                "duplicate built-in material id '{}'",
                material.id
            )));
        }
        if !material.project_path.is_file() {
            return Err(GlazeError::validation(format!(
                "built-in material '{}' is missing its project file '{}'",
                material.id,
                material.project_path.display()
            )));
        }
    }
    let manifest_ids: std::collections::BTreeSet<&str> =
        manifest.materials.iter().map(|m| m.id.as_str()).collect();
    let metadata_ids: std::collections::BTreeSet<&str> =
        metadata.iter().map(|m| m.id.as_str()).collect();
    if manifest_ids != metadata_ids {
        return Err(GlazeError::validation(
            "built-in material metadata table does not match pack.json materials",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eval::evaluate;

    #[test]
    fn library_has_at_least_24_materials_across_all_categories() {
        let materials = builtin_materials();
        assert!(
            materials.len() >= MIN_BUILTIN_MATERIALS,
            "expected at least {MIN_BUILTIN_MATERIALS}, got {}",
            materials.len()
        );
        let mut categories: Vec<String> = materials.iter().map(|m| m.category.clone()).collect();
        categories.sort();
        categories.dedup();
        for wanted in [
            "metals", "wood", "stone", "fabric", "terrain", "glass", "ceramic", "organic",
        ] {
            assert!(
                categories.iter().any(|c| c == wanted),
                "missing category {wanted}"
            );
        }
        for material in &materials {
            assert!(!material.description.trim().is_empty());
            assert!(!material.tags.is_empty());
            assert!(material.project_path.is_file());
        }
    }

    #[test]
    fn builtin_pack_validates_and_every_material_evaluates() {
        validate_builtin_pack().expect("built-in pack validates");
        for material in builtin_materials() {
            let project = load_builtin_project(&material.id)
                .unwrap_or_else(|e| panic!("load {}: {e}", material.id));
            let eval = evaluate(&project, Some(64))
                .unwrap_or_else(|e| panic!("evaluate {}: {e}", material.id));
            assert_eq!(eval.material.height.width, 64, "{}", material.id);
            assert_eq!(eval.material.base_color.width, 64, "{}", material.id);
            assert_eq!(eval.material.normal.width, 64, "{}", material.id);
            let b = eval.material.base_color.rgba_data();
            let h = eval.material.height.gray_data();
            assert!(
                b.iter().any(|px| (px[0] - b[0][0]).abs() > 0.01),
                "{} has a flat base colour",
                material.id
            );
            assert!(
                h.iter().any(|v| (v - h[0]).abs() > 0.01),
                "{} has a flat height field",
                material.id
            );
        }
    }

    #[test]
    fn search_matches_text_tags_and_category() {
        let glass = search_builtin("", Some("glass"));
        assert_eq!(glass.len(), 2);
        assert!(glass.iter().all(|m| m.category == "glass"));
        let rust = search_builtin("verdigris", None);
        assert_eq!(rust.len(), 1);
        assert_eq!(rust[0].id, "copper_patina");
        let wood = search_builtin("WEATHERED", Some("wood"));
        assert!(wood.iter().any(|m| m.id == "wood_planks"));
        let organic = search_builtin("bark", None);
        assert!(organic.iter().any(|m| m.id == "tree_bark"));
        assert!(search_builtin("no-such-material-xyz", None).is_empty());
    }

    #[test]
    fn embedded_projects_match_pack_files_and_validate() {
        assert_eq!(embedded::EMBEDDED_PROJECTS.len(), builtin_materials().len());
        for material in builtin_materials() {
            let embedded_text = embedded::project_json(&material.id)
                .unwrap_or_else(|| panic!("missing embedded {}", material.id));
            let disk_text = std::fs::read_to_string(&material.project_path)
                .unwrap_or_else(|e| panic!("read {}: {e}", material.project_path.display()));
            assert_eq!(
                embedded_text, disk_text,
                "{} differs from pack file",
                material.id
            );
            let project = load_builtin_source(&material).unwrap();
            assert!(project.animation.is_none());
        }
    }

    #[test]
    fn export_builtin_writes_editable_project() {
        let dir = std::env::temp_dir().join(format!(
            "glaze-builtin-library-export-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let file = export_builtin_project("frosted_glass", &dir).expect("export");
        assert_eq!(file, dir.join("frosted_glass.glaze"));
        let loaded = load_validated(&file).expect("exported project validates");
        assert_eq!(loaded.name, "Frosted Glass");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
