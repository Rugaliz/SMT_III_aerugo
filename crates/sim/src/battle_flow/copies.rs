//! The boss that splits into four: the scene, and the fight against its copies.

use super::*;

/// The encounter it is met in, and the scene its script asks for.
pub(super) const ENCOUNTER: i32 = 199;
pub(super) const SCENE: u16 = 2;
/// Battle state: some enemies may be copies.
pub(super) const STAGED: u32 = battle_rules::STAGED;
/// A form that is a copy.
pub(super) const F_COPY: u32 = 0x1000;
/// The skill whose name and light the scene has, and how long the name stays.
const SKILL: usize = 0xE9;
const NAME_TICKS: u32 = 90;
const SOUND: &str = "BSE_E902_SE00";
/// Where the boss stands during the scene, and its copies.
const MIDDLE: usize = 5;
const COPIES: [usize; 3] = [4, 6, 7];
/// The splitting lasts this long; the second pair starts later.
const SPLIT_TICKS: i32 = 48;
const SECOND_AT: i32 = 11;
/// A copy slides to its place, rippling, and calms down.
const SLIDES: i32 = 10;
const CALM_AT: i32 = 24;
const RIPPLE: f32 = 0.5;
/// The camera's place, and how far round it goes each tick.
const EYE: [f32; 3] = [-397.4, -200.0, -1306.5];
const ROUND: f32 = -0.002_181_661_5;
/// The real one takes more room at full moon.
const FULL_MOON_ROOM: f32 = 200.0;
/// A copy that is struck is gone this long after; the others start and are locked for these ticks.
const BROKEN_TICKS: i32 = 22;
const GONE_TICKS: i32 = 30;
const START_TICKS: i32 = 20;
/// Once the real one is struck its copies fade, and are gone.
const FADES_AFTER: i32 = 5;
const FADE_TICKS: i32 = 17;
const FADED_TICKS: i32 = 28;

/// The motion it gathers itself in (its number, how it ends, its speed, and the ticks before it splits), and the one
/// the others start in.
const GATHERS: (i32, i32, f32, i32) = (4, 0, 1.16, 35);
const STARTS: (i32, i32, f32) = (14, 0, 1.0);

/// A step of the scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Called,
    Loading,
    Alone,
    Gathers,
    Four,
    Splits,
    Splitting,
    Real,
    Over,
}

/// The scene under way: its step, that step's ticks, and the ticks since the camera turned to it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Split {
    step: Step,
    /// Ticks before the first step.
    wait: i32,
    time: i32,
    camera: i32,
    /// Where each piece starts and ends.
    ways: [([f32; 3], [f32; 3]); 3],
}

impl Split {
    pub(super) fn new() -> Self {
        Self { step: Step::Called, wait: SCENE_START, time: 0, camera: 0, ways: Default::default() }
    }
}

/// How far a piece is on its way, and how much it ripples, `f` ticks after it started.
fn piece(f: i32) -> (f32, f32) {
    let ripple = match f {
        ..SLIDES => RIPPLE,
        SLIDES..CALM_AT => (1.0 - (f - SLIDES) as f32 / (CALM_AT - SLIDES) as f32) * RIPPLE,
        _ => 0.0,
    };
    ((f as f32 / SLIDES as f32).min(1.0), ripple)
}

/// Whether the unit at place `i` casts no shadow: the boss that splits, but for the real one at full moon.
pub fn hides_shadow(encounter: i32, moon_age: i32, fight: Option<&Fight>, i: usize) -> bool {
    encounter == ENCOUNTER
        && ENEMY.contains(&i)
        && (moon_age != FULL_MOON || fight.is_some_and(|f| f.split.is_some() || f.is_copy(i)))
}

