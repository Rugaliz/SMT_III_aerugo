//! What demons become when they are fused: the demon, its stats and the skills it inherits.

use crate::battle_rewards::{exp_at, level_with};
use crate::fusion_tables::*;
use crate::global::{GlobalWork, Unit};
use crate::level_rules;
use crate::level_up::CURSE;
use crate::party;
use crate::rng::Rng;

const IN_USE: u32 = 1;
const FIRST_UNIQUE: u32 = 0x1000;
/// Races: elements, souls, and the fiends, which count as another when fused.
const ELEMENT: u8 = 7;
const SOUL: u8 = 8;
const FIEND: u8 = 0x26;
const FIEND_AS: u8 = 0x13;
/// A demon's flags: only from an element's change, and never by sacrifice.
const ONLY_KEPT: u32 = 2;
const NOT_BY_SACRIFICE: u32 = 0x20;
/// The one demon nobody fuses, and one only the cursed get.
const NOT_FUSED: u16 = 0xC0;
const ONLY_CURSED: u16 = 0xCD;
/// A demon that isn't made from itself.
const NOT_FROM_ITSELF: u16 = 0xC1;
/// The item fiends take.
pub const FIEND_ITEM: usize = 0x8D;
/// Accidents: the races never met, how many draws, and the levels around the hero's.
const NO_ACCIDENT: u8 = 0x21;
const ACCIDENT_DRAWS: usize = 16;
const ACCIDENT_DEMONS: u32 = 0xA8;
const ACCIDENT_ABOVE: i32 = 3;
const ACCIDENT_BELOW: i32 = 15;
const SKILLS_MOST: usize = 8;
const INHERITED_MOST: usize = 24;
const STAT_MOST: i32 = 40;

/// How a demon came about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Way {
    #[default]
    Nothing,
    Usual,
    /// A soul strengthened the other.
    Soul,
    /// Two elements, or two of one race.
    Elements,
    SameRace,
    /// An element raised or lowered the other.
    Raised,
    Lowered,
    Pair,
    /// A sacrifice added to the usual, or gave another demon.
    Sacrifice,
    SacrificeOwn,
    Accident,
    Fiend,
}

/// A demon fused: it, how it came about, the skills it got from the others, and all it could have got.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fused {
    pub demon: Unit,
    pub way: Way,
    pub inherited: Vec<u16>,
    pub choice: Vec<u16>,
}

pub fn race(id: u16) -> u8 {
    DEMONS.get(usize::from(id)).map_or(0, |d| d.0)
}

fn level_of(id: u16) -> i32 {
    party::level_of(id)
}

fn flags(id: u16) -> u32 {
    DEMONS.get(usize::from(id)).map_or(0, |d| d.1)
}

/// Whether a demon still waits for its event.
pub fn held_back(g: &GlobalWork, id: u16) -> bool {
    HELD_BACK.iter().any(|h| h.0 == id && !g.flag(h.1))
}

/// Whether a demon only comes from demons of its own.
fn special(id: u16) -> bool {
    PAIRS.iter().any(|p| p.2 == id)
        || SACRIFICES.iter().any(|p| p.3 == id)
        || RESULT_SACRIFICES.iter().any(|p| p.2 == id)
        || RACE_SACRIFICES.iter().any(|p| p.3 == id)
}

fn ordinary(g: &GlobalWork, id: u16) -> bool {
    !special(id) && !held_back(g, id) && flags(id) & ONLY_KEPT == 0
}

/// The demons of a race, from the highest level down.
fn of_race(r: u8) -> Vec<u16> {
    let mut list: Vec<u16> = (0..DEMONS.len() as u16).filter(|&i| race(i) == r).collect();
    list.sort_by_key(|&i| -level_of(i));
    list
}

