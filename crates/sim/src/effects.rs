//! Effects of events: timed parts placed around a point of the stage. The parts ported so far are lightning spheres: arcs
//! of bands that crawl around a centre, drawn as vertex-coloured meshes. Positions are in the original's units (y down).

mod inner;
mod led;
mod paths;
mod spells;

use std::collections::HashSet;

use crate::bolt_table::{BOLTS, SPHERES};
use crate::effect_files::{
    ArcParams, EffectFile, EffectPart, MODELS, PARTICLE_PART, PartPlace, Procedure, SphereParams,
    block_number, empty_file,
};
use crate::effect_screens::{Eye, Overlay, ScreenPart, is_screen};
use crate::flash::{self, Fades, FlashShape, fade_rate};
use crate::particles::{DEGREE, FrameBillboard, ParticleEffect, Picture, SpriteBatch, rotation, spread};
use crate::rings::{POLYGONS, PolygonRings};
use crate::rng::Rng;
use crate::scene::{quat_mul, quat_y};
use crate::whirl::{FUNNEL, GROWING_WHIRLWIND, OPENING_RING, OpeningRing, WHIRL_SPHERE, WHIRLWIND, Whirl};

/// Kinds of parts that hold a procedure, and the procedure of lightning spheres.
/// Pictures on a plane of their own.
const BOARD_PART: u16 = 5;
const PROCEDURE_PARTS: [u16; 2] = [4, 6];
/// Particle files that hold a part of another kind (which follows), and where it starts.
const WRAPPED: u32 = 4;
const WRAPPED_FROM: u32 = 16;
const SPHERE: u32 = 57;
/// Parts that are a frame-animated picture.
const PICTURE_PART: u16 = 1;
/// Parts that show a model (its number is its first block's).
const MODEL_PART: u16 = 3;
/// Lightning bolts, whose settings come from a built-in table.
const BOLT: u32 = 1;
/// A ring of three bands.
const BANDED_RING: u32 = 70;
/// The effect's reach, height and colour (scale 1 changes nothing).
const REACH: f32 = 100.0;
const HEIGHT: f32 = 100.0;
const COLOR: u32 = 0x8080_8080;
/// Heights of parts, in halves of the effect's height below its centre.
const HEIGHTS: [f32; 6] = [-1.0, 0.0, 1.0, 1.5, 0.0, 0.0];
/// Placements: straight above or below the centre (8, 10), and in front of it (0).
const STRAIGHT: [u8; 2] = [8, 10];
const IN_FRONT: u8 = 0;
/// A lightning sphere's colour and scale when made.
const SPHERE_COLOR: u32 = 0x8080_8080;
const SPHERE_SCALE: f32 = 1.0;
/// Bands: five points across (edge, border, centre, border, edge), a new band after so much alpha falls away.
const ACROSS: usize = 5;
const FADE_STEP: u32 = 0xE000_0000;
/// Largest random turn of a band's axis per point, and the reach of the random turns.
const AXIS_TURN: f32 = 1.308_996_9;
const SIDE_SPREAD: f32 = 0.2;
const TURN_SPREAD: f32 = 0.7;
const BEND_SPREAD: f32 = 0.4;
const RADIUS_SPREAD: f32 = 0.3;
/// Triangles between two rows of five points.
const FACE: [u32; 24] = [0, 1, 6, 0, 6, 5, 1, 2, 7, 1, 7, 6, 2, 3, 8, 2, 8, 7, 3, 4, 9, 3, 9, 8];
/// Normalizing leaves vectors this short at zero.
const SHORTEST: f32 = 1e-5;

/// While this event flag is set, effect bands are three times as opaque.
pub const OPAQUE_BANDS: i32 = 0xE81;
const OPAQUE_BANDS_ALPHA: f32 = 3.0;

/// Report an unported kind an effect met (procedure kinds below 1 << 16, part kinds + 1 above).
pub fn log_unported(k: u32) {
    match k >> 16 {
        0 => log::warn!("effect procedures of kind {k} are not ported"),
        part => log::warn!("effect parts of kind {} are not ported", part - 1),
    }
}

/// How the bands' alpha is scaled (0: not at all) with the flag on or off.
pub fn band_alpha(opaque: bool) -> f32 {
    if opaque { OPAQUE_BANDS_ALPHA } else { 0.0 }
}

/// A mesh an effect draws this tick: points (original units) with colours, triangles, and the material it uses.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EffectMesh {
    pub material: u16,
    pub positions: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    /// A picture laid over it, and where (from its lower left).
    pub picture: Option<Picture>,
    pub uvs: Vec<[f32; 2]>,
}

/// The original's sine and cosine (a polynomial over a quarter turn).
pub fn sin(x: f32) -> f32 {
    let t = x * 0.159_154_94;
    wave(t - t.trunc())
}

pub fn cos(x: f32) -> f32 {
    let t = (x + std::f32::consts::FRAC_PI_2) * 0.159_154_94;
    wave(t - t.trunc())
}

#[expect(clippy::approx_constant, reason = "the original's coefficient, one step below a quarter turn")]
fn wave(mut t: f32) -> f32 {
    if t > 0.5 {
        t -= 1.0;
    } else if t < -0.5 {
        t += 1.0;
    }
    if t > 0.25 {
        t = 0.5 - t;
    } else if t < -0.25 {
        t = -0.5 - t;
    }
    let u = t * 4.0;
    let u2 = u * u;
    let u5 = u2 * u * u2;
    let u7 = u5 * u2;
    u * 1.570_796_3
        + u2 * u * -0.645_963_7
        + u5 * 0.079_689_68
        + u7 * -0.004_673_765_5
        + u7 * u2 * 0.000_151_484_19
}

pub(crate) type V3 = [f32; 3];

pub(crate) fn add(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[i] + b[i])
}

pub(crate) fn sub(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[i] - b[i])
}

pub(crate) fn scaled(a: V3, s: f32) -> V3 {
    a.map(|v| v * s)
}

pub(crate) fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// `a` normalized (vectors too short to turn stay zero).
pub fn normalized_xyz(a: V3) -> V3 {
    normalized(a)
}

pub(crate) fn normalized(a: V3) -> V3 {
    let n = a.iter().map(|v| v * v).sum::<f32>().sqrt();
    if n > SHORTEST { scaled(a, 1.0 / n) } else { [0.0; 3] }
}

type M3 = [[f32; 3]; 3];

fn mul(a: &M3, b: &M3) -> M3 {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| a[r][k] * b[k][c]).sum()))
}

/// The original keeps rotations transposed and applies them transposed again.
fn apply_transposed(m: &M3, v: V3) -> V3 {
    std::array::from_fn(|i| (0..3).map(|j| m[j][i] * v[j]).sum())
}

/// Turn `v` by `angle` about `axis`.
pub fn turn_about(angle: f32, axis: V3, v: V3) -> V3 {
    let [x, y, z] = normalized(axis);
    let (s, c) = (sin(angle), cos(angle));
    let k = 1.0 - c;
    let m = [
        [(1.0 - x * x) * c + x * x, x * y * k + s * z, x * z * k - s * y],
        [x * y * k - s * z, (1.0 - y * y) * c + y * y, z * y * k + x * s],
        [x * z * k + s * y, z * y * k - x * s, (1.0 - z * z) * c + z * z],
    ];
    apply_transposed(&m, v)
}

/// Turn `v` about x, then y, then z.
pub(crate) fn turn_xyz(a: V3, v: V3) -> V3 {
    let (sx, cx, sy, cy, sz, cz) = (sin(a[0]), cos(a[0]), sin(a[1]), cos(a[1]), sin(a[2]), cos(a[2]));
    let mx = [[1.0, 0.0, 0.0], [0.0, cx, sx], [0.0, -sx, cx]];
    let my = [[cy, 0.0, -sy], [0.0, 1.0, 0.0], [sy, 0.0, cy]];
    let mz = [[cz, sz, 0.0], [-sz, cz, 0.0], [0.0, 0.0, 1.0]];
    apply_transposed(&mul(&mul(&mx, &my), &mz), v)
}

/// Turn `v` the opposite way of the rotation `q`.
pub(crate) fn turn_back(q: [f32; 4], v: V3) -> V3 {
    let (u, w) = ([-q[0], -q[1], -q[2]], q[3]);
    let t = scaled(cross(u, v), 2.0);
    add(add(v, scaled(t, w)), cross(u, t))
}

/// Colour helpers of the effects (colours are bytes red, green, blue, alpha in a little-endian word).
pub fn color_blend(a: u32, b: u32, rate: f32) -> u32 {
    if rate >= 1.0 {
        return b;
    }
    if rate <= 0.0 {
        return a;
    }
    let masks = [0xFF, 0xFF00, 0xFF_0000, 0xFF00_0000u32];
    masks.iter().fold(0, |out, &m| {
        let (x, y) = ((a & m) as f32, (b & m) as f32);
        out | ((x + (y - x) * rate) as u32 & m)
    })
}

pub fn color_multiply(a: u32, b: u32) -> u32 {
    let low =
        ((b >> 16 & 0xFF).wrapping_mul(a & 0xFF_0000) | (a & 0xFF).wrapping_mul(b & 0xFF)) >> 7 & 0xFF_00FF;
    let high = ((b >> 8 & 0xFF).wrapping_mul(a >> 8 & 0xFF) | (b >> 24).wrapping_mul(a >> 8 & 0xFF_0000))
        & 0xFF80_7F80;
    low | high.wrapping_mul(2)
}

fn channels(c: u32) -> [f32; 4] {
    std::array::from_fn(|i| (c >> (8 * i) & 0xFF) as f32)
}

/// The random numbers effects draw.
pub(crate) fn plus_minus(rng: &mut Rng) -> f32 {
    let f = rng.next_f32();
    (f - 0.5) + (f - 0.5)
}

/// One band's points (five per point along it) and their colours.
#[derive(Clone, Debug, Default, PartialEq)]
struct Band {
    count: usize,
    color: u32,
    points: Vec<V3>,
    colors: Vec<u32>,
}

/// One arc of a lightning sphere.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Arc {
    wait: u32,
    refresh: u32,
    dir: V3,
    axis: V3,
    rotate: f32,
    radius: f32,
    color: u32,
}

/// The arcs of a lightning sphere.
#[derive(Clone, Debug, PartialEq)]
struct Arcs {
    p: ArcParams,
    width: f32,
    height: f32,
    color: u32,
    arcs: Vec<Arc>,
    bands: Vec<Band>,
    /// Points of a band, and the alpha factor of the whole (0: none).
    points: usize,
    alpha: f32,
}

impl Arcs {
    fn new(p: ArcParams, alpha: f32) -> Self {
        let points = (usize::from(p.split) + 1) * ACROSS;
        let band = Band {
            count: 0,
            color: COLOR,
            points: vec![[0.0; 3]; points],
            colors: band_colors(arc_colors(&p), points),
        };
        Self {
            width: p.width,
            height: p.height,
            color: COLOR,
            arcs: vec![Arc::default(); p.number as usize],
            bands: vec![band; p.number as usize],
            points,
            alpha,
            p,
        }
    }

    /// Arcs of one band and one colour.
    fn thin(p: ArcParams, alpha: f32) -> Self {
        let c = p.color_border;
        Self::new(ArcParams { width_edge: 0.0, color_center: c, color_edge: c, ..p }, alpha)
    }

    fn set_scale(&mut self, s: f32) {
        (self.p.width, self.p.height) = (s * self.width, s * self.height);
    }

    fn start(&mut self, rng: &mut Rng, n: usize) {
        let p = &self.p;
        let a = &mut self.arcs[n];
        a.wait = rng.next_u32() % p.interval.max(1);
        a.refresh = rng.next_u32() % p.refresh.max(1) + 1;
        let x = plus_minus(rng);
        let z = plus_minus(rng);
        let mut dir = normalized([x, 0.0, z]);
        dir[1] = p.height * 0.5 * plus_minus(rng);
        a.dir = dir;
        let x = plus_minus(rng) * 0.5;
        let z = plus_minus(rng) * 0.5;
        a.axis = normalized([x, 1.0, z]);
        a.rotate = (plus_minus(rng) * BEND_SPREAD + 1.0) * p.refraction;
        a.color = COLOR;
        a.radius = (plus_minus(rng) * RADIUS_SPREAD + 1.0) * p.width * 0.5;
        let b = &mut self.bands[n];
        (b.count, b.color) = (0, COLOR);
    }

