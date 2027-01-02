//! The 3D scene of events: lights, fog, cameras, the field and the units placed in it.
//!
//! Positions are in the original's units (a hundred to one of the models', y down).

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::effects::{Effect, EffectMesh, EffectModel, normalized_xyz};
use crate::event_models::event_model;
use crate::flash::FlashShape;
use crate::lips::{LipEvent, Lips, Mouth, Speech, parse_times};
use crate::magatsuhi::Magatsuhi;
use crate::particles::{FrameBillboard, ParticleEffect, SpriteBatch};
use crate::quake::Quake;
use crate::rings::PolygonRings;
use crate::rng::{LocalTime, Rng};
use crate::scene_files::{
    EventPack, FieldCamera, FieldFace, FieldLight, FieldObjects, FieldPath, LIST_FIELD, LIST_LIPS, ListEntry,
    PACK_FIELD_MODEL, PACK_FIELD_NUMBER, PACK_FIELD_OBJECTS, PACK_UNIT, Placement, parse_lights, parse_list,
};
use crate::screen_effects::ScreenEffects;
use crate::sky::{self, SkyDraw, SkyFilter};
use crate::unit_models::unit_model;

/// Vertical field of view before any camera sets one.
const DEFAULT_FOVY: f32 = 0.753_982_3;
/// A camera a script makes: its field of view, used only when it is selected with its own.
const CREATED_FOVY: f32 = 0.628_318_55;
/// The screen's field of view is set only between these (radians; the scripts give degrees).
const SCREEN_FOVY: (f32, f32) = (5.0, 180.0);
const DEGREE: f32 = 0.017_453_292;
/// A model's color at first (each channel 128 of 128).
const MODEL_COLOR: [f32; 3] = [1.0; 3];
/// Alpha bytes over this are opaque.
const OPAQUE: f32 = 128.0;
/// Motions wait this many ticks to blend into the waiting motion.
const WAIT_SMOOTH: i32 = 10;

/// Sky filter colours at full strength.
const FULL_SKY: i32 = 0x80;
/// How much of the scene's light and fog color the field of an event takes.
const FIELD_LIGHT: [(i32, (f32, f32)); 1] = [(602, (0.9, 0.5))];
/// Light and ambient color of units with their own light.
const UNIT_LIGHT: f32 = 178.0 / 128.0;
const UNIT_AMBIENT: f32 = 48.0 / 128.0;
/// The light of people in fields: how far aside of the way they face it shines, how much down, its color and the
/// ambient color.
const PERSON_LIGHT_SIDE: f32 = 70.0;
/// The same for treasure boxes.
const BOX_LIGHT_SIDE: f32 = 80.0;
const BOX_LIGHT_DOWN: f32 = 0.5;
const PERSON_LIGHT_DOWN: f32 = 0.6;
const PERSON_LIGHT: f32 = 110.0 / 128.0;
const PERSON_AMBIENT: f32 = 50.0 / 128.0;
/// Shading is at most this soft.
const SOFTEST: f32 = 20.0;
const SOFTEN_STEP: f32 = 0.001;
const BIAS_SCALE: f32 = -1.1;
/// How soft shading is before scripts set it.
const FACE_SOFTEN: f32 = 7.0;
/// Scales of the light and ambient color of units with their own light, by softness.
const SOFT_LIGHT: [(f32, f32); 21] = [
    (1.0, 1.0),
    (1.0, 1.0),
    (1.4, 1.2),
    (1.2, 1.1),
    (1.2, 1.1),
    (1.3, 1.2),
    (1.3, 1.2),
    (1.4, 1.3),
    (1.3, 1.15),
    (1.25, 1.15),
    (1.2, 1.1),
    (1.1, 1.1),
    (1.2, 1.15),
    (1.3, 1.2),
    (1.3, 1.2),
    (1.3, 1.2),
    (1.0, 1.0),
    (1.0, 1.0),
    (1.0, 1.0),
    (1.0, 1.0),
    (1.3, 1.2),
];
/// Coordinates of this value leave the others alone and move theirs.
const MOVES: f32 = 65536.0;
/// A unit's motion groups, of which the first is its body's.
const GROUPS: usize = 12;

/// How a camera's image is processed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraLook {
    /// Focus distance, aperture, focal length (millimetres).
    pub depth_of_field: Option<[f32; 3]>,
    /// Intensity, threshold, soft knee.
    pub bloom: Option<[f32; 3]>,
}

/// The bloom of events that do not choose one.
const EVENT_BLOOM: [f32; 3] = [2.0, 0.98, 0.4];
const EVENT_BLOOMS: [(i32, [f32; 3]); 2] = [(602, [1.5, 0.98, 0.4]), (615, [5.0, 0.95, 0.7])];
/// Depth of field per event and camera ("" for the event's other cameras).
const CAMERA_FOCUS: [(i32, &str, [f32; 3]); 47] = [
    (601, "cam01", [2.0, 5.6, 45.0]),
    (601, "", [1.5, 5.6, 55.0]),
    (602, "cam01", [4.0, 2.0, 31.0]),
    (602, "cam015", [3.0, 2.5, 32.0]),
    (602, "cam02", [3.0, 2.5, 32.0]),
    (602, "cam04", [3.0, 1.5, 25.0]),
    (602, "cam03", [4.0, 3.5, 48.0]),
    (603, "cam01", [3.0, 4.0, 43.0]),
    (603, "cam02", [5.0, 3.0, 50.0]),
    (603, "cam03", [1.1, 2.0, 17.0]),
    (603, "cam04", [2.0, 1.5, 21.0]),
    (604, "cam01", [6.0, 1.2, 43.0]),
    (604, "cam05", [6.0, 3.0, 46.0]),
    (604, "cam06", [6.0, 2.5, 60.0]),
    (604, "cam08", [3.5, 2.0, 40.0]),
    (604, "cam07", [6.0, 1.2, 45.0]),
    (605, "cam01", [2.0, 3.0, 32.0]),
    (605, "cam02", [2.0, 3.0, 32.0]),
    (605, "cam07", [1.0, 4.0, 23.0]),
    (605, "cam06", [4.0, 6.0, 50.0]),
    (605, "cam04", [2.0, 4.0, 35.0]),
    (605, "cam08", [2.0, 4.0, 35.0]),
    (605, "cam15", [4.8, 3.0, 48.0]),
    (605, "cam09", [2.0, 4.0, 35.0]),
    (605, "cam10", [4.5, 5.0, 73.0]),
    (605, "cam14", [2.0, 4.0, 40.0]),
    (605, "cam21", [4.0, 4.0, 51.0]),
    (605, "cam11", [3.5, 3.0, 43.0]),
    (605, "cam12", [2.0, 4.0, 38.0]),
    (605, "cam16", [2.0, 4.0, 40.0]),
    (615, "cam01", [5.0, 4.0, 67.0]),
    (615, "cam02", [4.0, 5.0, 59.0]),
    (615, "cam03", [2.0, 11.0, 58.0]),
    (615, "cam04", [5.0, 8.0, 50.0]),
    (615, "cam07", [1.0, 7.0, 33.0]),
    (615, "cam19", [1.0, 7.0, 33.0]),
    (615, "cam15", [1.0, 7.0, 33.0]),
    (615, "cam16", [1.0, 7.0, 33.0]),
    (615, "cam12", [6.0, 3.0, 54.0]),
    (615, "cam13", [2.8, 2.0, 50.0]),
    (615, "cam14", [2.9, 5.0, 60.0]),
    (615, "cam05", [2.0, 11.0, 58.0]),
    (616, "cam01", [10.0, 4.0, 80.0]),
    (616, "cam02", [2.0, 17.0, 66.0]),
    (616, "cam03", [34.0, 2.0, 105.0]),
    (616, "cam04", [2.0, 15.0, 63.0]),
    (616, "cam06", [2.0, 13.0, 64.0]),
];

/// The look of `camera` in `event`.
pub fn camera_look(event: i32, camera: &str) -> CameraLook {
    let of = |name: &str| CAMERA_FOCUS.iter().find(|f| f.0 == event && f.1 == name).map(|f| f.2);
    let bloom = EVENT_BLOOMS.iter().find(|b| b.0 == event).map_or(EVENT_BLOOM, |b| b.1);
    CameraLook { depth_of_field: of(camera).or_else(|| of("")), bloom: Some(bloom) }
}

/// How much of the scene's light and fog color `event`'s field takes.
pub fn field_light(event: i32) -> (f32, f32) {
    FIELD_LIGHT.iter().find(|f| f.0 == event).map_or((1.0, 1.0), |f| f.1)
}

/// Bloom of the areas of fields: field, area and kind, by tabs.
const AREA_BLOOM: &str = include_str!("area_bloom.tsv");
/// The kinds of bloom (kind 0 is none).
#[rustfmt::skip]
const BLOOM_KINDS: [(i32, [f32; 3]); 14] = [
    (1, [4.0, 0.97, 0.5]), (2, [6.0, 0.95, 0.5]), (3, [8.5, 0.96, 0.3]), (4, [5.0, 0.96, 0.6]),
    (5, [4.0, 0.94, 0.4]), (6, [2.0, 0.97, 0.5]), (7, [8.0, 0.91, 0.5]), (8, [5.0, 0.97, 0.5]),
    (9, [1.0, 0.97, 0.5]), (10, [3.0, 0.95, 0.4]), (11, [3.0, 0.96, 0.4]), (13, [4.0, 0.97, 0.4]),
    (14, [1.0, 0.98, 0.3]), (60, [1.0, 0.98, 0.4]),
];

/// (field, area), the script that uses a camera, the camera, and its depth of field.
type AreaFocus = ((i32, i32), &'static str, &'static str, [f32; 3]);
/// Depth of field of cameras in areas of fields.
const AREA_FOCUS: [AreaFocus; 14] = [
    ((11, 1), "001_start", "01cam_02", [1.5, 8.0, 40.0]),
    ((11, 1), "001_start", "01cam_04", [1.5, 8.0, 46.0]),
    ((11, 1), "001_01eve_15", "01cam_07", [4.0, 5.0, 58.0]),
    ((11, 1), "001_01eve_15", "01cam_08", [5.0, 1.0, 33.0]),
    ((11, 1), "001_01eve_16", "01cam_05", [5.0, 8.0, 90.0]),
    ((11, 1), "001_01eve_16", "01cam_06", [6.0, 5.0, 80.0]),
    ((14, 4), "004_02eve_02", "01cam_11", [100.0, 2.0, 70.0]),
    ((14, 4), "004_02eve_02", "01cam_12", [16.0, 1.0, 105.0]),
    ((14, 4), "004_02eve_05", "01cam_14", [100.0, 2.0, 70.0]),
    ((14, 4), "004_02eve_05", "01cam_15", [16.0, 1.0, 105.0]),
    ((14, 6), "006_01eve_09", "01cam_08", [15.0, 5.0, 76.0]),
    ((14, 6), "006_01eve_09", "01cam_10", [0.9, 8.0, 40.0]),
    ((14, 6), "006_01eve_09", "01cam_09", [0.9, 8.0, 40.0]),
    ((14, 6), "006_01eve_09", "01cam_12", [2.0, 8.0, 48.0]),
];

/// The bloom of an area of a field.
pub fn area_bloom(place: (i32, i32)) -> Option<[f32; 3]> {
    let kind = AREA_BLOOM.lines().find_map(|l| {
        let mut n = l.split('\t').filter_map(|v| v.parse::<i32>().ok());
        (n.next()? == place.0 && n.next()? == place.1).then(|| n.next())?
    })?;
    BLOOM_KINDS.iter().find(|b| b.0 == kind).map(|b| b.1)
}

/// How a unit is lit, where events change it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnitLight {
    /// Toon ramp and where it starts.
    pub ramp: f32,
    pub start: f32,
    /// Scales of the scene's light and ambient colors.
    pub light: f32,
    pub ambient: f32,
    /// The way the light shines, in place of its own.
    pub dir: Option<[f32; 3]>,
}

/// The lighting of the unit with prefab `prefab`.
pub fn unit_light(prefab: &str) -> Option<UnitLight> {
    let plain = UnitLight { ramp: 0.0, start: 0.0, light: 1.0, ambient: 1.0, dir: None };
    match prefab {
        "npc_yuuko_e601" => Some(UnitLight { ramp: 15.0, start: -0.2, light: 0.8, ambient: 0.7, dir: None }),
        "mani_e615" => Some(UnitLight { dir: Some([0.003_663_128, 0.005_136_017, 0.0]), ..plain }),
        _ => None,
    }
}

/// How a unit is lit: the light's color, the ambient color, the way the light shines, the toon ramp and where it
/// starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnitLighting {
    pub color: [f32; 3],
    pub ambient: [f32; 3],
    pub dir: [f32; 3],
    pub ramp: f32,
    pub start: f32,
}

/// Which light's shadow a unit casts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Casts {
    #[default]
    First,
    /// The second one's, in battles (the enemies').
    Second,
    Nothing,
}

/// The shadow characters cast, as a light shining from a point sees them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    /// Where the light shines from, in the models' units.
    pub pos: [f32; 3],
    /// Degrees it is turned about x, then y.
    pub turn: [f32; 2],
    /// Half the height it sees, and how far.
    pub size: f32,
    pub far: f32,
    pub strength: f32,
    /// Where the caster stands (x, z), and the height of the ground there.
    pub caster: [f32; 2],
    pub ground: f32,
    /// The shadow falls only in front of the caster.
    pub in_front: bool,
    /// How much the shadow fades with height.
    pub fades: f32,
}

/// The shadow of an event: the cameras it is for (none: all others), where the light shines from, how it is
/// turned, how much it sees, and its strength.
#[derive(Clone, Copy, Debug, PartialEq)]
struct EventShadow {
    event: i32,
    cameras: &'static [&'static str],
    pos: [f32; 3],
    turn: [f32; 2],
    size: f32,
    strength: f32,
}

const fn event_shadow(
    event: i32,
    cameras: &'static [&'static str],
    pos: [f32; 3],
    turn: [f32; 2],
    size: f32,
    strength: f32,
) -> EventShadow {
    EventShadow { event, cameras, pos, turn, size, strength }
}

#[rustfmt::skip]
const EVENT_SHADOWS: [EventShadow; 9] = [
    event_shadow(602, &[], [-52.0, 2.0, -3.5], [60.0, 50.0], 3.0, EVENT_SHADOW),
    event_shadow(603, &[], [-7.5, 2.0, 14.5], [70.0, 60.0], 3.0, EVENT_SHADOW),
    event_shadow(605, &["cam01", "cam02", "cam04", "cam07", "cam09", "cam11", "cam16"],
        [-7.9, 2.0, 18.5], [70.0, -40.0], 0.5, EVENT_SHADOW),
    event_shadow(605, &["cam06"], [-9.0, 3.0, 21.0], [70.0, -40.0], 5.0, EVENT_SHADOW),
    event_shadow(605, &[], [-8.1, 3.0, 19.2], [70.0, -40.0], 1.6, EVENT_SHADOW),
    event_shadow(615, &["cam04"], [-72.0, 3.0, -24.1], [70.0, 130.0], 1.0, 0.3),
    event_shadow(615, &["cam12", "cam13", "cam14"], [-72.5, 3.0, -24.8], [75.0, 130.0], 1.2, 0.3),
    event_shadow(615, &[], [-72.0, 3.0, -19.1], [75.0, 180.0], 1.0, 0.3),
    event_shadow(616, &["cam03"], [2.0, 2.2, -1.0], [60.0, -40.0], 1.6, EVENT_SHADOW),
];
/// Lights whose color and ambient color events swap.
const SWAPPED_LIGHTS: [(i32, &str); 2] = [(615, "y_light02"), (615, "y_light03")];
/// Events whose cameras show at once, wherever they stand.
const CUTS_AT_ONCE: [i32; 4] = [603, 604, 605, 615];
const SHADOW_FAR: f32 = 10.0;
const EVENT_SHADOW: f32 = 0.2;
/// Shadows of units in a placed light: the light's distance from them, its height, turn and what it sees.
const UNIT_SHADOW_BACK: f32 = 50.0;
const SHADOW_UP: f32 = 200.0;
const UNIT_SHADOW_TURN: f32 = 70.0;
const UNIT_SHADOW_SIZE: f32 = 2.0;
/// Angles in shadows are worked out with this.
#[allow(clippy::approx_constant)]
const SHADOW_PI: f32 = 3.14;
/// The player's shadow: the light's distance, turn, what it sees, its strength and the part of it that shows.
const PLAYER_SHADOW: (f32, f32, f32, f32) = (80.0, 60.0, 0.4, 20.0 / 48.0);
const PLAYER_SHADOW_SIZE: f32 = 1.2;
/// The same in fields with a strong light.
const STRONG_FIELDS: [i32; 3] = [18, 28, 30];
const STRONG_SHADOW: (f32, f32, f32, f32) = (40.0, 75.0, 0.8, 1.0);
const STRONG_FADE: f32 = 4.0;
/// The player's light when it shines straight down.
const DOWN_LIGHT: [f32; 2] = [0.2, 0.1];
const DOWN: f32 = 0.01;
/// The shadow of the overview's mark: the light's turn, what it sees and its strength.
const MARK_SHADOW: ([f32; 2], f32, f32) = ([90.0, 140.0], 2.0, 0.2);
/// How much stronger shadows are in some fields, and areas of them.
const FIELD_SHADOWS: [(i32, f32); 4] = [(31, 1.2), (32, 1.2), (36, 1.2), (37, 1.2)];
const AREA_SHADOWS: [((i32, i32), f32); 5] =
    [((19, 7), 1.5), ((20, 1), 0.4), ((20, 2), 0.4), ((20, 14), 0.4), ((20, 25), 0.4)];
/// Fields with a lower ground.
const LOW_FIELDS: std::ops::RangeInclusive<i32> = 41..=45;
const LOW_SHADOW: f32 = 1.3;
const LOW_GROUND: f32 = 60.0;

/// Which of an event's objects a script's id names.
#[derive(Clone, Debug, PartialEq)]
enum Object {
    Camera(usize),
    Path(usize),
    Point(usize),
    Light(usize),
    Unit(usize),
    /// A part of the field (a collision object).
    Part(usize),
    /// A ball magatsuhi trails are strung between.
    Ball(usize),
    /// Where the player stands.
    PlayerPlace,
}

/// The name of the point that is wherever the player stands.
const PLAYER_PLACE: &str = "ppos01";

/// A value moving to a target over some ticks.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Move<const N: usize> {
    base: [f32; N],
    target: [f32; N],
    now: i32,
    max: i32,
}

impl<const N: usize> Move<N> {
    /// One tick; the new value, and whether it has arrived.
    fn step(&mut self) -> ([f32; N], bool) {
        self.now = (self.now + 1).min(self.max);
        let t = self.now as f32 / self.max as f32;
        let mut v = self.base;
        for (i, x) in v.iter_mut().enumerate() {
            *x = self.base[i] * (1.0 - t) + self.target[i] * t;
        }
        (v, self.now >= self.max)
    }
}