/// What two races give.
fn races(a: u16, b: u16, cursed: bool) -> u8 {
    let [a, b] = [a, b].map(|i| if race(i) == FIEND { FIEND_AS } else { race(i) });
    let table = if cursed { &CURSED_RACES } else { &RACES };
    let at = |v: u8| usize::from(v).wrapping_sub(1);
    table.get(at(a.min(b))).and_then(|r| r.get(at(a.max(b)))).copied().unwrap_or(0)
}

/// The demon of race `r` for level `level`: the lowest that reaches it, else the highest there is.
fn target(g: &GlobalWork, r: u8, level: i32) -> u16 {
    if r == 0 {
        return 0;
    }
    let list: Vec<u16> = of_race(r).into_iter().filter(|&i| ordinary(g, i)).collect();
    match list.iter().position(|&i| level_of(i) < level) {
        Some(0) => list[0],
        Some(n) => list[n - 1],
        None => list.last().copied().unwrap_or(0),
    }
}

fn usual(g: &GlobalWork, a: u16, b: u16, cursed: bool) -> u16 {
    let level = ((level_of(a) + 1 + level_of(b)) >> 1) + 1;
    let id = target(g, races(a, b, cursed), level);
    if id == ONLY_CURSED && !cursed { 0 } else { id }
}

/// The next demon of the same race, up or down.
fn moved(g: &GlobalWork, id: u16, up: bool) -> u16 {
    let list = of_race(race(id));
    let Some(at) = list.iter().position(|&i| i == id) else { return 0 };
    let mut rest: Box<dyn Iterator<Item = &u16>> =
        if up { Box::new(list[..at].iter().rev()) } else { Box::new(list[at + 1..].iter()) };
    rest.find(|&&i| ordinary(g, i)).copied().unwrap_or(0)
}

/// What two demons give, and how.
fn two(g: &GlobalWork, a: u16, b: u16, cursed: bool) -> (u16, Way) {
    let is = |p: &(u16, u16, u16)| (p.0, p.1) == (a, b) || (p.0, p.1) == (b, a);
    if let Some(p) = PAIRS.iter().find(|p| is(p) && !held_back(g, p.2)) {
        return (p.2, Way::Pair);
    }
    let (ra, rb) = (race(a), race(b));
    if (ra == ELEMENT || rb == ELEMENT) && ra != FIEND && rb != FIEND {
        if ra == rb {
            return (ELEMENTS.iter().find(|p| is(p)).map_or(0, |p| p.2), Way::Elements);
        }
        let (element, other) = if ra == ELEMENT { (a, b) } else { (b, a) };
        let rank = RANKS.iter().find(|r| r.0 == element);
        let does = rank.and_then(|r| r.1.get(usize::from(race(other)).wrapping_sub(1))).copied().unwrap_or(0);
        let does = match (cursed, does) {
            (true, 1) => 2,
            (true, 2) => 1,
            _ => does,
        };
        return match does {
            1 => (moved(g, other, true), Way::Raised),
            2 => (moved(g, other, false), Way::Lowered),
            _ => (0, Way::Raised),
        };
    }
    if (ra == SOUL) != (rb == SOUL) {
        return (if ra == SOUL { b } else { a }, Way::Soul);
    }
    if ra == rb {
        return (races(a, b, cursed).into(), Way::SameRace);
    }
    (usual(g, a, b, cursed), Way::Usual)
}

/// The demon three give when they have one of their own.
fn three(g: &GlobalWork, a: u16, b: u16, sacrifice: u16, cursed: bool) -> Option<u16> {
    let both = [(a, b), (b, a)];
    let free = |id: &u16| !held_back(g, *id);
    let by_three = both.iter().find_map(|&(a, b)| {
        SACRIFICES.iter().filter(|p| (p.0, p.1, p.2) == (a, b, sacrifice)).map(|p| p.3).find(free)
    });
    let result = usual(g, a, b, cursed);
    let by_result =
        || RESULT_SACRIFICES.iter().filter(|p| (p.0, p.1) == (result, sacrifice)).map(|p| p.2).find(free);
    let by_race = || {
        both.iter().find_map(|&(a, b)| {
            RACE_SACRIFICES
                .iter()
                .filter(|p| (p.0, p.1, p.2) == (a, race(b), race(sacrifice)))
                .map(|p| p.3)
                .find(|id| {
                    free(id) && (*id != NOT_FROM_ITSELF || a != NOT_FROM_ITSELF && b != NOT_FROM_ITSELF)
                })
        })
    };
    by_three.or_else(by_result).or_else(by_race)
}

