//! The guest who hunts the player, in the field: his model, his shots with their bullets and light, his sounds, and
//! what becomes of the player he hits or catches. What he does is [`crate::chase`]'s.

use std::collections::HashSet;

use crate::chase::{self, Ask, Chase, Music, Setting, Sight, Ways};
use crate::effect_files::PartPlace;
use crate::effects::{Effect, LooseEffect, Stand, log_unported};
use crate::event::EventHost;
use crate::field;
use crate::particles::Picture;
use crate::process::Scheduler;
use crate::scene::{self, quat_y};
use crate::script_process::{self, ScriptProcessHost};

/// The story with the other guest, whose files are these.
const OTHER_STORY_FLAG: i32 = 0xE80;
/// The guests' field models: bundle, folder and name; and the names of their sounds without the last number.
const GUESTS: [(&str, &str, &str); 2] =
    [("extrar", "charactor/f/raidou", "raidou_field"), ("extram", "charactor/f/dante", "devil_field")];
const SOUNDS: [&str; 2] = ["F058R_7", "F058M_7"];
/// Where shots leave their bodies: the point, its bone and how far from it.
type Muzzle = (u8, &'static str, [f32; 3]);
const MUZZLES: [[Muzzle; 2]; 2] = [
    [(20, "m_raidou_Colt_a", [8.87, -25.55, -0.28]), (21, "kuda_d", [-11.57, -0.96, -10.23])],
    [(20, "ivory", [-34.12, -2.87, 0.0]), (21, "ebony", [-33.99, -3.37, 0.0])],
];
/// The first muzzle's shots have a bullet.
const BULLET_MUZZLE: u8 = 20;
/// The three bullets' models, by kind and number, how far before him they start and how high; the frames of each its
/// sound comes on, how loud that is (of 128) and its name.
const BULLETS: (i32, [i32; 3]) = (2, [0x11, 0x12, 0x13]);
const BULLET_START: (f32, f32) = (100.0, -10.0);
const BULLET_FRAMES: [[i32; 10]; 3] = [
    [16, 20, 30, 35, 42, 47, 52, 56, 59, 62],
    [17, 19, 30, 33, 40, 43, 47, 51, 56, 65],
    [14, 16, 27, 31, 36, 42, 47, 52, 54, 58],
];
const BULLET_LOUDNESS: [i32; 10] = [127, 127, 95, 95, 63, 63, 31, 31, 15, 15];
const BULLET_SOUND: &str = "F058_06";
/// The effects of a hit and of a shot, and how long they last. One of a shot's shows only from the side:
/// when the way he faces is this far from the camera's.
const FILES: (&str, &str) = ("common", "dds3data/fld/f/bin/");
const HIT_FILES: [&str; 4] = ["DSPARK01.PCF", "DSMOKE2.D3P", "DSPARK02.D3P", "GUN02A.D3P"];
const SHOT_FILES: [&str; 4] = ["GUN01A0.D3P", "MUZZLE_B010.PCF", "DSMOKE1.D3P", "DFLASH1.PCF"];
/// Those with a picture of their own (named as they are).
const PICTURED: [&str; 2] = ["GUN02A.D3P", "GUN01A0.D3P"];
const FROM_THE_SIDE: &str = "MUZZLE_B010.PCF";
const ASIDE: std::ops::Range<f32> = 30.0..150.0;
const EFFECT_TICKS: i32 = 30;
/// How loud things are by how far they are from the camera: full within `NEAR`, silent this much farther.
const NEAR: f32 = 500.0;
const FADES: f32 = 7000.0;
const FULL: f32 = 127.0;
/// Steps, by motion: the frames they fall on. The sounds by number: steps from 1 on, a weapon drawn, a shot.
const STEPS: [&[i32]; 3] = [&[5, 15], &[3, 18], &[5, 24]];
const DRAWS: (i32, i32) = (4, 17);
const DRAWN: &str = "A";
const SHOT: &str = "5";
/// Weapons are this loud (of a hundred), bullets that.
const WEAPON_LOUDNESS: i32 = 30;
const BULLET_SHARE: i32 = 50;
/// The music of the field and of the hunt, and how long they take to come in.
const MUSICS: [&str; 2] = ["F043_01", "B1100_B1101_BGM01"];
const MUSIC_FADE: f32 = 1.0;
/// A hit: how much the party is hurt (as scripts have it), how long the player reels, in which motion, and its sound.
const HURTS: i32 = 3;
const REELS: i32 = 8;
const REELING: (i32, f32) = (10, 0.0);
const HIT_SOUND: i32 = 0x22;
/// His motions start this way: (after, over) in ticks.
fn blend(motion: i32) -> (i32, i32) {
    match motion {
        1 => (1, 4),
        3 => (8, 8),
        4 => (3, 4),
        _ => (0, 6),
    }
}

/// The guest in the field.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hunter {
    pub chase: Chase,
    /// He is in this area; his unit.
    here: bool,
    unit: Option<i32>,
    motion: i32,
    bullets: [Option<i32>; 3],
    next_bullet: usize,
    effects: Vec<(u32, i32)>,
    step: i32,
    /// Ticks the player still reels.
    pub reels: i32,
}

