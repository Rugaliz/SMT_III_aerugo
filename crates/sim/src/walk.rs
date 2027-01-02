//! Walking around a field: the player's movement and the camera following them.
//!
//! Angles are degrees about the vertical axis: heading `a` faces (sin a, 0, -cos a).

use crate::collision::{Body, Collision};
use crate::scene::{Controlled, FollowCamera, Moving};

type Vec3 = [f32; 3];

/// A stick's centre.
const CENTRE: u8 = 0x80;
/// Degrees the camera tilts per tick, and at most.
const CAMERA_TILT: f32 = 4.0;
const MAX_TILT: f32 = 60.0;
/// Degrees per tick the camera's tilt returns by while the player walks and otherwise.
const TILT_BACK: f32 = 4.0;
const TILT_BACK_WAITING: f32 = 60.0 * 0.125;
/// Running and careful speeds, units per tick.
const SPEED: f32 = 29.0;
const SLOW_SPEED: f32 = 20.0;
/// How fast the player walks on up or down stairs by themselves.
const STAIR_SPEED: f32 = 14.0;
/// Falling per tick of movement, uphill and otherwise.
const FALL_UPHILL: f32 = 5.0;
const FALL: f32 = 10.0;
/// The body's height over the point the collision gives.
const FEET: f32 = 44.0;
/// Slowest turn per tick.
const MIN_TURN: f32 = 2.0;
/// Ticks of a direction before the camera turns along, and how it turns: diagonally ahead, sideways,
/// diagonally back.
const CAMERA_WAIT: [i32; 3] = [8, 5, 4];
const CAMERA_SPEED: [f32; 3] = [12.0, 22.0, 3.0];
const AUTO_STARTED: f32 = 0.01;
/// A quarter turn to the side while walking carefully (snapped to 90 degrees).
const SIDE_TURN: f32 = 88.0;
/// The settings of the camera that follows the player, by number (those past the last are as the first): its distance,
/// how high it looks and stands over the player, and its field of view.
#[rustfmt::skip]
const CAMERAS: [[f32; 4]; 25] = [
    [500.0, -150.0, -170.0, 43.0],
    [385.0, -160.0, -100.0, 72.0],
    [450.0, -180.0, -220.0, 55.0],
    [189.0, -200.0, -1240.0, 56.0],
    [900.0, -110.0, -390.0, 30.0],
    [470.0, -170.0, -250.0, 55.0],
    [10.0, -50.0, -1450.0, 60.0],
    [1200.0, -100.0, -1200.0, 60.0],
    [1500.0, -200.0, -900.0, 60.0],
    [700.0, -500.0, -1180.0, 60.0],
    [1500.0, -90.0, -1600.0, 60.0],
    [1200.0, -100.0, -850.0, 60.0],
    [1100.0, -100.0, -1400.0, 60.0],
    [1200.0, -100.0, -1200.0, 60.0],
    [1000.0, -100.0, -1600.0, 60.0],
    [1200.0, -100.0, -1200.0, 60.0],
    [440.0, -200.0, -100.0, 60.0],
    [500.0, -150.0, -170.0, 35.0],
    [440.0, -190.0, -130.0, 60.0],
    [470.0, -150.0, -210.0, 50.0],
    [500.0, -150.0, -170.0, 43.0],
    [500.0, -150.0, -170.0, 43.0],
    [500.0, -150.0, -170.0, 43.0],
    [500.0, -150.0, -170.0, 43.0],
    [500.0, -150.0, -250.0, 45.0],
];
/// Settings of the overview and of close quarters, which don't last into another field.
const PASSING: [usize; 3] = [6, 7, 1];
/// Distance ahead of the player a reset camera first looks at.
const TARGET_AHEAD: f32 = 80.0;
/// Greatest distance to what is in the way, and the part of it used.
const VIEW_DISTANCE: f32 = 550.0;
const VIEW_SHARE: f32 = 550.0 / 650.0;
/// The distance's dependence on the tilt: (share of a full turn, factor, slope).
const TILT_CURVE: [[f32; 3]; 5] =
    [[0.0, 1.0, -2.0], [0.25, 0.5, 0.0], [0.5, 1.0, 0.0], [0.75, 0.5, 0.0], [1.0, 1.0, 2.0]];
/// Ticks without control after control is given, and those a motion lasts after stopping.
const NO_INPUT: i32 = 8;
const STOP_TICKS: i32 = 2;

