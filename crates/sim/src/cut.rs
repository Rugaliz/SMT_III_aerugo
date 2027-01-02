//! Pre-animated cuts of events: a stage with its own cameras, units posed frame by frame, and keys that switch
//! cameras, show units, change lights, fog and the sky, and play sounds as the frames go by.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::cut_files::{
    CutBlur, CutDistortion, CutFilter, CutFog, CutKey, CutLight, CutMultiBlur, CutScript, CutStage,
};
use crate::effects::{self, Effect};
use crate::magatsuhi::Magatsuhi;
use crate::process::{ProcessFn, ProcessId, Scheduler};
use crate::scene;
use crate::screen_effects::Blend;
use crate::script_process::ScriptProcessHost;
use crate::sky;
use crate::sound;

/// Kinds of keys.
/// Seconds music fades in over.
const MUSIC_FADE_IN: f32 = 1.0;
const UNIT: u16 = 1;
const CAMERA: u16 = 2;
const EFFECT: u16 = 3;
const SOUND: u16 = 5;
const FADE: u16 = 6;
const QUAKE: u16 = 7;
const LIGHT_LINK: u16 = 9;
const SCENE_LIGHT: u16 = 10;
const FOG: u16 = 11;
const SKY: u16 = 12;
const BLUR: u16 = 13;
const MULTI_BLUR: u16 = 14;
const DISTORTION: u16 = 15;
/// Turns on a haze nothing draws.
const HAZE: u16 = 22;
const FILTER: u16 = 16;
const BED_EFFECT: u16 = 18;
/// Magatsuhi trails, and those whose balls are looked at again each frame.
const TRAILS: u16 = 20;
const MOVING_TRAILS: u16 = 21;
const MUSIC: u16 = 19;

/// How a key decides the frames it acts on: from its length (or a frame in its data), always once its frame has
/// come, or between it and the next key of its kind.
enum Span {
    Length,
    EndInData(usize),
    Reached,
    Between,
}

fn span(kind: u16) -> Span {
    match kind {
        EFFECT | 20 | 21 => Span::EndInData(1),
        BED_EFFECT => Span::EndInData(0),
        LIGHT_LINK | SKY | HAZE => Span::Reached,
        10 | 11 | 13..=17 | 23 => Span::Between,
        _ => Span::Length,
    }
}

/// Kinds of keys the port acts on.
const PORTED: [u16; 18] = [
    HAZE,
    MULTI_BLUR,
    TRAILS,
    MOVING_TRAILS,
    UNIT,
    CAMERA,
    SOUND,
    FADE,
    QUAKE,
    LIGHT_LINK,
    SCENE_LIGHT,
    FOG,
    SKY,
    MUSIC,
    BLUR,
    DISTORTION,
    FILTER,
    BED_EFFECT,
];

/// Events whose sounds are loaded when one of their cuts starts, whatever event shows it.
const SOUNDS_WITH_CUTS: [i32; 4] = [676, 804, 805, 806];

/// The scene's light and fog before the first key, and the softness of shading.
const DEFAULT_LIGHT: CutLight =
    CutLight { color: [0.8, 0.8, 0.8, 0.0], dir: [0.0, 1.0, 0.5, 0.0], ambient: [0.2, 0.2, 0.2, 1.0] };
const DEFAULT_FOG: CutFog =
    CutFog { min: 0.0, max: 255.0, near: 3000.0, far: 20000.0, color: [0x40, 0x50, 0x60, 0] };
const DEFAULT_SOFTEN: f32 = 7.0;
/// The distortion and filter before the first key; their blends are alpha blending and adding.
const DEFAULT_DISTORTION: CutDistortion = CutDistortion {
    number: 60,
    interval: 15,
    speed: 0.222,
    color: [0x84, 0x84, 0x84, 0],
    blend: 0x44,
    rotate: 0.005,
    distortion: 0.13,
    center: [0, 0],
    area: 0x100,
    width: 0x88,
};
/// The blur before the first key (alpha blending, turning 0.02 a frame, shrinking a little, just off the middle).
const DEFAULT_BLUR: CutBlur =
    CutBlur { color: [0x80, 0x80, 0x80, 0], blend: 0x44, rotate: 0.02, scale: 0.986, center: [-6, 26] };
