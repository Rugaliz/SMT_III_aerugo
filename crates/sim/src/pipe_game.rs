//! A ride through an Amala pipe: the tube, the hero and all that comes along it shown by the rules of [`crate::pipe`],
//! the camera, sounds and effects, and what the ride brings at its end.

use std::rc::Rc;

use crate::battle::item_name;
use crate::event::EventHost;
use crate::field;
use crate::guide::GuideOp;
use crate::input::Check;
use crate::message::Notice;
use crate::particles::{ParticleEffect, Picture};
use crate::pipe::{self, Flight, Keys, Piece, Show, Skill, Tube, V2};
use crate::process::{ProcessFn, ProcessId, Scheduler};
use crate::scene;
use crate::script_params::hero_stat;
use crate::sequence::{CallData, SequenceHooks};

pub const SEQUENCE: i32 = 0x13;
const PROCESS: &str = "PipeMain";
const PRIORITY: u32 = 1000;
const BUNDLE: &str = "pipe_common";
const MODELS: &str = "charactor/e/pipedata";
const HERO_MODEL: (&str, &str) = ("charactor/e/player_tatoo", "plyer_tatoo_pipe");
const MESSAGES: &str = "dds3data/pipe/pipemes.bmd.bytes";
const TEXTS: &str = "PIPEMES";
const MUSIC: &str = "F059_01";
const GUIDE: &str = "PIPE01";
/// The guide goes after so many ticks.
const GUIDE_TICKS: i32 = 0xF0;
/// Buttons, and the way keys are read here.
const CONFIRM: u32 = 3;
const LEFT: u32 = 4;
const RIGHT: u32 = 5;
const UP: u32 = 6;
const DOWN: u32 = 7;
const OWN: i32 = 5;
const NOWHERE: (i32, i32) = (999, 0);

const FOVY: f32 = 0.879_645_94;
/// How far the camera is behind, and how far below the axis it comes.
const BACK: f32 = 600.0;
const BELOW: f32 = 50.0;
/// The camera waits here, then swings after the hero until he appears.
const WAITS: i32 = 480;
/// How a hurt shakes the camera, tick by tick.
const QUAKE: [f32; 6] = [30.0, -30.0, 20.0, -20.0, 10.0, -10.0];
/// All light comes from here.
const LIGHT_WAY: [f32; 3] = [0.0, 1.0, 0.5];
const FOG: [f32; 4] = [255.0, 0.0, 3000.0, 100_000.0];
/// The screen's trail: always, and for ten ticks after a hurt (bytes).
const TRAIL: [u8; 4] = [0x8A, 0x8A, 0x8A, 0x2E];
const TRAIL_HURT: [u8; 4] = [0x8A, 0x8A, 0x8A, 0x5C];
const TRAIL_HURT_TICKS: i32 = 10;

const FADE_IN: u16 = 0x3C;
const FADE_OUT: u16 = 0x3C;
const RESULT_FADE: u16 = 0x1E;

/// Effects: their file, the places there are for them, and whether they stay with the hero (`false`: move on).
const HURTS: [&str; 2] = ["DAMAGE01", "DAMAGE03"];
const BURSTS: [&str; 3] = ["BRAKE01", "BRAKE02", "CEL01"];
const STRIKE: &str = "FPS3";
const STRIKE_TICKS: i32 = 14;
const EFFECT_PLACES: usize = 10;
const STRIKE_PLACES: usize = 5;
/// The effect with a picture of its own.
const OWN_PICTURE: (&str, &str) = ("CEL01", "dds3data/pipe/CEL01.tga");

/// Sounds of the hero's marks, of a strike (one of five) and of something bursting.
const SOUNDS: [(u16, &str); 5] = [
    (pipe::WON, "F059_74"),
    (pipe::WON_RED, "F059_75"),
    (pipe::WON_BOX, "F059_76"),
    (pipe::HURT, "F059_72"),
    (pipe::LOST, "F059_79"),
];
const STRIKE_SOUNDS: [&str; 5] = ["F059_53_0", "F059_53_1", "F059_53_2", "F059_53_3", "F059_53_4"];
const BURST_SOUND: &str = "F059_78";

/// The messages: magatsuhi won, an item won, and all of it won.
const M_WON: i32 = 0;
const M_ITEM: i32 = 1;
const M_ALL: i32 = 2;
/// What the boxes hold, by the pipe's group.
const ITEMS: [[i32; 10]; 7] = [
    [2, 2, 2, 2, 3, 3, 3, 6, 6, 4],
    [16, 16, 17, 17, 15, 15, 18, 19, 19, 13],
    [108, 108, 108, 105, 105, 98, 110, 111, 106, 104],
    [54, 54, 54, 55, 55, 14, 14, 52, 53, 7],
    [2, 2, 2, 2, 6, 6, 6, 3, 3, 11],
    [54, 54, 54, 34, 35, 55, 55, 58, 36, 37],
    [98, 103, 102, 101, 100, 99, 97, 111, 96, 61],
];

