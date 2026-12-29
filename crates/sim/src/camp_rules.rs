//! What items and skills do outside of battle, and who can be chosen in the camp menu.

use crate::battle_rules::{self as rules, Battle, DEAD, Fighter, rule};
use crate::global::{GlobalWork, Unit};
use crate::item_tables::ITEMS;
use crate::level_rules::{HERO, IN_USE, SUMMONED};
use crate::party::{self, UNITS};
use crate::rng::Rng;

/// A unit that stays where it is (it can neither be called nor chosen).
pub const HELD: u32 = 0x10;
/// The demons that can be out beside the hero.
pub const MOST_OUT: usize = 3;
/// The stock's places in the units.
const FIRST_STOCK: usize = 4;

/// Skills that can be used outside of battle.
const USABLE: [u16; 37] = [
    0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2A, 0x2D, 0x2E, 0x2F, 0x31, 0x32, 0x49, 0x4A, 0x4B, 0x4C, 0x4E,
    0x50, 0x51, 0x52, 0x53, 0x54, 0x55, 0x56, 0x57, 0x5C, 0x5D, 0x5E, 0x5F, 0x9C, 0x9D, 0xED, 0xEE, 0xEF,
    0xF0, 0xF6, 0xF8,
];
/// Skills that raise the fallen, and the field's spells with their bits.
const RAISING: [u16; 2] = [0x31, 0x32];
pub const ESTOMA: u16 = 0x49;
pub const RIBERAMA: u16 = 0x4A;
pub const LIFTOMA: u16 = 0x4B;
pub const LIGHTOMA: u16 = 0x4C;

/// Cost kinds: life, magic.
const COST_HP: u8 = 1;
const COST_MP: u8 = 2;

/// Ailments: cured; one of them caught.
const CURES: u8 = 2;
const ONE_OF: u8 = 3;

/// Items: used by itself outside of battle; used up; not to be thrown away.
const USED_OUTSIDE: u8 = 1;
const USED_UP: u8 = 4;
const KEPT: u8 = 2;
/// The counted items' numbers in the menu's lists: the usual ones, then the gems, then those there is one of.
const USUAL: std::ops::Range<u16> = 1..0x60;
const GEMS: std::ops::Range<u16> = 0x60..0x70;
const KEY_ITEMS: std::ops::Range<u16> = 0x70..0xA0;
/// Divining water tells when a demon changes; the grimoires give experience.
pub const DIVINING_WATER: u16 = 0x3A;
pub const GRIMOIRES: [u16; 2] = [0x59, 0x5A];
/// Incenses and the stats they raise.
const INCENSES: [(u16, usize); 5] = [(38, 0), (40, 2), (41, 3), (42, 4), (43, 5)];
const STAT_MOST: i32 = 40;

/// The messages of items and skills: once used, and when they do nothing (0: none).
const ITEM_WORDS: [(u16, i32, i32); 6] =
    [(13, 1, 0), (14, 2, 0), (52, 3, 1), (53, 4, 1), (54, 5, 1), (55, 6, 1)];
const SKILL_WORDS: [(u16, i32, i32); 6] =
    [(0x31, 1, 0), (0x32, 2, 0), (ESTOMA, 3, 1), (RIBERAMA, 4, 1), (LIFTOMA, 5, 1), (LIGHTOMA, 6, 1)];

/// Who a list holds, by the original's bits: those out, those in the stock (with those out too), then which of them.
pub mod who {
    pub const OUT: u32 = 1;
    pub const STOCK: u32 = 2;
    pub const THE_HERO: u32 = 4;
    pub const DEMONS: u32 = 8;
    pub const STOCK_OUT: u32 = 0x20;
    pub const HELD: u32 = 0x40;
    pub const FALLEN: u32 = 0x80;
}

/// A list of units: those out, in the order they came, then the stock, by index.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Units {
    pub out: Vec<usize>,
    pub stock: Vec<usize>,
}

impl Units {
    pub fn len(&self) -> usize {
        self.out.len() + self.stock.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, i: usize) -> Option<usize> {
        self.out.iter().chain(&self.stock).nth(i).copied()
    }
}

