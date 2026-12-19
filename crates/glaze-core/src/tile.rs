//! Seamless tiling checks.
//!
//! A tile is seamless when the pixel jump across the wrap seam is no larger than the
//! jumps between ordinary neighbouring pixels inside the tile. The check compares the
//! largest single-pixel jump across the left/right and top/bottom seams with the
//! largest jump between ordinary neighbouring pixels inside the tile.

use crate::eval::MaterialMaps;
use crate::image::Image;
use serde::Serialize;

/// Extra tolerance added to the interior difference before comparing (handles flat maps).
pub const SEAM_ABS_TOLERANCE: f32 = 0.01;
/// The seam may be at most this multiple of the interior neighbour difference.
pub const SEAM_RATIO_LIMIT: f32 = 1.35;

/// Tiling metrics for one image.
#[derive(Debug, Clone, Serialize)]
pub struct TileReport {
    pub name: String,
    pub width: usize,
    pub height: usize,
    pub seam_x: f32,
    pub seam_y: f32,
    pub interior_x: f32,
    pub interior_y: f32,
    pub ratio_x: f32,
    pub ratio_y: f32,
    pub seamless: bool,
}

/// Check one image and label the report.
pub fn tile_check_image(name: &str, image: &Image) -> TileReport {
    // Compare the worst jump along the seam with the worst jump between ordinary
    // neighbours. Hard patterns (checkerboards, tile gaps) pass because their seam
    // jump is just another copy of an interior edge; a real cut has no interior match.
    let seam_x = image.max_seam_dx();
    let seam_y = image.max_seam_dy();
    let interior_x = image.max_interior_dx();
    let interior_y = image.max_interior_dy();
    let ok_x = seam_x <= interior_x * SEAM_RATIO_LIMIT + SEAM_ABS_TOLERANCE;
    let ok_y = seam_y <= interior_y * SEAM_RATIO_LIMIT + SEAM_ABS_TOLERANCE;
    TileReport {
        name: name.to_string(),
        width: image.width,
        height: image.height,
        seam_x,
        seam_y,
        interior_x,
        interior_y,
        ratio_x: seam_x / interior_x.max(1e-6),
        ratio_y: seam_y / interior_y.max(1e-6),
        seamless: ok_x && ok_y,
    }
}

/// Check every PBR map in the material set.
pub fn tile_check_maps(maps: &MaterialMaps) -> Vec<TileReport> {
    maps.maps()
        .iter()
        .map(|(name, img)| tile_check_image(name, img))
        .collect()
}

/// True when every report passed.
pub fn all_seamless(reports: &[TileReport]) -> bool {
    reports.iter().all(|r| r.seamless)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_periodic_image_passes() {
        let img = Image::from_fn_gray(64, 64, |u, v| {
            0.5 + 0.25 * (std::f32::consts::TAU * u).cos() + 0.2 * (std::f32::consts::TAU * v).sin()
        });
        let r = tile_check_image("wave", &img);
        assert!(r.seamless, "{r:?}");
        assert!(r.ratio_x < 1.3 && r.ratio_y < 1.3, "{r:?}");
    }

    #[test]
    fn hard_seam_is_detected() {
        // A linear ramp in u jumps at the wrap edge.
        let img = Image::from_fn_gray(64, 64, |u, _v| u);
        let r = tile_check_image("ramp", &img);
        assert!(!r.seamless, "ramp should fail: {r:?}");
        assert!(r.ratio_x > 5.0, "{r:?}");
    }

    #[test]
    fn quantised_hard_pattern_can_pass_when_aligned() {
        let img = Image::from_fn_gray(64, 64, |u, v| {
            if ((u * 8.0).floor() as i32 + (v * 8.0).floor() as i32) % 2 == 0 {
                0.0
            } else {
                1.0
            }
        });
        let r = tile_check_image("checker", &img);
        assert!(r.seamless, "{r:?}");
    }
}
