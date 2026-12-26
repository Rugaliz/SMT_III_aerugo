//! The party's stock: demons joining (from their table entry), leaving, unique demons (a story demon with a number
//! of its own), damage that scripts deal to the summoned units, and the compendium that records every demon that
//! joined.

use std::collections::BTreeSet;

use crate::global::{DIGGER_STRONG, GlobalWork, Unit};
use crate::party_tables::{COMPENDIUM_IDS, DEMONS, LEARNED};

/// Units in the party's work: the hero first; demons of the stock from `FIRST_DEMON` on.
pub const UNITS: usize = 16;
const FIRST_DEMON: usize = 4;
/// A new game's stock holds this many demons, and a new game's party sets this event flag.
const NEW_GAME_STOCK: i32 = 8;
const NEW_GAME_FLAG: i32 = 0xC04;
/// The item counts a new game clears.
const CLEARED_ITEMS: usize = 160;

/// Unit state bits: in use, summoned, not counted as a demon of the stock, of no player's (enemy figures: their own
/// skills and no cap), a unique demon, one that can't be dismissed, and the first unique demon.
const IN_USE: u32 = 1;
const SUMMONED: u32 = 2;
const SET_APART: u32 = 4;
const UNCAPPED: u32 = 0x20;
const UNIQUE: u32 = 0x400;
const KEPT: u32 = 0x800;
const FIRST_UNIQUE: u32 = 0x1000;
/// A number meaning "not kept in the compendium" when added to a demon number.
const NO_RECORD: i32 = i32::MIN;
/// At most this many units are summoned.
const SUMMONED_MOST: usize = 4;

/// The hero at a new game.
const HERO: Unit = Unit {
    flag: 7,
    id: 0,
    hp: 24,
    max_hp: 24,
    mp: 9,
    max_mp: 9,
    bad_status: 0,
    exp: 0,
    level: 1,
    stats: [2, 1, 2, 2, 2, 2],
    skill_stats: [0; 6],
    unique: 0,
    skills: Vec::new(),
    spirit_stats: [0; 6],
    level_stats: [0; 6],
    inherited: [0; 24],
    inherited_kinds: [0; 24],
    before: 0,
    before_exp: 0,
    last: crate::global::LastCommand { command: 0, index: 0, target: None },
};

/// Stats: magic and vitality (what magic and life grow with), luck; their range.
const MAGIC: usize = 2;
const VITALITY: usize = 3;
const AGILITY: usize = 4;
const STAT_RANGE: (i32, i32) = (1, 40);
/// Life and magic per point of vitality or magic and per level, their cap, and the skills that raise them (10, 20
/// and 30 percent).
const HP_PER: i32 = 6;
const MP_PER: i32 = 3;
const CAP: i32 = 999;
const HP_BOOSTS: [(i32, i32); 3] = [(0x122, 10), (0x123, 20), (0x124, 30)];
const MP_BOOSTS: [(i32, i32); 3] = [(0x125, 10), (0x126, 20), (0x127, 30)];
/// Bad status: its kind bits, turned into a fly (which drops every stat but agility to 1) and the kind kept apart.
const BAD_KIND: u16 = 0xFFF;
const FLY: u16 = 0x200;
const BAD_APART: u16 = 0x8000;
/// Skill events that teach a skill, and the level of those a demon knows when it joins.
const LEARN: u8 = 1;
const AT_JOINING: u8 = 0;

/// The downloadable demon's event flag, its number and the number it is recorded under; demons of these numbers come
/// from downloadable data once it is installed.
const DLC_FLAG: i32 = 0xE80;
const DLC_DEMON: u16 = 0xC0;
const DLC_RECORDED: u16 = 0xBF;
const DLC_TABLE: std::ops::Range<u16> = 0x170..0x190;

