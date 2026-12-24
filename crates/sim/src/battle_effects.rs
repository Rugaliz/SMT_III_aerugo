//! The effects that play on units in battle: the two cuts of a skill's file, and the battle's own (hits, arrivals,
//! leaving, shattering, and those of talks).

use std::collections::HashMap;
use std::rc::Rc;

use crate::battle_flow::{self, Effect as What};
use crate::battle_units::Form;
use crate::effect_files::{CutTimes, PartPlace, number_blocks};
use crate::effects::{Effect, LooseEffect, Side, Stand, unit_scale};
use crate::event::EventHost;
use crate::particles::Picture;

/// Where skills' files and the battle's own are.
const SKILLS: &str = "sobed";
const OWN: &str = "battle";
/// The battle's own effects by number: the plain hit, an arrival, leaving, shattering, the critical hit, and in talks
/// healing, draining and turning to stone.
const HIT: i32 = 0;
pub const ARRIVAL: i32 = 4;
const SHATTER: i32 = 6;
const CRITICAL: i32 = 7;
const FILES: [(i32, &str); 5] =
    [(ARRIVAL, "encount"), (5, "return"), (8, "nego_kai"), (9, "nego_kyu"), (10, "nego_stone")];
/// Those files play their second cut.
const SECOND: u8 = 2;
/// The parts of a hit: its file, whether in front of the unit toward the camera, and its first tick. A critical one has
/// more after them.
const HIT_PARTS: [(&str, bool, i32); 6] = [
    ("damage02.d3p", true, 0),
    ("fpse02.pcf", true, 0),
    ("fps3b.pcf", false, 0),
    ("fps3b.pcf", false, 0),
    ("ysmoke01.d3p", false, 0),
    ("rsmoke01.d3p", false, 2),
];
const CRITICAL_PARTS: [(&str, bool, i32); 6] = [
    ("fpse03.pcf", true, 0),
    ("fe01.pcf", true, 0),
    ("rpe2a.pcf", true, 0),
    ("rpe2b.pcf", true, 3),
    ("rpe2c.pcf", true, 3),
    ("rpe2d.pcf", true, 0),
];
/// Shattering's pieces of dust, at the unit's middle point. (Its breaking statue is not ported.)
const SHATTER_PARTS: [&str; 2] = ["stoneb01.d3p", "stoneb.d3p"];
/// Places: at half height, straight on or toward the camera; the unit's first point.
const STRAIGHT: PartPlace = PartPlace { target: 0, height: 1, direction: 8, radius: 0 };
const FACING: PartPlace = PartPlace { direction: 9, ..STRAIGHT };
const FIRST_POINT: PartPlace = PartPlace { target: 4, height: 0, direction: 0, radius: 0 };
/// A hit shakes the screen: ticks and range, on an enemy and on the party.
const SHAKES: [(i32, i32); 2] = [(0xF, 0x28), (0x14, 0x32)];
/// The points of bodies the port knows.
const BODY_POINTS: [u8; 4] = [0, 1, 2, 10];

/// An effect that plays: its number in the scene, its unit's place, who used it, whom it is aimed at, and the ticks
/// left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Playing {
    id: u32,
    place: usize,
    user: usize,
    on_enemies: bool,
    left: i32,
}

/// The effects playing, and the files read so far.
#[derive(Clone, Debug, Default)]
pub struct Playground {
    playing: Vec<Playing>,
    files: HashMap<String, Option<Rc<Vec<u8>>>>,
    reported: std::collections::HashSet<u32>,
}

/// Models of skills not named after the skill and their number: skill, number, file.
const OTHER_MODELS: [(usize, u32, &str); 9] = [
    (0x1D, 0, "dds3data/sobed_pb/so01d/so01d_0_anim"),
    (0xF4, 0, "dds3data/sobed_pb/so0f4/so0f4"),
    (0x107, 3, "charactor/b/devil_046/devil_0x46"),
    (0x108, 3, "charactor/b/devil_035/devil_035"),
    (0x109, 0, "charactor/b/devil_gouto/devil_gouto"),
    (0x10B, 2, "charactor/b/devil_019/devil_019"),
    (0x10C, 1, "charactor/b/devil_007/devil_007"),
    (0x10D, 0, "charactor/b/devil_016/devil_016"),
    (0x112, 0, "charactor/b/devil_01c/devil_01c"),
];

