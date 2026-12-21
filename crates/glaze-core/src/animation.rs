//! Timeline animation for Glaze projects (v1.7.0).
//!
//! An animation stores keyframes for numeric node parameters. At a given time
//! [`apply_animation`] clones the project and writes the sampled parameter values
//! into the node parameters, so every existing evaluator, exporter and preview
//! path works on animated projects without special cases.

use crate::error::{GlazeError, Result};
use crate::graph::{Node, Project};
use crate::nodes::node_spec;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::collections::BTreeSet;

/// Default animation duration in seconds.
pub const DEFAULT_DURATION: f32 = 4.0;
/// Default animation frame rate.
pub const DEFAULT_FPS: u32 = 24;
/// Lowest allowed frame rate.
pub const MIN_FPS: u32 = 1;
/// Highest allowed frame rate.
pub const MAX_FPS: u32 = 120;
/// Allowed keyframe interpolation modes.
pub const INTERPOLATIONS: [&str; 3] = ["linear", "ease", "hold"];

/// One keyframe on a tracked parameter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Keyframe {
    /// Time in seconds from the start of the animation, `0.0..=duration`.
    pub time: f32,
    /// Parameter value at this time: a number or an array of numbers (colour/vector).
    pub value: Json,
    /// Interpolation toward the next key: `linear`, `ease` or `hold`.
    #[serde(default = "default_interpolation")]
    pub interpolation: String,
}

fn default_interpolation() -> String {
    "linear".to_string()
}

/// Animation of one node parameter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnimationTrack {
    /// Node id that owns the parameter.
    pub node: String,
    /// Parameter name from the node specification.
    pub param: String,
    /// Keyframes, sorted by time when stored by the editor.
    #[serde(default)]
    pub keys: Vec<Keyframe>,
}

/// Project timeline. Stored in a `.glaze` file as the optional `animation` object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Animation {
    /// Length of the loop in seconds.
    #[serde(default = "default_duration")]
    pub duration: f32,
    /// Frames per second used for playback and export.
    #[serde(default = "default_fps")]
    pub fps: u32,
    /// When true, time wraps into `0..duration`; otherwise it clamps at the ends.
    #[serde(default = "default_looped")]
    pub looped: bool,
    /// Animated parameters.
    #[serde(default)]
    pub tracks: Vec<AnimationTrack>,
}

fn default_duration() -> f32 {
    DEFAULT_DURATION
}

fn default_fps() -> u32 {
    DEFAULT_FPS
}

fn default_looped() -> bool {
    true
}

impl Default for Animation {
    fn default() -> Self {
        Self {
            duration: DEFAULT_DURATION,
            fps: DEFAULT_FPS,
            looped: true,
            tracks: Vec::new(),
        }
    }
}

impl Animation {
    /// Number of whole frames in one loop (at least 1).
    pub fn frame_count(&self) -> usize {
        ((self.duration.max(0.0) * self.fps as f32).round() as usize).max(1)
    }

    /// Frame time for a zero-based frame index.
    pub fn frame_time(&self, frame: usize) -> f32 {
        let n = self.frame_count();
        if self.looped {
            (frame % n) as f32 / self.fps as f32
        } else if n <= 1 {
            0.0
        } else {
            frame.min(n - 1) as f32 / (n - 1) as f32 * self.duration
        }
    }

    /// Wrap or clamp an arbitrary time into the animation range.
    pub fn normalize_time(&self, time: f32) -> f32 {
        let duration = self.duration.max(0.001);
        if self.looped {
            time.rem_euclid(duration)
        } else {
            time.clamp(0.0, duration)
        }
    }

    /// Find a track by node id and parameter name.
    pub fn track(&self, node: &str, param: &str) -> Option<&AnimationTrack> {
        self.tracks
            .iter()
            .find(|t| t.node == node && t.param == param)
    }

    /// Find or create a track for a node parameter.
    pub fn track_mut(&mut self, node: &str, param: &str) -> &mut AnimationTrack {
        if let Some(idx) = self
            .tracks
            .iter()
            .position(|t| t.node == node && t.param == param)
        {
            return &mut self.tracks[idx];
        }
        self.tracks.push(AnimationTrack {
            node: node.to_string(),
            param: param.to_string(),
            keys: Vec::new(),
        });
        self.tracks.last_mut().expect("track was just pushed")
    }

    /// Drop tracks with no keys.
    pub fn prune_empty_tracks(&mut self) {
        self.tracks.retain(|t| !t.keys.is_empty());
    }

