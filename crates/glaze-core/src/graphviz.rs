//! Graph illustration renderer used by `glaze graph --format png|svg`.
//!
//! The layout is deterministic: nodes are placed in layers by longest path from the
//! graph sources and sorted by id inside each layer. The PNG renderer draws at 2x and
//! downsamples for smooth edges, with a compact pixel font for labels.

use crate::error::{GlazeError, Result};
use crate::export::{encode_png, write_bytes};
use crate::graph::Project;
use crate::image::Image;
use crate::nodes::{node_spec, NodeCategory};
use font8x8::UnicodeFonts;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

const NODE_W: i32 = 224;
const NODE_H: i32 = 60;
const GAP_X: i32 = 62;
const GAP_Y: i32 = 26;
const MARGIN: i32 = 46;
const HEADER_H: i32 = 82;
const FOOTER_H: i32 = 46;

fn category_color(cat: NodeCategory) -> [u8; 3] {
    match cat {
        NodeCategory::Generator => [63, 193, 165],
        NodeCategory::Mask => [214, 132, 72],
        NodeCategory::Filter => [91, 141, 239],
        NodeCategory::Adjustment => [232, 176, 74],
        NodeCategory::Operation => [166, 120, 232],
        NodeCategory::Color => [230, 106, 156],
        NodeCategory::Post => [174, 112, 230],
        NodeCategory::Pbr => [123, 216, 143],
    }
}

/// Deterministic layered layout: returns node id -> top-left position in final pixels
/// plus the total canvas size.
pub fn layout(project: &Project) -> Result<(BTreeMap<String, (i32, i32)>, i32, i32)> {
    project.validate_strict()?;
    let order = project.topological_order()?;
    let mut layer: BTreeMap<String, usize> =
        project.nodes.iter().map(|n| (n.id.clone(), 0)).collect();
    for id in &order {
        let current = *layer.get(id).unwrap_or(&0);
        for c in project.connections.iter().filter(|c| &c.from_node == id) {
            let next = layer.entry(c.to_node.clone()).or_insert(0);
            if *next < current + 1 {
                *next = current + 1;
            }
        }
    }
    let max_layer = layer.values().copied().max().unwrap_or(0);
    let mut columns: Vec<Vec<String>> = vec![Vec::new(); max_layer + 1];
    for n in &project.nodes {
        let l = layer.get(&n.id).copied().unwrap_or(0);
        columns[l].push(n.id.clone());
    }
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for n in &project.nodes {
        names.insert(n.id.clone(), n.label().to_string());
    }
    for col in &mut columns {
        col.sort_by(|a, b| names[a].cmp(&names[b]).then_with(|| a.cmp(b)));
    }
    let max_rows = columns.iter().map(|c| c.len()).max().unwrap_or(1).max(1);
    let content_w = (max_layer as i32 + 1) * NODE_W + max_layer as i32 * GAP_X;
    let content_h = max_rows as i32 * NODE_H + (max_rows as i32 - 1) * GAP_Y;
    let width = (content_w + MARGIN * 2).max(760);
    let height = (content_h + HEADER_H + FOOTER_H).max(320);
    let mut pos = BTreeMap::new();
    let x_off = (width - content_w) / 2;
    for (li, col) in columns.iter().enumerate() {
        let col_h = col.len() as i32 * NODE_H + (col.len() as i32 - 1).max(0) * GAP_Y;
        let y_off = HEADER_H + (content_h - col_h) / 2;
        for (ri, id) in col.iter().enumerate() {
            let x = x_off + li as i32 * (NODE_W + GAP_X);
            let y = y_off + ri as i32 * (NODE_H + GAP_Y);
            pos.insert(id.clone(), (x, y));
        }
    }
    Ok((pos, width, height))
}