/// The file of a skill's model `n`.
fn skill_model(skill: usize, n: u32) -> Option<String> {
    let other = OTHER_MODELS.iter().find(|m| (m.0, m.1) == (skill, n)).map(|m| m.2.to_owned());
    Some(other.unwrap_or_else(|| format!("dds3data/sobed_pb/so{skill:03x}/so{skill:03x}_{n}")))
}

/// The middle of a unit's body.
fn middle(f: &Form) -> [f32; 3] {
    crate::battle::middle(f.pos, f.rot, f.visual.map_or([0.0; 4], |v| v.center.map(|c| c * v.scale)))
}

fn side<'a>(forms: impl Iterator<Item = &'a Form>, player: bool) -> Side {
    let (mut sum, mut height, mut top, mut count) = ([0.0f32; 3], 0.0f32, 0.0f32, 0u32);
    let mut front = if player { -100_000.0f32 } else { 100_000.0 };
    for f in forms.filter(|f| f.used && !f.gone && f.enemy != player) {
        let Some(v) = f.visual else { continue };
        let (m, r) = (middle(f), v.size * v.scale);
        sum = std::array::from_fn(|i| sum[i] + m[i]);
        front = if player { front.max(m[2] + r) } else { front.min(m[2] - r) };
        (height, top, count) = (height + m[1] - r, top.min(m[1] - r), count + 1);
    }
    if count == 0 {
        return Side { player, ..Side::default() };
    }
    let n = count as f32;
    Side { middle: sum.map(|v| v / n), front, height: height / n, top, player }
}

/// How the unit of `p` stands now, if it is still there.
fn stand<C: EventHost>(ctx: &mut C, forms: &[Form], p: &Playing) -> Option<Stand> {
    let f = forms.get(p.place).filter(|f| f.used && !f.gone)?;
    let v = f.visual?;
    let points = BODY_POINTS.iter().filter_map(|&k| Some((k, crate::battle::point(ctx, f, k)?))).collect();
    let users_player = p.user < battle_flow::FIRST_ENEMY;
    let (eye, look) = ctx.scene().view_from();
    Some(Stand {
        middle: middle(f),
        half: v.height * 0.5,
        reach: v.size * v.scale,
        rot: f.rot,
        points,
        scale: unit_scale(f.demon, v.size, v.height, v.scale),
        sides: [side(forms.iter(), users_player), side(forms.iter(), !p.on_enemies)],
        eye,
        look,
        player: !f.enemy,
    })
}

impl Playground {
    fn file<C: EventHost>(&mut self, ctx: &mut C, bundle: &str, path: String) -> Option<Rc<Vec<u8>>> {
        if let Some(f) = self.files.get(&path) {
            return f.clone();
        }
        let f = ctx.event_file(bundle, &path).map(|mut d| {
            number_blocks(&mut d);
            Rc::new(d)
        });
        self.files.insert(path, f.clone());
        f
    }

