//! Effects of events: timed parts placed around a point of the stage. The parts ported so far are lightning spheres: arcs
//! of bands that crawl around a centre, drawn as vertex-coloured meshes. Positions are in the original's units (y down).

use std::collections::HashSet;

use crate::effect_files::{ArcParams, EffectFile, EffectPart, PartPlace, Procedure, SphereParams};
use crate::rng::Rng;

/// Kinds of parts that hold a procedure, and the procedure of lightning spheres.
const PROCEDURE_PARTS: [u16; 2] = [4, 6];
const SPHERE: u32 = 57;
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

type V3 = [f32; 3];

fn add(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[i] + b[i])
}

fn sub(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[i] - b[i])
}

fn scaled(a: V3, s: f32) -> V3 {
    a.map(|v| v * s)
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// `a` normalized (vectors too short to turn stay zero).
pub fn normalized_xyz(a: V3) -> V3 {
    normalized(a)
}

fn normalized(a: V3) -> V3 {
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
fn plus_minus(rng: &mut Rng) -> f32 {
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
        let band =
            Band { count: 0, color: COLOR, points: vec![[0.0; 3]; points], colors: band_colors(&p, points) };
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
        let mut m = EffectMesh { material: self.p.blend as u16, ..Default::default() };
        for b in &self.bands {
            let faces = if b.count == 0 || b.color < 0x100_0000 { 0 } else { (b.count - ACROSS) / ACROSS };
            if faces == 0 {
                continue;
            }
            let mut tint = channels(b.color).map(|c| c / 128.0);
            if self.alpha != 0.0 {
                tint[3] *= self.alpha;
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
fn band_colors(p: &ArcParams, points: usize) -> Vec<u32> {
    let half = ((points / ACROSS) >> 1) as u32;
    let mut out = vec![0; points];
    if half == 0 {
        return out;
    }
    let cols = [p.color_edge, p.color_border, p.color_center];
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

/// One part of an effect.
#[derive(Clone, Debug, PartialEq)]
struct Part {
    timing: u32,
    place: PartPlace,
    sphere: Option<Sphere>,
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
    /// The effect of `cut` of file `d`, at `centre` turned by `rot`; `alpha` scales the bands' alpha (0: not at all).
    /// Unported part kinds are added to `unported`.
    pub fn new(
        name: &str,
        d: &[u8],
        cut: u8,
        centre: V3,
        rot: [f32; 4],
        alpha: f32,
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
            sphere: sphere(d, p, alpha, unported),
        });
        Self { name: name.to_owned(), centre, rot, frame: 0, parts: parts.collect() }
    }

    /// Draw this tick's parts. `view`: from the camera to what it looks at.
    pub fn draw(&mut self, rng: &mut Rng, view: V3, out: &mut Vec<EffectMesh>) {
        for part in &mut self.parts {
            if part.timing >= self.frame {
                continue;
            }
            let Some(at) = place(self.centre, self.rot, part.place) else { continue };
            if let Some(s) = &mut part.sphere {
                s.pos = at;
                s.color = COLOR;
                out.extend(s.draw(rng, view));
            }
        }
        self.frame += 1;
    }
}

fn sphere(d: &[u8], p: &EffectPart, alpha: f32, unported: &mut HashSet<u32>) -> Option<Sphere> {
    if !PROCEDURE_PARTS.contains(&p.kind) {
        unported.insert(u32::from(p.kind) << 16);
        return None;
    }
    let at = p.offset as usize;
    let proc = Procedure::parse(d, at).map_err(|e| log::warn!("effect part: {e:#}")).ok()?;
    if proc.kind != SPHERE {
        unported.insert(proc.kind);
        return None;
    }
    let record = proc.records.first()?;
    SphereParams::parse(d, at + record[1] as usize).map(|s| Sphere::new(s, alpha)).ok()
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
        let c = band_colors(&p, 20);
        assert_eq!(c[1], 0x00EE_663C);
        assert_eq!(c[6], 0x7FEE_663C);
        assert_eq!(c[11], 0x7FEE_663C);
        assert_eq!(c[16], 0x00EE_663C);
    }
}
