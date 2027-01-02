//! Parts of common spells: fireballs and needles that fly in, cards that gather around their target, models that come
//! down in spirals, and beams from eyes.

use super::paths::{FLIGHTS, SPIRAL};
use super::*;
use crate::battle_camera::atan;
use crate::bolt_table::EYE_BOLTS;
use crate::effect_files::PICTURES;
use crate::particles::{Ribbons, to_float, vertex_color};

const TEXTURED: u16 = 4;
/// Models shown by one part are told apart by this much.
pub(super) const MODELS_APART: usize = 1 << 12;

pub(super) fn words<const N: usize>(d: &[u8], at: usize) -> Option<[u32; N]> {
    let mut out = [0; N];
    for (k, w) in out.iter_mut().enumerate() {
        *w = u32::from_le_bytes(d.get(at + 4 * k..at + 4 * k + 4)?.try_into().ok()?);
    }
    Some(out)
}

/// How a fireball comes: its fades, its size, and for each of its three trails how many puffs it leaves a tick, their size,
/// how much that varies and how far aside they go; and the tick its smoke begins.
#[derive(Clone, Copy, Debug, PartialEq)]
struct BallParams {
    fades: Fades,
    scale: f32,
    count: [i32; 3],
    size: [f32; 3],
    size_spread: [f32; 3],
    aside: [f32; 3],
    smoke: i32,
}

impl BallParams {
    const BYTES: usize = 80;

    fn parse(d: &[u8], at: usize) -> Option<Self> {
        // (A place comes first, which the part's own replaces.)
        let w = words::<16>(d, at + 16)?;
        let f = |k: usize| std::array::from_fn(|i| f32::from_bits(w[k + i]));
        Some(Self {
            fades: Fades { fade_in: w[0] as i32, fade_out: w[1] as i32 },
            scale: f32::from_bits(w[2]),
            count: std::array::from_fn(|i| w[3 + i] as i32),
            size: f(6),
            size_spread: f(9),
            aside: f(12),
            smoke: w[15] as i32,
        })
    }
}

/// A fireball that flies in on its target.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Fireball {
    /// The tick it sets out.
    from: i32,
    p: BallParams,
    /// The unseen model that leads it, and the flight that gives.
    leader: u32,
    flight: (V3, V3, i32),
    /// What flies, what bursts where it sets out, and the smoke.
    ball: Vec<Shape>,
    burst: Vec<Shape>,
    smoke: Box<Shape>,
    trails: Vec<Shape>,
    puffs: Vec<(V3, Shape)>,
    frame: i32,
    at: V3,
    burst_at: V3,
    smoke_at: V3,
}

/// What a fireball is made of besides what leads it: what flies, its trails, its burst and its smoke.
const BALL_PARTS: usize = 5;
const TRAILS: usize = 3;
const BURST_PARTS: usize = 5;

/// The fireballs of a part: one, or three with a tick each to set out.
pub(super) fn fireballs(
    d: &[u8],
    at: usize,
    records: &[[u32; 3]],
    three: bool,
    rng: &mut Rng,
    unported: &mut HashSet<u32>,
) -> Option<Vec<Fireball>> {
    let params = at + records.first()?[1] as usize;
    let number = if three { 3 } else { 1 };
    let times = if three { words::<3>(d, params)? } else { [0; 3] };
    let first = params + if three { 12 } else { 0 };
    let mut part = |n: usize, kind: u16| {
        let offset = at as u32 + records.get(n)?[1];
        shape(d, &EffectPart { kind, offset, ..EffectPart::default() }, 0.0, rng, unported)
    };
    let mut n = 1 + number;
    let mut take = |kinds: &[u16]| -> Option<Vec<Shape>> {
        let v = kinds.iter().enumerate().map(|(k, &kind)| part(n + k, kind)).collect();
        n += kinds.len();
        v
    };
    let ball = take(&[PARTICLE_PART, PARTICLE_PART, PARTICLE_PART, PARTICLE_PART, MODEL_PART])?;
    let trails = take(&[PARTICLE_PART; TRAILS])?;
    let burst = take(&[PARTICLE_PART, PARTICLE_PART, PARTICLE_PART, PARTICLE_PART, PROCEDURE_PARTS[1]])?;
    let smoke = Box::new(take(&[PARTICLE_PART])?.remove(0));
    debug_assert!(ball.len() == BALL_PARTS && burst.len() == BURST_PARTS);
    (0..number)
        .map(|k| {
            let p = BallParams::parse(d, first + k * BallParams::BYTES)?;
            let mut ball = ball.clone();
            ball.iter_mut().for_each(|s| s.set_scale(p.scale));
            Some(Fireball {
                from: times[k] as i32,
                p,
                leader: block_number(d, at + records.get(1 + k)?[1] as usize, MODELS),
                flight: ([0.0; 3], [0.0; 3], 0),
                ball,
                burst: burst.clone(),
                smoke: smoke.clone(),
                trails: trails.clone(),
                puffs: Vec::new(),
                frame: 0,
                at: [0.0; 3],
                burst_at: [0.0; 3],
                smoke_at: [0.0; 3],
            })
        })
        .collect()
}

