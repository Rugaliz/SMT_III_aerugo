//! Magatsuhi effects: parts that trail a wavy line of glowing sprites behind them. Those of the spiral kind circle the
//! effect's point, rising and turning; those of the cylinder kind circle it at their own height; and those strung
//! between four points run along a curve from the first to the last. A trail keeps its head's position and, for each
//! older point, the step back to it; points a little behind the head sway sideways, and new points swell briefly.

use anyhow::{Result, ensure};

use crate::effects::{color_blend, color_multiply, cos, cross, normalized_xyz, sin};
use crate::particles::{
    IDENTITY, M4, Picture, Sprite, SpriteBatch, SpriteFrame, apply, f32_at, rotation, spread, to_bytes,
    to_float, u32_at,
};
use crate::rng::Rng;

/// The file's major kind and the spiral kind.
const MAGATSUHI: u32 = 3;
const STRUNG: u32 = 1;
const CYLINDER: u32 = 2;
const SPIRAL: u32 = 3;
/// Where the settings start, and where the trails' settings follow them, by kind.
const SETTINGS: usize = 16;
const TRAILS_STRUNG: usize = SETTINGS + 0x64;
const TRAILS_CYLINDER: usize = SETTINGS + 0x40;
const TRAILS_SPIRAL: usize = SETTINGS + 0x44;
/// The points trails are strung between until a script or cut gives others, and how far about each they pass.
const STRUNG_AT: [[f32; 3]; 4] = [[0.0; 3], [100.0, -200.0, 0.0], [100.0, -400.0, 0.0], [0.0, -600.0, 0.0]];
const STRUNG_REACH: [f32; 4] = [100.0; 4];
/// Started as if long under way, only every so many trails are there at once.
const EVERY: usize = 3;
const EVERY_STRUNG: usize = 4;
const TURN: f32 = 6.283_185_5;
const HALF_TURN: f32 = std::f32::consts::PI;
/// A new point's swell: its phase steps by this each frame, its size up to this much more, easing back by this share.
const SWELL_STEP: f32 = 0.218_166_16;
const SWELL: f32 = 1.5;
const SWELL_KEEP: f32 = 0.75;
/// The point this far behind the head sways sideways (once a trail is longer than that), by a width wandering in
/// these steps.
const SWAY_BEHIND: usize = 7;
const SWAY_STEP: [f32; 2] = [0.4, 0.25];
/// A step back along a trail is at most this many times the trail's scale; a sprite is this many times it.
const STEP_LIMIT: f32 = 3.0;
const SPRITE: f32 = 4.0;
/// With this many sprite corners or more in all, each trail drops this many points at its end.
const MANY_CORNERS: usize = 5000;
const DROPPED: usize = 8;
/// The trails' sprites: the general picture 0, added.
const PICTURE: u32 = 0;
const ADD: u16 = 2;
/// A trail's colour once set up, and its alpha's full value when fading.
const GREY: u32 = 0x8080_8080;
const FULL_ALPHA: f32 = 127.0;

/// One circling part: its age (negative while it waits), height, turn and radius, and their steps.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Part {
    frame: i32,
    up: f32,
    up_s: f32,
    turn: f32,
    turn_s: f32,
    radius: f32,
    radius_s: f32,
    /// Strung ones: the curve's points, how far along it is, and its step.
    curve: [[f32; 3]; 4],
    along: f32,
    along_s: f32,
}

impl Part {
    /// Its place on its curve; it goes a step on.
    fn along_curve(&mut self) -> [f32; 3] {
        let (t, u) = (self.along, 1.0 - self.along);
        let k = [u * u * u, u * u * t * 3.0, t * t * u * 3.0, t * t * t];
        self.along = (self.along + self.along_s).min(1.0);
        std::array::from_fn(|i| (0..4).map(|n| k[n] * self.curve[n][i]).sum())
    }
}

/// What the parts do.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Spiral,
    /// At a height of their own, up to this.
    Cylinder(f32),
    /// Strung between points, passing up to so far from each.
    Strung([[f32; 3]; 4], [f32; 4]),
}

