//! Baal's Avatar calls two to its sides.

use super::*;
use crate::battle_effects::ARRIVAL;

pub(super) const SCENE: u16 = 11;
/// The scene's files, its effect and sound, and the models that lead the camera, by its ticks.
pub const PACK: i32 = 911;
const EFFECT: i32 = 1;
const SOUND: &str = "BSE_E904_SE01";
const CAMERAS: [(i32, &str, [usize; 2]); 3] =
    [(0, "e911_0", [1, 2]), (0x28, "e911_1", [1, 2]), (0x4B, "e911_2", [1, 2])];
/// Where it stands, the skill whose name and light the scene has, how long the name stays, and its motion.
const CALLER: usize = 5;
const SKILL: usize = 0xE6;
const NAME_TICKS: u32 = 90;
const MOTION: i32 = 0x10;
/// Those it calls: their places, who they are, and when they are seen.
const CALLED: [(usize, i32, i32); 2] = [(4, 0x122, 0x4B), (6, 0x121, 0x53)];
const SHAKE: (i32, i32) = (10, 600);
const LENGTH: i32 = 0x90;

/// The scene under way: ticks before it starts, then its own.
#[derive(Clone, Copy, Debug)]
pub(super) struct Calling {
    wait: i32,
    time: i32,
}

impl Calling {
    pub(super) fn new() -> Self {
        Self { wait: SCENE_START, time: 0 }
    }
}

impl Fight {
    /// One tick of the scene. (Its rumble and the light it throws are not ported.)
    pub(super) fn calling_tick(&mut self, ev: &mut Vec<Event>) {
        let Some(mut s) = self.calling else { return };
        if s.wait > 0 {
            s.wait -= 1;
            if s.wait == 0 {
                self.end_ills();
                ev.extend([Event::PackLoads(PACK), Event::SeNamed(SOUND)]);
            }
            self.calling = Some(s);
            return;
        }
        // Those called are waited for as they are to be seen.
        if self.loading && CALLED.iter().any(|c| c.2 == s.time) {
            return;
        }
        let t = s.time;
        if let Some(&(_, model, points)) = CAMERAS.iter().find(|c| c.0 == t) {
            ev.push(Event::ModelCamera(Some((PACK, model, points))));
        }
        if t == 0 {
            log::debug!("battle: two are called");
            self.pop_positions(None);
            self.turn_home();
            self.shot(battle_shots::NONE);
            ev.push(Event::ShowEnemies);
            ev.push(Event::Motion { place: CALLER, motion: MOTION, mode: 2, speed: 1.0 });
            ev.push(Event::SkillStart(SKILL));
            let what = Effect::Pack { event: PACK, item: EFFECT };
            ev.push(Event::Effect {
                what,
                place: CALLER,
                ticks: 0,
                user: CALLER,
                on_enemies: true,
                target: CALLER,
            });
            self.banner.show_for(Label::Skill(SKILL as u16), NAME_TICKS);
            for (place, demon, _) in CALLED {
                if self.forms[place].stat & F_USED == 0 {
                    self.add(0, 0, K_CALL, 0, place, demon, -1);
                }
            }
        }
        for (place, ..) in CALLED.iter().filter(|c| c.2 == t) {
            self.add(1, 0, K_ALPHA, 0, *place, CALL_ALPHA, FULL_ALPHA);
            self.add(CALL_COLOUR_AT, 0, K_COLOUR, 0, *place, CALL_COLOUR, OWN_COLOUR);
            self.add(1, 0, K_HIT_EFFECT, 0, *place, ARRIVAL, 0);
            ev.push(Event::Shake { ticks: SHAKE.0, range: SHAKE.1 });
        }
        s.time += 1;
        if s.time > LENGTH {
            ev.extend([Event::ModelCamera(None), Event::SkillEnd]);
            ev.extend((0..PLACES).map(|place| Event::Show { place, shown: true }));
            self.pop_positions(None);
            self.turn_home();
            self.calling = None;
            return;
        }
        self.calling = Some(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_come_to_its_sides() {
        let demon =
            |id: u16, flag| Unit { id, flag, hp: 99, max_hp: 99, level: 9, stats: [5; 6], ..Unit::default() };
        let mut units = vec![None; PLACES];
        units[0] = Some(demon(0, HERO | 3));
        units[CALLER] = Some(demon(0x120, 0x22));
        let form =
            |i: usize| Form::new(None, [i as f32 * 100.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], i < 4, None);
        let setup = Setup { encounter: 333, ..Setup::default() };
        let mut f = Fight::new(setup, units, (0..PLACES).map(form).collect());
        f.calling = Some(Calling::new());
        let mut called = Vec::new();
        for _ in 0..400 {
            let mut ev = Vec::new();
            f.calling_tick(&mut ev);
            called.extend(f.packets.iter().filter(|p| p.kind == K_CALL).map(|p| (p.place, p.a)));
            f.packets.clear();
        }
        assert_eq!(called, [(4, 0x122), (6, 0x121)]);
        assert!(f.calling.is_none());
    }
}