/// The units `flags` asks for.
pub fn units(g: &GlobalWork, flags: u32) -> Units {
    let kept = |u: &Unit| {
        u.flag & IN_USE != 0
            && (u.flag & HELD == 0 || flags & who::HELD != 0)
            && (u.bad_status & DEAD == 0 || flags & who::FALLEN != 0)
            && flags & if u.flag & HERO != 0 { who::THE_HERO } else { who::DEMONS } != 0
    };
    let mut list = Units::default();
    if flags & who::OUT != 0 {
        let count = usize::try_from(g.stock_count).unwrap_or(0).min(UNITS);
        let order = g.stock_list[..count].iter().filter_map(|&i| usize::try_from(i).ok());
        list.out =
            order.filter(|&i| g.party.get(i).is_some_and(|u| u.flag & SUMMONED != 0 && kept(u))).collect();
    }
    if flags & who::STOCK != 0 {
        let stock = g.party.iter().enumerate().skip(FIRST_STOCK);
        list.stock = stock
            .filter(|(_, u)| u.flag & HERO == 0 && (u.flag & SUMMONED == 0 || flags & who::STOCK_OUT != 0))
            .filter(|(_, u)| kept(u))
            .map(|(i, _)| i)
            .collect();
    }
    list
}

/// Whether demon `k` can be called out.
pub fn can_call(g: &GlobalWork, k: usize) -> bool {
    let u = &g.party[k];
    u.flag & (SUMMONED | HELD) == 0
        && u.bad_status & DEAD == 0
        && units(g, who::OUT | who::DEMONS).out.len() != MOST_OUT
}

/// Call demon `k` out: it comes last in the order.
pub fn call_out(g: &mut GlobalWork, k: usize) {
    g.party[k].flag |= SUMMONED;
    let count = usize::try_from(g.stock_count).unwrap_or(0).min(UNITS);
    if let Some(i) = g.stock_list[..count].iter().position(|&s| s == k as i32) {
        g.stock_list[i..count].rotate_left(1);
    }
    forget_commands(g);
}

/// Send demon `k` back to the stock.
pub fn send_back(g: &mut GlobalWork, k: usize) {
    g.party[k].flag &= !SUMMONED;
    forget_commands(g);
}

fn forget_commands(g: &mut GlobalWork) {
    for u in &mut g.party {
        u.last = crate::global::LastCommand::default();
    }
}

/// Who a skill (or an item with that skill) works on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Nobody,
    One,
    All,
}

pub fn area(skill: u16) -> Area {
    match rule(skill.into()).map(|r| r.target_kind) {
        Some(0) => Area::One,
        Some(1 | 2) => Area::All,
        _ => Area::Nobody,
    }
}

/// What a skill costs as the lists show it: whether it is life, and how much (none: it has no cost).
pub fn cost(u: &Unit, skill: u16) -> Option<(bool, i32)> {
    let r = rule(skill.into())?;
    match r.cost_kind {
        COST_HP => Some((true, i32::from(u.max_hp) * i32::from(r.cost) / 100 + i32::from(r.cost_base))),
        COST_MP => Some((false, r.cost.into())),
        _ => None,
    }
}

/// Whether `u` can pay for a skill here (life counts plainly, without the share of the most life).
pub fn can_pay(u: &Unit, skill: u16) -> bool {
    rule(skill.into()).is_none_or(|r| match r.cost_kind {
        COST_HP => u.hp >= r.cost,
        COST_MP => u.mp >= r.cost,
        _ => true,
    })
}

fn pay(u: &mut Unit, skill: u16) {
    if let Some(r) = rule(skill.into()) {
        match r.cost_kind {
            COST_HP => u.hp = u.hp.saturating_sub(r.cost),
            COST_MP => u.mp = u.mp.saturating_sub(r.cost),
            _ => {}
        }
    }
}

/// Whether `u` can use a skill outside of battle.
pub fn can_use(u: &Unit, skill: u16) -> bool {
    can_pay(u, skill) && USABLE.contains(&skill)
}

/// Which items a list shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ItemList {
    #[default]
    Usual,
    Gems,
    Keys,
}

pub fn items(g: &GlobalWork, list: ItemList) -> Vec<u16> {
    match list {
        ItemList::Usual => USUAL.filter(|&i| g.items[usize::from(i)] != 0).collect(),
        ItemList::Gems => GEMS.filter(|&i| g.items[usize::from(i)] != 0).collect(),
        ItemList::Keys => KEY_ITEMS.filter(|&i| g.item_owned(i.into())).collect(),
    }
}

pub fn item_skill(item: u16) -> u16 {
    ITEMS.get(usize::from(item)).map_or(0, |i| i.skill)
}