/// The rotation of what looks along `ahead`.
fn looking(ahead: V3) -> [f32; 4] {
    let (yaw, pitch) = (ahead[0].atan2(ahead[2]), -ahead[1].clamp(-1.0, 1.0).asin());
    let (s, c) = (pitch * 0.5).sin_cos();
    let [x, y, z, w] = quat_mul(quat_y(yaw), [s, 0.0, 0.0, c]);
    [-x, -y, -z, w]
}

impl Fireball {
    fn shapes(&mut self) -> impl Iterator<Item = &mut Shape> {
        let puffs = self.puffs.iter_mut().map(|p| &mut p.1);
        let moving = self.ball.iter_mut().chain(&mut self.burst).chain(&mut self.trails).chain(puffs);
        moving.chain(std::iter::once(&mut *self.smoke))
    }

    pub(super) fn set_pictures(&mut self, file: &dyn Fn(u32) -> Picture) {
        self.shapes().for_each(|s| s.set_pictures(file));
    }

    pub(super) fn set_models(&mut self, file: &dyn Fn(u32) -> Option<String>) {
        let name = file(self.leader).unwrap_or_default();
        match FLIGHTS.iter().find(|f| name.ends_with(f.0)) {
            Some(&(_, from, to, ticks)) => self.flight = (from, to, ticks),
            None => log::warn!("the flight of {name} is not known"),
        }
        self.shapes().for_each(|s| s.set_models(file));
    }

    /// One tick, at the target at `to`; `k`: which of the part's fireballs.
    pub(super) fn draw(
        &mut self,
        to: V3,
        turned: [f32; 4],
        color: u32,
        (n, k): (usize, usize),
        c: &mut Canvas,
    ) {
        let (start, end, ticks) = self.flight;
        let t = self.frame;
        self.frame += 1;
        // It comes from where the skill's user stands.
        let rot = c.from.map_or(turned, |from| looking(normalized(sub(to, from))));
        let way = lerp(start, end, (t as f32 / ticks.max(1) as f32).min(1.0));
        let before = std::mem::replace(&mut self.at, add(to, turn_back(rot, scaled(way, -1.0))));
        let flies = (1..ticks).contains(&t);
        if flies {
            let faded = color_blend(color & 0xFF_FFFF, color, fade_rate(t, ticks, self.p.fades));
            for (i, s) in self.ball.iter_mut().enumerate() {
                // (The model is a tick behind, and not turned.)
                let (at, rot) =
                    if i == BALL_PARTS - 1 { (before, [0.0, 0.0, 0.0, 1.0]) } else { (self.at, turned) };
                s.draw((at, rot), faded, n + MODELS_APART * (k + 1), c);
            }
        }
        if t == 0 {
            self.burst_at = self.at;
        }
        for s in &mut self.burst {
            s.draw((self.burst_at, rot), color, n, c);
        }
        if t == self.p.smoke {
            self.smoke_at = self.at;
        }
        if t >= self.p.smoke {
            self.smoke.draw((self.smoke_at, rot), color, n, c);
        }
        if flies {
            let across = normalized(cross(c.view, sub(self.at, before)));
            for (i, trail) in self.trails.iter().enumerate() {
                let count = self.p.count[i];
                let step = scaled(sub(self.at, before), 1.0 / count.max(1) as f32);
                let mut at = before;
                for _ in 0..count {
                    let mut puff = trail.clone();
                    puff.set_scale(self.p.size[i] * self.p.scale * spread(c.rng, self.p.size_spread[i]));
                    at = add(add(at, step), scaled(across, plus_minus(c.rng) * self.p.aside[i]));
                    self.puffs.push((at, puff));
                }
            }
        }
        for (at, puff) in &mut self.puffs {
            puff.draw((*at, rot), color, n, c);
        }
    }
}