/// One trail: its points (the head's position, then steps back), each point's size, where its head is and how many
/// points it has, its colour, and its sway and swell.
#[derive(Clone, Debug, PartialEq)]
struct Trail {
    points: Vec<[f32; 3]>,
    sizes: Vec<f32>,
    head: usize,
    count: usize,
    color: u32,
    sway: f32,
    width: f32,
    swell: f32,
    swell_size: f32,
}

impl Trail {
    fn new(points: usize) -> Self {
        Self {
            points: vec![[0.0; 3]; points],
            sizes: vec![0.0; points],
            head: 0,
            count: 0,
            color: 0,
            sway: 0.0,
            width: 0.0,
            swell: 0.0,
            swell_size: 0.0,
        }
    }

    /// Start again: no points, grey, the sway and swell at their start.
    fn reset(&mut self) {
        (self.head, self.count, self.color) = (0, 0, GREY);
        (self.sway, self.width, self.swell, self.swell_size) = (TURN, 0.0, HALF_TURN, 0.0);
    }
}

/// A magatsuhi effect: where it stands and its turn, its settings, parts and trails.
#[derive(Clone, Debug, PartialEq)]
pub struct Magatsuhi {
    way: Way,
    pos: [f32; 3],
    matrix: M4,
    repeat: bool,
    life: i32,
    timing: i32,
    fade: [i32; 2],
    turn: [f32; 2],
    up: [f32; 2],
    radius: [f32; 2],
    radius_r: [f32; 2],
    scale: f32,
    sway_step: f32,
    abgr: u32,
    colors: Vec<u32>,
    parts: Vec<Part>,
    trails: Vec<Trail>,
}

/// Whether an effect file is of this kind.
pub fn is(d: &[u8]) -> bool {
    u32_at(d, 0).is_ok_and(|k| k == MAGATSUHI)
}

impl Magatsuhi {
    /// A magatsuhi effect file (the smoky kinds are not ported); its parts wait a random part of the timing.
    pub fn parse(d: &[u8], rng: &mut Rng) -> Result<Self> {
        let (major, minor) = (u32_at(d, 0)?, u32_at(d, 4)?);
        ensure!(major == MAGATSUHI, "not a magatsuhi effect");
        let trails = match minor {
            STRUNG => TRAILS_STRUNG,
            CYLINDER => TRAILS_CYLINDER,
            SPIRAL => TRAILS_SPIRAL,
            _ => anyhow::bail!("magatsuhi effects of kind {minor} are not ported"),
        };
        // Four points come first in strung ones, else one.
        let s = SETTINGS + if minor == STRUNG { 0x30 } else { 0 };
        let i = |o: usize| u32_at(d, s + o).map(|v| v as i32);
        let f = |o: usize| f32_at(d, s + o);
        let t = |o: usize| u32_at(d, trails + o);
        let (number, points) = (t(0)? as usize, t(4)? as usize);
        ensure!(points > SWAY_BEHIND, "magatsuhi trails of {points} points");
        // The trail colours step from the start colour to the end one along a trail.
        let (from, to) = (t(12)?, t(16)?);
        let colors = (0..points).map(|k| color_blend(from, to, k as f32 / points as f32)).collect();
        let timing = i(0x18)?.max(1);
        let parts = (0..number)
            .map(|_| Part { frame: -((rng.next_u32() % timing as u32) as i32), ..Part::default() })
            .collect();
        let (way, [turn, up, radius, radius_r]) = match minor {
            STRUNG => (Way::Strung(STRUNG_AT, STRUNG_REACH), [[0.0; 2]; 4]),
            CYLINDER => (
                Way::Cylinder(f(0x2C)?),
                [[f(0x24)?, f(0x28)?], [0.0; 2], [f(0x30)?, f(0x34)?], [f(0x38)?, f(0x3C)?]],
            ),
            _ => (
                Way::Spiral,
                [[f(0x24)?, f(0x28)?], [f(0x2C)?, f(0x30)?], [f(0x34)?, f(0x38)?], [f(0x3C)?, f(0x40)?]],
            ),
        };
        Ok(Self {
            way,
            pos: if minor == STRUNG { [0.0; 3] } else { [f(0)?, f(4)?, f(8)?] },
            matrix: IDENTITY,
            repeat: d.get(s + 0x10).copied().unwrap_or(0) != 0,
            life: i(0x14)?.max(i32::from(minor == STRUNG)),
            timing,
            fade: [i(0x1C)?, i(0x20)?],
            turn,
            up,
            radius,
            radius_r,
            scale: f32_at(d, trails + 8)?,
            sway_step: f32_at(d, trails + 24)?,
            abgr: GREY,
            colors,
            parts,
            trails: (0..number).map(|_| Trail::new(points)).collect(),
        })
    }