fn guest<C: ScriptProcessHost>(ctx: &mut C) -> usize {
    usize::from(ctx.global().flag(OTHER_STORY_FLAG))
}

fn player<C: ScriptProcessHost>(ctx: &mut C) -> [f32; 3] {
    ctx.field().walk.pos
}

/// He is in the area just entered, or not. `from` is the area it was entered from (from 0), `through` whether that is
/// of the same field.
pub fn enter<C: EventHost>(ctx: &mut C, from: i32, through: bool) {
    let (field, area) = (ctx.field().field, ctx.field().area - 1);
    let mut h = std::mem::take(&mut ctx.field().hunter);
    if h.here {
        h.chase.leave(through);
    }
    let about = {
        let g = ctx.global();
        field == chase::FIELD && chase::about(area, |f| g.flag(f))
    };
    let g = ctx.global();
    g.put_flag(chase::ABOUT_FLAG, about);
    g.put_flag(chase::MOVES_FLAG, about);
    if !about {
        ctx.field().hunter = Hunter::default();
        return;
    }
    let name = format!("{}_{:03}.fro", field::key(field), area + 1);
    let ways = match field::file(ctx, field, &name).map(|d| Ways::parse(&d)) {
        Some(Ok(w)) => w,
        Some(Err(e)) => {
            log::error!("ways of area {name}: {e:#}");
            Ways::default()
        }
        None => {
            log::error!("area {name} has no ways");
            Ways::default()
        }
    };
    let mut h = Hunter { chase: h.chase, here: true, step: h.step, ..Hunter::default() };
    let mut rng = ctx.scene().random;
    let moves = with_setting(ctx, |see| h.chase.enter(area, from, ways, see, &mut rng));
    ctx.scene().random = rng;
    let moves = match ctx.field().chase_kept.take() {
        // A suspended game goes on: he as well, moving or not as he was.
        Some((kept, moved)) => {
            h.chase.take_up(&kept);
            moved
        }
        None => moves,
    };
    ctx.global().put_flag(chase::MOVES_FLAG, moves);
    let (bundle, dir, prefab) = GUESTS[guest(ctx)];
    h.unit = Some(scene::add_unit_model(ctx, bundle, dir, prefab));
    for (b, &n) in h.bullets.iter_mut().zip(&BULLETS.1) {
        *b = scene::add_model_unit(ctx, BULLETS.0, n);
        if let Some(id) = *b {
            ctx.scene().show_unit(id, false);
        }
    }
    ctx.field().walk.lens = chase::LENS;
    pose(ctx, &mut h);
    log::info!("the guest is about in area {field}/{area}: {:?}", h.chase.doing);
    ctx.field().hunter = h;
}

/// What a suspended game keeps of him (zeros: he is not about).
pub fn keep<C: ScriptProcessHost>(ctx: &mut C) {
    let h = &ctx.field().hunter;
    let kept = if h.here { h.chase.keep() } else { [0; chase::KEPT_BYTES] };
    ctx.global().chase = kept;
}

