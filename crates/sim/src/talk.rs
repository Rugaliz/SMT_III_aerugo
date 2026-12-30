//! Talking to the field's people, and opening its treasure boxes: while a person's (or a box's) script holds the
//! field, the camera looks at them from in front, the player is hidden and turned to the nearest of eight ways, and
//! a thought body takes the form of who it was, fading in while the screen wavers around it.

use crate::blocks::Kind;
use crate::field::{self, FieldState};
use crate::particles::ParticleEffect;
use crate::people::{self, MODEL, THOUGHT_BODY};
use crate::process::Scheduler;
use crate::scene;
use crate::screen_effects::{Blend, FieldDistortion};
use crate::script_process::ScriptProcessHost;

/// What the camera looks at: nobody, a person, a box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Now {
    #[default]
    Nobody,
    Person,
    Box,
}

/// Who is looked at: where they stand, the way they face (degrees, as the original measures them: half turns of
/// 3.14), and the heights over them of the camera's target and of the camera, and how much further it stands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Focus {
    pub pos: [f32; 3],
    pub yaw: f32,
    pub target_y: f32,
    pub eye_y: f32,
    pub size: f32,
}

/// A thought body's form: the person it is of and its unit (none for pictures without a model).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Form {
    person: usize,
    unit: Option<i32>,
    /// Its effects, and where they are from the bone.
    effects: [Option<(i32, [f32; 3])>; 2],
}

/// The effects around a form (smoke behind it and a glow at it), and the part of its model they stand on.
const FORM_EFFECTS: [&str; 2] =
    ["dds3data/fld/f/bin/npc_eff0.D3P.bytes", "dds3data/fld/f/bin/npc_eff1.D3P.bytes"];
const FORM_EFFECTS_BUNDLE: &str = "f_bin";
const FORM_BONE: &str = "Plane01";
/// Where the two effects are from there, by model.
#[rustfmt::skip]
const FORM_EFFECT_POINTS: [(&str, [f32; 3], [f32; 3]); 31] = [
    ("npc_001", [0.8557, -6.5449, -33.693], [0.8557, -6.5449, 1.8027]),
    ("npc_002", [0.8557, -6.5449, -33.693], [0.8557, -6.5449, -9.5793]),
    ("npc_003", [0.8557, -6.5449, -33.693], [0.8557, -6.5449, -7.6856]),
    ("npc_004", [0.8557, -6.5449, -33.693], [11.9591, -6.5449, -9.57]),
    ("npc_005", [0.8557, -6.5449, -33.693], [0.8557, -6.5449, -8.3048]),
    ("npc_006", [0.8557, -6.5449, -33.693], [-11.2582, -6.5449, -13.8096]),
    ("npc_007", [0.8557, -6.5449, -33.693], [0.8557, -6.5449, -8.4551]),
    ("npc_008", [1.1381, -6.5449, -32.8237], [1.1381, -6.5449, -3.2533]),
    ("npc_009", [0.8557, -6.5449, -25.0238], [0.8557, -6.5449, -2.7905]),
    ("npc_010", [0.8557, -6.5449, -28.1447], [0.8557, -6.5449, 0.9835]),
    ("npc_035", [0.8557, -6.5449, -33.693], [0.8557, -6.5449, -9.5433]),
    ("npc_036", [0.8557, -6.5449, -33.693], [0.8557, -6.5449, 0.4883]),
    ("npc_037", [0.8557, -6.5449, -31.268], [2.3816, -6.5449, -0.1087]),
    ("npc_038", [0.8557, -6.5449, -31.268], [2.3816, -6.5449, -0.1087]),
    ("npc_039", [0.8557, -6.5449, -33.693], [0.8557, -6.5449, -0.39]),
    ("npc_040", [0.8557, -6.5449, -33.693], [0.8557, -6.5449, 0.4883]),
    ("npc_041", [0.8557, -6.5449, -29.4325], [0.8557, -6.5449, -5.0869]),
    ("npc_042", [0.8557, -6.5449, -33.693], [0.8557, -6.5449, 0.4883]),
    ("npc_043", [0.8557, -6.5449, -33.693], [0.8557, -6.5449, -0.39]),
    ("npc_044", [0.8557, -6.5449, -33.693], [0.8557, -6.5449, -28.133]),
    ("npc_048", [0.8557, -6.5449, -83.6474], [0.8557, -6.5449, -30.0514]),
    ("npc_049", [0.7131, -6.5449, -20.0619], [0.7131, -6.5449, 4.2117]),
    ("npc_050", [0.7131, -6.5449, -20.0619], [0.7131, -6.5449, 4.2117]),
    ("npc_051", [0.7987, -6.5449, -22.4693], [0.7987, -6.5449, 4.7171]),
    ("npc_052", [0.8557, -6.5449, -49.7028], [0.8557, -6.5449, -38.7552]),
    ("npc_053", [0.8557, -6.5449, -28.1447], [0.8557, -6.5449, 0.9836]),
    ("npc_054", [0.8557, -6.5449, -28.1447], [0.8557, -6.5449, 0.9836]),
    ("npc_055", [0.8557, -6.5449, -28.1447], [0.8557, -6.5449, 0.9836]),
    ("npc_056", [0.8557, -6.5449, -28.1447], [0.8557, -6.5449, 0.9836]),
    ("npc_057", [1.1552, -6.5449, -112.9241], [1.1552, -6.5449, -40.5694]),
    ("npc_058", [0.7131, -6.5449, -20.0619], [0.7131, -6.5449, 4.2117]),
];

