//! Flash polygons of effects: spheres, rings, pipes and growing rings of strips around a point. Each strip is five
//! points that live a while, fading in and out, and may start again after a random wait.

use anyhow::{Context, Result};

use crate::effects::{
    EffectMesh, V3, add, color_blend, color_multiply, cos, cross, normalized, plus_minus, scaled, sin, sub,
    turn_about, turn_back,
};
use crate::rng::Rng;

/// Procedure kinds: sphere, ring, pipe and growing ring.
pub const SPHERE: u32 = 15;
pub const RING: u32 = 16;
pub const PIPE: u32 = 17;
pub const GROWING_RING: u32 = 19;
/// Kinds more: a disc of wedges across the view, a sphere fading in and out by set times, a sphere of strips moving out,
/// and a ring fading by set times.
pub const DISC: u32 = 18;
pub const FADING_SPHERE: u32 = 64;
pub const FLYING_SPHERE: u32 = 66;
pub const FADING_RING: u32 = 67;
/// A disc that grows by steps, and a growing ring turned as its part.
pub const CIRCLE: u32 = 84;
pub const TURNED_RING: u32 = 85;
/// A strip's colour when it starts, and the shape's own colour and scale when made.
const STRIP_COLOR: u32 = 0x8080_8080;
const SHAPE_COLOR: u32 = 0x8080_8080;
const SHAPE_SCALE: f32 = 1.0;
/// Points per strip, and the triangles of a strip in the two point orders the shapes use.
const POINTS: usize = 5;
const FAN: [u32; 9] = [0, 3, 2, 0, 1, 3, 1, 4, 3];
const WEDGE: [u32; 3] = [0, 1, 2];
/// Where the ways across the view are turned from.
const DOWN: V3 = [0.0, 1.0, 0.0];
const COLUMN: [u32; 12] = [0, 2, 1, 0, 3, 2, 4, 1, 2, 4, 2, 3];
/// Where the first strip stands on the circle.
const FIRST_TURN: f32 = -std::f32::consts::FRAC_PI_2;
const FULL_TURN: f32 = 6.283_185_5;
/// A pipe strip's random length (a share of the full one) and width.
const PIPE_LENGTH: [f32; 2] = [0.5, 0.5];
const PIPE_WIDTH: [f32; 2] = [0.7, 0.3];
/// A sphere strip's random reach (a share of the radius) and width (a share of the widths, then halved).
const SPHERE_REACH: [f32; 2] = [0.3, 0.7];
const SPHERE_WIDTH: [f32; 3] = [0.5, 0.5, 0.5];
/// Colours of a ring strip's middle points: dark with alpha, and the inner colour with alpha, alternating by strip.
const DARK_EVEN: u32 = 0xFF00_0000;
const INNER_EVEN: u32 = 0x4000_0000;
const DARK_ODD: u32 = 0x8000_0000;
const INNER_ODD: u32 = 0xFF00_0000;
/// The alpha a pipe strip's outer and inner colours get.
const PIPE_ALPHA: u32 = 0x8000_0000;
const RGB: u32 = 0xFF_FFFF;

/// Reads a shape's parameters field by field.
struct Fields<'a> {
    d: &'a [u8],
    at: usize,
}

impl Fields<'_> {
    fn u32(&mut self) -> Result<u32> {
        let b = self.d.get(self.at..self.at + 4).context("effect data too short")?;
        self.at += 4;
        Ok(u32::from_le_bytes(b.try_into()?))
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(self.u32()? as i32)
    }
    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_bits(self.u32()?))
    }
    /// A byte in a four-byte slot.
    fn byte(&mut self) -> Result<u8> {
        Ok(self.u32()? as u8)
    }
    fn pos(&mut self) -> Result<V3> {
        let p = [self.f32()?, self.f32()?, self.f32()?];
        self.f32()?;
        Ok(p)
    }
}

/// The settings every shape shares: strips, whether they start again, their life and the wait before they do.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Strips {
    number: u32,
    repeat: bool,
    life: i32,
    interval: u32,
}

/// A ring: strips standing on a circle, leaning out by `spread`, growing to `length` over `grow_time` ticks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RingParams {
    strips: Strips,
    grow_time: i32,
    color_in: u32,
    color_out: u32,
    width_in: f32,
    width_out: f32,
    radius: f32,
    length: f32,
    spread: f32,
    turn: f32,
    blend: u32,
}

impl RingParams {
    pub fn parse(d: &[u8], at: usize) -> Result<Self> {
        let mut f = Fields { d, at };
        f.pos()?;
        let (number, repeat, life) = (f.u32()?, f.byte()? != 0, f.i32()?);
        let grow_time = f.i32()?;
        let interval = f.u32()?;
        Ok(Self {
            strips: Strips { number, repeat, life, interval },
            grow_time,
            color_in: f.u32()?,
            color_out: f.u32()?,
            width_in: f.f32()?,
            width_out: f.f32()?,
            radius: f.f32()?,
            length: f.f32()?,
            spread: f.f32()?,
            turn: f.f32()?,
            blend: f.u32()?,
        })
    }
}

/// A sphere: strips from the centre out to random ways across the view, growing to `radius` over `grow_time` ticks
/// and turning about the view.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SphereParams {
    strips: Strips,
    grow_time: i32,
    color_in: u32,
    color_out: u32,
    width_in: f32,
    width_out: f32,
    radius: f32,
    turn: f32,
    blend: u32,
}

impl SphereParams {
    pub fn parse(d: &[u8], at: usize) -> Result<Self> {
        let mut f = Fields { d, at };
        f.pos()?;
        let (number, repeat, life) = (f.u32()?, f.byte()? != 0, f.i32()?);
        let grow_time = f.i32()?;
        let interval = f.u32()?;
        Ok(Self {
            strips: Strips { number, repeat, life, interval },
            grow_time,
            color_in: f.u32()?,
            color_out: f.u32()?,
            width_in: f.f32()?,
            width_out: f.f32()?,
            radius: f.f32()?,
            turn: f.f32()?,
            blend: f.u32()?,
        })
    }
}