const DEFAULT_MULTI_BLUR: CutMultiBlur = CutMultiBlur {
    area: 150,
    color: [0x80, 0x80, 0x80, 0],
    blend: 0x44,
    rotate: 0.07,
    scale: 0.926,
    center: [0, 0],
};
const DEFAULT_FILTER: CutFilter =
    CutFilter { color: [0x80, 0x80, 0x80, 0], blend: 0x48, corners: [[0, 0]; 2] };
/// The lowest alpha bytes at which a blur or distortion, and a filter, show.
const DISTORTION_SHOWN: u8 = 3;
const FILTER_SHOWN: u8 = 2;
/// Frames of motion per second while posing.
const POSE_RATE: f32 = 30.0;
/// The suffix of the name of a camera's path.
const CAMERA_PATH: &str = "_MOTION";
const PROCESS: &str = "PolygonMovie";

/// A cut being played.
struct Cut {
    event: i32,
    stage: CutStage,
    script: CutScript,
    now: i32,
    paused: bool,
    started: bool,
    /// The units by name, and the ones hidden.
    units: Vec<(String, i32)>,
    hidden: HashSet<i32>,
    unported: HashSet<u16>,
    /// Effects placed by keys (by key), and part kinds of effects not ported.
    placed: HashMap<usize, u32>,
    /// Magatsuhi trails placed by keys (by key).
    trails: HashMap<usize, i32>,
    unported_parts: HashSet<u32>,
}

/// Load cut `n` of event `event`, held until it is run. Returns its process's number, or 0.
pub fn load<C: ScriptProcessHost>(
    ctx: &mut C,
    s: &mut Scheduler<C>,
    parent: ProcessId,
    event: i32,
    n: i32,
) -> i32 {
    let bundle = format!("e{event:03}");
    let path = |ext: &str| format!("dds3data/event/{bundle}/{bundle}_{n:03}.{ext}.bytes");
    let files = (ctx.scene_file(&bundle, &path("pm1")), ctx.scene_file(&bundle, &path("pm2")));
    let (Some(first), Some(second)) = files else {
        log::error!("event {event} has no cut {n}");
        return 0;
    };
    let (stage, script) = match (CutStage::parse(&first), CutScript::parse(&second)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => {
            log::error!("cut {n} of event {event}: {e:#}");
            return 0;
        }
    };
    let cut = Cut {
        event,
        stage,
        script,
        now: 0,
        paused: true,
        started: false,
        units: Vec::new(),
        hidden: HashSet::new(),
        unported: HashSet::new(),
        placed: HashMap::new(),
        trails: HashMap::new(),
        unported_parts: HashSet::new(),
    };
    let priority = s.priority(parent);
    let data: Box<Option<Cut>> = Box::new(Some(cut));
    let Some(id) = s.start(PROCESS, priority, 1, 1, Some(ProcessFn(run::<C>)), None, Some(data)) else {
        return 0;
    };
    s.link(Some(parent), id);
    s.unique_id(id)
}

/// Let a loaded cut run.
pub fn start<C>(s: &mut Scheduler<C>, unique: i32) {
    let Some(id) = s.find_by_unique_id(unique) else { return };
    if let Some(Some(c)) = s.data_mut(id).and_then(|d| d.downcast_mut::<Option<Cut>>()) {
        c.paused = false;
    }
}