fn lerp(a: V3, b: V3, t: f32) -> V3 {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// A card's way: how far around, how far out and how high it is, and how these change.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Card {
    frame: i32,
    angle: f32,
    radius: f32,
    height: f32,
    closes: f32,
    rolls: f32,
    climbs: f32,
}

/// Cards that gather in a spiral around a point and wait there, where something lights up on each.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Cards {
    blend: u32,
    /// Width and height of a card.
    size: [f32; 2],
    repeat: bool,
    /// How many go around at once.
    around: u32,
    fades: Fades,
    life: i32,
    wait: i32,
    climb: [f32; 2],
    climb_spread: f32,
    roll: [f32; 2],
    radius: [f32; 2],
    radius_spread: [f32; 2],
    shake: Option<f32>,
    cards: Vec<Card>,
    /// What lights up, from which tick, and on every how many cards.
    lights: Vec<Shape>,
    lights_from: i32,
    lights_each: usize,
    picture: Picture,
    pub(super) scale: f32,
}

impl Cards {
    pub(super) fn parse(
        d: &[u8],
        at: usize,
        records: &[[u32; 3]],
        rng: &mut Rng,
        unported: &mut HashSet<u32>,
    ) -> Option<Self> {
        let w = words::<29>(d, at + records.first()?[1] as usize)?;
        let f = |k: usize| f32::from_bits(w[k]);
        let (number, around, apart) = (w[8], w[9].max(1), (w[10] as i32).max(1));
        let each = w[28].max(1);
        let lights = if w[26] & 0xFF != 0 {
            let part = EffectPart {
                kind: PROCEDURE_PARTS[1],
                offset: at as u32 + records.get(2)?[1],
                ..EffectPart::default()
            };
            vec![shape(d, &part, 0.0, rng, unported)?; number.div_ceil(each) as usize]
        } else {
            Vec::new()
        };
        let mut first = 0;
        let cards = (0..number)
            .map(|n| {
                let card = Card { frame: first - (rng.next_u32() % apart as u32) as i32, ..Card::default() };
                if (n + 1) % around == 0 {
                    first -= apart;
                }
                card
            })
            .collect();
        Some(Self {
            size: [f(4), f(5)],
            blend: w[6],
            repeat: w[7] & 0xFF != 0,
            around,
            fades: Fades { fade_in: w[11] as i32, fade_out: w[12] as i32 },
            life: w[13] as i32,
            wait: w[14] as i32,
            climb: [f(15), f(16)],
            roll: [f(17), f(18)],
            radius: [f(19), f(20)],
            radius_spread: [f(21), f(22)],
            climb_spread: f(23),
            shake: (w[24] & 0xFF != 0).then(|| f(25)),
            cards,
            lights,
            lights_from: w[27] as i32,
            lights_each: each as usize,
            picture: Picture::Own(block_number(d, at + records.get(1)?[1] as usize, PICTURES)),
            scale: 1.0,
        })
    }

    pub(super) fn set_pictures(&mut self, file: &dyn Fn(u32) -> Picture) {
        if let Picture::Own(n) = self.picture {
            self.picture = file(n);
        }
        self.lights.iter_mut().for_each(|s| s.set_pictures(file));
    }

    fn start(&mut self, n: usize, rng: &mut Rng) {
        let part = FULL_TURN / self.around as f32;
        let angle = (n as u32 % self.around) as f32 * part + part * 0.5 * rng.next_f32();
        let radius = spread(rng, self.radius_spread[0]) * self.radius[0];
        let end = spread(rng, self.radius_spread[1]) * self.radius[1];
        self.cards[n] = Card {
            frame: 0,
            angle,
            radius,
            height: 0.0,
            closes: (end - radius) / self.life as f32,
            climbs: spread(rng, self.climb_spread) * self.climb[0],
            rolls: self.roll[0],
        };
    }