/// When a pipe or growing ring strip fades in and out (ticks; 0: not at all).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fades {
    pub fade_in: i32,
    pub fade_out: i32,
}

/// A disc: wedges side by side across the view, growing to `radius` over `grow_time` ticks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DiscParams {
    strips: Strips,
    grow_time: i32,
    color_in: u32,
    color_out: u32,
    radius: f32,
    blend: u32,
}

impl DiscParams {
    fn parse(d: &[u8], at: usize) -> Result<Self> {
        let mut f = Fields { d, at };
        f.pos()?;
        let (number, repeat, life) = (f.u32()?, f.byte()? != 0, f.i32()?);
        Ok(Self {
            strips: Strips { number, repeat, life, interval: 1 },
            grow_time: f.i32()?,
            color_in: f.u32()?,
            color_out: f.u32()?,
            radius: f.f32()?,
            blend: f.u32()?,
        })
    }
}

/// A disc that grows ever faster or slower, some way behind its point as the camera sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CircleParams {
    strips: Strips,
    fades: Fades,
    color_in: u32,
    color_out: u32,
    radius: f32,
    grows: f32,
    gain: f32,
    behind: f32,
    blend: u32,
}

impl CircleParams {
    fn parse(d: &[u8], at: usize) -> Result<Self> {
        let mut f = Fields { d, at };
        f.pos()?;
        let (number, repeat, life) = (f.u32()?, f.byte()? != 0, f.i32()?);
        Ok(Self {
            strips: Strips { number, repeat, life, interval: 1 },
            fades: Fades { fade_in: f.i32()?, fade_out: f.i32()? },
            color_in: f.u32()?,
            color_out: f.u32()?,
            radius: f.f32()?,
            grows: f.f32()?,
            gain: f.f32()?,
            behind: f.f32()?,
            blend: f.u32()?,
        })
    }
}

/// A sphere of strips each at a random way across the view, moving out ever faster or slower.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FlyingParams {
    strips: Strips,
    fades: Fades,
    color_in: u32,
    color_out: u32,
    width: f32,
    width_r: f32,
    radius: f32,
    turn: f32,
    moved: f32,
    speed: f32,
    gain: f32,
    blend: u32,
}

impl FlyingParams {
    fn parse(d: &[u8], at: usize) -> Result<Self> {
        let mut f = Fields { d, at };
        f.pos()?;
        let (number, repeat, life, interval) = (f.u32()?, f.byte()? != 0, f.i32()?, f.u32()?);
        Ok(Self {
            strips: Strips { number, repeat, life, interval },
            fades: Fades { fade_in: f.i32()?, fade_out: f.i32()? },
            color_in: f.u32()?,
            color_out: f.u32()?,
            width: f.f32()?,
            width_r: f.f32()?,
            radius: f.f32()?,
            turn: f.f32()?,
            moved: f.f32()?,
            speed: f.f32()?,
            gain: f.f32()?,
            blend: f.u32()?,
        })
    }
}

/// The sphere (kind 64) and ring (kind 67) whose strips fade by set times: as the plain ones, with those times.
fn fading_sphere(d: &[u8], at: usize) -> Result<Flash> {
    let mut f = Fields { d, at };
    f.pos()?;
    let (number, repeat, life) = (f.u32()?, f.byte()? != 0, f.i32()?);
    let (grow_time, interval) = (f.i32()?, f.u32()?);
    f.u32()?;
    let fades = Fades { fade_in: f.i32()?, fade_out: f.i32()? };
    let p = SphereParams {
        strips: Strips { number, repeat, life, interval },
        grow_time,
        color_in: f.u32()?,
        color_out: f.u32()?,
        width_in: f.f32()?,
        width_out: f.f32()?,
        radius: f.f32()?,
        turn: f.f32()?,
        blend: f.u32()?,
    };
    Ok(Flash::FadingSphere { p, fades })
}

fn fading_ring(d: &[u8], at: usize) -> Result<Flash> {
    let mut f = Fields { d, at };
    f.pos()?;
    let (number, repeat, life) = (f.u32()?, f.byte()? != 0, f.i32()?);
    let (grow_time, interval) = (f.i32()?, f.u32()?);
    let fades = Fades { fade_in: f.i32()?, fade_out: f.i32()? };
    let p = RingParams {
        strips: Strips { number, repeat, life, interval },
        grow_time,
        color_in: f.u32()?,
        color_out: f.u32()?,
        width_in: f.f32()?,
        width_out: f.f32()?,
        radius: f.f32()?,
        length: f.f32()?,
        spread: f.f32()?,
        turn: f.f32()?,
        blend: f.u32()?,
    };
    Ok(Flash::FadingRing { p, fades })
}

/// A pipe: strips around a circle that rise by `rise` each tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PipeParams {
    strips: Strips,
    fades: Fades,
    color_in: u32,
    color_out: u32,
    width_in: f32,
    width_out: f32,
    radius: f32,
    length: f32,
    spread: f32,
    turn: f32,
    rise: f32,
    blend: u32,
}

impl PipeParams {
    pub fn parse(d: &[u8], at: usize) -> Result<Self> {
        let mut f = Fields { d, at };
        f.pos()?;
        let (number, repeat, life, interval) = (f.u32()?, f.byte()? != 0, f.i32()?, f.u32()?);
        Ok(Self {
            strips: Strips { number, repeat, life, interval },
            fades: Fades { fade_in: f.i32()?, fade_out: f.i32()? },
            color_in: f.u32()?,
            color_out: f.u32()?,
            width_in: f.f32()?,
            width_out: f.f32()?,
            radius: f.f32()?,
            length: f.f32()?,
            spread: f.f32()?,
            turn: f.f32()?,
            rise: f.f32()?,
            blend: f.u32()?,
        })
    }
}