fn run<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    let mut cut = s.data_mut(id)?.downcast_mut::<Option<Cut>>()?.take()?;
    if !cut.paused {
        let [first, last, _] = cut.script.frames;
        if cut.started {
            frame(ctx, &mut cut);
            if cut.now >= last {
                s.request_end(id);
            }
        } else {
            if SOUNDS_WITH_CUTS.contains(&cut.event) {
                ctx.sounds().0.load_effects(&format!("e{:03}", cut.event));
            }
            set_stage(ctx, &mut cut);
            cut.started = true;
            cut.now = first;
            frame(ctx, &mut cut);
        }
    }
    if let Some(d) = s.data_mut(id).and_then(|d| d.downcast_mut::<Option<Cut>>()) {
        *d = Some(cut);
    }
    None
}

/// The stage, its units and its cameras' paths.
fn set_stage<C: ScriptProcessHost>(ctx: &mut C, cut: &mut Cut) {
    log::info!("cut of event {} on stage {:?}", cut.event, cut.stage.stage);
    scene::clear(ctx);
    let (field, area) = cut.stage.stage;
    let (objects, lights) = (cut.stage.objects.clone(), cut.stage.lights.clone());
    scene::load_stage(ctx, cut.event, &format!("f{field:03}_{area:03}"), &objects, &lights);
    for name in cut.stage.units.clone() {
        let id = scene::add_named_unit(ctx, cut.event, &name);
        if id >= 0 {
            cut.units.push((name, id));
        }
    }
    for &n in &cut.script.cameras {
        let Some(name) = cut.script.name(n) else { continue };
        let scene = ctx.scene();
        let (camera, path) = (scene.search(name), scene.search(&format!("{name}{CAMERA_PATH}")));
        scene.move_camera(camera, path);
    }
}

/// One frame: the keys act, the frame goes on, the units are posed.
fn frame<C: ScriptProcessHost>(ctx: &mut C, cut: &mut Cut) {
    let keys = Rc::new(cut.script.keys.clone());
    let now = cut.now;
    let mut camera: Option<(u16, i16, f32)> = None;
    let mut prev: Option<CutKey> = None;
    for (i, f) in keys.iter().enumerate() {
        let next = keys.get(i + 1).filter(|n| n.kind == f.kind);
        if prev.is_some_and(|p| p.kind != f.kind) {
            prev = None;
        }
        let frame = i32::from(f.frame);
        let length = match span(f.kind) {
            Span::Length => i32::from(f.length),
            Span::EndInData(k) => match f.half(k) {
                0 => 0,
                end => i32::from(end) - frame + 1,
            },
            Span::Reached => 0,
            Span::Between => -1,
        };
        let acts = match length {
            1.. => (frame..frame + length).contains(&now),
            0 => frame <= now,
            _ if now < frame => prev.is_none(),
            _ => next.is_none_or(|n| i32::from(n.frame) > now),
        };
        prev = Some(*f);
        if !acts {
            continue;
        }
        if f.kind == CAMERA {
            // The latest camera key reached wins.
            if f.name >= 0 && camera.is_none_or(|c| f.frame > c.0) {
                camera = Some((f.frame, f.name, f.float(0)));
            }
            continue;
        }
        act(ctx, cut, (i, f), next, now);
    }
    if let Some((_, name, fovy)) = camera
        && let Some(name) = cut.script.name(name.into())
    {
        let scene = ctx.scene();
        let id = scene.search(name);
        scene.select_camera_fovy(id, fovy);
    }
    cut.now += 1;
    let seconds = (cut.now - cut.script.frames[0] + 1) as f32 / POSE_RATE;
    for &(_, id) in &cut.units {
        scene::pose_unit(ctx, id, seconds);
    }
}

/// A unit of the cut by name.
fn unit(cut: &Cut, name: i32) -> Option<i32> {
    let name = cut.script.name(name)?;
    cut.units.iter().find(|u| u.0.eq_ignore_ascii_case(name)).map(|u| u.1)
}

/// How far between a key (or the cut's first frame) and the next key (or the cut's last frame) `now` is.
fn ratio(cut: &Cut, f: &CutKey, next: Option<&CutKey>, now: i32) -> f32 {
    let frame = i32::from(f.frame);
    let (start, end) = if now < frame {
        (cut.script.frames[0], frame)
    } else {
        (frame, next.map_or(cut.script.frames[1], |n| i32::from(n.frame)))
    };
    if end == start { 0.0 } else { (now - start) as f32 / (end - start) as f32 }
}

