//! Colour helpers: hex notation, sRGB <-> HSV conversion and gradient stops.

use crate::error::{GlazeError, Result};

/// Parse `#rrggbb` (the `#` is optional) into linear-weighted float channels in 0..=1.
/// Glaze stores colour values in the same sRGB-encoded space that artists type and
/// that the base colour map is exported in.
pub fn parse_hex(text: &str) -> Result<[f32; 3]> {
    let s = text.trim().strip_prefix('#').unwrap_or(text.trim());
    if s.len() != 6 || !s.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(GlazeError::validation(format!(
            "invalid colour '{text}': expected #rrggbb, for example #b5532c"
        )));
    }
    let r = u8::from_str_radix(&s[0..2], 16).unwrap() as f32 / 255.0;
    let g = u8::from_str_radix(&s[2..4], 16).unwrap() as f32 / 255.0;
    let b = u8::from_str_radix(&s[4..6], 16).unwrap() as f32 / 255.0;
    Ok([r, g, b])
}

/// Format float channels as `#rrggbb`.
pub fn to_hex(rgb: [f32; 3]) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8
    )
}

/// Convert sRGB-encoded RGB (0..1) to HSV. Hue is in degrees 0..360.
pub fn rgb_to_hsv(rgb: [f32; 3]) -> [f32; 3] {
    let (r, g, b) = (rgb[0], rgb[1], rgb[2]);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d <= 1e-8 {
        0.0
    } else if max == r {
        60.0 * (((g - b) / d) % 6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let h = if h < 0.0 { h + 360.0 } else { h };
    let s = if max <= 1e-8 { 0.0 } else { d / max };
    [h, s, max]
}

/// Convert HSV (hue degrees, saturation, value) to RGB clipped to 0..1.
pub fn hsv_to_rgb(hsv: [f32; 3]) -> [f32; 3] {
    let h = hsv[0].rem_euclid(360.0);
    let s = hsv[1].clamp(0.0, 1.0);
    let v = hsv[2].clamp(0.0, 1.0);
    let c = v * s;
    let hp = h / 60.0;
    let x = c * (1.0 - ((hp % 2.0) - 1.0).abs());
    let (r, g, b) = match hp as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [
        (r + m).clamp(0.0, 1.0),
        (g + m).clamp(0.0, 1.0),
        (b + m).clamp(0.0, 1.0),
    ]
}

/// One stop of a colour gradient.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stop {
    pub pos: f32,
    pub color: [f32; 3],
}

/// Parse `0:#1a1a1a;0.5:#ff8800;1:#ffffff`.
/// Stops are sorted by position and must be inside 0..=1. At least two stops are required.
pub fn parse_stops(text: &str) -> Result<Vec<Stop>> {
    let mut stops = Vec::new();
    for raw in text.split(';') {
        let item = raw.trim();
        if item.is_empty() {
            continue;
        }
        let (pos, color) = item.split_once(':').ok_or_else(|| {
            GlazeError::validation(format!(
                "invalid gradient stop '{item}': expected position:#rrggbb"
            ))
        })?;
        let pos: f32 = pos.trim().parse().map_err(|_| {
            GlazeError::validation(format!(
                "invalid gradient stop position '{pos}' in '{item}'"
            ))
        })?;
        if !pos.is_finite() || !(0.0..=1.0).contains(&pos) {
            return Err(GlazeError::validation(format!(
                "gradient stop position {pos} is outside 0..1"
            )));
        }
        let color = parse_hex(color.trim())?;
        stops.push(Stop { pos, color });
    }
    if stops.len() < 2 {
        return Err(GlazeError::validation(
            "a gradient needs at least two stops, for example 0:#000000;1:#ffffff",
        ));
    }
    stops.sort_by(|a, b| {
        a.pos
            .partial_cmp(&b.pos)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(stops)
}

/// Sample a gradient with linear interpolation. `t` is clamped to 0..1.
pub fn sample_stops_linear(stops: &[Stop], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    if t <= stops[0].pos {
        return stops[0].color;
    }
    let last = stops[stops.len() - 1];
    if t >= last.pos {
        return last.color;
    }
    for pair in stops.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if t >= a.pos && t <= b.pos {
            let span = (b.pos - a.pos).max(1e-8);
            let k = (t - a.pos) / span;
            return [
                a.color[0] + (b.color[0] - a.color[0]) * k,
                a.color[1] + (b.color[1] - a.color[1]) * k,
                a.color[2] + (b.color[2] - a.color[2]) * k,
            ];
        }
    }
    last.color
}

/// Sample a gradient with smoothstep or hard step interpolation.
pub fn sample_stops(stops: &[Stop], t: f32, mode: &str) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    if mode == "step" {
        let mut color = stops[0].color;
        for s in stops {
            if t >= s.pos {
                color = s.color;
            }
        }
        return color;
    }
    if mode != "smooth" {
        return sample_stops_linear(stops, t);
    }
    if t <= stops[0].pos {
        return stops[0].color;
    }
    let last = stops[stops.len() - 1];
    if t >= last.pos {
        return last.color;
    }
    for pair in stops.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if t >= a.pos && t <= b.pos {
            let span = (b.pos - a.pos).max(1e-8);
            let k = (t - a.pos) / span;
            let k = k * k * (3.0 - 2.0 * k);
            return [
                a.color[0] + (b.color[0] - a.color[0]) * k,
                a.color[1] + (b.color[1] - a.color[1]) * k,
                a.color[2] + (b.color[2] - a.color[2]) * k,
            ];
        }
    }
    last.color
}

