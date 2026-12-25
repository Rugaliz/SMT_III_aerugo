//! The sounds of battle units: their attacks and skills, their yes and no in talks, and their fall.

use crate::battle_skill_looks::{MOTION_KINDS, SKILL_LOOKS, SKILL_MOTIONS};
use crate::unit_models::unit_model;
use crate::unit_sound_table::ALIKE;
use crate::unit_visuals::VISUALS;

/// The kind of model battle units have.
const DEMON_MODELS: i32 = 1;
/// The numbers of talk sounds start here (one demon after another), and those of motions.
const TALK_SOUNDS: i32 = 0x500_0000;
const MOTION_SOUNDS: i32 = 0x1000_0000;
/// The guest whose sounds go by the edition, its sounds for some of its skills, and its other edition's bundle.
const GUEST: u16 = 0xC0;
const GUEST_SKILLS: [(usize, i32); 3] = [(0x108, 8), (0x10B, 9), (0x10C, 10)];
const OTHER_GUEST: &str = "dvl0xc0d";
/// The sounds loaded in a tick.
pub const LOADED_A_TICK: usize = 3;

/// The demon whose sounds a demon has.
fn alike(demon: u16) -> u16 {
    ALIKE.iter().find(|a| a.0 == demon).map_or(demon, |a| a.1)
}

/// The bundle with a demon's sounds (0: the hero). `edition`: the edition with the other guest.
pub fn bundle(demon: u16, edition: bool) -> Option<String> {
    if edition && alike(demon) == GUEST {
        return Some(OTHER_GUEST.into());
    }
    unit_model(DEMON_MODELS, demon.into()).map(|m| m.0)
}

/// The number of a demon's yes or no in a talk.
pub fn answer(demon: u16, yes: bool) -> i32 {
    TALK_SOUNDS + (i32::from(demon) << 16) + i32::from(!yes)
}

/// The number of the sound the hero (demon 0) or a demon makes for its attack (skill 0) or a skill, if any. `own`: that
/// of the hero's motion.
pub fn strike(demon: u16, skill: usize, own: i8, edition: bool) -> Option<i32> {
    let id = alike(demon);
    let sound = if id == 0 {
        own
    } else if skill == 0 {
        VISUALS.get(usize::from(id))?.attack.sound
    } else {
        let kind = MOTION_KINDS.iter().position(|&k| k == SKILL_LOOKS[skill].motion)?;
        SKILL_MOTIONS.get(usize::from(id))?[kind].sound
    };
    if sound < 0 {
        return None;
    }
    let other = edition && id == GUEST;
    let special = GUEST_SKILLS.iter().find(|s| s.0 == skill && !other);
    let sound = special.map_or(sound.into(), |s| s.1);
    Some(MOTION_SOUNDS + (i32::from(id) << 20) + (sound << 16) + if other { 2 } else { 0 })
}

/// The name of the sound of a demon's fall.
pub fn fall(demon: u16, edition: bool) -> String {
    match alike(demon) {
        GUEST if edition => "D192M_MSEC0_23".into(),
        GUEST => "D192R_MSEC0_23".into(),
        id => format!("D{id:03}_MSE{id:02X}_23"),
    }
}

/// Whether a sound of this name is that of a fall.
pub fn is_fall(name: &str) -> bool {
    name.starts_with('D') && name.ends_with("_23")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound_ids::{Kind, SoundIds};

    #[test]
    fn sounds_are_those_of_the_table() {
        let mut ids = SoundIds::default();
        let mut name = |n: i32| {
            assert_ne!(ids.find_number(Kind::SoundEffect, n), -1, "{n:#x}");
            ids.last().unwrap().name
        };
        assert_eq!(name(answer(61, true)), "D061_MSE3D_14");
        assert_eq!(name(answer(61, false)), "D061_MSE3D_15");
        assert_eq!(name(strike(61, 0, -1, false).unwrap()), "D061_MSE3D_03");
        assert_eq!(name(strike(61, 1, -1, false).unwrap()), "D061_MSE3D_04");
        assert_eq!(name(strike(0, 0, 0, false).unwrap()), "D000_MSE00_03");
        // The guest's own skills, by edition.
        assert_eq!(name(strike(192, 0x108, -1, false).unwrap()), "D192R_MSEC0_05");
        assert_eq!(name(strike(192, 0, -1, true).unwrap()), "D192M_MSEC0_03");
        // One that sounds like another.
        assert_eq!(fall(319, false), "D131_MSE83_23");
        assert_eq!(fall(266, false), "D266_MSE10A_23");
        assert!(is_fall("D061_MSE3D_23") && !is_fall("D061_MSE3D_23_E"));
        assert_eq!(bundle(61, false).as_deref(), Some("dvl0x3d"));
    }
}
