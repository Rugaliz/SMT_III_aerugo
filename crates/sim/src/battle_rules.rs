//! Battle rules: whether an action hits, critical hits, the damage of the attack and of damage skills, affinities
//! and what they do to damage and press turns, skill costs, and units falling.
//!
//! All arithmetic follows the original's: single-precision floats where it uses them, truncation toward zero, and
//! the same random draws in the same order on the shared generator.

pub use crate::battle_rule_tables::SkillRule;
use crate::battle_rule_tables::{
    AFFINITY_ROWS, DEMON_RULES, MAGATAMA_ROWS, SKILL_ATTRS, SKILL_RULES, SPECIAL_VALUES,
};
use crate::battle_turns::Outcome;
use crate::global::Unit;
use crate::party;
use crate::rng::Rng;

/// Battle places: the player's side holds the first four.
pub const PLACES: usize = 16;
const PLAYER_PLACES: usize = 4;

/// Bad statuses (one kind at a time, in the low twelve bits).
pub const SHOCK: u16 = 0x1;
pub const FREEZE: u16 = 0x2;
pub const SLEEP: u16 = 0x4;
pub const PANIC: u16 = 0x8;
pub const BIND: u16 = 0x10;
pub const CLOSE: u16 = 0x20;
pub const POISON: u16 = 0x40;
pub const CHARM: u16 = 0x80;
pub const PARALYZE: u16 = 0x100;
pub const FLY: u16 = 0x200;
pub const STONE: u16 = 0x400;
pub const DEAD: u16 = 0x800;
/// What Root of Evil may do instead of a status: take a share of the life.
const LOSES_HALF: u16 = 0x1000;
const LOSES_QUARTERS: u16 = 0x2000;
const LOSES_TENTHS: u16 = 0x4000;
pub const ROOT_OF_EVIL: usize = 0x110;
const STATUS_KIND: u16 = 0xFFF;
/// Statuses a target can't dodge in.
const HELPLESS: [u16; 6] = [SHOCK, FREEZE, SLEEP, BIND, PARALYZE, STONE];

/// Unit state bits: the hero; a unit of the demon table (the enemies).
const HERO: u32 = 4;
const ENEMY: u32 = 0x20;

/// Demon table flags: hit classes (high and low), can't fall, pays no life and no magic for skills, misses count as
/// "no effect".
const CLASS_HIGH: u32 = 0x40;
const CLASS_LOW: u32 = 0x80;
const UNDYING: u32 = 0x100;
const FREE_HP: u32 = 0x200;
const FREE_MP: u32 = 0x400;
const NO_EFFECT_MISS: u32 = 0x800;

/// Fighter bits: always lands critical hits; out of the fight (takes no hits).
const ALWAYS_CRITICAL: u32 = 0x100;
const OUT: u32 = 0x20;
/// Fighter state bits: the left value of the target asks for a softer (easiest) or certain (hard) critical.
const CRITICAL_SHIFT: u32 = 0x2000;
/// Bits a fighter takes on when it falls.
const FALLEN: u32 = 0x30;
/// A fighter returned while still in the field's party: the unit is cleared.
const RETURN_CLEARS: u32 = 2;
/// The unit state bit of a summoned demon.
const SUMMONED: u32 = 2;

/// Battle state bits: every action is repelled; every action hits; an encounter variant that blocks enemies' skills;
/// damage is not taken from life.
const ALL_REPELLED: u32 = 1 << 30;
const ALL_HIT: u32 = 1 << 27;
pub const STAGED: u32 = 0x400;
/// How a skill falls on a copy.
pub const COPY_STRUCK: u8 = 0xB;
const NO_HP_LOSS: u32 = 0x20000;
/// The battle state bit and encounter the first melody skill needs.
const MELODY_STATE: u32 = 1;
const MELODY_ENCOUNTER: i32 = 0x408;

/// Counters (buffs and guards) per fighter, and the ones used here.
pub const COUNTERS: usize = 20;
pub const ATTACK_UP: usize = 4;
pub const MAGIC_UP: usize = 5;
pub const EVASION_UP: usize = 6;
pub const DEFENCE_UP: usize = 7;
pub const ACCURACY_UP: usize = 8;
pub const NULL_ICE: usize = 9;
pub const NULL_FIRE: usize = 0xA;
pub const NULL_DARK: usize = 0xB;
pub const NULL_LIGHT: usize = 0xC;
pub const REPEL_MAGIC: usize = 0xD;
pub const REPEL_PHYSICAL: usize = 0xE;
pub const CHARGE: usize = 0xF;
pub const ROW_OVERRIDE: usize = 0x13;
/// What charge multiplies the attack rate by.
const CHARGE_RATE: f32 = 2.5;
/// The demon whose counters follow the moon's age.
const MOON_DEMON: u16 = 0x125;

/// Attributes (columns of the affinity rows).
pub const PHYS: i32 = 0;
pub const FIRE: i32 = 1;
pub const ICE: i32 = 2;
pub const ELEC: i32 = 3;
pub const FORCE: i32 = 4;
pub const ALMIGHTY: i32 = 5;
pub const LIGHT: i32 = 6;
pub const DARK: i32 = 7;
pub const MIND: i32 = 10;
pub const SELF_DESTRUCT: i32 = 11;
pub const TALK: i32 = 12;
/// The last attribute support skills use.
pub const SUPPORT: i32 = 14;

/// Affinity value bits.
pub const PERCENT: u32 = 0xFFFF;
pub const NULL: u32 = 0x10000;
pub const REPEL: u32 = 0x20000;
pub const DRAIN: u32 = 0x40000;
pub const WEAK: u32 = 0x8000_0000;
/// The bits that block a repelled action on its user.
pub const BLOCKS: u32 = NULL | REPEL | DRAIN;
/// Affinity bit: statuses of this attribute never take.
const STATUS_PROOF: u32 = 0x10_0000;
/// Support bits: a target's raised counters fall back, or its lowered ones.
const CLEAR_RAISES: u32 = 0x400;
const CLEAR_DROPS: u32 = 0x4_0000;

/// Affinity rows: petrified units, flying units; downloadable rows (not ported).
const STONE_ROW: usize = 0xF6;
const FLY_ROW: usize = 0xF7;
const DLC_ROWS: std::ops::Range<usize> = 0x1C0..0x1E0;
/// On the easiest difficulty, an enemy's resistance of at most this percent becomes `EASY_RESIST`.
const EASY_RESIST_MOST: u32 = 50;
const EASY_RESIST: u32 = 75;

/// Skills: Pierce, Son's Oath, Might, Bright Might, Dark Might; the attribute boosts (Fire Boost is `BOOST + 1`), the
/// nulls, drains and repels (`+ attribute`, Light on: `NULL_LIGHT_SKILL + attribute - 6`), and the halving "Anti"
/// skills.
const PIERCE: i32 = 0x165;
const SONS_OATH: i32 = 0x169;
const MIGHT: i32 = 299;
const BRIGHT_MIGHT: i32 = 300;
const DARK_MIGHT: i32 = 301;
const BOOST: i32 = 0x134;
const NULL_SKILL: i32 = 0x143;
const DRAIN_SKILL: i32 = 0x14D;
const REPEL_SKILL: i32 = 0x152;
const NULL_LIGHT_SKILL: i32 = 0x148;
const ANTI_SKILL: i32 = 0x139;
const ANTI_LIGHT_SKILL: i32 = 0x13E;
/// What boosts and Son's Oath multiply the rate by.
const BOOST_RATE: f32 = 1.5;
/// The melodies (they never touch an enemy in the wrong battle).
pub const HOLY_MELODY: usize = 0x9E;
pub const EVIL_MELODY: usize = 0x9F;
/// Skills whose fail value is `HARDEST_FAIL` on the hardest difficulty.
const HARDEST_FAIL_SKILLS: [usize; 6] = [0x83, 0x8F, 0x90, 0x93, 0xA0, 0xA3];
const HARDEST_FAIL: i32 = 30;
/// Special values: Might's critical factor (percent), the first "Anti" halving percent.
const MIGHT_VALUE: usize = 0xB;
const ANTI_VALUE: usize = 0x19;

/// Skill kinds: physical, magic.
const PHYSICAL: u8 = 0;
const MAGIC: u8 = 1;
/// Damage kinds: attack formulas (plain, capped by the target's most life, split over the hits), fixed (and capped),
/// percent of current or most life, leave a set amount.
const HP_ATTACK: u8 = 1;
const HP_ATTACK_CAPPED: u8 = 0xC;
const HP_ATTACK_SPLIT: u8 = 0xE;
const HP_FIXED: u8 = 4;
const HP_FIXED_CAPPED: u8 = 0xD;
const HP_OF_CURRENT: u8 = 8;
const HP_OF_MOST: u8 = 10;
const HP_LEAVE: u8 = 3;
/// Damage kinds whose formula is not ported (most-life based, other percentages, random).
/// Endure and its like, and the fighter bit of one who held out already.
pub const ENDURE: [i32; 2] = [0x159, 0x168];
const HELD_OUT: u32 = HELD_OUT_NOW << 1;
pub const HELD_OUT_NOW: u32 = 0x200;
/// Magic change kinds: attacks (whole, draining, split between the hits), an amount given, a share of the most given.
const MP_NONE: u8 = 0;
const MP_ATTACK: u8 = 1;
const MP_GIVE: u8 = 5;
const MP_GIVE_OF_MOST: u8 = 0xB;
const MP_DRAIN: u8 = 0xC;
const MP_ATTACK_SPLIT: u8 = 0xE;
/// Life and magic kinds whose user gains what they take.
const DRAINS: [u8; 2] = [0xC, 0xD];
/// The least chance of 100 that a stone unit shatters.
const SHATTER_LEAST: i32 = 20;
const HP_NOT_PORTED: [u8; 2] = [7, 9];
/// Life given: an amount, and up to an amount (one draw).
const HP_GIVE: u8 = 5;
const HP_GIVE_UP_TO: u8 = 0xF;
const HP_HEAL: u8 = 2;
const HP_HEAL_OF_MOST: u8 = 11;
const HP_BY_LIFE: u8 = 6;
/// Accuracy meaning "always hits".
const SURE_HIT: u8 = 0xFF;
/// Skill bit: usable whatever it costs.
const COST_FREE: u16 = 4;
/// Cost kinds: percent of most life, magic.
const COST_HP: u8 = 1;
const COST_MP: u8 = 2;

/// Stats: strength, magic, agility, luck.
const STRENGTH: usize = 0;
const MAGIC_STAT: usize = 2;
const AGILITY: usize = 4;
const LUCK: usize = 5;
const VITALITY: usize = 3;

/// Difficulties: the easiest, normal, hard, the hardest.
const EASIEST: i32 = 0;
const NORMAL: i32 = 1;
const HARD: i32 = 2;
const HARDEST: i32 = 3;

