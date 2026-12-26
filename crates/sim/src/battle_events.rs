//! The scenes some enemies' falls lead to: the screen goes white, the enemy falls apart before a camera of its own,
//! and the battle ends with it.

/// One scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FallScene {
    pub number: u16,
    /// From the fall: ticks before the screen fades out, the fade, how long it stays, and the fade in (0: none).
    pub fades: [i32; 4],
    pub sound: &'static str,
    /// The enemy alone is shown, in its motion of falling apart.
    pub alone: bool,
    /// The units shown otherwise: the enemies, and the party not.
    pub enemies: bool,
    /// When the screen fades out for good, and how long that takes.
    pub white: Option<(i32, i32)>,
    /// When the enemy is gone.
    pub gone_at: Option<i32>,
    /// The scene's files, its effects among them, and the models that lead the camera: from when, the model, and the
    /// numbers of the points it looks at and stands at.
    pub pack: Option<(i32, &'static [i32])>,
    pub cameras: &'static [(i32, &'static str, [usize; 2])],
    /// When the ground shakes, for how long and how far.
    pub shake: Option<(i32, i32, i32)>,
    /// Its length, and how the battle then stands.
    pub length: i32,
    pub end: u8,
}

/// The scenes: the end of Kagutsuchi's first form, Forneus and Beelzebub; Baal's Avatar, Ahriman, Noah and Metatron.
pub const SCENES: [FallScene; 7] = [
    FallScene {
        number: 10,
        pack: None,
        cameras: &[],
        shake: None,
        fades: [20, 20, 20, 0],
        sound: "BSE_E909_SE01",
        alone: false,
        enemies: false,
        white: None,
        gone_at: None,
        length: 61,
        end: 8,
    },
    FallScene {
        number: FORNEUS,
        pack: Some((913, &[1])),
        cameras: &[],
        shake: None,
        fades: [10, 20, 10, 20],
        sound: "BSE_E913_SE00",
        alone: true,
        enemies: false,
        white: Some((145, 40)),
        gone_at: None,
        length: 211,
        end: 1,
    },
    FallScene {
        number: BEELZEBUB,
        pack: Some((915, &[1])),
        cameras: &[],
        shake: None,
        fades: [10, 20, 10, 20],
        sound: "BSE_E915_SE00",
        alone: true,
        enemies: false,
        white: Some((330, 40)),
        gone_at: Some(BEELZEBUB_LAST),
        length: 371,
        end: 1,
    },
    FallScene {
        number: AVATAR,
        pack: Some((904, &[1, 2])),
        cameras: &[(0, "e904_0", [1, 2]), (20, "e904_1", [1, 2])],
        shake: None,
        fades: [20, 20, 20, 20],
        sound: "BSE_E904_SE00",
        alone: true,
        enemies: false,
        white: Some((90, 70)),
        gone_at: None,
        length: 191,
        end: 1,
    },
    FallScene {
        number: 6,
        pack: Some((906, &[1, 2])),
        cameras: &[
            (0, "e906_0", [2, 1]),
            (43, "e906_1", [2, 1]),
            (200, "e906_2", [2, 1]),
            (220, "e906_3", [2, 1]),
        ],
        shake: Some((210, 25, 300)),
        fades: [20, 20, 20, 20],
        sound: "BSE_E905_SE01",
        alone: true,
        enemies: false,
        white: Some((320, 70)),
        gone_at: None,
        length: 421,
        end: 1,
    },
    FallScene {
        number: 8,
        pack: Some((908, &[1])),
        cameras: &[(0, "e908_0", [2, 1])],
        shake: None,
        fades: [15, 20, 20, 20],
        sound: "BSE_E907_SE01",
        alone: false,
        enemies: true,
        white: Some((190, 70)),
        gone_at: None,
        length: 271,
        end: 1,
    },
    FallScene {
        number: METATRON,
        pack: Some((914, &[1])),
        cameras: &[(0, "e914_0", [2, 1])],
        shake: None,
        fades: [10, 20, 10, 20],
        sound: "BSE_E914_SE00",
        alone: true,
        enemies: false,
        white: Some((230, 40)),
        gone_at: None,
        length: 271,
        end: 1,
    },
];