fn act<C: ScriptProcessHost>(
    ctx: &mut C,
    cut: &mut Cut,
    (i, f): (usize, &CutKey),
    next: Option<&CutKey>,
    now: i32,
) {
    let at_frame = i32::from(f.frame) == now;
    match f.kind {
        UNIT if at_frame => {
            let Some(id) = unit(cut, f.name.into()) else { return };
            let scene = ctx.scene();
            match f.data[0] {
                0 => {
                    if cut.hidden.remove(&id) {
                        scene.show_unit(id, true);
                    }
                }
                1 => {
                    cut.hidden.insert(id);
                    scene.show_unit(id, false);
                }
                3 => scene.shade_unit(id, false),
                4 => scene.shade_unit(id, true),
                _ => {}
            }
        }
        SOUND if at_frame => {
            if let Some(n) = sound::event_sound(cut.event, f.half(0).into()) {
                let (sounds, backend) = ctx.sounds();
                sounds.play_effect(backend, n);
            }
        }
        FADE if at_frame => {
            let (fade, ticks) = (ctx.fade(), f.length);
            match f.half(0) {
                0 => fade.fade_in(0xFF, 0xFF, 0xFF, ticks),
                1 => fade.fade_out(0xFF, 0xFF, 0xFF, ticks),
                2 => fade.fade_in(0, 0, 0, ticks),
                3 => fade.fade_out(0, 0, 0, ticks),
                _ => {}
            }
        }
        // Range 0 stops the shake; otherwise it shakes for the key's length.
        QUAKE if at_frame => match f.half(0) {
            0 => ctx.scene().quake.stop(),
            range => ctx.scene().quake.set(f.length.into(), range.into()),
        },
        LIGHT_LINK if at_frame => {
            let Some(unit) = unit(cut, f.half(0).into()) else { return };
            let Some(light) = cut.script.name(f.name.into()).map(str::to_string) else { return };
            let scene = ctx.scene();
            let light = scene.search(&light);
            if f.half(1) == 0 {
                scene.unlink_light(unit, f.length.into());
            } else {
                scene.link_light(unit, f.length.into(), light);
            }
        }
        SCENE_LIGHT => scene_light(ctx, cut, f, next, now),
        BLUR => blur(ctx, cut, f, next, now),
        MULTI_BLUR => multi_blur(ctx, cut, f, next, now),
        DISTORTION => distortion(ctx, cut, f, next, now),
        BED_EFFECT => effect(ctx, cut, i, f, now),
        TRAILS | MOVING_TRAILS => trails(ctx, cut, i, f, now),
        FILTER => filter(ctx, cut, f, next, now),
        FOG => fog(ctx, cut, f, next, now),
        SKY if at_frame => {
            let (index, mode, alpha) = (f.word(1), f.half(0).into(), f.half(1).into());
            let downloaded = ctx.global().downloaded_story();
            let event = ctx.scene().event;
            if !sky::skipped_key(event, index, alpha, f.frame.into(), downloaded) {
                ctx.scene().set_cut_sky(index, mode, alpha, f.length.into(), downloaded);
            }
        }
        MUSIC if at_frame => {
            let n = sound::event_sound(cut.event, f.half(1).into());
            let (sounds, backend) = ctx.sounds();
            match (f.half(0), n) {
                (0, Some(n)) => sounds.play_music(backend, n),
                (2, Some(n)) => sounds.fade_out_music_number(backend, n),
                (3, n) => sounds.change_music(backend, if f.half(1) < 0 { -1 } else { n.unwrap_or(-1) }),
                (1, Some(n)) => sounds.fade_in_music_number(backend, n, MUSIC_FADE_IN),
                (k @ (4 | 5), _) => sounds.set_music_quiet(k == 4),
                (6, _) => sounds.stop_music_number(backend, -1),
                (k, _) => log::warn!("music keys of kind {k} are not ported"),
            }
        }
        k if !PORTED.contains(&k) && cut.unported.insert(k) => {
            log::warn!("cut keys of kind {k} are not ported")
        }
        _ => {}
    }
}