/// What an action's rules depend on besides the two fighters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Battle {
    /// The difficulty setting (0 easiest .. 3 hardest).
    pub difficulty: i32,
    /// The moon's age (0 new .. 8 full).
    pub moon_age: i32,
    /// The story event that makes enemies hit harder on the hardest difficulty.
    pub hardest_event: bool,
    /// Battle state bits.
    pub state: u32,
    /// The encounter number.
    pub encounter: i32,
    /// How many enemies there are.
    pub enemies: i32,
    /// The attribute of the acting unit's own attack (0 for nearly all; a few demons strike with an element).
    pub own_attribute: i32,
}

/// One fighter in an action: its place, unit, counters, its affinity row as it entered (see `entry_affinities`), its
/// fighter and state bits and its life as the action counts it.
#[derive(Clone, Debug)]
pub struct Fighter<'a> {
    pub place: usize,
    pub unit: &'a Unit,
    pub counters: [i16; COUNTERS],
    pub affinities: [u32; 16],
    pub bits: u32,
    pub state: u32,
    pub hp: i32,
    /// A copy of the real one.
    pub copy: bool,
}

impl<'a> Fighter<'a> {
    /// A fighter with no counters or bits, affinities as `entry_affinities` gives them.
    pub fn new(place: usize, unit: &'a Unit, magatama: Option<usize>, difficulty: i32) -> Self {
        Self {
            place,
            unit,
            counters: [0; COUNTERS],
            affinities: entry_affinities(unit, magatama, difficulty),
            bits: 0,
            state: 0,
            hp: i32::from(unit.hp),
            copy: false,
        }
    }
}

/// A unit's own affinity to `attr`, whatever its counters and skills: the hero's as without a magatama.
pub fn plain_affinity(u: &Unit, attr: i32, difficulty: i32) -> u32 {
    let a = attr as usize;
    if status(u) == STONE {
        return table_affinity(STONE_ROW, a, u.flag, difficulty);
    }
    entry_affinities(u, None, difficulty)[a]
}

/// The rules of skill `skill` (0: the normal attack), if it has them.
pub fn rule(skill: usize) -> Option<&'static SkillRule> {
    SKILL_RULES.get(skill)
}

/// The skills that strike with the user's own attack.
const BY_OWN_ATTACK: std::ops::RangeInclusive<i32> = 0xA4..=0xA7;

fn attr_of(b: &Battle, skill: i32) -> i32 {
    if skill == 0 || BY_OWN_ATTACK.contains(&skill) {
        return b.own_attribute;
    }
    usize::try_from(skill).ok().and_then(|s| SKILL_ATTRS.get(s)).map_or(-1, |&a| i32::from(a))
}

fn status(u: &Unit) -> u16 {
    u.bad_status & STATUS_KIND
}

fn enemy(u: &Unit) -> bool {
    u.flag & ENEMY != 0
}

fn owns(f: &Fighter, skill: i32) -> bool {
    party::has_skill(f.unit, skill)
}

/// The demon table's flags and affinity row for a unit.
fn demon(u: &Unit) -> (u32, i16) {
    DEMON_RULES.get(usize::from(u.id)).copied().unwrap_or(DEMON_RULES[0])
}

fn player_side(place: usize) -> bool {
    place < PLAYER_PLACES
}

/// Whether two places are on the same side.
pub fn friends(a: usize, b: usize) -> bool {
    player_side(a) == player_side(b)
}

/// What a counter makes of a rate: each step up adds a quarter, each step down takes an eighth; on evasion and
/// defence (counters of the target) the other way round. The moon demon's counters move with the moon's age. Charge
/// multiplies the attack rate by 2.5.
pub fn counter_rate(b: &Battle, f: &Fighter, kind: usize) -> f32 {
    let mut c = i32::from(f.counters[kind]);
    if f.unit.id == MOON_DEMON {
        c += (b.moon_age - 4) / 2;
    }
    let k = match (kind == EVASION_UP || kind == DEFENCE_UP, c.signum()) {
        (true, 1) => -c,
        (true, -1) => -2 * c,
        (false, 1) => 2 * c,
        _ => c,
    };
    let mut rate = if c == 0 { 1.0 } else { (k as f32 + 8.0) * 0.125 };
    if kind == ATTACK_UP && f.counters[CHARGE] > 0 {
        rate *= CHARGE_RATE;
    }
    rate
}

/// An affinity row's value for attribute `attr`. On the easiest difficulty, an enemy's resistance (1 to 50 percent)
/// becomes 75 percent.
pub fn table_affinity(row: usize, attr: usize, unit_flag: u32, difficulty: i32) -> u32 {
    let row = if row >= AFFINITY_ROWS.len() {
        if DLC_ROWS.contains(&row) {
            log::warn!("affinity row {row:#x}: downloadable data is not ported; row 0 is used");
        } else {
            log::warn!("affinity row {row:#x} out of range; row 0 is used");
        }
        0
    } else {
        row
    };
    let mut v = AFFINITY_ROWS[row].get(attr).copied().unwrap_or(0);
    if difficulty == EASIEST
        && unit_flag & ENEMY != 0
        && v != 0
        && (1..=EASY_RESIST_MOST).contains(&(v & PERCENT))
    {
        v = (v & !PERCENT) + EASY_RESIST;
    }
    v
}

/// The number of a unit's affinity row (and of the text that tells of it).
pub fn affinity_row(u: &Unit) -> i32 {
    demon(u).1.into()
}

/// The number of the affinity row that holds for a unit now.
pub fn affinity_in_force(u: &Unit, counters: &[i16; COUNTERS]) -> i32 {
    match (status(u), counters[ROW_OVERRIDE]) {
        (FLY, _) => FLY_ROW as i32,
        (STONE, _) => STONE_ROW as i32,
        (_, row @ 1..) => row.into(),
        _ if u.flag & HERO != 0 => 0,
        _ => affinity_row(u),
    }
}

/// A unit's own affinity: its demon's row (the hero: row 0), the petrified row when petrified.
fn unit_affinity(u: &Unit, attr: usize, difficulty: i32) -> u32 {
    let row = if u.flag & HERO != 0 { 0 } else { usize::try_from(demon(u).1).unwrap_or(0) };
    let row = if status(u) == STONE { STONE_ROW } else { row };
    table_affinity(row, attr, u.flag, difficulty)
}

/// The affinities a unit enters a battle with: the hero's from the equipped magatama (by number) when it has a row,
/// otherwise the unit's own.
pub fn entry_affinities(u: &Unit, magatama: Option<usize>, difficulty: i32) -> [u32; 16] {
    let hearts = magatama.and_then(|m| MAGATAMA_ROWS.get(m)).map_or(0, |&r| usize::from(r));
    std::array::from_fn(|attr| {
        if u.flag & HERO != 0 && hearts != 0 {
            table_affinity(hearts, attr, u.flag, difficulty)
        } else {
            unit_affinity(u, attr, difficulty)
        }
    })
}

/// A fighter's affinity to attribute `attr` against skill `skill` (-1: none): the entry row (or the overriding row,
/// flying, petrified), the guard counters, the repel counters, and the null, drain, repel and "Anti" skills it owns.
pub fn affinity(b: &Battle, skill: i32, f: &Fighter, attr: i32) -> u32 {
    if attr < 0 {
        return 0;
    }
    if attr >= TALK {
        return 100;
    }
    let a = attr as usize;
    let u = f.unit;
    let mut v = f.affinities[a];
    if f.counters[ROW_OVERRIDE] > 0 {
        v = table_affinity(f.counters[ROW_OVERRIDE] as usize, a, u.flag, b.difficulty);
    }
    if status(u) == FLY {
        v = table_affinity(FLY_ROW, a, u.flag, b.difficulty);
    }
    if status(u) == STONE {
        v = table_affinity(STONE_ROW, a, u.flag, b.difficulty);
    }
    let guard = match attr {
        FIRE => Some(NULL_FIRE),
        ICE => Some(NULL_ICE),
        LIGHT => Some(NULL_LIGHT),
        DARK => Some(NULL_DARK),
        _ => None,
    };
    if guard.is_some_and(|g| f.counters[g] > 0) {
        v |= NULL;
    }
    if skill >= 0 && attr != ALMIGHTY && attr != SELF_DESTRUCT {
        let kind = rule(skill as usize).map(|r| r.kind);
        if (kind == Some(PHYSICAL) && f.counters[REPEL_PHYSICAL] > 0)
            || (kind == Some(MAGIC) && f.counters[REPEL_MAGIC] > 0)
        {
            v |= REPEL;
        }
    }
    let anti = match attr {
        PHYS..=FORCE => {
            if owns(f, NULL_SKILL + attr) {
                v |= NULL;
            }
            if owns(f, DRAIN_SKILL + attr) {
                v |= DRAIN;
            }
            if owns(f, REPEL_SKILL + attr) {
                v |= REPEL;
            }
            Some((ANTI_SKILL + attr, a))
        }
        LIGHT..=MIND => {
            if owns(f, NULL_LIGHT_SKILL + attr - LIGHT) {
                v |= NULL;
            }
            Some((ANTI_LIGHT_SKILL + attr - LIGHT, a - 1))
        }
        _ => None,
    };
    if let Some((anti_skill, idx)) = anti
        && owns(f, anti_skill)
    {
        let p = SPECIAL_VALUES[ANTI_VALUE + idx] as u32 * (v & PERCENT) / 100;
        v = (v & !PERCENT) | p;
    }
    v
}

fn pierces(s: &Fighter, r: &SkillRule) -> bool {
    r.kind == PHYSICAL && (owns(s, PIERCE) || owns(s, SONS_OATH))
}

/// The damage rate affinity gives skill `skill` from `s` on `d`: the percent (repel and drain at 100; a frozen
/// target or Pierce lift resistance to 100 against physical skills), times 1.5 for Son's Oath or the attribute's
/// boost.
pub fn affinity_rate(b: &Battle, skill: usize, s: &Fighter, d: &Fighter) -> f32 {
    let attr = attr_of(b, skill as i32);
    let physical = rule(skill).is_some_and(|r| r.kind == PHYSICAL);
    let mut rate = 1.0;
    if !(attr == -1 || (TALK..=SUPPORT).contains(&attr)) {
        let v = affinity(b, skill as i32, d, attr);
        let mut p = v & PERCENT;
        if v & (REPEL | DRAIN) != 0 && p == 0 {
            p = 100;
        }
        if status(d.unit) == FREEZE && physical && p < 100 {
            p = 100;
        }
        if rule(skill).is_some_and(|r| pierces(s, r)) && p < 100 {
            p = 100;
        }
        rate = p as f32 * 0.01;
    }
    if owns(s, SONS_OATH) || ((FIRE..=FORCE).contains(&attr) && owns(s, BOOST + attr)) {
        rate *= BOOST_RATE;
    }
    rate
}