    /// Where the effect stands and its turn (a quaternion).
    pub fn place(&mut self, pos: [f32; 3], rot: [f32; 4]) {
        self.pos = pos;
        self.matrix = rotation(rot);
    }

    /// Put it at `pos`, turned as it is.
    pub fn put(&mut self, pos: [f32; 3]) {
        self.pos = pos;
    }

    /// Its parts do not start again.
    pub fn end_loop(&mut self) {
        self.repeat = false;
    }

    /// String the trails between these points, passing so far about each (one left out stays as it was). Trails under
    /// way keep their curves.
    pub fn string(&mut self, at: [Option<([f32; 3], f32)>; 4]) {
        if let Way::Strung(points, reach) = &mut self.way {
            for (i, (p, r)) in at.into_iter().enumerate().filter_map(|(i, a)| Some((i, a?))) {
                (points[i], reach[i]) = (p, r);
            }
        }
    }

    /// Go on as if long under way: some of the trails at once, each at a moment of its life by chance.
    pub fn begin_under_way(&mut self, rng: &mut Rng, look: [f32; 3]) {
        let strung = matches!(self.way, Way::Strung(..));
        for n in (0..self.parts.len()).step_by(if strung { EVERY_STRUNG } else { EVERY }) {
            self.start(n, look, rng);
            let len = self.trails[n].points.len();
            let frame = (rng.next_u32() % self.life.max(1) as u32) as i32;
            let past = (frame as usize).saturating_sub(len) as f32;
            let p = &mut self.parts[n];
            p.frame = frame;
            if strung {
                p.along = past * p.along_s;
                let from = p.along_curve();
                p.along = frame as f32 * p.along_s;
                let to = p.along_curve();
                p.frame += 1;
                // (A young trail has the points it lacks of its length, an old one all.)
                let count = if frame as usize > len { len } else { len - frame as usize };
                let mut k = 0.0;
                for _ in 0..count {
                    let pos = std::array::from_fn(|i| from[i] + (to[i] - from[i]) * k);
                    self.add_point(n, pos, look, rng);
                    k += 1.0 / count as f32;
                }
                continue;
            }
            p.up += past * p.up_s;
            p.turn += past * p.turn_s;
            p.radius += past * p.radius_s;
            for _ in 0..(if past > 0.0 { len } else { len - frame as usize }) {
                let pos = self.circle(n);
                self.add_point(n, pos, look, rng);
            }
        }
    }

    /// Where circling part `n` is; it goes a step on.
    fn circle(&mut self, n: usize) -> [f32; 3] {
        let p = &mut self.parts[n];
        let at = apply(&self.matrix, [cos(p.turn) * p.radius, p.up, sin(p.turn) * p.radius, 0.0]);
        p.up += p.up_s;
        p.turn += p.turn_s;
        p.radius += p.radius_s;
        std::array::from_fn(|i| at[i] + self.pos[i])
    }