    fn refresh(&mut self, rng: &mut Rng, n: usize, view: V3) {
        let (p, a, b) = (&self.p, self.arcs[n], &mut self.bands[n]);
        b.count = self.points;
        let r = plus_minus(rng) * SIDE_SPREAD + 1.0;
        let border = r * p.width_border;
        let edge = r * p.width_edge + border;
        let mut d = [a.dir[0], 0.0, a.dir[2]];
        let base = [p.pos[0], p.pos[1] + a.dir[1], p.pos[2]];
        for i in 0..self.points / ACROSS {
            let at = add(base, scaled(d, a.radius));
            let angles = std::array::from_fn(|_| rng.next_f32() * AXIS_TURN);
            let axis = turn_xyz(angles, a.axis);
            let angle = (plus_minus(rng) * TURN_SPREAD + 1.0) * -a.rotate;
            let next = turn_about(angle, axis, d);
            let side = normalized(cross(sub(next, d), view));
            d = next;
            let (wb, we) = (scaled(side, border), scaled(side, edge));
            b.points[i * ACROSS..(i + 1) * ACROSS].copy_from_slice(&[
                add(at, we),
                add(at, wb),
                at,
                sub(at, wb),
                sub(at, we),
            ]);
        }
    }

    fn shift(&mut self, rng: &mut Rng, n: usize) {
        let a = &mut self.arcs[n];
        let angle = rng.next_f32() * a.rotate * 3.0;
        let d = turn_about(angle, a.axis, [a.dir[0], 0.0, a.dir[2]]);
        (a.dir[0], a.dir[2]) = (d[0], d[2]);
        let centre = [self.p.pos[0], self.p.pos[1], self.p.pos[2]];
        for v in &mut self.bands[n].points {
            *v = add(turn_about(angle, a.axis, sub(*v, centre)), centre);
        }
    }

    fn draw(&mut self, rng: &mut Rng, view: V3) -> Option<EffectMesh> {
        for n in 0..self.arcs.len() {
            let a = self.arcs[n];
            if a.wait != 0 {
                self.arcs[n].wait -= 1;
            } else if a.refresh != 0 {
                self.refresh(rng, n, view);
                self.shift(rng, n);
                self.arcs[n].refresh -= 1;
            } else if a.color & 0xFF00_0000 == 0 {
                self.start(rng, n);
            } else {
                self.arcs[n].color = a.color.wrapping_add(FADE_STEP);
                self.shift(rng, n);
            }
            self.bands[n].color = color_multiply(self.arcs[n].color, self.color);
        }
        self.mesh()
    }

    fn mesh(&self) -> Option<EffectMesh> {
        bands_mesh(&self.bands, self.p.blend, self.alpha)
    }
}

/// The mesh of bands in blend mode `blend`; `alpha` scales their alpha (0: not at all).
fn bands_mesh(bands: &[Band], blend: u32, alpha: f32) -> Option<EffectMesh> {
    {
        let mut m = EffectMesh { material: blend as u16, ..Default::default() };
        for b in bands {
            let faces = if b.count == 0 || b.color < 0x100_0000 { 0 } else { (b.count - ACROSS) / ACROSS };
            if faces == 0 {
                continue;
            }
            let mut tint = channels(b.color).map(|c| c / 128.0);
            if alpha != 0.0 {
                tint[3] *= alpha;
            }
            let base = m.positions.len() as u32;
            for (p, &c) in b.points.iter().zip(&b.colors).take(b.count) {
                let c = channels(c);
                m.positions.push(*p);
                let mut rgba = [
                    c[0] / 255.0 * tint[0],
                    c[1] / 255.0 * tint[1],
                    c[2] / 255.0 * tint[2],
                    c[3] / 128.0 * tint[3],
                ];
                rgba[3] = rgba[3].min(1.0);
                m.colors.push(rgba);
            }
            for f in 0..faces as u32 {
                m.indices.extend(FACE.iter().map(|i| base + i + f * ACROSS as u32));
            }
        }
        (!m.indices.is_empty()).then_some(m)
    }
}

/// The colours across and along a band: rgb of the edge, border and centre, alpha rising over the first half of the
/// points and falling over the second.
fn band_colors(cols: [u32; 3], points: usize) -> Vec<u32> {
    let half = ((points / ACROSS) >> 1) as u32;
    let mut out = vec![0; points];
    if half == 0 {
        return out;
    }
    let steps = cols.map(|c| (c & 0xFF00_0000) / half);
    let row = |alphas: [u32; 3]| {
        let c: [u32; 3] = std::array::from_fn(|i| alphas[i] & 0xFF00_0000 | cols[i] & 0xFF_FFFF);
        [c[0], c[1], c[2], c[1], c[0]]
    };
    let mut alphas = [0u32; 3];
    for i in 0..half as usize {
        out[i * ACROSS..(i + 1) * ACROSS].copy_from_slice(&row(alphas));
        alphas = std::array::from_fn(|k| alphas[k].wrapping_add(steps[k]));
    }
    let mut alphas = cols.map(|c| c & 0xFF00_0000);
    for i in half as usize..2 * half as usize {
        alphas = std::array::from_fn(|k| alphas[k].wrapping_sub(steps[k]));
        out[i * ACROSS..(i + 1) * ACROSS].copy_from_slice(&row(alphas));
    }
    out
}

/// A sphere's band colours: edge, border, centre.
fn arc_colors(p: &ArcParams) -> [u32; 3] {
    [p.color_edge, p.color_border, p.color_center]
}

/// Lightning bolts' settings: from one end to the other in `split` steps, bending by up to `refraction` across.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BoltParams {
    pub ends: [V3; 2],
    pub blend: u32,
    pub number: u32,
    pub life: u32,
    pub refraction: f32,
    pub interval: i32,
    pub refresh: i32,
    pub split: u16,
    pub width_border: f32,
    pub width_edge: f32,
    /// Edge, border, centre.
    pub colors: [u32; 3],
}

impl BoltParams {
    fn parse(d: &[u8], at: usize) -> Option<Self> {
        let u = |k: usize| Some(u32::from_le_bytes(d.get(at + 4 * k..at + 4 * k + 4)?.try_into().ok()?));
        let f = |k: usize| u(k).map(f32::from_bits);
        Some(Self {
            ends: [[f(0)?, f(1)?, f(2)?], [f(4)?, f(5)?, f(6)?]],
            blend: u(8)?,
            number: u(9)?,
            life: u(10)?,
            refraction: f(11)?,
            interval: (u(12)? as i32).max(1),
            refresh: (u(13)? as i32).max(1),
            split: u(14)? as u16,
            // (The middle's width is not used.)
            width_border: f(17)?,
            width_edge: f(19)?,
            colors: [u(20)?, u(18)?, u(16)?],
        })
    }
}

/// A bolt's random turn per step (radians), and the share of the refraction a new bend can lose.
const BOLT_TURN: f32 = 0.349_065_84;
const FULL_TURN: f32 = 6.283_185_5;
const BOLT_BEND_LOSS: f32 = 0.95;

/// One bolt's timing: ticks to wait, redraws left and colour.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct BoltTiming {
    wait: u32,
    refresh: u32,
    color: u32,
}

/// Lightning bolts between two ends that follow the part's position.
#[derive(Clone, Debug, PartialEq)]
struct Bolts {
    p: BoltParams,
    ends: [V3; 2],
    color: u32,
    frame: u32,
    bolts: Vec<BoltTiming>,
    bands: Vec<Band>,
    points: usize,
    alpha: f32,
}

impl Bolts {
    fn new(p: BoltParams, alpha: f32, rng: &mut Rng) -> Self {
        let points = usize::from(p.split) * 2 * ACROSS;
        let band = Band {
            count: 0,
            color: COLOR,
            points: vec![[0.0; 3]; points],
            colors: band_colors(p.colors, points),
        };
        let mut b = Self {
            p,
            ends: p.ends,
            color: COLOR,
            frame: 0,
            bolts: vec![BoltTiming::default(); p.number as usize],
            bands: vec![band; p.number as usize],
            points,
            alpha,
        };
        for n in 0..b.bolts.len() {
            b.start(rng, n);
        }
        b
    }

    fn start(&mut self, rng: &mut Rng, n: usize) {
        let wait = rng.next_u32() % self.p.interval as u32;
        let refresh = rng.next_u32() % self.p.refresh as u32 + 1;
        self.bolts[n] = BoltTiming { wait, refresh, color: COLOR };
    }

    /// The far end goes to `pos`; the near end keeps its offset from it.
    fn set_position(&mut self, pos: V3) {
        self.ends[0] = add(self.ends[0], sub(pos, self.ends[1]));
        self.ends[1] = pos;
    }

    /// A new shape for bolt `n`: steps from the near end to the far one, bending across the view by a sine of random
    /// phase whose height changes every half turn, each step turned at random about the view.
    fn refresh(&mut self, rng: &mut Rng, n: usize, view: V3) {
        let p = self.p;
        let b = &mut self.bands[n];
        b.count = self.points;
        let (border, edge) = (p.width_border, p.width_border + p.width_edge);
        let whole = sub(self.ends[1], self.ends[0]);
        let length = whole.iter().map(|v| v * v).sum::<f32>().sqrt();
        let dir = normalized(whole);
        let across = normalized(cross(view, dir));
        let mut phase = rng.next_f32() * FULL_TURN;
        let mut half_turns = phase - FULL_TURN;
        let mut refraction = p.refraction;
        let split = f32::from(p.split);
        let mut at = add(self.ends[0], scaled(across, sin(phase) * refraction));
        let step = length / split;
        let mut bend = sin(phase) * refraction;
        let way = add(scaled(dir, step), scaled(across, 0.0));
        let mut next = add(at, way);
        let mut ahead = normalized(way);
        let row = |c: V3, w: V3| {
            [
                add(c, scaled(w, edge)),
                add(c, scaled(w, border)),
                c,
                sub(c, scaled(w, border)),
                sub(c, scaled(w, edge)),
            ]
        };
        for i in 0..usize::from(p.split) {
            let side = normalized(cross(ahead, view));
            let k = i * 2 * ACROSS;
            b.points[k..k + ACROSS].copy_from_slice(&row(at, side));
            at = next;
            b.points[k + ACROSS..k + 2 * ACROSS].copy_from_slice(&row(at, side));
            let turn = std::f32::consts::PI / split * 4.0;
            half_turns += turn;
            phase += turn;
            if std::f32::consts::PI < half_turns {
                half_turns -= std::f32::consts::PI;
                refraction = (1.0 - rng.next_f32() * BOLT_BEND_LOSS) * p.refraction;
            }
            let now = sin(phase) * refraction;
            let way = add(scaled(dir, step), scaled(across, now - bend));
            let way = turn_about(plus_minus(rng) * BOLT_TURN, view, way);
            next = add(at, way);
            ahead = normalized(way);
            // The next step starts from this row's outer point on the side it bends away from, moved back across.
            let (from, shift) = if dot(normalized(sub(next, at)), side) < 0.0 {
                (b.points[k + 2 * ACROSS - 1], edge)
            } else {
                (b.points[k + ACROSS], -edge)
            };
            at = add(from, scaled(normalized(cross(ahead, view)), shift));
            bend = now;
        }
    }

