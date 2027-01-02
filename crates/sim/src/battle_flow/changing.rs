//! The bosses that change into another form: the first form's scene, the screen white, and the second form in its
//! place with its own music.

use super::*;
use crate::battle_shots::pose_of_all;

/// A scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub number: u16,
    /// Its files, and which of them are the effects of the first and of the second form.
    pub pack: i32,
    effects: [Option<i32>; 2],
    sound: &'static str,
    /// The motion both forms have in it, and whether the second plays it, from this many ticks after it is there.
    motion: i32,
    again: Option<i32>,
    /// When the music fades out; when the ground shakes.
    quiet: i32,
    shakes: &'static [i32],
    /// How long the first form's part is, how fast the screen turns white, when the first form goes then, and how long
    /// it stays white.
    first: i32,
    white: i32,
    gone: i32,
    waits: i32,
    /// The second form, and the encounter it counts as.
    demon: u16,
    follows: i32,
    /// The fade in's delay; when the music starts and the scene ends, from the second form's coming.
    back: i32,
    music: i32,
    length: i32,
    /// The models that lead the camera, by the scene's ticks.
    cameras: &'static [(i32, &'static str, [usize; 2])],
    /// The moon is full then, and the player's side is next.
    last: bool,
}

const AHRIMAN: u16 = 5;
const NOAH: u16 = 7;
const KAGUTSUCHI: u16 = 9;

pub const SCENES: [Change; 3] = [
    Change {
        number: AHRIMAN,
        pack: 905,
        effects: [Some(1), None],
        sound: "BSE_E905_SE00",
        motion: 0x10,
        again: None,
        quiet: 1,
        shakes: &[0xAC, 0xB9],
        first: 0xF0,
        white: 15,
        gone: 0x1E,
        waits: 0x20,
        demon: 0x102,
        follows: 992,
        back: 0,
        music: 0x26,
        length: 0x27,
        cameras: &[(0, "e905_0", [1, 2]), (0xA0, "e905_1", [1, 2]), (0xAF, "e905_2", [1, 2])],
        last: false,
    },
    Change {
        number: NOAH,
        pack: 907,
        effects: [Some(1), Some(2)],
        sound: "BSE_E907_SE00",
        motion: 0x11,
        again: Some(2),
        quiet: 0,
        shakes: &[],
        first: 0x8C,
        white: 10,
        gone: 10,
        waits: 0xD,
        demon: 0x103,
        follows: 993,
        back: 3,
        music: 3,
        length: 0x79,
        cameras: &[(0x98, "e907_0", [1, 2])],
        last: false,
    },
    Change {
        number: KAGUTSUCHI,
        pack: 909,
        effects: [Some(1), Some(2)],
        sound: "BSE_E909_SE00",
        motion: 0x11,
        again: Some(3),
        quiet: 0,
        shakes: &[],
        first: 0x64,
        white: 10,
        gone: 10,
        waits: 0x1E,
        demon: 0x108,
        follows: 782,
        back: 3,
        music: 0x54,
        length: 0x6E,
        cameras: &[],
        last: true,
    },
];

const SHAKE: (i32, i32) = (30, 500);
/// The ticks of the fade in.
const FADE_IN: i32 = 10;
/// Ahriman: when the camera takes everyone in.
const AHRIMAN_ALL: i32 = 0x104;
/// Noah: when the camera nears, by how much a tick; when it leaves its model; when it draws back to take everyone in,
/// from this much further, and how fast.
const NOAH_NEARS: std::ops::Range<i32> = 0x87..0x98;
const NOAH_NEARS_BY: f32 = 60.0;
const NOAH_FREE: i32 = 0xEB;
const NOAH_ALL: i32 = 0xED;
const NOAH_FURTHER: f32 = 1.05;
const NOAH_RATE: f32 = 0.925;
/// Kagutsuchi: the camera's two moves, the ends of the first and the start of the second.
const KAGUTSUCHI_FIRST: f32 = 120.0;
const KAGUTSUCHI_NEXT: i32 = 0x87;
const KAGUTSUCHI_SECOND: f32 = 70.0;
const KAGUTSUCHI_END: ([f32; 3], [f32; 3]) = ([55.1, -1304.96, -2178.27], [-0.02, 0.18, 0.98]);
const KAGUTSUCHI_START: ([f32; 3], [f32; 3]) = ([9.09, -1650.77, -637.3], [0.01, 0.3, 0.95]);
const KAGUTSUCHI_NEAR: f32 = 700.0;
const KAGUTSUCHI_AIM: (f32, f32) = (800.0, 350.0);