/// Render a graph illustration as PNG bytes and return `(bytes, width, height)`.
pub fn graph_png_bytes(project: &Project) -> Result<(Vec<u8>, u32, u32)> {
    let (pos, width, height) = layout(project)?;
    let ss = 2i32;
    let mut canvas = Canvas::new(width * ss, height * ss);
    // Background gradient.
    let bg_top = [15u8, 18, 26];
    let bg_bottom = [10u8, 12, 18];
    for y in 0..canvas.h {
        let t = y as f32 / canvas.h as f32;
        let c = [
            (bg_top[0] as f32 + (bg_bottom[0] as f32 - bg_top[0] as f32) * t) as u8,
            (bg_top[1] as f32 + (bg_bottom[1] as f32 - bg_top[1] as f32) * t) as u8,
            (bg_top[2] as f32 + (bg_bottom[2] as f32 - bg_top[2] as f32) * t) as u8,
        ];
        for x in 0..canvas.w {
            canvas.set(x, y, c);
        }
    }
    // Subtle dot grid.
    for gy in (HEADER_H * ss..(height - FOOTER_H) * ss).step_by(24 * ss as usize) {
        for gx in (MARGIN * ss..(width - MARGIN) * ss).step_by(24 * ss as usize) {
            canvas.dot(gx, gy, ss.max(1), [28, 34, 48]);
        }
    }
    // Header title and subtitle.
    let title = format!("{}  /  node graph", project.name);
    canvas.text(MARGIN * ss, 24 * ss, &title, 2 * ss, [236, 240, 247]);
    let subtitle = format!(
        "glaze {}  -  {} nodes  -  {} connections  -  seed {}",
        env!("CARGO_PKG_VERSION"),
        project.nodes.len(),
        project.connections.len(),
        project.seed
    );
    canvas.text(MARGIN * ss, 52 * ss, &subtitle, ss, [132, 145, 168]);

    // Edges first so nodes sit on top.
    for (idx, c) in project.connections.iter().enumerate() {
        let (Some(&(fx, fy)), Some(&(tx, ty))) = (pos.get(&c.from_node), pos.get(&c.to_node))
        else {
            continue;
        };
        let from_spec = project
            .node(&c.from_node)
            .and_then(|n| node_spec(&n.node_type));
        let to_spec = project
            .node(&c.to_node)
            .and_then(|n| node_spec(&n.node_type));
        let (Some(fs), Some(ts)) = (from_spec, to_spec) else {
            continue;
        };
        let out_idx = fs
            .outputs
            .iter()
            .position(|p| p.name == c.from_port)
            .unwrap_or(0);
        let in_idx = ts
            .inputs
            .iter()
            .position(|p| p.name == c.to_port)
            .unwrap_or(0);
        let out_count = fs.outputs.len().max(1) as i32;
        let in_count = ts.inputs.len().max(1) as i32;
        let sx = (fx + NODE_W) * ss;
        let sy = (fy + (NODE_H * (out_idx as i32 + 1)) / (out_count + 1)) * ss;
        let ex = tx * ss;
        let ey = (ty + (NODE_H * (in_idx as i32 + 1)) / (in_count + 1)) * ss;
        let is_color = fs
            .outputs
            .get(out_idx)
            .map(|p| p.ty == crate::nodes::DataType::Color)
            .unwrap_or(false);
        let col = if is_color {
            [226, 162, 92]
        } else {
            [154, 167, 188]
        };
        let dx = ((ex - sx).abs() / 2).max(36 * ss);
        let (c1x, c1y) = (sx + dx, sy);
        let (c2x, c2y) = (ex - dx, ey);
        let mut prev = (sx as f32, sy as f32);
        let steps = 40;
        // Dark halo for legibility, then the cable itself.
        for pass in 0..2 {
            let (thick, color) = if pass == 0 {
                (2 * ss + 2, [9, 11, 16])
            } else {
                (ss + 1, col)
            };
            let mut p = (sx as f32, sy as f32);
            for i in 1..=steps {
                let t = i as f32 / steps as f32;
                let mt = 1.0 - t;
                let x = mt * mt * mt * sx as f32
                    + 3.0 * mt * mt * t * c1x as f32
                    + 3.0 * mt * t * t * c2x as f32
                    + t * t * t * ex as f32;
                let y = mt * mt * mt * sy as f32
                    + 3.0 * mt * mt * t * c1y as f32
                    + 3.0 * mt * t * t * c2y as f32
                    + t * t * t * ey as f32;
                canvas.line(p.0 as i32, p.1 as i32, x as i32, y as i32, thick, color);
                p = (x, y);
            }
            let _ = prev;
            prev = p;
            let _ = idx;
        }
        canvas.disc(sx, sy, ss + 2, col);
        canvas.disc(ex, ey, ss + 2, col);
    }

    // Nodes.
    for n in &project.nodes {
        let Some(&(x, y)) = pos.get(&n.id) else {
            continue;
        };
        let Some(spec) = node_spec(&n.node_type) else {
            continue;
        };
        let accent = category_color(spec.category);
        let (sx, sy, sw, sh) = (x * ss, y * ss, NODE_W * ss, NODE_H * ss);
        canvas.shadow_round_rect(
            sx + 2 * ss,
            sy + 4 * ss,
            sw,
            sh,
            9 * ss,
            [0, 0, 0, 110],
            6 * ss,
        );
        canvas.round_rect(sx, sy, sw, sh, 9 * ss, [25, 32, 46]);
        canvas.round_rect_border(sx, sy, sw, sh, 9 * ss, [52, 64, 86], ss);
        // Left accent bar.
        canvas.round_rect(sx, sy, 7 * ss, sh, 4 * ss, accent);
        // Label (truncate to fit).
        let label = truncate(n.label(), 12);
        canvas.text(sx + 16 * ss, sy + 12 * ss, &label, 2 * ss, [238, 242, 248]);
        let sub = format!("{}  -  {}", spec.id, spec.category.as_str());
        canvas.text(
            sx + 16 * ss,
            sy + 38 * ss,
            &truncate(&sub, 25),
            ss,
            [142, 154, 176],
        );
        // Port dots.
        for i in 0..spec.inputs.len() {
            let py = sy + (NODE_H * (i as i32 + 1) * ss) / (spec.inputs.len() as i32 + 1);
            canvas.disc(sx, py, ss + 2, accent);
            canvas.disc(sx, py, ss, [14, 18, 26]);
        }
        for i in 0..spec.outputs.len() {
            let py = sy + (NODE_H * (i as i32 + 1) * ss) / (spec.outputs.len() as i32 + 1);
            let c = match spec.outputs[i].ty {
                crate::nodes::DataType::Gray => [170, 182, 202],
                crate::nodes::DataType::Color => [230, 170, 96],
            };
            canvas.disc(sx + sw, py, ss + 2, c);
        }
    }

    // Legend.
    let legend_y = (height - 28) * ss;
    let mut lx = MARGIN * ss;
    for (cat, label) in [
        (NodeCategory::Generator, "generator"),
        (NodeCategory::Mask, "mask"),
        (NodeCategory::Filter, "filter"),
        (NodeCategory::Adjustment, "adjustment"),
        (NodeCategory::Operation, "operation"),
        (NodeCategory::Color, "color"),
        (NodeCategory::Post, "post"),
        (NodeCategory::Pbr, "pbr / output"),
    ] {
        let col = category_color(cat);
        canvas.round_rect(lx, legend_y, 10 * ss, 10 * ss, 3 * ss, col);
        canvas.text(lx + 15 * ss, legend_y, label, ss, [142, 154, 176]);
        lx += (22 + label.len() as i32 * 8) * ss;
    }
    canvas.text(
        lx + 6 * ss,
        legend_y,
        "- cables: gray = data, amber = color",
        ss,
        [100, 112, 134],
    );

    let img = canvas.downsample(ss as usize);
    let bytes = encode_png(&img, 8, true)?;
    Ok((bytes, width as u32, height as u32))
}

