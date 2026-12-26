//! What a won battle gives: experience, macca and items from the enemies as they fall, the experience a level takes,
//! and the results screen that counts it all up. Logic only; the view draws the screen it fills in.

use crate::battle_menu::{PAD_CANCEL, PAD_CONFIRM, Pad};
use crate::battle_rule_tables::SPECIAL_VALUES;
use crate::encounter_tables::ENCOUNTERS;
use crate::global::{GlobalWork, Unit};
use crate::input::Check;
use crate::party;
use crate::reward_tables::{BOSS_RUSH, REWARDS};
use crate::rng::Rng;

/// Unit flags: in use, in the battle, the hero.
const IN_USE: u32 = 1;
const IN_BATTLE: u32 = 2;
const IS_HERO: u32 = 4;
const STATUS: u16 = 0xFFF;
const DEAD: u16 = 0x800;

/// The easiest setting, on which enemies give more: experience and macca times these.
const EASIEST: i32 = 0;
const EASIEST_GIVES: (u32, u32) = (3, 5);
/// A battle of the boss rush gives a tenth, and no items.
const RUSH_SHARE: u32 = 10;
/// The hero this many levels above an enemy gets less, and further above (of an enemy below the level given) less still.
const LEVEL_GAP: i32 = 5;
const WIDE_GAP: i32 = 12;
const HIGH_ENEMY: i32 = 0x46;
const LESS: f32 = 1.3;
const LEAST: f32 = 1.8;
const BEAD: u8 = 4;
const LIFE_STONE: u8 = 3;
/// The most two battles give.
const CAPPED: [i32; 2] = [0x10B, 0x11C];
const CAPS: (u32, u32) = (20_000, 10_000);
/// The skill that lets a demon out of the battle learn, and the row of the share it gets.
const WATCHFUL: i32 = 0x162;
const WATCHFUL_ROW: usize = 0x42;
/// Experience stops short of this level's.
const LAST_LEVEL: i32 = 0x100;

/// Growth of the demons' experience: this much, less a part of the level the demon is made at.
const GROWTH: f32 = 2.7;
const GROWTH_LESS: f32 = 0.017;

/// The experience the hero has at level `l`.
fn hero_exp(l: i64) -> i64 {
    (l * l * l * 142 / 100 - 5).max(0)
}

/// The experience `u` has as it reaches level `l`: a demon counts from the level it was made at (and what it had before it
/// changed).
pub fn exp_at(u: &Unit, l: i32) -> i64 {
    let e = hero_exp(l.into());
    if u.flag & IS_HERO != 0 {
        return e;
    }
    let made = i64::from(REWARDS.get(usize::from(u.id)).map_or(1, |r| r.level));
    let growth = ((GROWTH - made as f32 * GROWTH_LESS) * 100.0) as i64;
    if made == 1 {
        return e * growth / 100;
    }
    i64::from(u.before_exp) - hero_exp(made) * growth / 100 + e * growth / 100
}

/// The level `u` has with `exp` experience (never below its own).
pub fn level_with(u: &Unit, exp: i64) -> i32 {
    let mut l = i32::from(u.level);
    while l < 0xFF && exp >= exp_at(u, l + 1) {
        l += 1;
    }
    l
}

/// How much of `exp` a unit takes.
fn taken(u: &Unit, exp: i64) -> i64 {
    exp.min((exp_at(u, LAST_LEVEL) - 1 - i64::from(u.exp)).max(0))
}

/// Whether some unit has the experience for another level.
pub fn levels_wait(g: &GlobalWork) -> bool {
    g.party.iter().any(|u| {
        u.flag & IN_USE != 0 && u.bad_status & DEAD == 0 && level_with(u, u.exp.into()) > i32::from(u.level)
    })
}

/// Whether encounter `n` is fought again as part of the boss rush.
pub fn in_boss_rush(g: &GlobalWork, n: i32) -> bool {
    BOSS_RUSH.iter().any(|&(flag, e, ..)| e == n && flag != 0 && g.flag(flag))
}

/// What stands for a battle of the boss rush not won yet.
const NO_RECORD: i32 = 999;
/// Later forms of a boss count as the encounter it began with.
const FORMS: [(i32, i32); 2] = [(993, 0x1D8), (992, 0x14E)];

