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
}

/// The view of the whole stage the battle starts with.
const ALL_TARGET: [f32; 3] = [-195.3, -321.2, -884.7];
const ALL_DIRECTION: [f32; 3] = [0.2207, 0.2273, 0.9485];
const ALL_DISTANCE: f32 = 1.0;
pub const FOVY: f32 = 0.698_131_7;

impl Default for BattleCamera {
    fn default() -> Self {
        Self { target: ALL_TARGET, direction: ALL_DIRECTION, distance: ALL_DISTANCE, fovy: FOVY, start: None }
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
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Curve {
    points: [[f32; 3]; 4],
    weight: f32,
    step: f32,
}

impl Curve {
    /// The point at the current weight; then the weight moves on by the step (up to 1).
    fn run(&mut self) -> [f32; 3] {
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

/// The original's arctangent series.
fn atan(x: f32) -> f32 {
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

impl BattleCamera {
    /// Stand at `pos`, turned by `rot`.
    pub fn look_from(&mut self, pos: [f32; 3], rot: [f32; 4]) {
        let [x, y, z, w] = rot;
        // (0, 0, 1) turned the other way round: the original applies the turn inverted.
        let d = [2.0 * (x * z - w * y), 2.0 * (y * z + w * x), 1.0 - 2.0 * (x * x + y * y)];
        self.direction = d;
        self.target = std::array::from_fn(|i| pos[i] + d[i]);
        (self.distance, self.fovy) = (1.0, FOVY);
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
        let (e, t) = (p.eye.run(), p.target.run());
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
