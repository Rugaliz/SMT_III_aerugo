//! Treasure boxes: placed at points of an area, each with a treasure number that picks what it holds and whether it
//! was taken. Walking up to one starts the field's box script, which reads the box, marks it taken and opens it.

use anyhow::{Context, Result};

use crate::effect_files::Procedure;
use crate::field::{FieldHost, FieldState};
use crate::flash::{self, FlashShape};
use crate::global::{GlobalHost, GlobalWork};
use crate::ground::Area;
use crate::particles::ParticleEffect;
use crate::rng::Rng;
use crate::scene::{self, SceneHost};
use crate::scene_files::Placement;

/// What a treasure number holds: its kind (0 to 3; 3 holds macca), item and count, trap and a number (macca).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ItemBox {
    pub kind: i32,
    pub item: i32,
    pub count: i32,
    pub trap: i32,
    pub param: i32,
}

impl ItemBox {
    /// The field a script asks for: 0 kind, 1 item, 2 count, 3 trap, 4 number.
    pub fn field(&self, what: i32) -> Option<i32> {
        Some(match what {
            0 => self.kind,
            1 => self.item,
            2 => self.count,
            3 => self.trap,
            4 => self.param,
            _ => return None,
        })
    }
}

/// The script boxes start, the reach of their area and its point's name.
pub const SCRIPT: &str = "itembox_label";
const REACH: f32 = 160.0;
/// The walls around a box: half width, height, and no person's block.
const WALL_HALF: f32 = 20.0;
const WALL_HEIGHT: f32 = 100.0;
const NO_PERSON: i32 = -1;
const AREA_NAME: &str = "program_hit";
/// Fields without boxes, and the place whose boxes stand at a fixed height.
const NO_BOXES: [i32; 2] = [60, 61];
const LOW_BOXES: (i32, i32) = (20, 18);
const LOW_BOX_Y: f32 = -40.0;
/// The box models by kind (kinds 0 and 3 share the first), in the common bundle.
const MODEL_BUNDLE: &str = "common";
const MODEL_DIR: &str = "charactor/f/itembox";
const MODELS: [&str; 4] = ["itembox1", "itembox2", "itembox3", "itembox1"];
/// The motion parameter of a box: closed (as made), opening, open.
const OPENING: i32 = 2;
const OPEN: i32 = 3;
/// Closed boxes of these kinds sparkle (the sparkle's file, in the field files' bundle), this far above the box.
const SPARKLING: [i32; 2] = [0, 3];
const SPARKLE_FILE: (&str, &str) = ("f_bin", "dds3data/fld/f/bin/TAKARA.D3P.bytes");
const SPARKLE_RISE: f32 = 80.0;
/// Opening boxes flash where they sparkle while they open, but boxes of these kinds give off smoke instead (both files
/// in the field files' bundle).
const FLASH_FILE: (&str, &str) = ("f_bin", "dds3data/fld/f/bin/takara_get.PCF.bytes");
const SMOKING: [i32; 2] = [2, 3];
const SMOKE_FILE: (&str, &str) = ("f_bin", "dds3data/fld/f/bin/F_SMOKE.D3P.bytes");
/// In these fields the boxes' glows are drawn at this alpha power.
pub const GLOW_FIELDS: std::ops::RangeInclusive<i32> = 1..=8;
pub const GLOW_POWER: f32 = 0.25;
/// The chance (percent) a box holds something, by moon phase.
const CHANCES: [i32; 9] = [0, 12, 25, 37, 50, 62, 75, 87, 100];
const ROLL: u32 = 100;

/// Where a box is in its opening: closed, just opened, opening, open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Closed,
    Opened,
    Opening,
    Open,
}

/// A box of the area: its treasure number, unit, opening, and for its camera: its point's number, place and kind.
#[derive(Clone, Debug, PartialEq)]
pub struct TreasureBox {
    pub number: u32,
    unit: i32,
    phase: Phase,
    open_next: bool,
    /// Its sparkle (a particle effect's number) while closed, and its flash or smoke (an effect object's number) while
    /// opening.
    sparkle: Option<i32>,
    opening: Option<i32>,
    pub(crate) point: usize,
    pub(crate) pos: [f32; 3],
    pub(crate) rot: [f32; 4],
    pub(crate) kind: i32,
}

/// Place the area's boxes: their models (open ones open) and the areas that start the box script.
pub fn place_boxes<C: FieldHost + SceneHost + GlobalHost>(
    ctx: &mut C,
    field: i32,
    area: i32,
    boxes: &[(Placement, u32, usize)],
    walls: &mut Vec<([f32; 3], f32, f32, i32)>,
) {
    ctx.field().boxes.clear();
    if NO_BOXES.contains(&field) {
        return;
    }
    for (point, number, index) in boxes {
        let Some(b) = ctx.item_box(*number) else {
            log::warn!("treasure {number}: no such box");
            continue;
        };
        let mut pos = point.pos;
        if (field, area) == LOW_BOXES {
            pos[1] = LOW_BOX_Y;
        }
        let model = MODELS.get(usize::try_from(b.kind).unwrap_or(0)).copied().unwrap_or(MODELS[0]);
        let unit = scene::add_box(ctx, MODEL_BUNDLE, MODEL_DIR, model, pos, point.rot);
        ctx.scene().chests.push(unit);
        let taken = ctx.global().treasure_taken(*number);
        let phase = if taken {
            ctx.scene_view().1.set_motion_parameter(unit, OPENING);
            Phase::Open
        } else {
            Phase::Closed
        };
        let sparkle =
            (phase == Phase::Closed && SPARKLING.contains(&b.kind)).then(|| sparkle(ctx, pos)).flatten();
        let f = ctx.field();
        f.boxes.push(TreasureBox {
            number: *number,
            unit,
            phase,
            open_next: false,
            sparkle,
            opening: None,
            point: *index,
            pos,
            rot: point.rot,
            kind: b.kind,
        });
        f.add_area(Area::ball(AREA_NAME, pos, REACH, SCRIPT, *number));
        walls.push((pos, WALL_HALF, WALL_HEIGHT, NO_PERSON));
    }
}