/// The talk's state.
#[derive(Clone, Debug, PartialEq)]
pub struct Talk {
    pub now: Now,
    pub focus: Focus,
    /// The thought body that began to talk (by person).
    talker: Option<usize>,
    /// The area whose script started last, when it is a person's or a box's.
    person_area: Option<usize>,
    box_area: Option<usize>,
    /// Scripts make every person talk (kept from field to field).
    pub forced: bool,
    /// Scripts point the camera at the person standing at this point.
    pub person_camera: Option<String>,
    /// The camera looked at someone (1: a person, 2: a box), so it fades back.
    camera_reset: i32,
    form: Option<Form>,
    /// The form's fade (0 to 0x80) and its wave after.
    form_alpha: i32,
    form_wave: f32,
    /// The colour of the wavering (alpha, blue, green, red bytes).
    waver_color: u32,
}

impl Default for Talk {
    fn default() -> Self {
        Self {
            now: Now::Nobody,
            focus: Focus::default(),
            talker: None,
            person_area: None,
            box_area: None,
            forced: false,
            person_camera: None,
            camera_reset: 0,
            form: None,
            form_alpha: 0,
            form_wave: 0.0,
            waver_color: WAVER_COLOR,
        }
    }
}

impl Talk {
    /// The state for a new area: only what scripts forced stays.
    pub fn entering(&self) -> Self {
        Self { forced: self.forced, ..Self::default() }
    }
}

/// Fields up to this one have no talk camera (the overview); from the next one on thought bodies take form.
const LAST_PLAIN_FIELD: i32 = 10;
/// The camera's heights over a thought body (target, camera).
const BODY_CAMERA: (f32, f32) = (-140.0, -140.0);
/// The camera's heights over model people by their camera kind 1 to 5 (kind 0: no camera).
const MODEL_CAMERAS: [(f32, f32); 5] =
    [(-110.0, -110.0), (-50.0, -50.0), (-180.0, -180.0), (-10.0, -170.0), (-210.0, -180.0)];