/// The player's motions.
pub(crate) mod motion {
    pub const RUN: i32 = 1;
    pub const WALK: i32 = 4;
    pub const RIGHT: i32 = 5;
    pub const LEFT: i32 = 6;
    pub const BACK: i32 = 7;
    pub const IDLE: i32 = 8;
    pub const HELD: i32 = 9;
}

/// Directions, clockwise from ahead.
const AHEAD: i32 = 0;
const BACK: i32 = 4;

/// The pad, as walking reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WalkInput {
    /// Left stick: x, y (up positive), centre 0x80.
    pub stick: [u8; 2],
    /// Right stick, alone and with the keys standing for it.
    pub look: [u8; 2],
    pub look_keys: [u8; 2],
    /// Direction buttons: up, down, right, left.
    pub up: bool,
    pub down: bool,
    pub right: bool,
    pub left: bool,
    /// Walk carefully.
    pub careful: bool,
    /// Steadies the camera.
    pub steady: bool,
    /// Camera buttons held, and just pressed.
    pub turn: [bool; 2],
    pub turn_now: [bool; 2],
    /// The interface is shown.
    pub shown: bool,
    /// How far from its centre a stick counts, and how fast the camera turns.
    pub margin: u8,
    pub turn_speed: f32,
}

/// A change of the player's motion.
pub type MotionChange = Option<(i32, f32)>;

/// Walking.
#[derive(Clone, Debug, Default)]
pub struct Walk {
    /// The moving model the player stands on, and how far it was from its place.
    carrier: Option<(usize, Vec3)>,
    collision: Collision,
    body: Body,
    pub pos: Vec3,
    /// Where the player was a tick before.
    pub old: Vec3,
    shown: Vec3,
    pub heading: f32,
    heading_goal: f32,
    /// The camera's direction around the player and its tilt.
    camera: f32,
    camera_goal: f32,
    tilt: f32,
    direction: i32,
    direction_ticks: i32,
    /// How far the camera turns along by itself (0..1).
    auto_turn: f32,
    stopping: i32,
    /// The motion last asked for.
    pub wanted: i32,
    /// The motion (0: a script's) and the last one walking changed to.
    motion: i32,
    changed: i32,
    no_input: i32,
    /// How much the ground rises ahead of the player and of the camera.
    rise: f32,
    camera_rise: f32,
    old_camera_rise: f32,
    eye: Vec3,
    target: Vec3,
    /// The next camera is not smoothed.
    snap: bool,
    /// Where the camera stands, when it does not follow.
    fixed: Option<Vec3>,
    /// The camera follows always looking the same way.
    locked: bool,
    /// The number of the camera's settings.
    pub lens: usize,
}

/// How much of the way a fixed camera moves and turns each tick: where it looks (across, up), where it is.
const FIXED_TARGET: (f32, f32) = (0.5, 0.125);
const FIXED_EYE: f32 = 0.125;
/// The way a locked camera looks from (degrees), and how much of the way it moves each tick.
const LOCKED_WAY: f32 = 180.0;
const LOCKED_SHARE: f32 = 0.5;
/// Degrees per radian, as the direction of a fixed camera is worked out.
const FIXED_DEGREES: f32 = 57.32484;

/// The direction (degrees) a camera at `eye` has from `target`.
fn direction_of(eye: Vec3, target: Vec3) -> f32 {
    let (dx, dz) = (eye[0] - target[0], eye[2] - target[2]);
    let a = dz.abs().atan2(dx.abs()) * FIXED_DEGREES;
    let a = match (dx < 0.0, dz < 0.0) {
        _ if dx == 0.0 && dz == 0.0 => 0.0,
        (true, true) => a,
        (true, false) => -a,
        (false, true) => 180.0 - a,
        (false, false) => a + 180.0,
    };
    ((360.0 - a + 90.0) as i32 % 360) as f32 + 180.0
}

/// The shorter way from `a` to `b` (degrees).
pub(crate) fn turn_between(a: f32, b: f32) -> f32 {
    let (a, b) = if a < 0.0 || b < 0.0 { (a + 360.0, b + 360.0) } else { (a, b) };
    let (mut a, mut b) = ((a as i32 % 360) as f32, (b as i32 % 360) as f32);
    if (a - b).abs() > 180.0 {
        if b <= a {
            b += 360.0;
        } else {
            a += 360.0;
        }
    }
    b - a
}

/// The nearest of `n` directions (degrees).
pub fn snapped(a: f32, n: i32) -> f32 {
    let a = wrapped(a);
    let step = 360.0 / n as f32;
    let mut best = (0.0, f32::MAX);
    for i in 0..n {
        let to = step * i as f32;
        let d = turn_between(a, to).abs();
        if d < best.1 {
            best = (to, d);
        }
    }
    best.0
}

