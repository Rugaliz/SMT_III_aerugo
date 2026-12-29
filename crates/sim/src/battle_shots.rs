//! The battle camera's shots during turns: behind the unit whose command is chosen, over the attacker's shoulder, the
//! caster and the targets of skills. A shot may move and turn units and show or hide them. The shots made for single
//! bosses and guests are not ported: the usual view stands in for them.

use crate::battle_camera::Curve;
use crate::battle_camera::{ALL_DIRECTION, ALL_TARGET, atan};
use crate::rng::Rng;
use crate::skill_shot_tables::SKILL_SHOTS;

type V = [f32; 3];

/// Shots, by number (as the battle asks for them).
pub const COMMAND: u8 = 2;
pub const COMMAND_BAD: u8 = 3;
pub const TARGETS: u8 = 4;
pub const ATTACK: u8 = 5;
pub const SKILL_START: u8 = 6;
pub const CUT_USER: u8 = 7;
pub const CUT_FIRST: u8 = 8;
pub const CUT_SECOND: u8 = 9;
/// Both of a talk; the demon alone.
pub const TALK_BOTH: u8 = 14;
pub const TALK_ONE: u8 = 15;
pub const TALK_HELP: u8 = 16;
pub const PLAYER_SIDE: u8 = 20;
pub const ENEMY_SIDE: u8 = 21;
pub const ENEMY_BAD: u8 = 25;
/// No shot: something else moves the camera. The enemies once their boss has split (a number of the port's own).
pub const NONE: u8 = 0;
pub const AFTER_SPLIT: u8 = 0x40;
/// The enemies calling each other to merge.
pub const CALLING: u8 = 0x41;

/// Angles (radians) and the slopes distances are reckoned with.
const DEG_10: f32 = 0.174_532_92;
const DEG_15: f32 = 0.261_799_4;
/// How far a talk's view is turned from its line.
const TALK_TURN: f32 = std::f32::consts::FRAC_PI_6;
/// Half the view that both talkers must fit in when a helper steps in.
const HELP_VIEW: f32 = 0.495_673_48;
const DEG_20: f32 = 0.349_065_84;
const DEG_24: f32 = 0.418_879_03;
const DEG_26: f32 = 0.453_785_57;
const DEG_27: f32 = 0.471_238_88;
const DEG_28: f32 = 0.495_673_48;
const DEG_30: f32 = std::f32::consts::FRAC_PI_6;
const DEG_31: f32 = 0.541_052_04;
const DEG_35: f32 = 0.610_865_24;
const DEG_40: f32 = 0.698_131_7;
const DEG_45: f32 = std::f32::consts::FRAC_PI_4;
const FOVY: f32 = 0.698_131_7;
/// How far behind a unit the camera stands before the biggest bosses, and the least height it keeps there.
const BEHIND: f32 = 950.0;
const LEAST_UP: f32 = -10.0;
/// The eye stays this far over the ground.
const FLOOR: f32 = -20.0;
/// An attack's camera stays with its first pose for this long, and a reach from which it keeps it.
const NEAR_TICKS: u32 = 11;
const LONG_REACH: f32 = 450.0;

/// A unit as the camera sees it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Body {
    /// Its model stands on the stage.
    pub there: bool,
    pub enemy: bool,
    /// The hero is 0.
    pub id: u16,
    pub pos: V,
    pub home: V,
    /// The way it faces about the vertical axis (0: the player's side's way), now and as it was placed.
    pub heading: f32,
    pub home_heading: f32,
    pub center: V,
    pub r: f32,
    pub h: f32,
    pub scale: f32,
    /// How far its motion reaches, and its close-up size.
    pub reach: f32,
    pub one_shot: f32,
    /// The point close-ups look at, if known.
    pub mark: Option<V>,
    /// Asked to be shown or hidden this tick.
    pub shown: Option<bool>,
}

impl Body {
    fn sr(&self) -> f32 {
        self.scale * self.r
    }

    /// The middle of its sphere.
    pub fn middle(&self) -> V {
        add(self.pos, rot_y(self.heading, self.center.map(|c| c * self.scale)))
    }

    fn height(&self) -> f32 {
        self.scale * self.h * 0.5 - self.middle()[1]
    }

    fn radius(&self) -> f32 {
        self.scale * self.r.max(self.h)
    }

    fn face(&mut self, p: V) {
        let c = self.middle();
        let (x, z) = (p[0] - c[0], p[2] - c[2]);
        if (x, z) != (0.0, 0.0) {
            self.heading = atan2(x, z);
        }
    }

    /// Face `p`, but at most `most` away from straight on.
    fn face_within(&mut self, p: V, most: f32) {
        let c = self.middle();
        let (x, z) = (p[0] - c[0], p[2] - c[2]);
        if (x, z) != (0.0, 0.0) {
            let limit = (most.sin() / most.cos() * z).abs();
            self.heading = atan2(if limit > x.abs() { x } else { limit.copysign(x) }, z);
        }
    }

    /// The close-up point, or the middle.
    fn point(&self) -> V {
        self.mark.unwrap_or_else(|| self.middle())
    }

    /// The way its side faces.
    fn facing(&self) -> V {
        side_facing(self.enemy)
    }

    /// A few bosses are never turned.
    fn turns(&self) -> bool {
        !matches!(self.id, 0x102 | 0x103 | 0x108 | 0x123..=0x125 | 0x146..=0x148 | 0x156..=0x158)
    }
}

/// What the battle tells the camera.
#[derive(Clone, Copy, Debug, Default)]
pub struct Info {
    /// The acting unit and its targets (a bit each); while a target is chosen, all that may be.
    pub user: usize,
    pub targets: u16,
    /// The unit whose turn it is, and the turn's place in the order.
    pub commander: Option<usize>,
    pub turn: i32,
    /// How many turns the sides have had.
    pub rounds: i32,
    pub players_turn: bool,
    pub formation: i32,
    pub skill: usize,
    /// The user is poisoned; the last skill was sent back or drained.
    pub poisoned: bool,
    pub returned: bool,
    /// A demon is being called to the user's side.
    pub calling: bool,
    /// How far apart the enemies stand.
    pub interval: f32,
}

/// The boss that splits: once it has, the party stands further back, and this is looked at from so far.
const SPLIT_BACK: f32 = 700.0;
const SPLIT_TARGET: V = [34.067_42, -180.0, 235.191_56];
const SPLIT_DISTANCE: f32 = 1700.0;
const FIRST_ENEMY: usize = 4;

/// The generator the camera's own choices draw from (apart from the battle's).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Dice([u32; 4]);

impl Dice {
    fn next(&mut self) -> u32 {
        let [a, b, c, d] = self.0;
        let n = ((d << 1) | (c >> 31)) ^ ((a >> 30) | (b << 2));
        self.0 = [n, a, b, c];
        n
    }

    fn coin(&mut self) -> bool {
        self.next() & 1 != 0
    }
}

/// How a skill is shown: its shots, angles, and the least height and width.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct SkillShot {
    /// The user's shot as the table has it, and as it is taken; the targets' shot.
    table: u8,
    user: u8,
    targets: u8,
    up: f32,
    round: f32,
    height: f32,
    width: f32,
}

/// A closing-in from a first view to a close-up: the first target and distance, how much of it is left, and its change.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Closing {
    target: V,
    distance: f32,
    rate: f32,
    add: f32,
}

/// The camera: its pose and what its shot keeps from tick to tick.
#[derive(Clone, Debug, Default)]
pub struct Shots {
    pub target: V,
    pub direction: V,
    pub distance: f32,
    /// The shot, its ticks, and whether its pose counts (not before the first shot).
    pub state: u8,
    frame: u32,
    pub on: bool,
    angle: f32,
    /// An orbit: ticks left, and the turn of a tick.
    orbit: (u32, f32),
    near: u32,
    reach: f32,
    turn: i32,
    info: SkillShot,
    closing: Closing,
    /// Where a closing-in on a side ends.
    closing_end: V,
    hero_frame: u32,
    dice: Dice,
    stand_in: bool,
    /// A flight along the enemies, when a shot is one.
    flight: Option<Flight>,
}

/// The camera's flight along the enemies that become one.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Flight {
    eye: Curve,
    target: Curve,
}

fn add(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] + b[i])
}

fn sub(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] - b[i])
}

fn len(v: V) -> f32 {
    v.iter().map(|x| x * x).sum::<f32>().sqrt()
}

fn unit(v: V) -> V {
    let l = len(v);
    if l > 0.0 { v.map(|x| x / l) } else { v }
}

