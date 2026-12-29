//! What scripts ask of the party and the player, and change in them.

use crate::global::GlobalWork;
use crate::level_rules::{self, SUMMONED};
use crate::party;
use crate::rng::Rng;

const IN_USE: u32 = 1;
/// The first of the unique demons.
const FIRST_UNIQUE: u32 = 0x1000;
const DEAD: u16 = 0x800;
const STAT_MOST: i32 = 40;
/// The most demons the stock can ever hold.
const STOCK_MOST: i32 = 12;

/// The hero's stat `i` without what the magatama adds.
pub fn hero_stat(g: &GlobalWork, i: usize) -> i32 {
    if i < 6 && !g.party.is_empty() { level_rules::base(g, 0, i) } else { 0 }
}

/// Raise the hero's stat `i`; life and magic are full then.
pub fn raise_hero_stat(g: &mut GlobalWork, i: usize, by: i32) {
    let Some(hero) = g.party.first_mut().filter(|_| i < 6) else { return };
    hero.stats[i] = (i32::from(hero.stats[i]) + by).min(STAT_MOST) as i8;
    level_rules::set_most(hero, &[0; 6], true);
}

pub fn stock_full(g: &GlobalWork) -> bool {
    let demons = g.party.iter().skip(4).filter(|u| u.flag & IN_USE != 0).count();
    demons as i32 >= g.max_stock
}

pub fn widen_stock(g: &mut GlobalWork, by: i32) {
    g.max_stock = (g.max_stock + by).min(STOCK_MOST);
}

/// Everyone is well again.
pub fn heal_party(g: &mut GlobalWork) {
    for u in g.party.iter_mut().filter(|u| u.flag & IN_USE != 0) {
        (u.hp, u.mp, u.bad_status) = (u.max_hp, u.max_mp, 0);
    }
}

/// Macca changes by `percent` of what there is.
pub fn change_macca(g: &mut GlobalWork, percent: i32) {
    let change = i64::from(percent.unsigned_abs()) * i64::from(g.macca) / 100;
    g.add_macca((change as i32) * percent.signum());
}

/// Demon `id` takes the level, the stats and the first skills of demon `like`.
pub fn become_like(g: &mut GlobalWork, id: i32, like: i32) {
    let Some(k) = (1..g.party.len()).find(|&k| {
        let u = &g.party[k];
        u.flag & IN_USE != 0 && i32::from(u.id) == id
    }) else {
        return;
    };
    let new = party::demon_unit(g, like as u16);
    let u = &mut g.party[k];
    (u.level, u.stats, u.skills) = (new.level, new.stats, new.skills);
    (u.max_hp, u.max_mp) = party::max_hp_mp(u);
    (u.hp, u.mp) = (u.max_hp, u.max_mp);
    u.exp = crate::battle_rewards::exp_at(u, u.level.into()) as u32;
    let u = u.clone();
    party::record(g, &u, false);
}

/// Stat `i` of demon `id` in the stock (0 without it).
pub fn demon_stat(g: &GlobalWork, id: i32, i: usize) -> i32 {
    let found = g.party.iter().skip(1).rfind(|u| i32::from(u.id) == id);
    found.and_then(|u| u.stats.get(i)).map_or(0, |&s| s.into())
}

/// Demon `id` falls and goes back to the stock.
pub fn strike_down(g: &mut GlobalWork, id: i32) {
    for u in g.party.iter_mut().skip(1).filter(|u| u.flag & IN_USE != 0 && i32::from(u.id) == id) {
        if u.hp != 0 {
            u.hp = 0;
            party::bad_status(u, DEAD);
        }
        u.flag &= !SUMMONED;
    }
}