/// Write a graph illustration PNG to `path`.
pub fn write_graph_png(project: &Project, path: &Path) -> Result<(u32, u32)> {
    let (bytes, w, h) = graph_png_bytes(project)?;
    write_bytes(path, &bytes)?;
    Ok((w, h))
}

/// Render the same deterministic layout as an SVG document.
pub fn graph_svg(project: &Project) -> Result<String> {
    let (pos, width, height) = layout(project)?;
    let mut s = String::new();
    let _ = writeln!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">"#
    );
    let _ = writeln!(s, r##"<rect width="100%" height="100%" fill="#0d1017"/>"##);
    let _ = writeln!(
        s,
        r#"<style>text{{font-family:ui-monospace,Menlo,Consolas,monospace}} .t{{fill:#ecf0f7;font-size:16px;font-weight:600}} .s{{fill:#8e9ab0;font-size:10px}}</style>"#
    );
    let _ = writeln!(
        s,
        r#"<text x="46" y="42" class="t" font-size="22">{} / node graph</text>"#,
        escape_xml(&project.name)
    );
    let _ = writeln!(
        s,
        r#"<text x="46" y="64" class="s">glaze {} - {} nodes - {} connections</text>"#,
        env!("CARGO_PKG_VERSION"),
        project.nodes.len(),
        project.connections.len()
    );
    for c in &project.connections {
        let (Some(&(fx, fy)), Some(&(tx, ty))) = (pos.get(&c.from_node), pos.get(&c.to_node))
        else {
            continue;
        };
        let (Some(n1), Some(n2)) = (project.node(&c.from_node), project.node(&c.to_node)) else {
            continue;
        };
        let (Some(fs), Some(ts)) = (node_spec(&n1.node_type), node_spec(&n2.node_type)) else {
            continue;
        };
        let oi = fs
            .outputs
            .iter()
            .position(|p| p.name == c.from_port)
            .unwrap_or(0);
        let ii = ts
            .inputs
            .iter()
            .position(|p| p.name == c.to_port)
            .unwrap_or(0);
        let sx = fx + NODE_W;
        let sy = fy + (NODE_H * (oi as i32 + 1)) / (fs.outputs.len().max(1) as i32 + 1);
        let ex = tx;
        let ey = ty + (NODE_H * (ii as i32 + 1)) / (ts.inputs.len().max(1) as i32 + 1);
        let dx = ((ex - sx).abs() / 2).max(36);
        let color = if fs
            .outputs
            .get(oi)
            .map(|p| p.ty == crate::nodes::DataType::Color)
            .unwrap_or(false)
        {
            "#e2a25c"
        } else {
            "#9aa7bc"
        };
        let _ = writeln!(
            s,
            r#"<path d="M {sx} {sy} C {} {sy}, {} {ey}, {ex} {ey}" fill="none" stroke="{color}" stroke-width="2"/>"#,
            sx + dx,
            ex - dx
        );
    }
    for n in &project.nodes {
        let Some(&(x, y)) = pos.get(&n.id) else {
            continue;
        };
        let Some(spec) = node_spec(&n.node_type) else {
            continue;
        };
        let c = category_color(spec.category);
        let accent = format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
        let _ = writeln!(
            s,
            r##"<g><rect x="{x}" y="{y}" width="{NODE_W}" height="{NODE_H}" rx="9" fill="#19202e" stroke="#344056"/><rect x="{x}" y="{y}" width="7" height="{NODE_H}" rx="3" fill="{accent}"/><text x="{}" y="{}" class="t">{}</text><text x="{}" y="{}" class="s">{} - {}</text></g>"##,
            x + 16,
            y + 28,
            escape_xml(&truncate(n.label(), 12)),
            x + 16,
            y + 48,
            spec.id,
            spec.category.as_str()
        );
    }
    let _ = writeln!(s, "</svg>");
    Ok(s)
}