/// The compendium: its demons (as their units were when recorded: the bits kept are `ENTRY_FLAGS`), how many it holds
/// at most (all of `COMPENDIUM_IDS` but one), the numbers its completion leaves out, and the event flag set while it
/// is complete.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Compendium {
    pub entries: Vec<Unit>,
}
const ENTRY_FLAGS: u32 = 0x240;
const COMPLETION_LEFT_OUT: u16 = 0xC0;
const COMPLETION_APART: std::ops::Range<u16> = 0xBF..0xD0;
/// Entries of the list not counted towards completion.
const COMPLETION_UNCOUNTED: usize = 18;
const COMPLETE_FLAG: i32 = 0x913;

/// A new game's party: the hero alone, no macca, no items; eight demons fit the stock.
pub fn new_game(g: &mut GlobalWork) {
    g.max_stock = NEW_GAME_STOCK;
    g.party = vec![Unit::default(); UNITS];
    g.party[0] = HERO;
    (g.stock_list, g.stock_count) = ([0; UNITS], 1);
    g.macca = 0;
    g.items[..CLEARED_ITEMS].fill(0);
    g.set_flag(NEW_GAME_FLAG);
}

/// The stat `n` of a unit as battles see it (spirits and skills added; as a fly: 1 but agility).
pub(crate) fn stat(u: &Unit, n: usize) -> i32 {
    let mut v = i32::from(u.skill_stats[n]) + i32::from(u.stats[n]);
    if u.flag & SET_APART == 0 {
        v += i32::from(u.spirit_stats[n]);
    }
    let v = v.clamp(STAT_RANGE.0, STAT_RANGE.1);
    if u.bad_status & BAD_KIND == FLY && n != AGILITY { 1 } else { v }
}

/// Whether a unit has `skill` (units of no player: their table's skills).
pub(crate) fn has_skill(u: &Unit, skill: i32) -> bool {
    if u.flag & UNCAPPED == 0 {
        u.skills.contains(&skill)
    } else {
        DEMONS.get(usize::from(u.id)).is_some_and(|d| d.skills.iter().any(|&s| i32::from(s) == skill))
    }
}

/// The most life or magic: (stat + level) times `per`, raised by the unit's boost skills; capped unless uncapped.
fn most(u: &Unit, stat_n: usize, per: i32, boosts: &[(i32, i32); 3]) -> u16 {
    let cap = |v: i32| if u.flag & UNCAPPED == 0 { v.min(CAP) } else { v };
    let base = cap((stat(u, stat_n) + i32::from(u.level)) * per);
    let more: i32 = boosts.iter().filter(|b| has_skill(u, b.0)).map(|b| base * b.1 / 100).sum();
    cap(base + more) as u16
}

/// The most life and magic of a unit, from its stats, level and skills.
pub(crate) fn max_hp_mp(u: &Unit) -> (u16, u16) {
    (most(u, VITALITY, HP_PER, &HP_BOOSTS), most(u, MAGIC, MP_PER, &MP_BOOSTS))
}

/// The level demon `id` comes at.
pub(crate) fn level_of(id: u16) -> i32 {
    DEMONS.get(usize::from(id)).map_or(0, |d| d.level.into())
}

/// Demon `id` as it joins: its table's level and stats, the skills it knows from the start, full life and magic.
pub(crate) fn demon_unit(g: &GlobalWork, id: u16) -> Unit {
    if DLC_TABLE.contains(&id) {
        log::warn!("demon {id:#x}: downloadable demon data is not ported; the base table is used");
    }
    let d = DEMONS.get(usize::from(id)).copied().unwrap_or(DEMONS[0]);
    let mut u = Unit { flag: IN_USE, id, level: u16::from(d.level), stats: d.stats, ..Unit::default() };
    let table = if id == DLC_DEMON && g.flag(DLC_FLAG) { DLC_RECORDED } else { id };
    if let Some(events) = LEARNED.get(usize::from(table)) {
        u.skills =
            events.iter().filter(|e| e.0 == AT_JOINING && e.1 == LEARN).map(|e| i32::from(e.2)).collect();
    }
    u.max_hp = most(&u, VITALITY, HP_PER, &HP_BOOSTS);
    u.max_mp = most(&u, MAGIC, MP_PER, &MP_BOOSTS);
    (u.hp, u.mp) = (u.max_hp, u.max_mp);
    u
}