/// Whether item `item` can be used outside of battle (`grimoires`: their downloadable content is there).
pub fn item_usable(g: &GlobalWork, item: u16, grimoires: bool) -> bool {
    ITEMS.get(usize::from(item)).is_some_and(|i| i.used & USED_OUTSIDE != 0)
        && match item {
            DIVINING_WATER => {
                let any = who::OUT | who::STOCK | who::DEMONS | who::HELD | who::FALLEN;
                !units(g, any).is_empty()
            }
            i if GRIMOIRES.contains(&i) => grimoires,
            _ => true,
        }
}

pub fn can_discard(item: u16) -> bool {
    ITEMS.get(usize::from(item)).is_some_and(|i| i.flag & KEPT == 0)
}

/// Take what using item `item` uses up; whether there is one left.
pub fn use_up(g: &mut GlobalWork, item: u16) -> bool {
    if ITEMS.get(usize::from(item)).is_some_and(|i| i.flag & USED_UP != 0) {
        g.add_item(item.into(), -1);
    }
    g.items[usize::from(item)] != 0
}

/// The message of a use, counted from the first of its kind (0: none).
pub fn item_words(item: u16, useless: bool) -> i32 {
    words(&ITEM_WORDS, item, useless)
}

pub fn skill_words(skill: u16, useless: bool) -> i32 {
    words(&SKILL_WORDS, skill, useless)
}

fn words(table: &[(u16, i32, i32)], n: u16, useless: bool) -> i32 {
    table.iter().find(|w| w.0 == n).map_or(0, |w| if useless { w.2 } else { w.1 })
}

/// The spell a skill casts over the field, as its bit.
pub fn spell(skill: u16) -> Option<u32> {
    (ESTOMA..=LIGHTOMA).contains(&skill).then(|| 1 << (skill - ESTOMA))
}

/// The bit of Lightoma.
pub const SPELL_LIGHTOMA: u32 = 8;

/// Whether a skill would do nothing for `targets`.
pub fn useless(g: &GlobalWork, skill: u16, targets: &[usize]) -> bool {
    if let Some(bit) = spell(skill) {
        return g.spells & bit != 0;
    }
    let units: Vec<&Unit> = targets.iter().map(|&t| &g.party[t]).filter(|u| u.flag & IN_USE != 0).collect();
    let fallen = units.iter().any(|u| u.bad_status & DEAD != 0);
    if RAISING.contains(&skill) {
        return !fallen;
    }
    if let [one] = units[..]
        && one.bad_status & DEAD != 0
    {
        return true;
    }
    let none = [0; rules::COUNTERS];
    let targets: Vec<_> = units.iter().map(|u| (*u, &none)).collect();
    // (A few of the battle's skills are refused there alone.)
    !matches!(skill, 0x33 | 0x44..=0x46 | 0xDA | 0xE0) && rules::pointless(skill.into(), &targets) != 0
}

/// Unit `from` pays for a skill and uses it on `to`.
pub fn use_skill(g: &mut GlobalWork, skill: u16, from: usize, to: &[usize], rng: &mut Rng) {
    pay(&mut g.party[from], skill);
    apply(g, skill, from, to, rng);
}

/// What a skill does to `to`. The fallen it does not raise stay as they are.
pub fn apply(g: &mut GlobalWork, skill: u16, from: usize, to: &[usize], rng: &mut Rng) {
    if let Some(bit) = spell(skill) {
        g.spells |= bit;
        // Estoma and Riberama end each other.
        match skill {
            ESTOMA => g.spells &= !2,
            RIBERAMA => g.spells &= !1,
            _ => {}
        }
        return;
    }
    let Some(r) = rule(skill.into()) else { return };
    let b = Battle::default();
    for &t in to {
        let (user, target) = (g.party[from].clone(), g.party[t].clone());
        let fighter = |u| Fighter::new(0, u, None, 0);
        let (s, d) = (fighter(&user), fighter(&target));
        let life = rules::hp_damage(&b, skill.into(), &s, &d, 1.0, 1, true, rng).unwrap_or(0).max(0);
        let magic = rules::mp_change(&b, skill.into(), &s, &d, 1.0, 1, true, rng).max(0);
        let brings = if r.ailment_kind == ONE_OF { bad_luck(r.ailments, r.ailment_level, rng) } else { 0 };
        let raises = r.ailment_kind == CURES && r.ailments & DEAD != 0;
        if target.bad_status & DEAD != 0 && !raises {
            continue;
        }
        let u = &mut g.party[t];
        if r.ailment_kind == CURES {
            u.bad_status &= !r.ailments;
        }
        rules::set_status(u, brings);
        u.mp = (i32::from(u.mp) + magic).min(u.max_mp.into()) as u16;
        rules::add_hp(u, life);
    }
}