/// The camera's target height over a box by its kind (kind 1; the others).
const BOX_TARGET: (i32, f32, f32) = (1, -90.0, -110.0);
/// Box kinds the camera knows.
const BOX_KINDS: std::ops::RangeInclusive<i32> = 0..=3;
/// A box's camera target rises this much more; the camera stands this far away (from people, plus their size).
const BOX_LIFT: f32 = 60.0;
const DISTANCE: f32 = 200.0;
/// Field of view (degrees) looking at a person, at a box.
const PERSON_FOVY: f32 = 40.0;
const BOX_FOVY: f32 = 50.0;
/// The fades into and out of the talk camera, following the player and standing still: colours and ticks.
const FOLLOW_FADES: ([u8; 3], [u8; 3]) = ([1, 0, 0], [2, 0, 0]);
const FIXED_FADES: ([u8; 3], [u8; 3]) = ([5, 0, 0], [6, 0, 0]);
const FADE_TICKS: u16 = 6;
/// A thought body takes form with this sound, this much higher than it stands.
const FORM_SOUND: i32 = 0x2D;
const FORM_RISE: f32 = 10.0;
/// The forms' models by picture number: numbers 0 to 10, and from 0x23 on.
const FORM_BUNDLE: &str = "common";
const FORM_DIR: &str = "charactor/e/npc_data";
const FORM_MODELS: [&str; 12] = [
    "npc_001", "npc_001", "npc_002", "npc_003", "npc_004", "npc_005", "npc_006", "npc_007", "npc_008",
    "npc_009", "npc_010", "npc_001",
];
const FORM_MODELS_HIGH: (i32, [&str; 24]) = (
    0x23,
    [
        "npc_035", "npc_036", "npc_037", "npc_038", "npc_039", "npc_040", "npc_041", "npc_042", "npc_043",
        "npc_044", "npc_045", "npc_046", "npc_047", "npc_048", "npc_049", "npc_050", "npc_051", "npc_052",
        "npc_053", "npc_054", "npc_055", "npc_056", "npc_057", "npc_058",
    ],
);
/// The form drawn wider.
const WIDE_FORM: (i32, [f32; 3]) = (0x2B, [1.2, 1.1, 1.1]);
/// The form's light and ambient (bytes of which 128 is one) and the way its light comes from.
const FORM_LIGHT: f32 = 102.0 / 128.0;
const FORM_AMBIENT: f32 = 115.0 / 128.0;
const FORM_LIGHT_WAY: [f32; 3] = [0.0, 0.1, 0.1];
/// The form's fade: step per tick, full, and the wave's step after.
const FORM_STEP: i32 = 5;
const FORM_FULL: i32 = 0x80;
const WAVE_STEP: f32 = 0.05;
/// How strongly the form shows (its alpha power from fade and wave) and the wavering's colour, by field and area.
struct FormLook {
    fade: f32,
    wave: f32,
    waver: u32,
}
const PLACE_LOOKS: [((i32, i32), FormLook); 6] = [
    ((15, 6), FormLook { fade: 95.0, wave: 5.0, waver: 0x4080_8080 }),
    ((17, 1), FormLook { fade: 95.0, wave: 5.0, waver: 0x4080_8080 }),
    ((45, 30), FormLook { fade: 95.0, wave: 5.0, waver: 0x4080_8080 }),
    ((18, 9), FormLook { fade: 95.0, wave: 5.0, waver: 0x3080_8080 }),
    ((34, 2), FormLook { fade: 50.0, wave: 5.0, waver: 0x2080_8080 }),
    ((34, 3), FormLook { fade: 50.0, wave: 5.0, waver: 0x2080_8080 }),
];
const OTHER_LOOK: FormLook = FormLook { fade: 75.0, wave: 25.0, waver: 0x6080_8080 };
/// The wavering around a form: speed, width, distortion, centre (screen pixels from the middle, y up), area and the
/// haze's alpha; a deeper haze for the third person of one place when a flag is set.
const WAVER_COLOR: u32 = 0x6080_8080;
const WAVER: FieldDistortion = FieldDistortion {
    speed: 0.04,
    width: 0x60,
    distortion: 0.2,
    blend: Blend::Alpha,
    color: WAVER_COLOR,
    center: [0, -0x30],
    area: [0.12, 0.6],
    haze_alpha: -0.1,
};
const DEEP_HAZE: ((i32, i32), usize, i32, f32) = ((18, 9), 2, 0x4AB, -0.4);
/// Scripts during which nobody talks.
const QUIET_SCRIPTS: [&str; 2] = ["kireta_label", "hirakenai_label"];