impl Fight {
    /// One tick of the scene. (Its rumble is not ported.)
    pub(super) fn split_tick(&mut self, rng: &mut Rng, ev: &mut Vec<Event>) {
        let Some(mut s) = self.split else { return };
        if s.wait > 0 {
            s.wait -= 1;
            if s.wait == 0 {
                self.end_ills();
            }
            self.split = Some(s);
            return;
        }
        s.time += 1;
        s.camera += 1;
        let step = s.step;
        let Some(boss) = ENEMY.clone().find(|&i| self.forms[i].stat & F_USED != 0) else {
            self.split = None;
            return;
        };
        match step {
            Step::Called => {
                self.move_place(boss, MIDDLE);
                let demon = self.places[MIDDLE].unit.id;
                ev.push(Event::Split { from: boss, to: MIDDLE, copies: COPIES.to_vec(), demon });
                self.loading = true;
                s.step = Step::Loading;
            }
            // (The copies stand in line only once they split off.)
            Step::Loading if !self.loading => {
                ev.push(Event::SeNamed(SOUND));
                let m = GATHERS;
                ev.push(Event::Motion { place: MIDDLE, motion: m.0, mode: m.1, speed: m.2 });
                ev.push(Event::SkillStart(SKILL));
                self.banner.show_for(Label::Skill(SKILL as u16), NAME_TICKS);
                s.step = Step::Alone;
            }
            Step::Alone => {
                ev.push(Event::LineUp { without: COPIES.iter().fold(0, |m, i| m | 1 << i) });
                s.step = Step::Gathers;
            }
            Step::Gathers if s.time > GATHERS.3 => s.step = Step::Four,
            Step::Four => {
                ev.push(Event::LineUp { without: 0 });
                ev.extend(COPIES.map(|place| Event::Show { place, shown: false }));
                self.shot(battle_shots::NONE);
                s.camera = 0;
                s.step = Step::Splits;
            }
            Step::Splits => {
                let at = |i: usize| self.forms[i].pos;
                s.ways = [(at(MIDDLE), at(6)), (at(MIDDLE), at(4)), (at(6), at(7))];
                s.step = Step::Splitting;
                self.view_split(s.camera, ev);
                self.split_pieces(&s, 0, ev);
            }
            Step::Splitting => {
                self.view_split(s.camera, ev);
                self.split_pieces(&s, s.time, ev);
                if s.time > SPLIT_TICKS {
                    self.shot(battle_shots::AFTER_SPLIT);
                    s.step = Step::Real;
                }
            }
            Step::Real => {
                for i in ENEMY {
                    self.forms[i].stat |= F_COPY;
                    self.forms[i].ripple = 0.0;
                }
                let real = ENEMY.start + rng.below(4) as usize;
                self.forms[real].stat &= !F_COPY;
                log::debug!("battle: the real one stands at place {real}");
                if self.setup.moon_age == FULL_MOON {
                    ev.push(Event::Room { place: real, size: FULL_MOON_ROOM });
                }
                ev.push(Event::LineUp { without: 0 });
                // (Whose side is next is known by the last step.)
                ev.push(Event::SplitOver);
                s.step = Step::Over;
            }
            Step::Over => {
                ev.push(Event::SkillEnd);
                if self.players_next {
                    self.state &= !ENEMY_TURN;
                }
                self.split = None;
                return;
            }
            Step::Loading | Step::Gathers => {}
        }
        if s.step != step {
            s.time = 0;
        }
        self.split = Some(s);
    }

    /// The enemies' statuses end as a scene starts.
    pub(super) fn end_ills(&mut self) {
        for i in ENEMY {
            if self.forms[i].stat & F_USED != 0 && self.places[i].unit.bad_status & STATUS != 0 {
                self.add_ill_end(0, 0, i);
            }
        }
    }

    /// The unit at place `from` stands at place `to` from now on.
    fn move_place(&mut self, from: usize, to: usize) {
        if from == to {
            return;
        }
        self.places[to] = std::mem::take(&mut self.places[from]);
        self.forms[to] = std::mem::take(&mut self.forms[from]);
        for o in self.order.iter_mut().filter(|o| **o == from as i8) {
            *o = to as i8;
        }
    }

    /// The copies are there: each like the boss.
    pub fn copy_boss(&mut self, place: usize, form: Form) {
        self.places[place] = self.places[MIDDLE].clone();
        let stat = F_USED | F_MODEL | F_SHOWN | F_ENEMY_SIDE;
        self.forms[place] = Form { stat, colour: 0x80, alpha: 0, tinted: true, ..form };
        self.enemies += 1;
    }

    fn view_split(&self, t: i32, ev: &mut Vec<Event>) {
        let target = battle_shots::side_middle(&self.bodies(), true);
        let way: [f32; 3] = std::array::from_fn(|i| target[i] - EYE[i]);
        let distance = way.iter().map(|v| v * v).sum::<f32>().sqrt();
        let direction = battle_shots::rot_y(t as f32 * ROUND, way.map(|v| v / distance));
        ev.push(Event::LookFrom { target, direction, distance });
    }