/// The attribute of a skill.
pub fn attribute(b: &Battle, skill: usize) -> i32 {
    attr_of(b, skill as i32)
}

/// Whether the user's skill goes through what would lessen a physical skill on the target.
pub fn pierced(b: &Battle, skill: usize, s: &Fighter, d: &Fighter) -> bool {
    let attr = attr_of(b, skill as i32);
    let through = rule(skill).is_some_and(|r| pierces(s, r));
    if !through || attr == -1 || (TALK..=SUPPORT).contains(&attr) {
        return false;
    }
    let v = affinity(b, skill as i32, d, attr);
    let frozen = status(d.unit) == FREEZE;
    if b.difficulty != HARDEST && !frozen && v & REPEL == 0 && v & (DRAIN | NULL) != 0 {
        return true;
    }
    let p = if v & (REPEL | DRAIN) != 0 && v & PERCENT == 0 { 100 } else { v & PERCENT };
    !frozen && p < 100
}

/// Skills whose supports may all be at their limit already.
fn has_limit(skill: usize) -> bool {
    matches!(skill, 0x34..=0x36 | 0x40..=0x43 | 0xCB..=0xCE | 0x109 | 0x114)
}

/// Whether every support skill `skill` changes is at its limit for all its targets.
pub fn at_limit(skill: usize, targets: &[&[i16; COUNTERS]]) -> bool {
    let Some(r) = rule(skill).filter(|_| has_limit(skill) && !targets.is_empty()) else { return false };
    targets.iter().all(|t| {
        let mut c = **t;
        add_support(&mut c, r.support, r.support_steps);
        c == **t
    })
}

/// How a skill fell on one target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Hit,
    Repel,
    Drain,
    Null,
    /// The target dodged (the hit roll failed).
    Evaded,
    /// No effect.
    Missed,
    /// A skill with its own handling (summon, analyse, escape, ...): its handler number.
    Special(u8),
}

/// The fail value of a skill (some have a higher one on the hardest difficulty).
pub fn fail_value(b: &Battle, skill: usize, r: &SkillRule) -> i32 {
    if b.difficulty == HARDEST && HARDEST_FAIL_SKILLS.contains(&skill) {
        HARDEST_FAIL
    } else {
        i32::from(r.fail)
    }
}

/// Agility against level: (agility / (level / 5 + 3)) x 100.
fn agility_rank(u: &Unit) -> i32 {
    party::stat(u, AGILITY) / (i32::from(u.level) / 5 + 3) * 100
}

/// The hit class of a target: 0 low, 1 the hero and most demons, 2 high.
fn hit_class(u: &Unit) -> i32 {
    if u.flag & HERO != 0 {
        return 1;
    }
    let f = demon(u).0;
    if f & CLASS_HIGH != 0 {
        2
    } else if f & CLASS_LOW != 0 {
        0
    } else {
        1
    }
}

/// The chance (0 to 100) skill `skill` hits `d`, for physical and magic skills that roll at all.
pub fn hit_chance(b: &Battle, skill: usize, s: &Fighter, d: &Fighter) -> Option<i32> {
    let r = rule(skill)?;
    if r.accuracy == SURE_HIT || !(r.kind == PHYSICAL || r.kind == MAGIC) {
        return None;
    }
    let mut base = f32::from(r.accuracy) * 0.01;
    if (b.difficulty == EASIEST || b.difficulty == NORMAL)
        && r.hp_kind == HP_LEAVE
        && r.power == 1
        && !enemy(d.unit)
    {
        base *= 0.7;
    }
    if b.difficulty == EASIEST {
        if enemy(d.unit) {
            base *= 2.5;
        } else if enemy(s.unit) {
            base *= 0.4;
        } else {
            base *= 0.25;
        }
    } else if b.difficulty == NORMAL && !enemy(d.unit) {
        base *= 0.7;
    }
    let (up, dodge_up) = (counter_rate(b, s, ACCURACY_UP), counter_rate(b, d, EVASION_UP));
    let h = if r.kind == PHYSICAL {
        let fail = fail_value(b, skill, r);
        ((100 - fail) as f32 + (agility_rank(s.unit) - agility_rank(d.unit)) as f32 * 0.0625)
            * up
            * dodge_up
            * base
    } else {
        let (su, du) = (s.unit, d.unit);
        let dodge = (party::stat(du, LUCK) + 10) as f64
            + (f64::from(du.level) + (party::stat(du, AGILITY) + 5) as f64 * 1.5);
        let dodge = dodge as i32;
        let aim =
            (party::stat(su, LUCK) + 5) / 2 + i32::from(su.level) + party::stat(su, MAGIC_STAT) * 2 + 15;
        let k = if enemy(su) { 95.0 } else { 100.0 };
        ((100 - dodge * 100 / aim) as f32 * 0.5 + k) * up * dodge_up * base
    };
    let mut h = h.clamp(1.0, 100.0);
    if status(s.unit) == PARALYZE {
        h *= 0.25;
    }
    Some(h as i32)
}

/// The hit roll of skill `skill` (0: the attack) from `s` on `d`: one per target. Draws `below(100)` only when the
/// skill rolls.
pub fn hit_roll(b: &Battle, skill: usize, s: &Fighter, d: &Fighter, rng: &mut Rng) -> Hit {
    let Some(r) = rule(skill) else {
        log::warn!("skill {skill}: no rules");
        return Hit::Missed;
    };
    match r.program {
        1 => return Hit::Special(7),
        2 | 3 => return Hit::Special(6),
        4 => return Hit::Special(8),
        5 => return Hit::Special(9),
        7 => return Hit::Special(10),
        0xC..=0xE => return Hit::Special(r.program),
        _ => {}
    }
    if b.state & ALL_REPELLED != 0 {
        return Hit::Repel;
    }
    if b.state & ALL_HIT != 0 {
        return Hit::Hit;
    }
    let melody = (skill == HOLY_MELODY && b.state & MELODY_STATE != 0 && b.encounter == MELODY_ENCOUNTER)
        || (skill == EVIL_MELODY && b.state & MELODY_STATE == 0);
    if melody && enemy(d.unit) {
        return Hit::Missed;
    }
    let attr = attr_of(b, skill as i32);
    if !(attr == -1 || (TALK..=SUPPORT).contains(&attr)) {
        let mut v = affinity(b, skill as i32, d, attr);
        if status(d.unit) == FREEZE && r.kind == PHYSICAL {
            v = 0;
        }
        if v & REPEL != 0 {
            return Hit::Repel;
        }
        if !(b.difficulty != HARDEST && pierces(s, r)) {
            if v & DRAIN != 0 {
                return Hit::Drain;
            }
            if v & NULL != 0 {
                return Hit::Null;
            }
        }
    }
    if b.state & STAGED != 0 && enemy(d.unit) {
        if r.target_kind == 0 {
            if d.copy {
                return Hit::Special(COPY_STRUCK);
            }
        } else if attr != SUPPORT && b.enemies != 1 {
            return Hit::Missed;
        }
    }
    if (r.program == 6 && status(d.unit) != SLEEP) || (r.program == 0xF && status(d.unit) != POISON) {
        return Hit::Missed;
    }
    if HELPLESS.contains(&status(d.unit)) {
        return Hit::Hit;
    }
    let c = hit_class(d.unit);
    let h = r.hit_classes;
    if !(h & 1 != 0 || (h & 2 != 0 && c == 0) || (h & 4 != 0 && c == 1) || (h & 8 != 0 && c == 2)) {
        return Hit::Missed;
    }
    let Some(chance) = hit_chance(b, skill, s, d) else { return Hit::Hit };
    if rng.below(100) as i32 >= chance {
        if demon(d.unit).0 & NO_EFFECT_MISS != 0 { Hit::Missed } else { Hit::Evaded }
    } else {
        Hit::Hit
    }
}

/// Whether a hit is critical, hits a weakness, or neither.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Strike {
    #[default]
    Normal,
    Critical,
    Weak,
}

/// A strike and the skill that made it critical, if one did (Might, Bright Might, Dark Might).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StrikeRoll {
    pub strike: Strike,
    pub by_skill: Option<i32>,
}

/// The critical roll of skill `skill` from `s` on `d`. Weaknesses are never critical. Draws `below(100)` only for
/// physical skills that get that far.
pub fn critical_roll(b: &Battle, skill: usize, s: &Fighter, d: &Fighter, rng: &mut Rng) -> StrikeRoll {
    let none = StrikeRoll::default();
    let attr = attr_of(b, skill as i32);
    let Some(r) = rule(skill) else { return none };
    if attr == -1 || attr >= TALK {
        return none;
    }
    let v = affinity(b, skill as i32, d, attr);
    if skill == 0 {
        if owns(s, BRIGHT_MIGHT) && b.moon_age == 8 {
            return StrikeRoll { strike: Strike::Critical, by_skill: Some(BRIGHT_MIGHT) };
        }
        if owns(s, DARK_MIGHT) && b.moon_age == 0 {
            return StrikeRoll { strike: Strike::Critical, by_skill: Some(DARK_MIGHT) };
        }
    }
    if v & WEAK != 0 {
        return StrikeRoll { strike: Strike::Weak, by_skill: None };
    }
    if s.bits & ALWAYS_CRITICAL != 0 {
        return StrikeRoll { strike: Strike::Critical, by_skill: None };
    }
    let mut factor: f32 = match status(d.unit) {
        SHOCK | FREEZE => 100.0,
        SLEEP | BIND => 8.0,
        _ => 1.0,
    };
    if d.state & CRITICAL_SHIFT != 0 {
        if b.difficulty == EASIEST {
            factor *= 0.7;
        } else if b.difficulty == HARD || b.difficulty == HARDEST {
            factor = 100.0;
        }
    }
    let might = skill == 0 && owns(s, MIGHT);
    if might {
        factor *= SPECIAL_VALUES[MIGHT_VALUE] as f32 / 100.0;
    }
    if r.kind != PHYSICAL {
        return none;
    }
    let fail = (100 - fail_value(b, skill, r)) as f32;
    let z = (fail + (agility_rank(s.unit) - agility_rank(d.unit)) as f32 * 0.0625).max(50.0);
    let p = (z / fail * f32::from(r.critical) * factor) as i32;
    if (rng.below(100) as i32) < p {
        StrikeRoll { strike: Strike::Critical, by_skill: might.then_some(MIGHT) }
    } else {
        none
    }
}

/// A critical hit's rate. The factor is as the original's older code has it; its later code could not be read.
pub fn critical_rate(rate: f32) -> f32 {
    rate * 1.5
}