/// A value that scripts set at once or over time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Value<const N: usize> {
    pub now: [f32; N],
    moving: Option<Move<N>>,
}

impl<const N: usize> Default for Value<N> {
    fn default() -> Self {
        Self { now: [0.0; N], moving: None }
    }
}

impl<const N: usize> Value<N> {
    fn set(&mut self, ticks: i32, v: [f32; N]) {
        if ticks > 0 {
            self.moving = Some(Move { base: self.now, target: v, now: 0, max: ticks });
        } else {
            (self.now, self.moving) = (v, None);
        }
    }

    fn step(&mut self) {
        if let Some(m) = &mut self.moving {
            let (v, done) = m.step();
            self.now = v;
            if done {
                self.moving = None;
            }
        }
    }
}

impl Value<3> {
    /// As [`step`](Self::step) for a direction: it turns from the one to the other. Nothing turns from or to a
    /// direction of no length.
    fn step_turning(&mut self) {
        if let Some(m) = &mut self.moving {
            let (_, done) = m.step();
            self.now = turned_towards(m.base, m.target, m.now as f32 / m.max as f32);
            if done {
                self.moving = None;
            }
        }
    }
}

/// Directions shorter than this have none.
const NO_LENGTH: f32 = 1e-5;

/// The direction `share` of the way (0 to 1) from `a` to `b`, both of length 1.
fn turned_towards(a: [f32; 3], b: [f32; 3], share: f32) -> [f32; 3] {
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let unit = |v: [f32; 3]| v.map(|k| k / dot(v, v).sqrt());
    let cos = dot(a, b);
    if cos >= SAME_WAY || dot(a, a) == 0.0 || dot(b, b) == 0.0 {
        return a;
    }
    // Turned about what is across both: the quaternion from `a` to half the way.
    let half = if cos > -SAME_WAY {
        unit(std::array::from_fn(|k| a[k] + b[k]))
    } else if a[1].abs() < SAME_WAY {
        unit([-a[2], 0.0, a[0]])
    } else {
        [0.0, 0.0, -1.0]
    };
    let q = [
        a[1] * half[2] - a[2] * half[1],
        a[2] * half[0] - a[0] * half[2],
        a[0] * half[1] - a[1] * half[0],
        dot(a, half),
    ];
    let [x, y, z, w] =
        quat_normalized([q[0] * share, q[1] * share, q[2] * share, 1.0 - share + q[3] * share]);
    let c = quat_mul(quat_mul([x, y, z, w], [a[0], a[1], a[2], 0.0]), [-x, -y, -z, w]);
    [c[0], c[1], c[2]]
}

/// A gradual change of the sky filter's alpha offset, and of the share of its colors.
#[derive(Clone, Copy, Debug, PartialEq)]
struct SkyMove {
    alpha: [i32; 2],
    shares: Option<[i32; 2]>,
    now: i32,
    max: i32,
}

/// Moving along a path.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PathMotion {
    path: usize,
    frame: f32,
    looping: bool,
    paused: bool,
    /// It runs backward.
    back: bool,
}

impl PathMotion {
    fn new(path: usize) -> Self {
        Self { path, frame: 0.0, looping: false, paused: false, back: false }
    }

    /// The end of a tick: the next frame of a path ending at `last`.
    fn advance(&mut self, last: f32) {
        if self.paused {
            return;
        }
        match (self.back, self.looping) {
            (false, _) if self.frame < last => self.frame += 1.0,
            (false, true) => self.frame = 0.0,
            (true, _) if self.frame > 0.0 => self.frame -= 1.0,
            (true, true) => self.frame = last,
            _ => {}
        }
    }

    /// It has reached its end.
    fn arrived(&self, last: f32) -> bool {
        self.frame == if self.back { 0.0 } else { last }
    }
}

/// How a motion ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MotionMode {
    /// Plays once, then the waiting motion.
    Single,
    Loop,
    /// Plays once and holds its end.
    Hold,
}

/// What a unit is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Doing {
    Rest,
    /// A motion a script started; ticks so far.
    Motion(i32),
    /// Walking to a point: where, how far each tick, and how much of the way to it it turns each tick.
    Walk {
        to: [f32; 3],
        step: f32,
        turn: f32,
    },
    /// Turning to a direction, this much of the way to it each tick.
    Turn {
        way: [f32; 3],
        turn: f32,
    },
    /// Stepping along a path, a frame of it each tick.
    Trace(PathMotion, bool),
}

/// A unit's own light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OwnLight {
    pub color: [f32; 3],
    pub dir: [f32; 3],
    pub ambient: [f32; 3],
    /// Toon ramp.
    pub ramp: f32,
}

/// A light's colour, ambient colour and direction.
pub type LightLook = ([f32; 3], [f32; 3], [f32; 3]);

/// The light an effect throws on a unit, as it is now, and what it changes to (none: back to the scene's) over the
/// ticks left.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ThrownLight {
    now: LightLook,
    to: Option<LightLook>,
    left: Option<i32>,
}

impl ThrownLight {
    /// One tick. Whether it still lights the unit.
    fn tick(&mut self, scene: LightLook) -> bool {
        let Some(left) = self.left else { return true };
        let (to, share) = (self.to.unwrap_or(scene), if left > 0 { 1.0 / left as f32 } else { 1.0 });
        let mix = |a: [f32; 3], b: [f32; 3]| -> [f32; 3] {
            std::array::from_fn(|i| color_byte(a[i] * (1.0 - share) + b[i] * share))
        };
        self.now = (mix(self.now.0, to.0), mix(self.now.1, to.1), between(self.now.2, to.2, share));
        self.left = (left > 0).then_some(left - 1);
        self.left.is_some() || self.to.is_some()
    }
}

/// A change from a placed light to another.
#[derive(Clone, Copy, Debug, PartialEq)]
struct LightChange {
    from: Option<usize>,
    now: i32,
    max: i32,
    /// The light goes and leaves the unit in the scene's light.
    leaving: bool,
}

/// The direction `share` of the way from `a` to `b` (past 1 it goes on round, as the original's blend does).
pub(crate) fn between(a: [f32; 3], b: [f32; 3], share: f32) -> [f32; 3] {
    let (a, b) = (normalized(a), normalized(b));
    let dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    if dot >= SAME_WAY || dot <= -SAME_WAY {
        return b;
    }
    let half = normalized(std::array::from_fn(|i| a[i] + b[i]));
    let w = a[0] * half[0] + a[1] * half[1] + a[2] * half[2];
    let axis =
        [a[1] * half[2] - a[2] * half[1], a[2] * half[0] - a[0] * half[2], a[0] * half[1] - a[1] * half[0]];
    // Part of the turn (from no turn at all), normalized.
    let q = [axis[0] * share, axis[1] * share, axis[2] * share, 1.0 - share + w * share];
    let n = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    let [x, y, z, w] = q.map(|v| v / n);
    turned([-x, -y, -z, w], a)
}

/// Cosine from which two directions are the same (or, negative, opposite).
const SAME_WAY: f32 = 0.9999;

/// Units this close (across the ground) have reached their point.
const ARRIVED: f32 = 20.0;
/// The most a walking unit turns in a tick.
const MAX_TURN: f32 = 0.157_079_64;
/// Cosine above which a walking unit does not turn.
const FACING: f32 = 0.9998;

pub(crate) fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

/// A rotation about the vertical axis (radians).
pub(crate) fn quat_y(angle: f32) -> [f32; 4] {
    let (s, c) = (angle * 0.5).sin_cos();
    [0.0, s, 0.0, c]
}

/// A model's turn from its angles in degrees (about z, then x, then y), as a placement holds it.
pub(crate) fn standing([x, y, z]: [f32; 3]) -> [f32; 4] {
    let half = |a: f32| (a.to_radians() * 0.5).sin_cos();
    let ((sx, cx), (sz, cz)) = (half(x), half(z));
    let q = quat_mul(quat_y(y.to_radians()), quat_mul([sx, 0.0, 0.0, cx], [0.0, 0.0, sz, cz]));
    [q[0], -q[1], q[2], q[3]]
}

/// `q` scaled to length 1 (unchanged when of no length).
pub(crate) fn quat_normalized(q: [f32; 4]) -> [f32; 4] {
    let n = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    if n > 0.0 { q.map(|v| v / n) } else { q }
}

/// The way a unit with rotation `q` faces.
/// The motion mode that starts a motion without blending.
const AT_ONCE: i32 = 12;

/// The way something turned by `q` faces (degrees).
pub(crate) fn heading_of(q: [f32; 4]) -> f32 {
    let f = facing(q);
    f[0].atan2(-f[2]).to_degrees()
}

fn facing(q: [f32; 4]) -> [f32; 3] {
    let [x, y, z, w] = q;
    [2.0 * (y * w - x * z), -2.0 * (y * z + x * w), -(1.0 - 2.0 * (x * x + y * y))]
}

pub use crate::effects::{cos, sin};

/// `v` turned by the rotation `q`.
pub fn turned(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let [x, y, z, w] = [-q[0], -q[1], -q[2], q[3]];
    let c = |a: [f32; 3], b: [f32; 3]| {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    };
    let t = c([x, y, z], v).map(|k| 2.0 * k);
    let u = c([x, y, z], t);
    std::array::from_fn(|i| v[i] + w * t[i] + u[i])
}

/// A direction across the ground, normalized (zero stays zero).
fn flat(v: [f32; 3]) -> [f32; 3] {
    let n = (v[0] * v[0] + v[2] * v[2]).sqrt();
    if n > 0.0 { [v[0] / n, 0.0, v[2] / n] } else { [0.0; 3] }
}

/// A unit's motion to start.
#[derive(Clone, Copy, Debug, PartialEq)]
struct MotionStart {
    motion: i32,
    /// Blend length, ticks.
    blend: i32,
}

/// A motion of a group of a unit (its face, its mouth).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Extra {
    /// How it ends; none before the first one.
    mode: Option<ExtraMode>,
    /// It has not started yet.
    pending: bool,
    motion: i32,
    /// The motion it waits in.
    wait: i32,
    /// Blend length, ticks.
    blend: i32,
    /// The motion it plays, and whether again and again.
    playing: Option<(i32, bool)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExtraMode {
    /// Once, then the group's waiting motion.
    Single,
    Loop,
    Once,
    /// Once, whatever the lips do.
    Kept,
    Other,
}

/// A sound of a unit's motion.
#[derive(Clone, Copy, Debug, PartialEq)]
struct MotionSound {
    motion: i32,
    frame: i32,
    sound: i32,
    played: bool,
}

/// A unit (character or prop).
#[derive(Clone, Debug, PartialEq)]
pub struct Unit {
    /// The id scripts know it by.
    pub id: i32,
    pub place: Placement,
    pub shown: bool,
    /// The model is turned half around (all units but treasure boxes).
    pub half_turn: bool,
    /// Alpha (0..1) while the unit is drawn transparent.
    pub transparency: Option<f32>,
    /// How much the model ripples sideways (0: not at all).
    pub ripple: f32,
    pub casts: Casts,
    alpha: f32,
    alpha_move: Option<Move<1>>,
    /// The model's color (1 = as made), and its change over time.
    model_color: [f32; 3],
    color_move: Option<Move<3>>,
    /// The color its materials are given once a script has set one (their own until then).
    pub color: Option<[f32; 3]>,
    start: Option<MotionStart>,
    motion: i32,
    mode: MotionMode,
    wait_motion: i32,
    wait_blend: i32,
    doing: Doing,
    /// A script has set its motion since the last look.
    scripted: bool,
    /// Its motion stands still (a unit shocked, frozen or bound).
    stopped: bool,
    /// How fast its motion plays, and the one it waits in.
    speeds: [f32; 2],
    /// While the player controls it.
    pub controlled: Option<Controlled>,
    /// Its own light, in place of the scene's.
    pub light: Option<OwnLight>,
    /// The light an effect throws on it, in place of the scene's.
    thrown: Option<ThrownLight>,
    /// Its light has its own colors.
    own_colors: bool,
    /// The placed light that lights it.
    placed_light: Option<usize>,
    light_change: Option<LightChange>,
    /// Its motion is posed from outside, frame by frame.
    posed: bool,
    /// It casts a shadow.
    pub shadow: bool,
    extra: [Extra; GROUPS],
    lip_group: usize,
    lip_motion: i32,
    sounds: Vec<MotionSound>,
    /// The bundle, folder and prefab of its model.
    pub bundle: String,
    pub dir: String,
    pub prefab: String,
}

/// Where something controlled each tick stands: last tick and now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moving<T> {
    pub last: T,
    pub now: T,
    fresh: bool,
}

impl<T: Copy> Moving<T> {
    /// Where it is put, without moving there.
    pub fn at(v: T) -> Self {
        Self { last: v, now: v, fresh: true }
    }

    /// Where it moves to this tick.
    pub fn to(&mut self, v: T) {
        *self = Self { last: self.now, now: v, fresh: true };
    }

    /// The end of a tick: what was not moved stands.
    fn settle(&mut self) {
        if !self.fresh {
            self.last = self.now;
        }
        self.fresh = false;
    }
}

fn normalized(v: [f32; 3]) -> [f32; 3] {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    v.map(|x| x / n)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// The player's unit while the player controls it: where it is drawn and the way it faces (degrees).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Controlled {
    pub pos: Moving<[f32; 3]>,
    pub heading: Moving<f32>,
    /// When the unit is a mark on the overview.
    pub mark: Option<Mark>,
}

/// A mark: how it leans (degrees: forward, to the side), and its size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub lean: Moving<[f32; 2]>,
    pub size: Moving<f32>,
}

impl Controlled {
    /// Position and rotation `t` of the way from the last tick to this one.
    pub fn place(&self, t: f32) -> ([f32; 3], [f32; 4]) {
        let d = (self.heading.now - self.heading.last).rem_euclid(360.0);
        let d = if d > 180.0 { d - 360.0 } else { d };
        let heading = self.heading.last + d * t;
        (mix(self.pos.last, self.pos.now, t), quat_y(heading.to_radians()))
    }
}

/// The camera following the player: where it is and what it looks at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FollowCamera {
    pub eye: Moving<[f32; 3]>,
    pub target: Moving<[f32; 3]>,
    pub fovy: f32,
}

/// The rotation of a camera looking along `way`.
pub(crate) fn looking(way: [f32; 3]) -> [f32; 4] {
    let n = way.iter().map(|v| v * v).sum::<f32>().sqrt();
    if n == 0.0 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let [x, y, z] = way.map(|v| v / n);
    let (s, c) = (y.clamp(-1.0, 1.0).asin() * 0.5).sin_cos();
    quat_mul([s, 0.0, 0.0, c], quat_y(-x.atan2(z)))
}

/// The active camera.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraView {
    pub name: String,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub scale: [f32; 3],
    pub fovy: f32,
}

/// The field of the scene.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldModel {
    pub bundle: String,
    pub dir: String,
    pub prefab: String,
}

/// What shows the scene.
pub trait SceneView {
    /// Stop a unit's motion where it is, or let it run.
    fn stop_motion(&mut self, _id: i32, _stopped: bool) {}
    /// Load and show the field's model.
    fn show_field(&mut self, field: &FieldModel);
    fn hide_field(&mut self);
    /// Show or hide the part of the field's model named `name`.
    fn show_field_part(&mut self, name: &str, shown: bool);
    /// Set a unit's motion parameter (its animator's states follow it).
    fn set_motion_parameter(&mut self, id: i32, value: i32);
    /// Set a value of every material of a unit's model.
    fn set_unit_float(&mut self, id: i32, name: &str, value: f32);
    /// Draw the part of the field's model named `name` (and what hangs from it) see-through with `alpha` (None: as its
    /// materials say).
    fn field_part_alpha(&mut self, name: &str, alpha: Option<f32>);
    /// Run the animation of the part of the field's model named `name` (its own state and clip named `state`) at
    /// `speed`; `go`: on to what follows its idle one. Asked every tick.
    fn run_field_part(&mut self, _name: &str, _state: &str, _speed: f32, _go: bool) {}
    fn add_unit(&mut self, unit: &Unit);
    fn remove_unit(&mut self, id: i32);
    /// Hold a unit's animation, or let it run.
    fn hold_motion(&mut self, id: i32, held: bool);
    /// Start motion `motion` of a unit, blending over `blend` seconds.
    fn play_motion(&mut self, id: i32, motion: i32, blend: f32);
    /// How fast a unit's motions play from now on.
    fn motion_speed(&mut self, _id: i32, _speed: f32) {}
    /// Change to motion `motion` of a unit over `blend` seconds, once a change under way is over.
    fn change_motion(&mut self, id: i32, motion: i32, blend: f32);
    /// Whether the unit's motion has played to its end.
    fn motion_ended(&self, id: i32) -> bool;
    /// The frame the unit's motion `motion` is at, unless it is still blending into it.
    fn motion_frame(&self, id: i32, motion: i32) -> Option<i32>;
    /// The frame of whatever motion the unit is in.
    fn frame(&self, _id: i32) -> i32 {
        0
    }
    /// Start motion `motion` (none: the one it starts with) of group `group` of a unit, blending over `blend`
    /// seconds.
    fn play_group(&mut self, id: i32, group: usize, motion: Option<i32>, blend: f32);
    /// Whether the group's motion has played to its end.
    fn group_ended(&self, id: i32, group: usize) -> bool;
    /// Hold a unit's motion at `seconds` from its start (at most its end), letting it run on from there.
    fn pose_motion(&mut self, id: i32, seconds: f32);
    /// Where a point `at` from the bone named `bone` of a unit's model is (none: it has no such bone).
    fn bone_point(&self, _unit: &Unit, _bone: &str, _at: [f32; 3]) -> Option<[f32; 3]> {
        None
    }
}

/// What the scene needs from the game.
pub trait SceneHost {
    fn scene(&mut self) -> &mut SceneState;
    fn scene_view(&mut self) -> (&mut SceneState, &mut dyn SceneView);
    /// Bytes of a file of a bundle (without the bundles' common folder).
    fn scene_file(&mut self, bundle: &str, path: &str) -> Option<Vec<u8>>;
}