/// How pieces of the tube are turned, by the ways they come from and go to.
#[rustfmt::skip]
const TURNS: [(u8, u8, [f32; 4]); 30] = [
    (1, 2, [0.0, 0.0, 0.0, 1.0]), (1, 3, [0.0, H, 0.0, H]), (1, 4, [0.0, -H, 0.0, H]),
    (1, 5, [0.0, 1.0, 0.0, 0.0]), (1, 6, [0.0, 0.0, 0.0, 1.0]),
    (2, 1, [0.0, H, H, 0.0]), (2, 3, [-0.5, -0.5, -0.5, -0.5]), (2, 4, [0.5, -0.5, -0.5, 0.5]),
    (2, 5, [H, 0.0, 0.0, H]), (2, 6, [H, 0.0, 0.0, H]),
    (3, 1, [-0.5, -0.5, -0.5, 0.5]), (3, 2, [0.0, 0.0, -H, H]), (3, 4, [0.0, 0.0, -H, H]),
    (3, 5, [-H, -H, 0.0, 0.0]), (3, 6, [0.5, 0.5, -0.5, 0.5]),
    (4, 1, [-0.5, 0.5, 0.5, 0.5]), (4, 2, [0.0, 0.0, H, H]), (4, 3, [0.0, 0.0, H, H]),
    (4, 5, [-H, H, 0.0, 0.0]), (4, 6, [0.5, -0.5, 0.5, 0.5]),
    (5, 1, [H, 0.0, 0.0, -H]), (5, 2, [-H, 0.0, 0.0, H]), (5, 3, [-0.5, 0.5, -0.5, 0.5]),
    (5, 4, [-0.5, -0.5, 0.5, 0.5]), (5, 6, [0.0, H, -H, 0.0]),
    (6, 1, [0.0, 0.0, -1.0, 0.0]), (6, 2, [0.0, 0.0, 1.0, 0.0]), (6, 3, [-H, 0.0, -H, 0.0]),
    (6, 4, [H, 0.0, -H, 0.0]), (6, 5, [1.0, 0.0, 0.0, 0.0]),
];
const H: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// What a door asks for: the pipe, and the field it leads from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Call {
    pub pipe: i32,
    pub from: i32,
}

/// A sum that was won, rising: which it is, how much, whether it is more than the least, and after a red one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sum {
    pub id: u32,
    pub value: i32,
    pub great: bool,
    pub again: bool,
}

/// Ticks a sum is shown (of a red one: one more).
const SUM_TICKS: i32 = 15;
const SUMS: usize = 15;

type V3 = [f32; 3];
type Quat = [f32; 4];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    #[default]
    Load,
    Flies,
    /// The last fade is on.
    Fades,
    /// The results: whether a message is up.
    Results(bool),
    Leaves(i32),
}

/// Whose places effects keep: the hero's, or a place of their own that moves on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stays {
    WithHero,
    MovesOn,
    Strikes(i32),
}

#[derive(Clone, Copy, Debug)]
struct Playing {
    file: &'static str,
    number: i32,
    offset: i32,
    pos: V2,
    stays: Stays,
}

/// A model for something in the tube, or a piece of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Thing(u8, usize),
    /// The glow at a red one.
    Glow(usize),
    Piece(usize),
}

#[derive(Clone, Default)]
struct Ride {
    call: Option<Call>,
    step: Step,
    flight: Option<Flight>,
    hero: Option<i32>,
    lines: Option<i32>,
    units: Vec<(What, i32)>,
    camera: Option<i32>,
    /// The camera's place, what it looks at and which way is up for it.
    eye: V3,
    target: V3,
    up: V3,
    /// The camera begins on the other side.
    other_side: bool,
    playing: Vec<Playing>,
    sums: Vec<(Sum, i32)>,
    sum_count: u32,
    hurt_trail: i32,
    guide: i32,
    notice: Notice,
    /// Messages still to come.
    all: bool,
    won: bool,
    boxes: i32,
}

pub fn hooks<C: EventHost>() -> SequenceHooks<C> {
    SequenceHooks { start: Some(start::<C>), end: Some(end::<C>), check: Some(check::<C>) }
}

