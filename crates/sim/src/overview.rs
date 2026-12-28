//! The overviews of the town and of the world after it: the player is a mark moved across a map seen from above.

use crate::battle_shots::atan2;
use crate::collision::{Body, Collision};
use crate::scene::{Controlled, FollowCamera, Mark, Moving};
use crate::walk::WalkInput;

type Vec3 = [f32; 3];

/// How far the mark moves, and how far it sinks, per tick of movement.
const STEP: f32 = 16.0;
const SINK: f32 = 3.0;
/// The mark's height over the point the collision gives, and how near to walls it comes: in the town and later.
const FEET: [f32; 2] = [44.0 - 11.0, 44.0];
const REACH: [f32; 2] = [25.0, 30.0];
/// How far the mark sinks to find the ground when control begins.
const DROP: f32 = 20.0;
/// Degrees the mark leans in the town; later it stands on the slope of the ground, turning to a new one in so many ticks.
const LEAN: f32 = 40.0;
const TURN_TICKS: i32 = 8;
/// Ticks without control after control is given.
const NO_INPUT: i32 = 8;
/// The mark's size as it arrives and leaves, and its change per tick.
const SMALL: f32 = 0.1;
const GROWTH: f32 = 0.04;
const SHRINKING: f32 = 0.08;
/// The town, the first of the overviews.
const TOWN: i32 = 1;
const TOWN_Y: f32 = -40.0;

/// Where the camera is from the ground the mark is on: how far to the south, how high what it looks at is, and how high it is itself.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shot {
    back: f32,
    target: f32,
    eye: f32,
}

const fn shot(back: f32, target: f32, eye: f32) -> Shot {
    Shot { back, target, eye }
}

/// The camera of an overview: its shot at the northern and the southern end (and where these are), and the part of the map it
/// stays over.
#[derive(Clone, Copy, Debug, PartialEq)]
struct View {
    ends: [(f32, Shot); 2],
    over: Option<([f32; 2], [f32; 2])>,
}

const USUAL: Shot = shot(1200.0, -100.0, -1200.0);

fn view(field: i32) -> View {
    let same = |s| [(1.0, s), (0.0, s)];
    let (ends, over) = match field {
        TOWN => (same(shot(10.0, -50.0, -1450.0)), Some(([-595.0, 540.0], [-1100.0, 1100.0]))),
        2 => ([(3500.0, shot(1500.0, -200.0, -900.0)), (-4300.0, shot(700.0, -500.0, -1180.0))], None),
        3 => ([(4300.0, shot(1500.0, -90.0, -1600.0)), (-4000.0, shot(1200.0, -100.0, -850.0))], None),
        4 => (same(USUAL), Some(([-3800.0, 2600.0], [-4000.0, 2800.0]))),
        5 => ([(4600.0, shot(1100.0, -100.0, -1400.0)), (-3600.0, USUAL)], None),
        6 | 7 => (same(USUAL), Some(([-2400.0, 2100.0], [-2348.0, 811.0]))),
        8 => (
            [(1200.0, shot(1000.0, -100.0, -1600.0)), (-3100.0, USUAL)],
            Some(([-3000.0, 2400.0], [-3100.0, 1200.0])),
        ),
        _ => (same(USUAL), None),
    };
    View { ends, over }
}

impl View {
    /// The shot with the mark at `z`.
    fn at(&self, z: f32) -> Shot {
        let [(north, a), (south, b)] = self.ends;
        let t = (z.clamp(south, north) - north) / (south - north);
        let mix = |a: f32, b: f32| a * (1.0 - t) + b * t;
        shot(mix(a.back, b.back), mix(a.target, b.target), mix(a.eye, b.eye))
    }
}

/// The camera's field of view (degrees), and how slowly it follows.
const FOVY: f32 = 60.0;
/// Half a turn as the original counts it, and how far aside of straight south that puts the camera (its sine).
#[allow(clippy::approx_constant, reason = "the original's")]
const HALF_TURN: f32 = 3.14;
const ASIDE: f32 = 0.001_592_7;
const SMOOTH: f32 = 8.0;

/// What the mark's size does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Change {
    #[default]
    None,
    /// It is leaving.
    Shrinks,
    /// It has just arrived.
    Grows,
}

/// The mark on the overview.
#[derive(Clone, Debug, Default)]
pub struct Overview {
    field: i32,
    /// The way up from the ground: before, wanted, now, and the ticks turned so far.
    up: [Vec3; 3],
    turned: i32,
    ground: Option<usize>,
    lean: Moving<[f32; 2]>,
    collision: Collision,
    body: Body,
    pub pos: Vec3,
    /// Where it was a tick before.
    pub old: Vec3,
    shown: Vec3,
    size: f32,
    change: Change,
    no_input: i32,
    eye: Vec3,
    target: Vec3,
}