/// The number of the first unique demon, among those of id `only` if given (0: it isn't there).
pub fn first_unique(g: &GlobalWork, only: Option<i32>) -> i32 {
    let there = |u: &&crate::global::Unit| {
        u.flag & (IN_USE | FIRST_UNIQUE) == IN_USE | FIRST_UNIQUE
            && only.is_none_or(|id| i32::from(u.id) == id)
    };
    g.party.iter().skip(1).find(there).map_or(0, |u| u.id.into())
}

/// Which way the hero leans, by the race the magatama made of them: 0, 1 or 2.
pub fn leaning(g: &GlobalWork) -> i32 {
    match level_rules::hero_race(g) {
        0 => 1,
        r => (r - 1) % 3,
    }
}

/// The three beliefs (1 to 3), the one the hero leans to most first; of two alike either may come first.
pub fn beliefs_in_order(g: &GlobalWork, rng: &mut Rng) -> [i32; 3] {
    let mut order = [1, 2, 3];
    for i in 0..2 {
        for j in i + 1..3 {
            let [a, b] = [order[i], order[j]].map(|n: i32| g.talks.beliefs[n as usize]);
            if a < b || a == b && rng.below(100) >= 50 {
                order.swap(i, j);
            }
        }
    }
    order
}

/// A belief gains points (0 is none).
pub fn add_belief(g: &mut GlobalWork, belief: usize, points: i32) {
    if belief != 0
        && let Some(b) = g.talks.beliefs.get_mut(belief)
    {
        *b = (i32::from(*b) + points).clamp(0, 0x80) as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strongest_belief_comes_first() {
        let mut g = GlobalWork::default();
        g.talks.beliefs = [9, 3, 1, 7];
        assert_eq!(beliefs_in_order(&g, &mut Rng::default()), [3, 1, 2]);
        g.talks.beliefs = [0, 4, 4, 1];
        let firsts: Vec<i32> = {
            let mut rng = Rng::seeded(1);
            (0..40).map(|_| beliefs_in_order(&g, &mut rng)[0]).collect()
        };
        assert!(firsts.contains(&1) && firsts.contains(&2) && !firsts.contains(&3));
    }

    use crate::level_rules::HERO;

    fn game() -> GlobalWork {
        let mut g = GlobalWork { macca: 1000, ..GlobalWork::default() };
        party::new_game(&mut g);
        g.macca = 1000;
        g
    }

    #[test]
    fn beliefs_stay_in_their_range() {
        let mut g = game();
        add_belief(&mut g, 0, 5);
        add_belief(&mut g, 2, 200);
        add_belief(&mut g, 3, -4);
        assert_eq!(g.talks.beliefs, [0, 0, 0x80, 0]);
    }

    #[test]
    fn macca_changes_by_percent() {
        let mut g = game();
        change_macca(&mut g, -30);
        assert_eq!(g.macca, 700);
        change_macca(&mut g, 50);
        assert_eq!(g.macca, 1050);
    }

    #[test]
    fn a_demon_struck_down_leaves_the_party() {
        let mut g = game();
        let k = party::add_demon(&mut g, 59, true).unwrap();
        assert!(demon_stat(&g, 59, 0) > 0 && !stock_full(&g));
        strike_down(&mut g, 59);
        assert_eq!((g.party[k].hp, g.party[k].bad_status, g.party[k].flag & SUMMONED), (0, DEAD, 0));
        heal_party(&mut g);
        assert_eq!((g.party[k].hp, g.party[k].bad_status), (g.party[k].max_hp, 0));
        become_like(&mut g, 59, 71);
        assert_eq!((g.party[k].id, g.party[k].level), (59, party::demon_unit(&g, 71).level));
        assert_eq!(first_unique(&g, None), 0);
    }

    #[test]
    fn the_heros_stats_are_raised_to_forty() {
        let mut g = game();
        g.party[0].stats[2] = 39;
        raise_hero_stat(&mut g, 2, 5);
        assert_eq!((hero_stat(&g, 2), g.party[0].hp), (40, g.party[0].max_hp));
        assert!(g.party[0].flag & HERO != 0);
    }
}