fn start<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, _back: bool, data: Option<CallData>) -> i32 {
    let call = data.as_ref().and_then(|d| d.downcast_ref::<Call>()).copied();
    let call = call.unwrap_or(Call { pipe: 1, from: 0 });
    log::info!("Amala pipe {} from field {}", call.pipe, call.from);
    ctx.fade().fade_out(0, 0, 0, 0);
    let appendix = ctx.language_appendix();
    ctx.load_event_bundle(BUNDLE);
    ctx.load_event_bundle(&format!("{BUNDLE}{appendix}"));
    let ride = Ride { call: Some(call), other_side: other_side(call), ..Ride::default() };
    s.start(PROCESS, PRIORITY, 1, 1, Some(ProcessFn(run::<C>)), None, Some(Box::new(ride)));
    1
}

/// Whether the camera begins on the other side: going back up.
fn other_side(c: Call) -> bool {
    match c.from {
        41 => c.pipe == 1,
        42 => c.pipe < 4,
        43 => c.pipe < 6,
        44 => c.pipe < 8,
        45 => true,
        _ => false,
    }
}

fn check<C: EventHost>(_: &mut C, s: &mut Scheduler<C>) -> i32 {
    i32::from(s.find_by_name(PROCESS).is_none())
}

fn end<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>) -> i32 {
    s.kill_by_name(ctx, PROCESS, 1);
    ctx.field_view().show_sums(None);
    ctx.guide(GuideOp::Off);
    ctx.scene().effects.blur_off(0);
    ctx.scene().begin(0);
    ctx.scene().blank = true;
    field::after_event(ctx, s)
}

fn run<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    let mut r = s.data_mut(id)?.downcast_mut::<Ride>()?.clone();
    let on = r.tick(ctx);
    *s.data_mut(id)?.downcast_mut::<Ride>()? = r;
    if !on {
        s.request_end(id);
    }
    None
}

/// A model of the pipes, turned as it is told (not half around, as people are).
fn model_unit<C: EventHost>(ctx: &mut C, folder: &str, model: &str) -> i32 {
    let u = scene::add_unit_model(ctx, BUNDLE, folder, model);
    if let Some(m) = ctx.scene().unit_mut(u) {
        m.half_turn = false;
    }
    u
}

fn sound<C: EventHost>(ctx: &mut C, name: &str) {
    let (sounds, backend) = ctx.sounds();
    sounds.play_effect_named(backend, name);
}

fn add(a: V3, b: V3, by: f32) -> V3 {
    std::array::from_fn(|k| a[k] + b[k] * by)
}

/// Between the original's axes and the shown ones: the second axis turns over.
fn over([x, y, z]: V3) -> V3 {
    [x, -y, z]
}

/// Which way is up on the screen, for a tube's own way up (which is down for who flies in it).
fn upright(up: V3) -> V3 {
    over(up).map(|v| -v)
}

/// A shown rotation as units and cameras take it.
fn taken([x, y, z, w]: Quat) -> Quat {
    [x, -y, z, w]
}

/// The rotation whose forward (z) is `forward`, its up as near `up` as can be.
fn facing(forward: V3, up: V3) -> Quat {
    let f = pipe::unit(forward);
    let r = pipe::unit(pipe::cross(up, f));
    let u = pipe::cross(f, r);
    from_columns([r, u, f])
}

/// The rotation that takes the axes to these.
fn from_columns([r, u, f]: [V3; 3]) -> Quat {
    let trace = r[0] + u[1] + f[2];
    let q = if trace > 0.0 {
        [u[2] - f[1], f[0] - r[2], r[1] - u[0], 1.0 + trace]
    } else if r[0] >= u[1] && r[0] >= f[2] {
        [1.0 + r[0] - u[1] - f[2], u[0] + r[1], f[0] + r[2], u[2] - f[1]]
    } else if u[1] >= f[2] {
        [u[0] + r[1], 1.0 + u[1] - r[0] - f[2], f[1] + u[2], f[0] - r[2]]
    } else {
        [f[0] + r[2], f[1] + u[2], 1.0 + f[2] - r[0] - u[1], r[1] - u[0]]
    };
    scene::quat_normalized(q)
}

/// The hero's own turn, once he flies: his back to the camera, upright for it.
fn hero_turn(at: V3, eye: V3, up: V3) -> Quat {
    let look = facing(over(pipe::sub(eye, at)), upright(up));
    scene::quat_mul(look, [0.0, 0.0, 1.0, 0.0])
}