/// Join node types and descriptions into a Mermaid flowchart.
pub fn graph_mermaid(project: &Project) -> String {
    let mut s = String::from("flowchart LR\n");
    for n in &project.nodes {
        let label = n.label().replace('"', "'");
        let ty = project
            .node(&n.id)
            .map(|n| n.node_type.clone())
            .unwrap_or_default();
        let _ = writeln!(
            s,
            "  {}[\"{}<br/>{} · {}\"]",
            safe_id(&n.id),
            label,
            n.id,
            ty
        );
    }
    for c in &project.connections {
        let _ = writeln!(
            s,
            "  {} -- \"{} → {}\" --> {}",
            safe_id(&c.from_node),
            c.from_port,
            c.to_port,
            safe_id(&c.to_node)
        );
    }
    s
}

fn safe_id(id: &str) -> String {
    let mut out = String::new();
    for ch in id.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty()
        || out
            .chars()
            .next()
            .map(|c| c.is_ascii_digit())
            .unwrap_or(false)
    {
        out.insert(0, 'n');
    }
    out
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        t.push('~');
        t
    }
}

struct Canvas {
    w: i32,
    h: i32,
    px: Vec<[u8; 3]>,
}

impl Canvas {
    fn new(w: i32, h: i32) -> Self {
        Self {
            w: w.max(1),
            h: h.max(1),
            px: vec![[0, 0, 0]; (w.max(1) * h.max(1)) as usize],
        }
    }
    fn set(&mut self, x: i32, y: i32, c: [u8; 3]) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.px[(y * self.w + x) as usize] = c;
        }
    }
    fn blend(&mut self, x: i32, y: i32, c: [u8; 3], a: f32) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            let idx = (y * self.w + x) as usize;
            let bg = self.px[idx];
            let a = a.clamp(0.0, 1.0);
            self.px[idx] = [
                (bg[0] as f32 * (1.0 - a) + c[0] as f32 * a) as u8,
                (bg[1] as f32 * (1.0 - a) + c[1] as f32 * a) as u8,
                (bg[2] as f32 * (1.0 - a) + c[2] as f32 * a) as u8,
            ];
        }
    }
    fn dot(&mut self, cx: i32, cy: i32, r: i32, c: [u8; 3]) {
        for y in -r..=r {
            for x in -r..=r {
                if x * x + y * y <= r * r {
                    self.set(cx + x, cy + y, c);
                }
            }
        }
    }
    fn disc(&mut self, cx: i32, cy: i32, r: i32, c: [u8; 3]) {
        for y in -r - 1..=r + 1 {
            for x in -r - 1..=r + 1 {
                let d = ((x * x + y * y) as f32).sqrt();
                if d <= r as f32 + 0.5 {
                    self.blend(cx + x, cy + y, c, (r as f32 + 0.6 - d).clamp(0.0, 1.0));
                }
            }
        }
    }
    fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, thick: i32, c: [u8; 3]) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let steps = dx.abs().max(dy.abs()).max(1);
        let r = (thick - 1).max(0) / 2;
        for i in 0..=steps {
            let x = x0 + dx * i / steps;
            let y = y0 + dy * i / steps;
            if r <= 0 {
                self.set(x, y, c);
            } else {
                for oy in -r..=r {
                    for ox in -r..=r {
                        if ox * ox + oy * oy <= r * r + 1 {
                            self.set(x + ox, y + oy, c);
                        }
                    }
                }
            }
        }
    }
    fn round_rect(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, c: [u8; 3]) {
        let r = r.min(w / 2).min(h / 2).max(0);
        for py in 0..h {
            for px in 0..w {
                let qx = if px < r {
                    r - px
                } else if px >= w - r {
                    px - (w - r - 1)
                } else {
                    0
                };
                let qy = if py < r {
                    r - py
                } else if py >= h - r {
                    py - (h - r - 1)
                } else {
                    0
                };
                if qx * qx + qy * qy <= r * r {
                    self.set(x + px, y + py, c);
                }
            }
        }
    }
    fn round_rect_border(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, c: [u8; 3], t: i32) {
        let r = r.min(w / 2).min(h / 2).max(0);
        for py in 0..h {
            for px in 0..w {
                let qx = if px < r {
                    r - px
                } else if px >= w - r {
                    px - (w - r - 1)
                } else {
                    0
                };
                let qy = if py < r {
                    r - py
                } else if py >= h - r {
                    py - (h - r - 1)
                } else {
                    0
                };
                let d2 = qx * qx + qy * qy;
                let outer = r * r;
                let inner_r = (r - t).max(0);
                let on_edge = px < t || py < t || px >= w - t || py >= h - t;
                if (on_edge && d2 <= outer) || (d2 <= outer && d2 > inner_r * inner_r) {
                    self.blend(x + px, y + py, c, 0.9);
                }
            }
        }
    }
    fn shadow_round_rect(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, c: [u8; 4], blur: i32) {
        for by in -blur..h + blur {
            for bx in -blur..w + blur {
                // Approximate a soft rectangle blur by distance outside the box.
                let dx = if bx < 0 {
                    -bx
                } else if bx >= w {
                    bx - w + 1
                } else {
                    0
                };
                let dy = if by < 0 {
                    -by
                } else if by >= h {
                    by - h + 1
                } else {
                    0
                };
                let dist = ((dx * dx + dy * dy) as f32).sqrt();
                if dist < blur as f32 {
                    let a = c[3] as f32 / 255.0 * (1.0 - dist / blur as f32) * 0.55;
                    self.blend(x + bx, y + by, [c[0], c[1], c[2]], a);
                }
            }
        }
        let _ = r;
    }
    fn text(&mut self, x: i32, y: i32, text: &str, scale: i32, c: [u8; 3]) {
        let mut cx = x;
        for ch in text.chars() {
            let glyph = font8x8::BASIC_FONTS.get(ch).unwrap_or([0u8; 8]);
            for (row, bits) in glyph.iter().enumerate() {
                for col in 0..8 {
                    if bits & (1 << col) != 0 {
                        for oy in 0..scale {
                            for ox in 0..scale {
                                self.set(
                                    cx + col as i32 * scale + ox,
                                    y + row as i32 * scale + oy,
                                    c,
                                );
                            }
                        }
                    }
                }
            }
            cx += 8 * scale;
        }
    }
    fn downsample(&self, factor: usize) -> Image {
        let w = (self.w as usize) / factor;
        let h = (self.h as usize) / factor;
        let mut img = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
        let f = factor.max(1);
        for y in 0..h {
            for x in 0..w {
                let mut sum = [0u32; 3];
                for oy in 0..f {
                    for ox in 0..f {
                        let sx = (x * f + ox).min(self.w as usize - 1);
                        let sy = (y * f + oy).min(self.h as usize - 1);
                        let p = self.px[sy * self.w as usize + sx];
                        sum[0] += p[0] as u32;
                        sum[1] += p[1] as u32;
                        sum[2] += p[2] as u32;
                    }
                }
                let n = (f * f) as f32;
                img.rgba_data_mut()[y * w + x] = [
                    (sum[0] as f32 / n / 255.0).clamp(0.0, 1.0),
                    (sum[1] as f32 / n / 255.0).clamp(0.0, 1.0),
                    (sum[2] as f32 / n / 255.0).clamp(0.0, 1.0),
                    1.0,
                ];
            }
        }
        img
    }
}

/// Fail with a usage error if project validation fails.
#[allow(dead_code)]
pub fn require_valid(project: &Project) -> Result<()> {
    project
        .validate_strict()
        .map_err(|e| GlazeError::validation(e.message))
}