/// The scene's light between two keys; a key's data holds the softness and bias of shading, its name whether the
/// light changes on the way to the next key.
fn scene_light<C: ScriptProcessHost>(ctx: &mut C, cut: &Cut, f: &CutKey, next: Option<&CutKey>, now: i32) {
    let r = ratio(cut, f, next, now);
    let table = |k: &CutKey| cut.script.lights.get(usize::from(k.length)).copied();
    let (a, b, gradual, soft_a, soft_b) = if now < i32::from(f.frame) {
        (None, table(f), true, [DEFAULT_SOFTEN, 0.0], [f.float(0), f.float(1)])
    } else {
        let to = next.map_or([DEFAULT_SOFTEN, 0.0], |n| [n.float(0), n.float(1)]);
        (table(f), next.and_then(table), f.name != 0, [f.float(0), f.float(1)], to)
    };
    let r = if gradual { r } else { 0.0 };
    let (a, b) = (a.unwrap_or(DEFAULT_LIGHT), b.unwrap_or(DEFAULT_LIGHT));
    let mix = |x: [f32; 4], y: [f32; 4]| -> [f32; 3] { std::array::from_fn(|i| x[i] * (1.0 - r) + y[i] * r) };
    let scene = ctx.scene();
    scene.set_light_color(0, mix(a.color, b.color));
    scene.set_light_dir(0, mix(a.dir, b.dir));
    scene.set_ambient(0, mix(a.ambient, b.ambient));
    let soft: [f32; 2] = std::array::from_fn(|i| soft_a[i] * (1.0 - r) + soft_b[i] * r);
    scene.set_soften(0, soft[0], soft[1]);
}

/// The fog between two keys; a key's first data byte says whether it changes on the way to the next.
fn fog<C: ScriptProcessHost>(ctx: &mut C, cut: &Cut, f: &CutKey, next: Option<&CutKey>, now: i32) {
    let r = ratio(cut, f, next, now);
    let table = |k: &CutKey| cut.script.fogs.get(usize::from(k.length)).copied();
    let (a, b, gradual) = if now < i32::from(f.frame) {
        (None, table(f), true)
    } else {
        (table(f), next.and_then(table), f.half(0) != 0)
    };
    let r = if gradual { r } else { 0.0 };
    let (a, b) = (a.unwrap_or(DEFAULT_FOG), b.unwrap_or(DEFAULT_FOG));
    let mix = |x: f32, y: f32| x * (1.0 - r) + y * r;
    // The color goes through bytes.
    let color: [f32; 3] =
        std::array::from_fn(|i| mix(a.color[i].into(), b.color[i].into()) as i32 as f32 / 255.0);
    let scene = ctx.scene();
    scene.set_fog(0, [mix(a.max, b.max), mix(a.min, b.min), mix(a.near, b.near), mix(a.far, b.far)]);
    scene.set_fog_color(0, color);
}

/// The two keys a table key blends between (the second for before the first key), and how far.
fn table_keys<T: Copy>(
    cut: &Cut,
    table: &[T],
    f: &CutKey,
    next: Option<&CutKey>,
    now: i32,
) -> (Option<T>, Option<T>, f32) {
    let row = |k: &CutKey| usize::try_from(k.half(1)).ok().and_then(|i| table.get(i)).copied();
    let r = ratio(cut, f, next, now);
    if now < i32::from(f.frame) {
        (None, row(f), r)
    } else {
        (row(f), next.and_then(row), if f.half(0) != 0 { r } else { 0.0 })
    }
}

