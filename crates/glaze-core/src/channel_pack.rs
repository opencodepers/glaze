//! Custom packed-map output (v2.5.0).
//!
//! A project can carry an optional `channel_pack` object (`.glaze` format v5) that
//! packs up to four sources into R, G, B and A. Each channel picks a canonical
//! material map (`basecolor`, `height`, `normal`, `roughness`, `metallic`, `ao`,
//! `orm`) or a graph output (`<node>:<port>`), can invert its value, and the pack
//! stores an 8-bit or 16-bit quantisation choice. The packed map is rendered with
//! the normal evaluation pipeline, saved in the document and exported through the
//! existing export targets as the `packed` map.

use crate::error::{GlazeError, Result};
use crate::eval::{evaluate_auto, MaterialMaps};
use crate::graph::Project;
use crate::image::{to_u16, to_u8, Image};
use crate::interchange::{encode_raster, ImageFormat, Raster};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Channel names of a packed map, in R, G, B, A order.
pub const CHANNEL_PACK_CHANNELS: [&str; 4] = ["r", "g", "b", "a"];

/// Canonical material map names accepted as channel sources.
pub const CHANNEL_PACK_MAPS: [&str; 7] = [
    "basecolor",
    "height",
    "normal",
    "roughness",
    "metallic",
    "ao",
    "orm",
];

/// One packed-map channel: a source reference and an optional invert.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChannelSource {
    /// Canonical map name, `<node>:<port>` graph output reference, or empty for a
    /// constant (0.0 in R/G/B, 1.0 in A).
    #[serde(default)]
    pub source: String,
    /// Invert the sampled value (`1 - value`).
    #[serde(default)]
    pub invert: bool,
}

impl Default for ChannelSource {
    fn default() -> Self {
        Self {
            source: String::new(),
            invert: false,
        }
    }
}

impl ChannelSource {
    /// Construct a channel source.
    pub fn new(source: impl Into<String>, invert: bool) -> Self {
        Self {
            source: source.into(),
            invert,
        }
    }
}

fn default_enabled() -> bool {
    true
}

fn default_bit_depth() -> u8 {
    8
}

/// Channel pack saved in the project document (`.glaze` format v5+).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChannelPack {
    /// Enabled packs are rendered during evaluation and exported automatically.
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// Quantisation bit depth: 8 or 16.
    #[serde(default = "default_bit_depth")]
    pub bit_depth: u8,
    /// Red channel source.
    #[serde(default)]
    pub r: ChannelSource,
    /// Green channel source.
    #[serde(default)]
    pub g: ChannelSource,
    /// Blue channel source.
    #[serde(default)]
    pub b: ChannelSource,
    /// Alpha channel source.
    #[serde(default)]
    pub a: ChannelSource,
}

impl Default for ChannelPack {
    fn default() -> Self {
        Self {
            enabled: true,
            bit_depth: 8,
            r: ChannelSource::new("basecolor", false),
            g: ChannelSource::new("roughness", false),
            b: ChannelSource::new("metallic", false),
            a: ChannelSource::new("ao", false),
        }
    }
}

impl ChannelPack {
    /// Channel by index: 0 = R, 1 = G, 2 = B, 3 = A.
    pub fn channel(&self, index: usize) -> &ChannelSource {
        match index {
            0 => &self.r,
            1 => &self.g,
            2 => &self.b,
            _ => &self.a,
        }
    }

    /// Mutable channel by index: 0 = R, 1 = G, 2 = B, 3 = A.
    pub fn channel_mut(&mut self, index: usize) -> &mut ChannelSource {
        match index {
            0 => &mut self.r,
            1 => &mut self.g,
            2 => &mut self.b,
            _ => &mut self.a,
        }
    }

    /// All four channel sources in R, G, B, A order.
    pub fn channels(&self) -> [&ChannelSource; 4] {
        [&self.r, &self.g, &self.b, &self.a]
    }

