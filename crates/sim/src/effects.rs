//! Effects of events: timed parts placed around a point of the stage. The parts ported so far are lightning spheres: arcs
//! of bands that crawl around a centre, drawn as vertex-coloured meshes. Positions are in the original's units (y down).

use std::collections::HashSet;

use crate::bolt_table::BOLTS;
use crate::effect_files::{
    ArcParams, EffectFile, EffectPart, PARTICLE_PART, PartPlace, Procedure, SphereParams,
};
use crate::flash::{self, FlashShape};
use crate::particles::{ParticleEffect, SpriteBatch};
use crate::rng::Rng;

/// Kinds of parts that hold a procedure, and the procedure of lightning spheres.
const PROCEDURE_PARTS: [u16; 2] = [4, 6];
const SPHERE: u32 = 57;
/// Lightning bolts, whose settings come from a built-in table.
const BOLT: u32 = 1;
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
fn turn_xyz(a: V3, v: V3) -> V3 {
    let (sx, cx, sy, cy, sz, cz) = (sin(a[0]), cos(a[0]), sin(a[1]), cos(a[1]), sin(a[2]), cos(a[2]));
    let mx = [[1.0, 0.0, 0.0], [0.0, cx, sx], [0.0, -sx, cx]];
    let my = [[cy, 0.0, -sy], [0.0, 1.0, 0.0], [sy, 0.0, cy]];
    let mz = [[cz, sz, 0.0], [-sz, cz, 0.0], [0.0, 0.0, 1.0]];
    apply_transposed(&mul(&mul(&mx, &my), &mz), v)
}

/// Turn `v` the opposite way of the rotation `q`.
fn turn_back(q: [f32; 4], v: V3) -> V3 {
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
        self.arcs.set_scale(grown / start * SPHERE_SCALE);
        let mesh = self.arcs.draw(rng, view);
        self.frame += 1;
        mesh
    }
}

/// What a part draws.
#[derive(Clone, Debug, PartialEq)]
enum Shape {
    Sphere(Sphere),
    Flash(FlashShape),
    Bolts(Bolts),
    Particles(ParticleEffect),
}

/// One part of an effect.
#[derive(Clone, Debug, PartialEq)]
struct Part {
    timing: u32,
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
            timing: p.timing,
            place: p.place,
            shape: shape(d, p, alpha, rng, unported),
        });
        Self { name: name.to_owned(), centre, rot, frame: 0, parts: parts.collect() }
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
    ) {
        // Parts are turned as the effect, half a turn about y.
        let turned = half_turn_y(self.rot);
        for part in &mut self.parts {
            if part.timing >= self.frame {
                continue;
            }
            let Some(at) = place(self.centre, self.rot, part.place) else { continue };
            match &mut part.shape {
                Some(Shape::Sphere(s)) => {
                    s.pos = at;
                    s.color = COLOR;
                    out.extend(s.draw(rng, view));
                }
                Some(Shape::Flash(f)) => {
                    f.pos = at;
                    f.color = COLOR;
                    out.extend(f.draw(rng, view));
                }
                Some(Shape::Bolts(b)) => {
                    b.set_position(at);
                    b.color = COLOR;
                    out.extend(b.draw(rng, view));
                }
                Some(Shape::Particles(p)) => {
                    p.place(at, turned);
                    sprites.extend(p.draw((&mut *rng, &mut *order), view, out));
                }
                None => {}
            }
        }
        self.frame += 1;
    }
}

/// `q` times half a turn about y (x, y, z, w).
fn half_turn_y(q: [f32; 4]) -> [f32; 4] {
    [-q[2], q[3], q[0], -q[1]]
}

fn shape(d: &[u8], p: &EffectPart, alpha: f32, rng: &mut Rng, unported: &mut HashSet<u32>) -> Option<Shape> {
    if p.kind == PARTICLE_PART {
        let data = d.get(p.offset as usize..).unwrap_or_default();
        return match ParticleEffect::parse(data) {
            Ok(e) => Some(Shape::Particles(e)),
            Err(e) => {
                log::warn!("effect part: {e:#}");
                None
            }
        };
    }
    if !PROCEDURE_PARTS.contains(&p.kind) {
        unported.insert((u32::from(p.kind) + 1) << 16);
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
        unported.insert(proc.kind);
        return None;
    };
    let params = at + record[1] as usize;
    if proc.kind == SPHERE {
        return SphereParams::parse(d, params).map(|s| Shape::Sphere(Sphere::new(s, alpha))).ok();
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
