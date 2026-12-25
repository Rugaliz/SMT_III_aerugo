//! The shadows in battle: one light for the party and one for the enemies, each over the middle of the units the
//! camera sees and turned the way they are lit.

use crate::scene::Shadow;

/// A unit as its shadow's light sees it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Caster {
    pub enemy: bool,
    pub demon: u16,
    /// The number of the motion it is in.
    pub motion: i32,
    /// Its middle, room, height and scale.
    pub middle: [f32; 3],
    pub room: f32,
    pub height: f32,
    pub scale: f32,
    /// The way it is lit (x, z).
    pub lit: [f32; 2],
}

/// Where the camera stands, what it looks at, and its field of view (radians).
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub eye: [f32; 3],
    pub target: [f32; 3],
    pub fovy: f32,
}

/// The lights: the way (degrees) units were last lit, the way each light is turned, and the shadows.
#[derive(Clone, Debug, Default)]
pub struct Shadows {
    lit: f32,
    turned: [Option<f32>; 2],
    now: Option<[Shadow; 2]>,
}

/// A side's light: how far it stands from the middle, how high, and how steep it shines.
struct Light {
    back: f32,
    up: f32,
    steep: f32,
}

const LIGHTS: [Light; 2] =
    [Light { back: 100.0, up: 7.0, steep: 80.0 }, Light { back: 200.0, up: 9.0, steep: 75.0 }];
/// Before any unit is seen: where they stand and are turned, and what they see.
const FIRST: [([f32; 3], [f32; 2], f32); 2] =
    [([0.0, 7.0, -2.0], [60.0, 180.0], 6.0), ([0.0, 7.0, 3.0], [60.0, 0.0], 5.0)];
/// How far each sees; one demon's light sees further.
const FAR: [f32; 2] = [16.0, 12.0];
const FAR_DEMON: (u16, f32) = (0x102, 16.0);
/// How much of its turn a light keeps each tick.
const KEEPS: f32 = 0.9;
/// How dark they are, but for some stages (all areas: 0).
const DARK: f32 = 0.2;
const STAGES: [(i32, i32, f32); 11] = [
    (216, 3, 0.4),
    (218, 0, 1.0),
    (223, 3, 0.4),
    (232, 6, 0.6),
    (235, 7, 0.4),
    (235, 3, 0.4),
    (240, 1, 0.4),
    (243, 1, 0.4),
    (244, 3, 0.6),
    (245, 1, 0.5),
    (261, 0, 0.8),
];
/// A unit counts while it is this near the middle of the view: less than the field of view by a share for units
/// below 60, above 100, and between.
const IN_VIEW: [f32; 3] = [0.13, 0.19, 0.15];

/// Demons with a round shadow of their own, or none.
const NO_CASTERS: [u16; 17] = [
    0x24, 0x25, 0x26, 0x84, 0x88, 0x89, 0xB2, 0x101, 0x111, 0x113, 0x126, 0x127, 0x128, 0x13E, 0x172, 0x173,
    0x182,
];
const NO_CASTER_LAST: u16 = 0x183;

/// Whether a demon casts a shadow.
pub fn casts(demon: u16) -> bool {
    demon != NO_CASTER_LAST && !NO_CASTERS.contains(&demon)
}

/// The more room a demon's shadow needs in a motion, and how much higher its light stands.
fn more(demon: u16, motion: i32) -> (f32, f32) {
    match demon {
        0x0E => (50.0, 0.0),
        0x1E => (100.0, 0.0),
        0x32 | 0x4A | 0x100 | 0x117..=0x11A | 0x140 | 0x142 => (200.0, 0.0),
        0x61 => (220.0, 0.0),
        0x6E | 0x114 => match motion {
            1 => (200.0, 0.0),
            3 => (320.0, 0.0),
            4 => (350.0, 0.0),
            5 => (300.0, 0.0),
            _ => (100.0, 0.0),
        },
        0x70 => match motion {
            1 => (390.0, 0.0),
            3 => (300.0, 0.0),
            4 => (350.0, 0.0),
            5 => (400.0, 0.0),
            _ => (100.0, 0.0),
        },
        0x94 if motion == 1 => (200.0, 0.0),
        0x9B => (if motion == 3 { 600.0 } else { 100.0 }, 0.0),
        0xA1 | 0x11F => match motion {
            1 => (350.0, 0.0),
            3 => (300.0, 0.0),
            _ => (280.0, 0.0),
        },
        0xC2 => (300.0, 0.0),
        0x102 => (600.0, 6.0),
        0x112 | 0x143 => (150.0, 0.0),
        0x116 => (400.0, if motion == 3 { 3.0 } else { 1.0 }),
        0x120 => (350.0, 0.0),
        0x122 if motion == 3 => (100.0, 0.0),
        0x123 => (300.0, 3.0),
        0x138 if matches!(motion, 1 | 3 | 12) => (100.0, 0.0),
        0x141 => (150.0, 2.0),
        0x14F => (250.0, 0.0),
        0x157 => (200.0, 3.0),
        _ => (0.0, 0.0),
    }
}

fn unit(v: [f32; 3]) -> [f32; 3] {
    let l = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if l > 0.0 { v.map(|x| x / l) } else { v }
}

fn between(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}

/// What one side's light sees: its size, its middle (x, z), how much higher it stands, and the way its units are lit
/// (radians), if the camera sees any.
struct Seen {
    size: f32,
    middle: [f32; 2],
    higher: f32,
    lit: Option<f32>,
}