    /// Tick `t` of the splitting.
    fn split_pieces(&mut self, s: &Split, t: i32, ev: &mut Vec<Event>) {
        let pieces = [(6, t, CALM_AT), (4, t - SECOND_AT, i32::MAX), (7, t - SECOND_AT, i32::MAX)];
        for ((place, f, last), (from, to)) in pieces.into_iter().zip(s.ways) {
            if !(0..=last).contains(&f) || t >= SPLIT_TICKS {
                continue;
            }
            let (way, ripple) = piece(f);
            let form = &mut self.forms[place];
            form.pos = std::array::from_fn(|i| from[i] + (to[i] - from[i]) * way);
            form.ripple = ripple;
            if f == 1 {
                ev.push(Event::Show { place, shown: true });
            }
            if f > 0 {
                form.alpha = OWN_COLOUR as u8;
            }
        }
    }

    /// Whether the unit at place `i` is a copy.
    pub(super) fn is_copy(&self, i: usize) -> bool {
        self.state & STAGED != 0 && self.forms[i].stat & F_COPY != 0
    }

    /// Place `d` leaves the battle at tick `at` of action `id`, with nothing won for it.
    fn copy_leaves(&mut self, at: i32, id: u32, d: usize) {
        self.places[d].flag |= 0x30;
        self.add(at, 0, K_RETURN, id, d, 1, 0);
    }

    /// The other enemies on the stage.
    fn others(&self, d: usize) -> Vec<usize> {
        let there = |i: &usize| self.forms[*i].stat & (F_USED | F_MODEL) == F_USED | F_MODEL;
        ENEMY.filter(|&i| i != d).filter(there).collect()
    }

    /// A copy is struck: it is gone, and the others start.
    pub(super) fn copy_breaks(&mut self, k: usize, d: usize, frame: i32) {
        let id = self.actions[k].id;
        log::debug!("battle: place {d} was a copy");
        self.add_word(frame, id, d, battle_panel::WORD_BLOCK);
        self.add(frame + 1, 0, K_ALPHA, id, d, 0, 0);
        self.copy_leaves(frame + BROKEN_TICKS, id, d);
        tl_set(&mut self.actions[k].times[d], frame, GONE_TICKS, GONE_TICKS);
        for i in self.others(d) {
            let p = self.add(frame + BROKEN_TICKS, 0, K_MOTION, id, i, STARTS.0, STARTS.1);
            self.packets[p].f = STARTS.2;
            tl_set(&mut self.actions[k].times[i], frame + BROKEN_TICKS, START_TICKS, START_TICKS);
        }
    }

    /// The real one is struck: every copy fades.
    pub(super) fn copies_fade(&mut self, k: usize, d: usize, frame: i32) {
        let (id, frame) = (self.actions[k].id, frame + FADES_AFTER);
        for i in self.others(d) {
            if self.places[i].flag & 0x20 != 0 {
                continue;
            }
            log::debug!("battle: the copy at place {i} fades");
            self.add(frame, FADE_TICKS, K_COPY_FADES, id, i, 0, 0);
            self.copy_leaves(frame + FADED_TICKS, id, i);
            tl_set(&mut self.actions[k].times[i], frame, GONE_TICKS, GONE_TICKS);
        }
    }