impl Overview {
    /// The name of the place the player is on, and of the area they last walked into.
    pub fn names(&self) -> (Option<u8>, Option<u8>) {
        (self.body.place, self.body.area)
    }

    /// The encounter pack of the encounter area the last step was on (0: none).
    pub fn encounter_area(&self) -> i32 {
        self.body.encounters
    }

    /// The mark at `pos`; `arriving`: it grows to its size first.
    pub fn new(field: i32, collision: Collision, pos: Vec3, arriving: bool) -> Self {
        let mut o = Self { field, collision, pos, old: pos, shown: pos, size: 1.0, ..Self::default() };
        if field == TOWN {
            o.lean = Moving::at([LEAN, 0.0]);
        }
        if arriving {
            (o.size, o.change) = (SMALL, Change::Grows);
        }
        (o.eye, o.target) = o.camera();
        o
    }

    /// Give the player control.
    pub fn give_control(&mut self) {
        self.no_input = self.no_input.max(NO_INPUT);
        let mut p = self.pos;
        p[1] += DROP;
        let reach = REACH[self.later()];
        self.collision.check_overview(&mut self.body, p, reach);
    }

    fn later(&self) -> usize {
        usize::from(self.field != TOWN)
    }

    /// The mark leaves the map.
    pub fn leave(&mut self) {
        self.change = Change::Shrinks;
    }

    /// One tick without control.
    pub fn tick_waiting(&mut self) {
        if self.change == Change::Shrinks {
            self.size = (self.size - SHRINKING).max(SMALL);
        }
    }

    /// One tick of standing on the ground's slope.
    fn stand(&mut self) {
        self.lean.last = self.lean.now;
        let Some(i) = self.body.floor.filter(|_| self.field != TOWN) else { return };
        let [before, wanted, now] = &mut self.up;
        if self.ground != Some(i) {
            (*before, *wanted) = (*now, self.collision.normal(i));
            (self.ground, self.turned) = (Some(i), 0);
        }
        if self.turned < TURN_TICKS {
            let t = self.turned as f32 / TURN_TICKS as f32;
            *now = std::array::from_fn(|k| before[k] + (wanted[k] - before[k]) * t);
            self.turned += 1;
        } else {
            *now = *wanted;
        }
        // (Up is -y.) Half the way to the slope each tick.
        let from_up = |across: f32| {
            let a = atan2(across, now[1]);
            (std::f32::consts::PI - a.abs()) * if a < 0.0 { -1.0 } else { 1.0 }
        };
        let to = [from_up(now[2]), -from_up(now[0])].map(f32::to_degrees);
        self.lean.now = std::array::from_fn(|k| (to[k] + self.lean.now[k]) * 0.5);
    }

    /// One tick under control.
    pub fn tick(&mut self, input: &WalkInput) {
        self.old = self.pos;
        self.stand();
        if self.no_input > 0 {
            self.no_input -= 1;
        }
        if !input.shown {
            return;
        }
        match self.change {
            Change::Shrinks => self.change = Change::None,
            Change::Grows => {
                self.size += GROWTH;
                if self.size > 1.0 {
                    (self.size, self.change) = (1.0, Change::None);
                }
            }
            Change::None => {}
        }
        let free = self.no_input < 1 && self.change == Change::None;
        let (up, down) = (free && input.up, free && input.down);
        let (left, right) = (free && input.left, free && input.right);
        // Down wins over up, and right over left.
        let across = match (right, left) {
            (true, _) => 1.0,
            (_, true) => -1.0,
            _ => 0.0,
        };
        let way: Option<f32> = match (down, up, across) {
            (true, _, x) => Some(45.0 * x),
            (_, true, 0.0) => Some(180.0),
            (_, true, x) => Some(135.0 * x),
            (_, _, 0.0) => None,
            (_, _, x) => Some(90.0 * x),
        };
        let Some(way) = way else {
            self.follow();
            return;
        };
        let start = self.pos;
        let (s, c) = way.to_radians().sin_cos();
        self.settle([start[0] + s * STEP, start[1] + SINK, start[2] - c * STEP]);
        self.follow();
        // Along walls the mark keeps its speed.
        let d: Vec3 = std::array::from_fn(|i| self.pos[i] - start[i]);
        let n = d.iter().map(|v| v * v).sum::<f32>().sqrt();
        if n > 0.0 {
            let mut to: Vec3 = std::array::from_fn(|i| start[i] + d[i] / n * STEP);
            to[1] += SINK;
            self.settle(to);
        }
        self.follow();
    }

