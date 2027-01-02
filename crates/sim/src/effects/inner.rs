//! Parts that play a whole effect of their own, held in the same file: several around a circle, in a spiral, at the ends of
//! lightning, behind the points of an unseen model, or just where the part is.

use super::led::LED;
use super::spells::{MODELS_APART, words};
use super::*;

/// The cut of an inner effect that plays.
const INNER_CUT: u8 = 2;
/// Parts of inner effects are told apart by this much.
const PARTS_APART: usize = 64;
const UNTURNED: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

fn inner(
    d: &[u8],
    at: usize,
    record: Option<&[u32; 3]>,
    rng: &mut Rng,
    unported: &mut HashSet<u32>,
) -> Option<Effect> {
    let d = d.get(at + record?[1] as usize..)?;
    Some(Effect::new("inner", d, INNER_CUT, ([0.0; 3], UNTURNED), 0.0, rng, unported))
}

/// Plays `e` at `at` for a tick, as number `k` of part `n`.
fn play(e: &mut Effect, (at, rot): (V3, [f32; 4]), color: u32, (n, k): (usize, usize), c: &mut Canvas) {
    e.place_at(at, rot);
    e.draw_on(color, (n + 1 + MODELS_APART * (k + 1)) * PARTS_APART, c);
}

fn faded(color: u32, rate: f32) -> u32 {
    color_blend(color & 0xFF_FFFF, color, rate)
}

/// Ticks to wait before the first of a part's own, as a negative age.
fn late(timing: i32, rng: &mut Rng) -> i32 {
    if timing < 1 { 0 } else { -((rng.next_u32() % timing as u32) as i32) }
}

/// Where one of several effects is around the middle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Place {
    frame: i32,
    radius: f32,
    widens: f32,
    angle: f32,
    turns: f32,
    height: f32,
    climbs: f32,
}

/// Effects that close in on (or spread from) a point as they go around it, or that rise around it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Circling {
    life: i32,
    fades: Fades,
    /// How far out at first and last, and how much each varies.
    radius: [f32; 2],
    radius_spread: [f32; 2],
    /// How fast they turn, how much that varies, and its gain.
    turn: [f32; 3],
    /// The same of their rise, and how high they may begin (none: they stay level, evenly around).
    climb: Option<([f32; 3], f32)>,
    each: Vec<(Place, Effect)>,
    scale: f32,
}

impl Circling {
    pub(super) fn parse(
        d: &[u8],
        at: usize,
        records: &[[u32; 3]],
        rises: bool,
        rng: &mut Rng,
        unported: &mut HashSet<u32>,
    ) -> Option<Self> {
        // (A place and a turn come first.)
        let w = words::<16>(d, at + records.first()?[1] as usize + 84)?;
        let f = |k: usize| f32::from_bits(w[k]);
        let e = inner(d, at, records.get(1), rng, unported)?;
        let each = (0..w[1])
            .map(|_| (Place { frame: late(w[2] as i32, rng), ..Place::default() }, e.clone()))
            .collect();
        let (out, turn) = if rises { (11, [f(5), f(6), f(7)]) } else { (5, [f(9), f(11), f(10)]) };
        Some(Self {
            life: w[0] as i32,
            fades: Fades { fade_in: w[3] as i32, fade_out: w[4] as i32 },
            radius: [f(out), f(out + 1)],
            radius_spread: [f(out + 2), f(out + 3)],
            turn,
            climb: rises.then(|| ([f(8), f(9), f(10)], f(15))),
            each,
            scale: 1.0,
        })
    }

    pub(super) fn effects(&mut self) -> impl Iterator<Item = &mut Effect> {
        self.each.iter_mut().map(|e| &mut e.1)
    }

    pub(super) fn set_scale(&mut self, s: f32) {
        self.scale = s;
    }

    pub(super) fn draw(&mut self, at: V3, color: u32, n: usize, c: &mut Canvas) {
        let number = self.each.len();
        for (k, (s, e)) in self.each.iter_mut().enumerate() {
            let t = s.frame;
            s.frame += 1;
            if t < 0 || self.life < t || self.life == 0 {
                continue;
            }
            if t == 0 {
                if let Some((climb, height)) = self.climb {
                    s.height = -height * c.rng.next_f32();
                    s.climbs = spread(c.rng, climb[1]) * climb[0];
                    s.angle = c.rng.next_f32() * FULL_TURN;
                    s.turns = spread(c.rng, self.turn[1]) * self.turn[0];
                }
                s.radius = spread(c.rng, self.radius_spread[0]) * self.radius[0] * self.scale;
                let last = spread(c.rng, self.radius_spread[1]) * self.radius[1] * self.scale;
                s.widens = (last - s.radius) / self.life as f32;
                if self.climb.is_none() {
                    s.angle = FULL_TURN / number as f32 * k as f32;
                    s.turns = spread(c.rng, self.turn[1]) * self.turn[0];
                } else {
                    e.set_scale(self.scale);
                }
            }
            let place = add(at, [s.radius * cos(s.angle), s.height, s.radius * sin(s.angle)]);
            s.height += s.climbs;
            s.radius += s.widens;
            s.angle += s.turns;
            s.turns *= self.turn[2];
            s.climbs *= self.climb.map_or(1.0, |v| v.0[2]);
            let color = faded(color, fade_rate(t, self.life, self.fades));
            play(e, (place, UNTURNED), color, (n, k), c);
        }
    }
}