    /// Check bit depth and that every non-empty source resolves in `project`.
    pub fn validate(&self, project: &Project) -> Vec<GlazeError> {
        let mut errors = Vec::new();
        if self.bit_depth != 8 && self.bit_depth != 16 {
            errors.push(
                GlazeError::validation(format!(
                    "channel pack bit_depth must be 8 or 16, got {}",
                    self.bit_depth
                ))
                .with_subject("channel_pack"),
            );
        }
        for (index, entry) in self.channels().iter().enumerate() {
            let name = CHANNEL_PACK_CHANNELS[index];
            let source = entry.source.trim();
            if source.is_empty() {
                continue;
            }
            if CHANNEL_PACK_MAPS.contains(&source) {
                continue;
            }
            if let Some((node_id, port)) = source.split_once(':') {
                let node_id = node_id.trim();
                let port = port.trim();
                if node_id.is_empty() || port.is_empty() {
                    errors.push(
                        GlazeError::validation(format!(
                            "channel_pack.{name} source '{source}' is not a valid node:port reference"
                        ))
                        .with_subject("channel_pack"),
                    );
                    continue;
                }
                match project.node(node_id) {
                    None => errors.push(
                        GlazeError::validation(format!(
                            "channel_pack.{name} source '{source}' references unknown node '{node_id}'"
                        ))
                        .with_subject("channel_pack"),
                    ),
                    Some(node) => {
                        if let Some(spec) = crate::nodes::node_spec(&node.node_type) {
                            if spec.output(port).is_none() && spec.outputs.is_empty() {
                                errors.push(
                                    GlazeError::validation(format!(
                                        "channel_pack.{name} source '{source}': node '{node_id}' ({}) has no outputs",
                                        node.node_type
                                    ))
                                    .with_subject("channel_pack"),
                                );
                            }
                        }
                    }
                }
                continue;
            }
            errors.push(
                GlazeError::validation(format!(
                    "channel_pack.{name} source '{source}' is not a map name (basecolor, height, normal, roughness, metallic, ao, orm) or node:port reference"
                ))
                .with_subject("channel_pack"),
            );
        }
        errors
    }

    /// True when the channel pack is enabled and present.
    pub fn is_enabled(pack: &Option<ChannelPack>) -> bool {
        pack.as_ref().map(|p| p.enabled).unwrap_or(false)
    }
}

/// Description of one rendered packed channel, for reports and UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PackedChannelInfo {
    /// `r`, `g`, `b` or `a`.
    pub channel: String,
    /// Source reference (`basecolor`, `node:port`, or empty for a constant).
    pub source: String,
    /// True when the value is inverted.
    pub invert: bool,
    /// Constant value used when source is empty.
    pub constant: f32,
}

/// Result of rendering a packed map from a project.
#[derive(Debug, Clone)]
pub struct ChannelPackResult {
    /// Packed RGBA image, quantised to the pack bit depth.
    pub image: Image,
    /// Encoded RGBA PNG bytes (8-bit or 16-bit per the pack setting).
    pub png: Vec<u8>,
    /// Bit depth used (8 or 16).
    pub bit_depth: u8,
    /// Resolution in pixels.
    pub resolution: usize,
    /// Channel descriptions in R, G, B, A order.
    pub channels: Vec<PackedChannelInfo>,
}

/// Quantise a 0..1 value to 8 or 16 bits (round to nearest code, return the float).
pub fn quantize(value: f32, bit_depth: u8) -> f32 {
    let v = value.clamp(0.0, 1.0);
    if bit_depth == 16 {
        to_u16(v) as f32 / 65535.0
    } else {
        to_u8(v) as f32 / 255.0
    }
}

/// Resolve a channel source to the image and colour component it reads.
fn resolve_source<'a>(
    source: &str,
    outputs: &'a BTreeMap<(String, String), Image>,
    maps: &'a MaterialMaps,
) -> Result<Option<&'a Image>> {
    let source = source.trim();
    if source.is_empty() {
        return Ok(None);
    }
    if let Some((node_id, port)) = source.split_once(':') {
        let key = (node_id.trim().to_string(), port.trim().to_string());
        return outputs.get(&key).map(Some).ok_or_else(|| {
            GlazeError::evaluation(format!(
                "channel pack source '{source}' has no evaluated output '{}.{}'",
                key.0, key.1
            ))
            .with_node(key.0.clone())
            .with_port(key.1.clone())
        });
    }
    let image = match source {
        "basecolor" | "base_color" | "baseColor" => &maps.base_color,
        "height" => &maps.height,
        "normal" => &maps.normal,
        "roughness" => &maps.roughness,
        "metallic" | "metalness" => &maps.metallic,
        "ao" => &maps.ao,
        "orm" => &maps.orm,
        other => {
            return Err(GlazeError::usage(format!(
                "unknown channel pack source '{other}': use a map name or node:port"
            )))
        }
    };
    Ok(Some(image))
}