fn lerp(a: V, b: V, t: f32) -> V {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

fn rot_x(a: f32, [x, y, z]: V) -> V {
    let (s, c) = a.sin_cos();
    [x, y * c - z * s, y * s + z * c]
}

pub fn rot_y(a: f32, [x, y, z]: V) -> V {
    let (s, c) = a.sin_cos();
    [x * c + z * s, y, z * c - x * s]
}

/// The original's two-sided arctangent, by its series.
pub(crate) fn atan2(y: f32, x: f32) -> f32 {
    let (ax, ay) = (x.abs(), y.abs());
    let v = if ax > ay { atan(ay / ax) } else { std::f32::consts::FRAC_PI_2 - atan(ax / ay) };
    let v = if x < 0.0 { std::f32::consts::PI - v } else { v };
    if y < 0.0 { -v } else { v }
}

fn side_facing(enemy: bool) -> V {
    [0.0, 0.0, if enemy { -1.0 } else { 1.0 }]
}

/// The bodies of one side that stand on the stage.
fn side(b: &[Body], enemy: bool) -> impl Iterator<Item = &Body> {
    b.iter().filter(move |f| f.there && f.enemy == enemy)
}

/// A side's size as the camera reckons it, and its middle.
fn sphere(b: &[Body], enemy: bool) -> (f32, V) {
    let mut low = [f32::MAX; 2];
    let mut high = [f32::MIN; 2];
    let (mut r, mut h, mut any) = (0.0f32, 0.0f32, false);
    for f in side(b, enemy) {
        let (c, s) = (f.middle(), f.sr());
        for (i, v) in [c[0], c[2]].into_iter().enumerate() {
            low[i] = low[i].min(v - s);
            high[i] = high[i].max(v + s);
        }
        (r, h, any) = (r.max(s), h.max(f.height()), true);
    }
    if !any {
        return (0.0, [0.0; 3]);
    }
    let size = (high[0] - low[0]).max(high[1] - low[1]).max(h);
    (0.25 * r + 0.5 * size, [(low[0] + high[0]) * 0.5, -h * 0.5, (low[1] + high[1]) * 0.5])
}

/// The middle of a side.
pub fn side_middle(b: &[Body], enemy: bool) -> V {
    sphere(b, enemy).1
}

/// The view of an enemy that lands: what it looks at, and the eye's way from over the hero's shoulder to behind the
/// party.
pub fn landing(b: &[Body]) -> (V, [V; 4]) {
    let most = |enemy: bool, f: &dyn Fn(&Body) -> f32| side(b, enemy).map(f).fold(0.0f32, f32::max);
    let tall = most(true, &Body::height);
    let wide = side(b, true).map(|f| 2.0 * f.sr()).sum::<f32>().max(tall);
    let target = [0.0, -tall * 0.5, LANDS_Z];
    let k = atan(DEG_30);
    let behind = [0.0, -most(false, &Body::height), -LANDS_Z];
    let far = len(sub(target, behind)) + sphere(b, false).0.max(250.0) / k;
    let near = (wide * 0.5).max(400.0) * 0.75 / k;
    let hero = &b[0];
    let mut from = hero.middle();
    if side(b, false).count() < 4 {
        from[0] = -550.0;
    }
    from[1] = target[1];
    let eye = |way: V, d: f32| sub(target, way.map(|v| v * d));
    let first = eye(unit(sub(target, from)), near);
    from[1] = from[1].min(-hero.height());
    let over = unit(sub(target, from));
    let back = unit(sub(target, behind));
    (target, [first, eye(over, far), eye(lerp(back, over, 0.5), far), eye(back, far)])
}

/// How far from the middle each side stands.
const LANDS_Z: f32 = 400.0;

/// The heights of some bodies: the least (and whose middle), and the most.
fn heights<'a>(b: impl Iterator<Item = &'a Body>) -> Option<(f32, V, f32)> {
    b.fold(None, |m: Option<(f32, V, f32)>, f| {
        let h = f.height();
        Some(match m {
            None => (h, f.middle(), h.max(0.0)),
            Some((low, c, high)) => {
                let (low, c) = if h < low { (h, f.middle()) } else { (low, c) };
                (low, c, high.max(h))
            }
        })
    })
}

/// The room a unit takes before the camera.
fn room(sr: f32) -> f32 {
    let r = if sr > 150.0 {
        sr
    } else if sr > 90.0 {
        1.5 * sr
    } else {
        2.0 * sr
    };
    r / atan(DEG_20)
}

/// The height a group is looked at: half the least one's middle, unless that one is low.
fn look_height((low, c, _): (f32, V, f32)) -> f32 {
    if low > 150.0 { (c[1] - low * 0.5) * 0.5 } else { 0.0 }
}

fn pop(b: &mut [Body], places: bool, turns: bool) {
    for f in b.iter_mut().filter(|f| f.there) {
        if places {
            f.pos = f.home;
        }
        if turns {
            f.heading = f.home_heading;
        }
    }
}

/// Everyone in view, from beside the party: around the enemies' place, or around `at`. (A camera is what it looks at,
/// the way there and how far it is.)
pub fn pose_of_all(b: &[Body], at: Option<V>) -> (V, V, f32) {
    let tallest = |enemy| side(b, enemy).map(Body::height).fold(0.0, f32::max);
    let target = at.unwrap_or([0.0, -tallest(true) / 4.0, 400.0]);
    let up = if at.is_some() { 0.75 } else { 1.0 };
    let way = sub(target, [0.0, -tallest(false) * up, -400.0]);
    (target, unit(way), len(way) + sphere(b, false).0.max(250.0) / atan(DEG_30))
}

/// The enemies' middle, and how far off they are all in view.
pub fn enemies_ahead(b: &[Body]) -> (V, f32) {
    let (size, middle) = sphere(b, true);
    (middle, size / atan(DEG_20))
}

/// The unit at `of` seen from behind, before the boss at `boss`.
pub fn before(b: &[Body], of: usize, boss: usize) -> (V, V, f32) {
    let (at, c, h) = (b[boss].middle(), b[of].middle(), b[of].height());
    let back = unit(sub([c[0], -h, c[2]], at));
    let eye = [c[0] + back[0] * BEHIND, (back[1] * BEHIND - h).min(LEAST_UP), c[2] + back[2] * BEHIND];
    let way = sub(at, eye);
    (at, unit(way), len(way))
}

fn show_all(b: &mut [Body], shown: bool) {
    for f in b.iter_mut().filter(|f| f.there) {
        f.shown = Some(shown);
    }
}

fn show_side(b: &mut [Body], enemy: bool) {
    for f in b.iter_mut().filter(|f| f.there && f.enemy == enemy) {
        f.shown = Some(true);
    }
}

/// Of the side of `of`, show only those `kept`.
fn only(b: &mut [Body], of: usize, kept: impl Fn(usize) -> bool) {
    let enemy = b[of].enemy;
    for (i, f) in b.iter_mut().enumerate().filter(|(_, f)| f.there && f.enemy == enemy) {
        f.shown = Some(kept(i));
    }
}

/// A boss whose shot at the start of a skill is its own.
fn own_start(user: &Body, skill: usize) -> bool {
    match user.id {
        0x102 | 0x103 | 0x108 | 0x123..=0x125 => true,
        0x158 => matches!(skill, 0x10E | 0x111),
        _ => false,
    }
}

/// A boss whose shot of a skill's effect is its own.
fn own_skill(user: &Body, skill: usize) -> bool {
    match user.id {
        0x100 => FORNEUS_SKILLS.contains(&skill),
        0x102 => skill == 0xAE,
        0x103 | 0x124 => matches!(skill, 0xA9 | 0xAA | 0xEA),
        0x108 => matches!(skill, 0xDB..=0xDD),
        0x10D => skill == 0xE9,
        0x115 => skill == 0x9B,
        0x11F => matches!(skill, 0 | 0xA5 | 0xF2),
        0x120 => skill == 0xC9,
        0x123 => skill == 0xAB,
        0x125 => matches!(skill, 0xAC | 0xF1 | 0xFE),
        0x146..=0x148 => skill == 0,
        0x156 => skill == 0xEB,
        0x157 => skill == 0x103,
        0x158 => skill == 0x111,
        0x161 => skill == 0x9F,
        _ => false,
    }
}

/// Whether a shot `kind` with a boss and the other side is that boss's alone: as the user, and as the first target.
fn own_across(user: &Body, target: &Body, kind: i32) -> bool {
    let of_user = matches!(user.id, 0x102 | 0x103 | 0x108 | 0x11F | 0x123..=0x125 | 0x141 | 0x156..=0x158);
    let of_target =
        matches!(target.id, 0x102 | 0x103 | 0x108 | 0x10D | 0x11F | 0x123..=0x125 | 0x156..=0x158);
    of_user && matches!(kind, 0 | 1) || of_target
}

/// A boss so tall that the shots it shares with the other side are another kind.
fn tall_boss(f: &Body) -> bool {
    f.id >= 0x100 && f.height() > 500.0
}

/// Targets that do not turn to a tall boss: big ones that keep their places.
fn rooted(id: u16) -> bool {
    matches!(id, 0x102 | 0x103 | 0x108 | 0x123..=0x125 | 0x146..=0x148 | 0x156..=0x158)
}

/// The crowd of spirits, alone and as one, and its own skills: throwing itself away, a blow, and becoming one.
const CROWD: [u16; 6] = [0x101, 0x111, 0x113, 0x126, 0x127, 0x128];
const CROWD_LEAPS: usize = 0x99;
const CROWD_STRIKES: usize = 0xBF;
const CROWD_JOINS: usize = 0xFC;
/// Where one that throws itself away is seen from, the turn of a tick, and for how long.
const LEAP_EYE: V = [-385.7, -10.0, -488.4];
const LEAP_TURN: f32 = -0.008_726_646;
const LEAP_TICKS: u32 = 49;
/// The flight along those that become one: how high the first is looked at, the turns its eye starts by, how much of
/// the way sideways each has gone, the speed's growth and most, and how it slows near the end.
const FLIGHT_HEIGHT: f32 = -160.0;
const FLIGHT_TURNS: [f32; 3] = [1.308_997, std::f32::consts::FRAC_PI_3, 0.872_664_6];
const FLIGHT_ASIDE: [f32; 3] = [0.0, 0.5, 0.833_333_3];
const FLIGHT_GROWS: f32 = 0.000_952_380_94;
const FLIGHT_MOST: f32 = 0.014_285_714;
const FLIGHT_SLOWS: (f32, f32) = (0.75, 0.965);

impl Flight {
    fn along(b: &[Body], i: &Info) -> Self {
        let row = |(n, f): &(usize, &Body)| f.there && f.enemy && (*n == i.user || i.targets & 1 << n != 0);
        let row: Vec<&Body> = b.iter().enumerate().filter(row).map(|(_, f)| f).collect();
        let tall = row.iter().map(|f| f.height()).fold(0.0, f32::max);
        let wide =
            row.iter().map(|f| 2.0 * f.sr()).sum::<f32>() + row.len().saturating_sub(1) as f32 * i.interval;
        let k = atan(DEG_26);
        let end = [0.0, -tall * 0.5, 400.0];
        let far = [0.0, end[1], end[2] - (wide.max(tall) * 0.5).max(400.0) / k];
        let c = row.first().map_or([0.0; 3], |f| f.middle());
        let first = [c[0], FLIGHT_HEIGHT, c[2]];
        let back = -(row.first().map_or(0.0, |f| f.radius()).max(250.0) / k) * 1.15;
        let mut eye = [far; 4];
        for (n, p) in eye.iter_mut().take(3).enumerate() {
            *p = add(first, rot_y(FLIGHT_TURNS[n], [0.0, 0.0, back]));
            p[0] += (far[0] - p[0]) * FLIGHT_ASIDE[n];
        }
        let past = end[0] + wide * 0.25;
        let target = [first, [(past + first[0]) * 0.5, first[1], first[2]], [past, first[1], first[2]], end];
        let curve = |points| Curve { points, weight: 0.0, step: FLIGHT_GROWS };
        Self { eye: curve(eye), target: curve(target) }
    }