/// One of several lightning bolts from a point, with an effect at either end.
#[derive(Clone, Debug, PartialEq)]
struct Ray {
    frame: i32,
    angle: f32,
    reach: f32,
    turn: f32,
    turns: f32,
    bolts: Bolts,
    ends: [Effect; 2],
}

/// Lightning that reaches out from a point to effects all around it, tumbling.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Rays {
    repeat: bool,
    life: i32,
    timing: i32,
    fades: Fades,
    reach: f32,
    reach_spread: f32,
    turn: f32,
    turn_spread: f32,
    each: Vec<Ray>,
}

impl Rays {
    pub(super) fn parse(
        d: &[u8],
        at: usize,
        records: &[[u32; 3]],
        rng: &mut Rng,
        unported: &mut HashSet<u32>,
    ) -> Option<Self> {
        let w = words::<31>(d, at + records.first()?[1] as usize + 16)?;
        let f = |k: usize| f32::from_bits(w[k]);
        let bolts = BoltParams {
            ends: [[f(10), f(11), f(12)], [f(14), f(15), f(16)]],
            blend: w[18],
            number: w[19],
            life: w[20],
            refraction: f(21),
            interval: w[22] as i32,
            refresh: w[23] as i32,
            split: w[24] as u16,
            width_border: f(27),
            width_edge: f(29),
            colors: [w[30], w[28], w[26]],
        };
        let ends =
            [inner(d, at, records.get(1), rng, unported)?, inner(d, at, records.get(2), rng, unported)?];
        let timing = (w[3] as i32).max(1);
        let each = (0..w[2]).map(|_| {
            let bolts = Bolts::new(bolts, 0.0, rng);
            let frame = late(timing, rng);
            Ray { frame, angle: 0.0, reach: 0.0, turn: 0.0, turns: 0.0, bolts, ends: ends.clone() }
        });
        Some(Self {
            each: each.collect(),
            repeat: w[0] & 0xFF != 0,
            life: w[1] as i32,
            timing,
            fades: Fades { fade_in: w[4] as i32, fade_out: w[5] as i32 },
            reach: f(6),
            reach_spread: f(7),
            turn: f(8),
            turn_spread: f(9),
        })
    }

    pub(super) fn effects(&mut self) -> impl Iterator<Item = &mut Effect> {
        self.each.iter_mut().flat_map(|e| &mut e.ends)
    }

    pub(super) fn draw(&mut self, at: V3, color: u32, n: usize, c: &mut Canvas) {
        const UP: V3 = [0.0, 1.0, 0.0];
        let (view, number) = (normalized(c.view), self.each.len());
        for (k, s) in self.each.iter_mut().enumerate() {
            let t = s.frame;
            if self.life < t || self.life == 0 {
                continue;
            }
            if t == 0 {
                s.angle = FULL_TURN / number as f32 * k as f32;
                s.reach = spread(c.rng, self.reach_spread) * self.reach;
                s.turn = 0.0;
                let way = if c.rng.next_u32() & 1 == 0 { -1.0 } else { 1.0 };
                s.turns = way * self.turn * spread(c.rng, self.turn_spread);
            }
            if t >= 0 {
                let way = turn_about(s.angle, view, normalized(cross(UP, view)));
                let way = turn_about(s.turn, normalized(cross(way, UP)), way);
                let far = add(at, scaled(way, s.reach));
                s.turn += s.turns;
                let color = faded(color, fade_rate(t, self.life, self.fades));
                s.bolts.ends = [far, at];
                s.bolts.color = color;
                c.out.extend(s.bolts.draw(c.rng, c.view));
                for (i, (e, at)) in s.ends.iter_mut().zip([at, far]).enumerate() {
                    play(e, (at, UNTURNED), color, (n, 2 * k + i), c);
                }
            }
            s.frame = if self.repeat && self.life <= t { late(self.timing, c.rng) } else { t + 1 };
        }
    }
}

/// An effect behind each point of an unseen model, from the moment that point moves.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Led {
    fades: Fades,
    /// Whether the model turns with the part.
    turns: bool,
    number: u32,
    paths: &'static [&'static [V3]],
    first: Effect,
    /// For each point, once it moves: how long its effect plays, and how long it has.
    each: Vec<(Option<(i32, i32)>, Effect)>,
    frame: i32,
    scale: f32,
}

