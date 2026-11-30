//! The 3D scene of events: lights, fog, cameras, the field and the units placed in it.
//!
//! Positions are in the original's units (a hundred to one of the models', y down).

use std::collections::HashMap;

use crate::scene_files::{
    EventPack, FieldCamera, FieldFace, FieldObjects, LIST_FIELD, LIST_UNIT, ListEntry, PACK_FIELD_OBJECTS,
    PACK_UNIT, Placement, parse_list,
};
use crate::screen_effects::ScreenEffects;
use crate::unit_models::unit_model;

/// Vertical field of view before any camera sets one.
const DEFAULT_FOVY: f32 = 0.753_982_3;
/// Alpha bytes over this are opaque.
const OPAQUE: f32 = 128.0;
/// Motions wait this many ticks to blend into the waiting motion.
const WAIT_SMOOTH: i32 = 10;

/// Sky filter alpha offsets events show instead of the ones they ask for: (event, filter, asked), shown.
const SKY_ALPHA_OVERRIDES: [((i32, usize, i32), i32); 1] = [((601, 20, 0), -40)];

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
/// Depth of field per event and camera ("" for the event's other cameras).
const CAMERA_FOCUS: [(i32, &str, [f32; 3]); 2] =
    [(601, "cam01", [2.0, 5.6, 45.0]), (601, "", [1.5, 5.6, 55.0])];

/// The look of `camera` in `event`.
pub fn camera_look(event: i32, camera: &str) -> CameraLook {
    let of = |name: &str| CAMERA_FOCUS.iter().find(|f| f.0 == event && f.1 == name).map(|f| f.2);
    CameraLook { depth_of_field: of(camera).or_else(|| of("")), bloom: Some(EVENT_BLOOM) }
}

/// Bloom of the areas of fields: (field, area), setting.
const AREA_BLOOM: [((i32, i32), [f32; 3]); 1] = [((11, 1), [5.0, 0.96, 0.6])];

/// The look of an area of a field.
pub fn area_look(place: (i32, i32)) -> CameraLook {
    CameraLook { depth_of_field: None, bloom: AREA_BLOOM.iter().find(|b| b.0 == place).map(|b| b.1) }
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
}

/// The lighting of the unit with prefab `prefab`.
pub fn unit_light(prefab: &str) -> Option<UnitLight> {
    (prefab == "npc_yuuko_e601").then_some(UnitLight { ramp: 15.0, start: -0.2, light: 0.8, ambient: 0.7 })
}

/// Which of an event's objects a script's id names.
#[derive(Clone, Debug, PartialEq)]
enum Object {
    Camera(usize),
    Path(usize),
    Point(usize),
    Unit(usize),
}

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

/// A camera's field of view moving along a path.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PathMotion {
    path: usize,
    frame: f32,
    looping: bool,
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

/// Units this close (across the ground) have reached their point.
const ARRIVED: f32 = 20.0;
/// The most a walking unit turns in a tick.
const MAX_TURN: f32 = 0.157_079_64;
/// Cosine above which a walking unit does not turn.
const FACING: f32 = 0.9998;

fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

/// A rotation about the vertical axis (radians).
fn quat_y(angle: f32) -> [f32; 4] {
    let (s, c) = (angle * 0.5).sin_cos();
    [0.0, s, 0.0, c]
}

/// The way a unit with rotation `q` faces.
fn facing(q: [f32; 4]) -> [f32; 3] {
    let [x, y, z, w] = q;
    [2.0 * (y * w - x * z), -2.0 * (y * z + x * w), -(1.0 - 2.0 * (x * x + y * y))]
}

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