/// A script started at area `area`: whose it is.
pub fn started(f: &mut FieldState, area: usize) {
    let a = f.areas.get(area);
    f.talk.person_area = a.and_then(|a| a.person).map(|_| area);
    f.talk.box_area = a.and_then(|a| a.treasure).map(|_| area);
}

/// Whether a person's script holds the field (or scripts make everyone talk).
fn person_talks(f: &FieldState, person: usize) -> bool {
    f.talk.forced || f.people[person].area.is_some_and(|a| f.talk.person_area == Some(a))
}

/// Whether a box's script holds the field.
fn box_talks(f: &FieldState, number: u32) -> bool {
    f.talk.box_area.and_then(|a| f.areas.get(a)).and_then(|a| a.treasure) == Some(number)
}

/// The way (degrees, half turns of 3.14) something turned by `q` faces.
#[expect(clippy::approx_constant, reason = "the original uses this rounded value")]
fn yaw(q: [f32; 4]) -> f32 {
    let [x, y, z, w] = q;
    (2.0 * (x * z - y * w)).atan2(1.0 - 2.0 * (y * y + z * z)) * 180.0 / 3.14
}

/// Whether people and boxes are left alone this tick (while a spell's end or a door that will not open is told).
pub fn quiet<C>(s: &Scheduler<C>) -> bool {
    QUIET_SCRIPTS.iter().any(|n| s.find_by_name(n).is_some())
}

/// One tick of the people and boxes: who talks, and the forms of thought bodies.
pub fn tick<C: ScriptProcessHost>(ctx: &mut C) {
    let f = ctx.field();
    f.talk.now = Now::Nobody;
    let held = !f.pad;
    let (field, area) = (f.field, f.area);
    for i in 0..f.boxes.len() {
        let f = ctx.field();
        let b = f.boxes[i].clone();
        if !held || !box_talks(f, b.number) {
            continue;
        }
        f.talk.now = Now::Box;
        let focus = &mut f.talk.focus;
        (focus.pos, focus.yaw) = (b.pos, yaw(b.rot));
        if BOX_KINDS.contains(&b.kind) {
            focus.target_y = if b.kind == BOX_TARGET.0 { BOX_TARGET.1 } else { BOX_TARGET.2 };
        }
    }
    for i in 0..ctx.field().people.len() {
        let p = ctx.field().people[i].clone();
        if p.block != 0 && ctx.global().blocks.get(field, (field, area), Kind::PersonOff, p.block) {
            continue;
        }
        let f = ctx.field();
        let named = f.talk.person_camera.as_deref() == Some(p.name.as_str());
        let talks = held && person_talks(f, i);
        let focus =
            |target_y, eye_y| Focus { pos: p.pos, yaw: yaw(p.rot), target_y, eye_y, size: p.camera_size };
        match p.body {
            THOUGHT_BODY if held && (talks || named) => {
                if !p.talking {
                    f.talk.talker = Some(i);
                    if field > LAST_PLAIN_FIELD {
                        field::sound(ctx, FORM_SOUND, true);
                        take_form(ctx, i);
                    }
                }
                let f = ctx.field();
                f.people[i].talking = true;
                (f.talk.now, f.talk.focus) = (Now::Person, focus(BODY_CAMERA.0, BODY_CAMERA.1));
            }
            THOUGHT_BODY => {
                f.people[i].talking = false;
                end_form(ctx, i);
            }
            MODEL if talks => match usize::try_from(p.camera - 1).ok().and_then(|k| MODEL_CAMERAS.get(k)) {
                Some(&(target_y, eye_y)) => {
                    (f.talk.now, f.talk.talker, f.talk.focus) = (Now::Person, None, focus(target_y, eye_y));
                }
                None if p.camera == 0 => f.talk.now = Now::Nobody,
                None => {}
            },
            _ => {}
        }
    }
}

