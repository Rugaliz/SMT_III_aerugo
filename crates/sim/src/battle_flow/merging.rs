//! The bosses that merge into one: they gather along moving points, light swallows them, and a bigger one falls from
//! above in their place.

use super::*;
use crate::battle_effects::ARRIVAL;

/// The sound of an arrival.
pub const ARRIVAL_SOUND: i32 = 0x10001;

pub(super) const SCENE: u16 = 1;
/// The scene's files: its pack, the model whose points lead the way, and its effect with the cut that plays.
pub const PACK: i32 = 901;
pub const PATH: (&str, &str, &str) = ("e901", "dds3data/event_pb/e901", "e901_be_0");
pub const EFFECT: (i32, u8) = (2, 2);
/// How many points lead the way.
pub const POINTS: usize = 6;
/// The skill whose name and light the scene has, and how long the name stays.
const SKILL: usize = 0xE8;
const NAME_TICKS: u32 = 90;
/// The motions they call each other in and merge in (number, speed); the others call this much later, by chance.
const CALLS: (i32, f32) = (16, 1.0);
const MERGES: (i32, f32) = (3, 1.0);
const LATER: (i32, u32) = (15, 15);
/// Which encounter follows: fewer than this many of them, and the encounter.
const FOLLOWS: [(usize, i32); 3] = [(4, 0x112), (6, 0x111), (usize::MAX, 0x110)];
/// The ticks of its steps.
const CALLING: i32 = 0x41;
const VIEW_AT: i32 = 2;
const ICONS_GO_AT: i32 = 5;
const GATHERED_AT: i32 = 0x38;
const MERGES_AT: i32 = 0xB;
const LIGHT_AT: i32 = 0x19;
const MERGED_AT: i32 = 0x31;
const COMING: i32 = 0x1E;
const LANDS_AT: i32 = 3;
const FALL_VIEW_AT: i32 = 4;
const SHAKE_AT: i32 = 5;
const SHAKE: (i32, i32) = (30, 600);
const ENDS_AT: i32 = 0x6F;
/// They turn toward the first point, then toward one far ahead: each with its share a tick.
const TURNS_UNTIL: i32 = 0x33;
const AHEAD: [([f32; 3], f32); 2] = [([0.0, 0.0, -100.0], 0.08), ([0.0, 0.0, -5000.0], 0.05)];
/// Where the camera looks at the gathering from, along the stage.
const GATHER_VIEW: [f32; 3] = [0.0, -88.75, -889.94];
/// The new one starts this high and falls this much a tick.
const HIGH: f32 = 1000.0;
const FALLS: f32 = 150.0;
/// The last view's step along its way, and how it slows.
const VIEW_STEP: f32 = 0.0125;
const VIEW_SLOWS: (f32, f32, f32) = (0.75, 0.965, 0.001);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Call,
    Calling,
    SetUp,
    Gather,
    Merge,
    Clear,
    Next,
    Loading,
    Coming,
    Ready,
    Falling,
    Landed,
}

/// The scene under way: its step and that step's ticks, the encounter that follows, and the last view (the eye's way,
/// how far along it is, its step and what it looks at).
#[derive(Clone, Copy, Debug)]
pub(super) struct Merging {
    step: Step,
    wait: i32,
    time: i32,
    follows: i32,
    way: [[f32; 3]; 4],
    along: f32,
    speed: f32,
    target: [f32; 3],
}

impl Merging {
    pub(super) fn new() -> Self {
        Self {
            step: Step::Call,
            wait: SCENE_START,
            time: 0,
            follows: 0,
            way: [[0.0; 3]; 4],
            along: 0.0,
            speed: 0.0,
            target: [0.0; 3],
        }
    }

    /// The last view's next pose.
    fn view(&mut self) -> Event {
        if self.along > VIEW_SLOWS.0 {
            self.speed *= VIEW_SLOWS.1;
            if self.speed < VIEW_SLOWS.2 {
                self.speed = 0.0;
            }
        }
        let (t, u) = (self.along, 1.0 - self.along);
        let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
        let eye: [f32; 3] = std::array::from_fn(|i| (0..4).map(|n| k[n] * self.way[n][i]).sum());
        self.along = (self.along + self.speed).min(1.0);
        let way: [f32; 3] = std::array::from_fn(|i| self.target[i] - eye[i]);
        let distance = way.iter().map(|v| v * v).sum::<f32>().sqrt();
        Event::LookFrom { target: self.target, direction: way.map(|v| v / distance), distance }
    }
}

