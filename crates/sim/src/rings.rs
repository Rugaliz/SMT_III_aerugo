//! Polygon rings (polygon effects of the ring kind): flat bands around the effect's point that widen or narrow, rise
//! and fade in and out, one after another (water ripples). Each ring is a strip of point pairs, its outer circle in one
//! colour and its inner circle in another.

use anyhow::{Result, ensure};

use crate::effects::{EffectMesh, cos, sin};
use crate::particles::{IDENTITY, M4, apply, f32_at, mul, rotation, spread, strip_mesh, to_float, u32_at};
use crate::rng::Rng;

/// The file's major kind and the ring kind; where the common block and (after it, by its size) the ring's settings are.
const POLYGONS: u32 = 2;
const RING: u32 = 1;
const BLOCK: usize = 16;
/// A ring waiting to start (each later ring waits `timing` frames more).
const WAITING: i32 = -0xFF_FFFF;
const TURN: f32 = 6.283_185_5;
/// A list's colour once set up.
const LIST_COLOR: u32 = 0x8080_8080;

/// One ring: its age, how much its radius changes each frame, its points (outer and inner in turn, the first pair
/// again at the end), how many are drawn, and its colour.
#[derive(Clone, Debug, PartialEq)]
struct Ring {
    frame: i32,
    spread: f32,
    points: Vec<[f32; 3]>,
    count: usize,
    color: u32,
}

/// A polygon ring effect: where it stands and its turn, its rings and their settings.
#[derive(Clone, Debug, PartialEq)]
pub struct PolygonRings {
    pos: [f32; 3],
    file_rot: M4,
    rot: M4,
    life: i32,
    mode: u16,
    abgr: u32,
    fade_in: i32,
    fade_out: i32,
    steps: u32,
    width: f32,
    radius: [f32; 2],
    radius_r: [f32; 2],
    up: f32,
    /// The colours of the outer and inner circles' points.
    colors: Vec<u32>,
    rings: Vec<Ring>,
    /// The lists' alpha is multiplied by this when not 0.
    pub alpha_ratio: f32,
}

impl PolygonRings {
    /// A polygon effect file (only the ring kind is ported).
    pub fn parse(d: &[u8]) -> Result<Self> {
        let (major, minor) = (u32_at(d, 0)?, u32_at(d, 4)?);
        ensure!(major == POLYGONS, "not a polygon effect");
        ensure!(minor == RING, "polygon effects of kind {minor} are not ported");
        let b = BLOCK;
        let number = u32_at(d, b + 16)? as usize;
        let life = u32_at(d, b + 20)? as i32;
        let s = b + u32_at(d, b + 24)? as usize;
        let mut file_rot = IDENTITY;
        for (r, row) in file_rot.iter_mut().enumerate() {
            for (c, v) in row.iter_mut().enumerate() {
                *v = f32_at(d, b + 32 + 4 * (4 * r + c))?;
            }
        }
        let f = |k: usize| f32_at(d, s + 4 * k);
        let timing = u32_at(d, s)? as i32;
        // At least three steps round; the strip holds a pair per step and the first pair again.
        let steps = u32_at(d, s + 4)?.max(3);
        let points = 2 * steps as usize + 2;
        let (edge_in, edge_out) = (u32_at(d, s + 44)?, u32_at(d, s + 52)?);
        let colors = (0..points).map(|i| if i % 2 == 0 { edge_out } else { edge_in }).collect();
        let rings = (0..number as i32)
            .map(|n| Ring {
                frame: WAITING.wrapping_sub(n.wrapping_mul(timing)),
                spread: 0.0,
                points: vec![[0.0; 3]; points],
                count: 0,
                color: LIST_COLOR,
            })
            .collect();
        Ok(Self {
            pos: [f32_at(d, b)?, f32_at(d, b + 4)?, f32_at(d, b + 8)?],
            file_rot,
            rot: file_rot,
            life,
            mode: u16::from_le_bytes([
                d.get(b + 102).copied().unwrap_or(0),
                d.get(b + 103).copied().unwrap_or(0),
            ]),
            abgr: u32_at(d, b + 96)?,
            fade_in: u32_at(d, b + 104)? as i32,
            fade_out: u32_at(d, b + 108)? as i32,
            steps,
            width: f(2)?,
            radius: [f(3)?, f(4)?],
            radius_r: [f(5)?, f(6)?],
            up: f(7)?,
            colors,
            rings,
            alpha_ratio: 0.0,
        })
    }