fn wrapped(mut a: f32) -> f32 {
    while a >= 360.0 {
        a -= 360.0;
    }
    while a < 0.0 {
        a += 360.0;
    }
    a
}

/// `from` moved by `step` the way of `way`, or to `goal` when that is nearer.
fn towards(from: f32, way: f32, step: f32, goal: f32) -> f32 {
    if way.abs() <= step { goal } else { from + step.copysign(way) }
}

fn tilt_factor(t: f32) -> f32 {
    let i = TILT_CURVE.partition_point(|k| k[0] <= t).clamp(1, TILT_CURVE.len() - 1);
    let ([t0, v0, s0], [t1, v1, s1]) = (TILT_CURVE[i - 1], TILT_CURVE[i]);
    let (d, u) = (t1 - t0, ((t - t0) / (t1 - t0)).clamp(0.0, 1.0));
    let (u2, u3) = (u * u, u * u * u);
    (2.0 * u3 - 3.0 * u2 + 1.0) * v0
        + (u3 - 2.0 * u2 + u) * d * s0
        + (3.0 * u2 - 2.0 * u3) * v1
        + (u3 - u2) * d * s1
}

impl Walk {
    /// The collision walked against (people's walls come and go with their bits).
    /// Whether nothing stands between two places (x and z) on the ground.
    pub fn sees(&self, from: [f32; 2], to: [f32; 2]) -> bool {
        self.collision.clear([from[0], 0.0, from[1]], [to[0], 0.0, to[1]])
    }

    pub fn collision_mut(&mut self) -> &mut Collision {
        &mut self.collision
    }

    pub fn new(collision: Collision, pos: Vec3, heading: f32, lens: usize) -> Self {
        let mut w = Self {
            collision,
            direction: -1,
            pos,
            shown: pos,
            heading,
            motion: motion::IDLE,
            changed: motion::IDLE,
            lens,
            ..Self::default()
        };
        w.reset_camera();
        w
    }

    /// Back in the area as it was left: walking from `pos` again, with `old`'s camera as it was.
    pub fn restored(old: &Walk, collision: Collision, pos: Vec3, heading: f32) -> Self {
        Self {
            collision,
            direction: -1,
            pos,
            shown: pos,
            heading,
            heading_goal: heading,
            motion: motion::IDLE,
            changed: motion::IDLE,
            camera: old.camera,
            camera_goal: old.camera_goal,
            tilt: old.tilt,
            eye: old.eye,
            target: old.target,
            fixed: old.fixed,
            locked: old.locked,
            lens: old.lens,
            ..Self::default()
        }
    }

    /// The camera's direction around the player.
    pub fn camera(&self) -> f32 {
        self.camera
    }

    /// Put the player somewhere, as scripts do.
    pub fn place(&mut self, pos: Vec3, heading: f32) {
        (self.pos, self.shown, self.heading) = (pos, pos, heading);
    }

    /// Walls move with their models, and what the player stands on carries them. How far it did.
    pub fn carry(&mut self, at: impl Fn(&str) -> Option<Vec3>) -> Vec3 {
        self.collision.move_pieces(at);
        let mut by = [0.0; 3];
        if let Some((mover, was)) = self.carrier {
            let now = self.collision.carried_to(mover);
            by = [now[0] - was[0], now[1] - was[1], now[2] - was[2]];
            self.pos = std::array::from_fn(|k| self.pos[k] + by[k]);
            self.shown = std::array::from_fn(|k| self.shown[k] + by[k]);
            self.body.carry(by);
        }
        let mut p = self.pos;
        p[1] += FALL;
        self.carrier = self.collision.carrier(p);
        by
    }

    /// Drop the player onto the ground.
    pub fn stand(&mut self) {
        let mut p = self.pos;
        p[1] += FALL;
        if let Some(mut to) = self.collision.check(&mut self.body, p) {
            to[1] += FEET;
            self.pos = to;
        }
        self.shown = self.pos;
    }