/// The speed lines' turn. (The original loses their rotation but for a half turn when they go nearly backward.)
fn lines_turn(along: V3, up: V3) -> Quat {
    let (d, u) = (pipe::unit(along), pipe::unit(up));
    let s = pipe::unit(pipe::cross(d, u));
    // The axes after the quarter turn that lays the lines along the tube: side, down, along.
    let m = [s[0], -u[1], d[2]];
    if m[0] + m[1] + m[2] >= 0.0 {
        [0.0, 0.0, 0.0, 1.0]
    } else if m[0] > m[1] && m[0] > m[2] {
        [1.0, 0.0, 0.0, 0.0]
    } else if m[1] >= m[2] {
        [0.0, 1.0, 0.0, 0.0]
    } else {
        [0.0, 0.0, 1.0, 0.0]
    }
}

fn piece_look(p: Piece) -> (&'static str, Quat) {
    let turn = TURNS.iter().find(|t| (t.0, t.1) == (p.from, p.to));
    let model = match (p.straight(), p.wide) {
        (true, _) => "pipe1",
        (false, false) => "pipe3",
        (false, true) => "pipe2",
    };
    (model, turn.map_or([0.0, 0.0, 0.0, 1.0], |t| t.2))
}

fn thing_model(id: u8) -> Option<&'static str> {
    Some(match id {
        pipe::BIG => "pipe_blood1",
        pipe::SMALL => "pipe_blood2",
        pipe::MAGATSUHI | pipe::MUCH => "pipe_maka1",
        pipe::RED => "pipe_maka2",
        pipe::BOX => "pipe_jewel1",
        pipe::LOST_MAGATSUHI => "makka_lost",
        pipe::LOST_BOX => "jewel_lost",
        _ => return None,
    })
}

/// The pipe's group, for what its boxes hold.
fn group(pipe: i32) -> usize {
    match pipe {
        1 => 0,
        ..10 => (pipe / 2).max(0) as usize,
        10 => 5,
        _ => 6,
    }
}

impl Ride {
    /// One tick; whether the ride goes on.
    fn tick<C: EventHost>(&mut self, ctx: &mut C) -> bool {
        match self.step {
            Step::Load => {
                if ctx.event_bundle_loaded(BUNDLE) && !self.set_up(ctx) {
                    return false;
                }
            }
            Step::Flies | Step::Fades => self.fly(ctx),
            Step::Results(up) => self.results(ctx, up),
            Step::Leaves(n) if n > i32::from(RESULT_FADE) => {
                ctx.with_messages(|m, env| self.notice.end(m, env));
                return false;
            }
            Step::Leaves(n) => self.step = Step::Leaves(n + 1),
        }
        true
    }

    fn set_up<C: EventHost>(&mut self, ctx: &mut C) -> bool {
        let pipe = self.call.map_or(1, |c| c.pipe);
        let path = format!("dds3data/pipe/PIPE_{pipe:02}.DAT.bytes");
        let tube = ctx.event_file(BUNDLE, &path).map(|d| Tube::parse(&d));
        let Some(Ok(tube)) = tube else {
            log::error!("{path} cannot be read");
            return false;
        };
        let g = ctx.global();
        let skill = Skill::new(hero_stat(g, 0), hero_stat(g, 4), hero_stat(g, 5));
        self.flight = Some(Flight::new(tube, skill));
        ctx.scene_view().1.hide_field();
        ctx.scene().begin_area(NOWHERE);
        ctx.load_more_text(BUNDLE, TEXTS);
        self.hero = Some(model_unit(ctx, HERO_MODEL.0, HERO_MODEL.1));
        self.lines = Some(model_unit(ctx, MODELS, "speed_line"));
        let scene = ctx.scene();
        for u in [self.hero, self.lines].into_iter().flatten() {
            scene.show_unit(u, false);
        }
        scene.set_light_color(0, [1.0; 3]);
        scene.set_ambient(0, [1.0; 3]);
        scene.set_light_dir(0, LIGHT_WAY);
        scene.set_fog_color(0, [0.0; 3]);
        scene.set_fog(0, FOG);
        scene.effects.set_blur(0.0, 1.0, 1);
        scene.effects.set_blur_area([0, 0]);
        scene.effects.set_blur_color(TRAIL);
        scene.effects.blur_on(0);
        let camera = scene.create_camera();
        scene.select_camera_fovy(camera, FOVY);
        self.camera = Some(camera);
        let (sounds, backend) = ctx.sounds();
        sounds.load_effects(BUNDLE);
        sounds.play_music_named(backend, MUSIC);
        ctx.fade().fade_in(0, 0, 0, FADE_IN);
        ctx.guide(GuideOp::Show { name: GUIDE, context: OWN });
        self.step = Step::Flies;
        true
    }