    fn draw(&mut self, rng: &mut Rng, view: V3) -> Option<EffectMesh> {
        for n in 0..self.bolts.len() {
            let t = self.bolts[n];
            if t.wait != 0 {
                self.bolts[n].wait -= 1;
            } else if t.refresh != 0 {
                self.refresh(rng, n, view);
                self.bolts[n].refresh -= 1;
            } else if t.color & 0xFF00_0000 == 0 {
                if self.p.life == 0 || self.frame < self.p.life {
                    self.start(rng, n);
                    (self.bands[n].count, self.bands[n].color) = (0, COLOR);
                }
            } else {
                self.bolts[n].color = t.color.wrapping_add(FADE_STEP);
            }
            self.bands[n].color = color_multiply(self.bolts[n].color, self.color);
        }
        self.frame += 1;
        bands_mesh(&self.bands, self.p.blend, self.alpha)
    }
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A lightning sphere: arcs that fade in, grow from one radius to another and fade out.
#[derive(Clone, Debug, PartialEq)]
struct Sphere {
    scale: f32,
    p: SphereParams,
    pos: V3,
    color: u32,
    frame: i32,
    arcs: Arcs,
}

impl Sphere {
    fn new(p: SphereParams, alpha: f32) -> Self {
        let mut arcs = p.arcs;
        (arcs.width, arcs.height) = (p.radius_start as f32, p.radius_start as f32);
        Self {
            pos: [arcs.pos[0], arcs.pos[1], arcs.pos[2]],
            color: SPHERE_COLOR,
            frame: 0,
            arcs: Arcs::new(arcs, alpha),
            scale: SPHERE_SCALE,
            p,
        }
    }

    fn draw(&mut self, rng: &mut Rng, view: V3) -> Option<EffectMesh> {
        let p = &self.p;
        if self.frame > p.life {
            return None;
        }
        let rate = if self.frame < p.fade_in && p.fade_in != 0 {
            self.frame as f32 / p.fade_in as f32
        } else if p.fade_out < p.life - self.frame || p.fade_out == 0 {
            1.0
        } else {
            (p.life - self.frame) as f32 / p.fade_out as f32
        };
        self.arcs.color = color_blend(self.color & 0xFF_FFFF, self.color, rate);
        self.arcs.p.pos[..3].copy_from_slice(&self.pos);
        let start = p.radius_start as f32;
        let grown = (self.frame as f32 / p.life as f32) * (p.radius_end as f32 - start) + start;
        self.arcs.set_scale(grown / start * self.scale);
        let mesh = self.arcs.draw(rng, view);
        self.frame += 1;
        mesh
    }
}

/// A ring of three bands (edge, middle, edge) growing by itself, across the view or lying at an angle and turning.
#[derive(Clone, Debug, Default, PartialEq)]
struct Band3 {
    flat: bool,
    incline: f32,
    turn: f32,
    turn_speed: f32,
    turn_gain: f32,
    life: i32,
    fades: Fades,
    radius: f32,
    growth: f32,
    growth_gain: f32,
    steps: u32,
    blend: u32,
    widths: [f32; 3],
    colors: [u32; 3],
    pos: V3,
    scale: f32,
    color: u32,
    frame: i32,
}

impl Band3 {
    fn parse(d: &[u8], at: usize) -> Option<Self> {
        let u = |o: usize| Some(u32::from_le_bytes(d.get(at + o..at + o + 4)?.try_into().ok()?));
        let f = |o: usize| u(o).map(f32::from_bits);
        const DEGREE: f32 = 0.017_453_292;
        Some(Self {
            incline: f(0x10)? * DEGREE,
            turn: f(0x14)? * DEGREE,
            turn_speed: f(0x18)? * DEGREE,
            turn_gain: f(0x1C)?,
            flat: *d.get(at + 0x20)? != 0,
            life: u(0x24)? as i32,
            fades: Fades { fade_in: u(0x28)? as i32, fade_out: u(0x2C)? as i32 },
            radius: f(0x30)?,
            growth: f(0x34)?,
            growth_gain: f(0x38)?,
            steps: u(0x3C)?.max(3),
            blend: u(0x40)?,
            widths: [f(0x44)?, f(0x4C)?, f(0x54)?],
            colors: [u(0x48)?, u(0x50)?, u(0x58)?],
            scale: 1.0,
            color: COLOR,
            ..Self::default()
        })
    }

    /// One tick. `view`: from the camera to what it looks at.
    fn draw(&mut self, view: V3) -> Option<EffectMesh> {
        if self.life < self.frame {
            return None;
        }
        self.radius += self.growth;
        self.growth *= self.growth_gain;
        // Across the view: its plane is spanned by the ways across and up as the camera sees them.
        let (across, up) = if self.flat {
            let tilt =
                |v| turn_about(self.turn, [0.0, 1.0, 0.0], turn_about(self.incline, [0.0, 0.0, 1.0], v));
            let ways = (tilt([1.0, 0.0, 0.0]), tilt([0.0, 0.0, 1.0]));
            self.turn += self.turn_speed;
            self.turn_speed *= self.turn_gain;
            ways
        } else {
            let across = normalized(cross([0.0, 1.0, 0.0], view));
            (across, normalized(cross(view, across)))
        };
        let [a, b, c] = self.widths;
        let radii = [self.radius, self.radius + a, self.radius + a + b, self.radius + a + b + c];
        let rate = fade_rate(self.frame, self.life, self.fades);
        self.frame += 1;
        let tint = color_blend(self.color & 0xFF_FFFF, self.color, rate);
        let byte = |c: u32, i: u32| (c >> (8 * i) & 0xFF) as f32;
        let [edge_in, middle, edge_out] = self.colors;
        let mut mesh = EffectMesh { material: self.blend as u16, ..EffectMesh::default() };
        for k in 0..=self.steps {
            let angle = k as f32 * (std::f32::consts::TAU / self.steps as f32);
            let way = add(scaled(across, cos(angle)), scaled(up, sin(angle)));
            for (r, color) in radii.into_iter().zip([edge_in, middle, middle, edge_out]) {
                mesh.positions.push(add(self.pos, scaled(way, r * self.scale)));
                mesh.colors.push(std::array::from_fn(|i| {
                    let i = i as u32;
                    byte(color, i) / if i == 3 { 128.0 } else { 255.0 } * byte(tint, i) / 128.0
                }));
            }
        }
        for k in 0..self.steps {
            for b in 0..3 {
                let i = k * 4 + b;
                mesh.indices.extend([i, i + 1, i + 5, i, i + 5, i + 4]);
            }
        }
        Some(mesh)
    }
}

/// A unit an effect plays on: the middle of its body, half its height and its reach, how it is turned, the points of
/// its body by number, and how large effects are on it; the sides' middles, fronts and heights (the user's side, then
/// the targets'), and where the camera stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stand {
    pub middle: V3,
    pub half: f32,
    pub reach: f32,
    pub rot: [f32; 4],
    pub points: Vec<(u8, V3)>,
    pub scale: f32,
    pub sides: [Side; 2],
    pub eye: V3,
    /// From the camera to what it looks at.
    pub look: V3,
    /// Whether the unit stands on the player's side.
    pub player: bool,
    /// The way from the skill's user to the middle of its targets, about the vertical.
    pub aim: f32,
    /// The middle of the skill's user, and of the first it reaches.
    pub from: V3,
    pub first: V3,
}

/// A side of the battle as effects see it: its middle, its foremost depth, its middle and greatest height (y down), and
/// whether it is the player's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Side {
    pub middle: V3,
    pub front: f32,
    pub height: f32,
    pub top: f32,
    pub player: bool,
}

/// What a part is placed by when not its unit (0): the user's side, the targets' side, the stage, points of the unit's body.
const BY_USERS: u8 = 1;
const BY_TARGETS: u8 = 2;
const BY_STAGE: u8 = 3;
const BY_POINT: [u8; 2] = [4, 5];
/// The height that stands for the ground, the height and the way toward the camera, and the usual reach from a side and
/// from the stage's middle, whose heights are this far apart.
const GROUND: u8 = 5;
const TO_CAMERA: (u8, u8) = (4, 9);
const SIDE_REACH: f32 = 500.0;
const STAGE_REACH: f32 = 750.0;
const STAGE_HEIGHT: f32 = 250.0;

/// The way of direction `n`: eighths of a turn.
fn eighth(n: u8, depth: f32) -> V3 {
    let a = if n < 8 { f32::from(n) * std::f32::consts::FRAC_PI_4 } else { 0.0 };
    [sin(a) * depth, 0.0, cos(a) * depth]
}

impl Stand {
    /// Where a part goes, and how it is turned.
    pub fn place(&self, p: PartPlace) -> (V3, [f32; 4]) {
        let (own, turned) = ([0.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 0.0]);
        let side = |s: &Side| if s.player { own } else { turned };
        let at = match p.target {
            BY_USERS => self.by_side(&self.sides[0], p),
            BY_TARGETS => self.by_side(&self.sides[1], p),
            BY_STAGE => self.by_stage(p),
            t if BY_POINT.contains(&t) => {
                self.points.iter().find(|q| q.0 == p.height).map_or(self.middle, |q| q.1)
            }
            _ => self.by_unit(p),
        };
        let rot = match p.target {
            BY_USERS => side(&self.sides[0]),
            BY_TARGETS => side(&self.sides[1]),
            BY_STAGE => own,
            _ => half_turn_y(self.rot),
        };
        (at, rot)
    }

    fn by_unit(&self, p: PartPlace) -> V3 {
        let straight = STRAIGHT.contains(&p.direction);
        let reach = if p.radius == 0 { self.reach } else { p.radius as f32 };
        let [x, y, z] = self.middle;
        let y = if p.height == GROUND {
            if straight && p.radius != 0 { -reach } else { -1.0 }
        } else {
            let y = y - self.half * HEIGHTS.get(usize::from(p.height)).copied().unwrap_or(0.0);
            if straight && p.radius != 0 { y - reach } else { y }
        };
        if p.direction == TO_CAMERA.1 || p.height == TO_CAMERA.0 {
            let at = [x, y, z];
            return add(at, scaled(normalized(sub(self.eye, at)), reach.max(self.half)));
        }
        if straight {
            return [x, y, z];
        }
        let o = turn_back(self.rot, eighth(p.direction, 1.0));
        add([x, y, z], scaled(o, reach))
    }

    fn by_side(&self, s: &Side, p: PartPlace) -> V3 {
        let reach = if p.radius == 0 { SIDE_REACH } else { p.radius as f32 };
        let y = match p.height {
            2 => s.height,
            3 => s.top,
            GROUND if STRAIGHT.contains(&p.direction) && p.radius != 0 => -reach,
            GROUND => -1.0,
            _ => 0.0,
        };
        match p.direction {
            8 => [s.middle[0], y, s.front],
            10 => [s.middle[0], y, s.middle[2]],
            n => {
                let o = eighth(n, if s.player { 1.0 } else { -1.0 });
                add([s.middle[0], y, s.front], scaled(o, reach))
            }
        }
    }

    fn by_stage(&self, p: PartPlace) -> V3 {
        let straight = STRAIGHT.contains(&p.direction);
        let reach = if p.radius == 0 { STAGE_REACH } else { p.radius as f32 };
        if p.direction == TO_CAMERA.1 || p.height == TO_CAMERA.0 {
            // From the stage's middle, against the way the camera looks.
            return scaled(normalized(self.look), -STAGE_REACH);
        }
        let y = match p.height {
            GROUND if straight && p.radius != 0 => -reach,
            GROUND => -1.0,
            h => HEIGHTS.get(usize::from(h)).copied().unwrap_or(0.0) * STAGE_HEIGHT,
        };
        if straight {
            return [0.0, y, 0.0];
        }
        let o = eighth(p.direction, if self.player { 1.0 } else { -1.0 });
        [o[0] * reach, y, o[2] * reach]
    }
}

/// How large effects are on a unit: `fixed` for some bosses, else by its size, within bounds.
pub fn unit_scale(id: u16, width: f32, height: f32, scale: f32) -> f32 {
    match id {
        0x102 | 0x103 | 0x108 | 0x123..=0x125 | 0x141 | 0x158 => 3.0,
        0x112 => 2.7,
        _ => size_scale(width, height, scale),
    }
}

/// How large effects are on something of this size.
fn size_scale(width: f32, height: f32, scale: f32) -> f32 {
    ((height * 0.5 + width) * 0.5 * scale * 0.014_285_714).clamp(0.8, 2.0)
}

/// How large a changing demon's effects are, by its size alone.
pub fn demon_scale(id: usize) -> Option<f32> {
    crate::unit_visuals::VISUALS.get(id).map(|v| size_scale(v.size, v.height, v.scale))
}