/// The scene.
#[derive(Clone, Debug, Default)]
pub struct SceneState {
    /// The event whose scene is running, or 0.
    pub event: i32,
    /// The field and area whose scene it is.
    pub place: Option<(i32, i32)>,
    /// The field is dark (and not lit), and Lightoma is in effect.
    pub dark: bool,
    pub lightoma: bool,
    /// The shadows of a battle: the party's and the enemies'.
    pub battle_shadows: Option<[Shadow; 2]>,
    pub(crate) packs: HashMap<i32, (EventPack, Vec<ListEntry>)>,
    pub field: Option<FieldModel>,
    objects: FieldObjects,
    ids: Vec<(i32, String, Object)>,
    next_id: i32,
    pub units: Vec<Unit>,
    /// The player's unit.
    pub player: Option<i32>,
    camera: Option<usize>,
    /// The camera following the player, and whether it is the active one.
    pub follow: Option<FollowCamera>,
    pub following: bool,
    /// The field is the overview.
    pub overview: bool,
    /// The alpha power the treasure boxes' glows are drawn with (the materials' own when none).
    pub glow_power: Option<f32>,
    /// The units that are treasure boxes.
    pub chests: Vec<i32>,
    /// The area's script started last.
    pub script: String,
    /// Depth of field and bloom in an area.
    focus: Option<[f32; 3]>,
    bloom: Option<[f32; 3]>,
    /// Cameras, as paths move them.
    cameras: Vec<FieldCamera>,
    moves: Vec<Option<PathMotion>>,
    /// How lights and parts of the field move along paths.
    light_moves: Vec<Option<PathMotion>>,
    part_moves: Vec<Option<PathMotion>>,
    /// Where parts of the field stand (by name), when they moved.
    pub parts: BTreeMap<String, Moving<[f32; 3]>>,
    /// The parts that were turned, where paths turn them.
    pub part_turns: BTreeMap<String, Moving<[f32; 4]>>,
    pub paths_turn_parts: bool,
    /// The camera drawn last tick, and whether this tick's image is not drawn.
    last_camera: (Option<usize>, bool),
    pub hold: bool,
    pub light_color: Value<3>,
    pub light_dir: Value<3>,
    pub ambient: Value<3>,
    /// Fog color bytes over 255.
    pub fog_color: Value<3>,
    /// The scene is shown inside a menu's screen, over what is behind it (or added to that).
    pub in_screen: Option<bool>,
    /// Until there is a camera again nothing is shown, rather than the last image (kept from scene to scene).
    pub blank: bool,
    /// Maximum, minimum, near, far.
    pub fog: Value<4>,
    lights: Vec<FieldLight>,
    /// The shadow of the event's cameras.
    camera_shadow: Option<EventShadow>,
    /// How soft shading is, and its bias.
    soften: Option<Value<2>>,
    pub effects: ScreenEffects,
    /// The sky filter (kept from scene to scene), its gradual change of alpha in events, what it was last drawn
    /// with (kept on the screen until it is drawn again), and whether a picture darkens it.
    pub sky: SkyFilter,
    sky_move: Option<SkyMove>,
    pub sky_drawn: Option<(SkyDraw, SkyFilter)>,
    /// The field and area (from 0) the scene stands for: the field's, or the event stage's.
    pub map: (i32, i32),
    /// A picture hides the field's map (until the scene begins again).
    pub map_hidden: bool,
    pub lips: Lips,
    /// Effects at points of the stage, their random numbers and the meshes they draw this tick.
    effects_placed: Vec<(u32, Effect)>,
    effect_count: u32,
    /// Particle effects by number, the random numbers that time their particles, and their sprites this tick.
    particles: Vec<(i32, ParticleEffect)>,
    /// Magatsuhi effects of scripts and cuts (numbered with the particles).
    trails: Vec<(i32, Magatsuhi)>,
    /// Effect files scripts placed, and flash shapes the field placed (their numbers shared with the particle effects').
    script_effects: Vec<(i32, ScriptEffect)>,
    flashes: Vec<(i32, FlashShape)>,
    /// Effects that go with an object, and how far from it.
    effect_links: Vec<(i32, i32, [f32; 3])>,
    /// Ticks the picture still stands still.
    stopped: i32,
    /// Particle effects and frame-animated pictures the area places at its points.
    area_particles: Vec<AreaParticles>,
    area_pictures: Vec<AreaPicture>,
    particle_count: i32,
    /// Kinds of effect parts reported as not ported.
    unported_parts: HashSet<u32>,
    particle_rng: Rng,
    pub sprite_batches: Vec<SpriteBatch>,
    effect_rng: Rng,
    pub effect_meshes: Vec<EffectMesh>,
    /// Meshes of a game of its own (the block puzzle's board), drawn until they are changed.
    pub board: Vec<EffectMesh>,
    pub effect_models: Vec<EffectModel>,
    /// An effect asked for the stage's light to swing round.
    pub light_swings: bool,
    /// The game's default random numbers (seeded from the clock at start) and the screen shake they move.
    pub random: Rng,
    pub quake: Quake,
    /// The state of speech, for this tick.
    pub speech: Speech,
    /// Sounds of the event its units' motions made.
    pub sounds: Vec<i32>,
}

impl SceneState {
    fn add_object(&mut self, name: &str, o: Object) -> i32 {
        self.next_id += 1;
        self.ids.push((self.next_id, name.to_string(), o));
        self.next_id
    }

    fn object(&self, id: i32) -> Option<&Object> {
        self.ids.iter().find(|(i, _, _)| *i == id).map(|(_, _, o)| o)
    }

    /// The id of the object named `name`, 0 when there is none.
    pub fn search(&self, name: &str) -> i32 {
        self.ids.iter().find(|(_, n, _)| n == name).map_or_else(
            || {
                log::warn!("scene object {name:?} not found");
                0
            },
            |(i, _, _)| *i,
        )
    }

    pub(crate) fn unit_mut(&mut self, id: i32) -> Option<&mut Unit> {
        match self.object(id) {
            Some(&Object::Unit(i)) => self.units.get_mut(i),
            _ => None,
        }
    }

    pub fn select_camera(&mut self, id: i32) {
        match self.object(id) {
            Some(&Object::Camera(c)) => {
                // A camera a script made keeps the field of view on the screen.
                if c >= self.objects.cameras.len() {
                    self.cameras[c].fovy = self.still_camera_at(1.0).map_or(DEFAULT_FOVY, |v| v.fovy);
                }
                self.camera = Some(c);
                self.following = false;
            }
            _ => log::warn!("camera selection: {id} is not a camera"),
        }
    }