    /// Where the effect stands: position and rotation (a quaternion).
    pub fn place(&mut self, pos: [f32; 3], rot: [f32; 4]) {
        self.pos = pos;
        self.rot = mul(&self.file_rot, &rotation(rot));
    }

    /// The way out at step `k` round the circle, turned with the effect.
    fn way(&self, k: u32) -> [f32; 3] {
        let a = k as f32 * (TURN / self.steps as f32);
        let w = apply(&self.rot, [cos(a), 0.0, sin(a), 0.0]);
        [w[0], w[1], w[2]]
    }

    /// Start ring `n`: its radius from the start one to the end one over the life, its circles laid out.
    fn start(&mut self, n: usize, rng: &mut Rng) {
        let r_s = spread(rng, self.radius_r[0]) * self.radius[0];
        let r_e = spread(rng, self.radius_r[1]) * self.radius[1];
        let (life, width, pos) = (self.life, self.width, self.pos);
        let ways: Vec<[f32; 3]> = (0..self.steps).map(|k| self.way(k)).collect();
        let ring = &mut self.rings[n];
        ring.frame = 0;
        ring.spread = if life > 0 { (r_e - r_s) / life as f32 } else { r_e - r_s };
        ring.count = ring.points.len();
        for (k, w) in ways.iter().enumerate() {
            ring.points[2 * k + 1] = std::array::from_fn(|i| w[i] * r_s + pos[i]);
            ring.points[2 * k] = std::array::from_fn(|i| w[i] * (r_s + width) + pos[i]);
        }
        close(&mut ring.points);
    }

    /// One frame of ring `n`'s move: both circles out by its spread and up by the rise, turned with the effect.
    fn spread_ring(&mut self, n: usize) {
        let up = apply(&self.rot, [0.0, self.up, 0.0, 0.0]);
        let ways: Vec<[f32; 3]> = (0..self.steps).map(|k| self.way(k)).collect();
        let ring = &mut self.rings[n];
        ring.count = ring.points.len();
        for (k, w) in ways.iter().enumerate() {
            let m: [f32; 3] = std::array::from_fn(|i| w[i] * ring.spread + up[i]);
            for p in [2 * k, 2 * k + 1] {
                ring.points[p] = std::array::from_fn(|i| ring.points[p][i] + m[i]);
            }
        }
        close(&mut ring.points);
    }

    /// The effect's colour with its alpha at `frame` of `frames` of a fade.
    fn faded(&self, frame: i32, frames: i32) -> u32 {
        let v = if frame < frames { frame as f32 / frames as f32 } else { 1.0 };
        let c = to_float(self.abgr);
        let k = [1.0, 1.0, 1.0, v];
        (0..4).fold(0, |out, i| out | (((c[i] * k[i] * 128.0) as i32 as u32) & 0xFF) << (8 * i))
    }

    /// One tick: the rings start, fade, spread and (at their life's end) start over; their strips are drawn.
    pub fn draw(&mut self, rng: &mut Rng, out: &mut Vec<EffectMesh>) {
        for n in 0..self.rings.len() {
            if self.rings[n].frame == WAITING {
                self.start(n, rng);
            }
            let frame = self.rings[n].frame;
            if frame >= 0 {
                if frame < self.fade_in {
                    self.rings[n].color = self.faded(frame, self.fade_in);
                } else if frame <= self.life && self.life - self.fade_out <= frame {
                    self.rings[n].color = self.faded(self.life - frame, self.fade_out);
                }
                if self.rings[n].color & 0xFF00_0000 == 0 {
                    self.rings[n].count = 0;
                } else {
                    self.spread_ring(n);
                }
            }
            let mut next = frame + 1;
            if next >= self.life {
                // (The loop flag only counts rings done; they start over either way.)
                next = WAITING;
                self.rings[n].count = 0;
            }
            self.rings[n].frame = next;
        }
        for r in &self.rings {
            out.extend(strip_mesh(&r.points[..r.count], &self.colors, r.color, self.mode, self.alpha_ratio));
        }
    }
}

/// The strip's last pair repeats its first.
fn close(points: &mut [[f32; 3]]) {
    let n = points.len();
    if n >= 4 {
        points[n - 2] = points[0];
        points[n - 1] = points[1];
    }
}