/// A part of an effect on a unit made of separate files: its bytes, whether they are particles, where it goes, and the
/// first tick it is drawn.
#[derive(Clone, Debug)]
pub struct LooseEffect {
    pub data: Vec<u8>,
    pub particles: bool,
    pub place: PartPlace,
    pub from: i32,
}

/// The ticks a cut fades out over at its end.
const CUT_FADE: i32 = 6;

/// The colour of a cut's parts at tick `frame` of `end`.
fn cut_color(frame: i32, end: i32) -> u32 {
    if end <= frame || end == 0 {
        return COLOR & 0xFF_FFFF;
    }
    let v = if end < CUT_FADE {
        (end - frame) as f32 / end as f32
    } else if end - CUT_FADE < frame {
        (end - frame) as f32 / CUT_FADE as f32
    } else {
        1.0
    };
    ((128.0 * v) as u32) << 24 | COLOR & 0xFF_FFFF
}

/// What a part draws.
#[derive(Clone, Debug, PartialEq)]
enum Shape {
    Sphere(Sphere),
    Flash(FlashShape),
    Bolts(Bolts),
    Particles(Box<ParticleEffect>),
    Rings(PolygonRings),
    Board(Board),
    Breath(Box<Breath>),
    Screen(ScreenPart),
    Ring(Band3),
    Picture(FrameBillboard),
    Model(ModelPart),
    Whirl(Box<Whirl>),
    Opening(OpeningRing),
    /// A lightning sphere of a set size.
    Arcs(Arcs),
    Wedges(Wedges),
    Fires(Box<Fires>),
    Radiating(Box<Radiating>),
    /// A lightning sphere that grows.
    Swelling(Box<Swelling>),
    /// Bolts that strike all around.
    Storm(Vec<(V3, Bolts)>),
    Fireballs(Vec<spells::Fireball>),
    Cards(Box<spells::Cards>),
    Falling(spells::Falling),
    Needles(Box<spells::Needles>),
    Beam(spells::Beam),
    Aimed(Box<spells::Aimed>),
    /// Effects within the effect.
    Circling(Box<inner::Circling>),
    Rays(Box<inner::Rays>),
    Led(Box<inner::Led>),
    Inner(Box<inner::Inner>),
    /// Swings the stage's light, once.
    LightSwing(bool),
}

/// A model an effect shows: which of the effect's, its file once known, and its size.
#[derive(Clone, Debug, PartialEq)]
struct ModelPart {
    number: u32,
    prefab: Option<String>,
    scale: f32,
    /// Turned about the vertical by this much more.
    turn: f32,
}

/// A model an effect draws this tick.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectModel {
    /// The effect's number in the scene and the part's in the effect.
    pub key: (u32, usize),
    pub prefab: String,
    pub pos: V3,
    pub rot: [f32; 4],
    pub scale: f32,
    /// Red, green, blue, alpha in a little-endian word; 128 leaves the model as it is.
    pub color: u32,
}

/// What a part is drawn with: the random numbers, the way the camera looks, and where what it draws goes.
struct Canvas<'a> {
    rng: &'a mut Rng,
    order: &'a mut Rng,
    view: V3,
    out: &'a mut Vec<EffectMesh>,
    sprites: &'a mut Vec<SpriteBatch>,
    eye: &'a Eye,
    screen: &'a mut Overlay,
    models: &'a mut Vec<EffectModel>,
    /// The way to the targets (none: not a skill).
    aim: Option<f32>,
    /// Where the skill's user and the first it reaches stand.
    from: Option<V3>,
    first: Option<V3>,
}

impl Shape {
    /// One tick, as part `n` of its effect.
    fn draw(&mut self, (at, turned): (V3, [f32; 4]), color: u32, n: usize, c: &mut Canvas) {
        match self {
            Shape::Sphere(s) => {
                s.pos = at;
                s.color = color;
                c.out.extend(s.draw(c.rng, c.view));
            }
            Shape::Arcs(a) => {
                a.p.pos[..3].copy_from_slice(&at);
                a.color = color;
                c.out.extend(a.draw(c.rng, c.view));
            }
            Shape::Wedges(w) => {
                (w.pos, w.color) = (at, color);
                c.out.extend(w.draw(c.view));
            }
            Shape::Flash(f) => {
                f.pos = at;
                f.color = color;
                f.rot = turned;
                c.out.extend(f.draw(c.rng, c.view));
            }
            Shape::Bolts(b) => {
                b.set_position(at);
                b.color = color;
                c.out.extend(b.draw(c.rng, c.view));
            }
            Shape::Breath(b) => {
                if let Some((place, color)) = b.step(at, turned, color, c.aim) {
                    b.smoke.draw(place, color, n, c);
                }
            }
            Shape::Rings(r) => {
                r.place(at, turned);
                r.set_color(color);
                r.draw(c.rng, c.out);
            }
            Shape::Particles(p) => {
                p.place(at, turned);
                p.set_color(color);
                c.sprites.extend(p.draw((&mut *c.rng, &mut *c.order), c.view, c.out));
            }
            Shape::Picture(b) => {
                b.color = color;
                c.sprites.extend(b.draw(at));
            }
            Shape::Board(b) => {
                // (Only its own animation colours it.)
                let plane = if c.aim.is_some() {
                    board_plane((b.height, b.direction), turned, c.view)
                } else {
                    plane_of(turned)
                };
                c.sprites.extend(b.picture.draw(at).map(|s| SpriteBatch { plane: Some(plane), ..s }));
            }
            Shape::Model(m) => c.models.extend(m.prefab.clone().map(|prefab| EffectModel {
                key: (0, n),
                prefab,
                pos: at,
                rot: quat_mul(turned, quat_y(m.turn)),
                scale: m.scale,
                color,
            })),
            Shape::Screen(s) => s.draw(color, at, c.eye, c.screen),
            Shape::Whirl(w) => {
                (w.pos, w.rot, w.color) = (at, turned, color);
                c.out.extend(w.draw(c.rng));
            }
            Shape::Opening(r) => {
                (r.pos, r.rot, r.color) = (at, turned, color);
                c.out.extend(r.draw());
            }
            Shape::Ring(r) => {
                (r.pos, r.color) = (at, color);
                c.out.extend(r.draw(c.view));
            }
            Shape::Fires(f) => f.draw(at, turned, color, n, c),
            Shape::Radiating(r) => r.draw(at, turned, color, n, c),
            Shape::Swelling(s) => s.draw(at, color, c),
            Shape::Storm(bolts) => {
                for (from, b) in bolts {
                    b.set_position(add(at, *from));
                    b.color = color;
                    c.out.extend(b.draw(c.rng, c.view));
                }
            }
            Shape::Fireballs(f) => {
                for (k, f) in f.iter_mut().enumerate() {
                    f.draw(at, turned, color, (n, k), c);
                }
            }
            Shape::Cards(x) => x.draw(at, turned, color, n, c),
            Shape::Falling(x) => x.draw(at, color, n, c),
            Shape::Needles(x) => x.draw(at, color, c),
            Shape::Beam(x) => x.draw(at, color, c),
            Shape::Aimed(x) => x.draw(at, color, n, c),
            Shape::Circling(x) => x.draw(at, color, n, c),
            Shape::Rays(x) => x.draw(at, color, n, c),
            Shape::Led(x) => x.draw((at, turned), color, n, c),
            Shape::Inner(x) => x.draw((at, turned), color, n, c),
            Shape::LightSwing(done) => c.screen.swing |= !std::mem::replace(done, true),
        }
    }

    /// Make it `s` times as large.
    fn set_scale(&mut self, s: f32) {
        match self {
            Shape::Sphere(x) => x.scale = s,
            Shape::Arcs(x) => x.set_scale(s),
            Shape::Flash(x) => x.scale = s,
            Shape::Particles(x) => x.scale_by(s),
            Shape::Rings(x) => x.scale_by(s),
            Shape::Ring(x) => x.scale = s,
            Shape::Wedges(x) => x.scale = s,
            Shape::Picture(x) => x.scale = s,
            Shape::Board(b) => b.picture.scale = s,
            Shape::Model(x) => x.scale = s,
            Shape::Whirl(x) => x.scale = s,
            Shape::Opening(x) => x.scale = s,
            Shape::Radiating(x) => x.scale = s,
            Shape::Cards(x) => x.scale = s,
            Shape::Falling(x) => x.scale = s,
            Shape::Circling(x) => x.set_scale(s),
            Shape::Led(x) => x.set_scale(s),
            // (The original does nothing for a breath.)
            Shape::Breath(_)
            | Shape::Bolts(_)
            | Shape::Screen(_)
            | Shape::Fires(_)
            | Shape::Swelling(_)
            | Shape::Storm(_)
            | Shape::Fireballs(_)
            | Shape::Needles(_)
            | Shape::Beam(_)
            | Shape::Aimed(_)
            | Shape::Rays(_)
            | Shape::Inner(_)
            | Shape::LightSwing(_) => {}
        }
    }

    /// Give it its own pictures, by number.
    fn set_pictures(&mut self, file: &dyn Fn(u32) -> Picture) {
        match self {
            Shape::Particles(e) => {
                if let Some(n) = e.own_picture() {
                    e.set_picture(file(n));
                }
            }
            Shape::Whirl(w) => {
                if let Some(n) = w.own_picture() {
                    w.set_picture(file(n));
                }
            }
            Shape::Picture(b) | Shape::Board(Board { picture: b, .. }) => {
                b.set_pictures((0..b.picture_count()).map(file).collect())
            }
            Shape::Fires(f) => f.balls.iter_mut().flatten().for_each(|s| s.set_pictures(file)),
            Shape::Breath(b) => b.smoke.set_pictures(file),
            Shape::Radiating(r) => {
                r.rays.iter_mut().flat_map(|r| &mut r.feet).for_each(|s| s.set_pictures(file))
            }
            Shape::Fireballs(f) => f.iter_mut().for_each(|f| f.set_pictures(file)),
            Shape::Cards(x) => x.set_pictures(file),
            Shape::Aimed(x) => x.set_pictures(file),
            _ => self.inner_effects(|e| e.picture_parts(file)),
        }
    }

    /// Give it its models' files, by number.
    fn set_models(&mut self, file: &dyn Fn(u32) -> Option<String>) {
        match self {
            Shape::Model(m) => m.prefab = file(m.number),
            Shape::Fireballs(f) => f.iter_mut().for_each(|f| f.set_models(file)),
            Shape::Falling(x) => x.set_models(file),
            Shape::Aimed(x) => x.set_models(file),
            _ => {
                if let Shape::Led(x) = self {
                    x.set_model(file);
                }
                self.inner_effects(|e| e.model_parts(file));
            }
        }
    }

    fn inner_effects(&mut self, f: impl FnMut(&mut Effect)) {
        match self {
            Shape::Circling(x) => x.effects().for_each(f),
            Shape::Rays(x) => x.effects().for_each(f),
            Shape::Led(x) => x.effects().for_each(f),
            Shape::Inner(x) => std::iter::once(&mut x.effect).for_each(f),
            _ => {}
        }
    }
}

/// A picture laid on a plane instead of facing the camera.
#[derive(Clone, Debug, PartialEq)]
struct Board {
    picture: FrameBillboard,
    /// Which way it faces, by its part's height and direction.
    height: u8,
    direction: u8,
}

/// Heights and directions of boards that lie down.
const LYING: ([u8; 2], [u8; 2]) = ([3, 5], [8, 10]);

fn plane_of(q: [f32; 4]) -> [V3; 3] {
    let m = rotation(q);
    std::array::from_fn(|i| [m[i][0], m[i][1], m[i][2]])
}

fn times(a: [V3; 3], b: [V3; 3]) -> [V3; 3] {
    a.map(|r| std::array::from_fn(|k| (0..3).map(|j| r[j] * b[j][k]).sum()))
}