/// The fiend that comes instead of demon `id`, by the moon, with the item it takes.
fn fiend(g: &GlobalWork, id: u16) -> Option<u16> {
    let age = g.moon.age;
    let phase = FIEND_PHASES.iter().rposition(|p| (p[0]..=p[1]).contains(&age))?;
    let r = FIEND_RACES.iter().position(|&r| r == race(id))?;
    let fiend = FIENDS[r][phase];
    (g.items[FIEND_ITEM] >= 1 && fiend != 0 && !held_back(g, fiend)).then_some(fiend)
}

/// The demon two give, with a sacrifice or not; no accidents.
pub fn result(g: &GlobalWork, a: &Unit, b: &Unit, sacrifice: Option<&Unit>) -> (u16, Way) {
    let ids = [a.id, b.id, sacrifice.map_or(0, |s| s.id)];
    if ids.contains(&NOT_FUSED) || ids[0] == ids[1] || ids[2] != 0 && ids[..2].contains(&ids[2]) {
        return (0, Way::Nothing);
    }
    let cursed = g.party.first().is_some_and(|h| h.bad_status & CURSE != 0);
    let (id, way) = match sacrifice {
        None => two(g, a.id, b.id, cursed),
        Some(s) => match three(g, a.id, b.id, s.id, cursed) {
            Some(id) => (id, Way::SacrificeOwn),
            None => match two(g, a.id, b.id, cursed) {
                (_, Way::Soul) => (0, Way::Nothing),
                (id, _) if race(id) == 0 || flags(id) & NOT_BY_SACRIFICE != 0 => (0, Way::Nothing),
                (id, _) => (id, Way::Sacrifice),
            },
        },
    };
    let (id, way) = match way {
        Way::Usual | Way::Sacrifice => match fiend(g, id) {
            Some(_) if race(a.id) == FIEND || race(b.id) == FIEND => (0, Way::Nothing),
            Some(f) => (f, Way::Fiend),
            None => (id, way),
        },
        _ => (id, way),
    };
    if id == 0 { (0, Way::Nothing) } else { (id, way) }
}

/// Whether something goes wrong this time: seldom, more often under a new or a full moon.
fn accident(g: &GlobalWork, way: Way, rng: &mut Rng) -> bool {
    if !matches!(
        way,
        Way::Usual | Way::Elements | Way::SameRace | Way::Raised | Way::Lowered | Way::Sacrifice
    ) {
        return false;
    }
    let r = rng.next_u32();
    if g.moon.age & !8 == 0 { r & 0xF == 0 } else { r & 0xFF == 0 }
}

/// What comes instead of `id` when it goes wrong.
fn mishap(g: &GlobalWork, id: u16, rng: &mut Rng) -> u16 {
    let there = |i: u16| g.party.iter().any(|u| u.flag & IN_USE != 0 && u.id == i);
    let hero = g.party.first().map_or(1, |h| i32::from(h.level));
    for _ in 0..ACCIDENT_DRAWS {
        let i = (rng.next_u32() as u16 as u32 % ACCIDENT_DEMONS) as u16 + 1;
        let near = (hero - ACCIDENT_BELOW..=hero + ACCIDENT_ABOVE).contains(&level_of(i));
        let fits = race(i) != NO_ACCIDENT && !held_back(g, i) && near;
        if fits && !there(i) && flags(i) & ONLY_KEPT == 0 && i != id {
            return i;
        }
    }
    ACCIDENTS.iter().rev().copied().find(|&i| !there(i) && i != id).unwrap_or(ACCIDENTS[0])
}