    fn fly<C: EventHost>(&mut self, ctx: &mut C) {
        let Some(mut f) = self.flight.take() else { return };
        f.advance();
        if self.step == Step::Flies && f.fades() {
            ctx.fade().fade_out(0xFF, 0xFF, 0xFF, FADE_OUT);
            self.step = Step::Fades;
        }
        if f.over() {
            self.land(ctx, &f);
            self.flight = Some(f);
            return;
        }
        let held = |ctx: &mut C, b| ctx.name_pad(b, OWN, Check::Press);
        let keys = Keys {
            up: held(ctx, UP),
            down: held(ctx, DOWN),
            left: held(ctx, LEFT),
            right: held(ctx, RIGHT),
            strike: ctx.name_pad(CONFIRM, OWN, Check::Trigger),
        };
        let ended = self.hero.is_some_and(|u| ctx.scene_view().1.motion_ended(u));
        f.tick(keys, ended, ctx.scene().effect_random());
        for s in std::mem::take(&mut f.show) {
            self.show(ctx, s);
        }
        self.aim(&mut f);
        self.place(ctx, &f);
        self.run_effects(ctx, &f);
        self.hear(ctx, &mut f);
        self.sums.retain_mut(|s| {
            s.1 -= 1;
            s.1 > 0
        });
        let sums: Vec<Sum> = self.sums.iter().map(|s| s.0).collect();
        ctx.field_view().show_sums(Some(&sums));
        let trail = if self.hurt_trail > 0 { TRAIL_HURT } else { TRAIL };
        self.hurt_trail = (self.hurt_trail - 1).max(0);
        ctx.scene().effects.set_blur_color(trail);
        self.guide += 1;
        if self.guide == GUIDE_TICKS {
            ctx.guide(GuideOp::Off);
        }
        self.flight = Some(f);
    }

    fn show<C: EventHost>(&mut self, ctx: &mut C, what: Show) {
        match what {
            Show::Motion(n) => {
                if let Some(u) = self.hero {
                    ctx.scene_view().1.set_motion_parameter(u, n);
                }
            }
            Show::Hurt(offset, pos) => {
                self.hurt_trail = TRAIL_HURT_TICKS;
                for file in HURTS {
                    self.play(ctx, file, (offset, pos), Stays::WithHero);
                }
            }
            Show::Burst(offset, pos) => {
                for file in BURSTS {
                    self.play(ctx, file, (offset + 5, pos), Stays::MovesOn);
                }
            }
            Show::Strike(offset, pos) => {
                self.play(ctx, STRIKE, (offset, pos), Stays::Strikes(STRIKE_TICKS));
            }
            Show::Won { value, red, reds } => {
                if self.sums.len() < SUMS {
                    self.sum_count += 1;
                    let sum = Sum { id: self.sum_count, value, great: value != 5, again: reds != 0 };
                    self.sums.push((sum, SUM_TICKS + i32::from(red)));
                }
            }
        }
    }

    fn play<C: EventHost>(
        &mut self,
        ctx: &mut C,
        file: &'static str,
        (offset, pos): (i32, V2),
        stays: Stays,
    ) {
        let most = if file == STRIKE { STRIKE_PLACES } else { EFFECT_PLACES };
        if self.playing.iter().filter(|p| p.file == file).count() >= most {
            return;
        }
        let path = format!("dds3data/pipe/{file}.D3P.bytes");
        let Some(d) = ctx.event_file(BUNDLE, &path) else { return log::warn!("{path} is missing") };
        match ParticleEffect::parse(&d) {
            Ok(mut e) => {
                if file == OWN_PICTURE.0 && e.own_picture().is_some() {
                    e.set_picture(Picture::File { bundle: BUNDLE.into(), path: OWN_PICTURE.1.into() });
                }
                let number = ctx.scene().add_particle_effect(e);
                self.playing.push(Playing { file, number, offset, pos, stays });
            }
            Err(e) => log::warn!("{path}: {e:#}"),
        }
    }

    fn run_effects<C: EventHost>(&mut self, ctx: &mut C, f: &Flight) {
        let hero = f.hero().map_or([0.0; 2], |h| h.pos);
        self.playing.retain_mut(|p| {
            let on = match &mut p.stays {
                Stays::WithHero => {
                    p.offset = f.offset;
                    true
                }
                Stays::MovesOn => {
                    p.offset += 6;
                    true
                }
                Stays::Strikes(left) => {
                    p.offset = f.offset + 4;
                    p.pos = [hero[0] - 16.0, hero[1] - 48.0];
                    *left -= 1;
                    *left > 0
                }
            };
            if on && ctx.scene().particle_effect_lasts(p.number) {
                ctx.scene().put_particle_effect(p.number, f.tube.point(p.offset, p.pos));
                true
            } else {
                ctx.scene().remove_effect_object(p.number);
                false
            }
        });
    }

