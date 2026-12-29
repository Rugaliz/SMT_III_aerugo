//! How an enemy chooses its action from its table: three checks pick a row of actions, one action of the row is
//! drawn by its share, and its target is found by the action's rule.

use std::cell::RefCell;

use crate::battle_rules;
use crate::devil_ai_tables::DevilAi;
use crate::global::Unit;
use crate::rng::Rng;

/// Places in the battle and the first of the enemies'.
const PLACES: usize = 16;
const FIRST_ENEMY: usize = 4;
const LAST_ENEMY: usize = 13;
/// Place bits: in the battle; returned, falling (and fallen).
const IN: u32 = 1;
const GONE: u32 = 0x38;
/// Unit bit: the hero.
const HERO: u32 = 4;
/// Battle state bits: back attack, enemies struck first, the enemies' side is acting.
pub const BACK_ATTACK: u32 = 0x10;
pub const FIRST_STRIKE: u32 = 0x80;
pub const ENEMY_TURN: u32 = 8;
/// Counters: the checks' own counts (one per check, from 1); charge; their highest value.
const CHARGE: usize = 0xF;
const COUNT_MOST: i16 = 0x7F;
/// The skill that makes the attack hit every target.
const ATTACK_ALL: i32 = 0x130;
/// Place bit: its next hits are critical.
pub const CERTAIN_CRITICAL: u32 = 0x100;
/// How far a counter can be raised, and lowered.
const RAISED_MOST: i16 = 4;
const LOWERED_MOST: i16 = -4;
/// Status kinds (low twelve bits); flying.
const STATUS: u16 = 0xFFF;
const FLY: u16 = 0x200;
/// Action codes of the table: attack, leave, pass, the eighth command; the first summon/call codes.
const ACT_ATTACK: u16 = 0x8000;
const ACT_LEAVE: u16 = 0x8001;
const ACT_PASS: u16 = 0x8002;
const ACT_NINE: u16 = 0x8003;
/// The skills enemies call others with.
pub const SUMMONS: [i32; 7] = [0xDE, 0xE2, 0xE3, 0xE4, 0xE5, 0xE6, 0xFC];
/// Commands: attack, skill, pass, leave, the ninth.
pub const ATTACK: i32 = 0;
pub const SKILL: i32 = 1;
pub const PASS: i32 = 3;
pub const LEAVE: i32 = 7;
pub const NINE: i32 = 9;

/// One place as the AI sees it.
#[derive(Clone, Debug, Default)]
pub struct Place {
    pub unit: Unit,
    /// Place bits (in the battle, enemy side, returned/falling).
    pub flag: u32,
    pub counters: [i16; battle_rules::COUNTERS],
    pub skills_owned: Vec<i32>,
}

impl Place {
    pub fn alive(&self) -> bool {
        self.flag & IN != 0 && self.flag & GONE == 0
    }
}

/// What the AI reads besides the places.
#[derive(Clone, Debug, Default)]
pub struct Situation {
    pub me: usize,
    pub turn: i32,
    pub state: u32,
    /// Units on the player's side and on the enemies'.
    pub players: i32,
    pub enemies: i32,
    pub hero_level: i32,
    pub difficulty: i32,
    /// The empty places an enemy may call another to (bit per place).
    pub open: u16,
    /// What the choice needed that is not ported, once it met such a thing: the choice then does not count.
    pub missing: RefCell<Option<String>>,
}

impl Situation {
    pub fn miss(&self, what: &str) {
        self.missing.borrow_mut().get_or_insert_with(|| what.to_string());
    }

    pub fn stopped(&self) -> bool {
        self.missing.borrow().is_some()
    }
}

/// What an enemy chose: its command, the command's value (a skill), its targets (bit per place) and the demon it calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    /// (`NOTHING`: the unit's script set none.)
    pub command: i32,
    pub index: i32,
    pub select: u16,
    pub summon: u16,
}

pub const NOTHING: i32 = -1;