    /// The eye and what it looks at in this tick.
    fn tick(&mut self) -> (V, V) {
        let mut step = (self.target.step + FLIGHT_GROWS).min(FLIGHT_MOST);
        if self.eye.weight > FLIGHT_SLOWS.0 {
            step *= FLIGHT_SLOWS.1;
            if step < 0.001 {
                step = 0.0;
            }
        }
        (self.eye.step, self.target.step) = (step, step);
        (self.eye.run(), self.target.run())
    }
}

/// The first big demon's own skills, and the views it picks from: the point looked at and the way.
const FORNEUS: u16 = 0x100;
const FORNEUS_SKILLS: [usize; 2] = [10, 0xF4];
const FORNEUS_VIEWS: [(V, V); 4] = [
    ([459.5, -122.1, 752.6], [-0.450_5, 0.0663, -0.8903]),
    ([-238.1, -97.6, 757.9], [0.171_6, 0.0122, -0.9851]),
    ([-2.9, -232.4, -1378.6], [0.0052, 0.0645, 0.9979]),
    ([764.5, -706.7, 639.2], [-0.6054, 0.3837, -0.6973]),
];

/// Guests with shots of their own for these skills.
fn guest_shots(user: &Body, skill: usize) -> bool {
    matches!(user.id, 0xC0 | 0x153..=0x155) && matches!(skill, 263 | 264 | 267 | 269)
}

/// Views from high over the field: the point looked at and the way, for users left and right of the middle.
type High = [(V, V); 2];
const TOP_ENEMY: High = [
    ([435.9, -773.1, 628.2], [-0.3459, 0.5932, -0.727]),
    ([-387.7, -765.3, 660.5], [0.247, 0.5918, -0.7673]),
];
const TOP_PLAYER: High = [
    ([493.3, -577.5, -703.7], [-0.3424, 0.416, 0.8425]),
    ([-411.9, -594.4, -832.9], [0.2716, 0.4355, 0.8583]),
];
const TOP2_ENEMY: High = [
    ([-235.0, -875.9, -1381.6], [0.1615, 0.551, 0.8187]),
    ([176.2, -834.1, -1360.7], [-0.1092, 0.4678, 0.877]),
];
const TOP2_PLAYER: High = [
    ([-964.8, -578.3, -1059.2], [0.5428, 0.377, 0.7505]),
    ([625.5, -831.9, -1403.1], [-0.2574, 0.4964, 0.8291]),
];
/// More of them, by where the eye stands and the way, for two of the hero's skills.
const HERO_HIGH: High =
    [([-1062.39, -785.95, -1302.11], [0.58, 0.39, 0.72]), ([336.8, -778.35, -1247.04], [-0.17, 0.46, 0.87])];
const HERO_MIDDLE: (V, V) = ([0.0, -542.73, -1087.62], [0.0, 0.3, 0.96]);

/// The heights and turns skills name by number.
const UPS: [f32; 8] = [0.0, DEG_20, DEG_15, DEG_10, 0.0, -DEG_20, -DEG_15, -DEG_10];
const ROUNDS: [f32; 8] = [0.0, DEG_45, DEG_30, DEG_15, 0.0, -DEG_45, -DEG_30, -DEG_15];
const LEAST_HEIGHTS: [f32; 4] = [0.0, 400.0, 600.0, 800.0];
const LEAST_WIDTHS: [f32; 7] = [500.0, 600.0, 700.0, 800.0, 1000.0, 1100.0, 1200.0];

/// The hero's own way of being shown for a few skills: the skill, until which tick the camera circles it, how low it
/// looks, the turn of a tick, and the tick its last shot comes at.
const HERO_SKILLS: [(usize, u32, f32, f32, u32); 9] = [
    (131, 58, 0.1, 0.008_726_6, 87),
    (133, 54, 0.25, 0.008_726_6, 54),
    (136, 76, 0.25, 0.006_108_7, 0),
    (143, 41, 0.25, 0.006_108_7, 87),
    (144, 87, 0.25, 0.006_108_7, 87),
    (147, 87, 0.35, 0.006_108_7, 0),
    (160, 40, 0.45, 0.006_108_7, 40),
    (161, 50, 0.5, 0.006_108_7, 50),
    (163, 50, 0.15, 0.006_108_7, 50),
];
/// Ticks a plain skill of the hero is circled for, and the turn of each.
const HERO_CIRCLE: (u32, f32) = (35, 0.017_453_3);

impl Shots {
    pub fn new(seed: [u32; 4]) -> Self {
        Self { dice: Dice(seed), ..Self::default() }
    }

    pub fn seeded(&self) -> bool {
        self.dice != Dice::default()
    }

    pub fn eye(&self) -> V {
        std::array::from_fn(|i| self.target[i] - self.direction[i] * self.distance)
    }

    /// One tick. `asked` is the shot asked for; the shot that follows by itself is given back.
    pub fn tick(&mut self, asked: u8, b: &mut [Body], i: &Info, rng: &mut Rng) -> Option<u8> {
        let mut next = None;
        if asked != self.state {
            self.state = asked;
            (self.frame, self.angle, self.orbit) = (0, 0.0, (0, 0.0));
            next = self.start(b, i, rng);
        }
        self.run(b, i, rng);
        // The orbit goes on for its ticks and dies away.
        let (left, turn) = self.orbit;
        self.orbit = if left < 1 { (0, turn * 0.5) } else { (left - 1, turn) };
        if self.orbit.1 != 0.0 {
            self.direction = rot_y(self.orbit.1, self.direction);
        }
        self.frame += 1;
        next
    }

    /// The view of the whole stage, for shots that are not ported.
    fn stand_in(&mut self, b: &mut [Body], what: &str) {
        log::debug!("battle: {what} is not ported: the usual view stands in");
        show_all(b, true);
        (self.target, self.direction, self.distance) = (ALL_TARGET, ALL_DIRECTION, 1.0);
        (self.on, self.stand_in) = (true, true);
    }

    fn start(&mut self, b: &mut [Body], i: &Info, rng: &mut Rng) -> Option<u8> {
        (self.stand_in, self.flight) = (false, None);
        self.on = true;
        match self.state {
            COMMAND | COMMAND_BAD => self.command(b, i),
            TARGETS => {
                self.choosing(b, i);
                self.floor();
            }
            ATTACK => self.attack_start(b, i),
            SKILL_START => {
                self.skill_info(b, i, rng);
                return Some(CUT_USER);
            }
            CUT_USER => self.user_start(b, i, rng),
            CUT_FIRST => self.targets_start(b, i, rng),
            PLAYER_SIDE | ENEMY_SIDE => {
                let round = [0.0, 0.0, -DEG_15, DEG_15][(self.dice.next() & 3) as usize];
                self.whole_side(b, self.state == ENEMY_SIDE, DEG_15, round);
            }
            TALK_BOTH => self.both_start(b, i),
            TALK_ONE => self.one_start(b, i),
            TALK_HELP => self.help_start(b, i),
            CALLING => {
                let round = if self.dice.next() & 1 == 0 { DEG_35 } else { -DEG_35 };
                self.side_from(b, true, (DEG_35, round), 0.0);
                self.floor();
            }
            AFTER_SPLIT => {
                let round = if self.dice.next() & 1 == 0 { DEG_15 } else { -DEG_15 };
                self.whole_side(b, true, -DEG_20, round);
            }
            ENEMY_BAD => {
                self.whole_side(b, true, DEG_10, DEG_10);
                let c = i.commander.map_or(self.target, |c| b[c].middle());
                self.closing = Closing { target: self.target, distance: self.distance, rate: 1.0, add: 0.0 };
                self.closing_end = [c[0], self.target[1], c[2]];
            }
            // The rest keep the pose.
            _ => {}
        }
        None
    }

    fn run(&mut self, b: &mut [Body], i: &Info, rng: &mut Rng) {
        if self.stand_in {
            return;
        }
        match self.state {
            COMMAND | COMMAND_BAD if self.turn != i.turn => self.command(b, i),
            TALK_BOTH => self.both_run(b, i),
            TALK_ONE => self.one_run(b, i),
            TALK_HELP => {
                self.closing.rate *= 0.925;
                self.distance = (1.0 - self.closing.rate) * self.closing.distance;
            }
            ATTACK => self.attack_run(b, i),
            CUT_USER => self.user_run(b, i, rng),
            CUT_FIRST | CUT_SECOND => self.targets_run(b, i, rng),
            ENEMY_BAD => {
                let c = &mut self.closing;
                c.rate *= 0.925;
                let c = *c;
                let eye = self.eye();
                self.target = lerp(self.closing_end, c.target, c.rate);
                self.direction = unit(sub(self.target, eye));
                self.distance = (0.3 * c.rate + 0.7) * c.distance;
            }
            _ => {}
        }
    }

    /// Keep the eye over the ground, by coming nearer (command shots).
    fn floor(&mut self) {
        let y = self.eye()[1];
        if y > FLOOR {
            let d = y - FLOOR;
            let q = (d / self.direction[1]).abs();
            self.distance -= (d * d + q * q).sqrt();
        }
    }

    /// Likewise, by raising the eye (skill shots).
    fn raise(&mut self) {
        let eye = self.eye();
        if eye[1] > FLOOR {
            let t = self.target;
            let n = unit([eye[0] - t[0], 0.0, eye[2] - t[2]]);
            let up = t[1] - FLOOR;
            let r = (self.distance * self.distance + up * up).sqrt();
            self.direction = unit([-n[0] * r, up, -n[2] * r]);
        }
    }

    // ---- Talks: `user` is the talker, `targets` the demon.

    fn both_start(&mut self, b: &mut [Body], i: &Info) {
        show_all(b, false);
        let t = Self::first(b, i);
        (b[i.user].shown, b[t].shown) = (Some(true), Some(true));
        self.angle = if b[i.user].middle()[0] > b[t].middle()[0] { TALK_TURN } else { -TALK_TURN };
    }

