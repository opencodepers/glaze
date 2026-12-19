//! Periodic procedural noise primitives.
//!
//! Every function takes a tile-local coordinate and an integer period, and wraps
//! lattice cells with `rem_euclid(period)`. That makes the output exactly periodic on
//! the unit tile: the edge pixel and the first pixel see the same neighbourhood.
//! Hash functions use only integer mixing and IEEE float arithmetic, so results are
//! reproducible on every platform (no libm trig in the hash path).

/// Small, fast integer hash (based on the well-known lowbias32 mixer).
#[inline]
pub fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

/// Hash a wrapped lattice cell and seed to a 32-bit value.
#[inline]
pub fn hash_cell(ix: i32, iy: i32, period: i32, seed: u32) -> u32 {
    let p = period.max(1);
    let x = ix.rem_euclid(p) as u32;
    let y = iy.rem_euclid(p) as u32;
    let h = x
        .wrapping_mul(0x9e37_79b1)
        .wrapping_add(y.wrapping_mul(0x85eb_ca6b))
        .wrapping_add(seed.wrapping_mul(0xc2b2_ae35));
    hash_u32(h)
}

/// Hash to 0..1.
#[inline]
pub fn hash01(ix: i32, iy: i32, period: i32, seed: u32) -> f32 {
    (hash_cell(ix, iy, period, seed) >> 8) as f32 / 16_777_216.0
}

#[inline]
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
#[allow(clippy::approx_constant)]
fn grad_dot(hash: u32, x: f32, y: f32) -> f32 {
    // 8 evenly spaced gradient directions, no trig needed.
    match hash & 7 {
        0 => x,
        1 => -x,
        2 => y,
        3 => -y,
        4 => (x + y) * 0.707_106_78,
        5 => (-x + y) * 0.707_106_78,
        6 => (x - y) * 0.707_106_78,
        _ => (-x - y) * 0.707_106_78,
    }
}

/// Signed periodic Perlin gradient noise. Range is about -0.7..=0.7.
pub fn perlin_signed(u: f32, v: f32, period: i32, seed: u32) -> f32 {
    let p = period.max(1);
    let x = u * p as f32;
    let y = v * p as f32;
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let xf = x - xi as f32;
    let yf = y - yi as f32;
    let uf = fade(xf);
    let vf = fade(yf);
    let g00 = grad_dot(hash_cell(xi, yi, p, seed), xf, yf);
    let g10 = grad_dot(hash_cell(xi + 1, yi, p, seed), xf - 1.0, yf);
    let g01 = grad_dot(hash_cell(xi, yi + 1, p, seed), xf, yf - 1.0);
    let g11 = grad_dot(hash_cell(xi + 1, yi + 1, p, seed), xf - 1.0, yf - 1.0);
    lerp(lerp(g00, g10, uf), lerp(g01, g11, uf), vf)
}

/// Unit-range periodic Perlin noise (0..1 after contrast normalisation).
pub fn perlin01(u: f32, v: f32, period: i32, seed: u32) -> f32 {
    (perlin_signed(u, v, period, seed) * 1.15 + 0.5).clamp(0.0, 1.0)
}

/// Signed periodic triangular gradient noise (the `simplex` primitive).
///
/// Each square cell is split along its diagonal into two triangles and the three
/// corners of the active triangle contribute gradient dots weighted by barycentric
/// fade. It is not Ken Perlin's skewed lattice (that lattice cannot tile the square
/// exactly), but it has the same triangular simplex character and tiles exactly.
pub fn simplex_signed(u: f32, v: f32, period: i32, seed: u32) -> f32 {
    let p = period.max(1);
    let x = u * p as f32;
    let y = v * p as f32;
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let xf = x - xi as f32;
    let yf = y - yi as f32;

    let (a, b, c, wa, wb, wc) = if xf > yf {
        // Lower triangle: corners (0,0), (1,0), (1,1).
        let wa = 1.0 - xf;
        let wb = xf - yf;
        let wc = yf;
        (
            (xi, yi, xf, yf),
            (xi + 1, yi, xf - 1.0, yf),
            (xi + 1, yi + 1, xf - 1.0, yf - 1.0),
            wa,
            wb,
            wc,
        )
    } else {
        // Upper triangle: corners (0,0), (0,1), (1,1).
        let wa = 1.0 - yf;
        let wb = yf - xf;
        let wc = xf;
        (
            (xi, yi, xf, yf),
            (xi, yi + 1, xf, yf - 1.0),
            (xi + 1, yi + 1, xf - 1.0, yf - 1.0),
            wa,
            wb,
            wc,
        )
    };
    let _ = (c.2, c.3);
    let g = |cell: (i32, i32, f32, f32)| -> f32 {
        grad_dot(hash_cell(cell.0, cell.1, p, seed), cell.2, cell.3)
            * (wb_or_hash(cell, wa, wb, wc))
    };
    // Attenuation uses the barycentric weight squared, so gradients vanish at corners.
    let n = grad_dot(hash_cell(a.0, a.1, p, seed), a.2, a.3) * wa * wa
        + grad_dot(hash_cell(b.0, b.1, p, seed), b.2, b.3) * wb * wb
        + grad_dot(hash_cell(c.0, c.1, p, seed), c.2, c.3) * wc * wc;
    let _ = g;
    n
}

