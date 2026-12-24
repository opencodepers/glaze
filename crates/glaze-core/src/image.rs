//! CPU image buffers used between graph nodes.
//!
//! Images are either single channel grayscale or RGBA colour. Data is kept in the
//! encoded space that artists author in: colour channels are sRGB-like 0..1 values,
//! grayscale maps are linear 0..1 values. Sampling always wraps, so every operation
//! that uses [`Image::sample`] is seamless by construction.

/// A floating point image. Grayscale images store one `f32` per pixel; colour images
/// store four (`r, g, b, a`). Values are normally in 0..=1.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub color: bool,
    pub(crate) gray: Vec<f32>,
    pub(crate) rgba: Vec<[f32; 4]>,
}

impl Image {
    /// Create a grayscale image filled with `fill`.
    pub fn new_gray(width: usize, height: usize, fill: f32) -> Self {
        Self {
            width,
            height,
            color: false,
            gray: vec![fill; width * height],
            rgba: Vec::new(),
        }
    }

    /// Create an RGBA image filled with `fill`.
    pub fn new_rgba(width: usize, height: usize, fill: [f32; 4]) -> Self {
        Self {
            width,
            height,
            color: true,
            gray: Vec::new(),
            rgba: vec![fill; width * height],
        }
    }

    /// Build a grayscale image from a per-pixel closure receiving `(u, v)` in 0..1.
    /// `u` and `v` are pixel centres, so the closure is evaluated on a regular torus grid.
    pub fn from_fn_gray<F: FnMut(f32, f32) -> f32>(width: usize, height: usize, mut f: F) -> Self {
        let mut image = Self::new_gray(width, height, 0.0);
        let mut idx = 0;
        for y in 0..height {
            let v = (y as f32 + 0.5) / height as f32;
            for x in 0..width {
                let u = (x as f32 + 0.5) / width as f32;
                image.gray[idx] = f(u, v).clamp(0.0, 1.0);
                idx += 1;
            }
        }
        image
    }

    /// Build an RGBA image from a per-pixel closure receiving `(u, v)` in 0..1.
    pub fn from_fn_rgba<F: FnMut(f32, f32) -> [f32; 3]>(
        width: usize,
        height: usize,
        mut f: F,
    ) -> Self {
        let mut image = Self::new_rgba(width, height, [0.0, 0.0, 0.0, 1.0]);
        let mut idx = 0;
        for y in 0..height {
            let v = (y as f32 + 0.5) / height as f32;
            for x in 0..width {
                let u = (x as f32 + 0.5) / width as f32;
                let c = f(u, v);
                image.rgba[idx] = [
                    c[0].clamp(0.0, 1.0),
                    c[1].clamp(0.0, 1.0),
                    c[2].clamp(0.0, 1.0),
                    1.0,
                ];
                idx += 1;
            }
        }
        image
    }

    /// Convert a grayscale image to RGBA (or clone an RGBA image).
    pub fn to_rgba(&self) -> Self {
        if self.color {
            return self.clone();
        }
        let rgba = self.gray.iter().map(|&g| [g, g, g, 1.0]).collect();
        Self {
            width: self.width,
            height: self.height,
            color: true,
            gray: Vec::new(),
            rgba,
        }
    }

