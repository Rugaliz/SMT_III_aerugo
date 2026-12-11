//! Demons that search for treasure: on the overview, when the moon changes and its treasure count is back to 0, a
//! summoned party demon that knows the search skill may find an item (by chance, the luckier the likelier).

use crate::global::{GlobalWork, Unit};
use crate::rng::Rng;

/// The script that tells of the find.
pub const SCRIPT: &str = "takarasagasi_label";
/// The search skill, and the roll a demon's luck is measured against.
const SEARCH_SKILL: i32 = 0x161;
const ROLL: u32 = 32;
/// Party unit bits: in use, summoned, and an enemy's unit (which only battles have).
const IN_USE: u32 = 1;
const SUMMONED: u32 = 2;
const ENEMY: u32 = 0x20;
/// The stat that is luck.
const LUCK: usize = 5;
/// The event flag searching needs (0: none).
const SEARCH_FLAG: i32 = 0;
/// Item tables by event flag (0: always): items with the running total of their weights; the first table allowed is
/// used, and item 3 when none is.
const TABLES: [(i32, [(i32, u32); 8]); 4] = [
    (0, [(1, 30), (4, 50), (10, 65), (98, 75), (5, 85), (97, 95), (96, 98), (11, 100)]),
    (0, [(3, 20), (1, 40), (6, 60), (4, 70), (9, 80), (15, 90), (5, 95), (7, 100)]),
    (0, [(3, 20), (1, 40), (6, 60), (4, 70), (9, 80), (15, 90), (5, 95), (7, 100)]),
    (0, [(3, 20), (1, 40), (6, 60), (4, 70), (9, 80), (15, 90), (5, 95), (7, 100)]),
];
const NO_TABLE_ITEM: i32 = 3;

/// What the search remembers between fields: the moon age it last looked at, and the demon that found something.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Search {
    pub last_age: i32,
    pub finder: i32,
}

fn allowed(g: &GlobalWork, flag: i32) -> bool {
    flag == 0 || g.flag(flag)
}

/// Whether `u` knows `skill`.
fn knows(u: &Unit, skill: i32) -> bool {
    if u.flag & ENEMY != 0 {
        log::warn!("skills of enemy units are not ported");
        return false;
    }
    u.skills.contains(&skill)
}

/// The demon (by number) that finds something, or 0: the first summoned demon with the skill whose luck beats a roll.
pub fn finder(g: &GlobalWork, rng: &mut Rng) -> i32 {
    if !allowed(g, SEARCH_FLAG) {
        return 0;
    }
    for u in &g.party {
        if u.flag & IN_USE == 0 || u.flag & SUMMONED == 0 {
            continue;
        }
        let luck = i32::from(u.stats[LUCK]);
        if knows(u, SEARCH_SKILL) && rng.below(ROLL) as i32 <= (luck << 7) / 100 {
            return i32::from(u.id);
        }
    }
    0
}

/// The item found: a weighted pick from the first table allowed.
pub fn found_item(g: &GlobalWork, rng: &mut Rng) -> i32 {
    for (flag, items) in TABLES {
        if !allowed(g, flag) {
            continue;
        }
        let r = rng.below(items[7].1);
        if let Some(&(item, _)) = items.iter().find(|&&(_, total)| r <= total) {
            return item;
        }
    }
    NO_TABLE_ITEM
}

#[cfg(test)]
mod tests {
    use super::*;

    fn searcher(luck: i8) -> Unit {
        Unit {
            flag: IN_USE | SUMMONED,
            id: 0x40,
            stats: [0, 0, 0, 0, 0, luck],
            skills: vec![1, SEARCH_SKILL],
            ..Unit::default()
        }
    }

    #[test]
    fn lucky_summoned_searchers_find() {
        let mut g = GlobalWork::default();
        let mut rng = Rng::seeded(3);
        // Luck 25 beats every roll (25 * 128 / 100 = 32); a demon in stock but not summoned never searches.
        g.party = vec![Unit { flag: IN_USE, ..searcher(25) }, searcher(25)];
        assert_eq!(finder(&g, &mut rng), 0x40);
        g.party[1].skills.clear();
        assert_eq!(finder(&g, &mut rng), 0);
        // Negative luck never wins.
        g.party = vec![searcher(-1)];
        assert_eq!(finder(&g, &mut rng), 0);
    }

    #[test]
    fn items_follow_the_first_table_s_weights() {
        let g = GlobalWork::default();
        let mut rng = Rng::seeded(9);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..500 {
            seen.insert(found_item(&g, &mut rng));
        }
        assert_eq!(seen, [1, 4, 10, 98, 5, 97, 96, 11].into());
    }
}