/// Render a channel pack from evaluated outputs and material maps.
///
/// For a grayscale source the single value feeds every target channel. For a colour
/// source R, G and B take the matching colour component and A takes the alpha
/// component. Empty sources use a constant (0.0 in R/G/B, 1.0 in A). Invert maps
/// `v` to `1 - v`; every value is then quantised to 8 or 16 bits.
pub fn render_channel_pack(
    pack: &ChannelPack,
    outputs: &BTreeMap<(String, String), Image>,
    maps: &MaterialMaps,
    width: usize,
    height: usize,
) -> Result<Image> {
    if pack.bit_depth != 8 && pack.bit_depth != 16 {
        return Err(GlazeError::usage(format!(
            "channel pack bit_depth must be 8 or 16, got {}",
            pack.bit_depth
        )));
    }
    let mut sources: [Option<&Image>; 4] = [None; 4];
    for i in 0..4 {
        sources[i] = resolve_source(&pack.channel(i).source, outputs, maps)?;
    }
    let mut info = ChannelPackResult {
        image: Image::new_rgba(width, height, [0.0, 0.0, 0.0, 1.0]),
        png: Vec::new(),
        bit_depth: pack.bit_depth,
        resolution: width,
        channels: Vec::new(),
    };
    let _ = &info;
    let data = info.image.rgba_data_mut();
    for y in 0..height {
        for x in 0..width {
            let mut px = [0.0f32; 4];
            for (i, px_ch) in px.iter_mut().enumerate() {
                let cfg = pack.channel(i);
                let raw = match sources[i] {
                    None => {
                        if i == 3 {
                            1.0
                        } else {
                            0.0
                        }
                    }
                    Some(img) => {
                        let p = img.pixel(x as isize, y as isize);
                        if img.color {
                            if i == 3 {
                                p[3]
                            } else {
                                p[i]
                            }
                        } else {
                            p[0]
                        }
                    }
                };
                let v = if cfg.invert { 1.0 - raw } else { raw };
                *px_ch = quantize(v, pack.bit_depth);
            }
            data[y * width + x] = px;
        }
    }
    Ok(info.image)
}

/// Encode a packed RGBA image as PNG at 8 or 16 bits per channel.
pub fn encode_channel_pack_png(image: &Image, bit_depth: u8) -> Result<Vec<u8>> {
    if bit_depth != 8 && bit_depth != 16 {
        return Err(GlazeError::usage(format!(
            "channel pack bit_depth must be 8 or 16, got {bit_depth}"
        )));
    }
    let rgba = image.to_rgba();
    let mut data = Vec::with_capacity(rgba.width * rgba.height * 4);
    for p in rgba.rgba_data() {
        data.extend_from_slice(&[p[0].clamp(0.0, 1.0), p[1].clamp(0.0, 1.0), p[2].clamp(0.0, 1.0), p[3].clamp(0.0, 1.0)]);
    }
    let raster = Raster::new(rgba.width, rgba.height, 4, data);
    encode_raster(
        &raster,
        if bit_depth == 16 {
            ImageFormat::Png16
        } else {
            ImageFormat::Png8
        },
    )
}

/// Channel descriptions for a pack (constant value included).
pub fn describe_channels(pack: &ChannelPack) -> Vec<PackedChannelInfo> {
    CHANNEL_PACK_CHANNELS
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let cfg = pack.channel(i);
            PackedChannelInfo {
                channel: name.to_string(),
                source: cfg.source.trim().to_string(),
                invert: cfg.invert,
                constant: if i == 3 { 1.0 } else { 0.0 },
            }
        })
        .collect()
}

/// Evaluate `project` (at `resolution` when given) and render its saved channel pack.
pub fn render_project_channel_pack(
    project: &Project,
    resolution: Option<usize>,
) -> Result<ChannelPackResult> {
    let pack = project.channel_pack.as_ref().ok_or_else(|| {
        GlazeError::usage("project has no channel_pack; add one with `glaze channel-pack` or the editor Channel Pack panel")
    })?;
    let ev = evaluate_auto(project, resolution)?;
    let image = render_channel_pack(pack, &ev.outputs, &ev.material, ev.resolution, ev.resolution)?;
    let png = encode_channel_pack_png(&image, pack.bit_depth)?;
    Ok(ChannelPackResult {
        image,
        png,
        bit_depth: pack.bit_depth,
        resolution: ev.resolution,
        channels: describe_channels(pack),
    })
}

