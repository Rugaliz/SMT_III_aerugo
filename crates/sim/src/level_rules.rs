//! The rules of level ups: the hero's points and what the worn magatama gives, how demons grow, the skills units learn
//! and those that turn into others, gifts, and demons that change into others.

use crate::battle_rewards::{exp_at, level_with};
use crate::global::{GlobalWork, Unit};
use crate::level_tables::{
    BENTS, CHANGE_FLAGS, GIFTS, GROWTH, MAGATAMA, RANKS, SKILL_FORMS, STRONGER, SUITS,
};
use crate::party::{self, UNITS};
use crate::party_tables::{DEMONS, LEARNED};
use crate::rng::Rng;

/// Unit flags: in use, in the battle, the hero, its skill has changed once, raised above the level it was made at.
pub const IN_USE: u32 = 1;
pub const SUMMONED: u32 = 2;
pub const HERO: u32 = 4;
pub const CHANGED_SKILL: u32 = 0x40;
pub const RAISED: u32 = 0x200;
const DEAD: u16 = 0x800;

/// The most a stat reaches, and the skills a unit holds.
pub const STAT_MOST: i32 = 40;
pub const SKILLS: usize = 8;
/// The stat with no use.
const UNUSED: usize = 1;
/// The stats the hero raises, by row.
pub const ROWS: [usize; 5] = [0, 2, 3, 4, 5];
/// Skill events: learned; into another demon; learned by a demon that has changed; signs of the change.
const LEARN: u8 = 1;
const CHANGE: u8 = 5;
const LEARN_CHANGED: u8 = 6;
const SIGNS: u8 = 7;
/// The last level skills are learned at.
const LAST_LEARNED: i32 = 99;

/// Pierce, which a magatama gives only in one edition of the story and once a flag is set.
const PIERCE: u16 = 0x165;
const PIERCE_EDITIONS: [i32; 2] = [0xE80, 0xE86];
const PIERCE_FLAG: i32 = 0x8C1;
/// A magatama's record: how many of its skills were given, and whether it is mastered.
const GIVEN: u8 = 0xF;
const MASTERED: u8 = 0x80;

/// The levels unit `u` has the experience for.
pub fn levels_due(u: &Unit) -> i32 {
    level_with(u, u.exp.into()) - i32::from(u.level)
}

/// Whether unit `u` is to be raised.
pub fn is_due(u: &Unit) -> bool {
    u.flag & IN_USE != 0 && u.bad_status & DEAD == 0 && levels_due(u) > 0
}

/// The level the demon was made at.
pub fn made_at(u: &Unit) -> i32 {
    DEMONS.get(usize::from(u.id)).map_or(0, |d| d.level.into())
}

/// Experience for item use: a fifth of what its level takes in all (or all but one), short of the next level by one.
/// Whether it takes any.
pub fn study(u: &mut Unit, all: bool) -> bool {
    let (level, next) = (i32::from(u.level), exp_at(u, i32::from(u.level) + 1));
    let whole = next - exp_at(u, level);
    if next - i64::from(u.exp) < 2 {
        return false;
    }
    let more = if all { whole - 1 } else { (whole as f32 * 0.2).ceil() as i64 };
    u.exp = (i64::from(u.exp) + more).min(next - 1) as u32;
    true
}

/// The level a demon changes at, and the level of the demon it becomes (none: it never does).
pub fn changes_at(u: &Unit) -> Option<(i32, i32)> {
    let e = events(u).iter().find(|e| e.1 == CHANGE)?;
    Some((e.0.into(), DEMONS.get(usize::from(e.2)).map_or(0, |d| d.level.into())))
}

/// The experience still missing for the next level.
pub fn missing(u: &Unit) -> i64 {
    (exp_at(u, i32::from(u.level) + 1) - i64::from(u.exp)).max(0)
}

fn magatama(g: &GlobalWork) -> Option<(usize, &'static crate::level_tables::Magatama)> {
    let h = usize::from(g.magatama_worn);
    MAGATAMA.get(h).filter(|_| h != 0).map(|m| (h, m))
}

/// What the worn magatama adds to each stat.
pub fn magatama_adds(g: &GlobalWork) -> [i32; 6] {
    magatama(g).map_or([0; 6], |(h, _)| adds_of(g, h))
}

