//! Whirling strips of effects: textured bands that wind around an axis (or around random ones), clear at both ends, and
//! a plain ring of three bands that opens while it grows.

use crate::effect_files::{PICTURES, block_number};
use crate::effects::{
    EffectMesh, V3, add, color_blend, color_multiply, cos, scaled, sin, turn_back, turn_xyz,
};
use crate::flash::{Fades, fade_rate};
use crate::particles::{Picture, spread};
use crate::rng::Rng;

/// Procedure kinds: a whirlwind, one whose reach grows by itself and that ends as a whole, strips around random axes,
/// and the opening ring.
pub const WHIRLWIND: u32 = 59;
pub const WHIRL_SPHERE: u32 = 63;
pub const GROWING_WHIRLWIND: u32 = 68;
/// The third kind stacked in rings, each wider or narrower than the next, that change colour.
pub const FUNNEL: u32 = 75;
pub const OPENING_RING: u32 = 58;
const COLOR: u32 = 0x8080_8080;
const RGB: u32 = 0xFF_FFFF;
const TURN: f32 = 6.283_185_5;
/// Textured strips use the materials after the plain ones.
const TEXTURED: u32 = 4;

struct Fields<'a>(&'a [u8]);

impl Fields<'_> {
    fn u32(&self, at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(self.0.get(at..at + 4)?.try_into().ok()?))
    }
    fn i32(&self, at: usize) -> Option<i32> {
        self.u32(at).map(|v| v as i32)
    }
    fn f32(&self, at: usize) -> Option<f32> {
        self.u32(at).map(f32::from_bits)
    }
    /// A value and how much of it is random.
    fn pair(&self, at: usize) -> Option<[f32; 2]> {
        Some([self.f32(at)?, self.f32(at + 4)?])
    }
}

/// What sets the kinds of strips apart.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// Around one axis, leaning by a random share of `incline`: each step along climbs by `climb`, all rise by `up`
    /// (times `up_gain` a tick). The reach goes from the start's to `reach_end` over the life.
    Wind { climb: f32, incline: f32, up: f32, up_gain: f32, reach_end: [f32; 2] },
    /// The same, but the reach grows by `growth` (times `gain` a tick), and all ends together.
    GrowingWind { climb: f32, incline: f32, up: f32, up_gain: f32, growth: [f32; 2], gain: f32 },
    /// Around random axes; the growth changes by `gain` from tick `from` on.
    Sphere { growth: f32, gain: f32, from: i32 },
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Strip {
    frame: i32,
    color: u32,
    rot: V3,
    angle: f32,
    /// The angle between two points along it.
    step: f32,
    roll: f32,
    up: f32,
    reach: f32,
    growth: f32,
    width: f32,
    points: Vec<V3>,
}

/// Strips whirling around a point.
#[derive(Clone, Debug, PartialEq)]
pub struct Whirl {
    kind: Kind,
    /// Rows of a rotation of its own.
    axes: [V3; 3],
    blend: u32,
    repeat: bool,
    life: i32,
    wait: i32,
    fades: Fades,
    /// How far round a strip goes, its width, its first reach.
    sweep: [f32; 2],
    width: [f32; 2],
    reach: [f32; 2],
    roll: f32,
    roll_gain: f32,
    tint: u32,
    /// The colour it ends in.
    tint_end: u32,
    /// Strips stacked to this height, and how much further out each lies than the next.
    stack: Option<[f32; 2]>,
    /// How often the picture repeats along and across a strip.
    tiles: [u32; 2],
    alphas: Vec<u32>,
    strips: Vec<Strip>,
    frame: i32,
    picture: Picture,
    pub pos: V3,
    pub rot: [f32; 4],
    pub scale: f32,
    pub color: u32,
}

/// The colours along a strip's points: from clear at each end to whole in the middle.
fn alphas(faces: u32) -> Vec<u32> {
    let points = 2 * faces as usize + 2;
    let steps = points >> 2;
    if steps < 2 {
        return vec![COLOR; points];
    }
    let mut out = vec![0; points];
    for k in 0..steps {
        let c = ((k as f32 * (1.0 / steps as f32) * 128.0) as u32) << 24 | COLOR & RGB;
        out[2 * k..2 * k + 2].fill(c);
        let end = points - 2 * k;
        out[end - 2..end].fill(c);
    }
    out
}