/// One of the ailments in `any`, with a chance of `level` percent (0: spared).
fn bad_luck(any: u16, level: u8, rng: &mut Rng) -> u16 {
    let bits: Vec<u16> = (0..12).map(|i| 1 << i).filter(|b| any & b != 0).collect();
    let one = bits[rng.below(bits.len() as u32) as usize];
    if rng.below(100) < level.into() { one } else { 0 }
}

/// Whether an item is an incense; it raises a stat of unit `to` (up to 40) and fills up its life.
pub fn incense(g: &mut GlobalWork, item: u16, to: usize) -> bool {
    let Some(&(_, stat)) = INCENSES.iter().find(|i| i.0 == item) else { return false };
    let u = &mut g.party[to];
    if party::stat(u, stat) < STAT_MOST {
        u.stats[stat] += 1;
    }
    (u.max_hp, u.max_mp) = party::max_hp_mp(u);
    if u.bad_status & DEAD == 0 {
        u.hp = u.max_hp;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(flag: u32, id: u16) -> Unit {
        Unit { flag, id, hp: 10, max_hp: 100, mp: 20, max_mp: 50, level: 5, stats: [5; 6], ..Unit::default() }
    }

    fn work() -> GlobalWork {
        let mut party = vec![Unit::default(); UNITS];
        party[0] = unit(7, 0);
        party[4] = unit(3, 60);
        party[5] = unit(1, 61);
        party[6] = unit(1, 62);
        let mut g = GlobalWork { party, stock_count: 4, max_stock: 8, ..GlobalWork::default() };
        g.stock_list[..4].copy_from_slice(&[0, 4, 5, 6]);
        g
    }

    #[test]
    fn demons_come_and_go() {
        let mut g = work();
        assert_eq!(units(&g, who::OUT | who::THE_HERO | who::DEMONS).out, [0, 4]);
        assert_eq!(units(&g, who::STOCK | who::DEMONS).stock, [5, 6]);
        assert!(can_call(&g, 5) && !can_call(&g, 4));
        call_out(&mut g, 5);
        assert_eq!(g.stock_list[..4], [0, 4, 6, 5]);
        assert_eq!(units(&g, who::OUT | who::DEMONS).out, [4, 5]);
        g.party[6].bad_status = DEAD;
        assert!(!can_call(&g, 6));
        send_back(&mut g, 4);
        assert_eq!(units(&g, who::STOCK | who::DEMONS).stock, [4]);
    }

    #[test]
    fn healing_leaves_the_fallen() {
        let (mut g, mut rng) = (work(), Rng::default());
        // Diarama's like for one: all of the most life.
        assert!(!useless(&g, 0x26, &[4]));
        use_skill(&mut g, 0x26, 0, &[4], &mut rng);
        assert_eq!((g.party[4].hp, g.party[0].mp), (100, 5));
        assert!(useless(&g, 0x26, &[4]));
        (g.party[5].hp, g.party[5].bad_status) = (0, DEAD);
        assert!(useless(&g, 0x26, &[5]) && !useless(&g, 0x32, &[5]) && useless(&g, 0x32, &[4]));
        apply(&mut g, 0x26, 0, &[5], &mut rng);
        assert_eq!(g.party[5].hp, 0);
        apply(&mut g, 0x32, 0, &[5], &mut rng);
        assert_eq!((g.party[5].hp, g.party[5].bad_status), (100, 0));
    }

    #[test]
    fn spells_and_incense() {
        let (mut g, mut rng) = (work(), Rng::default());
        apply(&mut g, ESTOMA, 0, &[], &mut rng);
        assert!(useless(&g, ESTOMA, &[]));
        apply(&mut g, RIBERAMA, 0, &[], &mut rng);
        assert_eq!(g.spells, 2);
        assert!(incense(&mut g, 41, 4) && !incense(&mut g, 1, 4));
        assert_eq!((g.party[4].stats[3], g.party[4].hp), (6, g.party[4].max_hp));
        g.party[4].stats[3] = 40;
        incense(&mut g, 41, 4);
        assert_eq!(g.party[4].stats[3], 40);
    }
}