/// A unit (character or prop).
#[derive(Clone, Debug, PartialEq)]
pub struct Unit {
    /// The id scripts know it by.
    pub id: i32,
    pub place: Placement,
    pub shown: bool,
    /// Alpha (0..1) while the unit is drawn transparent.
    pub transparency: Option<f32>,
    alpha: f32,
    alpha_move: Option<Move<1>>,
    start: Option<MotionStart>,
    motion: i32,
    mode: MotionMode,
    wait_motion: i32,
    doing: Doing,
    /// A script has set its motion since the last look.
    scripted: bool,
    /// While the player controls it.
    pub controlled: Option<Controlled>,
    /// Its own light, in place of the scene's.
    pub light: Option<OwnLight>,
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

/// A mark: how it leans (degrees), and its size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub lean: f32,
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
fn looking(way: [f32; 3]) -> [f32; 4] {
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
    /// Load and show the field's model.
    fn show_field(&mut self, field: &FieldModel);
    fn hide_field(&mut self);
    /// Show or hide the part of the field's model named `name`.
    fn show_field_part(&mut self, name: &str, shown: bool);
    fn add_unit(&mut self, unit: &Unit);
    fn remove_unit(&mut self, id: i32);
    /// Hold a unit's animation, or let it run.
    fn hold_motion(&mut self, id: i32, held: bool);
    /// Start motion `motion` of a unit, blending over `blend` seconds.
    fn play_motion(&mut self, id: i32, motion: i32, blend: f32);
    /// Change to motion `motion` of a unit over `blend` seconds, once a change under way is over.
    fn change_motion(&mut self, id: i32, motion: i32, blend: f32);
    /// Whether the unit's motion has played to its end.
    fn motion_ended(&self, id: i32) -> bool;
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
    packs: HashMap<i32, (EventPack, Vec<ListEntry>)>,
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
    /// Cameras, as paths move them.
    cameras: Vec<FieldCamera>,
    moves: Vec<Option<PathMotion>>,
    /// The camera drawn last tick, and whether this tick's image is not drawn.
    last_camera: (Option<usize>, bool),
    pub hold: bool,
    pub light_color: Value<3>,
    pub light_dir: Value<3>,
    pub ambient: Value<3>,
    /// Fog color bytes over 255.
    pub fog_color: Value<3>,
    /// Maximum, minimum, near, far.
    pub fog: Value<4>,
    pub effects: ScreenEffects,
    /// Sky filter number, blend mode and alpha offset.
    pub sky: Option<(usize, i32, i32)>,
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

    fn unit_mut(&mut self, id: i32) -> Option<&mut Unit> {
        match self.object(id) {
            Some(&Object::Unit(i)) => self.units.get_mut(i),
            _ => None,
        }
    }

    pub fn select_camera(&mut self, id: i32) {
        match self.object(id) {
            Some(&Object::Camera(c)) => {
                self.camera = Some(c);
                self.following = false;
            }
            _ => log::warn!("camera selection: {id} is not a camera"),
        }
    }

    /// Make the camera following the player the active one.
    pub fn select_follow_camera(&mut self) {
        self.camera = None;
        self.following = true;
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
                self.moves[c] = Some(PathMotion { path: p, frame: 0.0, looping: false });
            }
            _ => log::warn!("camera path: {camera} or {path} is missing"),
        }
    }

    pub fn loop_path(&mut self, object: i32) {
        match self.object(object) {
            Some(&Object::Camera(c)) => {
                if let Some(m) = &mut self.moves[c] {
                    m.looping = true;
                }
            }
            _ => log::warn!("path loop: {object} is not a camera"),
        }
    }

    /// Put a unit at a point.
    pub fn place_unit(&mut self, unit: i32, point: i32) {
        let Some(&Object::Point(p)) = self.object(point) else {
            log::warn!("unit placement: {point} is not a point");
            return;
        };
        let place = self.objects.points[p].clone();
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

    /// Start a motion: `mode` 0 plays it once and then the waiting motion, 1 loops it.
    pub fn start_motion(&mut self, unit: i32, motion: i32, before: i32, smooth: i32, mode: i32) {
        if !(0..=3).contains(&mode) {
            log::warn!("motion mode {mode} is not ported");
        }
        if let Some(u) = self.unit_mut(unit) {
            u.mode = match mode {
                1 => MotionMode::Loop,
                2 | 3 => MotionMode::Hold,
                _ => MotionMode::Single,
            };
            u.start = Some(MotionStart { motion, blend: before + smooth });
            u.scripted = true;
            u.doing = Doing::Motion(0);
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

    /// Whether a unit has finished what a script had it do.
    pub fn unit_rests(&mut self, unit: i32) -> bool {
        self.unit_mut(unit).is_none_or(|u| u.doing == Doing::Rest)
    }

    pub fn set_light_color(&mut self, ticks: i32, rgb: [f32; 3]) {
        self.light_color.set(ticks, rgb);
    }

    /// The light's direction (normalized).
    pub fn set_light_dir(&mut self, ticks: i32, dir: [f32; 3]) {
        let n = dir.iter().map(|v| v * v).sum::<f32>().sqrt();
        if n <= 0.01 {
            log::warn!("scene light direction of no length");
            return;
        }
        self.light_dir.set(ticks, dir.map(|v| v / n));
    }

    pub fn set_ambient(&mut self, ticks: i32, rgb: [f32; 3]) {
        self.ambient.set(ticks, rgb);
    }

    pub fn set_fog_color(&mut self, ticks: i32, rgb: [f32; 3]) {
        // The color is kept in bytes.
        self.fog_color.set(ticks, rgb.map(|v| (v * 255.0) as i32 as f32 / 255.0));
    }

    /// Maximum, minimum, near, far.
    pub fn set_fog(&mut self, ticks: i32, v: [f32; 4]) {
        self.fog.set(ticks, v);
    }

    /// Use sky filter `index` in blend mode `mode`.
    pub fn set_sky(&mut self, index: i32, mode: i32) {
        self.sky = usize::try_from(index).ok().map(|i| (i, mode, 0));
    }

    /// Offset the sky filter's alpha (at once: gradual changes are not ported).
    pub fn set_sky_alpha(&mut self, ticks: i32, alpha: i32) {
        if ticks > 0 {
            log::warn!("gradual sky filter changes are not ported");
        }
        let event = self.event;
        if let Some(s) = &mut self.sky {
            let key = (event, s.0, alpha);
            s.2 = SKY_ALPHA_OVERRIDES.iter().find(|o| o.0 == key).map_or(alpha, |o| o.1);
        }
    }

    /// The active camera.
    pub fn camera(&self) -> Option<CameraView> {
        self.camera_at(1.0)
    }

    /// The active camera, `t` of the way from the last tick to this one.
    pub fn camera_at(&self, t: f32) -> Option<CameraView> {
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

    /// There is a scene to show.
    pub fn active(&self) -> bool {
        self.event != 0 || self.place.is_some()
    }

    /// Begin an event's scene (0: end the scene).
    pub fn begin(&mut self, event: i32) {
        *self = Self { event, ..Self::default() };
    }

    /// One tick: what moves by itself.
    pub fn tick(&mut self, view: &mut dyn SceneView) {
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
            if m.frame < path.last_frame() {
                m.frame += 1.0;
            } else if m.looping {
                m.frame = 0.0;
            }
        }
        for u in &mut self.units {
            u.tick(view);
        }
        self.light_color.step();
        self.light_dir.step();
        self.ambient.step();
        self.fog_color.step();
        self.fog.step();
        // The tick a camera takes over is not drawn, unless it stands where the last one did.
        self.hold = self.camera.is_none() && !(self.following && self.follow.is_some());
        let active = (self.camera, self.following);
        if active != self.last_camera {
            let at = |c: (Option<usize>, bool)| match c {
                (_, true) => self.follow.map(|f| f.eye.now),
                (c, _) => c.and_then(|c| self.objects.cameras.get(c)).map(|c| c.place.pos),
            };
            let close = match (at(self.last_camera), at(active)) {
                (Some(a), Some(b)) => {
                    a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>().sqrt() < 0.1
                }
                _ => false,
            };
            self.hold |= !close;
            self.last_camera = active;
        }
        if let Some(f) = &mut self.follow {
            f.eye.settle();
            f.target.settle();
        }
        for c in self.units.iter_mut().filter_map(|u| u.controlled.as_mut()) {
            c.pos.settle();
            c.heading.settle();
            if let Some(m) = &mut c.mark {
                m.size.settle();
            }
        }
        let camera = self.camera_name().map(str::to_string);
        self.effects.tick(self.event, camera.as_deref());
    }
}

impl Unit {
    /// The way it faces (degrees).
    pub fn heading(&self) -> f32 {
        let f = facing(self.place.rot);
        f[0].atan2(-f[2]).to_degrees()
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

    /// Its motion is changed from outside.
    pub fn set_motion(&mut self, motion: i32) {
        (self.motion, self.mode, self.start) = (motion, MotionMode::Loop, None);
    }

    fn tick(&mut self, view: &mut dyn SceneView) {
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
        if self.controlled.is_some() {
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
            view.play_motion(self.id, s.motion, s.blend as f32 / crate::GAME_TICK_HZ as f32);
        } else if view.motion_ended(self.id) {
            let (next, blend) = match self.mode {
                MotionMode::Hold => return,
                MotionMode::Single if self.motion != self.wait_motion => (self.wait_motion, WAIT_SMOOTH),
                _ => (self.motion, 0),
            };
            self.motion = next;
            view.play_motion(self.id, next, blend as f32 / crate::GAME_TICK_HZ as f32);
        }
    }
}

impl Unit {
    /// One tick of walking.
    fn walk(&mut self, view: &mut dyn SceneView, way: [f32; 3], step: f32, turn: f32) {
        if let Some(s) = self.start.filter(|s| s.motion != self.motion) {
            self.motion = s.motion;
            view.play_motion(self.id, s.motion, s.blend as f32 / crate::GAME_TICK_HZ as f32);
        } else if self.start.is_none() && view.motion_ended(self.id) {
            view.play_motion(self.id, self.motion, 0.0);
        }
        let (face, to) = (flat(facing(self.place.rot)), flat(way));
        let dot = face[0] * to[0] + face[2] * to[2];
        if dot < FACING {
            // Around the vertical axis, towards the point.
            let side = face[0] * to[2] - face[2] * to[0];
            let angle = (dot.clamp(-1.0, 1.0).acos() * turn).min(MAX_TURN).copysign(side);
            self.place.rot = quat_mul(quat_y(angle), self.place.rot);
        }
        let dir = if turn == 0.0 { to } else { facing(self.place.rot) };
        for (p, d) in self.place.pos.iter_mut().zip(dir) {
            *p += d * step;
        }
    }
}

/// Load an event's pack and asset list.
pub fn load_pack<C: SceneHost + ?Sized>(ctx: &mut C, event: i32) {
    let bundle = format!("e{event:03}");
    let file = |ctx: &mut C, name: &str| ctx.scene_file(&bundle, &format!("dds3data/event/{bundle}/{name}"));
    let pack = match file(ctx, &format!("{bundle}.be.bytes")).map(EventPack::parse) {
        Some(Ok(p)) => p,
        Some(Err(e)) => return log::error!("event pack {event}: {e:#}"),
        None => return log::error!("event pack {event} not found"),
    };
    let list = file(ctx, &format!("{bundle}list.bytes")).map(|d| parse_list(&d)).unwrap_or_default();
    ctx.scene().packs.insert(event, (pack, list));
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
    let Some(entry) = list.iter().find(|e| e.kind == LIST_FIELD).cloned() else {
        return log::error!("event {event} lists no field");
    };
    let field = FieldModel { bundle: entry.bundle, dir: entry.dir, prefab: entry.prefab };
    place_area(ctx, objects, field);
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
    scene.cameras = objects.cameras.clone();
    scene.moves = vec![None; objects.cameras.len()];
    scene.objects = objects;
    let (scene, view) = ctx.scene_view();
    view.show_field(&field);
    scene.field = Some(field);
}

/// Remove the field.
pub fn clear_field<C: SceneHost + ?Sized>(ctx: &mut C) {
    let (scene, view) = ctx.scene_view();
    view.hide_field();
    scene.field = None;
    scene.camera = None;
    scene.following = false;
}

/// Add unit `id` of an event's pack. Returns its script id, or -1.
pub fn add_unit<C: SceneHost + ?Sized>(ctx: &mut C, event: i32, id: i32) -> i32 {
    let (scene, view) = ctx.scene_view();
    let Some((pack, list)) = scene.packs.get(&event) else {
        log::error!("unit {id} of event {event}: its pack is not loaded");
        return -1;
    };
    let name = pack.item(PACK_UNIT, id as u32).map(|i| i.name.to_uppercase());
    let entry = list.iter().find(|e| e.kind == LIST_UNIT && Some(e.name.to_uppercase()) == name).cloned();
    let Some(entry) = entry else {
        log::error!("event {event} has no model for unit {id}");
        return -1;
    };
    place_model(scene, view, entry.bundle, entry.dir, entry.prefab)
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
        transparency: None,
        alpha: 1.0,
        alpha_move: None,
        start: None,
        motion: 0,
        mode: MotionMode::Loop,
        wait_motion: 0,
        doing: Doing::Rest,
        scripted: false,
        controlled: None,
        light: None,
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
    let at = scene.search(point);
    scene.place_unit(id, at);
    if let Some(u) = scene.unit_mut(id) {
        u.light = Some(light);
    }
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
    }

    impl SceneView for View {
        fn show_field(&mut self, _: &FieldModel) {}
        fn hide_field(&mut self) {}
        fn show_field_part(&mut self, _: &str, _: bool) {}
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
            transparency: None,
            alpha: 1.0,
            alpha_move: None,
            start: None,
            motion: 0,
            mode: MotionMode::Loop,
            wait_motion: 0,
            doing: Doing::Rest,
            scripted: false,
            controlled: None,
            light: None,
            bundle: String::new(),
            dir: String::new(),
            prefab: String::new(),
        });
        s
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
    fn units_go_to_points() {
        let mut s = scene();
        s.place_unit(s.search("unit"), s.search("p01"));
        assert_eq!(s.units[0].place.pos[0], 7.0);
        assert_eq!(s.units[0].place.name, "unit");
    }
}