/// A thought body takes form (when no other has).
fn take_form<C: ScriptProcessHost>(ctx: &mut C, person: usize) {
    if ctx.field().talk.form.is_some() {
        return;
    }
    let p = ctx.field().people[person].clone();
    if p.body != THOUGHT_BODY {
        return;
    }
    let n = p.picture;
    let (low, (first, high)) = (&FORM_MODELS, &FORM_MODELS_HIGH);
    let model = match usize::try_from(n) {
        Ok(i) if i < low.len() - 1 => Some(low[i]),
        _ if n >= *first => usize::try_from(n - first).ok().and_then(|i| high.get(i)).copied(),
        _ => None,
    };
    let [x, y, z] = p.pos;
    let unit = model.map(|m| {
        let unit = scene::add_unit_model(ctx, FORM_BUNDLE, FORM_DIR, m);
        let s = ctx.scene();
        s.place_unit_at(unit, [x, y - FORM_RISE, z], people::half_turn(p.rot));
        if n == WIDE_FORM.0 {
            s.set_unit_scale(unit, WIDE_FORM.1);
        }
        s.light_as_people(unit, (FORM_LIGHT, FORM_AMBIENT), FORM_LIGHT_WAY);
        unit
    });
    let points = model.and_then(|m| FORM_EFFECT_POINTS.iter().find(|p| p.0 == m));
    let effects = points.map_or([None; 2], |&(_, a, b)| {
        std::array::from_fn(|i| {
            let d = ctx.scene_file(FORM_EFFECTS_BUNDLE, FORM_EFFECTS[i])?;
            match ParticleEffect::parse(&d) {
                Ok(e) => Some((ctx.scene().add_particle_effect(e), [a, b][i])),
                Err(e) => {
                    log::warn!("{}: {e:#}", FORM_EFFECTS[i]);
                    None
                }
            }
        })
    });
    let form = Form { person, unit, effects };
    let t = &mut ctx.field().talk;
    (t.form, t.form_alpha) = (Some(form), 0);
    follow_form(ctx, form);
}

/// A form's effects are where its model is.
fn follow_form<C: ScriptProcessHost>(ctx: &mut C, form: Form) {
    let Some(id) = form.unit else { return };
    for (n, at) in form.effects.into_iter().flatten() {
        let (scene, view) = ctx.scene_view();
        let Some(unit) = scene.units.iter().find(|u| u.id == id) else { return };
        let pos = view.bone_point(unit, FORM_BONE, at).unwrap_or(unit.place.pos);
        ctx.scene().put_particle_effect(n, pos);
    }
}

/// A thought body's form ends (when it is the one shown).
fn end_form<C: ScriptProcessHost>(ctx: &mut C, person: usize) {
    let t = &mut ctx.field().talk;
    let Some(form) = t.form.filter(|f| f.person == person) else { return };
    (t.form, t.now) = (None, Now::Nobody);
    for (n, _) in form.effects.into_iter().flatten() {
        ctx.scene().remove_effect_object(n);
    }
    if let Some(unit) = form.unit {
        scene::remove_unit(ctx, unit);
    }
}

