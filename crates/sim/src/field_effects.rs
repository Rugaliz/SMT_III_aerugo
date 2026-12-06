//! Effects an area places at its points: particle files (each point shows one of the four files the area names), some
//! drawn a little toward the camera, some shown only while their group is on.

use std::collections::HashSet;

use crate::blocks;
use crate::field::{self, FieldHost};
use crate::global::GlobalHost;
use crate::magatsuhi::MagatsuhiSpiral;
use crate::particles::{FrameBillboard, ParticleEffect, Picture};
use crate::rings::PolygonRings;
use crate::scene::{AreaEffect, SceneHost};
use crate::scene_files::AreaEffects;

/// Point kinds: pictures (not ported), frame-animated pictures and particle files.
const PICTURES: u32 = 1;
const PARTICLES: u32 = 2;
/// Fields from this one on place no effects.
const LAST_FIELD: i32 = 500;
/// In this field, once this flag is set, the effect files are the second set (named with a "b" before the dot).
const SECOND_SET: (i32, i32) = (24, 0x4F);

/// Polygon and magatsuhi effect files (their major kinds).
const POLYGONS: u32 = 2;
const MAGATSUHI: u32 = 3;
/// The rings' alpha ratio: 3 while this event flag is set, else 2 for the first two effect files in these areas of
/// this field, else none.
const BRIGHT_RINGS_FLAG: i32 = 0xE81;
const DOUBLED_RINGS: (i32, [i32; 4]) = (20, [1, 2, 14, 25]);

fn ring_alpha(bright: bool, field: i32, area: i32, file: u32) -> f32 {
    if bright {
        3.0
    } else if field == DOUBLED_RINGS.0 && DOUBLED_RINGS.1.contains(&area) && file < 2 {
        2.0
    } else {
        0.0
    }
}

/// The field's own pictures: a list of names (UTF-16, a line each) in the field's picture folder.
const PICTURE_LIST: &str = "TexList";

/// The field's picture folder (its key in capitals, without a trailing "M"), under the field's files.
fn picture_folder(key: &str) -> String {
    let upper = key.to_uppercase();
    format!("{}_TEX", upper.strip_suffix('M').unwrap_or(&upper))
}

/// The names in a picture list (the original keeps all but the last line).
fn picture_names(d: &[u8]) -> Vec<String> {
    let units: Vec<u16> = d.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let text = String::from_utf16_lossy(&units);
    let mut names: Vec<String> = text.split("\r\n").map(str::to_owned).collect();
    names.pop();
    names
}

/// What the area placed at a point: a particle effect or a frame-animated picture (by the scene's index).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placed {
    Particles(usize),
    Picture(usize),
}

/// The effects placed in the area, by group (0: always shown).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AreaEffectGroups {
    pub placed: Vec<(i32, Placed)>,
}

/// The name of effect file `name` in the second set.
fn second_set(name: &str) -> String {
    match name.find('.') {
        Some(i) => format!("{}b{}", &name[..i], &name[i..]),
        None => name.to_owned(),
    }
}