    /// Where the camera stands.
    fn aim(&mut self, f: &mut Flight) {
        let o = f.offset;
        let axis = |i: i32| {
            let last = f.tube.axis.len().saturating_sub(1);
            f.tube.axis.get((i.max(0) as usize).min(last)).copied().unwrap_or_default()
        };
        let (at, up) = axis(o);
        let ahead = if o < pipe::FLIES { 10 } else { 1 };
        let way = pipe::unit(pipe::sub(axis(o + ahead).0, at));
        let hero = f.hero().map_or([0.0; 2], |h| h.pos);
        self.target = f.tube.point(o, hero);
        if o >= pipe::FLIES {
            self.eye = add(add(self.target, way, -BACK), up, -BELOW);
            self.up = up;
        } else if o >= pipe::APPEARS {
            let mut rise = -100.0 + (o - pipe::APPEARS) as f32 / 120.0 * BELOW;
            // Not out of the tube.
            let room = BELOW + (500.0f32 * 500.0 - hero[0] * hero[0]).max(0.0).sqrt();
            if (hero[1] + rise).abs() > room {
                rise = -(room - hero[1].abs());
            }
            self.eye = add(add(self.target, way, -BACK), up, rise);
        } else {
            let t = ((o - WAITS) as f32 / 200.0).max(0.0);
            let share = 1.0 - (1.0 - t) * (1.0 - t);
            let i = if t > 0.0 { ((o - WAITS) as f32 * share + WAITS as f32) as i32 } else { WAITS };
            let rise = if self.other_side { -400.0 + 300.0 * share } else { 400.0 - 500.0 * share };
            self.eye = add(add(axis(i).0, way, -BACK), up, rise);
            let (s, c) = (share * std::f32::consts::FRAC_PI_2).sin_cos();
            self.up = [0.0, if self.other_side { -c } else { c }, s];
        }
        if f.quake != 0 {
            let by = QUAKE.get((6 - f.quake).max(0) as usize).copied().unwrap_or(0.0);
            f.quake -= 1;
            self.target = add(self.target, pipe::unit(up), by);
            self.eye = add(self.eye, pipe::unit(up), by);
        }
    }

    fn place<C: EventHost>(&mut self, ctx: &mut C, f: &Flight) {
        let look = facing(over(pipe::sub(self.target, self.eye)), upright(self.up));
        if let Some(c) = self.camera {
            ctx.scene().set_camera_pos(c, self.eye);
            ctx.scene().set_camera_rot(c, taken(look));
        }
        let hero = f.hero().copied();
        let mut turn = [0.0, 1.0, 0.0, 0.0];
        if let Some(h) = hero {
            let at = f.tube.point(h.offset, h.pos);
            if f.offset >= pipe::FLIES {
                turn = hero_turn(at, self.eye, self.up);
            }
            let along = |i: i32| f.tube.axis.get(i as usize).map_or([0.0; 3], |a| a.0);
            let way = pipe::sub(along(f.offset + 1), along(f.offset));
            let up = f.tube.axis.get(f.offset as usize).map_or([0.0; 3], |a| a.1);
            let seen = f.offset > pipe::APPEARS;
            let alpha = if f.offset < pipe::FADED_IN {
                1.0 - (pipe::FADED_IN - 1 - f.offset) as f32 / 28.0
            } else {
                1.0
            };
            for (u, turn) in [(self.hero, turn), (self.lines, lines_turn(way, up))] {
                let Some(u) = u else { continue };
                ctx.scene().place_unit_at(u, at, taken(turn));
                ctx.scene().show_unit(u, seen);
                ctx.scene().fade_unit(u, 0, alpha.clamp(0.0, 1.0));
            }
        }
        // (Things at the hero have his turn, upside down.)
        let turned = scene::quat_mul(turn, [0.0, 0.0, 1.0, 0.0]);
        let mut kept = Vec::new();
        for t in f.things.iter().flatten() {
            let Some(model) = thing_model(t.id) else { continue };
            let id = if t.id == pipe::MUCH { pipe::MAGATSUHI } else { t.id };
            let u = self.unit(ctx, What::Thing(id, t.slot), model);
            kept.push(What::Thing(id, t.slot));
            let at = f.tube.point(t.offset, t.pos);
            let at_hero = [pipe::LOST_MAGATSUHI, pipe::LOST_BOX].contains(&t.id);
            let turn = if at_hero { taken(turned) } else { [0.0, 0.0, 0.0, 1.0] };
            let scene = ctx.scene();
            scene.place_unit_at(u, at, turn);
            scene.set_unit_scale(u, [t.scale; 3]);
            scene.fade_unit(u, 0, (t.alpha as f32 / 128.0).min(1.0));
            if t.id == pipe::RED {
                let u = self.unit(ctx, What::Glow(t.slot), "zmakka_effect");
                kept.push(What::Glow(t.slot));
                // Half a unit nearer.
                let ahead = over(forward(turned)).map(|v| v * 50.0);
                ctx.scene().place_unit_at(u, add(at, ahead, 1.0), taken(turned));
            }
        }
        for s in &f.standing {
            let what = What::Piece(s.piece);
            let (model, turn) = piece_look(f.tube.pieces[s.piece]);
            let u = self.unit(ctx, what, model);
            kept.push(what);
            let at = f.tube.axis.get(s.offset as usize).map_or([0.0; 3], |a| a.0);
            ctx.scene().place_unit_at(u, at, taken(turn));
        }
        self.units.retain(|(w, u)| {
            let on = kept.contains(w);
            if !on {
                scene::remove_unit(ctx, *u);
            }
            on
        });
    }