/// Colors blend byte by byte.
fn mix_color(a: [u8; 4], b: [u8; 4], r: f32) -> [u8; 4] {
    std::array::from_fn(|i| (f32::from(a[i]) * (1.0 - r) + f32::from(b[i]) * r) as i32 as u8)
}

fn distortion<C: ScriptProcessHost>(ctx: &mut C, cut: &Cut, f: &CutKey, next: Option<&CutKey>, now: i32) {
    let (a, b, r) = table_keys(cut, &cut.script.distortions, f, next, now);
    let (a, b) = (a.unwrap_or(DEFAULT_DISTORTION), b.unwrap_or(DEFAULT_DISTORTION));
    let mix = |x: f32, y: f32| x * (1.0 - r) + y * r;
    let color = mix_color(a.color, b.color, r);
    let width = mix(a.width as f32, b.width as f32) as i32;
    let center = std::array::from_fn(|i| mix(a.center[i] as f32, b.center[i] as f32) as i32);
    let effects = &mut ctx.scene().effects;
    let blend = Blend::from_distortion_code(a.blend);
    effects.set_cut_distortion(width, mix(a.speed, b.speed), mix(a.distortion, b.distortion), blend);
    effects.set_cut_distortion_area(mix(a.area as f32, b.area as f32) as i32, center);
    effects.show_distortion(color, color[3] >= DISTORTION_SHOWN);
}

fn multi_blur<C: ScriptProcessHost>(ctx: &mut C, cut: &Cut, f: &CutKey, next: Option<&CutKey>, now: i32) {
    let (a, b, r) = table_keys(cut, &cut.script.multi_blurs, f, next, now);
    let (a, b) = (a.unwrap_or(DEFAULT_MULTI_BLUR), b.unwrap_or(DEFAULT_MULTI_BLUR));
    let mix = |x: f32, y: f32| x * (1.0 - r) + y * r;
    let color = mix_color(a.color, b.color, r);
    let center = std::array::from_fn(|i| mix(a.center[i] as f32, b.center[i] as f32) as i32);
    let area = mix(a.area as f32, b.area as f32) as i32;
    let blend = Blend::from_distortion_code(a.blend).unwrap_or_default();
    let effects = &mut ctx.scene().effects;
    effects.set_cut_multi_blur(mix(a.rotate, b.rotate), mix(a.scale, b.scale), blend, area, center);
    effects.show_multi_blur(color, color[3] >= DISTORTION_SHOWN);
}

fn filter<C: ScriptProcessHost>(ctx: &mut C, cut: &Cut, f: &CutKey, next: Option<&CutKey>, now: i32) {
    let (a, b, r) = table_keys(cut, &cut.script.filters, f, next, now);
    let (a, b) = (a.unwrap_or(DEFAULT_FILTER), b.unwrap_or(DEFAULT_FILTER));
    let color = mix_color(a.color, b.color, r);
    let effects = &mut ctx.scene().effects;
    effects.show_filter(Blend::from_filter_code(a.blend), color, color[3] >= FILTER_SHOWN);
}

/// The kinds of effect file in a cut's effect table: effects of parts, and trails strung between balls.
const EFFECT_FILE: i32 = 1;
const STRUNG_FILE: i32 = 3;