/// The damage of a physical skill whose strength is its user's most life.
pub fn life_base(b: &Battle, s: &Fighter, d: &Fighter, power: i32) -> i32 {
    let mut v = if !enemy(s.unit) {
        f32::from(s.unit.max_hp) / 69.6 * power as f32 * 0.8
    } else {
        // An enemy's own most life does not count: what its level and vitality would give does.
        let l = i32::from(s.unit.level);
        let life = (party::stat(s.unit, VITALITY) + l) * 6;
        let v = life as f32 / 69.6 * power as f32 * 0.6 - 50.0 / (l + 10) as f32;
        if b.difficulty == HARD || (b.difficulty == HARDEST && b.hardest_event) { v * 1.34 } else { v }
    };
    v = v * counter_rate(b, s, ATTACK_UP) * counter_rate(b, d, DEFENCE_UP);
    v as i32
}

/// What a healing spell gives back (a draw).
fn heal_base(b: &Battle, s: &Fighter, power: i32, rng: &mut Rng) -> i32 {
    let rate = counter_rate(b, s, MAGIC_UP);
    let x = i32::from(s.unit.level) + rng.below(8) as i32 + party::stat(s.unit, MAGIC_STAT) * 4;
    (x as f32 / 10.0 * power as f32 * rate) as i32
}

/// A support skill's effect on a fighter's counters: steps up or down, guards, and clearing raises or drops.
pub fn add_support(counters: &mut [i16; COUNTERS], support: u32, steps: u8) {
    let n = i16::from(steps);
    let ups = [ATTACK_UP, MAGIC_UP, EVASION_UP, DEFENCE_UP, ACCURACY_UP];
    for (i, k) in ups.into_iter().enumerate() {
        for (bit, by) in [(2 * i, n), (2 * i + 1, -n)] {
            if support & 1 << bit != 0 {
                counters[k] = (counters[k] + by).clamp(-4, 4);
            }
        }
    }
    let guards = [NULL_ICE, NULL_FIRE, NULL_DARK, NULL_LIGHT, REPEL_MAGIC, REPEL_PHYSICAL];
    for (k, bit) in guards.into_iter().zip(12..).chain([(CHARGE, 24)]) {
        if support & 1 << bit != 0 {
            counters[k] = (counters[k] + n).clamp(0, 1);
        }
    }
    for k in ups {
        if (support & CLEAR_RAISES != 0 && counters[k] > 0) || (support & CLEAR_DROPS != 0 && counters[k] < 0)
        {
            counters[k] = 0;
        }
    }
}

/// The physical damage of `s` with power `power` (skill 0: the attack) on `d`. No weapon or defence stat enters it:
/// the target's only defence is its defence counter.
pub fn physical_base(b: &Battle, skill: usize, s: &Fighter, d: &Fighter, power: i32) -> i32 {
    let l = i32::from(s.unit.level);
    let p = party::stat(s.unit, STRENGTH);
    let mut base = if !enemy(s.unit) {
        if skill == 0 {
            (2 * p + 2 * l) as f32 * 1.33 * 0.8
        } else {
            ((2 * l + 2 * p) * power) as f32 / 23.2 * 0.8
        }
    } else {
        let (scaled, cut) = if skill == 0 {
            ((2 * l + 2 * p) as f32 * 1.33 * 0.6, 48 / (l as u32 + 10))
        } else {
            (((2 * l + 2 * p) * power) as f32 / 23.2 * 0.6, 50 / (l as u32 + 10))
        };
        let mut v = scaled - cut as f32;
        if b.difficulty == HARD || (b.difficulty == HARDEST && b.hardest_event) {
            v *= 1.34;
        }
        v
    };
    base = base * counter_rate(b, s, ATTACK_UP) * counter_rate(b, d, DEFENCE_UP);
    base as i32
}

/// The magic damage of `s` with skill `r` and power `power` on `d`. Above level 100, the player's side gets the best
/// value of the levels from 100 up (not on the hardest difficulty).
pub fn magic_base(b: &Battle, r: &SkillRule, s: &Fighter, d: &Fighter, power: i32) -> i32 {
    let m = party::stat(s.unit, MAGIC_STAT) as f32;
    let at = |l: i32| {
        let mut base = (l * power * 2) as f32 / 21.0 + f32::from(r.magic_base);
        if base > f32::from(r.magic_limit) {
            base = f32::from(r.magic_limit);
        }
        let lc = l.min(160) as f32;
        ((m - (lc / 5.0 + 4.0)) * 2.5 * (base / 100.0) + base) * 0.8
    };
    let l = i32::from(s.unit.level);
    let mut v = at(l);
    if b.difficulty != HARDEST && !enemy(s.unit) && l > 100 {
        for i in 100..l {
            v = v.max(at(i));
        }
    }
    if enemy(s.unit) {
        v = v * 0.75 - 50.0 / (l + 10) as f32;
        if b.difficulty == HARD || (b.difficulty == HARDEST && b.hardest_event) {
            v *= 1.34;
        }
    }
    (v * counter_rate(b, s, MAGIC_UP) * counter_rate(b, d, DEFENCE_UP)) as i32
}

/// The variance on a damage value from one draw `r` in [0, 1): +-5 percent for physical damage, +-10 for magic.
pub fn vary(damage: i32, r: f32, physical: bool) -> i32 {
    let spread = if physical { 0.05 } else { 0.1 };
    let m = ((r - 0.5) + (r - 0.5)) * spread;
    (m * damage as f32 + damage as f32) as i32
}

/// The life damage of one hit of skill `skill` from `s` on `d` at rate `rate`, with `count` hits on the target.
/// `recovery`: the original asks the same code a second time for the healing part; that asks for one more draw and
/// gives -1 for damage skills. -1: no life damage. None: a damage kind that is not ported.
#[allow(clippy::too_many_arguments)]
pub fn hp_damage(
    b: &Battle,
    skill: usize,
    s: &Fighter,
    d: &Fighter,
    rate: f32,
    count: u32,
    recovery: bool,
    rng: &mut Rng,
) -> Option<i32> {
    let r = rule(skill)?;
    let k = r.hp_kind;
    if HP_NOT_PORTED.contains(&k) {
        log::warn!("skill {skill}: damage kind {k} is not ported");
        return None;
    }
    let (power, plus) = (i32::from(r.power), i32::from(r.hp_base));
    let mut dmg = -1;
    let mut heal = -1;
    match k {
        HP_HEAL if r.kind == MAGIC => heal = heal_base(b, s, power, rng) + plus,
        HP_HEAL => {
            log::warn!("skill {skill}: physical healing is not ported");
            return None;
        }
        HP_GIVE => heal = power + plus,
        HP_GIVE_UP_TO => heal = rng.below(power.max(1) as u32) as i32 + plus,
        HP_HEAL_OF_MOST => heal = (i32::from(d.unit.max_hp) * power / 100 + plus).max(1),
        HP_BY_LIFE => {
            let x = life_base(b, s, d, power);
            dmg = plus
                + match status(s.unit) {
                    POISON => x / 2,
                    FLY => x / 10,
                    _ => x,
                };
        }
        HP_ATTACK | HP_ATTACK_CAPPED | HP_ATTACK_SPLIT => {
            let x = match r.kind {
                PHYSICAL => {
                    let x = physical_base(b, skill, s, d, power);
                    match status(s.unit) {
                        POISON => x / 2,
                        FLY => x / 10,
                        _ => x,
                    }
                }
                MAGIC => magic_base(b, r, s, d, power),
                _ => {
                    log::warn!("skill {skill}: attack damage of kind {} is not ported", r.kind);
                    return None;
                }
            };
            dmg = x + plus;
            if k == HP_ATTACK_SPLIT && count > 1 {
                dmg /= count as i32;
            }
        }
        HP_OF_CURRENT => dmg = i32::from(d.unit.hp) * power / 100 + plus,
        HP_OF_MOST => dmg = i32::from(d.unit.max_hp) * power / 100 + plus,
        HP_FIXED | HP_FIXED_CAPPED => dmg = power + plus,
        HP_LEAVE => {
            let hp = i32::from(d.unit.hp);
            if plus + power < hp {
                dmg = hp - plus - power;
            }
        }
        _ => {}
    }
    if matches!(k, HP_ATTACK | HP_ATTACK_CAPPED | HP_ATTACK_SPLIT | HP_BY_LIFE) && dmg > 0 {
        let physical = r.kind == PHYSICAL;
        dmg = vary(dmg, rng.next_f32(), physical);
        dmg = (dmg.max(0) as f32 * rate) as i32;
        dmg = by_difficulty(b, s.place, d.place, dmg);
    }
    if dmg == 0 {
        dmg = 1;
    }
    if recovery {
        return Some(heal);
    }
    if k == HP_ATTACK_CAPPED || k == HP_FIXED_CAPPED {
        dmg = dmg.min(i32::from(d.unit.max_hp));
    }
    Some(dmg)
}

/// The magic one hit of skill `skill` takes from `d` (`gives` false; at most what it has) or gives it (`gives`);
/// -1: none. Kinds that attack draw once for their variance.
#[allow(clippy::too_many_arguments)]
pub fn mp_change(
    b: &Battle,
    skill: usize,
    s: &Fighter,
    d: &Fighter,
    rate: f32,
    count: u32,
    gives: bool,
    rng: &mut Rng,
) -> i32 {
    let Some(r) = rule(skill) else { return -1 };
    let (power, plus) = (i32::from(r.mp_power), i32::from(r.mp_base));
    let (mut loss, mut gain) = (-1, -1);
    match r.mp_kind {
        MP_NONE => {}
        MP_GIVE => gain = power + plus,
        MP_GIVE_OF_MOST => gain = i32::from(d.unit.max_mp) * power / 100 + plus,
        MP_ATTACK | MP_DRAIN | MP_ATTACK_SPLIT if r.kind == MAGIC => {
            loss = magic_base(b, r, s, d, power) + plus;
            if r.mp_kind == MP_ATTACK_SPLIT && count > 1 {
                loss /= count as i32;
            }
            if loss > 0 {
                loss = vary(loss, rng.next_f32(), true).max(0);
                loss = by_difficulty(b, s.place, d.place, (loss as f32 * rate) as i32);
            }
        }
        k => log::warn!("skill {skill}: magic change of kind {k} is not ported"),
    }
    if gives { gain } else { loss.min(i32::from(d.unit.mp)) }
}

/// An attack's damage as the difficulty changes it.
fn by_difficulty(b: &Battle, from: usize, to: usize, dmg: i32) -> i32 {
    let share = match (b.difficulty, player_side(from), player_side(to)) {
        (EASIEST, false, _) => 0.3,
        (EASIEST, true, true) => 0.25,
        (EASIEST, true, false) => 2.25,
        (NORMAL, false, _) => 0.7,
        _ => return dmg,
    };
    (dmg as f32 * share) as i32
}

/// Whether a blow of attribute `attr` shatters a stone unit it did not kill: physical and force blows may, less often
/// against luck (one draw).
fn shatters(u: &Unit, attr: i32, rng: &mut Rng) -> bool {
    if status(u) != STONE || attr & !4 != 0 {
        return false;
    }
    let luck = party::stat(u, 5) as f32 / ((f32::from(u.level) + 20.0) / 5.0);
    let kept = luck * if u.flag & HERO != 0 { 40.0 } else { 20.0 };
    let chance = ((100.0 - kept) as i32).max(SHATTER_LEAST);
    (rng.below(100) as i32) < chance
}