    /// Both talkers from the side, near enough to fill the view.
    fn both_run(&mut self, b: &mut [Body], i: &Info) {
        let (p, e) = (&b[i.user], &b[Self::first(b, i)]);
        let low = |f: &Body| add(f.middle(), [0.0, -f.r * 0.5, 0.0]);
        let (a, c) = (low(p), e.middle());
        self.target = lerp(a, c, 0.5);
        // The original turns the other way round, as for the scripts' own views.
        self.direction = rot_y(-self.angle, unit(sub(c, a)));
        let across = (p.sr() + len(sub(a, c)) + e.sr()) * TALK_TURN.sin();
        // (The talker's scale counts for the demon too.)
        let size = across.max(e.height() - e.r * p.scale * 0.5).max(p.height() - p.sr() * 0.5);
        self.distance = size * 0.5 / atan(FOVY * 0.5);
        self.floor();
    }

    /// The demon alone, from straight ahead.
    fn one_start(&mut self, b: &mut [Body], i: &Info) {
        show_all(b, false);
        let t = Self::first(b, i);
        b[t].shown = Some(true);
        self.direction = rot_y(b[t].heading, [0.0, 0.0, -1.0]);
        self.distance = b[t].one_shot * b[t].scale / atan(DEG_20);
        self.target = b[t].point();
    }

    /// Three demons are looked at in places of their own.
    fn one_run(&mut self, b: &mut [Body], i: &Info) {
        let f = &b[Self::first(b, i)];
        match f.id {
            0x3E => self.target = add(f.middle(), [16.092, -50.881, -37.809]),
            0x3D | 0x5B => {
                self.target = f.point();
                self.target[1] = -120.0;
            }
            _ => {}
        }
    }

    /// Both talkers (the two targets) over a helper's head, moving away; the party steps back where that is too near.
    fn help_start(&mut self, b: &mut [Body], i: &Info) {
        show_all(b, true);
        let p = Self::first(b, i);
        let e = (0..b.len()).rev().find(|n| i.targets & 1 << n != 0).unwrap_or(p);
        let m = lerp(b[e].middle(), b[p].middle(), 0.5);
        let half = |f: &Body| f.scale * f.r.max(f.h * 0.5) + len(sub(m, f.middle()));
        let need = half(&b[p]).max(half(&b[e])) / atan(HELP_VIEW);
        let h = &b[i.user];
        let sr = h.sr();
        let mut eye = h.middle();
        eye[1] = -h.height();
        let room = match sr {
            r if r > 150.0 => r,
            r if r > 90.0 => r * 1.5,
            r => r * 2.0,
        };
        self.distance = len(sub(m, eye)) + room / atan(DEG_20);
        if self.distance < need {
            let back = need - self.distance;
            for f in b.iter_mut().filter(|f| f.there && !f.enemy) {
                f.pos[2] -= back;
            }
            eye[2] -= back;
            self.distance = need;
        }
        self.target = m;
        self.direction = unit(sub(m, eye));
        b[i.user].face(m);
        self.closing = Closing { distance: self.distance, rate: 0.5, ..Closing::default() };
    }

    // ---- Command shots.

    fn command(&mut self, b: &mut [Body], i: &Info) {
        self.turn = i.turn;
        pop(b, true, true);
        show_all(b, true);
        self.behind(b, i);
        self.floor();
    }

    /// The view of a boss (`id`) of its own while a command is chosen for the unit at `a`; whether it has one now.
    fn boss_command(&mut self, b: &mut [Body], i: &Info, a: usize, id: u16) -> bool {
        let (c, h) = (b[a].middle(), b[a].height());
        let head = [c[0], -h, c[2]];
        // From beyond the unit, as seen from the boss: so far past it, and no lower than this.
        let past = |target: V, by: f32, lowest: f32| {
            let way = unit(sub(head, target));
            [way[0] * by + c[0], (way[1] * by - h).min(lowest), way[2] * by + c[2]]
        };
        match id {
            0x10D => {
                if side(b, true).count() <= 1 && i.rounds == 0 {
                    return false;
                }
                for f in b.iter_mut().filter(|f| f.there && !f.enemy) {
                    f.pos[2] -= SPLIT_BACK;
                }
                let c = b[a].middle();
                self.target = SPLIT_TARGET;
                self.direction = unit(sub(self.target, [c[0], -b[a].height(), c[2]]));
                self.distance = SPLIT_DISTANCE;
            }
            0x114 => {
                let at = sphere(b, true).1;
                self.target = [at[0], 10.0, at[2]];
                let way = sub(self.target, head);
                (self.direction, self.distance) = (unit(way), len(way) + 500.0);
            }
            _ => {
                let Some(boss) = b.get(FIRST_ENEMY) else { return false };
                let (m, tall) = (boss.middle(), boss.scale * boss.h);
                let (lift, by, lowest) = match (id, b[a].id) {
                    (0x11F, _) => (0.35, 550.0, -10.0),
                    // (Two large demons.)
                    (_, 0x32 | 0x4A) => (0.18, 560.0, -1.5),
                    _ => (0.0, 550.0, -1.5),
                };
                self.target = [m[0], m[1] + tall * lift, m[2]];
                let way = sub(self.target, past(self.target, by, lowest));
                (self.direction, self.distance) = (unit(way), len(way));
            }
        }
        let at = self.target;
        b[a].face(at);
        true
    }

    /// Behind the unit whose command is chosen, looking at the enemies.
    fn behind(&mut self, b: &mut [Body], i: &Info) {
        let Some(a) = i.commander.filter(|&a| b[a].there && !b[a].enemy) else { return };
        let boss = b.iter().position(|f| f.there && f.enemy);
        if i.formation == 10
            && let Some(boss) = boss.filter(|&n| matches!(b[n].id, 0x108 | 0x125))
        {
            (self.target, self.direction, self.distance) = before(b, a, boss);
            let at = self.target;
            b[a].face(at);
            return;
        }
        let own = side(b, true).map(|f| f.id).find(|id| matches!(id, 0x109 | 0x10D | 0x114 | 0x11F | 0x129));
        if !matches!(i.formation, 9 | 10 | 13)
            && let Some(id) = own
            && self.boss_command(b, i, a, id)
        {
            return;
        }
        let own = i.formation == 9 && boss.is_some_and(|n| b[n].id == 0x123);
        if own || i.formation == 13 {
            return self.stand_in(b, "this boss's command view");
        }
        let Some(low) = heights(side(b, true)) else { return };
        let n = side(b, true).count() as f32;
        let g = side(b, true).fold([0.0; 3], |s, f| add(s, f.middle())).map(|v| v / n);
        let width = side(b, true).map(|f| len(sub(f.middle(), g)) + f.sr()).fold(0.0, f32::max) + 50.0;
        let p = [g[0], look_height(low), g[2]];
        let (c, sr) = (b[a].middle(), b[a].sr());
        let mut from = [c[0], -b[a].height(), c[2] + 100.0];
        let mut players = |z: &dyn Fn(usize, &Body) -> f32| {
            for (n, f) in b.iter_mut().enumerate().filter(|(_, f)| f.there && !f.enemy) {
                f.pos[2] += z(n, f);
            }
        };
        players(&|_, _| 100.0);
        self.distance = 0.9 * room(sr) + len(sub(p, from));
        let width = if low.0 < 150.0 && low.2 > 150.0 && width < 550.0 { 550.0 } else { width };
        let need = width / atan(DEG_28);
        if need > self.distance {
            let short = need - self.distance;
            players(&|_, _| -short);
            from[2] -= short;
            self.distance = need;
        }
        let side_step = atan2(sr, self.distance) * 0.5;
        self.direction = rot_y(if c[0] > 0.0 { side_step } else { -side_step }, unit(sub(p, from)));
        self.target = p;
        players(&|n, f| if n == a { 0.0 } else { -0.25 * f.sr() });
        b[a].face(p);
        if i.formation != 4 {
            let at = b[a].pos;
            for f in b.iter_mut().filter(|f| f.there && f.enemy) {
                f.face_within(at, DEG_20);
            }
        }
    }

    fn choosing(&mut self, b: &mut [Body], i: &Info) {
        let aimed = |f: &Body, n: usize, enemy| i.targets & 1 << n != 0 && f.enemy == enemy;
        let on = |enemy| b.iter().enumerate().any(|(n, f)| aimed(f, n, enemy));
        if i.calling {
            return self.room_for_one(b, false);
        }
        match (on(false), on(true)) {
            (true, true) => self.everyone(b),
            (false, true) | (false, false) => {
                pop(b, true, true);
                show_all(b, true);
                self.behind(b, i);
                self.floor();
            }
            (true, false) => {
                pop(b, true, true);
                show_all(b, true);
                let (s, v) = sphere(b, false);
                self.target = [0.0, v[1], v[2]];
                self.distance = s.max(250.0) / atan(DEG_28);
                self.direction = rot_x(-DEG_15, side_facing(false));
            }
        }
    }

    /// As a target of the own side is chosen, with room for one more.
    fn room_for_one(&mut self, b: &mut [Body], enemy: bool) {
        pop(b, true, true);
        show_all(b, true);
        let (s, v) = sphere(b, enemy);
        let more = if side(b, enemy).count() < 4 { 100.0 } else { 0.0 };
        self.target = [more, v[1], v[2]];
        self.distance = (s.max(250.0) + more) / atan(DEG_28);
        self.direction = rot_x(-DEG_15, side_facing(enemy));
    }

    /// Both sides at once.
    fn everyone(&mut self, b: &mut [Body]) {
        show_all(b, true);
        pop(b, true, true);
        let (low, _, high) = heights(side(b, true)).unwrap_or_default();
        let r = side(b, false).map(Body::sr).fold(0.0, f32::max);
        let own = side(b, false).map(Body::height).fold(0.0, f32::max);
        if own >= 300.0 && high < 450.0 {
            for f in b.iter_mut().filter(|f| f.there && !f.enemy) {
                f.pos[2] -= 250.0;
            }
        }
        let ((s, vp), (_, ve)) = (sphere(b, false), sphere(b, true));
        let (near, far) = ([vp[0], 0.0, vp[2] - r], [vp[0], -low * 0.5, ve[2]]);
        let share = match (high < 450.0, low > 150.0, high <= 800.0) {
            (true, false, _) => 0.6635,
            (true, true, _) | (false, _, true) => 0.65,
            (false, _, false) => 0.715,
        };
        let way = sub(far, near);
        let d = unit(way);
        self.direction = lerp([0.0, d[2], -d[1]], d, share);
        self.target = lerp(far, near, 0.5);
        self.distance = ((len(way) - r) * 0.5 + s.max(480.0)) / atan(DEG_31);
        self.raise();
    }