/// A growing ring: radius, widths, length and spread change from start to end over the strips' life.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GrowingRingParams {
    strips: Strips,
    fades: Fades,
    color_in: u32,
    color_out: u32,
    width_in: f32,
    width_out: f32,
    radius: [f32; 2],
    length: [f32; 2],
    spread: [f32; 2],
    turn: f32,
    blend: u32,
}

impl GrowingRingParams {
    pub fn parse(d: &[u8], at: usize) -> Result<Self> {
        let mut f = Fields { d, at };
        f.pos()?;
        let (number, repeat, life, interval) = (f.u32()?, f.byte()? != 0, f.i32()?, f.u32()?);
        Ok(Self {
            strips: Strips { number, repeat, life, interval },
            fades: Fades { fade_in: f.i32()?, fade_out: f.i32()? },
            color_in: f.u32()?,
            color_out: f.u32()?,
            width_in: f.f32()?,
            width_out: f.f32()?,
            radius: [f.f32()?, f.f32()?],
            length: [f.f32()?, f.f32()?],
            spread: [f.f32()?, f.f32()?],
            turn: f.f32()?,
            blend: f.u32()?,
        })
    }
}

/// One strip: its colour, age (negative while it waits), turn on the circle (a sphere's: its turn each tick, and its
/// way out) and its own sizes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Strip {
    color: u32,
    frame: i32,
    turn: f32,
    way: V3,
    length: f32,
    length_max: f32,
    width_in: f32,
    width_out: f32,
    rise: f32,
    spread: f32,
}

/// Strips spread evenly on the circle, each waiting a random part of the interval (0 counts as 1).
fn new_strips(s: &mut Strips, rng: &mut Rng) -> Vec<Strip> {
    s.interval = s.interval.max(1);
    let step = FULL_TURN / s.number as f32;
    let mut turn = FIRST_TURN;
    (0..s.number)
        .map(|_| {
            let frame = (rng.next_u32() % s.interval).wrapping_neg() as i32;
            let strip = Strip { frame, turn, ..Strip::default() };
            turn += step;
            strip
        })
        .collect()
}

/// A strip past its life starts again after a random wait, if the shape repeats.
fn restart(strip: &mut Strip, s: &Strips, rng: &mut Rng) {
    if s.repeat {
        strip.frame = -1 - (rng.next_u32() % s.interval) as i32;
    }
}

/// How much of a strip shows at its age: rising over `fade_in` ticks, falling over the last `fade_out`.
pub fn fade_rate(frame: i32, life: i32, f: Fades) -> f32 {
    if frame < f.fade_in && f.fade_in != 0 {
        frame as f32 / f.fade_in as f32
    } else if f.fade_out < life - frame || f.fade_out == 0 {
        1.0
    } else {
        (life - frame) as f32 / f.fade_out as f32
    }
}

/// How much of a strip shows: by its fades, or rising to the middle of its life and falling after.
fn rate(frame: i32, life: i32, fades: Option<Fades>) -> f32 {
    if let Some(f) = fades {
        return fade_rate(frame, life, f);
    }
    let half = life >> 1;
    (if half <= frame { life - frame } else { frame }) as f32 / half as f32
}

/// The way out from the centre at `turn`, and the way a strip leans out by `spread`.
fn ways(turn: f32, spread: f32) -> (V3, V3) {
    let c = [cos(turn), 0.0, sin(turn)];
    (c, normalized([c[0] * spread, spread - 1.0, c[2] * spread]))
}

/// The colours of a ring strip's five points.
fn ring_colors(number: usize, color: u32, color_in: u32, color_out: u32) -> [u32; POINTS] {
    let (out, inner) = (color_out & RGB, color_in & RGB);
    let (dark, inner) =
        if number & 1 == 0 { (DARK_EVEN, inner | INNER_EVEN) } else { (DARK_ODD, inner | INNER_ODD) };
    let m = |c| color_multiply(c, color);
    [m(out), m(out), m(dark), m(inner), m(dark)]
}

/// The points and colours drawn this tick, made into a mesh at `pos` scaled by `scale`.
#[derive(Default)]
struct Points {
    positions: Vec<V3>,
    colors: Vec<u32>,
}

impl Points {
    fn mesh(self, pos: V3, scale: f32, blend: u32, order: &[u32]) -> Option<EffectMesh> {
        self.mesh_of(pos, scale, blend, POINTS, order)
    }

    /// The same with shapes of `points` points each.
    fn mesh_of(self, pos: V3, scale: f32, blend: u32, points: usize, order: &[u32]) -> Option<EffectMesh> {
        if self.positions.is_empty() {
            return None;
        }
        let strips = self.positions.len() / points;
        let tint = channels(SHAPE_COLOR).map(|c| c / 128.0);
        Some(EffectMesh {
            material: blend as u16,
            positions: self.positions.iter().map(|p| add(scaled(*p, scale), pos)).collect(),
            colors: self
                .colors
                .iter()
                .map(|&c| {
                    let c = channels(c);
                    [
                        c[0] / 255.0 * tint[0],
                        c[1] / 255.0 * tint[1],
                        c[2] / 255.0 * tint[2],
                        c[3] / 128.0 * tint[3],
                    ]
                })
                .collect(),
            indices: (0..strips as u32)
                .flat_map(|s| order.iter().map(move |i| s * points as u32 + i))
                .collect(),
            ..EffectMesh::default()
        })
    }
}

fn channels(c: u32) -> [f32; 4] {
    std::array::from_fn(|i| (c >> (8 * i) & 0xFF) as f32)
}