    /// Validation issues for this animation against a project graph.
    pub fn validate(&self, project: &Project) -> Vec<GlazeError> {
        let mut errors = Vec::new();
        if !(0.05..=600.0).contains(&self.duration) || !self.duration.is_finite() {
            errors.push(
                GlazeError::validation(format!(
                    "animation duration {} is outside the allowed range 0.05..=600 seconds",
                    self.duration
                ))
                .with_subject("animation"),
            );
        }
        if !(MIN_FPS..=MAX_FPS).contains(&self.fps) {
            errors.push(
                GlazeError::validation(format!(
                    "animation fps {} is outside the allowed range {MIN_FPS}..={MAX_FPS}",
                    self.fps
                ))
                .with_subject("animation"),
            );
        }
        let mut seen: BTreeSet<(&str, &str)> = BTreeSet::new();
        for track in &self.tracks {
            let subject = format!("animation track '{}' / '{}'", track.node, track.param);
            let Some(node) = project.node(&track.node) else {
                errors.push(
                    GlazeError::validation(format!(
                        "animation track references unknown node '{}'",
                        track.node
                    ))
                    .with_subject(subject),
                );
                continue;
            };
            let Some(spec) = node_spec(&node.node_type) else {
                continue;
            };
            if !spec.params.iter().any(|p| p.name == track.param) {
                errors.push(
                    GlazeError::validation(format!(
                        "animation track references unknown parameter '{}' on node type '{}'",
                        track.param, node.node_type
                    ))
                    .with_subject(subject),
                );
                continue;
            }
            let param = spec
                .params
                .iter()
                .find(|p| p.name == track.param)
                .expect("parameter was just found");
            if !seen.insert((track.node.as_str(), track.param.as_str())) {
                errors.push(
                    GlazeError::validation("duplicate animation track for this node parameter")
                        .with_subject(subject.clone()),
                );
            }
            if track.keys.is_empty() {
                errors.push(
                    GlazeError::validation("animation track has no keyframes")
                        .with_subject(subject.clone()),
                );
            }
            let mut times: Vec<f32> = Vec::new();
            for (i, key) in track.keys.iter().enumerate() {
                if !key.time.is_finite() || key.time < 0.0 || key.time > self.duration + 1e-4 {
                    errors.push(
                        GlazeError::validation(format!(
                            "keyframe {} time {} is outside 0..={}",
                            i + 1,
                            key.time,
                            self.duration
                        ))
                        .with_subject(subject.clone()),
                    );
                }
                if !INTERPOLATIONS.contains(&key.interpolation.as_str()) {
                    errors.push(
                        GlazeError::validation(format!(
                            "keyframe {} interpolation '{}' must be linear, ease or hold",
                            i + 1,
                            key.interpolation
                        ))
                        .with_subject(subject.clone()),
                    );
                }
                if !numeric_json(&key.value) {
                    errors.push(
                        GlazeError::validation(format!(
                            "keyframe {} value must be a number or an array of numbers",
                            i + 1
                        ))
                        .with_subject(subject.clone()),
                    );
                }
                if times.iter().any(|t| (*t - key.time).abs() < 1e-5) {
                    errors.push(
                        GlazeError::validation(format!(
                            "keyframe {} repeats time {:.3}",
                            i + 1,
                            key.time
                        ))
                        .with_subject(subject.clone()),
                    );
                }
                times.push(key.time);
            }
            // The track type must match the parameter type.
            let bool_or_enum = matches!(
                param.kind,
                crate::nodes::ParamKind::Bool { .. }
                    | crate::nodes::ParamKind::Enum { .. }
                    | crate::nodes::ParamKind::Text { .. }
            );
            if bool_or_enum {
                // hold keys are allowed for discrete parameters
                if track
                    .keys
                    .iter()
                    .any(|k| k.interpolation != "hold" && track.keys.len() > 1)
                {
                    errors.push(
                        GlazeError::validation(
                            "discrete parameters (bool, enum, text) need hold interpolation",
                        )
                        .with_subject(subject.clone()),
                    );
                }
                if matches!(param.kind, crate::nodes::ParamKind::Bool { .. })
                    && track.keys.iter().any(|k| !k.value.is_boolean())
                {
                    errors.push(
                        GlazeError::validation("bool parameter keyframes need true or false")
                            .with_subject(subject.clone()),
                    );
                }
                if matches!(
                    param.kind,
                    crate::nodes::ParamKind::Enum { .. } | crate::nodes::ParamKind::Text { .. }
                ) && track.keys.iter().any(|k| !k.value.is_string())
                {
                    errors.push(
                        GlazeError::validation("enum/text parameter keyframes need a string")
                            .with_subject(subject.clone()),
                    );
                }
            }
        }
        errors
    }