/// A record of the boss rush for encounter `n`, in icons used: the fewest (0), the last while it is being fought again
/// (1), or the fewest there can be.
pub fn rush_record(g: &GlobalWork, n: i32, kind: i32) -> i32 {
    let Some(i) = BOSS_RUSH.iter().position(|r| r.1 == n) else { return 0 };
    let [fewest, last] = g.rush_records[i];
    match kind {
        0 if fewest < 1 => NO_RECORD,
        0 => fewest,
        1 if !g.flag(BOSS_RUSH[i].0) => 0,
        1 => last.max(i32::from(last == 0)),
        _ => BOSS_RUSH[i].3,
    }
}

/// Encounter `n` was won with `icons` used: kept when it is fought again as part of the boss rush.
pub fn record_rush(g: &mut GlobalWork, n: i32, icons: i32) {
    let n = FORMS.iter().find(|f| f.0 == n).map_or(n, |f| f.1);
    let icons = if icons == 0 { 1 } else { icons };
    let Some(i) = BOSS_RUSH.iter().position(|r| r.1 == n).filter(|&i| g.flag(BOSS_RUSH[i].0)) else { return };
    g.rush_records[i][1] = icons;
    if icons < rush_record(g, n, 0) {
        g.rush_records[i][0] = icons;
        g.set_flag(BOSS_RUSH[i].2);
    }
}

/// What the battle has given so far: experience, macca, and up to four kinds of items with their counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rewards {
    pub exp: u32,
    pub macca: u32,
    pub items: [(u8, u8); 4],
}

/// What decides how much an enemy gives.
#[derive(Clone, Copy, Debug, Default)]
pub struct Terms {
    pub hero_level: i32,
    pub difficulty: i32,
    pub boss_rush: bool,
    /// Whether the event flag of the enemy's special item is set.
    pub special_flag: bool,
}

impl Rewards {
    /// An enemy of level `level` falls.
    pub fn fallen(&mut self, id: u16, level: u16, t: &Terms, rng: &mut Rng) {
        let Some(r) = REWARDS.get(usize::from(id)) else { return };
        let level = i32::from(level);
        let gap = t.hero_level - level;
        let full = f32::from(r.exp);
        let mut exp = if gap <= LEVEL_GAP {
            u32::from(r.exp)
        } else if level < HIGH_ENEMY && gap >= WIDE_GAP {
            (full / LEAST) as u32
        } else {
            (full / LESS) as u32
        };
        let mut macca = u32::from(r.macca);
        if t.difficulty == EASIEST {
            (exp, macca) = (exp * EASIEST_GIVES.0, macca * EASIEST_GIVES.1);
        }
        if t.boss_rush {
            (exp, macca) = (exp / RUSH_SHARE, macca / RUSH_SHARE);
        }
        self.exp += exp;
        self.macca += macca;
        if t.boss_rush {
            return;
        }
        let mut item = 0;
        let (flag, special, chance) = r.special;
        if (flag == 0 || t.special_flag) && special != 0 && rng.below(100) < chance.into() {
            item = special;
        }
        for (kind, chance) in r.items {
            if item != 0 {
                break;
            }
            if kind != 0 && rng.below(100) < chance.into() {
                item = kind;
            }
        }
        for (kind, chance) in [(BEAD, r.bead), (LIFE_STONE, r.stone)] {
            if rng.below(100) < chance.into() && item == 0 {
                item = kind;
            }
        }
        if item != 0 {
            let known = self.items.iter().position(|i| i.0 == item);
            if let Some(i) = known.or_else(|| self.items.iter().position(|i| i.0 == 0)) {
                self.items[i] = (item, self.items[i].1.wrapping_add(1));
            }
        }
    }

    /// The encounter's own item, put first when there is no room left.
    pub fn encounter_item(&mut self, encounter: i32, boss_rush: bool) {
        let Some(e) = usize::try_from(encounter).ok().filter(|&n| n > 0).and_then(|n| ENCOUNTERS.get(n))
        else {
            return;
        };
        if boss_rush || e.item == 0 || e.item_count == 0 {
            return;
        }
        if let Some(i) = self.items.iter_mut().find(|i| i.0 == e.item) {
            i.1 = i.1.wrapping_add(e.item_count);
        } else if let Some(i) = self.items.iter_mut().find(|i| i.0 == 0) {
            *i = (e.item, e.item_count);
        } else {
            self.items.rotate_right(1);
            self.items[0] = (e.item, e.item_count);
        }
    }

