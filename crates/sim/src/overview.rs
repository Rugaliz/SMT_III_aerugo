//! The overview of the town: the player is a mark moved across a map seen from above.

use crate::collision::{Body, Collision};
use crate::scene::{Controlled, FollowCamera, Mark, Moving};
use crate::walk::WalkInput;

type Vec3 = [f32; 3];

/// How far the mark moves, and how far it sinks, per tick of movement.
const STEP: f32 = 16.0;
const SINK: f32 = 3.0;
/// The mark's height over the point the collision gives.
const FEET: f32 = 44.0 - 11.0;
/// How near to walls the mark comes.
const REACH: f32 = 25.0;
/// How far the mark sinks to find the ground when control begins.
const DROP: f32 = 20.0;
/// Degrees the mark leans.
const LEAN: f32 = 40.0;
/// Ticks without control after control is given.
const NO_INPUT: i32 = 8;
/// The mark's size as it arrives and leaves, and its change per tick.
const SMALL: f32 = 0.1;
const GROWTH: f32 = 0.04;
const SHRINKING: f32 = 0.08;
/// The camera: the part of the map it stays over, the heights of what it looks at and of itself, its distance
/// and field of view (degrees), and how slowly it follows.
const X: [f32; 2] = [-595.0, 540.0];
const Z: [f32; 2] = [-1100.0, 1100.0];
const BASE_Y: f32 = -40.0;
const TARGET_Y: f32 = -50.0;
const CAMERA_Y: f32 = -1450.0;
const DISTANCE: f32 = 10.0;
const FOVY: f32 = 60.0;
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
    pub fn new(collision: Collision, pos: Vec3, arriving: bool) -> Self {
        let mut o = Self { collision, pos, old: pos, shown: pos, size: 1.0, ..Self::default() };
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
        self.collision.check_overview(&mut self.body, p, REACH);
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

    /// One tick under control.
    pub fn tick(&mut self, input: &WalkInput) {
        self.old = self.pos;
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
        if let Some(mut p) = self.collision.check_overview(&mut self.body, to, REACH) {
            p[1] += FEET;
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
        let (x, z) = (self.pos[0].clamp(X[0], X[1]), self.pos[2].clamp(Z[0], Z[1]));
        ([x, BASE_Y + CAMERA_Y, z - DISTANCE], [x, BASE_Y + TARGET_Y, z])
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
        FollowCamera { eye: Moving::at(self.eye), target: Moving::at(self.target), fovy: FOVY.to_radians() }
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
            mark: Some(Mark { lean: LEAN, size: Moving::at(self.size) }),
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
    fn the_mark_moves_across_the_map() {
        let mut o = Overview::new(Collision::default(), [0.0; 3], false);
        o.tick(&WalkInput { up: true, ..input() });
        assert!(o.pos[2] > 15.0 && o.pos[0].abs() < 1e-3, "{:?}", o.pos);
        o.tick(&WalkInput { right: true, ..input() });
        assert!(o.pos[0] > 15.0);
    }

    #[test]
    fn arriving_marks_grow_before_they_move() {
        let mut o = Overview::new(Collision::default(), [0.0; 3], true);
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