    /// Tick `t` of a copy's fading.
    pub(super) fn copy_fades(&mut self, d: usize, t: u32) {
        let left = (1.0 - t as f32 / FADE_TICKS as f32).max(0.0);
        let f = &mut self.forms[d];
        (f.alpha, f.ripple, f.tinted) = ((left * 128.0) as u8, (1.0 - left) * RIPPLE, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOSS: u16 = 0x10D;

    fn battle() -> Fight {
        let demon = |id: u16, flag| Unit {
            id,
            flag,
            hp: 500,
            max_hp: 500,
            mp: 50,
            max_mp: 50,
            level: 30,
            stats: [20; 6],
            ..Unit::default()
        };
        let form = |x: f32, back| Form::new(None, [x, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], back, None);
        let mut units = vec![None; PLACES];
        units[0] = Some(demon(0, HERO | 3));
        units[4] = Some(demon(BOSS, 0x22));
        let forms = (0..PLACES).map(|i| form(i as f32 * 100.0, i < 4)).collect();
        let setup = Setup { encounter: ENCOUNTER, ..Setup::default() };
        Fight::new(setup, units, forms)
    }

    /// Runs the scene to its end, as the stage would.
    fn split(f: &mut Fight, rng: &mut Rng) -> Vec<Event> {
        f.split = Some(Split::new());
        let mut all = Vec::new();
        for _ in 0..200 {
            let mut ev = Vec::new();
            f.loading = false;
            f.split_tick(rng, &mut ev);
            for e in &ev {
                if let Event::Split { copies, .. } = e {
                    for &i in copies {
                        let form =
                            Form::new(None, [i as f32 * 100.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], false, None);
                        f.copy_boss(i, form);
                    }
                }
            }
            all.extend(ev);
            if f.split.is_none() {
                return all;
            }
        }
        panic!("the scene does not end");
    }

    #[test]
    fn the_boss_splits_and_one_is_real() {
        let mut f = battle();
        f.places[4].unit.hp = 321;
        let ev = split(&mut f, &mut Rng::seeded(3));
        assert!(ev.contains(&Event::SplitOver));
        assert_eq!(f.enemies, 4);
        assert!(
            (4..8)
                .all(|i| f.places[i].unit.hp == 321 && f.forms[i].alpha == 0x80 && f.forms[i].ripple == 0.0)
        );
        assert_eq!((4..8).filter(|&i| !f.is_copy(i)).count(), 1);
    }

    #[test]
    fn the_players_side_may_go_next() {
        let mut f = battle();
        f.state |= ENEMY_TURN;
        split(&mut f, &mut Rng::seeded(3));
        assert!(f.state & ENEMY_TURN != 0);
        f.players_next = true;
        split(&mut f, &mut Rng::seeded(4));
        assert_eq!(f.state & ENEMY_TURN, 0);
    }

    #[test]
    fn a_struck_copy_goes_and_the_real_one_takes_them_all() {
        let mut f = battle();
        split(&mut f, &mut Rng::seeded(3));
        let real = (4..8).find(|&i| !f.is_copy(i)).unwrap();
        let copy = (4..8).find(|&i| f.is_copy(i)).unwrap();
        f.actions = vec![Action { id: 9, ..Action::default() }];
        f.copy_breaks(0, copy, 0);
        let run = |f: &mut Fight| {
            for _ in 0..60 {
                f.packets_tick(&mut Vec::new());
            }
        };
        run(&mut f);
        assert_eq!(f.enemies, 3);
        assert!(!f.alive(copy) && f.alive(real));
        f.copies_fade(0, real, 0);
        run(&mut f);
        assert_eq!(f.enemies, 1);
        assert!(f.alive(real));
    }

    #[test]
    fn copies_change_how_skills_fall() {
        let mut f = battle();
        split(&mut f, &mut Rng::seeded(3));
        let copy = (4..8).find(|&i| f.is_copy(i)).unwrap();
        let rules = battle_rules::Battle {
            difficulty: 1,
            moon_age: 0,
            hardest_event: false,
            state: f.state & STAGED,
            encounter: ENCOUNTER,
            enemies: f.enemies,
            own_attribute: 0,
        };
        let (su, du) = (f.places[0].unit.clone(), f.places[copy].unit.clone());
        let s = fighter(0, &su, 500, &f.places[0], None, 1);
        let mut d = fighter(copy, &du, 500, &f.places[copy], None, 1);
        d.copy = true;
        let one = battle_rules::strike_target(&rules, 0, &s, &d, 1, 1.0, &mut Rng::seeded(1));
        assert_eq!(one.hit, Hit::Special(battle_rules::COPY_STRUCK));
        // One that strikes all has no effect while there are copies.
        let all = (1..288)
            .find(|&n| {
                battle_rules::rule(n).is_some_and(|r| r.target_kind == 1 && r.program == 0)
                    && battle_rules::attribute(&rules, n) == 5
            })
            .unwrap();
        let hit = battle_rules::strike_target(&rules, all, &s, &d, 1, 1.0, &mut Rng::seeded(1)).hit;
        assert_eq!(hit, Hit::Missed);
    }

    #[test]
    fn pieces_slide_and_calm_down() {
        assert_eq!(piece(0), (0.0, RIPPLE));
        assert_eq!(piece(5), (0.5, RIPPLE));
        assert_eq!(piece(17), (1.0, RIPPLE * 0.5));
        assert_eq!(piece(24), (1.0, 0.0));
    }
}