/// The first unit of the stock (in use, not set apart) that `pick` takes.
fn find(g: &GlobalWork, pick: impl Fn(&Unit) -> bool) -> Option<usize> {
    g.party.iter().position(|u| u.flag & IN_USE != 0 && u.flag & SET_APART == 0 && pick(u))
}

/// The unit of demon `id` in the stock.
pub fn find_demon(g: &GlobalWork, id: i32) -> Option<usize> {
    find(g, |u| i32::from(u.id) == id)
}

/// The unit of unique demon `unique`.
pub fn find_unique(g: &GlobalWork, unique: i32) -> Option<usize> {
    find(g, |u| u.flag & UNIQUE != 0 && i32::from(u.unique) == unique)
}

/// Demon `id` joins the first free place of the stock, summoned with `summon` while fewer than four are; the
/// compendium records it (unless `id` carries `NO_RECORD`). Its unit, or none when the stock is full.
pub fn add_demon(g: &mut GlobalWork, id: i32, summon: bool) -> Option<usize> {
    g.party.resize(UNITS, Unit::default());
    let summoned = g.party.iter().filter(|u| u.flag & IN_USE != 0 && u.flag & SUMMONED != 0).count();
    let max = usize::try_from(g.max_stock).unwrap_or(0);
    let Some(k) = (0..max).find(|&k| g.party.get(k + FIRST_DEMON).is_none_or(|u| u.flag & IN_USE == 0))
    else {
        log::info!("demon {id:#x}: the stock is full");
        return None;
    };
    let n = k + FIRST_DEMON;
    if n >= UNITS {
        return None;
    }
    let number = (id & !NO_RECORD) as u16;
    g.party[n] = demon_unit(g, number);
    if id >= 0 {
        let u = g.party[n].clone();
        record(g, &u, false);
    }
    if summon && summoned < SUMMONED_MOST {
        g.party[n].flag |= SUMMONED;
    }
    let count = usize::try_from(g.stock_count).unwrap_or(0);
    if let Some(slot) = g.stock_list.get_mut(count) {
        *slot = n as i32;
    }
    g.stock_count += 1;
    Some(n)
}

/// The script command adding demon `id`: as unique demon `unique` (when not 0), else only when no unit of that demon
/// is in the stock (`summon` 2: summoned, and not recorded in the compendium).
pub fn add_demon_command(g: &mut GlobalWork, id: i32, summon: i32, unique: i32) {
    if unique != 0 {
        let Some(n) = add_demon(g, id, summon != 0) else { return };
        let u = &mut g.party[n];
        u.flag |= UNIQUE;
        u.unique = unique as u16;
        if unique == 1 {
            u.flag |= FIRST_UNIQUE;
        }
        return;
    }
    if find_demon(g, id).is_none() {
        let (id, summon) = if summon == 2 { (id | NO_RECORD, 1) } else { (id, summon) };
        add_demon(g, id, summon != 0);
    }
}

/// Unique demon `unique` leaves: the first demon of its kind in the stock's order is dismissed.
pub fn unique_leaves(g: &mut GlobalWork, unique: i32) {
    if let Some(n) = find_unique(g, unique) {
        let id = g.party[n].id;
        remove_demon(g, id);
    }
}

/// Whether unique demon `unique` can be dismissed.
pub fn keep_unique(g: &mut GlobalWork, unique: i32, kept: bool) {
    if let Some(n) = find_unique(g, unique) {
        let u = &mut g.party[n];
        u.flag = if kept { u.flag | KEPT } else { u.flag & !KEPT };
    }
}

/// The demon number of unique demon `unique` (-1: none).
pub fn unique_id(g: &GlobalWork, unique: i32) -> i32 {
    find_unique(g, unique).map_or(-1, |n| i32::from(g.party[n].id))
}