/// Render a packed map with explicit channel overrides (used by CLI/MCP tools).
#[allow(clippy::too_many_arguments)]
pub fn render_channel_pack_with_overrides(
    project: &Project,
    resolution: Option<usize>,
    channels: Option<[ChannelSource; 4]>,
    bit_depth: Option<u8>,
) -> Result<ChannelPackResult> {
    let base = project.channel_pack.clone().unwrap_or_default();
    let mut pack = base;
    if let Some(ch) = channels {
        pack.r = ch[0].clone();
        pack.g = ch[1].clone();
        pack.b = ch[2].clone();
        pack.a = ch[3].clone();
    }
    if let Some(depth) = bit_depth {
        pack.bit_depth = depth;
    }
    if pack.bit_depth != 8 && pack.bit_depth != 16 {
        return Err(GlazeError::usage(format!(
            "channel pack bit depth must be 8 or 16, got {}",
            pack.bit_depth
        )));
    }
    let ev = evaluate_auto(project, resolution)?;
    let image = render_channel_pack(&pack, &ev.outputs, &ev.material, ev.resolution, ev.resolution)?;
    let png = encode_channel_pack_png(&image, pack.bit_depth)?;
    Ok(ChannelPackResult {
        image,
        png,
        bit_depth: pack.bit_depth,
        resolution: ev.resolution,
        channels: describe_channels(&pack),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::Node;
    use crate::presets::starter_project;

    fn pack_project() -> Project {
        let mut p = starter_project("pack", 64);
        p.channel_pack = Some(ChannelPack {
            enabled: true,
            bit_depth: 8,
            r: ChannelSource::new("basecolor", false),
            g: ChannelSource::new("roughness", false),
            b: ChannelSource::new("metallic", true),
            a: ChannelSource::new("height_noise:out", false),
        });
        p
    }

    #[test]
    fn render_packs_sources_inverts_and_constants() {
        let p = pack_project();
        let ev = evaluate_auto(&p, Some(64)).unwrap();
        let pack = p.channel_pack.as_ref().unwrap();
        let img = render_channel_pack(pack, &ev.outputs, &ev.material, 64, 64).unwrap();
        assert_eq!(img.width, 64);
        assert_eq!(img.height, 64);
        let noise = ev.outputs.get(&("height_noise".to_string(), "out".to_string())).unwrap();
        for y in 0..64 {
            for x in 0..64 {
                let px = img.pixel(x as isize, y as isize);
                let base = ev.material.base_color.pixel(x as isize, y as isize);
                let rough = ev.material.roughness.pixel(x as isize, y as isize)[0];
                let metal = ev.material.metallic.pixel(x as isize, y as isize)[0];
                let n = noise.pixel(x as isize, y as isize)[0];
                assert!((px[0] - quantize(base[0], 8)).abs() < 1e-6);
                assert!((px[1] - quantize(rough, 8)).abs() < 1e-6);
                assert!((px[2] - quantize(1.0 - metal, 8)).abs() < 1e-6);
                assert!((px[3] - quantize(n, 8)).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn empty_channels_use_constants_and_16bit_png_encodes() {
        let mut p = pack_project();
        p.channel_pack.as_mut().unwrap().bit_depth = 16;
        p.channel_pack.as_mut().unwrap().r = ChannelSource::default();
        p.channel_pack.as_mut().unwrap().a = ChannelSource::default();
        let result = render_project_channel_pack(&p, Some(64)).unwrap();
        let px = result.image.pixel(0, 0);
        assert_eq!(px[0], 0.0);
        assert_eq!(px[3], 1.0);
        assert_eq!(result.bit_depth, 16);
        // PNG signature and IHDR bit depth 16 (byte 24 of IHDR data).
        assert_eq!(&result.png[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
        assert_eq!(result.png[24], 16);
    }

    #[test]
    fn validation_rejects_bad_depth_and_unknown_sources() {
        let mut p = pack_project();
        {
            let pack = p.channel_pack.as_mut().unwrap();
            pack.bit_depth = 10;
            pack.r = ChannelSource::new("bogus", false);
            pack.g = ChannelSource::new("missing:out", false);
        }
        let errors = p.channel_pack.as_ref().unwrap().validate(&p);
        assert!(errors.iter().any(|e| e.message.contains("bit_depth must be 8 or 16")));
        assert!(errors.iter().any(|e| e.message.contains("not a map name")));
        assert!(errors.iter().any(|e| e.message.contains("unknown node 'missing'")));
    }

    #[test]
    fn format_v5_roundtrips_channel_pack() {
        let p = pack_project();
        assert_eq!(p.version, crate::graph::CURRENT_VERSION);
        assert_eq!(p.version, 6);
        let json = crate::graph::project_to_json(&p).unwrap();
        assert!(json.contains("\"channel_pack\""));
        let back = crate::graph::parse_project_str(&json).unwrap();
        assert_eq!(back.channel_pack, p.channel_pack);
        assert!(back.validate().is_empty(), "{:?}", back.validate());
    }

    #[test]
    fn graph_output_without_output_port_is_validated() {
        let mut p = project_from_nodes();
        p.channel_pack = Some(ChannelPack {
            enabled: true,
            bit_depth: 8,
            r: ChannelSource::new("noise:out", false),
            ..ChannelPack::default()
        });
        assert!(p.channel_pack.as_ref().unwrap().validate(&p).is_empty());
    }

    fn project_from_nodes() -> Project {
        let mut p = Project::empty("x");
        p.add_node(Node::new("noise", "fbm"));
        p
    }
}