/// The player is turned to the nearest of eight ways while someone is looked at (the follow camera then catches up
/// at once).
pub fn hold_player<C: ScriptProcessHost>(ctx: &mut C) {
    let f = ctx.field();
    let talking = matches!(f.talk.now, Now::Person | Now::Box);
    if f.pad
        || f.field <= LAST_PLAIN_FIELD
        || !talking
        || f.talk.person_camera.is_some()
        || f.overview.is_some()
    {
        return;
    }
    let follows = f.walk.fixed().is_none();
    let heading = f.walk.face_nearest_way(follows);
    if let Some(u) = ctx.scene().player_unit() {
        let pos = u.place.pos;
        u.stand(pos, heading);
    }
}

/// The talk camera, when it is the one in use: its eye, target and field of view (degrees). It hides the player
/// and fades in when it begins; the follow camera fades back in when it ends.
pub fn camera<C: ScriptProcessHost>(ctx: &mut C) -> Option<([f32; 3], [f32; 3], f32)> {
    let f = ctx.field();
    let mode5 = f.talk.person_camera.is_some();
    let fades = if f.walk.fixed().is_some() { FIXED_FADES } else { FOLLOW_FADES };
    if f.talk.now == Now::Nobody && !mode5 {
        if std::mem::take(&mut f.talk.camera_reset) != 0 {
            let [r, g, b] = fades.1;
            ctx.fade().fade_in(r, g, b, FADE_TICKS);
        }
        return None;
    }
    let first = f.talk.camera_reset == 0;
    let (now, t) = (f.talk.now, f.talk.focus);
    let fovy = match now {
        Now::Box => BOX_FOVY,
        Now::Person => PERSON_FOVY,
        Now::Nobody => ctx.field().walk.view_angle(),
    };
    if let Some(u) = ctx.scene().player_unit() {
        u.shown = false;
    }
    if first && !mode5 {
        let [r, g, b] = fades.0;
        ctx.fade().fade_in(r, g, b, FADE_TICKS);
    }
    let boxed = now == Now::Box;
    ctx.field().talk.camera_reset = if boxed { 2 } else { 1 };
    let (eye, target) = view(&t, boxed);
    Some((eye, target, fovy))
}

/// The talk camera's eye and target looking at `t` (a box's when `boxed`): in front of them, along the way they
/// face.
fn view(t: &Focus, boxed: bool) -> ([f32; 3], [f32; 3]) {
    let [x, y, z] = t.pos;
    let target = [x, t.target_y + y + if boxed { BOX_LIFT } else { 0.0 }, z];
    #[expect(clippy::approx_constant, reason = "the original uses this rounded value")]
    let (s, c) = (-t.yaw * 3.14 / 180.0).sin_cos();
    let (reach, eye_y) = if boxed { (DISTANCE, t.target_y + y) } else { (t.size + DISTANCE, t.eye_y + y) };
    ([s * reach + x, eye_y, c * reach + z], target)
}

/// Thought bodies (not hidden by their block) vanish while they talk, past the overview, and come back after.
pub fn show_bodies<C: ScriptProcessHost>(ctx: &mut C) {
    let (field, area) = (ctx.field().field, ctx.field().area);
    for i in 0..ctx.field().people.len() {
        let p = ctx.field().people[i].clone();
        if p.body != THOUGHT_BODY
            || p.block != 0 && ctx.global().blocks.get(field, (field, area), Kind::PersonOff, p.block)
        {
            continue;
        }
        ctx.scene().show_unit(p.unit, !(p.talking && field > LAST_PLAIN_FIELD));
    }
}