impl Whirl {
    /// `picture_at`: where the picture's block is looked for.
    pub fn parse(kind: u32, d: &[u8], at: usize, picture_at: usize, rng: &mut Rng) -> Option<Self> {
        let f = Fields(d.get(at..)?);
        // Those around one axis have a rotation after their position.
        let sphere = kind == WHIRL_SPHERE;
        let o = if sphere { 0x10 } else { 0x50 };
        let mut axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        if !sphere {
            for (r, row) in axes.iter_mut().enumerate() {
                for (c, v) in row.iter_mut().enumerate() {
                    *v = f.f32(0x10 + 16 * r + 4 * c)?;
                }
            }
        }
        let number = f.u32(o + 0xC)?;
        let faces = f.u32(o + 0x10)?;
        let wait = f.i32(o + 0x14)?.max(1);
        let sweep = f.pair(o + 0x20)?;
        // The stacked ones have their height and slant where the others have the climb, and a second colour.
        let (stacked, mut stack) = (kind == FUNNEL, None);
        // What follows, by kind: width, roll, first reach, and the last fields' start.
        let (kind, width, roll, reach, last) = if sphere {
            let kind = Kind::Sphere { growth: f.f32(0x50)?, gain: f.f32(0x54)?, from: f.i32(0x58)? };
            (kind, f.pair(0x38)?, f.pair(0x40)?, f.pair(0x48)?, 0x5C)
        } else if stacked {
            stack = Some(f.pair(0x7C)?);
            let (incline, up, up_gain) = (f.f32(0x78)?, f.f32(0x8C)?, f.f32(0x90)?);
            let (growth, gain) = (f.pair(0xA8)?, f.f32(0xB0)?);
            let kind = Kind::GrowingWind { climb: 0.0, incline, up, up_gain, growth, gain };
            (kind, f.pair(0x84)?, f.pair(0x98)?, f.pair(0xA0)?, 0xB4)
        } else {
            let (climb, incline, up, up_gain) = (f.f32(0x78)?, f.f32(0x7C)?, f.f32(0x88)?, f.f32(0x8C)?);
            let rest = f.pair(0xA4)?;
            let (width, roll, reach) = (f.pair(0x80)?, f.pair(0x94)?, f.pair(0x9C)?);
            if kind == WHIRLWIND {
                (Kind::Wind { climb, incline, up, up_gain, reach_end: rest }, width, roll, reach, 0xAC)
            } else {
                let gain = f.f32(0xAC)?;
                let kind = Kind::GrowingWind { climb, incline, up, up_gain, growth: rest, gain };
                (kind, width, roll, reach, 0xB0)
            }
        };
        let points = 2 * faces as usize + 2;
        let strips = (0..number).map(|_| Strip {
            frame: -((rng.next_u32() % wait as u32) as i32),
            points: vec![[0.0; 3]; points],
            ..Strip::default()
        });
        Some(Self {
            strips: strips.collect(),
            kind,
            axes,
            blend: f.u32(o)?,
            repeat: *f.0.get(o + 4)? != 0,
            life: f.i32(o + 8)?,
            wait,
            fades: Fades { fade_in: f.i32(o + 0x18)?, fade_out: f.i32(o + 0x1C)? },
            sweep,
            width,
            reach,
            roll: roll[0],
            roll_gain: roll[1],
            tint: f.u32(last)?,
            tint_end: f.u32(if stacked { last + 4 } else { last })?,
            stack,
            tiles: if stacked {
                [f.u32(last + 8)?, f.u32(last + 12)?]
            } else {
                [f.u32(last + 4)?, f.u32(last + 8)?]
            },
            alphas: alphas(faces),
            frame: 0,
            picture: Picture::Own(block_number(d, picture_at, PICTURES)),
            pos: [0.0; 3],
            rot: [0.0, 0.0, 0.0, 1.0],
            scale: 1.0,
            color: COLOR,
        })
    }

    pub fn own_picture(&self) -> Option<u32> {
        if let Picture::Own(n) = self.picture { Some(n) } else { None }
    }