    /// Two battles give no more than so much.
    fn capped(&self, encounter: i32) -> (u32, u32) {
        if CAPPED.contains(&encounter) {
            (self.exp.min(CAPS.0), self.macca.min(CAPS.1))
        } else {
            (self.exp, self.macca)
        }
    }

    /// Hand it all to the party. Units in the battle learn; those out of it only by a skill, and less.
    pub fn give(&self, g: &mut GlobalWork, encounter: i32) {
        for &(item, n) in self.items.iter().filter(|i| i.0 != 0 && i.1 != 0) {
            g.add_item(item.into(), n.into());
        }
        let (exp, macca) = self.capped(encounter);
        g.macca = (g.macca + macca as i32).clamp(0, crate::battle::MOST_MACCA);
        for u in g.party.iter_mut().filter(|u| u.flag & IN_USE != 0) {
            let mut e = i64::from(exp);
            if u.flag & IN_BATTLE == 0 {
                if !party::has_skill(u, WATCHFUL) {
                    continue;
                }
                e /= i64::from(SPECIAL_VALUES[WATCHFUL_ROW]);
            }
            if u.bad_status & STATUS != DEAD && u.hp != 0 {
                u.exp += taken(u, e) as u32;
            }
        }
    }
}

/// Ticks of the results screen: it fades in, the battle's units are put away behind it, and it takes buttons.
const FADES_IN_AT: u32 = 2;
const FADE_IN: u16 = 10;
const CLEARED_AT: u32 = 0x10;
const BUTTONS_AT: u32 = 0x15;
/// The counts must have stood this long before a button ends the screen, over so many ticks.
const STOOD: u32 = 0xE;
const STANDS_MOST: u32 = 0x3C;
const FADE_OUT: u16 = 0xF;
const QUITS_AFTER: u32 = 0xF;
/// Ticks of the counting: the items come, the rows one after another, their numbers, and the experience runs.
const ITEMS_AT: i32 = 8;
const ROWS_AT: i32 = 0x14;
const ROW_GAP: i32 = 6;
const NUMBERS_AT: i32 = 0xD;
const COUNTS_AT: i32 = 0x37;
const SKIPS_TO: i32 = 900;
/// The experience runs in this many steps, and stops for so long at a new level.
const STEPS: i64 = 0x2D;
const LEVEL_STOP: i32 = 0xF;
/// The bar shows at least this much; the number after a new level is blank (0) for so many ticks.
const BAR_LEAST: f32 = 0.015;
const LEVEL_BLANK: i32 = 6;
const SE_COUNTS: i32 = 5;
const SE_LEVEL: i32 = 0x11;
/// The most a level shows.
const LEVEL_SHOWN: i32 = 99;
/// Items the screen can name.
const NAMED: std::ops::RangeInclusive<u8> = 1..=0x3F;
const NAMED_FROM: u8 = 0x59;

/// A row's animation: out of sight, coming, a new level, standing, standing at once, only the new level's words.
const ROW_COMES: i32 = 1;
const ROW_LEVEL: i32 = 2;
const ROW_STANDS: i32 = 3;
const ROW_AT_ONCE: i32 = 4;
const ROW_WORDS: i32 = 5;
const LEVEL_CLIP: &str = "brchara_lvup";
const WORDS_CLIP: &str = "brchara_OnlyLvupMoji";

/// What a row shows once its numbers are in: the unit, its level, the experience to the next one and the bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Numbers {
    pub level: i32,
    pub next: i32,
    pub bar: f32,
}

/// A party member's row.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The unit of the party.
    pub unit: usize,
    /// The number of its animation, and one to start anew this tick.
    pub anim: i32,
    pub play: Option<&'static str>,
    pub numbers: Option<Numbers>,
    exp: i64,
    goal: i64,
    step: i64,
    level: i32,
    rose: bool,
    /// Ticks since the new level's blink began (none: not blinking), and those the count stands still.
    blink: Option<i32>,
    stop: i32,
}

