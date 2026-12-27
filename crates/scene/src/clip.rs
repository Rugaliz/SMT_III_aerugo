//! Animation clips of 3D objects: curves over object transforms and blend shape weights.
//!
//! A clip stores curves in three groups, in binding order: streamed (piecewise cubic segments), dense (sampled
//! frames) and constant. Each binding names an object by the CRC-32 of its path below the animator and one of
//! its properties.

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;

/// Class ids of the animated components.
const CLASS_OBJECT: u64 = 1;
const CLASS_TRANSFORM: u64 = 4;
const CLASS_SKINNED_MESH: u64 = 137;
const CLASS_RENDERER: u64 = 23;
/// A renderer's attribute: what kind of value it is above the hash of its name, and the kind of plain numbers.
pub const MATERIAL_KIND_BITS: u32 = 28;
const MATERIAL_FLOAT: u64 = 8;
/// Attribute numbers of a transform's parts.
const ATTRIBUTE_POSITION: u64 = 1;
const ATTRIBUTE_ROTATION: u64 = 2;
const ATTRIBUTE_SCALE: u64 = 3;
const ATTRIBUTE_EULER: u64 = 4;

/// CRC-32 (IEEE), as used for the binding hashes.
pub fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
        }
    }
    !c
}

/// An animated property (its first curve; the others follow).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Property {
    Position,
    Rotation,
    /// Angles about the axes, with the order they apply in.
    Euler(u8),
    Scale,
    /// Whether the object is active.
    Active,
    /// Weight of the blend shape whose name hashes to this.
    BlendShape(u32),
    /// A number of the object's materials, by the hash of its name (its low 28 bits).
    MaterialFloat(u32),
    /// Something else: one curve that is not applied.
    Other,
}

impl Property {
    /// The same part of the object.
    pub fn same(self, other: Self) -> bool {
        let rotation = |p| matches!(p, Self::Rotation | Self::Euler(_));
        self == other || rotation(self) && rotation(other)
    }