    // ---- Attacks.

    fn first(b: &[Body], i: &Info) -> usize {
        (0..b.len()).find(|n| i.targets & 1 << n != 0).unwrap_or(i.user)
    }

    fn attack_start(&mut self, b: &mut [Body], i: &Info) {
        let t = Self::first(b, i);
        let across = b[i.user].enemy != b[t].enemy;
        if own_skill(&b[i.user], i.skill) {
            return self.stand_in(b, "a boss's own shot");
        }
        pop(b, true, false);
        if i.targets.count_ones() != 1 {
            return;
        }
        self.near = 0;
        if b[i.user].enemy && across {
            // Two choices that come to nothing.
            let _ = (self.dice.next(), self.dice.next());
            if 2.0 * sphere(b, true).0 < 1500.0 {
                self.over_the_target(b, i.user, t);
            } else {
                self.over(b, i, t, i.user, DEG_20);
            }
            self.near = NEAR_TICKS;
        }
        if across && b[t].turns() {
            let c = b[i.user].middle();
            b[t].face(c);
        }
    }

    fn attack_run(&mut self, b: &mut [Body], i: &Info) {
        let t = Self::first(b, i);
        if self.frame == 0 {
            self.reach = b[i.user].scale * b[i.user].reach;
        }
        if i.targets.count_ones() != 1 {
            self.over_the_user(b, i);
        } else if !b[i.user].enemy || b[t].enemy {
            self.follow(b, i.user, t, false);
        } else {
            let was = self.near;
            self.near = was.saturating_sub(1);
            if was == 1 {
                let enemy = b[t].enemy;
                for f in b.iter_mut().filter(|f| f.there && f.enemy == enemy) {
                    f.pos = f.home;
                }
                self.frame = 0;
                if self.reach >= LONG_REACH {
                    self.over(b, i, t, i.user, DEG_20);
                } else {
                    self.follow(b, i.user, t, true);
                }
            } else if was == 0 && self.reach < LONG_REACH {
                self.follow(b, i.user, t, true);
            }
        }
        self.raise();
    }

    /// Over the target's shoulder at the side of the user.
    fn over_the_target(&mut self, b: &mut [Body], user: usize, t: usize) {
        show_all(b, true);
        pop(b, false, true);
        let enemy = b[user].enemy;
        let (s, v) = sphere(b, enemy);
        let y = heights(side(b, enemy)).map_or(v[1], |(low, c, _)| (c[1] - low * 0.5) * 0.5);
        let c = b[t].middle();
        let from = [c[0], -b[t].height(), c[2]];
        let l = len(sub([v[0], y, v[2]], from));
        let room = room(b[t].sr());
        let k = atan(DEG_27);
        let mut x = v[0];
        if s / k > l + room {
            let j = s - k * (l + room);
            x += if v[0] > b[user].middle()[0] { -j } else { j };
        }
        self.target = [x, y, v[2]];
        let way = sub(self.target, from);
        self.direction = unit(way);
        self.distance = len(way) + 1.05 * room;
    }

    /// Over the user's shoulder at the targets' side.
    fn over_the_user(&mut self, b: &mut [Body], i: &Info) {
        let (u, t) = (i.user, Self::first(b, i));
        let theirs = b[t].enemy;
        show_side(b, theirs);
        only(b, u, |n| n == u);
        let aimed = b.iter().enumerate().filter(|(n, f)| i.targets & 1 << n != 0 && f.there).map(|p| p.1);
        let Some(low) = heights(aimed) else { return };
        let (s, v) = sphere(b, theirs);
        let p = [v[0], look_height(low), v[2]];
        let (c, sr) = (b[u].middle(), b[u].sr());
        let mut from = [c[0], -b[u].height(), c[2]];
        self.target = p;
        self.distance = len(sub(p, from)) + room(sr);
        let s = if low.0 < 150.0 && low.2 > 150.0 && s < 550.0 { 550.0 } else { s };
        let need = s / atan(DEG_27);
        if need > self.distance {
            let short = need - self.distance;
            let back = if b[u].enemy { short } else { -short };
            let mine = b[u].enemy;
            for f in b.iter_mut().filter(|f| f.there && f.enemy == mine) {
                f.pos[2] += back;
            }
            from[2] += back;
            self.distance = need;
        }
        if self.frame == 0 {
            let a = atan(1.5 * sr / self.distance);
            self.angle = if c[0] >= sr { a } else { -a };
        }
        self.direction = rot_y(self.angle, unit(sub(p, from)));
        self.targets_look(b, i, p);
    }

    /// The user looks at `p`, and its targets toward the user.
    fn targets_look(&self, b: &mut [Body], i: &Info, p: V) {
        if b[i.user].turns() {
            b[i.user].face(p);
        }
        let at = b[i.user].pos;
        for (n, f) in b.iter_mut().enumerate() {
            if f.there && n != i.user && i.targets & 1 << n != 0 && f.turns() {
                f.face_within(at, DEG_30);
            }
        }
    }

    /// From the side, with both units: the user before its target, or (`back`) the target before the user.
    fn follow(&mut self, b: &mut [Body], u: usize, t: usize, back: bool) {
        if back {
            show_all(b, true);
            only(b, t, |n| n == t);
        } else if b[u].enemy == b[t].enemy {
            show_all(b, false);
            (b[u].shown, b[t].shown) = (Some(true), Some(true));
        } else {
            show_all(b, true);
            only(b, u, |n| n == u);
        }
        let (n, f) = if back { (&b[t], &b[u]) } else { (&b[u], &b[t]) };
        let raised = |x: &Body| {
            let c = x.middle();
            [c[0], c[1] - x.sr() * 0.5, c[2]]
        };
        let near = raised(n);
        let far = if back { raised(f) } else { f.middle() };
        self.target = lerp(far, near, 0.5);
        if self.frame == 0 {
            let right = if back { n.pos[0] > f.pos[0] } else { n.middle()[0] > f.middle()[0] };
            self.angle = if right { DEG_30 } else { -DEG_30 };
        }
        let way = sub(far, near);
        self.direction = rot_y(self.angle, unit(way));
        let wide = 1.15 * self.angle.abs().sin() * (n.sr() + len(way) + f.sr());
        // (The far unit's radius goes with the near one's scale.)
        let tall = (n.height() - n.sr() * 0.5).max(f.height() - f.r * n.scale * 0.5);
        self.distance = wide.max(tall) * 0.5 / atan(FOVY * 0.5);
    }

    // ---- Skills.

    fn skill_info(&mut self, b: &[Body], i: &Info, rng: &mut Rng) {
        let Some(&[user, targets, up, round, height, width]) = SKILL_SHOTS.get(i.skill) else { return };
        let (u, t) = (&b[i.user], &b[Self::first(b, i)]);
        let s = &mut self.info;
        let d = &mut self.dice;
        s.table = user;
        s.user = match user {
            0 | 6 | 9 => 0,
            5 | 7 => {
                if u.enemy {
                    10
                } else {
                    2
                }
            }
            n => n,
        };
        s.targets = match (targets, u.enemy) {
            (0, _) => 2 - u8::from(d.coin()),
            (8, false) | (12, _) => 1,
            (8, true) => 7,
            (9 | 11, false) => 15,
            (9 | 11, true) => 16,
            (10, _) => 5,
            (n, _) => n,
        };
        if i.poisoned || i.returned {
            if u.enemy == t.enemy {
                s.targets = 20;
            } else if s.targets == 2 {
                s.targets = 1;
            }
        }
        let low = |d: &mut Dice, n: u32| (d.next() % n) as usize;
        s.up = match up {
            0 => UPS[low(d, 7) + 1],
            1..=7 => UPS[usize::from(up)],
            9 => UPS[low(d, 3) + 1],
            10 => UPS[low(d, 3) + 5],
            11 => {
                let (a, b) = (low(d, 2), d.coin());
                UPS[a + if b { 6 } else { 2 }]
            }
            12 => UPS[if d.coin() { 7 } else { 3 }],
            13 => UPS[if d.coin() { 7 } else { 1 }],
            14 => UPS[if d.coin() { 5 } else { 1 }],
            15 => UPS[if d.coin() { 2 } else { 1 }],
            16 if d.coin() => UPS[low(d, 3) + 1],
            16 => UPS[6],
            17 => UPS[if d.coin() { 3 } else { 2 }],
            _ => s.up,
        };
        s.round = match round {
            0 => ROUNDS[low(d, 7) + 1],
            1..=7 => ROUNDS[usize::from(round)],
            9 => ROUNDS[rng.below(3) as usize + 1],
            10 => ROUNDS[rng.below(3) as usize + 5],
            11 => {
                let a = low(d, 2);
                ROUNDS[[a + 2, a + 6, 4][rng.below(3) as usize]]
            }
            12 => ROUNDS[[3, 7, 4][rng.below(3) as usize]],
            13 => {
                let (a, b) = (low(d, 2), d.coin());
                ROUNDS[a + if b { 2 } else { 6 }]
            }
            _ => s.round,
        };
        let (size, v) = sphere(b, t.enemy);
        if size >= 700.0 {
            s.up = s.up.max(-DEG_15);
            if s.round.abs() > DEG_15 {
                s.round = ROUNDS[[3, 7, 4][rng.below(3) as usize]];
            }
        }
        s.height = LEAST_HEIGHTS[usize::from(height).min(3)];
        s.width = LEAST_WIDTHS[usize::from(width).min(6)];
        if s.height <= 0.0 && s.up >= DEG_10 && (size > 250.0 || v[1] > -200.0) {
            s.up = 0.0;
        }
        if s.up <= -DEG_15 && if t.enemy { s.round <= -DEG_30 } else { s.round >= DEG_30 } {
            s.round = -s.round;
        }
    }