    /// A camera made by a script: at the origin, unturned; its id.
    pub fn create_camera(&mut self) -> i32 {
        let place =
            Placement { name: String::new(), pos: [0.0; 3], rot: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3] };
        self.cameras.push(FieldCamera { place, fovy: CREATED_FOVY });
        self.moves.push(None);
        self.add_object("", Object::Camera(self.cameras.len() - 1))
    }

    /// Put a camera at `pos` (the follow camera, below 0, is not moved by the game's scripts).
    pub fn set_camera_pos(&mut self, id: i32, pos: [f32; 3]) {
        match self.object(id) {
            Some(&Object::Camera(c)) => self.cameras[c].place.pos = pos,
            _ => log::warn!("camera position: {id} is not a placed camera"),
        }
    }

    /// Turn a camera (a quaternion).
    pub fn set_camera_rot(&mut self, id: i32, rot: [f32; 4]) {
        match self.object(id) {
            Some(&Object::Camera(c)) => self.cameras[c].place.rot = rot,
            _ => log::warn!("camera turn: {id} is not a placed camera"),
        }
    }

    /// The screen's field of view, given in degrees; the original takes it only when its radians lie between 5 and
    /// 180, so never for a usable angle.
    pub fn set_screen_fovy(&mut self, degrees: f32) {
        let fovy = degrees * DEGREE;
        if !(SCREEN_FOVY.0 < fovy && fovy < SCREEN_FOVY.1) {
            return log::debug!("screen field of view {degrees} refused");
        }
        if self.following {
            if let Some(f) = &mut self.follow {
                f.fovy = fovy;
            }
        } else if let Some(c) = self.camera {
            self.cameras[c].fovy = fovy;
        }
    }

    /// Change a unit's color to `rgb` over `ticks` (at once with 0).
    pub fn color_unit(&mut self, unit: i32, ticks: i32, rgb: [f32; 3]) {
        // Colors pass through bytes.
        let rgb = rgb.map(color_byte);
        let Some(u) = self.unit_mut(unit) else { return };
        if ticks == 0 {
            (u.model_color, u.color, u.color_move) = (rgb, Some(rgb), None);
        } else {
            u.color_move = Some(Move { base: u.model_color, target: rgb, now: -1, max: ticks });
        }
    }

    /// Throw a light on a unit over `ticks`.
    pub fn throw_light(&mut self, unit: i32, ticks: i32, to: LightLook) {
        let scene = self.scene_light();
        if let Some(u) = self.unit_mut(unit) {
            let now = u.thrown.map_or(scene, |t| t.now);
            u.thrown = Some(ThrownLight { now, to: Some(to), left: Some(ticks) });
        }
    }

    /// Give a unit back to the scene's light over `ticks`.
    pub fn end_thrown_light(&mut self, unit: i32, ticks: i32) {
        if let Some(t) = self.unit_mut(unit).and_then(|u| u.thrown.as_mut()) {
            (t.to, t.left) = (None, Some(ticks));
        }
    }

    pub fn scene_light(&self) -> LightLook {
        (self.light_color.now, self.ambient.now, self.light_dir.now)
    }

    /// Make the camera following the player the active one.
    pub fn select_follow_camera(&mut self) {
        self.camera = None;
        self.following = true;
    }

    /// Where a camera stands.
    pub fn camera_pos(&self, id: i32) -> Option<[f32; 3]> {
        match self.object(id) {
            Some(&Object::Camera(c)) => self.cameras.get(c).map(|c| c.place.pos),
            _ => None,
        }
    }

    /// The height of the active camera, when it is a placed one.
    pub fn camera_height(&self) -> Option<f32> {
        self.cameras.get(self.camera?).map(|c| c.place.pos[1])
    }

    pub fn set_camera_height(&mut self, height: f32) {
        if let Some(c) = self.camera.and_then(|c| self.cameras.get_mut(c)) {
            c.place.pos[1] = height;
        }
    }

    /// What the field's object file places.
    pub fn objects(&self) -> &FieldObjects {
        &self.objects
    }

    /// Make the camera named `name` the active one.
    pub fn select_camera_named(&mut self, name: &str) {
        let id = self.search(name);
        self.select_camera(id);
    }

    /// The collision objects' faces.
    pub fn collision(&self) -> &[Vec<FieldFace>] {
        &self.objects.collision
    }

    /// The player's unit.
    pub fn player_unit(&mut self) -> Option<&mut Unit> {
        self.player.and_then(|id| self.unit_mut(id))
    }

    /// Move camera `camera` along path `path`.
    pub fn move_camera(&mut self, camera: i32, path: i32) {
        match (self.object(camera).cloned(), self.object(path).cloned()) {
            (Some(Object::Camera(c)), Some(Object::Path(p))) => {
                self.moves[c] = Some(PathMotion::new(p));
            }
            _ => log::warn!("camera path: {camera} or {path} is missing"),
        }
    }

    /// Move light `light` along path `path`.
    pub fn move_light(&mut self, light: i32, path: i32) {
        match (self.object(light).cloned(), self.object(path).cloned()) {
            (Some(Object::Light(l)), Some(Object::Path(p))) => {
                self.light_moves[l] = Some(PathMotion::new(p));
            }
            _ => log::warn!("light path: {light} or {path} is missing"),
        }
    }

    /// Move a part of the field along a path, or turn around one that moves.
    pub fn move_part(&mut self, part: i32, path: i32, back: bool) {
        match (self.object(part).cloned(), self.object(path).cloned()) {
            (Some(Object::Part(i)), Some(Object::Path(p))) => {
                self.part_moves[i].get_or_insert(PathMotion::new(p)).back = back;
            }
            _ => log::warn!("part path: {part} or {path} is missing"),
        }
    }

    /// The motion of an object along a path.
    fn path_motion(&mut self, object: i32) -> Option<&mut PathMotion> {
        match self.object(object) {
            Some(&Object::Camera(i)) => self.moves[i].as_mut(),
            Some(&Object::Light(i)) => self.light_moves[i].as_mut(),
            Some(&Object::Part(i)) => self.part_moves[i].as_mut(),
            _ => {
                log::warn!("{object} does not move along paths");
                None
            }
        }
    }

    pub fn loop_path(&mut self, object: i32) {
        if let Some(m) = self.path_motion(object) {
            m.looping = true;
        }
    }

    /// Hold an object on its path, or let it go on.
    pub fn pause_path(&mut self, object: i32, paused: bool) {
        if let Some(m) = self.path_motion(object) {
            m.paused = paused;
        }
    }

    /// Put an object at a share of its path (0 to 1); its name.
    pub fn place_on_path(&mut self, object: i32, share: f32) -> Option<String> {
        let path = self.path_motion(object)?.path;
        let last = self.objects.paths[path].last_frame();
        self.path_motion(object)?.frame = share.clamp(0.0, 1.0) * last;
        self.object_name(object)
    }

    /// Which way an object runs along its path; its name.
    pub fn turn_path(&mut self, object: i32, back: bool) -> Option<String> {
        self.path_motion(object)?.back = back;
        self.object_name(object)
    }

    pub fn object_name(&self, object: i32) -> Option<String> {
        self.ids.iter().find(|o| o.0 == object).map(|o| o.1.clone())
    }

    /// Whether an object has come to the end of its path (or is on none).
    pub fn path_ended(&mut self, object: i32) -> bool {
        let Some(m) = self.path_motion(object).copied() else { return true };
        m.arrived(self.objects.paths[m.path].last_frame())
    }

    /// Move a part of the field to the end of the path named `name`; whether there is that path.
    pub fn part_at_path_end(&mut self, part: &str, name: &str) -> bool {
        let Some(p) = self.objects.paths.iter().find(|p| p.name == name) else { return false };
        let end = p.last_frame();
        let (at, turn) = (p.pos.at(end), p.rot.rotation_at(end));
        if let Some(at) = at {
            self.place_part(part, at);
        }
        if let Some(turn) = turn {
            self.turn_part(part, turn);
        }
        true
    }

    /// A part of the field is turned, where paths do that.
    fn turn_part(&mut self, name: &str, turn: [f32; 4]) {
        if self.paths_turn_parts {
            let none = || Moving::at([0.0, 0.0, 0.0, 1.0]);
            self.part_turns.entry(name.into()).or_insert_with(none).to(turn);
        }
    }

    /// The parts of the field that were moved, and how far.
    pub fn parts_moved(&self) -> Vec<(String, [f32; 3])> {
        self.parts.iter().map(|(n, p)| (n.clone(), p.now)).collect()
    }

    /// A part of the field stands `at` (a hundred to one of the models' units, y down).
    pub fn place_part(&mut self, name: &str, at: [f32; 3]) {
        match self.parts.get_mut(name) {
            Some(p) => p.to(at),
            None => {
                let mut p = Moving::at([0.0; 3]);
                p.to(at);
                self.parts.insert(name.into(), p);
            }
        }
    }

    /// Stand a unit at `pos` turned by `rot`.
    pub fn place_unit_at(&mut self, unit: i32, pos: [f32; 3], rot: [f32; 4]) {
        if let Some(u) = self.unit_mut(unit) {
            (u.place.pos, u.place.rot) = (pos, rot);
        }
    }

    /// Light a treasure box: as people, but from further aside and less from above, measured from the box turned half
    /// around.
    pub fn light_box(&mut self, unit: i32) {
        let Some(u) = self.unit_mut(unit) else { return };
        let [x, y, z, w] = quat_mul([0.0, 1.0, 0.0, 0.0], u.place.rot);
        let angle = -(2.0 * (x * z - y * w)).atan2(1.0 - 2.0 * (y * y + z * z));
        let (s, c) = (angle + BOX_LIGHT_SIDE * SHADOW_PI / 180.0).sin_cos();
        u.light = Some(OwnLight {
            color: [PERSON_LIGHT; 3],
            dir: normalized([s, BOX_LIGHT_DOWN, c]),
            ambient: [PERSON_AMBIENT; 3],
            ramp: FACE_SOFTEN,
        });
    }

    /// Light a unit with its own light as people are lit, from colours (light, ambient; bytes of which 128 is one)
    /// and the way the light comes from.
    pub fn light_as_people(&mut self, unit: i32, (light, ambient): (f32, f32), way: [f32; 3]) {
        if let Some(u) = self.unit_mut(unit) {
            u.light = Some(OwnLight {
                color: [light; 3],
                dir: normalized(way),
                ambient: [ambient; 3],
                ramp: FACE_SOFTEN,
            });
        }
    }

    /// Light a unit standing in a field as the field's people are.
    pub fn light_person(&mut self, unit: i32) {
        let Some(u) = self.unit_mut(unit) else { return };
        let [x, y, z, w] = u.place.rot;
        let angle = -(2.0 * (x * z - y * w)).atan2(1.0 - 2.0 * (y * y + z * z));
        let (s, c) = (angle + PERSON_LIGHT_SIDE * SHADOW_PI / 180.0).sin_cos();
        u.light = Some(OwnLight {
            color: [PERSON_LIGHT; 3],
            dir: normalized([s, PERSON_LIGHT_DOWN, c]),
            ambient: [PERSON_AMBIENT; 3],
            ramp: FACE_SOFTEN,
        });
    }

    /// Put a unit at `pos`; special coordinates move it along one axis.
    pub fn set_unit_pos(&mut self, unit: i32, pos: [f32; 3]) {
        let Some(u) = self.unit_mut(unit) else { return };
        let p = &mut u.place.pos;
        match pos.map(|v| v == MOVES) {
            [_, true, true] => p[0] += pos[0],
            [true, _, true] => p[1] += pos[1],
            [true, true, _] => p[2] += pos[2],
            _ => *p = pos,
        }
    }

    /// Turn a unit (degrees): around y, then x, then z.
    pub fn set_unit_scale(&mut self, unit: i32, scale: [f32; 3]) {
        if let Some(u) = self.unit_mut(unit) {
            u.place.scale = scale;
        }
    }

    pub fn set_unit_rot(&mut self, unit: i32, deg: [f32; 3]) {
        let about = |axis: usize| {
            let (s, c) = (deg[axis].to_radians() * -0.5).sin_cos();
            let mut q = [0.0, 0.0, 0.0, c];
            q[axis] = s;
            q
        };
        if let Some(u) = self.unit_mut(unit) {
            u.place.rot = quat_mul(about(2), quat_mul(about(0), about(1)));
        }
    }

    /// Give a unit's light its own colors.
    pub fn light_unit(&mut self, unit: i32) {
        if let Some(u) = self.unit_mut(unit) {
            u.own_colors = true;
        }
    }

    /// Take a unit out of its placed light, over `ticks`.
    pub fn unlink_light(&mut self, unit: i32, ticks: i32) {
        if let Some(u) = self.unit_mut(unit) {
            if ticks > 0 && u.placed_light.is_some() {
                u.light_change = Some(LightChange { from: None, now: 0, max: ticks, leaving: true });
            } else {
                (u.placed_light, u.light_change) = (None, None);
            }
        }
    }

    /// Make camera `id` the active one; the field of view is `fovy` unless its path has its own.
    pub fn select_camera_fovy(&mut self, id: i32, fovy: f32) {
        self.select_camera(id);
        let Some(c) = self.camera else { return };
        let own = self.moves[c].is_some_and(|m| !self.objects.paths[m.path].fovy.keys.is_empty());
        if !own {
            self.cameras[c].fovy = fovy;
        }
    }

    /// Light a unit with a placed light, changing to it over `ticks`.
    pub fn link_light(&mut self, unit: i32, ticks: i32, light: i32) {
        let Some(&Object::Light(l)) = self.object(light) else { return };
        if let Some(u) = self.unit_mut(unit) {
            let from = u.placed_light.replace(l);
            u.light_change = (ticks > 0).then_some(LightChange { from, now: 0, max: ticks, leaving: false });
        }
    }

    pub fn set_soften(&mut self, ticks: i32, soften: f32, bias: f32) {
        let v = self.soften.get_or_insert(Value { now: [FACE_SOFTEN, 0.0], moving: None });
        v.set(ticks, [soften, bias]);
    }

    /// How a unit standing at `centre` is lit.
    pub fn unit_lighting(&self, u: &Unit, centre: [f32; 3]) -> UnitLighting {
        let (color, ambient) = u.colors(self.light_color.now, self.ambient.now);
        let mut l = UnitLighting { color, ambient, dir: self.light_dir.now, ramp: 0.0, start: 0.0 };
        if let Some(t) = &u.thrown {
            (l.color, l.ambient, l.dir) = t.now;
        }
        let placed = u.placed_light.and_then(|i| self.lights.get(i));
        if let Some(p) = placed {
            let (way, k) = p.reach(centre);
            // How far a change of light has come, and the light it comes from.
            let change = u.light_change.filter(|c| c.max > 0);
            let w = change.map_or(1.0, |c| c.now as f32 / c.max as f32);
            let w = if change.is_some_and(|c| c.leaving) { 1.0 - w } else { w };
            let from = change.and_then(|c| c.from).and_then(|i| self.lights.get(i));
            let from = from.map(|f| (f, f.reach(centre)));
            // Colors are kept in bytes of which 128 is one.
            let mix = |scene: [f32; 3], new: [f32; 3], old: Option<([f32; 3], f32)>| {
                std::array::from_fn(|i| {
                    let mut v = scene[i] * (1.0 - k * w) + new[i] * k * w;
                    if let Some((old, k)) = old {
                        v = (scene[i] * (1.0 - k) + old[i] * k) * (1.0 - w) + v * w;
                    }
                    (v * OPAQUE) as i32 as f32 / OPAQUE
                })
            };
            l.color = mix(l.color, p.color, from.map(|(f, (_, k))| (f.color, k)));
            l.ambient = mix(l.ambient, p.ambient, from.map(|(f, (_, k))| (f.ambient, k)));
            l.dir = match from {
                _ if change.is_none() => way,
                None => between(l.dir, way, w),
                Some((_, (old, _))) => between(old, between(l.dir, way, w), w),
            };
            let [face, face_bias] = self.soften.map_or([FACE_SOFTEN, 0.0], |s| s.now);
            let (mut soften, mut bias) = (p.soften, p.bias);
            if soften >= 1.0 {
                soften = face * (1.0 - k * w) + soften * k * w;
                bias = face_bias * (1.0 - k * w) + bias * k * w;
            }
            if let Some((f, (_, k))) = from
                && f.soften >= 1.0
            {
                soften = ((1.0 - k) * face + f.soften * k) * (1.0 - w) + soften * w;
                bias = ((1.0 - k) * face_bias + f.bias * k) * (1.0 - w) + bias * w;
            }
            (l.ramp, l.start) = (soften.min(SOFTEST) + SOFTEN_STEP, bias * BIAS_SCALE);
        }
        if placed.is_some() || u.own_colors || u.thrown.is_some() {
            let (a, b) = SOFT_LIGHT.get((l.ramp + SOFTEN_STEP) as usize).copied().unwrap_or((1.0, 1.0));
            l.color = l.color.map(|v| v * a);
            l.ambient = l.ambient.map(|v| v * b);
        }
        l
    }

    /// The shadow the characters cast, `t` of the way from the last tick to this one.
    pub fn shadow(&self, t: f32) -> Option<Shadow> {
        if let Some([party, _]) = self.battle_shadows {
            return Some(party);
        }
        match self.place {
            Some(place) => self.player_shadow(place, t),
            None => self.event_shadow(),
        }
    }

    /// The second shadow, in battles.
    pub fn second_shadow(&self) -> Option<Shadow> {
        self.battle_shadows.map(|s| s[1])
    }

    fn event_shadow(&self) -> Option<Shadow> {
        // Every unit with a shadow in a placed light moves the light of them all to itself.
        let shaded = |u: &&Unit| u.shown && u.shadow && u.placed_light.is_some();
        let last = self.units.iter().rev().find(shaded);
        let placed = last.and_then(|u| Some((u, self.lights.get(u.placed_light?)?)));
        let ground = last.map_or(0.0, |u| u.place.pos[1]);
        let mut s = Shadow {
            pos: [0.0; 3],
            turn: [UNIT_SHADOW_TURN, 0.0],
            size: UNIT_SHADOW_SIZE,
            far: SHADOW_FAR,
            strength: EVENT_SHADOW,
            caster: [0.0; 2],
            ground,
            in_front: false,
            fades: 1.0,
        };
        if let Some(e) = self.camera_shadow {
            (s.pos, s.turn, s.size, s.strength) = (e.pos, e.turn, e.size, e.strength);
            return Some(s);
        }
        let (u, light) = placed?;
        let p = u.place.pos;
        let way: [f32; 3] = std::array::from_fn(|i| p[i] - light.place.pos[i]);
        let n = way.iter().map(|v| v * v).sum::<f32>().sqrt();
        let way = way.map(|v| v / n);
        s.pos = shadow_from(p, [way[0], way[2]], UNIT_SHADOW_BACK);
        s.turn[1] = way[0].atan2(way[2]) * 180.0 / SHADOW_PI;
        Some(s)
    }

    fn player_shadow(&self, place: (i32, i32), t: f32) -> Option<Shadow> {
        let (field, area) = place;
        if (2..10).contains(&field) {
            return None;
        }
        let u = self.units.iter().find(|u| Some(u.id) == self.player && u.shown)?;
        let p = u.controlled.map_or(u.place.pos, |c| c.place(t).0);
        let [x, _, z] = u.light?.dir;
        let n = (x * x + z * z).sqrt();
        let way = if n < DOWN { DOWN_LIGHT } else { [x / n, z / n] };
        let strong = STRONG_FIELDS.contains(&field);
        let (back, turn, strength, part) = if strong { STRONG_SHADOW } else { PLAYER_SHADOW };
        let mut s = Shadow {
            pos: shadow_from(p, way, back),
            turn: [turn, way[0].atan2(way[1]) * 180.0 / SHADOW_PI],
            size: PLAYER_SHADOW_SIZE,
            far: SHADOW_FAR,
            strength: strength * part,
            caster: [p[0], p[2]],
            ground: p[1],
            in_front: true,
            fades: if strong { STRONG_FADE } else { 1.0 },
        };
        if self.overview {
            (s.turn, s.size, s.strength) = MARK_SHADOW;
        }
        let of_area = AREA_SHADOWS.iter().find(|a| a.0 == (field, area)).map(|a| a.1);
        let of_field = FIELD_SHADOWS.iter().find(|f| f.0 == field).map(|f| f.1);
        s.strength *= of_area.or(of_field).unwrap_or(1.0);
        if LOW_FIELDS.contains(&field) {
            s.strength *= LOW_SHADOW;
            s.ground += LOW_GROUND;
        }
        Some(s)
    }

    pub fn shade_unit(&mut self, unit: i32, on: bool) {
        if let Some(u) = self.unit_mut(unit) {
            u.shadow = on;
        }
    }

    /// Start a motion of a group: `mode` 0 plays it once and then the group's waiting motion, 1 loops it, 2 plays
    /// it once.
    pub fn start_group(&mut self, unit: i32, group: i32, motion: i32, blend: i32, mode: i32) {
        let Some(u) = self.unit_mut(unit) else { return };
        let Some(e) = usize::try_from(group).ok().and_then(|g| u.extra.get_mut(g)) else { return };
        let mode = match mode {
            0 => ExtraMode::Single,
            1 => ExtraMode::Loop,
            2 => ExtraMode::Once,
            4 => ExtraMode::Kept,
            _ => ExtraMode::Other,
        };
        (e.mode, e.pending, e.motion, e.blend) = (Some(mode), true, motion, blend);
    }

    /// Whether a group of a unit has ended its motion (or plays none).
    pub fn group_rests(&self, unit: i32, group: i32, view: &dyn SceneView) -> bool {
        let Some(&Object::Unit(i)) = self.object(unit) else { return true };
        let Some(g) = usize::try_from(group).ok().filter(|&g| g < GROUPS) else { return true };
        let e = &self.units[i].extra[g];
        !e.pending && (e.playing.is_none() || view.group_ended(unit, g))
    }

    /// The motion a group of a unit waits in.
    pub fn set_group_wait(&mut self, unit: i32, group: i32, motion: i32) {
        let group = usize::try_from(group).ok();
        if let Some(e) = self.unit_mut(unit).and_then(|u| u.extra.get_mut(group?)) {
            e.wait = motion;
        }
    }

    /// Choose the unit that speaks, and its mouth's group and motion. `now`: the mouth moves at once.
    pub fn set_lips(&mut self, unit: i32, group: i32, motion: i32, now: bool) {
        let Some(u) = self.unit_mut(unit) else { return };
        (u.lip_group, u.lip_motion) = (group.max(0) as usize, motion);
        (self.lips.unit, self.lips.speaker) = (Some(unit), Some(unit));
        if now {
            self.start_group(unit, group, motion, 0, 1);
        }
    }

    /// What messages did to the lips. `english`: voices are English.
    pub fn lip_event(&mut self, e: &LipEvent, english: bool, view: &mut dyn SceneView) {
        match e {
            LipEvent::Page => {
                let Some(id) = self.lips.speaker else { return };
                let Some((group, motion)) = self.unit_mut(id).map(|u| (u.lip_group, u.lip_motion)) else {
                    return;
                };
                self.start_group(id, group as i32, motion, 0, 1);
                self.lips.unit = Some(id);
            }
            LipEvent::Voice(id) => self.lips.voice(id, english),
            LipEvent::Stop => {
                if let Some(u) = self.lips.stop().and_then(|id| self.unit_mut(id))
                    && u.extra.get(u.lip_group).is_some_and(|e| e.mode != Some(ExtraMode::Kept))
                {
                    u.rest_group(view, u.lip_group);
                }
            }
        }
    }

    /// Put the player somewhere, turned half around as from a point.
    pub fn place_player(&mut self, pos: [f32; 3], rot: [f32; 4]) {
        let player = self.player;
        if let Some(u) = player.and_then(|id| self.unit_mut(id)) {
            (u.place.pos, u.place.rot) = (pos, quat_mul(quat_y(std::f32::consts::PI), rot));
            u.place.scale = [1.0; 3];
        }
    }

    /// Put a unit at a point.
    pub fn place_unit(&mut self, unit: i32, point: i32) {
        let place = match self.object(point) {
            Some(&Object::Point(p)) => self.objects.points[p].clone(),
            Some(Object::PlayerPlace) => match self.player_unit() {
                Some(u) => u.place.clone(),
                None => return log::warn!("unit placement: there is no player to stand at"),
            },
            _ => return log::warn!("unit placement: {point} is not a point"),
        };
        if let Some(u) = self.unit_mut(unit) {
            // Units stand turned half around from their points.
            let rot = quat_mul(quat_y(std::f32::consts::PI), place.rot);
            u.place = Placement { name: std::mem::take(&mut u.place.name), rot, ..place };
        }
    }

    pub fn show_unit(&mut self, unit: i32, shown: bool) {
        if let Some(u) = self.unit_mut(unit) {
            u.shown = shown;
        }
    }

    /// Fade a unit to `alpha` over `ticks`.
    pub fn fade_unit(&mut self, unit: i32, ticks: i32, alpha: f32) {
        // Alpha passes through a byte.
        let alpha = (alpha * OPAQUE) as i32 as f32 / OPAQUE;
        let Some(u) = self.unit_mut(unit) else { return };
        if ticks > 0 {
            u.alpha_move = Some(Move { base: [u.alpha], target: [alpha], now: -1, max: ticks });
            u.transparency = Some(u.alpha.min(1.0));
        } else {
            (u.alpha, u.alpha_move) = (alpha, None);
        }
    }

    pub fn set_wait_motion(&mut self, unit: i32, motion: i32) {
        if let Some(u) = self.unit_mut(unit) {
            u.wait_motion = motion;
        }
    }

    /// How many ticks a unit takes to blend into its waiting motion.
    pub fn set_wait_blend(&mut self, unit: i32, ticks: i32) {
        if let Some(u) = self.unit_mut(unit) {
            u.wait_blend = ticks;
        }
    }

    /// The motion a unit is in.
    pub fn motion_of(&self, unit: i32) -> i32 {
        self.units.iter().find(|u| u.id == unit).map_or(0, |u| u.motion)
    }

    /// Start a motion: `mode` 0 plays it once and then the waiting motion, 1 loops it, the others hold its end; `AT_ONCE`
    /// does without blending into it.
    pub fn start_motion(&mut self, unit: i32, motion: i32, before: i32, smooth: i32, mode: i32) {
        if let Some(u) = self.unit_mut(unit) {
            u.mode = match mode {
                0 => MotionMode::Single,
                1 => MotionMode::Loop,
                _ => MotionMode::Hold,
            };
            let blend = if mode == AT_ONCE { 0 } else { before + smooth };
            u.start = Some(MotionStart { motion, blend });
            u.scripted = true;
            u.stopped = false;
            u.doing = Doing::Motion(0);
        }
    }

    /// How fast a unit's motion plays (as it was made: 1), and the one it waits in after.
    pub fn motion_speed(&mut self, unit: i32, speed: f32, waiting: f32) {
        if let Some(u) = self.unit_mut(unit) {
            u.speeds = [speed, waiting];
        }
    }

    /// The unit's motion stops where it is, until its next motion starts.
    pub fn stop_motion(&mut self, unit: i32) {
        if let Some(u) = self.unit_mut(unit) {
            u.stopped = true;
        }
    }

    /// A held motion is let go of: the unit goes back to its waiting motion once it has ended.
    pub fn release_motion(&mut self, unit: i32) {
        if let Some(u) = self.unit_mut(unit).filter(|u| u.mode == MotionMode::Hold) {
            u.mode = MotionMode::Single;
        }
    }

    /// Walk a unit to a point, `step` tenths of a unit each tick, turning `turn` hundredths of the way.
    pub fn walk(&mut self, unit: i32, point: i32, kind: i32, step: i32, turn: i32) {
        let Some(&Object::Point(p)) = self.object(point) else {
            log::warn!("unit walk: {point} is not a point");
            return;
        };
        if !(0..=1).contains(&kind) {
            log::warn!("unit walk kind {kind} is not ported");
            return;
        }
        let to = self.objects.points[p].pos;
        if let Some(u) = self.unit_mut(unit) {
            u.doing = Doing::Walk { to, step: step as f32 * 0.1, turn: turn as f32 * 0.01 };
        }
    }

    /// Move a unit along a path, a frame each tick (`back`: from its end to its start). `along`: the path moves it
    /// (the other way, walking from one point of the path to the next, is not used by the game's scripts); `turn`:
    /// how it turns (0 and 1: not at all; 2: as the path does).
    pub fn trace(&mut self, unit: i32, path: i32, along: i32, turn: i32, back: i32) {
        let Some(&Object::Path(p)) = self.object(path) else {
            return log::warn!("unit path move: {path} is not a path");
        };
        if along != 1 || !(0..=2).contains(&turn) || !(0..=1).contains(&back) {
            return log::warn!("unit path move ({along}, {turn}, {back}) is not ported");
        }
        let mut m = PathMotion::new(p);
        if back == 1 {
            m.back = true;
            m.frame = self.objects.paths[p].last_frame();
        }
        if let Some(u) = self.unit_mut(unit) {
            u.doing = Doing::Trace(m, turn == 2);
        }
    }

    /// Turn a unit the way a point does, `turn` hundredths of the way each tick.
    pub fn turn_unit(&mut self, unit: i32, point: i32, turn: i32) {
        let Some(&Object::Point(p)) = self.object(point) else {
            return log::warn!("unit turn: {point} is not a point");
        };
        let way = flat(facing(self.objects.points[p].rot));
        if let Some(u) = self.unit_mut(unit).filter(|_| (1..=100).contains(&turn)) {
            u.doing = Doing::Turn { way, turn: turn as f32 / 100.0 };
        }
    }

    /// Whether a unit has finished what a script had it do.
    pub fn unit_rests(&mut self, unit: i32) -> bool {
        self.unit_mut(unit).is_none_or(|u| u.doing == Doing::Rest)
    }

    pub fn set_light_color(&mut self, ticks: i32, rgb: [f32; 3]) {
        self.light_color.set(ticks, rgb);
    }

    /// The light's direction (normalized; one of no length lights nothing).
    pub fn set_light_dir(&mut self, ticks: i32, dir: [f32; 3]) {
        let n = dir.iter().map(|v| v * v).sum::<f32>().sqrt();
        self.light_dir.set(ticks, if n > NO_LENGTH { dir.map(|v| v / n) } else { [0.0; 3] });
    }

    pub fn set_ambient(&mut self, ticks: i32, rgb: [f32; 3]) {
        self.ambient.set(ticks, rgb);
    }

    pub fn set_fog_color(&mut self, ticks: i32, rgb: [f32; 3]) {
        // The color is kept in bytes (more than a byte wraps around).
        self.fog_color.set(ticks, rgb.map(|v| ((v * 255.0) as i32 & 0xFF) as f32 / 255.0));
    }

    /// Maximum, minimum, near, far.
    pub fn set_fog(&mut self, ticks: i32, v: [f32; 4]) {
        self.fog.set(ticks, v);
    }

    /// An event's sky command: filter `index` in `mode`, blending over `ticks`, at full colour, not breathing.
    pub fn set_sky(&mut self, index: i32, mode: i32, ticks: i32, gradual: bool) {
        self.sky.set_breathing(0);
        self.sky.alpha = FULL_SKY;
        let index = usize::try_from(index).unwrap_or(0);
        self.sky.set(index, mode, ticks, gradual, self.map);
    }

    /// Offset the sky filter's alpha (as the event shows it), over `ticks`; `downloaded`: the downloadable story is
    /// on.
    pub fn set_sky_alpha(&mut self, ticks: i32, alpha: i32, downloaded: bool) {
        let old_share = self.sky.share;
        let (alpha, share) = sky::event_alpha(self.event, self.sky.now, alpha, downloaded);
        self.sky.share = share;
        if self.sky.offset == alpha {
            return;
        }
        if ticks == 0 {
            self.sky.set_offset(alpha);
            self.sky_move = None;
            return;
        }
        // The share of the colors changes too, unless neither is set.
        let shares = (share != 0 || !matches!(old_share, 0 | 100))
            .then(|| [old_share, share].map(|v| if v == 0 { 100 } else { v }));
        self.sky_move = Some(SkyMove { alpha: [self.sky.offset, alpha], shares, now: 0, max: ticks });
    }

    /// A cut's sky key: filter `index` in `mode` and its alpha, both changing over `ticks`.
    pub fn set_cut_sky(&mut self, index: i32, mode: i32, alpha: i32, ticks: i32, downloaded: bool) {
        let index = usize::try_from(index).unwrap_or(0);
        self.sky.set(index, mode, ticks, true, self.map);
        self.set_sky_alpha(ticks, alpha, downloaded);
    }

    /// A field's sky table row: filter, its mode, alpha and breathing, changing over `ticks` (when `gradual`).
    pub fn set_table_sky(
        &mut self,
        filter: usize,
        mode: i32,
        alpha: i32,
        breathing: i32,
        ticks: i32,
        gradual: bool,
    ) {
        let s = &mut self.sky;
        s.table_filter = filter;
        s.set_offset(alpha);
        s.set(filter, mode, ticks, gradual, self.map);
        s.set_breathing(breathing);
        s.reset_shares();
    }

    /// A battle's sky: filter `filter` in `mode` at once, its row's alpha replaced by `alpha` and its colours shown
    /// at `share`, with `breathing`.
    pub fn set_battle_sky(
        &mut self,
        filter: usize,
        mode: i32,
        row_alpha: i32,
        alpha: i32,
        share: i32,
        breathing: i32,
    ) {
        let s = &mut self.sky;
        s.table_filter = filter;
        s.set_offset(row_alpha);
        s.set_offset(alpha);
        s.set(filter, mode, 0, false, self.map);
        s.set_breathing(breathing);
        s.reset_shares();
        s.share = share;
    }

    /// Remove the sky filter from the screen (until a filter is set again).
    pub fn remove_sky_filter(&mut self) {
        self.sky.remove();
        self.sky_drawn = None;
    }

    /// An event's sky starts: its filter is hidden.
    pub fn start_event_sky(&mut self) {
        let map = self.map;
        self.sky.start_event(map);
    }

    /// An event's sky ends.
    pub fn end_event_sky(&mut self) {
        self.sky.share = 0;
        self.sky_move = None;
    }

    /// One tick of an event's sky: the gradual change, then drawing.
    pub fn event_sky(&mut self, picture: bool) {
        if let Some(m) = &mut self.sky_move {
            m.now += 1;
            let t = m.now as f32 / m.max as f32;
            let at = |[a, b]: [i32; 2]| ((b - a) as f32 * t + a as f32) as i32;
            self.sky.set_offset(at(m.alpha));
            if let Some(shares) = m.shares {
                self.sky.share = at(shares);
            }
            if m.now >= m.max {
                self.sky_move = None;
            }
        }
        self.draw_sky(picture);
    }

    /// Draw the sky filter as it stands (when one is shown).
    pub fn draw_sky(&mut self, picture: bool) {
        let map = self.map;
        if let Some(d) = self.sky.draw(map, picture) {
            self.sky_drawn = Some((d, self.sky.clone()));
        }
    }

    /// The active camera.
    pub fn camera(&self) -> Option<CameraView> {
        self.camera_at(1.0)
    }

    /// The active camera, `t` of the way from the last tick to this one, moved by the screen shake.
    pub fn camera_at(&self, t: f32) -> Option<CameraView> {
        let mut c = self.still_camera_at(t)?;
        let shift = self.quake.camera_shift();
        c.pos = std::array::from_fn(|i| c.pos[i] + shift[i]);
        Some(c)
    }

    fn still_camera_at(&self, t: f32) -> Option<CameraView> {
        if self.following {
            let f = self.follow?;
            let (eye, target) = (mix(f.eye.last, f.eye.now, t), mix(f.target.last, f.target.now, t));
            return Some(CameraView {
                name: String::new(),
                pos: eye,
                rot: looking(std::array::from_fn(|i| target[i] - eye[i])),
                scale: [1.0; 3],
                fovy: f.fovy,
            });
        }
        let i = self.camera?;
        let c = self.cameras.get(i)?;
        Some(CameraView {
            name: c.place.name.clone(),
            pos: c.place.pos,
            rot: c.place.rot,
            scale: c.place.scale,
            fovy: c.fovy,
        })
    }

    pub fn camera_name(&self) -> Option<&str> {
        self.objects.cameras.get(self.camera?).map(|c| c.place.name.as_str())
    }

    /// How the camera's image is processed.
    pub fn look(&self) -> CameraLook {
        match self.place {
            Some(_) => CameraLook { depth_of_field: self.focus, bloom: self.bloom },
            None => camera_look(self.event, self.camera_name().unwrap_or_default()),
        }
    }

    /// There is a scene to show.
    pub fn active(&self) -> bool {
        self.event != 0 || self.place.is_some()
    }

    /// Begin the scene of an area of a field.
    /// Where the scene is as its fog goes: a field's area.
    pub fn fog_place(&self) -> Option<crate::field_fog::Place> {
        let (field, area) = self.place.filter(|_| self.event == 0)?;
        Some(crate::field_fog::Place { field, area, dark: self.dark, lightoma: self.lightoma })
    }

    pub fn begin_area(&mut self, place: (i32, i32)) {
        self.begin(0);
        (self.place, self.bloom, self.map) = (Some(place), area_bloom(place), (place.0, place.1 - 1));
    }

    /// Go on with another scene's random numbers.
    pub fn take_generators(&mut self, from: &Self) {
        (self.effect_rng, self.particle_rng, self.random) = (from.effect_rng, from.particle_rng, from.random);
    }

    /// Begin an event's scene (0: end the scene).
    pub fn begin(&mut self, event: i32) {
        self.battle_shadows = None;
        // The effects' random numbers and the screen effects (kept between events by the original) run on from scene
        // to scene.
        let effects = std::mem::take(&mut self.effects);
        let sky = std::mem::take(&mut self.sky);
        let sky_drawn = self.sky_drawn.take();
        *self = Self {
            event,
            effect_rng: self.effect_rng,
            particle_rng: self.particle_rng,
            random: self.random,
            quake: self.quake,
            effects,
            sky,
            sky_move: self.sky_move,
            sky_drawn,
            map: self.map,
            blank: self.blank,
            ..Self::default()
        };
    }

    /// One tick: what moves by itself.
    pub fn tick(&mut self, view: &mut dyn SceneView) {
        self.blank &= self.camera().is_none();
        if !self.active() {
            return;
        }
        for (i, m) in self.moves.iter_mut().enumerate() {
            let Some(m) = m else { continue };
            let path = &self.objects.paths[m.path];
            let camera = &mut self.cameras[i];
            if let Some(v) = path.pos.at(m.frame) {
                camera.place.pos = v;
            }
            if let Some(v) = path.rot.rotation_at(m.frame) {
                camera.place.rot = v;
            }
            if let Some([v]) = path.fovy.at(m.frame) {
                camera.fovy = v;
            }
            m.advance(path.last_frame());
        }
        for (i, m) in self.light_moves.iter_mut().enumerate() {
            let Some(m) = m else { continue };
            let path = &self.objects.paths[m.path];
            let light = &mut self.lights[i];
            if let Some(v) = path.pos.at(m.frame) {
                light.place.pos = v;
            }
            if let Some([inside, outside, soften, bias, r, g, b, ar, ag, ab]) = path.light.at(m.frame) {
                (light.inside, light.outside, light.soften, light.bias) = (inside, outside, soften, bias);
                (light.color, light.ambient) = ([r, g, b], [ar, ag, ab]);
            }
            m.advance(path.last_frame());
        }
        for i in 0..self.part_moves.len() {
            let Some(m) = self.part_moves[i] else { continue };
            let path = &self.objects.paths[m.path];
            let (at, turn, last) = (path.pos.at(m.frame), path.rot.rotation_at(m.frame), path.last_frame());
            if let Some(m) = &mut self.part_moves[i] {
                m.advance(last);
            }
            // The model moves, and its walls with it; walls of no model move by themselves.
            let model = self.objects.collision_models.get(i).filter(|m| !m.is_empty());
            let name = model.unwrap_or(&self.objects.collision_names[i]).clone();
            if let Some(at) = at {
                self.place_part(&name, at);
            }
            if let Some(turn) = turn {
                self.turn_part(&name, turn);
            }
        }
        if let Some((id, mouth)) = self.lips.tick(1.0 / crate::GAME_TICK_HZ as f32)
            && let Some(u) = self.unit_mut(id)
        {
            u.mouth(view, mouth);
        }
        let (speech, timed) = (self.speech, self.lips.timed());
        let light = self.scene_light();
        for u in &mut self.units {
            if u.thrown.as_mut().is_some_and(|t| !t.tick(light)) {
                u.thrown = None;
            }
            u.tick(view, &self.objects.paths);
            if u.controlled.is_none() {
                u.tick_groups(view, speech, timed);
                u.tick_sounds(view, &mut self.sounds);
            }
        }
        self.light_color.step();
        self.light_dir.step_turning();
        self.ambient.step();
        self.fog_color.step();
        self.fog.step();
        if let Some(s) = &mut self.soften {
            s.step();
        }
        // The tick a camera takes over is not drawn, unless it stands where the last one did.
        self.hold = self.camera.is_none() && !(self.following && self.follow.is_some());
        let active = (self.camera, self.following);
        if active != self.last_camera {
            let at = |c: (Option<usize>, bool)| match c {
                (_, true) => self.follow.map(|f| f.eye.now),
                (c, _) => c.and_then(|c| self.cameras.get(c)).map(|c| c.place.pos),
            };
            let close = match (at(self.last_camera), at(active)) {
                (Some(a), Some(b)) => {
                    a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>().sqrt() < 0.1
                }
                _ => false,
            };
            self.hold |= !close && !CUTS_AT_ONCE.contains(&self.event);
            self.last_camera = active;
        }
        if let Some(f) = &mut self.follow {
            f.eye.settle();
            f.target.settle();
        }
        for p in self.parts.values_mut() {
            p.settle();
        }
        for c in self.units.iter_mut().filter_map(|u| u.controlled.as_mut()) {
            c.pos.settle();
            c.heading.settle();
            if let Some(m) = &mut c.mark {
                m.size.settle();
            }
        }
        let camera = self.camera_name().map(str::to_string);
        if self.following {
            self.focus = None;
        } else if let (Some(place), Some(camera)) = (self.place, &camera) {
            let row = AREA_FOCUS.iter().find(|f| f.0 == place && f.1 == self.script && f.2 == camera);
            self.focus = row.map(|f| f.3).or(self.focus);
        }
        let shadow = EVENT_SHADOWS.iter().find(|e| {
            let name = camera.as_deref().unwrap_or_default();
            e.event == self.event && (e.cameras.is_empty() || e.cameras.contains(&name))
        });
        self.camera_shadow = shadow.copied().or(self.camera_shadow);
        let stage = self.field.as_ref().map_or("", |f| f.prefab.as_str());
        self.effects.tick(self.event, camera.as_deref(), stage);
        self.draw_effects();
    }

    /// The random numbers effects draw.
    pub fn effect_rng(&mut self) -> &mut Rng {
        &mut self.effect_rng
    }

    /// Seed the effects' and the default random numbers (the original seeds them from the clock at start).
    pub fn seed_random(&mut self, t: &LocalTime) {
        self.effect_rng.seed_from_time(t);
        self.particle_rng.seed_from_time(t);
        self.random.seed_from_time(t);
    }

    /// Start the particle effect of item `id` of `event`'s pack; returns its number (0 when it cannot).
    pub fn add_particles(&mut self, event: i32, id: i32) -> i32 {
        let Some((pack, _)) = self.packs.get(&event) else {
            log::warn!("particles {id} of event {event}: its pack is not loaded");
            return 0;
        };
        let Some(d) = pack.item_by_id(id as u32).and_then(|i| pack.bytes(i)) else {
            log::warn!("event {event} has no item {id} for particles");
            return 0;
        };
        if crate::magatsuhi::is(d) {
            return match Magatsuhi::parse(d, &mut self.effect_rng) {
                Ok(m) => self.add_trails(m),
                Err(e) => {
                    log::warn!("particles {id} of event {event}: {e:#}");
                    0
                }
            };
        }
        match ParticleEffect::parse(d) {
            Ok(p) => {
                self.particle_count += 1;
                self.particles.push((self.particle_count, p));
                self.particle_count
            }
            Err(e) => {
                log::warn!("particles {id} of event {event}: {e:#}");
                0
            }
        }
    }

    /// Run a magatsuhi effect; returns its number.
    pub fn add_trails(&mut self, m: Magatsuhi) -> i32 {
        self.particle_count += 1;
        self.trails.push((self.particle_count, m));
        self.particle_count
    }

    /// String magatsuhi effect `n` between four balls, by their numbers.
    pub fn string_trails(&mut self, n: i32, balls: [i32; 4]) {
        let at = balls.map(|b| match self.object(b) {
            Some(&Object::Ball(i)) => self.objects.balls.get(i).map(|(p, r)| (p.pos, *r)),
            _ => None,
        });
        if at.contains(&None) {
            log::warn!("effect {n}: not all of {balls:?} are balls to string it between");
        }
        // (Scripts give all four or none.)
        if !at.contains(&None)
            && let Some((_, m)) = self.trails.iter_mut().find(|(k, _)| *k == n)
        {
            m.string(at);
        }
    }

    /// Likewise by the balls' names; one that is not there leaves its end as it was.
    pub fn string_trails_by_name(&mut self, n: i32, balls: [Option<&str>; 4]) {
        let find = |name: &str| self.objects.balls.iter().find(|(p, _)| p.name == name);
        let at = balls.map(|b| b.and_then(find).map(|(p, r)| (p.pos, *r)));
        if let Some((_, m)) = self.trails.iter_mut().find(|(k, _)| *k == n) {
            m.string(at);
        }
    }

    /// Magatsuhi effect `n` goes on as if long under way (others have nothing of the kind).
    pub fn begin_under_way(&mut self, n: i32) {
        let look = self.view_from().1;
        if let Some((_, m)) = self.trails.iter_mut().find(|(k, _)| *k == n) {
            m.begin_under_way(&mut self.effect_rng, look);
        }
    }

    /// The bytes of item `id` of `event`'s pack.
    pub fn pack_item(&self, event: i32, id: i32) -> Option<Vec<u8>> {
        let (pack, _) = self.packs.get(&event)?;
        pack.item_by_id(id as u32).and_then(|i| pack.bytes(i)).map(<[u8]>::to_vec)
    }

    /// Put particle effect or script effect `n` at a point of the stage.
    pub fn place_particles(&mut self, n: i32, point: i32) {
        let Some(&Object::Point(p)) = self.object(point) else {
            log::warn!("effect {n}: {point} is not a point");
            return;
        };
        let place = &self.objects.points[p];
        if let Some((_, e)) = self.particles.iter_mut().find(|(k, _)| *k == n) {
            e.place(place.pos, place.rot);
        }
        if let Some((_, m)) = self.trails.iter_mut().find(|(k, _)| *k == n) {
            m.place(place.pos, place.rot);
        }
        if let Some((_, e)) = self.script_effects.iter_mut().find(|(k, _)| *k == n) {
            (e.centre, e.rot) = (place.pos, place.rot);
        }
    }

    /// Place effect file `data` for a script, at the origin turned by `rot`; returns its number.
    pub fn add_script_effect(&mut self, name: &str, data: Vec<u8>, rot: [f32; 4]) -> i32 {
        self.particle_count += 1;
        let e = ScriptEffect { name: name.to_owned(), data, centre: [0.0; 3], rot, effect: None };
        self.script_effects.push((self.particle_count, e));
        self.particle_count
    }

    /// Start cut `cut` of script effect `n` (a cut already running starts over); `alpha` as for [`Effect::new`].
    pub fn start_script_effect(&mut self, n: i32, cut: u8, alpha: f32) {
        let Some((_, e)) = self.script_effects.iter_mut().find(|(k, _)| *k == n) else { return };
        let mut unported = HashSet::new();
        let place = (e.centre, e.rot);
        e.effect =
            Some(Effect::new(&e.name, &e.data, cut, place, alpha, &mut self.effect_rng, &mut unported));
        for k in unported {
            if self.unported_parts.insert(k) {
                crate::effects::log_unported(k);
            }
        }
    }

    /// Make what runs of script effect `n` `scale` times as large.
    pub fn scale_script_effect(&mut self, n: i32, scale: f32) {
        let e = self.script_effects.iter_mut().find(|(k, _)| *k == n);
        if let Some(e) = e.and_then(|(_, e)| e.effect.as_mut()) {
            e.set_scale(scale);
        }
    }

    /// Run particle effect `p` from now on; returns its number.
    pub fn add_particle_effect(&mut self, p: ParticleEffect) -> i32 {
        self.particle_count += 1;
        self.particles.push((self.particle_count, p));
        self.particle_count
    }

    /// Run particle effect `effect` of the area at `pos` turned by `rot`, drawn `toward_camera` units toward the camera;
    /// returns its index.
    pub fn add_area_particles(
        &mut self,
        effect: AreaEffect,
        pos: [f32; 3],
        rot: [f32; 4],
        toward_camera: f32,
    ) -> usize {
        let p = AreaParticles { effect, base: pos, pos, rot, toward_camera, shown: true };
        self.area_particles.push(p);
        self.area_particles.len() - 1
    }

    /// Show frame-animated picture `b` of the area at `pos`, drawn `toward_camera` units toward the camera; returns its
    /// index.
    pub fn add_area_picture(&mut self, b: FrameBillboard, pos: [f32; 3], toward_camera: f32) -> usize {
        self.area_pictures.push(AreaPicture { b, base: pos, pos, toward_camera, shown: true });
        self.area_pictures.len() - 1
    }

    /// Show or hide the area's frame-animated picture `i` (hidden ones stand still), and switch it to animation `n`.
    pub fn show_area_picture(&mut self, i: usize, shown: bool, animation: Option<usize>) {
        let Some(p) = self.area_pictures.get_mut(i) else { return };
        p.shown = shown;
        if let Some(n) = animation.filter(|&n| n != p.b.number())
            && let Err(e) = p.b.set_number(n)
        {
            log::warn!("area picture animation {n}: {e:#}");
        }
    }

    /// Show or hide the area's particle effect `i` (hidden ones stand still).
    pub fn show_area_particles(&mut self, i: usize, shown: bool) {
        if let Some(p) = self.area_particles.get_mut(i) {
            p.shown = shown;
        }
    }

    /// Run flash shape `f` from now on; returns its number.
    pub fn add_flash(&mut self, f: FlashShape) -> i32 {
        self.particle_count += 1;
        self.flashes.push((self.particle_count, f));
        self.particle_count
    }

    /// Particle effect `n` runs out.
    pub fn end_effect_loop(&mut self, n: i32) {
        if let Some((_, e)) = self.particles.iter_mut().find(|(k, _)| *k == n) {
            e.end_loop();
        }
        if let Some((_, m)) = self.trails.iter_mut().find(|(k, _)| *k == n) {
            m.end_loop();
        }
    }

    /// Put effect `n` at `pos` (one that goes with an object: that far from it).
    pub fn put_effect(&mut self, n: i32, pos: [f32; 3]) {
        if let Some(l) = self.effect_links.iter_mut().find(|l| l.0 == n) {
            l.2 = pos;
        } else {
            self.set_effect_place(n, pos, None);
        }
    }

    fn set_effect_place(&mut self, n: i32, pos: [f32; 3], rot: Option<[f32; 4]>) {
        if let Some((_, e)) = self.particles.iter_mut().find(|(k, _)| *k == n) {
            match rot {
                Some(r) => e.place(pos, r),
                None => e.put(pos),
            }
        }
        if let Some((_, m)) = self.trails.iter_mut().find(|(k, _)| *k == n) {
            match rot {
                Some(r) => m.place(pos, r),
                None => m.put(pos),
            }
        }
        if let Some((_, e)) = self.script_effects.iter_mut().find(|(k, _)| *k == n) {
            (e.centre, e.rot) = (pos, rot.unwrap_or(e.rot));
        }
    }

    /// Effect `n` goes with an object from now on.
    pub fn link_effect(&mut self, n: i32, object: i32) {
        self.effect_links.retain(|l| l.0 != n);
        if self.object_place(object).is_some() {
            self.effect_links.push((n, object, [0.0; 3]));
        } else {
            log::warn!("effect {n}: there is no object {object} to go with");
        }
    }

    /// Where an object is.
    fn object_place(&self, id: i32) -> Option<([f32; 3], [f32; 4])> {
        let p = match self.object(id)? {
            Object::Unit(i) => &self.units.get(*i)?.place,
            Object::Camera(i) => &self.cameras.get(*i)?.place,
            Object::Point(i) => self.objects.points.get(*i)?,
            _ => return None,
        };
        Some((p.pos, p.rot))
    }

    /// The effects that go with objects follow them.
    fn follow_objects(&mut self) {
        for (n, object, off) in self.effect_links.clone() {
            if let Some((pos, rot)) = self.object_place(object) {
                let off = turned(rot, off);
                self.set_effect_place(n, std::array::from_fn(|i| pos[i] + off[i]), Some(rot));
            }
        }
    }

    /// The picture stands still for `ticks`.
    pub fn stop_picture(&mut self, ticks: i32) {
        self.stopped = ticks.max(1);
    }

    /// Whether the picture stands still this tick.
    pub fn picture_stopped(&mut self) -> bool {
        self.stopped = (self.stopped - 1).max(-1);
        self.stopped >= 0
    }

    /// Change the light and ambient colour on a unit over `ticks`, or the way its light shines.
    pub fn change_unit_light(&mut self, unit: i32, ticks: i32, colors: [[f32; 3]; 2]) {
        let to = self.unit_light_now(unit);
        self.throw_light(unit, ticks, (colors[0], colors[1], to.2));
    }

    pub fn change_unit_light_dir(&mut self, unit: i32, ticks: i32, dir: [f32; 3]) {
        let to = self.unit_light_now(unit);
        self.throw_light(unit, ticks, (to.0, to.1, normalized(dir)));
    }

    /// What the light on a unit is, or is changing to.
    fn unit_light_now(&mut self, unit: i32) -> LightLook {
        let scene = self.scene_light();
        self.unit_mut(unit).and_then(|u| u.thrown).map_or(scene, |t| t.to.unwrap_or(t.now))
    }

    /// Whether particle effect `n` still goes on.
    pub fn particle_effect_lasts(&self, n: i32) -> bool {
        self.particles.iter().any(|(k, p)| *k == n && p.lasts())
    }

    /// Particle effect `n` is at `pos` now.
    pub fn put_particle_effect(&mut self, n: i32, pos: [f32; 3]) {
        if let Some((_, p)) = self.particles.iter_mut().find(|(k, _)| *k == n) {
            p.place(pos, [0.0, 0.0, 0.0, 1.0]);
        }
    }

    /// Remove particle effect, script effect or flash shape `n`.
    pub fn remove_effect_object(&mut self, n: i32) {
        self.particles.retain(|(k, _)| *k != n);
        self.trails.retain(|(k, _)| *k != n);
        self.flashes.retain(|(k, _)| *k != n);
        self.script_effects.retain(|(k, _)| *k != n);
        self.effect_links.retain(|l| l.0 != n);
    }

    /// Place an effect; returns its number.
    pub fn add_effect(&mut self, e: Effect) -> u32 {
        self.effect_count += 1;
        self.effects_placed.push((self.effect_count, e));
        self.effect_count
    }

    /// Placed effect `id`, while it lasts.
    pub fn effect_mut(&mut self, id: u32) -> Option<&mut Effect> {
        self.effects_placed.iter_mut().find(|e| e.0 == id).map(|e| &mut e.1)
    }

    /// Where the camera stands, and the way from it to what it looks at.
    pub fn view_from(&self) -> ([f32; 3], [f32; 3]) {
        let way = |c: &CameraView| {
            let f = turned([-c.rot[0], c.rot[1], -c.rot[2], c.rot[3]], [0.0, 0.0, 1.0]);
            [f[0], -f[1], f[2]]
        };
        self.camera().map_or(([0.0; 3], [0.0, 0.0, 1.0]), |c| (c.pos, way(&c)))
    }

    /// The random numbers effects are made with.
    pub fn effect_random(&mut self) -> &mut Rng {
        &mut self.effect_rng
    }

    pub fn remove_effect(&mut self, id: u32) {
        self.effects_placed.retain(|e| e.0 != id);
    }

    /// A point of the stage, by name.
    pub fn point(&self, name: &str) -> Option<&Placement> {
        self.objects.points.iter().find(|p| p.name == name)
    }

    fn draw_effects(&mut self) {
        self.follow_objects();
        self.sprite_batches.clear();
        self.effect_meshes.clear();
        self.effect_meshes.extend_from_slice(&self.board);
        self.effect_models.clear();
        // From the camera to what it looks at: its forward way as drawn (the view turns by (x, -y, z, w), `turned`
        // by the inverse of its rotation), back in the original's axes (y down).
        let way = self.camera().map_or([0.0, 0.0, 1.0], |c| {
            let f = turned([-c.rot[0], c.rot[1], -c.rot[2], c.rot[3]], [0.0, 0.0, 1.0]);
            [f[0], -f[1], f[2]]
        });
        for (_, p) in &mut self.particles {
            let rngs = (&mut self.effect_rng, &mut self.particle_rng);
            self.sprite_batches.extend(p.draw(rngs, way, &mut self.effect_meshes));
        }
        for (_, m) in &mut self.trails {
            self.sprite_batches.push(m.draw(&mut self.effect_rng, way));
        }
        for (_, f) in &mut self.flashes {
            self.effect_meshes.extend(f.draw(&mut self.effect_rng, way));
        }
        let eye = self.camera().map(|c| c.pos);
        for p in &mut self.area_particles {
            p.effect.place(p.pos, p.rot);
            // The place drawn next tick: drawn toward the camera as it stands now.
            if p.toward_camera != 0.0
                && let Some(eye) = eye
            {
                let away = normalized_xyz(std::array::from_fn(|i| p.base[i] - eye[i]));
                p.pos = std::array::from_fn(|i| p.base[i] - away[i] * p.toward_camera);
            }
            if p.shown {
                match &mut p.effect {
                    AreaEffect::Particles(e) => {
                        let rngs = (&mut self.effect_rng, &mut self.particle_rng);
                        self.sprite_batches.extend(e.draw(rngs, way, &mut self.effect_meshes));
                    }
                    AreaEffect::Rings(r) => r.draw(&mut self.effect_rng, &mut self.effect_meshes),
                    AreaEffect::Magatsuhi(m) => self.sprite_batches.push(m.draw(&mut self.effect_rng, way)),
                }
            }
        }
        for p in &mut self.area_pictures {
            let at = p.pos;
            if p.toward_camera != 0.0
                && let Some(eye) = eye
            {
                let away = normalized_xyz(std::array::from_fn(|i| p.base[i] - eye[i]));
                p.pos = std::array::from_fn(|i| p.base[i] - away[i] * p.toward_camera);
            }
            if p.shown {
                self.sprite_batches.extend(p.b.draw(at));
            }
        }
        if self.effects_placed.is_empty() && self.script_effects.is_empty() {
            return;
        }
        let mut screen = crate::effect_screens::Overlay::default();
        let (pos, look) = self.view_from();
        let eye = crate::effect_screens::Eye { pos, look, fovy: self.camera().map_or(0.0, |c| c.fovy) };
        let rngs = (&mut self.effect_rng, &mut self.particle_rng);
        for (id, e) in &mut self.effects_placed {
            let from = self.effect_models.len();
            e.draw(
                (&mut *rngs.0, &mut *rngs.1),
                way,
                &mut self.effect_meshes,
                &mut self.sprite_batches,
                (&eye, &mut screen, &mut self.effect_models),
            );
            self.effect_models[from..].iter_mut().for_each(|m| m.key.0 = *id);
        }
        // A script effect follows its place each tick.
        for (_, s) in &mut self.script_effects {
            if let Some(e) = &mut s.effect {
                e.place_at(s.centre, s.rot);
                e.draw(
                    (&mut *rngs.0, &mut *rngs.1),
                    way,
                    &mut self.effect_meshes,
                    &mut self.sprite_batches,
                    (&eye, &mut screen, &mut self.effect_models),
                );
            }
        }
        self.light_swings |= screen.swing;
        self.effects.overlay(&screen);
    }
}