impl Row {
    fn new(unit: usize, u: &Unit, exp: u32) -> Self {
        let gain = taken(u, exp.into());
        let step = (gain / STEPS + i64::from(gain % STEPS > 0)).max(1);
        Self {
            unit,
            anim: 0,
            play: None,
            numbers: None,
            exp: u.exp.into(),
            goal: i64::from(u.exp) + gain,
            step,
            level: u.level.into(),
            rose: false,
            blink: None,
            stop: 0,
        }
    }

    fn animate(&mut self, v: i32) {
        match v {
            ROW_COMES if self.anim != 0 => {}
            ROW_LEVEL if self.anim == ROW_LEVEL => self.play = Some(LEVEL_CLIP),
            _ => self.anim = v,
        }
    }

    /// One tick, `at` ticks after the row's turn came. Returns whether the count ran and whether a level came.
    fn tick(&mut self, u: &Unit, at: i32, counting: bool, skipped: bool) -> (bool, bool) {
        self.stop = (self.stop - 1).max(0);
        if at > 0 && !skipped {
            self.animate(ROW_COMES);
        }
        if at < NUMBERS_AT {
            return (false, false);
        }
        let mut ran = false;
        if counting && self.stop == 0 {
            self.exp += self.step;
            if self.exp < self.goal {
                ran = true;
            } else {
                self.exp = self.goal;
                if !skipped {
                    self.animate(ROW_STANDS);
                }
            }
        }
        if let Some(n) = &mut self.blink {
            *n += 1;
            if *n > LEVEL_STOP {
                self.blink = None;
            }
        }
        let (from, to) = (exp_at(u, self.level), exp_at(u, self.level + 1));
        let level = level_with(u, self.exp);
        let rises = level > self.level;
        if rises {
            (self.level, self.rose, self.stop, self.blink) = (level, true, LEVEL_STOP, Some(0));
        }
        let next = if self.blink.is_some_and(|n| n < LEVEL_BLANK) { 0 } else { to - self.exp };
        let was = self.numbers.map_or(0.0, |n| n.bar);
        let bar = ((self.exp - from) as f32 / (to - from) as f32).clamp(0.0, 1.0).max(BAR_LEAST);
        if self.numbers.is_some() && bar < was {
            self.animate(ROW_LEVEL);
        }
        self.numbers = Some(Numbers { level: self.level.min(LEVEL_SHOWN), next: next as i32, bar });
        (ran, rises)
    }

    /// The count is skipped to its end. Returns whether that brings a new level.
    fn skip(&mut self, u: &Unit) -> bool {
        let before = level_with(u, self.exp);
        self.exp = self.goal;
        self.level = level_with(u, self.exp);
        let rises = self.level > before;
        self.rose |= rises;
        rises
    }

    /// Once skipped, the row stands at once.
    fn settle(&mut self) {
        match (self.rose, self.anim) {
            (false, 0 | ROW_COMES) => self.anim = ROW_AT_ONCE,
            (true, ROW_COMES) => (self.anim, self.play) = (ROW_WORDS, Some(WORDS_CLIP)),
            (true, 0) => self.anim = ROW_WORDS,
            _ => {}
        }
    }
}

/// What the results screen asks of the battle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Se(i32),
    /// The screen black at once; it opens; it closes.
    Black,
    FadeIn(u16),
    FadeOut(u16),
    /// The units and the stage are no longer seen.
    Clear,
    /// It is over: what was won may be handed out.
    Over,
}

/// The results screen as it runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Results {
    pub rewards: Rewards,
    encounter: i32,
    pub rows: Vec<Row>,
    /// Ticks it has run, those of the count, those all counts have stood, and those since a button ended it.
    time: u32,
    count: i32,
    stood: u32,
    quits: u32,
    skipped: bool,
    /// The items are shown.
    pub items_shown: bool,
}

impl Results {
    pub fn new(g: &GlobalWork, rewards: Rewards, encounter: i32) -> Self {
        let exp = rewards.capped(encounter).0;
        let rows = g
            .stock_list
            .iter()
            .take(usize::try_from(g.stock_count).unwrap_or(0))
            .filter_map(|&k| usize::try_from(k).ok())
            .filter_map(|k| g.party.get(k).map(|u| (k, u)))
            .filter(|(_, u)| u.flag & (IN_USE | IN_BATTLE) == IN_USE | IN_BATTLE)
            .take(4)
            .map(|(k, u)| Row::new(k, u, exp))
            .collect();
        Self {
            rewards,
            encounter,
            rows,
            time: 0,
            count: 0,
            stood: 0,
            quits: 0,
            skipped: false,
            items_shown: false,
        }
    }