const fn pass() -> Choice {
    Choice { command: PASS, index: 0, select: 0, summon: 0 }
}

fn bit(i: usize) -> u32 {
    1 << i
}

fn percent(u: &Unit) -> u32 {
    if u.max_hp == 0 { 0 } else { u32::from(u.hp) * 100 / u32::from(u.max_hp) }
}

/// The places of the enemies' side (the AI's friends) and of the player's (its enemies) that are still in.
fn friends(p: &[Place]) -> impl Iterator<Item = usize> + '_ {
    (FIRST_ENEMY..=LAST_ENEMY).filter(|&i| p[i].alive())
}

fn foes(p: &[Place]) -> impl Iterator<Item = usize> + '_ {
    (0..FIRST_ENEMY).filter(|&i| p[i].alive())
}

/// Whether a counter of a place is raised (even `n`), lowered (odd) or set (from 0xB), or is so as far as it goes.
fn counter_is(p: &Place, n: u32, most: bool) -> bool {
    let k = n as usize;
    match n {
        0..=9 if k.is_multiple_of(2) => p.counters[4 + k / 2] >= if most { RAISED_MOST } else { 1 },
        0..=9 => p.counters[4 + k / 2] <= if most { LOWERED_MOST } else { -1 },
        0xB..=0x11 => p.counters[k - 2] >= 1,
        _ => false,
    }
}

/// Whether condition `jo` holds when a script asks, and the units it found.
pub fn ask(p: &mut [Place], s: &Situation, jo: u32, found: &mut u32) -> bool {
    let met = condition(p, s, 0, jo);
    *found = met.unwrap_or(0);
    met.is_some()
}

/// A condition `jo` (kind in the high half, value in the low): whether it holds and the units it found.
fn condition(p: &mut [Place], s: &Situation, check_row: usize, jo: u32) -> Option<u32> {
    let (code, v) = (jo >> 16, jo & 0xFFFF);
    let me = s.me;
    let mask = |it: Vec<usize>| -> Option<u32> {
        if it.is_empty() { None } else { Some(it.iter().fold(0, |m, &i| m | bit(i))) }
    };
    let status_is = |i: usize, p: &[Place]| u32::from(p[i].unit.bad_status & STATUS) == v;
    match code {
        1 => (percent(&p[me].unit) <= v).then_some(bit(me)),
        2 => mask(friends(p).filter(|&i| percent(&p[i].unit) <= v).collect()),
        4 | 21 => {
            let k = check_row + 1;
            let mut c = p[me].counters[k];
            if c < COUNT_MOST {
                c += 1;
            }
            p[me].counters[k] = c;
            (i32::from(c) >= v as i32).then_some(bit(me))
        }
        5 => (s.enemies <= v as i32).then(|| friends(p).fold(0, |m, i| m | bit(i))),
        6 => (s.players <= v as i32).then(|| foes(p).fold(0, |m, i| m | bit(i))),
        7 => status_is(me, p).then_some(bit(me)),
        8 => mask(friends(p).filter(|&i| status_is(i, p)).collect()),
        9 => mask(foes(p).filter(|&i| status_is(i, p)).collect()),
        10 => {
            let them: Vec<usize> = foes(p).filter(|&i| status_is(i, p)).collect();
            (them.len() as i32 == s.players).then(|| them.iter().fold(0, |m, &i| m | bit(i)))
        }
        11 => mask(foes(p).filter(|&i| p[i].unit.flag & HERO == 0 && u32::from(p[i].unit.id) == v).collect()),
        12 => mask(friends(p).filter(|&i| i != me && u32::from(p[i].unit.id) == v).collect()),
        13 => mask(foes(p).filter(|&i| counter_is(&p[i], v, false)).collect()),
        14 => mask(friends(p).filter(|&i| counter_is(&p[i], v, false)).collect()),
        15 => (s.state & BACK_ATTACK != 0).then(|| foes(p).fold(0, |m, i| m | bit(i))),
        18 => (p[me].counters[CHARGE] >= 1).then_some(bit(me)),
        19 => (s.hero_level >= v as i32).then_some(0),
        20 => {
            let lv: Vec<i32> = (0..=LAST_ENEMY)
                .filter(|&i| p[i].flag & IN != 0 && p[i].flag & 6 == 0)
                .map(|i| i32::from(p[i].unit.level))
                .collect();
            let avg = if lv.is_empty() { 0 } else { lv.iter().sum::<i32>() / lv.len() as i32 };
            (avg >= v as i32).then_some(0)
        }
        22 => (s.turn >= v as i32).then_some(0),
        23 => (s.state & FIRST_STRIKE != 0).then(|| foes(p).fold(0, |m, i| m | bit(i))),
        24 => (u32::from(p[me].unit.mp) <= v).then_some(bit(me)),
        25 => mask(foes(p).filter(|&i| counter_is(&p[i], v, true)).collect()),
        26 => mask(friends(p).filter(|&i| counter_is(&p[i], v, true)).collect()),
        28 => {
            (battle_rules::can_use(&p[me].unit, v as usize) != battle_rules::Usable::Yes).then_some(bit(me))
        }
        27 => mask(
            foes(p)
                .filter(|&i| {
                    let a = battle_rules::plain_affinity(&p[i].unit, battle_rules::LIGHT, s.difficulty);
                    a & battle_rules::BLOCKS == 0
                })
                .collect(),
        ),
        _ => {
            s.miss(&format!("condition {code}"));
            None
        }
    }
}

