//! Real pixel histograms over rendered PBR maps and helper statistics for
//! levels editing (v3.7.0).
//!
//! Every number is computed from the actual rendered pixel values: grayscale
//! images use their single channel and colour images use Rec. 709 luma. Values
//! are clamped to 0..1 for binning and statistics. The same code backs the CLI
//! `glaze histogram`, the MCP `glaze_map_histogram` tool, the preview panel
//! histogram and the levels editor.

use crate::error::{GlazeError, Result};
use crate::eval::MaterialMaps;
use crate::image::Image;
use serde::{Deserialize, Serialize};

/// Default number of histogram bins.
pub const HISTOGRAM_DEFAULT_BINS: usize = 32;
/// Maximum accepted number of histogram bins.
pub const HISTOGRAM_MAX_BINS: usize = 1024;

/// Histogram and summary statistics for one rendered map.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapHistogram {
    /// Map key (`height`, `basecolor`, `normal`, ... or `packed`).
    pub map: String,
    /// Number of bins.
    pub bins: usize,
    /// Number of pixels sampled.
    pub pixels: usize,
    /// Pixel count per bin, from 0..1 in `bins` equal-width intervals.
    pub counts: Vec<u64>,
    /// Minimum sample value.
    pub min: f32,
    /// Maximum sample value.
    pub max: f32,
    /// Arithmetic mean of all samples.
    pub mean: f32,
    /// Median of all samples (average of the two centre values for even counts).
    pub median: f32,
}

/// Histograms for a material map set at one resolution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistogramReport {
    /// Material (project) name.
    pub material: String,
    /// Evaluation resolution in pixels.
    pub resolution: usize,
    /// Bin count used for every map.
    pub bins: usize,
    /// One histogram per requested map.
    pub maps: Vec<MapHistogram>,
}

/// Validate a bin count (2..=1024).
pub fn validate_histogram_bins(bins: usize) -> Result<()> {
    if !(2..=HISTOGRAM_MAX_BINS).contains(&bins) {
        return Err(GlazeError::usage(format!(
            "--bins must be between 2 and {HISTOGRAM_MAX_BINS} (got {bins})"
        )));
    }
    Ok(())
}

fn samples(image: &Image) -> Vec<f32> {
    let n = image.width * image.height;
    let mut out = Vec::with_capacity(n);
    if image.color {
        for p in image.rgba_data() {
            let luma = 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
            out.push(luma.clamp(0.0, 1.0));
        }
    } else {
        for &v in image.gray_data() {
            out.push(v.clamp(0.0, 1.0));
        }
    }
    out
}

/// Compute a histogram over one image's real pixels. `name` labels the result.
pub fn histogram_image(name: &str, image: &Image, bins: usize) -> Result<MapHistogram> {
    validate_histogram_bins(bins)?;
    if image.width == 0 || image.height == 0 {
        return Err(GlazeError::validation(format!(
            "map '{name}' has no pixels to histogram"
        )));
    }
    let vals = samples(image);
    let pixels = vals.len();
    let mut counts = vec![0u64; bins];
    let mut min = f32::INFINITY;
    let mut max = f32::NEG_INFINITY;
    let mut sum = 0.0f64;
    for &v in &vals {
        min = min.min(v);
        max = max.max(v);
        sum += v as f64;
        let idx = ((v * bins as f32).floor() as usize).min(bins - 1);
        counts[idx] += 1;
    }
    let mut sorted = vals;
    sorted.sort_by(|a, b| a.total_cmp(b));
    let median = if pixels % 2 == 1 {
        sorted[pixels / 2]
    } else {
        (sorted[pixels / 2 - 1] + sorted[pixels / 2]) * 0.5
    };
    Ok(MapHistogram {
        map: name.to_string(),
        bins,
        pixels,
        counts,
        min,
        max,
        mean: (sum / pixels as f64) as f32,
        median,
    })
}

/// Resolve a map key on a material map set, including the optional `packed` map.
pub fn material_map_image<'a>(maps: &'a MaterialMaps, map: &str) -> Result<&'a Image> {
    match map {
        "packed" => maps.packed.as_ref().ok_or_else(|| {
            GlazeError::usage("map 'packed' is not defined in this project".to_string())
        }),
        other => maps.map(other).ok_or_else(|| {
            GlazeError::usage(format!(
                "unknown map '{other}'; choose basecolor, height, normal, roughness, metallic, ao, orm or packed"
            ))
        }),
    }
}

/// Compute the histogram of one map from rendered pixels.
pub fn map_histogram(maps: &MaterialMaps, map: &str, bins: usize) -> Result<MapHistogram> {
    let img = material_map_image(maps, map)?;
    histogram_image(map, img, bins)
}

/// Compute histograms for several maps in order, rejecting unknown or duplicate keys.
pub fn map_histograms(
    maps: &MaterialMaps,
    selected: &[String],
    bins: usize,
) -> Result<Vec<MapHistogram>> {
    validate_histogram_bins(bins)?;
    if selected.is_empty() {
        return Err(GlazeError::usage(
            "at least one map is required for a histogram".to_string(),
        ));
    }
    let mut out = Vec::with_capacity(selected.len());
    let mut seen = Vec::new();
    for key in selected {
        if seen.iter().any(|k| k == key) {
            continue;
        }
        seen.push(key.clone());
        out.push(map_histogram(maps, key, bins)?);
    }
    Ok(out)
}