/// Place the area's effects; `load` reads a file of the field by name.
pub fn place<C: FieldHost + SceneHost + GlobalHost>(
    ctx: &mut C,
    field: i32,
    effects: &AreaEffects,
    mut load: impl FnMut(&mut C, &str) -> Option<Vec<u8>>,
) {
    ctx.field().effect_groups = AreaEffectGroups::default();
    if field >= LAST_FIELD {
        return;
    }
    let second = field == SECOND_SET.0 && ctx.global().flag(SECOND_SET.1);
    let files: Vec<Option<(String, Vec<u8>)>> = effects
        .files
        .iter()
        .map(|f| {
            let name = f.as_deref().map(|n| if second { second_set(n) } else { n.to_owned() })?;
            let d = load(ctx, &name);
            if d.is_none() {
                log::warn!("area effect file {name}: not found");
            }
            Some((name, d?))
        })
        .collect();
    let key = field::key(field);
    let folder = picture_folder(&key);
    let mut pictures: Option<Vec<String>> = None;
    let mut unported = HashSet::new();
    for p in &effects.points {
        if p.kind == PICTURES {
            let Some(Some((name, d))) = files.get(p.file as usize) else { continue };
            let made = FrameBillboard::parse(d).and_then(|mut b| {
                if p.animation != 0 {
                    b.set_number(p.animation as usize)?;
                }
                Ok(b)
            });
            match made {
                Ok(mut b) => {
                    let names = pictures.get_or_insert_with(|| {
                        load(ctx, &format!("{folder}/{PICTURE_LIST}"))
                            .map_or_else(Vec::new, |d| picture_names(&d))
                    });
                    let files = names.iter().map(|n| Picture::File {
                        bundle: key.clone(),
                        path: format!("dds3data/fld/f/{key}/{folder}/{n}"),
                    });
                    b.set_pictures(files.collect());
                    let i = ctx.scene().add_area_picture(b, p.place.pos, p.toward_camera as f32);
                    ctx.field().effect_groups.placed.push((p.group, Placed::Picture(i)));
                }
                Err(e) => {
                    if unported.insert(name.clone()) {
                        log::warn!("area effect {name}: {e:#}");
                    }
                }
            }
            continue;
        }
        if p.kind != PARTICLES {
            if unported.insert(format!("kind {}", p.kind)) {
                log::warn!("area effects of kind {} are not ported", p.kind);
            }
            continue;
        }
        let Some(Some((name, d))) = files.get(p.file as usize) else { continue };
        // Polygon effects (rings) and magatsuhi effects.
        let major = d.get(..4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        if matches!(major, Some(POLYGONS | MAGATSUHI)) {
            let made = if major == Some(POLYGONS) {
                PolygonRings::parse(d).map(|mut r| {
                    r.alpha_ratio =
                        ring_alpha(ctx.global().flag(BRIGHT_RINGS_FLAG), field, ctx.field().area, p.file);
                    AreaEffect::Rings(r)
                })
            } else {
                MagatsuhiSpiral::parse(d, ctx.scene().effect_rng()).map(AreaEffect::Magatsuhi)
            };
            match made {
                Ok(e) => {
                    let i =
                        ctx.scene().add_area_particles(e, p.place.pos, p.place.rot, p.toward_camera as f32);
                    ctx.field().effect_groups.placed.push((p.group, Placed::Particles(i)));
                }
                Err(e) => {
                    if unported.insert(name.clone()) {
                        log::warn!("area effect {name}: {e:#}");
                    }
                }
            }
            continue;
        }
        match ParticleEffect::parse(d) {
            Ok(mut e) => {
                // Sprites with a picture of their own: the field's picture by that index.
                if let Some(i) = e.own_picture() {
                    let names = pictures.get_or_insert_with(|| {
                        load(ctx, &format!("{folder}/{PICTURE_LIST}"))
                            .map_or_else(Vec::new, |d| picture_names(&d))
                    });
                    let Some(name) = names.get(i as usize) else {
                        if unported.insert(name.clone()) {
                            log::warn!("area effect {name}: the field has no picture {i}");
                        }
                        continue;
                    };
                    let path = format!("dds3data/fld/f/{key}/{folder}/{name}");
                    e.set_picture(Picture::File { bundle: key.clone(), path });
                }
                let e = AreaEffect::Particles(e);
                let i = ctx.scene().add_area_particles(e, p.place.pos, p.place.rot, p.toward_camera as f32);
                ctx.field().effect_groups.placed.push((p.group, Placed::Particles(i)));
            }
            Err(e) => {
                if unported.insert(name.clone()) {
                    log::warn!("area effect {name}: {e:#}");
                }
            }
        }
    }
}

/// Show the effects whose group is on, hide the others, and switch frame-animated pictures to their group's animation
/// when one is set (each tick, before they are drawn).
pub fn tick<C: FieldHost + SceneHost + GlobalHost>(ctx: &mut C) {
    let f = ctx.field();
    let (field, area) = (f.field, f.area);
    let placed = f.effect_groups.placed.clone();
    for (group, placed) in placed.into_iter().filter(|p| p.0 != 0) {
        let state = &mut ctx.global().blocks;
        let off = state.get(field, (field, area), blocks::Kind::EffectOff, group);
        match placed {
            Placed::Particles(i) => ctx.scene().show_area_particles(i, !off),
            Placed::Picture(i) => {
                let n = state.effect_animation(field, (field, area), group);
                ctx.scene().show_area_picture(i, !off, usize::try_from(n).ok());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picture_lists_keep_all_but_the_last_line() {
        let d: Vec<u8> = "HOTAL4_0\r\nHOTAL5_0\r\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(picture_names(&d), ["HOTAL4_0", "HOTAL5_0"]);
        assert_eq!(picture_folder("f035"), "F035_TEX");
        assert_eq!(picture_folder("f012m"), "F012_TEX");
    }

    #[test]
    fn the_second_set_puts_a_b_before_the_dot() {
        assert_eq!(second_set("F03.D3P"), "F03b.D3P");
        assert_eq!(second_set("f01.d3p"), "f01b.d3p");
        assert_eq!(second_set("NONE"), "NONE");
    }
}
