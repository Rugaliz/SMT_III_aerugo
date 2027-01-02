//! Albion's scenes: its four parts come out of it, and, once it has fallen, the parts left bring it back.

use super::*;

pub(super) const COMES_APART: u16 = 3;
pub(super) const COMES_BACK: u16 = 12;
/// The scenes' files.
pub const APART_PACK: i32 = 903;
pub const BACK_PACK: i32 = 912;
/// The models that lead the camera, by the scenes' ticks, with their points (what it looks at, where from).
type Cameras = &'static [(i32, &'static str, [usize; 2])];
const APART_CAMERAS: Cameras = &[(0, "e903_0", [2, 1]), (0x32, "e903_1", [2, 1]), (0xBE, "e903_2", [1, 2])];
const BACK_CAMERAS: Cameras = &[(0x3C, "e912_0", [2, 1]), (0xD2, "e912_1", [2, 1])];
/// Where it stands and who it is.
const ALBION: (usize, u16) = (6, 0x116);
/// Its parts: where they stand, who they are, when their light comes out of it, and where on it (along its floor).
const PARTS: [(usize, u16, i32, [f32; 2]); 4] = [
    (4, 0x11A, 0x22, [-584.45, 15.513]),
    (5, 0x119, 0x3D, [-275.465, 21.912]),
    (7, 0x118, 0x58, [234.092, 21.912]),
    (8, 0x117, 0x6F, [620.262, 21.912]),
];
/// The skills whose names the scenes show, and for how long.
const APART_NAME: u16 = 0xEC;
const BACK_NAME: u16 = 0xFB;
const NAME_TICKS: u32 = 90;
/// The motions of the scenes: a call, the skill itself, and that of a unit coming to be.
const CALLS: (i32, f32) = (4, 1.0);
const ALBION_ACTS: (i32, f32) = (16, 1.4);
const PARTS_ACT: (i32, f32) = (16, 1.0);
const COMES: i32 = 0x11;
/// The first scene's steps: how long each lasts, and how long its lights take to go.
const CALLING: i32 = 0x1E;
const OUT_AT: i32 = 0x87;
const STANDING: i32 = 8;
const LIGHTS_GO_AT: i32 = 0x4B;
const LIGHTS_GO: i32 = 0xC;
const APART_ENDS: i32 = 0x1F;
/// The effects of the parts' lights and of their coming.
const LIGHTS: i32 = 1;
const COMINGS: i32 = 5;
/// The second scene's: its call, the parts' walk, and the ticks of the last step.
const WAITING: i32 = 0x3C;
const WALK: i32 = 0x55;
const FIRST_LIGHT: i32 = 2;
const SECOND_LIGHT: i32 = 0x27;
const BACK_AT: i32 = 0x36;
const LAST_LIGHT: i32 = 0x6D;
const BACK_LIGHTS_GO: i32 = 0x20;
const BACK_ENDS: i32 = 0x33;
/// Where the parts gather: about this point, by how many there are.
const MIDDLE: [f32; 3] = [0.0, 0.0, 600.0];
const BEFORE: f32 = -50.0;
const ASLANT: f32 = 318.15;
const AROUND: [&[[f32; 2]]; 4] = [
    &[[0.0, -450.0]],
    &[[-450.0, 0.0], [450.0, 0.0]],
    &[[-ASLANT, -ASLANT], [0.0, 450.0], [ASLANT, -ASLANT]],
    &[[-450.0, 0.0], [0.0, -450.0], [0.0, 450.0], [450.0, 0.0]],
];
/// The walk: the whole way in sixty ticks, slower within reach; there, a part turns to the middle.
const WALK_SHARE: f32 = 6.0;
const STEP: f32 = 0.1;
const NEAR: f32 = 50.0;
const THERE: f32 = 20.0;
const WALK_TURN: f32 = 0.09;
const LOOK_TURN: f32 = 0.1;
/// The view as the parts gather: from this much of its distance, closing in on the rest of the way.
const VIEW_KEPT: f32 = 0.65;
const VIEW_SLOWS: f32 = 0.95;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Call,
    Wait,
    Act,
    Lights,
    Stand,
    Come,
    LightsGo,
    Walk,
    Raise,
    End,
}