    pub fn set_picture(&mut self, p: Picture) {
        self.picture = p;
    }

    fn start(&mut self, n: usize, rng: &mut Rng) {
        let (pairs, number) = (self.alphas.len() / 2, self.strips.len() as f32);
        let random = |[v, r]: [f32; 2], rng: &mut Rng| spread(rng, r) * v;
        let s = &mut self.strips[n];
        s.angle = rng.next_f32() * TURN;
        s.step = random(self.sweep, rng) / pairs as f32;
        s.reach = random(self.reach, rng);
        s.roll = self.roll;
        let (climb, incline) = match self.kind {
            Kind::Wind { climb, incline, up, reach_end, .. } => {
                s.width = random(self.width, rng);
                s.growth = (random(reach_end, rng) - s.reach) / self.life as f32;
                s.up = up;
                (climb, incline)
            }
            Kind::GrowingWind { climb, incline, up, growth, .. } => {
                s.width = random(self.width, rng);
                s.growth = random(growth, rng);
                s.up = up;
                (climb, incline)
            }
            Kind::Sphere { growth, .. } => {
                s.width = random(self.width, rng);
                s.rot = std::array::from_fn(|_| rng.next_f32() * TURN);
                s.growth = growth;
                return;
            }
        };
        s.rot = [rng.next_f32() * incline, 0.0, 0.0];
        let base = self.stack.map_or(0.0, |[height, slant]| {
            s.reach += (number - n as f32) * slant;
            height / number * n as f32
        });
        for k in 0..pairs {
            let a = s.angle + k as f32 * s.step;
            let (x, y, z) = (cos(a) * s.reach, base + k as f32 * climb, sin(a) * s.reach);
            s.points[2 * k] = turn_xyz(s.rot, [x, y, z]);
            s.points[2 * k + 1] = turn_xyz(s.rot, [x, y - s.width, z]);
        }
    }

    fn step(&mut self, n: usize) {
        let s = &mut self.strips[n];
        s.reach += s.growth;
        let rot = s.rot;
        let up = s.up;
        match self.kind {
            Kind::Sphere { gain, from, .. } => {
                s.angle += s.roll;
                if from <= s.frame {
                    s.growth *= gain;
                }
            }
            Kind::Wind { up_gain, .. } => {
                s.rot[1] += s.roll;
                s.up *= up_gain;
            }
            Kind::GrowingWind { up_gain, gain, .. } => {
                s.rot[1] += s.roll;
                s.up *= up_gain;
                s.growth *= gain;
            }
        }
        s.roll *= self.roll_gain;
        let sphere = matches!(self.kind, Kind::Sphere { .. });
        for k in 0..s.points.len() / 2 {
            let a = s.angle + k as f32 * s.step;
            let (x, z) = (cos(a) * s.reach, sin(a) * s.reach);
            // Winds rise from the height their points have, turned as they are.
            let heights =
                if sphere { [0.0, -s.width] } else { [s.points[2 * k][1] + up, s.points[2 * k + 1][1] + up] };
            for (i, y) in heights.into_iter().enumerate() {
                s.points[2 * k + i] = turn_xyz(rot, [x, y, z]);
            }
        }
    }

    /// One tick.
    pub fn draw(&mut self, rng: &mut Rng) -> Option<EffectMesh> {
        let together = matches!(self.kind, Kind::GrowingWind { .. });
        if together && self.life < self.frame {
            return None;
        }
        let left = Fades { fade_in: 0, ..self.fades };
        for n in 0..self.strips.len() {
            let frame = self.strips[n].frame;
            if self.life < frame {
                self.strips[n].color = 0;
                continue;
            }
            if frame == 0 {
                self.start(n, rng);
            } else if frame > 0 {
                let rate = if together {
                    let rise = Fades { fade_out: 0, ..self.fades };
                    fade_rate(self.frame, self.life, left) * fade_rate(frame, self.life, rise)
                } else {
                    fade_rate(frame, self.life, self.fades)
                };
                let tint = if self.tint == self.tint_end {
                    self.tint
                } else {
                    color_blend(self.tint, self.tint_end, frame as f32 / self.life as f32)
                };
                let whole = color_multiply(self.color, tint);
                self.strips[n].color = color_blend(whole & RGB, whole, rate);
                self.step(n);
            }
            let ended = self.repeat && if together { self.life <= self.frame } else { self.life <= frame };
            self.strips[n].frame = match (ended, together) {
                (false, _) => frame + 1,
                (true, false) => 0,
                (true, true) => -((rng.next_u32() % self.wait as u32) as i32),
            };
        }
        self.frame = if together && self.repeat && self.life <= self.frame { 0 } else { self.frame + 1 };
        self.mesh()
    }