    fn unit<C: EventHost>(&mut self, ctx: &mut C, what: What, model: &str) -> i32 {
        if let Some(u) = self.units.iter().find(|u| u.0 == what) {
            return u.1;
        }
        let u = model_unit(ctx, MODELS, model);
        self.units.push((what, u));
        u
    }

    fn hear<C: EventHost>(&mut self, ctx: &mut C, f: &mut Flight) {
        let marks = f.take_sounds();
        for (mark, name) in SOUNDS {
            if marks & mark != 0 {
                sound(ctx, name);
            }
        }
        if marks & pipe::STRUCK != 0 {
            let n = ctx.scene().effect_random().next_u32() as usize % STRIKE_SOUNDS.len();
            sound(ctx, STRIKE_SOUNDS[n]);
        }
        for t in f.things.iter().flatten() {
            if t.marks & pipe::BURSTS != 0 && t.id != pipe::HERO {
                sound(ctx, BURST_SOUND);
            }
        }
    }

    /// The tube is behind: only its results are left.
    fn land<C: EventHost>(&mut self, ctx: &mut C, f: &Flight) {
        let (sounds, backend) = ctx.sounds();
        let n = sounds.music_number(MUSIC);
        sounds.fade_out_music_number(backend, n);
        for (_, u) in self.units.drain(..) {
            scene::remove_unit(ctx, u);
        }
        for p in self.playing.drain(..) {
            ctx.scene().remove_effect_object(p.number);
        }
        for u in [self.hero.take(), self.lines.take()].into_iter().flatten() {
            scene::remove_unit(ctx, u);
        }
        ctx.field_view().show_sums(None);
        ctx.scene().effects.blur_off(0);
        log::info!("the pipe is over: {} magatsuhi, {} boxes, hurt {:?}", f.magatsuhi, f.boxes, f.hurt);
        (self.all, self.won, self.boxes) = (f.complete(), true, f.boxes);
        match ctx.event_file(BUNDLE, MESSAGES) {
            Some(d) => ctx.with_messages(|m, _| self.notice.open(d, m)),
            None => log::error!("the pipe's messages are missing"),
        }
        ctx.fade().fade_in(0xFF, 0xFF, 0xFF, RESULT_FADE);
        self.step = Step::Results(false);
    }

    /// The messages one after another, then the harm done.
    fn results<C: EventHost>(&mut self, ctx: &mut C, up: bool) {
        if up {
            if ctx.with_messages(|m, env| self.notice.update(m, env)).is_none() {
                return;
            }
            ctx.with_messages(|m, env| self.notice.close(m, env));
            self.step = Step::Results(false);
        }
        let Some(f) = &self.flight else { return };
        let mut say = |n: i32, texts: [Option<String>; 2]| {
            ctx.with_messages(|m, env| {
                for (i, t) in texts.into_iter().enumerate() {
                    if let Some(t) = t {
                        self.notice.set_variable(i as i32, t, m);
                    }
                }
                self.notice.start(n, m, env);
            });
        };
        if std::mem::take(&mut self.all) {
            say(M_ALL, [None, None]);
        } else if std::mem::take(&mut self.won) {
            let n = f.magatsuhi;
            say(M_WON, [Some(n.to_string()), None]);
            let g = ctx.global();
            g.macca = (g.macca + n).clamp(0, crate::battle::MOST_MACCA);
        } else if self.boxes > 0 {
            self.boxes -= 1;
            let pipe = self.call.map_or(1, |c| c.pipe);
            let n = ctx.scene().effect_random().next_u32() as usize % 10;
            let item = ITEMS[group(pipe)][n];
            let name = item_name(ctx, item as u16);
            let mut say = |n: i32, name: String| {
                ctx.with_messages(|m, env| {
                    self.notice.set_variable(0, name, m);
                    self.notice.set_variable(1, "1".into(), m);
                    self.notice.start(n, m, env);
                });
            };
            say(M_ITEM, name);
            ctx.global().add_item(item, 1);
        } else {
            let difficulty = ctx.config_value(crate::script_process::CONFIG_DIFFICULTY);
            harm(&mut ctx.global().party, f.hurt, difficulty);
            ctx.fade().fade_out(0xFF, 0xFF, 0xFF, RESULT_FADE);
            self.step = Step::Leaves(0);
            return;
        }
        self.step = Step::Results(true);
    }
}