/// A frame-animated picture the area placed: its point's place, where it is drawn (toward the camera from there, one
/// tick late), how far, and whether its group shows it.
#[derive(Clone, Debug, PartialEq)]
struct AreaPicture {
    b: FrameBillboard,
    base: [f32; 3],
    pos: [f32; 3],
    toward_camera: f32,
    shown: bool,
}

/// An effect file the area placed at a point: particles or polygon rings.
#[derive(Clone, Debug, PartialEq)]
pub enum AreaEffect {
    Particles(Box<ParticleEffect>),
    Rings(PolygonRings),
    Magatsuhi(Magatsuhi),
}

impl AreaEffect {
    fn place(&mut self, pos: [f32; 3], rot: [f32; 4]) {
        match self {
            Self::Particles(e) => e.place(pos, rot),
            Self::Rings(r) => r.place(pos, rot),
            Self::Magatsuhi(m) => m.place(pos, rot),
        }
    }
}

/// A particle effect the area placed: its point's place, where it is drawn (toward the camera from there), how far, and
/// whether its group shows it.
#[derive(Clone, Debug, PartialEq)]
struct AreaParticles {
    effect: AreaEffect,
    base: [f32; 3],
    pos: [f32; 3],
    rot: [f32; 4],
    toward_camera: f32,
    shown: bool,
}