/// How readily `u` inherits a skill (0: never).
pub fn readiness(u: &Unit, skill: u16) -> u32 {
    let (Some(&(_, _, kind, forms)), Some(&(attribute, form, weight))) =
        (DEMONS.get(usize::from(u.id)), SKILLS.get(usize::from(skill)))
    else {
        return 0;
    };
    if form == 0 || forms & (form & form.wrapping_neg()) == 0 {
        return 0;
    }
    let column =
        SCORES[0].iter().skip(1).position(|&s| s == attribute.into()).map_or(SCORES[0].len() - 1, |c| c + 1);
    let row = SCORES.iter().skip(1).position(|r| r[0] == kind).map_or(SCORES.len() - 1, |r| r + 1);
    let score = i32::from(SCORES[row][column] as u8);
    let v = i32::from(u.level) + 1 + (score / i32::from(weight) - level_of(u.id));
    u32::from(v.min(99) as u8)
}

/// The skills of `from` that `to` could inherit join `list`.
fn could_inherit(to: &Unit, from: &Unit, list: &mut Vec<u16>) {
    for &s in from.skills.iter().filter(|&&s| s != 0) {
        let skill = s as u16;
        if !to.skills.contains(&s) && readiness(to, skill) != 0 && !list.contains(&skill) {
            if list.len() >= INHERITED_MOST {
                return;
            }
            list.push(skill);
        }
    }
}

/// How many skills are inherited from demons with so many skills together.
fn inherited_count(skills: usize) -> usize {
    ((skills as f32 + 2.7) / 3.7) as usize
}

/// Draw `count` of the skills in `choice` for `u`, by how readily it inherits them.
pub fn inherit(u: &mut Unit, choice: &[u16], count: usize, rng: &mut Rng) -> Vec<u16> {
    let mut left = choice.to_vec();
    let mut got = Vec::new();
    for _ in 0..count {
        let all: u32 = left.iter().map(|&s| readiness(u, s)).sum();
        if all == 0 {
            break;
        }
        let r = rng.next_u32() % all;
        let mut sum = 0;
        let Some(at) = left.iter().position(|&s| {
            sum += readiness(u, s);
            r < sum
        }) else {
            break;
        };
        let skill = left.remove(at);
        u.skills.push(skill.into());
        got.push(skill);
    }
    fill(u);
    got
}

/// Life and magic as the stats and skills give, and full.
pub fn fill(u: &mut Unit) {
    (u.max_hp, u.max_mp) = party::max_hp_mp(u);
    (u.hp, u.mp) = (u.max_hp, u.max_mp);
}

/// A soul raises two of a demon's stats.
fn strengthen(u: &mut Unit, soul: u16) {
    let Some(&(_, stats, percent)) = SOULS.iter().find(|s| s.0 == soul) else { return };
    for i in stats.into_iter().filter(|i| (1..=6).contains(i)).map(|i| usize::from(i) - 1) {
        let own = i32::from(u.stats[i]);
        let more = percent * own / 100 - own;
        let more = if more == 0 { 1 } else { more } + i32::from(u.spirit_stats[i]);
        let more = if more + own > own * 2 { own } else { more };
        u.spirit_stats[i] = if more + own <= STAT_MOST { more } else { STAT_MOST - own } as i8;
    }
}

/// The sacrifice's experience, half as much again, makes the demon grow.
fn grow(u: &mut Unit, sacrifice: &Unit, rng: &mut Rng) {
    let more = (sacrifice.exp as f32 * 1.5) as i64;
    let exp = exp_at(u, u.level.into()) + i64::from(u.exp) + more;
    let levels = level_with(u, exp) - i32::from(u.level);
    u.exp = exp as u32;
    u.level += levels as u16;
    for _ in 0..levels {
        let shares = level_rules::shares(u);
        if let Some(i) = level_rules::deal(u, &shares, rng) {
            u.stats[i] += 1;
        }
    }
    if u.level == 0xFF {
        u.exp = exp_at(u, 0xFF) as u32;
    }
}

