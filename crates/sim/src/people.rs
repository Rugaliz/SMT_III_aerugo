//! The field's people: placed at points of an area by kind, as glowing thought bodies or as models standing in their
//! motion, each with walls around them and an area around them that starts their talk script. Scripts hide people
//! by block (their point's name); hidden people are not drawn, block nothing and cannot be talked to.

use crate::blocks::{self, Kind};
use crate::field::{FieldHost, OVERVIEW_FIELDS};
use crate::global::GlobalHost;
use crate::ground::Area;
use crate::scene::{self, SceneHost};
use crate::scene_files::Placement;

/// A kind of person: thought body (0) or model (1); the model's kind (1: demons, as 6) and number, motion, size,
/// camera; for the place-specific entries, the event flag they need (0: none).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PersonKind {
    pub body: i32,
    pub model_kind: i32,
    pub model: i32,
    pub motion: i32,
    pub size: i32,
    pub camera: i32,
    pub flag: i32,
}

/// Fields without people (as without treasure boxes).
const NO_PEOPLE: [i32; 2] = [60, 61];
/// Kinds of person.
pub(crate) const THOUGHT_BODY: i32 = 0;
pub(crate) const MODEL: i32 = 1;
/// Model kind 1 means the demons' models.
const DEMON_KIND: (i32, i32) = (1, 6);
/// By size: the walls' half width, the talk area's reach, and the talk camera's size.
const SIZES: [(f32, f32, f32); 3] = [(20.0, 160.0, 0.0), (50.0, 180.0, 30.0), (100.0, 230.0, 80.0)];
const WALL_HEIGHT: f32 = 100.0;
/// On the overview: no walls, and a short reach.
const OVERVIEW_REACH: f32 = 40.0;
/// Thought bodies' pictures by number: the overview's mark (number 11, field 1), its other bodies (12), and the rest.
const BODY_BUNDLE: &str = "fldplayer";
const BODY: (&str, &str) = ("charactor/f/shinentai", "shinentai");
const OVERVIEW_MARK: (i32, &str, &str) = (11, "field/wpc", "mark_npc");
const OVERVIEW_BODY: (i32, &str, &str) = (12, "charactor/f/shinentai", "shinentai_m");
const BODY_NUMBERS: [std::ops::RangeInclusive<i32>; 2] = [0..=10, 0x23..=0x3C];
const MARK_FIELD: i32 = 1;
/// The marks lean this far forward (about x).
const MARK_LEAN_DEGREES: f32 = 45.0;
/// Thought bodies on the overview (but field 1) float this much higher.
const OVERVIEW_LIFT: f32 = 90.0;

/// A person of the area: their unit and block, and for talking: their point (its number and name), talk area,
/// place, kind, camera kind and size, picture, and whether they are talking.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub unit: i32,
    pub block: i32,
    pub(crate) point: usize,
    pub(crate) name: String,
    pub(crate) area: Option<usize>,
    pub(crate) pos: [f32; 3],
    pub(crate) rot: [f32; 4],
    pub(crate) body: i32,
    pub(crate) camera: i32,
    pub(crate) camera_size: f32,
    pub(crate) picture: i32,
    pub(crate) talking: bool,
}