/// Dismiss the first demon `id` in the stock's order: its unit is cleared, the order closes up, and the units after
/// the empty place move up.
pub fn remove_demon(g: &mut GlobalWork, id: u16) -> bool {
    let count = usize::try_from(g.stock_count).unwrap_or(0).min(UNITS);
    let Some(i) = (0..count).find(|&i| {
        usize::try_from(g.stock_list[i]).ok().and_then(|n| g.party.get(n)).is_some_and(|u| u.id == id)
    }) else {
        return false;
    };
    let n = g.stock_list[i] as usize;
    g.party[n] = Unit::default();
    g.stock_list[i] = 0;
    for j in i + 1..count {
        g.stock_list[j - 1] = g.stock_list[j];
    }
    g.stock_count -= 1;
    close_up(g);
    true
}

/// Unit state bit: not to be asked to dig.
const NOT_DIGGING: u32 = 0x10;
/// Diggers stronger than this are done sooner.
const WEAK_DIGGER: i8 = 20;

/// The demons that could be asked to dig: those standing, by unit.
fn diggers(g: &GlobalWork) -> impl Iterator<Item = &Unit> {
    let out = SET_APART | NOT_DIGGING | KEPT;
    g.party.iter().take(UNITS).filter(move |u| u.flag & IN_USE != 0 && u.flag & out == 0 && u.hp != 0)
}

/// How many demons could be asked to dig.
pub fn digger_count(g: &GlobalWork) -> usize {
    diggers(g).count()
}

/// The demon asked `n`-th, of `count` there were (0: none).
pub fn digger(g: &GlobalWork, n: usize, count: usize) -> u16 {
    if count == 0 { 0 } else { diggers(g).nth(n).map_or(0, |u| u.id) }
}

/// The demon asked `n`-th goes to dig and leaves the party.
pub fn send_digger(g: &mut GlobalWork, n: usize) {
    let Some((id, strength)) = diggers(g).nth(n).map(|u| (u.id, u.stats[0])) else { return };
    if strength > WEAK_DIGGER {
        g.set_flag(DIGGER_STRONG);
    }
    remove_demon(g, id);
}

/// Move the demons' units up over empty places (each empty place found shifts all after it and renumbers the order),
/// until as many places closed as the stock counts.
fn close_up(g: &mut GlobalWork) {
    g.party.resize(UNITS, Unit::default());
    let mut closed = 0;
    for at in FIRST_DEMON..UNITS {
        if closed == g.stock_count {
            return;
        }
        if g.party[at].flag & IN_USE == 0 {
            g.party[at..].rotate_left(1);
            g.party[UNITS - 1] = Unit::default();
            let count = usize::try_from(g.stock_count).unwrap_or(0).min(UNITS);
            for s in &mut g.stock_list[..count] {
                if *s >= at as i32 {
                    *s -= 1;
                }
            }
            closed += 1;
        }
    }
}

/// How much of the hero's damage (percent of each summoned unit's life) a script deals, by difficulty: the easiest
/// takes 30 percent of it, normal all, the hardest three times.
fn scaled(damage: u32, difficulty: i32) -> u32 {
    match difficulty {
        0 => damage * 30 / 100,
        2 => damage * 3,
        _ => damage,
    }
}

/// Damage to the summoned units with life: `mode` 1 takes 10 percent of their life, 2 takes 50, 3 takes 50 on the
/// easiest difficulty and leaves 1 otherwise (sparing the downloadable demon), 4, 5 and 6 bring on bad statuses (also
/// taking 10 percent). Life never drops below 1. `difficulty`: the setting (0 easiest).
pub fn party_damage(g: &mut GlobalWork, mode: i32, difficulty: i32) {
    let dlc = g.stored_flag(DLC_FLAG);
    g.party.resize(UNITS, Unit::default());
    let hit = |u: &mut Unit, percent: u32, scale: bool| {
        let hp = u32::from(u.hp);
        let mut d = hp * percent / 100;
        if scale {
            d = scaled(d, difficulty);
        }
        u.hp = (hp as i32 - d.max(1) as i32).max(1) as u16;
    };
    let live = |u: &Unit| u.flag & SUMMONED != 0 && u.hp != 0;
    if matches!(mode, 1 | 4..=6) {
        for u in g.party.iter_mut().filter(|u| live(u)) {
            hit(u, 10, true);
        }
    }
    match mode {
        2 => {
            for u in g.party.iter_mut().filter(|u| live(u)) {
                hit(u, 50, true);
            }
        }
        3 => {
            for u in g.party.iter_mut().filter(|u| !(dlc && u.id == DLC_DEMON) && live(u)) {
                if difficulty == 0 {
                    hit(u, 50, false);
                } else {
                    u.hp = 1;
                }
            }
        }
        4..=6 => {
            let status = [0x40, 0x100, 0x20][(mode - 4) as usize];
            for u in g.party.iter_mut().filter(|u| live(u)) {
                bad_status(u, status);
            }
        }
        _ => {}
    }
}

