//! Particle systems as the engine runs them, for the modules the game's prefabs use: a sphere emitter at a steady
//! rate, start values (constants or random between two), colour and size over lifetime, a speed limit and drifting
//! noise, simulated in the system's own space and drawn as camera-facing quads. Where the engine's exact sampling and
//! noise field are not known, the port uses its own (random sampling, the noise field below), as the engine picks a
//! new random seed each time anyway.

use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;

use crate::clip::FloatCurve;
use crate::generated::perlin;

/// Value modes: a constant, a curve, two curves, random between two constants.
const CONSTANT: u64 = 0;
const CURVE: u64 = 1;
const TWO_CONSTANTS: u64 = 3;
/// Gradient blending: blend between keys.
const GRADIENT_BLEND: u64 = 0;
/// Shapes: a sphere.
const SPHERE: u64 = 0;
/// Simulation in the system's own space; sizes from its own scale only.
const LOCAL_SPACE: u64 = 0;
const LOCAL_SCALING: u64 = 1;
/// Renderer: billboards facing the view.
const BILLBOARD: u64 = 0;
const FACE_VIEW: u64 = 0;
/// Modules a supported system leaves off.
const OTHER_MODULES: [&str; 15] = [
    "CollisionModule",
    "ColorBySpeedModule",
    "CustomDataModule",
    "ExternalForcesModule",
    "ForceModule",
    "InheritVelocityModule",
    "LightsModule",
    "RotationBySpeedModule",
    "RotationModule",
    "SizeBySpeedModule",
    "SubModule",
    "TrailModule",
    "TriggerModule",
    "UVModule",
    "VelocityModule",
];
/// Port design: the noise field's planes are this far apart, so its three directions differ.
const NOISE_PLANES: [f32; 3] = [0.0, 31.7, 67.3];

/// A value given as a constant or as random between two constants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub low: f32,
    pub high: f32,
}

impl Range {
    fn load(v: &Value) -> Result<Self> {
        let scalar = num(v, "scalar")?;
        match v["minMaxState"].as_u64() {
            Some(CONSTANT) => Ok(Self { low: scalar, high: scalar }),
            Some(TWO_CONSTANTS) => Ok(Self { low: num(v, "minScalar")?, high: scalar }),
            m => bail!("value mode {m:?}"),
        }
    }

    fn constant(v: &Value) -> Result<f32> {
        let r = Self::load(v)?;
        ensure!(r.low == r.high, "a random value where a constant is supported");
        Ok(r.low)
    }

    fn pick(&self, rng: &mut Rng) -> f32 {
        self.low + (self.high - self.low) * rng.unit()
    }
}

/// Colour and alpha keys (time 0..1, value), blended between.
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    colors: Vec<(f32, [f32; 3])>,
    alphas: Vec<(f32, f32)>,
}

impl Gradient {
    fn load(g: &Value) -> Result<Self> {
        ensure!(g["m_Mode"].as_u64() == Some(GRADIENT_BLEND), "gradient mode {}", g["m_Mode"]);
        let count = |k: &str| g[k].as_u64().context("gradient key count").map(|n| n as usize);
        let time = |k: String| -> Result<f32> { Ok(g[&k].as_u64().context("key time")? as f32 / 65535.0) };
        let key = |i: usize| &g[format!("key{i}")];
        let colors = (0..count("m_NumColorKeys")?)
            .map(|i| {
                Ok((time(format!("ctime{i}"))?, [num(key(i), "r")?, num(key(i), "g")?, num(key(i), "b")?]))
            })
            .collect::<Result<_>>()?;
        let alphas = (0..count("m_NumAlphaKeys")?)
            .map(|i| Ok((time(format!("atime{i}"))?, num(key(i), "a")?)))
            .collect::<Result<_>>()?;
        Ok(Self { colors, alphas })
    }

    fn at(&self, t: f32) -> [f32; 4] {
        let c = blend(&self.colors, t, |a, b, k| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k));
        let a = blend(&self.alphas, t, |a, b, k| a + (b - a) * k);
        [c[0], c[1], c[2], a]
    }
}

/// The value of keyed values at `t`: held before the first and after the last key.
fn blend<T: Copy>(keys: &[(f32, T)], t: f32, mix: impl Fn(T, T, f32) -> T) -> T {
    let i = keys.partition_point(|k| k.0 <= t);
    match (i.checked_sub(1).and_then(|j| keys.get(j)), keys.get(i)) {
        (Some(a), Some(b)) if b.0 > a.0 => mix(a.1, b.1, (t - a.0) / (b.0 - a.0)),
        (Some(a), _) => a.1,
        (None, Some(b)) => b.1,
        (None, None) => unreachable!("gradients have keys"),
    }
}

/// The noise that drifts particles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Noise {
    strength: f32,
    frequency: f32,
    scroll: f32,
    octaves: u32,
    octave_strength: f32,
    octave_frequency: f32,
}