fn see(view: &View, units: &[Caster], enemy: bool) -> Seen {
    let ahead = unit(between(view.eye, view.target));
    let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
    let (mut room, mut tall, mut higher) = (0.0f32, f32::MIN, 0.0);
    let (mut lit, mut count) = (0.0, 0);
    for c in units.iter().filter(|c| c.enemy == enemy) {
        let (wider, up) = more(c.demon, c.motion);
        if up != 0.0 {
            higher = up;
        }
        let r = (c.room + wider) * c.scale;
        let way = unit(between(view.eye, c.middle));
        let near = match r {
            ..60.0 => IN_VIEW[0],
            _ if r > 100.0 => IN_VIEW[1],
            _ => IN_VIEW[2],
        };
        if view.fovy - near > ahead[0] * way[0] + ahead[1] * way[1] + ahead[2] * way[2] {
            continue;
        }
        count += 1;
        lit += c.lit[0].atan2(c.lit[1]);
        for (i, v) in [c.middle[0], c.middle[2]].into_iter().enumerate() {
            low[i] = low[i].min(v - r);
            high[i] = high[i].max(v + r);
        }
        room = room.max(r);
        tall = tall.max(c.scale * c.height * 0.5 - c.middle[1]);
    }
    if count == 0 {
        return Seen { size: 0.0, middle: [0.0; 2], higher, lit: None };
    }
    let wide = (high[0] - low[0]).max(high[1] - low[1]).max(tall);
    Seen {
        size: room * 0.25 + wide * 0.5,
        middle: [0, 1].map(|i| (low[i] + high[i]) * 0.5),
        higher,
        lit: Some(lit / count as f32),
    }
}

impl Shadows {
    /// One tick on stage `stage`. While a skill plays (`skill`) the lights keep their turn.
    pub fn tick(&mut self, stage: (i32, i32), view: &View, units: &[Caster], skill: bool) -> [Shadow; 2] {
        let dark =
            STAGES.iter().find(|s| s.0 == stage.0 && (s.1 == 0 || s.1 == stage.1)).map_or(DARK, |s| s.2);
        let first = |i: usize| Shadow {
            pos: FIRST[i].0,
            turn: FIRST[i].1,
            size: FIRST[i].2,
            far: FAR[i],
            strength: dark,
            caster: [0.0; 2],
            ground: 0.0,
            in_front: false,
            fades: 1.0,
        };
        let mut now = self.now.unwrap_or([first(0), first(1)]);
        for (i, light) in LIGHTS.iter().enumerate() {
            let s = see(view, units, i == 1);
            if let Some(lit) = s.lit {
                self.lit = lit.to_degrees();
            }
            if s.size <= 1.0 {
                continue;
            }
            let turned = match self.turned[i] {
                None => self.lit,
                Some(was) if skill => was,
                Some(was) => self.lit * (1.0 - KEEPS) + was * KEEPS,
            };
            self.turned[i] = Some(turned);
            let (sin, cos) = turned.to_radians().sin_cos();
            let n = &mut now[i];
            n.pos = [
                (s.middle[0] - sin * light.back) / 100.0,
                light.up + if i == 1 { s.higher } else { 0.0 },
                (s.middle[1] - cos * light.back) / 100.0,
            ];
            n.turn = [light.steep, turned];
            n.size = s.size / 100.0;
            let far = units.iter().any(|c| c.enemy && c.demon == FAR_DEMON.0);
            n.far = if i == 1 && far { FAR_DEMON.1 } else { FAR[i] };
        }
        self.now = Some(now);
        now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: View = View { eye: [0.0, -200.0, -1000.0], target: [0.0, -100.0, 400.0], fovy: 0.698 };

    fn one(x: f32, enemy: bool) -> Caster {
        let z = if enemy { 400.0 } else { -400.0 };
        let middle = [x, -100.0, z];
        Caster {
            enemy,
            demon: 1,
            middle,
            room: 80.0,
            height: 180.0,
            scale: 1.0,
            lit: [0.0, 1.0],
            ..Caster::default()
        }
    }

    #[test]
    fn each_side_has_its_light() {
        let mut s = Shadows::default();
        let units = [one(-100.0, true), one(100.0, true), one(0.0, false)];
        let [party, enemies] = s.tick((201, 1), &VIEW, &units, false);
        // Over the middle of the enemies, from behind the light's way; wide enough for both.
        assert_eq!((enemies.pos, enemies.turn), ([0.0, 9.0, 2.0], [75.0, 0.0]));
        assert!((enemies.size - (20.0 + 180.0) / 100.0).abs() < 1e-4);
        assert_eq!(party.pos, [0.0, 7.0, -5.0]);
        let darker = Shadows::default().tick((218, 2), &VIEW, &units, false)[0];
        assert_eq!((party.strength, darker.strength), (0.2, 1.0));
    }

    #[test]
    fn lights_turn_slowly_and_wait_for_skills() {
        let mut s = Shadows::default();
        let mut units = [one(0.0, true)];
        s.tick((201, 1), &VIEW, &units, false);
        units[0].lit = [1.0, 0.0];
        assert!((s.tick((201, 1), &VIEW, &units, true)[1].turn[1]).abs() < 1e-4);
        assert!((s.tick((201, 1), &VIEW, &units, false)[1].turn[1] - 9.0).abs() < 1e-3);
    }

    #[test]
    fn units_out_of_view_do_not_count() {
        let mut s = Shadows::default();
        let units = [one(0.0, true), one(3000.0, true)];
        let near = s.tick((201, 1), &VIEW, &units, false)[1];
        // (Its height, 190, counts for more than its width.)
        assert_eq!(near.size, (20.0 + 95.0) / 100.0);
        assert!(casts(1) && !casts(0x24) && !casts(0x183) && casts(0x103));
    }
}