/// Bring on bad status `status`: the kept-apart kind adds its bit; another kind replaces a weaker one.
pub(crate) fn bad_status(u: &mut Unit, status: u16) {
    if status == BAD_APART {
        u.bad_status |= BAD_APART;
    } else if u.bad_status & BAD_KIND < status {
        u.bad_status = (u.bad_status & !BAD_KIND) | (status & BAD_KIND);
    }
    if u.flag & SET_APART != 0 || u.flag & UNCAPPED == 0 {
        log::debug!("bad status {status:#x}: the achievement and the system's record of it are not ported");
    }
}

/// Record a unit in the compendium: a new demon gets the next entry (none past the most it holds), a recorded one is
/// written again only with `update`. With the downloadable demon on, it is recorded under the number before its own.
/// The completion flag follows the ratio. 0 for a new entry, 1 for one written again, -1 for none.
pub fn record(g: &mut GlobalWork, u: &Unit, update: bool) -> i32 {
    let id = if g.stored_flag(DLC_FLAG) && u.id == DLC_DEMON { DLC_RECORDED } else { u.id };
    let entry = Unit {
        flag: u.flag & ENTRY_FLAGS,
        id,
        hp: 0,
        mp: 0,
        bad_status: 0,
        unique: 0,
        skills: u.skills.iter().map(|&s| i32::from(s as u16)).collect(),
        ..u.clone()
    };
    let result = match g.compendium.entries.iter().position(|e| e.id == id) {
        None if g.compendium.entries.len() >= COMPENDIUM_IDS.len() - 1 => {
            log::error!("the compendium is full");
            return -1;
        }
        None => {
            g.compendium.entries.push(entry);
            0
        }
        Some(_) if !update => return -1,
        Some(i) => {
            g.compendium.entries[i] = entry;
            1
        }
    };
    if completion(g) < 100 {
        g.clear_flag(COMPLETE_FLAG);
    } else {
        g.set_flag(COMPLETE_FLAG);
    }
    result
}