/// What a particle system does.
#[derive(Clone, Debug, PartialEq)]
pub struct ParticleSystem {
    length: f32,
    looping: bool,
    lifetime: f32,
    speed: Range,
    size: Range,
    rotation: Range,
    start_color: [f32; 4],
    rate: f32,
    max: usize,
    radius: f32,
    /// Where particles start between the sphere's surface (0) and its centre (1).
    thickness: f32,
    color: Option<Gradient>,
    /// The size curve over lifetime and its multiplier.
    size_curve: Option<(FloatCurve, f32)>,
    noise: Option<Noise>,
    /// Speed limit and how much of the excess goes each step.
    limit: Option<(f32, f32)>,
    /// The renderer: its material slot and the largest size as a share of the view's height.
    pub material: usize,
    pub max_size: f32,
}

fn num(v: &Value, k: &str) -> Result<f32> {
    v[k].as_f64().map(|f| f as f32).with_context(|| format!("field {k}"))
}

fn on(v: &Value) -> bool {
    v.as_bool().unwrap_or(false) || v.as_u64() == Some(1)
}

impl ParticleSystem {
    /// A system from its component and its renderer's; an error names what is not supported.
    pub fn load(ps: &Value, renderer: &Value) -> Result<Self> {
        for m in OTHER_MODULES {
            ensure!(!on(&ps[m]["enabled"]), "{m}");
        }
        ensure!(
            ps["moveWithTransform"].as_u64() == Some(LOCAL_SPACE),
            "simulation space {}",
            ps["moveWithTransform"]
        );
        ensure!(ps["scalingMode"].as_u64() == Some(LOCAL_SCALING), "scaling mode {}", ps["scalingMode"]);
        ensure!(num(ps, "simulationSpeed")? == 1.0, "simulation speed");
        ensure!(!on(&ps["prewarm"]) && on(&ps["playOnAwake"]), "prewarm or not playing on awake");
        let i = &ps["InitialModule"];
        ensure!(Range::constant(&i["gravityModifier"])? == 0.0, "gravity");
        ensure!(!on(&i["size3D"]), "3D size");
        for k in ["startRotationX", "startRotationY"] {
            let r = Range::load(&i[k])?;
            ensure!(r.low == 0.0 && r.high == 0.0, "{k}");
        }
        let c = &i["startColor"];
        ensure!(c["minMaxState"].as_u64() == Some(CONSTANT), "start colour mode");
        let mc = &c["maxColor"];
        let start_color = [num(mc, "r")?, num(mc, "g")?, num(mc, "b")?, num(mc, "a")?];
        let s = &ps["ShapeModule"];
        ensure!(on(&s["enabled"]) && s["type"].as_u64() == Some(SPHERE), "shape {}", s["type"]);
        for k in ["randomDirectionAmount", "sphericalDirectionAmount", "randomPositionAmount"] {
            ensure!(num(s, k)? == 0.0, "shape {k}");
        }
        ensure!(s["arc"]["mode"].as_u64() == Some(0) && num(&s["arc"], "value")? == 360.0, "shape arc");
        let e = &ps["EmissionModule"];
        ensure!(on(&e["enabled"]), "no emission");
        ensure!(e["m_BurstCount"].as_u64() == Some(0), "bursts");
        ensure!(Range::constant(&e["rateOverDistance"])? == 0.0, "emission over distance");
        let color = &ps["ColorModule"];
        let color = if on(&color["enabled"]) {
            let g = &color["gradient"];
            ensure!(g["minMaxState"].as_u64() == Some(CURVE), "colour mode");
            Some(Gradient::load(&g["maxGradient"])?)
        } else {
            None
        };
        let size = &ps["SizeModule"];
        let size_curve = if on(&size["enabled"]) {
            ensure!(!on(&size["separateAxes"]), "separate size axes");
            let c = &size["curve"];
            ensure!(c["minMaxState"].as_u64() == Some(CURVE), "size curve mode");
            Some((FloatCurve::load(&c["maxCurve"])?, num(c, "scalar")?))
        } else {
            None
        };
        let n = &ps["NoiseModule"];
        let noise = if on(&n["enabled"]) {
            ensure!(
                !on(&n["separateAxes"]) && !on(&n["damping"]) && !on(&n["remapEnabled"]),
                "noise options"
            );
            ensure!(Range::constant(&n["positionAmount"])? == 1.0, "noise position amount");
            for k in ["rotationAmount", "sizeAmount"] {
                ensure!(Range::constant(&n[k])? == 0.0, "noise {k}");
            }
            Some(Noise {
                strength: Range::constant(&n["strength"])?,
                frequency: num(n, "frequency")?,
                scroll: Range::constant(&n["scrollSpeed"])?,
                octaves: n["octaves"].as_u64().context("noise octaves")? as u32,
                octave_strength: num(n, "octaveMultiplier")?,
                octave_frequency: num(n, "octaveScale")?,
            })
        } else {
            None
        };
        let l = &ps["ClampVelocityModule"];
        let limit = if on(&l["enabled"]) {
            ensure!(!on(&l["separateAxis"]) && !on(&l["inWorldSpace"]), "speed limit options");
            ensure!(Range::constant(&l["drag"])? == 0.0, "drag");
            Some((Range::constant(&l["magnitude"])?, num(l, "dampen")?))
        } else {
            None
        };
        ensure!(
            renderer["m_RenderMode"].as_u64() == Some(BILLBOARD),
            "render mode {}",
            renderer["m_RenderMode"]
        );
        ensure!(renderer["m_RenderAlignment"].as_u64() == Some(FACE_VIEW), "render alignment");
        Ok(Self {
            length: num(ps, "lengthInSec")?,
            looping: on(&ps["looping"]),
            lifetime: Range::constant(&i["startLifetime"])?,
            speed: Range::load(&i["startSpeed"])?,
            size: Range::load(&i["startSize"])?,
            rotation: Range::load(&i["startRotation"])?,
            start_color,
            rate: Range::constant(&e["rateOverTime"])?,
            max: i["maxNumParticles"].as_u64().context("particle count")? as usize,
            radius: num(&s["radius"], "value")?,
            thickness: num(s, "radiusThickness")?,
            color,
            size_curve,
            noise,
            limit,
            material: 0,
            max_size: num(renderer, "m_MaxParticleSize")?,
        })
    }
}

