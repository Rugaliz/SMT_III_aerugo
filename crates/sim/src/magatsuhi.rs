//! Magatsuhi effects (of the spiral kind): parts circling the effect's point, rising and turning, each trailing a wavy
//! line of glowing sprites behind it. A trail keeps its head's position and, for each older point, the step back to
//! it; points a little behind the head sway sideways, and new points swell briefly.

use anyhow::{Result, ensure};

use crate::effects::{color_blend, color_multiply, cos, cross, normalized_xyz, sin};
use crate::particles::{
    IDENTITY, M4, Picture, Sprite, SpriteBatch, SpriteFrame, apply, f32_at, rotation, spread, to_bytes,
    to_float, u32_at,
};
use crate::rng::Rng;

/// The file's major kind and the spiral kind.
const MAGATSUHI: u32 = 3;
const SPIRAL: u32 = 3;
/// Where the settings start, and where the trails' settings follow them.
const SETTINGS: usize = 16;
const TRAILS: usize = SETTINGS + 0x44;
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

/// A magatsuhi spiral effect: where it stands and its turn, its settings, parts and trails.
#[derive(Clone, Debug, PartialEq)]
pub struct MagatsuhiSpiral {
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

impl MagatsuhiSpiral {
    /// A magatsuhi effect file (only the spiral kind is ported); its parts wait a random part of the timing.
    pub fn parse(d: &[u8], rng: &mut Rng) -> Result<Self> {
        let (major, minor) = (u32_at(d, 0)?, u32_at(d, 4)?);
        ensure!(major == MAGATSUHI, "not a magatsuhi effect");
        ensure!(minor == SPIRAL, "magatsuhi effects of kind {minor} are not ported");
        let s = SETTINGS;
        let i = |o: usize| u32_at(d, s + o).map(|v| v as i32);
        let f = |o: usize| f32_at(d, s + o);
        let t = |o: usize| u32_at(d, TRAILS + o);
        let (number, points) = (t(0)? as usize, t(4)? as usize);
        ensure!(points > SWAY_BEHIND, "magatsuhi trails of {points} points");
        // The trail colours step from the start colour to the end one along a trail.
        let (from, to) = (t(12)?, t(16)?);
        let colors = (0..points).map(|k| color_blend(from, to, k as f32 / points as f32)).collect();
        let timing = i(0x18)?.max(1);
        let parts = (0..number)
            .map(|_| Part { frame: -((rng.next_u32() % timing as u32) as i32), ..Part::default() })
            .collect();
        Ok(Self {
            pos: [f(0)?, f(4)?, f(8)?],
            matrix: IDENTITY,
            repeat: d.get(s + 0x10).copied().unwrap_or(0) != 0,
            life: i(0x14)?,
            timing,
            fade: [i(0x1C)?, i(0x20)?],
            turn: [f(0x24)?, f(0x28)?],
            up: [f(0x2C)?, f(0x30)?],
            radius: [f(0x34)?, f(0x38)?],
            radius_r: [f(0x3C)?, f(0x40)?],
            scale: f32_at(d, TRAILS + 8)?,
            sway_step: f32_at(d, TRAILS + 24)?,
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

    /// Set part `n` going: its rise, turn, radius (moving to its end one over the life), its trail cleared and unseen.
    fn start(&mut self, n: usize, rng: &mut Rng) {
        let p = &mut self.parts[n];
        p.frame = 0;
        p.up = 0.0;
        p.up_s = spread(rng, self.up[1]) * self.up[0];
        p.turn = rng.next_f32() * TURN;
        p.turn_s = spread(rng, self.turn[1]) * self.turn[0];
        p.radius = spread(rng, self.radius_r[0]) * self.radius[0];
        p.radius_s = (spread(rng, self.radius_r[1]) * self.radius[1] - p.radius) / self.life as f32;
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
                self.start(n, rng);
            } else if frame > 0 && frame <= life {
                let p = self.parts[n];
                let at = apply(&self.matrix, [cos(p.turn) * p.radius, p.up, sin(p.turn) * p.radius, 0.0]);
                let pos: [f32; 3] = std::array::from_fn(|i| at[i] + self.pos[i]);
                let p = &mut self.parts[n];
                p.up += p.up_s;
                p.turn += p.turn_s;
                p.radius += p.radius_s;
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
            picture: Picture::General(PICTURE),
            mode: ADD,
            sprites,
            frames: vec![SpriteFrame { half: [1.0, 1.0], ..SpriteFrame::default() }],
        }
    }
}