const FORNEUS: u16 = 13;
const BEELZEBUB: u16 = 15;
const AVATAR: u16 = 4;
const METATRON: u16 = 14;
/// Where Baal's Avatar stands.
const AVATAR_PLACE: usize = 5;
/// When Metatron's camera leaves its model.
const METATRON_LAST: i32 = 110;
/// The cut the scenes' effects play.
pub const CUT: u8 = 2;
/// Forneus: how long the camera moves.
const FORNEUS_MOVE: f32 = 190.0;
/// Beelzebub: when the second and third views start, the first one's length (it is cut short), and the third's, whose
/// way grows shorter each tick.
const BEELZEBUB_NEXT: i32 = 110;
const BEELZEBUB_LAST: i32 = 250;
const BEELZEBUB_MOVE: f32 = 200.0;
const BEELZEBUB_LAST_MOVE: f32 = 30.0;
const BEELZEBUB_SLOWS: f32 = 0.99;

impl FallScene {
    /// The place it happens at, when that is always the same.
    pub fn place(&self) -> Option<usize> {
        (self.number == AVATAR).then_some(AVATAR_PLACE)
    }
}

pub fn scene(number: u16) -> Option<&'static FallScene> {
    SCENES.iter().find(|s| s.number == number)
}

/// A view: the point looked at and the way there.
pub type View = ([f32; 3], [f32; 3]);

fn between(a: View, b: View, t: f32) -> View {
    let t = t.clamp(0.0, 1.0);
    let mix = |a: [f32; 3], b: [f32; 3]| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
    (mix(a.0, b.0), mix(a.1, b.1))
}

/// The view from `eye` along `way`.
fn from(eye: [f32; 3], way: [f32; 3]) -> View {
    (std::array::from_fn(|i| way[i] + eye[i]), way)
}

/// Where the camera of scene `number` looks at tick `t` (None: it stays).
pub fn view(number: u16, t: i32) -> Option<View> {
    match number {
        FORNEUS => Some(between(
            ([1209.43, -167.69, -881.04], [-0.58, -0.3, 0.76]),
            ([1289.61, -155.29, -1037.52], [-0.57, -0.11, 0.81]),
            t as f32 / FORNEUS_MOVE,
        )),
        BEELZEBUB if t < BEELZEBUB_NEXT => Some(between(
            ([-1028.46, -172.94, -927.74], [0.67, -0.14, 0.73]),
            ([621.57, -810.81, -849.51], [-0.36, 0.44, 0.82]),
            t as f32 / BEELZEBUB_MOVE,
        )),
        BEELZEBUB if t == BEELZEBUB_NEXT => Some(from([361.92, -628.28, -652.63], [-0.27, 0.37, 0.89])),
        METATRON if t == METATRON_LAST => Some(from([441.49, -762.96, -1528.53], [-0.2, 0.29, 0.94])),
        BEELZEBUB if t >= BEELZEBUB_LAST => {
            let n = t - BEELZEBUB_LAST;
            let slowed = (0..n).fold(1.0f32, |r, _| r * BEELZEBUB_SLOWS);
            Some(between(
                ([361.65, -627.91, -651.74], [-0.27, 0.37, 0.89]),
                ([511.64, -606.7, -1581.83], [-0.23, 0.13, 0.96]),
                n as f32 / BEELZEBUB_LAST_MOVE * slowed,
            ))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cameras_move_and_stop() {
        let first = view(FORNEUS, 0).unwrap();
        assert_ne!(view(FORNEUS, 100).unwrap(), first);
        assert_eq!(view(FORNEUS, 190), view(FORNEUS, 210));
        // Beelzebub's second view stands still, and the third starts from the same way.
        let (at, way) = view(BEELZEBUB, 110).unwrap();
        assert_eq!(view(BEELZEBUB, 111), None);
        assert_eq!(view(BEELZEBUB, 250).unwrap().1, way);
        assert!((at[0] - way[0] - 361.92).abs() < 0.01);
        assert!(view(10, 5).is_none());
    }

    #[test]
    fn scenes_hang_together() {
        for s in &SCENES {
            assert!(s.white.is_none_or(|(at, ticks)| at + ticks <= s.length + 1), "{}", s.number);
            assert!(s.cameras.is_sorted_by_key(|c| c.0) && s.cameras.iter().all(|c| c.0 < s.length));
            assert!(s.cameras.first().is_none_or(|c| c.0 == 0));
            assert!(!(s.alone && s.enemies));
        }
        assert_eq!(view(METATRON, 109), None);
        assert!(view(METATRON, 110).is_some());
    }
}