/// A shape of flash polygons.
#[derive(Clone, Debug, PartialEq)]
pub enum Flash {
    Sphere(SphereParams),
    Ring(RingParams),
    Pipe(PipeParams),
    GrowingRing { p: GrowingRingParams, frame: i32 },
    Disc(DiscParams),
    FadingSphere { p: SphereParams, fades: Fades },
    Flying(FlyingParams),
    FadingRing { p: RingParams, fades: Fades },
    Circle(CircleParams),
    TurnedRing { p: GrowingRingParams, frame: i32 },
}

/// A shape with its strips, placed at `pos`.
#[derive(Clone, Debug, PartialEq)]
pub struct FlashShape {
    shape: Flash,
    strips: Vec<Strip>,
    pub pos: V3,
    /// How a turned ring is turned.
    pub rot: [f32; 4],
    pub color: u32,
    pub scale: f32,
}

const UNTURNED: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

impl FlashShape {
    pub fn new(mut shape: Flash, rng: &mut Rng) -> Self {
        let s = match &mut shape {
            Flash::Sphere(p) | Flash::FadingSphere { p, .. } => &mut p.strips,
            Flash::Ring(p) | Flash::FadingRing { p, .. } => &mut p.strips,
            Flash::Disc(p) => &mut p.strips,
            Flash::Flying(p) => &mut p.strips,
            Flash::Pipe(p) => &mut p.strips,
            Flash::GrowingRing { p, .. } | Flash::TurnedRing { p, .. } => &mut p.strips,
            // (Its wedges all begin at once, without a draw.)
            Flash::Circle(p) => {
                let strips = vec![Strip::default(); p.strips.number as usize];
                return Self {
                    shape,
                    strips,
                    pos: [0.0; 3],
                    rot: UNTURNED,
                    color: SHAPE_COLOR,
                    scale: SHAPE_SCALE,
                };
            }
        };
        let strips = new_strips(s, rng);
        Self { shape, strips, pos: [0.0; 3], rot: UNTURNED, color: SHAPE_COLOR, scale: SHAPE_SCALE }
    }

    /// One tick: the strips age, and those alive are drawn. `view`: from the camera to what it looks at.
    pub fn draw(&mut self, rng: &mut Rng, view: V3) -> Option<EffectMesh> {
        match self.shape.clone() {
            Flash::Sphere(p) => self.draw_sphere(&p, None, view, rng),
            Flash::FadingSphere { p, fades } => self.draw_sphere(&p, Some(fades), view, rng),
            Flash::Disc(p) => self.draw_disc(&p, view),
            Flash::Flying(p) => self.draw_flying(&p, view, rng),
            Flash::Ring(p) => self.draw_ring(&p, None, rng),
            Flash::FadingRing { p, fades } => self.draw_ring(&p, Some(fades), rng),
            Flash::Pipe(p) => self.draw_pipe(&p, rng),
            Flash::GrowingRing { p, frame } => self.draw_growing_ring(&p, frame, rng),
            Flash::TurnedRing { p, frame } => {
                let mut m = self.draw_growing_ring(&p, frame, rng);
                if let Flash::GrowingRing { frame, .. } = self.shape {
                    self.shape = Flash::TurnedRing { p, frame };
                }
                for at in m.iter_mut().flat_map(|m| &mut m.positions) {
                    *at = add(self.pos, turn_back(self.rot, sub(*at, self.pos)));
                }
                m
            }
            Flash::Circle(p) => self.draw_circle(&p, view),
        }
    }

    /// Wedges side by side about the view, each as old as the disc.
    fn draw_disc(&mut self, p: &DiscParams, view: V3) -> Option<EffectMesh> {
        let s = &p.strips;
        let view = normalized(view);
        let out_way = cross(DOWN, view);
        let step = FULL_TURN / s.number as f32;
        let mut out = Points::default();
        for (n, strip) in self.strips.iter_mut().enumerate() {
            let frame = strip.frame;
            if frame == 0 {
                strip.length = if p.grow_time == 0 { p.radius } else { 0.0 };
                strip.color = STRIP_COLOR;
            } else if frame < s.life {
                let grown = frame as f32 * p.radius / p.grow_time as f32;
                strip.length = if p.grow_time == 0 || p.radius < grown { p.radius } else { grown };
                let angle = n as f32 * step;
                let edge = |a| scaled(turn_about(a, view, out_way), strip.length);
                out.positions.extend([edge(angle), edge(angle + step), [0.0; 3]]);
                let half = s.life >> 1;
                let t = if half <= frame { s.life - frame } else { frame };
                let color = color_blend(0, strip.color, t as f32 / half as f32);
                let color = color_multiply(color, self.color);
                let edge = color_multiply(p.color_out & RGB, color);
                out.colors.extend([edge, edge, color_multiply(p.color_in | INNER_ODD, color)]);
            } else if s.repeat {
                strip.frame = 0;
            }
            strip.frame += 1;
        }
        out.mesh_of(self.pos, self.scale, p.blend, WEDGE.len(), &WEDGE)
    }

    /// Wedges side by side about the view, all reaching further each tick.
    fn draw_circle(&mut self, p: &CircleParams, view: V3) -> Option<EffectMesh> {
        let s = &p.strips;
        let view = normalized(view);
        let out_way = normalized(cross(DOWN, view));
        let step = FULL_TURN / s.number as f32;
        let mut out = Points::default();
        for (n, strip) in self.strips.iter_mut().enumerate() {
            let frame = strip.frame;
            if s.life < frame {
                continue;
            }
            if frame == 0 {
                (strip.length, strip.rise, strip.color) = (p.radius, p.grows, STRIP_COLOR);
            } else {
                strip.length += strip.rise;
                strip.rise *= p.gain;
                let angle = n as f32 * step;
                let edge = |a| scaled(turn_about(a, view, out_way), strip.length);
                out.positions.extend([edge(angle), edge(angle + step), [0.0; 3]]);
                let color = color_blend(0, strip.color, fade_rate(frame, s.life, p.fades));
                let color = color_multiply(color, self.color);
                let edge = color_multiply(p.color_out & RGB, color);
                out.colors.extend([edge, edge, color_multiply(p.color_in | INNER_ODD, color)]);
            }
            strip.frame = if frame == s.life && s.repeat { 0 } else { frame + 1 };
        }
        let at = add(self.pos, scaled(view, p.behind));
        out.mesh_of(at, self.scale, p.blend, WEDGE.len(), &WEDGE)
    }