    /// One tick of walking on towards `way` (degrees) by themselves, as on stairs; `still`: without the motion.
    pub fn walk_on(&mut self, way: f32, still: bool) -> MotionChange {
        self.old = self.pos;
        let way = wrapped(way);
        self.heading = wrapped(self.heading);
        self.pos[1] += if self.rise > 0.0 { FALL_UPHILL } else { FALL };
        let turn = turn_between(self.heading, way);
        let speed = (180.0 - turn.abs()) * (STAIR_SPEED / 180.0);
        let (s, c) = (-way).to_radians().sin_cos();
        self.pos[0] -= s * speed;
        self.pos[2] -= c * speed;
        if let Some(mut to) = self.collision.check(&mut self.body, self.pos) {
            to[1] += FEET;
            self.pos = to;
        }
        for (s, p) in self.shown.iter_mut().zip(self.pos) {
            *s = if (*s - p).abs() < 1.0 { p } else { *s + (p - *s) / 3.0 };
        }
        self.heading = towards(self.heading, turn, (turn / 6.0).abs().max(MIN_TURN), way);
        self.change_motion(if still { motion::IDLE } else { motion::WALK })
    }

    /// Give the player control.
    pub fn give_control(&mut self) {
        self.no_input = self.no_input.max(NO_INPUT);
        let mut p = self.pos;
        p[1] += FALL;
        self.collision.check(&mut self.body, p);
    }

    /// The motion the player holds when control is taken and given; `free`: no scripted camera is active.
    pub fn held_motion(&mut self, free: bool) -> MotionChange {
        if free { self.change_motion(motion::HELD) } else { None }
    }

    /// The player is in the held or a script's motion.
    pub fn holds_still(&self) -> bool {
        matches!(self.motion, 0 | motion::HELD)
    }

    /// Scripts have set another motion.
    pub fn forget_motion(&mut self) {
        self.motion = 0;
    }

    fn change_motion(&mut self, to: i32) -> MotionChange {
        if self.motion == to || self.changed == to {
            return None;
        }
        (self.motion, self.changed) = (to, to);
        Some((to, if to == motion::HELD { 0.25 } else { 0.2 }))
    }

    /// Turn to the nearest of eight ways from the way being turned to (while someone is talked to); `snap_camera`: the
    /// follow camera then catches up at once. Returns the heading.
    pub fn face_nearest_way(&mut self, snap_camera: bool) -> f32 {
        let h = snapped(self.heading_goal, 8);
        (self.heading, self.heading_goal) = (h, h);
        self.snap |= snap_camera;
        h
    }

    fn lens(&self) -> [f32; 4] {
        CAMERAS.get(self.lens).copied().unwrap_or(CAMERAS[0])
    }

    /// The camera's field of view, in degrees.
    pub fn view_angle(&self) -> f32 {
        self.lens()[3]
    }

    /// The settings another field starts with after `lens`.
    pub fn lasting(lens: usize) -> usize {
        if PASSING.contains(&lens) { 0 } else { lens }
    }

    /// Keep the camera at `eye`, looking at the player.
    pub fn fix_camera(&mut self, eye: Vec3) {
        self.heading_goal = self.heading;
        let [x, y, z] = self.pos;
        (self.eye, self.target, self.fixed) = (eye, [x, y + self.lens()[1], z], Some(eye));
        self.camera = direction_of(self.eye, self.target);
    }

    /// From here on the camera follows without turning.
    pub fn lock_camera(&mut self) {
        self.locked = true;
    }

    /// Where the camera stands, when it does not follow.
    pub fn fixed(&self) -> Option<Vec3> {
        self.fixed
    }

    /// Put the camera behind the player.
    pub fn reset_camera(&mut self) {
        (self.fixed, self.locked) = (None, false);
        self.heading_goal = self.heading;
        self.tilt = 0.0;
        self.camera = -self.heading;
        self.camera_goal = -self.heading;
        let (s, c) = self.camera.to_radians().sin_cos();
        let [x, y, z] = self.pos;
        self.target = [x - s * TARGET_AHEAD, y + self.lens()[1], z - c * TARGET_AHEAD];
        let eye = [x + s * self.lens()[0], y + self.lens()[2], z + c * self.lens()[0]];
        (self.camera_rise, self.old_camera_rise) = (0.0, 0.0);
        (self.body.floor, self.body.slope) = (None, None);
        let display = [x, y + self.lens()[1], z];
        self.eye = self.in_front(eye, display, f32::MAX);
        self.snap = true;
    }

    /// The camera's place in front of what stands between it and the player.
    fn in_front(&self, eye: Vec3, display: Vec3, limit: f32) -> Vec3 {
        let hit = self.collision.camera(eye, display, self.tilt != 0.0);
        let way: Vec3 = std::array::from_fn(|i| display[i] - hit[i]);
        let dist = way.iter().map(|v| v * v).sum::<f32>().sqrt();
        let view = (dist * VIEW_SHARE).min(limit);
        std::array::from_fn(|i| display[i] - way[i] / dist * view)
    }