pub fn scene(number: u16) -> Option<&'static Change> {
    SCENES.iter().find(|s| s.number == number)
}

/// A camera: what it looks at, the way there and how far it is.
pub type Pose = ([f32; 3], [f32; 3], f32);

fn between(a: Pose, b: Pose, t: f32) -> Pose {
    let t = t.clamp(0.0, 1.0);
    let mix = |a: [f32; 3], b: [f32; 3]| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
    (mix(a.0, b.0), mix(a.1, b.1), a.2 + (b.2 - a.2) * t)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    First,
    White,
    Loading,
    Second,
}

/// The scene under way: its step and that step's ticks, its ticks in all (those the second form loads in don't count),
/// the counters that stay, and the camera's move.
#[derive(Clone, Copy, Debug)]
pub(super) struct Changing {
    what: &'static Change,
    step: Step,
    wait: i32,
    time: i32,
    total: i32,
    counters: Option<[i16; battle_rules::COUNTERS]>,
    move_from: Pose,
    move_to: Pose,
}

impl Changing {
    pub(super) fn new(what: &'static Change) -> Self {
        let none = ([0.0; 3], [0.0, 0.0, 1.0], 1.0);
        Self {
            what,
            step: Step::First,
            wait: SCENE_START,
            time: 0,
            total: -1,
            counters: None,
            move_from: none,
            move_to: none,
        }
    }
}

impl Fight {
    /// One tick of the scene. (Its rumble and the light it throws are not ported.)
    pub(super) fn changing_tick(&mut self, ev: &mut Vec<Event>) {
        let Some(mut s) = self.changing else { return };
        let w = s.what;
        if s.wait > 0 {
            s.wait -= 1;
            if s.wait == 0 {
                self.end_ills();
                ev.extend([Event::PackLoads(w.pack), Event::SeNamed(w.sound)]);
            }
            self.changing = Some(s);
            return;
        }
        let place = ENEMY.start;
        if s.step == Step::Loading {
            // (The original has the second form's files by now: the scene stands still, white, until the port has.)
            if self.loading {
                return;
            }
            (s.step, s.time) = (Step::Second, 0);
        }
        s.time += 1;
        s.total += 1;
        let (step, t) = (s.step, s.time);
        match step {
            Step::First => {
                if t == 1 {
                    log::debug!("battle: the boss changes (scene {})", w.number);
                    self.panels = false;
                    self.pop_positions(None);
                    self.turn_home();
                    self.shot(battle_shots::NONE);
                    ev.push(Event::Motion { place, motion: w.motion, mode: 2, speed: 1.0 });
                    ev.extend((0..PLACES).map(|place| Event::Show { place, shown: true }));
                    s.counters = Some(self.places[place].counters);
                    self.scene_effect(w, 0, ev);
                }
                if t == w.quiet + 1 {
                    ev.push(Event::MusicFade);
                }
                if w.shakes.contains(&(t - 1)) {
                    ev.push(Event::Shake { ticks: SHAKE.0, range: SHAKE.1 });
                }
                if t > w.first {
                    self.add(0, 0, K_FADE_OUT, 0, place, w.white, 0);
                    s.step = Step::White;
                }
            }
            Step::White => {
                if t == w.gone {
                    ev.push(Event::Hide(place));
                }
                if t >= w.waits {
                    (self.forms[place], self.places[place]) = (Form::default(), Place::default());
                    self.enemies = 0;
                    self.setup.encounter = w.follows;
                    self.loading = true;
                    ev.push(Event::Becomes { place, demon: w.demon, encounter: w.follows });
                    if w.last {
                        ev.push(Event::FullMoon);
                        self.setup.moon_age = 8;
                    }
                    s.step = Step::Loading;
                }
            }
            Step::Loading => {}
            Step::Second => {
                if t == 1 {
                    if let Some(c) = s.counters.take() {
                        self.places[place].counters = c;
                    }
                    self.scene_effect(w, 1, ev);
                }
                if t == 2 {
                    self.add(w.back, 0, K_FADE_IN, 0, place, FADE_IN, 0);
                }
                if w.again == Some(t) {
                    ev.push(Event::Motion { place, motion: w.motion, mode: 0, speed: 1.0 });
                }
                if t == w.music {
                    ev.push(Event::MusicOf(w.follows));
                }
                if t >= w.length {
                    log::debug!("battle: the boss's other form fights on");
                    ev.push(Event::ModelCamera(None));
                    if w.last {
                        self.state &= !ENEMY_TURN;
                    }
                    self.pop_positions(None);
                    self.turn_home();
                    self.changing = None;
                    return;
                }
            }
        }
        self.changing_camera(&mut s, ev);
        if s.step != step {
            s.time = 0;
        }
        self.changing = Some(s);
    }