    fn curves(self) -> usize {
        match self {
            Property::Position | Property::Scale | Property::Euler(_) => 3,
            Property::Rotation => 4,
            Property::BlendShape(_) | Property::MaterialFloat(_) | Property::Active | Property::Other => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding {
    /// Hash of the object's path below the animator.
    pub path: u32,
    pub property: Property,
    /// Index of the first curve.
    pub curve: usize,
}

/// A cubic segment starting at `time`: `((a·dt + b)·dt + c)·dt + d`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Key {
    time: f32,
    coeff: [f32; 4],
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Dense {
    curves: usize,
    frames: usize,
    rate: f32,
    begin: f32,
    samples: Vec<f32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clip {
    pub name: String,
    pub start: f32,
    pub stop: f32,
    pub looping: bool,
    pub bindings: Vec<Binding>,
    streamed: Vec<Vec<Key>>,
    dense: Dense,
    constants: Vec<f32>,
}

fn float(v: &Value) -> Result<f32> {
    v.as_f64().map(|f| f as f32).context("expected a number")
}

/// A curve's slope (infinite ones, of steps, have no number).
fn slope(v: &Value) -> f32 {
    v.as_f64().map_or(f32::INFINITY, |f| f as f32)
}

fn floats(v: &Value) -> Result<Vec<f32>> {
    v.as_array().context("expected an array")?.iter().map(float).collect()
}

impl Clip {
    /// A clip that moves nothing.
    #[cfg(test)]
    pub fn still(name: &str, stop: f32) -> Self {
        Self { name: name.into(), stop, ..Self::default() }
    }

    /// Load an `AnimationClip` object value.
    pub fn load(v: &Value) -> Result<Self> {
        let mc = &v["m_MuscleClip"];
        let clip = &mc["m_Clip"]["data"];
        let sc = &clip["m_StreamedClip"];
        let streamed_count = sc["curveCount"].as_u64().context("streamed curve count")? as usize;
        let words: Vec<u32> = sc["data"]
            .as_array()
            .context("streamed data")?
            .iter()
            .map(|w| w.as_u64().map(|x| x as u32).context("word"))
            .collect::<Result<_>>()?;
        let mut streamed = vec![Vec::new(); streamed_count];
        let mut i = 0;
        while i < words.len() {
            ensure!(i + 2 <= words.len(), "truncated streamed frame");
            let time = f32::from_bits(words[i]);
            let n = words[i + 1] as usize;
            i += 2;
            for _ in 0..n {
                ensure!(i + 5 <= words.len(), "truncated streamed key");
                let curve = words[i] as usize;
                ensure!(curve < streamed_count, "streamed key for curve {curve}");
                let coeff = [words[i + 1], words[i + 2], words[i + 3], words[i + 4]].map(f32::from_bits);
                streamed[curve].push(Key { time, coeff });
                i += 5;
            }
        }
        let dc = &clip["m_DenseClip"];
        let dense = Dense {
            curves: dc["m_CurveCount"].as_u64().context("dense curve count")? as usize,
            frames: dc["m_FrameCount"].as_u64().unwrap_or(0) as usize,
            rate: float(&dc["m_SampleRate"]).unwrap_or(0.0),
            begin: float(&dc["m_BeginTime"]).unwrap_or(0.0),
            samples: floats(&dc["m_SampleArray"]).unwrap_or_default(),
        };
        ensure!(dense.samples.len() >= dense.curves * dense.frames, "truncated dense curves");
        let constants = floats(&clip["m_ConstantClip"]["data"])?;
        let mut bindings = Vec::new();
        let mut curve = 0;
        for b in v["m_ClipBindingConstant"]["genericBindings"].as_array().context("bindings")? {
            let attr = b["attribute"].as_u64().context("attribute")?;
            let path = b["path"].as_u64().context("path")? as u32;
            if b["isPPtrCurve"].as_u64() != Some(0) {
                bail!("object reference curves are not supported");
            }
            let property = match (b["typeID"].as_u64().context("binding class")?, attr) {
                (CLASS_TRANSFORM, ATTRIBUTE_POSITION) => Property::Position,
                (CLASS_TRANSFORM, ATTRIBUTE_ROTATION) => Property::Rotation,
                (CLASS_TRANSFORM, ATTRIBUTE_SCALE) => Property::Scale,
                (CLASS_TRANSFORM, ATTRIBUTE_EULER) => {
                    Property::Euler(b["customType"].as_u64().unwrap_or(0) as u8)
                }
                (CLASS_OBJECT, _) => Property::Active,
                (CLASS_TRANSFORM, a) => bail!("transform attribute {a} is not supported"),
                (CLASS_RENDERER, a) if a >> MATERIAL_KIND_BITS == MATERIAL_FLOAT => {
                    Property::MaterialFloat(a as u32 & ((1 << MATERIAL_KIND_BITS) - 1))
                }
                (CLASS_SKINNED_MESH, a) => Property::BlendShape(a as u32),
                _ => Property::Other,
            };
            bindings.push(Binding { path, property, curve });
            curve += property.curves();
        }
        let total = streamed_count + dense.curves + constants.len();
        ensure!(curve == total, "{curve} bound curves of {total}");
        Ok(Self {
            name: v["m_Name"].as_str().unwrap_or("").to_string(),
            start: float(&mc["m_StartTime"])?,
            stop: float(&mc["m_StopTime"])?,
            looping: mc["m_LoopTime"].as_bool().unwrap_or(false),
            bindings,
            streamed,
            dense,
            constants,
        })
    }

    pub fn length(&self) -> f32 {
        (self.stop - self.start).max(0.0)
    }

    /// Clip time after `elapsed` seconds of play.
    pub fn time_at(&self, elapsed: f32) -> f32 {
        let len = self.length();
        if len <= 0.0 {
            self.start
        } else if self.looping {
            self.start + elapsed.rem_euclid(len)
        } else {
            self.start + elapsed.clamp(0.0, len)
        }
    }

    /// Value of curve `i` at clip time `t`.
    pub fn curve(&self, i: usize, t: f32) -> f32 {
        if let Some(keys) = self.streamed.get(i) {
            let at = keys.partition_point(|k| k.time <= t);
            let Some(k) = at.checked_sub(1).and_then(|i| keys.get(i)).or(keys.first()) else {
                return 0.0;
            };
            let dt = t - k.time;
            let [a, b, c, d] = k.coeff;
            return ((a * dt + b) * dt + c) * dt + d;
        }
        let i = i - self.streamed.len();
        let d = &self.dense;
        if i < d.curves {
            if d.frames == 0 {
                return 0.0;
            }
            let f = ((t - d.begin) * d.rate).clamp(0.0, (d.frames - 1) as f32);
            let f0 = f.floor() as usize;
            let f1 = (f0 + 1).min(d.frames - 1);
            let (a, b) = (d.samples[f0 * d.curves + i], d.samples[f1 * d.curves + i]);
            return a + (b - a) * (f - f0 as f32);
        }
        self.constants.get(i - d.curves).copied().unwrap_or(0.0)
    }
}

/// A keyframed float curve (cubic Hermite between keys), looping over its length.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FloatCurve {
    /// (time, value, slope in, slope out).
    keys: Vec<[f32; 4]>,
}

impl FloatCurve {
    pub fn load(curve: &Value) -> Result<Self> {
        let mut keys = Vec::new();
        for k in curve["m_Curve"].as_array().context("curve keys")? {
            keys.push([float(&k["time"])?, float(&k["value"])?, slope(&k["inSlope"]), slope(&k["outSlope"])]);
        }
        Ok(Self { keys })
    }

    pub fn at(&self, elapsed: f32) -> Option<f32> {
        let (first, last) = (self.keys.first()?, self.keys.last()?);
        let len = last[0] - first[0];
        let t = if len > 0.0 { first[0] + elapsed.rem_euclid(len) } else { first[0] };
        self.between(t)
    }

    /// The value at `t`, held at the ends rather than looping.
    pub fn clamped(&self, t: f32) -> Option<f32> {
        let (first, last) = (self.keys.first()?, self.keys.last()?);
        self.between(t.clamp(first[0], last[0]))
    }

    fn between(&self, t: f32) -> Option<f32> {
        let i = self.keys.partition_point(|k| k[0] <= t).saturating_sub(1);
        let a = &self.keys[i];
        let Some(b) = self.keys.get(i + 1) else { return Some(a[1]) };
        if a[3].is_infinite() || b[2].is_infinite() {
            return Some(a[1]);
        }
        let dt = b[0] - a[0];
        let s = (t - a[0]) / dt;
        let (s2, s3) = (s * s, s * s * s);
        Some(
            (2.0 * s3 - 3.0 * s2 + 1.0) * a[1]
                + (s3 - 2.0 * s2 + s) * dt * a[3]
                + (3.0 * s2 - 2.0 * s3) * b[1]
                + (s3 - s2) * dt * b[2],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip() -> Clip {
        Clip {
            name: String::new(),
            start: 0.0,
            stop: 2.0,
            looping: true,
            bindings: vec![],
            streamed: vec![vec![
                Key { time: f32::MIN, coeff: [0.0, 0.0, 0.0, 1.0] },
                Key { time: 1.0, coeff: [0.0, 0.0, 2.0, 5.0] },
            ]],
            dense: Dense { curves: 1, frames: 3, rate: 1.0, begin: 0.0, samples: vec![0.0, 10.0, 30.0] },
            constants: vec![7.0],
        }
    }

    #[test]
    fn curves_come_in_three_groups() {
        let c = clip();
        assert_eq!(c.curve(0, 0.5), 1.0);
        assert_eq!(c.curve(0, 1.5), 6.0);
        assert_eq!(c.curve(1, 1.5), 20.0);
        assert_eq!(c.curve(2, 0.0), 7.0);
    }

    #[test]
    fn looping_clips_wrap_and_others_hold() {
        let mut c = clip();
        assert_eq!(c.time_at(2.5), 0.5);
        c.looping = false;
        assert_eq!(c.time_at(2.5), 2.0);
    }

    #[test]
    fn float_curves_loop() {
        let c =
            FloatCurve { keys: vec![[0.0, 80.0, 0.0, 0.0], [1.0, 50.0, 0.0, 0.0], [2.0, 80.0, 0.0, 0.0]] };
        assert_eq!(c.at(0.0), Some(80.0));
        assert_eq!(c.at(0.5), Some(65.0));
        assert_eq!(c.at(3.0), Some(50.0));
    }
}