    /// Whether the screen is there (its first tick only readies it).
    pub fn shown(&self) -> bool {
        self.time > 1
    }

    pub fn exp_and_macca(&self) -> (u32, u32) {
        self.rewards.capped(self.encounter)
    }

    /// What was won goes to the party.
    pub fn give(&self, g: &mut GlobalWork) {
        self.rewards.give(g, self.encounter);
    }

    /// The items to be listed.
    pub fn items(&self) -> Vec<(u8, u8)> {
        let named = |i: u8| NAMED.contains(&i) || i >= NAMED_FROM;
        self.rewards.items.iter().take(3).copied().filter(|i| named(i.0)).collect()
    }

    pub fn tick(&mut self, party: &[Unit], pad: Pad, ask: &mut Vec<Ask>) {
        let t = self.time;
        self.time += 1;
        for r in &mut self.rows {
            r.play = None;
        }
        if t == 0 {
            ask.push(Ask::Black);
            return;
        }
        if t == FADES_IN_AT {
            ask.push(Ask::FadeIn(FADE_IN));
        }
        if t == CLEARED_AT {
            ask.push(Ask::Clear);
        }
        let held = pad(PAD_CONFIRM, 0, Check::Press) || pad(PAD_CANCEL, 0, Check::Press);
        self.skipped &= t >= BUTTONS_AT;
        if t >= BUTTONS_AT {
            if held {
                self.count = SKIPS_TO;
                let mut rose = false;
                for r in &mut self.rows {
                    rose |= r.skip(&party[r.unit]);
                }
                if rose {
                    ask.push(Ask::Se(SE_LEVEL));
                }
                self.skipped = true;
            }
            if self.rows.iter().all(|r| r.exp >= r.goal) {
                self.stood = (self.stood + 1).min(STANDS_MOST);
            }
            if self.stood > STOOD && held && self.quits == 0 {
                self.quits = 1;
                ask.push(Ask::FadeOut(FADE_OUT));
            }
        }
        self.count_up(party, ask);
        if self.skipped {
            self.rows.iter_mut().for_each(Row::settle);
        }
        if self.quits > 0 {
            self.quits += 1;
            if self.quits > QUITS_AFTER {
                ask.push(Ask::Over);
            }
        }
    }