/// One tick of what is drawn for a talking thought body: its form fades in, then breathes, and the screen wavers.
pub fn draw<C: ScriptProcessHost>(ctx: &mut C) {
    let f = ctx.field();
    let (field, area) = (f.field, f.area);
    if field <= LAST_PLAIN_FIELD || f.talk.now != Now::Person {
        return;
    }
    let Some(talker) = f.talk.talker else { return };
    if f.people.get(talker).is_none_or(|p| p.body != THOUGHT_BODY) {
        return;
    }
    let t = &mut f.talk;
    t.form_alpha += FORM_STEP;
    if t.form_alpha < FORM_FULL {
        t.form_wave = 0.0;
    } else {
        t.form_alpha = FORM_FULL;
        t.form_wave += WAVE_STEP;
    }
    let slot = field::person_slot(f, talker);
    let deep = (field, area) == DEEP_HAZE.0 && slot == Some(DEEP_HAZE.1);
    let deep = deep && ctx.global().flag(DEEP_HAZE.2);
    let t = &mut ctx.field().talk;
    if let Some(form) = t.form
        && let Some(unit) = form.unit
    {
        let look = PLACE_LOOKS.iter().find(|(p, _)| *p == (field, area)).map_or(&OTHER_LOOK, |(_, l)| l);
        let power = t.form_alpha as f32 * look.fade * (1.0 / 128.0) + t.form_wave.sin() * look.wave;
        t.waver_color = look.waver;
        ctx.scene_view().1.set_unit_float(unit, "_BlendPower", power);
        follow_form(ctx, form);
    }
    let color = ctx.field().talk.waver_color;
    let haze_alpha = if deep { DEEP_HAZE.3 } else { WAVER.haze_alpha };
    if deep {
        log::warn!("the deeper haze's partial filter is not ported");
    }
    ctx.scene().effects.field_distortion(FieldDistortion { color, haze_alpha, ..WAVER });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ground::Area;

    #[test]
    fn the_camera_stands_in_front_of_who_is_talked_to() {
        // Facing +z (no turn): the camera stands 200 plus their size along +z, at its own height.
        let t = Focus { pos: [10.0, -5.0, 20.0], yaw: 0.0, target_y: -140.0, eye_y: -140.0, size: 30.0 };
        let (eye, target) = view(&t, false);
        assert_eq!(target, [10.0, -145.0, 20.0]);
        assert!((eye[0] - 10.0).abs() < 1e-4 && (eye[2] - 250.0).abs() < 1e-4 && eye[1] == -145.0);
        // A box: its target 60 higher, the camera 200 away at the target's height without the lift.
        let (eye, target) = view(&Focus { target_y: -110.0, ..t }, true);
        assert_eq!((target[1], eye[1]), (-55.0, -115.0));
        assert!((eye[2] - 220.0).abs() < 1e-4);
        // A quarter turn about y faces +x or -x by the original's measure; the camera follows it.
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let q = yaw([0.0, s, 0.0, s]);
        let (eye, _) = view(&Focus { yaw: q, ..t }, false);
        assert!(((eye[0] - 10.0).abs() - 230.0).abs() < 0.5 && (eye[2] - 20.0).abs() < 0.5);
    }

    #[test]
    fn people_talk_while_their_script_runs_or_everyone_must() {
        let mut f = FieldState::default();
        f.add_area(Area::person("01npc_01", [0.0; 3], 160.0, "npctalk_label", 0));
        f.add_area(Area::ball("program_hit", [0.0; 3], 160.0, "itembox_label", 7));
        f.people.push(crate::people::Person {
            unit: 1,
            block: 0,
            point: 0,
            name: "01npc_01".into(),
            area: Some(0),
            pos: [0.0; 3],
            rot: [0.0, 0.0, 0.0, 1.0],
            body: THOUGHT_BODY,
            camera: 0,
            camera_size: 0.0,
            picture: 0,
            talking: false,
        });
        assert!(!person_talks(&f, 0));
        started(&mut f, 0);
        assert!(person_talks(&f, 0) && !box_talks(&f, 7));
        started(&mut f, 1);
        assert!(!person_talks(&f, 0) && box_talks(&f, 7) && !box_talks(&f, 8));
        f.talk.forced = true;
        assert!(person_talks(&f, 0));
        // Only forcing outlives a new area.
        assert!(f.talk.entering().forced && f.talk.entering().box_area.is_none());
    }
}