    pub fn controlled(&self) -> Controlled {
        Controlled { pos: Moving::at(self.shown), heading: Moving::at(self.heading), mark: None }
    }

    /// Where the player is drawn.
    /// The name of the place the player is on, and of the area they last walked into.
    pub fn names(&self) -> (Option<u8>, Option<u8>) {
        (self.body.place, self.body.area)
    }

    /// The encounter pack of the encounter area the last step was on (0: none).
    pub fn ground(&self) -> u8 {
        self.body.ground
    }

    pub fn encounter_area(&self) -> i32 {
        self.body.encounters
    }

    /// The automap blocks of the area faces the last step went over.
    pub fn blocks(&self) -> &[u8] {
        &self.body.blocks
    }

    pub fn shown(&self) -> Vec3 {
        self.shown
    }

    pub fn camera_view(&self) -> FollowCamera {
        FollowCamera {
            eye: Moving::at(self.eye),
            target: Moving::at(self.target),
            fovy: self.view_angle().to_radians(),
        }
    }

    pub fn eye_and_target(&self) -> (Vec3, Vec3) {
        (self.eye, self.target)
    }

    /// One tick of the player under control (`free`: no scripted camera is active).
    pub fn tick_player(&mut self, input: &WalkInput, free: bool) -> MotionChange {
        self.old = self.pos;
        if self.no_input > 0 {
            self.no_input -= 1;
        }
        let moves = self.no_input < 1 && input.shown;
        let far = |v: u8| (v < CENTRE - input.margin, v > CENTRE + input.margin);
        let ((left, right), (down, up)) = (far(input.stick[0]), far(input.stick[1]));
        let keys = !(left || right || down || up);
        let up = moves && (up || keys && input.up);
        let down = moves && (down || keys && input.down);
        let left = moves && (left || keys && input.left);
        let right = moves && (right || keys && input.right);
        let careful = moves && input.careful && self.fixed.is_none() && !self.locked;
        let any = up || down || left || right;
        if any {
            self.pos[1] += if self.rise > 0.0 { FALL_UPHILL } else { FALL };
        }
        self.camera = wrapped(self.camera);
        self.heading = wrapped(self.heading);
        if careful {
            self.auto_turn = 0.0;
            self.camera = -self.heading;
        }
        // Up wins over down, and left over right.
        let direction = match (up, down, left, right) {
            (true, _, true, _) => 7,
            (true, _, _, true) => 1,
            (_, true, true, _) => 5,
            (_, true, _, true) => 3,
            (true, ..) => AHEAD,
            (_, true, ..) => BACK,
            (_, _, true, _) => 6,
            (_, _, _, true) => 2,
            _ => -1,
        };
        if direction < 0 {
            self.direction_ticks = 0;
        } else if direction == self.direction {
            self.direction_ticks += 1;
        } else {
            self.direction_ticks = 0;
        }
        self.direction = direction;
        let mut goal = self.heading_goal;
        let mut motion = motion::IDLE;
        if direction < 0 {
            if !careful {
                self.auto_turn = (self.auto_turn - 0.1).clamp(0.0, 1.0);
            }
            if self.stopping > 0 {
                motion = self.motion;
                self.stopping -= 1;
            }
        } else {
            let angle = match direction {
                4 => 180.0,
                d if d > 4 => (8 - d) as f32 * 45.0,
                d => d as f32 * -45.0,
            };
            let way = -self.camera + angle;
            let mut speed = if careful && direction != AHEAD { SLOW_SPEED } else { SPEED };
            if self.rise > 0.0 {
                speed += self.rise / 40.0 + 2.0;
            }
            motion = motion::RUN;
            if careful {
                motion = match direction {
                    AHEAD => motion::RUN,
                    6 | 7 => motion::LEFT,
                    1 | 2 => motion::RIGHT,
                    _ => motion::BACK,
                };
            } else {
                goal = way;
                speed = speed / 180.0 * (180.0 - turn_between(self.heading, goal).abs());
            }
            let (s, c) = (-way).to_radians().sin_cos();
            self.pos[0] -= s * speed;
            self.pos[2] -= c * speed;
            self.stopping = STOP_TICKS;
            if let Some(mut to) = self.collision.check(&mut self.body, self.pos) {
                to[1] += FEET;
                self.pos = to;
            }
        }
        for (s, p) in self.shown.iter_mut().zip(self.pos) {
            *s = if (*s - p).abs() < 1.0 { p } else { *s + (p - *s) / 3.0 };
        }
        self.turn(wrapped(goal), careful);
        self.wanted = motion;
        if self.fixed.is_some() || self.locked {
            return if free { self.change_motion(motion) } else { None };
        }
        if careful {
            self.camera_goal = -self.heading_goal;
            self.camera = -self.heading_goal;
            self.tilt = 0.0;
        } else {
            self.turn_camera_along(input);
        }
        if any && self.camera as i32 != self.camera_goal as i32 {
            let way = turn_between(self.camera, self.camera_goal);
            let step = if direction == AHEAD { 0.5 } else { 0.2 };
            self.camera = towards(self.camera, way, step, self.camera_goal);
        }
        if input.look == [CENTRE; 2] {
            self.turn_camera(input, careful);
        }
        self.camera_goal = snapped(self.camera_goal, 8);
        if free { self.change_motion(motion) } else { None }
    }