    fn settle(&mut self, to: Vec3) {
        self.pos = to;
        let later = self.later();
        if let Some(mut p) = self.collision.check_overview(&mut self.body, to, REACH[later]) {
            p[1] += FEET[later];
            self.pos = p;
        }
    }

    fn follow(&mut self) {
        for (s, p) in self.shown.iter_mut().zip(self.pos) {
            *s = if (*s - p).abs() < 1.0 { p } else { *s + (p - *s) / 3.0 };
        }
    }

    /// Where the camera belongs, and what it looks at.
    fn camera(&self) -> (Vec3, Vec3) {
        let [mut x, y, mut z] = self.pos;
        let y = if self.field == TOWN { TOWN_Y } else { y };
        let v = view(self.field);
        let s = v.at(z);
        if let Some((across, along)) = v.over {
            (x, z) = (x.clamp(across[0], across[1]), z.clamp(along[0], along[1]));
        }
        ([x + s.back * ASIDE, y + s.eye, z - s.back], [x, y + s.target, z])
    }

    /// One tick of the camera.
    pub fn tick_camera(&mut self) {
        let (eye, target) = self.camera();
        for i in 0..3 {
            self.eye[i] += (eye[i] - self.eye[i]) / SMOOTH;
            self.target[i] += (target[i] - self.target[i]) / SMOOTH;
        }
    }

    pub fn camera_view(&self) -> FollowCamera {
        FollowCamera {
            eye: Moving::at(self.eye),
            target: Moving::at(self.target),
            fovy: FOVY * HALF_TURN / 180.0,
        }
    }

    pub fn eye_and_target(&self) -> (Vec3, Vec3) {
        (self.eye, self.target)
    }

    pub fn shown(&self) -> Vec3 {
        self.shown
    }

    pub fn size(&self) -> f32 {
        self.size
    }

    pub fn controlled(&self) -> Controlled {
        Controlled {
            pos: Moving::at(self.shown),
            heading: Moving::at(0.0),
            mark: Some(Mark { lean: self.lean, size: Moving::at(self.size) }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> WalkInput {
        WalkInput { shown: true, ..WalkInput::default() }
    }

    #[test]
    fn the_camera_goes_with_the_map() {
        // What the original does: field, place, target, eye.
        for (field, at, target, eye) in [
            (1, [0.0, -500.0, 0.0], [0.0, -90.0, 0.0], [0.02, -1490.0, -10.0]),
            (1, [9000.0, -500.0, 9000.0], [540.0, -90.0, 1100.0], [540.02, -1490.0, 1090.0]),
            (2, [100.0, -900.0, 1000.0], [100.0, -1196.15, 1000.0], [101.98, -1889.74, -243.59]),
            (2, [0.0, -500.0, 0.0], [0.0, -834.62, 0.0], [1.82, -1525.64, -1141.02]),
            (3, [100.0, -500.0, 1000.0], [100.0, -593.98, 1000.0], [102.2, -1801.81, -380.72]),
            (5, [0.0, -500.0, -9000.0], [0.0, -600.0, -9000.0], [1.91, -1700.0, -10200.0]),
            (8, [9000.0, -500.0, 9000.0], [2400.0, -600.0, 1200.0], [2401.59, -2100.0, 200.0]),
        ] {
            let o = Overview::new(field, Collision::default(), at, false);
            let near = |a: Vec3, b: Vec3| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.02);
            assert!(near(o.target, target) && near(o.eye, eye), "{field}: {:?} {:?}", o.target, o.eye);
        }
    }

    #[test]
    fn the_mark_moves_across_the_map() {
        let mut o = Overview::new(TOWN, Collision::default(), [0.0; 3], false);
        o.tick(&WalkInput { up: true, ..input() });
        assert!(o.pos[2] > 15.0 && o.pos[0].abs() < 1e-3, "{:?}", o.pos);
        o.tick(&WalkInput { right: true, ..input() });
        assert!(o.pos[0] > 15.0);
    }

    #[test]
    fn arriving_marks_grow_before_they_move() {
        let mut o = Overview::new(TOWN, Collision::default(), [0.0; 3], true);
        for _ in 0..20 {
            o.tick(&WalkInput { up: true, ..input() });
        }
        assert_eq!(o.pos, [0.0; 3]);
        for _ in 0..5 {
            o.tick(&WalkInput { up: true, ..input() });
        }
        assert!(o.pos[2] > 0.0);
        o.leave();
        o.tick_waiting();
        assert!(o.size() < 1.0);
    }
}