/// Fuse two demons, with a sacrifice or not. With `accidents`, it may go wrong.
pub fn fuse(
    g: &GlobalWork,
    a: &Unit,
    b: &Unit,
    sacrifice: Option<&Unit>,
    accidents: bool,
    rng: &mut Rng,
) -> Fused {
    let (mut id, mut way) = result(g, a, b, sacrifice);
    if way == Way::Nothing {
        return Fused::default();
    }
    if accidents && accident(g, way, rng) {
        rng.next_u32();
        (id, way) = (mishap(g, id, rng), Way::Accident);
    }
    let mut choice = Vec::new();
    let mut demon;
    if way == Way::Soul {
        let (kept, soul) = if a.id == id { (a, b) } else { (b, a) };
        demon = kept.clone();
        could_inherit(&demon, soul, &mut choice);
        strengthen(&mut demon, soul.id);
    } else {
        demon = party::demon_unit(g, id);
        could_inherit(&demon, a, &mut choice);
        could_inherit(&demon, b, &mut choice);
    }
    if let Some(s) = sacrifice {
        if way != Way::Accident {
            grow(&mut demon, s, rng);
        }
        could_inherit(&demon, s, &mut choice);
    }
    let skills = a.skills.len() + b.skills.len() + sacrifice.map_or(0, |s| s.skills.len());
    let count = inherited_count(skills).min(SKILLS_MOST.saturating_sub(demon.skills.len()));
    let inherited = inherit(&mut demon, &choice, count, rng);
    demon.flag |= IN_USE;
    if [Some(a), Some(b), sacrifice].into_iter().flatten().any(|u| u.flag & FIRST_UNIQUE != 0) {
        demon.flag |= FIRST_UNIQUE;
    }
    Fused { demon, way, inherited, choice }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> GlobalWork {
        let mut g = GlobalWork::default();
        party::new_game(&mut g);
        g.party[0].level = 30;
        g
    }

    /// All demons that can be fused, by race.
    fn some_of(r: u8) -> u16 {
        of_race(r).into_iter().find(|&i| level_of(i) < 60).unwrap()
    }

    #[test]
    fn fusing_is_the_same_either_way_round() {
        let g = game();
        for a in (1..160).filter(|&i| race(i) != 0) {
            for b in (1..160).step_by(7).filter(|&i| race(i) != 0 && i != a) {
                let [u, v] = [a, b].map(|i| party::demon_unit(&g, i));
                assert_eq!(result(&g, &u, &v, None), result(&g, &v, &u, None), "{a} {b}");
            }
        }
        let u = party::demon_unit(&g, 59);
        assert_eq!(result(&g, &u, &u, None).1, Way::Nothing);
    }

    #[test]
    fn elements_and_souls_work_on_the_other() {
        let g = game();
        // Two elements give a soul; a soul keeps the demon and raises its stats.
        let &(a, b, soul) = &ELEMENTS[0];
        let [u, v] = [a, b].map(|i| party::demon_unit(&g, i));
        assert_eq!(result(&g, &u, &v, None), (soul, Way::Elements));
        assert_eq!((race(a), race(soul)), (ELEMENT, SOUL));
        let (pixie, s) = (party::demon_unit(&g, 59), party::demon_unit(&g, SOULS[0].0));
        let f = fuse(&g, &s, &pixie, None, false, &mut Rng::seeded(1));
        assert_eq!((f.demon.id, f.way), (59, Way::Soul));
        let i = usize::from(SOULS[0].1[0]) - 1;
        assert!(f.demon.spirit_stats[i] >= 1 && f.demon.stats == pixie.stats);
        // An element moves a demon within its race.
        for &(element, _) in &RANKS {
            let e = party::demon_unit(&g, element);
            let (id, way) = result(&g, &e, &pixie, None);
            assert!(id == 0 || race(id) == race(59));
            match way {
                Way::Raised => assert!(level_of(id) > level_of(59)),
                Way::Lowered => assert!(level_of(id) < level_of(59)),
                w => assert_eq!(w, Way::Nothing),
            }
        }
    }

    #[test]
    fn the_new_demon_reaches_the_average_level() {
        let g = game();
        let mut seen = 0;
        for a in (1..160).filter(|&i| race(i) > 8) {
            for b in (1..160).step_by(5).filter(|&i| race(i) > 8 && race(i) != race(a)) {
                let [u, v] = [a, b].map(|i| party::demon_unit(&g, i));
                let (id, way) = result(&g, &u, &v, None);
                if way != Way::Usual {
                    continue;
                }
                seen += 1;
                let average = ((level_of(a) + 1 + level_of(b)) >> 1) + 1;
                let next = of_race(race(id)).into_iter().filter(|&i| ordinary(&g, i));
                let highest = next.clone().map(level_of).max().unwrap();
                assert!(level_of(id) >= average || level_of(id) == highest, "{a} {b} {id}");
                assert!(!next.map(level_of).any(|l| l >= average && l < level_of(id)));
            }
        }
        assert!(seen > 500);
    }

    #[test]
    fn skills_come_from_the_parents() {
        let g = game();
        let mut rng = Rng::seeded(3);
        let (a, b) = (party::demon_unit(&g, some_of(10)), party::demon_unit(&g, some_of(14)));
        let f = fuse(&g, &a, &b, None, false, &mut rng);
        if f.way != Way::Nothing {
            assert!(f.inherited.iter().all(|s| f.choice.contains(s)));
            let own = party::demon_unit(&g, f.demon.id).skills.len();
            let count = inherited_count(a.skills.len() + b.skills.len()).min(8 - own).min(f.choice.len());
            assert_eq!((f.inherited.len(), f.demon.skills.len()), (count, own + count));
            assert_eq!(f.demon.hp, f.demon.max_hp);
        }
        assert_eq!([0, 1, 5, 9, 16].map(inherited_count), [0, 1, 2, 3, 5]);
    }

    #[test]
    fn a_sacrifice_makes_it_grow() {
        let g = game();
        let mut rng = Rng::seeded(5);
        let (a, b) = (party::demon_unit(&g, some_of(10)), party::demon_unit(&g, some_of(14)));
        let mut s = party::demon_unit(&g, some_of(12));
        s.exp = 60_000;
        let plain = fuse(&g, &a, &b, None, false, &mut rng);
        let f = fuse(&g, &a, &b, Some(&s), false, &mut rng);
        if f.way == Way::Sacrifice {
            assert!(f.demon.level > plain.demon.level && f.demon.id == plain.demon.id);
            let sum = |u: &Unit| u.stats.iter().map(|&s| i32::from(s)).sum::<i32>();
            assert_eq!(sum(&f.demon) - sum(&plain.demon), i32::from(f.demon.level - plain.demon.level));
        }
    }

    #[test]
    fn accidents_are_seldom_and_near_the_heros_level() {
        let g = game();
        let mut rng = Rng::seeded(9);
        let (a, b) = (party::demon_unit(&g, some_of(10)), party::demon_unit(&g, some_of(14)));
        let made: Vec<_> = (0..4096).map(|_| fuse(&g, &a, &b, None, true, &mut rng)).collect();
        let wrong: Vec<_> = made.iter().filter(|f| f.way == Way::Accident).collect();
        assert!((1..600).contains(&wrong.len()), "{}", wrong.len());
        let near = |id: u16| (15..=33).contains(&level_of(id)) || ACCIDENTS.contains(&id);
        assert!(wrong.iter().all(|f| near(f.demon.id)));
    }
}