/// Which way something turned by `q` faces.
fn forward([x, y, z, w]: Quat) -> V3 {
    [2.0 * (x * z + w * y), 2.0 * (y * z - w * x), 1.0 - 2.0 * (x * x + y * y)]
}

/// What being hurt costs everyone who fights along: a tenth of their health for each big thing, three hundredths
/// for each small one; never the last of it.
fn harm(party: &mut [crate::global::Unit], (big, small): (i32, i32), difficulty: i32) {
    if big == 0 && small == 0 {
        return;
    }
    for u in party.iter_mut().filter(|u| u.flag & 2 != 0 && u.hp != 0) {
        let hp = i32::from(u.hp);
        let loss = hp * 10 / 100 * big + hp * 3 / 100 * small;
        let loss = match difficulty {
            0 => loss * 30 / 100,
            2 => loss * 3,
            _ => loss,
        };
        u.hp = (hp - loss.max(1)).max(1) as u16;
    }
}

/// Ride pipe `pipe` from field `from`.
pub fn call<C>(s: &mut Scheduler<C>, pipe: i32, from: i32) {
    crate::sequence::call(s, SEQUENCE, Some(Rc::new(Call { pipe, from }) as CallData), 4, false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::global::Unit;

    #[test]
    fn the_camera_follows_through_the_tube() {
        // A straight tube along the second axis, the third up.
        let axis = (0..3000).map(|i| ([0.0, 40.0 * i as f32, 0.0], [0.0, 0.0, 1.0])).collect();
        let mut f = Flight::new(Tube::along(axis), Skill::default());
        let near = |a: V3, b: V3| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.6);
        let cases = [
            (300, false, [0.0, 18600.0, 400.0], [0.0, 1.0, 0.0]),
            (300, true, [0.0, 18600.0, -400.0], [0.0, -1.0, 0.0]),
            (500, false, [0.0, 18720.0, 305.0], [0.0, 0.96, 0.29]),
            (500, true, [0.0, 18720.0, -343.0], [0.0, -0.96, 0.29]),
            (600, false, [0.0, 22600.0, -20.0], [0.0, 0.25, 0.97]),
            (700, false, [0.0, 27400.0, -91.67], [0.0, 0.25, 0.97]),
            (2500, false, [0.0, 99400.0, -50.0], [0.0, 0.0, 1.0]),
        ];
        let mut r = Ride::default();
        for (o, other_side, eye, up) in cases {
            (f.offset, r.other_side) = (o, other_side);
            r.aim(&mut f);
            assert!(near(r.eye, eye) && near(r.up, up), "{o}: {:?} {:?}", r.eye, r.up);
        }
    }

    #[test]
    fn being_hurt_costs_health() {
        let unit = |flag, hp| Unit { flag, hp, ..Unit::default() };
        let mut p = [unit(3, 200), unit(1, 200), unit(2, 5), unit(2, 0)];
        harm(&mut p, (2, 1), 1);
        assert_eq!(p.each_ref().map(|u| u.hp), [154, 200, 4, 0]);
        harm(&mut p, (0, 0), 1);
        assert_eq!(p[0].hp, 154);
        harm(&mut p, (9, 9), 2);
        assert_eq!(p[0].hp, 1);
    }

    #[test]
    fn rotations_take_the_axes_along() {
        let q = facing([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        assert!(forward(q).iter().zip([1.0, 0.0, 0.0]).all(|(a, b)| (a - b).abs() < 1e-5));
        assert!(TURNS.iter().all(|t| (t.2.iter().map(|v| v * v).sum::<f32>() - 1.0).abs() < 1e-5));
        assert_eq!(lines_turn([0.0, 40.0, 0.0], [0.0, 0.0, 1.0]), [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(lines_turn([0.0, -0.7, -40.5], [0.0, 1.0, -0.02]), [1.0, 0.0, 0.0, 0.0]);
    }
}