/// Who takes an action's damage on one target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taker {
    Target,
    /// The user (a repelled action).
    User,
}

/// What one target of a skill came to.
#[derive(Clone, Debug, PartialEq)]
pub struct TargetResult {
    pub hit: Hit,
    pub strike: StrikeRoll,
    pub taker: Taker,
    /// Life taken by each hit (life is taken when the hits are shown, see `add_hp`).
    pub damage: Vec<i32>,
    /// Life a draining target gains.
    pub healed: i32,
    /// Life a healing skill gives its target.
    pub mended: i32,
    /// Magic its last hit takes from the taker (-1: none is touched).
    pub mp_lost: i32,
    /// Magic the skill gives its target, or a draining target gains.
    pub mp_gained: i32,
    /// Life and magic the user drains.
    pub drained: (i32, i32),
    /// The statuses a cure takes off the target (0: none).
    pub cured: u16,
    /// The taker held out with one point of life left.
    pub endured: bool,
    /// A stone taker shattered: it fell whatever its life.
    pub shatters: bool,
    /// Nulled, or repelled onto a user that blocks it: no damage.
    pub blocked: bool,
    /// The taker's life as the action counts it after the hits.
    pub hp: i32,
    /// The taker fell (life 0 and able to fall): later hits did not run.
    pub falls: bool,
    /// The status its last hit puts on the taker (0: none).
    pub status: u16,
    /// The press-turn value and kind (see `set_press`), none for skills with their own handling.
    pub press: Option<(f32, Outcome)>,
    /// The user's charge is used up (physical skills).
    pub charge_used: bool,
    /// The target's guard counter this result clears (a nulled Fire, Ice, Light or Dark skill).
    pub clears_guard: Option<usize>,
}

/// Skill `skill` (0: the attack) from `s` on target `d` with `count` hits, at the rate `kept` the earlier targets
/// left (1.0 for the first; see `next_target_rate`). Draw order: the hit roll (when rolled), the critical roll (when
/// rolled), then per hit two variance draws (the second is the healing part's and is unused).
pub fn strike_target(
    b: &Battle,
    skill: usize,
    s: &Fighter,
    d: &Fighter,
    count: u32,
    kept: f32,
    rng: &mut Rng,
) -> TargetResult {
    let hit = hit_roll(b, skill, s, d, rng);
    let attr = attr_of(b, skill as i32);
    let r = rule(skill);
    let mut out = TargetResult {
        hit,
        strike: StrikeRoll::default(),
        taker: Taker::Target,
        damage: Vec::new(),
        healed: 0,
        mended: 0,
        mp_lost: -1,
        mp_gained: 0,
        drained: (0, 0),
        cured: 0,
        endured: false,
        shatters: false,
        blocked: false,
        hp: d.hp,
        falls: false,
        status: 0,
        press: press_for(hit, Strike::Normal, friends(s.place, d.place)),
        charge_used: r.is_some_and(|r| r.kind == PHYSICAL),
        clears_guard: None,
    };
    if hit == Hit::Null {
        out.clears_guard = match attr {
            FIRE => Some(NULL_FIRE),
            ICE => Some(NULL_ICE),
            LIGHT => Some(NULL_LIGHT),
            DARK => Some(NULL_DARK),
            _ => None,
        };
    }
    let (Some(r), Hit::Hit | Hit::Repel | Hit::Drain | Hit::Null) = (r, hit) else { return out };
    let mut rate = affinity_rate(b, skill, s, d) * kept;
    let mut st = ailment_roll(b, skill, d, rate, rng);
    if r.ailment_kind == 2 && r.ailment_level != 0xFF {
        log::warn!("skill {skill}: rolls that cure ailments are not ported");
    }
    out.strike = critical_roll(b, skill, s, d, rng);
    if out.strike.strike == Strike::Critical {
        rate = critical_rate(rate);
    }
    out.press = press_for(hit, out.strike.strike, friends(s.place, d.place));
    let taker = if hit == Hit::Repel {
        out.taker = Taker::User;
        out.blocked = affinity(b, -1, s, attr) & BLOCKS != 0;
        let own = match status_attr(st, b.difficulty) {
            _ if st == 0 => 0,
            a => affinity(b, skill as i32, s, a),
        };
        if out.blocked || own & (BLOCKS | STATUS_PROOF) != 0 {
            st = 0;
        }
        s
    } else {
        out.blocked = hit == Hit::Null;
        if hit != Hit::Hit {
            st = 0;
        }
        d
    };
    out.hp = taker.hp;
    let mut hits = if hit == Hit::Hit { count } else { 1 };
    if taker.place < PLACES && taker.bits & OUT != 0 {
        hits = 0;
    }
    let step = f32::from(r.kept) / 100.0;
    if r.ailment_kind == 2 && hit == Hit::Hit && d.unit.bad_status & r.ailments & STATUS_KIND != 0 {
        out.cured = r.ailments & STATUS_KIND;
    }
    // Endure holds out once a battle against what would bring its owner down.
    let holds = taker.bits & HELD_OUT == 0 && ENDURE.iter().any(|&s| party::has_skill(taker.unit, s));
    let saved = st == DEAD && holds && hits > 0;
    if saved {
        (st, out.endured) = (0, true);
    }
    if hits > 0 {
        out.status = st;
    }
    for _ in 0..hits {
        let mut dmg = hp_damage(b, skill, s, taker, rate, count, false, rng);
        if let Some(part) = share_lost(st, taker.unit.max_hp) {
            dmg = Some(part);
            (st, out.status) = (0, 0);
        }
        let mended = hp_damage(b, skill, s, taker, rate, count, true, rng);
        out.mended += mended.unwrap_or(0).max(0);
        let mut mp_lost = mp_change(b, skill, s, taker, rate, count, false, rng);
        let mut mp_gained = mp_change(b, skill, s, taker, rate, count, true, rng);
        if hit == Hit::Drain && mp_lost >= 0 {
            mp_gained = mp_gained.max(0) + mp_lost;
            mp_lost = -1;
        }
        if out.blocked {
            mp_lost = -1;
        }
        out.mp_lost = mp_lost;
        out.mp_gained += mp_gained.max(0);
        if hit == Hit::Hit && DRAINS.contains(&r.mp_kind) {
            out.drained.1 += mp_lost.max(0);
        }
        let Some(mut dmg) = dmg else { break };
        let lands = !out.blocked && hit != Hit::Drain;
        if saved || holds && lands && dmg > 0 && dmg >= out.hp {
            dmg = (out.hp - 1).max(0);
            out.endured = true;
        }
        if hit == Hit::Drain {
            if dmg > 0 {
                out.healed += dmg;
            }
        } else if !out.blocked && (dmg > 0 || out.endured && dmg == 0) {
            if b.state & NO_HP_LOSS == 0 {
                out.hp = (out.hp - dmg).max(0);
            }
            out.damage.push(dmg);
            if hit == Hit::Hit && DRAINS.contains(&r.hp_kind) {
                out.drained.0 += dmg;
            }
            if !can_fall(out.hp, taker.unit) && shatters(taker.unit, attr, rng) {
                out.shatters = demon(taker.unit).0 & UNDYING == 0;
            } else if can_fall(out.hp, taker.unit) {
                out.shatters = status(taker.unit) == STONE;
            }
            if out.shatters {
                (out.hp, out.falls) = (0, true);
                break;
            }
        }
        rate *= step;
        if can_fall(out.hp, taker.unit) {
            out.falls = true;
            break;
        }
    }
    out
}

/// The life a "status" that is none takes at once: a half, three quarters or nine tenths of the most there can be.
fn share_lost(st: u16, max_hp: u16) -> Option<i32> {
    let most = i32::from(max_hp);
    let left = match st {
        LOSES_HALF => return Some(most / 2),
        LOSES_QUARTERS => most / 4,
        LOSES_TENTHS => most / 10,
        _ => return None,
    };
    Some((most - left).min(most - 1).max(0))
}

/// The affinity a status answers to (none: only the skill's own).
fn status_attr(st: u16, difficulty: i32) -> i32 {
    match st {
        SHOCK => 3,
        FREEZE => 2,
        SLEEP | PANIC | CHARM => 10,
        BIND | PARALYZE => 9,
        CLOSE | POISON => 8,
        STONE => 7,
        LOSES_HALF | LOSES_QUARTERS | LOSES_TENTHS if difficulty != HARDEST => 5,
        _ => -1,
    }
}

/// The status skill `skill` puts on `d` at the affinity rate `rate` (0: none). Draws: which of its statuses (skills
/// with several), then the roll, unless the skill always succeeds. A status only takes the place of a lesser one.
pub fn ailment_roll(b: &Battle, skill: usize, d: &Fighter, rate: f32, rng: &mut Rng) -> u16 {
    let Some(r) = rule(skill).filter(|r| matches!(r.ailment_kind, 1 | 3)) else { return 0 };
    let mut st = r.ailments & 0x7FFF;
    if skill == ROOT_OF_EVIL {
        st = match rng.below(100) {
            0..40 => LOSES_HALF,
            40..60 => LOSES_QUARTERS,
            60..70 => LOSES_TENTHS,
            70..80 => CLOSE,
            80..90 => PARALYZE,
            _ => POISON,
        };
    } else if r.ailment_kind == 3 {
        let bits: Vec<u16> = (0..14).map(|i| 1 << i).filter(|i| st & i != 0).collect();
        st = bits[rng.below(bits.len() as u32) as usize];
    }
    let a = affinity(b, skill as i32, d, status_attr(st, b.difficulty));
    if a & (BLOCKS | STATUS_PROOF) != 0 {
        return 0;
    }
    let rate = if st == DEAD { rate } else { (a & 0xFFFF) as f32 / 100.0 };
    if r.ailment_level != 0xFF {
        let mut chance = f32::from(r.ailment_level) / 100.0 * rate * 100.0;
        if !enemy(d.unit) {
            let hero = d.unit.flag & HERO != 0;
            chance *= match (b.difficulty, st == DEAD, hero) {
                (EASIEST, true, true) => 0.25,
                (EASIEST, ..) | (NORMAL, true, true) => 0.5,
                (NORMAL, ..) => 0.7,
                (2 | HARDEST, true, true) => 1.3,
                (2 | HARDEST, true, false) => 1.5,
                _ => 1.0,
            };
        }
        if chance <= rng.below(100) as f32 {
            return 0;
        }
    }
    if status(d.unit) < st { st } else { 0 }
}

/// Put a status on a unit, over a lesser one.
pub fn set_status(u: &mut Unit, st: u16) {
    if status(u) < st {
        u.bad_status = u.bad_status & !STATUS_KIND | st & STATUS_KIND;
    }
}