/// What magatama `h` adds to each stat.
pub fn adds_of(g: &GlobalWork, h: usize) -> [i32; 6] {
    std::array::from_fn(|i| i32::from(MAGATAMA[h].adds[i]) + i32::from(g.magatama_raises[h][i]))
}

/// Whether magatama `h` is mastered.
pub fn mastered(g: &GlobalWork, h: usize) -> bool {
    g.magatama_given[h] & MASTERED != 0
}

/// How near the next skill of magatama `h` is: 2 at the hero's next level or before, 1 within four levels, else 0.
pub fn next_skill_near(g: &GlobalWork, h: usize) -> i32 {
    let Some(u) = g.party.first() else { return 0 };
    let given = usize::from(g.magatama_given[h] & GIVEN);
    let to_come = MAGATAMA[h].skills.iter().skip(given);
    let to_come: Vec<_> = to_come.filter(|&&(_, s)| s != 0 && edition(g, s) && !holds(u, s)).collect();
    let Some(&&(at, _)) = to_come.first() else { return 0 };
    // The first magatama's last skill is a secret until its time.
    if h == 1 && to_come.len() == 1 && !g.flag(PIERCE_FLAG) {
        return 0;
    }
    match i32::from(at) - i32::from(u.level) {
        ..=1 => 2,
        2..=4 => 1,
        _ => 0,
    }
}

/// Stat `i` of party unit `k` that points are counted on: the hero's own without the magatama's share.
pub fn base(g: &GlobalWork, k: usize, i: usize) -> i32 {
    let u = &g.party[k];
    if u.flag & HERO != 0 { i32::from(u.stats[i]) - magatama_adds(g)[i] } else { party::stat(u, i) }
}

/// Whether no stat of unit `k` can grow, with `more` points on them.
pub fn full(g: &GlobalWork, k: usize, more: &[i32; 6]) -> bool {
    ROWS.iter().all(|&i| base(g, k, i) + more[i] >= STAT_MOST)
}

/// Set the unit's most life and magic as with `more` on its stats, and fill them up with `heal`.
pub fn set_most(u: &mut Unit, more: &[i32; 6], heal: bool) {
    let mut with = u.clone();
    for (s, m) in with.stats.iter_mut().zip(more) {
        *s = (i32::from(*s) + m) as i8;
    }
    (u.max_hp, u.max_mp) = party::max_hp_mp(&with);
    if heal {
        (u.hp, u.mp) = (u.max_hp, u.max_mp);
    }
    (u.hp, u.mp) = (u.hp.min(u.max_hp), u.mp.min(u.max_mp));
}

/// The stat that grows next: each round gives every stat its share, dealt like cards. None when none can grow.
pub fn deal(u: &mut Unit, shares: &[i8; 6], rng: &mut Rng) -> Option<usize> {
    let rounds = |i: usize| i32::from(u.level_stats[i]) / i32::from(shares[i]);
    let can: Vec<usize> =
        (0..6).filter(|&i| i != UNUSED && shares[i] != 0 && party::stat(u, i) != STAT_MOST).collect();
    let least = can.iter().map(|&i| rounds(i)).min()?;
    let left = |i: usize| i32::from(shares[i]) - i32::from(u.level_stats[i]) % i32::from(shares[i]);
    let can: Vec<(usize, i32)> =
        can.into_iter().filter(|&i| rounds(i) == least).map(|i| (i, left(i))).collect();
    let mut v = rng.below(can.iter().map(|c| c.1 as u32).sum()) as i32;
    let i = can
        .iter()
        .find(|c| {
            v -= c.1;
            v < 0
        })?
        .0;
    u.level_stats[i] += 1;
    Some(i)
}

pub(crate) fn shares(u: &Unit) -> [i8; 6] {
    GROWTH.get(usize::from(u.id)).copied().unwrap_or_default()
}

/// The points a demon gains with `n` levels (its record of them does not move).
pub fn demon_points(u: &Unit, n: i32, rng: &mut Rng) -> [i32; 6] {
    let (mut c, mut more) = (u.clone(), [0; 6]);
    for _ in 0..n {
        if let Some(i) = deal(&mut c, &shares(u), rng).filter(|&i| party::stat(&c, i) + more[i] < STAT_MOST) {
            more[i] += 1;
        }
    }
    more
}