/// Check row `n` of the AI: both conditions (the second only when the first holds); a passed counting condition
/// starts its count again. The units the conditions found (0: none named).
fn check(ai: &DevilAi, p: &mut [Place], s: &Situation, n: usize, found: &mut u32) -> bool {
    *found = 0;
    let (jo, _) = ai.checks[n];
    let mut one = |jo: u32, found: &mut u32| -> bool {
        if jo >> 16 == 0 {
            return true;
        }
        let old = std::mem::take(found);
        match condition(p, s, n, jo) {
            None => false,
            Some(m) => {
                *found = if old != 0 { m & old } else { m };
                true
            }
        }
    };
    let ok = one(jo[0], found) && one(jo[1], found);
    if ok && (jo[0] >> 16 == 4 || jo[1] >> 16 == 4) {
        p[s.me].counters[n + 1] = 0;
    }
    ok
}

/// The kind of targeting (0 one, 1 a side, 2 everyone), the area (1 own side, 2 the other, 3 both) and the rule of
/// command `command` with skill `skill`.
/// `turned`: a unit out of its mind aims at the other side than usual, itself left out of its attacks.
pub fn target_kind(p: &[Place], me: usize, command: i32, skill: i32, turned: bool) -> (u8, u8, u8) {
    if command == ATTACK {
        if turned {
            return (0, 1, 2);
        }
        let all = p[me].skills_owned.contains(&ATTACK_ALL);
        return (u8::from(all), 2, 0);
    }
    let Some(r) = usize::try_from(skill).ok().and_then(battle_rules::rule) else { return (0, 2, 0) };
    let kind = if matches!(r.target_kind, 1 | 2) { r.target_kind } else { 0 };
    let mut area = 0;
    if r.target_area & 1 != 0 {
        area = if turned { 2 } else { 1 };
    }
    if r.target_area & 2 != 0 {
        area |= 2;
    }
    (kind, area, r.target_rule & 0xF)
}

/// The places a unit at `me` may aim at.
pub fn valid_targets(p: &[Place], me: usize, kind: u8, area: u8, rule: u8) -> Vec<usize> {
    let own_enemy = me >= FIRST_ENEMY;
    (0..PLACES)
        .filter(|&i| i < p.len() && p[i].alive())
        .filter(|&i| {
            if kind == 2 || area == 3 {
                return true;
            }
            let same = (i >= FIRST_ENEMY) == own_enemy;
            (area == 1 && same) || (area == 2 && !same)
        })
        .filter(|&i| match rule {
            1 => i == me,
            2 => i != me,
            _ => true,
        })
        .collect()
}