/// Whether a unit's status ends with its side's turn: shock and freeze always, sleep, panic, bind and charm by a
/// roll (drawn only for them), others never.
pub fn status_wears_off(u: &Unit, rng: &mut Rng) -> bool {
    if u.flag & 1 == 0 {
        return false;
    }
    let base = match status(u) {
        SHOCK | FREEZE => return true,
        SLEEP => 20.0,
        PANIC | BIND => 30.0,
        CHARM => 40.0,
        _ => return false,
    };
    // Luck against the level, as in the game's first release (the later one reads another stat by mistake).
    let per = (i32::from(u.level) + 20) / 5;
    let chance = (base * (party::stat(u, LUCK) as f32 / per as f32)) as i32;
    (rng.below(100) as i32) < chance
}

/// The rate the next target of a skill starts at (the skill keeps a percent of its power per target).
pub fn next_target_rate(kept: f32, r: &SkillRule) -> f32 {
    kept * (f32::from(r.kept) / 100.0)
}

/// The press-turn value and kind of a result: a hit -1 (critical or weak -0.5), repel and drain -4, null -2, a miss
/// at most -2. Repel, drain and null on a friend of the user count as a plain hit.
pub fn press_for(hit: Hit, strike: Strike, friends: bool) -> Option<(f32, Outcome)> {
    Some(match hit {
        Hit::Repel | Hit::Drain | Hit::Null if friends => (-1.0, Outcome::Normal),
        Hit::Hit => match strike {
            Strike::Critical => (-0.5, Outcome::Critical),
            Strike::Weak => (-0.5, Outcome::Weak),
            Strike::Normal => (-1.0, Outcome::Normal),
        },
        Hit::Repel => (-4.0, Outcome::Repel),
        Hit::Drain => (-4.0, Outcome::Drain),
        Hit::Null => (-2.0, Outcome::Null),
        Hit::Evaded | Hit::Missed => (-2.0, Outcome::Miss),
        Hit::Special(_) => return None,
    })
}

/// Fold a result's press value into an action's: below -1 the lowest wins; above -1 it is taken only while the
/// action's value is not below -1 and lower; -1 only over 0.
pub fn set_press(press: &mut f32, v: f32) {
    if v < -1.0 {
        *press = press.min(v);
    } else if v > -1.0 {
        if *press >= -1.0 && *press < v {
            *press = v;
        }
    } else if *press == 0.0 {
        *press = v;
    }
}

/// Fold a result's kind into an action's (the highest wins).
pub fn raise_outcome(kind: &mut Outcome, o: Outcome) {
    if o > *kind {
        *kind = o;
    }
}

/// What a skill costs a unit: (life, magic). Life: a percent of the most life plus a base, at least 1, for the hero
/// and the player's demons that pay; magic: the cost, unless the demon pays none.
pub fn skill_cost(u: &Unit, skill: usize) -> (i32, i32) {
    let Some(r) = rule(skill) else { return (0, 0) };
    let flags = demon(u).0;
    match r.cost_kind {
        COST_HP => {
            if u.flag & HERO != 0 || (!enemy(u) && flags & FREE_HP == 0) {
                let v = i32::from(r.cost_base) + i32::from(r.cost) * i32::from(u.max_hp) / 100;
                (v.max(1), 0)
            } else {
                (0, 0)
            }
        }
        COST_MP => (0, if flags & FREE_MP != 0 { 0 } else { i32::from(r.cost) }),
        _ => (0, 0),
    }
}

/// Whether a unit can use a skill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Usable {
    Yes,
    NotEnoughHp,
    NotEnoughMp,
    /// Magic while its magic is sealed.
    Sealed,
}

/// Whether unit `u` can pay for skill `skill`.
pub fn can_use(u: &Unit, skill: usize) -> Usable {
    let Some(r) = rule(skill) else { return Usable::Yes };
    if r.kind == MAGIC && status(u) == CLOSE {
        return Usable::Sealed;
    }
    if r.flag & COST_FREE != 0 {
        return Usable::Yes;
    }
    let (hp, mp) = skill_cost(u, skill);
    if hp >= i32::from(u.hp) {
        return Usable::NotEnoughHp;
    }
    if i32::from(u.mp) < mp {
        return Usable::NotEnoughMp;
    }
    Usable::Yes
}

/// Why a skill does nothing for its targets, so that it is not used: nobody lacks life or magic, or has the status it
/// cures (1), or its guards are all up (4).
pub fn pointless(skill: usize, targets: &[(&Unit, &[i16; COUNTERS])]) -> u8 {
    let Some(r) = rule(skill).filter(|_| !targets.is_empty()) else { return 0 };
    let life = targets.iter().all(|t| t.0.hp >= t.0.max_hp);
    let magic = targets.iter().all(|t| t.0.mp >= t.0.max_mp);
    let well = targets.iter().all(|t| t.0.bad_status & r.ailments & STATUS_KIND == 0);
    let useless = match skill {
        0x24..=0x29 | 0x51 | 0x5E => life,
        0x2A | 0x52..=0x54 | 0x5D => magic,
        0x2B..=0x30 | 0x58 => well,
        0x33 | 0x55 | 0x56 | 0x5C | 0xED..=0xF0 | 0xF6 | 0xF8 => life && magic,
        0xDA => life && well,
        0x44..=0x46 | 0xE0 => {
            let up = targets.iter().all(|t| {
                let mut c = *t.1;
                add_support(&mut c, r.support, r.support_steps);
                c == *t.1
            });
            return if up { 4 } else { 0 };
        }
        _ => false,
    };
    u8::from(useless)
}

/// Add `n` to a unit's life (negative: damage), kept between 0 and its most life.
pub fn add_hp(u: &mut Unit, n: i32) {
    u.hp = (i32::from(u.hp) + n).clamp(0, i32::from(u.max_hp)) as u16;
}

/// Whether a unit at life `hp` (as the action counts it) falls: life 0 and its demon can fall.
pub fn can_fall(hp: i32, u: &Unit) -> bool {
    hp == 0 && demon(u).0 & UNDYING == 0
}

/// A fallen demon leaves the battle: its fighter bits gain the fallen bits (returned); the unit is cleared when the
/// fighter was returned from the field's party, else unsummoned; flying ends (most life and magic recomputed); life
/// 0 and the dead status. The hero is not handled here: where its fall is written is not ported; the battle's memory
/// of the unit's commands is not ported either.
pub fn fall(u: &mut Unit, fighter_bits: u32) -> u32 {
    let bits = fighter_bits | FALLEN;
    if u.flag & HERO != 0 {
        log::warn!("the hero's fall is not ported");
        return bits;
    }
    if fighter_bits & RETURN_CLEARS != 0 {
        u.flag = 0;
    } else {
        u.flag &= !SUMMONED;
    }
    if status(u) == FLY {
        u.bad_status &= !FLY;
        (u.max_hp, u.max_mp) = party::max_hp_mp(u);
    }
    u.hp = 0;
    u.bad_status = DEAD;
    bits
}

#[cfg(test)]
mod tests {
    use super::*;

    const AGI: usize = 1;
    const DEADLY_FURY: usize = 0x83;
    const ANTI_FIRE: i32 = ANTI_SKILL + FIRE;
    const NULL_FIRE_SKILL: i32 = NULL_SKILL + FIRE;
    const MAROGAREH: usize = 1;

    #[test]
    fn support_steps_guards_and_clears() {
        let mut c = [0; COUNTERS];
        // Up on evasion and accuracy, four steps at most; one guard at most.
        for _ in 0..5 {
            add_support(&mut c, 0x110, 1);
        }
        assert_eq!((c[EVASION_UP], c[ACCURACY_UP], c[ATTACK_UP]), (4, 4, 0));
        add_support(&mut c, 0xA, 2);
        assert_eq!((c[ATTACK_UP], c[MAGIC_UP]), (-2, -2));
        add_support(&mut c, 0x1_0000, 99);
        assert_eq!(c[REPEL_MAGIC], 1);
        add_support(&mut c, CLEAR_RAISES, 50);
        assert_eq!((c[EVASION_UP], c[ATTACK_UP], c[REPEL_MAGIC]), (0, -2, 1));
        add_support(&mut c, CLEAR_DROPS, 1);
        assert_eq!(c[ATTACK_UP], 0);
    }

    #[test]
    fn healing_follows_level_and_magic() {
        let b = Battle {
            difficulty: 2,
            moon_age: 0,
            hardest_event: false,
            state: 0,
            encounter: 1,
            enemies: 1,
            own_attribute: 0,
        };
        let mut u = Unit { flag: 1, id: 61, hp: 10, max_hp: 400, level: 20, ..Unit::default() };
        u.stats = [5, 0, 10, 5, 5, 5];
        let s = Fighter::new(4, &u, None, 2);
        // Dia, power 10: (20 + 0..7 + 40) / 10 * 10.
        for seed in 0..20 {
            let r = strike_target(&b, 0x24, &s, &s, 1, 1.0, &mut Rng::seeded(seed));
            assert!((60..=67).contains(&r.mended) && r.damage.is_empty(), "{r:?}");
        }
        // Diarahan: all of it.
        let r = strike_target(&b, 0x26, &s, &s, 1, 1.0, &mut Rng::seeded(1));
        assert_eq!(r.mended, 400);
    }

    /// A unit with strength, magic, agility and luck, at a level.
    fn unit(flag: u32, level: u16, st: i8, ma: i8, ag: i8, lu: i8) -> Unit {
        Unit { flag, id: 61, level, stats: [st, 0, ma, 1, ag, lu], hp: 200, max_hp: 200, ..Unit::default() }
    }