    fn turn(&mut self, goal: f32, careful: bool) {
        self.heading_goal = snapped(goal, 8);
        let way = turn_between(self.heading, goal);
        let share = match self.direction {
            _ if careful => 0.5,
            2 | 3 | 5 | 6 => 1.0 / 3.0,
            1 | 7 => 1.0 / 5.0,
            _ => 1.0 / 6.0,
        };
        self.heading = towards(self.heading, way, (way * share).abs().max(MIN_TURN), goal);
    }

    /// The camera turns along with a player running sideways.
    fn turn_camera_along(&mut self, input: &WalkInput) {
        let auto = self.auto_turn.clamp(0.0, 1.0);
        let more = match auto {
            a if a < 0.2 => 0.4,
            a if a < 0.3 => 0.6,
            a if a < 0.5 => 0.8,
            _ => 1.0,
        };
        let add = |w: &mut Self, v: f32| w.auto_turn = (w.auto_turn + v).clamp(0.0, 1.0);
        let waited = |w: &Self, i: usize| w.direction_ticks > CAMERA_WAIT[i] || w.auto_turn > AUTO_STARTED;
        if camera_button(input.turn).is_none() && input.look[0] == CENTRE {
            match self.direction {
                3 | 5 if waited(self, 2) => add(self, more * 0.2),
                1 | 7 if waited(self, 0) => add(self, more * 0.05),
                2 | 6 if waited(self, 1) => add(self, more * 0.1),
                BACK => add(self, -0.1),
                AHEAD => add(self, -0.05),
                _ => {}
            }
        } else {
            add(self, -0.05);
        }
        let started = self.auto_turn > AUTO_STARTED;
        let follow = |w: &Self, speed: f32| {
            let way = turn_between(w.camera, -w.heading);
            let step = (way / speed * auto).abs();
            if way.abs() <= step { w.camera } else { w.camera + step.copysign(way) }
        };
        self.camera = match self.direction {
            3 if self.direction_ticks >= 4 || started => self.camera + CAMERA_SPEED[2] * auto,
            5 if self.direction_ticks >= 4 || started => self.camera - CAMERA_SPEED[2] * auto,
            1 | 7 if self.direction_ticks >= 4 || started => follow(self, CAMERA_SPEED[0]),
            2 | 6 if self.direction_ticks >= 3 || started => follow(self, CAMERA_SPEED[1]),
            _ => return,
        };
        self.camera_goal = snapped(self.camera, 8);
    }

    /// The camera buttons.
    fn turn_camera(&mut self, input: &WalkInput, careful: bool) {
        if careful {
            let now = [0, 1].map(|i| input.turn_now[i] && !input.turn[1 - i]);
            let by = match now {
                [true, _] => -SIDE_TURN,
                [_, true] => SIDE_TURN,
                _ => return,
            };
            self.camera_goal = snapped(self.camera_goal + by, 4);
            self.heading_goal = -self.camera_goal;
        } else if let Some(way) = camera_button(input.turn) {
            self.camera += way * input.turn_speed;
            self.camera_goal = snapped(self.camera, 8);
        }
    }

    /// The rise of the ground ahead.
    fn measure_rise(&mut self) {
        (self.rise, self.camera_rise) = (0.0, 0.0);
        let Some(face) = self.body.slope.or(self.body.floor) else { return };
        let ahead = |angle: f32| {
            let (s, c) = angle.to_radians().sin_cos();
            let y = self.collision.height_at(
                face,
                self.pos[0] - self.lens()[0] * s,
                self.pos[2] - self.lens()[0] * c,
            );
            y.map_or(0.0, |y| self.pos[1] - y)
        };
        (self.camera_rise, self.rise) = (ahead(self.camera), ahead(-self.heading));
    }