/// An effect file a script placed: its data, where it stands, and the cut it runs once started.
#[derive(Clone, Debug, PartialEq)]
struct ScriptEffect {
    name: String,
    data: Vec<u8>,
    centre: [f32; 3],
    rot: [f32; 4],
    effect: Option<Effect>,
}

impl Unit {
    /// The way it faces (degrees).
    pub fn heading(&self) -> f32 {
        heading_of(self.place.rot)
    }

    /// The way it faces, across the ground.
    pub fn way(&self) -> [f32; 3] {
        flat(facing(self.place.rot))
    }

    /// Stand at `pos`, facing `heading` degrees.
    pub fn stand(&mut self, pos: [f32; 3], heading: f32) {
        self.place.pos = pos;
        self.place.rot = quat_y(heading.to_radians());
    }

    /// Whether a script has set its motion since the last call.
    pub fn take_scripted(&mut self) -> bool {
        std::mem::take(&mut self.scripted)
    }

    /// The motion it is in.
    pub fn motion(&self) -> i32 {
        self.motion
    }

    /// Its motion is changed from outside.
    pub fn set_motion(&mut self, motion: i32) {
        (self.motion, self.mode, self.start) = (motion, MotionMode::Loop, None);
    }

    fn tick(&mut self, view: &mut dyn SceneView, paths: &[FieldPath]) {
        if let Some(c) = &mut self.light_change {
            c.now += 1;
            if c.now >= c.max {
                if c.leaving {
                    self.placed_light = None;
                }
                self.light_change = None;
            }
        }
        if let Some(m) = &mut self.alpha_move {
            let (v, done) = m.step();
            self.alpha = v[0];
            self.transparency = Some(self.alpha.clamp(0.0, 1.0));
            if done {
                self.alpha_move = None;
                // A unit that is still visible goes back to its own materials.
                if self.alpha != 0.0 {
                    self.transparency = None;
                }
            }
        }
        if let Some(m) = &mut self.color_move {
            let (v, done) = m.step();
            self.model_color = v.map(color_byte);
            self.color = Some(self.model_color);
            if done {
                self.color_move = None;
            }
        }
        if self.controlled.is_some() || self.posed {
            return;
        }
        view.stop_motion(self.id, self.stopped);
        if self.stopped {
            return;
        }
        match &mut self.doing {
            Doing::Walk { to, step, turn } => {
                let (to, step, turn) = (*to, *step, *turn);
                let p = self.place.pos;
                let way = [to[0] - p[0], 0.0, to[2] - p[2]];
                if (way[0] * way[0] + way[2] * way[2]).sqrt() > ARRIVED {
                    self.walk(view, way, step, turn);
                    return;
                }
                self.doing = Doing::Rest;
            }
            Doing::Turn { way, turn } => {
                let (way, turn) = (*way, *turn);
                if self.turn_towards(way, turn) {
                    self.doing = Doing::Rest;
                }
            }
            Doing::Trace(m, turns) => {
                let (mut m, turns) = (*m, *turns);
                let Some(path) = paths.get(m.path) else {
                    self.doing = Doing::Rest;
                    return;
                };
                let last = path.last_frame();
                if !m.arrived(last) {
                    self.keep_moving(view);
                    m.advance(last);
                    if let Some(at) = path.pos.at(m.frame) {
                        self.place.pos = at;
                    }
                    if turns {
                        // As at a point: half around from the path's own turn.
                        let way = path.rot.rotation_at(m.frame).unwrap_or([0.0, 0.0, 0.0, 1.0]);
                        self.place.rot = quat_mul(quat_y(std::f32::consts::PI), way);
                    }
                    self.doing = Doing::Trace(m, turns);
                    return;
                }
                self.doing = Doing::Rest;
            }
            Doing::Motion(ticks) => {
                *ticks += 1;
                if *ticks > 1 && self.start.is_none() && view.motion_ended(self.id) {
                    self.doing = Doing::Rest;
                }
            }
            Doing::Rest => {}
        }
        if let Some(s) = self.start.take() {
            self.motion = s.motion;
            view.motion_speed(self.id, self.speeds[0]);
            view.play_motion(self.id, s.motion, s.blend as f32 / crate::GAME_TICK_HZ as f32);
        } else if view.motion_ended(self.id) {
            let (next, blend) = match self.mode {
                MotionMode::Hold => return,
                MotionMode::Single if self.motion != self.wait_motion => (self.wait_motion, self.wait_blend),
                _ => (self.motion, 0),
            };
            if next != self.motion {
                view.motion_speed(self.id, self.speeds[1]);
            }
            self.motion = next;
            view.play_motion(self.id, next, blend as f32 / crate::GAME_TICK_HZ as f32);
        }
    }
}

impl Unit {
    /// The light of the scene as the unit takes it: its color and the ambient color.
    fn colors(&self, light: [f32; 3], ambient: [f32; 3]) -> ([f32; 3], [f32; 3]) {
        if self.own_colors { ([UNIT_LIGHT; 3], [UNIT_AMBIENT; 3]) } else { (light, ambient) }
    }

    /// The mouth begins to move or comes to rest.
    fn mouth(&mut self, view: &mut dyn SceneView, mouth: Mouth) {
        let group = self.lip_group;
        let Some(e) = self.extra.get_mut(group) else { return };
        match mouth {
            Mouth::Moves if !matches!(e.mode, Some(ExtraMode::Single | ExtraMode::Kept)) => {
                e.playing = Some((e.motion, true));
                view.play_group(self.id, group, Some(e.motion), e.blend as f32 / crate::GAME_TICK_HZ as f32);
            }
            _ => self.rest_group(view, group),
        }
    }

    /// A group goes back to the state it starts with.
    fn rest_group(&mut self, view: &mut dyn SceneView, group: usize) {
        if let Some(e) = self.extra.get_mut(group)
            && e.playing.take().is_some()
        {
            view.play_group(self.id, group, None, 0.0);
        }
    }

    /// One tick of the groups besides the body's.
    fn tick_groups(&mut self, view: &mut dyn SceneView, speech: Speech, timed: bool) {
        for g in 1..GROUPS {
            let Some(mode) = self.extra[g].mode else { continue };
            let lips = g == self.lip_group && !matches!(mode, ExtraMode::Single | ExtraMode::Kept);
            if self.extra[g].pending && (!lips || speech.voice) {
                let e = &mut self.extra[g];
                e.pending = false;
                e.playing = Some((e.motion, mode == ExtraMode::Loop));
                let blend = e.blend as f32 / crate::GAME_TICK_HZ as f32;
                view.play_group(self.id, g, Some(e.motion), blend);
            }
            if lips && !timed && !speech.speaking {
                self.rest_group(view, g);
            }
            let Some((motion, again)) = self.extra[g].playing else { continue };
            if view.group_ended(self.id, g) {
                if mode == ExtraMode::Single {
                    let wait = self.extra[g].wait;
                    self.extra[g].playing = Some((wait, true));
                    view.play_group(self.id, g, Some(wait), 0.0);
                } else if again {
                    view.play_group(self.id, g, Some(motion), 0.0);
                }
            }
        }
    }

    /// The sounds of the motion it is in.
    fn tick_sounds(&mut self, view: &dyn SceneView, out: &mut Vec<i32>) {
        if self.sounds.iter().all(|s| s.motion != self.motion || s.played) {
            return;
        }
        let Some(frame) = view.motion_frame(self.id, self.motion) else { return };
        for s in self.sounds.iter_mut().filter(|s| s.motion == self.motion && !s.played) {
            if s.frame - 1 <= frame {
                s.played = true;
                out.push(s.sound);
            }
        }
    }
}

impl Unit {
    /// One tick of walking.
    fn walk(&mut self, view: &mut dyn SceneView, way: [f32; 3], step: f32, turn: f32) {
        self.keep_moving(view);
        let to = flat(way);
        self.turn_towards(to, turn);
        let dir = if turn == 0.0 { to } else { facing(self.place.rot) };
        for (p, d) in self.place.pos.iter_mut().zip(dir) {
            *p += d * step;
        }
    }

    /// While it moves: the motion a script started begins, and the one it is in goes on.
    fn keep_moving(&mut self, view: &mut dyn SceneView) {
        if let Some(s) = self.start.filter(|s| s.motion != self.motion) {
            self.motion = s.motion;
            view.play_motion(self.id, s.motion, s.blend as f32 / crate::GAME_TICK_HZ as f32);
        } else if self.start.is_none() && view.motion_ended(self.id) {
            view.play_motion(self.id, self.motion, 0.0);
        }
    }