    fn user_start(&mut self, b: &mut [Body], i: &Info, rng: &mut Rng) {
        pop(b, true, true);
        self.hero_frame = 0;
        if own_start(&b[i.user], i.skill) || guest_shots(&b[i.user], i.skill) {
            return self.stand_in(b, "a boss's own shot");
        }
        if self.hero_run(b, i, rng) {
            return;
        }
        if self.is_heros(b, i) && self.info.table == 6 {
            return self.circle_start(b, i.user);
        }
        let t = Self::first(b, i);
        match self.info.user {
            0 if !b[i.user].enemy => self.caster(b, i, t),
            0 => {
                let up = if self.dice.coin() { 1.0 } else { -1.0 };
                self.casting_side(b, i.user, up);
                self.closing = Closing { target: self.target, distance: self.distance, rate: 1.0, add: 0.0 };
                self.target = lerp(b[i.user].point(), self.target, 0.5);
            }
            2 | 10 => self.attack_start(b, i),
            3 => self.over(b, i, t, i.user, DEG_20),
            4 => self.targets_side(b, i),
            8 => {
                let enemy = b[i.user].enemy;
                self.room_for_one(b, enemy);
            }
            _ => {}
        }
    }

    fn user_run(&mut self, b: &mut [Body], i: &Info, rng: &mut Rng) {
        if self.hero_run(b, i, rng) {
            return;
        }
        if self.is_heros(b, i) && self.info.table == 6 {
            self.circle(b, i.user, 0.45);
            if self.frame < HERO_CIRCLE.0 {
                self.direction = rot_y(HERO_CIRCLE.1, self.direction);
            }
            return;
        }
        match self.info.user {
            0 if !b[i.user].enemy => self.target = b[i.user].point(),
            0 => {
                self.closing.rate *= 0.88;
                self.close_in(&b[i.user], 1.25);
            }
            2 => self.attack_run(b, i),
            _ => {}
        }
        self.raise();
    }

    /// One tick of closing in on `f`.
    fn close_in(&mut self, f: &Body, wider: f32) {
        let c = self.closing;
        let eye = self.eye();
        self.target = lerp(f.point(), c.target, c.rate);
        if c.rate > 0.001 {
            self.direction = unit(sub(self.target, eye));
        }
        let near = wider * f.one_shot * f.scale / atan(DEG_20);
        self.distance = ((c.distance - near) * c.rate + near).max(near);
    }

    /// The caster alone, the camera circling it.
    fn caster(&mut self, b: &mut [Body], i: &Info, t: usize) {
        show_all(b, false);
        let u = i.user;
        b[u].shown = Some(true);
        self.distance = b[u].scale * b[u].one_shot / atan(DEG_20);
        let mut round = if i.targets.count_ones() == 1 && b[t].enemy != b[u].enemy {
            let (a, c) = (b[t].middle(), b[u].middle());
            atan2(a[0] - c[0], a[2] - c[2])
        } else {
            -b[u].heading
        };
        let up = [DEG_15, -DEG_15, 0.087_266_5, -0.087_266_5][(self.dice.next() & 3) as usize];
        let (turn, from) = [
            (std::f32::consts::FRAC_PI_3, 0.0),
            (-std::f32::consts::FRAC_PI_3, 0.0),
            (-DEG_15, DEG_20),
            (DEG_15, -DEG_20),
        ][(self.dice.next() & 3) as usize];
        self.orbit = (60, turn / 60.0);
        round += from;
        self.direction = rot_y(round, rot_x(up, [0.0, 0.0, -1.0]));
        self.target = b[u].point();
    }

    fn targets_start(&mut self, b: &mut [Body], i: &Info, rng: &mut Rng) {
        self.skill_info(b, i, rng);
        let u = i.user;
        if i.targets == 0 {
            if self.info.targets == 19 {
                return self.front(b, u, false);
            }
            show_all(b, true);
            pop(b, true, true);
            (self.target, self.direction, self.distance) = (ALL_TARGET, ALL_DIRECTION, 1.0);
            return;
        }
        let t = Self::first(b, i);
        let across = b[u].enemy != b[t].enemy;
        if b[u].id == FORNEUS && self.forneus(b, i) || CROWD.contains(&b[u].id) && self.crowd(b, i, t) {
            return;
        }
        let own = b[u].id != FORNEUS && own_skill(&b[u], i.skill);
        let own = own || across && own_across(&b[u], &b[t], self.info.targets.into());
        if own || guest_shots(&b[u], i.skill) {
            return self.stand_in(b, "a boss's own shot");
        }
        if across && self.with_a_boss(b, i, t) {
            return;
        }
        if self.is_heros(b, i) && HERO_SKILLS.iter().any(|h| h.0 == i.skill) {
            return;
        }
        self.reach = b[u].scale * b[u].reach;
        let long = self.reach >= LONG_REACH;
        let one = i.targets.count_ones() == 1;
        match (self.info.targets, across, one) {
            (18, ..) => self.everyone(b),
            (19, ..) => self.front(b, u, false),
            (1, true, true) => self.over(b, i, u, t, DEG_27),
            (1, true, false) => self.over_the_user(b, i),
            (2 | 13, true, true) | (13, false, _) => self.front(b, t, true),
            (2, true, false) | (20, false, _) => self.targets_side(b, i),
            (5, true, _) => self.high(b, i, t, false),
            (6, true, _) => self.high(b, i, t, true),
            (7, true, true) => self.over(b, i, t, u, DEG_20),
            (14, true, true) => {
                self.over(b, i, u, t, DEG_27);
                self.closing =
                    Closing { target: self.target, distance: self.distance, rate: 1.0, add: -0.01 };
            }
            (15, true, true) if long => self.follow(b, u, t, false),
            (15, true, true) => self.near_shot(b, u, t, false),
            (16, true, true) => {
                let enemy = b[t].enemy;
                for f in b.iter_mut().filter(|f| f.there && f.enemy == enemy) {
                    f.pos = f.home;
                }
                if long {
                    self.over(b, i, t, u, DEG_20);
                } else {
                    self.near_shot(b, u, t, true);
                }
            }
            (17, false, _) => self.all_from_behind(b),
            (_, true, _) => {}
            (_, false, _) => {
                if !one || b[t].enemy && side(b, true).count() > 1 {
                    self.targets_side(b, i);
                } else {
                    self.front(b, t, true);
                }
            }
        }
    }

    fn targets_run(&mut self, b: &mut [Body], i: &Info, rng: &mut Rng) {
        if self.crowd_run(b, i) || self.hero_run(b, i, rng) {
            return;
        }
        match self.info.targets {
            4 => self.attack_run(b, i),
            14 if i.targets != 0 => {
                let t = Self::first(b, i);
                let c = &mut self.closing;
                c.rate += c.add;
                c.add *= if c.rate > 0.215 { 1.1 } else { 0.725 };
                c.rate = c.rate.max(0.0);
                let wider = if matches!(b[t].id, 0x82 | 0x11F) { 1.25 } else { 1.0 };
                self.close_in(&b[t], wider);
            }
            _ => {}
        }
        self.raise();
    }

    /// Over unit `n`'s shoulder at unit `f`.
    fn over(&mut self, b: &mut [Body], i: &Info, n: usize, f: usize, slope: f32) {
        let reverse = f == i.user;
        if reverse {
            show_all(b, true);
            only(b, n, |k| i.targets & 1 << k != 0);
        } else {
            let enemy = b[f].enemy;
            show_side(b, enemy);
            only(b, n, |k| k == n);
        }
        let p = b[n].sr().min(100.0);
        let c = b[n].middle();
        let near = [c[0], c[1] - b[n].scale * b[n].h * 0.25, c[2]];
        let far = b[f].middle();
        let m = lerp(far, near, 0.5);
        let a = atan(1.7 * p / len(sub(m, near)));
        let a = if far[0] > c[0] { -a } else { a };
        let eye = add(m, rot_y(a, sub(near, m)));
        self.target = add(m, rot_y(a, sub(far, m)));
        let way = sub(self.target, eye);
        self.direction = unit(way);
        self.distance = len(way) + 2.5 * p / atan(slope);
        let (user, t) = if reverse { (f, n) } else { (n, f) };
        let (user_at, target_at) = if reverse { (eye, self.target) } else { (b[t].middle(), eye) };
        if !reverse && b[user].turns() {
            b[user].face(user_at);
        }
        if b[t].turns() {
            b[t].face_within(target_at, DEG_30);
        }
        if reverse && b[user].turns() {
            b[user].face(user_at);
        }
    }

    /// Where a front view stands: `u` is the way the side faces.
    fn stand_before(&mut self, u: V, size: f32, factor: f32, up_and_round: (f32, f32), ground: bool) {
        let (up, round) = up_and_round;
        let s = self.info;
        if s.height != 0.0 {
            self.target[1] = -s.height * 0.5;
        }
        let r = size.max(s.height * 0.5).max(s.width * 0.5);
        let (x, y) = if u[2] > 0.0 { (-up, -round) } else { (up, round) };
        self.direction = rot_y(y, rot_x(x, u)).map(|v| -v);
        self.distance = r / atan(FOVY * factor * 0.5);
        if ground && self.eye()[1] > 0.0 {
            self.on_the_ground(u, round);
        }
    }

    /// The eye on the ground instead of below it.
    fn on_the_ground(&mut self, u: V, round: f32) {
        let t = self.target;
        let r = (t[1] * t[1] + (1.15 * self.distance).powi(2)).sqrt();
        let eye = add([t[0], 0.0, t[2]], rot_y(round, u).map(|v| v * r));
        let way = sub(t, eye);
        self.direction = unit(way);
        self.distance = 0.85 * len(way);
    }

    /// One unit from the front, with its side (a target) or alone.
    fn front(&mut self, b: &mut [Body], f: usize, target: bool) {
        show_all(b, false);
        if target {
            let enemy = b[f].enemy;
            show_side(b, enemy);
        } else {
            b[f].shown = Some(true);
        }
        self.target = b[f].middle();
        let (up, round) = (self.info.up, self.info.round);
        self.stand_before(b[f].facing(), b[f].radius(), 1.35, (up, round), target);
    }

    /// The targets' whole side from the front.
    /// The shots with a tall boss and the other side. Whether one was taken.
    fn with_a_boss(&mut self, b: &mut [Body], i: &Info, t: usize) -> bool {
        let (u, one) = (i.user, i.targets.count_ones() < 2);
        let kind = i32::from(self.info.targets);
        if (b[u].id, kind) == (0x114, 10) || (b[u].id, kind, one) == (0x116, 1, false) {
            self.over_the_user(b, i);
            return true;
        }
        if tall_boss(&b[u]) {
            match kind {
                0 if !i.returned && !i.poisoned && self.dice.coin() => {
                    if one {
                        self.front(b, t, true);
                    } else {
                        self.targets_side(b, i);
                    }
                }
                0 | 1 if one => self.past_the_target(b, u, t),
                0 | 1 => self.over_the_user(b, i),
                9 | 11 => self.past_the_target(b, u, t),
                10 => self.over_a_side(b, u, t),
                _ => return false,
            }
            return true;
        }
        let struck = tall_boss(&b[t]) && matches!(kind, 9 | 11);
        if struck {
            self.follow(b, u, t, false);
        }
        struck
    }