/// The rows in space of a board of an effect turned by `turned`: it stands, lies, or faces along the camera's `view`.
fn board_plane((height, direction): (u8, u8), turned: [f32; 4], view: V3) -> [V3; 3] {
    let facing = if direction == TO_CAMERA.1 || height == TO_CAMERA.0 {
        let f = normalized(view);
        let up = normalized(sub([0.0, 1.0, 0.0], scaled(f, f[1])));
        let right = [up[1] * f[2] - up[2] * f[1], up[2] * f[0] - up[0] * f[2], up[0] * f[1] - up[1] * f[0]];
        std::array::from_fn(|i| [right[i], up[i], f[i]])
    } else {
        let [z, _, x] = eighth(direction, 1.0);
        let (s, c) =
            if LYING.0.contains(&height) || LYING.1.contains(&direction) { (1.0, 0.0) } else { (0.0, 1.0) };
        times([[x, 0.0, z], [0.0, 1.0, 0.0], [-z, 0.0, x]], [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]])
    };
    times(plane_of(turned), facing)
}

/// A breath: smoke that turns to face the targets, waits, sweeps across an angle, and fades.
#[derive(Clone, Debug, PartialEq)]
struct Breath {
    smoke: Shape,
    start: i32,
    life: i32,
    fade: i32,
    /// How far ahead of its place the smoke stands.
    reach: f32,
    /// The way it goes now (about the vertical), and how fast that turns.
    way: f32,
    speed: f32,
    frame: i32,
}

impl Breath {
    fn parse(
        d: &[u8],
        at: usize,
        records: &[[u32; 3]],
        rng: &mut Rng,
        unported: &mut HashSet<u32>,
    ) -> Option<Self> {
        let p = at + records.first()?[1] as usize + 16;
        let word = |k: usize| Some(u32::from_le_bytes(d.get(p + 4 * k..p + 4 * k + 4)?.try_into().ok()?));
        let (int, float) = (|k| word(k).map(|v| v as i32), |k| word(k).map(f32::from_bits));
        let part = EffectPart {
            kind: PARTICLE_PART,
            offset: at as u32 + records.get(1)?[1],
            ..EffectPart::default()
        };
        let (start, life, fade) = (int(0)?, int(1)?, int(2)?);
        let angle = float(3)? * DEGREE;
        Some(Self {
            smoke: shape(d, &part, 0.0, rng, unported)?,
            start,
            life,
            fade,
            reach: float(4)?,
            way: -angle * 0.5,
            speed: angle / (life - (fade >> 1) - start) as f32,
            frame: 0,
        })
    }

    /// This tick's place, turn and colour of the smoke (none: over).
    fn step(
        &mut self,
        at: V3,
        turned: [f32; 4],
        color: u32,
        aim: Option<f32>,
    ) -> Option<((V3, [f32; 4]), u32)> {
        if self.frame > self.life + self.fade {
            return None;
        }
        if self.frame == 0 {
            self.way += aim.unwrap_or(0.0);
        }
        // Its place is turned with the effect, the smoke itself is not.
        let m = rotation(turned);
        let ahead = [self.way.sin(), 0.0, self.way.cos()];
        let ahead: V3 = std::array::from_fn(|i| (0..3).map(|k| m[i][k] * ahead[k]).sum());
        // (The place follows the turn a tick later.)
        if self.frame > self.start {
            self.way += self.speed;
        }
        let left = self.life + self.fade - self.frame;
        let color = if left <= self.fade && self.fade != 0 {
            let alpha = (color >> 24) as f32 * (left as f32 / self.fade as f32);
            color & 0xFF_FFFF | (alpha as u32) << 24
        } else {
            color
        };
        let half = self.way * 0.5;
        self.frame += 1;
        Some(((add(at, scaled(ahead, self.reach)), [0.0, half.sin(), 0.0, half.cos()]), color))
    }
}

/// A lightning sphere that grows, stays, and grows once more as it fades.
#[derive(Clone, Debug, PartialEq)]
struct Swelling {
    arcs: Arcs,
    /// The ticks it grows for and how large it starts and by how much it grows; when it grows again, likewise; and how many
    /// ticks it takes to fade from there.
    grows: (i32, f32, f32),
    again: (i32, f32, f32),
    fades: i32,
    frame: i32,
}

/// How long the second growth takes.
const AGAIN: i32 = 15;

impl Swelling {
    fn new(greater: bool) -> Self {
        let p = ArcParams {
            blend: 2,
            number: 8,
            repeat: 1,
            width: if greater { 1150.0 } else { 250.0 },
            height: if greater { 1150.0 } else { 250.0 },
            refraction: 0.15,
            interval: 8,
            refresh: 8,
            split: 13,
            width_center: 2.555,
            color_center: 0xFFFF_FFFF,
            width_border: if greater { 1.025 } else { 0.775 },
            color_border: 0xE1FF_5640,
            width_edge: if greater { 4.75 } else { 4.25 },
            color_edge: 0x0080_2000,
            ..ArcParams::default()
        };
        let (grows, again, fades) = if greater {
            ((45, 200.0, 950.0), (60, 1050.0, 150.0), 15)
        } else {
            ((30, 100.0, 150.0), (45, 250.0, 150.0), 35)
        };
        Self { arcs: Arcs::new(p, 0.0), grows, again, fades, frame: 0 }
    }

    fn draw(&mut self, at: V3, color: u32, c: &mut Canvas) {
        let n = self.frame;
        self.frame += 1;
        let (ticks, from, by) = self.grows;
        let (start, large, more) = self.again;
        let size = if n <= ticks {
            Some(n as f32 / ticks as f32 * by + from)
        } else if (start..=start + AGAIN).contains(&n) {
            Some((n - start) as f32 / AGAIN as f32 * more + large)
        } else {
            None
        };
        if let Some(s) = size {
            (self.arcs.p.width, self.arcs.p.height) = (s, s);
        }
        self.arcs.p.pos[..3].copy_from_slice(&at);
        self.arcs.color =
            if n >= start { color_blend(color, 0, (n - start) as f32 / self.fades as f32) } else { color };
        c.out.extend(self.arcs.draw(c.rng, c.view));
    }
}

/// Storms of bolts that rise from around a point and lean outward: how many, how far apart two and two stand around it, how
/// far from it along and across, the most they lean beyond the least, and how often they are drawn anew.
struct StormKind {
    number: usize,
    step: f32,
    reach: [f32; 2],
    lean: f32,
    interval: i32,
    refresh: i32,
}

/// The least a bolt leans, and how high it is at most.
const LEAST_LEAN: f32 = 0.087_266_46;
const BOLT_HEIGHT: f32 = 500.0;
/// Bolts shorter than this have fewer, smaller bends.
const SHORT_BOLT: f32 = 300.0;

fn storm(kind: u32, alpha: f32, rng: &mut Rng) -> Option<Vec<(V3, Bolts)>> {
    let sixth = std::f32::consts::FRAC_PI_3;
    let k = match kind {
        21 => StormKind {
            number: 12,
            step: sixth,
            reach: [100.0; 2],
            lean: 0.872_664_63,
            interval: 4,
            refresh: 10,
        },
        22 => StormKind {
            number: 30,
            step: 0.418_879_06,
            reach: [500.0, 250.0],
            lean: 0.959_931_1,
            interval: 4,
            refresh: 10,
        },
        23 => StormKind {
            number: 12,
            step: sixth,
            reach: [100.0; 2],
            lean: 0.959_931_1,
            interval: 1,
            refresh: 3,
        },
        _ => return None,
    };
    let mut out = Vec::with_capacity(k.number);
    let (mut turn, mut way) = (0.0f32, [0.0f32; 2]);
    for n in 0..k.number {
        if n % 2 == 0 {
            way = [cos(turn), sin(turn)];
            turn += k.step;
        }
        let width = spread(rng, 0.5);
        let foot = if kind == 22 {
            let x = spread(rng, 0.25) * k.reach[0] * way[0];
            [x, 0.0, spread(rng, 0.25) * k.reach[1] * way[1]]
        } else {
            let far = spread(rng, 0.25);
            [way[0] * far * k.reach[0], 0.0, way[1] * far * k.reach[1]]
        };
        let lean = rng.next_f32() * k.lean + LEAST_LEAN;
        let height = spread(rng, 0.65) * BOLT_HEIGHT;
        let top = turn_about(-lean, [way[1], 0.0, -way[0]], [0.0, -height, 0.0]);
        let (refraction, split) = if height < SHORT_BOLT {
            (plus_minus(rng) * 2.5 + 5.0, rng.next_u32() % 5 + 5)
        } else {
            (plus_minus(rng) * 5.0 + 10.0, rng.next_u32() % 6 + 15)
        };
        let p = BoltParams {
            ends: [[top[0] + foot[0], top[1], top[2] + foot[2]], foot],
            blend: 2,
            number: 1,
            life: 1,
            refraction,
            interval: k.interval,
            refresh: k.refresh,
            split: split as u16,
            width_border: width * 1.25,
            width_edge: width * 12.5,
            colors: [0x0080_2000, 0xFF80_2020, 0xFFFF_FFFF],
        };
        out.push((foot, Bolts::new(p, alpha, rng)));
    }
    Some(out)
}

/// Fireballs one after another, each of parts that start one after another, set out across the view.
#[derive(Clone, Debug, PartialEq)]
struct Fires {
    offsets: [[f32; 2]; 3],
    starts: [i32; 3],
    times: [i32; 7],
    balls: [Vec<Shape>; 3],
    frame: i32,
}

impl Fires {
    fn parse(
        d: &[u8],
        at: usize,
        records: &[[u32; 3]],
        rng: &mut Rng,
        unported: &mut HashSet<u32>,
    ) -> Option<Self> {
        let p = at + records.first()?[1] as usize + 16;
        let word = |k: usize| Some(u32::from_le_bytes(d.get(p + 4 * k..p + 4 * k + 4)?.try_into().ok()?));
        let mut ball = Vec::new();
        for r in records.get(1..8)? {
            let part = EffectPart { kind: PARTICLE_PART, offset: at as u32 + r[1], ..EffectPart::default() };
            ball.push(shape(d, &part, 0.0, rng, unported)?);
        }
        let mut f = Self {
            offsets: [[0.0; 2]; 3],
            starts: [0; 3],
            times: [0; 7],
            balls: [ball.clone(), ball.clone(), ball],
            frame: 0,
        };
        for n in 0..3 {
            f.offsets[n] = [f32::from_bits(word(2 * n)?), f32::from_bits(word(2 * n + 1)?)];
            f.starts[n] = word(6 + n)? as i32;
        }
        for n in 0..7 {
            f.times[n] = word(9 + n)? as i32;
        }
        Some(f)
    }

    fn draw(&mut self, at: V3, turned: [f32; 4], color: u32, n: usize, c: &mut Canvas) {
        // Across the view and down it.
        let ahead = normalized(c.view);
        let across = normalized(cross([0.0, 1.0, 0.0], ahead));
        let down = cross(ahead, across);
        for (k, ball) in self.balls.iter_mut().enumerate() {
            let [x, y] = self.offsets[k];
            let at = add(at, add(scaled(across, x), scaled(down, y)));
            for (part, time) in ball.iter_mut().zip(self.times) {
                if self.starts[k] + time <= self.frame {
                    part.draw((at, turned), color, n, c);
                }
            }
        }
        self.frame += 1;
    }
}

/// One of the bolts that stand in a circle: its age, how far out and which way it stands, and what plays at its foot.
#[derive(Clone, Debug, PartialEq)]
struct Ray {
    bolts: Bolts,
    feet: Vec<Shape>,
    frame: i32,
    reach: f32,
    growth: f32,
    angle: f32,
    turn: f32,
}

/// Bolts from a circle on the ground up and outward, turning about its middle.
#[derive(Clone, Debug, PartialEq)]
struct Radiating {
    repeat: bool,
    life: i32,
    wait: i32,
    fades: Fades,
    /// How far out they stand at first and in the end, and how much of each is random; how fast they turn, how that
    /// changes, and how much of it is random.
    reach: [f32; 4],
    turn: [f32; 3],
    lean: [f32; 2],
    height: f32,
    rays: Vec<Ray>,
    scale: f32,
}

