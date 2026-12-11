//! Random encounters: the distance the party walks adds to a count, and once the count reaches a threshold drawn
//! for the area's pack, the pack's rate table may pick an encounter.

use crate::encounter_tables::{ENCOUNTERS, FIELD_PACKS, PACKS, Pack};
use crate::global::GlobalWork;
use crate::rng::Rng;

/// What the walking adds up to: the distance not yet counted (below a unit), the count, and the threshold the count
/// must reach (0: drawn at the next roll). The threshold is not saved.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counters {
    pub distance: f32,
    pub count: u16,
    pub threshold: i32,
}

/// The distance that adds to the count once.
const UNIT: f32 = 100.0;
/// What each unit adds to the count: a roll below the first value plus the second; with Riberama in effect, the
/// third and fourth.
const STEP: (u32, u16) = (3, 2);
const RIBERAMA_STEP: (u32, u16) = (7, 6);
/// The count stops growing here.
const MOST: u16 = 65000;
/// Rates are shares of this.
const SHARES: u32 = 1000;
/// The threshold: a roll below twice the base, less `LOWEST * 2`, plus `LOWEST`; the base is `BASE` less the rate
/// table's normal rate times `NORMAL_SCALE` / 100.
const BASE: i32 = 370;
const NORMAL_SCALE: i32 = 48;
const LOWEST: i32 = 16;
/// The spells in effect (global spell bits): Estoma keeps away encounters too weak for the hero, Riberama brings
/// them on sooner.
const ESTOMA: u32 = 1;
const RIBERAMA: u32 = 2;
/// The pack whose rate table is chosen for packs not in the tables.
const STAND_IN_PACK: i32 = 1;
/// An encounter's demons.
const DEMONS: usize = 11;

/// What a roll gives: the encounter, the rate table it came from and its place in that table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rolled {
    pub encounter: u16,
    pub table: u8,
    pub entry: u8,
}

impl Rolled {
    /// As one number: table in bits 24 and up, entry in 16 to 23, encounter in the low 16 bits.
    pub fn packed(self) -> i32 {
        (i32::from(self.table) << 8 | i32::from(self.entry)) << 16 | i32::from(self.encounter)
    }
}

/// The pack of area `area` (from 1) of field `field` when it is entered; None for fields past the table, which keep
/// the pack they had.
pub fn field_pack(g: &GlobalWork, field: i32, area: i32) -> Option<i32> {
    let row = FIELD_PACKS.get(usize::try_from(field).ok()?)?;
    let list = usize::from(row.flag != 0 && g.flag(row.flag));
    match usize::try_from(area).ok().and_then(|a| row.packs[list].get(a)) {
        Some(&p) => Some(i32::from(p)),
        None => {
            log::warn!("field {field} has no encounter pack for area {area}");
            Some(0)
        }
    }
}

/// Pack `id`, when it is one of the tables. Packs from 0x100 come with downloadable content, which is not ported.
fn pack(id: i32) -> Option<&'static Pack> {
    let p = usize::try_from(id).ok().and_then(|i| PACKS.get(i));
    if p.is_none() && id != 0 {
        log::warn!("encounter pack {id} is not in the tables (downloadable packs are not ported)");
    }
    p
}

/// The rate table of pack `id` in use: the moon's, when the phase shown is one of the pack's moon phases; else the
/// one the pack's two event flags pick.
fn rate_table(g: &GlobalWork, id: i32) -> usize {
    let p = pack(id).or_else(|| pack(STAND_IN_PACK)).expect("pack 1 is in the tables");
    let phase = g.moon.phase() & 0xF;
    if p.moon_phases != 0 && p.moon_phases >> phase & 1 != 0 {
        return usize::from(p.moon_table);
    }
    let on = |f: u16| usize::from(f != 0 && g.flag(i32::from(f)));
    usize::from(p.tables[on(p.flags[0]) + 2 * on(p.flags[1])])
}

/// The threshold of pack `id` (0: no encounters), drawn when there is none.
fn threshold(g: &mut GlobalWork, rng: &mut Rng, id: i32, table: usize) -> i32 {
    let Some(p) = pack(id).filter(|_| id != 0) else { return 0 };
    let rates = &p.rates[table];
    if rates.entries.iter().map(|e| u32::from(e.rate)).sum::<u32>() == 0 {
        return 0;
    }
    let c = &mut g.encounters;
    if c.threshold <= 0 {
        let base = BASE - rates.normal * NORMAL_SCALE / 100;
        c.threshold = rng.below((base * 2 - 2 * LOWEST) as u32) as i32 + LOWEST;
    }
    c.threshold
}