fn holds(u: &Unit, skill: u16) -> bool {
    u.skills.iter().any(|&s| s == i32::from(skill))
}

/// Give a unit a skill unless it holds it or eight others.
pub fn learn(u: &mut Unit, skill: u16) {
    if !holds(u, skill) && u.skills.len() < SKILLS {
        u.skills.push(skill.into());
    }
    let left: Vec<(u16, u8)> =
        u.inherited.iter().copied().zip(u.inherited_kinds).filter(|&(s, _)| s != 0 && s != skill).collect();
    for i in 0..u.inherited.len() {
        (u.inherited[i], u.inherited_kinds[i]) = left.get(i).copied().unwrap_or_default();
    }
}

fn events(u: &Unit) -> &'static [(u8, u8, u16)] {
    LEARNED.get(usize::from(u.id)).map_or(&[], |e| e.as_slice())
}

fn teaches(u: &Unit, kind: u8) -> bool {
    kind == if u.before == 0 { LEARN } else { LEARN_CHANGED }
}

/// The skills a demon learns on the levels from after `from` to its own, in order.
pub fn learned(u: &Unit, from: i32) -> Vec<u16> {
    let to = i32::from(u.level).min(LAST_LEARNED);
    (from + 1..=to)
        .flat_map(|l| events(u).iter().filter(move |e| i32::from(e.0) == l))
        .filter(|e| teaches(u, e.1))
        .map(|e| e.2)
        .collect()
}

/// The skills still to come for unit `k`, as if it were `back` levels lower.
pub fn to_come(g: &GlobalWork, k: usize, back: i32) -> Vec<u16> {
    let u = &g.party[k];
    if u.flag & HERO != 0 {
        let Some((h, m)) = magatama(g) else { return Vec::new() };
        let given = usize::from(g.magatama_given[h] & GIVEN);
        return m.skills.iter().skip(given).map(|s| s.1).filter(|&s| s != 0 && !holds(u, s)).collect();
    }
    events(u)
        .iter()
        .filter(|e| teaches(u, e.1) && i32::from(e.0) > i32::from(u.level) - back && !holds(u, e.2))
        .map(|e| e.2)
        .collect()
}

/// Whether the first skill to come is kept a secret.
pub fn secret(g: &GlobalWork, skill: u16) -> bool {
    skill == PIERCE && !g.flag(PIERCE_FLAG)
}

fn edition(g: &GlobalWork, skill: u16) -> bool {
    skill != PIERCE || PIERCE_EDITIONS.iter().any(|&f| g.flag(f))
}

/// The skill the worn magatama gives the hero next.
pub fn magatama_skill(g: &GlobalWork) -> Option<u16> {
    let ((h, m), u) = (magatama(g)?, &g.party[0]);
    let given = usize::from(g.magatama_given[h] & GIVEN);
    let next = m
        .skills
        .iter()
        .skip(given)
        .find(|&&(l, s)| s != 0 && l != 0 && u16::from(l) <= u.level && !holds(u, s) && edition(g, s))?;
    Some(next.1).filter(|&s| !secret(g, s))
}

/// Record a skill as given by the worn magatama; the hero gets it too with `kept`.
pub fn take_magatama_skill(g: &mut GlobalWork, skill: u16, kept: bool) {
    let h = usize::from(g.magatama_worn);
    if kept {
        g.party[0].skills.push(skill.into());
    }
    let n = usize::from(g.magatama_given[h] & GIVEN);
    if let Some(s) = g.magatama_skills.get_mut(h).and_then(|m| m.get_mut(n)) {
        *s = skill;
    }
    g.magatama_given[h] += 1;
}

fn magatama_skill_count(g: &GlobalWork, m: &crate::level_tables::Magatama) -> u8 {
    m.skills.iter().filter(|s| s.1 != 0 && edition(g, s.1)).count() as u8
}

/// Whether the worn magatama has given all its skills and is not mastered yet.
pub fn to_be_mastered(g: &GlobalWork) -> bool {
    magatama(g).is_some_and(|(h, m)| {
        g.magatama_given[h] & MASTERED == 0 && magatama_skill_count(g, m) <= g.magatama_given[h] & GIVEN
    })
}

pub fn master(g: &mut GlobalWork) {
    let h = usize::from(g.magatama_worn);
    g.magatama_given[h] |= MASTERED;
}