    fn count_up(&mut self, party: &[Unit], ask: &mut Vec<Ask>) {
        self.count += 1;
        self.items_shown |= self.count > ITEMS_AT && !self.items().is_empty();
        if self.count <= ROWS_AT {
            return;
        }
        let (mut ran, mut rose) = (false, false);
        for (j, r) in self.rows.iter_mut().enumerate() {
            let at = self.count - ROW_GAP * j as i32 - ROWS_AT;
            let (a, b) = r.tick(&party[r.unit], at, self.count > COUNTS_AT, self.skipped);
            (ran, rose) = (ran | a, rose | b);
        }
        if ran {
            ask.push(Ask::Se(SE_COUNTS));
        }
        if rose {
            ask.push(Ask::Se(SE_LEVEL));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hero(level: u16) -> Unit {
        let u = Unit { flag: 7, level, hp: 10, ..Unit::default() };
        Unit { exp: exp_at(&u, level.into()) as u32, ..u }
    }

    #[test]
    fn levels_take_more_and_more() {
        let u = hero(1);
        assert_eq!([1, 2, 10, 99].map(|l| exp_at(&u, l)), [0, 6, 1415, 1_377_819]);
        assert_eq!(level_with(&u, 1414), 9);
        assert_eq!(level_with(&u, 1415), 10);
    }

    #[test]
    fn a_demon_counts_from_the_level_it_was_made_at() {
        let id = REWARDS.iter().position(|r| r.level == 45).unwrap() as u16;
        let u = Unit { flag: 3, id, level: 45, ..Unit::default() };
        assert_eq!(exp_at(&u, 45), 0);
        // 2.7 - 45 * 0.017 = 1.935, cut to 1.93.
        assert_eq!(exp_at(&u, 46), 138_212 * 193 / 100 - 129_392 * 193 / 100);
        assert_eq!(level_with(&u, exp_at(&u, 47)), 47);
    }

    #[test]
    fn a_strong_hero_gets_less() {
        let id = REWARDS.iter().position(|r| r.exp == 1000).unwrap() as u16;
        let give = |level, hero_level, difficulty, boss_rush| {
            let mut r = Rewards::default();
            let t = Terms { hero_level, difficulty, boss_rush, special_flag: false };
            r.fallen(id, level, &t, &mut Rng::default());
            r.exp
        };
        assert_eq!(give(20, 25, 1, false), 1000);
        assert_eq!(give(20, 26, 1, false), 769);
        assert_eq!(give(20, 32, 1, false), 555);
        assert_eq!(give(70, 99, 1, false), 769);
        assert_eq!(give(20, 20, 0, false), 3000);
        assert_eq!(give(20, 20, 1, true), 100);
    }

    #[test]
    fn the_encounters_item_pushes_the_others_back() {
        let n = ENCOUNTERS.iter().position(|e| e.item != 0 && e.item_count != 0).unwrap();
        let e = (ENCOUNTERS[n].item, ENCOUNTERS[n].item_count);
        let mut r = Rewards { items: [(201, 1), (202, 1), (203, 1), (204, 1)], ..Rewards::default() };
        r.encounter_item(n as i32, false);
        assert_eq!(r.items, [e, (201, 1), (202, 1), (203, 1)]);
        let mut r = Rewards::default();
        r.encounter_item(n as i32, true);
        assert_eq!(r, Rewards::default());
    }

    #[test]
    fn the_count_runs_and_a_button_ends_it() {
        let party = vec![hero(5), Unit { flag: 1, hp: 5, ..hero(5) }];
        let mut g = GlobalWork { party, ..GlobalWork::default() };
        g.stock_list[1] = 1;
        g.stock_count = 2;
        let gain = (exp_at(&g.party[0], 7) - exp_at(&g.party[0], 5)) as u32;
        let rewards = Rewards { exp: gain, macca: 50, items: [(1, 2); 4] };
        let mut r = Results::new(&g, rewards, 1);
        assert_eq!(r.rows.len(), 1);
        let (mut ask, no) = (Vec::new(), |_: u32, _: i32, _: Check| false);
        for _ in 0..200 {
            r.tick(&g.party, &no, &mut ask);
        }
        assert_eq!(r.rows[0].numbers.unwrap().level, 7);
        assert_eq!(ask.iter().filter(|a| **a == Ask::Se(SE_LEVEL)).count(), 2);
        assert!(!ask.contains(&Ask::Over));
        for _ in 0..20 {
            r.tick(&g.party, &|b, _, _| b == PAD_CONFIRM, &mut ask);
        }
        assert!(ask.contains(&Ask::FadeOut(FADE_OUT)) && ask.contains(&Ask::Over));
        let before = g.party[1].exp;
        r.give(&mut g);
        assert_eq!((g.macca, g.party[1].exp), (50, before));
        assert_eq!(level_with(&g.party[0], g.party[0].exp.into()), 7);
        assert!(levels_wait(&g));
    }

    #[test]
    fn records_are_kept_only_in_the_boss_rush() {
        let mut g = GlobalWork::default();
        let (flag, n, new, fewest) = BOSS_RUSH[5];
        record_rush(&mut g, n, 9);
        assert_eq!([0, 1, 2].map(|k| rush_record(&g, n, k)), [NO_RECORD, 0, fewest]);
        g.set_flag(flag);
        assert_eq!(rush_record(&g, n, 1), 1);
        record_rush(&mut g, n, 9);
        record_rush(&mut g, n, 12);
        assert_eq!([0, 1].map(|k| rush_record(&g, n, k)), [9, 12]);
        assert!(g.flag(new));
        // A later form counts for its boss.
        g.set_flag(BOSS_RUSH.iter().find(|r| r.1 == 0x1D8).unwrap().0);
        record_rush(&mut g, 993, 40);
        assert_eq!(rush_record(&g, 0x1D8, 0), 40);
    }
}
