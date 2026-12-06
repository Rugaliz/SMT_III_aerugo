//! Effects an area places at its points: particle files (each point shows one of the four files the area names), some
//! drawn a little toward the camera, some shown only while their group is on.

use std::collections::HashSet;

use crate::blocks;
use crate::field::FieldHost;
use crate::global::GlobalHost;
use crate::particles::ParticleEffect;
use crate::scene::SceneHost;
use crate::scene_files::AreaEffects;

/// Point kinds: animated pictures, picture sequences and particle files (only the last are ported).
const PARTICLES: u32 = 2;
/// Fields from this one on place no effects.
const LAST_FIELD: i32 = 500;
/// In this field, once this flag is set, the effect files are the second set (named with a "b" before the dot).
const SECOND_SET: (i32, i32) = (24, 0x4F);

/// The particle effects placed in the area, by group (0: always shown) and the scene's index.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AreaEffectGroups {
    pub placed: Vec<(i32, usize)>,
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
    let mut unported = HashSet::new();
    for p in &effects.points {
        if p.kind != PARTICLES {
            if unported.insert(format!("kind {}", p.kind)) {
                log::warn!("area effects of kind {} are not ported", p.kind);
            }
            continue;
        }
        let Some(Some((name, d))) = files.get(p.file as usize) else { continue };
        match ParticleEffect::parse(d) {
            Ok(e) => {
                let i = ctx.scene().add_area_particles(e, p.place.pos, p.place.rot, p.toward_camera as f32);
                ctx.field().effect_groups.placed.push((p.group, i));
            }
            Err(e) => {
                if unported.insert(name.clone()) {
                    log::warn!("area effect {name}: {e:#}");
                }
            }
        }
    }
}

/// Show the effects whose group is on, hide the others (each tick, before they are drawn).
pub fn tick<C: FieldHost + SceneHost + GlobalHost>(ctx: &mut C) {
    let f = ctx.field();
    let (field, area) = (f.field, f.area);
    let placed = f.effect_groups.placed.clone();
    for (group, i) in placed.into_iter().filter(|p| p.0 != 0) {
        let off = ctx.global().blocks.get(field, (field, area), blocks::Kind::EffectOff, group);
        ctx.scene().show_area_particles(i, !off);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_second_set_puts_a_b_before_the_dot() {
        assert_eq!(second_set("F03.D3P"), "F03b.D3P");
        assert_eq!(second_set("f01.d3p"), "f01b.d3p");
        assert_eq!(second_set("NONE"), "NONE");
    }
}