    /// Set part `n` going, its trail cleared and unseen: its height or rise, its turn and its radius (moving to its end
    /// one over the life), or its curve (`look`: from the camera to what it looks at).
    fn start(&mut self, n: usize, look: [f32; 3], rng: &mut Rng) {
        let p = &mut self.parts[n];
        *p = Part::default();
        if let Way::Strung(points, reach) = self.way {
            p.along_s = 1.0 / self.life as f32;
            let mut aside = [0.0; 3];
            for k in 0..4 {
                let by = (rng.next_f32() - 0.5) * 2.0 * reach[k];
                // Sideways as the camera sees the way to the next point (the last: as the one before it).
                if k < 3 {
                    let way = std::array::from_fn(|i| points[k][i] - points[k + 1][i]);
                    aside = normalized_xyz(cross(way, look.map(|v| -v)));
                }
                p.curve[k] = std::array::from_fn(|i| points[k][i] + aside[i] * by);
            }
        } else {
            match self.way {
                Way::Cylinder(height) => p.up = -height * rng.next_f32(),
                _ => p.up_s = spread(rng, self.up[1]) * self.up[0],
            }
            p.turn = rng.next_f32() * TURN;
            p.turn_s = spread(rng, self.turn[1]) * self.turn[0];
            p.radius = spread(rng, self.radius_r[0]) * self.radius[0];
            p.radius_s = (spread(rng, self.radius_r[1]) * self.radius[1] - p.radius) / self.life as f32;
        }
        let t = &mut self.trails[n];
        t.reset();
        t.color = 0;
    }

    /// A new head for trail `n` at `pos`: the old head becomes a step back (no longer than the limit), the new point
    /// swells, and the point some steps behind sways across the view (`look`: from the camera to what it looks at).
    fn add_point(&mut self, n: usize, pos: [f32; 3], look: [f32; 3], rng: &mut Rng) {
        let (scale, sway_step) = (self.scale, self.sway_step);
        let t = &mut self.trails[n];
        let len = t.points.len();
        let (head, next) = (t.head, (t.head + 1) % len);
        let old = t.points[head];
        t.swell += SWELL_STEP;
        if t.swell >= HALF_TURN {
            t.swell -= HALF_TURN;
            t.swell_size = rng.next_f32() * SWELL;
        }
        t.points[next] = pos;
        t.sizes[next] = t.swell_size * sin(t.swell) + 1.0;
        if t.count > SWAY_BEHIND {
            let back = (next + len - SWAY_BEHIND) % len;
            t.sway += sway_step;
            if t.sway >= TURN {
                t.sway -= TURN;
                if t.width < 1.0 {
                    t.width += spread(rng, SWAY_STEP[0]) * SWAY_STEP[1];
                } else if t.width > 0.5 {
                    t.width -= spread(rng, SWAY_STEP[0]) * SWAY_STEP[1];
                }
            }
            let moved: [f32; 3] = std::array::from_fn(|i| pos[i] - old[i]);
            let side = normalized_xyz(cross(moved, look.map(|v| -v)));
            let k = sin(t.sway) * t.width;
            t.points[back] = std::array::from_fn(|i| t.points[back][i] + side[i] * k);
        }
        let mut step: [f32; 3] = std::array::from_fn(|i| old[i] - pos[i]);
        let limit = scale * STEP_LIMIT;
        if step.iter().map(|v| v * v).sum::<f32>().sqrt() > limit {
            step = normalized_xyz(step).map(|v| v * limit);
        }
        t.points[head] = step;
        t.head = next;
        t.count = (t.count + 1).min(len);
    }

    /// One tick: the parts move and lay their trails' heads, then the trails are drawn as sprites.
    pub fn draw(&mut self, rng: &mut Rng, look: [f32; 3]) -> SpriteBatch {
        let (life, [fade_in, fade_out]) = (self.life, self.fade);
        for n in 0..self.parts.len() {
            let frame = self.parts[n].frame;
            if frame == 0 {
                self.start(n, look, rng);
            } else if frame > 0 && frame <= life {
                let pos = match self.way {
                    Way::Strung(..) => self.parts[n].along_curve(),
                    _ => self.circle(n),
                };
                let v = if frame < fade_in {
                    frame as f32 / fade_in as f32
                } else if life - frame <= fade_out {
                    (life - frame) as f32 / fade_out as f32
                } else {
                    1.0
                };
                let alpha = ((v * FULL_ALPHA) as u32 & 0xFF) << 24;
                self.trails[n].color = color_multiply(self.abgr, alpha | 0x80_8080);
                self.add_point(n, pos, look, rng);
            }
            let p = &mut self.parts[n];
            if p.frame >= life && self.repeat {
                p.frame = -((rng.next_u32() % self.timing as u32) as i32);
            } else {
                p.frame += 1;
            }
        }
        self.sprites()
    }