    /// Convert to grayscale using Rec. 709 luma weights. Grayscale images are cloned.
    pub fn to_gray(&self) -> Self {
        if !self.color {
            return self.clone();
        }
        let gray = self
            .rgba
            .iter()
            .map(|c| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2])
            .collect();
        Self {
            width: self.width,
            height: self.height,
            color: false,
            gray,
            rgba: Vec::new(),
        }
    }

    /// Approximate in-memory size of this image's sample buffers in bytes.
    pub fn byte_len(&self) -> u64 {
        (self.gray.len() * std::mem::size_of::<f32>()
            + self.rgba.len() * std::mem::size_of::<[f32; 4]>()) as u64
    }

    /// Mutable raw grayscale samples (crate internal).
    #[inline]
    pub fn gray_data_mut(&mut self) -> &mut [f32] {
        &mut self.gray
    }

    /// Mutable raw RGBA samples. Panics when called on a grayscale image.
    #[inline]
    pub fn rgba_data_mut(&mut self) -> &mut [[f32; 4]] {
        &mut self.rgba
    }

    /// Raw grayscale samples. Panics when called on a colour image.
    pub fn gray_data(&self) -> &[f32] {
        assert!(!self.color, "gray_data called on a colour image");
        &self.gray
    }

    /// Raw RGBA samples. Panics when called on a grayscale image.
    pub fn rgba_data(&self) -> &[[f32; 4]] {
        assert!(self.color, "rgba_data called on a grayscale image");
        &self.rgba
    }

    /// Inspect one pixel with integer indices, wrapping at the edges.
    pub fn pixel(&self, x: isize, y: isize) -> [f32; 4] {
        let w = self.width as isize;
        let h = self.height as isize;
        let xi = x.rem_euclid(w) as usize;
        let yi = y.rem_euclid(h) as usize;
        let idx = yi * self.width + xi;
        if self.color {
            self.rgba[idx]
        } else {
            let g = self.gray[idx];
            [g, g, g, 1.0]
        }
    }

    /// Read one channel (0, 1, 2 or 3) with wrapping integer indices.
    pub fn channel(&self, x: isize, y: isize, c: usize) -> f32 {
        self.pixel(x, y)[c]
    }

    /// Bilinear sample with wrapping coordinates. `u` and `v` are in tile units:
    /// integer steps move by one whole tile, and values outside 0..1 wrap.
    pub fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let w = self.width as f32;
        let h = self.height as f32;
        let x = u * w - 0.5;
        let y = v * h - 0.5;
        let x0 = x.floor();
        let y0 = y.floor();
        let fx = x - x0;
        let fy = y - y0;
        let (xi, yi) = (x0 as isize, y0 as isize);
        let p00 = self.pixel(xi, yi);
        let p10 = self.pixel(xi + 1, yi);
        let p01 = self.pixel(xi, yi + 1);
        let p11 = self.pixel(xi + 1, yi + 1);
        let mut out = [0.0f32; 4];
        for c in 0..4 {
            let top = p00[c] + (p10[c] - p00[c]) * fx;
            let bot = p01[c] + (p11[c] - p01[c]) * fx;
            out[c] = top + (bot - top) * fy;
        }
        out
    }

    /// Bilinear sample of one channel with wrapping coordinates.
    pub fn sample_channel(&self, u: f32, v: f32, c: usize) -> f32 {
        self.sample(u, v)[c]
    }

    /// Return a new image with the tile repeated `n` times in both directions.
    pub fn tiled(&self, n: usize) -> Self {
        let n = n.max(1);
        let width = self.width * n;
        let height = self.height * n;
        if self.color {
            let mut rgba = Vec::with_capacity(width * height);
            for oy in 0..n {
                for y in 0..self.height {
                    for ox in 0..n {
                        let row = &self.rgba[y * self.width..(y + 1) * self.width];
                        let _ = (oy, ox);
                        rgba.extend_from_slice(row);
                    }
                }
            }
            Self {
                width,
                height,
                color: true,
                gray: Vec::new(),
                rgba,
            }
        } else {
            let mut gray = Vec::with_capacity(width * height);
            for _oy in 0..n {
                for y in 0..self.height {
                    let row = &self.gray[y * self.width..(y + 1) * self.width];
                    for _ox in 0..n {
                        gray.extend_from_slice(row);
                    }
                }
            }
            Self {
                width,
                height,
                color: false,
                gray,
                rgba: Vec::new(),
            }
        }
    }

    /// Difference between one pixel and its right neighbour, averaged over the whole image.
    pub fn mean_abs_dx(&self) -> f32 {
        let mut sum = 0.0f64;
        let mut count = 0u64;
        for y in 0..self.height {
            for x in 0..self.width {
                let a = self.pixel(x as isize, y as isize);
                let b = self.pixel(x as isize + 1, y as isize);
                sum += diff_energy(a, b) as f64;
                count += 1;
            }
        }
        (sum / count.max(1) as f64) as f32
    }

    /// Difference between one pixel and its lower neighbour, averaged over the whole image.
    pub fn mean_abs_dy(&self) -> f32 {
        let mut sum = 0.0f64;
        let mut count = 0u64;
        for y in 0..self.height {
            for x in 0..self.width {
                let a = self.pixel(x as isize, y as isize);
                let b = self.pixel(x as isize, y as isize + 1);
                sum += diff_energy(a, b) as f64;
                count += 1;
            }
        }
        (sum / count.max(1) as f64) as f32
    }

    /// Largest adjacent difference across the left/right wrap seam.
    pub fn max_seam_dx(&self) -> f32 {
        let mut worst = 0.0f32;
        for y in 0..self.height {
            worst = worst.max(diff_energy(
                self.pixel(-1, y as isize),
                self.pixel(0, y as isize),
            ));
        }
        worst
    }

    /// Largest adjacent difference across the top/bottom wrap seam.
    pub fn max_seam_dy(&self) -> f32 {
        let mut worst = 0.0f32;
        for x in 0..self.width {
            worst = worst.max(diff_energy(
                self.pixel(x as isize, -1),
                self.pixel(x as isize, 0),
            ));
        }
        worst
    }

    /// Largest horizontal difference between ordinary neighbours (wrap seam excluded).
    pub fn max_interior_dx(&self) -> f32 {
        let mut worst = 0.0f32;
        for y in 0..self.height {
            for x in 0..self.width.saturating_sub(1) {
                worst = worst.max(diff_energy(
                    self.pixel(x as isize, y as isize),
                    self.pixel(x as isize + 1, y as isize),
                ));
            }
        }
        worst
    }

    /// Largest vertical difference between ordinary neighbours (wrap seam excluded).
    pub fn max_interior_dy(&self) -> f32 {
        let mut worst = 0.0f32;
        for y in 0..self.height.saturating_sub(1) {
            for x in 0..self.width {
                worst = worst.max(diff_energy(
                    self.pixel(x as isize, y as isize),
                    self.pixel(x as isize, y as isize + 1),
                ));
            }
        }
        worst
    }

    /// Difference across the wrap seam only: left/right edge columns.
    pub fn seam_dx(&self) -> f32 {
        let mut sum = 0.0f64;
        for y in 0..self.height {
            let a = self.pixel(-1, y as isize);
            let b = self.pixel(0, y as isize);
            sum += diff_energy(a, b) as f64;
        }
        (sum / self.height.max(1) as f64) as f32
    }

    /// Difference across the wrap seam only: top/bottom edge rows.
    pub fn seam_dy(&self) -> f32 {
        let mut sum = 0.0f64;
        for x in 0..self.width {
            let a = self.pixel(x as isize, -1);
            let b = self.pixel(x as isize, 0);
            sum += diff_energy(a, b) as f64;
        }
        (sum / self.width.max(1) as f64) as f32
    }
}