#[inline]
fn wb_or_hash(_cell: (i32, i32, f32, f32), wa: f32, wb: f32, _wc: f32) -> f32 {
    let _ = wa;
    wb
}

/// Unit-range periodic triangular gradient noise.
pub fn simplex01(u: f32, v: f32, period: i32, seed: u32) -> f32 {
    (simplex_signed(u, v, period, seed) * 2.0 + 0.5).clamp(0.0, 1.0)
}

/// Signed periodic smooth value noise. Range is -1..=1.
pub fn value_signed(u: f32, v: f32, period: i32, seed: u32) -> f32 {
    let p = period.max(1);
    let x = u * p as f32;
    let y = v * p as f32;
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let xf = fade(x - xi as f32);
    let yf = fade(y - yi as f32);
    let v00 = hash01(xi, yi, p, seed);
    let v10 = hash01(xi + 1, yi, p, seed);
    let v01 = hash01(xi, yi + 1, p, seed);
    let v11 = hash01(xi + 1, yi + 1, p, seed);
    let a = lerp(v00, v10, xf);
    let b = lerp(v01, v11, xf);
    lerp(a, b, yf) * 2.0 - 1.0
}

/// Unit-range periodic value noise.
pub fn value01(u: f32, v: f32, period: i32, seed: u32) -> f32 {
    (value_signed(u, v, period, seed) * 0.5 + 0.5).clamp(0.0, 1.0)
}

/// Result of a periodic Worley (cellular) query.
#[derive(Debug, Clone, Copy)]
pub struct Worley {
    /// Distance to the nearest feature point, in cell units.
    pub d1: f32,
    /// Distance to the second nearest feature point, in cell units.
    pub d2: f32,
    /// Random value 0..1 assigned to the nearest cell.
    pub cell: f32,
}

/// Periodic Worley noise with `period` cells per tile. `jitter` is 0..1.
pub fn worley(u: f32, v: f32, period: i32, jitter: f32, seed: u32) -> Worley {
    let p = period.max(1);
    let x = u * p as f32;
    let y = v * p as f32;
    let ci = x.floor() as i32;
    let cj = y.floor() as i32;
    let mut d1 = f32::MAX;
    let mut d2 = f32::MAX;
    let mut nearest_hash = 0u32;
    for oy in -1..=1 {
        for ox in -1..=1 {
            let cx = ci + ox;
            let cy = cj + oy;
            let h = hash_cell(cx, cy, p, seed);
            let jx = (h & 0xffff) as f32 / 65535.0 - 0.5;
            let jy = ((h >> 16) & 0xffff) as f32 / 65535.0 - 0.5;
            let px = cx as f32 + 0.5 + jx * jitter;
            let py = cy as f32 + 0.5 + jy * jitter;
            let dx = x - px;
            let dy = y - py;
            let d = (dx * dx + dy * dy).sqrt();
            if d < d1 {
                d2 = d1;
                d1 = d;
                nearest_hash = hash_u32(h ^ 0xa511_e9b3);
            } else if d < d2 {
                d2 = d;
            }
        }
    }
    Worley {
        d1,
        d2,
        cell: (nearest_hash >> 8) as f32 / 16_777_216.0,
    }
}

/// Periodic fractal Brownian motion built from Perlin octaves.
/// Returns unit-range values. `lacunarity` is 2 (period doubles per octave).
pub fn fbm(u: f32, v: f32, period: i32, octaves: i32, gain: f32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 1.0;
    let mut norm = 0.0;
    let mut p = period.max(1);
    for o in 0..octaves.max(1) {
        let n = perlin_signed(u, v, p, seed.wrapping_add(o as u32 * 7919));
        sum += n * amp;
        norm += amp;
        amp *= gain;
        p = p.saturating_mul(2).min(1 << 20);
    }
    ((sum / norm.max(1e-6)) * 1.15 + 0.5).clamp(0.0, 1.0)
}

/// Periodic billowy fBm (absolute Perlin octaves), unit range.
pub fn billow(u: f32, v: f32, period: i32, octaves: i32, gain: f32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 1.0;
    let mut norm = 0.0;
    let mut p = period.max(1);
    for o in 0..octaves.max(1) {
        let n = (perlin_signed(u, v, p, seed.wrapping_add(o as u32 * 7919)) * 1.6)
            .abs()
            .min(1.0);
        sum += n * amp;
        norm += amp;
        amp *= gain;
        p = p.saturating_mul(2).min(1 << 20);
    }
    (sum / norm.max(1e-6)).clamp(0.0, 1.0)
}