/// A scene under way: ticks before it starts, its step with that step's ticks, its own, and the first view (what it
/// looks at, from how far, and how much of the way in is left).
#[derive(Clone, Copy, Debug)]
pub(super) struct Parts {
    back: bool,
    step: Step,
    wait: i32,
    time: i32,
    all: i32,
    view: Option<([f32; 3], f32, f32)>,
}

impl Parts {
    pub(super) fn new(scene: u16) -> Self {
        let back = scene == COMES_BACK;
        Self { back, step: Step::Call, wait: SCENE_START, time: 0, all: 0, view: None }
    }

    fn pack(&self) -> i32 {
        if self.back { BACK_PACK } else { APART_PACK }
    }
}

fn turned([x, y, z, w]: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let cross = |a: [f32; 3], b: [f32; 3]| {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    };
    let c = cross([x, y, z], v);
    let d = cross([x, y, z], c);
    std::array::from_fn(|i| v[i] + 2.0 * (w * c[i] + d[i]))
}

impl Fight {
    /// One tick of the scene. (Its rumble is not ported.)
    pub(super) fn parts_tick(&mut self, ev: &mut Vec<Event>) {
        let Some(mut s) = self.parts else { return };
        if s.wait > 0 {
            s.wait -= 1;
            if s.wait == 0 {
                self.end_ills();
                ev.push(Event::PackLoads(s.pack()));
            }
            self.parts = Some(s);
            return;
        }
        let step = s.step;
        let over = if s.back { self.comes_back(&mut s, ev) } else { self.comes_apart(&mut s, ev) };
        if over {
            ev.push(Event::ModelCamera(None));
            ev.extend((0..PLACES).map(|place| Event::Show { place, shown: true }));
            self.pop_positions(None);
            self.turn_home();
            self.parts = None;
            return;
        }
        let cameras = if s.back { BACK_CAMERAS } else { APART_CAMERAS };
        if let Some(&(_, model, points)) = cameras.iter().find(|c| c.0 == s.all) {
            s.view = None;
            ev.push(Event::ModelCamera(Some((s.pack(), model, points))));
        }
        if let Some((target, far, rest)) = &mut s.view {
            let distance = *far * ((1.0 - VIEW_KEPT) * *rest + VIEW_KEPT);
            *rest *= VIEW_SLOWS;
            ev.push(Event::LookFrom { target: *target, direction: [0.0, 0.0, 1.0], distance });
        }
        s.time = if s.step == step { s.time + 1 } else { 1 };
        s.all += 1;
        self.parts = Some(s);
    }

    fn lights(&self, s: &Parts, item: i32, place: usize, ev: &mut Vec<Event>) {
        let what = Effect::Pack { event: s.pack(), item };
        ev.push(Event::Effect { what, place, ticks: 0, user: place, on_enemies: true, target: place });
    }

    /// The unit at `place`, unseen until now, is there.
    fn comes_to_be(&mut self, place: usize, ev: &mut Vec<Event>) {
        self.add(0, 0, K_COLOUR, 0, place, 0, OWN_COLOUR);
        self.add(0, 0, K_ALPHA, 0, place, 0, FULL_ALPHA);
        ev.push(Event::Show { place, shown: true });
        ev.push(Event::Motion { place, motion: COMES, mode: 0, speed: 1.0 });
    }