    /// Start effect `what` on the unit at `place`. `ticks` 0: as long as its file says.
    pub fn start<C: EventHost>(
        &mut self,
        ctx: &mut C,
        forms: &[Form],
        what: What,
        (place, ticks): (usize, i32),
        (user, on_enemies): (usize, bool),
    ) {
        let mut p = Playing { id: 0, place, user, on_enemies, left: ticks + 1 };
        let Some(stand) = stand(ctx, forms, &p) else { return };
        let mut unported = std::collections::HashSet::new();
        let effect = match what {
            What::Skill { skill, on_target } => {
                let key = format!("dds3data/sobed/so{skill:03x}");
                let Some(d) = self.file(ctx, SKILLS, format!("{key}.bed.bytes")) else { return };
                let cut = if on_target { SECOND } else { 0 };
                let rng = ctx.scene().effect_random();
                let mut e = Effect::on_unit(&key, &d, cut, stand, rng, &mut unported);
                e.set_pictures(|n| Picture::File { bundle: SKILLS.into(), path: format!("{key}_{n}") });
                e.set_models(|n| skill_model(skill, n), &mut unported);
                e
            }
            What::Own(n) => {
                if let Some(&(_, name)) = FILES.iter().find(|f| f.0 == n) {
                    let key = format!("dds3data/battle/bed/{name}");
                    let Some(d) = self.file(ctx, OWN, format!("{key}.bed.bytes")) else { return };
                    if ticks == 0 {
                        p.left = CutTimes::parse(&d).map_or(0, |t| t.length[1]) + 1;
                    }
                    let rng = ctx.scene().effect_random();
                    let mut e = Effect::on_unit(name, &d, SECOND, stand, rng, &mut unported);
                    e.set_pictures(|n| Picture::File { bundle: OWN.into(), path: format!("{key}_{n}") });
                    e
                } else {
                    let Some(e) = self.loose(ctx, n, stand, &mut unported) else { return };
                    if matches!(n, HIT | CRITICAL) {
                        let (ticks, range) = SHAKES[usize::from(!forms[place].enemy)];
                        ctx.scene().quake.set(ticks, range);
                    }
                    e
                }
            }
        };
        for k in unported {
            if self.reported.insert(k) {
                crate::effects::log_unported(k);
            }
        }
        p.id = ctx.scene().add_effect(effect);
        log::debug!("battle: {what:?} plays on place {place} for {} ticks", p.left);
        self.playing.push(p);
    }

    /// One of the battle's own effects that is put together from files.
    fn loose<C: EventHost>(
        &mut self,
        ctx: &mut C,
        n: i32,
        stand: Stand,
        unported: &mut std::collections::HashSet<u32>,
    ) -> Option<Effect> {
        let parts: Vec<(&str, PartPlace, i32)> = match n {
            HIT | CRITICAL => {
                let more = if n == CRITICAL { &CRITICAL_PARTS[..] } else { &[] };
                let place = |facing| if facing { FACING } else { STRAIGHT };
                HIT_PARTS.iter().chain(more).map(|&(f, facing, from)| (f, place(facing), from)).collect()
            }
            SHATTER => SHATTER_PARTS.iter().map(|&f| (f, FIRST_POINT, 1)).collect(),
            _ => {
                log::warn!("the battle's effect {n} is not ported");
                return None;
            }
        };
        let mut loose = Vec::new();
        let mut names = Vec::new();
        for (name, place, from) in parts {
            let Some(d) = self.file(ctx, OWN, format!("dds3data/battle/d3p/{name}.bytes")) else { continue };
            let particles = name.ends_with(".d3p");
            if particles {
                names.push(name.trim_end_matches(".d3p").to_owned());
            }
            loose.push(LooseEffect { data: d.to_vec(), particles, place, from });
        }
        let mut e = Effect::of_parts("hit", loose, stand, ctx.scene().effect_random(), unported);
        // Only one of these files has pictures of its own.
        let own =
            if n == SHATTER { "stoneb_d3p".to_owned() } else { names.first().cloned().unwrap_or_default() };
        e.set_pictures(|n| Picture::File {
            bundle: OWN.into(),
            path: format!("dds3data/battle/d3p/{own}_{n}"),
        });
        Some(e)
    }

    /// One tick: effects follow their units, and those done go.
    pub fn tick<C: EventHost>(&mut self, ctx: &mut C, forms: &[Form]) {
        let mut playing = std::mem::take(&mut self.playing);
        playing.retain_mut(|p| {
            p.left -= 1;
            if p.left < 0 {
                ctx.scene().remove_effect(p.id);
                return false;
            }
            if let Some(s) = stand(ctx, forms, p)
                && let Some(e) = ctx.scene().effect_mut(p.id)
            {
                e.stand = Some(s);
            }
            true
        });
        self.playing = playing;
    }

    pub fn clear<C: EventHost>(&mut self, ctx: &mut C) {
        for p in self.playing.drain(..) {
            ctx.scene().remove_effect(p.id);
        }
    }
}