    /// Each seen trail's points as sprites, from the head back (each point's swell easing as it is drawn).
    fn sprites(&mut self) -> SpriteBatch {
        let seen = |t: &&mut Trail| t.color & 0xFF00_0000 != 0;
        let corners: usize = self.trails.iter_mut().filter(seen).map(|t| t.count * 4).sum();
        let dropped = if corners >= MANY_CORNERS { DROPPED } else { 0 };
        let mut sprites = Vec::new();
        for t in self.trails.iter_mut().filter(seen) {
            let len = t.points.len();
            let (mut slot, mut at) = (t.head, t.points[t.head]);
            for k in 0..t.count.saturating_sub(dropped) {
                let size = self.scale * SPRITE * t.sizes[slot];
                t.sizes[slot] = t.sizes[slot] * SWELL_KEEP + (1.0 - SWELL_KEEP);
                slot = (slot + len - 1) % len;
                let (c, g) = (to_float(t.color), to_float(self.colors[k]));
                let color = to_bytes(std::array::from_fn(|i| c[i] * g[i]));
                sprites.push(Sprite { pos: at, size, rot: 0.0, color, frame: 0 });
                at = std::array::from_fn(|i| at[i] + t.points[slot][i]);
            }
        }
        SpriteBatch {
            plane: None,
            picture: Picture::General(PICTURE),
            mode: ADD,
            sprites,
            frames: vec![SpriteFrame { half: [1.0, 1.0], ..SpriteFrame::default() }],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file of trails strung between points: 8 trails of 40 points, life 100, timing 10.
    fn strung() -> Vec<u8> {
        let mut d = vec![0; 0x100];
        let mut put = |at: usize, v: u32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(0, MAGATSUHI);
        put(4, STRUNG);
        for (k, v) in [1, 100, 10, 10, 10].into_iter().enumerate() {
            put(SETTINGS + 0x40 + 4 * k, v);
        }
        let trails = [8, 40, 1.5f32.to_bits(), 0x4b00_0055, 0x0073_0055, 2, 0.1f32.to_bits()];
        for (k, v) in trails.into_iter().enumerate() {
            put(TRAILS_STRUNG + 4 * k, v);
        }
        d
    }

    #[test]
    fn strung_trails_run_from_the_first_ball_to_the_last() {
        let mut rng = Rng::seeded(3);
        let mut m = Magatsuhi::parse(&strung(), &mut rng).unwrap();
        let at = [[0.0; 3], [0.0, -100.0, 0.0], [0.0, -200.0, 0.0], [0.0, -300.0, 0.0]];
        m.string(at.map(|p| Some((p, 5.0))));
        let (mut low, mut high) = (0.0f32, 0.0f32);
        for _ in 0..150 {
            m.draw(&mut rng, [0.0, 0.0, 1.0]);
            for p in m.parts.iter().zip(&m.trails).filter(|(_, t)| t.count > 0).map(|(_, t)| t.points[t.head])
            {
                assert!(p[0].abs() <= 5.0 && p[2].abs() < 0.01, "{p:?}");
                (low, high) = (low.min(p[1]), high.max(p[1]));
            }
        }
        assert!(low < -290.0 && high <= 0.0, "{low} {high}");
    }

    #[test]
    fn trails_under_way_are_there_at_once() {
        let mut rng = Rng::seeded(3);
        let mut m = Magatsuhi::parse(&strung(), &mut rng).unwrap();
        m.begin_under_way(&mut rng, [0.0, 0.0, 1.0]);
        let there: Vec<usize> = (0..8).filter(|&n| m.trails[n].count > 0).collect();
        assert_eq!(there, [0, 4]);
    }
}