    fn comes_apart(&mut self, s: &mut Parts, ev: &mut Vec<Event>) -> bool {
        let (albion, t) = (ALBION.0, s.time);
        match s.step {
            Step::Call => {
                log::debug!("battle: its parts come out of the boss");
                self.panels = true;
                self.pop_positions(None);
                self.turn_home();
                self.shot(battle_shots::NONE);
                ev.push(Event::ShowEnemies);
                self.plays(0, albion, CALLS);
                self.banner.show_for(Label::Skill(APART_NAME), NAME_TICKS);
                s.step = Step::Wait;
            }
            Step::Wait if t > CALLING => s.step = Step::Act,
            Step::Act => {
                self.plays(0, albion, ALBION_ACTS);
                s.step = Step::Lights;
            }
            Step::Lights => {
                if t == 1 {
                    ev.extend(PARTS.map(|(place, demon, ..)| Event::Appears { place, demon }));
                }
                if let Some(k) = PARTS.iter().position(|p| p.2 == t) {
                    let (place, _, _, [x, z]) = PARTS[k];
                    let from = &self.forms[albion];
                    let on = turned(from.rot, [x, 0.0, z]);
                    self.forms[place].pos = [from.pos[0] + on[0], 0.0, from.pos[2] + on[2]];
                    self.lights(s, LIGHTS + k as i32, place, ev);
                }
                if t > OUT_AT && !self.loading {
                    for (place, ..) in PARTS {
                        self.comes_to_be(place, ev);
                    }
                    s.step = Step::Stand;
                }
            }
            Step::Stand if t > STANDING => s.step = Step::Come,
            Step::Come => {
                for (k, (place, ..)) in PARTS.into_iter().enumerate() {
                    self.lights(s, COMINGS + k as i32, place, ev);
                }
                s.step = Step::LightsGo;
            }
            Step::LightsGo if t == LIGHTS_GO_AT => {
                ev.push(Event::EffectsEnd { event: s.pack(), items: (LIGHTS, COMINGS), ticks: LIGHTS_GO });
                s.step = Step::End;
            }
            Step::End if t >= APART_ENDS => {
                ev.push(Event::EnemiesLineUp);
                return true;
            }
            _ => {}
        }
        false
    }

    fn comes_back(&mut self, s: &mut Parts, ev: &mut Vec<Event>) -> bool {
        let (albion, t) = (ALBION.0, s.time);
        let there: Vec<usize> =
            PARTS.iter().map(|p| p.0).filter(|&i| self.forms[i].stat & F_USED != 0).collect();
        match s.step {
            Step::Call => {
                log::debug!("battle: {} parts bring the boss back", there.len());
                self.panels = true;
                self.shot(battle_shots::NONE);
                ev.push(Event::ShowEnemies);
                for &i in &there {
                    self.plays(0, i, CALLS);
                }
                self.banner.show_for(Label::Skill(BACK_NAME), NAME_TICKS);
                let (target, far) = battle_shots::enemies_ahead(&self.bodies());
                s.view = Some((target, far, 1.0));
                ev.push(Event::Appears { place: albion, demon: ALBION.1 });
                s.step = Step::Wait;
            }
            Step::Wait if t > WAITING => s.step = Step::Walk,
            Step::Walk => {
                self.gather(&there);
                if t >= WALK && !self.loading {
                    s.step = Step::Raise;
                }
            }
            Step::Raise => match t {
                1 => {
                    for i in there {
                        self.plays(0, i, PARTS_ACT);
                    }
                }
                FIRST_LIGHT => self.lights(s, 1, albion, ev),
                SECOND_LIGHT => self.lights(s, 2, albion, ev),
                BACK_AT => self.comes_to_be(albion, ev),
                LAST_LIGHT => {
                    ev.push(Event::EffectsEnd { event: s.pack(), items: (1, 3), ticks: BACK_LIGHTS_GO });
                    self.lights(s, 3, albion, ev);
                    s.step = Step::End;
                }
                _ => {}
            },
            Step::End if t >= BACK_ENDS => {
                // The player's side is next.
                self.state &= !ENEMY_TURN;
                return true;
            }
            _ => {}
        }
        false
    }