/// Mark the target of an action by its rule (`code`, value `v`). Returns the targets, or none when the rule fails.
#[allow(clippy::too_many_arguments)]
pub fn aim(
    ai: &DevilAi,
    p: &[Place],
    s: &Situation,
    found: u32,
    c: &Choice,
    code: u32,
    v: u32,
    rng: &mut Rng,
) -> Option<u16> {
    if c.command > SKILL && c.command != 5 {
        return Some(0);
    }
    let (kind, area, rule) = target_kind(p, s.me, c.command, c.index, false);
    let calls = c.command == SKILL && SUMMONS.contains(&c.index);
    if rule & 0xC != 0 && !calls {
        s.miss(&format!("target rule {rule:#x} (summon places)"));
    }
    let valid = if calls {
        (0..PLACES).filter(|&i| s.open & 1 << i != 0).collect()
    } else {
        valid_targets(p, s.me, kind, area, rule)
    };
    let code = if calls { 8 } else { code };
    if ai.level != 0 {
        s.miss(&format!("insight level {}", ai.level));
    }
    let code = if code > 10 { 0 } else { code };
    let mut marked: Vec<usize> = Vec::new();
    if kind == 0 {
        if (4..=5).contains(&code) {
            s.miss(&format!("target rule {code} (light and dark)"));
        }
        marked = match code {
            1 => {
                let mut best: Option<usize> = None;
                let mut low = 10000;
                for &i in &valid {
                    if i32::from(p[i].unit.hp) < low {
                        (low, best) = (i32::from(p[i].unit.hp), Some(i));
                    }
                }
                best.into_iter().collect()
            }
            2 => valid.iter().copied().filter(|&i| u32::from(p[i].unit.bad_status & STATUS) == v).collect(),
            3 => valid
                .iter()
                .copied()
                .filter(|&i| p[i].unit.flag & HERO == 0 && u32::from(p[i].unit.id) == v)
                .collect(),
            6 => valid.iter().copied().filter(|&i| p[i].unit.flag & HERO != 0).collect(),
            7 => valid.iter().copied().filter(|&i| found & bit(i) != 0).collect(),
            8 => valid.clone(),
            9 | 10 => {
                let pool: Vec<usize> = valid
                    .iter()
                    .copied()
                    .filter(|&i| code == 10 || p[i].unit.bad_status & STATUS != FLY)
                    .collect();
                let low = pool.iter().map(|&i| p[i].unit.level).min();
                pool.into_iter().filter(|&i| Some(p[i].unit.level) == low).collect()
            }
            _ => Vec::new(),
        };
        // No target by the rule: every valid one (insight level 0).
        if marked.is_empty() || code == 0 {
            marked = valid;
        }
        if !marked.is_empty() {
            let i = rng.below(marked.len() as u32) as usize;
            marked = vec![marked[i]];
        }
    } else if kind <= 2 {
        // A side or everyone: all valid targets, without a draw.
        marked = valid;
    }
    Some(marked.iter().fold(0u16, |m, &i| m | 1 << i))
}

/// Turn table action `act` into a command.
pub fn command_of(act: u16) -> Choice {
    match act {
        ACT_ATTACK => Choice { command: ATTACK, ..pass() },
        ACT_LEAVE => Choice { command: LEAVE, ..pass() },
        ACT_PASS => pass(),
        ACT_NINE => Choice { command: NINE, ..pass() },
        a if a < ACT_ATTACK => Choice { command: SKILL, index: i32::from(a), ..pass() },
        a => {
            let index = match a & 0xF000 {
                0x9000 => 0xE2,
                0xA000 => 0xE3,
                0xB000 => 0xE5,
                0xC000 => 0xE6,
                0xD000 => 0xFC,
                0xF000 => 0xDE,
                _ => return Choice { command: NINE, ..pass() },
            };
            Choice { command: SKILL, index, select: 0, summon: a & 0xFFF }
        }
    }
}