/// Port design: a small random generator; each system's is seeded apart.
#[derive(Clone, Debug, PartialEq)]
struct Rng(u64);

static SEEDS: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);

impl Rng {
    fn new() -> Self {
        Self(SEEDS.fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed))
    }

    /// Uniform in 0..1.
    fn unit(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// A particle: where it is and goes (the system's space), its age, lifetime, start size and turn.
#[derive(Clone, Debug, PartialEq)]
pub struct Particle {
    pos: [f32; 3],
    velocity: [f32; 3],
    age: f32,
    lifetime: f32,
    size: f32,
    pub rotation: f32,
}

/// A running system.
#[derive(Clone, Debug, PartialEq)]
pub struct ParticleState {
    pub particles: Vec<Particle>,
    time: f32,
    owed: f32,
    rng: Rng,
}

impl Default for ParticleState {
    fn default() -> Self {
        Self { particles: Vec::new(), time: 0.0, owed: 0.0, rng: Rng::new() }
    }
}

/// A particle as drawn: place, size, turn and colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drawn {
    pub pos: [f32; 3],
    pub size: f32,
    pub rotation: f32,
    pub color: [f32; 4],
}

impl ParticleState {
    /// Run `dt` seconds of system `s`.
    pub fn step(&mut self, s: &ParticleSystem, dt: f32) {
        let t = self.time;
        self.time += dt;
        for p in &mut self.particles {
            p.age += dt;
        }
        self.particles.retain(|p| p.age < p.lifetime);
        for p in &mut self.particles {
            if let Some((limit, dampen)) = s.limit {
                let speed = p.velocity.iter().map(|v| v * v).sum::<f32>().sqrt();
                if speed > limit {
                    let k = (speed - (speed - limit) * dampen) / speed;
                    p.velocity = p.velocity.map(|v| v * k);
                }
            }
            let drift = s.noise.map_or([0.0; 3], |n| noise(&n, p.pos, t));
            for ((at, v), d) in p.pos.iter_mut().zip(p.velocity).zip(drift) {
                *at += (v + d) * dt;
            }
        }
        if s.looping || t < s.length {
            self.owed += s.rate * dt;
            while self.owed >= 1.0 {
                self.owed -= 1.0;
                if self.particles.len() < s.max {
                    let p = self.emit(s);
                    self.particles.push(p);
                }
            }
        }
    }

    fn emit(&mut self, s: &ParticleSystem) -> Particle {
        let r = &mut self.rng;
        // A direction uniform over the sphere.
        let z = r.unit() * 2.0 - 1.0;
        let a = r.unit() * std::f32::consts::TAU;
        let w = (1.0 - z * z).max(0.0).sqrt();
        let way = [w * a.cos(), w * a.sin(), z];
        let depth = s.radius * (1.0 - s.thickness * r.unit());
        let speed = s.speed.pick(r);
        Particle {
            pos: way.map(|v| v * depth),
            velocity: way.map(|v| v * speed),
            age: 0.0,
            lifetime: s.lifetime,
            size: s.size.pick(r),
            rotation: s.rotation.pick(r),
        }
    }