    /// A card's corners: three pairs along its way, the upper ones first; and its middle.
    fn corners(&self, s: &Card, angle: f32) -> ([V3; 6], V3) {
        let [half, rise] = self.size.map(|v| v * 0.5);
        let mut angle = angle;
        let mut round = [cos(angle) * s.radius, s.height, sin(angle) * s.radius];
        let mut at = round;
        let (mut out, mut middle) = ([[0.0; 3]; 6], [0.0; 3]);
        for k in 0..3 {
            angle += atan(half / s.radius);
            let next = [cos(angle) * s.radius, round[1] + s.climbs, sin(angle) * s.radius];
            let way = normalized(sub(next, round));
            round = next;
            at = add(at, scaled(way, half));
            let up = scaled(normalized(cross(way, [at[0], 0.0, at[2]])), rise);
            (out[k], out[k + 3]) = (add(at, up), sub(at, up));
            if k == 1 {
                middle = at;
            }
        }
        (out, middle)
    }

    pub(super) fn draw(&mut self, pos: V3, turned: [f32; 4], color: u32, n: usize, c: &mut Canvas) {
        const CORNERS: [[f32; 2]; 6] =
            [[1.0, 1.0], [0.5, 1.0], [0.0, 1.0], [1.0, 0.0], [0.5, 0.0], [0.0, 0.0]];
        const FACES: [u32; 12] = [0, 1, 4, 0, 4, 3, 1, 2, 5, 1, 5, 4];
        let mut m = EffectMesh {
            material: self.blend as u16 + TEXTURED,
            picture: Some(self.picture.clone()),
            ..EffectMesh::default()
        };
        let whole = self.life + self.wait;
        for k in 0..self.cards.len() {
            let mut s = self.cards[k];
            let mut lit = None;
            if s.frame == 0 {
                self.start(k, c.rng);
                s = self.cards[k];
            } else if (1..=whole).contains(&s.frame) {
                let shown = color_blend(color & 0xFF_FFFF, color, fade_rate(s.frame, whole, self.fades));
                let shaken = match self.shake {
                    Some(by) if s.frame == self.life => by,
                    Some(by) if s.frame == self.life + 1 => -by,
                    _ => 0.0,
                };
                let (corners, middle) = self.corners(&s, s.angle + shaken);
                let base = m.positions.len() as u32;
                for (p, uv) in corners.into_iter().zip(CORNERS) {
                    m.positions.push(add(pos, scaled(p, self.scale)));
                    m.colors.push(std::array::from_fn(|i| (shown >> (8 * i) & 0xFF) as f32 / 128.0));
                    m.uvs.push(uv);
                }
                m.indices.extend(FACES.map(|i| base + i));
                lit = Some(middle);
                if s.frame < self.life {
                    s.radius += s.closes;
                    s.angle += s.rolls;
                    s.height += s.climbs;
                    s.rolls *= self.roll[1];
                    s.climbs *= self.climb[1];
                }
            }
            if self.repeat && whole <= s.frame {
                s.frame = -1;
            }
            if let Some(middle) = lit
                && self.lights_from <= s.frame
                && k % self.lights_each == 0
                && let Some(l) = self.lights.get_mut(k / self.lights_each)
            {
                l.draw((add(pos, scaled(middle, self.scale)), turned), color, n, c);
            }
            s.frame += 1;
            self.cards[k] = s;
        }
        if !m.indices.is_empty() {
            c.out.push(m);
        }
    }
}

/// Models that come down in spirals around a point.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Falling {
    number: u32,
    prefab: Option<String>,
    /// For each: its turn about the vertical, how much higher it starts, the ticks to wait, and its age.
    each: Vec<(f32, f32, u32, usize)>,
    pub(super) scale: f32,
}

const FALLING: usize = 8;
const FALLING_SIZE: f32 = 1.5;
const FALLING_HEIGHT: f32 = 150.0;
const FALLING_LOWER: f32 = 100.0;

impl Falling {
    pub(super) fn parse(d: &[u8], at: usize, records: &[[u32; 3]], rng: &mut Rng) -> Option<Self> {
        // (The first record is the unseen model that leads them, the same for all spells.)
        let number = block_number(d, at + records.get(1)?[1] as usize, MODELS);
        let each = (0..FALLING).map(|_| {
            let turn = plus_minus(rng) * FULL_TURN;
            (turn, rng.next_f32() * FALLING_HEIGHT, rng.next_u32() % 10, 0)
        });
        let each = each.collect();
        Some(Self { number, prefab: None, each, scale: 1.0 })
    }

    pub(super) fn set_models(&mut self, file: &dyn Fn(u32) -> Option<String>) {
        self.prefab = file(self.number);
    }