    /// Turn part of the way to a direction. Whether it faces that way already.
    fn turn_towards(&mut self, to: [f32; 3], turn: f32) -> bool {
        let face = flat(facing(self.place.rot));
        let dot = face[0] * to[0] + face[2] * to[2];
        if dot >= FACING {
            return true;
        }
        // Around the vertical axis.
        let side = face[0] * to[2] - face[2] * to[0];
        let angle = (dot.clamp(-1.0, 1.0).acos() * turn).min(MAX_TURN).copysign(side);
        self.place.rot = quat_mul(quat_y(angle), self.place.rot);
        false
    }
}

/// A color channel as the original keeps it: in a byte, 128 being 1.
fn color_byte(v: f32) -> f32 {
    ((v * 128.0) as i32 & 0xFF) as f32 / 128.0
}

/// Where the light of a shadow shines from, `back` along its way (x, z) from a caster at `p`.
fn shadow_from(p: [f32; 3], way: [f32; 2], back: f32) -> [f32; 3] {
    [(p[0] - way[0] * back) / 100.0, (SHADOW_UP - p[1]) / 100.0, (p[2] - way[1] * back) / 100.0]
}

const FIRST_BATTLE_STAGE: i32 = 200;
const FIRST_EVENT_STAGE: i32 = 500;
/// The events that have no list: some bosses', and those of fountains, shops and terminals.
const NO_LIST: [std::ops::RangeInclusive<i32>; 2] = [740..=750, 801..=806];

/// Load an event's pack and asset list. `english`: voices are English.
pub fn load_pack<C: SceneHost + ?Sized>(ctx: &mut C, event: i32, english: bool) {
    let bundle = format!("e{event:03}");
    let file = |ctx: &mut C, name: &str| ctx.scene_file(&bundle, &format!("dds3data/event/{bundle}/{name}"));
    let pack = match file(ctx, &format!("{bundle}.be.bytes")).map(EventPack::parse) {
        Some(Ok(p)) => p,
        Some(Err(e)) => return log::error!("event pack {event}: {e:#}"),
        None => return log::error!("event pack {event} not found"),
    };
    let list = if NO_LIST.iter().any(|r| r.contains(&event)) {
        None
    } else {
        file(ctx, &format!("{bundle}list.bytes"))
    };
    let list = list.map(|d| parse_list(&d)).unwrap_or_default();
    if list.iter().any(|e| e.kind == LIST_LIPS) {
        let name = format!("{bundle}kuti{}.bytes", if english { "_e" } else { "" });
        if let Some(d) = file(ctx, &name) {
            ctx.scene().lips.set_times(parse_times(&d));
        }
    }
    ctx.scene().packs.insert(event, (pack, list));
}

/// The model of a stage in the bundle of its field's number: fields, battle stages and event stages have folders of
/// their own.
fn own_stage(prefab: &str) -> Option<FieldModel> {
    let bundle = prefab.split_once('_')?.0.to_string();
    let kind = match bundle.strip_prefix('f')?.parse::<i32>().ok()? {
        ..FIRST_BATTLE_STAGE => 'f',
        FIRST_BATTLE_STAGE..FIRST_EVENT_STAGE => 'b',
        _ => 'e',
    };
    let dir = format!("field/{kind}/{bundle}");
    Some(FieldModel { bundle, dir, prefab: prefab.to_string() })
}

/// Show the field `id` of an event's pack and place its objects.
pub fn load_field<C: SceneHost + ?Sized>(ctx: &mut C, event: i32, id: i32) {
    let scene = ctx.scene();
    let Some((pack, list)) = scene.packs.get(&event) else {
        return log::error!("field of event {event}: its pack is not loaded");
    };
    let objects = pack
        .items
        .iter()
        .find(|i| i.kind == PACK_FIELD_OBJECTS)
        .and_then(|i| pack.bytes(i))
        .map(FieldObjects::parse);
    let objects = match objects {
        Some(Ok(o)) => o,
        Some(Err(e)) => return log::error!("field {id} of event {event}: {e:#}"),
        None => return log::error!("event {event} has no field objects"),
    };
    let lights = pack.items.iter().find(|i| i.kind == PACK_FIELD_MODEL).and_then(|i| pack.bytes(i));
    let objects = with_balls(objects, lights.unwrap_or_default());
    let lights = match lights.map(parse_lights) {
        Some(Ok(l)) => l,
        Some(Err(e)) => return log::error!("field {id} of event {event}: {e:#}"),
        None => Default::default(),
    };
    let field = match list.iter().find(|e| e.kind == LIST_FIELD).cloned() {
        Some(e) => FieldModel { bundle: e.bundle, dir: e.dir, prefab: e.prefab },
        // An event without a list: the pack says which field and area.
        None => {
            let number = pack.items.iter().find(|i| i.kind == PACK_FIELD_NUMBER).and_then(|i| pack.bytes(i));
            let word = |o: usize| Some(i32::from_le_bytes(number?.get(o..o + 4)?.try_into().ok()?));
            match word(0).zip(word(4)).and_then(|(f, a)| own_stage(&format!("f{f:03}_{a:03}"))) {
                Some(f) => f,
                None => {
                    let kinds: Vec<_> = pack.items.iter().map(|i| i.kind).collect();
                    return log::error!("event {event} lists no field ({kinds:?})");
                }
            }
        }
    };
    // The stage's field and area (from 1) are in its name.
    let map = field.prefab.strip_prefix('f').and_then(|n| n.split_once('_'));
    if let Some((Ok(f), Ok(a))) = map.map(|(f, a)| (f.parse::<i32>(), a.parse::<i32>())) {
        ctx.scene().map = (f, a - 1);
    }
    show_stage(ctx, event, objects, lights, field);
}

/// Show the stage of field `field`, area `area` (from 1) in place of the scene, when it isn't there already.
pub fn load_numbered_stage<C: SceneHost + ?Sized>(ctx: &mut C, field: i32, area: i32) {
    let name = format!("f{field:03}_{area:03}");
    if ctx.scene().map == (field, area - 1) {
        return;
    }
    let Some(model) = own_stage(&name) else { return log::error!("there is no stage {name}") };
    let file = format!("dds3data/fld/{}/{name}.f2.bytes", model.dir.trim_start_matches("field/"));
    let objects = match ctx.scene_file(&model.bundle, &file).map(|d| FieldObjects::parse(&d)) {
        Some(Ok(o)) => o,
        Some(Err(e)) => return log::error!("objects of stage {name}: {e:#}"),
        None => return log::error!("stage {name} has no objects ({file})"),
    };
    let scene = ctx.scene();
    scene.begin_area((field, area - 1));
    place_area(ctx, objects, model);
}

/// Show the stage `prefab` an event lists, with its objects and lights (from their files).
pub fn load_stage<C: SceneHost + ?Sized>(
    ctx: &mut C,
    event: i32,
    prefab: &str,
    objects: &[u8],
    lights: &[u8],
) {
    let entry = ctx.scene().packs.get(&event).and_then(|(_, list)| {
        list.iter().find(|e| e.kind == LIST_FIELD && e.prefab.eq_ignore_ascii_case(prefab)).cloned()
    });
    let field = entry.map(|e| FieldModel { bundle: e.bundle, dir: e.dir, prefab: e.prefab });
    let Some(field) = field.or_else(|| own_stage(prefab)) else {
        return log::error!("event {event} lists no stage {prefab}");
    };
    let objects = match FieldObjects::parse(objects) {
        Ok(o) => o,
        Err(e) => return log::error!("stage {prefab}: {e:#}"),
    };
    let objects = with_balls(objects, lights);
    let lights = match parse_lights(lights) {
        Ok(l) => l,
        Err(e) => return log::error!("stage {prefab}: {e:#}"),
    };
    show_stage(ctx, event, objects, lights, field);
}

/// A stage's objects with the balls of its model file.
fn with_balls(mut objects: FieldObjects, model: &[u8]) -> FieldObjects {
    if !model.is_empty() {
        match crate::scene_files::parse_balls(model) {
            Ok(b) => objects.balls = b,
            Err(e) => log::error!("the stage's balls: {e:#}"),
        }
    }
    objects
}

fn show_stage<C: SceneHost + ?Sized>(
    ctx: &mut C,
    event: i32,
    objects: FieldObjects,
    (mut lights, paths): (Vec<FieldLight>, Vec<FieldPath>),
    field: FieldModel,
) {
    place_area(ctx, objects, field);
    let scene = ctx.scene();
    for l in &mut lights {
        if SWAPPED_LIGHTS.contains(&(event, l.place.name.as_str())) {
            std::mem::swap(&mut l.color, &mut l.ambient);
        }
    }
    for (i, l) in lights.iter().enumerate() {
        scene.add_object(&l.place.name, Object::Light(i));
    }
    scene.light_moves = vec![None; lights.len()];
    scene.lights = lights;
    for p in paths {
        scene.add_object(&p.name, Object::Path(scene.objects.paths.len()));
        scene.objects.paths.push(p);
    }
}

/// Show a field's model and place its objects.
pub fn place_area<C: SceneHost + ?Sized>(ctx: &mut C, objects: FieldObjects, field: FieldModel) {
    let scene = ctx.scene();
    for (i, c) in objects.cameras.iter().enumerate() {
        scene.next_id += 1;
        scene.ids.push((scene.next_id, c.place.name.clone(), Object::Camera(i)));
    }
    for (i, p) in objects.paths.iter().enumerate() {
        scene.add_object(&p.name, Object::Path(i));
    }
    for (i, p) in objects.points.iter().enumerate() {
        scene.add_object(&p.name, Object::Point(i));
    }
    for (i, (p, _)) in objects.balls.iter().enumerate() {
        scene.add_object(&p.name, Object::Ball(i));
    }
    for (i, n) in objects.collision_names.iter().enumerate() {
        scene.add_object(n, Object::Part(i));
    }
    scene.add_object(PLAYER_PLACE, Object::PlayerPlace);
    scene.cameras = objects.cameras.clone();
    scene.part_moves = vec![None; objects.collision_names.len()];
    scene.parts.clear();
    scene.part_turns.clear();
    scene.moves = vec![None; objects.cameras.len()];
    scene.objects = objects;
    let (scene, view) = ctx.scene_view();
    view.show_field(&field);
    scene.field = Some(field);
}

/// Whether event `event`'s pack (loaded) has item `id`.
pub fn pack_has<C: SceneHost + ?Sized>(ctx: &mut C, event: i32, id: i32) -> bool {
    let scene = ctx.scene();
    let found = scene.packs.get(&event).and_then(|(p, _)| p.item_by_id(id as u32)).is_some();
    if !found {
        log::warn!("event {event} has no picture {id}");
    }
    found
}

/// Remove the field.
pub fn clear_field<C: SceneHost + ?Sized>(ctx: &mut C) {
    let (scene, view) = ctx.scene_view();
    view.hide_field();
    scene.field = None;
    scene.camera = None;
    scene.following = false;
    // The field's objects go with it.
    scene.ids.retain(|(_, _, o)| matches!(o, Object::Unit(_)));
    (scene.moves, scene.light_moves, scene.part_moves) = (Vec::new(), Vec::new(), Vec::new());
    (scene.cameras, scene.lights) = (Vec::new(), Vec::new());
    scene.objects = FieldObjects::default();
    // Effects are objects of the stage too.
    scene.effects_placed.clear();
    scene.effect_meshes.clear();
    scene.effect_models.clear();
    scene.particles.clear();
    scene.trails.clear();
    scene.area_particles.clear();
    scene.area_pictures.clear();
    scene.flashes.clear();
    scene.sprite_batches.clear();
}

/// Remove the units and the field.
pub fn clear<C: SceneHost + ?Sized>(ctx: &mut C) {
    let (scene, view) = ctx.scene_view();
    for u in &mut scene.units {
        view.remove_unit(u.id);
        u.shown = false;
    }
    scene.ids.retain(|(_, _, o)| !matches!(o, Object::Unit(_)));
    clear_field(ctx);
}

/// Add unit `id` of an event's pack. Returns its script id, or -1.
pub fn add_unit<C: SceneHost + ?Sized>(ctx: &mut C, event: i32, id: i32) -> i32 {
    let (scene, view) = ctx.scene_view();
    let Some((pack, _)) = scene.packs.get(&event) else {
        log::error!("unit {id} of event {event}: its pack is not loaded");
        return -1;
    };
    let name = pack.item(PACK_UNIT, id as u32).map(|i| i.name.as_str());
    let Some((bundle, dir, prefab)) = name.and_then(|n| event_model(event, n)) else {
        log::warn!("event {event} has no model for unit {id}");
        return -1;
    };
    let sounds: Vec<MotionSound> = pack
        .motion_sounds(id as u32)
        .into_iter()
        .map(|(motion, frame, sound)| MotionSound { motion, frame, sound, played: false })
        .collect();
    let unit = place_model(scene, view, bundle, dir, prefab);
    if let Some(u) = scene.unit_mut(unit) {
        u.sounds = sounds;
    }
    unit
}

/// Add the unit `name` of an event's asset list at the origin, held in motion 0 for posing. Returns its script id,
/// or -1.
pub fn add_named_unit<C: SceneHost + ?Sized>(ctx: &mut C, event: i32, name: &str) -> i32 {
    let Some((bundle, dir, prefab)) = event_model(event, name) else {
        log::warn!("event {event} has no model for {name}");
        return -1;
    };
    let (scene, view) = ctx.scene_view();
    let id = place_model(scene, view, bundle, dir, prefab);
    view.play_motion(id, 0, 0.0);
    if let Some(u) = scene.unit_mut(id) {
        u.posed = true;
    }
    id
}

/// Hold a posed unit's motion at `seconds`.
pub fn pose_unit<C: SceneHost + ?Sized>(ctx: &mut C, id: i32, seconds: f32) {
    let (_, view) = ctx.scene_view();
    view.pose_motion(id, seconds);
}

/// Add a unit with the given model at the origin. Returns its script id.
fn place_model(
    scene: &mut SceneState,
    view: &mut dyn SceneView,
    bundle: String,
    dir: String,
    prefab: String,
) -> i32 {
    let at = scene.units.len();
    let script_id = scene.add_object(&prefab, Object::Unit(at));
    let unit = Unit {
        id: script_id,
        place: Placement { name: prefab.clone(), pos: [0.0; 3], rot: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3] },
        shown: true,
        half_turn: true,
        transparency: None,
        ripple: 0.0,
        casts: Casts::First,
        alpha: 1.0,
        alpha_move: None,
        model_color: MODEL_COLOR,
        color_move: None,
        color: None,
        start: None,
        motion: 0,
        mode: MotionMode::Loop,
        wait_motion: 0,
        wait_blend: WAIT_SMOOTH,
        doing: Doing::Rest,
        scripted: false,
        stopped: false,
        speeds: [1.0; 2],
        controlled: None,
        light: None,
        own_colors: false,
        thrown: None,
        placed_light: None,
        light_change: None,
        posed: false,
        shadow: false,
        extra: [Extra::default(); GROUPS],
        lip_group: 0,
        lip_motion: 0,
        sounds: Vec::new(),
        bundle,
        dir,
        prefab,
    };
    view.add_unit(&unit);
    scene.units.push(unit);
    script_id
}

/// Add unit `number` of kind `kind`. Returns its script id, or -1.
pub fn add_numbered_unit<C: SceneHost + ?Sized>(ctx: &mut C, kind: i32, number: i32) -> i32 {
    let Some((bundle, dir, prefab)) = unit_model(kind, number) else {
        log::warn!("unit {kind}/{number} is not ported");
        return -1;
    };
    let (scene, view) = ctx.scene_view();
    let id = place_model(scene, view, bundle, dir, prefab);
    scene.start_motion(id, 0, 0, 0, 1);
    id
}

/// Add the player at the point named `point`.
pub fn add_player<C: SceneHost + ?Sized>(
    ctx: &mut C,
    bundle: &str,
    dir: &str,
    prefab: &str,
    point: &str,
    light: OwnLight,
) {
    let (scene, view) = ctx.scene_view();
    let id = place_model(scene, view, bundle.into(), dir.into(), prefab.into());
    scene.player = Some(id);
    if !point.is_empty() {
        let at = scene.search(point);
        scene.place_unit(id, at);
    }
    if let Some(u) = scene.unit_mut(id) {
        u.light = Some(light);
    }
}

/// Add a unit of model kind `kind`, number `number` (the model tables') at the origin; its unit number.
pub fn add_model_unit<C: SceneHost + ?Sized>(ctx: &mut C, kind: i32, number: i32) -> Option<i32> {
    let (bundle, dir, prefab) = unit_model(kind, number)?;
    let (scene, view) = ctx.scene_view();
    Some(place_model(scene, view, bundle, dir, prefab))
}

/// Add a unit with the model `prefab` of `dir` in `bundle` at the origin; its unit number.
pub fn add_unit_model<C: SceneHost + ?Sized>(ctx: &mut C, bundle: &str, dir: &str, prefab: &str) -> i32 {
    let (scene, view) = ctx.scene_view();
    place_model(scene, view, bundle.into(), dir.into(), prefab.into())
}

/// Add a treasure box's model at `pos` turned by `rot` (as its point; boxes are not turned half around as other units
/// are), lit as boxes are; returns its unit number.
pub fn add_box<C: SceneHost + ?Sized>(
    ctx: &mut C,
    bundle: &str,
    dir: &str,
    prefab: &str,
    pos: [f32; 3],
    rot: [f32; 4],
) -> i32 {
    let (scene, view) = ctx.scene_view();
    let id = place_model(scene, view, bundle.into(), dir.into(), prefab.into());
    if let Some(u) = scene.unit_mut(id) {
        (u.place.pos, u.place.rot, u.half_turn) = (pos, rot, false);
    }
    scene.light_box(id);
    id
}

/// Remove a unit.
pub fn remove_unit<C: SceneHost + ?Sized>(ctx: &mut C, id: i32) {
    let (scene, view) = ctx.scene_view();
    view.remove_unit(id);
    if let Some(u) = scene.unit_mut(id) {
        u.shown = false;
    }
    scene.ids.retain(|(i, _, _)| *i != id);
}