impl Fight {
    /// One tick of the scene. (Its rumble is not ported.)
    pub(super) fn merging_tick(&mut self, rng: &mut Rng, ev: &mut Vec<Event>) {
        let Some(mut s) = self.merging else { return };
        if s.wait > 0 {
            s.wait -= 1;
            if s.wait == 0 {
                self.end_ills();
            }
            self.merging = Some(s);
            return;
        }
        s.time += 1;
        let (step, t) = (s.step, s.time);
        let there: Vec<usize> = ENEMY.filter(|&i| self.forms[i].stat & F_USED != 0).collect();
        match step {
            Step::Call => {
                self.panels = true;
                self.pop_positions(None);
                self.turn_home();
                let n = there.len();
                s.follows = FOLLOWS.iter().find(|f| n < f.0).map_or(FOLLOWS[2].1, |f| f.1);
                // The middle one calls first.
                let mut order = there;
                order.swap(0, n / 2);
                for (k, &i) in order.iter().enumerate() {
                    let at = if k == 0 { 0 } else { LATER.0 + rng.below(LATER.1) as i32 };
                    self.plays(at, i, CALLS);
                }
                ev.push(Event::SkillStart(SKILL));
                self.shot(battle_shots::CALLING);
                self.banner.show_for(Label::Skill(SKILL as u16), NAME_TICKS);
                log::debug!("battle: {n} merge into encounter {:#x}", s.follows);
                s.step = Step::Calling;
            }
            Step::Calling if t > CALLING => s.step = Step::SetUp,
            Step::SetUp => {
                ev.push(Event::PathStarts);
                s.step = Step::Gather;
            }
            Step::Gather if t >= GATHERED_AT => {
                ev.push(Event::PathEnds);
                s.step = Step::Merge;
            }
            Step::Gather => {
                if t == VIEW_AT {
                    self.shot(battle_shots::NONE);
                    let target = [GATHER_VIEW[0], GATHER_VIEW[1], GATHER_VIEW[2] + 1.0];
                    ev.push(Event::LookFrom { target, direction: [0.0, 0.0, 1.0], distance: 1.0 });
                }
                if t == ICONS_GO_AT {
                    (self.press.full, self.press.total) = (0, 0);
                }
                let (ahead, share) = AHEAD[usize::from(t >= TURNS_UNTIL)];
                if let Some(points) = self.path_points {
                    for (k, &at) in points.iter().rev().enumerate() {
                        let f = &mut self.forms[ENEMY.start + k];
                        if f.stat & F_USED != 0 {
                            f.pos = at;
                            f.turn = Some((flat_dir(ahead, at), share));
                        }
                    }
                }
            }
            Step::Merge if t >= MERGED_AT => s.step = Step::Clear,
            Step::Merge => {
                if t == MERGES_AT {
                    for i in there {
                        self.plays(0, i, MERGES);
                    }
                }
                if t == LIGHT_AT {
                    ev.push(Event::PathLight);
                }
            }
            Step::Clear => {
                for i in ENEMY {
                    if self.forms[i].stat & F_USED != 0 {
                        ev.push(Event::Hide(i));
                    }
                    (self.forms[i], self.places[i]) = (Form::default(), Place::default());
                }
                self.enemies = 0;
                s.step = Step::Next;
            }
            Step::Next => {
                self.setup.encounter = s.follows;
                (self.order, self.order_index) = ([-1; ORDER], -1);
                (self.turn, self.escapes, self.calls, self.end) = (0, 0, -1, 0);
                self.loading = true;
                ev.push(Event::Follows(s.follows));
                s.step = Step::Loading;
            }
            Step::Loading if !self.loading && !there.is_empty() => {
                self.forms[there[0]].pos[1] -= HIGH;
                s.step = Step::Coming;
            }
            Step::Coming if t > COMING => s.step = Step::Ready,
            Step::Ready => s.step = Step::Falling,
            Step::Falling | Step::Landed => {
                let Some(&boss) = there.first() else {
                    self.merging = None;
                    return;
                };
                if step == Step::Falling {
                    if t == LANDS_AT {
                        let what = Effect::Own(ARRIVAL);
                        ev.push(Event::Effect {
                            what,
                            place: boss,
                            ticks: 0,
                            user: boss,
                            on_enemies: true,
                            target: boss,
                        });
                        ev.push(Event::Se(ARRIVAL_SOUND));
                    }
                    if t == SHAKE_AT {
                        ev.push(Event::Shake { ticks: SHAKE.0, range: SHAKE.1 });
                    }
                    let y = &mut self.forms[boss].pos[1];
                    *y += FALLS;
                    if *y > 0.0 {
                        *y = 0.0;
                        s.step = Step::Landed;
                    }
                    if t == FALL_VIEW_AT {
                        ev.extend((0..PLACES).map(|place| Event::Show { place, shown: true }));
                        (s.target, s.way) = battle_shots::landing(&self.bodies());
                        (s.along, s.speed) = (0.0, VIEW_STEP);
                    }
                }
                if s.speed > 0.0 || s.along > 0.0 {
                    ev.push(s.view());
                }
                if step == Step::Landed && t >= ENDS_AT {
                    ev.extend([Event::SkillEnd, Event::PathGone]);
                    self.pop_positions(None);
                    self.turn_home();
                    self.state |= ENEMY_TURN;
                    (self.press.full, self.press.total) = (0, 0);
                    self.merging = None;
                    return;
                }
            }
            Step::Calling | Step::Loading | Step::Coming => {}
        }
        if s.step != step {
            s.time = 0;
        }
        self.merging = Some(s);
    }