    /// Past the head of its target up at a tall boss.
    fn past_the_target(&mut self, b: &mut [Body], u: usize, t: usize) {
        show_all(b, true);
        let (boss, head, r) = (b[u].middle(), b[t].middle(), b[t].sr());
        let aside = if head[0] > boss[0] { -r } else { r };
        let way = sub(boss, [head[0] + aside, -b[t].height(), head[2]]);
        self.target = boss;
        self.direction = unit(way);
        self.distance = len(way) + r / atan(DEG_20) + 650.0;
        if !rooted(b[t].id) {
            b[t].face(boss);
        }
        self.raise();
    }

    /// Down on the side a tall boss strikes, from over its head.
    fn over_a_side(&mut self, b: &mut [Body], u: usize, t: usize) {
        show_all(b, true);
        let (size, side) = sphere(b, b[t].enemy);
        let c = b[u].middle();
        let (top, ground) = ([c[0], -b[u].height(), c[2]], [side[0], 0.0, side[2]]);
        let way = sub(top, ground);
        let d = unit(way);
        self.direction = lerp(d, [0.0, d[2], -d[1]], 0.35);
        self.target = lerp(top, ground, 0.7);
        let k = atan(0.495_673_48);
        self.distance = len(way) * 0.5 / k + (size / k).max(1100.0);
        self.raise();
    }

    /// The shots of the crowd of spirits for its own skills. Whether one was taken.
    fn crowd(&mut self, b: &mut [Body], i: &Info, t: usize) -> bool {
        match i.skill {
            CROWD_LEAPS => {}
            CROWD_STRIKES => {
                show_all(b, true);
                self.over(b, i, t, i.user, DEG_20);
            }
            CROWD_JOINS if !i.returned => {
                show_all(b, false);
                show_side(b, b[t].enemy);
                b[i.user].shown = Some(true);
                self.flight = Some(Flight::along(b, i));
            }
            _ => return false,
        }
        true
    }

    /// Those of them that move. Whether one is on.
    fn crowd_run(&mut self, b: &mut [Body], i: &Info) -> bool {
        if !CROWD.contains(&b[i.user].id) {
            return false;
        }
        let eye = match i.skill {
            CROWD_LEAPS if self.frame > LEAP_TICKS => {
                self.all_from_behind(b);
                return true;
            }
            CROWD_LEAPS => {
                let c = b[i.user].middle();
                self.target = [c[0], c[1] * 0.5, c[2]];
                LEAP_EYE
            }
            CROWD_JOINS => {
                let Some(f) = &mut self.flight else { return false };
                let (eye, target) = f.tick();
                self.target = target;
                eye
            }
            _ => return i.skill == CROWD_STRIKES,
        };
        let way = sub(self.target, eye);
        (self.direction, self.distance) = (unit(way), len(way));
        if i.skill == CROWD_LEAPS {
            self.direction = rot_y(self.frame as f32 * LEAP_TURN, self.direction);
        }
        true
    }

    /// The first big demon's own shot, unless it is poisoned or its skill came back. Whether it was taken.
    fn forneus(&mut self, b: &mut [Body], i: &Info) -> bool {
        if !FORNEUS_SKILLS.contains(&i.skill) || i.poisoned || i.returned {
            return false;
        }
        if !self.dice.coin() {
            show_all(b, true);
            let (target, direction) = FORNEUS_VIEWS[(self.dice.next() & 3) as usize];
            (self.target, self.direction, self.distance) = (target, direction, 1.0);
        } else {
            let round = if self.dice.coin() { DEG_30 } else { -DEG_30 };
            let own = SkillShot { up: -DEG_15, round, width: 500.0, height: 0.0, ..SkillShot::default() };
            let kept = std::mem::replace(&mut self.info, own);
            self.targets_side(b, i);
            self.info = kept;
        }
        let struck: Vec<V> = side(b, b[Self::first(b, i)].enemy).map(Body::middle).collect();
        let middle = struck.iter().fold([0.0; 3], |a, &c| add(a, c)).map(|v| v / struck.len().max(1) as f32);
        b[i.user].face(middle);
        true
    }

    fn targets_side(&mut self, b: &mut [Body], i: &Info) {
        let enemy = b[Self::first(b, i)].enemy;
        show_all(b, false);
        show_side(b, enemy);
        let (s, v) = sphere(b, enemy);
        self.target = v;
        let factor = if i.targets.count_ones() > 1 { 1.35 } else { 1.2 };
        let (up, round) = (self.info.up, self.info.round);
        self.stand_before(side_facing(enemy), s, factor, (up, round), true);
    }

    /// A side in place, from the front, for no skill.
    fn whole_side(&mut self, b: &mut [Body], enemy: bool, up: f32, round: f32) {
        self.side_from(b, enemy, (up, round), 700.0);
    }

    fn side_from(&mut self, b: &mut [Body], enemy: bool, (up, round): (f32, f32), width: f32) {
        show_all(b, false);
        show_side(b, enemy);
        pop(b, true, true);
        let (s, v) = sphere(b, enemy);
        self.target = v;
        let kept = std::mem::replace(&mut self.info, SkillShot { width, ..SkillShot::default() });
        let factor = if side(b, enemy).count() > 1 { 1.35 } else { 1.2 };
        self.stand_before(side_facing(enemy), s, factor, (up, round), true);
        self.info = kept;
    }

    /// The side of an enemy that casts.
    fn casting_side(&mut self, b: &mut [Body], user: usize, up: f32) {
        let enemy = b[user].enemy;
        show_all(b, false);
        show_side(b, enemy);
        let (s, v) = sphere(b, enemy);
        self.target = v;
        let u = side_facing(enemy);
        let kept = std::mem::replace(&mut self.info, SkillShot { width: 600.0, ..SkillShot::default() });
        if up > 0.0 {
            self.stand_before(u, s, 1.35, (0.0, 0.0), false);
            self.on_the_ground(u, 0.0);
        } else {
            self.stand_before(u, s, 1.35, (0.056_723_2, 0.0), false);
        }
        self.info = kept;
    }

    /// From high over the field (or over the user's shoulder where that does not suit).
    fn high(&mut self, b: &mut [Body], i: &Info, t: usize, second: bool) {
        let u = i.user;
        let enemy = b[t].enemy;
        let (s, v) = sphere(b, enemy);
        let tall = side(b, enemy).map(Body::height).fold(0.0, f32::max);
        let suits = 2.0 * s <= 1400.0 && (second || b[u].height() > 150.0) && tall <= 500.0;
        let draws = !second || !b[u].enemy;
        if !suits || draws && self.dice.next() % 5 == 1 {
            return self.over_the_user(b, i);
        }
        show_all(b, true);
        only(b, u, |n| n == u);
        let views = match (second, b[u].enemy) {
            (false, true) => TOP_ENEMY,
            (false, false) => TOP_PLAYER,
            (true, true) => TOP2_ENEMY,
            (true, false) => TOP2_PLAYER,
        };
        (self.target, self.direction) = views[usize::from(b[u].home[0] > 0.0)];
        self.distance = 1.0;
        self.targets_look(b, i, v);
    }

    /// Both units from close by.
    fn near_shot(&mut self, b: &mut [Body], u: usize, t: usize, reverse: bool) {
        show_all(b, true);
        only(b, if reverse { t } else { u }, |n| n == if reverse { t } else { u });
        let (cu, ct) = (b[u].middle(), b[t].middle());
        self.distance = (b[t].sr() + b[u].sr() + len(sub(ct, cu))) * 0.5 / atan(DEG_24);
        let (d, right) = if reverse {
            self.target = lerp(cu, ct, 0.65);
            let y = if b[u].height() - b[t].height() >= 250.0 { cu[1] } else { ct[1] };
            (unit([cu[0] - ct[0], y - ct[1], cu[2] - ct[2]]), b[u].home[0] > b[t].home[0])
        } else {
            self.target = lerp(ct, cu, 0.4);
            (unit([ct[0] - cu[0], 0.0, ct[2] - cu[2]]), b[t].home[0] > b[u].home[0])
        };
        let (round, up) = (if right { -DEG_40 } else { DEG_40 }, if d[2] > 0.0 { -DEG_30 } else { DEG_30 });
        self.direction = rot_y(round, rot_x(up, d));
        if b[t].turns() {
            b[t].face(cu);
        }
    }

    fn all_from_behind(&mut self, b: &mut [Body]) {
        show_all(b, true);
        let tall = |enemy| side(b, enemy).map(Body::height).fold(0.0, f32::max);
        self.target = [0.0, -tall(true) * 0.25, 400.0];
        let way = sub(self.target, [0.0, -tall(false), -400.0]);
        self.direction = unit(way);
        self.distance = len(way) + sphere(b, false).0.max(250.0) / atan(DEG_30);
    }

    // ---- The hero.

    fn is_heros(&self, b: &[Body], i: &Info) -> bool {
        i.players_turn && !b[i.user].enemy && b[i.user].id == 0
    }

    fn circle_start(&mut self, b: &mut [Body], u: usize) {
        show_all(b, false);
        b[u].shown = Some(true);
        self.distance = b[u].radius() / atan(DEG_45);
        self.direction = rot_y(b[u].heading, [0.0, 0.0, -1.0]);
    }

    fn circle(&mut self, b: &[Body], u: usize, low: f32) {
        let c = b[u].middle();
        self.target = [c[0], c[1] - b[u].scale * b[u].h * 0.5 * low, c[2]];
        self.raise();
    }