    fn mesh(&self) -> Option<EffectMesh> {
        let mut m = EffectMesh { material: (self.blend + TEXTURED) as u16, ..EffectMesh::default() };
        let pairs = self.alphas.len() / 2;
        let byte = |c: u32, i: usize| (c >> (8 * i) & 0xFF) as f32 / 128.0;
        for s in self.strips.iter().filter(|s| s.color > RGB) {
            let base = m.positions.len() as u32;
            for (k, (&p, &alpha)) in s.points.iter().zip(&self.alphas).enumerate() {
                let own: V3 = std::array::from_fn(|c| (0..3).map(|r| self.axes[r][c] * p[r]).sum());
                m.positions.push(add(self.pos, scaled(turn_back(self.rot, own), self.scale)));
                m.colors.push(std::array::from_fn(|i| byte(alpha, i) * byte(s.color, i)));
                let along = (k / 2) as f32 * (self.tiles[0] as f32 / pairs as f32);
                m.uvs.push([along, (k % 2) as f32 * self.tiles[1] as f32]);
            }
            for q in (0..pairs as u32 - 1).map(|k| base + 2 * k) {
                m.indices.extend([q, q + 1, q + 3, q, q + 3, q + 2]);
            }
        }
        m.picture = Some(self.picture.clone());
        (!m.indices.is_empty()).then_some(m)
    }
}

/// A ring of three bands (edge, middle, edge) lying flat, that is laid out round its circle and grows.
#[derive(Clone, Debug, PartialEq)]
pub struct OpeningRing {
    fades: Fades,
    /// Ticks after it is whole, to lay it out, and to grow.
    wait: i32,
    open: i32,
    grow: i32,
    radius: [f32; 2],
    steps: u32,
    blend: u32,
    widths: [f32; 3],
    colors: [u32; 3],
    frame: i32,
    pub pos: V3,
    pub rot: [f32; 4],
    pub scale: f32,
    pub color: u32,
}

impl OpeningRing {
    pub fn parse(d: &[u8], at: usize) -> Option<Self> {
        let f = Fields(d.get(at..)?);
        Some(Self {
            fades: Fades { fade_in: f.i32(0x10)?, fade_out: f.i32(0x14)? },
            wait: f.i32(0x18)?,
            open: f.i32(0x1C)?,
            grow: f.i32(0x24)?,
            radius: f.pair(0x28)?,
            steps: f.u32(0x30)?.max(3),
            blend: f.u32(0x34)?,
            widths: [f.f32(0x38)?, f.f32(0x40)?, f.f32(0x48)?],
            colors: [f.u32(0x3C)?, f.u32(0x44)?, f.u32(0x4C)?],
            frame: 0,
            pos: [0.0; 3],
            rot: [0.0, 0.0, 0.0, 1.0],
            scale: 1.0,
            color: COLOR,
        })
    }