/// Choose among the actions of row `tbl` by their shares; an action whose target can't be found is struck off and
/// the draw made again over the rest. None left: pass.
pub fn run_row(ai: &DevilAi, p: &[Place], s: &Situation, found: u32, tbl: usize, rng: &mut Rng) -> Choice {
    let Some(row) = ai.rows.get(tbl) else { return pass() };
    let mut used = [false; 5];
    loop {
        let cands: Vec<usize> = (0..5).filter(|&i| !used[i]).collect();
        let sum: u32 = cands.iter().map(|&i| u32::from(row[i].0)).sum();
        if cands.is_empty() || sum == 0 {
            return pass();
        }
        let r = rng.below(sum);
        let mut acc = 0;
        let Some(k) = cands.into_iter().find(|&i| {
            acc += u32::from(row[i].0);
            r < acc
        }) else {
            return pass();
        };
        let mut c = command_of(row[k].1);
        let target = row[k].2;
        match aim(ai, p, s, found, &c, target >> 16, target & 0xFFFF, rng) {
            Some(select) => {
                c.select = select;
                return c;
            }
            None => used[k] = true,
        }
    }
}

/// The table AI: the first of the three checks that holds gives the row (none: row 0).
pub fn run(ai: &DevilAi, p: &mut [Place], s: &Situation, rng: &mut Rng) -> Choice {
    let mut found = 0;
    let tbl = (0..3).find(|&n| check(ai, p, s, n, &mut found)).map_or(0, |n| usize::from(ai.checks[n].1));
    run_row(ai, p, s, found, tbl, rng)
}