    fn draw_flying(&mut self, p: &FlyingParams, view: V3, rng: &mut Rng) -> Option<EffectMesh> {
        let s = &p.strips;
        let mut out = Points::default();
        for strip in &mut self.strips {
            let frame = strip.frame;
            if frame > s.life || (frame == s.life && !s.repeat) {
                // Past its life it stays as it is.
                strip.frame += i32::from(frame == s.life);
                continue;
            }
            if frame == s.life {
                restart(strip, s, rng);
                continue;
            }
            if frame == 0 {
                strip.length_max = rng.next_f32() * FULL_TURN;
                strip.length = (rng.next_f32() * SPHERE_REACH[0] + SPHERE_REACH[1]) * p.radius;
                strip.width_in = (rng.next_f32() * p.width_r + (1.0 - p.width_r)) * p.width;
                strip.turn = plus_minus(rng) * p.turn;
                (strip.rise, strip.spread) = (p.moved, p.speed);
                strip.color = STRIP_COLOR;
            } else if frame > 0 {
                strip.rise += strip.spread;
                strip.spread *= p.gain;
                strip.length_max += strip.turn;
                strip.way = turn_about(strip.length_max, view, normalized(cross(DOWN, view)));
                let side = scaled(normalized(cross(strip.way, view)), strip.width_in);
                let middle = scaled(strip.way, strip.rise);
                out.positions.extend([
                    scaled(strip.way, strip.length + strip.rise),
                    add(middle, side),
                    middle,
                    sub(middle, side),
                    scaled(strip.way, strip.rise - strip.length),
                ]);
                let color = color_blend(0, strip.color, fade_rate(frame, s.life, p.fades));
                let color = color_multiply(color, self.color);
                let (outer, inner) = (p.color_out & RGB, p.color_in & RGB);
                let m = |c| color_multiply(c, color);
                let edge = m(outer | PIPE_ALPHA);
                out.colors.extend([edge, m(outer), m(inner | PIPE_ALPHA), m(outer), edge]);
            }
            strip.frame += 1;
        }
        out.mesh(self.pos, self.scale, p.blend, &COLUMN)
    }

    fn draw_sphere(
        &mut self,
        p: &SphereParams,
        fades: Option<Fades>,
        view: V3,
        rng: &mut Rng,
    ) -> Option<EffectMesh> {
        let s = &p.strips;
        let mut out = Points::default();
        for (n, strip) in self.strips.iter_mut().enumerate() {
            let frame = strip.frame;
            if frame == 0 {
                // A random way across the view, a random reach and width, and a random turn.
                if fades.is_some() {
                    strip.rise = rng.next_f32() * FULL_TURN;
                } else {
                    let r = [plus_minus(rng), plus_minus(rng), plus_minus(rng)];
                    strip.way = normalized(cross(r, view));
                }
                strip.length_max = (rng.next_f32() * SPHERE_REACH[0] + SPHERE_REACH[1]) * p.radius;
                let k = (rng.next_f32() * SPHERE_WIDTH[0] + SPHERE_WIDTH[1]) * SPHERE_WIDTH[2];
                (strip.width_in, strip.width_out) = (k * p.width_in, k * p.width_out);
                strip.turn = plus_minus(rng) * p.turn;
                strip.length = if p.grow_time == 0 { p.radius } else { 0.0 };
                strip.color = STRIP_COLOR;
            } else if frame < s.life {
                if frame > 0 {
                    let grown = frame as f32 * p.radius / p.grow_time as f32;
                    strip.length = if p.grow_time == 0 || p.radius < grown { p.radius } else { grown };
                    if fades.is_some() {
                        // Its angle from straight across is kept, and follows the view.
                        strip.rise += strip.turn;
                        strip.way = turn_about(strip.rise, view, normalized(cross(DOWN, view)));
                    } else {
                        strip.way = turn_about(strip.turn, view, strip.way);
                    }
                    // Widths grow with the reach against the strip's own (the radius may pass it).
                    let share = strip.length / strip.length_max;
                    let side = normalized(cross(strip.way, view));
                    let (inner, outer) =
                        (scaled(side, strip.width_in * share), scaled(side, strip.width_out * share));
                    let end = scaled(strip.way, strip.length);
                    out.positions.extend([
                        add(end, outer),
                        sub(end, outer),
                        inner,
                        [0.0; 3],
                        scaled(inner, -1.0),
                    ]);
                    let color = color_blend(0, strip.color, rate(frame, s.life, fades));
                    let color = color_multiply(color, self.color);
                    out.colors.extend(ring_colors(n, color, p.color_in, p.color_out));
                }
            } else {
                restart(strip, s, rng);
            }
            strip.frame += 1;
        }
        out.mesh(self.pos, self.scale, p.blend, &FAN)
    }