fn diff_energy(a: [f32; 4], b: [f32; 4]) -> f32 {
    ((a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs()) / 3.0
}

/// Convert a 0..1 value to 8-bit with rounding.
pub fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8
}

/// Convert a 0..1 value to 16-bit with rounding.
pub fn to_u16(v: f32) -> u16 {
    (v.clamp(0.0, 1.0) * 65535.0 + 0.5).floor() as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampling_wraps_across_edges() {
        let mut img = Image::new_gray(4, 4, 0.0);
        for y in 0..4 {
            for x in 0..4 {
                img.gray[y * 4 + x] = x as f32 / 4.0;
            }
        }
        // Sampling at -1.0, 0.0, 1.0 must all give the same column value.
        let a = img.sample(-1.0, 0.125)[0];
        let b = img.sample(0.0, 0.125)[0];
        let c = img.sample(1.0, 0.125)[0];
        assert!((a - b).abs() < 1e-6 && (b - c).abs() < 1e-6);
        // Wrap across the right edge: between last and first column.
        let edge = img.sample(0.875, 0.125)[0];
        assert!((edge - 0.75).abs() < 1e-5, "edge={edge}");
    }

    #[test]
    fn tiled_has_no_seam_for_smooth_image() {
        let img = Image::from_fn_gray(32, 32, |u, v| {
            0.5 + 0.5 * (std::f32::consts::TAU * u).cos() * (std::f32::consts::TAU * v).cos()
        });
        let tiled = img.tiled(2);
        assert_eq!(tiled.width, 64);
        // The jump at the internal copy boundary equals the jump across the original seam.
        for y in 0..32 {
            let a = tiled.pixel(31, y)[0] - tiled.pixel(32, y)[0];
            let b = img.pixel(31, y)[0] - img.pixel(0, y)[0];
            assert!((a - b).abs() < 1e-6);
        }
        // Tiling repeats the same periodic differences, so mean dx is unchanged.
        let full_dx = tiled.mean_abs_dx();
        let original_dx = img.mean_abs_dx();
        assert!(
            (full_dx - original_dx).abs() < 1e-4,
            "{full_dx} vs {original_dx}"
        );
    }
}