fn with_setting<C: ScriptProcessHost, R>(ctx: &mut C, f: impl FnOnce(&Setting) -> R) -> R {
    let counting = {
        let g = ctx.global();
        chase::counting(|n| g.flag(n))
    };
    let restored = ctx.field().restoring;
    let w = &ctx.field().walk;
    let clear = |a: [f32; 2], b: [f32; 2]| w.sees(a, b);
    f(&Setting { player: [w.pos[0], w.pos[2]], clear: &clear, restored, counting })
}

/// The unit he is (-1: he is not about).
pub fn unit<C: ScriptProcessHost>(ctx: &mut C) -> i32 {
    ctx.field().hunter.unit.unwrap_or(-1)
}

/// What a script has him do.
pub fn set_stance<C: ScriptProcessHost>(ctx: &mut C, n: i32) {
    let mut h = std::mem::take(&mut ctx.field().hunter);
    if h.here {
        // Scripts may have moved him.
        if let Some(u) = h.unit.and_then(|id| ctx.scene().unit_mut(id)) {
            h.chase.pos = [u.place.pos[0], u.place.pos[2]];
        }
        let from = ctx.field().old_area;
        let mut rng = ctx.scene().random;
        let stops = with_setting(ctx, |see| h.chase.set_stance(n, from, see, &mut rng));
        ctx.scene().random = rng;
        if stops {
            ctx.global().put_flag(chase::MOVES_FLAG, false);
        }
        pose(ctx, &mut h);
        log::debug!("the guest: stance {n}, {:?}", h.chase.doing);
    }
    ctx.field().hunter = h;
}

/// Put his model where he is, in his motion.
fn pose<C: ScriptProcessHost>(ctx: &mut C, h: &mut Hunter) {
    let Some(id) = h.unit else { return };
    let c = &h.chase;
    if let Some(u) = ctx.scene().unit_mut(id) {
        u.place.pos = [c.pos[0], 0.0, c.pos[1]];
        u.place.rot = quat_y(c.heading.to_radians());
    }
    if c.starts && !(matches!(c.motion, 0 | 2 | 3) && h.motion == c.motion) {
        let (after, over) = blend(c.motion);
        ctx.scene().start_motion(id, c.motion, after, over, 1);
    }
    h.motion = c.motion;
    let motion = c.motion;
    let frame = ctx.scene_view().1.motion_frame(id, motion).unwrap_or(0);
    h.chase.at_frame(frame);
}

/// One tick of the hunt, once the player has moved.
pub fn tick<C: EventHost>(ctx: &mut C) {
    let (about, moves) = {
        let g = ctx.global();
        (g.flag(chase::ABOUT_FLAG), g.flag(chase::MOVES_FLAG))
    };
    if !ctx.field().hunter.here || !about || !moves || !ctx.field().pad {
        return;
    }
    let mut h = std::mem::take(&mut ctx.field().hunter);
    let at = player(ctx);
    let flat = [at[0], at[2]];
    let (_, look) = ctx.scene().view_from();
    let mut rng = ctx.scene().random;
    let mut asks = Vec::new();
    let was = h.chase.doing;
    let old = {
        let w = &ctx.field().walk;
        let clear = |a: [f32; 2], b: [f32; 2]| w.sees(a, b);
        let see = Sight { player: flat, camera: [look[0], look[2]], clear: &clear };
        let old = h.chase.frames()[1];
        h.chase.tick(&see, &mut rng, &mut asks);
        old
    };
    ctx.scene().random = rng;
    if h.chase.doing != was {
        log::debug!("the guest: {:?} at {:?}", h.chase.doing, h.chase.pos);
    }
    pose(ctx, &mut h);
    let started = h.chase.starts;
    let now = h.chase.frames()[1];
    let old = if started { now } else { old };
    let mut shot = false;
    for a in asks {
        match a {
            Ask::Music(m) => music(ctx, m),
            Ask::Door(name) => field::open_door_named(ctx, name),
            Ask::Shot(point) => {
                shot = true;
                shoots(ctx, &mut h, point);
            }
            Ask::Hit(off) => {
                h.reels = REELS;
                let difficulty = ctx.config_value(script_process::CONFIG_DIFFICULTY);
                crate::party::party_damage(ctx.global(), HURTS, difficulty);
                let to = std::array::from_fn(|i| at[i] + off[i]);
                flash(ctx, &mut h, &HIT_FILES, to, 0.0);
            }
        }
    }
    sounds(ctx, &mut h, [old, now], started, shot);
    h.effects.retain_mut(|(id, left)| {
        *left -= 1;
        if *left < 0 {
            ctx.scene().remove_effect(*id);
        }
        *left >= 0
    });
    bullets(ctx, &h);
    h.chase.sees_player_at(flat);
    ctx.field().hunter = h;
}