    /// One tick.
    pub fn draw(&mut self) -> Option<EffectMesh> {
        let life = self.open.max(self.grow) + self.wait;
        let t = self.frame;
        if life < t {
            return None;
        }
        self.frame += 1;
        let rows = self.steps + 1;
        let shown = if t < self.open { (t as f32 / self.open as f32 * rows as f32) as u32 } else { rows };
        let [from, to] = self.radius;
        let radius = if t < self.grow { t as f32 / self.grow as f32 * (to - from) + from } else { to };
        let tint = color_blend(self.color & RGB, self.color, fade_rate(t, life, self.fades));
        let [a, b, c] = self.widths;
        let radii = [radius, radius + a, radius + a + b, radius + a + b + c];
        let [edge_in, middle, edge_out] = self.colors;
        let byte = |c: u32, i: usize| (c >> (8 * i) & 0xFF) as f32;
        let mut m = EffectMesh { material: self.blend as u16, ..EffectMesh::default() };
        for k in 0..shown {
            let angle = k as f32 * (TURN / self.steps as f32);
            let way = turn_back(self.rot, [cos(angle), 0.0, sin(angle)]);
            for (r, color) in radii.into_iter().zip([edge_in, middle, middle, edge_out]) {
                m.positions.push(add(self.pos, scaled(way, r * self.scale)));
                m.colors.push(std::array::from_fn(|i| {
                    byte(color, i) / if i == 3 { 128.0 } else { 255.0 } * byte(tint, i) / 128.0
                }));
            }
        }
        for i in (0..shown.saturating_sub(1)).flat_map(|k| (0..3).map(move |b| k * 4 + b)) {
            m.indices.extend([i, i + 1, i + 5, i, i + 5, i + 4]);
        }
        (!m.indices.is_empty()).then_some(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(w: &[(usize, u32)], len: usize) -> Vec<u8> {
        let mut d = vec![0u8; len];
        for &(at, v) in w {
            d[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        d
    }

    #[test]
    fn strips_are_clear_at_both_ends() {
        let a: Vec<u32> = alphas(7).iter().map(|c| c >> 24).collect();
        assert_eq!(a, [0, 0, 32, 32, 64, 64, 96, 96, 96, 96, 64, 64, 32, 32, 0, 0]);
        assert_eq!(alphas(2), [COLOR; 6]);
    }

    #[test]
    fn a_whirlwind_climbs_and_opens_to_its_last_reach() {
        let f = f32::to_bits;
        let one = [(0x10, f(1.0)), (0x24, f(1.0)), (0x38, f(1.0))];
        let set = [(0x50, 2), (0x58, 10), (0x5C, 1), (0x60, 3), (0x64, 1), (0x70, f(4.0)), (0x78, f(-2.0))];
        let more = [(0x80, f(5.0)), (0x88, f(-1.0)), (0x8C, f(1.0)), (0x98, f(1.0)), (0x9C, f(10.0))];
        let last = [(0xA4, f(20.0)), (0xAC, COLOR), (0xB0, 1), (0xB4, 1)];
        let d = words(&[&one[..], &set, &more, &last].concat(), 0xC0);
        let mut rng = Rng::seeded(1);
        let mut w = Whirl::parse(WHIRLWIND, &d, 0, 0, &mut rng).unwrap();
        assert!(w.draw(&mut rng).is_none());
        let m = w.draw(&mut rng).unwrap();
        // Four pairs, each two up from the last; the second row a width above.
        assert_eq!((m.positions.len(), m.indices.len(), m.material), (8, 18, 6));
        assert!((m.positions[2][1] - m.positions[0][1] + 2.0).abs() < 1e-4);
        assert!((m.positions[1][1] - m.positions[0][1] + 5.0).abs() < 1e-4);
        assert!((m.positions[0][1] + 1.0).abs() < 1e-4);
        let reach = |p: V3| p[0].hypot(p[2]);
        assert!((reach(m.positions[0]) - 11.0).abs() < 1e-2);
        // It ends: no more is drawn after its life.
        let drawn = (0..20).filter(|_| w.draw(&mut rng).is_some()).count();
        assert_eq!(drawn, 9);
    }

    #[test]
    fn a_ring_is_laid_out_before_it_is_whole() {
        let f = f32::to_bits;
        let d = words(
            &[(0x1C, 10), (0x24, 10), (0x28, f(1.0)), (0x2C, f(11.0)), (0x30, 9), (0x38, f(1.0))],
            0x50,
        );
        let mut r = OpeningRing::parse(&d, 0).unwrap();
        assert!(r.draw().is_none() && r.draw().is_none());
        let m = r.draw().unwrap();
        assert_eq!(m.positions.len(), 8);
        assert!((m.positions[0][0] - 3.0).abs() < 1e-4);
        (0..8).for_each(|_| drop(r.draw()));
        assert!(r.draw().is_none());
    }
}