    /// Insert or replace a keyframe at `time` (within 1 ms) on a track.
    pub fn set_key(
        &mut self,
        node: &str,
        param: &str,
        time: f32,
        value: Json,
        interpolation: &str,
    ) -> Result<()> {
        if !INTERPOLATIONS.contains(&interpolation) {
            return Err(GlazeError::usage(format!(
                "interpolation must be one of {}",
                INTERPOLATIONS.join(", ")
            )));
        }
        let track = self.track_mut(node, param);
        if let Some(existing) = track.keys.iter_mut().find(|k| (k.time - time).abs() < 1e-3) {
            existing.value = value;
            existing.interpolation = interpolation.to_string();
        } else {
            track.keys.push(Keyframe {
                time,
                value,
                interpolation: interpolation.to_string(),
            });
        }
        track.keys.sort_by(|a, b| {
            a.time
                .partial_cmp(&b.time)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        Ok(())
    }

    /// Remove the keyframe nearest to `time` (within 1 ms) from a track.
    pub fn remove_key(&mut self, node: &str, param: &str, time: f32) -> bool {
        let removed = if let Some(track) = self
            .tracks
            .iter_mut()
            .find(|t| t.node == node && t.param == param)
        {
            let before = track.keys.len();
            track.keys.retain(|k| (k.time - time).abs() >= 1e-3);
            track.keys.len() != before
        } else {
            false
        };
        self.prune_empty_tracks();
        removed
    }
}

fn numeric_json(value: &Json) -> bool {
    match value {
        Json::Number(n) => n.as_f64().is_some(),
        Json::Array(items) => !items.is_empty() && items.iter().all(numeric_json),
        _ => false,
    }
}

fn value_at(key: &Keyframe) -> Json {
    key.value.clone()
}

fn lerp_json(a: &Json, b: &Json, t: f32) -> Json {
    match (a, b) {
        (Json::Number(x), Json::Number(y)) => {
            let x = x.as_f64().unwrap_or(0.0);
            let y = y.as_f64().unwrap_or(0.0);
            let v = x + (y - x) * t as f64;
            serde_json::Number::from_f64(v)
                .map(Json::Number)
                .unwrap_or_else(|| a.clone())
        }
        (Json::Array(xs), Json::Array(ys)) if xs.len() == ys.len() => {
            Json::Array(xs.iter().zip(ys).map(|(x, y)| lerp_json(x, y, t)).collect())
        }
        _ => {
            if t >= 1.0 {
                b.clone()
            } else {
                a.clone()
            }
        }
    }
}

/// Sample one track at a normalized time (already in `0..=duration`).
pub fn sample_track(track: &AnimationTrack, time: f32) -> Option<Json> {
    if track.keys.is_empty() {
        return None;
    }
    let mut keys: Vec<&Keyframe> = track.keys.iter().collect();
    keys.sort_by(|a, b| {
        a.time
            .partial_cmp(&b.time)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    if time <= keys[0].time {
        return Some(value_at(keys[0]));
    }
    let last = *keys.last().expect("keys is not empty");
    if time >= last.time {
        return Some(value_at(last));
    }
    let mut seg = 0usize;
    for i in 0..keys.len() - 1 {
        if time >= keys[i].time && time <= keys[i + 1].time {
            seg = i;
            break;
        }
    }
    let a = keys[seg];
    let b = keys[seg + 1];
    let span = (b.time - a.time).max(1e-6);
    let mut t = ((time - a.time) / span).clamp(0.0, 1.0);
    match a.interpolation.as_str() {
        "hold" => Some(value_at(a)),
        "ease" => {
            t = t * t * (3.0 - 2.0 * t);
            Some(lerp_json(&a.value, &b.value, t))
        }
        _ => Some(lerp_json(&a.value, &b.value, t)),
    }
}

/// Return a clone of `project` with every animated parameter set to its value at
/// `time` seconds. If the project has no animation, the clone is unchanged.
pub fn apply_animation(project: &Project, time: f32) -> Project {
    let mut out = project.clone();
    let Some(anim) = project.animation.as_ref() else {
        return out;
    };
    let t = anim.normalize_time(time);
    for track in &anim.tracks {
        if let Some(value) = sample_track(track, t) {
            if let Some(node) = out.nodes.iter_mut().find(|n| n.id == track.node) {
                set_node_param(node, &track.param, value);
            }
        }
    }
    out
}

fn set_node_param(node: &mut Node, param: &str, value: Json) {
    // Keep integer parameters integral when a sampled value is close to an integer.
    if let Some(spec) = node_spec(&node.node_type) {
        if let Some(p) = spec.params.iter().find(|p| p.name == param) {
            if matches!(p.kind, crate::nodes::ParamKind::Int { .. }) {
                if let Some(f) = value.as_f64() {
                    node.params
                        .insert(param.to_string(), Json::from(f.round() as i64));
                    return;
                }
            }
        }
    }
    node.params.insert(param.to_string(), value);
}

/// Evaluate a project at one animation time (evaluation wrapper).
pub fn evaluate_animated(
    project: &Project,
    time: f32,
    resolution: Option<usize>,
) -> Result<crate::eval::Evaluation> {
    let animated = apply_animation(project, time);
    crate::eval::evaluate_auto(&animated, resolution)
}

/// Convenience: current parameter value at a time (used by the editor timeline).
pub fn animated_value(project: &Project, time: f32, node: &str, param: &str) -> Option<Json> {
    if let Some(anim) = project.animation.as_ref() {
        let t = anim.normalize_time(time);
        if let Some(track) = anim.track(node, param) {
            if let Some(v) = sample_track(track, t) {
                return Some(v);
            }
        }
    }
    project
        .node(node)
        .and_then(|n| n.params.get(param).cloned())
        .or_else(|| {
            project.node(node).and_then(|n| {
                node_spec(&n.node_type).and_then(|spec| {
                    spec.params
                        .iter()
                        .find(|p| p.name == param)
                        .map(|p| p.kind.default_json())
                })
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::Node;
    use serde_json::json;

    fn test_project() -> Project {
        let mut p = Project::empty("anim");
        p.resolution = 64;
        let mut n = Node::new("noise", "perlin");
        n.params.insert("scale".into(), json!(4.0));
        p.add_node(n);
        for (id, ty) in [
            ("height", "pbr_height"),
            ("base", "pbr_base_color"),
            ("rough", "pbr_roughness"),
            ("metal", "pbr_metallic"),
            ("ao", "pbr_ao"),
        ] {
            p.add_node(Node::new(id, ty));
            p.connect("noise", "out", id, "in");
        }
        p
    }

    #[test]
    fn sample_linear_ease_hold_and_loop() {
        let mut anim = Animation {
            duration: 2.0,
            fps: 10,
            looped: true,
            tracks: vec![],
        };
        anim.set_key("noise", "scale", 0.0, json!(0.0), "linear")
            .unwrap();
        anim.set_key("noise", "scale", 1.0, json!(10.0), "ease")
            .unwrap();
        anim.set_key("noise", "scale", 2.0, json!(20.0), "hold")
            .unwrap();
        let tr = anim.track("noise", "scale").unwrap();
        assert_eq!(sample_track(tr, 0.5), Some(json!(5.0)));
        assert_eq!(sample_track(tr, 1.5), Some(json!(15.0)));
        assert_eq!(sample_track(tr, 2.0), Some(json!(20.0)));
        assert_eq!(anim.normalize_time(2.5), 0.5);
        assert_eq!(anim.frame_count(), 20);
    }

    #[test]
    fn applying_animation_updates_project_and_evaluates() {
        let mut p = test_project();
        let mut anim = Animation {
            duration: 1.0,
            looped: false,
            ..Animation::default()
        };
        anim.set_key("noise", "scale", 0.0, json!(2.0), "linear")
            .unwrap();
        anim.set_key("noise", "scale", 1.0, json!(12.0), "linear")
            .unwrap();
        p.animation = Some(anim);
        let mid = apply_animation(&p, 0.5);
        assert_eq!(
            mid.node("noise")
                .unwrap()
                .params
                .get("scale")
                .and_then(|v| v.as_f64()),
            Some(7.0)
        );
        let end = apply_animation(&p, 2.0);
        assert_eq!(
            end.node("noise")
                .unwrap()
                .params
                .get("scale")
                .and_then(|v| v.as_f64()),
            Some(12.0)
        );
        let ev = evaluate_animated(&p, 0.5, Some(64)).unwrap();
        assert_eq!(ev.material.height.width, 64);
    }

    #[test]
    fn validation_rejects_bad_tracks() {
        let mut p = test_project();
        let anim = Animation {
            duration: 0.0,
            fps: 0,
            looped: true,
            tracks: vec![AnimationTrack {
                node: "missing".into(),
                param: "scale".into(),
                keys: vec![],
            }],
        };
        let issues = anim.validate(&p);
        assert!(issues.len() >= 3);
        p.animation = Some(Animation::default());
        assert!(p.animation.as_ref().unwrap().validate(&p).is_empty());
    }
}
