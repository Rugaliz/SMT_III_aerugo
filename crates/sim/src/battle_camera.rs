//! The battle's camera: where it looks before the battle starts (the whole stage), and the start camera that
//! sweeps from the enemies toward the party's side once they appear.

/// The camera: the point it looks at, the way it looks (unit length), its distance from that point and its field of
/// view (radians), with the start camera's path once it runs.
#[derive(Clone, Debug, PartialEq)]
pub struct BattleCamera {
    pub target: [f32; 3],
    pub direction: [f32; 3],
    pub distance: f32,
    pub fovy: f32,
    start: Option<StartPath>,
    /// A close-up under way, and the place it looks at.
    close: Option<(usize, Close)>,
}

/// A close-up asked for by an enemy's script: on one unit, or from its whole side toward it (ticks run, how much of
/// the first view is left, and that view's target and distance).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Close {
    One,
    Side { frame: u32, wait: u32, rate: f32, target: [f32; 3], distance: f32 },
}

/// The slope a close-up's distance is reckoned with, and how much wider the one that starts from a side ends.
const CLOSE_SLOPE: f32 = 0.349_065_84;
const SIDE_WIDER: f32 = 1.25;
/// The view of a side: the slopes for one unit and for more (halved), its least half size, the eye's height, and the
/// ticks before it moves in, by this share a tick.
const SIDE_ONE: f32 = 0.698_131_7;
const SIDE_MORE: f32 = 0.930_842_3;
const SIDE_LEAST: f32 = 400.0;
const SIDE_EYE: f32 = -160.0;
const SIDE_WAIT: u32 = 8;
const SIDE_SHARE: f32 = 0.835;
/// The ticks before the view moves in from where it is.
const MOVE_IN_WAIT: u32 = 15;

/// The view of the whole stage the battle starts with.
pub(crate) const ALL_TARGET: [f32; 3] = [-195.3, -321.2, -884.7];
pub(crate) const ALL_DIRECTION: [f32; 3] = [0.2207, 0.2273, 0.9485];
const ALL_DISTANCE: f32 = 1.0;
pub const FOVY: f32 = 0.698_131_7;
/// The field of view of cameras led by a model.
const MODEL_FOVY: f32 = std::f32::consts::FRAC_PI_4;

impl Default for BattleCamera {
    fn default() -> Self {
        Self {
            target: ALL_TARGET,
            direction: ALL_DIRECTION,
            distance: ALL_DISTANCE,
            fovy: FOVY,
            start: None,
            close: None,
        }
    }
}

/// One enemy as the start camera sees it: where it stands, its centre (from its feet, unscaled), width, height and
/// scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub pos: [f32; 3],
    pub center: [f32; 3],
    pub r: f32,
    pub h: f32,
    pub scl: f32,
}

impl Seen {
    /// The middle of its sphere (enemies stand unturned).
    fn sphere_center(&self) -> [f32; 3] {
        std::array::from_fn(|i| self.pos[i] + self.center[i] * self.scl)
    }

    fn height(&self) -> f32 {
        self.scl * self.h * 0.5 - self.sphere_center()[1]
    }

    fn radius(&self) -> f32 {
        self.scl * self.r.max(self.h)
    }
}