    pub(super) fn draw(&mut self, pos: V3, color: u32, n: usize, c: &mut Canvas) {
        for (k, (turn, higher, wait, age)) in self.each.iter_mut().enumerate() {
            if *wait > 0 {
                *wait -= 1;
                continue;
            }
            let rot = quat_y(*turn);
            let way = SPIRAL[(*age).min(SPIRAL.len() - 1)];
            *age += 1;
            let from = [pos[0], (pos[1] - *higher + FALLING_LOWER) * self.scale, pos[2]];
            let way = turn_back(rot, scaled(way, -FALLING_SIZE * self.scale));
            c.models.extend(self.prefab.clone().map(|prefab| EffectModel {
                key: (0, n + MODELS_APART * (k + 1)),
                prefab,
                pos: add(from, way),
                rot,
                scale: FALLING_SIZE,
                color,
            }));
        }
    }
}

/// A needle: how far from the middle of the swarm, how far around, and its age (below 0: to come).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Needle {
    frame: i32,
    radius: f32,
    angle: f32,
    /// Where it stood before it began to roll, around the middle.
    first: V3,
    at: V3,
}

/// Needles that fly from behind the skill's user to the part, rolling around their way, each with a ribbon behind it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Needles {
    life: i32,
    blend: u16,
    fades: Fades,
    speed: f32,
    gain: f32,
    roll: f32,
    /// A needle's sides, thickness and length, and the colours of its tip and its end.
    sides: u32,
    size: [f32; 2],
    colors: [u32; 2],
    each: Vec<Needle>,
    ribbons: Ribbons,
}

/// Where on a needle its ribbon begins.
const RIBBON_FROM: f32 = 0.75;

impl Needles {
    pub(super) fn parse(d: &[u8], at: usize, rng: &mut Rng) -> Option<Self> {
        // (A place comes first, which the part's own replaces.)
        let w = words::<19>(d, at + 16)?;
        let f = |k: usize| f32::from_bits(w[k]);
        let each: Vec<_> = (0..w[0])
            .map(|_| Needle {
                angle: rng.next_f32() * FULL_TURN,
                radius: (spread(rng, f(9)) * f(8)).trunc(),
                frame: -((rng.next_u32() % w[5].max(1)) as i32),
                ..Needle::default()
            })
            .collect();
        let blend = w[2] as u16;
        Some(Self {
            life: w[1] as i32,
            blend,
            fades: Fades { fade_in: w[3] as i32, fade_out: w[4] as i32 },
            speed: f(6),
            gain: f(7),
            roll: f(10),
            sides: w[11].max(3),
            size: [f(12), f(13)],
            colors: [w[14], w[15]],
            ribbons: Ribbons::new(each.len(), w[17] as u16, f(16), [w[18]; 2], false, blend),
            each,
        })
    }

    /// How far it has come after `t` ticks.
    fn way(&self, t: i32) -> f32 {
        let t = t as f32;
        self.gain * 0.5 * t * t + self.speed * t
    }

    pub(super) fn draw(&mut self, to: V3, color: u32, c: &mut Canvas) {
        let rot = c.from.map_or([0.0, 0.0, 0.0, 1.0], |from| looking(normalized(sub(to, from))));
        let ahead = turn_back(rot, [0.0, 0.0, 1.0]);
        let tail = scaled(ahead, -RIBBON_FROM * self.size[1]);
        let mut m = EffectMesh { material: self.blend, ..EffectMesh::default() };
        for n in 0..self.each.len() {
            let mut s = self.each[n];
            let t = s.frame;
            s.frame += 1;
            if t < 0 || self.life < t {
                self.ribbons.reset(n);
                self.each[n] = s;
                continue;
            }
            if t == 0 {
                s.first = turn_back(rot, [s.radius * cos(s.angle), s.radius * sin(s.angle), 0.0]);
            }
            let before = add(s.at, tail);
            let around = turn_about(s.angle, ahead, s.first);
            s.angle += self.roll;
            s.at = add(to, add(around, scaled(ahead, self.way(t) - self.way(self.life))));
            self.each[n] = s;
            let shown = color_blend(color & 0xFF_FFFF, color, fade_rate(t, self.life, self.fades));
            if t > 0 {
                // (Its ribbon is at where it is now, so the way runs from there back.)
                self.ribbons.set(n, (add(s.at, tail), before), shown, c.view);
            }
            if shown >= 0x100_0000 {
                self.needle(s.at, rot, to_float(shown), &mut m);
            }
        }
        self.ribbons.draw(c.out);
        if !m.positions.is_empty() {
            c.out.push(m);
        }
    }