impl Radiating {
    fn parse(
        d: &[u8],
        at: usize,
        records: &[[u32; 3]],
        rng: &mut Rng,
        unported: &mut HashSet<u32>,
    ) -> Option<Self> {
        let p = at + records.first()?[1] as usize;
        let u = |o: usize| Some(u32::from_le_bytes(d.get(p + o..p + o + 4)?.try_into().ok()?));
        let i = |o: usize| u(o).map(|v| v as i32);
        let f = |o: usize| u(o).map(f32::from_bits);
        let bolt = BoltParams::parse(d, p + 0x90)?;
        let mut feet = Vec::new();
        for (k, r) in records.get(1..5)?.iter().enumerate().filter(|(k, _)| d.get(p + 0x8C + k) != Some(&0)) {
            let kind = if k < 2 { PARTICLE_PART } else { PROCEDURE_PARTS[1] };
            let part = EffectPart { kind, offset: at as u32 + r[1], ..EffectPart::default() };
            feet.extend(shape(d, &part, 0.0, rng, unported));
        }
        let number = u(0x58)?;
        let rays = (0..number).map(|_| Ray {
            bolts: Bolts::new(bolt, 0.0, rng),
            feet: feet.clone(),
            frame: 0,
            reach: 0.0,
            growth: 0.0,
            angle: 0.0,
            turn: 0.0,
        });
        Some(Self {
            rays: rays.collect(),
            repeat: *d.get(p + 0x50)? != 0,
            life: i(0x54)?,
            wait: i(0x5C)?,
            fades: Fades { fade_in: i(0x60)?, fade_out: i(0x64)? },
            reach: [f(0x68)?, f(0x6C)?, f(0x70)?, f(0x74)?],
            turn: [f(0x78)?, f(0x7C)?, f(0x80)?],
            lean: [f(0x84)?, f(0x88)?],
            height: bolt.ends[0][1],
            scale: 1.0,
        })
    }

    fn draw(&mut self, at: V3, turned: [f32; 4], color: u32, n: usize, c: &mut Canvas) {
        if self.life == 0 {
            return;
        }
        let number = self.rays.len() as f32;
        for (k, r) in self.rays.iter_mut().enumerate() {
            if self.life < r.frame {
                continue;
            }
            if r.frame == 0 {
                if 0 < self.wait {
                    r.frame = -((c.rng.next_u32() % self.wait as u32) as i32);
                }
                let [from, to, from_random, to_random] = self.reach;
                r.reach = spread(c.rng, from_random) * from * self.scale;
                r.growth = (spread(c.rng, to_random) * to * self.scale - r.reach) / self.life as f32;
                r.angle = FULL_TURN / number * k as f32;
                r.turn = spread(c.rng, self.turn[2]) * self.turn[0];
            }
            let t = r.frame;
            if 0 <= t {
                let (x, z) = (cos(r.angle), sin(r.angle));
                let foot = add(at, [r.reach * x, 0.0, r.reach * z]);
                r.reach += r.growth;
                r.angle += r.turn;
                r.turn *= self.turn[1];
                let lean = t as f32 / self.life as f32 * (self.lean[1] - self.lean[0]) + self.lean[0];
                let way = normalized([lean * x, 1.0 - lean.abs(), lean * z]);
                r.bolts.ends = [add(foot, scaled(way, self.height)), foot];
                let color = color_blend(color & 0xFF_FFFF, color, fade_rate(t, self.life, self.fades));
                r.bolts.color = color;
                c.out.extend(r.bolts.draw(c.rng, c.view));
                for s in &mut r.feet {
                    s.draw((foot, turned), color, n, c);
                }
            }
            r.frame = if self.repeat && self.life <= r.frame { 0 } else { r.frame + 1 };
        }
    }
}

/// Wedges side by side about the view that grow by themselves, clear at the rim.
#[derive(Clone, Debug, PartialEq)]
struct Wedges {
    number: u32,
    repeat: bool,
    life: i32,
    fades: Fades,
    colors: [u32; 2],
    /// The reach at first, what it grows by, and what that is multiplied by each tick.
    grow: [f32; 3],
    blend: u32,
    now: [f32; 2],
    frame: i32,
    pos: V3,
    color: u32,
    scale: f32,
}

impl Wedges {
    fn parse(d: &[u8], at: usize) -> Option<Self> {
        let u = |o: usize| Some(u32::from_le_bytes(d.get(at + o..at + o + 4)?.try_into().ok()?));
        let i = |o: usize| u(o).map(|v| v as i32);
        let f = |o: usize| u(o).map(f32::from_bits);
        Some(Self {
            number: u(0x10)?,
            repeat: *d.get(at + 0x14)? != 0,
            life: i(0x18)?,
            fades: Fades { fade_in: i(0x1C)?, fade_out: i(0x20)? },
            colors: [u(0x24)?, u(0x28)?],
            grow: [f(0x2C)?, f(0x30)?, f(0x34)?],
            blend: u(0x38)?,
            now: [0.0; 2],
            frame: 0,
            pos: [0.0; 3],
            color: COLOR,
            scale: 1.0,
        })
    }

    fn draw(&mut self, view: V3) -> Option<EffectMesh> {
        let t = self.frame;
        if self.life < t {
            return None;
        }
        self.frame = if t == self.life && self.repeat { 0 } else { t + 1 };
        if t == 0 {
            self.now = [self.grow[0], self.grow[1]];
            return None;
        }
        self.now = [self.now[0] + self.now[1], self.now[1] * self.grow[2]];
        let shown = color_multiply(color_blend(0, COLOR, fade_rate(t, self.life, self.fades)), self.color);
        let [middle, rim] = self.colors;
        let (middle, rim) =
            (color_multiply(middle | 0xFF00_0000, shown), color_multiply(rim & 0xFF_FFFF, shown));
        let rgba = |c: u32| {
            let c = channels(c);
            [c[0] / 255.0, c[1] / 255.0, c[2] / 255.0, c[3] / 128.0]
        };
        let view = normalized(view);
        let way = normalized(cross([0.0, 1.0, 0.0], view));
        let step = FULL_TURN / self.number as f32;
        let mut m = EffectMesh { material: self.blend as u16, ..EffectMesh::default() };
        for k in 0..self.number {
            let edge = |a: f32| add(self.pos, scaled(turn_about(a, view, way), self.now[0] * self.scale));
            m.positions.extend([edge(k as f32 * step), edge(k as f32 * step + step), self.pos]);
            m.colors.extend([rgba(rim), rgba(rim), rgba(middle)]);
            m.indices.extend([3 * k, 3 * k + 1, 3 * k + 2]);
        }
        Some(m)
    }
}

/// One part of an effect.
#[derive(Clone, Debug, PartialEq)]
struct Part {
    /// Drawn after this tick.
    timing: i64,
    place: PartPlace,
    shape: Option<Shape>,
}

/// An effect placed at a point of the stage.
#[derive(Clone, Debug, PartialEq)]
pub struct Effect {
    pub name: String,
    centre: V3,
    rot: [f32; 4],
    frame: u32,
    parts: Vec<Part>,
    /// The unit it plays on, if one, and the tick by which its cut has faded (0: it does not).
    pub stand: Option<Stand>,
    end: i32,
    /// Whether sizes follow the unit's.
    scaled: bool,
}

impl Effect {
    /// The effect of `cut` of file `d`, at a centre turned by a rotation; `alpha` scales the bands' alpha (0: not
    /// at all). Unported part kinds are added to `unported`.
    pub fn new(
        name: &str,
        d: &[u8],
        cut: u8,
        (centre, rot): (V3, [f32; 4]),
        alpha: f32,
        rng: &mut Rng,
        unported: &mut HashSet<u32>,
    ) -> Self {
        let parts = match EffectFile::parse(d) {
            Ok(f) => f.cuts[usize::from(cut > 1)].clone(),
            Err(e) => {
                log::warn!("effect {name}: {e:#}");
                Vec::new()
            }
        };
        let parts = parts.iter().map(|p| Part {
            timing: p.timing.into(),
            place: p.place,
            shape: shape(d, p, alpha, rng, unported),
        });
        Self {
            name: name.to_owned(),
            centre,
            rot,
            frame: 0,
            parts: parts.collect(),
            stand: None,
            end: 0,
            scaled: false,
        }
    }

    /// Cut `cut` of file `d` played on a unit.
    pub fn on_unit(
        name: &str,
        d: &[u8],
        cut: u8,
        stand: Stand,
        rng: &mut Rng,
        unported: &mut HashSet<u32>,
    ) -> Self {
        let mut e = Self::new(name, d, cut, ([0.0; 3], [0.0; 4]), 0.0, rng, unported);
        if let Ok(f) = EffectFile::parse(d) {
            let i = usize::from(cut > 1);
            (e.end, e.scaled) = (f.draws[i], f.scaled[i]);
        }
        e.stand_on(stand);
        e
    }

    /// An effect on a unit put together from separate files.
    pub fn of_parts(
        name: &str,
        parts: Vec<LooseEffect>,
        stand: Stand,
        rng: &mut Rng,
        unported: &mut HashSet<u32>,
    ) -> Self {
        let mut e = Self::new(name, &empty_file(), 0, ([0.0; 3], [0.0; 4]), 0.0, rng, unported);
        for p in parts {
            let kind = if p.particles { PARTICLE_PART } else { PROCEDURE_PARTS[1] };
            let part = EffectPart { kind, place: p.place, ..EffectPart::default() };
            let shape = shape(&p.data, &part, 0.0, rng, unported);
            e.parts.push(Part { timing: i64::from(p.from) - 1, place: p.place, shape });
        }
        e.stand_on(stand);
        e
    }

    /// Make all its parts `s` times as large.
    pub fn set_scale(&mut self, s: f32) {
        for x in self.parts.iter_mut().filter_map(|p| p.shape.as_mut()) {
            x.set_scale(s);
        }
    }

    fn stand_on(&mut self, stand: Stand) {
        for p in self.parts.iter_mut().filter(|p| self.scaled && matches!(p.place.target, 0 | 4)) {
            if let Some(x) = &mut p.shape {
                x.set_scale(stand.scale);
            }
        }
        self.stand = Some(stand);
    }

    /// Give the particles that use pictures of the effect's own their files, by number.
    pub fn set_pictures(&mut self, file: impl Fn(u32) -> Picture) {
        self.picture_parts(&file);
    }

    fn picture_parts(&mut self, file: &dyn Fn(u32) -> Picture) {
        self.parts.iter_mut().filter_map(|p| p.shape.as_mut()).for_each(|s| s.set_pictures(file));
    }

    fn model_parts(&mut self, file: &dyn Fn(u32) -> Option<String>) {
        self.parts.iter_mut().filter_map(|p| p.shape.as_mut()).for_each(|s| s.set_models(file));
    }

    /// Give the parts that show a model their files, by number (none: nothing is shown).
    pub fn set_models(&mut self, file: impl Fn(u32) -> Option<String>, unported: &mut HashSet<u32>) {
        self.model_parts(&file);
        unported.remove(&part_kind(MODEL_PART));
    }

    /// Move the effect's centre and turn it.
    pub fn place_at(&mut self, centre: V3, rot: [f32; 4]) {
        (self.centre, self.rot) = (centre, rot);
    }

    /// Draw this tick's parts. `view`: from the camera to what it looks at; `order` times the particles' starts.
    pub fn draw(
        &mut self,
        (rng, order): (&mut Rng, &mut Rng),
        view: V3,
        out: &mut Vec<EffectMesh>,
        sprites: &mut Vec<SpriteBatch>,
        (eye, screen, models): (&Eye, &mut Overlay, &mut Vec<EffectModel>),
    ) {
        // Parts are turned as the effect, half a turn about y.
        let color = if self.end > 0 { cut_color(self.frame as i32, self.end) } else { COLOR };
        let stand = self.stand.as_ref();
        let (aim, from, first) = (stand.map(|s| s.aim), stand.map(|s| s.from), stand.map(|s| s.first));
        let mut c = Canvas { rng, order, view, out, sprites, eye, screen, models, aim, from, first };
        self.draw_on(color, 0, &mut c);
    }