/// The field of view when no camera is active.
pub fn default_fovy() -> f32 {
    DEFAULT_FOVY
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene_files::{FieldCamera, FieldPath, Track};

    #[derive(Default)]
    struct View {
        played: Vec<(i32, i32, f32)>,
        ended: bool,
        frame: Option<i32>,
        groups: Vec<(usize, Option<i32>)>,
        group_ended: bool,
    }

    impl SceneView for View {
        fn show_field(&mut self, _: &FieldModel) {}
        fn hide_field(&mut self) {}
        fn show_field_part(&mut self, _: &str, _: bool) {}
        fn set_motion_parameter(&mut self, _: i32, _: i32) {}
        fn set_unit_float(&mut self, _: i32, _: &str, _: f32) {}
        fn field_part_alpha(&mut self, _: &str, _: Option<f32>) {}
        fn pose_motion(&mut self, _: i32, _: f32) {}
        fn add_unit(&mut self, _: &Unit) {}
        fn remove_unit(&mut self, _: i32) {}
        fn play_motion(&mut self, id: i32, motion: i32, blend: f32) {
            self.played.push((id, motion, blend));
            self.ended = false;
        }
        fn hold_motion(&mut self, _: i32, _: bool) {}
        fn change_motion(&mut self, _: i32, _: i32, _: f32) {}
        fn motion_ended(&self, _: i32) -> bool {
            self.ended
        }
        fn motion_frame(&self, _: i32, _: i32) -> Option<i32> {
            self.frame
        }
        fn play_group(&mut self, _: i32, group: usize, motion: Option<i32>, _: f32) {
            self.groups.push((group, motion));
        }
        fn group_ended(&self, _: i32, _: usize) -> bool {
            self.group_ended
        }
    }

    fn scene() -> SceneState {
        let place = |n: &str, x: f32| Placement {
            name: n.into(),
            pos: [x, 0.0, 0.0],
            rot: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
        };
        let mut s = SceneState::default();
        s.begin(601);
        s.objects = FieldObjects {
            cameras: vec![
                FieldCamera { place: place("cam01", 0.0), fovy: 0.5 },
                FieldCamera { place: place("cam02", 50.0), fovy: 0.4 },
            ],
            paths: vec![FieldPath {
                name: "cam01_MOTION".into(),
                fovy: Track { keys: vec![(0.0, [1.0]), (2.0, [3.0])] },
                ..FieldPath::default()
            }],
            points: vec![place("p01", 7.0)],
            ..FieldObjects::default()
        };
        s.cameras = s.objects.cameras.clone();
        s.moves = vec![None, None];
        s.add_object("cam01", Object::Camera(0));
        s.add_object("cam02", Object::Camera(1));
        s.add_object("cam01_MOTION", Object::Path(0));
        s.add_object("p01", Object::Point(0));
        let id = s.add_object("unit", Object::Unit(0));
        s.units.push(Unit {
            id,
            place: place("unit", 0.0),
            shown: true,
            half_turn: true,
            transparency: None,
            ripple: 0.0,
            casts: Casts::First,
            alpha: 1.0,
            alpha_move: None,
            model_color: MODEL_COLOR,
            color_move: None,
            color: None,
            start: None,
            motion: 0,
            mode: MotionMode::Loop,
            wait_motion: 0,
            wait_blend: WAIT_SMOOTH,
            doing: Doing::Rest,
            scripted: false,
            stopped: false,
            speeds: [1.0; 2],
            controlled: None,
            light: None,
            own_colors: false,
            thrown: None,
            placed_light: None,
            light_change: None,
            posed: false,
            shadow: false,
            extra: [Extra::default(); GROUPS],
            lip_group: 0,
            lip_motion: 0,
            sounds: Vec::new(),
            bundle: String::new(),
            dir: String::new(),
            prefab: String::new(),
        });
        s
    }

    #[test]
    fn a_thrown_light_comes_evenly_and_goes_back_to_the_scenes() {
        let scene = ([1.0; 3], [0.5; 3], [0.0, 1.0, 0.0]);
        let to = ([0.0, 0.5, 1.0], [0.0; 3], [1.0, 0.0, 0.0]);
        let mut l = ThrownLight { now: scene, to: Some(to), left: Some(4) };
        assert!(l.tick(scene) && l.now.0 == [0.75, 0.875, 1.0]);
        (0..4).for_each(|_| assert!(l.tick(scene)));
        assert_eq!((l.now.0, l.now.1, l.left), (to.0, to.1, None));
        assert!((l.now.2[0] - 1.0).abs() < 1e-3);
        (l.to, l.left) = (None, Some(2));
        assert!(l.tick(scene) && l.tick(scene) && !l.tick(scene));
        assert_eq!(l.now.0, scene.0);
    }

    #[test]
    fn units_are_moved_along_axes_and_turned() {
        let mut s = scene();
        let id = s.units[0].id;
        s.set_unit_pos(id, [1.0, 2.0, 3.0]);
        s.set_unit_pos(id, [MOVES, 5.0, MOVES]);
        assert_eq!(s.units[0].place.pos, [1.0, 7.0, 3.0]);
        s.set_unit_rot(id, [0.0, -90.0, 0.0]);
        let q = quat_y(std::f32::consts::FRAC_PI_2);
        assert!(s.units[0].place.rot.iter().zip(q).all(|(a, b)| (a - b).abs() < 1e-6));
    }

    #[test]
    fn created_cameras_keep_the_screens_field_of_view() {
        let mut s = scene();
        let cam01 = s.search("cam01");
        s.select_camera(cam01);
        let id = s.create_camera();
        s.set_camera_pos(id, [1.0, 2.0, 3.0]);
        s.set_camera_rot(id, [0.0, -0.53, 0.0, 0.85]);
        s.select_camera(id);
        let c = s.camera().unwrap();
        assert_eq!((c.pos, c.rot, c.fovy), ([1.0, 2.0, 3.0], [0.0, -0.53, 0.0, 0.85], 0.5));
        // Usable angles are refused.
        s.set_screen_fovy(90.0);
        assert_eq!(s.camera().unwrap().fovy, 0.5);
        s.set_screen_fovy(300.0);
        assert_eq!(s.camera().unwrap().fovy, 300.0 * DEGREE);
    }

    #[test]
    fn unit_colors_change_through_bytes() {
        let (mut s, mut v) = (scene(), View::default());
        let id = s.units[0].id;
        assert_eq!(s.units[0].color, None);
        s.color_unit(id, 2, [0.1; 3]);
        s.tick(&mut v);
        assert_eq!(s.units[0].color, Some([1.0; 3]));
        s.tick(&mut v);
        // Half way from 128 to 12, kept in a byte.
        assert_eq!(s.units[0].color, Some([70.0 / 128.0; 3]));
        s.tick(&mut v);
        assert_eq!(s.units[0].color, Some([12.0 / 128.0; 3]));
        assert_eq!(s.units[0].color_move, None);
        s.color_unit(id, 0, [0.6; 3]);
        assert_eq!(s.units[0].color, Some([76.0 / 128.0; 3]));
    }

    #[test]
    fn units_trace_paths_a_frame_each_tick() {
        let (mut s, mut v) = (scene(), View::default());
        s.objects.paths[0].pos = Track { keys: vec![(0.0, [0.0; 3]), (2.0, [10.0, 0.0, 20.0])] };
        let (id, path) = (s.units[0].id, s.search("cam01_MOTION"));
        s.trace(id, path, 1, 0, 0);
        s.tick(&mut v);
        assert_eq!(s.units[0].place.pos, [5.0, 0.0, 10.0]);
        s.tick(&mut v);
        assert_eq!(s.units[0].place.pos, [10.0, 0.0, 20.0]);
        assert!(!s.unit_rests(id));
        // Waiting again the tick after it reaches the end.
        s.tick(&mut v);
        assert!(s.unit_rests(id));
        // Backward: from the end to the start.
        s.trace(id, path, 1, 0, 1);
        s.tick(&mut v);
        assert_eq!(s.units[0].place.pos, [5.0, 0.0, 10.0]);
        // Variants the scripts don't use are refused.
        s.units[0].doing = Doing::Rest;
        s.trace(id, path, 0, 0, 0);
        assert!(s.unit_rests(id));
    }

    #[test]
    fn groups_play_their_motions_and_the_mouth_waits_for_the_voice() {
        let (mut s, mut v) = (scene(), View::default());
        s.event = 602;
        let id = s.units[0].id;
        // Once, then the waiting motion again and again.
        s.start_group(id, 2, 4, 0, 0);
        s.tick(&mut v);
        assert_eq!(v.groups, [(2, Some(4))]);
        v.group_ended = true;
        s.tick(&mut v);
        assert_eq!(v.groups.last(), Some(&(2, Some(0))));
        v.group_ended = false;
        v.groups.clear();
        s.start_group(id, 2, 1, 0, 2);
        s.set_lips(id, 3, 1, true);
        s.tick(&mut v);
        assert_eq!(v.groups, [(2, Some(1))]);
        s.speech = Speech { speaking: true, voice: true };
        s.tick(&mut v);
        assert_eq!(v.groups.last(), Some(&(3, Some(1))));
        s.speech = Speech::default();
        s.tick(&mut v);
        s.tick(&mut v);
        assert_eq!(v.groups[2..], [(3, None)]);
    }

    #[test]
    fn placed_lights_light_units_by_distance() {
        let mut s = scene();
        let place = Placement { name: "l".into(), pos: [0.0; 3], rot: [0.0; 4], scale: [1.0; 3] };
        s.lights.push(FieldLight {
            place,
            inside: 10.0,
            outside: 20.0,
            soften: 11.0,
            bias: 0.0,
            color: [1.0; 3],
            ambient: [0.5; 3],
        });
        let (id, light) = (s.units[0].id, s.add_object("l", Object::Light(0)));
        s.light_unit(id);
        let near = |v: f32, w: f32| assert!((v - w).abs() < 0.01, "{v} {w}");
        near(s.unit_lighting(&s.units[0], [0.0; 3]).color[0], UNIT_LIGHT);
        s.link_light(id, 0, light);
        s.set_soften(0, 10.0, 0.0);
        let l = s.unit_lighting(&s.units[0], [5.0, 0.0, 0.0]);
        near(l.color[0], 1.1);
        near(l.ambient[0], 0.55);
        near(l.ramp, 11.0);
        assert_eq!(l.dir, [5.0, 0.0, 0.0]);
        // Half way out; as soft as half of both, 10.5.
        let l = s.unit_lighting(&s.units[0], [15.0, 0.0, 0.0]);
        near(l.ramp, 10.5);
        near(l.color[0], (UNIT_LIGHT + 1.0) / 2.0 * 1.2);
    }

    #[test]
    fn areas_have_their_bloom() {
        assert_eq!(area_bloom((11, 1)), Some([5.0, 0.96, 0.6]));
        assert_eq!(area_bloom((14, 1)), Some([2.0, 0.97, 0.5]));
        assert_eq!(area_bloom((99, 1)), None);
    }

    #[test]
    fn units_change_from_light_to_light() {
        let mut s = scene();
        for (i, color) in [[1.0; 3], [0.0; 3]].into_iter().enumerate() {
            let place = Placement { name: "l".into(), pos: [0.0; 3], rot: [0.0; 4], scale: [1.0; 3] };
            let (inside, outside, ambient) = (10.0, 20.0, color);
            s.lights.push(FieldLight { place, inside, outside, soften: 0.0, bias: 0.0, color, ambient });
            s.add_object(["a", "b"][i], Object::Light(i));
        }
        let id = s.units[0].id;
        let (a, b) = (s.search("a"), s.search("b"));
        s.link_light(id, 0, a);
        s.link_light(id, 2, b);
        assert_eq!(s.unit_lighting(&s.units[0], [0.0, 1.0, 0.0]).color, [1.0; 3]);
        s.units[0].light_change.as_mut().unwrap().now = 1;
        s.set_light_color(0, [0.0; 3]);
        assert_eq!(s.unit_lighting(&s.units[0], [0.0, 1.0, 0.0]).color, [0.5; 3]);
        s.units[0].light_change = None;
        assert_eq!(s.unit_lighting(&s.units[0], [0.0, 1.0, 0.0]).color, [0.0; 3]);
    }

    #[test]
    fn directions_turn_part_of_the_way() {
        let d = between([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], 1.0);
        assert!((d[2] - 1.0).abs() < 1e-5 && d[0].abs() < 1e-5, "{d:?}");
        let d = between([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.5);
        assert!((d[0] - d[2]).abs() < 1e-5 && d[0] > 0.7, "{d:?}");
    }

    #[test]
    fn parts_move_along_paths() {
        let mut s = scene();
        let keys = vec![(0.0, [0.0; 3]), (2.0, [20.0, 0.0, 0.0])];
        let path = FieldPath { name: "p".into(), pos: Track { keys }, ..FieldPath::default() };
        let p = s.add_object("p", Object::Path(s.objects.paths.len()));
        s.objects.paths.push(path);
        s.objects.collision_names.push("door".into());
        s.part_moves.push(None);
        let part = s.add_object("door", Object::Part(0));
        s.move_part(part, p, false);
        let mut v = View::default();
        assert!(!s.path_ended(part));
        for _ in 0..3 {
            s.tick(&mut v);
        }
        assert!(s.path_ended(part));
        assert_eq!(s.parts["door"].now, [20.0, 0.0, 0.0]);
        assert_eq!(s.parts["door"].last, [10.0, 0.0, 0.0]);
        s.move_part(part, p, true);
        assert!(!s.path_ended(part));
        // Walls of a model take the model along.
        s.objects.collision_models = vec!["md_door".into()];
        s.tick(&mut v);
        assert_eq!(s.parts["md_door"].now, [20.0, 0.0, 0.0]);
    }

    #[test]
    fn shadows_follow_the_player_and_are_the_events_own() {
        let mut s = scene();
        assert_eq!(s.shadow(1.0), None);
        s.event = 602;
        s.tick(&mut View::default());
        assert_eq!(s.shadow(1.0).unwrap().pos, [-52.0, 2.0, -3.5]);
        s.event = 0;
        s.place = Some((11, 1));
        s.player = Some(s.units[0].id);
        let light = OwnLight { color: [1.0; 3], dir: [0.0, 0.5, 2.0], ambient: [0.0; 3], ramp: 0.0 };
        s.units[0].light = Some(light);
        s.units[0].place.pos = [100.0, -300.0, 200.0];
        let shadow = s.shadow(1.0).unwrap();
        assert_eq!(shadow.pos, [1.0, 5.0, 1.2]);
        assert_eq!((shadow.turn[1], shadow.caster, shadow.ground), (0.0, [100.0, 200.0], -300.0));
        s.place = Some((5, 1));
        assert_eq!(s.shadow(1.0), None);
    }

    #[test]
    fn motions_make_their_sounds_once() {
        let (mut s, mut v) = (scene(), View::default());
        s.event = 602;
        s.units[0].sounds = vec![MotionSound { motion: 0, frame: 10, sound: 70, played: false }];
        for frame in [None, Some(8), Some(9), Some(10)] {
            v.frame = frame;
            s.tick(&mut v);
        }
        assert_eq!(s.sounds, [70]);
    }

    #[test]
    fn rotations_turn_as_units_face() {
        let q = quat_mul([0.3f32.sin(), 0.0, 0.0, 0.3f32.cos()], quat_y(0.7));
        let (a, b) = (turned(q, [0.0, 0.0, -1.0]), facing(q));
        for i in 0..3 {
            assert!((a[i] - b[i]).abs() < 1e-6);
        }
    }

    #[test]
    fn cameras_look_along_their_way() {
        for v in [[0.0, 0.0, 1.0], [0.6, 0.0, -0.8], [0.48, 0.6, 0.64], [-0.48, -0.6, 0.64]] {
            let back = facing(looking(v));
            for i in 0..3 {
                assert!((back[i] + v[i]).abs() < 1e-5, "{v:?} {back:?}");
            }
        }
    }

    #[test]
    fn camera_paths_move_the_field_of_view() {
        let (mut s, mut v) = (scene(), View::default());
        let (c, p) = (s.search("cam01"), s.search("cam01_MOTION"));
        s.select_camera(c);
        s.move_camera(c, p);
        s.loop_path(c);
        let mut seen = Vec::new();
        for _ in 0..4 {
            s.tick(&mut v);
            seen.push(s.camera().unwrap().fovy);
        }
        assert_eq!(seen, [1.0, 2.0, 3.0, 1.0]);
    }

    #[test]
    fn a_new_camera_holds_the_image_for_a_tick() {
        let (mut s, mut v) = (scene(), View::default());
        s.tick(&mut v);
        assert!(s.hold, "no camera yet");
        s.select_camera(s.search("cam01"));
        s.tick(&mut v);
        assert!(s.hold);
        s.tick(&mut v);
        assert!(!s.hold);
        s.select_camera(s.search("cam02"));
        s.tick(&mut v);
        assert!(s.hold);
    }

    #[test]
    fn single_motions_end_in_the_waiting_motion() {
        let (mut s, mut v) = (scene(), View::default());
        let u = s.search("unit");
        s.set_wait_motion(u, 2);
        s.start_motion(u, 1, 0, 10, 0);
        s.tick(&mut v);
        s.tick(&mut v);
        assert_eq!(v.played, [(u, 1, 10.0 / 30.0)]);
        v.ended = true;
        s.tick(&mut v);
        assert_eq!(v.played[1], (u, 2, 10.0 / 30.0));
        v.ended = true;
        s.tick(&mut v);
        assert_eq!(v.played[2], (u, 2, 0.0));
    }

    #[test]
    fn fades_return_to_the_own_materials_unless_invisible() {
        let (mut s, mut v) = (scene(), View::default());
        let u = s.search("unit");
        s.fade_unit(u, 2, 0.5);
        assert_eq!(s.units[0].transparency, Some(1.0));
        s.tick(&mut v);
        s.tick(&mut v);
        assert_eq!(s.units[0].transparency, Some(0.75));
        s.tick(&mut v);
        assert_eq!(s.units[0].transparency, None);
        s.fade_unit(u, 1, 0.0);
        assert_eq!(s.units[0].transparency, Some(0.5));
        s.tick(&mut v);
        s.tick(&mut v);
        assert_eq!(s.units[0].transparency, Some(0.0));
    }

    #[test]
    fn the_light_turns_and_may_come_from_nowhere() {
        let mut s = SceneState::default();
        s.set_light_dir(0, [2.0, 0.0, 0.0]);
        s.set_light_dir(2, [0.0, 0.0, 5.0]);
        s.light_dir.step_turning();
        let half = std::f32::consts::FRAC_1_SQRT_2;
        assert!(s.light_dir.now.iter().zip([half, 0.0, half]).all(|(a, b)| (a - b).abs() < 1e-5));
        s.light_dir.step_turning();
        assert!((s.light_dir.now[2] - 1.0).abs() < 1e-5);
        // Straight around: still of length 1 on the way.
        s.set_light_dir(2, [0.0, 0.0, -1.0]);
        s.light_dir.step_turning();
        assert!((s.light_dir.now.iter().map(|v| v * v).sum::<f32>() - 1.0).abs() < 1e-5);
        s.set_light_dir(0, [0.0; 3]);
        assert_eq!(s.light_dir.now, [0.0; 3]);
        s.set_light_dir(3, [1.0, 0.0, 0.0]);
        s.light_dir.step_turning();
        assert_eq!(s.light_dir.now, [0.0; 3]);
    }

    #[test]
    fn units_go_to_points() {
        let mut s = scene();
        s.place_unit(s.search("unit"), s.search("p01"));
        assert_eq!(s.units[0].place.pos[0], 7.0);
        assert_eq!(s.units[0].place.name, "unit");
    }
}