fn shoots<C: EventHost>(ctx: &mut C, h: &mut Hunter, point: u8) {
    let [x, z] = h.chase.pos;
    let heading = h.chase.heading;
    let muzzle = MUZZLES[guest(ctx)].iter().find(|m| m.0 == point).copied();
    let from = muzzle.zip(h.unit).and_then(|((_, bone, at), id)| {
        let (scene, view) = ctx.scene_view();
        view.bone_point(scene.units.iter().find(|u| u.id == id)?, bone, at)
    });
    if let Some(from) = from {
        flash(ctx, h, &SHOT_FILES, from, heading);
    }
    if point != BULLET_MUZZLE {
        return;
    }
    if let Some(id) = h.bullets[h.next_bullet] {
        let a = (180.0 - heading).to_radians();
        let way = [a.sin(), a.cos()];
        let (ahead, y) = BULLET_START;
        if let Some(u) = ctx.scene().unit_mut(id) {
            u.place.pos = [x + way[0] * ahead, y, z + way[1] * ahead];
            u.place.rot = quat_y(heading.to_radians());
        }
        ctx.scene().show_unit(id, true);
        ctx.scene().start_motion(id, 0, 0, 0, 0);
    }
    h.next_bullet = (h.next_bullet + 1) % h.bullets.len();
}

/// The effects of a shot or hit, at a place.
fn flash<C: EventHost>(ctx: &mut C, h: &mut Hunter, files: &[&str], at: [f32; 3], heading: f32) {
    let (eye, look) = ctx.scene().view_from();
    for &name in files {
        let side = name == FROM_THE_SIDE;
        if side && !ASIDE.contains(&h.chase.aside) {
            continue;
        }
        let Some(data) = ctx.scene_file(FILES.0, &format!("{}{name}.bytes", FILES.1)) else {
            log::error!("the guest's effect {name} is missing");
            continue;
        };
        let rot = if side { quat_y((90.0 - heading).to_radians()) } else { [0.0, 0.0, 0.0, 1.0] };
        let stand = Stand { middle: at, rot, scale: 1.0, eye, look, ..Stand::default() };
        let particles = name.ends_with(".D3P");
        let place = PartPlace { height: 1, direction: 8, ..PartPlace::default() };
        let mut unported = HashSet::new();
        let part = LooseEffect { data, particles, place, from: 0 };
        let mut e = Effect::of_parts(name, vec![part], stand, ctx.scene().effect_random(), &mut unported);
        if PICTURED.contains(&name) {
            let path = format!("{}{name}", FILES.1);
            e.set_pictures(|_| Picture::File { bundle: FILES.0.into(), path: path.clone() });
        }
        for k in unported {
            log_unported(k);
        }
        let id = ctx.scene().add_effect(e);
        h.effects.push((id, EFFECT_TICKS));
    }
}

/// How loud something at `at` is (of 128).
fn loudness<C: ScriptProcessHost>(ctx: &mut C, at: [f32; 3]) -> i32 {
    let eye = ctx.scene().view_from().0;
    let far = (0..3).map(|i| (eye[i] - at[i]).powi(2)).sum::<f32>().sqrt();
    let past = (far - NEAR).clamp(0.0, FADES);
    ((FADES - past) * FULL / FADES) as i32
}