/// Whether encounter `n` is strong enough to come under Estoma: the hero's level is at most a quarter of itself
/// plus the demons' average level.
fn strong_enough(g: &GlobalWork, n: u16) -> bool {
    let Some(e) = ENCOUNTERS.get(usize::from(n)) else {
        log::warn!("encounter {n} is not in the tables (downloadable encounters are not ported)");
        return false;
    };
    let levels: Vec<i32> = e.demons[..DEMONS]
        .iter()
        .filter(|&&d| d != 0)
        .filter_map(|&d| crate::party_tables::DEMONS.get(usize::from(d)).map(|d| i32::from(d.level)))
        .collect();
    if levels.is_empty() {
        return false;
    }
    let average = levels.iter().sum::<i32>() / levels.len() as i32;
    let hero = g.party.first().map_or(0, |u| i32::from(u.level));
    hero <= hero / 4 + average
}

/// Start counting from nothing again, with a new threshold.
pub fn reset(g: &mut GlobalWork) {
    g.encounters = Counters::default();
}

/// Walk `length` in pack `id`'s places: an encounter, when one comes.
pub fn roll(g: &mut GlobalWork, rng: &mut Rng, id: i32, length: f32) -> Option<Rolled> {
    if id == 0 || length == 0.0 {
        return None;
    }
    let table = rate_table(g, id);
    let most = threshold(g, rng, id, table);
    if most == 0 {
        return None;
    }
    let c = &mut g.encounters;
    c.distance += length;
    if c.distance < UNIT {
        return None;
    }
    let units = (c.distance / UNIT) as i32;
    c.distance -= units as f32 * UNIT;
    let (below, plus) = if g.spells & RIBERAMA != 0 { RIBERAMA_STEP } else { STEP };
    for _ in 0..units {
        let c = &mut g.encounters;
        c.count = c.count.wrapping_add(rng.below(below) as u16).wrapping_add(plus);
    }
    let c = &mut g.encounters;
    c.count = c.count.min(MOST);
    if i32::from(c.count) < most {
        return None;
    }
    let p = pack(id)?;
    let r = rng.below(SHARES);
    let mut sum = 0;
    let (entry, e) = p.rates[table].entries.iter().enumerate().find(|(_, e)| {
        if e.encounter == 0 {
            return false;
        }
        sum += u32::from(e.rate);
        sum > r
    })?;
    if g.spells & ESTOMA != 0 && !strong_enough(g, e.encounter) {
        reset(g);
        return None;
    }
    g.encounters.threshold = 0;
    Some(Rolled { encounter: e.encounter, table: table as u8, entry: entry as u8 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolls_count_and_pick() {
        // Pack 1 uses table 0 (normal rate 140) at all times.
        let id = 1;
        assert_eq!(PACKS[1].rates[0].normal, 140);
        let mut g = GlobalWork::default();
        let mut rng = Rng::seeded(1);
        // Too short to count: the threshold is drawn all the same.
        assert_eq!(roll(&mut g, &mut rng, id, 50.0), None);
        let base = 370 - 140 * 48 / 100;
        assert!((16..base * 2 - 16).contains(&g.encounters.threshold));
        assert_eq!((g.encounters.distance, g.encounters.count), (50.0, 0));
        // Two units: 2 to 4 each.
        assert_eq!(roll(&mut g, &mut rng, id, 160.0), None);
        assert!((4..=8).contains(&g.encounters.count));
        assert!((g.encounters.distance - 10.0).abs() < 1e-4);
        // Walk on until something comes: the threshold is drawn again afterwards.
        let mut n = 0;
        let got = loop {
            n += 1;
            if let Some(r) = roll(&mut g, &mut rng, id, 100.0) {
                break r;
            }
            assert!(n < 1000);
        };
        assert_eq!(g.encounters.threshold, 0);
        let entry = PACKS[1].rates[0].entries[usize::from(got.entry)];
        assert_eq!((got.table, entry.encounter), (0, got.encounter));
        assert_eq!(got.packed() & 0xFFFF, i32::from(got.encounter));
        // Nothing for pack 0 or no movement.
        assert_eq!(roll(&mut g, &mut rng, 0, 100.0), None);
        assert_eq!(roll(&mut g, &mut rng, id, 0.0), None);
    }

    #[test]
    fn estoma_keeps_weak_encounters_away() {
        let hero = crate::global::Unit { level: 99, ..Default::default() };
        let mut g = GlobalWork { party: vec![hero], ..Default::default() };
        // Encounter 1: two demons 92.
        let level = i32::from(crate::party_tables::DEMONS[92].level);
        assert!(99 > 99 / 4 + level);
        assert!(!strong_enough(&g, 1));
        g.party[0].level = 1;
        assert!(strong_enough(&g, 1));
    }

    #[test]
    fn field_packs_by_area_and_flag() {
        let mut g = GlobalWork::default();
        // Field 19 switches lists with its flag.
        let row = &FIELD_PACKS[19];
        assert_eq!(field_pack(&g, 19, 1), Some(i32::from(row.packs[0][1])));
        g.set_flag(row.flag);
        assert_eq!(field_pack(&g, 19, 1), Some(i32::from(row.packs[1][1])));
        assert_eq!(field_pack(&g, 46, 1), None);
    }
}