/// The worn magatama's whim, if it has one.
pub fn whim(g: &GlobalWork, rng: &mut Rng) -> Option<usize> {
    let (h, m) = magatama(g)?;
    let given = g.magatama_given[h];
    if given & MASTERED != 0 || given & GIVEN >= magatama_skill_count(g, m) || rng.below(3) == 2 {
        return None;
    }
    let r = rng.below(255);
    m.whims.iter().position(|&w| r < w.into())
}

/// The hero's stat a magatama's whim raises.
pub fn whim_stat(g: &GlobalWork, rng: &mut Rng) -> Option<usize> {
    let (_, m) = magatama(g)?;
    let i = deal(&mut g.party[0].clone(), &m.grows, rng)?;
    (base(g, 0, i) < STAT_MOST).then_some(i)
}

/// The hero's race number by the magatama mastered.
pub fn hero_race(g: &GlobalWork) -> i32 {
    let mastered = |k: u8| {
        (1..MAGATAMA.len())
            .filter(|&h| g.magatama_given[h] & MASTERED != 0 && MAGATAMA[h].kind & 7 == k)
            .count()
    };
    let (law, neutral, chaos) = (mastered(1), mastered(0), mastered(4));
    let all = (1..MAGATAMA.len()).filter(|&h| g.magatama_given[h] & MASTERED != 0).count() as i32;
    let n = match all {
        0..6 => all / 2,
        25 => 5,
        _ => 3 + i32::from(all > 11),
    };
    if n == 0 {
        return 0;
    }
    let way = if law == chaos || law.max(chaos) < neutral {
        2
    } else if chaos > law {
        3
    } else {
        1
    };
    (n - 1) * 3 + way
}

/// What a skill turns into: a stronger one of its own, another of the next rank, or nothing after all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Stronger { slot: usize, new: u16 },
    Another { slot: usize, new: u16 },
    Fails,
}

fn rank(skill: u16) -> i32 {
    RANKS.iter().find(|r| r.0 == skill).map_or(1, |r| r.1.into())
}

/// How well a demon takes to a skill (0: not at all).
fn suits(u: &Unit, skill: u16) -> u8 {
    let (attr, forms) = SKILL_FORMS.get(usize::from(skill)).copied().unwrap_or((0, 0));
    let Some(&(_, bent, own, _)) = BENTS.get(usize::from(u.id)) else { return 0 };
    if forms == 0 || own & (forms & forms.wrapping_neg()) == 0 {
        return 0;
    }
    let row = SUITS.iter().find(|r| r[0] == bent).unwrap_or(&SUITS[SUITS.len() - 1]);
    let column = (1..row.len()).find(|&c| SUITS[0][c] == i16::from(attr)).unwrap_or(row.len() - 1);
    (i32::from(u.level) + 1 + i32::from(row[column]) / rank(skill) - made_at(u)).min(99) as u8
}

/// A skill of unit `k` turns into another, if one does.
pub fn turn(g: &mut GlobalWork, k: usize, back: i32, rng: &mut Rng) -> Option<Turn> {
    let u = g.party[k].clone();
    let can: Vec<(usize, u16, u16)> = u
        .skills
        .iter()
        .enumerate()
        .filter_map(|(i, &s)| STRONGER.iter().find(|x| i32::from(x.0) == s).map(|x| (i, x.0, x.1)))
        .collect();
    if can.is_empty() {
        return None;
    }
    let (slot, old, new) = can[rng.below(can.len() as u32) as usize];
    if to_come(g, k, back).contains(&new) {
        return None;
    }
    let mut stronger = rng.below(254) < if u.flag & HERO != 0 { 112 } else { 128 };
    if stronger {
        stronger = !holds(&u, new);
        if u.flag & CHANGED_SKILL != 0 {
            return None;
        }
        let all = IN_USE | SUMMONED | HERO | CHANGED_SKILL;
        stronger &= !g.party.iter().any(|p| p.flag & all == all & !HERO);
    }
    if stronger {
        g.party[k].flag |= CHANGED_SKILL;
        return Some(Turn::Stronger { slot, new });
    }
    for _ in 0..64 {
        let s = RANKS[rng.below(RANKS.len() as u32) as usize].0;
        if !holds(&u, s) && suits(&u, s) != 0 && s != old && rank(s) == rank(old) + 1 {
            return Some(Turn::Another { slot, new: s });
        }
    }
    Some(Turn::Fails)
}