fn sounds<C: EventHost>(ctx: &mut C, h: &mut Hunter, [old, now]: [i32; 2], started: bool, shot: bool) {
    let [x, z] = h.chase.pos;
    let loud = loudness(ctx, [x, 0.0, z]);
    let base = SOUNDS[guest(ctx)];
    let on = |f: i32| old < f && f <= now;
    let motion = h.chase.motion;
    let steps = usize::try_from(motion).ok().and_then(|m| STEPS.get(m));
    if steps.is_some_and(|s| s.iter().any(|&f| on(f))) {
        play(ctx, &format!("{base}{}", h.step + 1), loud);
        let more = (ctx.scene().random.next_u32() >> 4 & 1) as i32;
        h.step = (h.step + 1 + more) % 4;
    }
    if (motion == 1 && started) || (motion == DRAWS.0 && on(DRAWS.1)) {
        play(ctx, &format!("{base}{DRAWN}"), loud * WEAPON_LOUDNESS / 100);
    }
    if shot {
        play(ctx, &format!("{base}{SHOT}"), loud * WEAPON_LOUDNESS / 100);
    }
}

fn play<C: ScriptProcessHost>(ctx: &mut C, name: &str, loud: i32) {
    let (sounds, backend) = ctx.sounds();
    sounds.load_effect(name);
    sounds.play_effect_as_loud(backend, name, loud as f32 / 128.0);
}

/// The bullets under way are heard.
fn bullets<C: EventHost>(ctx: &mut C, h: &Hunter) {
    for (b, frames) in h.bullets.iter().zip(&BULLET_FRAMES) {
        let Some(id) = *b else { continue };
        let (scene, view) = ctx.scene_view();
        let Some(at) = scene.units.iter().find(|u| u.id == id && u.shown).map(|u| u.place.pos) else {
            continue;
        };
        let Some(frame) = view.motion_frame(id, 0) else { continue };
        if let Some(k) = frames.iter().position(|&f| f == frame) {
            let loud = loudness(ctx, at) * BULLET_LOUDNESS[k] / 128 * BULLET_SHARE / 100;
            play(ctx, BULLET_SOUND, loud);
        }
    }
}

fn music<C: ScriptProcessHost>(ctx: &mut C, m: Music) {
    let [now, last] = if m == Music::Field { MUSICS } else { [MUSICS[1], MUSICS[0]] };
    let (sounds, backend) = ctx.sounds();
    let [now, last] = [now, last].map(|n| sounds.music_number(n));
    sounds.fade_in_music_number(backend, now, MUSIC_FADE);
    sounds.fade_out_music_number(backend, last);
}

/// The player reels from a hit: whether they do nothing else this tick.
pub fn reeling<C: ScriptProcessHost>(ctx: &mut C) -> bool {
    let left = ctx.field().hunter.reels;
    if left == 0 {
        return false;
    }
    if left == REELS {
        field::change_motion(ctx, Some(REELING));
        let (sounds, backend) = ctx.sounds();
        sounds.play_effect(backend, HIT_SOUND);
    }
    ctx.field().hunter.reels = left - 1;
    if left == 1 {
        ctx.field().walk.forget_motion();
    }
    true
}

/// He has the player: the battle begins, and what follows it is the field's event for the area. Whether he has.
pub fn catches<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>) -> bool {
    if !ctx.global().flag(chase::ABOUT_FLAG) || !ctx.field().encounters || !ctx.field().hunter.here {
        return false;
    }
    let at = player(ctx);
    if !ctx.field().hunter.chase.catches([at[0], at[2]]) {
        return false;
    }
    log::info!("the guest has the player");
    field::stop_for_battle(ctx, s);
    let event = chase::event_after(ctx.field().area - 1);
    ctx.field().next = (chase::FIELD, event);
    field::script_battle(ctx, s, chase::BATTLE, 0, false);
    true
}