    /// The hero's own shots for some skills. Whether this tick's pose is settled.
    fn hero_run(&mut self, b: &mut [Body], i: &Info, rng: &mut Rng) -> bool {
        if !self.is_heros(b, i) {
            return false;
        }
        let u = i.user;
        let t = Self::first(b, i);
        if i.returned && self.state != CUT_USER {
            if self.frame == 0 {
                (self.info.targets, self.info.user) = (1, self.info.user);
                self.over_the_user(b, i);
                self.raise();
                if i.targets.count_ones() == 1 && b[u].turns() {
                    let c = b[t].middle();
                    b[u].face(c);
                }
            }
            return true;
        }
        let Some(&(skill, until, low, turn, last)) = HERO_SKILLS.iter().find(|h| h.0 == i.skill) else {
            return false;
        };
        let n = self.hero_frame;
        self.hero_frame += 1;
        if n < until {
            if n == 0 {
                self.circle_start(b, u);
            }
            self.circle(b, u, low);
            self.direction = rot_y(turn, self.direction);
        } else if n == last && self.state != CUT_USER {
            self.hero_last(b, i, skill, t, rng);
        }
        true
    }

    /// The last shot of the hero's own ones.
    fn hero_last(&mut self, b: &mut [Body], i: &Info, skill: usize, t: usize, rng: &mut Rng) {
        let u = i.user;
        let enemy = b[t].enemy;
        let fixed = |b: &[Body]| {
            !side(b, true)
                .any(|f| matches!(f.id, 0x102 | 0x103 | 0x108 | 0x116 | 0x123..=0x125 | 0x156..=0x158))
        };
        let from = |s: &mut Self, b: &mut [Body], (eye, way): (V, V)| {
            show_all(b, true);
            only(b, u, |n| n == u);
            (s.target, s.direction, s.distance) = (add(eye, way), way, 1.0);
        };
        match skill {
            160 => {
                show_all(b, true);
                let (cu, ct) = (b[u].middle(), b[t].middle());
                let near = [cu[0], cu[1] - b[u].sr() * 0.5, cu[2]];
                let far = [ct[0], ct[1] + b[t].sr() * 0.5, ct[2]];
                let a: f32 = if b[u].pos[0] > b[t].pos[0] { 25.0 } else { -25.0 };
                let a = a * 0.017_453_3;
                self.target = lerp(far, near, 0.5);
                let way = sub(far, near);
                self.direction = rot_y(a, unit(way));
                let wide = 1.15 * a.abs().sin() * (b[u].sr() + len(way) + b[t].sr());
                let tall = (b[u].height() - b[u].sr() * 0.5).max(b[t].height() - b[t].r * b[u].scale * 0.5);
                self.distance = wide.max(tall) * 0.6 / atan(DEG_20);
                if b[t].turns() {
                    b[t].face(cu);
                }
                only(b, u, |n| n == u);
                self.raise();
            }
            161 => {
                self.info.targets = 15;
                self.near_shot(b, u, t, false);
                self.raise();
            }
            163 => {
                let tall = side(b, enemy).map(Body::height).fold(0.0, f32::max);
                if !fixed(b) || sphere(b, enemy).0 > 700.0 || tall >= 500.0 {
                    self.info.targets = 5;
                    self.high(b, i, t, false);
                } else if !self.dice.coin() {
                    show_all(b, true);
                    only(b, u, |n| n == u);
                    (self.target, self.direction) = TOP_PLAYER[usize::from(b[u].home[0] > 0.0)];
                    self.distance = 1.0;
                } else {
                    let n = usize::from(self.dice.coin());
                    from(self, b, HERO_HIGH[n]);
                }
                self.raise();
            }
            133 => match rng.below(3) {
                1 => {
                    self.info.targets = 5;
                    self.high(b, i, t, false);
                }
                2 if fixed(b) => {
                    from(self, b, HERO_MIDDLE);
                    self.raise();
                }
                n => {
                    (self.info.targets, self.frame) = (1, 0);
                    self.over_the_user(b, i);
                    if n == 2 {
                        self.raise();
                    }
                }
            },
            _ => {
                (self.info.targets, self.frame) = (1, 0);
                self.over_the_user(b, i);
                self.raise();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stage() -> Vec<Body> {
        let body = |enemy: bool, x: f32, id: u16| {
            let (z, heading) = if enemy { (400.0, std::f32::consts::PI) } else { (-400.0, 0.0) };
            Body {
                there: true,
                enemy,
                id,
                pos: [x, 0.0, z],
                home: [x, 0.0, z],
                heading,
                home_heading: heading,
                center: [0.0, -90.0, 0.0],
                r: 90.0,
                h: 180.0,
                scale: 1.0,
                reach: 50.0,
                one_shot: 40.0,
                ..Body::default()
            }
        };
        let mut b = vec![Body::default(); 16];
        (b[0], b[1]) = (body(false, -80.0, 0), body(false, 80.0, 61));
        (b[4], b[5]) = (body(true, -100.0, 42), body(true, 100.0, 42));
        b
    }

    fn info(user: usize, targets: u16, skill: usize) -> Info {
        let commander = (user < 4).then_some(user);
        Info { user, targets, commander, turn: 0, players_turn: user < 4, skill, ..Info::default() }
    }

    /// Every pose must see what it shows: a unit it is about lies before the camera.
    fn sees(s: &Shots, p: V) -> bool {
        let way = sub(p, s.eye());
        let d = unit(s.direction);
        let depth = way[0] * d[0] + way[1] * d[1] + way[2] * d[2];
        depth > 0.0 && depth / len(way) > 0.8
    }

    #[test]
    fn a_flight_ends_on_the_whole_row() {
        let mut b = stage();
        (b[4].id, b[5].id) = (0x101, 0x101);
        let i = Info { interval: 50.0, ..info(5, 1 << 4, CROWD_JOINS) };
        let mut f = Flight::along(&b, &i);
        let (eye, target) = f.tick();
        assert!((target[0] - b[4].middle()[0]).abs() < 0.01 && len(sub(eye, target)) > 250.0);
        let mut last = (eye, target);
        for _ in 0..400 {
            last = f.tick();
        }
        assert!(last.1[0].abs() < 40.0 && last.0[2] < last.1[2] - 300.0, "{last:?}");
    }

    #[test]
    fn bosses_keep_the_usual_shots_but_for_their_own_skills() {
        let mut b = stage();
        b[4].id = FORNEUS;
        assert!(!own_start(&b[4], 0) && !own_skill(&b[4], 0) && own_skill(&b[4], 10));
        assert!(!own_across(&b[4], &b[0], 1) && !own_across(&b[0], &b[4], 1) && !tall_boss(&b[4]));
        // Grown tall, it shares other shots with the party.
        b[4].h = 1200.0;
        assert!(tall_boss(&b[4]));
        for kind in [0, 1, 9, 10, 11] {
            let mut s = Shots::new([1, 2, 3, 4]);
            s.info.targets = kind;
            assert!(s.with_a_boss(&mut b, &info(4, 1, 0), 0), "{kind}");
            assert!(s.distance > 0.0 && len(s.direction) > 0.5);
        }
        let mut s = Shots::new([1, 2, 3, 4]);
        s.info.targets = 2;
        assert!(!s.with_a_boss(&mut b, &info(0, 1 << 4, 0), 4));
    }

    #[test]
    fn a_boss_shows_its_own_skill() {
        for seed in 1..9 {
            let mut b = stage();
            b[4].id = FORNEUS;
            let mut s = Shots::new([seed, 2, 3, 4]);
            assert!(s.forneus(&mut b, &info(4, 3, 10)));
            assert!(s.distance > 0.0 && len(s.direction) > 0.9);
            assert!(!s.forneus(&mut b, &Info { poisoned: true, ..info(4, 3, 10) }));
        }
    }

    #[test]
    fn commands_are_chosen_from_behind() {
        let (mut b, mut rng) = (stage(), Rng::seeded(1));
        let mut s = Shots::new([1, 2, 3, 4]);
        s.tick(COMMAND, &mut b, &info(0, 0, 0), &mut rng);
        // Behind the party, looking at the enemies, with everyone shown.
        assert!(s.eye()[2] < b[0].pos[2] && s.eye()[1] <= FLOOR + 1.0 && s.direction[2] > 0.0, "{s:?}");
        assert!(sees(&s, b[4].middle()) && sees(&s, b[5].middle()) && sees(&s, b[0].middle()));
        assert!(b.iter().filter(|f| f.there).all(|f| f.shown == Some(true)));
    }

    #[test]
    fn attacks_show_both() {
        for (user, target) in [(0usize, 5usize), (4, 1)] {
            let (mut b, mut rng) = (stage(), Rng::seeded(1));
            let mut s = Shots::new([1, 2, 3, 4]);
            for t in 0..30 {
                s.tick(ATTACK, &mut b, &info(user, 1 << target, 0), &mut rng);
                assert!(sees(&s, b[target].middle()), "{user} on {target}, tick {t}: {s:?}");
                assert!(s.eye()[1] < 0.0);
            }
            assert!(sees(&s, b[user].middle()));
        }
    }

    #[test]
    fn skills_show_their_user_then_their_targets() {
        for seed in 1..40 {
            for (user, targets, skill) in [(1, 0x30, 4), (4, 3, 4), (1, 1 << 4, 1), (4, 1, 1), (1, 3, 0x27)] {
                let (mut b, mut rng) = (stage(), Rng::seeded(seed));
                let mut s = Shots::new([seed, 7, 77, 777]);
                let i = info(user, targets, skill);
                assert_eq!(s.tick(SKILL_START, &mut b, &i, &mut rng), Some(CUT_USER));
                for _ in 0..40 {
                    s.tick(CUT_USER, &mut b, &i, &mut rng);
                    assert!(sees(&s, b[user].middle()), "user {user} skill {skill}: {s:?}");
                }
                for _ in 0..20 {
                    s.tick(CUT_FIRST, &mut b, &i, &mut rng);
                }
                let t = targets.trailing_zeros() as usize;
                assert!(sees(&s, b[t].middle()), "target of {user} skill {skill}: {s:?}");
            }
        }
    }

    #[test]
    fn units_face_what_they_look_at() {
        let mut b = stage();
        b[0].face([-80.0, 0.0, 400.0]);
        assert!(b[0].heading.abs() < 1e-3);
        b[4].face([-100.0, 0.0, -400.0]);
        assert!((b[4].heading.abs() - std::f32::consts::PI).abs() < 1e-3);
        // At most twenty degrees aside.
        b[0].face_within([5000.0, 0.0, 400.0], DEG_20);
        assert!((b[0].heading - DEG_20).abs() < 0.01);
    }
}