    /// The parts at `there` walk a tick toward their places about the middle, the way they face, turning as they go.
    fn gather(&mut self, there: &[usize]) {
        let Some(places) = there.len().checked_sub(1).and_then(|n| AROUND.get(n)) else { return };
        for (&i, &[x, z]) in there.iter().zip(*places) {
            let to = [MIDDLE[0] + x, 0.0, MIDDLE[2] + z + BEFORE];
            let f = &mut self.forms[i];
            let away = |p: [f32; 3]| (0..3).map(|k| (to[k] - p[k]) * (to[k] - p[k])).sum::<f32>().sqrt();
            let left = away(f.pos);
            if left <= THERE {
                f.turn = Some((flat_dir(MIDDLE, f.pos), LOOK_TURN));
                continue;
            }
            // (The speed is a whole number of tenths.)
            let mut speed = (away(f.home) / WALK_SHARE).trunc();
            if left <= NEAR {
                speed = (speed * left / NEAR).trunc();
            }
            f.turn = Some((flat_dir(to, f.pos), WALK_TURN));
            let ahead = forward(f.rot);
            for (at, way) in f.pos.iter_mut().zip(ahead) {
                *at += way * speed * STEP;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn battle(enemies: &[(usize, u16)]) -> Fight {
        let demon =
            |id: u16, flag| Unit { id, flag, hp: 99, max_hp: 99, level: 9, stats: [5; 6], ..Unit::default() };
        let mut units = vec![None; PLACES];
        units[0] = Some(demon(0, HERO | 3));
        for &(place, id) in enemies {
            units[place] = Some(demon(id, 0x23));
        }
        let form =
            |i: usize| Form::new(None, [i as f32 * 100.0, 0.0, 400.0], [0.0, 0.0, 0.0, 1.0], i < 4, None);
        Fight::new(Setup { encounter: 284, ..Setup::default() }, units, (0..PLACES).map(form).collect())
    }

    /// Runs a scene to its end: who came, the effects' numbers, and how long it was.
    fn run(f: &mut Fight, scene: u16) -> (Vec<(usize, u16)>, Vec<i32>, i32) {
        f.parts = Some(Parts::new(scene));
        let (mut came, mut lights, mut ticks) = (Vec::new(), Vec::new(), 0);
        while f.parts.is_some() && ticks < 1000 {
            let mut ev = Vec::new();
            f.parts_tick(&mut ev);
            f.turns_tick();
            for e in ev {
                match e {
                    Event::Appears { place, demon } => came.push((place, demon)),
                    Event::Effect { what: Effect::Pack { item, .. }, .. } => lights.push(item),
                    _ => {}
                }
            }
            ticks += 1;
        }
        (came, lights, ticks)
    }

    #[test]
    fn four_parts_come_out() {
        let mut f = battle(&[ALBION]);
        let (came, lights, ticks) = run(&mut f, COMES_APART);
        assert_eq!(came, [(4, 0x11A), (5, 0x119), (7, 0x118), (8, 0x117)]);
        assert_eq!(lights, [1, 2, 3, 4, 5, 6, 7, 8]);
        // It outlasts its last camera.
        assert!((0xBE..400).contains(&ticks), "{ticks}");
    }

    #[test]
    fn the_parts_left_gather_and_bring_it_back() {
        let mut f = battle(&[(4, 0x11A), (8, 0x117)]);
        f.state |= ENEMY_TURN;
        f.forms[4].pos = [-200.0, 0.0, 1000.0];
        f.forms[4].home = f.forms[4].pos;
        f.parts = Some(Parts::new(COMES_BACK));
        for _ in 0..0x3C + 0x55 {
            f.parts_tick(&mut Vec::new());
            f.turns_tick();
        }
        // The first of two gathers at the left of the middle.
        let [x, _, z] = f.forms[4].pos;
        assert!((x + 450.0).hypot(z - 550.0) < 60.0, "{x} {z}");
        let (came, lights, _) = run(&mut f, COMES_BACK);
        assert_eq!((came, lights), (vec![ALBION], vec![1, 2, 3]));
        assert!(f.state & ENEMY_TURN == 0);
    }
}