/// Build a full histogram report for a material map set.
pub fn histogram_report(
    maps: &MaterialMaps,
    material: &str,
    resolution: usize,
    selected: &[String],
    bins: usize,
) -> Result<HistogramReport> {
    Ok(HistogramReport {
        material: material.to_string(),
        resolution,
        bins,
        maps: map_histograms(maps, selected, bins)?,
    })
}

/// Percentile value (0..1) of an image's real samples, using the same grayscale or
/// Rec. 709 luma sampling as the histogram.
pub fn image_percentile(image: &Image, percentile: f32) -> f32 {
    if image.width == 0 || image.height == 0 {
        return 0.0;
    }
    let mut vals = samples(image);
    vals.sort_by(|a, b| a.total_cmp(b));
    let pct = percentile.clamp(0.0, 100.0);
    let idx = ((pct / 100.0) * (vals.len() - 1) as f32).round() as usize;
    vals[idx.min(vals.len() - 1)]
}

/// Compute black and white points for an Auto levels action from real pixels:
/// the low and high percentiles of the incoming image. The high point is kept at
/// least 1e-3 above the low point so the mapping stays invertible.
pub fn auto_levels_points(image: &Image, low_percentile: f32, high_percentile: f32) -> (f32, f32) {
    let lo = image_percentile(image, low_percentile).clamp(0.0, 1.0);
    let hi = image_percentile(image, high_percentile).clamp(0.0, 1.0);
    if hi <= lo + 1e-3 {
        ((lo - 0.01).max(0.0), (lo + 0.01).min(1.0).max((lo - 0.01).max(0.0) + 1e-3))
    } else {
        (lo, hi.min(1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gray_pixels(pixels: &[f32]) -> Image {
        let mut img = Image::new_gray(2, 2, 0.0);
        for (i, v) in pixels.iter().enumerate() {
            img.gray_data_mut()[i] = *v;
        }
        img
    }

    #[test]
    fn histogram_known_gray_image() {
        let img = gray_pixels(&[0.0, 0.25, 0.5, 1.0]);
        let h = histogram_image("test", &img, 4).unwrap();
        assert_eq!(h.pixels, 4);
        assert_eq!(h.bins, 4);
        assert_eq!(h.counts, vec![1, 1, 1, 1]);
        assert_eq!(h.min, 0.0);
        assert_eq!(h.max, 1.0);
        assert!((h.mean - 0.4375).abs() < 1e-6);
        assert!((h.median - 0.375).abs() < 1e-6);
    }

    #[test]
    fn histogram_known_color_uses_rec709_luma() {
        let mut img = Image::new_rgba(2, 1, [0.0, 0.0, 0.0, 1.0]);
        img.rgba_data_mut()[0] = [1.0, 0.0, 0.0, 1.0];
        img.rgba_data_mut()[1] = [0.0, 1.0, 0.0, 1.0];
        let h = histogram_image("rgb", &img, 8).unwrap();
        assert_eq!(h.pixels, 2);
        assert!((h.min - 0.2126).abs() < 1e-5);
        assert!((h.max - 0.7152).abs() < 1e-5);
        assert!((h.mean - (0.2126 + 0.7152) / 2.0).abs() < 1e-5);
        assert!((h.median - (0.2126 + 0.7152) / 2.0).abs() < 1e-5);
    }

    #[test]
    fn histogram_rejects_bad_bins_and_unknown_map() {
        let img = gray_pixels(&[0.0, 0.5, 1.0, 1.0]);
        assert!(histogram_image("x", &img, 1).is_err());
        assert!(histogram_image("x", &img, HISTOGRAM_MAX_BINS + 1).is_err());
        let maps = crate::eval::evaluate(
            &crate::presets::load_preset("brick_wall").unwrap(),
            Some(64),
        )
        .unwrap()
        .material;
        assert!(map_histogram(&maps, "nope", 8).is_err());
        assert!(map_histogram(&maps, "height", 8).is_ok());
        assert!(map_histogram(&maps, "packed", 8).is_err());
    }

    #[test]
    fn histogram_is_deterministic_and_sums_to_pixels() {
        let maps = crate::eval::evaluate(
            &crate::presets::load_preset("brick_wall").unwrap(),
            Some(64),
        )
        .unwrap()
        .material;
        let a = map_histogram(&maps, "height", 16).unwrap();
        let b = map_histogram(&maps, "height", 16).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.pixels, 64 * 64);
        assert_eq!(a.counts.iter().sum::<u64>() as usize, a.pixels);
        assert!(a.min <= a.median && a.median <= a.max);
        assert!(a.min <= a.mean && a.mean <= a.max);
    }

    #[test]
    fn auto_levels_points_follow_real_pixels() {
        let img = Image::from_fn_gray(32, 32, |u, _| 0.2 + 0.6 * u);
        let (lo, hi) = auto_levels_points(&img, 0.0, 100.0);
        assert!(lo >= 0.2 && lo < 0.25, "lo={lo}");
        assert!(hi > 0.78 && hi <= 0.8, "hi={hi}");
        let flat = gray_pixels(&[0.5, 0.5, 0.5, 0.5]);
        let (lo, hi) = auto_levels_points(&flat, 0.0, 100.0);
        assert!(lo < hi);
    }
}