    /// Draw this tick's parts in `color`, numbered from `base` on.
    fn draw_on(&mut self, color: u32, base: usize, c: &mut Canvas) {
        for (n, part) in self.parts.iter_mut().enumerate() {
            if part.timing >= i64::from(self.frame) {
                continue;
            }
            let (at, turned) = match &self.stand {
                Some(s) => s.place(part.place),
                None => match place(self.centre, self.rot, part.place) {
                    Some(at) => (at, half_turn_y(self.rot)),
                    None => continue,
                },
            };
            if let Some(s) = &mut part.shape {
                s.draw((at, turned), color, base + n, c);
            }
        }
        self.frame += 1;
    }
}

/// `q` times half a turn about y (x, y, z, w).
fn half_turn_y(q: [f32; 4]) -> [f32; 4] {
    [-q[2], q[3], q[0], -q[1]]
}

/// How an unported kind of part is told from an unported procedure.
fn part_kind(kind: u16) -> u32 {
    (u32::from(kind) + 1) << 16
}

fn shape(d: &[u8], p: &EffectPart, alpha: f32, rng: &mut Rng, unported: &mut HashSet<u32>) -> Option<Shape> {
    if p.kind == PARTICLE_PART {
        let data = d.get(p.offset as usize..).unwrap_or_default();
        if data.get(..4) == Some(&WRAPPED.to_le_bytes()[..]) {
            // Another kind of part, in a particle file.
            let kind = u16::from_le_bytes(data.get(4..6)?.try_into().ok()?);
            let part = EffectPart { kind, offset: p.offset + WRAPPED_FROM, ..*p };
            return if kind == PARTICLE_PART { None } else { shape(d, &part, alpha, rng, unported) };
        }
        if data.get(..4) == Some(&POLYGONS.to_le_bytes()[..]) {
            let r = PolygonRings::parse(data).inspect_err(|e| log::warn!("effect part: {e:#}"));
            return r.ok().map(Shape::Rings);
        }
        return match ParticleEffect::parse(data) {
            Ok(e) => Some(Shape::Particles(Box::new(e))),
            Err(e) => {
                log::warn!("effect part: {e:#}");
                None
            }
        };
    }
    if p.kind == PICTURE_PART {
        let b = FrameBillboard::parse(d.get(p.offset as usize..).unwrap_or_default());
        return b.inspect_err(|e| log::warn!("effect part: {e:#}")).ok().map(Shape::Picture);
    }
    if p.kind == BOARD_PART {
        let b = FrameBillboard::parse(d.get(p.offset as usize..).unwrap_or_default());
        let board =
            |picture| Shape::Board(Board { picture, height: p.place.height, direction: p.place.direction });
        return b.inspect_err(|e| log::warn!("effect part: {e:#}")).ok().map(board);
    }
    if p.kind == MODEL_PART {
        // (Unported until the effect says which files its models are.)
        unported.insert(part_kind(MODEL_PART));
        let number = block_number(d, p.offset as usize, MODELS);
        return Some(Shape::Model(ModelPart { number, prefab: None, scale: 1.0, turn: 0.0 }));
    }
    if !PROCEDURE_PARTS.contains(&p.kind) {
        unported.insert(part_kind(p.kind));
        return None;
    }
    let at = p.offset as usize;
    let proc = Procedure::parse(d, at).map_err(|e| log::warn!("effect part: {e:#}")).ok()?;
    let Some(record) = proc.records.first() else {
        // No records: the kind's built-in settings, by entry.
        if proc.kind == BOLT
            && let Some(&b) = BOLTS.get(proc.param as usize)
        {
            return Some(Shape::Bolts(Bolts::new(b, alpha, rng)));
        }
        if proc.kind == ARCS
            && let Some(&a) = SPHERES.get(proc.param as usize)
        {
            return Some(Shape::Arcs(Arcs::new(a, alpha)));
        }
        if proc.kind == BLINKING_BLUR {
            return ScreenPart::blinking(proc.param).map(Shape::Screen);
        }
        if matches!(proc.kind, GREAT_SPHERE | GREATEST_SPHERE) {
            return Some(Shape::Swelling(Box::new(Swelling::new(proc.kind == GREATEST_SPHERE))));
        }
        if let Some(s) = storm(proc.kind, alpha, rng) {
            return Some(Shape::Storm(s));
        }
        if proc.kind == LIGHT_SWING {
            return Some(Shape::LightSwing(false));
        }
        if let Some(n) = EYE_BEAMS.iter().position(|&k| k == proc.kind) {
            return Some(Shape::Beam(spells::Beam::new(n, alpha, rng)));
        }
        unported.insert(proc.kind);
        return None;
    };
    let params = at + record[1] as usize;
    if proc.kind == SPHERE {
        return SphereParams::parse(d, params).map(|s| Shape::Sphere(Sphere::new(s, alpha))).ok();
    }
    match proc.kind {
        k if is_screen(k) => return ScreenPart::parse(k, d, params).map(Shape::Screen),
        WHIRLWIND | WHIRL_SPHERE | GROWING_WHIRLWIND | FUNNEL => {
            let picture = at + proc.records.get(1).map_or(0, |r| r[1] as usize);
            return Whirl::parse(proc.kind, d, params, picture, rng).map(|w| Shape::Whirl(Box::new(w)));
        }
        FILE_ARCS => return ArcParams::parse(d, params).ok().map(|p| Shape::Arcs(Arcs::new(p, alpha))),
        THIN_ARCS => return ArcParams::parse(d, params).ok().map(|p| Shape::Arcs(Arcs::thin(p, alpha))),
        WEDGES => return Wedges::parse(d, params).map(Shape::Wedges),
        BREATH => {
            let b = Breath::parse(d, at, &proc.records, rng, unported);
            return b.map(|b| Shape::Breath(Box::new(b)));
        }
        ICE => {
            // A model that stands turned at random, about one way or the other.
            let number = block_number(d, params, MODELS);
            let half = std::f32::consts::PI;
            let turn = plus_minus(rng) * 0.872_664_63 + if rng.next_u32() & 1 != 0 { half } else { 0.0 };
            unported.insert(part_kind(MODEL_PART));
            return Some(Shape::Model(ModelPart { number, prefab: None, scale: 1.0, turn }));
        }
        FIRES => {
            return Fires::parse(d, at, &proc.records, rng, unported).map(|f| Shape::Fires(Box::new(f)));
        }
        RADIATING => {
            let r = Radiating::parse(d, at, &proc.records, rng, unported);
            return r.map(|r| Shape::Radiating(Box::new(r)));
        }
        NEEDLES => return spells::Needles::parse(d, params, rng).map(|x| Shape::Needles(Box::new(x))),
        FIREBALL | THREE_FIREBALLS => {
            let three = proc.kind == THREE_FIREBALLS;
            return spells::fireballs(d, at, &proc.records, three, rng, unported).map(Shape::Fireballs);
        }
        CARDS => {
            let x = spells::Cards::parse(d, at, &proc.records, rng, unported);
            return x.map(|x| Shape::Cards(Box::new(x)));
        }
        FALLING => {
            unported.insert(part_kind(MODEL_PART));
            return spells::Falling::parse(d, at, &proc.records, rng).map(Shape::Falling);
        }
        AIMED => {
            let x = spells::Aimed::parse(d, at, &proc.records, rng, unported);
            return x.map(|x| Shape::Aimed(Box::new(x)));
        }
        CIRCLING | RISING => {
            let x = inner::Circling::parse(d, at, &proc.records, proc.kind == RISING, rng, unported);
            return x.map(|x| Shape::Circling(Box::new(x)));
        }
        RAYS => {
            let x = inner::Rays::parse(d, at, &proc.records, rng, unported);
            return x.map(|x| Shape::Rays(Box::new(x)));
        }
        LED | TURNED_LED => {
            unported.insert(part_kind(MODEL_PART));
            let x = inner::Led::parse(d, at, &proc.records, proc.kind == TURNED_LED, rng, unported);
            return x.map(|x| Shape::Led(Box::new(x)));
        }
        INNER => {
            let x = inner::Inner::parse(d, at, &proc.records, rng, unported);
            return x.map(|x| Shape::Inner(Box::new(x)));
        }
        OPENING_RING => return OpeningRing::parse(d, params).map(Shape::Opening),
        BANDED_RING => return Band3::parse(d, params).map(Shape::Ring),
        _ => {}
    }
    match flash::parse(proc.kind, d, params) {
        Some(Ok(f)) => Some(Shape::Flash(FlashShape::new(f, rng))),
        Some(Err(e)) => {
            log::warn!("effect part: {e:#}");
            None
        }
        None => {
            unported.insert(proc.kind);
            None
        }
    }
}

/// Procedures: a lightning sphere of a set size, one of single bands, wedges that grow, fireballs, bolts in a circle, a
/// blinking blur, and a swing of the stage's light.
const ARCS: u32 = 0;
const THIN_ARCS: u32 = 77;
/// The first again, with settings of the file's own.
const FILE_ARCS: u32 = 76;
const WEDGES: u32 = 65;
const FIRES: u32 = 39;
const BREATH: u32 = 36;
const RADIATING: u32 = 62;
const BLINKING_BLUR: u32 = 10;
const LIGHT_SWING: u32 = 43;
/// Two lightning spheres that grow, and a model of ice.
const GREAT_SPHERE: u32 = 34;
const GREATEST_SPHERE: u32 = 35;
const ICE: u32 = 40;
/// Fireballs that fly in, cards that gather in a spiral, and models that come down in one.
const FIREBALL: u32 = 44;
const THREE_FIREBALLS: u32 = 71;
const CARDS: u32 = 37;
const FALLING: u32 = 4;
/// Effects within the effect: around a circle, rising around one, at the ends of lightning, behind the points of a model (which
/// may turn with the part), and by itself.
const CIRCLING: u32 = 72;
const RISING: u32 = 78;
const RAYS: u32 = 74;
const LED: u32 = 83;
const TURNED_LED: u32 = 105;
const INNER: u32 = 104;
/// A model and another part that look at the first target.
const AIMED: u32 = 86;
/// Needles that fly in, rolling around their way, and the near and far parts of six beams from eyes.
const NEEDLES: u32 = 45;
const EYE_BEAMS: [u32; 12] = [46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 60, 61];