/// Place the area's people: `people` are their points, kinds and talk scripts. Their walls go to `walls` (centre,
/// half width, height, block).
pub fn place_people<C: FieldHost + SceneHost + GlobalHost>(
    ctx: &mut C,
    (field, area): (i32, i32),
    people: &[(Placement, u32, Option<String>, usize)],
    walls: &mut Vec<([f32; 3], f32, f32, i32)>,
) {
    ctx.field().people.clear();
    if NO_PEOPLE.contains(&field) {
        return;
    }
    let overview = field < OVERVIEW_FIELDS;
    for (point, kind, script, number) in people {
        let Some(mut k) = ctx.person_kind(*kind) else {
            log::warn!("person kind {kind}: no such kind");
            continue;
        };
        if let Some(o) = ctx.person_here(field, area, &point.name) {
            if o.flag != 0 && !ctx.global().flag(o.flag) {
                continue;
            }
            k = PersonKind { body: i32::from(o.model_kind != 0), ..o };
        }
        let (half, reach, camera_size) =
            SIZES.get(usize::try_from(k.size).unwrap_or(0)).copied().unwrap_or(SIZES[0]);
        let block = blocks::block_of(&point.name);
        let mut pos = point.pos;
        let unit = match k.body {
            THOUGHT_BODY => {
                let number = if !overview {
                    k.model
                } else if field == MARK_FIELD {
                    OVERVIEW_MARK.0
                } else {
                    OVERVIEW_BODY.0
                };
                let (dir, prefab) = match number {
                    n if n == OVERVIEW_MARK.0 => (OVERVIEW_MARK.1, OVERVIEW_MARK.2),
                    n if n == OVERVIEW_BODY.0 => (OVERVIEW_BODY.1, OVERVIEW_BODY.2),
                    n if BODY_NUMBERS.iter().any(|r| r.contains(&n)) => BODY,
                    n => {
                        log::warn!("thought body {n}: no such picture");
                        continue;
                    }
                };
                if overview && field != MARK_FIELD {
                    pos[1] += OVERVIEW_LIFT;
                }
                // The body keeps its picture's own turn; the marks lean forward.
                let rot = if overview && field == MARK_FIELD {
                    let (s, c) = (MARK_LEAN_DEGREES.to_radians() / 2.0).sin_cos();
                    [s, 0.0, 0.0, c]
                } else {
                    [0.0, 0.0, 0.0, 1.0]
                };
                scene::add_box(ctx, BODY_BUNDLE, dir, prefab, pos, rot)
            }
            MODEL => {
                let model_kind = if k.model_kind == DEMON_KIND.0 { DEMON_KIND.1 } else { k.model_kind };
                let Some(unit) = scene::add_model_unit(ctx, model_kind, k.model) else {
                    log::warn!("person model {model_kind}/{}: no such model", k.model);
                    continue;
                };
                // The unit stands turned half around from its point, as people do.
                let s = ctx.scene();
                s.place_unit_at(unit, pos, half_turn(point.rot));
                s.light_person(unit);
                ctx.scene_view().1.set_motion_parameter(unit, k.motion);
                unit
            }
            b => {
                log::warn!("people of kind {b} are not ported");
                continue;
            }
        };
        if !overview {
            walls.push((point.pos, half, WALL_HEIGHT, block));
        }
        let reach = if overview { OVERVIEW_REACH } else { reach };
        let f = ctx.field();
        let area = script.as_ref().map(|script| {
            f.add_area(Area::person(&point.name, point.pos, reach, script, block));
            f.areas.len() - 1
        });
        f.people.push(Person {
            unit,
            block,
            point: *number,
            name: point.name.clone(),
            area,
            pos,
            rot: point.rot,
            body: k.body,
            camera: k.camera,
            camera_size,
            picture: k.model,
            talking: false,
        });
    }
    refresh(ctx);
}

/// Show and hide people (of a block other than 0) by their bits.
pub fn refresh<C: FieldHost + SceneHost + GlobalHost>(ctx: &mut C) {
    let (field, area) = (ctx.field().field, ctx.field().area);
    for i in 0..ctx.field().people.len() {
        let p = ctx.field().people[i].clone();
        if p.block == 0 {
            continue;
        }
        let hidden = ctx.global().blocks.get(field, (field, area), Kind::PersonOff, p.block);
        ctx.scene().show_unit(p.unit, !hidden);
    }
}

/// `q` turned half around about y first (half turn times `q`).
pub(crate) fn half_turn(q: [f32; 4]) -> [f32; 4] {
    let [x, y, z, w] = q;
    [z, w, -x, -y]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_a_turn_comes_first() {
        assert_eq!(half_turn([0.0, 0.0, 0.0, 1.0]), [0.0, 1.0, -0.0, -0.0]);
        // A quarter turn about y, then half a turn: three quarters.
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let q = half_turn([0.0, s, 0.0, s]);
        assert!((q[1] - s).abs() < 1e-6 && (q[3] + s).abs() < 1e-6);
    }
}