/// How far a point goes before it counts as moving.
const MOVES: f32 = 1.0;

impl Led {
    pub(super) fn parse(
        d: &[u8],
        at: usize,
        records: &[[u32; 3]],
        turns: bool,
        rng: &mut Rng,
        unported: &mut HashSet<u32>,
    ) -> Option<Self> {
        let w = words::<2>(d, at + records.first()?[1] as usize + 16)?;
        Some(Self {
            fades: Fades { fade_in: w[0] as i32, fade_out: w[1] as i32 },
            turns,
            number: block_number(d, at + records.get(1)?[1] as usize, MODELS),
            paths: &[],
            first: inner(d, at, records.get(2), rng, unported)?,
            each: Vec::new(),
            frame: 0,
            scale: 1.0,
        })
    }

    pub(super) fn effects(&mut self) -> impl Iterator<Item = &mut Effect> {
        std::iter::once(&mut self.first).chain(self.each.iter_mut().map(|e| &mut e.1))
    }

    pub(super) fn set_model(&mut self, file: &dyn Fn(u32) -> Option<String>) {
        let name = file(self.number).unwrap_or_default();
        match LED.iter().find(|l| name.ends_with(l.0)) {
            Some(l) => self.paths = l.1,
            None => log::warn!("the way of {name} is not known"),
        }
    }

    pub(super) fn set_scale(&mut self, s: f32) {
        self.scale = s;
    }

    pub(super) fn draw(&mut self, (at, turned): (V3, [f32; 4]), color: u32, n: usize, c: &mut Canvas) {
        let t = self.frame;
        self.frame += 1;
        let length = self.paths.first().map_or(-1, |p| p.len() as i32 - 1);
        if length < t {
            return;
        }
        if t == 0 {
            self.first.set_scale(self.scale);
            self.each = vec![(None, self.first.clone()); self.paths.len()];
        }
        let rot = if self.turns { turned } else { UNTURNED };
        for (k, ((runs, e), path)) in self.each.iter_mut().zip(self.paths).enumerate() {
            let way = path[t as usize];
            if runs.is_none() {
                let gone = scaled(sub(way, path[0]), self.scale);
                *runs = (MOVES < dot(gone, gone).sqrt()).then_some((length - t, 0));
            }
            let Some((life, age)) = runs.as_mut().filter(|r| r.1 < r.0) else { continue };
            let Fades { fade_in, fade_out } = self.fades;
            let rate = if *age < fade_in {
                *age as f32 / fade_in as f32
            } else if fade_out < length - t || fade_out == 0 {
                1.0
            } else {
                (*life - *age) as f32 / fade_out as f32
            };
            *age += 1;
            let place = add(at, turn_back(rot, scaled(way, -self.scale)));
            play(e, (place, UNTURNED), faded(color, rate), (n, k), c);
        }
    }
}

/// An effect just where the part is, turned as it is.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Inner {
    life: i32,
    fades: Fades,
    frame: i32,
    pub(super) effect: Effect,
}

impl Inner {
    pub(super) fn parse(
        d: &[u8],
        at: usize,
        records: &[[u32; 3]],
        rng: &mut Rng,
        unported: &mut HashSet<u32>,
    ) -> Option<Self> {
        let w = words::<3>(d, at + records.first()?[1] as usize)?;
        let fades = Fades { fade_in: w[1] as i32, fade_out: w[2] as i32 };
        Some(Self {
            life: w[0] as i32,
            fades,
            frame: 0,
            effect: inner(d, at, records.get(1), rng, unported)?,
        })
    }

    pub(super) fn draw(&mut self, place: (V3, [f32; 4]), color: u32, n: usize, c: &mut Canvas) {
        if self.frame <= self.life {
            let color = faded(color, fade_rate(self.frame, self.life, self.fades));
            play(&mut self.effect, place, color, (n, 0), c);
            self.frame += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unseen_models_lead_by_all_their_points() {
        for (name, points) in LED {
            assert!(!points.is_empty() && points.iter().all(|p| p.len() == points[0].len()), "{name}");
        }
        let falls = LED.iter().find(|l| l.0 == "so0ce_0").unwrap().1[0];
        assert!(falls[0][1] > 500.0 && falls.last().unwrap().iter().all(|v| v.abs() < 1.0));
    }

    #[test]
    fn the_first_of_several_waits_less_than_their_time_apart() {
        let mut rng = Rng::seeded(5);
        assert!((0..50).all(|_| (-22..=0).contains(&late(23, &mut rng))));
        assert_eq!(late(0, &mut rng), 0);
    }
}