    /// A needle with its tip at `at`: a face from the tip to each side of its end.
    fn needle(&self, at: V3, rot: [f32; 4], blend: [f32; 4], m: &mut EffectMesh) {
        let [thick, long] = self.size;
        let [tip, end] = self.colors.map(|c| vertex_color(c, blend));
        let corner = |k: u32| {
            let a = FULL_TURN / self.sides as f32 * k as f32;
            add(at, turn_back(rot, [thick * cos(a), thick * sin(a), -long]))
        };
        for k in 0..self.sides {
            let base = m.positions.len() as u32;
            m.positions.extend([corner(k), at, corner(k + 1)]);
            m.colors.extend([end, tip, end]);
            m.indices.extend([base, base + 1, base + 2]);
        }
    }
}

/// A model and another part that look from where they are at the first the skill reaches (where that was at first).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Aimed {
    parts: [Shape; 2],
    first: Option<V3>,
}

impl Aimed {
    pub(super) fn parse(
        d: &[u8],
        at: usize,
        records: &[[u32; 3]],
        rng: &mut Rng,
        unported: &mut HashSet<u32>,
    ) -> Option<Self> {
        let mut part = |k: usize, kind| {
            let offset = at as u32 + records.get(k)?[1];
            shape(d, &EffectPart { kind, offset, ..EffectPart::default() }, 0.0, rng, unported)
        };
        Some(Self { parts: [part(1, MODEL_PART)?, part(2, PROCEDURE_PARTS[1])?], first: None })
    }

    pub(super) fn set_pictures(&mut self, file: &dyn Fn(u32) -> Picture) {
        self.parts.iter_mut().for_each(|s| s.set_pictures(file));
    }

    pub(super) fn set_models(&mut self, file: &dyn Fn(u32) -> Option<String>) {
        self.parts.iter_mut().for_each(|s| s.set_models(file));
    }

    pub(super) fn draw(&mut self, at: V3, color: u32, n: usize, c: &mut Canvas) {
        self.first = self.first.or(c.first);
        let rot = self.first.map_or([0.0, 0.0, 0.0, 1.0], |first| looking(normalized(sub(first, at))));
        for s in &mut self.parts {
            s.draw((at, rot), color, n, c);
        }
    }
}

/// Half a beam from an eye to the first the skill reaches: lightning from `from` along its way, `length` long.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Beam {
    from: f32,
    length: f32,
    bolts: Bolts,
}

/// Where the near and the far half of a beam begin, and how long they are.
const BEAM_HALVES: [[f32; 2]; 2] = [[0.0, 375.0], [325.0, 225.0]];

impl Beam {
    pub(super) fn new(n: usize, alpha: f32, rng: &mut Rng) -> Self {
        let [from, length] = BEAM_HALVES[n % 2];
        Self { from, length, bolts: Bolts::new(EYE_BOLTS[n], alpha, rng) }
    }