/// The start camera: the eye's and the target's paths (cubic curves through four points), the step they move by,
/// and how far it has got (0: speeds set, 1: waiting for the enemies, 2: speeding up, 3: at speed, 4: slowing,
/// 5: done).
#[derive(Clone, Debug, PartialEq)]
struct StartPath {
    eye: Curve,
    target: Curve,
    process: u8,
    accel: f32,
    /// A back attack's: it has no steps of its own.
    back: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Curve {
    pub points: [[f32; 3]; 4],
    pub weight: f32,
    pub step: f32,
}

impl Curve {
    /// The point at the current weight; then the weight moves on by the step (up to 1).
    pub fn run(&mut self) -> [f32; 3] {
        let t = self.weight;
        let u = 1.0 - t;
        let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
        let p = self.points;
        let v = std::array::from_fn(|i| k[0] * p[0][i] + k[1] * p[1][i] + k[2] * p[2][i] + k[3] * p[3][i]);
        self.weight = (self.weight + self.step).min(1.0);
        v
    }
}

/// The start camera's settings: its field of view widened for groups, the highest the eye starts and ends, the
/// speed while the enemies load and once they have, the nearest it frames a group and a single enemy, the width
/// at which it starts from the widest angle, the narrowest angle, how far the party stands, and its slowing down.
const WIDE: f32 = 1.333_333_4;
const EYE_START_HEIGHT: f32 = 160.0;
const EYE_END_HEIGHT: f32 = 160.0;
const LOADING_STEP: f32 = 0.002_777_777_8;
const LOADED_STEP: f32 = f32::from_bits(0x3D08_8889);
const SPEED_UP_TICKS: f32 = 10.0;
const GROUP_MIN: f32 = 400.0;
const SINGLE_MIN: f32 = 200.0;
const WIDEST: f32 = 1100.0;
const NARROWEST: f32 = 0.436_332_32;
const PARTY_DISTANCE: f32 = 800.0;
const SLOWING_AFTER: f32 = 0.75;
const SLOWING: f32 = 0.965;
const STOPPED: f32 = 0.001;
const THIRD: f32 = 0.333_333_34;
/// The start camera of a back attack: its speed while the enemies load, how much wider it sees both sides, the least
/// room of the party and half size of the enemies, where the hero stands when the party is not full, how much of the
/// distance the enemies take, and how far the way it looks goes from across to along the line between the sides
/// (tall, giant, low and other enemies).
const BACK_LOADING_STEP: f32 = LOADING_STEP * 0.25;
const BACK_WIDE: f32 = 1.55;
const BACK_PARTY_LEAST: f32 = 480.0;
const BACK_ENEMIES_LEAST: f32 = 400.0;
const BACK_HERO_X: f32 = -550.0;
const BACK_NEAR: f32 = 0.75;
const BACK_TURNS: [f32; 4] = [0.65, 0.715, 0.6635, 0.65];
const TALL: f32 = 450.0;
const GIANT: f32 = 800.0;
const LOW: f32 = 150.0;
/// A tall party before enemies that are not stands this much further back.
const TALL_PARTY: f32 = 300.0;
pub const STEPS_BACK: f32 = 250.0;

/// The original's arctangent series.
pub(crate) fn atan(x: f32) -> f32 {
    x * 0.999_999_76 - 0.333_257_38 * x * x * x + 0.193_886_43 * x * x * x * x * x
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}

fn length(v: [f32; 3]) -> f32 {
    v.iter().map(|x| x * x).sum::<f32>().sqrt()
}

fn lerp(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// The least and the most height of some units.
fn heights(of: &[Seen]) -> (f32, f32) {
    let h = of.iter().map(Seen::height);
    h.fold((f32::MAX, f32::MIN), |(low, high), h| (low.min(h), high.max(h)))
}

/// Whether the party steps back at a back attack: it is tall, and the enemies are not.
pub fn steps_back(enemies: &[Seen], party: &[Seen]) -> bool {
    heights(party).1 >= TALL_PARTY && heights(enemies).1 < TALL
}

/// A group's size as the camera reckons it, and its middle.
fn group(of: &[Seen]) -> (f32, [f32; 3]) {
    let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
    let (mut r, mut h) = (0.0f32, 0.0f32);
    for s in of {
        let (c, size) = (s.sphere_center(), s.scl * s.r);
        for (i, v) in [c[0], c[2]].into_iter().enumerate() {
            low[i] = low[i].min(v - size);
            high[i] = high[i].max(v + size);
        }
        (r, h) = (r.max(size), h.max(s.height()));
    }
    let size = (high[0] - low[0]).max(high[1] - low[1]).max(h);
    (0.25 * r + 0.5 * size, [(low[0] + high[0]) * 0.5, -h * 0.5, (low[1] + high[1]) * 0.5])
}

impl BattleCamera {
    /// Look at `target` along `direction` from `distance` away.
    pub fn look(&mut self, target: [f32; 3], direction: [f32; 3], distance: f32) {
        (self.target, self.direction) = (target, direction);
        (self.distance, self.fovy) = (distance, FOVY);
        self.close = None;
    }

    /// Look at `target` from `eye`, as the models that lead the camera have it.
    pub fn look_between(&mut self, target: [f32; 3], eye: [f32; 3]) {
        let way: [f32; 3] = std::array::from_fn(|i| target[i] - eye[i]);
        let distance = way.iter().map(|v| v * v).sum::<f32>().sqrt();
        if distance > 0.0 {
            self.look(target, way.map(|v| v / distance), distance);
            self.fovy = MODEL_FOVY;
        }
    }

    /// Stand at `pos`, turned by `rot`.
    pub fn look_from(&mut self, pos: [f32; 3], rot: [f32; 4]) {
        let [x, y, z, w] = rot;
        // (0, 0, 1) turned the other way round: the original applies the turn inverted.
        let d = [2.0 * (x * z - w * y), 2.0 * (y * z + w * x), 1.0 - 2.0 * (x * x + y * y)];
        self.direction = d;
        self.target = std::array::from_fn(|i| pos[i] + d[i]);
        (self.distance, self.fovy) = (1.0, FOVY);
        self.close = None;
    }

    /// A close-up of the unit at `place`, turned by `rot`, from in front of it; `size` is its close-up size, scaled.
    pub fn look_at(&mut self, place: usize, rot: [f32; 4], size: f32) {
        let [x, y, z, w] = rot;
        // (0, 0, -1) turned the other way round, as for the scripts' own views.
        self.direction = [-2.0 * (x * z - w * y), -2.0 * (y * z + w * x), 2.0 * (x * x + y * y) - 1.0];
        (self.distance, self.fovy) = (size / atan(CLOSE_SLOPE), FOVY);
        self.close = Some((place, Close::One));
    }

    /// The whole side `seen` of the unit at `place`, then moving in on that unit.
    pub fn look_at_side(&mut self, place: usize, seen: &[Seen]) {
        if seen.is_empty() {
            return;
        }
        let width: f32 = seen.iter().map(|e| 2.0 * e.scl * e.r).sum();
        let height = seen.iter().map(Seen::height).fold(0.0, f32::max);
        let slope = atan(if seen.len() > 1 { SIDE_MORE } else { SIDE_ONE } * 0.5);
        let half = (width.max(height) * 0.5).max(SIDE_LEAST);
        let z = PARTY_DISTANCE * 0.5;
        self.target = [0.0, -height * 0.5, z];
        let way = sub(self.target, [0.0, SIDE_EYE, z - half / slope]);
        self.distance = length(way);
        self.direction = way.map(|v| v / self.distance);
        // Asked for again while it runs, it goes on from where it was.
        let run = match self.close {
            Some((_, run @ Close::Side { .. })) => run,
            _ => self.start_here(SIDE_WAIT),
        };
        self.close = Some((place, run));
    }

    fn start_here(&self, wait: u32) -> Close {
        Close::Side { frame: 0, wait, rate: 1.0, target: self.target, distance: self.distance }
    }

    /// From the view as it is, a while later move in on the unit at `place`.
    pub fn move_in(&mut self, place: usize) {
        self.close = Some((place, self.start_here(MOVE_IN_WAIT)));
    }

    /// The place a close-up looks at.
    pub fn close_place(&self) -> Option<usize> {
        self.close.map(|c| c.0)
    }

    /// One tick of the close-up: its unit's point is at `point`, and its close-up size, scaled, is `size`.
    pub fn close_tick(&mut self, point: [f32; 3], size: f32) {
        match &mut self.close {
            None => {}
            Some((_, Close::One)) => self.target = point,
            Some((_, Close::Side { frame, wait, rate, target, distance })) => {
                if *frame >= *wait {
                    *rate *= SIDE_SHARE;
                    let (from, far, rate) = (*target, *distance, *rate);
                    let eye = self.eye();
                    self.target = lerp(point, from, rate);
                    if rate > STOPPED {
                        let way = sub(self.target, eye);
                        let l = length(way);
                        self.direction = way.map(|v| v / l);
                    }
                    self.fovy = FOVY;
                    let near = size * SIDE_WIDER / atan(CLOSE_SLOPE);
                    self.distance = ((far - near) * rate + near).max(near);
                }
                if let Some((_, Close::Side { frame, .. })) = &mut self.close {
                    *frame += 1;
                }
            }
        }
    }

    /// Where the eye stands.
    pub fn eye(&self) -> [f32; 3] {
        std::array::from_fn(|i| self.target[i] - self.direction[i] * self.distance)
    }

    /// Start the start camera on the enemies standing `interval` apart; nothing without enemies.
    pub fn start(&mut self, enemies: &[Seen], interval: f32) {
        let Some(first) = enemies.first() else { return };
        let n = enemies.len();
        let mut w: f32 = enemies.iter().map(|e| 2.0 * e.scl * e.r).sum();
        let h_max = enemies.iter().map(Seen::height).fold(f32::MIN, f32::max);
        w += (n - 1) as f32 * interval;
        let quarter = std::f32::consts::FRAC_PI_4;
        let angle = if w >= WIDEST { quarter } else { (w / WIDEST * quarter).max(NARROWEST) };
        let fov = FOVY * if n > 1 { WIDE } else { 1.0 };
        let k = atan(fov / 2.0);
        let re = (w.max(h_max) * 0.5).max(GROUP_MIN) / k;
        let rs = first.radius().max(SINGLE_MIN) / k;
        let c = first.sphere_center();
        let d = (re - rs) * 0.25 + rs;
        let (s, co) = angle.sin_cos();
        let mut eye_start = [c[0] + s * d, c[1], c[2] - co * d];
        if eye_start[1] < -EYE_START_HEIGHT {
            eye_start[1] = -EYE_START_HEIGHT;
        }
        let target_start = [-w * 0.25, c[1], c[2]];
        let target_end = [0.0, -h_max * 0.5, PARTY_DISTANCE * 0.5];
        let eye_end = [0.0, -EYE_END_HEIGHT, PARTY_DISTANCE * 0.5 - re];
        let ratios = [0.0, THIRD, THIRD + THIRD, THIRD + THIRD + THIRD];
        let curve = |a, b| Curve { points: ratios.map(|r| lerp(a, b, r)), weight: 0.0, step: 0.0 };
        self.start = Some(StartPath {
            eye: curve(eye_start, eye_end),
            target: curve(target_start, target_end),
            process: 0,
            accel: 0.0,
            back: false,
        });
        self.animate(false);
    }

    /// The start camera of a back attack: from the enemies, over the party's shoulders, to both sides seen across.
    /// (The first of the party is the hero; the party already stands back if it has to.)
    pub fn start_back(&mut self, enemies: &[Seen], party: &[Seen], interval: f32) {
        let Some(hero) = party.first().filter(|_| !enemies.is_empty()) else { return };
        let (low, tall) = heights(enemies);
        let room = party.iter().map(|p| p.scl * p.r).fold(0.0, f32::max);
        let (party_size, mut p) = group(party);
        (p[1], p[2]) = (0.0, p[2] - room);
        let mut e = group(enemies).1;
        e[1] = -low * 0.5;
        let turn = match (tall < TALL, tall > GIANT) {
            (true, _) if low > LOW => BACK_TURNS[0],
            (true, _) => BACK_TURNS[2],
            (_, true) => BACK_TURNS[1],
            _ => BACK_TURNS[3],
        };
        let between = sub(e, p);
        let l = length(between);
        let d = between.map(|v| v / l);
        // Across the line between the sides, on the ground.
        let across = [0.0, d[2], -d[1]];
        let end_way = lerp(across, d, turn);
        let end_target = lerp(e, p, 0.5);
        let k = atan(FOVY * BACK_WIDE * 0.5);
        let end_distance = (l * 0.5 - room * 0.5) / k + party_size.max(BACK_PARTY_LEAST) / k;
        let mut wide: f32 = enemies.iter().map(|e| 2.0 * e.scl * e.r).sum();
        wide += (enemies.len() - 1) as f32 * interval;
        let size = (wide.max(tall) * 0.5).max(BACK_ENEMIES_LEAST);
        let target = [0.0, -tall * 0.5, PARTY_DISTANCE * 0.5];
        let distance = size * BACK_NEAR / atan(FOVY * WIDE * 0.5);
        let mut from = hero.sphere_center();
        if party.len() < 4 {
            from[0] = BACK_HERO_X;
        }
        from[1] = target[1];
        let way = sub(target, from);
        let way = way.map(|v| v / length(way));
        let eye = |t: [f32; 3], w: [f32; 3], d: f32| std::array::from_fn(|i| t[i] - w[i] * d);
        let eyes = [
            eye(target, way, distance),
            eye(target, way, end_distance),
            eye(target, lerp(way, end_way, 0.5), end_distance),
            eye(end_target, end_way, end_distance),
        ];
        let targets = [target, lerp(target, end_target, 0.333), lerp(target, end_target, 0.666), end_target];
        let curve = |points| Curve { points, weight: 0.0, step: BACK_LOADING_STEP };
        self.fovy = FOVY;
        self.start = Some(StartPath {
            eye: curve(eyes),
            target: curve(targets),
            process: 0,
            accel: (LOADED_STEP - LOADING_STEP) / SPEED_UP_TICKS,
            back: true,
        });
        self.animate(false);
    }

    /// The start camera has finished.
    pub fn start_done(&self) -> bool {
        self.start.as_ref().is_some_and(|p| p.process == 5)
    }

    /// One tick of the start camera; `loaded`: every enemy's model is there.
    pub fn tick(&mut self, loaded: bool) {
        if self.start.is_some() {
            self.animate(loaded);
        }
    }

    fn animate(&mut self, loaded: bool) {
        let Some(p) = &mut self.start else { return };
        if p.back {
            if loaded {
                let step = (p.eye.step + p.accel).min(LOADED_STEP);
                (p.eye.step, p.target.step) = (step, step);
            }
            self.follow();
            return;
        }
        match p.process {
            0 => {
                (p.eye.weight, p.target.weight) = (0.0, 0.0);
                (p.eye.step, p.target.step) = (LOADING_STEP, LOADING_STEP);
                p.accel = (LOADED_STEP - LOADING_STEP) / SPEED_UP_TICKS;
                p.process = 1;
            }
            1 => {
                if loaded {
                    p.process = 2;
                }
            }
            2 => {
                p.target.step += p.accel;
                p.eye.step += p.accel;
                if p.target.step >= LOADED_STEP {
                    (p.target.step, p.eye.step) = (LOADED_STEP, LOADED_STEP);
                    p.process = 3;
                }
            }
            3 => {
                if p.eye.weight > SLOWING_AFTER {
                    p.process = 4;
                }
            }
            4 => {
                p.eye.step *= SLOWING;
                if p.eye.step < STOPPED {
                    p.eye.step = 0.0;
                }
                p.target.step = p.eye.step;
                if p.eye.weight >= 1.0 || p.eye.step == 0.0 {
                    p.process = 5;
                }
            }
            _ => return,
        }
        self.follow();
    }

    /// The view at the path's next points.
    fn follow(&mut self) {
        let Some(p) = &mut self.start else { return };
        let (e, t) = (p.eye.run(), p.target.run());
        if p.back && p.eye.weight > SLOWING_AFTER {
            let step = p.eye.step * SLOWING;
            let step = if step < STOPPED { 0.0 } else { step };
            (p.eye.step, p.target.step) = (step, step);
        }
        if p.back && (p.eye.weight >= 1.0 || p.eye.step == 0.0) {
            p.process = 5;
        }
        let way = sub(t, e);
        let l = length(way);
        self.target = t;
        self.distance = l;
        if l > 0.0 {
            self.direction = way.map(|v| v / l);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_view_looks_at_the_enemy_it_shows() {
        // A view the game's scripts use on an enemy standing at (0, 0, 400), seen from its left.
        let mut c = BattleCamera::default();
        c.look_from([-58.41, -110.9, 174.91], [-0.15, -0.14, 0.02, 0.98]);
        let at = 225.0 / c.direction[2];
        let x = -58.41 + c.direction[0] * at;
        assert!(x.abs() < 15.0, "{x}");
        assert!(c.direction[1] < 0.0, "{:?}", c.direction);
        assert_eq!(c.eye().map(|v| (v * 10.0).round()), [-584.0, -1109.0, 1749.0]);
    }

    #[test]
    fn close_ups_look_at_the_unit_from_its_front() {
        // An enemy that faces the party (turned half around): seen from the party's side.
        let mut c = BattleCamera::default();
        c.look_at(4, [0.0, 1.0, 0.0, 0.0], 95.0);
        c.close_tick([10.0, -120.0, 400.0], 95.0);
        assert_eq!((c.target, c.direction), ([10.0, -120.0, 400.0], [0.0, 0.0, 1.0]));
        assert!(c.eye()[2] < 400.0);
    }

    #[test]
    fn a_side_view_waits_then_moves_in() {
        let mut c = BattleCamera::default();
        let e = Seen { pos: [0.0, 0.0, 400.0], center: [0.0, -100.0, 0.0], r: 60.0, h: 200.0, scl: 1.0 };
        c.look_at_side(4, &[e, e]);
        // Tall as 200: half of it up; the eye far enough back for the least half size.
        assert_eq!(c.target, [0.0, -100.0, 400.0]);
        assert!((c.eye()[1] - SIDE_EYE).abs() < 0.01);
        let first = c.clone();
        let point = [50.0, -150.0, 400.0];
        for _ in 0..SIDE_WAIT {
            c.close_tick(point, 60.0);
        }
        assert_eq!((c.target, c.distance), (first.target, first.distance));
        c.close_tick(point, 60.0);
        assert!(c.distance < first.distance && c.target[0] > 0.0);
        for _ in 0..80 {
            c.close_tick(point, 60.0);
        }
        assert!((c.target[0] - 50.0).abs() < 0.01);
        assert!((c.distance - 75.0 / atan(CLOSE_SLOPE)).abs() < 0.1);
    }

    #[test]
    fn a_back_attack_is_seen_from_across() {
        let one = |x: f32, z: f32| Seen {
            pos: [x, 0.0, z],
            center: [0.0, -90.0, 0.0],
            r: 50.0,
            h: 180.0,
            scl: 1.0,
        };
        let enemies = [one(-60.0, 400.0), one(60.0, 400.0)];
        let party = [one(-200.0, -400.0), one(0.0, -400.0), one(200.0, -400.0)];
        assert!(!steps_back(&enemies, &party));
        let mut c = BattleCamera::default();
        c.start_back(&enemies, &party, 50.0);
        // From behind the hero first.
        assert!(c.eye()[2] < c.target[2] && c.eye()[0] < 0.0, "{:?}", c.eye());
        let mut n = 0;
        while !c.start_done() {
            c.tick(true);
            n += 1;
            assert!(n < 200);
        }
        assert!((25..80).contains(&n), "{n}");
        // Then the middle between the sides, from above.
        assert!(c.target[2].abs() < 60.0, "{:?}", c.target);
        assert!(c.eye()[1] < c.target[1], "{:?}", c.eye());
    }

    #[test]
    fn start_camera_waits_for_the_enemies_then_finishes() {
        let mut c = BattleCamera::default();
        assert_eq!(c.eye(), std::array::from_fn(|i| ALL_TARGET[i] - ALL_DIRECTION[i]));
        let pixie = Seen { pos: [0.0, 0.0, 400.0], center: [0.0, -104.0, 0.0], r: 25.0, h: 98.0, scl: 1.0 };
        c.start(&[pixie], 50.0);
        // Started: speeds set, not loaded yet: it creeps.
        for _ in 0..20 {
            c.tick(false);
        }
        assert!(!c.start_done());
        let mut n = 0;
        while !c.start_done() {
            c.tick(true);
            n += 1;
            assert!(n < 200);
        }
        // It ends looking at the middle of the party's side.
        assert!((c.target[2] - PARTY_DISTANCE * 0.5).abs() < 60.0, "{:?}", c.target);
        assert!((30..45).contains(&n), "{n}");
    }
}