/// The item a demon gives.
pub fn gift(g: &GlobalWork, rng: &mut Rng) -> u8 {
    for _ in 0..16 {
        let r = rng.below(GIFTS[GIFTS.len() - 1].1.into());
        let fits = |&&(item, share, level, most): &&(u8, u8, u8, u8)| {
            r < share.into() && u16::from(level) <= g.party[0].level && g.items[usize::from(item)] <= most
        };
        if let Some(x) = GIFTS.iter().find(fits) {
            return x.0;
        }
    }
    GIFTS[0].0
}

/// A demon on the verge of changing: into this unit, or only the signs of it.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Into(Box<Unit>),
    Signs,
}

/// Whether unit `k` may change, having been at level `from`.
pub fn change(g: &GlobalWork, k: usize, from: i32, rng: &mut Rng) -> Option<Change> {
    let u = &g.party[k];
    let (level, hero) = (i32::from(u.level), i32::from(g.party[0].level));
    let due = |e: &&(u8, u8, u16)| e.1 == CHANGE && i32::from(e.0) > from && i32::from(e.0) <= level;
    let missed = |e: &&(u8, u8, u16)| e.1 == CHANGE && i32::from(e.0) < level;
    if let Some(e) = events(u).iter().find(due).or_else(|| events(u).iter().find(missed)) {
        let mut new = party::demon_unit(g, e.2);
        let made = i32::from(new.level);
        if made < level {
            new.level = u.level;
            new.exp = exp_at(&new, level) as u32;
            for _ in made..level {
                let shares = shares(&new);
                if let Some(i) = deal(&mut new, &shares, rng).filter(|&i| party::stat(&new, i) < STAT_MOST) {
                    new.stats[i] += 1;
                }
            }
            new.flag |= RAISED;
        }
        let held = g.party.iter().take(UNITS).any(|p| p.flag & IN_USE != 0 && p.id == e.2);
        let ready = CHANGE_FLAGS.iter().all(|&(id, flag)| id != e.2 || g.flag(flag));
        let reach = i32::from(new.level) - hero - 4 <= 0;
        if !held && ready && reach {
            return Some(Change::Into(Box::new(new)));
        }
    }
    // The signs, while the demon it will become is not far above the hero.
    let next = events(u).iter().find(|e| e.1 == CHANGE)?;
    let near = DEMONS.get(usize::from(next.2)).is_some_and(|d| i32::from(d.level) <= hero + 6);
    let signs = events(u).iter().any(|e| e.1 == SIGNS && i32::from(e.0) <= level);
    (signs && near).then_some(Change::Signs)
}

/// The demon `old` as it goes on as `new`: with the skills of its own that suit it.
pub fn changed(old: &Unit, new: &Unit) -> Unit {
    let mut u = new.clone();
    u.flag = old.flag & !RAISED | new.flag & RAISED;
    u.unique = old.unique;
    u.before = if old.before != 0 { old.before } else { old.id };
    u.before_exp = old.exp;
    u.exp = new.exp.wrapping_add(old.exp);
    u.skills = old.skills.iter().copied().filter(|&s| suits(&u, s as u16) != 0).collect();
    set_most(&mut u, &[0; 6], true);
    u
}

#[cfg(test)]
mod tests {
    use super::*;

    fn party(units: Vec<Unit>) -> GlobalWork {
        let mut party = units;
        party.resize(UNITS, Unit::default());
        GlobalWork { party, ..GlobalWork::default() }
    }

    fn hero(level: u16) -> Unit {
        Unit { flag: 7, level, hp: 10, stats: [5; 6], ..Unit::default() }
    }

    #[test]
    fn points_are_dealt_by_shares() {
        let id = GROWTH.iter().position(|g| g.iter().filter(|&&s| s > 0).count() >= 4).unwrap();
        let s = GROWTH[id];
        let u = Unit { flag: 3, id: id as u16, level: 5, stats: [3; 6], ..Unit::default() };
        let round: i32 = (0..6).filter(|&i| i != UNUSED).map(|i| i32::from(s[i])).sum();
        let more = demon_points(&u, round, &mut Rng::seeded(7));
        // A whole round gives each stat its share exactly.
        for i in 0..6 {
            assert_eq!(more[i], if i == UNUSED { 0 } else { s[i].into() }, "stat {i}");
        }
        assert_eq!(u.level_stats, [0; 6]);
    }