/// Periodic ridged fBm with 1 - |n| ridges, unit range.
pub fn ridged(u: f32, v: f32, period: i32, octaves: i32, gain: f32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 1.0;
    let mut norm = 0.0;
    let mut p = period.max(1);
    for o in 0..octaves.max(1) {
        let n = perlin_signed(u, v, p, seed.wrapping_add(o as u32 * 7919));
        let r = 1.0 - (n * 1.6).abs().min(1.0);
        sum += r * r * amp;
        norm += amp;
        amp *= gain;
        p = p.saturating_mul(2).min(1 << 20);
    }
    (sum / norm.max(1e-6)).clamp(0.0, 1.0)
}

/// Periodic turbulence (sum of absolute Perlin octaves), unit range.
pub fn turbulence(u: f32, v: f32, period: i32, octaves: i32, gain: f32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 1.0;
    let mut norm = 0.0;
    let mut p = period.max(1);
    for o in 0..octaves.max(1) {
        let n = perlin_signed(u, v, p, seed.wrapping_add(o as u32 * 7919));
        sum += (n * 1.6).abs().min(1.0) * amp;
        norm += amp;
        amp *= gain;
        p = p.saturating_mul(2).min(1 << 20);
    }
    (sum / norm.max(1e-6)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seam_ratio_perlin() -> f32 {
        // Compare the wrap seam to the largest interior adjacent-cell difference.
        let n = 128;
        let mut seam = 0.0f32;
        let mut inner = 0.0f32;
        for i in 0..n {
            let u = i as f32 / n as f32;
            seam += (perlin01(0.0, u, 4, 7) - perlin01(1.0, u, 4, 7)).abs();
            seam += (perlin01(u, 0.0, 4, 7) - perlin01(u, 1.0, 4, 7)).abs();
            let um = (i as f32 + 0.5) / n as f32;
            inner += (perlin01(um, u, 4, 7) - perlin01(um + 1.0 / n as f32, u, 4, 7)).abs();
            inner += (perlin01(u, um, 4, 7) - perlin01(u, um + 1.0 / n as f32, 4, 7)).abs();
        }
        seam / inner.max(1e-6)
    }

    #[test]
    fn periodic_perlin_has_no_seam() {
        // Adjacent pixels at the seam differ exactly as much as ordinary neighbours.
        let r = seam_ratio_perlin();
        assert!(r < 0.15, "seam ratio {r}");
    }

    #[test]
    fn periodic_primitives_tile_exactly() {
        for p in [1, 2, 3, 5, 8] {
            for &(u, v) in &[(0.13, 0.77), (0.91, 0.24), (0.5, 0.5)] {
                for seed in [0u32, 9, 12345] {
                    let puv = perlin_signed(u, v, p, seed);
                    assert!((puv - perlin_signed(u + 1.0, v, p, seed)).abs() < 1e-5);
                    assert!((puv - perlin_signed(u, v + 1.0, p, seed)).abs() < 1e-5);
                    let suv = simplex_signed(u, v, p, seed);
                    assert!((suv - simplex_signed(u + 1.0, v, p, seed)).abs() < 1e-5);
                    assert!((suv - simplex_signed(u, v + 1.0, p, seed)).abs() < 1e-5);
                    let vuv = value_signed(u, v, p, seed);
                    assert!((vuv - value_signed(u + 1.0, v, p, seed)).abs() < 1e-5);
                    let w0 = worley(u, v, p, 0.8, seed);
                    let w1 = worley(u + 1.0, v, p, 0.8, seed);
                    assert!((w0.d1 - w1.d1).abs() < 1e-4 && (w0.cell - w1.cell).abs() < 1e-6);
                    let w2 = worley(u, v + 1.0, p, 0.8, seed);
                    assert!((w0.d1 - w2.d1).abs() < 1e-4);
                }
            }
        }
    }

    #[test]
    fn perlin_is_bounded_and_centred() {
        let mut sum = 0.0;
        let mut min = f32::MAX;
        let mut max = f32::MIN;
        for y in 0..64 {
            for x in 0..64 {
                let v = perlin01(x as f32 / 64.0, y as f32 / 64.0, 6, 3);
                sum += v;
                min = min.min(v);
                max = max.max(v);
            }
        }
        let mean = sum / 4096.0;
        assert!(mean > 0.4 && mean < 0.6, "mean {mean}");
        assert!(min >= 0.0 && max <= 1.0);
        assert!(max - min > 0.5, "range too small: {min}..{max}");
    }

    #[test]
    fn fbm_and_worley_are_finite_and_wrap() {
        for &(u, v) in &[(0.2, 0.7), (0.0, 0.5)] {
            let a = fbm(u, v, 3, 5, 0.5, 4);
            let b = fbm(u + 1.0, v, 3, 5, 0.5, 4);
            assert!((a - b).abs() < 1e-5);
            assert!((0.0..=1.0).contains(&a));
            let r = ridged(u, v, 3, 4, 0.5, 4);
            assert!((r - ridged(u, v + 1.0, 3, 4, 0.5, 4)).abs() < 1e-5);
            let t = turbulence(u, v, 3, 4, 0.5, 4);
            assert!((t - turbulence(u + 1.0, v, 3, 4, 0.5, 4)).abs() < 1e-5);
        }
    }
}