/// The flee script most demons use: well below the hero's level, in a battle that can be left and hurt, a demon
/// leaves three times in ten; otherwise the table AI. Whether the battle can be left is `can_leave`.
pub fn flee_or_table(ai: &DevilAi, p: &mut [Place], s: &Situation, can_leave: bool, rng: &mut Rng) -> Choice {
    let me = &p[s.me].unit;
    if s.hero_level >= i32::from(me.level) + 15 && can_leave && percent(me) <= 60 {
        let r = rng.below(100) + 1;
        if r <= 30 {
            return Choice { command: LEAVE, ..pass() };
        }
    }
    run(ai, p, s, rng)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places() -> Vec<Place> {
        let mut p = vec![Place::default(); PLACES];
        for i in [0, 1, 3] {
            p[i] = Place {
                unit: Unit { flag: 1, hp: 50, max_hp: 50, ..Unit::default() },
                flag: IN,
                ..Place::default()
            };
        }
        p[0].unit.flag |= HERO;
        p[4] = Place {
            unit: Unit { flag: 0x23, id: 61, hp: 40, max_hp: 40, level: 2, ..Unit::default() },
            flag: IN | 2,
            ..Place::default()
        };
        p
    }

    fn ai(rows: [[(u16, u16, u32); 5]; 3], checks: [([u32; 2], u8); 3]) -> DevilAi {
        DevilAi { script: 0, level: 0, checks, rows, dead_script: 0, dead_event: 0 }
    }

    const NONE: (u16, u16, u32) = (0, 0, 0);
    const ALWAYS: ([u32; 2], u8) = ([0, 0], 0);

    /// A generator whose `below(n)` answers follow from a fixed seed; the test replays it to know the draws.
    fn draws(seed: u32, ns: &[u32]) -> Vec<u32> {
        let mut r = Rng::seeded(seed);
        ns.iter().map(|&n| r.below(n)).collect()
    }

    #[test]
    fn attack_only_table_draws_share_then_target() {
        let a = ai([[(100, ACT_ATTACK, 0), NONE, NONE, NONE, NONE], [NONE; 5], [NONE; 5]], [ALWAYS; 3]);
        let mut p = places();
        let s = Situation { me: 4, state: ENEMY_TURN, players: 3, enemies: 1, ..Situation::default() };
        let d = draws(5, &[100, 3]);
        let c = run(&a, &mut p, &s, &mut Rng::seeded(5));
        assert_eq!((c.command, c.select), (ATTACK, 1 << [0, 1, 3][d[1] as usize]));
    }

    #[test]
    fn nothing_drawable_passes_without_a_draw() {
        let a = ai([[(0, ACT_ATTACK, 0), NONE, NONE, NONE, NONE], [NONE; 5], [NONE; 5]], [ALWAYS; 3]);
        let mut p = places();
        let s = Situation { me: 4, ..Situation::default() };
        let mut rng = Rng::seeded(9);
        let before = rng;
        assert_eq!(run(&a, &mut p, &s, &mut rng), pass());
        assert_eq!(rng, before);
    }

    #[test]
    fn counting_check_alternates_rows() {
        // Check 0: counted twice -> row 1 (pass); otherwise row 0 (attack).
        let a = ai(
            [
                [(100, ACT_ATTACK, 0), NONE, NONE, NONE, NONE],
                [(100, ACT_PASS, 0), NONE, NONE, NONE, NONE],
                [NONE; 5],
            ],
            [([0x40002, 0], 1), ALWAYS, ALWAYS],
        );
        let mut p = places();
        let s = Situation { me: 4, ..Situation::default() };
        let mut rng = Rng::seeded(1);
        assert_eq!(run(&a, &mut p, &s, &mut rng).command, ATTACK);
        assert_eq!(run(&a, &mut p, &s, &mut rng).command, PASS);
        assert_eq!(p[4].counters[1], 0);
        assert_eq!(run(&a, &mut p, &s, &mut rng).command, ATTACK);
    }

    #[test]
    fn hurt_friend_lowest_life_still_draws() {
        // Row 0 when a friend is at 99 % or less: heal the one lowest in life (the draw over one target is made).
        let a = ai(
            [
                [(100, 0x24, 0x10000), NONE, NONE, NONE, NONE],
                [(100, ACT_ATTACK, 0), NONE, NONE, NONE, NONE],
                [NONE; 5],
            ],
            [([0x20063, 0], 0), ([0, 0], 1), ALWAYS],
        );
        let mut p = places();
        p[5] = p[4].clone();
        p[5].unit.hp = 20;
        let s = Situation { me: 4, ..Situation::default() };
        let mut rng = Rng::seeded(3);
        let mut check = rng;
        let c = run(&a, &mut p, &s, &mut rng);
        check.below(100);
        check.below(1);
        assert_eq!((c.command, c.index, c.select), (SKILL, 0x24, 1 << 5));
        assert_eq!(rng, check);
    }

    #[test]
    fn flee_script() {
        let a = ai([[(100, ACT_PASS, 0), NONE, NONE, NONE, NONE], [NONE; 5], [NONE; 5]], [ALWAYS; 3]);
        let mut p = places();
        p[4].unit.hp = 24;
        let s = Situation { me: 4, hero_level: 17, ..Situation::default() };
        // Find seeds whose first draw below 100 is 29 or less (leaves) and above (the table).
        let leaves = (0..500).find(|&k| draws(k, &[100])[0] <= 29).unwrap();
        let stays = (0..500).find(|&k| draws(k, &[100])[0] >= 30).unwrap();
        assert_eq!(flee_or_table(&a, &mut p, &s, true, &mut Rng::seeded(leaves)).command, LEAVE);
        assert_eq!(flee_or_table(&a, &mut p, &s, true, &mut Rng::seeded(stays)).command, PASS);
        // Not low enough below the hero: no draw.
        let s = Situation { hero_level: 16, ..s.clone() };
        let (mut rng, mut check) = (Rng::seeded(leaves), Rng::seeded(leaves));
        assert_eq!(flee_or_table(&a, &mut p, &s, true, &mut rng).command, PASS);
        check.below(100);
        assert_eq!(rng, check);
    }
}
