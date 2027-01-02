//! The sounds of the player's steps: which one a floor makes, and at which frames of a motion feet touch it.

use crate::rng::Rng;
use crate::walk::motion;

/// The first sound of a floor's set, by the kind of floor (from 0; any other kind has the first set). Each set has
/// three steps and the sound of coming to a stop.
const SETS: [i32; 3] = [0x14, 0x18, 0x1C];
const FIRST_SET: i32 = 0x10;
const STEPS_OF_SET: u32 = 3;
/// Motions besides the ones of walking.
const RUNS: [i32; 6] = [1, 2, 3, 17, 19, 20];
const LADDER: [i32; 2] = [14, 15];
/// In these, wanting to stand still is no stop.
const STANDS: [i32; 4] = [0, 8, 9, 16];
/// The frames at which feet touch the ground.
const RUN_FRAMES: [i32; 2] = [4, 13];
const WALK_FRAMES: [i32; 2] = [4, 20];
const SIDE_FRAMES: [i32; 2] = [2, 16];
const BACK_FRAMES: [i32; 2] = [14, 28];
const LADDER_FRAMES: [i32; 2] = [1, 18];
const LADDER_SOUNDS: [i32; 2] = [0x24, 0x37];
/// Full loudness; how near a fixed camera hears it, and how far beyond that it fades to nothing.
const FULL: i32 = 0x7F;
const NEAR: f32 = 500.0;
const FADES: f32 = 7000.0;

/// What is under the player's feet: the kind the floor names (0: none), else the one the last door set.
fn set_of(floor: u8, door: i32) -> i32 {
    let kind = if floor == 0 { door - 1 } else { i32::from(floor) - 2 };
    usize::try_from(kind).ok().and_then(|k| SETS.get(k)).copied().unwrap_or(FIRST_SET)
}

/// A step sound's number and how loud it is (of 128).
pub type Step = (i32, i32);

/// The steps heard this tick. `now`, `wanted`: the motion the player is in and the one walking asks for; `frames`: the
/// motion's frame a tick ago and now; `away`: how far a fixed camera is from what it looks at (none: it follows).
pub fn heard(
    (now, wanted): (i32, i32),
    frames: [i32; 2],
    (floor, door): (u8, i32),
    away: Option<f32>,
    random: &mut Rng,
) -> Vec<Step> {
    let set = set_of(floor, door);
    let loud = match away {
        Some(d) => ((FADES - (d - NEAR).clamp(0.0, FADES)) * FULL as f32 / FADES) as i32,
        None => FULL - (random.next_u32() >> 2 & 0x3F) as i32,
    };
    if !STANDS.contains(&now) && wanted == motion::IDLE {
        return vec![(set + STEPS_OF_SET as i32, loud)];
    }
    let mut step = || set + ((random.next_u32() >> 4) % STEPS_OF_SET) as i32;
    let steps = [step(), step()];
    let touches = |at: i32| frames[0] < at && at <= frames[1];
    let (at, sounds, loud) = match wanted {
        w if RUNS.contains(&w) => (RUN_FRAMES, steps, loud),
        motion::WALK => (WALK_FRAMES, steps, loud),
        motion::RIGHT | motion::LEFT => (SIDE_FRAMES, steps, loud),
        motion::BACK if frames[0] == 0 => return Vec::new(),
        motion::BACK => (BACK_FRAMES, steps, loud),
        w if LADDER.contains(&w) => (LADDER_FRAMES, LADDER_SOUNDS, FULL - (random.next_u32() % 0x1F) as i32),
        _ => return Vec::new(),
    };
    at.into_iter().zip(sounds).filter(|s| touches(s.0)).map(|s| (s.1, loud)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floors_choose_the_set() {
        assert_eq!([set_of(0, 0), set_of(0, 1), set_of(0, 2), set_of(0, 3)], [0x10, 0x14, 0x18, 0x1C]);
        assert_eq!([set_of(1, 3), set_of(2, 0), set_of(3, 0), set_of(4, 0)], [0x10, 0x14, 0x18, 0x1C]);
    }

    #[test]
    fn feet_are_heard_when_they_touch() {
        let mut r = Rng::seeded(1);
        let mut run = |f, away| heard((1, 1), f, (0, 0), away, &mut r);
        assert!(run([4, 5], None).is_empty());
        let s = run([3, 4], Some(500.0));
        assert!(s.len() == 1 && (0x10..0x13).contains(&s[0].0) && s[0].1 == FULL);
        assert_eq!(run([12, 13], Some(9000.0))[0].1, 0);
        // The motion starts over: nothing between.
        assert!(run([17, 0], None).is_empty());
    }

    #[test]
    fn stopping_is_heard_once_and_standing_not() {
        let mut r = Rng::seeded(1);
        let mut to_idle = |now| heard((now, 8), [5, 6], (0, 0), Some(0.0), &mut r);
        assert_eq!(to_idle(1), [(0x13, FULL)]);
        assert!(to_idle(8).is_empty());
    }
}