    fn draw_ring(&mut self, p: &RingParams, fades: Option<Fades>, rng: &mut Rng) -> Option<EffectMesh> {
        let s = &p.strips;
        let mut out = Points::default();
        for (n, strip) in self.strips.iter_mut().enumerate() {
            let frame = strip.frame;
            if frame == 0 {
                strip.length_max = p.length;
                strip.length = if p.grow_time == 0 { p.length } else { 0.0 };
                strip.color = STRIP_COLOR;
            } else if frame < s.life {
                if frame > 0 {
                    let grown = frame as f32 * p.length / p.grow_time as f32;
                    strip.length = if p.grow_time == 0 || p.length < grown { p.length } else { grown };
                    strip.turn += p.turn;
                    let (c, lean) = ways(strip.turn, p.spread);
                    let side = normalized(cross(c, lean));
                    let share = strip.length / strip.length_max;
                    let (inner, outer) =
                        (scaled(side, p.width_in * share), scaled(side, p.width_out * share));
                    let base = scaled(c, p.radius);
                    let end = add(base, scaled(lean, strip.length));
                    out.positions.extend([
                        add(end, outer),
                        sub(end, outer),
                        add(base, inner),
                        base,
                        sub(base, inner),
                    ]);
                    let color = color_blend(0, strip.color, rate(frame, s.life, fades));
                    let color = color_multiply(color, self.color);
                    out.colors.extend(ring_colors(n, color, p.color_in, p.color_out));
                }
            } else {
                restart(strip, s, rng);
            }
            strip.frame += 1;
        }
        out.mesh(self.pos, self.scale, p.blend, &FAN)
    }

    fn draw_pipe(&mut self, p: &PipeParams, rng: &mut Rng) -> Option<EffectMesh> {
        let s = &p.strips;
        let mut out = Points::default();
        for strip in &mut self.strips {
            let frame = strip.frame;
            if frame == 0 {
                strip.color = STRIP_COLOR;
                strip.length = (rng.next_f32() * PIPE_LENGTH[0] + PIPE_LENGTH[1]) * p.length;
                let k = rng.next_f32() * PIPE_WIDTH[0] + PIPE_WIDTH[1];
                (strip.width_in, strip.width_out, strip.rise) = (k * p.width_in, k * p.width_out, 0.0);
            } else if frame < s.life {
                if frame > 0 {
                    strip.turn += p.turn;
                    let (c, lean) = ways(strip.turn, p.spread);
                    let side = normalized(cross(c, lean));
                    let width = scaled(side, strip.width_in);
                    let base = scaled(c, p.radius);
                    let middle = add(base, scaled(lean, strip.rise));
                    out.positions.extend([
                        add(base, scaled(lean, strip.length + strip.rise)),
                        add(middle, width),
                        middle,
                        sub(middle, width),
                        add(base, scaled(lean, strip.rise - strip.length)),
                    ]);
                    strip.rise += p.rise;
                    let color = color_blend(0, strip.color, fade_rate(strip.frame, s.life, p.fades));
                    let color = color_multiply(color, self.color);
                    let (outer, inner) = (p.color_out & RGB, p.color_in & RGB);
                    let m = |c| color_multiply(c, color);
                    let edge = m(outer | PIPE_ALPHA);
                    out.colors.extend([edge, m(outer), m(inner | PIPE_ALPHA), m(outer), edge]);
                }
            } else {
                restart(strip, s, rng);
            }
            strip.frame += 1;
        }
        out.mesh(self.pos, self.scale, p.blend, &COLUMN)
    }

    fn draw_growing_ring(&mut self, p: &GrowingRingParams, frame: i32, rng: &mut Rng) -> Option<EffectMesh> {
        let s = &p.strips;
        let t = if s.life < 1 { 1.0 } else { frame as f32 / s.life as f32 };
        let lerp = |v: [f32; 2]| (v[1] - v[0]) * t + v[0];
        let radius = lerp(p.radius);
        let k = if p.radius[0] > 0.0 { p.radius[1] / p.radius[0] } else { p.radius[1] };
        let width_in = (p.width_in * k - p.width_in) * t + p.width_in;
        let width_out = (p.width_out * k - p.width_out) * t + p.width_out;
        let length = lerp(p.length);
        let mut out = Points::default();
        for (n, strip) in self.strips.iter_mut().enumerate() {
            let age = strip.frame;
            if age == 0 {
                strip.spread = p.spread[0];
                strip.color = STRIP_COLOR;
            } else if age < s.life {
                if age > 0 {
                    strip.spread = age as f32 / s.life as f32 * (p.spread[1] - p.spread[0]) + p.spread[0];
                    strip.turn += p.turn;
                    let (c, lean) = ways(strip.turn, strip.spread);
                    let side = normalized(cross(c, lean));
                    let (inner, outer) = (scaled(side, width_in), scaled(side, width_out));
                    let base = scaled(c, radius);
                    let end = add(base, scaled(lean, length));
                    out.positions.extend([
                        add(end, outer),
                        sub(end, outer),
                        add(base, inner),
                        base,
                        sub(base, inner),
                    ]);
                    let color = color_blend(0, strip.color, fade_rate(age, s.life, p.fades));
                    let color = color_multiply(color, self.color);
                    out.colors.extend(ring_colors(n, color, p.color_in, p.color_out));
                }
            } else {
                restart(strip, s, rng);
            }
            strip.frame += 1;
        }
        // The shape's own age starts again when it reaches the strips' life.
        let next = if frame != s.life { frame + 1 } else { 0 };
        self.shape = Flash::GrowingRing { p: *p, frame: next };
        out.mesh(self.pos, self.scale, p.blend, &FAN)
    }
}