    pub(super) fn draw(&mut self, at: V3, color: u32, c: &mut Canvas) {
        let Some(first) = c.first else { return };
        let way = normalized(sub(first, at));
        let near = add(at, scaled(way, self.from));
        self.bolts.ends = [near, add(near, scaled(way, self.length))];
        self.bolts.color = color;
        c.out.extend(self.bolts.draw(c.rng, c.view));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: V3, b: V3) {
        assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.02), "{a:?} is not {b:?}");
    }

    /// Runs `draw` once with a canvas; what it drew.
    fn on_canvas(rng: &mut Rng, draw: impl FnOnce(&mut Canvas)) -> Vec<EffectMesh> {
        let (mut order, mut out, mut sprites) = (Rng::seeded(1), Vec::new(), Vec::new());
        let (mut screen, mut models, eye) = (Overlay::default(), Vec::new(), Eye::default());
        draw(&mut Canvas {
            rng,
            order: &mut order,
            view: [-300.0, 100.0, -900.0],
            out: &mut out,
            sprites: &mut sprites,
            eye: &eye,
            screen: &mut screen,
            models: &mut models,
            aim: None,
            from: Some([100.0, -50.0, 300.0]),
            first: Some([0.0, -50.0, 0.0]),
        });
        out
    }

    #[test]
    fn needles_fly_as_the_originals() {
        let needle = Needle { radius: 80.0, angle: FULL_TURN * 0.25, ..Needle::default() };
        let mut x = Needles {
            life: 9,
            blend: 2,
            fades: Fades { fade_in: 7, fade_out: 1 },
            speed: 25.0,
            gain: 16.0,
            roll: 0.2,
            sides: 6,
            size: [12.0, 110.0],
            colors: [0xA0CF_646E, 0x0675_3C46],
            each: vec![needle],
            ribbons: Ribbons::new(1, 6, 3.3, [0x3C5A_3C3C; 2], false, 2),
        };
        let places = [
            [350.73, 2.45, 799.2],
            [339.3, -16.49, 769.96],
            [319.85, -36.31, 726.54],
            [292.54, -56.4, 668.83],
            [257.65, -76.22, 596.68],
            [215.53, -95.26, 509.92],
            [166.67, -113.15, 408.35],
            [111.59, -129.58, 291.76],
            [50.86, -144.4, 159.96],
            [-14.92, -157.56, 12.73],
        ];
        for (t, at) in places.into_iter().enumerate() {
            let out = on_canvas(&mut Rng::seeded(1), |c| x.draw([0.0, -80.0, 0.0], COLOR, c));
            close(x.each[0].at, at);
            if t == 2 {
                // Its ribbon, the newest points first, then the needle.
                close(out[0].positions[0], [342.77, -27.9, 805.55]);
                close(out[0].positions[1], [348.88, -29.13, 803.37]);
                close(out[0].positions[2], [362.16, -8.46, 848.94]);
                assert_eq!(out[1].positions.len(), 18);
            }
        }
        // Gone after its life.
        assert!(on_canvas(&mut Rng::seeded(1), |c| x.draw([0.0; 3], COLOR, c)).is_empty());
    }

    #[test]
    fn beams_run_from_the_eye_to_the_first_target() {
        let mut b = Beam::new(1, 0.0, &mut Rng::seeded(1));
        on_canvas(&mut Rng::seeded(1), |c| b.draw([100.0, -50.0, 300.0], COLOR, c));
        close(b.bolts.ends[0], [-2.77, -50.0, -8.32]);
        close(b.bolts.ends[1], [-73.93, -50.0, -221.78]);
    }

    #[test]
    fn cards_gather_as_the_originals() {
        let part = FULL_TURN / 5.0;
        let card = Card {
            frame: 1,
            angle: part * 0.25,
            radius: 200.0,
            height: 0.0,
            closes: (90.0 - 200.0) / 13.0,
            rolls: 0.18,
            climbs: -1.6,
        };
        let mut x = Cards {
            blend: 1,
            size: [60.0, 30.0],
            repeat: false,
            around: 5,
            fades: Fades { fade_in: 20, fade_out: 10 },
            life: 13,
            wait: 40,
            climb: [-1.6, 1.35],
            climb_spread: 1.0,
            roll: [0.18, 1.07],
            radius: [200.0, 90.0],
            radius_spread: [0.0; 2],
            shake: Some(0.015),
            cards: vec![card],
            lights: Vec::new(),
            lights_from: 19,
            lights_each: 1,
            picture: Picture::Own(0),
            scale: 1.0,
        };
        let mut first = vec![[0.0; 3]];
        for t in 1..=30 {
            let rot = [0.0, 0.0, 0.0, 1.0];
            let out = on_canvas(&mut Rng::seeded(1), |c| x.draw([0.0; 3], rot, COLOR, 0, c));
            first.push(out[0].positions[0]);
            if t == 1 {
                close(out[0].positions[5], [145.1, -19.81, 137.85]);
                assert_eq!(out[0].colors[0][3], 6.0 / 128.0);
            }
        }
        close(first[1], [178.5, 13.37, 90.25]);
        close(first[2], [151.77, 11.19, 116.87]);
        close(first[10], [-113.59, -70.78, 48.83]);
        close(first[30], [-77.36, -183.18, -60.68]);
    }

    #[test]
    fn what_looks_ahead_is_turned_ahead() {
        let ahead = normalized([-100.0, -30.0, -300.0]);
        close(turn_back(looking(ahead), [0.0, 0.0, 1.0]), ahead);
        close(turn_back(looking(ahead), [1.0, 0.0, 0.0]), [-0.949, 0.0, 0.316]);
    }
}