    /// One tick of the camera while it is the active one; `control`: the player has control.
    pub fn tick_camera(&mut self, input: &WalkInput, control: bool) {
        self.measure_rise();
        if !input.shown {
            return;
        }
        let [x, y, z] = self.pos;
        let display = [x, y + self.lens()[1], z];
        if let Some(fixed) = self.fixed {
            let (across, up) = FIXED_TARGET;
            for (i, share) in [across, up, across].into_iter().enumerate() {
                self.target[i] += (display[i] - self.target[i]) * share;
                self.eye[i] += (fixed[i] - self.eye[i]) * FIXED_EYE;
            }
            self.camera = direction_of(self.eye, self.target);
            return;
        }
        if self.locked {
            self.camera = LOCKED_WAY;
            let (s, c) = LOCKED_WAY.to_radians().sin_cos();
            let rise = (self.camera_rise - self.old_camera_rise) * 0.0625 + self.old_camera_rise;
            self.old_camera_rise = self.camera_rise;
            let to = [x + s * self.lens()[0], y + self.lens()[2] + rise, z + c * self.lens()[0]];
            for i in 0..3 {
                self.target[i] += (display[i] - self.target[i]) * LOCKED_SHARE;
                self.eye[i] += (to[i] - self.eye[i]) * LOCKED_SHARE;
            }
            return;
        }
        let far = |v: u8| v.abs_diff(CENTRE) > input.margin;
        if control && input.look_keys.iter().any(|&v| far(v)) {
            let [x, y] = input.look_keys;
            if x < CENTRE - input.margin {
                self.camera -= input.turn_speed;
            } else if x > CENTRE + input.margin {
                self.camera += input.turn_speed;
            }
            if x != CENTRE {
                self.camera_goal = snapped(self.camera, 8);
            }
            if y < CENTRE - input.margin {
                self.tilt = (self.tilt - CAMERA_TILT).max(-MAX_TILT);
            } else if y > CENTRE + input.margin {
                self.tilt = (self.tilt + CAMERA_TILT).min(MAX_TILT);
            }
        } else if !control {
            self.level(TILT_BACK_WAITING);
        }
        if !input.turn[0] && !input.turn[1] && input.look_keys == [CENTRE; 2] {
            self.level(TILT_BACK);
        }
        let steady = control && input.steady;
        let smooth = |across: f32, up: f32| {
            if self.snap {
                return [1.0; 3];
            }
            let j = self.auto_turn;
            let across = if j < 1.0 { (1.0 - j) * 3.0 + j * across } else { across };
            [across, up, across]
        };
        let target = if steady { smooth(3.0, 4.0) } else { smooth(4.0, 8.0) };
        let eye = if steady { smooth(3.0, 4.0) } else { smooth(8.0, 8.0) };
        let (hs, hc) = self.camera.to_radians().sin_cos();
        let tilt = (self.tilt + 360.0) % 360.0;
        let (vs, vc) = tilt.to_radians().sin_cos();
        let leng = self.lens()[0] * tilt_factor(tilt / 360.0);
        let rise = (self.camera_rise - self.old_camera_rise) * 0.0625 + self.old_camera_rise;
        self.old_camera_rise = self.camera_rise;
        let to = [x + hs * vc * leng, y + vs * leng + self.lens()[2] + rise, z + hc * vc * leng];
        let to = self.in_front(to, display, VIEW_DISTANCE);
        for i in 0..3 {
            self.target[i] += (display[i] - self.target[i]) / target[i];
            self.eye[i] += (to[i] - self.eye[i]) / eye[i];
        }
        self.snap = false;
    }

    fn level(&mut self, by: f32) {
        self.tilt = if self.tilt > 0.0 { (self.tilt - by).max(0.0) } else { (self.tilt + by).min(0.0) };
    }
}