/// The shape of procedure `kind` whose parameters start at `at`, if it is one of the flash shapes.
pub fn parse(kind: u32, d: &[u8], at: usize) -> Option<Result<Flash>> {
    Some(match kind {
        SPHERE => SphereParams::parse(d, at).map(Flash::Sphere),
        RING => RingParams::parse(d, at).map(Flash::Ring),
        PIPE => PipeParams::parse(d, at).map(Flash::Pipe),
        GROWING_RING => GrowingRingParams::parse(d, at).map(|p| Flash::GrowingRing { p, frame: 0 }),
        TURNED_RING => GrowingRingParams::parse(d, at).map(|p| Flash::TurnedRing { p, frame: 0 }),
        CIRCLE => CircleParams::parse(d, at).map(Flash::Circle),
        DISC => DiscParams::parse(d, at).map(Flash::Disc),
        FADING_SPHERE => fading_sphere(d, at),
        FLYING_SPHERE => FlyingParams::parse(d, at).map(Flash::Flying),
        FADING_RING => fading_ring(d, at),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Settings with their position first, then these words (floats as bits).
    fn settings(words: &[u32]) -> Vec<u8> {
        [0; 4].iter().chain(words).flat_map(|w| w.to_le_bytes()).collect()
    }

    fn drawn(kind: u32, words: &[u32], ticks: usize) -> Option<EffectMesh> {
        let mut rng = Rng::seeded(3);
        let shape = parse(kind, &settings(words), 0).unwrap().unwrap();
        let mut f = FlashShape::new(shape, &mut rng);
        (0..ticks).map(|_| f.draw(&mut rng, [0.0, 0.0, 1.0])).last().unwrap()
    }

    fn far(m: &EffectMesh) -> f32 {
        m.positions.iter().map(|p| p.iter().map(|v| v * v).sum::<f32>().sqrt()).fold(0.0, f32::max)
    }

    #[test]
    fn a_disc_is_whole_and_grows() {
        let f = f32::to_bits;
        // Eight wedges, 20 ticks, grown to 100 in 10.
        let words = [8, 0, 20, 10, 0xFF_FFFF, 0xFF, f(100.0), 2];
        let m = drawn(DISC, &words, 6).unwrap();
        assert_eq!((m.material, m.positions.len(), m.indices.len()), (2, 24, 24));
        assert!((far(&m) - 50.0).abs() < 0.1);
        assert!(m.positions.iter().all(|p| p[2].abs() < 1e-3));
        assert!(drawn(DISC, &words, 22).is_none());
    }

    #[test]
    fn a_circle_grows_by_steps_some_way_behind_its_point() {
        let f = f32::to_bits;
        // Forty wedges, 70 ticks, from 255 on by -2.05 (times 0.995 a tick), 150 nearer the camera.
        let words = [40, 0, 70, 25, 30, 0x8056_8494, 0x8002_040C, f(255.0), f(-2.05), f(0.995), f(-150.0), 2];
        assert!(drawn(CIRCLE, &words, 1).is_none());
        let m = drawn(CIRCLE, &words, 3).unwrap();
        assert_eq!(m.positions.len(), 120);
        assert!(m.positions.iter().all(|p| (p[2] + 150.0).abs() < 1e-3));
        let reach = m.positions[0][0].hypot(m.positions[0][1]);
        assert!((reach - (255.0 - 2.05 - 2.05 * 0.995)).abs() < 0.01);
        // (The last tick of its life still shows, in no colour.)
        assert!(drawn(CIRCLE, &words, 72).is_none());
    }

    #[test]
    fn a_turned_ring_lies_as_its_part() {
        let f = f32::to_bits;
        let words = [
            13,
            0,
            120,
            5,
            0,
            5,
            0x8032_142C,
            0x8046_233C,
            f(4.2),
            f(1.0),
            f(1.0),
            f(1.0),
            f(200.0),
            f(200.0),
            0,
            0,
            f(0.02),
            2,
        ];
        let ring = |rot| {
            let mut rng = Rng::seeded(3);
            let shape = parse(TURNED_RING, &settings(&words), 0).unwrap().unwrap();
            let mut x = FlashShape::new(shape, &mut rng);
            x.rot = rot;
            (0..4).map(|_| x.draw(&mut rng, [0.0, 0.0, 1.0])).last().unwrap().unwrap()
        };
        let (flat, half) = (ring(UNTURNED), ring([1.0, 0.0, 0.0, 0.0]));
        for (a, b) in flat.positions.iter().zip(&half.positions) {
            assert!((a[0] - b[0]).abs() < 1e-3 && (a[1] + b[1]).abs() < 1e-3 && (a[2] + b[2]).abs() < 1e-3);
        }
    }

    #[test]
    fn strips_that_fade_by_set_times_and_those_that_fly_out() {
        let f = f32::to_bits;
        let sphere = [6, 0, 30, 5, 1, 0, 4, 4, 0xFF, 0xFF, f(2.0), f(4.0), f(90.0), f(0.0), 2];
        let m = drawn(FADING_SPHERE, &sphere, 20).unwrap();
        assert_eq!(m.positions.len(), 30);
        assert!((far(&m) - 90.0).abs() < 1.0);
        let ring = [6, 0, 30, 5, 1, 4, 4, 0xFF, 0xFF, f(2.0), f(4.0), f(50.0), f(20.0), f(0.0), f(0.0), 2];
        assert_eq!(drawn(FADING_RING, &ring, 20).unwrap().positions.len(), 30);
        let flying =
            [6, 0, 30, 1, 4, 4, 0xFF, 0xFF, f(3.0), f(0.0), f(10.0), f(0.0), f(5.0), f(2.0), f(1.0), 2];
        let reach = |n| far(&drawn(FLYING_SPHERE, &flying, n).unwrap());
        assert!((reach(12) - reach(2) - 20.0).abs() < 0.1);
    }

    const VIEW: V3 = [0.0, 0.0, 1.0];

    fn ring() -> RingParams {
        RingParams {
            strips: Strips { number: 4, repeat: false, life: 10, interval: 0 },
            grow_time: 0,
            color_in: 0x802A_3632,
            color_out: 0x8000_0000,
            width_in: 0.0,
            width_out: 100.0,
            radius: 0.0,
            length: 130.0,
            spread: 0.99,
            turn: 0.0,
            blend: 3,
        }
    }

    #[test]
    fn rings_start_waiting_and_draw_strips_of_five_points() {
        // Interval 0 counts as 1: every strip starts at once.
        let mut shape = FlashShape::new(Flash::Ring(ring()), &mut Rng::seeded(1));
        assert!(shape.strips.iter().all(|s| s.frame == 0));
        assert!((shape.strips[1].turn - (FIRST_TURN + FULL_TURN / 4.0)).abs() < 1e-6);
        let mut rng = Rng::seeded(2);
        assert_eq!(shape.draw(&mut rng, VIEW), None);
        shape.pos = [10.0, 20.0, 30.0];
        let m = shape.draw(&mut rng, VIEW).unwrap();
        assert_eq!((m.positions.len(), m.indices.len(), m.material), (20, 36, 3));
        // The base point of the first strip (turned to -z) stands at the centre; the strip reaches out and up.
        assert_eq!(m.positions[3], [10.0, 20.0, 30.0]);
        assert!(m.positions[0][1] < 20.0);
        // Faded in by 1 of half the life (alpha 0x80 / 5), then times the inner point's own alpha 0x40.
        let faded = color_multiply(color_blend(0, STRIP_COLOR, 0.2), SHAPE_COLOR);
        let inner = color_multiply(0x2A_3632 | INNER_EVEN, faded);
        assert_eq!(faded >> 24, 25);
        assert!((m.colors[3][3] - (inner >> 24) as f32 / 128.0).abs() < 1e-6);
    }

    #[test]
    fn sphere_strips_reach_out_across_the_view_and_grow() {
        let p = SphereParams {
            strips: Strips { number: 6, repeat: false, life: 60, interval: 0 },
            grow_time: 10,
            color_in: 0x8000_3862,
            color_out: 0x8020_0000,
            width_in: 15.0,
            width_out: 70.0,
            radius: 80.0,
            turn: 0.015,
            blend: 2,
        };
        let mut shape = FlashShape::new(Flash::Sphere(p), &mut Rng::seeded(1));
        let mut rng = Rng::seeded(6);
        assert_eq!(shape.draw(&mut rng, VIEW), None);
        let reach = |m: &EffectMesh, s: usize| {
            let e = scaled(add(m.positions[s * POINTS], m.positions[s * POINTS + 1]), 0.5);
            e.iter().map(|v| v * v).sum::<f32>().sqrt()
        };
        let m = shape.draw(&mut rng, VIEW).unwrap();
        assert_eq!((m.positions.len(), m.indices.len(), m.material), (30, 54, 2));
        // The middle point stands at the centre; the strips reach out a tenth of the radius, across the view.
        assert_eq!(m.positions[3], [0.0; 3]);
        assert!((reach(&m, 0) - 8.0).abs() < 1e-3);
        assert!(m.positions.iter().all(|v| v[2].abs() < 1e-3));
        for _ in 0..10 {
            shape.draw(&mut rng, VIEW);
        }
        let m = shape.draw(&mut rng, VIEW).unwrap();
        assert!((0..6).all(|s| (reach(&m, s) - 80.0).abs() < 1e-3));
    }

    #[test]
    fn strips_past_life_stop_unless_they_repeat() {
        let mut p = ring();
        p.strips.life = 2;
        let mut shape = FlashShape::new(Flash::Ring(p), &mut Rng::seeded(1));
        let mut rng = Rng::seeded(3);
        shape.draw(&mut rng, VIEW);
        assert!(shape.draw(&mut rng, VIEW).is_some());
        assert_eq!(shape.draw(&mut rng, VIEW), None);
        assert_eq!(shape.draw(&mut rng, VIEW), None);
    }

    #[test]
    fn pipes_rise_and_growing_rings_grow() {
        let pipe = PipeParams {
            strips: Strips { number: 2, repeat: false, life: 15, interval: 0 },
            fades: Fades { fade_in: 5, fade_out: 5 },
            color_in: 0x8028_0A0A,
            color_out: 0x8007_0003,
            width_in: 130.0,
            width_out: 100.0,
            radius: 80.0,
            length: 500.0,
            spread: 0.0,
            turn: 0.0,
            rise: -45.0,
            blend: 2,
        };
        let mut shape = FlashShape::new(Flash::Pipe(pipe), &mut Rng::seeded(1));
        let mut rng = Rng::seeded(4);
        shape.draw(&mut rng, VIEW);
        let a = shape.draw(&mut rng, VIEW).unwrap();
        let b = shape.draw(&mut rng, VIEW).unwrap();
        // Spread 0 leans straight up (y down): the middle point rises by the rise each tick.
        assert!(
            (a.positions[2][1] - b.positions[2][1] + 45.0).abs() < 1e-3,
            "{:?}",
            (a.positions[2], b.positions[2])
        );
        assert_eq!(a.indices.len(), 24);

        let grow = GrowingRingParams {
            strips: Strips { number: 3, repeat: false, life: 20, interval: 0 },
            fades: Fades { fade_in: 0, fade_out: 20 },
            color_in: 0x8028_0A08,
            color_out: 0x8007_0008,
            width_in: 60.0,
            width_out: 80.0,
            radius: [70.0, 120.0],
            length: [150.0, 300.0],
            spread: [0.01, 0.75],
            turn: 0.1,
            blend: 2,
        };
        let mut shape = FlashShape::new(Flash::GrowingRing { p: grow, frame: 0 }, &mut Rng::seeded(1));
        for _ in 0..21 {
            shape.draw(&mut rng, VIEW);
        }
        // The shape's age goes back to 0 once it reaches the life.
        let Flash::GrowingRing { frame, .. } = shape.shape else { unreachable!() };
        assert_eq!(frame, 0);
    }
}