/// Magatsuhi trails: placed at their key's frame between the four balls its second word names (as if long under way when
/// its second byte says so), running out at the end of the key's length, gone at the frame in its second half.
fn trails<C: ScriptProcessHost>(ctx: &mut C, cut: &mut Cut, i: usize, f: &CutKey, now: i32) {
    let at_frame = i32::from(f.frame) == now;
    if at_frame {
        let Some(name) = cut.script.name(f.name.into()).map(str::to_owned) else { return };
        let Some(&(_, kind, at)) = cut.stage.effects.iter().find(|e| e.0.eq_ignore_ascii_case(&name)) else {
            log::warn!("cut effect {name} is not in the cut's effect table");
            return;
        };
        let made = if kind == STRUNG_FILE {
            Magatsuhi::parse(cut.stage.data.get(at..).unwrap_or_default(), ctx.scene().effect_rng())
        } else {
            Err(anyhow::anyhow!("trails of kind {kind} are not ported"))
        };
        match made {
            Ok(m) => {
                let n = ctx.scene().add_trails(m);
                cut.trails.insert(i, n);
            }
            Err(e) => log::warn!("cut effect {name}: {e:#}"),
        }
    } else if f.half(1) > 0
        && i32::from(f.half(1)) == now
        && let Some(n) = cut.trails.remove(&i)
    {
        ctx.scene().remove_effect_object(n);
    }
    let Some(&n) = cut.trails.get(&i) else { return };
    if at_frame || f.kind == MOVING_TRAILS {
        let balls = [4, 5, 6, 7].map(|b| cut.script.name((f.data[b] as i8).into()));
        ctx.scene().string_trails_by_name(n, balls);
    }
    if at_frame && f.data[1] != 0 {
        ctx.scene().begin_under_way(n);
    }
    if f.length != 0 && i32::from(f.length) == now {
        ctx.scene().end_effect_loop(n);
    }
}

/// Place an effect at its key's frame (at a point named in its data, cut in its first byte), remove it at the frame in
/// its first half if that is set.
fn effect<C: ScriptProcessHost>(ctx: &mut C, cut: &mut Cut, i: usize, f: &CutKey, now: i32) {
    if i32::from(f.frame) != now {
        if f.half(0) > 0
            && i32::from(f.half(0)) == now
            && let Some(id) = cut.placed.remove(&i)
        {
            ctx.scene().remove_effect(id);
        }
        return;
    }
    let Some(name) = cut.script.name(f.name.into()).map(str::to_owned) else { return };
    let Some(&(_, kind, at)) = cut.stage.effects.iter().find(|e| e.0.eq_ignore_ascii_case(&name)) else {
        log::warn!("cut effect {name} is not in the cut's effect table");
        return;
    };
    if kind != EFFECT_FILE {
        if cut.unported_parts.insert(u32::MAX - kind as u32) {
            log::warn!("cut effects of kind {kind} are not ported");
        }
        return;
    }
    let target = cut.script.name(f.half(1).into()).map(str::to_owned).unwrap_or_default();
    let (centre, rot) = match ctx.scene().point(&target) {
        Some(p) => (p.pos, p.rot),
        None => {
            log::warn!("cut effect {name}: no point {target:?} to place it at");
            ([0.0; 3], [0.0, 0.0, 0.0, 1.0])
        }
    };
    let alpha = effects::band_alpha(ctx.global().flag(effects::OPAQUE_BANDS));
    let mut unported = HashSet::new();
    let data = cut.stage.data.get(at..).unwrap_or_default();
    let e =
        Effect::new(&name, data, f.data[0], (centre, rot), alpha, ctx.scene().effect_rng(), &mut unported);
    for k in unported {
        if cut.unported_parts.insert(k) {
            effects::log_unported(k);
        }
    }
    let id = ctx.scene().add_effect(e);
    cut.placed.insert(i, id);
}

fn blur<C: ScriptProcessHost>(ctx: &mut C, cut: &Cut, f: &CutKey, next: Option<&CutKey>, now: i32) {
    let (a, b, r) = table_keys(cut, &cut.script.blurs, f, next, now);
    let (a, b) = (a.unwrap_or(DEFAULT_BLUR), b.unwrap_or(DEFAULT_BLUR));
    let mix = |x: f32, y: f32| x * (1.0 - r) + y * r;
    let color = mix_color(a.color, b.color, r);
    let center = std::array::from_fn(|i| mix(a.center[i] as f32, b.center[i] as f32) as i32);
    let effects = &mut ctx.scene().effects;
    let on = color[3] >= DISTORTION_SHOWN;
    effects.show_blur(color, a.blend, mix(a.rotate, b.rotate), mix(a.scale, b.scale), center, on);
}
