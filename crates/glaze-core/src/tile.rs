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

/// Default per-pixel absolute difference threshold for the seam proof (v3.5.0).
pub const SEAM_DIFF_THRESHOLD: f32 = 0.06;

/// Edge continuity error for one map: the last column is compared with the
/// first column and the last row with the first row after wrapping.
#[derive(Debug, Clone, Serialize)]
pub struct SeamMapReport {
    pub map: String,
    pub width: usize,
    pub height: usize,
    pub samples: usize,
    pub threshold: f32,
    /// Mean absolute RGB difference across both wrap seams.
    pub mean_abs_error: f32,
    /// Largest absolute RGB difference across both wrap seams.
    pub max_abs_error: f32,
    /// Percentage of boundary pixels whose difference is over the threshold.
    pub percent_over_threshold: f32,
    pub over_threshold: usize,
    pub horizontal_mean: f32,
    pub vertical_mean: f32,
    pub passed: bool,
}

/// Overall seam result across every checked map.
#[derive(Debug, Clone, Serialize)]
pub struct SeamOverall {
    pub maps: usize,
    pub samples: usize,
    pub threshold: f32,
    pub mean_abs_error: f32,
    pub max_abs_error: f32,
    pub percent_over_threshold: f32,
    pub over_threshold: usize,
    pub passed: bool,
}

/// Complete seam proof report.
#[derive(Debug, Clone, Serialize)]
pub struct SeamReport {
    pub material: String,
    pub resolution: usize,
    pub threshold: f32,
    pub passed: bool,
    pub overall: SeamOverall,
    pub maps: Vec<SeamMapReport>,
}

fn seam_diff(a: [f32; 4], b: [f32; 4]) -> f32 {
    ((a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs()) / 3.0
}

fn seam_map_report(name: &str, image: &Image, threshold: f32) -> SeamMapReport {
    let w = image.width;
    let h = image.height;
    let mut sum = 0.0f64;
    let mut max = 0.0f32;
    let mut over = 0usize;
    let mut samples = 0usize;
    let mut sum_h = 0.0f64;
    let mut sum_v = 0.0f64;
    let mut count_h = 0usize;
    let mut count_v = 0usize;
    if w > 0 && h > 0 {
        for y in 0..h {
            let a = image.pixel(0, y as isize);
            let b = image.pixel(w as isize - 1, y as isize);
            let d = seam_diff(a, b);
            sum += d as f64;
            sum_h += d as f64;
            count_h += 1;
            max = max.max(d);
            if d > threshold {
                over += 1;
            }
            samples += 1;
        }
        for x in 0..w {
            let a = image.pixel(x as isize, 0);
            let b = image.pixel(x as isize, h as isize - 1);
            let d = seam_diff(a, b);
            sum += d as f64;
            sum_v += d as f64;
            count_v += 1;
            max = max.max(d);
            if d > threshold {
                over += 1;
            }
            samples += 1;
        }
    }
    let mean = (sum / samples.max(1) as f64) as f32;
    let percent = 100.0 * over as f64 / samples.max(1) as f64;
    SeamMapReport {
        map: name.to_string(),
        width: w,
        height: h,
        samples,
        threshold,
        mean_abs_error: mean,
        max_abs_error: max,
        percent_over_threshold: (percent as f32 * 100.0).round() / 100.0,
        over_threshold: over,
        horizontal_mean: (sum_h / count_h.max(1) as f64) as f32,
        vertical_mean: (sum_v / count_v.max(1) as f64) as f32,
        passed: mean <= threshold,
    }
}

/// Compute the seam proof for an explicit list of named images.
pub fn seam_check_images(
    material: &str,
    resolution: usize,
    images: &[(&str, &Image)],
    threshold: f32,
) -> SeamReport {
    let maps: Vec<SeamMapReport> = images
        .iter()
        .map(|(name, img)| seam_map_report(name, img, threshold))
        .collect();
    let mut total_samples = 0usize;
    let mut total_over = 0usize;
    let mut weighted = 0.0f64;
    let mut max = 0.0f32;
    for m in &maps {
        total_samples += m.samples;
        total_over += m.over_threshold;
        weighted += m.mean_abs_error as f64 * m.samples as f64;
        max = max.max(m.max_abs_error);
    }
    let mean = (weighted / total_samples.max(1) as f64) as f32;
    let percent = (100.0 * total_over as f64 / total_samples.max(1) as f64) as f32;
    let overall = SeamOverall {
        maps: maps.len(),
        samples: total_samples,
        threshold,
        mean_abs_error: mean,
        max_abs_error: max,
        percent_over_threshold: (percent * 100.0).round() / 100.0,
        over_threshold: total_over,
        passed: maps.iter().all(|m| m.passed),
    };
    SeamReport {
        material: material.to_string(),
        resolution,
        threshold,
        passed: overall.passed,
        overall,
        maps,
    }
}

/// Compute the seam proof for every canonical exported map, plus `packed` when
/// the project has an enabled custom channel pack.
pub fn seam_check_maps(maps: &MaterialMaps, material: &str, resolution: usize, threshold: f32) -> SeamReport {
    let mut images: Vec<(&str, &Image)> = maps.maps().iter().map(|(k, v)| (*k, *v)).collect();
    if let Some(packed) = &maps.packed {
        images.push(("packed", packed));
    }
    seam_check_images(material, resolution, &images, threshold)
}

/// Compute the seam proof for a selected map list. Unknown keys are ignored so
/// callers validate the names first.
pub fn seam_check_selected(
    maps: &MaterialMaps,
    material: &str,
    resolution: usize,
    selected: &[&str],
    threshold: f32,
) -> SeamReport {
    let mut images: Vec<(&str, &Image)> = Vec::new();
    for (key, img) in maps.maps() {
        if selected.contains(&key) {
            images.push((key, img));
        }
    }
    if selected.contains(&"packed") {
        if let Some(packed) = &maps.packed {
            images.push(("packed", packed));
        }
    }
    seam_check_images(material, resolution, &images, threshold)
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