    /// The unit at place `i` plays a motion once, in `at` ticks.
    pub(super) fn plays(&mut self, at: i32, i: usize, (motion, speed): (i32, f32)) {
        let p = self.add(at, 0, K_MOTION, 0, i, motion, 0);
        self.packets[p].f = speed;
    }

    /// An enemy of the encounter that follows stands at `place`.
    pub fn follows(&mut self, place: usize, unit: Unit, form: Form) {
        let flag = IN | ENEMY_SIDE;
        self.places[place] = Place { flag, skills_owned: unit.skills.clone(), unit, ..Place::default() };
        let stat = F_USED | F_MODEL | F_SHOWN | F_ENEMY_SIDE;
        self.forms[place] = Form { stat, colour: 128, alpha: 128, ..form };
        self.enemies += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn battle(n: usize) -> Fight {
        let demon =
            |id: u16, flag| Unit { id, flag, hp: 99, max_hp: 99, level: 9, stats: [5; 6], ..Unit::default() };
        let mut units = vec![None; PLACES];
        units[0] = Some(demon(0, HERO | 3));
        for u in units.iter_mut().skip(4).take(n) {
            *u = Some(demon(0x101, 0x22));
        }
        let form =
            |i: usize| Form::new(None, [i as f32 * 100.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], i < 4, None);
        let setup = Setup { encounter: 20, ..Setup::default() };
        Fight::new(setup, units, (0..PLACES).map(form).collect())
    }

    fn run(n: usize) -> (Fight, Vec<Event>) {
        let mut f = battle(n);
        let mut rng = Rng::seeded(5);
        f.merging = Some(Merging::new());
        let mut all = Vec::new();
        for _ in 0..600 {
            let mut ev = Vec::new();
            f.loading = false;
            f.path_points = Some([[0.0, -100.0, 380.0]; POINTS]);
            f.merging_tick(&mut rng, &mut ev);
            if let Some(Event::Follows(e)) = ev.iter().find(|e| matches!(e, Event::Follows(_))) {
                let demon = ENCOUNTERS[*e as usize].demons[0];
                let form = Form::new(None, [0.0, 0.0, 400.0], [0.0, 0.0, 0.0, 1.0], false, None);
                f.follows(4, Unit { id: demon, hp: 9, max_hp: 9, flag: 0x22, ..Unit::default() }, form);
            }
            all.extend(ev);
            if f.merging.is_none() {
                return (f, all);
            }
        }
        panic!("the scene does not end");
    }

    #[test]
    fn more_of_them_make_a_bigger_one() {
        for (n, encounter, demon) in
            [(1, 0x112, 0x128), (3, 0x112, 0x128), (5, 0x111, 0x127), (6, 0x110, 0x126)]
        {
            let (f, _) = run(n);
            assert_eq!((f.setup.encounter, f.enemies, f.places[4].unit.id), (encounter, 1, demon));
        }
    }

    #[test]
    fn the_new_one_lands_and_the_enemies_go_next() {
        let (f, ev) = run(6);
        assert_eq!(f.forms[4].pos[1], 0.0);
        assert!(f.state & ENEMY_TURN != 0 && f.press.total == 0);
        let views: Vec<_> = ev
            .iter()
            .filter_map(|e| match e {
                Event::LookFrom { distance, .. } => Some(*distance),
                _ => None,
            })
            .collect();
        // The gathering's view, then the landing's drawing back.
        assert_eq!(views[0], 1.0);
        assert!(views.last().unwrap() > &views[1], "{views:?}");
        assert!(
            ev.contains(&Event::PathStarts) && ev.contains(&Event::PathEnds) && ev.contains(&Event::PathGone)
        );
    }
}