    #[test]
    fn a_full_unit_grows_no_more_and_draws_nothing() {
        let u = Unit { flag: 3, id: 61, level: 5, stats: [40; 6], ..Unit::default() };
        let mut rng = Rng::seeded(3);
        assert_eq!(demon_points(&u, 4, &mut rng), [0; 6]);
        assert_eq!(rng, Rng::seeded(3));
    }

    #[test]
    fn a_pixie_learns_by_level() {
        let u = Unit { flag: 3, id: 61, level: 6, ..Unit::default() };
        assert_eq!(learned(&u, 2), [387, 54, 46, 184]);
        assert_eq!(learned(&u, 6), [0u16; 0]);
        // One that has changed learns other skills.
        assert_eq!(learned(&Unit { before: 5, ..u }, 2), [0u16; 0]);
    }

    #[test]
    fn the_magatama_gives_its_skills_in_order_and_is_mastered() {
        let mut g = party(vec![hero(5)]);
        g.magatama_worn = 1;
        let mut got = Vec::new();
        while let Some(s) = magatama_skill(&g) {
            take_magatama_skill(&mut g, s, true);
            got.push(s);
        }
        assert_eq!(got, [96, 71]);
        assert!(!to_be_mastered(&g));
        g.party[0].level = 30;
        while let Some(s) = magatama_skill(&g) {
            take_magatama_skill(&mut g, s, true);
        }
        // The last one, Pierce, belongs to another edition.
        assert!(to_be_mastered(&g));
        assert_eq!(g.magatama_skills[1][..6], [96, 71, 290, 98, 305, 0]);
        master(&mut g);
        assert!(!to_be_mastered(&g) && magatama_skill(&g).is_none());
        assert_eq!(whim(&g, &mut Rng::seeded(1)), None);
    }

    #[test]
    fn races_follow_the_mastered_magatama() {
        let mut g = party(vec![hero(5)]);
        assert_eq!(hero_race(&g), 0);
        let of = |k: u8| (1..MAGATAMA.len()).filter(move |&h| MAGATAMA[h].kind & 7 == k);
        for h in of(4).take(2) {
            g.magatama_given[h] = MASTERED;
        }
        assert_eq!(hero_race(&g), 3);
    }

    #[test]
    fn a_skill_grows_stronger_once() {
        let (old, new) = STRONGER[0];
        let mut done = 0;
        for seed in 1..200 {
            let mut g = party(vec![hero(20), Unit { flag: 3, id: 61, level: 9, ..Unit::default() }]);
            g.party[1].skills = vec![i32::from(old)];
            if let Some(Turn::Stronger { slot, new: n }) = turn(&mut g, 1, 1, &mut Rng::seeded(seed)) {
                assert_eq!((slot, n), (0, new));
                assert!(g.party[1].flag & CHANGED_SKILL != 0);
                done += 1;
                // Its flag then keeps every later roll of that kind from doing anything.
                let again = turn(&mut g, 1, 1, &mut Rng::seeded(seed));
                assert_eq!(again, None);
            }
        }
        assert!(done > 50, "{done}");
    }

    #[test]
    fn a_pixie_shows_signs_then_changes() {
        let pixie = Unit { flag: 3, id: 61, level: 4, exp: 9, skills: vec![36, 13], ..Unit::default() };
        let g = party(vec![hero(30), pixie]);
        assert_eq!(change(&g, 1, 3, &mut Rng::seeded(1)), Some(Change::Signs));
        let mut g = g;
        g.party[1].level = 6;
        let Some(Change::Into(new)) = change(&g, 1, 5, &mut Rng::seeded(1)) else { panic!("no change") };
        assert_eq!(new.id, 59);
        let u = changed(&g.party[1], &new);
        assert_eq!((u.id, u.before, u.before_exp, u.flag & 3), (59, 61, 9, 3));
        assert!(u.hp == u.max_hp && u.hp > 0 && u.skills.iter().all(|s| [36, 13].contains(s)));
        // Not while the hero is far below.
        g.party[0].level = 1;
        assert_ne!(change(&g, 1, 5, &mut Rng::seeded(1)), Some(Change::Into(new)));
    }
}