/// A box's sparkle above `pos`; its effect number.
fn sparkle<C: SceneHost>(ctx: &mut C, pos: [f32; 3]) -> Option<i32> {
    particles(ctx, SPARKLE_FILE, pos, "sparkle")
}

/// Particle effect `file` (in `bundle`) at the sparkle's place above `pos`; its number.
fn particles<C: SceneHost>(
    ctx: &mut C,
    (bundle, file): (&str, &str),
    pos: [f32; 3],
    what: &str,
) -> Option<i32> {
    let d = ctx.scene_file(bundle, file)?;
    match ParticleEffect::parse(&d) {
        Ok(mut p) => {
            p.place([pos[0], pos[1] - SPARKLE_RISE, pos[2]], [0.0, 0.0, 0.0, 1.0]);
            Some(ctx.scene().add_particle_effect(p))
        }
        Err(e) => {
            log::warn!("treasure box {what}: {e:#}");
            None
        }
    }
}

/// A box's flash above `pos`; its number.
fn flash<C: SceneHost>(ctx: &mut C, pos: [f32; 3]) -> Option<i32> {
    let d = ctx.scene_file(FLASH_FILE.0, FLASH_FILE.1)?;
    let scene = ctx.scene();
    let made = flash_shape(&d, scene.effect_rng()).map(|mut f| {
        f.pos = [pos[0], pos[1] - SPARKLE_RISE, pos[2]];
        scene.add_flash(f)
    });
    made.map_err(|e| log::warn!("treasure box flash: {e:#}")).ok()
}

/// The flash shape of the first record of procedure file `d`.
fn flash_shape(d: &[u8], rng: &mut Rng) -> Result<FlashShape> {
    let proc = Procedure::parse(d, 0)?;
    let record = proc.records.first().context("no records")?;
    let shape = flash::parse(proc.kind, d, record[1] as usize).context("not a flash shape")??;
    Ok(FlashShape::new(shape, rng))
}

/// Open the box of treasure `number` (when closed).
pub fn open(f: &mut FieldState, number: u32) {
    for b in f.boxes.iter_mut().filter(|b| b.number == number && b.phase == Phase::Closed) {
        b.open_next = true;
    }
}

/// One tick of the boxes' opening; `running`: the field runs (not held by an event).
pub fn tick<C: FieldHost + SceneHost>(ctx: &mut C, running: bool) {
    for i in 0..ctx.field().boxes.len() {
        let b = ctx.field().boxes[i].clone();
        let next = match b.phase {
            Phase::Closed if b.open_next => {
                // Opening ends the sparkle and starts the flash or the smoke.
                if let Some(n) = b.sparkle {
                    ctx.scene().remove_effect_object(n);
                    ctx.field().boxes[i].sparkle = None;
                }
                ctx.field().boxes[i].opening = if SMOKING.contains(&b.kind) {
                    particles(ctx, SMOKE_FILE, b.pos, "smoke")
                } else {
                    flash(ctx, b.pos)
                };
                Phase::Opened
            }
            Phase::Opened => {
                ctx.scene_view().1.set_motion_parameter(b.unit, OPENING);
                Phase::Opening
            }
            Phase::Opening if running => {
                ctx.scene_view().1.set_motion_parameter(b.unit, OPEN);
                if let Some(n) = b.opening {
                    ctx.scene().remove_effect_object(n);
                    ctx.field().boxes[i].opening = None;
                }
                Phase::Open
            }
            p => p,
        };
        ctx.field().boxes[i].phase = next;
    }
}

/// Whether a box holds something this time: a roll against the chance of the moon's phase.
pub fn holds_something(g: &GlobalWork, rng: &mut Rng) -> bool {
    let chance = CHANCES.get(usize::try_from(g.moon.phase()).unwrap_or(0)).copied().unwrap_or(0);
    rng.below(ROLL) as i32 <= chance
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_marks_only_closed_boxes_of_that_number() {
        let mut f = FieldState::default();
        f.boxes.push(TreasureBox {
            number: 7,
            unit: 1,
            phase: Phase::Closed,
            open_next: false,
            sparkle: None,
            opening: None,
            point: 0,
            pos: [0.0; 3],
            rot: [0.0, 0.0, 0.0, 1.0],
            kind: 0,
        });
        open(&mut f, 8);
        assert!(!f.boxes[0].open_next);
        open(&mut f, 7);
        assert!(f.boxes[0].open_next);
    }

    #[test]
    fn a_full_moon_always_holds_something_and_a_new_moon_hardly() {
        let mut g = GlobalWork::default();
        let mut rng = Rng::seeded(4);
        g.moon.age = 8;
        assert!((0..50).all(|_| holds_something(&g, &mut rng)));
        g.moon.age = 0;
        assert!((0..50).filter(|_| holds_something(&g, &mut rng)).count() < 5);
    }
}