    fn scene_effect(&self, w: &Change, form: usize, ev: &mut Vec<Event>) {
        if let Some(item) = w.effects[form] {
            let (what, place) = (Effect::Pack { event: w.pack, item }, ENEMY.start);
            ev.push(Event::Effect { what, place, ticks: 0, user: place, on_enemies: true, target: place });
        }
    }

    fn changing_camera(&mut self, s: &mut Changing, ev: &mut Vec<Event>) {
        let (w, t) = (s.what, s.total);
        if let Some(&(_, model, points)) = w.cameras.iter().find(|c| c.0 == t) {
            ev.push(Event::ModelCamera(Some((w.pack, model, points))));
        }
        let look = |(target, direction, distance): Pose| Event::LookFrom { target, direction, distance };
        match w.number {
            AHRIMAN if t == AHRIMAN_ALL => {
                ev.push(Event::ModelCamera(None));
                ev.push(look(pose_of_all(&self.bodies(), None)));
            }
            NOAH if t == 0 => {
                s.move_from = pose_of_all(&self.bodies(), None);
                ev.push(look(s.move_from));
            }
            NOAH if NOAH_NEARS.contains(&t) => {
                s.move_from.2 -= NOAH_NEARS_BY;
                ev.push(look(s.move_from));
            }
            NOAH if t == NOAH_FREE => ev.push(Event::ModelCamera(None)),
            NOAH if t >= NOAH_ALL => {
                if t == NOAH_ALL {
                    s.move_from = self.looks.unwrap_or(s.move_from);
                    s.move_to = pose_of_all(&self.bodies(), None);
                    s.move_to.2 *= NOAH_FURTHER;
                }
                let rate = NOAH_RATE.powi(t - NOAH_ALL + 1);
                ev.push(look(between(s.move_from, s.move_to, 1.0 - rate)));
            }
            KAGUTSUCHI => {
                let boss = self.bodies()[ENEMY.start];
                let from =
                    |(eye, way): ([f32; 3], [f32; 3])| (std::array::from_fn(|i| eye[i] + way[i]), way, 1.0);
                if t == 0 {
                    s.move_from = pose_of_all(&self.bodies(), Some(boss.middle()));
                    s.move_to = from(KAGUTSUCHI_END);
                }
                if t == KAGUTSUCHI_NEXT {
                    let (target, _, _) = from(KAGUTSUCHI_START);
                    let bodies = self.bodies();
                    let commander = usize::try_from(self.order_index)
                        .ok()
                        .and_then(|i| usize::try_from(*self.order.get(i)?).ok())
                        .filter(|&i| i < ENEMY.start);
                    s.move_to = battle_shots::before(&bodies, commander.unwrap_or(0), ENEMY.start);
                    let c = boss.middle();
                    let way = s.move_to.1;
                    let aim = [c[0] - way[0] * KAGUTSUCHI_AIM.0, c[1] - KAGUTSUCHI_AIM.1, c[2]];
                    let way: [f32; 3] = std::array::from_fn(|i| aim[i] - target[i]);
                    let length = way.iter().map(|v| v * v).sum::<f32>().sqrt();
                    s.move_from = (target, way.map(|v| v / length), KAGUTSUCHI_NEAR);
                }
                let (began, ticks) = if t < KAGUTSUCHI_NEXT {
                    (0, KAGUTSUCHI_FIRST)
                } else {
                    (KAGUTSUCHI_NEXT, KAGUTSUCHI_SECOND)
                };
                ev.push(look(between(s.move_from, s.move_to, (t - began) as f32 / ticks)));
            }
            _ => {}
        }
    }
}