/// The way the held camera button turns, when only one is held.
fn camera_button(held: [bool; 2]) -> Option<f32> {
    match held {
        [true, false] => Some(-1.0),
        [false, true] => Some(1.0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene_files::FieldFace;

    fn floor() -> Collision {
        let corners = vec![
            [-9000.0, 0.0, 9000.0],
            [-9000.0, 0.0, -9000.0],
            [9000.0, 0.0, -9000.0],
            [9000.0, 0.0, 9000.0],
        ];
        Collision::new(&[vec![FieldFace { corners, ..FieldFace::default() }]])
    }

    fn input() -> WalkInput {
        WalkInput {
            stick: [CENTRE; 2],
            look: [CENTRE; 2],
            look_keys: [CENTRE; 2],
            shown: true,
            margin: 0x40,
            turn_speed: 4.5,
            ..WalkInput::default()
        }
    }

    #[test]
    fn a_locked_camera_looks_one_way() {
        let mut w = Walk::new(floor(), [0.0, 0.0, 0.0], 90.0, 0);
        w.stand();
        w.lock_camera();
        for _ in 0..60 {
            w.tick_camera(&input(), true);
        }
        // The same side of the player, however they face.
        let (eye, target) = w.eye_and_target();
        assert!((eye[0] - target[0]).abs() < 0.1 && (target[2] - eye[2] - w.lens()[0]).abs() < 0.1);
        w.reset_camera();
        assert!(!w.locked);
    }

    #[test]
    fn stairs_are_walked_the_way_they_lead() {
        let mut w = Walk::new(floor(), [0.0, 0.0, 0.0], 0.0, 0);
        w.stand();
        let y = w.pos[1];
        assert_eq!(w.walk_on(0.0, false).map(|m| m.0), Some(motion::WALK));
        assert_eq!((w.pos[0], w.pos[1]), (0.0, y));
        assert!((w.pos[2] + STAIR_SPEED).abs() < 1e-3);
        // Facing the other way, they turn on the spot first.
        let mut w = Walk::new(floor(), [0.0, 0.0, 0.0], 180.0, 0);
        w.walk_on(0.0, false);
        assert!(w.pos[2].abs() < 1e-3 && (w.heading - 180.0).abs() > 29.0);
    }

    #[test]
    fn turns_go_the_shorter_way() {
        assert_eq!(turn_between(350.0, 10.0), 20.0);
        assert_eq!(turn_between(10.0, 350.0), -20.0);
        let of = |x, z| direction_of([x, 0.0, z], [0.0; 3]) as i32 % 360;
        assert_eq!([of(10.0, 0.0), of(0.0, 10.0), of(-10.0, 0.0), of(0.0, -10.0)], [90, 359, 270, 180]);
        assert_eq!(snapped(100.0, 8), 90.0);
        assert_eq!(snapped(-10.0, 8), 0.0);
        assert_eq!(snapped(350.0, 4), 0.0);
    }

    #[test]
    fn running_ahead_follows_the_camera() {
        let mut w = Walk::new(floor(), [0.0; 3], 0.0, 0);
        w.give_control();
        let ahead = WalkInput { up: true, ..input() };
        for _ in 0..NO_INPUT - 1 {
            w.tick_player(&ahead, true);
        }
        assert_eq!(w.pos, [0.0; 3]);
        w.tick_player(&ahead, true);
        assert_eq!(w.pos, [0.0, -2.0, -29.0]);
        assert_eq!(w.motion, motion::RUN);
        w.tick_player(&input(), true);
        assert_eq!(w.motion, motion::RUN);
    }

    #[test]
    fn the_camera_stands_behind_and_shortens() {
        let mut w = Walk::new(floor(), [0.0; 3], 90.0, 0);
        for _ in 0..100 {
            w.tick_camera(&input(), true);
        }
        // Heading 90 faces +x, so the camera is on the -x side.
        assert!(w.eye[0] < -400.0 && w.eye[0] > -440.0, "{:?}", w.eye);
        assert!((w.target[1] - CAMERAS[0][1]).abs() < 1.0);
    }

    #[test]
    fn tilting_shortens_the_distance() {
        assert_eq!(tilt_factor(0.0), 1.0);
        assert_eq!(tilt_factor(0.25), 0.5);
        assert!(tilt_factor(0.1) < 1.0);
    }

    #[test]
    fn the_camera_has_settings_by_number() {
        let near = Walk::new(floor(), [0.0; 3], 0.0, 0);
        let far = Walk::new(floor(), [0.0; 3], 0.0, 8);
        assert_eq!((near.view_angle(), far.view_angle()), (43.0, 60.0));
        assert!(far.eye[2].abs() > near.eye[2].abs());
        assert_eq!([0, 1, 6, 7, 8].map(Walk::lasting), [0, 0, 0, 0, 8]);
        // Those past the last are as the first.
        assert_eq!(Walk::new(floor(), [0.0; 3], 0.0, 30).view_angle(), 43.0);
    }
}