    fn fighter(place: usize, u: &Unit) -> Fighter<'_> {
        Fighter { affinities: [100; 16], ..Fighter::new(place, u, None, NORMAL) }
    }

    fn normal() -> Battle {
        Battle { difficulty: NORMAL, ..Battle::default() }
    }

    const TOP: f32 = 1.0 - 1.0 / 16_777_216.0;

    #[test]
    fn attack_of_a_player_demon() {
        let b = normal();
        let (su, du) = (unit(1, 10, 10, 0, 0, 0), unit(ENEMY | 1, 10, 0, 0, 0, 0));
        let (s, d) = (fighter(0, &su), fighter(4, &du));
        assert_eq!(physical_base(&b, 0, &s, &d, 1), 42);
        assert_eq!([0.5, 0.0, TOP, 0.25].map(|r| vary(42, r, true)), [42, 39, 44, 40]);
        // Two draws per hit, the first used.
        let mut rng = Rng::seeded(7);
        let mut check = rng;
        let dmg = hp_damage(&b, 0, &s, &d, 1.0, 1, false, &mut rng);
        assert_eq!(dmg, Some(vary(42, check.next_f32(), true)));
        let _ = hp_damage(&b, 0, &s, &d, 1.0, 1, true, &mut rng);
        check.next_f32();
        assert_eq!(rng, check);
    }

    #[test]
    fn attack_of_an_enemy() {
        let (su, du) = (unit(ENEMY | 1, 10, 10, 0, 0, 0), unit(1, 10, 0, 0, 0, 0));
        let (s, d) = (fighter(4, &su), fighter(0, &du));
        let b = normal();
        assert_eq!(physical_base(&b, 0, &s, &d, 1), 29);
        assert_eq!(vary(29, 0.5, true), 29);
        // With r = 0.5: 29 x 0.7 on normal, x 0.3 on the easiest.
        assert_eq!(((29.0f32 * 0.7) as i32, (29.0f32 * 0.3) as i32), (20, 8));
        for (difficulty, scale) in [(NORMAL, 0.7f32), (EASIEST, 0.3)] {
            let b = Battle { difficulty, ..b };
            let mut rng = Rng::seeded(3);
            let mut check = rng;
            let v = vary(29, check.next_f32(), true);
            let dmg = hp_damage(&b, 0, &s, &d, 1.0, 1, false, &mut rng).unwrap();
            assert_eq!(dmg, (v as f32 * scale) as i32);
        }
    }

    #[test]
    fn agi_damage_and_rates() {
        let b = normal();
        let (su, du) = (unit(1, 10, 0, 10, 0, 0), unit(ENEMY | 1, 10, 0, 0, 0, 0));
        let (s, mut d) = (fighter(0, &su), fighter(4, &du));
        let r = rule(AGI).unwrap();
        assert_eq!((r.power, r.magic_base, r.magic_limit), (37, 10, 104));
        assert_eq!(magic_base(&b, r, &s, &d, 37), 39);
        assert_eq!([0.5, 0.0, TOP].map(|r| vary(39, r, false)), [39, 35, 42]);
        d.affinities[FIRE as usize] = WEAK | 150;
        let rate = affinity_rate(&b, AGI, &s, &d);
        assert_eq!((39.0 * rate) as i32, 58);
        let mut booster = su.clone();
        booster.skills = vec![BOOST + FIRE];
        let s = fighter(0, &booster);
        let rate = affinity_rate(&b, AGI, &s, &d);
        assert_eq!(rate, 2.25);
        assert_eq!((39.0 * rate) as i32, 87);
    }

    #[test]
    fn hit_and_critical_of_the_attack() {
        let b = normal();
        let (su, du) = (unit(1, 10, 0, 0, 10, 0), unit(ENEMY | 1, 5, 0, 0, 5, 0));
        let (s, d) = (fighter(0, &su), fighter(4, &du));
        assert_eq!((agility_rank(&su), agility_rank(&du)), (200, 100));
        assert_eq!(hit_chance(&b, 0, &s, &d), Some(100));
        // Still drawn.
        let mut rng = Rng::seeded(5);
        let mut check = rng;
        assert_eq!(hit_roll(&b, 0, &s, &d, &mut rng), Hit::Hit);
        check.below(100);
        assert_eq!(rng, check);
        // Critical: 4 percent.
        let mut crits = 0;
        let mut rng = Rng::seeded(9);
        for _ in 0..1000 {
            let mut c = rng;
            let roll = c.below(100);
            let got = critical_roll(&b, 0, &s, &d, &mut rng);
            assert_eq!(got.strike == Strike::Critical, roll < 4);
            crits += i32::from(roll < 4);
        }
        assert!(crits > 0);
        // The enemy hitting back: x0.7 on normal.
        let (s2, d2) = (fighter(4, &du), fighter(0, &su));
        assert_eq!(hit_chance(&b, 0, &s2, &d2), Some(63));
        // An asleep target: no hit roll, critical factor 8.
        let mut sleeper = du.clone();
        sleeper.bad_status = SLEEP;
        let d = fighter(4, &sleeper);
        let mut rng = Rng::seeded(11);
        let before = rng;
        assert_eq!(hit_roll(&b, 0, &s, &d, &mut rng), Hit::Hit);
        assert_eq!(rng, before);
        let mut c = rng;
        let roll = c.below(100);
        assert_eq!(critical_roll(&b, 0, &s, &d, &mut rng).strike == Strike::Critical, roll < 34);
    }

    #[test]
    fn deadly_fury() {
        let b = normal();
        let (su, du) = (unit(1, 20, 15, 0, 0, 0), unit(ENEMY | 1, 10, 0, 0, 0, 0));
        let (s, d) = (fighter(0, &su), fighter(4, &du));
        let r = rule(DEADLY_FURY).unwrap();
        assert_eq!((r.power, r.critical, r.fail), (41, 50, 3));
        assert_eq!(physical_base(&b, DEADLY_FURY, &s, &d, 41), 98);
        assert_eq!((vary(98, 0.5, true) as f32 * critical_rate(1.0)) as i32, 147);
        assert_eq!(skill_cost(&su, DEADLY_FURY), (64, 0));
    }

    #[test]
    fn counters() {
        let b = normal();
        let (su, du) = (unit(1, 10, 10, 0, 0, 0), unit(ENEMY | 1, 10, 0, 0, 0, 0));
        let (mut s, mut d) = (fighter(0, &su), fighter(4, &du));
        s.counters[ATTACK_UP] = 2;
        d.counters[DEFENCE_UP] = -2;
        assert_eq!(physical_base(&b, 0, &s, &d, 1), 95);
        let (mut s, d) = (fighter(0, &su), fighter(4, &du));
        s.counters[CHARGE] = 1;
        assert_eq!(physical_base(&b, 0, &s, &d, 1), 106);
        let rates = [1, 2, 3, 4, -1, -4].map(|c| {
            s.counters[ACCURACY_UP] = c;
            s.counters[EVASION_UP] = c;
            (counter_rate(&b, &s, ACCURACY_UP), counter_rate(&b, &s, EVASION_UP))
        });
        assert_eq!(rates, [(1.25, 0.875), (1.5, 0.75), (1.75, 0.625), (2.0, 0.5), (0.875, 1.25), (0.5, 2.0)]);
    }

    #[test]
    fn repel_drain_null_of_phys() {
        let b = normal();
        let su = unit(1, 10, 10, 0, 0, 0);
        let du = unit(ENEMY | 1, 10, 0, 0, 0, 0);
        let s = fighter(0, &su);
        let mut rng = Rng::seeded(1);
        for (v, hit, press) in [
            (REPEL, Hit::Repel, (-4.0, Outcome::Repel)),
            (DRAIN, Hit::Drain, (-4.0, Outcome::Drain)),
            (NULL, Hit::Null, (-2.0, Outcome::Null)),
        ] {
            let mut d = fighter(4, &du);
            d.affinities[0] = v;
            let out = strike_target(&b, 0, &s, &d, 1, 1.0, &mut rng);
            assert_eq!((out.hit, out.press), (hit, Some(press)));
            match hit {
                Hit::Repel => assert!(out.taker == Taker::User && !out.blocked && out.damage.len() == 1),
                Hit::Drain => assert!(out.healed > 0 && out.damage.is_empty()),
                _ => assert!(out.blocked && out.damage.is_empty() && out.clears_guard.is_none()),
            }
            // Pierce: drain and null give a hit at 100 percent; repel stays.
            let mut pierce = su.clone();
            pierce.skills = vec![PIERCE];
            let p = fighter(0, &pierce);
            let want = if hit == Hit::Repel { Hit::Repel } else { Hit::Hit };
            assert_eq!(hit_roll(&b, 0, &p, &d, &mut rng), want);
            if want == Hit::Hit {
                assert_eq!(affinity_rate(&b, 0, &p, &d), 1.0);
            }
        }
        // A friend nulling: a plain hit's press.
        assert_eq!(press_for(Hit::Null, Strike::Normal, true), Some((-1.0, Outcome::Normal)));
    }

    #[test]
    fn affinity_with_skills() {
        let b = normal();
        let mut hero = unit(HERO | 1, 10, 0, 0, 0, 0);
        hero.skills = vec![ANTI_FIRE];
        let mut f = Fighter::new(0, &hero, Some(MAROGAREH), NORMAL);
        assert_eq!(f.affinities[LIGHT as usize], 50);
        assert_eq!(affinity(&b, AGI as i32, &f, FIRE), 50);
        let su = unit(1, 10, 0, 10, 0, 0);
        let s = fighter(4, &su);
        assert_eq!(affinity_rate(&b, AGI, &s, &f), 0.5);
        let mut both = hero.clone();
        both.skills.push(NULL_FIRE_SKILL);
        f.unit = &both;
        assert_eq!(affinity(&b, AGI as i32, &f, FIRE), NULL | 50);
        let mut rng = Rng::seeded(1);
        assert_eq!(hit_roll(&b, AGI, &s, &f, &mut rng), Hit::Null);
    }

    #[test]
    fn easiest_resistance() {
        assert_eq!(AFFINITY_ROWS[1][FIRE as usize], 50);
        assert_eq!(table_affinity(1, FIRE as usize, ENEMY, EASIEST), 75);
        assert_eq!(table_affinity(1, FIRE as usize, 1, EASIEST), 50);
        assert_eq!(table_affinity(1, FIRE as usize, ENEMY, NORMAL), 50);
    }

    #[test]
    fn at_least_one_damage() {
        let b = normal();
        let (su, du) = (unit(1, 1, 1, 0, 0, 0), unit(ENEMY | 1, 1, 0, 0, 0, 0));
        let (s, d) = (fighter(0, &su), fighter(4, &du));
        let mut rng = Rng::seeded(2);
        assert_eq!(hp_damage(&b, 0, &s, &d, 0.0, 1, false, &mut rng), Some(1));
    }

    #[test]
    fn helpless_targets_are_always_hit() {
        let b = normal();
        let su = unit(1, 1, 1, 0, 1, 0);
        for st in HELPLESS {
            let mut du = unit(ENEMY | 1, 99, 0, 0, 40, 0);
            du.bad_status = st;
            let (s, d) = (fighter(0, &su), fighter(4, &du));
            let mut rng = Rng::seeded(4);
            let before = rng;
            assert_eq!(hit_roll(&b, 0, &s, &d, &mut rng), Hit::Hit);
            assert_eq!(rng, before);
        }
    }

    #[test]
    fn weak_is_never_critical() {
        let b = normal();
        let su = unit(1, 10, 10, 0, 10, 0);
        let du = unit(ENEMY | 1, 10, 0, 0, 0, 0);
        let mut s = fighter(0, &su);
        s.bits = ALWAYS_CRITICAL;
        let mut d = fighter(4, &du);
        d.affinities[0] = WEAK | 150;
        let mut rng = Rng::seeded(6);
        let before = rng;
        assert_eq!(critical_roll(&b, 0, &s, &d, &mut rng).strike, Strike::Weak);
        assert_eq!(rng, before);
        assert_eq!(press_for(Hit::Hit, Strike::Weak, false), Some((-0.5, Outcome::Weak)));
    }

    #[test]
    fn press_folding() {
        let mut p = 0.0;
        set_press(&mut p, -1.0);
        assert_eq!(p, -1.0);
        set_press(&mut p, -0.5);
        assert_eq!(p, -0.5);
        set_press(&mut p, -1.0);
        assert_eq!(p, -0.5);
        set_press(&mut p, -4.0);
        set_press(&mut p, -2.0);
        set_press(&mut p, -0.5);
        assert_eq!(p, -4.0);
        let mut k = Outcome::Normal;
        raise_outcome(&mut k, Outcome::Null);
        raise_outcome(&mut k, Outcome::Weak);
        assert_eq!(k, Outcome::Null);
    }

    #[test]
    fn falling() {
        let b = normal();
        let su = unit(1, 99, 40, 0, 40, 0);
        let mut du = unit(ENEMY | 3, 1, 0, 0, 0, 0);
        du.id = 61;
        du.hp = 1;
        let s = fighter(0, &su);
        let d = fighter(4, &du);
        let mut rng = Rng::seeded(8);
        let out = strike_target(&b, 0, &s, &d, 3, 1.0, &mut rng);
        assert!(out.falls && out.hp == 0 && out.damage.len() == 1);
        let bits = fall(&mut du, 0);
        assert_eq!((bits, du.hp, du.bad_status, du.flag), (FALLEN, 0, DEAD, ENEMY | 1));
        add_hp(&mut du, 500);
        assert_eq!(du.hp, du.max_hp);
    }

    #[test]
    fn costs() {
        let mut u = unit(1, 10, 0, 0, 0, 0);
        u.mp = 2;
        assert_eq!(skill_cost(&u, AGI), (0, 3));
        assert_eq!(can_use(&u, AGI), Usable::NotEnoughMp);
        u.bad_status = CLOSE;
        assert_eq!(can_use(&u, AGI), Usable::Sealed);
        u.hp = 64;
        u.bad_status = 0;
        assert_eq!(can_use(&u, DEADLY_FURY), Usable::NotEnoughHp);
        let e = unit(ENEMY | 1, 10, 0, 0, 0, 0);
        assert_eq!(skill_cost(&e, DEADLY_FURY), (0, 0));
    }

    #[test]
    fn a_stronger_status_replaces_a_lesser_one_only() {
        let mut u = Unit { flag: 1, bad_status: SLEEP, ..Unit::default() };
        set_status(&mut u, SHOCK);
        assert_eq!(u.bad_status, SLEEP);
        set_status(&mut u, POISON);
        assert_eq!(u.bad_status, POISON);
    }

    #[test]
    fn shock_ends_without_a_roll_and_poison_never_does() {
        let mut rng = Rng::seeded(3);
        let mut same = Rng::seeded(3);
        let mut u = Unit { flag: 1, level: 30, bad_status: SHOCK, ..Unit::default() };
        assert!(status_wears_off(&u, &mut rng));
        u.bad_status = POISON;
        assert!(!status_wears_off(&u, &mut rng));
        assert_eq!(rng.below(1000), same.below(1000));
        // Sleep at level 30: 20 percent for every 10 points of luck; strength does not matter.
        u.bad_status = SLEEP;
        u.stats = [40, 0, 5, 5, 5, 20];
        let n = (0..2000).filter(|_| status_wears_off(&u, &mut rng)).count();
        assert!((720..880).contains(&n), "{n} of 2000");
    }

    #[test]
    fn an_ailment_rolls_its_level() {
        // Skill 0x37 mutes: its level is the share of tries that take on a plain target.
        let skill = 55;
        let level = f64::from(rule(skill).unwrap().ailment_level);
        let b = Battle {
            difficulty: 2,
            moon_age: 0,
            hardest_event: false,
            state: 0,
            encounter: 1,
            enemies: 1,
            own_attribute: 0,
        };
        let u = Unit { flag: 1, id: 61, hp: 40, max_hp: 40, level: 10, ..Unit::default() };
        let mut d = Fighter::new(0, &u, None, 2);
        d.affinities = [100; 16];
        let mut rng = Rng::seeded(9);
        let n = (0..2000).filter(|_| ailment_roll(&b, skill, &d, 1.0, &mut rng) == CLOSE).count();
        assert!((n as f64 / 20.0 - level).abs() < 5.0, "{n} of 2000 at level {level}");
        d.affinities = [100 | STATUS_PROOF; 16];
        assert_eq!(ailment_roll(&b, skill, &d, 1.0, &mut rng), 0);
    }

    #[test]
    fn root_of_evil_takes_a_share_of_the_life_or_gives_a_status() {
        let b = Battle {
            difficulty: 2,
            moon_age: 0,
            hardest_event: false,
            state: 0,
            encounter: 1,
            enemies: 1,
            own_attribute: 0,
        };
        let su = Unit { flag: 0x21, id: 61, hp: 50, max_hp: 50, level: 20, stats: [5; 6], ..Unit::default() };
        let du = Unit { flag: 7, hp: 300, max_hp: 300, level: 20, ..Unit::default() };
        let (s, mut d) = (Fighter::new(4, &su, None, 2), Fighter::new(0, &du, None, 2));
        d.affinities = [100; 16];
        let mut seen = std::collections::BTreeSet::new();
        for n in 0..300 {
            let r = strike_target(&b, ROOT_OF_EVIL, &s, &d, 1, 1.0, &mut Rng::seeded(n));
            seen.insert((r.damage, r.status));
        }
        for part in [150, 225, 270] {
            assert!(seen.contains(&(vec![part], 0)), "{part} {seen:?}");
        }
        for st in [CLOSE, POISON, PARALYZE] {
            assert!(seen.contains(&(vec![], st)), "{st:#x} {seen:?}");
        }
        assert_eq!(seen.len(), 6);
        assert_eq!((share_lost(LOSES_TENTHS, 1), share_lost(POISON, 9)), (Some(0), None));
    }

    #[test]
    fn drains_take_life_and_magic_for_the_user() {
        let b = Battle {
            difficulty: 2,
            moon_age: 0,
            hardest_event: false,
            state: 0,
            encounter: 1,
            enemies: 1,
            own_attribute: 0,
        };
        let su = Unit { flag: 0x21, id: 61, hp: 50, max_hp: 50, level: 20, stats: [5; 6], ..Unit::default() };
        let du = Unit { flag: 7, hp: 300, max_hp: 300, mp: 3, max_mp: 60, level: 20, ..Unit::default() };
        let (s, d) = (Fighter::new(4, &su, None, 2), Fighter::new(0, &du, None, 2));
        let hits: Vec<TargetResult> = (0..40)
            .map(|n| strike_target(&b, 0xC0, &s, &d, 1, 1.0, &mut Rng::seeded(n)))
            .filter(|r| r.hit == Hit::Hit)
            .collect();
        assert!(!hits.is_empty());
        for r in hits {
            // No more magic than it has.
            assert_eq!(r.mp_lost, 3);
            assert_eq!(r.drained, (r.damage[0], 3));
        }
        // Makatora gives ten.
        let r = strike_target(&b, 0x2A, &s, &s, 1, 1.0, &mut Rng::seeded(1));
        assert_eq!((r.mp_lost, r.mp_gained, r.drained), (-1, 10, (0, 0)));
    }

    #[test]
    fn physical_blows_shatter_stone() {
        let mut u = Unit { flag: 1, id: 61, hp: 10, max_hp: 10, level: 30, ..Unit::default() };
        let count = |u: &Unit, attr| (0..400).filter(|&n| shatters(u, attr, &mut Rng::seeded(n))).count();
        assert_eq!(count(&u, 0), 0);
        u.bad_status = STONE;
        assert!(count(&u, 0) > 360 && count(&u, FIRE) == 0);
        // Luck 40 at level 30: 100 - 80, the least.
        u.stats = [0, 0, 0, 0, 0, 40];
        assert!((40..=120).contains(&count(&u, 0)));
    }

    #[test]
    fn cures_and_useless_skills() {
        let b = Battle {
            difficulty: 2,
            moon_age: 0,
            hardest_event: false,
            state: 0,
            encounter: 1,
            enemies: 1,
            own_attribute: 0,
        };
        let mut u = Unit { flag: 1, id: 61, hp: 10, max_hp: 10, level: 20, stats: [5; 6], ..Unit::default() };
        let none = [0; COUNTERS];
        let healthy = |u: &Unit| pointless(0x2E, &[(u, &none)]);
        // Posumudi: poison only.
        assert_eq!(healthy(&u), 1);
        u.bad_status = POISON;
        assert_eq!(healthy(&u), 0);
        let s = Fighter::new(0, &u, None, 2);
        assert_eq!(strike_target(&b, 0x2E, &s, &s, 1, 1.0, &mut Rng::seeded(1)).cured, POISON);
        assert_eq!(strike_target(&b, 0x2F, &s, &s, 1, 1.0, &mut Rng::seeded(1)).cured, 0);
        // Dia at full life; Makarakarn once it is up.
        assert_eq!(pointless(0x24, &[(&u, &none)]), 1);
        let mut up = none;
        add_support(&mut up, 0x1_0000, 99);
        assert_eq!((pointless(0x45, &[(&u, &none)]), pointless(0x45, &[(&u, &up)])), (0, 4));
    }

    #[test]
    fn an_attack_can_have_an_element() {
        let plain = normal();
        let fire = Battle { own_attribute: 1, ..normal() };
        for skill in [0, 0xA4, 0xA7] {
            assert_eq!((attribute(&plain, skill), attribute(&fire, skill)), (0, 1));
        }
        assert_eq!(attribute(&plain, 1), attribute(&fire, 1));
        assert_eq!(attribute(&plain, 0xA3), attribute(&fire, 0xA3));
    }

    #[test]
    fn endure_holds_out_once() {
        let b = Battle {
            difficulty: 2,
            moon_age: 0,
            hardest_event: false,
            state: 0,
            encounter: 1,
            enemies: 1,
            own_attribute: 0,
        };
        let su =
            Unit { flag: 0x21, id: 61, hp: 90, max_hp: 90, level: 90, stats: [40; 6], ..Unit::default() };
        let mut du = Unit { flag: 7, hp: 9, max_hp: 300, level: 2, ..Unit::default() };
        du.skills = vec![0x159];
        let s = Fighter::new(4, &su, None, 2);
        let hit = |bits| {
            let d = Fighter { bits, ..Fighter::new(0, &du, None, 2) };
            let r = (0..40).map(|n| strike_target(&b, 0xC0, &s, &d, 1, 1.0, &mut Rng::seeded(n)));
            r.into_iter().find(|r| r.hit == Hit::Hit).expect("a hit")
        };
        let r = hit(0);
        assert_eq!((r.endured, r.falls, r.damage[0]), (true, false, 8));
        assert!(hit(HELD_OUT_NOW * 3).falls);
    }
}