    /// The particles as drawn, oldest first.
    pub fn drawn<'a>(&'a self, s: &'a ParticleSystem) -> impl Iterator<Item = Drawn> + 'a {
        self.particles.iter().map(move |p| {
            let t = (p.age / p.lifetime).clamp(0.0, 1.0);
            let grow = s.size_curve.as_ref().map_or(1.0, |(c, k)| c.clamped(t).unwrap_or(1.0) * k);
            let over = s.color.as_ref().map_or([1.0; 4], |g| g.at(t));
            Drawn {
                pos: p.pos,
                size: p.size * grow,
                rotation: p.rotation,
                color: std::array::from_fn(|i| s.start_color[i] * over[i]),
            }
        })
    }
}

/// Port design: the drift at `pos` at time `t`, from octaves of Perlin noise on three planes, scaled so the
/// octaves together reach the strength.
fn noise(n: &Noise, pos: [f32; 3], t: f32) -> [f32; 3] {
    let (mut sum, mut total, mut amp, mut freq) = ([0.0; 3], 0.0, 1.0, n.frequency);
    for _ in 0..n.octaves.max(1) {
        let scroll = t * n.scroll;
        let p = pos.map(|v| v * freq);
        let axes = [(p[1], p[2]), (p[2], p[0]), (p[0], p[1])];
        for (i, (u, v)) in axes.into_iter().enumerate() {
            sum[i] += amp * (perlin(u + scroll + NOISE_PLANES[i], v + NOISE_PLANES[i]) * 2.0 - 1.0);
        }
        total += amp;
        amp *= n.octave_strength;
        freq *= n.octave_frequency;
    }
    sum.map(|v| v / total * n.strength)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn constant(v: f32) -> Value {
        json!({"minMaxState": 0, "scalar": v, "minScalar": v})
    }

    fn system() -> ParticleSystem {
        ParticleSystem {
            length: 5.0,
            looping: true,
            lifetime: 1.0,
            speed: Range { low: 0.0, high: 1.0 },
            size: Range { low: 1.5, high: 0.7 },
            rotation: Range { low: 0.5, high: 3.0 },
            start_color: [1.0; 4],
            rate: 20.0,
            max: 1000,
            radius: 0.0001,
            thickness: 0.0,
            color: Some(Gradient {
                colors: vec![(0.0, [0.0, 0.5, 1.0])],
                alphas: vec![(0.0, 0.0), (0.5, 1.0)],
            }),
            size_curve: None,
            noise: Some(Noise {
                strength: 0.2,
                frequency: 0.1,
                scroll: 0.2,
                octaves: 4,
                octave_strength: 0.5,
                octave_frequency: 2.0,
            }),
            limit: Some((0.1, 0.8)),
            material: 0,
            max_size: 0.5,
        }
    }

    #[test]
    fn particles_come_at_the_rate_and_live_their_lifetime() {
        let s = system();
        let mut state = ParticleState::default();
        for _ in 0..30 {
            state.step(&s, 1.0 / 30.0);
        }
        // About a second: twenty made, none yet old enough to go.
        assert!((19..=20).contains(&state.particles.len()), "{}", state.particles.len());
        for _ in 0..60 {
            state.step(&s, 1.0 / 30.0);
        }
        assert!((19..=21).contains(&state.particles.len()));
        assert!(state.particles.iter().all(|p| p.age < 1.0 && (0.7..=1.5).contains(&p.size)));
        // After a few steps, slowed nearly to the limit (each step takes most of what is over it).
        let speed = |p: &Particle| p.velocity.iter().map(|v| v * v).sum::<f32>().sqrt();
        assert!(state.particles.iter().filter(|p| p.age > 0.1).all(|p| speed(p) < 0.11));
        let d: Vec<Drawn> = state.drawn(&s).collect();
        assert!(d.iter().all(|d| d.color[2] == 1.0 && (0.0..=1.0).contains(&d.color[3])));
    }

    #[test]
    fn gradients_hold_their_ends_and_blend_between() {
        let g = Gradient {
            colors: vec![(0.25, [1.0, 0.0, 0.0]), (0.75, [0.0, 0.0, 1.0])],
            alphas: vec![(0.0, 1.0)],
        };
        assert_eq!(g.at(0.0), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(g.at(0.5), [0.5, 0.0, 0.5, 1.0]);
        assert_eq!(g.at(1.0), [0.0, 0.0, 1.0, 1.0]);
    }

    #[test]
    fn unsupported_modules_are_named() {
        let ps = json!({"VelocityModule": {"enabled": true}});
        let e = ParticleSystem::load(&ps, &json!({})).unwrap_err();
        assert_eq!(e.to_string(), "VelocityModule");
        assert_eq!(
            Range::load(&json!({"minMaxState": 3, "minScalar": 1.5, "scalar": 0.7})).unwrap().low,
            1.5
        );
        assert!(Range::constant(&constant(2.0)).is_ok());
    }
}