/// Parse one `x,y` point in 0..=1. Used for single Bezier handles.
pub fn parse_point(text: &str) -> Result<[f32; 2]> {
    let item = text.trim();
    let (x, y) = item.split_once(',').ok_or_else(|| {
        GlazeError::validation(format!("invalid point '{item}': expected x,y"))
    })?;
    let x: f32 = x.trim().parse().map_err(|_| {
        GlazeError::validation(format!("invalid x value '{x}' in '{item}'"))
    })?;
    let y: f32 = y.trim().parse().map_err(|_| {
        GlazeError::validation(format!("invalid y value '{y}' in '{item}'"))
    })?;
    if !x.is_finite() || !y.is_finite() || !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y)
    {
        return Err(GlazeError::validation(format!(
            "point '{item}' is outside 0..1"
        )));
    }
    Ok([x, y])
}

/// Parse a curve or point list as `x,y;x,y;...`. Every point must be inside 0..=1,
/// there must be at least two points, and x values must strictly increase. The failing
/// point index is named in every error. Points are not silently reordered.
pub fn parse_curve(text: &str) -> Result<Vec<[f32; 2]>> {
    let mut pts: Vec<[f32; 2]> = Vec::new();
    for raw in text.split(';') {
        let item = raw.trim();
        if item.is_empty() {
            continue;
        }
        let index = pts.len();
        let (x, y) = item.split_once(',').ok_or_else(|| {
            GlazeError::validation(format!(
                "invalid curve point at index {index} ('{item}'): expected x,y"
            ))
        })?;
        let x: f32 = x.trim().parse().map_err(|_| {
            GlazeError::validation(format!(
                "invalid curve x value '{x}' at index {index} in '{item}'"
            ))
        })?;
        let y: f32 = y.trim().parse().map_err(|_| {
            GlazeError::validation(format!(
                "invalid curve y value '{y}' at index {index} in '{item}'"
            ))
        })?;
        if !x.is_finite()
            || !y.is_finite()
            || !(0.0..=1.0).contains(&x)
            || !(0.0..=1.0).contains(&y)
        {
            return Err(GlazeError::validation(format!(
                "curve point at index {index} is outside 0..1 (x={x}, y={y})"
            )));
        }
        if let Some(prev) = pts.last() {
            if x == prev[0] {
                return Err(GlazeError::validation(format!(
                    "curve point at index {index} has duplicate x={x} (previous point has the same x)"
                )));
            }
            if x < prev[0] {
                return Err(GlazeError::validation(format!(
                    "curve point at index {index} is unsorted: x={x} is less than previous x={}",
                    prev[0]
                )));
            }
        }
        pts.push([x, y]);
    }
    if pts.len() < 2 {
        return Err(GlazeError::validation(
            "a curve needs at least two points, for example 0,0;1,1",
        ));
    }
    Ok(pts)
}

/// Evaluate a curve with smoothstep segments between its points.
pub fn sample_curve(points: &[[f32; 2]], x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x <= points[0][0] {
        return points[0][1];
    }
    let last = points[points.len() - 1];
    if x >= last[0] {
        return last[1];
    }
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if x >= a[0] && x <= b[0] {
            let span = (b[0] - a[0]).max(1e-8);
            let k = (x - a[0]) / span;
            let k = k * k * (3.0 - 2.0 * k);
            return a[1] + (b[1] - a[1]) * k;
        }
    }
    last[1]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_round_trip() {
        for rgb in [
            [0.2, 0.5, 0.8],
            [0.9, 0.1, 0.05],
            [0.5, 0.5, 0.5],
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
        ] {
            let back = hsv_to_rgb(rgb_to_hsv(rgb));
            for i in 0..3 {
                assert!((rgb[i] - back[i]).abs() < 1e-4, "{rgb:?} -> {back:?}");
            }
        }
    }

    #[test]
    fn hex_and_stops() {
        assert_eq!(parse_hex("#ff8000").unwrap(), [1.0, 128.0 / 255.0, 0.0]);
        assert!(parse_hex("#ff80").is_err());
        let stops = parse_stops("1:#ffffff;0:#000000;0.5:#ff0000").unwrap();
        assert_eq!(stops.len(), 3);
        let mid = sample_stops_linear(&stops, 0.5);
        assert_eq!(mid, [1.0, 0.0, 0.0]);
        assert!(parse_stops("0:#000000").is_err());
        assert!(parse_stops("0:#000000;1.5:#ffffff").is_err());
    }

    #[test]
    fn curve_is_monotone_between_points() {
        let pts = parse_curve("0,0.1;0.5,0.8;1,0.9").unwrap();
        assert!((sample_curve(&pts, 0.0) - 0.1).abs() < 1e-6);
        assert!((sample_curve(&pts, 1.0) - 0.9).abs() < 1e-6);
        assert!(sample_curve(&pts, 0.5) > 0.7);
    }
}
