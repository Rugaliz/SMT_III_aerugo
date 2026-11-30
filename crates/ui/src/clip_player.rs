//! Simple animations: clips that an object plays by name, without states.

use anyhow::{Context, Result};
use serde_json::Value;

use crate::anim::{ColorChannel, Property};
use crate::tree::{NodeId, UiTree};

/// A key: time, value, slope in, slope out.
type Key = [f32; 4];

#[derive(Clone, Debug, PartialEq)]
struct Track {
    /// Path of the animated object below the one playing.
    path: String,
    property: Property,
    keys: Vec<Key>,
}

/// A clip.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SimpleClip {
    pub name: String,
    pub length: f32,
    tracks: Vec<Track>,
}

/// An object's clips and what it is playing: the clip and the time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClipPlayer {
    pub clips: Vec<SimpleClip>,
    playing: Option<(usize, f32)>,
}

fn keys(curve: &Value, value: impl Fn(&Value) -> Option<f64>) -> Result<Vec<Key>> {
    let mut out = Vec::new();
    for k in curve["m_Curve"].as_array().context("curve keys")? {
        let n = |v: &Value| value(v).map_or(0.0, |x| x as f32);
        let time = k["time"].as_f64().context("key time")? as f32;
        out.push([time, n(&k["value"]), n(&k["inSlope"]), n(&k["outSlope"])]);
    }
    Ok(out)
}

impl SimpleClip {
    pub fn load(v: &Value) -> Result<Self> {
        let mut clip = Self { name: v["m_Name"].as_str().unwrap_or("").to_string(), ..Self::default() };
        let path = |c: &Value| c["path"].as_str().unwrap_or("").to_string();
        for c in v["m_FloatCurves"].as_array().into_iter().flatten() {
            let property = match c["attribute"].as_str().unwrap_or("") {
                "m_Color.r" => Property::ImageColor(ColorChannel::R),
                "m_Color.g" => Property::ImageColor(ColorChannel::G),
                "m_Color.b" => Property::ImageColor(ColorChannel::B),
                "m_Color.a" => Property::ImageColor(ColorChannel::A),
                "m_AnchoredPosition.x" => Property::AnchoredX,
                "m_AnchoredPosition.y" => Property::AnchoredY,
                other => {
                    log::debug!("clip {}: {other} is not animated", clip.name);
                    continue;
                }
            };
            let keys = keys(&c["curve"], Value::as_f64)?;
            clip.tracks.push(Track { path: path(c), property, keys });
        }
        for c in v["m_ScaleCurves"].as_array().into_iter().flatten() {
            for (axis, name) in ["x", "y", "z"].into_iter().enumerate() {
                let keys = keys(&c["curve"], |v| v[name].as_f64())?;
                clip.tracks.push(Track { path: path(c), property: Property::Scale(axis as u8), keys });
            }
        }
        clip.length = clip.tracks.iter().filter_map(|t| t.keys.last()).fold(0.0, |m: f32, k| m.max(k[0]));
        Ok(clip)
    }
}

/// The value at `t`: cubic between keys, constant outside them.
fn sample(keys: &[Key], t: f32) -> Option<f32> {
    let i = keys.partition_point(|k| k[0] <= t);
    let Some(a) = i.checked_sub(1).and_then(|i| keys.get(i)) else { return keys.first().map(|k| k[1]) };
    let Some(b) = keys.get(i) else { return Some(a[1]) };
    let dt = b[0] - a[0];
    if !a[3].is_finite() || !b[2].is_finite() {
        return Some(a[1]);
    }
    let s = (t - a[0]) / dt;
    let (s2, s3) = (s * s, s * s * s);
    Some(
        (2.0 * s3 - 3.0 * s2 + 1.0) * a[1]
            + (s3 - 2.0 * s2 + s) * dt * a[3]
            + (3.0 * s2 - 2.0 * s3) * b[1]
            + (s3 - s2) * dt * b[2],
    )
}

impl UiTree {
    /// Play a node's clip named `name` from its start, once.
    pub fn play_clip(&mut self, id: NodeId, name: &str) {
        let Some(p) = &mut self.node_mut(id).clips else { return };
        match p.clips.iter().position(|c| c.name == name) {
            Some(i) => p.playing = Some((i, 0.0)),
            None => log::warn!("no clip {name}"),
        }
    }

    pub fn clip_playing(&self, id: NodeId) -> bool {
        self.node(id).clips.as_ref().is_some_and(|p| p.playing.is_some())
    }

    /// Advance the clips playing on active nodes by `dt` seconds.
    pub fn advance_clips(&mut self, dt: f32) {
        for id in self.nodes_with_clips() {
            if !self.active_in_hierarchy(id) {
                continue;
            }
            let Some(p) = &mut self.node_mut(id).clips else { continue };
            let Some((i, t)) = p.playing else { continue };
            let clip = p.clips[i].clone();
            let t = t + dt;
            p.playing = (t < clip.length).then_some((i, t));
            for track in &clip.tracks {
                let target = if track.path.is_empty() { Some(id) } else { self.find(id, &track.path) };
                if let (Some(target), Some(v)) = (target, sample(&track.keys, t)) {
                    self.set_property(target, track.property, v);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_are_cubic_between_keys() {
        let k = [[0.0, 0.0, 0.0, 0.0], [1.0, 1.0, 0.0, 0.0]];
        assert_eq!(sample(&k, -1.0), Some(0.0));
        assert_eq!(sample(&k, 0.5), Some(0.5));
        assert_eq!(sample(&k, 2.0), Some(1.0));
        assert_eq!(sample(&[], 0.0), None);
    }
}