/// How complete the compendium is, in percent of the demons it counts.
pub fn completion(g: &GlobalWork) -> i32 {
    let total = (COMPENDIUM_IDS.len() - COMPLETION_UNCOUNTED) as i32;
    let mut left: BTreeSet<u16> = COMPENDIUM_IDS.iter().copied().collect();
    left.remove(&COMPLETION_LEFT_OUT);
    for e in &g.compendium.entries {
        left.remove(&e.id);
    }
    for id in COMPLETION_APART {
        left.remove(&id);
    }
    (total - left.len() as i32) * 100 / total
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> GlobalWork {
        let mut g = GlobalWork::default();
        new_game(&mut g);
        g
    }

    #[test]
    fn pixie_joins_as_the_first_unique_demon() {
        let mut g = game();
        add_demon_command(&mut g, 61, 1, 1);
        let u = &g.party[FIRST_DEMON];
        assert_eq!((u.id, u.level, u.stats), (61, 2, [3, 0, 6, 4, 2, 7]));
        // Life (4 + 2) x 6, magic (6 + 2) x 3; the skills it starts with.
        assert_eq!((u.hp, u.max_hp, u.mp, u.max_mp), (36, 36, 24, 24));
        assert_eq!(u.skills, [36, 13]);
        assert_eq!(u.flag, IN_USE | SUMMONED | UNIQUE | FIRST_UNIQUE);
        assert_eq!((g.stock_count, &g.stock_list[..2]), (2, &[0, 4][..]));
        assert_eq!(g.compendium.entries.len(), 1);
        assert_eq!((find_unique(&g, 1), unique_id(&g, 1), unique_id(&g, 2)), (Some(4), 61, -1));
        keep_unique(&mut g, 1, true);
        assert_ne!(g.party[4].flag & KEPT, 0);
        // A demon already in the stock is not added again unless unique.
        add_demon_command(&mut g, 61, 1, 0);
        assert_eq!(g.stock_count, 2);
        unique_leaves(&mut g, 1);
        assert_eq!((g.stock_count, g.party[4].flag), (1, 0));
        // The compendium keeps it.
        assert_eq!(g.compendium.entries.len(), 1);
    }

    #[test]
    fn dismissed_demons_close_up() {
        let mut g = game();
        for id in [61, 62, 63] {
            add_demon_command(&mut g, id, 0, 0);
        }
        assert!(remove_demon(&mut g, 62));
        assert_eq!((g.party[4].id, g.party[5].id, g.party[6].flag), (61, 63, 0));
        assert_eq!((g.stock_count, &g.stock_list[..3]), (3, &[0, 4, 5][..]));
        // Not recorded when added with 2.
        let before = g.compendium.entries.len();
        add_demon_command(&mut g, 70, 2, 0);
        assert_eq!(g.compendium.entries.len(), before);
        assert_ne!(g.party[6].flag & SUMMONED, 0);
    }

    #[test]
    fn a_strong_digger_is_noted() {
        let mut g = game();
        for id in [61, 62, 63] {
            add_demon_command(&mut g, id, 0, 0);
        }
        for (i, strength) in [(4, 20), (5, 21), (6, 30)] {
            g.party[i].stats[0] = strength;
        }
        g.party[6].hp = 0;
        // The hero and the fallen are not asked.
        let count = digger_count(&g);
        let asked: Vec<u16> = (0..=count).map(|n| digger(&g, n, count)).collect();
        assert_eq!(asked, [61, 62, 0]);
        send_digger(&mut g, 0);
        assert!(!g.flag(DIGGER_STRONG));
        assert_eq!(digger(&g, 0, 1), 62);
        send_digger(&mut g, 0);
        assert!(g.flag(DIGGER_STRONG));
        assert_eq!((digger_count(&g), digger(&g, 0, 0)), (0, 0));
    }

    #[test]
    fn script_damage_follows_difficulty() {
        let mut g = game();
        g.party[0].hp = 100;
        party_damage(&mut g, 1, 1);
        assert_eq!(g.party[0].hp, 90);
        party_damage(&mut g, 2, 0);
        // 50 percent of 90, then 30 percent of that.
        assert_eq!(g.party[0].hp, 77);
        party_damage(&mut g, 3, 1);
        assert_eq!(g.party[0].hp, 1);
        party_damage(&mut g, 1, 2);
        assert_eq!(g.party[0].hp, 1);
        g.party[0].hp = 50;
        party_damage(&mut g, 5, 1);
        assert_eq!((g.party[0].hp, g.party[0].bad_status), (45, 0x100));
        party_damage(&mut g, 4, 1);
        assert_eq!(g.party[0].bad_status, 0x100);
    }

    #[test]
    fn completion_counts_the_listed_demons() {
        let mut g = game();
        assert_eq!(completion(&g), 0);
        add_demon_command(&mut g, 61, 0, 0);
        assert_eq!(completion(&g), 100 / 168);
        for id in 1..=207 {
            let u = Unit { id, ..Unit::default() };
            g.compendium.entries.retain(|e| e.id != id);
            g.compendium.entries.push(u);
        }
        assert_eq!(completion(&g), 100);
        record(&mut g, &Unit { id: 1, ..Unit::default() }, true);
        assert!(g.stored_flag(COMPLETE_FLAG));
    }
}