/// Where a part goes around the effect's centre (None for placements not ported).
fn place(centre: V3, rot: [f32; 4], p: PartPlace) -> Option<V3> {
    let reach = if p.radius == 0 { REACH } else { p.radius as f32 };
    let half = HEIGHT * 0.5;
    let mut y = centre[1] - half * HEIGHTS.get(usize::from(p.height)).copied().unwrap_or(1.0);
    if STRAIGHT.contains(&p.direction) {
        if p.radius != 0 {
            y -= reach;
        }
        return Some([centre[0], y, centre[2]]);
    }
    if p.direction != IN_FRONT || p.height == 4 || p.height == 5 {
        return None;
    }
    let o = turn_back(rot, [0.0, 0.0, 1.0]);
    Some([centre[0] + o[0] * reach, y + o[1] * reach, centre[2] + o[2] * reach])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boards_stand_lie_or_face_the_camera() {
        let corner = |height, direction, turned, view| {
            board_plane((height, direction), turned, view).map(|r: V3| r[0] * -74.0 + r[1] * -32.0)
        };
        let (still, about) = ([0.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 0.0]);
        let ahead = [0.0, 0.0, 1.0];
        // The first corner of the same picture as the original places it (from the middle, y down).
        for (height, direction, turned, view, want) in [
            (1, 0, still, ahead, [-74.0, -32.0, 0.0]),
            (5, 0, still, ahead, [-74.0, 0.0, -32.0]),
            (5, 3, still, ahead, [29.7, 0.0, 74.95]),
            (1, 3, still, ahead, [52.33, -32.0, 52.33]),
            (1, 3, about, ahead, [-52.33, -32.0, -52.33]),
            (1, 9, still, [-300.0, 300.0, 500.0], [-70.99, -28.45, -25.52]),
            (1, 9, about, [-300.0, 300.0, 500.0], [70.99, -28.45, 25.52]),
            (4, 0, still, [250.0, 220.0, -600.0], [72.25, -30.31, 18.99]),
        ] {
            let got = corner(height, direction, turned, view);
            assert!((0..3).all(|i| (got[i] - want[i]).abs() < 0.02), "{height} {direction}: {got:?}");
        }
    }

    #[test]
    fn a_breath_faces_the_targets_then_sweeps() {
        let angle = 100.0 * DEGREE;
        let mut b = Breath {
            smoke: Shape::Model(ModelPart { number: 0, prefab: None, scale: 1.0, turn: 0.0 }),
            start: 10,
            life: 60,
            fade: 10,
            reach: 900.0,
            way: -angle * 0.5,
            speed: angle / 45.0,
            frame: 0,
        };
        let half = 15.0 * DEGREE;
        let turned = [0.0, half.sin(), 0.0, half.cos()];
        let aim = crate::battle_shots::atan2(300.0, 400.0);
        let steps: Vec<_> =
            (0..75).map_while(|_| b.step([0.0, -150.0, 600.0], turned, COLOR, Some(aim))).collect();
        assert_eq!(steps.len(), 71);
        // What the original does with the same numbers.
        for (n, at, color) in [
            (0, [271.42, -150.0, 1458.1], 0x8080_8080),
            (10, [271.42, -150.0, 1458.1], 0x8080_8080),
            (12, [304.49, -150.0, 1446.93], 0x8080_8080),
            (30, [777.65, -150.0, 1053.06], 0x8080_8080),
            (61, [702.74, -150.0, 37.73], 0x7380_8080),
        ] {
            let ((p, _), c) = steps[n];
            assert!((0..3).all(|i| (p[i] - at[i]).abs() < 0.1), "{n}: {p:?}");
            assert_eq!(c, color, "{n}");
        }
    }

    fn stand() -> Stand {
        Stand {
            middle: [100.0, -80.0, 400.0],
            half: 90.0,
            reach: 50.0,
            rot: [0.0, 0.0, 0.0, 1.0],
            points: vec![(1, [1.0, 2.0, 3.0])],
            scale: 1.5,
            sides: [
                Side {
                    middle: [0.0, -90.0, -400.0],
                    front: -350.0,
                    height: -120.0,
                    top: -200.0,
                    player: true,
                },
                Side {
                    middle: [0.0, -90.0, 400.0],
                    front: 350.0,
                    height: -110.0,
                    top: -190.0,
                    player: false,
                },
            ],
            aim: 0.0,
            from: [0.0; 3],
            first: [0.0; 3],
            eye: [100.0, -80.0, -600.0],
            look: [0.0, 0.0, 1.0],
            player: false,
        }
    }

    #[test]
    fn wedges_grow_and_fade_and_may_start_over() {
        let mut d = vec![0u8; 0x3C];
        let mut put = |at: usize, v: u32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(0x10, 6);
        put(0x14, 1);
        put(0x18, 4);
        put(0x20, 2);
        put(0x24, 0x0080_8080);
        put(0x28, 0x8080_8080);
        put(0x2C, 100f32.to_bits());
        put(0x30, 10f32.to_bits());
        put(0x34, 0.5f32.to_bits());
        put(0x38, 2);
        let mut w = Wedges::parse(&d, 0).unwrap();
        let drawn: Vec<_> = (0..6).map(|_| w.draw([0.0, 0.0, 1.0])).collect();
        assert!(drawn[0].is_none() && drawn[5].is_none());
        let m = drawn[2].as_ref().unwrap();
        let reach = |p: V3| p.iter().map(|v| v * v).sum::<f32>().sqrt();
        assert!(
            (m.positions.len(), m.indices.len()) == (18, 18) && (reach(m.positions[0]) - 115.0).abs() < 0.1
        );
        // Clear at the rim; whole in the middle until it fades.
        assert!(m.colors[0][3] == 0.0 && m.colors[2][3] > 1.9);
        assert!(drawn[4].as_ref().unwrap().colors[2][3] < 0.01);
    }

    #[test]
    fn parts_go_around_their_unit() {
        let s = stand();
        let at =
            |target, height, direction, radius| s.place(PartPlace { target, height, direction, radius }).0;
        assert_eq!(at(0, 1, 8, 0), [100.0, -80.0, 400.0]);
        // On the ground, and over it by the radius.
        assert_eq!(at(0, 5, 8, 0), [100.0, -1.0, 400.0]);
        assert_eq!(at(0, 5, 8, 300), [100.0, -300.0, 400.0]);
        // Half its height up; toward the camera by the larger of its reach and half its height.
        assert_eq!(at(0, 2, 8, 0), [100.0, -170.0, 400.0]);
        assert_eq!(at(0, 1, 9, 0), [100.0, -80.0, 310.0]);
        assert_eq!(at(0, 1, 0, 0), [100.0, -80.0, 450.0]);
        // A point of its body, or its middle when that is not known.
        assert_eq!((at(4, 1, 0, 0), at(4, 7, 0, 0)), ([1.0, 2.0, 3.0], [100.0, -80.0, 400.0]));
        // The sides' fronts and middles, and the stage.
        assert_eq!((at(1, 0, 8, 0), at(2, 3, 10, 0)), ([0.0, 0.0, -350.0], [0.0, -190.0, 400.0]));
        assert!((at(2, 0, 0, 0)[2] + 150.0).abs() < 0.01);
        assert_eq!(at(3, 5, 8, 0), [0.0, -1.0, 0.0]);
    }

    #[test]
    fn sizes_and_colours_follow_the_unit_and_the_cut() {
        assert_eq!(unit_scale(0x102, 10.0, 10.0, 1.0), 3.0);
        assert_eq!((unit_scale(1, 1.0, 1.0, 1.0), unit_scale(1, 900.0, 900.0, 1.0)), (0.8, 2.0));
        assert_eq!((cut_color(0, 40), cut_color(37, 40), cut_color(40, 40)), (COLOR, 0x4080_8080, 0x80_8080));
    }

    #[test]
    fn a_banded_ring_grows_across_the_view() {
        let mut d = vec![0u8; 0x5C];
        let mut put = |o: usize, v: u32| d[o..o + 4].copy_from_slice(&v.to_le_bytes());
        for (o, v) in [(0x30, 50.0f32), (0x34, 10.0), (0x38, 1.0), (0x44, 5.0), (0x4C, 5.0), (0x54, 5.0)] {
            put(o, v.to_bits());
        }
        for (o, v) in [(0x24, 9), (0x3C, 8), (0x40, 2), (0x50, 0x80FF_FFFF)] {
            put(o, v);
        }
        let mut r = Band3::parse(&d, 0).unwrap();
        let m = r.draw([0.0, 0.0, 1.0]).unwrap();
        assert_eq!((m.material, m.positions.len(), m.indices.len()), (2, 36, 8 * 18));
        let far = |m: &EffectMesh, i: usize| m.positions[i].iter().map(|v| v * v).sum::<f32>().sqrt();
        assert!((far(&m, 0) - 60.0).abs() < 0.01 && (far(&m, 3) - 75.0).abs() < 0.01);
        assert!(m.positions.iter().all(|p| p[2].abs() < 1e-4));
        assert!((far(&r.draw([0.0, 0.0, 1.0]).unwrap(), 0) - 70.0).abs() < 0.01);
    }

    #[test]
    fn bolts_strike_from_their_offset_down_to_the_part() {
        let mut rng = Rng::seeded(5);
        let mut b = Bolts::new(BOLTS[16], 0.0, &mut rng);
        b.set_position([100.0, 0.0, 0.0]);
        assert_eq!(b.ends, [[100.0, -700.0, 0.0], [100.0, 0.0, 0.0]]);
        b.refresh(&mut rng, 0, [0.0, 0.0, 1.0]);
        let centres: Vec<V3> = b.bands[0].points.iter().skip(2).step_by(ACROSS).copied().collect();
        assert_eq!(centres.len(), 40);
        // It starts within the refraction of the near end and ends near the far one (steps turn by at most 20 degrees).
        assert!(dot(sub(centres[0], b.ends[0]), sub(centres[0], b.ends[0])).sqrt() <= 20.0 + 1e-3);
        assert!(centres[39][1] > -100.0, "{:?}", centres[39]);
        // Each row is five points across, the border inside the edge.
        let r = &b.bands[0].points[..ACROSS];
        let w = |a: V3, b: V3| dot(sub(a, b), sub(a, b)).sqrt();
        assert!((w(r[0], r[2]) - 8.0).abs() < 1e-3 && (w(r[1], r[2]) - 2.5).abs() < 1e-3);
    }

    #[test]
    fn half_a_turn_about_y_multiplies_on_the_right() {
        assert_eq!(half_turn_y([0.0, 0.0, 0.0, 1.0]), [0.0, 1.0, 0.0, 0.0]);
        assert_eq!(half_turn_y([0.0, 1.0, 0.0, 0.0]), [0.0, 0.0, 0.0, -1.0]);
    }

    #[test]
    fn sine_and_cosine_follow_the_polynomial() {
        for x in [-3.0f32, -1.0, 0.0, 0.5, 1.0, 2.0, 6.0] {
            assert!((sin(x) - x.sin()).abs() < 1e-3, "{x}");
            assert!((cos(x) - x.cos()).abs() < 1e-3, "{x}");
        }
    }

    #[test]
    fn turns_are_right_handed() {
        let v = turn_about(std::f32::consts::FRAC_PI_2, [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        assert!((v[1] - 1.0).abs() < 1e-3 && v[0].abs() < 1e-3, "{v:?}");
        let v = turn_xyz([0.0, 0.0, std::f32::consts::FRAC_PI_2], [1.0, 0.0, 0.0]);
        assert!((v[1] - 1.0).abs() < 1e-3, "{v:?}");
    }

    #[test]
    fn colours_blend_and_multiply() {
        assert_eq!(color_blend(0x00FF_FFFF, 0x80FF_FFFF, 0.5), 0x40FF_FFFF);
        assert_eq!(color_multiply(0x8080_8080, 0x8080_8080), 0x8080_8080);
        assert_eq!(color_multiply(0x4080_8080, 0x8080_8080), 0x4080_8080);
    }

    #[test]
    fn storms_lean_outward_and_spheres_grow() {
        let mut rng = Rng::seeded(5);
        for (kind, number) in [(21, 12), (22, 30), (23, 12)] {
            let s = storm(kind, 0.0, &mut rng).expect("a storm");
            assert_eq!(s.len(), number);
            for (foot, b) in &s {
                let top = b.ends[0];
                let out = |v: V3| (v[0] * v[0] + v[2] * v[2]).sqrt();
                assert!(top[1] < -100.0 && out(top) > out(*foot) && (5..=20).contains(&b.p.split), "{top:?}");
            }
        }
        assert!(storm(24, 0.0, &mut rng).is_none());
        let mut s = Swelling::new(false);
        let (mut out, mut sprites, mut order) = (Vec::new(), Vec::new(), Rng::seeded(2));
        let (eye, mut screen, mut models) = (Eye::default(), Overlay::default(), Vec::new());
        let mut sizes = Vec::new();
        for _ in 0..61 {
            let mut c = Canvas {
                rng: &mut rng,
                order: &mut order,
                view: [0.0, 0.0, 1.0],
                out: &mut out,
                sprites: &mut sprites,
                eye: &eye,
                screen: &mut screen,
                models: &mut models,
                aim: None,
                from: None,
                first: None,
            };
            s.draw([0.0; 3], COLOR, &mut c);
            sizes.push(s.arcs.p.width);
        }
        assert_eq!([sizes[0], sizes[30], sizes[40], sizes[60]], [100.0, 250.0, 250.0, 400.0]);
    }

    #[test]
    fn bands_rise_and_fall_in_alpha() {
        let p = ArcParams {
            color_center: 0xFF00_0000,
            color_border: 0xFFEE_663C,
            color_edge: 0x0080_2000,
            ..Default::default()
        };
        let c = band_colors(arc_colors(&p), 20);
        assert_eq!(c[1], 0x00EE_663C);
        assert_eq!(c[6], 0x7FEE_663C);
        assert_eq!(c[11], 0x7FEE_663C);
        assert_eq!(c[16], 0x00EE_663C);
    }
}
